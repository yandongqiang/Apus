//! Thin view toolbar under the Ribbon (U1 model-window simplification).
//!
//! The seven standard views, Fit, zoom-to-selection and the perspective
//! toggle used to live as tabs + a view cube inside the viewport; they
//! now sit on one always-visible row under the Ribbon (both shells),
//! MIDAS-style.  Standard-view buttons rotate only — Fit is its own
//! button, matching the 1–7 shortcut behaviour.

use apus::camera::StandardView;
use apus::i18n::{tr, trs};

use super::commands::Command;
use super::{lucide, theme};
use crate::ViewportApp;

/// Lucide glyph per standard view.
fn view_icon(view: StandardView) -> &'static str {
    match view {
        StandardView::Iso => "box",
        StandardView::Front => "square",
        StandardView::Back => "square-dashed",
        StandardView::Left => "panel-left",
        StandardView::Right => "panel-right",
        StandardView::Top => "layout-grid",
        StandardView::Bottom => "grid-3x3",
        _ => "box",
    }
}

/// One icon+label toolbar button; `selected` highlights, `enabled`
/// greys out.  Returns true when clicked.
fn tool_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    selected: bool,
    enabled: bool,
    hover: &str,
) -> bool {
    let dark = ui.visuals().dark_mode;
    let fg = if !enabled {
        ui.visuals().weak_text_color()
    } else if selected {
        theme::on_accent(dark)
    } else {
        ui.visuals().text_color()
    };
    let text = egui::RichText::new(label).size(12.0).color(fg);
    let mut button = match lucide::image(icon, fg, 15.0) {
        Some(img) => egui::Button::image_and_text(img, text),
        None => egui::Button::new(text),
    };
    if selected {
        button = button.fill(theme::accent(dark));
    } else {
        button = button.frame(false);
    }
    ui.add_enabled(
        enabled,
        button.min_size(egui::vec2(0.0, theme::ROW_HEIGHT - 2.0)),
    )
    .on_hover_text(hover)
    .clicked()
}

/// Draw the view toolbar as a top panel (called after the Ribbon /
/// classic menu, before the update banner).
pub fn show_view_toolbar(app: &mut ViewportApp, root: &mut egui::Ui) {
    egui::Panel::top("view_toolbar").show(root, |ui| {
        egui::ScrollArea::horizontal()
            .id_salt("view_toolbar_scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for view in StandardView::ALL_SEVEN {
                        let cmd = Command::StandardView(view);
                        let hover = match cmd.shortcut() {
                            Some(k) => format!("{} ({k})", trs(view.label())),
                            None => trs(view.label()).to_string(),
                        };
                        if tool_button(
                            ui,
                            view_icon(view),
                            trs(view.label()),
                            app.camera.is_view(view),
                            true,
                            &hover,
                        ) {
                            app.execute_command(cmd, ui.ctx());
                        }
                    }
                    ui.separator();
                    if tool_button(
                        ui,
                        "frame",
                        tr("Fit"),
                        false,
                        app.command_is_enabled(Command::Fit),
                        &format!("{} (F)", tr("Fit")),
                    ) {
                        app.execute_command(Command::Fit, ui.ctx());
                    }
                    if tool_button(
                        ui,
                        "scan",
                        tr("Zoom to Selection"),
                        false,
                        app.command_is_enabled(Command::ZoomSelection),
                        &format!("{} (Shift+F)", tr("Zoom to Selection")),
                    ) {
                        app.execute_command(Command::ZoomSelection, ui.ctx());
                    }
                    ui.separator();
                    // U4c1 preset multi-viewport layouts (1 / 2 / 4);
                    // free splits highlight none of them.
                    for (n, icon) in [(1u8, "square"), (2, "panel-left"), (4, "layout-grid")] {
                        let label = n.to_string();
                        if tool_button(
                            ui,
                            icon,
                            &label,
                            app.view_tree.preset()
                                == Some(super::multiview::ViewLayout::from_count(n)),
                            true,
                            tr(match n {
                                2 => "Two Viewports",
                                4 => "Four Viewports",
                                _ => "Single Viewport",
                            }),
                        ) {
                            app.execute_command(Command::ViewLayout(n), ui.ctx());
                        }
                    }
                    // U4c2 linkage toggles (multi-viewport only).
                    if tool_button(
                        ui,
                        "link",
                        tr("Camera Link"),
                        app.view_prefs.camera_link,
                        app.view_count() > 1,
                        tr("Link viewport cameras (all viewports follow the active one)"),
                    ) {
                        app.execute_command(Command::ToggleCameraLink, ui.ctx());
                    }
                    if tool_button(
                        ui,
                        "palette",
                        tr("Legend Link"),
                        app.view_prefs.legend_link,
                        app.view_count() > 1,
                        tr("Link legend ranges across viewports (shared colour scale)"),
                    ) {
                        app.execute_command(Command::ToggleLegendLink, ui.ctx());
                    }
                    ui.separator();
                    if tool_button(
                        ui,
                        "rotate-3d",
                        tr("Perspective"),
                        app.view_prefs.perspective,
                        true,
                        tr("Perspective projection"),
                    ) {
                        app.execute_command(Command::TogglePerspective, ui.ctx());
                    }
                });
            });
    });
}
