//! CSa construction-stage / prestress data classes (locked scope
//! 2026-12-28, opening sheet `apus-csa-opening-sheet-2026-12-28`):
//! the single additive [`CsPsData`] block persisted in
//! `LoadsData::cs_ps` (absent in older project files → defaults).
//!
//! This module is the *only* store for the four CSa data classes
//! (integrated round): the solver reads Boundary Change sets /
//! assignments, Time Load entries and External Type markers from
//! here — there is no second copy in `ConstructionData` or on the
//! load-case struct.  Validation lives here once
//! (`CsPsData::validate` + `EditModel::validate_cs_ps`).
//!
//! * **Composite Section for Construction Stage** — definition
//!   shape frozen into the format (member, two material/section
//!   parts, effective stage by name, wet-concrete self-weight
//!   bearer switch defaulting to the steel part alone).  The
//!   solver does **not** apply it yet (CSb); every surface that
//!   shows it says so explicitly — never a silent no-op.
//! * **Time Loads for Construction Stage** — named entries
//!   `{name, group, stage, age_offset_days}`; the staged-solver
//!   glue reads these entries directly.  The structure group's
//!   members take
//!   a one-off age offset when the named stage activates it,
//!   which must come after the members' activation stage
//!   (same stage refused by name); overlapping entries and
//!   overlap with a Creep-coefficient-override group are
//!   refused by name (one creep path per member, never
//!   summed); stage durations stay the single source of
//!   elapsed time (dual clock, no double counting).
//! * **Boundary Change Assignment to Load Cases/Analyses** —
//!   named change sets (boundary-group set + the 16 boundary-type
//!   check bits — the one place types are selected) and the
//!   assignment table to load cases / analyses.  Core types switch
//!   in CSa (see `boundary_change`); stiffness-reduction / release
//!   / offset types close in CSb and the remaining types are not
//!   in CSa — checked non-core types are named in warnings, never
//!   ignored.  Several enabled sets may target the same
//!   case/analysis (union rule); a set with no type checked
//!   switches nothing and is named in a warning.
//! * **External Type Loadcase for Pretension** — per-load-case
//!   `external_pretension` marker row (single-field switch, no
//!   numeric fields), the only store of the marker.  The solver
//!   applies it as an external force pair and refuses P-Delta /
//!   buckling / Gap-Hook combinations by name.
//!
//! Standing rules (scope check 2026-12-27): stage / group
//! references are name-keyed with a dangling-reference self-check
//! that refuses by name; illegal references are named errors,
//! legal-but-not-yet-effective data is a named warning; every
//! coefficient is GUI-editable with a stated default and
//! provenance; MGT / MIDAS JSON export does not carry this block
//! and names the loss (export needs an explicit confirmation in
//! the GUI).  Civil NX native fields are unverified — partial.

use std::collections::HashSet;

use nx_i18n::trf;
use serde::{Deserialize, Serialize};

/// Who carries the wet-concrete self weight before the composite
/// section becomes effective (locked default: the steel part
/// alone; GUI-switchable, stated wherever shown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WetConcreteBearer {
    /// Steel part alone carries the wet concrete (default).
    #[default]
    SteelPart,
    /// The composite section carries it from casting.
    CompositeSection,
}

impl WetConcreteBearer {
    pub const ALL: [Self; 2] = [Self::SteelPart, Self::CompositeSection];

    /// Civil-style English label (zh_table key).
    pub fn label(self) -> &'static str {
        match self {
            Self::SteelPart => "Steel Part Alone (Default)",
            Self::CompositeSection => "Composite Section",
        }
    }

    /// Stable code for the AI surface.
    pub fn code(self) -> &'static str {
        match self {
            Self::SteelPart => "steel_part",
            Self::CompositeSection => "composite_section",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.code() == code)
    }
}

fn default_one() -> f64 {
    1.0
}

fn is_one(v: &f64) -> bool {
    *v == 1.0
}

/// One Composite Section for Construction Stage definition
/// (shape frozen in CSa; solver application is CSb — the
/// definition is recorded and reported, not applied).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompositeSectionDef {
    /// Display label (not a key; one definition per member).
    pub name: String,
    /// Member the composite section belongs to.
    pub member: u32,
    /// Part 1 (steel part) material id, if assigned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part1_material: Option<u32>,
    /// Part 1 (steel part) section id, if assigned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part1_section: Option<u32>,
    /// Part 2 (concrete part) material id, if assigned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part2_material: Option<u32>,
    /// Part 2 (concrete part) section id, if assigned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part2_section: Option<u32>,
    /// Construction stage (by name) from which the composite
    /// section is effective.  Empty = not yet assigned (warned);
    /// a non-empty name that does not exist is refused.
    pub effective_stage: String,
    /// Wet-concrete self-weight bearer (default steel part).
    pub wet_concrete_bearer: WetConcreteBearer,
    /// Wet-concrete self-weight factor.  Provenance: user
    /// coefficient, code default 1.0, GUI-editable with reset
    /// (self-weight factors are user-specified per standing
    /// rule); no code value is claimed.
    #[serde(default = "default_one", skip_serializing_if = "is_one")]
    pub wet_concrete_factor: f64,
}

impl Default for CompositeSectionDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            member: 0,
            part1_material: None,
            part1_section: None,
            part2_material: None,
            part2_section: None,
            effective_stage: String::new(),
            wet_concrete_bearer: WetConcreteBearer::default(),
            wet_concrete_factor: 1.0,
        }
    }
}

/// One Time Loads entry: the structure `group`'s members get
/// a one-off concrete-age offset `age_offset_days` when the
/// named `stage` activates it, which must come after the
/// stage that activated the members (same stage does not
/// count and is refused).  The offset enters creep, shrinkage
/// and modulus development through the members' age clock;
/// stage durations remain the single source of elapsed time,
/// so the offset is never double-counted against them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimeLoadEntry {
    /// Unique name.
    pub name: String,
    /// Structure group whose members take the offset.
    pub group: String,
    /// Construction stage (name) activating the offset.
    pub stage: String,
    /// Age offset (days, GUI-editable, default 0).  Provenance:
    /// user erection/curing record, not a code coefficient;
    /// native Time Loads semantics unverified (partial).
    pub age_offset_days: f64,
}

impl Default for TimeLoadEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            group: String::new(),
            stage: String::new(),
            age_offset_days: 0.0,
        }
    }
}

