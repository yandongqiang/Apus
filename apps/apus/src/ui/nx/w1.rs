//! W1 cheap entries (post-V2 scope check, 2026-12-26): Pushover
//! result surfaces (Select / Reactions / Forces / Stresses / Hinge
//! Table over the W1 run-time recorded step data), Print / Print
//! Preview / Print Setup over the calculation-report HTML,
//! Save Current Stage As, Section Manager, Effective Width Scale
//! Factor, Define Constraint Label Direction, Misc. Load Tables,
//! Diagram (Define/Plot), Inelastic Hinge Result Tables, Moment
//! Magnifier (B1/B2) and Scale Up Factor for Column.
//!
//! Rules: Ribbon + command palette only; ZH default with live EN;
//! GUI-editable values with defaults + Reset; partials labelled in
//! the dialog; pushover/nonlinear results revision-filtered (stale
//! hidden); recorded step forces are the true augmented-state
//! values, never elastic recovery from displacements.

use crate::ViewportApp;
use crate::ui::dock::DockableWindow;
use crate::ui::theme;
use apus::analysis_round::AnalysisRoundOutput;
use apus::app_state::AppMessage;
use apus::i18n::trs;
use apus::trf;
use apus::w1::MomentMagnifierInput;

use super::analysis::{AnalysisOutputKind, AnalysisTool};

/// Commands of this round (ribbon + palette only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum W1Tool {
    SaveStageAs,
    Print,
    PrintPreview,
    PrintSetup,
    SectionManager,
    EffectiveWidthFactor,
    ConstraintLabel,
    MiscLoadTables,
    Diagram,
    InelasticHingeTables,
    PushoverSelect,
    PushoverReactions,
    PushoverForces,
    PushoverStresses,
    PushoverHingeTable,
    MomentMagnifier,
    ColumnScaleUp,
}

impl W1Tool {
    pub const ALL: [W1Tool; 17] = [
        W1Tool::SaveStageAs,
        W1Tool::Print,
        W1Tool::PrintPreview,
        W1Tool::PrintSetup,
        W1Tool::SectionManager,
        W1Tool::EffectiveWidthFactor,
        W1Tool::ConstraintLabel,
        W1Tool::MiscLoadTables,
        W1Tool::Diagram,
        W1Tool::InelasticHingeTables,
        W1Tool::PushoverSelect,
        W1Tool::PushoverReactions,
        W1Tool::PushoverForces,
        W1Tool::PushoverStresses,
        W1Tool::PushoverHingeTable,
        W1Tool::MomentMagnifier,
        W1Tool::ColumnScaleUp,
    ];

    /// English label (Civil NX registry label where one exists).
    pub const fn label_en(self) -> &'static str {
        match self {
            W1Tool::SaveStageAs => "Save Current Stage As",
            W1Tool::Print => "Print",
            W1Tool::PrintPreview => "Print Preview",
            W1Tool::PrintSetup => "Print Setup",
            W1Tool::SectionManager => "Section Manager",
            W1Tool::EffectiveWidthFactor => "Effective Width Scale Factor",
            W1Tool::ConstraintLabel => "Define Constraint Label Direction",
            W1Tool::MiscLoadTables => "Misc. Load Tables",
            W1Tool::Diagram => "Diagram",
            W1Tool::InelasticHingeTables => "Inelastic Hinge Result Tables",
            W1Tool::PushoverSelect => "Perform Pushover Analysis(Select)",
            W1Tool::PushoverReactions => "Pushover Reactions",
            W1Tool::PushoverForces => "Pushover Forces",
            W1Tool::PushoverStresses => "Pushover Stresses",
            W1Tool::PushoverHingeTable => "Pushover Hinge Table",
            W1Tool::MomentMagnifier => "Moment Magnifier(B1|Delta_b,B2|Delta_s)",
            W1Tool::ColumnScaleUp => "Scale Up Factor for Column",
        }
    }

    pub fn label(self) -> String {
        match self {
            // Composed labels carry their ZH twin inline; the rest
            // are registry labels already in the string table.
            W1Tool::PushoverReactions => trf!("Pushover Reactions", "推覆反力"),
            W1Tool::PushoverForces => trf!("Pushover Forces", "推覆内力"),
            W1Tool::PushoverStresses => trf!("Pushover Stresses", "推覆应力"),
            W1Tool::PushoverHingeTable => trf!("Pushover Hinge Table", "推覆铰表"),
            t => trs(t.label_en()).to_string(),
        }
    }

    pub const fn category(self) -> crate::ui::commands::CommandCategory {
        use crate::ui::commands::CommandCategory as C;
        match self {
            W1Tool::SaveStageAs | W1Tool::Print | W1Tool::PrintPreview | W1Tool::PrintSetup => {
                C::File
            }
            W1Tool::SectionManager
            | W1Tool::EffectiveWidthFactor
            | W1Tool::ConstraintLabel
            | W1Tool::MiscLoadTables
            | W1Tool::MomentMagnifier
            | W1Tool::ColumnScaleUp => C::Edit,
            W1Tool::PushoverSelect => C::Analysis,
            _ => C::View,
        }
    }

    pub const fn stage(self) -> super::registry::WorkflowStage {
        use super::registry::WorkflowStage as W;
        match self {
            W1Tool::SaveStageAs | W1Tool::Print | W1Tool::PrintPreview | W1Tool::PrintSetup => {
                W::Tools
            }
            W1Tool::SectionManager | W1Tool::EffectiveWidthFactor | W1Tool::ConstraintLabel => {
                W::Modeling
            }
            W1Tool::MiscLoadTables => W::Loads,
            W1Tool::PushoverSelect => W::Analysis,
            W1Tool::MomentMagnifier | W1Tool::ColumnScaleUp => W::Design,
            _ => W::Results,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            W1Tool::SaveStageAs => "file.save_current_stage_as",
            W1Tool::Print => "file.print",
            W1Tool::PrintPreview => "file.print_preview",
            W1Tool::PrintSetup => "file.print_setup",
            W1Tool::SectionManager => "property.section_manager",
            W1Tool::EffectiveWidthFactor => "property.effective_width_scale_factor",
            W1Tool::ConstraintLabel => "boundary.constraint_label_direction",
            W1Tool::MiscLoadTables => "load.misc_load_tables",
            W1Tool::Diagram => "results.diagram",
            W1Tool::InelasticHingeTables => "results.inelastic_hinge_result_tables",
            W1Tool::PushoverSelect => "pushover.perform_select",
            W1Tool::PushoverReactions => "pushover.reactions",
            W1Tool::PushoverForces => "pushover.forces",
            W1Tool::PushoverStresses => "pushover.stresses",
            W1Tool::PushoverHingeTable => "pushover.hinge_table",
            W1Tool::MomentMagnifier => "design.moment_magnifier",
            W1Tool::ColumnScaleUp => "design.scale_up_factor_for_column",
        }
    }
}

