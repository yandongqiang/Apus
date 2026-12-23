//! Ribbon deep-link positioning (U2 banner, U3a noise fix, U3b true
//! positioning for the head dialogs).
//!
//! A Ribbon click on one of several labels sharing a dialog records
//! a [`Hint`] stamped with the egui pass it was born on.  Head
//! dialogs insert [`section_anchor`] headings at the semantic block
//! for each label; the first matching anchor consumes the hint,
//! scrolls once (no per-frame scroll fighting the user's own
//! scrolling) and leaves a fading highlight, and the banner never
//! appears.  Labels without an anchor (non-head dialogs, explicit
//! result-table partials, or a head dialog whose section is absent
//! because the model is empty) keep the dismissible
//! "定位分节" banner — but only bound to a dialog that opened at or
//! after the click, so multi-label commands that open no dialog
//! (Local Axes, Delete Selection, module switches) cannot leak the
//! banner into an unrelated already-open dialog, and an unbound
//! hint expires by age regardless of whether a banner was drawn.

use super::commands::Command;
use super::nx::registry;
use super::theme;

/// Passes an unbound hint may live while its dialog opens (the
/// Ribbon and the dialogs draw in the same pass; docked-layout
/// discard passes add slack).  Anchored hints get the same window
/// to be consumed before the fallback banner may bind.
const HINT_GRACE_PASSES: u64 = 4;
/// Passes after which an anchored-but-unconsumed hint may fall
/// back to the banner (section absent, e.g. empty model).
const ANCHOR_FALLBACK_PASSES: u64 = 3;
/// Highlight fade duration after a successful定位 (seconds).
const HIGHLIGHT_SECONDS: f64 = 1.6;

#[derive(Clone, Debug)]
struct Hint {
    label: String,
    section: String,
    anchor: Option<&'static str>,
    born_frame: u64,
    bound_dialog: Option<egui::Id>,
    shown_frame: Option<u64>,
}

#[derive(Clone, Debug)]
struct Highlight {
    key: String,
    label: String,
    until: f64,
}

#[derive(Clone, Copy, Debug)]
struct CurrentDialog {
    id: egui::Id,
    first_seen: u64,
    frame: u64,
}

fn hint_id() -> egui::Id {
    egui::Id::unique("nx_deep_link_hint")
}

fn highlight_id() -> egui::Id {
    egui::Id::unique("nx_deep_link_highlight")
}

fn current_dialog_id() -> egui::Id {
    egui::Id::unique("nx_deep_link_current_dialog")
}

fn load_hint(ctx: &egui::Context) -> Option<Hint> {
    ctx.data(|d| d.get_temp(hint_id()))
}

fn store_hint(ctx: &egui::Context, hint: Hint) {
    ctx.data_mut(|d| d.insert_temp(hint_id(), hint));
}

/// Record a deep-link hint for a Ribbon click.  `label` is the
/// clicked Ribbon label (anchor lookup key), `section` the text
/// the banner shows (explicit `.section()` or the label itself).
pub fn set_hint(ctx: &egui::Context, cmd: Command, label: &str, section: &str) {
    store_hint(
        ctx,
        Hint {
            label: label.to_string(),
            section: section.to_string(),
            anchor: registry::deep_link_anchor(cmd, label),
            born_frame: ctx.cumulative_pass_nr(),
            bound_dialog: None,
            shown_frame: None,
        },
    );
}

/// Drop any pending hint (single-label command clicked).
pub fn clear_hint(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Hint>(hint_id()));
}

/// Whether `hint` is stale at pass `frame`: a bound banner whose
/// dialog stopped drawing it (closed), or an unbound hint whose
/// dialog never opened (no-dialog command) — age-based, whether
/// or not a banner was ever drawn.
fn hint_expired(hint: &Hint, frame: u64) -> bool {
    match hint.shown_frame {
        Some(shown) => frame > shown + 1,
        None => frame > hint.born_frame + HINT_GRACE_PASSES,
    }
}

/// Clear stale hints / highlights.  Called at the start of each
/// app pass, before the Ribbon can set a fresh hint.
pub fn expire(ctx: &egui::Context) {
    let frame = ctx.cumulative_pass_nr();
    if let Some(hint) = load_hint(ctx)
        && hint_expired(&hint, frame)
    {
        clear_hint(ctx);
    }
    let now = ctx.input(|i| i.time);
    let highlight: Option<Highlight> = ctx.data(|d| d.get_temp(highlight_id()));
    if highlight.is_some_and(|h| now > h.until) {
        ctx.data_mut(|d| d.remove::<Highlight>(highlight_id()));
    }
}

