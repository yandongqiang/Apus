//! X2 cheap entries (post-V1 scope check, part C): pure data
//! extraction, text reports and the small persisted definitions
//! behind the Results / Pushover / Analysis / Design / Load entries
//! that reuse existing solver output.
//!
//! Honest-scope notes (also labelled in the GUI):
//!
//! * The Civil NX semantics of *Change Tendon Profile* and
//!   *Pushover Increment Functions* are **not verified** against a
//!   manual/sample; they are implemented as a batch eccentricity
//!   transform and a cumulative step-fraction function respectively
//!   and labelled partial.
//! * Concurrent reaction / joint-force values are always recomputed
//!   from the critical arrangement of the governing component
//!   ([`MovingResults::trace`]); envelope components are never
//!   spliced together (that would be a silent error).
//! * Batch-design summaries keep every module's partial flag; they
//!   never collapse to a single pass/fail verdict.

use serde::{Deserialize, Serialize};
use structural_analysis::moving::ResponseComponent;
use structural_analysis::{FrameAnalysisResult3D, PushoverResult};

use crate::analysis_round::PushoverSettings;
use crate::dynamics::SpectrumResult;
use crate::edit_model::{EditModel, MemberId, NodeId};
use crate::moving::MovingResults;
use crate::nonlinear::NonlinearSettings;
use nx_i18n::trf;

// ---------------------------------------------------------------------------
// Pushover increment function
// ---------------------------------------------------------------------------

/// Cumulative step-fraction function for the displacement-controlled
/// pushover: points `(step fraction, cumulative target fraction)`,
/// piecewise linear.  The default (disabled, or the identity points)
/// is the uniform stepping the solver always used.  Civil NX
/// semantics unverified — partial.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IncrementFunction {
    pub enabled: bool,
    /// `(x, y)` with `0 <= x <= 1`, `0 <= y <= 1`, both strictly
    /// increasing, first `(0, 0)`, last `(1, 1)`.
    pub points: Vec<[f64; 2]>,
}

impl Default for IncrementFunction {
    fn default() -> Self {
        Self {
            enabled: false,
            points: vec![[0.0, 0.0], [1.0, 1.0]],
        }
    }
}

impl IncrementFunction {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    /// Validation messages (empty = OK).
    pub fn validate(&self) -> Result<(), String> {
        if self.points.len() < 2 || self.points.len() > 64 {
            return Err(trf!(
                "increment function needs 2..=64 points, got {}",
                "增量函数需要 2..=64 个点，当前 {} 个",
                self.points.len()
            ));
        }
        for p in &self.points {
            if !p.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
                return Err(trf!(
                    "increment function points must lie in [0, 1] x [0, 1]",
                    "增量函数点必须位于 [0, 1] x [0, 1] 内"
                ));
            }
        }
        if self.points.first() != Some(&[0.0, 0.0]) || self.points.last() != Some(&[1.0, 1.0]) {
            return Err(trf!(
                "increment function must start at (0, 0) and end at (1, 1)",
                "增量函数必须以 (0, 0) 开始、(1, 1) 结束"
            ));
        }
        for w in self.points.windows(2) {
            if w[1][0] <= w[0][0] || w[1][1] <= w[0][1] {
                return Err(trf!(
                    "increment function points must strictly increase in both coordinates (monotonic loading)",
                    "增量函数点必须在两个坐标上严格递增（单调加载）"
                ));
            }
        }
        Ok(())
    }

    /// Cumulative target fraction at step fraction `x` (clamped).
    pub fn value(&self, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        for w in self.points.windows(2) {
            if x <= w[1][0] {
                let t = (x - w[0][0]) / (w[1][0] - w[0][0]);
                return w[0][1] + t * (w[1][1] - w[0][1]);
            }
        }
        1.0
    }

    /// Cumulative fractions for `steps` increments (length `steps`,
    /// last exactly 1).  Disabled = uniform.
    pub fn fractions(&self, steps: usize) -> Vec<f64> {
        if steps == 0 {
            return Vec::new();
        }
        if !self.enabled {
            return (1..=steps).map(|i| i as f64 / steps as f64).collect();
        }
        let mut out: Vec<f64> = (1..=steps)
            .map(|i| self.value(i as f64 / steps as f64))
            .collect();
        if let Some(last) = out.last_mut() {
            *last = 1.0;
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Concurrent reaction / joint-force groups (moving load)
// ---------------------------------------------------------------------------

/// A named concurrent group: the governing component whose critical
/// arrangement is recomputed, plus the entities whose concurrent
/// (same-arrangement) values are tabulated.  Civil NX semantics
/// unverified — partial; the recompute rule itself is exact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConcurrentGroup {
    pub id: u32,
    pub name: String,
    /// 0 = reaction group (node reactions), 1 = joint-force group
    /// (member end forces at the joint/member ends).
    pub kind: u8,
    /// Moving load case id.
    pub moving_case: u32,
    /// Governing entity: node id (kind 0) or member id (kind 1).
    pub governing_id: u32,
    /// Governing component: reaction dof 0..6 (kind 0) or member
    /// end-force index 0..12 (kind 1).
    pub component: usize,
    pub maximize: bool,
    /// Tabulated node ids (kind 0) or member ids (kind 1).
    pub entity_ids: Vec<u32>,
}

impl Default for ConcurrentGroup {
    fn default() -> Self {
        Self {
            id: 1,
            name: "CG1".into(),
            kind: 0,
            moving_case: 1,
            governing_id: 0,
            component: 2,
            maximize: true,
            entity_ids: Vec::new(),
        }
    }
}

impl ConcurrentGroup {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err(trf!("concurrent group: empty name", "并发组：名称为空"));
        }
        let lim = if self.kind == 0 { 6 } else { 12 };
        if self.kind > 1 || self.component >= lim {
            return Err(trf!(
                "concurrent group '{}': component {} out of range",
                "并发组“{}”：分量 {} 超出范围",
                self.name,
                self.component
            ));
        }
        if self.entity_ids.is_empty() || self.entity_ids.len() > 2000 {
            return Err(trf!(
                "concurrent group '{}': needs 1..=2000 entities",
                "并发组“{}”：需要 1..=2000 个实体",
                self.name
            ));
        }
        Ok(())
    }
}

