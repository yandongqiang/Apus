//! Construction-stage analysis (Civil NX P8): staged erection with
//! time-dependent concrete (creep, shrinkage, modulus development) and
//! prestress tendons applied as equivalent loads.
//!
//! # Method
//!
//! The structure is analysed **incrementally**.  Every stage starts with an
//! *instantaneous* step (activation / removal of members, boundaries, load
//! groups and tendons), followed by creep steps through the stage duration
//! (log-uniform spacing plus user steps).  Each step solves the currently
//! active structure for the load increment only and adds the result to the
//! running totals, so a member activated later is installed stress-free at
//! its undeformed position (its nodes start accumulating displacement when
//! they first become active; Civil NX's "tangential" initial displacement
//! of new nodes is not modelled).
//!
//! Creep uses the **step-by-step method** (Bažant 1972, midpoint rule) on
//! the full stress history: with the compliance
//! `J(t, τ) = 1/E(τ) + φ(t, τ)/E₂₈` (the JTG 3362 / CEB-FIP 1990 convention:
//! φ refers to the 28-day modulus), a step `t_{n−1} → t_n` applies the creep
//! strain of all earlier increments,
//! `Δε* = Σ_k Δσ_k/E₂₈ · [φ(t_n, τ_k) − φ(t_{n−1}, τ_k)]`, as an imposed
//! strain on a structure with the *step* modulus `E″ = 1/J(t_n, τ_n)`,
//! `τ_n = √(t_{n−1} t_n)` (ages).  Instantaneous steps use `E(t)`.
//! With the creep switch off the φ term leaves the step compliance
//! too, so a shrinkage-only run matches a φ ≡ 0 law exactly.
//! Generalised stresses per member are the mean axial force and the mean
//! bending moments over the member (exact for prismatic members, from the
//! end forces plus the mean simply-supported moment of the step's member
//! loads); creep of torsion is ignored.  Shrinkage increments of each step
//! act as uniform imposed strains.  Imposed strains go through
//! [`FrameMemberLoad::Thermal`].
//!
//! **Time Loads (CSa).**  A [`TimeLoadGroup`] adds a one-off
//! `age_offset_days` to the concrete-age clock of its members when the
//! group is activated in a stage *after* the members' activation stage.
//! Two clocks then run: the global stage clock (the stage `duration`s,
//! the single source of elapsed time) and each member's age clock
//! (`age at activation + age_offset_days + elapsed stage time since
//! activation`).  The offset is applied exactly once — shifting the
//! cast time and the recorded creep-history ages by the same amount —
//! so it is never re-added per stage or per duration (no double
//! counting), and no creep/shrinkage jump is applied at the activation
//! instant: only later increments see the older age.  Creep, shrinkage
//! and modulus development all read the shifted age through the single
//! age function `MemberState::age_at` (the cast-time state is the only
//! age state; there is no second age computation).  A member may take
//! creep from exactly one path: a Time Load group overlapping a named
//! Creep source ([`StagedModel::creep_sources`], e.g. a creep-coefficient
//! override) is refused by name, as is a group activated in the same
//! stage as its members (the offset would not be counted there).
//!
//! **Composite Section for Construction Stage (CSb).**  A
//! [`StageCompositeSection`] switches one member's section for the
//! *increments* of its effective stage and later stages: earlier
//! increments keep the member's original (part 1) section and their
//! internal forces are frozen history — the incremental method never
//! recomputes them on the composite section.  The caller supplies the
//! transformed section (part 2 scaled to part 1's moduli); both parts
//! are assumed coaxial, so centroid offset / neutral-axis shift is not
//! modelled (named warning, partial).  The wet-concrete self weight is
//! applied exactly once, as a Dead Load increment: in the member's
//! activation stage when the steel part alone bears it, in the
//! effective stage when the composite section bears it.  Removal and
//! reinstallation do not reapply it (named warning).  A member that is
//! not active in its effective stage is refused by name.
//!
//! Results are kept per step as totals and, at stage ends, split by source
//! (loads, tendons, creep, shrinkage, erection = released reactions /
//! removed members) so the final stage can enter load combinations as
//! Civil NX-style "CS" cases.

use std::sync::Arc;

use super::*;

/// Time-dependent concrete behaviour seen by the staged solver.  Ages are in
/// days from casting.
pub trait TimeDependentLaw: std::fmt::Debug + Send + Sync {
    /// Creep coefficient `φ(t, t0)` (`t ≥ t0`), referred to the 28-day
    /// modulus.
    fn creep(&self, t: f64, t0: f64) -> f64;
    /// Shrinkage strain magnitude at age `t` (positive = shortening).
    fn shrinkage(&self, t: f64) -> f64;
    /// Modulus ratio `E(t)/E₂₈`.
    fn modulus_ratio(&self, t: f64) -> f64;
}

/// A boundary condition owned by a boundary group.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum StageBoundary {
    /// Restrained DOFs `[ux, uy, uz, rx, ry, rz]` of a node (value 0).
    Fix { node: usize, dofs: [bool; 6] },
    /// Node spring (its current force `K·u` is released onto the
    /// node on removal, X4b).
    Spring(NodeSpring3D),
    /// Elastic link (its current internal force is released onto
    /// both nodes on removal, X4b); rigid link removal is
    /// refused (constraint force is not tracked, partial).
    Link(Link3D),
}

/// Loads of a load group: nodal loads (node frames) and member loads.
#[derive(Debug, Clone, Default)]
pub struct LoadPacket {
    /// Load-group name (X4c: named in the inactive-member
    /// refusal; empty = unnamed, the packet index is reported).
    pub name: String,
    /// `(node, [Fx, Fy, Fz, Mx, My, Mz])`.
    pub nodal: Vec<(usize, [f64; 6])>,
    /// Member loads (member indices of the base model).
    pub member: Vec<FrameMemberLoad>,
    /// IFb equilibrium initial element forces `(member, f0)`
    /// (local 12-vector, eigenstress semantics).
    pub initial: Vec<(usize, [f64; 12])>,
}

impl LoadPacket {
    fn is_empty(&self) -> bool {
        self.nodal.is_empty() && self.member.is_empty() && self.initial.is_empty()
    }

    /// Packet with every load scaled by `s` (X4b: the model
    /// layer builds explicit negative self-weight packets).
    pub fn scaled(&self, s: f64) -> LoadPacket {
        let member = self
            .member
            .iter()
            .map(|l| scale_member_load(l, s))
            .collect();
        let nodal = self
            .nodal
            .iter()
            .map(|(n, f)| (*n, f.map(|v| v * s)))
            .collect();
        let initial = self
            .initial
            .iter()
            .map(|(m, f)| (*m, f.map(|v| v * s)))
            .collect();
        LoadPacket {
            name: self.name.clone(),
            nodal,
            member,
            initial,
        }
    }
}

fn scale_member_load(l: &FrameMemberLoad, s: f64) -> FrameMemberLoad {
    use FrameMemberLoad as L;
    match *l {
        L::UniformAxial { member_idx, q_x } => L::UniformAxial {
            member_idx,
            q_x: q_x * s,
        },
        L::UniformY { member_idx, q_y } => L::UniformY {
            member_idx,
            q_y: q_y * s,
        },
        L::UniformZ { member_idx, q_z } => L::UniformZ {
            member_idx,
            q_z: q_z * s,
        },
        L::LinearY {
            member_idx,
            q_i,
            q_j,
        } => L::LinearY {
            member_idx,
            q_i: q_i * s,
            q_j: q_j * s,
        },
        L::LinearZ {
            member_idx,
            q_i,
            q_j,
        } => L::LinearZ {
            member_idx,
            q_i: q_i * s,
            q_j: q_j * s,
        },
        L::PointLoad {
            member_idx,
            xi,
            f_x,
            f_y,
            f_z,
        } => L::PointLoad {
            member_idx,
            xi,
            f_x: f_x * s,
            f_y: f_y * s,
            f_z: f_z * s,
        },
        L::Trapezoid {
            member_idx,
            dir,
            xi1,
            xi2,
            q1,
            q2,
        } => L::Trapezoid {
            member_idx,
            dir,
            xi1,
            xi2,
            q1: q1 * s,
            q2: q2 * s,
        },
        L::PointMoment {
            member_idx,
            xi,
            m_x,
            m_y,
            m_z,
        } => L::PointMoment {
            member_idx,
            xi,
            m_x: m_x * s,
            m_y: m_y * s,
            m_z: m_z * s,
        },
        L::MomentTrapezoid {
            member_idx,
            dir,
            xi1,
            xi2,
            m1,
            m2,
        } => L::MomentTrapezoid {
            member_idx,
            dir,
            xi1,
            xi2,
            m1: m1 * s,
            m2: m2 * s,
        },
        L::Thermal {
            member_idx,
            strain,
            curv_z,
            curv_y,
        } => L::Thermal {
            member_idx,
            strain: strain * s,
            curv_z: curv_z * s,
            curv_y: curv_y * s,
        },
    }
}

fn remap_member_load(l: &FrameMemberLoad, to: usize) -> FrameMemberLoad {
    let mut c = *l;
    match &mut c {
        FrameMemberLoad::UniformAxial { member_idx, .. }
        | FrameMemberLoad::UniformY { member_idx, .. }
        | FrameMemberLoad::UniformZ { member_idx, .. }
        | FrameMemberLoad::LinearY { member_idx, .. }
        | FrameMemberLoad::LinearZ { member_idx, .. }
        | FrameMemberLoad::PointLoad { member_idx, .. }
        | FrameMemberLoad::Trapezoid { member_idx, .. }
        | FrameMemberLoad::PointMoment { member_idx, .. }
        | FrameMemberLoad::MomentTrapezoid { member_idx, .. }
        | FrameMemberLoad::Thermal { member_idx, .. } => *member_idx = to,
    }
    c
}

/// A tendon as seen by the staged solver: its equivalent loads at the
/// force after the immediate losses, and the remaining force fraction over
/// time (relaxation and creep/shrinkage losses).
#[derive(Debug, Clone, Default)]
pub struct StageTendon {
    /// Tendon profile name (X4c: named in the inactive-member
    /// refusal / loss warning; empty = unnamed, the tendon
    /// index is reported).
    pub name: String,
    /// Equivalent loads at the transfer force.
    pub loads: LoadPacket,
    /// Remaining fraction of the transfer force vs days after stressing,
    /// piecewise linear (`(0, 1)` implied; constant after the last point).
    pub remaining: Vec<(f64, f64)>,
    /// F4 station-varying time-dependent losses: per-span equivalent
    /// load packets (their sum should equal `loads`) each with its
    /// own remaining-fraction curve in `span_remaining`.  Empty =
    /// uniform `remaining` over the whole tendon (pre-F4 behaviour).
    pub span_loads: Vec<LoadPacket>,
    pub span_remaining: Vec<Vec<(f64, f64)>>,
}

impl StageTendon {
    /// Remaining fraction of span `i` (falls back to the uniform
    /// curve when no per-span curve exists).
    pub fn fraction_span(&self, i: usize, days: f64) -> f64 {
        match self.span_remaining.get(i) {
            Some(curve) if !curve.is_empty() => fraction_of(curve, days),
            _ => self.fraction(days),
        }
    }
    /// Remaining force fraction `days` after stressing.
    pub fn fraction(&self, days: f64) -> f64 {
        fraction_of(&self.remaining, days)
    }
}

