//! Material/contact nonlinear analysis (nonlinear-deepening round):
//! concentrated plastic hinges with a softening backbone, compression-/
//! tension-only gap links with simplified friction, load / displacement /
//! cylindrical arc-length control and construction-stage carry-over,
//! wrapping `structural_analysis::nonlinear_frame` / `nonlinear_stages`.
//!
//! The load pattern is a whole static load case: its nodal loads plus the
//! equivalent nodal loads of its member loads (via
//! `FrameSolver3D::load_vector_global`, the same helper the pushover
//! gravity preload uses) are scaled by λ; an optional gravity case acts
//! in full as a constant preload.  Member loads therefore act only as
//! lumped equivalent nodal loads — their within-member distribution does
//! not interact with hinge formation (**partial**, warned at run time).
//!
//! Honest limits (partial): frame members only (shells/solids/links/
//! springs are not in the tangent), small-displacement stiffness (no
//! P-Δ/corotational update in this solver), total-deformation hinge
//! backbone (unloading retraces it; hysteresis laws are opt-in),
//! simplified Coulomb friction without slip history.  Backbone
//! defaults are partial (no verified FEMA 356 table); every value
//! is GUI-editable with reset.
//!
//! 0.20b nonlinear-history hardening (partial): opt-in unloading
//! -stiffness degradation for the bilinear hinge / plastic axial /
//! bilinear steel fibre / bilinear device laws (exponent per
//! library entry, default 0 = elastic unloading; Clough/Takeda
//! already degraded); P–M interaction for hinges (coupled
//! elliptical capacity scaling by default, check+warn or warned
//! off; fibre sections couple inherently); fibre state continuity
//! across steps/stages with named warnings on shape mismatch (no
//! silent virgin reset); energy-balance residual reported per run
//! with a GUI-editable warning threshold.
//!
//! NL named libraries (partial): [`HingePropertyDef`] hinge
//! properties referenced by assignments (`property`, empty =
//! global backbone, My override wins), [`InelasticMaterialDef`]
//! fibre material sets referenced by the fibre section
//! (`material_set`, empty = embedded parameters), and
//! [`PlasticMaterialDef`] bilinear axial plastic materials with
//! member assignment (P-M couples through the hinge capacity
//! scaling; fibre conflict refused).
//! Dangling/duplicate/illegal entries are refused by name
//! ([`NonlinearSettings::validate_libraries`]).

use serde::{Deserialize, Serialize};
use structural_analysis::{
    ConcreteParams, ControlMode, DeviceKind, DeviceLink, EigenOptions, EnergyBalance,
    FibreAssignment, FibreGeometry, FibreSection, FibreShape, FrameModel3D, FrameSolver3D, GapKind,
    GapLink, HingeAssignment, HingeBackbone, HingeState, HysteresisModel, HysteresisParams,
    MassInput, NonlinearOptions, NonlinearThOptions, NonlinearThResult, PlasticAssignment,
    PlasticModel, PmMode, PmStatus, SteelModel, SteelParams, ThExcitation, generate_section,
    hysteresis_loop, modal_analysis_with, moment_curvature, nonlinear_frame, nonlinear_stages,
    nonlinear_time_history, pm_interaction, rayleigh_from_freqs,
};

use crate::edit_model::{EditModel, LoadCaseId, MemberId, NodalLoadSpec, NodeId};
use nx_i18n::trf;

/// One explicitly assigned hinge (selected-members mode).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HingeAssignDef {
    pub member_id: u32,
    /// 0 = i end, 1 = j end.
    pub end: u8,
    /// Local bending axis: 1 = y, 2 = z.
    pub axis: u8,
    /// Yield-moment override M_y (kN·m); 0 = the backbone M_y.
    /// Priority (NL): the override wins over the named property's
    /// M_y (M_u scales with the ratio); with no override the
    /// property backbone applies as entered; with no property the
    /// global backbone applies (pre-NL behaviour).
    pub my_knm: f64,
    /// NL: named hinge property from
    /// [`NonlinearSettings::hinge_properties`]; empty = the
    /// global backbone (old files load unchanged).  A non-empty
    /// name that is not in the library is refused by name at run
    /// time, never silently replaced by the global backbone.
    pub property: String,
}

impl Default for HingeAssignDef {
    fn default() -> Self {
        Self {
            member_id: 0,
            end: 0,
            axis: 2,
            my_knm: 0.0,
            property: String::new(),
        }
    }
}

/// NL: one named inelastic-hinge property (Inelastic Hinge
/// Properties library entry).  GUI units; defaults are the
/// generic partial backbone values, every value editable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HingePropertyDef {
    pub name: String,
    /// Yield moment M_y (kN·m, > 0).
    pub my_knm: f64,
    /// Ultimate moment M_u (kN·m); 0 = 1.1·M_y, else >= M_y.
    pub mu_knm: f64,
    /// Yield rotation θy (rad, > 0).
    pub theta_y: f64,
    /// Ultimate rotation θu (rad, >= θy).
    pub theta_u: f64,
    /// Residual moment ratio of M_u in [0, 1] (1 = plateau).
    pub residual_ratio: f64,
}

impl Default for HingePropertyDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            my_knm: 100.0,
            mu_knm: 0.0,
            theta_y: 0.005,
            theta_u: 0.02,
            residual_ratio: 1.0,
        }
    }
}

impl HingePropertyDef {
    pub fn backbone(&self) -> HingeBackbone {
        let mu_knm = if self.mu_knm > 0.0 {
            self.mu_knm
        } else {
            1.1 * self.my_knm
        };
        HingeBackbone {
            my: self.my_knm * 1000.0,
            mu: mu_knm.max(self.my_knm) * 1000.0,
            theta_y: self.theta_y,
            theta_u: self.theta_u,
            residual_ratio: self.residual_ratio,
        }
    }
}

/// NL: one named inelastic-material set (Inelastic Material
/// library entry): the concrete + steel parameter set of the
/// fibre section, reusable by name.  Field names / units mirror
/// [`FibreSettings`] so a set applies onto it field by field;
/// geometry and assignment stay on the fibre settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InelasticMaterialDef {
    pub name: String,
    pub fck_mpa: f64,
    pub ec_gpa: f64,
    pub eps_c0: f64,
    pub eps_cu: f64,
    pub ft_mpa: f64,
    pub confinement: f64,
    pub concrete_residual: f64,
    pub tension_factor: f64,
    pub fy_mpa: f64,
    pub es_gpa: f64,
    pub hardening_ratio: f64,
    /// 0 bilinear kinematic, 1 Menegotto-Pinto.
    pub steel_model: u8,
    pub mp_r0: f64,
    pub mp_a1: f64,
    /// 0.20b bilinear steel unloading degradation exponent
    /// [0, 2]; 0 = elastic unloading (generic partial default).
    pub steel_unload_alpha: f64,
}

impl Default for InelasticMaterialDef {
    fn default() -> Self {
        let f = FibreSettings::default();
        Self {
            name: String::new(),
            fck_mpa: f.fck_mpa,
            ec_gpa: f.ec_gpa,
            eps_c0: f.eps_c0,
            eps_cu: f.eps_cu,
            ft_mpa: f.ft_mpa,
            confinement: f.confinement,
            concrete_residual: f.concrete_residual,
            tension_factor: f.tension_factor,
            fy_mpa: f.fy_mpa,
            es_gpa: f.es_gpa,
            hardening_ratio: f.hardening_ratio,
            steel_model: f.steel_model,
            mp_r0: f.mp_r0,
            mp_a1: f.mp_a1,
            steel_unload_alpha: f.steel_unload_alpha,
        }
    }
}

impl InelasticMaterialDef {
    /// Capture the material parameters of a fibre definition.
    pub fn from_fibre(name: &str, f: &FibreSettings) -> Self {
        Self {
            name: name.to_string(),
            fck_mpa: f.fck_mpa,
            ec_gpa: f.ec_gpa,
            eps_c0: f.eps_c0,
            eps_cu: f.eps_cu,
            ft_mpa: f.ft_mpa,
            confinement: f.confinement,
            concrete_residual: f.concrete_residual,
            tension_factor: f.tension_factor,
            fy_mpa: f.fy_mpa,
            es_gpa: f.es_gpa,
            hardening_ratio: f.hardening_ratio,
            steel_model: f.steel_model,
            mp_r0: f.mp_r0,
            mp_a1: f.mp_a1,
            steel_unload_alpha: f.steel_unload_alpha,
        }
    }
    /// Apply this set onto a fibre definition (material fields
    /// only; geometry / assignment / preview fields untouched).
    pub fn apply_to(&self, f: &mut FibreSettings) {
        f.fck_mpa = self.fck_mpa;
        f.ec_gpa = self.ec_gpa;
        f.eps_c0 = self.eps_c0;
        f.eps_cu = self.eps_cu;
        f.ft_mpa = self.ft_mpa;
        f.confinement = self.confinement;
        f.concrete_residual = self.concrete_residual;
        f.tension_factor = self.tension_factor;
        f.fy_mpa = self.fy_mpa;
        f.es_gpa = self.es_gpa;
        f.hardening_ratio = self.hardening_ratio;
        f.steel_model = self.steel_model;
        f.mp_r0 = self.mp_r0;
        f.mp_a1 = self.mp_a1;
        f.steel_unload_alpha = self.steel_unload_alpha;
    }
}

/// NL: one named plastic material (Plastic Material library
/// entry) plus its member assignment.  The solver replaces each
/// listed member's elastic axial stiffness with a bilinear axial
/// spring (Ny = fy·A, hardening tangent, elastic unloading with
/// residual plastic elongation; P-M couples via hinge scaling).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlasticMaterialDef {
    pub name: String,
    /// Yield strength fy (MPa, > 0).  Default 355 MPa is a
    /// generic partial value, GUI-editable.
    pub fy_mpa: f64,
    /// Post-yield tangent ratio Et/E in [0, 1).
    pub hardening_ratio: f64,
    /// Constitutive model: 0 = bilinear kinematic (only model).
    pub model: u8,
    /// 0.20b unloading-stiffness degradation exponent [0, 2];
    /// 0 = elastic unloading (generic partial default).
    pub unload_alpha: f64,
    /// Assigned member ids.
    pub member_ids: Vec<u32>,
}

impl Default for PlasticMaterialDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            fy_mpa: 355.0,
            hardening_ratio: 0.01,
            model: 0,
            unload_alpha: 0.0,
            member_ids: Vec::new(),
        }
    }
}

/// One gap link definition (node ids, GUI units).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GapDef {
    pub node_i: u32,
    pub node_j: u32,
    /// Closure direction (global, normalised by the solver): the
    /// direction in which `u_j − u_i` closes the gap.
    pub dir: [f64; 3],
    /// Axial stiffness k (kN/m).
    pub stiffness_kn_m: f64,
    /// Initial opening / slack (mm).
    pub gap_mm: f64,
    /// 0 = compression-only (contact), 1 = tension-only (slack tie).
    pub kind: u8,
    /// Friction coefficient μ (0 = frictionless, partial model).
    pub friction_mu: f64,
}

impl Default for GapDef {
    fn default() -> Self {
        Self {
            node_i: 0,
            node_j: 0,
            dir: [0.0, 0.0, 1.0],
            stiffness_kn_m: 100_000.0,
            gap_mm: 0.0,
            kind: 0,
            friction_mu: 0.0,
        }
    }
}

/// Fibre section definition + assignment (F2).  GUI units
/// (mm / MPa / GPa); defaults partial, every value editable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FibreSettings {
    /// 0 = off, 1 = all members, 2 = selected `member_ids`.
    pub assign_mode: u8,
    pub member_ids: Vec<u32>,
    /// 0 RC rectangle, 1 RC circle, 2 steel I, 3 steel box, 4 steel tube.
    pub shape: u8,
    /// Depth (local y) / diameter (mm).
    pub depth_mm: f64,
    /// Width (local z) (mm).
    pub width_mm: f64,
    /// Cover to rebar centroid (mm).
    pub cover_mm: f64,
    /// Flange / wall thickness (mm).
    pub flange_t_mm: f64,
    /// Web / side-wall thickness (mm).
    pub web_t_mm: f64,
    pub bar_dia_mm: f64,
    pub bars_layer: u32,
    pub bars_side: u32,
    pub bars_ring: u32,
    pub grid_y: u32,
    pub grid_z: u32,
    /// Gauss-Lobatto points per sub-element.
    pub ip_count: u32,
    /// Internal sub-elements per member.
    pub sub_elements: u32,
    // Concrete (partial defaults).
    pub fck_mpa: f64,
    pub ec_gpa: f64,
    pub eps_c0: f64,
    pub eps_cu: f64,
    pub ft_mpa: f64,
    /// Confinement factor K >= 1 (Mander-lite, partial).
    pub confinement: f64,
    pub concrete_residual: f64,
    pub tension_factor: f64,
    // Steel (partial defaults).
    pub fy_mpa: f64,
    pub es_gpa: f64,
    pub hardening_ratio: f64,
    /// 0 bilinear kinematic, 1 Menegotto-Pinto.
    pub steel_model: u8,
    pub mp_r0: f64,
    pub mp_a1: f64,
    /// 0.20b bilinear steel unloading degradation exponent
    /// [0, 2]; 0 = elastic unloading (generic partial default).
    pub steel_unload_alpha: f64,
    /// M-phi preview: axial force (kN, tension +), phi max (1/m),
    /// axis 1 = y / 2 = z.
    pub mphi_axial_kn: f64,
    pub mphi_phi_max: f64,
    pub mphi_axis: u8,
    /// NL: named inelastic-material set from
    /// [`NonlinearSettings::inelastic_materials`]; empty = the
    /// embedded parameters above (old files load unchanged).
    /// A non-empty dangling name is refused by name at run time.
    pub material_set: String,
}