/// One tabulated entity of a concurrent group: all components from
/// the *same* critical arrangement as the governing value.
#[derive(Debug, Clone, PartialEq)]
pub struct ConcurrentRow {
    pub entity_id: u32,
    /// Node: `[Rx Ry Rz Mx My Mz]` (N, N·m).  Member: the 12 local
    /// end forces in `values12`; `values` then holds the i-end six.
    pub values: [f64; 6],
    pub values12: Option<[f64; 12]>,
}

/// Result of one concurrent-group evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct ConcurrentTable {
    pub governing_value: f64,
    pub rows: Vec<ConcurrentRow>,
}

/// Evaluate a concurrent group by **recomputing the critical
/// arrangement** of the governing component and reading every
/// tabulated component from that same arrangement's result.
/// Envelope (max/min) components are never spliced.
pub fn concurrent_table(
    model: &EditModel,
    moving: &MovingResults,
    group: &ConcurrentGroup,
    template: &FrameAnalysisResult3D,
) -> Result<ConcurrentTable, String> {
    group.validate()?;
    let component = if group.kind == 0 {
        let node = model
            .node_index(NodeId(group.governing_id))
            .ok_or_else(|| {
                trf!(
                    "concurrent group '{}': governing node {} does not exist",
                    "并发组“{}”：控制节点 {} 不存在",
                    group.name,
                    group.governing_id
                )
            })?;
        ResponseComponent::Reaction {
            node,
            dof: group.component,
        }
    } else {
        let member = model
            .member_index(MemberId(group.governing_id))
            .ok_or_else(|| {
                trf!(
                    "concurrent group '{}': governing element {} does not exist",
                    "并发组“{}”：控制单元 {} 不存在",
                    group.name,
                    group.governing_id
                )
            })?;
        ResponseComponent::MemberForce {
            member,
            index: group.component,
        }
    };
    let traced = moving.trace(group.moving_case, component, group.maximize, template)?;
    let r = &traced.result;
    let mut rows = Vec::with_capacity(group.entity_ids.len());
    for &id in &group.entity_ids {
        if group.kind == 0 {
            let ni = model.node_index(NodeId(id)).ok_or_else(|| {
                trf!(
                    "concurrent group '{}': node {id} does not exist",
                    "并发组“{}”：节点 {id} 不存在",
                    group.name
                )
            })?;
            let mut values = [0.0; 6];
            for (k, v) in values.iter_mut().enumerate() {
                *v = r.reactions.get(ni * 6 + k).copied().unwrap_or(0.0);
            }
            rows.push(ConcurrentRow {
                entity_id: id,
                values,
                values12: None,
            });
        } else {
            let mi = model.member_index(MemberId(id)).ok_or_else(|| {
                trf!(
                    "concurrent group '{}': element {id} does not exist",
                    "并发组“{}”：单元 {id} 不存在",
                    group.name
                )
            })?;
            let f = r.member_end_forces.get(mi).copied().unwrap_or([0.0; 12]);
            let mut values = [0.0; 6];
            values.copy_from_slice(&f[..6]);
            rows.push(ConcurrentRow {
                entity_id: id,
                values,
                values12: Some(f),
            });
        }
    }
    Ok(ConcurrentTable {
        governing_value: traced.value,
        rows,
    })
}

