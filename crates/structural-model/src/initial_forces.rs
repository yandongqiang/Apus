//! IF initial forces (Civil NX *Initial Forces*, partial).
//!
//! IFa implements the geometric-stiffness form: a per-member axial
//! force `N0` (tension +) that only enters the geometric stiffness
//! `K_G(N0)` — buckling constant term, P-Δ coupling and optional
//! modal / response-spectrum stress stiffening.  `N0` is **not** a
//! load: it never enters the static right-hand side and is not an
//! internal-force offset (the `K_G(N0)·u` second-order force does
//! appear in end-force recovery when a P-Δ axial vector is active,
//! exactly as for P-Δ forces).  Without any second-order path the
//! static result is bit-identical to the model without initial
//! forces, and that state is reported as an explicit warning
//! instead of silently doing nothing.
//!
//! IFb adds the equilibrium (eigenstress) form: a per-member
//! initial end-force vector `f0` with `f = k*u + f0` and RHS
//! `-A^T f0` as a pair.  The global baseline state (initial
//! forces alone) enters every load case once and every
//! combination exactly once (baseline + factored increments);
//! stage-tagged entries apply as increments in the named
//! construction stage under the new `Initial` source, which
//! Summation (CS) and design include by default.  Civil NX
//! native fields are unverified — everything here is partial.
//!
//! Standing rules (locked scope, 2026-12-27):
//! - one global initial state, never per load case;
//! - the two modes are mutually exclusive; the non-current table
//!   is preserved frozen and never silently activated by
//!   import / export / copy round-trips;
//! - a member defined in both tables, or twice in one table, is
//!   rejected at the data layer (GUI / CSV / AI / MGT share the
//!   same validation);
//! - effective `N0 = table value × global factor × analysis
//!   participation factor` (multiplicative chain), and result
//!   surfaces show the effective value;
//! - unlisted members take `N0 = 0`, stated explicitly with a
//!   coverage report — never presented as full coverage;
//! - a cable member whose pretension stiffening is already
//!   counted on the same path (Ernst modulus or a pretension
//!   load) is rejected; a cable without counted stiffening is
//!   allowed with a warning;
//! - initial force is not an initial geometric imperfection.

use nx_i18n::trf;
use serde::{Deserialize, Serialize};

/// Which initial-force semantics is active.  The non-current
/// table is preserved frozen (see module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum InitialForceMode {
    /// `N0` enters `K_G` only (IFa).
    #[default]
    GeometricOnly,
    /// Eigenstress `f = k·u + f0` (IFb; table reserved in IFa).
    Equilibrium,
}

impl InitialForceMode {
    pub const ALL: [Self; 2] = [Self::GeometricOnly, Self::Equilibrium];

    /// Civil-style English label (zh_table key).
    pub fn label(self) -> &'static str {
        match self {
            Self::GeometricOnly => "Geometric Stiffness Only",
            Self::Equilibrium => "Equilibrium (Eigenstress)",
        }
    }
}

/// How `N0` couples into the P-Δ iteration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PDeltaCoupling {
    /// `N_total = N0 + N_combination(u)`, iterated (default).
    #[default]
    Add,
    /// `K_G` fixed at `N0`; the combination axial force does not
    /// update the geometric stiffness.
    Fixed,
    /// `N0` does not participate in P-Δ.
    Ignore,
}

impl PDeltaCoupling {
    pub const ALL: [Self; 3] = [Self::Add, Self::Fixed, Self::Ignore];

    pub fn label(self) -> &'static str {
        match self {
            Self::Add => "Add to P-Delta Axial Force",
            Self::Fixed => "Fixed at Initial Force",
            Self::Ignore => "Ignore in P-Delta",
        }
    }
}

/// How `N0` participates in buckling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BucklingParticipation {
    /// Constant term: not scaled by λ (default).
    #[default]
    Constant,
    /// Variable term: scaled by λ with the reference loads.
    Variable,
    /// Does not participate in buckling.
    Ignore,
}

impl BucklingParticipation {
    pub const ALL: [Self; 3] = [Self::Constant, Self::Variable, Self::Ignore];

    pub fn label(self) -> &'static str {
        match self {
            Self::Constant => "Constant Term (Not Scaled by λ)",
            Self::Variable => "Variable Term (Scaled by λ)",
            Self::Ignore => "Ignore in Buckling",
        }
    }
}

/// One geometric-stiffness initial force: member axial force `n`
/// in newtons, tension positive.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeometricInitialForce {
    pub member: u32,
    pub n: f64,
}

impl Default for GeometricInitialForce {
    fn default() -> Self {
        Self { member: 0, n: 0.0 }
    }
}

/// One equilibrium initial element force (IFb; structure reserved
/// in IFa so frozen data round-trips).  `f` is the 12-component
/// local end-force vector; `stage` names the construction stage
/// at which it is applied (IFb).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ElementInitialForce {
    pub member: u32,
    pub f: [f64; 12],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
}

impl Default for ElementInitialForce {
    fn default() -> Self {
        Self {
            member: 0,
            f: [0.0; 12],
            stage: None,
        }
    }
}

fn one() -> f64 {
    1.0
}

fn is_one(v: &f64) -> bool {
    *v == 1.0
}

/// Initial-force data + control block (Civil NX *Initial Forces
/// for Geometric Stiffness* + *Initial Forces Control Data*,
/// partial).  Stored in `LoadsData::initial_forces`, additive:
/// absent in old files means the default (no initial forces).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InitialForceData {
    pub mode: InitialForceMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub geometric: Vec<GeometricInitialForce>,
    /// IFb equilibrium table (reserved; frozen in IFa).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub element: Vec<ElementInitialForce>,
    /// Global factor applied to every table value.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub global_factor: f64,
    pub p_delta_coupling: PDeltaCoupling,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub p_delta_factor: f64,
    pub buckling: BucklingParticipation,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub buckling_factor: f64,
    /// Modal / RS stress stiffening `K + K_G(N0)` (default off:
    /// existing modal results stay bit-identical).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub modal_stress_stiffening: bool,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub modal_factor: f64,
    /// IFb element-balance relative tolerance for the force
    /// residual (normalised by max |F| of `f0`).
    #[serde(
        default = "default_balance_tol",
        skip_serializing_if = "is_default_balance_tol"
    )]
    pub balance_force_tol: f64,
    /// IFb element-balance relative tolerance for the moment
    /// residual (normalised by max(max |M|, L * max |F|)).
    #[serde(
        default = "default_balance_tol",
        skip_serializing_if = "is_default_balance_tol"
    )]
    pub balance_moment_tol: f64,
    /// IFb: modal / RS stress stiffening from the equilibrium
    /// baseline axial force (default on — the structure really
    /// sits in that state; turning it off warns).
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub equilibrium_modal_stiffening: bool,
}

fn default_balance_tol() -> f64 {
    1e-6
}

fn is_default_balance_tol(v: &f64) -> bool {
    *v == default_balance_tol()
}

fn yes() -> bool {
    true
}

fn is_yes(v: &bool) -> bool {
    *v
}

