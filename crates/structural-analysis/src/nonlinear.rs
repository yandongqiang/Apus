//! Core material/contact nonlinear solver for [`FrameModel3D`]:
//! concentrated (lumped) plastic hinges with a softening backbone,
//! compression-/tension-only gap links with simplified Coulomb
//! friction, load / displacement / cylindrical arc-length control,
//! adaptive step halving, backtracking line search and construction
//! stage carry-over of the converged state.
//!
//! # Method
//!
//! The elastic frame stiffness is assembled once, dense, exactly as in
//! the pushover solver ([`super::pushover`]): every *assigned* hinge
//! gets an augmented DOF for the element-end rotation, and the hinge
//! spring rotation is `θ = row·(node rotations) − u_aug` with `row`
//! the local bending-axis direction cosines.  With no hinges assigned
//! the plain frame system is solved.  The Newton tangent is
//! `K_free + Σ hinge tangents + Σ gap tangents`; the residual is
//! `K_free·u + K_free,fixed·u_prescribed − gravity − λ·pattern
//! + hinge moments + gap forces`.
//!
//! Control modes:
//! * [`ControlMode::Load`] — λ is prescribed per step, solve for `u`.
//! * [`ControlMode::Displacement`] — bordered Newton with the control
//!   displacement prescribed per step (as pushover).
//! * [`ControlMode::ArcLength`] — bordered Newton with the cylindrical
//!   constraint `Δu·Δu + ψ²·Δλ²·(pattern·pattern) = ds²`, where `Δ`
//!   is the increment from the last converged point and
//!   `ds = |target_disp − initial control disp| / steps` (an
//!   approximation in the `u`-norm: the run takes `steps` increments
//!   of arc length `ds`, it does not stop exactly at `target_disp`).
//!   The predictor is a bordered tangent solve along the previous
//!   converged increment direction (sign continuity); the corrector
//!   is Crisfield's two-solve form (`dx = y + dl·z`, `dl` from the
//!   exact quadratic constraint, root chosen by residual merit),
//!   which traces limit points and snap-back even at a backbone
//!   kink where bordered Newton on the linearised constraint cycles.
//!
//! A failed increment is halved adaptively (both halves are retried)
//! down to `1e-4` of the nominal increment; below that the run stops
//! with [`NonlinearResult::mechanism`] set.  Load/displacement
//! Newton iterations use a backtracking line search on the merit
//! `sqrt(||r||² + (w·g)²)` (`g` = control constraint, `w` a force
//! scale), which keeps the hinge/gap kinks from oscillating;
//! arc-length corrections are taken in full (they satisfy the
//! constraint exactly, so scaling them would break it).
//!
//! # Honest limits (partial)
//!
//! * Frame members only: shells, solids, links and node springs of
//!   the model are not carried into the tangent (warned); member
//!   loads and model nodal loads are ignored — only the `pattern`
//!   and `gravity` nodal vectors act.
//! * Small-displacement frame stiffness: geometric nonlinearity
//!   (P-Δ, corotational update) is *not* included here; limit points
//!   come from hinge softening / gap contact only.
//! * The default hinge law is the total-deformation backbone
//!   (unloading retraces it).  F2 adds opt-in hysteresis laws
//!   (bilinear kinematic / Clough / Takeda, see
//!   [`super::fibre::HysteresisParams`]) and opt-in fibre
//!   beam-column elements (displacement-based, Gauss–Lobatto;
//!   axial–moment interaction included, shear/torsion stay
//!   elastic).  Hinge and fibre history state is committed per
//!   converged increment and carried across stages.
//! * Friction is a simplified tangential spring (`k_t = μ·k`) with a
//!   Coulomb cap `μ·|axial force|`; when capped the tangential
//!   tangent is taken as zero (secant-style iteration), and there is
//!   no slip history.
//! * Plastic-material members (NL) replace the elastic axial
//!   stiffness with a bilinear axial spring (`Ny = fy·A`,
//!   kinematic hardening, elastic unloading with residual
//!   plastic elongation; state relayed in [`NonlinearState`]).
//!   Axial only — no axial–moment (P-M) coupling (partial);
//!   fibre members cannot also be plastic (refused by name).
//! * Node local axes are ignored (warned).  Dense system, capped at
//!   [`super::MAX_DENSE_DOF`] augmented DOFs.

use super::fibre::{
    BilinearHistory, FibreSection, HysteresisParams, HysteresisState, MaterialState,
    degraded_bilinear_eval, fibre_element_eval, hysteresis_eval, material_stored_density,
};
use super::{FemError, FrameModel3D};
use super::{ForceChannelKind, ForceChannelSpec, RecordedForceChannel};

/// Dense Gaussian elimination with partial pivoting.  (Copied from
/// the pushover solver: the `analysis_round` helpers are private to
/// that module.)
fn gauss_solve(a: &mut [Vec<f64>], b: &mut [f64]) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let piv = (col..n).max_by(|&i, &j| {
            a[i][col]
                .abs()
                .partial_cmp(&a[j][col].abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        if a[piv][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for row in (col + 1)..n {
            let f = a[row][col] / a[col][col];
            if f != 0.0 {
                for k in col..n {
                    a[row][k] -= f * a[col][k];
                }
                b[row] -= f * b[col];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = b[i];
        for k in (i + 1)..n {
            s -= a[i][k] * x[k];
        }
        x[i] = s / a[i][i];
    }
    Some(x)
}

/// Integral `∫0^theta M dθ` of the hinge backbone (J), symmetric
/// in theta (0.20b energy bookkeeping for the total-deformation
/// law).
fn backbone_potential(bb: &HingeBackbone, theta: f64) -> f64 {
    let t = theta.abs();
    let kh = bb.elastic_stiffness();
    if t <= bb.theta_y {
        return 0.5 * kh * t * t;
    }
    let mut e = 0.5 * bb.my * bb.theta_y;
    if t <= bb.theta_u {
        return e + 0.5 * (bb.my + bb.moment_tangent(t).0) * (t - bb.theta_y);
    }
    e += 0.5 * (bb.my + bb.mu) * (bb.theta_u - bb.theta_y);
    let tr = bb.theta_r();
    if t <= tr {
        return e + 0.5 * (bb.mu + bb.moment_tangent(t).0) * (t - bb.theta_u);
    }
    e += 0.5 * (bb.mu + bb.residual_ratio * bb.mu) * (tr - bb.theta_u);
    e + bb.residual_ratio * bb.mu * (t - tr)
}

fn matvec(a: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    a.iter()
        .map(|row| row.iter().zip(x).map(|(v, x)| v * x).sum())
        .collect()
}

/// Solve the bordered Newton system
/// `[K, -p; crow^T, crow_l] [dx; dl] = [b; bg]`.
///
/// The raw system is badly scaled (stiffness entries ~1e7, arc-length
/// constraint row ~ds, pattern column ~1), and plain Gaussian
/// elimination loses the constraint equation to cancellation near a
/// limit point.  Row/column equilibration (constraint row scaled to
/// the stiffness magnitude, lambda unknown scaled so the pattern
/// column matches it) keeps the bordered solve accurate exactly
/// where `K` itself is near-singular.
fn bordered_solve(
    kt: &[Vec<f64>],
    pattern: &[f64],
    crow: &[f64],
    crow_l: f64,
    b: &[f64],
    bg: f64,
) -> Option<(Vec<f64>, f64)> {
    let nf = b.len();
    let k_typ = (0..nf).map(|i| kt[i][i].abs()).fold(0.0, f64::max).max(1.0);
    let p_inf = pattern.iter().map(|v| v.abs()).fold(0.0, f64::max);
    let lambda_scale = if p_inf > 0.0 { k_typ / p_inf } else { 1.0 };
    let crow_inf = crow.iter().map(|v| v.abs()).fold(0.0, f64::max);
    let alpha = if crow_inf > 0.0 {
        k_typ / crow_inf
    } else {
        1.0
    };
    let mut a_mat = vec![vec![0.0; nf + 1]; nf + 1];
    for i in 0..nf {
        a_mat[i][..nf].copy_from_slice(&kt[i]);
        a_mat[i][nf] = -pattern[i] * lambda_scale;
        a_mat[nf][i] = crow[i] * alpha;
    }
    a_mat[nf][nf] = crow_l * alpha * lambda_scale;
    let mut rhs: Vec<f64> = b.to_vec();
    rhs.push(bg * alpha);
    let dx = gauss_solve(&mut a_mat, &mut rhs)?;
    Some((dx[..nf].to_vec(), dx[nf] * lambda_scale))
}

// ---------------------------------------------------------------------------
// Hinges
// ---------------------------------------------------------------------------

/// Concentrated-hinge moment–rotation backbone (odd in θ):
/// elastic `k_h = my/theta_y` to `(theta_y, my)`, hardening with
/// slope [`hardening`](Self::hardening) to `(theta_u, mu)`, then a
/// linear drop to `residual_ratio·mu` at
/// `theta_r = theta_u + max(theta_u − theta_y, theta_y)`, then a
/// constant residual plateau.  The plateau tangent is regularised to
/// `1e-7·k_h` so a fully yielded node does not singularise Newton;
/// the softening branch keeps its true negative tangent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HingeBackbone {
    /// Yield moment M_y (N·m), > 0.
    pub my: f64,
    /// Ultimate moment M_u (N·m), ≥ M_y.
    pub mu: f64,
    /// Yield rotation θ_y (rad), > 0.
    pub theta_y: f64,
    /// Ultimate rotation θ_u (rad), ≥ θ_y.
    pub theta_u: f64,
    /// Residual moment after θ_r as a ratio of M_u, in `0..=1`.
    /// `1.0` (default) = perfectly plastic plateau at M_u.
    pub residual_ratio: f64,
}

impl Default for HingeBackbone {
    fn default() -> Self {
        Self {
            my: 1.0e5,
            mu: 1.1e5,
            theta_y: 0.005,
            theta_u: 0.02,
            residual_ratio: 1.0,
        }
    }
}

impl HingeBackbone {
    /// Backbone with `residual_ratio = 1.0` (no strength drop).
    pub fn new(my: f64, mu: f64, theta_y: f64, theta_u: f64) -> Self {
        Self {
            my,
            mu,
            theta_y,
            theta_u,
            residual_ratio: 1.0,
        }
    }

    /// Elastic hinge stiffness `k_h = M_y/θ_y` (N·m/rad).
    pub fn elastic_stiffness(&self) -> f64 {
        self.my / self.theta_y
    }

    /// Derived hardening slope `(M_u − M_y)/(θ_u − θ_y)` (N·m/rad);
    /// `0` when `θ_u = θ_y`.
    pub fn hardening(&self) -> f64 {
        if self.theta_u > self.theta_y {
            (self.mu - self.my) / (self.theta_u - self.theta_y)
        } else {
            0.0
        }
    }

    /// Rotation at which the residual plateau is reached:
    /// `θ_r = θ_u + max(θ_u − θ_y, θ_y)`.
    pub fn theta_r(&self) -> f64 {
        self.theta_u + (self.theta_u - self.theta_y).max(self.theta_y)
    }

    /// Check the parameters.
    ///
    /// # Errors
    /// [`FemError::InvalidInput`] unless `M_y > 0`, `M_u ≥ M_y`,
    /// `0 < θ_y ≤ θ_u` and `0 ≤ residual_ratio ≤ 1` (all finite).
    pub fn validate(&self) -> Result<(), FemError> {
        let ok = self.my.is_finite()
            && self.mu.is_finite()
            && self.theta_y.is_finite()
            && self.theta_u.is_finite()
            && self.residual_ratio.is_finite()
            && self.my > 0.0
            && self.mu >= self.my
            && self.theta_y > 0.0
            && self.theta_u >= self.theta_y
            && (0.0..=1.0).contains(&self.residual_ratio);
        if ok {
            Ok(())
        } else {
            Err(FemError::InvalidInput(format!(
                "invalid hinge backbone (my={}, mu={}, theta_y={}, theta_u={}, residual_ratio={}): need my>0, mu>=my, 0<theta_y<=theta_u, 0<=residual_ratio<=1",
                self.my, self.mu, self.theta_y, self.theta_u, self.residual_ratio
            )))
        }
    }

    /// Backbone moment (N·m) and tangent stiffness (N·m/rad) at
    /// spring rotation `theta` (rad).  Assumes a validated backbone.
    pub fn moment_tangent(&self, theta: f64) -> (f64, f64) {
        let kh = self.elastic_stiffness();
        let reg = kh * 1e-7;
        let a = theta.abs();
        let s = theta.signum();
        if a <= self.theta_y {
            (kh * theta, kh)
        } else if a <= self.theta_u {
            let hard = self.hardening();
            (s * (self.my + hard * (a - self.theta_y)), hard.max(reg))
        } else if a <= self.theta_r() {
            let span = self.theta_r() - self.theta_u;
            let slope = (self.residual_ratio - 1.0) * self.mu / span;
            let moment = s * (self.mu + slope * (a - self.theta_u));
            // True (negative) softening tangent; regularise only the
            // perfectly-plastic case slope == 0.
            (moment, if slope == 0.0 { reg } else { slope })
        } else {
            (s * self.residual_ratio * self.mu, reg)
        }
    }
}

impl HingeBackbone {
    /// Backbone polyline `(deformation, force)` for hysteresis plots
    /// (PP2b): residual plateau ends, ultimate, yield, origin.
    pub fn polyline(&self) -> Vec<[f64; 2]> {
        let (ty, tu, tr) = (self.theta_y, self.theta_u, self.theta_r());
        let (my, mu, mr) = (self.my, self.mu, self.residual_ratio * self.mu);
        vec![
            [-tr, -mr],
            [-tu, -mu],
            [-ty, -my],
            [0.0, 0.0],
            [ty, my],
            [tu, mu],
            [tr, mr],
        ]
    }
}

/// A hinge assigned to one member end / bending axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HingeAssignment {
    /// Member index in the model.
    pub member: usize,
    /// 0 = i end, 1 = j end.
    pub end: usize,
    /// Local bending axis: 1 = y, 2 = z.
    pub axis: usize,
    pub backbone: HingeBackbone,
    /// 0.20b P–M interaction: reference axial yield stress
    /// (Pa); the interaction axial capacity is
    /// `N_ref = axial_yield_stress * A_member`.  `0` = no P–M
    /// check/coupling for this hinge (the caller warns by name
    /// when that leaves axial force unaccounted).  See
    /// [`NonlinearOptions::pm_mode`].
    pub axial_yield_stress: f64,
}

/// Hinge state at the end of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum HingeState {
    #[default]
    Elastic,
    /// |θ| reached θ_y (latched: stays `Yielded` after unloading
    /// below θ_y, and across stages).
    Yielded,
    /// θ_u ≤ |θ| < θ_r (peak / softening branch).
    Ultimate,
    /// |θ| ≥ θ_r (residual plateau).
    Residual,
}

/// Per-hinge result, aligned with [`NonlinearOptions::hinges`].
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct HingeStatus {
    pub member: usize,
    pub end: usize,
    pub axis: usize,
    /// Final spring rotation θ (rad).
    pub theta: f64,
    /// Final backbone moment (N·m, signed with θ).
    pub moment: f64,
    pub state: HingeState,
    /// Accumulated dissipated energy (J; 0 for the backbone law).
    pub dissipated: f64,
    /// 0.20b P-M: member axial force (N, tension +) at the
    /// final point.
    #[serde(default)]
    pub axial_force: f64,
    /// 0.20b P-M interaction utilization at the final point.
    #[serde(default)]
    pub pm_utilization: f64,
    /// 0.20b coupled capacity factor (1 in check/off mode).
    #[serde(default = "default_pm_factor")]
    pub pm_factor: f64,
}

fn default_pm_factor() -> f64 {
    1.0
}

/// A fibre section assigned to one member (F2): the member's
/// elastic axial/bending stiffness is replaced by the fibre
/// element (shear/torsion stay elastic).  Opt-in; a member cannot
/// carry both a hinge and a fibre section.
#[derive(Debug, Clone, PartialEq)]
pub struct FibreAssignment {
    /// Member index in the model.
    pub member: usize,
    pub section: FibreSection,
    /// Gauss–Lobatto integration points per sub-element (2..=12).
    pub ip_count: usize,
    /// Internal sub-elements the member is split into (1..=16).
    /// Displacement-based fibre elements overestimate strength when
    /// plasticity spreads over a long element; subdivision with
    /// internal nodes (default 4) controls that (partial).
    pub sub_elements: usize,
}

/// Per-fibre-element result, aligned with
/// [`NonlinearOptions::fibres`].
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct FibreStatus {
    pub member: usize,
    /// Largest |curvature| over integration points (1/m).
    pub max_curvature: f64,
    /// Largest |moment| over integration points / axes (N·m).
    pub max_moment: f64,
    /// Axial force at the most-curved integration point (N).
    pub axial: f64,
    /// Fibres past yield/cracking at any integration point.
    pub yielded_fibres: usize,
    /// Total fibre count over integration points.
    pub total_fibres: usize,
}

// ---------------------------------------------------------------------------
// Plastic axial material (NL: Plastic Material)
// ---------------------------------------------------------------------------

/// Axial plastic constitutive model of a [`PlasticAssignment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PlasticModel {
    /// Bilinear kinematic hardening: elastic slope `k = EA/L`,
    /// yield force `Ny = fy·A`, post-yield tangent
    /// `hardening_ratio·k`, elastic unloading with residual
    /// plastic elongation (Bauschinger effect included).
    #[default]
    Bilinear,
}

/// A named plastic material assigned to one member (NL): the
/// member's elastic axial stiffness is replaced by a bilinear
/// axial spring (`Ny = fy·A` from the member section area);
/// bending / shear / torsion stay elastic and there is no
/// axial–moment (P–M) coupling (partial, warned by the caller
/// when hinges share the member).  A member cannot carry both a
/// fibre section and a plastic material (refused by name).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlasticAssignment {
    /// Member index in the model.
    pub member: usize,
    /// Yield strength fy (Pa, > 0).
    pub fy: f64,
    /// Post-yield tangent ratio Et/E in [0, 1); 0 = perfectly
    /// plastic plateau.
    pub hardening_ratio: f64,
    pub model: PlasticModel,
    /// 0.20b unloading-stiffness degradation exponent in
    /// [0, 2] (see `degraded_bilinear_eval`); 0 = elastic
    /// unloading exactly as before.  Generic partial parameter,
    /// GUI-editable per plastic material.
    pub unload_alpha: f64,
}

impl PlasticAssignment {
    fn validate(&self, idx: usize, model: &FrameModel3D) -> Result<(), FemError> {
        if self.member >= model.n_members() {
            return Err(FemError::InvalidInput(format!(
                "plastic material {idx}: member {} out of range — fix the assignment",
                self.member
            )));
        }
        if !(self.fy > 0.0) || !self.fy.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "plastic material {idx} (member {}): fy must be > 0 and finite, got {} Pa — fix fy",
                self.member, self.fy
            )));
        }
        if !(0.0..=2.0).contains(&self.unload_alpha) || !self.unload_alpha.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "plastic material {idx} (member {}): unloading degradation exponent must be in [0, 2], got {} — fix the exponent",
                self.member, self.unload_alpha
            )));
        }
        if !(0.0..1.0).contains(&self.hardening_ratio) || !self.hardening_ratio.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "plastic material {idx} (member {}): hardening ratio must be in [0, 1), got {} — fix the hardening ratio",
                self.member, self.hardening_ratio
            )));
        }
        let m = &model.members[self.member];
        if m.taper.is_some() {
            return Err(FemError::InvalidInput(format!(
                "plastic material {idx}: member {} is tapered — the axial plastic spring is prismatic (partial); split the member or remove the assignment",
                self.member
            )));
        }
        if m.offsets.iter().flatten().any(|v| *v != 0.0) {
            return Err(FemError::InvalidInput(format!(
                "plastic material {idx}: member {} has rigid end offsets — not supported for plastic axial members (partial); remove the offsets or the assignment",
                self.member
            )));
        }
        Ok(())
    }
}

/// Committed plastic history of one assignment (stage / time
/// -history relay through [`NonlinearState`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlasticState {
    /// Residual plastic elongation δp (m).
    pub plastic_elongation: f64,
    /// Kinematic back-force α (N).
    pub back_force: f64,
    /// Latched: the member has yielded at some committed step.
    pub yielded: bool,
    /// Accumulated plastic dissipation (J).
    pub dissipated: f64,
    /// 0.20b degraded-unloading branch state (additive serde:
    /// states stored before 0.20b load as virgin branch).
    #[serde(default)]
    pub unload_mode: u8,
    #[serde(default)]
    pub unload_anchor_elongation: f64,
    #[serde(default)]
    pub unload_anchor_force: f64,
    #[serde(default)]
    pub unload_slope: f64,
    #[serde(default)]
    pub unload_dir: f64,
    /// Last committed elongation / force (degraded law anchor
    /// segment start; also the energy bookkeeping point).
    #[serde(default)]
    pub last_elongation: f64,
    #[serde(default)]
    pub last_force: f64,
}

/// Per-plastic-member result, aligned with
/// [`NonlinearOptions::plastics`].
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct PlasticStatus {
    pub member: usize,
    /// Axial force N (N, tension +).
    pub axial_force: f64,
    /// Total elongation δ (m).
    pub elongation: f64,
    /// Residual plastic elongation δp (m).
    pub plastic_elongation: f64,
    /// Yield force Ny = fy·A (N).
    pub yield_force: f64,
    pub yielded: bool,
    /// Accumulated plastic dissipation (J).
    pub dissipated: f64,
}

// ---------------------------------------------------------------------------
// Gap links
// ---------------------------------------------------------------------------

/// Which side of a gap link carries force.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GapKind {
    /// Contact: active when the closure exceeds the initial opening.
    #[default]
    CompressionOnly,
    /// Slack tie: active when the extension exceeds the slack.
    TensionOnly,
}

/// Axial gap spring between two nodes along `direction`.
///
/// Kinematics: with `d` the unit `direction`, the *closure* is
/// `c = (u_j − u_i)·d` (translations only) — `direction` is the
/// direction in which the relative motion `u_j − u_i` *closes* the
/// gap, so compression is positive closure.  Example: a support
/// under a beam tip (node_i = tip, node_j = ground) that engages
/// when the tip moves down uses `direction = [0, 0, 1]`, giving
/// `c = −u_tip,z` = downward displacement.
///
/// * [`GapKind::CompressionOnly`]: penetration `p = c − gap`;
///   active when `p > 0`, compressive force `k·p` resists closure.
/// * [`GapKind::TensionOnly`]: extension `e = −c`, penetration
///   `p = e − gap`; active when `p > 0`, tensile force `k·p`
///   resists extension.
///
/// Friction (partial): when active and `friction_mu > 0`, a
/// tangential spring of stiffness `μ·k` acts on the relative
/// displacement perpendicular to `d`, with the tangential force
/// capped at `μ·|axial force|` (Coulomb).  When capped the
/// tangential tangent is zero (secant-style); no slip history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GapLink {
    pub node_i: usize,
    pub node_j: usize,
    /// Closure direction (normalised internally; must be non-zero).
    pub direction: [f64; 3],
    /// Axial stiffness k (N/m), > 0.
    pub stiffness: f64,
    /// Initial opening / slack (m), ≥ 0.
    pub gap: f64,
    pub kind: GapKind,
    /// Friction coefficient μ; `0` = frictionless (default).
    pub friction_mu: f64,
}

impl Default for GapLink {
    fn default() -> Self {
        Self {
            node_i: 0,
            node_j: 1,
            direction: [0.0, 0.0, 1.0],
            stiffness: 1.0e8,
            gap: 0.0,
            kind: GapKind::CompressionOnly,
            friction_mu: 0.0,
        }
    }
}

/// Per-gap result, aligned with [`NonlinearOptions::gaps`].
#[derive(Debug, Clone, Copy, Default)]
pub struct GapStatus {
    pub active: bool,
    /// Axial force magnitude (N, ≥ 0): compression force for
    /// [`GapKind::CompressionOnly`], tensile force for
    /// [`GapKind::TensionOnly`]; `0` when inactive.
    pub force: f64,
    /// Closure `c = (u_j − u_i)·d` (m, compression positive).
    pub closure: f64,
    /// Tangential friction force magnitude (N); `0` without friction.
    pub friction_force: f64,
}

// ---------------------------------------------------------------------------
// Seismic devices (F4: isolation / damping links in the nonlinear solver)
// ---------------------------------------------------------------------------

/// Device constitutive kind for [`DeviceLink`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceKind {
    /// Bilinear hysteretic device (lead-rubber / metallic damper;
    /// friction pendulum mapped by the caller to `k2 = W/R`,
    /// `qd = mu*W`).  Force backbone `F = Qd + k2*d` past the yield
    /// displacement, initial stiffness `k1`, bilinear-kinematic
    /// unloading (partial: no degradation / pinching).
    #[default]
    Bilinear,
    /// Viscous damper `F = C*|v|^alpha*sign(v)` (capped at `f_max`
    /// when positive).  Only active in time-history runs (the static
    /// nonlinear solver has no velocity and reports it inactive).
    Viscous,
}

/// Isolation / damping device between two nodes along `direction`:
/// deformation `d = (u_j - u_i) . direction` (translations only).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceLink {
    pub node_i: usize,
    pub node_j: usize,
    pub direction: [f64; 3],
    pub kind: DeviceKind,
    /// Initial stiffness k1 (N/m), bilinear.
    pub k1: f64,
    /// Post-yield stiffness k2 = Kd (N/m), bilinear.
    pub k2: f64,
    /// Characteristic strength Qd (N), bilinear.
    pub qd: f64,
    /// Yield displacement dy (m), bilinear (informational when
    /// `qd/(k1-k2)` differs; the backbone uses the latter, partial).
    pub dy: f64,
    /// Viscous coefficient C (N/(m/s)^alpha).
    pub c_damp: f64,
    /// Viscous velocity exponent alpha in (0, 2].
    pub alpha_exp: f64,
    /// Force cap (N); `<= 0` = no cap (viscous).
    pub f_max: f64,
    /// 0.20b bilinear unloading-stiffness degradation exponent
    /// in [0, 2]; 0 = elastic unloading as before.  Generic
    /// partial parameter, GUI-editable per device.
    pub unload_alpha: f64,
}

impl Default for DeviceLink {
    fn default() -> Self {
        Self {
            node_i: 0,
            node_j: 1,
            direction: [1.0, 0.0, 0.0],
            kind: DeviceKind::Bilinear,
            k1: 11.0e6,
            k2: 1.0e6,
            qd: 100.0e3,
            dy: 0.01,
            c_damp: 200.0e3,
            alpha_exp: 0.3,
            f_max: 0.0,
            unload_alpha: 0.0,
        }
    }
}

impl DeviceLink {
    /// Equivalent hinge backbone (force/displacement) for the
    /// bilinear law: yield force `Qd*k1/(k1-k2)` at `qd/(k1-k2)`,
    /// hardening slope exactly `k2`.
    pub fn backbone(&self) -> HingeBackbone {
        if self.k1 > self.k2 && self.qd > 0.0 {
            let my = self.qd * self.k1 / (self.k1 - self.k2);
            let ty = my / self.k1;
            HingeBackbone::new(my, my + self.k2 * 100.0, ty, ty + 100.0)
        } else {
            // Elastic fallback at k1 (qd = 0 or k2 >= k1).
            let k = self.k1.max(1.0);
            HingeBackbone::new(k, k, 1.0, 101.0)
        }
    }
    fn validate(&self, idx: usize, n_nodes: usize) -> Result<(), FemError> {
        let dn = self.direction[0]
            .hypot(self.direction[1])
            .hypot(self.direction[2]);
        let ok = self.node_i < n_nodes
            && self.node_j < n_nodes
            && self.node_i != self.node_j
            && dn > 0.0
            && dn.is_finite()
            && [
                self.k1,
                self.k2,
                self.qd,
                self.dy,
                self.c_damp,
                self.alpha_exp,
                self.f_max,
                self.unload_alpha,
            ]
            .iter()
            .all(|v| v.is_finite())
            && self.k1 > 0.0
            && self.k2 >= 0.0
            && self.qd >= 0.0
            && self.dy >= 0.0
            && self.c_damp >= 0.0
            && self.alpha_exp > 0.0
            && self.alpha_exp <= 2.0
            && (0.0..=2.0).contains(&self.unload_alpha);
        if ok {
            Ok(())
        } else {
            Err(FemError::InvalidInput(format!(
                "device {idx}: need distinct in-range nodes, non-zero direction, k1>0, k2/qd/dy/c>=0, alpha in (0,2], unload_alpha in [0,2]"
            )))
        }
    }
}

/// Per-device result, aligned with [`NonlinearOptions::devices`].
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct DeviceStatus {
    /// Final deformation d (m).
    pub deform: f64,
    /// Final force (N, signed with d / velocity).
    pub force: f64,
    /// Peak |deformation| over committed steps (m).
    pub peak_deform: f64,
    /// Peak |force| over committed steps (N).
    pub peak_force: f64,
    /// Accumulated dissipated energy (J).
    pub dissipated: f64,
}

// ---------------------------------------------------------------------------
// Options / state / result
// ---------------------------------------------------------------------------

/// How each increment is controlled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlMode {
    /// λ prescribed, stepping to `target_lambda`.
    Load,
    /// Control displacement prescribed, stepping to `target_disp`.
    #[default]
    Displacement,
    /// Cylindrical arc-length; `steps` increments of
    /// `ds ≈ |target_disp − initial disp| / steps`.
    ArcLength,
}

/// Converged state carried between stages (see [`nonlinear_stages`]).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NonlinearState {
    /// Full displacement vector (length `n_dof`, global DOF order;
    /// restrained DOFs carry their prescribed value).
    pub displacement: Vec<f64>,
    /// Load factor λ at the end of the stage.
    pub lambda: f64,
    /// Latched yielded flags, aligned with the hinge assignments.
    pub hinge_yielded: Vec<bool>,
    /// Final hinge spring rotations θ (rad), aligned with the hinge
    /// assignments; needed to recover the augmented DOFs exactly on
    /// restart.  Empty = assume θ = 0 (partial, warned).
    pub hinge_theta: Vec<f64>,
    /// Final gap active flags, aligned with the gap links.
    pub gap_active: Vec<bool>,
    /// Committed hinge hysteresis states (F2), aligned with the
    /// hinge assignments.  Empty = virgin.
    pub hinge_hysteresis: Vec<HysteresisState>,
    /// Committed fibre material states (F2), aligned with the
    /// fibre assignments (per sub-element, per integration point,
    /// per fibre).  Empty = virgin.
    pub fibre_states: Vec<Vec<Vec<Vec<MaterialState>>>>,
    /// Committed device hysteresis states (F4), aligned with the
    /// device links.  Empty = virgin.
    pub device_hysteresis: Vec<HysteresisState>,
    /// X4c: fibre internal subdivision-node displacements, aligned
    /// with the fibre assignments (per internal node, 6 DOFs).
    /// Without these the relay restarted the internal nodes at
    /// zero while the member ends carried their displacement — a
    /// spurious sub-element deformation.  Empty = not carried
    /// (states stored before X4c; restart interpolates between the
    /// member ends and warns, partial).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fibre_internal_displacement: Vec<Vec<[f64; 6]>>,
    /// Committed plastic-axial states (NL), aligned with the
    /// plastic assignments.  Empty = virgin (states stored
    /// before NL, or no plastic members).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plastic_states: Vec<PlasticState>,
}

/// Collect fibre internal-node displacements from the free-DOF
/// vector `u` (augmented layout: model DOFs, hinge springs, then
/// fibre internal nodes in assignment order).
fn collect_fibre_internal(
    u: &[f64],
    g2f: &[Option<usize>],
    n_dof: usize,
    n_hinges: usize,
    fibres: &[FibreAssignment],
) -> Vec<Vec<[f64; 6]>> {
    let mut base = n_dof + n_hinges;
    let mut out = Vec::with_capacity(fibres.len());
    for f in fibres {
        let mut nodes = Vec::new();
        for k in 1..f.sub_elements {
            let mut d = [0.0; 6];
            for (comp, v) in d.iter_mut().enumerate() {
                if let Some(fi) = g2f.get(base + (k - 1) * 6 + comp).copied().flatten() {
                    *v = u[fi];
                }
            }
            nodes.push(d);
        }
        base += (f.sub_elements - 1) * 6;
        out.push(nodes);
    }
    out
}