impl TimeLoadEntry {
    /// Provenance of the editable coefficient (shown in the GUI):
    /// user data from the erection / curing record, not a code
    /// coefficient; the native command semantics are unverified.
    pub fn provenance() -> Vec<design_codes::time_dependent::ParamInfo> {
        use design_codes::time_dependent::{ParamInfo, VerificationStatus};
        vec![ParamInfo {
            key: "age_offset_days",
            label: "龄期偏移 age_offset_days",
            unit: "d",
            default: 0.0,
            status: VerificationStatus::Partial,
            source: "user erection/curing record (GUI-editable, default 0); Apus CSa dual-clock semantics — native Time Loads semantics unverified (partial)",
        }]
    }
}

/// The 16 boundary types a Boundary Change set can check for
/// participation in the switch.  Activation classes (opening
/// sheet 2026-12-28): core types switch in CSa; stiffness
/// reduction / beam & plate end release / beam end offset close
/// in CSb; the rest are recorded but not in CSa.  The exact
/// Civil NX 16-type list is unverified — this is the Apus
/// mapping of its own boundary classes (partial).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoundaryChangeType {
    Support,
    PointSpring,
    GeneralSpring,
    SurfaceSpring,
    SoilSpring,
    ElasticLink,
    RigidLink,
    GeneralLink,
    LinearConstraint,
    SeismicDevice,
    NodeAxes,
    BeamEndRelease,
    PlateEndRelease,
    BeamEndOffset,
    StiffnessReduction,
    GapHook,
}

/// When a checked boundary-change type takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryChangeActivation {
    /// Switches in CSa.
    CoreCsa,
    /// Closes in CSb; checked now = named not-yet-effective.
    DeferredCsb,
    /// Recorded only; not part of CSa.
    NotInCsa,
}

impl BoundaryChangeType {
    pub const ALL: [Self; 16] = [
        Self::Support,
        Self::PointSpring,
        Self::GeneralSpring,
        Self::SurfaceSpring,
        Self::SoilSpring,
        Self::ElasticLink,
        Self::RigidLink,
        Self::GeneralLink,
        Self::LinearConstraint,
        Self::SeismicDevice,
        Self::NodeAxes,
        Self::BeamEndRelease,
        Self::PlateEndRelease,
        Self::BeamEndOffset,
        Self::StiffnessReduction,
        Self::GapHook,
    ];

    /// Civil-style English label (zh_table key).
    pub fn label(self) -> &'static str {
        match self {
            Self::Support => "Supports",
            Self::PointSpring => "Point Springs",
            Self::GeneralSpring => "General Springs",
            Self::SurfaceSpring => "Surface Springs",
            Self::SoilSpring => "Soil Springs",
            Self::ElasticLink => "Elastic Links",
            Self::RigidLink => "Rigid Links",
            Self::GeneralLink => "General Links",
            Self::LinearConstraint => "Linear Constraints",
            Self::SeismicDevice => "Seismic Devices",
            Self::NodeAxes => "Node Local Axes",
            Self::BeamEndRelease => "Beam End Releases",
            Self::PlateEndRelease => "Plate End Releases",
            Self::BeamEndOffset => "Beam End Offsets",
            Self::StiffnessReduction => "Stiffness Reduction",
            Self::GapHook => "Gap / Hook",
        }
    }

    /// Stable code for the AI surface.
    pub fn code(self) -> &'static str {
        match self {
            Self::Support => "support",
            Self::PointSpring => "point_spring",
            Self::GeneralSpring => "general_spring",
            Self::SurfaceSpring => "surface_spring",
            Self::SoilSpring => "soil_spring",
            Self::ElasticLink => "elastic_link",
            Self::RigidLink => "rigid_link",
            Self::GeneralLink => "general_link",
            Self::LinearConstraint => "linear_constraint",
            Self::SeismicDevice => "seismic_device",
            Self::NodeAxes => "node_axes",
            Self::BeamEndRelease => "beam_end_release",
            Self::PlateEndRelease => "plate_end_release",
            Self::BeamEndOffset => "beam_end_offset",
            Self::StiffnessReduction => "stiffness_reduction",
            Self::GapHook => "gap_hook",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.code() == code)
    }

    pub fn activation(self) -> BoundaryChangeActivation {
        match self {
            Self::Support
            | Self::PointSpring
            | Self::GeneralSpring
            | Self::SurfaceSpring
            | Self::ElasticLink
            | Self::RigidLink
            | Self::GeneralLink
            | Self::LinearConstraint => BoundaryChangeActivation::CoreCsa,
            Self::BeamEndRelease
            | Self::PlateEndRelease
            | Self::BeamEndOffset
            | Self::StiffnessReduction => BoundaryChangeActivation::DeferredCsb,
            Self::SoilSpring | Self::SeismicDevice | Self::NodeAxes | Self::GapHook => {
                BoundaryChangeActivation::NotInCsa
            }
        }
    }
}

/// One Boundary Change combination definition: a set of boundary
/// groups plus the boundary types checked to participate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoundaryChangeSet {
    /// Unique name; assignments reference it by name.
    pub name: String,
    /// Boundary group names participating in the switch.
    pub boundary_groups: Vec<String>,
    /// Checked boundary types (subset of the 16, no duplicates).
    pub types: Vec<BoundaryChangeType>,
    /// Stiffness-reduction factor for the Stiffness Reduction
    /// type.  Provenance: user coefficient, code default 1.0
    /// (no reduction), GUI-editable with reset; the type itself
    /// closes in CSb, so a factor ≠ 1 is warned not-yet-effective.
    #[serde(default = "default_one", skip_serializing_if = "is_one")]
    pub stiffness_reduction_factor: f64,
}

impl Default for BoundaryChangeSet {
    fn default() -> Self {
        Self {
            name: String::new(),
            boundary_groups: Vec::new(),
            types: Vec::new(),
            stiffness_reduction_factor: 1.0,
        }
    }
}

impl BoundaryChangeSet {
    /// Checked types that do not switch in CSa (named in
    /// warnings / GUI, never silently ignored).
    pub fn non_core_types(&self) -> Vec<BoundaryChangeType> {
        self.types
            .iter()
            .copied()
            .filter(|t| t.activation() != BoundaryChangeActivation::CoreCsa)
            .collect()
    }
}

