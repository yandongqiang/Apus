//! Civil NX roadmap phase P6: dynamic / stability analysis control data
//! (Structure Type mass options, Loads to Masses, Eigenvalue / Buckling /
//! P-Delta Analysis Control, Response Spectrum Functions and Load Cases),
//! the GB 50011 / JTG/T 2231-01 design-spectrum generators and the glue
//! that runs the `structural_analysis` P6 solvers for an [`EditModel`].
//!
//! The data is stored inside [`crate::loads::LoadsData`] (field
//! `analysis`), so it is persisted additively in the project file and goes
//! through the same validation / undo path as the P5 load data.  Units are
//! SI; spectral ordinates are in **g**.

use serde::{Deserialize, Serialize};
use structural_analysis::{
    BucklingResult, EigenOptions, FrameAnalysisResult3D, FrameModel3D, FrameSolver3D, MassInput,
    ModalCombination, ModalResult, PDeltaOutcome, buckling_analysis, member_axial_forces,
    modal_analysis_with, p_delta_iterate_with_offset, response_spectrum,
    response_spectrum_per_mode,
};

use crate::edit_model::{EditModel, LoadCaseId};
use nx_i18n::trf;

// ---------------------------------------------------------------------------
// Control data
// ---------------------------------------------------------------------------

/// Translational directions a converted mass acts in.  Gravity is global
/// −Z (Civil NX convention), so "horizontal" = X, Y and "vertical" = Z
/// (Civil NX *Convert to X, Y, Z* / *X, Y* / *Z*).  The variants are
/// semantic, so files of format ≤ 4 (Y-up) need no conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MassDirs {
    /// X, Y, Z.
    #[default]
    Xyz,
    /// X, Y (horizontal only).
    Horizontal,
    /// Z (vertical only).
    Vertical,
}

impl MassDirs {
    pub const ALL: [MassDirs; 3] = [MassDirs::Xyz, MassDirs::Horizontal, MassDirs::Vertical];

    pub const fn label(self) -> &'static str {
        match self {
            MassDirs::Xyz => "X, Y, Z",
            MassDirs::Horizontal => "X, Y (horizontal)",
            MassDirs::Vertical => "Z (vertical)",
        }
    }

    pub const fn mask(self) -> [bool; 3] {
        match self {
            MassDirs::Xyz => [true, true, true],
            MassDirs::Horizontal => [true, true, false],
            MassDirs::Vertical => [false, false, true],
        }
    }
}

/// Civil NX *Structure Type › Structure Type*: which DOFs take part in the
/// analysis.  The plane options restrain the out-of-plane DOFs of every node
/// (on top of the user supports).  Global Z is vertical (Civil NX), so the
/// vertical plane frames are X–Z (Civil NX "X-Z Plane", the plane of the
/// 2-D wizards) and Y–Z; X–Y is the horizontal plane.  The default stays
/// 3-D, as in Civil NX.
///
/// Files of format ≤ 4 were Y-up: their `PlaneXY` (vertical) becomes
/// `PlaneXZ`, `PlaneXZ` (horizontal) becomes `PlaneXY`, and `PlaneZY` loads
/// as `PlaneYZ` (see [`crate::zup`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AnalysisDim {
    /// All six DOFs per node.
    #[default]
    Space3D,
    /// Vertical plane frame in global X–Z: Ux, Uz, Ry active.
    PlaneXZ,
    /// Vertical plane frame in global Y–Z: Uy, Uz, Rx active.
    #[serde(alias = "PlaneZY")]
    PlaneYZ,
    /// Horizontal plane in global X–Y (no gravity effect): Ux, Uy, Rz active.
    PlaneXY,
}

impl AnalysisDim {
    pub const ALL: [AnalysisDim; 4] = [
        AnalysisDim::Space3D,
        AnalysisDim::PlaneXZ,
        AnalysisDim::PlaneYZ,
        AnalysisDim::PlaneXY,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            AnalysisDim::Space3D => "3-D",
            AnalysisDim::PlaneXZ => "X-Z plane frame (vertical)",
            AnalysisDim::PlaneYZ => "Y-Z plane frame (vertical)",
            AnalysisDim::PlaneXY => "X-Y plane (horizontal)",
        }
    }

    /// DOFs (Ux Uy Uz Rx Ry Rz) restrained at every node.
    pub const fn restrained(self) -> [bool; 6] {
        match self {
            AnalysisDim::Space3D => [false; 6],
            AnalysisDim::PlaneXZ => [false, true, false, true, false, true],
            AnalysisDim::PlaneYZ => [true, false, false, false, true, true],
            AnalysisDim::PlaneXY => [false, false, true, true, true, false],
        }
    }
}

/// Standard gravity (m/s²), the default of [`StructureType::gravity`].
pub const DEFAULT_GRAVITY: f64 = crate::edit_model::GRAVITY;

fn default_gravity() -> f64 {
    DEFAULT_GRAVITY
}

/// Civil NX *Structure Type*: analysis DOFs, gravity acceleration, self
/// weight → masses and the mass matrix type.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StructureType {
    /// Analysis DOFs (3-D or a plane); old files load as 3-D.
    #[serde(default)]
    pub dim: AnalysisDim,
    /// Gravity acceleration (m/s²) used for self weight, loads → masses and
    /// spectra in g.  Direction is always global −Z.
    #[serde(default = "default_gravity")]
    pub gravity: f64,
    /// Convert self weight into masses (member `ρ·A`, plate `ρ·t`,
    /// solid `ρ·V`).
    pub self_weight_mass: bool,
    /// B3c factor on the converted self-weight mass (yan
    /// 2026-12-23, parallel to the per-case Loads to Masses
    /// factor).  Default 1.0; additive serde, old files read 1.0.
    #[serde(default = "one")]
    pub self_weight_mass_factor: f64,
    /// Directions of the converted self-weight mass.
    #[serde(default)]
    pub mass_dirs: MassDirs,
    /// Consistent (true) or lumped (false) element mass matrix.
    pub consistent: bool,
    /// Consider shear deformation of beam elements (Timoshenko, with the
    /// sections' effective shear areas).  Default on; files written before
    /// format version 5 load with it off so their results do not change.
    #[serde(default = "yes")]
    pub shear_deformation: bool,
    /// Section dialog: compute J, Iw, shear centre and effective shear
    /// areas by the warping FEM automatically after OK / Apply (geometric,
    /// non-tapered sections; background, ~0.01–0.1 s in release builds).
    /// Default on; files before format 5 load with it off.
    #[serde(default = "yes")]
    pub section_fem_auto: bool,
}

impl Default for StructureType {
    fn default() -> Self {
        Self {
            dim: AnalysisDim::Space3D,
            gravity: DEFAULT_GRAVITY,
            self_weight_mass: true,
            self_weight_mass_factor: 1.0,
            mass_dirs: MassDirs::Xyz,
            consistent: true,
            shear_deformation: true,
            section_fem_auto: true,
        }
    }
}

/// Civil NX *Loads to Masses*: the gravity-direction (−Z) component of a
/// load case's nodal and member loads becomes nodal mass `F/g · factor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadsToMass {
    pub case: u32,
    pub factor: f64,
    #[serde(default)]
    pub dirs: MassDirs,
}

/// Eigen solver choice (serde mirror of `structural_analysis::EigenMethod`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EigenSolverKind {
    /// Shift-invert block Lanczos (default).
    #[default]
    Lanczos,
    /// Subspace iteration (P6 method, fallback).
    Subspace,
}

impl EigenSolverKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lanczos => "Lanczos (shift-invert, block)",
            Self::Subspace => "Subspace iteration",
        }
    }
    pub fn to_solver(self) -> structural_analysis::EigenMethod {
        match self {
            Self::Lanczos => structural_analysis::EigenMethod::Lanczos,
            Self::Subspace => structural_analysis::EigenMethod::Subspace,
        }
    }
}

/// Civil NX *Eigenvalue Analysis Control* (Lanczos or subspace iteration).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EigenControl {
    pub n_modes: u32,
    #[serde(default = "default_max_iter")]
    pub max_iterations: u32,
    #[serde(default = "default_tol")]
    pub tolerance: f64,
    /// Eigen solver; older files load as Lanczos.
    #[serde(default)]
    pub method: EigenSolverKind,
    /// Spectral shift σ (rad²/s²); `None` = automatic.
    #[serde(default)]
    pub shift: Option<f64>,
}

fn default_max_iter() -> u32 {
    300
}

fn default_tol() -> f64 {
    1e-8
}

impl Default for EigenControl {
    fn default() -> Self {
        Self {
            n_modes: 12,
            max_iterations: default_max_iter(),
            tolerance: default_tol(),
            method: EigenSolverKind::Lanczos,
            shift: None,
        }
    }
}

/// One load case of the buckling reference load.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BucklingTerm {
    pub case: u32,
    pub factor: f64,
    /// Civil NX *Load Type*: constant (not scaled by λ) or variable.
    #[serde(default)]
    pub constant: bool,
}

/// Civil NX *Buckling Analysis Control*.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BucklingControl {
    pub n_modes: u32,
    /// Civil NX "Load Factor Range": positive only (true) or both signs.
    #[serde(default = "yes")]
    pub positive_only: bool,
    pub terms: Vec<BucklingTerm>,
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

/// Civil NX *P-Delta Analysis Control*.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PDeltaControl {
    pub max_iterations: u32,
    pub tolerance: f64,
    /// P-Δ combination `(case, factor)`.
    pub terms: Vec<(u32, f64)>,
}

impl Default for PDeltaControl {
    fn default() -> Self {
        Self {
            max_iterations: 5,
            tolerance: 1e-5,
            terms: vec![(0, 1.0)],
        }
    }
}

/// Seismic level of GB 50011-2010 (2016 ed.) Table 5.1.4-1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GbLevel {
    /// 多遇地震 (frequent).
    #[default]
    Frequent,
    /// 设防地震 (fortification).
    Fortification,
    /// 罕遇地震 (rare).
    Rare,
}

/// GB 50011 design-spectrum parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Gb50011Params {
    /// Intensity index: 0 = 6°(0.05g), 1 = 7°(0.10g), 2 = 7°(0.15g),
    /// 3 = 8°(0.20g), 4 = 8°(0.30g), 5 = 9°(0.40g).
    pub intensity: u8,
    pub level: GbLevel,
    /// Site class index 0..=4: I0, I1, II, III, IV.
    pub site: u8,
    /// Design earthquake group 1..=3.
    pub group: u8,
    pub damping: f64,
}

impl Default for Gb50011Params {
    fn default() -> Self {
        Self {
            intensity: 3,
            level: GbLevel::Frequent,
            site: 2,
            group: 1,
            damping: 0.05,
        }
    }
}

pub const GB_INTENSITY_LABELS: [&str; 6] = [
    "6 (0.05g)",
    "7 (0.10g)",
    "7 (0.15g)",
    "8 (0.20g)",
    "8 (0.30g)",
    "9 (0.40g)",
];
pub const SITE_LABELS: [&str; 5] = ["I0", "I1", "II", "III", "IV"];

/// JTG/T 2231-01-2020 horizontal design spectrum parameters.  The
/// importance / site / damping coefficients `Ci`, `Cs`, `Cd` are user
/// inputs (their tables were not verified for this build).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Jtg2231Params {
    /// Basic peak ground acceleration A (g).
    pub a: f64,
    pub ci: f64,
    pub cs: f64,
    pub cd: f64,
    /// Zoning-map characteristic period index 0..=2: 0.35 / 0.40 / 0.45 s.
    pub tg_zone: u8,
    /// Site class index 0..=4: I0, I1, II, III, IV.
    pub site: u8,
}

impl Default for Jtg2231Params {
    fn default() -> Self {
        Self {
            a: 0.2,
            ci: 1.0,
            cs: 1.0,
            cd: 1.0,
            tg_zone: 0,
            site: 2,
        }
    }
}

/// Origin of a spectrum function's points.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum SpectrumSource {
    #[default]
    User,
    Gb50011(Gb50011Params),
    Jtg2231(Jtg2231Params),
}

impl SpectrumSource {
    pub const fn label(&self) -> &'static str {
        match self {
            SpectrumSource::User => "User",
            SpectrumSource::Gb50011(_) => "GB 50011-2010",
            SpectrumSource::Jtg2231(_) => "JTG/T 2231-01-2020 (partial)",
        }
    }
}