// ---------------------------------------------------------------------------
// Batch design summary (partial flags retained)
// ---------------------------------------------------------------------------

/// One design module's batch outcome.  `partial` is the module's
/// registry-level partial flag (coefficients / sub-items not fully
/// verified); it is carried through every summary so a batch can
/// never read as a clean pass while modules stay partial.
#[derive(Debug, Clone, PartialEq)]
pub struct BatchLine {
    pub name: String,
    pub configured: bool,
    pub checked: usize,
    pub ng: usize,
    pub skipped: usize,
    pub elapsed_ms: u64,
    pub partial: bool,
    pub error: Option<String>,
}

impl BatchLine {
    /// Status word for tables/reports.  Deliberately never a bare
    /// "pass" for a partial module.
    pub fn status(&self) -> &'static str {
        if self.error.is_some() {
            "error"
        } else if !self.configured {
            "not configured"
        } else if self.ng > 0 {
            "NG"
        } else if self.partial {
            "no NG (partial)"
        } else {
            "no NG"
        }
    }
}

/// Markdown batch summary: per-module rows with partial flags and
/// totals that keep the partial count visible.
pub fn batch_summary_markdown(lines: &[BatchLine]) -> String {
    let mut out = String::from(
        "# Batch design summary / 批量设计汇总\n\n\
         > Per-module partial flags are retained: a module with no NG \
         is **not** a verified pass while its coefficients/sub-items \
         stay partial. / 各模块 partial 标记保留：无 NG 不等于已核实通过。\n\n\
         | Module 模块 | Status 状态 | Checked 验算 | NG | Skipped 跳过 | Partial | Time ms |\n\
         |---|---|---:|---:|---:|---|---:|\n",
    );
    for l in lines {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} |\n",
            l.name.replace('|', "\\|"),
            l.status(),
            l.checked,
            l.ng,
            l.skipped,
            if l.partial { "partial" } else { "-" },
            l.elapsed_ms
        ));
        if let Some(e) = &l.error {
            out.push_str(&format!(
                "| error: | {} | | | | | |\n",
                e.replace('|', "\\|")
            ));
        }
    }
    let checked: usize = lines.iter().map(|l| l.checked).sum();
    let ng: usize = lines.iter().map(|l| l.ng).sum();
    let partials = lines.iter().filter(|l| l.configured && l.partial).count();
    let errors = lines.iter().filter(|l| l.error.is_some()).count();
    out.push_str(&format!(
        "\nTotals / 合计: checked {checked}, NG {ng}, configured partial modules {partials}, errors {errors}. \
         No single overall pass verdict is issued. / 不给出单一总体通过结论。\n"
    ));
    out
}

// ---------------------------------------------------------------------------
// Text reports (pushover / time history)
// ---------------------------------------------------------------------------

/// Pushover text report: settings echo, capacity curve, hinge
/// sequence, warnings.  Backbone defaults are partial (labelled).
pub fn pushover_text(result: &PushoverResult, s: &PushoverSettings) -> String {
    let mut out = String::new();
    out.push_str("# Pushover text / 推覆分析文本\n\n");
    out.push_str(&format!(
        "direction {} pattern {} target {:.4} m steps {} control node {}\n",
        if s.dir == 0 { "X" } else { "Y" },
        if s.pattern == 0 {
            "mass x height"
        } else {
            "uniform"
        },
        s.target_disp,
        s.steps,
        s.control_node
    ));
    out.push_str(&format!(
        "hinge backbone (partial defaults, no verified FEMA 356 table): My {:.1} kN·m Mu {} theta_y {:.5} theta_u {:.5}{}\n",
        s.yield_moment_knm,
        if s.ultimate_moment_knm > 0.0 {
            format!("{:.1} kN·m", s.ultimate_moment_knm)
        } else {
            "1.1·My".into()
        },
        s.theta_y,
        s.theta_u,
        if s.use_fibre {
            " fibre elements (partial)"
        } else {
            ""
        }
    ));
    out.push_str(&format!(
        "peak base shear {:.1} kN, final control displacement {:.4} m, hinges {}{}\n\n",
        result.peak_shear / 1000.0,
        result.final_disp,
        result.hinges.len(),
        if result.mechanism {
            ", stopped: mechanism / no convergence"
        } else {
            ""
        }
    ));
    out.push_str("step,control_disp_m,base_shear_kN\n");
    for (i, p) in result.curve.iter().enumerate() {
        out.push_str(&format!("{i},{:.6},{:.3}\n", p[0], p[1] / 1000.0));
    }
    out.push_str("\nhinge,member_index,end,axis,lambda,control_disp_m,yield_moment_kNm\n");
    for (i, h) in result.hinges.iter().enumerate() {
        out.push_str(&format!(
            "{},{},{},{},{:.4},{:.6},{:.2}\n",
            i + 1,
            h.member,
            if h.end == 0 { "i" } else { "j" },
            if h.axis == 1 { "y" } else { "z" },
            h.lambda,
            h.control_disp,
            h.moment / 1000.0
        ));
    }
    if !result.warnings.is_empty() {
        out.push_str("\nwarnings:\n");
        for w in &result.warnings {
            out.push_str(&format!("- {w}\n"));
        }
    }
    out
}

