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
//! CSa switches the eight core types: supports, point / general /
//! surface springs, elastic / rigid / general links and linear
//! constraints.  CSb switches four more of the 16 checkable types
//! ([`crate::cs_ps::BoundaryChangeType`]): beam end releases
//! (per member end, by the end node's groups — an end outside the
//! checked sets' groups, or outside the PostCS baseline, becomes
//! rigid), plate end releases (per plate edge, by its corner
//! nodes' groups), beam end offsets (per member end, zeroed the
//! same way) and stiffness reduction (members with an end node in
//! a checked set's groups take `E`/`G` × the set's
//! `stiffness_reduction_factor`; several sets compose by product;
//! factor 1.0 is a no-op and does not warn).  The remaining four
//! types (soil spring, seismic device, node axes, gap/hook) are
//! not switched yet — checking any of them produces a named
//! warning, never a silent no-op.  The exact Civil NX 16-type
//! list is unverified (partial): this is the Apus mapping of its
//! own boundary classes, and the per-end / per-edge group
//! membership and product composition are Apus semantics in the
//! same union-rule caliber as the core types.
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

use std::collections::{HashMap, HashSet};

use nx_i18n::trf;
use structural_analysis::FrameAnalysisResult3D;

use crate::boundary::SpringKind;
use crate::cs_ps::{
    BoundaryChangeActivation, BoundaryChangeTarget, BoundaryChangeType, analysis_kind_label,
};
use crate::edit_model::{EditModel, EndFixity, LoadCaseId, MemberId, NodeId};
use crate::properties::{MaterialId, MaterialProp};

/// Interface note for the External Type switch (current Civil NX
/// wording; older manuals allowed P-Delta alongside).
pub const EXTERNAL_PRETENSION_NOTE: &str = "External Type: pretension is applied as an external force pair and the member force stays at the specified value (no stiffness redistribution). Per the current Civil NX manual it cannot be combined with P-Delta, buckling or Gap/Hook elements.";
/// Chinese form of [`EXTERNAL_PRETENSION_NOTE`].
pub const EXTERNAL_PRETENSION_NOTE_ZH: &str = "External Type：预张力按外力对施加，杆件力保持指定值（不进刚度重分布）。按新版 Civil NX 手册口径，不得与 P-Delta、屈曲或 Gap/Hook 单元同用（旧版手册曾允许 P-Delta）。";

/// Solver-side boundary kind.  The first eight switch in CSa; the
/// last four switch in CSb.  The checkable 16-type list is
/// [`BoundaryChangeType`]; [`BoundaryChangeKind::from_type`] maps it
/// here (`None` = not switched yet).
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
    /// CSb: member `E`/`G` scaled by the set factor.
    StiffnessReduction,
    /// CSb: member end releases removed (rigid) per end.
    BeamEndRelease,
    /// CSb: plate edge releases removed per edge.
    PlateEndRelease,
    /// CSb: beam end offsets zeroed per end.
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
    /// Map a checkable CS/PS type to its solver kind (`None` for
    /// the four types that are not switched yet).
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

/// Whether the solver hook for an analysis-kind code exists.
/// Eigenvalue / response spectrum share the modal operator,
/// buckling takes its own operator when its assignment differs,
/// moving load / P-Delta / time history / pushover / nonlinear
/// build from the boundary-changed clone when an assignment is
/// present (the analysis assignment then governs; load-case
/// assignments are not composed on top).  Construction-stage and
/// settlement assignments are stored and warn by name (see
/// [`unhooked_analysis_reason`]).
pub fn analysis_solver_hooked(code: &str) -> bool {
    matches!(
        code,
        "eigen"
            | "response_spectrum"
            | "moving_load"
            | "buckling"
            | "p_delta"
            | "time_history"
            | "pushover"
            | "nonlinear"
    )
}