/// Restore fibre internal-node displacements into `u` from a
/// carried state.  Returns `false` when the carried data does not
/// match the assignments (caller falls back to interpolation).
fn restore_fibre_internal(
    u: &mut [f64],
    g2f: &[Option<usize>],
    n_dof: usize,
    n_hinges: usize,
    fibres: &[FibreAssignment],
    carried: &[Vec<[f64; 6]>],
) -> bool {
    if carried.len() != fibres.len()
        || carried
            .iter()
            .zip(fibres)
            .any(|(c, f)| c.len() != f.sub_elements.saturating_sub(1))
    {
        return false;
    }
    let mut base = n_dof + n_hinges;
    for (f, nodes) in fibres.iter().zip(carried) {
        for (k, d) in nodes.iter().enumerate() {
            for comp in 0..6 {
                if let Some(fi) = g2f.get(base + k * 6 + comp).copied().flatten() {
                    u[fi] = d[comp];
                }
            }
        }
        base += (f.sub_elements - 1) * 6;
    }
    true
}

/// 0.20b axial–moment (P–M) interaction mode for hinges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PmMode {
    /// Solve uncoupled, then report the interaction utilization
    /// `sqrt((N/N_ref)^2 + (M/M_y)^2)` per hinge (maximum over
    /// converged increments) and warn by name past
    /// [`NonlinearOptions::pm_warn_ratio`].  Solver default
    /// (library compatibility); the GUI settings default to
    /// [`PmMode::Coupled`].
    #[default]
    Check,
    /// Couple: the hinge backbone yield/ultimate moments scale
    /// by `sqrt(max(1 - (N/N_ref)^2, pm_min_factor^2))` at the
    /// current member axial force `N` (plastic axial force when
    /// the member carries a plastic material, else elastic
    /// `EA/L` elongation), elastic hinge stiffness preserved
    /// (`theta_y` scales with `M_y`).  Elliptical interaction
    /// surface, generic partial caliber; the `dM/dN` tangent
    /// term is omitted (Newton residual is exact, tangent
    /// approximate — partial).
    Coupled,
    /// No check and no coupling (user opt-out; warned by name
    /// on every run with P–M-referenced hinges — never silent).
    Off,
}

/// 0.20b energy-balance report of one nonlinear run (partial
/// caliber): trapezoidal external work over converged increments
/// against the constitutive stored-energy change plus tracked
/// dissipation (hinge/plastic/device plastic work, fibre
/// material dissipation density, gap friction approximation;
/// backbone-hinge potential is the backbone integral).  A large
/// residual ratio means the increments are too coarse for the
/// path (or a partial constitutive caliber is active).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EnergyBalance {
    /// Trapezoidal external work (J).
    pub external_work: f64,
    /// Stored-energy change over the run (J; TH includes the
    /// kinetic-energy change).
    pub stored_delta: f64,
    /// Tracked dissipation over the run (J; TH includes Rayleigh
    /// damping dissipation).
    pub dissipated_delta: f64,
    /// `external_work - stored_delta - dissipated_delta` (J).
    pub residual: f64,
    /// `|residual| / max(|external_work|, |stored+dissipated|)`.
    pub residual_ratio: f64,
    /// Threshold the ratio was judged against.
    pub threshold: f64,
    /// True when `residual_ratio > threshold` (warning fired).
    pub exceeded: bool,
}

impl EnergyBalance {
    pub fn finish(
        external_work: f64,
        stored_delta: f64,
        dissipated_delta: f64,
        threshold: f64,
    ) -> Self {
        let residual = external_work - stored_delta - dissipated_delta;
        let denom = external_work
            .abs()
            .max((stored_delta + dissipated_delta).abs());
        let residual_ratio = if denom > 1e-9 {
            residual.abs() / denom
        } else {
            0.0
        };
        Self {
            external_work,
            stored_delta,
            dissipated_delta,
            residual,
            residual_ratio,
            threshold,
            exceeded: residual_ratio > threshold,
        }
    }
}

/// 0.20b P–M interaction headline of one run: the largest
/// utilization over converged increments and where it occurred.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PmStatus {
    pub max_utilization: f64,
    /// Hinge index of the maximum (`usize::MAX` = none).
    pub hinge_index: usize,
    pub member: usize,
    pub end: usize,
    pub axis: usize,
    /// Axial force / moment at the maximum (N / N·m).
    pub axial_force: f64,
    pub moment: f64,
    /// Coupled capacity factor at the maximum (1 in check mode).
    pub factor: f64,
    /// Hinges whose coupled factor hit the `pm_min_factor`
    /// floor at any converged increment.
    pub floored_hinges: usize,
}

impl Default for PmStatus {
    fn default() -> Self {
        Self {
            max_utilization: 0.0,
            hinge_index: usize::MAX,
            member: 0,
            end: 0,
            axis: 0,
            axial_force: 0.0,
            moment: 0.0,
            factor: 1.0,
            floored_hinges: 0,
        }
    }
}

/// Nonlinear solver input.  `pattern` is the nodal-force pattern
/// (full `6·node + component` vector) scaled by λ; `gravity` is a
/// constant preload pattern applied in full from the first increment.
#[derive(Debug, Clone)]
pub struct NonlinearOptions {
    pub pattern: Vec<f64>,
    pub gravity: Vec<f64>,
    /// Global DOF index (`6·node + component`) of the control
    /// displacement reported on the curve (and prescribed in
    /// displacement / arc-length control).  Must be a free DOF.
    pub control_dof: usize,
    /// Target control displacement (m, sign follows the pattern).
    /// In arc-length control it only sets the increment size `ds`.
    pub target_disp: f64,
    /// Target load factor for [`ControlMode::Load`] (unused in
    /// displacement / arc-length control).
    pub target_lambda: f64,
    /// Nominal increments to the target.
    pub steps: usize,
    /// Newton iterations allowed per increment attempt.
    pub max_iterations: usize,
    /// Relative residual tolerance: converged when
    /// `||r|| ≤ tolerance · (1 + Σ|gravity| + |λ|·Σ|pattern|)`.
    pub tolerance: f64,
    pub control: ControlMode,
    /// Arc-length ψ in `Δu·Δu + ψ²·Δλ²·(pattern·pattern) = ds²`.
    /// `0` (default) = automatic: ψ chosen so the λ term is
    /// comparable to the `u` term over the target span
    /// (`ψ²·(pattern·pattern) = (span/λ_ref)²`, with `λ_ref` the
    /// initial-tangent estimate of λ at `target_disp`).
    pub arc_length_scale: f64,
    /// Assigned concentrated hinges (empty = plain elastic frame
    /// plus any gap links).
    pub hinges: Vec<HingeAssignment>,
    /// Assigned gap links.
    pub gaps: Vec<GapLink>,
    /// Assigned fibre elements (F2, opt-in).
    pub fibres: Vec<FibreAssignment>,
    /// Hinge hysteresis law (F2; default = backbone, pre-F2
    /// behaviour).
    pub hysteresis: HysteresisParams,
    /// Assigned isolation / damping devices (F4).
    pub devices: Vec<DeviceLink>,
    /// Assigned plastic axial materials (NL, opt-in).
    pub plastics: Vec<PlasticAssignment>,
    /// 0.20b P–M interaction mode (default check + warn).
    pub pm_mode: PmMode,
    /// Check-mode warning threshold on the interaction
    /// utilization (default 1.0 = surface reached).
    pub pm_warn_ratio: f64,
    /// Coupled-mode capacity-factor floor in (0, 1]
    /// (default 0.05, generic partial value).
    pub pm_min_factor: f64,
    /// 0.20b energy-balance residual-ratio warning threshold
    /// (default 0.01, generic partial value).
    pub energy_residual_threshold: f64,
    /// Start from a previous converged state (stage carry-over).
    pub initial_state: Option<NonlinearState>,
}

impl Default for NonlinearOptions {
    fn default() -> Self {
        Self {
            pattern: Vec::new(),
            gravity: Vec::new(),
            control_dof: 0,
            target_disp: 0.1,
            target_lambda: 1.0,
            steps: 50,
            max_iterations: 50,
            tolerance: 1.0e-8,
            control: ControlMode::Displacement,
            arc_length_scale: 0.0,
            hinges: Vec::new(),
            gaps: Vec::new(),
            fibres: Vec::new(),
            hysteresis: HysteresisParams::default(),
            devices: Vec::new(),
            plastics: Vec::new(),
            pm_mode: PmMode::Check,
            pm_warn_ratio: 1.0,
            pm_min_factor: 0.05,
            energy_residual_threshold: 0.01,
            initial_state: None,
        }
    }
}

/// Nonlinear run result.
#[derive(Debug, Clone, Default)]
pub struct NonlinearResult {
    /// `(control displacement m, λ)` points: the initial point, then
    /// each converged increment (including halved sub-steps).
    pub curve: Vec<[f64; 2]>,
    /// Full displacement snapshot per curve point (aligned with
    /// [`curve`](Self::curve)), for deformation animation.
    pub displacements: Vec<Vec<f64>>,
    pub hinge_status: Vec<HingeStatus>,
    pub gap_status: Vec<GapStatus>,
    /// Per-fibre-element status (F2), aligned with the assignments.
    pub fibre_status: Vec<FibreStatus>,
    /// Per-device status (F4), aligned with the device links.
    pub device_status: Vec<DeviceStatus>,
    /// Per-plastic-member status (NL), aligned with the
    /// plastic assignments.
    pub plastic_status: Vec<PlasticStatus>,
    /// Converged increments actually taken (sub-steps included).
    pub converged_steps: usize,
    /// Total Newton iterations over all attempts.
    pub iterations_total: usize,
    /// Active-flag changes between converged increments.
    pub gap_switches: usize,
    /// True when the run stopped before the target (Newton failure
    /// at the minimum increment, singular tangent / mechanism).
    pub mechanism: bool,
    pub final_lambda: f64,
    /// Final control displacement (m).
    pub final_disp: f64,
    /// 0.20b P–M interaction headline.
    pub pm_status: PmStatus,
    /// 0.20b energy-balance report.
    pub energy: EnergyBalance,
    pub warnings: Vec<String>,
    /// State for chaining into a next stage.
    pub final_state: NonlinearState,
}

// ---------------------------------------------------------------------------
// Internal assembly
// ---------------------------------------------------------------------------

struct HingeInternal {
    assignment: HingeAssignment,
    node: usize,
    row: [f64; 3],
    /// θ = a·u + offset (sparse, free-DOF space).
    a: Vec<(usize, f64)>,
    offset: f64,
    yielded: bool,
    /// Committed hysteresis history (F2).
    state: HysteresisState,
    /// 0.20b P–M: member elongation δ = axial_a·u + axial_c0
    /// (translations only; rigid offsets not in the elongation,
    /// partial), elastic axial stiffness EA/L, interaction
    /// capacity N_ref = axial_yield_stress·A (0 = unreferenced),
    /// and the plastic assignment index on the same member when
    /// present (its force is then the axial force).
    axial_a: Vec<(usize, f64)>,
    axial_c0: f64,
    axial_k: f64,
    n_ref: f64,
    plastic_idx: Option<usize>,
}

/// One fibre sub-element's kinematics in free-DOF space: local
/// displacement `d[ld] = offset[ld] + sum coeff*u[fi]` (coeff =
/// transformation row entries), internal force/tangent mapped back
/// with the same coefficients (T^T f).
struct FibreSub {
    length: f64,
    map: [Vec<(usize, f64)>; 12],
    offset: [f64; 12],
    /// Committed material states per integration point.
    states: Vec<Vec<MaterialState>>,
}

struct FibreInternal {
    assignment: FibreAssignment,
    subs: Vec<FibreSub>,
}

struct GapInternal {
    link: GapLink,
    /// Unit closure direction.
    dir: [f64; 3],
    /// closure c = a·u + c0 (sparse, free-DOF space).
    a: Vec<(usize, f64)>,
    c0: f64,
    /// Relative displacement entries: rel[comp] += coeff·u[fi],
    /// plus `rel_offset` from prescribed DOFs.
    rel_entries: Vec<(usize, f64, usize)>,
    rel_offset: [f64; 3],
    /// 0.20b energy bookkeeping: accumulated friction work
    /// approximation (J) and the last committed tangential
    /// relative displacement / friction force.
    friction_dissipated: f64,
    prev_tangential: Option<[f64; 3]>,
    prev_friction_force: f64,
}

#[derive(Clone, Copy)]
struct HingeEval {
    theta: f64,
    moment: f64,
    kt: f64,
    /// Trial hysteresis state at this rotation (committed on
    /// convergence).
    state: HysteresisState,
    /// 0.20b P–M: member axial force (N, tension +),
    /// interaction utilization and coupled capacity factor.
    axial_force: f64,
    pm_utilization: f64,
    pm_factor: f64,
}

struct FibreSubEval {
    force: [f64; 12],
    tangent: [[f64; 12]; 12],
    states: Vec<Vec<MaterialState>>,
    section_forces: Vec<[f64; 3]>,
    section_deforms: Vec<[f64; 3]>,
}

struct FibreEval {
    subs: Vec<FibreSubEval>,
}

struct DeviceInternal {
    link: DeviceLink,
    backbone: HingeBackbone,
    /// deform d = a.u + c0 (sparse, free-DOF space).
    a: Vec<(usize, f64)>,
    c0: f64,
    state: HysteresisState,
    prev_deform: f64,
    prev_force: f64,
    viscous_dissipated: f64,
    peak_deform: f64,
    peak_force: f64,
}

#[derive(Clone, Copy)]
struct DeviceEval {
    deform: f64,
    force: f64,
    kt: f64,
    state: HysteresisState,
}

struct GapEval {
    active: bool,
    force: f64,
    closure: f64,
    friction_force: f64,
    /// Tangential tangent (3×3 on rel) when friction is active and
    /// uncapped; `None` = zero tangential tangent.
    friction_tangent: Option<[[f64; 3]; 3]>,
}

struct PlasticInternal {
    assignment: PlasticAssignment,
    /// Elastic axial stiffness k = EA/L (N/m).
    k: f64,
    /// Yield force Ny = fy·A (N).
    ny: f64,
    /// Elongation δ = a·u + c0 (sparse, free-DOF space).
    a: Vec<(usize, f64)>,
    c0: f64,
    state: PlasticState,
}

#[derive(Clone, Copy)]
struct PlasticEval {
    elongation: f64,
    force: f64,
    kt: f64,
    state: PlasticState,
}

impl PlasticInternal {
    /// Bilinear kinematic return mapping at elongation `delta`
    /// from the committed state.  Post-yield tangent is exactly
    /// `hardening_ratio·k`; unloading is elastic at `k` and keeps
    /// the residual plastic elongation.
    fn eval_at(&self, delta: f64) -> PlasticEval {
        if self.assignment.unload_alpha > 0.0 {
            // 0.20b degraded unloading branch law.
            let st = self.state;
            let hist = BilinearHistory {
                x: st.last_elongation,
                f: st.last_force,
                x_p: st.plastic_elongation,
                back: st.back_force,
                mode: st.unload_mode,
                anchor_x: st.unload_anchor_elongation,
                anchor_f: st.unload_anchor_force,
                k_unload: st.unload_slope,
                dir: st.unload_dir,
                dissipated: st.dissipated,
            };
            let (force, kt, h) = degraded_bilinear_eval(
                self.k,
                self.ny,
                self.assignment.hardening_ratio * self.k,
                self.assignment.unload_alpha,
                st.yielded,
                &hist,
                delta,
            );
            return PlasticEval {
                elongation: delta,
                force,
                kt,
                state: PlasticState {
                    plastic_elongation: h.x_p,
                    back_force: h.back,
                    yielded: st.yielded || h.x_p != 0.0 || h.back != 0.0,
                    dissipated: h.dissipated,
                    unload_mode: h.mode,
                    unload_anchor_elongation: h.anchor_x,
                    unload_anchor_force: h.anchor_f,
                    unload_slope: h.k_unload,
                    unload_dir: h.dir,
                    last_elongation: delta,
                    last_force: force,
                },
            };
        }
        let b = self.assignment.hardening_ratio;
        let st = self.state;
        let n_trial = self.k * (delta - st.plastic_elongation);
        let xi = n_trial - st.back_force;
        if xi.abs() <= self.ny {
            return PlasticEval {
                elongation: delta,
                force: n_trial,
                kt: self.k,
                state: PlasticState {
                    last_elongation: delta,
                    last_force: n_trial,
                    ..st
                },
            };
        }
        // Hardening modulus H with k·H/(k+H) = b·k.
        let h = if b > 0.0 { b * self.k / (1.0 - b) } else { 0.0 };
        let sgn = xi.signum();
        let dgamma = (xi.abs() - self.ny) / (self.k + h);
        let force = self.k * (delta - (st.plastic_elongation + sgn * dgamma));
        let state = PlasticState {
            plastic_elongation: st.plastic_elongation + sgn * dgamma,
            back_force: st.back_force + h * sgn * dgamma,
            yielded: true,
            dissipated: st.dissipated + self.ny * dgamma,
            last_elongation: delta,
            last_force: force,
            ..st
        };
        PlasticEval {
            elongation: delta,
            force,
            kt: b * self.k,
            state,
        }
    }
    fn status(&self, ev: &PlasticEval) -> PlasticStatus {
        PlasticStatus {
            member: self.assignment.member,
            axial_force: ev.force,
            elongation: ev.elongation,
            plastic_elongation: ev.state.plastic_elongation,
            yield_force: self.ny,
            yielded: ev.state.yielded,
            dissipated: ev.state.dissipated,
        }
    }
}

struct Solver {
    nf: usize,
    k_free: Vec<Vec<f64>>,
    /// Elastic stiffness rows of restrained DOFs (TH2a reaction
    /// damping term `β·K·v` at supports); `(dof, row over aug DOFs)`.
    k_fixed_rows: Vec<(usize, Vec<f64>)>,
    /// K_free,fixed · u_prescribed (constant residual term).
    const_vec: Vec<f64>,
    pattern: Vec<f64>,
    gravity: Vec<f64>,
    hinges: Vec<HingeInternal>,
    gaps: Vec<GapInternal>,
    fibres: Vec<FibreInternal>,
    devices: Vec<DeviceInternal>,
    plastics: Vec<PlasticInternal>,
    hysteresis: HysteresisParams,
    /// 0.20b P–M mode + coupled factor floor.
    pm_mode: PmMode,
    pm_min_factor: f64,
    /// F4 time history: device deformation rate =
    /// `coeff * deform + offset[i]`; `None` in static runs (viscous
    /// devices then carry no force).
    device_rate: Option<(f64, Vec<f64>)>,
}

impl Solver {
    fn hinge_eval(&self, u: &[f64]) -> Vec<HingeEval> {
        // 0.20b P–M: plastic axial forces first (a hinge on a
        // plastic member couples to the plastic force, not the
        // elastic elongation force).
        let plastic_forces: Vec<f64> =
            if self.pm_mode != PmMode::Off && self.hinges.iter().any(|h| h.plastic_idx.is_some()) {
                self.plastic_eval(u).iter().map(|e| e.force).collect()
            } else {
                Vec::new()
            };
        self.hinges
            .iter()
            .map(|h| {
                let theta: f64 = h.offset + h.a.iter().map(|&(fi, c)| c * u[fi]).sum::<f64>();
                let axial_force = match h.plastic_idx {
                    Some(pi) => plastic_forces.get(pi).copied().unwrap_or(0.0),
                    None => {
                        h.axial_k
                            * (h.axial_c0 + h.axial_a.iter().map(|&(fi, c)| c * u[fi]).sum::<f64>())
                    }
                };
                let bb0 = &h.assignment.backbone;
                let (backbone, pm_factor) = if self.pm_mode == PmMode::Coupled && h.n_ref > 0.0 {
                    let ratio = axial_force / h.n_ref;
                    let factor = (1.0 - ratio * ratio)
                        .max(self.pm_min_factor * self.pm_min_factor)
                        .sqrt()
                        .min(1.0);
                    (
                        HingeBackbone {
                            my: bb0.my * factor,
                            mu: bb0.mu * factor,
                            theta_y: bb0.theta_y * factor,
                            theta_u: bb0.theta_u,
                            residual_ratio: bb0.residual_ratio,
                        },
                        factor,
                    )
                } else {
                    (*bb0, 1.0)
                };
                let ev = hysteresis_eval(&backbone, &self.hysteresis, &h.state, theta);
                let pm_utilization = if h.n_ref > 0.0 && bb0.my > 0.0 {
                    let rn = axial_force / h.n_ref;
                    let rm = ev.moment / bb0.my;
                    (rn * rn + rm * rm).sqrt()
                } else {
                    0.0
                };
                HingeEval {
                    theta,
                    moment: ev.moment,
                    kt: ev.tangent,
                    state: ev.state,
                    axial_force,
                    pm_utilization,
                    pm_factor,
                }
            })
            .collect()
    }

    fn fibre_eval(&self, u: &[f64]) -> Vec<FibreEval> {
        self.fibres
            .iter()
            .map(|f| FibreEval {
                subs: f
                    .subs
                    .iter()
                    .map(|sub| {
                        let mut d = sub.offset;
                        for ld in 0..12 {
                            for &(fi, c) in &sub.map[ld] {
                                d[ld] += c * u[fi];
                            }
                        }
                        let ev = fibre_element_eval(
                            &f.assignment.section,
                            sub.length,
                            f.assignment.ip_count,
                            &d,
                            &sub.states,
                        );
                        FibreSubEval {
                            force: ev.force,
                            tangent: ev.tangent,
                            states: ev.states,
                            section_forces: ev.section_forces,
                            section_deforms: ev.section_deforms,
                        }
                    })
                    .collect(),
            })
            .collect()
    }

    /// Commit trial history (hinge hysteresis + fibre material
    /// states) at a converged displacement.
    fn device_eval(&self, u: &[f64]) -> Vec<DeviceEval> {
        self.devices
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let deform: f64 = d.c0 + d.a.iter().map(|&(fi, c)| c * u[fi]).sum::<f64>();
                match d.link.kind {
                    DeviceKind::Bilinear => {
                        let params = HysteresisParams {
                            model: super::fibre::HysteresisModel::BilinearKinematic,
                            unload_alpha: d.link.unload_alpha,
                            ..Default::default()
                        };
                        let ev = hysteresis_eval(&d.backbone, &params, &d.state, deform);
                        DeviceEval {
                            deform,
                            force: ev.moment,
                            kt: ev.tangent,
                            state: ev.state,
                        }
                    }
                    DeviceKind::Viscous => {
                        let (force, kt) = match &self.device_rate {
                            None => (0.0, 0.0),
                            Some((coeff, offset)) => {
                                let v = coeff * deform + offset.get(i).copied().unwrap_or(0.0);
                                let mut f =
                                    d.link.c_damp * v.abs().powf(d.link.alpha_exp) * v.signum();
                                let mut kt = d.link.c_damp
                                    * d.link.alpha_exp
                                    * v.abs().max(1.0e-4).powf(d.link.alpha_exp - 1.0)
                                    * coeff;
                                if d.link.f_max > 0.0 && f.abs() > d.link.f_max {
                                    f = d.link.f_max * f.signum();
                                    kt = 0.0;
                                }
                                (f, kt)
                            }
                        };
                        DeviceEval {
                            deform,
                            force,
                            kt,
                            state: d.state,
                        }
                    }
                }
            })
            .collect()
    }

    fn plastic_eval(&self, u: &[f64]) -> Vec<PlasticEval> {
        self.plastics
            .iter()
            .map(|pl| {
                let delta: f64 = pl.c0 + pl.a.iter().map(|&(fi, c)| c * u[fi]).sum::<f64>();
                pl.eval_at(delta)
            })
            .collect()
    }

    fn commit(&mut self, u: &[f64]) {
        // 0.20b energy bookkeeping: gap friction work
        // approximation (trapezoidal force x tangential slip
        // magnitude; stick-spring stored energy ignored, partial).
        let gap_evals = self.gap_eval(u);
        for (g, ev) in self.gaps.iter_mut().zip(&gap_evals) {
            if g.link.friction_mu > 0.0 {
                let mut rel = g.rel_offset;
                for &(fi, coeff, comp) in &g.rel_entries {
                    rel[comp] += coeff * u[fi];
                }
                let axial = rel[0] * g.dir[0] + rel[1] * g.dir[1] + rel[2] * g.dir[2];
                let tang = [
                    rel[0] - axial * g.dir[0],
                    rel[1] - axial * g.dir[1],
                    rel[2] - axial * g.dir[2],
                ];
                if let Some(prev) = g.prev_tangential {
                    let slip = (tang[0] - prev[0])
                        .hypot(tang[1] - prev[1])
                        .hypot(tang[2] - prev[2]);
                    g.friction_dissipated +=
                        0.5 * (g.prev_friction_force + ev.friction_force) * slip;
                }
                g.prev_tangential = Some(tang);
                g.prev_friction_force = ev.friction_force;
            }
        }
        let hinge_evals = self.hinge_eval(u);
        for (h, ev) in self.hinges.iter_mut().zip(&hinge_evals) {
            h.state = ev.state;
        }
        let fibre_evals = self.fibre_eval(u);
        for (f, ev) in self.fibres.iter_mut().zip(fibre_evals) {
            for (sub, sev) in f.subs.iter_mut().zip(ev.subs) {
                sub.states = sev.states;
            }
        }
        let plastic_evals = self.plastic_eval(u);
        for (pl, ev) in self.plastics.iter_mut().zip(&plastic_evals) {
            pl.state = ev.state;
        }
        let device_evals = self.device_eval(u);
        for (d, ev) in self.devices.iter_mut().zip(&device_evals) {
            if d.link.kind == DeviceKind::Viscous {
                // Trapezoidal work of the damper force (partial).
                let work = 0.5 * (d.prev_force + ev.force) * (ev.deform - d.prev_deform);
                if work > 0.0 {
                    d.viscous_dissipated += work;
                }
            }
            d.state = ev.state;
            d.prev_deform = ev.deform;
            d.prev_force = ev.force;
            d.peak_deform = d.peak_deform.max(ev.deform.abs());
            d.peak_force = d.peak_force.max(ev.force.abs());
        }
    }

    fn gap_eval(&self, u: &[f64]) -> Vec<GapEval> {
        self.gaps
            .iter()
            .map(|g| {
                let closure: f64 = g.c0 + g.a.iter().map(|&(fi, c)| c * u[fi]).sum::<f64>();
                let s = match g.link.kind {
                    GapKind::CompressionOnly => 1.0,
                    GapKind::TensionOnly => -1.0,
                };
                let pen = s * closure - g.link.gap;
                let active = pen > 0.0;
                let force = if active { g.link.stiffness * pen } else { 0.0 };
                let mut friction_force = 0.0;
                let mut friction_tangent = None;
                if active && g.link.friction_mu > 0.0 {
                    let mut rel = g.rel_offset;
                    for &(fi, coeff, comp) in &g.rel_entries {
                        rel[comp] += coeff * u[fi];
                    }
                    let axial = rel[0] * g.dir[0] + rel[1] * g.dir[1] + rel[2] * g.dir[2];
                    let tang = [
                        rel[0] - axial * g.dir[0],
                        rel[1] - axial * g.dir[1],
                        rel[2] - axial * g.dir[2],
                    ];
                    let kt = g.link.friction_mu * g.link.stiffness;
                    let trial = kt * (tang[0].hypot(tang[1]).hypot(tang[2]));
                    let cap = g.link.friction_mu * force;
                    if trial <= cap {
                        friction_force = trial;
                        let mut m = [[0.0; 3]; 3];
                        for i in 0..3 {
                            for j in 0..3 {
                                m[i][j] =
                                    kt * ((if i == j { 1.0 } else { 0.0 }) - g.dir[i] * g.dir[j]);
                            }
                        }
                        friction_tangent = Some(m);
                    } else {
                        // Capped: force magnitude is the cap, tangent
                        // zero (secant-style, partial).
                        friction_force = cap;
                    }
                }
                GapEval {
                    active,
                    force,
                    closure,
                    friction_force,
                    friction_tangent,
                }
            })
            .collect()
    }

    /// Residual and the hinge/gap/fibre evaluations it was built
    /// from.
    fn residual(
        &self,
        u: &[f64],
        lambda: f64,
    ) -> (
        Vec<f64>,
        Vec<HingeEval>,
        Vec<GapEval>,
        Vec<FibreEval>,
        Vec<DeviceEval>,
        Vec<PlasticEval>,
    ) {
        let mut r = matvec(&self.k_free, u);
        for i in 0..self.nf {
            r[i] += self.const_vec[i] - self.gravity[i] - lambda * self.pattern[i];
        }
        let hinge_evals = self.hinge_eval(u);
        for (h, ev) in self.hinges.iter().zip(&hinge_evals) {
            for &(fi, c) in &h.a {
                r[fi] += c * ev.moment;
            }
        }
        let fibre_evals = self.fibre_eval(u);
        for (f, ev) in self.fibres.iter().zip(&fibre_evals) {
            for (sub, sev) in f.subs.iter().zip(&ev.subs) {
                for ld in 0..12 {
                    if sev.force[ld] == 0.0 {
                        continue;
                    }
                    for &(fi, c) in &sub.map[ld] {
                        r[fi] += c * sev.force[ld];
                    }
                }
            }
        }
        let gap_evals = self.gap_eval(u);
        for (g, ev) in self.gaps.iter().zip(&gap_evals) {
            if !ev.active {
                continue;
            }
            let s = match g.link.kind {
                GapKind::CompressionOnly => 1.0,
                GapKind::TensionOnly => -1.0,
            };
            for &(fi, c) in &g.a {
                r[fi] += s * ev.force * c;
            }
            if g.link.friction_mu > 0.0 && ev.friction_force > 0.0 {
                // Tangential force vector: k_t·tang when uncapped,
                // cap·tanĝ when capped; both are
                // friction_force · tanĝ.
                let mut rel = g.rel_offset;
                for &(fi, coeff, comp) in &g.rel_entries {
                    rel[comp] += coeff * u[fi];
                }
                let axial = rel[0] * g.dir[0] + rel[1] * g.dir[1] + rel[2] * g.dir[2];
                let tang = [
                    rel[0] - axial * g.dir[0],
                    rel[1] - axial * g.dir[1],
                    rel[2] - axial * g.dir[2],
                ];
                let tn = tang[0].hypot(tang[1]).hypot(tang[2]);
                if tn > 0.0 {
                    let fvec = [
                        ev.friction_force * tang[0] / tn,
                        ev.friction_force * tang[1] / tn,
                        ev.friction_force * tang[2] / tn,
                    ];
                    for &(fi, coeff, comp) in &g.rel_entries {
                        r[fi] += coeff * fvec[comp];
                    }
                }
            }
        }
        let device_evals = self.device_eval(u);
        for (d, ev) in self.devices.iter().zip(&device_evals) {
            for &(fi, c) in &d.a {
                r[fi] += c * ev.force;
            }
        }
        let plastic_evals = self.plastic_eval(u);
        for (pl, ev) in self.plastics.iter().zip(&plastic_evals) {
            for &(fi, c) in &pl.a {
                r[fi] += c * ev.force;
            }
        }
        (
            r,
            hinge_evals,
            gap_evals,
            fibre_evals,
            device_evals,
            plastic_evals,
        )
    }

    /// Tangent matrix at the evaluated state.
    fn tangent(
        &self,
        hinge_evals: &[HingeEval],
        gap_evals: &[GapEval],
        fibre_evals: &[FibreEval],
        device_evals: &[DeviceEval],
        plastic_evals: &[PlasticEval],
    ) -> Vec<Vec<f64>> {
        let mut k = self.k_free.clone();
        for (h, ev) in self.hinges.iter().zip(hinge_evals) {
            for &(fi, ci) in &h.a {
                for &(fj, cj) in &h.a {
                    k[fi][fj] += ev.kt * ci * cj;
                }
            }
        }
        for (f, ev) in self.fibres.iter().zip(fibre_evals) {
            for (sub, sev) in f.subs.iter().zip(&ev.subs) {
                for la in 0..12 {
                    for lb in 0..12 {
                        let v = sev.tangent[la][lb];
                        if v == 0.0 {
                            continue;
                        }
                        for &(fi, ci) in &sub.map[la] {
                            for &(fj, cj) in &sub.map[lb] {
                                k[fi][fj] += ci * v * cj;
                            }
                        }
                    }
                }
            }
        }
        for (g, ev) in self.gaps.iter().zip(gap_evals) {
            if !ev.active {
                continue;
            }
            for &(fi, ci) in &g.a {
                for &(fj, cj) in &g.a {
                    k[fi][fj] += g.link.stiffness * ci * cj;
                }
            }
            if let Some(m) = &ev.friction_tangent {
                for &(fi, ci, comp_i) in &g.rel_entries {
                    for &(fj, cj, comp_j) in &g.rel_entries {
                        k[fi][fj] += ci * m[comp_i][comp_j] * cj;
                    }
                }
            }
        }
        for (d, ev) in self.devices.iter().zip(device_evals) {
            for &(fi, ci) in &d.a {
                for &(fj, cj) in &d.a {
                    k[fi][fj] += ev.kt * ci * cj;
                }
            }
        }
        for (pl, ev) in self.plastics.iter().zip(plastic_evals) {
            for &(fi, ci) in &pl.a {
                for &(fj, cj) in &pl.a {
                    k[fi][fj] += ev.kt * ci * cj;
                }
            }
        }
        k
    }

    /// 0.20b energy snapshot at a committed point: `(stored,
    /// dissipated)` totals (J) under the [`EnergyBalance`]
    /// caliber.  Must be called after `commit(u)` for the final
    /// point (history states then sit at `u`); the initial point
    /// uses the restored history as-is.
    fn energy_snapshot(&self, u: &[f64]) -> (f64, f64) {
        let ku = matvec(&self.k_free, u);
        let mut stored: f64 = 0.5 * u.iter().zip(&ku).map(|(a, b)| a * b).sum::<f64>()
            + u.iter()
                .zip(&self.const_vec)
                .map(|(a, b)| a * b)
                .sum::<f64>();
        let mut dissipated = 0.0;
        for (h, ev) in self.hinges.iter().zip(self.hinge_eval(u)) {
            let bb = &h.assignment.backbone;
            if self.hysteresis.model == super::fibre::HysteresisModel::Backbone {
                // Total-deformation law: stored = backbone
                // potential integral (scaled backbone under P-M
                // coupling; the factor's own work is part of the
                // residual caliber, partial).
                let scaled = HingeBackbone {
                    my: bb.my * ev.pm_factor,
                    mu: bb.mu * ev.pm_factor,
                    theta_y: bb.theta_y * ev.pm_factor,
                    theta_u: bb.theta_u,
                    residual_ratio: bb.residual_ratio,
                };
                stored += backbone_potential(&scaled, ev.theta);
            } else {
                stored += ev.moment * ev.moment / (2.0 * bb.elastic_stiffness());
                dissipated += h.state.dissipated;
            }
        }
        for f in &self.fibres {
            let gl = super::fibre::gauss_lobatto(f.assignment.ip_count.clamp(2, 12));
            for sub in &f.subs {
                for (ip, states) in sub.states.iter().enumerate() {
                    let w = 0.5 * gl[ip].1 * sub.length;
                    for (fibre, st) in f.assignment.section.fibres.iter().zip(states) {
                        stored += w * fibre.area * material_stored_density(&fibre.material, st);
                        dissipated += w * fibre.area * st.dissipated_density;
                    }
                }
            }
        }
        for (g, ev) in self.gaps.iter().zip(self.gap_eval(u)) {
            if ev.active {
                let s = match g.link.kind {
                    GapKind::CompressionOnly => 1.0,
                    GapKind::TensionOnly => -1.0,
                };
                let pen = s * ev.closure - g.link.gap;
                stored += 0.5 * g.link.stiffness * pen * pen;
            }
            dissipated += g.friction_dissipated;
        }
        for d in &self.devices {
            if d.link.kind == DeviceKind::Bilinear && d.link.k1 > 0.0 {
                stored += d.prev_force * d.prev_force / (2.0 * d.link.k1);
            }
            dissipated += d.state.dissipated + d.viscous_dissipated;
        }
        for pl in &self.plastics {
            let b = pl.assignment.hardening_ratio;
            stored += pl.state.last_force * pl.state.last_force / (2.0 * pl.k);
            if b > 0.0 {
                let h_mod = b * pl.k / (1.0 - b);
                stored += pl.state.back_force * pl.state.back_force / (2.0 * h_mod);
            }
            dissipated += pl.state.dissipated;
        }
        (stored, dissipated)
    }

    fn force_scale(&self, lambda: f64) -> f64 {
        1.0 + self.gravity.iter().map(|v| v.abs()).sum::<f64>()
            + lambda.abs() * self.pattern.iter().map(|v| v.abs()).sum::<f64>()
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Load(f64),
    Disp(f64),
    Arc(f64),
}