fn fraction_of(remaining: &[(f64, f64)], days: f64) -> f64 {
    let mut prev = (0.0, 1.0);
    for &(t, f) in remaining {
        if days <= t {
            if t - prev.0 <= 0.0 {
                return f;
            }
            return prev.1 + (f - prev.1) * (days - prev.0) / (t - prev.0);
        }
        prev = (t, f);
    }
    prev.1
}

/// CSa Time Load group: a one-off concrete-age offset for a set of
/// members, activated by one construction stage
/// ([`ConstructionStage::activate_time_loads`]) strictly after the
/// stage that activated each member.  See the module doc for the
/// dual-clock semantics.  `age_offset_days` is GUI-editable user data
/// (default 0 = no offset); its provenance is the user's erection /
/// curing record, not a code coefficient (partial: the native
/// semantics of the corresponding Civil NX command are unverified).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimeLoadGroup {
    /// Group name (named in refusals; empty = the group index).
    pub name: String,
    /// Member indices of the base model.
    pub members: Vec<usize>,
    /// Age offset added once to each member's age clock (days, ≥ 0).
    pub age_offset_days: f64,
}

impl TimeLoadGroup {
    fn label(&self, idx: usize) -> String {
        if self.name.is_empty() {
            format!("#{idx}")
        } else {
            format!("'{}'", self.name)
        }
    }
}

/// One construction stage.
#[derive(Debug, Clone, Default)]
pub struct ConstructionStage {
    /// Name.
    pub name: String,
    /// Duration (days).
    pub duration: f64,
    /// Members activated `(member, age at activation in days)`.
    pub activate_members: Vec<(usize, f64)>,
    /// Members removed (their end forces are released onto the nodes).
    pub deactivate_members: Vec<usize>,
    /// Boundaries activated (indices into [`StagedModel::boundaries`]).
    pub activate_boundaries: Vec<usize>,
    /// Boundaries removed (restraint reactions are released).
    pub deactivate_boundaries: Vec<usize>,
    /// Load packets applied at the stage start.
    pub activate_loads: Vec<usize>,
    /// Load packets removed at the stage start.
    pub deactivate_loads: Vec<usize>,
    /// Tendons stressed at the stage start.
    pub activate_tendons: Vec<usize>,
    /// CSa Time Load groups activated at the stage start (indices into
    /// [`StagedModel::time_loads`]).  Each group must be activated
    /// exactly once, in a stage after its members' activation stage.
    pub activate_time_loads: Vec<usize>,
    /// Additional step times (days from the stage start).
    pub extra_steps: Vec<f64>,
    /// P10b: cables / trusses installed **with a given tension** `(member,
    /// N)` (N, tension +; Civil NX *initial force control*).  The member is
    /// attached stress-free in the stage's instantaneous step and jacked:
    /// its lack of fit is solved (linear, one extra solve per member) so
    /// that its mean axial force at the end of the step — with the stage's
    /// other loads and its own self weight acting — is exactly `N`.  This
    /// is the exact inverse of [`StagedModel::analyze_backward`], whose
    /// installation forces reproduce the target when fed back here.
    pub tension_members: Vec<(usize, f64)>,
    /// P10b: cables / trusses installed by their **unstressed length**
    /// `(member, L0)` (m).  Activated in the instantaneous step with the
    /// lack-of-fit strain `ε₀ = (L0 − Lc)/L`, `Lc = L + e·(uⱼ − uᵢ)` the
    /// current (linearised) chord at activation.  In linear analysis the
    /// final state only depends on `L0`, not on the erection sequence.
    pub unstressed_members: Vec<(usize, f64)>,
    /// IFb Initial Element Forces (CS): eigenstress end forces
    /// `(member, f0)` applied as an increment in this stage's
    /// instantaneous step.  The member must be active (activated
    /// earlier or in this stage, not removed); otherwise the
    /// analysis errors instead of silently skipping.  Later
    /// stages redistribute / relax it naturally (creep history
    /// includes the increment); it is not held constant.
    pub initial_forces: Vec<(usize, [f64; 12])>,
}

/// Who carries the wet-concrete self weight of a
/// [`StageCompositeSection`] (CSb; the model layer's default is the
/// steel part alone).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WetConcreteBearer {
    /// Applied in the member's activation stage, on the part 1
    /// section alone (default).  If the member is first activated in
    /// the effective stage itself there is no steel-alone stage, so
    /// the load lands on the composite section with a named warning.
    #[default]
    SteelPart,
    /// Applied in the effective stage, on the composite section.
    CompositeSection,
}

/// CSb Composite Section for Construction Stage, as seen by the
/// staged solver: from `effective_stage` on, increments of `member`
/// use the transformed `section` instead of the base model's section
/// (part 1).  The transformation itself (part 2 scaled by the modulus
/// ratios to part 1, coaxial parts) is the caller's; see the module
/// doc for the frozen-history and wet-concrete semantics.
#[derive(Debug, Clone)]
pub struct StageCompositeSection {
    /// Display label (named in refusals / warnings; empty = the
    /// member index is reported).
    pub name: String,
    /// Member index of the base model (one definition per member).
    pub member: usize,
    /// Stage index from which the composite section is effective.
    /// The member must be active in that stage.
    pub effective_stage: usize,
    /// Transformed composite section (reference moduli = part 1).
    pub section: FrameSection3D,
    /// Wet-concrete self-weight bearer.
    pub wet_bearer: WetConcreteBearer,
    /// Wet-concrete self-weight member loads (on `member` only),
    /// applied exactly once per the bearer rule; empty = no wet
    /// load (e.g. a zero wet-concrete factor).
    pub wet_loads: Vec<FrameMemberLoad>,
}

impl StageCompositeSection {
    fn label(&self) -> String {
        if self.name.is_empty() {
            format!("composite section (member {})", self.member)
        } else {
            format!("composite section '{}' (member {})", self.name, self.member)
        }
    }
}

/// Staged-analysis control (Civil NX *Construction Stage Analysis Control*).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageControl {
    /// Include creep.
    pub creep: bool,
    /// Include shrinkage.
    pub shrinkage: bool,
    /// Automatic time steps per stage with a non-zero duration (log-uniform
    /// from `min(1 day, D/n)` to the stage duration `D`).
    pub auto_steps: usize,
}

impl Default for StageControl {
    fn default() -> Self {
        Self {
            creep: true,
            shrinkage: true,
            auto_steps: 10,
        }
    }
}

/// Input of a staged analysis.
#[derive(Debug, Clone, Default)]
pub struct StagedModel {
    /// Nodes and **all** members with 28-day sections.  Its supports,
    /// loads, springs and links are ignored (use boundaries / packets).
    pub base: FrameModel3D,
    /// Time-dependent laws.
    pub laws: Vec<Arc<dyn TimeDependentLaw>>,
    /// Law of each member (`None` = not time dependent).
    pub member_law: Vec<Option<usize>>,
    /// Boundary conditions referenced by the stages.
    pub boundaries: Vec<StageBoundary>,
    /// Load packets (load groups).
    pub packets: Vec<LoadPacket>,
    /// Tendons.
    pub tendons: Vec<StageTendon>,
    /// CSa Time Load groups (age offsets; see [`TimeLoadGroup`]).
    pub time_loads: Vec<TimeLoadGroup>,
    /// CSa creep-path bookkeeping: per member, the name of the Creep
    /// source that already defines its creep outside the time-dependent
    /// law (e.g. a creep-coefficient override group), or `None`.  A
    /// Time Load group covering such a member is refused by name —
    /// one creep path per member.  Empty = no Creep source anywhere.
    pub creep_sources: Vec<Option<String>>,
    /// Stages in order.
    pub stages: Vec<ConstructionStage>,
    /// Control data.
    pub control: StageControl,
    /// Members that are cable / truss elements for the singularity
    /// auto-constraint (P10): at every step, an active node whose active
    /// members are all flagged here and that has no active support gets
    /// its rotations restrained, plus the global translations along which
    /// none of its active cables has a component (Civil NX auto-constraint
    /// of truss / cable nodes).  Empty = no auto-constraint.
    pub cable_members: Vec<bool>,
    /// CSb Composite Sections for Construction Stage (see
    /// [`StageCompositeSection`]).  Empty = no composite action.
    pub composite_sections: Vec<StageCompositeSection>,
}

/// Result sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageSource {
    /// Load groups (dead loads, erection loads).
    Load = 0,
    /// Tendon equivalent loads (primary + secondary).
    Tendon = 1,
    /// Creep (secondary effects).
    Creep = 2,
    /// Shrinkage (secondary effects).
    Shrinkage = 3,
    /// Released reactions and removed members.
    Erection = 4,
    /// IFb Initial Element Forces (CS) increments.
    Initial = 5,
}

impl StageSource {
    /// All sources in index order.
    pub const ALL: [StageSource; 6] = [
        StageSource::Load,
        StageSource::Tendon,
        StageSource::Creep,
        StageSource::Shrinkage,
        StageSource::Erection,
        StageSource::Initial,
    ];

    /// CSa source mapping: every source — Creep, Erection and Tendon
    /// included — enters the final-stage Summation (CS) case by
    /// default, and design combinations taking Summation (or the
    /// per-source CS cases) therefore include them by default.  Time
    /// Load effects are not a separate source: their creep/shrinkage
    /// increments land in [`StageSource::Creep`] /
    /// [`StageSource::Shrinkage`], so they inherit this mapping.
    pub const fn in_summation_by_default(self) -> bool {
        true
    }

    /// Civil NX-style label.
    pub fn label(self) -> &'static str {
        match self {
            StageSource::Load => "Dead Load",
            StageSource::Tendon => "Tendon",
            StageSource::Creep => "Creep Secondary",
            StageSource::Shrinkage => "Shrinkage Secondary",
            StageSource::Erection => "Erection Load",
            StageSource::Initial => "Initial Force",
        }
    }
}

/// Accumulated response (node frames, member local forces).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StageResponse {
    /// Displacements, 6 per node.
    pub u: Vec<f64>,
    /// Reactions, 6 per node.
    pub r: Vec<f64>,
    /// Member end forces (local), per base member.
    pub f: Vec<[f64; 12]>,
}

impl StageResponse {
    fn zero(n_dof: usize, n_mem: usize) -> Self {
        Self {
            u: vec![0.0; n_dof],
            r: vec![0.0; n_dof],
            f: vec![[0.0; 12]; n_mem],
        }
    }

    fn add(&mut self, o: &StageResponse) {
        for (a, b) in self.u.iter_mut().zip(&o.u) {
            *a += b;
        }
        for (a, b) in self.r.iter_mut().zip(&o.r) {
            *a += b;
        }
        for (a, b) in self.f.iter_mut().zip(&o.f) {
            for k in 0..12 {
                a[k] += b[k];
            }
        }
    }
}

/// One analysed step.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StageStep {
    /// Stage index.
    pub stage: usize,
    /// Step index within the stage (0 = instantaneous).
    pub step: usize,
    /// Global time (days).
    pub time: f64,
    /// Cumulative total.
    pub total: StageResponse,
}

