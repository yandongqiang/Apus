//! X2 cheap entries (post-V1 scope check part C): detail tables /
//! text reports / entry dialogs reusing existing solver output —
//! Beam Detail Analysis, Element Detail Results, Nodal Results of
//! RS, Bridge Girder Diagrams, Time History Text, Fiber Section
//! Results, the pushover cheap four (Deformations, Hinge
//! Properties Table, Text, Increment Functions), Main Control
//! Data, General Design Table / Section for Design / Perform
//! Batch Design, Change Tendon Profile, Creep Coefficient,
//! Concurrent Reaction / Joint Force Groups.
//!
//! Rules kept from the scope check: new commands only Ribbon +
//! command palette; Chinese UI default with live English (inline
//! `trf!` twins, registry labels already in the string table);
//! GUI-editable values with defaults + Reset; no viewport text;
//! partials labelled in the dialog; analysis-round results are
//! revision-filtered (stale results are hidden, never presented
//! as current); concurrent values are recomputed from the critical
//! arrangement, never spliced from envelopes; batch-design
//! summaries retain per-module partial flags.

use crate::ViewportApp;
use crate::ui::dock::DockableWindow;
use crate::ui::theme;
use apus::analysis_round::AnalysisRoundOutput;
use apus::app_state::{ActiveResult, AnalysisStatus, AppMessage};
use apus::edit_model::MemberId;
use apus::i18n::trs;
use apus::stage::CreepOverride;
use apus::trf;
use apus::x2cheap::{BatchLine, ConcurrentGroup, IncrementFunction};

use super::analysis::{AnalysisOutputKind, AnalysisTool};

/// Commands of this round (ribbon + palette only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum X2Tool {
    BeamDetail,
    ElementDetail,
    RsNodal,
    BridgeGirder,
    TimeHistoryText,
    FiberResults,
    PushoverDeformations,
    HingeTable,
    PushoverText,
    IncrementFunctions,
    MainControl,
    GeneralDesignTable,
    SectionForDesign,
    BatchDesign,
    ChangeTendonProfile,
    CreepCoefficient,
    ConcurrentReaction,
    ConcurrentJointForce,
}

impl X2Tool {
    pub const ALL: [X2Tool; 18] = [
        X2Tool::BeamDetail,
        X2Tool::ElementDetail,
        X2Tool::RsNodal,
        X2Tool::BridgeGirder,
        X2Tool::TimeHistoryText,
        X2Tool::FiberResults,
        X2Tool::PushoverDeformations,
        X2Tool::HingeTable,
        X2Tool::PushoverText,
        X2Tool::IncrementFunctions,
        X2Tool::MainControl,
        X2Tool::GeneralDesignTable,
        X2Tool::SectionForDesign,
        X2Tool::BatchDesign,
        X2Tool::ChangeTendonProfile,
        X2Tool::CreepCoefficient,
        X2Tool::ConcurrentReaction,
        X2Tool::ConcurrentJointForce,
    ];

    /// English label (Civil NX registry label where one exists).
    pub const fn label_en(self) -> &'static str {
        match self {
            X2Tool::BeamDetail => "Beam Detail Analysis",
            X2Tool::ElementDetail => "Element Detail Results",
            X2Tool::RsNodal => "Nodal Results of RS",
            X2Tool::BridgeGirder => "Bridge Girder Diagrams",
            X2Tool::TimeHistoryText => "Time History Text",
            X2Tool::FiberResults => "Analysis Results of Fiber Section",
            X2Tool::PushoverDeformations => "Pushover Deformations",
            X2Tool::HingeTable => "Pushover Hinge Properties Table",
            X2Tool::PushoverText => "Pushover Text",
            X2Tool::IncrementFunctions => "Pushover Increment Functions",
            X2Tool::MainControl => "Main Control Data",
            X2Tool::GeneralDesignTable => "General Design Table",
            X2Tool::SectionForDesign => "Section for Design",
            X2Tool::BatchDesign => "Perform Batch Design",
            X2Tool::ChangeTendonProfile => "Change Tendon Profile",
            X2Tool::CreepCoefficient => "Creep Coefficient for Construction Stage",
            X2Tool::ConcurrentReaction => "Concurrent Reaction Group",
            X2Tool::ConcurrentJointForce => "Concurrent Joint Force Group",
        }
    }

    /// Label in the current UI language.  Registry labels are in
    /// the string table; the one composed label carries its twin.
    pub fn label(self) -> String {
        match self {
            X2Tool::PushoverDeformations => {
                trf!("Pushover Deformations", "推覆变形图")
            }
            t => trs(t.label_en()).to_string(),
        }
    }

    /// Palette category.
    pub const fn category(self) -> crate::ui::commands::CommandCategory {
        use crate::ui::commands::CommandCategory as C;
        match self {
            X2Tool::IncrementFunctions
            | X2Tool::ChangeTendonProfile
            | X2Tool::CreepCoefficient
            | X2Tool::ConcurrentReaction
            | X2Tool::ConcurrentJointForce => C::Edit,
            X2Tool::MainControl | X2Tool::BatchDesign => C::Analysis,
            _ => C::View,
        }
    }

    /// Workflow stage for palette grouping.
    pub const fn stage(self) -> super::registry::WorkflowStage {
        use super::registry::WorkflowStage as W;
        match self {
            X2Tool::ChangeTendonProfile
            | X2Tool::CreepCoefficient
            | X2Tool::ConcurrentReaction
            | X2Tool::ConcurrentJointForce => W::Loads,
            X2Tool::IncrementFunctions | X2Tool::MainControl => W::Analysis,
            X2Tool::GeneralDesignTable | X2Tool::SectionForDesign | X2Tool::BatchDesign => {
                W::Design
            }
            _ => W::Results,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            X2Tool::BeamDetail => "results.beam_detail_analysis",
            X2Tool::ElementDetail => "results.element_detail_results",
            X2Tool::RsNodal => "results.nodal_results_of_rs",
            X2Tool::BridgeGirder => "results.bridge_girder_diagrams",
            X2Tool::TimeHistoryText => "results.time_history_text",
            X2Tool::FiberResults => "results.fiber_section_results",
            X2Tool::PushoverDeformations => "pushover.deformations",
            X2Tool::HingeTable => "pushover.hinge_properties_table",
            X2Tool::PushoverText => "pushover.text",
            X2Tool::IncrementFunctions => "pushover.increment_functions",
            X2Tool::MainControl => "analysis.main_control_data",
            X2Tool::GeneralDesignTable => "design.general_design_table",
            X2Tool::SectionForDesign => "design.section_for_design",
            X2Tool::BatchDesign => "design.perform_batch_design",
            X2Tool::ChangeTendonProfile => "load.change_tendon_profile",
            X2Tool::CreepCoefficient => "load.creep_coefficient",
            X2Tool::ConcurrentReaction => "load.concurrent_reaction_group",
            X2Tool::ConcurrentJointForce => "load.concurrent_joint_force_group",
        }
    }
}

/// Dialog state (session only; persisted definitions live in the
/// model and are drafted here on open).
pub struct X2State {
    pub open: Option<X2Tool>,
    pub member_id: u32,
    pub element_kind: u8,
    pub element_id: u32,
    pub stations: usize,
    pub girder_line: usize,
    pub girder_component: usize,
    pub rs_case: u32,
    pub rs_dir: usize,
    pub rs_mode: i32,
    pub push_step: usize,
    pub text: String,
    pub error: Option<String>,
    pub message: Option<String>,
    // Tendon transform draft.
    pub tendon_all: bool,
    pub tendon_names: String,
    pub tendon_e_scale: f64,
    pub tendon_e_offset_mm: f64,
    pub tendon_x_shift: f64,
    // Creep / concurrent / increment drafts.
    pub creep: Vec<CreepOverride>,
    pub concurrent: Vec<ConcurrentGroup>,
    pub concurrent_sel: usize,
    pub concurrent_entities: String,
    pub increment: IncrementFunction,
    // Batch design outcome (revision-tagged).
    pub batch: Vec<BatchLine>,
    pub batch_revision: Option<u64>,
}

impl Default for X2State {
    fn default() -> Self {
        Self {
            open: None,
            member_id: 0,
            element_kind: 0,
            element_id: 0,
            stations: 11,
            girder_line: 0,
            girder_component: 4,
            rs_case: 0,
            rs_dir: 0,
            rs_mode: -1,
            push_step: usize::MAX,
            text: String::new(),
            error: None,
            message: None,
            tendon_all: true,
            tendon_names: String::new(),
            tendon_e_scale: 1.0,
            tendon_e_offset_mm: 0.0,
            tendon_x_shift: 0.0,
            creep: Vec::new(),
            concurrent: Vec::new(),
            concurrent_sel: 0,
            concurrent_entities: String::new(),
            increment: IncrementFunction::default(),
            batch: Vec::new(),
            batch_revision: None,
        }
    }
}

impl ViewportApp {
    pub(crate) fn open_x2_tool(&mut self, tool: X2Tool) {
        let Some(model) = self.project.model.as_ref() else {
            self.messages
                .push(AppMessage::error(trf!("No model loaded", "未加载模型")));
            return;
        };
        let st = &mut self.x2;
        st.open = Some(tool);
        st.error = None;
        st.message = None;
        st.text.clear();
        if let Some(&m) = self.selected.members().first() {
            st.member_id = m.0;
            st.element_kind = 0;
            st.element_id = m.0;
        } else if st.member_id == 0 {
            st.member_id = model.members().first().map_or(0, |m| m.id.0);
            st.element_id = st.member_id;
        }
        st.creep = model.loads().stage.creep_overrides.clone();
        st.concurrent = model.loads().moving.concurrent_groups.clone();
        st.concurrent_sel = st
            .concurrent
            .iter()
            .position(|g| g.kind == u8::from(tool == X2Tool::ConcurrentJointForce))
            .unwrap_or(0);
        st.sync_concurrent_entities();
        st.increment = model.loads().pushover_increment.clone();
        if st.rs_case == 0 {
            st.rs_case = model.loads().analysis.rs_cases.first().map_or(0, |r| r.id);
        }
    }