/// Note the dialog about to draw (called from
/// `DockableWindow::dockable`, right before `show_scrolled*`), so
/// the banner can tell a dialog opened by this click
/// (`first_seen >= hint.born_frame`) from one that was already
/// open and must not inherit the hint.
pub fn note_dialog(ctx: &egui::Context, id: egui::Id, first_seen: u64) {
    // Read the pass number before taking the data write lock:
    // `cumulative_pass_nr` reads the same context lock and would
    // deadlock nested inside `data_mut`.
    let frame = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        d.insert_temp(
            current_dialog_id(),
            CurrentDialog {
                id,
                first_seen,
                frame,
            },
        )
    });
}

/// Whether the banner may draw in `current` at pass `frame`.
fn banner_visible(hint: &Hint, current: CurrentDialog, frame: u64) -> bool {
    if current.frame != frame {
        return false;
    }
    if let Some(bound) = hint.bound_dialog {
        return bound == current.id;
    }
    if current.first_seen < hint.born_frame {
        // Already open before the click: never inherit the hint
        // (no-dialog multi-label commands leak exactly here).
        return false;
    }
    // Anchored hints normally consume in the dialog body this
    // pass; only fall back to the banner once that clearly did
    // not happen (section absent), so success shows no banner.
    hint.anchor.is_none() || frame >= hint.born_frame + ANCHOR_FALLBACK_PASSES
}

/// Draw the dismissible section banner inside a dialog, when this
/// dialog is the one the hint belongs to.  Called by the dock
/// scroll wrapper before the body.
pub fn banner(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let frame = ctx.cumulative_pass_nr();
    let Some(mut hint) = load_hint(&ctx) else {
        return;
    };
    let current: Option<CurrentDialog> = ctx.data(|d| d.get_temp(current_dialog_id()));
    let Some(current) = current else {
        return;
    };
    if !banner_visible(&hint, current, frame) || hint.shown_frame == Some(frame) {
        return;
    }
    hint.bound_dialog = Some(current.id);
    hint.shown_frame = Some(frame);
    store_hint(&ctx, hint.clone());
    ui.horizontal(|ui| {
        ui.label(
            theme::small(apus::trf!(
                "Section: {}",
                "定位分节：{}",
                apus::i18n::trs(&hint.section)
            ))
            .color(theme::accent(ui.visuals().dark_mode)),
        );
        if ui.small_button("\u{2715}").clicked() {
            clear_hint(&ctx);
        }
    });
    ui.separator();
}