impl Default for FibreSettings {
    fn default() -> Self {
        Self {
            assign_mode: 0,
            member_ids: Vec::new(),
            shape: 0,
            depth_mm: 600.0,
            width_mm: 300.0,
            cover_mm: 40.0,
            flange_t_mm: 16.0,
            web_t_mm: 10.0,
            bar_dia_mm: 20.0,
            bars_layer: 3,
            bars_side: 0,
            bars_ring: 8,
            grid_y: 20,
            grid_z: 6,
            ip_count: 5,
            sub_elements: 4,
            fck_mpa: 30.0,
            ec_gpa: 30.0,
            eps_c0: 0.002,
            eps_cu: 0.0035,
            ft_mpa: 2.0,
            confinement: 1.0,
            concrete_residual: 0.2,
            tension_factor: 10.0,
            fy_mpa: 400.0,
            es_gpa: 200.0,
            hardening_ratio: 0.01,
            steel_model: 0,
            mp_r0: 20.0,
            mp_a1: 0.0,
            steel_unload_alpha: 0.0,
            mphi_axial_kn: 0.0,
            mphi_phi_max: 0.06,
            mphi_axis: 2,
            material_set: String::new(),
        }
    }
}

impl FibreSettings {
    /// Build the fibre section (SI) from these settings.
    pub fn build_section(&self) -> Result<FibreSection, String> {
        let shape = match self.shape {
            1 => FibreShape::RcCircle,
            2 => FibreShape::SteelI,
            3 => FibreShape::SteelBox,
            4 => FibreShape::SteelTube,
            _ => FibreShape::RcRectangle,
        };
        let g = FibreGeometry {
            shape,
            depth: self.depth_mm / 1000.0,
            width: self.width_mm / 1000.0,
            cover: self.cover_mm / 1000.0,
            flange_t: self.flange_t_mm / 1000.0,
            web_t: self.web_t_mm / 1000.0,
            bar_dia: self.bar_dia_mm / 1000.0,
            bars_layer: self.bars_layer as usize,
            bars_side: self.bars_side as usize,
            bars_ring: self.bars_ring as usize,
            grid_y: self.grid_y.max(1) as usize,
            grid_z: self.grid_z.max(1) as usize,
        };
        let concrete = ConcreteParams {
            fck: self.fck_mpa * 1.0e6,
            ec: self.ec_gpa * 1.0e9,
            eps_c0: self.eps_c0,
            eps_cu: self.eps_cu,
            ft: self.ft_mpa * 1.0e6,
            confinement: self.confinement,
            residual_ratio: self.concrete_residual,
            tension_ultimate_factor: self.tension_factor,
        };
        let steel = SteelParams {
            fy: self.fy_mpa * 1.0e6,
            es: self.es_gpa * 1.0e9,
            hardening_ratio: self.hardening_ratio,
            model: if self.steel_model == 1 {
                SteelModel::MenegottoPinto
            } else {
                SteelModel::BilinearKinematic
            },
            mp_r0: self.mp_r0,
            mp_a1: self.mp_a1,
            unload_alpha: self.steel_unload_alpha,
        };
        generate_section(&g, concrete, steel).map_err(|e| format!("{e}"))
    }
}

/// Hinge hysteresis settings (F2; defaults partial).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HysteresisSettings {
    /// 0 backbone, 1 bilinear kinematic, 2 Clough, 3 Takeda.
    pub model: u8,
    /// Unloading stiffness degradation exponent alpha.
    pub alpha: f64,
    /// Takeda pinching point ratios.
    pub pinch_theta: f64,
    pub pinch_moment: f64,
    /// Preview loop amplitude as a multiple of theta_y.
    pub loop_amplitude_ratio: f64,
    /// 0.20b bilinear-kinematic unloading degradation exponent
    /// [0, 2]; 0 = elastic unloading (generic partial default).
    /// Clough/Takeda keep using `alpha`.
    pub unload_alpha: f64,
}

impl Default for HysteresisSettings {
    fn default() -> Self {
        Self {
            model: 0,
            alpha: 0.4,
            pinch_theta: 0.5,
            pinch_moment: 0.25,
            loop_amplitude_ratio: 4.0,
            unload_alpha: 0.0,
        }
    }
}

impl HysteresisSettings {
    pub fn params(&self) -> HysteresisParams {
        HysteresisParams {
            model: match self.model {
                1 => HysteresisModel::BilinearKinematic,
                2 => HysteresisModel::Clough,
                3 => HysteresisModel::Takeda,
                _ => HysteresisModel::Backbone,
            },
            alpha: self.alpha,
            pinch_theta: self.pinch_theta,
            pinch_moment: self.pinch_moment,
            unload_alpha: self.unload_alpha,
        }
    }
}

/// Nonlinear settings (persisted in `LoadsData::nonlinear`).
/// Backbone defaults are partial; every value is GUI-editable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NonlinearSettings {
    /// 0 = load control, 1 = displacement control, 2 = arc-length.
    pub control: u8,
    /// Pattern load case id (u32::MAX = first case), scaled by λ.
    pub pattern_case: u32,
    /// Gravity preload case id (u32::MAX = none), applied in full.
    pub gravity_case: u32,
    /// Control node id (0 = highest node).
    pub control_node: u32,
    /// Control direction 0/1/2 = X/Y/Z.
    pub control_dir: u8,
    /// Target control displacement (m; displacement/arc-length control).
    pub target_disp: f64,
    /// Target load factor λ (load control).
    pub target_lambda: f64,
    pub steps: u32,
    pub max_iterations: u32,
    pub tolerance: f64,
    /// Arc-length ψ scale (0 = automatic).
    pub arc_length_scale: f64,
    /// Default hinge backbone: M_y (kN·m).
    pub my_knm: f64,
    /// M_u (kN·m); 0 = 1.1·M_y.
    pub mu_knm: f64,
    pub theta_y: f64,
    pub theta_u: f64,
    /// Residual moment after softening, as a ratio of M_u (1 = plateau).
    pub residual_ratio: f64,
    /// 0 = hinges at all member ends (both bending axes, released ends
    /// skipped), 1 = only the explicit `assignments`.
    pub hinge_mode: u8,
    pub assignments: Vec<HingeAssignDef>,
    pub gaps: Vec<GapDef>,
    /// Run `stage_cases` sequentially with state carry-over (partial:
    /// pattern/gravity are stage totals, λ is the factor on each new
    /// stage's pattern — see `nonlinear_stages`).
    pub stage_mode: bool,
    pub stage_cases: Vec<u32>,
    /// Fibre section definition + assignment (F2).
    pub fibre: FibreSettings,
    /// Hinge hysteresis law (F2).
    pub hysteresis: HysteresisSettings,
    /// F4: include seismic isolation/damping devices as nonlinear
    /// links (two horizontal directions; vertical/rotational
    /// equivalent springs stay linear-model only, partial).
    pub use_devices: bool,
    /// F4 nonlinear time history: adaptive sub-step depth.
    pub th_substep_depth: u32,
    /// PP2b hysteresis recording cap (points per hinge / device /
    /// fibre series; 0 = off).  Default 10 000.
    #[serde(default = "default_th_history_max_points")]
    pub th_history_max_points: u32,
    /// NL: named inelastic-hinge property library.
    pub hinge_properties: Vec<HingePropertyDef>,
    /// NL: named inelastic-material (fibre parameter) library.
    pub inelastic_materials: Vec<InelasticMaterialDef>,
    /// NL: named plastic-material library with member assignment.
    pub plastic_materials: Vec<PlasticMaterialDef>,
    /// 0.20b P-M interaction mode: 0 = check + warn,
    /// 1 = coupled capacity scaling (default), 2 = off (warned
    /// every run).  Elliptical surface, generic partial caliber.
    pub pm_mode: u8,
    /// 0.20b P-M reference axial yield stress (MPa) for hinge
    /// members without a plastic material (N_ref = fy_ref*A);
    /// plastic members use their material fy.  Default 355 MPa
    /// is a generic partial value, GUI-editable.
    pub pm_reference_fy_mpa: f64,
    /// 0.20b check-mode P-M utilization warning threshold.
    pub pm_warn_ratio: f64,
    /// 0.20b coupled-mode capacity-factor floor in (0, 1].
    pub pm_min_factor: f64,
    /// 0.20b energy-balance residual-ratio warning threshold
    /// (generic partial default 0.01).
    pub energy_residual_threshold: f64,
}

fn default_th_history_max_points() -> u32 {
    10_000
}

impl Default for NonlinearSettings {
    fn default() -> Self {
        Self {
            control: 1,
            pattern_case: u32::MAX,
            gravity_case: u32::MAX,
            control_node: 0,
            control_dir: 0,
            target_disp: 0.15,
            target_lambda: 1.0,
            steps: 50,
            max_iterations: 50,
            tolerance: 1.0e-8,
            arc_length_scale: 0.0,
            my_knm: 100.0,
            mu_knm: 0.0,
            theta_y: 0.005,
            theta_u: 0.02,
            residual_ratio: 1.0,
            hinge_mode: 0,
            assignments: Vec::new(),
            gaps: Vec::new(),
            stage_mode: false,
            stage_cases: Vec::new(),
            fibre: FibreSettings::default(),
            hysteresis: HysteresisSettings::default(),
            use_devices: true,
            th_substep_depth: 5,
            th_history_max_points: 10_000,
            hinge_properties: Vec::new(),
            inelastic_materials: Vec::new(),
            plastic_materials: Vec::new(),
            pm_mode: 1,
            pm_reference_fy_mpa: 355.0,
            pm_warn_ratio: 1.0,
            pm_min_factor: 0.05,
            energy_residual_threshold: 0.01,
        }
    }
}

