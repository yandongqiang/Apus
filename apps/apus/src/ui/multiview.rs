//! Multi-viewport workspace (U4c1 P1 + U4c2 P2, yan staging
//! 2026-12-24).
//!
//! Single main window; the centre Workspace pane splits into
//! viewports by a recursive split tree.  The 1 / 2 / 4 presets
//! (U4c1) build fixed trees; U4c2 adds free splitting (split the
//! active viewport right / down, close it, cap GUI-editable),
//! camera linkage, per-viewport result selection for side-by-side
//! comparison, legend-range linkage (decision 10, default on),
//! layout save / restore in the settings file, and workspace
//! presets (modeling / analysis / design / results).
//!
//! State ownership (unchanged from U4c1, extended): the app-level
//! `camera` / `display` / `plate_display` / `solid_display` fields
//! and the project's displayed-result selection are the *active*
//! viewport's live state, so the existing readers (commands,
//! dialogs, Inspector, status bar, capture, tables, AI) keep
//! acting on the active viewport unchanged.  Inactive viewports
//! keep a [`ViewState`] snapshot; rendering one swaps its snapshot
//! in — including its result selection via
//! `Project::exchange_result_selection`, which does not bump the
//! result generation, so geometry-cache keys stay stable — draws,
//! and swaps back.  The model and the selection set stay global;
//! drawing / picking / box select happen only in the active
//! viewport (decision 9); clicking another viewport activates it.
//!
//! P3a floating windows: a floating viewport is a leaf outside
//! the split tree, hosted in its own OS window through an egui
//! immediate child viewport (`show_floating_windows`, called at
//! the end of the root pass).  Same swap sequence, same
//! `show_viewport` (vertical legend / bottom-left triad / no
//! in-viewport text come for free); native OS decorations
//! (partial: the root window keeps its custom title bar).
//! Floating views occupy `views` indices and share the
//! GUI-editable `max_viewports` cap with the tree.  P3b extends
//! camera / legend linkage, result reconcile and Next/Previous
//! cycling over `all_view_indices` (tree leaves + floating), and
//! persists floating windows in the additive `floating_views`
//! settings key (geometry + active mark; viewport state lives in
//! the `multiview` key's views), reopening them on startup with
//! per-window off-screen rescue.  Immediate hosting couples
//! repaint: orbiting a floating window repaints the root UI too
//! (partial, not independent rendering).
//!
//! Result-state audit (U4c2): legend ranges read the drawn
//! viewport's mesh (plus the linked union range when on); the
//! stage slider lives only in the active viewport and drives its
//! selection; Inspector / status bar / capture / tables read the
//! project selection outside the draw swap, i.e. the active
//! viewport's result.  Stale results are hidden in every viewport
//! (Policy A in `Project::analysis_result`), so views can never
//! silently show one current and one stale result.  The PP4a diff
//! cloud and B1a soil-pressure cloud still follow the active
//! viewport's result in every viewport (partial, as in U4c1).

use std::collections::HashMap;

use apus::app_state::{ActiveResult, AppMessage};
use apus::camera::{Camera3D, StandardView};
use apus::display::{PlateDisplay, ResultDisplayState, ResultViewMode, SolidDisplay};
use apus::edit_model::LoadCaseId;
use apus::trf;
use structural_analysis::FrameAnalysisResult3D;

use crate::ViewportApp;

#[cfg(test)]
use apus::multiview::MIN_VIEW;
use apus::multiview::{SPLITTER, clamp_frac};
pub use apus::multiview::{
    SavedFloatingView, SavedMultiView, SavedView, SplitNode, ViewLayout, sanitized_floating_views,
};

/// Rects of the viewports inside `rect` for a preset `layout`
/// (kept for the U4c1 tests / callers).
pub fn layout_rects(rect: egui::Rect, layout: ViewLayout, fx: f32, fy: f32) -> Vec<egui::Rect> {
    let mut tree = layout.tree();
    if let SplitNode::Split { frac, a, b, .. } = &mut tree {
        match layout {
            ViewLayout::Two => *frac = fx,
            ViewLayout::Four => {
                *frac = fy;
                for child in [a, b] {
                    if let SplitNode::Split { frac, .. } = &mut **child {
                        *frac = fx;
                    }
                }
            }
            ViewLayout::Single => {}
        }
    }
    let mut out = Vec::new();
    tree.rects(rect, &mut out);
    out.into_iter().map(|(_, r)| r).collect()
}

/// One viewport's independent view state.
pub struct ViewState {
    pub camera: Camera3D,
    pub display: ResultDisplayState,
    pub plate_display: PlateDisplay,
    pub solid_display: SolidDisplay,
    /// This viewport's displayed result (U4c2 comparison).  The
    /// active viewport's live selection is the project's; this
    /// mirrors it while active and parks it while inactive.
    pub result: (ActiveResult, u32),
    /// This viewport's materialised construction-stage result slot
    /// (swapped with the project's slot on draw / activation, so
    /// two stage steps can show side by side).  The active
    /// viewport's slot lives in the project; this is `None` then.
    pub stage_slot: Option<(u32, FrameAnalysisResult3D)>,
}

impl ViewState {
    fn capture(app: &ViewportApp) -> Self {
        Self {
            camera: app.camera.clone(),
            display: app.display.clone(),
            plate_display: app.plate_display,
            solid_display: app.solid_display,
            result: (
                app.project.active_result_kind(),
                app.project.active_result_id().0,
            ),
            stage_slot: None,
        }
    }

    fn placeholder() -> Self {
        Self {
            camera: Camera3D::default(),
            display: ResultDisplayState::default(),
            plate_display: PlateDisplay::default(),
            solid_display: SolidDisplay::default(),
            result: (ActiveResult::Case, 0),
            stage_slot: None,
        }
    }

    /// Swap this snapshot with the app's live (active-view) state,
    /// including the result selection + stage slot.  Swapping
    /// twice restores the exact previous state (the inactive-draw
    /// path); activation uses it once and then fixes the mirrors.
    fn swap_with_app(&mut self, app: &mut ViewportApp) {
        std::mem::swap(&mut self.camera, &mut app.camera);
        std::mem::swap(&mut self.display, &mut app.display);
        std::mem::swap(&mut self.plate_display, &mut app.plate_display);
        std::mem::swap(&mut self.solid_display, &mut app.solid_display);
        let prev = app.project.exchange_result_selection(
            self.result.0,
            LoadCaseId(self.result.1),
            &mut self.stage_slot,
        );
        self.result = (prev.0, prev.1.0);
    }
}

/// One floating window (P3a): a viewport in its own OS window,
/// outside the split tree.  `view_idx` is its `views` index;
/// `render_id` is monotonic and never reused (pitfall 5), and
/// also seeds the egui `ViewportId`, so a reopened window never
/// inherits a closed window's OS identity either.
pub struct FloatingView {
    pub view_idx: usize,
    pub render_id: u32,
    /// Title numbering (monotonic, for the OS title bar).
    pub seq: u32,
    /// OS close requested (or Close / Close All command): the
    /// root callback reclaims it after the host pass — never
    /// delete from the vec inside a child callback.
    pub pending_close: bool,
    /// Initial inner size (points), copied from the active
    /// viewport at creation; the builder repeats it every frame
    /// and eframe only applies builder *changes*, so OS resize
    /// is not fought.
    pub initial_size: [f32; 2],
    /// Initial position, resolved on first show from the root
    /// window position plus a cascade offset (or the saved
    /// position when restored, P3b).
    pub initial_pos: Option<egui::Pos2>,
    /// Last observed inner-window position / size (P3b geometry
    /// capture for layout persistence).  The builder keeps
    /// repeating `initial_*` (eframe applies only builder
    /// *changes*, so OS drag / resize is never fought); these
    /// fields only record where the OS window actually is.
    pub last_pos: Option<egui::Pos2>,
    pub last_size: [f32; 2],
    /// One-shot off-screen rescue done (P3b pitfall 9, G4
    /// heuristic per window).  New windows start done (cascade
    /// position is on-screen by construction); restored windows
    /// check their saved position on the first frames.
    pub rescue_done: bool,
}

impl FloatingView {
    pub fn viewport_id(&self) -> egui::ViewportId {
        egui::ViewportId::from_hash_of(("apus-floating-view", self.render_id))
    }
}

/// Where a screenshot request must be sent (P3a pitfall 7):
/// the window that holds the active viewport.  Sending it to
/// the root while a floating viewport is active would crop
/// child-window coordinates out of root-window pixels — a
/// silent wrong image.  `request_screenshot` targets the
/// current viewport, so the floating case names the child
/// explicitly and captures the whole child window (the capture
/// job then crops with the child-coordinate rect the active
/// viewport published).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureTarget {
    Root,
    Floating(egui::ViewportId),
}

/// Pure capture-routing decision (unit-tested).
pub fn capture_target_for(active_floating: Option<egui::ViewportId>) -> CaptureTarget {
    match active_floating {
        Some(id) => CaptureTarget::Floating(id),
        None => CaptureTarget::Root,
    }
}

impl ViewportApp {
    /// Number of viewports currently shown.
    pub fn view_count(&self) -> usize {
        self.view_tree.count()
    }

    /// Tree leaves + floating windows: the count the shared
    /// GUI-editable `max_viewports` cap applies to (P3a).
    pub fn total_view_count(&self) -> usize {
        self.view_count() + self.floating_views.len()
    }