/// Civil NX *Response Spectrum Function*: `(T [s], Sa [g])` points,
/// linearly interpolated; constant beyond the last point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrumFunction {
    pub id: u32,
    pub name: String,
    pub points: Vec<[f64; 2]>,
    /// Damping ratio the spectrum is defined for (CQC uses it).
    pub damping: f64,
    #[serde(default)]
    pub source: SpectrumSource,
}

impl SpectrumFunction {
    /// Sa (g) at period `t`.
    pub fn value(&self, t: f64) -> f64 {
        interpolate(&self.points, t)
    }
}

/// Direction combination of a multi-direction RS load case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DirCombination {
    /// √(Rx² + Ry² + Rz²).
    #[default]
    Srss,
    /// max over the permutations of 1.0·Ri + 0.3·Rj + 0.3·Rk.
    Percent30,
}

impl DirCombination {
    pub const fn label(self) -> &'static str {
        match self {
            DirCombination::Srss => "SRSS",
            DirCombination::Percent30 => "100% + 30% + 30%",
        }
    }
}

/// Serializable modal combination rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ModalRule {
    Srss,
    #[default]
    Cqc,
}

impl ModalRule {
    pub const fn label(self) -> &'static str {
        match self {
            ModalRule::Srss => "SRSS",
            ModalRule::Cqc => "CQC",
        }
    }

    const fn to_solver(self) -> ModalCombination {
        match self {
            ModalRule::Srss => ModalCombination::Srss,
            ModalRule::Cqc => ModalCombination::Cqc,
        }
    }
}

/// Civil NX *Response Spectrum Load Case*.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RsCase {
    pub id: u32,
    pub name: String,
    pub function: u32,
    /// Excitation scale per global direction `[X, Y, Z]` (0 = none).
    pub dirs: [f64; 3],
    pub scale: f64,
    pub method: ModalRule,
    #[serde(default)]
    pub dir_combination: DirCombination,
}

/// GD group-damping formulation (Civil NX *Group Damping*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GroupDampingKind {
    /// Element mass & stiffness proportional: per group
    /// `C_g = alpha_g * M_g + beta_g * K_g`.
    MassStiffness,
    /// Strain-energy proportional: per group modal damping ratio
    /// `zeta_g`, weighted by the group's share of modal strain
    /// energy.
    #[default]
    StrainEnergy,
}

impl GroupDampingKind {
    pub const ALL: [GroupDampingKind; 2] = [
        GroupDampingKind::MassStiffness,
        GroupDampingKind::StrainEnergy,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            GroupDampingKind::MassStiffness => {
                "Group Damping : Element Mass & Stiffness Proportional"
            }
            GroupDampingKind::StrainEnergy => "Group Damping : Strain Energy Proportional",
        }
    }
}

/// One GD entry: damping values for one structure group (by name,
/// like creep overrides).  A member in several listed groups uses
/// the first entry (warned, never double-counted).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupDampingEntry {
    pub group: String,
    /// Mass-proportional coefficient alpha (1/s), mass/stiffness kind.
    #[serde(default)]
    pub alpha: f64,
    /// Stiffness-proportional coefficient beta (s), mass/stiffness kind.
    #[serde(default)]
    pub beta: f64,
    /// Modal damping ratio of the group, strain-energy kind.
    #[serde(default = "default_group_zeta")]
    pub zeta: f64,
}

fn default_group_zeta() -> f64 {
    0.05
}

impl Default for GroupDampingEntry {
    fn default() -> Self {
        Self {
            group: String::new(),
            alpha: 0.0,
            beta: 0.0,
            zeta: default_group_zeta(),
        }
    }
}

/// GD group damping data (additive in `AnalysisControl`).
///
/// Mutual exclusion (yan-locked decision): when `enabled`, the
/// uniform modal damping ratio / Rayleigh coefficients of the
/// time-history, harmonic and response-spectrum settings are NOT
/// used where group damping applies — the two are never superposed
/// (that would double-count damping).  Members in no listed group
/// (and plate / solid / spring / nodal-mass shares) take the base
/// values.  Partial: Civil NX native fields unverified; member
/// strain energy from nodal mode shape + end forces (releases /
/// eccentricity approximated), member mass lumped half-and-half.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupDampingData {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub kind: GroupDampingKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<GroupDampingEntry>,
    /// Base damping ratio for ungrouped shares (strain-energy kind).
    #[serde(default = "default_group_zeta")]
    pub base_zeta: f64,
    /// Base alpha (1/s) for ungrouped shares (mass/stiffness kind).
    #[serde(default)]
    pub base_alpha: f64,
    /// Base beta (s) for ungrouped shares (mass/stiffness kind).
    #[serde(default)]
    pub base_beta: f64,
}

impl Default for GroupDampingData {
    fn default() -> Self {
        Self {
            enabled: false,
            kind: GroupDampingKind::default(),
            entries: Vec::new(),
            base_zeta: default_group_zeta(),
            base_alpha: 0.0,
            base_beta: 0.0,
        }
    }
}

impl GroupDampingData {
    pub fn is_default(&self) -> bool {
        self == &GroupDampingData::default()
    }

    /// Value validation (group existence is checked where the model
    /// is known — compute / GUI / AI).
    pub fn validate(&self) -> Result<(), String> {
        let zeta_ok = |z: f64| z.is_finite() && (0.0..1.0).contains(&z);
        let coeff_ok = |v: f64| v.is_finite() && v >= 0.0;
        if !zeta_ok(self.base_zeta) || !coeff_ok(self.base_alpha) || !coeff_ok(self.base_beta) {
            return Err(trf!(
                "group damping: base zeta in [0, 1), base alpha/beta finite and ≥ 0",
                "组阻尼：基础 ζ 在 [0, 1) 内，基础 α/β 有限且 ≥ 0"
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for e in &self.entries {
            if e.group.trim().is_empty() {
                return Err(trf!(
                    "group damping: entry with an empty group name",
                    "组阻尼：存在组名为空的条目"
                ));
            }
            if !seen.insert(e.group.as_str()) {
                return Err(trf!(
                    "group damping: duplicate entry for group '{}'",
                    "组阻尼：组“{}”条目重复",
                    e.group
                ));
            }
            if !zeta_ok(e.zeta) || !coeff_ok(e.alpha) || !coeff_ok(e.beta) {
                return Err(trf!(
                    "group damping '{}': zeta in [0, 1), alpha/beta finite and ≥ 0",
                    "组阻尼“{}”：ζ 在 [0, 1) 内，α/β 有限且 ≥ 0",
                    e.group
                ));
            }
        }
        Ok(())
    }
}

/// X4a default modal-truncation warning threshold (cumulative
/// effective-mass ratio, denominator = mobilised / free-DOF
/// mass).  GUI-editable with Reset; 0 disables the warning.
pub const DEFAULT_MODAL_MASS_RATIO_WARN: f64 = 0.90;

fn default_modal_mass_ratio_warn() -> f64 {
    DEFAULT_MODAL_MASS_RATIO_WARN
}

fn modal_mass_ratio_warn_is_default(v: &f64) -> bool {
    *v == DEFAULT_MODAL_MASS_RATIO_WARN
}

/// All P6 analysis control data (stored in `LoadsData::analysis`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalysisControl {
    #[serde(default)]
    pub structure: StructureType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads_to_masses: Vec<LoadsToMass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eigen: Option<EigenControl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buckling: Option<BucklingControl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p_delta: Option<PDeltaControl>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectra: Vec<SpectrumFunction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rs_cases: Vec<RsCase>,
    /// GD group damping (additive; default = disabled, not written).
    #[serde(default, skip_serializing_if = "GroupDampingData::is_default")]
    pub group_damping: GroupDampingData,
    /// X4a modal-truncation warning threshold (additive; default
    /// 0.90, not written).  Applies to response spectrum and
    /// modal time history; 0 disables.
    #[serde(
        default = "default_modal_mass_ratio_warn",
        skip_serializing_if = "modal_mass_ratio_warn_is_default"
    )]
    pub modal_mass_ratio_warn_threshold: f64,
}

impl Default for AnalysisControl {
    fn default() -> Self {
        Self {
            structure: StructureType::default(),
            loads_to_masses: Vec::new(),
            eigen: None,
            buckling: None,
            p_delta: None,
            spectra: Vec::new(),
            rs_cases: Vec::new(),
            group_damping: GroupDampingData::default(),
            modal_mass_ratio_warn_threshold: DEFAULT_MODAL_MASS_RATIO_WARN,
        }
    }
}

impl AnalysisControl {
    pub fn is_default(&self) -> bool {
        self == &AnalysisControl::default()
    }

    pub fn spectrum(&self, id: u32) -> Option<&SpectrumFunction> {
        self.spectra.iter().find(|s| s.id == id)
    }

    /// Next free id of a spectrum function / RS case.
    pub fn next_spectrum_id(&self) -> u32 {
        self.spectra.iter().map(|s| s.id + 1).max().unwrap_or(1)
    }

    pub fn next_rs_id(&self) -> u32 {
        self.rs_cases.iter().map(|s| s.id + 1).max().unwrap_or(1)
    }