/// Dialog state (session only; persisted data lives in the model /
/// project views and is drafted here on open).
pub struct W1State {
    pub open: Option<W1Tool>,
    pub push_step: usize,
    pub stage_sel: usize,
    pub magnifier: MomentMagnifierInput,
    /// Effective-width factor draft: (section name, factor).
    pub eff_width: Vec<(String, f64)>,
    /// Column scale-up drafts.
    pub column_default: f64,
    pub column_selected: f64,
    /// Constraint label draft: (id, label, direction).
    pub constraint_labels: Vec<(u32, String, [f64; 3])>,
    pub message: Option<String>,
    pub error: Option<String>,
}

impl Default for W1State {
    fn default() -> Self {
        Self {
            open: None,
            push_step: usize::MAX,
            stage_sel: 0,
            magnifier: MomentMagnifierInput::default(),
            eff_width: Vec::new(),
            column_default: 1.0,
            column_selected: 0.0,
            constraint_labels: Vec::new(),
            message: None,
            error: None,
        }
    }
}

impl ViewportApp {
    pub(crate) fn open_w1_tool(&mut self, tool: W1Tool) {
        let Some(model) = self.project.model.as_ref() else {
            self.messages
                .push(AppMessage::error(trf!("No model loaded", "未加载模型")));
            return;
        };
        let st = &mut self.w1;
        st.open = Some(tool);
        st.error = None;
        st.message = None;
        st.eff_width = model
            .loads()
            .composite
            .sections
            .iter()
            .map(|s| (s.name.clone(), s.eff_width_factor))
            .collect();
        st.column_default = model.loads().concrete.column_scale_up_default;
        st.constraint_labels = model
            .boundary()
            .linear_constraints
            .iter()
            .map(|c| (c.id, c.label.clone(), c.label_dir))
            .collect();
        let n_stages = model.loads().stage.stages.len();
        if st.stage_sel >= n_stages {
            st.stage_sel = n_stages.saturating_sub(1);
        }
    }
}

// ── Shared helpers ───────────────────────────────────────────────────

fn partial_note(ui: &mut egui::Ui, en: &str, zh: &str) {
    ui.horizontal(|ui| {
        theme::partial_badge(ui);
        ui.label(theme::small(
            if apus::i18n::is_zh() { zh } else { en }.to_string(),
        ));
    });
}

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

fn copy_button(ui: &mut egui::Ui, text: &str) {
    if ui.button(trf!("Copy CSV", "复制 CSV")).clicked() {
        ui.ctx().copy_text(text.to_string());
    }
}

fn current_output(
    app: &ViewportApp,
    kind: AnalysisOutputKind,
) -> Result<AnalysisRoundOutput, String> {
    let rev = app.project.model.as_ref().map(|m| m.revision());
    if let Some(o) = app.analysis_round.current_output(kind, rev) {
        return Ok(o.clone());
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

/// Step slider shared by the pushover surfaces; returns the step.
fn push_step_slider(
    app: &mut ViewportApp,
    ui: &mut egui::Ui,
    result: &structural_analysis::PushoverResult,
) -> usize {
    let nsteps = result.curve.len().max(1);
    if app.w1.push_step >= nsteps {
        app.w1.push_step = nsteps - 1;
    }
    let step = app.w1.push_step;
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Step", "步"));
        ui.add(egui::Slider::new(&mut app.w1.push_step, 0..=(nsteps - 1)));
        if let Some(p) = result.curve.get(step) {
            ui.label(trf!(
                "control Δ = {:.4} m, base shear = {:.1} kN",
                "控制位移 Δ = {:.4} m，基底剪力 = {:.1} kN",
                p[0],
                p[1] / 1000.0
            ));
        }
        if step == 0 {
            ui.label(theme::small(trf!(
                "(initial point, before gravity preload)",
                "（初始点，重力预载之前）"
            )));
        }
    });
    step
}

