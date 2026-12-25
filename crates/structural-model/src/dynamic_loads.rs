//! TH1a dynamic-load definitions: the time-function library and
//! Dynamic Nodal Loads (Civil NX registry 759, partial).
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
/// Partial vs Civil NX: no arrival-time / phase fields (the
/// function itself carries the phase), native Civil field layout
/// unverified (no sample), plate/solid-node behaviour unvalidated.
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
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

/// Time-function library + dynamic nodal loads (TH1a).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DynamicLoadData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub functions: Vec<TimeFunction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<DynamicNodalLoad>,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_function_id: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_load_id: u32,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl Default for DynamicLoadData {
    fn default() -> Self {
        Self {
            functions: Vec::new(),
            loads: Vec::new(),
            next_function_id: 1,
            next_load_id: 1,
        }
    }
}

impl DynamicLoadData {
    pub fn is_default(&self) -> bool {
        // Keep the block serialized once ids were allocated, so a
        // delete-all + save/reload does not reuse ids.
        self.functions.is_empty()
            && self.loads.is_empty()
            && self.next_function_id <= 1
            && self.next_load_id <= 1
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

    /// Number of dynamic loads referencing a function.
    pub fn function_refs(&self, id: u32) -> usize {
        self.loads.iter().filter(|l| l.function == id).count()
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

    /// Enabled loads in definition order.
    pub fn enabled_loads(&self) -> impl Iterator<Item = &DynamicNodalLoad> {
        self.loads.iter().filter(|l| l.enabled)
    }

    /// Validate references and values against the node id set.
    pub fn validate(&self, nodes: &[u32]) -> Result<(), String> {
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
        }
        Ok(())
    }

    /// Drop loads on a deleted node (node-deletion upkeep).
    pub fn remove_node(&mut self, n: u32) {
        self.loads.retain(|l| l.node != n);
    }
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
        });
        assert!(d.validate(&[7]).is_ok());
        assert!(d.validate(&[8]).is_err(), "missing node");
        // Acceleration function on a dynamic load: rejected.
        d.functions[0].unit = TimeFunctionUnit::G;
        assert!(d.validate(&[7]).is_err());
        d.functions[0].unit = TimeFunctionUnit::Dimensionless;
        d.loads[0].function = 99;
        assert!(d.validate(&[7]).is_err(), "missing function");
        // Node deletion drops its loads.
        d.loads[0].function = fid;
        d.remove_node(7);
        assert!(d.loads.is_empty());
        assert!(!d.is_default(), "function remains");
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