    /// Redraw (View): rebuild the scene, drop every geometry /
    /// legend / spectrum cache and force a repaint.  Camera,
    /// selection and results are untouched.
    pub(crate) fn redraw(&mut self, ctx: &egui::Context) {
        self.rebuild_scene_keep_camera();
        self.geom_cache = Default::default();
        self.legend_link_ranges.clear();
        self.legend_link_key = 0;
        self.analysis_round.spectrum_cache = None;
        ctx.request_repaint();
        self.messages.push(AppMessage::info(trf!(
            "Redraw: scene rebuilt, geometry/legend caches invalidated",
            "重画：场景已重建，几何/图例缓存已失效"
        )));
    }
}

impl X2State {
    fn sync_concurrent_entities(&mut self) {
        self.concurrent_entities = self
            .concurrent
            .get(self.concurrent_sel)
            .map(|g| {
                g.entity_ids
                    .iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_default();
    }
}

// ── Shared helpers ───────────────────────────────────────────────────

fn revision(app: &ViewportApp) -> Option<u64> {
    app.project.model.as_ref().map(|m| m.revision())
}

/// Current (revision-matched) analysis-round output of `kind`, or
/// a bilingual explanation of why there is none.
fn current_output<'a>(
    app: &'a ViewportApp,
    kind: AnalysisOutputKind,
) -> Result<&'a AnalysisRoundOutput, String> {
    let rev = revision(app);
    if let Some(o) = app.analysis_round.current_output(kind, rev) {
        return Ok(o);
    }
    if app.analysis_round.is_stale(kind, rev) {
        Err(trf!(
            "Results outdated: the model changed after that run; the old result is hidden. Run the analysis again.",
            "结果已过期：运行后模型已修改，旧结果已隐藏，请重新运行分析。"
        ))
    } else {
        Err(trf!(
            "No {} result yet — run it from its analysis dialog first.",
            "尚无{}结果——请先在对应分析对话框中运行。",
            trs(kind.label())
        ))
    }
}

fn no_current_result(ui: &mut egui::Ui, app: &ViewportApp) {
    let msg = match app.project.analysis_status() {
        AnalysisStatus::Stale => trf!(
            "Results are stale (model changed after solving) — re-run the analysis. Stale values are not shown.",
            "结果已过期（求解后模型已修改）——请重新运行分析，不显示过期数值。"
        ),
        AnalysisStatus::Failed => trf!(
            "The last solve failed — see Messages.",
            "上次求解失败——见消息窗口。"
        ),
        _ => trf!(
            "No current results — run the analysis first.",
            "无当前结果——请先运行分析。"
        ),
    };
    theme::warning_row(ui, &msg);
}

fn partial_note(ui: &mut egui::Ui, en: &str, zh: &str) {
    ui.horizontal(|ui| {
        theme::partial_badge(ui);
        ui.label(theme::small(
            if apus::i18n::is_zh() { zh } else { en }.to_string(),
        ));
    });
}

/// Simple read-only grid table with a header row.
fn table(ui: &mut egui::Ui, id: &str, header: &[String], rows: &[Vec<String>]) {
    egui::Grid::new(id)
        .striped(true)
        .num_columns(header.len())
        .show(ui, |ui| {
            for h in header {
                ui.strong(h);
            }
            ui.end_row();
            for row in rows {
                for c in row {
                    ui.label(c);
                }
                ui.end_row();
            }
        });
}

/// Minimal X-Y polyline plot (dialog-local, no viewport text).
fn plot(ui: &mut egui::Ui, series: &[[f64; 2]], x_label: &str, y_label: &str) {
    if series.len() < 2 {
        ui.label(theme::small(trf!("(no curve data)", "（无曲线数据）")));
        return;
    }
    let (mut xmin, mut xmax, mut ymin, mut ymax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for p in series {
        xmin = xmin.min(p[0]);
        xmax = xmax.max(p[0]);
        ymin = ymin.min(p[1]);
        ymax = ymax.max(p[1]);
    }
    if xmax - xmin < 1e-12 {
        xmax = xmin + 1.0;
    }
    if ymax - ymin < 1e-12 {
        ymax = ymin + 1.0;
    }
    let pad_y = 0.05 * (ymax - ymin);
    ymin -= pad_y;
    ymax += pad_y;
    let size = egui::vec2(ui.available_width().max(200.0), 220.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let axis = ui.visuals().weak_text_color();
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, axis),
        egui::StrokeKind::Inside,
    );
    let map = |p: [f64; 2]| {
        egui::pos2(
            rect.left() + ((p[0] - xmin) / (xmax - xmin)) as f32 * rect.width(),
            rect.bottom() - ((p[1] - ymin) / (ymax - ymin)) as f32 * rect.height(),
        )
    };
    if ymin < 0.0 && ymax > 0.0 {
        let y0 = map([xmin, 0.0]).y;
        painter.line_segment(
            [egui::pos2(rect.left(), y0), egui::pos2(rect.right(), y0)],
            egui::Stroke::new(0.5, axis),
        );
    }
    let pts: Vec<egui::Pos2> = series.iter().map(|p| map(*p)).collect();
    painter.add(egui::Shape::line(
        pts,
        egui::Stroke::new(1.6, ui.visuals().hyperlink_color),
    ));
    let font = egui::FontId::proportional(11.0);
    painter.text(
        rect.right_bottom() + egui::vec2(-4.0, -14.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{x_label} [{xmin:.3} … {xmax:.3}]"),
        font.clone(),
        axis,
    );
    painter.text(
        rect.left_top() + egui::vec2(4.0, 2.0),
        egui::Align2::LEFT_TOP,
        format!("{y_label} [{ymin:.3} … {ymax:.3}]"),
        font,
        axis,
    );
}

fn copy_button(ui: &mut egui::Ui, text: &str) {
    if ui
        .button(trf!("Copy text / CSV", "复制文本 / CSV"))
        .clicked()
    {
        ui.ctx().copy_text(text.to_string());
    }
}

fn envelope_note(ui: &mut egui::Ui, app: &ViewportApp) {
    match app.project.active_result_kind() {
        ActiveResult::MovingMax
        | ActiveResult::MovingMin
        | ActiveResult::Spectrum
        | ActiveResult::CombinationMin => {
            theme::warning_row(
                ui,
                &trf!(
                    "Active result is an envelope / modal-combination result: components are per-component extrema (all-absolute for RS), not a concurrent equilibrium state.",
                    "当前结果为包络/振型组合结果：各分量为逐分量极值（反应谱为全绝对值），不是并发平衡状态。"
                ),
            );
        }
        _ => {}
    }
    if let Some(label) = app.project.active_result_label() {
        ui.label(theme::small(trf!(
            "Active result: {label}",
            "当前结果：{label}",
            label = label
        )));
    }
}

// ── Results tools ────────────────────────────────────────────────────

fn beam_detail_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Section forces along one beam from the active result (same sampler as hover/diagrams). Partial: no stress recovery here (see Element Detail / result tables), no Civil NX detail-analysis layout.",
        "当前结果下单根梁的沿程截面内力（与悬停/内力图同一采样器）。Partial：此处不做应力恢复（见单元详细结果/结果表），非 Civil NX 详细分析版式。",
    );
    envelope_note(ui, app);
    let Some(result) = app.analysis_result().cloned() else {
        no_current_result(ui, app);
        return;
    };
    let Some(model) = app.project.model.clone() else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Element", "单元"));
        ui.add(egui::DragValue::new(&mut app.x2.member_id).range(0..=1_000_000));
        ui.label(trf!("Stations", "测点数"));
        ui.add(egui::DragValue::new(&mut app.x2.stations).range(2..=101));
        if ui.button(trf!("Reset", "重置")).clicked() {
            app.x2.stations = 11;
        }
    });
    let Some(mi) = model.member_index(MemberId(app.x2.member_id)) else {
        theme::warning_row(
            ui,
            &trf!(
                "Element {} does not exist.",
                "单元 {} 不存在。",
                app.x2.member_id
            ),
        );
        return;
    };
    let Some(scene) = app.scene.as_ref() else {
        return;
    };
    let Some(samples) = apus::post_viz::sample_beam(scene, &result, mi, app.x2.stations) else {
        theme::warning_row(ui, &trf!("Cannot sample this element.", "无法采样该单元。"));
        return;
    };
    let m = &model.members()[mi];
    ui.label(theme::small(trf!(
        "Element {}: node {} → {}, length {:.3} m. Forces kN, moments kN·m (local axes).",
        "单元 {}：节点 {} → {}，长度 {:.3} m。力 kN，弯矩 kN·m（局部轴）。",
        m.id.0,
        m.node_i.0,
        m.node_j.0,
        model.member_length(m.id).unwrap_or(0.0)
    )));
    let header: Vec<String> = ["x (m)", "N", "Vy", "Vz", "T", "My", "Mz"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let rows: Vec<Vec<String>> = samples
        .iter()
        .map(|(x, f)| {
            vec![
                format!("{x:.3}"),
                format!("{:.2}", f.n / 1000.0),
                format!("{:.2}", f.vy / 1000.0),
                format!("{:.2}", f.vz / 1000.0),
                format!("{:.2}", f.t / 1000.0),
                format!("{:.2}", f.my / 1000.0),
                format!("{:.2}", f.mz / 1000.0),
            ]
        })
        .collect();
    table(ui, "x2_beam_detail", &header, &rows);
    // Extrema per component with station.
    let names = ["N", "Vy", "Vz", "T", "My", "Mz"];
    let vals: Vec<[f64; 6]> = samples
        .iter()
        .map(|(_, f)| [f.n, f.vy, f.vz, f.t, f.my, f.mz])
        .collect();
    for (k, name) in names.iter().enumerate() {
        let (mut lo, mut hi) = ((f64::MAX, 0.0), (f64::MIN, 0.0));
        for (i, v) in vals.iter().enumerate() {
            if v[k] < lo.0 {
                lo = (v[k], samples[i].0);
            }
            if v[k] > hi.0 {
                hi = (v[k], samples[i].0);
            }
        }
        ui.label(theme::small(format!(
            "{name}: min {:.2} @ x={:.3} m, max {:.2} @ x={:.3} m",
            lo.0 / 1000.0,
            lo.1,
            hi.0 / 1000.0,
            hi.1
        )));
    }
    let csv = apus::post_viz::beam_probe_csv(&samples);
    copy_button(ui, &csv);
}

