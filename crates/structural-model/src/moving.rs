//! Civil NX P7: moving load data (code, traffic lanes, vehicles, moving
//! load cases, analysis control), the moving-load analysis (influence
//! lines → max / min envelopes, tracer) and the interval arithmetic that
//! lets response-spectrum and moving-load results enter load combinations.
//!
//! Units are SI (N, m).  The JTG D60-2015 values of
//! [`design_codes::jtg_d60`] are in kN and converted here.
//!
//! JTG D60-2015 verification status (see the P7 notes in the feature map):
//! qk / Pk (incl. 2(L0+130)), the 1.2·Pk shear rule, the 550 kN vehicle and
//! the impact-factor formula were checked against secondary sources that
//! quote the clauses; 公路-II级 = 0.75 × 公路-I级, the lane-load placement
//! rule, 1.2·Pk for reactions and the auto L0 (longest span) were verified
//! via the JTG B01-2014 / CJJ 11-2011 wording (secondary); the one-lane
//! factor 1.20 and the longitudinal reduction table stay **partial**.
//! Every value is user-editable ([`JtgD60Settings`], Moving Load Code).

use design_codes::jtg_d60;
use serde::{Deserialize, Serialize};
use structural_analysis::moving::{
    AxleTrain, CriticalArrangement, InfluenceTable, LaneArrangement, LaneGeometry, LanePattern,
    MovingCase as SolverCase, MovingLoadModel, ResponseComponent, SurfaceComponent,
    TravelDirection, VehiclePattern,
};
use structural_analysis::{FrameAnalysisResult3D, FrameSolver3D, ModalResult};

use crate::edit_model::EditModel;
pub use crate::moving_mvb::{
    LaneSupport, LaneSupportScope, OptimizationRow, ReactionPosition, ReactionPositionRow,
    ReductionMomentRow, VehicleClass, VehicleClassEntry, VehicleClassMode,
};
use crate::moving_surface as surf;
use nx_i18n::trf;

/// Moving load code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MovingCode {
    /// China JTG D60-2015 (公路桥涵设计通用规范).
    #[default]
    JtgD60_2015,
}

impl MovingCode {
    pub const fn label(self) -> &'static str {
        match self {
            MovingCode::JtgD60_2015 => "China JTG D60-2015",
        }
    }
}

/// Lane travel direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LaneDirection {
    Forward,
    Backward,
    #[default]
    Both,
}

impl LaneDirection {
    pub const ALL: [LaneDirection; 3] = [
        LaneDirection::Forward,
        LaneDirection::Backward,
        LaneDirection::Both,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            LaneDirection::Forward => "Forward",
            LaneDirection::Backward => "Backward",
            LaneDirection::Both => "Both",
        }
    }
    fn to_solver(self) -> TravelDirection {
        match self {
            LaneDirection::Forward => TravelDirection::Forward,
            LaneDirection::Backward => TravelDirection::Backward,
            LaneDirection::Both => TravelDirection::Both,
        }
    }
}

fn default_sub() -> u32 {
    4
}
fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}

/// Traffic line lane (Civil NX *Traffic Line Lanes*): an ordered element
/// chain with an eccentricity from the element axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrafficLane {
    pub id: u32,
    pub name: String,
    /// Element ids in travel order (continuous chain).
    pub members: Vec<u32>,
    /// Eccentricity of the lane centre (m), positive to the `t × up` side
    /// (`up` = +Z; for a lane along `+X` that is the `−Y` side).  Files of
    /// format version ≤ 4 (Y-up, `+Z` side) keep their physical side when
    /// rotated to Z-up on load.
    #[serde(default)]
    pub eccentricity: f64,
    /// Lane width (m) — display and lateral-distribution placeholder.
    #[serde(default = "default_width")]
    pub width: f64,
    #[serde(default)]
    pub direction: LaneDirection,
    /// Load stations per element (segments).
    #[serde(default = "default_sub")]
    pub subdivisions: u32,
}

fn default_width() -> f64 {
    3.5
}

fn default_track() -> f64 {
    1.8
}

/// Traffic surface lane (Civil NX *Traffic Surface Lanes*, MVa): a
/// strip over a set of plate elements.  The lane centreline runs
/// through the plate-set node centroid along `heading_deg` (plan
/// angle from +X, counter-clockwise), shifted transversely by
/// `offset` (positive to the left of travel); load points are the
/// plate nodes inside the `width` strip.  Only user surface loads
/// and vehicles run on surface lanes — JTG lane load stays on line
/// lanes (no width conversion masquerading as a code value, MVa
/// decision 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceLane {
    pub id: u32,
    pub name: String,
    /// Plate element ids forming the loaded deck area.
    pub plates: Vec<u32>,
    /// Travel heading in plan (degrees from +X).
    #[serde(default)]
    pub heading_deg: f64,
    /// Transverse offset of the lane centre from the plate-set
    /// centroid line (m, positive left of travel).
    #[serde(default)]
    pub offset: f64,
    /// Lane width (m).
    #[serde(default = "default_width")]
    pub width: f64,
    #[serde(default)]
    pub direction: LaneDirection,
    /// Wheel load distribution width (m); `0` = point wheel load
    /// distributed by the plate shape functions.  A positive width
    /// spreads the wheel over load points within the width
    /// (partial: no pavement diffusion model).
    #[serde(default)]
    pub distribution_width: f64,
}

/// Kind of a selected influence-surface response channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChannelKind {
    Displacement,
    Reaction,
    MemberForce,
    /// Plate centroid stress resultant (never a nodal average).
    PlateCentroid,
}

impl ChannelKind {
    pub const ALL: [ChannelKind; 4] = [
        ChannelKind::Displacement,
        ChannelKind::Reaction,
        ChannelKind::MemberForce,
        ChannelKind::PlateCentroid,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            ChannelKind::Displacement => "Displacement",
            ChannelKind::Reaction => "Reaction",
            ChannelKind::MemberForce => "Beam force",
            ChannelKind::PlateCentroid => "Plate centroid force",
        }
    }
}

/// One user-selected response component of the influence surface
/// (MVa channel).  `id` is a node / member / plate model id;
/// `component` is the dof (0..6), member end-force index (0..12) or
/// plate resultant index (0..8: Nx Ny Nxy Mx My Mxy Qx Qy).
/// Unselected components are explicitly unavailable in surface-case
/// envelopes — never zero-filled into combinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SurfaceChannel {
    pub kind: ChannelKind,
    pub id: u32,
    pub component: u8,
}

impl SurfaceChannel {
    pub fn label(&self) -> String {
        const FORCE: [&str; 6] = ["Fx", "Fy", "Fz", "Mx", "My", "Mz"];
        const DISP: [&str; 6] = ["Dx", "Dy", "Dz", "Rx", "Ry", "Rz"];
        const BEAM: [&str; 6] = [
            "Axial", "Shear-y", "Shear-z", "Torsion", "Moment-y", "Moment-z",
        ];
        match self.kind {
            ChannelKind::Displacement => trf!(
                "Displacement N{} {}",
                "位移 N{} {}",
                self.id,
                DISP[(self.component as usize).min(5)]
            ),
            ChannelKind::Reaction => trf!(
                "Reaction N{} {}",
                "反力 N{} {}",
                self.id,
                FORCE[(self.component as usize).min(5)]
            ),
            ChannelKind::MemberForce => trf!(
                "Beam E{} {} ({})",
                "梁单元 E{} {}（{}）",
                self.id,
                BEAM[(self.component as usize % 6).min(5)],
                if self.component >= 6 { "J" } else { "I" }
            ),
            ChannelKind::PlateCentroid => trf!(
                "Plate P{} {} (centroid)",
                "板单元 P{} {}（形心）",
                self.id,
                structural_analysis::moving::PLATE_COMPONENT_NAMES
                    [(self.component as usize).min(7)]
            ),
        }
    }
}

/// 公路 load class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum JtgClass {
    #[default]
    I,
    II,
}

impl JtgClass {
    pub const fn label(self) -> &'static str {
        match self {
            JtgClass::I => "Highway Class I",
            JtgClass::II => "Highway Class II",
        }
    }
    pub fn to_solver(self) -> jtg_d60::HighwayClass {
        match self {
            JtgClass::I => jtg_d60::HighwayClass::I,
            JtgClass::II => jtg_d60::HighwayClass::II,
        }
    }
}

/// Vehicle definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum VehicleKind {
    /// JTG D60 车道荷载 (qk + span-dependent Pk; 1.2·Pk for shear).
    JtgLane { class: JtgClass },
    /// JTG D60 车辆荷载: standard 550 kN vehicle.
    JtgTruck,
    /// User lane load: `q` (N/m), `p` (N), `p_shear` (N).
    UserLane { q: f64, p: f64, p_shear: f64 },
    /// User axle train: `[spacing from the previous axle (m), axle load (N)]`.
    UserTruck { axles: Vec<[f64; 2]> },
    /// User surface load (MVa, surface lanes only): area load `q`
    /// (N/m²) on the adverse influence-surface region plus a
    /// concentrated load `p` (N) at the extreme ordinate.  This is a
    /// user load, not a JTG lane-load width conversion.
    UserSurface { q: f64, p: f64 },
}

impl VehicleKind {
    pub fn label(&self) -> String {
        match self {
            VehicleKind::JtgLane { class } => format!("JTG lane load, {}", class.label()),
            VehicleKind::JtgTruck => "JTG vehicle load 550 kN".into(),
            VehicleKind::UserLane { .. } => "User lane load".into(),
            VehicleKind::UserTruck { .. } => "User vehicle (axle train)".into(),
            VehicleKind::UserSurface { .. } => "User surface load (q + P)".into(),
        }
    }

    /// Axle offsets from the front axle and loads (N), for trucks.
    pub fn train(&self) -> Option<AxleTrain> {
        match self {
            VehicleKind::JtgTruck => Some(AxleTrain {
                axles: jtg_d60::STANDARD_TRUCK
                    .iter()
                    .map(|&(d, p)| (d, p * 1e3))
                    .collect(),
            }),
            VehicleKind::UserTruck { axles } => {
                let mut d = 0.0;
                Some(AxleTrain {
                    axles: axles
                        .iter()
                        .enumerate()
                        .map(|(i, a)| {
                            if i > 0 {
                                d += a[0];
                            }
                            (d, a[1])
                        })
                        .collect(),
                })
            }
            _ => None,
        }
    }
}

/// Vehicle library entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vehicle {
    pub id: u32,
    pub name: String,
    pub kind: VehicleKind,
    /// Wheel track (m, transverse distance of the two wheels of an
    /// axle) for surface-lane vehicle placement; each wheel carries
    /// half the axle load.  Default 1.8 m (JTG vehicle track),
    /// GUI-editable.
    #[serde(default = "default_track")]
    pub wheel_track: f64,
}

/// Moving load case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovingLoadCase {
    pub id: u32,
    pub name: String,
    pub vehicle: u32,
    pub lanes: Vec<u32>,
    #[serde(default = "one_u32")]
    pub min_lanes: u32,
    #[serde(default = "one_u32")]
    pub max_lanes: u32,
    #[serde(default = "one")]
    pub scale: f64,
    /// Computed span L0 (m) for Pk and the longitudinal reduction;
    /// `0` = automatic (longest distance between vertical supports on the
    /// loaded lanes).
    #[serde(default)]
    pub span: f64,
    /// Apply the JTG multi-lane (横向车道布载) factors.
    #[serde(default = "yes")]
    pub lane_factors: bool,
    /// Surface lanes of this case (MVa).  A case loads either line
    /// lanes or surface lanes, never both (mixing is rejected).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_lanes: Vec<u32>,
    /// MVb vehicle class id; when set, the case loads the class
    /// (envelope / weighted sum over its vehicles) instead of the
    /// single `vehicle` (kept as the fallback / first entry).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle_class: Option<u32>,
}

fn one_u32() -> u32 {
    1
}

/// Impact factor option.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ImpactMode {
    /// No impact.
    None,
    /// JTG D60 §4.3.2 from a user fundamental frequency (Hz).
    JtgFrequency { f: f64 },
    /// JTG D60 §4.3.2 from eigen mode `mode` (1-based) of the eigenvalue
    /// analysis.
    #[default]
    JtgMode,
    /// Fixed μ.
    Fixed { mu: f64 },
}

/// Moving load analysis control.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MovingControl {
    #[serde(default)]
    pub impact: ImpactMode,
    /// Eigen mode used by [`ImpactMode::JtgMode`] (1-based).
    #[serde(default = "one_u32")]
    pub impact_mode: u32,
    /// Apply the 1.2·Pk shear rule to support reactions too.
    #[serde(default = "yes")]
    pub pk_shear_reactions: bool,
    /// Apply the JTG longitudinal reduction for L0 ≥ 150 m.
    #[serde(default = "yes")]
    pub longitudinal: bool,
    /// MVa: maximum selected influence-surface channels; a run with
    /// more selected channels is refused before solving.
    #[serde(default = "default_max_channels")]
    pub max_channels: u32,
    /// MVa: line-lane influence-table memory warning threshold
    /// (MiB per lane); warning only, never a refusal.
    #[serde(default = "default_warn_mib")]
    pub line_table_warn_mib: f64,
    /// MVa: surface-lane load-point spacing warning threshold (m);
    /// a coarser mesh under-reads peak ordinates (mesh dependence).
    #[serde(default = "default_spacing_warn")]
    pub surface_spacing_warn: f64,
}

fn default_max_channels() -> u32 {
    200
}
fn default_warn_mib() -> f64 {
    64.0
}
fn default_spacing_warn() -> f64 {
    2.0
}

impl Default for MovingControl {
    fn default() -> Self {
        Self {
            impact: ImpactMode::JtgMode,
            impact_mode: 1,
            pk_shear_reactions: true,
            longitudinal: true,
            max_channels: default_max_channels(),
            line_table_warn_mib: default_warn_mib(),
            surface_spacing_warn: default_spacing_warn(),
        }
    }
}

/// Verification status of a code value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeStatus {
    /// Checked against the code text.
    Verified,
    /// Checked against secondary sources quoting the clause.
    VerifiedSecondary,
    /// Only partly confirmed (conflicting / pre-2015 sources).
    Partial,
}

impl CodeStatus {
    pub const fn label(self) -> &'static str {
        match self {
            CodeStatus::Verified => "verified",
            CodeStatus::VerifiedSecondary => "verified (secondary)",
            CodeStatus::Partial => "partial",
        }
    }
}

/// User-editable JTG D60-2015 values (defaults = code values).  Persisted
/// in [`MovingLoadData::settings`]; mirrors [`jtg_d60::Params`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JtgD60Settings {
    /// qk of 公路-I级 (kN/m).
    pub qk: f64,
    /// Pk (kN) at / below `pk_span_lo`.
    pub pk_lo: f64,
    /// Pk (kN) at / above `pk_span_hi`.
    pub pk_hi: f64,
    /// Pk span breakpoints (m).
    pub pk_span_lo: f64,
    pub pk_span_hi: f64,
    /// 公路-II级 / I级 ratio.
    pub class_ii_ratio: f64,
    /// Pk multiplier for shear effects.
    pub pk_shear_factor: f64,
    /// Multi-lane factors ξ1..ξ8.
    pub lane_factors: [f64; 8],
    /// Longitudinal reduction `[L0 lower bound m, factor]`.
    pub longitudinal: Vec<[f64; 2]>,
    /// Impact μ = a·ln f − b between `mu_f_lo` and `mu_f_hi` Hz.
    pub mu_a: f64,
    pub mu_b: f64,
    pub mu_f_lo: f64,
    pub mu_f_hi: f64,
    pub mu_lo: f64,
    pub mu_hi: f64,
}

impl Default for JtgD60Settings {
    fn default() -> Self {
        Self::from_params(&jtg_d60::Params::default())
    }
}

impl JtgD60Settings {
    pub fn from_params(p: &jtg_d60::Params) -> Self {
        Self {
            qk: p.qk,
            pk_lo: p.pk_lo,
            pk_hi: p.pk_hi,
            pk_span_lo: p.pk_span_lo,
            pk_span_hi: p.pk_span_hi,
            class_ii_ratio: p.class_ii_ratio,
            pk_shear_factor: p.pk_shear_factor,
            lane_factors: p.lane_factors,
            longitudinal: p.longitudinal.iter().map(|&(a, b)| [a, b]).collect(),
            mu_a: p.mu_a,
            mu_b: p.mu_b,
            mu_f_lo: p.mu_f_lo,
            mu_f_hi: p.mu_f_hi,
            mu_lo: p.mu_lo,
            mu_hi: p.mu_hi,
        }
    }

    pub fn to_params(&self) -> jtg_d60::Params {
        jtg_d60::Params {
            qk: self.qk,
            pk_lo: self.pk_lo,
            pk_hi: self.pk_hi,
            pk_span_lo: self.pk_span_lo,
            pk_span_hi: self.pk_span_hi,
            class_ii_ratio: self.class_ii_ratio,
            pk_shear_factor: self.pk_shear_factor,
            lane_factors: self.lane_factors,
            longitudinal: self.longitudinal.iter().map(|v| (v[0], v[1])).collect(),
            mu_a: self.mu_a,
            mu_b: self.mu_b,
            mu_f_lo: self.mu_f_lo,
            mu_f_hi: self.mu_f_hi,
            mu_lo: self.mu_lo,
            mu_hi: self.mu_hi,
        }
    }

    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    /// `(key, value)` for every editable coefficient, keyed exactly
    /// as `jtg_d60::Params::provenance` (0.20a census / marking).
    pub fn coefficient_values(&self) -> Vec<(&'static str, f64)> {
        let mut v = vec![
            ("qk", self.qk),
            ("pk_lo", self.pk_lo),
            ("pk_hi", self.pk_hi),
            ("pk_span_lo", self.pk_span_lo),
            ("pk_span_hi", self.pk_span_hi),
            ("class_ii_ratio", self.class_ii_ratio),
            ("pk_shear_factor", self.pk_shear_factor),
            ("mu_a", self.mu_a),
            ("mu_b", self.mu_b),
            ("mu_f_lo", self.mu_f_lo),
            ("mu_f_hi", self.mu_f_hi),
            ("mu_lo", self.mu_lo),
            ("mu_hi", self.mu_hi),
        ];
        const LANE_KEYS: [&str; 8] = [
            "lane_factor_1",
            "lane_factor_2",
            "lane_factor_3",
            "lane_factor_4",
            "lane_factor_5",
            "lane_factor_6",
            "lane_factor_7",
            "lane_factor_8",
        ];
        for (k, f) in LANE_KEYS.iter().zip(self.lane_factors) {
            v.push((k, f));
        }
        const LONG_KEYS: [&str; 5] = [
            "longitudinal_150",
            "longitudinal_400",
            "longitudinal_600",
            "longitudinal_800",
            "longitudinal_1000",
        ];
        for (k, pair) in LONG_KEYS.iter().zip(self.longitudinal.iter()) {
            v.push((k, pair[1]));
        }
        v
    }

    /// Validation messages (empty = OK).
    pub fn validate(&self) -> Vec<String> {
        self.to_params().validate()
    }

    /// Verification status and source of each editable group (key, label,
    /// status, source).
    pub const STATUS: [(&'static str, &'static str, CodeStatus, &'static str); 9] = [
        (
            "qk",
            "Lane load qk",
            CodeStatus::VerifiedSecondary,
            "JTG D60-2015 §4.3.1-4 (quoted)",
        ),
        (
            "pk",
            "Pk breakpoints 270 / 2(L0+130) / 360, 5 / 50 m",
            CodeStatus::VerifiedSecondary,
            "JTG D60-2015 §4.3.1-4 (quoted)",
        ),
        (
            "ii",
            "Class II ratio 0.75",
            CodeStatus::VerifiedSecondary,
            "JTG B01-2014; CJJ 11-2011 §10.0.2",
        ),
        (
            "shear",
            "Pk shear factor 1.2 (also reactions)",
            CodeStatus::VerifiedSecondary,
            "JTG D60 §4.3.1; CJJ 11-2011 §10.0.2",
        ),
        (
            "place",
            "Placement: qk on same-sign IL, Pk at one peak",
            CodeStatus::VerifiedSecondary,
            "JTG B01-2014; CJJ 11-2011 §10.0.2",
        ),
        (
            "l0",
            "Auto L0 = longest span on the lanes",
            CodeStatus::VerifiedSecondary,
            "JTG B01-2014 §7.0.7",
        ),
        (
            "lanes",
            "Multi-lane factors (ξ1 = 1.20 partial; ξ2..8 secondary)",
            CodeStatus::Partial,
            "蒙江鹏 2020 表5 / Zhou 2018",
        ),
        (
            "long",
            "Longitudinal reduction table",
            CodeStatus::Partial,
            "pre-2015 sources only",
        ),
        (
            "mu",
            "Impact factor μ (§4.3.2)",
            CodeStatus::VerifiedSecondary,
            "JTG D60-2015 §4.3.2 (quoted)",
        ),
    ];
}

/// All moving-load input of a model (persisted in `LoadsData::moving`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MovingLoadData {
    #[serde(default)]
    pub code: MovingCode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<TrafficLane>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vehicles: Vec<Vehicle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<MovingLoadCase>,
    #[serde(default)]
    pub control: MovingControl,
    /// User-edited code values (default = JTG D60-2015).
    #[serde(default, skip_serializing_if = "JtgD60Settings::is_default")]
    pub settings: JtgD60Settings,
    /// X2: concurrent reaction / joint-force groups (recomputed
    /// critical arrangement; partial, not carried by MGT export).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub concurrent_groups: Vec<crate::x2cheap::ConcurrentGroup>,
    /// MVa traffic surface lanes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_lanes: Vec<SurfaceLane>,
    /// MVa selected influence-surface response channels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_channels: Vec<SurfaceChannel>,
    /// MVb vehicle classes (partial).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vehicle_classes: Vec<VehicleClass>,
    /// MVb lane supports (partial coefficients, GUI-editable).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lane_supports: Vec<LaneSupport>,
    /// MVb reaction-by-position definitions (partial).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reaction_positions: Vec<ReactionPosition>,
}

impl MovingLoadData {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn lane(&self, id: u32) -> Option<&TrafficLane> {
        self.lanes.iter().find(|l| l.id == id)
    }
    pub fn vehicle(&self, id: u32) -> Option<&Vehicle> {
        self.vehicles.iter().find(|v| v.id == id)
    }
    pub fn case(&self, id: u32) -> Option<&MovingLoadCase> {
        self.cases.iter().find(|c| c.id == id)
    }
    pub fn surface_lane(&self, id: u32) -> Option<&SurfaceLane> {
        self.surface_lanes.iter().find(|l| l.id == id)
    }
    pub fn vehicle_class(&self, id: u32) -> Option<&VehicleClass> {
        self.vehicle_classes.iter().find(|c| c.id == id)
    }

