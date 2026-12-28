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
//!   shape frozen into the format in CSa (member, two
//!   material/section parts, effective stage by name,
//!   wet-concrete self-weight bearer switch defaulting to the
//!   steel part alone); CSb applies it in the construction-stage
//!   analysis: increments before the effective stage keep the
//!   part 1 section with frozen history, increments from the
//!   effective stage use the transformed section (part 2 scaled
//!   by the modulus ratios, coaxial parts — centroid offset /
//!   neutral-axis shift not modelled, partial), and the
//!   wet-concrete self weight is applied exactly once per the
//!   bearer rule.  Static load cases and the PostCS final-stage
//!   boundary state do not include composite action (named
//!   warning); an incomplete definition is refused by name at
//!   the stage run, never silently ignored.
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
//!   in CSa and the stiffness-reduction / release / offset types
//!   switch in CSb (see `boundary_change`); the remaining types
//!   are not switched yet — checked ones are named in warnings,
//!   never ignored.  Several enabled sets may target the same
//!   case/analysis (union rule); a set with no type checked
//!   switches nothing and is named in a warning.
//! * **External Type Loadcase for Pretension** — per-load-case
//!   `external_pretension` marker row (single-field switch, no
//!   numeric fields), the only store of the marker.  The solver
//!   applies it as an external force pair and refuses P-Delta /
//!   buckling / Gap-Hook combinations by name.
//!
//! CSb line C adds three classes to the same block (entry-level,
//! partial — native Civil NX fields unverified):
//!
//! * **Prestress Beam Loads** — simplified parabolic-tendon
//!   equivalent loads `{name, case, member, force P, e_end,
//!   e_mid}` applied in the static assembly of the named case
//!   (see [`PrestressBeamLoad`] for the eccentricity sign
//!   convention).  A member already covered by a tendon profile
//!   is refused by name — the two prestress inputs must never
//!   double-count on one element.
//! * **Tendon Location for Composite Section** — which part a
//!   tendon's eccentricity is referenced to
//!   ([`TendonLocationEntry`]); recorded caliber, stated by name
//!   in stage analysis when the tendon is stressed at/after the
//!   composite section becomes effective.  Equivalent loads are
//!   **not** recomputed for the shifted composite neutral axis
//!   (partial, never faked).
//! * **Pre-Composite Section** — a member composite from its
//!   activation stage ([`PreCompositeSectionDef`]); stage
//!   assembly converts it to an equivalent
//!   [`CompositeSectionDef`] effective at that stage
//!   ([`CsPsData::effective_composite_sections`]).  Static
//!   (non-stage) results do not include composite action and
//!   say so by name.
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
/// (shape frozen in CSa; applied by the construction-stage
/// solver since CSb — see the module doc).  Part 1 must be the
/// element's own material / section: pre-effective increments
/// and the element's self-weight packet already carry part 1,
/// so a mismatch is refused by name at the stage run.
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
    /// section is effective.  Empty = incomplete (warned at the
    /// edit, refused by name at the stage run); a non-empty
    /// name that does not exist is refused.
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
/// reduction / beam & plate end release / beam end offset switch
/// in CSb; the rest are recorded but not switched yet.  The exact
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
    /// Switches in CSb (stiffness reduction, beam / plate end
    /// release, beam end offset).
    EffectiveCsb,
    /// Recorded only; not switched yet.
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
            | Self::StiffnessReduction => BoundaryChangeActivation::EffectiveCsb,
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
    /// (no reduction), GUI-editable with reset; with the type
    /// checked, members with an end node in one of the set's
    /// boundary groups take `E`/`G` × factor (CSb; several sets
    /// compose by product).  A factor ≠ 1 without the type
    /// checked is warned as having no effect.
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
    /// Checked types that do not switch yet (the four recorded-
    /// only types; named in warnings / GUI, never silently
    /// ignored).  The CSa core and CSb types switch for real.
    pub fn non_core_types(&self) -> Vec<BoundaryChangeType> {
        self.types
            .iter()
            .copied()
            .filter(|t| t.activation() == BoundaryChangeActivation::NotInCsa)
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

/// One Prestress Beam Load (CSb): a simplified parabolic tendon
/// on one beam element, applied as equivalent loads in the
/// static assembly of `case`.
///
/// Sign convention (stated wherever shown): eccentricities
/// `e_end` / `e_mid` are measured from the member centroid
/// along **−local z** — positive **downward** at β = 0 (local z
/// up, Civil NX ECS), i.e. the usual sagging tendon below the
/// centroid has `e_mid > e_end ≥ 0`.  The equivalent load set
/// (constant force `P`, parabola through `e_end` at both ends
/// and `e_mid` at midspan) is the classic one, produced by the
/// same `tendon_packet` path as staged tendons with packet
/// eccentricities `[-e_end, -e_mid, -e_end]` on local axis z:
///
/// * upward uniform load `w = 8·P·(e_mid − e_end)/L²` along
///   local +z (the member-local vertical at β = 0),
/// * end moments `P·e_end` (hogging) and the anchorage
///   transverse components from the end slopes,
/// * the axial compression pair `P` at the two ends.
///
/// Entry-level partial: constant `P` (no friction / loss model —
/// that is the tendon-profile path), one parabola per element,
/// eccentricity in the local-z plane only.  A member already
/// covered by a tendon profile is refused by name (double
/// counting); remove one of the two inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrestressBeamLoad {
    /// Unique name.
    pub name: String,
    /// Load case the equivalent loads belong to.
    pub case: u32,
    /// Beam element carrying the tendon.
    pub member: u32,
    /// Tendon force P (N, tension positive, must be > 0).
    /// Provenance: user design value (effective prestress after
    /// losses, as entered), GUI-editable; no code default is
    /// claimed (partial: native field unverified).
    pub force: f64,
    /// End eccentricity (m, positive downward = −local z).
    pub e_end: f64,
    /// Midspan eccentricity (m, positive downward = −local z).
    pub e_mid: f64,
    /// j-end eccentricity when it differs from `e_end`
    /// (absent = symmetric ends, the entry-level shape).
    /// Divide/split generates it so each piece keeps the exact
    /// parabola segment instead of an approximation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e_end_j: Option<f64>,
}