/// What a Boundary Change set is assigned to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoundaryChangeTarget {
    /// A static load case id.
    LoadCase(u32),
    /// An analysis kind code (see [`ANALYSIS_KINDS`]).
    Analysis(String),
}

/// Analysis kinds a Boundary Change set can be assigned to
/// (stable codes; labels are zh_table keys).
pub const ANALYSIS_KINDS: &[(&str, &str)] = &[
    ("construction_stage", "Construction Stage Analysis"),
    ("p_delta", "P-Delta Analysis"),
    ("buckling", "Buckling Analysis"),
    ("eigen", "Eigenvalue Analysis"),
    ("response_spectrum", "Response Spectrum Analysis"),
    ("time_history", "Time History Analysis"),
    ("pushover", "Pushover Analysis"),
    ("moving_load", "Moving Load Analysis"),
    ("settlement", "Settlement Analysis"),
    ("nonlinear", "Nonlinear Analysis"),
];

/// Label of an analysis-kind code, if known.
pub fn analysis_kind_label(code: &str) -> Option<&'static str> {
    ANALYSIS_KINDS
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, l)| *l)
}

/// One row of the Boundary Change assignment table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundaryChangeAssignment {
    /// Boundary Change set name.
    pub set: String,
    /// Load case / analysis the set applies to.
    pub target: BoundaryChangeTarget,
    /// Disabled rows are recorded but do not apply.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

/// External Type marker for one load case: the case's
/// pretension is an external-type (force-pair) loadcase.
/// Single-field switch — no numeric fields (opening sheet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalPretensionCase {
    /// Load case id.
    pub case: u32,
    /// `true` = external type; an explicit `false` row records
    /// the case as deliberately internal.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub external_pretension: bool,
}

/// The single additive CS/PS data block (`LoadsData::cs_ps`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CsPsData {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub composite_sections: Vec<CompositeSectionDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub time_loads: Vec<TimeLoadEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub boundary_changes: Vec<BoundaryChangeSet>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub boundary_assignments: Vec<BoundaryChangeAssignment>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub external_cases: Vec<ExternalPretensionCase>,
}

/// Model references [`CsPsData::validate`] checks against.
/// Stage / group membership is name-keyed (dangling names are
/// refused by name); `structure_group_members` also feeds the
/// member-vs-group Time Loads overlap warning.
#[derive(Debug, Default)]
pub struct CsPsRefs<'a> {
    pub members: &'a [u32],
    pub materials: &'a [u32],
    pub sections: &'a [u32],
    pub cases: &'a [u32],
    pub stage_names: &'a [&'a str],
    /// `(structure group name, member ids)`.
    pub structure_groups: &'a [(&'a str, &'a [u32])],
    pub boundary_group_names: &'a [&'a str],
    /// `(creep-override group name, member ids)` — a Time Load
    /// overlapping one is refused (one creep path per member).
    pub creep_override_groups: &'a [(&'a str, &'a [u32])],
}

impl CsPsData {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// True when any class carries data (export-loss / summary
    /// gate; an explicit `external_pretension: false` row still
    /// counts as recorded data).
    pub fn is_empty(&self) -> bool {
        self.composite_sections.is_empty()
            && self.time_loads.is_empty()
            && self.boundary_changes.is_empty()
            && self.boundary_assignments.is_empty()
            && self.external_cases.is_empty()
    }

    /// Composite definition of a member, if any.
    pub fn composite_of(&self, member: u32) -> Option<&CompositeSectionDef> {
        self.composite_sections.iter().find(|c| c.member == member)
    }

    /// Boundary Change set by name, if defined.
    pub fn boundary_change(&self, name: &str) -> Option<&BoundaryChangeSet> {
        self.boundary_changes.iter().find(|s| s.name == name)
    }

    /// Whether a load case is marked External Type.
    pub fn is_external_case(&self, case: u32) -> bool {
        self.external_cases
            .iter()
            .any(|e| e.case == case && e.external_pretension)
    }