    pub fn is_floating_view(&self, idx: usize) -> bool {
        self.floating_views.iter().any(|f| f.view_idx == idx)
    }

    pub fn active_is_floating(&self) -> bool {
        self.is_floating_view(self.active_view)
    }

    /// Every live viewport index: tree leaves in draw order,
    /// then floating views.  This is the traversal domain for
    /// camera / legend linkage, result reconcile and
    /// Next/Previous cycling (P3b pitfall 1: walking tree leaves
    /// only would silently skip floating viewports).
    pub fn all_view_indices(&self) -> Vec<usize> {
        let mut out = self.view_tree.leaves();
        out.extend(self.floating_views.iter().map(|f| f.view_idx));
        out
    }

    /// Allocate a render id that is never reused (pitfall 5).
    fn alloc_render_id(&mut self) -> u32 {
        let id = self.next_render_id;
        self.next_render_id = self.next_render_id.wrapping_add(1);
        id
    }

    /// The GPU render id of a live viewport, allocating a fresh
    /// one when its index has none (first show, or the index was
    /// recycled after a close).
    pub fn render_id_for(&mut self, idx: usize) -> u32 {
        if self.view_render_ids.len() <= idx {
            self.view_render_ids.resize(idx + 1, None);
        }
        if let Some(id) = self.view_render_ids[idx] {
            return id;
        }
        let id = self.alloc_render_id();
        self.view_render_ids[idx] = Some(id);
        id
    }

    fn clear_render_id(&mut self, idx: usize) {
        if let Some(slot) = self.view_render_ids.get_mut(idx) {
            *slot = None;
        }
    }

    /// First `views` index that is neither a tree leaf nor a
    /// floating view (a parked snapshot may be overwritten), or
    /// one past the end.
    fn free_view_idx(&self) -> usize {
        (0..self.views.len())
            .find(|i| !self.view_tree.leaves().contains(i) && !self.is_floating_view(*i))
            .unwrap_or(self.views.len())
    }

    /// Screenshot routing for the active viewport (pitfall 7).
    pub fn capture_target(&self) -> CaptureTarget {
        capture_target_for(
            self.floating_views
                .iter()
                .find(|f| f.view_idx == self.active_view)
                .map(|f| f.viewport_id()),
        )
    }

    /// Request a screenshot of the window holding the active
    /// viewport (whole child window when floating).  Both
    /// screenshot paths — save-to-disk and AI attachment — go
    /// through here.
    pub fn request_screenshot_guarded(&self, ctx: &egui::Context, ai: bool) {
        match (self.capture_target(), ai) {
            (CaptureTarget::Root, false) => super::screenshot::request(ctx),
            (CaptureTarget::Root, true) => super::screenshot::request_ai(ctx),
            (CaptureTarget::Floating(id), false) => super::screenshot::request_to(ctx, id),
            (CaptureTarget::Floating(id), true) => super::screenshot::request_ai_to(ctx, id),
        }
    }

    /// P3a pitfall 3: quick-edit / boundary popups are drawn in
    /// the root window; while a floating viewport is active
    /// their anchor would be child-window coordinates and the
    /// root-rect clamp would misplace them plausibly.  Disabled
    /// in floating windows for v1, with a hint (partial).
    pub fn popup_blocked_in_floating(&mut self) -> bool {
        if !self.active_is_floating() {
            return false;
        }
        self.messages.push(AppMessage::warning(
            apus::i18n::tr(
                "Quick-edit / boundary popups are not available in a floating window yet; use the main window.",
            )
            .to_string(),
        ));
        true
    }