/// A dialog section heading that doubles as a deep-link anchor.
///
/// `keys` are the registry anchor keys whose semantic block starts
/// here (several labels may share one block); `generic_label` is
/// the heading shown when no deep link targets this block.  On a
/// match the heading takes the clicked label, scrolls to the top
/// of the dialog scroll area exactly once, consumes the hint and
/// highlights with a fading accent wash.  A parked docked dialog
/// (drawn far off-screen) does not consume the hint.
pub fn section_anchor(ui: &mut egui::Ui, generic_label: &str, keys: &[&str]) {
    let ctx = ui.ctx().clone();
    let now = ui.input(|i| i.time);
    let hint = load_hint(&ctx);
    let matched = hint
        .as_ref()
        .filter(|h| h.anchor.is_some_and(|k| keys.contains(&k)));
    let highlight: Option<Highlight> = ctx.data(|d| d.get_temp(highlight_id()));
    let highlighted = highlight
        .as_ref()
        .filter(|h| keys.contains(&h.key.as_str()) && now <= h.until);
    let label = matched
        .map(|h| h.label.as_str())
        .or_else(|| highlighted.map(|h| h.label.as_str()))
        .unwrap_or(generic_label);
    let alpha = if matched.is_some() {
        72
    } else if let Some(h) = highlighted {
        let frac = ((h.until - now) / HIGHLIGHT_SECONDS).clamp(0.0, 1.0);
        (72.0 * frac) as u8
    } else {
        0
    };
    let width = ui.available_width().max(0.0);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width, theme::ROW_HEIGHT), egui::Sense::hover());
    if alpha > 0 {
        ui.painter().rect_filled(
            rect,
            4.0,
            theme::accent_alpha(ui.visuals().dark_mode, alpha),
        );
        ctx.request_repaint();
    }
    let color = if alpha > 0 {
        theme::accent(ui.visuals().dark_mode)
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().text(
        rect.left_center() + egui::vec2(4.0, 0.0),
        egui::Align2::LEFT_CENTER,
        apus::i18n::trs(label),
        egui::FontId::new(
            theme::TEXT_BODY,
            egui::FontFamily::Name(theme::BOLD_FAMILY.into()),
        ),
        color,
    );
    if let Some(hint) = matched {
        if rect.max.x < 0.0 {
            // Parked docked dialog: wait until it is selected.
            return;
        }
        // Keep the horizontal range at the visible clip so a
        // docked (both-axes) scroll area does not drift sideways.
        let scroll_rect = egui::Rect::from_x_y_ranges(ui.clip_rect().x_range(), rect.y_range());
        ui.scroll_to_rect_animation(
            scroll_rect,
            Some(egui::Align::Min),
            egui::style::ScrollAnimation::none(),
        );
        clear_hint(&ctx);
        ctx.data_mut(|d| {
            d.insert_temp(
                highlight_id(),
                Highlight {
                    key: hint.anchor.unwrap_or_default().to_string(),
                    label: hint.label.clone(),
                    until: now + HIGHLIGHT_SECONDS,
                },
            )
        });
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hint(anchor: Option<&'static str>, born: u64) -> Hint {
        Hint {
            label: "Ground Acceleration".into(),
            section: "Ground Acceleration".into(),
            anchor,
            born_frame: born,
            bound_dialog: None,
            shown_frame: None,
        }
    }

    #[test]
    fn unbound_hint_expires_by_age_without_banner() {
        // No-dialog command: never shown, still expires.
        let h = hint(None, 10);
        assert!(!hint_expired(&h, 10 + HINT_GRACE_PASSES));
        assert!(hint_expired(&h, 11 + HINT_GRACE_PASSES));
        // Bound banner: lives while drawn, expires after close.
        let mut h = hint(None, 10);
        h.shown_frame = Some(40);
        assert!(!hint_expired(&h, 41));
        assert!(hint_expired(&h, 42));
    }

    #[test]
    fn banner_binds_only_to_dialog_opened_by_click() {
        let id = egui::Id::unique("dlg");
        let existing = CurrentDialog {
            id,
            first_seen: 5,
            frame: 10,
        };
        let opened = CurrentDialog {
            id,
            first_seen: 10,
            frame: 10,
        };
        // Partial hint: existing dialog never inherits it.
        assert!(!banner_visible(&hint(None, 10), existing, 10));
        assert!(banner_visible(&hint(None, 10), opened, 10));
        // Anchored hint: no banner while the anchor can consume,
        // fallback banner only after the grace passes.
        let anchored = hint(Some("k"), 10);
        assert!(!banner_visible(&anchored, opened, 10));
        assert!(!banner_visible(&anchored, opened, 12));
        let later = 10 + ANCHOR_FALLBACK_PASSES;
        assert!(banner_visible(
            &anchored,
            CurrentDialog {
                frame: later,
                ..opened
            },
            later
        ));
        assert!(!banner_visible(
            &anchored,
            CurrentDialog {
                frame: later,
                ..existing
            },
            later
        ));
        // Bound banner stays on its dialog only.
        let mut bound = hint(None, 10);
        bound.bound_dialog = Some(id);
        assert!(banner_visible(&bound, existing, 10));
        let other = CurrentDialog {
            id: egui::Id::unique("other"),
            first_seen: 10,
            frame: 10,
        };
        assert!(!banner_visible(&bound, other, 10));
    }

    #[test]
    fn anchor_consumes_hint_once_and_highlights() {
        let ctx = egui::Context::default();
        set_hint(
            &ctx,
            Command::AnalysisRound(super::super::nx::analysis::AnalysisTool::TimeHistory),
            "Ground Acceleration",
            "Ground Acceleration",
        );
        assert!(load_hint(&ctx).is_some());
        // Regression: note_dialog must not read the pass number
        // inside the data write lock (context-lock deadlock).
        note_dialog(&ctx, egui::Id::unique("dlg"), 0);
        let run = |ctx: &egui::Context| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(800.0, 600.0),
                )),
                ..Default::default()
            };
            input.time = Some(1.0);
            let out = ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for _ in 0..40 {
                            ui.label("filler");
                        }
                        section_anchor(
                            ui,
                            "Ground Acceleration",
                            &["analysis.time_history.ground"],
                        );
                        for _ in 0..40 {
                            ui.label("filler");
                        }
                    });
                });
            });
            crate::ui::discard_output(out);
        };
        run(&ctx);
        assert!(load_hint(&ctx).is_none(), "anchor consumed the hint");
        let highlight: Option<Highlight> = ctx.data(|d| d.get_temp(highlight_id()));
        assert_eq!(
            highlight.map(|h| h.key),
            Some("analysis.time_history.ground".to_string())
        );
        // Second pass: highlight only, nothing re-consumes.
        run(&ctx);
        assert!(load_hint(&ctx).is_none());
    }
}