    /// Next free id of a list.
    pub fn next_id(ids: impl Iterator<Item = u32>) -> u32 {
        ids.max().map_or(1, |m| m + 1)
    }

    /// Drop deleted elements from lane chains (empty lanes are removed,
    /// and with them their references in moving cases).
    pub fn remove_member(&mut self, m: u32) {
        for l in &mut self.lanes {
            l.members.retain(|x| *x != m);
        }
        let gone: Vec<u32> = self
            .lanes
            .iter()
            .filter(|l| l.members.is_empty())
            .map(|l| l.id)
            .collect();
        self.lanes.retain(|l| !l.members.is_empty());
        for c in &mut self.cases {
            c.lanes.retain(|l| !gone.contains(l));
        }
        // MVa: member-force channels of the deleted member drop.
        self.surface_channels
            .retain(|c| !(c.kind == ChannelKind::MemberForce && c.id == m));
        // MVb: lane supports / reaction positions on a lane that
        // died with the member drop with it.
        self.lane_supports.retain(|x| !gone.contains(&x.lane));
        self.reaction_positions.retain(|x| !gone.contains(&x.lane));
    }

    /// Drop channels referencing deleted node `n` (MVa).
    pub fn remove_node(&mut self, n: u32) {
        self.surface_channels.retain(|c| {
            !(matches!(c.kind, ChannelKind::Displacement | ChannelKind::Reaction) && c.id == n)
        });
        // MVb: lane supports / reaction positions at the deleted
        // node drop.
        self.lane_supports.retain(|x| x.node != n);
        self.reaction_positions.retain(|x| x.node != n);
    }

    /// Drop deleted plates from surface lanes (empty lanes are
    /// removed, and with them their case references) and plate
    /// channels of deleted plates (MVa).
    pub fn remove_plates(&mut self, gone: &[u32]) {
        if gone.is_empty() {
            return;
        }
        for l in &mut self.surface_lanes {
            l.plates.retain(|x| !gone.contains(x));
        }
        let dead: Vec<u32> = self
            .surface_lanes
            .iter()
            .filter(|l| l.plates.is_empty())
            .map(|l| l.id)
            .collect();
        self.surface_lanes.retain(|l| !l.plates.is_empty());
        for c in &mut self.cases {
            c.surface_lanes.retain(|l| !dead.contains(l));
        }
        self.surface_channels
            .retain(|c| !(c.kind == ChannelKind::PlateCentroid && gone.contains(&c.id)));
    }

    /// Validate values and references.
    pub fn validate(&self, members: &[u32], nodes: &[u32], plates: &[u32]) -> Result<(), String> {
        let mut ids = std::collections::HashSet::new();
        for l in &self.lanes {
            if !ids.insert(l.id) {
                return Err(trf!("duplicate lane id {}", "车道编号 {} 重复", l.id));
            }
            if l.members.is_empty() {
                return Err(trf!(
                    "lane '{}' has no elements",
                    "车道“{}”没有单元",
                    l.name
                ));
            }
            for m in &l.members {
                if !members.contains(m) {
                    return Err(trf!(
                        "lane '{}': element {m} does not exist",
                        "车道“{}”：单元 {m} 不存在",
                        l.name
                    ));
                }
            }
            if !l.eccentricity.is_finite() || !(l.width.is_finite() && l.width > 0.0) {
                return Err(trf!(
                    "lane '{}': eccentricity / width must be finite, width > 0",
                    "车道“{}”：偏心距 / 宽度必须为有限值，宽度 > 0",
                    l.name
                ));
            }
            if !(1..=50).contains(&l.subdivisions) {
                return Err(trf!(
                    "lane '{}': 1–50 stations per element",
                    "车道“{}”：每个单元 1–50 个计算点",
                    l.name
                ));
            }
        }
        let mut ids = std::collections::HashSet::new();
        for v in &self.vehicles {
            if !ids.insert(v.id) {
                return Err(trf!("duplicate vehicle id {}", "车辆编号 {} 重复", v.id));
            }
            match &v.kind {
                VehicleKind::UserLane { q, p, p_shear } => {
                    if ![*q, *p, *p_shear]
                        .iter()
                        .all(|x| x.is_finite() && *x >= 0.0)
                    {
                        return Err(trf!(
                            "vehicle '{}': loads must be finite and ≥ 0",
                            "车辆“{}”：荷载必须为有限值且 ≥ 0",
                            v.name
                        ));
                    }
                }
                VehicleKind::UserTruck { axles } => {
                    if axles.is_empty() {
                        return Err(trf!(
                            "vehicle '{}' has no axles",
                            "车辆“{}”没有车轴",
                            v.name
                        ));
                    }
                    if axles.iter().flatten().any(|x| !x.is_finite() || *x < 0.0) {
                        return Err(trf!(
                            "vehicle '{}': spacings / loads must be finite and ≥ 0",
                            "车辆“{}”：轴距 / 荷载必须为有限值且 ≥ 0",
                            v.name
                        ));
                    }
                }
                VehicleKind::UserSurface { q, p } => {
                    if ![*q, *p].iter().all(|x| x.is_finite() && *x >= 0.0) {
                        return Err(trf!(
                            "vehicle '{}': surface loads must be finite and ≥ 0",
                            "车辆“{}”：面荷载必须为有限值且 ≥ 0",
                            v.name
                        ));
                    }
                }
                _ => {}
            }
            if !(v.wheel_track.is_finite() && v.wheel_track >= 0.0) {
                return Err(trf!(
                    "vehicle '{}': wheel track must be finite and ≥ 0",
                    "车辆“{}”：轮距必须为有限值且 ≥ 0",
                    v.name
                ));
            }
        }
        // MVa surface lanes and selected channels.
        let mut ids = std::collections::HashSet::new();
        for l in &self.surface_lanes {
            if !ids.insert(l.id) {
                return Err(trf!(
                    "duplicate surface lane id {}",
                    "面车道编号 {} 重复",
                    l.id
                ));
            }
            if l.plates.is_empty() {
                return Err(trf!(
                    "surface lane '{}' has no plates",
                    "面车道“{}”没有板单元",
                    l.name
                ));
            }
            for pl in &l.plates {
                if !plates.contains(pl) {
                    return Err(trf!(
                        "surface lane '{}': plate {pl} does not exist",
                        "面车道“{}”：板单元 {pl} 不存在",
                        l.name
                    ));
                }
            }
            if !l.heading_deg.is_finite()
                || !l.offset.is_finite()
                || !(l.width.is_finite() && l.width > 0.0)
                || !(l.distribution_width.is_finite() && l.distribution_width >= 0.0)
            {
                return Err(trf!(
                    "surface lane '{}': heading / offset finite, width > 0, distribution width ≥ 0",
                    "面车道“{}”：走向 / 横向偏移须有限，宽度 > 0，分布宽度 ≥ 0",
                    l.name
                ));
            }
        }
        let mut seen = std::collections::HashSet::new();
        for ch in &self.surface_channels {
            if !seen.insert(*ch) {
                return Err(trf!(
                    "duplicate influence-surface channel {}",
                    "影响面通道 {} 重复",
                    ch.label()
                ));
            }
            let (exists, max_comp) = match ch.kind {
                ChannelKind::Displacement | ChannelKind::Reaction => (nodes.contains(&ch.id), 6),
                ChannelKind::MemberForce => (members.contains(&ch.id), 12),
                ChannelKind::PlateCentroid => (plates.contains(&ch.id), 8),
            };
            if !exists || ch.component as usize >= max_comp {
                return Err(trf!(
                    "influence-surface channel {} does not exist",
                    "影响面通道 {} 不存在",
                    ch.label()
                ));
            }
        }
        // MVb vehicle classes / lane supports / reaction positions.
        let mut ids = std::collections::HashSet::new();
        for c in &self.vehicle_classes {
            if !ids.insert(c.id) {
                return Err(trf!(
                    "duplicate vehicle class id {}",
                    "车辆类编号 {} 重复",
                    c.id
                ));
            }
            if c.entries.is_empty() {
                return Err(trf!(
                    "vehicle class '{}' has no vehicles",
                    "车辆类“{}”没有车辆",
                    c.name
                ));
            }
            for e in &c.entries {
                if self.vehicle(e.vehicle).is_none() {
                    return Err(trf!(
                        "vehicle class '{}': vehicle #{} does not exist",
                        "车辆类“{}”：车辆 #{} 不存在",
                        c.name,
                        e.vehicle
                    ));
                }
                if !(e.factor.is_finite() && e.factor >= 0.0) {
                    return Err(trf!(
                        "vehicle class '{}': entry factors must be finite and \u{2265} 0",
                        "车辆类“{}”：条目系数必须为有限值且 \u{2265} 0",
                        c.name
                    ));
                }
            }
        }
        let mut ids = std::collections::HashSet::new();
        for x in &self.lane_supports {
            if !ids.insert(x.id) {
                return Err(trf!(
                    "duplicate lane support id {}",
                    "车道支承编号 {} 重复",
                    x.id
                ));
            }
            if self.lane(x.lane).is_none() {
                return Err(trf!(
                    "lane support '{}': lane #{} does not exist",
                    "车道支承“{}”：车道 #{} 不存在",
                    x.name,
                    x.lane
                ));
            }
            if !nodes.is_empty() && !nodes.contains(&x.node) {
                return Err(trf!(
                    "lane support '{}': node {} does not exist",
                    "车道支承“{}”：节点 {} 不存在",
                    x.name,
                    x.node
                ));
            }
            if !(x.width.is_finite() && x.width >= 0.0)
                || !(x.span_ref.is_finite() && x.span_ref >= 0.0)
                || !x.coefficient.is_finite()
                || !(x.min_factor.is_finite() && (0.0..=1.0).contains(&x.min_factor))
            {
                return Err(trf!(
                    "lane support '{}': width / span \u{2265} 0, coefficient finite, min factor in [0, 1] (partial coefficients)",
                    "车道支承“{}”：宽度 / 跨径 \u{2265} 0，系数有限，最小系数 \u{2208} [0, 1]（partial 系数）",
                    x.name
                ));
            }
        }
        let mut ids = std::collections::HashSet::new();
        for x in &self.reaction_positions {
            if !ids.insert(x.id) {
                return Err(trf!(
                    "duplicate reaction-by-position id {}",
                    "按位置反力编号 {} 重复",
                    x.id
                ));
            }
            if self.lane(x.lane).is_none() {
                return Err(trf!(
                    "reaction by position '{}': lane #{} does not exist",
                    "按位置反力“{}”：车道 #{} 不存在",
                    x.name,
                    x.lane
                ));
            }
            if !nodes.is_empty() && !nodes.contains(&x.node) {
                return Err(trf!(
                    "reaction by position '{}': node {} does not exist",
                    "按位置反力“{}”：节点 {} 不存在",
                    x.name,
                    x.node
                ));
            }
            if !x.angle_deg.is_finite() {
                return Err(trf!(
                    "reaction by position '{}': local angle must be finite",
                    "按位置反力“{}”：局部角度必须为有限值",
                    x.name
                ));
            }
        }
        let mut ids = std::collections::HashSet::new();
        for c in &self.cases {
            if !ids.insert(c.id) {
                return Err(trf!(
                    "duplicate moving load case id {}",
                    "移动荷载工况编号 {} 重复",
                    c.id
                ));
            }
            if self.vehicle(c.vehicle).is_none() {
                return Err(trf!(
                    "moving load case '{}': vehicle #{} does not exist",
                    "移动荷载工况“{}”：车辆 #{} 不存在",
                    c.name,
                    c.vehicle
                ));
            }
            if !c.lanes.is_empty() && !c.surface_lanes.is_empty() {
                return Err(trf!(
                    "moving load case '{}': line lanes and surface lanes must not be mixed in one case",
                    "移动荷载工况“{}”：线车道与面车道不得在同一工况混布",
                    c.name
                ));
            }
            if c.lanes.is_empty() && c.surface_lanes.is_empty() {
                return Err(trf!(
                    "moving load case '{}' has no lanes",
                    "移动荷载工况“{}”没有车道",
                    c.name
                ));
            }
            for l in &c.lanes {
                if self.lane(*l).is_none() {
                    return Err(trf!(
                        "moving load case '{}': lane #{l} does not exist",
                        "移动荷载工况“{}”：车道 #{l} 不存在",
                        c.name
                    ));
                }
            }
            for l in &c.surface_lanes {
                if self.surface_lane(*l).is_none() {
                    return Err(trf!(
                        "moving load case '{}': surface lane #{l} does not exist",
                        "移动荷载工况“{}”：面车道 #{l} 不存在",
                        c.name
                    ));
                }
            }
            if let Some(cid) = c.vehicle_class
                && self.vehicle_class(cid).is_none()
            {
                return Err(trf!(
                    "moving load case '{}': vehicle class #{} does not exist",
                    "移动荷载工况“{}”：车辆类 #{} 不存在",
                    c.name,
                    cid
                ));
            }
            // Surface lanes carry user surface loads and vehicles
            // only; JTG / user line loads stay on line lanes (no
            // width conversion).  A user surface load on line lanes
            // is likewise rejected.  MVb: every vehicle of a class
            // must satisfy the same rule.
            let kinds: Vec<&VehicleKind> =
                match c.vehicle_class.and_then(|id| self.vehicle_class(id)) {
                    Some(class) => class
                        .entries
                        .iter()
                        .filter_map(|e| self.vehicle(e.vehicle))
                        .map(|v| &v.kind)
                        .collect(),
                    None => vec![&self.vehicle(c.vehicle).unwrap().kind],
                };
            for vk in kinds {
                if !c.surface_lanes.is_empty()
                    && matches!(
                        vk,
                        VehicleKind::JtgLane { .. } | VehicleKind::UserLane { .. }
                    )
                {
                    return Err(trf!(
                        "moving load case '{}': surface lanes support user surface loads and vehicles only (JTG lane load stays on line lanes)",
                        "移动荷载工况“{}”：面车道仅支持用户面荷载与车辆（JTG 车道荷载仍走线车道）",
                        c.name
                    ));
                }
                if c.surface_lanes.is_empty() && matches!(vk, VehicleKind::UserSurface { .. }) {
                    return Err(trf!(
                        "moving load case '{}': a user surface load needs surface lanes",
                        "移动荷载工况“{}”：用户面荷载须使用面车道",
                        c.name
                    ));
                }
            }
            if c.min_lanes < 1 || c.max_lanes < c.min_lanes {
                return Err(trf!(
                    "moving load case '{}': need 1 ≤ min ≤ max loaded lanes",
                    "移动荷载工况“{}”：需满足 1 ≤ 最少 ≤ 最多加载车道数",
                    c.name
                ));
            }
            if !c.scale.is_finite() || c.scale < 0.0 {
                // X4b: a negative scale would swap the max/min
                // envelopes; reject it by name instead of silently
                // reporting swapped extremes.
                return Err(trf!(
                    "moving load case #{} '{}': scale {} must be \u{2265} 0 (negative scale rejected; use a positive scale and take the sign in the load combination)",
                    "移动荷载工况 #{}“{}”：比例系数 {} 必须 \u{2265} 0（负比例系数已拒绝；请用正比例系数，符号放到荷载组合中）",
                    c.id,
                    c.name,
                    c.scale
                ));
            }
            if !c.span.is_finite() || c.span < 0.0 {
                return Err(trf!(
                    "moving load case '{}': span must be finite and \u{2265} 0",
                    "移动荷载工况“{}”：跨径必须为有限值且 \u{2265} 0",
                    c.name
                ));
            }
        }
        if self.control.max_channels == 0
            || !(self.control.line_table_warn_mib.is_finite()
                && self.control.line_table_warn_mib > 0.0)
            || !(self.control.surface_spacing_warn.is_finite()
                && self.control.surface_spacing_warn > 0.0)
        {
            return Err(trf!(
                "moving load control: channel cap ≥ 1 and warning thresholds > 0",
                "移动荷载控制：通道上限 ≥ 1，警告阈值 > 0"
            ));
        }
        match self.control.impact {
            ImpactMode::JtgFrequency { f } if !(f.is_finite() && f > 0.0) => {
                return Err("impact factor: frequency must be > 0".into());
            }
            ImpactMode::Fixed { mu } if !(mu.is_finite() && mu >= 0.0) => {
                return Err("impact factor: μ must be ≥ 0".into());
            }
            _ => {}
        }
        Ok(())
    }
}

// ── Dynamic combination terms (RS / moving) ────────────────────────────

/// Source of a combination term that is an interval rather than a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DynSource {
    /// Response-spectrum case (±|R|).
    Rs,
    /// Moving-load case ([min, max]).
    Moving,
    /// Construction-stage final-stage case (P8; id = index into
    /// [`crate::stage::CS_CASES`]).
    Cs,
}

impl DynSource {
    pub const fn label(self) -> &'static str {
        match self {
            DynSource::Rs => "RS",
            DynSource::Moving => "MV",
            DynSource::Cs => "CS",
        }
    }
}

/// A combination term referencing an RS or moving-load case.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DynTerm {
    pub source: DynSource,
    pub id: u32,
    pub factor: f64,
}

/// Which components of an envelope result are actually computed
/// (MVa).  A surface-lane envelope covers only the selected
/// channels; every other component is *unavailable* — the stored
/// number is a placeholder that must never be read as a true zero
/// by combinations, tables, CSV or AI summaries.  `None` on a
/// result / interval means every displacement / reaction / member
/// component is available (line lanes, plain cases).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Availability {
    pub displacements: Vec<bool>,
    pub reactions: Vec<bool>,
    pub member_forces: Vec<[bool; 12]>,
    /// Plate centroid resultants (8 per plate, channel order).
    pub plate_centroid: Vec<[bool; 8]>,
}

impl Availability {
    /// Nothing available (surface envelope before channels fill in).
    pub fn none(n_nodes: usize, n_members: usize, n_plates: usize) -> Self {
        Self {
            displacements: vec![false; 6 * n_nodes],
            reactions: vec![false; 6 * n_nodes],
            member_forces: vec![[false; 12]; n_members],
            plate_centroid: vec![[false; 8]; n_plates],
        }
    }
    /// Component-wise AND (combination of two masked results).
    pub fn and(&self, other: &Availability) -> Availability {
        let zip = |a: &[bool], b: &[bool]| -> Vec<bool> {
            a.iter()
                .zip(b.iter().chain(std::iter::repeat(&false)))
                .map(|(x, y)| *x && *y)
                .collect()
        };
        Availability {
            displacements: zip(&self.displacements, &other.displacements),
            reactions: zip(&self.reactions, &other.reactions),
            member_forces: self
                .member_forces
                .iter()
                .zip(
                    other
                        .member_forces
                        .iter()
                        .chain(std::iter::repeat(&[false; 12])),
                )
                .map(|(a, b)| std::array::from_fn(|k| a[k] && b[k]))
                .collect(),
            plate_centroid: self
                .plate_centroid
                .iter()
                .zip(
                    other
                        .plate_centroid
                        .iter()
                        .chain(std::iter::repeat(&[false; 8])),
                )
                .map(|(a, b)| std::array::from_fn(|k| a[k] && b[k]))
                .collect(),
        }
    }
    /// Available count over all four classes.
    pub fn available_count(&self) -> usize {
        self.displacements.iter().filter(|b| **b).count()
            + self.reactions.iter().filter(|b| **b).count()
            + self
                .member_forces
                .iter()
                .flat_map(|r| r.iter())
                .filter(|b| **b)
                .count()
            + self
                .plate_centroid
                .iter()
                .flat_map(|r| r.iter())
                .filter(|b| **b)
                .count()
    }
    pub fn displacement_available(&self, node: usize, dof: usize) -> bool {
        self.displacements
            .get(6 * node + dof)
            .copied()
            .unwrap_or(false)
    }
    pub fn reaction_available(&self, node: usize, dof: usize) -> bool {
        self.reactions.get(6 * node + dof).copied().unwrap_or(false)
    }
    pub fn member_available(&self, member: usize, index: usize) -> bool {
        self.member_forces
            .get(member)
            .and_then(|r| r.get(index))
            .copied()
            .unwrap_or(false)
    }
    pub fn plate_available(&self, plate: usize, component: usize) -> bool {
        self.plate_centroid
            .get(plate)
            .and_then(|r| r.get(component))
            .copied()
            .unwrap_or(false)
    }
    /// Total component count over all four classes.
    pub fn total_count(&self) -> usize {
        self.displacements.len()
            + self.reactions.len()
            + 12 * self.member_forces.len()
            + 8 * self.plate_centroid.len()
    }
}

/// `[lo, hi]` of every result component.
#[derive(Debug, Clone)]
pub struct Interval {
    pub lo: FrameAnalysisResult3D,
    pub hi: FrameAnalysisResult3D,
    /// MVa availability mask (`None` = all available).
    pub availability: Option<Availability>,
}

fn zip_map(
    a: &FrameAnalysisResult3D,
    b: &FrameAnalysisResult3D,
    f: impl Fn(f64, f64) -> f64,
) -> FrameAnalysisResult3D {
    let mut o = a.clone();
    for (x, y) in o.displacements.iter_mut().zip(&b.displacements) {
        *x = f(*x, *y);
    }
    for (x, y) in o.reactions.iter_mut().zip(&b.reactions) {
        *x = f(*x, *y);
    }
    for (x, y) in o.member_end_forces.iter_mut().zip(&b.member_end_forces) {
        for (p, q) in x.iter_mut().zip(y) {
            *p = f(*p, *q);
        }
    }
    // Component-wise fold: no equilibrium meaning unless the caller
    // restores a resultant (plain scaling / Add sum below).
    o.applied_resultant = None;
    o
}

fn map1(a: &FrameAnalysisResult3D, f: impl Fn(f64) -> f64) -> FrameAnalysisResult3D {
    zip_map(a, a, |x, _| f(x))
}

impl Interval {
    /// A plain value `f·r`.
    pub fn value(r: &FrameAnalysisResult3D, f: f64) -> Self {
        let mut v = map1(r, |x| f * x);
        v.applied_resultant = r.applied_resultant.map(|a| a.map(|x| f * x));
        Self {
            lo: v.clone(),
            hi: v,
            availability: None,
        }
    }
    /// `±|f·r|` (RS results are absolute values).
    pub fn plus_minus(r: &FrameAnalysisResult3D, f: f64) -> Self {
        Self {
            lo: map1(r, |x| -(f * x).abs()),
            hi: map1(r, |x| (f * x).abs()),
            availability: None,
        }
    }
    /// `f·[min, max]` (swapped for negative factors).
    pub fn range(min: &FrameAnalysisResult3D, max: &FrameAnalysisResult3D, f: f64) -> Self {
        Self::range_avail(min, max, f, None)
    }