    /// Ctrl+Shift+S / Ctrl+Shift+P / Ctrl+K chords, run in the
    /// root callback and in every floating child callback so
    /// they work whichever window has focus (pitfall 2).  Key
    /// events arrive per window, so this cannot double-fire;
    /// `handle_shortcuts` carries its own guard.  The palette
    /// still opens in the root window (partial), so focus is
    /// handed back there when toggled from a floating window.
    pub fn handle_window_chords(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_none())
            && ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::S))
        {
            self.request_screenshot_guarded(ctx, false);
        }
        if ctx.memory(|m| m.focused().is_none())
            && ctx.input(|i| {
                i.modifiers.ctrl
                    && ((i.modifiers.shift && i.key_pressed(egui::Key::P))
                        || (!i.modifiers.shift && i.key_pressed(egui::Key::K)))
            })
        {
            super::palette::toggle(self);
            if ctx.viewport_id() != egui::ViewportId::ROOT {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
        }
    }

    /// Clear the activation pick-suppression when the button is
    /// released (pitfall 6): in the window that owns the
    /// suppression, or in any other window that sees the
    /// release (pressed in a floating window, dragged out,
    /// released over the root — and vice versa).  Merely seeing
    /// the root pointer up while the button is held in a
    /// floating window must not clear it.
    pub fn update_pick_suppression(&mut self, ctx: &egui::Context) {
        if !self.suppress_next_pick_until_release {
            return;
        }
        let pointer = ctx.input(|i| i.pointer.clone());
        let own = self.suppress_pick_viewport == Some(ctx.viewport_id());
        let released_here = pointer.primary_released();
        if (own && !pointer.primary_down() && !pointer.primary_pressed()) || (!own && released_here)
        {
            self.suppress_next_pick_until_release = false;
            self.suppress_pick_viewport = None;
        }
    }

    /// Seed a fresh viewport snapshot from the live state with a
    /// standard orientation, tight-framed on the scene (U4c2:
    /// `frame_tight` with the split aspect, fixing the U4c1 seed
    /// offset where the loose `frame` left the model small and
    /// off-centre in Top / Front seeds).
    fn seed_view(&self, orientation: StandardView, aspect: f64) -> ViewState {
        let mut v = ViewState::capture(self);
        v.camera.set_view(orientation);
        if let Some(scene) = &self.scene {
            let (min, max) = scene.bounding_box();
            v.camera.frame_tight(min, max, aspect);
        }
        v
    }

    /// Switch the preset layout.  Growing seeds the new viewports
    /// from the active one with standard orientations (2: Iso |
    /// Top; 4: Iso | Top / Front | Right); shrinking keeps the
    /// active viewport live and parks the rest for a later grow.
    pub fn set_view_layout(&mut self, layout: ViewLayout) {
        if self.view_tree.preset() == Some(layout) && layout.count() == self.view_count() {
            return;
        }
        // P3a: preset trees use fixed leaf indices 0..n, which
        // can collide with a floating view's index.  Choose the
        // leaf indices first (current leaves first, then parked
        // / fresh indices, never a floating index) and remap the
        // preset shape onto them.
        let n = layout.count();
        let mut chosen: Vec<usize> = self.view_tree.leaves().into_iter().take(n).collect();
        let mut cand = 0usize;
        while chosen.len() < n {
            if !chosen.contains(&cand) && !self.is_floating_view(cand) {
                chosen.push(cand);
            }
            cand += 1;
        }
        if !self.active_is_floating() && !chosen.contains(&self.active_view) {
            self.activate_view(chosen[0]);
        }
        self.views[self.active_view] = ViewState::capture(self);
        let seeds = [
            StandardView::Iso,
            StandardView::Top,
            StandardView::Front,
            StandardView::Right,
        ];
        let aspect = match layout {
            ViewLayout::Two => 0.75,
            ViewLayout::Four => 1.4,
            ViewLayout::Single => 1.5,
        };
        for (pos, &idx) in chosen.iter().enumerate() {
            while self.views.len() <= idx {
                let v = self.seed_view(seeds[pos.min(3)], aspect);
                self.views.push(v);
            }
        }
        fn remap(node: &mut SplitNode, chosen: &[usize], next: &mut usize) {
            match node {
                SplitNode::Leaf(i) => {
                    *i = chosen[*next];
                    *next += 1;
                }
                SplitNode::Split { a, b, .. } => {
                    remap(a, chosen, next);
                    remap(b, chosen, next);
                }
            }
        }
        let mut tree = layout.tree();
        remap(&mut tree, &chosen, &mut 0);
        self.view_tree = tree;
        self.schedule_gpu_prune();
        self.persist_settings();
    }

    pub(crate) fn schedule_gpu_prune(&mut self) {
        // Retain every live viewport's render id — tree leaves
        // AND floating views (P3a: pruning to tree leaves only
        // would evict floating windows' GPU targets).  Parked /
        // closed indices lose their id here, so a recycled index
        // allocates a fresh, never-reused one (pitfall 5).
        let live = self.all_view_indices();
        for (idx, slot) in self.view_render_ids.iter_mut().enumerate() {
            if !live.contains(&idx) {
                *slot = None;
            }
        }
        self.pending_gpu_prune = Some(
            live.into_iter()
                .filter_map(|i| self.view_render_ids.get(i).copied().flatten())
                .collect(),
        );
    }

    /// Make viewport `idx` the active one (commands, toolbar,
    /// drawing and capture act on it from the next frame).  Its
    /// result selection becomes the project's displayed result.
    pub fn activate_view(&mut self, idx: usize) {
        self.activate_view_inner(idx, true);
    }

    fn activate_view_inner(&mut self, idx: usize, persist: bool) {
        if idx == self.active_view
            || !(self.view_tree.leaves().contains(&idx) || self.is_floating_view(idx))
        {
            return;
        }
        let old = self.active_view;
        self.views[old] = ViewState::capture(self);
        let mut target = std::mem::replace(&mut self.views[idx], ViewState::placeholder());
        target.swap_with_app(self);
        // After the swap `target` holds the old active selection +
        // stage slot; hand them to the parked snapshot and mirror
        // the now-live selection back into the target snapshot.
        self.views[old].result = target.result;
        self.views[old].stage_slot = target.stage_slot.take();
        target.result = (
            self.project.active_result_kind(),
            self.project.active_result_id().0,
        );
        self.views[idx] = target;
        self.active_view = idx;
        // Transient interaction state belongs to the old viewport.
        self.box_select_start = None;
        self.hover_target = apus::selection::SelectionState::None;
        if persist {
            self.persist_settings();
        }
    }

    /// Activate the next viewport in draw order (tree leaves,
    /// then floating windows; wraps).  Window Next and the
    /// existing Next Viewport are this one command (P3b, no
    /// second Next).  Returns the newly active index so the
    /// command layer can Focus-raise it when it is floating.
    pub fn cycle_view(&mut self) -> Option<usize> {
        self.cycle_view_dir(1)
    }

    /// Activate the previous viewport (Window Previous, P3b):
    /// the same cycle in reverse, floating windows included.
    pub fn cycle_view_prev(&mut self) -> Option<usize> {
        self.cycle_view_dir(-1)
    }

    fn cycle_view_dir(&mut self, dir: isize) -> Option<usize> {
        let all = self.all_view_indices();
        if all.len() < 2 {
            return None;
        }
        let pos = all.iter().position(|&i| i == self.active_view).unwrap_or(0);
        let next = (pos as isize + dir).rem_euclid(all.len() as isize) as usize;
        let target = all[next];
        self.activate_view(target);
        Some(target)
    }

    /// The egui viewport id of a floating view, for Focus raise.
    pub fn floating_viewport_id(&self, idx: usize) -> Option<egui::ViewportId> {
        self.floating_views
            .iter()
            .find(|f| f.view_idx == idx)
            .map(|f| f.viewport_id())
    }

    /// Camera linkage (P3b): every inactive viewport — tree leaf
    /// or floating — follows the active camera.  Called before
    /// drawing each surface and after the active viewport's
    /// gesture, so a floating orbit propagates the same frame to
    /// surfaces drawn after it and next frame to the rest.
    pub fn propagate_camera_link(&mut self) {
        if !self.view_prefs.camera_link {
            return;
        }
        for idx in self.all_view_indices() {
            if idx != self.active_view {
                self.views[idx].camera = self.camera.clone();
            }
        }
    }

    /// Free-split the active viewport (`vertical` = side by side).
    /// The new viewport duplicates the active camera / display /
    /// result (comparison-ready) and becomes active.  Refused at
    /// the GUI-editable viewport cap.
    pub fn split_active_view(&mut self, vertical: bool) -> bool {
        let cap = self.view_prefs.max_viewports.max(1) as usize;
        if self.total_view_count() >= cap {
            return false;
        }
        // Splitting splits a tree leaf; from a floating viewport
        // there is no tree leaf to split (New Window is the
        // floating counterpart).
        if self.active_is_floating() {
            return false;
        }
        self.views[self.active_view] = ViewState::capture(self);
        let new_idx = self.free_view_idx();
        let seed = ViewState::capture(self);
        if new_idx == self.views.len() {
            self.views.push(seed);
        } else {
            self.views[new_idx] = seed;
        }
        self.clear_render_id(new_idx);
        if !self
            .view_tree
            .split_leaf(self.active_view, vertical, new_idx)
        {
            return false;
        }
        self.activate_view(new_idx);
        self.persist_settings();
        true
    }

    /// Close the active viewport (its snapshot is parked and may
    /// be reused by a later split).  Refused for the last one.
    pub fn close_active_view(&mut self) -> bool {
        // Tree leaves only; a floating viewport closes through
        // Close Window (pitfall 8 fallback lives there).
        if self.view_count() < 2 || self.active_is_floating() {
            return false;
        }
        let closing = self.active_view;
        let leaves = self.view_tree.leaves();
        let pos = leaves.iter().position(|&i| i == closing).unwrap_or(0);
        let next = leaves[(pos + 1) % leaves.len()];
        self.activate_view(next);
        if !self.view_tree.remove_leaf(closing) {
            return false;
        }
        self.schedule_gpu_prune();
        self.persist_settings();
        true
    }

    /// New Window (P3a): copy the active viewport's state
    /// (camera / display / result selection) into a floating OS
    /// window and activate it.  Refused at the shared
    /// GUI-editable `max_viewports` cap, with a hint — never a
    /// silent failure.
    pub fn new_floating_window(&mut self) -> bool {
        let cap = self.view_prefs.max_viewports.max(1) as usize;
        if self.total_view_count() >= cap {
            self.messages.push(AppMessage::warning(trf!(
                "Viewport limit reached ({cap}, View Options); close a viewport or floating window first.",
                "已达视口上限（{cap}，视图选项）；请先关闭一个视口或浮动窗口。"
            )));
            return false;
        }
        self.views[self.active_view] = ViewState::capture(self);
        let idx = self.free_view_idx();
        let seed = ViewState::capture(self);
        if idx == self.views.len() {
            self.views.push(seed);
        } else {
            self.views[idx] = seed;
        }
        self.clear_render_id(idx);
        let render_id = self.render_id_for(idx);
        let seq = self.next_floating_seq;
        self.next_floating_seq += 1;
        // Copy the active viewport's size proportion; no new
        // setting item in v1 (clamped to a usable window).
        let initial_size = self
            .capture
            .viewport
            .map(|(rect, _)| {
                [
                    rect.width().clamp(480.0, 1200.0),
                    rect.height().clamp(360.0, 900.0),
                ]
            })
            .unwrap_or([800.0, 600.0]);
        self.floating_views.push(FloatingView {
            view_idx: idx,
            render_id,
            seq,
            pending_close: false,
            initial_size,
            initial_pos: None,
            last_pos: None,
            last_size: initial_size,
            rescue_done: true,
        });
        self.activate_view(idx);
        self.persist_settings();
        true
    }

    /// Close Window (P3a): close the active floating window
    /// only — tree leaves close through Close Viewport, so the
    /// two commands never overlap.  Returns `false` when the
    /// active viewport is in the tree.
    pub fn close_active_floating(&mut self) -> bool {
        if !self.active_is_floating() {
            return false;
        }
        let idx = self.active_view;
        self.request_close_floating(idx);
        self.reclaim_pending_floating();
        true
    }

    /// Close All (P3a): close every floating window; the root
    /// window and the split tree stay.  Returns how many closed.
    pub fn close_all_floating(&mut self) -> usize {
        let n = self.floating_views.len();
        for f in &mut self.floating_views {
            f.pending_close = true;
        }
        self.reclaim_pending_floating();
        n
    }

    /// Mark a floating window for closing (OS close request in
    /// its child callback, or a Close command).  Reclamation
    /// happens in the root callback (`reclaim_pending_floating`
    /// after the host pass), never inside the child callback
    /// that is iterating the floating set.
    pub fn request_close_floating(&mut self, idx: usize) {
        if let Some(f) = self.floating_views.iter_mut().find(|f| f.view_idx == idx) {
            f.pending_close = true;
        }
    }

    /// Reclaim every pending-close floating window: active
    /// fallback to the first tree leaf (pitfall 8 — live state
    /// swaps back to a live viewport, never reads a closed
    /// snapshot), GPU evict through the shared prune path, and
    /// pick-suppression owned by a closed window is dropped.
    pub fn reclaim_pending_floating(&mut self) {
        let pending: Vec<usize> = self
            .floating_views
            .iter()
            .filter(|f| f.pending_close)
            .map(|f| f.view_idx)
            .collect();
        if pending.is_empty() {
            return;
        }
        if pending.contains(&self.active_view) {
            let first_leaf = self.view_tree.leaves()[0];
            self.activate_view(first_leaf);
        }
        let closed_ids: Vec<egui::ViewportId> = self
            .floating_views
            .iter()
            .filter(|f| f.pending_close)
            .map(|f| f.viewport_id())
            .collect();
        self.floating_views.retain(|f| !f.pending_close);
        for &idx in &pending {
            self.clear_render_id(idx);
        }
        if self
            .suppress_pick_viewport
            .is_some_and(|id| closed_ids.contains(&id))
        {
            self.suppress_next_pick_until_release = false;
            self.suppress_pick_viewport = None;
        }
        self.schedule_gpu_prune();
        self.persist_settings();
    }

    /// Apply a workspace preset (U4c2): 1 modeling, 2 analysis,
    /// 3 design, 4 results.  A preset sets the work module, panel
    /// visibility, the dock arrangement (default), the viewport
    /// layout and the result mode; it overwrites the current
    /// arrangement (Reset Layout returns to the default dock +
    /// single viewport).  It never touches the model.
    pub fn apply_workspace_preset(&mut self, preset: u8) {
        use super::module::WorkModule;
        self.dock.reset();
        self.left_panel_collapsed = false;
        self.inspector_collapsed = false;
        self.bottom_dock_collapsed = false;
        match preset {
            2 => {
                self.module = WorkModule::Analysis;
                self.set_view_layout(ViewLayout::Single);
                if self.analysis_result().is_some() {
                    self.display.mode = ResultViewMode::Deformed;
                }
            }
            3 => {
                self.module = WorkModule::Results;
                self.set_view_layout(ViewLayout::Single);
                self.bottom_tab = super::status::BottomTab::Table;
                if self.analysis_result().is_some() {
                    self.display.mode = ResultViewMode::Displacement;
                }
            }
            4 => {
                self.module = WorkModule::Results;
                self.set_view_layout(ViewLayout::Two);
                // Leaf indices are not necessarily 0/1 once
                // floating views occupy indices (P3a).
                let leaves = self.view_tree.leaves();
                self.activate_view(leaves[0]);
                // Comparison-ready: same camera + linked legends,
                // displacement | deformed; pick another case in
                // the second viewport for a true comparison.
                self.view_prefs.camera_link = true;
                self.view_prefs.legend_link = true;
                if let Some(&second) = leaves.get(1) {
                    self.views[second].camera = self.camera.clone();
                    if self.analysis_result().is_some() {
                        self.views[second].display.mode = ResultViewMode::Deformed;
                    }
                }
                if self.analysis_result().is_some() {
                    self.display.mode = ResultViewMode::Displacement;
                }
            }
            _ => {
                self.module = WorkModule::Model;
                self.set_view_layout(ViewLayout::Single);
                self.display.mode = ResultViewMode::Model;
            }
        }
        self.schedule_gpu_prune();
        self.persist_settings();
    }

    /// The persistable viewport layout.  V2a (decision 1): the
    /// plain single viewport saves too — before, a single-view
    /// user's alpha / display state silently reset on restart and
    /// shrinking back to one viewport deleted the key.  Settings
    /// file-shape change: single-view users now also get a
    /// `multiview` key (one leaf, one view); older builds read it
    /// as a valid one-view layout.  P3b: a single tree leaf plus
    /// floating windows also saves (the floating windows'
    /// viewport state lives in `views`), while the saved active
    /// stays a tree leaf — the floating active mark rides the
    /// additive `floating_views` key, so the `multiview` key's
    /// semantics are unchanged.
    pub fn saved_multiview(&self) -> Option<SavedMultiView> {
        let saved_active = if self.active_is_floating() {
            self.view_tree.leaves()[0]
        } else {
            self.active_view
        };
        let mut views: Vec<SavedView> = self.views.iter().map(|v| saved_view_from(v)).collect();
        // The active snapshot may lag the live fields; refresh it.
        if let Some(s) = views.get_mut(self.active_view) {
            *s = saved_view_from(&ViewState::capture(self));
        }
        Some(SavedMultiView {
            tree: self.view_tree.clone(),
            active: saved_active,
            views,
        })
    }

    /// The persistable floating-window set (P3b additive
    /// `floating_views` key): geometry + active mark per window;
    /// viewport state is in [`Self::saved_multiview`]'s views at
    /// `view_idx`.  Empty (key absent) when no floating window
    /// is open, so pre-P3b files stay byte-identical.
    pub fn saved_floating_views(&self) -> Vec<SavedFloatingView> {
        self.floating_views
            .iter()
            .filter(|f| !f.pending_close)
            .map(|f| SavedFloatingView {
                view_idx: f.view_idx,
                position: f.last_pos.or(f.initial_pos).map(|p| [p.x, p.y]),
                size: f.last_size,
                active: f.view_idx == self.active_view,
            })
            .collect()
    }

    /// Restore a saved layout at startup (already sanitised).
    /// Live fields take the active viewport's state; its result
    /// selection becomes the project's (validated again once a
    /// model is solved — a missing result falls back on draw).
    pub fn restore_multiview(&mut self, saved: SavedMultiView) {
        // Floating windows restore separately from the additive
        // key (`restore_floating_views`); render ids stay
        // monotonic across the restore.
        self.floating_views.clear();
        self.view_render_ids = vec![None; saved.views.len()];
        self.views = saved.views.iter().map(view_state_from).collect();
        self.view_tree = saved.tree;
        self.active_view = saved.active;
        let active = &saved.views[saved.active];
        let mut cam = self.camera.clone();
        cam.apply_state(&active.camera);
        self.camera = cam;
        let st = view_state_from(active);
        self.display = st.display;
        self.plate_display = st.plate_display;
        self.solid_display = st.solid_display;
        let mut slot = None;
        self.project
            .exchange_result_selection(st.result.0, LoadCaseId(st.result.1), &mut slot);
    }

    /// Reopen saved floating windows at startup (P3b, already
    /// validated by `sanitized_floating_views` against the
    /// restored tree).  Truncates to the shared GUI-editable
    /// `max_viewports` cap — the user may have lowered it since
    /// saving — and returns how many were not reopened so the
    /// caller can hint (pitfall 9: never a silent drop).  The
    /// saved-active window becomes active again; each restored
    /// window runs its own off-screen rescue on first show.
    pub fn restore_floating_views(&mut self, saved: Vec<SavedFloatingView>) -> usize {
        let cap = self.view_prefs.max_viewports.max(1) as usize;
        let allowed = cap.saturating_sub(self.view_count());
        let truncated = saved.len().saturating_sub(allowed);
        let mut active_idx = None;
        for entry in saved.into_iter().take(allowed) {
            self.clear_render_id(entry.view_idx);
            let render_id = self.render_id_for(entry.view_idx);
            let seq = self.next_floating_seq;
            self.next_floating_seq += 1;
            let pos = entry.position.map(|[x, y]| egui::pos2(x, y));
            if entry.active {
                active_idx = Some(entry.view_idx);
            }
            self.floating_views.push(FloatingView {
                view_idx: entry.view_idx,
                render_id,
                seq,
                pending_close: false,
                initial_size: entry.size,
                initial_pos: pos,
                last_pos: pos,
                last_size: entry.size,
                // No saved position: cascade from the root,
                // on-screen by construction, nothing to rescue.
                rescue_done: pos.is_none(),
            });
        }
        if let Some(idx) = active_idx {
            // No persist during startup construction.
            self.activate_view_inner(idx, false);
        }
        truncated
    }
}

