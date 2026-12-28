//! Analysis round (2026-12): time-history (Newmark-β direct + modal
//! superposition), harmonic steady-state response and event-driven
//! lumped-hinge pushover for [`FrameModel3D`].
//!
//! # Methods and honest limits
//!
//! * **Direct integration** — Newmark-β on the reduced (free, independent)
//!   DOFs with a dense effective-stiffness Cholesky factorisation, so the
//!   free-DOF count is capped ([`MAX_DENSE_DOF`]); Rayleigh damping
//!   `C = α·M + β·K`.  Ground acceleration enters as `−M·r·a_g(t)` with the
//!   rigid-body influence vector `r`; a nodal force pattern scaled by a
//!   time function is the alternative excitation.  Linear only — material
//!   nonlinearity in time history is *not* modelled (partial).
//!   Massless free DOFs (NL) are DAE algebraic rows
//!   `K·u + C·v = f` enforced each step with trapezoidal
//!   velocity/acceleration recurrence (static condensation,
//!   initial values from the constraint and its derivatives);
//!   without massless DOFs the original SPD Cholesky path runs
//!   unchanged.
//! * **Modal superposition** — per-mode SDOF Newmark integration with a
//!   uniform modal damping ratio ζ, reconstructed on all DOFs.
//! * **Harmonic** — modal steady state: complex modal amplitudes
//!   `q_i(ω) = Γ_i·A / (ω_i² − ω² + 2iζω_iω)` for ground-acceleration
//!   amplitude `A` (force-pattern amplitude likewise via `φ_iᵀp`).
//! * **Pushover** — displacement-controlled Newton iteration with
//!   lumped rotational hinge springs in series with every member end
//!   (augmented DOFs), bilinear backbone `(θ_y, M_y) → (θ_u, M_u)` then
//!   perfectly plastic; gravity preload, hinge sequence and capacity
//!   curve out.  Frame members only (shells/links/springs not carried,
//!   warned); no FEMA 356 hinge table is verified here (partial).

use super::dynamics::{MassInput, modal_analysis_with};
use super::{EigenOptions, FemError, FrameModel3D, FrameSolver3D};
use section_properties::fea::SparseMatrix;

/// Free-DOF cap of the dense direct-integration factorisation.
pub const MAX_DENSE_DOF: usize = 2400;
/// Step cap of one time-history run (memory guard for stored histories).
pub const MAX_STEPS: usize = 200_000;

// ---------------------------------------------------------------------------
// Dense helpers
// ---------------------------------------------------------------------------

fn dense(a: &SparseMatrix) -> Vec<Vec<f64>> {
    let (rp, cols, vals) = a.csr_data();
    let mut out = vec![vec![0.0; a.n]; a.n];
    for i in 0..a.n {
        for idx in rp[i]..rp[i + 1] {
            out[i][cols[idx]] += vals[idx];
        }
    }
    out
}

fn matvec(a: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    a.iter()
        .map(|row| row.iter().zip(x).map(|(v, x)| v * x).sum())
        .collect()
}

/// Cholesky factor `L` of a symmetric positive-definite dense matrix.
fn cholesky(a: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, FemError> {
    let n = a.len();
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i][j];
            for k in 0..j {
                s -= l[i][k] * l[j][k];
            }
            if i == j {
                if !(s > 0.0) || !s.is_finite() {
                    return Err(FemError::InvalidModel(
                        "effective stiffness is not positive definite (mechanism or massless DOFs?)"
                            .into(),
                    ));
                }
                l[i][j] = s.sqrt();
            } else {
                l[i][j] = s / l[j][j];
            }
        }
    }
    Ok(l)
}

fn chol_solve(l: &[Vec<f64>], b: &[f64]) -> Vec<f64> {
    let n = l.len();
    let mut y = vec![0.0; n];
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i][k] * y[k];
        }
        y[i] = s / l[i][i];
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in (i + 1)..n {
            s -= l[k][i] * x[k];
        }
        x[i] = s / l[i][i];
    }
    x
}