fn pushover_surface(
    app: &mut ViewportApp,
    ui: &mut egui::Ui,
    kind: u8, // 0 reactions, 1 forces, 2 stresses, 3 hinge table
) {
    let (en, zh) = match kind {
        0 => (
            "Support reactions recorded at run time at each converged pushover step (true augmented-state values). Partial: no viewport arrows here; fibre pushover does not record step reactions.",
            "每个收敛推覆步运行时记录的支座反力（增广状态真值）。Partial：此处无视口箭头；纤维推覆不记录逐步反力。",
        ),
        1 => (
            "Member end forces (local) recorded at run time at each converged pushover step — yielded hinges show the backbone-capped moment, never elastic recovery. Partial: fibre pushover does not record step forces.",
            "每个收敛推覆步运行时记录的单元端内力（局部坐标）——屈服铰显示骨架封顶弯矩，绝非弹性恢复。Partial：纤维推覆不记录逐步内力。",
        ),
        2 => (
            "Extreme-fibre stress estimate from the recorded end forces (same bounding-box formula as the Results beam-stress table). Partial: elastic section stress, no fibre stress; fibre pushover does not record step forces.",
            "由记录的端内力估算的边缘纤维应力（与结果梁应力表相同的包络盒公式）。Partial：弹性截面应力，无纤维应力；纤维推覆不记录逐步内力。",
        ),
        _ => (
            "Hinge state at each converged pushover step (rotation, moment, elastic/yielded/beyond-θu). Partial: fibre pushover reports no lumped hinges.",
            "每个收敛推覆步的铰状态（转角、弯矩、弹性/屈服/超过 θu）。Partial：纤维推覆不报告集中铰。",
        ),
    };
    partial_note(ui, en, zh);
    let out = match current_output(app, AnalysisOutputKind::Pushover) {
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
    let recorded = match kind {
        0 => !result.reactions.is_empty(),
        3 => !result.hinge_states.is_empty(),
        _ => !result.member_forces.is_empty(),
    };
    if !recorded {
        theme::warning_row(
            ui,
            &trf!(
                "This pushover result carries no recorded step data (fibre path or an older run) — re-run the lumped-hinge pushover.",
                "该推覆结果无逐步记录数据（纤维路径或旧运行）——请重新运行集中铰推覆。"
            ),
        );
        return;
    }
    let step = push_step_slider(app, ui, result);
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let cap = 500usize;
    match kind {
        0 => {
            let r = &result.reactions[step];
            let header: Vec<String> = ["Node", "Rx (kN)", "Ry", "Rz", "Mx (kN·m)", "My", "Mz"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let rows: Vec<Vec<String>> = model
                .nodes()
                .iter()
                .enumerate()
                .filter(|(i, _)| (0..6).any(|k| r.get(i * 6 + k).copied().unwrap_or(0.0) != 0.0))
                .take(cap)
                .map(|(i, n)| {
                    let mut v = vec![n.id.0.to_string()];
                    v.extend((0..6).map(|k| {
                        format!("{:.2}", r.get(i * 6 + k).copied().unwrap_or(0.0) / 1000.0)
                    }));
                    v
                })
                .collect();
            table(ui, "w1_push_reactions", &header, &rows);
            let mut csv =
                String::from("step,control_disp_m,base_shear_kN,node,Rx_kN,Ry,Rz,Mx_kNm,My,Mz\n");
            for (s, rr) in result.reactions.iter().enumerate() {
                let p = result.curve.get(s).copied().unwrap_or([0.0, 0.0]);
                for (i, n) in model.nodes().iter().enumerate() {
                    if (0..6).all(|k| rr.get(i * 6 + k).copied().unwrap_or(0.0) == 0.0) {
                        continue;
                    }
                    csv.push_str(&format!(
                        "{s},{:.6},{:.3},{},{}\n",
                        p[0],
                        p[1] / 1000.0,
                        n.id.0,
                        (0..6)
                            .map(|k| format!(
                                "{:.4}",
                                rr.get(i * 6 + k).copied().unwrap_or(0.0) / 1000.0
                            ))
                            .collect::<Vec<_>>()
                            .join(",")
                    ));
                }
            }
            copy_button(ui, &csv);
        }
        1 => {
            let f = &result.member_forces[step];
            let mut header = vec!["Elem".to_string()];
            header.extend(
                [
                    "N_i", "Vy_i", "Vz_i", "T_i", "My_i", "Mz_i", "N_j", "Vy_j", "Vz_j", "T_j",
                    "My_j", "Mz_j",
                ]
                .iter()
                .map(|s| s.to_string()),
            );
            ui.label(theme::small(trf!(
                "Forces kN, moments kN·m (local).",
                "力 kN，弯矩 kN·m（局部坐标）。"
            )));
            let rows: Vec<Vec<String>> = model
                .members()
                .iter()
                .enumerate()
                .take(cap)
                .filter_map(|(mi, m)| {
                    f.get(mi).map(|e| {
                        let mut v = vec![m.id.0.to_string()];
                        v.extend(e.iter().map(|x| format!("{:.2}", x / 1000.0)));
                        v
                    })
                })
                .collect();
            table(ui, "w1_push_forces", &header, &rows);
            let mut csv = String::from(
                "step,control_disp_m,base_shear_kN,elem,N_i,Vy_i,Vz_i,T_i,My_i,Mz_i,N_j,Vy_j,Vz_j,T_j,My_j,Mz_j\n",
            );
            for (s, ff) in result.member_forces.iter().enumerate() {
                let p = result.curve.get(s).copied().unwrap_or([0.0, 0.0]);
                for (mi, m) in model.members().iter().enumerate() {
                    if let Some(e) = ff.get(mi) {
                        csv.push_str(&format!(
                            "{s},{:.6},{:.3},{},{}\n",
                            p[0],
                            p[1] / 1000.0,
                            m.id.0,
                            e.iter()
                                .map(|x| format!("{:.4}", x / 1000.0))
                                .collect::<Vec<_>>()
                                .join(",")
                        ));
                    }
                }
            }
            copy_button(ui, &csv);
        }
        2 => {
            let rows = apus::w1::pushover_stress_rows(&model, result, step);
            let header: Vec<String> = [
                "Elem",
                "End",
                "Axial (MPa)",
                "Bending-y",
                "Bending-z",
                "Max |σ|",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            let trows: Vec<Vec<String>> = rows
                .iter()
                .take(cap)
                .map(|r| {
                    vec![
                        r.member_id.to_string(),
                        if r.end == 0 { "i".into() } else { "j".into() },
                        format!("{:.2}", r.axial_mpa),
                        format!("{:.2}", r.bending_y_mpa),
                        format!("{:.2}", r.bending_z_mpa),
                        format!("{:.2}", r.max_abs_mpa),
                    ]
                })
                .collect();
            table(ui, "w1_push_stresses", &header, &trows);
            let mut csv = String::from(
                "step,control_disp_m,base_shear_kN,elem,end,axial_MPa,bending_y_MPa,bending_z_MPa,max_abs_MPa\n",
            );
            for s in 0..result.member_forces.len() {
                let p = result.curve.get(s).copied().unwrap_or([0.0, 0.0]);
                for r in apus::w1::pushover_stress_rows(&model, result, s) {
                    csv.push_str(&format!(
                        "{s},{:.6},{:.3},{},{},{:.4},{:.4},{:.4},{:.4}\n",
                        p[0],
                        p[1] / 1000.0,
                        r.member_id,
                        if r.end == 0 { "i" } else { "j" },
                        r.axial_mpa,
                        r.bending_y_mpa,
                        r.bending_z_mpa,
                        r.max_abs_mpa
                    ));
                }
            }
            copy_button(ui, &csv);
        }
        _ => {
            let hs = &result.hinge_states[step];
            let header = vec![
                "Elem".to_string(),
                trf!("End", "端"),
                trf!("Axis", "轴"),
                "θ (rad)".into(),
                "M (kN·m)".into(),
                trf!("State", "状态"),
            ];
            let state_label = |s: u8| match s {
                0 => trf!("elastic", "弹性"),
                1 => trf!("yielded", "屈服"),
                _ => trf!("beyond θu", "超过 θu"),
            };
            let rows: Vec<Vec<String>> = hs
                .iter()
                .take(cap)
                .map(|h| {
                    vec![
                        model
                            .members()
                            .get(h.member)
                            .map_or(h.member.to_string(), |m| m.id.0.to_string()),
                        if h.end == 0 { "i".into() } else { "j".into() },
                        if h.axis == 1 { "y".into() } else { "z".into() },
                        format!("{:.5}", h.theta),
                        format!("{:.2}", h.moment / 1000.0),
                        state_label(h.state),
                    ]
                })
                .collect();
            table(ui, "w1_push_hinges", &header, &rows);
            let mut csv = String::from(
                "step,control_disp_m,base_shear_kN,elem,end,axis,theta_rad,moment_kNm,state\n",
            );
            for (s, hh) in result.hinge_states.iter().enumerate() {
                let p = result.curve.get(s).copied().unwrap_or([0.0, 0.0]);
                for h in hh {
                    csv.push_str(&format!(
                        "{s},{:.6},{:.3},{},{},{},{:.6e},{:.4},{}\n",
                        p[0],
                        p[1] / 1000.0,
                        model
                            .members()
                            .get(h.member)
                            .map_or(h.member.to_string(), |m| m.id.0.to_string()),
                        if h.end == 0 { "i" } else { "j" },
                        h.axis,
                        h.theta,
                        h.moment / 1000.0,
                        h.state
                    ));
                }
            }
            copy_button(ui, &csv);
        }
    }
}

fn pushover_select_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Pushover with hinges only at the selected members' ends (both bending axes, Nonlinear backbone; stored settings untouched). Partial: Civil (Select) semantics unverified; fibre pushover is not used here.",
        "仅在选定单元端部设铰的推覆（双弯曲轴，非线性骨架；不改存储设置）。Partial：Civil (Select) 语义未核实；此处不用纤维推覆。",
    );
    let sel: Vec<u32> = app.selected.members().iter().map(|m| m.0).collect();
    ui.label(trf!(
        "Selected members: {}",
        "已选单元：{}",
        if sel.is_empty() {
            trf!("(none)", "（无）")
        } else {
            sel.iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        }
    ));
    if sel.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "Select members first, or use Perform Pushover Analysis (All) in the Pushover dialog.",
                "请先选择单元，或在推覆对话框中使用推覆分析（全部）。"
            ),
        );
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !sel.is_empty(),
                egui::Button::new(trf!("Run Pushover (Select)", "运行推覆（选定）")),
            )
            .clicked()
        {
            app.analysis_round.request = Some(super::analysis::AnalysisRequest::PushoverSelect(
                sel.clone(),
            ));
            if app.start_job(crate::ui::jobs::JobKind::AnalysisRound) {
                app.w1.message = Some(trf!("Running in the background…", "后台运行中…"));
                app.w1.error = None;
            } else {
                app.analysis_round.request = None;
                app.w1.error = Some(trf!(
                    "A background job is already running.",
                    "已有后台任务在运行。"
                ));
            }
        }
        if ui
            .button(trf!("Open Pushover dialog", "打开推覆对话框"))
            .clicked()
        {
            app.open_analysis_tool(AnalysisTool::Pushover);
        }
    });
}