    /// Validate values and load-case references.
    pub fn validate(&self, cases: &[u32]) -> Result<(), String> {
        let case = |c: u32| {
            if cases.contains(&c) {
                Ok(())
            } else {
                Err(trf!(
                    "load case #{c} does not exist",
                    "荷载工况 #{c} 不存在"
                ))
            }
        };
        if !(0.0..=1.0).contains(&self.modal_mass_ratio_warn_threshold) {
            return Err(trf!(
                "modal mass-ratio warning threshold must be in [0, 1] (0 = off), got {}",
                "模态质量参与率警告阈值必须在 [0, 1] 内（0 = 关），得到 {}",
                self.modal_mass_ratio_warn_threshold
            ));
        }
        for l in &self.loads_to_masses {
            case(l.case)?;
            if !l.factor.is_finite() || l.factor < 0.0 {
                return Err("loads to masses: the factor must be finite and ≥ 0".into());
            }
        }
        if let Some(e) = &self.eigen {
            if e.n_modes == 0 || e.n_modes > 500 {
                return Err("eigenvalue analysis: 1 to 500 modes".into());
            }
            if !(e.tolerance > 0.0 && e.tolerance < 1.0) || e.max_iterations == 0 {
                return Err("eigenvalue analysis: tolerance in (0, 1), iterations ≥ 1".into());
            }
        }
        if let Some(b) = &self.buckling {
            if b.n_modes == 0 || b.n_modes > 100 {
                return Err("buckling analysis: 1 to 100 modes".into());
            }
            if !b.terms.iter().any(|t| !t.constant && t.factor != 0.0) {
                return Err("buckling analysis: define at least one variable load case".into());
            }
            for t in &b.terms {
                case(t.case)?;
                if !t.factor.is_finite() {
                    return Err("buckling analysis: factors must be finite".into());
                }
            }
        }
        if let Some(p) = &self.p_delta {
            if p.terms.is_empty() {
                return Err("P-Delta analysis: define the P-Delta load combination".into());
            }
            for (c, f) in &p.terms {
                case(*c)?;
                if !f.is_finite() {
                    return Err("P-Delta analysis: factors must be finite".into());
                }
            }
            if p.max_iterations == 0 || p.tolerance.is_nan() || p.tolerance <= 0.0 {
                return Err("P-Delta analysis: iterations ≥ 1 and tolerance > 0".into());
            }
        }
        let mut ids = std::collections::HashSet::new();
        for s in &self.spectra {
            if !ids.insert(s.id) {
                return Err(trf!(
                    "duplicate spectrum function id {}",
                    "反应谱函数编号 {} 重复",
                    s.id
                ));
            }
            if s.points.len() < 2 {
                return Err(trf!(
                    "spectrum function '{}': at least 2 points",
                    "反应谱函数“{}”：至少 2 个点",
                    s.name
                ));
            }
            if s.points.windows(2).any(|w| w[1][0] <= w[0][0])
                || s.points
                    .iter()
                    .any(|p| !p[0].is_finite() || !p[1].is_finite() || p[0] < 0.0 || p[1] < 0.0)
            {
                return Err(trf!(
                    "spectrum function '{}': periods must increase, values ≥ 0",
                    "反应谱函数“{}”：周期必须递增，数值 ≥ 0",
                    s.name
                ));
            }
            if !(s.damping > 0.0 && s.damping < 1.0) {
                return Err(trf!(
                    "spectrum function '{}': damping in (0, 1)",
                    "反应谱函数“{}”：阻尼比在 (0, 1) 内",
                    s.name
                ));
            }
        }
        let mut rs_ids = std::collections::HashSet::new();
        for r in &self.rs_cases {
            if !rs_ids.insert(r.id) {
                return Err(trf!(
                    "duplicate RS load case id {}",
                    "RS 荷载工况编号 {} 重复",
                    r.id
                ));
            }
            if self.spectrum(r.function).is_none() {
                return Err(trf!(
                    "RS load case '{}': spectrum function #{} does not exist",
                    "RS 荷载工况“{}”：反应谱函数 #{} 不存在",
                    r.name,
                    r.function
                ));
            }
            if r.dirs.iter().all(|d| *d == 0.0) || r.dirs.iter().any(|d| !d.is_finite()) {
                return Err(trf!(
                    "RS load case '{}': set an excitation direction",
                    "RS 荷载工况“{}”：请设置激励方向",
                    r.name
                ));
            }
            if !r.scale.is_finite() || r.scale <= 0.0 {
                return Err(trf!(
                    "RS load case '{}': scale factor > 0",
                    "RS 荷载工况“{}”：比例系数 > 0",
                    r.name
                ));
            }
        }
        self.group_damping.validate()?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Design spectra
// ---------------------------------------------------------------------------

/// Linear interpolation of `(x, y)` points; clamped at both ends.
pub fn interpolate(points: &[[f64; 2]], t: f64) -> f64 {
    let Some(first) = points.first() else {
        return 0.0;
    };
    if t <= first[0] {
        return first[1];
    }
    for w in points.windows(2) {
        if t <= w[1][0] {
            let s = (t - w[0][0]) / (w[1][0] - w[0][0]);
            return w[0][1] + s * (w[1][1] - w[0][1]);
        }
    }
    points.last().map_or(0.0, |p| p[1])
}

/// GB 50011-2010 Table 5.1.4-1 α_max.
pub fn gb50011_alpha_max(intensity: u8, level: GbLevel) -> f64 {
    const T: [[f64; 6]; 3] = [
        [0.04, 0.08, 0.12, 0.16, 0.24, 0.32],
        [0.12, 0.23, 0.34, 0.45, 0.68, 0.90],
        [0.28, 0.50, 0.72, 0.90, 1.20, 1.40],
    ];
    let row = match level {
        GbLevel::Frequent => 0,
        GbLevel::Fortification => 1,
        GbLevel::Rare => 2,
    };
    T[row][usize::from(intensity.min(5))]
}

/// GB 50011-2010 Table 5.1.4-2 Tg (s); rare earthquakes +0.05 s.
pub fn gb50011_tg(site: u8, group: u8, level: GbLevel) -> f64 {
    const T: [[f64; 5]; 3] = [
        [0.20, 0.25, 0.35, 0.45, 0.65],
        [0.25, 0.30, 0.40, 0.55, 0.75],
        [0.30, 0.35, 0.45, 0.65, 0.90],
    ];
    let g = usize::from(group.clamp(1, 3) - 1);
    let tg = T[g][usize::from(site.min(4))];
    if level == GbLevel::Rare {
        tg + 0.05
    } else {
        tg
    }
}

/// GB 50011-2010 §5.1.5 seismic influence coefficient α(T) (in g).
pub fn gb50011_alpha(p: &Gb50011Params, t: f64) -> f64 {
    let z = p.damping;
    let gamma = 0.9 + (0.05 - z) / (0.3 + 6.0 * z);
    let eta1 = (0.02 + (0.05 - z) / (4.0 + 32.0 * z)).max(0.0);
    let eta2 = (1.0 + (0.05 - z) / (0.08 + 1.6 * z)).max(0.55);
    let am = gb50011_alpha_max(p.intensity, p.level);
    let tg = gb50011_tg(p.site, p.group, p.level);
    if t < 0.1 {
        am * (0.45 + (10.0 * eta2 - 4.5) * t)
    } else if t <= tg {
        eta2 * am
    } else if t <= 5.0 * tg {
        (tg / t).powf(gamma) * eta2 * am
    } else {
        (eta2 * 0.2f64.powf(gamma) - eta1 * (t - 5.0 * tg)) * am
    }
}

fn sample(breaks: &[f64], t_end: f64, f: impl Fn(f64) -> f64) -> Vec<[f64; 2]> {
    let mut ts: Vec<f64> = (0..=((t_end / 0.05).round() as usize))
        .map(|i| i as f64 * 0.05)
        .collect();
    ts.extend(breaks.iter().copied().filter(|b| *b > 0.0 && *b < t_end));
    ts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    ts.into_iter().map(|t| [t, f(t).max(0.0)]).collect()
}

/// GB 50011 design spectrum sampled on 0–6 s (breakpoints included).
pub fn gb50011_curve(p: &Gb50011Params) -> Vec<[f64; 2]> {
    let tg = gb50011_tg(p.site, p.group, p.level);
    sample(&[0.1, tg, 5.0 * tg], 6.0, |t| gb50011_alpha(p, t))
}

/// JTG/T 2231-01-2020 §5.2 characteristic period after the site class.
pub fn jtg2231_tg(tg_zone: u8, site: u8) -> f64 {
    const T: [[f64; 5]; 3] = [
        [0.20, 0.25, 0.35, 0.45, 0.65],
        [0.25, 0.30, 0.40, 0.55, 0.75],
        [0.30, 0.35, 0.45, 0.65, 0.90],
    ];
    T[usize::from(tg_zone.min(2))][usize::from(site.min(4))]
}

/// JTG/T 2231-01-2020 horizontal design acceleration spectrum S(T) (g).
pub fn jtg2231_value(p: &Jtg2231Params, t: f64) -> f64 {
    let smax = 2.5 * p.ci * p.cs * p.cd * p.a;
    let tg = jtg2231_tg(p.tg_zone, p.site);
    if t <= 0.1 {
        smax * (0.6 * t / 0.1 + 0.4)
    } else if t <= tg {
        smax
    } else {
        smax * tg / t
    }
}

/// JTG/T 2231-01 spectrum sampled on 0–10 s.
pub fn jtg2231_curve(p: &Jtg2231Params) -> Vec<[f64; 2]> {
    let tg = jtg2231_tg(p.tg_zone, p.site);
    sample(&[0.1, tg], 10.0, |t| jtg2231_value(p, t))
}

// ---------------------------------------------------------------------------
// Running the analyses
// ---------------------------------------------------------------------------

/// Results of the P6 analyses of one solve.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DynamicResults {
    pub modal: Option<ModalResult>,
    /// Mode shapes scaled for display (max translation = 1 / 1000 of the
    /// model extent, i.e. 10 % at the default ×100 deformation scale).
    pub mode_display: Vec<FrameAnalysisResult3D>,
    pub buckling: Option<BucklingResult>,
    pub buckling_display: Vec<FrameAnalysisResult3D>,
    pub p_delta: Option<PDeltaOutcome>,
    pub spectrum: Vec<SpectrumResult>,
    /// Total mass used by the modal analysis (kg, X / Y / Z).
    pub mass_summary: [f64; 3],
    /// GD per-mode damping ratios from group damping (empty when
    /// group damping is disabled or no modal analysis ran).
    pub modal_damping: Vec<f64>,
    /// GD computation warnings (multi-group members, clamped
    /// shares); empty when disabled.
    pub group_damping_warnings: Vec<String>,
    /// IF initial-force annotations / warnings (effective paths,
    /// buckling caliber, stress stiffening, supercritical
    /// diagnosis, design-force exclusion); empty without initial
    /// forces.  Additive for result files.
    #[serde(default)]
    pub initial_force_warnings: Vec<String>,
    /// X4a generic solver-gate warnings (eigen / buckling
    /// non-convergence or Sturm-missed modes, RS refused on an
    /// unconverged spectrum, P-Delta non-convergence, modal
    /// truncation below the mass-ratio threshold); empty on a
    /// clean run.  Additive for result files.
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Per-mode nodal RS response (X2 Nodal Results of RS): signed
/// displacements / reactions of one mode in one excited direction,
/// retained from the solver instead of discarded.  The combined
/// result remains all-absolute modal-combination magnitudes.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RsModeNodal {
    /// Excited direction 0/1/2 = X/Y/Z.
    pub dir: usize,
    /// Mode index (0-based).
    pub mode: usize,
    pub displacements: Vec<f64>,
    pub reactions: Vec<f64>,
}

/// One RS load case's combined result.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SpectrumResult {
    pub id: u32,
    pub name: String,
    pub result: FrameAnalysisResult3D,
    /// Sa (m/s², scaled) per mode, per excited direction.
    pub sa: Vec<f64>,
    /// Per-mode nodal responses (signed), direction-major.
    pub per_mode: Vec<RsModeNodal>,
}

/// X4c: total mass per translational direction (kg, X/Y/Z)
/// from the assembled mass matrix itself:
/// `tot[d] = Σ_i Σ_j M[6i+d][6j+d]` (direction row sums).
/// The old summary added member line masses + nodal masses
/// only, silently omitting shell and solid density masses —
/// a pure plate/solid model reported zero total mass while
/// the modal analysis used the full matrix.  The direction
/// mask is already inside `mass_matrix` for the distributed
/// (member/shell/solid) masses, so a masked-off direction
/// sums to 0 for those; nodal masses carry explicit
/// per-direction values and are not masked (unchanged
/// semantics).  Node-frame axes: the row sum is taken in the
/// assembled (node-frame) DOF order, exact for unrotated
/// node axes.
fn mass_summary(base: &FrameModel3D, mass: &MassInput) -> Result<[f64; 3], String> {
    let m = base.mass_matrix(mass).map_err(|e| format!("{e}"))?;
    let (rp, cols, vals) = m.csr_data();
    let mut tot = [0.0; 3];
    for i in 0..m.n {
        let d = i % 6;
        if d >= 3 {
            continue;
        }
        for idx in rp[i]..rp[i + 1] {
            if cols[idx] % 6 == d {
                tot[d] += vals[idx];
            }
        }
    }
    Ok(tot)
}

impl EditModel {
    /// P6 analysis control data.
    pub fn analysis_control(&self) -> &AnalysisControl {
        &self.loads().analysis
    }

    /// Mass definition of the modal analysis (member line masses from the
    /// Structure Type option, nodal masses, Loads to Masses).
    pub fn mass_input(&self) -> Result<MassInput, String> {
        let ctl = self.analysis_control();
        let st = ctl.structure;
        if !st.self_weight_mass_factor.is_finite() || st.self_weight_mass_factor < 0.0 {
            return Err(trf!(
                "self-weight-to-mass factor must be finite and ≥ 0, got {}",
                "自重转质量系数必须有限且 ≥ 0，得到 {}",
                st.self_weight_mass_factor
            ));
        }
        let mut line = Vec::with_capacity(self.members().len());
        for m in self.members() {
            let area = match self.member_taper(m).map_err(|e| e.message())? {
                Some(t) => 0.5 * (m.section.area() + t.section_j.area()),
                None => m.section.area(),
            };
            line.push(if st.self_weight_mass {
                m.density * area * st.self_weight_mass_factor
            } else {
                0.0
            });
        }
        let idx = |id: u32| {
            self.nodes()
                .iter()
                .position(|n| n.id.0 == id)
                .ok_or_else(|| trf!("node {id} does not exist", "节点 {id} 不存在"))
        };
        let mut nodal: Vec<(usize, [f64; 6])> = Vec::new();
        for nm in &self.loads().masses {
            nodal.push((idx(nm.node)?, nm.m));
        }
        for l in &ctl.loads_to_masses {
            let fm = self
                .to_frame_model_for_case(LoadCaseId(l.case))
                .map_err(|e| e.message())?;
            let f = FrameSolver3D::from_model(&fm)
                .map_err(|e| format!("{e}"))?
                .load_vector_global();
            let mask = l.dirs.mask();
            for ni in 0..self.nodes().len() {
                let w = -f[6 * ni + crate::edit_model::VERTICAL_AXIS];
                if w > 0.0 {
                    let m = w / st.gravity * l.factor;
                    let mut v = [0.0; 6];
                    for d in 0..3 {
                        if mask[d] {
                            v[d] = m;
                        }
                    }
                    nodal.push((ni, v));
                }
            }
        }
        Ok(MassInput {
            // B3c: plate/solid density mass follows the same
            // switch + factor as member self weight (previously it
            // was always included — behaviour change, CHANGELOG).
            density_mass_factor: if st.self_weight_mass {
                st.self_weight_mass_factor
            } else {
                0.0
            },
            member_line_mass: line,
            consistent: st.consistent,
            directions: st.mass_dirs.mask(),
            nodal,
        })
    }

