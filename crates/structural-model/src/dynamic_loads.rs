//! TH1 dynamic-load definitions: the time-function library,
//! Dynamic Nodal Loads (registry 759, TH1a), Time Varying Static
//! Loads (760, TH1b) and Result Functions / Concurrent Result
//! Groups (762/763, TH1b) — all partial vs Civil NX.
//!
//! A [`TimeFunction`] is a named polyline `(t, value)` stored
//! **embedded** in the project (ground records included — no
//! external file dependency), with an explicit unit and an explicit
//! outside-interval behaviour (TH1a pitfalls 3/4):
//!
//! - `Dimensionless` functions scale dynamic nodal loads;
//! - `G` / `Mps2` functions are ground-acceleration histories and
//!   are converted to m/s² when sampled.
//!
//! Referencing an acceleration function from a dynamic nodal load
//! (or a dimensionless function as ground motion) is rejected, so
//! the amplitude can never be counted twice.  Outside the defined
//! interval the value is either held at the end ordinate or zero
//! (default zero) — the preview draws the tail so the choice is
//! visible, never silent.

use serde::{Deserialize, Serialize};

use crate::i18n::trf;

/// Standard gravity (m/s²) for `g`-unit ground records.
pub const GRAVITY: f64 = 9.80665;

/// Unit of a time function's ordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TimeFunctionUnit {
    /// Scale factor for dynamic nodal loads (default).
    #[default]
    Dimensionless,
    /// Ground acceleration in g.
    G,
    /// Ground acceleration in m/s².
    Mps2,
}

impl TimeFunctionUnit {
    pub fn label(self) -> &'static str {
        match self {
            TimeFunctionUnit::Dimensionless => "Dimensionless (load scale)",
            TimeFunctionUnit::G => "Ground acceleration (g)",
            TimeFunctionUnit::Mps2 => "Ground acceleration (m/s²)",
        }
    }

    /// Short token for tables / MGT.
    pub fn token(self) -> &'static str {
        match self {
            TimeFunctionUnit::Dimensionless => "DIMENSIONLESS",
            TimeFunctionUnit::G => "G",
            TimeFunctionUnit::Mps2 => "MPS2",
        }
    }

    pub fn from_token(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "DIMENSIONLESS" | "NONE" | "-" => Some(TimeFunctionUnit::Dimensionless),
            "G" => Some(TimeFunctionUnit::G),
            "MPS2" | "M/S2" | "M/S^2" => Some(TimeFunctionUnit::Mps2),
            _ => None,
        }
    }

    /// Multiplier to canonical units (dimensionless / m/s²).
    pub fn to_canonical(self) -> f64 {
        match self {
            TimeFunctionUnit::Dimensionless | TimeFunctionUnit::Mps2 => 1.0,
            TimeFunctionUnit::G => GRAVITY,
        }
    }

    pub fn is_acceleration(self) -> bool {
        !matches!(self, TimeFunctionUnit::Dimensionless)
    }
}

/// Value outside the defined time interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OutsideInterval {
    /// Zero outside `[t_first, t_last]` (default).
    #[default]
    Zero,
    /// Hold the first / last ordinate.
    Hold,
}

impl OutsideInterval {
    pub fn label(self) -> &'static str {
        match self {
            OutsideInterval::Zero => "Zero outside interval",
            OutsideInterval::Hold => "Hold end value outside interval",
        }
    }

    pub fn token(self) -> &'static str {
        match self {
            OutsideInterval::Zero => "ZERO",
            OutsideInterval::Hold => "HOLD",
        }
    }

    pub fn from_token(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "ZERO" => Some(OutsideInterval::Zero),
            "HOLD" => Some(OutsideInterval::Hold),
            _ => None,
        }
    }
}

/// One named time function (embedded polyline).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeFunction {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub unit: TimeFunctionUnit,
    #[serde(default)]
    pub outside: OutsideInterval,
    /// `(t [s], value [unit])` points, strictly increasing t ≥ 0.
    pub points: Vec<[f64; 2]>,
    /// Provenance note (e.g. imported record file name); display only.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

impl TimeFunction {
    /// Hard validation (TH1a pitfall 3): at least one point, finite,
    /// t ≥ 0 and strictly increasing.  Nothing is silently sorted
    /// or deduplicated — bad input is an error naming the point.
    pub fn validate(&self) -> Result<(), String> {
        if self.points.is_empty() {
            return Err(trf!(
                "time function '{}': at least one point is required",
                "时间函数“{}”：至少需要一个点",
                self.name
            ));
        }
        for (i, p) in self.points.iter().enumerate() {
            if !p[0].is_finite() || !p[1].is_finite() {
                return Err(trf!(
                    "time function '{}': point {} must be finite",
                    "时间函数“{}”：第 {} 个点必须为有限值",
                    self.name,
                    i + 1
                ));
            }
            if p[0] < 0.0 {
                return Err(trf!(
                    "time function '{}': point {} has negative time {} s",
                    "时间函数“{}”：第 {} 个点时刻为负（{} s）",
                    self.name,
                    i + 1,
                    p[0]
                ));
            }
            if i > 0 && p[0] <= self.points[i - 1][0] {
                return Err(trf!(
                    "time function '{}': times must strictly increase (point {} t={} after t={}); not sorted automatically",
                    "时间函数“{}”：时刻必须严格递增（第 {} 个点 t={}，前一点 t={}）；不会自动排序",
                    self.name,
                    i + 1,
                    p[0],
                    self.points[i - 1][0]
                ));
            }
        }
        Ok(())
    }

    /// Canonical value at time `t` (dimensionless, or m/s² for
    /// acceleration functions), linear between points, with the
    /// declared outside-interval behaviour.
    pub fn value_at(&self, t: f64) -> f64 {
        let k = self.unit.to_canonical();
        let pts = &self.points;
        if pts.is_empty() {
            return 0.0;
        }
        if t < pts[0][0] {
            return match self.outside {
                OutsideInterval::Zero => 0.0,
                OutsideInterval::Hold => pts[0][1] * k,
            };
        }
        if t > pts[pts.len() - 1][0] {
            return match self.outside {
                OutsideInterval::Zero => 0.0,
                OutsideInterval::Hold => pts[pts.len() - 1][1] * k,
            };
        }
        let i = pts.partition_point(|p| p[0] <= t);
        if i == 0 {
            return pts[0][1] * k;
        }
        if i >= pts.len() {
            return pts[pts.len() - 1][1] * k;
        }
        let (t0, v0) = (pts[i - 1][0], pts[i - 1][1]);
        let (t1, v1) = (pts[i][0], pts[i][1]);
        (v0 + (v1 - v0) * (t - t0) / (t1 - t0)) * k
    }

    /// Sample on the uniform grid `0, dt, …, (n-1)·dt`.
    pub fn sample(&self, dt: f64, n: usize) -> Vec<f64> {
        (0..n).map(|i| self.value_at(i as f64 * dt)).collect()
    }