impl NonlinearSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    /// NL: validate the three named libraries and every
    /// reference into them.  Empty names, duplicate names,
    /// illegal parameters and dangling references are refused
    /// by name (class + entry + fix hint) — never silently
    /// replaced by a default.  Called at the start of every
    /// nonlinear build (static, stages, time history, fibre
    /// preview / pushover through their own entries).
    pub fn validate_libraries(&self) -> Result<(), String> {
        // 0.20b scalar settings: illegal values refuse by name
        // (class + value + fix hint), never clamp silently.
        if self.pm_mode > 2
            || !(self.pm_reference_fy_mpa > 0.0)
            || !self.pm_reference_fy_mpa.is_finite()
            || !(self.pm_warn_ratio > 0.0)
            || !self.pm_warn_ratio.is_finite()
            || !(self.pm_min_factor > 0.0 && self.pm_min_factor <= 1.0)
            || !self.pm_min_factor.is_finite()
            || !(self.energy_residual_threshold >= 0.0)
            || !self.energy_residual_threshold.is_finite()
        {
            return Err(trf!(
                "nonlinear P-M/energy settings illegal (pm_mode {} must be 0 check / 1 coupled / 2 off; reference fy {} MPa > 0; warn ratio {} > 0; min factor {} in (0, 1]; energy threshold {} >= 0) — fix them in the Nonlinear dialog",
                "非线性 P-M/能量设置非法（pm_mode {} 须为 0 校核 / 1 耦合 / 2 关闭；参考 fy {} MPa > 0；警告比 {} > 0；最小系数 {} 在 (0, 1]；能量阈值 {} >= 0）——请在非线性对话框中修正",
                self.pm_mode,
                self.pm_reference_fy_mpa,
                self.pm_warn_ratio,
                self.pm_min_factor,
                self.energy_residual_threshold
            ));
        }
        if !(0.0..=2.0).contains(&self.hysteresis.alpha)
            || !(0.0..=2.0).contains(&self.hysteresis.unload_alpha)
            || !(0.0..=1.0).contains(&self.hysteresis.pinch_theta)
            || !(0.0..=1.0).contains(&self.hysteresis.pinch_moment)
            || !self.hysteresis.alpha.is_finite()
            || !self.hysteresis.unload_alpha.is_finite()
        {
            return Err(trf!(
                "hinge hysteresis settings illegal (alpha {} and unload_alpha {} in [0, 2]; pinching ratios {}/{} in [0, 1]) — fix them in the Nonlinear dialog",
                "铰滞回设置非法（alpha {} 与 unload_alpha {} 在 [0, 2]；捏拢比 {}/{} 在 [0, 1]）——请在非线性对话框中修正",
                self.hysteresis.alpha,
                self.hysteresis.unload_alpha,
                self.hysteresis.pinch_theta,
                self.hysteresis.pinch_moment
            ));
        }
        if !(0.0..=2.0).contains(&self.fibre.steel_unload_alpha)
            || !self.fibre.steel_unload_alpha.is_finite()
        {
            return Err(trf!(
                "fibre steel unloading degradation exponent {} must be in [0, 2] — fix it in the Fibre Section dialog",
                "纤维钢卸载退化指数 {} 须在 [0, 2]——请在纤维截面对话框中修正",
                self.fibre.steel_unload_alpha
            ));
        }
        fn check_names<'a>(
            kind_en: &str,
            kind_zh: &str,
            names: impl Iterator<Item = &'a str>,
        ) -> Result<(), String> {
            let mut seen: Vec<&str> = Vec::new();
            for name in names {
                if name.trim().is_empty() {
                    return Err(trf!(
                        "{kind_en} library: an entry has an empty name — give every entry a unique name in the Nonlinear dialog",
                        "{kind_zh}库：有条目名称为空——请在非线性对话框中为每个条目填写唯一名称"
                    ));
                }
                if seen.contains(&name) {
                    return Err(trf!(
                        "{kind_en} library: duplicate name '{name}' — rename one of the entries in the Nonlinear dialog",
                        "{kind_zh}库：名称“{name}”重复——请在非线性对话框中改名其中一条"
                    ));
                }
                seen.push(name);
            }
            Ok(())
        }
        check_names(
            "inelastic hinge property",
            "非弹性铰特性",
            self.hinge_properties.iter().map(|h| h.name.as_str()),
        )?;
        for h in &self.hinge_properties {
            let ok = [h.my_knm, h.mu_knm, h.theta_y, h.theta_u, h.residual_ratio]
                .iter()
                .all(|v| v.is_finite())
                && h.my_knm > 0.0
                && (h.mu_knm == 0.0 || h.mu_knm >= h.my_knm)
                && h.theta_y > 0.0
                && h.theta_u >= h.theta_y
                && (0.0..=1.0).contains(&h.residual_ratio);
            if !ok {
                return Err(trf!(
                    "inelastic hinge property '{}': need My > 0, Mu = 0 (=1.1My) or Mu >= My, 0 < theta_y <= theta_u, residual ratio in [0, 1] (got My={}, Mu={}, theta_y={}, theta_u={}, residual={}) — fix the entry in the Nonlinear dialog",
                    "非弹性铰特性“{}”：需 My > 0、Mu = 0（=1.1My）或 Mu >= My、0 < θy <= θu、残余比在 [0, 1]（当前 My={}，Mu={}，θy={}，θu={}，残余比={}）——请在非线性对话框中修正该条目",
                    h.name,
                    h.my_knm,
                    h.mu_knm,
                    h.theta_y,
                    h.theta_u,
                    h.residual_ratio
                ));
            }
        }
        for a in &self.assignments {
            if !a.property.is_empty() && !self.hinge_properties.iter().any(|h| h.name == a.property)
            {
                return Err(trf!(
                    "hinge assignment (member {} end {} axis {}) references inelastic hinge property '{}', which is not in the library — add it in the Nonlinear dialog or clear the reference (refusing to silently use the global backbone)",
                    "铰指定（单元 {} 端 {} 轴 {}）引用了非弹性铰特性“{}”，但库中没有该条目——请在非线性对话框中添加，或清除引用（拒绝静默改用全局骨架）",
                    a.member_id,
                    a.end,
                    a.axis,
                    a.property
                ));
            }
            if a.my_knm < 0.0 || !a.my_knm.is_finite() {
                return Err(trf!(
                    "hinge assignment (member {} end {} axis {}): My override must be >= 0 (0 = backbone My), got {} — fix the assignment",
                    "铰指定（单元 {} 端 {} 轴 {}）：My 覆盖值须 >= 0（0 = 骨架 My），当前 {}——请修正指定",
                    a.member_id,
                    a.end,
                    a.axis,
                    a.my_knm
                ));
            }
        }
        check_names(
            "inelastic material",
            "非弹性材料",
            self.inelastic_materials.iter().map(|m| m.name.as_str()),
        )?;
        for m in &self.inelastic_materials {
            let concrete = ConcreteParams {
                fck: m.fck_mpa * 1.0e6,
                ec: m.ec_gpa * 1.0e9,
                eps_c0: m.eps_c0,
                eps_cu: m.eps_cu,
                ft: m.ft_mpa * 1.0e6,
                confinement: m.confinement,
                residual_ratio: m.concrete_residual,
                tension_ultimate_factor: m.tension_factor,
            };
            let steel = SteelParams {
                fy: m.fy_mpa * 1.0e6,
                es: m.es_gpa * 1.0e9,
                hardening_ratio: m.hardening_ratio,
                model: if m.steel_model == 1 {
                    SteelModel::MenegottoPinto
                } else {
                    SteelModel::BilinearKinematic
                },
                mp_r0: m.mp_r0,
                mp_a1: m.mp_a1,
                unload_alpha: m.steel_unload_alpha,
            };
            if m.steel_model > 1 || concrete.validate().is_err() || steel.validate().is_err() {
                return Err(trf!(
                    "inelastic material '{}': illegal concrete/steel parameters (need fck/Ec/eps_c0 > 0, eps_cu >= eps_c0, ft >= 0, confinement >= 1, residual in [0, 1], tension factor >= 1; steel fy/Es > 0, hardening in [0, 1), model 0/1, mp_r0 > 0, mp_a1 >= 0) — fix the entry in the Nonlinear dialog",
                    "非弹性材料“{}”：混凝土/钢筋参数非法（需 fck/Ec/eps_c0 > 0、eps_cu >= eps_c0、ft >= 0、约束系数 >= 1、残余比在 [0, 1]、受拉系数 >= 1；钢筋 fy/Es > 0、硬化比在 [0, 1)、模型 0/1、mp_r0 > 0、mp_a1 >= 0）——请在非线性对话框中修正该条目",
                    m.name
                ));
            }
        }
        if !self.fibre.material_set.is_empty()
            && !self
                .inelastic_materials
                .iter()
                .any(|m| m.name == self.fibre.material_set)
        {
            return Err(trf!(
                "fibre section references inelastic material '{}', which is not in the library — add it in the Nonlinear dialog or clear the reference (refusing to silently use the embedded parameters)",
                "纤维截面引用了非弹性材料“{}”，但库中没有该条目——请在非线性对话框中添加，或清除引用（拒绝静默改用内嵌参数）",
                self.fibre.material_set
            ));
        }
        check_names(
            "plastic material",
            "塑性材料",
            self.plastic_materials.iter().map(|m| m.name.as_str()),
        )?;
        let mut plastic_members: Vec<(u32, &str)> = Vec::new();
        for m in &self.plastic_materials {
            if !(m.fy_mpa > 0.0) || !m.fy_mpa.is_finite() {
                return Err(trf!(
                    "plastic material '{}': fy must be > 0 MPa, got {} — fix the entry in the Nonlinear dialog",
                    "塑性材料“{}”：fy 须 > 0 MPa，当前 {}——请在非线性对话框中修正该条目",
                    m.name,
                    m.fy_mpa
                ));
            }
            if !(0.0..1.0).contains(&m.hardening_ratio) || !m.hardening_ratio.is_finite() {
                return Err(trf!(
                    "plastic material '{}': hardening ratio must be in [0, 1), got {} — fix the entry in the Nonlinear dialog",
                    "塑性材料“{}”：硬化比须在 [0, 1)，当前 {}——请在非线性对话框中修正该条目",
                    m.name,
                    m.hardening_ratio
                ));
            }
            if !(0.0..=2.0).contains(&m.unload_alpha) || !m.unload_alpha.is_finite() {
                return Err(trf!(
                    "plastic material '{}': unloading degradation exponent must be in [0, 2], got {} — fix the entry in the Nonlinear dialog",
                    "塑性材料“{}”：卸载退化指数须在 [0, 2]，当前 {}——请在非线性对话框中修正该条目",
                    m.name,
                    m.unload_alpha
                ));
            }
            if m.model != 0 {
                return Err(trf!(
                    "plastic material '{}': model {} is not supported (0 = bilinear kinematic only, partial) — set the model to bilinear",
                    "塑性材料“{}”：模型 {} 不支持（仅 0 = 双线性随动硬化，partial）——请将模型设为双线性",
                    m.name,
                    m.model
                ));
            }
            for &id in &m.member_ids {
                if let Some((_, other)) = plastic_members.iter().find(|(mid, _)| *mid == id) {
                    return Err(trf!(
                        "plastic material: member {} is assigned to both '{}' and '{}' — keep one plastic material per member",
                        "塑性材料：单元 {} 同时指定给“{}”和“{}”——每单元保留一种塑性材料",
                        id,
                        other,
                        m.name
                    ));
                }
                plastic_members.push((id, m.name.as_str()));
            }
        }
        Ok(())
    }

    /// Backbone of one hinge assignment (NL priority: My
    /// override > named property > global backbone; Mu scales
    /// with an override).  Dangling property = named error.
    pub(crate) fn backbone_for_assignment(
        &self,
        a: &HingeAssignDef,
    ) -> Result<HingeBackbone, String> {
        if a.property.is_empty() {
            let my = if a.my_knm > 0.0 {
                a.my_knm
            } else {
                self.my_knm
            };
            return Ok(self.backbone(my));
        }
        let prop = self
            .hinge_properties
            .iter()
            .find(|h| h.name == a.property)
            .ok_or_else(|| {
                trf!(
                    "hinge assignment (member {} end {} axis {}) references inelastic hinge property '{}', which is not in the library — add it in the Nonlinear dialog or clear the reference",
                    "铰指定（单元 {} 端 {} 轴 {}）引用了非弹性铰特性“{}”，但库中没有该条目——请在非线性对话框中添加，或清除引用",
                    a.member_id,
                    a.end,
                    a.axis,
                    a.property
                )
            })?;
        let mut bb = prop.backbone();
        if a.my_knm > 0.0 {
            let ratio = a.my_knm / prop.my_knm;
            bb.my = a.my_knm * 1000.0;
            bb.mu = (bb.mu * ratio).max(bb.my);
        }
        Ok(bb)
    }

    /// Fibre settings with the named inelastic-material set
    /// applied (NL); empty reference = embedded parameters.
    pub fn effective_fibre(&self) -> Result<FibreSettings, String> {
        let mut f = self.fibre.clone();
        if !f.material_set.is_empty() {
            let set = self
                .inelastic_materials
                .iter()
                .find(|m| m.name == f.material_set)
                .ok_or_else(|| {
                    trf!(
                        "fibre section references inelastic material '{}', which is not in the library — add it in the Nonlinear dialog or clear the reference",
                        "纤维截面引用了非弹性材料“{}”，但库中没有该条目——请在非线性对话框中添加，或清除引用",
                        f.material_set
                    )
                })?;
            set.apply_to(&mut f);
        }
        Ok(f)
    }

    /// Backbone for a hinge whose M_y is `my_knm` (kN·m).
    pub(crate) fn backbone(&self, my_knm: f64) -> HingeBackbone {
        let mu_knm = if self.mu_knm > 0.0 {
            // Scale the entered M_u with the M_y override ratio.
            self.mu_knm * my_knm / self.my_knm.max(1e-12)
        } else {
            1.1 * my_knm
        };
        HingeBackbone {
            my: my_knm * 1000.0,
            mu: mu_knm.max(my_knm) * 1000.0,
            theta_y: self.theta_y,
            theta_u: self.theta_u,
            residual_ratio: self.residual_ratio,
        }
    }
}

/// Per-hinge result row (model ids, GUI units).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NonlinearHingeRow {
    pub member_id: u32,
    pub end: usize,
    pub axis: usize,
    pub theta: f64,
    pub moment_knm: f64,
    /// "elastic" / "yielded" / "ultimate" / "residual".
    /// (Owned since EXT1 so the row round-trips through `.aps`.)
    pub state: String,
    /// Dissipated hysteresis energy (J; F2).
    pub dissipated_j: f64,
    /// 0.20b P-M: member axial force at the final point (kN).
    #[serde(default)]
    pub axial_kn: f64,
    /// 0.20b P-M interaction utilization at the final point.
    #[serde(default)]
    pub pm_utilization: f64,
    /// 0.20b coupled capacity factor (1 in check/off mode).
    #[serde(default = "default_one_f64")]
    pub pm_factor: f64,
}

fn default_one_f64() -> f64 {
    1.0
}

/// Per-fibre-element result row (model ids, GUI units; F2).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NonlinearFibreRow {
    pub member_id: u32,
    pub max_curvature: f64,
    pub max_moment_knm: f64,
    pub axial_kn: f64,
    pub yielded_fibres: usize,
    pub total_fibres: usize,
}

/// Per-gap result row (model ids, GUI units).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NonlinearGapRow {
    pub node_i: u32,
    pub node_j: u32,
    /// 0 = compression-only, 1 = tension-only.
    pub kind: u8,
    pub active: bool,
    pub force_kn: f64,
    pub closure_mm: f64,
    pub friction_kn: f64,
}

/// Per-device-link result row (F4; two rows per seismic device,
/// global X and Y).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NonlinearDeviceRow {
    pub device_id: u32,
    /// 0 = global X, 1 = global Y.
    pub dir: usize,
    pub deform_mm: f64,
    pub force_kn: f64,
    pub peak_deform_mm: f64,
    pub peak_force_kn: f64,
    pub dissipated_j: f64,
}

/// Per-plastic-member result row (NL; model ids, GUI units).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NonlinearPlasticRow {
    pub member_id: u32,
    pub material: String,
    pub axial_kn: f64,
    pub elongation_mm: f64,
    pub plastic_elongation_mm: f64,
    pub yield_kn: f64,
    pub yielded: bool,
    pub dissipated_j: f64,
}