impl Default for PrestressBeamLoad {
    fn default() -> Self {
        Self {
            name: String::new(),
            case: 0,
            member: 0,
            force: 0.0,
            e_end: 0.0,
            e_mid: 0.0,
            e_end_j: None,
        }
    }
}

impl PrestressBeamLoad {
    /// j-end eccentricity (`e_end` when symmetric).
    pub fn e_end_j(&self) -> f64 {
        self.e_end_j.unwrap_or(self.e_end)
    }

    /// Eccentricity at length fraction `xi` of the parabola
    /// through (0, e_end), (½, e_mid), (1, e_end_j).
    pub fn eccentricity_at(&self, xi: f64) -> f64 {
        let (a, m, b) = (self.e_end, self.e_mid, self.e_end_j());
        // Lagrange basis at 0, ½, 1.
        a * (2.0 * xi - 1.0) * (xi - 1.0) + m * 4.0 * xi * (1.0 - xi) + b * xi * (2.0 * xi - 1.0)
    }
}

/// Which part of a composite section a tendon's eccentricity is
/// referenced to (Tendon Location for Composite Section).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TendonCompositeLocation {
    /// Part 1 (steel part) centroid — the pre-composite
    /// reference; after the composite section becomes effective
    /// the composite neutral-axis shift is not accounted for
    /// (named warning in stage analysis, partial).
    #[default]
    Part1,
    /// Part 2 (concrete part) centroid.
    Part2,
    /// The composite-section centroid.
    Composite,
}

impl TendonCompositeLocation {
    pub const ALL: [Self; 3] = [Self::Part1, Self::Part2, Self::Composite];

    /// Civil-style English label (zh_table key).
    pub fn label(self) -> &'static str {
        match self {
            Self::Part1 => "Part 1",
            Self::Part2 => "Part 2",
            Self::Composite => "Composite Section",
        }
    }

    /// Stable code for the AI surface.
    pub fn code(self) -> &'static str {
        match self {
            Self::Part1 => "part1",
            Self::Part2 => "part2",
            Self::Composite => "composite",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.code() == code)
    }
}

/// One Tendon Location for Composite Section entry: tendon
/// `tendon`'s eccentricity on element `member` is referenced to
/// `location`.  Recorded caliber only — the staged solver does
/// not recompute the tendon equivalent loads for the composite
/// neutral-axis shift; when the tendon is stressed at/after the
/// composite effective stage the run states the caliber by name
/// (partial, never a silent recompute or a silent ignore).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TendonLocationEntry {
    /// Tendon profile name.
    pub tendon: String,
    /// Element of the tendon chain the entry applies to; the
    /// element must carry a composite (or pre-composite)
    /// definition, refused by name otherwise.
    pub member: u32,
    /// Eccentricity reference part.
    pub location: TendonCompositeLocation,
}

impl Default for TendonLocationEntry {
    fn default() -> Self {
        Self {
            tendon: String::new(),
            member: 0,
            location: TendonCompositeLocation::default(),
        }
    }
}

/// One Pre-Composite Section definition: the member is
/// composite from its activation stage on (no steel-only
/// phase).  Stage assembly converts it to an equivalent
/// [`CompositeSectionDef`] effective at the member's activation
/// stage, wet-concrete bearer = composite section, factor 1
/// ([`CsPsData::effective_composite_sections`]); a member with
/// both a pre-composite and a composite definition is refused
/// by name.  Static (non-stage) analysis does not include
/// composite action and warns by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PreCompositeSectionDef {
    /// Display label (not a key; one definition per member).
    pub name: String,
    /// Member the pre-composite section belongs to.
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
}

impl Default for PreCompositeSectionDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            member: 0,
            part1_material: None,
            part1_section: None,
            part2_material: None,
            part2_section: None,
        }
    }
}