    /// TH2b arrival-time sampling: exactly zero before `arrival`
    /// (never the outside-interval HOLD value — a load that has
    /// not arrived applies nothing), then the function shifted
    /// by the arrival time, `f(t - arrival)`.
    pub fn sample_with_arrival(&self, dt: f64, n: usize, arrival: f64) -> Vec<f64> {
        (0..n)
            .map(|i| {
                let t = i as f64 * dt;
                if t < arrival {
                    0.0
                } else {
                    self.value_at(t - arrival)
                }
            })
            .collect()
    }

    pub fn t_start(&self) -> f64 {
        self.points.first().map_or(0.0, |p| p[0])
    }

    pub fn t_end(&self) -> f64 {
        self.points.last().map_or(0.0, |p| p[0])
    }

    /// Peak |value| in canonical units and its time.
    pub fn peak(&self) -> (f64, f64) {
        let k = self.unit.to_canonical();
        self.points
            .iter()
            .map(|p| (p[1].abs() * k, p[0]))
            .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
    }

    /// Shortest point spacing (s); `None` for a single point.
    pub fn min_spacing(&self) -> Option<f64> {
        self.points
            .windows(2)
            .map(|w| w[1][0] - w[0][0])
            .fold(None, |a: Option<f64>, d| {
                Some(a.map_or(d, |x: f64| x.min(d)))
            })
    }
}

/// One dynamic nodal load: 6-component amplitude (global axes,
/// N / N·m) × factor × time function.  Several loads may reference
/// different functions (multi-pattern solver entry).
///
/// TH2b: `arrival` (s, time history only — exactly zero before
/// it, function shifted) and `phase_deg` (harmonic only, degrees,
/// ground reference phase 0, positive = load leads).
/// Partial vs Civil NX: native Civil field layout unverified
/// (no sample), plate/solid-node behaviour unvalidated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DynamicNodalLoad {
    pub id: u32,
    pub node: u32,
    /// Time function id (dimensionless).
    pub function: u32,
    #[serde(default = "one")]
    pub factor: f64,
    /// `[Fx, Fy, Fz, Mx, My, Mz]` global axes, N / N·m.
    pub components: [f64; 6],
    #[serde(default = "yes")]
    pub enabled: bool,
    /// TH2b arrival time (s, ≥ 0, default 0): time-history load
    /// is exactly zero before it and the function is shifted by
    /// it; harmonic runs warn that arrival does not participate.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arrival: f64,
    /// TH2b harmonic phase (degrees, default 0): complex load
    /// factor e^{iφ} against the ground reference phase 0;
    /// positive phase = load leads.  Time history ignores it
    /// (the function carries the timing there).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub phase_deg: f64,
}

/// One Time Varying Static Load (TH1b, registry 760, partial):
/// a whole static load case × factor × dimensionless time
/// function.  The function is the **total** load history and the
/// run starts from the zero initial state (TH1 decision 4) — a
/// non-zero ordinate at t = 0 is therefore a sudden application,
/// not a pre-balanced static state; the dialog and the result
/// summary say so.  The pattern is the case's assembled nodal
/// load vector (nodal loads + member-load equivalent nodal loads
/// + plate/solid surface loads + self weight when the case has
/// it on); prescribed displacements / settlements of the case do
/// not enter the pattern (warned at run time).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeVaryingStaticLoad {
    pub id: u32,
    /// Static load case id.
    pub case: u32,
    /// Time function id (dimensionless).
    pub function: u32,
    #[serde(default = "one")]
    pub factor: f64,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// TH2b arrival time (s, ≥ 0, default 0): exactly zero
    /// before it, function shifted; harmonic does not take
    /// time-varying static loads at all (labelled there).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arrival: f64,
}

/// Channel of a Result Function (TH1b displacement class; TH2a
/// force class, registry 762/Force, partial).  Force channels
/// (member / reaction / general link) are recorded **at run
/// time** for the channels defined before the run only: a force
/// channel defined or re-pointed after a run has no series and
/// the UI says to rerun — never recovered on demand from the
/// displacement history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ResultChannel {
    #[default]
    Disp,
    Vel,
    AccelRel,
    AccelAbs,
    BaseShear,
    /// TH2a member end force (local N/Vy/Vz/T/My/Mz at i/j end).
    MemberForce,
    /// TH2a support reaction (global Fx..Mz, dynamic equilibrium).
    Reaction,
    /// TH2a general-link spring force (link local axes).
    GeneralLinkForce,
}

impl ResultChannel {
    pub const ALL: [ResultChannel; 8] = [
        ResultChannel::Disp,
        ResultChannel::Vel,
        ResultChannel::AccelRel,
        ResultChannel::AccelAbs,
        ResultChannel::BaseShear,
        ResultChannel::MemberForce,
        ResultChannel::Reaction,
        ResultChannel::GeneralLinkForce,
    ];

    /// True for the TH2a run-time-recorded force channels.
    pub fn is_force(self) -> bool {
        matches!(
            self,
            ResultChannel::MemberForce | ResultChannel::Reaction | ResultChannel::GeneralLinkForce
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            ResultChannel::Disp => "Displacement (relative)",
            ResultChannel::Vel => "Velocity (relative)",
            ResultChannel::AccelRel => "Acceleration (relative)",
            ResultChannel::AccelAbs => "Acceleration (absolute)",
            ResultChannel::BaseShear => "Base shear",
            ResultChannel::MemberForce => "Member force (recorded at run)",
            ResultChannel::Reaction => "Reaction (recorded at run)",
            ResultChannel::GeneralLinkForce => "General link force (recorded at run)",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            ResultChannel::Disp => "m",
            ResultChannel::Vel => "m/s",
            ResultChannel::AccelRel | ResultChannel::AccelAbs => "m/s²",
            ResultChannel::BaseShear => "N",
            // Force components: N for force rows, N·m for moment
            // rows — see `unit_for_dir`.
            ResultChannel::MemberForce
            | ResultChannel::Reaction
            | ResultChannel::GeneralLinkForce => "N",
        }
    }

    pub fn token(self) -> &'static str {
        match self {
            ResultChannel::Disp => "DISP",
            ResultChannel::Vel => "VEL",
            ResultChannel::AccelRel => "ACCEL-REL",
            ResultChannel::AccelAbs => "ACCEL-ABS",
            ResultChannel::BaseShear => "BASE-SHEAR",
            ResultChannel::MemberForce => "MEMBER-FORCE",
            ResultChannel::Reaction => "REACTION",
            ResultChannel::GeneralLinkForce => "GENERAL-LINK-FORCE",
        }
    }

    pub fn from_token(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "DISP" | "DISPLACEMENT" => Some(ResultChannel::Disp),
            "VEL" | "VELOCITY" => Some(ResultChannel::Vel),
            "ACCEL-REL" | "ACCEL" => Some(ResultChannel::AccelRel),
            "ACCEL-ABS" => Some(ResultChannel::AccelAbs),
            "BASE-SHEAR" | "BASESHEAR" => Some(ResultChannel::BaseShear),
            "MEMBER-FORCE" => Some(ResultChannel::MemberForce),
            "REACTION" => Some(ResultChannel::Reaction),
            "GENERAL-LINK-FORCE" | "GL-FORCE" => Some(ResultChannel::GeneralLinkForce),
            _ => None,
        }
    }

    /// Largest valid direction index: 0..=5 (DX..RZ) for the
    /// nodal channels, 0..=2 (X/Y/Z) for base shear.
    pub fn max_dir(self) -> u8 {
        match self {
            ResultChannel::BaseShear => 2,
            _ => 5,
        }
    }

    /// Unit of component `dir` (moment components are N·m).
    pub fn unit_for_dir(self, dir: u8) -> &'static str {
        if self.is_force() && dir >= 3 {
            "N·m"
        } else {
            self.unit()
        }
    }

    /// Component label: DX..RZ for displacement class, local
    /// N/Vy/Vz/T/My/Mz for member force, Fx..Mz for reaction /
    /// general-link force.
    pub fn comp_label(self, dir: u8) -> &'static str {
        match self {
            ResultChannel::MemberForce => ["N", "Vy", "Vz", "T", "My", "Mz"]
                .get(dir as usize)
                .copied()
                .unwrap_or("?"),
            ResultChannel::Reaction | ResultChannel::GeneralLinkForce => {
                ["Fx", "Fy", "Fz", "Mx", "My", "Mz"]
                    .get(dir as usize)
                    .copied()
                    .unwrap_or("?")
            }
            _ => dir_label(dir),
        }
    }
}