fn saved_view_from(v: &ViewState) -> SavedView {
    SavedView {
        camera: v.camera.state(),
        mode: v.display.mode.label().to_string(),
        deformation_scale: v.display.deformation_scale,
        show_undeformed: v.display.show_undeformed,
        show_grid: v.display.show_grid,
        show_node_labels: v.display.show_node_labels,
        show_element_labels: v.display.show_element_labels,
        show_diagrams: v.display.show_diagrams,
        diagram_axial: v.display.diagram_axial,
        diagram_shear: v.display.diagram_shear,
        diagram_moment: v.display.diagram_moment,
        diagram_scale: v.display.diagram_scale,
        diagram_all_members: v.display.diagram_all_members,
        shrink: v.display.shrink,
        shrink_coeff: v.display.shrink_coeff,
        member_alpha: v.display.member_alpha,
        plate_alpha: v.display.plate_alpha,
        solid_alpha: v.display.solid_alpha,
        group_alphas: apus::display::sanitized_group_alphas(&v.display.group_alphas),
        plate_show: v.plate_display.show,
        plate_contour: v
            .plate_display
            .contour
            .map(|c| apus::display::shell_component_label(c).to_string()),
        plate_free_edges: v.plate_display.free_edges,
        solid_show: v.solid_display.show,
        solid_contour: v
            .solid_display
            .contour
            .map(|c| apus::display::solid_component_label(c).to_string()),
        solid_free_faces: v.solid_display.free_faces,
        result_kind: v.result.0.code().to_string(),
        result_id: v.result.1,
    }
}

fn view_state_from(s: &SavedView) -> ViewState {
    let mut camera = Camera3D::default();
    camera.apply_state(&s.camera);
    let mut display = ResultDisplayState::default();
    display.mode = ResultViewMode::ALL
        .into_iter()
        .find(|m| m.label() == s.mode)
        .unwrap_or_default();
    display.deformation_scale = s.deformation_scale;
    display.show_undeformed = s.show_undeformed;
    display.show_grid = s.show_grid;
    display.show_node_labels = s.show_node_labels;
    display.show_element_labels = s.show_element_labels;
    display.show_diagrams = s.show_diagrams;
    display.diagram_axial = s.diagram_axial;
    display.diagram_shear = s.diagram_shear;
    display.diagram_moment = s.diagram_moment;
    display.diagram_scale = s.diagram_scale;
    display.diagram_all_members = s.diagram_all_members;
    display.shrink = s.shrink;
    display.shrink_coeff = apus::display::sanitized_shrink(s.shrink_coeff);
    display.member_alpha = apus::display::sanitized_alpha(s.member_alpha);
    display.plate_alpha = apus::display::sanitized_alpha(s.plate_alpha);
    display.solid_alpha = apus::display::sanitized_alpha(s.solid_alpha);
    display.group_alphas = apus::display::sanitized_group_alphas(&s.group_alphas);
    ViewState {
        camera,
        display,
        plate_display: PlateDisplay {
            show: s.plate_show,
            contour: s.plate_contour.as_deref().and_then(|label| {
                structural_analysis::ShellComponent::ALL
                    .into_iter()
                    .find(|c| apus::display::shell_component_label(*c) == label)
            }),
            free_edges: s.plate_free_edges,
        },
        solid_display: SolidDisplay {
            show: s.solid_show,
            contour: s.solid_contour.as_deref().and_then(|label| {
                structural_analysis::SolidComponent::ALL
                    .into_iter()
                    .find(|c| apus::display::solid_component_label(*c) == label)
            }),
            free_faces: s.solid_free_faces,
        },
        result: (
            ActiveResult::from_code(&s.result_kind).unwrap_or_default(),
            s.result_id,
        ),
        stage_slot: None,
    }
}

