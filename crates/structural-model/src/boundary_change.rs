//! Apus CSa: Boundary Change Assignment + External Type
//! pretension — solver side.  All input lives in the single
//! [`crate::cs_ps::CsPsData`] block (`LoadsData::cs_ps`): the
//! boundary-change sets there carry the boundary groups **and** the
//! 16-type check bits (the one place types are selected), the
//! assignment table binds sets to load cases / analyses, and the
//! External Type marker is the block's `external_cases` row.
//!
//! **Boundary Change** (Civil NX *Boundary Change Assignment to Load
//! Cases/Analyses*): a named *set* lists the boundary groups
//! included together and the boundary types checked to switch; an
//! *assignment* binds a set to one load case or one analysis.
//! Several enabled sets may target the same case/analysis — a
//! boundary of a checked type applies when any assigned set that
//! checks its type includes one of its groups (union rule).  A set
//! with no type checked switches nothing and is named in a warning.
//! Ungrouped boundaries always apply (the same activation rule the
//! construction stages use), and types that are not checked are
//! applied as defined (subject to the PostCS baseline).
//!
//! **PostCS baseline**: with construction stages defined, load cases
//! and analyses after the stages use the boundary conditions active
//! in the *final* stage — a boundary group deactivated (or never
//! activated) by the final stage does not participate, and a
//! combination cannot reactivate it.  Without stages and without an
//! assignment every boundary applies, exactly as before CSa.
//!
//! CSa switches the eight core types ([`BoundaryChangeKind::CORE`]):
//! supports, point / general / surface springs, elastic / rigid /
//! general links and linear constraints.  Of the 16 checkable types
//! ([`crate::cs_ps::BoundaryChangeType`]) the four deferred kinds
//! (stiffness reduction, beam / plate end releases, beam end
//! offset) close in CSb and the remaining four (soil spring,
//! seismic device, node axes, gap/hook) are not in CSa — checking
//! any of them produces a named warning, never a silent no-op.
//!
//! Group membership is by node, reusing the existing boundary
//! groups: a support / spring belongs through its node, a link
//! through either end node (rigid link: master or any slave), a
//! surface-spring definition through any of its plates' nodes (the
//! whole definition toggles), a linear constraint through its slave
//! node.  An object in several groups applies when any of its groups
//! is active (union rule).
//!
//! **External Type** pretension: a load case marked
//! `external_pretension` in `CsPsData::external_cases` applies its
//! truss pretension loads as an
//! external force pair at the member ends instead of an initial
//! strain, so the member force stays at the specified pretension
//! (no stiffness redistribution of the force).  Per the current
//! Civil NX manual this cannot be combined with P-Delta, buckling or
//! Gap/Hook elements — those combinations are refused by name
//! (older manuals allowed P-Delta; Apus follows the current NX
//! wording, see [`EXTERNAL_PRETENSION_NOTE`]).
//!
//! Validation is the single `CsPsData::validate` path (edit-time via
//! `edit_loads`, re-checked here so a hand-edited / imported model
//! cannot bypass it).

use std::collections::HashSet;

use nx_i18n::trf;
use structural_analysis::FrameAnalysisResult3D;

use crate::boundary::SpringKind;
use crate::cs_ps::{
    BoundaryChangeActivation, BoundaryChangeTarget, BoundaryChangeType, analysis_kind_label,
};
use crate::edit_model::{EditModel, LoadCaseId, MemberId, NodeId};

/// Interface note for the External Type switch (current Civil NX
/// wording; older manuals allowed P-Delta alongside).
pub const EXTERNAL_PRETENSION_NOTE: &str = "External Type: pretension is applied as an external force pair and the member force stays at the specified value (no stiffness redistribution). Per the current Civil NX manual it cannot be combined with P-Delta, buckling or Gap/Hook elements.";
/// Chinese form of [`EXTERNAL_PRETENSION_NOTE`].
pub const EXTERNAL_PRETENSION_NOTE_ZH: &str = "External Type：预张力按外力对施加，杆件力保持指定值（不进刚度重分布）。按新版 Civil NX 手册口径，不得与 P-Delta、屈曲或 Gap/Hook 单元同用（旧版手册曾允许 P-Delta）。";