/// Assembled nonlinear system in free (augmented) DOF space, shared
/// by the static solver and nonlinear time history (F4).
struct Assembled {
    solver: Solver,
    free: Vec<usize>,
    prescribed: Vec<f64>,
    g2f: Vec<Option<usize>>,
    control_f: usize,
    hinge_aug: Vec<[Option<usize>; 4]>,
    nf: usize,
}

fn assemble_solver(
    model: &FrameModel3D,
    opts: &NonlinearOptions,
    require_pattern: bool,
    warnings: &mut Vec<String>,
) -> Result<Assembled, FemError> {
    if opts.hinges.iter().any(|h| {
        model
            .members
            .get(h.member)
            .is_some_and(|m| m.releases().array()[h.end * 3 + h.axis].is_spring())
    }) {
        warnings.push(
            "hinge at a semi-rigid (spring) end acts in series with the end spring; yield moment applies to the spring moment (partial)"
                .into(),
        );
    }
    let n_dof = model.n_dof();
    // ---- assemble elastic augmented stiffness (as pushover) ----------
    // Augmented DOFs: hinge springs, then fibre internal nodes
    // (6 DOFs per internal subdivision node).
    let n_internal: usize = opts.fibres.iter().map(|f| (f.sub_elements - 1) * 6).sum();
    let n_aug = n_dof + opts.hinges.len() + n_internal;
    if n_aug > super::MAX_DENSE_DOF {
        return Err(FemError::InvalidInput(format!(
            "nonlinear is dense: {n_aug} DOFs exceed the {} cap",
            super::MAX_DENSE_DOF
        )));
    }
    let mut hinge_aug: Vec<[Option<usize>; 4]> = vec![[None; 4]; model.n_members()];
    for (hi, h) in opts.hinges.iter().enumerate() {
        hinge_aug[h.member][h.end * 2 + (h.axis - 1)] = Some(n_dof + hi);
    }
    let mut k_el = vec![vec![0.0; n_aug]; n_aug];
    let fibre_members: Vec<bool> = {
        let mut v = vec![false; model.n_members()];
        for f in &opts.fibres {
            v[f.member] = true;
        }
        v
    };
    let plastic_members: Vec<bool> = {
        let mut v = vec![false; model.n_members()];
        for pl in &opts.plastics {
            if pl.member < model.n_members() {
                v[pl.member] = true;
            }
        }
        v
    };
    for (mi, m) in model.members.iter().enumerate() {
        let pi = model.nodes[m.node_i].coords();
        let pj = model.nodes[m.node_j].coords();
        let mut k_loc = m.stiffness_with_releases(pi, pj)?;
        if fibre_members[mi] {
            // Replace the elastic axial/bending part with the fibre
            // element; shear flexibility and torsion stay in k_loc.
            let kb = fibre_elastic_part(m, pi, pj);
            for r in 0..12 {
                for c in 0..12 {
                    k_loc[r][c] -= kb[r][c];
                }
            }
        }
        if plastic_members[mi] {
            // NL: replace the elastic axial part with the plastic
            // axial spring; bending/shear/torsion stay elastic.
            let ka = m.section.E * m.section.area / m.length(pi, pj);
            k_loc[0][0] -= ka;
            k_loc[0][6] += ka;
            k_loc[6][0] += ka;
            k_loc[6][6] -= ka;
        }
        let t = m.transformation_matrix(pi, pj)?;
        let nodes = [m.node_i, m.node_j];
        let mut map: [Vec<(usize, f64)>; 12] = Default::default();
        for end in 0..2 {
            for comp in 0..6 {
                let ld = end * 6 + comp;
                let hinge = if comp >= 4 {
                    hinge_aug[mi][end * 2 + (comp - 4)]
                } else {
                    None
                };
                if let Some(aug) = hinge {
                    map[ld] = vec![(aug, 1.0)];
                } else {
                    let mut v = Vec::new();
                    for end2 in 0..2 {
                        for comp2 in 0..6 {
                            let c = t[ld][end2 * 6 + comp2];
                            if c != 0.0 {
                                v.push((6 * nodes[end2] + comp2, c));
                            }
                        }
                    }
                    map[ld] = v;
                }
            }
        }
        for a in 0..12 {
            for b in 0..12 {
                if k_loc[a][b] == 0.0 {
                    continue;
                }
                for &(ga, ca) in &map[a] {
                    for &(gb, cb) in &map[b] {
                        k_el[ga][gb] += ca * k_loc[a][b] * cb;
                    }
                }
            }
        }
    }
    // Elastic torsion springs between fibre subdivision nodes
    // (the fibre element itself carries no torsion; without these
    // the internal nodes' axial-rotation DOF would be singular).
    {
        let mut internal_base = n_dof + opts.hinges.len();
        for f in &opts.fibres {
            let m = &model.members[f.member];
            let pi = model.nodes[m.node_i].coords();
            let pj = model.nodes[m.node_j].coords();
            let l = m.length(pi, pj);
            let axis = [(pj.0 - pi.0) / l, (pj.1 - pi.1) / l, (pj.2 - pi.2) / l];
            let kt = m.section.G * m.section.j / (l / f.sub_elements as f64);
            let bases: Vec<usize> = (0..=f.sub_elements)
                .map(|k| {
                    if k == 0 {
                        6 * m.node_i
                    } else if k == f.sub_elements {
                        6 * m.node_j
                    } else {
                        internal_base + (k - 1) * 6
                    }
                })
                .collect();
            for w in bases.windows(2) {
                for a in 0..3 {
                    for b in 0..3 {
                        let v = kt * axis[a] * axis[b];
                        k_el[w[0] + 3 + a][w[0] + 3 + b] += v;
                        k_el[w[1] + 3 + a][w[1] + 3 + b] += v;
                        k_el[w[0] + 3 + a][w[1] + 3 + b] -= v;
                        k_el[w[1] + 3 + a][w[0] + 3 + b] -= v;
                    }
                }
            }
            internal_base += (f.sub_elements - 1) * 6;
        }
    }
    // Free DOFs and prescribed values.
    let mut fixed = vec![false; n_aug];
    let mut prescribed = vec![0.0; n_aug];
    for &(node, dof, value) in &model.fixed_dofs {
        fixed[6 * node + dof] = true;
        prescribed[6 * node + dof] = value;
    }
    if require_pattern && fixed[opts.control_dof] {
        return Err(FemError::InvalidInput(
            "nonlinear control DOF is restrained".into(),
        ));
    }
    let free: Vec<usize> = (0..n_aug).filter(|&i| !fixed[i]).collect();
    let mut g2f = vec![None; n_aug];
    for (fi, &g) in free.iter().enumerate() {
        g2f[g] = Some(fi);
    }
    let nf = free.len();
    let k_free: Vec<Vec<f64>> = free
        .iter()
        .map(|&i| free.iter().map(|&j| k_el[i][j]).collect())
        .collect();
    let const_vec: Vec<f64> = free
        .iter()
        .map(|&i| {
            (0..n_dof)
                .filter(|&j| fixed[j])
                .map(|j| k_el[i][j] * prescribed[j])
                .sum()
        })
        .collect();
    let restrict = |full: &[f64]| -> Vec<f64> {
        free.iter()
            .map(|&g| full.get(g).copied().unwrap_or(0.0))
            .collect()
    };
    let pattern = restrict(&opts.pattern);
    let gravity = restrict(&opts.gravity);
    if require_pattern && pattern.iter().all(|v| *v == 0.0) {
        return Err(FemError::InvalidInput(
            "nonlinear load pattern is zero on the free DOFs".into(),
        ));
    }
    if (0..n_dof).any(|g| {
        fixed[g]
            && (opts.pattern.get(g).copied().unwrap_or(0.0) != 0.0
                || opts.gravity.get(g).copied().unwrap_or(0.0) != 0.0)
    }) {
        warnings.push("pattern/gravity components on restrained DOFs are ignored (partial)".into());
    }
    let control_f = g2f[opts.control_dof].unwrap_or(0);

    // Hinge kinematics in free-DOF space.
    let mut hinges: Vec<HingeInternal> = Vec::new();
    for h in &opts.hinges {
        let m = &model.members[h.member];
        let pi = model.nodes[m.node_i].coords();
        let pj = model.nodes[m.node_j].coords();
        let axes = m.local_axes(pi, pj)?;
        let row = [axes.0, axes.1, axes.2][h.axis];
        let node = if h.end == 0 { m.node_i } else { m.node_j };
        let mut a: Vec<(usize, f64)> = Vec::new();
        let mut offset = 0.0;
        for d in 0..3 {
            if row[d] != 0.0 {
                offset += row[d] * prescribed[6 * node + 3 + d];
                if let Some(fi) = g2f[6 * node + 3 + d] {
                    a.push((fi, row[d]));
                }
            }
        }
        let aug = hinge_aug[h.member][h.end * 2 + (h.axis - 1)].unwrap();
        if let Some(fi) = g2f[aug] {
            a.push((fi, -1.0));
        }
        // 0.20b P–M axial kinematics (translations only).
        let l = m.length(pi, pj);
        let axis_vec = [(pj.0 - pi.0) / l, (pj.1 - pi.1) / l, (pj.2 - pi.2) / l];
        let mut axial_a: Vec<(usize, f64)> = Vec::new();
        let mut axial_c0 = 0.0;
        for comp in 0..3 {
            axial_c0 += axis_vec[comp]
                * (prescribed[6 * m.node_j + comp] - prescribed[6 * m.node_i + comp]);
            if axis_vec[comp] != 0.0 {
                if let Some(fi) = g2f[6 * m.node_j + comp] {
                    axial_a.push((fi, axis_vec[comp]));
                }
                if let Some(fi) = g2f[6 * m.node_i + comp] {
                    axial_a.push((fi, -axis_vec[comp]));
                }
            }
        }
        hinges.push(HingeInternal {
            assignment: *h,
            node,
            row,
            a,
            offset,
            yielded: false,
            state: HysteresisState::default(),
            axial_a,
            axial_c0,
            axial_k: m.section.E * m.section.area / l,
            n_ref: h.axial_yield_stress * m.section.area,
            plastic_idx: opts.plastics.iter().position(|pl| pl.member == h.member),
        });
    }
    // Gap kinematics in free-DOF space.
    let mut gaps: Vec<GapInternal> = Vec::new();
    for g in &opts.gaps {
        let dn = g.direction[0].hypot(g.direction[1]).hypot(g.direction[2]);
        let dir = [
            g.direction[0] / dn,
            g.direction[1] / dn,
            g.direction[2] / dn,
        ];
        let mut a: Vec<(usize, f64)> = Vec::new();
        let mut rel_entries: Vec<(usize, f64, usize)> = Vec::new();
        let mut c0 = 0.0;
        let mut rel_offset = [0.0; 3];
        for comp in 0..3 {
            rel_offset[comp] = prescribed[6 * g.node_j + comp] - prescribed[6 * g.node_i + comp];
            c0 += dir[comp] * rel_offset[comp];
            if let Some(fi) = g2f[6 * g.node_j + comp] {
                rel_entries.push((fi, 1.0, comp));
                if dir[comp] != 0.0 {
                    a.push((fi, dir[comp]));
                }
            }
            if let Some(fi) = g2f[6 * g.node_i + comp] {
                rel_entries.push((fi, -1.0, comp));
                if dir[comp] != 0.0 {
                    a.push((fi, -dir[comp]));
                }
            }
        }
        gaps.push(GapInternal {
            link: *g,
            dir,
            a,
            c0,
            rel_entries,
            rel_offset,
            friction_dissipated: 0.0,
            prev_tangential: None,
            prev_friction_force: 0.0,
        });
    }

    // Fibre kinematics in free-DOF space, with internal
    // subdivision nodes in the augmented DOF range.
    let mut fibres: Vec<FibreInternal> = Vec::new();
    let mut internal_base = n_dof + opts.hinges.len();
    for f in &opts.fibres {
        let m = &model.members[f.member];
        let pi = model.nodes[m.node_i].coords();
        let pj = model.nodes[m.node_j].coords();
        let t = m.transformation_matrix(pi, pj)?;
        let sub_len = m.length(pi, pj) / f.sub_elements as f64;
        // Augmented DOF base of each sub-element end: real nodes
        // for the member ends, internal nodes in between.
        let end_base = |k: usize, internal_base: usize| -> usize {
            if k == 0 {
                6 * m.node_i
            } else if k == f.sub_elements {
                6 * m.node_j
            } else {
                internal_base + (k - 1) * 6
            }
        };
        let mut subs = Vec::with_capacity(f.sub_elements);
        for k in 0..f.sub_elements {
            let bases = [end_base(k, internal_base), end_base(k + 1, internal_base)];
            let mut map: [Vec<(usize, f64)>; 12] = Default::default();
            let mut offset = [0.0; 12];
            for ld in 0..12 {
                for end in 0..2 {
                    for comp in 0..6 {
                        let c = t[ld][end * 6 + comp];
                        if c == 0.0 {
                            continue;
                        }
                        let g = bases[end] + comp;
                        if g < n_dof {
                            offset[ld] += c * prescribed[g];
                        }
                        if let Some(fi) = g2f[g] {
                            map[ld].push((fi, c));
                        }
                    }
                }
            }
            subs.push(FibreSub {
                length: sub_len,
                map,
                offset,
                states: vec![f.section.virgin_states(); f.ip_count],
            });
        }
        internal_base += (f.sub_elements - 1) * 6;
        fibres.push(FibreInternal {
            assignment: f.clone(),
            subs,
        });
    }

    // Device kinematics in free-DOF space (F4).
    let mut devices: Vec<DeviceInternal> = Vec::new();
    for d in &opts.devices {
        let dn = d.direction[0].hypot(d.direction[1]).hypot(d.direction[2]);
        let dir = [
            d.direction[0] / dn,
            d.direction[1] / dn,
            d.direction[2] / dn,
        ];
        let mut a: Vec<(usize, f64)> = Vec::new();
        let mut c0 = 0.0;
        for comp in 0..3 {
            c0 += dir[comp] * (prescribed[6 * d.node_j + comp] - prescribed[6 * d.node_i + comp]);
            if dir[comp] != 0.0 {
                if let Some(fi) = g2f[6 * d.node_j + comp] {
                    a.push((fi, dir[comp]));
                }
                if let Some(fi) = g2f[6 * d.node_i + comp] {
                    a.push((fi, -dir[comp]));
                }
            }
        }
        devices.push(DeviceInternal {
            link: *d,
            backbone: d.backbone(),
            a,
            c0,
            state: HysteresisState::default(),
            prev_deform: 0.0,
            prev_force: 0.0,
            viscous_dissipated: 0.0,
            peak_deform: 0.0,
            peak_force: 0.0,
        });
    }

    // Plastic axial kinematics in free-DOF space (NL):
    // elongation delta = axis.(u_j - u_i), translations only.
    let mut plastics: Vec<PlasticInternal> = Vec::new();
    for pl in &opts.plastics {
        let m = &model.members[pl.member];
        let pi = model.nodes[m.node_i].coords();
        let pj = model.nodes[m.node_j].coords();
        let l = m.length(pi, pj);
        let axis = [(pj.0 - pi.0) / l, (pj.1 - pi.1) / l, (pj.2 - pi.2) / l];
        let mut a: Vec<(usize, f64)> = Vec::new();
        let mut c0 = 0.0;
        for comp in 0..3 {
            c0 += axis[comp] * (prescribed[6 * m.node_j + comp] - prescribed[6 * m.node_i + comp]);
            if axis[comp] != 0.0 {
                if let Some(fi) = g2f[6 * m.node_j + comp] {
                    a.push((fi, axis[comp]));
                }
                if let Some(fi) = g2f[6 * m.node_i + comp] {
                    a.push((fi, -axis[comp]));
                }
            }
        }
        plastics.push(PlasticInternal {
            assignment: *pl,
            k: m.section.E * m.section.area / l,
            ny: pl.fy * m.section.area,
            a,
            c0,
            state: PlasticState::default(),
        });
    }

    let k_fixed_rows: Vec<(usize, Vec<f64>)> = (0..n_dof)
        .filter(|&g| fixed[g])
        .map(|g| (g, k_el[g].clone()))
        .collect();
    let solver = Solver {
        nf,
        k_free,
        k_fixed_rows,
        const_vec,
        pattern,
        gravity,
        hinges,
        gaps,
        fibres,
        devices,
        plastics,
        hysteresis: opts.hysteresis,
        pm_mode: opts.pm_mode,
        pm_min_factor: opts.pm_min_factor,
        device_rate: None,
    };
    Ok(Assembled {
        solver,
        free,
        prescribed,
        g2f,
        control_f,
        hinge_aug,
        nf,
    })
}

/// NL: validate plastic assignments (shared by the static and
/// time-history entries): ranges, duplicates, and the named
/// fibre conflict (one axial nonlinearity per member).
fn validate_plastics(model: &FrameModel3D, opts: &NonlinearOptions) -> Result<(), FemError> {
    for (idx, pl) in opts.plastics.iter().enumerate() {
        pl.validate(idx, model)?;
        if opts.plastics[..idx].iter().any(|o| o.member == pl.member) {
            return Err(FemError::InvalidInput(format!(
                "plastic material {idx}: duplicate assignment at member {} — keep one plastic material per member",
                pl.member
            )));
        }
        if opts.fibres.iter().any(|f| f.member == pl.member) {
            return Err(FemError::InvalidInput(format!(
                "plastic material {idx}: member {} also carries a fibre section — axial plasticity would double-count; choose one nonlinearity per member",
                pl.member
            )));
        }
    }
    Ok(())
}

/// 0.20b: fold one converged point's hinge evaluations into the
/// P–M headline (maximum utilization + floored-factor set).
fn update_pm_status(
    status: &mut PmStatus,
    solver: &Solver,
    evals: &[HingeEval],
    pm_min_factor: f64,
    floored: &mut [bool],
) {
    for (i, (h, ev)) in solver.hinges.iter().zip(evals).enumerate() {
        if solver.pm_mode == PmMode::Coupled
            && h.n_ref > 0.0
            && ev.pm_factor <= pm_min_factor + 1e-12
        {
            if let Some(f) = floored.get_mut(i) {
                *f = true;
            }
        }
        if ev.pm_utilization > status.max_utilization {
            *status = PmStatus {
                max_utilization: ev.pm_utilization,
                hinge_index: i,
                member: h.assignment.member,
                end: h.assignment.end,
                axis: h.assignment.axis,
                axial_force: ev.axial_force,
                moment: ev.moment,
                factor: ev.pm_factor,
                floored_hinges: status.floored_hinges,
            };
        }
    }
}

/// 0.20b: validate P–M / energy scalar options (shared by the
/// static and time-history entries; illegal values refuse by
/// name, never clamp).
fn validate_pm_energy_options(opts: &NonlinearOptions) -> Result<(), FemError> {
    if !opts.pm_warn_ratio.is_finite() || opts.pm_warn_ratio <= 0.0 {
        return Err(FemError::InvalidInput(format!(
            "P-M warning ratio must be positive and finite, got {} — fix the ratio",
            opts.pm_warn_ratio
        )));
    }
    if !opts.pm_min_factor.is_finite()
        || !(0.0..=1.0).contains(&opts.pm_min_factor)
        || opts.pm_min_factor == 0.0
    {
        return Err(FemError::InvalidInput(format!(
            "P-M minimum capacity factor must be in (0, 1], got {} — fix the factor",
            opts.pm_min_factor
        )));
    }
    if !opts.energy_residual_threshold.is_finite() || opts.energy_residual_threshold < 0.0 {
        return Err(FemError::InvalidInput(format!(
            "energy residual threshold must be finite and >= 0, got {} — fix the threshold",
            opts.energy_residual_threshold
        )));
    }
    Ok(())
}

