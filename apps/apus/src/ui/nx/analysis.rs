//! Analysis round dialogs (2026-12): time history, pushover, harmonic
//! response, auto load combinations (GB 50068 / ASCE 7), lateral-load
//! generators (GB 50009 wind / GB 50011 ELF) and the vehicle library
//! (HL-93 / EN LM1 / AS 5100).
//!
//! Settings live in the model (`LoadsData::analysis_round`, persisted,
//! undoable via Apply).  Analyses run as background jobs with the edit
//! lock; results keep an X-Y plot in the dialog and export CSV.  Code
//! values are partial / verified-secondary defaults — every field is
//! editable and Reset restores the defaults.

use crate::ui::dock::DockableWindow;
use egui;

use apus::analysis_round::{
    AnalysisRoundData, AnalysisRoundOutput, CaseType, GeneratedCombo, GroundSource,
    add_vehicle_preset, apply_combinations, generate_combinations, generate_lateral_case,
    harmonic_csv, mass_source_summary, nonlinear_th_csv, parse_record_detailed, pushover_csv,
    rayleigh_anchor_freqs, seismic_storey_forces, th_csv, vehicle_presets, wind_storey_forces,
};
use apus::app_state::AppMessage;
use apus::dynamic_loads::{
    ConcurrentResultGroup, DynamicLoadData, DynamicNodalLoad, OutsideInterval, ResultChannel,
    ResultFunction, TimeFunction, TimeFunctionUnit, TimeVaryingStaticLoad,
    evaluate_concurrent_groups, evaluate_result_functions, parse_points_text, points_text,
    result_functions_csv,
};
use apus::nonlinear::{
    FibrePreview, GapDef, HingeAssignDef, HingePropertyDef, InelasticMaterialDef,
    NonlinearSettings, PlasticMaterialDef, fibre_preview, hysteresis_csv, nonlinear_csv,
    nonlinear_report,
};
use apus::section_optimize::{OptimizeSettings, apply_proposal};

use super::super::theme;
use crate::ViewportApp;
use apus::i18n::tr;
use apus::i18n::trs;
use apus::trf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisTool {
    TimeHistory,
    Pushover,
    Harmonic,
    AutoCombo,
    Lateral,
    VehicleLibrary,
    /// Material/contact nonlinear: hinges, gap links, arc-length
    /// (nonlinear-deepening round; ribbon + palette only).
    Nonlinear,
    /// Fibre section definition + M-phi / P-M / hysteresis preview
    /// (F2; ribbon + palette only).
    FibreSection,
    /// Section optimisation to a target ratio (F4; ribbon + palette).
    SectionOptimize,
    /// FFT amplitude spectrum + peak statistics + SDOF floor
    /// response spectrum of the last time-history run (PP2a;
    /// ribbon + palette only).
    Spectrum,
    /// Hysteresis loop viewer of the last nonlinear time-history
    /// run (PP2b; ribbon + palette only).
    Hysteresis,
    /// TH1a time-function library (embedded polylines + unit +
    /// outside-interval behaviour; ground records embedded).
    TimeHistoryFunctions,
    /// TH1a Dynamic Nodal Loads (registry 759, partial).
    DynamicNodalLoads,
    /// TH1b Result Functions + Concurrent Result Groups
    /// (registry 762/763, displacement-class subset, partial).
    ResultFunctions,
}

impl AnalysisTool {
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ALL: [AnalysisTool; 14] = [
        AnalysisTool::TimeHistory,
        AnalysisTool::Pushover,
        AnalysisTool::Harmonic,
        AnalysisTool::AutoCombo,
        AnalysisTool::Lateral,
        AnalysisTool::VehicleLibrary,
        AnalysisTool::Nonlinear,
        AnalysisTool::FibreSection,
        AnalysisTool::SectionOptimize,
        AnalysisTool::Spectrum,
        AnalysisTool::Hysteresis,
        AnalysisTool::TimeHistoryFunctions,
        AnalysisTool::DynamicNodalLoads,
        AnalysisTool::ResultFunctions,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            AnalysisTool::TimeHistory => "Time History Analysis",
            AnalysisTool::Pushover => "Pushover Analysis",
            AnalysisTool::Harmonic => "Harmonic Response",
            AnalysisTool::AutoCombo => "Auto Load Combinations",
            AnalysisTool::Lateral => "Lateral Load Generator",
            AnalysisTool::VehicleLibrary => "Vehicle Library (HL-93/LM1/AS 5100)",
            AnalysisTool::Nonlinear => "Nonlinear (Hinge/Gap/Arc-Length)",
            AnalysisTool::FibreSection => "Fibre Section (M-φ / P-M)",
            AnalysisTool::SectionOptimize => "Section Optimization",
            AnalysisTool::Spectrum => "Time History Spectrum (FFT)",
            AnalysisTool::Hysteresis => "Hysteresis Viewer",
            AnalysisTool::TimeHistoryFunctions => "Time History Functions",
            AnalysisTool::DynamicNodalLoads => "Dynamic Nodal Loads",
            AnalysisTool::ResultFunctions => "Define Result Functions",
        }
    }
}

/// Background-job request payload.
#[derive(Debug, Clone)]
pub enum AnalysisRequest {
    TimeHistory(Option<(f64, Vec<f64>)>),
    Harmonic,
    Pushover,
    /// W1 Perform Pushover Analysis (Select): selected member ids.
    PushoverSelect(Vec<u32>),
    Nonlinear,
    Optimize,
}

pub struct AnalysisDraft {
    pub tool: AnalysisTool,
    pub data: AnalysisRoundData,
    /// Nonlinear settings draft (persisted in `LoadsData::nonlinear`).
    pub nl: NonlinearSettings,
    /// Section optimisation draft (F4, `LoadsData::optimize`).
    pub opt: OptimizeSettings,
    /// TH1a dynamic-load draft (`LoadsData::dynamic`).
    pub dynamic: DynamicLoadData,
    /// Selected time-function id in the functions dialog (0 = none).
    pub fn_sel: u32,
    /// Point-list text of the selected function (committed on
    /// selection change / Apply; parse errors block Apply).
    pub fn_points: String,
    pub fn_points_for: u32,
    /// Selected result-function id in the result-functions
    /// dialog (0 = none; TH1b).
    pub rf_sel: u32,
    /// TH2b Force Diagram: component (0..5) and governing
    /// member-force result-function id (0 = first available).
    pub fd_comp: u8,
    pub fd_gov: u32,
    /// Record-import controls of the functions dialog.
    pub import_path: String,
    pub import_name: String,
    pub import_unit: TimeFunctionUnit,
    pub csv_path: String,
    pub report_path: String,
    pub preview: Vec<GeneratedCombo>,
    /// Cached fibre preview + the settings it was computed from.
    pub fibre_preview: Option<Result<FibrePreview, String>>,
    pub fibre_preview_key: Option<NonlinearSettings>,
    pub vehicle_idx: usize,
    /// PP2b hysteresis viewer selection + energy-curve toggle.
    pub hysteresis_idx: usize,
    pub hysteresis_energy: bool,
    pub error: Option<String>,
    pub message: Option<String>,
}

/// Which analysis-round result slot an output belongs to (X2:
/// results used to share one slot, so running a time history
/// silently overwrote the pushover curve, and consumers discarded
/// the stored revision, so curves stayed viewable/exportable after
/// the model changed — 静默坑 2 of the post-V1 scope check).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisOutputKind {
    TimeHistory,
    NonlinearTimeHistory,
    Harmonic,
    Pushover,
    Nonlinear,
    Optimize,
}

impl AnalysisOutputKind {
    pub const ALL: [AnalysisOutputKind; 6] = [
        AnalysisOutputKind::TimeHistory,
        AnalysisOutputKind::NonlinearTimeHistory,
        AnalysisOutputKind::Harmonic,
        AnalysisOutputKind::Pushover,
        AnalysisOutputKind::Nonlinear,
        AnalysisOutputKind::Optimize,
    ];

    pub fn of(output: &AnalysisRoundOutput) -> Self {
        match output {
            AnalysisRoundOutput::TimeHistory { .. } => AnalysisOutputKind::TimeHistory,
            AnalysisRoundOutput::NonlinearTimeHistory { .. } => {
                AnalysisOutputKind::NonlinearTimeHistory
            }
            AnalysisRoundOutput::Harmonic { .. } => AnalysisOutputKind::Harmonic,
            AnalysisRoundOutput::Pushover { .. } => AnalysisOutputKind::Pushover,
            AnalysisRoundOutput::Nonlinear { .. } => AnalysisOutputKind::Nonlinear,
            AnalysisRoundOutput::Optimize { .. } => AnalysisOutputKind::Optimize,
        }
    }

    fn index(self) -> usize {
        match self {
            AnalysisOutputKind::TimeHistory => 0,
            AnalysisOutputKind::NonlinearTimeHistory => 1,
            AnalysisOutputKind::Harmonic => 2,
            AnalysisOutputKind::Pushover => 3,
            AnalysisOutputKind::Nonlinear => 4,
            AnalysisOutputKind::Optimize => 5,
        }
    }

    /// Stable `.aps` slot code (EXT1; matches
    /// `structural_model::result_file::round_kind_code`).
    pub const fn code(self) -> &'static str {
        match self {
            AnalysisOutputKind::TimeHistory => "time_history",
            AnalysisOutputKind::NonlinearTimeHistory => "nonlinear_time_history",
            AnalysisOutputKind::Harmonic => "harmonic",
            AnalysisOutputKind::Pushover => "pushover",
            AnalysisOutputKind::Nonlinear => "nonlinear",
            AnalysisOutputKind::Optimize => "optimize",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AnalysisOutputKind::TimeHistory => "Time History Analysis",
            AnalysisOutputKind::NonlinearTimeHistory => "Nonlinear Time History",
            AnalysisOutputKind::Harmonic => "Harmonic Response",
            AnalysisOutputKind::Pushover => "Pushover Analysis",
            AnalysisOutputKind::Nonlinear => "Nonlinear (Hinge/Gap/Arc-Length)",
            AnalysisOutputKind::Optimize => "Section Optimization",
        }
    }
}

/// Result slots a tool dialog displays / exports.  The time-history
/// dialog and the spectrum view accept either the linear or the
/// nonlinear time-history run (whichever ran last); every other
/// tool reads exactly its own slot.
fn tool_kinds(tool: AnalysisTool) -> &'static [AnalysisOutputKind] {
    use AnalysisOutputKind as K;
    match tool {
        AnalysisTool::TimeHistory | AnalysisTool::Spectrum | AnalysisTool::ResultFunctions => {
            &[K::TimeHistory, K::NonlinearTimeHistory]
        }
        AnalysisTool::Hysteresis => &[K::NonlinearTimeHistory],
        AnalysisTool::Harmonic => &[K::Harmonic],
        AnalysisTool::Pushover => &[K::Pushover],
        AnalysisTool::Nonlinear => &[K::Nonlinear],
        AnalysisTool::SectionOptimize => &[K::Optimize],
        _ => &[],
    }
}

#[derive(Default)]
pub struct AnalysisState {
    pub draft: Option<AnalysisDraft>,
    /// One slot per analysis type: `(model revision, store
    /// sequence, output)`.  A slot is only *current* while its
    /// revision equals the model's; after any model edit the old
    /// result is stale — hidden from dialogs/animation and blocked
    /// from export/apply, with an explicit outdated indication
    /// (same revision-filter pattern as the design modules).
    outputs: [Option<(u64, u64, AnalysisRoundOutput)>; 6],
    output_seq: u64,
    pub request: Option<AnalysisRequest>,
    pub pin_right: bool,
    /// PP2a FFT / floor-spectrum cache (the dialog clones the output
    /// every frame, so the spectrum is computed once per key).
    pub spectrum_cache: Option<SpectrumCache>,
    /// TH1a Rayleigh anchor frequencies cache `(revision, ω1/ω2)`.
    pub rayleigh_cache: Option<(u64, Result<[f64; 2], String>)>,
}

impl AnalysisState {
    /// Store a finished run in its own slot; other types' results
    /// are kept (no single-slot overwrite).
    pub fn store_output(&mut self, revision: u64, output: AnalysisRoundOutput) {
        self.output_seq += 1;
        let kind = AnalysisOutputKind::of(&output);
        self.outputs[kind.index()] = Some((revision, self.output_seq, output));
    }

    /// The slot's output, but only while it matches the current
    /// model `revision` (`None` revision = no model = stale).
    pub fn current_output(
        &self,
        kind: AnalysisOutputKind,
        revision: Option<u64>,
    ) -> Option<&AnalysisRoundOutput> {
        self.outputs[kind.index()]
            .as_ref()
            .filter(|(rev, _, _)| Some(*rev) == revision)
            .map(|(_, _, o)| o)
    }

    /// EXT1: every slot whose output is current at `revision`
    /// (the `.aps` result file stores exactly these).
    pub fn current_slots(
        &self,
        revision: Option<u64>,
    ) -> Vec<(AnalysisOutputKind, &AnalysisRoundOutput)> {
        AnalysisOutputKind::ALL
            .into_iter()
            .filter_map(|k| self.current_output(k, revision).map(|o| (k, o)))
            .collect()
    }

    /// EXT1: kinds holding a stale output at `revision` (excluded
    /// from `.aps`, named in the save message — never silent).
    pub fn stale_kinds(&self, revision: Option<u64>) -> Vec<AnalysisOutputKind> {
        AnalysisOutputKind::ALL
            .into_iter()
            .filter(|&k| self.is_stale(k, revision))
            .collect()
    }

    /// EXT1: install a slot loaded from a `.aps` file, tagged
    /// with the current revision so ordinary staleness applies.
    pub fn store_loaded(&mut self, revision: u64, output: AnalysisRoundOutput) {
        self.store_output(revision, output);
    }

    /// EXT1 audit #5: drop every slot (and the spectrum cache)
    /// before installing a loaded `.aps`, so slots the file does
    /// not carry cannot survive as a mixed "current" set.
    pub fn clear_outputs(&mut self) {
        self.outputs = Default::default();
        self.spectrum_cache = None;
    }

    /// A result exists for `kind` but was run on another revision.
    pub fn is_stale(&self, kind: AnalysisOutputKind, revision: Option<u64>) -> bool {
        self.outputs[kind.index()]
            .as_ref()
            .is_some_and(|(rev, _, _)| Some(*rev) != revision)
    }

    /// Latest current time-history-family output (linear or
    /// nonlinear, by store sequence), for the TH dialog, spectrum
    /// view and CSV export.
    pub fn current_time_history(&self, revision: Option<u64>) -> Option<&AnalysisRoundOutput> {
        [
            AnalysisOutputKind::TimeHistory,
            AnalysisOutputKind::NonlinearTimeHistory,
        ]
        .into_iter()
        .filter_map(|k| self.outputs[k.index()].as_ref())
        .filter(|(rev, _, _)| Some(*rev) == revision)
        .max_by_key(|(_, seq, _)| *seq)
        .map(|(_, _, o)| o)
    }

    /// Current output a tool dialog should show (cloned by callers
    /// that render from it), or `None` when absent/stale.
    fn tool_output(
        &self,
        tool: AnalysisTool,
        revision: Option<u64>,
    ) -> Option<&AnalysisRoundOutput> {
        match tool {
            AnalysisTool::TimeHistory | AnalysisTool::Spectrum | AnalysisTool::ResultFunctions => {
                self.current_time_history(revision)
            }
            _ => tool_kinds(tool)
                .first()
                .and_then(|&k| self.current_output(k, revision)),
        }
    }

    /// Stale kinds behind `tool` when it has no current output —
    /// drives the "results outdated" banner / export block.  (A
    /// stale sibling slot next to a current one stays silent: the
    /// curve on screen is current.)
    fn stale_tool_kinds(
        &self,
        tool: AnalysisTool,
        revision: Option<u64>,
    ) -> Vec<AnalysisOutputKind> {
        if self.tool_output(tool, revision).is_some() {
            return Vec::new();
        }
        tool_kinds(tool)
            .iter()
            .copied()
            .filter(|&k| self.is_stale(k, revision))
            .collect()
    }
}

/// Bilingual "results outdated" message naming the stale kinds.
fn outdated_message(kinds: &[AnalysisOutputKind]) -> String {
    let names = kinds
        .iter()
        .map(|k| trs(k.label()))
        .collect::<Vec<_>>()
        .join(", ");
    trf!(
        "Results outdated: {names} — the model changed after that run; the old result is hidden and export is blocked. Run the analysis again.",
        "结果已过期：{names}——运行后模型已修改；旧结果已隐藏且禁止导出，请重新运行分析。"
    )
}

/// Cached PP2a spectrum view of one time-history output.
#[derive(Clone)]
pub struct SpectrumCache {
    key: u64,
    /// Decimated amplitude-spectrum plot series `[f Hz, amplitude]`.
    series: Vec<[f64; 2]>,
    peak: Option<(f64, f64)>,
    n_samples: usize,
    n_fft: usize,
    dt: f64,
    channel: apus::signal::ThChannel,
    node: usize,
    dir: usize,
    has_excitation: bool,
    /// Per-channel peak statistics at the output node / direction.
    stats: Vec<(apus::signal::ThChannel, apus::signal::PeakStats)>,
    /// Floor response spectrum `[log10(T), Sa]` + peak `(T, Sa)`.
    floor_series: Vec<[f64; 2]>,
    floor_peak: Option<(f64, f64)>,
    csv: String,
}

/// Decimate a plot series to at most `max` points keeping the
/// largest |y| of every bucket (spectrum peaks survive).
fn decimate_max(series: &[[f64; 2]], max: usize) -> Vec<[f64; 2]> {
    if series.len() <= max {
        return series.to_vec();
    }
    let bucket = series.len().div_ceil(max);
    series
        .chunks(bucket)
        .map(|c| {
            *c.iter()
                .max_by(|a, b| a[1].abs().total_cmp(&b[1].abs()))
                .unwrap()
        })
        .collect()
}

impl ViewportApp {
    pub(crate) fn open_analysis_tool(&mut self, tool: AnalysisTool) {
        let Some(model) = self.project.model.as_ref() else {
            self.messages.push(AppMessage::error(tr("No model loaded")));
            return;
        };
        self.analysis_round.draft = Some(AnalysisDraft {
            tool,
            data: model.loads().analysis_round.clone(),
            nl: model.loads().nonlinear.clone(),
            opt: model.loads().optimize.clone(),
            dynamic: model.loads().dynamic.clone(),
            fn_sel: model.loads().dynamic.functions.first().map_or(0, |f| f.id),
            fn_points: model
                .loads()
                .dynamic
                .functions
                .first()
                .map_or_else(String::new, |f| points_text(&f.points)),
            fn_points_for: model.loads().dynamic.functions.first().map_or(0, |f| f.id),
            rf_sel: model
                .loads()
                .dynamic
                .result_functions
                .first()
                .map_or(0, |f| f.id),
            fd_comp: 5,
            fd_gov: 0,
            import_path: String::new(),
            import_name: String::new(),
            import_unit: TimeFunctionUnit::Mps2,
            csv_path: std::env::temp_dir()
                .join("analysis_result.csv")
                .display()
                .to_string(),
            report_path: std::env::temp_dir()
                .join("nonlinear_report.md")
                .display()
                .to_string(),
            preview: Vec::new(),
            fibre_preview: None,
            fibre_preview_key: None,
            vehicle_idx: 0,
            hysteresis_idx: 0,
            hysteresis_energy: true,
            error: None,
            message: None,
        });
    }
}

/// Commit the draft settings into the model (one undo step).
fn apply_settings(app: &mut ViewportApp, d: &AnalysisDraft) -> bool {
    // NL: named-library validation at Apply (dangling / duplicate
    // / illegal entries refuse by name, draft stays open).
    if matches!(d.tool, AnalysisTool::Nonlinear | AnalysisTool::FibreSection)
        && let Err(e) = d.nl.validate_libraries()
    {
        app.messages.push(AppMessage::error(e));
        return false;
    }
    let Some(mut model) = app.project.model.clone() else {
        return false;
    };
    if model.loads().analysis_round == d.data
        && model.loads().nonlinear == d.nl
        && model.loads().optimize == d.opt
        && model.loads().dynamic == d.dynamic
    {
        return true;
    }
    let data = d.data.clone();
    let nl = d.nl.clone();
    let opt = d.opt.clone();
    let dynamic = d.dynamic.clone();
    if let Err(e) = model.edit_loads(|loads| {
        loads.analysis_round = data;
        loads.nonlinear = nl;
        loads.optimize = opt;
        loads.dynamic = dynamic;
    }) {
        app.messages.push(AppMessage::error(e.message()));
        return false;
    }
    app.commit_edit(model, trs(d.tool.label()))
}

/// Simple X-Y plot (axes, polyline, optional second series + marker).
fn plot(
    ui: &mut egui::Ui,
    series: &[[f64; 2]],
    second: Option<&[[f64; 2]]>,
    marker: Option<[f64; 2]>,
    x_label: &str,
    y_label: &str,
) {
    if series.len() < 2 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(560.0, 220.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let (mut xmin, mut xmax, mut ymin, mut ymax) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for p in series.iter().chain(second.into_iter().flatten()) {
        xmin = xmin.min(p[0]);
        xmax = xmax.max(p[0]);
        ymin = ymin.min(p[1]);
        ymax = ymax.max(p[1]);
    }
    if xmax <= xmin {
        xmax = xmin + 1.0;
    }
    if ymax <= ymin {
        ymax = ymin + 1.0;
    }
    let pad_x = 0.05 * (xmax - xmin);
    let pad_y = 0.1 * (ymax - ymin);
    let (xmin, xmax, ymin, ymax) = (xmin - pad_x, xmax + pad_x, ymin - pad_y, ymax + pad_y);
    let map = |p: [f64; 2]| {
        egui::pos2(
            rect.left() + ((p[0] - xmin) / (xmax - xmin)) as f32 * rect.width(),
            rect.bottom() - ((p[1] - ymin) / (ymax - ymin)) as f32 * rect.height(),
        )
    };
    let axis = ui.visuals().weak_text_color();
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, axis),
        egui::StrokeKind::Inside,
    );
    if ymin < 0.0 && ymax > 0.0 {
        painter.line_segment(
            [map([xmin, 0.0]), map([xmax, 0.0])],
            egui::Stroke::new(0.5, axis),
        );
    }
    if xmin < 0.0 && xmax > 0.0 {
        painter.line_segment(
            [map([0.0, ymin]), map([0.0, ymax])],
            egui::Stroke::new(0.5, axis),
        );
    }
    let draw = |pts: &[[f64; 2]], color: egui::Color32| {
        for w in pts.windows(2) {
            painter.line_segment([map(w[0]), map(w[1])], egui::Stroke::new(1.5, color));
        }
    };
    draw(series, egui::Color32::from_rgb(60, 140, 220));
    if let Some(s2) = second {
        draw(s2, egui::Color32::from_rgb(220, 90, 60));
    }
    if let Some(m) = marker {
        painter.circle_filled(map(m), 4.0, egui::Color32::from_rgb(40, 180, 90));
    }
    let font = egui::FontId::proportional(11.0);
    painter.text(
        rect.right_bottom() + egui::vec2(-4.0, -14.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{x_label}  [{xmin:.3} … {xmax:.3}]"),
        font.clone(),
        axis,
    );
    painter.text(
        rect.left_top() + egui::vec2(4.0, 2.0),
        egui::Align2::LEFT_TOP,
        format!("{y_label}  [{ymin:.3} … {ymax:.3}]"),
        font,
        axis,
    );
}