/// Solver-side boundary kind.  The first eight are switched for
/// real in CSa; the last four are the CSb-deferred kinds (warned,
/// not applied).  The checkable 16-type list is
/// [`BoundaryChangeType`]; [`BoundaryChangeKind::from_type`] maps it
/// here (`None` = not in CSa).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoundaryChangeKind {
    Support,
    PointSpring,
    GeneralSpring,
    SurfaceSpring,
    ElasticLink,
    RigidLink,
    GeneralLink,
    LinearConstraint,
    /// Deferred to CSb (warned, not applied).
    StiffnessReduction,
    /// Deferred to CSb (warned, not applied).
    BeamEndRelease,
    /// Deferred to CSb (warned, not applied).
    PlateEndRelease,
    /// Deferred to CSb (warned, not applied).
    EndOffset,
}

impl BoundaryChangeKind {
    pub const ALL: [BoundaryChangeKind; 12] = [
        BoundaryChangeKind::Support,
        BoundaryChangeKind::PointSpring,
        BoundaryChangeKind::GeneralSpring,
        BoundaryChangeKind::SurfaceSpring,
        BoundaryChangeKind::ElasticLink,
        BoundaryChangeKind::RigidLink,
        BoundaryChangeKind::GeneralLink,
        BoundaryChangeKind::LinearConstraint,
        BoundaryChangeKind::StiffnessReduction,
        BoundaryChangeKind::BeamEndRelease,
        BoundaryChangeKind::PlateEndRelease,
        BoundaryChangeKind::EndOffset,
    ];
    /// Types actually switched by the CSa solver.
    pub const CORE: [BoundaryChangeKind; 8] = [
        BoundaryChangeKind::Support,
        BoundaryChangeKind::PointSpring,
        BoundaryChangeKind::GeneralSpring,
        BoundaryChangeKind::SurfaceSpring,
        BoundaryChangeKind::ElasticLink,
        BoundaryChangeKind::RigidLink,
        BoundaryChangeKind::GeneralLink,
        BoundaryChangeKind::LinearConstraint,
    ];

    pub fn is_core(self) -> bool {
        Self::CORE.contains(&self)
    }

    /// Map a checkable CS/PS type to its solver kind (`None` for
    /// the four types that are not in CSa).
    pub fn from_type(t: BoundaryChangeType) -> Option<Self> {
        Some(match t {
            BoundaryChangeType::Support => Self::Support,
            BoundaryChangeType::PointSpring => Self::PointSpring,
            BoundaryChangeType::GeneralSpring => Self::GeneralSpring,
            BoundaryChangeType::SurfaceSpring => Self::SurfaceSpring,
            BoundaryChangeType::ElasticLink => Self::ElasticLink,
            BoundaryChangeType::RigidLink => Self::RigidLink,
            BoundaryChangeType::GeneralLink => Self::GeneralLink,
            BoundaryChangeType::LinearConstraint => Self::LinearConstraint,
            BoundaryChangeType::StiffnessReduction => Self::StiffnessReduction,
            BoundaryChangeType::BeamEndRelease => Self::BeamEndRelease,
            BoundaryChangeType::PlateEndRelease => Self::PlateEndRelease,
            BoundaryChangeType::BeamEndOffset => Self::EndOffset,
            BoundaryChangeType::SoilSpring
            | BoundaryChangeType::SeismicDevice
            | BoundaryChangeType::NodeAxes
            | BoundaryChangeType::GapHook => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            BoundaryChangeKind::Support => "Support",
            BoundaryChangeKind::PointSpring => "Point Spring",
            BoundaryChangeKind::GeneralSpring => "General Spring",
            BoundaryChangeKind::SurfaceSpring => "Surface Spring",
            BoundaryChangeKind::ElasticLink => "Elastic Link",
            BoundaryChangeKind::RigidLink => "Rigid Link",
            BoundaryChangeKind::GeneralLink => "General Link",
            BoundaryChangeKind::LinearConstraint => "Linear Constraint",
            BoundaryChangeKind::StiffnessReduction => "Stiffness Reduction",
            BoundaryChangeKind::BeamEndRelease => "Beam End Release",
            BoundaryChangeKind::PlateEndRelease => "Plate End Release",
            BoundaryChangeKind::EndOffset => "End Offset",
        }
    }
}

/// Whether the CSa solver hook for an analysis-kind code exists
/// (eigenvalue / response spectrum share the modal operator,
/// moving load has its own; the rest are stored and warn as not
/// yet applied until their solver hook lands).
pub fn analysis_solver_hooked(code: &str) -> bool {
    matches!(code, "eigen" | "response_spectrum" | "moving_load")
}

/// Human-readable assignment target for warnings.
pub fn target_label(target: &BoundaryChangeTarget) -> String {
    match target {
        BoundaryChangeTarget::LoadCase(id) => format!("load case #{id}"),
        BoundaryChangeTarget::Analysis(code) => {
            analysis_kind_label(code).unwrap_or(code).to_string()
        }
    }
}

/// Resolved boundary state for one target: which grouped boundaries
/// apply, what was removed, and the named warnings (deferred kinds,
/// one-way neighbours, final-stage conflicts).  Build with
/// [`EditModel::boundary_change_plan`]; apply with
/// [`EditModel::boundary_change_model`].
#[derive(Debug, Clone, Default)]
pub struct BoundaryChangePlan {
    /// Assigned set names (sorted; empty without an assignment).
    pub combos: Vec<String>,
    /// Core kinds checked by the assigned sets (union).
    pub selected_kinds: Vec<BoundaryChangeKind>,
    /// Grouped boundaries removed by this plan, human-readable.
    pub removed: Vec<String>,
    pub warnings: Vec<String>,
    /// `(boundary groups, checked core kinds)` per assigned set.
    sets: Vec<(HashSet<String>, Vec<BoundaryChangeKind>)>,
    final_groups: Option<HashSet<String>>,
}

impl BoundaryChangePlan {
    /// True when the plan actually removes a boundary object (the
    /// solve then runs on a filtered model; spring/link force
    /// reports and the one-way iteration are skipped for it).
    pub fn filters(&self) -> bool {
        !self.removed.is_empty()
    }

