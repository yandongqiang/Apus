//! Output dock plus the thin status line.
//!
//! U4a regrouped the bottom tabs as *filtered views of the same
//! data* (no duplicated bodies, duplicate-merge rule): **Messages**
//! (the one message stream, level chips), **Analysis Log** (the
//! info-level slice of that stream), **Diagnostics** (the model
//! checker snapshot), **History**, **Tables** (quick entries into
//! the centre Table tab — not a second table), **AI Record** (a
//! read-only view of the AI pane's history/log) and **Progress**
//! (only while a background job runs; same cancel as the status
//! line).  The Table itself stays a centre dock tab beside the
//! Workspace.
//! [`show_status_line`] is the separate, always-visible one-line
//! status strip spanning the full window width; it carries a
//! problem count and the output-dock collapse toggle.

use egui;

use apus::app_state::{AnalysisStatus, AppMessage, MessageLevel};
use apus::selection::{SelectionSet, SelectionState};

use super::icons;
use super::icons::IconFn;
use super::layout;
use super::theme::{self, TextPalette};
use crate::ViewportApp;
use apus::i18n::tr;
use apus::i18n::trs;
use apus::trf;

/// Tabs available in the bottom output dock (U4a filtered views).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BottomTab {
    /// Messages: the whole stream, level-filter chips.
    #[default]
    Problems,
    /// Analysis Log: info-level slice of the same stream.
    SolverLog,
    /// Diagnostics: model-checker snapshot (click to select).
    Diagnostics,
    /// Edit history, newest first.
    History,
    /// Tables quick entries (opens the centre Table tab).
    Tables,
    /// AI task record (read-only view of the AI pane history).
    AiRecord,
    /// Background-job progress (tab shown only while a job runs).
    Progress,
    /// Legacy request signal: focus the centre Table pane (set by
    /// dialogs that produced a table; not a bottom tab itself).
    Table,
}

impl BottomTab {
    #[cfg(test)]
    const ALL: [BottomTab; 8] = [
        BottomTab::Problems,
        BottomTab::SolverLog,
        BottomTab::Diagnostics,
        BottomTab::History,
        BottomTab::Tables,
        BottomTab::AiRecord,
        BottomTab::Progress,
        BottomTab::Table,
    ];

    #[cfg(test)]
    const fn label(self) -> &'static str {
        match self {
            BottomTab::Problems => "Messages",
            BottomTab::SolverLog => "Analysis Log",
            BottomTab::Diagnostics => "Diagnostics",
            BottomTab::History => "History",
            BottomTab::Tables => "Tables",
            BottomTab::AiRecord => "AI Record",
            BottomTab::Progress => "Progress",
            BottomTab::Table => "Table",
        }
    }

    /// Leading glyph for the tab button.
    fn icon(self) -> IconFn {
        match self {
            BottomTab::Problems => icons::problems,
            BottomTab::SolverLog => icons::sliders,
            BottomTab::Diagnostics => icons::search,
            BottomTab::History => icons::history,
            BottomTab::Tables | BottomTab::Table => icons::table,
            BottomTab::AiRecord => icons::agent,
            BottomTab::Progress => icons::play,
        }
    }
}

/// Is this message a problem (warning or error)?
fn is_problem(msg: &AppMessage) -> bool {
    matches!(msg.level, MessageLevel::Warning | MessageLevel::Error)
}

/// Count of warning / error messages.
fn problem_count(app: &ViewportApp) -> usize {
    app.messages.iter().filter(|m| is_problem(m)).count()
}

/// Count of error messages.
fn error_count(app: &ViewportApp) -> usize {
    app.messages
        .iter()
        .filter(|m| m.level == MessageLevel::Error)
        .count()
}

/// Count of warning messages.
fn warning_count(app: &ViewportApp) -> usize {
    app.messages
        .iter()
        .filter(|m| m.level == MessageLevel::Warning)
        .count()
}