fn element_detail_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "One element's detail from the active result: member end forces / plate centroid+node resultants and face stresses / solid centroid+node stresses. Partial: values as stored (centroid/nodal extrapolation), no Gauss-point dump.",
        "当前结果下单个单元的详细结果：杆端力 / 板形心+节点内力与面应力 / 实体形心+节点应力。Partial：按存储值（形心/节点外推），无高斯点明细。",
    );
    envelope_note(ui, app);
    let Some(result) = app.analysis_result().cloned() else {
        no_current_result(ui, app);
        return;
    };
    let Some(model) = app.project.model.clone() else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut app.x2.element_kind, 0, trf!("Member", "杆单元"));
        ui.radio_value(&mut app.x2.element_kind, 1, trf!("Plate", "板单元"));
        ui.radio_value(&mut app.x2.element_kind, 2, trf!("Solid", "实体单元"));
        ui.label(trf!("Element", "单元"));
        ui.add(egui::DragValue::new(&mut app.x2.element_id).range(0..=1_000_000));
    });
    let id = app.x2.element_id;
    let mut text = String::new();
    match app.x2.element_kind {
        0 => {
            let Some(mi) = model.member_index(MemberId(id)) else {
                theme::warning_row(
                    ui,
                    &trf!("Element {id} does not exist.", "单元 {id} 不存在。"),
                );
                return;
            };
            let m = &model.members()[mi];
            ui.label(theme::small(trf!(
                "Member {id}: node {} → {}, length {:.3} m, section {:?}, material {:?}",
                "杆单元 {id}：节点 {} → {}，长度 {:.3} m，截面 {:?}，材料 {:?}",
                m.node_i.0,
                m.node_j.0,
                model.member_length(m.id).unwrap_or(0.0),
                m.section_id.map(|s| s.0),
                m.material.map(|s| s.0)
            )));
            let f = result
                .member_end_forces
                .get(mi)
                .copied()
                .unwrap_or([0.0; 12]);
            let names = ["N", "Vy", "Vz", "T", "My", "Mz"];
            let header = vec![
                trf!("End", "端"),
                "N (kN)".into(),
                "Vy".into(),
                "Vz".into(),
                "T (kN·m)".into(),
                "My".into(),
                "Mz".into(),
            ];
            let rows = vec![
                std::iter::once("i".to_string())
                    .chain(f[..6].iter().map(|v| format!("{:.2}", v / 1000.0)))
                    .collect::<Vec<_>>(),
                std::iter::once("j".to_string())
                    .chain(f[6..].iter().map(|v| format!("{:.2}", v / 1000.0)))
                    .collect::<Vec<_>>(),
            ];
            table(ui, "x2_elem_member", &header, &rows);
            text.push_str(&format!("member {id} end forces (local, N/N·m)\n"));
            for (end, part) in [("i", &f[..6]), ("j", &f[6..])] {
                for (n, v) in names.iter().zip(part) {
                    text.push_str(&format!("{end} {n} {v:.3}\n"));
                }
            }
            for node in [m.node_i, m.node_j] {
                if let Some(ni) = model.node_index(node) {
                    let d: Vec<String> = (0..6)
                        .map(|k| {
                            format!(
                                "{:.6}",
                                result.displacements.get(ni * 6 + k).copied().unwrap_or(0.0)
                            )
                        })
                        .collect();
                    ui.label(theme::small(trf!(
                        "Node {} displacement [ux uy uz rx ry rz]: {}",
                        "节点 {} 位移 [ux uy uz rx ry rz]：{}",
                        node.0,
                        d.join(", ")
                    )));
                }
            }
        }
        1 => {
            let Some(pi) = model.plates().plates.iter().position(|p| p.id == id) else {
                theme::warning_row(
                    ui,
                    &trf!("Plate {id} does not exist.", "板单元 {id} 不存在。"),
                );
                return;
            };
            let Some(sr) = result.shell_results.get(pi) else {
                theme::warning_row(
                    ui,
                    &trf!(
                        "No plate results in the active result (envelope/RS/moving results do not carry plate values).",
                        "当前结果无板单元结果（包络/反应谱/移动荷载结果不携带板值）。"
                    ),
                );
                return;
            };
            ui.label(theme::small(trf!(
                "Plate {id}: thickness {:.3} m, centroid ({:.2}, {:.2}, {:.2})",
                "板单元 {id}：厚度 {:.3} m，形心 ({:.2}, {:.2}, {:.2})",
                sr.thickness,
                sr.centroid[0],
                sr.centroid[1],
                sr.centroid[2]
            )));
            let header: Vec<String> = [
                "Point",
                "Nx",
                "Ny",
                "Nxy",
                "Mx",
                "My",
                "Mxy",
                "Qx",
                "Qy",
                "top σvm (MPa)",
                "bottom σvm (MPa)",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            let row = |label: String, p: &structural_analysis::ShellPointResult| {
                let r = &p.resultants;
                vec![
                    label,
                    format!("{:.1}", r.nx / 1000.0),
                    format!("{:.1}", r.ny / 1000.0),
                    format!("{:.1}", r.nxy / 1000.0),
                    format!("{:.2}", r.mx / 1000.0),
                    format!("{:.2}", r.my / 1000.0),
                    format!("{:.2}", r.mxy / 1000.0),
                    format!("{:.1}", r.qx / 1000.0),
                    format!("{:.1}", r.qy / 1000.0),
                    format!("{:.2}", p.top.von_mises / 1e6),
                    format!("{:.2}", p.bottom.von_mises / 1e6),
                ]
            };
            let mut rows = vec![row(trf!("centroid", "形心"), &sr.at_centroid)];
            for (k, p) in sr.at_nodes.iter().enumerate() {
                let nid = model
                    .nodes()
                    .get(sr.nodes.get(k).copied().unwrap_or(usize::MAX))
                    .map_or(0, |n| n.id.0);
                rows.push(row(format!("node {nid}"), p));
            }
            ui.label(theme::small(trf!(
                "Resultants: N kN/m, M kN·m/m, Q kN/m (local axes).",
                "内力：N kN/m，M kN·m/m，Q kN/m（局部轴）。"
            )));
            table(ui, "x2_elem_plate", &header, &rows);
            text = format!(
                "plate {id} centroid resultants Nx={} Ny={} Mx={} My={}\n",
                sr.at_centroid.resultants.nx,
                sr.at_centroid.resultants.ny,
                sr.at_centroid.resultants.mx,
                sr.at_centroid.resultants.my
            );
        }
        _ => {
            let Some(si) = model.solids().solids.iter().position(|s| s.id == id) else {
                theme::warning_row(
                    ui,
                    &trf!("Solid {id} does not exist.", "实体单元 {id} 不存在。"),
                );
                return;
            };
            let Some(sr) = result.solid_results.get(si) else {
                theme::warning_row(
                    ui,
                    &trf!(
                        "No solid results in the active result (envelope/RS/moving results do not carry solid values).",
                        "当前结果无实体单元结果（包络/反应谱/移动荷载结果不携带实体值）。"
                    ),
                );
                return;
            };
            ui.label(theme::small(trf!(
                "Solid {id}: volume {:.4} m³, centroid ({:.2}, {:.2}, {:.2}), stresses MPa",
                "实体单元 {id}：体积 {:.4} m³，形心 ({:.2}, {:.2}, {:.2})，应力 MPa",
                sr.volume,
                sr.centroid[0],
                sr.centroid[1],
                sr.centroid[2]
            )));
            let header: Vec<String> = [
                "Point", "σxx", "σyy", "σzz", "τxy", "τyz", "τzx", "σvm", "σ1", "σ3",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            let row = |label: String, p: &structural_analysis::SolidPointResult| {
                let mut v = vec![label];
                v.extend(p.stress.iter().map(|s| format!("{:.2}", s / 1e6)));
                v.push(format!("{:.2}", p.von_mises / 1e6));
                v.push(format!("{:.2}", p.principal[0] / 1e6));
                v.push(format!("{:.2}", p.principal[2] / 1e6));
                v
            };
            let mut rows = vec![row(trf!("centroid", "形心"), &sr.at_centroid)];
            for (k, p) in sr.at_nodes.iter().enumerate() {
                let nid = model
                    .nodes()
                    .get(sr.nodes.get(k).copied().unwrap_or(usize::MAX))
                    .map_or(0, |n| n.id.0);
                rows.push(row(format!("node {nid}"), p));
            }
            table(ui, "x2_elem_solid", &header, &rows);
            text = format!(
                "solid {id} centroid von Mises {} Pa\n",
                sr.at_centroid.von_mises
            );
        }
    }
    if !text.is_empty() {
        copy_button(ui, &text);
    }
}

fn rs_nodal_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Per-mode nodal displacements/reactions are signed; the combined row set is modal-combination magnitude — all absolute, not an equilibrium state. Partial: nodal only (no member/plate per-mode table).",
        "逐振型节点位移/反力带符号；组合行是振型组合幅值——全绝对值，不是平衡状态。Partial：仅节点（无杆/板逐振型表）。",
    );
    if app.project.analysis_status() != AnalysisStatus::Current {
        no_current_result(ui, app);
        return;
    }
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let Some(analysis) = app.project.analysis.clone() else {
        no_current_result(ui, app);
        return;
    };
    if analysis.dynamics.spectrum.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No response-spectrum results — define an RS case and re-run the analysis.",
                "无反应谱结果——请定义反应谱工况并重新运行分析。"
            ),
        );
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("RS case", "反应谱工况"));
        egui::ComboBox::from_id_salt("x2_rs_case")
            .selected_text(
                analysis
                    .dynamics
                    .spectrum
                    .iter()
                    .find(|s| s.id == app.x2.rs_case)
                    .map(|s| s.name.clone())
                    .unwrap_or_default(),
            )
            .show_ui(ui, |ui| {
                for s in &analysis.dynamics.spectrum {
                    ui.selectable_value(&mut app.x2.rs_case, s.id, &s.name);
                }
            });
        ui.radio_value(
            &mut app.x2.rs_mode,
            -1,
            trf!("Combined (absolute)", "组合（绝对值）"),
        );
        ui.radio_value(&mut app.x2.rs_mode, 0, trf!("Per mode", "逐振型"));
    });
    let Some(spec) = analysis
        .dynamics
        .spectrum
        .iter()
        .find(|s| s.id == app.x2.rs_case)
        .or_else(|| analysis.dynamics.spectrum.first())
    else {
        return;
    };
    let node_ids: Vec<u32> = model.nodes().iter().map(|n| n.id.0).collect();
    let rows = apus::x2cheap::rs_nodal_rows(spec, &node_ids);
    let modes: Vec<(usize, usize)> = {
        let mut v: Vec<(usize, usize)> = spec.per_mode.iter().map(|m| (m.dir, m.mode)).collect();
        v.dedup();
        v
    };
    if app.x2.rs_mode >= 0 {
        if modes.is_empty() {
            theme::warning_row(
                ui,
                &trf!(
                    "Per-mode nodal values were not retained for this result — re-run the analysis.",
                    "该结果未保留逐振型节点值——请重新运行分析。"
                ),
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Direction / mode", "方向 / 振型"));
            for (dir, mode) in &modes {
                let label = format!("{} / {}", ["X", "Y", "Z"][*dir], mode + 1);
                let sel = app.x2.rs_dir == *dir && app.x2.rs_mode == *mode as i32;
                if ui.selectable_label(sel, label).clicked() {
                    app.x2.rs_dir = *dir;
                    app.x2.rs_mode = *mode as i32;
                }
            }
        });
    }
    let show: Vec<&apus::x2cheap::RsNodalRow> = rows
        .iter()
        .filter(|r| {
            if app.x2.rs_mode < 0 {
                r.mode.is_none()
            } else {
                r.mode == Some(app.x2.rs_mode as usize) && r.dir == app.x2.rs_dir
            }
        })
        .collect();
    if app.x2.rs_mode < 0 {
        theme::warning_row(
            ui,
            &trf!(
                "Combined values below are all absolute (modal combination) — signs and equilibrium do not apply.",
                "以下组合值为全绝对值（振型组合）——符号与平衡均不适用。"
            ),
        );
    }
    let header: Vec<String> = [
        "Node",
        "ux (mm)",
        "uy",
        "uz",
        "rx (mrad)",
        "ry",
        "rz",
        "Rx (kN)",
        "Ry",
        "Rz",
        "Mx (kN·m)",
        "My",
        "Mz",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let cap = 500usize;
    let trows: Vec<Vec<String>> = show
        .iter()
        .take(cap)
        .map(|r| {
            let mut v = vec![r.node_id.to_string()];
            v.extend(r.disp[..3].iter().map(|x| format!("{:.3}", x * 1000.0)));
            v.extend(r.disp[3..].iter().map(|x| format!("{:.3}", x * 1000.0)));
            v.extend(r.reaction.iter().map(|x| format!("{:.2}", x / 1000.0)));
            v
        })
        .collect();
    table(ui, "x2_rs_nodal", &header, &trows);
    if show.len() > cap {
        ui.label(theme::small(trf!(
            "Showing first {cap} of {} nodes; copy CSV for all.",
            "仅显示前 {cap} / {} 个节点；复制 CSV 获取全部。",
            show.len()
        )));
    }
    let mut csv = String::from("dir,mode,node,ux,uy,uz,rx,ry,rz,Rx,Ry,Rz,Mx,My,Mz\n");
    for r in &rows {
        csv.push_str(&format!(
            "{},{},{},{}\n",
            if r.mode.is_none() {
                "combined".to_string()
            } else {
                ["X", "Y", "Z"][r.dir].to_string()
            },
            r.mode
                .map_or_else(|| "combined".into(), |m| (m + 1).to_string()),
            r.node_id,
            r.disp
                .iter()
                .chain(r.reaction.iter())
                .map(|v| format!("{v:.8e}"))
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    copy_button(ui, &csv);
}

fn bridge_girder_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Internal-force diagram along a girder line (wizard metadata, else selected/deck nodes) from the active result. Partial: member section forces only, station = cumulative member length; no tendon/PSC stress diagram.",
        "主梁线（向导元数据，否则选中/桥面节点）沿程内力图，取自当前结果。Partial：仅杆截面内力，里程为杆长累积；无钢束/PSC 应力图。",
    );
    envelope_note(ui, app);
    let Some(result) = app.analysis_result().cloned() else {
        no_current_result(ui, app);
        return;
    };
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let selected: Vec<u32> = app.selected.nodes().iter().map(|n| n.0).collect();
    let lines = apus::precamber::camber_lines(&model, &selected);
    if lines.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No girder line found: generate a bridge with a wizard or select at least two nodes along the girder.",
                "未找到主梁线：请用向导生成桥梁，或沿主梁选择至少两个节点。"
            ),
        );
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Girder line", "主梁线"));
        for (i, line) in lines.iter().enumerate() {
            if ui
                .selectable_label(
                    app.x2.girder_line == i,
                    format!("{} ({} nodes)", i + 1, line.len()),
                )
                .clicked()
            {
                app.x2.girder_line = i;
            }
        }
        ui.label(trf!("Component", "分量"));
        for (i, name) in ["N", "Vy", "Vz", "T", "My", "Mz"].iter().enumerate() {
            ui.radio_value(&mut app.x2.girder_component, i, *name);
        }
        ui.label(trf!("Stations/member", "每杆测点"));
        ui.add(egui::DragValue::new(&mut app.x2.stations).range(2..=51));
        if ui.button(trf!("Reset", "重置")).clicked() {
            app.x2.stations = 11;
        }
    });
    let line = &lines[app.x2.girder_line.min(lines.len() - 1)];
    let Some(scene) = app.scene.as_ref() else {
        return;
    };
    // Members between consecutive line nodes, in line order.
    let mut series: Vec<[f64; 2]> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut station = 0.0f64;
    let mut missing = 0usize;
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let Some(mi) = model.members().iter().position(|m| {
            (m.node_i.0 == a && m.node_j.0 == b) || (m.node_i.0 == b && m.node_j.0 == a)
        }) else {
            missing += 1;
            continue;
        };
        let m = &model.members()[mi];
        let forward = m.node_i.0 == a;
        let Some(samples) = apus::post_viz::sample_beam(scene, &result, mi, app.x2.stations) else {
            missing += 1;
            continue;
        };
        let len = model.member_length(m.id).unwrap_or(0.0);
        let ordered: Vec<(f64, apus::post_viz::BeamComponent)> = Vec::new();
        let _ = ordered;
        let comp = apus::post_viz::BeamComponent::ALL[app.x2.girder_component.min(5)];
        let mut pts: Vec<[f64; 2]> = samples
            .iter()
            .map(|(x, f)| {
                let s = if forward { *x } else { len - *x };
                // Sign flip for shear/moment when traversing j→i is
                // not applied: values stay in member local axes.
                [station + s, comp.value(f) / 1000.0]
            })
            .collect();
        pts.sort_by(|p, q| p[0].total_cmp(&q[0]));
        for p in &pts {
            rows.push(vec![
                m.id.0.to_string(),
                format!("{:.3}", p[0]),
                format!("{:.2}", p[1]),
            ]);
        }
        series.extend(pts);
        station += len;
    }
    if missing > 0 {
        theme::warning_row(
            ui,
            &trf!(
                "{missing} girder segment(s) have no single connecting member and were skipped (partial).",
                "{missing} 段主梁无单一连接杆件，已跳过（partial）。"
            ),
        );
    }
    ui.label(theme::small(trf!(
        "Values in member local axes (kN / kN·m); segments traversed j→i keep local sign convention.",
        "数值采用杆局部轴（kN / kN·m）；j→i 走向的杆段保持局部符号约定。"
    )));
    let comp_name = ["N", "Vy", "Vz", "T", "My", "Mz"][app.x2.girder_component.min(5)];
    plot(ui, &series, "station (m)", comp_name);
    let header = vec![
        trf!("Element", "单元"),
        trf!("Station (m)", "里程 (m)"),
        comp_name.to_string(),
    ];
    table(ui, "x2_girder", &header, &rows);
    let csv = std::iter::once(format!("element,station_m,{comp_name}"))
        .chain(rows.iter().map(|r| r.join(",")))
        .collect::<Vec<_>>()
        .join("\n");
    copy_button(ui, &csv);
}

