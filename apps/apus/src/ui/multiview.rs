//! Multi-viewport foundation (U4c1, yan P1 staging 2026-12-24).
//!
//! Single main window, preset 1 / 2 / 4 viewport layouts inside the
//! centre Workspace pane, draggable splitters.  Each viewport owns an
//! independent camera + display state (result mode, hidden sets,
//! section cut, plate / solid display); the model and the selection
//! set stay global and every viewport highlights the same selection.
//! Drawing / picking / box select happen only in the *active*
//! viewport (U4 decision 9); clicking another viewport activates it.
//!
//! State ownership: the app-level `camera` / `display` /
//! `plate_display` / `solid_display` fields remain the *active*
//! viewport's live state, so the ~568 existing readers (commands,
//! dialogs, Inspector, capture) keep acting on the active viewport
//! unchanged.  Inactive viewports keep a [`ViewState`] snapshot;
//! rendering one swaps its snapshot in, draws, and swaps back.
//! Per-view *result* selection and camera linkage are U4c2 — every
//! viewport shows the same active result here, only the display mode
//! differs, so stale detection / legend range / stage slider read
//! one consistent result (the stage slider itself lives in the
//! active viewport only).

use apus::camera::{Camera3D, StandardView};
use apus::display::{PlateDisplay, ResultDisplayState, SolidDisplay};

use crate::ViewportApp;

/// Preset viewport layouts (U4c1 P1).  Free splitting beyond the
/// presets is U4c2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewLayout {
    #[default]
    Single,
    /// Two viewports side by side.
    Two,
    /// 2 × 2 grid.
    Four,
}

impl ViewLayout {
    pub const fn count(self) -> usize {
        match self {
            ViewLayout::Single => 1,
            ViewLayout::Two => 2,
            ViewLayout::Four => 4,
        }
    }

    pub fn from_count(n: u8) -> Self {
        match n {
            2 => ViewLayout::Two,
            4 => ViewLayout::Four,
            _ => ViewLayout::Single,
        }
    }
}

/// One viewport's independent view state.
#[derive(Clone)]
pub struct ViewState {
    pub camera: Camera3D,
    pub display: ResultDisplayState,
    pub plate_display: PlateDisplay,
    pub solid_display: SolidDisplay,
}

impl ViewState {
    fn capture(app: &ViewportApp) -> Self {
        Self {
            camera: app.camera.clone(),
            display: app.display.clone(),
            plate_display: app.plate_display,
            solid_display: app.solid_display,
        }
    }

    /// Swap this snapshot with the app's live (active-view) state.
    fn swap_with_app(&mut self, app: &mut ViewportApp) {
        std::mem::swap(&mut self.camera, &mut app.camera);
        std::mem::swap(&mut self.display, &mut app.display);
        std::mem::swap(&mut self.plate_display, &mut app.plate_display);
        std::mem::swap(&mut self.solid_display, &mut app.solid_display);
    }
}

/// Splitter thickness (points) between viewports.
const SPLITTER: f32 = 5.0;
/// A viewport narrower than this still renders (legend / triad
/// degrade), it just cannot be shrunk further by dragging.
const MIN_VIEW: f32 = 120.0;

/// Rects of the viewports inside `rect` for `layout`, with splitter
/// fractions `fx` / `fy` (0..1, clamped so no viewport vanishes).
/// Pure: unit-tested, and the 1200 px four-view case degrades to
/// four small-but-usable rects instead of overflowing.
pub fn layout_rects(rect: egui::Rect, layout: ViewLayout, fx: f32, fy: f32) -> Vec<egui::Rect> {
    let clamp_f = |f: f32, total: f32| {
        let lo = ((MIN_VIEW + SPLITTER) / total.max(1.0)).min(0.45);
        f.clamp(lo, 1.0 - lo)
    };
    match layout {
        ViewLayout::Single => vec![rect],
        ViewLayout::Two => {
            let x = rect.min.x + (rect.width() - SPLITTER) * clamp_f(fx, rect.width());
            vec![
                egui::Rect::from_min_max(rect.min, egui::pos2(x, rect.max.y)),
                egui::Rect::from_min_max(egui::pos2(x + SPLITTER, rect.min.y), rect.max),
            ]
        }
        ViewLayout::Four => {
            let x = rect.min.x + (rect.width() - SPLITTER) * clamp_f(fx, rect.width());
            let y = rect.min.y + (rect.height() - SPLITTER) * clamp_f(fy, rect.height());
            vec![
                egui::Rect::from_min_max(rect.min, egui::pos2(x, y)),
                egui::Rect::from_min_max(
                    egui::pos2(x + SPLITTER, rect.min.y),
                    egui::pos2(rect.max.x, y),
                ),
                egui::Rect::from_min_max(
                    egui::pos2(rect.min.x, y + SPLITTER),
                    egui::pos2(x, rect.max.y),
                ),
                egui::Rect::from_min_max(egui::pos2(x + SPLITTER, y + SPLITTER), rect.max),
            ]
        }
    }
}