// ── Print / Print Preview / Print Setup ──────────────────────────────

fn print_html(app: &mut ViewportApp, ui: &mut egui::Ui, preview: bool) {
    partial_note(
        ui,
        "Prints the calculation-report HTML through the browser (paper / margin / orientation from Print Setup). Partial: no native printer API — use the browser print dialog (Ctrl+P) for paper or PDF; viewport figures are not captured here (use Calculation Report for figures).",
        "经浏览器打印计算书 HTML（纸张/边距/方向见打印设置）。Partial：无原生打印机 API——请用浏览器打印对话框（Ctrl+P）输出纸质或 PDF；此处不捕获视口插图（插图请用计算书）。",
    );
    let settings = app.report_settings();
    ui.label(trf!(
        "Paper: {} · margin {:.0} mm · {}",
        "纸张：{} · 边距 {:.0} mm · {}",
        settings.paper.label(),
        settings.margin_mm,
        if settings.landscape {
            trf!("landscape", "横向")
        } else {
            trf!("portrait", "纵向")
        }
    ));
    let label = if preview {
        trf!(
            "Generate preview and open in browser",
            "生成预览并在浏览器打开"
        )
    } else {
        trf!(
            "Generate print HTML and open in browser",
            "生成打印 HTML 并在浏览器打开"
        )
    };
    if ui.button(label).clicked() {
        match super::report::gather_report_input(app) {
            Ok(input) => {
                let html = apus::report::report_html(&input);
                let dir = app.export_dir();
                let path = dir.join(if preview {
                    "apus-print-preview.html"
                } else {
                    "apus-print.html"
                });
                match std::fs::write(&path, html) {
                    Ok(()) => {
                        let url =
                            format!("file:///{}", path.display().to_string().replace('\\', "/"));
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                        app.w1.message = Some(trf!(
                            "Written to {} and opened in the browser — print with Ctrl+P.",
                            "已写入 {} 并在浏览器打开——用 Ctrl+P 打印。",
                            path.display()
                        ));
                        app.w1.error = None;
                    }
                    Err(e) => {
                        app.w1.error = Some(trf!("write failed: {e}", "写入失败：{e}"));
                    }
                }
            }
            Err(e) => app.w1.error = Some(e),
        }
    }
}