fn time_history_text_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Readable text summary of the last time-history run; the full series is the CSV export in the Time History dialog. Partial: no member-force histories (not recorded).",
        "上次时程运行的文本摘要；完整序列见时程对话框的 CSV 导出。Partial：无杆内力时程（未记录）。",
    );
    let rev = revision(app);
    let out = app.analysis_round.current_time_history(rev).cloned();
    let Some(out) = out else {
        let stale = app
            .analysis_round
            .is_stale(AnalysisOutputKind::TimeHistory, rev)
            || app
                .analysis_round
                .is_stale(AnalysisOutputKind::NonlinearTimeHistory, rev);
        theme::warning_row(
            ui,
            &if stale {
                trf!(
                    "Time-history result outdated: the model changed after that run; the old result is hidden. Run it again.",
                    "时程结果已过期：运行后模型已修改，旧结果已隐藏，请重新运行。"
                )
            } else {
                trf!(
                    "No time-history result yet — run it from the Time History dialog first.",
                    "尚无时程结果——请先在时程对话框中运行。"
                )
            },
        );
        return;
    };
    let model = app.project.model.clone();
    let text = match &out {
        AnalysisRoundOutput::TimeHistory {
            result,
            node,
            dir,
            method,
        } => {
            let nid = model
                .as_ref()
                .and_then(|m| m.nodes().get(*node))
                .map_or(0, |n| n.id.0);
            apus::x2cheap::time_history_text(
                &result.times,
                &result.disp,
                &result.vel,
                &result.accel,
                &result.base_shear,
                result.peak_disp,
                result.peak_time,
                nid,
                *node,
                *dir,
                *method,
            )
        }
        AnalysisRoundOutput::NonlinearTimeHistory { output, node, dir } => {
            let nid = model
                .as_ref()
                .and_then(|m| m.nodes().get(*node))
                .map_or(0, |n| n.id.0);
            let mut t = apus::x2cheap::time_history_text(
                &output.result.times,
                &output.result.disp,
                &output.result.vel,
                &output.result.accel,
                &output.result.base_shear,
                output.result.peak_disp,
                output.result.peak_time,
                nid,
                *node,
                *dir,
                2,
            );
            t.push_str(&format!(
                "\ndevices: {} rows, hysteresis loops: {}\n",
                output.devices.len(),
                output.hysteresis.len()
            ));
            for w in &output.warnings {
                t.push_str(&format!("- {w}\n"));
            }
            t
        }
        _ => unreachable!(),
    };
    ui.label(egui::RichText::new(&text).monospace().size(12.0));
    copy_button(ui, &text);
}