/// IFb Load Contribution for Non Linear Load Case (Design >
/// Common Parameter, entry-level partial): per-load-case
/// contribution factors for nonlinear results entering design
/// combinations.  Civil NX native semantics are unverified, so
/// the factors are recorded / validated / carried but **not**
/// applied to any design combination — no invented algorithm.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadContributionData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<LoadContributionEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadContributionEntry {
    /// Load case id.
    pub case: u32,
    pub factor: f64,
}

impl Default for LoadContributionEntry {
    fn default() -> Self {
        Self {
            case: 0,
            factor: 1.0,
        }
    }
}

impl LoadContributionData {
    pub fn is_default(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut seen: Vec<u32> = Vec::new();
        for e in &self.entries {
            if !e.factor.is_finite() {
                return Err(trf!(
                    "load contribution: case {} has a non-finite factor",
                    "荷载贡献：工况 {} 的系数非有限",
                    e.case
                ));
            }
            if seen.contains(&e.case) {
                return Err(trf!(
                    "load contribution: case {} is defined twice",
                    "荷载贡献：工况 {} 重复定义",
                    e.case
                ));
            }
            seen.push(e.case);
        }
        Ok(())
    }
}

/// IFb constant-fill helper: the balanced `f0` of a constant
/// axial force `n` (tension +) and constant mean bending
/// moments `my` / `mz` (stage mean convention
/// `My = (f[4]-f[10])/2`, `Mz = (f[11]-f[5])/2`).  Sign basis
/// locked by benchmark: a tension member is
/// `f = [-N, 0, 0, 0, My, -Mz, +N, 0, 0, 0, -My, +Mz]`.
pub fn constant_fill(n: f64, my: f64, mz: f64) -> [f64; 12] {
    [-n, 0.0, 0.0, 0.0, my, -mz, n, 0.0, 0.0, 0.0, -my, mz]
}

/// Element-equilibrium residual of `f0` for a member of length
/// `l` (local axes, no member loads): `(sum F, sum M about i)`
/// with the `L x F_j` term included.
pub fn balance_residual(f: &[f64; 12], l: f64) -> ([f64; 3], [f64; 3]) {
    (
        [f[0] + f[6], f[1] + f[7], f[2] + f[8]],
        [
            f[3] + f[9],
            f[4] + f[10] - l * f[8],
            f[5] + f[11] + l * f[7],
        ],
    )
}

impl Default for InitialForceData {
    fn default() -> Self {
        Self {
            mode: InitialForceMode::GeometricOnly,
            geometric: Vec::new(),
            element: Vec::new(),
            global_factor: 1.0,
            p_delta_coupling: PDeltaCoupling::Add,
            p_delta_factor: 1.0,
            buckling: BucklingParticipation::Constant,
            buckling_factor: 1.0,
            modal_stress_stiffening: false,
            modal_factor: 1.0,
            balance_force_tol: default_balance_tol(),
            balance_moment_tol: default_balance_tol(),
            equilibrium_modal_stiffening: true,
        }
    }
}

/// Coverage of the geometric table over the model's members.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InitialForceCoverage {
    pub listed: usize,
    pub total_members: usize,
    /// Largest |effective N0| at factor 1 (table × global).
    pub max_abs_n0: f64,
    pub n_tension: usize,
    pub n_compression: usize,
}

impl InitialForceData {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// True when the geometric table is the active mode and has
    /// entries (the frozen table never counts as active).
    pub fn geometric_active(&self) -> bool {
        self.mode == InitialForceMode::GeometricOnly && !self.geometric.is_empty()
    }

    /// True when the element table is the active mode and has
    /// entries (the frozen table never counts as active).
    pub fn equilibrium_active(&self) -> bool {
        self.mode == InitialForceMode::Equilibrium && !self.element.is_empty()
    }

    /// Non-stage element entries (the global baseline state).
    pub fn baseline_entries(&self) -> Vec<&ElementInitialForce> {
        if self.mode != InitialForceMode::Equilibrium {
            return Vec::new();
        }
        self.element.iter().filter(|e| e.stage.is_none()).collect()
    }

    /// Stage-tagged element entries (Initial Element Forces (CS)).
    pub fn stage_entries(&self) -> Vec<&ElementInitialForce> {
        if self.mode != InitialForceMode::Equilibrium {
            return Vec::new();
        }
        self.element.iter().filter(|e| e.stage.is_some()).collect()
    }

    /// Effective `f0` of one entry (table x global factor).
    pub fn effective_f0(&self, e: &ElementInitialForce) -> [f64; 12] {
        e.f.map(|v| v * self.global_factor)
    }

    /// IFb balance check of one entry against its member length.
    /// Force and moment residuals are normalised separately
    /// (force by max |F|, moment by max(max |M|, L*max |F|));
    /// an unbalanced `f0` is rejected by default — it is never
    /// silently absorbed or converted to nodal loads.  `f0` is
    /// the eigenstress end force **without member loads**: end
    /// forces extracted from a result that balanced distributed
    /// load / self weight / temperature must have the member-load
    /// fixed-end forces deducted first.
    pub fn check_balance(&self, e: &ElementInitialForce, length: f64) -> Result<(), String> {
        let f = self.effective_f0(e);
        let (rf, rm) = balance_residual(&f, length);
        let max_f = [0, 1, 2, 6, 7, 8]
            .iter()
            .map(|&i| f[i].abs())
            .fold(0.0f64, f64::max);
        let max_m = [3, 4, 5, 9, 10, 11]
            .iter()
            .map(|&i| f[i].abs())
            .fold(0.0f64, f64::max);
        let scale_f = max_f.max(1e-12);
        let scale_m = max_m.max(length.abs() * max_f).max(1e-12);
        let res_f = rf.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        let res_m = rm.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        if res_f > self.balance_force_tol * scale_f || res_m > self.balance_moment_tol * scale_m {
            return Err(trf!(
                "initial forces: element {} initial end forces are not in element equilibrium (force residual {:.4e} N, moment residual {:.4e} N*m; tolerances {} / {} relative). f0 is the eigenstress end force without member loads — if it was extracted from a result balancing distributed load / self weight / temperature, deduct the member-load fixed-end forces first; anchorage / deviation concentrated forces belong in nodal loads or the tendon path, not f0",
                "初始力：单元 {} 的初始端力不满足单元平衡（力残差 {:.4e} N、力矩残差 {:.4e} N·m；相对容差 {} / {}）。f0 是无构件荷载时的本征端力——若取自平衡着分布荷载/自重/温度的结果，须先扣除构件荷载固端力；锚固/转向集中力应走节点荷载或预应力筋路径，不要塞进 f0",
                e.member,
                res_f,
                res_m,
                self.balance_force_tol,
                self.balance_moment_tol
            ));
        }
        Ok(())
    }

