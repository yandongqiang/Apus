//! Left-hand **Project** panel (Zed-like).
//!
//! Under the Tree Menu tabs sits the "Project file" path section
//! (open / save) and the **Model Explorer** summary (U3a, yan
//! 2026-12-23): counts and categories only — node / element counts,
//! material IDs, section types — never per-entity data.  Right-click
//! a row (or double-click it) to open the corresponding centre table
//! tab for the details; material / section rows also double-click
//! into their edit dialog via the context menu's table route.
//!
//! The panel is collapsible; its width is preserved when reopened through the
//! shared layout-preset mechanism (Phase P7-3 / 159-B).

use egui;

use apus::edit_model::EditModel;

use super::layout;
use super::nx::panes::TableKind;
use super::theme;
use crate::ViewportApp;
use apus::i18n::tr;

/// Draw the left Project panel.
pub fn show_model_tree(app: &mut ViewportApp, root: &mut egui::Ui) {
    let ctx = &root.ctx().clone();
    // A collapsed panel is not created at all, so the viewport reclaims its
    // space with no residual gap (matching the right / bottom panels).
    if app.left_panel_collapsed {
        return;
    }
    // GUI optimisation round: the tree is an egui_dock tab now; its size
    // comes from the dock layout (`ui::dock`), not a side panel.
    (|ui: &mut egui::Ui| {
        // U3a: no in-panel "Tree Menu" title — the dock tab already
        // says it (duplicate title layer removed).
        // MIDAS Civil NX Tree Menu tabs (Menu / Tables / Group / Works).
        super::nx::panes::tree_tabs(app, ui);
        ui.separator();
        if app.tree_tab != super::nx::panes::TreeTab::Works {
            super::nx::panes::tree_tab_body(app, ui);
            return;
        }

        // File controls are drawn *above* the scrolling summary so they
        // are always visible.
        project_file_section(app, ui);
        ui.separator();
        // Section head, not a second panel title (U3a §3).
        theme::section_head(ui, "Model Explorer");

        let mut open: Option<TableKind> = None;
        let mut edit_prop: Option<super::nx::p3::PropDrag> = None;
        if let Some(model) = app.project.model.as_ref() {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    summary(ui, model, &mut open, &mut edit_prop);
                });
        } else {
            ui.label(tr("No model loaded"));
        }
        if let Some(kind) = open {
            app.open_table(kind);
        }
        if let Some(what) = edit_prop {
            app.edit_prop(what);
        }

        // Publish the live panel width for layout-preset persistence
        // (Phase P7-3 C2).  `ui.max_rect()` is the panel's *inner* rect;
        // add the frame's inner margin back to recover the outer width.
        let margin = egui::Frame::side_top_panel(ui.style()).inner_margin;
        layout::publish_tree_width(
            ctx,
            ui.max_rect().width() + (margin.left + margin.right) as f32,
        );
    })(root);
}

/// One summary row: label left, count right, hover fill.  The caller
/// attaches the right-click table menu / double-click handling.
fn summary_row(ui: &mut egui::Ui, label: &str, value: &str, indent: f32) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if resp.hovered() {
            painter.rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let color = ui.visuals().text_color();
        let g = painter.layout_no_wrap(
            label.to_owned(),
            egui::FontId::proportional(theme::TEXT_BODY),
            color,
        );
        painter.galley(
            egui::pos2(
                rect.left() + 4.0 + indent,
                rect.center().y - g.size().y * 0.5,
            ),
            g,
            color,
        );
        if !value.is_empty() {
            let weak = ui.visuals().weak_text_color();
            let g = painter.layout_no_wrap(
                value.to_owned(),
                egui::FontId::monospace(theme::TEXT_MONO),
                weak,
            );
            painter.galley(
                egui::pos2(
                    rect.right() - 4.0 - g.size().x,
                    rect.center().y - g.size().y * 0.5,
                ),
                g,
                weak,
            );
        }
    }
    resp.on_hover_text(tr("Right-click to open the table for details"))
}

/// Attach the right-click "Open table" menu (+ double-click) to a row.
fn table_row(resp: egui::Response, kind: TableKind, open: &mut Option<TableKind>) {
    if resp.double_clicked() {
        *open = Some(kind);
    }
    resp.context_menu(|ui| {
        if ui.button(tr("Open table")).clicked() {
            *open = Some(kind);
            ui.close();
        }
    });
}

