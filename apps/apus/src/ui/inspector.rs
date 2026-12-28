//! Right-hand Inspector panel (U4b object-context-driven).
//!
//! Layer 1 is always the selected object (Node / Member / Plate /
//! Solid / multi-selection), or the Project Information / Status
//! summary when nothing is selected — regardless of the active
//! [`WorkModule`](super::module::WorkModule), which now only
//! decides which layer-2 work-context group opens by default
//! (Section builder / Load cases / Analysis / Display).  Display
//! settings and Project Information live only here (layer 2 /
//! no-selection layer); there are no standalone duplicates.
//! Staged edit buffers carry a model-revision stamp: an external
//! change (table / AI / undo) refreshes a clean buffer and blocks
//! Apply on a dirty one instead of silently overwriting.
use super::layout;
use super::module::WorkModule;
use super::nx::p2::{fmt_num, unit_drag};
use super::theme::{self, TextPalette};
use super::{fmt, forces_grid};
use crate::ViewportApp;
use apus::app_state::{ActiveResult, AnalysisStatus, ModelSummary, ResultsSummary, SolverBackend};
use apus::display::ResultViewMode;
use apus::edit_model::{
    ComboTerm, EditModel, EndFixity, LoadCaseId, MemberPointLoad3D, NodalLoadSpec, SupportSpec,
};
use apus::i18n::tr;
use apus::i18n::trs;
use apus::selection::{SelectionSet, SelectionState};
use apus::trf;
use apus::units::Quantity;
use egui;
use structural_analysis::Dof3D;

/// Right-panel mode.  U2 de-duplication: the dead Agent placeholder and
/// the Outline summary were removed (the real AI assistant is its own
/// dock tab; counts live in the status bar / Works tree), so the
/// Properties pane always shows the Inspector.  The type and the
/// persisted index stay so old settings load: every stored value
/// (0 Inspector, 1 Agent, 2 Outline) maps to Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightPanelMode {
    #[default]
    Inspector,
}

impl RightPanelMode {
    pub const fn index(self) -> u8 {
        0
    }
    pub const fn from_index(_index: Option<u8>) -> Self {
        RightPanelMode::Inspector
    }
}

/// Desired width for a compact single-line entry field. /// /// A `TextEdit` defaults to a fixed `ui.spacing().text_edit_width` of 280 px; /// several of those side-by-side in a non-wrapping row would impose a minimum /// width far larger than [`INSPECTOR_MIN_WIDTH`], pinning the resizable panel /// open.  Sizing the fields from the current row width instead keeps the row ///narrower than the panel's own minimum.
/// Layer-2 Inspector group a command asks to expand + scroll to
/// (U4b: Display / Project Information registry entries).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorGroup {
    Analysis,
    Display,
    Project,
}

fn entry_width(ui: &egui::Ui) -> f32 {
    (ui.available_width() * 0.30).clamp(48.0, 110.0)
}

/// Draw the right panel (Inspector / Agent / Outline) for the active mode. /// /// The panel is resizable within a bounded width range (a small fraction of the /// window by default, hard-capped so it can never swallow the viewport) and can /// be collapsed entirely —— when collapsed its panel is not created at all, so ///the central viewport reclaims the space with no residual gap.
// The body is an immediately-called closure to keep the pre-dock diff small.
#[allow(clippy::redundant_closure_call)]
pub fn show_inspector(app: &mut ViewportApp, root: &mut egui::Ui) {
    let ctx = &root.ctx().clone();
    if app.inspector_collapsed {
        return;
    }
    // GUI optimisation round: drawn inside an egui_dock tab (`ui::dock`).
    (|ui: &mut egui::Ui| {
        // ──── Header row: mode switcher (compact segmented control) ——————
        egui::ScrollArea::vertical().show(ui, |ui| {
            //  Make the content fill the panel's width.  A resizable
            // side panel is only a stable fixed point at the width the user drags it to when its content is at least that wide; content narrower than the panel lets egui shrink the panel back down to its minimum every frame.
            ui.set_min_width(ui.available_width());
            show_module_inspector(app, ui);
        });

        //  Publish the live panel width for layout-preset persistence
        // (Phase P7-3 C2).  `ui.max_rect()` is the panel's *inner* rect; add the frame's inner margin back to recover the outer width.
        let margin = egui::Frame::side_top_panel(ui.style()).inner_margin;
        layout::publish_inspector_width(
            ctx,
            ui.max_rect().width() + (margin.left + margin.right) as f32,
        );
    })(root);
}

/// U4b context Inspector: object layer always on top, work
/// context / Analysis / Display / Project as collapsible layer-2
/// groups.  The module no longer gates the object layer.
fn show_module_inspector(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let locked = app.edit_locked();
    if locked {
        super::jobs::lock_banner(ui);
    }
    // Layer 1: the selected object (or project summary).
    super::jobs::locked_scope(ui, locked, |ui| show_object_layer(app, ui));
    ui.separator();

    // Layer 2: work context driven by the module (definition
    // editing, not object properties).
    match app.module {
        WorkModule::Section => {
            group(ui, "inspector_ctx_section", "Section builder", true, |ui| {
                super::jobs::locked_scope(ui, locked, |ui| {
                    super::section::show_section_module(app, ui)
                })
            });
        }
        WorkModule::Load => {
            group(ui, "inspector_ctx_load", "Load cases", true, |ui| {
                super::jobs::locked_scope(ui, locked, |ui| show_load_cases(app, ui))
            });
        }
        _ => {}
    }
    let focus = app.inspector_focus.take();
    group_focus(
        ui,
        "inspector_ctx_analysis",
        "Analysis",
        app.module == WorkModule::Analysis,
        focus == Some(InspectorGroup::Analysis),
        |ui| show_analysis_section(app, ui),
    );
    group_focus(
        ui,
        "inspector_ctx_display",
        "Display",
        app.module == WorkModule::Results,
        focus == Some(InspectorGroup::Display),
        |ui| show_display_section(app, ui),
    );
    // Project Information / Status: the no-selection layer-1 body
    // is this same summary, so only show the group when an object
    // is selected (no duplicate surface).
    if !app.selected.is_empty() {
        group_focus(
            ui,
            "inspector_ctx_project",
            "Project",
            false,
            focus == Some(InspectorGroup::Project),
            |ui| show_project_summary(app, ui),
        );
    }
    ui.separator();
    show_camera_section(app, ui);
}

/// Collapsible layer-2 group.
fn group(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    default_open: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    group_focus(ui, id, label, default_open, false, body);
}

/// Collapsible group that a command can force open + scroll to
/// once (U4b deep link into the Inspector).
fn group_focus(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    default_open: bool,
    focus: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    let header = egui::CollapsingHeader::new(theme::body(tr(label)).strong())
        .id_salt(id)
        .default_open(default_open || focus)
        .open(focus.then_some(true));
    let resp = header.show(ui, body);
    if focus {
        resp.header_response.scroll_to_me(Some(egui::Align::TOP));
    }
}

/// Layer 1 dispatch by selection (U4b).
fn show_object_layer(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let set = app.selected.clone();
    match set.single() {
        Some(SelectionState::Node(id)) => show_node_object(app, ui, id),
        Some(SelectionState::Member(id)) => show_member_object(app, ui, id),
        Some(SelectionState::Plate(id)) => super::nx::select::show_plate_panel(app, ui, id),
        Some(SelectionState::Solid(id)) => super::nx::select::show_solid_panel(app, ui, id),
        _ if set.is_empty() => {
            theme::section_head(ui, "Project");
            show_project_summary(app, ui);
        }
        _ => show_multi_selection(app, ui, &set),
    }
}

/// Project Information + Status (U4b; the single home of both
/// registry entries).  Name / description are project-level
/// metadata: editing them marks the project dirty but never
/// bumps the model revision, so results stay Current.
fn show_project_summary(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    egui::Grid::new("inspector_project_info")
        .num_columns(2)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            ui.label(tr("Project name"));
            ui.add(
                egui::TextEdit::singleline(&mut app.project.name)
                    .desired_width((ui.available_width() - 8.0).clamp(110.0, 240.0)),
            );
            ui.end_row();
            ui.label(tr("Description"));
            ui.add(
                egui::TextEdit::multiline(&mut app.project.description)
                    .desired_rows(2)
                    .desired_width((ui.available_width() - 8.0).clamp(110.0, 240.0)),
            );
            ui.end_row();
        });
    if app.project_info_dirty() {
        ui.label(theme::small(tr("Unsaved project information changes.")).color(text.stale));
    }
    ui.separator();
    // Status: analysis state, counts, units, file.
    show_job_status(app, ui);
    let summary = app.project.model.as_ref().map(ModelSummary::from_model);
    show_model_summary(ui, summary.as_ref(), text);
    if let Some(model) = app.project.model.as_ref() {
        ui.label(trf!(
            "Plates: {} \u{b7} Solids: {}",
            "板单元：{} · 实体单元：{}",
            model.plates().plates.len(),
            model.solids().solids.len()
        ));
        ui.label(trf!(
            "Load cases: {} \u{b7} Combinations: {}",
            "荷载工况：{} · 荷载组合：{}",
            model.n_load_cases(),
            model.n_combinations()
        ));
        ui.label(trf!(
            "Materials: {} \u{b7} Sections: {}",
            "材料：{} · 截面：{}",
            model.materials().len(),
            model.sections().len()
        ));
    }
    let units = app.display_units();
    ui.label(trf!(
        "Units: {} / {}",
        "单位：{} / {}",
        units.label(Quantity::Force),
        units.label(Quantity::Length)
    ));
    match &app.project_path {
        Some(path) => {
            ui.label(theme::small(trf!("File: {}", "文件：{}", path.display())).color(text.help));
        }
        None => {
            ui.label(theme::small(tr("File: (not saved yet)")).color(text.help));
        }
    }
    if app.is_dirty() {
        ui.label(theme::small(tr("Unsaved changes.")).color(text.stale));
    }
    ui.label(
        theme::small(tr(
            "Select a node, member, plate or solid to edit its properties here.",
        ))
        .color(text.help),
    );
}

// ──── Analysis ————————————————————————————————————————————————————————————————————————————————————————————————————————————————————————  /// MIDAS/Abaqus-style analysis job panel. /// /// Presents the solve action, the current [`AnalysisStatus`], a model /// summary, the one solver option the crate really honours (the linear /// backend), a post-solve results summary, and a warnings/errors list. /// /// Shared with the centre workspace's **Analysis** module /// (`ui::workspace::show_analysis_content`), which calls this same function —— /// the body is *mirrored*, never duplicated, so both surfaces read the one /// `Project`.
pub(crate) fn show_analysis_section(app: &mut ViewportApp, ui: &mut egui::Ui) {
    // Snapshot the model-derived data up-front so the immutable borrow of
    // the model ends before any button mutates the project.
    let summary = app.project.model.as_ref().map(ModelSummary::from_model);

    // The Run control is deliberately the first and most prominent element:
    // the primary action must be unmistakable the moment the tab is opened.
    show_run_control(app, ui);
    ui.separator();
    show_job_status(app, ui);
    ui.separator();
    show_model_summary(ui, summary.as_ref(), TextPalette::for_theme(app.dark_mode));
    ui.separator();
    show_solver_options(app, ui);
    ui.separator();
    show_results_summary(app, ui);
    ui.separator();
    show_analysis_diagnostics(app, ui, summary.as_ref());
}