fn unique_library_name(prefix: &str, existing: &[String]) -> String {
    let mut n = existing.len() + 1;
    loop {
        let name = format!("{prefix}{n}");
        if !existing.contains(&name) {
            return name;
        }
        n += 1;
    }
}

/// NL: Inelastic Hinge Properties library editor (named hinge
/// backbones; assignment rows below reference them by name).
/// Defaults are the generic partial backbone; Reset of the
/// dialog restores defaults and clears the libraries.
fn hinge_property_library_ui(ui: &mut egui::Ui, s: &mut NonlinearSettings) {
    theme::section_anchor(
        ui,
        "Inelastic Hinge",
        &["analysis.nonlinear.hinge_properties"],
    );
    ui.label(theme::small(tr(
        "Inelastic Hinge Properties (named library, partial defaults)",
    )));
    ui.label(theme::small(tr(
        "Priority: a hinge assignment's My override wins over the named property (Mu scales); empty property = the global backbone above. Dangling or duplicate names are refused by name at Apply/run.",
    )));
    let mut remove: Option<usize> = None;
    for (i, h) in s.hinge_properties.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Name"));
            ui.add(egui::TextEdit::singleline(&mut h.name).desired_width(90.0));
            ui.label(tr("My (kN·m)"));
            ui.add(
                egui::DragValue::new(&mut h.my_knm)
                    .range(0.1..=1.0e7)
                    .speed(1.0),
            );
            ui.label(tr("Mu (kN·m, 0 = 1.1My)"));
            ui.add(
                egui::DragValue::new(&mut h.mu_knm)
                    .range(0.0..=1.0e7)
                    .speed(1.0),
            );
            ui.label("θy");
            ui.add(
                egui::DragValue::new(&mut h.theta_y)
                    .range(0.0001..=0.2)
                    .speed(0.0005),
            );
            ui.label("θu");
            ui.add(
                egui::DragValue::new(&mut h.theta_u)
                    .range(0.0001..=0.5)
                    .speed(0.0005),
            );
            ui.label(tr("Residual ratio"));
            ui.add(
                egui::DragValue::new(&mut h.residual_ratio)
                    .range(0.0..=1.0)
                    .speed(0.01),
            );
            if ui.button(tr("Remove")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        s.hinge_properties.remove(i);
    }
    if ui.button(tr("Add hinge property")).clicked() {
        let names: Vec<String> = s.hinge_properties.iter().map(|h| h.name.clone()).collect();
        s.hinge_properties.push(HingePropertyDef {
            name: unique_library_name("H", &names),
            my_knm: s.my_knm,
            mu_knm: s.mu_knm,
            theta_y: s.theta_y,
            theta_u: s.theta_u,
            residual_ratio: s.residual_ratio,
        });
    }
}

/// NL: Inelastic Material library editor (named concrete+steel
/// parameter sets for the fibre section) + the fibre reference.
fn inelastic_material_library_ui(ui: &mut egui::Ui, s: &mut NonlinearSettings) {
    theme::section_anchor(
        ui,
        "Inelastic Material",
        &["analysis.nonlinear.inelastic_materials"],
    );
    ui.label(theme::small(tr(
        "Inelastic Material (named fibre material sets, partial defaults)",
    )));
    ui.label(theme::small(tr(
        "A named set replaces the fibre section's embedded concrete/steel parameters (geometry stays); empty reference = embedded parameters. Dangling or duplicate names are refused by name at Apply/run.",
    )));
    let names: Vec<String> = s
        .inelastic_materials
        .iter()
        .map(|m| m.name.clone())
        .collect();
    theme::form_row(ui, 220.0, tr("Fibre material set"), |ui| {
        egui::ComboBox::from_id_salt("nl_fibre_material_set")
            .selected_text(if s.fibre.material_set.is_empty() {
                tr("Embedded parameters").to_string()
            } else {
                s.fibre.material_set.clone()
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut s.fibre.material_set,
                    String::new(),
                    tr("Embedded parameters"),
                );
                for name in &names {
                    ui.selectable_value(&mut s.fibre.material_set, name.clone(), name);
                }
            });
    });
    let mut remove: Option<usize> = None;
    for (i, m) in s.inelastic_materials.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Name"));
            ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(90.0));
            ui.label(tr("fck (MPa)"));
            ui.add(
                egui::DragValue::new(&mut m.fck_mpa)
                    .range(1.0..=200.0)
                    .speed(0.5),
            );
            ui.label(tr("Ec (GPa)"));
            ui.add(
                egui::DragValue::new(&mut m.ec_gpa)
                    .range(1.0..=100.0)
                    .speed(0.5),
            );
            ui.label("εc0");
            ui.add(
                egui::DragValue::new(&mut m.eps_c0)
                    .range(0.0001..=0.02)
                    .speed(0.0001),
            );
            ui.label("εcu");
            ui.add(
                egui::DragValue::new(&mut m.eps_cu)
                    .range(0.0001..=0.05)
                    .speed(0.0001),
            );
            ui.label(tr("ft (MPa)"));
            ui.add(
                egui::DragValue::new(&mut m.ft_mpa)
                    .range(0.0..=20.0)
                    .speed(0.1),
            );
            ui.label(tr("Confinement K"));
            ui.add(
                egui::DragValue::new(&mut m.confinement)
                    .range(1.0..=3.0)
                    .speed(0.05),
            );
            ui.label(tr("Concrete residual"));
            ui.add(
                egui::DragValue::new(&mut m.concrete_residual)
                    .range(0.0..=1.0)
                    .speed(0.01),
            );
            ui.label(tr("Tension factor"));
            ui.add(
                egui::DragValue::new(&mut m.tension_factor)
                    .range(1.0..=100.0)
                    .speed(0.5),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Steel fy (MPa)"));
            ui.add(
                egui::DragValue::new(&mut m.fy_mpa)
                    .range(50.0..=2000.0)
                    .speed(5.0),
            );
            ui.label(tr("Es (GPa)"));
            ui.add(
                egui::DragValue::new(&mut m.es_gpa)
                    .range(50.0..=300.0)
                    .speed(1.0),
            );
            ui.label(tr("Hardening ratio"));
            ui.add(
                egui::DragValue::new(&mut m.hardening_ratio)
                    .range(0.0..=0.5)
                    .speed(0.005),
            );
            ui.radio_value(&mut m.steel_model, 0, tr("Bilinear kinematic"));
            ui.radio_value(&mut m.steel_model, 1, "Menegotto-Pinto");
            if m.steel_model == 0 {
                ui.label(tr("Unloading degradation αun (0 = elastic, partial)"));
                ui.add(
                    egui::DragValue::new(&mut m.steel_unload_alpha)
                        .range(0.0..=2.0)
                        .speed(0.01),
                );
            }
            if m.steel_model == 1 {
                ui.label("R0");
                ui.add(
                    egui::DragValue::new(&mut m.mp_r0)
                        .range(1.0..=50.0)
                        .speed(0.5),
                );
                ui.label("a1");
                ui.add(
                    egui::DragValue::new(&mut m.mp_a1)
                        .range(0.0..=1.0)
                        .speed(0.01),
                );
            }
            if ui.button(tr("Remove")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        s.inelastic_materials.remove(i);
    }
    if ui
        .button(tr("Add material set (from fibre parameters)"))
        .clicked()
    {
        let name = unique_library_name("M", &names);
        s.inelastic_materials
            .push(InelasticMaterialDef::from_fibre(&name, &s.fibre));
    }
}

/// NL: Plastic Material library editor (named bilinear axial
/// materials + member assignment; P-M via hinge scaling, partial).
fn plastic_material_library_ui(ui: &mut egui::Ui, s: &mut NonlinearSettings) {
    theme::section_anchor(
        ui,
        "Plastic Material",
        &["analysis.nonlinear.plastic_materials"],
    );
    ui.label(theme::small(tr(
        "Plastic Material (named bilinear axial materials, partial)",
    )));
    ui.label(theme::small(tr(
        "Each assigned member's elastic axial stiffness becomes a bilinear axial spring (Ny = fy·A, hardening tangent, elastic unloading with residual plastic elongation). Bending stays elastic; hinge capacity couples to the axial force through the P-M scaling below; a fibre member cannot also be plastic (refused by name). Default fy = 355 MPa is a generic partial value.",
    )));
    let mut remove: Option<usize> = None;
    for (i, m) in s.plastic_materials.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Name"));
            ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(90.0));
            ui.label(tr("fy (MPa)"));
            ui.add(
                egui::DragValue::new(&mut m.fy_mpa)
                    .range(1.0..=2000.0)
                    .speed(5.0),
            );
            ui.label(tr("Hardening ratio Et/E"));
            ui.add(
                egui::DragValue::new(&mut m.hardening_ratio)
                    .range(0.0..=0.99)
                    .speed(0.005),
            );
            ui.label(tr("Unloading degradation αun (0 = elastic, partial)"));
            ui.add(
                egui::DragValue::new(&mut m.unload_alpha)
                    .range(0.0..=2.0)
                    .speed(0.01),
            );
            ui.label(tr("Model: bilinear kinematic"));
            if ui.button(tr("Remove")).clicked() {
                remove = Some(i);
            }
        });
        let mut remove_member: Option<usize> = None;
        for (j, id) in m.member_ids.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Member"));
                ui.add(egui::DragValue::new(id).range(0..=1_000_000));
                if ui.button(tr("Remove")).clicked() {
                    remove_member = Some(j);
                }
            });
        }
        if let Some(j) = remove_member {
            m.member_ids.remove(j);
        }
        if ui.button(tr("Add plastic member")).clicked() {
            m.member_ids.push(0);
        }
    }
    if let Some(i) = remove {
        s.plastic_materials.remove(i);
    }
    if ui.button(tr("Add plastic material")).clicked() {
        let names: Vec<String> = s.plastic_materials.iter().map(|m| m.name.clone()).collect();
        s.plastic_materials.push(PlasticMaterialDef {
            name: unique_library_name("P", &names),
            ..Default::default()
        });
    }
}

/// Fibre section dialog body (F2): section/material parameters,
/// assignment, and live M-phi / P-M / hysteresis-loop preview.
/// All defaults partial, every value editable; Apply persists into
/// `LoadsData::nonlinear` (one undo step), Reset restores defaults.
fn fibre_section_ui(ui: &mut egui::Ui, lw: f32, d: &mut AnalysisDraft) {
    ui.label(theme::small(tr(
        "Fibre (fiber) section: concrete Kent-Park parabola + descending branch with confinement factor (partial), steel bilinear kinematic or Menegotto-Pinto. Displacement-based fibre elements with Gauss-Lobatto integration and internal subdivision run in the Nonlinear dialog (and fibre pushover); shear/torsion stay elastic, no bond slip (partial). Defaults are generic partial values.",
    )));
    // Preview first (M-phi + hysteresis loop), parameters below:
    // the curves stay visible while the form scrolls.
    if d.fibre_preview_key.as_ref() != Some(&d.nl) {
        d.fibre_preview = Some(fibre_preview(&d.nl));
        d.fibre_preview_key = Some(d.nl.clone());
    }
    if let Some(Ok(p)) = &d.fibre_preview {
        ui.label(theme::small(trf!(
            "{} fibres, initial EI = {:.0} kN·m²",
            "{} 根纤维，初始 EI = {:.0} kN·m²",
            p.fibre_count,
            p.mphi_ei_knm2
        )));
        plot(ui, &p.mphi, None, p.mphi_yield, "φ (1/m)", "M (kN·m)");
        if let Some([phi, m]) = p.mphi_yield {
            ui.label(theme::small(trf!(
                "Yield: φy = {:.5} 1/m, My = {:.1} kN·m",
                "屈服：φy = {:.5} 1/m，My = {:.1} kN·m",
                phi,
                m
            )));
        }
        if let Some([phi, m]) = p.mphi_peak {
            ui.label(theme::small(trf!(
                "Peak: φ = {:.5} 1/m, M = {:.1} kN·m",
                "峰值：φ = {:.5} 1/m，M = {:.1} kN·m",
                phi,
                m
            )));
        }
        if let Some([phi, m]) = p.mphi_ultimate {
            ui.label(theme::small(trf!(
                "Ultimate (εcu): φu = {:.5} 1/m, Mu = {:.1} kN·m",
                "极限（εcu）：φu = {:.5} 1/m，Mu = {:.1} kN·m",
                phi,
                m
            )));
        }
        plot(ui, &p.loop_points, None, None, "θ (rad)", "M (kN·m)");
        ui.label(theme::small(trf!(
            "Hysteresis loop dissipated energy (last cycle): {:.1} J",
            "滞回环耗能（最后一圈）：{:.1} J",
            p.loop_energy_j
        )));
    }
    // NL: material-set names cloned before the fibre borrow.
    let material_set_names: Vec<String> =
        d.nl.inelastic_materials
            .iter()
            .map(|m| m.name.clone())
            .collect();
    let f = &mut d.nl.fibre;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Shape"));
        ui.radio_value(&mut f.shape, 0, tr("RC rectangle"));
        ui.radio_value(&mut f.shape, 1, tr("RC circle"));
        ui.radio_value(&mut f.shape, 2, tr("Steel I"));
        ui.radio_value(&mut f.shape, 3, tr("Steel box"));
        ui.radio_value(&mut f.shape, 4, tr("Steel tube"));
    });
    theme::num_range_row(
        ui,
        lw,
        "Depth / diameter (mm)",
        &mut f.depth_mm,
        10.0..=10000.0,
    );
    theme::num_range_row(ui, lw, "Width (mm)", &mut f.width_mm, 10.0..=10000.0);
    if f.shape <= 1 {
        theme::num_range_row(
            ui,
            lw,
            "Cover to bar centre (mm)",
            &mut f.cover_mm,
            0.0..=500.0,
        );
        theme::num_range_row(ui, lw, "Bar diameter (mm)", &mut f.bar_dia_mm, 0.0..=100.0);
        if f.shape == 0 {
            theme::int_range_row(
                ui,
                lw,
                "Bars per layer (top/bottom)",
                &mut f.bars_layer,
                0..=50,
            );
            theme::int_range_row(ui, lw, "Side bars per side", &mut f.bars_side, 0..=50);
        } else {
            theme::int_range_row(ui, lw, "Ring bars", &mut f.bars_ring, 0..=100);
        }
    } else {
        theme::num_range_row(
            ui,
            lw,
            "Flange / wall thickness (mm)",
            &mut f.flange_t_mm,
            1.0..=500.0,
        );
        theme::num_range_row(
            ui,
            lw,
            "Web / side thickness (mm)",
            &mut f.web_t_mm,
            1.0..=500.0,
        );
    }
    theme::int_range_row(ui, lw, "Grid divisions (depth)", &mut f.grid_y, 1..=100);
    theme::int_range_row(ui, lw, "Grid divisions (width)", &mut f.grid_z, 1..=100);
    theme::int_range_row(ui, lw, "Gauss-Lobatto points", &mut f.ip_count, 2..=12);
    theme::int_range_row(
        ui,
        lw,
        "Sub-elements per member",
        &mut f.sub_elements,
        1..=16,
    );
    ui.separator();
    {
        theme::form_row(ui, lw, tr("Inelastic material set"), |ui| {
            egui::ComboBox::from_id_salt("fibre_material_set")
                .selected_text(if f.material_set.is_empty() {
                    tr("Embedded parameters").to_string()
                } else {
                    f.material_set.clone()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut f.material_set,
                        String::new(),
                        tr("Embedded parameters"),
                    );
                    for name in &material_set_names {
                        ui.selectable_value(&mut f.material_set, name.clone(), name);
                    }
                });
        });
        if !f.material_set.is_empty() {
            ui.label(theme::small(tr(
                "A named inelastic-material set is selected: the embedded concrete/steel parameters below do not apply (edit the set in the Nonlinear dialog).",
            )));
        }
    }
    ui.label(theme::small(tr("Concrete (partial defaults)")));
    theme::num_range_row(ui, lw, "fck (MPa)", &mut f.fck_mpa, 1.0..=200.0);
    theme::num_range_row(ui, lw, "Ec (GPa)", &mut f.ec_gpa, 1.0..=100.0);
    theme::num_range_row(ui, lw, "εc0 (peak strain)", &mut f.eps_c0, 0.0001..=0.02);
    theme::num_range_row(
        ui,
        lw,
        "εcu (ultimate strain)",
        &mut f.eps_cu,
        0.0001..=0.05,
    );
    theme::num_range_row(ui, lw, "ft (MPa)", &mut f.ft_mpa, 0.0..=20.0);
    theme::num_range_row(
        ui,
        lw,
        "Confinement factor K (partial)",
        &mut f.confinement,
        1.0..=3.0,
    );
    theme::num_range_row(
        ui,
        lw,
        "Residual stress ratio",
        &mut f.concrete_residual,
        0.0..=1.0,
    );
    theme::num_range_row(
        ui,
        lw,
        "Tension softening factor",
        &mut f.tension_factor,
        1.0..=100.0,
    );
    ui.separator();
    ui.label(theme::small(tr("Steel (partial defaults)")));
    theme::num_range_row(ui, lw, "fy (MPa)", &mut f.fy_mpa, 50.0..=2000.0);
    theme::num_range_row(ui, lw, "Es (GPa)", &mut f.es_gpa, 50.0..=300.0);
    theme::num_range_row(
        ui,
        lw,
        "Hardening ratio b",
        &mut f.hardening_ratio,
        0.0..=0.5,
    );
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut f.steel_model, 0, tr("Bilinear kinematic"));
        ui.radio_value(&mut f.steel_model, 1, "Menegotto-Pinto");
    });
    if f.steel_model == 1 {
        theme::num_range_row(ui, lw, "Menegotto-Pinto R0", &mut f.mp_r0, 1.0..=50.0);
        theme::num_range_row(ui, lw, "Isotropic hardening a1", &mut f.mp_a1, 0.0..=1.0);
    } else {
        theme::num_range_row(
            ui,
            lw,
            "Steel unloading degradation αun (0 = elastic, partial)",
            &mut f.steel_unload_alpha,
            0.0..=2.0,
        );
    }
    ui.separator();
    ui.label(theme::small(tr("Assignment")));
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut f.assign_mode, 0, tr("Off"));
        ui.radio_value(&mut f.assign_mode, 1, tr("All members"));
        ui.radio_value(&mut f.assign_mode, 2, tr("Selected members"));
    });
    if f.assign_mode == 2 {
        let mut remove_fibre: Option<usize> = None;
        for (i, id) in f.member_ids.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Member"));
                ui.add(egui::DragValue::new(id).range(0..=1_000_000));
                if ui.button(tr("Remove")).clicked() {
                    remove_fibre = Some(i);
                }
            });
        }
        if let Some(i) = remove_fibre {
            f.member_ids.remove(i);
        }
        if ui.button(tr("Add fibre member")).clicked() {
            f.member_ids.push(0);
        }
    }
    ui.separator();
    ui.label(theme::small(tr("Hinge hysteresis preview (partial)")));
    let h = &mut d.nl.hysteresis;
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut h.model, 0, tr("Backbone (no hysteresis)"));
        ui.radio_value(&mut h.model, 1, tr("Bilinear kinematic"));
        ui.radio_value(&mut h.model, 2, "Clough");
        ui.radio_value(&mut h.model, 3, "Takeda");
    });
    if h.model >= 2 {
        theme::num_range_row(ui, lw, "Unloading degradation α", &mut h.alpha, 0.0..=2.0);
    }
    if h.model == 1 {
        theme::num_range_row(
            ui,
            lw,
            "Bilinear unloading degradation αun (0 = elastic, partial)",
            &mut h.unload_alpha,
            0.0..=2.0,
        );
    }
    if h.model == 3 {
        theme::num_range_row(ui, lw, "Pinching θ ratio", &mut h.pinch_theta, 0.0..=1.0);
        theme::num_range_row(ui, lw, "Pinching M ratio", &mut h.pinch_moment, 0.0..=1.0);
    }
    theme::num_range_row(
        ui,
        lw,
        "Loop amplitude (×θy)",
        &mut h.loop_amplitude_ratio,
        0.5..=20.0,
    );
    ui.separator();
    ui.label(theme::small(tr("Moment-curvature preview")));
    theme::num_range_row(
        ui,
        lw,
        "Axial force N (kN, tension +)",
        &mut d.nl.fibre.mphi_axial_kn,
        -1.0e6..=1.0e6,
    );
    theme::num_range_row(
        ui,
        lw,
        "φ max (1/m)",
        &mut d.nl.fibre.mphi_phi_max,
        0.001..=1.0,
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Bending axis"));
        ui.radio_value(&mut d.nl.fibre.mphi_axis, 2, "z");
        ui.radio_value(&mut d.nl.fibre.mphi_axis, 1, "y");
    });
    // P-M preview at the end (M-phi + loop are at the top).
    match &d.fibre_preview {
        Some(Ok(p)) => {
            plot(ui, &p.pm, None, p.pm_balanced, "N (kN)", "M (kN·m)");
            ui.label(theme::small(trf!(
                "P-M: N compression = {:.0} kN, N tension = {:.0} kN{}",
                "P-M：轴压 N = {:.0} kN，轴拉 N = {:.0} kN{}",
                p.pm_n_compression_kn,
                p.pm_n_tension_kn,
                match p.pm_balanced {
                    Some([n, m]) => trf!(
                        ", balanced N = {:.0} kN, M = {:.1} kN·m",
                        "，界限 N = {:.0} kN，M = {:.1} kN·m",
                        n,
                        m
                    ),
                    None => String::new(),
                }
            )));
            for w in &p.warnings {
                ui.colored_label(ui.visuals().warn_fg_color, w);
            }
        }
        Some(Err(e)) => {
            ui.colored_label(ui.visuals().error_fg_color, e.clone());
        }
        None => {}
    }
}