/// Draw the always-visible status strip.
///
/// A **root-level** bottom panel added before the side panels, so it spans the
/// full window width and lies outside the main workspace.  It carries the
/// output-dock collapse toggle plus the model / analysis / module / selection
/// summary.
pub fn show_status_line(app: &mut ViewportApp, root: &mut egui::Ui) {
    egui::Panel::bottom("status_line").show(root, |ui| {
        ui.horizontal(|ui| {
            collapse_toggle(app, ui);
            ui.separator();
            // U1: operation hints (modeling / pick / polygon) moved out
            // of the viewport into the status bar; no permanent help
            // line anywhere (shortcut table lives in the manual).
            let hint = super::draw::help_text(app)
                .or_else(|| super::nx::snapview::help_text(app))
                .or_else(|| {
                    app.select_ui
                        .polygon
                        .is_some()
                        .then(super::shortcuts::polygon_help_line)
                });
            if let Some(hint) = hint {
                // Cap the hint so it can never push the status segments
                // into the right-hand snap/unit group.
                let cap = (ui.available_width() * 0.35).min(520.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(cap, theme::ROW_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                theme::small(hint).color(theme::accent(app.dark_mode)),
                            )
                            .truncate(),
                        );
                    },
                );
                ui.separator();
            }
            if app.job_running() {
                super::jobs::status_widget(app, ui);
                ui.separator();
            }
            status_line(app, ui);
        });
    });
}

/// Draw the resizable Output dock **inside the centre workspace**.
///
/// The panel is laid out with [`egui::Panel::bottom`]`::show_inside`
/// on the caller's `Ui` (the centre workspace), so its width equals the centre
/// workspace width — it never spans the full application width, and expanding /
/// collapsing it only ever changes the centre region's height.  When collapsed
/// the panel is not created at all; egui keeps its last stored height, so
/// reopening restores it (Phase 159-B2 requirement 7).
#[allow(clippy::redundant_closure_call)] // closure body keeps the pre-dock diff small
pub(crate) fn show_output_dock(app: &mut ViewportApp, ui: &mut egui::Ui) {
    if app.bottom_dock_collapsed {
        return;
    }
    let ctx = ui.ctx().clone();
    // GUI optimisation round: drawn inside an egui_dock tab (`ui::dock`).
    (|ui: &mut egui::Ui| {
        // U4a: if the Progress tab was selected and the job ended,
        // fall back to Messages instead of a dead tab.
        if app.bottom_tab == BottomTab::Progress && !app.job_running() {
            app.bottom_tab = BottomTab::Problems;
        }
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(theme::ROW_HEIGHT);
            // Filtered views of the same data (U4a decision 4):
            // Messages / Analysis Log slice the one message stream,
            // Diagnostics is the checker snapshot, Tables are quick
            // entries, AI Record views the AI pane history.
            let info_count = app.messages.iter().filter(|m| !is_problem(m)).count();
            let tabs: [(BottomTab, String, &str); 6] = [
                (
                    BottomTab::Problems,
                    trf!("Messages ({})", "消息（{}）", app.messages.len()),
                    "All messages, filterable by level",
                ),
                (
                    BottomTab::SolverLog,
                    trf!("Analysis Log ({})", "分析日志（{}）", info_count),
                    "Informational messages (analysis / solve output)",
                ),
                (
                    BottomTab::Diagnostics,
                    tr("Diagnostics").to_string(),
                    "Model checker snapshot; click a row to select",
                ),
                (
                    BottomTab::History,
                    trf!("History ({})", "历史（{}）", app.history.undo_depth()),
                    "Edit history (newest first)",
                ),
                (
                    BottomTab::Tables,
                    tr("Tables").to_string(),
                    "Quick entries into the centre Table tab",
                ),
                (
                    BottomTab::AiRecord,
                    tr("AI Record").to_string(),
                    "AI task record (same history as the AI pane)",
                ),
            ];
            for (tab, label, hint) in tabs {
                if icons::icon_text_button(ui, tab.icon(), &label, app.bottom_tab == tab, true)
                    .on_hover_text(tr(hint))
                    .clicked()
                {
                    app.bottom_tab = tab;
                }
            }
            if app.job_running()
                && icons::icon_text_button(
                    ui,
                    icons::play,
                    tr("Progress"),
                    app.bottom_tab == BottomTab::Progress,
                    true,
                )
                .on_hover_text(tr("Background job progress"))
                .clicked()
            {
                app.bottom_tab = BottomTab::Progress;
            }
            if app.bottom_tab == BottomTab::Problems {
                ui.separator();
                for (f, en, zh) in [
                    (0u8, "All", "全部"),
                    (1, "Problems", "问题"),
                    (2, "Warnings", "警告"),
                    (3, "Errors", "错误"),
                    (4, "Info", "信息"),
                ] {
                    let text = if apus::i18n::lang() == apus::i18n::Lang::Zh {
                        zh
                    } else {
                        en
                    };
                    if ui.selectable_label(app.message_filter == f, text).clicked() {
                        app.message_filter = f;
                    }
                }
                if !app.messages.is_empty()
                    && ui
                        .button(tr("Clear"))
                        .on_hover_text(tr("Clear messages"))
                        .clicked()
                {
                    app.messages.clear();
                }
            }
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match app.bottom_tab {
                BottomTab::History => history_view(app, ui),
                BottomTab::SolverLog => analysis_log_view(app, ui),
                BottomTab::Diagnostics => super::nx::checker::diagnostics_view(app, ui),
                BottomTab::Tables => tables_quick_view(app, ui),
                BottomTab::AiRecord => ai_record_view(app, ui),
                BottomTab::Progress => {
                    // Same widget (and same cancel) as the status line.
                    super::jobs::status_widget(app, ui);
                }
                _ => messages_view(app, ui),
            });

        // Publish the live dock height for layout-preset persistence
        // (Phase P7-3 C2).  `ui.max_rect()` is the dock's *inner* rect;
        // add the frame's inner margin back to recover the outer height.
        let margin = egui::Frame::side_top_panel(ui.style()).inner_margin;
        layout::publish_dock_height(
            &ctx,
            ui.max_rect().height() + (margin.top + margin.bottom) as f32,
        );
    })(ui);
}