/// Primary, always-visible Run control, placed at the very top of the panel. /// /// The button is never hidden: when the model cannot be solved it stays /// visible but disabled, with an adjacent one-line reason explaining why, so /// the run action can never silently appear absent.  It shares its handler /// ([`ViewportApp::run_solve`]) and its enabled predicate /// ([`ViewportApp::can_run_analysis`]) with the Analysis menu and the ///quick-action Solve button.
/// Primary, always-visible Run control, placed at the very top of the panel.
///
/// The button is never hidden: when the model cannot be solved it stays
/// visible but disabled, with an adjacent one-line reason explaining why, so
/// the run action can never silently appear absent.  It shares its handler
/// ([`ViewportApp::run_solve`]) and its enabled predicate
/// ([`ViewportApp::can_run_analysis`]) with the Analysis menu and the
/// quick-action Solve button.
fn show_run_control(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let colors = TextPalette::for_theme(app.dark_mode);
    let can_run = app.can_run_analysis();
    let status = app.project.analysis_status();
    let label = if status == AnalysisStatus::Stale {
        tr("Re-run Analysis")
    } else {
        tr("Run Analysis")
    };

    let mut text = theme::body(format!("\u{25b6} {label}")).strong();
    if can_run {
        // Accent the primary action with the theme's on-accent foreground so
        // the label stays legible on the accent fill in both themes.
        text = text.color(theme::on_accent(app.dark_mode));
    }
    let mut button = egui::Button::new(text).min_size(egui::vec2(ui.available_width(), 0.0));
    if can_run {
        button = button.fill(theme::accent(app.dark_mode));
    }
    let response = ui.add_enabled(can_run, button);

    let response = if can_run {
        let hint = if status == AnalysisStatus::Stale {
            "Model or solver changed \u{2014} recompute results"
        } else {
            "Run the linear-static FEM solve"
        };
        response.on_hover_text(trs(hint))
    } else {
        let reason = if app.project.model.is_none() {
            "Load a model, or add at least one node, to run the analysis."
        } else {
            "Add at least one node to run the analysis."
        };
        let response = response.on_disabled_hover_text(reason);
        ui.label(theme::small(reason).color(colors.help));
        response
    };

    if response.clicked() {
        app.run_solve();
    }
}
///Current analysis-status badge.
fn show_job_status(app: &ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    let status = app.project.analysis_status();
    ui.horizontal(|ui| {
        ui.label(tr("Status:"));
        let (text_label, color) = match status {
            AnalysisStatus::Current => ("Current \u{2713}", text.ok),
            AnalysisStatus::Stale => ("Stale \u{2014} re-run", text.stale),
            AnalysisStatus::Failed => ("Failed", text.error),
            AnalysisStatus::NeverSolved => ("Not run", text.help),
        };
        ui.label(theme::body(text_label).color(color).strong());
    });
}

///Counts table + a compact validity-warning indicator.
fn show_model_summary(ui: &mut egui::Ui, summary: Option<&ModelSummary>, text: TextPalette) {
    egui::CollapsingHeader::new(tr("Model summary"))
        .default_open(true)
        .show(ui, |ui| {
            let Some(s) = summary else {
                ui.label(egui::RichText::new(tr("No model loaded.")).color(text.help));
                return;
            };
            egui::Grid::new("analysis_model_summary")
                .num_columns(2)
                .striped(true)
                .spacing([12.0, 3.0])
                .show(ui, |ui| {
                    count_row(ui, "Nodes", s.n_nodes);
                    count_row(ui, "Members", s.n_members);
                    count_row(ui, "Total DOF", s.total_dof);
                    count_row(ui, "Free DOF", s.free_dof());
                    count_row(ui, "Supports", s.n_supports);
                    count_row(ui, "Constrained DOF", s.constrained_dof);
                    count_row(ui, "Materials", s.n_materials);
                    count_row(ui, "Nodal loads", s.n_nodal_loads);
                    count_row(ui, "Member loads", s.n_member_loads);
                });
            if !s.warnings.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(trf!(
                        "\u{26a0} {} model warning(s) \u{2014} see below",
                        "⚠ {} 条模型警告 — 见下文",
                        s.warnings.len()
                    ))
                    .color(text.stale),
                );
            }
        });
}

///The one real solver option: the linear backend. Plus reset-to-defaults.
fn show_solver_options(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    egui::CollapsingHeader::new(tr("Solver options"))
        .default_open(true)
        .show(ui, |ui| {
            let current = app.project.solver_backend();
            ui.horizontal(|ui| {
                ui.label(tr("Linear backend:"));
                egui::ComboBox::from_id_salt("solver_backend_combo")
                    .selected_text(trs(current.label()))
                    .show_ui(ui, |ui| {
                        for backend in SolverBackend::ALL {
                            if ui
                                .selectable_label(backend == current, trs(backend.label()))
                                .clicked()
                                && backend != current
                            {
                                app.project.set_solver_backend(backend);
                            }
                        }
                    });
            });
            ui.label(theme::small(solver_hint(current)).color(text.help));
            ui.add_space(2.0);
            let is_default = current == SolverBackend::default();
            if ui
                .add_enabled(!is_default, egui::Button::new(tr("Reset to defaults")))
                .clicked()
            {
                app.project.reset_solver_options();
            }
        });
}

/// Post-solve headline figures. The 3D solver exposes no equilibrium report, ///so none is shown.
fn show_results_summary(app: &ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    egui::CollapsingHeader::new(tr("Results summary"))         .default_open(true)         .show(ui, |ui| {
             let Some(result) = app.analysis_result() else {
                 ui.label(                     egui::RichText::new(tr("(no current result \u{2014} run analysis)"))                         .color(text.stale),                 );
                 return;
             }
;
             let s = ResultsSummary::from_result(result);
             egui::Grid::new("analysis_results_summary")                 .num_columns(2)                 .striped(true)                 .spacing([12.0, 3.0])                 .show(ui, |ui| {
                     count_row(ui, "Nodes", s.n_nodes);
                     count_row(ui, "Members", s.n_members);
                     count_row(ui, "Total DOF", s.total_dof);
                     count_row(ui, "Free DOF", s.free_dof());
                     value_row(ui, &trf!("Max |u| ({})", "最大 |u| ({})", app.display_units().label(Quantity::Length)), fmt(app.display_units().to_display(Quantity::Length, s.max_translation)));
                     value_row(ui, "Max |\u{03b8}| (rad)", fmt(s.max_rotation));
                     let un = app.display_units();
                     value_row(ui, &trf!("Max |R| force ({})", "最大 |R| 力 ({})", un.label(Quantity::Force)), fmt(un.to_display(Quantity::Force, s.max_reaction_force)));
                     value_row(ui, &trf!("Max |R| moment ({})", "最大 |R| 弯矩 ({})", un.label(Quantity::Moment)), fmt(un.to_display(Quantity::Moment, s.max_reaction_moment)));
                 }
);
             if let Some(backend) = app.project.solved_backend() {
                 ui.add_space(2.0);
                 ui.label(trf!("Solver backend: {}", "求解器后端：{}", apus::i18n::trs(backend.label())));
             }
             ui.label(                 theme::small(                     tr("Solver returns displacements, reactions and member end forces; it provides no equilibrium/iteration report."),                 )                 .color(text.help),             );
         }
);
}

/// Aggregated warnings and errors: solver failures plus model-validity ///warnings.  A failed computation is always surfaced, never a silent zero.
fn show_analysis_diagnostics(app: &ViewportApp, ui: &mut egui::Ui, summary: Option<&ModelSummary>) {
    let text = TextPalette::for_theme(app.dark_mode);
    egui::CollapsingHeader::new(tr("Warnings / errors"))
        .default_open(true)
        .show(ui, |ui| {
            let mut any = false;
            if let Some(err) = app.project.last_solve_error() {
                any = true;
                ui.label(
                    egui::RichText::new(trf!("\u{2717} Solve failed: {err}", "✗ 求解失败：{err}"))
                        .color(text.error),
                );
            }
            if let Some(s) = summary {
                for w in &s.warnings {
                    any = true;
                    ui.label(egui::RichText::new(format!("\u{26a0} {w}")).color(text.stale));
                }
            }
            if !any {
                ui.label(egui::RichText::new(tr("No issues.")).color(text.help));
            }
        });
}

///Two-column grid row for an integer count.
fn count_row(ui: &mut egui::Ui, label: &str, value: usize) {
    ui.label(trs(label));
    ui.label(format!("{value}"));
    ui.end_row();
}

///Two-column grid row for a pre-formatted value.
fn value_row(ui: &mut egui::Ui, label: &str, value: String) {
    ui.label(trs(label));
    ui.label(trs(value));
    ui.end_row();
}

///Help text describing the selected backend.
fn solver_hint(backend: SolverBackend) -> &'static str {
    match backend {
        SolverBackend::Auto => {
            "Auto: dense (n \u{2264} 500), skyline LDL\u{1d40} (symmetric SPD), else sparse LU."
        }
        SolverBackend::Dense => "Dense Gaussian elimination. General; best for small systems.",
        SolverBackend::SkylineLdlt => {
            "Skyline LDL\u{1d40}. Symmetric positive-definite systems only."
        }
        SolverBackend::SparseLu => "Sparse LU. General; best for medium/large systems.",
        SolverBackend::Cg => "Conjugate gradient. Symmetric positive-definite systems only.",
        SolverBackend::Iccg => {
            "ICCG (incomplete-Cholesky PCG). Symmetric positive-definite systems only."
        }
    }
}