/// PP2a: build the spectrum cache from the last time-history output
/// (linear or nonlinear) and the draft FFT / floor settings.
fn compute_spectrum_cache(
    app: &ViewportApp,
    th: &apus::analysis_round::ThSettings,
    key: u64,
) -> Option<SpectrumCache> {
    use apus::signal::{
        FftOptions, ThChannel, ThHistories, amplitude_spectrum, peak_stats, period_grid,
        sdof_response_spectrum,
    };
    // X2 staleness: only a current-revision time-history result
    // feeds the spectrum; a stale one yields no cache (the dialog
    // shows the outdated banner instead).
    let revision = app.project.model.as_ref().map(|m| m.revision());
    let output = app.analysis_round.current_time_history(revision)?;
    let (hist, node, dir) = match output {
        AnalysisRoundOutput::TimeHistory {
            result, node, dir, ..
        } => (
            ThHistories {
                times: &result.times,
                disp: &result.disp,
                vel: &result.vel,
                accel: &result.accel,
                ground_accel: &result.ground_accel,
                base_shear: &result.base_shear,
                force_channels: &result.force_channels,
            },
            *node,
            *dir,
        ),
        AnalysisRoundOutput::NonlinearTimeHistory { output, node, dir } => {
            let r = &output.result;
            (
                ThHistories {
                    times: &r.times,
                    disp: &r.disp,
                    vel: &r.vel,
                    accel: &r.accel,
                    ground_accel: &r.ground_accel,
                    base_shear: &r.base_shear,
                    force_channels: &r.force_channels,
                },
                *node,
                *dir,
            )
        }
        _ => return None,
    };
    let dt = hist.dt();
    let channel = ThChannel::ALL
        .get(th.fft_channel as usize)
        .copied()
        .unwrap_or(ThChannel::AccelAbs);
    let samples = hist.channel(channel, node, dir);
    let spec = amplitude_spectrum(
        &samples,
        dt,
        FftOptions {
            hann: th.fft_hann,
            demean: th.fft_demean,
        },
    )?;
    let full: Vec<[f64; 2]> = spec
        .freqs
        .iter()
        .zip(&spec.amps)
        .map(|(&f, &a)| [f, a])
        .collect();
    let stats: Vec<_> = ThChannel::ALL
        .iter()
        .filter_map(|&ch| peak_stats(&hist.channel(ch, node, dir)).map(|st| (ch, st)))
        .collect();
    let abs_accel = hist.channel(ThChannel::AccelAbs, node, dir);
    let periods = period_grid(th.floor_t_min, th.floor_t_max, th.floor_count as usize);
    let floor = sdof_response_spectrum(&abs_accel, dt, &periods, th.floor_zeta);
    let floor_peak = floor
        .iter()
        .max_by(|a, b| a.sa_abs.total_cmp(&b.sa_abs))
        .map(|p| (p.period, p.sa_abs));
    let mut csv = String::from("freq_hz,amplitude\n");
    for p in &full {
        csv.push_str(&format!("{:.6},{:.8e}\n", p[0], p[1]));
    }
    csv += "\nperiod_s,sa_abs_m_s2,sd_m,sv_m_s\n";
    for p in &floor {
        csv.push_str(&format!(
            "{:.6},{:.8e},{:.8e},{:.8e}\n",
            p.period, p.sa_abs, p.sd, p.sv
        ));
    }
    Some(SpectrumCache {
        key,
        series: decimate_max(&full, 1600),
        peak: spec.peak(),
        n_samples: spec.n_samples,
        n_fft: spec.n_fft,
        dt,
        channel,
        node,
        dir,
        has_excitation: hist.has_excitation(),
        stats,
        floor_series: floor.iter().map(|p| [p.period.log10(), p.sa_abs]).collect(),
        floor_peak,
        csv,
    })
}

/// Commit the point-list text into the selected function draft.
/// Parse / ordering errors are returned, never silently fixed.
fn commit_fn_points(d: &mut AnalysisDraft) -> Result<(), String> {
    if d.fn_points_for == 0 {
        return Ok(());
    }
    let pts = parse_points_text(&d.fn_points)?;
    if let Some(f) = d
        .dynamic
        .functions
        .iter_mut()
        .find(|f| f.id == d.fn_points_for)
    {
        let old = std::mem::replace(&mut f.points, pts);
        if let Err(e) = f.validate() {
            f.points = old;
            return Err(e);
        }
    }
    Ok(())
}

/// TH1a time-function library dialog body: embedded polylines with
/// unit + outside-interval behaviour, preview with visible tails,
/// record import into the library (unit chosen at import).
fn time_functions_ui(ui: &mut egui::Ui, lw: f32, d: &mut AnalysisDraft) {
    theme::section_anchor(
        ui,
        "Time History Functions",
        &["analysis.time_history.functions"],
    );
    ui.label(theme::small(trf!(
        "Named time functions stored embedded in the project (ground records included — no external file). Dimensionless functions scale dynamic nodal loads; g / m/s² functions are ground-acceleration histories. Outside the defined interval the value is zero (default) or held — the preview draws both tails. Points must strictly increase in time; nothing is sorted automatically (partial: Civil NX native function layout unverified).",
        "命名时间函数内嵌保存在项目中（地面记录亦然——不依赖外部文件）。无量纲函数缩放动力节点荷载；g / m/s² 函数为地面加速度历程。区间外取零（默认）或保持端值——预览会画出两端尾部。点列时刻必须严格递增，不会自动排序（partial：Civil NX 原生函数格式未核实）。"
    )));
    // Function list + add/delete.
    let mut select: Option<u32> = None;
    ui.horizontal_wrapped(|ui| {
        for f in &d.dynamic.functions {
            let label = format!("{} ({})", f.name, f.unit.token());
            if ui.selectable_label(d.fn_sel == f.id, label).clicked() {
                select = Some(f.id);
            }
        }
        if ui.button(trf!("+ Add function", "+ 新增函数")).clicked() {
            match commit_fn_points(d) {
                Ok(()) => {
                    let id = d.dynamic.alloc_function_id();
                    let mut name = format!("Function {id}");
                    let mut k = 1;
                    while d.dynamic.function_by_name(&name).is_some() {
                        k += 1;
                        name = format!("Function {id}-{k}");
                    }
                    d.dynamic.functions.push(TimeFunction {
                        id,
                        name,
                        unit: TimeFunctionUnit::Dimensionless,
                        outside: OutsideInterval::Zero,
                        points: vec![[0.0, 0.0], [1.0, 1.0], [2.0, 0.0]],
                        source: String::new(),
                    });
                    select = Some(id);
                    d.error = None;
                }
                Err(e) => d.error = Some(e),
            }
        }
    });
    if let Some(id) = select
        && id != d.fn_sel
    {
        match commit_fn_points(d) {
            Ok(()) => {
                d.fn_sel = id;
                d.fn_points_for = id;
                d.fn_points = d
                    .dynamic
                    .function(id)
                    .map_or_else(String::new, |f| points_text(&f.points));
                d.error = None;
            }
            Err(e) => d.error = Some(e),
        }
    }
    if d.dynamic.functions.is_empty() {
        ui.label(theme::small(trf!(
            "No time functions yet — add one, or import a ground record below.",
            "尚无时间函数——请新增，或在下方导入地面记录。"
        )));
    }
    // Selected function editor.
    let sel = d.fn_sel;
    let mut delete = false;
    if let Some(f) = d.dynamic.functions.iter_mut().find(|f| f.id == sel) {
        theme::form_row(ui, lw, trf!("Name", "名称"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(220.0));
            if ui.button(trf!("Delete", "删除")).clicked() {
                delete = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Unit", "单位"));
            for unit in [
                TimeFunctionUnit::Dimensionless,
                TimeFunctionUnit::G,
                TimeFunctionUnit::Mps2,
            ] {
                ui.radio_value(&mut f.unit, unit, trs(unit.label()));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Outside interval", "区间外"));
            for outside in [OutsideInterval::Zero, OutsideInterval::Hold] {
                ui.radio_value(&mut f.outside, outside, trs(outside.label()));
            }
        });
        if !f.source.is_empty() {
            ui.label(theme::small(trf!(
                "Source: {}",
                "来源：{}",
                f.source.clone()
            )));
        }
        ui.label(theme::small(trf!(
            "Points, one 't, value' per line (value in the unit above):",
            "点列，每行一个“t, value”（value 为上方所选单位）："
        )));
        ui.add(
            egui::TextEdit::multiline(&mut d.fn_points)
                .desired_width(560.0)
                .desired_rows(8)
                .font(egui::TextStyle::Monospace),
        );
        // Preview from the text when it parses, else stored points;
        // tails extend 25% past both ends so hold vs zero is visible.
        let pts = parse_points_text(&d.fn_points).unwrap_or_else(|_| f.points.clone());
        if pts.len() >= 2 {
            let (t0, t1) = (pts[0][0], pts[pts.len() - 1][0]);
            let span = (t1 - t0).max(0.1);
            let mut preview_fn = f.clone();
            preview_fn.points = pts;
            let series: Vec<[f64; 2]> = (0..=120)
                .map(|i| {
                    let t = t0 - 0.25 * span + 1.5 * span * i as f64 / 120.0;
                    [t, preview_fn.value_at(t)]
                })
                .collect();
            plot(ui, &series, None, None, "t (s)", trs(f.unit.label()));
            let (peak, t_peak) = preview_fn.peak();
            ui.label(theme::small(trf!(
                "{} point(s), t = {:.3}..{:.3} s, peak {:.4} at t = {:.3} s{}",
                "{} 个点，t = {:.3}..{:.3} s，峰值 {:.4}（t = {:.3} s）{}",
                preview_fn.points.len(),
                t0,
                t1,
                peak,
                t_peak,
                match preview_fn.min_spacing() {
                    Some(sp) => trf!(", shortest spacing {:.4} s", "，最短点距 {:.4} s", sp),
                    None => String::new(),
                }
            )));
        }
    }
    if delete {
        let refs = d.dynamic.function_refs(sel) + usize::from(d.data.th.ground_function == sel);
        if refs > 0 {
            d.error = Some(trf!(
                "function is referenced by {} dynamic/time-varying load(s) / the ground-motion selection — remove those first",
                "该函数被 {} 个动力/时变荷载/地面运动选择引用——请先移除引用",
                refs
            ));
        } else {
            d.dynamic.functions.retain(|f| f.id != sel);
            d.fn_sel = d.dynamic.functions.first().map_or(0, |f| f.id);
            d.fn_points_for = d.fn_sel;
            d.fn_points = d
                .dynamic
                .functions
                .first()
                .map_or_else(String::new, |f| points_text(&f.points));
            d.error = None;
        }
    }
    ui.separator();
    ui.strong(trf!(
        "Import ground record into the library",
        "将地面记录导入函数库"
    ));
    ui.label(theme::small(trf!(
        "CSV/txt, one column (accel; dt from the Time History dialog) or two columns (time, accel). Non-uniform sampling is kept as-is and reported; the unit must be chosen here — it is stored with the function.",
        "CSV/txt，单列（加速度；dt 取时程对话框）或两列（时间、加速度）。非均匀采样原样保留并报告；单位须在此选择并随函数保存。"
    )));
    theme::form_row(ui, lw, trf!("Record path", "记录路径"), |ui| {
        ui.add(egui::TextEdit::singleline(&mut d.import_path).desired_width(380.0));
    });
    theme::form_row(ui, lw, trf!("Function name", "函数名"), |ui| {
        ui.add(egui::TextEdit::singleline(&mut d.import_name).desired_width(220.0));
        ui.label(trf!("(empty = file name)", "（空 = 文件名）"));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Record unit", "记录单位"));
        for unit in [TimeFunctionUnit::G, TimeFunctionUnit::Mps2] {
            ui.radio_value(&mut d.import_unit, unit, trs(unit.label()));
        }
        if ui.button(trf!("Import", "导入")).clicked() {
            match commit_fn_points(d).and_then(|()| {
                let text = std::fs::read_to_string(&d.import_path)
                    .map_err(|e| trf!("read failed: {e}", "读取失败：{e}"))?;
                parse_record_detailed(&text, d.data.th.dt)
            }) {
                Ok(rec) => {
                    let base = if d.import_name.trim().is_empty() {
                        std::path::Path::new(&d.import_path)
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "Ground record".to_string())
                    } else {
                        d.import_name.trim().to_string()
                    };
                    let mut name = base.clone();
                    let mut k = 1;
                    while d.dynamic.function_by_name(&name).is_some() {
                        k += 1;
                        name = format!("{base}-{k}");
                    }
                    let id = d.dynamic.alloc_function_id();
                    d.dynamic.functions.push(TimeFunction {
                        id,
                        name: name.clone(),
                        unit: d.import_unit,
                        outside: OutsideInterval::Zero,
                        points: rec.points,
                        source: d.import_path.clone(),
                    });
                    d.fn_sel = id;
                    d.fn_points_for = id;
                    d.fn_points = d
                        .dynamic
                        .function(id)
                        .map_or_else(String::new, |f| points_text(&f.points));
                    d.error = None;
                    d.message = Some(trf!(
                        "Imported '{}' ({} points){} — Apply settings to save it into the project",
                        "已导入“{}”({} 个点）{}——点“应用设置”保存到项目",
                        name,
                        rec.accel.len(),
                        if rec.warnings.is_empty() {
                            String::new()
                        } else {
                            format!("; {}", rec.warnings.join("; "))
                        }
                    ));
                }
                Err(e) => d.error = Some(e),
            }
        }
    });
}

/// TH1a Dynamic Nodal Loads dialog body (registry 759, partial):
/// node + 6-component amplitude (global axes) × factor × time
/// function; several loads may use different functions.
fn dynamic_loads_ui(ui: &mut egui::Ui, lw: f32, d: &mut AnalysisDraft, node_ids: &[u32]) {
    theme::section_anchor(ui, "Dynamic Nodal Loads", &["analysis.dynamic_nodal_loads"]);
    ui.label(theme::small(trf!(
        "Dynamic nodal load = amplitude components (global axes) × factor × dimensionless time function. Loads on different functions superpose in the time-history solver (direct / modal / nonlinear) and can act together with ground excitation. Arrival time (s, default 0): exactly zero before it (never the outside=HOLD value), function shifted — time history only, harmonic warns it does not participate. Phase (degrees, default 0): harmonic only, ground reference phase 0, positive = load leads. Partial: Civil NX native layout unverified, plate/solid-node loads unvalidated. Time history does not enter load combinations and does not run inside construction stages.",
        "动力节点荷载 = 幅值分量（全局轴）× 系数 × 无量纲时间函数。不同函数的荷载在时程求解器（直接/振型/非线性）中叠加，并可与地面激励同时作用。到达时间（s，默认 0）：到达前严格为零（绝不取区间外保持值）、函数平移——仅时程，谐响应会警告不参与。相位（度，默认 0）：仅谐响应，地面参考相位 0，正值 = 荷载超前。Partial：Civil NX 原生格式未核实，板/实体节点荷载未验证。时程不进荷载组合、不在施工阶段内运行。"
    )));
    let dimless: Vec<(u32, String)> = d
        .dynamic
        .functions
        .iter()
        .filter(|f| !f.unit.is_acceleration())
        .map(|f| (f.id, f.name.clone()))
        .collect();
    if dimless.is_empty() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            trf!(
                "No dimensionless time function yet — define one in Time History Functions first.",
                "尚无无量纲时间函数——请先在“时程函数”中定义。"
            ),
        );
    }
    let mut delete: Option<u32> = None;
    for load in &mut d.dynamic.loads {
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("#{}", load.id));
                ui.checkbox(&mut load.enabled, trf!("Enabled", "启用"));
                ui.label(trf!("Node", "节点"));
                ui.add(egui::DragValue::new(&mut load.node).range(0..=1_000_000));
                if !node_ids.contains(&load.node) {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        trf!("node does not exist", "节点不存在"),
                    );
                }
                ui.label(trf!("Function", "函数"));
                egui::ComboBox::from_id_salt(("dyn_load_fn", load.id))
                    .selected_text(
                        dimless
                            .iter()
                            .find(|(id, _)| *id == load.function)
                            .map(|(_, n)| n.clone())
                            .unwrap_or_else(|| format!("#{}", load.function)),
                    )
                    .show_ui(ui, |ui| {
                        for (id, name) in &dimless {
                            ui.selectable_value(&mut load.function, *id, name);
                        }
                    });
                ui.label(trf!("Factor", "系数"));
                ui.add(
                    egui::DragValue::new(&mut load.factor)
                        .range(-1.0e6..=1.0e6)
                        .speed(0.01),
                );
                if ui.button(trf!("Delete", "删除")).clicked() {
                    delete = Some(load.id);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(trf!("Arrival (s)", "到达时间 (s)"));
                ui.add(
                    egui::DragValue::new(&mut load.arrival)
                        .range(0.0..=1.0e6)
                        .speed(0.01),
                );
                if ui.small_button(trf!("Reset", "重置")).clicked() {
                    load.arrival = 0.0;
                }
                ui.label(trf!("Phase (deg, harmonic)", "相位（度，谐响应）"));
                ui.add(
                    egui::DragValue::new(&mut load.phase_deg)
                        .range(-3600.0..=3600.0)
                        .speed(1.0),
                );
                if ui.small_button(trf!("Reset", "重置")).clicked() {
                    load.phase_deg = 0.0;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (i, label) in ["Fx", "Fy", "Fz", "Mx", "My", "Mz"].iter().enumerate() {
                    ui.label(format!("{label} ({})", if i < 3 { "kN" } else { "kN·m" }));
                    let mut v = load.components[i] / 1000.0;
                    if ui
                        .add(
                            egui::DragValue::new(&mut v)
                                .range(-1.0e9..=1.0e9)
                                .speed(0.1),
                        )
                        .changed()
                    {
                        load.components[i] = v * 1000.0;
                    }
                }
            });
        });
    }
    if let Some(id) = delete {
        d.dynamic.loads.retain(|l| l.id != id);
    }
    if ui
        .button(trf!("+ Add dynamic nodal load", "+ 新增动力节点荷载"))
        .clicked()
    {
        if let Some((fid, _)) = dimless.first() {
            let id = d.dynamic.alloc_load_id();
            d.dynamic.loads.push(DynamicNodalLoad {
                id,
                node: node_ids.first().copied().unwrap_or(0),
                function: *fid,
                factor: 1.0,
                components: [0.0; 6],
                enabled: true,
                arrival: 0.0,
                phase_deg: 0.0,
            });
            d.error = None;
        } else {
            d.error = Some(trf!(
                "define a dimensionless time function first",
                "请先定义无量纲时间函数"
            ));
        }
    }
    let _ = lw;
}

/// Borrowed histories + summary of a time-history-family output
/// (TH1b result functions read either run kind).
fn th_histories(output: &AnalysisRoundOutput) -> (Option<apus::signal::ThHistories<'_>>, String) {
    use apus::signal::ThHistories;
    match output {
        AnalysisRoundOutput::TimeHistory { result, .. } => (
            Some(ThHistories {
                times: &result.times,
                disp: &result.disp,
                vel: &result.vel,
                accel: &result.accel,
                ground_accel: &result.ground_accel,
                base_shear: &result.base_shear,
                force_channels: &result.force_channels,
            }),
            result.summary.clone(),
        ),
        AnalysisRoundOutput::NonlinearTimeHistory { output, .. } => {
            let r = &output.result;
            (
                Some(ThHistories {
                    times: &r.times,
                    disp: &r.disp,
                    vel: &r.vel,
                    accel: &r.accel,
                    ground_accel: &r.ground_accel,
                    base_shear: &r.base_shear,
                    force_channels: &r.force_channels,
                }),
                output.warnings.first().cloned().unwrap_or_default(),
            )
        }
        _ => (None, String::new()),
    }
}

/// TH1b Time Varying Static Loads editor (registry 760, partial),
/// inside the Time History dialog (no separate command): static
/// case × factor × dimensionless function, function = total
/// history from the zero initial state.
fn time_varying_ui(
    ui: &mut egui::Ui,
    lw: f32,
    dynamic: &mut DynamicLoadData,
    error: &mut Option<String>,
    cases: &[(u32, String)],
) {
    theme::section_anchor(
        ui,
        "Time Varying Static Loads",
        &["analysis.time_history.time_varying"],
    );
    ui.label(theme::small(trf!(
        "Time varying static load = whole static load case × factor × dimensionless time function. The function is the total load history from the zero initial state (a non-zero first ordinate applies the case suddenly — it is not an increment on a balanced static state). Arrival time (s, default 0): exactly zero before it, function shifted. The pattern includes nodal loads, member-load equivalent nodal loads, plate/solid surface loads and the case self weight when on; specified displacements do not enter it (partial). Superposes with ground excitation and dynamic nodal loads; not in load combinations or construction stages.",
        "时变静力荷载 = 整个静力工况 × 系数 × 无量纲时间函数。函数为从零初值出发的总荷载历程（首值非零即突加工况荷载——不是平衡静力态上的增量）。到达时间（s，默认 0）：到达前严格为零、函数平移。pattern 含节点荷载、梁荷载等效节点力、板/实体面荷载及工况自重（开启时）；支座强制位移不进入（partial）。与地面激励、动力节点荷载叠加；不进荷载组合、不在施工阶段内运行。"
    )));
    let dimless: Vec<(u32, String)> = dynamic
        .functions
        .iter()
        .filter(|f| !f.unit.is_acceleration())
        .map(|f| (f.id, f.name.clone()))
        .collect();
    if dimless.is_empty() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            trf!(
                "No dimensionless time function yet — define one in Time History Functions first.",
                "尚无无量纲时间函数——请先在“时程函数”中定义。"
            ),
        );
    }
    let mut delete: Option<u32> = None;
    for load in &mut dynamic.time_varying {
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("#{}", load.id));
                ui.checkbox(&mut load.enabled, trf!("Enabled", "启用"));
                ui.label(trf!("Load case", "荷载工况"));
                egui::ComboBox::from_id_salt(("tv_case", load.id))
                    .selected_text(
                        cases
                            .iter()
                            .find(|(id, _)| *id == load.case)
                            .map(|(_, n)| n.clone())
                            .unwrap_or_else(|| format!("#{}", load.case)),
                    )
                    .show_ui(ui, |ui| {
                        for (id, name) in cases {
                            ui.selectable_value(&mut load.case, *id, name);
                        }
                    });
                ui.label(trf!("Function", "函数"));
                egui::ComboBox::from_id_salt(("tv_fn", load.id))
                    .selected_text(
                        dimless
                            .iter()
                            .find(|(id, _)| *id == load.function)
                            .map(|(_, n)| n.clone())
                            .unwrap_or_else(|| format!("#{}", load.function)),
                    )
                    .show_ui(ui, |ui| {
                        for (id, name) in &dimless {
                            ui.selectable_value(&mut load.function, *id, name);
                        }
                    });
                ui.label(trf!("Factor", "系数"));
                ui.add(
                    egui::DragValue::new(&mut load.factor)
                        .range(-1.0e6..=1.0e6)
                        .speed(0.01),
                );
                ui.label(trf!("Arrival (s)", "到达时间 (s)"));
                ui.add(
                    egui::DragValue::new(&mut load.arrival)
                        .range(0.0..=1.0e6)
                        .speed(0.01),
                );
                if ui.small_button(trf!("Reset", "重置")).clicked() {
                    load.arrival = 0.0;
                }
                if ui.button(trf!("Delete", "删除")).clicked() {
                    delete = Some(load.id);
                }
            });
        });
    }
    if let Some(id) = delete {
        dynamic.time_varying.retain(|l| l.id != id);
    }
    if ui
        .button(trf!("+ Add time varying static load", "+ 新增时变静力荷载"))
        .clicked()
    {
        if let (Some((fid, _)), Some((cid, _))) = (dimless.first(), cases.first()) {
            let id = dynamic.alloc_time_varying_id();
            dynamic.time_varying.push(TimeVaryingStaticLoad {
                id,
                case: *cid,
                function: *fid,
                factor: 1.0,
                enabled: true,
                arrival: 0.0,
            });
            *error = None;
        } else {
            *error = Some(trf!(
                "define a dimensionless time function and a load case first",
                "请先定义无量纲时间函数与荷载工况"
            ));
        }
    }
    let _ = lw;
}