/// Resolve one viewport's result for the legend-link union.
/// `None` when results are not current (stale / unsolved — every
/// viewport hides them) or the selection no longer exists.
fn view_result<'a>(
    app: &'a ViewportApp,
    sel: (ActiveResult, u32),
    stage_owned: &'a mut Option<FrameAnalysisResult3D>,
) -> Option<&'a FrameAnalysisResult3D> {
    if app.project.analysis_status() != apus::app_state::AnalysisStatus::Current {
        return None;
    }
    let a = app.project.analysis.as_ref()?;
    if sel.0 == ActiveResult::Stage {
        *stage_owned = a
            .stages
            .as_ref()
            .and_then(|s| s.step_result(sel.1 as usize));
        return stage_owned.as_ref();
    }
    a.result_of(sel.0, LoadCaseId(sel.1))
}

/// Recompute the linked legend union ranges when their inputs
/// changed (cached by a key hash; plate / solid nodal averaging
/// is the expensive part and must not run per frame).
fn refresh_legend_links(app: &mut ViewportApp) {
    // P3b pitfall 1: the union domain is tree leaves + floating
    // windows (`all_view_indices`), not tree leaves only.
    if app.total_view_count() < 2 || !app.view_prefs.legend_link {
        if !app.legend_link_ranges.is_empty() {
            app.legend_link_ranges.clear();
            app.legend_link_key = 0;
        }
        return;
    }
    // Key over everything the ranges depend on (DefaultHasher avoids XOR symmetry collisions).
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    app.project.result_gen().hash(&mut hasher);
    app.scene_gen.hash(&mut hasher);
    (app.project.analysis_status() as u8).hash(&mut hasher);
    let leaves = app.all_view_indices();
    leaves.len().hash(&mut hasher);
    for &idx in &leaves {
        let (sel, mode, pc, sc) = if idx == app.active_view {
            (
                (
                    app.project.active_result_kind(),
                    app.project.active_result_id().0,
                ),
                app.display.mode,
                app.plate_display.contour,
                app.solid_display.contour,
            )
        } else {
            let v = &app.views[idx];
            (
                v.result,
                v.display.mode,
                v.plate_display.contour,
                v.solid_display.contour,
            )
        };
        idx.hash(&mut hasher);
        (sel.0 as u8).hash(&mut hasher);
        sel.1.hash(&mut hasher);
        (mode as u8).hash(&mut hasher);
        pc.map(|c| c as u8 + 1).hash(&mut hasher);
        sc.map(|c| c as u8 + 1).hash(&mut hasher);
    }
    let key = hasher.finish();
    if key == app.legend_link_key {
        return;
    }
    app.legend_link_key = key;
    let mut unions: HashMap<String, (f64, f64, usize)> = HashMap::new();
    let mut add = |k: String, lo: f64, hi: f64| {
        if lo.is_finite() && hi.is_finite() && hi > lo {
            let e = unions.entry(k).or_insert((lo, hi, 0));
            e.0 = e.0.min(lo);
            e.1 = e.1.max(hi);
            e.2 += 1;
        }
    };
    let n_nodes = app.scene.as_ref().map(|s| s.n_nodes()).unwrap_or(0);
    for &idx in &leaves {
        let (sel, mode, pc, sc) = if idx == app.active_view {
            (
                (
                    app.project.active_result_kind(),
                    app.project.active_result_id().0,
                ),
                app.display.mode,
                app.plate_display.contour,
                app.solid_display.contour,
            )
        } else {
            let v = &app.views[idx];
            (
                v.result,
                v.display.mode,
                v.plate_display.contour,
                v.solid_display.contour,
            )
        };
        let mut stage_owned = None;
        let Some(r) = view_result(app, sel, &mut stage_owned) else {
            continue;
        };
        if mode == ResultViewMode::Displacement {
            let max_mag = r
                .displacements
                .chunks_exact(6)
                .map(|d| d[0].hypot(d[1]).hypot(d[2]))
                .fold(0.0_f64, f64::max);
            add(
                apus::result_view::LEGEND_DISPLACEMENT.to_string(),
                0.0,
                max_mag,
            );
        }
        if let Some(c) = pc {
            let vals = structural_analysis::nodal_averaged_shell_results(r, c);
            let (lo, hi) = finite_range(&vals);
            add(super::nx::results_view::plate_key(c), lo, hi);
        }
        if let Some(c) = sc {
            let vals = apus::hover::nodal_averaged_solid_values(r, c, n_nodes);
            let (lo, hi) = finite_range(&vals);
            add(super::nx::results_view::solid_key(c), lo, hi);
        }
    }
    app.legend_link_ranges = unions
        .into_iter()
        .filter(|(_, (_, _, n))| *n >= 2)
        .map(|(k, (lo, hi, _))| (k, (lo, hi)))
        .collect();
}

fn finite_range(vals: &[f64]) -> (f64, f64) {
    vals.iter()
        .filter(|x| x.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| {
            (a.min(x), b.max(x))
        })
}

/// A viewport whose result vanished in a re-solve falls back to
/// the active viewport's selection (never a silent blank); while
/// results are stale / absent the selection is kept (the same
/// case may return on re-solve, and Policy A hides stale results
/// in every viewport meanwhile).
fn reconcile_view_results(app: &mut ViewportApp) {
    if app.project.analysis_status() != apus::app_state::AnalysisStatus::Current {
        return;
    }
    let active_sel = (
        app.project.active_result_kind(),
        app.project.active_result_id(),
    );
    // P3b pitfall 1: floating viewports fall back too, never a
    // silent blank floating window.
    for idx in app.all_view_indices() {
        if idx != app.active_view {
            let sel = app.views[idx].result;
            if !app.project.has_result_selection(sel.0, LoadCaseId(sel.1)) {
                app.views[idx].result = (active_sel.0, active_sel.1.0);
                app.views[idx].stage_slot = None;
            }
        }
    }
}