/// Direction label DX..RZ.
pub fn dir_label(dir: u8) -> &'static str {
    ["DX", "DY", "DZ", "RX", "RY", "RZ"]
        .get(dir as usize)
        .copied()
        .unwrap_or("?")
}

/// One named Result Function (TH1b + TH2a force channels,
/// registry 762, partial).  Displacement class: channel × node ×
/// direction, evaluated from stored histories.  Force class
/// (TH2a): member force uses `member` (element id) × `end`
/// (0 = i, 1 = j) × `dir` component; reaction uses `node` ×
/// `dir`; general-link force uses `member` as the general-link
/// id × `dir` (link local axes).  `node` is ignored for base
/// shear / member / link channels (stored 0).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultFunction {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub channel: ResultChannel,
    #[serde(default)]
    pub node: u32,
    #[serde(default)]
    pub dir: u8,
    /// TH2a: element id (member force) or general-link id
    /// (general-link force); 0 for other channels.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub member: u32,
    /// TH2a member end: 0 = i, 1 = j.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub end: u8,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

impl ResultFunction {
    /// Definition fingerprint echoed into the recorded channel at
    /// run time (TH2a pitfall 4): if the current definition's key
    /// differs from the recorded one, the channel was defined or
    /// re-pointed after the run and has no series — rerun.
    pub fn channel_key(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}",
            self.channel.token(),
            self.node,
            self.member,
            self.end,
            self.dir
        )
    }
}

/// One Concurrent Result Group (TH1b, registry 763, partial):
/// at the governing result function's peak instant, every member
/// function is read at that same instant (concurrent values,
/// never a splice of individual peaks).  Distinct from the
/// moving-load concurrent groups (X2) — different domain, the
/// registry notes say so.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcurrentResultGroup {
    pub id: u32,
    pub name: String,
    /// Governing result-function id (must be in `members`).
    pub governing: u32,
    pub members: Vec<u32>,
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

/// Time-function library + dynamic nodal loads (TH1a) + time
/// varying static loads / result functions / concurrent result
/// groups (TH1b).  One block so project save, MGT carrying,
/// merge and revision bumping cover every class together — no
/// class can be silently dropped by forgetting a second field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DynamicLoadData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub functions: Vec<TimeFunction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<DynamicNodalLoad>,
    /// TH1b Time Varying Static Loads (760).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_varying: Vec<TimeVaryingStaticLoad>,
    /// TH1b Result Functions (762).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub result_functions: Vec<ResultFunction>,
    /// TH1b Concurrent Result Groups (763).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub concurrent_groups: Vec<ConcurrentResultGroup>,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_function_id: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_load_id: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_time_varying_id: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_result_function_id: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_concurrent_group_id: u32,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl Default for DynamicLoadData {
    fn default() -> Self {
        Self {
            functions: Vec::new(),
            loads: Vec::new(),
            time_varying: Vec::new(),
            result_functions: Vec::new(),
            concurrent_groups: Vec::new(),
            next_function_id: 1,
            next_load_id: 1,
            next_time_varying_id: 1,
            next_result_function_id: 1,
            next_concurrent_group_id: 1,
        }
    }
}

impl DynamicLoadData {
    pub fn is_default(&self) -> bool {
        // Keep the block serialized once ids were allocated, so a
        // delete-all + save/reload does not reuse ids.
        self.functions.is_empty()
            && self.loads.is_empty()
            && self.time_varying.is_empty()
            && self.result_functions.is_empty()
            && self.concurrent_groups.is_empty()
            && self.next_function_id <= 1
            && self.next_load_id <= 1
            && self.next_time_varying_id <= 1
            && self.next_result_function_id <= 1
            && self.next_concurrent_group_id <= 1
    }

    pub fn function(&self, id: u32) -> Option<&TimeFunction> {
        self.functions.iter().find(|f| f.id == id)
    }

    pub fn function_by_name(&self, name: &str) -> Option<&TimeFunction> {
        self.functions.iter().find(|f| f.name == name)
    }

    pub fn load(&self, id: u32) -> Option<&DynamicNodalLoad> {
        self.loads.iter().find(|l| l.id == id)
    }

    pub fn time_varying_load(&self, id: u32) -> Option<&TimeVaryingStaticLoad> {
        self.time_varying.iter().find(|l| l.id == id)
    }

    pub fn result_function(&self, id: u32) -> Option<&ResultFunction> {
        self.result_functions.iter().find(|f| f.id == id)
    }

    pub fn result_function_by_name(&self, name: &str) -> Option<&ResultFunction> {
        self.result_functions.iter().find(|f| f.name == name)
    }

    pub fn concurrent_group(&self, id: u32) -> Option<&ConcurrentResultGroup> {
        self.concurrent_groups.iter().find(|g| g.id == id)
    }

    /// Number of loads referencing a function (dynamic nodal +
    /// time varying static; TH1b).
    pub fn function_refs(&self, id: u32) -> usize {
        self.loads.iter().filter(|l| l.function == id).count()
            + self
                .time_varying
                .iter()
                .filter(|l| l.function == id)
                .count()
    }

    /// Number of concurrent groups referencing a result function.
    pub fn result_function_refs(&self, id: u32) -> usize {
        self.concurrent_groups
            .iter()
            .filter(|g| g.members.contains(&id))
            .count()
    }

    pub fn alloc_function_id(&mut self) -> u32 {
        let id = self
            .next_function_id
            .max(self.functions.iter().map(|f| f.id + 1).max().unwrap_or(1));
        self.next_function_id = id + 1;
        id
    }

    pub fn alloc_load_id(&mut self) -> u32 {
        let id = self
            .next_load_id
            .max(self.loads.iter().map(|l| l.id + 1).max().unwrap_or(1));
        self.next_load_id = id + 1;
        id
    }

    pub fn alloc_time_varying_id(&mut self) -> u32 {
        let id = self.next_time_varying_id.max(
            self.time_varying
                .iter()
                .map(|l| l.id + 1)
                .max()
                .unwrap_or(1),
        );
        self.next_time_varying_id = id + 1;
        id
    }