/// Run the nonlinear solver (see module docs).
///
/// # Errors
/// [`FemError::InvalidInput`] for invalid options (zero pattern,
/// restrained/out-of-range control DOF, bad hinge/gap assignment,
/// dense-cap overflow, inconsistent initial state) and model errors
/// propagated from member geometry.
pub fn nonlinear_frame(
    model: &FrameModel3D,
    opts: &NonlinearOptions,
) -> Result<NonlinearResult, FemError> {
    let n_dof = model.n_dof();
    // ---- validate scalar options -------------------------------------
    if opts.steps == 0 || opts.max_iterations == 0 {
        return Err(FemError::InvalidInput(
            "nonlinear needs steps >= 1 and max_iterations >= 1".into(),
        ));
    }
    if opts.tolerance <= 0.0 || !opts.tolerance.is_finite() {
        return Err(FemError::InvalidInput(
            "nonlinear tolerance must be positive and finite".into(),
        ));
    }
    if !opts.target_disp.is_finite()
        || !opts.target_lambda.is_finite()
        || !opts.arc_length_scale.is_finite()
        || opts.arc_length_scale < 0.0
    {
        return Err(FemError::InvalidInput(
            "nonlinear targets / arc_length_scale must be finite, arc_length_scale >= 0".into(),
        ));
    }
    if opts.pattern.len() > n_dof || opts.gravity.len() > n_dof {
        return Err(FemError::InvalidInput(
            "nonlinear pattern/gravity longer than n_dof".into(),
        ));
    }
    if opts
        .pattern
        .iter()
        .chain(&opts.gravity)
        .any(|v| !v.is_finite())
    {
        return Err(FemError::InvalidInput(
            "nonlinear pattern/gravity must be finite".into(),
        ));
    }
    if opts.control_dof >= n_dof {
        return Err(FemError::InvalidInput(
            "nonlinear control DOF out of range".into(),
        ));
    }
    validate_pm_energy_options(opts)?;
    // ---- validate hinges / gaps --------------------------------------
    for (idx, h) in opts.hinges.iter().enumerate() {
        h.backbone.validate()?;
        if !h.axial_yield_stress.is_finite() || h.axial_yield_stress < 0.0 {
            return Err(FemError::InvalidInput(format!(
                "hinge {idx}: P-M reference axial yield stress must be finite and >= 0 (0 = unreferenced), got {} Pa — fix the reference stress",
                h.axial_yield_stress
            )));
        }
        if h.member >= model.n_members() || h.end > 1 || !(1..=2).contains(&h.axis) {
            return Err(FemError::InvalidInput(format!(
                "hinge {idx}: member/end/axis out of range (member {}, end {}, axis {})",
                h.member, h.end, h.axis
            )));
        }
        if opts.hinges[..idx]
            .iter()
            .any(|o| o.member == h.member && o.end == h.end && o.axis == h.axis)
        {
            return Err(FemError::InvalidInput(format!(
                "hinge {idx}: duplicate assignment at member {} end {} axis {}",
                h.member, h.end, h.axis
            )));
        }
        let rel = model.members[h.member].releases().pin_array();
        if rel[h.end * 3 + h.axis] {
            return Err(FemError::InvalidInput(format!(
                "hinge {idx}: member {} end {} axis {} is already released (pin) — a hinge spring there carries no moment",
                h.member, h.end, h.axis
            )));
        }
    }
    for (idx, g) in opts.gaps.iter().enumerate() {
        let dn = g.direction[0].hypot(g.direction[1]).hypot(g.direction[2]);
        if g.node_i >= model.n_nodes()
            || g.node_j >= model.n_nodes()
            || g.node_i == g.node_j
            || dn <= 0.0
            || !dn.is_finite()
            || g.stiffness <= 0.0
            || !g.stiffness.is_finite()
            || g.gap < 0.0
            || !g.gap.is_finite()
            || g.friction_mu < 0.0
            || !g.friction_mu.is_finite()
        {
            return Err(FemError::InvalidInput(format!(
                "gap {idx}: need distinct in-range nodes, non-zero direction, stiffness > 0, gap >= 0, friction_mu >= 0"
            )));
        }
    }
    for (idx, d) in opts.devices.iter().enumerate() {
        d.validate(idx, model.n_nodes())?;
    }
    validate_plastics(model, opts)?;
    opts.hysteresis.validate()?;
    for (idx, f) in opts.fibres.iter().enumerate() {
        f.section.validate()?;
        if f.member >= model.n_members()
            || !(2..=12).contains(&f.ip_count)
            || !(1..=16).contains(&f.sub_elements)
        {
            return Err(FemError::InvalidInput(format!(
                "fibre {idx}: member {} / ip_count {} / sub_elements {} out of range (ip_count 2..=12, sub_elements 1..=16)",
                f.member, f.ip_count, f.sub_elements
            )));
        }
        if opts.fibres[..idx].iter().any(|o| o.member == f.member) {
            return Err(FemError::InvalidInput(format!(
                "fibre {idx}: duplicate assignment at member {}",
                f.member
            )));
        }
        if opts.hinges.iter().any(|h| h.member == f.member) {
            return Err(FemError::InvalidInput(format!(
                "fibre {idx}: member {} also carries a hinge — choose one nonlinearity per member (partial)",
                f.member
            )));
        }
        let rel = model.members[f.member].releases();
        if !rel.is_rigid() {
            return Err(FemError::InvalidInput(format!(
                "fibre {idx}: member {} has end releases — fibre element with releases not supported (partial)",
                f.member
            )));
        }
        if model.members[f.member].taper.is_some() {
            return Err(FemError::InvalidInput(format!(
                "fibre {idx}: member {} is tapered — fibre element is prismatic (partial)",
                f.member
            )));
        }
        if model.members[f.member]
            .offsets
            .iter()
            .flatten()
            .any(|v| *v != 0.0)
        {
            return Err(FemError::InvalidInput(format!(
                "fibre {idx}: member {} has rigid end offsets — not supported for fibre elements (partial)",
                f.member
            )));
        }
    }
    // ---- initial state shape -----------------------------------------
    let init = opts.initial_state.clone().unwrap_or_default();
    let has_init = opts.initial_state.is_some();
    if has_init {
        let bad = (!init.displacement.is_empty() && init.displacement.len() != n_dof)
            || (!init.hinge_yielded.is_empty() && init.hinge_yielded.len() != opts.hinges.len())
            || (!init.hinge_theta.is_empty() && init.hinge_theta.len() != opts.hinges.len())
            || (!init.gap_active.is_empty() && init.gap_active.len() != opts.gaps.len())
            || (!init.hinge_hysteresis.is_empty()
                && init.hinge_hysteresis.len() != opts.hinges.len())
            || (!init.fibre_states.is_empty() && init.fibre_states.len() != opts.fibres.len())
            || (!init.device_hysteresis.is_empty()
                && init.device_hysteresis.len() != opts.devices.len())
            || (!init.plastic_states.is_empty()
                && init.plastic_states.len() != opts.plastics.len())
            || !init.lambda.is_finite()
            || init.displacement.iter().any(|v| !v.is_finite());
        if bad {
            return Err(FemError::InvalidInput(
                "nonlinear initial_state lengths do not match the model / assignments".into(),
            ));
        }
    }

    let mut result = NonlinearResult::default();
    if !model.shells.is_empty()
        || !model.solids.is_empty()
        || !model.links.is_empty()
        || !model.springs.is_empty()
        || !model.linear_constraints.is_empty()
    {
        result.warnings.push(
            "nonlinear tangent carries frame members only — shells/solids/links/springs/linear constraints ignored (partial)"
                .into(),
        );
    }
    if !model.member_loads.is_empty() || !model.nodal_forces.is_empty() {
        result.warnings.push(
            "nonlinear ignores model member/nodal loads — only pattern + gravity act (partial)"
                .into(),
        );
    }
    if !model.node_axes.is_empty() {
        result
            .warnings
            .push("nonlinear ignores node local axes (partial)".into());
    }
    if !opts.hinges.is_empty() && opts.hysteresis.model == super::fibre::HysteresisModel::Backbone {
        result.warnings.push(
            "hinge backbone is total-deformation (no hysteresis/unloading path) (partial)".into(),
        );
    }
    // 0.20b P-M disposition warnings (never silent uncoupled).
    if !opts.hinges.is_empty() {
        let referenced = opts
            .hinges
            .iter()
            .filter(|h| h.axial_yield_stress > 0.0)
            .count();
        match opts.pm_mode {
            PmMode::Off if referenced > 0 => result.warnings.push(format!(
                "P-M interaction is OFF by setting: {referenced} hinge(s) solve uncoupled from axial force (partial) — enable check or coupled mode to account for axial-moment interaction"
            )),
            PmMode::Coupled if referenced > 0 => result.warnings.push(
                "P-M coupled hinge capacity: elliptical interaction scaling sqrt(1-(N/N_ref)^2) with factor floor, dM/dN tangent term omitted (partial)"
                    .into(),
            ),
            _ => {}
        }
        if opts.pm_mode != PmMode::Off && referenced < opts.hinges.len() {
            result.warnings.push(format!(
                "{} hinge(s) carry no P-M reference axial yield stress — axial-moment interaction is not checked/coupled for them (partial)",
                opts.hinges.len() - referenced
            ));
        }
        if opts.hysteresis.model == super::fibre::HysteresisModel::BilinearKinematic
            && opts.hysteresis.unload_alpha > 0.0
        {
            result.warnings.push(format!(
                "bilinear hinge unloading degradation alpha_un = {:.3}: degraded unloading slope, reloading retraces the line, no inner-loop dissipation (partial)",
                opts.hysteresis.unload_alpha
            ));
        }
    }
    if !opts.hinges.is_empty() && opts.hysteresis.model != super::fibre::HysteresisModel::Backbone {
        result.warnings.push(format!(
            "hinge hysteresis {:?}: unloading/reloading rules are simplified (no inner-loop memory, no cyclic strength degradation) (partial)",
            opts.hysteresis.model
        ));
    }
    if !opts.fibres.is_empty() {
        result.warnings.push(
            "fibre elements: displacement-based Gauss-Lobatto, shear/torsion elastic, no bond slip or confinement from transverse reinforcement (partial)"
                .into(),
        );
    }
    if opts.gaps.iter().any(|g| g.friction_mu > 0.0) {
        result.warnings.push(
            "gap friction is a simplified tangential spring with Coulomb cap, zero tangent when capped, no slip history (partial)"
                .into(),
        );
    }
    if opts.devices.iter().any(|d| d.kind == DeviceKind::Viscous) {
        result.warnings.push(
            "viscous devices carry no force in static nonlinear runs (velocity-dependent; use nonlinear time history) (partial)"
                .into(),
        );
    }
    if !opts.plastics.is_empty() {
        result.warnings.push(
            "plastic material: bilinear axial spring only (Ny = fy*A, hardening tangent, residual plastic elongation); bending/shear/torsion elastic (partial)"
                .into(),
        );
        if opts.plastics.iter().any(|pl| pl.unload_alpha > 0.0) {
            result.warnings.push(
                "plastic axial unloading degradation active on at least one member: degraded unloading slope, reloading retraces the line (partial)"
                    .into(),
            );
        }
        if opts
            .hinges
            .iter()
            .any(|h| opts.plastics.iter().any(|pl| pl.member == h.member))
        {
            result.warnings.push(
                match opts.pm_mode {
                    PmMode::Coupled => "plastic material and hinge share a member: hinge capacity couples to the plastic axial force through the P-M elliptical scaling (partial)",
                    PmMode::Check => "plastic material and hinge share a member: axial plasticity and hinge moment do not interact in the solve; P-M utilization is checked and reported (partial)",
                    PmMode::Off => "plastic material and hinge share a member: axial plasticity and hinge moment do not interact (P-M off by setting, partial)",
                }
                .into(),
            );
        }
    }
    if opts.devices.iter().any(|d| d.kind == DeviceKind::Bilinear) {
        result.warnings.push(
            "bilinear devices: kinematic-hardening unloading (degradation only when the device unload_alpha > 0), no pinching, deformation along one direction only (partial)"
                .into(),
        );
    }
    result.warnings.push(
        "small-displacement frame stiffness — geometric nonlinearity (P-delta/corotational) not included (partial)"
            .into(),
    );

    let Assembled {
        mut solver,
        free,
        prescribed,
        g2f,
        control_f,
        hinge_aug: _hinge_aug,
        nf,
    } = assemble_solver(model, opts, true, &mut result.warnings)?;

    // ---- initial point ------------------------------------------------
    let mut u = vec![0.0; nf];
    let mut lambda = 0.0;
    if has_init {
        lambda = init.lambda;
        for (fi, &g) in free.iter().enumerate() {
            if g < n_dof {
                u[fi] = init.displacement.get(g).copied().unwrap_or(prescribed[g]);
            }
        }
        // Augmented hinge DOFs from the carried spring rotations:
        // theta = row·rot_node − u_aug  =>  u_aug = row·rot_node − theta.
        for (hi, h) in solver.hinges.iter().enumerate() {
            let aug = n_dof + hi;
            if let Some(fi) = g2f[aug] {
                let rot: f64 = (0..3)
                    .map(|d| {
                        h.row[d]
                            * init
                                .displacement
                                .get(6 * h.node + 3 + d)
                                .copied()
                                .unwrap_or(prescribed[6 * h.node + 3 + d])
                    })
                    .sum();
                let theta = init.hinge_theta.get(hi).copied().unwrap_or(0.0);
                u[fi] = rot - theta;
            }
        }
        if init.hinge_theta.is_empty()
            && !opts.hinges.is_empty()
            && init.displacement.iter().any(|v| *v != 0.0)
        {
            result.warnings.push(
                "initial_state carries no hinge rotations — hinge theta assumed 0 (partial)".into(),
            );
        }
        // X4c: fibre internal subdivision nodes carry their exact
        // displacement; a state stored before X4c has none — then
        // interpolate between the member ends (never reset to
        // zero) and warn by name.
        if opts.fibres.iter().any(|f| f.sub_elements > 1)
            && !restore_fibre_internal(
                &mut u,
                &g2f,
                n_dof,
                opts.hinges.len(),
                &opts.fibres,
                &init.fibre_internal_displacement,
            )
        {
            let mut base = n_dof + opts.hinges.len();
            for f in &opts.fibres {
                let m = &model.members[f.member];
                for k in 1..f.sub_elements {
                    let w = k as f64 / f.sub_elements as f64;
                    for comp in 0..6 {
                        if let Some(fi) = g2f[base + (k - 1) * 6 + comp] {
                            let di = init
                                .displacement
                                .get(6 * m.node_i + comp)
                                .copied()
                                .unwrap_or(prescribed[6 * m.node_i + comp]);
                            let dj = init
                                .displacement
                                .get(6 * m.node_j + comp)
                                .copied()
                                .unwrap_or(prescribed[6 * m.node_j + comp]);
                            u[fi] = (1.0 - w) * di + w * dj;
                        }
                    }
                }
                base += (f.sub_elements - 1) * 6;
            }
            if init.displacement.iter().any(|v| *v != 0.0) {
                result.warnings.push(
                    "initial_state carries no fibre internal-node displacements — interpolated between member ends (partial)"
                        .into(),
                );
            }
        }
        for (hi, h) in solver.hinges.iter_mut().enumerate() {
            h.yielded = init.hinge_yielded.get(hi).copied().unwrap_or(false);
            if let Some(st) = init.hinge_hysteresis.get(hi) {
                h.state = *st;
            }
        }
        for (fi, f) in solver.fibres.iter_mut().enumerate() {
            if let Some(states) = init.fibre_states.get(fi) {
                if states.len() == f.subs.len() {
                    for (si, (sub, st)) in f.subs.iter_mut().zip(states).enumerate() {
                        if st.len() == sub.states.len() {
                            // 0.20b continuity: a fibre-count change
                            // inside an IP must not silently drop
                            // history either.
                            let ip_ok = st
                                .iter()
                                .all(|v| v.len() == f.assignment.section.fibres.len());
                            if ip_ok {
                                sub.states = st.clone();
                            } else {
                                result.warnings.push(format!(
                                    "initial_state fibre states for assignment {fi} sub-element {si} carry {} fibres per integration point, expected {} — virgin states used for that sub-element (partial)",
                                    st.first().map_or(0, |v| v.len()),
                                    f.assignment.section.fibres.len()
                                ));
                            }
                        } else {
                            result.warnings.push(format!(
                                "initial_state fibre states for assignment {fi} sub-element {si} have {} integration points, expected {} — virgin states used for that sub-element (partial)",
                                st.len(),
                                sub.states.len()
                            ));
                        }
                    }
                } else {
                    result.warnings.push(format!(
                        "initial_state fibre states for assignment {fi} have {} sub-elements, expected {} — virgin states used (partial)",
                        states.len(),
                        f.subs.len()
                    ));
                }
            }
        }
        for (di, d) in solver.devices.iter_mut().enumerate() {
            if let Some(st) = init.device_hysteresis.get(di) {
                d.state = *st;
                d.prev_deform = st.theta;
                d.prev_force = st.moment;
            }
        }
        for (pi, pl) in solver.plastics.iter_mut().enumerate() {
            if let Some(st) = init.plastic_states.get(pi) {
                pl.state = *st;
            }
        }
        if !opts.plastics.is_empty()
            && init.plastic_states.is_empty()
            && init.displacement.iter().any(|v| *v != 0.0)
        {
            result.warnings.push(
                "initial_state carries no plastic-axial history — virgin plastic state at the carried displacement (partial)"
                    .into(),
            );
        }
        if (!opts.fibres.is_empty() && init.fibre_states.is_empty())
            || (!opts.hinges.is_empty()
                && opts.hysteresis.model != super::fibre::HysteresisModel::Backbone
                && init.hinge_hysteresis.is_empty())
        {
            result.warnings.push(
                "initial_state carries no fibre/hysteresis history — virgin material state at the carried displacement (partial)"
                    .into(),
            );
        }
    }
    let full_disp = |u: &[f64]| -> Vec<f64> {
        let mut full = prescribed[..n_dof].to_vec();
        for (fi, &g) in free.iter().enumerate() {
            if g < n_dof {
                full[g] = u[fi];
            }
        }
        full
    };
    let initial_disp = u[control_f];
    result.curve.push([initial_disp, lambda]);
    result.displacements.push(full_disp(&u));
    // 0.20b energy bookkeeping + P-M tracking over converged
    // increments (initial snapshot from the restored history).
    let (energy_stored0, energy_dissipated0) = solver.energy_snapshot(&u);
    let mut external_work = 0.0f64;
    let mut prev_u_energy = u.clone();
    let mut prev_lambda_energy = lambda;
    let mut pm_floored: Vec<bool> = vec![false; solver.hinges.len()];
    {
        let evals = solver.hinge_eval(&u);
        update_pm_status(
            &mut result.pm_status,
            &solver,
            &evals,
            opts.pm_min_factor,
            &mut pm_floored,
        );
    }
    let mut prev_gap_active: Vec<bool> = if has_init && !init.gap_active.is_empty() {
        init.gap_active.clone()
    } else {
        solver.gap_eval(&u).iter().map(|e| e.active).collect()
    };

    // ---- step schedule -------------------------------------------------
    let span_disp = opts.target_disp - initial_disp;
    let span_lambda = opts.target_lambda - lambda;
    let (mut pending, nominal): (Vec<Step>, f64) = match opts.control {
        ControlMode::Load => (
            (1..=opts.steps)
                .rev()
                .map(|s| Step::Load(lambda + span_lambda * s as f64 / opts.steps as f64))
                .collect(),
            (span_lambda / opts.steps as f64).abs(),
        ),
        ControlMode::Displacement => (
            (1..=opts.steps)
                .rev()
                .map(|s| Step::Disp(initial_disp + span_disp * s as f64 / opts.steps as f64))
                .collect(),
            (span_disp / opts.steps as f64).abs(),
        ),
        ControlMode::ArcLength => {
            if span_disp == 0.0 {
                return Err(FemError::InvalidInput(
                    "arc-length needs target_disp different from the initial control displacement (it sets ds)"
                        .into(),
                ));
            }
            let ds = span_disp.abs() / opts.steps as f64;
            (vec![Step::Arc(ds); opts.steps], ds)
        }
    };
    // Arc-length constraint coefficient c = psi^2 · (pattern·pattern).
    let pattern_sq: f64 = solver.pattern.iter().map(|v| v * v).sum();
    let arc_c = if opts.control == ControlMode::ArcLength {
        if opts.arc_length_scale > 0.0 {
            opts.arc_length_scale * opts.arc_length_scale * pattern_sq
        } else {
            // Automatic psi: (span / lambda_ref)^2 with lambda_ref
            // the initial-tangent estimate of lambda at target_disp
            // (target_lambda is not used in arc-length control, so
            // its default cannot skew the scaling).
            let (_, he, ge, fe, de, pe) = solver.residual(&u, lambda);
            let mut k = solver.tangent(&he, &ge, &fe, &de, &pe);
            let mut p = solver.pattern.clone();
            let lambda_ref = match gauss_solve(&mut k, &mut p) {
                Some(x) if x[control_f] != 0.0 && (span_disp / x[control_f]).is_finite() => {
                    (span_disp / x[control_f]).abs()
                }
                _ if span_lambda != 0.0 => span_lambda.abs(),
                _ => 1.0,
            };
            let ratio = span_disp.abs() / lambda_ref.max(1e-300);
            ratio * ratio
        }
    } else {
        0.0
    };
    // Unit (in the arc metric) direction of the last converged
    // increment, for predictor sign continuity.
    let mut arc_dir: Option<(Vec<f64>, f64)> = None;

    'steps: while let Some(step) = pending.pop() {
        let saved_u = u.clone();
        let saved_lambda = lambda;
        if let Step::Load(t) = step {
            lambda = t;
        }
        // Reference direction for arc-length root selection.
        let mut arc_ref: Option<(Vec<f64>, f64)> = arc_dir.clone();
        if let Step::Arc(ds) = step {
            // Predictor: bordered tangent solve along the previous
            // increment direction (first step: along the tangent
            // load direction, signed toward target_disp).
            let dir: (Vec<f64>, f64) = match &arc_dir {
                Some(d) => d.clone(),
                None => {
                    let (_, he, ge, fe, de, pe) = solver.residual(&u, lambda);
                    let mut k = solver.tangent(&he, &ge, &fe, &de, &pe);
                    let mut p = solver.pattern.clone();
                    match gauss_solve(&mut k, &mut p) {
                        Some(x) => {
                            let norm = (x.iter().map(|v| v * v).sum::<f64>() + arc_c).sqrt();
                            let sign = if span_disp * x[control_f] < 0.0 {
                                -1.0
                            } else {
                                1.0
                            };
                            (x.iter().map(|v| sign * v / norm).collect(), sign / norm)
                        }
                        None => {
                            let mut e = vec![0.0; nf];
                            e[control_f] = span_disp.signum();
                            (e, 0.0)
                        }
                    }
                }
            };
            let (r0, he, ge, fe, de, pe) = solver.residual(&u, lambda);
            let kt = solver.tangent(&he, &ge, &fe, &de, &pe);
            let b: Vec<f64> = r0.iter().map(|v| -v).collect();
            match bordered_solve(&kt, &solver.pattern, &dir.0, arc_c * dir.1, &b, ds) {
                Some((dx, dl)) if dx.iter().all(|v| v.is_finite()) && dl.is_finite() => {
                    for i in 0..nf {
                        u[i] += dx[i];
                    }
                    lambda += dl;
                }
                _ => {
                    for i in 0..nf {
                        u[i] += ds * dir.0[i];
                    }
                    lambda += ds * dir.1;
                }
            }
        }

        if let Step::Arc(_) = step {
            let du: Vec<f64> = u.iter().zip(&saved_u).map(|(a, b)| a - b).collect();
            let dl = lambda - saved_lambda;
            let norm = (du.iter().map(|v| v * v).sum::<f64>() + arc_c * dl * dl).sqrt();
            if norm > 0.0 {
                arc_ref = Some((du.iter().map(|v| v / norm).collect(), dl / norm));
            }
        }
        // Constraint value / row / merit weight at a trial point.
        let constraint = |u: &[f64], lambda: f64| -> (f64, Vec<f64>, f64, f64) {
            match step {
                Step::Load(_) => (0.0, vec![0.0; nf], 0.0, 0.0),
                Step::Disp(t) => {
                    let mut row = vec![0.0; nf];
                    row[control_f] = 1.0;
                    let w = solver.force_scale(lambda) / nominal.max(1e-12);
                    (u[control_f] - t, row, 0.0, w)
                }
                Step::Arc(ds) => {
                    let du: Vec<f64> = u.iter().zip(&saved_u).map(|(a, b)| a - b).collect();
                    let dl = lambda - saved_lambda;
                    let g = du.iter().map(|v| v * v).sum::<f64>() + arc_c * dl * dl - ds * ds;
                    let row: Vec<f64> = du.iter().map(|v| 2.0 * v).collect();
                    let w = solver.force_scale(lambda) / (ds * ds);
                    (g, row, 2.0 * arc_c * dl, w)
                }
            }
        };
        let converged_at = |u: &[f64], lambda: f64| -> bool {
            let (r, _, _, _, _, _) = solver.residual(u, lambda);
            let rnorm = r.iter().map(|v| v * v).sum::<f64>().sqrt();
            if rnorm > opts.tolerance * solver.force_scale(lambda) {
                return false;
            }
            let (g, _, _, _) = constraint(u, lambda);
            match step {
                Step::Load(_) => true,
                Step::Disp(t) => g.abs() <= 1e-11 + 1e-12 * t.abs(),
                Step::Arc(ds) => g.abs() <= 1e-10 * ds * ds + 1e-18,
            }
        };

        let mut converged = converged_at(&u, lambda);
        let mut iter = 0;
        while !converged && iter < opts.max_iterations {
            iter += 1;
            result.iterations_total += 1;
            let (r, he, ge, fe, de, pe) = solver.residual(&u, lambda);
            let (g, crow, crow_l, weight) = constraint(&u, lambda);
            let kt = solver.tangent(&he, &ge, &fe, &de, &pe);
            let b: Vec<f64> = r.iter().map(|v| -v).collect();
            let solved = match step {
                Step::Load(_) => {
                    let mut a_mat = kt;
                    let mut rhs = b;
                    gauss_solve(&mut a_mat, &mut rhs).map(|dx| (dx, 0.0))
                }
                Step::Disp(_) => bordered_solve(&kt, &solver.pattern, &crow, crow_l, &b, -g),
                Step::Arc(ds) => {
                    // Crisfield cylindrical arc-length corrector:
                    // dx = y + dl*z with K y = -r, K z = pattern,
                    // and dl from the exact quadratic constraint.
                    // (Bordered Newton on the linearised constraint
                    // cycles at a backbone kink, where the correction
                    // is O(ds) and the quadratic term matters.)
                    let mut k1 = kt.clone();
                    let mut rhs1 = b.clone();
                    let y = gauss_solve(&mut k1, &mut rhs1);
                    let mut k2 = kt.clone();
                    let mut rhs2 = solver.pattern.clone();
                    let z = gauss_solve(&mut k2, &mut rhs2);
                    match (y, z) {
                        (Some(y), Some(z)) => {
                            let du: Vec<f64> = u.iter().zip(&saved_u).map(|(a, b)| a - b).collect();
                            let dl0 = lambda - saved_lambda;
                            let w: Vec<f64> = du.iter().zip(&y).map(|(a, b)| a + b).collect();
                            let qa = z.iter().map(|v| v * v).sum::<f64>() + arc_c;
                            let qb = 2.0
                                * (w.iter().zip(&z).map(|(a, b)| a * b).sum::<f64>() + arc_c * dl0);
                            let qc =
                                w.iter().map(|v| v * v).sum::<f64>() + arc_c * dl0 * dl0 - ds * ds;
                            let disc = qb * qb - 4.0 * qa * qc;
                            let roots: Vec<f64> = if disc >= 0.0 && qa > 0.0 {
                                let sq = disc.sqrt();
                                vec![(-qb + sq) / (2.0 * qa), (-qb - sq) / (2.0 * qa)]
                            } else if qa > 0.0 {
                                vec![-qb / (2.0 * qa)]
                            } else {
                                Vec::new()
                            };
                            // Root selection by residual merit at the
                            // candidate point (projection on the
                            // predictor direction as tie-break): at a
                            // backbone kink the branch turns sharply
                            // and the direction-continuing root is
                            // the wrong branch, while the other root
                            // lands on the softening branch with a
                            // near-zero residual.
                            let mut best: Option<(f64, f64, Vec<f64>, f64)> = None;
                            for dl in roots {
                                let dx: Vec<f64> =
                                    y.iter().zip(&z).map(|(a, b)| a + dl * b).collect();
                                let u_try: Vec<f64> =
                                    u.iter().zip(&dx).map(|(a, b)| a + b).collect();
                                let (r_try, _, _, _, _, _) = solver.residual(&u_try, lambda + dl);
                                let merit = r_try.iter().map(|v| v * v).sum::<f64>().sqrt();
                                let score = match &arc_ref {
                                    Some((dir_u, dir_l)) => {
                                        du.iter()
                                            .zip(&dx)
                                            .zip(dir_u)
                                            .map(|((a, b), d)| (a + b) * d)
                                            .sum::<f64>()
                                            + arc_c * (dl0 + dl) * dir_l
                                    }
                                    None => 0.0,
                                };
                                // Merits at/below the convergence
                                // tolerance are a tie (both roots are
                                // equilibrated in the near-linear
                                // regime): direction continuity must
                                // decide, or the corrector can flip to
                                // the reverse branch on numerical noise.
                                let tol_merit = opts.tolerance * solver.force_scale(lambda);
                                let better = match &best {
                                    None => true,
                                    Some((bm, bs, _, _)) => {
                                        (merit < *bm * 0.999 && *bm > tol_merit)
                                            || (merit <= (*bm * 1.001).max(tol_merit)
                                                && score > *bs)
                                    }
                                };
                                if better {
                                    best = Some((merit, score, dx, dl));
                                }
                            }
                            best.map(|(_, _, dx, dl)| (dx, dl))
                        }
                        _ => bordered_solve(&kt, &solver.pattern, &crow, crow_l, &b, -g),
                    }
                }
            };
            let Some((dx, dl)) = solved else {
                break;
            };
            let dx_norm = (dx.iter().map(|v| v * v).sum::<f64>() + dl * dl).sqrt();
            let u_norm = u.iter().map(|v| v * v).sum::<f64>().sqrt();
            if !dx_norm.is_finite() || dx_norm > 1e13 * (1.0 + u_norm + lambda.abs()) {
                break;
            }
            let merit = |u: &[f64], lambda: f64| -> f64 {
                let (r, _, _, _, _, _) = solver.residual(u, lambda);
                let rnorm = r.iter().map(|v| v * v).sum::<f64>().sqrt();
                let (g, _, _, _) = constraint(u, lambda);
                (rnorm * rnorm + (weight * g) * (weight * g)).sqrt()
            };
            let m0 = merit(&u, lambda);
            let mut step_scale = 1.0;
            loop {
                let u_try: Vec<f64> = (0..nf).map(|i| u[i] + step_scale * dx[i]).collect();
                let l_try = lambda + step_scale * dl;
                if matches!(step, Step::Arc(_)) || merit(&u_try, l_try) <= m0 || step_scale < 1e-4 {
                    u = u_try;
                    lambda = l_try;
                    break;
                }
                step_scale *= 0.5;
            }
            converged = converged_at(&u, lambda);
            if std::env::var("NL_DEBUG").is_ok() && saved_u[control_f] < -0.0209 {
                let (r, he, _, _, _, _) = solver.residual(&u, lambda);
                eprintln!(
                    "  step={step:?} iter {iter} disp={:.6} lambda={:.2} theta={:.6} rnorm={:.3e} g={:.3e} dl={:.2} scale={step_scale}",
                    u[control_f],
                    lambda,
                    he.first().map(|e| e.theta).unwrap_or(0.0),
                    r.iter().map(|v| v * v).sum::<f64>().sqrt(),
                    constraint(&u, lambda).0,
                    dl
                );
            }
        }

        if !converged {
            // Adaptive halving of the increment.
            let remaining = match step {
                Step::Load(t) => (t - saved_lambda).abs(),
                Step::Disp(t) => (t - saved_u[control_f]).abs(),
                Step::Arc(ds) => ds,
            };
            if remaining > nominal * 1e-4 && pending.len() < 100_000 {
                let saved_disp = saved_u[control_f];
                u = saved_u;
                lambda = saved_lambda;
                match step {
                    Step::Load(t) => {
                        pending.push(Step::Load(t));
                        pending.push(Step::Load(0.5 * (saved_lambda + t)));
                    }
                    Step::Disp(t) => {
                        pending.push(Step::Disp(t));
                        pending.push(Step::Disp(0.5 * (saved_disp + t)));
                    }
                    Step::Arc(ds) => {
                        pending.push(Step::Arc(0.5 * ds));
                        pending.push(Step::Arc(0.5 * ds));
                    }
                }
                continue 'steps;
            }
            u = saved_u;
            lambda = saved_lambda;
            result.mechanism = true;
            result.warnings.push(format!(
                "nonlinear stopped at control displacement {:.6} m, lambda {:.6} (mechanism or no convergence)",
                u[control_f], lambda
            ));
            break 'steps;
        }

        // Converged increment: commit history, then record it.
        solver.commit(&u);
        // 0.20b trapezoidal external work of gravity + lambda*pattern.
        {
            let mut dw = 0.0;
            for i in 0..nf {
                let f_prev = solver.gravity[i] + prev_lambda_energy * solver.pattern[i];
                let f_now = solver.gravity[i] + lambda * solver.pattern[i];
                dw += 0.5 * (f_prev + f_now) * (u[i] - prev_u_energy[i]);
            }
            external_work += dw;
            prev_u_energy = u.clone();
            prev_lambda_energy = lambda;
        }
        result.converged_steps += 1;
        result.curve.push([u[control_f], lambda]);
        result.displacements.push(full_disp(&u));
        let gap_now: Vec<bool> = solver.gap_eval(&u).iter().map(|e| e.active).collect();
        result.gap_switches += gap_now
            .iter()
            .zip(&prev_gap_active)
            .filter(|(a, b)| a != b)
            .count();
        prev_gap_active = gap_now;
        let hinge_evals_now = solver.hinge_eval(&u);
        update_pm_status(
            &mut result.pm_status,
            &solver,
            &hinge_evals_now,
            opts.pm_min_factor,
            &mut pm_floored,
        );
        for (h, ev) in solver.hinges.iter_mut().zip(&hinge_evals_now) {
            if ev.theta.abs() >= h.assignment.backbone.theta_y {
                h.yielded = true;
            }
        }
        if let Step::Arc(_) = step {
            let du: Vec<f64> = u.iter().zip(&saved_u).map(|(a, b)| a - b).collect();
            let dl = lambda - saved_lambda;
            let norm = (du.iter().map(|v| v * v).sum::<f64>() + arc_c * dl * dl).sqrt();
            if norm > 0.0 {
                arc_dir = Some((du.iter().map(|v| v / norm).collect(), dl / norm));
            }
        }
    }

    // ---- final status ---------------------------------------------------
    let hinge_evals = solver.hinge_eval(&u);
    result.hinge_status = solver
        .hinges
        .iter()
        .zip(&hinge_evals)
        .map(|(h, ev)| {
            let bb = &h.assignment.backbone;
            let a = ev.theta.abs();
            let state = if a >= bb.theta_r() {
                HingeState::Residual
            } else if a >= bb.theta_u {
                HingeState::Ultimate
            } else if a >= bb.theta_y || h.yielded {
                HingeState::Yielded
            } else {
                HingeState::Elastic
            };
            HingeStatus {
                member: h.assignment.member,
                end: h.assignment.end,
                axis: h.assignment.axis,
                theta: ev.theta,
                moment: ev.moment,
                state,
                dissipated: h.state.dissipated,
                axial_force: ev.axial_force,
                pm_utilization: ev.pm_utilization,
                pm_factor: ev.pm_factor,
            }
        })
        .collect();
    result.gap_status = solver
        .gap_eval(&u)
        .iter()
        .map(|e| GapStatus {
            active: e.active,
            force: e.force,
            closure: e.closure,
            friction_force: e.friction_force,
        })
        .collect();
    result.fibre_status = solver
        .fibre_eval(&u)
        .iter()
        .zip(&solver.fibres)
        .map(|(ev, f)| {
            let mut status = FibreStatus {
                member: f.assignment.member,
                ..Default::default()
            };
            for (sub, sev) in f.subs.iter().zip(&ev.subs) {
                for (ip, deform) in sev.section_deforms.iter().enumerate() {
                    let curv = deform[1].abs().max(deform[2].abs());
                    if curv >= status.max_curvature {
                        status.max_curvature = curv;
                        status.axial = sev.section_forces[ip][0];
                    }
                    status.max_moment = status
                        .max_moment
                        .max(sev.section_forces[ip][1].abs())
                        .max(sev.section_forces[ip][2].abs());
                    for (fi, fibre) in f.assignment.section.fibres.iter().enumerate() {
                        status.total_fibres += 1;
                        if sub.states[ip][fi].yielded(&fibre.material) {
                            status.yielded_fibres += 1;
                        }
                    }
                }
            }
            status
        })
        .collect();
    result.device_status = solver
        .device_eval(&u)
        .iter()
        .zip(&solver.devices)
        .map(|(ev, d)| DeviceStatus {
            deform: ev.deform,
            force: ev.force,
            peak_deform: d.peak_deform.max(ev.deform.abs()),
            peak_force: d.peak_force.max(ev.force.abs()),
            dissipated: d.state.dissipated + d.viscous_dissipated,
        })
        .collect();
    result.plastic_status = solver
        .plastic_eval(&u)
        .iter()
        .zip(&solver.plastics)
        .map(|(ev, pl)| pl.status(ev))
        .collect();
    result.final_lambda = lambda;
    result.final_disp = u[control_f];
    // 0.20b energy balance + P-M headline warnings.
    result.pm_status.floored_hinges = pm_floored.iter().filter(|f| **f).count();
    {
        let (stored1, dissipated1) = solver.energy_snapshot(&u);
        result.energy = EnergyBalance::finish(
            external_work,
            stored1 - energy_stored0,
            dissipated1 - energy_dissipated0,
            opts.energy_residual_threshold,
        );
        if result.energy.exceeded {
            result.warnings.push(format!(
                "energy balance residual ratio {:.4} exceeds threshold {:.4} (external work {:.1} J, stored+dissipated {:.1} J) — increments may be too coarse for the path or a partial constitutive caliber is active; refine the steps (partial)",
                result.energy.residual_ratio,
                result.energy.threshold,
                result.energy.external_work,
                result.energy.stored_delta + result.energy.dissipated_delta
            ));
        }
        if opts.pm_mode == PmMode::Check && result.pm_status.max_utilization > opts.pm_warn_ratio {
            let pm = result.pm_status;
            result.warnings.push(format!(
                "P-M interaction utilization {:.3} exceeds {:.3} at hinge {} (member {} end {} axis {}, N = {:.1} kN, M = {:.1} kN·m) — the uncoupled solve overstates hinge capacity there; enable coupled mode or revise the section (partial)",
                pm.max_utilization,
                opts.pm_warn_ratio,
                pm.hinge_index,
                pm.member,
                pm.end,
                pm.axis,
                pm.axial_force / 1000.0,
                pm.moment / 1000.0
            ));
        }
        if opts.pm_mode == PmMode::Coupled && result.pm_status.floored_hinges > 0 {
            result.warnings.push(format!(
                "P-M coupled capacity factor hit the floor {:.3} at {} hinge(s) — axial force is at/above the interaction reference capacity there (partial)",
                opts.pm_min_factor, result.pm_status.floored_hinges
            ));
        }
    }
    result.final_state = NonlinearState {
        displacement: full_disp(&u),
        lambda,
        hinge_yielded: solver.hinges.iter().map(|h| h.yielded).collect(),
        hinge_theta: hinge_evals.iter().map(|e| e.theta).collect(),
        gap_active: result.gap_status.iter().map(|g| g.active).collect(),
        hinge_hysteresis: solver.hinges.iter().map(|h| h.state).collect(),
        fibre_states: solver
            .fibres
            .iter()
            .map(|f| f.subs.iter().map(|sub| sub.states.clone()).collect())
            .collect(),
        device_hysteresis: solver.devices.iter().map(|d| d.state).collect(),
        fibre_internal_displacement: collect_fibre_internal(
            &u,
            &g2f,
            n_dof,
            solver.hinges.len(),
            &opts.fibres,
        ),
        plastic_states: solver.plastics.iter().map(|pl| pl.state).collect(),
    };
    Ok(result)
}