// ──── Display ————————————————————————————————————————————————————————————————————————————————————————————————————————————————————————————  /// Result selector: which solved load case or load combination the Results /// module displays (the viewport, diagrams and result tables all follow it). /// /// Pure view state —— switching never marks the results stale, because the ///model they were solved from has not changed.
pub(crate) fn show_result_selector(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    theme::section_head(ui, "Displayed result");
    if app.project.analysis_status() != AnalysisStatus::Current {
        ui.label(
            egui::RichText::new(tr("No current results \u{2014} run the analysis."))
                .color(text.help),
        );
        return;
    }

    // Snapshot the labels (no live borrow of `project.analysis` while the
    // handlers below call `&mut project`).
    let (kind, active, cases, combos) = {
        let Some(a) = app.project.analysis.as_ref() else {
            return;
        };
        (
            app.project.active_result_kind(),
            app.project.active_result_id(),
            a.case_labels(),
            a.combination_labels(),
        )
    };
    for (id, name) in &cases {
        let selected = kind == ActiveResult::Case && active == *id;
        if ui
            .selectable_label(selected, trf!("Case: {name}", "工况：{name}"))
            .clicked()
            && !selected
        {
            app.project.set_active_case(*id);
        }
    }
    for (id, name) in &combos {
        let selected = kind == ActiveResult::Combination && active == *id;
        if ui
            .selectable_label(selected, trf!("Combo: {name}", "组合：{name}"))
            .clicked()
            && !selected
        {
            app.project.set_active_combination(*id);
        }
    }
    // P6: vibration modes, buckling modes, response-spectrum cases.
    let dynamic: Vec<(ActiveResult, u32, String)> = app
        .project
        .analysis
        .as_ref()
        .map(|a| {
            let d = &a.dynamics;
            let mut v = Vec::new();
            if let Some(m) = &d.modal {
                for (i, t) in m.period.iter().enumerate() {
                    v.push((
                        ActiveResult::Mode,
                        i as u32,
                        trf!("Mode {}: T = {:.4} s", "振型 {}：T = {:.4} s", i + 1, t),
                    ));
                }
            }
            if let Some(b) = &d.buckling {
                for (i, f) in b.factors.iter().enumerate() {
                    v.push((
                        ActiveResult::Buckling,
                        i as u32,
                        trf!(
                            "Buckling {}: \u{3bb} = {f:.4}",
                            "屈曲 {}：λ = {f:.4}",
                            i + 1
                        ),
                    ));
                }
            }
            for r in &d.spectrum {
                v.push((
                    ActiveResult::Spectrum,
                    r.id,
                    trf!("RS: {}", "反应谱：{}", r.name),
                ));
            }
            // P7: moving-load envelopes, tracer, combination min sides.
            if let Some(mv) = &a.moving {
                for c in &mv.cases {
                    v.push((
                        ActiveResult::MovingMax,
                        c.id,
                        trf!("MV: {} (max)", "移动荷载：{} (最大)", c.name),
                    ));
                    v.push((
                        ActiveResult::MovingMin,
                        c.id,
                        trf!("MV: {} (min)", "移动荷载：{} (最小)", c.name),
                    ));
                }
                if let Some(t) = &mv.tracer {
                    let n = mv.case(t.case).map(|c| c.name.clone()).unwrap_or_default();
                    v.push((
                        ActiveResult::Tracer,
                        t.case,
                        trf!("Tracer: {n}", "追踪器：{n}"),
                    ));
                }
            }
            // P8: construction-stage ends and the final CS cases.
            if let Some(st) = &a.stages {
                for i in st.stage_last_steps() {
                    if let Some(l) = st.step_label(i) {
                        v.push((
                            ActiveResult::Stage,
                            i as u32,
                            trf!("CS: {l}", "施工阶段：{l}"),
                        ));
                    }
                }
                for (k, (n, _)) in st.cs_cases.iter().enumerate() {
                    v.push((ActiveResult::CsCase, k as u32, n.clone()));
                }
            }
            // P10: geometric nonlinear cable cases.
            if let Some(cr) = &a.cable {
                for c in &cr.nonlinear {
                    v.push((
                        ActiveResult::Nonlinear,
                        c.case,
                        trf!("NL: {}", "非线性：{}", c.name),
                    ));
                }
            }
            for c in &a.combinations {
                if c.min.is_some() {
                    v.push((
                        ActiveResult::CombinationMin,
                        c.combination.0,
                        trf!("Combo min: {}", "组合最小值：{}", c.name),
                    ));
                }
            }
            v
        })
        .unwrap_or_default();
    if !dynamic.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("nx_p6_result_list")
            .max_height(160.0)
            .show(ui, |ui| {
                for (k, id, label) in &dynamic {
                    let selected = kind == *k && active.0 == *id;
                    if ui.selectable_label(selected, trs(label.as_str())).clicked() && !selected {
                        app.project.set_active_dynamic(*k, *id);
                        if matches!(*k, ActiveResult::Mode | ActiveResult::Buckling) {
                            app.display.mode = apus::display::ResultViewMode::Deformed;
                        }
                    }
                }
            });
        if matches!(kind, ActiveResult::Mode | ActiveResult::Buckling) {
            ui.checkbox(&mut app.display.animate_modes, tr("Animate mode shape"));
        }
    }
    // B3b: construction-stage warnings (e.g. linear constraints
    // ignored in stages) surface next to the result list.
    if let Some(a) = &app.project.analysis
        && let Some(st) = &a.stages
    {
        for w in &st.warnings {
            ui.label(egui::RichText::new(w).color(text.help).small());
        }
    }
    if let Some(label) = app.project.active_result_label() {
        ui.label(
            egui::RichText::new(trf!("Showing {label}", "显示 {label}"))
                .color(text.help)
                .small(),
        );
    }
    ui.separator();
}
/// Display settings (U4b layer 2; the single home of the Display
/// registry entry).  Display Option (view preferences) stays in
/// Preferences \u{203a} View and is linked from here, not duplicated.
fn show_display_section(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    {
        // U4c2: with several viewports, the result selector and
        // display controls apply to the active viewport (accent
        // frame); each viewport keeps its own result for
        // comparison.  Linkage toggles mirror View Options.
        if app.total_view_count() > 1 {
            // P3a: the active viewport may be a floating window.
            let pos = app
                .all_view_indices()
                .iter()
                .position(|&i| i == app.active_view)
                .unwrap_or(0)
                + 1;
            ui.label(super::theme::small(trf!(
                "Viewport {}/{} (active): result and display apply here; click another viewport to edit it.",
                "视口 {}/{}（活动）：结果与显示作用于此视口；点击其他视口切换编辑。",
                pos,
                app.total_view_count()
            )));
            let mut cam = app.view_prefs.camera_link;
            if ui.checkbox(&mut cam, tr("Link viewport cameras")).changed() {
                app.view_prefs.camera_link = cam;
                app.persist_settings();
            }
            let mut leg = app.view_prefs.legend_link;
            if ui
                .checkbox(&mut leg, tr("Link legend ranges across viewports"))
                .changed()
            {
                app.view_prefs.legend_link = leg;
                app.legend_link_key = 0;
                app.persist_settings();
            }
            ui.separator();
        }
        show_result_selector(app, ui);
        ui.label(tr("Result view mode:"));
        ui.horizontal_wrapped(|ui| {
            for mode in ResultViewMode::ALL {
                let selected = app.display.mode == mode;
                if ui
                    .add(egui::Button::selectable(selected, trs(mode.label())))
                    .clicked()
                {
                    app.display.mode = mode;
                }
            }
        });
        let result_available = app.analysis_result().is_some();
        if app.display.mode.requires_result() && !result_available {
            ui.label(
                egui::RichText::new(tr("(no current result \u{2014} solve first)"))
                    .color(text.stale),
            );
        }
        ui.separator();
        if app.display.mode == ResultViewMode::Deformed {
            ui.checkbox(&mut app.display.show_undeformed, tr("Undeformed reference"));
            ui.add(
                egui::Slider::new(&mut app.display.deformation_scale, 0.0..=2000.0)
                    .text(tr("Deform scale"))
                    .logarithmic(true),
            );
            ui.label(trf!(
                "Scale: {:.1}x actual displacement",
                "放大：{:.1} 倍实际位移",
                app.display.deformation_scale
            ));
            if ui.button(tr("Reset scale")).clicked() {
                app.display.deformation_scale = 100.0;
            }
            ui.separator();
        }
        ui.checkbox(
            &mut app.display.show_local_axes,
            tr("Local axes (selected)"),
        );
        ui.checkbox(&mut app.display.show_grid, tr("Ground grid"));
        ui.checkbox(&mut app.display.show_node_labels, tr("Node labels"));
        ui.checkbox(&mut app.display.show_element_labels, tr("Element labels"));
        // V1a Shrink (Inspector Display group is its single home;
        // the Ribbon / palette command toggles the same flag).
        ui.checkbox(&mut app.display.shrink, tr("Shrink"));
        ui.add_enabled_ui(app.display.shrink, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Slider::new(
                        &mut app.display.shrink_coeff,
                        apus::display::SHRINK_RANGE.0..=apus::display::SHRINK_RANGE.1,
                    )
                    .text(trf!("Shrink coefficient", "收缩系数")),
                );
                if ui
                    .add_enabled(
                        app.display.shrink_coeff != apus::display::DEFAULT_SHRINK,
                        egui::Button::new(tr("Reset")),
                    )
                    .clicked()
                {
                    app.display.shrink_coeff = apus::display::DEFAULT_SHRINK;
                }
            });
        });
        // V1b Transparency: three global category alphas (Inspector
        // Display group is the single home, no dialog).  1.0 keeps the
        // unchanged opaque render path.  V2a adds per-structure-group
        // member alpha below (global x group, multi-group min) and
        // per-group hide/show; plates / solids stay global (structure
        // groups contain members only, partial).
        ui.label(theme::body(tr("Transparency")).strong());
        let range = apus::display::ALPHA_RANGE.0..=apus::display::ALPHA_RANGE.1;
        let mut alpha_settled = false;
        for (val, label) in [
            (
                &mut app.display.member_alpha,
                trf!("Member alpha", "构件透明度"),
            ),
            (
                &mut app.display.plate_alpha,
                trf!("Plate alpha", "板透明度"),
            ),
            (
                &mut app.display.solid_alpha,
                trf!("Solid alpha", "实体透明度"),
            ),
        ] {
            let r = ui.add(egui::Slider::new(val, range.clone()).text(label));
            alpha_settled |= r.drag_stopped() || r.lost_focus();
        }
        // V2a per-group member alpha + hide/show (members only).
        let groups: Vec<(String, usize)> = app
            .project
            .model
            .as_ref()
            .map(|m| {
                m.construction()
                    .structure_groups
                    .iter()
                    .map(|g| (g.name.clone(), g.ids.len()))
                    .collect()
            })
            .unwrap_or_default();
        if !groups.is_empty() {
            ui.label(theme::small(trf!(
                "Structure-group member alpha (x global member alpha; a member in several groups takes the smallest; plates / solids stay global):",
                "结构组构件透明度（与全局构件透明度相乘；多组构件取最小；板/实体仍为全局）："
            )));
            let mut hide_group: Option<String> = None;
            let mut show_group: Option<String> = None;
            for (name, count) in &groups {
                ui.horizontal_wrapped(|ui| {
                    let mut a = app.display.group_alpha(name);
                    let r = ui.add(
                        egui::Slider::new(&mut a, range.clone())
                            .text(trf!("{} ({} members)", "{}（{} 个构件）", name, count)),
                    );
                    if r.changed() {
                        app.display.set_group_alpha(name, a);
                    }
                    alpha_settled |= r.drag_stopped() || r.lost_focus();
                    if ui
                        .small_button(trf!("Hide group", "隐藏组"))
                        .on_hover_text(trf!(
                            "Hide every member of this structure group (view only; plates / solids unaffected)",
                            "隐藏该结构组全部构件（仅视图；板/实体不受影响）"
                        ))
                        .clicked()
                    {
                        hide_group = Some(name.clone());
                    }
                    if ui
                        .small_button(trf!("Show group", "显示组"))
                        .on_hover_text(trf!(
                            "Unhide every member of this structure group",
                            "取消隐藏该结构组全部构件"
                        ))
                        .clicked()
                    {
                        show_group = Some(name.clone());
                    }
                });
            }
            if let Some(name) = hide_group {
                app.hide_structure_group(&name);
            }
            if let Some(name) = show_group {
                app.show_structure_group(&name);
            }
            ui.label(theme::small(trf!(
                "Group alpha is stored per viewport by group name in the settings layout (not in the project file), so a same-named group in another project inherits it. Transparent members stay pickable; use Hide group to make members disappear.",
                "组透明度按组名存于 settings 布局（每视口，不随项目文件），其他项目同名组会继承。透明构件仍可拾取；要消失请用“隐藏组”。"
            )));
        }
        // Orphan group alphas (group deleted / another project):
        // resolution ignores them; clearing is explicit, never silent.
        let orphans: Vec<String> = app
            .display
            .group_alphas
            .keys()
            .filter(|n| !groups.iter().any(|(g, _)| g == *n))
            .cloned()
            .collect();
        if !orphans.is_empty() {
            ui.label(theme::small(trf!(
                "{} stored group alpha(s) name groups not in this model ({}); they have no effect here.",
                "{} 个已存组透明度对应的组不在本模型中（{}），在此无作用。",
                orphans.len(),
                orphans.join(", ")
            )));
            if ui
                .small_button(trf!("Clear orphan group alphas", "清除孤儿组透明度"))
                .clicked()
            {
                let existing: Vec<&str> = groups.iter().map(|(g, _)| g.as_str()).collect();
                app.display.prune_group_alphas(existing);
                alpha_settled = true;
            }
        }
        if ui
            .add_enabled(
                app.display.any_transparent(),
                egui::Button::new(tr("Reset")),
            )
            .clicked()
        {
            app.display.reset_alphas();
            alpha_settled = true;
        }
        if alpha_settled {
            // V2a: single-viewport alpha persists too (the layout
            // key is always written now).
            app.persist_settings();
        }
        ui.separator();
        ui.label(theme::body(tr("Plate display")).strong());
        ui.checkbox(&mut app.plate_display.show, tr("Show plates"));
        {
            let mut on = app.plate_display.contour.is_some();
            if ui.checkbox(&mut on, tr("Plate contour")).changed() {
                app.plate_display.contour = on.then_some(structural_analysis::ShellComponent::Mx);
            }
        }
        ui.checkbox(&mut app.plate_display.free_edges, tr("Plate free edges"));
        ui.label(theme::body(tr("Solid display")).strong());
        ui.checkbox(&mut app.solid_display.show, tr("Show solids"));
        {
            let mut on = app.solid_display.contour.is_some();
            if ui.checkbox(&mut on, tr("Solid contour")).changed() {
                app.solid_display.contour =
                    on.then_some(structural_analysis::SolidComponent::VonMises);
            }
        }
        ui.checkbox(&mut app.solid_display.free_faces, tr("Solid free faces"));
        ui.separator();
        ui.label(theme::body(tr("Internal-force diagrams")).strong());
        ui.checkbox(&mut app.display.show_diagrams, tr("Show diagrams"));
        ui.add_enabled_ui(app.display.show_diagrams, |ui| {
            ui.checkbox(&mut app.display.diagram_moment, tr("Moment (M)"));
            ui.checkbox(&mut app.display.diagram_shear, tr("Shear (V)"));
            ui.checkbox(&mut app.display.diagram_axial, tr("Axial (N)"));
            ui.checkbox(&mut app.display.diagram_all_members, tr("All members"));
            ui.add(egui::Slider::new(&mut app.display.diagram_scale, 0.1..=5.0).text(tr("Scale")));
        });
        ui.separator();
        if ui.button(tr("Display Option…")).clicked() {
            app.open_preferences(super::preferences::PrefSection::View);
        }
    }
}