/// TH1b Result Functions + Concurrent Result Groups dialog
/// (registry 762/763, partial): displacement-class channels only
/// (internal-force histories are not stored), peaks and
/// concurrent values at the governing peak instant, curve of
/// the selected function, CSV export from the footer.
fn result_functions_ui(
    ui: &mut egui::Ui,
    lw: f32,
    d: &mut AnalysisDraft,
    node_ids: &[u32],
    member_ids: &[u32],
    gl_ids: &[u32],
    member_geom: &[(u32, [f64; 3], [f64; 3])],
    output: &Option<AnalysisRoundOutput>,
) {
    theme::section_anchor(
        ui,
        "Define Result Functions",
        &["analysis.result_functions"],
    );
    ui.label(theme::small(trf!(
        "Named result functions read displacement / velocity / acceleration (relative or absolute) / base-shear histories of the last time-history run. Force channels (member local N/Vy/Vz/T/My/Mz at the i/j end, reaction global Fx..Mz with the dynamic-equilibrium definition R = K*u + C*v + M*a_abs - f_ext reconciling with base shear, general-link local force) are recorded at run time for channels defined before the run only (cap in the Time History settings, default 200; over-cap runs are refused) — a force channel defined or re-pointed after a run shows a rerun hint, never an on-demand recovery. Plate/solid internal-force histories are not recorded (partial); rigid general-link and nonlinear general-link channels are explicitly unavailable. Rotational absolute acceleration equals relative (ground rotation is not stored). Concurrent groups read every member at the governing function's peak instant — one instant, never spliced peaks; distinct from the moving-load concurrent groups. Editing definitions and Apply bumps the model revision and invalidates the old result — run again after applying.",
        "命名结果函数读取最近一次时程运行的位移/速度/加速度（相对或绝对）/基底剪力历程。内力通道（构件局部 N/Vy/Vz/T/My/Mz 于 i/j 端；反力为整体坐标 Fx..Mz，动力平衡口径 R = K*u + C*v + M*a_abs - f_ext，可与基底剪力对账；一般连接为连接局部力）仅对运行前已定义的通道在运行期记录（上限见时程设置，默认 200，超限拒绝运行）——运行后新增/改指的内力通道会提示重跑，绝不现算冒充。板/实体内力时程未记录（partial）；刚性一般连接与非线性一般连接通道显式不可用。转动绝对加速度等于相对加速度（地面转动未存储）。并发组在主控函数峰值时刻读取全部成员——同一瞬时，绝不拼接各自峰值；与移动荷载并发组不同域。编辑定义并“应用设置”会 bump 模型 revision 并使旧结果失效——应用后请重新运行。"
    )));
    // Definition list.
    let mut delete_rf: Option<u32> = None;
    for f in &mut d.dynamic.result_functions {
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut d.rf_sel, f.id, format!("#{}", f.id));
                ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(140.0));
                egui::ComboBox::from_id_salt(("rf_channel", f.id))
                    .selected_text(trs(f.channel.label()))
                    .show_ui(ui, |ui| {
                        for ch in ResultChannel::ALL {
                            if ui
                                .selectable_value(&mut f.channel, ch, trs(ch.label()))
                                .changed()
                            {
                                match ch {
                                    ResultChannel::BaseShear => {
                                        f.node = 0;
                                        f.member = 0;
                                        if f.dir > 2 {
                                            f.dir = 0;
                                        }
                                    }
                                    ResultChannel::MemberForce => {
                                        f.node = 0;
                                        if !member_ids.contains(&f.member) {
                                            f.member = member_ids.first().copied().unwrap_or(0);
                                        }
                                    }
                                    ResultChannel::GeneralLinkForce => {
                                        f.node = 0;
                                        if !gl_ids.contains(&f.member) {
                                            f.member = gl_ids.first().copied().unwrap_or(0);
                                        }
                                    }
                                    ResultChannel::Reaction => {
                                        f.member = 0;
                                        if !node_ids.contains(&f.node) {
                                            f.node = node_ids.first().copied().unwrap_or(0);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    });
                match f.channel {
                    ResultChannel::MemberForce => {
                        ui.label(trf!("Element", "单元"));
                        ui.add(egui::DragValue::new(&mut f.member).range(0..=1_000_000));
                        if !member_ids.contains(&f.member) {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                trf!("element does not exist", "单元不存在"),
                            );
                        }
                        egui::ComboBox::from_id_salt(("rf_end", f.id))
                            .selected_text(if f.end == 0 { "i" } else { "j" })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut f.end, 0u8, "i");
                                ui.selectable_value(&mut f.end, 1u8, "j");
                            });
                    }
                    ResultChannel::GeneralLinkForce => {
                        ui.label(trf!("General link", "一般连接"));
                        ui.add(egui::DragValue::new(&mut f.member).range(0..=1_000_000));
                        if !gl_ids.contains(&f.member) {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                trf!("general link does not exist", "一般连接不存在"),
                            );
                        }
                    }
                    ResultChannel::BaseShear => {}
                    _ => {
                        ui.label(trf!("Node", "节点"));
                        ui.add(egui::DragValue::new(&mut f.node).range(0..=1_000_000));
                        if !node_ids.contains(&f.node) {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                trf!("node does not exist", "节点不存在"),
                            );
                        }
                    }
                }
                egui::ComboBox::from_id_salt(("rf_dir", f.id))
                    .selected_text(f.channel.comp_label(f.dir))
                    .show_ui(ui, |ui| {
                        for dir in 0..=f.channel.max_dir() {
                            ui.selectable_value(&mut f.dir, dir, f.channel.comp_label(dir));
                        }
                    });
                if ui.button(trf!("Delete", "删除")).clicked() {
                    delete_rf = Some(f.id);
                }
            });
        });
    }
    if let Some(id) = delete_rf {
        let refs = d.dynamic.result_function_refs(id);
        if refs > 0 {
            d.error = Some(trf!(
                "result function is referenced by {} concurrent result group(s) — remove those first",
                "该结果函数被 {} 个并发结果组引用——请先移除引用",
                refs
            ));
        } else {
            d.dynamic.result_functions.retain(|f| f.id != id);
            if d.rf_sel == id {
                d.rf_sel = d.dynamic.result_functions.first().map_or(0, |f| f.id);
            }
            d.error = None;
        }
    }
    if ui
        .button(trf!("+ Add result function", "+ 新增结果函数"))
        .clicked()
    {
        let id = d.dynamic.alloc_result_function_id();
        let mut name = format!("Result {id}");
        let mut k = 1;
        while d.dynamic.result_function_by_name(&name).is_some() {
            k += 1;
            name = format!("Result {id}-{k}");
        }
        d.dynamic.result_functions.push(ResultFunction {
            id,
            name,
            channel: ResultChannel::Disp,
            node: node_ids.first().copied().unwrap_or(0),
            dir: 0,
            member: 0,
            end: 0,
        });
        d.rf_sel = id;
        d.error = None;
    }
    ui.separator();
    theme::section_anchor(
        ui,
        "Define Concurrent Result Groups",
        &["analysis.concurrent_result_groups"],
    );
    let rf_list: Vec<(u32, String)> = d
        .dynamic
        .result_functions
        .iter()
        .map(|f| (f.id, f.name.clone()))
        .collect();
    let mut delete_group: Option<u32> = None;
    for g in &mut d.dynamic.concurrent_groups {
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("#{}", g.id));
                ui.add(egui::TextEdit::singleline(&mut g.name).desired_width(140.0));
                ui.label(trf!("Governing", "主控"));
                egui::ComboBox::from_id_salt(("cg_gov", g.id))
                    .selected_text(
                        rf_list
                            .iter()
                            .find(|(id, _)| *id == g.governing)
                            .map(|(_, n)| n.clone())
                            .unwrap_or_else(|| format!("#{}", g.governing)),
                    )
                    .show_ui(ui, |ui| {
                        for (id, name) in &rf_list {
                            if ui.selectable_value(&mut g.governing, *id, name).changed()
                                && !g.members.contains(id)
                            {
                                g.members.push(*id);
                            }
                        }
                    });
                if ui.button(trf!("Delete", "删除")).clicked() {
                    delete_group = Some(g.id);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(trf!("Members", "成员"));
                for (id, name) in &rf_list {
                    let mut on = g.members.contains(id);
                    if ui.checkbox(&mut on, name).changed() {
                        if on {
                            g.members.push(*id);
                        } else if *id != g.governing {
                            g.members.retain(|m| m != id);
                        }
                    }
                }
            });
        });
    }
    if let Some(id) = delete_group {
        d.dynamic.concurrent_groups.retain(|g| g.id != id);
    }
    if ui
        .button(trf!("+ Add concurrent result group", "+ 新增并发结果组"))
        .clicked()
    {
        if let Some((first, _)) = rf_list.first() {
            let id = d.dynamic.alloc_concurrent_group_id();
            let mut name = format!("Group {id}");
            let mut k = 1;
            while d.dynamic.concurrent_groups.iter().any(|g| g.name == name) {
                k += 1;
                name = format!("Group {id}-{k}");
            }
            d.dynamic.concurrent_groups.push(ConcurrentResultGroup {
                id,
                name,
                governing: *first,
                members: rf_list.iter().map(|(id, _)| *id).collect(),
            });
            d.error = None;
        } else {
            d.error = Some(trf!("define a result function first", "请先定义结果函数"));
        }
    }
    ui.separator();
    // Evaluation on the current-revision run (draft definitions,
    // so peaks preview before Apply; Apply + rerun to persist).
    let Some(out) = output else {
        ui.label(theme::small(trf!(
            "No current time-history result — Run (background) first (saved Time History settings).",
            "尚无当前时程结果——请先“运行（后台）”（使用已保存的时程设置）。"
        )));
        let _ = lw;
        return;
    };
    let (hist, _summary) = th_histories(out);
    let Some(hist) = hist else {
        let _ = lw;
        return;
    };
    let node_index = |id: u32| node_ids.iter().position(|n| *n == id);
    match evaluate_result_functions(&d.dynamic, &hist, &node_index) {
        Ok(values) => {
            if values.is_empty() {
                ui.label(theme::small(trf!(
                    "No result functions defined yet.",
                    "尚未定义结果函数。"
                )));
            }
            for v in &values {
                if let Some(note) = &v.unavailable {
                    ui.colored_label(ui.visuals().warn_fg_color, note);
                    continue;
                }
                ui.label(theme::small(trf!(
                    "{}: {} node {} member/link {} end {} {} peak {:.6e} {} at t = {:.3} s (min {:.6e}, max {:.6e})",
                    "{}：{} 节点 {} 单元/连接 {} 端 {} {} 峰值 {:.6e} {}（t = {:.3} s；最小 {:.6e}，最大 {:.6e}）",
                    v.name,
                    v.channel.token(),
                    v.node,
                    v.member,
                    v.end,
                    v.channel.comp_label(v.dir),
                    v.peak,
                    v.channel.unit_for_dir(v.dir),
                    v.peak_time,
                    v.min,
                    v.max
                )));
            }
            let rows = evaluate_concurrent_groups(&d.dynamic, &values);
            let mut last_group = 0u32;
            for r in &rows {
                if r.group_id != last_group {
                    last_group = r.group_id;
                    ui.strong(trf!(
                        "Concurrent group '{}' at governing '{}' peak t = {:.3} s",
                        "并发组“{}”于主控“{}”峰值时刻 t = {:.3} s",
                        r.group_name,
                        r.governing_name,
                        r.peak_time
                    ));
                }
                if let Some(note) = &r.unavailable {
                    ui.colored_label(ui.visuals().warn_fg_color, note);
                    continue;
                }
                ui.label(theme::small(trf!(
                    "  {}: concurrent {:.6e} {} (own peak {:.6e} at t = {:.3} s)",
                    "  {}：并发值 {:.6e} {}（自身峰值 {:.6e}，t = {:.3} s）",
                    r.member_name,
                    r.concurrent,
                    r.channel.unit_for_dir(r.dir),
                    r.own_peak,
                    r.own_peak_time
                )));
            }
            // TH2b Force Diagram (partial): recorded member-force
            // channels of one component at the governing channel's
            // peak instant (end values on the member geometry,
            // XZ projection) plus the per-end min/max envelope.
            // Along-member distribution is not recorded (partial)
            // — only defined/recorded ends are drawn, never
            // interpolated or fabricated.
            ui.separator();
            theme::section_anchor(
                ui,
                "Force Diagram (Beam/Truss/General Link)",
                &["analysis.force_diagram"],
            );
            ui.label(theme::small(trf!(
                "Peak-instant end values of the recorded member-force channels (component below) at the governing channel's peak time, with per-end min/max envelope. Only channels defined before the run are recorded; along-member distribution is not recorded (partial).",
                "已记录构件内力通道（下方分量）在主控通道峰值时刻的端值，及逐端最小/最大包络。仅运行前定义的通道被记录；沿杆分布未记录（partial）。"
            )));
            let mf_values: Vec<_> = values
                .iter()
                .filter(|v| v.channel == ResultChannel::MemberForce && v.unavailable.is_none())
                .collect();
            if mf_values.is_empty() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    trf!(
                        "No recorded member-force channel — define one above, Apply, and rerun.",
                        "尚无已记录的构件内力通道——请在上方定义、应用并重跑。"
                    ),
                );
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(trf!("Component", "分量"));
                    egui::ComboBox::from_id_salt("fd_comp")
                        .selected_text(ResultChannel::MemberForce.comp_label(d.fd_comp))
                        .show_ui(ui, |ui| {
                            for dir in 0..=5u8 {
                                ui.selectable_value(
                                    &mut d.fd_comp,
                                    dir,
                                    ResultChannel::MemberForce.comp_label(dir),
                                );
                            }
                        });
                    ui.label(trf!("Governing", "主控"));
                    let gov_name = mf_values
                        .iter()
                        .find(|v| v.id == d.fd_gov)
                        .map(|v| v.name.clone())
                        .unwrap_or_else(|| mf_values[0].name.clone());
                    egui::ComboBox::from_id_salt("fd_gov")
                        .selected_text(gov_name)
                        .show_ui(ui, |ui| {
                            for v in &mf_values {
                                ui.selectable_value(&mut d.fd_gov, v.id, &v.name);
                            }
                        });
                });
                let gov = mf_values
                    .iter()
                    .find(|v| v.id == d.fd_gov)
                    .copied()
                    .unwrap_or(mf_values[0]);
                let rows: Vec<_> = mf_values
                    .iter()
                    .filter(|v| v.dir == d.fd_comp)
                    .copied()
                    .collect();
                ui.label(theme::small(trf!(
                    "{} at governing '{}' peak t = {:.3} s ({} recorded end(s))",
                    "{} 于主控“{}”峰值时刻 t = {:.3} s（{} 个已记录端）",
                    ResultChannel::MemberForce.comp_label(d.fd_comp),
                    gov.name,
                    gov.peak_time,
                    rows.len()
                )));
                if !rows.is_empty() && !member_geom.is_empty() {
                    let at = |v: &apus::dynamic_loads::ResultFunctionValue| {
                        v.series.get(gov.peak_index).copied().unwrap_or(0.0)
                    };
                    let vmax = rows
                        .iter()
                        .map(|v| at(v).abs())
                        .fold(0.0f64, f64::max)
                        .max(1e-30);
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 230.0),
                        egui::Sense::hover(),
                    );
                    let painter = ui.painter_at(rect);
                    // Vertical colour legend on the right.
                    let legend_w = 64.0;
                    let plot_rect = egui::Rect::from_min_max(
                        rect.min,
                        egui::pos2(rect.max.x - legend_w, rect.max.y),
                    );
                    let (mut x0, mut x1, mut z0, mut z1) = (
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                    );
                    for (_, a, b) in member_geom {
                        for p in [a, b] {
                            x0 = x0.min(p[0]);
                            x1 = x1.max(p[0]);
                            z0 = z0.min(p[2]);
                            z1 = z1.max(p[2]);
                        }
                    }
                    let sx = ((plot_rect.width() - 70.0) as f64 / (x1 - x0).max(1e-9))
                        .min((plot_rect.height() - 40.0) as f64 / (z1 - z0).max(1e-9));
                    let proj = |p: [f64; 3]| {
                        egui::pos2(
                            plot_rect.min.x + 35.0 + ((p[0] - x0) * sx) as f32,
                            plot_rect.max.y - 20.0 - ((p[2] - z0) * sx) as f32,
                        )
                    };
                    let colour = |v: f64| {
                        let t = (v / vmax).clamp(-1.0, 1.0);
                        if t >= 0.0 {
                            egui::Color32::from_rgb(
                                255,
                                (255.0 * (1.0 - t)) as u8,
                                (255.0 * (1.0 - t)) as u8,
                            )
                        } else {
                            egui::Color32::from_rgb(
                                (255.0 * (1.0 + t)) as u8,
                                (255.0 * (1.0 + t)) as u8,
                                255,
                            )
                        }
                    };
                    for (_, a, b) in member_geom {
                        painter.line_segment(
                            [proj(*a), proj(*b)],
                            egui::Stroke::new(2.0, ui.visuals().weak_text_color()),
                        );
                    }
                    for v in &rows {
                        if let Some((_, a, b)) =
                            member_geom.iter().find(|(id, _, _)| *id == v.member)
                        {
                            let pos = proj(if v.end == 0 { *a } else { *b });
                            painter.circle_filled(pos, 6.0, colour(at(v)));
                            painter.circle_stroke(
                                pos,
                                6.0,
                                egui::Stroke::new(1.0, ui.visuals().text_color()),
                            );
                            painter.text(
                                pos + egui::vec2(9.0, -6.0),
                                egui::Align2::LEFT_CENTER,
                                format!("{:.4e}", at(v)),
                                egui::FontId::proportional(11.0),
                                ui.visuals().text_color(),
                            );
                        }
                    }
                    // Legend: vertical gradient +vmax (top) .. -vmax.
                    let lx = rect.max.x - legend_w + 8.0;
                    let (ly0, ly1) = (rect.min.y + 14.0, rect.max.y - 14.0);
                    for i in 0..40 {
                        let t = 1.0 - 2.0 * i as f64 / 39.0;
                        let y = ly0 + (ly1 - ly0) * i as f32 / 40.0;
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(lx, y),
                                egui::pos2(lx + 14.0, y + (ly1 - ly0) / 40.0 + 1.0),
                            ),
                            0.0,
                            colour(t * vmax),
                        );
                    }
                    for (frac, val) in [(0.0f32, vmax), (0.5, 0.0), (1.0, -vmax)] {
                        painter.text(
                            egui::pos2(lx + 18.0, ly0 + (ly1 - ly0) * frac),
                            egui::Align2::LEFT_CENTER,
                            format!("{val:.3e}"),
                            egui::FontId::proportional(10.0),
                            ui.visuals().text_color(),
                        );
                    }
                    for v in &rows {
                        ui.label(theme::small(trf!(
                            "member {} end {}: at peak instant {:.6e} {}, envelope min {:.6e} / max {:.6e}",
                            "单元 {} 端 {}：峰值时刻 {:.6e} {}，包络最小 {:.6e} / 最大 {:.6e}",
                            v.member,
                            if v.end == 0 { "i" } else { "j" },
                            at(v),
                            v.channel.unit_for_dir(v.dir),
                            v.min,
                            v.max
                        )));
                    }
                }
            }
            if let Some(v) = values.iter().find(|v| v.id == d.rf_sel) {
                let stride = v.series.len().div_ceil(4000).max(1);
                let series: Vec<[f64; 2]> = hist
                    .times
                    .iter()
                    .zip(&v.series)
                    .step_by(stride)
                    .map(|(t, y)| [*t, *y])
                    .collect();
                plot(
                    ui,
                    &series,
                    None,
                    Some([v.peak_time, v.peak]),
                    "t (s)",
                    &format!("{} ({})", v.name, v.channel.unit()),
                );
            }
        }
        Err(e) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    }
    let _ = lw;
}