/// Model Explorer summary (U3a): counts / categories only.  Detailed
/// per-entity data lives in the centre table tabs (right-click a row).
fn summary(
    ui: &mut egui::Ui,
    model: &EditModel,
    open: &mut Option<TableKind>,
    edit_prop: &mut Option<super::nx::p3::PropDrag>,
) {
    let plates = model.plates().plates.len();
    let solids = model.solids().solids.len();
    let elements = model.n_members() + plates + solids;
    table_row(
        summary_row(ui, tr("Nodes"), &model.n_nodes().to_string(), 0.0),
        TableKind::Node,
        open,
    );
    table_row(
        summary_row(ui, tr("Elements"), &elements.to_string(), 0.0),
        TableKind::Element,
        open,
    );
    if plates > 0 {
        table_row(
            summary_row(ui, tr("Plates"), &plates.to_string(), 14.0),
            TableKind::Element,
            open,
        );
    }
    if solids > 0 {
        table_row(
            summary_row(ui, tr("Solids"), &solids.to_string(), 14.0),
            TableKind::Element,
            open,
        );
    }
    table_row(
        summary_row(ui, tr("Supports"), &model.supports().len().to_string(), 0.0),
        TableKind::Support,
        open,
    );
    table_row(
        summary_row(ui, tr("Load cases"), &model.n_load_cases().to_string(), 0.0),
        TableKind::LoadCase,
        open,
    );
    // Materials: IDs + kinds only (yan: 材料编号）.
    table_row(
        summary_row(
            ui,
            tr("Materials"),
            &model.materials().len().to_string(),
            0.0,
        ),
        TableKind::MaterialLib,
        open,
    );
    for m in model.materials() {
        let n = model.members_with_material(m.id).len();
        let label = format!(
            "{} \u{00b7} {} \u{00b7} {}",
            m.id.0,
            m.name,
            tr(m.kind.label())
        );
        let resp = summary_row(ui, &label, &n.to_string(), 14.0);
        if resp.double_clicked() {
            *edit_prop = Some(super::nx::p3::PropDrag::Material(m.id));
        }
        resp.context_menu(|ui| {
            if ui.button(tr("Open table")).clicked() {
                *open = Some(TableKind::MaterialLib);
                ui.close();
            }
        });
    }
    // Sections: IDs + types only (yan: 截面种类）.
    table_row(
        summary_row(ui, tr("Sections"), &model.sections().len().to_string(), 0.0),
        TableKind::SectionLib,
        open,
    );
    for sec in model.sections() {
        let n = model.members_with_section(sec.id).len();
        let label = format!(
            "{} \u{00b7} {} \u{00b7} {}",
            sec.id.0,
            sec.name,
            tr(sec.shape.type_label())
        );
        let resp = summary_row(ui, &label, &n.to_string(), 14.0);
        if resp.double_clicked() {
            *edit_prop = Some(super::nx::p3::PropDrag::Section(sec.id));
        }
        resp.context_menu(|ui| {
            if ui.button(tr("Open table")).clicked() {
                *open = Some(TableKind::SectionLib);
                ui.close();
            }
        });
    }
    if !model.tapered_groups().is_empty() {
        table_row(
            summary_row(
                ui,
                tr("Tapered Groups"),
                &model.tapered_groups().len().to_string(),
                0.0,
            ),
            TableKind::Element,
            open,
        );
    }
}

/// File path / open / save controls, pinned to the top of the browser so they
/// are always visible.
///
/// A dead-ended **Open** / **Save** (no usable path) raises
/// [`ViewportApp::focus_project_path`]; the section is then forced open and its
/// field focused, so the command guides the user to type a path instead of
/// erroring.  The flag is only cleared once the field has actually been drawn
/// and focused — the header's open *animation* can delay the body by a frame —
/// and a request raised by a button inside this section survives to the next
/// frame.
fn project_file_section(app: &mut ViewportApp, ui: &mut egui::Ui) {
    let text = super::theme::TextPalette::for_theme(app.dark_mode);
    let reveal = app.focus_project_path;
    egui::CollapsingHeader::new(tr("Project file"))
        .default_open(false)
        .open(reveal.then_some(true))
        .show(ui, |ui| {
            ui.label(tr("File path:"));
            let response = ui.add(
                egui::TextEdit::singleline(&mut app.file_path_input)
                    .hint_text(tr("path to a .saproject file")),
            );
            if app.focus_project_path {
                response.request_focus();
                // Consumed only now that the field is really on screen.
                app.focus_project_path = false;
            }
            ui.horizontal(|ui| {
                if ui.button(tr("Open")).clicked() {
                    app.request_open();
                }
                if ui.button(tr("Save")).clicked() {
                    app.do_save();
                }
                if ui.button(tr("Save As")).clicked() {
                    app.do_save_as();
                }
            });
            if app.is_dirty() {
                ui.label(egui::RichText::new(tr("\u{26a0} Unsaved changes")).color(text.stale));
            } else if app.project_path.is_some() {
                ui.label(egui::RichText::new(tr("\u{2713} Saved")).color(text.ok));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use apus::persistence;

    fn app() -> ViewportApp {
        ViewportApp::new(
            persistence::AppSettings::default(),
            std::env::temp_dir().join("apus-unused-settings.json"),
            None,
        )
    }

    /// Run one headless frame of the left panel.
    fn frame(app: &mut ViewportApp, ctx: &egui::Context) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        };
        crate::ui::discard_output(ctx.run_ui(input, |root| {
            show_model_tree(app, root);
        }));
    }

    #[test]
    fn reveal_expands_and_focuses_the_project_file_field() {
        let mut app = app();
        app.focus_project_path = true;
        let ctx = egui::Context::default();
        // The section animates open, so the field only appears a few frames
        // after the request; the flag is cleared exactly when it is focused.
        for _ in 0..30 {
            frame(&mut app, &ctx);
            if !app.focus_project_path {
                break;
            }
        }
        assert!(
            !app.focus_project_path,
            "the reveal request must be consumed once the field is drawn"
        );
        assert!(
            ctx.memory(|m| m.focused().is_some()),
            "the revealed path field must take keyboard focus"
        );
    }
}