    /// Does a boundary of `kind` belonging to `groups` (empty =
    /// ungrouped) apply under this plan?
    pub fn keeps(&self, kind: BoundaryChangeKind, groups: &[String]) -> bool {
        if groups.is_empty() {
            return true;
        }
        let selecting: Vec<&HashSet<String>> = self
            .sets
            .iter()
            .filter(|(_, kinds)| kinds.contains(&kind))
            .map(|(gs, _)| gs)
            .collect();
        if !selecting.is_empty() {
            return groups.iter().any(|g| {
                selecting.iter().any(|gs| gs.contains(g))
                    && self.final_groups.as_ref().is_none_or(|fin| fin.contains(g))
            });
        }
        match &self.final_groups {
            Some(fin) => groups.iter().any(|g| fin.contains(g)),
            None => true,
        }
    }
}

/// One boundary object as the plan sees it.
struct BoundaryObject {
    kind: BoundaryChangeKind,
    groups: Vec<String>,
    nodes: Vec<u32>,
    label: String,
    one_way: bool,
}

impl EditModel {
    /// Boundary groups active in the final construction stage
    /// (`None` without stages).  Grouped boundaries start inactive
    /// and follow each stage's on/off lists — the same replay the
    /// staged solver performs.
    pub fn final_stage_boundary_groups(&self) -> Option<HashSet<String>> {
        let cs = self.construction();
        if cs.stages.is_empty() {
            return None;
        }
        let mut active: HashSet<String> = HashSet::new();
        for s in &cs.stages {
            for g in &s.boundaries_off {
                active.remove(g);
            }
            for g in &s.boundaries_on {
                active.insert(g.clone());
            }
        }
        Some(active)
    }

    fn groups_of_node(&self, node: u32) -> Vec<String> {
        self.construction()
            .boundary_groups
            .iter()
            .filter(|g| g.ids.contains(&node))
            .map(|g| g.name.clone())
            .collect()
    }

    fn groups_of_nodes(&self, nodes: &[u32]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for &n in nodes {
            for g in self.groups_of_node(n) {
                if !out.contains(&g) {
                    out.push(g);
                }
            }
        }
        out
    }