impl ViewportApp {
    /// Switch the preset layout.  Growing the layout seeds the new
    /// viewports from the active one, with standard orientations
    /// (2: Iso | Top; 4: Iso | Top / Front | Right) so the split is
    /// immediately useful; shrinking keeps the active viewport's
    /// state live and parks the rest for a later grow.
    pub fn set_view_layout(&mut self, layout: ViewLayout) {
        if layout == self.view_layout {
            return;
        }
        // Park the active state in its slot first.
        self.views[self.active_view] = ViewState::capture(self);
        let seeds = [
            StandardView::Iso,
            StandardView::Top,
            StandardView::Front,
            StandardView::Right,
        ];
        while self.views.len() < layout.count() {
            let mut v = ViewState::capture(self);
            v.camera.set_view(seeds[self.views.len().min(3)]);
            if let Some(scene) = &self.scene {
                let (min, max) = scene.bounding_box();
                v.camera.frame(min, max);
            }
            self.views.push(v);
        }
        self.view_layout = layout;
        if self.active_view >= layout.count() {
            self.active_view = 0;
        }
        // Restore the (possibly re-chosen) active viewport live.
        let mut active = self.views[self.active_view].clone();
        active.swap_with_app(self);
        self.views[self.active_view] = active;
    }

    /// Make viewport `idx` the active one (commands, toolbar,
    /// drawing and capture act on it from the next frame).
    pub fn activate_view(&mut self, idx: usize) {
        if idx == self.active_view || idx >= self.view_layout.count() {
            return;
        }
        self.views[self.active_view] = ViewState::capture(self);
        self.active_view = idx;
        let mut active = self.views[idx].clone();
        active.swap_with_app(self);
        self.views[idx] = active;
        // Transient interaction state belongs to the old viewport.
        self.box_select_start = None;
        self.hover_target = apus::selection::SelectionState::None;
    }
}

/// Draw the centre workspace: one viewport, or the preset split.
pub fn show(app: &mut ViewportApp, ui: &mut egui::Ui) {
    if app.view_layout == ViewLayout::Single {
        app.view_render_id = 0;
        app.view_interactive = true;
        super::frametime::timed("viewport", || super::viewport::show_viewport(app, ui));
        return;
    }
    let rect = ui.available_rect_before_wrap();
    let rects = layout_rects(rect, app.view_layout, app.view_split.0, app.view_split.1);
    // Clicking an inactive viewport activates it (the click itself
    // does not also pick — activation consumes it).
    let pointer = ui.input(|i| i.pointer.clone());
    if pointer.primary_pressed()
        && let Some(pos) = pointer.interact_pos()
        && let Some(idx) = rects.iter().position(|r| r.contains(pos))
        && idx != app.active_view
    {
        app.activate_view(idx);
    }
    for (idx, r) in rects.iter().enumerate() {
        let active = idx == app.active_view;
        app.view_render_id = idx as u32;
        app.view_interactive = active;
        if !active {
            // Swap the inactive snapshot in for its draw, back after.
            let mut v = app.views[idx].clone();
            v.swap_with_app(app);
            app.views[idx] = v;
        }
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(*r)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(*r);
        super::frametime::timed("viewport", || {
            super::viewport::show_viewport(app, &mut child)
        });
        if !active {
            let mut v = app.views[idx].clone();
            v.swap_with_app(app);
            app.views[idx] = v;
        }
        // Active viewport marker: a thin accent frame.  No titles or
        // counts inside viewports (U1 simplification stands).
        if active {
            let dark = ui.visuals().dark_mode;
            ui.painter().rect_stroke(
                r.shrink(1.0),
                0.0,
                egui::Stroke::new(2.0_f32, super::theme::accent(dark)),
                egui::StrokeKind::Inside,
            );
        }
    }
    app.view_interactive = true;
    app.view_render_id = app.active_view as u32;
    // Draggable splitters (drawn last, on top).
    splitter(app, ui, rect, true);
    if app.view_layout == ViewLayout::Four {
        splitter(app, ui, rect, false);
    }
}