/// Why an analysis kind has no Boundary Change solver hook yet
/// (named in the plan warning; `None` when hooked).
pub fn unhooked_analysis_reason(code: &str) -> Option<(&'static str, &'static str)> {
    match code {
        "construction_stage" => Some((
            "the staged solver's own per-stage boundary on/off lists govern construction-stage boundaries, and a Boundary Change set cannot override staged activation",
            "施工阶段边界由分阶段求解器自身的逐阶段边界开关表治理，边界变更集不能覆盖阶段激活",
        )),
        "settlement" => Some((
            "Apus has no separate settlement solver entry — settlements are per-load-case specified displacements, so assign the set to the load case instead",
            "Apus 没有独立的沉降求解入口——沉降是逐工况的指定位移，请把变更集指派到荷载工况",
        )),
        _ if analysis_solver_hooked(code) => None,
        _ => Some((
            "that analysis has no Boundary Change solver hook yet in Apus",
            "Apus 尚未为该分析接通边界变更求解钩子",
        )),
    }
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

/// One assigned set as the plan sees it.
#[derive(Debug, Clone)]
struct SetPlan {
    groups: HashSet<String>,
    /// Checked kinds that switch (CSa core + CSb kinds).
    kinds: Vec<BoundaryChangeKind>,
    /// The set's stiffness-reduction factor (1.0 = no-op).
    stiffness_factor: f64,
}

/// Resolved boundary state for one target: which grouped boundaries
/// apply, what was removed or changed, and the named warnings
/// (non-switching kinds, CSb switching notes, one-way neighbours,
/// final-stage conflicts).  Build with
/// [`EditModel::boundary_change_plan`]; apply with
/// [`EditModel::boundary_change_model`].
#[derive(Debug, Clone, Default)]
pub struct BoundaryChangePlan {
    /// Assigned set names (sorted; empty without an assignment).
    pub combos: Vec<String>,
    /// Switching kinds checked by the assigned sets (union).
    pub selected_kinds: Vec<BoundaryChangeKind>,
    /// Boundary items removed or changed by this plan,
    /// human-readable (core objects removed; CSb release / offset
    /// items removed and stiffness reductions applied).
    pub removed: Vec<String>,
    /// `(member id, total E/G factor)` stiffness reductions this
    /// plan applies (factor ≠ 1 only; several sets compose by
    /// product).
    pub stiffness_reductions: Vec<(u32, f64)>,
    pub warnings: Vec<String>,
    sets: Vec<SetPlan>,
    final_groups: Option<HashSet<String>>,
}

impl BoundaryChangePlan {
    /// True when the plan actually removes or changes a boundary
    /// item (the solve then runs on a filtered model; spring/link
    /// force reports and the one-way iteration are skipped for
    /// it, with the one-way approximation named in warnings).
    pub fn filters(&self) -> bool {
        !self.removed.is_empty()
    }

    /// Does a boundary of `kind` belonging to `groups` (empty =
    /// ungrouped) apply under this plan?  Intersection formula:
    /// a checked kind applies only inside (assigned sets' groups
    /// ∩ final-stage active groups); an unchecked kind applies
    /// as defined subject to the PostCS final-stage baseline;
    /// ungrouped items always apply.
    pub fn keeps(&self, kind: BoundaryChangeKind, groups: &[String]) -> bool {
        self.keeps_with_baseline(kind, groups, true)
    }

    fn keeps_with_baseline(
        &self,
        kind: BoundaryChangeKind,
        groups: &[String],
        apply_baseline: bool,
    ) -> bool {
        if groups.is_empty() {
            return true;
        }
        let final_groups = if apply_baseline {
            self.final_groups.as_ref()
        } else {
            None
        };
        let selecting: Vec<&HashSet<String>> = self
            .sets
            .iter()
            .filter(|set| set.kinds.contains(&kind))
            .map(|set| &set.groups)
            .collect();
        if !selecting.is_empty() {
            return groups.iter().any(|g| {
                selecting.iter().any(|gs| gs.contains(g))
                    && final_groups.is_none_or(|fin| fin.contains(g))
            });
        }
        match final_groups {
            Some(fin) => groups.iter().any(|g| fin.contains(g)),
            None => true,
        }
    }

    /// Stiffness-reduction factor for a member whose end nodes
    /// belong to `groups_i` / `groups_j`: the product over
    /// assigned sets checking Stiffness Reduction with a factor
    /// ≠ 1 whose groups contain either end node (a group
    /// deactivated in the final stage does not participate —
    /// PostCS cannot be reactivated).  1.0 = no reduction.
    pub fn stiffness_factor(&self, groups_i: &[String], groups_j: &[String]) -> f64 {
        let mut factor = 1.0;
        for set in &self.sets {
            if !set.kinds.contains(&BoundaryChangeKind::StiffnessReduction)
                || set.stiffness_factor == 1.0
            {
                continue;
            }
            let hit = groups_i.iter().chain(groups_j).any(|g| {
                set.groups.contains(g)
                    && self.final_groups.as_ref().is_none_or(|fin| fin.contains(g))
            });
            if hit {
                factor *= set.stiffness_factor;
            }
        }
        factor
    }

    /// Do two plans describe the same effective boundary state
    /// (same assigned sets, checked kinds and removed/changed
    /// items — the stiffness factors ride in the item text)?
    /// Used where analyses would otherwise share one operator
    /// (modal / response spectrum / buckling).
    pub fn same_boundary_state(&self, other: &BoundaryChangePlan) -> bool {
        self.combos == other.combos
            && self.selected_kinds == other.selected_kinds
            && self.removed == other.removed
    }
}

/// CSb changes a plan makes beyond removing core boundary
/// objects, enumerated once so the plan's `removed` list and the
/// filtered clone cannot disagree.
#[derive(Debug, Default)]
struct DeferredChanges {
    /// `(member, end)` ends whose releases become rigid
    /// (`end`: 0 = i, 1 = j).
    release_ends: Vec<(MemberId, usize)>,
    /// `(plate id, edge index)` edges whose release is removed.
    plate_edges: Vec<(u32, usize)>,
    /// `(member id, end)` offset ends zeroed.
    offset_ends: Vec<(u32, usize)>,
    /// `(member id, total factor)` stiffness reductions.
    stiffness: Vec<(u32, f64)>,
    /// Cable member ends whose release would have switched but
    /// cannot: the solver forces cable ends to pins regardless
    /// of the member release data (named in a warning).
    cable_release_skipped: usize,
    /// Nodes touched by a change (one-way neighbour check).
    nodes: HashSet<u32>,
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

    /// Every core (CSa) boundary object with its group membership.
    /// The CSb release / offset / stiffness items are enumerated
    /// by [`EditModel::deferred_changes`] instead (they change in
    /// place rather than being removed as objects).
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

    /// CSb release / offset / stiffness changes under `plan`,
    /// in the same keeps() caliber as the core types: a checked
    /// kind's item survives only inside the checked sets' groups
    /// (and the PostCS baseline); an unchecked kind follows the
    /// PostCS baseline alone.  Ungrouped ends / edges always
    /// keep their release / offset.
    fn deferred_changes(&self, plan: &BoundaryChangePlan) -> DeferredChanges {
        let mut out = DeferredChanges::default();
        for m in self.members() {
            for (end, node) in [(0usize, m.node_i), (1usize, m.node_j)] {
                let released = m.releases[end * 3..end * 3 + 3]
                    .iter()
                    .any(|f| *f != EndFixity::Rigid);
                if released
                    && !plan.keeps(
                        BoundaryChangeKind::BeamEndRelease,
                        &self.groups_of_node(node.0),
                    )
                {
                    if self.cable().element(m.id.0).is_some() {
                        out.cable_release_skipped += 1;
                    } else {
                        out.release_ends.push((m.id, end));
                        out.nodes.insert(node.0);
                    }
                }
            }
            let factor = plan.stiffness_factor(
                &self.groups_of_node(m.node_i.0),
                &self.groups_of_node(m.node_j.0),
            );
            if factor != 1.0 {
                out.stiffness.push((m.id.0, factor));
                out.nodes.insert(m.node_i.0);
                out.nodes.insert(m.node_j.0);
            }
        }
        for plate in &self.plates().plates {
            let n = plate.nodes.len();
            if n == 0 {
                continue;
            }
            for edge in 0..n.min(4) {
                if !plate.edge_releases[edge] {
                    continue;
                }
                let corners = [plate.nodes[edge], plate.nodes[(edge + 1) % n]];
                if !plan.keeps(
                    BoundaryChangeKind::PlateEndRelease,
                    &self.groups_of_nodes(&corners),
                ) {
                    out.plate_edges.push((plate.id, edge));
                    out.nodes.extend(corners);
                }
            }
        }
        for o in &self.boundary().end_offsets {
            let Some(m) = self.member(MemberId(o.member)) else {
                continue;
            };
            for (end, node, v) in [(0usize, m.node_i, o.i), (1usize, m.node_j, o.j)] {
                if v.iter().any(|x| *x != 0.0)
                    && !plan.keeps(BoundaryChangeKind::EndOffset, &self.groups_of_node(node.0))
                {
                    out.offset_ends.push((o.member, end));
                    out.nodes.insert(node.0);
                }
            }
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
        // Validation warnings (e.g. a stiffness factor set
        // without its type checked) must reach the results, not
        // die here; the recorded-only-type warnings are filtered
        // out because the plan names those per target below.
        let validate_warnings: Vec<String> = self
            .validate_cs_ps(self.loads())?
            .into_iter()
            .filter(|w| !w.contains("is not switched yet"))
            .collect();
        let data = &self.loads().cs_ps;
        let final_groups = self.final_stage_boundary_groups();
        let mut plan = BoundaryChangePlan {
            warnings: validate_warnings,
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
            let mut kinds: Vec<BoundaryChangeKind> = Vec::new();
            for t in &set.types {
                match t.activation() {
                    BoundaryChangeActivation::CoreCsa | BoundaryChangeActivation::EffectiveCsb => {
                        let k = BoundaryChangeKind::from_type(*t).expect("switching type maps");
                        if !kinds.contains(&k) {
                            kinds.push(k);
                        }
                        if !plan.selected_kinds.contains(&k) {
                            plan.selected_kinds.push(k);
                        }
                    }
                    BoundaryChangeActivation::NotInCsa => {
                        plan.warnings.push(trf!(
                            "Boundary Change ({} → set '{}'): {} switching is not yet effective in Apus (partial) — {} boundaries are applied as defined, not switched",
                            "边界变更（{} → 变更集“{}”）：{} 切换在 Apus 中尚未生效（partial）——{} 按模型定义施加，未切换",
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
            plan.sets.push(SetPlan {
                groups: set.boundary_groups.iter().cloned().collect(),
                kinds,
                stiffness_factor: set.stiffness_reduction_factor,
            });
        }
        plan.combos.sort();
        plan.combos.dedup();
        if let BoundaryChangeTarget::Analysis(code) = target
            && !plan.combos.is_empty()
            && let Some((reason_en, reason_zh)) = unhooked_analysis_reason(code)
        {
            plan.warnings.push(trf!(
                "Boundary Change assignment to {} (set(s) {}) is stored but not applied (partial): {} — that analysis still uses its own boundary state",
                "边界变更指派到 {}（变更集 {}）已存储但未应用（partial）：{}——该分析仍使用其自身的边界状态",
                label,
                plan.combos.join(", "),
                if nx_i18n::is_zh() { reason_zh } else { reason_en }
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
        // CSb items change in place; they count as filtering
        // exactly like a removed core object (filtered-model
        // solve, one-way approximation named below), and each
        // kind that actually changed gets a switching note
        // instead of the old not-yet-effective warning.  A
        // stiffness factor of 1.0 changes nothing and does not
        // warn.
        let deferred = self.deferred_changes(&plan);
        let end_name = |end: usize| if end == 0 { "i" } else { "j" };
        for (member, end) in &deferred.release_ends {
            plan.removed.push(format!(
                "beam end release at member {} {}-end (became rigid)",
                member.0,
                end_name(*end)
            ));
        }
        for (plate, edge) in &deferred.plate_edges {
            plan.removed.push(format!(
                "plate end release at plate {plate} edge {} (became rigid)",
                edge + 1
            ));
        }
        for (member, end) in &deferred.offset_ends {
            plan.removed.push(format!(
                "beam end offset at member {member} {}-end (zeroed)",
                end_name(*end)
            ));
        }
        for (member, factor) in &deferred.stiffness {
            plan.removed.push(format!(
                "stiffness reduction ×{factor} on member {member} (E/G scaled)"
            ));
        }
        plan.stiffness_reductions = deferred.stiffness.clone();
        removed_nodes.extend(deferred.nodes.iter().copied());
        // PostCS baseline removals are named, never silent: items
        // that would apply without the final-stage baseline but
        // are removed by it (deactivated group) are counted.
        if plan.final_groups.is_some() {
            let mut baseline_removed: Vec<String> = objects
                .iter()
                .filter(|o| {
                    !plan.keeps(o.kind, &o.groups)
                        && plan.keeps_with_baseline(o.kind, &o.groups, false)
                })
                .map(|o| o.label.clone())
                .collect();
            let mut no_baseline = plan.clone();
            no_baseline.final_groups = None;
            let deferred_no_baseline = self.deferred_changes(&no_baseline);
            let deferred_baseline_count = (deferred.release_ends.len()
                - deferred_no_baseline.release_ends.len())
                + (deferred.plate_edges.len() - deferred_no_baseline.plate_edges.len())
                + (deferred.offset_ends.len() - deferred_no_baseline.offset_ends.len());
            if deferred_baseline_count > 0 {
                baseline_removed.push(format!("{deferred_baseline_count} release/offset item(s)"));
            }
            if !baseline_removed.is_empty() {
                plan.warnings.push(trf!(
                    "PostCS baseline ({}): {} boundary item(s) ({}) belong to group(s) deactivated in the final construction stage and do not participate — a Boundary Change set cannot reactivate them",
                    "PostCS 基线（{}）：{} 个边界项（{}）所属组在最终施工阶段已停用，不参与 PostCS——边界变更集不能将其重新激活",
                    label,
                    baseline_removed.len(),
                    baseline_removed.join(", ")
                ));
            }
        }
        if !deferred.release_ends.is_empty() {
            plan.warnings.push(trf!(
                "Boundary Change ({}): Beam End Release switching applied (CSb, partial — the Civil NX 16-type list is unverified): {} member end(s) outside the checked set groups / PostCS baseline became rigid (release removed)",
                "边界变更（{}）：梁端释放切换已生效（CSb，partial——Civil NX 16 类清单未核实）：{} 个构件端位于勾选变更集组 / PostCS 基线之外，已变刚接（释放移除）",
                label,
                deferred.release_ends.len()
            ));
        }
        if deferred.cable_release_skipped > 0 {
            plan.warnings.push(trf!(
                "Boundary Change ({}): {} cable member end(s) keep their solver-forced pin release — Beam End Release switching does not apply to cable elements (partial)",
                "边界变更（{}）：{} 个索构件端保持求解器强制铰接释放——梁端释放切换不适用于索单元（partial）",
                label,
                deferred.cable_release_skipped
            ));
        }
        if !deferred.plate_edges.is_empty() {
            plan.warnings.push(trf!(
                "Boundary Change ({}): Plate End Release switching applied (CSb, partial — the Civil NX 16-type list is unverified): {} plate edge(s) outside the checked set groups / PostCS baseline became rigid (release removed)",
                "边界变更（{}）：板端释放切换已生效（CSb，partial——Civil NX 16 类清单未核实）：{} 条板边位于勾选变更集组 / PostCS 基线之外，已变刚接（释放移除）",
                label,
                deferred.plate_edges.len()
            ));
        }
        if !deferred.offset_ends.is_empty() {
            plan.warnings.push(trf!(
                "Boundary Change ({}): Beam End Offset switching applied (CSb, partial — the Civil NX 16-type list is unverified): {} member end offset(s) outside the checked set groups / PostCS baseline were zeroed",
                "边界变更（{}）：梁端偏置切换已生效（CSb，partial——Civil NX 16 类清单未核实）：{} 个构件端偏置位于勾选变更集组 / PostCS 基线之外，已清零",
                label,
                deferred.offset_ends.len()
            ));
        }
        if !deferred.stiffness.is_empty() {
            plan.warnings.push(trf!(
                "Boundary Change ({}): Stiffness Reduction switching applied (CSb, partial — the Civil NX 16-type list is unverified): {} member(s) with an end node in a checked set's groups take E/G × the set factor (several sets compose by product; members only — plate stiffness is not reduced; see the removed/changed list for each member's total factor)",
                "边界变更（{}）：刚度折减切换已生效（CSb，partial——Civil NX 16 类清单未核实）：{} 个端节点位于勾选变更集组内的构件 E/G 乘以变更集系数（多集取乘积；仅构件——板刚度不折减；每构件总系数见移除/变更清单）",
                label,
                deferred.stiffness.len()
            ));
        }
        // One-way neighbours of a switched node: the boundary-changed
        // solve does not run the one-way active-set iteration, so a
        // compression/tension-only spring or link sharing a node with
        // a removed boundary is approximated as bidirectional.
        if plan.filters() {
            let mut nodes: Vec<u32> = objects
                .iter()
                .filter(|o| o.one_way && plan.keeps(o.kind, &o.groups))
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
                    "Boundary Change ({}): {} at a switched node is not a switched type and remains active (partial)",
                    "边界变更（{}）：被切换节点处的 {} 不属于已切换类型，仍保持激活（partial）",
                    label,
                    other.join(", ")
                ));
            }
        }
        Ok(plan)
    }

    /// A clone of this model with the plan's removed boundaries
    /// filtered out and its CSb release / offset / stiffness
    /// changes applied (`None` when the plan changes nothing —
    /// solve the original).  The clone is a solver model for the
    /// target: its Boundary Change assignments are cleared so
    /// frame-model building does not re-filter (re-planning the
    /// clone would only re-apply the PostCS baseline, which the
    /// clone already satisfies).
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
        // CSb changes, enumerated from the same plan the
        // `removed` list came from.
        let deferred = self.deferred_changes(&plan);
        for o in &mut b.end_offsets {
            for (member, end) in &deferred.offset_ends {
                if o.member == *member {
                    if *end == 0 {
                        o.i = [0.0; 3];
                    } else {
                        o.j = [0.0; 3];
                    }
                }
            }
        }
        b.end_offsets
            .retain(|o| o.i.iter().chain(&o.j).any(|x| *x != 0.0));
        m.set_boundary_parts(b);
        for (member, end) in &deferred.release_ends {
            let mut releases = m.member_releases(*member).unwrap_or([EndFixity::Rigid; 6]);
            releases[end * 3..end * 3 + 3].fill(EndFixity::Rigid);
            m.set_member_releases(*member, releases)
                .map_err(|e| e.message())?;
        }
        for (plate, edge) in &deferred.plate_edges {
            let mut releases = m.plate_edge_releases(*plate).unwrap_or([false; 4]);
            releases[*edge] = false;
            m.set_plate_edge_releases(*plate, releases)
                .map_err(|e| e.message())?;
        }
        // Stiffness reduction scales the member's own section
        // E/G through a cloned material (the shared library
        // entry is never touched; the section link — taper and
        // shear areas — stays).  Density and thermal expansion
        // are carried over unchanged.
        let mut scaled_materials: HashMap<String, MaterialId> = HashMap::new();
        for (member, factor) in &deferred.stiffness {
            self.scale_member_stiffness(&mut m, MemberId(*member), *factor, &mut scaled_materials)?;
        }
        let _ = m.edit_loads(|l| l.cs_ps.boundary_assignments.clear());
        Ok((Some(m), plan))
    }

    /// Solver model for an analysis-kind assignment: `Some`
    /// clone when sets are assigned to the analysis (the
    /// analysis assignment then governs — load-case assignments
    /// are not composed on top, and the clone's assignments are
    /// cleared even when the plan changes nothing, so building
    /// frame models from it cannot fall back to a load case's
    /// assignment); `None` without an assignment (the caller
    /// solves the original, whose load-case assignments and
    /// PostCS baseline apply as before).
    pub fn boundary_change_analysis_model(
        &self,
        code: &str,
    ) -> Result<(Option<EditModel>, BoundaryChangePlan), String> {
        let (model, plan) =
            self.boundary_change_model(&BoundaryChangeTarget::Analysis(code.to_string()))?;
        if plan.combos.is_empty() {
            return Ok((None, plan));
        }
        match model {
            Some(m) => Ok((Some(m), plan)),
            None => {
                let mut m = self.clone();
                let _ = m.edit_loads(|l| l.cs_ps.boundary_assignments.clear());
                Ok((Some(m), plan))
            }
        }
    }

    /// Scale one member's `E`/`G` by `factor` in the solver
    /// clone `m` (values read from `self`, the unfiltered
    /// model): a cloned material carries the scaled moduli and
    /// is assigned to the member, so the shared material
    /// library and every other member keep their values, and
    /// the member's section link (taper, shear areas) survives.
    /// Identical scalings share one cloned material.
    fn scale_member_stiffness(
        &self,
        m: &mut EditModel,
        member: MemberId,
        factor: f64,
        cache: &mut HashMap<String, MaterialId>,
    ) -> Result<(), String> {
        let src = self
            .member(member)
            .ok_or_else(|| format!("boundary change: member {} does not exist", member.0))?;
        let (e, g) = (src.section.E() * factor, src.section.G() * factor);
        let alpha = self.member_alpha(src);
        let key = format!(
            "{:?}|{}|{}|{}|{}",
            src.material.map(|id| id.0),
            e.to_bits(),
            g.to_bits(),
            src.density.to_bits(),
            alpha.to_bits()
        );
        let material = match cache.get(&key) {
            Some(id) => *id,
            None => {
                let mut mat: MaterialProp = match src.material.and_then(|id| self.material(id)) {
                    Some(orig) => orig.clone(),
                    None => {
                        // No library material: synthesise one from
                        // the member's own values (nu derived from
                        // E/G, clamped into the valid range).
                        let nu =
                            (src.section.E() / (2.0 * src.section.G()) - 1.0).clamp(-0.99, 0.49);
                        MaterialProp::user(
                            MaterialId(0),
                            "Boundary Change stiffness",
                            e,
                            nu,
                            src.density,
                        )
                    }
                };
                mat.id = MaterialId(0);
                mat.name = format!("{} (Boundary Change ×{factor})", mat.name);
                mat.e = e;
                mat.g = g;
                mat.density = src.density;
                mat.alpha = alpha;
                let id = m.add_material(mat).map_err(|err| err.message())?;
                cache.insert(key, id);
                id
            }
        };
        m.assign_properties(&[member], Some(material), None)
            .map_err(|err| err.message())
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