impl PreCompositeSectionDef {
    /// The equivalent composite definition effective at
    /// `activation_stage` (the member's activation stage name).
    pub fn to_composite(&self, activation_stage: &str) -> CompositeSectionDef {
        CompositeSectionDef {
            name: self.name.clone(),
            member: self.member,
            part1_material: self.part1_material,
            part1_section: self.part1_section,
            part2_material: self.part2_material,
            part2_section: self.part2_section,
            effective_stage: activation_stage.to_string(),
            wet_concrete_bearer: WetConcreteBearer::CompositeSection,
            wet_concrete_factor: 1.0,
        }
    }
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
    /// CSb Prestress Beam Loads (equivalent loads in the named
    /// static case).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub prestress_beam_loads: Vec<PrestressBeamLoad>,
    /// CSb Tendon Location for Composite Section entries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tendon_locations: Vec<TendonLocationEntry>,
    /// CSb Pre-Composite Section definitions.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pre_composite_sections: Vec<PreCompositeSectionDef>,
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
    /// `(tendon profile name, chain member ids)` — Tendon
    /// Location entries must name an existing tendon and an
    /// element of its chain; a Prestress Beam Load on an
    /// element a tendon profile already covers is refused
    /// (double counting).
    pub tendon_profiles: &'a [(&'a str, &'a [u32])],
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
            && self.prestress_beam_loads.is_empty()
            && self.tendon_locations.is_empty()
            && self.pre_composite_sections.is_empty()
    }

    /// Composite definition of a member, if any.
    pub fn composite_of(&self, member: u32) -> Option<&CompositeSectionDef> {
        self.composite_sections.iter().find(|c| c.member == member)
    }

    /// Pre-composite definition of a member, if any.
    pub fn pre_composite_of(&self, member: u32) -> Option<&PreCompositeSectionDef> {
        self.pre_composite_sections
            .iter()
            .find(|c| c.member == member)
    }

    /// Tendon-location entry for one (tendon, member), if any.
    pub fn tendon_location(&self, tendon: &str, member: u32) -> Option<&TendonLocationEntry> {
        self.tendon_locations
            .iter()
            .find(|t| t.tendon == tendon && t.member == member)
    }

    /// Composite definitions the stage assembly works with:
    /// the recorded definitions plus each pre-composite
    /// definition converted to an equivalent definition
    /// effective at its member's activation stage
    /// (`activation_stage` maps a member id to that stage's
    /// name; `None` = the member never activates, refused by
    /// name).  A member carrying both kinds is refused by
    /// [`validate`](Self::validate) before this is called; the
    /// conversion itself never merges or drops a definition.
    pub fn effective_composite_sections(
        &self,
        activation_stage: &dyn Fn(u32) -> Option<String>,
    ) -> Result<Vec<CompositeSectionDef>, String> {
        let mut out = self.composite_sections.clone();
        for p in &self.pre_composite_sections {
            let Some(stage) = activation_stage(p.member) else {
                return Err(trf!(
                    "pre-composite section '{}': element {} is never activated by any construction stage — the composite section has no effective stage; activate the element in a stage or remove the definition",
                    "预组合截面 '{}'：单元 {} 未被任何施工阶段激活——组合截面无生效阶段；请在某阶段激活该单元或删除定义",
                    p.name,
                    p.member
                ));
            };
            out.push(p.to_composite(&stage));
        }
        Ok(out)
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

    /// Named warnings the analysis run must surface for the
    /// composite-section definitions: they apply in the
    /// construction-stage analysis only, so the static results
    /// of the same run must say they exclude composite action
    /// (the stage results carry their own per-definition
    /// warnings from the staged solver).  Boundary-change
    /// non-switching types warn through the solver plan instead, so
    /// they are not duplicated here.
    pub fn solver_warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.composite_sections.is_empty() {
            out.push(trf!(
                "{} composite-section definition(s): applied in the construction-stage analysis from each effective stage (wet-concrete self weight once, bearer per definition); static load cases and the PostCS final-stage boundary state do not include composite-section action; the transformed section assumes both parts coaxial — centroid offset / neutral-axis shift is not modelled (partial)",
                "{} 条组合截面定义：在施工阶段分析中自各自生效阶段起应用（湿混凝土自重只施加一次，承担方按定义）；静力工况与 PostCS 最终阶段边界状态不含组合截面作用；换算截面假定两部分同轴——形心偏移/中性轴移动未建模（partial）",
                self.composite_sections.len()
            ));
        }
        if !self.pre_composite_sections.is_empty() {
            out.push(trf!(
                "{} pre-composite section definition(s) recorded — converted to composite definitions effective at the members' activation stage for stage analysis; static (non-stage) results do not include composite-section action",
                "已记录 {} 条预组合截面定义——阶段分析中转为自构件激活阶段生效的组合截面定义；静力（非阶段）结果不含组合截面作用",
                self.pre_composite_sections.len()
            ));
        }
        if !self.tendon_locations.is_empty() {
            out.push(trf!(
                "{} tendon-location entr(ies) recorded — the eccentricity reference caliber is stated in stage analysis; tendon equivalent loads are not recomputed for the composite neutral-axis shift (partial)",
                "已记录 {} 条组合截面钢束位置条目——偏心参照口径在阶段分析中具名说明；钢束等效荷载不按组合中性轴偏移重算（partial）",
                self.tendon_locations.len()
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
        self.prestress_beam_loads.retain(|p| p.member != m);
        self.tendon_locations.retain(|t| t.member != m);
        self.pre_composite_sections.retain(|p| p.member != m);
    }

    /// Drop every reference to load case `case` (delete cascade).
    pub fn remove_case(&mut self, case: u32) {
        self.external_cases.retain(|e| e.case != case);
        self.boundary_assignments
            .retain(|a| a.target != BoundaryChangeTarget::LoadCase(case));
        self.prestress_beam_loads.retain(|p| p.case != case);
    }

    /// Named export-loss lines for data MGT / MIDAS JSON does
    /// not carry (empty when the block is empty).  `verb` is
    /// "exported" / "merged" like the other uncarried warnings.
    pub fn uncarried_warnings(&self, verb: &str) -> Vec<String> {
        let mut out = Vec::new();
        if !self.composite_sections.is_empty() {
            out.push(format!(
                "{} composite-section-for-CS definition(s) not {verb} (subset has no record for them)",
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
        if !self.prestress_beam_loads.is_empty() {
            out.push(format!(
                "{} prestress beam load(s) not {verb} (subset has no record for them; the equivalent loads are not carried either)",
                self.prestress_beam_loads.len()
            ));
        }
        if !self.tendon_locations.is_empty() {
            out.push(format!(
                "{} tendon-location-for-composite-section entr(ies) not {verb} (subset has no record for them)",
                self.tendon_locations.len()
            ));
        }
        if !self.pre_composite_sections.is_empty() {
            out.push(format!(
                "{} pre-composite section definition(s) not {verb} (subset has no record for them)",
                self.pre_composite_sections.len()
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
                warnings.push(trf!(
                    "composite section '{}' (element {}): incomplete definition — missing {}; the construction-stage analysis will refuse to run until it is completed or removed (static results do not include composite-section action)",
                    "组合截面 '{}'（单元 {}）：定义不完整——缺 {}；补全或删除前施工阶段分析将拒绝运行（静力结果不含组合截面作用）",
                    c.name,
                    c.member,
                    missing.join(", ")
                ));
            }
            if c.effective_stage.trim().is_empty() {
                // Covered by the incomplete-definition warning above.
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
        warnings.extend(self.solver_warnings());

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
                warnings.push(trf!(
                    "boundary change set '{}': type '{}' is checked but is not switched yet in Apus (partial) — it does not switch (named, not ignored)",
                    "边界变更集 '{}'：类型 '{}' 已勾选但 Apus 尚未切换（partial）——不切换（具名提示，非静默忽略）",
                    s.name,
                    t.label()
                ));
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

        // ── Prestress Beam Loads (CSb) ─────────────────────────
        let mut seen_pbl_names: HashSet<&str> = HashSet::new();
        for p in &self.prestress_beam_loads {
            if p.name.trim().is_empty() || !seen_pbl_names.insert(p.name.as_str()) {
                return Err(trf!(
                    "prestress beam load '{}': empty or duplicate name",
                    "预应力梁单元荷载“{}”：名称为空或重复",
                    p.name
                ));
            }
            if !has_member(p.member) {
                return Err(trf!(
                    "prestress beam load '{}': element {} does not exist",
                    "预应力梁单元荷载 '{}'：单元 {} 不存在",
                    p.name,
                    p.member
                ));
            }
            if !refs.cases.contains(&p.case) {
                return Err(trf!(
                    "prestress beam load '{}': load case #{} does not exist",
                    "预应力梁单元荷载 '{}'：荷载工况 #{} 不存在",
                    p.name,
                    p.case
                ));
            }
            if !p.force.is_finite() || p.force <= 0.0 {
                return Err(trf!(
                    "prestress beam load '{}': force P must be finite and > 0 (tension positive)",
                    "预应力梁单元荷载 '{}'：力 P 必须为有限值且 > 0（拉力为正）",
                    p.name
                ));
            }
            if !p.e_end.is_finite() || !p.e_mid.is_finite() || !p.e_end_j().is_finite() {
                return Err(trf!(
                    "prestress beam load '{}': eccentricities e_end / e_mid must be finite (positive downward, −local z)",
                    "预应力梁单元荷载 '{}'：偏心 e_end / e_mid 必须为有限值（向下为正，−局部 z）",
                    p.name
                ));
            }
            // Double-counting guard: a tendon profile already
            // prestresses this element through the staged path;
            // adding the simplified equivalent loads would count
            // the prestress twice.  Refused by name — remove one
            // of the two inputs.
            if let Some((tendon, _)) = refs
                .tendon_profiles
                .iter()
                .find(|(_, chain)| chain.contains(&p.member))
            {
                return Err(trf!(
                    "prestress beam load '{}': element {} is already covered by tendon profile '{tendon}' — the prestress would be counted twice, refused; remove the prestress beam load or take the element out of the tendon profile",
                    "预应力梁单元荷载 '{}'：单元 {} 已被钢束线形“{tendon}”覆盖——预应力会双计，已拒绝；请删除预应力梁单元荷载或将单元移出钢束线形",
                    p.name,
                    p.member
                ));
            }
        }

        // ── Pre-Composite Sections (CSb) ───────────────────────
        let mut seen_pre_members = HashSet::new();
        for p in &self.pre_composite_sections {
            if p.name.trim().is_empty() {
                return Err(trf!(
                    "pre-composite section (element {}): name must not be empty",
                    "预组合截面（单元 {}）：名称不能为空",
                    p.member
                ));
            }
            if !has_member(p.member) {
                return Err(trf!(
                    "pre-composite section '{}': element {} does not exist",
                    "预组合截面 '{}'：单元 {} 不存在",
                    p.name,
                    p.member
                ));
            }
            if !seen_pre_members.insert(p.member) {
                return Err(trf!(
                    "pre-composite section '{}': element {} already has a pre-composite definition (one per element)",
                    "预组合截面 '{}'：单元 {} 已有预组合截面定义（每单元一条）",
                    p.name,
                    p.member
                ));
            }
            if let Some(c) = self.composite_of(p.member) {
                return Err(trf!(
                    "pre-composite section '{}': element {} already has composite-section definition '{}' — a member is either pre-composite (composite from activation) or composite from its effective stage, not both, refused; remove one definition",
                    "预组合截面 '{}'：单元 {} 已有组合截面定义“{}”——构件或为预组合（自激活起组合）或为自生效阶段组合，二者不可同存，已拒绝；请删除其一",
                    p.name,
                    p.member,
                    c.name
                ));
            }
            for (what, id, pool) in [
                ("part 1 material", p.part1_material, refs.materials),
                ("part 2 material", p.part2_material, refs.materials),
                ("part 1 section", p.part1_section, refs.sections),
                ("part 2 section", p.part2_section, refs.sections),
            ] {
                if let Some(id) = id
                    && !pool.contains(&id)
                {
                    return Err(trf!(
                        "pre-composite section '{}': {what} #{id} does not exist",
                        "预组合截面 '{}'：{what} #{id} 不存在",
                        p.name
                    ));
                }
            }
        }

        // ── Tendon Location for Composite Section (CSb) ────────
        let mut seen_locations: HashSet<(&str, u32)> = HashSet::new();
        for t in &self.tendon_locations {
            let Some((_, chain)) = refs
                .tendon_profiles
                .iter()
                .find(|(n, _)| *n == t.tendon.as_str())
            else {
                return Err(trf!(
                    "tendon location: tendon '{}' does not exist (dangling tendon reference)",
                    "组合截面钢束位置：钢束“{}”不存在（钢束引用悬空）",
                    t.tendon
                ));
            };
            if !has_member(t.member) {
                return Err(trf!(
                    "tendon location (tendon '{}'): element {} does not exist",
                    "组合截面钢束位置（钢束 '{}'）：单元 {} 不存在",
                    t.tendon,
                    t.member
                ));
            }
            if !chain.contains(&t.member) {
                return Err(trf!(
                    "tendon location: element {} is not in tendon '{}' chain — the entry would never apply, refused",
                    "组合截面钢束位置：单元 {} 不在钢束“{}”的单元链中——条目永不生效，已拒绝",
                    t.member,
                    t.tendon
                ));
            }
            if self.composite_of(t.member).is_none() && self.pre_composite_of(t.member).is_none() {
                return Err(trf!(
                    "tendon location (tendon '{}', element {}): the element has no composite or pre-composite section definition — define one first or remove the entry, refused",
                    "组合截面钢束位置（钢束 '{}'，单元 {}）：该单元无组合/预组合截面定义——请先定义或删除条目，已拒绝",
                    t.tendon,
                    t.member
                ));
            }
            if !seen_locations.insert((t.tendon.as_str(), t.member)) {
                return Err(trf!(
                    "tendon location: tendon '{}' on element {} is defined twice (one entry per tendon and element)",
                    "组合截面钢束位置：钢束“{}”在单元 {} 上重复定义（每钢束每单元一条）",
                    t.tendon,
                    t.member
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
        let tendon_profiles: Vec<(&str, &[u32])> = data
            .stage
            .tendons
            .profiles
            .iter()
            .map(|t| (t.name.as_str(), t.members.as_slice()))
            .collect();
        let mut warnings = data.cs_ps.validate(&CsPsRefs {
            members: &members,
            materials: &materials,
            sections: &sections,
            cases: &cases,
            stage_names: &stage_names,
            structure_groups: &structure_groups,
            boundary_group_names: &boundary_group_names,
            creep_override_groups: &creep_override_groups,
            tendon_profiles: &tendon_profiles,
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
        // CSb Prestress Beam Loads: eccentricity is along
        // −local z (downward at β = 0).  When the member's
        // local z is not predominantly up (large β, vertical
        // member), "downward" no longer describes it — named
        // warning, the load still applies along −local z.
        for p in &data.cs_ps.prestress_beam_loads {
            if let Some(m) = self.member(crate::edit_model::MemberId(p.member))
                && let (Some(ni), Some(nj)) = (self.node(m.node_i), self.node(m.node_j))
            {
                let d = [nj.x - ni.x, nj.y - ni.y, nj.z - ni.z];
                let l = d[0].hypot(d[1]).hypot(d[2]);
                if l > 0.0 {
                    let x = [d[0] / l, d[1] / l, d[2] / l];
                    let rv = m.ref_vec;
                    let cross = [
                        x[1] * rv[2] - x[2] * rv[1],
                        x[2] * rv[0] - x[0] * rv[2],
                        x[0] * rv[1] - x[1] * rv[0],
                    ];
                    let cn = cross[0].hypot(cross[1]).hypot(cross[2]);
                    if cn > 0.0 && cross[2] / cn < 0.5 {
                        warnings.push(trf!(
                            "prestress beam load '{}': element {} local z is not predominantly up (β / member direction) — eccentricity is applied along −local z, which is not global downward here (partial caliber, stated not hidden)",
                            "预应力梁单元荷载 '{}'：单元 {} 局部 z 非主要向上（β/构件方向所致）——偏心沿 −局部 z 施加，此处并非全局向下（partial 口径，具名说明）",
                            p.name,
                            p.member
                        ));
                    }
                }
            }
        }
        // CSb Pre-Composite: with stages defined, a member no
        // stage activates has no effective stage — refused at
        // the edit (the stage assembly re-checks).  Without
        // stages the definition is recorded only.
        if !cs.stages.is_empty() {
            for p in &data.cs_ps.pre_composite_sections {
                if member_activation_stage(cs, p.member).is_none() {
                    return Err(trf!(
                        "pre-composite section '{}': element {} is never activated by any construction stage — the composite section has no effective stage; activate the element in a stage or remove the definition",
                        "预组合截面 '{}'：单元 {} 未被任何施工阶段激活——组合截面无生效阶段；请在某阶段激活该单元或删除定义",
                        p.name,
                        p.member
                    ));
                }
            }
        }
        Ok(warnings)
    }

    /// CSb stage-assembly conversion interface: composite
    /// definitions plus pre-composite definitions converted to
    /// equivalent definitions effective at their members'
    /// activation stage (see
    /// [`CsPsData::effective_composite_sections`]).  The stage
    /// assembly calls this so a never-activated pre-composite
    /// member is refused by name at assembly, and the composite
    /// solver path consumes one uniform list.
    pub fn effective_composite_sections(&self) -> Result<Vec<CompositeSectionDef>, String> {
        let cs = self.construction();
        self.loads().cs_ps.effective_composite_sections(&|member| {
            member_activation_stage(cs, member)
                .and_then(|si| cs.stages.get(si).map(|s| s.name.clone()))
        })
    }

    /// CSb Tendon Location caliber warnings for the stage run:
    /// one named line per entry whose tendon is stressed
    /// at/after the element's composite section becomes
    /// effective (composite effective stage, or the activation
    /// stage for a pre-composite element).  The equivalent
    /// loads are not recomputed for the composite neutral-axis
    /// shift — the caliber is stated, never faked.  Entries
    /// stressed before the composite is effective need no line
    /// (the part-1 reference is the acting section then).
    pub fn tendon_location_warnings(&self) -> Vec<String> {
        let cs = self.construction();
        let data = &self.loads().cs_ps;
        let mut out = Vec::new();
        for t in &data.tendon_locations {
            let Some(stressed) = cs
                .stages
                .iter()
                .position(|s| s.tendons_on.iter().any(|n| n == &t.tendon))
            else {
                continue;
            };
            let effective = if let Some(c) = data.composite_of(t.member) {
                cs.stages.iter().position(|s| s.name == c.effective_stage)
            } else if data.pre_composite_of(t.member).is_some() {
                member_activation_stage(cs, t.member)
            } else {
                None
            };
            let Some(effective) = effective else { continue };
            if stressed < effective {
                continue;
            }
            let stage_name = &cs.stages[stressed].name;
            out.push(match t.location {
                TendonCompositeLocation::Part1 => trf!(
                    "tendon location: tendon '{}' on element {} is stressed in stage '{stage_name}', at/after the composite section becomes effective, with location = part 1 — eccentricity stays referenced to the part 1 centroid and the composite neutral-axis shift is not accounted for; equivalent loads are not recomputed (partial)",
                    "组合截面钢束位置：钢束“{}”在单元 {} 于阶段“{stage_name}”张拉（组合截面生效时/后），location = part 1——偏心仍以 part 1 形心为参照，组合中性轴偏移未计；等效荷载不重算（partial）",
                    t.tendon,
                    t.member
                ),
                TendonCompositeLocation::Part2 => trf!(
                    "tendon location: tendon '{}' on element {} is stressed in stage '{stage_name}', at/after the composite section becomes effective, with location = part 2 — eccentricity is recorded against the part 2 centroid; equivalent loads are not recomputed for that reference (partial)",
                    "组合截面钢束位置：钢束“{}”在单元 {} 于阶段“{stage_name}”张拉（组合截面生效时/后），location = part 2——偏心记录为以 part 2 形心为参照；等效荷载不按该参照重算（partial）",
                    t.tendon,
                    t.member
                ),
                TendonCompositeLocation::Composite => trf!(
                    "tendon location: tendon '{}' on element {} is stressed in stage '{stage_name}', at/after the composite section becomes effective, with location = composite — eccentricity is recorded against the composite centroid; equivalent loads are not recomputed for that reference (partial)",
                    "组合截面钢束位置：钢束“{}”在单元 {} 于阶段“{stage_name}”张拉（组合截面生效时/后），location = composite——偏心记录为以组合截面形心为参照；等效荷载不按该参照重算（partial）",
                    t.tendon,
                    t.member
                ),
            });
        }
        out
    }
}

/// First construction-stage index activating `member`
/// (ungrouped members are active from stage 0; grouped members
/// from the first stage switching their group on).  `None`
/// when no stage activates it (or there are no stages).
fn member_activation_stage(cs: &crate::stage::ConstructionData, member: u32) -> Option<usize> {
    if cs.stages.is_empty() {
        return None;
    }
    let grouped = cs.structure_groups.iter().any(|g| g.ids.contains(&member));
    if !grouped {
        return Some(0);
    }
    cs.stages.iter().position(|s| {
        s.elements_on.iter().any(|a| {
            cs.structure_groups
                .iter()
                .any(|g| g.name == a.group && g.ids.contains(&member))
        })
    })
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
            tendon_profiles: &[],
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
            prestress_beam_loads: vec![PrestressBeamLoad {
                name: "PBL1".into(),
                case: 0,
                member: 4,
                force: 1.0e6,
                e_end: 0.1,
                e_mid: 0.5,
                e_end_j: None,
            }],
            tendon_locations: vec![TendonLocationEntry {
                tendon: "T1".into(),
                member: 3,
                location: TendonCompositeLocation::Part2,
            }],
            pre_composite_sections: vec![PreCompositeSectionDef {
                name: "PC1".into(),
                member: 4,
                part1_material: Some(1),
                part2_section: Some(2),
                ..Default::default()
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
            .filter(|t| t.activation() == BoundaryChangeActivation::EffectiveCsb)
            .count();
        let rest = BoundaryChangeType::ALL
            .iter()
            .filter(|t| t.activation() == BoundaryChangeActivation::NotInCsa)
            .count();
        assert_eq!((core, csb, rest), (8, 4, 4));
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
        // Incomplete composite (no parts assigned): warned by
        // name with the missing fields, not an edit-time error —
        // the stage run refuses it (CSb).
        let w = d.validate(&r).unwrap();
        assert!(
            w.iter()
                .any(|x| x.contains("incomplete") && x.contains("part 2 material")),
            "{w:?}"
        );
        assert!(
            w.iter().any(|x| x.contains("construction-stage analysis")),
            "{w:?}"
        );
        assert_eq!(d.solver_warnings().len(), 1);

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
        // CSb types switch for real: no not-yet-effective warning;
        // the factor without its type checked still warns.
        d.boundary_changes[0].types = vec![BoundaryChangeType::BeamEndRelease];
        let w = d.validate(&r).unwrap();
        assert!(w.iter().any(|x| x.contains("has no effect")), "{w:?}");
        assert!(!w.iter().any(|x| x.contains("does not switch")), "{w:?}");
        // A recorded-only type still warns by name.
        d.boundary_changes[0].types = vec![
            BoundaryChangeType::StiffnessReduction,
            BoundaryChangeType::SoilSpring,
        ];
        let w = d.validate(&r).unwrap();
        assert!(w.iter().any(|x| x.contains("does not switch")), "{w:?}");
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
            prestress_beam_loads: vec![PrestressBeamLoad {
                name: "PBL1".into(),
                case: 0,
                member: 3,
                force: 1.0e6,
                e_end: 0.1,
                e_mid: 0.5,
                e_end_j: None,
            }],
            tendon_locations: vec![TendonLocationEntry {
                tendon: "T1".into(),
                member: 3,
                location: TendonCompositeLocation::Part1,
            }],
            pre_composite_sections: vec![PreCompositeSectionDef {
                name: "PC1".into(),
                member: 3,
                ..Default::default()
            }],
        };
        let w = d.uncarried_warnings("exported");
        assert_eq!(w.len(), 7, "{w:?}");
        assert!(w.iter().all(|x| x.contains("not exported")));
        d.remove_member(3);
        assert!(d.composite_sections.is_empty());
        assert!(d.prestress_beam_loads.is_empty());
        assert!(d.tendon_locations.is_empty());
        assert!(d.pre_composite_sections.is_empty());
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

    #[test]
    fn csb_validation_refuses_by_name() {
        let members = [3u32, 4];
        let stages = ["S1", "S2"];
        let sg_ids = [3u32];
        let sg = [("SG", sg_ids.as_slice())];
        let bg = ["BG"];
        let chain = [3u32];
        let tendons = [("T1", chain.as_slice())];
        let r = CsPsRefs {
            tendon_profiles: &tendons,
            ..refs(&members, &stages, &sg, &bg)
        };
        let pbl = |member: u32, force: f64| PrestressBeamLoad {
            name: "PBL1".into(),
            case: 0,
            member,
            force,
            e_end: 0.1,
            e_mid: 0.5,
            e_end_j: None,
        };
        // Double-count negative benchmark: element 3 is already
        // covered by tendon profile T1 — refused by name.
        let mut d = CsPsData::default();
        d.prestress_beam_loads.push(pbl(3, 1.0e6));
        let e = d.validate(&r).unwrap_err();
        assert!(e.contains("T1") && e.contains("twice"), "{e}");
        // Same load on the uncovered element is legal.
        d.prestress_beam_loads[0].member = 4;
        d.validate(&r).unwrap();
        // P ≤ 0 / dangling case / dangling member refused.
        d.prestress_beam_loads[0].force = 0.0;
        assert!(d.validate(&r).unwrap_err().contains("> 0"));
        d.prestress_beam_loads[0].force = 1.0e6;
        d.prestress_beam_loads[0].case = 77;
        assert!(d.validate(&r).unwrap_err().contains("#77"));
        d.prestress_beam_loads[0].case = 0;
        d.prestress_beam_loads[0].member = 99;
        assert!(d.validate(&r).unwrap_err().contains("99"));
        d.prestress_beam_loads.clear();

        // Tendon location: no composite definition refused;
        // dangling tendon / element outside the chain refused.
        d.tendon_locations.push(TendonLocationEntry {
            tendon: "T1".into(),
            member: 3,
            location: TendonCompositeLocation::Part1,
        });
        let e = d.validate(&r).unwrap_err();
        assert!(e.contains("no composite"), "{e}");
        d.composite_sections.push(CompositeSectionDef {
            name: "C1".into(),
            member: 3,
            effective_stage: "S2".into(),
            ..Default::default()
        });
        d.validate(&r).unwrap();
        d.tendon_locations[0].tendon = "GHOST".into();
        assert!(d.validate(&r).unwrap_err().contains("GHOST"));
        d.tendon_locations[0].tendon = "T1".into();
        d.tendon_locations[0].member = 4;
        assert!(d.validate(&r).unwrap_err().contains("not in tendon"));
        d.tendon_locations[0].member = 3;
        d.tendon_locations.push(d.tendon_locations[0].clone());
        assert!(d.validate(&r).unwrap_err().contains("twice"));
        d.tendon_locations.pop();

        // Pre-composite conflict negative benchmark: element 3
        // already has a composite definition — refused by name.
        d.pre_composite_sections.push(PreCompositeSectionDef {
            name: "PC1".into(),
            member: 3,
            ..Default::default()
        });
        let e = d.validate(&r).unwrap_err();
        assert!(e.contains("PC1") && e.contains("C1"), "{e}");
        // On another element it is legal; a second definition
        // for the same element and dangling parts are refused.
        d.pre_composite_sections[0].member = 4;
        d.validate(&r).unwrap();
        d.pre_composite_sections.push(PreCompositeSectionDef {
            name: "PC2".into(),
            member: 4,
            ..Default::default()
        });
        assert!(d.validate(&r).unwrap_err().contains("one per element"));
        d.pre_composite_sections.pop();
        d.pre_composite_sections[0].part2_section = Some(99);
        assert!(d.validate(&r).unwrap_err().contains("#99"));
    }

    #[test]
    fn prestress_beam_load_closed_form_benchmark() {
        // Simply supported beam, L = 10 m, two 5 m elements so
        // the midspan moment is read at the joint.  Parabolic
        // tendon P = 1 MN, e_end = 0.1 m, e_mid = 0.5 m
        // (positive downward): upward w = 8P(e_mid−e_end)/L²
        // balanced by the anchorage components, end moments
        // −P·e_end (hogging), midspan moment −P·e_mid, axial
        // −P, zero reactions (self-equilibrated), camber up.
        use crate::edit_model::{EditModel, LoadCaseId, SupportSpec};
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let mid = m.add_node(5.0, 0.0, 0.0).unwrap();
        let b = m.add_node(10.0, 0.0, 0.0).unwrap();
        let m1 = m.add_member(a, mid).unwrap();
        let m2 = m.add_member(mid, b).unwrap();
        m.set_support(
            a,
            SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), Some(0.0), None, None]),
        )
        .unwrap();
        m.set_support(
            b,
            SupportSpec::custom([None, Some(0.0), Some(0.0), None, None, None]),
        )
        .unwrap();
        let whole = PrestressBeamLoad {
            name: "PBL".into(),
            case: 0,
            member: 0,
            force: 1.0e6,
            e_end: 0.1,
            e_mid: 0.5,
            e_end_j: None,
        };
        let piece = |name: &str, member: u32, xi0: f64, xi1: f64| PrestressBeamLoad {
            name: name.into(),
            member,
            e_end: whole.eccentricity_at(xi0),
            e_mid: whole.eccentricity_at(0.5 * (xi0 + xi1)),
            e_end_j: Some(whole.eccentricity_at(xi1)),
            ..whole.clone()
        };
        m.edit_loads(|l| {
            l.cs_ps.prestress_beam_loads = vec![
                piece("PBL-a", m1.0, 0.0, 0.5),
                piece("PBL-b", m2.0, 0.5, 1.0),
            ];
        })
        .unwrap();
        let fm = m.to_frame_model_for_case(LoadCaseId(0)).unwrap();
        // Equivalent uniform load on each piece: the parabola
        // curvature is constant, w = 8P(e_mid−e_end)/L² upward
        // (+local z) on the whole span.
        let w = 8.0 * 1.0e6 * (0.5 - 0.1) / 100.0;
        let mut qz = Vec::new();
        for load in fm.member_loads() {
            if let structural_analysis::FrameMemberLoad::LinearZ { q_i, q_j, .. } = load {
                qz.push((*q_i, *q_j));
            }
        }
        assert_eq!(qz.len(), 2, "{qz:?}");
        for (qi, qj) in qz {
            assert!(
                (qi - w).abs() < 1e-6 * w && (qj - w).abs() < 1e-6 * w,
                "{qi} {qj} vs {w}"
            );
        }
        let res = fm.solve().unwrap();
        // Equilibrium residual: every reaction vanishes.
        for (i, r) in res.reactions.iter().enumerate() {
            assert!(r.abs() < 1e-3, "reaction[{i}] = {r}");
        }
        let f = &res.member_end_forces;
        // Axial compression −P in both pieces (N tension +).
        assert!((-f[0][0] + 1.0e6).abs() < 1.0, "N1 = {}", -f[0][0]);
        assert!((f[1][6] + 1.0e6).abs() < 1.0, "N2 = {}", f[1][6]);
        // End moment −P·e_end, midspan moment −P·e_mid
        // (sagging +: M_i = f[4], M_j = −f[10]).
        assert!((f[0][4] + 0.1e6).abs() < 1.0, "M_end = {}", f[0][4]);
        assert!((-f[0][10] + 0.5e6).abs() < 1.0, "M_mid = {}", -f[0][10]);
        assert!((f[1][4] + 0.5e6).abs() < 1.0, "M_mid2 = {}", f[1][4]);
        assert!((-f[1][10] + 0.1e6).abs() < 1.0, "M_end2 = {}", -f[1][10]);
        // Camber: midspan deflects upward (+Z).
        assert!(
            res.displacements[6 + 2] > 0.0,
            "uz_mid = {}",
            res.displacements[8]
        );
        // A case without the load stays unloaded.
        let ll = m.add_load_case("LL").unwrap();
        let res_ll = m.to_frame_model_for_case(ll).unwrap().solve().unwrap();
        assert!(res_ll.displacements.iter().all(|d| d.abs() < 1e-15));
    }

    #[test]
    fn pre_composite_conversion_and_tendon_location_warnings() {
        // Member in SG activated at S1; composite effective S2
        // for element 3's neighbour is not needed — the
        // pre-composite element converts effective at S1, and a
        // tendon stressed at S2 with location = part 1 warns by
        // name; stressed at S1 (before a composite effective at
        // S2) it does not.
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
                tendons_on: vec!["T1".into()],
                ..Default::default()
            });
            l.stage
                .tendons
                .profiles
                .push(crate::prestress_data::TendonProfileDef {
                    name: "T1".into(),
                    members: vec![member],
                    ..Default::default()
                });
            l.cs_ps.pre_composite_sections.push(PreCompositeSectionDef {
                name: "PC1".into(),
                member,
                ..Default::default()
            });
            l.cs_ps.tendon_locations.push(TendonLocationEntry {
                tendon: "T1".into(),
                member,
                location: TendonCompositeLocation::Part1,
            });
        })
        .unwrap();
        let eff = m.effective_composite_sections().unwrap();
        assert_eq!(eff.len(), 1);
        assert_eq!(eff[0].effective_stage, "S1");
        assert_eq!(
            eff[0].wet_concrete_bearer,
            WetConcreteBearer::CompositeSection
        );
        let w = m.tendon_location_warnings();
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains("part 1") && w[0].contains("not recomputed"),
            "{w:?}"
        );
        // Static face states the caliber too.
        assert!(
            m.loads()
                .cs_ps
                .solver_warnings()
                .iter()
                .any(|x| x.contains("pre-composite"))
        );
        // A pre-composite member no stage activates is refused
        // at the edit by name.
        let other = m.members()[1].id.0;
        let err = m
            .edit_loads(|l| {
                l.stage.structure_groups.push(crate::stage::NamedGroup {
                    name: "SG2".into(),
                    ids: vec![other],
                });
                l.cs_ps.pre_composite_sections.push(PreCompositeSectionDef {
                    name: "PC2".into(),
                    member: other,
                    ..Default::default()
                });
            })
            .unwrap_err();
        assert!(
            err.message().contains("never activated"),
            "{}",
            err.message()
        );
    }
}