/// One construction stage's headline numbers (stage mode).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NonlinearStageRow {
    pub case_name: String,
    pub final_lambda: f64,
    pub final_disp: f64,
    pub converged_steps: usize,
    pub mechanism: bool,
}

/// Output bundle of one nonlinear run (job payload / GUI state).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NonlinearOutput {
    /// Settings the run used (report export).
    pub settings: NonlinearSettings,
    /// (control displacement m, λ) curve, stages concatenated.
    pub curve: Vec<[f64; 2]>,
    pub peak_lambda: f64,
    pub peak_disp: f64,
    pub final_lambda: f64,
    pub final_disp: f64,
    pub converged_steps: usize,
    pub iterations_total: usize,
    pub gap_switches: usize,
    /// Stopped before the target (mechanism / Newton failure).
    pub mechanism: bool,
    pub hinges: Vec<NonlinearHingeRow>,
    pub gaps: Vec<NonlinearGapRow>,
    /// Fibre element status (F2; empty when fibre is off).
    pub fibres: Vec<NonlinearFibreRow>,
    /// Device link status (F4).
    pub devices: Vec<NonlinearDeviceRow>,
    /// Plastic axial member status (NL; empty when none assigned).
    #[serde(default)]
    pub plastics: Vec<NonlinearPlasticRow>,
    pub stages: Vec<NonlinearStageRow>,
    /// 0.20b P-M headline (maximum utilization over the run;
    /// stage mode: maximum over stages).
    #[serde(default)]
    pub pm_status: PmStatus,
    /// 0.20b energy balance (stage mode: works/deltas summed,
    /// ratio recomputed).
    #[serde(default)]
    pub energy: EnergyBalance,
    pub warnings: Vec<String>,
    /// Final full displacement vector (global DOF order).
    pub final_displacements: Vec<f64>,
}

impl NonlinearOutput {
    pub fn summary(&self) -> String {
        let yielded = self.hinges.iter().filter(|h| h.state != "elastic").count();
        if !self.fibres.is_empty() {
            let fy: usize = self.fibres.iter().map(|f| f.yielded_fibres).sum();
            let ft: usize = self.fibres.iter().map(|f| f.total_fibres).sum();
            return trf!(
                "Nonlinear (fibre): {} fibre elements ({}/{} fibres yielded), peak λ = {:.3} at {:.3} m, final λ = {:.3}{}",
                "非线性（纤维）：{} 个纤维单元（{}/{} 根纤维屈服），峰值 λ = {:.3}（位移 {:.3} m），最终 λ = {:.3}{}",
                self.fibres.len(),
                fy,
                ft,
                self.peak_lambda,
                self.peak_disp,
                self.final_lambda,
                if self.mechanism {
                    trf!(" (stopped: mechanism)", "（已停止：机构）")
                } else {
                    String::new()
                }
            );
        }
        trf!(
            "Nonlinear: {} hinges ({} yielded), peak λ = {:.3} at {:.3} m, final λ = {:.3}{}",
            "非线性：{} 个铰（{} 个屈服），峰值 λ = {:.3}（位移 {:.3} m），最终 λ = {:.3}{}",
            self.hinges.len(),
            yielded,
            self.peak_lambda,
            self.peak_disp,
            self.final_lambda,
            if self.mechanism {
                trf!(" (stopped: mechanism)", "（已停止：机构）")
            } else {
                String::new()
            }
        )
    }
}