// ──── Layer 1: selected object (U4b) ────

fn show_multi_selection(app: &mut ViewportApp, ui: &mut egui::Ui, set: &SelectionSet) {
    let text = TextPalette::for_theme(app.dark_mode);
    ui.strong(trf!("{} entities selected", "已选择 {} 个对象", set.len()));
    ui.label(trf!(
        "{} node(s), {} member(s), {} plate(s)",
        "{} 个节点，{} 个构件，{} 个板单元",
        set.node_count(),
        set.member_count(),
        set.plate_count()
    ));
    if set.solid_count() > 0 {
        ui.label(trf!("{} solid(s)", "{} 个实体单元", set.solid_count()));
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr("Delete"))
            .on_hover_text(tr("Delete the whole selection (single undo step)"))
            .clicked()
        {
            app.delete_selection();
        }
        if ui
            .button(tr("Hide"))
            .on_hover_text(tr("Hide the whole selection (view only)"))
            .clicked()
        {
            app.hide_selected();
        }
    });
    ui.separator();
    // Batch-edit round: common properties of the selection (one undo step).
    let locked = app.edit_locked();
    if locked {
        super::jobs::lock_banner(ui);
    }
    super::jobs::locked_scope(ui, locked, |ui| {
        super::nx::batch::show_multi_panel(app, ui, set)
    });
    ui.separator();
    if set.plate_count() > 0 {
        let ids: Vec<u32> = set.plates().iter().map(|p| p.0).collect();
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Plate thickness / type…")).clicked() {
                app.open_plate_props_for(&ids);
            }
            if ui.button(tr("Pressure loads…")).clicked() {
                app.open_plate_pressure_for(&ids);
            }
        });
    }

    // A short, deterministic preview of what is selected.
    let preview: Vec<String> = set
        .iter()
        .take(8)
        .map(|s| match s {
            SelectionState::Node(id) => format!("N{}", id.0),
            SelectionState::Member(id) => format!("M{}", id.0),
            SelectionState::Plate(id) => format!("P{}", id.0),
            SelectionState::Solid(id) => format!("S{}", id.0),
            SelectionState::None => String::new(),
        })
        .collect();
    if !preview.is_empty() {
        let more = set.len().saturating_sub(preview.len());
        let suffix = if more > 0 {
            trf!(" \u{2026} (+{more})", " …（另 {more} 个）")
        } else {
            String::new()
        };
        ui.label(theme::small(format!("{}{}", preview.join(", "), suffix)).color(text.help));
    }
}
fn show_node_object(app: &mut ViewportApp, ui: &mut egui::Ui, id: apus::edit_model::NodeId) {
    ui.strong(trf!("Node N{}", "节点 N{}", id.0));
    let mut changed = false;
    let mut new_coords = (0.0, 0.0, 0.0);
    if let Some(model) = app.project.model.as_ref()
        && let Some(node) = model.node(id)
    {
        let st = *model.settings();
        let d0 = st.coord_to_display([node.x, node.y, node.z]);
        let mut d = d0;
        ui.label(theme::small(format!(
            "{} ({})",
            st.coord_mode.label(),
            st.units.label(Quantity::Length)
        )));
        // U2: selected-node coordinates use the same single
        // `x, y, z` field as node creation (display coordinates;
        // UCS/unit conversion unchanged).
        super::coord::vec3_field(ui, ("inspector-node-coord", id.0), &mut d);
        if d != d0 {
            changed = true;
            let g = st.coord_from_display(d);
            new_coords = (g[0], g[1], g[2]);
        }
    }
    if changed && let Some(model) = app.project.model.as_ref() {
        let mut candidate = model.clone();
        match candidate.update_node(id, new_coords.0, new_coords.1, new_coords.2) {
            Ok(()) => {
                if candidate.revision() != model.revision() {
                    app.commit_edit(candidate, trf!("Edit node N{}", "编辑节点 N{}", id.0));
                }
            }
            Err(e) => app
                .messages
                .push(apus::app_state::AppMessage::error(e.message())),
        }
    }
    if let Some(s) = &app.scene
        && let Some(idx) = s.node_index(id)
    {
        if let Some(&p) = s.node_positions.get(idx) {
            let st = app.display_settings();
            let d = st.coord_to_display(p);
            ui.label(trf!(
                "Position ({}): ({}, {}, {}) {}",
                "位置 ({})：({}, {}, {}) {}",
                apus::i18n::trs(st.coord_mode.label()),
                fmt_num(d[0]),
                fmt_num(d[1]),
                fmt_num(d[2]),
                st.units.label(Quantity::Length)
            ));
        }
        if let Some(r) = app.analysis_result() {
            let un = app.display_units();
            let disp = Dof3D::ALL.map(|d| r.displacement(idx, d).unwrap_or(0.0));
            let reac = Dof3D::ALL.map(|d| r.reaction(idx, d).unwrap_or(0.0));
            let l = |v: f64| fmt(un.to_display(Quantity::Length, v));
            let fo = |v: f64| fmt(un.to_display(Quantity::Force, v));
            let mo = |v: f64| fmt(un.to_display(Quantity::Moment, v));
            ui.label(tr("Displacement (GCS):"));
            ui.label(format!(
                "  u = ({}, {}, {}) {}",
                l(disp[0]),
                l(disp[1]),
                l(disp[2]),
                un.label(Quantity::Length)
            ));
            ui.label(format!(
                "  \u{03b8} = ({}, {}, {}) rad",
                fmt(disp[3]),
                fmt(disp[4]),
                fmt(disp[5])
            ));
            ui.label(tr("Reaction:"));
            ui.label(format!(
                "  R = ({}, {}, {}) {}",
                fo(reac[0]),
                fo(reac[1]),
                fo(reac[2]),
                un.label(Quantity::Force)
            ));
            ui.label(format!(
                "  M = ({}, {}, {}) {}",
                mo(reac[3]),
                mo(reac[4]),
                mo(reac[5]),
                un.label(Quantity::Moment)
            ));
        }
    }

    // ──── Support editing ————
    ui.separator();
    ui.label(tr("Support:"));
    let mut support_changed = false;
    let mut new_spec = SupportSpec::free();
    let mut has_support = false;
    let mut clear_clicked = false;
    if let Some(model) = app.project.model.as_ref()
        && let Some(spec) = model.support(id)
    {
        new_spec = *spec;
        has_support = true;
    }
    ui.label(trf!(
        "Current: {}",
        "当前：{}",
        if has_support {
            apus::i18n::trs(new_spec.label())
        } else {
            "Free (no support)"
        }
    ));
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Fixed")).clicked() {
            new_spec = SupportSpec::fixed();
            support_changed = true;
        }
        if ui.button(tr("Pinned")).clicked() {
            new_spec = SupportSpec::pinned();
            support_changed = true;
        }
        if ui.button(tr("Custom")).clicked() {
            if !has_support {
                new_spec = SupportSpec::free();
            }
            support_changed = true;
        }
        if has_support && ui.button(tr("Clear")).clicked() {
            clear_clicked = true;
        }
    });
    if has_support || support_changed {
        ui.label(tr("DOFs (checked = constrained to 0):"));
        let mut dof_changed = false;
        for dof in Dof3D::ALL {
            let mut constrained = new_spec.dof(dof).is_some();
            if ui.checkbox(&mut constrained, trs(dof.name())).changed() {
                new_spec.set_dof(dof, if constrained { Some(0.0) } else { None });
                dof_changed = true;
            }
        }
        if dof_changed {
            support_changed = true;
        }
    }
    if clear_clicked {
        if let Some(model) = app.project.model.as_ref() {
            let mut candidate = model.clone();
            match candidate.clear_support(id) {
                Ok(()) => {
                    if candidate.revision() != model.revision() {
                        app.commit_edit(candidate, trf!("Clear support N{}", "清除支承 N{}", id.0));
                        app.messages.push(apus::app_state::AppMessage::info(trf!(
                            "Cleared support at node N{}",
                            "已清除节点 N{} 的支承",
                            id.0
                        )));
                    }
                }
                Err(e) => app
                    .messages
                    .push(apus::app_state::AppMessage::error(e.message())),
            }
        }
    } else if support_changed && let Some(model) = app.project.model.as_ref() {
        let mut candidate = model.clone();
        match candidate.set_support(id, new_spec) {
            Ok(()) => {
                if candidate.revision() != model.revision() {
                    app.commit_edit(candidate, trf!("Support N{}", "支承 N{}", id.0));
                }
            }
            Err(e) => app
                .messages
                .push(apus::app_state::AppMessage::error(e.message())),
        }
    }
    // Local axes: summary + deep link (full editor is the
    // Boundary dialog; partial per U4b scope).
    ui.collapsing(tr("Local axes"), |ui| {
        let axes = app.project.model.as_ref().and_then(|m| {
            m.boundary()
                .node_axes
                .iter()
                .find(|a| a.node == id.0)
                .cloned()
        });
        match axes {
            Some(a) => {
                ui.label(trf!(
                    "Angles (deg): {}, {}, {}",
                    "转角（度）：{}, {}, {}",
                    fmt_num(a.angles_deg[0]),
                    fmt_num(a.angles_deg[1]),
                    fmt_num(a.angles_deg[2])
                ));
            }
            None => {
                ui.label(tr("Global axes (no local axis definition)."));
            }
        }
        if ui.button(tr("Node Local Axis…")).clicked() {
            app.open_boundary_tool(super::nx::p4::BoundaryTool::NodeAxes);
        }
    });
    ui.collapsing(tr("Loads"), |ui| show_node_loads(app, ui, id));
    if ui.button(tr("Delete node")).clicked()
        && let Some(model) = app.project.model.as_ref()
    {
        let mut candidate = model.clone();
        match candidate.delete_node(id) {
            Ok(()) => {
                if candidate.revision() != model.revision() {
                    app.commit_edit(candidate, trf!("Delete node N{}", "删除节点 N{}", id.0));
                    app.clear_selection();
                    app.messages.push(apus::app_state::AppMessage::info(trf!(
                        "Deleted node N{}",
                        "已删除节点 N{}",
                        id.0
                    )));
                }
            }
            Err(e) => app
                .messages
                .push(apus::app_state::AppMessage::error(e.message())),
        }
    }
}