fn fiber_results_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Fibre-element status of the last nonlinear / nonlinear time-history run. Basis: maxima over Gauss-Lobatto integration points including the member-end points; yielded/total fibres counted over all integration points. Partial: per-fibre stress/strain and per-point tables are not stored.",
        "上次非线性/非线性时程运行的纤维单元状态。口径：Gauss-Lobatto 积分点（含杆端积分点）上的最大值；屈服/总纤维数按全部积分点统计。Partial：未存储逐纤维应力/应变与逐点表。",
    );
    let mut rows_data: Vec<apus::nonlinear::NonlinearFibreRow> = Vec::new();
    let mut source = String::new();
    if let Ok(AnalysisRoundOutput::Nonlinear { output }) =
        current_output(app, AnalysisOutputKind::Nonlinear)
    {
        rows_data = output.fibres.clone();
        source = trf!("nonlinear run", "非线性运行");
    } else if let Ok(AnalysisRoundOutput::NonlinearTimeHistory { output, .. }) =
        current_output(app, AnalysisOutputKind::NonlinearTimeHistory)
    {
        rows_data = output.fibres.clone();
        source = trf!("nonlinear time-history run", "非线性时程运行");
    }
    if rows_data.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No current fibre results — enable fibre assignment in the Fibre Section dialog and run Nonlinear / Nonlinear Time History (stale results are hidden).",
                "无当前纤维结果——请在纤维截面对话框启用纤维指定并运行非线性/非线性时程（过期结果已隐藏）。"
            ),
        );
        if ui
            .button(trf!("Open Fibre Section dialog", "打开纤维截面对话框"))
            .clicked()
        {
            app.open_analysis_tool(AnalysisTool::FibreSection);
        }
        return;
    }
    ui.label(theme::small(trf!("Source: {}", "来源：{}", source)));
    let header: Vec<String> = [
        "Element",
        "max |φ| (1/m)",
        "max |M| (kN·m)",
        "N at max φ (kN)",
        "Yielded fibres",
        "Total fibres",
        "Yielded %",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let rows: Vec<Vec<String>> = rows_data
        .iter()
        .map(|r| {
            vec![
                r.member_id.to_string(),
                format!("{:.5}", r.max_curvature),
                format!("{:.1}", r.max_moment_knm),
                format!("{:.1}", r.axial_kn),
                r.yielded_fibres.to_string(),
                r.total_fibres.to_string(),
                format!(
                    "{:.1}",
                    if r.total_fibres > 0 {
                        100.0 * r.yielded_fibres as f64 / r.total_fibres as f64
                    } else {
                        0.0
                    }
                ),
            ]
        })
        .collect();
    table(ui, "x2_fiber", &header, &rows);
    let csv = std::iter::once(
        "element,max_curvature_1_m,max_moment_kNm,axial_kN,yielded,total".to_string(),
    )
    .chain(rows_data.iter().map(|r| {
        format!(
            "{},{:.8e},{:.3},{:.3},{},{}",
            r.member_id,
            r.max_curvature,
            r.max_moment_knm,
            r.axial_kn,
            r.yielded_fibres,
            r.total_fibres
        )
    }))
    .collect::<Vec<_>>()
    .join("\n");
    copy_button(ui, &csv);
}

// ── Pushover cheap four ──────────────────────────────────────────────

fn pushover_output(app: &ViewportApp) -> Result<AnalysisRoundOutput, String> {
    current_output(app, AnalysisOutputKind::Pushover).cloned()
}

fn pushover_deformations_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Stored displacement snapshot of each converged pushover step (table + drift profile). Partial: no viewport deformation overlay here — use Deformation Animation for playback; reactions/forces/stresses per step are in the W1 Pushover surfaces.",
        "每个收敛推覆步的存储位移快照（表格+层间位移剖面）。Partial：此处无视口变形叠加——播放请用变形动画；逐步反力/内力/应力见 W1 推覆结果面。",
    );
    let out = match pushover_output(app) {
        Ok(o) => o,
        Err(e) => {
            theme::warning_row(ui, &e);
            if ui
                .button(trf!("Open Pushover dialog", "打开推覆对话框"))
                .clicked()
            {
                app.open_analysis_tool(AnalysisTool::Pushover);
            }
            return;
        }
    };
    let AnalysisRoundOutput::Pushover { result, .. } = &out else {
        unreachable!()
    };
    if result.displacements.is_empty() || result.curve.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "This pushover result carries no displacement snapshots — re-run it.",
                "该推覆结果无位移快照——请重新运行。"
            ),
        );
        return;
    }
    let nsteps = result.displacements.len();
    if app.x2.push_step >= nsteps {
        app.x2.push_step = nsteps - 1;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Step", "步"));
        ui.add(egui::Slider::new(&mut app.x2.push_step, 0..=(nsteps - 1)));
        let p = result.curve[app.x2.push_step.min(result.curve.len() - 1)];
        ui.label(trf!(
            "control Δ = {:.4} m, base shear = {:.1} kN",
            "控制位移 Δ = {:.4} m，基底剪力 = {:.1} kN",
            p[0],
            p[1] / 1000.0
        ));
    });
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let disp = &result.displacements[app.x2.push_step];
    // Drift profile: max |horizontal disp| per distinct node height.
    let mut levels: Vec<(f64, f64)> = Vec::new();
    for (i, n) in model.nodes().iter().enumerate() {
        let ux = disp.get(i * 6).copied().unwrap_or(0.0);
        let uy = disp.get(i * 6 + 1).copied().unwrap_or(0.0);
        let mag = ux.abs().max(uy.abs());
        match levels.iter_mut().find(|(z, _)| (*z - n.z).abs() < 1e-6) {
            Some(e) => e.1 = e.1.max(mag),
            None => levels.push((n.z, mag)),
        }
    }
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let profile: Vec<[f64; 2]> = levels.iter().map(|(z, d)| [*d * 1000.0, *z]).collect();
    plot(ui, &profile, "max |u_h| (mm)", "z (m)");
    let header: Vec<String> = ["Node", "ux (mm)", "uy", "uz", "rx (mrad)", "ry", "rz"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let cap = 500usize;
    let rows: Vec<Vec<String>> = model
        .nodes()
        .iter()
        .enumerate()
        .take(cap)
        .map(|(i, n)| {
            let mut v = vec![n.id.0.to_string()];
            v.extend((0..6).map(|k| {
                format!(
                    "{:.3}",
                    disp.get(i * 6 + k).copied().unwrap_or(0.0) * 1000.0
                )
            }));
            v
        })
        .collect();
    table(ui, "x2_push_def", &header, &rows);
    if model.nodes().len() > cap {
        ui.label(theme::small(trf!(
            "Showing first {cap} nodes; copy CSV for all steps/nodes.",
            "仅显示前 {cap} 个节点；复制 CSV 获取全部步/节点。"
        )));
    }
    let mut csv = String::from("step,control_disp_m,base_shear_kN,node,ux,uy,uz,rx,ry,rz\n");
    for (s, d) in result.displacements.iter().enumerate() {
        let p = result.curve.get(s).copied().unwrap_or([0.0, 0.0]);
        for (i, n) in model.nodes().iter().enumerate() {
            csv.push_str(&format!(
                "{s},{:.6},{:.3},{},{}\n",
                p[0],
                p[1] / 1000.0,
                n.id.0,
                (0..6)
                    .map(|k| format!("{:.8e}", d.get(i * 6 + k).copied().unwrap_or(0.0)))
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
    }
    copy_button(ui, &csv);
}

fn hinge_table_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Configured hinge backbones (pushover global, nonlinear global, per-member assignments). Partial: backbone defaults unverified (no FEMA 356 table); named hinge-property library not modelled.",
        "已配置的铰骨架（推覆全局、非线性全局、逐杆指定）。Partial：骨架默认值未核实（无 FEMA 356 表）；命名铰特性库未建模。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let rows = apus::x2cheap::hinge_property_rows(
        &model.loads().analysis_round.pushover,
        &model.loads().nonlinear,
    );
    let header = vec![
        trf!("Scope", "范围"),
        "My (kN·m)".into(),
        "Mu (kN·m)".into(),
        "θy (rad)".into(),
        "θu (rad)".into(),
        trf!("Note", "注"),
    ];
    let trows: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            vec![
                r.scope.clone(),
                format!("{:.1}", r.my_knm),
                format!("{:.1}", r.mu_knm),
                format!("{:.5}", r.theta_y),
                format!("{:.5}", r.theta_u),
                r.note.clone(),
            ]
        })
        .collect();
    table(ui, "x2_hinge_table", &header, &trows);
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(trf!("Edit in Pushover dialog", "在推覆对话框中编辑"))
            .clicked()
        {
            app.open_analysis_tool(AnalysisTool::Pushover);
        }
        if ui
            .button(trf!("Edit in Nonlinear dialog", "在非线性对话框中编辑"))
            .clicked()
        {
            app.open_analysis_tool(AnalysisTool::Nonlinear);
        }
    });
    let csv = std::iter::once("scope,My_kNm,Mu_kNm,theta_y,theta_u,note".to_string())
        .chain(rows.iter().map(|r| {
            format!(
                "{},{:.3},{:.3},{:.6},{:.6},{}",
                r.scope, r.my_knm, r.mu_knm, r.theta_y, r.theta_u, r.note
            )
        }))
        .collect::<Vec<_>>()
        .join("\n");
    copy_button(ui, &csv);
}