fn highest_node(model: &EditModel) -> Option<usize> {
    model
        .nodes()
        .iter()
        .enumerate()
        .max_by(|a, b| {
            a.1.z
                .partial_cmp(&b.1.z)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)
}

/// Load vector of one case (nodal + equivalent nodal member loads).
fn case_load_vector(model: &EditModel, case: LoadCaseId) -> Result<Vec<f64>, String> {
    let frame = model
        .to_frame_model_increment_for_case(case)
        .map_err(|e| e.message())?;
    Ok(FrameSolver3D::from_model(&frame)
        .map_err(|e| format!("{e}"))?
        .load_vector_global())
}

/// Run the nonlinear analysis from the stored settings.
pub fn run_nonlinear(model: &EditModel) -> Result<NonlinearOutput, String> {
    run_nonlinear_settings(model, &model.loads().nonlinear.clone())
}

struct BuiltNonlinear {
    frame: FrameModel3D,
    base: NonlinearOptions,
    hinge_ids: Vec<u32>,
    gap_defs: Vec<GapDef>,
    fibre_ids: Vec<u32>,
    /// (member id, plastic material name) per plastic assignment.
    plastic_ids: Vec<(u32, String)>,
    device_meta: Vec<(u32, usize)>,
    warnings: Vec<String>,
    pattern_case: LoadCaseId,
}

/// X4c: resolve a stored load-case id for `role` ("pattern" /
/// "gravity" / "stage").  The `u32::MAX` sentinel means "not
/// set" (`None` — the caller substitutes the first case or no
/// preload); any other id that no longer exists is a dangling
/// reference (the case was deleted after being picked) and is
/// refused by name instead of silently falling back to the
/// first case / no gravity, which changed the analysis
/// without a trace.
fn resolve_case(
    model: &EditModel,
    id: u32,
    role: &str,
    role_zh: &str,
) -> Result<Option<LoadCaseId>, String> {
    if id == u32::MAX {
        return Ok(None);
    }
    model.load_case(LoadCaseId(id)).map(|c| Some(c.id)).ok_or_else(|| {
        trf!(
            "nonlinear {role} load case {id} not found — it was deleted after being selected; pick an existing case in the Nonlinear dialog (refusing to silently substitute another case)",
            "非线性{role_zh}工况 {id} 未找到——它在被选定后已被删除；请在非线性对话框中改选现有工况（拒绝静默替换为其他工况）"
        )
    })
}

/// X4c: the run-level mechanism flag over the stage results:
/// `true` when **any** stage stopped as a mechanism (the old
/// code reported only the last stage, so an intermediate
/// mechanism followed by a converging stage read as clean),
/// plus the name of the first mechanism stage for the
/// warning.  `names` is empty outside stage mode.
fn mechanism_summary(mechanisms: &[bool], names: &[String]) -> (bool, Option<String>) {
    let first = mechanisms.iter().position(|m| *m);
    (first.is_some(), first.and_then(|i| names.get(i).cloned()))
}

fn build_nonlinear(model: &EditModel, s: &NonlinearSettings) -> Result<BuiltNonlinear, String> {
    // NL: named-library validation first (dangling / duplicate /
    // illegal entries refuse by name before any solver work).
    s.validate_libraries()?;
    // CSb Boundary Change: a nonlinear assignment governs
    // (boundary-changed clone; load-case assignments are not
    // composed on top — hinge skipping then follows the
    // switched releases).  Without one the original model —
    // and its pattern case's assignment / PostCS baseline —
    // applies as before.  A time-history clone arriving here
    // has its assignments cleared, so it is not re-filtered.
    let (bc_model, bc_plan) = model.boundary_change_analysis_model("nonlinear")?;
    let mut warnings: Vec<String> = bc_plan.warnings.clone();
    let model = bc_model.as_ref().unwrap_or(model);
    // IFa: material/geometric nonlinear path does not follow the
    // geometric initial force — warn, never silently ignore.
    if let Some(w) = model
        .loads()
        .initial_forces
        .not_followed_warning("material nonlinear analysis", "材料非线性分析")
    {
        warnings.push(w);
    }
    let first_case = model
        .load_cases()
        .first()
        .ok_or_else(|| trf!("no load case", "没有荷载工况"))?
        .id;
    let pattern_case =
        resolve_case(model, s.pattern_case, "pattern", "模式")?.unwrap_or(first_case);
    let frame = model
        .to_frame_model_increment_for_case(pattern_case)
        .map_err(|e| e.message())?;
    let gravity = match resolve_case(model, s.gravity_case, "gravity", "重力")? {
        Some(g) => case_load_vector(model, g)?,
        None => Vec::new(),
    };

    // 0.20b P-M reference stress per member id: plastic material
    // fy wins, else the settings reference fy.
    let pm_stress_for = |member_id: u32| -> f64 {
        s.plastic_materials
            .iter()
            .find(|def| def.member_ids.contains(&member_id))
            .map(|def| def.fy_mpa * 1.0e6)
            .unwrap_or(s.pm_reference_fy_mpa * 1.0e6)
    };
    // Hinges.
    let mut hinges: Vec<HingeAssignment> = Vec::new();
    let mut hinge_ids: Vec<u32> = Vec::new();
    if s.hinge_mode == 0 {
        let mut skipped = 0usize;
        for (mi, m) in model.members().iter().enumerate() {
            for end in 0..2 {
                for axis in 1..=2 {
                    if m.releases[end * 3 + axis].is_pin() {
                        skipped += 1;
                        continue;
                    }
                    hinges.push(HingeAssignment {
                        member: mi,
                        end,
                        axis,
                        backbone: s.backbone(s.my_knm),
                        axial_yield_stress: pm_stress_for(m.id.0),
                    });
                    hinge_ids.push(m.id.0);
                }
            }
        }
        if skipped > 0 {
            warnings.push(trf!(
                "{} released member end(s) skipped (a pin carries no hinge moment)",
                "已跳过 {} 个释放杆端（铰接端不承受铰弯矩）",
                skipped
            ));
        }
    } else {
        for a in &s.assignments {
            let Some(mi) = model.member_index(MemberId(a.member_id)) else {
                warnings.push(trf!(
                    "hinge assignment: member {} not found — skipped",
                    "铰指定：未找到单元 {}——已跳过",
                    a.member_id
                ));
                continue;
            };
            let (end, axis) = ((a.end.min(1)) as usize, (a.axis.clamp(1, 2)) as usize);
            if hinges
                .iter()
                .any(|h| h.member == mi && h.end == end && h.axis == axis)
            {
                warnings.push(trf!(
                    "hinge assignment: duplicate at member {} end {} axis {} — skipped",
                    "铰指定：单元 {} 端 {} 轴 {} 重复——已跳过",
                    a.member_id,
                    end,
                    axis
                ));
                continue;
            }
            if model.members()[mi].releases[end * 3 + axis].is_pin() {
                warnings.push(trf!(
                    "hinge assignment: member {} end {} axis {} is released (pin) — skipped",
                    "铰指定：单元 {} 端 {} 轴 {} 已释放（铰接）——已跳过",
                    a.member_id,
                    end,
                    axis
                ));
                continue;
            }
            hinges.push(HingeAssignment {
                member: mi,
                end,
                axis,
                backbone: s.backbone_for_assignment(a)?,
                axial_yield_stress: pm_stress_for(a.member_id),
            });
            hinge_ids.push(a.member_id);
        }
    }

    // Gaps.
    let mut gaps: Vec<GapLink> = Vec::new();
    let mut gap_defs: Vec<GapDef> = Vec::new();
    for g in &s.gaps {
        let (Some(ni), Some(nj)) = (
            model.node_index(NodeId(g.node_i)),
            model.node_index(NodeId(g.node_j)),
        ) else {
            warnings.push(trf!(
                "gap link: node {} or {} not found — skipped",
                "间隙连接：未找到节点 {} 或 {}——已跳过",
                g.node_i,
                g.node_j
            ));
            continue;
        };
        gaps.push(GapLink {
            node_i: ni,
            node_j: nj,
            direction: g.dir,
            stiffness: g.stiffness_kn_m * 1000.0,
            gap: g.gap_mm / 1000.0,
            kind: if g.kind == 1 {
                GapKind::TensionOnly
            } else {
                GapKind::CompressionOnly
            },
            friction_mu: g.friction_mu,
        });
        gap_defs.push(*g);
    }

    // Fibre elements (F2).  Members with end releases are skipped
    // (the fibre element has no release condensation, partial);
    // hinges on fibre members are dropped (one nonlinearity per
    // member).
    let mut fibres: Vec<FibreAssignment> = Vec::new();
    let mut fibre_ids: Vec<u32> = Vec::new();
    if s.fibre.assign_mode != 0 {
        let section = s.effective_fibre()?.build_section()?;
        let wanted: Vec<usize> = if s.fibre.assign_mode == 1 {
            (0..model.members().len()).collect()
        } else {
            let mut v = Vec::new();
            for id in &s.fibre.member_ids {
                match model.member_index(MemberId(*id)) {
                    Some(mi) => v.push(mi),
                    None => warnings.push(trf!(
                        "fibre assignment: member {} not found — skipped",
                        "纤维指定：未找到单元 {}——已跳过",
                        id
                    )),
                }
            }
            v
        };
        let mut skipped_release = 0usize;
        for mi in wanted {
            if fibres.iter().any(|f: &FibreAssignment| f.member == mi) {
                continue;
            }
            if model.members()[mi].releases.iter().any(|r| !r.is_rigid()) {
                skipped_release += 1;
                continue;
            }
            fibres.push(FibreAssignment {
                member: mi,
                section: section.clone(),
                ip_count: s.fibre.ip_count.clamp(2, 12) as usize,
                sub_elements: s.fibre.sub_elements.clamp(1, 16) as usize,
            });
            fibre_ids.push(model.members()[mi].id.0);
        }
        if skipped_release > 0 {
            warnings.push(trf!(
                "{} member(s) with end releases skipped for fibre assignment (partial)",
                "已跳过 {} 个带杆端释放的单元的纤维指定（partial）",
                skipped_release
            ));
        }
        if !fibres.is_empty() {
            let before = hinges.len();
            let kept: Vec<usize> = (0..hinges.len())
                .filter(|&i| !fibres.iter().any(|f| f.member == hinges[i].member))
                .collect();
            if kept.len() < before {
                warnings.push(trf!(
                    "{} hinge(s) on fibre members dropped (one nonlinearity per member)",
                    "已移除纤维单元上的 {} 个铰（每单元一种非线性）",
                    before - kept.len()
                ));
                hinges = kept.iter().map(|&i| hinges[i]).collect();
                hinge_ids = kept.iter().map(|&i| hinge_ids[i]).collect();
            }
        }
    }

    // NL plastic materials: named axial bilinear springs on the
    // assigned members.  A dangling member id or a fibre member
    // refuses by name (axial plasticity must not silently drop
    // or double-count).
    let mut plastics: Vec<PlasticAssignment> = Vec::new();
    let mut plastic_ids: Vec<(u32, String)> = Vec::new();
    for def in &s.plastic_materials {
        for &id in &def.member_ids {
            let Some(mi) = model.member_index(MemberId(id)) else {
                return Err(trf!(
                    "plastic material '{}': member {} not found — fix the assignment in the Nonlinear dialog (refusing to silently drop it)",
                    "塑性材料“{}”：未找到单元 {}——请在非线性对话框中修正指定（拒绝静默丢弃）",
                    def.name,
                    id
                ));
            };
            if fibres.iter().any(|f| f.member == mi) {
                return Err(trf!(
                    "plastic material '{}': member {} also carries a fibre section — axial plasticity would double-count; remove one of the assignments",
                    "塑性材料“{}”：单元 {} 同时带纤维截面——轴向塑性会重复计算；请移除其中一种指定",
                    def.name,
                    id
                ));
            }
            plastics.push(PlasticAssignment {
                member: mi,
                fy: def.fy_mpa * 1.0e6,
                hardening_ratio: def.hardening_ratio,
                model: PlasticModel::Bilinear,
                unload_alpha: def.unload_alpha,
            });
            plastic_ids.push((id, def.name.clone()));
        }
    }
    if !plastics.is_empty()
        && hinges
            .iter()
            .any(|h| plastics.iter().any(|pl| pl.member == h.member))
    {
        warnings.push(match s.pm_mode {
            1 => trf!(
                "plastic material and hinge share a member: hinge capacity couples to the plastic axial force through the P-M elliptical scaling (partial)",
                "塑性材料与铰同单元：铰承载力经 P-M 椭圆缩放与塑性轴力耦合（partial）"
            ),
            2 => trf!(
                "plastic material and hinge share a member: axial plasticity and hinge moment do not interact (P-M off by setting, partial)",
                "塑性材料与铰同单元：轴向塑性与铰弯矩不耦合（P-M 已按设置关闭，partial）"
            ),
            _ => trf!(
                "plastic material and hinge share a member: axial plasticity and hinge moment do not interact in the solve; P-M utilization is checked and reported (partial)",
                "塑性材料与铰同单元：求解中轴向塑性与铰弯矩不耦合；P-M 利用率已校核并报告（partial）"
            ),
        });
    }

    let control = if s.control_node != 0 {
        model.node_index(NodeId(s.control_node)).ok_or_else(|| {
            trf!(
                "control node {} not found",
                "未找到控制节点 {}",
                s.control_node
            )
        })?
    } else {
        highest_node(model).ok_or_else(|| trf!("no nodes", "没有节点"))?
    };
    let control_dof = 6 * control + (s.control_dir.min(2)) as usize;

    // Seismic devices (F4): two horizontal nonlinear links each.
    // The linear model carries them as equivalent-stiffness links,
    // which the nonlinear tangent ignores, so there is no double
    // counting; vertical/rotational springs are not carried
    // (partial, warned).
    let mut devices: Vec<DeviceLink> = Vec::new();
    let mut device_meta: Vec<(u32, usize)> = Vec::new();
    if s.use_devices {
        for d in &model.boundary().seismic_devices {
            let (Some(ni), Some(nj)) = (
                model.node_index(NodeId(d.node_i)),
                model.node_index(NodeId(d.node_j)),
            ) else {
                warnings.push(trf!(
                    "seismic device {}: node not found — skipped",
                    "隔震/减震装置 {}：未找到节点——已跳过",
                    d.id
                ));
                continue;
            };
            for dir in 0..2 {
                let mut direction = [0.0; 3];
                direction[dir] = 1.0;
                let link = match d.kind {
                    1 => DeviceLink {
                        node_i: ni,
                        node_j: nj,
                        direction,
                        kind: DeviceKind::Bilinear,
                        k1: d.weight / d.radius.max(1.0e-9) + d.mu * d.weight / d.dy.max(1.0e-4),
                        k2: d.weight / d.radius.max(1.0e-9),
                        qd: d.mu * d.weight,
                        dy: d.dy,
                        unload_alpha: d.unload_alpha,
                        ..Default::default()
                    },
                    2 => DeviceLink {
                        node_i: ni,
                        node_j: nj,
                        direction,
                        kind: DeviceKind::Viscous,
                        c_damp: d.c_damp,
                        alpha_exp: d.alpha_exp,
                        f_max: d.f_max,
                        unload_alpha: d.unload_alpha,
                        ..Default::default()
                    },
                    _ => DeviceLink {
                        node_i: ni,
                        node_j: nj,
                        direction,
                        kind: DeviceKind::Bilinear,
                        k1: d.k1,
                        k2: d.k2,
                        qd: d.qd,
                        dy: d.dy,
                        unload_alpha: d.unload_alpha,
                        ..Default::default()
                    },
                };
                devices.push(link);
                device_meta.push((d.id, dir));
            }
        }
        if !devices.is_empty() {
            warnings.push(trf!(
            "seismic devices act as horizontal nonlinear links; vertical/rotational equivalent springs are not in the nonlinear tangent (partial)",
            "隔震/减震装置以水平非线性连接作用；竖向/转动等效弹簧不在非线性切线内（partial）"
        ));
        }
    }

    let base = NonlinearOptions {
        pattern: Vec::new(),
        gravity,
        control_dof,
        target_disp: s.target_disp,
        target_lambda: s.target_lambda,
        steps: s.steps.max(1) as usize,
        max_iterations: s.max_iterations.max(1) as usize,
        tolerance: s.tolerance,
        control: match s.control {
            0 => ControlMode::Load,
            2 => ControlMode::ArcLength,
            _ => ControlMode::Displacement,
        },
        arc_length_scale: s.arc_length_scale,
        hinges,
        gaps,
        fibres,
        hysteresis: s.hysteresis.params(),
        devices,
        plastics,
        pm_mode: match s.pm_mode {
            0 => PmMode::Check,
            2 => PmMode::Off,
            _ => PmMode::Coupled,
        },
        pm_warn_ratio: s.pm_warn_ratio,
        pm_min_factor: s.pm_min_factor,
        energy_residual_threshold: s.energy_residual_threshold,
        initial_state: None,
    };
    Ok(BuiltNonlinear {
        frame,
        base,
        hinge_ids,
        gap_defs,
        fibre_ids,
        plastic_ids,
        device_meta,
        warnings,
        pattern_case,
    })
}

/// Run with explicit settings (tests / demo).
pub fn run_nonlinear_settings(
    model: &EditModel,
    s: &NonlinearSettings,
) -> Result<NonlinearOutput, String> {
    let BuiltNonlinear {
        frame,
        base,
        hinge_ids,
        gap_defs,
        fibre_ids,
        plastic_ids,
        device_meta,
        mut warnings,
        pattern_case,
    } = build_nonlinear(model, s)?;

    warnings.push(trf!(
        "member loads act as lumped equivalent nodal loads only; within-member distribution does not interact with hinge formation (partial)",
        "杆件荷载仅以等效节点荷载作用；杆内分布不与铰形成耦合（partial）"
    ));

    let (results, stage_rows) = if s.stage_mode {
        if s.stage_cases.is_empty() {
            return Err(trf!(
                "stage mode is on but no stage cases are listed",
                "已开启施工阶段模式，但未列出阶段工况"
            ));
        }
        let mut opts_list = Vec::new();
        let mut names = Vec::new();
        for &cid in &s.stage_cases {
            let case = resolve_case(model, cid, "stage", "阶段")?
                .ok_or_else(|| trf!("stage load case {} not found", "未找到阶段工况 {}", cid))?;
            let pattern = case_load_vector(model, case)?;
            if pattern.iter().all(|v| *v == 0.0) {
                return Err(trf!(
                    "stage load case {} has no loads — the pattern is zero",
                    "阶段工况 {} 没有荷载——荷载模式为零",
                    cid
                ));
            }
            let mut o = base.clone();
            o.pattern = pattern;
            opts_list.push(o);
            names.push(
                model
                    .load_case(case)
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
            );
        }
        let results = nonlinear_stages(&frame, &opts_list).map_err(|e| format!("{e}"))?;
        let rows = results
            .iter()
            .zip(&names)
            .map(|(r, name)| NonlinearStageRow {
                case_name: name.clone(),
                final_lambda: r.final_lambda,
                final_disp: r.final_disp,
                converged_steps: r.converged_steps,
                mechanism: r.mechanism,
            })
            .collect();
        (results, rows)
    } else {
        let pattern = case_load_vector(model, pattern_case)?;
        if pattern.iter().all(|v| *v == 0.0) {
            return Err(trf!(
                "pattern load case has no loads — add nodal/member loads or pick another case",
                "模式工况没有荷载——请添加节点/杆件荷载或改选工况"
            ));
        }
        let mut o = base;
        o.pattern = pattern;
        let r = nonlinear_frame(&frame, &o).map_err(|e| format!("{e}"))?;
        (vec![r], Vec::new())
    };

    // Merge stage results: curve concatenated, statuses from the last.
    let mut curve: Vec<[f64; 2]> = Vec::new();
    let (mut steps, mut iters, mut switches) = (0usize, 0usize, 0usize);
    for (i, r) in results.iter().enumerate() {
        // Skip the duplicated joint point between stages.
        let skip = if i == 0 { 0 } else { 1 };
        curve.extend(r.curve.iter().skip(skip).copied());
        steps += r.converged_steps;
        iters += r.iterations_total;
        switches += r.gap_switches;
        for w in &r.warnings {
            // The frame was built from the pattern case, so it still
            // carries that case's loads; they act through the extracted
            // pattern/gravity vectors, not as extra model loads.
            if w.starts_with("nonlinear ignores model member/nodal loads") {
                continue;
            }
            if !warnings.contains(w) {
                warnings.push(w.clone());
            }
        }
    }
    // X4c: any-stage mechanism, naming the first one (the
    // last-stage-only flag hid intermediate mechanisms).
    let stage_names: Vec<String> = stage_rows.iter().map(|r| r.case_name.clone()).collect();
    let (mechanism, first_mechanism_stage) = mechanism_summary(
        &results.iter().map(|r| r.mechanism).collect::<Vec<_>>(),
        &stage_names,
    );
    if let Some(name) = &first_mechanism_stage {
        warnings.push(trf!(
            "nonlinear stage '{name}' stopped as a mechanism (did not reach its target) — the run-level mechanism flag is set even though later stages converged; the carried-over state after that stage is the stopped state (partial)",
            "非线性阶段“{name}”以机构停止（未达到目标）——即使后续阶段收敛，整轮机构标志仍置位；该阶段之后传递的状态为止步状态（partial）"
        ));
    }
    let last = results.last().expect("at least one result");
    // 0.20b bilingual named warnings reaching the result layer
    // (the solver warnings above carry the same facts in English).
    {
        let merged_energy = EnergyBalance::finish(
            results.iter().map(|r| r.energy.external_work).sum(),
            results.iter().map(|r| r.energy.stored_delta).sum(),
            results.iter().map(|r| r.energy.dissipated_delta).sum(),
            s.energy_residual_threshold,
        );
        if merged_energy.exceeded {
            warnings.push(trf!(
                "energy balance residual ratio {:.4} exceeds threshold {:.4} (external work {:.1} J, stored+dissipated {:.1} J) — refine the steps (partial)",
                "能量平衡残差比 {:.4} 超过阈值 {:.4}（外力功 {:.1} J，储能+耗能 {:.1} J）——请加密步数（partial）",
                merged_energy.residual_ratio,
                merged_energy.threshold,
                merged_energy.external_work,
                merged_energy.stored_delta + merged_energy.dissipated_delta
            ));
        }
        if s.pm_mode == 0 {
            if let Some(pm) = results
                .iter()
                .map(|r| r.pm_status)
                .max_by(|a, b| {
                    a.max_utilization
                        .partial_cmp(&b.max_utilization)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .filter(|pm| pm.max_utilization > s.pm_warn_ratio)
            {
                warnings.push(trf!(
                    "P-M interaction utilization {:.3} exceeds {:.3} (member index {}, N = {:.1} kN, M = {:.1} kN·m) — enable coupled mode or revise the section (partial)",
                    "P-M 相互作用利用率 {:.3} 超过 {:.3}（单元序号 {}，N = {:.1} kN，M = {:.1} kN·m）——请启用耦合模式或修改截面（partial）",
                    pm.max_utilization,
                    s.pm_warn_ratio,
                    pm.member,
                    pm.axial_force / 1000.0,
                    pm.moment / 1000.0
                ));
            }
        }
        if s.pm_mode == 2 && !last.hinge_status.is_empty() {
            warnings.push(trf!(
                "P-M interaction is OFF by setting: hinge moments solve uncoupled from axial force (partial)",
                "P-M 相互作用已按设置关闭：铰弯矩与轴力不耦合求解（partial）"
            ));
        }
    }
    let (peak_disp, peak_lambda) = curve
        .iter()
        .max_by(|a, b| a[1].partial_cmp(&b[1]).unwrap_or(std::cmp::Ordering::Equal))
        .map(|p| (p[0], p[1]))
        .unwrap_or((0.0, 0.0));
    let hinges = last
        .hinge_status
        .iter()
        .enumerate()
        .map(|(i, h)| NonlinearHingeRow {
            member_id: hinge_ids.get(i).copied().unwrap_or(0),
            end: h.end,
            axis: h.axis,
            theta: h.theta,
            moment_knm: h.moment / 1000.0,
            state: match h.state {
                HingeState::Elastic => "elastic",
                HingeState::Yielded => "yielded",
                HingeState::Ultimate => "ultimate",
                HingeState::Residual => "residual",
            }
            .to_string(),
            dissipated_j: h.dissipated,
            axial_kn: h.axial_force / 1000.0,
            pm_utilization: h.pm_utilization,
            pm_factor: h.pm_factor,
        })
        .collect();
    let gaps = last
        .gap_status
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let d = gap_defs.get(i).copied().unwrap_or_default();
            NonlinearGapRow {
                node_i: d.node_i,
                node_j: d.node_j,
                kind: d.kind,
                active: g.active,
                force_kn: g.force / 1000.0,
                closure_mm: g.closure * 1000.0,
                friction_kn: g.friction_force / 1000.0,
            }
        })
        .collect();
    let fibre_rows = last
        .fibre_status
        .iter()
        .enumerate()
        .map(|(i, f)| NonlinearFibreRow {
            member_id: fibre_ids.get(i).copied().unwrap_or(0),
            max_curvature: f.max_curvature,
            max_moment_knm: f.max_moment / 1000.0,
            axial_kn: f.axial / 1000.0,
            yielded_fibres: f.yielded_fibres,
            total_fibres: f.total_fibres,
        })
        .collect();
    let device_rows = last
        .device_status
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let (device_id, dir) = device_meta.get(i).copied().unwrap_or((0, 0));
            NonlinearDeviceRow {
                device_id,
                dir,
                deform_mm: d.deform * 1000.0,
                force_kn: d.force / 1000.0,
                peak_deform_mm: d.peak_deform * 1000.0,
                peak_force_kn: d.peak_force / 1000.0,
                dissipated_j: d.dissipated,
            }
        })
        .collect();
    let plastic_rows = last
        .plastic_status
        .iter()
        .enumerate()
        .map(|(i, pl)| {
            let (member_id, material) = plastic_ids.get(i).cloned().unwrap_or((0, String::new()));
            NonlinearPlasticRow {
                member_id,
                material,
                axial_kn: pl.axial_force / 1000.0,
                elongation_mm: pl.elongation * 1000.0,
                plastic_elongation_mm: pl.plastic_elongation * 1000.0,
                yield_kn: pl.yield_force / 1000.0,
                yielded: pl.yielded,
                dissipated_j: pl.dissipated,
            }
        })
        .collect();
    // 0.20b merged P-M headline + energy balance over stages.
    let pm_status = results
        .iter()
        .map(|r| r.pm_status)
        .max_by(|a, b| {
            a.max_utilization
                .partial_cmp(&b.max_utilization)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or_default();
    let energy = EnergyBalance::finish(
        results.iter().map(|r| r.energy.external_work).sum(),
        results.iter().map(|r| r.energy.stored_delta).sum(),
        results.iter().map(|r| r.energy.dissipated_delta).sum(),
        s.energy_residual_threshold,
    );
    Ok(NonlinearOutput {
        settings: s.clone(),
        curve,
        peak_lambda,
        peak_disp,
        final_lambda: last.final_lambda,
        final_disp: last.final_disp,
        converged_steps: steps,
        iterations_total: iters,
        gap_switches: switches,
        mechanism,
        hinges,
        gaps,
        fibres: fibre_rows,
        devices: device_rows,
        plastics: plastic_rows,
        stages: stage_rows,
        pm_status,
        energy,
        warnings,
        final_displacements: last.final_state.displacement.clone(),
    })
}

/// One selectable hysteresis loop (PP2b): a hinge, a device link
/// or a fibre member-end section, with display scaling from the
/// SI series stored in the result.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HysteresisEntry {
    pub label: String,
    /// "hinge" / "device" / "fibre".  (Owned since EXT1 so
    /// the entry round-trips through `.aps`.)
    pub kind: String,
    /// Index into the matching history vec of the result
    /// (fibre: member index; `axis` picks My-ky / Mz-kz).
    pub index: usize,
    pub axis: usize,
    pub deform_unit: String,
    pub force_unit: String,
    pub deform_scale: f64,
    pub force_scale: f64,
}