/// One splitter handle: vertical (`vertical = true`, drags `fx`) or
/// horizontal (drags `fy`).
fn splitter(app: &mut ViewportApp, ui: &mut egui::Ui, rect: egui::Rect, vertical: bool) {
    let rects = layout_rects(rect, app.view_layout, app.view_split.0, app.view_split.1);
    let handle = if vertical {
        egui::Rect::from_min_max(
            egui::pos2(rects[0].max.x, rect.min.y),
            egui::pos2(rects[0].max.x + SPLITTER, rect.max.y),
        )
    } else {
        egui::Rect::from_min_max(
            egui::pos2(rect.min.x, rects[0].max.y),
            egui::pos2(rect.max.x, rects[0].max.y + SPLITTER),
        )
    };
    let resp = ui.interact(
        handle,
        egui::Id::unique(("view_splitter", vertical)),
        egui::Sense::drag(),
    );
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(if vertical {
            egui::CursorIcon::ResizeHorizontal
        } else {
            egui::CursorIcon::ResizeVertical
        });
        ui.painter()
            .rect_filled(handle, 0.0, ui.visuals().selection.bg_fill);
    }
    if resp.dragged()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        if vertical {
            app.view_split.0 =
                ((pos.x - rect.min.x) / (rect.width() - SPLITTER).max(1.0)).clamp(0.1, 0.9);
        } else {
            app.view_split.1 =
                ((pos.y - rect.min.y) / (rect.height() - SPLITTER).max(1.0)).clamp(0.1, 0.9);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: f32, h: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))
    }

    #[test]
    fn layout_rects_tile_without_overlap() {
        for layout in [ViewLayout::Single, ViewLayout::Two, ViewLayout::Four] {
            let rs = layout_rects(rect(680.0, 470.0), layout, 0.5, 0.5);
            assert_eq!(rs.len(), layout.count());
            for r in &rs {
                assert!(r.width() > 100.0 && r.height() > 100.0, "{layout:?} {r:?}");
            }
            for (i, a) in rs.iter().enumerate() {
                for b in &rs[i + 1..] {
                    assert!(!a.intersects(*b), "{layout:?} overlap {a:?} {b:?}");
                }
            }
        }
    }

    fn empty_app() -> ViewportApp {
        ViewportApp::new(
            apus::persistence::AppSettings::default(),
            std::env::temp_dir().join("apus-u4c1-test-settings.json"),
            None,
        )
    }

    /// Growing seeds standard orientations; activating a viewport
    /// swaps its camera/display live and parks the previous one —
    /// neither is lost, and shrinking back keeps the active state.
    #[test]
    fn activate_view_swaps_camera_and_display() {
        let mut app = empty_app();
        app.camera.set_view(StandardView::Front);
        app.set_view_layout(ViewLayout::Two);
        assert_eq!(app.views.len(), 2);
        assert!(app.camera.is_view(StandardView::Front), "active kept");
        assert!(app.views[1].camera.is_view(StandardView::Top), "seeded");
        app.display.show_grid = false;
        app.activate_view(1);
        assert!(app.camera.is_view(StandardView::Top));
        assert!(app.display.show_grid, "view 2 display is its own");
        app.camera.set_view(StandardView::Right);
        app.activate_view(0);
        assert!(app.camera.is_view(StandardView::Front));
        assert!(!app.display.show_grid, "view 1 display parked intact");
        app.set_view_layout(ViewLayout::Single);
        assert!(app.camera.is_view(StandardView::Front));
        app.set_view_layout(ViewLayout::Two);
        app.activate_view(1);
        assert!(
            app.camera.is_view(StandardView::Right),
            "parked view survives shrink/grow"
        );
    }

    /// 1200 px window: centre column ~680 px wide; four viewports
    /// degrade to small rects inside it, never overflow.
    #[test]
    fn four_views_at_1200px_stay_inside_the_centre() {
        let centre = rect(680.0, 470.0);
        for r in layout_rects(centre, ViewLayout::Four, 0.5, 0.5) {
            assert!(centre.contains_rect(r), "{r:?}");
            assert!(r.width() >= 300.0 && r.height() >= 200.0, "{r:?}");
        }
        // Extreme splitter fractions clamp instead of vanishing.
        for r in layout_rects(centre, ViewLayout::Four, 0.0, 1.0) {
            assert!(
                r.width() >= MIN_VIEW - 1.0 && r.height() >= MIN_VIEW - 1.0,
                "{r:?}"
            );
        }
    }
}