    /// Data-layer validation shared by GUI / CSV / AI / MGT:
    /// finite values, no duplicate member in a table, no member
    /// in both tables.  Member existence and the cable rule need
    /// model context — see [`Self::validate_against`].
    pub fn validate(&self) -> Result<(), String> {
        for (name, v) in [
            ("global factor", self.global_factor),
            ("P-Delta factor", self.p_delta_factor),
            ("buckling factor", self.buckling_factor),
            ("modal factor", self.modal_factor),
            ("balance force tolerance", self.balance_force_tol),
            ("balance moment tolerance", self.balance_moment_tol),
        ] {
            if !v.is_finite() {
                return Err(trf!(
                    "initial forces: the {name} must be finite",
                    "初始力：{name} 必须有限"
                ));
            }
        }
        if self.balance_force_tol < 0.0 || self.balance_moment_tol < 0.0 {
            return Err(trf!(
                "initial forces: balance tolerances must not be negative",
                "初始力：平衡容差不得为负"
            ));
        }
        let mut seen: Vec<u32> = Vec::new();
        for g in &self.geometric {
            if !g.n.is_finite() {
                return Err(trf!(
                    "initial forces: element {} has a non-finite N0",
                    "初始力：单元 {} 的 N0 非有限",
                    g.member
                ));
            }
            if seen.contains(&g.member) {
                return Err(trf!(
                    "initial forces: element {} is defined twice in the geometric table",
                    "初始力：单元 {} 在几何刚度表中重复定义",
                    g.member
                ));
            }
            seen.push(g.member);
        }
        let mut seen_el: Vec<u32> = Vec::new();
        for e in &self.element {
            if e.f.iter().any(|v| !v.is_finite()) {
                return Err(trf!(
                    "initial forces: element {} has a non-finite end force",
                    "初始力：单元 {} 的端力非有限",
                    e.member
                ));
            }
            if seen_el.contains(&e.member) {
                return Err(trf!(
                    "initial forces: element {} is defined twice in the element table",
                    "初始力：单元 {} 在单元内力表中重复定义",
                    e.member
                ));
            }
            if seen.contains(&e.member) {
                return Err(trf!(
                    "initial forces: element {} is defined in both the geometric and the element table — the two modes are mutually exclusive",
                    "初始力：单元 {} 同时出现在几何刚度表与单元内力表——两种模式互斥",
                    e.member
                ));
            }
            seen_el.push(e.member);
        }
        Ok(())
    }

    /// Model-context validation: member existence plus the cable
    /// rule.  Returns warnings for allowed-but-noted entries
    /// (cable without counted pretension stiffening).
    ///
    /// `cable_stiffening_counted(member)` reports whether the
    /// member is a cable whose pretension stiffening is already
    /// counted on the analysis path (Ernst modulus or a
    /// pretension load); `is_cable(member)` whether it is a cable
    /// at all.
    pub fn validate_against(
        &self,
        members: &[u32],
        is_cable: impl Fn(u32) -> bool,
        cable_stiffening_counted: impl Fn(u32) -> bool,
    ) -> Result<Vec<String>, String> {
        self.validate()?;
        let mut warnings = Vec::new();
        for g in &self.geometric {
            if !members.contains(&g.member) {
                return Err(trf!(
                    "initial forces: element {} does not exist",
                    "初始力：单元 {} 不存在",
                    g.member
                ));
            }
            if cable_stiffening_counted(g.member) {
                return Err(trf!(
                    "initial forces: element {} is a cable whose pretension stiffening is already counted (Ernst modulus / pretension load) — a geometric initial force would double-count the tension stiffening; remove the entry or the pretension",
                    "初始力：单元 {} 是索且初拉力刚化已计入（Ernst 模量/初拉力荷载）——几何初始力会重复计入张力刚化；请删除该条目或初拉力",
                    g.member
                ));
            }
            if is_cable(g.member) {
                warnings.push(trf!(
                    "initial forces: element {} is a cable without counted pretension stiffening — the geometric initial force is its only tension-stiffening source (partial)",
                    "初始力：单元 {} 是索且初拉力刚化未计入——几何初始力是其唯一的张力刚化来源（partial）",
                    g.member
                ));
            }
        }
        for e in &self.element {
            if !members.contains(&e.member) {
                return Err(trf!(
                    "initial forces: element {} does not exist",
                    "初始力：单元 {} 不存在",
                    e.member
                ));
            }
        }
        Ok(warnings)
    }

    /// Position-indexed effective axial vector `N0` for the
    /// member-id order given, scaled by
    /// `global_factor × analysis_factor`.  Unlisted members are
    /// zero.  `None` when the geometric table is not active
    /// (frozen mode or empty), so callers keep the exact
    /// no-initial-force solver path.
    pub fn axial_vector(&self, member_ids: &[u32], analysis_factor: f64) -> Option<Vec<f64>> {
        if !self.geometric_active() {
            return None;
        }
        let scale = self.global_factor * analysis_factor;
        let mut out = vec![0.0; member_ids.len()];
        for g in &self.geometric {
            if let Some(pos) = member_ids.iter().position(|id| *id == g.member) {
                out[pos] = g.n * scale;
            }
        }
        Some(out)
    }

    /// Effective N0 of one member at an analysis factor
    /// (table × global × analysis), for result surfaces.
    pub fn effective_n0(&self, member: u32, analysis_factor: f64) -> f64 {
        self.geometric
            .iter()
            .find(|g| g.member == member)
            .map(|g| g.n * self.global_factor * analysis_factor)
            .unwrap_or(0.0)
    }

    pub fn coverage(&self, total_members: usize) -> InitialForceCoverage {
        let mut cov = InitialForceCoverage {
            listed: self.geometric.len(),
            total_members,
            max_abs_n0: 0.0,
            n_tension: 0,
            n_compression: 0,
        };
        for g in &self.geometric {
            let eff = g.n * self.global_factor;
            cov.max_abs_n0 = cov.max_abs_n0.max(eff.abs());
            if eff > 0.0 {
                cov.n_tension += 1;
            } else if eff < 0.0 {
                cov.n_compression += 1;
            }
        }
        cov
    }