/// Time-history text report: run summary + peaks of the output
/// channel and base shear.  (The full series stays in the CSV
/// export; this is the readable text form.)  Takes the series
/// slices so both the linear and nonlinear result types share it.
#[allow(clippy::too_many_arguments)]
pub fn time_history_text(
    times: &[f64],
    disp: &[Vec<f64>],
    vel: &[Vec<f64>],
    accel: &[Vec<f64>],
    base_shear: &[[f64; 3]],
    peak_disp: f64,
    peak_time: f64,
    node_id: u32,
    node_index: usize,
    dir: usize,
    method: u8,
) -> String {
    let dof = 6 * node_index + dir.min(2);
    let peak = |series: &[Vec<f64>]| -> (f64, f64) {
        let mut best = (0.0f64, 0.0f64);
        for (i, row) in series.iter().enumerate() {
            let v = row.get(dof).copied().unwrap_or(0.0);
            if v.abs() > best.0.abs() {
                best = (v, times.get(i).copied().unwrap_or(0.0));
            }
        }
        best
    };
    let (pd, td) = peak(disp);
    let (pv, tv) = peak(vel);
    let (pa, ta) = peak(accel);
    let mut bs = [0.0f64; 3];
    for b in base_shear {
        for d in 0..3 {
            if b[d].abs() > bs[d].abs() {
                bs[d] = b[d];
            }
        }
    }
    format!(
        "# Time history text / 时程分析文本\n\n\
         method {} steps {} dt {:.6} s duration {:.3} s\n\
         output node {node_id} direction {}\n\
         peak displacement {:.6} m at t = {td:.3} s\n\
         peak velocity {:.6} m/s at t = {tv:.3} s\n\
         peak relative acceleration {:.6} m/s² at t = {ta:.3} s (absolute = relative + ground, see CSV)\n\
         peak |displacement| over all DOFs {:.6} m at t = {:.3} s\n\
         peak base shear X {:.1} kN Y {:.1} kN Z {:.1} kN\n\
         partial: displacement/velocity/acceleration/base-shear only; member-force histories are not recorded.\n",
        match method {
            0 => "Newmark direct",
            1 => "modal superposition",
            _ => "nonlinear direct (partial)",
        },
        times.len(),
        if times.len() > 1 {
            times[1] - times[0]
        } else {
            0.0
        },
        times.last().copied().unwrap_or(0.0),
        ["X", "Y", "Z"][dir.min(2)],
        pd,
        pv,
        pa,
        peak_disp,
        peak_time,
        bs[0] / 1000.0,
        bs[1] / 1000.0,
        bs[2] / 1000.0,
    )
}

// ---------------------------------------------------------------------------
// Hinge properties table
// ---------------------------------------------------------------------------

/// One row of the pushover hinge-properties table.
#[derive(Debug, Clone, PartialEq)]
pub struct HingePropRow {
    pub scope: String,
    pub my_knm: f64,
    pub mu_knm: f64,
    pub theta_y: f64,
    pub theta_u: f64,
    pub note: String,
}