    /// Every core boundary object with its group membership.
    fn boundary_objects(&self) -> Vec<BoundaryObject> {
        let b = self.boundary();
        let mut out = Vec::new();
        for (nid, _) in self.supports() {
            out.push(BoundaryObject {
                kind: BoundaryChangeKind::Support,
                groups: self.groups_of_node(nid.0),
                nodes: vec![nid.0],
                label: format!("support at node {}", nid.0),
                one_way: false,
            });
        }
        for s in &b.point_springs {
            out.push(BoundaryObject {
                kind: BoundaryChangeKind::PointSpring,
                groups: self.groups_of_node(s.node),
                nodes: vec![s.node],
                label: format!("point spring at node {}", s.node),
                one_way: s.kind != SpringKind::Linear,
            });
        }
        for s in &b.general_springs {
            out.push(BoundaryObject {
                kind: BoundaryChangeKind::GeneralSpring,
                groups: self.groups_of_node(s.node),
                nodes: vec![s.node],
                label: format!("general spring at node {}", s.node),
                one_way: s.kind != SpringKind::Linear,
            });
        }
        for d in &b.surface_springs {
            let nodes: Vec<u32> = d
                .plates
                .iter()
                .filter_map(|p| self.plates().plate(*p))
                .flat_map(|p| p.nodes.iter().copied())
                .collect();
            out.push(BoundaryObject {
                kind: BoundaryChangeKind::SurfaceSpring,
                groups: self.groups_of_nodes(&nodes),
                nodes,
                label: format!("surface spring '{}'", d.name),
                one_way: d.kind != SpringKind::Linear,
            });
        }
        for l in &b.elastic_links {
            out.push(BoundaryObject {
                kind: BoundaryChangeKind::ElasticLink,
                groups: self.groups_of_nodes(&[l.node_i, l.node_j]),
                nodes: vec![l.node_i, l.node_j],
                label: format!("elastic link {} ({}–{})", l.id, l.node_i, l.node_j),
                one_way: l.kind != SpringKind::Linear,
            });
        }
        for r in &b.rigid_links {
            let mut nodes = vec![r.master];
            nodes.extend(r.slaves.iter().copied());
            out.push(BoundaryObject {
                kind: BoundaryChangeKind::RigidLink,
                groups: self.groups_of_nodes(&nodes),
                nodes,
                label: format!("rigid link (master {})", r.master),
                one_way: false,
            });
        }
        for l in &b.general_links {
            let one_way = b
                .general_link_property(l.property_id)
                .and_then(|p| p.kind.spring_kind())
                .is_some_and(|k| k != SpringKind::Linear);
            out.push(BoundaryObject {
                kind: BoundaryChangeKind::GeneralLink,
                groups: self.groups_of_nodes(&[l.node_i, l.node_j]),
                nodes: vec![l.node_i, l.node_j],
                label: format!("general link {} ({}–{})", l.id, l.node_i, l.node_j),
                one_way,
            });
        }
        for c in &b.linear_constraints {
            out.push(BoundaryObject {
                kind: BoundaryChangeKind::LinearConstraint,
                groups: self.groups_of_node(c.slave_node),
                nodes: vec![c.slave_node],
                label: format!("linear constraint {} ({})", c.id, c.equation()),
                one_way: false,
            });
        }
        out
    }