/// Draw the centre workspace: one viewport, or the split tree.
pub fn show(app: &mut ViewportApp, ui: &mut egui::Ui) {
    // Pick-suppression release handling is window-aware (P3a
    // pitfall 6); the root pass must not clear suppression owned
    // by a floating window while its button is still held.
    app.update_pick_suppression(ui.ctx());
    if app.view_count() < 2 {
        // Single tree leaf — but it is *inactive* while a
        // floating viewport is active (P3a): swap its snapshot
        // in, draw non-interactively, and let a click activate
        // it (with pick suppression), exactly like a split leaf.
        let idx = app.view_tree.leaves()[0];
        let pointer = ui.input(|i| i.pointer.clone());
        if pointer.primary_pressed()
            && pointer
                .interact_pos()
                .is_some_and(|pos| ui.available_rect_before_wrap().contains(pos))
            && idx != app.active_view
        {
            app.activate_view(idx);
            app.suppress_next_pick_until_release = true;
            app.suppress_pick_viewport = Some(egui::ViewportId::ROOT);
        }
        let active = idx == app.active_view;
        app.view_render_id = app.render_id_for(idx);
        app.view_interactive = active;
        // P3b: with floating windows open this leaf is one of
        // several viewports — reconcile + linkage include it.
        reconcile_view_results(app);
        app.propagate_camera_link();
        if !active {
            let mut v = std::mem::replace(&mut app.views[idx], ViewState::placeholder());
            v.swap_with_app(app);
            app.views[idx] = v;
        }
        refresh_legend_links(app);
        super::frametime::timed("viewport", || super::viewport::show_viewport(app, ui));
        if !active {
            let mut v = std::mem::replace(&mut app.views[idx], ViewState::placeholder());
            v.swap_with_app(app);
            app.views[idx] = v;
        }
        app.view_interactive = true;
        if active {
            app.propagate_camera_link();
        }
        let active_idx = app.active_view;
        app.view_render_id = app.render_id_for(active_idx);
        return;
    }
    reconcile_view_results(app);
    // Camera linkage: inactive viewports (tree + floating, P3b)
    // follow the active camera.
    app.propagate_camera_link();
    refresh_legend_links(app);
    let rect = ui.available_rect_before_wrap();
    let mut rects = Vec::new();
    app.view_tree.rects(rect, &mut rects);
    let mut handles = Vec::new();
    app.view_tree.splitters(rect, &mut Vec::new(), &mut handles);
    let pointer = ui.input(|i| i.pointer.clone());
    // Clicking an inactive viewport activates it (excluding splitter hits)
    // and suppresses picking / box-select until release.
    let on_splitter = pointer
        .interact_pos()
        .is_some_and(|pos| handles.iter().any(|(_, _, h)| h.expand(2.5).contains(pos)));
    if !on_splitter
        && pointer.primary_pressed()
        && let Some(pos) = pointer.interact_pos()
        && let Some(&(idx, _)) = rects.iter().find(|(_, r)| r.contains(pos))
        && idx != app.active_view
    {
        app.activate_view(idx);
        app.suppress_next_pick_until_release = true;
        app.suppress_pick_viewport = Some(egui::ViewportId::ROOT);
    }
    for (idx, r) in &rects {
        let idx = *idx;
        let active = idx == app.active_view;
        app.view_render_id = app.render_id_for(idx);
        app.view_interactive = active;
        if !active {
            let mut v = std::mem::replace(&mut app.views[idx], ViewState::placeholder());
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
            let mut v = std::mem::replace(&mut app.views[idx], ViewState::placeholder());
            v.swap_with_app(app);
            app.views[idx] = v;
        } else {
            // Propagate this frame's gesture to views drawn later
            // (floating windows draw after the centre, P3b).
            app.propagate_camera_link();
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
    let active_idx = app.active_view;
    app.view_render_id = app.render_id_for(active_idx);
    // Draggable splitters (drawn last, on top).
    for (path, vertical, handle) in handles {
        splitter(app, ui, rect, &path, vertical, handle);
    }
}

/// P3a floating-window host, called at the end of the root
/// pass.  For each floating view: swap its snapshot in (when
/// inactive) inside the child callback — after the activation
/// click is known — show the immediate child viewport, swap
/// back.  Native decorations (partial: unlike the root custom
/// title bar, OS drag / resize / snap / cross-monitor come
/// free); the child contains the viewport plus its vertical
/// legend only — dialogs, the command palette and tables stay
/// in the root window (partial).  OS close requests are only
/// marked in the child callback; reclamation (GPU evict +
/// active fallback) runs here in the root callback.
pub fn show_floating_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    if app.floating_views.is_empty() {
        return;
    }
    // P3b linkage: reconcile + camera / legend linkage cover
    // floating viewports even when the centre shows a table
    // instead of the workspace this frame.
    reconcile_view_results(app);
    app.propagate_camera_link();
    refresh_legend_links(app);
    // Snapshot the index list: a child callback may close or
    // open windows (context-menu commands), so look each entry
    // up again instead of holding the vec across callbacks.
    let indices: Vec<usize> = app.floating_views.iter().map(|f| f.view_idx).collect();
    for idx in indices {
        let Some(pos) = app.floating_views.iter().position(|f| f.view_idx == idx) else {
            continue;
        };
        if app.floating_views[pos].pending_close {
            continue;
        }
        // Resolve the cascade position once, from the root
        // window's position (this runs in the root pass).
        if app.floating_views[pos].initial_pos.is_none() {
            let seq = app.floating_views[pos].seq;
            let root_min = ctx
                .input(|i| i.viewport().inner_rect)
                .map(|r| r.min)
                .unwrap_or(egui::Pos2::ZERO);
            let offset = 80.0 + 32.0 * ((seq - 1) % 6) as f32;
            app.floating_views[pos].initial_pos = Some(root_min + egui::vec2(offset, offset));
        }
        let f = &app.floating_views[pos];
        let title = trf!(
            "雨燕 Apus — Floating View {}",
            "雨燕 Apus — 浮动视图 {}",
            f.seq
        );
        let builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_decorations(true)
            .with_resizable(true)
            .with_inner_size(f.initial_size)
            .with_min_inner_size([320.0, 240.0])
            .with_position(f.initial_pos.unwrap());
        let viewport_id = f.viewport_id();
        ctx.show_viewport_immediate(viewport_id, builder, |ui, _class| {
            show_floating_child(app, ui, idx);
        });
        // A gesture in the active floating window propagates to
        // floating windows drawn after it this frame (P3b).
        if app.active_view == idx {
            app.propagate_camera_link();
        }
    }
    app.reclaim_pending_floating();
    app.view_interactive = true;
    let active_idx = app.active_view;
    app.view_render_id = app.render_id_for(active_idx);
}

/// One floating window's child callback: close marking,
/// activation + pick suppression, chords + shortcuts, then the
/// viewport itself (swap in / out around the draw when this
/// view is inactive).  Inactive floating viewports degrade
/// exactly like inactive tree leaves (pitfall 10: the degrade
/// test is `!interactive`, not tree-vs-floating).
fn show_floating_child(app: &mut ViewportApp, ui: &mut egui::Ui, idx: usize) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.viewport().close_requested()) {
        app.request_close_floating(idx);
    }
    // P3b geometry capture + per-window off-screen rescue
    // (pitfall 9): record where the OS window actually is for
    // layout persistence; a restored position that is clearly
    // unreachable (G4 `WindowPrefs::restore_position` heuristic,
    // e.g. its monitor was unplugged) is pulled back with a
    // hint instead of leaving an invisible window.
    {
        let zoom = app.font_scale.max(0.1);
        let (inner, monitor, minimized) = ctx.input(|i| {
            let vp = i.viewport();
            (
                vp.inner_rect,
                vp.monitor_size,
                vp.minimized.unwrap_or(false),
            )
        });
        if let Some(rect) = inner
            && !minimized
            && let Some(f) = app.floating_views.iter_mut().find(|f| f.view_idx == idx)
        {
            f.last_pos = Some(rect.min);
            f.last_size = [rect.width(), rect.height()];
            if !f.rescue_done
                && let Some(mon) = monitor
            {
                f.rescue_done = true;
                let probe = apus::persistence::WindowPrefs {
                    width: rect.width() * zoom,
                    height: rect.height() * zoom,
                    x: Some(rect.min.x * zoom),
                    y: Some(rect.min.y * zoom),
                    maximized: false,
                };
                if probe
                    .restore_position(Some([mon.x * zoom, mon.y * zoom]))
                    .is_none()
                {
                    let offset = 60.0 + 32.0 * ((f.seq - 1) % 6) as f32;
                    ctx.send_viewport_cmd_to(
                        ctx.viewport_id(),
                        egui::ViewportCommand::OuterPosition(egui::pos2(offset, offset) / zoom),
                    );
                    app.messages.push(AppMessage::warning(
                        apus::i18n::tr(
                            "A saved floating-window position was off-screen; the window was moved back.",
                        )
                        .to_string(),
                    ));
                }
            }
        }
    }
    app.update_pick_suppression(&ctx);
    // Clicking an inactive floating viewport activates it and
    // suppresses picking / box-select until release — consumed
    // here in the child callback (pitfall 6), including the
    // cross-window release case in `update_pick_suppression`.
    if ctx.input(|i| i.pointer.primary_pressed()) && idx != app.active_view {
        app.activate_view(idx);
        app.suppress_next_pick_until_release = true;
        app.suppress_pick_viewport = Some(ctx.viewport_id());
    }
    app.handle_window_chords(&ctx);
    app.handle_shortcuts(&ctx);
    let active = idx == app.active_view;
    app.view_render_id = app.render_id_for(idx);
    app.view_interactive = active;
    if !active {
        let mut v = std::mem::replace(&mut app.views[idx], ViewState::placeholder());
        v.swap_with_app(app);
        app.views[idx] = v;
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            super::frametime::timed("viewport", || super::viewport::show_viewport(app, ui));
        });
    if !active {
        let mut v = std::mem::replace(&mut app.views[idx], ViewState::placeholder());
        v.swap_with_app(app);
        app.views[idx] = v;
    }
}