/// Hinge properties as configured: the global pushover backbone,
/// the nonlinear-dialog backbone, and per-member assignments.
/// Partial: defaults unverified; assignment wiring is the nonlinear
/// dialog's (pushover hinge assignment status lives in the
/// registry note).
pub fn hinge_property_rows(push: &PushoverSettings, nl: &NonlinearSettings) -> Vec<HingePropRow> {
    let mu = |my: f64, mu: f64| if mu > 0.0 { mu } else { 1.1 * my };
    let mut rows = vec![
        HingePropRow {
            scope: "Pushover global (all member ends)".into(),
            my_knm: push.yield_moment_knm,
            mu_knm: mu(push.yield_moment_knm, push.ultimate_moment_knm),
            theta_y: push.theta_y,
            theta_u: push.theta_u,
            note: "partial defaults".into(),
        },
        HingePropRow {
            scope: "Nonlinear global backbone".into(),
            my_knm: nl.my_knm,
            mu_knm: mu(nl.my_knm, nl.mu_knm),
            theta_y: nl.theta_y,
            theta_u: nl.theta_u,
            note: format!("residual ratio {:.3}, partial defaults", nl.residual_ratio),
        },
    ];
    if nl.hinge_mode == 1 {
        for a in &nl.assignments {
            rows.push(HingePropRow {
                scope: format!(
                    "Member {} end {} axis {}",
                    a.member_id,
                    if a.end == 0 { "i" } else { "j" },
                    if a.axis == 1 { "y" } else { "z" }
                ),
                my_knm: if a.my_knm > 0.0 { a.my_knm } else { nl.my_knm },
                mu_knm: mu(if a.my_knm > 0.0 { a.my_knm } else { nl.my_knm }, nl.mu_knm),
                theta_y: nl.theta_y,
                theta_u: nl.theta_u,
                note: if a.my_knm > 0.0 {
                    "My override".into()
                } else {
                    "global My".into()
                },
            });
        }
    }
    rows
}

// ---------------------------------------------------------------------------
// RS nodal results (per mode + combined)
// ---------------------------------------------------------------------------

/// One nodal RS row: per-mode signed values, or the combined
/// all-absolute values (`mode = None`, labelled by the caller).
#[derive(Debug, Clone, PartialEq)]
pub struct RsNodalRow {
    pub dir: usize,
    pub mode: Option<usize>,
    pub node_id: u32,
    pub disp: [f64; 6],
    pub reaction: [f64; 6],
}

/// Per-mode nodal rows retained by the RS solve (signed), followed
/// by the combined rows.  Combined values are modal-combination
/// magnitudes — **all absolute, not an equilibrium state**; the GUI
/// labels them as such.
pub fn rs_nodal_rows(spectrum: &SpectrumResult, node_ids: &[u32]) -> Vec<RsNodalRow> {
    let mut rows = Vec::new();
    let take = |v: &[f64], ni: usize| -> [f64; 6] {
        let mut out = [0.0; 6];
        for (k, o) in out.iter_mut().enumerate() {
            *o = v.get(ni * 6 + k).copied().unwrap_or(0.0);
        }
        out
    };
    for m in &spectrum.per_mode {
        for (ni, &id) in node_ids.iter().enumerate() {
            rows.push(RsNodalRow {
                dir: m.dir,
                mode: Some(m.mode),
                node_id: id,
                disp: take(&m.displacements, ni),
                reaction: take(&m.reactions, ni),
            });
        }
    }
    for (ni, &id) in node_ids.iter().enumerate() {
        rows.push(RsNodalRow {
            dir: usize::MAX,
            mode: None,
            node_id: id,
            disp: take(&spectrum.result.displacements, ni),
            reaction: take(&spectrum.result.reactions, ni),
        });
    }
    rows
}

// ---------------------------------------------------------------------------
// Main control data overview + section-for-design rows
// ---------------------------------------------------------------------------