fn print_setup_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Paper, margin and orientation of the calculation-report / print HTML (@page rule), stored per project. Partial: printer selection and copies live in the browser print dialog.",
        "计算书/打印 HTML 的纸张、边距与方向（@page 规则），按项目存储。Partial：打印机选择与份数在浏览器打印对话框中。",
    );
    let mut s = app.report_settings();
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Paper", "纸张"));
        for p in apus::report::PaperSize::ALL {
            if ui.selectable_label(s.paper == p, p.label()).clicked() {
                s.paper = p;
                changed = true;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Margin (mm)", "边距 (mm)"));
        changed |= ui
            .add(
                egui::DragValue::new(&mut s.margin_mm)
                    .range(5.0..=50.0)
                    .speed(0.5),
            )
            .changed();
        if ui.button(trf!("Reset", "重置")).clicked() {
            s.margin_mm = 18.0;
            changed = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Orientation", "方向"));
        if ui
            .selectable_label(!s.landscape, trf!("Portrait", "纵向"))
            .clicked()
        {
            s.landscape = false;
            changed = true;
        }
        if ui
            .selectable_label(s.landscape, trf!("Landscape", "横向"))
            .clicked()
        {
            s.landscape = true;
            changed = true;
        }
    });
    if changed {
        app.set_report_settings(s);
        app.w1.message = Some(trf!(
            "Print setup saved with the project.",
            "打印设置已随项目保存。"
        ));
    }
}

// ── Save Current Stage As ────────────────────────────────────────────

fn save_stage_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Saves a standalone project of the chosen construction stage (end of stage): inactive members and inactive boundary-group supports/springs are removed, the stage list is cleared. Partial: load cases/combinations are kept whole (loads are not pruned by stage), tendon/age state is not baked in, plates/solids stay (they have no structure groups).",
        "将所选施工阶段（阶段末）另存为独立项目：移除未激活单元与未激活边界组的支座/弹簧，清空阶段表。Partial：荷载工况/组合整体保留（不按阶段裁剪荷载），钢束/龄期状态不固化，板/实体保留（无结构组）。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let stages = &model.loads().stage.stages;
    if stages.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No construction stages defined — define them in the Construction Stage dialog first.",
                "未定义施工阶段——请先在施工阶段对话框中定义。"
            ),
        );
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Stage", "阶段"));
        egui::ComboBox::from_id_salt("w1_stage_sel")
            .selected_text(format!(
                "{}: {}",
                app.w1.stage_sel + 1,
                stages[app.w1.stage_sel].name
            ))
            .show_ui(ui, |ui| {
                for (i, s) in stages.iter().enumerate() {
                    ui.selectable_value(&mut app.w1.stage_sel, i, format!("{}: {}", i + 1, s.name));
                }
            });
    });
    match apus::w1::stage_snapshot(&model, app.w1.stage_sel) {
        Ok((snap, rep)) => {
            ui.label(trf!(
                "Members kept {} / removed {}; supports removed {}; springs removed {}.",
                "保留单元 {} / 移除 {}；移除支座 {}；移除弹簧 {}。",
                rep.members_kept,
                rep.members_removed,
                rep.supports_removed,
                rep.springs_removed
            ));
            if ui
                .button(trf!("Save stage snapshot as…", "另存阶段快照为…"))
                .clicked()
            {
                let dir = app.export_dir();
                let picked = rfd::FileDialog::new()
                    .set_title(trf!("Save Current Stage As", "另存当前阶段"))
                    .set_directory(&dir)
                    .set_file_name(format!(
                        "{}-stage{}.apm",
                        apus::capture::sanitize_filename(&app.project.name),
                        app.w1.stage_sel + 1
                    ))
                    .add_filter("Apus project", &["apm"])
                    .save_file();
                if let Some(path) = picked {
                    // EXT1: stage snapshots are `.apm` models.
                    let path = if path.extension().is_none() {
                        path.with_extension("apm")
                    } else {
                        path
                    };
                    if !apus::persistence::is_model_path(&path) {
                        app.w1.error = Some(trf!(
                            "Models are saved as .apm files only: {}. Change the extension to .apm and save again.",
                            "模型只能保存为 .apm 文件：{}。请把扩展名改为 .apm 后重新保存。",
                            path.display()
                        ));
                        return;
                    }
                    let views = app.snapview.named.clone();
                    match apus::persistence::save_project_full(&path, &snap, None, &views) {
                        Ok(()) => {
                            app.w1.message = Some(trf!(
                                "Stage snapshot saved to {} (current model untouched). Warning: {}",
                                "阶段快照已保存到 {}（当前模型未改动）。警告：{}",
                                path.display(),
                                rep.warnings.join("; ")
                            ));
                            app.w1.error = None;
                        }
                        Err(e) => {
                            app.w1.error = Some(trf!("save failed: {e}", "保存失败：{e}"));
                        }
                    }
                }
            }
        }
        Err(e) => theme::warning_row(ui, &e),
    }
}

// ── Section Manager ──────────────────────────────────────────────────