    /// Resolve the boundary state for one load case / analysis:
    /// enabled assignments (sets with their checked types) over the
    /// PostCS final-stage baseline.  Dangling references are named
    /// errors (the single `CsPsData` validation).
    pub fn boundary_change_plan(
        &self,
        target: &BoundaryChangeTarget,
    ) -> Result<BoundaryChangePlan, String> {
        self.validate_cs_ps(self.loads())?;
        let data = &self.loads().cs_ps;
        let final_groups = self.final_stage_boundary_groups();
        let mut plan = BoundaryChangePlan {
            final_groups: final_groups.clone(),
            ..Default::default()
        };
        let label = target_label(target);
        for a in data
            .boundary_assignments
            .iter()
            .filter(|a| a.enabled && &a.target == target)
        {
            let set = data.boundary_change(&a.set).expect("validated");
            plan.combos.push(set.name.clone());
            if set.types.is_empty() {
                plan.warnings.push(trf!(
                    "Boundary Change ({} → set '{}'): no boundary types are checked in the set — nothing switches for this assignment (the PostCS baseline still applies)",
                    "边界变更（{} → 变更集“{}”）：变更集未勾选任何边界类型——该指派不切换任何边界（PostCS 基线仍适用）",
                    label,
                    set.name
                ));
            }
            let mut core_kinds: Vec<BoundaryChangeKind> = Vec::new();
            for t in &set.types {
                match t.activation() {
                    BoundaryChangeActivation::CoreCsa => {
                        let k = BoundaryChangeKind::from_type(*t).expect("core type maps");
                        if !core_kinds.contains(&k) {
                            core_kinds.push(k);
                        }
                        if !plan.selected_kinds.contains(&k) {
                            plan.selected_kinds.push(k);
                        }
                    }
                    BoundaryChangeActivation::DeferredCsb => {
                        plan.warnings.push(trf!(
                            "Boundary Change ({} → set '{}'): {} switching is not yet effective in Apus (partial, CSb) — {} boundaries are applied as defined, not switched",
                            "边界变更（{} → 变更集“{}”）：{} 切换在 Apus 中尚未生效（partial，CSb 收口）——{} 按模型定义施加，未切换",
                            label,
                            set.name,
                            t.label(),
                            t.label()
                        ));
                    }
                    BoundaryChangeActivation::NotInCsa => {
                        plan.warnings.push(trf!(
                            "Boundary Change ({} → set '{}'): {} switching is not yet effective in Apus (partial, not in CSa) — {} boundaries are applied as defined, not switched",
                            "边界变更（{} → 变更集“{}”）：{} 切换在 Apus 中尚未生效（partial，不在 CSa 范围）——{} 按模型定义施加，未切换",
                            label,
                            set.name,
                            t.label(),
                            t.label()
                        ));
                    }
                }
            }
            if let Some(fin) = &final_groups {
                for g in &set.boundary_groups {
                    if !fin.contains(g) {
                        plan.warnings.push(trf!(
                            "Boundary Change ({} → set '{}'): boundary group '{g}' is deactivated in the final construction stage, so it does not participate in PostCS and the set cannot reactivate it",
                            "边界变更（{} → 变更集“{}”）：边界组“{g}”在最终施工阶段已停用，不参与 PostCS，变更集不能将其重新激活",
                            label,
                            set.name
                        ));
                    }
                }
            }
            plan.sets
                .push((set.boundary_groups.iter().cloned().collect(), core_kinds));
        }
        plan.combos.sort();
        plan.combos.dedup();
        if let BoundaryChangeTarget::Analysis(code) = target
            && !plan.combos.is_empty()
            && !analysis_solver_hooked(code)
        {
            plan.warnings.push(trf!(
                "Boundary Change assignment to {} (set(s) {}) is stored but the {} solver hook is not yet applied in Apus (partial) — that analysis still uses the PostCS / all-boundary state",
                "边界变更指派到 {}（变更集 {}）已存储，但 Apus 尚未接通 {} 求解钩子（partial）——该分析仍使用 PostCS / 全部边界状态",
                label,
                plan.combos.join(", "),
                label
            ));
        }
        let objects = self.boundary_objects();
        let mut removed_nodes: HashSet<u32> = HashSet::new();
        for o in &objects {
            if !plan.keeps(o.kind, &o.groups) {
                plan.removed.push(o.label.clone());
                removed_nodes.extend(o.nodes.iter().copied());
            }
        }
        // One-way neighbours of a switched node: the boundary-changed
        // solve does not run the one-way active-set iteration, so a
        // compression/tension-only spring or link sharing a node with
        // a removed boundary is approximated as bidirectional.
        if plan.filters() {
            let mut nodes: Vec<u32> = objects
                .iter()
                .filter(|o| o.one_way)
                .flat_map(|o| o.nodes.iter().copied())
                .filter(|n| removed_nodes.contains(n))
                .collect();
            nodes.sort_unstable();
            nodes.dedup();
            if !nodes.is_empty() {
                let list = nodes
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                plan.warnings.push(trf!(
                    "Boundary Change ({}): one-way (compression/tension-only) spring/link at node(s) {list} shares a node with a switched boundary — the boundary-changed solve approximates it as bidirectional (partial; the one-way iteration does not run on a boundary-changed model)",
                    "边界变更（{}）：节点 {list} 处的单向（仅受压/仅受拉）弹簧/连接与被切换边界同节点——边界变更求解将其按双向近似（partial；边界变更模型不运行单向迭代）",
                    label
                ));
            }
            // Non-core boundary objects at switched nodes stay on.
            let b = self.boundary();
            let mut other: Vec<String> = Vec::new();
            for d in &b.soil_springs {
                let nodes: Vec<u32> = d
                    .members
                    .iter()
                    .filter_map(|m| self.members().iter().find(|x| x.id.0 == *m))
                    .flat_map(|m| [m.node_i.0, m.node_j.0])
                    .collect();
                if nodes.iter().any(|n| removed_nodes.contains(n)) {
                    other.push(format!("soil spring '{}'", d.name));
                }
            }
            for d in &b.seismic_devices {
                if removed_nodes.contains(&d.node_i) || removed_nodes.contains(&d.node_j) {
                    other.push(format!("seismic device {}", d.id));
                }
            }
            if !other.is_empty() {
                plan.warnings.push(trf!(
                    "Boundary Change ({}): {} at a switched node is not a CSa core type and remains active (partial)",
                    "边界变更（{}）：被切换节点处的 {} 不属于 CSa 核心类型，仍保持激活（partial）",
                    label,
                    other.join(", ")
                ));
            }
        }
        Ok(plan)
    }