/// Construction-stage chaining: run `stages` in order, feeding each
/// stage's [`NonlinearResult::final_state`] into the next stage's
/// `initial_state` (the first stage keeps its own `initial_state`).
///
/// Semantics (partial): each stage's `pattern` / `gravity` are the
/// stage *totals* (gravity is applied in full from the stage's first
/// increment, not ramped from the previous stage); λ carries over as
/// the factor on the *new* stage's pattern, so changing the pattern
/// between stages jumps the applied load by the pattern difference
/// at the carried λ.  Displacement, latched hinge-yielded flags,
/// hinge rotations and gap active flags carry over exactly; hinge
/// unloading retraces the backbone (no hysteresis) and friction has
/// no slip history.
///
/// # Errors
/// [`FemError::InvalidInput`] for an empty stage list, or the first
/// stage error.
pub fn nonlinear_stages(
    model: &FrameModel3D,
    stages: &[NonlinearOptions],
) -> Result<Vec<NonlinearResult>, FemError> {
    if stages.is_empty() {
        return Err(FemError::InvalidInput(
            "nonlinear_stages needs at least one stage".into(),
        ));
    }
    let mut results = Vec::with_capacity(stages.len());
    let mut carried: Option<NonlinearState> = None;
    for stage in stages {
        let mut opts = stage.clone();
        if let Some(state) = carried.take() {
            opts.initial_state = Some(state);
        }
        let mut r = nonlinear_frame(model, &opts)?;
        r.warnings.push(
            "construction-stage carry-over: pattern/gravity are stage totals, gravity not ramped, lambda is the factor on the new pattern (partial)"
                .into(),
        );
        carried = Some(r.final_state.clone());
        results.push(r);
    }
    Ok(results)
}

// ---------------------------------------------------------------------------
// Nonlinear time history (F4)
// ---------------------------------------------------------------------------

/// Nonlinear time-history options (Newmark-beta + Newton per step).
#[derive(Debug, Clone)]
pub struct NonlinearThOptions {
    pub dt: f64,
    pub gamma: f64,
    pub beta: f64,
    /// Rayleigh `[alpha, beta]` of `C = alpha*M + beta*K_initial`
    /// (initial tangent; fibre axial/bending damping follows the
    /// initial fibre tangent, partial).
    pub rayleigh: [f64; 2],
    pub max_iterations: usize,
    /// Relative residual tolerance (force scale of the step).
    pub tolerance: f64,
    /// Adaptive sub-stepping: a failed step is halved up to this
    /// depth (excitation linearly interpolated).
    pub max_substep_depth: usize,
    /// Initial displacement (full vector; empty = initial_state /
    /// zero).
    pub initial_disp: Vec<f64>,
    /// Initial velocity (full vector; empty = zero).
    pub initial_vel: Vec<f64>,
    /// PP2b hysteresis recording cap: at most this many sample
    /// points are stored per hinge / device / fibre series
    /// (equal-stride sampling past the cap; peak / dissipated
    /// totals still accumulate at full resolution).  `0` disables
    /// recording.  Default 10 000.
    pub max_history_points: usize,
    /// TH2a force channels recorded at run time from the true
    /// nonlinear internal-force state (hinge/fibre yielded members
    /// record their real end forces, never elastic recovery;
    /// general-link channels are explicitly unavailable here
    /// because links do not enter the nonlinear tangent).
    pub force_channels: Vec<ForceChannelSpec>,
}

impl Default for NonlinearThOptions {
    fn default() -> Self {
        Self {
            dt: 0.01,
            gamma: 0.5,
            beta: 0.25,
            rayleigh: [0.0, 0.0],
            max_iterations: 25,
            tolerance: 1.0e-8,
            max_substep_depth: 5,
            initial_disp: Vec::new(),
            initial_vel: Vec::new(),
            max_history_points: 10_000,
            force_channels: Vec::new(),
        }
    }
}

/// One recorded hysteresis series (PP2b): `[deformation, force,
/// cumulative dissipated energy]` per stored sample, plus the
/// backbone polyline for overlay (empty for fibre / viscous).
/// Units follow the entity: hinge rad / N·m, device m / N,
/// fibre curvature 1/m / N·m; energy in J (fibre: trapezoidal
/// loop-work approximation, partial).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HysteresisSeries {
    pub points: Vec<[f64; 3]>,
    pub backbone: Vec<[f64; 2]>,
}

impl HysteresisSeries {
    /// Peak |deformation| over the stored points.
    pub fn peak_deform(&self) -> f64 {
        self.points.iter().map(|p| p[0].abs()).fold(0.0, f64::max)
    }
    /// Peak |force| over the stored points.
    pub fn peak_force(&self) -> f64 {
        self.points.iter().map(|p| p[1].abs()).fold(0.0, f64::max)
    }
    /// Final cumulative dissipated energy (J).
    pub fn dissipated(&self) -> f64 {
        self.points.last().map_or(0.0, |p| p[2])
    }
}

/// Nonlinear time-history result (histories at the input samples;
/// sub-steps are not stored).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct NonlinearThResult {
    pub times: Vec<f64>,
    pub disp: Vec<Vec<f64>>,
    pub vel: Vec<Vec<f64>>,
    pub accel: Vec<Vec<f64>>,
    /// Base shear per global direction `r_d^T M a_abs` (N).
    pub base_shear: Vec<[f64; 3]>,
    /// Ground-acceleration vector per stored sample (m/s², PP2a);
    /// `accel` is relative, absolute = relative + ground component.
    pub ground_accel: Vec<[f64; 3]>,
    pub peak_disp: f64,
    pub peak_time: f64,
    pub hinge_status: Vec<HingeStatus>,
    pub device_status: Vec<DeviceStatus>,
    /// Per-fibre-element final status (PP2b; aligned with
    /// [`NonlinearOptions::fibres`]).
    pub fibre_status: Vec<FibreStatus>,
    /// Per-plastic-member final status (NL; aligned with
    /// [`NonlinearOptions::plastics`]).
    #[serde(default)]
    pub plastic_status: Vec<PlasticStatus>,
    /// Recorded hinge hysteresis (PP2b), aligned with
    /// [`NonlinearOptions::hinges`]; empty when recording is off.
    pub hinge_history: Vec<HysteresisSeries>,
    /// Recorded device hysteresis (PP2b), aligned with
    /// [`NonlinearOptions::devices`].  Viscous force is captured
    /// at commit (before the rate is cleared), so the loop is the
    /// true damper force, not zero.
    pub device_history: Vec<HysteresisSeries>,
    /// Recorded fibre moment–curvature at the member-end
    /// (first sub-element, first Gauss–Lobatto) integration point
    /// (PP2b), `[My-ky, Mz-kz]` per fibre assignment.
    pub fibre_history: Vec<[HysteresisSeries; 2]>,
    /// Sample stride used for hysteresis recording (1 = every
    /// sample; > 1 when the cap forced equal-stride sampling).
    pub history_stride: usize,
    /// Total dissipated energy (hinges + devices, J).
    pub dissipated_total: f64,
    pub iterations_total: usize,
    /// Extra sub-steps taken by adaptive halving.
    pub substeps: usize,
    /// True when a step failed even at the minimum sub-step; the
    /// histories then stop at the last converged sample.
    pub failed: bool,
    /// TH2a force channels recorded during this run.
    pub force_channels: Vec<RecordedForceChannel>,
    pub warnings: Vec<String>,
    /// 0.20b P–M interaction headline (final-sample caliber:
    /// maximum over stored samples is not tracked in TH, the
    /// final state is reported — partial).
    #[serde(default)]
    pub pm_status: PmStatus,
    /// 0.20b energy-balance report (kinetic + stored +
    /// dissipation + Rayleigh damping vs excitation/gravity
    /// work; partial caliber).
    #[serde(default)]
    pub energy: EnergyBalance,
    pub final_state: NonlinearState,
}

/// PP2b: append one hysteresis sample per hinge / device / fibre
/// at a converged displacement.  Device force comes from
/// `prev_force` (captured inside `commit`, while the viscous rate
/// was still set); hinge moment is re-evaluated at the committed
/// state; fibre uses the member-end integration point and a
/// trapezoidal loop-work accumulation (partial).
fn capture_history(
    solver: &Solver,
    u: &[f64],
    result: &mut NonlinearThResult,
    fibre_prev: &mut Vec<[[f64; 3]; 2]>,
) {
    for (series, ev) in result.hinge_history.iter_mut().zip(solver.hinge_eval(u)) {
        series
            .points
            .push([ev.theta, ev.moment, ev.state.dissipated]);
    }
    for (series, d) in result.device_history.iter_mut().zip(&solver.devices) {
        series.points.push([
            d.prev_deform,
            d.prev_force,
            d.state.dissipated + d.viscous_dissipated,
        ]);
    }
    if !result.fibre_history.is_empty() {
        for ((series, ev), prev) in result
            .fibre_history
            .iter_mut()
            .zip(solver.fibre_eval(u))
            .zip(fibre_prev.iter_mut())
        {
            let Some(sub) = ev.subs.first() else { continue };
            let (Some(deform), Some(force)) =
                (sub.section_deforms.first(), sub.section_forces.first())
            else {
                continue;
            };
            for axis in 0..2 {
                let (kappa, moment) = (deform[axis + 1], force[axis + 1]);
                let work = 0.5 * (prev[axis][1] + moment) * (kappa - prev[axis][0]);
                if work > 0.0 {
                    prev[axis][2] += work;
                }
                prev[axis][0] = kappa;
                prev[axis][1] = moment;
                series[axis].points.push([kappa, moment, prev[axis][2]]);
            }
        }
    }
}

/// Elastic axial/bending/torsion part replaced by the fibre
/// element (TH2a: shared by assembly and true-force recovery so
/// the residual shear/torsion stiffness cannot drift).
fn fibre_elastic_part(
    m: &super::FrameElement3D,
    pi: (f64, f64, f64),
    pj: (f64, f64, f64),
) -> [[f64; 12]; 12] {
    let l = m.length(pi, pj);
    let (e, a, iy, iz) = (m.section.E, m.section.area, m.section.iy, m.section.iz);
    let mut kb = [[0.0f64; 12]; 12];
    kb[0][0] = e * a / l;
    kb[0][6] = -e * a / l;
    kb[6][0] = -e * a / l;
    kb[6][6] = e * a / l;
    let gj = m.section.G * m.section.j / l;
    kb[3][3] = gj;
    kb[3][9] = -gj;
    kb[9][3] = -gj;
    kb[9][9] = gj;
    let (c3, c2, c1) = (e * iz / l.powi(3), e * iz / l.powi(2), e * iz / l);
    for (r, row) in [
        (1usize, [12.0 * c3, 6.0 * c2, -12.0 * c3, 6.0 * c2]),
        (5, [6.0 * c2, 4.0 * c1, -6.0 * c2, 2.0 * c1]),
        (7, [-12.0 * c3, -6.0 * c2, 12.0 * c3, -6.0 * c2]),
        (11, [6.0 * c2, 2.0 * c1, -6.0 * c2, 4.0 * c1]),
    ] {
        for (j, &cc) in [1usize, 5, 7, 11].iter().enumerate() {
            kb[r][cc] = row[j];
        }
    }
    let (c3, c2, c1) = (e * iy / l.powi(3), e * iy / l.powi(2), e * iy / l);
    for (r, row) in [
        (2usize, [12.0 * c3, -6.0 * c2, -12.0 * c3, -6.0 * c2]),
        (4, [-6.0 * c2, 4.0 * c1, 6.0 * c2, 2.0 * c1]),
        (8, [-12.0 * c3, 6.0 * c2, 12.0 * c3, 6.0 * c2]),
        (10, [-6.0 * c2, 2.0 * c1, 6.0 * c2, 4.0 * c1]),
    ] {
        for (j, &cc) in [2usize, 4, 8, 10].iter().enumerate() {
            kb[r][cc] = row[j];
        }
    }
    kb
}

/// TH2a: one member's true local end forces at the committed
/// nonlinear state.  Hinge ends read the augmented element-end
/// rotation (so a yielded hinge reports its real moment, in
/// equilibrium with the hinge spring — never `k·u_node` elastic
/// recovery); fibre members add the fibre element end forces to
/// the residual elastic shear/torsion part.  `equiv` is the
/// member-load equivalent decomposition at this sample.
#[allow(clippy::too_many_arguments)]
fn nonlinear_member_force(
    model: &FrameModel3D,
    solver: &Solver,
    hinge_aug: &[[Option<usize>; 4]],
    fibre_evals: &[FibreEval],
    u_aug: &[f64],
    mi: usize,
    equiv: &[f64; 12],
) -> Option<[f64; 12]> {
    let m = model.members.get(mi)?;
    let pi = model.nodes[m.node_i].coords();
    let pj = model.nodes[m.node_j].coords();
    let t = m.transformation_matrix(pi, pj).ok()?;
    let mut u_local = [0.0f64; 12];
    for ld in 0..12 {
        let mut v = 0.0;
        for end in 0..2 {
            let node = if end == 0 { m.node_i } else { m.node_j };
            for comp in 0..6 {
                v += t[ld][end * 6 + comp] * u_aug.get(6 * node + comp).copied().unwrap_or(0.0);
            }
        }
        u_local[ld] = v;
    }
    // Hinge augmented rotations replace the node rotation at the
    // element end (the member sees the spring's far side).
    for end in 0..2 {
        for axis in 1..=2usize {
            if let Some(aug) = hinge_aug.get(mi).and_then(|h| h[end * 2 + (axis - 1)]) {
                u_local[end * 6 + 3 + axis] = u_aug.get(aug).copied().unwrap_or(0.0);
            }
        }
    }
    let mut k_loc = m.stiffness_with_releases(pi, pj).ok()?;
    let fibre_idx = solver.fibres.iter().position(|f| f.assignment.member == mi);
    // NL: plastic axial member — drop the elastic axial entries
    // and add the true plastic axial force below.
    let plastic = solver.plastics.iter().find(|pl| pl.assignment.member == mi);
    if plastic.is_some() {
        k_loc[0][0] = 0.0;
        k_loc[0][6] = 0.0;
        k_loc[6][0] = 0.0;
        k_loc[6][6] = 0.0;
    }
    if fibre_idx.is_some() {
        let kb = fibre_elastic_part(m, pi, pj);
        for r in 0..12 {
            for c in 0..12 {
                k_loc[r][c] -= kb[r][c];
            }
        }
    }
    let mut f = [0.0f64; 12];
    for i in 0..12 {
        for j in 0..12 {
            f[i] += k_loc[i][j] * u_local[j];
        }
        f[i] -= equiv[i];
    }
    if let Some(pl) = plastic {
        let ev = pl.eval_at(u_local[6] - u_local[0]);
        f[0] -= ev.force;
        f[6] += ev.force;
    }
    if let Some(fi) = fibre_idx {
        if let Some(ev) = fibre_evals.get(fi) {
            if let (Some(first), Some(last)) = (ev.subs.first(), ev.subs.last()) {
                for c in 0..6 {
                    f[c] += first.force[c];
                    f[6 + c] += last.force[6 + c];
                }
            }
        }
    }
    Some(m.mask_released_end_forces(f))
}

/// TH2a: append one stored sample to every recorded force channel
/// of a nonlinear run, from the committed solver state.
/// Reaction definition (dynamic equilibrium, global axes):
/// `R = F_int(members+devices+gaps) + equiv_nodal + M·a_abs
///      + C·v − f_ext − gravity`, with `C·v` the Rayleigh
/// `α·M·v + β·K_el·v` support rows (hinge-tangent damping at
/// supports is partial).  General-link channels are unavailable
/// (links do not enter the nonlinear tangent) — set at init.
#[allow(clippy::too_many_arguments)]
fn record_nl_channels(
    result: &mut NonlinearThResult,
    model: &FrameModel3D,
    solver: &Solver,
    hinge_aug: &[[Option<usize>; 4]],
    free: &[usize],
    prescribed: &[f64],
    u: &[f64],
    vel: &[f64],
    accel: &[f64],
    exc: &super::ThExcitation,
    step: usize,
    ground_vec: [f64; 3],
    infl: &[Vec<f64>; 6],
    m_full: &section_properties::fea::SparseMatrix,
    gravity: &[f64],
    rayleigh: [f64; 2],
    specs: &[ForceChannelSpec],
) {
    if specs.is_empty() {
        return;
    }
    let n_dof = model.n_dof();
    let n_aug = prescribed.len();
    let mut u_aug = prescribed.to_vec();
    let mut vel_aug = vec![0.0; n_aug];
    let mut accel_full = prescribed[..n_dof].to_vec();
    for (fi, &g) in free.iter().enumerate() {
        u_aug[g] = u[fi];
        vel_aug[g] = vel[fi];
        if g < n_dof {
            accel_full[g] = accel[fi];
        }
    }
    // Hinge augmented velocity ≈ node local rotation velocity;
    // fibre internal velocities interpolate the member ends.
    for h in &solver.hinges {
        let aug = hinge_aug[h.assignment.member][h.assignment.end * 2 + (h.assignment.axis - 1)];
        if let Some(aug) = aug {
            vel_aug[aug] = (0..3).map(|d| h.row[d] * vel_aug[6 * h.node + 3 + d]).sum();
        }
    }
    let mut f_ext = vec![0.0; n_dof];
    let mut equiv = vec![[0.0f64; 12]; model.n_members()];
    for fp in &exc.forces {
        let sc = fp.scale.get(step).copied().unwrap_or(0.0);
        if sc == 0.0 {
            continue;
        }
        for (j, v) in fp.pattern.iter().enumerate().take(n_dof) {
            f_ext[j] += v * sc;
        }
        for (mi, fe) in fp.member_equiv.iter().enumerate().take(equiv.len()) {
            for c in 0..12 {
                equiv[mi][c] += fe[c] * sc;
            }
        }
    }
    let fibre_evals = if solver.fibres.is_empty() {
        Vec::new()
    } else {
        solver.fibre_eval(u)
    };
    let need_reaction = specs
        .iter()
        .any(|s| matches!(s.kind, ForceChannelKind::Reaction { .. }));
    // Member forces: wanted members, or all when a reaction
    // channel needs the assembled internal force.
    let mut member_forces: Vec<Option<[f64; 12]>> = vec![None; model.n_members()];
    for mi in 0..model.n_members() {
        let wanted = need_reaction
            || specs
                .iter()
                .any(|s| matches!(s.kind, ForceChannelKind::Member { member, .. } if member == mi));
        if wanted {
            member_forces[mi] = nonlinear_member_force(
                model,
                solver,
                hinge_aug,
                &fibre_evals,
                &u_aug,
                mi,
                &equiv[mi],
            );
        }
    }
    let reactions: Option<Vec<f64>> = if need_reaction {
        let mut r = vec![0.0; n_dof];
        // Assembled member internal forces + equivalent nodal
        // loads (global scatter Tᵀ·f_local; rigid offsets do not
        // enter the nonlinear tangent, partial).
        for mi in 0..model.n_members() {
            let m = &model.members[mi];
            let pi = model.nodes[m.node_i].coords();
            let pj = model.nodes[m.node_j].coords();
            let Ok(t) = m.transformation_matrix(pi, pj) else {
                continue;
            };
            let mut local = equiv[mi];
            if let Some(f) = member_forces[mi] {
                for c in 0..12 {
                    local[c] += f[c];
                }
            }
            for end in 0..2 {
                let node = if end == 0 { m.node_i } else { m.node_j };
                for comp in 0..6 {
                    let mut v = 0.0;
                    for ld in 0..12 {
                        v += t[ld][end * 6 + comp] * local[ld];
                    }
                    r[6 * node + comp] += v;
                }
            }
        }
        // Device / gap internal forces along their direction.
        for d in &solver.devices {
            let f = d.prev_force;
            for comp in 0..3 {
                r[6 * d.link.node_j + comp] += d.link.direction[comp] * f
                    / d.link
                        .direction
                        .iter()
                        .map(|x| x * x)
                        .sum::<f64>()
                        .sqrt()
                        .max(1e-300);
                r[6 * d.link.node_i + comp] -= d.link.direction[comp] * f
                    / d.link
                        .direction
                        .iter()
                        .map(|x| x * x)
                        .sum::<f64>()
                        .sqrt()
                        .max(1e-300);
            }
        }
        for (g, ev) in solver.gaps.iter().zip(solver.gap_eval(u)) {
            if !ev.active {
                continue;
            }
            let sgn = match g.link.kind {
                GapKind::CompressionOnly => 1.0,
                GapKind::TensionOnly => -1.0,
            };
            for comp in 0..3 {
                r[6 * g.link.node_j + comp] += sgn * ev.force * g.dir[comp];
                r[6 * g.link.node_i + comp] -= sgn * ev.force * g.dir[comp];
            }
        }
        // Inertia + damping − applied (excitation + gravity preload).
        let mut a_abs = accel_full.clone();
        for e in 0..3 {
            if ground_vec[e] != 0.0 {
                for (j, v) in a_abs.iter_mut().enumerate() {
                    *v += infl[e][j] * ground_vec[e];
                }
            }
        }
        let ma = m_full.matvec(&a_abs);
        let mv = m_full.matvec(&vel_aug[..n_dof]);
        for j in 0..n_dof {
            r[j] += ma[j] + rayleigh[0] * mv[j] - f_ext[j] - gravity.get(j).copied().unwrap_or(0.0);
        }
        if rayleigh[1] != 0.0 {
            for (g, row) in &solver.k_fixed_rows {
                r[*g] += rayleigh[1] * row.iter().zip(&vel_aug).map(|(k, v)| k * v).sum::<f64>();
            }
        }
        Some(r)
    } else {
        None
    };
    for (spec, recorded) in specs.iter().zip(result.force_channels.iter_mut()) {
        if recorded.unavailable.is_some() {
            continue;
        }
        let value = match spec.kind {
            ForceChannelKind::Member { member, end, comp } => member_forces
                .get(member)
                .copied()
                .flatten()
                .map(|f| f[end * 6 + comp]),
            ForceChannelKind::Reaction { node, comp } => reactions
                .as_ref()
                .and_then(|r| r.get(6 * node + comp).copied()),
            ForceChannelKind::Link { .. } => None,
        };
        match value {
            Some(v) if v.is_finite() => recorded.series.push(v),
            _ => {
                recorded.series.clear();
                recorded.unavailable =
                    Some("channel recovery failed at a stored sample (partial)".into());
            }
        }
    }
}