    /// Named warnings the analysis run must surface for data the
    /// solver does not apply yet (composite-section definitions,
    /// CSb).  Boundary-change non-core types warn through the
    /// solver plan instead, so they are not duplicated here.
    pub fn solver_warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.composite_sections.is_empty() {
            out.push(trf!(
                "{} composite-section definition(s) recorded — not applied by the solver yet (CSb); results do not include composite-section action",
                "已记录 {} 条组合截面定义——求解器尚未应用（CSb）；结果不含组合截面作用",
                self.composite_sections.len()
            ));
        }
        out
    }

    /// Enabled Boundary Change sets assigned to a load case.
    pub fn boundary_sets_for_case(&self, case: u32) -> Vec<&BoundaryChangeSet> {
        self.boundary_assignments
            .iter()
            .filter(|a| a.enabled && a.target == BoundaryChangeTarget::LoadCase(case))
            .filter_map(|a| self.boundary_change(&a.set))
            .collect()
    }

    /// Enabled Boundary Change sets assigned to an analysis kind.
    pub fn boundary_sets_for_analysis(&self, kind: &str) -> Vec<&BoundaryChangeSet> {
        self.boundary_assignments
            .iter()
            .filter(|a| {
                a.enabled && matches!(&a.target, BoundaryChangeTarget::Analysis(k) if k == kind)
            })
            .filter_map(|a| self.boundary_change(&a.set))
            .collect()
    }

    /// Drop every reference to member `m` (delete cascade).
    /// Time loads name structure groups, not members, and are
    /// untouched (the group membership cascade is the stage
    /// data's own).
    pub fn remove_member(&mut self, m: u32) {
        self.composite_sections.retain(|c| c.member != m);
    }

    /// Drop every reference to load case `case` (delete cascade).
    pub fn remove_case(&mut self, case: u32) {
        self.external_cases.retain(|e| e.case != case);
        self.boundary_assignments
            .retain(|a| a.target != BoundaryChangeTarget::LoadCase(case));
    }

    /// Named export-loss lines for data MGT / MIDAS JSON does
    /// not carry (empty when the block is empty).  `verb` is
    /// "exported" / "merged" like the other uncarried warnings.
    pub fn uncarried_warnings(&self, verb: &str) -> Vec<String> {
        let mut out = Vec::new();
        if !self.composite_sections.is_empty() {
            out.push(format!(
                "{} composite-section-for-CS definition(s) not {verb} (subset has no record for them; recorded only, solver application is CSb)",
                self.composite_sections.len()
            ));
        }
        if !self.time_loads.is_empty() {
            out.push(format!(
                "{} time-load age-offset entr(ies) not {verb} (subset has no record for them)",
                self.time_loads.len()
            ));
        }
        if !self.boundary_changes.is_empty() || !self.boundary_assignments.is_empty() {
            out.push(format!(
                "{} boundary-change set(s) and {} assignment(s) not {verb} (subset has no record for them)",
                self.boundary_changes.len(),
                self.boundary_assignments.len()
            ));
        }
        if !self.external_cases.is_empty() {
            out.push(format!(
                "{} external-type pretension load-case marker(s) not {verb} (subset has no record for them)",
                self.external_cases.len()
            ));
        }
        out
    }

    /// Validate references and values against the model.
    /// Illegal / dangling references are named errors;
    /// legal-but-not-yet-effective data returns named warnings.
    pub fn validate(&self, refs: &CsPsRefs) -> Result<Vec<String>, String> {
        let mut warnings = Vec::new();
        let has_member = |m: u32| refs.members.contains(&m);

        // ── Composite Section definitions ──────────────────────
        let mut seen_members = HashSet::new();
        for c in &self.composite_sections {
            if c.name.trim().is_empty() {
                return Err(trf!(
                    "composite section (element {}): name must not be empty",
                    "组合截面（单元 {}）：名称不能为空",
                    c.member
                ));
            }
            if !has_member(c.member) {
                return Err(trf!(
                    "composite section '{}': element {} does not exist",
                    "组合截面 '{}'：单元 {} 不存在",
                    c.name,
                    c.member
                ));
            }
            if !seen_members.insert(c.member) {
                return Err(trf!(
                    "composite section '{}': element {} already has a composite-section definition (one per element)",
                    "组合截面 '{}'：单元 {} 已有组合截面定义（每单元一条）",
                    c.name,
                    c.member
                ));
            }
            for (what, id, pool) in [
                ("part 1 material", c.part1_material, refs.materials),
                ("part 2 material", c.part2_material, refs.materials),
                ("part 1 section", c.part1_section, refs.sections),
                ("part 2 section", c.part2_section, refs.sections),
            ] {
                if let Some(id) = id
                    && !pool.contains(&id)
                {
                    return Err(trf!(
                        "composite section '{}': {what} #{id} does not exist",
                        "组合截面 '{}'：{what} #{id} 不存在",
                        c.name
                    ));
                }
            }
            if c.effective_stage.trim().is_empty() {
                warnings.push(trf!(
                    "composite section '{}' (element {}): no effective stage assigned yet — the definition is recorded only and does not take effect (solver application is CSb)",
                    "组合截面 '{}'（单元 {}）：尚未指定生效阶段——定义仅记录、不生效（求解应用在 CSb）",
                    c.name,
                    c.member
                ));
            } else if !refs.stage_names.contains(&c.effective_stage.as_str()) {
                return Err(trf!(
                    "composite section '{}': effective stage '{}' does not exist (dangling stage reference)",
                    "组合截面 '{}'：生效阶段 '{}' 不存在（阶段引用悬空）",
                    c.name,
                    c.effective_stage
                ));
            }
            if !c.wet_concrete_factor.is_finite() || c.wet_concrete_factor < 0.0 {
                return Err(trf!(
                    "composite section '{}': wet-concrete factor must be finite and ≥ 0",
                    "组合截面 '{}'：湿混凝土自重系数必须为有限值且 ≥ 0",
                    c.name
                ));
            }
        }
        if !self.composite_sections.is_empty() {
            warnings.push(trf!(
                "{} composite-section definition(s) recorded — not applied by the solver yet (CSb); results do not include composite-section action",
                "已记录 {} 条组合截面定义——求解器尚未应用（CSb）；结果不含组合截面作用",
                self.composite_sections.len()
            ));
        }

        // ── Time Loads ─────────────────────────────────────────
        // Solver semantics: named
        // entries on structure groups, activated by a named
        // stage; overlapping entries and Creep-override overlap
        // refused by name (one creep path per member).  The
        // same-stage activation refusal needs the stage
        // activation table and lives in `validate_cs_ps`.
        let mut seen_tl_names: HashSet<&str> = HashSet::new();
        let mut claimed: std::collections::HashMap<u32, &str> = std::collections::HashMap::new();
        for t in &self.time_loads {
            if t.name.trim().is_empty() || !seen_tl_names.insert(t.name.as_str()) {
                return Err(trf!(
                    "time load '{}': empty or duplicate name",
                    "时间荷载“{}”：名称为空或重复",
                    t.name
                ));
            }
            if !(t.age_offset_days.is_finite() && (0.0..=36500.0).contains(&t.age_offset_days)) {
                return Err(trf!(
                    "time load '{}': age_offset_days must be within [0, 36500]",
                    "时间荷载“{}”：age_offset_days 须在 [0， 36500] 内",
                    t.name
                ));
            }
            let Some((_, ids)) = refs.structure_groups.iter().find(|(n, _)| *n == t.group) else {
                return Err(trf!(
                    "time load '{}': structure group '{}' does not exist (dangling group reference)",
                    "时间荷载“{}”：结构组“{}”不存在（组引用悬空）",
                    t.name,
                    t.group
                ));
            };
            if ids.is_empty() {
                return Err(trf!(
                    "time load '{}': structure group '{}' has no elements",
                    "时间荷载“{}”：结构组“{}”无单元",
                    t.name,
                    t.group
                ));
            }
            if !refs.stage_names.contains(&t.stage.as_str()) {
                return Err(trf!(
                    "time load '{}': construction stage '{}' does not exist (dangling stage reference)",
                    "时间荷载“{}”：施工阶段“{}”不存在（阶段引用悬空）",
                    t.name,
                    t.stage
                ));
            }
            for id in *ids {
                if let Some(other) = claimed.insert(*id, t.name.as_str()) {
                    return Err(trf!(
                        "time loads '{other}' and '{}' both cover element {id} — the age offset would be ambiguous / double-counted, refused",
                        "时间荷载“{other}”与“{}”同时覆盖单元 {id}——龄期偏移不明确/会双计，已拒绝",
                        t.name
                    ));
                }
                if let Some((g, _)) = refs
                    .creep_override_groups
                    .iter()
                    .find(|(_, m)| m.contains(id))
                {
                    return Err(trf!(
                        "element {id} takes creep from both time load '{}' and Creep source '{g}' (creep coefficient override) — one creep path per member, refused; remove the element from one of the two",
                        "单元 {id} 同时由时间荷载“{}”与 Creep 来源“{g}”（徐变系数覆盖）定义徐变——每构件一条徐变路径，已拒绝；请将单元移出其一",
                        t.name
                    ));
                }
            }
        }

        // ── Boundary Change sets ───────────────────────────────
        let mut seen_sets: HashSet<&str> = HashSet::new();
        for s in &self.boundary_changes {
            if s.name.trim().is_empty() {
                return Err(trf!(
                    "boundary change set: name must not be empty",
                    "边界变更集：名称不能为空"
                ));
            }
            if !seen_sets.insert(s.name.as_str()) {
                return Err(trf!(
                    "boundary change set '{}' is defined twice",
                    "边界变更集 '{}' 重复定义",
                    s.name
                ));
            }
            if s.boundary_groups.is_empty() {
                return Err(trf!(
                    "boundary change set '{}': no boundary group selected",
                    "边界变更集 '{}'：未选择边界组",
                    s.name
                ));
            }
            let mut seen_groups: HashSet<&str> = HashSet::new();
            for g in &s.boundary_groups {
                if !refs.boundary_group_names.contains(&g.as_str()) {
                    return Err(trf!(
                        "boundary change set '{}': boundary group '{g}' does not exist (dangling group reference)",
                        "边界变更集 '{}'：边界组 '{g}' 不存在（组引用悬空）",
                        s.name
                    ));
                }
                if !seen_groups.insert(g.as_str()) {
                    return Err(trf!(
                        "boundary change set '{}': boundary group '{g}' listed twice",
                        "边界变更集 '{}'：边界组 '{g}' 重复列出",
                        s.name
                    ));
                }
            }
            let mut seen_types = HashSet::new();
            for t in &s.types {
                if !seen_types.insert(*t) {
                    return Err(trf!(
                        "boundary change set '{}': type '{}' checked twice",
                        "边界变更集 '{}'：类型 '{}' 重复勾选",
                        s.name,
                        t.label()
                    ));
                }
            }
            if !s.stiffness_reduction_factor.is_finite()
                || s.stiffness_reduction_factor <= 0.0
                || s.stiffness_reduction_factor > 1.0
            {
                return Err(trf!(
                    "boundary change set '{}': stiffness-reduction factor must be in (0, 1]",
                    "边界变更集 '{}'：刚度折减系数必须在 (0, 1] 内",
                    s.name
                ));
            }
            for t in s.non_core_types() {
                warnings.push(match t.activation() {
                    BoundaryChangeActivation::DeferredCsb => trf!(
                        "boundary change set '{}': type '{}' is checked but closes in CSb — it does not switch in CSa (named, not ignored)",
                        "边界变更集 '{}'：类型 '{}' 已勾选但在 CSb 收口——CSa 不切换（具名提示，非静默忽略）",
                        s.name,
                        t.label()
                    ),
                    _ => trf!(
                        "boundary change set '{}': type '{}' is checked but is not part of CSa — it does not switch (named, not ignored)",
                        "边界变更集 '{}'：类型 '{}' 已勾选但不在 CSa 范围——不切换（具名提示，非静默忽略）",
                        s.name,
                        t.label()
                    ),
                });
            }
            if s.stiffness_reduction_factor != 1.0
                && !s.types.contains(&BoundaryChangeType::StiffnessReduction)
            {
                warnings.push(trf!(
                    "boundary change set '{}': stiffness-reduction factor {} is set but the Stiffness Reduction type is not checked — the factor has no effect",
                    "边界变更集 '{}'：刚度折减系数 {} 已设置但未勾选刚度折减类型——系数不生效",
                    s.name,
                    s.stiffness_reduction_factor
                ));
            }
        }

        // ── Boundary Change assignments ────────────────────────
        let mut seen_assign: HashSet<(String, String)> = HashSet::new();
        for a in &self.boundary_assignments {
            if self.boundary_change(&a.set).is_none() {
                return Err(trf!(
                    "boundary change assignment: set '{}' does not exist (dangling set reference)",
                    "边界变更指派：变更集 '{}' 不存在（引用悬空）",
                    a.set
                ));
            }
            let target_key = match &a.target {
                BoundaryChangeTarget::LoadCase(case) => {
                    if !refs.cases.contains(case) {
                        return Err(trf!(
                            "boundary change assignment (set '{}'): load case #{case} does not exist",
                            "边界变更指派（变更集 '{}'）：荷载工况 #{case} 不存在",
                            a.set
                        ));
                    }
                    format!("case:{case}")
                }
                BoundaryChangeTarget::Analysis(kind) => {
                    if analysis_kind_label(kind).is_none() {
                        return Err(trf!(
                            "boundary change assignment (set '{}'): unknown analysis kind '{kind}' (expected one of: {})",
                            "边界变更指派（变更集 '{}'）：未知分析类型 '{kind}'（应为：{}）",
                            a.set,
                            ANALYSIS_KINDS
                                .iter()
                                .map(|(c, _)| *c)
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    format!("analysis:{kind}")
                }
            };
            if !seen_assign.insert((a.set.clone(), target_key)) {
                return Err(trf!(
                    "boundary change assignment: set '{}' is assigned to the same target twice",
                    "边界变更指派：变更集 '{}' 对同一目标重复指派",
                    a.set
                ));
            }
        }

        // ── External Type markers ──────────────────────────────
        let mut seen_cases = HashSet::new();
        for e in &self.external_cases {
            if !refs.cases.contains(&e.case) {
                return Err(trf!(
                    "external type: load case #{} does not exist",
                    "体外型工况：荷载工况 #{} 不存在",
                    e.case
                ));
            }
            if !seen_cases.insert(e.case) {
                return Err(trf!(
                    "external type: load case #{} is marked twice (one marker per case)",
                    "体外型工况：荷载工况 #{} 重复标记（每工况一条）",
                    e.case
                ));
            }
        }

        Ok(warnings)
    }
}

impl crate::edit_model::EditModel {
    /// CSa CS/PS data-layer validation against this model
    /// (illegal / dangling references refused by name;
    /// not-yet-effective data returned as named warnings).
    /// `data` is the candidate loads block, so stage / group
    /// names are checked against the candidate stage data —
    /// renaming or deleting a stage/group that CS/PS data
    /// references is refused at the edit, never left dangling.
    pub fn validate_cs_ps(&self, data: &crate::loads::LoadsData) -> Result<Vec<String>, String> {
        if data.cs_ps.is_empty() {
            return Ok(Vec::new());
        }
        let members: Vec<u32> = self.members().iter().map(|m| m.id.0).collect();
        let materials: Vec<u32> = self.materials().iter().map(|m| m.id.0).collect();
        let sections: Vec<u32> = self.sections().iter().map(|s| s.id.0).collect();
        let cases: Vec<u32> = self.load_cases().iter().map(|c| c.id.0).collect();
        let stage_names: Vec<&str> = data.stage.stages.iter().map(|s| s.name.as_str()).collect();
        let structure_groups: Vec<(&str, &[u32])> = data
            .stage
            .structure_groups
            .iter()
            .map(|g| (g.name.as_str(), g.ids.as_slice()))
            .collect();
        let boundary_group_names: Vec<&str> = data
            .stage
            .boundary_groups
            .iter()
            .map(|g| g.name.as_str())
            .collect();
        // Creep-override groups with their member ids (one
        // creep path per member against Time Loads).
        let creep_override_groups: Vec<(&str, &[u32])> = data
            .stage
            .creep_overrides
            .iter()
            .filter_map(|o| {
                data.stage
                    .structure_groups
                    .iter()
                    .find(|g| g.name == o.group)
                    .map(|g| (o.group.as_str(), g.ids.as_slice()))
            })
            .collect();
        let warnings = data.cs_ps.validate(&CsPsRefs {
            members: &members,
            materials: &materials,
            sections: &sections,
            cases: &cases,
            stage_names: &stage_names,
            structure_groups: &structure_groups,
            boundary_group_names: &boundary_group_names,
            creep_override_groups: &creep_override_groups,
        })?;
        // Time Load activation order: the activating stage must
        // come after each member's activation stage — same stage
        // does not count, refused by name at the edit; the staged
        // solver re-checks at run time.
        let cs = &data.stage;
        let activation_stage = |id: u32, upto: usize| -> Option<usize> {
            let grouped = cs.structure_groups.iter().any(|g| g.ids.contains(&id));
            let mut active_since: Option<usize> = if grouped { None } else { Some(0) };
            let in_group = |name: &str| {
                cs.structure_groups
                    .iter()
                    .any(|g| g.name == name && g.ids.contains(&id))
            };
            for (si, st) in cs.stages.iter().enumerate().take(upto + 1) {
                if (si > 0 || grouped) && st.elements_off.iter().any(|g| in_group(g)) {
                    active_since = None;
                }
                if active_since.is_none() && st.elements_on.iter().any(|a| in_group(&a.group)) {
                    active_since = Some(si);
                }
            }
            active_since
        };
        for t in &data.cs_ps.time_loads {
            let si = cs.stages.iter().position(|st| st.name == t.stage);
            let ids = cs
                .structure_groups
                .iter()
                .find(|g| g.name == t.group)
                .map(|g| g.ids.as_slice())
                .unwrap_or(&[]);
            // Dangling stage/group already refused above.
            let Some(si) = si else { continue };
            for id in ids {
                match activation_stage(*id, si) {
                    Some(a) if a < si => {}
                    Some(_) => {
                        return Err(trf!(
                            "time load '{}' is activated in stage '{}', the same stage that activates element {id} — the age offset is not counted in the activation stage; activate it in a later stage",
                            "时间荷载“{}”在阶段“{}”激活，与单元 {id} 的激活阶段相同——龄期偏移在激活阶段不计入；请在后续阶段激活",
                            t.name,
                            t.stage
                        ));
                    }
                    None => {
                        return Err(trf!(
                            "time load '{}' is activated in stage '{}' but element {id} is not active then (not yet activated or already removed) — activate it in a stage after the element's activation",
                            "时间荷载“{}”在阶段“{}”激活，但单元 {id} 当时未激活（尚未激活或已拆除）——请在单元激活后的阶段激活",
                            t.name,
                            t.stage
                        ));
                    }
                }
            }
        }
        Ok(warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs<'a>(
        members: &'a [u32],
        stages: &'a [&'a str],
        sg: &'a [(&'a str, &'a [u32])],
        bg: &'a [&'a str],
    ) -> CsPsRefs<'a> {
        CsPsRefs {
            members,
            materials: &[1, 2],
            sections: &[1, 2],
            cases: &[0, 1],
            stage_names: stages,
            structure_groups: sg,
            boundary_group_names: bg,
            creep_override_groups: &[],
        }
    }

    #[test]
    fn old_file_defaults_and_round_trip() {
        // Absent block (old project files) deserialises to default.
        let d: CsPsData = serde_json::from_str("{}").unwrap();
        assert!(d.is_default() && d.is_empty());
        // Default block serialises to an empty object (skipped by
        // the LoadsData field attribute in practice).
        assert_eq!(serde_json::to_string(&d).unwrap(), "{}");
        let full = CsPsData {
            composite_sections: vec![CompositeSectionDef {
                name: "C1".into(),
                member: 3,
                part1_material: Some(1),
                part1_section: Some(1),
                part2_material: Some(2),
                part2_section: Some(2),
                effective_stage: "S2".into(),
                wet_concrete_bearer: WetConcreteBearer::CompositeSection,
                wet_concrete_factor: 1.05,
            }],
            time_loads: vec![
                TimeLoadEntry {
                    name: "TL1".into(),
                    group: "SG".into(),
                    stage: "S2".into(),
                    age_offset_days: 7.0,
                },
                TimeLoadEntry {
                    name: "TL2".into(),
                    group: "SG2".into(),
                    stage: "S2".into(),
                    age_offset_days: 14.0,
                },
            ],
            boundary_changes: vec![BoundaryChangeSet {
                name: "BC1".into(),
                boundary_groups: vec!["BG".into()],
                types: vec![
                    BoundaryChangeType::Support,
                    BoundaryChangeType::StiffnessReduction,
                ],
                stiffness_reduction_factor: 0.8,
            }],
            boundary_assignments: vec![
                BoundaryChangeAssignment {
                    set: "BC1".into(),
                    target: BoundaryChangeTarget::LoadCase(0),
                    enabled: true,
                },
                BoundaryChangeAssignment {
                    set: "BC1".into(),
                    target: BoundaryChangeTarget::Analysis("p_delta".into()),
                    enabled: false,
                },
            ],
            external_cases: vec![ExternalPretensionCase {
                case: 1,
                external_pretension: true,
            }],
        };
        let json = serde_json::to_string(&full).unwrap();
        let back: CsPsData = serde_json::from_str(&json).unwrap();
        assert_eq!(back, full);
        // Wet-concrete bearer defaults to the steel part.
        let c: CompositeSectionDef = serde_json::from_str(r#"{"name":"x","member":1}"#).unwrap();
        assert_eq!(c.wet_concrete_bearer, WetConcreteBearer::SteelPart);
        assert_eq!(c.wet_concrete_factor, 1.0);
        // External marker defaults to external_pretension = true.
        let e: ExternalPretensionCase = serde_json::from_str(r#"{"case":2}"#).unwrap();
        assert!(e.external_pretension);
    }

    #[test]
    fn sixteen_types_with_activation_classes() {
        assert_eq!(BoundaryChangeType::ALL.len(), 16);
        let mut codes: Vec<&str> = BoundaryChangeType::ALL.iter().map(|t| t.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 16);
        for t in BoundaryChangeType::ALL {
            assert_eq!(BoundaryChangeType::from_code(t.code()), Some(t));
        }
        let core = BoundaryChangeType::ALL
            .iter()
            .filter(|t| t.activation() == BoundaryChangeActivation::CoreCsa)
            .count();
        let csb = BoundaryChangeType::ALL
            .iter()
            .filter(|t| t.activation() == BoundaryChangeActivation::DeferredCsb)
            .count();
        assert_eq!((core, csb), (8, 4));
    }

    #[test]
    fn validation_refuses_dangling_and_illegal_by_name() {
        let members = [3u32, 4];
        let stages = ["S1", "S2"];
        let sg_ids = [3u32];
        let sg = [("SG", sg_ids.as_slice())];
        let bg = ["BG"];
        let r = refs(&members, &stages, &sg, &bg);

        let mut d = CsPsData::default();
        d.composite_sections.push(CompositeSectionDef {
            name: "C1".into(),
            member: 3,
            effective_stage: "S9".into(),
            ..Default::default()
        });
        let e = d.validate(&r).unwrap_err();
        assert!(e.contains("S9") && e.contains("dangling"), "{e}");

        d.composite_sections[0].effective_stage = "S2".into();
        d.composite_sections[0].part1_material = Some(99);
        let e = d.validate(&r).unwrap_err();
        assert!(e.contains("part 1 material #99"), "{e}");
        d.composite_sections[0].part1_material = None;
        // Duplicate member definition refused.
        d.composite_sections.push(CompositeSectionDef {
            name: "C2".into(),
            member: 3,
            ..Default::default()
        });
        assert!(d.validate(&r).unwrap_err().contains("one per element"));
        d.composite_sections.pop();
        // Legal composite: warned not-yet-effective, not an error.
        let w = d.validate(&r).unwrap();
        assert!(w.iter().any(|x| x.contains("not applied")), "{w:?}");

        // Time load: duplicate name /
        // dangling group / dangling stage / out-of-range offset
        // / overlapping entries / creep-override overlap, all
        // refused by name.
        let mut d = CsPsData::default();
        d.time_loads.push(TimeLoadEntry {
            name: "TL1".into(),
            group: "NOPE".into(),
            stage: "S2".into(),
            age_offset_days: 1.0,
        });
        assert!(d.validate(&r).unwrap_err().contains("dangling"));
        d.time_loads[0].group = "SG".into();
        d.time_loads[0].stage = "GHOST".into();
        assert!(d.validate(&r).unwrap_err().contains("GHOST"));
        d.time_loads[0].stage = "S2".into();
        d.time_loads[0].age_offset_days = -1.0;
        assert!(d.validate(&r).unwrap_err().contains("[0, 36500]"));
        d.time_loads[0].age_offset_days = 7.0;
        d.validate(&r).unwrap();
        // Second entry covering the same element: refused, not
        // summed / precedence-resolved.
        d.time_loads.push(TimeLoadEntry {
            name: "TL2".into(),
            group: "SG".into(),
            stage: "S2".into(),
            age_offset_days: 3.0,
        });
        let e = d.validate(&r).unwrap_err();
        assert!(e.contains("TL1") && e.contains("TL2"), "{e}");
        d.time_loads[1].name = "TL1".into();
        assert!(d.validate(&r).unwrap_err().contains("duplicate"));
        d.time_loads.pop();
        // Creep-override overlap: one creep path per member.
        let creep = [("SG", sg_ids.as_slice())];
        let r2 = CsPsRefs {
            creep_override_groups: &creep,
            ..refs(&members, &stages, &sg, &bg)
        };
        let e = d.validate(&r2).unwrap_err();
        assert!(e.contains("one creep path"), "{e}");

        // Boundary change: dangling group, factor range, non-core
        // type warning, dangling assignment set / case / kind.
        let mut d = CsPsData::default();
        d.boundary_changes.push(BoundaryChangeSet {
            name: "BC".into(),
            boundary_groups: vec!["NOPE".into()],
            types: vec![BoundaryChangeType::Support],
            stiffness_reduction_factor: 1.0,
        });
        assert!(d.validate(&r).unwrap_err().contains("dangling"));
        d.boundary_changes[0].boundary_groups = vec!["BG".into()];
        d.boundary_changes[0].stiffness_reduction_factor = 1.5;
        assert!(d.validate(&r).unwrap_err().contains("(0, 1]"));
        d.boundary_changes[0].stiffness_reduction_factor = 0.8;
        d.boundary_changes[0].types = vec![BoundaryChangeType::BeamEndRelease];
        let w = d.validate(&r).unwrap();
        assert!(w.iter().any(|x| x.contains("CSb")), "{w:?}");
        d.boundary_assignments.push(BoundaryChangeAssignment {
            set: "GHOST".into(),
            target: BoundaryChangeTarget::LoadCase(0),
            enabled: true,
        });
        assert!(d.validate(&r).unwrap_err().contains("dangling"));
        d.boundary_assignments[0].set = "BC".into();
        d.boundary_assignments[0].target = BoundaryChangeTarget::LoadCase(77);
        assert!(d.validate(&r).unwrap_err().contains("#77"));
        d.boundary_assignments[0].target = BoundaryChangeTarget::Analysis("banana".into());
        assert!(d.validate(&r).unwrap_err().contains("banana"));

        // External marker: dangling case / duplicate.
        let mut d = CsPsData::default();
        d.external_cases.push(ExternalPretensionCase {
            case: 42,
            external_pretension: true,
        });
        assert!(d.validate(&r).unwrap_err().contains("#42"));
        d.external_cases[0].case = 1;
        d.external_cases.push(ExternalPretensionCase {
            case: 1,
            external_pretension: false,
        });
        assert!(d.validate(&r).unwrap_err().contains("twice"));
    }

    #[test]
    fn fingerprint_covers_cs_ps_and_old_files_load() {
        let mut m = crate::model::build_portal_edit();
        let member = m.members()[0].id.0;
        let case = m.load_cases()[0].id.0;
        let fp0 = crate::result_file::model_fingerprint(&m).unwrap();
        let hash0 = m.fingerprint();
        m.edit_loads(|l| {
            l.cs_ps.composite_sections.push(CompositeSectionDef {
                name: "C1".into(),
                member,
                ..Default::default()
            });
            l.cs_ps.external_cases.push(ExternalPretensionCase {
                case,
                external_pretension: true,
            });
        })
        .unwrap();
        // .aps SHA-256 fingerprint and the revision fingerprint
        // both cover the new block.
        assert_ne!(crate::result_file::model_fingerprint(&m).unwrap(), fp0);
        assert_ne!(m.fingerprint(), hash0);
        // Round trip through the project format.
        let json = crate::persistence::serialize_project(&m).unwrap();
        assert!(json.contains("cs_ps"), "block persisted");
        let back = crate::persistence::deserialize_project(&json).unwrap();
        assert_eq!(back.loads().cs_ps, m.loads().cs_ps);
        assert_eq!(
            crate::result_file::model_fingerprint(&back).unwrap(),
            crate::result_file::model_fingerprint(&m).unwrap()
        );
        // Old file without the block loads with defaults.
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        fn strip(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(map) => {
                    map.remove("cs_ps");
                    for x in map.values_mut() {
                        strip(x);
                    }
                }
                serde_json::Value::Array(items) => {
                    for x in items {
                        strip(x);
                    }
                }
                _ => {}
            }
        }
        strip(&mut value);
        let old = crate::persistence::deserialize_project(&value.to_string()).unwrap();
        assert!(old.loads().cs_ps.is_default());
        // Dangling stage reference refused at the edit by name.
        let err = m
            .edit_loads(|l| {
                l.cs_ps.composite_sections[0].effective_stage = "GHOST".into();
            })
            .unwrap_err();
        assert!(err.message().contains("GHOST"), "{}", err.message());
    }

    #[test]
    fn time_load_same_stage_activation_refused_at_edit() {
        // Negative benchmark (opening sheet): the Time Load
        // group must activate in a stage after its members'
        // activation stage; same stage does not count.
        let mut m = crate::model::build_portal_edit();
        let member = m.members()[0].id.0;
        m.edit_loads(|l| {
            l.stage.structure_groups.push(crate::stage::NamedGroup {
                name: "SG".into(),
                ids: vec![member],
            });
            l.stage.stages.push(crate::stage::StageDef {
                name: "S1".into(),
                duration: 10.0,
                elements_on: vec![crate::stage::GroupActivation {
                    group: "SG".into(),
                    age: 7.0,
                }],
                ..Default::default()
            });
            l.stage.stages.push(crate::stage::StageDef {
                name: "S2".into(),
                duration: 30.0,
                ..Default::default()
            });
        })
        .unwrap();
        let err = m
            .edit_loads(|l| {
                l.cs_ps.time_loads.push(TimeLoadEntry {
                    name: "TL1".into(),
                    group: "SG".into(),
                    stage: "S1".into(),
                    age_offset_days: 200.0,
                });
            })
            .unwrap_err();
        assert!(err.message().contains("TL1"), "{}", err.message());
        // Later stage is legal; renaming that stage afterwards
        // is refused (dangling reference never lands).
        m.edit_loads(|l| {
            l.cs_ps.time_loads.push(TimeLoadEntry {
                name: "TL1".into(),
                group: "SG".into(),
                stage: "S2".into(),
                age_offset_days: 200.0,
            });
        })
        .unwrap();
        let err = m
            .edit_loads(|l| l.stage.stages[1].name = "S2x".into())
            .unwrap_err();
        assert!(err.message().contains("S2"), "{}", err.message());
        // Creep-override overlap refused at the edit too.
        let err = m
            .edit_loads(|l| {
                l.stage.creep_overrides.push(crate::stage::CreepOverride {
                    group: "SG".into(),
                    mode: 0,
                    value: 2.0,
                });
            })
            .unwrap_err();
        assert!(
            err.message().contains("one creep path"),
            "{}",
            err.message()
        );
    }

    #[test]
    fn delete_cascades_and_uncarried_warnings() {
        let mut d = CsPsData {
            composite_sections: vec![CompositeSectionDef {
                name: "C".into(),
                member: 3,
                ..Default::default()
            }],
            time_loads: vec![TimeLoadEntry {
                name: "TL1".into(),
                group: "SG".into(),
                stage: "S2".into(),
                age_offset_days: 2.0,
            }],
            boundary_changes: vec![BoundaryChangeSet {
                name: "BC".into(),
                boundary_groups: vec!["BG".into()],
                types: vec![BoundaryChangeType::Support],
                stiffness_reduction_factor: 1.0,
            }],
            boundary_assignments: vec![BoundaryChangeAssignment {
                set: "BC".into(),
                target: BoundaryChangeTarget::LoadCase(0),
                enabled: true,
            }],
            external_cases: vec![ExternalPretensionCase {
                case: 0,
                external_pretension: true,
            }],
        };
        let w = d.uncarried_warnings("exported");
        assert_eq!(w.len(), 4, "{w:?}");
        assert!(w.iter().all(|x| x.contains("not exported")));
        d.remove_member(3);
        assert!(d.composite_sections.is_empty());
        // Time loads are group-keyed: untouched by member delete.
        assert_eq!(d.time_loads.len(), 1);
        d.remove_case(0);
        assert!(d.external_cases.is_empty());
        assert!(d.boundary_assignments.is_empty());
        assert!(
            CsPsData::default()
                .uncarried_warnings("exported")
                .is_empty()
        );
    }
}