    pub fn alloc_result_function_id(&mut self) -> u32 {
        let id = self.next_result_function_id.max(
            self.result_functions
                .iter()
                .map(|f| f.id + 1)
                .max()
                .unwrap_or(1),
        );
        self.next_result_function_id = id + 1;
        id
    }

    pub fn alloc_concurrent_group_id(&mut self) -> u32 {
        let id = self.next_concurrent_group_id.max(
            self.concurrent_groups
                .iter()
                .map(|g| g.id + 1)
                .max()
                .unwrap_or(1),
        );
        self.next_concurrent_group_id = id + 1;
        id
    }

    /// Enabled loads in definition order.
    pub fn enabled_loads(&self) -> impl Iterator<Item = &DynamicNodalLoad> {
        self.loads.iter().filter(|l| l.enabled)
    }

    /// Enabled time varying static loads in definition order.
    pub fn enabled_time_varying(&self) -> impl Iterator<Item = &TimeVaryingStaticLoad> {
        self.time_varying.iter().filter(|l| l.enabled)
    }

    /// Validate references and values against the node / load
    /// case id sets.
    pub fn validate(
        &self,
        nodes: &[u32],
        cases: &[u32],
        members: &[u32],
        general_links: &[u32],
    ) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for f in &self.functions {
            f.validate()?;
            if !seen.insert(f.id) {
                return Err(trf!(
                    "time function id {} is duplicated",
                    "时间函数 id {} 重复",
                    f.id
                ));
            }
            if self.functions.iter().filter(|g| g.name == f.name).count() > 1 {
                return Err(trf!(
                    "time function name '{}' is duplicated",
                    "时间函数名“{}”重复",
                    f.name
                ));
            }
        }
        let mut seen = std::collections::HashSet::new();
        for l in &self.loads {
            if !seen.insert(l.id) {
                return Err(trf!(
                    "dynamic nodal load id {} is duplicated",
                    "动力节点荷载 id {} 重复",
                    l.id
                ));
            }
            if !nodes.contains(&l.node) {
                return Err(trf!(
                    "dynamic nodal load #{}: node {} does not exist",
                    "动力节点荷载 #{}：节点 {} 不存在",
                    l.id,
                    l.node
                ));
            }
            let Some(f) = self.function(l.function) else {
                return Err(trf!(
                    "dynamic nodal load #{}: time function #{} does not exist",
                    "动力节点荷载 #{}：时间函数 #{} 不存在",
                    l.id,
                    l.function
                ));
            };
            if f.unit.is_acceleration() {
                return Err(trf!(
                    "dynamic nodal load #{}: function '{}' is a ground-acceleration function; dynamic loads need a dimensionless scale function (amplitude would be counted twice)",
                    "动力节点荷载 #{}：函数“{}”是地面加速度函数；动力荷载需要无量纲比例函数（否则幅值会被重复计量）",
                    l.id,
                    f.name
                ));
            }
            if !l.factor.is_finite() || l.components.iter().any(|v| !v.is_finite()) {
                return Err(trf!(
                    "dynamic nodal load #{}: factor and components must be finite",
                    "动力节点荷载 #{}：系数与分量必须为有限值",
                    l.id
                ));
            }
            if !l.arrival.is_finite() || l.arrival < 0.0 || !l.phase_deg.is_finite() {
                return Err(trf!(
                    "dynamic nodal load #{}: arrival time must be finite and ≥ 0 and phase finite (degrees)",
                    "动力节点荷载 #{}：到达时间必须为有限且 ≥ 0，相位必须为有限值（度）",
                    l.id
                ));
            }
        }
        // TH1b Time Varying Static Loads.
        let mut seen = std::collections::HashSet::new();
        for l in &self.time_varying {
            if !seen.insert(l.id) {
                return Err(trf!(
                    "time varying static load id {} is duplicated",
                    "时变静力荷载 id {} 重复",
                    l.id
                ));
            }
            if !cases.contains(&l.case) {
                return Err(trf!(
                    "time varying static load #{}: load case #{} does not exist",
                    "时变静力荷载 #{}：荷载工况 #{} 不存在",
                    l.id,
                    l.case
                ));
            }
            let Some(f) = self.function(l.function) else {
                return Err(trf!(
                    "time varying static load #{}: time function #{} does not exist",
                    "时变静力荷载 #{}：时间函数 #{} 不存在",
                    l.id,
                    l.function
                ));
            };
            if f.unit.is_acceleration() {
                return Err(trf!(
                    "time varying static load #{}: function '{}' is a ground-acceleration function; time varying static loads need a dimensionless scale function (amplitude would be counted twice)",
                    "时变静力荷载 #{}：函数“{}”是地面加速度函数；时变静力荷载需要无量纲比例函数（否则幅值会被重复计量）",
                    l.id,
                    f.name
                ));
            }
            if !l.factor.is_finite() {
                return Err(trf!(
                    "time varying static load #{}: factor must be finite",
                    "时变静力荷载 #{}：系数必须为有限值",
                    l.id
                ));
            }
            if !l.arrival.is_finite() || l.arrival < 0.0 {
                return Err(trf!(
                    "time varying static load #{}: arrival time must be finite and ≥ 0",
                    "时变静力荷载 #{}：到达时间必须为有限且 ≥ 0",
                    l.id
                ));
            }
        }
        // TH1b Result Functions.
        let mut seen = std::collections::HashSet::new();
        for f in &self.result_functions {
            if !seen.insert(f.id) {
                return Err(trf!(
                    "result function id {} is duplicated",
                    "结果函数 id {} 重复",
                    f.id
                ));
            }
            if f.name.trim().is_empty() {
                return Err(trf!(
                    "result function #{}: name must not be empty",
                    "结果函数 #{}：名称不能为空",
                    f.id
                ));
            }
            if self
                .result_functions
                .iter()
                .filter(|g| g.name == f.name)
                .count()
                > 1
            {
                return Err(trf!(
                    "result function name '{}' is duplicated",
                    "结果函数名“{}”重复",
                    f.name
                ));
            }
            if f.dir > f.channel.max_dir() {
                return Err(trf!(
                    "result function '{}': direction {} is invalid for {} (0..={})",
                    "结果函数“{}”：方向 {} 对 {} 无效（0..={}）",
                    f.name,
                    f.dir,
                    f.channel.token(),
                    f.channel.max_dir()
                ));
            }
            match f.channel {
                ResultChannel::MemberForce => {
                    if f.end > 1 {
                        return Err(trf!(
                            "result function '{}': member end {} is invalid (0 = i, 1 = j)",
                            "结果函数“{}”：构件端 {} 无效（0 = i 端，1 = j 端）",
                            f.name,
                            f.end
                        ));
                    }
                    if !members.contains(&f.member) {
                        return Err(trf!(
                            "result function '{}': element {} does not exist",
                            "结果函数“{}”：单元 {} 不存在",
                            f.name,
                            f.member
                        ));
                    }
                }
                ResultChannel::GeneralLinkForce => {
                    if !general_links.contains(&f.member) {
                        return Err(trf!(
                            "result function '{}': general link {} does not exist",
                            "结果函数“{}”：一般连接 {} 不存在",
                            f.name,
                            f.member
                        ));
                    }
                }
                ResultChannel::BaseShear => {}
                _ => {
                    if !nodes.contains(&f.node) {
                        return Err(trf!(
                            "result function '{}': node {} does not exist",
                            "结果函数“{}”：节点 {} 不存在",
                            f.name,
                            f.node
                        ));
                    }
                }
            }
        }
        // TH1b Concurrent Result Groups.
        let mut seen = std::collections::HashSet::new();
        for g in &self.concurrent_groups {
            if !seen.insert(g.id) {
                return Err(trf!(
                    "concurrent result group id {} is duplicated",
                    "并发结果组 id {} 重复",
                    g.id
                ));
            }
            if g.name.trim().is_empty() {
                return Err(trf!(
                    "concurrent result group #{}: name must not be empty",
                    "并发结果组 #{}：名称不能为空",
                    g.id
                ));
            }
            if self
                .concurrent_groups
                .iter()
                .filter(|h| h.name == g.name)
                .count()
                > 1
            {
                return Err(trf!(
                    "concurrent result group name '{}' is duplicated",
                    "并发结果组名“{}”重复",
                    g.name
                ));
            }
            if g.members.is_empty() {
                return Err(trf!(
                    "concurrent result group '{}': at least one member result function is required",
                    "并发结果组“{}”：至少需要一个成员结果函数",
                    g.name
                ));
            }
            let mut member_seen = std::collections::HashSet::new();
            for m in &g.members {
                if !member_seen.insert(*m) {
                    return Err(trf!(
                        "concurrent result group '{}': member #{} is duplicated",
                        "并发结果组“{}”：成员 #{} 重复",
                        g.name,
                        m
                    ));
                }
                if self.result_function(*m).is_none() {
                    return Err(trf!(
                        "concurrent result group '{}': result function #{} does not exist",
                        "并发结果组“{}”：结果函数 #{} 不存在",
                        g.name,
                        m
                    ));
                }
            }
            if !g.members.contains(&g.governing) {
                return Err(trf!(
                    "concurrent result group '{}': governing result function #{} must be a member",
                    "并发结果组“{}”：主控结果函数 #{} 必须是成员之一",
                    g.name,
                    g.governing
                ));
            }
        }
        Ok(())
    }

    /// Drop loads / result functions on a deleted node
    /// (node-deletion upkeep); concurrent groups lose the member
    /// and are dropped when their governing function goes or no
    /// member remains.
    pub fn remove_node(&mut self, n: u32) {
        self.loads.retain(|l| l.node != n);
        let gone: Vec<u32> = self
            .result_functions
            .iter()
            .filter(|f| {
                !matches!(
                    f.channel,
                    ResultChannel::BaseShear
                        | ResultChannel::MemberForce
                        | ResultChannel::GeneralLinkForce
                ) && f.node == n
            })
            .map(|f| f.id)
            .collect();
        if !gone.is_empty() {
            self.result_functions.retain(|f| !gone.contains(&f.id));
            for g in &mut self.concurrent_groups {
                g.members.retain(|m| !gone.contains(m));
            }
            self.concurrent_groups
                .retain(|g| !gone.contains(&g.governing) && !g.members.is_empty());
        }
    }

    fn drop_result_functions(&mut self, gone: Vec<u32>) {
        if gone.is_empty() {
            return;
        }
        self.result_functions.retain(|f| !gone.contains(&f.id));
        for g in &mut self.concurrent_groups {
            g.members.retain(|m| !gone.contains(m));
        }
        self.concurrent_groups
            .retain(|g| !gone.contains(&g.governing) && !g.members.is_empty());
    }

    /// Drop member-force result functions of a deleted element
    /// (TH2a element-deletion upkeep, registered in id_refs).
    pub fn remove_member(&mut self, m: u32) {
        let gone: Vec<u32> = self
            .result_functions
            .iter()
            .filter(|f| f.channel == ResultChannel::MemberForce && f.member == m)
            .map(|f| f.id)
            .collect();
        self.drop_result_functions(gone);
    }

    /// Drop general-link-force result functions of a deleted
    /// general link (TH2a).
    pub fn remove_general_link(&mut self, id: u32) {
        let gone: Vec<u32> = self
            .result_functions
            .iter()
            .filter(|f| f.channel == ResultChannel::GeneralLinkForce && f.member == id)
            .map(|f| f.id)
            .collect();
        self.drop_result_functions(gone);
    }

    /// Drop time varying static loads of a deleted load case
    /// (case-deletion upkeep).
    pub fn remove_case(&mut self, case: u32) {
        self.time_varying.retain(|l| l.case != case);
    }
}