/// Tooltip for a dock tab button.
#[cfg(test)]
fn tab_hint(tab: BottomTab) -> &'static str {
    match tab {
        BottomTab::Problems => "All messages, filterable by level",
        BottomTab::SolverLog => "Informational messages (analysis / solve output)",
        BottomTab::Diagnostics => "Model checker snapshot; click a row to select",
        BottomTab::History => "Edit history (newest first)",
        BottomTab::Tables => "Quick entries into the centre Table tab",
        BottomTab::AiRecord => "AI task record (same history as the AI pane)",
        BottomTab::Progress => "Background job progress",
        BottomTab::Table => "Civil NX Table window: model tables (Tree Menu \u{203a} Tables)",
    }
}

/// Small chevron in the status line that shows/hides the dock above it.
///
/// When the dock is collapsed it carries the problem count, so diagnostics
/// stay visible without expanding the panel.
fn collapse_toggle(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let problems = problem_count(app);
    let (label, hint) = if app.bottom_dock_collapsed {
        let label = if problems > 0 {
            trf!("\u{25b2} Output \u{26a0}{problems}", "▲ 输出 ⚠{problems}")
        } else {
            "\u{25b2} Output".to_string()
        };
        (label, "Show the Output dock (Ctrl+M)")
    } else {
        (
            "\u{25bc} Output".to_string(),
            "Hide the Output dock (Ctrl+M)",
        )
    };
    if ui
        .selectable_label(false, trs(label))
        .on_hover_text(trs(hint))
        .clicked()
    {
        app.bottom_dock_collapsed = !app.bottom_dock_collapsed;
    }
}