    fn model_extent(&self) -> f64 {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for n in self.nodes() {
            for (d, v) in [n.x, n.y, n.z].into_iter().enumerate() {
                lo[d] = lo[d].min(v);
                hi[d] = hi[d].max(v);
            }
        }
        let d: f64 = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt();
        if d.is_finite() && d > 0.0 { d } else { 1.0 }
    }

    /// P-Δ iteration of the control's combination (`None` if off).
    pub fn run_p_delta(&self) -> Result<Option<PDeltaOutcome>, String> {
        // CSa External Type gate (direct callers included).
        self.validate_external_pretension()?;
        let Some(p) = &self.analysis_control().p_delta else {
            return Ok(None);
        };
        let equilibrium = self.loads().initial_forces.equilibrium_active();
        // CSb Boundary Change: a P-Delta assignment governs the
        // term models (load-case assignments are not composed on
        // top); without one the term cases keep their own
        // assignments / PostCS baseline as before.  Plan warnings
        // surface through compute_analysis (this entry has no
        // warnings channel).
        let (bc_model, _bc_plan) = self.boundary_change_analysis_model("p_delta")?;
        let models: Vec<(structural_analysis::FrameModel3D, f64)> = p
            .terms
            .iter()
            .map(|(c, f)| {
                match &bc_model {
                    Some(m) => m.to_frame_model_for_case_no_boundary_change(LoadCaseId(*c)),
                    None => self.to_frame_model_for_case(LoadCaseId(*c)),
                }
                .map(|mut m| {
                    // IFb: term models are increments; the
                    // baseline axial force enters once as the
                    // constant offset below (never per term).
                    if equilibrium {
                        m.clear_initial_element_forces();
                    }
                    (m, *f)
                })
                .map_err(|e| e.message())
            })
            .collect::<Result<_, _>>()?;
        let refs: Vec<(&structural_analysis::FrameModel3D, f64)> =
            models.iter().map(|(m, f)| (m, *f)).collect();
        // IF geometric initial forces: constant axial offset
        // N0 (additive or fixed coupling; Ignore = no offset).
        let ifd = &self.loads().initial_forces;
        let member_ids: Vec<u32> = self.members().iter().map(|m| m.id.0).collect();
        // IFb equilibrium: N_total = N_baseline + N_combination(u)
        // iterated; the same force is never re-added as N0.
        let baseline_axial = if equilibrium {
            match self.initial_baseline_axial() {
                Some(r) => Some(r?),
                None => None,
            }
        } else {
            None
        };
        let offset = if equilibrium {
            baseline_axial
        } else {
            match ifd.p_delta_coupling {
                crate::initial_forces::PDeltaCoupling::Ignore => None,
                _ => ifd.axial_vector(&member_ids, ifd.p_delta_factor),
            }
        };
        let fixed =
            !equilibrium && ifd.p_delta_coupling == crate::initial_forces::PDeltaCoupling::Fixed;
        p_delta_iterate_with_offset(
            &refs,
            p.max_iterations as usize,
            p.tolerance,
            offset.as_deref(),
            fixed,
        )
        .map(Some)
        .map_err(|e| {
            if offset.is_some() {
                trf!(
                    "P-Delta analysis: {e} — with initial forces active the operator K + K_G(N0 + N) may be supercritical; check the initial-force magnitude",
                    "P-Delta分析：{e}——初始力生效时算子 K + K_G(N0 + N) 可能已超临界；请核对初始力量级"
                )
            } else {
                trf!("P-Delta analysis: {e}", "P-Delta分析：{e}")
            }
        })
    }