fn section_manager_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Section library with usage counts and computed properties. Partial: stiffness scale factors, reinforcement and stress points are not modelled; edit sections in the Section Table.",
        "截面库及使用计数与计算特性。Partial：刚度系数、配筋与应力点未建模；截面编辑在截面表中。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let rows = apus::w1::section_manager_rows(&model);
    if rows.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No library sections yet — create them in the Section Table.",
                "尚无库截面——请在截面表中创建。"
            ),
        );
    } else {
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
                    format!("{:.4e}", r.area_m2),
                    format!("{:.4e}", r.iy_m4),
                    format!("{:.4e}", r.iz_m4),
                    format!("{:.4e}", r.j_m4),
                    format!("{:.3}", r.depth_m),
                    format!("{:.3}", r.width_m),
                ]
            })
            .collect();
        table(ui, "w1_section_manager", &header, &trows);
        let csv =
            std::iter::once("id,name,members,area_m2,Iy_m4,Iz_m4,J_m4,depth_m,width_m".to_string())
                .chain(rows.iter().map(|r| {
                    format!(
                        "{},{},{},{:.6e},{:.6e},{:.6e},{:.6e},{:.4},{:.4}",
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
    if ui
        .button(trf!("Open Section Table", "打开截面表"))
        .clicked()
    {
        app.open_table(super::panes::TableKind::SectionLib);
    }
}

// ── Effective Width Scale Factor ─────────────────────────────────────

fn effective_width_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Per composite section: multiplies the final effective deck width (entered b_eff or the span/spacing estimate) in the composite design check. Default 1.0 = no scaling. Partial: the estimate itself stays partial (see Composite Design).",
        "逐组合截面：乘以最终桥面板有效宽度（输入 b_eff 或跨度/间距估算）用于组合设计验算。默认 1.0 = 不缩放。Partial：估算本身仍为 partial（见组合设计）。",
    );
    if app.w1.eff_width.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No composite sections defined — define them in Composite Design first.",
                "未定义组合截面——请先在组合设计中定义。"
            ),
        );
        return;
    }
    let mut changed = false;
    for (name, factor) in &mut app.w1.eff_width {
        ui.horizontal_wrapped(|ui| {
            ui.label(name.clone());
            changed |= ui
                .add(
                    egui::DragValue::new(factor)
                        .range(0.05..=5.0)
                        .speed(0.01)
                        .fixed_decimals(3),
                )
                .changed();
            if ui.button(trf!("Reset", "重置")).clicked() {
                *factor = 1.0;
                changed = true;
            }
        });
    }
    if ui
        .add_enabled(changed, egui::Button::new(trf!("Apply", "应用")))
        .clicked()
    {
        let draft = app.w1.eff_width.clone();
        if let Some(model) = app.project.model.clone() {
            let mut m = model;
            let r = m.edit_loads(|l| {
                for sec in &mut l.composite.sections {
                    if let Some((_, f)) = draft.iter().find(|(n, _)| n == &sec.name) {
                        sec.eff_width_factor = *f;
                    }
                }
            });
            match r {
                Ok(()) => {
                    if app.commit_edit(m, trf!("Effective Width Scale Factor", "有效宽度系数"))
                    {
                        app.w1.message = Some(trf!(
                            "Applied (one undo step). Re-run Composite Design to see the scaled b_eff.",
                            "已应用（一步撤销）。重新运行组合设计查看缩放后的 b_eff。"
                        ));
                        app.w1.error = None;
                    }
                }
                Err(e) => app.w1.error = Some(e.message()),
            }
        }
    }
}

// ── Define Constraint Label Direction ────────────────────────────────

fn constraint_label_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Display label + direction per linear constraint (annotation only — no solver effect; shown here and carried in MGT *APUS-CONSTRAINT-LABEL). Partial: Civil label semantics unverified; labels must not contain ',' or ';'.",
        "逐线性约束的显示标签与方向（仅标注——不影响求解；在此显示并经 MGT *APUS-CONSTRAINT-LABEL 携带）。Partial：Civil 标签语义未核实；标签不得含 ',' 或 ';'。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    if app.w1.constraint_labels.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No linear constraints defined — define them in Boundary ▸ Linear Constraints first.",
                "未定义线性约束——请先在边界 ▸ 线性约束中定义。"
            ),
        );
        return;
    }
    let equations: std::collections::HashMap<u32, String> = model
        .boundary()
        .linear_constraints
        .iter()
        .map(|c| (c.id, c.equation()))
        .collect();
    let mut changed = false;
    for (id, label, dir) in &mut app.w1.constraint_labels {
        ui.label(format!(
            "#{id}  {}",
            equations.get(id).cloned().unwrap_or_default()
        ));
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Label", "标签"));
            changed |= ui.text_edit_singleline(label).changed();
            ui.label(trf!("Direction x,y,z", "方向 x,y,z"));
            for v in dir.iter_mut() {
                changed |= ui
                    .add(egui::DragValue::new(v).range(-1.0..=1.0).speed(0.05))
                    .changed();
            }
            if ui.button(trf!("Reset", "重置")).clicked() {
                label.clear();
                *dir = [0.0; 3];
                changed = true;
            }
        });
    }
    if ui
        .add_enabled(changed, egui::Button::new(trf!("Apply", "应用")))
        .clicked()
    {
        let draft = app.w1.constraint_labels.clone();
        if draft
            .iter()
            .any(|(_, l, _)| l.contains(',') || l.contains(';'))
        {
            app.w1.error = Some(trf!(
                "Labels must not contain ',' or ';' (MGT field separators).",
                "标签不得含 ',' 或 ';'（MGT 字段分隔符）。"
            ));
            return;
        }
        let mut m = model;
        let r = m.edit_boundary(|b| {
            for c in &mut b.linear_constraints {
                if let Some((_, label, dir)) = draft.iter().find(|(id, _, _)| *id == c.id) {
                    c.label = label.clone();
                    c.label_dir = *dir;
                }
            }
        });
        match r {
            Ok(()) => {
                if app.commit_edit(
                    m,
                    trf!("Define Constraint Label Direction", "定义约束标签方向"),
                ) {
                    app.w1.message = Some(trf!("Applied (one undo step).", "已应用（一步撤销）。"));
                    app.w1.error = None;
                }
            }
            Err(e) => app.w1.error = Some(e.message()),
        }
    }
}

// ── Misc. Load Tables ────────────────────────────────────────────────

fn misc_load_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Record counts per load class in the current model, initial-force records included. The Initial Forces Geometric Stiffness sub-table is in the Table window (Misc. Load Tables drop-down). Partial: that table is read-only; edit in the Initial Forces dialog.",
        "当前模型逐荷载类别的记录计数（含初始力记录）。初始力几何刚度子表在表格窗口（杂项荷载表下拉）。Partial：该表只读；在初始力对话框编辑。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let rows = apus::w1::load_inventory(&model);
    let header = vec![trf!("Load class", "荷载类别"), trf!("Count", "数量")];
    let trows: Vec<Vec<String>> = rows
        .iter()
        .map(|r| vec![trs(r.class).to_string(), r.count.to_string()])
        .collect();
    table(ui, "w1_misc_load", &header, &trows);
    copy_button(ui, &apus::w1::load_inventory_csv(&model));
}

// ── Diagram (Define / Plot) ──────────────────────────────────────────