/// Messages tab: one stream, filtered by level chips (U2 merge of
/// the former Problems / Solver Log tabs).
fn messages_view(app: &ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    let keep = |m: &AppMessage| match app.message_filter {
        1 => is_problem(m),
        2 => m.level == MessageLevel::Warning,
        3 => m.level == MessageLevel::Error,
        4 => !is_problem(m),
        _ => true,
    };
    let mut any = false;
    for msg in app.messages.iter().filter(|m| keep(m)) {
        any = true;
        let (color, prefix) = match msg.level {
            MessageLevel::Error => (text.error, "\u{2717} "),
            MessageLevel::Warning => (text.stale, "\u{26a0} "),
            _ => (text.label, ""),
        };
        ui.label(egui::RichText::new(format!("{prefix}{}", trs(&msg.text))).color(color));
    }
    if !any {
        ui.label(egui::RichText::new(tr("(no messages)")).color(text.help));
    }
}

/// Analysis Log tab: the info-level slice of the same message
/// stream (U4a filtered view — no second log).
fn analysis_log_view(app: &ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    let mut any = false;
    for msg in app.messages.iter().filter(|m| !is_problem(m)) {
        any = true;
        ui.label(egui::RichText::new(trs(&msg.text)).color(text.label));
    }
    if !any {
        ui.label(egui::RichText::new(tr("(no analysis log yet)")).color(text.help));
    }
}

/// Tables tab: quick entries into the centre Table tab (the one
/// table body; this is only an entry list, U4a decision 4).
fn tables_quick_view(app: &mut ViewportApp, ui: &mut egui::Ui) {
    use super::nx::panes::TableKind;
    ui.label(theme::small(tr("Open a table in the centre workspace:")));
    let mut open: Option<TableKind> = None;
    ui.horizontal_wrapped(|ui| {
        for kind in [
            TableKind::Node,
            TableKind::Element,
            TableKind::MaterialLib,
            TableKind::SectionLib,
            TableKind::Support,
            TableKind::LoadCase,
            TableKind::Combination,
            TableKind::ResultDisplacement,
            TableKind::ResultReaction,
            TableKind::ResultBeamForce,
        ] {
            if ui.button(trs(kind.label())).clicked() {
                open = Some(kind);
            }
        }
    });
    if let Some(kind) = open {
        app.open_table(kind);
    }
}

/// AI Record tab: read-only view of the AI pane's chat history and
/// execution log (same data, no second conversation).
fn ai_record_view(app: &ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    let record = app.ai.task_record();
    if record.is_empty() {
        ui.label(
            egui::RichText::new(tr("(no AI tasks yet \u{2014} open the AI Assistant pane)"))
                .color(text.help),
        );
        return;
    }
    for (role, line) in record {
        let role_label = match role {
            "user" => tr("You"),
            "assistant" => "AI",
            "log" => tr("Log"),
            _ => tr("System"),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::small(role_label).color(text.help));
            ui.label(trs(line));
        });
    }
}

/// History tab: committed edits, newest first, with redoable edits below.
fn history_view(app: &ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    let undo = app.history.undo_labels();
    let redo = app.history.redo_labels();

    if undo.is_empty() && redo.is_empty() {
        ui.label(
            egui::RichText::new(tr("(no edits yet \u{2014} model changes appear here)"))
                .color(text.help),
        );
        return;
    }

    ui.label(
        theme::small(trf!(
            "{} committed edit(s) \u{b7} {} undo available \u{b7} Ctrl+Z / Ctrl+Y",
            "已提交 {} 次编辑 · 可撤销 {} 次 · Ctrl+Z / Ctrl+Y",
            undo.len(),
            app.history.undo_depth()
        ))
        .color(text.help),
    );
    ui.add_space(2.0);

    // Newest first at the top of the list.
    let mut n = undo.len();
    for label in &undo {
        let display = if label.is_empty() { "(edit)" } else { label };
        ui.label(format!("{n:>3}  {display}"));
        n -= 1;
    }

    if !redo.is_empty() {
        ui.separator();
        ui.label(theme::small(tr("Redo available (newest undone first)")).color(text.help));
        for label in &redo {
            let display = if label.is_empty() { "(edit)" } else { label };
            ui.label(
                egui::RichText::new(format!("\u{21b7}  {display}"))
                    .color(text.help)
                    .italics(),
            );
        }
    }
}