    /// A clone of this model with the plan's removed boundaries
    /// filtered out (`None` when the plan removes nothing — solve
    /// the original).  The clone is a solver model for the target:
    /// its Boundary Change assignments are cleared so frame-model
    /// building does not re-filter.
    pub fn boundary_change_model(
        &self,
        target: &BoundaryChangeTarget,
    ) -> Result<(Option<EditModel>, BoundaryChangePlan), String> {
        let plan = self.boundary_change_plan(target)?;
        if !plan.filters() {
            return Ok((None, plan));
        }
        let mut m = self.clone();
        let support_nodes: Vec<NodeId> = self
            .supports()
            .iter()
            .filter(|(nid, _)| {
                !plan.keeps(BoundaryChangeKind::Support, &self.groups_of_node(nid.0))
            })
            .map(|(nid, _)| *nid)
            .collect();
        for nid in support_nodes {
            let _ = m.clear_support(nid);
        }
        let mut b = self.boundary().clone();
        b.point_springs.retain(|s| {
            plan.keeps(
                BoundaryChangeKind::PointSpring,
                &self.groups_of_node(s.node),
            )
        });
        b.general_springs.retain(|s| {
            plan.keeps(
                BoundaryChangeKind::GeneralSpring,
                &self.groups_of_node(s.node),
            )
        });
        b.surface_springs.retain(|d| {
            let nodes: Vec<u32> = d
                .plates
                .iter()
                .filter_map(|p| self.plates().plate(*p))
                .flat_map(|p| p.nodes.iter().copied())
                .collect();
            plan.keeps(
                BoundaryChangeKind::SurfaceSpring,
                &self.groups_of_nodes(&nodes),
            )
        });
        b.elastic_links.retain(|l| {
            plan.keeps(
                BoundaryChangeKind::ElasticLink,
                &self.groups_of_nodes(&[l.node_i, l.node_j]),
            )
        });
        b.rigid_links.retain(|r| {
            let mut nodes = vec![r.master];
            nodes.extend(r.slaves.iter().copied());
            plan.keeps(BoundaryChangeKind::RigidLink, &self.groups_of_nodes(&nodes))
        });
        b.general_links.retain(|l| {
            plan.keeps(
                BoundaryChangeKind::GeneralLink,
                &self.groups_of_nodes(&[l.node_i, l.node_j]),
            )
        });
        b.linear_constraints.retain(|c| {
            plan.keeps(
                BoundaryChangeKind::LinearConstraint,
                &self.groups_of_node(c.slave_node),
            )
        });
        m.set_boundary_parts(b);
        let _ = m.edit_loads(|l| l.cs_ps.boundary_assignments.clear());
        Ok((Some(m), plan))
    }

    // ── External Type pretension ────────────────────────────────────

    /// Load cases marked External Type (the single marker store:
    /// `CsPsData::external_cases`).
    pub fn external_pretension_cases(&self) -> Vec<LoadCaseId> {
        self.loads()
            .cs_ps
            .external_cases
            .iter()
            .filter(|e| e.external_pretension)
            .map(|e| LoadCaseId(e.case))
            .collect()
    }