pub fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(mut d) = app.analysis_round.draft.take() else {
        return;
    };
    let mut open = true;
    let (mut run, mut apply, mut reset, mut close, mut export_csv, mut export_report) =
        (false, false, false, false, false, false);
    let (mut preview, mut apply_combos, mut gen_lateral, mut add_vehicle) =
        (false, false, false, false);
    let mut apply_opt = false;
    let tool = d.tool;
    let cases: Vec<(u32, String)> = app
        .project
        .model
        .as_ref()
        .map(|m| {
            m.load_cases()
                .iter()
                .map(|c| (c.id.0, c.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    // X2 staleness + split slots: the dialog only ever sees its own
    // tool's current-revision result; a stale slot hides the curve
    // and raises the outdated banner below.
    let revision = app.project.model.as_ref().map(|m| m.revision());
    let output = app.analysis_round.tool_output(d.tool, revision).cloned();
    let stale_kinds = app.analysis_round.stale_tool_kinds(d.tool, revision);
    // PP2a spectrum cache: keyed by model revision + channel +
    // FFT / floor-spectrum settings, so the FFT runs once per change
    // instead of every frame.  The model revision is in the key so
    // an edit invalidates a cached spectrum of the now-stale run.
    let spectrum_view: Option<SpectrumCache> = if d.tool == AnalysisTool::Spectrum {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let th = &d.data.th;
        let mut h = DefaultHasher::new();
        revision.hash(&mut h);
        app.analysis_round.output_seq.hash(&mut h);
        th.fft_channel.hash(&mut h);
        th.fft_hann.hash(&mut h);
        th.fft_demean.hash(&mut h);
        th.floor_zeta.to_bits().hash(&mut h);
        th.floor_t_min.to_bits().hash(&mut h);
        th.floor_t_max.to_bits().hash(&mut h);
        th.floor_count.hash(&mut h);
        let key = h.finish();
        if app
            .analysis_round
            .spectrum_cache
            .as_ref()
            .is_none_or(|c| c.key != key)
        {
            app.analysis_round.spectrum_cache = compute_spectrum_cache(app, th, key);
        }
        app.analysis_round.spectrum_cache.clone()
    } else {
        None
    };
    // TH1a dialog context: node ids, mass-source summary and the
    // Rayleigh anchor frequencies (cached per revision; α/β scale
    // linearly with the draft ζ at fixed anchors).
    let node_ids: Vec<u32> = if matches!(
        d.tool,
        AnalysisTool::DynamicNodalLoads | AnalysisTool::ResultFunctions
    ) {
        app.project
            .model
            .as_ref()
            .map(|m| m.nodes().iter().map(|n| n.id.0).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let (member_ids, gl_ids, member_geom): (Vec<u32>, Vec<u32>, Vec<(u32, [f64; 3], [f64; 3])>) =
        if d.tool == AnalysisTool::ResultFunctions {
            app.project
                .model
                .as_ref()
                .map(|m| {
                    let geom = m
                        .members()
                        .iter()
                        .filter_map(|x| {
                            let a = m.node(x.node_i)?;
                            let b = m.node(x.node_j)?;
                            Some((x.id.0, [a.x, a.y, a.z], [b.x, b.y, b.z]))
                        })
                        .collect();
                    (
                        m.members().iter().map(|x| x.id.0).collect(),
                        m.boundary().general_links.iter().map(|l| l.id).collect(),
                        geom,
                    )
                })
                .unwrap_or_default()
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };
    let mass_summary = if d.tool == AnalysisTool::TimeHistory {
        app.project
            .model
            .as_ref()
            .map(mass_source_summary)
            .unwrap_or_default()
    } else {
        String::new()
    };
    if d.tool == AnalysisTool::TimeHistory
        && let (Some(model), Some(rev)) = (app.project.model.as_ref(), revision)
        && app
            .analysis_round
            .rayleigh_cache
            .as_ref()
            .is_none_or(|(r, _)| *r != rev)
    {
        app.analysis_round.rayleigh_cache = Some((rev, rayleigh_anchor_freqs(model)));
    }
    let rayleigh_freqs = app
        .analysis_round
        .rayleigh_cache
        .as_ref()
        .filter(|(r, _)| Some(*r) == revision)
        .map(|(_, v)| v.clone());
    let footer = |ui: &mut egui::Ui| {
        let (_, escape) = theme::footer_row(ui, |ui| {
            match tool {
                AnalysisTool::TimeHistory
                | AnalysisTool::Spectrum
                | AnalysisTool::ResultFunctions
                | AnalysisTool::Hysteresis
                | AnalysisTool::Pushover
                | AnalysisTool::Harmonic
                | AnalysisTool::SectionOptimize
                | AnalysisTool::Nonlinear => {
                    if theme::footer_button(ui, tr("Run (background)"), true, true) {
                        run = true;
                    }
                    if ui.button(tr("Export CSV")).clicked() {
                        export_csv = true;
                    }
                    if tool == AnalysisTool::Nonlinear
                        && ui.button(tr("Export report (Markdown)")).clicked()
                    {
                        export_report = true;
                    }
                    if tool == AnalysisTool::SectionOptimize
                        && ui.button(tr("Apply proposal")).clicked()
                    {
                        apply_opt = true;
                    }
                }
                AnalysisTool::AutoCombo => {
                    if ui.button(tr("Preview")).clicked() {
                        preview = true;
                    }
                    if theme::footer_button(ui, tr("Generate combinations"), true, true) {
                        apply_combos = true;
                    }
                }
                AnalysisTool::Lateral => {
                    if theme::footer_button(ui, tr("Generate load case"), true, true) {
                        gen_lateral = true;
                    }
                }

                AnalysisTool::VehicleLibrary => {
                    if theme::footer_button(ui, tr("Add to vehicle library"), true, true) {
                        add_vehicle = true;
                    }
                }
                AnalysisTool::FibreSection
                | AnalysisTool::TimeHistoryFunctions
                | AnalysisTool::DynamicNodalLoads => {}
            }
            if ui.button(tr("Apply settings")).clicked() {
                apply = true;
            }
            if ui.button(tr("Reset defaults")).clicked() {
                reset = true;
            }
            if theme::footer_button(ui, tr("Close"), false, true) {
                close = true;
            }
        });
        close |= escape;
    };
    let mut win = egui::Window::new(trs(d.tool.label()))
        .id(egui::Id::unique(("nx_analysis", d.tool.label())))
        .collapsible(true)
        .resizable(false)
        .default_pos(egui::pos2(820.0, 110.0));
    if app.analysis_round.pin_right {
        win = win.anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 110.0));
    }
    win.dockable(
        ctx,
        egui::Id::unique(("nx_analysis", d.tool.label())),
        trs(d.tool.label()),
    )
    .open(&mut open)
    .show_scrolled_footer(
        ctx,
        false,
        |ui| {
            ui.set_max_width(theme::DIALOG_WIDTH_STANDARD);
            let lw = theme::form_label_width(ui);
            if !stale_kinds.is_empty() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("⚠ {}", outdated_message(&stale_kinds)),
                );
                ui.separator();
            }
            match d.tool {
                AnalysisTool::TimeHistory => {
                    theme::section_anchor(
                        ui,
                        "Time History Analysis",
                        &[
                            "analysis.time_history.load_cases",
                            "analysis.time_history.analysis",
                            "analysis.time_history.nonlinear",
                        ],
                    );
                    ui.label(theme::small(trf!(
                        "Newmark-β direct integration (Rayleigh damping anchored at modes 1–2), modal superposition, or nonlinear direct integration (F4: hinge hysteresis / fibre elements / gap links / isolation-damping devices from the Nonlinear settings, gravity preload, adaptive sub-stepping). Ground excitation (synthetic / embedded library function / legacy record file), dynamic nodal loads and time varying static loads (whole static case × function = total history) can act together and superpose. Zero initial state; static load-case loads participate only through time varying static loads (nonlinear: gravity preload per Nonlinear settings). Time history does not enter load combinations and does not run inside construction stages. Frame members only, small-displacement stiffness (partial).",
                        "Newmark-β 直接积分（Rayleigh 阻尼锚定振型 1–2）、振型叠加，或非线性直接积分（F4：非线性设置中的铰滞回/纤维单元/间隙连接/隔震阻尼装置、重力预载、自适应子步）。地面激励（合成波/内嵌函数库/旧记录文件）、动力节点荷载与时变静力荷载（整个静力工况 × 函数 = 总历程）可同时作用并叠加。零初值；静力工况荷载仅经时变静力荷载参与（非线性：重力预载按非线性设置）。时程不进荷载组合、不在施工阶段内运行。仅杆件单元、小位移刚度（partial）。"
                    )));
                    let s = &mut d.data.th;
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut s.method, 0, tr("Direct Newmark"));
                        ui.radio_value(&mut s.method, 1, tr("Modal superposition"));
                        ui.radio_value(&mut s.method, 2, tr("Nonlinear direct (F4)"));
                    });
                    theme::section_anchor(
                        ui,
                        "Ground Acceleration",
                        &[
                            "analysis.time_history.functions",
                            "analysis.time_history.ground",
                        ],
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(
                            &mut s.ground_enabled,
                            trf!("Ground excitation", "地面激励"),
                        );
                        ui.checkbox(
                            &mut s.dynamic_enabled,
                            trf!("Dynamic nodal loads", "动力节点荷载"),
                        );
                        ui.label(theme::small(trf!(
                            "({} defined, {} enabled — edit in Dynamic Nodal Loads)",
                            "（已定义 {} 个，启用 {} 个——在“动力节点荷载”中编辑）",
                            d.dynamic.loads.len(),
                            d.dynamic.enabled_loads().count()
                        )));
                        ui.checkbox(
                            &mut s.time_varying_enabled,
                            trf!("Time varying static loads", "时变静力荷载"),
                        );
                        ui.label(theme::small(trf!(
                            "({} defined, {} enabled — edit below)",
                            "（已定义 {} 个，启用 {} 个——在下方编辑）",
                            d.dynamic.time_varying.len(),
                            d.dynamic.enabled_time_varying().count()
                        )));
                    });
                    time_varying_ui(ui, lw, &mut d.dynamic, &mut d.error, &cases);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Direction"));
                        for (v, l) in [(0u8, "X"), (1, "Y"), (2, "Z")] {
                            ui.radio_value(&mut s.dir, v, l);
                        }
                        ui.radio_value(&mut s.source, GroundSource::Synthetic, tr("Synthetic record"));
                        ui.radio_value(
                            &mut s.source,
                            GroundSource::Library,
                            trf!("Library function", "函数库"),
                        );
                        ui.radio_value(&mut s.source, GroundSource::File, tr("Record file"));
                    });
                    if s.source == GroundSource::Library {
                        let accel_fns: Vec<(u32, String)> = d
                            .dynamic
                            .functions
                            .iter()
                            .filter(|f| f.unit.is_acceleration())
                            .map(|f| (f.id, format!("{} ({})", f.name, f.unit.token())))
                            .collect();
                        theme::form_row(ui, lw, trf!("Ground function", "地面函数"), |ui| {
                            egui::ComboBox::from_id_salt("th_ground_fn")
                                .selected_text(
                                    accel_fns
                                        .iter()
                                        .find(|(id, _)| *id == s.ground_function)
                                        .map(|(_, n)| n.clone())
                                        .unwrap_or_else(|| {
                                            trf!("(none — import a record)", "（无——请导入记录）")
                                        }),
                                )
                                .show_ui(ui, |ui| {
                                    for (id, name) in &accel_fns {
                                        ui.selectable_value(&mut s.ground_function, *id, name);
                                    }
                                });
                        });
                    }
                    if s.source == GroundSource::File {
                        theme::form_row(ui, lw, tr("Record path"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut s.record_path).desired_width(380.0));
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(trf!("Record unit", "记录单位"));
                            for unit in [TimeFunctionUnit::Mps2, TimeFunctionUnit::G] {
                                ui.radio_value(&mut s.record_unit, unit, trs(unit.label()));
                            }
                            ui.label(theme::small(trf!(
                                "(legacy file; import it in Time History Functions to embed it)",
                                "（旧文件方式；在“时程函数”中导入可内嵌保存）"
                            )));
                        });
                    }
                    ui.label(theme::small(mass_summary.clone()));
                    theme::num_range_row(ui, lw, "dt (s)", &mut s.dt, 0.0001..=1.0);
                    theme::num_range_row(ui, lw, "Duration (s)", &mut s.duration, 0.1..=600.0);
                    theme::num_range_row(ui, lw, "PGA (m/s²)", &mut s.pga, 0.0..=20.0);
                    ui.checkbox(&mut s.scale_to_pga, tr("Scale record to PGA"));
                    theme::num_range_row(ui, lw, "Newmark γ", &mut s.gamma, 0.0..=1.0);
                    theme::num_range_row(ui, lw, "Newmark β", &mut s.beta, 0.01..=1.0);
                    theme::num_range_row(ui, lw, "Damping ratio ζ", &mut s.zeta, 0.0..=0.5);
                    // TH1a decision 9: read-only α/β from the ζ anchor.
                    match &rayleigh_freqs {
                        Some(Ok(w)) => {
                            let ray = apus::analysis_round::rayleigh_from_freqs(s.zeta, w[0], w[1]);
                            ui.label(theme::small(trf!(
                                "Rayleigh α = {:.6}, β = {:.6} (ζ anchored at modes 1–2: f1 = {:.3} Hz, f2 = {:.3} Hz; read-only, edit ζ above)",
                                "Rayleigh α = {:.6}，β = {:.6}（ζ 锚定振型 1–2：f1 = {:.3} Hz，f2 = {:.3} Hz；只读，请改上方 ζ）",
                                ray[0],
                                ray[1],
                                w[0] / (2.0 * std::f64::consts::PI),
                                w[1] / (2.0 * std::f64::consts::PI)
                            )));
                        }
                        Some(Err(e)) => {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                trf!(
                                    "Rayleigh α/β unavailable: {e}",
                                    "Rayleigh α/β 不可用：{e}"
                                ),
                            );
                        }
                        None => {}
                    }
                    theme::form_row(
                        ui,
                        lw,
                        trf!("Function dt warning ratio (0 = off)", "函数 dt 警告比（0 = 关）"),
                        |ui| {
                            ui.add(
                                egui::DragValue::new(&mut s.function_dt_warn_ratio)
                                    .range(0.0..=100.0)
                                    .speed(0.1),
                            );
                            if ui.button(trf!("Reset", "重置")).clicked() {
                                s.function_dt_warn_ratio = 2.0;
                            }
                        },
                    );
                    theme::form_row(
                        ui,
                        lw,
                        trf!("Small-mass warning (kg, 0 = off)", "小质量警告（kg，0 = 关）"),
                        |ui| {
                            ui.add(
                                egui::DragValue::new(&mut s.min_mass_warn_kg)
                                    .range(0.0..=1.0e9)
                                    .speed(0.1),
                            );
                            if ui.button(trf!("Reset", "重置")).clicked() {
                                s.min_mass_warn_kg = 1.0;
                            }
                        },
                    );
                    theme::form_row(
                        ui,
                        lw,
                        trf!("Force-channel cap (recorded at run)", "内力通道上限（运行期记录）"),
                        |ui| {
                            ui.add(
                                egui::DragValue::new(&mut s.force_channel_cap)
                                    .range(0..=100_000),
                            );
                            if ui.button(trf!("Reset", "重置")).clicked() {
                                s.force_channel_cap = 200;
                            }
                        },
                    );
                    theme::form_row(
                        ui,
                        lw,
                        trf!("Force-channel memory warning (MiB, 0 = off)", "内力通道内存警告（MiB，0 = 关）"),
                        |ui| {
                            ui.add(
                                egui::DragValue::new(&mut s.force_channel_mem_warn_mb)
                                    .range(0.0..=1.0e6)
                                    .speed(1.0),
                            );
                            if ui.button(trf!("Reset", "重置")).clicked() {
                                s.force_channel_mem_warn_mb = 64.0;
                            }
                        },
                    );
                    theme::int_range_row(ui, lw, "Modes (modal)", &mut s.n_modes, 1..=200);
                    theme::section_anchor(
                        ui,
                        "Displ./Velo./Accel.",
                        &["analysis.time_history.output"],
                    );
                    theme::int_range_row(ui, lw, "Output node (0 = top)", &mut s.out_node, 0..=1_000_000);
                    theme::section_anchor(
                        ui,
                        "Time History Graph",
                        &["analysis.time_history.graph"],
                    );
                    if let Some(AnalysisRoundOutput::NonlinearTimeHistory {
                        output: out,
                        node,
                        dir,
                    }) = &output
                    {
                        let result = &out.result;
                        let series: Vec<[f64; 2]> = result
                            .times
                            .iter()
                            .zip(&result.disp)
                            .map(|(t, u)| [*t, u.get(6 * node + dir).copied().unwrap_or(0.0)])
                            .collect();
                        plot(ui, &series, None, None, "t (s)", "u (m)");
                        ui.label(theme::small(out.summary()));
                        for dev in &out.devices {
                            ui.label(theme::small(trf!(
                                "device {} {}: peak deform = {:.1} mm, peak force = {:.1} kN, dissipated = {:.1} J",
                                "装置 {} {}：峰值变形 = {:.1} mm，峰值力 = {:.1} kN，耗能 = {:.1} J",
                                dev.device_id,
                                if dev.dir == 0 { "X" } else { "Y" },
                                dev.peak_deform_mm,
                                dev.peak_force_kn,
                                dev.dissipated_j
                            )));
                        }
                        for w in &out.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, w);
                        }
                    }
                    if let Some(AnalysisRoundOutput::TimeHistory { result, node, dir, .. }) = &output {
                        let series: Vec<[f64; 2]> = result
                            .times
                            .iter()
                            .zip(&result.disp)
                            .map(|(t, u)| [*t, u.get(6 * node + dir).copied().unwrap_or(0.0)])
                            .collect();
                        plot(ui, &series, None, None, "t (s)", "u (m)");
                        if !result.summary.is_empty() {
                            ui.label(theme::small(result.summary.clone()));
                        }
                        ui.label(theme::small(trf!(
                            "Peak |u| = {:.4} m at t = {:.2} s",
                            "峰值 |u| = {:.4} m，t = {:.2} s",
                            result.peak_disp,
                            result.peak_time
                        )));
                        for w in &result.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, w);
                        }
                    }
                }
                AnalysisTool::Spectrum => {
                    use apus::signal::ThChannel;
                    ui.label(theme::small(tr(
                        "FFT amplitude spectrum, per-channel peak statistics and the SDOF floor response spectrum of the last time-history run (direct / modal / nonlinear). Run (background) re-runs the time history with the Time History settings. Absolute acceleration = relative + stored ground excitation (PP2a).",
                    )));
                    let s = &mut d.data.th;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Channel"));
                        for (i, ch) in ThChannel::ALL.iter().enumerate() {
                            ui.radio_value(&mut s.fft_channel, i as u8, trs(ch.label()));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut s.fft_hann, tr("Hann window"));
                        ui.checkbox(&mut s.fft_demean, tr("Remove mean"));
                        ui.label(tr("Plot f max (Hz, 0 = Nyquist)"));
                        ui.add(
                            egui::DragValue::new(&mut s.fft_f_max)
                                .range(0.0..=500.0)
                                .speed(0.5),
                        );
                    });
                    match &spectrum_view {
                        None => {
                            ui.label(theme::small(tr(
                                "No time-history result yet — Run (background) first.",
                            )));
                        }
                        Some(v) => {
                            ui.label(theme::small(trf!(
                                "Output node index {} · direction {} · {} samples · dt = {} s",
                                "输出节点序号 {} · 方向 {} · {} 个采样点 · dt = {} s",
                                v.node,
                                ["X", "Y", "Z"][v.dir.min(2)],
                                v.n_samples,
                                format!("{:.4}", v.dt)
                            )));
                            if !v.has_excitation {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    tr("No stored ground excitation (force excitation or old result): absolute acceleration equals relative."),
                                );
                            }
                            let f_max = if s.fft_f_max > 0.0 {
                                s.fft_f_max
                            } else {
                                f64::INFINITY
                            };
                            let series: Vec<[f64; 2]> = v
                                .series
                                .iter()
                                .copied()
                                .filter(|p| p[0] <= f_max)
                                .collect();
                            plot(
                                ui,
                                &series,
                                None,
                                v.peak.map(|(f, a)| [f, a]),
                                "f (Hz)",
                                &format!("{} ({})", tr("Amplitude"), v.channel.unit()),
                            );
                            if let Some((f, a)) = v.peak {
                                ui.label(theme::small(trf!(
                                    "Peak: {:.3} Hz, amplitude {:.4e} {} (record resolution {:.3} Hz{})",
                                    "峰值：{:.3} Hz，幅值 {:.4e} {}（记录分辨率 {:.3} Hz{}）",
                                    f,
                                    a,
                                    v.channel.unit(),
                                    if v.n_samples > 0 && v.dt > 0.0 {
                                        1.0 / (v.n_samples as f64 * v.dt)
                                    } else {
                                        0.0
                                    },
                                    if v.n_fft > v.n_samples {
                                        trf!(
                                            "; zero-padded {} \u{2192} {} (grid interpolation only, partial)",
                                            "；补零 {} \u{2192} {}（仅网格插值，partial）",
                                            v.n_samples,
                                            v.n_fft
                                        )
                                    } else {
                                        String::new()
                                    }
                                )));
                            }
                            ui.strong(tr("Peak statistics (output node / direction)"));
                            egui::Grid::new("th_peak_stats")
                                .num_columns(6)
                                .spacing([10.0, 2.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for h in [
                                        tr("Channel"),
                                        tr("Max"),
                                        tr("Min"),
                                        tr("RMS"),
                                        tr("Crest factor"),
                                        tr("Peak time (s)"),
                                    ] {
                                        ui.label(theme::small(h));
                                    }
                                    ui.end_row();
                                    for (ch, st) in &v.stats {
                                        ui.label(trs(ch.label()));
                                        ui.label(theme::mono(format!("{:.4e}", st.max)));
                                        ui.label(theme::mono(format!("{:.4e}", st.min)));
                                        ui.label(theme::mono(format!("{:.4e}", st.rms)));
                                        ui.label(theme::mono(format!("{:.2}", st.crest_factor)));
                                        let arg = if st.max.abs() >= st.min.abs() {
                                            st.argmax
                                        } else {
                                            st.argmin
                                        };
                                        ui.label(theme::mono(format!(
                                            "{:.2}",
                                            arg as f64 * v.dt
                                        )));
                                        ui.end_row();
                                    }
                                });
                            ui.separator();
                            ui.strong(tr("Floor response spectrum (SDOF on absolute acceleration)"));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tr("Damping ratio ζ"));
                                ui.add(
                                    egui::DragValue::new(&mut s.floor_zeta)
                                        .range(0.001..=0.5)
                                        .speed(0.005),
                                );
                                ui.label(tr("T min (s)"));
                                ui.add(
                                    egui::DragValue::new(&mut s.floor_t_min)
                                        .range(0.001..=10.0)
                                        .speed(0.01),
                                );
                                ui.label(tr("T max (s)"));
                                ui.add(
                                    egui::DragValue::new(&mut s.floor_t_max)
                                        .range(0.01..=100.0)
                                        .speed(0.1),
                                );
                                ui.label(tr("Points"));
                                ui.add(egui::DragValue::new(&mut s.floor_count).range(2..=1000));
                            });
                            if s.floor_t_min < 10.0 * v.dt {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    trf!(
                                        "T min < 10\u{b7}dt ({} s): short periods are integrated coarsely (partial).",
                                        "T min < 10·dt（{} s）：短周期积分较粗（partial）。",
                                        format!("{:.3}", 10.0 * v.dt)
                                    ),
                                );
                            }
                            plot(
                                ui,
                                &v.floor_series,
                                None,
                                v.floor_peak.map(|(t, sa)| [t.log10(), sa]),
                                "log10 T (s)",
                                "Sa (m/s\u{b2})",
                            );
                            if let Some((t, sa)) = v.floor_peak {
                                ui.label(theme::small(trf!(
                                    "Peak Sa = {:.3} m/s\u{b2} at T = {:.3} s (elastic SDOF, single component — partial)",
                                    "峰值 Sa = {:.3} m/s²，T = {:.3} s（弹性 SDOF，单分量——partial）",
                                    sa,
                                    t
                                )));
                            }
                        }
                    }
                }
                AnalysisTool::Harmonic => {
                    ui.label(theme::small(trf!(
                        "Modal steady-state frequency sweep; amplitude/phase at the output node, resonance peaks detected. Excitation is an amplitude: ground acceleration, dynamic nodal load amplitudes, or both in phase (partial). Time functions do NOT apply here — only load factor × components; use Time History for function-shaped excitation. Damping ratio editable.",
                        "振型稳态频率扫频；输出节点幅值/相位，共振峰检测。激励为幅值：地面加速度、动力节点荷载幅值，或两者同相叠加（partial）。时间函数在此不参与——仅系数×分量；函数形激励请用时程分析。阻尼比可编辑。"
                    )));
                    let s = &mut d.data.harmonic;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Direction"));
                        for (v, l) in [(0u8, "X"), (1, "Y"), (2, "Z")] {
                            ui.radio_value(&mut s.dir, v, l);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(trf!("Excitation", "激励"));
                        ui.radio_value(
                            &mut s.excitation,
                            0,
                            trf!("Ground amplitude", "地面幅值"),
                        );
                        ui.radio_value(
                            &mut s.excitation,
                            1,
                            trf!("Dynamic nodal loads", "动力节点荷载"),
                        );
                        ui.radio_value(
                            &mut s.excitation,
                            2,
                            trf!("Both (in phase)", "两者（同相）"),
                        );
                        ui.label(theme::small(trf!(
                            "({} enabled dynamic load(s))",
                            "（启用动力荷载 {} 个）",
                            d.dynamic.enabled_loads().count()
                        )));
                    });
                    theme::num_range_row(ui, lw, "f min (Hz)", &mut s.f_min, 0.0..=100.0);
                    theme::num_range_row(ui, lw, "f max (Hz)", &mut s.f_max, 0.01..=200.0);
                    theme::int_range_row(ui, lw, "Frequency points", &mut s.n_freq, 2..=5000);
                    theme::num_range_row(ui, lw, "Damping ratio ζ", &mut s.zeta, 0.001..=0.5);
                    theme::num_range_row(ui, lw, "Accel amplitude (m/s²)", &mut s.amplitude, 0.0..=20.0);
                    theme::int_range_row(ui, lw, "Modes", &mut s.n_modes, 1..=200);
                    theme::int_range_row(ui, lw, "Output node (0 = top)", &mut s.out_node, 0..=1_000_000);
                    if let Some(AnalysisRoundOutput::Harmonic { result, node, dir }) = &output {
                        let series: Vec<[f64; 2]> = result
                            .freqs_hz
                            .iter()
                            .zip(&result.amplitude)
                            .map(|(f, a)| [*f, a.get(6 * node + dir).copied().unwrap_or(0.0)])
                            .collect();
                        plot(ui, &series, None, None, "f (Hz)", "|u| (m)");
                        if !result.summary.is_empty() {
                            ui.label(theme::small(result.summary.clone()));
                        }
                        ui.label(theme::small(trf!(
                            "Resonances (Hz): {:?}",
                            "共振频率 (Hz)：{:?}",
                            result
                                .resonances_hz
                                .iter()
                                .map(|f| format!("{f:.2}"))
                                .collect::<Vec<_>>()
                        )));
                    }
                }
                AnalysisTool::Pushover => {
                    theme::section_anchor(
                        ui,
                        "Pushover Global Control",
                        &["analysis.pushover.global"],
                    );
                    ui.label(theme::small(tr(
                        "Displacement-controlled lumped-hinge pushover: bilinear hinge backbone (θy, My) → (θu, Mu) at every member end (or only at the Nonlinear dialog's assigned hinges, see below), gravity preload, mass×height or uniform pattern, capacity curve + ATC-40 style performance point. Backbone and capacity-spectrum defaults are partial (no verified FEMA 356 table); frame members only.",
                    )));
                    let s = &mut d.data.pushover;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Direction"));
                        ui.radio_value(&mut s.dir, 0, "X");
                        ui.radio_value(&mut s.dir, 1, "Y");
                        ui.radio_value(&mut s.pattern, 0, tr("Mass × height"));
                        ui.radio_value(&mut s.pattern, 1, tr("Uniform"));
                    });
                    theme::section_anchor(
                        ui,
                        "Pushover Load Case",
                        &["analysis.pushover.load_case"],
                    );
                    theme::form_row(ui, lw, tr("Gravity case"), |ui| {
                        egui::ComboBox::from_id_salt("push_gravity")
                            .selected_text(
                                cases
                                    .iter()
                                    .find(|(id, _)| *id == s.gravity_case)
                                    .map(|(_, n)| n.clone())
                                    .unwrap_or_else(|| tr("None").to_string()),
                            )
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.gravity_case, u32::MAX, tr("None"));
                                for (id, name) in &cases {
                                    ui.selectable_value(&mut s.gravity_case, *id, name);
                                }
                            });
                    });
                    theme::num_range_row(ui, lw, "Target displacement (m)", &mut s.target_disp, 0.001..=10.0);
                    theme::int_range_row(ui, lw, "Steps", &mut s.steps, 1..=1000);
                    theme::section_anchor(
                        ui,
                        "Define Pushover Hinge Properties",
                        &["analysis.pushover.hinge"],
                    );
                    theme::num_range_row(ui, lw, "Yield moment My (kN·m)", &mut s.yield_moment_knm, 0.1..=1.0e7);
                    theme::num_range_row(ui, lw, "Ultimate moment Mu (kN·m, 0 = 1.1My)", &mut s.ultimate_moment_knm, 0.0..=1.0e7);
                    theme::num_range_row(ui, lw, "θy (rad)", &mut s.theta_y, 0.0001..=0.2);
                    theme::num_range_row(ui, lw, "θu (rad)", &mut s.theta_u, 0.0001..=0.5);
                    theme::int_range_row(ui, lw, "Control node (0 = top)", &mut s.control_node, 0..=1_000_000);
                    ui.checkbox(
                        &mut s.use_fibre,
                        tr("Fibre elements (section from Fibre Section dialog)"),
                    );
                    ui.checkbox(
                        &mut s.use_nonlinear_hinges,
                        tr("Use Nonlinear hinge assignments (selected members)"),
                    );
                    ui.label(theme::small(tr(
                        "When on and the Nonlinear dialog hinge assignment is 'Selected members', pushover hinges only at the assigned ends/axes with the Nonlinear backbone (the My/Mu/θy/θu above then do not apply). When off, every member end hinges and the assignment is ignored (warned in the result).",
                    )));
                    theme::section_anchor(
                        ui,
                        "Perform Pushover Analysis(All)",
                        &["analysis.pushover.perform"],
                    );
                    theme::num_range_row(ui, lw, "Demand Ca (partial)", &mut s.demand_ca, 0.0..=2.0);
                    theme::num_range_row(ui, lw, "Demand Cv (partial)", &mut s.demand_cv, 0.0..=2.0);
                    theme::num_range_row(
                        ui,
                        lw,
                        "Capacity Γ·φ_roof (partial, default 1.3)",
                        &mut s.capacity_gamma_phi,
                        0.01..=10.0,
                    );
                    theme::num_range_row(
                        ui,
                        lw,
                        "Capacity α (partial, default 0.8)",
                        &mut s.capacity_alpha,
                        0.01..=2.0,
                    );
                    if ui.button(tr("Reset capacity coefficients")).clicked() {
                        s.capacity_gamma_phi = 1.3;
                        s.capacity_alpha = 0.8;
                    }
                    theme::section_anchor(
                        ui,
                        "Pushover Curve",
                        &[
                            "analysis.pushover.curve",
                            "analysis.pushover.graph",
                            "analysis.pushover.hinge_status",
                        ],
                    );
                    if let Some(AnalysisRoundOutput::Pushover {
                        result,
                        capacity,
                        demand,
                        performance,
                    }) = &output
                    {
                        plot(ui, &result.curve, None, None, "Δ (m)", "V (N)");
                        plot(ui, capacity, Some(demand), *performance, "Sd (m)", "Sa (g)");
                        ui.label(theme::small(trf!(
                            "Capacity spectrum: Sd = Δ/(Γ·φ), Sa = V/(α·W) with Γ·φ = {:.3}, α = {:.3} (partial)",
                            "能力谱：Sd = Δ/(Γ·φ)，Sa = V/(α·W)，其中 Γ·φ = {:.3}，α = {:.3}（partial）",
                            result.capacity_gamma_phi,
                            result.capacity_alpha
                        )));
                        ui.label(theme::small(trf!(
                            "{} hinges, peak base shear {:.1} kN{}",
                            "{} 个铰，峰值基底剪力 {:.1} kN{}",
                            result.hinges.len(),
                            result.peak_shear / 1000.0,
                            if result.mechanism { tr(" (mechanism)") } else { "" }
                        )));
                        for h in &result.hinges {
                            ui.label(theme::small(trf!(
                                "hinge: member {} end {} axis {} at Δ = {:.4} m",
                                "铰：单元 {} 端 {} 轴 {}，Δ = {:.4} m",
                                h.member,
                                h.end,
                                h.axis,
                                h.control_disp
                            )));
                        }
                        for w in &result.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, w);
                        }
                    }
                }
                AnalysisTool::Nonlinear => {
                    theme::section_anchor(
                        ui,
                        "Nonlinear (Hinge/Gap/Arc-Length)",
                        &["analysis.nonlinear.control"],
                    );
                    ui.label(theme::small(tr(
                        "Material/contact nonlinear frame analysis: concentrated plastic hinges with a softening backbone, compression-/tension-only gap links with simplified friction, load / displacement / cylindrical arc-length control, optional construction-stage carry-over. The pattern is a whole load case scaled by λ (member loads lumped to equivalent nodal loads); the gravity case acts in full. Frame members only, small-displacement stiffness; hinge hysteresis (bilinear/Clough/Takeda) and fibre elements below — defaults are partial, every value editable.",
                    )));
                    let s = &mut d.nl;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Control"));
                        ui.radio_value(&mut s.control, 0, tr("Load control"));
                        ui.radio_value(&mut s.control, 1, tr("Displacement control"));
                        ui.radio_value(&mut s.control, 2, tr("Arc-length"));
                    });
                    theme::form_row(ui, lw, tr("Pattern case (×λ)"), |ui| {
                        egui::ComboBox::from_id_salt("nl_pattern")
                            .selected_text(
                                cases
                                    .iter()
                                    .find(|(id, _)| *id == s.pattern_case)
                                    .map(|(_, n)| n.clone())
                                    .unwrap_or_else(|| tr("First case").to_string()),
                            )
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.pattern_case, u32::MAX, tr("First case"));
                                for (id, name) in &cases {
                                    ui.selectable_value(&mut s.pattern_case, *id, name);
                                }
                            });
                    });
                    theme::form_row(ui, lw, tr("Gravity case"), |ui| {
                        egui::ComboBox::from_id_salt("nl_gravity")
                            .selected_text(
                                cases
                                    .iter()
                                    .find(|(id, _)| *id == s.gravity_case)
                                    .map(|(_, n)| n.clone())
                                    .unwrap_or_else(|| tr("None").to_string()),
                            )
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.gravity_case, u32::MAX, tr("None"));
                                for (id, name) in &cases {
                                    ui.selectable_value(&mut s.gravity_case, *id, name);
                                }
                            });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Control direction"));
                        for (v, l) in [(0u8, "X"), (1, "Y"), (2, "Z")] {
                            ui.radio_value(&mut s.control_dir, v, l);
                        }
                    });
                    theme::int_range_row(ui, lw, "Control node (0 = top)", &mut s.control_node, 0..=1_000_000);
                    theme::num_range_row(ui, lw, "Target displacement (m)", &mut s.target_disp, -10.0..=10.0);
                    theme::num_range_row(ui, lw, "Target λ (load control)", &mut s.target_lambda, -100.0..=100.0);
                    theme::int_range_row(ui, lw, "Steps", &mut s.steps, 1..=2000);
                    theme::int_range_row(ui, lw, "Max iterations / step", &mut s.max_iterations, 1..=1000);
                    theme::form_row(ui, lw, tr("Tolerance"), |ui| {
                        ui.add(
                            egui::DragValue::new(&mut s.tolerance)
                                .range(1.0e-12..=1.0e-2)
                                .speed(1.0e-9)
                                .custom_formatter(|v, _| format!("{v:.1e}")),
                        );
                    });
                    theme::num_range_row(ui, lw, "Arc-length ψ (0 = auto)", &mut s.arc_length_scale, 0.0..=1.0e6);
                    ui.checkbox(
                        &mut s.use_devices,
                        tr("Include isolation/damping devices as nonlinear links (F4)"),
                    );
                    theme::int_range_row(ui, lw, "Nonlinear TH sub-step depth", &mut s.th_substep_depth, 0..=10);
                        theme::int_range_row(ui, lw, "Hysteresis record cap (points, 0 = off)", &mut s.th_history_max_points, 0..=200_000);
                    if s.control == 2 {
                        ui.label(theme::small(tr(
                            "Arc-length takes the set number of increments of ds in the displacement norm; the final displacement may differ from the target.",
                        )));
                    }
                    ui.separator();
                    ui.label(theme::small(tr("Hinge backbone (partial defaults)")));
                    theme::num_range_row(ui, lw, "Yield moment My (kN·m)", &mut s.my_knm, 0.1..=1.0e7);
                    theme::num_range_row(ui, lw, "Ultimate moment Mu (kN·m, 0 = 1.1My)", &mut s.mu_knm, 0.0..=1.0e7);
                    theme::num_range_row(ui, lw, "θy (rad)", &mut s.theta_y, 0.0001..=0.2);
                    theme::num_range_row(ui, lw, "θu (rad)", &mut s.theta_u, 0.0001..=0.5);
                    theme::num_range_row(ui, lw, "Residual ratio (1 = plateau)", &mut s.residual_ratio, 0.0..=1.0);
                    hinge_property_library_ui(ui, s);
                    theme::section_anchor(
                        ui,
                        "Assign Pushover Hinge Properties",
                        &["analysis.nonlinear.hinge_assignment"],
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Hinge assignment"));
                        ui.radio_value(&mut s.hinge_mode, 0, tr("All member ends"));
                        ui.radio_value(&mut s.hinge_mode, 1, tr("Selected members"));
                    });
                    ui.label(theme::small(tr(
                        "Pushover also uses this assignment (selected members + the backbone above) unless 'Use Nonlinear hinge assignments' is turned off in the Pushover dialog.",
                    )));
                    if s.hinge_mode == 1 {
                        let property_names: Vec<String> =
                            s.hinge_properties.iter().map(|h| h.name.clone()).collect();
                        let mut remove_hinge: Option<usize> = None;
                        for (i, a) in s.assignments.iter_mut().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tr("Member"));
                                ui.add(egui::DragValue::new(&mut a.member_id).range(0..=1_000_000));
                                ui.label(tr("End"));
                                ui.radio_value(&mut a.end, 0, "i");
                                ui.radio_value(&mut a.end, 1, "j");
                                ui.label(tr("Axis"));
                                ui.radio_value(&mut a.axis, 1, "y");
                                ui.radio_value(&mut a.axis, 2, "z");
                                ui.label(tr("My override (kN·m, 0 = default)"));
                                ui.add(
                                    egui::DragValue::new(&mut a.my_knm)
                                        .range(0.0..=1.0e7)
                                        .speed(1.0),
                                );
                                ui.label(tr("Property"));
                                egui::ComboBox::from_id_salt(("nl_hinge_property", i))
                                    .selected_text(if a.property.is_empty() {
                                        tr("Global backbone").to_string()
                                    } else {
                                        a.property.clone()
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut a.property,
                                            String::new(),
                                            tr("Global backbone"),
                                        );
                                        for name in &property_names {
                                            ui.selectable_value(
                                                &mut a.property,
                                                name.clone(),
                                                name,
                                            );
                                        }
                                    });
                                if ui.button(tr("Remove")).clicked() {
                                    remove_hinge = Some(i);
                                }
                            });
                        }
                        if let Some(i) = remove_hinge {
                            s.assignments.remove(i);
                        }
                        if ui.button(tr("Add hinge assignment")).clicked() {
                            s.assignments.push(HingeAssignDef::default());
                        }
                    }
                    ui.separator();
                    ui.label(theme::small(tr("Gap links (contact / slack ties)")));
                    let mut remove_gap: Option<usize> = None;
                    for (i, g) in s.gaps.iter_mut().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Node i"));
                            ui.add(egui::DragValue::new(&mut g.node_i).range(0..=1_000_000));
                            ui.label(tr("Node j"));
                            ui.add(egui::DragValue::new(&mut g.node_j).range(0..=1_000_000));
                            ui.radio_value(&mut g.kind, 0, tr("Compression-only"));
                            ui.radio_value(&mut g.kind, 1, tr("Tension-only"));
                            if ui.button(tr("Remove")).clicked() {
                                remove_gap = Some(i);
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Closure dir"));
                            for (k, l) in [(0usize, "x"), (1, "y"), (2, "z")] {
                                ui.label(l);
                                ui.add(
                                    egui::DragValue::new(&mut g.dir[k])
                                        .range(-1.0..=1.0)
                                        .speed(0.05),
                                );
                            }
                            ui.label(tr("k (kN/m)"));
                            ui.add(
                                egui::DragValue::new(&mut g.stiffness_kn_m)
                                    .range(1.0..=1.0e9)
                                    .speed(100.0),
                            );
                            ui.label(tr("Gap (mm)"));
                            ui.add(
                                egui::DragValue::new(&mut g.gap_mm)
                                    .range(0.0..=1.0e5)
                                    .speed(0.1),
                            );
                            ui.label(tr("Friction μ"));
                            ui.add(
                                egui::DragValue::new(&mut g.friction_mu)
                                    .range(0.0..=2.0)
                                    .speed(0.01),
                            );
                        });
                    }
                    if let Some(i) = remove_gap {
                        s.gaps.remove(i);
                    }
                    if ui.button(tr("Add gap link")).clicked() {
                        s.gaps.push(GapDef::default());
                    }
                    ui.separator();
                    theme::section_anchor(
                        ui,
                        "Hinge Hysteresis (Bilinear/Clough/Takeda)",
                        &["analysis.nonlinear.hysteresis"],
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut s.hysteresis.model, 0, tr("Backbone (no hysteresis)"));
                        ui.radio_value(&mut s.hysteresis.model, 1, tr("Bilinear kinematic"));
                        ui.radio_value(&mut s.hysteresis.model, 2, "Clough");
                        ui.radio_value(&mut s.hysteresis.model, 3, "Takeda");
                    });
                    if s.hysteresis.model >= 2 {
                        theme::num_range_row(ui, lw, "Unloading degradation α", &mut s.hysteresis.alpha, 0.0..=2.0);
                    }
                    if s.hysteresis.model == 1 {
                        theme::num_range_row(ui, lw, "Bilinear unloading degradation αun (0 = elastic, partial)", &mut s.hysteresis.unload_alpha, 0.0..=2.0);
                    }
                    ui.separator();
                    ui.label(theme::small(tr("P-M interaction + energy balance (0.20b, partial)")));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("P-M mode"));
                        ui.radio_value(&mut s.pm_mode, 1, tr("Coupled scaling"));
                        ui.radio_value(&mut s.pm_mode, 0, tr("Check + warn"));
                        ui.radio_value(&mut s.pm_mode, 2, tr("Off (warned)"));
                    });
                    ui.label(theme::small(tr(
                        "Elliptical interaction sqrt((N/Nref)²+(M/My)²); Nref = reference fy·A (plastic members use their material fy). Coupled mode scales hinge My/Mu by sqrt(1-(N/Nref)²) with the floor below (partial).",
                    )));
                    theme::num_range_row(ui, lw, "P-M reference fy (MPa, partial default)", &mut s.pm_reference_fy_mpa, 1.0..=2000.0);
                    theme::num_range_row(ui, lw, "P-M warn utilization (check mode)", &mut s.pm_warn_ratio, 0.01..=10.0);
                    theme::num_range_row(ui, lw, "P-M min capacity factor", &mut s.pm_min_factor, 0.001..=1.0);
                    theme::num_range_row(ui, lw, "Energy residual warn ratio", &mut s.energy_residual_threshold, 0.0..=1.0);
                    if s.hysteresis.model == 3 {
                        theme::num_range_row(ui, lw, "Pinching θ ratio", &mut s.hysteresis.pinch_theta, 0.0..=1.0);
                        theme::num_range_row(ui, lw, "Pinching M ratio", &mut s.hysteresis.pinch_moment, 0.0..=1.0);
                    }
                    ui.separator();
                    ui.label(theme::small(tr("Fibre elements (partial)")));
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut s.fibre.assign_mode, 0, tr("Off"));
                        ui.radio_value(&mut s.fibre.assign_mode, 1, tr("All members"));
                        ui.radio_value(&mut s.fibre.assign_mode, 2, tr("Selected members"));
                    });
                    if s.fibre.assign_mode == 2 {
                        let mut remove_fibre: Option<usize> = None;
                        for (i, id) in s.fibre.member_ids.iter_mut().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tr("Member"));
                                ui.add(egui::DragValue::new(id).range(0..=1_000_000));
                                if ui.button(tr("Remove")).clicked() {
                                    remove_fibre = Some(i);
                                }
                            });
                        }
                        if let Some(i) = remove_fibre {
                            s.fibre.member_ids.remove(i);
                        }
                        if ui.button(tr("Add fibre member")).clicked() {
                            s.fibre.member_ids.push(0);
                        }
                    }
                    ui.label(theme::small(tr(
                        "Section definition, M-φ / P-M preview and material parameters: Fibre Section (M-φ / P-M) dialog. Hinges on fibre members are dropped.",
                    )));
                    inelastic_material_library_ui(ui, s);
                    ui.separator();
                    plastic_material_library_ui(ui, s);
                    ui.separator();
                    theme::section_anchor(
                        ui,
                        "Load Sequence for Nonlinear",
                        &["analysis.nonlinear.load_sequence"],
                    );
                    ui.checkbox(
                        &mut s.stage_mode,
                        tr("Construction-stage carry-over (stage cases in order)"),
                    );
                    if s.stage_mode {
                        let mut remove_stage: Option<usize> = None;
                        for (i, cid) in s.stage_cases.iter_mut().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(trf!("Stage {}", "阶段 {}", i + 1));
                                egui::ComboBox::from_id_salt(("nl_stage", i))
                                    .selected_text(
                                        cases
                                            .iter()
                                            .find(|(id, _)| id == cid)
                                            .map(|(_, n)| n.clone())
                                            .unwrap_or_else(|| tr("None").to_string()),
                                    )
                                    .show_ui(ui, |ui| {
                                        for (id, name) in &cases {
                                            ui.selectable_value(cid, *id, name);
                                        }
                                    });
                                if ui.button(tr("Remove")).clicked() {
                                    remove_stage = Some(i);
                                }
                            });
                        }
                        if let Some(i) = remove_stage {
                            s.stage_cases.remove(i);
                        }
                        if ui.button(tr("Add stage case")).clicked() {
                            s.stage_cases.push(cases.first().map(|(id, _)| *id).unwrap_or(0));
                        }
                        ui.label(theme::small(tr(
                            "Stage pattern/gravity are stage totals; λ is the factor on each new stage pattern (partial).",
                        )));
                    }
                    if let Some(AnalysisRoundOutput::Nonlinear { output: out }) = &output {
                        plot(ui, &out.curve, None, None, "Δ (m)", "λ");
                        ui.label(theme::small(out.summary()));
                        ui.label(theme::small(trf!(
                            "Converged steps {}, iterations {}, gap switches {}",
                            "收敛步 {}，迭代 {}，间隙开合切换 {}",
                            out.converged_steps,
                            out.iterations_total,
                            out.gap_switches
                        )));
                        ui.label(theme::small(trf!(
                            "P-M max utilization {:.3} · energy residual ratio {:.4} (threshold {:.4}){}",
                            "P-M 最大利用率 {:.3} · 能量残差比 {:.4}（阈值 {:.4}）{}",
                            out.pm_status.max_utilization,
                            out.energy.residual_ratio,
                            out.energy.threshold,
                            if out.energy.exceeded {
                                tr(" — exceeded, refine steps")
                            } else {
                                ""
                            }
                        )));
                        for st in &out.stages {
                            ui.label(theme::small(trf!(
                                "stage {}: final λ = {:.3}, Δ = {:.3} m{}",
                                "阶段 {}：最终 λ = {:.3}，Δ = {:.3} m{}",
                                st.case_name,
                                st.final_lambda,
                                st.final_disp,
                                if st.mechanism { tr(" (mechanism)") } else { "" }
                            )));
                        }
                        ui.label(theme::small(tr("Hinge status")));
                        for h in &out.hinges {
                            ui.label(theme::small(trf!(
                                "member {} end {} axis {}: θ = {:.5} rad, M = {:.1} kN·m, {}",
                                "单元 {} 端 {} 轴 {}：θ = {:.5} rad，M = {:.1} kN·m，{}",
                                h.member_id,
                                h.end,
                                h.axis,
                                h.theta,
                                h.moment_knm,
                                tr(&h.state)
                            )));
                        }
                        if !out.gaps.is_empty() {
                            ui.label(theme::small(tr("Gap status")));
                            for g in &out.gaps {
                                ui.label(theme::small(trf!(
                                    "nodes {}–{} {}: {}, F = {:.1} kN, closure = {:.2} mm, friction = {:.1} kN",
                                    "节点 {}–{} {}：{}，F = {:.1} kN，闭合 = {:.2} mm，摩擦 = {:.1} kN",
                                    g.node_i,
                                    g.node_j,
                                    if g.kind == 1 {
                                        tr("tension-only")
                                    } else {
                                        tr("compression-only")
                                    },
                                    if g.active { tr("active") } else { tr("inactive") },
                                    g.force_kn,
                                    g.closure_mm,
                                    g.friction_kn
                                )));
                            }
                        }
                        for f in &out.fibres {
                            ui.label(theme::small(trf!(
                                "fibre member {}: max φ = {:.5} 1/m, max M = {:.1} kN·m, N = {:.1} kN, yielded {}/{}",
                                "纤维单元 {}：最大 φ = {:.5} 1/m，最大 M = {:.1} kN·m，N = {:.1} kN，屈服 {}/{}",
                                f.member_id,
                                f.max_curvature,
                                f.max_moment_knm,
                                f.axial_kn,
                                f.yielded_fibres,
                                f.total_fibres
                            )));
                        }
                        for dev in &out.devices {
                            ui.label(theme::small(trf!(
                                "device {} {}: deform = {:.2} mm, force = {:.1} kN, peak = {:.1} mm / {:.1} kN",
                                "装置 {} {}：变形 = {:.2} mm，力 = {:.1} kN，峰值 = {:.1} mm / {:.1} kN",
                                dev.device_id,
                                if dev.dir == 0 { "X" } else { "Y" },
                                dev.deform_mm,
                                dev.force_kn,
                                dev.peak_deform_mm,
                                dev.peak_force_kn
                            )));
                        }
                        for pl in &out.plastics {
                            ui.label(theme::small(trf!(
                                "plastic member {} ({}): N = {:.1} kN, elongation = {:.2} mm, plastic = {:.2} mm, Ny = {:.1} kN{}",
                                "塑性单元 {}（{}）：N = {:.1} kN，伸长 = {:.2} mm，塑性伸长 = {:.2} mm，Ny = {:.1} kN{}",
                                pl.member_id,
                                pl.material,
                                pl.axial_kn,
                                pl.elongation_mm,
                                pl.plastic_elongation_mm,
                                pl.yield_kn,
                                if pl.yielded {
                                    tr(" (yielded)")
                                } else {
                                    ""
                                }
                            )));
                        }
                        let diss: f64 = out.hinges.iter().map(|h| h.dissipated_j).sum();
                        if diss > 0.0 {
                            ui.label(theme::small(trf!(
                                "Hinge hysteresis dissipated energy: {:.1} J",
                                "铰滞回耗能：{:.1} J",
                                diss
                            )));
                        }
                        for w in &out.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, w);
                        }
                    }
                }
                AnalysisTool::FibreSection => {
                    fibre_section_ui(ui, lw, &mut d);
                }
                AnalysisTool::SectionOptimize => {
                    ui.label(theme::small(tr(
                        "Discrete section optimisation (F4): members grouped by current section are resized from the model's section library by repeated analysis + GB 50017 steel check toward the target governing ratio (area power-law prediction, exponent editable). The result is a proposal — Apply proposal changes the assignments in one undo step. Steel only, no deflection/period constraints (partial).",
                    )));
                    let s = &mut d.opt;
                    theme::num_range_row(ui, lw, "Target ratio", &mut s.target_ratio, 0.1..=1.0);
                    theme::int_range_row(ui, lw, "Max iterations", &mut s.max_iterations, 1..=50);
                    theme::num_range_row(ui, lw, "Prediction exponent", &mut s.exponent, 0.2..=3.0);
                    ui.label(theme::small(tr(
                        "Candidates: whole section library (add sections first for a richer ladder).",
                    )));
                    if let Some(AnalysisRoundOutput::Optimize { proposal: p }) = &output {
                        ui.label(theme::small(p.summary()));
                        for g in &p.groups {
                            ui.label(theme::small(trf!(
                                "{} member(s): {} → {}, ratio {:.3} → {:.3}, {:.0} → {:.0} kg",
                                "{} 个单元：{} → {}，应力比 {:.3} → {:.3}，{:.0} → {:.0} kg",
                                g.member_ids.len(),
                                g.from_name,
                                g.to_name,
                                g.ratio_before,
                                g.ratio_after,
                                g.weight_before_kg,
                                g.weight_after_kg
                            )));
                        }
                        for w in &p.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, w);
                        }
                    }
                }
                AnalysisTool::AutoCombo => {
                    ui.label(theme::small(tr(
                        "Code load combinations from typed load cases (type guessed from the name, editable below). Factors are partial / verified-secondary defaults, all editable. Preview first; generation skips existing names and is one undo step.",
                    )));
                    let s = &mut d.data.auto_combo;
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut s.code, 0, "GB 50068-2018");
                        ui.radio_value(&mut s.code, 1, "ASCE 7 LRFD");
                        ui.radio_value(&mut s.code, 2, "ASCE 7 ASD");
                    });
                    for (id, name) in &cases {
                        let cur = s
                            .case_types
                            .iter()
                            .find(|(c, _)| c == id)
                            .map(|(_, t)| *t)
                            .unwrap_or_else(|| CaseType::guess(name));
                        let mut sel = cur;
                        theme::form_row(ui, lw, name, |ui| {
                            egui::ComboBox::from_id_salt(("case_type", id))
                                .selected_text(tr(sel.label()))
                                .show_ui(ui, |ui| {
                                    for t in CaseType::ALL {
                                        ui.selectable_value(&mut sel, t, tr(t.label()));
                                    }
                                });
                        });
                        if sel != cur {
                            s.case_types.retain(|(c, _)| c != id);
                            s.case_types.push((*id, sel));
                        }
                    }
                    theme::num_range_row(ui, lw, "GB γG", &mut s.gb_gamma_g, 0.0..=3.0);
                    theme::num_range_row(ui, lw, "GB γG favourable", &mut s.gb_gamma_g_fav, 0.0..=3.0);
                    theme::num_range_row(ui, lw, "GB γQ", &mut s.gb_gamma_q, 0.0..=3.0);
                    theme::num_range_row(ui, lw, "GB ψc live", &mut s.gb_psi_live, 0.0..=1.0);
                    theme::num_range_row(ui, lw, "GB ψc wind", &mut s.gb_psi_wind, 0.0..=1.0);
                    theme::num_range_row(ui, lw, "GB ψc snow", &mut s.gb_psi_snow, 0.0..=1.0);
                    theme::num_range_row(ui, lw, "GB seismic γG", &mut s.gb_seis_gamma_g, 0.0..=3.0);
                    theme::num_range_row(ui, lw, "GB seismic γEh", &mut s.gb_seis_gamma_e, 0.0..=3.0);
                    theme::num_range_row(ui, lw, "GB seismic ψ", &mut s.gb_seis_psi, 0.0..=1.0);
                    theme::num_range_row(ui, lw, "ASCE live factor with W/E", &mut s.asce_live_factor, 0.0..=1.0);
                    for c in &d.preview {
                        let terms: Vec<String> = c
                            .terms
                            .iter()
                            .map(|(id, f)| {
                                let name = cases
                                    .iter()
                                    .find(|(cid, _)| cid == id)
                                    .map(|(_, n)| n.as_str())
                                    .unwrap_or("?");
                                format!("{f:.2}·{name}")
                            })
                            .collect();
                        ui.label(theme::small(format!("{}: {}", c.name, terms.join(" + "))));
                    }
                }
                AnalysisTool::Lateral => {
                    ui.label(theme::small(tr(
                        "Storey lateral forces as a new static load case. Wind: GB 50009 basic wk = βz·μs·μz·w0 (μz height law partial). Seismic: GB 50011 equivalent lateral force α(T1)·0.85·Geq distributed by Gi·Hi^k. All coefficients editable (partial defaults).",
                    )));
                    let s = &mut d.data.lateral;
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut s.kind, 0, tr("Wind (GB 50009)"));
                        ui.radio_value(&mut s.kind, 1, tr("Seismic ELF (GB 50011)"));
                        ui.label(tr("Direction"));
                        ui.radio_value(&mut s.dir, 0, "X");
                        ui.radio_value(&mut s.dir, 1, "Y");
                    });
                    if s.kind == 0 {
                        theme::num_range_row(ui, lw, "w0 (kN/m²)", &mut s.w0_knm2, 0.0..=5.0);
                        theme::num_range_row(ui, lw, "μs shape", &mut s.mu_s, 0.0..=3.0);
                        theme::num_range_row(ui, lw, "βz gust", &mut s.beta_z, 0.0..=3.0);
                        theme::num_range_row(ui, lw, "Loaded width (m)", &mut s.width, 0.1..=500.0);
                        theme::num_range_row(ui, lw, "μz exponent", &mut s.mu_z_exp, 0.0..=1.0);
                        if let Some(model) = app.project.model.as_ref() {
                            let mut m = model.clone();
                            if let Ok(()) = m.edit_loads(|l| l.analysis_round = d.data.clone()) {
                                for (z, f) in wind_storey_forces(&m) {
                                    ui.label(theme::small(trf!(
                                        "z = {:.2} m: F = {:.1} kN",
                                        "z = {:.2} m：F = {:.1} kN",
                                        z,
                                        f / 1000.0
                                    )));
                                }
                            }
                        }
                    } else {
                        theme::num_range_row(ui, lw, "αmax", &mut s.alpha_max, 0.0..=2.0);
                        theme::num_range_row(ui, lw, "Tg (s)", &mut s.tg, 0.05..=2.0);
                        theme::num_range_row(ui, lw, "Damping ratio ζ", &mut s.zeta, 0.0..=0.5);
                        theme::num_range_row(ui, lw, "T1 (s, 0 = modal)", &mut s.period, 0.0..=20.0);
                        theme::num_range_row(ui, lw, "Equivalent weight factor", &mut s.eq_factor, 0.0..=1.0);
                        theme::num_range_row(ui, lw, "Height exponent k", &mut s.height_exp, 0.0..=3.0);
                        if let Some(model) = app.project.model.as_ref() {
                            let mut m = model.clone();
                            if m.edit_loads(|l| l.analysis_round = d.data.clone()).is_ok() {
                                match seismic_storey_forces(&m) {
                                    Ok((forces, alpha, period)) => {
                                        ui.label(theme::small(trf!(
                                            "T1 = {:.3} s, α = {:.4}",
                                            "T1 = {:.3} s，α = {:.4}",
                                            period,
                                            alpha
                                        )));
                                        for (z, f) in forces {
                                            ui.label(theme::small(trf!(
                                                "z = {:.2} m: F = {:.1} kN",
                                                "z = {:.2} m：F = {:.1} kN",
                                                z,
                                                f / 1000.0
                                            )));
                                        }
                                    }
                                    Err(e) => {
                                        ui.colored_label(ui.visuals().error_fg_color, e);
                                    }
                                }
                            }
                        }
                    }
                }
                AnalysisTool::Hysteresis => {
                    ui.label(theme::small(tr(
                        "Force-deformation loops recorded during the last nonlinear time-history run: hinges (theta-M), isolation/damping devices (d-F, viscous force captured at commit) and fibre member-end sections (kappa-M, trapezoidal loop-work energy, partial). Run (background) re-runs the nonlinear time history with the Time History settings. Recording cap and stride are in the Nonlinear settings / result warnings.",
                    )));
                    // Record cap editable here too (same settings).
                    theme::int_range_row(
                        ui,
                        lw,
                        "Hysteresis record cap (points, 0 = off)",
                        &mut d.nl.th_history_max_points,
                        0..=200_000,
                    );
                    match &output {
                        Some(AnalysisRoundOutput::NonlinearTimeHistory { output: out, .. })
                            if !out.hysteresis.is_empty() =>
                        {
                            if d.hysteresis_idx >= out.hysteresis.len() {
                                d.hysteresis_idx = 0;
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tr("Loop"));
                                egui::ComboBox::from_id_salt("hysteresis_loop")
                                    .selected_text(out.hysteresis[d.hysteresis_idx].label.clone())
                                    .width(320.0)
                                    .show_ui(ui, |ui| {
                                        for (i, e) in out.hysteresis.iter().enumerate() {
                                            ui.selectable_value(
                                                &mut d.hysteresis_idx,
                                                i,
                                                e.label.clone(),
                                            );
                                        }
                                    });
                                ui.checkbox(&mut d.hysteresis_energy, tr("Dissipated energy curve"));
                            });
                            let e = &out.hysteresis[d.hysteresis_idx];
                            if let Some(series) = out.series(e) {
                                // Display decimation: stride to <= 4000
                                // segments, endpoints kept.
                                let stride = series.points.len().div_ceil(4000).max(1);
                                let mut loop_pts: Vec<[f64; 2]> = series
                                    .points
                                    .iter()
                                    .step_by(stride)
                                    .map(|p| [p[0] * e.deform_scale, p[1] * e.force_scale])
                                    .collect();
                                if let Some(last) = series.points.last() {
                                    let lp = [last[0] * e.deform_scale, last[1] * e.force_scale];
                                    if loop_pts.last() != Some(&lp) {
                                        loop_pts.push(lp);
                                    }
                                }
                                let backbone: Vec<[f64; 2]> = series
                                    .backbone
                                    .iter()
                                    .map(|p| [p[0] * e.deform_scale, p[1] * e.force_scale])
                                    .collect();
                                plot(
                                    ui,
                                    &loop_pts,
                                    if backbone.len() >= 2 {
                                        Some(&backbone)
                                    } else {
                                        None
                                    },
                                    None,
                                    &format!("{} ({})", tr("Deformation"), e.deform_unit),
                                    &format!("{} ({})", tr("Force"), e.force_unit),
                                );
                                ui.label(theme::small(trf!(
                                    "{} stored point(s), record stride {}, peak |deformation| = {:.4e} {}, peak |force| = {:.4e} {}, dissipated = {:.1} J{}",
                                    "已存 {} 点，记录步距 {}，峰值 |变形| = {:.4e} {}，峰值 |力| = {:.4e} {}，耗能 = {:.1} J{}",
                                    series.points.len(),
                                    out.result.history_stride,
                                    series.peak_deform() * e.deform_scale,
                                    e.deform_unit,
                                    series.peak_force() * e.force_scale,
                                    e.force_unit,
                                    series.dissipated(),
                                    if backbone.len() >= 2 {
                                        tr(" (second curve: backbone)")
                                    } else {
                                        ""
                                    }
                                )));
                                if d.hysteresis_energy {
                                    let dt = if out.result.times.len() >= 2 {
                                        out.result.times[1] - out.result.times[0]
                                    } else {
                                        0.0
                                    };
                                    let energy: Vec<[f64; 2]> = series
                                        .points
                                        .iter()
                                        .enumerate()
                                        .step_by(stride)
                                        .map(|(i, p)| {
                                            [i as f64 * out.result.history_stride.max(1) as f64 * dt, p[2]]
                                        })
                                        .collect();
                                    plot(ui, &energy, None, None, "t (s)", "E (J)");
                                }
                            }
                            for w in &out.warnings {
                                ui.colored_label(ui.visuals().warn_fg_color, w);
                            }
                        }
                        _ => {
                            ui.label(theme::small(tr(
                                "No recorded hysteresis yet — Run (background) the nonlinear time history first (hinges / devices / fibre from the Nonlinear settings; record cap above 0).",
                            )));
                        }
                    }
                }
                AnalysisTool::TimeHistoryFunctions => {
                    time_functions_ui(ui, lw, &mut d);
                }
                AnalysisTool::DynamicNodalLoads => {
                    dynamic_loads_ui(ui, lw, &mut d, &node_ids);
                }
                AnalysisTool::ResultFunctions => {
                    result_functions_ui(ui, lw, &mut d, &node_ids, &member_ids, &gl_ids, &member_geom, &output);
                }
                AnalysisTool::VehicleLibrary => {
                    ui.label(theme::small(tr(
                        "Axle-train and lane-load presets from secondary sources (partial). Truck + lane act together in the codes; here they are separate vehicles — combine cases by superposition. Values stay editable in the Vehicles dialog after insertion.",
                    )));
                    let presets = vehicle_presets();
                    for (i, p) in presets.iter().enumerate() {
                        ui.radio_value(&mut d.vehicle_idx, i, p.name);
                        if d.vehicle_idx == i {
                            ui.label(theme::small(p.note));
                        }
                    }
                }
            }
            if matches!(
                d.tool,
                AnalysisTool::TimeHistory
                    | AnalysisTool::Spectrum
                    | AnalysisTool::ResultFunctions
                    | AnalysisTool::Hysteresis
                    | AnalysisTool::Pushover
                    | AnalysisTool::Harmonic
                    | AnalysisTool::Nonlinear
            ) {
                theme::form_row(ui, lw, tr("CSV path"), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.csv_path).desired_width(380.0));
                });
            }
            if d.tool == AnalysisTool::Nonlinear {
                theme::form_row(ui, lw, tr("Report path"), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.report_path).desired_width(380.0));
                });
            }
            if let Some(m) = &d.message {
                ui.label(theme::small(m.clone()));
            }
            if let Some(e) = &d.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
        },
        Some(footer),
    );

    if reset {
        if d.tool == AnalysisTool::ResultFunctions {
            // Reset clears only the result-function definitions
            // in the draft (Apply commits; Close discards).
            d.dynamic.result_functions.clear();
            d.dynamic.concurrent_groups.clear();
            d.rf_sel = 0;
        } else if matches!(
            d.tool,
            AnalysisTool::TimeHistoryFunctions | AnalysisTool::DynamicNodalLoads
        ) {
            // Reset clears the dynamic definitions in the draft
            // (Apply commits; Close discards).
            d.dynamic = DynamicLoadData::default();
            d.fn_sel = 0;
            d.fn_points.clear();
            d.fn_points_for = 0;
        } else if matches!(d.tool, AnalysisTool::Nonlinear | AnalysisTool::FibreSection) {
            d.nl = NonlinearSettings::default();
        } else if d.tool == AnalysisTool::SectionOptimize {
            d.opt = OptimizeSettings::default();
        } else {
            d.data = AnalysisRoundData::default();
        }
        d.preview.clear();
    }
    if apply {
        match commit_fn_points(&mut d) {
            Ok(()) => {
                if apply_settings(app, &d) {
                    d.message = Some(tr("Settings applied").to_string());
                    d.error = None;
                }
            }
            Err(e) => d.error = Some(e),
        }
    }
    if false && apply_settings(app, &d) {
        d.message = Some(tr("Settings applied").to_string());
        d.error = None;
    }
    if preview && let Some(model) = app.project.model.clone() {
        let mut m = model;
        let _ = m.edit_loads(|l| l.analysis_round = d.data.clone());
        d.preview = generate_combinations(&m);
        d.message = Some(trf!(
            "{} combinations previewed",
            "已预览 {} 个组合",
            d.preview.len()
        ));
    }
    if apply_combos
        && apply_settings(app, &d)
        && let Some(mut model) = app.project.model.clone()
    {
        let combos = generate_combinations(&model);
        match apply_combinations(&mut model, &combos) {
            Ok(n) => {
                if app.commit_edit(model, tr("Auto Load Combinations")) {
                    d.message = Some(trf!("{} combinations generated", "已生成 {} 个组合", n));
                    d.error = None;
                }
            }
            Err(e) => d.error = Some(e),
        }
    }
    if gen_lateral
        && apply_settings(app, &d)
        && let Some(mut model) = app.project.model.clone()
    {
        match generate_lateral_case(&mut model) {
            Ok(name) => {
                if app.commit_edit(model, tr("Lateral Load Generator")) {
                    d.message = Some(trf!("Load case {} generated", "已生成荷载工况 {}", name));
                    d.error = None;
                }
            }
            Err(e) => d.error = Some(e),
        }
    }
    if add_vehicle {
        let presets = vehicle_presets();
        if let (Some(mut model), Some(preset)) =
            (app.project.model.clone(), presets.get(d.vehicle_idx))
        {
            match add_vehicle_preset(&mut model, preset) {
                Ok(name) => {
                    if app.commit_edit(model, tr("Vehicle Library (HL-93/LM1/AS 5100)")) {
                        d.message = Some(trf!("Vehicle {} added", "已添加车辆 {}", name));
                        d.error = None;
                    }
                }
                Err(e) => d.error = Some(e),
            }
        }
    }
    if apply_opt {
        // X2: never apply a proposal computed on an older revision
        // to the edited model.
        let revision = app.project.model.as_ref().map(|m| m.revision());
        match app
            .analysis_round
            .current_output(AnalysisOutputKind::Optimize, revision)
        {
            Some(AnalysisRoundOutput::Optimize { proposal }) => {
                let proposal = (**proposal).clone();
                if let Some(mut model) = app.project.model.clone() {
                    match apply_proposal(&mut model, &proposal) {
                        Ok(n) => {
                            if app.commit_edit(model, tr("Section Optimization")) {
                                d.message = Some(trf!(
                                    "Proposal applied: {} member(s) resized",
                                    "已应用建议：{} 个单元已调整截面",
                                    n
                                ));
                                d.error = None;
                            }
                        }
                        Err(e) => d.error = Some(e),
                    }
                }
            }
            _ => {
                let stale = app
                    .analysis_round
                    .stale_tool_kinds(AnalysisTool::SectionOptimize, revision);
                d.error = Some(if stale.is_empty() {
                    tr("No optimisation proposal — run first").to_string()
                } else {
                    outdated_message(&stale)
                });
            }
        }
    }
    if export_csv {
        // X2: export reads only this tool's current-revision slot;
        // a stale result is blocked with the outdated message
        // instead of silently writing the old curve.
        let revision = app.project.model.as_ref().map(|m| m.revision());
        let current = app.analysis_round.tool_output(d.tool, revision);
        let text = if d.tool == AnalysisTool::Hysteresis {
            match current {
                Some(AnalysisRoundOutput::NonlinearTimeHistory { output, .. })
                    if !output.hysteresis.is_empty() =>
                {
                    Some(hysteresis_csv(output))
                }
                _ => None,
            }
        } else if d.tool == AnalysisTool::ResultFunctions {
            // TH1b: peaks + concurrent table + wide series of the
            // draft definitions on the current-revision run.
            match (current, app.project.model.as_ref()) {
                (Some(out), Some(model)) => {
                    let (hist, summary) = th_histories(out);
                    match hist {
                        Some(hist) => result_functions_csv(
                            &d.dynamic,
                            &hist,
                            &|id| model.node_index(apus::edit_model::NodeId(id)),
                            &summary,
                        )
                        .ok(),
                        None => None,
                    }
                }
                _ => None,
            }
        } else if d.tool == AnalysisTool::Spectrum {
            // The cache is keyed by model revision (above), so a
            // stale run has no cache to export.
            app.analysis_round
                .spectrum_cache
                .as_ref()
                .filter(|_| current.is_some())
                .map(|c| c.csv.clone())
        } else {
            match current {
                Some(AnalysisRoundOutput::TimeHistory {
                    result, node, dir, ..
                }) => Some(th_csv(result, *node, *dir)),
                Some(AnalysisRoundOutput::Harmonic { result, node, dir }) => {
                    Some(harmonic_csv(result, *node, *dir))
                }
                Some(AnalysisRoundOutput::Pushover { result, .. }) => Some(pushover_csv(result)),
                Some(AnalysisRoundOutput::Nonlinear { output }) => Some(nonlinear_csv(output)),
                Some(AnalysisRoundOutput::NonlinearTimeHistory { output, node, dir }) => {
                    Some(nonlinear_th_csv(output, *node, *dir))
                }
                Some(AnalysisRoundOutput::Optimize { .. }) | None => None,
            }
        };
        match text {
            Some(text) => match std::fs::write(&d.csv_path, &text) {
                Ok(()) => {
                    d.message = Some(trf!(
                        "Written {} ({} bytes)",
                        "已写入 {}（{} 字节）",
                        d.csv_path,
                        text.len()
                    ));
                    d.error = None;
                }
                Err(e) => d.error = Some(trf!("write failed: {e}", "写入失败：{e}")),
            },
            None => {
                let stale = app.analysis_round.stale_tool_kinds(d.tool, revision);
                d.error = Some(if stale.is_empty() {
                    tr("No analysis result — run the analysis").to_string()
                } else {
                    outdated_message(&stale)
                });
            }
        }
    }
    if export_report {
        let revision = app.project.model.as_ref().map(|m| m.revision());
        let text = match app
            .analysis_round
            .current_output(AnalysisOutputKind::Nonlinear, revision)
        {
            Some(AnalysisRoundOutput::Nonlinear { output }) => {
                Some(nonlinear_report(&output.settings, output))
            }
            _ => None,
        };
        match text {
            Some(text) => match std::fs::write(&d.report_path, &text) {
                Ok(()) => {
                    d.message = Some(trf!(
                        "Written {} ({} bytes)",
                        "已写入 {}（{} 字节）",
                        d.report_path,
                        text.len()
                    ));
                    d.error = None;
                }
                Err(e) => d.error = Some(trf!("write failed: {e}", "写入失败：{e}")),
            },
            None => {
                let stale = app
                    .analysis_round
                    .stale_tool_kinds(AnalysisTool::Nonlinear, revision);
                d.error = Some(if stale.is_empty() {
                    tr("No analysis result — run the analysis").to_string()
                } else {
                    outdated_message(&stale)
                });
            }
        }
    }
    if run && d.tool == AnalysisTool::Hysteresis {
        d.data.th.method = 2;
    }
    if run
        && commit_fn_points(&mut d)
            .map_err(|e| d.error = Some(e))
            .is_ok()
        && apply_settings(app, &d)
    {
        let request = match d.tool {
            AnalysisTool::TimeHistory
            | AnalysisTool::Spectrum
            | AnalysisTool::ResultFunctions
            | AnalysisTool::Hysteresis => {
                if d.data.th.ground_enabled && d.data.th.source == GroundSource::File {
                    match std::fs::read_to_string(&d.data.th.record_path) {
                        Ok(text) => match parse_record_detailed(&text, d.data.th.dt) {
                            Ok(rec) => {
                                if !rec.warnings.is_empty() {
                                    d.message = Some(rec.warnings.join("; "));
                                }
                                Some(AnalysisRequest::TimeHistory(Some((rec.dt, rec.accel))))
                            }
                            Err(e) => {
                                d.error = Some(e);
                                None
                            }
                        },
                        Err(e) => {
                            d.error = Some(trf!("read failed: {e}", "读取失败：{e}"));
                            None
                        }
                    }
                } else {
                    Some(AnalysisRequest::TimeHistory(None))
                }
            }
            AnalysisTool::Harmonic => Some(AnalysisRequest::Harmonic),
            AnalysisTool::Pushover => Some(AnalysisRequest::Pushover),
            AnalysisTool::Nonlinear => Some(AnalysisRequest::Nonlinear),
            AnalysisTool::SectionOptimize => Some(AnalysisRequest::Optimize),
            _ => None,
        };
        if let Some(req) = request {
            app.analysis_round.request = Some(req);
            if app.start_job(crate::ui::jobs::JobKind::AnalysisRound) {
                d.error = None;
                d.message = Some(tr("Running in the background…").to_string());
            } else {
                app.analysis_round.request = None;
            }
        }
    }
    if open && !close {
        app.analysis_round.draft = Some(d);
    }
}

