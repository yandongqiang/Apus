//! Civil NX roadmap phase P8: construction stage analysis data and the
//! glue to the staged solver in `structural_analysis::stage`.
//!
//! * **Groups** — Structure Groups (elements), Boundary Groups (support /
//!   spring nodes) and Load Groups (the loads of whole static load cases;
//!   a case's self weight is applied to each element as it is activated).
//! * **Construction stages** — activate / deactivate element groups (with
//!   the concrete age at activation), boundary groups, load groups and
//!   tendons; stage duration and additional steps.
//! * **CS Analysis Control** — creep / shrinkage switches, time steps,
//!   tendon time-dependent losses.
//! * **Time-dependent materials** and **tendons** live in
//!   [`crate::prestress_data`].
//!
//! CSb Composite Sections for Construction Stage
//! (`LoadsData::cs_ps.composite_sections`) are assembled here into
//! solver [`StageCompositeSection`]s: the transformed section
//! (part 2 scaled to part 1's moduli, coaxial parts — partial) and
//! the one-off wet-concrete self-weight loads.  Incomplete
//! definitions and part 1 mismatches are refused by name here, at
//! the stage run.
//!
//! Supports, springs and links that are in no boundary group are active
//! from the first stage; elements in no structure group are active from
//! the first stage with the first stage's default age.
//!
//! Everything is persisted in `LoadsData::stage` (optional, absent in older
//! projects) and edited through `EditModel::edit_loads` (one undo step).

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use structural_analysis::stage::{
    ConstructionStage, LoadPacket, StageBoundary, StageCompositeSection, StageControl, StageSource,
    StageTendon, StagedModel, StagedResult, TimeDependentLaw, TimeLoadGroup,
    WetConcreteBearer as SolverWetBearer,
};
use structural_analysis::{FrameAnalysisResult3D, FrameMemberLoad, FrameSection3D};

use crate::edit_model::{EditModel, LoadCaseId};
use crate::prestress_data::{TdMaterial, TendonData, TendonLossRow};
use nx_i18n::trf;

/// A named group of elements (Structure Group) or nodes (Boundary Group).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NamedGroup {
    pub name: String,
    /// Element ids (structure groups) or node ids (boundary groups).
    #[serde(default)]
    pub ids: Vec<u32>,
}

/// A Load Group: the loads of the listed static load cases.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LoadGroup {
    pub name: String,
    #[serde(default)]
    pub cases: Vec<u32>,
}

/// An element-group activation: group name and concrete age (days).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupActivation {
    pub group: String,
    pub age: f64,
}

/// One construction stage (Civil NX *Define Construction Stage*).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StageDef {
    pub name: String,
    /// Duration (days).
    pub duration: f64,
    pub elements_on: Vec<GroupActivation>,
    pub elements_off: Vec<String>,
    pub boundaries_on: Vec<String>,
    pub boundaries_off: Vec<String>,
    pub loads_on: Vec<String>,
    pub loads_off: Vec<String>,
    /// Tendons stressed at the stage start (tendon profile names).
    pub tendons_on: Vec<String>,
    /// Additional step times (days from the stage start).
    pub extra_steps: Vec<f64>,
}

/// Construction Stage Analysis Control.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CsControl {
    pub creep: bool,
    pub shrinkage: bool,
    /// Automatic time steps per stage (log-uniform).
    pub auto_steps: usize,
    /// Apply the tendons' time-dependent losses (relaxation, creep /
    /// shrinkage) over time.
    pub tendon_time_losses: bool,
}

impl Default for CsControl {
    fn default() -> Self {
        Self {
            creep: true,
            shrinkage: true,
            auto_steps: 10,
            tendon_time_losses: true,
        }
    }
}

/// X2 creep-coefficient override for one structure group
/// (Civil NX *Creep Coefficient for Construction Stage*; semantics
/// unverified — partial).  Mode 0 scales the TD material's
/// code creep coefficient φ(t, t0) by `value`; mode 1 replaces it
/// with the constant `value` for t > t0 (0 at t = t0).  Shrinkage
/// and modulus development still come from the linked TD material
/// (none linked = no shrinkage, modulus ratio 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CreepOverride {
    pub group: String,
    /// 0 = scale factor, 1 = constant φ.
    pub mode: u8,
    pub value: f64,
}

impl Default for CreepOverride {
    fn default() -> Self {
        Self {
            group: String::new(),
            mode: 0,
            value: 1.0,
        }
    }
}

impl CreepOverride {
    /// Effective φ given the TD material's code value.
    pub fn apply(&self, code_phi: f64, t: f64, t0: f64) -> f64 {
        if self.mode == 1 {
            if t > t0 { self.value } else { 0.0 }
        } else {
            code_phi * self.value
        }
    }
}

/// All construction-stage input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ConstructionData {
    pub structure_groups: Vec<NamedGroup>,
    pub boundary_groups: Vec<NamedGroup>,
    pub load_groups: Vec<LoadGroup>,
    pub stages: Vec<StageDef>,
    pub control: CsControl,
    /// Time-dependent materials (creep / shrinkage / strength development)
    /// and their links to model materials.
    pub td_materials: Vec<TdMaterial>,
    /// `(material id, td material name)`.
    pub td_links: Vec<(u32, String)>,
    /// Tendon properties and profiles.
    pub tendons: TendonData,
    /// P10b: backward analysis settings / cable installation method.
    #[serde(skip_serializing_if = "crate::backward::CableInstall::is_default")]
    pub cable_install: crate::backward::CableInstall,
    /// X2: per-structure-group creep-coefficient overrides
    /// (partial; not carried by MGT export).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub creep_overrides: Vec<CreepOverride>,
    // CSa Time Loads / Boundary Change live once, in
    // `LoadsData::cs_ps` (not in ConstructionData).
}

impl ConstructionData {
    pub fn is_default(&self) -> bool {
        self == &ConstructionData::default()
    }

    /// Validate names / references against the model.
    pub fn validate(&self, model: &EditModel) -> Result<(), String> {
        let uniq = |kind: &str, names: Vec<&str>| -> Result<(), String> {
            let mut seen = std::collections::HashSet::new();
            for n in names {
                if n.trim().is_empty() {
                    return Err(trf!("{kind}: empty name", "{kind}：名称为空"));
                }
                if !seen.insert(n) {
                    return Err(trf!(
                        "{kind} '{n}' is defined twice",
                        "{kind} '{n}' 重复定义"
                    ));
                }
            }
            Ok(())
        };
        uniq(
            "Structure group",
            self.structure_groups
                .iter()
                .map(|g| g.name.as_str())
                .collect(),
        )?;
        uniq(
            "Boundary group",
            self.boundary_groups
                .iter()
                .map(|g| g.name.as_str())
                .collect(),
        )?;
        uniq(
            "Load group",
            self.load_groups.iter().map(|g| g.name.as_str()).collect(),
        )?;
        uniq(
            "Construction stage",
            self.stages.iter().map(|g| g.name.as_str()).collect(),
        )?;
        uniq(
            "Time dependent material",
            self.td_materials.iter().map(|g| g.name.as_str()).collect(),
        )?;
        let members: std::collections::HashSet<u32> =
            model.members().iter().map(|m| m.id.0).collect();
        let nodes: std::collections::HashSet<u32> = model.nodes().iter().map(|n| n.id.0).collect();
        for g in &self.structure_groups {
            if let Some(i) = g.ids.iter().find(|i| !members.contains(i)) {
                return Err(trf!(
                    "Structure group '{}': element {i} does not exist",
                    "结构组 '{}'：单元 {i} 不存在",
                    g.name
                ));
            }
        }
        for g in &self.boundary_groups {
            if let Some(i) = g.ids.iter().find(|i| !nodes.contains(i)) {
                return Err(trf!(
                    "Boundary group '{}': node {i} does not exist",
                    "边界组 '{}'：节点 {i} 不存在",
                    g.name
                ));
            }
        }
        for g in &self.load_groups {
            if let Some(c) = g
                .cases
                .iter()
                .find(|c| model.load_case(LoadCaseId(**c)).is_none())
            {
                return Err(trf!(
                    "Load group '{}': load case #{c} does not exist",
                    "荷载组 '{}'：荷载工况 #{c} 不存在",
                    g.name
                ));
            }
        }
        let has = |v: &[NamedGroup], n: &str| v.iter().any(|g| g.name == n);
        for s in &self.stages {
            let bad = |what: &str, n: &str| {
                Err(trf!(
                    "Stage '{}': {what} '{n}' does not exist",
                    "施工阶段 '{}'：{what} '{n}' 不存在",
                    s.name
                ))
            };
            if !(s.duration.is_finite() && s.duration >= 0.0) {
                return Err(trf!(
                    "Stage '{}': duration must be ≥ 0",
                    "施工阶段 '{}'：持续时间必须 ≥ 0",
                    s.name
                ));
            }
            for a in &s.elements_on {
                if !has(&self.structure_groups, &a.group) {
                    return bad("structure group", &a.group);
                }
                if !(a.age.is_finite() && a.age > 0.0) {
                    return Err(trf!(
                        "Stage '{}': age of '{}' must be > 0 days",
                        "施工阶段 '{}'：'{}' 的龄期必须 > 0 天",
                        s.name,
                        a.group
                    ));
                }
            }
            for n in &s.elements_off {
                if !has(&self.structure_groups, n) {
                    return bad("structure group", n);
                }
            }
            for n in s.boundaries_on.iter().chain(&s.boundaries_off) {
                if !has(&self.boundary_groups, n) {
                    return bad("boundary group", n);
                }
            }
            for n in s.loads_on.iter().chain(&s.loads_off) {
                if !self.load_groups.iter().any(|g| &g.name == n) {
                    return bad("load group", n);
                }
            }
            for n in &s.tendons_on {
                if !self.tendons.profiles.iter().any(|t| &t.name == n) {
                    return bad("tendon", n);
                }
            }
            if let Some(t) = s
                .extra_steps
                .iter()
                .find(|t| !(t.is_finite() && **t > 0.0 && **t <= s.duration))
            {
                return Err(trf!(
                    "Stage '{}': additional step {t} d is outside (0, duration]",
                    "施工阶段 '{}'：追加步骤 {t} d 超出 (0, 持续时间] 范围",
                    s.name
                ));
            }
        }
        for (mid, td) in &self.td_links {
            if !model.materials().iter().any(|m| m.id.0 == *mid) {
                return Err(trf!(
                    "Time dependent link: material #{mid} does not exist",
                    "时间依存性材料连接：材料 #{mid} 不存在"
                ));
            }
            if !self.td_materials.iter().any(|t| &t.name == td) {
                return Err(trf!(
                    "Time dependent link: '{td}' is not defined",
                    "时间依存性材料连接：'{td}' 未定义"
                ));
            }
        }
        for t in &self.td_materials {
            t.validate().map_err(|e| {
                trf!(
                    "Time dependent material '{}': {e}",
                    "时间依存性材料 '{}'：{e}",
                    t.name
                )
            })?;
        }
        // X2 creep overrides: group must exist, one per group, and
        // overridden groups must not share an element (which φ
        // would apply would be ambiguous — refuse, never guess).
        {
            let mut seen_groups = std::collections::HashSet::new();
            let mut claimed: std::collections::HashMap<u32, &str> =
                std::collections::HashMap::new();
            for o in &self.creep_overrides {
                if !seen_groups.insert(o.group.as_str()) {
                    return Err(trf!(
                        "creep override: group '{}' is defined twice",
                        "徐变系数覆盖：组“{}”重复定义",
                        o.group
                    ));
                }
                if o.mode > 1 || !(o.value.is_finite() && (0.0..=10.0).contains(&o.value)) {
                    return Err(trf!(
                        "creep override '{}': mode 0/1 and value within [0, 10] required",
                        "徐变系数覆盖“{}”：模式须为 0/1，数值须在 [0, 10] 内",
                        o.group
                    ));
                }
                let g = self
                    .structure_groups
                    .iter()
                    .find(|g| g.name == o.group)
                    .ok_or_else(|| {
                        trf!(
                            "creep override: structure group '{}' does not exist",
                            "徐变系数覆盖：结构组“{}”不存在",
                            o.group
                        )
                    })?;
                for id in &g.ids {
                    if let Some(other) = claimed.insert(*id, o.group.as_str()) {
                        return Err(trf!(
                            "creep override: element {id} is in both '{other}' and '{}' — ambiguous φ, refused",
                            "徐变系数覆盖：单元 {id} 同时属于“{other}”和“{}”——φ 不明确，已拒绝",
                            o.group
                        ));
                    }
                }
            }
        }
        self.tendons.validate(model)?;
        Ok(())
    }
}

/// Which group kind a Change Group operation reassigns (V1a,
/// Civil NX *Change Boundary Group* / *Change Load Group*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeGroupKind {
    /// Node ids into a boundary group.
    Boundary,
    /// Load-case ids into a load group.
    Load,
}

impl ChangeGroupKind {
    pub const fn label(self) -> &'static str {
        match self {
            ChangeGroupKind::Boundary => "boundary",
            ChangeGroupKind::Load => "load",
        }
    }

    const fn label_zh(self) -> &'static str {
        match self {
            ChangeGroupKind::Boundary => "边界",
            ChangeGroupKind::Load => "荷载",
        }
    }
}

/// How a Change Group batch treats the ids' existing memberships
/// (pitfall 7).  The default is the exclusive move; add-only is an
/// explicit option, never the silent behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChangeGroupMode {
    /// Remove the ids from every same-kind group, then add them
    /// to the target group.
    #[default]
    Exclusive,
    /// Only add the ids to the target group; other memberships
    /// are kept.
    AddOnly,
}