    /// [`range`](Self::range) with an MVa availability mask: masked
    /// components stay masked through the fold, never zero-filled.
    pub fn range_avail(
        min: &FrameAnalysisResult3D,
        max: &FrameAnalysisResult3D,
        f: f64,
        availability: Option<Availability>,
    ) -> Self {
        let a = map1(min, |x| f * x);
        let b = map1(max, |x| f * x);
        Self {
            lo: zip_map(&a, &b, f64::min),
            hi: zip_map(&a, &b, f64::max),
            availability,
        }
    }

    /// Fold intervals with a combination type.
    pub fn fold(items: &[Interval], kind: crate::loads::ComboKind) -> Option<Interval> {
        use crate::loads::ComboKind as K;
        let first = items.first()?;
        // MVa: the folded availability is the AND of the masked
        // terms (unmasked terms restrict nothing).
        let availability = items
            .iter()
            .filter_map(|i| i.availability.clone())
            .reduce(|a, b| a.and(&b));
        let mag = |i: &Interval| zip_map(&i.lo, &i.hi, |a, b| a.abs().max(b.abs()));
        Some(match kind {
            K::Add => {
                let mut acc = first.clone();
                // Add resultant per side: running sum, `None` as soon
                // as one term on that side has none (zip_map clears
                // it, so keep the running value outside).
                let mut lo_r = acc.lo.applied_resultant;
                let mut hi_r = acc.hi.applied_resultant;
                let sum = |x: Option<[f64; 6]>, y: Option<[f64; 6]>| match (x, y) {
                    (Some(a), Some(b)) => {
                        let mut o = [0.0; 6];
                        for k in 0..6 {
                            o[k] = a[k] + b[k];
                        }
                        Some(o)
                    }
                    _ => None,
                };
                for i in &items[1..] {
                    lo_r = sum(lo_r, i.lo.applied_resultant);
                    hi_r = sum(hi_r, i.hi.applied_resultant);
                    acc.lo = zip_map(&acc.lo, &i.lo, |a, b| a + b);
                    acc.hi = zip_map(&acc.hi, &i.hi, |a, b| a + b);
                }
                acc.lo.applied_resultant = lo_r;
                acc.hi.applied_resultant = hi_r;
                acc.availability = availability;
                acc
            }
            K::EnvelopeMax | K::EnvelopeMin => {
                let mut acc = first.clone();
                for i in &items[1..] {
                    acc.lo = zip_map(&acc.lo, &i.lo, f64::min);
                    acc.hi = zip_map(&acc.hi, &i.hi, f64::max);
                }
                acc.availability = availability;
                acc
            }
            K::EnvelopeAbsMax => {
                // Signed value of the largest magnitude over both bounds.
                let pick = |a: f64, b: f64| if a.abs() >= b.abs() { a } else { b };
                let mut acc = zip_map(&first.lo, &first.hi, pick);
                for i in &items[1..] {
                    let v = zip_map(&i.lo, &i.hi, pick);
                    acc = zip_map(&acc, &v, pick);
                }
                Interval {
                    lo: acc.clone(),
                    hi: acc,
                    availability,
                }
            }
            K::Abs => {
                let mut acc = mag(first);
                for i in &items[1..] {
                    acc = zip_map(&acc, &mag(i), |a, b| a + b);
                }
                Interval {
                    lo: acc.clone(),
                    hi: acc,
                    availability,
                }
            }
            K::Srss => {
                let mut acc = map1(&mag(first), |a| a * a);
                for i in &items[1..] {
                    acc = zip_map(&acc, &mag(i), |a, b| a + b * b);
                }
                let v = map1(&acc, f64::sqrt);
                Interval {
                    lo: v.clone(),
                    hi: v,
                    availability,
                }
            }
        })
    }
}

// ── Results ────────────────────────────────────────────────────────────

/// Influence table of one lane.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LaneInfluence {
    pub id: u32,
    pub name: String,
    pub table: InfluenceTable,
    pub eccentricity: f64,
    pub width: f64,
    /// X4c: this lane's own travel direction (previously only the
    /// first lane's direction reached the solver).  Default `Both`
    /// for results stored before X4c.
    #[serde(default)]
    pub direction: LaneDirection,
}

/// One load point of a surface lane (a plate node inside the lane
/// strip; ordinates are also computed at the remaining plate nodes
/// so wheel shape-function distribution can land there).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SurfaceLoadPoint {
    pub node_id: u32,
    /// Solver node index.
    pub node: usize,
    pub point: [f64; 3],
    /// Longitudinal coordinate along the heading from the plate-set
    /// centroid (m).
    pub s: f64,
    /// Transverse coordinate from the centroid line (m, left +).
    pub t: f64,
    /// Tributary area from the lane plates (m²).
    pub trib_area: f64,
    /// Inside the lane strip (a placement load point).
    pub in_strip: bool,
}

/// Influence surface of one surface lane (MVa).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SurfaceLaneResult {
    pub id: u32,
    pub name: String,
    pub plates: Vec<u32>,
    pub heading_deg: f64,
    pub offset: f64,
    pub width: f64,
    pub distribution_width: f64,
    /// All plate nodes of the lane (placement points flagged).
    pub points: Vec<SurfaceLoadPoint>,
    /// Selected channels (same order for every surface lane).
    pub channels: Vec<SurfaceChannel>,
    /// `ordinates[c][p]`: channel `c` per unit downward load at
    /// `points[p]`.
    pub ordinates: Vec<Vec<f64>>,
    /// Largest nearest-neighbour load-point spacing in the strip (m).
    pub spacing_max: f64,
    pub direction: LaneDirection,
    /// Plate-set node centroid and plan heading / transverse unit
    /// vectors (wheel placement frame).
    pub centroid: [f64; 3],
    pub heading: [f64; 2],
    pub transverse: [f64; 2],
    /// Global strip intervals (overlap check): transverse / longitudinal.
    pub strip_t: [f64; 2],
    pub strip_s: [f64; 2],
    /// Plate polygons `(solver node, point)` for wheel distribution.
    pub plate_polys: Vec<Vec<(usize, [f64; 3])>>,
    /// Definition fingerprint (lane + plate geometry + channels);
    /// results also die with the global revision invalidation.
    pub fingerprint: u64,
    /// Counted warnings (spacing, flipped plates, …).
    pub warnings: Vec<String>,
}

impl SurfaceLaneResult {
    /// Ordinate of channel `c` at solver node `node`, if computed.
    pub fn ordinate_at_node(&self, c: usize, node: usize) -> Option<f64> {
        let p = self.points.iter().position(|x| x.node == node)?;
        self.ordinates.get(c)?.get(p).copied()
    }
}

/// Envelope of one selected channel in a surface case.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct ChannelEnvelope {
    pub channel: SurfaceChannel,
    pub min: f64,
    pub max: f64,
}

/// Critical surface placement: nodal loads (solver node, downward
/// load N, factors included) per surface lane.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SurfaceArrangement {
    /// `(surface lane index, [(solver node, load N)])`.
    pub lanes: Vec<(usize, Vec<(usize, f64)>)>,
    pub lane_factor: f64,
    pub value: f64,
    pub description: String,
}

/// One solved moving load case.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MovingCaseResult {
    pub id: u32,
    pub name: String,
    pub max: FrameAnalysisResult3D,
    pub min: FrameAnalysisResult3D,
    /// Impact factor μ used, and the frequency it came from.
    pub mu: f64,
    pub frequency: Option<f64>,
    /// Span L0 used (m).
    pub l0: f64,
    /// Lane load (q N/m, P N) for lane-load vehicles.
    pub lane_load: Option<(f64, f64)>,
    /// Longitudinal reduction factor used.
    pub longitudinal: f64,
    /// Indices into [`MovingResults::lanes`].
    pub lane_idx: Vec<usize>,
    pub model: MovingLoadModel,
    pub min_lanes: usize,
    pub max_lanes: usize,
    pub factors: Vec<f64>,
    pub multiplier: f64,
    /// MVa: surface-lane case (envelope covers selected channels
    /// only; see `availability`).
    pub surface: bool,
    /// Indices into [`MovingResults::surface_lanes`].
    pub surface_lane_idx: Vec<usize>,
    /// Selected-channel envelopes (surface cases).
    pub channels: Vec<ChannelEnvelope>,
    /// Availability mask of `max` / `min` (`None` = all available).
    pub availability: Option<Availability>,
    /// Counted warnings of this case.
    pub warnings: Vec<String>,
    /// Surface load model (surface cases).
    pub surface_load: Option<SurfaceLoadModel>,
    /// Solver components of `channels` (same order).
    pub channel_components: Vec<SurfaceComponent>,
    /// MVb vehicle-class name when the case loads a class.
    pub class_name: Option<String>,
    /// MVb governing vehicle summary (envelope classes; per
    /// channel for surface cases, overall extremum for line).
    pub governing_vehicle: Option<String>,
    /// MVb per-vehicle variant results of a class case (tracer /
    /// optimization re-trace the governing variant; concurrent
    /// results are never spliced from the class envelope).
    pub class_variants: Vec<MovingCaseResult>,
    /// MVb class combination mode (when `class_name` is set).
    pub class_mode: Option<VehicleClassMode>,
    /// X4b: 1.2·Pk applied to support reactions in this case
    /// (member shear always).  Stored so envelope, tracer and
    /// optimization share one caliber.  Default `true` (the
    /// control default) for results stored before X4b.
    #[serde(default = "yes")]
    pub pk_shear_reactions: bool,
}

/// Load model of a surface-lane case (MVa).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SurfaceLoadModel {
    /// User surface load: `q` N/m² adverse region + `p` N at peak.
    Area { q: f64, p: f64 },
    /// Vehicle: axle train + wheel track (two wheels per axle).
    Vehicle { train: AxleTrain, wheel_track: f64 },
}

/// Moving tracer output.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TracerResult {
    pub case: u32,
    pub component: ResponseComponent,
    pub maximize: bool,
    pub value: f64,
    pub arrangement: CriticalArrangement,
    /// Concurrent result of the critical arrangement.
    pub result: FrameAnalysisResult3D,
    /// Drawn loads: `(lane index, loads)`.
    pub loads: Vec<(usize, Vec<TracerLoad>)>,
    /// MVa surface critical placement (concurrent result is a true
    /// re-solve under these nodal loads).
    pub surface_arrangement: Option<SurfaceArrangement>,
    /// Drawn surface nodal loads: `(surface lane index, [(point, load N)])`.
    pub surface_loads: Vec<(usize, Vec<([f64; 3], f64)>)>,
}

/// A drawn tracer load.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TracerLoad {
    /// Concentrated load (N) at lane distance `s`.
    Point { s: f64, p: f64 },
    /// Uniform load (N/m) on `[a, b]`.
    Uniform { a: f64, b: f64, q: f64 },
}

/// All moving-load results.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct MovingResults {
    pub lanes: Vec<LaneInfluence>,
    pub cases: Vec<MovingCaseResult>,
    pub tracer: Option<TracerResult>,
    /// MVa influence surfaces per surface lane.
    pub surface_lanes: Vec<SurfaceLaneResult>,
    /// Counted run warnings (line-table memory, spacing, …).
    pub warnings: Vec<String>,
    /// Base solver model for surface critical-placement re-solves
    /// (present only when a surface case was solved).  EXT1: not
    /// stored in the `.aps` result file (solver-internal state, not
    /// a result); after loading results the surface concurrent
    /// re-solve reports its base missing explicitly until the
    /// analysis is re-run — recorded in the file's `not_stored`.
    #[serde(skip)]
    pub surface_base: Option<structural_analysis::FrameModel3D>,
    /// Solver selection of the run (for re-solves); likewise not
    /// stored in `.aps` (see `surface_base`).
    #[serde(skip)]
    pub surface_selection: Option<section_properties::SolverSelection>,
    /// MVb Reduction Moment rows (lane supports × cases).
    pub reduction_rows: Vec<ReductionMomentRow>,
    /// MVb reaction-by-position station rows (global + local).
    pub reaction_rows: Vec<ReactionPositionRow>,
}

impl MovingResults {
    pub fn case(&self, id: u32) -> Option<&MovingCaseResult> {
        self.cases.iter().find(|c| c.id == id)
    }

    fn solver_case<'a>(&'a self, c: &'a MovingCaseResult) -> SolverCase<'a> {
        SolverCase {
            lanes: c.lane_idx.iter().map(|&i| &self.lanes[i].table).collect(),
            model: c.model.clone(),
            min_lanes: c.min_lanes,
            max_lanes: c.max_lanes,
            lane_factors: c.factors.clone(),
            multiplier: c.multiplier,
            lane_dirs: c
                .lane_idx
                .iter()
                .map(|&i| self.lanes[i].direction.to_solver())
                .collect(),
            shear_reactions: c.pk_shear_reactions,
        }
    }

    /// Moving tracer: critical arrangement + concurrent result of
    /// `component` (max or min) of moving case `case`.
    pub fn trace(
        &self,
        case: u32,
        component: ResponseComponent,
        maximize: bool,
        template: &FrameAnalysisResult3D,
    ) -> Result<TracerResult, String> {
        let c = self.case(case).ok_or("moving load case not solved")?;
        if !c.class_variants.is_empty() {
            // MVb vehicle class: re-trace every variant; envelope
            // picks the governing one, weighted sum adds the
            // concurrent results (never an envelope splice).
            let mut traces = Vec::new();
            for v in &c.class_variants {
                traces.push(self.trace_case(v, component, maximize, template)?);
            }
            return Ok(combine_class_traces(c, traces, maximize));
        }
        self.trace_case(c, component, maximize, template)
    }

    fn trace_case(
        &self,
        c: &MovingCaseResult,
        component: ResponseComponent,
        maximize: bool,
        template: &FrameAnalysisResult3D,
    ) -> Result<TracerResult, String> {
        let case = c.id;
        if c.surface {
            // Only selected channels can be traced; anything else is
            // explicitly unavailable, never a zero envelope splice.
            let want = match component {
                ResponseComponent::Displacement { node, dof } => {
                    SurfaceComponent::Displacement { node, dof }
                }
                ResponseComponent::Reaction { node, dof } => {
                    SurfaceComponent::Reaction { node, dof }
                }
                ResponseComponent::MemberForce { member, index } => {
                    SurfaceComponent::MemberForce { member, index }
                }
            };
            let ci = c
                .channel_components
                .iter()
                .position(|x| *x == want)
                .ok_or_else(|| {
                    trf!(
                        "surface case '{}': component is not a selected channel — unavailable (select it in Traffic Surface Lanes → channels and re-run)",
                        "面车道工况“{}”：该分量不是选定通道——不可用（在面车道 → 通道中选定后重算）",
                        c.name
                    )
                })?;
            return self.trace_surface_case(c, ci, maximize);
        }
        let sc = self.solver_case(c);
        let nn = sc.lanes.first().map_or(0, |t| t.n_nodes);
        let ci = component.index(nn);
        if sc.lanes.first().is_none_or(|t| ci >= t.n_components()) {
            return Err("response component out of range".into());
        }
        let arr = sc.critical(ci, maximize);
        let conc = sc.concurrent(&arr);
        let result = sc.lanes[0].to_result(&conc, template);
        let mut loads = Vec::new();
        let f = arr.lane_factor * c.multiplier;
        for (li, a) in &arr.lanes {
            let lane = c.lane_idx[*li];
            let v = match a {
                LaneArrangement::Lane(p) => {
                    let mut v: Vec<TracerLoad> = p
                        .intervals
                        .iter()
                        .map(|&(a, b)| TracerLoad::Uniform { a, b, q: p.q * f })
                        .collect();
                    if let Some(s) = p.point {
                        v.push(TracerLoad::Point { s, p: p.p * f });
                    }
                    v
                }
                LaneArrangement::Vehicle(p) => match &c.model {
                    MovingLoadModel::Vehicle { train, .. } => {
                        let end = self.lanes[lane].table.stations.last().map_or(0.0, |s| s.s);
                        train
                            .positions(p.front, p.backward)
                            .into_iter()
                            .filter(|(s, _)| *s >= -1e-9 && *s <= end + 1e-9)
                            .map(|(s, p)| TracerLoad::Point { s, p: p * f })
                            .collect()
                    }
                    MovingLoadModel::Lane { .. } => Vec::new(),
                },
            };
            loads.push((lane, v));
        }
        Ok(TracerResult {
            case,
            component,
            maximize,
            value: arr.value,
            arrangement: arr,
            result,
            loads,
            surface_arrangement: None,
            surface_loads: Vec::new(),
        })
    }

    /// MVa surface tracer: critical placement of selected channel
    /// `ci` (max or min) and the concurrent **full** result from a
    /// true re-solve under the placement nodal loads (never
    /// envelope splicing).
    pub fn trace_surface(
        &self,
        case: u32,
        ci: usize,
        maximize: bool,
    ) -> Result<TracerResult, String> {
        let c = self.case(case).ok_or("moving load case not solved")?;
        if !c.class_variants.is_empty() {
            let mut traces = Vec::new();
            for v in &c.class_variants {
                traces.push(self.trace_surface_case(v, ci, maximize)?);
            }
            return Ok(combine_class_traces(c, traces, maximize));
        }
        self.trace_surface_case(c, ci, maximize)
    }

    fn trace_surface_case(
        &self,
        c: &MovingCaseResult,
        ci: usize,
        maximize: bool,
    ) -> Result<TracerResult, String> {
        let case = c.id;
        if !c.surface {
            return Err("not a surface-lane case".into());
        }
        let load = c
            .surface_load
            .as_ref()
            .ok_or("surface case has no load model")?;
        let comp = *c
            .channel_components
            .get(ci)
            .ok_or("channel index out of range")?;
        let per_lane: Vec<_> = c
            .surface_lane_idx
            .iter()
            .map(|&li| {
                let (value, loads, desc) = surf::lane_extreme(
                    &self.surface_lanes[li],
                    ci,
                    load,
                    maximize != (c.multiplier < 0.0),
                );
                (li, value, loads, desc)
            })
            .collect();
        let arr = surf::combine_extremes(
            per_lane,
            c.min_lanes,
            c.max_lanes,
            &c.factors,
            c.multiplier,
            maximize,
        );
        let base = self
            .surface_base
            .as_ref()
            .ok_or("surface re-solve base model missing")?;
        let mut solver = FrameSolver3D::from_model(base).map_err(|e| format!("{e}"))?;
        if let Some(sel) = &self.surface_selection {
            solver.set_solver(sel.clone());
        }
        let g = crate::edit_model::GRAVITY_DIR;
        let nodal: Vec<(usize, [f64; 6])> = arr
            .lanes
            .iter()
            .flat_map(|(_, loads)| loads.iter())
            .map(|(node, f)| (*node, [g[0] * f, g[1] * f, g[2] * f, 0.0, 0.0, 0.0]))
            .collect();
        let result = solver
            .solve_nodal_loads(&nodal)
            .map_err(|e| format!("{e}"))?;
        let surface_loads: Vec<(usize, Vec<([f64; 3], f64)>)> = arr
            .lanes
            .iter()
            .map(|(li, loads)| {
                let lane = &self.surface_lanes[*li];
                (
                    *li,
                    loads
                        .iter()
                        .filter_map(|(node, f)| {
                            lane.points
                                .iter()
                                .find(|p| p.node == *node)
                                .map(|p| (p.point, *f))
                        })
                        .collect(),
                )
            })
            .collect();
        let component = match comp {
            SurfaceComponent::Displacement { node, dof } => {
                ResponseComponent::Displacement { node, dof }
            }
            SurfaceComponent::Reaction { node, dof } => ResponseComponent::Reaction { node, dof },
            SurfaceComponent::MemberForce { member, index } => {
                ResponseComponent::MemberForce { member, index }
            }
            // Plate channels have no line ResponseComponent; the
            // channel identity rides in `surface_arrangement` and
            // the value, component is a placeholder displacement.
            SurfaceComponent::PlateCentroid { .. } => {
                ResponseComponent::Displacement { node: 0, dof: 2 }
            }
        };
        Ok(TracerResult {
            case,
            component,
            maximize,
            value: arr.value,
            arrangement: CriticalArrangement {
                lanes: Vec::new(),
                lane_factor: arr.lane_factor,
                value: arr.value,
            },
            result,
            loads: Vec::new(),
            surface_arrangement: Some(arr),
            surface_loads,
        })
    }

    /// MVb entry-level Moving Load Optimization scan (partial):
    /// critical-placement value of one component for every loaded
    /// lane count in the case's min..=max range.  Line cases take
    /// `component`; surface cases take the selected channel index
    /// `channel` (unselected components are unavailable, never
    /// zero).  Vehicle-class cases scan every variant and combine
    /// per lane count.  This is an entry surface over the existing
    /// critical-arrangement search — Civil NX native optimization
    /// semantics are unverified and no new algorithm is invented.
    pub fn optimization_scan(
        &self,
        case: u32,
        component: Option<ResponseComponent>,
        channel: Option<usize>,
        component_label: &str,
        maximize: bool,
    ) -> Result<Vec<OptimizationRow>, String> {
        let c = self.case(case).ok_or("moving load case not solved")?;
        if !c.class_variants.is_empty() {
            let mut per_variant = Vec::new();
            for v in &c.class_variants {
                per_variant.push(self.optimization_scan_case(
                    v,
                    component,
                    channel,
                    component_label,
                    maximize,
                )?);
            }
            let mut rows = Vec::new();
            for (i, row0) in per_variant[0].iter().enumerate() {
                let mut row = row0.clone();
                match c.class_mode {
                    Some(VehicleClassMode::WeightedSum) => {
                        row.value = per_variant.iter().map(|r| r[i].value).sum();
                        row.governing_vehicle = c.governing_vehicle.clone();
                    }
                    _ => {
                        let best = per_variant
                            .iter()
                            .enumerate()
                            .max_by(|(_, a), (_, b)| {
                                let ord = a[i].value.total_cmp(&b[i].value);
                                if maximize { ord } else { ord.reverse() }
                            })
                            .map(|(vi, _)| vi)
                            .unwrap_or(0);
                        row.value = per_variant[best][i].value;
                        row.lane_factor = per_variant[best][i].lane_factor;
                        row.description = per_variant[best][i].description.clone();
                        row.governing_vehicle = Some(format!("variant {}", best + 1));
                    }
                }
                rows.push(row);
            }
            return Ok(rows);
        }
        self.optimization_scan_case(c, component, channel, component_label, maximize)
    }