/// Nonlinear time-history output bundle (F4).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NonlinearThOutput {
    pub result: NonlinearThResult,
    pub devices: Vec<NonlinearDeviceRow>,
    /// Plastic axial final status rows (NL).
    #[serde(default)]
    pub plastics: Vec<NonlinearPlasticRow>,
    /// Fibre final status rows (PP2b).
    pub fibres: Vec<NonlinearFibreRow>,
    /// Selectable hysteresis loops (PP2b; empty when recording
    /// was off or no hinge/device/fibre was assigned).
    pub hysteresis: Vec<HysteresisEntry>,
    /// 0.20b P-M headline (final sample; partial) + energy balance.
    #[serde(default)]
    pub pm_status: structural_analysis::PmStatus,
    #[serde(default)]
    pub energy: structural_analysis::EnergyBalance,
    pub warnings: Vec<String>,
}

impl NonlinearThOutput {
    /// The recorded series of one entry (SI units).
    pub fn series(&self, e: &HysteresisEntry) -> Option<&structural_analysis::HysteresisSeries> {
        match e.kind.as_str() {
            "hinge" => self.result.hinge_history.get(e.index),
            "device" => self.result.device_history.get(e.index),
            "fibre" => self
                .result
                .fibre_history
                .get(e.index)
                .map(|pair| &pair[e.axis.min(1)]),
            _ => None,
        }
    }
}

/// CSV of every recorded hysteresis loop (PP2b), long format in
/// display units, plus backbone polylines.
pub fn hysteresis_csv(out: &NonlinearThOutput) -> String {
    let mut s =
        String::from("series,kind,label,index,deform,force,dissipated_J,deform_unit,force_unit\n");
    for (si, e) in out.hysteresis.iter().enumerate() {
        let Some(series) = out.series(e) else {
            continue;
        };
        for (i, p) in series.points.iter().enumerate() {
            s.push_str(&format!(
                "{},{},{},{},{:.8e},{:.8e},{:.4},{},{}\n",
                si + 1,
                e.kind,
                e.label.replace(',', ";"),
                i,
                p[0] * e.deform_scale,
                p[1] * e.force_scale,
                p[2],
                e.deform_unit,
                e.force_unit
            ));
        }
    }
    s.push_str("\nbackbone_series,kind,label,index,deform,force\n");
    for (si, e) in out.hysteresis.iter().enumerate() {
        let Some(series) = out.series(e) else {
            continue;
        };
        for (i, p) in series.backbone.iter().enumerate() {
            s.push_str(&format!(
                "{},{},{},{},{:.8e},{:.8e}\n",
                si + 1,
                e.kind,
                e.label.replace(',', ";"),
                i,
                p[0] * e.deform_scale,
                p[1] * e.force_scale
            ));
        }
    }
    s
}

impl NonlinearThOutput {
    pub fn summary(&self) -> String {
        trf!(
            "Nonlinear time history: peak |u| = {:.4} m at {:.2} s, dissipated {:.1} kJ, {} iterations{}{}",
            "非线性时程：峰值 |u| = {:.4} m（{:.2} s），耗能 {:.1} kJ，{} 次迭代{}{}",
            self.result.peak_disp,
            self.result.peak_time,
            self.result.dissipated_total / 1000.0,
            self.result.iterations_total,
            if self.result.substeps > 0 {
                trf!(", {} sub-steps", "，{} 个子步", self.result.substeps)
            } else {
                String::new()
            },
            if self.result.failed {
                trf!(" (stopped: no convergence)", "（已停止：不收敛）")
            } else {
                String::new()
            }
        ) + &trf!(
            " · P-M max utilization {:.3} · energy residual ratio {:.4}{}",
            " · P-M 最大利用率 {:.3} · 能量残差比 {:.4}{}",
            self.pm_status.max_utilization,
            self.energy.residual_ratio,
            if self.energy.exceeded {
                trf!(" (exceeded threshold)", "（超过阈值）")
            } else {
                String::new()
            }
        )
    }
}

/// Rayleigh coefficients anchored at modes 1–2 for damping ratio
/// `zeta`, with an explicit warning when anchoring is not possible
/// (X2: this used to fall back to zero damping silently).  Returns
/// `([alpha, beta], warning)`.  With `zeta == 0` zero damping is
/// what the user asked for, so no warning.  A single available mode
/// anchors both coefficients at that frequency and says so.
pub(crate) fn rayleigh_anchored(
    solver: &FrameSolver3D,
    mass: &MassInput,
    zeta: f64,
) -> ([f64; 2], Option<String>) {
    if zeta == 0.0 {
        return ([0.0, 0.0], None);
    }
    match modal_analysis_with(solver, mass, 2, EigenOptions::default()) {
        Ok(m) if m.omega.len() >= 2 => (rayleigh_from_freqs(zeta, m.omega[0], m.omega[1]), None),
        Ok(m) if m.omega.len() == 1 => (
            rayleigh_from_freqs(zeta, m.omega[0], m.omega[0]),
            Some(trf!(
                "Rayleigh damping anchored at the only available mode (ζ = {zeta:.3}); modes away from it are damped differently",
                "Rayleigh 阻尼仅以唯一可用振型锚定（ζ = {zeta:.3}）；远离该振型的模态阻尼与之不同"
            )),
        ),
        Ok(_) => (
            [0.0, 0.0],
            Some(trf!(
                "Rayleigh damping anchoring failed: no modes found (check masses) — running with ZERO damping although ζ = {zeta:.3} was requested",
                "Rayleigh 阻尼锚定失败：未找到振型（请检查质量定义）——尽管指定了 ζ = {zeta:.3}，本次按零阻尼计算"
            )),
        ),
        Err(e) => (
            [0.0, 0.0],
            Some(trf!(
                "Rayleigh damping anchoring failed ({e}) — running with ZERO damping although ζ = {zeta:.3} was requested",
                "Rayleigh 阻尼锚定失败（{e}）——尽管指定了 ζ = {zeta:.3}，本次按零阻尼计算"
            )),
        ),
    }
}