/// Preview of a Change Group batch, computed before anything is
/// applied (pitfall 7): the construction stages referencing any
/// affected group (target plus groups losing members) and the
/// post-move member count of every same-kind group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeGroupPreview {
    pub kind: ChangeGroupKind,
    pub target: String,
    pub mode: ChangeGroupMode,
    /// Ids being moved (sorted, deduplicated).
    pub ids: Vec<u32>,
    /// `(stage name, group name)` for every stage referencing an
    /// affected group, in stage order.
    pub stage_refs: Vec<(String, String)>,
    /// `(group name, count before, count after)` for every
    /// same-kind group, in definition order.
    pub counts: Vec<(String, usize, usize)>,
}

impl ConstructionData {
    /// Preview a Change Group batch without mutating `self`.
    /// Errors when the target group does not exist or `ids` is
    /// empty.  Id existence (nodes / cases) is the caller's check
    /// via [`validate`](Self::validate) on the applied result.
    pub fn change_group_preview(
        &self,
        kind: ChangeGroupKind,
        ids: &[u32],
        target: &str,
        mode: ChangeGroupMode,
    ) -> Result<ChangeGroupPreview, String> {
        let mut next = self.clone();
        let preview = next.apply_change_group_inner(kind, ids, target, mode)?;
        Ok(preview)
    }

    /// Apply a Change Group batch in place, returning its preview
    /// (stage references + before/after counts).  One call is the
    /// whole batch, so the GUI / AI commit it as one undo step.
    pub fn apply_change_group(
        &mut self,
        kind: ChangeGroupKind,
        ids: &[u32],
        target: &str,
        mode: ChangeGroupMode,
    ) -> Result<ChangeGroupPreview, String> {
        self.apply_change_group_inner(kind, ids, target, mode)
    }

    fn apply_change_group_inner(
        &mut self,
        kind: ChangeGroupKind,
        ids: &[u32],
        target: &str,
        mode: ChangeGroupMode,
    ) -> Result<ChangeGroupPreview, String> {
        let target = target.trim();
        let mut ids: Vec<u32> = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Err(trf!(
                "change {} group: nothing selected to move",
                "修改{}组：没有选中要移动的对象",
                if nx_i18n::is_zh() {
                    kind.label_zh()
                } else {
                    kind.label()
                }
            ));
        }
        // Uniform (name, members) view over the two group kinds.
        let groups: Vec<(String, Vec<u32>)> = match kind {
            ChangeGroupKind::Boundary => self
                .boundary_groups
                .iter()
                .map(|g| (g.name.clone(), g.ids.clone()))
                .collect(),
            ChangeGroupKind::Load => self
                .load_groups
                .iter()
                .map(|g| (g.name.clone(), g.cases.clone()))
                .collect(),
        };
        if !groups.iter().any(|(n, _)| n == target) {
            return Err(trf!(
                "{} group \"{target}\" does not exist",
                "{}组“{target}”不存在",
                if nx_i18n::is_zh() {
                    kind.label_zh()
                } else {
                    kind.label()
                }
            ));
        }
        let id_set: std::collections::HashSet<u32> = ids.iter().copied().collect();
        let mut affected: Vec<String> = vec![target.to_string()];
        let mut counts = Vec::new();
        let mut new_groups: Vec<(String, Vec<u32>)> = Vec::new();
        for (name, members) in &groups {
            let before = members.len();
            let mut after: Vec<u32> = members.clone();
            if mode == ChangeGroupMode::Exclusive && name != target {
                after.retain(|i| !id_set.contains(i));
                if after.len() != before {
                    affected.push(name.clone());
                }
            }
            if name == target {
                for id in &ids {
                    if !after.contains(id) {
                        after.push(*id);
                    }
                }
                after.sort_unstable();
            }
            counts.push((name.clone(), before, after.len()));
            new_groups.push((name.clone(), after));
        }
        // Stages referencing any affected group (pitfall 7: the
        // user sees the stage impact before confirming).
        let mut stage_refs = Vec::new();
        for st in &self.stages {
            let names: Vec<&String> = match kind {
                ChangeGroupKind::Boundary => {
                    st.boundaries_on.iter().chain(&st.boundaries_off).collect()
                }
                ChangeGroupKind::Load => st.loads_on.iter().chain(&st.loads_off).collect(),
            };
            for n in names {
                if affected.contains(n) {
                    stage_refs.push((st.name.clone(), n.clone()));
                }
            }
        }
        match kind {
            ChangeGroupKind::Boundary => {
                for (g, (_, members)) in self.boundary_groups.iter_mut().zip(&new_groups) {
                    g.ids = members.clone();
                }
            }
            ChangeGroupKind::Load => {
                for (g, (_, members)) in self.load_groups.iter_mut().zip(&new_groups) {
                    g.cases = members.clone();
                }
            }
        }
        Ok(ChangeGroupPreview {
            kind,
            target: target.to_string(),
            mode,
            ids,
            stage_refs,
            counts,
        })
    }
}

/// Construction-stage results kept with the analysis.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct StageResults {
    pub stage_names: Vec<String>,
    pub result: StagedResult,
    /// Final-stage "CS" cases: the five classic sources,
    /// `Summation` (index 5, includes every source) and the IFb
    /// `Initial` source (index 6, appended so stored combination
    /// references to Summation keep their meaning).
    pub cs_cases: Vec<(String, FrameAnalysisResult3D)>,
    /// Tendon loss table (immediate + time-dependent, per tendon / point).
    pub tendon_losses: Vec<TendonLossRow>,
    /// Members active at each stage end (model order).
    pub active: Vec<Vec<bool>>,
    /// Per member (model order): `(global time of first activation, concrete
    /// age at activation)` in days — `None` if never activated.
    pub birth: Vec<Option<(f64, f64)>>,
    /// Partial-scope warnings (e.g. B3b linear constraints are
    /// ignored inside construction stages).
    pub warnings: Vec<String>,
    /// CSa per member (model order): `(global time the Time Load
    /// offset was applied, age_offset_days)` — `None` without a Time
    /// Load.  Empty in older result files.
    #[serde(default)]
    pub time_load_offsets: Vec<Option<(f64, f64)>>,
}

/// Names of the CS cases (index = `DynSource::Cs` id).
pub const CS_CASES: [&str; 7] = [
    "Dead Load (CS)",
    "Tendon (CS)",
    "Creep Secondary (CS)",
    "Shrinkage Secondary (CS)",
    "Erection Load (CS)",
    "Summation (CS)",
    "Initial Force (CS)",
];

/// CSa source mapping (single definition): the per-source CS cases
/// that design combinations include by default — Dead Load, Tendon,
/// Creep, Shrinkage and Erection (indices into [`CS_CASES`]);
/// Summation (index 5) totals every source, Initial included.
/// Time Load effects land in the Creep / Shrinkage sources, so they
/// enter Summation and design by default with no separate case.
pub const CS_DESIGN_SOURCE_IDS: [u32; 5] = [0, 1, 2, 3, 4];

impl StageResults {
    /// Number of steps.
    pub fn n_steps(&self) -> usize {
        self.result.steps.len()
    }

    /// Full result of a step.
    pub fn step_result(&self, step: usize) -> Option<FrameAnalysisResult3D> {
        let s = self.result.steps.get(step)?;
        Some(self.result.to_result(&s.total))
    }

    /// Concrete age (days) of member `mi` at global time `t`.
    /// Single age source (CS closing gate): derived from the
    /// staged solver's own `member_ages` at the stage ends —
    /// age advances one day per day inside a stage, and at a
    /// stage boundary the incoming stage's age wins (a Time
    /// Load offset activating there is already counted, as in
    /// the solver's instantaneous step).  Older result files
    /// without `member_ages` fall back to the birth + offset
    /// bookkeeping.
    pub fn concrete_age(&self, mi: usize, t: f64) -> Option<f64> {
        let ends = &self.result.stage_ends;
        if ends.iter().any(|e| !e.member_ages.is_empty()) {
            // Containing stage: first end after `t` (a boundary
            // belongs to the incoming stage), else the last.
            let idx = ends
                .iter()
                .position(|e| t < e.time)
                .unwrap_or(ends.len() - 1);
            let end = &ends[idx];
            if let Some(age) = end.member_ages.get(mi).copied().flatten() {
                let start = if idx == 0 { 0.0 } else { ends[idx - 1].time };
                if t >= start {
                    return Some(age - (end.time - t));
                }
                return None;
            }
            // Inactive at that stage end (removed / not yet
            // activated): extrapolate the last known solver age,
            // if any; never activated = no age.
            let known = ends[..=idx].iter().rev().find_map(|e| {
                e.member_ages
                    .get(mi)
                    .copied()
                    .flatten()
                    .map(|a| (e.time, a))
            });
            return known.map(|(et, age)| age + (t - et).max(0.0));
        }
        let (t0, a0) = (*self.birth.get(mi)?)?;
        let offset = match self.time_load_offsets.get(mi) {
            Some(Some((apply_t, days))) if t >= *apply_t => *days,
            _ => 0.0,
        };
        Some(a0 + (t - t0).max(0.0) + offset)
    }

    /// Label of a step.
    pub fn step_label(&self, step: usize) -> Option<String> {
        let s = self.result.steps.get(step)?;
        let name = self.stage_names.get(s.stage)?;
        Some(if s.step == 0 {
            format!("{name}: First step (t = {:.2} d)", s.time)
        } else {
            format!("{name}: step {} (t = {:.2} d)", s.step, s.time)
        })
    }

    /// Index of the last step of each stage.
    pub fn stage_last_steps(&self) -> Vec<usize> {
        let mut v = Vec::new();
        for (i, s) in self.result.steps.iter().enumerate() {
            if self
                .result
                .steps
                .get(i + 1)
                .is_none_or(|n| n.stage != s.stage)
            {
                v.push(i);
            }
        }
        v
    }
}

impl ConstructionData {
    /// Effective time-dependent material of an element: the linked TD
    /// material with, when `h_auto` is on and the element has a section
    /// polygon, h = 2A/u of that section (P9).  Returns the material and
    /// the section id the notional size came from (`None` = manual h).
    pub fn member_td(
        &self,
        model: &EditModel,
        m: &crate::edit_model::EditMember,
    ) -> Option<(TdMaterial, Option<u32>)> {
        let mid = m.material?.0;
        let (_, name) = self.td_links.iter().find(|(id, _)| *id == mid)?;
        let mut td = self.td_materials.iter().find(|t| &t.name == name)?.clone();
        if td.h_auto
            && let Some(h) =
                crate::psc_design::member_notional_size(model, m, td.inner_perimeter_factor)
        {
            td.h_mm = h;
            return Some((td, m.section_id.map(|s| s.0)));
        }
        Some((td, None))
    }
}

impl ConstructionData {
    /// X2: the creep override applying to element `member_id`
    /// (validation guarantees at most one overridden group claims
    /// it), if any.
    pub fn creep_override_for(&self, member_id: u32) -> Option<&CreepOverride> {
        self.creep_overrides.iter().find(|o| {
            self.structure_groups
                .iter()
                .any(|g| g.name == o.group && g.ids.contains(&member_id))
        })
    }
}

/// Per-material time-dependent law with a fixed notional size (from the
/// TD material) — adapter to the solver trait.  X2: an optional
/// per-group creep override scales/replaces φ; without a TD
/// material only a constant-φ override can create a law.
#[derive(Debug)]
struct LawAdapter {
    td: Option<TdMaterial>,
    over: Option<CreepOverride>,
}

impl TimeDependentLaw for LawAdapter {
    fn creep(&self, t: f64, t0: f64) -> f64 {
        let code = self.td.as_ref().map_or(0.0, |td| td.creep(t, t0));
        match &self.over {
            Some(o) => o.apply(code, t, t0),
            None => code,
        }
    }
    fn shrinkage(&self, t: f64) -> f64 {
        self.td.as_ref().map_or(0.0, |td| td.shrinkage(t))
    }
    fn modulus_ratio(&self, t: f64) -> f64 {
        self.td.as_ref().map_or(1.0, |td| td.modulus_ratio(t))
    }
}

impl EditModel {
    /// Construction-stage input.
    pub fn construction(&self) -> &ConstructionData {
        &self.loads().stage
    }

    /// Build the staged model.  Returns `None` without stages.
    pub fn staged_model(&self) -> Result<Option<(StagedModel, Vec<TendonLossRow>)>, String> {
        let ci = &self.construction().cable_install;
        let values: Vec<_> = self.install_by_index().into_iter().collect();
        let r = self.staged_model_with(ci.method, &values)?;
        if ci.method == 0 || ci.adjust_loads.is_empty() {
            return Ok(r);
        }
        // P10c: solved closure adjustment loads (counterweight / jacking).
        let Some((sm, rows)) = r else { return Ok(None) };
        let mut adj = Vec::new();
        for a in &ci.adjust_loads {
            let node = self
                .nodes()
                .iter()
                .position(|n| n.id.0 == a.node)
                .ok_or_else(|| {
                    trf!(
                        "closure adjustment: node {} not found",
                        "合龙调整：节点 {} 未找到",
                        a.node
                    )
                })?;
            let stage = |name: &str| {
                sm.stages
                    .iter()
                    .position(|s| s.name == name)
                    .ok_or_else(|| {
                        trf!(
                            "closure adjustment: stage '{name}' not found",
                            "合龙调整：施工阶段“{name}”未找到"
                        )
                    })
            };
            adj.push(structural_analysis::stage::ClosureAdjustment {
                name: a.kind.clone(),
                apply_stage: stage(&a.apply_stage)?,
                remove_stage: stage(&a.remove_stage)?,
                load: structural_analysis::stage::LoadPacket {
                    name: a.kind.clone(),
                    nodal: vec![(
                        node,
                        sm.nodal_in_node_frame(
                            node,
                            [a.force[0], a.force[1], a.force[2], 0.0, 0.0, 0.0],
                        ),
                    )],
                    member: Vec::new(),
                    initial: Vec::new(),
                },
                lower: None,
            });
        }
        let ones = vec![1.0; adj.len()];
        Ok(Some((sm.with_closure_adjustments(&adj, &ones), rows)))
    }

