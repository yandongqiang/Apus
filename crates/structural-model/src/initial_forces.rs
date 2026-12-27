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
//! The equilibrium (eigenstress) form is IFb; its table structure
//! is reserved here so the mode switch can freeze / preserve both
//! tables without silent activation.  Civil NX native fields are
//! unverified — everything in this module is partial.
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
        ] {
            if !v.is_finite() {
                return Err(trf!(
                    "initial forces: the {name} must be finite",
                    "初始力：{name} 必须有限"
                ));
            }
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
                if !self.element.is_empty() {
                    out.push(trf!(
                        "initial forces: equilibrium (eigenstress) mode is not implemented yet (IFb, partial) — {} element entr(ies) do not take effect",
                        "初始力：平衡（本征应力）模式尚未实现（IFb，partial）——{} 条单元内力条目不生效",
                        self.element.len()
                    ));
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
        // Either a warning on the result or an error naming the
        // initial force — never a generic zero mode.
        match m.run_dynamics(SolverSelection::Auto, None) {
            Ok(out) => assert!(
                out.initial_force_warnings
                    .iter()
                    .any(|w| w.contains("supercritical") || w.contains("超临界")),
                "{:?}",
                out.initial_force_warnings
            ),
            Err(e) => assert!(e.contains("supercritical") || e.contains("超临界"), "{e}"),
        }
    }
}