/// `NX_ANALYSIS_DEMO=th|push|harm|combo|lat|veh|nl` (debug builds only)
/// stages a screenshot on the portal frame (`nl` uses the nonlinear demo
/// preset and pre-runs it so the curve/status tables show).
#[cfg(debug_assertions)]
pub(crate) fn apply_demo(app: &mut ViewportApp) {
    let Ok(scenario) = std::env::var("NX_ANALYSIS_DEMO") else {
        return;
    };
    if scenario == "fibre" {
        app.load_preset(crate::model::PresetModel::NonlinearDemo);
        app.open_analysis_tool(AnalysisTool::FibreSection);
        app.analysis_round.pin_right = true;
        if let Some(d) = app.analysis_round.draft.as_mut() {
            // Show a dissipating Clough loop + fibre assignment.
            d.nl.hysteresis.model = 2;
            d.nl.fibre.assign_mode = 1;
        }
        return;
    }
    if scenario == "opt" {
        app.load_preset(crate::model::PresetModel::Portal);
        app.open_analysis_tool(AnalysisTool::SectionOptimize);
        app.analysis_round.pin_right = true;
        return;
    }
    if scenario == "nlth" {
        app.load_preset(crate::model::PresetModel::NonlinearDemo);
        app.open_analysis_tool(AnalysisTool::TimeHistory);
        app.analysis_round.pin_right = true;
        if let Some(d) = app.analysis_round.draft.as_mut() {
            d.data.th.method = 2;
            d.data.th.duration = 3.0;
        }
        if let Some(model) = app.project.model.clone() {
            let mut m = model;
            if let Some(d) = app.analysis_round.draft.as_ref() {
                let _ = m.edit_loads(|l| l.analysis_round = d.data.clone());
            }
            if let Ok(out) = apus::analysis_round::run_time_history(&m, None) {
                let rev = app
                    .project
                    .model
                    .as_ref()
                    .map(|m| m.revision())
                    .unwrap_or_else(|| m.revision());
                app.analysis_round.store_output(rev, out);
            }
        }
        return;
    }
    if scenario == "nl" {
        app.load_preset(crate::model::PresetModel::NonlinearDemo);
        app.open_analysis_tool(AnalysisTool::Nonlinear);
        app.analysis_round.pin_right = true;
        if let Some(model) = app.project.model.as_ref()
            && let Ok(out) = apus::nonlinear::run_nonlinear(model)
        {
            app.analysis_round.store_output(
                model.revision(),
                AnalysisRoundOutput::Nonlinear {
                    output: Box::new(out),
                },
            );
        }
        return;
    }
    if scenario == "pp2b_hyst" {
        // PP2b screenshot: nonlinear demo, pre-run nonlinear TH,
        // open the hysteresis viewer on the first loop.
        app.load_preset(crate::model::PresetModel::NonlinearDemo);
        app.open_analysis_tool(AnalysisTool::Hysteresis);
        app.analysis_round.pin_right = true;
        if let Some(model) = app.project.model.clone() {
            let mut m = model;
            if let Some(d) = app.analysis_round.draft.as_mut() {
                d.data.th.method = 2;
                d.data.th.duration = 6.0;
                d.data.th.pga = 9.0;
                d.nl.my_knm = 2.0;
                d.nl.hysteresis.model = 2;
                d.nl.theta_y = 0.0005;
                let data = d.data.clone();
                let nl = d.nl.clone();
                let _ = m.edit_loads(|l| {
                    l.analysis_round = data;
                    l.nonlinear = nl;
                });
            }
            if let Ok(out) = apus::analysis_round::run_time_history(&m, None) {
                // Screenshot: show the loop with the largest
                // dissipated energy (most representative).
                if let apus::analysis_round::AnalysisRoundOutput::NonlinearTimeHistory {
                    output,
                    ..
                } = &out
                    && let Some(d) = app.analysis_round.draft.as_mut()
                {
                    d.hysteresis_idx = output
                        .hysteresis
                        .iter()
                        .enumerate()
                        .max_by(|(_, a), (_, b)| {
                            let da = output.series(a).map_or(0.0, |s| s.dissipated());
                            let db = output.series(b).map_or(0.0, |s| s.dissipated());
                            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                        })
                        .map_or(0, |(i, _)| i);
                }
                let rev = app
                    .project
                    .model
                    .as_ref()
                    .map(|m| m.revision())
                    .unwrap_or_else(|| m.revision());
                app.analysis_round.store_output(rev, out);
            }
        }
        return;
    }
    if scenario == "pp2a_fft" {
        // PP2a screenshot: pre-run the time history, open the FFT /
        // floor-spectrum dialog on the absolute-acceleration channel.
        app.load_preset(crate::model::PresetModel::Portal);
        app.open_analysis_tool(AnalysisTool::Spectrum);
        app.analysis_round.pin_right = true;
        if let Some(model) = app.project.model.clone() {
            let mut m = model;
            if let Some(d) = app.analysis_round.draft.as_ref() {
                let _ = m.edit_loads(|l| l.analysis_round = d.data.clone());
            }
            if let Ok(out) = apus::analysis_round::run_time_history(&m, None) {
                let rev = app
                    .project
                    .model
                    .as_ref()
                    .map(|m| m.revision())
                    .unwrap_or_else(|| m.revision());
                app.analysis_round.store_output(rev, out);
            }
        }
        return;
    }
    if scenario.starts_with("th1b") || scenario.starts_with("th2a") || scenario == "th2b_fd" {
        // TH1b screenshots: portal with a seeded time varying
        // static load + result functions; the result-functions
        // shot pre-runs the time history so peaks/concurrent
        // values and the curve are visible.
        app.load_preset(crate::model::PresetModel::Portal);
        let case_id = app
            .project
            .model
            .as_ref()
            .and_then(|m| m.load_cases().first().map(|c| c.id.0))
            .unwrap_or(0);
        let tool = match scenario.as_str() {
            "th1b_rf" | "th2a_rf" | "th2b_fd" => AnalysisTool::ResultFunctions,
            _ => AnalysisTool::TimeHistory,
        };
        let first_member = app
            .project
            .model
            .as_ref()
            .and_then(|m| m.members().first().map(|x| x.id.0))
            .unwrap_or(0);
        let first_node = app
            .project
            .model
            .as_ref()
            .and_then(|m| m.nodes().first().map(|x| x.id.0))
            .unwrap_or(0);
        app.open_analysis_tool(tool);
        app.analysis_round.pin_right = true;
        if let Some(d) = app.analysis_round.draft.as_mut() {
            d.dynamic.functions = vec![TimeFunction {
                id: 1,
                name: "RampHold".into(),
                unit: TimeFunctionUnit::Dimensionless,
                outside: OutsideInterval::Hold,
                points: vec![[0.0, 0.0], [0.5, 1.0], [1.0, 0.4], [1.5, 0.0]],
                source: String::new(),
            }];
            d.dynamic.next_function_id = 2;
            d.dynamic.time_varying = vec![TimeVaryingStaticLoad {
                id: 1,
                case: case_id,
                function: 1,
                factor: 1.0,
                enabled: true,
                arrival: 0.0,
            }];
            d.dynamic.next_time_varying_id = 2;
            d.dynamic.result_functions = vec![
                ResultFunction {
                    id: 1,
                    name: "UxRoof".into(),
                    channel: ResultChannel::Disp,
                    node: 2,
                    dir: 0,
                    member: 0,
                    end: 0,
                },
                ResultFunction {
                    id: 2,
                    name: "BaseX".into(),
                    channel: ResultChannel::BaseShear,
                    node: 0,
                    dir: 0,
                    member: 0,
                    end: 0,
                },
                // TH2a force channels (recorded at run time).
                ResultFunction {
                    id: 3,
                    name: "MyCol".into(),
                    channel: ResultChannel::MemberForce,
                    node: 0,
                    dir: 4,
                    member: first_member,
                    end: 1,
                },
                ResultFunction {
                    id: 4,
                    name: "RxBase".into(),
                    channel: ResultChannel::Reaction,
                    node: first_node,
                    dir: 0,
                    member: 0,
                    end: 0,
                },
            ];
            d.dynamic.next_result_function_id = 5;
            d.dynamic.concurrent_groups = vec![ConcurrentResultGroup {
                id: 1,
                name: "G1".into(),
                governing: 1,
                members: vec![1, 2, 3, 4],
            }];
            d.dynamic.next_concurrent_group_id = 2;
            d.rf_sel = 1;
            d.fd_comp = 4;
            d.fd_gov = 3;
            d.data.th.ground_enabled = false;
            d.data.th.dynamic_enabled = false;
            d.data.th.time_varying_enabled = true;
            d.data.th.duration = 2.0;
            d.data.th.dt = 0.01;
        }
        if matches!(scenario.as_str(), "th1b_rf" | "th2a_rf" | "th2b_fd")
            && let Some(model) = app.project.model.clone()
        {
            let mut m = model;
            if let Some(d) = app.analysis_round.draft.as_ref() {
                let dynamic = d.dynamic.clone();
                let data = d.data.clone();
                let _ = m.edit_loads(|l| {
                    l.dynamic = dynamic;
                    l.analysis_round = data;
                });
            }
            if let Ok(out) = apus::analysis_round::run_time_history(&m, None) {
                let rev = app
                    .project
                    .model
                    .as_ref()
                    .map(|m| m.revision())
                    .unwrap_or_else(|| m.revision());
                app.analysis_round.store_output(rev, out);
            }
        }
        return;
    }
    if scenario.starts_with("th1a") || scenario == "th2b_dyn" {
        // TH1a screenshots: portal with seeded draft definitions.
        app.load_preset(crate::model::PresetModel::Portal);
        let tool = match scenario.as_str() {
            "th1a_dyn" | "th2b_dyn" => AnalysisTool::DynamicNodalLoads,
            "th1a_th" => AnalysisTool::TimeHistory,
            "th1a_harm" => AnalysisTool::Harmonic,
            _ => AnalysisTool::TimeHistoryFunctions,
        };
        app.open_analysis_tool(tool);
        app.analysis_round.pin_right = true;
        if let Some(d) = app.analysis_round.draft.as_mut() {
            d.dynamic.functions = vec![
                TimeFunction {
                    id: 1,
                    name: "Pulse".into(),
                    unit: TimeFunctionUnit::Dimensionless,
                    outside: OutsideInterval::Zero,
                    points: vec![[0.0, 0.0], [0.2, 1.0], [0.5, -0.6], [0.8, 0.0]],
                    source: String::new(),
                },
                TimeFunction {
                    id: 2,
                    name: "ElCentro-like".into(),
                    unit: TimeFunctionUnit::G,
                    outside: OutsideInterval::Hold,
                    points: vec![
                        [0.0, 0.0],
                        [0.5, 0.12],
                        [1.0, -0.28],
                        [1.5, 0.31],
                        [2.0, -0.1],
                        [3.0, 0.0],
                    ],
                    source: "record.txt".into(),
                },
            ];
            d.dynamic.next_function_id = 3;
            d.dynamic.loads = vec![DynamicNodalLoad {
                id: 1,
                node: 2,
                function: 1,
                factor: 1.5,
                components: [80_000.0, 0.0, -20_000.0, 0.0, 5_000.0, 0.0],
                enabled: true,
                // TH2b screenshot seed values.
                arrival: 0.75,
                phase_deg: -30.0,
            }];
            d.dynamic.next_load_id = 2;
            d.fn_sel = 1;
            d.fn_points_for = 1;
            d.fn_points = points_text(&d.dynamic.functions[0].points);
            d.data.th.source = GroundSource::Library;
            d.data.th.ground_function = 2;
            d.data.harmonic.excitation = 2;
        }
        return;
    }
    app.load_preset(crate::model::PresetModel::Portal);
    let tool = match scenario.as_str() {
        "push" => AnalysisTool::Pushover,
        "harm" => AnalysisTool::Harmonic,
        "combo" => AnalysisTool::AutoCombo,
        "lat" => AnalysisTool::Lateral,
        "veh" => AnalysisTool::VehicleLibrary,
        _ => AnalysisTool::TimeHistory,
    };
    app.open_analysis_tool(tool);
    app.analysis_round.pin_right = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_labels() {
        for t in AnalysisTool::ALL {
            assert!(!t.label().is_empty());
        }
    }

    fn th_output() -> AnalysisRoundOutput {
        AnalysisRoundOutput::TimeHistory {
            result: Box::default(),
            node: 0,
            dir: 0,
            method: 0,
        }
    }

    fn pushover_output() -> AnalysisRoundOutput {
        AnalysisRoundOutput::Pushover {
            result: Box::default(),
            capacity: Vec::new(),
            demand: Vec::new(),
            performance: None,
        }
    }

    /// X2 静默坑 2: split slots — running a time history must not
    /// overwrite the pushover result (and vice versa).
    #[test]
    fn split_slots_do_not_overwrite_each_other() {
        let mut st = AnalysisState::default();
        st.store_output(7, pushover_output());
        st.store_output(7, th_output());
        assert!(matches!(
            st.current_output(AnalysisOutputKind::Pushover, Some(7)),
            Some(AnalysisRoundOutput::Pushover { .. })
        ));
        assert!(matches!(
            st.current_output(AnalysisOutputKind::TimeHistory, Some(7)),
            Some(AnalysisRoundOutput::TimeHistory { .. })
        ));
        // Re-running one type replaces only its own slot.
        st.store_output(8, th_output());
        assert!(
            st.current_output(AnalysisOutputKind::TimeHistory, Some(8))
                .is_some()
        );
        assert!(st.is_stale(AnalysisOutputKind::Pushover, Some(8)));
    }

    /// X2 静默坑 2: after a model edit (revision moves) every
    /// consumer-facing accessor hides the old result and reports it
    /// stale, so dialogs/animation/export cannot silently use it.
    #[test]
    fn stale_results_are_hidden_and_flagged() {
        let mut st = AnalysisState::default();
        st.store_output(3, pushover_output());
        st.store_output(3, th_output());
        // Current revision: visible, not stale.
        assert!(st.tool_output(AnalysisTool::Pushover, Some(3)).is_some());
        assert!(st.current_time_history(Some(3)).is_some());
        assert!(
            st.stale_tool_kinds(AnalysisTool::Pushover, Some(3))
                .is_empty()
        );
        // Model edited: hidden everywhere, flagged stale.
        assert!(st.tool_output(AnalysisTool::Pushover, Some(4)).is_none());
        assert!(st.current_time_history(Some(4)).is_none());
        assert!(st.is_stale(AnalysisOutputKind::Pushover, Some(4)));
        assert_eq!(
            st.stale_tool_kinds(AnalysisTool::Pushover, Some(4)),
            vec![AnalysisOutputKind::Pushover]
        );
        assert_eq!(
            st.stale_tool_kinds(AnalysisTool::TimeHistory, Some(4)),
            vec![AnalysisOutputKind::TimeHistory]
        );
        // No model at all counts as stale, never current.
        assert!(st.tool_output(AnalysisTool::Pushover, None).is_none());
        assert!(st.is_stale(AnalysisOutputKind::Pushover, None));
        // A kind never run is neither current nor stale.
        assert!(!st.is_stale(AnalysisOutputKind::Harmonic, Some(4)));
        assert!(
            st.stale_tool_kinds(AnalysisTool::Harmonic, Some(4))
                .is_empty()
        );
        // Outdated message names the kind (either language).
        let msg = outdated_message(&[AnalysisOutputKind::Pushover]);
        assert!(msg.contains("Pushover") || msg.contains("过期"), "{msg}");
    }

    /// Every literal passed to `tr` here, and every tool label, has a
    /// Chinese entry.
    #[test]
    fn zh_coverage() {
        let src = include_str!("analysis.rs");
        let mut missing = Vec::new();
        for pat in ["tr(\"", "trs(\""] {
            for (i, _) in src.match_indices(pat) {
                let rest = &src[i + pat.len()..];
                let end = rest.find('"').unwrap();
                let lit = &rest[..end];
                if lit.chars().any(|c| c.is_ascii_alphabetic()) && apus::i18n::zh(lit).is_none() {
                    missing.push(lit.to_string());
                }
            }
        }
        for t in AnalysisTool::ALL {
            if apus::i18n::zh(t.label()).is_none() {
                missing.push(t.label().to_string());
            }
        }
        assert!(missing.is_empty(), "untranslated: {missing:?}");
    }
}