/// One result function evaluated on a time-history run (TH1b).
#[derive(Debug, Clone, PartialEq)]
pub struct ResultFunctionValue {
    pub id: u32,
    pub name: String,
    pub channel: ResultChannel,
    pub node: u32,
    pub dir: u8,
    /// TH2a element / general-link id (0 for nodal channels).
    pub member: u32,
    /// TH2a member end 0 = i, 1 = j.
    pub end: u8,
    /// TH2a: set when a force channel was not recorded in this
    /// run (defined/re-pointed after the run, or unrecoverable);
    /// `series` is then empty — explicit, never fabricated.
    pub unavailable: Option<String>,
    /// Full sampled series (same length as `times`).
    pub series: Vec<f64>,
    /// Signed value at the largest-|value| sample.
    pub peak: f64,
    pub peak_time: f64,
    pub peak_index: usize,
    pub min: f64,
    pub max: f64,
}

/// Extract one result function's series from stored histories.
/// `node_index` maps a node id to its history row index.
/// Rotational directions read the stored rotational DOFs;
/// absolute acceleration adds the ground component only for
/// translational directions (ground rotation is not stored —
/// for RX..RZ absolute = relative, labelled in the dialog).
pub fn result_function_series(
    f: &ResultFunction,
    hist: &crate::signal::ThHistories<'_>,
    node_index: &dyn Fn(u32) -> Option<usize>,
) -> Result<Vec<f64>, String> {
    use crate::signal::ThChannel;
    let n = hist.times.len();
    if f.channel.is_force() {
        // TH2a pitfall 4: only the series recorded during the run
        // for this exact definition; anything else is an explicit
        // rerun hint, never on-demand recovery.
        let recorded = hist
            .force_channels
            .iter()
            .find(|r| r.id == f.id && r.key == f.channel_key());
        return match recorded {
            Some(r) if r.unavailable.is_none() => {
                let mut out = r.series.clone();
                out.resize(n, 0.0);
                Ok(out)
            }
            Some(r) => Err(trf!(
                "result function '{}': {}",
                "结果函数“{}”：{}",
                f.name,
                r.unavailable.clone().unwrap_or_default()
            )),
            None => Err(trf!(
                "result function '{}': this force channel was not recorded in the last run (defined or re-pointed after the run) — rerun the time history to record it",
                "结果函数“{}”：该内力通道未在上次运行中记录（运行后新增或改指）——请重新运行该时程以记录",
                f.name
            )),
        };
    }
    if f.channel == ResultChannel::BaseShear {
        return Ok(hist
            .base_shear
            .iter()
            .map(|b| b[(f.dir.min(2)) as usize])
            .collect());
    }
    let idx = node_index(f.node).ok_or_else(|| {
        trf!(
            "result function '{}': node {} does not exist",
            "结果函数“{}”：节点 {} 不存在",
            f.name,
            f.node
        )
    })?;
    if f.dir <= 2 {
        let ch = match f.channel {
            ResultChannel::Disp => ThChannel::Disp,
            ResultChannel::Vel => ThChannel::Vel,
            ResultChannel::AccelRel => ThChannel::AccelRel,
            ResultChannel::AccelAbs => ThChannel::AccelAbs,
            _ => unreachable!(),
        };
        return Ok(hist.channel(ch, idx, f.dir as usize));
    }
    let dof = 6 * idx + f.dir as usize;
    let rows: &[Vec<f64>] = match f.channel {
        ResultChannel::Disp => hist.disp,
        ResultChannel::Vel => hist.vel,
        _ => hist.accel,
    };
    let mut out: Vec<f64> = rows
        .iter()
        .map(|r| r.get(dof).copied().unwrap_or(0.0))
        .collect();
    out.resize(n, 0.0);
    Ok(out)
}