fn pushover_text_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let out = match pushover_output(app) {
        Ok(o) => o,
        Err(e) => {
            theme::warning_row(ui, &e);
            return;
        }
    };
    let AnalysisRoundOutput::Pushover { result, .. } = &out else {
        unreachable!()
    };
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let text = apus::x2cheap::pushover_text(result, &model.loads().analysis_round.pushover);
    ui.label(egui::RichText::new(&text).monospace().size(12.0));
    copy_button(ui, &text);
}

fn increment_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Cumulative step-fraction function for the displacement-controlled pushover (Civil NX semantics unverified). Applied by repeated sub-runs at each fraction (hinge backbone is deformation-theory, so converged points match sequential stepping); cost O(steps²/2) synchronous increments. Partial: the uniform background-job run ignores this function.",
        "位移控制推覆的累积步分数函数（Civil NX 语义未核实）。以每个分数重复子运行施加（铰骨架为变形理论，收敛点与顺序步进一致）；代价 O(steps²/2) 同步增量。Partial：均匀步后台运行不使用此函数。",
    );
    let inc = &mut app.x2.increment;
    ui.checkbox(&mut inc.enabled, trf!("Enabled", "启用"));
    let mut remove: Option<usize> = None;
    let n = inc.points.len();
    for i in 0..n {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("P{}", i + 1));
            ui.label(trf!("step fraction", "步分数"));
            ui.add(
                egui::DragValue::new(&mut inc.points[i][0])
                    .range(0.0..=1.0)
                    .speed(0.01),
            );
            ui.label(trf!("cumulative fraction", "累积分数"));
            ui.add(
                egui::DragValue::new(&mut inc.points[i][1])
                    .range(0.0..=1.0)
                    .speed(0.01),
            );
            if i > 0 && i + 1 < n && ui.button(trf!("Remove", "删除")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        app.x2.increment.points.remove(i);
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(trf!("Add point", "加点")).clicked() {
            let pts = &mut app.x2.increment.points;
            let mid = {
                let a = pts[pts.len() - 2];
                let b = pts[pts.len() - 1];
                [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
            };
            let at = pts.len() - 1;
            pts.insert(at, mid);
        }
        if ui.button(trf!("Reset (uniform)", "重置（均匀）")).clicked() {
            app.x2.increment = IncrementFunction::default();
        }
    });
    match app.x2.increment.validate() {
        Ok(()) => {
            let steps = app.project.model.as_ref().map_or(50, |m| {
                m.loads().analysis_round.pushover.steps.max(1) as usize
            });
            let fr = app.x2.increment.fractions(steps);
            ui.label(theme::small(trf!(
                "Preview: {} steps, cumulative fractions {} …",
                "预览：{} 步，累积分数 {} …",
                steps,
                fr.iter()
                    .take(8)
                    .map(|f| format!("{f:.3}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        Err(e) => theme::warning_row(ui, &e),
    }
    ui.horizontal_wrapped(|ui| {
        if theme::footer_button(ui, "Apply", true, true) {
            let inc = app.x2.increment.clone();
            commit_loads(app, "Pushover Increment Functions", |l| {
                l.pushover_increment = inc;
            });
        }
        if ui
            .button(trf!(
                "Apply + run pushover with increment function",
                "应用并以增量函数运行推覆"
            ))
            .clicked()
        {
            let inc = app.x2.increment.clone();
            if commit_loads(app, "Pushover Increment Functions", |l| {
                l.pushover_increment = inc;
            }) {
                run_increment_pushover(app);
            }
        }
    });
    show_error_message(app, ui);
}

fn run_increment_pushover(app: &mut ViewportApp) {
    let Some(model) = app.project.model.clone() else {
        return;
    };
    match apus::x2cheap::run_pushover_increment(&model) {
        Ok(out) => {
            let summary = out.summary();
            app.analysis_round.store_output(model.revision(), out);
            app.x2.message = Some(summary);
            app.x2.error = None;
        }
        Err(e) => {
            app.x2.error = Some(e);
            app.x2.message = None;
        }
    }
}

/// Commit a loads edit as one undo step; returns success.
fn commit_loads(
    app: &mut ViewportApp,
    label: &str,
    f: impl FnOnce(&mut apus::loads::LoadsData),
) -> bool {
    let Some(mut model) = app.project.model.clone() else {
        return false;
    };
    if let Err(e) = model.edit_loads(f) {
        app.x2.error = Some(e.message());
        return false;
    }
    if app.commit_edit(model, label.to_string()) {
        app.x2.error = None;
        app.x2.message = Some(trf!("Applied (one undo step).", "已应用（一步撤销）。"));
        true
    } else {
        false
    }
}

fn show_error_message(app: &ViewportApp, ui: &mut egui::Ui) {
    if let Some(e) = &app.x2.error {
        theme::warning_row(ui, e);
    }
    if let Some(m) = &app.x2.message {
        ui.label(theme::small(m.clone()));
    }
}

// ── Analysis / Design ────────────────────────────────────────────────

fn main_control_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Read-only overview of every analysis control block; each block is edited in its own dialog (buttons below). Partial: no single Civil NX Main Control form.",
        "各分析控制块的只读总览；每块在其自身对话框中编辑（下方按钮）。Partial：无单一 Civil NX 主控制表单。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let lines = apus::x2cheap::main_control_lines(&model);
    let header = vec![trf!("Control block", "控制块"), trf!("Setting", "设置")];
    let rows: Vec<Vec<String>> = lines
        .iter()
        .map(|(k, v)| vec![trs(k.as_str()).to_string(), v.clone()])
        .collect();
    table(ui, "x2_main_control", &header, &rows);
    ui.horizontal_wrapped(|ui| {
        if ui.button(trf!("Time History", "时程分析")).clicked() {
            app.open_analysis_tool(AnalysisTool::TimeHistory);
        }
        if ui.button(trf!("Pushover", "推覆分析")).clicked() {
            app.open_analysis_tool(AnalysisTool::Pushover);
        }
        if ui.button(trf!("Nonlinear", "非线性分析")).clicked() {
            app.open_analysis_tool(AnalysisTool::Nonlinear);
        }
        if ui.button(trf!("Run analysis", "运行分析")).clicked() {
            app.run_solve();
        }
    });
    let text = lines
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("\n");
    copy_button(ui, &text);
}

/// Run every configured design module serially (same slots as the
/// calculation report), retaining per-module partial flags.
fn run_batch_design(app: &mut ViewportApp) {
    let slots = super::report::design_slots(app);
    let mut lines: Vec<BatchLine> = Vec::new();
    for slot in slots {
        if !slot.configured {
            lines.push(BatchLine {
                name: slot.name.to_string(),
                configured: false,
                checked: 0,
                ng: 0,
                skipped: 0,
                elapsed_ms: 0,
                partial: true,
                error: None,
            });
            continue;
        }
        match (slot.run)(app) {
            Ok(d) => lines.push(BatchLine {
                name: d.name,
                configured: true,
                checked: d.checked,
                ng: d.ng,
                skipped: d.skipped,
                elapsed_ms: d.elapsed_ms,
                // Every design module is registry-partial today
                // (coefficients/sub-items); never report a bare pass.
                partial: true,
                error: None,
            }),
            Err(e) => lines.push(BatchLine {
                name: slot.name.to_string(),
                configured: true,
                checked: 0,
                ng: 0,
                skipped: 0,
                elapsed_ms: 0,
                partial: true,
                error: Some(e),
            }),
        }
    }
    app.x2.batch_revision = revision(app);
    app.x2.batch = lines;
}

fn batch_table_ui(app: &ViewportApp, ui: &mut egui::Ui) {
    if app.x2.batch.is_empty() {
        ui.label(theme::small(trf!(
            "No batch run yet in this session.",
            "本会话尚未运行批量设计。"
        )));
        return;
    }
    if app.x2.batch_revision != revision(app) {
        theme::warning_row(
            ui,
            &trf!(
                "Batch results outdated: the model changed after that run — re-run before relying on them.",
                "批量结果已过期：运行后模型已修改——请重新运行后再引用。"
            ),
        );
    }
    let header = vec![
        trf!("Module", "模块"),
        trf!("Status", "状态"),
        trf!("Checked", "验算"),
        "NG".into(),
        trf!("Skipped", "跳过"),
        "Partial".into(),
        "ms".into(),
    ];
    let rows: Vec<Vec<String>> = app
        .x2
        .batch
        .iter()
        .map(|l| {
            vec![
                l.name.clone(),
                match &l.error {
                    Some(e) => format!("error: {e}"),
                    None => l.status().to_string(),
                },
                l.checked.to_string(),
                l.ng.to_string(),
                l.skipped.to_string(),
                if l.partial {
                    "partial".into()
                } else {
                    "-".into()
                },
                l.elapsed_ms.to_string(),
            ]
        })
        .collect();
    table(ui, "x2_batch", &header, &rows);
    let md = apus::x2cheap::batch_summary_markdown(&app.x2.batch);
    ui.label(theme::small(
        md.lines().last().unwrap_or_default().to_string(),
    ));
    copy_button(ui, &md);
}

fn general_design_table_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "One table over all design modules (configured / checked / NG / skipped), from the last batch run. Partial: every design module stays partial (coefficients/sub-items), so no row is a verified pass.",
        "全部设计模块的一张总表（已配置/验算/NG/跳过），取自上次批量运行。Partial：每个设计模块仍为 partial（系数/子项），任何一行都不是已核实通过。",
    );
    if ui
        .button(trf!("Refresh (run batch design)", "刷新（运行批量设计）"))
        .clicked()
    {
        run_batch_design(app);
    }
    batch_table_ui(app, ui);
}

fn batch_design_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Serially recomputes every configured design module (same slots as the calculation report) and summarises NG per module. Partial flags are retained per module; no single overall pass verdict is issued. Unconfigured modules are listed, not silently dropped.",
        "串行重算每个已配置的设计模块（与计算书同一槽位），按模块汇总 NG。各模块 partial 标记保留；不给出单一总体通过结论。未配置模块列出，不静默丢弃。",
    );
    if theme::footer_button(ui, "Perform Batch Design", true, true) {
        run_batch_design(app);
    }
    batch_table_ui(app, ui);
}