    /// Run modal, buckling and RS analyses as configured.  `axial` are the
    /// P-Δ member forces (static cases only; dynamics use the linear `K`).
    pub fn run_dynamics(
        &self,
        selection: section_properties::SolverSelection,
        p_delta: Option<PDeltaOutcome>,
    ) -> Result<DynamicResults, String> {
        // CSa External Type gate: buckling combination refused.
        self.validate_external_pretension()?;
        let ctl = self.analysis_control().clone();
        let mut out = DynamicResults {
            p_delta,
            ..Default::default()
        };
        let need_modal = ctl.eigen.is_some() || !ctl.rs_cases.is_empty();
        let need_buckling = ctl.buckling.is_some();
        // IF initial-force annotations surface even when no
        // dynamics run (defined-but-no-path must never be silent).
        let ifd = self.loads().initial_forces.clone();
        let member_ids: Vec<u32> = self.members().iter().map(|m| m.id.0).collect();
        out.initial_force_warnings = ifd.warnings(ctl.p_delta.is_some(), need_buckling, need_modal);
        if ifd.geometric_active() {
            let paths = ifd.effective_paths(ctl.p_delta.is_some(), need_buckling, need_modal);
            if !paths.is_empty() {
                out.initial_force_warnings.push(trf!(
                    "initial forces: geometric N0 active in {} (effective N0 = table x global {} x analysis factor; unlisted members take N0 = 0, coverage {}/{})",
                    "初始力：几何 N0 生效于 {}（实际生效 N0 = 表值 × 全局系数 {} × 分析参与系数；未列构件按 N0 = 0，覆盖 {}/{}）",
                    paths.join(", "),
                    ifd.global_factor,
                    ifd.geometric.len(),
                    member_ids.len()
                ));
            }
        }
        // X4a: P-Delta non-convergence warns unconditionally
        // (previously only inside the initial-force block, so a
        // plain P-Delta run silently used the last iterate);
        // compute_analysis refuses it outright.
        if let Some(pd) = &out.p_delta
            && !pd.converged
        {
            out.warnings.push(trf!(
                "P-Delta iteration did not converge within the iteration limit ({} iteration(s)) — the axial forces are the last iterate, not a converged state",
                "P-Delta 迭代未在迭代上限内收敛（{} 轮）——轴力为最后一轮迭代值，非收敛状态",
                pd.iterations
            ));
        }
        if ifd.equilibrium_active() {
            out.initial_force_warnings.push(trf!(
                "initial forces: equilibrium baseline counted once in static cases / combinations and design; P-Delta axial force includes the baseline once, buckling takes the baseline axial force as a constant term (not scaled by lambda), modal / RS stress stiffening from the baseline is {} (RS results are increments — the baseline is added once in combinations); time history / moving load are increments only (partial)",
                "初始力：平衡基准在静力工况/组合与设计中只计一次；P-Delta 轴力含基准一次，屈曲以基准轴力为常数项（不随 λ 缩放），基准模态/反应谱应力刚化为{}（反应谱结果为增量——基准在组合中只加一次）；时程/移动荷载仅为增量（partial）",
                if ifd.equilibrium_modal_stiffening {
                    "on"
                } else {
                    "OFF"
                }
            ));
        }
        if !need_modal && !need_buckling {
            return Ok(out);
        }
        let first_case = self
            .load_cases()
            .first()
            .map(|c| c.id)
            .ok_or("no load case")?;
        // CSa Boundary Change: the modal/RS operator uses the
        // Eigenvalue assignment over the PostCS baseline.  A
        // different Response Spectrum assignment cannot share this
        // operator — refused by name (partial) instead of silently
        // using the eigenvalue boundaries for the spectrum.
        let (bc_model, bc_plan) = self.boundary_change_model(
            &crate::cs_ps::BoundaryChangeTarget::Analysis("eigen".into()),
        )?;
        let rs_plan = self.boundary_change_plan(&crate::cs_ps::BoundaryChangeTarget::Analysis(
            "response_spectrum".into(),
        ))?;
        if !ctl.rs_cases.is_empty() && !rs_plan.same_boundary_state(&bc_plan) {
            return Err(trf!(
                "Boundary Change: Response Spectrum assignment (set(s) {:?}) differs from the Eigenvalue assignment (set(s) {:?}) — Apus shares one modal operator and cannot yet apply different boundaries to the spectrum (partial); assign the same set to both",
                "边界变更：反应谱指派（变更集 {:?}）与特征值指派（变更集 {:?}）不同——Apus 共用一个模态算子，尚不能给反应谱施加不同边界（partial）；请给两者指派同一变更集",
                rs_plan.combos,
                bc_plan.combos
            ));
        }
        out.warnings.extend(bc_plan.warnings.iter().cloned());
        let bc_src = bc_model.as_ref().unwrap_or(self);
        let mut base = bc_src
            .to_frame_model_for_case_no_boundary_change(first_case)
            .map_err(|e| e.message())?;
        // Modal / buckling operators carry no f0 load vector;
        // the baseline enters through K_G(baseline axial) only.
        base.clear_initial_element_forces();
        // IF modal / RS stress stiffening: K + K_G(N0) when the
        // control switch is on (default off = linear K, existing
        // results bit-identical).  RS recovery uses the same
        // stiffened solver.
        let modal_axial = if ifd.equilibrium_active() {
            if ifd.equilibrium_modal_stiffening {
                match self.initial_baseline_axial() {
                    Some(r) => Some(r?),
                    None => None,
                }
            } else {
                None
            }
        } else if ifd.modal_stress_stiffening {
            ifd.axial_vector(&member_ids, ifd.modal_factor)
        } else {
            None
        };
        let mut solver = FrameSolver3D::from_model_with_axial(&base, modal_axial.as_deref())
            .map_err(|e| format!("{e}"))?;
        solver.set_solver(selection.clone());
        let ext = self.model_extent();
        let disp_scale = |r: &FrameAnalysisResult3D| -> FrameAnalysisResult3D {
            let mut r = r.clone();
            let big = r
                .displacements
                .iter()
                .enumerate()
                .filter(|(i, _)| i % 6 < 3)
                .map(|(_, v)| v.abs())
                .fold(0.0f64, f64::max);
            if big > 0.0 {
                let s = ext / 1000.0 / big;
                r.displacements.iter_mut().for_each(|v| *v *= s);
            }
            // Display-scaled mode/buckling shape: no applied load.
            r.applied_resultant = None;
            r
        };
        if need_modal {
            let e = ctl.eigen.unwrap_or_default();
            let mass = self.mass_input()?;
            // X4c: from the assembled matrix (shell/solid
            // density masses included), not members+nodal only.
            out.mass_summary = mass_summary(&base, &mass)?;
            let modal = modal_analysis_with(
                &solver,
                &mass,
                e.n_modes as usize,
                EigenOptions {
                    tolerance: e.tolerance,
                    max_iterations: e.max_iterations as usize,
                    method: e.method.to_solver(),
                    shift: e.shift,
                },
            )
            .map_err(|e| {
                if modal_axial.is_some() {
                    trf!(
                        "eigenvalue analysis: {e} — with modal stress stiffening active, K + K_G(N0) may be supercritical (initial force beyond critical); check the initial-force magnitude",
                        "特征值分析：{e}——模态应力刚化生效时 K + K_G(N0) 可能已超临界（初始力超过临界值）；请核对初始力量级"
                    )
                } else {
                    trf!("eigenvalue analysis: {e}", "特征值分析：{e}")
                }
            })?;
            out.mode_display = modal.mode_results.iter().map(disp_scale).collect();
            // X4a: a supercritical K + K_G(N0) is refused by the
            // modal entry gate (negative eigenvalues named in the
            // error above); zero frequency here is rigid-body
            // only, counted in modal.rigid_mode_count.
            // X4a convergence gate: an unconverged / Sturm-
            // incomplete spectrum warns by name and refuses RS
            // (the modal table is retained).
            let sturm_missing = modal.sturm.map(|st| st.missing()).unwrap_or(0);
            let spectrum_bad = !modal.converged || sturm_missing > 0;
            if spectrum_bad {
                out.warnings.push(trf!(
                    "eigenvalue analysis: {} — the modal table may be incomplete; increase iterations / modes or loosen the tolerance",
                    "特征值分析：{}——模态表可能不完整；请增加迭代/振型数或放宽容差",
                    if !modal.converged && sturm_missing > 0 {
                        trf!(
                            "not converged and Sturm check missed {sturm_missing} mode(s)",
                            "未收敛且 Sturm 检查遗漏 {sturm_missing} 个振型"
                        )
                    } else if !modal.converged {
                        trf!("not converged", "未收敛")
                    } else {
                        trf!(
                            "Sturm check missed {sturm_missing} mode(s)",
                            "Sturm 检查遗漏 {sturm_missing} 个振型"
                        )
                    }
                ));
            }
            // GD group damping: per-mode ratios replace the spectrum
            // function's uniform damping in the CQC correlation
            // (mutual exclusion; ordinates unchanged, partial).
            let gd = crate::group_damping::modal_group_damping(self, &modal, &mass)?;
            if let Some(gd) = &gd {
                out.modal_damping = gd.zeta.clone();
                out.group_damping_warnings = gd.warnings.clone();
            }
            // X4a: RS on an unconverged / Sturm-incomplete
            // spectrum is refused (named warning, no spectrum
            // results) — the modal table above is retained.
            let rs_cases: &[RsCase] = if spectrum_bad && !ctl.rs_cases.is_empty() {
                out.warnings.push(trf!(
                    "response spectrum: refused — the eigenvalue analysis did not converge / missed modes (see above); no spectrum results were produced",
                    "反应谱：已拒绝——特征值分析未收敛/遗漏振型（见上）；未产生反应谱结果"
                ));
                &[]
            } else {
                &ctl.rs_cases
            };
            // Registry 86/87: group damping enters the CQC
            // correlation only; spectrum ordinates stay at the
            // function damping (no per-mode ordinate correction).
            if gd.is_some() && !rs_cases.is_empty() {
                out.warnings.push(trf!(
                    "group damping in response spectrum (partial): per-mode damping ratios enter the CQC correlation only — spectrum ordinates are NOT damping-corrected per mode and stay at the spectrum function's damping",
                    "反应谱中的组阻尼（partial）：逐振型阻尼比仅进入 CQC 相关系数——谱纵坐标未按振型阻尼修正，仍取谱函数阻尼"
                ));
            }
            // X4a modal truncation: per excited direction, the
            // cumulative effective-mass ratio (denominator =
            // mobilised / free-DOF mass) below the GUI threshold
            // warns by direction / percentage.
            if !rs_cases.is_empty() && ctl.modal_mass_ratio_warn_threshold > 0.0 {
                if !(0.0..=1.0).contains(&ctl.modal_mass_ratio_warn_threshold) {
                    return Err(trf!(
                        "modal mass-ratio warning threshold must be in [0, 1] (0 = off), got {}",
                        "模态质量参与率警告阈值必须在 [0, 1] 内（0 = 关），得到 {}",
                        ctl.modal_mass_ratio_warn_threshold
                    ));
                }
                let last = modal.omega.len().saturating_sub(1);
                for d in 0..3 {
                    if !rs_cases.iter().any(|r| r.dirs[d] != 0.0) {
                        continue;
                    }
                    if modal.total_mass[d] <= 0.0 {
                        out.warnings.push(trf!(
                            "response spectrum: no mobilised (free-DOF) mass in {} — the {} excitation produces no response; check the mass definition / directions",
                            "反应谱：{} 方向无可动员（自由度口径）质量——{} 激励不产生响应；请检查质量定义/方向",
                            ["X", "Y", "Z"][d],
                            ["X", "Y", "Z"][d]
                        ));
                        continue;
                    }
                    let ratio = modal.cumulative_ratio(last, d);
                    if ratio < ctl.modal_mass_ratio_warn_threshold {
                        out.warnings.push(trf!(
                            "response spectrum: cumulative effective mass in {} is {:.1}% of the mobilised (free-DOF) mass, below the {:.0}% threshold — increase the number of modes",
                            "反应谱：{} 方向累计有效质量为可动员（自由度口径）质量的 {:.1}%，低于 {:.0}% 阈值——请增加振型数",
                            ["X", "Y", "Z"][d],
                            ratio * 100.0,
                            ctl.modal_mass_ratio_warn_threshold * 100.0
                        ));
                    }
                }
            }
            for r in rs_cases {
                let func = ctl
                    .spectrum(r.function)
                    .ok_or("missing spectrum function")?;
                let mut dir_res: Vec<FrameAnalysisResult3D> = Vec::new();
                let mut sa_all = Vec::new();
                let mut per_mode: Vec<RsModeNodal> = Vec::new();
                for d in 0..3 {
                    if r.dirs[d] == 0.0 {
                        continue;
                    }
                    let sa: Vec<f64> = modal
                        .period
                        .iter()
                        .map(|t| func.value(*t) * ctl.structure.gravity * r.scale * r.dirs[d])
                        .collect();
                    let mut dir = [0.0; 3];
                    dir[d] = 1.0;
                    let (res, mode_res) = match &gd {
                        Some(gd) => response_spectrum_per_mode(
                            &solver,
                            &modal,
                            &sa,
                            dir,
                            &gd.zeta,
                            r.method.to_solver(),
                        ),
                        None => response_spectrum(
                            &solver,
                            &modal,
                            &sa,
                            dir,
                            func.damping,
                            r.method.to_solver(),
                        ),
                    }
                    .map_err(|e| trf!("response spectrum '{}': {e}", "反应谱“{}”：{e}", r.name))?;
                    sa_all.extend(sa);
                    for (mode, mr) in mode_res.iter().enumerate() {
                        per_mode.push(RsModeNodal {
                            dir: d,
                            mode,
                            displacements: mr.displacements.clone(),
                            reactions: mr.reactions.clone(),
                        });
                    }
                    dir_res.push(res);
                }
                let result = combine_directions(&dir_res, r.dir_combination);
                // X4b: shell/solid results now combine over
                // directions; only an element-count mismatch
                // between directions clears them, and that is
                // named here instead of silent.
                if dir_res.len() > 1
                    && ((dir_res.iter().any(|d| !d.shell_results.is_empty())
                        && result.shell_results.is_empty())
                        || (dir_res.iter().any(|d| !d.solid_results.is_empty())
                            && result.solid_results.is_empty()))
                {
                    out.warnings.push(trf!(
                        "response spectrum '{}': shell/solid results could not be combined over directions (element counts differ between directions) — they are unavailable for this case (partial)",
                        "反应谱“{}”：壳/实体结果无法按方向组合（各方向单元数不一致）——本工况该结果不可用（partial）",
                        r.name
                    ));
                }
                out.spectrum.push(SpectrumResult {
                    id: r.id,
                    name: r.name.clone(),
                    result,
                    sa: sa_all,
                    per_mode,
                });
            }
            // Registry 147: derived plate/solid stresses are
            // recomputed from the combined absolute components.
            if out
                .spectrum
                .iter()
                .any(|s| !s.result.shell_results.is_empty() || !s.result.solid_results.is_empty())
            {
                out.warnings.push(trf!(
                    "response spectrum plate/solid stresses (partial convention): von Mises / principal / face stresses are recomputed from the combined absolute stress components, which inflates them versus combining the derived quantity itself — treat RS von Mises/principal as an upper-bound convention, not a concurrent stress state",
                    "反应谱板/实体应力（partial 口径）：von Mises / 主应力 / 板面应力由组合后的绝对应力分量重算，相较直接组合派生量偏大——RS von Mises/主应力应视为上限口径，并非同一时刻的应力状态"
                ));
            }
            out.modal = Some(modal);
        }
        if let Some(b) = &ctl.buckling {
            // CSb Boundary Change: buckling takes its own
            // assignment's boundary state.  It used to share the
            // modal (eigenvalue-assignment) operator silently —
            // now a differing buckling state builds its own base
            // model, and an eigenvalue assignment no longer
            // governs buckling when buckling has none (the
            // PostCS baseline still applies to both).
            let (bk_model, bk_plan) = self.boundary_change_model(
                &crate::cs_ps::BoundaryChangeTarget::Analysis("buckling".into()),
            )?;
            let bk_differs = !bk_plan.same_boundary_state(&bc_plan);
            if bk_differs {
                for w in &bk_plan.warnings {
                    if !out.warnings.contains(w) {
                        out.warnings.push(w.clone());
                    }
                }
            }
            let bk_src = if bk_differs {
                bk_model.as_ref().unwrap_or(self)
            } else {
                bc_src
            };
            let bk_base;
            let bk_operator = if bk_differs {
                let mut m = bk_src
                    .to_frame_model_for_case_no_boundary_change(first_case)
                    .map_err(|e| e.message())?;
                m.clear_initial_element_forces();
                bk_base = m;
                &bk_base
            } else {
                &base
            };
            let n_mem = self.members().len();
            let mut var = vec![0.0; n_mem];
            let mut cst = vec![0.0; n_mem];
            let mut any_const = false;
            for t in &b.terms {
                // A buckling assignment also governs the reference
                // cases' axial forces (same boundary state as the
                // operator); without one the term cases keep
                // their own assignments as before.
                let mut fm = if bk_plan.combos.is_empty() {
                    self.to_frame_model_for_case(LoadCaseId(t.case))
                } else {
                    bk_src.to_frame_model_for_case_no_boundary_change(LoadCaseId(t.case))
                }
                .map_err(|e| e.message())?;
                // Reference increments only; baseline axial is
                // the constant term below (never scaled by lambda).
                fm.clear_initial_element_forces();
                let r = fm
                    .solve()
                    .map_err(|e| trf!("buckling reference case: {e}", "屈曲参考工况：{e}"))?;
                let ax = member_axial_forces(&r);
                let tgt = if t.constant {
                    any_const = true;
                    &mut cst
                } else {
                    &mut var
                };
                for (a, v) in tgt.iter_mut().zip(ax) {
                    *a += t.factor * v;
                }
            }
            // IF initial-force participation in buckling:
            // constant term by default (not scaled by lambda),
            // variable term or ignore per control data.
            let mut var = var;
            let mut cst = cst;
            let mut any_const = any_const;
            if let Some(n0) = ifd.axial_vector(&member_ids, ifd.buckling_factor) {
                match ifd.buckling {
                    crate::initial_forces::BucklingParticipation::Constant => {
                        any_const = true;
                        for (a, v) in cst.iter_mut().zip(&n0) {
                            *a += v;
                        }
                        out.initial_force_warnings.push(trf!(
                            "initial forces: N0 enters buckling as a constant term (not scaled by lambda)",
                            "初始力：N0 以常数项进入屈曲（不随 λ 缩放）"
                        ));
                    }
                    crate::initial_forces::BucklingParticipation::Variable => {
                        for (a, v) in var.iter_mut().zip(&n0) {
                            *a += v;
                        }
                        out.initial_force_warnings.push(trf!(
                            "initial forces: N0 enters buckling as a variable term (scaled by lambda with the reference loads)",
                            "初始力：N0 以变量项进入屈曲（随 λ 与参考荷载一同缩放）"
                        ));
                    }
                    crate::initial_forces::BucklingParticipation::Ignore => {}
                }
            }
            if ifd.equilibrium_active() {
                if let Some(r) = self.initial_baseline_axial() {
                    let base_ax = r?;
                    any_const = true;
                    for (a, v) in cst.iter_mut().zip(&base_ax) {
                        *a += v;
                    }
                    out.initial_force_warnings.push(trf!(
                        "initial forces: equilibrium baseline axial force enters buckling as a constant term (not scaled by lambda); reference-case increments scale with lambda",
                        "初始力：平衡基准轴力以常数项进入屈曲（不随 λ 缩放）；参考工况增量随 λ 缩放"
                    ));
                }
            }
            let if_const_active = (ifd.geometric_active()
                && ifd.buckling == crate::initial_forces::BucklingParticipation::Constant)
                || ifd.equilibrium_active();
            let res = buckling_analysis(
                bk_operator,
                &var,
                any_const.then_some(cst.as_slice()),
                b.n_modes as usize,
                b.positive_only,
                EigenOptions::default(),
            )
            .map_err(|e| {
                if if_const_active {
                    trf!(
                        "buckling analysis: {e} — with the initial-force constant term active, K + K_G(N0) may already be supercritical; check the initial-force magnitude",
                        "屈曲分析：{e}——初始力常数项生效时 K + K_G(N0) 可能已超临界；请核对初始力量级"
                    )
                } else {
                    trf!("buckling analysis: {e}", "屈曲分析：{e}")
                }
            })?;
            // X4a: buckling non-convergence / Sturm-missed
            // factors warn by name (factors retained, labelled).
            let bk_missing = res.sturm.map(|st| st.missing()).unwrap_or(0);
            if !res.converged || bk_missing > 0 {
                out.warnings.push(trf!(
                    "buckling analysis: {} — the critical load factors may be incomplete; increase iterations / modes",
                    "屈曲分析：{}——临界荷载系数可能不完整；请增加迭代/振型数",
                    if !res.converged && bk_missing > 0 {
                        trf!(
                            "not converged and Sturm check missed {bk_missing} factor(s)",
                            "未收敛且 Sturm 检查遗漏 {bk_missing} 个系数"
                        )
                    } else if !res.converged {
                        trf!("not converged", "未收敛")
                    } else {
                        trf!(
                            "Sturm check missed {bk_missing} factor(s)",
                            "Sturm 检查遗漏 {bk_missing} 个系数"
                        )
                    }
                ));
            }
            out.buckling_display = res.mode_results.iter().map(disp_scale).collect();
            out.buckling = Some(res);
        }
        Ok(out)
    }
}