/// Evaluate every result function (peak = largest |value| sample,
/// first such sample on ties).
pub fn evaluate_result_functions(
    data: &DynamicLoadData,
    hist: &crate::signal::ThHistories<'_>,
    node_index: &dyn Fn(u32) -> Option<usize>,
) -> Result<Vec<ResultFunctionValue>, String> {
    let mut out = Vec::new();
    for f in &data.result_functions {
        let (series, unavailable) = match result_function_series(f, hist, node_index) {
            Ok(series) => (series, None),
            Err(e) if f.channel.is_force() => (Vec::new(), Some(e)),
            Err(e) => return Err(e),
        };
        let (mut peak, mut peak_index) = (0.0f64, 0usize);
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for (i, v) in series.iter().enumerate() {
            if v.abs() > peak.abs() {
                peak = *v;
                peak_index = i;
            }
            min = min.min(*v);
            max = max.max(*v);
        }
        if series.is_empty() {
            min = 0.0;
            max = 0.0;
        }
        out.push(ResultFunctionValue {
            id: f.id,
            name: f.name.clone(),
            channel: f.channel,
            node: f.node,
            dir: f.dir,
            member: f.member,
            end: f.end,
            unavailable,
            peak,
            peak_time: hist.times.get(peak_index).copied().unwrap_or(0.0),
            peak_index,
            min,
            max,
            series,
        });
    }
    Ok(out)
}

/// One concurrent-group row: a member's value at the governing
/// peak instant next to its own peak (TH1b, registry 763).
#[derive(Debug, Clone, PartialEq)]
pub struct ConcurrentRow {
    pub group_id: u32,
    pub group_name: String,
    pub governing_id: u32,
    pub governing_name: String,
    pub peak_time: f64,
    pub peak_index: usize,
    pub member_id: u32,
    pub member_name: String,
    pub channel: ResultChannel,
    pub node: u32,
    pub dir: u8,
    /// TH2a element / general-link id of the member function.
    pub member: u32,
    pub end: u8,
    /// TH2a unavailable note (force channel not recorded).
    pub unavailable: Option<String>,
    /// Member value at the governing peak instant.
    pub concurrent: f64,
    /// Member's own peak (signed, largest |value|).
    pub own_peak: f64,
    pub own_peak_time: f64,
}

/// Concurrent values for every group: all members read at the
/// governing function's peak sample — one instant, never a
/// splice of individual peaks.
pub fn evaluate_concurrent_groups(
    data: &DynamicLoadData,
    values: &[ResultFunctionValue],
) -> Vec<ConcurrentRow> {
    let mut out = Vec::new();
    for g in &data.concurrent_groups {
        let Some(gov) = values.iter().find(|v| v.id == g.governing) else {
            continue;
        };
        for m in &g.members {
            let Some(v) = values.iter().find(|v| v.id == *m) else {
                continue;
            };
            out.push(ConcurrentRow {
                group_id: g.id,
                group_name: g.name.clone(),
                governing_id: gov.id,
                governing_name: gov.name.clone(),
                peak_time: gov.peak_time,
                peak_index: gov.peak_index,
                member_id: v.id,
                member_name: v.name.clone(),
                channel: v.channel,
                node: v.node,
                dir: v.dir,
                member: v.member,
                end: v.end,
                unavailable: v.unavailable.clone(),
                concurrent: v.series.get(gov.peak_index).copied().unwrap_or(0.0),
                own_peak: v.peak,
                own_peak_time: v.peak_time,
            });
        }
    }
    out
}

fn csv_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c == ',' || c == '\n' || c == '\r' {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// Result-functions CSV (TH1b): comment header with the run
/// summary + partial caliber, peak table, concurrent table,
/// then the wide time series (t + one column per function).
pub fn result_functions_csv(
    data: &DynamicLoadData,
    hist: &crate::signal::ThHistories<'_>,
    node_index: &dyn Fn(u32) -> Option<usize>,
    summary: &str,
) -> Result<String, String> {
    let values = evaluate_result_functions(data, hist, node_index)?;
    let concurrent = evaluate_concurrent_groups(data, &values);
    let mut out = String::new();
    out.push_str("# Result Functions / Concurrent Result Groups (TH1b + TH2a, partial)\n");
    out.push_str(
        "# force channels (MEMBER-FORCE local N/Vy/Vz/T/My/Mz at i/j end; REACTION global Fx..Mz, dynamic-equilibrium R = K*u + C*v + M*a_abs - f_ext, sum of translational reactions reconciles with base shear minus applied-force resultant plus damping term; GENERAL-LINK-FORCE link-local) are recorded at run time for channels defined before the run only; unavailable rows say why and carry no fabricated series\n",
    );
    if !summary.is_empty() {
        for line in summary.lines() {
            out.push_str(&format!("# {line}\n"));
        }
    }
    out.push_str("# peaks: name, channel, node, member/link, end, comp, unit, peak, peak_time_s, min, max, unavailable\n");
    for v in &values {
        out.push_str(&format!(
            "# {}, {}, {}, {}, {}, {}, {}, {:.10e}, {:.6}, {:.10e}, {:.10e}, {}\n",
            csv_name(&v.name),
            v.channel.token(),
            v.node,
            v.member,
            v.end,
            v.channel.comp_label(v.dir),
            v.channel.unit_for_dir(v.dir),
            v.peak,
            v.peak_time,
            v.min,
            v.max,
            v.unavailable.as_deref().unwrap_or("")
        ));
    }
    out.push_str(
        "# concurrent (same instant as governing peak): group, governing, peak_time_s, member, channel, node, member/link, end, comp, unit, concurrent, own_peak, own_peak_time_s, unavailable\n",
    );
    for r in &concurrent {
        out.push_str(&format!(
            "# {}, {}, {:.6}, {}, {}, {}, {}, {}, {}, {}, {:.10e}, {:.10e}, {:.6}, {}\n",
            csv_name(&r.group_name),
            csv_name(&r.governing_name),
            r.peak_time,
            csv_name(&r.member_name),
            r.channel.token(),
            r.node,
            r.member,
            r.end,
            r.channel.comp_label(r.dir),
            r.channel.unit_for_dir(r.dir),
            r.concurrent,
            r.own_peak,
            r.own_peak_time,
            r.unavailable.as_deref().unwrap_or("")
        ));
    }
    let mut header = vec!["t_s".to_string()];
    for v in &values {
        header.push(format!(
            "{} [{} {} {}]",
            csv_name(&v.name),
            v.channel.token(),
            v.channel.comp_label(v.dir),
            v.channel.unit_for_dir(v.dir)
        ));
    }
    out.push_str(&header.join(","));
    out.push('\n');
    for (i, t) in hist.times.iter().enumerate() {
        let mut row = vec![format!("{t:.6}")];
        for v in &values {
            row.push(format!("{:.10e}", v.series.get(i).copied().unwrap_or(0.0)));
        }
        out.push_str(&row.join(","));
        out.push('\n');
    }
    Ok(out)
}

/// Parse the point-list text used by the function dialog:
/// one `t, value` (or whitespace separated) pair per line,
/// `#` comments and blank lines ignored.  Errors name the line;
/// ordering is validated by [`TimeFunction::validate`], never
/// silently sorted.
pub fn parse_points_text(text: &str) -> Result<Vec<[f64; 2]>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line
            .split(|c: char| c == ',' || c == '，' || c.is_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() != 2 {
            return Err(trf!(
                "line {}: expected 't, value', got '{}'",
                "第 {} 行：应为“t, value”，实际为“{}”",
                i + 1,
                line
            ));
        }
        let t: f64 = parts[0].parse().map_err(|_| {
            trf!(
                "line {}: '{}' is not a number",
                "第 {} 行：“{}”不是数字",
                i + 1,
                parts[0]
            )
        })?;
        let v: f64 = parts[1].parse().map_err(|_| {
            trf!(
                "line {}: '{}' is not a number",
                "第 {} 行：“{}”不是数字",
                i + 1,
                parts[1]
            )
        })?;
        out.push([t, v]);
    }
    Ok(out)
}