    /// P10b: staged model with the cable installation `method` (0 pretension
    /// load groups, 1 tensions, 2 unstressed lengths; values by member
    /// index, missing tension = 0).
    pub fn staged_model_with(
        &self,
        method: u8,
        values: &[(usize, crate::backward::CableInstallValue)],
    ) -> Result<Option<(StagedModel, Vec<TendonLossRow>)>, String> {
        let cs = self.construction();
        if cs.stages.is_empty() {
            return Ok(None);
        }
        cs.validate(self)?;
        // CSa: single CsPsData validation (Time Loads same-stage /
        // creep-path refusals included) before the staged solve.
        self.validate_cs_ps(self.loads())?;
        // CSb Pre-Composite: convert to equivalent composite
        // definitions effective at the members' activation stage
        // (the uniform list the composite solver path consumes);
        // a never-activated member is refused by name here.
        let effective_composite = self.effective_composite_sections()?;
        // IFb: dangling stage names / unbalanced f0 / released
        // ends error before the stage run, never silently skip.
        self.validate_initial_forces(true)?;
        cs.cable_install.validate()?;
        let first = self
            .load_cases()
            .first()
            .ok_or("Construction stage analysis needs at least one load case")?
            .id;
        // CSa: the staged base carries every boundary (stages
        // activate/deactivate them); Boundary Change / PostCS
        // filtering must not remove any here.
        let base = self
            .to_frame_model_for_case_no_boundary_change(first)
            .map_err(|e| e.message())?;
        let node_idx: HashMap<u32, usize> = self
            .nodes()
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.0, i))
            .collect();
        let mem_idx: HashMap<u32, usize> = self
            .members()
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id.0, i))
            .collect();
        let nm = self.members().len();

        // ── Time-dependent laws per member (via material links). ─────────
        // P9: with auto notional size, one law per (TD material, section).
        let mut laws: Vec<Arc<dyn TimeDependentLaw>> = Vec::new();
        // Key: (TD material name or "", section for h_auto,
        // override group or "").
        let mut law_of: HashMap<(String, Option<u32>, String), usize> = HashMap::new();
        let member_law: Vec<Option<usize>> = self
            .members()
            .iter()
            .map(|m| {
                let over = cs.creep_override_for(m.id.0).cloned();
                let td_pair = cs.member_td(self, m);
                if td_pair.is_none() && over.is_none() {
                    return None;
                }
                let (td, key_sec) = match td_pair {
                    Some((td, sec)) => (Some(td), sec),
                    None => (None, None),
                };
                let key = (
                    td.as_ref().map_or_else(String::new, |t| t.name.clone()),
                    key_sec,
                    over.as_ref().map_or_else(String::new, |o| o.group.clone()),
                );
                Some(*law_of.entry(key).or_insert_with(|| {
                    laws.push(Arc::new(LawAdapter { td, over }));
                    laws.len() - 1
                }))
            })
            .collect();

        // ── Boundaries. ──────────────────────────────────────────────────
        let mut boundaries = Vec::new();
        // node index → boundary indices (supports + springs).
        let mut at_node: HashMap<usize, Vec<usize>> = HashMap::new();
        for (nid, spec) in self.supports() {
            let n = node_idx[&nid.0];
            let d = spec.dofs();
            at_node.entry(n).or_default().push(boundaries.len());
            boundaries.push(StageBoundary::Fix {
                node: n,
                dofs: std::array::from_fn(|k| d[k].is_some()),
            });
        }
        for s in base.springs() {
            at_node.entry(s.node).or_default().push(boundaries.len());
            boundaries.push(StageBoundary::Spring(*s));
        }
        // CSa: links belong to a boundary group through either end
        // node (rigid: master or slave), so stage on/off lists and
        // the PostCS final state switch them like supports/springs.
        // Before CSa links were always active in stages even when
        // grouped — a silent ignore.  Removing a rigid link in a
        // stage is refused by the staged solver by name (its
        // constraint force is not tracked, partial).
        for l in base.links() {
            let idx = boundaries.len();
            let ends = match *l {
                structural_analysis::Link3D::Elastic { node_i, node_j, .. } => [node_i, node_j],
                structural_analysis::Link3D::Rigid { master, slave, .. } => [master, slave],
            };
            for n in ends {
                at_node.entry(n).or_default().push(idx);
            }
            boundaries.push(StageBoundary::Link(*l));
        }
        let group_bnd = |g: &str| -> Vec<usize> {
            let mut out: Vec<usize> = cs
                .boundary_groups
                .iter()
                .filter(|b| b.name == g)
                .flat_map(|b| b.ids.iter())
                .filter_map(|id| at_node.get(&node_idx[id]))
                .flatten()
                .copied()
                .collect();
            out.sort_unstable();
            out.dedup();
            out
        };
        let mut grouped_bnd = vec![false; boundaries.len()];
        for g in &cs.boundary_groups {
            for b in group_bnd(&g.name) {
                grouped_bnd[b] = true;
            }
        }

        // X4c: prescribed displacements do not enter the staged
        // solver — StageBoundary::Fix keeps only the restrained
        // mask, and a load packet carries forces, not specified
        // displacements / settlements.  A non-zero prescribed
        // value that would act (support active from stage 1 or
        // via a boundary group some stage switches on; load
        // group some stage switches on) used to be dropped
        // silently, so the stage results quietly lacked the
        // settlement effect.  Refuse by name instead (partial:
        // staged prescribed displacement is not supported);
        // zero values and never-activated definitions are legal.
        {
            const DOF: [&str; 6] = ["DX", "DY", "DZ", "RX", "RY", "RZ"];
            let used_bnd_groups: Vec<&str> = cs
                .stages
                .iter()
                .flat_map(|s| s.boundaries_on.iter().map(String::as_str))
                .collect();
            for (bi, (nid, spec)) in self.supports().iter().enumerate() {
                let acts = !grouped_bnd[bi]
                    || cs.boundary_groups.iter().any(|g| {
                        g.ids.contains(&nid.0) && used_bnd_groups.contains(&g.name.as_str())
                    });
                if !acts {
                    continue;
                }
                for (d, v) in spec.dofs().iter().enumerate() {
                    if let Some(v) = v
                        && *v != 0.0
                    {
                        return Err(trf!(
                            "construction stage analysis: support at node {} prescribes {} = {v} — staged analysis does not support prescribed support displacements (partial), so the value would be dropped; set it to 0 for the stage run or check the settlement effect with a static load case",
                            "施工阶段分析：节点 {} 支座指定 {} = {v}——阶段分析暂不支持支座强迫位移（partial），该值会被丢弃；阶段计算请置 0，或用静力工况核对沉降效应",
                            nid.0,
                            DOF[d]
                        ));
                    }
                }
            }
            let used_load_groups: Vec<&str> = cs
                .stages
                .iter()
                .flat_map(|s| s.loads_on.iter().map(String::as_str))
                .collect();
            for g in &cs.load_groups {
                if !used_load_groups.contains(&g.name.as_str()) {
                    continue;
                }
                for &c in &g.cases {
                    for sd in self.loads().settlements.iter().filter(|x| x.case == c) {
                        for (d, v) in sd.disp.iter().enumerate() {
                            if let Some(v) = v
                                && *v != 0.0
                            {
                                let case_name = self
                                    .load_case(LoadCaseId(c))
                                    .map_or_else(|| c.to_string(), |lc| lc.name.clone());
                                return Err(trf!(
                                    "construction stage analysis: load group '{}' case '{case_name}' specifies displacement {} = {v} at node {} — staged analysis does not support specified displacements / settlements (partial), so it would not enter the load packet; remove it from the load-group case or check the settlement effect with a static load case",
                                    "施工阶段分析：荷载组“{}”工况“{case_name}”指定位移 {} = {v}（节点 {}）——阶段分析暂不支持指定位移/沉降（partial），它不会进入荷载包；请从荷载组工况中移除，或用静力工况核对沉降效应",
                                    g.name,
                                    DOF[d],
                                    sd.node
                                ));
                            }
                        }
                    }
                }
            }
        }

        // ── Load packets: non-self-weight loads per load group. ──────────
        let mut packets: Vec<LoadPacket> = Vec::new();
        let mut lg_packet: HashMap<&str, usize> = HashMap::new();
        let mut lg_sw: HashMap<&str, bool> = HashMap::new();
        for g in &cs.load_groups {
            let mut pk = LoadPacket {
                name: g.name.clone(),
                ..Default::default()
            };
            let mut sw = false;
            for &c in &g.cases {
                let id = LoadCaseId(c);
                let case = self.load_case(id).ok_or("load case vanished")?;
                sw |= case.self_weight;
                let mut tmp = self.clone();
                tmp.set_case_self_weight(id, false)
                    .map_err(|e| e.message())?;
                let fm = tmp
                    .to_frame_model_for_case_no_boundary_change(id)
                    .map_err(|e| e.message())?;
                let mut nodal: HashMap<usize, [f64; 6]> = HashMap::new();
                for &(n, d, v) in fm.nodal_forces() {
                    nodal.entry(n).or_insert([0.0; 6])[d] += v;
                }
                let mut nodal: Vec<_> = nodal.into_iter().collect();
                nodal.sort_by_key(|(n, _)| *n);
                pk.nodal.extend(nodal);
                pk.member.extend(fm.member_loads().iter().copied());
            }
            lg_packet.insert(g.name.as_str(), packets.len());
            lg_sw.insert(g.name.as_str(), sw);
            packets.push(pk);
        }
        // Self-weight loads of every member (applied per activation).
        let sw_loads = self.self_weight_member_loads().map_err(|e| e.message())?;

        // ── Tendons. ─────────────────────────────────────────────────────
        let (tendons, tendon_names, loss_rows) = cs.tendons.stage_tendons(self, &base, cs)?;

        // ── Stages. ──────────────────────────────────────────────────────
        let sg_members = |g: &str| -> Vec<usize> {
            cs.structure_groups
                .iter()
                .filter(|s| s.name == g)
                .flat_map(|s| s.ids.iter())
                .filter_map(|id| mem_idx.get(id).copied())
                .collect()
        };
        let mut grouped_mem = vec![false; nm];
        for g in &cs.structure_groups {
            for m in sg_members(&g.name) {
                grouped_mem[m] = true;
            }
        }
        let mut stages = Vec::new();
        let mut active = vec![false; nm];
        let mut lg_active: HashMap<&str, bool> = HashMap::new();
        // X4b (item 8): members whose self weight is currently
        // acting, per load group.  The old bookkeeping tracked
        // applied self-weight *packets* and deactivated them all
        // at loads-off; a member removed (release removes its
        // self-weight effect) and reinstalled while the group
        // stayed on got a second self-weight packet, so loads-off
        // subtracted its self weight twice.  Tracking the acting
        // set instead: removal clears the member, reinstallation
        // reapplies once, loads-off subtracts exactly the acting
        // set.
        let mut sw_on: HashMap<&str, Vec<bool>> = HashMap::new();
        for (si, s) in cs.stages.iter().enumerate() {
            let mut st = ConstructionStage {
                name: s.name.clone(),
                duration: s.duration,
                extra_steps: s.extra_steps.clone(),
                ..Default::default()
            };
            let mut newly = Vec::new();
            if si == 0 {
                let age0 = s.elements_on.first().map_or(28.0, |a| a.age);
                for (m, &grouped) in grouped_mem.iter().enumerate().take(nm) {
                    if !grouped {
                        st.activate_members.push((m, age0));
                        newly.push(m);
                    }
                }
                for (b, g) in grouped_bnd.iter().enumerate() {
                    if !g {
                        st.activate_boundaries.push(b);
                    }
                }
            }
            for g in &s.elements_off {
                for m in sg_members(g) {
                    if active[m] {
                        st.deactivate_members.push(m);
                        active[m] = false;
                        // The removal release removes the member's
                        // self-weight effect with it (X4b).
                        for on in sw_on.values_mut() {
                            on[m] = false;
                        }
                    }
                }
            }
            for a in &s.elements_on {
                for m in sg_members(&a.group) {
                    if !active[m] && !newly.contains(&m) {
                        st.activate_members.push((m, a.age));
                        newly.push(m);
                    }
                }
            }
            for &m in &newly {
                active[m] = true;
            }
            for g in &s.boundaries_off {
                st.deactivate_boundaries.extend(group_bnd(g));
            }
            for g in &s.boundaries_on {
                st.activate_boundaries.extend(group_bnd(g));
            }
            // Self-weight packet of the given members.
            let sw_of = |members: &[usize], name: &str| -> LoadPacket {
                LoadPacket {
                    name: name.to_string(),
                    nodal: Vec::new(),
                    member: members
                        .iter()
                        .flat_map(|&m| sw_loads[m].iter().copied())
                        .collect(),
                    initial: Vec::new(),
                }
            };
            for g in &s.loads_off {
                if lg_active.insert(g.as_str(), false) == Some(true) {
                    st.deactivate_loads.push(lg_packet[g.as_str()]);
                    // Subtract exactly the self weight still
                    // acting (X4b), as an explicit negative
                    // packet — never the historical packet list.
                    let acting: Vec<usize> = sw_on
                        .get(g.as_str())
                        .map(|on| (0..nm).filter(|&m| on[m]).collect())
                        .unwrap_or_default();
                    if let Some(on) = sw_on.get_mut(g.as_str()) {
                        on.iter_mut().for_each(|v| *v = false);
                    }
                    let pk = sw_of(&acting, g).scaled(-1.0);
                    if !pk.member.is_empty() {
                        st.activate_loads.push(packets.len());
                        packets.push(pk);
                    }
                }
            }
            // Self weight of newly activated members for already
            // active groups (only members not already acting).
            let active_groups: Vec<&str> = lg_active
                .iter()
                .filter(|(g, on)| **on && lg_sw[*g])
                .map(|(g, _)| *g)
                .collect();
            for g in active_groups {
                let on = sw_on.entry(g).or_insert_with(|| vec![false; nm]);
                let todo: Vec<usize> = newly.iter().copied().filter(|&m| !on[m]).collect();
                for &m in &todo {
                    on[m] = true;
                }
                let pk = sw_of(&todo, g);
                if !pk.member.is_empty() {
                    st.activate_loads.push(packets.len());
                    packets.push(pk);
                }
            }
            for g in &s.loads_on {
                if lg_active.insert(g.as_str(), true) != Some(true) {
                    st.activate_loads.push(lg_packet[g.as_str()]);
                    if lg_sw[g.as_str()] {
                        let on = sw_on.entry(g.as_str()).or_insert_with(|| vec![false; nm]);
                        let todo: Vec<usize> = (0..nm).filter(|&m| active[m] && !on[m]).collect();
                        for &m in &todo {
                            on[m] = true;
                        }
                        let pk = sw_of(&todo, g);
                        if !pk.member.is_empty() {
                            st.activate_loads.push(packets.len());
                            packets.push(pk);
                        }
                    }
                }
            }
            for t in &s.tendons_on {
                if let Some(k) = tendon_names.iter().position(|n| n == t) {
                    st.activate_tendons.push(k);
                }
            }
            // IFb Initial Element Forces (CS): entries naming
            // this stage apply as increments here (active-member
            // check in the staged solver).
            {
                let ifd = &self.loads().initial_forces;
                for e in ifd.stage_entries() {
                    if e.stage.as_deref() == Some(s.name.as_str()) {
                        if let Some(&mi) = mem_idx.get(&e.member) {
                            st.initial_forces.push((mi, ifd.effective_f0(e)));
                        }
                    }
                }
            }
            stages.push(st);
        }
        // CSa Time Loads: solver groups from the single CsPsData
        // block (validation above has refused same-stage activation
        // and the Creep-source overlap by name; solver re-checks).
        let time_loads: Vec<TimeLoadGroup> = self
            .loads()
            .cs_ps
            .time_loads
            .iter()
            .map(|t| TimeLoadGroup {
                name: t.name.clone(),
                members: sg_members(&t.group),
                age_offset_days: t.age_offset_days,
            })
            .collect();
        for (si, s) in cs.stages.iter().enumerate() {
            stages[si].activate_time_loads = self
                .loads()
                .cs_ps
                .time_loads
                .iter()
                .enumerate()
                .filter(|(_, t)| t.stage == s.name)
                .map(|(i, _)| i)
                .collect();
        }
        // Creep-path bookkeeping for the solver-side mutual
        // exclusion: members already taking creep from a named
        // Creep source (creep-coefficient override group).
        let creep_sources: Vec<Option<String>> = if cs.creep_overrides.is_empty() {
            Vec::new()
        } else {
            self.members()
                .iter()
                .map(|m| {
                    cs.creep_override_for(m.id.0)
                        .map(|o| format!("Creep Coefficient group '{}'", o.group))
                })
                .collect()
        };
        let control = StageControl {
            creep: cs.control.creep,
            shrinkage: cs.control.shrinkage,
            auto_steps: cs.control.auto_steps.max(1),
        };
        let tendons: Vec<StageTendon> = if cs.control.tendon_time_losses {
            tendons
        } else {
            tendons
                .into_iter()
                .map(|t| StageTendon {
                    remaining: Vec::new(),
                    span_remaining: Vec::new(),
                    ..t
                })
                .collect()
        };
        let cable_members: Vec<bool> = self
            .members()
            .iter()
            .map(|m| self.cable().element(m.id.0).is_some())
            .collect();
        // ── CSb Composite Sections for Construction Stage. ───────────────
        // Assembled from the single CsPsData block.  An incomplete
        // definition refuses the stage run by name (never silently
        // ignored); part 1 must match the element's own material /
        // section values, because pre-effective increments and the
        // element's self-weight packet already carry part 1 — a
        // different part 1 would make the history section and the
        // steel self weight ambiguous.  The transformed section
        // scales part 2 to part 1's moduli (A/Iy/Iz by E2/E1, J by
        // G2/G1, shear areas by E2/E1 — partial, coaxial parts).
        let composite_sections: Vec<StageCompositeSection> = {
            let mut out = Vec::new();
            // Wet-concrete direction: the self-weight direction of
            // the first self-weight case (unit vector; the case
            // factor is not applied — the wet-concrete factor is
            // the definition's own coefficient), default -Z.
            let wet_dir = {
                let v = self
                    .load_cases()
                    .iter()
                    .find(|c| c.self_weight)
                    .map(|c| c.self_weight_vector())
                    .unwrap_or(crate::edit_model::GRAVITY_DIR);
                let n = v[0].hypot(v[1]).hypot(v[2]);
                if n.is_finite() && n > 1e-12 {
                    [v[0] / n, v[1] / n, v[2] / n]
                } else {
                    crate::edit_model::GRAVITY_DIR
                }
            };
            let shear_on = self.loads().analysis.structure.shear_deformation;
            for c in &effective_composite {
                let mi = mem_idx[&c.member];
                let missing: Vec<&str> = [
                    ("part 1 material", c.part1_material.is_none()),
                    ("part 1 section", c.part1_section.is_none()),
                    ("part 2 material", c.part2_material.is_none()),
                    ("part 2 section", c.part2_section.is_none()),
                    ("effective stage", c.effective_stage.trim().is_empty()),
                ]
                .into_iter()
                .filter(|(_, m)| *m)
                .map(|(w, _)| w)
                .collect();
                if !missing.is_empty() {
                    return Err(trf!(
                        "composite section '{}' (element {}): incomplete definition — missing {}; construction-stage analysis refuses to run instead of silently ignoring it; complete the definition or remove it",
                        "组合截面 '{}'（单元 {}）：定义不完整——缺 {}；施工阶段分析拒绝运行而非静默忽略；请补全定义或删除",
                        c.name,
                        c.member,
                        missing.join(", ")
                    ));
                }
                // Dangling references were refused by validate_cs_ps.
                let mat = |id: Option<u32>| {
                    self.materials()
                        .iter()
                        .find(|m| Some(m.id.0) == id)
                        .expect("validated material")
                };
                let sec = |id: Option<u32>| {
                    self.sections()
                        .iter()
                        .find(|x| Some(x.id.0) == id)
                        .expect("validated section")
                };
                let (m1, s1, m2, s2) = (
                    mat(c.part1_material),
                    sec(c.part1_section),
                    mat(c.part2_material),
                    sec(c.part2_section),
                );
                let member = &self.members()[mi];
                let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0);
                let mismatched: Vec<&str> = [
                    ("E", !close(m1.e, member.section.E())),
                    ("G", !close(m1.g, member.section.G())),
                    ("density", !close(m1.density, member.density)),
                    ("A", !close(s1.values.area, member.section.area())),
                    ("Iy", !close(s1.values.iy, member.section.iy())),
                    ("Iz", !close(s1.values.iz, member.section.iz())),
                    ("J", !close(s1.values.j, member.section.j())),
                ]
                .into_iter()
                .filter(|(_, m)| *m)
                .map(|(w, _)| w)
                .collect();
                if !mismatched.is_empty() {
                    return Err(trf!(
                        "composite section '{}' (element {}): part 1 does not match the element's own material / section ({}) — pre-effective increments and the element's self-weight packet already carry part 1, so a different part 1 is ambiguous; assign the part 1 material / section to the element or change the definition",
                        "组合截面 '{}'（单元 {}）：部分 1 与单元自身材料/截面不一致（{}）——生效前增量与单元自重包已含部分 1，不同的部分 1 会造成歧义；请将部分 1 材料/截面赋给单元或修改定义",
                        c.name,
                        c.member,
                        mismatched.join(", ")
                    ));
                }
                if self
                    .member_taper(member)
                    .map_err(|e| e.message())?
                    .is_some()
                {
                    return Err(trf!(
                        "composite section '{}' (element {}): tapered (non-prismatic) elements do not support a composite section (partial) — the transformed section is prismatic; split the element or remove the definition",
                        "组合截面 '{}'（单元 {}）：变截面单元不支持组合截面（partial）——换算截面为等截面；请拆分单元或删除定义",
                        c.name,
                        c.member
                    ));
                }
                if cable_members[mi] {
                    return Err(trf!(
                        "composite section '{}' (element {}): cable / truss elements do not support a composite section",
                        "组合截面 '{}'（单元 {}）：索/桁架单元不支持组合截面",
                        c.name,
                        c.member
                    ));
                }
                if !(m2.e.is_finite() && m2.e > 0.0)
                    || !(m2.g.is_finite() && m2.g > 0.0)
                    || !(m2.density.is_finite() && m2.density >= 0.0)
                    || [s2.values.area, s2.values.iy, s2.values.iz, s2.values.j]
                        .iter()
                        .any(|v| !(v.is_finite() && *v > 0.0))
                {
                    return Err(trf!(
                        "composite section '{}' (element {}): part 2 material / section values must be positive (E, G, A, Iy, Iz, J) with density ≥ 0",
                        "组合截面 '{}'（单元 {}）：部分 2 材料/截面数值必须为正（E、G、A、Iy、Iz、J），密度 ≥ 0",
                        c.name,
                        c.member
                    ));
                }
                let effective_stage = cs
                    .stages
                    .iter()
                    .position(|st| st.name == c.effective_stage)
                    .expect("validated effective stage");
                let ne = m2.e / m1.e;
                let ng = m2.g / m1.g;
                // Shear areas: part 1 as the base model carries it
                // (global shear-deformation switch already applied),
                // part 2 scaled by E2/E1 (partial — not G2/G1).
                let as1 = base
                    .member(mi)
                    .map(|e| e.section().shear_areas())
                    .unwrap_or([0.0; 2]);
                let as2 = if shear_on { s2.shear_areas() } else { [0.0; 2] };
                let section = FrameSection3D::new(
                    m1.e,
                    m1.g,
                    s1.values.area + ne * s2.values.area,
                    s1.values.iy + ne * s2.values.iy,
                    s1.values.iz + ne * s2.values.iz,
                    s1.values.j + ng * s2.values.j,
                )
                .and_then(|x| x.with_shear_areas(as1[0] + ne * as2[0], as1[1] + ne * as2[1]))
                .map_err(|e| {
                    trf!(
                        "composite section '{}' (element {}): transformed section is invalid: {e}",
                        "组合截面 '{}'（单元 {}）：换算截面无效：{e}",
                        c.name,
                        c.member
                    )
                })?;
                // Wet-concrete self weight: density2 * A2 * g *
                // factor along the self-weight direction, resolved
                // into the element's local axes.  The element's own
                // self-weight packet already carries part 1, so
                // only part 2 is added here (no double count).
                let w = m2.density * self.gravity() * s2.values.area * c.wet_concrete_factor;
                let mut wet_loads = Vec::new();
                if w != 0.0 {
                    let el = base.member(mi).expect("member in base model");
                    let pi = self.nodes()[el.node_i()].clone();
                    let pj = self.nodes()[el.node_j()].clone();
                    let (ax, ay, az) = el
                        .local_axes((pi.x, pi.y, pi.z), (pj.x, pj.y, pj.z))
                        .map_err(|e| e.to_string())?;
                    let q = [wet_dir[0] * w, wet_dir[1] * w, wet_dir[2] * w];
                    let dot = |a: [f64; 3]| q[0] * a[0] + q[1] * a[1] + q[2] * a[2];
                    let (qx, qy, qz) = (dot(ax), dot(ay), dot(az));
                    if qx != 0.0 {
                        wet_loads.push(FrameMemberLoad::UniformAxial {
                            member_idx: mi,
                            q_x: qx,
                        });
                    }
                    if qy != 0.0 {
                        wet_loads.push(FrameMemberLoad::UniformY {
                            member_idx: mi,
                            q_y: qy,
                        });
                    }
                    if qz != 0.0 {
                        wet_loads.push(FrameMemberLoad::UniformZ {
                            member_idx: mi,
                            q_z: qz,
                        });
                    }
                }
                out.push(StageCompositeSection {
                    name: format!("{} (element {})", c.name, c.member),
                    member: mi,
                    effective_stage,
                    section,
                    wet_bearer: match c.wet_concrete_bearer {
                        crate::cs_ps::WetConcreteBearer::SteelPart => SolverWetBearer::SteelPart,
                        crate::cs_ps::WetConcreteBearer::CompositeSection => {
                            SolverWetBearer::CompositeSection
                        }
                    },
                    wet_loads,
                });
            }
            out
        };

        if method != 0 {
            // P10b: cables of structure groups are installed by tension /
            // unstressed length; pretension-only load groups are skipped.
            let pt_cases: std::collections::HashSet<u32> =
                self.cable().pretensions.iter().map(|p| p.case).collect();
            let skip: Vec<usize> = cs
                .load_groups
                .iter()
                .filter(|g| !g.cases.is_empty() && g.cases.iter().all(|c| pt_cases.contains(c)))
                .filter_map(|g| lg_packet.get(g.name.as_str()).copied())
                .collect();
            let val: HashMap<usize, crate::backward::CableInstallValue> =
                values.iter().copied().collect();
            for (si, st) in stages.iter_mut().enumerate() {
                st.activate_loads.retain(|p| !skip.contains(p));
                st.deactivate_loads.retain(|p| !skip.contains(p));
                if si == 0 {
                    // Ungrouped cables stay stress-free members of stage 0.
                    continue;
                }
                let (cab, rest): (Vec<_>, Vec<_>) = st
                    .activate_members
                    .drain(..)
                    .partition(|(m, _)| cable_members[*m]);
                st.activate_members = rest;
                for (m, _) in cab {
                    let v = val.get(&m).copied().unwrap_or_default();
                    if method == 1 {
                        st.tension_members.push((m, v.force));
                    } else {
                        if v.l0 <= 0.0 {
                            return Err(trf!(
                                "stage '{}': cable {} has no unstressed length — run the backward analysis and apply it first",
                                "施工阶段 '{}'：索 {} 无无应力长度 — 请先运行倒拆分析并应用结果",
                                st.name,
                                self.members()[m].id.0
                            ));
                        }
                        st.unstressed_members.push((m, v.l0));
                    }
                }
            }
        }
        Ok(Some((
            StagedModel {
                base,
                laws,
                member_law,
                boundaries,
                packets,
                tendons,
                time_loads,
                creep_sources,
                stages,
                control,
                cable_members,
                composite_sections,
            },
            loss_rows,
        )))
    }

    /// Run the construction-stage analysis (`None` without stages).
    pub fn run_stages(&self) -> Result<Option<StageResults>, String> {
        let Some((sm, tendon_losses)) = self.staged_model()? else {
            return Ok(None);
        };
        let result = sm
            .analyze()
            .map_err(|e| trf!("construction stage analysis: {e}", "施工阶段分析：{e}"))?;
        let mut birth: Vec<Option<(f64, f64)>> = vec![None; self.members().len()];
        for (si, st) in sm.stages.iter().enumerate() {
            let Some(t0) = result.steps.iter().find(|s| s.stage == si).map(|s| s.time) else {
                continue;
            };
            for &(m, age) in &st.activate_members {
                if let Some(b) = birth.get_mut(m)
                    && b.is_none()
                {
                    *b = Some((t0, age));
                }
            }
        }
        // CSa Time Load offsets per member: (application global
        // time = the activating stage's start, offset days).
        let mut time_load_offsets: Vec<Option<(f64, f64)>> = vec![None; self.members().len()];
        for (si, st) in sm.stages.iter().enumerate() {
            let Some(t0) = result.steps.iter().find(|s| s.stage == si).map(|s| s.time) else {
                continue;
            };
            for &gi in &st.activate_time_loads {
                let g = &sm.time_loads[gi];
                for &m in &g.members {
                    if let Some(slot) = time_load_offsets.get_mut(m) {
                        *slot = Some((t0, g.age_offset_days));
                    }
                }
            }
        }
        let end = result
            .stage_ends
            .last()
            .ok_or("construction stage analysis produced no stage")?;
        let mut cs_cases: Vec<(String, FrameAnalysisResult3D)> = StageSource::ALL[..5]
            .iter()
            .map(|s| {
                (
                    CS_CASES[*s as usize].to_string(),
                    result.to_result(&end.by_source[*s as usize]),
                )
            })
            .collect();
        let last = result.steps.last().ok_or("no step")?;
        // Summation = total of every source, Initial included by
        // default (design taking Summation includes it).
        cs_cases.push((CS_CASES[5].to_string(), result.to_result(&last.total)));
        cs_cases.push((
            CS_CASES[6].to_string(),
            result.to_result(&end.by_source[StageSource::Initial as usize]),
        ));
        let active = result
            .stage_ends
            .iter()
            .map(|e| e.active_members.clone())
            .collect();
        let solver_warnings = result.warnings.clone();
        let has_tendon_losses = !tendon_losses.is_empty();
        Ok(Some(StageResults {
            stage_names: self
                .construction()
                .stages
                .iter()
                .map(|s| s.name.clone())
                .collect(),
            result,
            cs_cases,
            tendon_losses,
            active,
            birth,
            time_load_offsets,
            warnings: {
                // X4b: solver warnings (dropped load-group /
                // tendon loads, spring/link release skips,
                // reactivation) surface on the result face.
                let mut w: Vec<String> = Vec::new();
                if !self.boundary().linear_constraints.is_empty() {
                    w.push(trf!(
                        "{} linear constraint(s) ignored in construction stages (partial: stages activate boundary groups only)",
                        "施工阶段忽略 {} 个线性约束（partial：阶段仅激活边界组）",
                        self.boundary().linear_constraints.len()
                    ));
                }
                // X2: external ducts are computed as internal tendons;
                // warn for every referenced property so the stage
                // report cannot silently carry external-tendon losses.
                {
                    let ifd = &self.loads().initial_forces;
                    if ifd.geometric_active() {
                        if let Some(warn) =
                            ifd.not_followed_warning("construction stages", "施工阶段")
                        {
                            w.push(warn);
                        }
                    } else if ifd.equilibrium_active() {
                        if !ifd.baseline_entries().is_empty() {
                            w.push(trf!(
                                "initial forces: {} baseline (no-stage) entr(ies) do not enter the construction-stage analysis — stage results do not include them; tag entries with a stage name for Initial Element Forces (CS)",
                                "初始力：{} 条基准（无阶段名）条目不进入施工阶段分析——阶段结果不含它们；如需 Initial Element Forces (CS) 请给条目标注阶段名",
                                ifd.baseline_entries().len()
                            ));
                        }
                        if !ifd.stage_entries().is_empty() {
                            w.push(trf!(
                                "initial forces: {} CS entr(ies) applied in their named stage under the Initial source; Summation (CS) and design include them by default; later stages redistribute / relax them (not held constant). Fill the force at application time, not the final force",
                                "初始力：{} 条 CS 条目在指定阶段以 Initial 来源施加；Summation (CS) 与设计默认包含；后续阶段会重分布/松弛（不维持恒定）。请填施加时内力，不要填最终内力",
                                ifd.stage_entries().len()
                            ));
                        }
                    }
                }
                let td = &self.construction().tendons;
                for p in &td.properties {
                    if td.profiles.iter().any(|t| t.property == p.name) {
                        if let Some(warn) = p.external_duct_warning() {
                            w.push(warn);
                        }
                        // Registry 130: state the σpc basis next
                        // to the tendon loss table / stage report.
                        if has_tendon_losses {
                            w.push(p.sigma_pc_mode_line());
                        }
                    }
                }
                if !self.loads().cs_ps.time_loads.is_empty() {
                    w.push(trf!(
                        "Time Loads: {} group(s) apply a one-off age_offset_days to their members' age clock (creep / shrinkage / modulus; stage durations stay the single source of elapsed time, no double counting); the increments land in the Creep / Shrinkage sources, included in Summation (CS) and design by default (partial: native Time Loads semantics unverified)",
                        "时间荷载：{} 个组对构件龄期时钟施加一次性 age_offset_days（徐变/收缩/弹模；阶段时长为流逝时间的单一数据源，不双计）；增量计入 Creep / Shrinkage 来源，Summation (CS) 与设计默认包含（partial：原生 Time Loads 语义未核实）",
                        self.loads().cs_ps.time_loads.len()
                    ));
                }
                // CSb Tendon Location: eccentricity-reference
                // caliber stated by name for tendons stressed
                // at/after the composite section is effective
                // (equivalent loads not recomputed, partial).
                w.extend(self.tendon_location_warnings());
                w.extend(solver_warnings);
                w
            },
        }))
    }
}

