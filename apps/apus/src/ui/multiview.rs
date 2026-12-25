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

use apus::app_state::ActiveResult;
use apus::camera::{Camera3D, StandardView};
use apus::display::{PlateDisplay, ResultDisplayState, ResultViewMode, SolidDisplay};
use apus::edit_model::LoadCaseId;
use structural_analysis::FrameAnalysisResult3D;

use crate::ViewportApp;

use apus::multiview::{SPLITTER, clamp_frac};
pub use apus::multiview::{SavedMultiView, SavedView, SplitNode, ViewLayout};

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

impl ViewportApp {
    /// Number of viewports currently shown.
    pub fn view_count(&self) -> usize {
        self.view_tree.count()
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
        if self.active_view >= layout.count() {
            self.activate_view(0);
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
        while self.views.len() < layout.count() {
            let v = self.seed_view(seeds[self.views.len().min(3)], aspect);
            self.views.push(v);
        }
        self.view_tree = layout.tree();
        self.schedule_gpu_prune();
        self.persist_settings();
    }

    pub(crate) fn schedule_gpu_prune(&mut self) {
        self.pending_gpu_prune = Some(
            self.view_tree
                .leaves()
                .into_iter()
                .map(|i| i as u32)
                .collect(),
        );
    }

    /// Make viewport `idx` the active one (commands, toolbar,
    /// drawing and capture act on it from the next frame).  Its
    /// result selection becomes the project's displayed result.
    pub fn activate_view(&mut self, idx: usize) {
        if idx == self.active_view || !self.view_tree.leaves().contains(&idx) {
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
        self.persist_settings();
    }

    /// Activate the next viewport in draw order (wraps).
    pub fn cycle_view(&mut self) {
        let leaves = self.view_tree.leaves();
        if leaves.len() < 2 {
            return;
        }
        let pos = leaves
            .iter()
            .position(|&i| i == self.active_view)
            .unwrap_or(0);
        self.activate_view(leaves[(pos + 1) % leaves.len()]);
    }

    /// Free-split the active viewport (`vertical` = side by side).
    /// The new viewport duplicates the active camera / display /
    /// result (comparison-ready) and becomes active.  Refused at
    /// the GUI-editable viewport cap.
    pub fn split_active_view(&mut self, vertical: bool) -> bool {
        let cap = self.view_prefs.max_viewports.max(1) as usize;
        if self.view_count() >= cap {
            return false;
        }
        self.views[self.active_view] = ViewState::capture(self);
        let leaves = self.view_tree.leaves();
        let new_idx = (0..self.views.len())
            .find(|i| !leaves.contains(i))
            .unwrap_or(self.views.len());
        let seed = ViewState::capture(self);
        if new_idx == self.views.len() {
            self.views.push(seed);
        } else {
            self.views[new_idx] = seed;
        }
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
        if self.view_count() < 2 {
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
                self.activate_view(0);
                // Comparison-ready: same camera + linked legends,
                // displacement | deformed; pick another case in
                // the second viewport for a true comparison.
                self.view_prefs.camera_link = true;
                self.view_prefs.legend_link = true;
                if self.views.len() > 1 {
                    self.views[1].camera = self.camera.clone();
                }
                if self.analysis_result().is_some() {
                    self.display.mode = ResultViewMode::Displacement;
                    if self.views.len() > 1 {
                        self.views[1].display.mode = ResultViewMode::Deformed;
                    }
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

    /// The persistable multi-viewport layout, or `None` for the
    /// plain single viewport (settings key then absent, so a
    /// single-view user's file stays as before).
    pub fn saved_multiview(&self) -> Option<SavedMultiView> {
        if self.view_count() < 2 {
            return None;
        }
        let mut views: Vec<SavedView> = self.views.iter().map(|v| saved_view_from(v)).collect();
        // The active snapshot may lag the live fields; refresh it.
        if let Some(s) = views.get_mut(self.active_view) {
            *s = saved_view_from(&ViewState::capture(self));
        }
        Some(SavedMultiView {
            tree: self.view_tree.clone(),
            active: self.active_view,
            views,
        })
    }

    /// Restore a saved layout at startup (already sanitised).
    /// Live fields take the active viewport's state; its result
    /// selection becomes the project's (validated again once a
    /// model is solved — a missing result falls back on draw).
    pub fn restore_multiview(&mut self, saved: SavedMultiView) {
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
    if app.view_count() < 2 || !app.view_prefs.legend_link {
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
    let leaves = app.view_tree.leaves();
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
    for &idx in &app.view_tree.leaves() {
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
    if app.view_count() < 2 {
        app.view_render_id = app.active_view as u32;
        app.view_interactive = true;
        refresh_legend_links(app);
        super::frametime::timed("viewport", || super::viewport::show_viewport(app, ui));
        return;
    }
    reconcile_view_results(app);
    // Camera linkage: inactive viewports follow the active camera.
    if app.view_prefs.camera_link {
        for &idx in &app.view_tree.leaves() {
            if idx != app.active_view {
                app.views[idx].camera = app.camera.clone();
            }
        }
    }
    refresh_legend_links(app);
    let rect = ui.available_rect_before_wrap();
    let mut rects = Vec::new();
    app.view_tree.rects(rect, &mut rects);
    let mut handles = Vec::new();
    app.view_tree.splitters(rect, &mut Vec::new(), &mut handles);
    // Clear the activation pick-suppression flag once the button is released.
    let pointer = ui.input(|i| i.pointer.clone());
    if !pointer.primary_down() && !pointer.primary_pressed() {
        app.suppress_next_pick_until_release = false;
    }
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
    }
    for (idx, r) in &rects {
        let idx = *idx;
        let active = idx == app.active_view;
        app.view_render_id = idx as u32;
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
        } else if app.view_prefs.camera_link {
            // Propagate this frame's gesture to views drawn later.
            for &other in &app.view_tree.leaves() {
                if other != idx {
                    app.views[other].camera = app.camera.clone();
                }
            }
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
    for (path, vertical, handle) in handles {
        splitter(app, ui, rect, &path, vertical, handle);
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
    use apus::multiview::MIN_VIEW;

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
        // Single viewport saves nothing (settings key absent).
        let single = empty_app();
        assert!(single.saved_multiview().is_none());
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
        // No analysis result yet: the preset must not force a result
        // mode onto the second viewport (Deformed only once results exist).
        assert_ne!(app.views[1].display.mode, ResultViewMode::Deformed);
        app.apply_workspace_preset(1);
        assert_eq!(app.view_count(), 1);
        assert_eq!(app.display.mode, ResultViewMode::Model);
        assert_eq!(app.module, crate::ui::module::WorkModule::Model);
    }
}