/// 	rue when every rotational DOF of a member is released (a pin at both ///ends: no moment, no bending stiffness anywhere).
fn all_released(releases: &[EndFixity; 6]) -> bool {
    releases.iter().all(|r| r.is_pin())
}
fn show_member_object(app: &mut ViewportApp, ui: &mut egui::Ui, id: apus::edit_model::MemberId) {
    ui.strong(trf!("Member M{}", "构件 M{}", id.0));
    let units = app.display_units();
    if let Some(s) = &app.scene
        && let Some(idx) = s.member_index(id)
    {
        if let Some(&(ni, nj)) = s.member_nodes.get(idx) {
            ui.label(trf!(
                "Nodes: N{} \u{2192} N{}",
                "节点：N{} → N{}",
                s.node_ids[ni].0,
                s.node_ids[nj].0
            ));
        }
        if let Some(len) = s.member_length(idx) {
            ui.label(trf!(
                "Length: {} {}",
                "长度：{} {}",
                fmt_num(units.to_display(Quantity::Length, len)),
                units.label(Quantity::Length)
            ));
        }
    }
    app.sync_member_edit_buffer(id);
    if app.member_edit.conflict {
        ui.label(
            theme::small(tr(
                "\u{26a0} This member changed elsewhere (table / AI / undo) while you were editing. Apply is blocked \u{2014} Reset reloads the current values; your staged edits are kept until then.",
            ))
            .color(TextPalette::for_theme(app.dark_mode).stale),
        );
    }

    // ──── Assignment (primary; U4b) ————
    show_member_assignment(app, ui, id);

    // ──── Custom values (staged; detaches library links) ————
    ui.collapsing(tr("Custom values (E / G / A / Iy / Iz / J)"), |ui| {
        ui.label(
            theme::small(tr(
                "Numeric values are staged and applied with Apply Changes below. Applying custom values detaches the section / material library links above.",
            ))
            .color(TextPalette::for_theme(app.dark_mode).help),
        );
        egui::Grid::new("member_section_grid")
            .num_columns(2)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                ui.label("E:");
                ui.add(
                    unit_drag(&mut app.member_edit.e, units, Quantity::Stress)
                        .speed(1e8)
                        .range(1.0..=1e12),
                );
                ui.end_row();
                ui.label("G:");
                ui.add(
                    unit_drag(&mut app.member_edit.g, units, Quantity::Stress)
                        .speed(1e8)
                        .range(1.0..=1e12),
                );
                ui.end_row();
                ui.label("A:");
                ui.add(
                    unit_drag(&mut app.member_edit.area, units, Quantity::Area)
                        .speed(1e-5)
                        .range(1e-12..=1.0),
                );
                ui.end_row();
                ui.label(tr("Iy:"));
                ui.add(
                    unit_drag(&mut app.member_edit.iy, units, Quantity::Inertia)
                        .speed(1e-8)
                        .range(1e-15..=1.0),
                );
                ui.end_row();
                ui.label(tr("Iz:"));
                ui.add(
                    unit_drag(&mut app.member_edit.iz, units, Quantity::Inertia)
                        .speed(1e-8)
                        .range(1e-15..=1.0),
                );
                ui.end_row();
                ui.label("J:");
                ui.add(
                    unit_drag(&mut app.member_edit.j, units, Quantity::Inertia)
                        .speed(1e-8)
                        .range(1e-15..=1.0),
                );
                ui.end_row();
            });
    });

    //  ──── End releases (pins) ————————————————————————————————————————————————————————————————————————————————————————
    // MIDAS-style member end release: a released rotation transmits no moment.  The freed rotation is only restrained by the joint's other members (or a support), so releasing both ends of a lone member is a mechanism ——the label warns about exactly that.
    ui.collapsing(tr("End Releases"), |ui| {
        let current = app
            .project
            .model
            .as_ref()
            .and_then(|m| m.member_releases(id))
            .unwrap_or([EndFixity::Rigid; 6]);
        let mut releases = current;
        // B3a three-state editor: Rigid / Pin / Spring(k N·m/rad).
        let changed = super::nx::p4::fixity_editor(ui, &mut releases, "inspector_er");
        let label = EditModel::release_label(releases);
        ui.label(trs(match label {
            None => theme::small(tr("Rigid connection at both ends."))
                .color(TextPalette::for_theme(app.dark_mode).help),
            Some(l) => theme::small(trf!(
                "{l} \u{2014} pin ends transfer no moment; spring ends transfer moment through the spring.",
                "{l} — 铰接端不传递弯矩；弹簧端通过弹簧传递弯矩。"
            )),
        }));
        if all_released(&releases) {
            ui.label(
                theme::small(tr(
                    "\u{26a0} Both ends released: the member gives no bending stiffness at all.",
                ))
                .color(TextPalette::for_theme(app.dark_mode).stale),
            );
        }
        if changed && releases != current && let Some(model) = app.project.model.as_ref() {
            let mut candidate = model.clone();
            match candidate.set_member_releases(id, releases) {
                Ok(()) => {
                    if candidate.revision() != model.revision() {
                        app.commit_edit(candidate, trf!("Releases M{}", "释放 M{}", id.0));
                    }
                }
                Err(e) => app
                    .messages
                    .push(apus::app_state::AppMessage::error(e.message())),
            }
        }
    });

    // ──── Reference vector editing ————
    ui.collapsing(tr("Reference Vector"), |ui| {
        // U2: same-unit direction triple in one `x, y, z` field.
        let mut v = [
            app.member_edit.ref_x,
            app.member_edit.ref_y,
            app.member_edit.ref_z,
        ];
        if super::coord::vec3_field(ui, ("member-ref-vector", id.0), &mut v) {
            app.member_edit.ref_x = v[0];
            app.member_edit.ref_y = v[1];
            app.member_edit.ref_z = v[2];
        }
    });
    // Eccentricity / end offsets: summary + deep link (partial).
    ui.collapsing(tr("Eccentricity (end offsets)"), |ui| {
        let offset = app.project.model.as_ref().and_then(|m| {
            m.boundary()
                .end_offsets
                .iter()
                .find(|o| o.member == id.0)
                .cloned()
        });
        match offset {
            Some(o) => {
                ui.label(trf!(
                    "i-end: ({}, {}, {})",
                    "i 端：({}, {}, {})",
                    fmt_num(o.i[0]),
                    fmt_num(o.i[1]),
                    fmt_num(o.i[2])
                ));
                ui.label(trf!(
                    "j-end: ({}, {}, {})",
                    "j 端：({}, {}, {})",
                    fmt_num(o.j[0]),
                    fmt_num(o.j[1]),
                    fmt_num(o.j[2])
                ));
            }
            None => {
                ui.label(tr("No end offset (centroidal connection)."));
            }
        }
        if ui.button(tr("Beam End Offsets…")).clicked() {
            app.open_boundary_tool(super::nx::p4::BoundaryTool::EndOffset);
        }
    });
    ui.collapsing(tr("Loads"), |ui| show_member_loads(app, ui, id));
    show_member_results(app, ui, id);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !app.member_edit.conflict,
                egui::Button::new(tr("Apply Changes")),
            )
            .clicked()
        {
            app.apply_member_edit(id);
        }
        if ui.button(tr("Reset")).clicked() {
            app.reset_member_edit(id);
        }
        if app.member_edit_dirty() && !app.member_edit.conflict {
            ui.label(theme::small(tr("Staged edits not applied yet.")));
        }
    });
    if ui.button(tr("Delete member")).clicked()
        && let Some(model) = app.project.model.as_ref()
    {
        let mut candidate = model.clone();
        match candidate.delete_member(id) {
            Ok(()) => {
                if candidate.revision() != model.revision() {
                    app.commit_edit(candidate, trf!("Delete member M{}", "删除构件 M{}", id.0));
                    app.clear_selection();
                    app.messages.push(apus::app_state::AppMessage::info(trf!(
                        "Deleted member M{}",
                        "已删除构件 M{}",
                        id.0
                    )));
                }
            }
            Err(e) => app
                .messages
                .push(apus::app_state::AppMessage::error(e.message())),
        }
    }
}

// ──── Selection: loads (Load module) ————————————————————————————————————————————————————————————————————————————
impl ViewportApp {
    ///Add a new load case (undoable engineering edit) and view it.
    pub(crate) fn add_load_case(&mut self, name: &str) -> Result<LoadCaseId, String> {
        let Some(model) = self.project.model.as_ref() else {
            return Err("No model loaded".into());
        };
        let mut candidate = model.clone();
        match candidate.add_load_case(name) {
            Ok(id) => {
                self.commit_edit(
                    candidate,
                    trf!("Add load case {name}", "添加荷载工况 {name}"),
                );
                Ok(id)
            }
            Err(e) => Err(e.message()),
        }
    }

    ///Delete a load case and its loads (undoable engineering edit).
    pub(crate) fn delete_load_case(&mut self, id: LoadCaseId) -> Result<(), String> {
        let Some(model) = self.project.model.as_ref() else {
            return Err("No model loaded".into());
        };
        let name = model
            .load_case(id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| format!("#{}", id.0));
        let mut candidate = model.clone();
        match candidate.delete_load_case(id) {
            Ok(()) => {
                self.commit_edit(
                    candidate,
                    trf!("Delete load case {name}", "删除荷载工况 {name}"),
                );
                Ok(())
            }
            Err(e) => Err(e.message()),
        }
    }

    ///Toggle a load case's self-weight option (undoable engineering edit).
    pub(crate) fn set_case_self_weight(&mut self, id: LoadCaseId, on: bool) -> Result<(), String> {
        let Some(model) = self.project.model.as_ref() else {
            return Err("No model loaded".into());
        };
        let mut candidate = model.clone();
        match candidate.set_case_self_weight(id, on) {
            Ok(()) => {
                if candidate.revision() == model.revision() {
                    return Ok(());
                }
                self.commit_edit(candidate, "Toggle self weight");
                Ok(())
            }
            Err(e) => Err(e.message()),
        }
    }

    ///Set a load case's self-weight factor + direction (L1, undoable).
    pub(crate) fn set_case_self_weight_params(
        &mut self,
        id: LoadCaseId,
        factor: f64,
        dir: [f64; 3],
    ) -> Result<(), String> {
        let Some(model) = self.project.model.as_ref() else {
            return Err("No model loaded".into());
        };
        let mut candidate = model.clone();
        match candidate.set_case_self_weight_params(id, factor, dir) {
            Ok(()) => {
                if candidate.revision() == model.revision() {
                    return Ok(());
                }
                self.commit_edit(candidate, "Self weight factor / direction");
                Ok(())
            }
            Err(e) => Err(e.message()),
        }
    }

    ///Toggle a load case's CSa External Type pretension mark (undoable).
    pub(crate) fn set_case_external_pretension(
        &mut self,
        id: LoadCaseId,
        on: bool,
    ) -> Result<(), String> {
        let Some(model) = self.project.model.as_ref() else {
            return Err("No model loaded".into());
        };
        let mut candidate = model.clone();
        match candidate.set_case_external_pretension(id, on) {
            Ok(()) => {
                if candidate.revision() == model.revision() {
                    return Ok(());
                }
                self.commit_edit(candidate, "Toggle External Type pretension");
                Ok(())
            }
            Err(e) => Err(e.message()),
        }
    }

    ///Add a load combination (undoable engineering edit).
    pub(crate) fn add_load_combination(&mut self, name: &str) -> Result<LoadCaseId, String> {
        let Some(model) = self.project.model.as_ref() else {
            return Err("No model loaded".into());
        };
        let mut candidate = model.clone();
        match candidate.add_load_combination(name) {
            Ok(id) => {
                self.commit_edit(
                    candidate,
                    trf!("Add load combination {name}", "添加荷载组合 {name}"),
                );
                Ok(id)
            }
            Err(e) => Err(e.message()),
        }
    }

    ///Delete a load combination (undoable engineering edit).
    pub(crate) fn delete_load_combination(&mut self, id: LoadCaseId) -> Result<(), String> {
        let Some(model) = self.project.model.as_ref() else {
            return Err("No model loaded".into());
        };
        // X4a: design selections keep the deleted id as an invalid
        // marker (pruning could flip "empty = all"); report how
        // many design entries now dangle.
        let design_refs = model.loads().design_combo_ref_count(id.0);
        let mut candidate = model.clone();
        match candidate.delete_load_combination(id) {
            Ok(()) => {
                self.commit_edit(candidate, "Delete load combination");
                if design_refs > 0 {
                    self.messages
                        .push(apus::app_state::AppMessage::warning(trf!(
                            "Deleted combination is still referenced by {} design selection(s); those designs will refuse to run until the selection is cleared or the combination restored",
                            "已删除的组合仍被 {} 处设计选择引用；清除该选择或恢复该组合之前，相关设计将拒绝运行",
                            design_refs
                        )));
                }
                Ok(())
            }
            Err(e) => Err(e.message()),
        }
    }

    ///Apply the staged combination terms (and optional rename).
    pub(crate) fn apply_combination_terms(
        &mut self,
        id: LoadCaseId,
        name: Option<String>,
        terms: Vec<ComboTerm>,
    ) -> Result<(), String> {
        let Some(model) = self.project.model.as_ref() else {
            return Err("No model loaded".into());
        };
        let mut candidate = model.clone();
        if let Some(name) = name {
            candidate
                .rename_load_combination(id, &name)
                .map_err(|e| e.message())?;
        }
        candidate
            .set_combination_terms(id, terms)
            .map_err(|e| e.message())?;
        if candidate.revision() == model.revision() {
            return Ok(());
        }
        self.commit_edit(candidate, "Edit load combination");
        Ok(())
    }
}