/// Nonlinear direct-integration time history: hinges with hysteresis,
/// fibre elements, gap links and isolation/damping devices inside a
/// Newmark-beta / Newton loop (F4, closes the F2/F3 partial that
/// time history was linear-only).
///
/// `nl.pattern` is ignored (the excitation supplies the load);
/// `nl.gravity` is a constant preload.  Massless augmented DOFs
/// (hinge springs, fibre internal nodes) are carried in the Newton
/// system (their tangent rows keep it non-singular).
///
/// Honest limits (partial): dense system capped like the static
/// solver; frame members only; small-displacement stiffness;
/// Rayleigh damping on the initial tangent; device deformation
/// along one direction; no geometric nonlinearity.
///
/// # Errors
/// [`FemError::InvalidInput`] for invalid options / assignments /
/// oversized or massless systems.
pub fn nonlinear_time_history(
    model: &FrameModel3D,
    mass: &super::MassInput,
    exc: &super::ThExcitation,
    nl: &NonlinearOptions,
    opts: &NonlinearThOptions,
) -> Result<NonlinearThResult, FemError> {
    let n_dof = model.n_dof();
    // TH1a: ground + any number of force patterns, each with its
    // own series; mismatched lengths are rejected, never truncated.
    let n_steps = exc.validate()?;
    for fp in &exc.forces {
        let pattern = &fp.pattern;
        if pattern.len() != n_dof {
            return Err(FemError::InvalidInput(format!(
                "nonlinear time history: force pattern has {} entries, model has {n_dof} DOFs",
                pattern.len()
            )));
        }
    }
    if opts.dt.is_nan()
        || opts.dt <= 0.0
        || !opts.dt.is_finite()
        || opts.beta.is_nan()
        || opts.beta <= 0.0
        || !opts.gamma.is_finite()
        || opts.max_iterations == 0
        || opts.tolerance.is_nan()
        || opts.tolerance <= 0.0
        || !(2..=200_000).contains(&n_steps)
    {
        return Err(FemError::InvalidInput(
            "nonlinear time history: need dt>0, beta>0, finite gamma, iterations>=1, tolerance>0, 2..=200000 finite samples"
                .into(),
        ));
    }
    for h in &nl.hinges {
        h.backbone.validate()?;
        if h.member >= model.n_members() || h.end > 1 || !(1..=2).contains(&h.axis) {
            return Err(FemError::InvalidInput(
                "nonlinear time history: hinge assignment out of range".into(),
            ));
        }
    }
    for (idx, d) in nl.devices.iter().enumerate() {
        d.validate(idx, model.n_nodes())?;
    }
    validate_plastics(model, nl)?;
    validate_pm_energy_options(nl)?;
    for (idx, h) in nl.hinges.iter().enumerate() {
        if !h.axial_yield_stress.is_finite() || h.axial_yield_stress < 0.0 {
            return Err(FemError::InvalidInput(format!(
                "nonlinear time history: hinge {idx} P-M reference axial yield stress must be finite and >= 0, got {} Pa",
                h.axial_yield_stress
            )));
        }
    }
    for f in &nl.fibres {
        f.section.validate()?;
        if f.member >= model.n_members()
            || !(2..=12).contains(&f.ip_count)
            || !(1..=16).contains(&f.sub_elements)
        {
            return Err(FemError::InvalidInput(
                "nonlinear time history: fibre assignment out of range".into(),
            ));
        }
    }
    nl.hysteresis.validate()?;

    let mut warnings: Vec<String> = Vec::new();
    let Assembled {
        mut solver,
        free,
        prescribed,
        g2f,
        hinge_aug,
        nf,
        ..
    } = assemble_solver(model, nl, false, &mut warnings)?;
    warnings.push(
        "nonlinear time history: dense Newmark/Newton, frame members only, small-displacement stiffness, Rayleigh on initial tangent (partial)"
            .into(),
    );
    // TH1a pitfall 1: constraint rows (rigid links / linear
    // constraints) so slave-node excitation forces are carried to
    // their independent DOFs by C^T instead of being truncated by
    // `restrict` (the old Force branch silently dropped them).
    let dependent = model.constraints()?;
    if dependent.iter().any(|d| d.is_some()) {
        warnings.push(
            "nonlinear time history: slave-node forces carried by C^T (TH1a); constraint rows do not enter the nonlinear tangent or mass matrix (partial)"
                .into(),
        );
    }

    // Mass matrix restricted to free DOFs (augmented rows zero).
    let m_full_sparse = model.mass_matrix(mass)?;
    let (rp, cols, vals) = m_full_sparse.csr_data();
    let mut m_mat = vec![vec![0.0; nf]; nf];
    for (fi, &gi) in free.iter().enumerate() {
        if gi >= n_dof {
            continue;
        }
        for idx in rp[gi]..rp[gi + 1] {
            if let Some(fj) = g2f[cols[idx]] {
                m_mat[fi][fj] += vals[idx];
            }
        }
    }
    if m_mat.iter().flatten().all(|v| *v == 0.0) {
        return Err(FemError::InvalidInput(
            "nonlinear time history: zero mass".into(),
        ));
    }
    // Influence vectors (free) for ground excitation / base shear.
    let infl = model.influence_vectors();
    let restrict = |full: &[f64]| -> Vec<f64> {
        free.iter()
            .map(|&g| full.get(g).copied().unwrap_or(0.0))
            .collect()
    };
    let infl_free: [Vec<f64>; 3] = [restrict(&infl[0]), restrict(&infl[1]), restrict(&infl[2])];
    // Excitation force at fractional sample position `pos`
    // (adaptive sub-stepping interpolates every series linearly
    // between the bracketing samples), plus the ground field.
    let series_at = |series: &[f64], pos: f64| -> f64 {
        if series.is_empty() {
            return 0.0;
        }
        let pos = pos.clamp(0.0, (series.len() - 1) as f64);
        let i = pos.floor() as usize;
        let frac = pos - i as f64;
        let a = series[i];
        let b = series.get(i + 1).copied().unwrap_or(a);
        a + (b - a) * frac
    };
    let exc_force = |pos: f64| -> (Vec<f64>, Vec<f64>) {
        let mut f = vec![0.0; nf];
        let mut g = vec![0.0; nf];
        if let Some((dir, accel)) = &exc.ground {
            let s = series_at(accel, pos);
            let nrm = dir[0].hypot(dir[1]).hypot(dir[2]);
            let d = if nrm > 0.0 {
                [dir[0] / nrm, dir[1] / nrm, dir[2] / nrm]
            } else {
                [1.0, 0.0, 0.0]
            };
            let mut r = vec![0.0; nf];
            for a in 0..3 {
                for i in 0..nf {
                    r[i] += d[a] * infl_free[a][i];
                }
            }
            let mr = matvec(&m_mat, &r);
            for i in 0..nf {
                f[i] += -mr[i] * s;
                g[i] = r[i] * s;
            }
        }
        for fp in &exc.forces {
            let (pattern, scale) = (&fp.pattern, &fp.scale);
            let s = series_at(scale, pos);
            if s == 0.0 {
                continue;
            }
            // C^T p (TH1a pitfall 1): the nonlinear free set still
            // contains slave DOFs, so first zero the slave's own
            // component (else it would act on a DOF with no
            // constraint stiffness and double-count), then carry
            // c * f_slave to each independent term DOF.  A term on
            // a prescribed DOF goes to the reaction, not the system.
            let mut p = restrict(pattern);
            for (gd, dep) in dependent.iter().enumerate() {
                let Some(terms) = dep else { continue };
                let fg = pattern.get(gd).copied().unwrap_or(0.0);
                if fg == 0.0 {
                    continue;
                }
                if let Some(fi) = g2f[gd] {
                    p[fi] = 0.0;
                }
                for &(a, c) in terms {
                    if let Some(fi) = g2f[a] {
                        p[fi] += c * fg;
                    }
                }
            }
            for i in 0..nf {
                f[i] += p[i] * s;
            }
        }
        (f, g)
    };

    // Initial state.
    let init = nl.initial_state.clone().unwrap_or_default();
    let u0_full: Vec<f64> = if !opts.initial_disp.is_empty() {
        (0..n_dof)
            .map(|g| opts.initial_disp.get(g).copied().unwrap_or(0.0))
            .collect()
    } else if !init.displacement.is_empty() {
        (0..n_dof)
            .map(|g| init.displacement.get(g).copied().unwrap_or(prescribed[g]))
            .collect()
    } else {
        prescribed[..n_dof].to_vec()
    };
    let mut u = vec![0.0; nf];
    for (fi, &g) in free.iter().enumerate() {
        if g < n_dof {
            u[fi] = u0_full[g];
        }
    }
    // Hinge augmented DOFs and fibre internal nodes from u0.
    for (hi, h) in solver.hinges.iter().enumerate() {
        if let Some(fi) = g2f[n_dof + hi] {
            let rot: f64 = (0..3).map(|d| h.row[d] * u0_full[6 * h.node + 3 + d]).sum();
            let theta = init.hinge_theta.get(hi).copied().unwrap_or(0.0);
            u[fi] = rot - theta;
        }
    }
    // X4c: exact carried internal-node displacements when present;
    // interpolation between the member ends only as the fallback
    // for states stored before X4c — warned by name at the same
    // caliber as `nonlinear_frame` (the time-history path used
    // to interpolate silently).  No warning when the carried
    // displacement is zero (interpolation is then exact) or
    // when no fibre member is subdivided.
    if nl.fibres.iter().any(|f| f.sub_elements > 1)
        && !restore_fibre_internal(
            &mut u,
            &g2f,
            n_dof,
            nl.hinges.len(),
            &nl.fibres,
            &init.fibre_internal_displacement,
        )
    {
        let mut base = n_dof + nl.hinges.len();
        for f in &nl.fibres {
            let m = &model.members[f.member];
            for k in 1..f.sub_elements {
                let w = k as f64 / f.sub_elements as f64;
                for comp in 0..6 {
                    if let Some(fi) = g2f[base + (k - 1) * 6 + comp] {
                        u[fi] = (1.0 - w) * u0_full[6 * m.node_i + comp]
                            + w * u0_full[6 * m.node_j + comp];
                    }
                }
            }
            base += (f.sub_elements - 1) * 6;
        }
        if u0_full.iter().any(|v| *v != 0.0) {
            warnings.push(
                "initial_state carries no fibre internal-node displacements — interpolated between member ends (partial)"
                    .into(),
            );
        }
    }
    for (hi, h) in solver.hinges.iter_mut().enumerate() {
        h.yielded = init.hinge_yielded.get(hi).copied().unwrap_or(false);
        if let Some(st) = init.hinge_hysteresis.get(hi) {
            h.state = *st;
        }
    }
    for (fi, f) in solver.fibres.iter_mut().enumerate() {
        if let Some(states) = init.fibre_states.get(fi) {
            if states.len() == f.subs.len() {
                for (si, (sub, st)) in f.subs.iter_mut().zip(states).enumerate() {
                    if st.len() == sub.states.len()
                        && st.first().map_or(0, |v| v.len()) == f.assignment.section.fibres.len()
                    {
                        sub.states = st.clone();
                    } else {
                        warnings.push(format!(
                            "initial_state fibre states for assignment {fi} sub-element {si} do not match the integration-point/fibre counts ({} IPs, {} fibres; expected {} IPs, {} fibres) — virgin states used for that sub-element (partial)",
                            st.len(),
                            st.first().map_or(0, |v| v.len()),
                            sub.states.len(),
                            f.assignment.section.fibres.len()
                        ));
                    }
                }
            } else {
                warnings.push(format!(
                    "initial_state fibre states for assignment {fi} have {} sub-elements, expected {} — virgin states used (partial)",
                    states.len(),
                    f.subs.len()
                ));
            }
        }
    }
    for (di, d) in solver.devices.iter_mut().enumerate() {
        if let Some(st) = init.device_hysteresis.get(di) {
            d.state = *st;
            d.prev_deform = st.theta;
            d.prev_force = st.moment;
        }
    }
    for (pi, pl) in solver.plastics.iter_mut().enumerate() {
        if let Some(st) = init.plastic_states.get(pi) {
            pl.state = *st;
        }
    }
    if !nl.plastics.is_empty() {
        warnings.push(
            match nl.pm_mode {
                PmMode::Coupled => "plastic material in nonlinear time history: bilinear axial spring, hinge capacity couples to its axial force through the P-M scaling (partial)",
                PmMode::Check => "plastic material in nonlinear time history: bilinear axial spring, no P-M coupling in the solve; utilization checked at the final sample (partial)",
                PmMode::Off => "plastic material in nonlinear time history: bilinear axial spring, no P-M coupling (off by setting, partial)",
            }
            .into(),
        );
    }
    if !nl.hinges.is_empty() {
        let referenced = nl
            .hinges
            .iter()
            .filter(|h| h.axial_yield_stress > 0.0)
            .count();
        if nl.pm_mode == PmMode::Off && referenced > 0 {
            warnings.push(format!(
                "P-M interaction is OFF by setting: {referenced} hinge(s) solve uncoupled from axial force in time history (partial)"
            ));
        }
        if nl.pm_mode != PmMode::Off && referenced < nl.hinges.len() {
            warnings.push(format!(
                "{} hinge(s) carry no P-M reference axial yield stress — axial-moment interaction is not checked/coupled for them in time history (partial)",
                nl.hinges.len() - referenced
            ));
        }
    }
    solver.commit(&u);

    let mut vel = vec![0.0; nf];
    for (fi, &g) in free.iter().enumerate() {
        if g < n_dof {
            vel[fi] = opts.initial_vel.get(g).copied().unwrap_or(0.0);
        }
    }
    // Rayleigh damping on the initial tangent.
    let (_, he, ge, fe, de, pe) = solver.residual(&u, 0.0);
    let k_init = solver.tangent(&he, &ge, &fe, &de, &pe);
    let mut c_mat = vec![vec![0.0; nf]; nf];
    for i in 0..nf {
        for j in 0..nf {
            c_mat[i][j] = opts.rayleigh[0] * m_mat[i][j] + opts.rayleigh[1] * k_init[i][j];
        }
    }
    // Initial acceleration from equilibrium (regularised on massless
    // augmented rows).
    let (f_exc0, _) = exc_force(0.0);
    let (r0, _, _, _, _, _) = solver.residual(&u, 0.0);
    let cv0 = matvec(&c_mat, &vel);
    let rhs0: Vec<f64> = (0..nf).map(|i| f_exc0[i] - r0[i] - cv0[i]).collect();
    let mean_diag = (0..nf).map(|i| m_mat[i][i].abs()).sum::<f64>() / nf.max(1) as f64;
    let mut m_reg = m_mat.clone();
    for (i, row) in m_reg.iter_mut().enumerate() {
        if row[i] == 0.0 {
            row[i] = mean_diag.max(1.0) * 1.0e-9;
        }
    }
    let mut accel = {
        let mut a_mat = m_reg;
        let mut b = rhs0;
        gauss_solve(&mut a_mat, &mut b).unwrap_or_else(|| vec![0.0; nf])
    };
    // X4c: massless DOFs (zero mass diagonal — lumped-mass
    // rotations, hinge/fibre augmented DOFs) have no inertial
    // initial acceleration; the regularised solve divides
    // their residual by ~1e-9·mean(diag) and seeds an
    // astronomical a0.  Zero it on rows at/below the
    // regularisation magnitude; later accelerations there are
    // the bounded Newmark reconstruction (partial, warned).
    let reg = mean_diag.max(1.0) * 1.0e-9;
    let massless: Vec<usize> = (0..nf).filter(|&i| m_mat[i][i] <= reg).collect();
    for &i in &massless {
        accel[i] = 0.0;
    }
    if !massless.is_empty() {
        warnings.push(format!(
            "nonlinear time history: {} massless DOF(s) — acceleration there is reported as 0 (zero caliber, incl. the initial acceleration) and velocity as the step-average reconstruction du/dt, not an inertial M^-1 residual (partial); add rotational/nodal mass if those accelerations matter",
            massless.len()
        ));
    }

    let full = |x: &[f64]| -> Vec<f64> {
        let mut out = prescribed[..n_dof].to_vec();
        for (fi, &g) in free.iter().enumerate() {
            if g < n_dof {
                out[g] = x[fi];
            }
        }
        // TH1a: slave DOFs report the constraint-row value
        // (disp / vel / accel alike), not their unconstrained
        // Newton unknown.
        for (gd, dep) in dependent.iter().enumerate() {
            if let Some(terms) = dep {
                out[gd] = terms.iter().map(|&(a, c)| c * out[a]).sum();
            }
        }
        out
    };
    let history_stride = if opts.max_history_points == 0 {
        0
    } else {
        n_steps.div_ceil(opts.max_history_points).max(1)
    };
    if history_stride > 1 {
        warnings.push(format!(
            "hysteresis recording: {} samples exceed the {}-point cap, stored every {}-th sample (peak/dissipated totals stay full-resolution, partial)",
            n_steps,
            opts.max_history_points,
            history_stride
        ));
    }
    let mut result = NonlinearThResult {
        warnings,
        history_stride,
        hinge_history: if history_stride > 0 {
            solver
                .hinges
                .iter()
                .map(|h| HysteresisSeries {
                    points: Vec::new(),
                    backbone: h.assignment.backbone.polyline(),
                })
                .collect()
        } else {
            Vec::new()
        },
        device_history: if history_stride > 0 {
            solver
                .devices
                .iter()
                .map(|_| HysteresisSeries::default())
                .collect()
        } else {
            Vec::new()
        },
        fibre_history: if history_stride > 0 {
            solver
                .fibres
                .iter()
                .map(|_| [HysteresisSeries::default(), HysteresisSeries::default()])
                .collect()
        } else {
            Vec::new()
        },
        force_channels: opts
            .force_channels
            .iter()
            .map(|spec| {
                let unavailable = match spec.kind {
                    ForceChannelKind::Member { member, end, comp } => {
                        if end > 1 || comp > 5 || member >= model.n_members() {
                            Some(format!(
                                "member channel {member}/{end}/{comp} out of range"
                            ))
                        } else {
                            None
                        }
                    }
                    ForceChannelKind::Reaction { node, comp } => {
                        if comp > 5 || node >= model.n_nodes() {
                            Some(format!(
                                "reaction channel {node}/{comp} out of range"
                            ))
                        } else {
                            None
                        }
                    }
                    ForceChannelKind::Link { .. } => Some(
                        "general-link force channel unavailable in nonlinear time history: links do not enter the nonlinear tangent (partial)"
                            .to_string(),
                    ),
                };
                RecordedForceChannel {
                    id: spec.id,
                    key: spec.key.clone(),
                    series: Vec::new(),
                    unavailable,
                }
            })
            .collect(),
        ..Default::default()
    };
    // 0.20b TH energy bookkeeping initial snapshot.
    let (th_stored0, th_dissipated0) = solver.energy_snapshot(&u);
    let th_kinetic = |v: &[f64]| -> f64 {
        let mv = matvec(&m_mat, v);
        0.5 * v.iter().zip(&mv).map(|(a, b)| a * b).sum::<f64>()
    };
    let th_kinetic0 = th_kinetic(&vel);
    let mut th_external_work = 0.0f64;
    let mut th_damping_dissipated = 0.0f64;
    let mut fibre_prev: Vec<[[f64; 3]; 2]> = vec![[[0.0; 3]; 2]; solver.fibres.len()];
    let mut last_history_step: Option<usize> = None;
    let record = |result: &mut NonlinearThResult,
                  t: f64,
                  u: &[f64],
                  vel: &[f64],
                  accel: &[f64],
                  ground: &[f64],
                  ground_vec: [f64; 3]| {
        result.times.push(t);
        result.ground_accel.push(ground_vec);
        let fu = full(u);
        for &v in &fu {
            if v.abs() > result.peak_disp {
                result.peak_disp = v.abs();
                result.peak_time = t;
            }
        }
        result.disp.push(fu);
        result.vel.push(full(vel));
        result.accel.push(full(accel));
        let a_abs: Vec<f64> = accel.iter().zip(ground).map(|(a, g)| a + g).collect();
        let ma = matvec(&m_mat, &a_abs);
        let mut bs = [0.0; 3];
        for d in 0..3 {
            bs[d] = infl_free[d].iter().zip(&ma).map(|(r, v)| r * v).sum();
        }
        result.base_shear.push(bs);
    };
    let (_, ground0) = exc_force(0.0);
    record(
        &mut result,
        0.0,
        &u,
        &vel,
        &accel,
        &ground0,
        exc.ground_vector(0),
    );
    record_nl_channels(
        &mut result,
        model,
        &solver,
        &hinge_aug,
        &free,
        &prescribed,
        &u,
        &vel,
        &accel,
        exc,
        0,
        exc.ground_vector(0),
        &infl,
        &m_full_sparse,
        &nl.gravity,
        opts.rayleigh,
        &opts.force_channels,
    );
    if history_stride > 0 {
        capture_history(&solver, &u, &mut result, &mut fibre_prev);
        last_history_step = Some(0);
    }

    // One Newmark step; returns false on Newton failure (state of
    // solver history is only committed on success by the caller
    // through `commit` inside).
    #[allow(clippy::too_many_arguments)]
    fn th_step(
        solver: &mut Solver,
        m_mat: &[Vec<f64>],
        c_mat: &[Vec<f64>],
        massless: &[usize],
        u: &mut Vec<f64>,
        vel: &mut Vec<f64>,
        accel: &mut Vec<f64>,
        f_exc: &[f64],
        dt: f64,
        gamma: f64,
        beta: f64,
        max_iter: usize,
        tol: f64,
        iterations: &mut usize,
    ) -> bool {
        let nf = u.len();
        let a0 = 1.0 / (beta * dt * dt);
        let a1 = gamma / (beta * dt);
        let a2 = 1.0 / (beta * dt);
        let a3 = 1.0 / (2.0 * beta) - 1.0;
        let a4 = gamma / beta - 1.0;
        let a5 = dt * (gamma / (2.0 * beta) - 1.0);
        let u_n = u.clone();
        let v_n = vel.clone();
        let acc_n = accel.clone();
        // Predictor: constant acceleration extrapolation.
        let mut u_t: Vec<f64> = (0..nf)
            .map(|i| u_n[i] + dt * v_n[i] + 0.5 * dt * dt * acc_n[i])
            .collect();
        let force_scale = 1.0
            + f_exc.iter().map(|v| v.abs()).sum::<f64>()
            + solver.gravity.iter().map(|v| v.abs()).sum::<f64>();
        // Relative to the first unbalanced residual of the step as
        // well (free vibration has no external force scale).
        let mut resid_scale: Option<f64> = None;
        for _ in 0..max_iter {
            *iterations += 1;
            let mut acc_t: Vec<f64> = (0..nf)
                .map(|i| a0 * (u_t[i] - u_n[i]) - a2 * v_n[i] - a3 * acc_n[i])
                .collect();
            let mut vel_t: Vec<f64> = (0..nf)
                .map(|i| v_n[i] + dt * ((1.0 - gamma) * acc_n[i] + gamma * acc_t[i]))
                .collect();
            // X4c: massless rows are algebraic — the Newmark
            // reconstruction would report O(u_static/dt^2)
            // accelerations and a garbage velocity that then
            // pollutes the damping residual.  Zero-caliber
            // acceleration, step-average velocity (warned
            // partial at the run level); the displacement
            // Newton solve is otherwise untouched.
            for &i in massless {
                acc_t[i] = 0.0;
                vel_t[i] = (u_t[i] - u_n[i]) / dt;
            }
            // Viscous device rate: v_dev = a1 * deform + offset.
            if solver
                .devices
                .iter()
                .any(|d| d.link.kind == DeviceKind::Viscous)
            {
                let offsets: Vec<f64> = solver
                    .devices
                    .iter()
                    .map(|d| {
                        let deform_n: f64 =
                            d.c0 + d.a.iter().map(|&(fi, c)| c * u_n[fi]).sum::<f64>();
                        let rate_n: f64 = d.a.iter().map(|&(fi, c)| c * v_n[fi]).sum();
                        // Newmark: vel = a1*(u-u_n) - a4*v_n - a5*a_n.
                        let acc_rate_n: f64 = d.a.iter().map(|&(fi, c)| c * acc_n[fi]).sum();
                        -a1 * deform_n - a4 * rate_n - a5 * acc_rate_n
                    })
                    .collect();
                solver.device_rate = Some((a1, offsets));
            }
            let (r_int, he, ge, fe, de, pe) = solver.residual(&u_t, 0.0);
            let ma = matvec(m_mat, &acc_t);
            let cv = matvec(c_mat, &vel_t);
            let resid: Vec<f64> = (0..nf)
                .map(|i| ma[i] + cv[i] + r_int[i] - f_exc[i])
                .collect();
            let rnorm = resid.iter().map(|v| v * v).sum::<f64>().sqrt();
            let scale = *resid_scale.get_or_insert_with(|| force_scale.max(rnorm));
            if rnorm <= tol * scale {
                *u = u_t;
                *vel = vel_t;
                *accel = acc_t;
                solver.commit(u);
                solver.device_rate = None;
                return true;
            }
            let kt = solver.tangent(&he, &ge, &fe, &de, &pe);
            let mut k_eff = vec![vec![0.0; nf]; nf];
            for i in 0..nf {
                for j in 0..nf {
                    k_eff[i][j] = a0 * m_mat[i][j] + a1 * c_mat[i][j] + kt[i][j];
                }
            }
            let mut rhs: Vec<f64> = resid.iter().map(|v| -v).collect();
            let Some(dx) = gauss_solve(&mut k_eff, &mut rhs) else {
                solver.device_rate = None;
                return false;
            };
            if dx.iter().any(|v| !v.is_finite()) {
                solver.device_rate = None;
                return false;
            }
            for i in 0..nf {
                u_t[i] += dx[i];
            }
        }
        solver.device_rate = None;
        false
    }

    let mut iterations = 0usize;
    'samples: for step in 1..n_steps {
        // Adaptive sub-stepping over [t_{n-1}, t_n]; positions are
        // fractional sample indices so every excitation series
        // interpolates together.
        let mut queue: Vec<(f64, f64, f64, usize)> =
            vec![((step - 1) as f64, step as f64, opts.dt, 0)];
        while let Some((s0, s1, dt, depth)) = queue.first().copied() {
            queue.remove(0);
            let (f_exc, _) = exc_force(s1);
            let (u_save, v_save, a_save) = (u.clone(), vel.clone(), accel.clone());
            let ok = th_step(
                &mut solver,
                &m_mat,
                &c_mat,
                &massless,
                &mut u,
                &mut vel,
                &mut accel,
                &f_exc,
                dt,
                opts.gamma,
                opts.beta,
                opts.max_iterations,
                opts.tolerance,
                &mut iterations,
            );
            if ok {
                // 0.20b trapezoidal excitation+gravity work and
                // Rayleigh damping dissipation of this sub-step.
                let (f_exc0, _) = exc_force(s0);
                let mut dw = 0.0;
                for i in 0..nf {
                    dw +=
                        0.5 * (f_exc0[i] + f_exc[i] + 2.0 * solver.gravity[i]) * (u[i] - u_save[i]);
                }
                th_external_work += dw;
                let cv_save = matvec(&c_mat, &v_save);
                let cv_now = matvec(&c_mat, &vel);
                let p_save: f64 = v_save.iter().zip(&cv_save).map(|(a, b)| a * b).sum();
                let p_now: f64 = vel.iter().zip(&cv_now).map(|(a, b)| a * b).sum();
                th_damping_dissipated += 0.5 * (p_save + p_now) * dt;
                if depth > 0 {
                    result.substeps += 1;
                }
                continue;
            }
            u = u_save;
            vel = v_save;
            accel = a_save;
            if depth >= opts.max_substep_depth {
                result.failed = true;
                result.warnings.push(format!(
                    "nonlinear time history stopped at sample {step} (t = {:.6} s): Newton failed at minimum sub-step (partial)",
                    step as f64 * opts.dt
                ));
                break 'samples;
            }
            let sm = 0.5 * (s0 + s1);
            queue.insert(0, (sm, s1, dt / 2.0, depth + 1));
            queue.insert(0, (s0, sm, dt / 2.0, depth + 1));
        }
        let (_, ground) = exc_force(step as f64);
        record(
            &mut result,
            step as f64 * opts.dt,
            &u,
            &vel,
            &accel,
            &ground,
            exc.ground_vector(step),
        );
        record_nl_channels(
            &mut result,
            model,
            &solver,
            &hinge_aug,
            &free,
            &prescribed,
            &u,
            &vel,
            &accel,
            exc,
            step,
            exc.ground_vector(step),
            &infl,
            &m_full_sparse,
            &nl.gravity,
            opts.rayleigh,
            &opts.force_channels,
        );
        if history_stride > 0 && step % history_stride == 0 {
            capture_history(&solver, &u, &mut result, &mut fibre_prev);
            last_history_step = Some(step);
        }
    }
    // Always keep the final converged sample in the loops.
    if history_stride > 0
        && last_history_step != Some(result.times.len().saturating_sub(1))
        && !result.times.is_empty()
    {
        capture_history(&solver, &u, &mut result, &mut fibre_prev);
    }
    // Hinge backbone overlay, clipped to the observed range so a
    // small elastic loop is not flattened by the full backbone.
    for (series, h) in result.hinge_history.iter_mut().zip(&solver.hinges) {
        let bb = &h.assignment.backbone;
        let dmax = if series.peak_deform() > 0.0 {
            series.peak_deform() * 1.5
        } else {
            bb.theta_y
        };
        let mut xs = vec![
            -dmax,
            -bb.theta_u,
            -bb.theta_y,
            0.0,
            bb.theta_y,
            bb.theta_u,
            dmax,
        ];
        xs.retain(|x| x.abs() <= dmax);
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        xs.dedup();
        series.backbone = xs.iter().map(|&x| [x, bb.moment_tangent(x).0]).collect();
    }
    // Device backbone overlay, clipped to the observed range
    // (the equivalent backbone's plateau sits at ty + 100 m).
    for (series, d) in result.device_history.iter_mut().zip(&solver.devices) {
        if d.link.kind == DeviceKind::Bilinear {
            let bb = d.link.backbone();
            let dmax = series.peak_deform().max(bb.theta_y);
            let mut xs = vec![-dmax, -bb.theta_y, 0.0, bb.theta_y, dmax];
            xs.retain(|x| x.abs() <= dmax);
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            xs.dedup();
            series.backbone = xs.iter().map(|&x| [x, bb.moment_tangent(x).0]).collect();
        }
    }
    result.iterations_total = iterations;
    // 0.20b TH energy balance + P-M final-sample headline.
    {
        let (stored1, dissipated1) = solver.energy_snapshot(&u);
        result.energy = EnergyBalance::finish(
            th_external_work,
            (stored1 - th_stored0) + (th_kinetic(&vel) - th_kinetic0),
            (dissipated1 - th_dissipated0) + th_damping_dissipated,
            nl.energy_residual_threshold,
        );
        if result.energy.exceeded {
            result.warnings.push(format!(
                "nonlinear time history energy balance residual ratio {:.4} exceeds threshold {:.4} (external work {:.1} J, stored+kinetic+dissipated {:.1} J) — time step may be too coarse or a partial constitutive caliber is active; refine dt (partial)",
                result.energy.residual_ratio,
                result.energy.threshold,
                result.energy.external_work,
                result.energy.stored_delta + result.energy.dissipated_delta
            ));
        }
        let evals = solver.hinge_eval(&u);
        let mut floored = vec![false; solver.hinges.len()];
        update_pm_status(
            &mut result.pm_status,
            &solver,
            &evals,
            nl.pm_min_factor,
            &mut floored,
        );
        result.pm_status.floored_hinges = floored.iter().filter(|f| **f).count();
        if nl.pm_mode == PmMode::Check && result.pm_status.max_utilization > nl.pm_warn_ratio {
            let pm = result.pm_status;
            result.warnings.push(format!(
                "P-M interaction utilization {:.3} exceeds {:.3} at the final sample, hinge {} (member {} end {} axis {}, N = {:.1} kN, M = {:.1} kN·m) — uncoupled solve overstates capacity there; enable coupled mode (partial)",
                pm.max_utilization,
                nl.pm_warn_ratio,
                pm.hinge_index,
                pm.member,
                pm.end,
                pm.axis,
                pm.axial_force / 1000.0,
                pm.moment / 1000.0
            ));
        }
    }
    result.hinge_status = solver
        .hinge_eval(&u)
        .iter()
        .zip(&solver.hinges)
        .map(|(ev, h)| HingeStatus {
            member: h.assignment.member,
            end: h.assignment.end,
            axis: h.assignment.axis,
            theta: ev.theta,
            moment: ev.moment,
            state: if ev.theta.abs() >= h.assignment.backbone.theta_y || h.yielded {
                HingeState::Yielded
            } else {
                HingeState::Elastic
            },
            dissipated: h.state.dissipated,
            axial_force: ev.axial_force,
            pm_utilization: ev.pm_utilization,
            pm_factor: ev.pm_factor,
        })
        .collect();
    result.device_status = solver
        .device_eval(&u)
        .iter()
        .zip(&solver.devices)
        .map(|(ev, d)| DeviceStatus {
            deform: ev.deform,
            force: ev.force,
            peak_deform: d.peak_deform.max(ev.deform.abs()),
            peak_force: d.peak_force.max(ev.force.abs()),
            dissipated: d.state.dissipated + d.viscous_dissipated,
        })
        .collect();
    result.fibre_status = solver
        .fibre_eval(&u)
        .iter()
        .zip(&solver.fibres)
        .map(|(ev, f)| {
            let mut status = FibreStatus {
                member: f.assignment.member,
                ..Default::default()
            };
            for (sub, sev) in f.subs.iter().zip(&ev.subs) {
                for (ip, deform) in sev.section_deforms.iter().enumerate() {
                    let curv = deform[1].abs().max(deform[2].abs());
                    if curv >= status.max_curvature {
                        status.max_curvature = curv;
                        status.axial = sev.section_forces[ip][0];
                    }
                    status.max_moment = status
                        .max_moment
                        .max(sev.section_forces[ip][1].abs())
                        .max(sev.section_forces[ip][2].abs());
                    for (fi, fibre) in f.assignment.section.fibres.iter().enumerate() {
                        status.total_fibres += 1;
                        if sub.states[ip][fi].yielded(&fibre.material) {
                            status.yielded_fibres += 1;
                        }
                    }
                }
            }
            status
        })
        .collect();
    result.plastic_status = solver
        .plastic_eval(&u)
        .iter()
        .zip(&solver.plastics)
        .map(|(ev, pl)| pl.status(ev))
        .collect();
    result.dissipated_total = result
        .hinge_status
        .iter()
        .map(|h| h.dissipated)
        .sum::<f64>()
        + result
            .device_status
            .iter()
            .map(|d| d.dissipated)
            .sum::<f64>()
        + result
            .plastic_status
            .iter()
            .map(|pl| pl.dissipated)
            .sum::<f64>();
    result.final_state = NonlinearState {
        displacement: full(&u),
        lambda: 0.0,
        hinge_yielded: solver.hinges.iter().map(|h| h.yielded).collect(),
        hinge_theta: solver.hinge_eval(&u).iter().map(|e| e.theta).collect(),
        gap_active: solver.gap_eval(&u).iter().map(|e| e.active).collect(),
        hinge_hysteresis: solver.hinges.iter().map(|h| h.state).collect(),
        fibre_states: solver
            .fibres
            .iter()
            .map(|f| f.subs.iter().map(|sub| sub.states.clone()).collect())
            .collect(),
        device_hysteresis: solver.devices.iter().map(|d| d.state).collect(),
        fibre_internal_displacement: collect_fibre_internal(
            &u,
            &g2f,
            n_dof,
            solver.hinges.len(),
            &nl.fibres,
        ),
        plastic_states: solver.plastics.iter().map(|pl| pl.state).collect(),
    };
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame3d::{Dof3D, FrameSection3D};

    const E: f64 = 2.0e11;
    const I: f64 = 1.0e-4;
    const L: f64 = 3.0;

    fn section() -> FrameSection3D {
        FrameSection3D::new(E, E / 2.6, 0.01, I, I, 2.0 * I).unwrap()
    }

    /// Cantilever along +X, base fixed, tip free in ux/uz/ry only.
    /// Local y = global Z (ref [0,0,1]), so vertical bending is
    /// about local z (hinge axis 2).  Tip uz DOF = 8.
    fn cantilever() -> FrameModel3D {
        let mut model = FrameModel3D::new();
        model.add_node(0.0, 0.0, 0.0).unwrap();
        model.add_node(L, 0.0, 0.0).unwrap();
        model.add_member(0, 1, section(), [0.0, 0.0, 1.0]).unwrap();
        model.fix_node(0).unwrap();
        for dof in [Dof3D::Uy, Dof3D::Rx, Dof3D::Rz] {
            model.fix_dof(1, dof, 0.0).unwrap();
        }
        model
    }

    fn tip_pattern(model: &FrameModel3D, comp: usize, value: f64) -> Vec<f64> {
        let mut p = vec![0.0; model.n_dof()];
        p[6 + comp] = value;
        p
    }

    #[test]
    fn backbone_points_and_validation() {
        let bb = HingeBackbone {
            my: 100.0,
            mu: 120.0,
            theta_y: 0.01,
            theta_u: 0.03,
            residual_ratio: 0.5,
        };
        bb.validate().unwrap();
        assert!((bb.elastic_stiffness() - 10_000.0).abs() < 1e-9);
        assert!((bb.hardening() - 1_000.0).abs() < 1e-9);
        assert!((bb.theta_r() - 0.05).abs() < 1e-12);
        let cases = [
            (0.005, 50.0, 10_000.0),
            (0.01, 100.0, 10_000.0),
            (0.02, 110.0, 1_000.0),
            (0.03, 120.0, 1_000.0),
            (0.04, 90.0, -3_000.0), // softening to 0.5·mu at theta_r
            (0.049, 63.0, -3_000.0),
            (0.08, 60.0, 1.0e-3), // residual plateau, regularised
            (-0.02, -110.0, 1_000.0),
            (-0.04, -90.0, -3_000.0),
        ];
        for (theta, moment, kt) in cases {
            let (m, k) = bb.moment_tangent(theta);
            assert!(
                (m - moment).abs() < 1e-9,
                "theta {theta}: moment {m} vs {moment}"
            );
            assert!((k - kt).abs() < 1e-9, "theta {theta}: tangent {k} vs {kt}");
        }
        // Perfectly plastic default: no drop past theta_u.
        let pp = HingeBackbone::new(100.0, 100.0, 0.01, 0.03);
        assert_eq!(pp.residual_ratio, 1.0);
        let (m, k) = pp.moment_tangent(0.2);
        assert!((m - 100.0).abs() < 1e-12 && (k - 1.0e-3).abs() < 1e-12);
        for bad in [
            HingeBackbone { my: 0.0, ..bb },
            HingeBackbone { mu: 90.0, ..bb },
            HingeBackbone { theta_y: 0.0, ..bb },
            HingeBackbone {
                theta_u: 0.005,
                ..bb
            },
            HingeBackbone {
                residual_ratio: 1.5,
                ..bb
            },
            HingeBackbone {
                residual_ratio: -0.1,
                ..bb
            },
        ] {
            assert!(bad.validate().is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn cantilever_hinge_collapse_lambda() {
        // Base hinge, perfectly plastic M_p: collapse P = M_p / L.
        let model = cantilever();
        let mp = 9.0e4;
        let opts = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: -0.12,
            steps: 40,
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: HingeBackbone::new(mp, mp, 0.002, 0.02),
                axial_yield_stress: 0.0,
            }],
            ..Default::default()
        };
        let r = nonlinear_frame(&model, &opts).unwrap();
        assert!(!r.mechanism, "warnings {:?}", r.warnings);
        assert!((r.final_disp + 0.12).abs() < 1e-9, "final {}", r.final_disp);
        let peak = r.curve.iter().map(|p| p[1]).fold(0.0, f64::max);
        let collapse = mp / L;
        assert!(
            (peak - collapse).abs() < 0.03 * collapse,
            "peak lambda {peak} vs M_p/L {collapse}"
        );
        assert!(
            (r.final_lambda - collapse).abs() < 0.03 * collapse,
            "plateau lambda {} vs {collapse}",
            r.final_lambda
        );
        let h = r.hinge_status[0];
        assert_eq!(h.state, HingeState::Ultimate, "theta {}", h.theta);
        assert!(
            (h.moment.abs() - mp).abs() < 0.01 * mp,
            "moment {}",
            h.moment
        );
        assert!(r.final_state.hinge_yielded[0]);
    }

    #[test]
    fn arc_length_traces_snap_back() {
        // Softening base hinge: tip disp = elastic P·L^3/(3EI) +
        // theta·L; the strength drop is steep enough that the total
        // disp decreases while theta grows (snap-back), which
        // displacement control cannot follow but arc-length can.
        // Peak P = mu/L, residual P = 0.2·mu/L.
        let model = cantilever();
        let mu = 1.0e5;
        let opts = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: -0.06,
            steps: 150,
            control: ControlMode::ArcLength,
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: HingeBackbone {
                    my: mu,
                    mu,
                    theta_y: 0.001,
                    theta_u: 0.002,
                    residual_ratio: 0.2,
                },
                axial_yield_stress: 0.0,
            }],
            ..Default::default()
        };
        let r = nonlinear_frame(&model, &opts).unwrap();
        assert!(!r.mechanism, "warnings {:?}", r.warnings);
        let (peak_idx, peak) = r
            .curve
            .iter()
            .enumerate()
            .max_by(|a, b| a.1[1].partial_cmp(&b.1[1]).unwrap())
            .map(|(i, p)| (i, p[1]))
            .unwrap();
        let collapse = mu / L;
        assert!(
            (peak - collapse).abs() < 0.1 * collapse,
            "peak lambda {peak} vs mu/L {collapse}"
        );
        // After the peak lambda falls well below it...
        let after_min_lambda = r.curve[peak_idx..]
            .iter()
            .map(|p| p[1])
            .fold(f64::INFINITY, f64::min);
        assert!(
            after_min_lambda < 0.5 * peak,
            "lambda after peak {after_min_lambda} vs peak {peak}"
        );
        // ...and the control displacement snaps back (moves back
        // toward zero) after the peak before growing again.
        let disp_at_peak = r.curve[peak_idx][0];
        let max_disp_after = r.curve[peak_idx..]
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            max_disp_after > disp_at_peak + 0.002,
            "no snap-back: disp at peak {disp_at_peak}, max after {max_disp_after}"
        );
        assert_eq!(r.hinge_status[0].state, HingeState::Residual);
    }

    #[test]
    fn gap_support_contact_hand_check() {
        // Tip gap support (compression-only): closure = -u_tip,z.
        // Beam tip stiffness k_b = 3EI/L^3; gap k_g, opening g.
        let model = cantilever();
        let kb = 3.0 * E * I / (L * L * L);
        let kg = 1.0e7;
        let gap = 0.01;
        let link = GapLink {
            node_i: 1,
            node_j: 0,
            direction: [0.0, 0.0, 1.0],
            stiffness: kg,
            gap,
            kind: GapKind::CompressionOnly,
            friction_mu: 0.0,
        };
        // Below contact: P = 1e4, disp = P/k_b = 0.0045 < gap.
        let opts = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_lambda: 1.0e4,
            steps: 5,
            control: ControlMode::Load,
            gaps: vec![link],
            ..Default::default()
        };
        let r = nonlinear_frame(&model, &opts).unwrap();
        assert!(!r.mechanism);
        assert!(
            (r.final_disp + 1.0e4 / kb).abs() < 1e-9,
            "disp {}",
            r.final_disp
        );
        assert!(!r.gap_status[0].active && r.gap_status[0].force == 0.0);
        assert_eq!(r.gap_switches, 0);
        // After contact: P = 1e5,
        // delta = (P + k_g·g)/(k_b + k_g), F_gap = k_g·(delta - g).
        let opts = NonlinearOptions {
            target_lambda: 1.0e5,
            steps: 20,
            ..opts
        };
        let r = nonlinear_frame(&model, &opts).unwrap();
        let delta = (1.0e5 + kg * gap) / (kb + kg);
        assert!(!r.mechanism, "warnings {:?}", r.warnings);
        assert!(
            (r.final_disp + delta).abs() < 1e-6 * delta,
            "disp {} vs hand {}",
            r.final_disp,
            -delta
        );
        assert!(r.gap_status[0].active);
        let f_gap = kg * (delta - gap);
        assert!(
            (r.gap_status[0].force - f_gap).abs() < 1e-6 * f_gap,
            "gap force {} vs hand {f_gap}",
            r.gap_status[0].force
        );
        assert!((r.gap_status[0].closure - delta).abs() < 1e-9);
        assert!(r.gap_switches >= 1, "contact switch must be counted");
        // Deflection is reduced versus the unsupported cantilever.
        assert!(delta < 1.0e5 / kb);
    }

    #[test]
    fn tension_only_gap_hand_check() {
        // Slack tie at the tip resisting upward motion: extension
        // = u_tip,z with direction +Z (closure = -u_tip,z).
        let model = cantilever();
        let kb = 3.0 * E * I / (L * L * L);
        let kg = 1.0e7;
        let gap = 0.01;
        let opts = NonlinearOptions {
            pattern: tip_pattern(&model, 2, 1.0),
            control_dof: 8,
            target_lambda: 1.0e5,
            steps: 20,
            control: ControlMode::Load,
            gaps: vec![GapLink {
                node_i: 1,
                node_j: 0,
                direction: [0.0, 0.0, 1.0],
                stiffness: kg,
                gap,
                kind: GapKind::TensionOnly,
                friction_mu: 0.0,
            }],
            ..Default::default()
        };
        let r = nonlinear_frame(&model, &opts).unwrap();
        let delta = (1.0e5 + kg * gap) / (kb + kg);
        assert!(!r.mechanism, "warnings {:?}", r.warnings);
        assert!(
            (r.final_disp - delta).abs() < 1e-6 * delta,
            "disp {}",
            r.final_disp
        );
        assert!(r.gap_status[0].active);
        assert!((r.gap_status[0].closure + delta).abs() < 1e-9);
        assert!((r.gap_status[0].force - kg * (delta - gap)).abs() < 1.0);
    }

    #[test]
    fn gap_friction_uncapped_and_capped() {
        // Guided tip (rotations fixed): transverse stiffness
        // 12EI/L^3 in both uy and uz.  Vertical gap support with
        // friction mu: tangential spring k_t = mu·k_g, cap mu·F.
        let mut model = FrameModel3D::new();
        model.add_node(0.0, 0.0, 0.0).unwrap();
        model.add_node(L, 0.0, 0.0).unwrap();
        model.add_member(0, 1, section(), [0.0, 0.0, 1.0]).unwrap();
        model.fix_node(0).unwrap();
        for dof in [Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
            model.fix_dof(1, dof, 0.0).unwrap();
        }
        let kt_beam = 12.0 * E * I / (L * L * L);
        let kg = 1.0e7;
        let mu = 0.3;
        let pz = 1.0e5;
        // Vertical: delta_z = P_z/(k_beam + k_g), F = k_g·delta_z.
        let delta_z = pz / (kt_beam + kg);
        let f_axial = kg * delta_z;
        let cap = mu * f_axial;
        let link = GapLink {
            node_i: 1,
            node_j: 0,
            direction: [0.0, 0.0, 1.0],
            stiffness: kg,
            gap: 0.0,
            kind: GapKind::CompressionOnly,
            friction_mu: mu,
        };
        let run = |py: f64| {
            let mut pattern = vec![0.0; model.n_dof()];
            pattern[7] = py; // tip uy
            pattern[8] = -pz; // tip uz
            nonlinear_frame(
                &model,
                &NonlinearOptions {
                    pattern,
                    control_dof: 8,
                    target_lambda: 1.0,
                    steps: 10,
                    control: ControlMode::Load,
                    gaps: vec![link],
                    ..Default::default()
                },
            )
            .unwrap()
        };
        // Uncapped: P_y = 1e4, delta_y = P_y/(k_beam + mu·k_g).
        let r = run(1.0e4);
        assert!(!r.mechanism, "warnings {:?}", r.warnings);
        let delta_y = 1.0e4 / (kt_beam + mu * kg);
        let uy = r.displacements.last().unwrap()[7];
        assert!(
            (uy - delta_y).abs() < 1e-6 * delta_y,
            "uy {uy} vs {delta_y}"
        );
        assert!((r.final_disp + delta_z).abs() < 1e-9);
        let f_fric = mu * kg * delta_y;
        assert!(f_fric < cap);
        assert!(
            (r.gap_status[0].friction_force - f_fric).abs() < 1e-6 * f_fric,
            "friction {} vs hand {f_fric}",
            r.gap_status[0].friction_force
        );
        // Capped: P_y = 1e5, friction = cap,
        // delta_y = (P_y - cap)/k_beam.
        let r = run(1.0e5);
        assert!(!r.mechanism, "warnings {:?}", r.warnings);
        let uy = r.displacements.last().unwrap()[7];
        let delta_y = (1.0e5 - cap) / kt_beam;
        assert!(
            (uy - delta_y).abs() < 1e-6 * delta_y,
            "uy {uy} vs {delta_y}"
        );
        assert!(
            (r.gap_status[0].friction_force - cap).abs() < 1e-6 * cap,
            "friction {} vs cap {cap}",
            r.gap_status[0].friction_force
        );
        assert!((r.gap_status[0].force - f_axial).abs() < 1e-6 * f_axial);
    }

    #[test]
    fn stage_carry_over_keeps_yielded_hinge() {
        let model = cantilever();
        let mp = 9.0e4;
        let base = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            steps: 20,
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: HingeBackbone::new(mp, mp, 0.002, 0.02),
                axial_yield_stress: 0.0,
            }],
            ..Default::default()
        };
        let stage1 = NonlinearOptions {
            target_disp: -0.03,
            ..base.clone()
        };
        let stage2 = NonlinearOptions {
            target_disp: -0.09,
            ..base
        };
        let results = nonlinear_stages(&model, &[stage1, stage2]).unwrap();
        assert_eq!(results.len(), 2);
        let (r1, r2) = (&results[0], &results[1]);
        assert!(!r1.mechanism && !r2.mechanism);
        assert!((r1.final_disp + 0.03).abs() < 1e-9);
        assert!(
            r1.final_state.hinge_yielded[0],
            "hinge must yield in stage 1"
        );
        // Stage 2 starts exactly where stage 1 ended (displacement
        // and lambda continuous), hinge stays yielded, plateau load.
        assert!((r2.curve[0][0] - r1.final_disp).abs() < 1e-12);
        assert!((r2.curve[0][1] - r1.final_lambda).abs() < 1e-9);
        assert!((r2.final_disp + 0.09).abs() < 1e-9);
        assert!(matches!(
            r2.hinge_status[0].state,
            HingeState::Yielded | HingeState::Ultimate | HingeState::Residual
        ));
        let collapse = mp / L;
        assert!(
            (r2.final_lambda - collapse).abs() < 0.03 * collapse,
            "stage-2 lambda {} vs {collapse}",
            r2.final_lambda
        );
        // Restarting manually from the carried state reproduces it.
        let restart = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: -0.09,
            steps: 20,
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: HingeBackbone::new(mp, mp, 0.002, 0.02),
                axial_yield_stress: 0.0,
            }],
            initial_state: Some(r1.final_state.clone()),
            ..Default::default()
        };
        let r3 = nonlinear_frame(&model, &restart).unwrap();
        assert!((r3.final_lambda - r2.final_lambda).abs() < 1e-6 * collapse);
        assert!((r3.hinge_status[0].theta - r2.hinge_status[0].theta).abs() < 1e-9);
    }

    #[test]
    fn invalid_options_rejected() {
        let model = cantilever();
        let ok = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            ..Default::default()
        };
        assert!(nonlinear_frame(&model, &ok).is_ok());
        let mut bad = ok.clone();
        bad.pattern = vec![0.0; model.n_dof()];
        assert!(nonlinear_frame(&model, &bad).is_err());
        let mut bad = ok.clone();
        bad.control_dof = 0; // restrained
        assert!(nonlinear_frame(&model, &bad).is_err());
        let mut bad = ok.clone();
        bad.hinges = vec![HingeAssignment {
            member: 0,
            end: 0,
            axis: 3,
            backbone: HingeBackbone::default(),
            axial_yield_stress: 0.0,
        }];
        assert!(nonlinear_frame(&model, &bad).is_err());
        let mut bad = ok.clone();
        bad.gaps = vec![GapLink {
            node_i: 1,
            node_j: 1,
            ..Default::default()
        }];
        assert!(nonlinear_frame(&model, &bad).is_err());
        assert!(nonlinear_stages(&model, &[]).is_err());
    }
    // ---- F2: fibre elements + hysteresis in the solver ----

    fn steel_rect_fibre() -> super::super::fibre::FibreSection {
        // Solid steel rectangle depth(y)=0.4 width(z)=0.2 via box
        // generator with thick walls is not solid; build directly.
        let steel = super::super::fibre::SteelParams {
            fy: 355.0e6,
            hardening_ratio: 0.0,
            ..Default::default()
        };
        let mut fibres = Vec::new();
        let (ny, nz) = (40usize, 4usize);
        for i in 0..ny {
            for j in 0..nz {
                fibres.push(super::super::fibre::Fibre {
                    y: -0.2 + 0.4 * (i as f64 + 0.5) / ny as f64,
                    z: -0.1 + 0.2 * (j as f64 + 0.5) / nz as f64,
                    area: 0.4 * 0.2 / (ny * nz) as f64,
                    material: super::super::fibre::FibreMaterial::Steel(steel),
                });
            }
        }
        super::super::fibre::FibreSection { fibres }
    }

    #[test]
    fn fibre_cantilever_yield_benchmark() {
        // Cantilever L=3, steel rect 0.2(z) x 0.4(y): Iz = 0.2*0.4^3/12,
        // M_y = fy*Iz/0.2, P_y = M_y/L, delta_y = P_y L^3/(3 E Iz).
        // Member elastic section deliberately different (I=1e-4):
        // the fibre section must govern.
        let model = cantilever();
        let (fy, e) = (355.0e6, 200.0e9);
        let iz = 0.2 * 0.4f64.powi(3) / 12.0;
        let m_y = fy * iz / 0.2;
        let p_y = m_y / L;
        let d_y = p_y * L.powi(3) / (3.0 * e * iz);
        let opts = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: -3.0 * d_y,
            steps: 60,
            fibres: vec![FibreAssignment {
                member: 0,
                section: steel_rect_fibre(),
                ip_count: 5,
                sub_elements: 8,
            }],
            ..Default::default()
        };
        let r = nonlinear_frame(&model, &opts).unwrap();
        assert!(!r.mechanism, "warnings {:?}", r.warnings);
        // Curve: lambda = tip load (N).  Find load at delta_y by
        // interpolation and compare with P_y; final load should be
        // between P_y and P_p = 1.5 P_y (rectangular shape factor),
        // approaching P_p.
        let load_at = |disp: f64| -> f64 {
            for w in r.curve.windows(2) {
                if (w[0][0] - disp) * (w[1][0] - disp) <= 0.0 && w[1][0] != w[0][0] {
                    let t = (disp - w[0][0]) / (w[1][0] - w[0][0]);
                    return w[0][1] + t * (w[1][1] - w[0][1]);
                }
            }
            r.curve.last().unwrap()[1]
        };
        let p_at_dy = load_at(-d_y);
        let p_final = r.final_lambda;
        eprintln!(
            "fibre cantilever: P_y={:.1} kN delta_y={:.4} m, P(delta_y)={:.1} kN, P(3 delta_y)={:.1} kN (P_p={:.1})",
            p_y / 1000.0,
            d_y,
            p_at_dy / 1000.0,
            p_final / 1000.0,
            1.5 * p_y / 1000.0
        );
        assert!(
            (p_at_dy - p_y).abs() / p_y < 0.03,
            "P at delta_y {p_at_dy} vs P_y {p_y}"
        );
        // Displacement-based element residual overstrength: with 8
        // sub-elements P(3dy) sits ~3% above P_p (partial; more
        // sub-elements converge toward P_p from above).
        assert!(
            p_final > 1.25 * p_y && p_final < 1.58 * p_y,
            "P(3dy) {p_final} vs P_y {p_y}"
        );
        assert_eq!(r.fibre_status.len(), 1);
        assert!(r.fibre_status[0].yielded_fibres > 0);
        assert!(r.fibre_status[0].max_moment > m_y);
    }

    #[test]
    fn fibre_rc_cantilever_capacity() {
        // RC section from the M-phi benchmark as a cantilever:
        // peak tip load ~ M_peak / L within 10% (displacement-based
        // element spreads plasticity, partial).
        let model = cantilever();
        let g = super::super::fibre::FibreGeometry {
            grid_y: 30,
            grid_z: 4,
            ..Default::default()
        };
        let steel = super::super::fibre::SteelParams {
            hardening_ratio: 0.0,
            ..Default::default()
        };
        let sec = super::super::fibre::generate_section(
            &g,
            super::super::fibre::ConcreteParams::default(),
            steel,
        )
        .unwrap();
        let m_peak = super::super::fibre::moment_curvature(&sec, 2, 0.0, 0.06, 200)
            .unwrap()
            .peak_point
            .unwrap()[1];
        let opts = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: -0.06,
            steps: 90,
            fibres: vec![FibreAssignment {
                member: 0,
                section: sec,
                ip_count: 5,
                sub_elements: 8,
            }],
            ..Default::default()
        };
        let r = nonlinear_frame(&model, &opts).unwrap();
        let p_peak = r.curve.iter().map(|p| p[1]).fold(0.0, f64::max);
        eprintln!(
            "RC fibre cantilever: M_peak={:.1} kNm, P_peak={:.1} kN vs M/L={:.1} kN, mechanism={}",
            m_peak / 1000.0,
            p_peak / 1000.0,
            m_peak / L / 1000.0,
            r.mechanism
        );
        assert!(
            (p_peak - m_peak / L).abs() / (m_peak / L) < 0.10,
            "P_peak {p_peak} vs M_peak/L {}",
            m_peak / L
        );
    }

    #[test]
    fn hysteresis_cyclic_stages_dissipate() {
        // Base hinge with Clough hysteresis, displacement cycled
        // +A -> -A -> +A through stage carry-over: dissipated
        // energy > 0 and the reload peak is below the first peak
        // backbone value at the same displacement (degrading).
        let model = cantilever();
        let bb = HingeBackbone::new(9.0e4, 9.9e4, 0.005, 0.02);
        let mk = |target: f64| NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: target,
            steps: 40,
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: bb,
                axial_yield_stress: 0.0,
            }],
            hysteresis: super::super::fibre::HysteresisParams {
                model: super::super::fibre::HysteresisModel::Clough,
                ..Default::default()
            },
            ..Default::default()
        };
        let results = nonlinear_stages(&model, &[mk(-0.06), mk(0.06), mk(-0.06)]).unwrap();
        let diss: Vec<f64> = results
            .iter()
            .map(|r| r.hinge_status[0].dissipated)
            .collect();
        eprintln!("cyclic hinge dissipated per stage: {diss:?}");
        assert!(diss[2] > diss[1] && diss[1] > diss[0] && diss[0] >= 0.0);
        assert!(diss[2] > 100.0, "dissipated {}", diss[2]);
        // Backbone law dissipates nothing on the same protocol.
        let mk_bb = |target: f64| {
            let mut o = mk(target);
            o.hysteresis = super::super::fibre::HysteresisParams::default();
            o
        };
        let results = nonlinear_stages(&model, &[mk_bb(-0.06), mk_bb(0.06)]).unwrap();
        assert_eq!(results[1].hinge_status[0].dissipated, 0.0);
    }

    #[test]
    fn fibre_validation_errors() {
        let model = cantilever();
        let base = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            ..Default::default()
        };
        let mut bad = base.clone();
        bad.fibres = vec![FibreAssignment {
            member: 0,
            section: steel_rect_fibre(),
            ip_count: 1,
            sub_elements: 8,
        }];
        assert!(nonlinear_frame(&model, &bad).is_err());
        let mut bad = base.clone();
        bad.fibres = vec![FibreAssignment {
            member: 0,
            section: steel_rect_fibre(),
            ip_count: 5,
            sub_elements: 8,
        }];
        bad.hinges = vec![HingeAssignment {
            member: 0,
            end: 0,
            axis: 2,
            backbone: HingeBackbone::default(),
            axial_yield_stress: 0.0,
        }];
        assert!(nonlinear_frame(&model, &bad).is_err());
        let mut bad = base.clone();
        bad.hysteresis.alpha = 5.0;
        assert!(nonlinear_frame(&model, &bad).is_err());
    }
    fn th_mass(m: f64) -> super::super::MassInput {
        super::super::MassInput {
            density_mass_factor: 1.0,
            member_line_mass: Vec::new(),
            consistent: false,
            directions: [true; 3],
            nodal: vec![(1, [m, m, m, 0.0, 0.0, 0.0])],
        }
    }

    #[test]
    fn nonlinear_th_elastic_matches_linear_direct() {
        let model = cantilever();
        let mass = th_mass(1000.0);
        let dt = 0.005;
        let accel: Vec<f64> = (0..400)
            .map(|i| 2.0 * (2.0 * std::f64::consts::PI * 1.5 * i as f64 * dt).sin())
            .collect();
        let exc = super::super::ThExcitation::ground([0.0, 0.0, 1.0], accel);
        let lin = super::super::time_history_direct(
            &model,
            &mass,
            &exc,
            &super::super::TimeHistoryOptions {
                dt,
                ..Default::default()
            },
        )
        .unwrap();
        let nl = nonlinear_time_history(
            &model,
            &mass,
            &exc,
            &NonlinearOptions::default(),
            &NonlinearThOptions {
                dt,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!nl.failed);
        assert_eq!(nl.disp.len(), lin.disp.len());
        let mut max_diff = 0.0f64;
        for (a, b) in nl.disp.iter().zip(&lin.disp) {
            for (x, y) in a.iter().zip(b) {
                max_diff = max_diff.max((x - y).abs());
            }
        }
        assert!(
            max_diff < 1.0e-6 * lin.peak_disp.max(1.0e-9) + 1.0e-12,
            "elastic nonlinear TH vs linear: max diff {max_diff}, peak {}",
            lin.peak_disp
        );
    }

    /// X4c: nonlinear TH, lumped-mass cantilever under a
    /// constant tip moment from t = 0 — same massless-rotation
    /// caliber as the direct integrator: a0 = 0 on the
    /// massless row, all accelerations bounded at the
    /// physical scale (omega ~= 47 rad/s, static uz = 0.045 m,
    /// |a| ~ omega^2 * static ~= 1e2; bound is 10x), peak
    /// displacement twice static (undamped step), matching
    /// the linear direct run.
    #[test]
    fn nonlinear_th_massless_dof_initial_acceleration_is_zero() {
        let model = cantilever();
        let mass = th_mass(1000.0);
        let (dt, n) = (0.001, 400);
        let moment = 2.0e5;
        let mut pattern = vec![0.0; model.n_dof()];
        pattern[6 + 4] = moment; // tip Ry moment
        let exc = super::super::ThExcitation::force(pattern, vec![1.0; n]);
        let r = nonlinear_time_history(
            &model,
            &mass,
            &exc,
            &NonlinearOptions::default(),
            &NonlinearThOptions {
                dt,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!r.failed);
        assert_eq!(r.accel[0][6 + 4], 0.0, "massless a0 must be zero");
        let a_max = r
            .accel
            .iter()
            .flatten()
            .map(|v| v.abs())
            .fold(0.0, f64::max);
        assert!(a_max < 1000.0, "accelerations bounded: {a_max}");
        assert!(
            r.warnings.iter().any(|w| w.contains("massless")),
            "massless caliber must be warned: {:?}",
            r.warnings
        );
        let uz_static = moment * L * L / (2.0 * E * I);
        let uz_peak = r.disp.iter().map(|u| u[8].abs()).fold(0.0, f64::max);
        assert!(
            uz_peak > 1.5 * uz_static && uz_peak < 2.05 * uz_static,
            "uz peak {uz_peak} vs static {uz_static}"
        );
        let lin = super::super::time_history_direct(
            &model,
            &mass,
            &exc,
            &super::super::TimeHistoryOptions {
                dt,
                ..Default::default()
            },
        )
        .unwrap();
        let uz_lin = lin.disp.iter().map(|u| u[8].abs()).fold(0.0, f64::max);
        assert!(
            (uz_peak - uz_lin).abs() < 0.02 * uz_lin,
            "nonlinear uz peak {uz_peak} vs linear {uz_lin}"
        );
    }

    /// TH2a benchmark (pitfall 3): a yielded hinge member records
    /// its true internal-force state — the end-moment channel is
    /// capped by the hinge backbone (elastic `k·u` recovery would
    /// far exceed it) — reactions reconcile with base shear, and
    /// a general-link channel is explicitly unavailable.
    #[test]
    fn th2a_nonlinear_yielded_member_true_force() {
        let model = cantilever();
        let mass = th_mass(1000.0);
        let dt = 0.002;
        let n = 1000;
        let mut pattern = vec![0.0; model.n_dof()];
        pattern[8] = 50_000.0; // tip Uz force
        let scale: Vec<f64> = (0..n).map(|i| (i as f64 * dt / 0.2).min(1.0)).collect();
        let exc = super::super::ThExcitation {
            ground: None,
            forces: vec![super::super::ThForcePattern::new(pattern, scale.clone())],
        };
        let backbone = HingeBackbone {
            my: 20_000.0,
            mu: 22_000.0,
            theta_y: 0.002,
            theta_u: 0.05,
            residual_ratio: 0.8,
        };
        let nl = NonlinearOptions {
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                // Local y = global Z: vertical bending about local z.
                axis: 2,
                backbone,
                axial_yield_stress: 0.0,
            }],
            ..Default::default()
        };
        let spec = |id: u32, kind: super::super::ForceChannelKind| super::super::ForceChannelSpec {
            id,
            key: format!("{id}"),
            kind,
        };
        let opts = NonlinearThOptions {
            dt,
            force_channels: vec![
                spec(
                    1,
                    super::super::ForceChannelKind::Member {
                        member: 0,
                        end: 0,
                        comp: 5,
                    },
                ),
                spec(
                    2,
                    super::super::ForceChannelKind::Reaction { node: 0, comp: 2 },
                ),
                spec(
                    3,
                    super::super::ForceChannelKind::Reaction { node: 1, comp: 2 },
                ),
                spec(4, super::super::ForceChannelKind::Link { link: 0, comp: 0 }),
            ],
            ..Default::default()
        };
        let r = nonlinear_time_history(&model, &mass, &exc, &nl, &opts).unwrap();
        assert!(!r.failed);
        assert_eq!(r.hinge_status[0].state, HingeState::Yielded);
        let moment = &r.force_channels[0].series;
        assert_eq!(moment.len(), r.times.len());
        let peak = moment.iter().map(|v| v.abs()).fold(0.0, f64::max);
        assert!(
            peak > 0.9 * backbone.my && peak < 1.05 * backbone.mu,
            "yielded end moment peak {peak} must sit on the backbone (my {}, mu {})",
            backbone.my,
            backbone.mu
        );
        // Reaction reconciliation (no damping): ΣRz = base shear
        // − applied tip force at the same instant.
        let (r0, r1) = (&r.force_channels[1].series, &r.force_channels[2].series);
        let scale_bs = r.base_shear.iter().map(|b| b[2].abs()).fold(0.0, f64::max);
        for i in 0..r.times.len() {
            let expect = r.base_shear[i][2] - 50_000.0 * scale[i];
            assert!(
                (r0[i] + r1[i] - expect).abs() < 0.02 * scale_bs.max(1.0),
                "step {i}: ΣRz {} vs {expect}",
                r0[i] + r1[i]
            );
        }
        assert!(r.force_channels[3].unavailable.is_some());
        assert!(r.force_channels[3].series.is_empty());
    }

    #[test]
    fn nonlinear_th_bilinear_device_dissipates_and_caps_force() {
        // Cantilever tip with a bilinear device to ground (vertical):
        // free vibration from 0.05 m must decay and dissipate, peak
        // device force near Qd + k2*D.
        let model = cantilever();
        let mass = th_mass(5000.0);
        let device = DeviceLink {
            node_i: 0,
            node_j: 1,
            direction: [0.0, 0.0, 1.0],
            kind: DeviceKind::Bilinear,
            k1: 11.0e6,
            k2: 1.0e6,
            qd: 100.0e3,
            dy: 0.01,
            ..Default::default()
        };
        let nl_opts = NonlinearOptions {
            devices: vec![device],
            ..Default::default()
        };
        let mut initial = vec![0.0; model.n_dof()];
        initial[8] = 0.05;
        let exc = super::super::ThExcitation::ground([0.0, 0.0, 1.0], vec![0.0; 2000]);
        let r = nonlinear_time_history(
            &model,
            &mass,
            &exc,
            &nl_opts,
            &NonlinearThOptions {
                dt: 0.002,
                initial_disp: initial,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!r.failed, "warnings {:?}", r.warnings);
        let d = r.device_status[0];
        assert!(d.dissipated > 1000.0, "dissipated {}", d.dissipated);
        assert!(
            d.peak_force < 100.0e3 + 1.0e6 * 0.06,
            "peak force {}",
            d.peak_force
        );
        let late_peak = r.disp[1500..]
            .iter()
            .map(|u| u[8].abs())
            .fold(0.0, f64::max);
        assert!(late_peak < 0.02, "late amplitude {late_peak} did not decay");
    }

    #[test]
    fn nonlinear_th_viscous_damper_decays_faster() {
        let model = cantilever();
        let mass = th_mass(5000.0);
        let run = |with_damper: bool| {
            let devices = if with_damper {
                vec![DeviceLink {
                    node_i: 0,
                    node_j: 1,
                    direction: [0.0, 0.0, 1.0],
                    kind: DeviceKind::Viscous,
                    c_damp: 300.0e3,
                    alpha_exp: 1.0,
                    ..Default::default()
                }]
            } else {
                Vec::new()
            };
            let mut initial = vec![0.0; model.n_dof()];
            initial[8] = 0.05;
            nonlinear_time_history(
                &model,
                &mass,
                &super::super::ThExcitation::ground([0.0, 0.0, 1.0], vec![0.0; 1000]),
                &NonlinearOptions {
                    devices,
                    ..Default::default()
                },
                &NonlinearThOptions {
                    dt: 0.002,
                    initial_disp: initial,
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let plain = run(false);
        let damped = run(true);
        let late =
            |r: &NonlinearThResult| r.disp[700..].iter().map(|u| u[8].abs()).fold(0.0, f64::max);
        assert!(late(&damped) < 0.5 * late(&plain));
        assert!(damped.device_status[0].dissipated > 0.0);
    }

    #[test]
    fn nonlinear_th_fibre_ground_motion_runs() {
        let model = cantilever();
        let mass = th_mass(2000.0);
        let dt = 0.005;
        let accel: Vec<f64> = (0..600)
            .map(|i| {
                let t = i as f64 * dt;
                3.0 * (2.0 * std::f64::consts::PI * 2.0 * t).sin() * (-t / 1.5).exp()
            })
            .collect();
        let nl_opts = NonlinearOptions {
            fibres: vec![FibreAssignment {
                member: 0,
                section: steel_rect_fibre(),
                ip_count: 5,
                sub_elements: 4,
            }],
            ..Default::default()
        };
        let r = nonlinear_time_history(
            &model,
            &mass,
            &super::super::ThExcitation::ground([0.0, 0.0, 1.0], accel),
            &nl_opts,
            &NonlinearThOptions {
                dt,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!r.failed, "warnings {:?}", r.warnings);
        assert!(r.peak_disp > 0.0 && r.peak_disp.is_finite());
        assert!(r.disp.iter().flatten().all(|v| v.is_finite()));
    }

    /// TH1a pitfall 1 regression: a dynamic force on a slave
    /// (dependent) DOF must reach the master through C^T in the
    /// nonlinear time history.  The old `restrict(pattern)` branch
    /// truncated it away (slave prescribed here, so the force
    /// vanished entirely and the response was identically zero).
    #[test]
    fn nonlinear_th_slave_force_carried_by_transpose() {
        let mut model = cantilever();
        model.add_node(L, 0.0, 0.0).unwrap(); // node 2: slave
        model.fix_node(2).unwrap();
        model
            .add_linear_constraint(super::super::LinearConstraint3D {
                slave_node: 2,
                slave_dof: 2, // uz
                terms: vec![(1, 2, 1.0)],
            })
            .unwrap();
        let mass = th_mass(1000.0);
        let n = 400;
        let run = |dof: usize| {
            let mut pattern = vec![0.0; model.n_dof()];
            pattern[dof] = 1.0e5;
            nonlinear_time_history(
                &model,
                &mass,
                &super::super::ThExcitation::force(pattern, vec![1.0; n]),
                &NonlinearOptions::default(),
                &NonlinearThOptions {
                    dt: 0.002,
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let slave = run(6 * 2 + 2);
        let master = run(6 + 2);
        assert!(!slave.failed, "warnings {:?}", slave.warnings);
        assert!(
            slave.peak_disp > 1.0e-4,
            "slave force dropped: peak {}",
            slave.peak_disp
        );
        for i in 0..n {
            assert!(
                (slave.disp[i][8] - master.disp[i][8]).abs() < 1e-12,
                "step {i}: slave-force tip {} vs master-force {}",
                slave.disp[i][8],
                master.disp[i][8]
            );
            // Slave output follows the constraint row.
            assert!((slave.disp[i][14] - slave.disp[i][8]).abs() < 1e-12);
        }
        assert!(
            slave.base_shear.iter().any(|b| b[2].abs() > 1000.0),
            "base shear must be non-zero under slave force"
        );
        assert!(
            slave
                .warnings
                .iter()
                .any(|w| w.contains("C^T") && w.contains("partial")),
            "constraint partial must be labelled: {:?}",
            slave.warnings
        );
    }

    #[test]
    fn pp2b_history_recording_cap_and_loops() {
        // Bilinear device + viscous damper + hinge + fibre cannot
        // share one member (hinge/fibre exclusive), so run two
        // models: (a) hinge + bilinear + viscous devices,
        // (b) fibre.  Cap 50 points over 1000 samples -> stride 20.
        let model = cantilever();
        let mass = th_mass(5000.0);
        let initial = vec![0.0; model.n_dof()];
        let exc = super::super::ThExcitation::ground(
            [0.0, 0.0, 1.0],
            (0..1000)
                .map(|i| 15.0 * (2.0 * std::f64::consts::PI * 1.2 * i as f64 * 0.002).sin())
                .collect(),
        );
        let bb = HingeBackbone::new(2.0e4, 2.2e4, 0.002, 0.02);
        let nl_opts = NonlinearOptions {
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: bb,
                axial_yield_stress: 0.0,
            }],
            devices: vec![DeviceLink {
                node_i: 0,
                node_j: 1,
                direction: [0.0, 0.0, 1.0],
                kind: DeviceKind::Bilinear,
                k1: 11.0e6,
                k2: 1.0e6,
                qd: 100.0e3,
                dy: 0.01,
                ..Default::default()
            }],
            hysteresis: super::super::fibre::HysteresisParams {
                model: super::super::fibre::HysteresisModel::Clough,
                ..Default::default()
            },
            ..Default::default()
        };
        let r = nonlinear_time_history(
            &model,
            &mass,
            &exc,
            &nl_opts,
            &NonlinearThOptions {
                dt: 0.002,
                initial_disp: initial.clone(),
                max_history_points: 50,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!r.failed, "warnings {:?}", r.warnings);
        assert_eq!(r.history_stride, 20);
        // 0,20,...,980 plus the final sample 999.
        assert_eq!(r.hinge_history[0].points.len(), 51);
        assert_eq!(r.device_history.len(), 1);
        assert_eq!(r.device_history[0].points.len(), 51);
        // Backbone overlay present and clipped for the device.
        assert!(r.hinge_history[0].backbone.len() >= 3);
        assert!(!r.device_history[0].backbone.is_empty());
        assert!(
            r.device_history[0]
                .backbone
                .iter()
                .all(|p| p[0].abs() <= r.device_history[0].peak_deform().max(0.01) + 1e-12)
        );
        // Viscous force captured at commit: not all zero (the
        // record-time rate is cleared, so this is the PP2b trap).
        let mut initial_v = vec![0.0; model.n_dof()];
        initial_v[8] = 0.05;
        let rv = nonlinear_time_history(
            &model,
            &mass,
            &super::super::ThExcitation::ground([0.0, 0.0, 1.0], vec![0.0; 1000]),
            &NonlinearOptions {
                devices: vec![DeviceLink {
                    node_i: 0,
                    node_j: 1,
                    direction: [0.0, 0.0, 1.0],
                    kind: DeviceKind::Viscous,
                    c_damp: 200.0e3,
                    alpha_exp: 0.5,
                    ..Default::default()
                }],
                ..Default::default()
            },
            &NonlinearThOptions {
                dt: 0.002,
                initial_disp: initial_v,
                max_history_points: 50,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!rv.failed, "warnings {:?}", rv.warnings);
        assert!(
            rv.device_history[0].backbone.is_empty(),
            "viscous: no backbone"
        );
        assert!(
            rv.device_history[0].peak_force() > 1000.0,
            "viscous peak force {}",
            rv.device_history[0].peak_force()
        );
        // Dissipated energy is monotone and matches the totals
        // (full-resolution accumulation, sampled series end point).
        for series in [
            &r.hinge_history[0],
            &r.device_history[0],
            &rv.device_history[0],
        ] {
            assert!(series.points.windows(2).all(|w| w[1][2] >= w[0][2] - 1e-9));
        }
        assert!(
            (r.device_history[0].dissipated() - r.device_status[0].dissipated).abs()
                <= 1e-6 * r.device_status[0].dissipated.max(1.0)
        );
        eprintln!(
            "hinge peak theta {} peak disp {} diss {}",
            r.hinge_history[0].peak_deform(),
            r.peak_disp,
            r.dissipated_total
        );
        assert!(
            r.hinge_history[0].peak_deform() > 0.5 * bb.theta_y,
            "hinge loop recorded"
        );
        // Recording off: no series, stride 0, same totals.
        let r0 = nonlinear_time_history(
            &model,
            &mass,
            &exc,
            &nl_opts,
            &NonlinearThOptions {
                dt: 0.002,
                initial_disp: initial,
                max_history_points: 0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(r0.history_stride, 0);
        assert!(r0.hinge_history.is_empty() && r0.device_history.is_empty());
        assert!((r0.dissipated_total - r.dissipated_total).abs() < 1e-6);

        // Fibre M-kappa at the member-end IP, both axes + status.
        let nl_fibre = NonlinearOptions {
            fibres: vec![FibreAssignment {
                member: 0,
                section: steel_rect_fibre(),
                ip_count: 5,
                sub_elements: 4,
            }],
            ..Default::default()
        };
        let initial = vec![0.0; model.n_dof()];
        let rf = nonlinear_time_history(
            &model,
            &th_mass(2000.0),
            &exc,
            &nl_fibre,
            &NonlinearThOptions {
                dt: 0.002,
                initial_disp: initial,
                max_history_points: 10_000,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!rf.failed, "warnings {:?}", rf.warnings);
        assert_eq!(rf.history_stride, 1);
        assert_eq!(rf.fibre_history.len(), 1);
        assert_eq!(rf.fibre_history[0][1].points.len(), 1000);
        assert!(
            rf.fibre_history[0][1].peak_force() > 0.0,
            "Mz-kz loop recorded"
        );
        assert_eq!(rf.fibre_status.len(), 1);
        assert!(rf.fibre_status[0].total_fibres > 0);
    }

    #[test]
    fn x4c_fibre_relay_keeps_internal_node_displacements() {
        // X4c #10: relaying a converged fibre state must restore
        // the internal subdivision nodes exactly — re-running to
        // the same target then needs no Newton iteration and keeps
        // lambda (a zero reset / interpolation would leave a large
        // residual at the carried point).
        let model = cantilever();
        let mk = |target: f64, init: Option<NonlinearState>| NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: target,
            steps: 10,
            fibres: vec![FibreAssignment {
                member: 0,
                section: steel_rect_fibre(),
                ip_count: 3,
                sub_elements: 4,
            }],
            initial_state: init,
            ..Default::default()
        };
        let r1 = nonlinear_frame(&model, &mk(-0.01, None)).unwrap();
        assert!(!r1.mechanism, "{:?}", r1.warnings);
        let internal = &r1.final_state.fibre_internal_displacement;
        assert_eq!(internal.len(), 1);
        assert_eq!(internal[0].len(), 3);
        assert!(
            internal[0].iter().any(|d| d[2].abs() > 1e-4),
            "internal nodes displaced: {internal:?}"
        );
        let r2 = nonlinear_frame(&model, &mk(-0.01, Some(r1.final_state.clone()))).unwrap();
        assert_eq!(
            r2.iterations_total, 0,
            "exact relay is already converged (lambda {} -> {})",
            r1.final_lambda, r2.final_lambda
        );
        assert!((r2.final_lambda - r1.final_lambda).abs() < 1e-6 * r1.final_lambda.abs());
        assert!(
            !r2.warnings
                .iter()
                .any(|w| w.contains("internal-node displacements")),
            "{:?}",
            r2.warnings
        );
        // A pre-X4c state (no internal displacements) interpolates
        // and warns by name instead of resetting to zero.
        let mut legacy = r1.final_state.clone();
        legacy.fibre_internal_displacement.clear();
        let r3 = nonlinear_frame(&model, &mk(-0.01, Some(legacy.clone()))).unwrap();
        assert!(
            r3.warnings
                .iter()
                .any(|w| w.contains("internal-node displacements")),
            "{:?}",
            r3.warnings
        );
        // X4c batch C: the nonlinear time-history relay takes
        // the same fallback — it must warn by the same name
        // (it used to interpolate silently), while the exact
        // carried state warns not.
        let exc = super::super::ThExcitation::ground([0.0, 0.0, 1.0], vec![0.0; 10]);
        let th = |init: NonlinearState| {
            nonlinear_time_history(
                &model,
                &th_mass(2000.0),
                &exc,
                &NonlinearOptions {
                    fibres: vec![FibreAssignment {
                        member: 0,
                        section: steel_rect_fibre(),
                        ip_count: 3,
                        sub_elements: 4,
                    }],
                    initial_state: Some(init),
                    ..Default::default()
                },
                &NonlinearThOptions {
                    dt: 0.002,
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let rth = th(legacy);
        assert!(
            rth.warnings.iter().any(|w| w
                .contains("initial_state carries no fibre internal-node displacements")
                && w.contains("partial")),
            "TH legacy relay must warn: {:?}",
            rth.warnings
        );
        let rth_exact = th(r1.final_state.clone());
        assert!(
            !rth_exact
                .warnings
                .iter()
                .any(|w| w.contains("internal-node displacements")),
            "exact TH relay must not warn: {:?}",
            rth_exact.warnings
        );
    }

    /// X4d benchmark 8 (nonlinear relay): two-stage fibre
    /// cantilever relay (stage 1 to Δ = −0.02, stage 2 to
    /// −0.04 ≈ 1.5·Δy, Δy ≈ 0.027) with sub_elements = 1
    /// vs 4 must land on the same target with final λ inside
    /// the hand bounds (first-yield load My/L < λ < plastic
    /// collapse Mp/L, My = fy·b·h²/6, Mp = fy·b·h²/4 for the
    /// 0.2×0.4 steel rectangle) and agree with each other
    /// within the stated subdivision tolerance; and a relay
    /// re-run to the SAME target must start from the carried
    /// strain state exactly — first-step (initial point)
    /// fibre strains equal the pre-relay final strains, no
    /// jump, no Newton iteration.
    #[test]
    fn x4d_fibre_relay_subdivision_and_first_step_strain() {
        let model = cantilever();
        let mk = |sub: usize, target: f64, init: Option<NonlinearState>| NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: target,
            steps: 20,
            fibres: vec![FibreAssignment {
                member: 0,
                section: steel_rect_fibre(),
                ip_count: 5,
                sub_elements: sub,
            }],
            initial_state: init,
            ..Default::default()
        };
        // Hand bounds: fy = 355 MPa, b = 0.2, h = 0.4, L = 3.
        let (fy, b, h) = (355.0e6, 0.2, 0.4);
        let p_yield = fy * b * h * h / 6.0 / L;
        let p_plastic = fy * b * h * h / 4.0 / L;
        let mut finals = Vec::new();
        for sub in [1usize, 4] {
            let stages =
                nonlinear_stages(&model, &[mk(sub, -0.02, None), mk(sub, -0.04, None)]).unwrap();
            assert_eq!(stages.len(), 2);
            for (i, r) in stages.iter().enumerate() {
                assert!(!r.mechanism, "sub {sub} stage {i}: {:?}", r.warnings);
            }
            let r = &stages[1];
            assert!(
                (r.final_disp + 0.04).abs() < 1e-9,
                "sub {sub} final disp {} vs target -0.04",
                r.final_disp
            );
            assert!(
                r.final_lambda > p_yield && r.final_lambda < p_plastic,
                "sub {sub} final lambda {} outside hand bounds ({p_yield}, {p_plastic})",
                r.final_lambda
            );
            finals.push(r.final_lambda);
        }
        // Stated subdivision tolerance: displacement-based
        // fibre elements, 1 vs 4 sub-elements at Δ = 1.5·Δy
        // (measured spread ≈ 2.4%; at 3·Δy the known
        // displacement-based overstrength spreads them
        // further, partial — see fibre_cantilever_yield_benchmark).
        let rel = (finals[0] - finals[1]).abs() / finals[1];
        assert!(
            rel < 0.05,
            "sub=1 lambda {} vs sub=4 {} (rel {rel}) exceeds 5% subdivision tolerance",
            finals[0],
            finals[1]
        );
        // First-step strain continuity: relay stage 1's final
        // state into a re-run to the same target; the initial
        // point is already converged and every committed
        // fibre strain (eps_last / eps_p) is carried exactly.
        let r1 = nonlinear_frame(&model, &mk(4, -0.04, None)).unwrap();
        let r2 = nonlinear_frame(&model, &mk(4, -0.04, Some(r1.final_state.clone()))).unwrap();
        assert_eq!(r2.iterations_total, 0, "relay initial point converged");
        assert_eq!(r2.curve[0], [r1.final_disp, r1.final_lambda]);
        let strains = |s: &NonlinearState| {
            s.fibre_states
                .iter()
                .flatten()
                .flatten()
                .flatten()
                .map(|m| (m.eps_last, m.eps_p))
                .collect::<Vec<_>>()
        };
        let (s1, s2) = (strains(&r1.final_state), strains(&r2.final_state));
        assert!(!s1.is_empty() && s1.iter().any(|(e, _)| e.abs() > 1e-4));
        assert_eq!(s1.len(), s2.len());
        for (i, (a, b)) in s1.iter().zip(&s2).enumerate() {
            assert!(
                a.0 == b.0 && a.1 == b.1,
                "fibre {i} strain jump on relay: {a:?} -> {b:?}"
            );
        }
    }

    /// NL plastic axial benchmark: single bar along +X, tip ux
    /// free only.  E=2e11, A=0.01, L=3 => k=EA/L=6.6667e8 N/m;
    /// fy=250 MPa => Ny=fy*A=2.5e6 N, delta_y=Ny/k=0.00375 m.
    /// Pattern is a unit tip force, so lambda = axial force N.
    fn plastic_bar() -> FrameModel3D {
        let mut model = FrameModel3D::new();
        model.add_node(0.0, 0.0, 0.0).unwrap();
        model.add_node(L, 0.0, 0.0).unwrap();
        model.add_member(0, 1, section(), [0.0, 0.0, 1.0]).unwrap();
        model.fix_node(0).unwrap();
        for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
            model.fix_dof(1, dof, 0.0).unwrap();
        }
        model
    }

    fn plastic_opts(model: &FrameModel3D, b: f64, target: f64) -> NonlinearOptions {
        NonlinearOptions {
            pattern: tip_pattern(model, 0, 1.0),
            control_dof: 6,
            target_disp: target,
            steps: 40,
            plastics: vec![PlasticAssignment {
                member: 0,
                fy: 250.0e6,
                hardening_ratio: b,
                model: PlasticModel::Bilinear,
                unload_alpha: 0.0,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn plastic_axial_bar_yield_plateau_and_hardening() {
        let model = plastic_bar();
        let (k, ny) = (E * 0.01 / L, 250.0e6 * 0.01);
        let dy = ny / k;
        // Perfectly plastic: lambda-delta closed form
        // N = min(k*delta, Ny); plateau at Ny past delta_y.
        let r = nonlinear_frame(&model, &plastic_opts(&model, 0.0, 0.01)).unwrap();
        assert!(!r.mechanism, "warnings {:?}", r.warnings);
        for [d, lam] in &r.curve {
            let exact = (k * d).min(ny);
            assert!(
                (lam - exact).abs() < 1e-6 * ny,
                "delta {d}: lambda {lam} vs closed form {exact}"
            );
        }
        let st = r.plastic_status[0];
        assert!(st.yielded && (st.yield_force - ny).abs() < 1e-6 * ny);
        assert!((st.axial_force - ny).abs() < 1e-6 * ny);
        assert!(
            (st.plastic_elongation - (0.01 - dy)).abs() < 1e-9,
            "residual plastic elongation {} vs {}",
            st.plastic_elongation,
            0.01 - dy
        );
        // Hardening b=0.1: N(0.01) = Ny + b*k*(0.01-dy)
        // = 2.5e6 + 416667 = 2916667 N; delta_p = 0.005625 m.
        let r = nonlinear_frame(&model, &plastic_opts(&model, 0.1, 0.01)).unwrap();
        let exact = ny + 0.1 * k * (0.01 - dy);
        assert!(
            (r.final_lambda - exact).abs() < 1e-6 * ny,
            "hardening lambda {} vs {exact}",
            r.final_lambda
        );
        // Hardening slope from the last two curve points = b*k.
        let n = r.curve.len();
        let slope =
            (r.curve[n - 1][1] - r.curve[n - 2][1]) / (r.curve[n - 1][0] - r.curve[n - 2][0]);
        assert!(
            (slope - 0.1 * k).abs() < 1e-6 * k,
            "hardening slope {slope} vs {}",
            0.1 * k
        );
        assert!((r.plastic_status[0].plastic_elongation - 0.005625).abs() < 1e-9);
        assert!(r.plastic_status[0].dissipated > 0.0);
    }

    #[test]
    fn plastic_axial_unload_residual_and_relay() {
        let model = plastic_bar();
        let (k, ny) = (E * 0.01 / L, 250.0e6 * 0.01);
        // Load to 0.01 (b=0.1), relay the state, unload to the
        // residual plastic elongation 0.005625: N returns to 0
        // along the elastic slope, delta_p unchanged.
        let r1 = nonlinear_frame(&model, &plastic_opts(&model, 0.1, 0.01)).unwrap();
        assert_eq!(r1.final_state.plastic_states.len(), 1);
        let mut o2 = plastic_opts(&model, 0.1, 0.005625);
        o2.initial_state = Some(r1.final_state.clone());
        let r2 = nonlinear_frame(&model, &o2).unwrap();
        assert!(
            r2.final_lambda.abs() < 1e-6 * ny,
            "unloaded lambda {} (residual elongation carries no force)",
            r2.final_lambda
        );
        assert!((r2.plastic_status[0].plastic_elongation - 0.005625).abs() < 1e-9);
        assert!(r2.plastic_status[0].yielded, "yielded flag latches");
        // Continue to delta=0: reverse yield at delta=0.0025
        // (N=alpha-Ny=-2083333), then b*k slope to
        // N(0) = -2250000 N, delta_p = 0.003375 m.
        let mut o3 = plastic_opts(&model, 0.1, 0.0);
        o3.initial_state = Some(r2.final_state.clone());
        let r3 = nonlinear_frame(&model, &o3).unwrap();
        assert!(
            (r3.final_lambda + 2.25e6).abs() < 1e-6 * ny,
            "reverse-yield lambda {} vs -2.25e6",
            r3.final_lambda
        );
        assert!((r3.plastic_status[0].plastic_elongation - 0.003375).abs() < 1e-9);
        let _ = k;
        // Elastic regression anchor: below yield the plastic bar
        // is exactly the elastic bar (lambda = k*delta).
        let r = nonlinear_frame(&model, &plastic_opts(&model, 0.1, 0.001)).unwrap();
        assert!((r.final_lambda - k * 0.001).abs() < 1e-9 * k);
        assert!(!r.plastic_status[0].yielded);
        assert_eq!(r.plastic_status[0].plastic_elongation, 0.0);
    }

    #[test]
    fn plastic_validation_and_hinge_warning() {
        let model = plastic_bar();
        // fy <= 0 and hardening outside [0,1) refuse by name.
        let mut o = plastic_opts(&model, 0.1, 0.01);
        o.plastics[0].fy = 0.0;
        let e = nonlinear_frame(&model, &o).unwrap_err().to_string();
        assert!(e.contains("fy must be > 0"), "{e}");
        let mut o = plastic_opts(&model, 1.0, 0.01);
        o.plastics[0].hardening_ratio = 1.0;
        let e = nonlinear_frame(&model, &o).unwrap_err().to_string();
        assert!(e.contains("hardening ratio"), "{e}");
        // Duplicate assignment refuses.
        let mut o = plastic_opts(&model, 0.1, 0.01);
        o.plastics.push(o.plastics[0]);
        let e = nonlinear_frame(&model, &o).unwrap_err().to_string();
        assert!(e.contains("duplicate"), "{e}");
        // Fibre + plastic on one member refuses (double count).
        let mut o = plastic_opts(&model, 0.1, 0.01);
        o.fibres = vec![FibreAssignment {
            member: 0,
            section: steel_rect_fibre(),
            ip_count: 5,
            sub_elements: 2,
        }];
        let e = nonlinear_frame(&model, &o).unwrap_err().to_string();
        assert!(e.contains("fibre section"), "{e}");
        // Hinge + plastic on one member: allowed, P-M warning.
        let model = cantilever();
        let o = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: -0.01,
            steps: 10,
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: HingeBackbone::new(9.0e4, 9.9e4, 0.005, 0.02),
                axial_yield_stress: 0.0,
            }],
            plastics: vec![PlasticAssignment {
                member: 0,
                fy: 250.0e6,
                hardening_ratio: 0.01,
                model: PlasticModel::Bilinear,
                unload_alpha: 0.0,
            }],
            ..Default::default()
        };
        let r = nonlinear_frame(&model, &o).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("P-M utilization is checked")),
            "hinge+plastic must warn (check caliber): {:?}",
            r.warnings
        );
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("no P-M reference axial yield stress")),
            "unreferenced hinge must warn: {:?}",
            r.warnings
        );
    }
    #[test]
    fn pm_coupled_collapse_and_check_warning_020b() {
        // Cantilever, base hinge My = 90 kN·m (perfectly plastic),
        // constant axial preload P = 0.6*N_ref from gravity.
        // Hand interaction point: factor sqrt(1-0.6^2) = 0.8, so
        // coupled collapse lambda = 0.8*My/L = 24000 N; uncoupled
        // (check) collapse = My/L = 30000 N with utilization
        // sqrt(0.6^2 + 1^2) = 1.1662 > 1 (warning must fire).
        let model = cantilever();
        let my = 9.0e4;
        let n_ref = 1.0e6; // axial_yield_stress * A(0.01)
        let mut gravity = vec![0.0; model.n_dof()];
        gravity[6] = -0.6 * n_ref; // tip ux compression
        let mk = |mode: PmMode| NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            gravity: gravity.clone(),
            control_dof: 8,
            target_disp: -0.09,
            steps: 60,
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: HingeBackbone::new(my, my, 0.002, 0.02),
                axial_yield_stress: n_ref / 0.01,
            }],
            pm_mode: mode,
            ..Default::default()
        };
        let coupled = nonlinear_frame(&model, &mk(PmMode::Coupled)).unwrap();
        assert!(!coupled.mechanism, "warnings {:?}", coupled.warnings);
        let hand = 0.8 * my / L;
        eprintln!(
            "020b P-M coupled collapse lambda {:.1} hand {:.1} util {:.4} factor {:.4}",
            coupled.final_lambda,
            hand,
            coupled.pm_status.max_utilization,
            coupled.hinge_status[0].pm_factor
        );
        assert!(
            (coupled.final_lambda - hand).abs() < 0.02 * hand,
            "coupled lambda {} vs hand {hand}",
            coupled.final_lambda
        );
        assert!((coupled.hinge_status[0].pm_factor - 0.8).abs() < 0.01);
        assert!((coupled.hinge_status[0].axial_force + 0.6 * n_ref).abs() < 0.01 * n_ref);
        // Utilization at the coupled surface point is exactly 1.
        assert!(
            (coupled.pm_status.max_utilization - 1.0).abs() < 0.02,
            "util {}",
            coupled.pm_status.max_utilization
        );
        let check = nonlinear_frame(&model, &mk(PmMode::Check)).unwrap();
        assert!((check.final_lambda - my / L).abs() < 0.02 * my / L);
        let util_hand = (0.36f64 + 1.0).sqrt();
        assert!(
            (check.pm_status.max_utilization - util_hand).abs() < 0.02,
            "check util {} vs hand {util_hand}",
            check.pm_status.max_utilization
        );
        assert!(
            check
                .warnings
                .iter()
                .any(|w| w.contains("P-M interaction utilization")),
            "check warning missing: {:?}",
            check.warnings
        );
        let off = nonlinear_frame(&model, &mk(PmMode::Off)).unwrap();
        assert!(
            off.warnings
                .iter()
                .any(|w| w.contains("P-M interaction is OFF")),
            "off must warn: {:?}",
            off.warnings
        );
        // Illegal P-M scalars refuse by name.
        let mut bad = mk(PmMode::Coupled);
        bad.pm_min_factor = 0.0;
        assert!(nonlinear_frame(&model, &bad).is_err());
        let mut bad = mk(PmMode::Coupled);
        bad.hinges[0].axial_yield_stress = -1.0;
        assert!(nonlinear_frame(&model, &bad).is_err());
    }

    #[test]
    fn energy_balance_elastic_and_coarse_hinge_020b() {
        // Conservative elastic cantilever: trapezoidal external
        // work is exact for the linear path, residual ~ 0, no
        // warning even with few steps.
        let model = cantilever();
        let elastic = NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: -0.01,
            steps: 3,
            ..Default::default()
        };
        let r = nonlinear_frame(&model, &elastic).unwrap();
        eprintln!(
            "020b elastic energy: work {:.3} J stored {:.3} ratio {:.3e}",
            r.energy.external_work, r.energy.stored_delta, r.energy.residual_ratio
        );
        // Hand stored energy: P = 3EI*delta/L^3, U = 0.5*P*delta.
        let p_hand = 3.0 * E * I * 0.01 / (L * L * L);
        assert!((r.energy.stored_delta - 0.5 * p_hand * 0.01).abs() < 0.01 * p_hand * 0.01);
        assert!(
            r.energy.residual_ratio < 1e-6,
            "ratio {}",
            r.energy.residual_ratio
        );
        assert!(!r.energy.exceeded);
        assert!(
            !r.warnings.iter().any(|w| w.contains("energy balance")),
            "elastic run must not warn: {:?}",
            r.warnings
        );
        // Forced coarse step: hinge yields inside one increment;
        // trapezoidal work (1800 J by hand) vs constitutive
        // stored+dissipated (~3307 J) -> ratio ~0.46, warning.
        let hinge = |steps: usize| NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: -0.12,
            steps,
            hinges: vec![HingeAssignment {
                member: 0,
                end: 0,
                axis: 2,
                backbone: HingeBackbone::new(9.0e4, 9.0e4, 0.002, 0.02),
                axial_yield_stress: 0.0,
            }],
            ..Default::default()
        };
        let coarse = nonlinear_frame(&model, &hinge(1)).unwrap();
        eprintln!(
            "020b coarse energy: work {:.1} stored+diss {:.1} ratio {:.4}",
            coarse.energy.external_work,
            coarse.energy.stored_delta + coarse.energy.dissipated_delta,
            coarse.energy.residual_ratio
        );
        assert!(
            coarse.energy.exceeded,
            "coarse ratio {}",
            coarse.energy.residual_ratio
        );
        assert!(coarse.energy.residual_ratio > 0.2);
        assert!(
            coarse
                .warnings
                .iter()
                .any(|w| w.contains("energy balance residual")),
            "coarse warning missing: {:?}",
            coarse.warnings
        );
        // Fine steps: residual collapses toward zero.
        let fine = nonlinear_frame(&model, &hinge(400)).unwrap();
        assert!(
            fine.energy.residual_ratio < 0.01,
            "fine ratio {}",
            fine.energy.residual_ratio
        );
        assert!(!fine.energy.exceeded);
    }

    #[test]
    fn plastic_degraded_unloading_cycle_020b() {
        // Bar Ny = 2.5e6 N, delta_y = 0.00375 m, amplitude
        // A = 4*delta_y = 0.015 m, alpha_un = 0.5, b = 0.
        // Hand cycle dissipation = 2*Ny*(A + delta_ry),
        // delta_ry = A - 2*delta_y*(A/delta_y)^0.5 = 0
        // -> 2*Ny*A = 75000 J.  Relayed stages drive the cycle.
        let model = plastic_bar();
        let ny = 250.0e6 * 0.01;
        let amp = 0.015;
        let mk = |target: f64, init: Option<NonlinearState>| NonlinearOptions {
            pattern: tip_pattern(&model, 0, 1.0),
            control_dof: 6,
            target_disp: target,
            steps: 60,
            plastics: vec![PlasticAssignment {
                member: 0,
                fy: 250.0e6,
                hardening_ratio: 0.0,
                model: PlasticModel::Bilinear,
                unload_alpha: 0.5,
            }],
            initial_state: init,
            ..Default::default()
        };
        let r1 = nonlinear_frame(&model, &mk(amp, None)).unwrap();
        assert!((r1.final_lambda - ny).abs() < 1e-6 * ny);
        let r2 = nonlinear_frame(&model, &mk(-amp, Some(r1.final_state.clone()))).unwrap();
        assert!((r2.final_lambda + ny).abs() < 1e-6 * ny);
        let diss_start = r2.plastic_status[0].dissipated;
        let r3 = nonlinear_frame(&model, &mk(amp, Some(r2.final_state.clone()))).unwrap();
        let r4 = nonlinear_frame(&model, &mk(-amp, Some(r3.final_state.clone()))).unwrap();
        let e_cycle = r4.plastic_status[0].dissipated - diss_start;
        let e_hand = 2.0 * ny * amp;
        eprintln!("020b plastic degraded cycle {e_cycle:.1} J hand {e_hand:.1} J");
        assert!(
            (e_cycle - e_hand).abs() / e_hand < 0.01,
            "plastic cycle {e_cycle} vs hand {e_hand}"
        );
        // Illegal exponent refuses by name.
        let mut bad = mk(amp, None);
        bad.plastics[0].unload_alpha = 2.5;
        let e = nonlinear_frame(&model, &bad).unwrap_err().to_string();
        assert!(e.contains("unloading degradation"), "{e}");
    }

    #[test]
    fn fibre_stage_relay_continuity_020b() {
        // Fibre cantilever: one run to -0.06 vs two relayed
        // stages (-0.03 then -0.06) must land on the same state
        // (no fibre state reset / self-healing at the relay).
        let model = cantilever();
        let mk = |target: f64| NonlinearOptions {
            pattern: tip_pattern(&model, 2, -1.0),
            control_dof: 8,
            target_disp: target,
            steps: 40,
            fibres: vec![FibreAssignment {
                member: 0,
                section: steel_rect_fibre(),
                ip_count: 5,
                sub_elements: 4,
            }],
            ..Default::default()
        };
        let single = nonlinear_frame(&model, &mk(-0.06)).unwrap();
        let stages = nonlinear_stages(&model, &[mk(-0.03), mk(-0.06)]).unwrap();
        let relayed = &stages[1];
        eprintln!(
            "020b fibre relay: single lambda {:.1} relayed {:.1} yielded {}/{} vs {}/{}",
            single.final_lambda,
            relayed.final_lambda,
            single.fibre_status[0].yielded_fibres,
            single.fibre_status[0].total_fibres,
            relayed.fibre_status[0].yielded_fibres,
            relayed.fibre_status[0].total_fibres
        );
        assert!(!single.mechanism && !relayed.mechanism);
        assert!(
            (relayed.final_lambda - single.final_lambda).abs() < 0.01 * single.final_lambda.abs(),
            "relayed {} vs single {}",
            relayed.final_lambda,
            single.final_lambda
        );
        assert_eq!(
            relayed.fibre_status[0].yielded_fibres,
            single.fibre_status[0].yielded_fibres
        );
        assert!(single.fibre_status[0].yielded_fibres > 0);
        // Shape-mismatched carried states warn by name instead of
        // silently resetting to virgin.
        let mut bad_state = stages[0].final_state.clone();
        bad_state.fibre_states[0][0].truncate(2);
        let mut restart = mk(-0.06);
        restart.initial_state = Some(bad_state);
        let r = nonlinear_frame(&model, &restart).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("integration points") && w.contains("virgin")),
            "mismatch warning missing: {:?}",
            r.warnings
        );
    }
}