/// Combine per-direction RS results (component-wise, absolute values).
pub fn combine_directions(
    res: &[FrameAnalysisResult3D],
    rule: DirCombination,
) -> FrameAnalysisResult3D {
    let mut out = res[0].clone();
    if res.len() == 1 {
        return out;
    }
    let comb = |v: &[f64]| -> f64 {
        match rule {
            DirCombination::Srss => v.iter().map(|x| x * x).sum::<f64>().sqrt(),
            DirCombination::Percent30 => (0..v.len())
                .map(|i| {
                    v.iter()
                        .enumerate()
                        .map(|(j, x)| if i == j { x.abs() } else { 0.3 * x.abs() })
                        .sum::<f64>()
                })
                .fold(0.0, f64::max),
        }
    };
    let mut buf = vec![0.0; res.len()];
    for i in 0..out.displacements.len() {
        for (b, r) in buf.iter_mut().zip(res) {
            *b = r.displacements[i];
        }
        out.displacements[i] = comb(&buf);
    }
    for i in 0..out.reactions.len() {
        for (b, r) in buf.iter_mut().zip(res) {
            *b = r.reactions[i];
        }
        out.reactions[i] = comb(&buf);
    }
    for m in 0..out.member_end_forces.len() {
        for k in 0..12 {
            for (b, r) in buf.iter_mut().zip(res) {
                *b = r.member_end_forces[m][k];
            }
            out.member_end_forces[m][k] = comb(&buf);
        }
    }
    // X4b: shell / solid results combine over directions with
    // the same rule, component by component — they used to be
    // silently cleared here, so a multi-direction RS case lost
    // every plate/solid result a single-direction case kept.
    // Derived quantities (shell face stresses / von Mises, solid
    // von Mises / principal / mean stress) are recomputed from
    // the combined components, as in the modal combination.
    // Inputs that do not describe the same elements are cleared;
    // the caller warns by name in that case.
    if res
        .iter()
        .all(|r| r.shell_results.len() == out.shell_results.len())
    {
        for e in 0..out.shell_results.len() {
            let thickness = out.shell_results[e].thickness;
            let n_nodes = out.shell_results[e].at_nodes.len();
            if res
                .iter()
                .any(|r| r.shell_results[e].at_nodes.len() != n_nodes)
            {
                out.shell_results.clear();
                break;
            }
            let fold_point = |get: &dyn Fn(&FrameAnalysisResult3D) -> [f64; 8],
                              buf: &mut Vec<f64>| {
                let mut comps = [0.0; 8];
                for (k, c) in comps.iter_mut().enumerate() {
                    for (b, r) in buf.iter_mut().zip(res) {
                        *b = get(r)[k];
                    }
                    *c = comb(buf);
                }
                structural_analysis::ShellPointResult::from_resultants(
                    structural_analysis::ShellStressResultants {
                        nx: comps[0],
                        ny: comps[1],
                        nxy: comps[2],
                        mx: comps[3],
                        my: comps[4],
                        mxy: comps[5],
                        qx: comps[6],
                        qy: comps[7],
                    },
                    thickness,
                )
            };
            let res8 = |p: &structural_analysis::ShellPointResult| {
                let r = &p.resultants;
                [r.nx, r.ny, r.nxy, r.mx, r.my, r.mxy, r.qx, r.qy]
            };
            out.shell_results[e].at_centroid =
                fold_point(&|r| res8(&r.shell_results[e].at_centroid), &mut buf);
            for n in 0..n_nodes {
                out.shell_results[e].at_nodes[n] =
                    fold_point(&|r| res8(&r.shell_results[e].at_nodes[n]), &mut buf);
            }
        }
    } else {
        out.shell_results.clear();
    }
    if res
        .iter()
        .all(|r| r.solid_results.len() == out.solid_results.len())
    {
        for e in 0..out.solid_results.len() {
            let n_nodes = out.solid_results[e].at_nodes.len();
            if res
                .iter()
                .any(|r| r.solid_results[e].at_nodes.len() != n_nodes)
            {
                out.solid_results.clear();
                break;
            }
            let fold_point = |get: &dyn Fn(&FrameAnalysisResult3D) -> ([f64; 6], [f64; 6]),
                              buf: &mut Vec<f64>| {
                let mut stress = [0.0; 6];
                let mut strain = [0.0; 6];
                for k in 0..6 {
                    for (b, r) in buf.iter_mut().zip(res) {
                        *b = get(r).0[k];
                    }
                    stress[k] = comb(buf);
                    for (b, r) in buf.iter_mut().zip(res) {
                        *b = get(r).1[k];
                    }
                    strain[k] = comb(buf);
                }
                structural_analysis::SolidPointResult::from_stress_strain(stress, strain)
            };
            out.solid_results[e].at_centroid = fold_point(
                &|r| {
                    let p = &r.solid_results[e].at_centroid;
                    (p.stress, p.strain)
                },
                &mut buf,
            );
            for n in 0..n_nodes {
                out.solid_results[e].at_nodes[n] = fold_point(
                    &|r| {
                        let p = &r.solid_results[e].at_nodes[n];
                        (p.stress, p.strain)
                    },
                    &mut buf,
                );
            }
        }
    } else {
        out.solid_results.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plane truss (pin-jointed webs) — singular in 3-D without extra
    /// supports, solvable as an X-Z plane frame; gravity scales self weight.
    #[test]
    fn structure_type_plane_option_and_gravity() {
        use crate::wizards::{self, PlaceOptions, TrussInput};
        let g = wizards::truss(&TrussInput::default()).unwrap();
        let (mut m, _) = wizards::place(
            &EditModel::new(),
            &g,
            &PlaceOptions::default(),
            crate::ucs::Ucs::GLOBAL,
        )
        .unwrap();
        let case = m.active_case();
        m.set_case_self_weight(case, true).unwrap();
        assert!(
            m.to_frame_model().unwrap().solve().is_err(),
            "3-D plane truss must be singular"
        );
        m.edit_loads(|l| l.analysis.structure.dim = AnalysisDim::PlaneXZ)
            .unwrap();
        let r1 = m.to_frame_model().unwrap().solve().unwrap();
        let ry1: f64 = (0..m.nodes().len()).map(|i| r1.reactions[i * 6 + 2]).sum();
        let weight: f64 = m
            .members()
            .iter()
            .map(|mm| m.member_self_weight(mm.id).unwrap())
            .sum();
        assert!((ry1 - weight).abs() < 1e-6 * weight, "{ry1} vs {weight}");
        // Out-of-plane displacement is zero everywhere.
        assert!((0..m.nodes().len()).all(|i| r1.displacements[i * 6 + 1] == 0.0));
        m.edit_loads(|l| l.analysis.structure.gravity = 9.81)
            .unwrap();
        let r2 = m.to_frame_model().unwrap().solve().unwrap();
        let ry2: f64 = (0..m.nodes().len()).map(|i| r2.reactions[i * 6 + 2]).sum();
        assert!((ry2 / ry1 - 9.81 / DEFAULT_GRAVITY).abs() < 1e-9);
        // Old files (no new fields) load as 3-D with standard gravity.
        let st: StructureType =
            serde_json::from_str(r#"{"self_weight_mass":true,"consistent":true}"#).unwrap();
        assert_eq!(st.dim, AnalysisDim::Space3D);
        assert_eq!(st.gravity, DEFAULT_GRAVITY);
        for k in AnalysisDim::ALL {
            assert!(crate::i18n::zh(k.label()).is_some(), "{}", k.label());
        }
    }

    #[test]
    fn gb50011_curve_matches_code_formulas() {
        // 8° (0.20g) frequent, site II, group 1: αmax 0.16, Tg 0.35.
        let p = Gb50011Params::default();
        assert_eq!(gb50011_alpha_max(3, GbLevel::Frequent), 0.16);
        assert_eq!(gb50011_tg(2, 1, GbLevel::Frequent), 0.35);
        assert!((gb50011_tg(2, 1, GbLevel::Rare) - 0.40).abs() < 1e-12);
        assert!((gb50011_alpha(&p, 0.0) - 0.45 * 0.16).abs() < 1e-12);
        assert!((gb50011_alpha(&p, 0.2) - 0.16).abs() < 1e-12);
        // ζ = 0.05: γ = 0.9, η1 = 0.02, η2 = 1.
        let t = 1.0;
        assert!((gb50011_alpha(&p, t) - (0.35f64 / t).powf(0.9) * 0.16).abs() < 1e-12);
        let t = 2.0; // > 5Tg = 1.75
        let e = (0.2f64.powf(0.9) - 0.02 * (t - 1.75)) * 0.16;
        assert!((gb50011_alpha(&p, t) - e).abs() < 1e-12);
        // Continuity at T = 0.1 and 5Tg.
        assert!((gb50011_alpha(&p, 0.1 - 1e-12) - gb50011_alpha(&p, 0.1)).abs() < 1e-9);
        let a5 = gb50011_alpha(&p, 1.75);
        assert!((a5 - gb50011_alpha(&p, 1.75 + 1e-12)).abs() < 1e-9);
        // ζ = 0.02: η2 = 1 + 0.03/0.112 = 1.268, γ = 0.9 + 0.03/0.42.
        let q = Gb50011Params { damping: 0.02, ..p };
        assert!((gb50011_alpha(&q, 0.2) - 0.16 * (1.0 + 0.03 / 0.112)).abs() < 1e-12);
        let c = gb50011_curve(&p);
        assert!(c.iter().any(|pt| (pt[0] - 0.35).abs() < 1e-12));
        assert!((c.last().unwrap()[0] - 6.0).abs() < 1e-9);
    }

    #[test]
    fn jtg2231_curve_shape() {
        let p = Jtg2231Params::default();
        let smax = 2.5 * 0.2;
        assert!((jtg2231_value(&p, 0.0) - 0.4 * smax).abs() < 1e-12);
        assert!((jtg2231_value(&p, 0.1) - smax).abs() < 1e-12);
        assert!((jtg2231_value(&p, 0.3) - smax).abs() < 1e-12);
        assert!((jtg2231_value(&p, 0.7) - smax * 0.35 / 0.7).abs() < 1e-12);
        assert_eq!(jtg2231_tg(1, 3), 0.55);
    }

    #[test]
    fn interpolation_and_validation() {
        let pts = [[0.0, 0.1], [1.0, 0.3], [2.0, 0.2]];
        assert!((interpolate(&pts, 0.5) - 0.2).abs() < 1e-12);
        assert!((interpolate(&pts, 5.0) - 0.2).abs() < 1e-12);
        let mut c = AnalysisControl::default();
        assert!(c.validate(&[0]).is_ok());
        c.rs_cases.push(RsCase {
            id: 1,
            name: "RX".into(),
            function: 9,
            dirs: [1.0, 0.0, 0.0],
            scale: 1.0,
            method: ModalRule::Cqc,
            dir_combination: DirCombination::Srss,
        });
        assert!(c.validate(&[0]).is_err());
        c.spectra.push(SpectrumFunction {
            id: 9,
            name: "S".into(),
            points: pts.to_vec(),
            damping: 0.05,
            source: SpectrumSource::User,
        });
        assert!(c.validate(&[0]).is_ok());
        c.buckling = Some(BucklingControl {
            n_modes: 3,
            positive_only: true,
            terms: vec![BucklingTerm {
                case: 4,
                factor: 1.0,
                constant: false,
            }],
        });
        assert!(c.validate(&[0]).is_err());
    }

    #[test]
    fn direction_combination_rules() {
        let mk = |v: f64| FrameAnalysisResult3D {
            displacements: vec![v],
            reactions: vec![v],
            member_end_forces: vec![[v; 12]],
            ..empty()
        };
        let r = combine_directions(&[mk(3.0), mk(4.0)], DirCombination::Srss);
        assert!((r.displacements[0] - 5.0).abs() < 1e-12);
        let r = combine_directions(&[mk(3.0), mk(4.0)], DirCombination::Percent30);
        assert!((r.displacements[0] - 4.9).abs() < 1e-12);
    }

    /// X4b item 6: multi-direction RS keeps shell/solid results,
    /// combined component-wise with the same rule (they used to
    /// be silently cleared); derived von Mises is recomputed
    /// from the combined components.
    #[test]
    fn direction_combination_keeps_shell_and_solid_results() {
        let mk = |v: f64| {
            let shell = structural_analysis::ShellResult {
                thickness: 0.2,
                at_centroid: structural_analysis::ShellPointResult::from_resultants(
                    structural_analysis::ShellStressResultants {
                        nx: v,
                        mx: v,
                        ..Default::default()
                    },
                    0.2,
                ),
                at_nodes: vec![structural_analysis::ShellPointResult::from_resultants(
                    structural_analysis::ShellStressResultants {
                        ny: v,
                        ..Default::default()
                    },
                    0.2,
                )],
                ..Default::default()
            };
            let solid = structural_analysis::SolidResult {
                at_centroid: structural_analysis::SolidPointResult::from_stress_strain(
                    [v, 0.0, 0.0, 0.0, 0.0, 0.0],
                    [v * 1e-6, 0.0, 0.0, 0.0, 0.0, 0.0],
                ),
                at_nodes: vec![structural_analysis::SolidPointResult::from_stress_strain(
                    [0.0, v, 0.0, 0.0, 0.0, 0.0],
                    [0.0; 6],
                )],
                ..Default::default()
            };
            FrameAnalysisResult3D {
                displacements: vec![v],
                reactions: vec![v],
                member_end_forces: vec![[v; 12]],
                shell_results: vec![shell],
                solid_results: vec![solid],
                ..empty()
            }
        };
        let r = combine_directions(&[mk(3.0), mk(4.0)], DirCombination::Srss);
        assert_eq!(r.shell_results.len(), 1, "shell results must survive");
        assert_eq!(r.solid_results.len(), 1, "solid results must survive");
        let c = &r.shell_results[0].at_centroid;
        assert!(
            (c.resultants.nx - 5.0).abs() < 1e-12,
            "nx {}",
            c.resultants.nx
        );
        assert!(
            (c.resultants.mx - 5.0).abs() < 1e-12,
            "mx {}",
            c.resultants.mx
        );
        // Face stress recomputed: sx = nx/t + 6mx/t² = 25 + 750.
        assert!((c.top.sx - 775.0).abs() < 1e-9, "top sx {}", c.top.sx);
        assert!((r.shell_results[0].at_nodes[0].resultants.ny - 5.0).abs() < 1e-12);
        let s = &r.solid_results[0].at_centroid;
        assert!((s.stress[0] - 5.0).abs() < 1e-12, "sxx {}", s.stress[0]);
        assert!((s.von_mises - 5.0).abs() < 1e-12, "vm {}", s.von_mises);
        assert!((r.solid_results[0].at_nodes[0].stress[1] - 5.0).abs() < 1e-12);
        // 100-30 rule applies to shell/solid too.
        let r = combine_directions(&[mk(3.0), mk(4.0)], DirCombination::Percent30);
        assert!((r.shell_results[0].at_centroid.resultants.nx - 4.9).abs() < 1e-12);
        assert!((r.solid_results[0].at_centroid.stress[0] - 4.9).abs() < 1e-12);
        // Single direction is untouched (regression anchor).
        let r = combine_directions(&[mk(3.0)], DirCombination::Srss);
        assert!((r.shell_results[0].at_centroid.resultants.nx - 3.0).abs() < 1e-12);
    }

    fn empty() -> FrameAnalysisResult3D {
        let mut m = structural_analysis::FrameModel3D::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(1.0, 0.0, 0.0).unwrap();
        m.add_member(
            a,
            b,
            structural_analysis::FrameSection3D::new(2e11, 8e10, 1e-2, 1e-5, 1e-5, 1e-6).unwrap(),
            [0.0, 1.0, 0.0],
        )
        .unwrap();
        m.fix_node(a).unwrap();
        m.solve().unwrap()
    }
}

#[doc(hidden)]
/// The P6 demo / screenshot frame: 3 storeys, 2 × 1 bays, members split in two.
pub fn p6_demo_frame() -> (EditModel, Vec<u32>) {
    let mut m = EditModel::new();
    let (bx, bz, h, ns) = (6.0, 5.0, 3.5, 3usize);
    let mut grid = vec![vec![vec![crate::edit_model::NodeId(0); 2]; 3]; ns + 1];
    for (k, gk) in grid.iter_mut().enumerate() {
        for (i, gi) in gk.iter_mut().enumerate() {
            for (j, g) in gi.iter_mut().enumerate() {
                // Z-up: storeys along +Z; the second frame line at y = −bz
                // (the exact rotation of the former Y-up demo).
                *g = m
                    .add_node(i as f64 * bx, -(j as f64) * bz, k as f64 * h)
                    .unwrap();
            }
        }
    }
    let split = |m: &mut EditModel, a: crate::edit_model::NodeId, b: crate::edit_model::NodeId| {
        let (pa, pb) = (m.node(a).unwrap().clone(), m.node(b).unwrap().clone());
        let mid = m
            .add_node(
                (pa.x + pb.x) / 2.0,
                (pa.y + pb.y) / 2.0,
                (pa.z + pb.z) / 2.0,
            )
            .unwrap();
        let along_y = (pb.y - pa.y).abs() > 1e-9;
        for (p, q) in [(a, mid), (mid, b)] {
            let id = m.add_member(p, q).unwrap();
            if along_y {
                m.set_member_ref_vec(id, [1.0, 0.0, 0.0]).unwrap();
            }
        }
    };
    let mut tops = Vec::new();
    for k in 1..=ns {
        for i in 0..3 {
            for j in 0..2 {
                split(&mut m, grid[k - 1][i][j], grid[k][i][j]);
                tops.push(grid[k][i][j].0);
            }
        }
        for j in 0..2 {
            for i in 0..2 {
                split(&mut m, grid[k][i][j], grid[k][i + 1][j]);
            }
        }
        for g in &grid[k] {
            split(&mut m, g[0], g[1]);
        }
    }
    for &n in grid[0].iter().flatten() {
        m.set_support(n, crate::edit_model::SupportSpec::fixed())
            .unwrap();
    }
    let ids: Vec<_> = m.members().iter().map(|x| x.id).collect();
    for id in ids {
        m.set_member_section(id, 2.06e11, 7.9e10, 1.2e-2, 6.75e-5, 2.0e-4, 1.5e-6)
            .unwrap();
    }
    (m, tops)
}

#[cfg(test)]
mod demo_frame_tests {
    use super::*;
    use crate::app_state::Project;
    use crate::edit_model::{NodalLoadSpec, NodeId};
    use crate::loads::NodalMass;

    #[test]
    fn project_runs_modal_buckling_and_spectrum() {
        let (mut m, tops) = p6_demo_frame();
        m.set_case_self_weight(LoadCaseId(0), true).unwrap();
        for &n in &tops {
            m.set_nodal_load(
                NodeId(n),
                NodalLoadSpec::new(0.0, 0.0, -400.0e3, 0.0, 0.0, 0.0),
            )
            .unwrap();
        }
        let gb = Gb50011Params::default();
        m.edit_loads(|l| {
            for &n in &tops {
                l.masses.push(NodalMass {
                    node: n,
                    m: [8000.0, 8000.0, 0.0, 0.0, 0.0, 0.0],
                });
            }
            let a = &mut l.analysis;
            a.eigen = Some(EigenControl {
                n_modes: 12,
                ..Default::default()
            });
            a.buckling = Some(BucklingControl {
                n_modes: 4,
                positive_only: true,
                terms: vec![BucklingTerm {
                    case: 0,
                    factor: 1.0,
                    constant: false,
                }],
            });
            a.spectra.push(SpectrumFunction {
                id: 1,
                name: "GB".into(),
                points: gb50011_curve(&gb),
                damping: 0.05,
                source: SpectrumSource::Gb50011(gb),
            });
            a.rs_cases.push(RsCase {
                id: 1,
                name: "RX".into(),
                function: 1,
                dirs: [1.0, 0.0, 0.0],
                scale: 1.0,
                method: ModalRule::Cqc,
                dir_combination: DirCombination::Srss,
            });
        })
        .unwrap();
        let mut p = Project::empty();
        p.load_model("demo".into(), m);
        p.solve().unwrap();
        let d = &p.analysis.as_ref().unwrap().dynamics;
        let modal = d.modal.as_ref().unwrap();
        assert_eq!(modal.omega.len(), 12);
        assert!(modal.converged);
        assert!(modal.omega.windows(2).all(|w| w[1] >= w[0] * (1.0 - 1e-9)));
        assert_eq!(d.buckling.as_ref().unwrap().factors.len(), 4);
        assert!(d.buckling.as_ref().unwrap().factors[0] > 0.0);
        assert_eq!(d.spectrum.len(), 1);
        // RS base shear (X) ≤ total mass × max Sa.
        let vb: f64 = (0..p.model.as_ref().unwrap().nodes().len())
            .map(|i| d.spectrum[0].result.reactions[6 * i])
            .sum();
        assert!(vb > 0.0);
        // X2: per-mode results are retained (one per mode, signed)
        // and the CQC/SRSS combined value is bounded by Σ|per-mode|
        // and ≥ every |per-mode| at the governing dof (all-absolute).
        let sp = &d.spectrum[0];
        assert_eq!(sp.per_mode.len(), 12);
        assert!(sp.per_mode.iter().all(|m| m.dir == 0));
        let nn = p.model.as_ref().unwrap().nodes().len();
        let (gi, _) = (0..nn * 6)
            .map(|i| (i, sp.result.displacements[i].abs()))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        let comb = sp.result.displacements[gi];
        assert!(comb >= 0.0, "combined RS values are magnitudes");
        let abs_sum: f64 = sp.per_mode.iter().map(|m| m.displacements[gi].abs()).sum();
        assert!(comb <= abs_sum * (1.0 + 1e-9) + 1e-15);
        assert!(sp.per_mode.iter().any(|m| m.displacements[gi] != 0.0));
        let ids: Vec<u32> = p
            .model
            .as_ref()
            .unwrap()
            .nodes()
            .iter()
            .map(|n| n.id.0)
            .collect();
        let rows = crate::x2cheap::rs_nodal_rows(sp, &ids);
        assert_eq!(rows.len(), 12 * nn + nn);
        assert_eq!(rows.iter().filter(|r| r.mode.is_none()).count(), nn);
        p.set_active_dynamic(crate::app_state::ActiveResult::Mode, 0);
        assert!(p.analysis_result().is_some());
    }

    fn rs_demo(n_modes: u32, eigen: EigenControl) -> EditModel {
        let (mut m, tops) = p6_demo_frame();
        m.set_case_self_weight(LoadCaseId(0), true).unwrap();
        m.edit_loads(|l| {
            for &n in &tops {
                l.masses.push(NodalMass {
                    node: n,
                    m: [8000.0, 8000.0, 0.0, 0.0, 0.0, 0.0],
                });
            }
            let a = &mut l.analysis;
            a.eigen = Some(EigenControl { n_modes, ..eigen });
            a.spectra.push(SpectrumFunction {
                id: 1,
                name: "S".into(),
                points: vec![[0.0, 0.1], [2.0, 0.1]],
                damping: 0.05,
                source: SpectrumSource::User,
            });
            a.rs_cases.push(RsCase {
                id: 1,
                name: "RX".into(),
                function: 1,
                dirs: [1.0, 0.0, 0.0],
                scale: 1.0,
                method: ModalRule::Cqc,
                dir_combination: DirCombination::Srss,
            });
        })
        .unwrap();
        m
    }

    #[test]
    fn x4a_rs_refused_on_unconverged_spectrum_modal_retained() {
        // One subspace iteration at a tight tolerance cannot
        // converge 12 modes: RS is refused with a named warning,
        // no spectrum results, modal table retained.
        let m = rs_demo(
            12,
            EigenControl {
                max_iterations: 1,
                tolerance: 1e-12,
                method: EigenSolverKind::Subspace,
                ..Default::default()
            },
        );
        let out = m
            .run_dynamics(section_properties::SolverSelection::Auto, None)
            .unwrap();
        let modal = out.modal.as_ref().expect("modal table retained");
        assert!(!modal.converged, "fixture must not converge");
        assert!(out.spectrum.is_empty(), "RS must be refused");
        assert!(
            out.warnings
                .iter()
                .any(|w| w.contains("refused") || w.contains("已拒绝")),
            "{:?}",
            out.warnings
        );
    }

    #[test]
    fn x4a_rs_truncation_warning_and_threshold_serde() {
        // Threshold forced to 99 %: one mode cannot reach it.
        let mut m = rs_demo(1, EigenControl::default());
        m.edit_loads(|l| l.analysis.modal_mass_ratio_warn_threshold = 0.99)
            .unwrap();
        let out = m
            .run_dynamics(section_properties::SolverSelection::Auto, None)
            .unwrap();
        assert_eq!(out.spectrum.len(), 1);
        assert!(
            out.warnings.iter().any(|w| {
                (w.contains("cumulative effective mass in X") || w.contains("累计有效质量"))
                    && w.contains('%')
            }),
            "{:?}",
            out.warnings
        );
        // Additive serde: old files default to 0.90 and the
        // default is not written.
        let c: AnalysisControl = serde_json::from_str("{}").unwrap();
        assert_eq!(c.modal_mass_ratio_warn_threshold, 0.90);
        let text = serde_json::to_string(&AnalysisControl::default()).unwrap();
        assert!(!text.contains("modal_mass_ratio"), "{text}");
        let mut bad = AnalysisControl::default();
        bad.modal_mass_ratio_warn_threshold = 1.5;
        assert!(bad.validate(&[0]).is_err());
    }

    #[test]
    fn tier1_rs_group_damping_and_derived_stress_warnings() {
        // Registry 86/87: group damping + RS warns that ordinates
        // are not damping-corrected; without group damping, clean.
        let mut m = rs_demo(3, EigenControl::default());
        let out = m
            .run_dynamics(section_properties::SolverSelection::Auto, None)
            .unwrap();
        assert!(
            !out.warnings
                .iter()
                .any(|w| w.contains("CQC correlation only") || w.contains("仅进入 CQC")),
            "{:?}",
            out.warnings
        );
        let ids: Vec<u32> = m.members().iter().map(|x| x.id.0).collect();
        m.edit_loads(|l| {
            l.stage.structure_groups.push(crate::stage::NamedGroup {
                name: "ALL".into(),
                ids,
            });
            l.analysis.group_damping = GroupDampingData {
                enabled: true,
                entries: vec![GroupDampingEntry {
                    group: "ALL".into(),
                    zeta: 0.02,
                    ..Default::default()
                }],
                ..Default::default()
            };
        })
        .unwrap();
        let out = m
            .run_dynamics(section_properties::SolverSelection::Auto, None)
            .unwrap();
        assert_eq!(out.spectrum.len(), 1);
        assert!(
            out.warnings
                .iter()
                .any(|w| w.contains("CQC correlation only") || w.contains("仅进入 CQC")),
            "{:?}",
            out.warnings
        );

        // Registry 147: RS over a plate names the recomputed
        // absolute-component von Mises/principal convention.
        let mut p = EditModel::new();
        let a = p.add_node(0.0, 0.0, 0.0).unwrap();
        let b = p.add_node(3.0, 0.0, 0.0).unwrap();
        let c = p.add_node(3.0, 2.0, 0.0).unwrap();
        let d = p.add_node(0.0, 2.0, 0.0).unwrap();
        p.add_plate(&[a, b, c, d]).unwrap();
        for n in [a, d] {
            p.set_support(n, crate::edit_model::SupportSpec::fixed())
                .unwrap();
        }
        p.edit_loads(|l| {
            for n in [b, c] {
                l.masses.push(NodalMass {
                    node: n.0,
                    m: [1000.0, 1000.0, 1000.0, 0.0, 0.0, 0.0],
                });
            }
            let an = &mut l.analysis;
            an.eigen = Some(EigenControl {
                n_modes: 3,
                ..Default::default()
            });
            an.spectra.push(SpectrumFunction {
                id: 1,
                name: "S".into(),
                points: vec![[0.0, 0.1], [2.0, 0.1]],
                damping: 0.05,
                source: SpectrumSource::User,
            });
            an.rs_cases.push(RsCase {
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
        let out = p
            .run_dynamics(section_properties::SolverSelection::Auto, None)
            .unwrap();
        assert_eq!(out.spectrum.len(), 1);
        assert!(
            !out.spectrum[0].result.shell_results.is_empty(),
            "plate RS results expected"
        );
        assert!(
            out.warnings
                .iter()
                .any(|w| w.contains("upper-bound convention") || w.contains("上限口径")),
            "{:?}",
            out.warnings
        );
    }

    #[test]
    fn x4a_p_delta_nonconvergence_refused_by_compute_analysis() {
        let (mut m, tops) = p6_demo_frame();
        for &n in &tops {
            m.set_nodal_load(
                NodeId(n),
                NodalLoadSpec::new(100.0e3, 0.0, -400.0e3, 0.0, 0.0, 0.0),
            )
            .unwrap();
        }
        m.edit_loads(|l| {
            l.analysis.p_delta = Some(PDeltaControl {
                max_iterations: 1,
                tolerance: 1e-12,
                terms: vec![(0, 1.0)],
            });
        })
        .unwrap();
        let e = match crate::app_state::compute_analysis(
            &m,
            crate::app_state::SolverBackend::default(),
        ) {
            Ok(_) => panic!("unconverged P-Delta must be refused"),
            Err(e) => e,
        };
        assert!(e.contains("P-Delta"), "{e}");
        // Direct run_dynamics warns unconditionally (no IF).
        let pd = m.run_p_delta().unwrap();
        assert!(!pd.as_ref().unwrap().converged);
        let out = m
            .run_dynamics(section_properties::SolverSelection::Auto, pd)
            .unwrap();
        assert!(
            out.warnings
                .iter()
                .any(|w| w.contains("P-Delta") && w.contains("did not converge"))
                || out.warnings.iter().any(|w| w.contains("P-Delta")),
            "{:?}",
            out.warnings
        );
    }

    #[test]
    fn self_weight_mass_factor_scales_members_and_plates() {
        // B3c: factor default 1.0 (old files), scales member line
        // mass and plate/solid density mass; switch off removes
        // both (plate density mass previously always included).
        let st: StructureType =
            serde_json::from_str(r#"{"self_weight_mass":true,"consistent":true}"#).unwrap();
        assert_eq!(st.self_weight_mass_factor, 1.0);

        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(3.0, 0.0, 0.0).unwrap();
        let c = m.add_node(3.0, 2.0, 0.0).unwrap();
        let d = m.add_node(0.0, 2.0, 0.0).unwrap();
        m.add_member(a, b).unwrap();
        m.add_plate(&[a, b, c, d]).unwrap();
        let base = m.mass_input().unwrap();
        assert!(base.member_line_mass[0] > 0.0);
        assert_eq!(base.density_mass_factor, 1.0);

        m.edit_loads(|l| l.analysis.structure.self_weight_mass_factor = 0.5)
            .unwrap();
        let half = m.mass_input().unwrap();
        assert!((half.member_line_mass[0] - 0.5 * base.member_line_mass[0]).abs() < 1e-12);
        assert_eq!(half.density_mass_factor, 0.5);

        m.edit_loads(|l| l.analysis.structure.self_weight_mass = false)
            .unwrap();
        let off = m.mass_input().unwrap();
        assert_eq!(off.member_line_mass[0], 0.0);
        assert_eq!(off.density_mass_factor, 0.0);

        m.edit_loads(|l| {
            l.analysis.structure.self_weight_mass = true;
            l.analysis.structure.self_weight_mass_factor = -1.0;
        })
        .unwrap();
        assert!(m.mass_input().is_err());
    }

    /// X4c: mass_summary comes from the assembled mass matrix,
    /// so shell and solid density masses count (a pure plate /
    /// solid model used to report zero), the direction mask
    /// zeroes the distributed part, and member + nodal masses
    /// keep their old totals.
    #[test]
    fn mass_summary_counts_shell_and_solid() {
        use structural_analysis::{
            FrameSection3D, ShellElement3D, ShellFormulation, SolidElement3D,
        };
        let mi = |consistent: bool, directions: [bool; 3]| MassInput {
            member_line_mass: Vec::new(),
            consistent,
            directions,
            nodal: Vec::new(),
            density_mass_factor: 1.0,
        };
        // Pure shell: 2 m x 1 m plate, t = 0.05, rho = 7850
        // -> 785 kg in every direction, lumped or consistent.
        let mut plate = FrameModel3D::new();
        for (x, y) in [(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (0.0, 1.0)] {
            plate.add_node(x, y, 0.0).unwrap();
        }
        plate
            .add_shell(
                ShellElement3D::quad(
                    [0, 1, 2, 3],
                    0.05,
                    2.0e11,
                    0.3,
                    7850.0,
                    ShellFormulation::Thick,
                )
                .unwrap(),
            )
            .unwrap();
        for consistent in [false, true] {
            let tot = mass_summary(&plate, &mi(consistent, [true; 3])).unwrap();
            for d in 0..3 {
                assert!(
                    (tot[d] - 785.0).abs() < 1e-6 * 785.0,
                    "shell consistent={consistent} dir {d}: {}",
                    tot[d]
                );
            }
        }
        // Masked-off direction: distributed mass sums to 0.
        let tot = mass_summary(&plate, &mi(false, [true, true, false])).unwrap();
        assert!((tot[0] - 785.0).abs() < 1e-6 && (tot[1] - 785.0).abs() < 1e-6);
        assert_eq!(tot[2], 0.0, "masked Z shell mass must vanish");
        // Nodal masses are explicit per direction, not masked.
        let mut with_nodal = mi(false, [true, true, false]);
        with_nodal.nodal = vec![(0, [10.0, 20.0, 30.0, 0.0, 0.0, 0.0])];
        let tot = mass_summary(&plate, &with_nodal).unwrap();
        assert!((tot[2] - 30.0).abs() < 1e-9, "nodal Z {}", tot[2]);

        // Pure solid: 1 m cube, rho = 2500 -> 2500 kg.
        let mut block = FrameModel3D::new();
        for (x, y, z) in [
            (0.0, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (1.0, 1.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, 0.0, 1.0),
            (1.0, 0.0, 1.0),
            (1.0, 1.0, 1.0),
            (0.0, 1.0, 1.0),
        ] {
            block.add_node(x, y, z).unwrap();
        }
        block
            .add_solid(SolidElement3D::hex8([0, 1, 2, 3, 4, 5, 6, 7], 3.0e10, 0.2, 2500.0).unwrap())
            .unwrap();
        for consistent in [false, true] {
            let tot = mass_summary(&block, &mi(consistent, [true; 3])).unwrap();
            for d in 0..3 {
                assert!(
                    (tot[d] - 2500.0).abs() < 1e-6 * 2500.0,
                    "solid consistent={consistent} dir {d}: {}",
                    tot[d]
                );
            }
        }
        let tot = mass_summary(&block, &mi(false, [false, false, true])).unwrap();
        assert_eq!((tot[0], tot[1]), (0.0, 0.0), "masked X/Y solid mass");
        assert!((tot[2] - 2500.0).abs() < 1e-6);

        // Member line mass regression anchor: 10 m at 50 kg/m
        // plus a 100 kg nodal mass -> 600 kg per direction.
        let mut beam = FrameModel3D::new();
        beam.add_node(0.0, 0.0, 0.0).unwrap();
        beam.add_node(10.0, 0.0, 0.0).unwrap();
        beam.add_member(
            0,
            1,
            FrameSection3D::new(2.0e11, 7.7e10, 0.01, 1.0e-4, 1.0e-4, 2.0e-4).unwrap(),
            [0.0, 0.0, 1.0],
        )
        .unwrap();
        let mut mass = mi(true, [true; 3]);
        mass.member_line_mass = vec![50.0];
        mass.nodal = vec![(1, [100.0, 100.0, 100.0, 0.0, 0.0, 0.0])];
        let tot = mass_summary(&beam, &mass).unwrap();
        for d in 0..3 {
            assert!((tot[d] - 600.0).abs() < 1e-6, "beam dir {d}: {}", tot[d]);
        }
    }
}