    /// Which analysis paths the geometric initial force actually
    /// reaches under the current control data and the analyses
    /// configured in the model.  Empty = defined but no effective
    /// path (a silent non-effect the caller must warn about).
    pub fn effective_paths(
        &self,
        has_p_delta: bool,
        has_buckling: bool,
        has_modal: bool,
    ) -> Vec<&'static str> {
        let mut paths = Vec::new();
        if !self.geometric_active() {
            return paths;
        }
        if has_p_delta && self.p_delta_coupling != PDeltaCoupling::Ignore {
            paths.push("P-Delta");
        }
        if has_buckling && self.buckling != BucklingParticipation::Ignore {
            paths.push("Buckling");
        }
        if has_modal && self.modal_stress_stiffening {
            paths.push("Modal/RS stress stiffening");
        }
        paths
    }

    /// Standing warnings for the current definition (no effective
    /// path, frozen table, design-force exclusion).  Cable
    /// warnings come from [`Self::validate_against`].
    pub fn warnings(&self, has_p_delta: bool, has_buckling: bool, has_modal: bool) -> Vec<String> {
        let mut out = Vec::new();
        match self.mode {
            InitialForceMode::GeometricOnly => {
                if !self.element.is_empty() {
                    out.push(trf!(
                        "initial forces: {} element-table entr(ies) are frozen (non-current mode) and do not take effect",
                        "初始力：{} 条单元内力表条目处于冻结状态（非当前模式），不生效",
                        self.element.len()
                    ));
                }
                if self.geometric_active()
                    && self
                        .effective_paths(has_p_delta, has_buckling, has_modal)
                        .is_empty()
                {
                    out.push(trf!(
                        "initial forces: {} geometric entr(ies) are defined but reach no analysis path (no P-Delta coupling, buckling participation or modal stress stiffening is active) — results do not include them",
                        "初始力：已定义 {} 条几何初始力但无生效路径（P-Delta 耦合、屈曲参与、模态应力刚化均未启用）——结果不含初始力",
                        self.geometric.len()
                    ));
                }
                if self.geometric_active() {
                    out.push(trf!(
                        "initial forces: N0 enters geometric stiffness only and is NOT included in design axial forces / reactions (partial) — check design forces separately if the initial force is a real preload",
                        "初始力：N0 仅进入几何刚度，未计入设计轴力/反力（partial）——若初始力是真实预载，设计内力须另行核对"
                    ));
                }
            }
            InitialForceMode::Equilibrium => {
                if !self.geometric.is_empty() {
                    out.push(trf!(
                        "initial forces: {} geometric entr(ies) are frozen (non-current mode) and do not take effect",
                        "初始力：{} 条几何初始力条目处于冻结状态（非当前模式），不生效",
                        self.geometric.len()
                    ));
                }
                if self.equilibrium_active() {
                    let n_base = self.baseline_entries().len();
                    let n_stage = self.stage_entries().len();
                    out.push(trf!(
                        "initial forces: equilibrium (eigenstress) baseline active ({} baseline entr(ies) counted once in every case / combination, {} CS entr(ies) applied in their stage under the Initial source, included in Summation (CS) and design by default; partial — Civil NX native semantics unverified). Design forces include the baseline",
                        "初始力：平衡（本征应力）基准生效（{} 条基准条目在每个工况/组合中只计一次，{} 条 CS 条目在指定阶段以 Initial 来源施加，Summation (CS) 与设计默认包含；partial——Civil NX 原生语义未核实）。设计内力含基准",
                        n_base,
                        n_stage
                    ));
                    if !self.equilibrium_modal_stiffening {
                        out.push(trf!(
                            "initial forces: equilibrium modal stress stiffening is OFF — modal / RS use the linear stiffness although the structure sits in the baseline state (partial)",
                            "初始力：平衡型模态应力刚化已关闭——结构处于基准状态但模态/反应谱使用线性刚度（partial）"
                        ));
                    }
                }
            }
        }
        out
    }

    /// Warning for an analysis path the geometric initial force
    /// does not follow (time history / moving load / construction
    /// stages / material nonlinearity use the linear stiffness):
    /// stated on the result, never silent.  `None` when inactive.
    pub fn not_followed_warning(&self, analysis_en: &str, analysis_zh: &str) -> Option<String> {
        if self.equilibrium_active() {
            return Some(trf!(
                "initial forces: equilibrium baseline does not follow {analysis_en} as an increment (linear / uncoupled path, partial) — this result is the increment only; the baseline is counted once in static cases / combinations, not here",
                "初始力：平衡基准不作为增量跟随{analysis_zh}（线性/未耦合路径，partial）——本结果仅为增量；基准在静力工况/组合中只计一次，不在此处"
            ));
        }
        if !self.geometric_active() {
            return None;
        }
        Some(trf!(
            "initial forces: geometric N0 does not follow {analysis_en} (linear stiffness, partial) — this result does not include stress stiffening",
            "初始力：几何 N0 不跟随{analysis_zh}（线性刚度，partial）——本结果不含应力刚化"
        ))
    }

    /// Drop every reference to member `m` (delete cascade).
    pub fn remove_member(&mut self, m: u32) {
        self.geometric.retain(|g| g.member != m);
        self.element.retain(|e| e.member != m);
    }
}

impl crate::edit_model::EditModel {
    /// IFb full data-layer validation against this model: table
    /// rules, member existence, cable conditional rejection
    /// (both tables), element balance, pin-released-end
    /// rejection and stage-name existence.  `active_only`
    /// limits the element checks to the active mode (analysis
    /// runs); the GUI / AI / MGT apply path validates everything
    /// so a frozen table cannot carry a silent error into a
    /// later mode switch.
    pub fn validate_initial_forces(&self, active_only: bool) -> Result<Vec<String>, String> {
        self.validate_initial_forces_opts(active_only, false)
    }

    /// As [`Self::validate_initial_forces`], optionally allowing
    /// dangling stage names as warnings (MGT import: construction
    /// stages themselves are counted uncarried, so a CS entry's
    /// stage may legitimately be absent until recreated — the
    /// analysis run still errors on it, never silently skips).
    pub fn validate_initial_forces_opts(
        &self,
        active_only: bool,
        allow_dangling_stage: bool,
    ) -> Result<Vec<String>, String> {
        let ifd = &self.loads().initial_forces;
        let member_ids: Vec<u32> = self.members().iter().map(|m| m.id.0).collect();
        let cable = &self.loads().cable;
        let counted = |m: u32| {
            cable.element(m).is_some_and(|c| c.ernst)
                || cable
                    .pretensions
                    .iter()
                    .any(|p| p.member == m && p.force != 0.0)
        };
        let mut warnings =
            ifd.validate_against(&member_ids, |m| cable.element(m).is_some(), counted)?;
        let check_element = !active_only || ifd.mode == InitialForceMode::Equilibrium;
        if check_element {
            let stage_names: Vec<&str> = self
                .construction()
                .stages
                .iter()
                .map(|s| s.name.as_str())
                .collect();
            for e in &ifd.element {
                let member = self
                    .member(crate::edit_model::MemberId(e.member))
                    .ok_or_else(|| {
                        trf!(
                            "initial forces: element {} does not exist",
                            "初始力：单元 {} 不存在",
                            e.member
                        )
                    })?;
                if counted(e.member) {
                    return Err(trf!(
                        "initial forces: element {} is a cable whose pretension stiffening is already counted (Ernst modulus / pretension load) — an equilibrium initial force would double-count the tension; remove the entry or the pretension",
                        "初始力：单元 {} 是索且初拉力刚化已计入（Ernst 模量/初拉力荷载）——平衡初始力会重复计入张力；请删除该条目或初拉力",
                        e.member
                    ));
                }
                if cable.element(e.member).is_some() {
                    warnings.push(trf!(
                        "initial forces: element {} is a cable without counted pretension stiffening — the equilibrium initial force is its only tension source (partial)",
                        "初始力：单元 {} 是索且初拉力刚化未计入——平衡初始力是其唯一的张力来源（partial）",
                        e.member
                    ));
                }
                // Pin-released rotational DOFs cannot carry f0:
                // condensation + masking would silently swallow it.
                let f = ifd.effective_f0(e);
                let scale = f.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
                for (k, slot) in [3usize, 4, 5, 9, 10, 11].into_iter().enumerate() {
                    if member.releases[k].is_pin() && f[slot].abs() > 1e-9 * scale.max(1.0) {
                        return Err(trf!(
                            "initial forces: element {} has an initial end force on a pin-released rotational DOF (component {}) — a hinge transmits no moment; remove the release or zero that component",
                            "初始力：单元 {} 在铰释放转动自由度上有初始端力（分量 {}）——铰不传递弯矩；请取消释放或将该分量置零",
                            e.member,
                            slot
                        ));
                    }
                    if member.releases[k].is_spring() && f[slot].abs() > 1e-9 * scale.max(1.0) {
                        warnings.push(trf!(
                            "initial forces: element {} initial end force acts on a semi-rigid (spring) end (component {}) — condensed recovery applies (partial)",
                            "初始力：单元 {} 的初始端力作用于半刚性（弹簧）端（分量 {}）——按凝聚恢复处理（partial）",
                            e.member,
                            slot
                        ));
                    }
                }
                let length = self.member_length(member.id).unwrap_or(0.0);
                ifd.check_balance(e, length)?;
                if let Some(stage) = &e.stage {
                    if !stage_names.contains(&stage.as_str()) {
                        if allow_dangling_stage {
                            warnings.push(trf!(
                                "initial forces: element {} initial force (CS) names construction stage '{}', which does not exist in this model — recreate the stage before running; the entry is preserved, not applied",
                                "初始力：单元 {} 的初始力（CS）指定施工阶段“{}”，本模型中不存在——运行前请重建该阶段；条目保留、不施加",
                                e.member,
                                stage
                            ));
                            continue;
                        }
                        return Err(trf!(
                            "initial forces: element {} initial force (CS) names construction stage '{}', which does not exist (renamed or deleted?) — fix the stage name",
                            "初始力：单元 {} 的初始力（CS）指定施工阶段“{}”，该阶段不存在（已改名或删除？）——请修正阶段名",
                            e.member,
                            stage
                        ));
                    }
                }
            }
        }
        Ok(warnings)
    }