    fn optimization_scan_case(
        &self,
        c: &MovingCaseResult,
        component: Option<ResponseComponent>,
        channel: Option<usize>,
        component_label: &str,
        maximize: bool,
    ) -> Result<Vec<OptimizationRow>, String> {
        let n_lanes = if c.surface {
            c.surface_lane_idx.len()
        } else {
            c.lane_idx.len()
        };
        if n_lanes == 0 {
            return Err("moving load case has no lanes".into());
        }
        let lo = c.min_lanes.clamp(1, n_lanes);
        let hi = c.max_lanes.clamp(lo, n_lanes);
        let mut rows = Vec::new();
        for k in lo..=hi {
            let (value, lane_factor, description) = if c.surface {
                let ci = channel.ok_or_else(|| {
                    trf!(
                        "surface optimization needs a selected channel — unselected components are unavailable (not zero)",
                        "面车道优化须选定通道——未选定分量不可用（非零）"
                    )
                })?;
                if ci >= c.channel_components.len() {
                    return Err("channel index out of range".into());
                }
                let load = c
                    .surface_load
                    .as_ref()
                    .ok_or("surface case has no load model")?;
                let per_lane: Vec<_> = c
                    .surface_lane_idx
                    .iter()
                    .map(|&li| {
                        let (value, loads, desc) = surf::lane_extreme(
                            &self.surface_lanes[li],
                            ci,
                            load,
                            maximize != (c.multiplier < 0.0),
                        );
                        (li, value, loads, desc)
                    })
                    .collect();
                let arr =
                    surf::combine_extremes(per_lane, k, k, &c.factors, c.multiplier, maximize);
                (arr.value, arr.lane_factor, arr.description)
            } else {
                let component = component.ok_or("line optimization needs a component")?;
                let mut sc = self.solver_case(c);
                sc.min_lanes = k;
                sc.max_lanes = k;
                let nn = sc.lanes.first().map_or(0, |t| t.n_nodes);
                let ci = component.index(nn);
                if sc.lanes.first().is_none_or(|t| ci >= t.n_components()) {
                    return Err("response component out of range".into());
                }
                let arr = sc.critical(ci, maximize);
                let desc = arr
                    .lanes
                    .iter()
                    .map(|(li, _)| self.lanes[c.lane_idx[*li]].name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                (arr.value, arr.lane_factor, desc)
            };
            rows.push(OptimizationRow {
                case_id: c.id,
                case_name: c.name.clone(),
                surface: c.surface,
                component: component_label.to_string(),
                maximize,
                loaded_lanes: k,
                value,
                lane_factor,
                governing_vehicle: c.governing_vehicle.clone(),
                description,
            });
        }
        Ok(rows)
    }

    /// Displacement snapshots for animating moving case `case_id`
    /// (tail round H): `frames` evenly spaced load positions as
    /// `(label, full displacement vector)` pairs, computed from the
    /// stored influence tables (station weights × ordinates, no
    /// re-solve).  Empty when the case is unknown / has no lanes or
    /// `frames == 0`.
    ///
    /// * Vehicle: the front axle is sampled across the first lane
    ///   (entering at its start, leaving past its end by the train
    ///   length; a backward-only lane is traversed in reverse, `Both`
    ///   animates forward).  Every lane of the case is loaded
    ///   simultaneously, each traversing in its own direction
    ///   (X4c; frame metadata reports the first lane).
    /// * Lane load (**partial** — an animation convention, not the
    ///   code placement): uniform `q` over the full length of every
    ///   lane plus the concentrated `p` (not `p_shear`) traversing
    ///   the first lane's extent on all lanes simultaneously, instead
    ///   of `q` on the adverse influence-line part with `p` at one
    ///   peak.
    ///
    /// The multi-lane factor for loading all lanes of the case and
    /// the case multiplier (scale × (1+μ) × longitudinal) are applied.
    pub fn animation_snapshots(&self, case_id: u32, frames: usize) -> Vec<(String, Vec<f64>)> {
        self.animation_frames(case_id, frames)
            .into_iter()
            .map(|(label, disp, _)| (label, disp))
            .collect()
    }

    /// As [`animation_snapshots`](Self::animation_snapshots) plus the
    /// structured load position of every frame (PP2a influence-line
    /// linkage — axle positions / loads and lane `q`, factors
    /// included, instead of parsing the label).
    pub fn animation_frames(
        &self,
        case_id: u32,
        frames: usize,
    ) -> Vec<(String, Vec<f64>, crate::capture::MovingFrame)> {
        let Some(c) = self.case(case_id) else {
            return Vec::new();
        };
        if frames == 0 || c.lane_idx.is_empty() {
            return Vec::new();
        }
        let first = &self.lanes[c.lane_idx[0]].table;
        let (Some(s0), Some(s1)) = (
            first.stations.first().map(|s| s.s),
            first.stations.last().map(|s| s.s),
        ) else {
            return Vec::new();
        };
        let n6 = 6 * first.n_nodes;
        let k = c.lane_idx.len();
        let factor = if c.factors.is_empty() {
            1.0
        } else {
            c.factors[(k - 1).min(c.factors.len() - 1)]
        };
        let scale = factor * c.multiplier;
        // Position parameter range of the moving load.
        let (from, to, backward) = match &c.model {
            MovingLoadModel::Vehicle { train, dirs } => {
                let len = train.axles.last().map_or(0.0, |a| a.0);
                if *dirs == TravelDirection::Backward {
                    (s1, s0 - len, true)
                } else {
                    (s0, s1 + len, false)
                }
            }
            MovingLoadModel::Lane { .. } => (s0, s1, false),
        };
        (0..frames)
            .map(|i| {
                let t = if frames == 1 {
                    0.0
                } else {
                    i as f64 / (frames - 1) as f64
                };
                let pos = from + t * (to - from);
                let mut disp = vec![0.0; n6];
                for &li in &c.lane_idx {
                    let table = &self.lanes[li].table;
                    let s = table.s();
                    let w = match &c.model {
                        MovingLoadModel::Vehicle { train, .. } => {
                            // X4c: each lane traverses in its own
                            // direction (`Both` follows the case
                            // model direction, the pre-X4c behaviour
                            // for stored results).
                            let lane_back = match self.lanes[li].direction {
                                LaneDirection::Backward => true,
                                LaneDirection::Forward => false,
                                LaneDirection::Both => backward,
                            };
                            let len = train.axles.last().map_or(0.0, |a| a.0);
                            let (a, b) = (
                                s.first().copied().unwrap_or(0.0),
                                s.last().copied().unwrap_or(0.0),
                            );
                            let front = if lane_back {
                                b - t * (b - a + len)
                            } else {
                                a + t * (b - a + len)
                            };
                            train.weights(
                                &s,
                                VehiclePattern {
                                    front,
                                    backward: lane_back,
                                    // Right limit forward (axle leaving at
                                    // the lane end drops off), left limit
                                    // backward — both end frames unload.
                                    right: !lane_back,
                                },
                            )
                        }
                        MovingLoadModel::Lane { q, p, .. } => {
                            let lane_s0 = s.first().copied().unwrap_or(0.0);
                            let lane_s1 = s.last().copied().unwrap_or(0.0);
                            let mut w = LanePattern {
                                intervals: vec![(lane_s0, lane_s1)],
                                point: None,
                                point_station: None,
                                q: *q,
                                p: 0.0,
                            }
                            .weights(&s);
                            add_point_weights(&s, pos, *p, &mut w);
                            w
                        }
                    };
                    // Displacement components only (the first 6·n_nodes
                    // ordinates of each station row).
                    for (wk, row) in w.iter().zip(&table.values) {
                        if *wk != 0.0 {
                            let a = scale * wk;
                            for (o, v) in disp.iter_mut().zip(row.iter()) {
                                *o += a * v;
                            }
                        }
                    }
                }
                let (axles, lane_q) = match &c.model {
                    MovingLoadModel::Vehicle { train, .. } => (
                        train
                            .positions(pos, backward)
                            .into_iter()
                            .map(|(s, p)| crate::capture::MovingAxle { s, load: p * scale })
                            .collect(),
                        0.0,
                    ),
                    MovingLoadModel::Lane { q, p, .. } => (
                        vec![crate::capture::MovingAxle {
                            s: pos,
                            load: p * scale,
                        }],
                        q * scale,
                    ),
                };
                (
                    format!("{} s={pos:.2} m", c.name),
                    disp,
                    crate::capture::MovingFrame {
                        case: case_id,
                        front_s: pos,
                        backward,
                        lanes: c.lane_idx.clone(),
                        axles,
                        lane_q,
                    },
                )
            })
            .collect()
    }

    /// Current value of `component` on lane `lane` (index into
    /// [`MovingResults::lanes`]) for an animation frame (PP2a):
    /// `Σ p·η(s)` over the frame axles plus `q·∫η ds` for a lane
    /// load.  Ordinates at a shear jump take the single-sided limit
    /// of the travel direction (`ordinate_side`, right limit
    /// travelling forward — the same side the displacement snapshot
    /// weights use).  Only the selected lane's contribution is
    /// counted (the influence line is per lane), even though the
    /// animation loads every lane of the case simultaneously.
    pub fn frame_response(
        &self,
        frame: &crate::capture::MovingFrame,
        lane: usize,
        component: ResponseComponent,
    ) -> Option<f64> {
        let l = self.lanes.get(lane)?;
        let ci = component.index(l.table.n_nodes);
        if ci >= l.table.n_components() {
            return None;
        }
        let s = l.table.s();
        let eta = l.table.line(ci);
        let right = !frame.backward;
        let mut v = frame.lane_q * influence_integral(&s, &eta);
        for a in &frame.axles {
            v += a.load * structural_analysis::moving::ordinate_side(&s, &eta, a.s, right);
        }
        Some(v)
    }

    /// `∫η ds` of one component's influence line on lane `lane`
    /// (trapezoidal over the stations; duplicate stations at a jump
    /// contribute no width).
    pub fn lane_integral(&self, lane: usize, component: ResponseComponent) -> Option<f64> {
        let l = self.lanes.get(lane)?;
        let ci = component.index(l.table.n_nodes);
        if ci >= l.table.n_components() {
            return None;
        }
        Some(influence_integral(&l.table.s(), &l.table.line(ci)))
    }
}

/// Trapezoidal `∫η ds` over station distances `s` (ascending,
/// duplicates allowed at ordinate jumps).
pub fn influence_integral(s: &[f64], eta: &[f64]) -> f64 {
    s.windows(2)
        .zip(eta.windows(2))
        .map(|(sw, ew)| (sw[1] - sw[0]).max(0.0) * 0.5 * (ew[0] + ew[1]))
        .sum()
}

/// Add the station weights of a point load `p` at lane distance `x`
/// (linear split between the neighbouring stations; nothing when `x`
/// is off the lane).  Displacement ordinates are continuous, so the
/// side of a duplicate-station jump does not matter here.
fn add_point_weights(s: &[f64], x: f64, p: f64, w: &mut [f64]) {
    if s.is_empty() || x < s[0] || x > s[s.len() - 1] {
        return;
    }
    for k in 1..s.len() {
        if s[k] > s[k - 1] && x >= s[k - 1] && x <= s[k] {
            let t = (x - s[k - 1]) / (s[k] - s[k - 1]);
            w[k - 1] += p * (1.0 - t);
            w[k] += p * t;
            return;
        }
    }
    // Degenerate station axis (all duplicates): put it on the last one.
    if let Some(last) = w.last_mut() {
        *last += p;
    }
}

/// 3-D point of lane distance `s` (on the lane centre: member axis plus
/// the eccentricity offset).
pub fn lane_point(lane: &LaneInfluence, s: f64) -> Option<[f64; 3]> {
    let st = &lane.table.stations;
    if st.is_empty() {
        return None;
    }
    let k = st
        .partition_point(|x| x.s <= s)
        .clamp(1, st.len().max(2) - 1)
        .min(st.len() - 1);
    let (a, b) = if st.len() == 1 {
        (&st[0], &st[0])
    } else {
        (&st[k - 1], &st[k])
    };
    let t = if b.s > a.s {
        ((s - a.s) / (b.s - a.s)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let p = [
        a.point[0] + t * (b.point[0] - a.point[0]),
        a.point[1] + t * (b.point[1] - a.point[1]),
        a.point[2] + t * (b.point[2] - a.point[2]),
    ];
    // Offset: e·unit(t × up), up = +Z.
    let first = &st[0];
    let last = &st[st.len() - 1];
    let mut dir = [
        last.point[0] - first.point[0],
        last.point[1] - first.point[1],
        0.0,
    ];
    if (b.s - a.s) > 0.0 {
        dir = [b.point[0] - a.point[0], b.point[1] - a.point[1], 0.0];
    }
    let n = [dir[1], -dir[0], 0.0]; // dir × (0,0,1) = (dy, −dx, 0)
    let nn = (n[0] * n[0] + n[1] * n[1]).sqrt();
    if nn > 1e-12 {
        Some([
            p[0] + lane.eccentricity * n[0] / nn,
            p[1] + lane.eccentricity * n[1] / nn,
            p[2],
        ])
    } else {
        Some(p)
    }
}

/// MVb: combine the per-vehicle variant results of a vehicle-class
/// case.  Envelope: component-wise max of maxes / min of mins with
/// the governing vehicle reported.  Weighted sum: Σ of the variant
/// bounds (entry factors already folded into the variant scales).
/// The availability mask is the AND of the variants — unselected
/// surface components stay unavailable, never zero-filled.
fn combine_class_case(
    class: &VehicleClass,
    variant_names: &[String],
    variants: Vec<MovingCaseResult>,
) -> MovingCaseResult {
    let mode = class.mode;
    let mut out = variants[0].clone();
    let combine_vec = |get: &dyn Fn(&MovingCaseResult) -> &Vec<f64>, maximize: bool| -> Vec<f64> {
        let n = get(&variants[0]).len();
        (0..n)
            .map(|i| match mode {
                VehicleClassMode::WeightedSum => variants.iter().map(|v| get(v)[i]).sum(),
                VehicleClassMode::Envelope => variants.iter().map(|v| get(v)[i]).fold(
                    if maximize {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    },
                    if maximize { f64::max } else { f64::min },
                ),
            })
            .collect()
    };
    out.max.displacements = combine_vec(&|v| &v.max.displacements, true);
    out.min.displacements = combine_vec(&|v| &v.min.displacements, false);
    out.max.reactions = combine_vec(&|v| &v.max.reactions, true);
    out.min.reactions = combine_vec(&|v| &v.min.reactions, false);
    for (dst, maximize) in [(&mut out.max, true), (&mut out.min, false)] {
        for (mi, row) in dst.member_end_forces.iter_mut().enumerate() {
            for k in 0..12 {
                row[k] = match mode {
                    VehicleClassMode::WeightedSum => variants
                        .iter()
                        .map(|v| {
                            if maximize {
                                v.max.member_end_forces[mi][k]
                            } else {
                                v.min.member_end_forces[mi][k]
                            }
                        })
                        .sum(),
                    VehicleClassMode::Envelope => variants
                        .iter()
                        .map(|v| {
                            if maximize {
                                v.max.member_end_forces[mi][k]
                            } else {
                                v.min.member_end_forces[mi][k]
                            }
                        })
                        .fold(
                            if maximize {
                                f64::NEG_INFINITY
                            } else {
                                f64::INFINITY
                            },
                            if maximize { f64::max } else { f64::min },
                        ),
                };
            }
        }
        // Plate resultants follow the same rule at the centroid
        // AND at the nodes (X4b: at_nodes previously kept the
        // first variant's values — a silent residual); the
        // availability mask (AND below) decides what is readable.
        // Weighted sum is a true superposition via the shared
        // combine helpers (shell + solid); envelope combines
        // component-wise and clears solid results (no component
        // envelope exists for them — never the first variant's).
        match mode {
            VehicleClassMode::WeightedSum => {
                let shell_items: Vec<(&[structural_analysis::ShellResult], f64)> = variants
                    .iter()
                    .map(|v| {
                        (
                            if maximize {
                                v.max.shell_results.as_slice()
                            } else {
                                v.min.shell_results.as_slice()
                            },
                            1.0,
                        )
                    })
                    .collect();
                dst.shell_results = structural_analysis::combine_shell_results(&shell_items);
                let solid_items: Vec<(&[structural_analysis::SolidResult], f64)> = variants
                    .iter()
                    .map(|v| {
                        (
                            if maximize {
                                v.max.solid_results.as_slice()
                            } else {
                                v.min.solid_results.as_slice()
                            },
                            1.0,
                        )
                    })
                    .collect();
                dst.solid_results = structural_analysis::combine_solid_results(&solid_items);
            }
            VehicleClassMode::Envelope => {
                dst.solid_results.clear();
                let combine8 = |vals: &dyn Fn(&MovingCaseResult) -> [f64; 8]| -> [f64; 8] {
                    let mut out = [0.0; 8];
                    for (k, o) in out.iter_mut().enumerate() {
                        *o = variants.iter().map(|v| vals(v)[k]).fold(
                            if maximize {
                                f64::NEG_INFINITY
                            } else {
                                f64::INFINITY
                            },
                            if maximize { f64::max } else { f64::min },
                        );
                    }
                    out
                };
                let to_resultants = |vals: [f64; 8]| structural_analysis::ShellStressResultants {
                    nx: vals[0],
                    ny: vals[1],
                    nxy: vals[2],
                    mx: vals[3],
                    my: vals[4],
                    mxy: vals[5],
                    qx: vals[6],
                    qy: vals[7],
                };
                for (si, sr) in dst.shell_results.iter_mut().enumerate() {
                    let vals = combine8(&|v| {
                        let r = if maximize { &v.max } else { &v.min };
                        r.shell_results
                            .get(si)
                            .map(|x| {
                                let q = x.at_centroid.resultants;
                                [q.nx, q.ny, q.nxy, q.mx, q.my, q.mxy, q.qx, q.qy]
                            })
                            .unwrap_or([0.0; 8])
                    });
                    sr.at_centroid = structural_analysis::ShellPointResult::from_resultants(
                        to_resultants(vals),
                        sr.thickness,
                    );
                    for (ni, pn) in sr.at_nodes.iter_mut().enumerate() {
                        let vals = combine8(&|v| {
                            let r = if maximize { &v.max } else { &v.min };
                            r.shell_results
                                .get(si)
                                .and_then(|x| x.at_nodes.get(ni))
                                .map(|p| {
                                    let q = p.resultants;
                                    [q.nx, q.ny, q.nxy, q.mx, q.my, q.mxy, q.qx, q.qy]
                                })
                                .unwrap_or([0.0; 8])
                        });
                        *pn = structural_analysis::ShellPointResult::from_resultants(
                            to_resultants(vals),
                            sr.thickness,
                        );
                    }
                }
            }
        }
        dst.applied_resultant = None;
    }
    // Selected channels + governing vehicle per channel.
    let mut governing_parts: Vec<String> = Vec::new();
    for (ci, ch) in out.channels.iter_mut().enumerate() {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut lo_i, mut hi_i) = (0usize, 0usize);
        let (mut sum_lo, mut sum_hi) = (0.0, 0.0);
        for (vi, v) in variants.iter().enumerate() {
            if let Some(vch) = v.channels.get(ci) {
                sum_lo += vch.min;
                sum_hi += vch.max;
                if vch.min < lo {
                    lo = vch.min;
                    lo_i = vi;
                }
                if vch.max > hi {
                    hi = vch.max;
                    hi_i = vi;
                }
            }
        }
        match mode {
            VehicleClassMode::Envelope => {
                ch.min = lo;
                ch.max = hi;
                governing_parts.push(trf!(
                    "{}: max {}, min {}",
                    "{}：最大 {}，最小 {}",
                    ch.channel.label(),
                    variant_names[hi_i],
                    variant_names[lo_i]
                ));
            }
            VehicleClassMode::WeightedSum => {
                ch.min = sum_lo;
                ch.max = sum_hi;
            }
        }
    }
    out.availability = variants
        .iter()
        .filter_map(|v| v.availability.clone())
        .reduce(|a, b| a.and(&b));
    out.class_name = Some(class.name.clone());
    out.class_mode = Some(mode);
    out.governing_vehicle = Some(match mode {
        VehicleClassMode::Envelope => {
            if governing_parts.is_empty() {
                // Line case: governing by overall member-force
                // extremum of each variant.
                let extremum = |v: &MovingCaseResult, maximize: bool| {
                    v.max
                        .member_end_forces
                        .iter()
                        .chain(v.min.member_end_forces.iter())
                        .flat_map(|r| r.iter().copied())
                        .fold(
                            if maximize {
                                f64::NEG_INFINITY
                            } else {
                                f64::INFINITY
                            },
                            if maximize { f64::max } else { f64::min },
                        )
                };
                let hi_i = (0..variants.len())
                    .max_by(|&a, &b| {
                        extremum(&variants[a], true).total_cmp(&extremum(&variants[b], true))
                    })
                    .unwrap_or(0);
                let lo_i = (0..variants.len())
                    .min_by(|&a, &b| {
                        extremum(&variants[a], false).total_cmp(&extremum(&variants[b], false))
                    })
                    .unwrap_or(0);
                trf!(
                    "member-force extremum: max {}, min {} (component-wise governing varies)",
                    "构件内力极值：最大 {}，最小 {}（各分量控制车辆不同）",
                    variant_names[hi_i],
                    variant_names[lo_i]
                )
            } else {
                governing_parts.join("; ")
            }
        }
        VehicleClassMode::WeightedSum => trf!(
            "weighted sum of {}",
            "加权和：{}",
            variant_names.join(" + ")
        ),
    });
    let w = trf!(
        "vehicle class '{}' ({}): {} vehicle(s) combined (partial: Civil native vehicle-class semantics unverified); concurrent results via the tracer re-trace of the governing variant; animation follows the first vehicle (partial)",
        "车辆类“{}” （{}）：{} 辆车组合（partial：Civil 原生车辆类语义未核实）；并发结果经追踪器复追控制车辆；动画按第一辆车（partial）",
        class.name,
        class.mode.label(),
        variants.len()
    );
    out.warnings = variants
        .iter()
        .flat_map(|v| v.warnings.iter().cloned())
        .collect::<Vec<_>>();
    out.warnings.dedup();
    out.warnings.push(w);
    out.class_variants = variants;
    out
}

/// Component-wise sum of two full results (weighted-sum class
/// tracer concurrent result).
fn add_results(a: &FrameAnalysisResult3D, b: &FrameAnalysisResult3D) -> FrameAnalysisResult3D {
    let mut o = a.clone();
    for (x, y) in o.displacements.iter_mut().zip(&b.displacements) {
        *x += y;
    }
    for (x, y) in o.reactions.iter_mut().zip(&b.reactions) {
        *x += y;
    }
    for (x, y) in o.member_end_forces.iter_mut().zip(&b.member_end_forces) {
        for (p, q) in x.iter_mut().zip(y) {
            *p += q;
        }
    }
    // X4b: true superposition of shell (centroid + nodes) and
    // solid results — previously only the centroid was summed
    // and at_nodes / solids kept the first variant's values.
    o.shell_results = structural_analysis::combine_shell_results(&[
        (o.shell_results.as_slice(), 1.0),
        (b.shell_results.as_slice(), 1.0),
    ]);
    o.solid_results = structural_analysis::combine_solid_results(&[
        (o.solid_results.as_slice(), 1.0),
        (b.solid_results.as_slice(), 1.0),
    ]);
    o.applied_resultant = None;
    o
}

/// MVb: combine per-variant tracer results of a vehicle-class
/// case (envelope = governing variant; weighted sum = summed
/// concurrent results and loads).
fn combine_class_traces(
    case: &MovingCaseResult,
    traces: Vec<TracerResult>,
    maximize: bool,
) -> TracerResult {
    match case.class_mode {
        Some(VehicleClassMode::WeightedSum) => {
            let mut out = traces[0].clone();
            out.value = traces.iter().map(|t| t.value).sum();
            for t in &traces[1..] {
                out.result = add_results(&out.result, &t.result);
                out.loads.extend(t.loads.iter().cloned());
                out.surface_loads.extend(t.surface_loads.iter().cloned());
            }
            out
        }
        _ => traces
            .into_iter()
            .max_by(|a, b| {
                let ord = a.value.total_cmp(&b.value);
                if maximize { ord } else { ord.reverse() }
            })
            .unwrap(),
    }
}

impl EditModel {
    /// P7 moving-load input.
    pub fn moving(&self) -> &MovingLoadData {
        &self.loads().moving
    }

    /// Automatic span L0: the longest distance between consecutive nodes
    /// with a vertical (Dz) restraint along the lanes; the lane length when
    /// a lane has fewer than two.
    fn auto_span(&self, tables: &[&LaneInfluence]) -> f64 {
        let mut best = 0.0f64;
        for t in tables {
            let mut sup: Vec<f64> = Vec::new();
            let st = &t.table.stations;
            for (k, s) in st.iter().enumerate() {
                let m = &self.members()[s.member];
                let node = if s.xi <= 1e-12 {
                    Some(m.node_i)
                } else if s.xi >= 1.0 - 1e-12 {
                    Some(m.node_j)
                } else {
                    None
                };
                if let Some(n) = node
                    && self
                        .support(n)
                        .is_some_and(|sp| sp.dof(structural_analysis::Dof3D::Uz).is_some())
                    && sup.last().is_none_or(|x| (x - s.s).abs() > 1e-9)
                {
                    sup.push(s.s);
                }
                let _ = k;
            }
            let len = st.last().map_or(0.0, |s| s.s);
            if sup.len() < 2 {
                best = best.max(len);
            } else {
                for w in sup.windows(2) {
                    best = best.max(w[1] - w[0]);
                }
            }
        }
        best
    }

    /// Run the moving-load analysis (`None` when no moving case
    /// and no reaction-by-position definition exists).  `modal`
    /// supplies the fundamental frequency for the impact factor.
    ///
    /// MVb: a case loading a vehicle class is solved once per
    /// class vehicle (entry factor folded into the case scale) on
    /// a cloned model and combined as an envelope or weighted sum;
    /// lane supports then reduce the envelopes (availability mask
    /// respected — unselected surface components stay unavailable,
    /// counted in warnings, never zero-filled).
    pub fn run_moving(
        &self,
        selection: section_properties::SolverSelection,
        modal: Option<&ModalResult>,
    ) -> Result<Option<MovingResults>, String> {
        let data = self.moving();
        if data.cases.is_empty() && data.reaction_positions.is_empty() {
            return Ok(None);
        }
        // X4b: reject a negative case scale by name even when the
        // model bypassed edit-time validation (import / direct
        // construction); see MovingLoadData::validate.
        for c in &data.cases {
            if !c.scale.is_finite() || c.scale < 0.0 {
                return Err(trf!(
                    "moving load case #{} '{}': scale {} must be \u{2265} 0 (negative scale rejected; use a positive scale and take the sign in the load combination)",
                    "移动荷载工况 #{}“{}”：比例系数 {} 必须 \u{2265} 0（负比例系数已拒绝；请用正比例系数，符号放到荷载组合中）",
                    c.id,
                    c.name,
                    c.scale
                ));
            }
        }
        // First class case, if any: expand it vehicle by vehicle.
        if let Some(case) = data.cases.iter().find(|c| c.vehicle_class.is_some()) {
            let class = data
                .vehicle_class(case.vehicle_class.unwrap())
                .ok_or("vehicle class missing")?
                .clone();
            if class.entries.is_empty() {
                return Err(trf!(
                    "vehicle class '{}' has no vehicles",
                    "车辆类“{}”没有车辆",
                    class.name
                ));
            }
            let mut runs = Vec::new();
            let mut variant_names = Vec::new();
            for entry in &class.entries {
                let vname = data
                    .vehicle(entry.vehicle)
                    .map(|v| v.name.clone())
                    .ok_or("vehicle class entry vehicle missing")?;
                variant_names.push(format!("{vname} ×{}", entry.factor));
                let mut m = self.clone();
                let cid = case.id;
                m.edit_loads(|l| {
                    if let Some(c) = l.moving.cases.iter_mut().find(|c| c.id == cid) {
                        c.vehicle = entry.vehicle;
                        c.vehicle_class = None;
                        c.scale *= entry.factor;
                    }
                })
                .map_err(|e| e.message())?;
                let run = m
                    .run_moving(selection.clone(), modal)?
                    .ok_or("vehicle class variant produced no moving result")?;
                runs.push(run);
            }
            let mut out = runs[0].clone();
            // Combine the expanded case across the variant runs;
            // every other case is identical across runs.
            let variants: Vec<MovingCaseResult> = runs
                .iter()
                .map(|r| {
                    r.case(case.id)
                        .cloned()
                        .ok_or("vehicle class variant case missing")
                })
                .collect::<Result<_, _>>()?;
            let combined = combine_class_case(&class, &variant_names, variants);
            if let Some(slot) = out.cases.iter_mut().find(|c| c.id == case.id) {
                *slot = combined;
            }
            out.warnings.retain(|w| !w.contains("vehicle class"));
            for c in &out.cases {
                for w in &c.warnings {
                    if !out.warnings.contains(w) {
                        out.warnings.push(w.clone());
                    }
                }
            }
            out.reduction_rows = self.reduction_rows(&out);
            out.reaction_rows = self.reaction_rows(&out);
            return Ok(Some(out));
        }
        let mut out = match self.run_moving_base(selection, modal)? {
            Some(o) => o,
            None => return Ok(None),
        };
        if let Some(w) = self
            .loads()
            .initial_forces
            .not_followed_warning("moving load", "移动荷载")
        {
            out.warnings.push(w);
        }
        self.apply_lane_supports(&mut out);
        out.reduction_rows = self.reduction_rows(&out);
        out.reaction_rows = self.reaction_rows(&out);
        Ok(Some(out))
    }

    /// Lane members meeting at a lane support's node:
    /// `(member index, end offset 0/6, member id, member length)`.
    fn support_ends(&self, sup: &LaneSupport) -> Vec<(usize, usize, u32, f64)> {
        let Some(lane) = self.moving().lane(sup.lane) else {
            return Vec::new();
        };
        let coord = |id: u32| {
            self.nodes()
                .iter()
                .find(|n| n.id.0 == id)
                .map(|n| [n.x, n.y, n.z])
        };
        let mut out = Vec::new();
        for mid in &lane.members {
            let Some(m) = self.members().iter().find(|m| m.id.0 == *mid) else {
                continue;
            };
            let end = if m.node_i.0 == sup.node {
                Some(0usize)
            } else if m.node_j.0 == sup.node {
                Some(6usize)
            } else {
                None
            };
            if let Some(end) = end
                && let (Some(a), Some(b)) = (coord(m.node_i.0), coord(m.node_j.0))
                && let Some(mi) = self.member_index(crate::edit_model::MemberId(*mid))
            {
                let len =
                    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
                out.push((mi, end, *mid, len));
            }
        }
        out
    }

    /// Reference span of a lane support (manual or mean adjacent
    /// lane-member length).
    fn support_span(&self, sup: &LaneSupport) -> f64 {
        if sup.span_ref > 0.0 {
            return sup.span_ref;
        }
        let ends = self.support_ends(sup);
        if ends.is_empty() {
            0.0
        } else {
            ends.iter().map(|e| e.3).sum::<f64>() / ends.len() as f64
        }
    }

    /// MVb lane-support envelope reduction (partial coefficients).
    /// Unavailable (unselected surface) components are skipped and
    /// counted — the availability mask is never bypassed.
    fn apply_lane_supports(&self, out: &mut MovingResults) {
        for sup in &self.moving().lane_supports {
            let span = self.support_span(sup);
            let factor = sup.factor(span);
            let ends = self.support_ends(sup);
            let node_idx = self.node_index(crate::edit_model::NodeId(sup.node));
            if ends.is_empty() && node_idx.is_none() {
                out.warnings.push(trf!(
                    "lane support '{}': node {} is not on lane #{} — not applied",
                    "车道支承“{}”：节点 {} 不在车道 #{} 上——未应用",
                    sup.name,
                    sup.node,
                    sup.lane
                ));
                continue;
            }
            if !sup.apply {
                continue;
            }
            for case in &mut out.cases {
                let mut applied = 0usize;
                let mut unavailable = 0usize;
                match sup.scope {
                    LaneSupportScope::NegativeMoment | LaneSupportScope::AllForces => {
                        for (mi, end, mid, _) in &ends {
                            let comps: Vec<usize> = if sup.scope == LaneSupportScope::NegativeMoment
                            {
                                vec![end + 4, end + 5]
                            } else {
                                (*end..end + 6).collect()
                            };
                            for k in comps {
                                let avail = case
                                    .availability
                                    .as_ref()
                                    .is_none_or(|a| a.member_available(*mi, k));
                                if !avail {
                                    unavailable += 1;
                                    continue;
                                }
                                if sup.scope == LaneSupportScope::NegativeMoment {
                                    if case.min.member_end_forces[*mi][k] < 0.0 {
                                        case.min.member_end_forces[*mi][k] *= factor;
                                        applied += 1;
                                    }
                                } else {
                                    case.min.member_end_forces[*mi][k] *= factor;
                                    case.max.member_end_forces[*mi][k] *= factor;
                                    applied += 1;
                                }
                                for ch in &mut case.channels {
                                    if ch.channel.kind == ChannelKind::MemberForce
                                        && ch.channel.id == *mid
                                        && ch.channel.component as usize == k
                                    {
                                        if sup.scope == LaneSupportScope::NegativeMoment {
                                            if ch.min < 0.0 {
                                                ch.min *= factor;
                                            }
                                        } else {
                                            ch.min *= factor;
                                            ch.max *= factor;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    LaneSupportScope::Reaction => {
                        if let Some(ni) = node_idx {
                            for dof in 0..6 {
                                let avail = case
                                    .availability
                                    .as_ref()
                                    .is_none_or(|a| a.reaction_available(ni, dof));
                                if !avail {
                                    unavailable += 1;
                                    continue;
                                }
                                case.min.reactions[ni * 6 + dof] *= factor;
                                case.max.reactions[ni * 6 + dof] *= factor;
                                applied += 1;
                                for ch in &mut case.channels {
                                    if ch.channel.kind == ChannelKind::Reaction
                                        && ch.channel.id == sup.node
                                        && ch.channel.component as usize == dof
                                    {
                                        ch.min *= factor;
                                        ch.max *= factor;
                                    }
                                }
                            }
                        }
                    }
                }
                let w = trf!(
                    "lane support '{}' ({}): factor {:.4} (b = {} m, L = {:.2} m, k = {}, partial) applied to {} component(s) of case '{}'; {} unavailable component(s) skipped (not zero-filled)",
                    "车道支承“{}” （{}）：系数 {:.4}（b = {} m，L = {:.2} m，k = {}，partial）应用于工况“{}”的 {} 个分量；跳过 {} 个不可用分量（未填零）",
                    sup.name,
                    sup.scope.label(),
                    factor,
                    sup.width,
                    span,
                    sup.coefficient,
                    case.name,
                    applied,
                    unavailable
                );
                case.warnings.push(w.clone());
                out.warnings.push(w);
            }
        }
    }

    /// MVb Reduction Moment rows from the final case envelopes.
    fn reduction_rows(&self, out: &MovingResults) -> Vec<ReductionMomentRow> {
        let mut rows = Vec::new();
        for sup in &self.moving().lane_supports {
            let span = self.support_span(sup);
            let factor = sup.factor(span);
            let ends = self.support_ends(sup);
            let node_idx = self.node_index(crate::edit_model::NodeId(sup.node));
            for case in &out.cases {
                // Governing support-end moment bounds (available
                // components only; None when none is available).
                let mut mmin: Option<f64> = None;
                let mut mmax: Option<f64> = None;
                for (mi, end, _, _) in &ends {
                    for k in [end + 4, end + 5] {
                        if case
                            .availability
                            .as_ref()
                            .is_some_and(|a| !a.member_available(*mi, k))
                        {
                            continue;
                        }
                        let lo = case.min.member_end_forces[*mi][k];
                        let hi = case.max.member_end_forces[*mi][k];
                        mmin = Some(mmin.map_or(lo, |v: f64| v.min(lo)));
                        mmax = Some(mmax.map_or(hi, |v: f64| v.max(hi)));
                    }
                }
                let (rmin, rmax) = match node_idx {
                    Some(ni)
                        if case
                            .availability
                            .as_ref()
                            .is_none_or(|a| a.reaction_available(ni, 2)) =>
                    {
                        (
                            Some(case.min.reactions[ni * 6 + 2]),
                            Some(case.max.reactions[ni * 6 + 2]),
                        )
                    }
                    _ => (None, None),
                };
                // Reconstruct the pre-reduction bounds when the
                // factor was applied to the envelope.
                let un = |v: Option<f64>, reduced: bool| -> Option<f64> {
                    match v {
                        Some(x) if sup.apply && reduced && factor > 0.0 => Some(x / factor),
                        other => other,
                    }
                };
                let moment_min_before = un(
                    mmin,
                    sup.scope != LaneSupportScope::Reaction
                        && mmin
                            .is_some_and(|v| v < 0.0 || sup.scope == LaneSupportScope::AllForces),
                );
                let moment_max_before = un(mmax, sup.scope == LaneSupportScope::AllForces);
                let reaction_reduced = sup.scope == LaneSupportScope::Reaction;
                rows.push(ReductionMomentRow {
                    support_id: sup.id,
                    support_name: sup.name.clone(),
                    case_id: case.id,
                    case_name: case.name.clone(),
                    lane_id: sup.lane,
                    node_id: sup.node,
                    scope: sup.scope,
                    width: sup.width,
                    span_ref: span,
                    coefficient: sup.coefficient,
                    factor,
                    applied: sup.apply,
                    moment_min_before,
                    moment_max_before,
                    moment_min_after: if sup.apply {
                        mmin
                    } else {
                        mmin.map(|v| if v < 0.0 { v * factor } else { v })
                    },
                    moment_max_after: if sup.apply || sup.scope != LaneSupportScope::AllForces {
                        mmax
                    } else {
                        mmax.map(|v| v * factor)
                    },
                    reaction_min_before: un(rmin, reaction_reduced),
                    reaction_max_before: un(rmax, reaction_reduced),
                    reaction_min_after: if sup.apply || !reaction_reduced {
                        rmin
                    } else {
                        rmin.map(|v| v * factor)
                    },
                    reaction_max_after: if sup.apply || !reaction_reduced {
                        rmax
                    } else {
                        rmax.map(|v| v * factor)
                    },
                    note: if mmin.is_none() && rmin.is_none() {
                        trf!(
                            "unavailable: no selected channel at this pier (not zero) — select the channel and re-run; partial coefficients",
                            "不可用：该墩处无选定通道（非零）——选定通道后重算；系数 partial"
                        )
                    } else if sup.apply {
                        trf!(
                            "factor applied to the case envelope (partial coefficients, Civil native semantics unverified)",
                            "系数已应用于工况包络（系数 partial，Civil 原生语义未核实）"
                        )
                    } else {
                        trf!(
                            "report only: envelope unchanged (partial coefficients)",
                            "仅报告：包络未改（系数 partial）"
                        )
                    },
                });
            }
        }
        rows
    }

    /// MVb reaction-by-position station rows (global + local).
    fn reaction_rows(&self, out: &MovingResults) -> Vec<ReactionPositionRow> {
        let mut rows = Vec::new();
        for def in &self.moving().reaction_positions {
            let (Some(lane), Some(ni)) = (
                out.lanes.iter().find(|l| l.id == def.lane),
                self.node_index(crate::edit_model::NodeId(def.node)),
            ) else {
                continue;
            };
            let angle = if def.use_lane_heading {
                let st = &lane.table.stations;
                match (st.first(), st.last()) {
                    (Some(a), Some(b)) => (b.point[1] - a.point[1])
                        .atan2(b.point[0] - a.point[0])
                        .to_degrees(),
                    _ => def.angle_deg,
                }
            } else {
                def.angle_deg
            };
            for (k, st) in lane.table.stations.iter().enumerate() {
                let mut global = [0.0; 6];
                for dof in 0..6 {
                    let ci =
                        ResponseComponent::Reaction { node: ni, dof }.index(lane.table.n_nodes);
                    global[dof] = lane.table.values[k].get(ci).copied().unwrap_or(0.0);
                }
                rows.push(ReactionPositionRow {
                    def_id: def.id,
                    def_name: def.name.clone(),
                    lane_id: def.lane,
                    lane_name: lane.name.clone(),
                    node_id: def.node,
                    s: st.s,
                    point: st.point,
                    global,
                    local: crate::moving_mvb::to_local(global, angle),
                    angle_deg: angle,
                });
            }
        }
        rows
    }

    /// Base moving-load run (single-vehicle cases only; vehicle
    /// classes are expanded by [`run_moving`](Self::run_moving)).
    fn run_moving_base(
        &self,
        selection: section_properties::SolverSelection,
        modal: Option<&ModalResult>,
    ) -> Result<Option<MovingResults>, String> {
        let data = self.moving();
        if data.cases.is_empty() && data.reaction_positions.is_empty() {
            return Ok(None);
        }
        // X4b: reject a negative case scale by name even when the
        // model bypassed edit-time validation (import / direct
        // construction); see MovingLoadData::validate.
        for c in &data.cases {
            if !c.scale.is_finite() || c.scale < 0.0 {
                return Err(trf!(
                    "moving load case #{} '{}': scale {} must be \u{2265} 0 (negative scale rejected; use a positive scale and take the sign in the load combination)",
                    "移动荷载工况 #{}“{}”：比例系数 {} 必须 \u{2265} 0（负比例系数已拒绝；请用正比例系数，符号放到荷载组合中）",
                    c.id,
                    c.name,
                    c.scale
                ));
            }
        }
        let first_case = self
            .load_cases()
            .first()
            .map(|c| c.id)
            .ok_or("no load case")?;
        // CSa Boundary Change: moving-load operator uses the
        // Moving Load assignment over the PostCS baseline.
        let (bc_model, bc_plan) = self.boundary_change_model(
            &crate::cs_ps::BoundaryChangeTarget::Analysis("moving_load".into()),
        )?;
        let bc_src = bc_model.as_ref().unwrap_or(self);
        // No re-filtering by the first load case's own assignment:
        // the moving-load operator is the plan above.  When the
        // plan removes nothing (PostCS included), the unfiltered
        // model is exactly that operator.
        let base = bc_src
            .to_frame_model_increment_no_boundary_change(first_case)
            .map_err(|e| e.message())?;
        let mut solver = FrameSolver3D::from_model(&base).map_err(|e| format!("{e}"))?;
        solver.set_solver(selection.clone());
        // Geometry template of the result vectors (values are overwritten).
        let template = solver.solve().map_err(|e| format!("{e}"))?;
        let mut used: std::collections::BTreeSet<u32> = data
            .cases
            .iter()
            .flat_map(|c| c.lanes.iter().copied())
            .collect();
        // MVb: reaction-by-position lanes need their influence
        // table even when no case loads them.
        used.extend(data.reaction_positions.iter().map(|r| r.lane));
        let mut out = MovingResults::default();
        out.warnings.extend(bc_plan.warnings.iter().cloned());
        for lane in data.lanes.iter().filter(|l| used.contains(&l.id)) {
            let members: Vec<usize> = lane
                .members
                .iter()
                .map(|&m| {
                    self.member_index(crate::edit_model::MemberId(m))
                        .ok_or_else(|| {
                            trf!(
                                "lane '{}': element {m} missing",
                                "车道“{}”：缺少单元 {m}",
                                lane.name
                            )
                        })
                })
                .collect::<Result<_, _>>()?;
            let geo = LaneGeometry {
                members,
                eccentricity: lane.eccentricity,
                subdivisions: lane.subdivisions as usize,
            };
            let st = base
                .lane_stations(&geo)
                .map_err(|e| trf!("lane '{}': {e}", "车道“{}”：{e}", lane.name))?;
            let table = solver
                .influence_table(&st, crate::edit_model::GRAVITY_DIR, lane.eccentricity)
                .map_err(|e| {
                    trf!(
                        "lane '{}' influence lines: {e}",
                        "车道“{}”影响线：{e}",
                        lane.name
                    )
                })?;
            // MVa: line-lane full-component table memory guard
            // (warning only; threshold GUI-editable).
            let bytes = table.values.len() * table.n_components() * 8;
            let warn_bytes = (data.control.line_table_warn_mib * 1024.0 * 1024.0) as usize;
            if bytes > warn_bytes {
                out.warnings.push(trf!(
                    "lane '{}': influence table {:.1} MiB exceeds the {:.1} MiB warning threshold ({} stations × {} components)",
                    "车道“{}”：影响线表 {:.1} MiB 超过警告阈值 {:.1} MiB（{} 个计算点 × {} 个分量）",
                    lane.name,
                    bytes as f64 / 1048576.0,
                    data.control.line_table_warn_mib,
                    table.values.len(),
                    table.n_components()
                ));
            }
            out.lanes.push(LaneInfluence {
                id: lane.id,
                name: lane.name.clone(),
                table,
                eccentricity: lane.eccentricity,
                width: lane.width,
                direction: lane.direction,
            });
        }
        // ── MVa surface lanes: adjoint influence surfaces ──────────
        let used_surface: std::collections::BTreeSet<u32> = data
            .cases
            .iter()
            .flat_map(|c| c.surface_lanes.iter().copied())
            .collect();
        let channel_components: Vec<SurfaceComponent> = if used_surface.is_empty() {
            Vec::new()
        } else {
            if data.surface_channels.is_empty() {
                return Err(trf!(
                    "surface-lane cases need selected influence-surface channels (Load → Traffic Surface Lanes → channels); unselected components are unavailable, not zero",
                    "面车道工况须选定影响面通道（荷载 → 面车道 → 通道）；未选定分量为不可用，而非零"
                ));
            }
            if data.surface_channels.len() > data.control.max_channels as usize {
                return Err(trf!(
                    "{} influence-surface channels selected, above the cap of {} (Moving Load Analysis Control) — refused before solving",
                    "已选定 {} 个影响面通道，超过上限 {}（移动荷载分析控制）——运行前拒绝",
                    data.surface_channels.len(),
                    data.control.max_channels
                ));
            }
            data.surface_channels
                .iter()
                .map(|ch| {
                    surf::channel_solver(self, ch).ok_or_else(|| {
                        trf!(
                            "influence-surface channel {} does not exist",
                            "影响面通道 {} 不存在",
                            ch.label()
                        )
                    })
                })
                .collect::<Result<_, _>>()?
        };
        for lane in data
            .surface_lanes
            .iter()
            .filter(|l| used_surface.contains(&l.id))
        {
            let geom = surf::lane_geometry(self, lane)?;
            let load_nodes: Vec<usize> = geom.points.iter().map(|p| p.node).collect();
            let surface = solver
                .influence_surface(
                    &channel_components,
                    &load_nodes,
                    crate::edit_model::GRAVITY_DIR,
                )
                .map_err(|e| {
                    trf!(
                        "surface lane '{}' influence surface: {e}",
                        "面车道“{}”影响面：{e}",
                        lane.name
                    )
                })?;
            let mut warnings = geom.warnings.clone();
            if geom.spacing_max > data.control.surface_spacing_warn {
                warnings.push(trf!(
                    "surface lane '{}': load-point spacing {:.2} m exceeds the {:.2} m warning threshold — peak ordinates are mesh-dependent and under-read on a coarse mesh; refine the deck mesh",
                    "面车道“{}”：荷载点间距 {:.2} m 超过警告阈值 {:.2} m——峰值纵标与网格相关，粗网格偏低；请加密桥面板网格",
                    lane.name,
                    geom.spacing_max,
                    data.control.surface_spacing_warn
                ));
            }
            if lane.distribution_width <= 0.0 {
                warnings.push(trf!(
                    "surface lane '{}': point wheel loads (distribution width 0) — peak ordinates follow the mesh size; set a distribution width to spread the wheel",
                    "面车道“{}”：车轮为点荷载（分布宽度 0）——峰值纵标随网格尺寸变化；可设分布宽度扩散轮载",
                    lane.name
                ));
            }
            // Plate local-axis sign consistency inside the lane.
            let shell_idx: Vec<usize> = lane
                .plates
                .iter()
                .filter_map(|pid| self.plates().plates.iter().position(|p| p.id == *pid))
                .collect();
            if let Some(&first) = shell_idx.first()
                && let Ok(g0) = base.shell_geometry(first)
            {
                let flipped = shell_idx
                    .iter()
                    .filter(|&&i| {
                        base.shell_geometry(i).is_ok_and(|g| {
                            g.axes[2][0] * g0.axes[2][0]
                                + g.axes[2][1] * g0.axes[2][1]
                                + g.axes[2][2] * g0.axes[2][2]
                                < 0.0
                                || g.axes[0][0] * g0.axes[0][0]
                                    + g.axes[0][1] * g0.axes[0][1]
                                    + g.axes[0][2] * g0.axes[0][2]
                                    < 0.0
                        })
                    })
                    .count();
                if flipped > 0 {
                    warnings.push(trf!(
                        "surface lane '{}': {flipped} plate(s) have flipped local axes — centroid resultant signs follow each plate",
                        "面车道“{}”：{flipped} 个板单元局部轴翻转——形心内力符号随各板",
                        lane.name
                    ));
                }
            }
            out.warnings.extend(warnings.iter().cloned());
            out.surface_lanes.push(SurfaceLaneResult {
                id: lane.id,
                name: lane.name.clone(),
                plates: lane.plates.clone(),
                heading_deg: lane.heading_deg,
                offset: lane.offset,
                width: lane.width,
                distribution_width: lane.distribution_width,
                points: geom.points.clone(),
                channels: data.surface_channels.clone(),
                ordinates: surface.ordinates,
                spacing_max: geom.spacing_max,
                direction: lane.direction,
                centroid: geom.centroid,
                heading: geom.heading,
                transverse: geom.transverse,
                strip_t: geom.strip_t,
                strip_s: geom.strip_s,
                plate_polys: geom.plate_polys.clone(),
                fingerprint: surf::fingerprint(lane, &geom, &data.surface_channels),
                warnings,
            });
        }
        if !used_surface.is_empty() {
            out.surface_base = Some(base.clone());
            out.surface_selection = Some(selection.clone());
        }
        let ctl = data.control;
        let prm = data.settings.to_params();
        if let Some(e) = prm.validate().first() {
            return Err(trf!(
                "moving load code values: {e}",
                "移动荷载规范取值：{e}"
            ));
        }
        let (mu, freq) = if data.cases.is_empty() {
            (0.0, None)
        } else {
            match ctl.impact {
                ImpactMode::None => (0.0, None),
                ImpactMode::Fixed { mu } => (mu, None),
                ImpactMode::JtgFrequency { f } => (prm.impact_factor(f), Some(f)),
                ImpactMode::JtgMode => {
                    let m = modal.ok_or(
                    "impact factor from the eigen mode needs an eigenvalue analysis (Analysis → Eigenvalue Analysis Control) or a user frequency",
                )?;
                    let i = (ctl.impact_mode.max(1) - 1) as usize;
                    let f = *m
                        .frequency
                        .get(i)
                        .ok_or("impact factor: eigen mode not computed")?;
                    (prm.impact_factor(f), Some(f))
                }
            }
        };
        for c in &data.cases {
            let v = data.vehicle(c.vehicle).ok_or("missing vehicle")?;
            if !c.surface_lanes.is_empty() {
                // ── MVa surface case ──────────────────────────────
                let surface_lane_idx: Vec<usize> = c
                    .surface_lanes
                    .iter()
                    .map(|l| {
                        out.surface_lanes
                            .iter()
                            .position(|x| x.id == *l)
                            .ok_or("missing surface lane")
                    })
                    .collect::<Result<_, _>>()?;
                // Transverse overlap of surface lanes in one case
                // would double-count the deck: reject.
                for a in 0..surface_lane_idx.len() {
                    for b in a + 1..surface_lane_idx.len() {
                        let (la, lb) = (
                            &out.surface_lanes[surface_lane_idx[a]],
                            &out.surface_lanes[surface_lane_idx[b]],
                        );
                        let shared = la.plates.iter().any(|p| lb.plates.contains(p));
                        if !shared {
                            continue;
                        }
                        let heading_dot =
                            la.heading[0] * lb.heading[0] + la.heading[1] * lb.heading[1];
                        let t_overlap = la.strip_t[0].max(lb.strip_t[0])
                            < la.strip_t[1].min(lb.strip_t[1]) - 1e-9;
                        let s_overlap = la.strip_s[0].max(lb.strip_s[0])
                            < la.strip_s[1].min(lb.strip_s[1]) - 1e-9;
                        if heading_dot < 0.999 || (t_overlap && s_overlap) {
                            return Err(trf!(
                                "moving load case '{}': surface lanes '{}' and '{}' overlap transversely (or headings differ on shared plates) — overlapping placement would double-count",
                                "移动荷载工况“{}”：面车道“{}”与“{}”横向重叠（或共享板上走向不同）——重叠布载会双算",
                                c.name,
                                la.name,
                                lb.name
                            ));
                        }
                    }
                }
                let l0 = if c.span > 0.0 {
                    c.span
                } else {
                    surface_lane_idx
                        .iter()
                        .map(|&i| {
                            let l = &out.surface_lanes[i];
                            l.strip_s[1] - l.strip_s[0]
                        })
                        .fold(0.0f64, f64::max)
                };
                let surface_load = match &v.kind {
                    VehicleKind::UserSurface { q, p } => SurfaceLoadModel::Area { q: *q, p: *p },
                    k => SurfaceLoadModel::Vehicle {
                        train: k.train().ok_or("vehicle has no axles")?,
                        wheel_track: v.wheel_track,
                    },
                };
                let longitudinal = if ctl.longitudinal {
                    prm.longitudinal_factor(l0)
                } else {
                    1.0
                };
                let factors = if c.lane_factors {
                    prm.lane_factors.to_vec()
                } else {
                    vec![1.0]
                };
                let multiplier = c.scale * (1.0 + mu) * longitudinal;
                let mut channels = Vec::new();
                let mut availability = Availability::none(
                    base.n_nodes(),
                    base.n_members(),
                    self.plates().plates.len(),
                );
                let mut max_r = template.clone();
                let mut min_r = template.clone();
                for r in [&mut max_r, &mut min_r] {
                    r.displacements.iter_mut().for_each(|x| *x = 0.0);
                    r.reactions.iter_mut().for_each(|x| *x = 0.0);
                    r.member_end_forces.iter_mut().for_each(|f| *f = [0.0; 12]);
                    for sr in &mut r.shell_results {
                        sr.at_centroid = structural_analysis::ShellPointResult::from_resultants(
                            Default::default(),
                            sr.thickness,
                        );
                        for pn in &mut sr.at_nodes {
                            *pn = structural_analysis::ShellPointResult::from_resultants(
                                Default::default(),
                                sr.thickness,
                            );
                        }
                    }
                    r.solid_results.clear();
                    r.applied_resultant = None;
                }
                for (ci, ch) in data.surface_channels.iter().enumerate() {
                    let comp = channel_components[ci];
                    let mut env = [0.0f64; 2];
                    for (slot, maximize) in [(0usize, false), (1usize, true)] {
                        let per_lane: Vec<_> = surface_lane_idx
                            .iter()
                            .map(|&li| {
                                let (value, loads, desc) = surf::lane_extreme(
                                    &out.surface_lanes[li],
                                    ci,
                                    &surface_load,
                                    maximize != (multiplier < 0.0),
                                );
                                (li, value, loads, desc)
                            })
                            .collect();
                        let arr = surf::combine_extremes(
                            per_lane,
                            c.min_lanes as usize,
                            c.max_lanes as usize,
                            &factors,
                            multiplier,
                            maximize,
                        );
                        env[slot] = arr.value;
                    }
                    channels.push(ChannelEnvelope {
                        channel: *ch,
                        min: env[0],
                        max: env[1],
                    });
                    // Fill the envelope vectors + availability mask.
                    match comp {
                        SurfaceComponent::Displacement { node, dof } => {
                            max_r.displacements[node * 6 + dof] = env[1];
                            min_r.displacements[node * 6 + dof] = env[0];
                            availability.displacements[node * 6 + dof] = true;
                        }
                        SurfaceComponent::Reaction { node, dof } => {
                            max_r.reactions[node * 6 + dof] = env[1];
                            min_r.reactions[node * 6 + dof] = env[0];
                            availability.reactions[node * 6 + dof] = true;
                        }
                        SurfaceComponent::MemberForce { member, index } => {
                            max_r.member_end_forces[member][index] = env[1];
                            min_r.member_end_forces[member][index] = env[0];
                            availability.member_forces[member][index] = true;
                        }
                        SurfaceComponent::PlateCentroid { shell, component } => {
                            for (r, val) in [(&mut max_r, env[1]), (&mut min_r, env[0])] {
                                if let Some(sr) = r.shell_results.get_mut(shell) {
                                    let mut res = sr.at_centroid.resultants;
                                    match component {
                                        0 => res.nx = val,
                                        1 => res.ny = val,
                                        2 => res.nxy = val,
                                        3 => res.mx = val,
                                        4 => res.my = val,
                                        5 => res.mxy = val,
                                        6 => res.qx = val,
                                        _ => res.qy = val,
                                    }
                                    sr.at_centroid =
                                        structural_analysis::ShellPointResult::from_resultants(
                                            res,
                                            sr.thickness,
                                        );
                                }
                            }
                            if let Some(row) = availability.plate_centroid.get_mut(shell) {
                                row[component] = true;
                            }
                        }
                    }
                }
                let unselected = availability.total_count() - availability.available_count();
                let warnings = vec![trf!(
                    "surface case '{}': envelope covers {} selected channel(s); {unselected} component(s) unavailable (not zero) — concurrent full components via the tracer re-solve",
                    "面车道工况“{}”：包络仅覆盖 {} 个选定通道；{unselected} 个分量不可用（非零）——并发全分量经追踪器真求解复算",
                    c.name,
                    channels.len()
                )];
                out.warnings.extend(warnings.iter().cloned());
                out.cases.push(MovingCaseResult {
                    id: c.id,
                    name: c.name.clone(),
                    max: max_r,
                    min: min_r,
                    mu,
                    frequency: freq,
                    l0,
                    lane_load: match &surface_load {
                        SurfaceLoadModel::Area { q, p } => Some((*q, *p)),
                        _ => None,
                    },
                    longitudinal,
                    lane_idx: Vec::new(),
                    model: MovingLoadModel::Lane {
                        q: 0.0,
                        p: 0.0,
                        p_shear: 0.0,
                    },
                    min_lanes: c.min_lanes as usize,
                    max_lanes: c.max_lanes as usize,
                    factors,
                    multiplier,
                    surface: true,
                    surface_lane_idx,
                    channels,
                    availability: Some(availability),
                    warnings,
                    surface_load: Some(surface_load),
                    channel_components: channel_components.clone(),
                    class_name: None,
                    governing_vehicle: None,
                    class_variants: Vec::new(),
                    class_mode: None,
                    pk_shear_reactions: ctl.pk_shear_reactions,
                });
                continue;
            }
            let lane_idx: Vec<usize> = c
                .lanes
                .iter()
                .map(|l| {
                    out.lanes
                        .iter()
                        .position(|x| x.id == *l)
                        .ok_or("missing lane")
                })
                .collect::<Result<_, _>>()?;
            let tabs: Vec<&LaneInfluence> = lane_idx.iter().map(|&i| &out.lanes[i]).collect();
            let l0 = if c.span > 0.0 {
                c.span
            } else {
                self.auto_span(&tabs)
            };
            let dirs = data
                .lane(c.lanes[0])
                .map_or(LaneDirection::Both, |l| l.direction);
            let (model, lane_load) = match &v.kind {
                VehicleKind::JtgLane { class } => {
                    let (q, p) = prm.lane_load(class.to_solver(), l0);
                    let (q, p) = (q * 1e3, p * 1e3);
                    let ps = p * prm.pk_shear_factor;
                    (MovingLoadModel::Lane { q, p, p_shear: ps }, Some((q, p)))
                }
                VehicleKind::UserLane { q, p, p_shear } => (
                    MovingLoadModel::Lane {
                        q: *q,
                        p: *p,
                        p_shear: *p_shear,
                    },
                    Some((*q, *p)),
                ),
                k => (
                    MovingLoadModel::Vehicle {
                        train: k.train().ok_or("vehicle has no axles")?,
                        dirs: dirs.to_solver(),
                    },
                    None,
                ),
            };
            let longitudinal = if ctl.longitudinal {
                prm.longitudinal_factor(l0)
            } else {
                1.0
            };
            let factors = if c.lane_factors {
                prm.lane_factors.to_vec()
            } else {
                vec![1.0]
            };
            let multiplier = c.scale * (1.0 + mu) * longitudinal;
            let mut res = MovingCaseResult {
                id: c.id,
                name: c.name.clone(),
                max: template.clone(),
                min: template.clone(),
                mu,
                frequency: freq,
                l0,
                lane_load,
                longitudinal,
                lane_idx,
                model,
                min_lanes: c.min_lanes as usize,
                max_lanes: c.max_lanes as usize,
                factors,
                multiplier,
                surface: false,
                surface_lane_idx: Vec::new(),
                channels: Vec::new(),
                availability: None,
                warnings: Vec::new(),
                surface_load: None,
                channel_components: Vec::new(),
                class_name: None,
                governing_vehicle: None,
                class_variants: Vec::new(),
                class_mode: None,
                pk_shear_reactions: ctl.pk_shear_reactions,
            };
            // X4b: 1.2·Pk caliber (member shear always, reactions
            // per control) lives in the solver case, so envelope /
            // tracer / optimization agree — no envelope-only
            // reaction recompute.
            let sc = out.solver_case(&res);
            let env = sc.envelope();
            let t0 = &out.lanes[res.lane_idx[0]].table;
            res.max = t0.to_result(&env.max, &template);
            res.min = t0.to_result(&env.min, &template);
            out.cases.push(res);
        }
        Ok(Some(out))
    }
}

/// The P7 demo / screenshot bridge: 3-span continuous girder 30 + 40 + 30 m
/// along X (5 m elements), C50 box-like section, two lanes at ±1.75 m,
/// JTG lane load / 550 kN vehicle cases, eigen control for the impact
/// factor.
#[doc(hidden)]
pub fn p7_demo_bridge() -> EditModel {
    use crate::edit_model::SupportSpec;
    let mut m = EditModel::new();
    let mut nodes = Vec::new();
    let mut x = 0.0;
    nodes.push(m.add_node(0.0, 0.0, 0.0).unwrap());
    let mut sup = vec![nodes[0]];
    for span in [30.0, 40.0, 30.0] {
        let n = (span / 5.0) as usize;
        for k in 1..=n {
            nodes.push(
                m.add_node(x + span * k as f64 / n as f64, 0.0, 0.0)
                    .unwrap(),
            );
        }
        x += span;
        sup.push(*nodes.last().unwrap());
    }
    for w in nodes.windows(2) {
        let id = m.add_member(w[0], w[1]).unwrap();
        // C50: E 3.45e10, G 1.38e10; A 6.5 m², J 9.0 m⁴.  Civil NX axes
        // (β = 0): local z up, so Iy = 5.2 m⁴ carries vertical bending and
        // Iz = 45 m⁴ the lateral bending of the 12 m wide deck.
        m.set_member_section(id, 3.45e10, 1.38e10, 6.5, 5.2, 45.0, 9.0)
            .unwrap();
    }
    for (i, n) in sup.iter().enumerate() {
        let spec = if i == 1 {
            SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), Some(0.0), None, None])
        } else {
            SupportSpec::custom([None, Some(0.0), Some(0.0), Some(0.0), None, None])
        };
        m.set_support(*n, spec).unwrap();
    }
    let members: Vec<u32> = m.members().iter().map(|x| x.id.0).collect();
    m.edit_loads(|l| {
        l.analysis.eigen = Some(crate::dynamics::EigenControl {
            n_modes: 6,
            ..Default::default()
        });
        let mv = &mut l.moving;
        for (id, e, name) in [(1u32, 1.75, "Lane 1"), (2, -1.75, "Lane 2")] {
            mv.lanes.push(TrafficLane {
                id,
                name: name.into(),
                members: members.clone(),
                eccentricity: e,
                width: 3.5,
                direction: LaneDirection::Both,
                subdivisions: 4,
            });
        }
        mv.vehicles.push(Vehicle {
            id: 1,
            name: "CH-CD (Class I)".into(),
            kind: VehicleKind::JtgLane { class: JtgClass::I },
            wheel_track: 1.8,
        });
        mv.vehicles.push(Vehicle {
            id: 2,
            name: "CH-CL (550 kN)".into(),
            kind: VehicleKind::JtgTruck,
            wheel_track: 1.8,
        });
        mv.cases.push(MovingLoadCase {
            id: 1,
            name: "MV-Lane".into(),
            vehicle: 1,
            lanes: vec![1, 2],
            min_lanes: 1,
            max_lanes: 2,
            scale: 1.0,
            span: 0.0,
            lane_factors: true,
            surface_lanes: Vec::new(),
            vehicle_class: None,
        });
        mv.cases.push(MovingLoadCase {
            id: 2,
            name: "MV-Truck".into(),
            vehicle: 2,
            lanes: vec![1, 2],
            min_lanes: 1,
            max_lanes: 2,
            scale: 1.0,
            span: 0.0,
            lane_factors: true,
            surface_lanes: Vec::new(),
            vehicle_class: None,
        });
    })
    .unwrap();
    m.set_case_self_weight(crate::edit_model::LoadCaseId(0), true)
        .unwrap();
    m
}

/// MVa demo / screenshot deck: 20 m × 7.5 m plate deck (2.5 m mesh)
/// on edge beams, two surface lanes, user surface load + user
/// vehicle cases and selected channels (plate centroid Mx/My,
/// support reaction, centre displacement, edge-beam moment).
#[doc(hidden)]
pub fn mv_demo_deck() -> EditModel {
    use crate::edit_model::{NodeId, SupportSpec};
    let mut m = EditModel::new();
    let (nx, ny) = (8usize, 3usize);
    let mut id = vec![vec![NodeId(0); ny + 1]; nx + 1];
    for i in 0..=nx {
        for j in 0..=ny {
            id[i][j] = m.add_node(2.5 * i as f64, 2.5 * j as f64, 0.0).unwrap();
        }
    }
    let mut plate_ids = Vec::new();
    for i in 0..nx {
        for j in 0..ny {
            let pid = m
                .add_plate(&[id[i][j], id[i + 1][j], id[i + 1][j + 1], id[i][j + 1]])
                .unwrap();
            plate_ids.push(pid);
        }
    }
    m.edit_plates(|d| {
        for p in &mut d.plates {
            p.thickness = 0.25;
        }
    })
    .unwrap();
    let mut beams = Vec::new();
    for &j in &[0usize, ny] {
        for i in 0..nx {
            let b = m.add_member(id[i][j], id[i + 1][j]).unwrap();
            m.set_member_section(b, 3.45e10, 1.44e10, 0.6, 0.08, 0.02, 0.01)
                .unwrap();
            beams.push(b.0);
        }
    }
    for j in 0..=ny {
        for &i in &[0usize, nx] {
            m.set_support(
                id[i][j],
                SupportSpec::custom([None, None, Some(0.0), None, None, None]),
            )
            .unwrap();
        }
    }
    m.set_support(
        id[0][0],
        SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), None, None, None]),
    )
    .unwrap();
    m.set_support(
        id[0][ny],
        SupportSpec::custom([Some(0.0), None, Some(0.0), None, None, None]),
    )
    .unwrap();
    m.set_support(
        id[nx][0],
        SupportSpec::custom([None, Some(0.0), Some(0.0), None, None, None]),
    )
    .unwrap();
    let centre_plate = plate_ids[3 * ny + 1];
    let centre_node = id[nx / 2][1].0;
    m.edit_loads(|l| {
        let mv = &mut l.moving;
        mv.control.impact = ImpactMode::Fixed { mu: 0.1 };
        for (lid, offset, name) in [(1u32, -1.75, "Surface lane 1"), (2, 1.75, "Surface lane 2")] {
            mv.surface_lanes.push(SurfaceLane {
                id: lid,
                name: name.into(),
                plates: plate_ids.clone(),
                heading_deg: 0.0,
                offset,
                width: 3.5,
                direction: LaneDirection::Both,
                distribution_width: 0.0,
            });
        }
        mv.surface_channels = vec![
            SurfaceChannel {
                kind: ChannelKind::PlateCentroid,
                id: centre_plate,
                component: 3,
            },
            SurfaceChannel {
                kind: ChannelKind::PlateCentroid,
                id: centre_plate,
                component: 4,
            },
            SurfaceChannel {
                kind: ChannelKind::Reaction,
                id: id[0][0].0,
                component: 2,
            },
            SurfaceChannel {
                kind: ChannelKind::Displacement,
                id: centre_node,
                component: 2,
            },
            SurfaceChannel {
                kind: ChannelKind::MemberForce,
                id: beams[3],
                component: 4,
            },
        ];
        mv.vehicles.push(Vehicle {
            id: 1,
            name: "User surface q+P".into(),
            kind: VehicleKind::UserSurface {
                q: 5.0e3,
                p: 200.0e3,
            },
            wheel_track: 1.8,
        });
        mv.vehicles.push(Vehicle {
            id: 2,
            name: "User vehicle".into(),
            kind: VehicleKind::UserTruck {
                axles: vec![[0.0, 120.0e3], [4.0, 200.0e3], [1.4, 200.0e3]],
            },
            wheel_track: 1.8,
        });
        for (cid, name, vehicle) in [(1u32, "MV-Surface", 1u32), (2, "MV-Vehicle", 2)] {
            mv.cases.push(MovingLoadCase {
                id: cid,
                name: name.into(),
                vehicle,
                lanes: Vec::new(),
                min_lanes: 1,
                max_lanes: 2,
                scale: 1.0,
                span: 0.0,
                lane_factors: true,
                surface_lanes: vec![1, 2],
                vehicle_class: None,
            });
        }
    })
    .unwrap();
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_state::{ActiveResult, Project};
    use crate::edit_model::{ComboTerm, LoadCaseId};
    use crate::loads::{ComboExt, ComboKind};

    #[test]
    fn serde_roundtrip_and_backward_compat() {
        let m = p7_demo_bridge();
        let s = serde_json::to_string(&m.loads().moving).unwrap();
        let back: MovingLoadData = serde_json::from_str(&s).unwrap();
        assert_eq!(&back, m.moving());
        // Old projects have no `moving` key at all.
        let old: crate::loads::LoadsData = serde_json::from_str("{}").unwrap();
        assert!(old.moving.is_default());
        // A minimal lane record gets defaults.
        let l: TrafficLane = serde_json::from_str(r#"{"id":1,"name":"L","members":[1]}"#).unwrap();
        assert_eq!(
            (l.width, l.subdivisions, l.direction),
            (3.5, 4, LaneDirection::Both)
        );
        let c: ComboExt = serde_json::from_str(r#"{"combo":1,"kind":"Add"}"#).unwrap();
        assert!(c.dyn_terms.is_empty());
    }

    #[test]
    fn animation_snapshots_vehicle_and_lane() {
        use structural_analysis::moving::{AxleTrain, LaneStation};
        // One node, one lane 0..10 m; unit load at station k gives
        // uz = -k (so displacement = -(weight at station 1)).
        let station = |s: f64| LaneStation {
            member: 0,
            xi: s / 10.0,
            s,
            point: [s, 0.0, 0.0],
        };
        let mut row0 = vec![0.0; 12];
        let mut row1 = vec![0.0; 12];
        row0[2] = 0.0;
        row1[2] = -1.0;
        let lane = LaneInfluence {
            id: 1,
            name: "L1".into(),
            table: InfluenceTable {
                stations: vec![station(0.0), station(10.0)],
                values: vec![row0, row1],
                n_nodes: 1,
                n_members: 0,
            },
            eccentricity: 0.0,
            width: 3.5,
            direction: LaneDirection::Both,
        };
        let case = |model: MovingLoadModel, factors: Vec<f64>, multiplier: f64| MovingCaseResult {
            id: 7,
            name: "MV".into(),
            max: Default::default(),
            min: Default::default(),
            mu: 0.0,
            frequency: None,
            l0: 10.0,
            lane_load: None,
            longitudinal: 1.0,
            lane_idx: vec![0],
            model,
            min_lanes: 1,
            max_lanes: 1,
            factors,
            multiplier,
            surface: false,
            surface_lane_idx: Vec::new(),
            channels: Vec::new(),
            availability: None,
            warnings: Vec::new(),
            surface_load: None,
            channel_components: Vec::new(),
            class_name: None,
            governing_vehicle: None,
            class_variants: Vec::new(),
            class_mode: None,
            pk_shear_reactions: true,
        };
        // Vehicle: one 100 N axle, factor 2, multiplier 3.
        let mut res = MovingResults {
            lanes: vec![lane.clone()],
            cases: vec![case(
                MovingLoadModel::Vehicle {
                    train: AxleTrain {
                        axles: vec![(0.0, 100.0)],
                    },
                    dirs: TravelDirection::Forward,
                },
                vec![2.0],
                3.0,
            )],
            tracer: None,
            ..Default::default()
        };
        let snaps = res.animation_snapshots(7, 3);
        assert_eq!(snaps.len(), 3);
        assert_eq!(snaps[0].1.len(), 6);
        assert_eq!(snaps[0].1[2], 0.0); // front at s=0, weight on station 0
        assert_eq!(snaps[1].1[2], -300.0); // s=5: ½·100 ·2·3
        assert_eq!(snaps[2].1[2], 0.0); // left the lane
        assert!(snaps[1].0.contains("s=5.00"));
        assert!(res.animation_snapshots(99, 3).is_empty());
        assert!(res.animation_snapshots(7, 0).is_empty());
        // Lane load: q=10 full lane (weights 50/50) + p=100 moving.
        res.cases[0] = case(
            MovingLoadModel::Lane {
                q: 10.0,
                p: 100.0,
                p_shear: 120.0,
            },
            vec![1.0],
            1.0,
        );
        let snaps = res.animation_snapshots(7, 3);
        assert_eq!(snaps[0].1[2], -50.0); // q only at station 1, p at s=0
        assert_eq!(snaps[1].1[2], -100.0); // q 50 + p ½·100
        assert_eq!(snaps[2].1[2], -150.0); // q 50 + p 100 at s=10
    }

    #[test]
    fn animation_frames_response_integral_and_jump() {
        use structural_analysis::moving::{AxleTrain, LaneStation, ResponseComponent};
        // Simply-supported-like influence line with a shear jump at
        // s=5: stations 0, 5-, 5+, 10 with ordinates 0, -0.5, +0.5, 0
        // (component 2 = uz of node 0).  Integral: trapezoid
        // (0-0.5)/2*5 + 0 + (0.5+0)/2*5 = 0.
        let station = |s: f64| LaneStation {
            member: 0,
            xi: s / 10.0,
            s,
            point: [s, 0.0, 0.0],
        };
        let rows: Vec<Vec<f64>> = [0.0, -0.5, 0.5, 0.0]
            .iter()
            .map(|&e| {
                let mut r = vec![0.0; 12];
                r[2] = e;
                r
            })
            .collect();
        let lane = LaneInfluence {
            id: 1,
            name: "L1".into(),
            table: InfluenceTable {
                stations: vec![station(0.0), station(5.0), station(5.0), station(10.0)],
                values: rows,
                n_nodes: 1,
                n_members: 0,
            },
            eccentricity: 0.0,
            width: 3.5,
            direction: LaneDirection::Both,
        };
        let comp = ResponseComponent::Displacement { node: 0, dof: 2 };
        assert_eq!(
            influence_integral(&[0.0, 5.0, 5.0, 10.0], &[0.0, -0.5, 0.5, 0.0]),
            0.0
        );
        // Triangular line peak 2 at s=4 over 0..10: integral 10.
        assert_eq!(
            influence_integral(&[0.0, 4.0, 10.0], &[0.0, 2.0, 0.0]),
            10.0
        );
        let case = |model: MovingLoadModel| MovingCaseResult {
            id: 7,
            name: "MV".into(),
            max: Default::default(),
            min: Default::default(),
            mu: 0.0,
            frequency: None,
            l0: 10.0,
            lane_load: None,
            longitudinal: 1.0,
            lane_idx: vec![0],
            model,
            min_lanes: 1,
            max_lanes: 1,
            factors: vec![1.0],
            multiplier: 2.0,
            surface: false,
            surface_lane_idx: Vec::new(),
            channels: Vec::new(),
            availability: None,
            warnings: Vec::new(),
            surface_load: None,
            channel_components: Vec::new(),
            class_name: None,
            governing_vehicle: None,
            class_variants: Vec::new(),
            class_mode: None,
            pk_shear_reactions: true,
        };
        // Vehicle: axles 100 N at front, 50 N 2 m behind; multiplier 2.
        let res = MovingResults {
            lanes: vec![lane.clone()],
            cases: vec![case(MovingLoadModel::Vehicle {
                train: AxleTrain {
                    axles: vec![(0.0, 100.0), (2.0, 50.0)],
                },
                dirs: TravelDirection::Forward,
            })],
            tracer: None,
            ..Default::default()
        };
        assert_eq!(res.lane_integral(0, comp), Some(0.0));
        let frames = res.animation_frames(7, 11);
        assert_eq!(frames.len(), 11);
        // Frame metadata is structured (no label parsing): front
        // travels 0 -> 12 (lane end + train length), loads scaled.
        assert_eq!(frames[0].2.case, 7);
        assert_eq!(frames[0].2.front_s, 0.0);
        assert!((frames[10].2.front_s - 12.0).abs() < 1e-12);
        assert_eq!(frames[5].2.axles.len(), 2);
        assert_eq!(frames[5].2.axles[0].load, 200.0);
        assert_eq!(frames[5].2.lane_q, 0.0);
        // Front at s=6 (frame 5): axles at 6 (eta=+0.4) and 4
        // (eta=-0.4): value = 200*0.4 + 100*(-0.4) = 40.
        let v = res.frame_response(&frames[5].2, 0, comp).unwrap();
        assert!((v - 40.0).abs() < 1e-9, "frame response {v}");
        // Axle exactly at the jump s=5, travelling forward: right
        // limit +0.5 (not -0.5).  Hand-built frame, single axle.
        let at_jump = crate::capture::MovingFrame {
            case: 7,
            front_s: 5.0,
            backward: false,
            lanes: vec![0],
            axles: vec![crate::capture::MovingAxle {
                s: 5.0,
                load: 100.0,
            }],
            lane_q: 0.0,
        };
        assert_eq!(res.frame_response(&at_jump, 0, comp), Some(50.0));
        let mut back = at_jump.clone();
        back.backward = true;
        assert_eq!(res.frame_response(&back, 0, comp), Some(-50.0));
        // Lane load: q=10 (scaled 20) over the full lane integrates
        // to 20*0=0 here; p=100 (scaled 200) at s=7.5, eta=0.25.
        let res2 = MovingResults {
            lanes: vec![lane],
            cases: vec![case(MovingLoadModel::Lane {
                q: 10.0,
                p: 100.0,
                p_shear: 120.0,
            })],
            tracer: None,
            ..Default::default()
        };
        let frames = res2.animation_frames(7, 5);
        let f = &frames[3].2; // pos = 7.5
        assert_eq!(f.lane_q, 20.0);
        assert_eq!(f.axles[0].load, 200.0);
        let v = res2.frame_response(f, 0, comp).unwrap();
        assert!((v - 50.0).abs() < 1e-9, "lane response {v}");
    }

    #[test]
    fn validation_and_member_cleanup() {
        let model = p7_demo_bridge();
        let ids: Vec<u32> = model.members().iter().map(|m| m.id.0).collect();
        let mut d = model.moving().clone();
        assert!(d.validate(&ids, &[], &[]).is_ok());
        assert!(d.validate(&ids[..2], &[], &[]).is_err());
        d.cases[0].min_lanes = 3;
        d.cases[0].max_lanes = 2;
        assert!(d.validate(&ids, &[], &[]).is_err());
        let mut d = model.moving().clone();
        for &m in &ids {
            d.remove_member(m);
        }
        assert!(d.lanes.is_empty());
        assert!(d.cases.iter().all(|c| c.lanes.is_empty()));
    }

    #[test]
    fn code_values_are_user_editable() {
        // Defaults equal the code values; default settings are not written.
        let d = JtgD60Settings::default();
        assert_eq!(d.to_params(), jtg_d60::Params::default());
        assert!(d.validate().is_empty());
        let m = p7_demo_bridge();
        let s = serde_json::to_string(m.moving()).unwrap();
        assert!(!s.contains("settings"));
        // Edited values persist and drive the analysis.
        let mut mv = m.moving().clone();
        mv.settings.qk = 21.0;
        mv.settings.pk_lo = 540.0;
        mv.settings.pk_hi = 720.0;
        mv.settings.pk_shear_factor = 1.0;
        mv.settings.mu_a = 0.0;
        mv.settings.mu_b = -0.1; // μ = 0.1 inside the band
        mv.settings.lane_factors[0] = 1.0;
        let js = serde_json::to_string(&mv).unwrap();
        let back: MovingLoadData = serde_json::from_str(&js).unwrap();
        assert_eq!(back, mv);
        let mut m2 = m.clone();
        m2.edit_loads(|l| l.moving = mv.clone()).unwrap();
        let mut p = Project::empty();
        p.load_model("p7".into(), m2);
        p.solve().unwrap();
        let a = p.analysis.as_ref().unwrap();
        let lane = &a.moving.as_ref().unwrap().cases[0];
        // L0 = 40 m: Pk linear between (5, 540) and (50, 720) = 680 kN.
        assert_eq!(lane.lane_load, Some((21.0e3, 680.0e3)));
        let f1 = a.dynamics.modal.as_ref().unwrap().frequency[0];
        if (1.5..=14.0).contains(&f1) {
            assert!((lane.mu - 0.1).abs() < 1e-12, "mu {}", lane.mu);
        }
        assert_eq!(lane.factors[0], 1.0);
        // Invalid edits are reported before the analysis.
        let mut bad = mv.clone();
        bad.settings.pk_span_hi = 1.0;
        assert!(!bad.settings.validate().is_empty());
        let mut m3 = m.clone();
        m3.edit_loads(|l| l.moving = bad).unwrap();
        let mut p3 = Project::empty();
        p3.load_model("p7".into(), m3);
        assert!(p3.solve().is_err() || p3.analysis.as_ref().is_some_and(|a| a.moving.is_none()));
        // Old files without `settings` load with the code defaults.
        let old: MovingLoadData = serde_json::from_str(r#"{"code":"JtgD60_2015"}"#).unwrap();
        assert!(old.settings.is_default());
    }

    #[test]
    fn demo_bridge_moving_analysis_and_tracer() {
        let m = p7_demo_bridge();
        let mut p = Project::empty();
        p.load_model("p7".into(), m);
        p.solve().unwrap();
        let a = p.analysis.as_ref().unwrap();
        let mv = a.moving.as_ref().unwrap();
        assert_eq!(mv.cases.len(), 2);
        let st = a.dynamics.modal.as_ref().unwrap().sturm.unwrap();
        assert!(st.passed() && st.found == 6, "{st:?}");
        // P7: the subspace iteration needed tighter re-runs on this girder
        // (tol 1e-8 missed 7 modes); P8 default = Lanczos, complete at once.
        assert_eq!(
            st.method,
            structural_analysis::EigenMethod::Lanczos,
            "{st:?}"
        );
        eprintln!("demo sturm {st:?}");
        let lane = &mv.cases[0];
        // Auto span = 40 m → Pk = 2(40+130) = 340 kN; qk 10.5 kN/m.
        assert!((lane.l0 - 40.0).abs() < 1e-9);
        assert_eq!(lane.lane_load, Some((10.5e3, 340.0e3)));
        let f1 = a.dynamics.modal.as_ref().unwrap().frequency[0];
        assert!((lane.mu - jtg_d60::impact_factor(f1)).abs() < 1e-12);
        // Envelope brackets zero and the tracer reproduces the extreme.
        // Vertical bending moment component of element 10 (local My or Mz
        // depending on the default orientation): the larger envelope.
        let mi = 9;
        let k = if lane.min.member_end_forces[mi][4].abs() > lane.min.member_end_forces[mi][5].abs()
        {
            4
        } else {
            5
        };
        let comp = ResponseComponent::MemberForce {
            member: mi,
            index: k,
        };
        let tpl = &a.cases[0].result;
        let tr = mv.trace(1, comp, false, tpl).unwrap();
        let v = lane.min.member_end_forces[mi][k];
        assert!(
            v < 0.0 && lane.max.member_end_forces[mi][k] > 0.0,
            "envelope [{v}, {}]",
            lane.max.member_end_forces[mi][k]
        );
        assert!((tr.result.member_end_forces[mi][k] - v).abs() < 1e-6 * v.abs());
        assert!((tr.value - v).abs() < 1e-6 * v.abs());
        assert!(!tr.loads.is_empty());
        // Truck tracer: axles on the lane, value reproduced.
        let tt = mv.trace(2, comp, false, tpl).unwrap();
        let vt = mv.cases[1].min.member_end_forces[mi][k];
        assert!((tt.result.member_end_forces[mi][k] - vt).abs() < 1e-6 * vt.abs());
        assert!(
            tt.loads
                .iter()
                .all(|(_, l)| l.iter().all(|x| matches!(x, TracerLoad::Point { .. })))
        );
        // Results selectable.
        p.set_active_dynamic(ActiveResult::MovingMax, 1);
        assert!(p.analysis_result().is_some());
    }

    #[test]
    fn rs_and_moving_terms_enter_load_combinations() {
        let mut m = p7_demo_bridge();
        m.edit_loads(|l| {
            use crate::dynamics::*;
            let gb = Gb50011Params::default();
            l.analysis.structure.self_weight_mass = true;
            l.analysis.spectra.push(SpectrumFunction {
                id: 1,
                name: "GB".into(),
                points: gb50011_curve(&gb),
                damping: 0.05,
                source: SpectrumSource::Gb50011(gb),
            });
            l.analysis.rs_cases.push(RsCase {
                id: 1,
                name: "RZ".into(),
                function: 1,
                dirs: [0.0, 0.0, 1.0],
                scale: 1.0,
                method: ModalRule::Cqc,
                dir_combination: DirCombination::Srss,
            });
        })
        .unwrap();
        let c1 = m.add_load_combination("DL+RS").unwrap();
        m.set_combination_terms(
            c1,
            vec![ComboTerm {
                case: LoadCaseId(0),
                factor: 1.0,
            }],
        )
        .unwrap();
        let c2 = m.add_load_combination("1.2DL+1.4MV").unwrap();
        m.set_combination_terms(
            c2,
            vec![ComboTerm {
                case: LoadCaseId(0),
                factor: 1.2,
            }],
        )
        .unwrap();
        m.edit_loads(|l| {
            l.combos.push(ComboExt {
                combo: c1.0,
                kind: ComboKind::Add,
                sub: Vec::new(),
                dyn_terms: vec![DynTerm {
                    source: DynSource::Rs,
                    id: 1,
                    factor: 1.0,
                }],
            });
            l.combos.push(ComboExt {
                combo: c2.0,
                kind: ComboKind::Add,
                sub: Vec::new(),
                dyn_terms: vec![DynTerm {
                    source: DynSource::Moving,
                    id: 1,
                    factor: 1.4,
                }],
            });
        })
        .unwrap();
        let mut p = Project::empty();
        p.load_model("p7".into(), m);
        p.solve().unwrap();
        let a = p.analysis.as_ref().unwrap();
        let dl = &a.cases[0].result;
        let rs = &a.dynamics.spectrum[0].result;
        let cr = a.combinations.iter().find(|c| c.combination == c1).unwrap();
        let cmin = cr
            .min
            .as_ref()
            .expect("interval combination has a min side");
        for i in 0..dl.reactions.len() {
            let (d, r) = (dl.reactions[i], rs.reactions[i].abs());
            assert!((cr.result.reactions[i] - (d + r)).abs() < 1e-6 * (d.abs() + r).max(1.0));
            assert!((cmin.reactions[i] - (d - r)).abs() < 1e-6 * (d.abs() + r).max(1.0));
        }
        let mv = &a.moving.as_ref().unwrap().cases[0];
        let cr2 = a.combinations.iter().find(|c| c.combination == c2).unwrap();
        let mi = 9;
        for k in 0..12 {
            let d = 1.2 * dl.member_end_forces[mi][k];
            let hi = d + 1.4 * mv.max.member_end_forces[mi][k];
            let lo = d + 1.4 * mv.min.member_end_forces[mi][k];
            let tol = 1e-6 * hi.abs().max(lo.abs()).max(1.0);
            assert!((cr2.result.member_end_forces[mi][k] - hi).abs() < tol);
            assert!((cr2.min.as_ref().unwrap().member_end_forces[mi][k] - lo).abs() < tol);
        }
        // Without interval terms the min side is absent (old behaviour).
        assert!(
            a.combinations
                .iter()
                .all(|c| c.combination == c1 || c.combination == c2 || c.min.is_none())
        );
        p.set_active_dynamic(ActiveResult::CombinationMin, c1.0);
        assert!(p.analysis_result().is_some());
    }

    #[test]
    fn interval_fold_rules() {
        let m = p7_demo_bridge();
        let r = m
            .to_frame_model_for_case(LoadCaseId(0))
            .unwrap()
            .solve()
            .unwrap();
        let a = Interval::value(&r, 1.0);
        let b = Interval::plus_minus(&r, 0.5);
        let add = Interval::fold(&[a.clone(), b.clone()], ComboKind::Add).unwrap();
        let i = (0..r.reactions.len())
            .find(|&i| r.reactions[i].abs() > 1.0)
            .unwrap();
        let v = r.reactions[i];
        assert!((add.hi.reactions[i] - (v + 0.5 * v.abs())).abs() < 1e-6);
        assert!((add.lo.reactions[i] - (v - 0.5 * v.abs())).abs() < 1e-6);
        let srss = Interval::fold(&[a, b], ComboKind::Srss).unwrap();
        assert!((srss.hi.reactions[i] - (v * v + 0.25 * v * v).sqrt()).abs() < 1e-6);
        let neg = Interval::range(&r, &map1(&r, |x| 2.0 * x), -1.0);
        assert!(neg.lo.reactions[i] <= neg.hi.reactions[i]);
    }
    #[test]
    fn surface_deck_envelope_tracer_and_availability() {
        let m = mv_demo_deck();
        // Serde round-trip incl. surface data; old files default.
        let js = serde_json::to_string(m.moving()).unwrap();
        let back: MovingLoadData = serde_json::from_str(&js).unwrap();
        assert_eq!(&back, m.moving());
        let old: MovingLoadData = serde_json::from_str(r#"{"code":"JtgD60_2015"}"#).unwrap();
        assert!(old.surface_lanes.is_empty() && old.surface_channels.is_empty());
        assert_eq!(old.control.max_channels, 200);
        assert_eq!(old.control.line_table_warn_mib, 64.0);

        let mut p = Project::empty();
        p.load_model("deck".into(), m);
        p.solve().unwrap();
        let a = p.analysis.as_ref().unwrap();
        let mv = a.moving.as_ref().unwrap();
        assert_eq!(mv.surface_lanes.len(), 2);
        assert_eq!(mv.cases.len(), 2);
        // Spacing 2.5 m > 2.0 m threshold: counted warning present.
        assert!(
            mv.warnings.iter().any(|w| w.contains("2.50")),
            "warnings: {:?}",
            mv.warnings
        );
        for case in &mv.cases {
            assert!(case.surface);
            assert_eq!(case.channels.len(), 5);
            let avail = case.availability.as_ref().unwrap();
            assert_eq!(avail.available_count(), 5);
            assert!(avail.total_count() > 100);
            // Envelope brackets the channel extremes and the plate
            // Mx channel is sagging-negative at min (top-tension +).
            let mx = &case.channels[0];
            assert!(mx.min < 0.0 && mx.max >= mx.min, "Mx env {mx:?}");
            // Tracer re-solve reproduces every channel extreme and
            // gives full concurrent components (equilibrium).
            for (ci, ch) in case.channels.iter().enumerate() {
                for (maximize, want) in [(true, ch.max), (false, ch.min)] {
                    let tr = mv.trace_surface(case.id, ci, maximize).unwrap();
                    assert!(
                        (tr.value - want).abs() <= 1e-9 * want.abs().max(1.0),
                        "case {} channel {ci} max={maximize}: tracer {} envelope {want}",
                        case.id,
                        tr.value
                    );
                    let got = structural_analysis::moving::surface_component_value(
                        &tr.result,
                        case.channel_components[ci],
                    )
                    .unwrap();
                    assert!(
                        (got - want).abs() <= 1e-6 * want.abs().max(1.0),
                        "case {} channel {ci} max={maximize}: re-solve {got} envelope {want}",
                        case.id
                    );
                    // Concurrent result is complete: plate results
                    // for every plate, reactions balance the loads.
                    assert_eq!(tr.result.shell_results.len(), 24);
                    let applied = tr.result.applied_resultant.unwrap();
                    let rz: f64 = (0..tr.result.n_nodes)
                        .map(|n| tr.result.reactions[n * 6 + 2])
                        .sum();
                    assert!(
                        (rz + applied[2]).abs() <= 1e-6 * applied[2].abs().max(1.0),
                        "equilibrium rz {rz} applied {}",
                        applied[2]
                    );
                }
            }
        }
        // Unselected component trace is explicitly unavailable.
        let err = mv
            .trace(
                1,
                ResponseComponent::Displacement { node: 0, dof: 2 },
                true,
                &a.cases[0].result,
            )
            .unwrap_err();
        assert!(err.contains("not a selected channel"), "{err}");
    }

    #[test]
    fn surface_mixing_overlap_cap_and_combo_mask() {
        // Mixing line + surface lanes in one case is rejected.
        let mut m = mv_demo_deck();
        let members: Vec<u32> = m.members().iter().map(|x| x.id.0).collect();
        let mixed = m.edit_loads(|l| {
            l.moving.lanes.push(TrafficLane {
                id: 9,
                name: "line".into(),
                members: members.clone(),
                eccentricity: 0.0,
                width: 3.5,
                direction: LaneDirection::Both,
                subdivisions: 2,
            });
            l.moving.cases[0].lanes = vec![9];
        });
        assert!(mixed.is_err(), "mixing must be rejected");
        // JTG lane load on surface lanes is rejected (no conversion).
        let mut m = mv_demo_deck();
        let jtg = m.edit_loads(|l| {
            l.moving.vehicles[0].kind = VehicleKind::JtgLane { class: JtgClass::I };
        });
        assert!(
            jtg.is_err(),
            "JTG lane load on surface lanes must be rejected"
        );
        // Overlapping surface lanes in one case are rejected at run.
        let mut m = mv_demo_deck();
        m.edit_loads(|l| {
            l.moving.surface_lanes[1].offset = -1.0;
        })
        .unwrap();
        let mut p = Project::empty();
        p.load_model("deck".into(), m);
        let err = p.solve().unwrap_err();
        assert!(err.contains("overlap"), "{err}");
        // Channel cap refuses before solving.
        let mut m = mv_demo_deck();
        m.edit_loads(|l| {
            l.moving.control.max_channels = 3;
        })
        .unwrap();
        let mut p = Project::empty();
        p.load_model("deck".into(), m);
        let err = p.solve().unwrap_err();
        assert!(err.contains("cap of 3"), "{err}");
        // Combination with a surface term carries the mask: the
        // selected reaction is available, an unselected member force
        // is masked (not a true zero).
        let mut m = mv_demo_deck();
        let c = m.add_load_combination("DL+MV").unwrap();
        m.set_combination_terms(
            c,
            vec![ComboTerm {
                case: LoadCaseId(0),
                factor: 1.0,
            }],
        )
        .unwrap();
        m.edit_loads(|l| {
            l.combos.push(crate::loads::ComboExt {
                combo: c.0,
                kind: ComboKind::Add,
                sub: Vec::new(),
                dyn_terms: vec![DynTerm {
                    source: DynSource::Moving,
                    id: 1,
                    factor: 1.0,
                }],
            });
        })
        .unwrap();
        let mut p = Project::empty();
        p.load_model("deck".into(), m);
        p.solve().unwrap();
        let a = p.analysis.as_ref().unwrap();
        let combo = a.combinations.iter().find(|x| x.combination == c).unwrap();
        let avail = combo.availability.as_ref().expect("combo mask");
        assert_eq!(avail.available_count(), 5);
        assert!(avail.reactions.iter().filter(|b| **b).count() == 1);
        assert!(
            avail
                .member_forces
                .iter()
                .flat_map(|r| r.iter())
                .filter(|b| **b)
                .count()
                == 1
        );
    }

    #[test]
    fn mvb_vehicle_class_lane_support_reaction_optimization() {
        // Demo bridge + MVb definitions: envelope class of the JTG
        // lane load and the 550 kN truck, a lane support at the
        // first interior pier (node after the 30 m span: nodes are
        // every 5 m with ids from 0, so pier node id 6), a reaction
        // position there.
        let mut m = p7_demo_bridge();
        m.edit_loads(|l| {
            let mv = &mut l.moving;
            mv.vehicle_classes.push(VehicleClass {
                id: 1,
                name: "Class A".into(),
                mode: VehicleClassMode::Envelope,
                entries: vec![
                    VehicleClassEntry {
                        vehicle: 1,
                        factor: 1.0,
                    },
                    VehicleClassEntry {
                        vehicle: 2,
                        factor: 1.0,
                    },
                ],
            });
            mv.vehicle_classes.push(VehicleClass {
                id: 2,
                name: "Class W".into(),
                mode: VehicleClassMode::WeightedSum,
                entries: vec![
                    VehicleClassEntry {
                        vehicle: 1,
                        factor: 0.5,
                    },
                    VehicleClassEntry {
                        vehicle: 2,
                        factor: 0.5,
                    },
                ],
            });
            for (id, class) in [(3u32, 1u32), (4, 2)] {
                mv.cases.push(MovingLoadCase {
                    id,
                    name: format!("MV-Class{id}"),
                    vehicle: 1,
                    lanes: vec![1, 2],
                    min_lanes: 1,
                    max_lanes: 2,
                    scale: 1.0,
                    span: 0.0,
                    lane_factors: true,
                    surface_lanes: Vec::new(),
                    vehicle_class: Some(class),
                });
            }
            mv.lane_supports.push(LaneSupport {
                id: 1,
                name: "Pier 1".into(),
                lane: 1,
                node: 6,
                scope: LaneSupportScope::NegativeMoment,
                width: 2.0,
                span_ref: 40.0,
                coefficient: 0.5,
                min_factor: 0.75,
                apply: true,
            });
            mv.reaction_positions.push(ReactionPosition {
                id: 1,
                name: "Pier 1 reaction".into(),
                lane: 1,
                node: 6,
                angle_deg: 0.0,
                use_lane_heading: true,
            });
        })
        .unwrap();
        // Serde roundtrip of the new data classes.
        let js = serde_json::to_string(m.moving()).unwrap();
        assert_eq!(
            serde_json::from_str::<MovingLoadData>(&js).unwrap(),
            *m.moving()
        );
        assert!(js.contains("vehicle_classes") && js.contains("lane_supports"));
        let mut p = Project::empty();
        p.load_model("mvb".into(), m);
        p.solve().unwrap();
        let mv = p.analysis.as_ref().unwrap().moving.as_ref().unwrap();
        assert_eq!(mv.cases.len(), 4);
        let (lane, truck, class, weighted) =
            (&mv.cases[0], &mv.cases[1], &mv.cases[2], &mv.cases[3]);
        assert_eq!(class.class_name.as_deref(), Some("Class A"));
        assert_eq!(class.class_variants.len(), 2);
        assert!(class.governing_vehicle.is_some());
        // Envelope class = component-wise envelope of the two
        // single-vehicle cases (lane support reduction applied to
        // all of them alike, factor 0.975 at the pier ends).
        for mi in 0..lane.max.member_end_forces.len() {
            for k in 0..12 {
                let hi = lane.max.member_end_forces[mi][k].max(truck.max.member_end_forces[mi][k]);
                let lo = lane.min.member_end_forces[mi][k].min(truck.min.member_end_forces[mi][k]);
                assert!((class.max.member_end_forces[mi][k] - hi).abs() < 1e-6 * hi.abs().max(1.0));
                assert!((class.min.member_end_forces[mi][k] - lo).abs() < 1e-6 * lo.abs().max(1.0));
                let whi =
                    0.5 * (lane.max.member_end_forces[mi][k] + truck.max.member_end_forces[mi][k]);
                assert!(
                    (weighted.max.member_end_forces[mi][k] - whi).abs() < 1e-6 * whi.abs().max(1.0)
                );
            }
        }
        // Reduction rows: one per case, factor 1 − 0.5·2/40.
        assert_eq!(mv.reduction_rows.len(), 4);
        let row = &mv.reduction_rows[0];
        assert!((row.factor - 0.975).abs() < 1e-12, "factor {}", row.factor);
        assert!(row.applied);
        let (before, after) = (
            row.moment_min_before.unwrap(),
            row.moment_min_after.unwrap(),
        );
        assert!(before < 0.0 && (after - before * 0.975).abs() < 1e-6 * before.abs());
        assert!(mv.warnings.iter().any(|w| w.contains("lane support")));
        // Reaction by position: station rows, local = global for a
        // lane along +X; the pier reaction ordinate peaks at the
        // pier station (unit load on the pier → reaction ≈ 1
        // shared by the two lanes' eccentricity, here lane 1).
        assert!(!mv.reaction_rows.is_empty());
        // Unit load exactly on the pier: Fz ordinate = 1 (the
        // continuous-girder peak nearby exceeds 1, other supports
        // going negative — equilibrium ΣR = 1).
        let at_pier = mv
            .reaction_rows
            .iter()
            .find(|r| (r.s - 30.0).abs() < 1e-9)
            .unwrap();
        assert!(
            (at_pier.global[2] - 1.0).abs() < 1e-9,
            "Fz at pier {}",
            at_pier.global[2]
        );
        let peak = mv
            .reaction_rows
            .iter()
            .max_by(|a, b| a.global[2].total_cmp(&b.global[2]))
            .unwrap();
        assert!(peak.global[2] >= 1.0, "peak Fz {}", peak.global[2]);
        for r in &mv.reaction_rows {
            assert!((r.local[2] - r.global[2]).abs() < 1e-12);
            assert!(r.angle_deg.abs() < 1e-9);
        }
        // Optimization scan (line): loaded-lane counts 1 and 2,
        // values bracketed by the case envelope of the component.
        let comp = ResponseComponent::Reaction { node: 6, dof: 2 };
        let rows = mv
            .optimization_scan(1, Some(comp), None, "Reaction N6 Fz", true)
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].loaded_lanes, rows[1].loaded_lanes), (1, 2));
        assert!(rows[1].value >= rows[0].value - 1e-9);
        assert!(
            (rows[1].value - lane.max.reactions[6 * 6 + 2]).abs()
                < 1e-6 * rows[1].value.abs().max(1.0)
        );
        // Class scan combines the variants per lane count.
        let crows = mv
            .optimization_scan(3, Some(comp), None, "Reaction N6 Fz", true)
            .unwrap();
        assert_eq!(crows.len(), 2);
        assert!(crows[1].value >= rows[1].value - 1e-9);
        // Class tracer re-traces the governing variant: its value
        // equals the class envelope bound of the component.
        let tpl = p.analysis.as_ref().unwrap().cases[0].result.clone();
        let tr = mv.trace(3, comp, true, &tpl).unwrap();
        assert!((tr.value - class.max.reactions[6 * 6 + 2]).abs() < 1e-6 * tr.value.abs().max(1.0));
        // Validation: dangling class / support references rejected.
        let mut d = mv_case_data(&p);
        d.cases[2].vehicle_class = Some(99);
        let ids: Vec<u32> = (1..=20).collect();
        let nodes: Vec<u32> = (1..=21).collect();
        assert!(d.validate(&ids, &nodes, &[]).is_err());
        let mut d = mv_case_data(&p);
        d.lane_supports[0].lane = 99;
        assert!(d.validate(&ids, &nodes, &[]).is_err());
        // Delete cascade: removing the pier node drops the support
        // and the reaction position.
        let mut d = mv_case_data(&p);
        d.remove_node(6);
        assert!(d.lane_supports.is_empty() && d.reaction_positions.is_empty());
    }

    fn mv_case_data(p: &Project) -> MovingLoadData {
        p.model.as_ref().unwrap().moving().clone()
    }

    #[test]
    fn mvb_surface_class_and_lane_support_availability() {
        // Surface deck + envelope class (surface load + vehicle)
        // and a lane support whose pier components are NOT selected
        // channels: reduction must skip + count them, never
        // zero-fill, and the class envelope covers channels only.
        let mut m = mv_demo_deck();
        m.edit_loads(|l| {
            let mv = &mut l.moving;
            mv.vehicle_classes.push(VehicleClass {
                id: 1,
                name: "Deck class".into(),
                mode: VehicleClassMode::Envelope,
                entries: vec![
                    VehicleClassEntry {
                        vehicle: 1,
                        factor: 1.0,
                    },
                    VehicleClassEntry {
                        vehicle: 2,
                        factor: 1.0,
                    },
                ],
            });
            mv.cases.push(MovingLoadCase {
                id: 3,
                name: "MV-DeckClass".into(),
                vehicle: 1,
                lanes: Vec::new(),
                min_lanes: 1,
                max_lanes: 2,
                scale: 1.0,
                span: 0.0,
                lane_factors: true,
                surface_lanes: vec![1, 2],
                vehicle_class: Some(1),
            });
            // A line lane over the edge beams so the lane support
            // has a chain; its node is not a selected channel.
            let beams: Vec<u32> = mv
                .surface_channels
                .iter()
                .filter(|c| c.kind == ChannelKind::MemberForce)
                .map(|c| c.id)
                .collect();
            mv.lanes.push(TrafficLane {
                id: 9,
                name: "Edge".into(),
                members: beams,
                eccentricity: 0.0,
                width: 3.5,
                direction: LaneDirection::Both,
                subdivisions: 2,
            });
            mv.lane_supports.push(LaneSupport {
                id: 1,
                name: "Edge pier".into(),
                lane: 9,
                node: 2,
                scope: LaneSupportScope::Reaction,
                width: 1.0,
                span_ref: 20.0,
                coefficient: 0.5,
                min_factor: 0.75,
                apply: true,
            });
        })
        .unwrap();
        let mut p = Project::empty();
        p.load_model("mvb-deck".into(), m);
        p.solve().unwrap();
        let mv = p.analysis.as_ref().unwrap().moving.as_ref().unwrap();
        let class = mv.case(3).unwrap();
        assert!(class.surface);
        assert_eq!(class.channels.len(), 5);
        let avail = class.availability.as_ref().unwrap();
        assert_eq!(avail.available_count(), 5);
        // Class channel envelope = envelope of the two single cases.
        for (ci, ch) in class.channels.iter().enumerate() {
            let hi = mv.cases[0].channels[ci]
                .max
                .max(mv.cases[1].channels[ci].max);
            let lo = mv.cases[0].channels[ci]
                .min
                .min(mv.cases[1].channels[ci].min);
            assert!(
                (ch.max - hi).abs() < 1e-6 * hi.abs().max(1.0),
                "channel {ci} max"
            );
            assert!(
                (ch.min - lo).abs() < 1e-6 * lo.abs().max(1.0),
                "channel {ci} min"
            );
        }
        assert!(class.governing_vehicle.as_ref().unwrap().contains("max"));
        // Lane support on unselected reaction components: counted
        // unavailable in the warning; reduction row shows the
        // reaction as unavailable (None), not zero.
        assert!(
            mv.warnings.iter().any(|w| w.contains("unavailable")),
            "warnings: {:?}",
            mv.warnings
        );
        let row = mv.reduction_rows.iter().find(|r| r.case_id == 3).unwrap();
        assert!(row.reaction_min_before.is_none() && row.reaction_max_after.is_none());
        // Surface optimization scan over a selected channel; a
        // missing channel is refused, not zero-filled.
        let rows = mv
            .optimization_scan(3, None, Some(0), "Plate Mx", false)
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.surface));
        assert!(
            mv.optimization_scan(3, None, None, "Plate Mx", false)
                .is_err()
        );
        // Surface class tracer: governing variant re-solve value
        // equals the class channel bound.
        let tr = mv.trace_surface(3, 0, false).unwrap();
        assert!((tr.value - class.channels[0].min).abs() < 1e-6 * tr.value.abs().max(1.0));
    }

    #[test]
    fn x4b_negative_moving_scale_rejected_by_name() {
        // X4b #11: a negative case scale is illegal input (it would
        // swap max/min envelopes) and is rejected by name at edit
        // time and in validate(), not silently swapped.
        let mut m = p7_demo_bridge();
        let err = m
            .edit_loads(|l| l.moving.cases[0].scale = -2.0)
            .unwrap_err()
            .message();
        assert!(err.contains("MV-Lane") && err.contains("-2"), "{err}");
        assert_eq!(m.moving().cases[0].scale, 1.0, "edit must roll back");
        // Bypass path: data mutated directly still fails validate().
        let mut data = m.moving().clone();
        data.cases[0].scale = -2.0;
        let members: Vec<u32> = m.members().iter().map(|x| x.id.0).collect();
        let nodes: Vec<u32> = m.nodes().iter().map(|x| x.id.0).collect();
        let err = data.validate(&members, &nodes, &[]).unwrap_err();
        assert!(err.contains("MV-Lane") && err.contains("-2"), "{err}");
        // Zero scale stays legal (case contributes nothing).
        data.cases[0].scale = 0.0;
        assert!(data.validate(&members, &nodes, &[]).is_ok());
    }

    #[test]
    fn x4b_vehicle_class_shell_and_solid_not_first_variant_residual() {
        // X4b #12: class combination must combine shell at_nodes
        // (and solids) too — previously they kept variant 1's
        // values while the centroid was combined.
        use structural_analysis::{
            ShellPointResult, ShellResult, ShellStressResultants, SolidPointResult, SolidResult,
        };
        let shell = |centroid: f64, node: f64| ShellResult {
            nodes: vec![0, 1, 2, 3],
            local_axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            centroid: [0.0; 3],
            thickness: 0.2,
            warpage: 0.0,
            at_centroid: ShellPointResult::from_resultants(
                ShellStressResultants {
                    mx: centroid,
                    ..Default::default()
                },
                0.2,
            ),
            at_nodes: (0..4)
                .map(|_| {
                    ShellPointResult::from_resultants(
                        ShellStressResultants {
                            mx: node,
                            ..Default::default()
                        },
                        0.2,
                    )
                })
                .collect(),
        };
        let solid = |v: f64| SolidResult {
            nodes: vec![0, 1, 2, 3],
            kind: None,
            centroid: [0.0; 3],
            volume: 1.0,
            at_centroid: SolidPointResult {
                stress: [v, 0.0, 0.0, 0.0, 0.0, 0.0],
                ..Default::default()
            },
            at_nodes: vec![SolidPointResult::default(); 4],
        };
        let variant = |mx: f64, node_mx: f64, solid_v: f64| {
            let mut r = FrameAnalysisResult3D {
                displacements: vec![0.0; 6],
                reactions: vec![0.0; 6],
                shell_results: vec![shell(mx, node_mx)],
                solid_results: vec![solid(solid_v)],
                ..Default::default()
            };
            r.n_nodes = 1;
            MovingCaseResult {
                id: 3,
                name: "MV".into(),
                max: r.clone(),
                min: r,
                mu: 0.0,
                frequency: None,
                l0: 10.0,
                lane_load: None,
                longitudinal: 1.0,
                lane_idx: vec![],
                model: MovingLoadModel::Lane {
                    q: 0.0,
                    p: 0.0,
                    p_shear: 0.0,
                },
                min_lanes: 1,
                max_lanes: 1,
                factors: vec![1.0],
                multiplier: 1.0,
                surface: true,
                surface_lane_idx: vec![],
                channels: vec![],
                availability: None,
                warnings: vec![],
                surface_load: None,
                channel_components: vec![],
                class_name: None,
                governing_vehicle: None,
                class_variants: vec![],
                class_mode: None,
                pk_shear_reactions: true,
            }
        };
        let names = vec!["A".to_string(), "B".to_string()];
        // Envelope: max at_nodes from B, min from A; solids cleared.
        let class = VehicleClass {
            id: 1,
            name: "C".into(),
            mode: VehicleClassMode::Envelope,
            entries: vec![],
        };
        let out = combine_class_case(
            &class,
            &names,
            vec![variant(10.0, 1.0, 5.0), variant(20.0, 7.0, 9.0)],
        );
        assert_eq!(out.max.shell_results[0].at_centroid.resultants.mx, 20.0);
        assert_eq!(out.max.shell_results[0].at_nodes[0].resultants.mx, 7.0);
        assert_eq!(out.min.shell_results[0].at_nodes[0].resultants.mx, 1.0);
        assert!(out.max.solid_results.is_empty() && out.min.solid_results.is_empty());
        // Weighted sum: true superposition incl. at_nodes + solid.
        let class = VehicleClass {
            mode: VehicleClassMode::WeightedSum,
            ..class
        };
        let out = combine_class_case(
            &class,
            &names,
            vec![variant(10.0, 1.0, 5.0), variant(20.0, 7.0, 9.0)],
        );
        assert_eq!(out.max.shell_results[0].at_centroid.resultants.mx, 30.0);
        assert_eq!(out.max.shell_results[0].at_nodes[0].resultants.mx, 8.0);
        assert_eq!(out.max.solid_results[0].at_centroid.stress[0], 14.0);
        // Tracer weighted-sum add_results: same superposition.
        let a = variant(10.0, 1.0, 5.0).max;
        let b = variant(20.0, 7.0, 9.0).max;
        let sum = add_results(&a, &b);
        assert_eq!(sum.shell_results[0].at_nodes[0].resultants.mx, 8.0);
        assert_eq!(sum.solid_results[0].at_centroid.stress[0], 14.0);
    }
}