/// One splitter handle of the split node at `path`.
fn splitter(
    app: &mut ViewportApp,
    ui: &mut egui::Ui,
    rect: egui::Rect,
    path: &[bool],
    vertical: bool,
    handle: egui::Rect,
) {
    let hit_rect = if vertical {
        handle.expand2(egui::vec2(2.5, 0.0))
    } else {
        handle.expand2(egui::vec2(0.0, 2.5))
    };
    let resp = ui.interact(
        hit_rect,
        egui::Id::unique(("view_splitter", path.to_vec())),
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
        // Fraction within the split node's own rect: recompute it
        // from the tree so nested splits drag correctly.
        let node_rect = app.view_tree.node_rect(rect, path);
        if let Some(SplitNode::Split { frac, .. }) = app.view_tree.node_mut(path) {
            *frac = if vertical {
                let raw = (pos.x - node_rect.min.x) / (node_rect.width() - SPLITTER).max(1.0);
                clamp_frac(raw, node_rect.width())
            } else {
                let raw = (pos.y - node_rect.min.y) / (node_rect.height() - SPLITTER).max(1.0);
                clamp_frac(raw, node_rect.height())
            };
        }
    }
    if resp.drag_stopped() {
        app.persist_settings();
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
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ViewportApp::new(
            apus::persistence::AppSettings::default(),
            std::env::temp_dir().join(format!("apus-u4c2-test-settings-{n}.json")),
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

    /// U4c2 free splitting: split right, split the new view down,
    /// close back; the tree stays valid and the cap refuses more.
    #[test]
    fn free_split_and_close() {
        let mut app = empty_app();
        assert!(app.split_active_view(true));
        assert_eq!(app.view_count(), 2);
        assert_eq!(app.view_tree.preset(), Some(ViewLayout::Two));
        assert!(app.split_active_view(false));
        assert_eq!(app.view_count(), 3);
        assert_eq!(app.view_tree.preset(), None, "free split is no preset");
        // Rects tile without overlap.
        let mut rects = Vec::new();
        app.view_tree.rects(rect(680.0, 470.0), &mut rects);
        assert_eq!(rects.len(), 3);
        for (i, (_, a)) in rects.iter().enumerate() {
            for (_, b) in &rects[i + 1..] {
                assert!(!a.intersects(*b));
            }
        }
        assert!(app.close_active_view());
        assert_eq!(app.view_count(), 2);
        assert!(app.close_active_view());
        assert_eq!(app.view_count(), 1);
        assert!(!app.close_active_view(), "last viewport stays");
        // Cap (GUI-editable, default 8).
        app.view_prefs.max_viewports = 2;
        assert!(app.split_active_view(true));
        assert!(!app.split_active_view(true), "cap refuses");
        assert_eq!(app.view_count(), 2);
    }

    /// U4c2 layout save / restore round-trip through serde, and a
    /// hand-edited invalid layout is refused, not guessed.
    #[test]
    fn saved_multiview_round_trip_and_validation() {
        let mut app = empty_app();
        app.set_view_layout(ViewLayout::Two);
        app.views[1].display.mode = ResultViewMode::Displacement;
        app.views[1].result = (ActiveResult::Combination, 7);
        app.camera.orbit(0.3, 0.1);
        let saved = app.saved_multiview().expect("two views save");
        let json = serde_json::to_string(&saved).unwrap();
        let back: SavedMultiView = serde_json::from_str(&json).unwrap();
        assert_eq!(back.clone().sanitized(), Some(saved.clone()));
        let mut app2 = empty_app();
        app2.restore_multiview(back.sanitized().unwrap());
        assert_eq!(app2.view_count(), 2);
        assert_eq!(app2.views[1].display.mode, ResultViewMode::Displacement);
        assert_eq!(app2.views[1].result, (ActiveResult::Combination, 7));
        assert!((app2.camera.azimuth - app.camera.azimuth).abs() < 1e-12);
        // V2a: a single viewport saves too (alpha / display state
        // survive a restart; settings file-shape change).
        let mut single = empty_app();
        single.display.member_alpha = 0.4;
        single.display.set_group_alpha("Tower", 0.3);
        let saved1 = single.saved_multiview().expect("single view saves");
        assert_eq!(saved1.views.len(), 1);
        assert_eq!(saved1.views[0].member_alpha, 0.4);
        assert_eq!(saved1.views[0].group_alphas["Tower"], 0.3);
        let mut single2 = empty_app();
        single2.restore_multiview(saved1.sanitized().unwrap());
        assert_eq!(single2.view_count(), 1);
        assert_eq!(single2.display.member_alpha, 0.4);
        assert_eq!(single2.display.group_alpha("Tower"), 0.3);
        // Invalid: active not a leaf / duplicate leaves.
        let mut bad = saved.clone();
        bad.active = 5;
        assert!(bad.sanitized().is_none());
        let mut dup = saved;
        dup.tree = SplitNode::split(true, 0.5, SplitNode::Leaf(0), SplitNode::Leaf(0));
        assert!(dup.sanitized().is_none());
    }

    /// U4c2 per-view result comparison: viewport 2 on another
    /// case, activation swaps the project selection both ways,
    /// legend linkage unions the displacement ranges, and a
    /// vanished selection falls back instead of blanking.
    #[test]
    fn per_view_result_compare_and_legend_link() {
        let mut app = empty_app();
        app.load_preset(apus::model::PresetModel::BuildingDesign);
        app.run_solve();
        let a = app.project.analysis.as_ref().expect("solved");
        assert!(a.cases.len() + a.combinations.len() >= 2, "two results");
        let second = if a.cases.len() > 1 {
            (ActiveResult::Case, a.cases[1].case.0)
        } else {
            (ActiveResult::Combination, a.combinations[0].combination.0)
        };
        let first = (
            app.project.active_result_kind(),
            app.project.active_result_id().0,
        );
        assert_ne!(first, second);
        app.set_view_layout(ViewLayout::Two);
        app.display.mode = ResultViewMode::Displacement;
        app.views[1].display.mode = ResultViewMode::Displacement;
        app.views[1].result = second;
        // Legend linkage: union range over both views.
        app.view_prefs.legend_link = true;
        refresh_legend_links(&mut app);
        let linked = app
            .legend_link_ranges
            .get(apus::result_view::LEGEND_DISPLACEMENT)
            .copied()
            .expect("linked displacement range");
        assert_eq!(linked.0, 0.0);
        assert!(linked.1 > 0.0);
        let leg = app.legend_for(apus::result_view::LEGEND_DISPLACEMENT);
        assert_eq!(leg.linked_range, Some(linked));
        assert_eq!(leg.range(0.0, 1.0), linked, "linked beats auto");
        // Activation swaps the displayed result both ways.
        app.activate_view(1);
        assert_eq!(
            (
                app.project.active_result_kind(),
                app.project.active_result_id().0
            ),
            second
        );
        app.activate_view(0);
        assert_eq!(
            (
                app.project.active_result_kind(),
                app.project.active_result_id().0
            ),
            first
        );
        // Vanished selection falls back to the active one.
        app.views[1].result = (ActiveResult::Case, 999_999);
        reconcile_view_results(&mut app);
        assert_eq!(app.views[1].result, first);
    }

    /// U4c2 workspace presets set module / layout / mode without
    /// touching the model.
    #[test]
    fn workspace_presets_apply() {
        let mut app = empty_app();
        app.apply_workspace_preset(4);
        assert_eq!(app.view_count(), 2);
        assert!(app.view_prefs.camera_link && app.view_prefs.legend_link);
        // GUI fixes (2383c31): no analysis result yet, so the
        // second view stays on Model instead of an empty Deformed.
        assert_eq!(app.views[1].display.mode, ResultViewMode::Model);
        app.apply_workspace_preset(1);
        assert_eq!(app.view_count(), 1);
        assert_eq!(app.display.mode, ResultViewMode::Model);
        assert_eq!(app.module, crate::ui::module::WorkModule::Model);
    }
    /// P3a: New Window copies the active viewport into a
    /// floating window and activates it; the shared cap refuses
    /// more (with a hint), and preset layouts never collide
    /// with a floating index.
    #[test]
    fn floating_new_window_copy_cap_and_layout_collision() {
        let mut app = empty_app();
        app.camera.set_view(StandardView::Front);
        app.display.show_grid = false;
        assert!(app.new_floating_window());
        assert_eq!(app.floating_views.len(), 1);
        assert!(app.active_is_floating());
        assert_eq!(app.total_view_count(), 2);
        assert_eq!(app.view_count(), 1, "tree unchanged");
        assert!(app.camera.is_view(StandardView::Front), "copied");
        assert!(!app.display.show_grid, "display copied");
        // Editing the floating view does not touch the tree view.
        app.camera.set_view(StandardView::Top);
        app.activate_view(0);
        assert!(app.camera.is_view(StandardView::Front));
        // Preset grow must not take the floating index as a leaf.
        let floating_idx = app.floating_views[0].view_idx;
        app.set_view_layout(ViewLayout::Four);
        assert_eq!(app.view_count(), 4);
        assert!(
            !app.view_tree.leaves().contains(&floating_idx),
            "leaf/floating index collision"
        );
        assert_eq!(app.total_view_count(), 5);
        // Shared cap: tree + floating together.
        app.view_prefs.max_viewports = 5;
        let msgs = app.messages.len();
        assert!(!app.new_floating_window(), "cap refuses");
        assert_eq!(app.floating_views.len(), 1);
        assert!(app.messages.len() > msgs, "cap refusal hints");
        assert!(!app.split_active_view(true), "split shares the cap");
    }

    /// P3a pitfall 8: closing the active floating window (OS
    /// close mark + root reclaim, and the Close command) falls
    /// back to the first tree leaf with its live state intact;
    /// Close All closes every floating window and only those.
    #[test]
    fn floating_close_active_fallback_and_close_all() {
        let mut app = empty_app();
        app.camera.set_view(StandardView::Front);
        assert!(app.new_floating_window());
        app.camera.set_view(StandardView::Right);
        assert!(app.new_floating_window());
        assert_eq!(app.floating_views.len(), 2);
        // OS-close path: mark in child, reclaim in root.
        let closing = app.active_view;
        app.request_close_floating(closing);
        app.reclaim_pending_floating();
        assert_eq!(app.floating_views.len(), 1);
        assert_eq!(app.active_view, 0, "fallback to first tree leaf");
        assert!(
            app.camera.is_view(StandardView::Front),
            "live state is the tree view, not the closed snapshot"
        );
        // Close command refuses while the tree view is active.
        assert!(!app.close_active_floating());
        // Close All from the tree: floating gone, tree stays.
        assert_eq!(app.close_all_floating(), 1);
        assert!(app.floating_views.is_empty());
        assert_eq!(app.view_count(), 1);
        assert_eq!(app.active_view, 0);
        // Close All while a floating view is active also falls back.
        assert!(app.new_floating_window());
        assert!(app.active_is_floating());
        assert_eq!(app.close_all_floating(), 1);
        assert_eq!(app.active_view, 0);
        assert!(app.camera.is_view(StandardView::Front));
    }

    /// P3a pitfall 5: render ids are monotonic and never
    /// reused — a recycled views index (close then reopen)
    /// gets a fresh id, and the GPU prune retain set covers
    /// floating windows too.
    #[test]
    fn floating_render_ids_monotonic_never_reused() {
        let mut app = empty_app();
        let tree_id = app.render_id_for(0);
        assert!(app.new_floating_window());
        let first = app.floating_views[0].render_id;
        assert!(first > tree_id);
        // Prune retain includes the floating render id.
        app.schedule_gpu_prune();
        let retain = app.pending_gpu_prune.clone().unwrap();
        assert!(retain.contains(&tree_id) && retain.contains(&first));
        assert!(app.close_active_floating());
        app.schedule_gpu_prune();
        let retain = app.pending_gpu_prune.clone().unwrap();
        assert!(!retain.contains(&first), "closed id evicted");
        // Reopen: same views index may recycle, id must not.
        assert!(app.new_floating_window());
        let second = app.floating_views[0].render_id;
        assert!(second > first, "monotonic, never reused");
        assert_ne!(
            app.floating_views[0].viewport_id(),
            egui::ViewportId::from_hash_of(("apus-floating-view", first)),
            "OS window identity not reused either"
        );
    }

    /// P3b: Next/Previous cycle over tree leaves + floating
    /// windows (one Next command), wrapping both ways; the
    /// returned target identifies the floating window the
    /// command layer Focus-raises.
    #[test]
    fn floating_cycle_next_previous_includes_floating() {
        let mut app = empty_app();
        assert_eq!(app.cycle_view(), None, "single viewport does not cycle");
        assert!(app.new_floating_window());
        let floating_idx = app.floating_views[0].view_idx;
        assert_eq!(app.active_view, floating_idx);
        // Next from floating wraps to the tree leaf; next again
        // lands back on the floating window.
        assert_eq!(app.cycle_view(), Some(0));
        assert_eq!(app.cycle_view(), Some(floating_idx));
        assert!(app.floating_viewport_id(floating_idx).is_some());
        assert!(app.floating_viewport_id(0).is_none());
        // Previous reverses the same cycle.
        assert_eq!(app.cycle_view_prev(), Some(0));
        assert_eq!(app.cycle_view_prev(), Some(floating_idx));
        // Split tree + floating: order is leaves, then floating.
        app.activate_view(0);
        assert!(app.split_active_view(true));
        let order = app.all_view_indices();
        assert_eq!(order.len(), 3);
        assert_eq!(*order.last().unwrap(), floating_idx);
        app.activate_view(order[0]);
        assert_eq!(app.cycle_view(), Some(order[1]));
        assert_eq!(app.cycle_view(), Some(floating_idx));
        assert_eq!(app.cycle_view(), Some(order[0]), "wraps");
        assert_eq!(app.cycle_view_prev(), Some(floating_idx));
    }

    /// P3b pitfall 1 regression: camera linkage, legend linkage
    /// and result reconcile all include floating viewports — a
    /// floating view whose result vanished in a re-solve falls
    /// back to the active selection instead of blanking.
    #[test]
    fn floating_linkage_and_result_reconcile() {
        let mut app = empty_app();
        app.load_preset(apus::model::PresetModel::BuildingDesign);
        app.run_solve();
        let a = app.project.analysis.as_ref().expect("solved");
        let second = if a.cases.len() > 1 {
            (ActiveResult::Case, a.cases[1].case.0)
        } else {
            (ActiveResult::Combination, a.combinations[0].combination.0)
        };
        let first = (
            app.project.active_result_kind(),
            app.project.active_result_id().0,
        );
        assert_ne!(first, second);
        // Tree single + one floating window on the second result.
        app.display.mode = ResultViewMode::Displacement;
        assert!(app.new_floating_window());
        let floating_idx = app.floating_views[0].view_idx;
        app.display.mode = ResultViewMode::Displacement;
        app.views[floating_idx].result = second;
        app.activate_view(0);
        // Legend linkage unions tree + floating ranges even with
        // a single tree leaf.
        app.view_prefs.legend_link = true;
        refresh_legend_links(&mut app);
        let linked = app
            .legend_link_ranges
            .get(apus::result_view::LEGEND_DISPLACEMENT)
            .copied()
            .expect("linked range includes the floating view");
        assert!(linked.1 > 0.0);
        // Camera linkage propagates the active camera into the
        // inactive floating snapshot.
        app.view_prefs.camera_link = true;
        app.camera.set_view(StandardView::Right);
        app.propagate_camera_link();
        assert!(app.views[floating_idx].camera.is_view(StandardView::Right));
        // Vanished floating result falls back to the active one.
        app.views[floating_idx].result = (ActiveResult::Case, 999_999);
        reconcile_view_results(&mut app);
        assert_eq!(app.views[floating_idx].result, first);
    }

    /// P3b persistence: floating geometry + active mark + view
    /// state round-trip through the additive key (tree single
    /// included), reopen on startup, truncate over the
    /// GUI-editable cap with a count for the hint, and clear
    /// both keys when no floating window is open.
    #[test]
    fn floating_layout_persistence_round_trip_and_truncate() {
        let mut app = empty_app();
        app.camera.set_view(StandardView::Front);
        assert!(app.new_floating_window());
        let floating_idx = app.floating_views[0].view_idx;
        app.camera.set_view(StandardView::Top);
        app.display.show_grid = false;
        app.floating_views[0].last_pos = Some(egui::pos2(1500.0, 120.0));
        app.floating_views[0].last_size = [760.0, 540.0];
        // Single tree leaf + floating still saves the layout.
        let saved = app.saved_multiview().expect("floating layout saves");
        assert_eq!(saved.tree, SplitNode::Leaf(0));
        assert_eq!(saved.active, 0, "multiview active stays a tree leaf");
        let floating = app.saved_floating_views();
        assert_eq!(floating.len(), 1);
        assert_eq!(floating[0].view_idx, floating_idx);
        assert_eq!(floating[0].position, Some([1500.0, 120.0]));
        assert_eq!(floating[0].size, [760.0, 540.0]);
        assert!(floating[0].active);
        // Serde round-trip, then reopen in a fresh app.
        let saved: SavedMultiView =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        let floating: Vec<SavedFloatingView> =
            serde_json::from_str(&serde_json::to_string(&floating).unwrap()).unwrap();
        let clean = sanitized_floating_views(floating, &saved.tree, saved.views.len())
            .expect("valid floating set");
        let mut app2 = empty_app();
        app2.restore_multiview(saved.sanitized().unwrap());
        assert_eq!(app2.restore_floating_views(clean), 0, "nothing truncated");
        assert_eq!(app2.floating_views.len(), 1);
        assert_eq!(
            app2.active_view, floating_idx,
            "active window reopens active"
        );
        assert!(
            app2.camera.is_view(StandardView::Top),
            "view state restored"
        );
        assert!(!app2.display.show_grid);
        assert_eq!(
            app2.floating_views[0].initial_pos,
            Some(egui::pos2(1500.0, 120.0))
        );
        assert_eq!(app2.floating_views[0].initial_size, [760.0, 540.0]);
        assert!(
            !app2.floating_views[0].rescue_done,
            "restored window rescues"
        );
        // Over the (lowered) cap: truncate + report the count.
        let mut app3 = empty_app();
        assert!(app3.new_floating_window());
        assert!(app3.new_floating_window());
        let saved3 = app3.saved_multiview().unwrap();
        let floating3 = app3.saved_floating_views();
        assert_eq!(floating3.len(), 2);
        let mut app4 = empty_app();
        app4.view_prefs.max_viewports = 2;
        app4.restore_multiview(saved3.sanitized().unwrap());
        let clean3 =
            sanitized_floating_views(floating3, &app4.view_tree.clone(), app4.views.len()).unwrap();
        assert_eq!(app4.restore_floating_views(clean3), 1, "one over cap");
        assert_eq!(app4.total_view_count(), 2, "cap respected");
        // Closing every floating window clears the floating key;
        // the single viewport itself still saves (V2a).
        app2.close_all_floating();
        assert!(app2.saved_floating_views().is_empty());
        // Parked view slots may ride along; the tree is one leaf.
        assert_eq!(app2.saved_multiview().unwrap().tree.leaves().len(), 1);
    }

    /// P3b: Reset Layout closes floating windows too.
    #[test]
    fn reset_layout_closes_floating() {
        let mut app = empty_app();
        assert!(app.new_floating_window());
        assert!(app.active_is_floating());
        let ctx = egui::Context::default();
        app.execute_command(crate::ui::commands::Command::ResetLayout, &ctx);
        assert!(app.floating_views.is_empty());
        assert_eq!(app.view_count(), 1);
        assert_eq!(app.active_view, 0);
        assert_eq!(app.saved_multiview().unwrap().tree.leaves().len(), 1);
        assert!(app.saved_floating_views().is_empty());
    }

    /// P3a pitfall 7: capture routing names the floating child
    /// window while a floating viewport is active, the root
    /// otherwise — for both screenshot paths (decision fn +
    /// app state).
    #[test]
    fn capture_guard_targets_active_window() {
        assert_eq!(capture_target_for(None), CaptureTarget::Root);
        let id = egui::ViewportId::from_hash_of("floating-test");
        assert_eq!(capture_target_for(Some(id)), CaptureTarget::Floating(id));
        let mut app = empty_app();
        assert_eq!(app.capture_target(), CaptureTarget::Root);
        assert!(app.new_floating_window());
        assert_eq!(
            app.capture_target(),
            CaptureTarget::Floating(app.floating_views[0].viewport_id())
        );
        app.activate_view(0);
        assert_eq!(app.capture_target(), CaptureTarget::Root);
    }
}