    /// Inject the active baseline (non-stage) equilibrium
    /// entries into a frame model built from this model
    /// (member order = storage order).  No-op outside
    /// equilibrium mode.
    pub fn apply_initial_forces_to_frame(&self, fm: &mut structural_analysis::FrameModel3D) {
        let ifd = &self.loads().initial_forces;
        if ifd.mode != InitialForceMode::Equilibrium {
            return;
        }
        let forces: Vec<(usize, [f64; 12])> = ifd
            .baseline_entries()
            .iter()
            .filter_map(|e| {
                self.members()
                    .iter()
                    .position(|m| m.id.0 == e.member)
                    .map(|pos| (pos, ifd.effective_f0(e)))
            })
            .collect();
        if !forces.is_empty() {
            fm.set_initial_element_forces(forces);
        }
    }

    /// Frame model for an increment-only path (moving load,
    /// time history, material / cable nonlinearity): the IFb
    /// baseline is stripped so it cannot leak into increments;
    /// callers warn via `not_followed_warning`.
    pub fn to_frame_model_increment_for_case(
        &self,
        case: crate::edit_model::LoadCaseId,
    ) -> Result<structural_analysis::FrameModel3D, crate::edit_model::EditError> {
        let mut fm = self.to_frame_model_for_case(case)?;
        fm.clear_initial_element_forces();
        Ok(fm)
    }

    /// Increment frame model without Boundary Change / PostCS
    /// filtering — for callers that already resolved their own
    /// boundary plan (CSa moving load) or whose plan removed
    /// nothing.
    pub fn to_frame_model_increment_no_boundary_change(
        &self,
        case: crate::edit_model::LoadCaseId,
    ) -> Result<structural_analysis::FrameModel3D, crate::edit_model::EditError> {
        let mut fm = self.to_frame_model_for_case_no_boundary_change(case)?;
        fm.clear_initial_element_forces();
        Ok(fm)
    }

    /// IFb baseline state: initial forces alone (no case loads),
    /// solved on the same operator (`axial` = P-Delta axial
    /// vector when active).  `None` without baseline entries.
    pub fn initial_baseline_result(
        &self,
        axial: Option<&[f64]>,
    ) -> Option<Result<structural_analysis::FrameAnalysisResult3D, String>> {
        let ifd = &self.loads().initial_forces;
        if ifd.baseline_entries().is_empty() {
            return None;
        }
        let first = self.load_cases().first()?.id;
        let solve = || -> Result<structural_analysis::FrameAnalysisResult3D, String> {
            self.validate_initial_forces(true)?;
            let mut fm = self
                .to_frame_model_for_case(first)
                .map_err(|e| e.message())?;
            fm.clear_loads();
            let mut solver = structural_analysis::FrameSolver3D::from_model_with_axial(&fm, axial)
                .map_err(|e| format!("{e}"))?;
            solver.set_solver(section_properties::SolverSelection::Auto);
            solver.solve().map_err(|e| format!("{e}"))
        };
        Some(solve())
    }

    /// Baseline member axial forces (tension +), for P-Delta /
    /// buckling constant term / modal stress stiffening.
    pub fn initial_baseline_axial(&self) -> Option<Result<Vec<f64>, String>> {
        self.initial_baseline_result(None)
            .map(|r| r.map(|res| structural_analysis::member_axial_forces(&res)))
    }