fn diagram_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Define/Plot internal-force diagrams: components, amplitude scale and member scope of the viewport overlay (same state as the Diagrams toggle). Partial: no per-diagram named definitions; diagrams need current results.",
        "定义/绘制内力图：视口叠加的分量、幅值系数与单元范围（与内力图开关同一状态）。Partial：无命名图定义；内力图需要当前结果。",
    );
    let d = &mut app.display;
    ui.checkbox(&mut d.show_diagrams, trf!("Show diagrams", "显示内力图"));
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut d.diagram_axial, trf!("Axial N", "轴力 N"));
        ui.checkbox(&mut d.diagram_shear, trf!("Shear Vy/Vz", "剪力 Vy/Vz"));
        ui.checkbox(&mut d.diagram_moment, trf!("Moment My/Mz", "弯矩 My/Mz"));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Amplitude scale", "幅值系数"));
        ui.add(
            egui::DragValue::new(&mut d.diagram_scale)
                .range(0.05..=20.0)
                .speed(0.05)
                .fixed_decimals(2),
        );
        if ui.button(trf!("Reset", "重置")).clicked() {
            d.diagram_scale = 1.0;
        }
    });
    ui.checkbox(
        &mut d.diagram_all_members,
        trf!(
            "All members (off = selected only)",
            "全部单元（关 = 仅选定）"
        ),
    );
}

// ── Inelastic Hinge Result Tables ────────────────────────────────────

fn inelastic_hinge_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Final hinge state of the nonlinear run with ductility θ/θy. Partial: event times are not stored; truss / GL-link / deformation sub-tables are not recorded.",
        "非线性运行的铰最终状态及延性 θ/θy。Partial：事件时刻未存储；桁架/一般连接/变形子表未记录。",
    );
    let out = match current_output(app, AnalysisOutputKind::Nonlinear) {
        Ok(o) => o,
        Err(e) => {
            theme::warning_row(ui, &e);
            if ui
                .button(trf!("Open Nonlinear dialog", "打开非线性对话框"))
                .clicked()
            {
                app.open_analysis_tool(AnalysisTool::Nonlinear);
            }
            return;
        }
    };
    let AnalysisRoundOutput::Nonlinear { output } = &out else {
        unreachable!()
    };
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let rows = apus::w1::inelastic_hinge_rows(&model, output);
    if rows.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "The nonlinear run recorded no hinges.",
                "非线性运行未记录铰。"
            ),
        );
        return;
    }
    let header: Vec<String> = [
        "Elem",
        "End",
        "Axis",
        "θ (rad)",
        "M (kN·m)",
        "State",
        "θ/θy",
        "Dissipated (J)",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let trows: Vec<Vec<String>> = rows
        .iter()
        .take(500)
        .map(|r| {
            vec![
                r.member_id.to_string(),
                if r.end == 0 { "i".into() } else { "j".into() },
                r.axis.to_string(),
                format!("{:.5}", r.theta),
                format!("{:.2}", r.moment_knm),
                r.state.to_string(),
                format!("{:.3}", r.ductility),
                format!("{:.1}", r.dissipated_j),
            ]
        })
        .collect();
    table(ui, "w1_inelastic_hinges", &header, &trows);
    copy_button(ui, &apus::w1::inelastic_hinge_csv(&model, output));
}

// ── Moment Magnifier ─────────────────────────────────────────────────

fn magnifier_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "AISC 360 Appendix 8 style B1/B2 calculator (secondary source, entry level): B1 = Cm/(1−α·Pr/Pe1) ≥ 1, B2 = 1/(1−α·Pstory/Pe,story) ≥ 1, Mr = B1·Mnt + B2·Mlt. GB 50010 Cm·ηns already runs inside Concrete Code Check. Partial: Pe values are user-entered, not taken from the buckling run.",
        "AISC 360 附录 8 风格 B1/B2 计算器（二手来源，入口级）：B1 = Cm/(1−α·Pr/Pe1) ≥ 1，B2 = 1/(1−α·Pstory/Pe,story) ≥ 1，Mr = B1·Mnt + B2·Mlt。GB 50010 Cm·ηns 已在混凝土验算内运行。Partial：Pe 为用户输入，不取自屈曲运行。",
    );
    let m = &mut app.w1.magnifier;
    let fields: [(&str, &str, &mut f64); 8] = [
        ("Cm", "Cm", &mut m.cm),
        (
            "α (1.0 LRFD / 1.6 ASD)",
            "α（1.0 LRFD / 1.6 ASD）",
            &mut m.alpha,
        ),
        ("Pr (kN)", "Pr (kN)", &mut m.pr_kn),
        (
            "Pe1 (kN, 0 = not entered)",
            "Pe1 (kN，0 = 未输入)",
            &mut m.pe1_kn,
        ),
        ("Pstory (kN)", "Pstory (kN)", &mut m.p_story_kn),
        (
            "Pe,story (kN, 0 = not entered)",
            "Pe,story (kN，0 = 未输入)",
            &mut m.pe_story_kn,
        ),
        ("Mnt (kN·m)", "Mnt (kN·m)", &mut m.m_nt_knm),
        ("Mlt (kN·m)", "Mlt (kN·m)", &mut m.m_lt_knm),
    ];
    for (en, zh, v) in fields {
        ui.horizontal_wrapped(|ui| {
            ui.label(if apus::i18n::is_zh() { zh } else { en });
            ui.add(egui::DragValue::new(v).speed(1.0).fixed_decimals(3));
        });
    }
    if ui.button(trf!("Reset", "重置")).clicked() {
        app.w1.magnifier = MomentMagnifierInput::default();
    }
    match apus::w1::moment_magnifier(&app.w1.magnifier) {
        Ok((b1, b2, mr, notes)) => {
            ui.strong(trf!(
                "B1 = {:.3} · B2 = {:.3} · Mr = {:.2} kN·m",
                "B1 = {:.3} · B2 = {:.3} · Mr = {:.2} kN·m",
                b1,
                b2,
                mr
            ));
            for n in notes {
                ui.label(theme::small(n));
            }
        }
        Err(e) => theme::warning_row(ui, &e),
    }
}

// ── Scale Up Factor for Column ───────────────────────────────────────