/// Cumulative results at the end of a stage, split by source.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StageEnd {
    /// Stage index.
    pub stage: usize,
    /// Global time (days) at the stage end.
    pub time: f64,
    /// Cumulative response per [`StageSource`].
    pub by_source: Vec<StageResponse>,
    /// Members active at the stage end.
    pub active_members: Vec<bool>,
    /// CSa: concrete age (days) of each member at the stage end —
    /// activation age + Time Load offset (once) + elapsed stage time;
    /// `None` for members not active.  Empty in older result files.
    #[serde(default)]
    pub member_ages: Vec<Option<f64>>,
}

/// Result of [`StagedModel::analyze`].
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StagedResult {
    /// Every step, in time order.
    pub steps: Vec<StageStep>,
    /// Stage-end summaries.
    pub stage_ends: Vec<StageEnd>,
    /// Geometry template (coordinates, connectivity, axes).
    pub template: FrameAnalysisResult3D,
    /// X4b: named partial-scope warnings (e.g. load-group /
    /// tendon loads dropped because their member/node was not
    /// active when applied).  Empty in older result files.
    #[serde(default)]
    pub warnings: Vec<String>,
}

impl StagedResult {
    /// A full [`FrameAnalysisResult3D`] of a response.
    pub fn to_result(&self, r: &StageResponse) -> FrameAnalysisResult3D {
        let mut out = self.template.clone();
        out.displacements = r.u.clone();
        out.reactions = r.r.clone();
        out.member_end_forces = r.f.clone();
        out.shell_results.clear();
        out.solid_results.clear();
        // Stage totals accumulate several load patterns / time effects;
        // no single applied resultant is tracked (PP4b, partial).
        out.applied_resultant = None;
        out
    }

    /// Cumulative total at the end of `stage`.
    pub fn stage_total(&self, stage: usize) -> Option<&StageResponse> {
        self.steps
            .iter()
            .rev()
            .find(|s| s.stage == stage)
            .map(|s| &s.total)
    }
}

/// History entry of one member: stress increment at age `tau`.
#[derive(Debug, Clone, Copy)]
struct Hist {
    tau: f64,
    /// Mean `[N, m_y, m_z]` increment (see module doc).
    d: [f64; 3],
}

/// CSa: member activation state relative to a Time Load stage.
enum MemberActivation {
    Earlier,
    SameStage,
    NotActive,
}

#[derive(Clone)]
struct MemberState {
    active: bool,
    /// Global time of casting on the member's age clock: set at
    /// activation (`time - age`) and shifted once by a Time Load
    /// offset.  Every age the solver reads — creep, shrinkage,
    /// modulus development, history stamps, reported member
    /// ages — goes through [`MemberState::age_at`], the single
    /// age function; there is no second age computation.
    cast: f64,
    hist: Vec<Hist>,
}

impl MemberState {
    /// Concrete age (days) at global time `t`: the one age
    /// function of the staged solver (CS closing gate).
    fn age_at(&self, t: f64) -> f64 {
        t - self.cast
    }
}

impl StagedModel {
    /// Validate indices and data.
    pub fn validate(&self) -> Result<(), FemError> {
        let nm = self.base.n_members();
        let bad = |s: String| Err(FemError::InvalidInput(s));
        if self.member_law.len() != nm {
            return bad(format!(
                "member_law has {} entries, model has {nm} members",
                self.member_law.len()
            ));
        }
        if let Some(l) = self
            .member_law
            .iter()
            .flatten()
            .find(|&&l| l >= self.laws.len())
        {
            return bad(format!("time-dependent law {l} does not exist"));
        }
        if self.stages.is_empty() {
            return bad("no construction stage defined".into());
        }
        for (si, s) in self.stages.iter().enumerate() {
            let n = &s.name;
            if !(s.duration.is_finite() && s.duration >= 0.0) {
                return bad(format!("stage {n}: duration must be ≥ 0"));
            }
            for &(m, age) in &s.activate_members {
                if m >= nm {
                    return bad(format!("stage {n}: member {m} out of range"));
                }
                if !(age.is_finite() && age > 0.0) {
                    return bad(format!(
                        "stage {n}: age at activation must be > 0 (member {m})"
                    ));
                }
            }
            if s.deactivate_members.iter().any(|&m| m >= nm)
                || s.activate_boundaries
                    .iter()
                    .chain(&s.deactivate_boundaries)
                    .any(|&b| b >= self.boundaries.len())
                || s.activate_loads
                    .iter()
                    .chain(&s.deactivate_loads)
                    .any(|&p| p >= self.packets.len())
                || s.activate_tendons.iter().any(|&t| t >= self.tendons.len())
            {
                return bad(format!("stage {n} (#{si}): reference out of range"));
            }
            for &(m, v) in s.tension_members.iter().chain(&s.unstressed_members) {
                if m >= nm {
                    return bad(format!("stage {n}: member {m} out of range"));
                }
                if !v.is_finite() {
                    return bad(format!(
                        "stage {n}: cable value of member {m} must be finite"
                    ));
                }
            }
            for &(m, f) in &s.initial_forces {
                if m >= nm {
                    return bad(format!("stage {n}: initial-force member {m} out of range"));
                }
                if f.iter().any(|v| !v.is_finite()) {
                    return bad(format!(
                        "stage {n}: initial force of member {m} must be finite"
                    ));
                }
            }
            if let Some(&(m, _)) = s.unstressed_members.iter().find(|(_, l0)| *l0 <= 0.0) {
                return bad(format!(
                    "stage {n}: unstressed length of member {m} must be > 0"
                ));
            }
            if s.extra_steps
                .iter()
                .any(|&t| !(t.is_finite() && t > 0.0 && t <= s.duration))
            {
                return bad(format!(
                    "stage {n}: additional steps must lie in (0, duration]"
                ));
            }
            if s.activate_time_loads
                .iter()
                .any(|&g| g >= self.time_loads.len())
            {
                return bad(format!("stage {n} (#{si}): time load group out of range"));
            }
        }
        self.validate_composite_sections()?;
        self.validate_time_loads()
    }

    /// CSb Composite Section validation: one definition per member,
    /// member / effective stage in range, a valid transformed
    /// section, wet loads on the member itself, and no tapered or
    /// cable member (the transformed section is prismatic; a taper
    /// would silently keep the part 1 j-end section — partial).
    /// Whether the member is active in its effective stage is
    /// checked in [`StagedModel::analyze`] at that stage.
    fn validate_composite_sections(&self) -> Result<(), FemError> {
        let nm = self.base.n_members();
        let bad = |s: String| Err(FemError::InvalidInput(s));
        let mut seen = vec![false; nm];
        for c in &self.composite_sections {
            let label = c.label();
            if c.member >= nm {
                return bad(format!("{label}: member out of range"));
            }
            if seen[c.member] {
                return bad(format!(
                    "{label}: member {} already has a composite-section definition (one per member)",
                    c.member
                ));
            }
            seen[c.member] = true;
            if c.effective_stage >= self.stages.len() {
                return bad(format!(
                    "{label}: effective stage {} does not exist",
                    c.effective_stage
                ));
            }
            c.section.validate().map_err(|e| {
                FemError::InvalidInput(format!("{label}: transformed section is invalid: {e}"))
            })?;
            if self.base.members[c.member].taper.is_some() {
                return bad(format!(
                    "{label}: tapered (non-prismatic) members do not support a composite section (partial) — the transformed section is prismatic, so the j-end would silently keep the part 1 section; split the member or remove the definition"
                ));
            }
            if self.cable_members.get(c.member).copied().unwrap_or(false) {
                return bad(format!(
                    "{label}: cable / truss members do not support a composite section"
                ));
            }
            for l in &c.wet_loads {
                if l.member_idx() != c.member {
                    return bad(format!(
                        "{label}: wet-concrete load on member {} instead of the composite member",
                        l.member_idx()
                    ));
                }
            }
        }
        Ok(())
    }

    /// The section increments of member `m` use in stage `si`: the
    /// transformed composite section from its effective stage on,
    /// the base (part 1) section before that.
    fn effective_section(&self, m: usize, si: usize) -> FrameSection3D {
        match self
            .composite_sections
            .iter()
            .find(|c| c.member == m && si >= c.effective_stage)
        {
            Some(c) => c.section,
            None => self.base.members[m].section,
        }
    }