    /// IFb Equilibrium Element Nodal Forces rows
    /// `(member id, node id, [Fx, Fy, Fz, Mx, My, Mz])`, global
    /// axes, read-only export of `-A^T f0` for the baseline
    /// entries (stage entries listed with their stage in the
    /// table surface; this export covers the baseline).
    pub fn equilibrium_nodal_rows(&self) -> Result<Vec<(u32, u32, [f64; 6])>, String> {
        let first = self
            .load_cases()
            .first()
            .map(|c| c.id)
            .ok_or("no load case")?;
        let fm = self
            .to_frame_model_for_case(first)
            .map_err(|e| e.message())?;
        let rows = fm.equilibrium_nodal_forces().map_err(|e| format!("{e}"))?;
        Ok(rows
            .into_iter()
            .map(|(mi, ni, f)| (self.members()[mi].id.0, self.nodes()[ni].id.0, f))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> InitialForceData {
        InitialForceData {
            geometric: vec![
                GeometricInitialForce {
                    member: 1,
                    n: -2.0e6,
                },
                GeometricInitialForce {
                    member: 3,
                    n: 5.0e5,
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn axial_vector_position_indexed_and_scaled() {
        let mut d = data();
        d.global_factor = 2.0;
        let v = d.axial_vector(&[1, 2, 3], 0.5).unwrap();
        assert_eq!(v, vec![-2.0e6, 0.0, 5.0e5]);
        assert_eq!(d.effective_n0(1, 0.5), -2.0e6);
        assert_eq!(d.effective_n0(2, 0.5), 0.0);
        // Frozen mode: no vector, exact no-initial-force path.
        d.mode = InitialForceMode::Equilibrium;
        assert!(d.axial_vector(&[1, 2, 3], 1.0).is_none());
        assert!(!d.geometric_active());
    }

    #[test]
    fn duplicates_and_both_tables_rejected() {
        let mut d = data();
        d.geometric
            .push(GeometricInitialForce { member: 1, n: 1.0 });
        assert!(d.validate().is_err());
        let mut d = data();
        d.element.push(ElementInitialForce {
            member: 3,
            ..Default::default()
        });
        assert!(d.validate().is_err());
        let mut d = data();
        d.geometric[0].n = f64::NAN;
        assert!(d.validate().is_err());
    }

    #[test]
    fn cable_conditional_rejection() {
        let d = data();
        // Member 1 is a cable with counted stiffening: reject.
        assert!(
            d.validate_against(&[1, 2, 3], |m| m == 1, |m| m == 1)
                .is_err()
        );
        // Cable without counted stiffening: allowed + warning.
        let w = d
            .validate_against(&[1, 2, 3], |m| m == 1, |_| false)
            .unwrap();
        assert_eq!(w.len(), 1);
        // Unknown member: reject.
        assert!(d.validate_against(&[2, 3], |_| false, |_| false).is_err());
    }

    #[test]
    fn coverage_and_effective_paths() {
        let d = data();
        let cov = d.coverage(10);
        assert_eq!(cov.listed, 2);
        assert_eq!(cov.total_members, 10);
        assert_eq!(cov.n_compression, 1);
        assert_eq!(cov.n_tension, 1);
        assert_eq!(cov.max_abs_n0, 2.0e6);
        // Nothing configured: no path + warning names it.
        assert!(d.effective_paths(false, false, false).is_empty());
        let w = d.warnings(false, false, false);
        assert!(
            w.iter()
                .any(|s| s.contains("no analysis path") || s.contains("无生效路径"))
        );
        // P-Delta configured: path present, no such warning.
        assert_eq!(d.effective_paths(true, false, false), vec!["P-Delta"]);
        let w = d.warnings(true, false, false);
        assert!(
            !w.iter()
                .any(|s| s.contains("no analysis path") || s.contains("无生效路径"))
        );
        // Design exclusion always stated while active.
        assert!(w.iter().any(|s| s.contains("design") || s.contains("设计")));
    }

    #[test]
    fn serde_default_round_trip() {
        let d = InitialForceData::default();
        assert!(d.is_default());
        let s = serde_json::to_string(&d).unwrap();
        let back: InitialForceData = serde_json::from_str(&s).unwrap();
        assert_eq!(back, d);
        // Old files: empty object = default.
        let back: InitialForceData = serde_json::from_str("{}").unwrap();
        assert_eq!(back, d);
    }

    // -- IFa benchmarks (locked scope) -------------------------------

    use crate::dynamics::{BucklingControl, BucklingTerm, EigenControl, PDeltaControl};
    use crate::edit_model::{EditModel, NodalLoadSpec};
    use section_properties::SolverSelection;

    fn portal_with_n0(n0: f64) -> EditModel {
        let mut m = crate::model::build_portal_edit();
        let cols: Vec<u32> = vec![m.members()[0].id.0, m.members()[2].id.0];
        m.edit_loads(|l| {
            l.initial_forces.geometric = cols
                .iter()
                .map(|&member| GeometricInitialForce { member, n: n0 })
                .collect();
        })
        .unwrap();
        m
    }

    #[test]
    fn benchmark_static_bit_identical_without_p_delta() {
        // GeometricOnly without a P-Delta path: the static solve
        // is bit-identical to the model without initial forces.
        let plain = crate::model::build_portal_edit();
        let with = portal_with_n0(-1.0e6);
        assert!(with.run_p_delta().unwrap().is_none());
        let a = plain.to_frame_model().unwrap().solve().unwrap();
        let b = with.to_frame_model().unwrap().solve().unwrap();
        assert_eq!(a.displacements, b.displacements);
        assert_eq!(a.reactions, b.reactions);
    }

    #[test]
    fn benchmark_modal_frequency_rises_with_tension() {
        let freq = |n0: f64, stiffen: bool| {
            let mut m = portal_with_n0(n0);
            m.edit_loads(|l| {
                l.analysis.eigen = Some(EigenControl {
                    n_modes: 3,
                    ..Default::default()
                });
                l.initial_forces.modal_stress_stiffening = stiffen;
            })
            .unwrap();
            let out = m.run_dynamics(SolverSelection::Auto, None).unwrap();
            out.modal.unwrap().frequency[0]
        };
        let f0 = freq(0.0, true);
        let f_tension = freq(2.0e6, true);
        let f_compression = freq(-5.0e4, true);
        assert!(f_tension > f0 * 1.05, "{f_tension} vs {f0}");
        assert!(f_compression < f0, "{f_compression} vs {f0}");
        // Switch off: N0 present but modal result unchanged.
        let f_off = freq(2.0e6, false);
        assert!((f_off - f0).abs() < 1e-9 * f0, "{f_off} vs {f0}");
    }

    #[test]
    fn benchmark_buckling_lambda_halved_by_constant_n0() {
        // Cantilever column, reference case = axial load P at top.
        let build = |n0: Option<f64>| {
            let mut m = EditModel::new();
            let n_base = m.add_node(0.0, 0.0, 0.0).unwrap();
            let n_top = m.add_node(0.0, 0.0, 4.0).unwrap();
            let col = m.add_member(n_base, n_top).unwrap();
            m.fix_node(n_base).unwrap();
            m.set_nodal_load(n_top, NodalLoadSpec::new(0.0, 0.0, -1.0e5, 0.0, 0.0, 0.0))
                .unwrap();
            let case = m.load_cases()[0].id.0;
            m.edit_loads(|l| {
                l.analysis.buckling = Some(BucklingControl {
                    n_modes: 1,
                    positive_only: true,
                    terms: vec![BucklingTerm {
                        case,
                        factor: 1.0,
                        constant: false,
                    }],
                });
                if let Some(n0) = n0 {
                    l.initial_forces.geometric = vec![GeometricInitialForce {
                        member: col.0,
                        n: n0,
                    }];
                }
            })
            .unwrap();
            m
        };
        let lambda0 = build(None)
            .run_dynamics(SolverSelection::Auto, None)
            .unwrap()
            .buckling
            .unwrap()
            .factors[0];
        assert!(lambda0 > 0.0);
        // N0 = -Pcr/2 as constant term halves lambda.
        let pcr = lambda0 * 1.0e5;
        let out = build(Some(-0.5 * pcr))
            .run_dynamics(SolverSelection::Auto, None)
            .unwrap();
        let lambda = out.buckling.unwrap().factors[0];
        assert!(
            (lambda - 0.5 * lambda0).abs() < 0.01 * lambda0,
            "lambda {lambda} vs {}",
            0.5 * lambda0
        );
        assert!(
            out.initial_force_warnings
                .iter()
                .any(|w| w.contains("constant term") || w.contains("常数项"))
        );
    }

    #[test]
    fn benchmark_p_delta_add_vs_fixed_coupling() {
        let run = |coupling: PDeltaCoupling| {
            let mut m = portal_with_n0(-1.0e5);
            let case = m.load_cases()[0].id.0;
            m.edit_loads(|l| {
                l.analysis.p_delta = Some(PDeltaControl {
                    max_iterations: 20,
                    tolerance: 1e-10,
                    terms: vec![(case, 1.0)],
                });
                l.initial_forces.p_delta_coupling = coupling;
            })
            .unwrap();
            let out = m.run_p_delta().unwrap().unwrap();
            // Sway displacement under the lateral case load with
            // the resulting axial vector.
            let fm = m.to_frame_model().unwrap();
            let solver =
                structural_analysis::FrameSolver3D::from_model_with_axial(&fm, Some(&out.axial))
                    .unwrap();
            let r = solver.solve().unwrap();
            (out, r.displacements[2 * 6])
        };
        let (add, sway_add) = run(PDeltaCoupling::Add);
        let (fixed, sway_fixed) = run(PDeltaCoupling::Fixed);
        // Fixed: axial is exactly N0 on the columns, zero on beam.
        assert_eq!(fixed.axial[0], -1.0e5);
        assert_eq!(fixed.axial[1], 0.0);
        assert!(fixed.converged);
        // Add: axial = N0 + combination axial (columns pick up
        // additional compression from overturning on one side).
        assert!(add.converged);
        assert!(add.axial[0] != -1.0e5);
        // Both amplify sway vs the linear solve; additive (more
        // compression in K_G) amplifies at least as much here.
        let plain = crate::model::build_portal_edit();
        let lin = plain.to_frame_model().unwrap().solve().unwrap();
        assert!(
            sway_fixed > lin.displacements[2 * 6],
            "fixed {sway_fixed} add {sway_add} lin {}",
            lin.displacements[2 * 6]
        );
        assert!(sway_add > lin.displacements[2 * 6]);
    }

    #[test]
    fn benchmark_supercritical_modal_warning() {
        let mut m = portal_with_n0(-5.0e8);
        m.edit_loads(|l| {
            l.analysis.eigen = Some(EigenControl {
                n_modes: 3,
                ..Default::default()
            });
            l.initial_forces.modal_stress_stiffening = true;
        })
        .unwrap();
        // X4a: negative eigenvalues are refused at the modal
        // entry gate — an error naming supercritical, never a
        // generic zero mode / warning-only result.
        let e = m
            .run_dynamics(SolverSelection::Auto, None)
            .expect_err("supercritical modal analysis must error");
        assert!(e.contains("supercritical") || e.contains("超临界"), "{e}");
    }

    // -- IFb benchmarks (locked scope) -------------------------------

    fn bar_model(fixed_j: bool, n0: f64) -> (EditModel, u32, u32, u32) {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(4.0, 0.0, 0.0).unwrap();
        let mem = m.add_member(a, b).unwrap();
        m.fix_node(a).unwrap();
        if fixed_j {
            m.fix_node(b).unwrap();
        }
        m.edit_loads(|l| {
            l.initial_forces.mode = InitialForceMode::Equilibrium;
            l.initial_forces.element = vec![ElementInitialForce {
                member: mem.0,
                f: constant_fill(n0, 0.0, 0.0),
                stage: None,
            }];
        })
        .unwrap();
        (m, a.0, b.0, mem.0)
    }

    #[test]
    fn ifb_sign_basis_and_balance() {
        let f = constant_fill(100.0, 10.0, 20.0);
        assert_eq!(f[0], -100.0);
        assert_eq!(f[6], 100.0);
        assert_eq!((f[4] - f[10]) / 2.0, 10.0);
        assert_eq!((f[11] - f[5]) / 2.0, 20.0);
        let (rf, rm) = balance_residual(&f, 4.0);
        assert_eq!(rf, [0.0; 3]);
        assert_eq!(rm, [0.0; 3]);
        // Shear pair with L*F moment balance.
        let mut g = [0.0; 12];
        g[2] = 50.0;
        g[8] = -50.0;
        g[4] = -100.0;
        g[10] = -100.0;
        let (rf, rm) = balance_residual(&g, 4.0);
        assert_eq!(rf, [0.0; 3]);
        assert_eq!(rm, [0.0; 3]);
    }

    #[test]
    fn ifb_determinate_release_three_way() {
        // Free end: eigenstress releases fully — displacement
        // -N*L/(EA), reactions zero, final axial force zero.
        let (m, _a, _b, _mem) = bar_model(false, 1.0e5);
        let base = m.initial_baseline_result(None).unwrap().unwrap();
        let sec = m.members()[0].section;
        let ea = sec.E() * sec.area();
        let expect_u = -1.0e5 * 4.0 / ea;
        assert!(
            (base.displacements[6] - expect_u).abs() < 1e-9 * expect_u.abs(),
            "u {} vs {expect_u}",
            base.displacements[6]
        );
        assert!(base.reactions.iter().all(|r| r.abs() < 1e-6));
        let ax = structural_analysis::member_axial_forces(&base);
        assert!(ax[0].abs() < 1e-6, "final axial {}", ax[0]);
    }

    #[test]
    fn ifb_hyperstatic_redistribution_hand_calc() {
        // Two equal bars in series, both outer ends fixed, f0
        // tension N in the left bar only: middle node moves
        // -N/(2k), both bars end at N/2.
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(4.0, 0.0, 0.0).unwrap();
        let c = m.add_node(8.0, 0.0, 0.0).unwrap();
        let m1 = m.add_member(a, b).unwrap();
        let _m2 = m.add_member(b, c).unwrap();
        m.fix_node(a).unwrap();
        m.fix_node(c).unwrap();
        m.edit_loads(|l| {
            l.initial_forces.mode = InitialForceMode::Equilibrium;
            l.initial_forces.element = vec![ElementInitialForce {
                member: m1.0,
                f: constant_fill(1.0e5, 0.0, 0.0),
                stage: None,
            }];
        })
        .unwrap();
        let base = m.initial_baseline_result(None).unwrap().unwrap();
        let ax = structural_analysis::member_axial_forces(&base);
        assert!((ax[0] - 5.0e4).abs() < 1e-3, "left {}", ax[0]);
        assert!((ax[1] - 5.0e4).abs() < 1e-3, "right {}", ax[1]);
        // Reactions balance the redistributed tension.
        assert!(
            (base.reactions[0] + 5.0e4).abs() < 1e-3,
            "{}",
            base.reactions[0]
        );
        assert!(
            (base.reactions[12] - 5.0e4).abs() < 1e-3,
            "{}",
            base.reactions[12]
        );
    }

    #[test]
    fn ifb_combination_counts_baseline_once() {
        // Fixed-fixed bar, baseline N; two cases with axial end
        // loads; combination 2*case1 - 0.5*case2 must contain
        // the baseline exactly once (not 1.5x).
        // Free end: baseline releases, case increments are
        // pure axial end forces.
        let (mut m, _a, b, _mem) = bar_model(false, 1.0e5);
        let case1 = m.load_cases()[0].id;
        m.set_nodal_load(
            crate::edit_model::NodeId(b),
            crate::edit_model::NodalLoadSpec::new(3.0e4, 0.0, 0.0, 0.0, 0.0, 0.0),
        )
        .unwrap();
        let case2 = m.add_load_case("LL").unwrap();
        m.set_active_case(case2).unwrap();
        m.set_nodal_load(
            crate::edit_model::NodeId(b),
            crate::edit_model::NodalLoadSpec::new(-1.0e4, 0.0, 0.0, 0.0, 0.0, 0.0),
        )
        .unwrap();
        let combo = m.add_load_combination("C1").unwrap();
        m.set_combination_terms(
            combo,
            vec![
                crate::edit_model::ComboTerm {
                    case: case1,
                    factor: 2.0,
                },
                crate::edit_model::ComboTerm {
                    case: case2,
                    factor: -0.5,
                },
            ],
        )
        .unwrap();
        let out =
            crate::app_state::compute_analysis(&m, crate::app_state::SolverBackend::Auto).unwrap();
        let base = out.initial_baseline.as_ref().unwrap();
        let c1 = out.case_result(case1).unwrap();
        let c2 = out.case_result(case2).unwrap();
        let comb = out.combination_result(combo).unwrap();
        for i in 0..base.displacements.len() {
            let expect = base.displacements[i]
                + 2.0 * (c1.displacements[i] - base.displacements[i])
                - 0.5 * (c2.displacements[i] - base.displacements[i]);
            assert!(
                (comb.displacements[i] - expect).abs() < 1e-12,
                "dof {i}: {} vs {expect}",
                comb.displacements[i]
            );
        }
        // Axial end force: baseline 0 (released) + 2*3e4 - 0.5*(-1e4).
        let ax = structural_analysis::member_axial_forces(comb);
        assert!((ax[0] - 6.5e4).abs() < 1e-3, "combo axial {}", ax[0]);
    }

    #[test]
    fn ifb_unbalanced_and_released_rejected() {
        let (mut m, _a, _b, mem) = bar_model(true, 1.0e5);
        // Unbalanced: only i-end axial force.
        m.edit_loads(|l| {
            l.initial_forces.element[0].f = [
                -1.0e5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            ];
        })
        .unwrap();
        let err = m.validate_initial_forces(true).unwrap_err();
        assert!(err.contains("equilibrium") || err.contains("平衡"), "{err}");
        // Moment imbalance beyond the separate moment tolerance.
        m.edit_loads(|l| {
            l.initial_forces.element[0].f = constant_fill(0.0, 1.0e4, 0.0);
            l.initial_forces.element[0].f[10] = 0.0;
        })
        .unwrap();
        assert!(m.validate_initial_forces(true).is_err());
        // Pin-released end carrying a moment: rejected.
        m.edit_loads(|l| {
            l.initial_forces.element[0].f = constant_fill(0.0, 1.0e4, 0.0);
        })
        .unwrap();
        m.set_member_releases(
            crate::edit_model::MemberId(mem),
            [
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid,
            ],
        )
        .unwrap();
        let err = m.validate_initial_forces(true).unwrap_err();
        assert!(err.contains("pin") || err.contains("铰"), "{err}");
    }

    #[test]
    fn ifb_ij_reversal_and_split_invariance() {
        // Fixed-fixed bar: final axial = N either direction.
        let (m, ..) = bar_model(true, 8.0e4);
        let ax1 = m.initial_baseline_axial().unwrap().unwrap()[0];
        let mut m2 = EditModel::new();
        let a = m2.add_node(4.0, 0.0, 0.0).unwrap();
        let b = m2.add_node(0.0, 0.0, 0.0).unwrap();
        let mem = m2.add_member(a, b).unwrap();
        m2.fix_node(a).unwrap();
        m2.fix_node(b).unwrap();
        m2.edit_loads(|l| {
            l.initial_forces.mode = InitialForceMode::Equilibrium;
            l.initial_forces.element = vec![ElementInitialForce {
                member: mem.0,
                f: constant_fill(8.0e4, 0.0, 0.0),
                stage: None,
            }];
        })
        .unwrap();
        let ax2 = m2.initial_baseline_axial().unwrap().unwrap()[0];
        assert!((ax1 - 8.0e4).abs() < 1e-3 && (ax2 - ax1).abs() < 1e-3);
        // Split into two pieces each carrying f0: same final N.
        let mut m3 = EditModel::new();
        let a = m3.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m3.add_node(2.0, 0.0, 0.0).unwrap();
        let c = m3.add_node(4.0, 0.0, 0.0).unwrap();
        let p1 = m3.add_member(a, b).unwrap();
        let p2 = m3.add_member(b, c).unwrap();
        m3.fix_node(a).unwrap();
        m3.fix_node(c).unwrap();
        m3.edit_loads(|l| {
            l.initial_forces.mode = InitialForceMode::Equilibrium;
            l.initial_forces.element = [p1, p2]
                .iter()
                .map(|p| ElementInitialForce {
                    member: p.0,
                    f: constant_fill(8.0e4, 0.0, 0.0),
                    stage: None,
                })
                .collect();
        })
        .unwrap();
        let ax3 = m3.initial_baseline_axial().unwrap().unwrap();
        assert!(ax3.iter().all(|v| (v - 8.0e4).abs() < 1e-3), "{ax3:?}");
    }

    #[test]
    fn ifb_cs_initial_matches_tension_member_axial() {
        // Staged solver directly: fixed-fixed member activated
        // in CS1; f0 tension N vs tension_members jacked to N
        // give the same final axial force (axial special case).
        use structural_analysis::stage::{
            ConstructionStage, StageBoundary, StageSource, StagedModel,
        };
        let build = |initial: bool| {
            let (m, ..) = bar_model(true, 0.0);
            let base = m.to_frame_model().unwrap();
            let mut st = ConstructionStage {
                name: "CS1".into(),
                duration: 0.0,
                activate_members: vec![(0, 28.0)],
                activate_boundaries: vec![0, 1],
                ..Default::default()
            };
            if initial {
                st.initial_forces = vec![(0, constant_fill(6.0e4, 0.0, 0.0))];
            } else {
                st.activate_members.clear();
                st.tension_members = vec![(0, 6.0e4)];
            }
            StagedModel {
                base,
                member_law: vec![None],
                boundaries: vec![
                    StageBoundary::Fix {
                        node: 0,
                        dofs: [true; 6],
                    },
                    StageBoundary::Fix {
                        node: 1,
                        dofs: [true; 6],
                    },
                ],
                stages: vec![st],
                ..Default::default()
            }
        };
        let r_init = build(true).analyze().unwrap();
        let r_tens = build(false).analyze().unwrap();
        let ax = |r: &structural_analysis::stage::StagedResult| {
            let f = r.steps.last().unwrap().total.f[0];
            (f[6] - f[0]) / 2.0
        };
        assert!((ax(&r_init) - 6.0e4).abs() < 1e-3, "{}", ax(&r_init));
        assert!((ax(&r_init) - ax(&r_tens)).abs() < 1e-3);
        // Initial source carries it; total includes it.
        let end = r_init.stage_ends.last().unwrap();
        let src = &end.by_source[StageSource::Initial as usize];
        assert!(((src.f[0][6] - src.f[0][0]) / 2.0 - 6.0e4).abs() < 1e-3);
        // Not-yet-active member: error, not a silent skip.
        let mut sm = build(true);
        sm.stages[0].activate_members.clear();
        let err = sm.analyze().unwrap_err();
        assert!(format!("{err}").contains("not active"), "{err}");
    }

    #[test]
    fn ifb_stage_name_dangling_rejected() {
        let (mut m, _a, _b, _mem) = bar_model(true, 1.0e5);
        m.edit_loads(|l| {
            l.initial_forces.element[0].stage = Some("CS9".into());
        })
        .unwrap();
        let err = m.validate_initial_forces(true).unwrap_err();
        assert!(err.contains("CS9"), "{err}");
    }

    #[test]
    fn ifb_equilibrium_nodal_rows_balance() {
        let (m, a, b, mem) = bar_model(true, 1.0e5);
        let rows = m.equilibrium_nodal_rows().unwrap();
        assert_eq!(rows.len(), 2);
        // -A^T f0: i node +N (x), j node -N.
        let ri = rows.iter().find(|r| r.1 == a).unwrap();
        let rj = rows.iter().find(|r| r.1 == b).unwrap();
        assert_eq!(ri.0, mem);
        assert!((ri.2[0] - 1.0e5).abs() < 1e-9);
        assert!((rj.2[0] + 1.0e5).abs() < 1e-9);
    }
}