/// Main Control Data overview lines `(key, value)` — a read-only
/// summary of every analysis control block, pointing at the dialog
/// that edits it.  Keys are English string-table keys.
pub fn main_control_lines(model: &EditModel) -> Vec<(String, String)> {
    let loads = model.loads();
    let a = &loads.analysis;
    let on_off = |b: bool| if b { "on" } else { "off" };
    let mut v: Vec<(String, String)> = Vec::new();
    let mut push = |k: &str, val: String| v.push((k.to_string(), val));
    push(
        "Structure type / mass",
        trf!(
            "self-weight mass {} (factor {:.3}), consistent mass {}, gravity {:.3} m/s²",
            "自重转质量{}（系数 {:.3}），一致质量{}，重力 {:.3} m/s²",
            on_off(a.structure.self_weight_mass),
            a.structure.self_weight_mass_factor,
            on_off(a.structure.consistent),
            a.structure.gravity
        ),
    );
    push(
        "Loads to masses",
        trf!("{} entries", "{} 条", a.loads_to_masses.len()),
    );
    push(
        "Eigenvalue analysis",
        match &a.eigen {
            Some(e) => trf!(
                "on, {} modes, tolerance {:.1e}",
                "开，{} 阶，容差 {:.1e}",
                e.n_modes,
                e.tolerance
            ),
            None => trf!("off", "关"),
        },
    );
    push(
        "Buckling analysis",
        match &a.buckling {
            Some(b) => trf!("on, {} modes", "开，{} 阶", b.n_modes),
            None => trf!("off", "关"),
        },
    );
    push(
        "P-Delta analysis",
        match &a.p_delta {
            Some(p) => trf!(
                "on, {} terms, max {} iterations, tolerance {:.1e}",
                "开，{} 项，最多 {} 次迭代，容差 {:.1e}",
                p.terms.len(),
                p.max_iterations,
                p.tolerance
            ),
            None => trf!("off", "关"),
        },
    );
    push(
        "Response spectrum",
        trf!(
            "{} functions, {} RS cases",
            "{} 条谱函数，{} 个反应谱工况",
            a.spectra.len(),
            a.rs_cases.len()
        ),
    );
    push(
        "Moving load",
        trf!(
            "{} lanes, {} vehicles, {} cases",
            "{} 条车道，{} 辆车，{} 个工况",
            loads.moving.lanes.len(),
            loads.moving.vehicles.len(),
            loads.moving.cases.len()
        ),
    );
    push(
        "Construction stages",
        trf!(
            "{} stages, creep {}, shrinkage {}, {} auto steps/stage",
            "{} 个阶段，徐变{}，收缩{}，每阶段 {} 个自动步",
            loads.stage.stages.len(),
            on_off(loads.stage.control.creep),
            on_off(loads.stage.control.shrinkage),
            loads.stage.control.auto_steps
        ),
    );
    push(
        "Time history",
        trf!(
            "method {}, dt {:.4} s, duration {:.2} s, zeta {:.3}",
            "方法 {}，dt {:.4} s，时长 {:.2} s，ζ {:.3}",
            loads.analysis_round.th.method,
            loads.analysis_round.th.dt,
            loads.analysis_round.th.duration,
            loads.analysis_round.th.zeta
        ),
    );
    push(
        "Pushover",
        trf!(
            "target {:.3} m, {} steps, increment function {}",
            "目标 {:.3} m，{} 步，增量函数{}",
            loads.analysis_round.pushover.target_disp,
            loads.analysis_round.pushover.steps,
            on_off(loads.pushover_increment.enabled)
        ),
    );
    push(
        "Nonlinear",
        trf!(
            "control {}, {} steps, tolerance {:.1e}",
            "控制方式 {}，{} 步，容差 {:.1e}",
            loads.nonlinear.control,
            loads.nonlinear.steps,
            loads.nonlinear.tolerance
        ),
    );
    v
}

/// One section row of the Section-for-Design table.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionDesignRow {
    pub id: u32,
    pub name: String,
    pub members: usize,
    pub area_m2: f64,
    pub iy_m4: f64,
    pub iz_m4: f64,
    pub j_m4: f64,
    pub depth_m: f64,
    pub width_m: f64,
}