/// Truncate `s` to at most `max` characters, ending with an ellipsis.
/// Keeps long model / load-case names from pushing the status bar's
/// right-hand snap/unit group over the left-hand text.
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!(
            "{}…",
            s.chars().take(max.saturating_sub(1)).collect::<String>()
        )
    }
}

fn status_line(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let text = TextPalette::for_theme(app.dark_mode);
    // Responsive tiers (width left after the Output toggle / hint):
    // the right-hand snap chips + unit switches are drawn right-to-left
    // and would overlap the left segments at the default 1200 px
    // window, so lower-priority segments drop out as width shrinks.
    let width = ui.available_width();
    let medium = width < 1450.0;
    let compact = width < 1250.0;
    let narrow = width < 950.0;
    ui.horizontal(|ui| {
        if app.project.is_empty() {
            ui.label(theme::body(tr("No model loaded")));
        } else {
            let name = truncate_chars(&app.project.name, if compact { 18 } else { 28 });
            ui.label(theme::body(trf!("Model: {}", "模型：{}", name)))
                .on_hover_text(&app.project.name);
            // Unsaved-changes marker (GUI round G1 status basics).
            if app.is_dirty() {
                ui.label(theme::body(trf!("● unsaved", "● 未保存")).color(text.stale));
            }
            if !narrow && let Some(m) = &app.project.model {
                ui.label(theme::body(trf!("Nodes: {}", "节点：{}", m.n_nodes())));
                ui.label(theme::body(trf!("Members: {}", "构件：{}", m.n_members())));
                if !m.plates().plates.is_empty() {
                    ui.label(theme::body(trf!(
                        "Plates: {}",
                        "板单元：{}",
                        m.plates().plates.len()
                    )));
                }
                if !m.solids().solids.is_empty() {
                    ui.label(theme::body(trf!(
                        "Solids: {}",
                        "实体单元：{}",
                        m.solids().solids.len()
                    )));
                }
            }
            // Solver backend + state (G1: explicit, next to the result
            // state; a running job shows its own widget on the left).
            if !compact {
                ui.label(theme::body(trf!(
                    "Solver: {}",
                    "求解器：{}",
                    apus::i18n::trs(app.project.solver_backend().label())
                )));
                match app.project.analysis_status() {
                    AnalysisStatus::Current => {
                        ui.label(theme::body(tr("Analysis: \u{2713}")));
                    }
                    AnalysisStatus::Stale => {
                        ui.label(theme::body(tr("Analysis: STALE")).color(text.stale));
                    }
                    AnalysisStatus::Failed => {
                        ui.label(theme::body(tr("Analysis: FAILED")).color(text.error));
                    }
                    AnalysisStatus::NeverSolved => {
                        ui.label(theme::body(tr("Analysis: not run")));
                    }
                }
            }
            // MIDAS-style status read-out: which load case the editors are
            // writing to, and which solved result is on screen (they differ
            // once combinations exist).
            if let Some(m) = &app.project.model
                && let Some(case) = m.load_case(m.active_case())
            {
                ui.separator();
                ui.label(theme::body(trf!(
                    "Editing: {}",
                    "正在编辑：{}",
                    truncate_chars(&case.name, 16)
                )))
                .on_hover_text(&case.name);
                if case.self_weight {
                    ui.label(theme::small(tr("(SW)")).color(text.help));
                }
            }
            if app.project.analysis_status() == AnalysisStatus::Current
                && let Some(label) = app.project.active_result_label()
            {
                ui.separator();
                let label = truncate_chars(&label, 20);
                ui.label(theme::body(trf!("Result: {label}", "结果：{label}")));
            }
        }
        // Diagnostics badge: keeps the error / warning count visible even when
        // the Output dock is collapsed.
        let errors = error_count(app);
        let warnings = warning_count(app);
        if errors > 0 {
            ui.separator();
            ui.label(theme::body(format!("\u{2717} {errors}")).color(text.error));
        }
        if warnings > 0 {
            if errors == 0 {
                ui.separator();
            }
            ui.label(theme::body(format!("\u{26a0} {warnings}")).color(text.stale));
        }
        // U4a XS: hidden-entity count indicator (status line, not
        // the viewport); clicking it shows everything again.
        let hidden = app.display.hidden_count();
        if hidden > 0 {
            ui.separator();
            if ui
                .add(
                    egui::Button::new(theme::body(trf!("Hidden: {}", "已隐藏：{}", hidden)))
                        .small(),
                )
                .on_hover_text(tr("Show All (Unhide)"))
                .clicked()
            {
                app.show_all_hidden();
            }
        }
        // U2: module display removed (the Ribbon tab already shows it).
        if !compact {
            ui.separator();
            // M1: modeling / selection mode indicator (click toggles).
            let mode_label = if app.draw.modeling {
                trf!("Modeling: {}", "建模：{}", tr(app.draw.tool.label()))
            } else {
                tr("Selection").to_string()
            };
            if ui
                .add(
                    egui::Button::new(theme::body(mode_label))
                        .selected(app.draw.modeling)
                        .small(),
                )
                .on_hover_text(tr("Modeling / selection mode (M)"))
                .clicked()
            {
                app.toggle_modeling();
            }
        }
        if !medium {
            ui.separator();
            ui.label(theme::body(selection_summary(&app.selected)));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Unit / UCS switches are project edits (saved + undoable): locked during a run.
            let locked = app.edit_locked();
            super::jobs::locked_scope(ui, locked, |ui| super::nx::p2::status_units(app, ui));
            ui.separator();
            // Snap toggles (snap & views round).
            super::nx::snapview::status_buttons(app, ui);
        });
    });
}