    /// Named refusal for External Type combinations the current
    /// Civil NX manual forbids (P-Delta / buckling / Gap-Hook), and
    /// for a flagged case carrying no pretension load.  Called up
    /// front by `compute_analysis` and by the P-Delta / dynamics
    /// entries so direct callers cannot bypass it.
    pub fn validate_external_pretension(&self) -> Result<(), String> {
        let cases = self.external_pretension_cases();
        if cases.is_empty() {
            return Ok(());
        }
        let names: Vec<String> = cases
            .iter()
            .map(|id| {
                self.load_case(*id)
                    .map_or_else(|| format!("#{id}", id = id.0), |c| c.name.clone())
            })
            .collect();
        for id in &cases {
            if !self.cable().pretensions.iter().any(|p| p.case == id.0) {
                let name = self
                    .load_case(*id)
                    .map_or_else(|| id.0.to_string(), |c| c.name.clone());
                return Err(trf!(
                    "External Type load case '{name}' carries no pretension load — add a pretension load to the case or clear the External Type flag",
                    "External Type 工况“{name}”没有预张力荷载——请给该工况添加预张力荷载，或取消 External Type 标记"
                ));
            }
        }
        let ctl = self.analysis_control();
        let joined = names.join(", ");
        if ctl.p_delta.is_some() {
            return Err(trf!(
                "External Type pretension case(s) {joined} cannot be combined with P-Delta analysis (current Civil NX manual; older manuals allowed it) — remove the P-Delta control or clear the External Type flag",
                "External Type 预张力工况 {joined} 不得与 P-Delta 分析同用（新版 Civil NX 手册口径；旧版曾允许）——请移除 P-Delta 控制或取消 External Type 标记"
            ));
        }
        if ctl.buckling.is_some() {
            return Err(trf!(
                "External Type pretension case(s) {joined} cannot be combined with buckling analysis (current Civil NX manual) — remove the buckling control or clear the External Type flag",
                "External Type 预张力工况 {joined} 不得与屈曲分析同用（新版 Civil NX 手册口径）——请移除屈曲控制或取消 External Type 标记"
            ));
        }
        if !self.loads().nonlinear.gaps.is_empty() {
            return Err(trf!(
                "External Type pretension case(s) {joined} cannot be used with Gap/Hook elements (current Civil NX manual) — remove the gap definitions or clear the External Type flag",
                "External Type 预张力工况 {joined} 不得与 Gap/Hook 单元同用（新版 Civil NX 手册口径）——请移除间隙定义或取消 External Type 标记"
            ));
        }
        Ok(())
    }

    /// Hold the reported axial force of External Type members at the
    /// specified pretension: the solve applied the force pair (the
    /// structure displaces under it), and the member force does not
    /// redistribute with that displacement.  Returns a warning when
    /// the case also carries other loads, whose axial increment in
    /// the pretensioned members is not separated (partial — put
    /// other loads in another case and combine).
    pub fn apply_external_pretension_forces(
        &self,
        case: LoadCaseId,
        result: &mut FrameAnalysisResult3D,
    ) -> Vec<String> {
        let Some(case_def) = self.load_case(case) else {
            return Vec::new();
        };
        if !self.loads().cs_ps.is_external_case(case.0) {
            return Vec::new();
        }
        let mut per_member: Vec<(u32, f64)> = Vec::new();
        for p in self.cable().pretensions.iter().filter(|p| p.case == case.0) {
            match per_member.iter_mut().find(|(m, _)| *m == p.member) {
                Some((_, t)) => *t += p.force,
                None => per_member.push((p.member, p.force)),
            }
        }
        for (member, t) in &per_member {
            if let Some(mi) = self.member_index(MemberId(*member))
                && let Some(f) = result.member_end_forces.get_mut(mi)
            {
                let n = 0.5 * (f[6] - f[0]);
                let d = t - n;
                f[0] -= d;
                f[6] += d;
            }
        }
        let other = case_def.self_weight
            || !self.nodal_loads_in(case).is_empty()
            || !self.member_uniform_loads_in(case).is_empty()
            || self.loads().settlements.iter().any(|s| s.case == case.0);
        if other && !per_member.is_empty() {
            vec![trf!(
                "External Type case '{}': the case also carries other loads — the pretensioned members' reported axial force is held at the specified pretension and the other loads' axial increment in them is not separated (partial; put other loads in another load case and combine)",
                "External Type 工况“{}”：该工况还带有其他荷载——预张力杆件的报告轴力保持指定预张力，其他荷载在其中的轴力增量未分离（partial；请把其他荷载放到另一工况再组合）",
                case_def.name
            )]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests;