/// Run nonlinear time history (F4) with the stored nonlinear
/// settings (hinges / fibre / gaps / devices / gravity preload)
/// under a TH1a excitation (ground and/or dynamic nodal loads).
pub fn run_nonlinear_th(
    model: &EditModel,
    dt: f64,
    exc: ThExcitation,
    gamma: f64,
    beta: f64,
    zeta: f64,
    force_channels: Vec<structural_analysis::ForceChannelSpec>,
    // GD: equivalent Rayleigh pair from group damping; when set it
    // replaces the uniform-ζ anchoring (mutual exclusion).
    rayleigh_override: Option<[f64; 2]>,
) -> Result<NonlinearThOutput, String> {
    let s = model.loads().nonlinear.clone();
    let built = build_nonlinear(model, &s)?;
    let mass = model.mass_input()?;
    let solver = FrameSolver3D::from_model(&built.frame).map_err(|e| format!("{e}"))?;
    let (rayleigh, rayleigh_warning) = match rayleigh_override {
        Some(r) => (r, None),
        None => rayleigh_anchored(&solver, &mass, zeta),
    };
    let result = nonlinear_time_history(
        &built.frame,
        &mass,
        &exc,
        &built.base,
        &NonlinearThOptions {
            dt,
            gamma,
            beta,
            rayleigh,
            max_iterations: s.max_iterations.max(1) as usize,
            tolerance: s.tolerance,
            max_substep_depth: s.th_substep_depth.min(10) as usize,
            max_history_points: s.th_history_max_points.min(200_000) as usize,
            force_channels,
            ..Default::default()
        },
    )
    .map_err(|e| format!("{e}"))?;
    let devices = result
        .device_status
        .iter()
        .enumerate()
        .map(|(i, dev)| {
            let (device_id, dir) = built.device_meta.get(i).copied().unwrap_or((0, 0));
            NonlinearDeviceRow {
                device_id,
                dir,
                deform_mm: dev.deform * 1000.0,
                force_kn: dev.force / 1000.0,
                peak_deform_mm: dev.peak_deform * 1000.0,
                peak_force_kn: dev.peak_force / 1000.0,
                dissipated_j: dev.dissipated,
            }
        })
        .collect();
    let mut warnings = built.warnings;
    if let Some(w) = rayleigh_warning {
        warnings.push(w);
    }
    for w in &result.warnings {
        if !warnings.contains(w) {
            warnings.push(w.clone());
        }
    }
    // 0.20b bilingual P-M / energy headlines for TH too.
    if result.energy.exceeded {
        warnings.push(trf!(
            "energy balance residual ratio {:.4} exceeds the threshold {:.4} — refine the time step / increments (partial energy caliber)",
            "能量平衡残差比 {:.4} 超过阈值 {:.4}——请加密时间步/增量步（能量口径 partial）",
            result.energy.residual_ratio,
            result.energy.threshold
        ));
    }
    if s.pm_mode == 2 && !result.hinge_status.is_empty() {
        warnings.push(trf!(
            "P-M interaction is OFF: hinge capacities ignore axial force (uncoupled, partial)",
            "P-M 相关已关闭：铰承载力忽略轴力（未耦合，partial）"
        ));
    }
    let fibres = result
        .fibre_status
        .iter()
        .enumerate()
        .map(|(i, f)| NonlinearFibreRow {
            member_id: built.fibre_ids.get(i).copied().unwrap_or(0),
            max_curvature: f.max_curvature,
            max_moment_knm: f.max_moment / 1000.0,
            axial_kn: f.axial / 1000.0,
            yielded_fibres: f.yielded_fibres,
            total_fibres: f.total_fibres,
        })
        .collect();
    let plastics = result
        .plastic_status
        .iter()
        .enumerate()
        .map(|(i, pl)| {
            let (member_id, material) = built
                .plastic_ids
                .get(i)
                .cloned()
                .unwrap_or((0, String::new()));
            NonlinearPlasticRow {
                member_id,
                material,
                axial_kn: pl.axial_force / 1000.0,
                elongation_mm: pl.elongation * 1000.0,
                plastic_elongation_mm: pl.plastic_elongation * 1000.0,
                yield_kn: pl.yield_force / 1000.0,
                yielded: pl.yielded,
                dissipated_j: pl.dissipated,
            }
        })
        .collect();
    let mut hysteresis: Vec<HysteresisEntry> = Vec::new();
    for (i, h) in result.hinge_status.iter().enumerate() {
        if result
            .hinge_history
            .get(i)
            .is_some_and(|s| !s.points.is_empty())
        {
            hysteresis.push(HysteresisEntry {
                label: format!(
                    "hinge member {} end {} axis {}",
                    built.hinge_ids.get(i).copied().unwrap_or(0),
                    h.end,
                    h.axis
                ),
                kind: "hinge".to_string(),
                index: i,
                axis: 0,
                deform_unit: "rad".to_string(),
                force_unit: "kN·m".to_string(),
                deform_scale: 1.0,
                force_scale: 0.001,
            });
        }
    }
    for (i, (device_id, dir)) in built.device_meta.iter().enumerate() {
        if result
            .device_history
            .get(i)
            .is_some_and(|s| !s.points.is_empty())
        {
            hysteresis.push(HysteresisEntry {
                label: format!("device {} {}", device_id, if *dir == 0 { "X" } else { "Y" }),
                kind: "device".to_string(),
                index: i,
                axis: 0,
                deform_unit: "mm".to_string(),
                force_unit: "kN".to_string(),
                deform_scale: 1000.0,
                force_scale: 0.001,
            });
        }
    }
    for (i, axes) in result.fibre_history.iter().enumerate() {
        for (axis, series) in axes.iter().enumerate() {
            if !series.points.is_empty() {
                hysteresis.push(HysteresisEntry {
                    label: format!(
                        "fibre member {} {}",
                        built.fibre_ids.get(i).copied().unwrap_or(0),
                        if axis == 0 { "My-ky" } else { "Mz-kz" }
                    ),
                    kind: "fibre".to_string(),
                    index: i,
                    axis,
                    deform_unit: "1/m".to_string(),
                    force_unit: "kN·m".to_string(),
                    deform_scale: 1.0,
                    force_scale: 0.001,
                });
            }
        }
    }
    let (pm_status, energy) = (result.pm_status.clone(), result.energy.clone());
    Ok(NonlinearThOutput {
        result,
        devices,
        plastics,
        fibres,
        hysteresis,
        pm_status,
        energy,
        warnings,
    })
}

/// CSV of the load–displacement curve + hinge/gap status tables.
pub fn nonlinear_csv(out: &NonlinearOutput) -> String {
    let mut s = String::from("control_disp_m,lambda\n");
    for p in &out.curve {
        s.push_str(&format!("{:.8e},{:.8e}\n", p[0], p[1]));
    }
    s.push_str(
        "\nhinge,member_id,end,axis,theta_rad,moment_kNm,state,axial_kN,pm_utilization,pm_factor\n",
    );
    for (i, h) in out.hinges.iter().enumerate() {
        s.push_str(&format!(
            "{},{},{},{},{:.8e},{:.4},{},{:.4},{:.6},{:.6}\n",
            i + 1,
            h.member_id,
            h.end,
            h.axis,
            h.theta,
            h.moment_knm,
            h.state,
            h.axial_kn,
            h.pm_utilization,
            h.pm_factor
        ));
    }
    s.push_str(&format!(
        "\nenergy,external_work_J,stored_delta_J,dissipated_delta_J,residual_J,residual_ratio,threshold,exceeded\nenergy,{:.4},{:.4},{:.4},{:.4},{:.6},{:.6},{}\n",
        out.energy.external_work,
        out.energy.stored_delta,
        out.energy.dissipated_delta,
        out.energy.residual,
        out.energy.residual_ratio,
        out.energy.threshold,
        out.energy.exceeded
    ));
    s.push_str(&format!(
        "\npm,max_utilization,hinge_index,member_index,end,axis,axial_kN,moment_kNm,factor,floored_hinges\npm,{:.6},{},{},{},{},{:.4},{:.4},{:.6},{}\n",
        out.pm_status.max_utilization,
        out.pm_status.hinge_index,
        out.pm_status.member,
        out.pm_status.end,
        out.pm_status.axis,
        out.pm_status.axial_force / 1000.0,
        out.pm_status.moment / 1000.0,
        out.pm_status.factor,
        out.pm_status.floored_hinges
    ));
    s.push_str("\ngap,node_i,node_j,kind,active,force_kN,closure_mm,friction_kN\n");
    if !out.fibres.is_empty() {
        s.push_str("\nfibre,member_id,max_curvature_1_m,max_moment_kNm,axial_kN,yielded_fibres,total_fibres\n");
        for (i, f) in out.fibres.iter().enumerate() {
            s.push_str(&format!(
                "{},{},{:.8e},{:.4},{:.4},{},{}\n",
                i + 1,
                f.member_id,
                f.max_curvature,
                f.max_moment_knm,
                f.axial_kn,
                f.yielded_fibres,
                f.total_fibres
            ));
        }
    }
    if !out.plastics.is_empty() {
        s.push_str("\nplastic,member_id,material,axial_kN,elongation_mm,plastic_elongation_mm,yield_kN,yielded,dissipated_J\n");
        for (i, pl) in out.plastics.iter().enumerate() {
            s.push_str(&format!(
                "{},{},{},{:.4},{:.4},{:.4},{:.4},{},{:.4}\n",
                i + 1,
                pl.member_id,
                pl.material.replace(',', ";"),
                pl.axial_kn,
                pl.elongation_mm,
                pl.plastic_elongation_mm,
                pl.yield_kn,
                pl.yielded,
                pl.dissipated_j
            ));
        }
    }
    for (i, g) in out.gaps.iter().enumerate() {
        s.push_str(&format!(
            "{},{},{},{},{},{:.4},{:.4},{:.4}\n",
            i + 1,
            g.node_i,
            g.node_j,
            if g.kind == 1 {
                "tension-only"
            } else {
                "compression-only"
            },
            g.active,
            g.force_kn,
            g.closure_mm,
            g.friction_kn
        ));
    }
    s
}