fn column_scale_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Multiplies the ULS design moments (both axes) in Concrete Code Check/Design; axial/shear and serviceability are untouched. Model default 1.0 = no scaling; per-member override for the selected members (0 = inherit). Partial: Civil column-only semantics unverified — the factor applies to every member it is set on.",
        "乘以混凝土验算/设计的 ULS 设计弯矩（双轴）；轴力/剪力与正常使用不受影响。模型默认 1.0 = 不缩放；选定单元可逐杆覆盖（0 = 继承）。Partial：Civil 仅柱语义未核实——系数对所有设置了的单元生效。",
    );
    let sel: Vec<u32> = app.selected.members().iter().map(|m| m.0).collect();
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Model default", "模型默认"));
        ui.add(
            egui::DragValue::new(&mut app.w1.column_default)
                .range(0.05..=5.0)
                .speed(0.01)
                .fixed_decimals(3),
        );
        if ui.button(trf!("Reset", "重置")).clicked() {
            app.w1.column_default = 1.0;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!(
            "Selected members ({}) override (0 = inherit)",
            "选定单元（{}）覆盖（0 = 继承）",
            sel.len()
        ));
        ui.add(
            egui::DragValue::new(&mut app.w1.column_selected)
                .range(0.0..=5.0)
                .speed(0.01)
                .fixed_decimals(3),
        );
    });
    if ui.button(trf!("Apply", "应用")).clicked() {
        if let Some(model) = app.project.model.clone() {
            let mut m = model;
            let default = app.w1.column_default;
            let selected_factor = app.w1.column_selected;
            let r = m.edit_loads(|l| {
                l.concrete.column_scale_up_default = default;
                for id in &sel {
                    if let Some(p) = l.concrete.members.iter_mut().find(|p| p.member == *id) {
                        p.column_scale_up = selected_factor;
                    } else if selected_factor > 0.0 {
                        let mut p = l.concrete.param_for(*id);
                        p.column_scale_up = selected_factor;
                        l.concrete.members.push(p);
                    }
                }
            });
            match r {
                Ok(()) => {
                    if app.commit_edit(m, trf!("Scale Up Factor for Column", "柱弯矩放大系数"))
                    {
                        app.w1.message = Some(trf!(
                            "Applied (one undo step). Re-run Concrete Code Check to see the scaled moments.",
                            "已应用（一步撤销）。重新运行混凝土验算查看缩放后的弯矩。"
                        ));
                        app.w1.error = None;
                    }
                }
                Err(e) => app.w1.error = Some(e.message()),
            }
        }
    }
}

// ── Window host ──────────────────────────────────────────────────────

pub(crate) fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(tool) = app.w1.open else {
        return;
    };
    let mut open = true;
    let id = egui::Id::unique(("w1_tool", tool.slug()));
    let title = tool.label();
    egui::Window::new(title.clone())
        .id(id)
        .dockable(ctx, id, &title)
        .default_width(640.0)
        .open(&mut open)
        .show_scrolled(ctx, |ui| {
            if let Some(e) = app.w1.error.clone() {
                theme::warning_row(ui, &e);
            }
            if let Some(m) = app.w1.message.clone() {
                ui.label(theme::small(m));
            }
            match tool {
                W1Tool::SaveStageAs => save_stage_ui(app, ui),
                W1Tool::Print => print_html(app, ui, false),
                W1Tool::PrintPreview => print_html(app, ui, true),
                W1Tool::PrintSetup => print_setup_ui(app, ui),
                W1Tool::SectionManager => section_manager_ui(app, ui),
                W1Tool::EffectiveWidthFactor => effective_width_ui(app, ui),
                W1Tool::ConstraintLabel => constraint_label_ui(app, ui),
                W1Tool::MiscLoadTables => misc_load_ui(app, ui),
                W1Tool::Diagram => diagram_ui(app, ui),
                W1Tool::InelasticHingeTables => inelastic_hinge_ui(app, ui),
                W1Tool::PushoverSelect => pushover_select_ui(app, ui),
                W1Tool::PushoverReactions => pushover_surface(app, ui, 0),
                W1Tool::PushoverForces => pushover_surface(app, ui, 1),
                W1Tool::PushoverStresses => pushover_surface(app, ui, 2),
                W1Tool::PushoverHingeTable => pushover_surface(app, ui, 3),
                W1Tool::MomentMagnifier => magnifier_ui(app, ui),
                W1Tool::ColumnScaleUp => column_scale_ui(app, ui),
            }
        });
    if !open {
        app.w1.open = None;
    }
}

/// Screenshot hook (debug builds): `NX_W1_DEMO=push` loads the
/// portal frame, runs the lumped-hinge pushover synchronously and
/// opens Pushover Reactions; `=magnifier` opens the Moment
/// Magnifier with the hand-check values; `=misc` opens Misc.
/// Load Tables.
#[cfg(debug_assertions)]
pub(crate) fn apply_demo(app: &mut ViewportApp) {
    match std::env::var("NX_W1_DEMO").as_deref() {
        Ok("push") => {
            app.load_preset(apus::model::PresetModel::Portal);
            if let Some(model) = app.project.model.clone() {
                let rev = model.revision();
                if let Ok(out) = apus::analysis_round::run_pushover(&model) {
                    app.analysis_round.store_output(rev, out);
                }
            }
            app.open_w1_tool(W1Tool::PushoverReactions);
        }
        Ok("magnifier") => {
            app.load_preset(apus::model::PresetModel::Portal);
            app.w1.magnifier = MomentMagnifierInput {
                cm: 0.85,
                alpha: 1.0,
                pr_kn: 500.0,
                pe1_kn: 5000.0,
                p_story_kn: 4000.0,
                pe_story_kn: 20000.0,
                m_nt_knm: 100.0,
                m_lt_knm: 50.0,
            };
            app.open_w1_tool(W1Tool::MomentMagnifier);
        }
        Ok("misc") => {
            app.load_preset(apus::model::PresetModel::Portal);
            app.open_w1_tool(W1Tool::MiscLoadTables);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::W1Tool;

    #[test]
    fn w1_tool_slugs_and_labels_unique() {
        let mut slugs: Vec<&str> = W1Tool::ALL.iter().map(|t| t.slug()).collect();
        let mut labels: Vec<&str> = W1Tool::ALL.iter().map(|t| t.label_en()).collect();
        slugs.sort_unstable();
        labels.sort_unstable();
        let n = W1Tool::ALL.len();
        slugs.dedup();
        labels.dedup();
        assert_eq!(slugs.len(), n);
        assert_eq!(labels.len(), n);
    }
}