/// P8 demo: the P7 30+40+30 m girder built span by span (three stages of
/// 14 d, one parabolic tendon per span stressed with its span), then the
/// pavement and 10 years of creep and shrinkage.  JTG C50, RH 80 %.
pub fn p8_demo_bridge() -> EditModel {
    use crate::edit_model::MemberUniformLoad3D;
    use crate::prestress_data::{TendonProfileDef, TendonProperty};
    let mut m = crate::moving::p7_demo_bridge();
    let row = crate::properties::material_db_lookup("JTG 3362-2018", "C50").expect("C50 row");
    let mid = m
        .add_material(crate::properties::MaterialProp::from_db(
            m.next_material_id(),
            row,
        ))
        .unwrap();
    let ids: Vec<crate::edit_model::MemberId> = m.members().iter().map(|x| x.id).collect();
    m.assign_properties(&ids, Some(mid), None).unwrap();
    let sidl = m.add_load_case("SIDL").unwrap();
    m.set_active_case(sidl).unwrap();
    for id in &ids {
        // Pavement + barriers ≈ 45 kN/m, downward (local z = global +Y).
        m.set_member_uniform_load(
            *id,
            MemberUniformLoad3D {
                qx: 0.0,
                qy: 0.0,
                qz: -45.0e3,
            },
        )
        .unwrap();
    }
    m.set_active_case(LoadCaseId(0)).unwrap();
    let node_at = |m: &EditModel, x: f64| {
        m.nodes()
            .iter()
            .find(|n| (n.x - x).abs() < 1e-6)
            .map(|n| n.id.0)
            .unwrap()
    };
    let (n0, n30, n70, n100) = (
        node_at(&m, 0.0),
        node_at(&m, 30.0),
        node_at(&m, 70.0),
        node_at(&m, 100.0),
    );
    let span = |a: f64, b: f64| -> Vec<u32> {
        m.members()
            .iter()
            .filter(|e| {
                let xi = m.node(e.node_i).unwrap().x;
                xi >= a - 1e-6 && xi < b - 1e-6
            })
            .map(|e| e.id.0)
            .collect()
    };
    let (s1, s2, s3) = (span(0.0, 30.0), span(30.0, 70.0), span(70.0, 100.0));
    let dl = m.load_cases()[0].id.0;
    m.edit_loads(|l| {
        let c = &mut l.stage;
        for (n, ids) in [("S1", &s1), ("S2", &s2), ("S3", &s3)] {
            c.structure_groups.push(NamedGroup {
                name: n.into(),
                ids: ids.clone(),
            });
        }
        for (n, ids) in [("B1", vec![n0, n30]), ("B2", vec![n70]), ("B3", vec![n100])] {
            c.boundary_groups.push(NamedGroup {
                name: n.into(),
                ids,
            });
        }
        c.load_groups.push(LoadGroup {
            name: "Self weight".into(),
            cases: vec![dl],
        });
        c.load_groups.push(LoadGroup {
            name: "Pavement".into(),
            cases: vec![sidl.0],
        });
        c.td_materials.push(crate::prestress_data::TdMaterial {
            name: "C50 (JTG)".into(),
            h_mm: 400.0,
            ..Default::default()
        });
        c.td_links.push((mid.0, "C50 (JTG)".into()));
        c.tendons.properties.push(TendonProperty {
            name: "15.2-19 x4".into(),
            area: 4.0 * 19.0 * 140.0e-6,
            ..Default::default()
        });
        for (n, ids, l) in [("T1", &s1, 30.0), ("T2", &s2, 40.0), ("T3", &s3, 30.0)] {
            c.tendons.profiles.push(TendonProfileDef {
                name: n.into(),
                property: "15.2-19 x4".into(),
                members: ids.clone(),
                // Eccentricity along local z (up): 0.9 m below the centroid.
                axis: 2,
                points: vec![[0.0, 0.0], [l / 2.0, -0.9], [l, 0.0]],
                jacking: 2,
                ..Default::default()
            });
        }
        let st = |name: &str, dur: f64, g: &str, b: &str, t: &str| StageDef {
            name: name.into(),
            duration: dur,
            elements_on: vec![GroupActivation {
                group: g.into(),
                age: 7.0,
            }],
            boundaries_on: vec![b.into()],
            tendons_on: vec![t.into()],
            ..Default::default()
        };
        let mut cs1 = st("CS1", 14.0, "S1", "B1", "T1");
        cs1.loads_on.push("Self weight".into());
        c.stages.push(cs1);
        c.stages.push(st("CS2", 14.0, "S2", "B2", "T2"));
        c.stages.push(st("CS3", 14.0, "S3", "B3", "T3"));
        c.stages.push(StageDef {
            name: "CS4 (10 years)".into(),
            duration: 3650.0,
            loads_on: vec!["Pavement".into()],
            ..Default::default()
        });
    })
    .unwrap();
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_state::{ActiveResult, Project};

    #[test]
    fn x2_creep_override_law_validation_and_effect() {
        // Law: scale and constant modes.
        let o = CreepOverride {
            group: "G".into(),
            mode: 0,
            value: 2.0,
        };
        assert_eq!(o.apply(1.5, 100.0, 7.0), 3.0);
        let c = CreepOverride {
            group: "G".into(),
            mode: 1,
            value: 1.8,
        };
        assert_eq!(c.apply(0.3, 100.0, 7.0), 1.8);
        assert_eq!(c.apply(0.3, 7.0, 7.0), 0.0);
        let law = LawAdapter {
            td: None,
            over: Some(c.clone()),
        };
        assert_eq!(law.creep(50.0, 10.0), 1.8);
        assert_eq!(law.shrinkage(50.0), 0.0);
        assert_eq!(law.modulus_ratio(50.0), 1.0);

        // Validation: unknown group / duplicate / bad value refused.
        let base = p8_demo_bridge();
        let g0 = base.construction().structure_groups[0].name.clone();
        let mut m = base.clone();
        {
            let mut c = m.clone();
            c.edit_loads(|l| {
                l.stage.creep_overrides = vec![CreepOverride {
                    group: "nope".into(),
                    ..Default::default()
                }]
            })
            .unwrap();
            assert!(c.construction().validate(&c).is_err());
        }
        {
            let mut c = m.clone();
            c.edit_loads(|l| {
                l.stage.creep_overrides = vec![
                    CreepOverride {
                        group: g0.clone(),
                        ..Default::default()
                    },
                    CreepOverride {
                        group: g0.clone(),
                        ..Default::default()
                    },
                ]
            })
            .unwrap();
            assert!(c.construction().validate(&c).is_err());
        }
        {
            let mut c = m.clone();
            c.edit_loads(|l| {
                l.stage.creep_overrides = vec![CreepOverride {
                    group: g0.clone(),
                    mode: 0,
                    value: 11.0,
                }]
            })
            .unwrap();
            assert!(c.construction().validate(&c).is_err());
        }

        // Effect: scaling φ of one group changes the creep case.
        let run = |m: EditModel| {
            let mut p = Project::empty();
            p.load_model("p8".into(), m);
            p.solve().unwrap();
            let st = p.analysis.as_ref().unwrap().stages.clone().unwrap();
            st.cs_cases[2].1.member_end_forces[10][4]
        };
        let f_base = run(base.clone());
        m.edit_loads(|l| {
            l.stage.creep_overrides = vec![CreepOverride {
                group: g0.clone(),
                mode: 0,
                value: 2.0,
            }]
        })
        .unwrap();
        m.construction().validate(&m).unwrap();
        assert_eq!(
            m.construction()
                .creep_override_for(base.construction().structure_groups[0].ids[0])
                .map(|o| o.value),
            Some(2.0)
        );
        let f_over = run(m);
        assert!(
            (f_over - f_base).abs() > 1e-3 * f_base.abs().max(1.0),
            "override must change creep forces: {f_base} vs {f_over}"
        );
    }

    #[test]
    fn demo_bridge_stages_run_and_round_trip() {
        let m = p8_demo_bridge();
        let s = serde_json::to_string(&m.loads().stage).unwrap();
        let back: ConstructionData = serde_json::from_str(&s).unwrap();
        assert_eq!(&back, m.construction());
        // Old projects: no `stage` key.
        let old: crate::loads::LoadsData = serde_json::from_str("{}").unwrap();
        assert!(old.stage.is_default());
        let mut p = Project::empty();
        p.load_model("p8".into(), m);
        p.solve().unwrap();
        let a = p.analysis.as_ref().unwrap();
        let st = a.stages.as_ref().unwrap();
        assert_eq!(st.stage_last_steps().len(), 4);
        assert_eq!(st.cs_cases.len(), 7);
        // Stage 1: only span 1 active.
        assert!(st.active[0].iter().filter(|x| **x).count() == 6);
        assert!(st.active[3].iter().all(|x| *x));
        // Summation = sum of the sources (index 4 = My, vertical bending
        // with the Civil NX axes: local z up).
        let sum = &st.cs_cases[5].1;
        let parts: f64 = (0..5)
            .map(|k| st.cs_cases[k].1.member_end_forces[10][4])
            .sum::<f64>()
            + st.cs_cases[6].1.member_end_forces[10][4];
        assert!(
            (parts - sum.member_end_forces[10][4]).abs()
                < 1e-6 * sum.member_end_forces[10][4].abs().max(1.0)
        );
        // Creep changes the forces of this indeterminate girder.
        assert!(st.cs_cases[2].1.member_end_forces[10][4].abs() > 1.0);
        // Tendon losses: friction + anchorage at every station, final < transfer.
        assert!(!st.tendon_losses.is_empty());
        for r in &st.tendon_losses {
            assert!(r.final_stress < r.after_es && r.after_es <= r.after_anchorage + 1e-6);
        }
        eprintln!("first rows {:?}", &st.tendon_losses[..2]);
        // Registry 130: the σpc basis is stated in the stage
        // report warnings (default = prestress alone).
        assert!(
            st.warnings.iter().any(|w| w.contains("sigma_pc")
                && (w.contains("prestress alone") || w.contains("仅预应力"))),
            "warnings {:?}",
            st.warnings
        );
        // Stage step selectable for display.
        p.set_active_dynamic(ActiveResult::Stage, 0);
        assert!(p.analysis_result().is_some());
        p.set_active_dynamic(ActiveResult::CsCase, 5);
        assert!(p.analysis_result().is_some());
    }

    #[test]
    fn linear_constraints_ignored_in_stages_with_warning() {
        use crate::boundary::{LinearConstraint, LinearConstraintTerm};
        let mut m = p8_demo_bridge();
        let (a, b) = (m.nodes()[0].id.0, m.nodes()[1].id.0);
        m.edit_boundary(|d| {
            let id = d.alloc_linear_constraint_id();
            d.linear_constraints.push(LinearConstraint {
                id,
                slave_node: b,
                slave_dof: 2,
                terms: vec![LinearConstraintTerm {
                    node: a,
                    dof: 2,
                    coeff: 1.0,
                }],
                ..Default::default()
            });
        })
        .unwrap();
        let st = m.run_stages().unwrap().unwrap();
        assert!(
            st.warnings.iter().any(|w| w.contains("linear constraint")),
            "{:?}",
            st.warnings
        );
    }

    #[test]
    fn validation_errors() {
        let m = p8_demo_bridge();
        let mut c = m.construction().clone();
        c.stages[0].elements_on[0].group = "nope".into();
        assert!(c.validate(&m).is_err());
        let mut c = m.construction().clone();
        c.stages[1].extra_steps = vec![99.0];
        assert!(c.validate(&m).is_err());
        let mut c = m.construction().clone();
        c.tendons.profiles[0].points.pop();
        assert!(c.validate(&m).is_err());
        let mut c = m.construction().clone();
        c.tendons.properties[0].con_ratio = 0.9;
        assert!(c.validate(&m).is_err());
    }

    /// CSa Time Loads (integrated): the single CsPsData store,
    /// data-layer validation (same-stage and Creep-source mutual
    /// exclusion refused by name at the edit), solver glue reading
    /// `cs_ps.time_loads`, provenance, and the Summation/design
    /// source mapping.
    #[test]
    fn csa3_time_loads_validation_glue_and_mapping() {
        use crate::cs_ps::TimeLoadEntry;
        let base = p8_demo_bridge();
        // S1 activates in CS1, so a Time Load on S1 in CS4 is legal.
        let def = |stage: &str| TimeLoadEntry {
            name: "TL-S1".into(),
            group: "S1".into(),
            stage: stage.into(),
            age_offset_days: 200.0,
        };
        let mut m = base.clone();
        m.edit_loads(|l| l.cs_ps.time_loads = vec![def("CS4 (10 years)")])
            .unwrap();
        m.validate_cs_ps(m.loads()).unwrap();
        // Glue: solver group + activation stage + ages shifted once.
        let (sm, _rows) = m.staged_model().unwrap().unwrap();
        assert_eq!(sm.time_loads.len(), 1);
        assert_eq!(sm.time_loads[0].age_offset_days, 200.0);
        assert_eq!(sm.stages[3].activate_time_loads, vec![0]);
        let st = m.run_stages().unwrap().unwrap();
        assert!(
            st.warnings.iter().any(|w| w.contains("Time Loads")),
            "{:?}",
            st.warnings
        );
        // S1 member age at the end: 7 + 14*3 + 3650 + 200 (offset once).
        let s1_first = sm.time_loads[0].members[0];
        let ages = &st.result.stage_ends[3].member_ages;
        assert_eq!(ages[s1_first], Some(7.0 + 42.0 + 3650.0 + 200.0));
        // Single age source: the reporting age (concrete_age,
        // used by PSC strength) agrees with the solver's
        // member_ages at every stage end, and at the CS4 start
        // instant it already includes the offset exactly once.
        for (i, end) in st.result.stage_ends.iter().enumerate() {
            if let Some(age) = end.member_ages[s1_first] {
                // At the CS3/CS4 boundary (t = 42) the incoming
                // stage's age wins: solver CS3-end age 49, plus
                // the 200 d offset activating in CS4.
                let want = if i == 2 { age + 200.0 } else { age };
                assert_eq!(st.concrete_age(s1_first, end.time), Some(want));
            }
        }
        assert_eq!(st.concrete_age(s1_first, 42.0), Some(7.0 + 42.0 + 200.0));
        assert_eq!(
            st.concrete_age(s1_first, 42.0 + 1000.0),
            Some(7.0 + 42.0 + 200.0 + 1000.0)
        );
        // Provenance: GUI-editable coefficient, partial, default 0.
        let prov = TimeLoadEntry::provenance();
        assert_eq!(prov.len(), 1);
        assert_eq!(prov[0].key, "age_offset_days");
        assert_eq!(prov[0].default, 0.0);
        // Source mapping: Creep/Erection/Tendon in design by default,
        // Summation totals every source.
        assert_eq!(CS_DESIGN_SOURCE_IDS, [0, 1, 2, 3, 4]);
        for src in [
            StageSource::Creep,
            StageSource::Erection,
            StageSource::Tendon,
        ] {
            assert!(src.in_summation_by_default());
            assert!(CS_DESIGN_SOURCE_IDS.contains(&(src as u32)));
        }
        // Round-trip: the cs_ps block; old JSON without it is empty.
        let json = serde_json::to_string(&m.loads().cs_ps).unwrap();
        let back: crate::cs_ps::CsPsData = serde_json::from_str(&json).unwrap();
        assert_eq!(back.time_loads, m.loads().cs_ps.time_loads);
        let old: crate::cs_ps::CsPsData = serde_json::from_str("{}").unwrap();
        assert!(old.time_loads.is_empty());

        // Negatives refused by name at the edit (single validation).
        let mut bad = base.clone();
        let err = bad
            .edit_loads(|l| l.cs_ps.time_loads = vec![def("CS1")])
            .unwrap_err()
            .message();
        assert!(err.contains("TL-S1") && err.contains("same stage"), "{err}");
        let err = bad
            .edit_loads(|l| l.cs_ps.time_loads = vec![def("nope")])
            .unwrap_err()
            .message();
        assert!(err.contains("nope"), "{err}");
        // One creep path — overlap with a creep override.
        let err = bad
            .edit_loads(|l| {
                l.cs_ps.time_loads = vec![def("CS4 (10 years)")];
                l.stage.creep_overrides = vec![CreepOverride {
                    group: "S1".into(),
                    mode: 0,
                    value: 2.0,
                }];
            })
            .unwrap_err()
            .message();
        assert!(err.contains("TL-S1") && err.contains("S1"), "{err}");
        // Two time loads on the same elements.
        let mut second = def("CS4 (10 years)");
        second.name = "TL-S1b".into();
        assert!(
            bad.edit_loads(|l| l.cs_ps.time_loads = vec![def("CS4 (10 years)"), second])
                .is_err()
        );
    }

    /// CSa group 3: stage duration is the single source of elapsed
    /// time — editing a duration (through the one edit path) bumps
    /// the model revision and invalidates all stage results.
    #[test]
    fn csa3_stage_duration_edit_invalidates_stage_results() {
        use crate::app_state::AnalysisStatus;
        let mut p = Project::empty();
        p.load_model("p8".into(), p8_demo_bridge());
        p.solve().unwrap();
        assert_eq!(p.analysis_status(), AnalysisStatus::Current);
        assert!(p.analysis.as_ref().unwrap().stages.is_some());
        let rev = p.model.as_ref().unwrap().revision();
        p.model
            .as_mut()
            .unwrap()
            .edit_loads(|l| l.stage.stages[3].duration = 3000.0)
            .unwrap();
        assert!(p.model.as_ref().unwrap().revision() > rev);
        assert_eq!(p.analysis_status(), AnalysisStatus::Stale);
        assert!(p.results_are_stale());
    }

    /// V1a Change Group (pitfall 7): exclusive move is the
    /// default, add-only is explicit, the preview lists stages
    /// referencing affected groups plus before/after counts, and
    /// the whole batch is one undo step.
    #[test]
    fn change_group_exclusive_add_only_preview_and_undo() {
        let mut data = ConstructionData {
            boundary_groups: vec![
                NamedGroup {
                    name: "B1".into(),
                    ids: vec![1, 2, 3],
                },
                NamedGroup {
                    name: "B2".into(),
                    ids: vec![3, 4],
                },
                NamedGroup {
                    name: "B3".into(),
                    ids: vec![],
                },
            ],
            load_groups: vec![
                LoadGroup {
                    name: "L1".into(),
                    cases: vec![0, 1],
                },
                LoadGroup {
                    name: "L2".into(),
                    cases: vec![1],
                },
            ],
            stages: vec![
                StageDef {
                    name: "CS1".into(),
                    boundaries_on: vec!["B1".into()],
                    loads_on: vec!["L1".into()],
                    ..Default::default()
                },
                StageDef {
                    name: "CS2".into(),
                    boundaries_on: vec!["B3".into()],
                    boundaries_off: vec!["B2".into()],
                    loads_on: vec!["L2".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        // Preview (exclusive, move nodes 3,4 into B3): B1/B2 lose
        // members, so CS1 (B1) and CS2 (B3 on, B2 off) are listed.
        let pv = data
            .change_group_preview(
                ChangeGroupKind::Boundary,
                &[4, 3, 3],
                "B3",
                ChangeGroupMode::Exclusive,
            )
            .unwrap();
        assert_eq!(pv.ids, vec![3, 4], "sorted + deduplicated");
        assert_eq!(
            pv.counts,
            vec![
                ("B1".to_string(), 3, 2),
                ("B2".to_string(), 2, 0),
                ("B3".to_string(), 0, 2),
            ]
        );
        assert_eq!(
            pv.stage_refs,
            vec![
                ("CS1".to_string(), "B1".to_string()),
                ("CS2".to_string(), "B3".to_string()),
                ("CS2".to_string(), "B2".to_string()),
            ]
        );
        assert_eq!(
            data.boundary_groups[0].ids,
            vec![1, 2, 3],
            "preview is pure"
        );

        // Apply exclusively through the model edit path and undo
        // the whole batch in one step.
        let mut m = EditModel::new();
        for k in 0..5 {
            m.add_node(k as f64, 0.0, 0.0).unwrap();
        }
        // Node ids 1..=4 exist (fresh models number from 0).
        let mut d0 = data.clone();
        d0.load_groups.clear();
        d0.stages.iter_mut().for_each(|st| st.loads_on.clear());
        m.edit_loads(|l| l.stage = d0).unwrap();
        let mut history = crate::edit_history::EditHistory::default();
        history.record_labeled(m.clone(), "Change Boundary Group");
        let mut next = m.clone();
        let mut nd = next.construction().clone();
        nd.apply_change_group(
            ChangeGroupKind::Boundary,
            &[3, 4],
            "B3",
            ChangeGroupMode::Exclusive,
        )
        .unwrap();
        nd.validate(&next).unwrap();
        next.edit_loads(|l| l.stage = nd).unwrap();
        let g = &next.construction().boundary_groups;
        assert_eq!(g[0].ids, vec![1, 2]);
        assert_eq!(g[1].ids, Vec::<u32>::new());
        assert_eq!(g[2].ids, vec![3, 4]);
        let restored = history.undo(next).unwrap();
        assert_eq!(
            restored.construction().boundary_groups,
            m.construction().boundary_groups,
            "one undo restores every group"
        );

        // Add-only keeps the other memberships.
        let pv = data
            .apply_change_group(ChangeGroupKind::Load, &[1], "L2", ChangeGroupMode::AddOnly)
            .unwrap();
        assert_eq!(data.load_groups[0].cases, vec![0, 1], "L1 kept");
        assert_eq!(data.load_groups[1].cases, vec![1], "already present");
        assert_eq!(
            pv.stage_refs,
            vec![("CS2".to_string(), "L2".to_string())],
            "only the target is affected in add-only"
        );
        // Errors: unknown target, empty selection.
        assert!(
            data.change_group_preview(
                ChangeGroupKind::Load,
                &[0],
                "nope",
                ChangeGroupMode::Exclusive
            )
            .is_err()
        );
        assert!(
            data.change_group_preview(ChangeGroupKind::Load, &[], "L1", ChangeGroupMode::Exclusive)
                .is_err()
        );
    }

    /// X4b item 8: member removed and reinstalled while its
    /// self-weight load group stays on, then the group is
    /// switched off — self weight must be subtracted exactly
    /// once (the old packet bookkeeping subtracted it twice,
    /// leaving a phantom upward load).
    #[test]
    fn self_weight_remove_reinstall_then_off_subtracts_once() {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(10.0, 0.0, 0.0).unwrap();
        let mem = m.add_member(a, b).unwrap();
        m.fix_node(a).unwrap();
        let case = m.active_case();
        m.set_case_self_weight(case, true).unwrap();
        // Total self weight W of the 10 m cantilever (hand
        // anchor below: Rz = W, root |My| = W·L/2).
        let w_total = m.member_self_weight(mem).unwrap();
        assert!(w_total > 0.0);
        let stage = |name: &str| StageDef {
            name: name.into(),
            ..Default::default()
        };
        m.edit_loads(|l| {
            let c = &mut l.stage;
            c.structure_groups.push(NamedGroup {
                name: "G".into(),
                ids: vec![mem.0],
            });
            c.load_groups.push(LoadGroup {
                name: "SW".into(),
                cases: vec![case.0],
            });
            let mut cs1 = stage("CS1");
            cs1.elements_on.push(GroupActivation {
                group: "G".into(),
                age: 28.0,
            });
            cs1.loads_on.push("SW".into());
            let mut cs2 = stage("CS2");
            cs2.elements_off.push("G".into());
            let mut cs3 = stage("CS3");
            cs3.elements_on.push(GroupActivation {
                group: "G".into(),
                age: 28.0,
            });
            let mut cs4 = stage("CS4");
            cs4.loads_off.push("SW".into());
            c.stages = vec![cs1, cs2, cs3, cs4];
            c.control.creep = false;
            c.control.shrinkage = false;
        })
        .unwrap();
        let st = m.run_stages().unwrap().unwrap();
        // CS1: self weight acts (root moment non-zero).
        let f1 = st.result.stage_total(0).unwrap().f[0];
        assert!(f1.iter().any(|v| v.abs() > 1.0), "CS1 forces {f1:?}");
        // CS3: reinstalled, self weight acting once again —
        // same forces as CS1 (regression anchor).
        let f3 = st.result.stage_total(2).unwrap().f[0];
        for k in 0..12 {
            assert!(
                (f3[k] - f1[k]).abs() < 1e-6 * f1[k].abs().max(1.0),
                "CS3[{k}] {} vs CS1 {}",
                f3[k],
                f1[k]
            );
        }
        // CS4: group off — everything back to zero, no phantom.
        let t4 = st.result.stage_total(3).unwrap();
        assert!(
            t4.f[0].iter().all(|v| v.abs() < 1e-6),
            "CS4 forces must vanish: {:?}",
            t4.f[0]
        );
        assert!(
            t4.r.iter().all(|v| v.abs() < 1e-6),
            "CS4 reactions must vanish: {:?}",
            t4.r
        );
        assert!(
            st.warnings.is_empty(),
            "no warnings expected: {:?}",
            st.warnings
        );
        // X4d benchmark 6 (acting-set count = 1): in every
        // stage where the member stands, the self-weight
        // reaction equals the single-application hand value
        // (Rz = W, root |My| = W·L/2 = 5W) — never double
        // after remove/reinstall; removed/off stages are 0.
        for (stage, acting) in [(0usize, true), (1, false), (2, true), (3, false)] {
            let t = st.result.stage_total(stage).unwrap();
            let (rz, my) = (t.r[2], t.r[4]);
            if acting {
                assert!(
                    (rz - w_total).abs() < 1e-6 * w_total,
                    "stage {stage}: Rz {rz} vs single self weight {w_total} (double would be {})",
                    2.0 * w_total
                );
                assert!(
                    (my.abs() - 5.0 * w_total).abs() < 1e-6 * w_total,
                    "stage {stage}: root |My| {} vs hand {}",
                    my.abs(),
                    5.0 * w_total
                );
            } else {
                assert!(
                    rz.abs() < 1e-6 * w_total && my.abs() < 1e-6 * w_total,
                    "stage {stage}: no self weight may act, Rz {rz} My {my}"
                );
            }
        }
    }

    /// X4c: prescribed support displacements and specified
    /// displacements / settlements in a load-group case do not
    /// enter the staged solver — non-zero values that would
    /// act are refused by name at assembly instead of being
    /// silently dropped; zero values run unchanged.
    #[test]
    fn prescribed_displacement_in_stages_refused_by_name() {
        use crate::edit_model::SupportSpec;
        use crate::loads::SpecifiedDisplacement;
        let build = |support_dz: f64, settle_dz: Option<f64>| {
            let mut m = EditModel::new();
            let a = m.add_node(0.0, 0.0, 0.0).unwrap();
            let b = m.add_node(10.0, 0.0, 0.0).unwrap();
            let mem = m.add_member(a, b).unwrap();
            m.set_support(
                a,
                SupportSpec::custom([
                    Some(0.0),
                    Some(0.0),
                    Some(support_dz),
                    Some(0.0),
                    Some(0.0),
                    Some(0.0),
                ]),
            )
            .unwrap();
            let case = m.active_case();
            m.edit_loads(|l| {
                if let Some(dz) = settle_dz {
                    l.settlements.push(SpecifiedDisplacement {
                        case: case.0,
                        node: a.0,
                        disp: [None, None, Some(dz), None, None, None],
                    });
                }
                let c = &mut l.stage;
                c.structure_groups.push(NamedGroup {
                    name: "G".into(),
                    ids: vec![mem.0],
                });
                c.load_groups.push(LoadGroup {
                    name: "LG".into(),
                    cases: vec![case.0],
                });
                let mut cs1 = StageDef {
                    name: "CS1".into(),
                    ..Default::default()
                };
                cs1.elements_on.push(GroupActivation {
                    group: "G".into(),
                    age: 28.0,
                });
                cs1.loads_on.push("LG".into());
                c.stages = vec![cs1];
                c.control.creep = false;
                c.control.shrinkage = false;
            })
            .unwrap();
            m
        };
        // Non-zero prescribed support value: named refusal.
        let err = build(-0.01, None).run_stages().err().unwrap();
        assert!(
            err.contains("DZ") && err.contains("-0.01") && err.contains("partial"),
            "support prescription must be named: {err}"
        );
        // Non-zero settlement in the load-group case: named.
        let err = build(0.0, Some(-0.02)).run_stages().err().unwrap();
        assert!(
            err.contains("LG") && err.contains("DZ") && err.contains("-0.02"),
            "settlement must be named: {err}"
        );
        // Zero prescribed / specified values are legal.
        let st = build(0.0, Some(0.0)).run_stages().unwrap().unwrap();
        assert!(st.warnings.is_empty(), "{:?}", st.warnings);
    }
    /// CSb benchmark model: 10 m simply supported beam (two 5 m
    /// elements), steel part 1 (E1 = 200 GPa, A1 = 0.01 m²,
    /// Iy1 = 1e-4 m⁴, Asz1 = 0.006 m², ρ1 = 7850) + concrete
    /// part 2 (E2 = 30 GPa, A2 = 0.20 m², Iy2 = 2e-3 m⁴,
    /// Asz2 = 0.12 m², ρ2 = 2500).  CS1 activates the beam with
    /// its self weight; CS2 is the composite effective stage and
    /// applies the superimposed uniform load `sidl_q` (N/m).
    fn composite_beam(bearer: crate::cs_ps::WetConcreteBearer, sidl_q: f64) -> EditModel {
        use crate::cs_ps::CompositeSectionDef;
        use crate::edit_model::{MemberUniformLoad3D, SupportSpec};
        use crate::properties::{MaterialId, MaterialProp, SectionShape, ValueSection};
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let c = m.add_node(5.0, 0.0, 0.0).unwrap();
        let b = m.add_node(10.0, 0.0, 0.0).unwrap();
        let e1 = m.add_member(a, c).unwrap();
        let e2 = m.add_member(c, b).unwrap();
        let steel = m
            .add_material(MaterialProp::user(
                MaterialId(0),
                "STEEL",
                200.0e9,
                0.3,
                7850.0,
            ))
            .unwrap();
        let conc = m
            .add_material(MaterialProp::user(
                MaterialId(0),
                "CONC",
                30.0e9,
                0.2,
                2500.0,
            ))
            .unwrap();
        let s1 = m
            .add_section(
                "STEEL-SEC",
                SectionShape::Value(ValueSection {
                    area: 0.01,
                    iy: 1.0e-4,
                    iz: 5.0e-5,
                    j: 2.0e-6,
                    depth: 0.4,
                    width: 0.2,
                    asy: 0.008,
                    asz: 0.006,
                }),
            )
            .unwrap();
        let s2 = m
            .add_section(
                "CONC-SEC",
                SectionShape::Value(ValueSection {
                    area: 0.20,
                    iy: 2.0e-3,
                    iz: 1.0e-3,
                    j: 4.0e-5,
                    depth: 0.25,
                    width: 0.8,
                    asy: 0.15,
                    asz: 0.12,
                }),
            )
            .unwrap();
        m.assign_properties(&[e1, e2], Some(steel), Some(s1))
            .unwrap();
        m.set_support(
            a,
            SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), Some(0.0), None, None]),
        )
        .unwrap();
        m.set_support(
            b,
            SupportSpec::custom([None, Some(0.0), Some(0.0), Some(0.0), None, None]),
        )
        .unwrap();
        let dl = m.load_cases()[0].id;
        m.set_case_self_weight(dl, true).unwrap();
        let sidl = m.add_load_case("SIDL").unwrap();
        if sidl_q != 0.0 {
            m.set_active_case(sidl).unwrap();
            for e in [e1, e2] {
                m.set_member_uniform_load(
                    e,
                    MemberUniformLoad3D {
                        qx: 0.0,
                        qy: 0.0,
                        qz: -sidl_q,
                    },
                )
                .unwrap();
            }
            m.set_active_case(dl).unwrap();
        }
        m.edit_loads(|l| {
            let cs = &mut l.stage;
            cs.structure_groups.push(NamedGroup {
                name: "G".into(),
                ids: vec![e1.0, e2.0],
            });
            cs.load_groups.push(LoadGroup {
                name: "SW".into(),
                cases: vec![dl.0],
            });
            cs.load_groups.push(LoadGroup {
                name: "SIDL".into(),
                cases: vec![sidl.0],
            });
            let mut cs1 = StageDef {
                name: "CS1".into(),
                ..Default::default()
            };
            cs1.elements_on.push(GroupActivation {
                group: "G".into(),
                age: 28.0,
            });
            cs1.loads_on.push("SW".into());
            let mut cs2 = StageDef {
                name: "CS2".into(),
                ..Default::default()
            };
            cs2.loads_on.push("SIDL".into());
            cs.stages = vec![cs1, cs2];
            cs.control.creep = false;
            cs.control.shrinkage = false;
            for (i, e) in [e1, e2].into_iter().enumerate() {
                l.cs_ps.composite_sections.push(CompositeSectionDef {
                    name: format!("COMP{}", i + 1),
                    member: e.0,
                    part1_material: Some(steel.0),
                    part1_section: Some(s1.0),
                    part2_material: Some(conc.0),
                    part2_section: Some(s2.0),
                    effective_stage: "CS2".into(),
                    wet_concrete_bearer: bearer,
                    wet_concrete_factor: 1.0,
                });
            }
        })
        .unwrap();
        m
    }

    /// CSb hand benchmark (closed form, independent of the
    /// solver): L = 10 m, q_steel = 7850·g·0.01,
    /// q_wet = 2500·g·0.20, EI1 = 2.0e7, EI_comp = 8.0e7
    /// (Iy = 1e-4 + 0.15·2e-3 = 4e-4 at E1), shear areas
    /// Asz1 = 0.006 → Asz_comp = 0.006 + 0.15·0.12 = 0.024.
    /// Midspan δ(q) = 5qL⁴/(384EI) + qL²/(8·G·Asz),
    /// M_mid = qL²/8, R = qL/2.
    #[test]
    fn csb_composite_section_two_stage_hand_benchmark() {
        use crate::cs_ps::WetConcreteBearer;
        let g = 9.80665;
        let (l, q1, qw, q2): (f64, f64, f64, f64) =
            (10.0, 7850.0 * g * 0.01, 2500.0 * g * 0.20, 10_000.0);
        let g1 = 200.0e9 / 2.6;
        let delta = |q: f64, ei: f64, asz: f64| {
            5.0 * q * l.powi(4) / (384.0 * ei) + q * l * l / (8.0 * g1 * asz)
        };
        let close = |what: &str, got: f64, want: f64| {
            assert!(
                (got - want).abs() <= 1e-6 * want.abs().max(1.0),
                "{what}: got {got}, hand {want}"
            );
        };

        // Transformed section values (assembly level).
        let m = composite_beam(WetConcreteBearer::SteelPart, q2);
        let (sm, _) = m.staged_model().unwrap().unwrap();
        assert_eq!(sm.composite_sections.len(), 2);
        let sec = sm.composite_sections[0].section;
        close("A_comp", sec.area(), 0.01 + 0.15 * 0.20);
        close("Iy_comp", sec.iy(), 4.0e-4);
        close("Iz_comp", sec.iz(), 5.0e-5 + 0.15 * 1.0e-3);
        close("J_comp", sec.j(), 2.0e-6 + (12.5e9 / g1) * 4.0e-5);
        close("E_comp", sec.E(), 200.0e9);
        close("G_comp", sec.G(), g1);
        close("Asy_comp", sec.shear_areas()[0], 0.008 + 0.15 * 0.15);
        close("Asz_comp", sec.shear_areas()[1], 0.024);
        assert_eq!(sm.composite_sections[0].effective_stage, 1);

        // Steel bearer: CS1 = steel + wet on part 1 alone,
        // CS2 increment = SIDL on the composite section.
        let st = m.run_stages().unwrap().unwrap();
        let t1 = st.result.stage_total(0).unwrap();
        let t2 = st.result.stage_total(1).unwrap();
        close("CS1 midspan uz", -t1.u[6 + 2], delta(q1 + qw, 2.0e7, 0.006));
        close(
            "CS1 midspan |My|",
            t1.f[0][10].abs(),
            (q1 + qw) * l * l / 8.0,
        );
        close("CS1 reaction", t1.r[2], (q1 + qw) * l / 2.0);
        close(
            "CS2 increment uz",
            -(t2.u[6 + 2] - t1.u[6 + 2]),
            delta(q2, 8.0e7, 0.024),
        );
        close(
            "CS2 increment |My|",
            (t2.f[0][10] - t1.f[0][10]).abs(),
            q2 * l * l / 8.0,
        );
        close(
            "total uz = CS1 + CS2 increment",
            -t2.u[6 + 2],
            delta(q1 + qw, 2.0e7, 0.006) + delta(q2, 8.0e7, 0.024),
        );
        close(
            "total |My|",
            t2.f[0][10].abs(),
            (q1 + qw + q2) * l * l / 8.0,
        );
        assert!(
            st.warnings.iter().any(|w| w.contains("coaxial")),
            "coaxial partial warning named: {:?}",
            st.warnings
        );
        // Static surface: composite action is stage-only.
        let sw = m.loads().cs_ps.solver_warnings();
        assert!(
            sw[0].contains("construction-stage analysis") && sw[0].contains("static load cases"),
            "{sw:?}"
        );

        // History frozen: switching the section in CS2 with no
        // new load changes nothing — CS1 forces are not
        // recomputed on the composite section.
        let m0 = composite_beam(WetConcreteBearer::SteelPart, 0.0);
        let st0 = m0.run_stages().unwrap().unwrap();
        let (a, b) = (
            st0.result.stage_total(0).unwrap(),
            st0.result.stage_total(1).unwrap(),
        );
        for k in 0..12 {
            close("frozen f", b.f[0][k], a.f[0][k]);
        }
        close("frozen uz", b.u[6 + 2], a.u[6 + 2]);

        // Composite bearer: CS1 = steel alone, wet lands with
        // SIDL on the composite section in CS2.
        let mc = composite_beam(WetConcreteBearer::CompositeSection, q2);
        let stc = mc.run_stages().unwrap().unwrap();
        let c1 = stc.result.stage_total(0).unwrap();
        let c2 = stc.result.stage_total(1).unwrap();
        close("bearer-comp CS1 uz", -c1.u[6 + 2], delta(q1, 2.0e7, 0.006));
        close(
            "bearer-comp CS2 increment uz",
            -(c2.u[6 + 2] - c1.u[6 + 2]),
            delta(qw + q2, 8.0e7, 0.024),
        );
        assert!(
            (-c2.u[6 + 2]) < (-t2.u[6 + 2]),
            "composite bearer deflects less in total"
        );
    }

    /// CSb: wet-concrete weight is applied exactly once —
    /// removal releases it, reinstallation does not reapply it
    /// (named warning); the steel self weight does reapply.
    #[test]
    fn csb_wet_concrete_applied_once_remove_reinstall() {
        use crate::cs_ps::WetConcreteBearer;
        let g = 9.80665;
        let (q1, qw) = (7850.0 * g * 0.01, 2500.0 * g * 0.20);
        let mut m = composite_beam(WetConcreteBearer::SteelPart, 0.0);
        m.edit_loads(|l| {
            let mut cs3 = StageDef {
                name: "CS3".into(),
                ..Default::default()
            };
            cs3.elements_off.push("G".into());
            let mut cs4 = StageDef {
                name: "CS4".into(),
                ..Default::default()
            };
            cs4.elements_on.push(GroupActivation {
                group: "G".into(),
                age: 28.0,
            });
            l.stage.stages.push(cs3);
            l.stage.stages.push(cs4);
        })
        .unwrap();
        let st = m.run_stages().unwrap().unwrap();
        let rz = |stage: usize| {
            let t = st.result.stage_total(stage).unwrap();
            t.r[2] + t.r[2 * 6 + 2]
        };
        assert!(
            (rz(0) - (q1 + qw) * 10.0).abs() < 1e-6 * qw * 10.0,
            "CS1 Rz {} vs steel+wet {}",
            rz(0),
            (q1 + qw) * 10.0
        );
        assert!(rz(2).abs() < 1e-6 * qw * 10.0, "CS3 removed: Rz {}", rz(2));
        assert!(
            (rz(3) - q1 * 10.0).abs() < 1e-6 * qw * 10.0,
            "CS4 reinstalled Rz {} vs steel only {} (wet once, not reapplied)",
            rz(3),
            q1 * 10.0
        );
        assert!(
            st.warnings
                .iter()
                .any(|w| w.contains("wet-concrete") && w.contains("not reapplied")),
            "reinstall warning named: {:?}",
            st.warnings
        );
    }

    /// CSb negative benchmarks: incomplete definitions, an
    /// effective stage before activation (member not active
    /// then) and a part 1 mismatch are refused by name at the
    /// stage run — never silently ignored.
    #[test]
    fn csb_composite_section_refusals_by_name() {
        use crate::cs_ps::WetConcreteBearer;
        // Missing part 2 material.
        let mut m = composite_beam(WetConcreteBearer::SteelPart, 0.0);
        m.edit_loads(|l| l.cs_ps.composite_sections[0].part2_material = None)
            .unwrap();
        let err = m.run_stages().err().unwrap();
        assert!(
            err.contains("COMP1") && err.contains("incomplete") && err.contains("part 2 material"),
            "{err}"
        );
        // Empty effective stage.
        let mut m = composite_beam(WetConcreteBearer::SteelPart, 0.0);
        m.edit_loads(|l| l.cs_ps.composite_sections[1].effective_stage.clear())
            .unwrap();
        let err = m.run_stages().err().unwrap();
        assert!(
            err.contains("COMP2") && err.contains("effective stage"),
            "{err}"
        );
        // Effective stage CS1 but the beam only activates in CS2.
        let mut m = composite_beam(WetConcreteBearer::SteelPart, 0.0);
        m.edit_loads(|l| {
            for c in &mut l.cs_ps.composite_sections {
                c.effective_stage = "CS1".into();
            }
            let on = std::mem::take(&mut l.stage.stages[0].elements_on);
            l.stage.stages[1].elements_on = on;
            let loads = std::mem::take(&mut l.stage.stages[0].loads_on);
            l.stage.stages[1].loads_on = loads;
        })
        .unwrap();
        let err = m.run_stages().err().unwrap();
        assert!(err.contains("not active in its effective stage"), "{err}");
        // Part 1 section is not the element's own section.
        let mut m = composite_beam(WetConcreteBearer::SteelPart, 0.0);
        let conc_sec = m.loads().cs_ps.composite_sections[0].part2_section;
        m.edit_loads(|l| l.cs_ps.composite_sections[0].part1_section = conc_sec)
            .unwrap();
        let err = m.run_stages().err().unwrap();
        assert!(
            err.contains("COMP1") && err.contains("part 1 does not match"),
            "{err}"
        );
    }
    /// CS closing gate (CSa frozen invariance, benchmark update):
    /// pre-effective stage results are identical value-by-value
    /// to the same model with no composite definition — the
    /// section switch cannot reach back into frozen history.
    /// With the composite bearer the wet load also lands in the
    /// effective stage, so CS1 must match the no-composite model
    /// exactly; with the steel bearer CS1 differs from the
    /// no-composite model only by the wet-concrete load itself,
    /// i.e. it matches a no-composite model carrying that load
    /// as an ordinary CS1 uniform load on the steel section.
    /// CS2 must differ in both cases (the switch is not vacuous).
    #[test]
    fn csb_composite_pre_effective_frozen_invariance() {
        use crate::cs_ps::WetConcreteBearer;
        use crate::edit_model::MemberUniformLoad3D;
        let q_wet = 2500.0 * 9.80665 * 0.20;
        let same = |what: &str, a: &[f64], b: &[f64]| {
            assert_eq!(a.len(), b.len(), "{what} length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                assert!(
                    (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0),
                    "{what}[{i}]: {x} vs no-composite {y}"
                );
            }
        };
        let flat_f = |t: &structural_analysis::stage::StageResponse| {
            t.f.iter().flatten().copied().collect::<Vec<f64>>()
        };

        // No-composite reference.
        let mut plain = composite_beam(WetConcreteBearer::CompositeSection, 10_000.0);
        plain
            .edit_loads(|l| l.cs_ps.composite_sections.clear())
            .unwrap();
        let plain = plain.run_stages().unwrap().unwrap();
        let p1 = plain.result.stage_total(0).unwrap();
        let p2 = plain.result.stage_total(1).unwrap();

        // Composite bearer: CS1 identical, CS2 differs.
        let m = composite_beam(WetConcreteBearer::CompositeSection, 10_000.0);
        let st = m.run_stages().unwrap().unwrap();
        let t1 = st.result.stage_total(0).unwrap();
        same("CS1 u", &t1.u, &p1.u);
        same("CS1 r", &t1.r, &p1.r);
        same("CS1 f", &flat_f(t1), &flat_f(p1));
        let t2 = st.result.stage_total(1).unwrap();
        assert!(
            (t2.u[6 + 2] - p2.u[6 + 2]).abs() > 1e-4,
            "CS2 must differ once the composite section is effective"
        );

        // Steel bearer vs no-composite + explicit wet load in CS1.
        let mut explicit = composite_beam(WetConcreteBearer::SteelPart, 10_000.0);
        let members: Vec<_> = explicit.members().iter().map(|x| x.id).collect();
        let wet_case = explicit.add_load_case("WET").unwrap();
        explicit.set_active_case(wet_case).unwrap();
        for e in members {
            explicit
                .set_member_uniform_load(
                    e,
                    MemberUniformLoad3D {
                        qx: 0.0,
                        qy: 0.0,
                        qz: -q_wet,
                    },
                )
                .unwrap();
        }
        explicit
            .edit_loads(|l| {
                l.cs_ps.composite_sections.clear();
                l.stage.load_groups.push(LoadGroup {
                    name: "WET".into(),
                    cases: vec![wet_case.0],
                });
                l.stage.stages[0].loads_on.push("WET".into());
            })
            .unwrap();
        let explicit = explicit.run_stages().unwrap().unwrap();
        let e1 = explicit.result.stage_total(0).unwrap();
        let m = composite_beam(WetConcreteBearer::SteelPart, 10_000.0);
        let st = m.run_stages().unwrap().unwrap();
        let t1 = st.result.stage_total(0).unwrap();
        same("steel-bearer CS1 u", &t1.u, &e1.u);
        same("steel-bearer CS1 r", &t1.r, &e1.r);
        same("steel-bearer CS1 f", &flat_f(t1), &flat_f(e1));
    }
}