fn section_for_design_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Sections with member usage and design-relevant values; design modules read these same values. Partial: per-module design parameters (reinforcement, coefficients) live in their own dialogs, not here.",
        "截面及其杆件使用数与设计相关数值；设计模块读取同一组数值。Partial：各模块设计参数（配筋、系数）在其自身对话框中，不在此处。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let rows = apus::x2cheap::section_design_rows(&model);
    if rows.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No sections defined — define them in Section Properties.",
                "未定义截面——请在截面特性中定义。"
            ),
        );
    }
    let header: Vec<String> = [
        "ID",
        "Name",
        "Members",
        "A (m²)",
        "Iy (m⁴)",
        "Iz (m⁴)",
        "J (m⁴)",
        "Depth (m)",
        "Width (m)",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let trows: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            vec![
                r.id.to_string(),
                r.name.clone(),
                r.members.to_string(),
                format!("{:.5}", r.area_m2),
                format!("{:.3e}", r.iy_m4),
                format!("{:.3e}", r.iz_m4),
                format!("{:.3e}", r.j_m4),
                format!("{:.3}", r.depth_m),
                format!("{:.3}", r.width_m),
            ]
        })
        .collect();
    table(ui, "x2_section_design", &header, &trows);
    if ui
        .button(trf!("Open Section Properties", "打开截面特性"))
        .clicked()
    {
        app.open_prop_tool(super::p3::PropTool::Section);
    }
    let csv =
        std::iter::once("id,name,members,area_m2,iy_m4,iz_m4,j_m4,depth_m,width_m".to_string())
            .chain(rows.iter().map(|r| {
                format!(
                    "{},{},{},{:.8e},{:.8e},{:.8e},{:.8e},{:.4},{:.4}",
                    r.id,
                    r.name,
                    r.members,
                    r.area_m2,
                    r.iy_m4,
                    r.iz_m4,
                    r.j_m4,
                    r.depth_m,
                    r.width_m
                )
            }))
            .collect::<Vec<_>>()
            .join("\n");
    copy_button(ui, &csv);
}

// ── Load tools ───────────────────────────────────────────────────────

fn tendon_profile_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Batch transform of tendon profiles: e' = scale·e + offset, x' = x + shift (atomic — the whole batch is refused if any profile becomes invalid). Partial: Civil NX Change Tendon Profile semantics unverified; this is the batch-transform interpretation.",
        "钢束形状批量变换：e' = 比例·e + 偏移，x' = x + 平移（原子操作——任一形状失效则整批拒绝）。Partial：Civil NX 修改钢束形状语义未核实，此为批量变换解读。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let names: Vec<String> = model
        .loads()
        .stage
        .tendons
        .profiles
        .iter()
        .map(|p| p.name.clone())
        .collect();
    if names.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No tendon profiles defined — define them in Tendon Profile.",
                "未定义钢束形状——请在钢束形状中定义。"
            ),
        );
        return;
    }
    let st = &mut app.x2;
    ui.checkbox(
        &mut st.tendon_all,
        trf!("All tendon profiles", "全部钢束形状"),
    );
    if !st.tendon_all {
        ui.label(theme::small(trf!(
            "Profiles (comma separated): {}",
            "钢束形状（逗号分隔）：{}",
            names.join(", ")
        )));
        ui.text_edit_singleline(&mut st.tendon_names);
    }
    egui::Grid::new("x2_tendon_tf")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label(trf!("Eccentricity scale", "偏心比例"));
            ui.add(
                egui::DragValue::new(&mut st.tendon_e_scale)
                    .range(-10.0..=10.0)
                    .speed(0.01),
            );
            ui.end_row();
            ui.label(trf!("Eccentricity offset (mm)", "偏心偏移 (mm)"));
            ui.add(egui::DragValue::new(&mut st.tendon_e_offset_mm).range(-5000.0..=5000.0));
            ui.end_row();
            ui.label(trf!("x shift (m)", "x 平移 (m)"));
            ui.add(
                egui::DragValue::new(&mut st.tendon_x_shift)
                    .range(-1000.0..=1000.0)
                    .speed(0.01),
            );
            ui.end_row();
        });
    ui.horizontal_wrapped(|ui| {
        if ui.button(trf!("Reset", "重置")).clicked() {
            app.x2.tendon_e_scale = 1.0;
            app.x2.tendon_e_offset_mm = 0.0;
            app.x2.tendon_x_shift = 0.0;
        }
        if theme::footer_button(ui, "Apply", true, true) {
            let sel: Vec<String> = if app.x2.tendon_all {
                names.clone()
            } else {
                app.x2
                    .tendon_names
                    .split([',', '，'])
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            };
            let (sc, off, sh) = (
                app.x2.tendon_e_scale,
                app.x2.tendon_e_offset_mm / 1000.0,
                app.x2.tendon_x_shift,
            );
            let mut tendons = model.loads().stage.tendons.clone();
            match apus::prestress_data::transform_tendon_profiles(&mut tendons, &sel, sc, off, sh) {
                Ok(n) => {
                    if commit_loads(app, "Change Tendon Profile", |l| l.stage.tendons = tendons) {
                        app.x2.message = Some(trf!(
                            "{n} tendon profile(s) transformed (one undo step).",
                            "已变换 {n} 个钢束形状（一步撤销）。"
                        ));
                    }
                }
                Err(e) => {
                    app.x2.error = Some(e);
                    app.x2.message = None;
                }
            }
        }
    });
    show_error_message(app, ui);
}

fn creep_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Per-structure-group creep coefficient override for construction-stage analysis: scale the time-dependent φ(t,τ) or replace it by a constant φ. An element in two overridden groups is refused. Partial: Civil NX per-element/stage-table input not modelled.",
        "施工阶段分析按结构组修改徐变系数：缩放时变 φ(t,τ) 或以常数 φ 替代。同一单元属于两个已修改组时拒绝。Partial：未建模 Civil NX 逐单元/阶段表输入。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let groups: Vec<String> = model
        .loads()
        .stage
        .structure_groups
        .iter()
        .map(|g| g.name.clone())
        .collect();
    if groups.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No structure groups — define them under Construction Stage first.",
                "无结构组——请先在施工阶段中定义。"
            ),
        );
        return;
    }
    let mut remove = None;
    for (i, o) in app.x2.creep.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt(("x2_creep_g", i))
                .selected_text(o.group.clone())
                .show_ui(ui, |ui| {
                    for g in &groups {
                        ui.selectable_value(&mut o.group, g.clone(), g);
                    }
                });
            ui.radio_value(&mut o.mode, 0, trf!("Scale φ", "缩放 φ"));
            ui.radio_value(&mut o.mode, 1, trf!("Constant φ", "常数 φ"));
            ui.add(
                egui::DragValue::new(&mut o.value)
                    .range(0.0..=10.0)
                    .speed(0.01),
            );
            if ui.button(trf!("Reset", "重置")).clicked() {
                *o = CreepOverride {
                    group: o.group.clone(),
                    ..CreepOverride::default()
                };
            }
            if ui.button(trf!("Remove", "删除")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        app.x2.creep.remove(i);
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(trf!("Add", "添加")).clicked() {
            let used: Vec<&String> = app.x2.creep.iter().map(|o| &o.group).collect();
            let g = groups
                .iter()
                .find(|g| !used.contains(g))
                .unwrap_or(&groups[0])
                .clone();
            app.x2.creep.push(CreepOverride {
                group: g,
                ..CreepOverride::default()
            });
        }
        if theme::footer_button(ui, "Apply", true, true) {
            let c = app.x2.creep.clone();
            // Validate now (the stage builder would only refuse at
            // solve time): unknown group / duplicate / overlap.
            let mut cand = model.clone();
            let check = cand
                .edit_loads(|l| l.stage.creep_overrides = c.clone())
                .map_err(|e| e.message())
                .and_then(|()| cand.construction().validate(&cand));
            match check {
                Ok(()) => {
                    commit_loads(app, "Creep Coefficient for Construction Stage", |l| {
                        l.stage.creep_overrides = c
                    });
                }
                Err(e) => {
                    app.x2.error = Some(e);
                    app.x2.message = None;
                }
            }
        }
    });
    show_error_message(app, ui);
}