/// Status-bar summary of the current multi-selection.
///
/// A single entity keeps the compact `N{id}` / `M{id}` form (unchanged
/// behaviour); a multi-selection reports counts, e.g. `3 nodes, 2 members`.
fn selection_summary(selection: &SelectionSet) -> String {
    match selection.single() {
        Some(SelectionState::Node(id)) => trf!("Selection: N{}", "选择：N{}", id.0),
        Some(SelectionState::Member(id)) => trf!("Selection: M{}", "选择：M{}", id.0),
        Some(SelectionState::Plate(id)) => trf!("Selection: plate P{}", "选择：板单元 P{}", id.0),
        Some(SelectionState::Solid(id)) => {
            trf!("Selection: solid S{}", "选择：实体单元 S{}", id.0)
        }
        _ if selection.is_empty() => "Selection: none".to_string(),
        _ => {
            let mut parts = Vec::new();
            let n = selection.node_count();
            if n > 0 {
                parts.push(trf!(
                    "{n} node{}",
                    "{n} 个节点{}",
                    if n == 1 || apus::i18n::is_zh() {
                        ""
                    } else {
                        "s"
                    }
                ));
            }
            let m = selection.member_count();
            if m > 0 {
                parts.push(trf!(
                    "{m} member{}",
                    "{m} 个构件{}",
                    if m == 1 || apus::i18n::is_zh() {
                        ""
                    } else {
                        "s"
                    }
                ));
            }
            let p = selection.plate_count();
            if p > 0 {
                parts.push(trf!(
                    "{p} plate{}",
                    "{p} 个板单元{}",
                    if p == 1 || apus::i18n::is_zh() {
                        ""
                    } else {
                        "s"
                    }
                ));
            }
            let sd = selection.solid_count();
            if sd > 0 {
                parts.push(trf!(
                    "{sd} solid{}",
                    "{sd} 个实体单元{}",
                    if sd == 1 || apus::i18n::is_zh() {
                        ""
                    } else {
                        "s"
                    }
                ));
            }
            trf!("Selection: {}", "选择：{}", parts.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apus::edit_model::EditModel;
    use apus::persistence;

    fn empty_app() -> ViewportApp {
        ViewportApp::new(
            persistence::AppSettings::default(),
            std::env::temp_dir().join("apus-unused-settings.json"),
            None,
        )
    }

    /// Run one headless frame of just the centre output dock.
    fn run_dock_frame(app: &mut ViewportApp, ctx: &egui::Context) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        crate::ui::discard_output(ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                show_output_dock(app, ui);
            });
        }));
    }

    /// Long status-bar names truncate by character, not byte.
    #[test]
    fn truncate_chars_caps_long_names() {
        assert_eq!(truncate_chars("DL", 16), "DL");
        assert_eq!(
            truncate_chars("组合桥演示模型名称很长很长", 6),
            "组合桥演示…"
        );
        assert_eq!(
            truncate_chars("Composite Bridge Demo", 18).chars().count(),
            18
        );
    }

    /// Every tab has a distinct, non-empty label and a glyph.
    #[test]
    fn tab_labels_are_distinct_and_complete() {
        assert_eq!(BottomTab::ALL.len(), 8);
        let labels: Vec<&str> = BottomTab::ALL.iter().map(|t| t.label()).collect();
        assert_eq!(
            labels,
            vec![
                "Messages",
                "Analysis Log",
                "Diagnostics",
                "History",
                "Tables",
                "AI Record",
                "Progress",
                "Table"
            ]
        );
        for tab in BottomTab::ALL {
            let _ = tab.icon();
            assert!(!tab_hint(tab).is_empty());
        }
        assert_eq!(BottomTab::default(), BottomTab::Problems);
    }

    /// The message stream splits cleanly into problems (warn/error) and the
    /// solver log (info): every message lands in exactly one bucket.
    #[test]
    fn messages_partition_into_problems_and_log() {
        let mut app = empty_app();
        app.messages.clear();
        app.messages.push(AppMessage::info("started"));
        app.messages.push(AppMessage::warning("stale"));
        app.messages.push(AppMessage::error("boom"));
        assert_eq!(problem_count(&app), 2);
        assert_eq!(error_count(&app), 1);
        assert_eq!(warning_count(&app), 1);
        let log = app.messages.iter().filter(|m| !is_problem(m)).count();
        assert_eq!(log, 1);
        assert_eq!(log + problem_count(&app), app.messages.len());
    }

    /// Switching the dock tab is pure view state: it must never touch the
    /// model, the selection or the analysis result.
    #[test]
    fn switching_dock_tab_does_not_mutate_state() {
        let mut app = empty_app();
        let mut model = EditModel::new();
        let a = model.add_node(0.0, 0.0, 0.0).unwrap();
        model.add_node(1.0, 0.0, 0.0).unwrap();
        app.project.load_model("t".into(), model);
        app.rebuild_scene();
        app.select_only(SelectionState::Node(a));
        let fingerprint = app.project.model.as_ref().unwrap().fingerprint();
        let selection = app.selected.clone();

        for tab in BottomTab::ALL {
            app.bottom_tab = tab;
            assert_eq!(
                app.project.model.as_ref().unwrap().fingerprint(),
                fingerprint
            );
            assert_eq!(app.selected, selection);
        }
        assert_eq!(app.selected.primary(), SelectionState::Node(a));
    }

    /// The Output dock body (now an egui_dock tab) draws every tab headlessly;
    /// a Table request shows Problems here (the Table has its own pane).
    #[test]
    fn output_dock_draws_every_tab() {
        let ctx = egui::Context::default();
        let mut app = empty_app();
        for tab in BottomTab::ALL {
            app.bottom_tab = tab;
            run_dock_frame(&mut app, &ctx);
            // U4a: Progress only exists while a job runs; with no job it
            // falls back to Messages instead of showing an empty tab.
            let expected = if tab == BottomTab::Progress {
                BottomTab::Problems
            } else {
                tab
            };
            assert_eq!(app.bottom_tab, expected);
        }
    }
}