/// Markdown report of one run (settings headline + curve peak + status
/// tables + warnings; partial limits stated).
pub fn nonlinear_report(s: &NonlinearSettings, out: &NonlinearOutput) -> String {
    let mut r = String::new();
    r.push_str(&trf!(
        "# Nonlinear analysis (hinge / gap / arc-length)\n\n",
        "# 非线性分析（塑性铰 / 间隙 / 弧长法）\n\n"
    ));
    r.push_str(&trf!(
        "- Control: {} · steps {} · max iterations {} · tolerance {:.1e}\n",
        "- 控制方式：{} · 步数 {} · 最大迭代 {} · 容差 {:.1e}\n",
        match s.control {
            0 => trf!("load", "荷载"),
            2 => trf!("arc-length", "弧长法"),
            _ => trf!("displacement", "位移"),
        },
        s.steps,
        s.max_iterations,
        s.tolerance
    ));
    r.push_str(&trf!(
        "- Hinge backbone (partial defaults): My = {:.1} kN·m, Mu = {}, θy = {:.4}, θu = {:.4}, residual ratio = {:.2}\n",
        "- 铰骨架（partial 默认值）：My = {:.1} kN·m，Mu = {}，θy = {:.4}，θu = {:.4}，残余比 = {:.2}\n",
        s.my_knm,
        if s.mu_knm > 0.0 {
            format!("{:.1} kN·m", s.mu_knm)
        } else {
            "1.1·My".to_string()
        },
        s.theta_y,
        s.theta_u,
        s.residual_ratio
    ));
    if s.fibre.assign_mode != 0 {
        r.push_str(&trf!(
            "- Fibre section (partial defaults): shape {}, depth {:.0} mm, width {:.0} mm, grid {}x{}, {} Gauss-Lobatto points x {} sub-elements, concrete fck = {:.1} MPa / eps_cu = {:.4} / confinement K = {:.2}, steel fy = {:.0} MPa / hardening {:.3}{}\n",
            "- 纤维截面（partial 默认值）：形状 {}，高 {:.0} mm，宽 {:.0} mm，网格 {}x{}，{} 个 Gauss-Lobatto 点 x {} 子单元，混凝土 fck = {:.1} MPa / eps_cu = {:.4} / 约束系数 K = {:.2}，钢筋 fy = {:.0} MPa / 硬化比 {:.3}{}\n",
            s.fibre.shape,
            s.fibre.depth_mm,
            s.fibre.width_mm,
            s.fibre.grid_y,
            s.fibre.grid_z,
            s.fibre.ip_count,
            s.fibre.sub_elements,
            s.fibre.fck_mpa,
            s.fibre.eps_cu,
            s.fibre.confinement,
            s.fibre.fy_mpa,
            s.fibre.hardening_ratio,
            if s.fibre.steel_model == 1 {
                trf!(" (Menegotto-Pinto)", "（Menegotto-Pinto）")
            } else {
                String::new()
            }
        ));
    }
    if !s.hinge_properties.is_empty()
        || !s.inelastic_materials.is_empty()
        || !s.plastic_materials.is_empty()
    {
        r.push_str(&trf!(
            "- Named libraries (NL, partial): {} inelastic hinge propert(ies), {} inelastic material set(s), {} plastic material(s){}{}\n",
            "- 命名库（NL，partial）：{} 个非弹性铰特性、{} 个非弹性材料集、{} 个塑性材料{}{}\n",
            s.hinge_properties.len(),
            s.inelastic_materials.len(),
            s.plastic_materials.len(),
            if s.fibre.material_set.is_empty() {
                String::new()
            } else {
                trf!(
                    "; fibre material set '{}'",
                    "；纤维材料集“{}”",
                    s.fibre.material_set
                )
            },
            if s.plastic_materials.is_empty() {
                String::new()
            } else {
                trf!(
                    " ({})",
                    "（{}）",
                    s.plastic_materials
                        .iter()
                        .map(|m| format!(
                            "{}: fy={:.0} MPa, hardening={:.3}, {} member(s)",
                            m.name,
                            m.fy_mpa,
                            m.hardening_ratio,
                            m.member_ids.len()
                        ))
                        .collect::<Vec<_>>()
                        .join("; ")
                )
            }
        ));
    }
    if s.hysteresis.model != 0 {
        r.push_str(&trf!(
            "- Hinge hysteresis (partial): model {}, alpha = {:.2}, pinching {:.2}/{:.2}\n",
            "- 铰滞回（partial）：模型 {}，alpha = {:.2}，捏拢 {:.2}/{:.2}\n",
            s.hysteresis.model,
            s.hysteresis.alpha,
            s.hysteresis.pinch_theta,
            s.hysteresis.pinch_moment
        ));
    }
    r.push_str(&trf!(
        "- P-M interaction (0.20b, partial): mode {}, reference fy = {:.0} MPa, warn ratio = {:.2}, min factor = {:.3}; max utilization = {:.3}{}\n",
        "- P-M 相互作用（0.20b，partial）：模式 {}，参考 fy = {:.0} MPa，警告比 = {:.2}，最小系数 = {:.3}；最大利用率 = {:.3}{}\n",
        match s.pm_mode {
            0 => trf!("check + warn", "校核+警告"),
            2 => trf!("off (warned)", "关闭（已警告）"),
            _ => trf!("coupled scaling", "耦合缩放"),
        },
        s.pm_reference_fy_mpa,
        s.pm_warn_ratio,
        s.pm_min_factor,
        out.pm_status.max_utilization,
        if out.pm_status.floored_hinges > 0 {
            trf!(
                ", {} hinge(s) at the factor floor",
                "，{} 个铰触及系数下限",
                out.pm_status.floored_hinges
            )
        } else {
            String::new()
        }
    ));
    r.push_str(&trf!(
        "- Energy balance (0.20b, partial caliber): external work {:.1} J, stored Δ {:.1} J, dissipated Δ {:.1} J, residual ratio {:.4} (threshold {:.4}){}\n",
        "- 能量平衡（0.20b，partial 口径）：外力功 {:.1} J，储能变化 {:.1} J，耗能变化 {:.1} J，残差比 {:.4}（阈值 {:.4}）{}\n",
        out.energy.external_work,
        out.energy.stored_delta,
        out.energy.dissipated_delta,
        out.energy.residual_ratio,
        out.energy.threshold,
        if out.energy.exceeded {
            trf!(" — EXCEEDED, refine steps", "——已超限，请加密步数")
        } else {
            String::new()
        }
    ));
    if s.hysteresis.unload_alpha > 0.0
        || s.fibre.steel_unload_alpha > 0.0
        || s.plastic_materials.iter().any(|m| m.unload_alpha > 0.0)
    {
        r.push_str(&trf!(
            "- Unloading degradation (0.20b, partial): hinge alpha_un = {:.3}, fibre steel alpha_un = {:.3}, plastic alpha_un = {}\n",
            "- 卸载退化（0.20b，partial）：铰 alpha_un = {:.3}，纤维钢 alpha_un = {:.3}，塑性 alpha_un = {}\n",
            s.hysteresis.unload_alpha,
            s.fibre.steel_unload_alpha,
            s.plastic_materials
                .iter()
                .map(|m| format!("{}:{:.3}", m.name, m.unload_alpha))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    r.push_str(&format!("- {}\n", out.summary()));
    r.push_str(&trf!(
        "- Converged steps {}, Newton iterations {}, gap switches {}{}\n\n",
        "- 收敛步 {}，Newton 迭代 {}，间隙开合切换 {}{}\n\n",
        out.converged_steps,
        out.iterations_total,
        out.gap_switches,
        if out.mechanism {
            trf!(
                ", stopped before target (mechanism)",
                "，未达目标即停止（机构）"
            )
        } else {
            String::new()
        }
    ));
    if !out.stages.is_empty() {
        r.push_str(&trf!(
            "## Stages\n\n| Case | Final λ | Final disp (m) | Steps | Mechanism |\n|---|---|---|---|---|\n",
            "## 施工阶段\n\n| 工况 | 最终 λ | 最终位移 (m) | 步数 | 机构 |\n|---|---|---|---|---|\n"
        ));
        for st in &out.stages {
            r.push_str(&format!(
                "| {} | {:.4} | {:.4} | {} | {} |\n",
                st.case_name, st.final_lambda, st.final_disp, st.converged_steps, st.mechanism
            ));
        }
        r.push('\n');
    }
    r.push_str(&trf!(
        "## Hinges\n\n| Member | End | Axis | θ (rad) | M (kN·m) | State |\n|---|---|---|---|---|---|\n",
        "## 塑性铰\n\n| 单元 | 端 | 轴 | θ (rad) | M (kN·m) | 状态 |\n|---|---|---|---|---|---|\n"
    ));
    for h in &out.hinges {
        r.push_str(&format!(
            "| {} | {} | {} | {:.5} | {:.2} | {} |\n",
            h.member_id, h.end, h.axis, h.theta, h.moment_knm, h.state
        ));
    }
    if !out.gaps.is_empty() {
        r.push_str(&trf!(
            "\n## Gap links\n\n| Node i | Node j | Kind | Active | Force (kN) | Closure (mm) | Friction (kN) |\n|---|---|---|---|---|---|---|\n",
            "\n## 间隙连接\n\n| 节点 i | 节点 j | 类型 | 激活 | 力 (kN) | 闭合 (mm) | 摩擦 (kN) |\n|---|---|---|---|---|---|---|\n"
        ));
        for g in &out.gaps {
            r.push_str(&format!(
                "| {} | {} | {} | {} | {:.2} | {:.3} | {:.2} |\n",
                g.node_i,
                g.node_j,
                if g.kind == 1 {
                    "tension-only"
                } else {
                    "compression-only"
                },
                g.active,
                g.force_kn,
                g.closure_mm,
                g.friction_kn
            ));
        }
    }
    if !out.fibres.is_empty() {
        r.push_str(&trf!(
            "\n## Fibre elements\n\n| Member | Max curvature (1/m) | Max moment (kN·m) | Axial (kN) | Yielded fibres |\n|---|---|---|---|---|\n",
            "\n## 纤维单元\n\n| 单元 | 最大曲率 (1/m) | 最大弯矩 (kN·m) | 轴力 (kN) | 屈服纤维 |\n|---|---|---|---|---|\n"
        ));
        for f in &out.fibres {
            r.push_str(&format!(
                "| {} | {:.5} | {:.2} | {:.2} | {}/{} |\n",
                f.member_id,
                f.max_curvature,
                f.max_moment_knm,
                f.axial_kn,
                f.yielded_fibres,
                f.total_fibres
            ));
        }
    }
    if !out.plastics.is_empty() {
        r.push_str(&trf!(
            "\n## Plastic axial members (NL, partial)\n\n| Member | Material | Axial (kN) | Elongation (mm) | Plastic elongation (mm) | Ny (kN) | Yielded |\n|---|---|---|---|---|---|---|\n",
            "\n## 塑性轴向单元（NL，partial）\n\n| 单元 | 材料 | 轴力 (kN) | 伸长 (mm) | 塑性伸长 (mm) | Ny (kN) | 已屈服 |\n|---|---|---|---|---|---|---|\n"
        ));
        for pl in &out.plastics {
            r.push_str(&format!(
                "| {} | {} | {:.2} | {:.3} | {:.3} | {:.2} | {} |\n",
                pl.member_id,
                pl.material,
                pl.axial_kn,
                pl.elongation_mm,
                pl.plastic_elongation_mm,
                pl.yield_kn,
                pl.yielded
            ));
        }
    }
    let diss: f64 = out.hinges.iter().map(|h| h.dissipated_j).sum();
    if diss > 0.0 {
        r.push_str(&trf!(
            "\nHinge hysteresis dissipated energy: {:.1} J\n",
            "\n铰滞回耗能：{:.1} J\n",
            diss
        ));
    }
    r.push_str(&trf!(
        "\n## Limits (partial)\n\nFrame members only; small-displacement stiffness (no P-Δ/corotational); member loads lumped to equivalent nodal loads; simplified friction without slip history; fibre elements displacement-based (shear/torsion elastic, no bond slip, confinement is a factor not stirrup geometry); hysteresis rules simplified (no inner-loop memory, no cyclic strength degradation; unloading degradation opt-in per law); P-M hinge coupling is an elliptical capacity scaling (dM/dN tangent omitted), fibre sections couple inherently; energy residual is a partial caliber (trapezoidal external work vs constitutive stored+dissipated).\n",
        "\n## 局限（partial）\n\n仅框架杆件；小位移刚度（无 P-Δ/共转更新）；杆件荷载集总为等效节点荷载；简化摩擦无滑移历史；纤维单元为位移型（剪切/扭转弹性、无粘结滑移、约束为系数而非箍筋几何）；滞回规则简化（无内环记忆与循环强度退化；卸载退化按律可选）；铰 P-M 耦合为椭圆承载力缩放（省略 dM/dN 切线项），纤维截面天然耦合；能量残差为 partial 口径（梯形外力功 vs 本构储能+耗能）。\n"
    ));
    if !out.warnings.is_empty() {
        r.push_str(&trf!("\n## Warnings\n\n", "\n## 警告\n\n"));
        for w in &out.warnings {
            r.push_str(&format!("- {w}\n"));
        }
    }
    r
}

/// Fibre preview bundle for the GUI (M-phi / P-M / hysteresis
/// loop), GUI units.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FibrePreview {
    /// (phi 1/m, M kN·m)
    pub mphi: Vec<[f64; 2]>,
    pub mphi_yield: Option<[f64; 2]>,
    pub mphi_peak: Option<[f64; 2]>,
    pub mphi_ultimate: Option<[f64; 2]>,
    /// Initial stiffness EI (kN·m²).
    pub mphi_ei_knm2: f64,
    /// (N kN, M kN·m)
    pub pm: Vec<[f64; 2]>,
    pub pm_balanced: Option<[f64; 2]>,
    pub pm_n_compression_kn: f64,
    pub pm_n_tension_kn: f64,
    /// (theta rad, M kN·m) cyclic hinge loop.
    pub loop_points: Vec<[f64; 2]>,
    /// Dissipated energy of the last full cycle (J).
    pub loop_energy_j: f64,
    pub fibre_count: usize,
    pub warnings: Vec<String>,
}

/// Compute the fibre preview from the nonlinear settings (section
/// definition + hinge backbone for the loop).
pub fn fibre_preview(s: &NonlinearSettings) -> Result<FibrePreview, String> {
    s.validate_libraries()?;
    let section = s.effective_fibre()?.build_section()?;
    let axis = if s.fibre.mphi_axis == 1 { 1 } else { 2 };
    let curve = moment_curvature(
        &section,
        axis,
        s.fibre.mphi_axial_kn * 1000.0,
        s.fibre.mphi_phi_max,
        120,
    )
    .map_err(|e| format!("{e}"))?;
    let pm = pm_interaction(&section, axis, 60).map_err(|e| format!("{e}"))?;
    let bb = s.backbone(s.my_knm);
    let amp = s.hysteresis.loop_amplitude_ratio.max(0.1) * s.theta_y;
    let (loop_points, loop_energy_j) = hysteresis_loop(&bb, &s.hysteresis.params(), amp, 2, 60);
    let mut warnings = curve.warnings.clone();
    warnings.extend(pm.warnings.iter().cloned());
    Ok(FibrePreview {
        mphi: curve
            .points
            .iter()
            .map(|p| [p.phi, p.moment / 1000.0])
            .collect(),
        mphi_yield: curve.yield_point.map(|p| [p[0], p[1] / 1000.0]),
        mphi_peak: curve.peak_point.map(|p| [p[0], p[1] / 1000.0]),
        mphi_ultimate: curve.ultimate_point.map(|p| [p[0], p[1] / 1000.0]),
        mphi_ei_knm2: curve.initial_stiffness / 1000.0,
        pm: pm
            .points
            .iter()
            .map(|p| [p[0] / 1000.0, p[1] / 1000.0])
            .collect(),
        pm_balanced: pm.balanced.map(|p| [p[0] / 1000.0, p[1] / 1000.0]),
        pm_n_compression_kn: pm.n_compression / 1000.0,
        pm_n_tension_kn: pm.n_tension / 1000.0,
        loop_points: loop_points.iter().map(|p| [p[0], p[1] / 1000.0]).collect(),
        loop_energy_j,
        fibre_count: section.fibres.len(),
        warnings,
    })
}

/// Demo preset: portal frame with a gravity case, a lateral pattern case,
/// softening hinges at all ends and a slack tension-only diagonal gap
/// tie, ready to run from the Nonlinear dialog.
pub fn nonlinear_demo() -> EditModel {
    let mut m = crate::model::build_portal_edit();
    // Portal nodes in storage order: base L/R, roof L/R.
    let (base_l, roof_l, roof_r) = (m.nodes()[0].id, m.nodes()[2].id, m.nodes()[3].id);
    // DL (active, first case): gravity nodal loads at the roof; clear the
    // portal's built-in lateral load first.
    m.set_nodal_load(
        roof_l,
        NodalLoadSpec::new(0.0, 0.0, -20_000.0, 0.0, 0.0, 0.0),
    )
    .expect("demo gravity load");
    m.set_nodal_load(
        roof_r,
        NodalLoadSpec::new(0.0, 0.0, -20_000.0, 0.0, 0.0, 0.0),
    )
    .expect("demo gravity load");
    let dl = m.load_cases()[0].id;
    let push = m.add_load_case("NL-PUSH").expect("demo pattern case");
    m.set_active_case(push).expect("demo active case");
    m.set_nodal_load(
        roof_l,
        NodalLoadSpec::new(25_000.0, 0.0, 0.0, 0.0, 0.0, 0.0),
    )
    .expect("demo pattern load");
    m.set_nodal_load(
        roof_r,
        NodalLoadSpec::new(25_000.0, 0.0, 0.0, 0.0, 0.0, 0.0),
    )
    .expect("demo pattern load");
    m.set_active_case(dl).expect("demo active case");
    let settings = NonlinearSettings {
        pattern_case: push.0,
        gravity_case: dl.0,
        control_node: roof_l.0,
        target_disp: 0.15,
        steps: 40,
        my_knm: 15.0,
        theta_y: 0.004,
        residual_ratio: 0.85,
        gaps: vec![GapDef {
            node_i: base_l.0,
            node_j: roof_r.0,
            // Closure direction = −diagonal: extension of the tie
            // (roof moving +X) is −closure, engaging the tension-only gap.
            dir: [-0.8, 0.0, -0.6],
            stiffness_kn_m: 1_000.0,
            gap_mm: 5.0,
            kind: 1,
            friction_mu: 0.0,
        }],
        ..Default::default()
    };
    m.edit_loads(|d| d.nonlinear = settings)
        .expect("demo nonlinear settings");
    m
}

#[cfg(test)]
#[path = "nonlinear_tests.rs"]
mod tests;