/// Sections with their member usage and design-relevant values.
/// (Design modules read the same section values; per-module design
/// parameters live in their own dialogs — partial.)
pub fn section_design_rows(model: &EditModel) -> Vec<SectionDesignRow> {
    model
        .sections()
        .iter()
        .map(|s| SectionDesignRow {
            id: s.id.0,
            name: s.name.clone(),
            members: model
                .members()
                .iter()
                .filter(|m| m.section_id == Some(s.id))
                .count(),
            area_m2: s.values.area,
            iy_m4: s.values.iy,
            iz_m4: s.values.iz,
            j_m4: s.values.j,
            depth_m: s.values.depth,
            width_m: s.values.width,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Concurrent group: the governing value is the traced critical
    /// value, and every tabulated component comes from that same
    /// arrangement — not from the max/min envelopes.
    #[test]
    fn concurrent_table_recomputes_critical_never_splices() {
        use crate::app_state::Project;
        let m = crate::moving::p7_demo_bridge();
        let mut p = Project::empty();
        p.load_model("p7".into(), m);
        p.solve().unwrap();
        let model = p.model.clone().unwrap();
        let a = p.analysis.as_ref().unwrap();
        let mv = a.moving.as_ref().unwrap();
        let lane = &mv.cases[0];
        let mi = 9usize;
        let gov = model.members()[mi].id.0;
        let k = if lane.min.member_end_forces[mi][4].abs() > lane.min.member_end_forces[mi][5].abs()
        {
            4
        } else {
            5
        };
        let others: Vec<u32> = model.members().iter().take(12).map(|m| m.id.0).collect();
        let g = ConcurrentGroup {
            id: 1,
            name: "CG".into(),
            kind: 1,
            moving_case: lane.id,
            governing_id: gov,
            component: k,
            maximize: false,
            entity_ids: others.clone(),
        };
        let t = concurrent_table(&model, mv, &g, &lane.max).unwrap();
        let env = lane.min.member_end_forces[mi][k];
        assert!((t.governing_value - env).abs() < 1e-6 * env.abs());
        // Same arrangement as the tracer, row by row.
        let comp = ResponseComponent::MemberForce {
            member: mi,
            index: k,
        };
        let tr = mv.trace(lane.id, comp, false, &lane.max).unwrap();
        for (row, id) in t.rows.iter().zip(&others) {
            let idx = model.member_index(MemberId(*id)).unwrap();
            assert_eq!(row.values12.unwrap(), tr.result.member_end_forces[idx]);
        }
        // Splicing envelopes would differ: some concurrent component
        // is strictly inside its own [min, max] envelope.
        let mut inside = 0;
        for (row, id) in t.rows.iter().zip(&others) {
            let idx = model.member_index(MemberId(*id)).unwrap();
            for c in 0..12 {
                let v = row.values12.unwrap()[c];
                let (lo, hi) = (
                    lane.min.member_end_forces[idx][c],
                    lane.max.member_end_forces[idx][c],
                );
                assert!(v >= lo - 1e-6 * lo.abs().max(1.0) && v <= hi + 1e-6 * hi.abs().max(1.0));
                if (v - lo).abs() > 1e-3 * (hi - lo).abs()
                    && (hi - v).abs() > 1e-3 * (hi - lo).abs()
                {
                    inside += 1;
                }
            }
        }
        assert!(
            inside > 0,
            "concurrent values must not equal spliced envelope extremes"
        );
        // Reaction group on a supported node.
        let sup = model
            .nodes()
            .iter()
            .enumerate()
            .find(|(i, _)| {
                lane.min
                    .reactions
                    .get(i * 6 + 2)
                    .is_some_and(|v| v.abs() > 1.0)
            })
            .map(|(_, n)| n.id.0)
            .expect("a supported node");
        let gr = ConcurrentGroup {
            id: 2,
            name: "RG".into(),
            kind: 0,
            moving_case: lane.id,
            governing_id: sup,
            component: 2,
            maximize: true,
            entity_ids: vec![sup],
        };
        let tr2 = concurrent_table(&model, mv, &gr, &lane.max).unwrap();
        let ni = model.node_index(NodeId(sup)).unwrap();
        let env_r = lane.max.reactions[ni * 6 + 2];
        assert!((tr2.governing_value - env_r).abs() < 1e-6 * env_r.abs().max(1.0));
        assert!((tr2.rows[0].values[2] - env_r).abs() < 1e-6 * env_r.abs().max(1.0));
        // Bad ids are refused, not guessed.
        let mut bad = gr.clone();
        bad.entity_ids = vec![999_999];
        assert!(concurrent_table(&model, mv, &bad, &lane.max).is_err());
    }

    #[test]
    fn increment_function_fractions_and_validation() {
        let mut f = IncrementFunction::default();
        assert_eq!(f.fractions(4), vec![0.25, 0.5, 0.75, 1.0]);
        f.enabled = true;
        f.points = vec![[0.0, 0.0], [0.5, 0.1], [1.0, 1.0]];
        f.validate().unwrap();
        let fr = f.fractions(4);
        assert!((fr[0] - 0.05).abs() < 1e-12, "{fr:?}");
        assert!((fr[1] - 0.1).abs() < 1e-12);
        assert!((fr[2] - 0.55).abs() < 1e-12);
        assert_eq!(fr[3], 1.0);
        // Non-monotonic / bad endpoints reject.
        f.points = vec![[0.0, 0.0], [0.5, 0.9], [1.0, 0.8]];
        assert!(f.validate().is_err());
        f.points = vec![[0.1, 0.0], [1.0, 1.0]];
        assert!(f.validate().is_err());
    }

    #[test]
    fn batch_summary_retains_partial_and_never_bare_pass() {
        let lines = vec![
            BatchLine {
                name: "Steel".into(),
                configured: true,
                checked: 10,
                ng: 0,
                skipped: 1,
                elapsed_ms: 5,
                partial: true,
                error: None,
            },
            BatchLine {
                name: "RC".into(),
                configured: true,
                checked: 4,
                ng: 2,
                skipped: 0,
                elapsed_ms: 3,
                partial: true,
                error: None,
            },
            BatchLine {
                name: "Timber".into(),
                configured: false,
                checked: 0,
                ng: 0,
                skipped: 0,
                elapsed_ms: 0,
                partial: true,
                error: None,
            },
        ];
        assert_eq!(lines[0].status(), "no NG (partial)");
        let md = batch_summary_markdown(&lines);
        assert!(md.contains("no NG (partial)"), "{md}");
        assert!(md.contains("NG 2"), "{md}");
        assert!(md.contains("configured partial modules 2"), "{md}");
        assert!(!md.to_lowercase().contains("| pass |"), "{md}");
    }

    #[test]
    fn concurrent_group_validation() {
        let mut g = ConcurrentGroup::default();
        assert!(g.validate().is_err(), "empty entities");
        g.entity_ids = vec![1];
        g.validate().unwrap();
        g.component = 6;
        assert!(g.validate().is_err());
        g.kind = 1;
        g.component = 11;
        g.validate().unwrap();
    }
}

// ---------------------------------------------------------------------------
// Pushover with an increment function
// ---------------------------------------------------------------------------

/// Run the pushover sampling the capacity curve at the increment
/// function's cumulative fractions.  The hinge backbone is a
/// deformation-theory law (moment is a function of current
/// rotation, no unloading history), so a fresh run to each
/// fraction's target converges to the same point a sequential
/// non-uniform stepping would reach; the final sub-run (full
/// target) also supplies the hinge sequence and capacity spectrum.
/// Partial: cost is O(steps²/2) increments, so this runs
/// synchronously from its dialog with the cost labelled; the
/// uniform background-job run remains the default path.
pub fn run_pushover_increment(
    model: &EditModel,
) -> Result<crate::analysis_round::AnalysisRoundOutput, String> {
    use crate::analysis_round::{AnalysisRoundOutput, run_pushover};
    let inc = model.loads().pushover_increment.clone();
    inc.validate()?;
    let s = model.loads().analysis_round.pushover.clone();
    let steps = s.steps.max(1) as usize;
    if steps > 200 {
        return Err(trf!(
            "increment-function run is O(steps²/2) synchronous increments; steps {} > 200 — reduce steps or use the uniform background run (partial)",
            "增量函数运行为 O(steps²/2) 同步增量；步数 {} > 200——请减少步数或使用均匀步后台运行（partial）",
            steps
        ));
    }
    let fractions = inc.fractions(steps);
    let mut curve: Vec<[f64; 2]> = vec![[0.0, 0.0]];
    let mut displacements: Vec<Vec<f64>> = Vec::new();
    let mut final_output = None;
    for (i, frac) in fractions.iter().enumerate() {
        let mut m = model.clone();
        let target = s.target_disp * frac;
        let sub_steps = (i + 1) as u32;
        m.edit_loads(|l| {
            l.analysis_round.pushover.target_disp = target;
            l.analysis_round.pushover.steps = sub_steps;
            // This synchronous path IS applying the function;
            // keep the background-run warning (registry 244)
            // from false-firing inside the sub-runs.
            l.pushover_increment.enabled = false;
        })
        .map_err(|e| e.message())?;
        let out = run_pushover(&m)?;
        let AnalysisRoundOutput::Pushover {
            result,
            capacity,
            demand,
            performance,
        } = out
        else {
            return Err("pushover run returned a non-pushover output".into());
        };
        if displacements.is_empty() {
            if let Some(d0) = result.displacements.first() {
                displacements.push(d0.clone());
            }
        }
        if let (Some(p), Some(d)) = (result.curve.last(), result.displacements.last()) {
            curve.push(*p);
            displacements.push(d.clone());
        }
        let mechanism = result.mechanism;
        if i + 1 == fractions.len() || mechanism {
            let mut result = result;
            result.curve = curve;
            result.displacements = displacements;
            result.warnings.push(trf!(
                "increment function applied by repeated sub-runs at {} cumulative fractions (partial: hinge events from the final full-target run)",
                "增量函数以 {} 个累积分数重复子运行施加（partial：铰事件取自最终全目标运行）",
                fractions.len()
            ));
            final_output = Some(AnalysisRoundOutput::Pushover {
                result,
                capacity,
                demand,
                performance,
            });
            break;
        }
    }
    final_output.ok_or_else(|| "increment-function pushover produced no output".to_string())
}
