//! Structural toolbox (yan 2026-12-23, placeholder round): a
//! standalone section-check entry point — axial tension /
//! compression, bending, shear, torsion, punching, local bearing,
//! stability and friends — independent of the current model.
//!
//! This round is the placeholder only: the dialog lists the
//! planned checks, every row is marked partial / not implemented
//! and its button is disabled.  No check formula exists yet, so
//! nothing here can be mistaken for a calculation.  Wired through
//! the ribbon (Apps › This App) and the command palette only.

use crate::ViewportApp;
use crate::ui::dock::DockableWindow;
use apus::i18n::tr;
use egui;

use super::super::theme;

/// Planned toolbox checks: (label, planned scope).  Labels reuse
/// existing i18n keys where the term already exists.
const CHECKS: &[(&str, &str)] = &[
    ("Axial tension", "steel / RC section, strength"),
    ("Axial compression", "steel / RC section, strength"),
    ("Bending", "steel / RC section, flexural strength"),
    ("Shear", "steel / RC section, shear strength"),
    ("Torsion", "combined torsion check"),
    ("Combined axial force and bending", "N-M interaction"),
    ("Punching shear", "slab / foundation punching"),
    ("Local bearing", "local compression under bearing"),
    ("Stability", "member buckling / overall stability"),
    ("Crack width", "RC serviceability"),
    ("Deflection", "member serviceability"),
];

impl ViewportApp {
    /// Open the structural toolbox dialog (ribbon / palette).
    pub(crate) fn open_toolbox(&mut self) {
        self.toolbox_open = true;
    }
}

pub fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    if !app.toolbox_open {
        return;
    }
    let mut open = true;
    let id = egui::Id::unique("nx_toolbox");
    egui::Window::new(tr("Structural Toolbox"))
        .id(id)
        .collapsible(true)
        .resizable(true)
        .default_width(560.0)
        .dockable(ctx, id, tr("Structural Toolbox"))
        .open(&mut open)
        .show_scrolled_ro(ctx, |ui| {
            ui.horizontal(|ui| {
                theme::section_head(ui, "Structural Toolbox");
                theme::partial_badge(ui);
            });
            ui.label(theme::small(tr(
                "Standalone section checks, independent of the current model. Placeholder: no check is implemented yet — the list below is the planned scope, to be filled in check by check. Nothing here calculates.",
            )));
            ui.separator();
            egui::Grid::new("toolbox_checks")
                .num_columns(4)
                .striped(true)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    for (label, scope) in CHECKS {
                        ui.label(theme::body(tr(label)));
                        ui.label(theme::small(tr(scope)));
                        theme::partial_badge(ui);
                        ui.add_enabled(false, egui::Button::new(tr("Calculate")));
                        ui.end_row();
                    }
                });
            ui.separator();
            ui.label(theme::small(tr(
                "Planned: pick a section (library or hand-entered), enter actions, get a clause-referenced check report; every code-derived coefficient GUI-editable with its verification status, as elsewhere in Apus.",
            )));
        });
    if !open {
        app.toolbox_open = false;
    }
}

/// Debug screenshot hook: `NX_TOOLBOX_DEMO=1` opens the toolbox.
#[cfg(debug_assertions)]
pub(crate) fn apply_demo(app: &mut ViewportApp) {
    if std::env::var("NX_TOOLBOX_DEMO").as_deref() == Ok("1") {
        app.open_toolbox();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_is_labelled_and_translated() {
        assert!(CHECKS.len() >= 8);
        for (label, scope) in CHECKS {
            assert!(!label.is_empty() && !scope.is_empty());
            assert!(
                apus::i18n::zh(label).is_some(),
                "missing zh for toolbox check {label:?}"
            );
            assert!(
                apus::i18n::zh(scope).is_some(),
                "missing zh for toolbox scope {scope:?}"
            );
        }
    }
}