    /// CSa Time Load validation (see the module doc): offsets are
    /// finite and non-negative, every group is activated exactly once
    /// in a stage after each member's (current) activation stage, a
    /// member belongs to at most one group, and no member takes creep
    /// from both a Time Load group and a named Creep source.
    fn validate_time_loads(&self) -> Result<(), FemError> {
        let nm = self.base.n_members();
        let bad = |s: String| Err(FemError::InvalidInput(s));
        if !self.creep_sources.is_empty() && self.creep_sources.len() != nm {
            return bad(format!(
                "creep_sources has {} entries, model has {nm} members",
                self.creep_sources.len()
            ));
        }
        // Activation stage of each group (exactly once).
        let mut group_stage: Vec<Option<usize>> = vec![None; self.time_loads.len()];
        for (si, s) in self.stages.iter().enumerate() {
            for &g in &s.activate_time_loads {
                if group_stage[g].is_some() {
                    return bad(format!(
                        "time load group {} is activated more than once (stage '{}') — the age offset applies exactly once",
                        self.time_loads[g].label(g),
                        s.name
                    ));
                }
                group_stage[g] = Some(si);
            }
        }
        let mut claimed: Vec<Option<usize>> = vec![None; nm];
        for (gi, g) in self.time_loads.iter().enumerate() {
            let label = g.label(gi);
            if !(g.age_offset_days.is_finite() && (0.0..=36500.0).contains(&g.age_offset_days)) {
                return bad(format!(
                    "time load group {label}: age_offset_days must be within [0, 36500]"
                ));
            }
            if g.members.is_empty() {
                return bad(format!("time load group {label}: no members"));
            }
            let Some(gsi) = group_stage[gi] else {
                return bad(format!(
                    "time load group {label} is never activated by any stage — its age offset would silently not count; activate it in a stage after its members or remove the group"
                ));
            };
            for &m in &g.members {
                if m >= nm {
                    return bad(format!("time load group {label}: member {m} out of range"));
                }
                if let Some(other) = claimed[m] {
                    return bad(format!(
                        "time load groups {} and {label} both cover member {m} — the age offset would be ambiguous / double-counted, refused",
                        self.time_loads[other].label(other)
                    ));
                }
                claimed[m] = Some(gi);
                // One creep path per member (data-layer mutual
                // exclusion, named).
                if let Some(Some(src)) = self.creep_sources.get(m) {
                    return bad(format!(
                        "member {m} takes creep from both time load group {label} and Creep source '{src}' — one creep path per member, refused; remove the member from one of the two"
                    ));
                }
                // The group must activate after the member's current
                // activation stage (same stage does not count).
                match self.member_activation_stage_before(m, gsi) {
                    MemberActivation::Earlier => {}
                    MemberActivation::SameStage => {
                        return bad(format!(
                            "time load group {label} is activated in stage '{}', the same stage that activates member {m} — the age offset is not counted in the activation stage; activate the group in a later stage",
                            self.stages[gsi].name
                        ));
                    }
                    MemberActivation::NotActive => {
                        return bad(format!(
                            "time load group {label} is activated in stage '{}' but member {m} is not active then (not yet activated or already removed) — activate the group in a stage after the member's activation",
                            self.stages[gsi].name
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether member `m` is active entering stage `gsi`'s
    /// instantaneous step, and from which stage.  Mirrors the
    /// activation order of [`StagedModel::analyze`]: removals, then
    /// activations (incl. tensioned / unstressed cables).
    fn member_activation_stage_before(&self, m: usize, gsi: usize) -> MemberActivation {
        let mut active_since: Option<usize> = None;
        for (si, s) in self.stages.iter().enumerate().take(gsi + 1) {
            if s.deactivate_members.contains(&m) {
                active_since = None;
            }
            let activates = s.activate_members.iter().any(|&(x, _)| x == m)
                || s.tension_members.iter().any(|&(x, _)| x == m)
                || s.unstressed_members.iter().any(|&(x, _)| x == m);
            if activates && active_since.is_none() {
                active_since = Some(si);
            }
            if si == gsi {
                return match active_since {
                    Some(a) if a < gsi => MemberActivation::Earlier,
                    Some(_) => MemberActivation::SameStage,
                    None => MemberActivation::NotActive,
                };
            }
        }
        MemberActivation::NotActive
    }

    /// Step times (days from the stage start) of a stage, excluding the
    /// instantaneous step at 0.
    pub fn step_times(&self, stage: usize) -> Vec<f64> {
        let s = &self.stages[stage];
        if s.duration <= 0.0 {
            return Vec::new();
        }
        let n = self.control.auto_steps.max(1);
        let d = s.duration;
        // Log-uniform from min(1 day, D/n) to D (uniform for short stages).
        let t1 = (d / n as f64).min(1.0);
        let auto: Vec<f64> = if n == 1 {
            vec![d]
        } else if d <= 1.0 {
            (1..=n).map(|i| d * i as f64 / n as f64).collect()
        } else {
            (0..n)
                .map(|i| t1 * (d / t1).powf(i as f64 / (n - 1) as f64))
                .collect()
        };
        let mut v: Vec<f64> = auto
            .into_iter()
            .chain(s.extra_steps.iter().copied())
            .collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() <= 1e-9 * s.duration.max(1.0));
        v
    }

    fn ratio(&self, m: usize, age: f64) -> f64 {
        match self.member_law[m] {
            Some(l) => self.laws[l].modulus_ratio(age.max(1e-6)),
            None => 1.0,
        }
    }

    /// X4c: the parts of one packet that `solve_step` would
    /// drop because the member is not active or the node
    /// carries no active member — `(members, nodes)`, non-zero
    /// loads only (a zero load on an inactive member is legal).
    fn dropped_parts(&self, p: &LoadPacket, st: &[MemberState]) -> (Vec<usize>, Vec<usize>) {
        let mut node_on = vec![false; self.base.n_nodes()];
        for (i, el) in self.base.members.iter().enumerate() {
            if st[i].active {
                node_on[el.node_i] = true;
                node_on[el.node_j] = true;
            }
        }
        let mut members: Vec<usize> = Vec::new();
        for l in &p.member {
            let m = l.member_idx();
            if member_load_nonzero(l)
                && !st.get(m).is_some_and(|s| s.active)
                && !members.contains(&m)
            {
                members.push(m);
            }
        }
        for (m, f) in &p.initial {
            if f.iter().any(|v| *v != 0.0)
                && !st.get(*m).is_some_and(|s| s.active)
                && !members.contains(m)
            {
                members.push(*m);
            }
        }
        let mut nodes: Vec<usize> = Vec::new();
        for (n, f) in &p.nodal {
            if f.iter().any(|v| *v != 0.0)
                && !node_on.get(*n).copied().unwrap_or(false)
                && !nodes.contains(n)
            {
                nodes.push(*n);
            }
        }
        (members, nodes)
    }

    /// X4c (upgrading the X4b item-7 warning): a load group /
    /// tendon first applied while part of it lands on an
    /// inactive member or a node with no active member is
    /// refused by name — that part would silently never act,
    /// and a later deactivation would subtract a load that was
    /// never applied.  `label` names the packet / tendon
    /// (name or index), `source` the result source.  Checked
    /// per packet at the activation transition, before
    /// aggregation, so the culprit is identifiable; members
    /// activated in the same stage are already active here,
    /// and a packet that is never activated is never checked.
    fn check_apply(
        &self,
        stage_name: &str,
        source: StageSource,
        label: &str,
        p: &LoadPacket,
        st: &[MemberState],
    ) -> Result<(), FemError> {
        let (members, nodes) = self.dropped_parts(p, st);
        if members.is_empty() && nodes.is_empty() {
            return Ok(());
        }
        Err(FemError::InvalidInput(format!(
            "construction stage '{stage_name}': {} {label} applied while {} — that part would be dropped and never act, so the run is refused instead of silently losing the load; activate the elements first (same stage is fine) or split the load group / tendon",
            source.label(),
            dropped_desc(&members, &nodes)
        )))
    }

    /// X4c: switching a load group off after its members were
    /// removed subtracts a load that the removal release
    /// already took out (phantom subtraction) — refused by
    /// name; switch the group off before removing the members.
    fn check_remove(
        &self,
        stage_name: &str,
        label: &str,
        p: &LoadPacket,
        st: &[MemberState],
    ) -> Result<(), FemError> {
        let (members, nodes) = self.dropped_parts(p, st);
        if members.is_empty() && nodes.is_empty() {
            return Ok(());
        }
        Err(FemError::InvalidInput(format!(
            "construction stage '{stage_name}': load group {label} switched off while {} — removing the members already released that load, so subtracting it now would apply a phantom load that is not acting; switch the load group off before removing the elements (an earlier stage), or split the load group",
            dropped_desc(&members, &nodes)
        )))
    }

    /// X4c: a tendon time-dependent loss increment landing on
    /// a removed member (or a node left with no active member)
    /// keeps the named warning + partial instead of refusing:
    /// there is no tendons-off switch to order against the
    /// removal, and the loss itself is a small increment of a
    /// tendon that was stressed legally.  The text says so.
    fn warn_tendon_loss_dropped(
        &self,
        stage_name: &str,
        label: &str,
        p: &LoadPacket,
        st: &[MemberState],
        warnings: &mut Vec<String>,
    ) {
        let (members, nodes) = self.dropped_parts(p, st);
        if members.is_empty() && nodes.is_empty() {
            return;
        }
        push_warning(
            warnings,
            format!(
                "construction stage '{stage_name}': tendon {label} time-dependent loss increment dropped on {} — the member was removed after stressing and there is no tendons-off switch, so that loss increment does not act (partial); the tendon force on the remaining structure keeps its pre-removal fraction",
                dropped_desc(&members, &nodes)
            ),
        );
    }

    /// X4b (item 8): internal-force vector `K_link·u_total` of an
    /// elastic link as nodal loads (node frames) for the
    /// erection source — removing the link applies this vector
    /// to the remaining structure, exactly as removing a member
    /// releases its end forces.  Kinematics mirror
    /// `elastic_link_deformation` (rigid arms to the midpoint).
    fn elastic_link_release(
        &self,
        link: &Link3D,
        total_u: &[f64],
    ) -> Option<Vec<(usize, [f64; 6])>> {
        let Link3D::Elastic {
            node_i,
            node_j,
            k,
            ref_vec,
            ..
        } = *link
        else {
            return None;
        };
        let pi = self.base.nodes[node_i].coords();
        let pj = self.base.nodes[node_j].coords();
        let r = crate::frame3d::link_axes(pi, pj, ref_vec);
        // Deformation δ (link axes) from the total displacement,
        // mirroring `elastic_link_deformation`.
        let half0 = [
            (pj.0 - pi.0) / 2.0,
            (pj.1 - pi.1) / 2.0,
            (pj.2 - pi.2) / 2.0,
        ];
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let get = |n: usize| -> ([f64; 3], [f64; 3]) {
            let b = n * 6;
            (
                [total_u[b], total_u[b + 1], total_u[b + 2]],
                [total_u[b + 3], total_u[b + 4], total_u[b + 5]],
            )
        };
        let (ui, ti) = get(node_i);
        let (uj, tj) = get(node_j);
        let ai = cross(ti, half0);
        let aj = cross(tj, [-half0[0], -half0[1], -half0[2]]);
        let du = [
            uj[0] + aj[0] - ui[0] - ai[0],
            uj[1] + aj[1] - ui[1] - ai[1],
            uj[2] + aj[2] - ui[2] - ai[2],
        ];
        let dt = [tj[0] - ti[0], tj[1] - ti[1], tj[2] - ti[2]];
        let mut delta = [0.0; 6];
        for a in 0..3 {
            delta[a] = r[a][0] * du[0] + r[a][1] * du[1] + r[a][2] * du[2];
            delta[3 + a] = r[a][0] * dt[0] + r[a][1] * dt[1] + r[a][2] * dt[2];
        }
        let q: [f64; 6] = std::array::from_fn(|i| k[i] * delta[i]);
        // Local force/moment to global: Q = Rᵀ·q.
        let rot = |v: [f64; 3]| -> [f64; 3] {
            std::array::from_fn(|a| (0..3).map(|b| r[b][a] * v[b]).sum())
        };
        let force = rot([q[0], q[1], q[2]]);
        let moment = rot([q[3], q[4], q[5]]);
        let half = [
            (pj.0 - pi.0) / 2.0,
            (pj.1 - pi.1) / 2.0,
            (pj.2 - pi.2) / 2.0,
        ];
        // Rigid-arm moment: both ends take −half × F (see the
        // deformation definition), plus ∓ the link moment.
        let arm = [
            -(half[1] * force[2] - half[2] * force[1]),
            -(half[2] * force[0] - half[0] * force[2]),
            -(half[0] * force[1] - half[1] * force[0]),
        ];
        let gi = [
            -force[0],
            -force[1],
            -force[2],
            arm[0] - moment[0],
            arm[1] - moment[1],
            arm[2] - moment[2],
        ];
        let gj = [
            force[0],
            force[1],
            force[2],
            arm[0] + moment[0],
            arm[1] + moment[1],
            arm[2] + moment[2],
        ];
        Some(vec![
            (node_i, self.to_node_frame(node_i, gi)),
            (node_j, self.to_node_frame(node_j, gj)),
        ])
    }

    /// Run the staged analysis.
    ///
    /// # Errors
    ///
    /// Invalid input, or a singular stage structure (e.g. an unsupported
    /// active part).
    pub fn analyze(&self) -> Result<StagedResult, FemError> {
        self.validate()?;
        let nm = self.base.n_members();
        let nn = self.base.n_nodes();
        let n_dof = nn * 6;
        let mut st: Vec<MemberState> = (0..nm)
            .map(|_| MemberState {
                active: false,
                cast: 0.0,
                hist: Vec::new(),
            })
            .collect();
        let mut bnd_active = vec![false; self.boundaries.len()];
        let mut pk_active = vec![false; self.packets.len()];
        // Tendons: stressing time and fraction already applied.
        let mut tendon_state: Vec<Option<(f64, Vec<f64>)>> = vec![None; self.tendons.len()];
        let mut total = StageResponse::zero(n_dof, nm);
        let mut by_src: Vec<StageResponse> =
            (0..6).map(|_| StageResponse::zero(n_dof, nm)).collect();
        let mut steps = Vec::new();
        let mut ends = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        // Members that were active in an earlier stage (X4b
        // reactivation check below).
        let mut ever_active = vec![false; nm];
        // CSa: members whose Time Load offset has been applied (a
        // later removal + reinstallation does not reapply it).
        let mut offset_applied = vec![false; nm];
        // CSb composite sections: wet-concrete weight applied once
        // per definition (removal + reinstallation does not
        // reapply it), and members active in any earlier stage
        // (first-activation detection for the steel-part bearer).
        let mut wet_applied = vec![false; self.composite_sections.len()];
        let mut ever_active_all = vec![false; nm];
        for c in &self.composite_sections {
            push_warning(
                &mut warnings,
                format!(
                    "{}: effective from stage '{}' — increments before it keep the part 1 section and their internal forces stay frozen; the transformed section assumes both parts coaxial (centroid offset / neutral-axis shift is not modelled) and its shear areas are scaled by the modulus ratio (partial)",
                    c.label(),
                    self.stages[c.effective_stage].name
                ),
            );
            if self.member_law[c.member].is_some() {
                push_warning(
                    &mut warnings,
                    format!(
                        "{}: the member also carries a time-dependent law — creep / shrinkage / modulus development act on the whole transformed section uniformly, not part by part (partial)",
                        c.label()
                    ),
                );
            }
        }
        let mut template: Option<FrameAnalysisResult3D> = None;
        let mut time = 0.0;
        for (si, s) in self.stages.iter().enumerate() {
            crate::progress::report(
                si as f32 / self.stages.len().max(1) as f32,
                "construction stage",
            )?;
            // ---- instantaneous step --------------------------------------
            let mut src: [LoadPacket; 6] = Default::default();
            // CSb: activation bookkeeping for the wet-concrete
            // once-only rule (see the composite block below).
            let active_at_start: Vec<bool> = st.iter().map(|m| m.active).collect();
            let ever_before = ever_active_all.clone();
            let wet_before = wet_applied.clone();
            for &m in &s.deactivate_members {
                if st[m].active {
                    // Release the member's end forces onto its nodes.
                    let fg = self.member_global(m, &total.f[m])?;
                    let el = &self.base.members[m];
                    let mut a = [0.0; 6];
                    let mut b = [0.0; 6];
                    a.copy_from_slice(&fg[..6]);
                    b.copy_from_slice(&fg[6..]);
                    src[4]
                        .nodal
                        .push((el.node_i, self.to_node_frame(el.node_i, a)));
                    src[4]
                        .nodal
                        .push((el.node_j, self.to_node_frame(el.node_j, b)));
                    st[m].active = false;
                    st[m].hist.clear();
                    total.f[m] = [0.0; 12];
                    for r in &mut by_src {
                        r.f[m] = [0.0; 12];
                    }
                }
            }
            for &(m, age) in &s.activate_members {
                if !st[m].active {
                    // X4b: a member removed and reinstalled while a
                    // load packet / tendon carrying member loads on
                    // it stayed active: the removal released those
                    // loads, reinstallation does not reapply them
                    // (self-weight packets are the caller's
                    // exception — they arrive as a fresh packet in
                    // this same stage, checked below), and a later
                    // packet deactivation would subtract a load
                    // that is not acting.  Name it, never silent.
                    if ever_active[m] {
                        let reapplied = s.activate_loads.iter().any(|&p| {
                            self.packets[p]
                                .member
                                .iter()
                                .any(|l| l.member_idx() == m && member_load_nonzero(l))
                        });
                        let stale_packets: Vec<String> = pk_active
                            .iter()
                            .enumerate()
                            .filter(|&(p, &on)| {
                                on && self.packets[p]
                                    .member
                                    .iter()
                                    .any(|l| l.member_idx() == m && member_load_nonzero(l))
                            })
                            .map(|(p, _)| packet_label(&self.packets[p], p))
                            .collect();
                        let stale_tendons: Vec<String> = tendon_state
                            .iter()
                            .enumerate()
                            .filter(|(t, ts)| {
                                ts.is_some()
                                    && (self.tendons[*t]
                                        .loads
                                        .member
                                        .iter()
                                        .any(|l| l.member_idx() == m && member_load_nonzero(l))
                                        || self.tendons[*t].span_loads.iter().any(|sp| {
                                            sp.member.iter().any(|l| {
                                                l.member_idx() == m && member_load_nonzero(l)
                                            })
                                        }))
                            })
                            .map(|(t, _)| tendon_label(&self.tendons[t], t))
                            .collect();
                        if (!stale_packets.is_empty() && !reapplied) || !stale_tendons.is_empty() {
                            push_warning(
                                &mut warnings,
                                format!(
                                    "construction stage '{}': member {m} reactivated after removal while load group(s) [{}] / tendon(s) [{}] with member loads on it stayed active — those member loads were released on removal and are not reapplied on reinstallation, and switching the load group off later would subtract a load that is not acting (partial; a tendon has no off switch, so its stale part simply stays unapplied); toggle the load group off/on around the reinstallation",
                                    s.name,
                                    stale_packets.join(", "),
                                    stale_tendons.join(", ")
                                ),
                            );
                        }
                    }
                    if ever_active[m] && offset_applied[m] {
                        push_warning(
                            &mut warnings,
                            format!(
                                "construction stage '{}': member {m} reactivated after removal — its Time Load age offset was applied to the previous incarnation and is not reapplied; the reinstalled member ages from its activation age {age} d (partial)",
                                s.name
                            ),
                        );
                    }
                    ever_active[m] = true;
                    st[m] = MemberState {
                        active: true,
                        cast: time - age,
                        hist: Vec::new(),
                    };
                }
            }
            // P10b: tensioned members are attached stress-free in the
            // instantaneous step; their lack of fit is solved below so that
            // they carry exactly N at the end of the step.
            let tensioned: Vec<(usize, f64)> = s
                .tension_members
                .iter()
                .copied()
                .filter(|&(m, _)| !st[m].active)
                .collect();
            for &(m, _) in &tensioned {
                st[m] = MemberState {
                    active: true,
                    cast: time - 28.0,
                    hist: Vec::new(),
                };
            }
            // P10b: unstressed-length members (lack of fit from the current
            // chord).
            for &(m, l0) in &s.unstressed_members {
                if st[m].active {
                    continue;
                }
                st[m] = MemberState {
                    active: true,
                    cast: time - 28.0,
                    hist: Vec::new(),
                };
                let (l, e) = self.chord(m)?;
                let el = &self.base.members[m];
                let du: f64 = (0..3)
                    .map(|k| e[k] * (total.u[el.node_j * 6 + k] - total.u[el.node_i * 6 + k]))
                    .sum();
                let lc = l + du;
                src[1].member.push(FrameMemberLoad::Thermal {
                    member_idx: m,
                    strain: (l0 - lc) / l,
                    curv_z: 0.0,
                    curv_y: 0.0,
                });
            }
            // CSa Time Loads: shift each member's age clock once
            // (cast time and creep-history ages together), so later
            // creep / shrinkage / modulus increments read the older
            // age and the stage durations keep advancing both clocks
            // exactly once.  Validation has already refused same-stage
            // activation, inactive members, double coverage and the
            // Creep-source overlap by name.
            for &gi in &s.activate_time_loads {
                let g = &self.time_loads[gi];
                for &m in &g.members {
                    offset_applied[m] = true;
                    st[m].cast -= g.age_offset_days;
                    for h in &mut st[m].hist {
                        h.tau += g.age_offset_days;
                    }
                }
            }
            // Nodes carrying an active member right now (spring /
            // link release eligibility, X4b).
            let node_on_now = |st: &[MemberState]| -> Vec<bool> {
                let mut on = vec![false; nn];
                for (i, el) in self.base.members.iter().enumerate() {
                    if st[i].active {
                        on[el.node_i] = true;
                        on[el.node_j] = true;
                    }
                }
                on
            };
            for &b in &s.deactivate_boundaries {
                if bnd_active[b] {
                    bnd_active[b] = false;
                    match &self.boundaries[b] {
                        StageBoundary::Fix { node, dofs } => {
                            let (node, dofs) = (*node, *dofs);
                            let mut f = [0.0; 6];
                            for d in 0..6 {
                                if dofs[d] && !self.restrained_by_other(&bnd_active, node, d) {
                                    f[d] = -total.r[node * 6 + d];
                                    total.r[node * 6 + d] = 0.0;
                                    for r in &mut by_src {
                                        r.r[node * 6 + d] = 0.0;
                                    }
                                }
                            }
                            if f.iter().any(|v| *v != 0.0) {
                                src[4].nodal.push((node, f));
                            }
                        }
                        // X4b (item 8): removing a spring/link used
                        // to drop its current force silently — the
                        // remaining structure never felt the loss,
                        // unlike a removed member / released
                        // support.  Release K·u as an erection load.
                        StageBoundary::Spring(spring) => {
                            let on = node_on_now(&st);
                            if on.get(spring.node).copied().unwrap_or(false) {
                                let u_node = self.to_node_frame(
                                    spring.node,
                                    std::array::from_fn(|d| total.u[spring.node * 6 + d]),
                                );
                                let f: [f64; 6] = std::array::from_fn(|a| {
                                    (0..6).map(|c| spring.k[a][c] * u_node[c]).sum()
                                });
                                if f.iter().any(|v| *v != 0.0) {
                                    src[4].nodal.push((spring.node, f));
                                }
                            } else {
                                push_warning(
                                    &mut warnings,
                                    format!(
                                        "construction stage '{}': spring at node {} removed while the node carries no active member — its force release is skipped (the spring was not part of the active structure) (partial)",
                                        s.name, spring.node
                                    ),
                                );
                            }
                        }
                        StageBoundary::Link(link) => match *link {
                            Link3D::Rigid { master, slave, .. } => {
                                return Err(FemError::InvalidInput(format!(
                                    "construction stage '{}': removing rigid link {master}–{slave} is not supported — its constraint force is not tracked, so the release cannot be computed (partial); keep the link active or model it as an elastic link",
                                    s.name
                                )));
                            }
                            Link3D::Elastic { node_i, node_j, .. } => {
                                let on = node_on_now(&st);
                                if on.get(node_i).copied().unwrap_or(false)
                                    && on.get(node_j).copied().unwrap_or(false)
                                {
                                    if let Some(release) = self.elastic_link_release(link, &total.u)
                                    {
                                        for (n, f) in release {
                                            if f.iter().any(|v| *v != 0.0) {
                                                src[4].nodal.push((n, f));
                                            }
                                        }
                                    }
                                } else {
                                    push_warning(
                                        &mut warnings,
                                        format!(
                                            "construction stage '{}': elastic link {node_i}–{node_j} removed while an end node carries no active member — its force release is skipped (the link was not part of the active structure) (partial)",
                                            s.name
                                        ),
                                    );
                                }
                            }
                        },
                    }
                }
            }
            for &b in &s.activate_boundaries {
                bnd_active[b] = true;
            }
            for &p in &s.deactivate_loads {
                if pk_active[p] {
                    // X4c: phantom subtraction refused by name.
                    self.check_remove(
                        &s.name,
                        &packet_label(&self.packets[p], p),
                        &self.packets[p],
                        &st,
                    )?;
                    pk_active[p] = false;
                    append(&mut src[0], &self.packets[p].scaled(-1.0));
                }
            }
            for &p in &s.activate_loads {
                if !pk_active[p] {
                    // X4c: first application onto inactive
                    // members/nodes refused by name.
                    self.check_apply(
                        &s.name,
                        StageSource::Load,
                        &packet_label(&self.packets[p], p),
                        &self.packets[p],
                        &st,
                    )?;
                    pk_active[p] = true;
                    append(&mut src[0], &self.packets[p]);
                }
            }
            for &t in &s.activate_tendons {
                if tendon_state[t].is_none() {
                    // X4c: stressing onto inactive members/nodes
                    // refused by name (per span packet).
                    let label = tendon_label(&self.tendons[t], t);
                    if self.tendons[t].span_loads.is_empty() {
                        self.check_apply(
                            &s.name,
                            StageSource::Tendon,
                            &label,
                            &self.tendons[t].loads,
                            &st,
                        )?;
                    } else {
                        for (i, span) in self.tendons[t].span_loads.iter().enumerate() {
                            self.check_apply(
                                &s.name,
                                StageSource::Tendon,
                                &format!("{label} span {i}"),
                                span,
                                &st,
                            )?;
                        }
                    }
                    let n_span = self.tendons[t].span_loads.len().max(1);
                    tendon_state[t] = Some((time, vec![1.0; n_span]));
                    if self.tendons[t].span_loads.is_empty() {
                        append(&mut src[1], &self.tendons[t].loads);
                    } else {
                        for span in &self.tendons[t].span_loads {
                            append(&mut src[1], span);
                        }
                    }
                }
            }
            // IFb CS initial forces: increment in this stage,
            // member must be active now (not removed / not yet
            // activated) — error, never a silent skip.
            for &(m, f0) in &s.initial_forces {
                if !st[m].active {
                    return Err(FemError::InvalidInput(format!(
                        "stage {}: initial element force on member {m}, which is not active at this stage (not yet activated or already removed)",
                        s.name
                    )));
                }
                src[5].initial.push((m, f0));
            }
            // CSb Composite Sections: the member must stand in its
            // effective stage, and the wet-concrete weight lands
            // exactly once (Dead Load source) — in the activation
            // stage for the steel-part bearer, in the effective
            // stage for the composite bearer.  Section switching
            // itself is in `solve_step` / `effective_section`, so
            // earlier increments keep the part 1 section and their
            // forces stay frozen history.
            for (ci, c) in self.composite_sections.iter().enumerate() {
                let m = c.member;
                if si == c.effective_stage && !st[m].active {
                    return Err(FemError::InvalidInput(format!(
                        "{}: element is not active in its effective stage '{}' (not yet activated or already removed) — the composite section cannot take effect; activate the element in or before that stage, or move the effective stage",
                        c.label(),
                        s.name
                    )));
                }
                let wet_nonzero = c.wet_loads.iter().any(member_load_nonzero);
                let first_activation = st[m].active && !ever_before[m];
                if wet_before[ci]
                    && wet_nonzero
                    && st[m].active
                    && !first_activation
                    && (!active_at_start[m] || s.deactivate_members.contains(&m))
                {
                    push_warning(
                        &mut warnings,
                        format!(
                            "construction stage '{}': {} reactivated after removal — its wet-concrete self weight was applied once before the removal and is not reapplied on reinstallation, so the reinstalled element does not carry it (partial)",
                            s.name,
                            c.label()
                        ),
                    );
                }
                let wet_due = !wet_applied[ci]
                    && match c.wet_bearer {
                        WetConcreteBearer::SteelPart => first_activation,
                        WetConcreteBearer::CompositeSection => si == c.effective_stage,
                    };
                if wet_due {
                    if c.wet_bearer == WetConcreteBearer::SteelPart
                        && si == c.effective_stage
                        && wet_nonzero
                    {
                        push_warning(
                            &mut warnings,
                            format!(
                                "construction stage '{}': {} is first activated in its effective stage, so there is no steel-alone stage to carry the wet concrete — the wet-concrete self weight is applied in this stage on the composite section although the bearer is the steel part (partial); activate the element in an earlier stage or set the bearer to the composite section",
                                s.name,
                                c.label()
                            ),
                        );
                    }
                    src[0].member.extend(c.wet_loads.iter().copied());
                    wet_applied[ci] = true;
                }
            }
            for m in 0..nm {
                if st[m].active {
                    ever_active_all[m] = true;
                }
            }
            let mods: Vec<f64> = (0..nm)
                .map(|m| {
                    if st[m].active {
                        self.ratio(m, st[m].age_at(time))
                    } else {
                        1.0
                    }
                })
                .collect();
            let taus: Vec<f64> = (0..nm).map(|m| st[m].age_at(time)).collect();
            if !tensioned.is_empty() {
                let ms: Vec<usize> = tensioned.iter().map(|x| x.0).collect();
                let target: Vec<f64> = tensioned.iter().map(|x| x.1).collect();
                let eps = self.lack_of_fit_for(
                    &st,
                    &bnd_active,
                    &mods,
                    &taus,
                    &src,
                    &total,
                    &by_src,
                    &ms,
                    &target,
                    &mut template,
                    si,
                )?;
                for (k, &m) in ms.iter().enumerate() {
                    src[1].member.push(FrameMemberLoad::Thermal {
                        member_idx: m,
                        strain: eps[k],
                        curv_z: 0.0,
                        curv_y: 0.0,
                    });
                }
            }
            let inc = self.solve_step(&st, &bnd_active, &mods, &src, &mut template, si)?;
            self.record(&mut st, &taus, &inc, &src, &mut total, &mut by_src);
            steps.push(StageStep {
                stage: si,
                step: 0,
                time,
                total: total.clone(),
            });
            // ---- time steps ------------------------------------------------
            let t0 = time;
            let mut prev = time;
            for (k, dt) in self.step_times(si).into_iter().enumerate() {
                crate::progress::check()?;
                let tn = t0 + dt;
                let mut src: [LoadPacket; 6] = Default::default();
                let mut mods = vec![1.0; nm];
                let mut taus = vec![0.0; nm];
                for m in 0..nm {
                    if !st[m].active {
                        continue;
                    }
                    let (a0, a1) = (st[m].age_at(prev), st[m].age_at(tn));
                    let tau = (a0 * a1).sqrt();
                    taus[m] = tau;
                    let Some(l) = self.member_law[m] else {
                        continue;
                    };
                    let law = &self.laws[l];
                    // X4a: the creep part of the step compliance is
                    // gated by the creep switch — with creep off the
                    // step modulus is the age modulus alone, exactly
                    // as for a φ ≡ 0 law (shrinkage-only runs were
                    // silently softened by φ before).
                    let jr = 1.0 / law.modulus_ratio(tau)
                        + if self.control.creep {
                            law.creep(a1, tau)
                        } else {
                            0.0
                        };
                    mods[m] = 1.0 / jr;
                    // CSb: creep imposed strains conjugate to the
                    // section the increments actually use in this
                    // stage (composite from its effective stage).
                    let sec = self.effective_section(m, si);
                    let (ea, eiy, eiz) = (sec.E * sec.area, sec.E * sec.iy, sec.E * sec.iz);
                    if self.control.creep && !st[m].hist.is_empty() {
                        let mut e = [0.0; 3];
                        for h in &st[m].hist {
                            let dphi = law.creep(a1, h.tau) - law.creep(a0.max(h.tau), h.tau);
                            for c in 0..3 {
                                e[c] += h.d[c] * dphi;
                            }
                        }
                        let strain = e[0] / ea;
                        // Mechanical curvature conjugates (module doc):
                        // m_z ↔ +curv_z, m_y ↔ −curv_y.
                        let curv_y = -e[1] / eiy;
                        let curv_z = e[2] / eiz;
                        if strain != 0.0 || curv_y != 0.0 || curv_z != 0.0 {
                            src[2].member.push(FrameMemberLoad::Thermal {
                                member_idx: m,
                                strain,
                                curv_z,
                                curv_y,
                            });
                        }
                    }
                    if self.control.shrinkage {
                        let d = law.shrinkage(a1) - law.shrinkage(a0);
                        if d != 0.0 {
                            src[3].member.push(FrameMemberLoad::Thermal {
                                member_idx: m,
                                strain: -d,
                                curv_z: 0.0,
                                curv_y: 0.0,
                            });
                        }
                    }
                }
                for (ti, tsd) in tendon_state.iter_mut().enumerate() {
                    if let Some((ts, applied)) = tsd {
                        if self.tendons[ti].span_loads.is_empty() {
                            let f = self.tendons[ti].fraction(tn - *ts);
                            let d = f - applied[0];
                            if d != 0.0 {
                                let inc = self.tendons[ti].loads.scaled(d);
                                self.warn_tendon_loss_dropped(
                                    &s.name,
                                    &tendon_label(&self.tendons[ti], ti),
                                    &inc,
                                    &st,
                                    &mut warnings,
                                );
                                append(&mut src[1], &inc);
                                applied[0] = f;
                            }
                        } else {
                            for (si, span) in self.tendons[ti].span_loads.iter().enumerate() {
                                let f = self.tendons[ti].fraction_span(si, tn - *ts);
                                let d = f - applied[si];
                                if d != 0.0 {
                                    let inc = span.scaled(d);
                                    self.warn_tendon_loss_dropped(
                                        &s.name,
                                        &format!(
                                            "{} span {si}",
                                            tendon_label(&self.tendons[ti], ti)
                                        ),
                                        &inc,
                                        &st,
                                        &mut warnings,
                                    );
                                    append(&mut src[1], &inc);
                                    applied[si] = f;
                                }
                            }
                        }
                    }
                }
                let inc = self.solve_step(&st, &bnd_active, &mods, &src, &mut template, si)?;
                self.record(&mut st, &taus, &inc, &src, &mut total, &mut by_src);
                steps.push(StageStep {
                    stage: si,
                    step: k + 1,
                    time: tn,
                    total: total.clone(),
                });
                prev = tn;
            }
            time = t0 + s.duration;
            ends.push(StageEnd {
                stage: si,
                time,
                by_source: by_src.clone(),
                active_members: st.iter().map(|m| m.active).collect(),
                member_ages: st
                    .iter()
                    .map(|m| m.active.then_some(m.age_at(time)))
                    .collect(),
            });
        }
        let template = match template {
            Some(t) => t,
            None => return Err(FemError::InvalidModel("no stage could be analysed".into())),
        };
        Ok(StagedResult {
            steps,
            stage_ends: ends,
            template,
            warnings,
        })
    }

    /// Undeformed length and unit chord vector `i → j` of a member.
    fn chord(&self, m: usize) -> Result<(f64, [f64; 3]), FemError> {
        let el = &self.base.members[m];
        let (pi, pj) = (&self.base.nodes[el.node_i], &self.base.nodes[el.node_j]);
        let d = [pj.x - pi.x, pj.y - pi.y, pj.z - pi.z];
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if l <= 0.0 {
            return Err(FemError::InvalidModel(format!(
                "member {m} has zero length"
            )));
        }
        Ok((l, [d[0] / l, d[1] / l, d[2] / l]))
    }

    fn restrained_by_other(&self, active: &[bool], node: usize, d: usize) -> bool {
        self.boundaries.iter().zip(active).any(|(b, &a)| {
            a && matches!(b, StageBoundary::Fix { node: n, dofs } if *n == node && dofs[d])
        })
    }

    fn member_global(&self, m: usize, f: &[f64; 12]) -> Result<[f64; 12], FemError> {
        let el = &self.base.members[m];
        let pi = self.base.nodes[el.node_i].coords();
        let pj = self.base.nodes[el.node_j].coords();
        let (x, y, z) = el.local_axes(pi, pj)?;
        let mut g = [0.0; 12];
        for blk in 0..4 {
            let o = blk * 3;
            for i in 0..3 {
                g[o + i] = f[o] * x[i] + f[o + 1] * y[i] + f[o + 2] * z[i];
            }
        }
        Ok(g)
    }

    fn to_node_frame(&self, node: usize, v: [f64; 6]) -> [f64; 6] {
        match self.base.node_axes(node) {
            None => v,
            Some(r) => {
                let mut o = [0.0; 6];
                for blk in 0..2 {
                    for a in 0..3 {
                        o[blk * 3 + a] = (0..3).map(|c| r[a][c] * v[blk * 3 + c]).sum();
                    }
                }
                o
            }
        }
    }

    /// Auto-constrained `(node, dof)` pairs for the active `members` (see
    /// [`StagedModel::cable_members`]); DOFs already in `fixed` are skipped.
    fn cable_auto_constraints(
        &self,
        active: &[usize],
        node_on: &[bool],
        fixed: &[(usize, usize, f64)],
    ) -> Vec<(usize, usize)> {
        if !self.cable_members.iter().any(|&c| c) {
            return Vec::new();
        }
        let nn = node_on.len();
        // Per node: any non-cable active member, and the axes used by cables.
        let mut non_cable = vec![false; nn];
        let mut used = vec![[false; 3]; nn];
        for &i in active {
            let el = &self.base.members[i];
            let is_cable = self.cable_members.get(i).copied().unwrap_or(false);
            let (pi, pj) = (&self.base.nodes[el.node_i], &self.base.nodes[el.node_j]);
            let d = [pj.x - pi.x, pj.y - pi.y, pj.z - pi.z];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-300);
            for n in [el.node_i, el.node_j] {
                if !is_cable {
                    non_cable[n] = true;
                    continue;
                }
                for (ax, dv) in d.iter().enumerate() {
                    if (dv / l).abs() > 1e-9 {
                        used[n][ax] = true;
                    }
                }
            }
        }
        let supported = |n: usize| fixed.iter().any(|&(f, _, _)| f == n);
        let mut out = Vec::new();
        for n in 0..nn {
            if !node_on[n] || non_cable[n] || supported(n) {
                continue;
            }
            for d in 3..6 {
                out.push((n, d));
            }
            for (ax, &u) in used[n].iter().enumerate() {
                if !u {
                    out.push((n, ax));
                }
            }
        }
        out
    }

    /// P10b: lack-of-fit strains of members `ms` such that their mean
    /// axial forces after the step with loads `src` equal `target` — linear,
    /// exact:
    /// `N = a + B·ε` from one solve per member.
    #[allow(clippy::too_many_arguments)]
    fn lack_of_fit_for(
        &self,
        st: &[MemberState],
        bnd: &[bool],
        mods: &[f64],
        taus: &[f64],
        src: &[LoadPacket; 6],
        total: &StageResponse,
        by_src: &[StageResponse],
        ms: &[usize],
        target: &[f64],
        template: &mut Option<FrameAnalysisResult3D>,
        stage_idx: usize,
    ) -> Result<Vec<f64>, FemError> {
        let forces = |src: &[LoadPacket; 6],
                      template: &mut Option<FrameAnalysisResult3D>|
         -> Result<Vec<f64>, FemError> {
            let inc = self.solve_step(st, bnd, mods, src, template, stage_idx)?;
            let mut st2: Vec<MemberState> = st.to_vec();
            let mut tot = total.clone();
            let mut bs: Vec<StageResponse> = by_src.to_vec();
            self.record(&mut st2, taus, &inc, src, &mut tot, &mut bs);
            Ok(ms
                .iter()
                .map(|&m| 0.5 * (tot.f[m][6] - tot.f[m][0]))
                .collect())
        };
        let a = forces(src, template)?;
        let n = ms.len();
        let unit = 1e-3;
        let mut mat = vec![vec![0.0; n + 1]; n];
        for (j, &m) in ms.iter().enumerate() {
            crate::progress::check()?;
            let mut sj: [LoadPacket; 6] = src.clone();
            sj[1].member.push(FrameMemberLoad::Thermal {
                member_idx: m,
                strain: unit,
                curv_z: 0.0,
                curv_y: 0.0,
            });
            let fj = forces(&sj, template)?;
            for i in 0..n {
                mat[i][j] = (fj[i] - a[i]) / unit;
            }
        }
        for i in 0..n {
            mat[i][n] = target[i] - a[i];
        }
        // Exact when the members' forces are independent; otherwise (forces
        // statically fixed by a mechanism-free but determinate part, e.g. a
        // freely rotating deck carried by two stays) the least-squares
        // minimum-norm lack of fit (the forces then follow equilibrium).
        Ok(backward::gauss(mat.clone())
            .filter(|x| x.iter().all(|v| v.is_finite()))
            .filter(|_| backward::well_conditioned(&mat))
            .unwrap_or_else(|| backward::min_norm(&mat)))
    }

    /// Solve one step for each non-empty source with the active structure
    /// and modulus ratios `mods`.  `stage_idx` selects the CSb
    /// composite sections effective in that stage (increments only;
    /// earlier history is untouched).
    fn solve_step(
        &self,
        st: &[MemberState],
        bnd: &[bool],
        mods: &[f64],
        src: &[LoadPacket; 6],
        template: &mut Option<FrameAnalysisResult3D>,
        stage_idx: usize,
    ) -> Result<[Option<StageResponse>; 6], FemError> {
        if self.base.n_shells() > 0 {
            return Err(FemError::InvalidModel(
                "construction-stage analysis does not support shell elements".into(),
            ));
        }
        let nm = self.base.n_members();
        let nn = self.base.n_nodes();
        let mut m = self.base.clone();
        m.nodal_forces.clear();
        m.fixed_dofs.clear();
        m.member_loads.clear();
        m.clear_initial_element_forces();
        m.springs.clear();
        m.links.clear();
        let mut map = vec![None; nm];
        let mut members = Vec::new();
        let mut node_on = vec![false; nn];
        let mut active_idx = Vec::new();
        for (i, el) in self.base.members.iter().enumerate() {
            if st[i].active {
                let mut e = el.clone();
                // CSb: from the effective stage on, increments use
                // the transformed composite section; the modulus
                // ratio (creep / age) scales it uniformly.
                e.section = self.effective_section(i, stage_idx);
                let s = mods[i];
                e.section.E *= s;
                e.section.G *= s;
                map[i] = Some(members.len());
                active_idx.push(i);
                node_on[e.node_i] = true;
                node_on[e.node_j] = true;
                members.push(e);
            }
        }
        if members.is_empty() {
            return Ok(Default::default());
        }
        m.members = members;
        for (b, &on) in self.boundaries.iter().zip(bnd) {
            if !on {
                continue;
            }
            match b {
                StageBoundary::Fix { node, dofs } => {
                    for (d, &f) in dofs.iter().enumerate() {
                        if f && !m.fixed_dofs.iter().any(|&(n, dd, _)| n == *node && dd == d) {
                            m.fixed_dofs.push((*node, d, 0.0));
                        }
                    }
                }
                StageBoundary::Spring(s) => {
                    if node_on[s.node] {
                        m.springs.push(*s);
                    }
                }
                StageBoundary::Link(l) => {
                    let (a, c) = match *l {
                        Link3D::Elastic { node_i, node_j, .. } => (node_i, node_j),
                        Link3D::Rigid { master, slave, .. } => (master, slave),
                    };
                    if node_on[a] && node_on[c] {
                        m.links.push(*l);
                    }
                }
            }
        }
        // P10: singularity auto-constraint of nodes carried only by active
        // cables (re-derived per step from the active members; the base
        // model's own fixed DOFs are cleared above).
        for (n, d) in self.cable_auto_constraints(&active_idx, &node_on, &m.fixed_dofs) {
            m.fixed_dofs.push((n, d, 0.0));
        }
        // Nodes outside the active structure are held.
        for (n, &on) in node_on.iter().enumerate() {
            if !on {
                for d in 0..6 {
                    if !m.fixed_dofs.iter().any(|&(nn2, dd, _)| nn2 == n && dd == d) {
                        m.fixed_dofs.push((n, d, 0.0));
                    }
                }
            }
        }
        let mut out: [Option<StageResponse>; 6] = Default::default();
        for (k, p) in src.iter().enumerate() {
            if p.is_empty() && template.is_some() {
                continue;
            }
            let mut mk = m.clone();
            for (n, f) in &p.nodal {
                if node_on[*n] {
                    for (d, &fd) in f.iter().enumerate() {
                        if fd != 0.0 {
                            mk.nodal_forces.push((*n, d, fd));
                        }
                    }
                }
            }
            for l in &p.member {
                if let Some(to) = map[l.member_idx()] {
                    mk.member_loads.push(remap_member_load(l, to));
                }
            }
            let init: Vec<(usize, [f64; 12])> = p
                .initial
                .iter()
                .filter_map(|(mi, f)| map[*mi].map(|to| (to, *f)))
                .collect();
            if init.len() != p.initial.len() {
                return Err(FemError::InvalidInput(
                    "initial element force on an inactive member in a stage step".into(),
                ));
            }
            mk.set_initial_element_forces(init);
            let res = mk.solve()?;
            if template.is_none() {
                let mut t = res.clone();
                // Template over the full base model geometry.
                t.n_members = nm;
                t.member_nodes = self
                    .base
                    .members
                    .iter()
                    .map(|e| (e.node_i, e.node_j))
                    .collect();
                t.member_ref_vecs = self.base.members.iter().map(|e| e.ref_vec).collect();
                // X4b: full-model rigid end offsets for result axes.
                let offs: Vec<[[f64; 3]; 2]> =
                    self.base.members.iter().map(|e| e.offsets()).collect();
                t.member_offsets = if offs.iter().all(|o| o.iter().flatten().all(|v| *v == 0.0)) {
                    Vec::new()
                } else {
                    offs
                };
                t.member_end_forces = vec![[0.0; 12]; nm];
                *template = Some(t);
                if p.is_empty() {
                    continue;
                }
            }
            let mut r = StageResponse::zero(nn * 6, nm);
            r.u = res.displacements;
            r.r = res.reactions;
            for (i, to) in map.iter().enumerate() {
                if let Some(j) = to {
                    r.f[i] = res.member_end_forces[*j];
                }
            }
            out[k] = Some(r);
        }
        Ok(out)
    }

    /// Add the step increments to the totals and the members' histories.
    fn record(
        &self,
        st: &mut [MemberState],
        taus: &[f64],
        inc: &[Option<StageResponse>; 6],
        src: &[LoadPacket; 6],
        total: &mut StageResponse,
        by_src: &mut [StageResponse],
    ) {
        let nm = self.base.n_members();
        let mut sum_f = vec![[0.0; 12]; nm];
        for (k, r) in inc.iter().enumerate() {
            if let Some(r) = r {
                total.add(r);
                by_src[k].add(r);
                for i in 0..nm {
                    for c in 0..12 {
                        sum_f[i][c] += r.f[i][c];
                    }
                }
            }
        }
        // Mean simply-supported correction of the step's mechanical loads.
        let mut corr = vec![[0.0; 12]; nm];
        for p in src {
            for l in &p.member {
                if matches!(l, FrameMemberLoad::Thermal { .. }) {
                    continue;
                }
                let i = l.member_idx();
                if !st[i].active {
                    continue;
                }
                let el = &self.base.members[i];
                let len = el.length(
                    self.base.nodes[el.node_i].coords(),
                    self.base.nodes[el.node_j].coords(),
                );
                let mut q = el.equivalent_loads_local(l, len);
                // B3a pitfall 10: the creep-history correction must use
                // the same condensed equivalent loads as the solve
                // (pins and semi-rigid springs alike), not the raw
                // fixed-end vector.
                if !el.releases().is_rigid() {
                    let pi = self.base.nodes[el.node_i].coords();
                    let pj = self.base.nodes[el.node_j].coords();
                    if let Ok(k_local) = el.local_stiffness(pi, pj) {
                        q = el.condense_equivalent_loads(q, &k_local);
                    }
                }
                for c in 0..12 {
                    corr[i][c] += q[c];
                }
            }
        }
        for i in 0..nm {
            if !st[i].active || self.member_law[i].is_none() {
                continue;
            }
            let f = &sum_f[i];
            let q = &corr[i];
            let d = [
                (f[6] - f[0]) / 2.0 + (q[6] - q[0]) / 2.0,
                (f[4] - f[10]) / 2.0 + (q[4] - q[10]) / 2.0,
                (f[11] - f[5]) / 2.0 + (q[11] - q[5]) / 2.0,
            ];
            if d.iter().any(|v| *v != 0.0) {
                st[i].hist.push(Hist { tau: taus[i], d });
            }
        }
        // X4b (item 8): a node with no active member has no
        // force path, so its accumulated reaction must be zero.
        // Removing the last member at a support left the old
        // reaction in the totals (the release load is dropped
        // at the now-inactive node, and an empty structure
        // solves no increment), so reinstallation counted the
        // reaction twice.  Zero it in the total and every
        // source (the support-release precedent above).
        let mut node_on = vec![false; self.base.n_nodes()];
        for (i, el) in self.base.members.iter().enumerate() {
            if st[i].active {
                node_on[el.node_i] = true;
                node_on[el.node_j] = true;
            }
        }
        for (n, &on) in node_on.iter().enumerate() {
            if !on {
                for d in 0..6 {
                    total.r[n * 6 + d] = 0.0;
                    for r in by_src.iter_mut() {
                        r.r[n * 6 + d] = 0.0;
                    }
                }
            }
        }
    }
}

/// X4b: whether a member load carries any non-zero magnitude.
fn member_load_nonzero(l: &FrameMemberLoad) -> bool {
    use FrameMemberLoad as L;
    match *l {
        L::UniformAxial { q_x, .. } => q_x != 0.0,
        L::UniformY { q_y, .. } => q_y != 0.0,
        L::UniformZ { q_z, .. } => q_z != 0.0,
        L::LinearY { q_i, q_j, .. } | L::LinearZ { q_i, q_j, .. } => q_i != 0.0 || q_j != 0.0,
        L::PointLoad { f_x, f_y, f_z, .. } => f_x != 0.0 || f_y != 0.0 || f_z != 0.0,
        L::Trapezoid { q1, q2, .. } => q1 != 0.0 || q2 != 0.0,
        L::MomentTrapezoid { m1, m2, .. } => m1 != 0.0 || m2 != 0.0,
        L::PointMoment { m_x, m_y, m_z, .. } => m_x != 0.0 || m_y != 0.0 || m_z != 0.0,
        L::Thermal {
            strain,
            curv_z,
            curv_y,
            ..
        } => strain != 0.0 || curv_z != 0.0 || curv_y != 0.0,
    }
}

/// X4c: human description of the dropped parts of a packet.
fn dropped_desc(members: &[usize], nodes: &[usize]) -> String {
    let mut parts = Vec::new();
    if !members.is_empty() {
        parts.push(format!("member load(s) on inactive member(s) {members:?}"));
    }
    if !nodes.is_empty() {
        parts.push(format!(
            "nodal load(s) on node(s) {nodes:?} with no active member"
        ));
    }
    parts.join(" and ")
}

/// X4c: display label of a load packet (its load-group name,
/// or the packet index when unnamed).
fn packet_label(p: &LoadPacket, idx: usize) -> String {
    if p.name.is_empty() {
        format!("#{idx}")
    } else {
        format!("'{}'", p.name)
    }
}

/// X4c: display label of a tendon (its profile name, or the
/// tendon index when unnamed).
fn tendon_label(t: &StageTendon, idx: usize) -> String {
    if t.name.is_empty() {
        format!("#{idx}")
    } else {
        format!("'{}'", t.name)
    }
}

/// Push a warning once (exact-string dedupe: time steps repeat
/// the same dropped tendon increment many times).
fn push_warning(warnings: &mut Vec<String>, w: String) {
    if !warnings.contains(&w) {
        warnings.push(w);
    }
}

/// Local end forces of a member carrying the axial force `n` (tension +).
fn append(a: &mut LoadPacket, b: &LoadPacket) {
    if a.name.is_empty() {
        a.name.clone_from(&b.name);
    }
    a.nodal.extend(b.nodal.iter().cloned());
    a.member.extend(b.member.iter().cloned());
    a.initial.extend(b.initial.iter().cloned());
}

/// One member of a tendon path: parabolic eccentricity through `e = [i,
/// mid, j]` in local axis `dir` (1 = y, 2 = z) and the tendon force at the
/// i and j ends (linear in between, e.g. after friction losses).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TendonSpan {
    /// Base-model member index.
    pub member: usize,
    /// Local axis of the eccentricity: 1 = y, 2 = z.
    pub dir: usize,
    /// Eccentricity at the i end, the midpoint and the j end (m).
    pub e: [f64; 3],
    /// Tendon force at the i and j ends (N, tension positive).
    pub p: [f64; 2],
}

/// Equivalent loads on the concrete of a tendon along `path` (any number of
/// members, each with its own parabola and force variation).
///
/// Per member the tendon acts on the concrete with `d(P·t)/ds` along its
/// length plus `±P·t` at the member ends (cut forces of adjacent members
/// cancel except for kinks; the anchorages are the free ends).  With
/// `e(x)` the parabola and `P(x)` linear:
///
/// * axial `q_x = P′` (friction drag),
/// * transverse `q = (P·e′)′ + e′·P′` — the second term is the distributed
///   moment `−e·P′` of the eccentric drag converted to an equivalent
///   transverse load (consistent for Euler–Bernoulli beams, with end
///   forces `∓e·P′`),
/// * end forces / moments `P·t` and `P·e` (applied to the nodes in global
///   axes, so member forces are reported inside the member).
///
/// For a constant force and a parabola with sag `f` this is the classic
/// `w = 8·P·f/L²` plus the anchorage forces `P`, `P·e′`, `P·e`.
///
/// # Errors
///
/// Out-of-range member or a bad axis.
pub fn tendon_packet(base: &FrameModel3D, path: &[TendonSpan]) -> Result<LoadPacket, FemError> {
    let mut out = LoadPacket::default();
    for s in path {
        if s.member >= base.n_members() || !(s.dir == 1 || s.dir == 2) {
            return Err(FemError::InvalidInput(format!(
                "tendon span on member {} / axis {} is invalid",
                s.member, s.dir
            )));
        }
        let el = &base.members[s.member];
        let pi = base.nodes[el.node_i].coords();
        let pj = base.nodes[el.node_j].coords();
        let len = el.length(pi, pj);
        let [ei, em, ej] = s.e;
        let c = 2.0 * (ei - 2.0 * em + ej) / (len * len);
        let b = (ej - ei) / len - c * len;
        let d0 = b;
        let d1 = b + 2.0 * c * len;
        let [p0, p1] = s.p;
        let dp = (p1 - p0) / len;
        // Transverse line load at both ends: (P e')' + e' P' = 2 P' e' + 2 c P.
        let q0 = 2.0 * dp * d0 + 2.0 * c * p0;
        let q1 = 2.0 * dp * d1 + 2.0 * c * p1;
        let m = s.member;
        if dp != 0.0 {
            out.member.push(FrameMemberLoad::UniformAxial {
                member_idx: m,
                q_x: dp,
            });
        }
        if q0 != 0.0 || q1 != 0.0 {
            out.member.push(if s.dir == 1 {
                FrameMemberLoad::LinearY {
                    member_idx: m,
                    q_i: q0,
                    q_j: q1,
                }
            } else {
                FrameMemberLoad::LinearZ {
                    member_idx: m,
                    q_i: q0,
                    q_j: q1,
                }
            });
        }
        // End actions in local axes: force (x, transverse) and moment.
        let mut f = [0.0; 12];
        let t = s.dir; // transverse slot
        f[0] = p0;
        f[t] = p0 * d0 + ei * dp;
        f[6] = -p1;
        f[6 + t] = -p1 * d1 - ej * dp;
        if s.dir == 1 {
            f[5] = -ei * p0;
            f[11] = ej * p1;
        } else {
            f[4] = ei * p0;
            f[10] = -ej * p1;
        }
        let (x, y, z) = el.local_axes(pi, pj)?;
        for (end, node) in [(0usize, el.node_i), (6usize, el.node_j)] {
            let mut g = [0.0; 6];
            for blk in 0..2 {
                let o = end + blk * 3;
                for k in 0..3 {
                    g[blk * 3 + k] = f[o] * x[k] + f[o + 1] * y[k] + f[o + 2] * z[k];
                }
            }
            let g = match base.node_axes(node) {
                None => g,
                Some(r) => {
                    let mut o = [0.0; 6];
                    for blk in 0..2 {
                        for a in 0..3 {
                            o[blk * 3 + a] = (0..3).map(|c| r[a][c] * g[blk * 3 + c]).sum();
                        }
                    }
                    o
                }
            };
            out.nodal.push((node, g));
        }
    }
    Ok(out)
}

// P10b: backward (dismantling) analysis.
#[path = "frame3d_stage_backward.rs"]
mod backward;
pub use backward::{
    BackwardResult, BackwardStage, ClosureAdjustment, ClosureSite, ClosureSolution,
    ClosureSolveOptions,
};