/// Format points for the dialog text area.
pub fn points_text(points: &[[f64; 2]]) -> String {
    points
        .iter()
        .map(|p| format!("{}, {}", fmt_num(p[0]), fmt_num(p[1])))
        .collect::<Vec<_>>()
        .join("\n")
}

fn fmt_num(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{v:.1}")
    } else {
        format!("{v:.10}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn func(outside: OutsideInterval, unit: TimeFunctionUnit) -> TimeFunction {
        TimeFunction {
            id: 1,
            name: "F1".into(),
            unit,
            outside,
            points: vec![[0.5, 0.0], [1.0, 2.0], [2.0, -1.0]],
            source: String::new(),
        }
    }

    /// TH1a benchmark: outside-interval zero vs hold, both tails,
    /// plus linear interpolation inside.
    #[test]
    fn outside_interval_zero_vs_hold() {
        let z = func(OutsideInterval::Zero, TimeFunctionUnit::Dimensionless);
        let h = func(OutsideInterval::Hold, TimeFunctionUnit::Dimensionless);
        assert_eq!(z.value_at(0.0), 0.0);
        assert_eq!(h.value_at(0.0), 0.0); // first ordinate is 0
        assert_eq!(z.value_at(3.0), 0.0);
        assert_eq!(h.value_at(3.0), -1.0); // held last ordinate
        assert_eq!(z.value_at(0.75), 1.0);
        assert_eq!(z.value_at(1.5), 0.5);
        assert_eq!(z.value_at(2.0), -1.0);
        // Non-zero first ordinate: hold reaches back before t_start.
        let mut h2 = h.clone();
        h2.points[0][1] = 4.0;
        assert_eq!(h2.value_at(0.0), 4.0);
        let mut z2 = z.clone();
        z2.points[0][1] = 4.0;
        assert_eq!(z2.value_at(0.0), 0.0);
        // Sampling honours the tail choice.
        assert_eq!(z.sample(1.0, 4), vec![0.0, 2.0, -1.0, 0.0]);
        assert_eq!(h.sample(1.0, 4), vec![0.0, 2.0, -1.0, -1.0]);
    }

    #[test]
    fn unit_conversion_and_validation() {
        let g = func(OutsideInterval::Zero, TimeFunctionUnit::G);
        assert!((g.value_at(1.0) - 2.0 * GRAVITY).abs() < 1e-12);
        assert!((g.peak().0 - 2.0 * GRAVITY).abs() < 1e-12);
        assert_eq!(g.min_spacing(), Some(0.5));
        // Duplicate / decreasing / negative times are hard errors.
        for pts in [
            vec![[0.0, 0.0], [0.0, 1.0]],
            vec![[1.0, 0.0], [0.5, 1.0]],
            vec![[-0.1, 0.0], [1.0, 1.0]],
            vec![],
            vec![[0.0, f64::NAN]],
        ] {
            let mut f = g.clone();
            f.points = pts;
            assert!(f.validate().is_err(), "points {:?}", f.points);
        }
        // Non-uniform spacing is accepted.
        let mut f = g.clone();
        f.points = vec![[0.0, 0.0], [0.1, 1.0], [0.35, 0.0], [1.0, -1.0]];
        assert!(f.validate().is_ok());
    }

    #[test]
    fn dynamic_data_validation() {
        let mut d = DynamicLoadData::default();
        let fid = d.alloc_function_id();
        d.functions.push(TimeFunction {
            id: fid,
            name: "Ramp".into(),
            unit: TimeFunctionUnit::Dimensionless,
            outside: OutsideInterval::Zero,
            points: vec![[0.0, 0.0], [1.0, 1.0]],
            source: String::new(),
        });
        let lid = d.alloc_load_id();
        d.loads.push(DynamicNodalLoad {
            id: lid,
            node: 7,
            function: fid,
            factor: 1.0,
            components: [1000.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            enabled: true,
            arrival: 0.0,
            phase_deg: 0.0,
        });
        assert!(d.validate(&[7], &[0], &[], &[]).is_ok());
        assert!(d.validate(&[8], &[0], &[], &[]).is_err(), "missing node");
        // Acceleration function on a dynamic load: rejected.
        d.functions[0].unit = TimeFunctionUnit::G;
        assert!(d.validate(&[7], &[0], &[], &[]).is_err());
        d.functions[0].unit = TimeFunctionUnit::Dimensionless;
        d.loads[0].function = 99;
        assert!(
            d.validate(&[7], &[0], &[], &[]).is_err(),
            "missing function"
        );
        // Node deletion drops its loads.
        d.loads[0].function = fid;
        d.remove_node(7);
        assert!(d.loads.is_empty());
        assert!(!d.is_default(), "function remains");
    }

    fn th1b_data() -> DynamicLoadData {
        let mut d = DynamicLoadData::default();
        let fid = d.alloc_function_id();
        d.functions.push(TimeFunction {
            id: fid,
            name: "Ramp".into(),
            unit: TimeFunctionUnit::Dimensionless,
            outside: OutsideInterval::Hold,
            points: vec![[0.0, 0.0], [1.0, 1.0]],
            source: String::new(),
        });
        let tv = d.alloc_time_varying_id();
        d.time_varying.push(TimeVaryingStaticLoad {
            id: tv,
            case: 3,
            function: fid,
            factor: 2.0,
            enabled: true,
            arrival: 0.0,
        });
        for (name, channel, node, dir) in [
            ("Ux7", ResultChannel::Disp, 7, 0),
            ("Vx7", ResultChannel::Vel, 7, 0),
            ("AxAbs7", ResultChannel::AccelAbs, 7, 0),
            ("Rz7", ResultChannel::Disp, 7, 5),
            ("VxBase", ResultChannel::BaseShear, 0, 0),
        ] {
            let id = d.alloc_result_function_id();
            d.result_functions.push(ResultFunction {
                id,
                name: name.into(),
                channel,
                node,
                dir,
                member: 0,
                end: 0,
            });
        }
        let gid = d.alloc_concurrent_group_id();
        d.concurrent_groups.push(ConcurrentResultGroup {
            id: gid,
            name: "G1".into(),
            governing: 1,
            members: vec![1, 2, 5],
        });
        d
    }

    #[test]
    fn th1b_validation_and_upkeep() {
        let mut d = th1b_data();
        assert!(d.validate(&[7], &[3], &[], &[]).is_ok());
        assert!(d.validate(&[7], &[4], &[], &[]).is_err(), "missing case");
        assert!(
            d.validate(&[8], &[3], &[], &[]).is_err(),
            "missing result node"
        );
        // Acceleration function on a time varying load: rejected.
        d.functions[0].unit = TimeFunctionUnit::G;
        assert!(d.validate(&[7], &[3], &[], &[]).is_err());
        d.functions[0].unit = TimeFunctionUnit::Dimensionless;
        // Base-shear direction beyond Z, governing not a member,
        // duplicate member: all hard errors.
        d.result_functions[4].dir = 3;
        assert!(d.validate(&[7], &[3], &[], &[]).is_err());
        d.result_functions[4].dir = 0;
        d.concurrent_groups[0].governing = 3;
        assert!(d.validate(&[7], &[3], &[], &[]).is_err());
        d.concurrent_groups[0].governing = 1;
        d.concurrent_groups[0].members.push(2);
        assert!(d.validate(&[7], &[3], &[], &[]).is_err());
        d.concurrent_groups[0].members.pop();
        assert_eq!(d.function_refs(1), 1, "time varying ref counted");
        assert_eq!(d.result_function_refs(2), 1);
        // Case deletion drops the time varying load only.
        d.remove_case(3);
        assert!(d.time_varying.is_empty());
        assert_eq!(d.result_functions.len(), 5);
        // Node deletion drops nodal result functions and the group
        // whose governing went; base shear survives.
        d.remove_node(7);
        assert_eq!(d.result_functions.len(), 1);
        assert_eq!(d.result_functions[0].channel, ResultChannel::BaseShear);
        assert!(d.concurrent_groups.is_empty());
    }

    /// TH1b benchmark: channel extraction against a hand-built
    /// history (disp/vel/abs-accel/rotation/base-shear) and the
    /// concurrent group read at the governing peak instant.
    #[test]
    fn result_function_channels_and_concurrent() {
        let d = th1b_data();
        let times = vec![0.0, 0.5, 1.0, 1.5];
        // One node (index 0), 6 DOFs: Ux peaks at t=1.0 (-3),
        // Rz is a separate ramp.
        let disp = vec![
            vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            vec![1.0, 0.0, 0.0, 0.0, 0.0, 0.1],
            vec![-3.0, 0.0, 0.0, 0.0, 0.0, 0.2],
            vec![2.0, 0.0, 0.0, 0.0, 0.0, 0.3],
        ];
        let vel = vec![
            vec![5.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            vec![-1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            vec![0.25, 0.0, 0.0, 0.0, 0.0, 0.0],
            vec![-4.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ];
        let accel = vec![
            vec![1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            vec![2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            vec![3.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            vec![4.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ];
        let ground = vec![
            [0.5, 0.0, 0.0],
            [0.5, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ];
        let shear = vec![
            [10.0, 0.0, 0.0],
            [20.0, 0.0, 0.0],
            [-30.0, 0.0, 0.0],
            [40.0, 0.0, 0.0],
        ];
        let hist = crate::signal::ThHistories {
            times: &times,
            disp: &disp,
            vel: &vel,
            accel: &accel,
            ground_accel: &ground,
            base_shear: &shear,
            force_channels: &[],
        };
        let node_index = |id: u32| (id == 7).then_some(0);
        let values = evaluate_result_functions(&d, &hist, &node_index).unwrap();
        assert_eq!(values[0].series, vec![0.0, 1.0, -3.0, 2.0]);
        assert_eq!((values[0].peak, values[0].peak_time), (-3.0, 1.0));
        assert_eq!((values[0].min, values[0].max), (-3.0, 2.0));
        // Absolute accel = relative + ground (X).
        assert_eq!(values[2].series, vec![1.5, 2.5, 2.0, 4.0]);
        // Rotational displacement reads the RZ DOF.
        assert_eq!(values[3].series, vec![0.0, 0.1, 0.2, 0.3]);
        assert_eq!(values[4].series, vec![10.0, 20.0, -30.0, 40.0]);
        // Concurrent: governing Ux7 peaks at index 2 (t=1.0);
        // Vx7 concurrent = 0.25 (not its own peak 5.0 at t=0),
        // base shear concurrent = -30 (not 40).
        let rows = evaluate_concurrent_groups(&d, &values);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.peak_time == 1.0 && r.peak_index == 2));
        assert_eq!(rows[0].concurrent, -3.0);
        assert_eq!((rows[1].concurrent, rows[1].own_peak), (0.25, 5.0));
        assert_eq!((rows[2].concurrent, rows[2].own_peak), (-30.0, 40.0));
        // CSV carries peaks, concurrent rows and the wide series.
        let csv = result_functions_csv(&d, &hist, &node_index, "excitation: test").unwrap();
        assert!(csv.contains("# excitation: test"));
        assert!(csv.contains("Ux7 [DISP DX m]"));
        assert!(csv.contains("G1, Ux7, 1.000000, Vx7"));
        assert_eq!(csv.lines().filter(|l| !l.starts_with('#')).count(), 5);
        // Unknown node is an error, never a zero series.
        assert!(evaluate_result_functions(&d, &hist, &|_| None).is_err());
    }

    #[test]
    fn points_text_round_trip() {
        let pts = parse_points_text("# comment\n0, 0\n0.5 1.25\n\n2.0，-3\n").unwrap();
        assert_eq!(pts, vec![[0.0, 0.0], [0.5, 1.25], [2.0, -3.0]]);
        assert_eq!(parse_points_text(&points_text(&pts)).unwrap(), pts);
        assert!(parse_points_text("0, 0, 1").is_err());
        assert!(parse_points_text("abc, 1").is_err());
    }
}