/// Load-case manager + load-combination editor (Load module). /// /// The active case drives every load editor in this panel (and the load /// symbols drawn in the viewport); combinations are staged in a buffer and /// applied explicitly, so an abandoned edit never silently changes results. /// /// All model reads are snapshotted into owned values first: the immediate- /// mode body below needs `&mut ViewportApp` for its handlers, so no borrow of ///`project.model` may stay live across them.
fn show_load_cases(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);

    // ── Snapshot ──
    let Some(model) = app.project.model.as_ref() else {
        theme::section_head(ui, "Load cases");
        ui.label(egui::RichText::new(tr("No model loaded.")).color(text.help));
        return;
    };
    let active = model.active_case();
    let cases: Vec<(LoadCaseId, String, bool, f64, [f64; 3], bool)> = model
        .load_cases()
        .iter()
        .map(|c| {
            (
                c.id,
                c.name.clone(),
                c.self_weight,
                c.self_weight_factor,
                c.self_weight_dir,
                model.loads().cs_ps.is_external_case(c.id.0),
            )
        })
        .collect();
    let case_names: Vec<(LoadCaseId, String)> = model
        .load_cases()
        .iter()
        .map(|c| (c.id, c.name.clone()))
        .collect();
    let combos: Vec<(LoadCaseId, String, String)> = model
        .combinations()
        .iter()
        .map(|c| {
            let terms = c
                .terms
                .iter()
                .map(|t| {
                    let name = case_names
                        .iter()
                        .find(|(cid, _)| *cid == t.case)
                        .map(|(_, n)| n.clone())
                        .unwrap_or_else(|| format!("#{}", t.case.0));
                    format!("{:.3}{}", t.factor, name)
                })
                .collect::<Vec<_>>()
                .join(" + ");
            (c.id, c.name.clone(), terms)
        })
        .collect();
    let name_of = |id: LoadCaseId| -> String {
        case_names
            .iter()
            .find(|(cid, _)| *cid == id)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| format!("#{}", id.0))
    };

    //Combination being edited: (name, staged terms from the model,
    //dangling, design-selection reference count).
    let editing = app.editing_combination.and_then(|id| {
        model.combination(id).map(|c| {
            (
                c.name.clone(),
                c.terms
                    .iter()
                    .map(|t| (t.case, t.factor))
                    .collect::<Vec<_>>(),
                model.dangling_combination_cases(id),
                model.loads().design_combo_ref_count(id.0),
            )
        })
    });

    // ──── Active case ——————————————————————————————————————————————————————————————————————————————————————————————————————
    theme::section_head(ui, "Load case");
    for (id, name, sw, sw_factor, sw_dir, external_pt) in &cases {
        ui.horizontal(|ui| {
            let selected = active == *id;
            if ui.selectable_label(selected, trs(name.as_str())).clicked()
                && !selected
                && let Some(m) = app.project.model.as_mut()
            {
                let _ = m.set_active_case(*id);
                app.rebuild_scene();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut on = *sw;
                if ui.checkbox(&mut on, tr("Self weight")).changed()
                    && let Err(e) = app.set_case_self_weight(*id, on)
                {
                    app.messages.push(apus::app_state::AppMessage::error(e));
                }
            });
        });
        // L1: factor + direction of the active case (defaults
        // 1.0 / -Z, reset restores both).
        if active == *id && *sw {
            let (mut factor, mut dir) = (*sw_factor, *sw_dir);
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Factor"));
                changed |= ui
                    .add(egui::DragValue::new(&mut factor).speed(0.05))
                    .changed();
                ui.label(tr("Direction"));
                for v in &mut dir {
                    changed |= ui.add(egui::DragValue::new(v).speed(0.05)).changed();
                }
                let is_default = factor
                    == apus::edit_model::EditLoadCase::DEFAULT_SELF_WEIGHT_FACTOR
                    && dir == apus::edit_model::EditLoadCase::DEFAULT_SELF_WEIGHT_DIR;
                if ui
                    .add_enabled(!is_default, egui::Button::new(tr("Reset")).small())
                    .clicked()
                {
                    factor = apus::edit_model::EditLoadCase::DEFAULT_SELF_WEIGHT_FACTOR;
                    dir = apus::edit_model::EditLoadCase::DEFAULT_SELF_WEIGHT_DIR;
                    changed = true;
                }
            });
            if changed && let Err(e) = app.set_case_self_weight_params(*id, factor, dir) {
                app.messages.push(apus::app_state::AppMessage::error(e));
            }
            ui.label(
                egui::RichText::new(tr(
                    "Self weight = factor x direction (default 1.0 x -Z); applies to members, plates and solids. Partial: cable weight uses the -Z component only.",
                ))
                .color(text.help)
                .small(),
            );
        }
    }

    // CSa External Type pretension mark of the active case, with
    // the current Civil NX wording noted in the interface.
    if let Some((id, _, _, _, _, external_pt)) = cases.iter().find(|(id, ..)| *id == active) {
        let mut on = *external_pt;
        if ui
            .checkbox(&mut on, tr("External Type pretension"))
            .changed()
            && let Err(e) = app.set_case_external_pretension(*id, on)
        {
            app.messages.push(apus::app_state::AppMessage::error(e));
        }
        if on {
            ui.label(
                egui::RichText::new(trf!(
                    "External Type: pretension is applied as an external force pair and the member force stays at the specified value (no stiffness redistribution). Per the current Civil NX manual it cannot be combined with P-Delta, buckling or Gap/Hook elements.",
                    "External Type：预张力按外力对施加，杆件力保持指定值（不进刚度重分布）。按新版 Civil NX 手册口径，不得与 P-Delta、屈曲或 Gap/Hook 单元同用（旧版手册曾允许 P-Delta）。"
                ))
                .color(text.help)
                .small(),
            );
        }
    }

    // ──── Case management ——————————————————————————————————————————————————————————————————————————————————————————————
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.new_case_name)
                .hint_text(tr("New case name"))
                .desired_width(entry_width(ui)),
        );
        if ui.button(tr("Add")).clicked() {
            let name = app.new_case_name.clone();
            if let Err(e) = app.add_load_case(&name) {
                app.messages.push(apus::app_state::AppMessage::error(e));
            } else {
                app.new_case_name.clear();
            }
        }
        if ui
            .add_enabled(cases.len() > 1, egui::Button::new(tr("Delete")))
            .on_disabled_hover_text(tr("A model must keep at least one load case"))
            .clicked()
            && let Err(e) = app.delete_load_case(active)
        {
            app.messages.push(apus::app_state::AppMessage::error(e));
        }
    });
    ui.separator();

    // ──── Load combinations ——————————————————————————————————————————————————————————————————————————————————————————
    theme::section_head(ui, "Load combinations");
    if combos.is_empty() {
        ui.label(
            egui::RichText::new(tr("None \u{2014} combinations superpose load cases."))
                .color(text.help)
                .small(),
        );
    }
    for (id, name, terms) in &combos {
        let selected_combo = app.editing_combination == Some(*id);
        if ui
            .selectable_label(selected_combo, format!("{name}  [{terms}]"))
            .clicked()
            && !selected_combo
        {
            //  Selecting a (re)loads the staging buffer from the model, so an
            // abandoned edit never writes anything.
            app.editing_combination = Some(*id);
            app.combo_terms_buffer = terms_buffer_from_model(app, *id);
        }
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.new_combo_name)
                .hint_text(tr("New combination name"))
                .desired_width(entry_width(ui)),
        );
        if ui.button(tr("Add")).clicked() {
            let name = app.new_combo_name.clone();
            if let Err(e) = app.add_load_combination(&name) {
                app.messages.push(apus::app_state::AppMessage::error(e));
            } else {
                app.new_combo_name.clear();
                app.editing_combination = app
                    .project
                    .model
                    .as_ref()
                    .and_then(|m| m.combinations().last().map(|c| c.id));
                app.combo_terms_buffer.clear();
            }
        }
    });

    // ──── Combination editor ————————————————————————————————————————————————————————————————————————————————————————
    if let (Some(combo_id), Some((name, _, danglers, design_refs))) =
        (app.editing_combination, editing.as_ref())
    {
        ui.separator();
        ui.label(theme::body(trf!("Terms of \u{201c}{name}\u{201d}", "“{name}”的组合项")).strong());
        let kind = app
            .project
            .model
            .as_ref()
            .map(|m| m.loads().combo_kind(combo_id.0))
            .unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(theme::small(trf!(
                "Type: {}",
                "类型：{}",
                apus::i18n::trs(kind.label())
            )));
            if ui
                .small_button(tr("Type / combination terms\u{2026}"))
                .clicked()
            {
                app.open_load_tool(crate::ui::nx::p5::LoadTool::ComboType);
            }
        });
        let mut remove_row = None;
        for (i, (case_id, factor)) in app.combo_terms_buffer.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(format!("combo_term_case_{i}"))
                    .selected_text(trs(name_of(*case_id)))
                    .show_ui(ui, |ui| {
                        for (cid, cname) in &case_names {
                            if ui
                                .selectable_label(*case_id == *cid, trs(cname.as_str()))
                                .clicked()
                            {
                                *case_id = *cid;
                            }
                        }
                    });
                ui.add(egui::DragValue::new(factor).speed(0.05).range(-99.0..=99.0));
                if ui.button("\u{2716}").clicked() {
                    remove_row = Some(i);
                }
            });
        }
        if let Some(i) = remove_row {
            app.combo_terms_buffer.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Add term")).clicked() {
                let first = case_names
                    .first()
                    .map(|(id, _)| (*id, 1.0))
                    .unwrap_or((LoadCaseId(0), 1.0));
                app.combo_terms_buffer.push(first);
            }
            let terms: Vec<ComboTerm> = app
                .combo_terms_buffer
                .iter()
                .map(|(case, factor)| ComboTerm {
                    case: *case,
                    factor: *factor,
                })
                .collect();
            if ui.button(tr("Apply")).clicked()
                && let Err(e) = app.apply_combination_terms(combo_id, None, terms)
            {
                app.messages.push(apus::app_state::AppMessage::error(e));
            }
            if ui.button(tr("Delete")).clicked() {
                if let Err(e) = app.delete_load_combination(combo_id) {
                    app.messages.push(apus::app_state::AppMessage::error(e));
                }
                app.editing_combination = None;
                app.combo_terms_buffer.clear();
            }
        });
        if *design_refs > 0 {
            ui.label(
                egui::RichText::new(trf!(
                    "Referenced by {} design selection(s) — deleting it leaves those selections dangling and the designs will refuse to run.",
                    "被 {} 处设计选择引用 — 删除后这些选择将悬空，相关设计将拒绝运行。",
                    design_refs
                ))
                .color(text.error),
            );
        }
        if !danglers.is_empty() {
            let ids: Vec<String> = danglers.iter().map(|d| format!("#{}", d.0)).collect();
            ui.label(
                egui::RichText::new(trf!(
                    "Missing load case(s): {} \u{2014} fix or remove the term(s) to solve.",
                    "缺少荷载工况：{} — 请修正或删除相应组合项后再求解。",
                    ids.join(", ")
                ))
                .color(text.error),
            );
        }
    }
}