/// Dense LU factorisation with partial pivoting (for the DAE
/// effective matrix of [`time_history_direct`], whose algebraic
/// rows are not symmetric positive definite in general).
/// Returns `(lu, perm)`; singular systems are a named error.
fn lu_factor(a: &[Vec<f64>]) -> Result<(Vec<Vec<f64>>, Vec<usize>), FemError> {
    let n = a.len();
    let mut lu = a.to_vec();
    let mut perm: Vec<usize> = (0..n).collect();
    let scale = lu
        .iter()
        .flatten()
        .map(|v| v.abs())
        .fold(0.0, f64::max)
        .max(1e-300);
    for col in 0..n {
        let piv = (col..n)
            .max_by(|&i, &j| {
                lu[i][col]
                    .abs()
                    .partial_cmp(&lu[j][col].abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(col);
        if lu[piv][col].abs() <= 1e-13 * scale || !lu[piv][col].is_finite() {
            return Err(FemError::InvalidModel(
                "direct time history: effective DAE matrix is singular (mechanism, or a massless DOF with no stiffness path to a massive DOF?)"
                    .into(),
            ));
        }
        if piv != col {
            lu.swap(col, piv);
            perm.swap(col, piv);
        }
        for row in (col + 1)..n {
            let f = lu[row][col] / lu[col][col];
            lu[row][col] = f;
            if f != 0.0 {
                for k in (col + 1)..n {
                    lu[row][k] -= f * lu[col][k];
                }
            }
        }
    }
    Ok((lu, perm))
}

fn lu_solve(lu: &[Vec<f64>], perm: &[usize], b: &[f64]) -> Vec<f64> {
    let n = lu.len();
    let mut y: Vec<f64> = perm.iter().map(|&i| b[i]).collect();
    for i in 0..n {
        for k in 0..i {
            y[i] -= lu[i][k] * y[k];
        }
    }
    let mut x = y;
    for i in (0..n).rev() {
        for k in (i + 1)..n {
            x[i] -= lu[i][k] * x[k];
        }
        x[i] /= lu[i][i];
    }
    x
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// ---------------------------------------------------------------------------
// Time history
// ---------------------------------------------------------------------------

/// Excitation of a time-history / harmonic run (TH1a: multi-pattern).
///
/// Ground acceleration and any number of nodal-force patterns can
/// act **simultaneously**; every force pattern carries its own scale
/// series (one value per time step), so dynamic nodal loads with
/// different time functions superpose exactly.  All series must have
/// the same length (the caller samples every function on one grid).
/// One nodal-force pattern of a [`ThExcitation`] (named fields so
/// the TH2a equivalent-load decomposition and the TH2b harmonic
/// phase cannot drift out of alignment as parallel vectors).
#[derive(Debug, Clone, Default)]
pub struct ThForcePattern {
    /// Full 6-per-node load vector (node frames, N / N·m).
    pub pattern: Vec<f64>,
    /// Scale series, one value per time step.
    pub scale: Vec<f64>,
    /// TH2a: per-member local equivalent loads of `pattern`
    /// (time-varying-static beam loads), aligned with the model
    /// member order; empty = pure nodal pattern (no fixed-end
    /// terms).  Member-force channels subtract
    /// `member_equiv[mi] · scale[t]` so fixed-end moments are
    /// truly recovered, never `k·u` only.
    pub member_equiv: Vec<[f64; 12]>,
    /// TH2b harmonic phase (degrees, dynamic nodal loads only;
    /// ground reference phase 0).  Ignored by time-history runs.
    pub phase_deg: f64,
}

impl ThForcePattern {
    pub fn new(pattern: Vec<f64>, scale: Vec<f64>) -> Self {
        Self {
            pattern,
            scale,
            member_equiv: Vec::new(),
            phase_deg: 0.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ThExcitation {
    /// Ground acceleration (m/s²) along global direction `dir`
    /// (normalised internally), one value per time step.
    pub ground: Option<([f64; 3], Vec<f64>)>,
    /// Nodal force patterns, each with its own scale series.
    pub forces: Vec<ThForcePattern>,
}

impl ThExcitation {
    /// Ground-acceleration-only excitation.
    pub fn ground(dir: [f64; 3], accel: Vec<f64>) -> Self {
        Self {
            ground: Some((dir, accel)),
            forces: Vec::new(),
        }
    }

    /// Single force-pattern excitation.
    pub fn force(pattern: Vec<f64>, scale: Vec<f64>) -> Self {
        Self {
            ground: None,
            forces: vec![ThForcePattern::new(pattern, scale)],
        }
    }

    /// Number of time steps (length of the longest series; mismatched
    /// lengths are rejected by [`Self::validate`]).
    pub fn n_steps(&self) -> usize {
        let g = self.ground.as_ref().map_or(0, |(_, a)| a.len());
        self.forces
            .iter()
            .map(|f| f.scale.len())
            .max()
            .unwrap_or(0)
            .max(g)
    }

    /// True when nothing excites the structure.
    pub fn is_empty(&self) -> bool {
        self.ground.is_none() && self.forces.is_empty()
    }

    /// Reject empty / mismatched / non-finite series instead of
    /// silently truncating to the shortest one (TH1a pitfall 2).
    pub fn validate(&self) -> Result<usize, FemError> {
        if self.is_empty() {
            return Err(FemError::InvalidInput(
                "time history excitation is empty (no ground motion, no force pattern)".into(),
            ));
        }
        let n = self.n_steps();
        if let Some((dir, accel)) = &self.ground {
            if accel.len() != n {
                return Err(FemError::InvalidInput(format!(
                    "ground acceleration has {} samples, expected {n}",
                    accel.len()
                )));
            }
            if dir.iter().any(|v| !v.is_finite()) || accel.iter().any(|v| !v.is_finite()) {
                return Err(FemError::InvalidInput(
                    "ground acceleration must be finite".into(),
                ));
            }
        }
        for (i, fp) in self.forces.iter().enumerate() {
            let (pattern, scale) = (&fp.pattern, &fp.scale);
            if scale.len() != n {
                return Err(FemError::InvalidInput(format!(
                    "force pattern {} scale has {} samples, expected {n}",
                    i + 1,
                    scale.len()
                )));
            }
            if pattern.iter().chain(scale).any(|v| !v.is_finite()) {
                return Err(FemError::InvalidInput(format!(
                    "force pattern {} must be finite",
                    i + 1
                )));
            }
        }
        Ok(n)
    }

    /// Ground-acceleration vector at `step` (PP2a: stored with the
    /// result so absolute acceleration can be recovered; zero when
    /// no ground motion acts).
    pub(crate) fn ground_vector(&self, step: usize) -> [f64; 3] {
        match &self.ground {
            Some((dir, accel)) => {
                let s = accel.get(step).copied().unwrap_or(0.0);
                let nrm = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
                let d = if nrm > 0.0 {
                    [dir[0] / nrm, dir[1] / nrm, dir[2] / nrm]
                } else {
                    [1.0, 0.0, 0.0]
                };
                [d[0] * s, d[1] * s, d[2] * s]
            }
            None => [0.0; 3],
        }
    }
}

/// Newmark-β / damping options.  Defaults: average acceleration
/// (γ = 1/2, β = 1/4, unconditionally stable, no numerical damping).
#[derive(Debug, Clone)]
pub struct TimeHistoryOptions {
    /// Time step (s).
    pub dt: f64,
    pub gamma: f64,
    pub beta: f64,
    /// Rayleigh coefficients `[α, β]` of `C = α·M + β·K` (direct method).
    pub rayleigh: [f64; 2],
    /// Modal damping ratio ζ (modal superposition / harmonic).
    pub zeta: f64,
    /// GD per-mode damping ratios (group damping); empty = uniform
    /// `zeta`.  When non-empty it replaces `zeta` in modal
    /// superposition (mutual exclusion — never superposed).
    pub zeta_per_mode: Vec<f64>,
    /// Initial displacement (full vector; empty = zero).
    pub initial_disp: Vec<f64>,
    /// Initial velocity (full vector; empty = zero).
    pub initial_vel: Vec<f64>,
    /// TH2a: internal-force / reaction / general-link channels to
    /// record **at run time** (only these; a channel defined or
    /// re-pointed after the run has no series and must rerun —
    /// never recovered on demand from the displacement history).
    pub force_channels: Vec<ForceChannelSpec>,
    /// X4a modal-truncation warning threshold: in modal
    /// superposition with ground excitation, warn when the
    /// cumulative effective-mass ratio in the excitation
    /// direction (denominator: mobilised / free-DOF mass) is
    /// below this value.  0 disables; default 0.90.
    pub modal_mass_ratio_warn: f64,
}

/// TH2a recorded-channel kind (indices are solver indices: member /
/// node / elastic-link order of the frame model).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForceChannelKind {
    /// Member end force, local axes, component 0..6 =
    /// N/Vy/Vz/T/My/Mz at `end` 0 (i) / 1 (j), same sign
    /// convention as static `member_end_forces` (truss axial
    /// tension positive at the j end reading).
    Member {
        member: usize,
        end: usize,
        comp: usize,
    },
    /// Support reaction, global axes, component 0..6 =
    /// Fx/Fy/Fz/Mx/My/Mz, dynamic-equilibrium definition
    /// `R = K·u + C·v + M·a_abs − f_ext`.
    Reaction { node: usize, comp: usize },
    /// Elastic (general-link spring type) link force in link
    /// local axes, component 0..6 = SDx..SRz directions,
    /// `k · deformation` (force exerted by the link springs).
    Link { link: usize, comp: usize },
}

/// One channel to record during a time-history run (TH2a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForceChannelSpec {
    /// Caller id (result-function id in the model layer).
    pub id: u32,
    /// Opaque definition fingerprint from the caller; echoed into
    /// the recorded channel so a definition edited after the run
    /// is detected as not-recorded instead of silently reading
    /// the old series.
    pub key: String,
    pub kind: ForceChannelKind,
}

/// One recorded force channel (TH2a).  `unavailable` is set (and
/// `series` empty) when the channel cannot be truly recovered —
/// explicit, never an elastic-recovery fake.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RecordedForceChannel {
    pub id: u32,
    pub key: String,
    pub series: Vec<f64>,
    pub unavailable: Option<String>,
}

impl Default for TimeHistoryOptions {
    fn default() -> Self {
        Self {
            dt: 0.01,
            gamma: 0.5,
            beta: 0.25,
            rayleigh: [0.0, 0.0],
            zeta: 0.05,
            zeta_per_mode: Vec::new(),
            initial_disp: Vec::new(),
            initial_vel: Vec::new(),
            force_channels: Vec::new(),
            modal_mass_ratio_warn: 0.90,
        }
    }
}

/// Rayleigh `[α, β]` giving damping ratio `zeta` at circular frequencies
/// `w1` and `w2`: α = 2ζω1ω2/(ω1+ω2), β = 2ζ/(ω1+ω2).
pub fn rayleigh_from_freqs(zeta: f64, w1: f64, w2: f64) -> [f64; 2] {
    let s = w1 + w2;
    if s <= 0.0 {
        return [0.0, 0.0];
    }
    [2.0 * zeta * w1 * w2 / s, 2.0 * zeta / s]
}

/// Stored histories of one time-history run (full 6-per-node vectors).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TimeHistoryResult {
    pub times: Vec<f64>,
    pub disp: Vec<Vec<f64>>,
    pub vel: Vec<Vec<f64>>,
    pub accel: Vec<Vec<f64>>,
    /// Base shear per global direction (N): `r_dᵀ·M·a_abs`.
    pub base_shear: Vec<[f64; 3]>,
    /// Ground-acceleration vector per sample (m/s², PP2a).  `accel`
    /// is **relative** acceleration; absolute acceleration of a
    /// translational DOF is `accel + ground_accel[dir]`.  Zero for
    /// force excitation.
    pub ground_accel: Vec<[f64; 3]>,
    /// Peak |displacement| over all DOFs and steps, and its time.
    pub peak_disp: f64,
    pub peak_time: f64,
    /// Run warnings filled by the caller layer (X2: e.g. Rayleigh
    /// anchoring failure falling back to zero damping — the solver
    /// itself leaves this empty).
    pub warnings: Vec<String>,
    /// Excitation summary filled by the caller layer (TH1a pitfall
    /// 7/12: function names, load count, method, damping, ground vs
    /// force caliber) for the CSV header; empty from the solver.
    pub summary: String,
    /// TH2a force channels recorded during this run (only the
    /// channels defined before the run; see
    /// [`TimeHistoryOptions::force_channels`]).
    pub force_channels: Vec<RecordedForceChannel>,
}

fn check_options(opts: &TimeHistoryOptions, n_steps: usize) -> Result<(), FemError> {
    if !(opts.dt > 0.0) || !opts.dt.is_finite() {
        return Err(FemError::InvalidInput("time step dt must be > 0".into()));
    }
    if !(2..=MAX_STEPS).contains(&n_steps) {
        return Err(FemError::InvalidInput(format!(
            "time history needs 2..={MAX_STEPS} samples, got {n_steps}"
        )));
    }
    if !(opts.beta > 0.0) || !opts.gamma.is_finite() {
        return Err(FemError::InvalidInput(
            "Newmark beta must be > 0 and gamma finite".into(),
        ));
    }
    Ok(())
}

/// Reduced K, M and the free-DOF map of a model.
struct ReducedSystem {
    k: Vec<Vec<f64>>,
    m: Vec<Vec<f64>>,
    /// Full (unreduced) mass matrix, for the ground load
    /// `−Cᵀ M r·a_g` and base shear `rᵀ M a_abs` (B3b: with
    /// arbitrary constraint coefficients neither reduces to the
    /// free-DOF restriction).
    m_full: SparseMatrix,
    free: Vec<usize>,
    n_dof: usize,
    /// Resolved dependent DOFs (rigid links + linear constraints);
    /// empty without constraints.  Slave displacements / velocities
    /// / accelerations are filled from these on output, and slave
    /// force components are carried to the independent DOFs.
    dependent: super::DependentDofs,
    /// Global DOF → free index (for `transpose_apply`).
    g2f: Vec<Option<usize>>,
    /// Influence vectors (full) for TX/TY/TZ.
    influence: [Vec<f64>; 3],
}

fn reduced_system(
    model: &FrameModel3D,
    mass: &MassInput,
) -> Result<(FrameSolver3D, ReducedSystem), FemError> {
    let solver = FrameSolver3D::from_model(model)?;
    let red = solver.reduced();
    if red.free.len() > MAX_DENSE_DOF {
        return Err(FemError::InvalidInput(format!(
            "direct integration is dense: {} free DOFs exceed the {MAX_DENSE_DOF} cap — use modal superposition",
            red.free.len()
        )));
    }
    let k = dense(&red.matrix(&solver.k_global_full()));
    let m_full = model.mass_matrix(mass)?;
    let m = dense(&red.matrix(&m_full));
    let infl = model.influence_vectors();
    Ok((
        solver,
        ReducedSystem {
            k,
            m,
            m_full,
            free: red.free.clone(),
            n_dof: model.n_dof(),
            dependent: red.dependent().clone(),
            g2f: {
                let mut g2f = vec![None; model.n_dof()];
                for (fi, &g) in red.free.iter().enumerate() {
                    g2f[g] = Some(fi);
                }
                g2f
            },
            influence: [infl[0].clone(), infl[1].clone(), infl[2].clone()],
        },
    ))
}

impl ReducedSystem {
    fn restrict(&self, full: &[f64]) -> Vec<f64> {
        self.free
            .iter()
            .map(|&g| full.get(g).copied().unwrap_or(0.0))
            .collect()
    }
    /// `(Cᵀ f)` on the free DOFs (slave force components carried
    /// to their independent DOFs with the coefficients).
    fn transpose_apply(&self, full: &[f64]) -> Vec<f64> {
        let mut out = self.restrict(full);
        for (g, dep) in self.dependent.iter().enumerate() {
            if let Some(terms) = dep {
                let fg = full.get(g).copied().unwrap_or(0.0);
                if fg != 0.0 {
                    for &(a, c) in terms {
                        if let Some(fi) = self.g2f.get(a).copied().flatten() {
                            out[fi] += c * fg;
                        }
                    }
                }
            }
        }
        out
    }
    /// Free values → full vector, slave DOFs filled from the
    /// constraint rows (B3b: previously slaves reported 0).
    fn expand(&self, x: &[f64]) -> Vec<f64> {
        let mut u = vec![0.0; self.n_dof];
        for (fi, &g) in self.free.iter().enumerate() {
            u[g] = x[fi];
        }
        for (g, dep) in self.dependent.iter().enumerate() {
            if let Some(terms) = dep {
                u[g] = terms.iter().map(|&(a, c)| c * u[a]).sum();
            }
        }
        u
    }
}

/// Load vector (reduced) of the excitation at time `step`, plus the
/// ground-acceleration vector (reduced) for absolute-acceleration
/// recovery.  TH1a: the ground term and **every** force pattern are
/// summed here, each force pattern at its own scale value, so
/// dynamic nodal loads on different time functions superpose.
fn excitation_load(sys: &ReducedSystem, exc: &ThExcitation, step: usize) -> (Vec<f64>, Vec<f64>) {
    let mut f = vec![0.0; sys.free.len()];
    let mut g = vec![0.0; sys.free.len()];
    if let Some((dir, accel)) = &exc.ground {
        let s = accel.get(step).copied().unwrap_or(0.0);
        let nrm = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        let d = if nrm > 0.0 {
            [dir[0] / nrm, dir[1] / nrm, dir[2] / nrm]
        } else {
            [1.0, 0.0, 0.0]
        };
        let mut r_full = vec![0.0; sys.n_dof];
        for a in 0..3 {
            for (i, v) in sys.influence[a].iter().enumerate() {
                r_full[i] += d[a] * v;
            }
        }
        let r = sys.restrict(&r_full);
        // Ground load of the constrained system: −Cᵀ M r·a_g
        // (B3b; M_r·r_free only agrees when r satisfies the
        // constraints, i.e. rigid links).
        let mr = sys.transpose_apply(&sys.m_full.matvec(&r_full));
        for i in 0..f.len() {
            f[i] += -mr[i] * s;
            g[i] = r[i] * s;
        }
    }
    for fp in &exc.forces {
        let (pattern, scale) = (&fp.pattern, &fp.scale);
        let s = scale.get(step).copied().unwrap_or(0.0);
        if s == 0.0 {
            continue;
        }
        // Cᵀ p: a force on a slave DOF acts on its independent
        // DOFs through the coefficients (not dropped).
        let p = sys.transpose_apply(pattern);
        for i in 0..f.len() {
            f[i] += p[i] * s;
        }
    }
    (f, g)
}

/// TH2a channel recorder context for [`finish_result`]: the
/// solver (recovery), the excitation (f_ext(t) + equivalent-load
/// decomposition at each sample) and the damping-force operator
/// `C·v` (full node-frame vector from full + reduced velocity).
struct ChannelRecorder<'a> {
    solver: &'a FrameSolver3D,
    exc: &'a ThExcitation,
    specs: &'a [ForceChannelSpec],
    damping_force: &'a dyn Fn(&[f64], &[f64]) -> Vec<f64>,
}

#[allow(clippy::too_many_arguments)]
fn finish_result(
    sys: &ReducedSystem,
    dt: f64,
    disp_r: Vec<Vec<f64>>,
    vel_r: Vec<Vec<f64>>,
    accel_r: Vec<Vec<f64>>,
    _ground_r: &[Vec<f64>],
    ground_accel: Vec<[f64; 3]>,
    recorder: Option<ChannelRecorder<'_>>,
) -> TimeHistoryResult {
    let mut out = TimeHistoryResult::default();
    // TH2a: pre-classify channels; unrecoverable ones are explicit
    // `unavailable`, never a fabricated series.
    let mut wanted_members: Vec<usize> = Vec::new();
    if let Some(rec) = &recorder {
        for spec in rec.specs {
            let unavailable = match spec.kind {
                ForceChannelKind::Member { member, end, comp } => {
                    if end > 1 || comp > 5 {
                        Some(format!(
                            "member channel end {end} / component {comp} out of range"
                        ))
                    } else if member >= rec.solver.model().n_members() {
                        Some(format!("member index {member} does not exist in this run"))
                    } else {
                        if !wanted_members.contains(&member) {
                            wanted_members.push(member);
                        }
                        None
                    }
                }
                ForceChannelKind::Reaction { node, comp } => {
                    if comp > 5 || node >= rec.solver.model().n_nodes() {
                        Some(format!(
                            "reaction channel node {node} / component {comp} out of range"
                        ))
                    } else {
                        None
                    }
                }
                ForceChannelKind::Link { link, comp } => {
                    match rec.solver.model().links().get(link) {
                        Some(super::Link3D::Elastic { .. }) if comp <= 5 => None,
                        Some(super::Link3D::Rigid { .. }) => Some(
                            "rigid general link: constraint force is not recovered as a channel (partial)"
                                .to_string(),
                        ),
                        _ => Some(format!("link index {link} / component {comp} out of range")),
                    }
                }
            };
            out.force_channels.push(RecordedForceChannel {
                id: spec.id,
                key: spec.key.clone(),
                series: Vec::new(),
                unavailable,
            });
        }
    }
    for (i, u) in disp_r.iter().enumerate() {
        out.times.push(i as f64 * dt);
        let full = sys.expand(u);
        for &v in &full {
            if v.abs() > out.peak_disp {
                out.peak_disp = v.abs();
                out.peak_time = i as f64 * dt;
            }
        }
        let vel_full = sys.expand(&vel_r[i]);
        out.disp.push(full.clone());
        out.vel.push(vel_full.clone());
        out.accel.push(sys.expand(&accel_r[i]));
        // Base shear r_dᵀ M a_abs, full vectors (B3b): slave
        // absolute acceleration = constrained relative part plus
        // the ground field at the slave, a_abs = C·a_rel + r·s.
        let mut a_abs = sys.expand(&accel_r[i]);
        for e in 0..3 {
            let ga = ground_accel[i][e];
            if ga != 0.0 {
                for (j, v) in a_abs.iter_mut().enumerate() {
                    *v += sys.influence[e][j] * ga;
                }
            }
        }
        let ma = sys.m_full.matvec(&a_abs);
        let mut bs = [0.0; 3];
        for d in 0..3 {
            bs[d] = dot(&sys.influence[d], &ma);
        }
        out.base_shear.push(bs);
        // TH2a runtime recording at this stored sample.
        if let Some(rec) = &recorder {
            if !rec.specs.is_empty() {
                let n_dof = sys.n_dof;
                let mut f_ext = vec![0.0; n_dof];
                let n_members = rec.solver.model().n_members();
                let mut equiv = vec![[0.0f64; 12]; n_members];
                for fp in &rec.exc.forces {
                    let sc = fp.scale.get(i).copied().unwrap_or(0.0);
                    if sc == 0.0 {
                        continue;
                    }
                    for (j, v) in fp.pattern.iter().enumerate().take(n_dof) {
                        f_ext[j] += v * sc;
                    }
                    for (mi, fe) in fp.member_equiv.iter().enumerate().take(n_members) {
                        for c in 0..12 {
                            equiv[mi][c] += fe[c] * sc;
                        }
                    }
                }
                let cv = (rec.damping_force)(&vel_full, &vel_r[i]);
                let dyn_vec: Vec<f64> = ma.iter().zip(&cv).map(|(a, c)| a + c).collect();
                let recovered = rec.solver.recover_th_channels(
                    &full,
                    &f_ext,
                    &equiv,
                    &dyn_vec,
                    &wanted_members,
                );
                let mut u_global: Option<Vec<f64>> = None;
                for (spec, recorded) in rec.specs.iter().zip(out.force_channels.iter_mut()) {
                    if recorded.unavailable.is_some() {
                        continue;
                    }
                    let value = match spec.kind {
                        ForceChannelKind::Member { member, end, comp } => recovered
                            .as_ref()
                            .ok()
                            .and_then(|(_, ms)| {
                                ms.iter().find(|(mi, _)| *mi == member).map(|(_, f)| f)
                            })
                            .map(|f| f[end * 6 + comp]),
                        ForceChannelKind::Reaction { node, comp } => recovered
                            .as_ref()
                            .ok()
                            .and_then(|(r, _)| r.get(6 * node + comp).copied()),
                        ForceChannelKind::Link { link, comp } => {
                            let ug = u_global.get_or_insert_with(|| {
                                let mut g = full.clone();
                                rec.solver.rotate_to_global(&mut g);
                                g
                            });
                            match rec.solver.model().links().get(link) {
                                Some(super::Link3D::Elastic { k, .. }) => rec
                                    .solver
                                    .model()
                                    .elastic_link_deformation(link, ug)
                                    .ok()
                                    .map(|d| k[comp] * d[comp]),
                                _ => None,
                            }
                        }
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
        }
    }
    out.ground_accel = ground_accel;
    out
}

/// Direct Newmark-β integration of `M·ü + C·u̇ + K·u = f(t)` with
/// Rayleigh damping.  Linear; see module docs for limits.
///
/// Massless DOFs (zero mass row, e.g. lumped-mass rotations) are
/// algebraic: the system is integrated as the index-1 DAE it is
/// (NL round, replacing the X4c zero caliber).  Massive DOFs use
/// Newmark; massless rows enforce the constraint `K·u + C·v = f`
/// exactly at every step, with the trapezoidal relations
/// `v_new = 2·Δu/dt − v_old` and `a_new = 2·Δv/dt − a_old` on
/// those rows (so with no force on a massless DOF its displacement
/// is the exact static condensation `u_a = −K_aa⁻¹·K_ad·u_d`, and
/// velocity / acceleration are the condensed derivatives, not
/// zeros).  Initial values on massless rows come from the
/// constraint and its time derivative (the excitation series is
/// differenced for `ḟ` / `f̈`): with no stiffness-proportional
/// damping the given initial displacement there is projected onto
/// the constraint (named warning when it changes); with
/// stiffness-proportional damping the given displacement is kept
/// and the initial velocity is the one the constraint requires
/// (named warning when it overrides a given velocity).
///
/// # Errors
/// Invalid options, singular / oversized system, zero mass.
pub fn time_history_direct(
    model: &FrameModel3D,
    mass: &MassInput,
    exc: &ThExcitation,
    opts: &TimeHistoryOptions,
) -> Result<TimeHistoryResult, FemError> {
    let n_steps = exc.validate()?;
    check_options(opts, n_steps)?;
    let (solver, sys) = reduced_system(model, mass)?;
    let n = sys.free.len();
    if n == 0 {
        return Err(FemError::InvalidModel("no free DOFs".into()));
    }
    let (dt, gam, bet) = (opts.dt, opts.gamma, opts.beta);
    let [alpha, beta_r] = opts.rayleigh;
    // C = αM + βK; effective stiffness K̂ = K + a0·M + a1·C.
    let a0 = 1.0 / (bet * dt * dt);
    let a1 = gam / (bet * dt);
    let a2 = 1.0 / (bet * dt);
    let a3 = 1.0 / (2.0 * bet) - 1.0;
    let a4 = gam / bet - 1.0;
    let a5 = dt * (gam / (2.0 * bet) - 1.0);
    let a6 = dt * (1.0 - gam);
    let a7 = gam * dt;
    let mut c_mat = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            c_mat[i][j] = alpha * sys.m[i][j] + beta_r * sys.k[i][j];
        }
    }
    // Massless (algebraic) rows: the whole mass row is at/below
    // the regularisation magnitude (lumped-mass rotations are
    // exactly zero; a consistent-mass row has a real diagonal).
    let m_scale = (0..n).map(|i| sys.m[i][i].abs()).fold(0.0, f64::max);
    let massless: Vec<usize> = (0..n)
        .filter(|&i| {
            sys.m[i].iter().all(|v| v.abs() <= 1e-12 * (1.0 + m_scale))
                && sys.m[i][i] <= 1e-12 * (1.0 + sys.m[i][i].abs())
        })
        .collect();
    let is_massless: Vec<bool> = (0..n).map(|i| massless.contains(&i)).collect();
    let massive: Vec<usize> = (0..n).filter(|&i| !is_massless[i]).collect();

    let mut u = sys.restrict(&opts.initial_disp);
    let mut v = sys.restrict(&opts.initial_vel);
    let (f0, g0) = excitation_load(&sys, exc, 0);
    let mut warnings: Vec<String> = Vec::new();
    // Initial acceleration on the massive rows from equilibrium
    // (M_dd solve, regularised on its diagonal as before); the
    // algebraic rows are filled by the DAE initialisation below.
    let mut acc = vec![0.0; n];
    let solve_massive_accel = |u: &[f64], v: &[f64]| -> Result<Vec<f64>, FemError> {
        if massive.is_empty() {
            return Ok(vec![0.0; n]);
        }
        let m_reg: Vec<Vec<f64>> = massive
            .iter()
            .map(|&i| {
                massive
                    .iter()
                    .map(|&j| {
                        sys.m[i][j]
                            + if i == j {
                                1e-12 * (1.0 + sys.m[i][i].abs())
                            } else {
                                0.0
                            }
                    })
                    .collect()
            })
            .collect();
        let l_m = cholesky(&m_reg)?;
        let rhs: Vec<f64> = massive
            .iter()
            .map(|&i| f0[i] - dot(&c_mat[i], v) - dot(&sys.k[i], u))
            .collect();
        let sol = chol_solve(&l_m, &rhs);
        let mut out = vec![0.0; n];
        for (k, &i) in massive.iter().enumerate() {
            out[i] = sol[k];
        }
        Ok(out)
    };

    if massless.is_empty() {
        acc = solve_massive_accel(&u, &v)?;
    } else {
        // DAE initialisation.  Sub-blocks over the algebraic rows:
        // constraint  K_aa·u_a + K_ad·u_d + C_aa·v_a + C_ad·v_d = f_a
        // derivative  K_aa·v_a + K_ad·v_d + C_aa·a_a + C_ad·a_d = ḟ_a
        // (C_aa = β_r·K_aa and C_ad = β_r·K_ad: the αM part is
        // zero on a massless row, and M_ad = 0 by symmetry.)
        let na = massless.len();
        let k_aa: Vec<Vec<f64>> = massless
            .iter()
            .map(|&i| massless.iter().map(|&j| sys.k[i][j]).collect())
            .collect();
        let (lu_aa, perm_aa) = lu_factor(&k_aa).map_err(|_| {
            FemError::InvalidModel(
                "direct time history: massless-DOF stiffness block K_aa is singular (a massless DOF has no stiffness path — mechanism or released rotation with lumped mass); add rotational/nodal mass or restrain it"
                    .into(),
            )
        })?;
        let sub = |mat: &[Vec<f64>], rows: &[usize], cols: &[usize], x: &[f64]| -> Vec<f64> {
            rows.iter()
                .map(|&i| cols.iter().map(|&j| mat[i][j] * x[j]).sum())
                .collect()
        };
        let (f1, _) = excitation_load(&sys, exc, 1);
        let fdot: Vec<f64> = (0..n).map(|i| (f1[i] - f0[i]) / dt).collect();
        let fddot: Vec<f64> = if n_steps >= 3 {
            let (f2, _) = excitation_load(&sys, exc, 2);
            (0..n)
                .map(|i| (f2[i] - 2.0 * f1[i] + f0[i]) / (dt * dt))
                .collect()
        } else {
            vec![0.0; n]
        };
        let named = |rows: &[usize]| -> String {
            const DOF: [&str; 6] = ["DX", "DY", "DZ", "RX", "RY", "RZ"];
            rows.iter()
                .take(6)
                .map(|&i| {
                    let g = sys.free[i];
                    format!("node {} {}", g / 6, DOF[g % 6])
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        if beta_r == 0.0 {
            // C_aa = 0: the constraint fixes u_a (project the
            // given initial displacement onto it), its derivative
            // fixes v_a, and the second derivative fixes a_a once
            // a_d is known.
            let rhs: Vec<f64> = massless
                .iter()
                .enumerate()
                .map(|(r, &i)| f0[i] - sub(&sys.k, &massless, &massive, &u)[r])
                .collect();
            let u_a = lu_solve(&lu_aa, &perm_aa, &rhs);
            let changed: Vec<usize> = massless
                .iter()
                .enumerate()
                .filter(|&(r, &i)| {
                    (u_a[r] - u[i]).abs() > 1e-12 * (1.0 + u[i].abs() + u_a[r].abs())
                })
                .map(|(_, &i)| i)
                .collect();
            if !changed.is_empty() {
                warnings.push(format!(
                    "direct time history: initial displacement on {} massless DOF(s) ({}) is inconsistent with the algebraic constraint K·u = f and was projected onto it (the given value cannot persist on a massless DOF); massive-DOF initial values are unchanged",
                    changed.len(),
                    named(&changed)
                ));
            }
            for (r, &i) in massless.iter().enumerate() {
                u[i] = u_a[r];
            }
            let rhs_v: Vec<f64> = massless
                .iter()
                .enumerate()
                .map(|(r, &i)| fdot[i] - sub(&sys.k, &massless, &massive, &v)[r])
                .collect();
            let v_a = lu_solve(&lu_aa, &perm_aa, &rhs_v);
            let v_changed: Vec<usize> = massless
                .iter()
                .enumerate()
                .filter(|&(r, &i)| {
                    (v_a[r] - v[i]).abs() > 1e-12 * (1.0 + v[i].abs() + v_a[r].abs())
                })
                .map(|(_, &i)| i)
                .collect();
            if !v_changed.is_empty() {
                warnings.push(format!(
                    "direct time history: initial velocity on {} massless DOF(s) ({}) is inconsistent with the derivative of the algebraic constraint and was replaced by the condensed velocity",
                    v_changed.len(),
                    named(&v_changed)
                ));
            }
            for (r, &i) in massless.iter().enumerate() {
                v[i] = v_a[r];
            }
            acc = solve_massive_accel(&u, &v)?;
            let rhs_a: Vec<f64> = massless
                .iter()
                .enumerate()
                .map(|(r, &i)| fddot[i] - sub(&sys.k, &massless, &massive, &acc)[r])
                .collect();
            let a_a = lu_solve(&lu_aa, &perm_aa, &rhs_a);
            for (r, &i) in massless.iter().enumerate() {
                acc[i] = a_a[r];
            }
            let _ = na;
        } else {
            // C_aa = β_r·K_aa invertible: the given u_a persists,
            // the constraint fixes v_a, its derivative fixes a_a.
            let rhs_v: Vec<f64> = massless
                .iter()
                .enumerate()
                .map(|(r, &i)| {
                    (f0[i]
                        - sub(&sys.k, &massless, &massive, &u)[r]
                        - sub(&sys.k, &massless, &massless, &u)[r]
                        - sub(&c_mat, &massless, &massive, &v)[r])
                        / beta_r
                })
                .collect();
            // K_aa·v_a = rhs_v  (C_aa·v_a = β_r·K_aa·v_a)
            let v_a = lu_solve(&lu_aa, &perm_aa, &rhs_v);
            let v_changed: Vec<usize> = massless
                .iter()
                .enumerate()
                .filter(|&(r, &i)| {
                    (v_a[r] - v[i]).abs() > 1e-12 * (1.0 + v[i].abs() + v_a[r].abs())
                })
                .map(|(_, &i)| i)
                .collect();
            if !v_changed.is_empty() {
                warnings.push(format!(
                    "direct time history: initial velocity on {} massless DOF(s) ({}) is inconsistent with the algebraic constraint K·u + C·v = f and was replaced by the velocity the constraint requires (the given initial displacement is kept)",
                    v_changed.len(),
                    named(&v_changed)
                ));
            }
            for (r, &i) in massless.iter().enumerate() {
                v[i] = v_a[r];
            }
            acc = solve_massive_accel(&u, &v)?;
            // C_aa·a_a = ḟ_a − K_aa·v_a − K_ad·v_d − C_ad·a_d
            let rhs_a: Vec<f64> = massless
                .iter()
                .enumerate()
                .map(|(r, &i)| {
                    (fdot[i]
                        - sub(&sys.k, &massless, &massless, &v)[r]
                        - sub(&sys.k, &massless, &massive, &v)[r]
                        - sub(&c_mat, &massless, &massive, &acc)[r])
                        / beta_r
                })
                .collect();
            let a_a = lu_solve(&lu_aa, &perm_aa, &rhs_a);
            for (r, &i) in massless.iter().enumerate() {
                acc[i] = a_a[r];
            }
        }
    }

    // Effective matrix of one step.  Massive rows: the Newmark
    // K̂ = K + a0·M + a1·C.  Algebraic rows: the constraint at the
    // new step with v_a,new = 2·Δu_a/dt − v_a,old and
    // v_d,new = a1·u_d,new − a1·u_d,old − a4·v_d,old − a5·a_d,old
    // substituted, i.e.
    // (K_ad + a1·C_ad)·u_d,new + (K_aa + (2/dt)·C_aa)·u_a,new
    //   = f_a,new + C_ad·(a1·u_d + a4·v_d + a5·a_d)
    //     + C_aa·(2·u_a/dt + v_a)        (old values on the right)
    let mut a_mat = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            a_mat[i][j] = if is_massless[i] {
                if is_massless[j] {
                    sys.k[i][j] + (2.0 / dt) * c_mat[i][j]
                } else {
                    sys.k[i][j] + a1 * c_mat[i][j]
                }
            } else {
                sys.k[i][j] + a0 * sys.m[i][j] + a1 * c_mat[i][j]
            };
        }
    }
    // No massless rows: the classic SPD Cholesky path, unchanged.
    let chol = if massless.is_empty() {
        Some(cholesky(&a_mat)?)
    } else {
        None
    };
    let lu = if massless.is_empty() {
        None
    } else {
        Some(lu_factor(&a_mat)?)
    };

    let mut disp_r = vec![u.clone()];
    let mut vel_r = vec![v.clone()];
    let mut accel_r = vec![acc.clone()];
    let mut ground_r = vec![g0];
    for step in 1..n_steps {
        let (f, g) = excitation_load(&sys, exc, step);
        // f̂ = f + M(a0 u + a2 v + a3 a) + C(a1 u + a4 v + a5 a)
        // on massive rows; the algebraic right-hand side above.
        let mu: Vec<f64> = (0..n)
            .map(|i| a0 * u[i] + a2 * v[i] + a3 * acc[i])
            .collect();
        let cu: Vec<f64> = (0..n)
            .map(|i| a1 * u[i] + a4 * v[i] + a5 * acc[i])
            .collect();
        let mm = matvec(&sys.m, &mu);
        let cm = matvec(&c_mat, &cu);
        let mut f_hat: Vec<f64> = (0..n).map(|i| f[i] + mm[i] + cm[i]).collect();
        for &i in &massless {
            let mut rhs = f[i];
            for &j in &massive {
                rhs += c_mat[i][j] * cu[j];
            }
            for &j in &massless {
                rhs += c_mat[i][j] * (2.0 * u[j] / dt + v[j]);
            }
            f_hat[i] = rhs;
        }
        let u_new = match (&chol, &lu) {
            (Some(l), _) => chol_solve(l, &f_hat),
            (_, Some((lu, perm))) => lu_solve(lu, perm, &f_hat),
            _ => unreachable!(),
        };
        let mut acc_new: Vec<f64> = (0..n)
            .map(|i| a0 * (u_new[i] - u[i]) - a2 * v[i] - a3 * acc[i])
            .collect();
        let mut v_new: Vec<f64> = (0..n)
            .map(|i| v[i] + a6 * acc[i] + a7 * acc_new[i])
            .collect();
        // Algebraic rows: trapezoidal velocity / acceleration
        // recurrence (exact for the condensed motion when the
        // massive rows use the average-acceleration Newmark).
        for &i in &massless {
            v_new[i] = 2.0 * (u_new[i] - u[i]) / dt - v[i];
            acc_new[i] = 2.0 * (v_new[i] - v[i]) / dt - acc[i];
        }
        u = u_new;
        v = v_new;
        acc = acc_new;
        disp_r.push(u.clone());
        vel_r.push(v.clone());
        accel_r.push(acc.clone());
        ground_r.push(g);
    }
    // TH2a damping force C·v = α·M·v + β·K·v (full vectors, so
    // support rows are present for the reaction definition).
    let damping_force = |vel_full: &[f64], _vel_r: &[f64]| -> Vec<f64> {
        let mv = sys.m_full.matvec(vel_full);
        let kv = solver.k_original().matvec(vel_full);
        mv.iter()
            .zip(&kv)
            .map(|(m, k)| alpha * m + beta_r * k)
            .collect()
    };
    let mut out = finish_result(
        &sys,
        dt,
        disp_r,
        vel_r,
        accel_r,
        &ground_r,
        (0..n_steps).map(|step| exc.ground_vector(step)).collect(),
        Some(ChannelRecorder {
            solver: &solver,
            exc,
            specs: &opts.force_channels,
            damping_force: &damping_force,
        }),
    );
    out.warnings.extend(warnings);
    if !massless.is_empty() {
        const DOF: [&str; 6] = ["DX", "DY", "DZ", "RX", "RY", "RZ"];
        let named: Vec<String> = massless
            .iter()
            .take(6)
            .map(|&i| {
                let g = sys.free[i];
                format!("node {} {}", g / 6, DOF[g % 6])
            })
            .collect();
        out.warnings.push(format!(
            "direct time history: {} massless DOF(s) ({}{}) integrated as algebraic DAE rows (K·u + C·v = f enforced each step, trapezoidal velocity/acceleration recurrence — static condensation, not zero values); add rotational/nodal mass if those DOFs should carry inertia",
            massless.len(),
            named.join(", "),
            if massless.len() > 6 { ", ..." } else { "" }
        ));
    }
    Ok(out)
}

/// Modal-superposition time history: `n_modes` modes, uniform modal
/// damping `opts.zeta`, per-mode SDOF Newmark integration (zero initial
/// conditions; initial displacement is projected modally).
///
/// # Errors
/// As [`time_history_direct`], plus eigen-solver failures.
pub fn time_history_modal(
    model: &FrameModel3D,
    mass: &MassInput,
    exc: &ThExcitation,
    n_modes: usize,
    opts: &TimeHistoryOptions,
) -> Result<TimeHistoryResult, FemError> {
    let n_steps = exc.validate()?;
    check_options(opts, n_steps)?;
    let (solver, sys) = reduced_system(model, mass)?;
    let modal = modal_analysis_with(&solver, mass, n_modes.max(1), EigenOptions::default())?;
    let n = sys.free.len();
    let (dt, gam, bet) = (opts.dt, opts.gamma, opts.beta);
    // Modal load series per mode (TH1a): ground −Γ_d·a_g(t) plus
    // φᵀCᵀp_i·scale_i(t) for every force pattern, summed per step.
    // Node-frame shapes (the reduced system is in node frames;
    // `modal.shapes` are global).  Force factor φᵀCᵀp (B3b).
    let shapes_r: Vec<Vec<f64>> = modal.shapes_node.iter().map(|s| sys.restrict(s)).collect();
    let ground_factor: Vec<f64> = match &exc.ground {
        Some((dir, _)) => {
            let nrm = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
                .sqrt()
                .max(1e-300);
            // X4a: excitation caliber Γ_exc = φᵀCᵀM·r_full, not
            // the table Γ (they differ under constraints /
            // consistent mass).
            modal
                .excitation_participation
                .iter()
                .map(|p| -(p[0] * dir[0] + p[1] * dir[1] + p[2] * dir[2]) / nrm)
                .collect()
        }
        None => vec![0.0; modal.omega.len()],
    };
    let force_factors: Vec<Vec<f64>> = exc
        .forces
        .iter()
        .map(|fp| {
            let p = sys.transpose_apply(&fp.pattern);
            shapes_r.iter().map(|phi| dot(phi, &p)).collect()
        })
        .collect();
    let modal_load = |mi: usize, step: usize| -> f64 {
        let mut f = 0.0;
        if let Some((_, accel)) = &exc.ground {
            f += ground_factor[mi] * accel.get(step).copied().unwrap_or(0.0);
        }
        for (fi, fp) in exc.forces.iter().enumerate() {
            f += force_factors[fi][mi] * fp.scale.get(step).copied().unwrap_or(0.0);
        }
        f
    };
    let u0 = sys.restrict(&opts.initial_disp);
    let v0 = sys.restrict(&opts.initial_vel);
    let mut disp_r = vec![vec![0.0; n]; n_steps];
    let mut vel_r = vec![vec![0.0; n]; n_steps];
    let mut accel_r = vec![vec![0.0; n]; n_steps];
    for (mi, &w) in modal.omega.iter().enumerate() {
        if w <= 0.0 {
            continue;
        }
        let phi = &shapes_r[mi];
        // Modal initial conditions q0 = φᵀM u0 (mass-normalised shapes).
        let mu0 = matvec(&sys.m, &u0);
        let mv0 = matvec(&sys.m, &v0);
        let mut q = dot(phi, &mu0);
        let mut qd = dot(phi, &mv0);
        let zeta_i = opts.zeta_per_mode.get(mi).copied().unwrap_or(opts.zeta);
        let c = 2.0 * zeta_i * w;
        let k = w * w;
        let mut qdd = modal_load(mi, 0) - c * qd - k * q;
        let k_hat = k + 1.0 / (bet * dt * dt) + gam * c / (bet * dt);
        for step in 0..n_steps {
            if step > 0 {
                let f_hat = modal_load(mi, step)
                    + (q / (bet * dt * dt) + qd / (bet * dt) + qdd * (1.0 / (2.0 * bet) - 1.0))
                    + c * (gam * q / (bet * dt)
                        + qd * (gam / bet - 1.0)
                        + qdd * dt * (gam / (2.0 * bet) - 1.0));
                let q_new = f_hat / k_hat;
                let qdd_new = (q_new - q) / (bet * dt * dt)
                    - qd / (bet * dt)
                    - qdd * (1.0 / (2.0 * bet) - 1.0);
                qd += dt * (1.0 - gam) * qdd + gam * dt * qdd_new;
                q = q_new;
                qdd = qdd_new;
            }
            for i in 0..n {
                disp_r[step][i] += phi[i] * q;
                vel_r[step][i] += phi[i] * qd;
                accel_r[step][i] += phi[i] * qdd;
            }
        }
    }
    let ground_r: Vec<Vec<f64>> = (0..n_steps)
        .map(|step| excitation_load(&sys, exc, step).1)
        .collect();
    // TH2a modal damping force C·v = M·Φ·(2ζω ⊙ ΦᵀM_r·v_r),
    // expanded to full vectors for support rows.
    let m_phi: Vec<Vec<f64>> = shapes_r
        .iter()
        .map(|phi| sys.m_full.matvec(&sys.expand(phi)))
        .collect();
    let omega = modal.omega.clone();
    let zeta = opts.zeta;
    let zeta_per_mode = opts.zeta_per_mode.clone();
    let damping_force = |_vel_full: &[f64], vel_r: &[f64]| -> Vec<f64> {
        let mv_r = matvec(&sys.m, vel_r);
        let mut out = vec![0.0; sys.n_dof];
        for (mi, phi) in shapes_r.iter().enumerate() {
            if omega[mi] <= 0.0 {
                continue;
            }
            let zeta_i = zeta_per_mode.get(mi).copied().unwrap_or(zeta);
            let coeff = 2.0 * zeta_i * omega[mi] * dot(phi, &mv_r);
            if coeff != 0.0 {
                for (j, v) in m_phi[mi].iter().enumerate() {
                    out[j] += coeff * v;
                }
            }
        }
        out
    };
    let mut result = finish_result(
        &sys,
        dt,
        disp_r,
        vel_r,
        accel_r,
        &ground_r,
        (0..n_steps).map(|step| exc.ground_vector(step)).collect(),
        Some(ChannelRecorder {
            solver: &solver,
            exc,
            specs: &opts.force_channels,
            damping_force: &damping_force,
        }),
    );
    // X4a modal truncation: cumulative effective-mass ratio in
    // each excited ground direction (denominator = mobilised /
    // free-DOF mass, the table caliber) below the threshold
    // warns by direction / percentage instead of silently
    // truncating the response.
    if opts.modal_mass_ratio_warn > 0.0
        && let Some((dir, _)) = &exc.ground
        && !modal.omega.is_empty()
    {
        let last = modal.omega.len() - 1;
        for d in 0..3 {
            if dir[d] == 0.0 {
                continue;
            }
            let ratio = modal.cumulative_ratio(last, d);
            if ratio < opts.modal_mass_ratio_warn {
                result.warnings.push(format!(
                    "modal time history: cumulative effective mass in {} is {:.1}% of the mobilised (free-DOF) mass, below the {:.0}% threshold — increase the number of modes",
                    ["X", "Y", "Z"][d],
                    ratio * 100.0,
                    opts.modal_mass_ratio_warn * 100.0
                ));
            }
        }
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// Harmonic response
// ---------------------------------------------------------------------------

/// Steady-state harmonic result: per frequency, full-DOF displacement
/// amplitude and phase (rad, response lagging the excitation).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct HarmonicResult {
    pub freqs_hz: Vec<f64>,
    pub amplitude: Vec<Vec<f64>>,
    pub phase: Vec<Vec<f64>>,
    /// Peak amplitude over all DOFs per frequency.
    pub peak: Vec<f64>,
    /// Resonance frequencies (Hz): local maxima of `peak`.
    pub resonances_hz: Vec<f64>,
    /// Excitation summary filled by the caller layer (TH1a
    /// pitfall 11) for the CSV header; empty from the solver.
    pub summary: String,
}

/// Modal steady-state harmonic sweep.  `exc` carries the amplitude:
/// ground acceleration amplitude (m/s²) or force-pattern amplitude
/// (the first series value is the amplitude).
///
/// # Errors
/// Invalid frequencies, eigen failures.
pub fn harmonic_response(
    model: &FrameModel3D,
    mass: &MassInput,
    exc: &ThExcitation,
    freqs_hz: &[f64],
    n_modes: usize,
    zeta: f64,
) -> Result<HarmonicResult, FemError> {
    harmonic_response_per_mode(model, mass, exc, freqs_hz, n_modes, &[zeta])
}

/// GD: harmonic sweep with per-mode damping ratios `zeta[i]`
/// (group damping; a single entry = uniform).  Replaces the
/// uniform ratio — never superposed.
pub fn harmonic_response_per_mode(
    model: &FrameModel3D,
    mass: &MassInput,
    exc: &ThExcitation,
    freqs_hz: &[f64],
    n_modes: usize,
    zeta: &[f64],
) -> Result<HarmonicResult, FemError> {
    if freqs_hz.is_empty() || freqs_hz.iter().any(|f| !f.is_finite() || *f < 0.0) {
        return Err(FemError::InvalidInput(
            "harmonic frequencies must be finite and ≥ 0".into(),
        ));
    }
    if zeta.is_empty() || zeta.iter().any(|z| !(*z > 0.0 && *z < 1.0)) {
        return Err(FemError::InvalidInput(
            "harmonic damping ratio zeta must be in (0, 1)".into(),
        ));
    }
    let zeta_of = |mi: usize| {
        zeta.get(mi)
            .copied()
            .unwrap_or_else(|| zeta[zeta.len() - 1])
    };
    // TH1a: amplitudes are the first series values (harmonic
    // excitation has no time function — the caller labels this).
    // TH2b: each force pattern carries a phase (degrees); the
    // complex load factor is amp·e^{iφ} with the ground as the
    // phase-0 reference and positive φ = load leads, i.e.
    // F(t) = Re{amp·e^{i(ωt+φ)}}.
    if exc.is_empty() {
        return Err(FemError::InvalidInput(
            "harmonic excitation is empty (no ground motion, no force pattern)".into(),
        ));
    }
    let (solver, sys) = reduced_system(model, mass)?;
    let modal = modal_analysis_with(&solver, mass, n_modes.max(1), EigenOptions::default())?;
    let shapes_r: Vec<Vec<f64>> = modal.shapes_node.iter().map(|s| sys.restrict(s)).collect();
    let mut load_factor = vec![0.0; modal.omega.len()];
    let mut load_factor_im = vec![0.0; modal.omega.len()];
    if let Some((dir, accel)) = &exc.ground {
        let amp = accel.first().copied().unwrap_or(0.0);
        let nrm = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
            .sqrt()
            .max(1e-300);
        // X4a: excitation caliber (see modal time history).
        for (mi, p) in modal.excitation_participation.iter().enumerate() {
            load_factor[mi] += -(p[0] * dir[0] + p[1] * dir[1] + p[2] * dir[2]) / nrm * amp;
        }
    }
    for fp in &exc.forces {
        let amp = fp.scale.first().copied().unwrap_or(0.0);
        let (sn, c) = fp.phase_deg.to_radians().sin_cos();
        let p = sys.transpose_apply(&fp.pattern);
        for (mi, phi) in shapes_r.iter().enumerate() {
            let g = dot(phi, &p) * amp;
            load_factor[mi] += g * c;
            load_factor_im[mi] += g * sn;
        }
    }
    let n = sys.free.len();
    let mut out = HarmonicResult {
        freqs_hz: freqs_hz.to_vec(),
        ..Default::default()
    };
    for &f in freqs_hz {
        let w = 2.0 * std::f64::consts::PI * f;
        let mut re = vec![0.0; n];
        let mut im = vec![0.0; n];
        for (mi, &wi) in modal.omega.iter().enumerate() {
            if wi <= 0.0 {
                continue;
            }
            // q = (lf_re + i·lf_im) / (wi² − w² + 2iζ·wi·w)
            let (dr, di) = (wi * wi - w * w, 2.0 * zeta_of(mi) * wi * w);
            let den = dr * dr + di * di;
            if den <= 0.0 {
                continue;
            }
            let (lr, li) = (load_factor[mi], load_factor_im[mi]);
            let (qr, qi) = ((lr * dr + li * di) / den, (li * dr - lr * di) / den);
            for i in 0..n {
                re[i] += shapes_r[mi][i] * qr;
                im[i] += shapes_r[mi][i] * qi;
            }
        }
        // Expand the complex response first (slave = Σ c·master,
        // sign included), then magnitude / phase per DOF (B3b:
        // expanding amplitudes would lose the coefficient sign).
        let re_full = sys.expand(&re);
        let im_full = sys.expand(&im);
        let amp_full: Vec<f64> = re_full
            .iter()
            .zip(&im_full)
            .map(|(r, i)| (r * r + i * i).sqrt())
            .collect();
        let phase_full: Vec<f64> = re_full
            .iter()
            .zip(&im_full)
            .map(|(r, i)| (-i).atan2(*r))
            .collect();
        out.peak.push(amp_full.iter().copied().fold(0.0, f64::max));
        out.amplitude.push(amp_full);
        out.phase.push(phase_full);
    }
    for i in 1..out.peak.len().saturating_sub(1) {
        if out.peak[i] >= out.peak[i - 1] && out.peak[i] >= out.peak[i + 1] && out.peak[i] > 0.0 {
            out.resonances_hz.push(out.freqs_hz[i]);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Pushover
// ---------------------------------------------------------------------------

/// One formed plastic hinge.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HingeEvent {
    pub member: usize,
    /// 0 = i end, 1 = j end.
    pub end: usize,
    /// Local bending axis: 1 = y, 2 = z.
    pub axis: usize,
    /// Load factor λ at formation.
    pub lambda: f64,
    /// Control displacement (m) at formation.
    pub control_disp: f64,
    /// Yield moment reached (N·m).
    pub moment: f64,
}

/// One explicitly assigned pushover hinge (X2): only the listed
/// member end / bending axis gets a hinge spring, with its own
/// backbone.  See [`PushoverOptions::hinges`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PushoverHingeSpec {
    /// Member index (model order).
    pub member: usize,
    /// 0 = i end, 1 = j end.
    pub end: usize,
    /// Local bending axis: 1 = y, 2 = z.
    pub axis: usize,
    /// Yield moment M_y (N·m), > 0.
    pub my: f64,
    /// Ultimate moment M_u (N·m); 0 = 1.1·M_y.
    pub mu: f64,
    /// Yield rotation θ_y (rad), > 0.
    pub theta_y: f64,
    /// Ultimate rotation θ_u (rad), ≥ θ_y.
    pub theta_u: f64,
}

/// Pushover input.  `pattern` is the lateral nodal-force pattern (full
/// vector); λ scales it.  `gravity` is a constant preload pattern.
/// Hinges are rotational springs in series with member ends with a
/// bilinear backbone: elastic stiffness `M_y/θ_y`, yield at
/// `(θ_y, M_y)`, hardening to `(θ_u, M_u)`, then perfectly plastic.
/// By default (`hinges: None`) every unreleased member end gets a
/// hinge on both bending axes with the global backbone below; with
/// `hinges: Some(specs)` only the listed ends/axes get hinges, each
/// with its own backbone (a listed hinge on a pinned end is skipped
/// with a warning).  Defaults are labelled partial in the GUI — no
/// FEMA 356 hinge table is verified here.
#[derive(Debug, Clone)]
pub struct PushoverOptions {
    pub pattern: Vec<f64>,
    pub gravity: Vec<f64>,
    /// Global DOF index (6·node + component) of the control displacement.
    pub control_dof: usize,
    /// Target control displacement (m, sign follows the pattern).
    pub target_disp: f64,
    /// Yield moment per member (N·m); empty = `yield_moment` for all.
    pub yield_moments: Vec<f64>,
    pub yield_moment: f64,
    /// Ultimate moment (N·m); 0 = 1.1·M_y.
    pub ultimate_moment: f64,
    /// Yield rotation θ_y (rad) of the hinge spring.
    pub theta_y: f64,
    /// Ultimate rotation θ_u (rad).
    pub theta_u: f64,
    /// Displacement increments to the target.
    pub steps: usize,
    /// Explicit hinge assignment (X2).  `None` = hinge at every
    /// unreleased member end, both axes, global backbone.
    /// `Some(specs)` = hinges only where listed (possibly none:
    /// purely elastic pushover), per-hinge backbone; the global
    /// `yield_moment` / `ultimate_moment` / `theta_*` and
    /// `yield_moments` are then unused.
    pub hinges: Option<Vec<PushoverHingeSpec>>,
}

impl Default for PushoverOptions {
    fn default() -> Self {
        Self {
            pattern: Vec::new(),
            gravity: Vec::new(),
            control_dof: 0,
            target_disp: 0.1,
            yield_moments: Vec::new(),
            yield_moment: 1.0e5,
            ultimate_moment: 0.0,
            theta_y: 0.005,
            theta_u: 0.02,
            steps: 50,
            hinges: None,
        }
    }
}

/// Per-hinge state at one converged pushover step (W1 Hinge Table).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PushoverHingeState {
    pub member: usize,
    pub end: usize,
    pub axis: usize,
    /// Hinge spring rotation θ (rad).
    pub theta: f64,
    /// Backbone moment (N·m, signed with θ; equals the element end
    /// moment at the hinged DOF by augmented-DOF equilibrium).
    pub moment: f64,
    /// 0 elastic / 1 yielded / 2 beyond θu.
    pub state: u8,
}

/// Pushover capacity curve and hinge sequence.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PushoverResult {
    /// `(control displacement m, base shear N)` points.
    pub curve: Vec<[f64; 2]>,
    /// Full displacement vector (length `n_dof`, global DOF order) of
    /// every curve point, aligned with [`curve`](Self::curve): the
    /// initial zero vector, then each converged step (restrained DOFs
    /// carry their prescribed value).  For deformation animation.
    pub displacements: Vec<Vec<f64>>,
    /// W1: member end forces (local 12 per member, model order) at
    /// every curve point, recorded at run time from the augmented
    /// state (hinged end rotations are the augmented DOFs, so a
    /// yielded hinge moment is the true backbone moment, never an
    /// elastic k·u recovery from nodal displacements).  Empty for
    /// the fibre path (labelled unavailable in the GUI).
    pub member_forces: Vec<Vec<[f64; 12]>>,
    /// W1: support reactions (full DOF vector, global axes; zero at
    /// free DOFs) at every curve point: internal force (elastic
    /// augmented stiffness + hinge springs) minus the applied
    /// gravity + λ·pattern at restrained DOFs.  Empty for fibre.
    pub reactions: Vec<Vec<f64>>,
    /// W1: per-hinge state at every curve point.  Empty for fibre.
    pub hinge_states: Vec<Vec<PushoverHingeState>>,
    pub hinges: Vec<HingeEvent>,
    /// True when Newton failed / the tangent went singular (mechanism)
    /// before the target displacement.
    pub mechanism: bool,
    /// Peak |base shear| on the curve (N).
    pub peak_shear: f64,
    /// Final control displacement reached (m).
    pub final_disp: f64,
    pub warnings: Vec<String>,
    /// Capacity-spectrum coefficients the caller used for the
    /// Sd/Sa conversion (X2: GUI-editable, defaults Γ·φ = 1.3,
    /// α = 0.8; carried here so dialogs/reports/CSV always show
    /// the values actually used, never hard-coded invisibly).
    pub capacity_gamma_phi: f64,
    pub capacity_alpha: f64,
}

impl Default for PushoverResult {
    fn default() -> Self {
        Self {
            curve: Vec::new(),
            displacements: Vec::new(),
            member_forces: Vec::new(),
            reactions: Vec::new(),
            hinge_states: Vec::new(),
            hinges: Vec::new(),
            mechanism: false,
            peak_shear: 0.0,
            final_disp: 0.0,
            warnings: Vec::new(),
            capacity_gamma_phi: 1.3,
            capacity_alpha: 0.8,
        }
    }
}

/// Dense Gaussian elimination with partial pivoting.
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

struct Hinge {
    member: usize,
    end: usize,
    axis: usize,
    node: usize,
    /// Local axis row (direction cosines) for the node rotation.
    row: [f64; 3],
    /// Augmented DOF index of the element-end rotation.
    aug: usize,
    my: f64,
    mu: f64,
    theta_y: f64,
    theta_u: f64,
    yielded: bool,
    /// X4b: committed plastic rotation / kinematic backstress.
    /// The hinge used to be a total-deformation backbone, so a
    /// yielded hinge that unloaded during redistribution retraced
    /// the backbone and "self-healed" (moment back on the elastic
    /// line, no residual rotation).  Now unloading/reloading is
    /// elastic at `kh` with a residual plastic rotation; the
    /// committed state only advances at converged steps, trial
    /// Newton evaluations map from it deterministically.
    theta_p: f64,
    alpha: f64,
}

impl Hinge {
    /// Moment, tangent and trial committed state at spring
    /// rotation `theta`, mapped from the committed state.
    /// Monotonic loading reproduces the bilinear backbone exactly
    /// (elastic `kh = My/θy`, hardening slope
    /// `(Mu−My)/(θu−θy)`, plateau at `Mu`); unloading is elastic
    /// at `kh` (kinematic hardening, no degradation — partial).
    fn eval(&self, theta: f64) -> (f64, f64, f64, f64) {
        let kh = self.my / self.theta_y;
        let hard = if self.theta_u > self.theta_y {
            ((self.mu - self.my) / (self.theta_u - self.theta_y)).max(0.0)
        } else {
            0.0
        };
        // Kinematic hardening modulus giving monotonic tangent
        // `hard`: kh·Hk/(kh+Hk) = hard.
        let hk = if hard <= 0.0 {
            0.0
        } else if hard < kh {
            hard * kh / (kh - hard)
        } else {
            99.0 * kh
        };
        let m_trial = kh * (theta - self.theta_p);
        let xi = m_trial - self.alpha;
        let (mut moment, mut tangent, mut theta_p, mut alpha) = if xi.abs() <= self.my {
            (m_trial, kh, self.theta_p, self.alpha)
        } else {
            let s = xi.signum();
            let dgamma = (xi.abs() - self.my) / (kh + hk);
            let theta_p = self.theta_p + s * dgamma;
            let alpha = self.alpha + s * hk * dgamma;
            let moment = kh * (theta - theta_p);
            // Tiny residual tangent (1e-7·kh) regularises the
            // Newton system once every spring at a node has
            // yielded; it does not measurably change the
            // capacity curve.
            let tangent = hard.max(kh * 1e-7);
            (moment, tangent, theta_p, alpha)
        };
        if moment.abs() > self.mu {
            // Plateau cap at Mu (θ beyond θu on the backbone).
            let s = moment.signum();
            moment = s * self.mu;
            tangent = kh * 1e-7;
            theta_p = theta - moment / kh;
            alpha = moment - s * self.my;
        }
        (moment, tangent, theta_p, alpha)
    }

    /// Backbone moment and tangent stiffness at spring rotation `theta`.
    fn backbone(&self, theta: f64) -> (f64, f64) {
        let (moment, tangent, _, _) = self.eval(theta);
        (moment, tangent)
    }

    /// Advance the committed plastic state to `theta` (converged
    /// steps only).
    fn commit(&mut self, theta: f64) {
        let (_, _, theta_p, alpha) = self.eval(theta);
        self.theta_p = theta_p;
        self.alpha = alpha;
        if theta.abs() >= self.theta_y {
            self.yielded = true;
        }
    }
}

/// W1 run-time recording of one converged pushover state: member end
/// forces from the augmented local displacements (hinged rotations
/// are augmented DOFs), reactions from the full internal force
/// (elastic augmented stiffness + hinge springs) minus applied
/// gravity + λ·pattern at restrained DOFs, and per-hinge states.
#[allow(clippy::too_many_arguments)]
fn pushover_record(
    model: &FrameModel3D,
    k_el: &[Vec<f64>],
    member_maps: &[[Vec<(usize, f64)>; 12]],
    member_k: &[[[f64; 12]; 12]],
    hinges: &[Hinge],
    fixed: &[bool],
    free: &[usize],
    u: &[f64],
    lambda: f64,
    pattern: &[f64],
    gravity: &[f64],
) -> (Vec<[f64; 12]>, Vec<f64>, Vec<PushoverHingeState>) {
    let n_dof = model.n_dof();
    let n_aug = k_el.len();
    let mut ua = vec![0.0; n_aug];
    for &(node, dof, value) in &model.fixed_dofs {
        ua[6 * node + dof] = value;
    }
    for (fi, &g) in free.iter().enumerate() {
        ua[g] = u[fi];
    }
    let mut forces = Vec::with_capacity(member_maps.len());
    for (map, k) in member_maps.iter().zip(member_k) {
        let mut d = [0.0; 12];
        for (ld, terms) in map.iter().enumerate() {
            d[ld] = terms.iter().map(|&(g, c)| c * ua[g]).sum();
        }
        let mut f = [0.0; 12];
        for a in 0..12 {
            f[a] = (0..12).map(|b| k[a][b] * d[b]).sum();
        }
        forces.push(f);
    }
    let mut internal = vec![0.0; n_dof];
    for i in 0..n_dof {
        internal[i] = (0..n_aug).map(|j| k_el[i][j] * ua[j]).sum();
    }
    let mut states = Vec::with_capacity(hinges.len());
    for h in hinges {
        let rot: f64 = (0..3).map(|d| h.row[d] * ua[6 * h.node + 3 + d]).sum();
        let theta = rot - ua[h.aug];
        let (moment, _) = h.backbone(theta);
        for d in 0..3 {
            internal[6 * h.node + 3 + d] += h.row[d] * moment;
        }
        states.push(PushoverHingeState {
            member: h.member,
            end: h.end,
            axis: h.axis,
            theta,
            moment,
            // Yielded is latched: a hinge that yielded and then
            // unloaded (residual plastic rotation) stays state 1,
            // it does not self-heal back to elastic.
            state: if theta.abs() > h.theta_u {
                2
            } else if h.yielded || theta.abs() >= h.theta_y {
                1
            } else {
                0
            },
        });
    }
    let mut reactions = vec![0.0; n_dof];
    for i in 0..n_dof {
        if fixed[i] {
            let ext = gravity.get(i).copied().unwrap_or(0.0)
                + lambda * pattern.get(i).copied().unwrap_or(0.0);
            reactions[i] = internal[i] - ext;
        }
    }
    (forces, reactions, states)
}

/// Displacement-controlled lumped-hinge pushover (see module docs).
/// Frame members only: shells, links and node springs of the model are
/// not carried into the tangent (reported as a warning); member loads
/// other than the two nodal patterns are ignored.
///
/// # Errors
/// Invalid options or a singular elastic tangent.
// Negated comparisons below are deliberate NaN guards on user input.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn pushover(model: &FrameModel3D, opts: &PushoverOptions) -> Result<PushoverResult, FemError> {
    if opts.pattern.iter().all(|v| *v == 0.0) {
        return Err(FemError::InvalidInput(
            "pushover load pattern is zero".into(),
        ));
    }
    if opts.control_dof >= model.n_dof() {
        return Err(FemError::InvalidInput(
            "pushover control DOF out of range".into(),
        ));
    }
    if opts.steps == 0 {
        return Err(FemError::InvalidInput("pushover needs steps ≥ 1".into()));
    }
    let yield_of = |mi: usize| -> f64 {
        opts.yield_moments
            .get(mi)
            .copied()
            .filter(|v| *v > 0.0)
            .unwrap_or(opts.yield_moment)
    };
    if opts.hinges.is_none() {
        if !(opts.theta_y > 0.0) || !(opts.theta_u >= opts.theta_y) {
            return Err(FemError::InvalidInput("pushover needs 0 < θy ≤ θu".into()));
        }
        if !(yield_of(0) > 0.0) {
            return Err(FemError::InvalidInput(
                "pushover yield moment must be > 0".into(),
            ));
        }
    } else if let Some(specs) = &opts.hinges {
        // Explicit assignment: validate every spec up front so a bad
        // entry errors instead of silently hinging everywhere (X2).
        let mut seen: Vec<(usize, usize, usize)> = Vec::new();
        for s in specs {
            if s.member >= model.n_members() || s.end > 1 || !(1..=2).contains(&s.axis) {
                return Err(FemError::InvalidInput(format!(
                    "pushover hinge spec out of range: member {} end {} axis {} ({} members)",
                    s.member,
                    s.end,
                    s.axis,
                    model.n_members()
                )));
            }
            if !(s.my > 0.0) || !(s.theta_y > 0.0) || !(s.theta_u >= s.theta_y) {
                return Err(FemError::InvalidInput(format!(
                    "pushover hinge spec member {} end {} axis {} needs My > 0 and 0 < θy ≤ θu",
                    s.member, s.end, s.axis
                )));
            }
            let key = (s.member, s.end, s.axis);
            if seen.contains(&key) {
                return Err(FemError::InvalidInput(format!(
                    "duplicate pushover hinge spec: member {} end {} axis {}",
                    s.member, s.end, s.axis
                )));
            }
            seen.push(key);
        }
    }
    let mut result = PushoverResult::default();
    // X4b: pushover is a small-displacement tangent — no P-Δ /
    // geometric stiffness.  The fibre (nonlinear) path already
    // warned this; the lumped-hinge path was silent.
    result.warnings.push(
        "pushover uses small-displacement frame stiffness — geometric nonlinearity (P-delta/corotational) not included (partial)"
            .into(),
    );
    result.warnings.push(
        "pushover hinge unloading/reloading is elastic at the initial hinge stiffness with kinematic hardening (residual plastic rotation kept; no strength degradation, no axial-moment interaction) (partial)"
            .into(),
    );
    if !model.shells.is_empty()
        || !model.links.is_empty()
        || !model.springs.is_empty()
        || !model.linear_constraints.is_empty()
    {
        result.warnings.push(
            "pushover tangent carries frame members only — shells/links/springs/linear constraints ignored (partial)"
                .into(),
        );
    }
    if !model.node_axes.is_empty() {
        result
            .warnings
            .push("pushover ignores node local axes (partial)".into());
    }
    if model.members.iter().any(|m| {
        m.releases().array()[1..3]
            .iter()
            .chain(&m.releases().array()[4..6])
            .any(|f| f.is_spring())
    }) {
        result.warnings.push(
            "pushover hinges at semi-rigid (spring) ends act in series with the end spring; yield moment applies to the spring moment (partial)"
                .into(),
        );
    }
    let n_dof = model.n_dof();
    // Hinge placement.  Default: every member end / bending axis not
    // pinned.  Explicit (`opts.hinges`): only the listed ends/axes.
    // A spring end still gets a hinge (series, warned above); only a
    // pin carries no hinge moment (a listed hinge on a pin is
    // skipped with a warning, never silently relocated).
    let mut hinges: Vec<Hinge> = Vec::new();
    let mut hinge_aug: Vec<[Option<usize>; 4]> = vec![[None; 4]; model.n_members()];
    // (member, end, axis, my, mu, theta_y, theta_u) to place.
    let mut placement: Vec<(usize, usize, usize, f64, f64, f64, f64)> = Vec::new();
    match &opts.hinges {
        None => {
            for (mi, m) in model.members.iter().enumerate() {
                let rel = m.releases().pin_array();
                for end in 0..2 {
                    for axis in 1..=2usize {
                        if rel[end * 3 + axis] {
                            continue;
                        }
                        let my = yield_of(mi);
                        let mu = if opts.ultimate_moment > 0.0 {
                            opts.ultimate_moment.max(my)
                        } else {
                            1.1 * my
                        };
                        placement.push((mi, end, axis, my, mu, opts.theta_y, opts.theta_u));
                    }
                }
            }
        }
        Some(specs) => {
            let mut skipped_pin = 0usize;
            for s in specs {
                let rel = model.members[s.member].releases().pin_array();
                if rel[s.end * 3 + s.axis] {
                    skipped_pin += 1;
                    continue;
                }
                let mu = if s.mu > 0.0 {
                    s.mu.max(s.my)
                } else {
                    1.1 * s.my
                };
                placement.push((s.member, s.end, s.axis, s.my, mu, s.theta_y, s.theta_u));
            }
            if skipped_pin > 0 {
                result.warnings.push(format!(
                    "{skipped_pin} assigned pushover hinge(s) on pinned (released) ends skipped — a pin carries no hinge moment"
                ));
            }
            if placement.is_empty() {
                result.warnings.push(
                    "pushover has no assigned hinges — the capacity curve is purely elastic".into(),
                );
            }
        }
    }
    for (mi, end, axis, my, mu, theta_y, theta_u) in placement {
        let m = &model.members[mi];
        let pi = model.nodes[m.node_i].coords();
        let pj = model.nodes[m.node_j].coords();
        let axes = m.local_axes(pi, pj)?;
        let aug = n_dof + hinges.len();
        hinge_aug[mi][end * 2 + (axis - 1)] = Some(aug);
        hinges.push(Hinge {
            member: mi,
            end,
            axis,
            node: if end == 0 { m.node_i } else { m.node_j },
            row: [axes.0, axes.1, axes.2][axis],
            aug,
            my,
            mu,
            theta_y,
            theta_u,
            yielded: false,
            theta_p: 0.0,
            alpha: 0.0,
        });
    }
    let n_aug = n_dof + hinges.len();
    if n_aug > MAX_DENSE_DOF {
        return Err(FemError::InvalidInput(format!(
            "pushover is dense: {n_aug} DOFs exceed the {MAX_DENSE_DOF} cap"
        )));
    }
    // Elastic augmented stiffness: element local stiffness with the
    // hinged end rotations mapped to their augmented DOFs.
    let mut k_el = vec![vec![0.0; n_aug]; n_aug];
    // W1: kept for run-time member-force recording per step.
    let mut member_maps: Vec<[Vec<(usize, f64)>; 12]> = Vec::new();
    let mut member_k: Vec<[[f64; 12]; 12]> = Vec::new();
    for (mi, m) in model.members.iter().enumerate() {
        let pi = model.nodes[m.node_i].coords();
        let pj = model.nodes[m.node_j].coords();
        let k_loc = m.stiffness_with_releases(pi, pj)?;
        let t = m.transformation_matrix(pi, pj)?;
        // Local DOF → list of (augmented DOF, coefficient): normally the
        // transformation row over global DOFs; a hinged rotation is the
        // augmented DOF itself.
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
                    // T row ld over the element global DOFs.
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
        member_maps.push(map);
        member_k.push(k_loc);
    }
    // Free DOFs: not fixed, plus all augmented hinge DOFs.
    // X4b: prescribed (non-zero fixed) displacements enter the
    // equilibrium residual through `const_vec = K_free,fixed·u_fixed`
    // and the hinge rotation offsets below — they used to be
    // dropped from the residual entirely (only the recorded
    // member forces saw them), so a support settlement produced
    // a capacity curve of the unsettled structure.  The fibre
    // (nonlinear) path already carried both terms.
    let mut fixed = vec![false; n_aug];
    let mut prescribed = vec![0.0; n_aug];
    for &(node, dof, value) in &model.fixed_dofs {
        fixed[6 * node + dof] = true;
        prescribed[6 * node + dof] = value;
    }
    if (0..n_dof).any(|g| {
        fixed[g]
            && (opts.pattern.get(g).copied().unwrap_or(0.0) != 0.0
                || opts.gravity.get(g).copied().unwrap_or(0.0) != 0.0)
    }) {
        result.warnings.push(
            "pushover pattern/gravity components on restrained DOFs are ignored (partial)".into(),
        );
    }
    if fixed[opts.control_dof] {
        return Err(FemError::InvalidInput(
            "pushover control DOF is restrained".into(),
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
    let restrict = |full: &[f64]| -> Vec<f64> {
        free.iter()
            .map(|&g| full.get(g).copied().unwrap_or(0.0))
            .collect()
    };
    let pattern = restrict(&opts.pattern);
    let gravity = restrict(&opts.gravity);
    // Prescribed-displacement equilibrium term on the free DOFs.
    let const_vec: Vec<f64> = free
        .iter()
        .map(|&i| {
            (0..n_dof)
                .filter(|&j| fixed[j])
                .map(|j| k_el[i][j] * prescribed[j])
                .sum()
        })
        .collect();
    let control_f = g2f[opts.control_dof].unwrap();
    let comp = opts.control_dof % 6;
    let pattern_shear: f64 = (0..model.n_nodes())
        .map(|n| opts.pattern.get(6 * n + comp).copied().unwrap_or(0.0))
        .sum();

    // Hinge spring kinematics in free-DOF space: θ = aᵀu + offset
    // with a = row over node rotations − e_aug and `offset` the
    // prescribed part of the node rotation (X4b).
    let hinge_vec: Vec<Vec<(usize, f64)>> = hinges
        .iter()
        .map(|h| {
            let mut v: Vec<(usize, f64)> = Vec::new();
            for d in 0..3 {
                if h.row[d] != 0.0 {
                    if let Some(fi) = g2f[6 * h.node + 3 + d] {
                        v.push((fi, h.row[d]));
                    }
                }
            }
            if let Some(fi) = g2f[h.aug] {
                v.push((fi, -1.0));
            }
            v
        })
        .collect();
    let hinge_offset: Vec<f64> = hinges
        .iter()
        .map(|h| {
            (0..3)
                .map(|d| h.row[d] * prescribed[6 * h.node + 3 + d])
                .sum()
        })
        .collect();
    let hinge_theta = |hi: usize, u: &[f64]| -> f64 {
        hinge_offset[hi] + hinge_vec[hi].iter().map(|&(fi, c)| c * u[fi]).sum::<f64>()
    };

    let residual = |u: &[f64], lambda: f64, hinges: &[Hinge]| -> Vec<f64> {
        let mut r = matvec(&k_free, u);
        for i in 0..nf {
            r[i] += const_vec[i] - gravity[i] - lambda * pattern[i];
        }
        for (hi, (h, a)) in hinges.iter().zip(&hinge_vec).enumerate() {
            let theta = hinge_theta(hi, u);
            let (moment, _) = h.backbone(theta);
            for &(fi, c) in a {
                r[fi] += c * moment;
            }
        }
        r
    };

    let mut u = vec![0.0; nf];
    let mut lambda = 0.0f64;
    result.curve.push([0.0, 0.0]);
    // Initial snapshot carries the prescribed values (X4b), not
    // a zero vector that contradicts the restraints.
    result.displacements.push(prescribed[..n_dof].to_vec());
    {
        let (f, r, hs) = pushover_record(
            model,
            &k_el,
            &member_maps,
            &member_k,
            &hinges,
            &fixed,
            &free,
            &u,
            lambda,
            &opts.pattern,
            &opts.gravity,
        );
        result.member_forces.push(f);
        result.reactions.push(r);
        result.hinge_states.push(hs);
    }
    // Adaptive sub-stepping: a failed increment is halved (hinge kinks
    // and the post-collapse plateau need smaller steps than the elastic
    // range).
    let mut pending: Vec<f64> = (1..=opts.steps)
        .rev()
        .map(|step| opts.target_disp * step as f64 / opts.steps as f64)
        .collect();
    'steps: while let Some(target) = pending.pop() {
        let saved_u = u.clone();
        let saved_lambda = lambda;
        let mut converged = false;
        for _iter in 0..60 {
            let r = residual(&u, lambda, &hinges);
            let err = (u[control_f] - target).abs();
            let rnorm = r.iter().map(|v| v * v).sum::<f64>().sqrt();
            let scale = 1.0
                + const_vec.iter().map(|v| v.abs()).sum::<f64>()
                + gravity.iter().map(|v| v.abs()).sum::<f64>()
                + lambda.abs() * pattern.iter().map(|v| v.abs()).sum::<f64>();
            if err < 1e-12 && rnorm < 1e-8 * scale {
                converged = true;
                break;
            }
            // Tangent + displacement-control border.
            let mut a_mat = vec![vec![0.0; nf + 1]; nf + 1];
            for i in 0..nf {
                a_mat[i][..nf].copy_from_slice(&k_free[i]);
                a_mat[i][nf] = -pattern[i];
            }
            for (hi, (h, a)) in hinges.iter().zip(&hinge_vec).enumerate() {
                let theta = hinge_theta(hi, &u);
                let (_, kt) = h.backbone(theta);
                for &(fi, ci) in a {
                    for &(fj, cj) in a {
                        a_mat[fi][fj] += kt * ci * cj;
                    }
                }
            }
            a_mat[nf][control_f] = 1.0;
            let mut b: Vec<f64> = r.iter().map(|v| -v).collect();
            b.push(target - u[control_f]);
            let Some(dx) = gauss_solve(&mut a_mat, &mut b) else {
                break;
            };
            if dx.iter().any(|v| !v.is_finite()) {
                break;
            }
            // Backtracking line search on the residual norm (the hinge
            // backbone kink otherwise makes Newton oscillate).
            let merit = |u: &[f64], lambda: f64| -> f64 {
                let r = residual(u, lambda, &hinges);
                r.iter().map(|v| v * v).sum::<f64>().sqrt() + 1.0e6 * (u[control_f] - target).abs()
            };
            let m0 = merit(&u, lambda);
            let mut step_scale = 1.0;
            loop {
                let u_try: Vec<f64> = (0..nf).map(|i| u[i] + step_scale * dx[i]).collect();
                let l_try = lambda + step_scale * dx[nf];
                if merit(&u_try, l_try) <= m0 || step_scale < 1e-4 {
                    u = u_try;
                    lambda = l_try;
                    break;
                }
                step_scale *= 0.5;
            }
        }
        if !converged {
            let from = saved_u[control_f];
            if (target - from).abs() > (opts.target_disp / opts.steps as f64).abs() * 1e-4
                && pending.len() < 100_000
            {
                u = saved_u;
                lambda = saved_lambda;
                pending.push(target);
                pending.push(0.5 * (from + target));
                continue 'steps;
            }
            result.mechanism = true;
            result.warnings.push(format!(
                "pushover stopped at displacement {from:.6} m (mechanism or no convergence)"
            ));
            break 'steps;
        }
        let disp = u[control_f];
        let shear = lambda * pattern_shear;
        result.curve.push([disp, shear]);
        // Full displacement snapshot aligned with the curve point.
        let mut full = vec![0.0; n_dof];
        for &(node, dof, value) in &model.fixed_dofs {
            full[6 * node + dof] = value;
        }
        for (fi, &g) in free.iter().enumerate() {
            if g < n_dof {
                full[g] = u[fi];
            }
        }
        result.displacements.push(full);
        result.peak_shear = result.peak_shear.max(shear.abs());
        result.final_disp = disp;
        // X4b: commit the hinge plastic state at the converged
        // step before recording, so the recorded moment/state is
        // the true (possibly unloaded) hinge state.
        for hi in 0..hinges.len() {
            let theta = hinge_theta(hi, &u);
            let h = &mut hinges[hi];
            if !h.yielded && theta.abs() >= h.theta_y {
                result.hinges.push(HingeEvent {
                    member: h.member,
                    end: h.end,
                    axis: h.axis,
                    lambda,
                    control_disp: disp,
                    moment: h.my,
                });
            }
            h.commit(theta);
            if theta.abs() > h.theta_u && !result.warnings.iter().any(|w| w.contains("θu")) {
                result.warnings.push(format!(
                    "hinge rotation exceeds θu = {} rad (member {}, end {})",
                    h.theta_u, h.member, h.end
                ));
            }
        }
        {
            let (f, r, hs) = pushover_record(
                model,
                &k_el,
                &member_maps,
                &member_k,
                &hinges,
                &fixed,
                &free,
                &u,
                lambda,
                &opts.pattern,
                &opts.gravity,
            );
            result.member_forces.push(f);
            result.reactions.push(r);
            result.hinge_states.push(hs);
        }
    }
    Ok(result)
}

/// Capacity-spectrum conversion (ATC-40 style): curve `(Δ, V)` →
/// `(Sd, Sa)` with `Sd = Δ/(Γ·φ_roof)`, `Sa = V/(α·W)` (Sa in g when
/// `weight` is in N and the result is divided by g by the caller).
pub fn capacity_spectrum(
    curve: &[[f64; 2]],
    gamma_phi_roof: f64,
    alpha_weight: f64,
) -> Vec<[f64; 2]> {
    if gamma_phi_roof == 0.0 || alpha_weight == 0.0 {
        return Vec::new();
    }
    curve
        .iter()
        .map(|p| [p[0] / gamma_phi_roof, p[1] / alpha_weight])
        .collect()
}

/// Performance point: first intersection of the capacity spectrum with a
/// demand spectrum given as `(Sd, Sa)` points (both ascending in Sd).
/// Returns `(Sd, Sa)` or `None` when they do not cross.
pub fn performance_point(capacity: &[[f64; 2]], demand: &[[f64; 2]]) -> Option<[f64; 2]> {
    let interp = |pts: &[[f64; 2]], x: f64| -> Option<f64> {
        if pts.is_empty() || x < pts[0][0] || x > pts[pts.len() - 1][0] {
            return None;
        }
        for w in pts.windows(2) {
            if x >= w[0][0] && x <= w[1][0] {
                let t = if w[1][0] > w[0][0] {
                    (x - w[0][0]) / (w[1][0] - w[0][0])
                } else {
                    0.0
                };
                return Some(w[0][1] + t * (w[1][1] - w[0][1]));
            }
        }
        pts.last().map(|p| p[1])
    };
    // Scan the union of abscissae for a sign change of capacity − demand.
    let mut xs: Vec<f64> = capacity.iter().chain(demand).map(|p| p[0]).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    xs.dedup();
    let mut prev: Option<(f64, f64)> = None;
    for x in xs {
        let (Some(c), Some(d)) = (interp(capacity, x), interp(demand, x)) else {
            continue;
        };
        let diff = c - d;
        if diff == 0.0 {
            return Some([x, c]);
        }
        if let Some((px, pd)) = prev {
            if pd.signum() != diff.signum() {
                let t = pd / (pd - diff);
                let x_star = px + t * (x - px);
                if let Some(c) = interp(capacity, x_star) {
                    return Some([x_star, c]);
                }
            }
        }
        prev = Some((x, diff));
    }
    None
}

#[cfg(test)]
#[path = "frame3d_analysis_round_tests.rs"]
mod tests;
