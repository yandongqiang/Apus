//! Preferences: the single settings dialog (U2 de-duplication).
//!
//! General / View / Render / Snap / Units / AI / Updates sections in
//! one dialog, reusing the existing settings bodies.  The former
//! standalone View Options / Render Quality / Snap Settings / Unit
//! System dialogs and the AI + update sections duplicated in About
//! were removed; their command ids stay and deep-link to the matching
//! section here.  Everything applies immediately and persists via
//! `persist_settings`, except Units (project setting, draft OK/Cancel,
//! one undo step — unchanged semantics).  The AI API key still lives
//! only in the local settings file, masked.

use apus::i18n::{Lang, tr};

use super::dock::DockableWindow;
use super::theme;
use crate::ViewportApp;

/// One Preferences section (deep-link target of the old commands).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefSection {
    General,
    View,
    Render,
    Snap,
    Units,
    Ai,
    Updates,
}

impl PrefSection {
    pub const ALL: [PrefSection; 7] = [
        PrefSection::General,
        PrefSection::View,
        PrefSection::Render,
        PrefSection::Snap,
        PrefSection::Units,
        PrefSection::Ai,
        PrefSection::Updates,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            PrefSection::General => "General",
            PrefSection::View => "View & Selection",
            PrefSection::Render => "Render",
            PrefSection::Snap => "Snap",
            PrefSection::Units => "Units (project)",
            PrefSection::Ai => "AI Assistant",
            PrefSection::Updates => "Updates",
        }
    }
}

impl ViewportApp {
    /// Open Preferences at `section` (single entry for every
    /// settings command deep link).
    pub(crate) fn open_preferences(&mut self, section: PrefSection) {
        self.preferences = Some(section);
    }
}

fn general_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    ui.label(theme::header(tr("Appearance")));
    ui.horizontal(|ui| {
        ui.label(tr("Theme"));
        if ui.selectable_label(app.dark_mode, tr("Dark")).clicked() {
            app.dark_mode = true;
        }
        if ui.selectable_label(!app.dark_mode, tr("Light")).clicked() {
            app.dark_mode = false;
        }
    });
    ui.horizontal(|ui| {
        ui.label(tr("Language"));
        for (lang, label) in [(Lang::Zh, "中文"), (Lang::En, "English")] {
            if ui
                .selectable_label(apus::i18n::lang() == lang, label)
                .clicked()
                && apus::i18n::lang() != lang
            {
                apus::i18n::set_lang(lang);
                app.language_setting = Some(lang.code().to_string());
                app.persist_settings();
                ui.ctx().request_repaint();
            }
        }
    });
    ui.separator();
    ui.label(theme::header(tr("Ribbon")));
    if ui
        .checkbox(
            &mut app.show_unimplemented,
            tr("Show unimplemented commands"),
        )
        .on_hover_text(tr(
            "Show the not-yet-implemented (placeholder) Ribbon entries; hidden by default",
        ))
        .changed()
    {
        app.persist_settings();
    }
    ui.separator();
    ui.label(theme::header(tr("Start page")));
    if ui
        .checkbox(
            &mut app.nav.show_start_page,
            tr("Show start page on launch"),
        )
        .changed()
    {
        app.persist_settings();
    }
    ui.horizontal(|ui| {
        ui.label(tr("Recent files kept"));
        let mut limit = app.nav.recent_limit as i64;
        if ui
            .add(egui::DragValue::new(&mut limit).range(1..=50))
            .changed()
        {
            app.nav.recent_limit = limit.clamp(1, 50) as usize;
            app.persist_settings();
        }
    });
    ui.separator();
    ui.label(theme::header(tr("Graphics backend")));
    ui.horizontal(|ui| {
        for (value, label) in [
            (None, tr("Default (wgpu)")),
            (Some("wgpu".to_string()), tr("wgpu")),
            (Some("glow".to_string()), tr("OpenGL (glow)")),
        ] {
            if ui
                .selectable_label(app.gpu_backend_setting == value, label)
                .clicked()
                && app.gpu_backend_setting != value
            {
                app.gpu_backend_setting = value;
                app.persist_settings();
            }
        }
    });
    ui.label(theme::small(tr("Applies at the next launch.")));
}

/// Draw the Preferences dialog when open.
pub fn show_window(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(mut section) = app.preferences else {
        return;
    };
    let mut open = true;
    let id = egui::Id::unique("preferences_dialog");
    egui::Window::new(tr("Preferences"))
        .id(id)
        .resizable(true)
        .default_width(theme::DIALOG_WIDTH_WIDE)
        .default_pos(egui::pos2(420.0, 120.0))
        .dockable(ctx, id, tr("Preferences"))
        .open(&mut open)
        .show_scrolled_ro(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(150.0);
                    for s in PrefSection::ALL {
                        if ui.selectable_label(section == s, tr(s.label())).clicked() {
                            section = s;
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| match section {
                    PrefSection::General => general_ui(app, ui),
                    PrefSection::View => {
                        super::view_options::settings_ui(app, ui);
                    }
                    PrefSection::Render => {
                        super::quality::settings_ui(app, ui);
                    }
                    PrefSection::Snap => super::nx::snapview::settings_ui(app, ui),
                    PrefSection::Units => super::nx::p2::unit_settings_ui(app, ui),
                    PrefSection::Ai => super::ai::show_settings_section(app, ui),
                    PrefSection::Updates => super::update::show_about_section(app, ui),
                });
            });
        });
    app.preferences = if open { Some(section) } else { None };
}