/// Staged term buffer for the currently-edited combination, read from the ///model (an empty vec when the combination has no terms yet).
fn terms_buffer_from_model(app: &ViewportApp, id: LoadCaseId) -> Vec<(LoadCaseId, f64)> {
    app.project
        .model
        .as_ref()
        .and_then(|m| m.combination(id))
        .map(|c| c.terms.iter().map(|t| (t.case, t.factor)).collect())
        .unwrap_or_default()
}
fn show_node_loads(app: &mut ViewportApp, ui: &mut egui::Ui, id: apus::edit_model::NodeId) {
    let units = app.display_units();
    ui.separator();
    super::nx::p2::nodal_load_heading(app, ui);
    let mut load_changed = false;
    let mut new_load = NodalLoadSpec::zero();
    let mut has_load = false;
    let mut clear_load_clicked = false;
    if let Some(model) = app.project.model.as_ref()
        && let Some(spec) = model.nodal_load(id)
    {
        new_load = *spec;
        has_load = true;
    }
    ui.label(trf!(
        "Current: {}",
        "当前：{}",
        if has_load {
            if new_load.is_zero() {
                "zero load"
            } else {
                "nonzero load"
            }
        } else {
            "no load"
        }
    ));
    egui::Grid::new("nodal_load_grid")
        .num_columns(2)
        .spacing([8.0, 3.0])
        .show(ui, |ui| {
            ui.strong(trs(units.header(tr("Force"), Quantity::Force)));
            ui.strong(trs(units.header(tr("Moment"), Quantity::Moment)));
            ui.end_row();
            ui.label("x:");
            let r = ui.add(
                unit_drag(&mut new_load.fx, units, Quantity::Force)
                    .speed(100.0)
                    .range(-1e12..=1e12),
            );
            if r.changed() {
                load_changed = true;
            }
            ui.label("x:");
            let r = ui.add(
                unit_drag(&mut new_load.mx, units, Quantity::Moment)
                    .speed(100.0)
                    .range(-1e12..=1e12),
            );
            if r.changed() {
                load_changed = true;
            }
            ui.end_row();
            ui.label("y:");
            let r = ui.add(
                unit_drag(&mut new_load.fy, units, Quantity::Force)
                    .speed(100.0)
                    .range(-1e12..=1e12),
            );
            if r.changed() {
                load_changed = true;
            }
            ui.label("y:");
            let r = ui.add(
                unit_drag(&mut new_load.my, units, Quantity::Moment)
                    .speed(100.0)
                    .range(-1e12..=1e12),
            );
            if r.changed() {
                load_changed = true;
            }
            ui.end_row();
            ui.label("z:");
            let r = ui.add(
                unit_drag(&mut new_load.fz, units, Quantity::Force)
                    .speed(100.0)
                    .range(-1e12..=1e12),
            );
            if r.changed() {
                load_changed = true;
            }
            ui.label("z:");
            let r = ui.add(
                unit_drag(&mut new_load.mz, units, Quantity::Moment)
                    .speed(100.0)
                    .range(-1e12..=1e12),
            );
            if r.changed() {
                load_changed = true;
            }
            ui.end_row();
        });
    ui.horizontal(|ui| {
        if has_load && ui.button(tr("Clear load")).clicked() {
            clear_load_clicked = true;
        }
    });
    if clear_load_clicked {
        if let Some(model) = app.project.model.as_ref() {
            let mut candidate = model.clone();
            match candidate.clear_nodal_load(id) {
                Ok(()) => {
                    if candidate.revision() != model.revision() {
                        app.commit_edit(candidate, trf!("Clear load N{}", "清除荷载 N{}", id.0));
                        app.messages.push(apus::app_state::AppMessage::info(trf!(
                            "Cleared load at node N{}",
                            "已清除节点 N{} 的荷载",
                            id.0
                        )));
                    }
                }
                Err(e) => app
                    .messages
                    .push(apus::app_state::AppMessage::error(e.message())),
            }
        }
    } else if load_changed && let Some(model) = app.project.model.as_ref() {
        let mut candidate = model.clone();
        match candidate.set_nodal_load(id, new_load) {
            Ok(()) => {
                if candidate.revision() != model.revision() {
                    app.commit_edit(candidate, trf!("Load N{}", "荷载 N{}", id.0));
                }
            }
            Err(e) => app
                .messages
                .push(apus::app_state::AppMessage::error(e.message())),
        }
    }
}
fn show_member_loads(app: &mut ViewportApp, ui: &mut egui::Ui, id: apus::edit_model::MemberId) {
    let units = app.display_units();
    app.sync_member_edit_buffer(id);

    // ──── Distributed load editing ————
    ui.collapsing(tr("Distributed Load (local)"), |ui| {
        ui.label(trf!(
            "Uniform load in local coordinates ({}):",
            "局部坐标系下的均布荷载 ({})：",
            units.label(Quantity::ForcePerLength)
        ));
        egui::Grid::new("member_load_grid")
            .num_columns(2)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                ui.label(tr("qx (axial):"));
                ui.add(
                    unit_drag(
                        &mut app.member_edit.load_qx,
                        units,
                        Quantity::ForcePerLength,
                    )
                    .speed(100.0)
                    .range(-1e8..=1e8),
                );
                ui.end_row();
                ui.label(tr("qy (transverse):"));
                ui.add(
                    unit_drag(
                        &mut app.member_edit.load_qy,
                        units,
                        Quantity::ForcePerLength,
                    )
                    .speed(100.0)
                    .range(-1e8..=1e8),
                );
                ui.end_row();
                ui.label(tr("qz (transverse):"));
                ui.add(
                    unit_drag(
                        &mut app.member_edit.load_qz,
                        units,
                        Quantity::ForcePerLength,
                    )
                    .speed(100.0)
                    .range(-1e8..=1e8),
                );
                ui.end_row();
            });
        if ui.button(tr("Clear Load")).clicked() {
            app.member_edit.load_qx = 0.0;
            app.member_edit.load_qy = 0.0;
            app.member_edit.load_qz = 0.0;
        }
    });

    // ──── Point load editing ————
    ui.collapsing(tr("Point Loads (local)"), |ui| {
        ui.label(trf!(
            "Concentrated forces in local coordinates ({}):",
            "局部坐标系下的集中力 ({})：",
            units.label(Quantity::Force)
        ));
        let mut remove_idx = None;
        let mut add_new = false;
        for (i, pl) in app.member_edit.point_loads.iter_mut().enumerate() {
            ui.group(|ui| {
                egui::Grid::new(format!("point_load_grid_{i}"))
                    .num_columns(2)
                    .spacing([10.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(tr("xi (position):"));
                        ui.add(
                            egui::DragValue::new(&mut pl.xi)
                                .speed(0.05)
                                .range(0.0..=1.0)
                                .fixed_decimals(2),
                        );
                        ui.end_row();
                        ui.label(tr("fx (axial):"));
                        ui.add(
                            unit_drag(&mut pl.fx, units, Quantity::Force)
                                .speed(100.0)
                                .range(-1e8..=1e8),
                        );
                        ui.end_row();
                        ui.label(tr("fy (transverse):"));
                        ui.add(
                            unit_drag(&mut pl.fy, units, Quantity::Force)
                                .speed(100.0)
                                .range(-1e8..=1e8),
                        );
                        ui.end_row();
                        ui.label(tr("fz (transverse):"));
                        ui.add(
                            unit_drag(&mut pl.fz, units, Quantity::Force)
                                .speed(100.0)
                                .range(-1e8..=1e8),
                        );
                        ui.end_row();
                    });
                if ui.button(tr("Delete")).clicked() {
                    remove_idx = Some(i);
                }
            });
        }
        if ui.button(tr("Add Point Load")).clicked() {
            add_new = true;
        }
        if ui.button(tr("Clear All")).clicked() {
            app.member_edit.point_loads.clear();
        }
        if add_new {
            app.member_edit
                .point_loads
                .push(MemberPointLoad3D::new(0.5, 0.0, 0.0, -1000.0));
        }
        if let Some(i) = remove_idx {
            app.member_edit.point_loads.remove(i);
        }
    });
    ui.horizontal(|ui| {
        if ui.button(tr("Apply Changes")).clicked() {
            app.apply_member_edit(id);
        }
        if ui.button(tr("Reset")).clicked() {
            app.reset_member_edit(id);
        }
    });
}

// ──── Selection: read-only results (Results module) ——————————————————————————————————————————————
fn show_member_results(app: &mut ViewportApp, ui: &mut egui::Ui, id: apus::edit_model::MemberId) {
    let text = TextPalette::for_theme(app.dark_mode);
    egui::CollapsingHeader::new(tr("Results"))
        .id_salt("inspector_member_results")
        .show(ui, |ui| {
            let Some(s) = &app.scene else {
                return;
            };
            let Some(idx) = s.member_index(id) else {
                return;
            };
            let Some(r) = app.analysis_result() else {
                ui.label(
                    egui::RichText::new(tr("(no current result \u{2014} solve first)"))
                        .color(text.stale),
                );
                return;
            };
            if let Ok(f) = r.member_end_forces(idx) {
                ui.label(tr("Local end forces:"));

                //  The 4-column force table is intentionally wider than a
                // narrow panel; scroll it rather than let it pin the panel open.
                egui::ScrollArea::horizontal()
                    .id_salt("member_end_forces_local")
                    .show(ui, |ui| {
                        forces_grid(ui, "local", f, app.display_units());
                    });
            }
            if let Ok(f) = r.member_end_forces_global(idx) {
                ui.label(tr("Global end forces:"));
                egui::ScrollArea::horizontal()
                    .id_salt("member_end_forces_global")
                    .show(ui, |ui| {
                        forces_grid(ui, "global", &f, app.display_units());
                    });
            }
            if let Ok((x, y, z)) = r.member_local_axes(idx) {
                ui.label(tr("Local axes (in global coords):"));
                ui.label(format!("  x = ({:.4}, {:.4}, {:.4})", x[0], x[1], x[2]));
                ui.label(format!("  y = ({:.4}, {:.4}, {:.4})", y[0], y[1], y[2]));
                ui.label(format!("  z = ({:.4}, {:.4}, {:.4})", z[0], z[1], z[2]));
            }
        });
}

/// Member section / material assignment dropdowns (U4b primary
/// path; replaces numeric direct-edit as the main route).
/// Immediate single-field commits through the same validated
/// `assign_properties` / `detach_properties` path as the dialogs,
/// one undo step each.
fn show_member_assignment(
    app: &mut ViewportApp,
    ui: &mut egui::Ui,
    id: apus::edit_model::MemberId,
) {
    use apus::properties::{MaterialId, SectionId};
    let Some(model) = app.project.model.as_ref() else {
        return;
    };
    let Some(member) = model.member(id) else {
        return;
    };
    let (cur_mat, cur_sec) = (member.material, member.section_id);
    let materials: Vec<(MaterialId, String)> = model
        .materials()
        .iter()
        .map(|m| (m.id, format!("{} \u{b7} {}", m.id.0, m.name)))
        .collect();
    let sections: Vec<(SectionId, String)> = model
        .sections()
        .iter()
        .map(|s| (s.id, format!("{} \u{b7} {}", s.id.0, s.name)))
        .collect();
    let mat_label = cur_mat
        .and_then(|mid| {
            materials
                .iter()
                .find(|(i, _)| *i == mid)
                .map(|(_, n)| n.clone())
        })
        .unwrap_or_else(|| tr("(custom values)").to_string());
    let sec_label = cur_sec
        .and_then(|sid| {
            sections
                .iter()
                .find(|(i, _)| *i == sid)
                .map(|(_, n)| n.clone())
        })
        .unwrap_or_else(|| tr("(custom values)").to_string());
    let mut action: Option<(Option<MaterialId>, Option<SectionId>, bool, bool)> = None;
    egui::Grid::new("inspector_member_assignment")
        .num_columns(2)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            ui.label(tr("Material"));
            egui::ComboBox::from_id_salt("inspector_member_material")
                .selected_text(mat_label)
                .width((ui.available_width() - 8.0).clamp(120.0, 240.0))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(cur_mat.is_none(), tr("(custom values)"))
                        .clicked()
                        && cur_mat.is_some()
                    {
                        action = Some((None, None, true, false));
                    }
                    for (mid, name) in &materials {
                        if ui.selectable_label(cur_mat == Some(*mid), name).clicked()
                            && cur_mat != Some(*mid)
                        {
                            action = Some((Some(*mid), None, false, false));
                        }
                    }
                });
            ui.end_row();
            ui.label(tr("Section"));
            egui::ComboBox::from_id_salt("inspector_member_section")
                .selected_text(sec_label)
                .width((ui.available_width() - 8.0).clamp(120.0, 240.0))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(cur_sec.is_none(), tr("(custom values)"))
                        .clicked()
                        && cur_sec.is_some()
                    {
                        action = Some((None, None, false, true));
                    }
                    for (sid, name) in &sections {
                        if ui.selectable_label(cur_sec == Some(*sid), name).clicked()
                            && cur_sec != Some(*sid)
                        {
                            action = Some((None, Some(*sid), false, false));
                        }
                    }
                });
            ui.end_row();
        });
    if materials.is_empty() || sections.is_empty() {
        ui.label(
            theme::small(tr(
                "Define materials / sections in the Section builder or the Properties dialogs, then assign them here.",
            ))
            .color(TextPalette::for_theme(app.dark_mode).help),
        );
    }
    if let Some((mat, sec, detach_mat, detach_sec)) = action {
        let label = trf!("Assign M{}", "赋予 M{}", id.0);
        let ok = app.commit_prop(label, |m| {
            if detach_mat || detach_sec {
                m.detach_properties(&[id], detach_mat, detach_sec)
            } else {
                m.assign_properties(&[id], mat, sec)
            }
        });
        if ok {
            // Assignment syncs solver values: refresh a clean
            // staged buffer, flag a dirty one as conflict via the
            // revision stamp on next sync.
            app.sync_member_edit_buffer(id);
        }
    }
}