fn concurrent_ui(app: &mut ViewportApp, ui: &mut egui::Ui, kind: u8) {
    partial_note(
        ui,
        "Concurrent group: the critical moving-load arrangement of the governing component is recomputed and every tabulated value is read from that same arrangement (never spliced from max/min envelopes). Partial: moving-load cases only; no combination/stage concurrency.",
        "并发组：重算控制分量的最不利移动荷载布置，表中所有数值取自同一布置（绝不拼接 max/min 包络分量）。Partial：仅移动荷载工况；无组合/施工阶段并发。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let cases: Vec<(u32, String)> = model
        .loads()
        .moving
        .cases
        .iter()
        .map(|c| (c.id, c.name.clone()))
        .collect();
    if cases.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No moving load cases — define one under Moving Load first.",
                "无移动荷载工况——请先在移动荷载中定义。"
            ),
        );
        return;
    }
    // Group list of this kind.
    let idx: Vec<usize> = app
        .x2
        .concurrent
        .iter()
        .enumerate()
        .filter(|(_, g)| g.kind == kind)
        .map(|(i, _)| i)
        .collect();
    ui.horizontal_wrapped(|ui| {
        for &i in &idx {
            if ui
                .selectable_label(
                    app.x2.concurrent_sel == i,
                    app.x2.concurrent[i].name.clone(),
                )
                .clicked()
            {
                app.x2.concurrent_sel = i;
                app.x2.sync_concurrent_entities();
            }
        }
        if ui.button(trf!("Add group", "添加组")).clicked() {
            let id = app.x2.concurrent.iter().map(|g| g.id).max().unwrap_or(0) + 1;
            let first_entity = if kind == 0 {
                model.nodes().first().map_or(0, |n| n.id.0)
            } else {
                model.members().first().map_or(0, |m| m.id.0)
            };
            app.x2.concurrent.push(ConcurrentGroup {
                id,
                name: format!("CG{id}"),
                kind,
                moving_case: cases[0].0,
                governing_id: first_entity,
                entity_ids: vec![first_entity],
                ..ConcurrentGroup::default()
            });
            app.x2.concurrent_sel = app.x2.concurrent.len() - 1;
            app.x2.sync_concurrent_entities();
        }
    });
    let sel = app.x2.concurrent_sel;
    let valid = app.x2.concurrent.get(sel).is_some_and(|g| g.kind == kind);
    if valid {
        let comps: Vec<&str> = if kind == 0 {
            vec!["Rx", "Ry", "Rz", "Mx", "My", "Mz"]
        } else {
            vec![
                "N_i", "Vy_i", "Vz_i", "T_i", "My_i", "Mz_i", "N_j", "Vy_j", "Vz_j", "T_j", "My_j",
                "Mz_j",
            ]
        };
        let mut remove = false;
        {
            let st = &mut app.x2;
            let g = &mut st.concurrent[sel];
            egui::Grid::new("x2_cg").num_columns(2).show(ui, |ui| {
                ui.label(trf!("Name", "名称"));
                ui.text_edit_singleline(&mut g.name);
                ui.end_row();
                ui.label(trf!("Moving load case", "移动荷载工况"));
                egui::ComboBox::from_id_salt("x2_cg_case")
                    .selected_text(
                        cases
                            .iter()
                            .find(|c| c.0 == g.moving_case)
                            .map(|c| c.1.clone())
                            .unwrap_or_default(),
                    )
                    .show_ui(ui, |ui| {
                        for (id, n) in &cases {
                            ui.selectable_value(&mut g.moving_case, *id, n);
                        }
                    });
                ui.end_row();
                ui.label(if kind == 0 {
                    trf!("Governing node", "控制节点")
                } else {
                    trf!("Governing element", "控制单元")
                });
                ui.add(egui::DragValue::new(&mut g.governing_id).range(0..=10_000_000));
                ui.end_row();
                ui.label(trf!("Governing component", "控制分量"));
                egui::ComboBox::from_id_salt("x2_cg_comp")
                    .selected_text(comps.get(g.component).copied().unwrap_or("?"))
                    .show_ui(ui, |ui| {
                        for (k, c) in comps.iter().enumerate() {
                            ui.selectable_value(&mut g.component, k, *c);
                        }
                    });
                ui.end_row();
                ui.label(trf!("Critical", "最不利"));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut g.maximize, true, "max");
                    ui.radio_value(&mut g.maximize, false, "min");
                });
                ui.end_row();
                ui.label(if kind == 0 {
                    trf!("Tabulated nodes", "列表节点")
                } else {
                    trf!("Tabulated elements", "列表单元")
                });
                ui.text_edit_singleline(&mut st.concurrent_entities);
                ui.end_row();
            });
        }
        // Parse entity list (comma/space separated, Chinese commas ok).
        let parsed: Result<Vec<u32>, String> = app
            .x2
            .concurrent_entities
            .split([',', '，', ' '])
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                s.trim()
                    .parse::<u32>()
                    .map_err(|_| trf!("'{}' is not an id", "“{}”不是编号", s.trim()))
            })
            .collect();
        match parsed {
            Ok(ids) => app.x2.concurrent[sel].entity_ids = ids,
            Err(e) => theme::warning_row(ui, &e),
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(trf!("Use selection", "使用当前选择")).clicked() {
                let ids: Vec<u32> = if kind == 0 {
                    app.selected.nodes().iter().map(|n| n.0).collect()
                } else {
                    app.selected.members().iter().map(|m| m.0).collect()
                };
                if !ids.is_empty() {
                    app.x2.concurrent[sel].entity_ids = ids;
                    app.x2.sync_concurrent_entities();
                }
            }
            if ui.button(trf!("Reset", "重置")).clicked() {
                let g = &mut app.x2.concurrent[sel];
                g.component = 2;
                g.maximize = true;
            }
            if ui.button(trf!("Remove group", "删除组")).clicked() {
                remove = true;
            }
        });
        if remove {
            app.x2.concurrent.remove(sel);
            app.x2.concurrent_sel = 0;
            app.x2.sync_concurrent_entities();
            return;
        }
    }
    ui.horizontal_wrapped(|ui| {
        if theme::footer_button(ui, "Apply", true, true) {
            let c = app.x2.concurrent.clone();
            commit_loads(app, "Concurrent Groups", |l| l.moving.concurrent_groups = c);
        }
    });
    show_error_message(app, ui);
    if !valid {
        return;
    }
    // Evaluate (current moving results only).
    ui.separator();
    if app.project.analysis_status() != AnalysisStatus::Current {
        no_current_result(ui, app);
        return;
    }
    let group = app.x2.concurrent[sel].clone();
    let Some(analysis) = app.project.analysis.as_ref() else {
        return;
    };
    let Some(moving) = analysis.moving.as_ref() else {
        no_current_result(ui, app);
        return;
    };
    let Some(case) = moving.case(group.moving_case) else {
        theme::warning_row(
            ui,
            &trf!(
                "No moving-load result for this case — re-run the analysis.",
                "该工况无移动荷载结果——请重新运行分析。"
            ),
        );
        return;
    };
    if Some(&group)
        != model
            .loads()
            .moving
            .concurrent_groups
            .iter()
            .find(|g| g.id == group.id)
    {
        ui.label(theme::small(trf!(
            "(Draft not applied yet — table below uses the draft.)",
            "（草稿尚未应用——下表使用草稿。）"
        )));
    }
    match apus::x2cheap::concurrent_table(&model, moving, &group, &case.max) {
        Ok(t) => {
            ui.label(trf!(
                "Critical governing value: {:.3} (N / N·m)",
                "最不利控制值：{:.3}（N / N·m）",
                t.governing_value
            ));
            let header: Vec<String> = if kind == 0 {
                ["Node", "Rx (kN)", "Ry", "Rz", "Mx (kN·m)", "My", "Mz"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect()
            } else {
                let mut h = vec!["Element".to_string()];
                h.extend(
                    [
                        "N_i", "Vy_i", "Vz_i", "T_i", "My_i", "Mz_i", "N_j", "Vy_j", "Vz_j", "T_j",
                        "My_j", "Mz_j",
                    ]
                    .iter()
                    .map(|s| s.to_string()),
                );
                h
            };
            let rows: Vec<Vec<String>> = t
                .rows
                .iter()
                .map(|r| {
                    let mut v = vec![r.entity_id.to_string()];
                    match &r.values12 {
                        Some(f) => v.extend(f.iter().map(|x| format!("{:.2}", x / 1000.0))),
                        None => v.extend(r.values.iter().map(|x| format!("{:.2}", x / 1000.0))),
                    }
                    v
                })
                .collect();
            table(ui, "x2_cg_table", &header, &rows);
            let csv = std::iter::once(header.join(","))
                .chain(rows.iter().map(|r| r.join(",")))
                .collect::<Vec<_>>()
                .join("\n");
            copy_button(ui, &csv);
        }
        Err(e) => theme::warning_row(ui, &e),
    }
}

// ── Window host ──────────────────────────────────────────────────────

pub(crate) fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(tool) = app.x2.open else {
        return;
    };
    let mut open = true;
    let id = egui::Id::unique(("x2_tool", tool.slug()));
    let title = tool.label();
    egui::Window::new(title.clone())
        .id(id)
        .dockable(ctx, id, &title)
        .default_width(640.0)
        .open(&mut open)
        .show_scrolled(ctx, |ui| match tool {
            X2Tool::BeamDetail => beam_detail_ui(app, ui),
            X2Tool::ElementDetail => element_detail_ui(app, ui),
            X2Tool::RsNodal => rs_nodal_ui(app, ui),
            X2Tool::BridgeGirder => bridge_girder_ui(app, ui),
            X2Tool::TimeHistoryText => time_history_text_ui(app, ui),
            X2Tool::FiberResults => fiber_results_ui(app, ui),
            X2Tool::PushoverDeformations => pushover_deformations_ui(app, ui),
            X2Tool::HingeTable => hinge_table_ui(app, ui),
            X2Tool::PushoverText => pushover_text_ui(app, ui),
            X2Tool::IncrementFunctions => increment_ui(app, ui),
            X2Tool::MainControl => main_control_ui(app, ui),
            X2Tool::GeneralDesignTable => general_design_table_ui(app, ui),
            X2Tool::SectionForDesign => section_for_design_ui(app, ui),
            X2Tool::BatchDesign => batch_design_ui(app, ui),
            X2Tool::ChangeTendonProfile => tendon_profile_ui(app, ui),
            X2Tool::CreepCoefficient => creep_ui(app, ui),
            X2Tool::ConcurrentReaction => concurrent_ui(app, ui, 0),
            X2Tool::ConcurrentJointForce => concurrent_ui(app, ui, 1),
        });
    if !open {
        app.x2.open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::X2Tool;

    #[test]
    fn x2_tool_slugs_and_labels_unique() {
        let mut slugs: Vec<&str> = X2Tool::ALL.iter().map(|t| t.slug()).collect();
        let mut labels: Vec<&str> = X2Tool::ALL.iter().map(|t| t.label_en()).collect();
        slugs.sort_unstable();
        labels.sort_unstable();
        let n = X2Tool::ALL.len();
        slugs.dedup();
        labels.dedup();
        assert_eq!(slugs.len(), n);
        assert_eq!(labels.len(), n);
    }
}