// ──── Camera ————————————————————————————————————————————————————————————————————————————————————————————————————————————————————————————
fn show_camera_section(app: &mut ViewportApp, ui: &mut egui::Ui) {
    egui::CollapsingHeader::new(tr("Camera"))
        .default_open(false)
        .show(ui, |ui| {
            ui.label(trf!(
                "Target: ({:.2}, {:.2}, {:.2})",
                "目标点：({:.2}, {:.2}, {:.2})",
                app.camera.target[0],
                app.camera.target[1],
                app.camera.target[2]
            ));
            ui.label(trf!(
                "Distance: {:.2} m",
                "距离：{:.2} m",
                app.camera.distance
            ));
            ui.label(trf!(
                "Azimuth: {:.1}\u{00b0}",
                "方位角：{:.1}°",
                app.camera.azimuth.to_degrees()
            ));
            ui.label(trf!(
                "Elevation: {:.1}\u{00b0}",
                "仰角：{:.1}°",
                app.camera.elevation.to_degrees()
            ));
            ui.label(trf!(
                "Projection: {}",
                "投影：{}",
                trs(if app.camera.ortho {
                    "Orthographic"
                } else {
                    "Perspective"
                })
            ));
            ui.label(trf!(
                "FOV: {:.1}\u{00b0}",
                "视场角：{:.1}°",
                app.camera.fov.to_degrees()
            ));
            if ui.button(tr("Reset view")).clicked() {
                app.camera.reset();
            }
        });
}
#[cfg(test)]
mod tests {
    use super::*;
    use apus::edit_model::{EditModel, NodeId};
    use apus::persistence;
    fn empty_app() -> ViewportApp {
        ViewportApp::new(
            persistence::AppSettings::default(),
            std::env::temp_dir().join("apus-unused-settings.json"),
            None,
        )
    }

    /// An app holding one 4 m beam; returns `(app, node)`.
    fn beam_app() -> (ViewportApp, NodeId) {
        let mut app = empty_app();
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(4.0, 0.0, 0.0).unwrap();
        m.add_member(a, b).unwrap();
        app.project.load_model("test".to_string(), m);
        app.rebuild_scene();
        (app, a)
    }
    #[test]
    fn mode_default_is_inspector() {
        assert_eq!(RightPanelMode::default(), RightPanelMode::Inspector);
        assert_eq!(RightPanelMode::Inspector.index(), 0);
    }

    /// U2: every persisted index (0 Inspector, 1 former Agent,
    /// 2 former Outline, unset, out-of-range) maps to Inspector.
    #[test]
    fn mode_index_maps_every_legacy_value_to_inspector() {
        for index in [None, Some(0), Some(1), Some(2), Some(9)] {
            assert_eq!(RightPanelMode::from_index(index), RightPanelMode::Inspector);
        }
    }

    /// Drawing the Inspector headlessly must not panic and must
    /// leave the selection and model intact.
    #[test]
    fn inspector_draws_headlessly() {
        let (mut app, a) = beam_app();
        app.select_only(SelectionState::Node(a));
        let fingerprint = app.project.model.as_ref().unwrap().fingerprint();
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        };
        crate::ui::discard_output(ctx.run_ui(input, |root| {
            show_inspector(&mut app, root);
        }));
        assert_eq!(app.selected.primary(), SelectionState::Node(a));
        assert_eq!(
            app.project.model.as_ref().unwrap().fingerprint(),
            fingerprint
        );
    }

    // ──── Load-case manager (app-level helpers) ————————————————————————————————————————————————————
    #[test]
    fn add_load_case_commits_and_becomes_active() {
        let (mut app, _) = beam_app();
        let before = app.project.model.as_ref().unwrap().revision();
        let id = app.add_load_case("LL").unwrap();
        let m = app.project.model.as_ref().unwrap();
        assert_eq!(m.n_load_cases(), 2);
        assert_eq!(m.active_case(), id);
        assert!(
            m.revision() > before,
            "an engineering edit must bump the revision"
        );

        //Undo restores the single-case model.
        app.do_undo();
        assert_eq!(app.project.model.as_ref().unwrap().n_load_cases(), 1);
    }
    #[test]
    fn add_load_case_rejects_empty_name_without_editing() {
        let (mut app, _) = beam_app();
        assert!(app.add_load_case("  ").is_err());
        assert_eq!(app.project.model.as_ref().unwrap().n_load_cases(), 1);
    }
    #[test]
    fn delete_load_case_refuses_the_last_one() {
        let (mut app, _) = beam_app();
        let err = app.delete_load_case(LoadCaseId(0)).unwrap_err();
        assert!(err.contains("at least one"));
        assert_eq!(app.project.model.as_ref().unwrap().n_load_cases(), 1);
    }
    #[test]
    fn set_case_self_weight_commits_an_undoable_edit() {
        let (mut app, _) = beam_app();
        app.set_case_self_weight(LoadCaseId(0), true).unwrap();
        assert!(
            app.project
                .model
                .as_ref()
                .unwrap()
                .load_case(LoadCaseId(0))
                .unwrap()
                .self_weight
        );
        app.do_undo();
        assert!(
            !app.project
                .model
                .as_ref()
                .unwrap()
                .load_case(LoadCaseId(0))
                .unwrap()
                .self_weight
        );
    }
    #[test]
    fn switching_the_active_case_is_view_state() {
        let (mut app, _) = beam_app();
        let ll = app.add_load_case("LL").unwrap();
        if let Some(m) = app.project.model.as_mut() {
            m.set_active_case(LoadCaseId(0)).unwrap();
        }
        let revision = app.project.model.as_ref().unwrap().revision();
        if let Some(m) = app.project.model.as_mut() {
            m.set_active_case(ll).unwrap();
        }
        assert_eq!(
            app.project.model.as_ref().unwrap().revision(),
            revision,
            "switching the active case must not dirty the results"
        );
        assert_eq!(app.project.model.as_ref().unwrap().active_case(), ll);
    }
    #[test]
    fn combination_terms_apply_and_delete() {
        let (mut app, _) = beam_app();
        let ll = app.add_load_case("LL").unwrap();
        let combo = app.add_load_combination("1.4LL").unwrap();
        app.apply_combination_terms(
            combo,
            None,
            vec![ComboTerm {
                case: ll,
                factor: 1.4,
            }],
        )
        .unwrap();
        let m = app.project.model.as_ref().unwrap();
        let terms = &m.combination(combo).unwrap().terms;
        assert_eq!(terms.len(), 1);
        assert_eq!(terms[0].factor, 1.4);
        app.delete_load_combination(combo).unwrap();
        assert_eq!(app.project.model.as_ref().unwrap().n_combinations(), 0);

        //The referenced case survives its combination's deletion.
        assert!(app.project.model.as_ref().unwrap().load_case(ll).is_some());
    }
    #[test]
    fn deleting_design_referenced_combination_warns_with_count() {
        // X4a: the selection is kept as an invalid marker and the
        // delete reports the dangling reference count.
        let (mut app, _) = beam_app();
        let combo = app.add_load_combination("ULS1").unwrap();
        app.project
            .model
            .as_mut()
            .unwrap()
            .edit_loads(|l| {
                l.steel.combos_uls = vec![combo.0];
                l.steel.combos_sls = vec![combo.0];
            })
            .unwrap();
        app.delete_load_combination(combo).unwrap();
        let m = app.project.model.as_ref().unwrap();
        assert_eq!(m.loads().design_combo_ref_count(combo.0), 2);
        assert!(
            app.messages.iter().any(|msg| msg.text.contains('2')
                && (msg.text.contains("design selection") || msg.text.contains("设计选择"))),
            "messages: {:?}",
            app.messages.iter().map(|m| &m.text).collect::<Vec<_>>()
        );
    }
    #[test]
    fn applying_combination_terms_names_the_missing_case() {
        let (mut app, _) = beam_app();
        let combo = app.add_load_combination("Bad").unwrap();
        let err = app
            .apply_combination_terms(
                combo,
                None,
                vec![ComboTerm {
                    case: LoadCaseId(42),
                    factor: 1.0,
                }],
            )
            .unwrap_err();
        assert!(err.contains("#42"), "error should name the case: {err}");
        assert_eq!(app.project.model.as_ref().unwrap().n_combinations(), 1);
    }

    // ── Member end releases (inspector surface) ──

    /// Drawing the Model module with a member selected exercises the End
    /// Releases panel; toggling a release then goes through the shared,
    /// undoable edit path.
    #[test]
    fn end_release_panel_draws_and_edits_the_model() {
        use apus::edit_model::SupportSpec;
        let (mut app, _) = beam_app();
        let a = app.project.model.as_ref().unwrap().nodes()[0].id;
        {
            let m = app.project.model.as_mut().unwrap();
            m.set_support(a, SupportSpec::fixed()).unwrap();
        }
        let mid = app.project.model.as_ref().unwrap().members()[0].id;
        app.select_only(SelectionState::Member(mid));
        app.module = WorkModule::Model;
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        };
        crate::ui::discard_output(ctx.run_ui(input, |root| {
            show_inspector(&mut app, root);
        }));

        //Drawing the panel must not mutate the model.
        let fingerprint = app.project.model.as_ref().unwrap().fingerprint();

        //Apply a release the way the panel does (clone + commit + undo).
        let releases = [
            EndFixity::Rigid,
            EndFixity::Rigid,
            EndFixity::Rigid,
            EndFixity::Pin,
            EndFixity::Pin,
            EndFixity::Pin,
        ];
        {
            let model = app.project.model.as_ref().unwrap();
            let mut candidate = model.clone();
            candidate.set_member_releases(mid, releases).unwrap();
            app.commit_edit(candidate, "Releases M0");
        }
        assert_eq!(
            app.project.model.as_ref().unwrap().member_releases(mid),
            Some(releases)
        );
        assert_ne!(
            app.project.model.as_ref().unwrap().fingerprint(),
            fingerprint
        );
        app.do_undo();
        assert_eq!(
            app.project.model.as_ref().unwrap().member_releases(mid),
            Some([EndFixity::Rigid; 6])
        );
    }
}

/// Debug screenshot hook (U4b): NX_INSPECTOR=member|node|none|analysis
/// selects an entity / clears selection / opens the Analysis group
/// after the preset demos loaded a model.
#[cfg(debug_assertions)]
pub fn apply_demo(app: &mut ViewportApp) {
    let Ok(v) = std::env::var("NX_INSPECTOR") else {
        return;
    };
    match v.as_str() {
        "member" => {
            if let Some(id) = app
                .project
                .model
                .as_ref()
                .and_then(|m| m.members().first().map(|m| m.id))
            {
                app.select_only(SelectionState::Member(id));
            }
        }
        "node" => {
            if let Some(id) = app
                .project
                .model
                .as_ref()
                .and_then(|m| m.nodes().first().map(|n| n.id))
            {
                app.select_only(SelectionState::Node(id));
            }
        }
        "none" => app.clear_selection(),
        "analysis" => {
            app.module = WorkModule::Analysis;
            app.inspector_focus = Some(InspectorGroup::Analysis);
        }
        _ => {}
    }
    app.inspector_collapsed = false;
}
