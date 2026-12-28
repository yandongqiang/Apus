//! Desktop application — egui + eframe.
//!
//! Release builds on Windows use the `windows` subsystem (no console
//! window on double-click; yan decision 2026-12-14).  Debug builds
//! keep the console.  `NX_CONSOLE=1` allocates a console at startup
//! and panics are appended to a log file — see `ui::diagnostics`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//!
//! Run with: `cargo run -p apus` (binary name: `apus`).
//!
//! Command line (release D1 round): `apus [project.apm]` opens
//! that project at startup (also how drag-onto-exe and, from D2, the
//! `.apm` file association launch it); `--version` / `--help`
//! print and exit; unknown flags are ignored.
//!
//! This file defines the [`ViewportApp`] state, its `eframe::App`
//! implementation (which orchestrates the panel modules in [`ui`]), and the
//! `main()` entry point.  The application command logic lives in
//! [`ui::actions`]; all rendering lives in the other [`ui`] submodules.

// The UI module tree is part of the binary crate so it can reach the
// application state defined below.
mod ui;

/// Procedural 雨燕 Apus icon (shared with `build.rs` for the exe icon).
mod app_icon;

use apus::{
    app_state::{AppMessage, Project},
    camera::Camera3D,
    display::ResultDisplayState,
    edit_history::EditHistory,
    edit_model::{MemberId, MemberPointLoad3D, NodalLoadSpec, NodeId, SupportSpec},
    model, persistence,
    scene::ViewportScene,
    selection::{SelectionFilter, SelectionSet, SelectionState},
};

use apus::i18n::tr;
use apus::trf;
use ui::WorkModule;
use ui::inspector::RightPanelMode;
use ui::status::BottomTab;

/// Minimum inner window size (points).
///
/// The window is undecorated and its chrome (title bar, module strip, status
/// line) is drawn by the app, so it must not be squeezable into a size where
/// the custom title bar and resize grips become unusable.
const MIN_INNER_SIZE: [f32; 2] = [700.0, 450.0];

/// The window title.  Taskbar / OS text and the handle `ui::titlebar` uses to
/// ask Windows for rounded corners — a single constant so the two can never
/// drift apart.  Product name decided by yan 2026-12-15: 雨燕 Apus.
const WINDOW_TITLE: &str = "雨燕 Apus";

// ── App state ───────────────────────────────────────────────────────────
struct ViewportApp {
    project: Project,
    scene: Option<ViewportScene>,
    /// Plate elements of the scene (rebuilt with it).
    plate_scene: std::sync::Arc<apus::scene::PlateScene>,
    /// Plate display options (contour component, free edges).
    plate_display: apus::display::PlateDisplay,
    /// Solid elements of the scene (rebuilt with it).
    solid_scene: std::sync::Arc<apus::scene::SolidScene>,
    /// Solid display options (contour component, free faces).
    solid_display: apus::display::SolidDisplay,
    /// Bumped every time `scene` is replaced (edit, undo, load, clear): part
    /// of the viewport geometry-cache key.
    scene_gen: u64,
    /// Viewport geometry cache (scene mesh + selection overlay).
    geom_cache: ui::gl_renderer::GeomCache,
    camera: Camera3D,
    /// Multi-viewport split tree (U4c1 presets + U4c2 free
    /// splitting); persisted in the settings file (`multiview`
    /// key) and restored on startup.
    view_tree: ui::multiview::SplitNode,
    /// Per-viewport snapshots; `views[active_view]` mirrors the live
    /// `camera` / `display` fields (the active viewport).  May hold
    /// parked snapshots beyond the tree's leaves (shrink / close).
    views: Vec<ui::multiview::ViewState>,
    active_view: usize,
    /// P3a floating windows: viewports living in their own OS
    /// window (egui immediate child viewport), separate from the
    /// split tree.  Each entry occupies a `views` index that is
    /// not a tree leaf; `active_view` may point at one.  P3b:
    /// linkage traversal (camera / legend / result reconcile),
    /// Next/Previous cycling and layout persistence (additive
    /// `floating_views` key) all include floating views.
    floating_views: Vec<ui::multiview::FloatingView>,
    /// Monotonic GPU render-id allocator (P3a pitfall 5): ids are
    /// never reused, so a recycled `views` index can never read a
    /// closed viewport's GPU target while a prune is pending.
    next_render_id: u32,
    /// Render id per `views` index (`None` = parked / closed; a
    /// fresh id is allocated when the index goes live again).
    view_render_ids: Vec<Option<u32>>,
    /// Monotonic floating-window numbering for OS titles.
    next_floating_seq: u32,
    /// U4c2 legend linkage: union colour ranges per legend key
    /// across viewports (empty when single-view or linkage off),
    /// injected by `legend_for`; `legend_link_key` caches the
    /// inputs they were computed from.
    legend_link_ranges: std::collections::HashMap<String, (f64, f64)>,
    legend_link_key: u64,
    /// Viewport currently being drawn (renderer resource key) and
    /// whether it takes input (only the active viewport does).
    view_render_id: u32,
    view_interactive: bool,
    /// Suppress pick / box-select until the primary button is released
    /// after activating an inactive viewport (prevents accidental selection).
    suppress_next_pick_until_release: bool,
    /// Window the pick suppression belongs to (P3a pitfall 6):
    /// it clears on release in that window, or on a release seen
    /// in another window (dragged out and released there) — never
    /// merely because the root window's pointer is up while the
    /// button is still held in a floating window.
    suppress_pick_viewport: Option<egui::ViewportId>,
    /// `(window, frame)` passes `handle_shortcuts` already ran
    /// for (P3a pitfall 2 double-trigger guard; root + floating
    /// callbacks both call it, key events arrive per window).
    shortcut_passes: Vec<(egui::ViewportId, u64)>,
    /// Live viewport IDs to retain when pruning closed GPU render targets.
    pending_gpu_prune: Option<Vec<u32>>,
    /// Authoritative multi-selection (Phase P6).
    selected: SelectionSet,
    /// Single-entity projection of [`selected`](Self::selected): the
    /// *primary* (last-clicked) entity.  Kept in lock-step with
    /// [`selected`](Self::selected) by [`ViewportApp::set_selection`]; it exists
    /// only so the legacy single-entity consumers (`ui/diagrams.rs`,
    /// `ui/section.rs`) keep reading a plain [`SelectionState`].
    selection: SelectionState,
    display: ResultDisplayState,
    messages: Vec<AppMessage>,
    member_edit: MemberEditBuffer,
    project_path: Option<std::path::PathBuf>,
    /// Path of the last successfully opened / saved project.  Restored from
    /// settings at startup and re-persisted on every successful open / save, so
    /// **Open** / **Save** work immediately without re-typing a path.
    last_project_path: Option<std::path::PathBuf>,
    saved_fingerprint: Option<u64>,
    /// Project Information (name + description) as last saved /
    /// loaded (U4b).  Compared against the live values for the
    /// dirty flag; editing them never bumps the model revision.
    saved_project_info: Option<(String, String)>,
    /// Inspector layer-2 group the next frame must expand and
    /// scroll to (U4b Display / Project Information commands).
    inspector_focus: Option<ui::inspector::InspectorGroup>,
    file_path_input: String,
    /// One-shot request raised when Open / Save has no usable path: the left
    /// panel's "Project file" section expands and focuses its path field on the
    /// next frame, guiding the user instead of dead-ending.  In-memory only.
    focus_project_path: bool,
    show_unsaved_dialog: bool,
    pending_action: PendingAction,
    history: EditHistory,
    /// Active MIDAS-style work module, driven by the Ribbon tab; it
    /// selects the inspector sections.  Pure view state — it never
    /// changes the model.
    module: WorkModule,
    /// Active bottom-dock tab.
    bottom_tab: BottomTab,
    /// U2 Messages filter: 0 all, 1 problems, 2 warnings, 3 errors, 4 info.
    message_filter: u8,
    /// Show Todo Ribbon entries (U2; Preferences ▸ General).
    show_unimplemented: bool,
    /// Whether the Messages / Results dock is collapsed.  Kept in memory only
    /// (not persisted): a collapsed dock frees its space for the viewport.
    bottom_dock_collapsed: bool,
    /// Whether the right-hand inspector panel is collapsed.  Kept in memory
    /// only (not persisted): a collapsed panel is not created at all, so the
    /// viewport reclaims its space.
    inspector_collapsed: bool,
    /// Whether the left Project panel is collapsed (Phase 159-B).
    left_panel_collapsed: bool,
    /// Active right-panel mode (Inspector / Agent / Outline, Phase 159-B).
    right_panel_mode: RightPanelMode,
    /// Section-module builder state (definition + cached properties).
    section_editor: ui::section::SectionEditorState,
    /// egui chrome theme (true = dark).
    dark_mode: bool,
    /// Path of the persisted app-settings file.
    settings_path: std::path::PathBuf,
    /// `dark_mode` value last written to the settings file.
    last_persisted_dark_mode: bool,
    /// Interface font scale (GUI round G2): one of
    /// `persistence::FONT_SCALES`, applied as the egui zoom factor each
    /// frame and persisted in the settings file.
    font_scale: f32,
    /// `font_scale` value last written to the settings file.
    last_persisted_font_scale: f32,
    /// UI language code as stored in the settings file (`None` = never
    /// chosen → default 中文); the live language is `apus::i18n`.
    language_setting: Option<String>,
    /// Persisted GPU backend choice (`AppSettings::gpu_backend`); applied
    /// at the next launch.
    gpu_backend_setting: Option<String>,
    /// egui_dock workspace layout (GUI optimisation round, item 3).
    dock: ui::dock::DockUi,
    /// Running background job (GUI optimisation round, item 4).
    job: Option<ui::jobs::Job>,
    /// Request replayed after the running analysis job succeeds.
    job_followup: Option<ui::jobs::Followup>,
    /// Last job failure (shown by the dialog that started it).
    job_error: Option<(ui::jobs::JobKind, String)>,
    /// Close requested while a job runs: the confirm dialog is up.
    exit_job_dialog: bool,
    /// The user chose "cancel and exit" — let the next close through.
    exit_confirmed: bool,
    /// Preferences dialog open section (U2 single settings dialog).
    preferences: Option<ui::preferences::PrefSection>,
    /// Persisted view options (corner triad,
    /// perspective + perspective FOV).
    view_prefs: apus::display::ViewPrefs,
    /// Window geometry for persistence (GUI round G4): native points,
    /// last *restored* size/position plus the maximized flag, captured
    /// each frame (see the capture in `ui()`).
    window_prefs: Option<persistence::WindowPrefs>,
    /// One-shot off-screen rescue check done (G4): after the first
    /// frames, a clearly unreachable restored position is pulled back.
    window_rescue_done: bool,
    /// Entity that was under the cursor when the viewport context menu opened
    /// (captured on the right-click frame so the menu content is stable).
    ctx_menu_target: SelectionState,
    /// Double-click quick-edit popup state; `None` = closed.
    quick_edit: Option<QuickEdit>,
    /// Boundary quick-add popup state (Support / Node Load / Mem Load,
    /// opened from the Boundary menu or the command palette); `None` = closed.
    boundary_popup: Option<BoundaryPopup>,
    /// Screen position where a rubber-band box-select drag began
    /// (a plain primary drag), or `None` when no box select is active.
    box_select_start: Option<egui::Pos2>,
    /// Selection filter (GUI round G3): restricts click / box / polygon
    /// selection; session-only, default = everything allowed.
    sel_filter: SelectionFilter,
    /// Entity under the cursor (GUI round G3 hover highlight); set by
    /// the unified hover tooltip, `None` when nothing is hovered.
    hover_target: SelectionState,
    /// Live box-select count cache (GUI round G3): (computed at, count),
    /// recomputed at most every ~80 ms while dragging.
    box_live: std::cell::Cell<Option<(std::time::Instant, usize)>>,
    /// Debug screenshot hook: fake box-select band (G3 demo only).
    demo_box_band: Option<egui::Rect>,
    /// Command Palette state (Phase 159-A, Ctrl+Shift+P); in-memory only.
    palette: ui::palette::PaletteState,
    /// Load-module view state: staging buffer for a new load case's name.
    new_case_name: String,
    /// Load-module view state: staging buffer for a new combination's name.
    new_combo_name: String,
    /// Combination currently open in the combination term editor.
    editing_combination: Option<apus::edit_model::LoadCaseId>,
    /// Staged combination terms `(case, factor)` for the term editor; the
    /// model is updated only when the user applies.
    combo_terms_buffer: Vec<(apus::edit_model::LoadCaseId, f64)>,
    /// Active MIDAS Civil NX ribbon tab (index into `ui::nx::registry::TABS`).
    nx_tab: usize,
    /// Active mode (Load Type / Result Type) of the current ribbon tab.
    nx_mode: usize,
    /// Placeholder shown in the "Not implemented" dialog; `None` = closed.
    nx_placeholder: Option<ui::nx::ribbon::PlaceholderInfo>,
    /// Active Tree Menu tab of the left panel.
    tree_tab: ui::nx::panes::TreeTab,
    /// U4a left-browser category filter (session only): matches
    /// category / material / section / group names only — the
    /// browser stays summary-only, never per-entity.
    tree_filter: String,
    /// Table shown in the bottom dock's Table window.
    table_kind: ui::nx::panes::TableKind,
    /// Table filter / sort / columns / export state (tail round G).
    table_ui: ui::nx::tables::TableUi,
    /// Civil NX P2 windows (unit system, UCS, modeling ops, query, table edit).
    p2: ui::nx::p2::P2State,
    /// Civil NX P3 windows (material, section, tapered group, assign).
    p3: ui::nx::p3::P3State,
    /// Civil NX P4 Boundary windows.
    p4: ui::nx::p4::P4State,
    /// Civil NX P5 Load windows.
    p5: ui::nx::p5::P5State,
    /// Civil NX P6 dynamic / stability windows.
    p6: ui::nx::p6::P6State,
    /// Civil NX P7 moving-load windows and viewport overlays.
    p7: ui::nx::p7::P7State,
    /// Civil NX P8 construction-stage / tendon windows and overlays.
    p8: ui::nx::p8::P8State,
    /// Civil NX P9 PSC design windows, results and the ratio map.
    p9: ui::nx::p9::P9State,
    /// Steel design (GB 50017) windows, results and the ratio map.
    steel: ui::nx::steel::SteelState,
    /// RC design (GB 50010) windows, results and the ratio map.
    concrete: ui::nx::concrete::ConcreteState,
    steel_intl: ui::nx::steel_intl::SteelIntlState,
    /// Timber design (GB 50005 / EC5) windows, results and the ratio map.
    timber: ui::nx::timber::TimberState,
    /// Seismic design (GB 50011) windows, results and the ratio map.
    seismic: ui::nx::seismic::SeismicState,
    /// Composite bridge design windows, results and the ratio map.
    composite: ui::nx::composite::CompositeState,
    /// Building design (SRC / plate-wall RC / punching) windows and map.
    building: ui::nx::building::BuildingState,
    /// Bridge design deepening windows and ratio map.
    bridge_design: ui::nx::bridgedesign::BridgeDesignState,
    /// Connection design (GB 50017 Ch. 11 / AISC J) windows and results.
    connections: ui::nx::connections::ConnState,
    /// Import/export, results output and MCT shell windows.
    io: ui::nx::io::IoState,
    /// Analysis-round dialogs (time history / pushover / harmonic / …).
    analysis_round: ui::nx::analysis::AnalysisState,
    /// Civil NX P10 cable / cable-bridge windows and the cable force overlay.
    p10: ui::nx::p10::P10State,
    p10b: ui::nx::p10b::P10bState,
    /// Structure tab: general-structure wizards.
    general: ui::nx::general::GenState,
    /// Plate dialogs.
    plates_ui: ui::nx::plate::PlateState,
    /// Solid dialogs.
    solids_ui: ui::nx::solid::SolidState,
    /// Selection tools (polygon / by number / property / plane) and the
    /// plate inspector buffer (interaction & selection round).
    select_ui: ui::nx::select::SelectUi,
    batch: ui::nx::batch::BatchUi,
    /// Model Checker dialog (quick-wins round).  Ribbon + palette only.
    checker_ui: ui::nx::checker::CheckerUi,
    /// About dialog open (quick-wins round).  Ribbon + palette only.
    about_open: bool,
    /// Structural toolbox dialog (yan 2026-12-23; T1 first batch).
    /// Ribbon + palette only.
    toolbox: ui::nx::toolbox::ToolboxState,
    /// X2 cheap entries (post-V1 scope check part C).
    x2: ui::nx::x2cheap::X2State,
    /// W1 cheap entries (post-V2 scope check).
    w1: ui::nx::w1::W1State,
    gd: ui::nx::gd::GdState,
    if_state: ui::nx::initial_forces::IfState,
    csps_state: ui::nx::csps::CsPsState,
    /// Update check (release D3): banner + About controls, prompt only.
    update: ui::update::UpdateUi,
    /// Snap, point picking, zoom window, view history, named views and
    /// Select Previous (snap & views round).
    snapview: ui::nx::snapview::SnapViewUi,
    /// Stage slider, C.S. view options, hover values, legend dialog
    /// (results & construction-stage display round).
    results_view: ui::nx::results_view::ResultsViewUi,
    /// Persisted snap settings (`AppSettings::snap`).
    snap_prefs: structural_model::snap::SnapPrefs,
    /// Parametric-drive preferences (MODELING M3, persisted in
    /// `AppSettings::param`).
    param_prefs: structural_model::storey::ParamPrefs,
    /// DXF import preferences (MODELING M4a, persisted in
    /// `AppSettings::dxf`): merge tolerance, arc segments, layer map.
    dxf_prefs: structural_model::dxf_model::DxfPrefs,
    /// Table-import preferences (MODELING M4b, persisted in
    /// `AppSettings::table_import`).
    table_prefs: structural_model::table_import::TableImportPrefs,
    /// IFC-import preferences (MODELING M4b, persisted in
    /// `AppSettings::ifc_import`).
    ifc_prefs: structural_model::ifc_import::IfcImportPrefs,
    /// Direct modeling (M1): modeling/selection mode, draw tool,
    /// in-progress chain / polygon, work plane + defaults (persisted
    /// in `AppSettings::draw`).
    draw: ui::draw::DrawUi,
    /// Capture / deformation animation (tail round H).
    capture: ui::nx::capture::CaptureUi,
    /// Calculation report + drawing atlas (PP3a).
    report_ui: ui::nx::report::ReportUi,
    /// Bridge wizards + precamber (roadmap round 2).
    bridge: ui::nx::bridge::BridgeState,
    /// Storey / grid + load completion (roadmap round 3).
    storey: ui::nx::storey::StoreyState,
    /// AI assistant pane (AI round 1; Ribbon + palette only).
    ai: ui::ai::AiUi,
    /// Navigation preferences (GUI round G1): start-page toggle, recent
    /// files, palette recent / favourite commands (persisted in settings).
    nav: persistence::NavPrefs,
    /// Start page overlay open (GUI round G1; Ribbon 首页 reopens it).
    start_open: bool,
    /// Inline notice on the start page (e.g. a recent file is missing).
    start_notice: Option<String>,
    /// Typical beam-load template library (L1, persisted in settings,
    /// cross-project).
    beam_load_templates: Vec<apus::loads::BeamLoadTemplate>,
    /// Autosave preferences (L1, persisted in settings).
    autosave_prefs: persistence::AutosavePrefs,
    /// Last autosave attempt (L1); `None` until the first tick.
    autosave_last: Option<std::time::Instant>,
    /// Fingerprint last autosaved (avoid rewriting unchanged models).
    autosave_fingerprint: Option<u64>,
    /// Pending crash-recovery offer (L1): (project, autosave) paths,
    /// shown once at startup; never auto-overwrites.
    recovery_offer: Option<(std::path::PathBuf, std::path::PathBuf)>,
    /// Recovery check done (once per launch).
    recovery_checked: bool,
}

/// Action waiting for unsaved-changes confirmation.
#[derive(Clone, PartialEq)]
enum PendingAction {
    None,
    New,
    Open,
    /// Open a specific recent file (start page, GUI round G1).
    OpenPath(std::path::PathBuf),
    Clear,
    LoadPreset(model::PresetModel),
}

/// Temporary buffer for member property editing.
///
/// Holds section (E, G, A, Iy, Iz, J) and ref_vec (rx, ry, rz) values
/// being edited in the inspector.  Values are only applied to the
/// EditModel when the user clicks "Apply".
struct MemberEditBuffer {
    /// The MemberId this buffer corresponds to.
    member_id: Option<MemberId>,
    /// Model revision the staged values were read at (U4b hard
    /// gate): if the model moved on (table / AI / undo) while the
    /// buffer is dirty and the member itself changed, Apply is
    /// blocked instead of silently overwriting the newer values.
    base_revision: u64,
    /// Snapshot of the member state the buffer was read from;
    /// buffer != snapshot means the user has staged edits.
    snapshot: Option<MemberEditSnapshot>,
    /// A conflicting external change was detected: Apply stays
    /// blocked until the user reloads (Reset) the buffer.
    conflict: bool,
    e: f64,
    g: f64,
    area: f64,
    iy: f64,
    iz: f64,
    j: f64,
    ref_x: f64,
    ref_y: f64,
    ref_z: f64,
    load_qx: f64,
    load_qy: f64,
    load_qz: f64,
    point_loads: Vec<MemberPointLoad3D>,
}

/// The member fields the edit buffer stages, as read from the
/// model (U4b revision-stamp snapshot).
#[derive(Clone, PartialEq)]
struct MemberEditSnapshot {
    e: f64,
    g: f64,
    area: f64,
    iy: f64,
    iz: f64,
    j: f64,
    ref_vec: [f64; 3],
    load: apus::edit_model::MemberUniformLoad3D,
    point_loads: Vec<MemberPointLoad3D>,
}

impl Default for MemberEditBuffer {
    fn default() -> Self {
        Self {
            member_id: None,
            base_revision: 0,
            snapshot: None,
            conflict: false,
            e: 200e9,
            g: 80e9,
            area: 1e-3,
            iy: 2e-6,
            iz: 1e-6,
            j: 3e-6,
            ref_x: 0.0,
            ref_y: 0.0,
            ref_z: 1.0,
            load_qx: 0.0,
            load_qy: 0.0,
            load_qz: 0.0,
            point_loads: Vec::new(),
        }
    }
}

/// Transient state for the double-click quick-edit popup.
///
/// Node edits use the `x/y/z` fields; member edits reuse the shared
/// [`MemberEditBuffer`] for the section numbers and carry the connectivity
/// text fields here.  Kept in memory only — never serialized.
struct QuickEdit {
    /// Entity being edited (always `Node` or `Member`).
    target: SelectionState,
    /// Screen position to anchor the popup near the cursor.
    anchor: egui::Pos2,
    /// Node coordinate as one `x, y, z` field (U2; Node targets).
    coord: String,
    coord_error: Option<String>,
    /// Member `i` / `j` node IDs as text (used for `Member` targets).
    node_i: String,
    node_j: String,
}

/// Transient state for the Boundary quick-add popups.
///
/// Each variant targets the **primary** selected entity (a node for Support /
/// Node Load, a member for Mem Load) and carries the values being edited plus
/// a one-line validation error to surface inside the popup.  Applying reuses
/// the shared [`ViewportApp`] edit paths (`commit_edit` / undo) — the popup
/// never mutates the model itself.  Kept in memory only — never serialized.
enum BoundaryPopup {
    /// Support: Fixed / Pinned / Custom (per-DOF) specification.
    Support {
        node: NodeId,
        anchor: egui::Pos2,
        spec: SupportSpec,
        error: Option<String>,
    },
    /// Nodal load: six global components (N, N·m).
    NodeLoad {
        node: NodeId,
        anchor: egui::Pos2,
        load: NodalLoadSpec,
        error: Option<String>,
    },
    /// Member load: uniform local qx/qy/qz plus an optional point load
    /// (position xi + local fx/fy/fz).
    MemLoad {
        member: MemberId,
        anchor: egui::Pos2,
        qx: f64,
        qy: f64,
        qz: f64,
        add_point: bool,
        xi: f64,
        fx: f64,
        fy: f64,
        fz: f64,
        error: Option<String>,
    },
}

impl BoundaryPopup {
    /// Screen anchor the popup was opened at.
    fn anchor(&self) -> egui::Pos2 {
        match self {
            BoundaryPopup::Support { anchor, .. }
            | BoundaryPopup::NodeLoad { anchor, .. }
            | BoundaryPopup::MemLoad { anchor, .. } => *anchor,
        }
    }

    /// Validation error to surface inside the popup, if any.
    fn error(&self) -> Option<&str> {
        match self {
            BoundaryPopup::Support { error, .. }
            | BoundaryPopup::NodeLoad { error, .. }
            | BoundaryPopup::MemLoad { error, .. } => error.as_deref(),
        }
    }

    /// Record a validation error; keeps the popup open.
    fn set_error(&mut self, msg: String) {
        match self {
            BoundaryPopup::Support { error, .. }
            | BoundaryPopup::NodeLoad { error, .. }
            | BoundaryPopup::MemLoad { error, .. } => *error = Some(msg),
        }
    }
}

impl eframe::App for ViewportApp {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        let _frame_timer = ui::frametime::FrameTimer::start();
        if ui::frametime::continuous() {
            ctx.request_repaint();
            // SP_SPIN=1: orbit the camera a little every frame (frame-time
            // benchmark of camera-only redraws).
            if ui::frametime::spin() {
                self.camera.orbit(0.01, 0.0);
            }
        }
        ui::theme::apply_theme(ctx, self.dark_mode);
        ctx.set_zoom_factor(self.font_scale);
        ui::deep_link::expire(ctx);
        // Debug screenshot hook (U3b): NX_DEEP_LINK=<Ribbon label>
        // records that label's deep-link hint as if its Ribbon
        // button had just been clicked.  Anchored labels wait ~2 s
        // so a screenshot grabber catches the highlight; banner
        // partials fire on the first pass (the banner binds only
        // to a dialog opened by the click).
        #[cfg(debug_assertions)]
        if let Ok(label) = std::env::var("NX_DEEP_LINK") {
            let id = egui::Id::unique("nx_deep_link_demo_done");
            if ctx.data(|d| d.get_temp::<bool>(id)) != Some(true)
                && let Some((cmd, section)) = ui::nx::registry::deep_link_item(&label)
            {
                let anchored = ui::nx::registry::deep_link_anchor(cmd, &label).is_some();
                let now = ctx.input(|i| i.time);
                let start_id = egui::Id::unique("nx_deep_link_demo_start");
                let start: f64 = ctx.data(|d| d.get_temp(start_id)).unwrap_or(now);
                ctx.data_mut(|d| d.insert_temp(start_id, start));
                if !anchored || now >= start + 2.0 {
                    ctx.data_mut(|d| d.insert_temp(id, true));
                    ui::deep_link::set_hint(ctx, cmd, &label, section);
                } else {
                    ctx.request_repaint();
                }
            }
        }

        // Keep the legacy single-entity projection in lock-step with the
        // authoritative multi-selection (see `ViewportApp::set_selection`).
        self.selection = self.selected.primary();

        // Capture the window geometry (cheap) so it can be persisted
        // (G4).  egui points already include the interface zoom factor,
        // while the persisted geometry / `ViewportBuilder` use native
        // points — multiply by the zoom, or a 125% interface would
        // shrink the restored window by 20% on every launch.  Size and
        // position are only captured while restored (not maximized /
        // minimized), so un-maximizing returns to the previous geometry.
        {
            let zoom = self.font_scale.max(0.1);
            let (inner, maximized, minimized, monitor) = ctx.input(|i| {
                let vp = i.viewport();
                (
                    vp.inner_rect,
                    vp.maximized.unwrap_or(false),
                    vp.minimized.unwrap_or(false),
                    vp.monitor_size,
                )
            });
            let size = ctx.input(|i| i.content_rect().size());
            let mut prefs = self.window_prefs.unwrap_or(persistence::WindowPrefs {
                width: size.x * zoom,
                height: size.y * zoom,
                x: None,
                y: None,
                maximized: false,
            });
            if !maximized && !minimized {
                prefs.width = size.x * zoom;
                prefs.height = size.y * zoom;
                if let Some(rect) = inner {
                    prefs.x = Some(rect.min.x * zoom);
                    prefs.y = Some(rect.min.y * zoom);
                }
            }
            prefs.maximized = maximized;
            self.window_prefs = prefs.sanitized().or(self.window_prefs);
            // One-shot rescue: a restored position that is clearly
            // unreachable on the current desktop (see
            // `WindowPrefs::restore_position`) is pulled to the origin
            // area instead of leaving an invisible window.
            if !self.window_rescue_done
                && let Some(rect) = inner
                && let Some(mon) = monitor
            {
                self.window_rescue_done = true;
                let probe = persistence::WindowPrefs {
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
                    ctx.send_viewport_cmd_to(
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::OuterPosition(egui::pos2(60.0, 60.0) / zoom),
                    );
                    self.messages.push(AppMessage::warning(
                        tr("The saved window position was off-screen; the window was moved back.")
                            .to_string(),
                    ));
                }
            }
        }

        // Ctrl+Shift+S capture + Ctrl+Shift+P / Ctrl+K palette
        // chords.  The same handler runs in floating-window
        // callbacks (P3a pitfall 2), so the chords work whichever
        // window has focus; capture is routed to the active
        // viewport's window (pitfall 7, never a silent wrong
        // image) and the palette still opens in the root window.
        self.handle_window_chords(ctx);

        self.update_tick(ctx);
        self.ai_tick(ctx);
        self.capture_tick(ctx);
        self.handle_shortcuts(ctx);
        // Collect a finished background job (item 4).
        self.poll_job(ctx);
        // Model editing is locked while a job runs; publish the state so
        // the dialogs (which only see `&Context`) can grey themselves out.
        ui::jobs::publish_lock(ctx, self.edit_locked());
        // Closing the window while a job runs asks first.
        if ctx.input(|i| i.viewport().close_requested())
            && self.job_running()
            && !self.exit_confirmed
        {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::CancelClose);
            self.exit_job_dialog = true;
        }

        // ── Top: title bar + menu bar + module strip ────────────────────
        ui::titlebar::show_title_bar(self, root);
        // MIDAS Civil NX shell: File button + ribbon tabs / panels.
        // (U2: the classic menu bar + module strip shell was removed;
        // undo/redo live in the title-bar quick-access row.)
        ui::nx::ribbon::show_ribbon(self, root);

        // U1: thin view toolbar under the Ribbon (both shells).
        ui::view_toolbar::show_view_toolbar(self, root);

        // ── Update banner (release D3, non-modal, dismissible) ────────
        ui::update::show_banner(self, root);

        // ── Bottom: full-width status line (outside the main workspace) ──
        // Added *before* the side panels so it spans the whole window width;
        // the main workspace (left + centre + right) is laid out above it.
        ui::status::show_status_line(self, root);

        // Debug-only dialog sweep (NX_SWEEP=<dir>; polish round, item 8).
        #[cfg(debug_assertions)]
        ui::sweep::step(self, ctx);

        // ── Modal dialogs ───────────────────────────────────────────────
        self.autosave_tick(ctx);
        ui::dialogs::show_unsaved_dialog(self, ctx);
        ui::dialogs::show_recovery_dialog(self, ctx);
        ui::dialogs::show_exit_while_running_dialog(self, ctx);
        ui::nx::ribbon::show_placeholder_dialog(self, ctx);
        ui::nx::p2::show_windows(self, ctx);
        ui::nx::p3::show_windows(self, ctx);
        ui::nx::p4::show_windows(self, ctx);
        ui::nx::p5::show_windows(self, ctx);
        ui::nx::p6::show_windows(self, ctx);
        ui::nx::p7::show_windows(self, ctx);
        ui::nx::p8::show_windows(self, ctx);
        ui::nx::p9::show_windows(self, ctx);
        ui::nx::steel::show_windows(self, ctx);
        ui::nx::concrete::show_windows(self, ctx);
        ui::nx::steel_intl::show_windows(self, ctx);
        ui::nx::timber::show_windows(self, ctx);
        ui::nx::seismic::show_windows(self, ctx);
        ui::nx::composite::show_windows(self, ctx);
        ui::nx::building::show_windows(self, ctx);
        ui::nx::bridgedesign::show_windows(self, ctx);
        ui::nx::connections::show_windows(self, ctx);
        ui::nx::io::show_windows(self, ctx);
        ui::nx::analysis::show_windows(self, ctx);
        ui::nx::p10::show_windows(self, ctx);
        ui::nx::p10b::show_windows(self, ctx);
        ui::nx::general::show_windows(self, ctx);
        ui::nx::plate::show_windows(self, ctx);
        ui::nx::solid::show_windows(self, ctx);
        ui::nx::select::show_windows(self, ctx);
        ui::nx::batch::show_windows(self, ctx);
        ui::nx::checker::show_windows(self, ctx);
        ui::nx::about::show_windows(self, ctx);
        ui::nx::toolbox::show_windows(self, ctx);
        ui::nx::x2cheap::show_windows(self, ctx);
        ui::nx::w1::show_windows(self, ctx);
        ui::nx::gd::show_windows(self, ctx);
        ui::nx::initial_forces::show_windows(self, ctx);
        ui::nx::csps::show_windows(self, ctx);
        ui::nx::snapview::show_windows(self, ctx);
        ui::nx::results_view::show_windows(self, ctx);
        ui::nx::capture::show_windows(self, ctx);
        ui::nx::report::show_windows(self, ctx);
        ui::nx::bridge::show_windows(self, ctx);
        ui::nx::storey::show_windows(self, ctx);
        ui::preferences::show_window(self, ctx);

        // ── Docked workspace (GUI optimisation round, item 3) ───────────
        // Tree / workspace / inspector / output / table (and docked dialogs)
        // are egui_dock tabs in the remaining central region.  Must be last:
        // the root `CentralPanel` claims what the bars above left over.
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(ctx.global_style().visuals.panel_fill))
            .show(root, |ui| ui::dock::show(self, ui));

        // ── Custom window chrome: resize grips (undecorated window) ─────
        // With the OS decorations off there are no native resize borders, so
        // the app lays its own thin grips along the window edges (suppressed
        // while maximized).  Drawn on a foreground layer so they sit above the
        // panels' outer pixels.
        ui::titlebar::show_resize_grips(ctx, self.dark_mode);

        // ── Double-click quick-edit popup (floats over the viewport) ────
        ui::viewport::show_quick_edit(self, ctx);

        // ── Boundary quick-add popup (floats over the viewport) ─────────
        ui::viewport::show_boundary_popup(self, ctx);

        // ── M1 modeling panel (floats at the viewport's top-left) ──
        // P3a: the panel is a root-window Area; while a floating
        // viewport is active `capture.viewport` holds child-window
        // coordinates, so drawing it here would misplace it
        // (partial: modeling panel stays in the root window).
        if !self.active_is_floating()
            && let Some((vp_rect, _)) = self.capture.viewport
        {
            // A throwaway Ui on the root: the panel is an egui::Area.
            ui::draw::show_panel(self, root, vp_rect);
        }

        // ── Command Palette (Phase 159-A; modal overlay, Ctrl+Shift+P) ───
        ui::palette::show(self, ctx);

        // ── Start page (GUI round G1; launch overlay / Ribbon 首页) ────
        ui::startpage::show(self, ctx);

        // ── P3a floating windows (immediate child viewports) ────────────
        // Hosted at the end of the root pass: swap each floating
        // viewport in, show its OS window, swap back, then reclaim
        // any window whose OS close was requested (GPU evict +
        // active fallback happen here, in the root callback).
        ui::multiview::show_floating_windows(self, ctx);

        // ── Screenshot reply (Phase P7-3 C1) ────────────────────────────
        // `ViewportCommand::Screenshot` is answered by eframe *after* the
        // frame is painted: the composited window is read back (renderer-
        // agnostic — see `ui::screenshot`) and delivered as
        // `Event::Screenshot` on a later frame.  Drain every pending reply
        // and write each to disk, surfacing the full path in the dock.
        let shots = ui::screenshot::take_pending();
        for image in &shots {
            // A running capture / export job consumes its reply first.
            if self.capture_on_screenshot(image) {
                continue;
            }
            match ui::screenshot::save(image) {
                Ok(path) => {
                    self.messages.push(AppMessage::info(trf!(
                        "Viewport screenshot saved to {}",
                        "视口截图已保存到 {}",
                        path.display()
                    )));
                    // Make sure the path is seen even when the dock sits on
                    // another tab (the screenshot note is informational).
                    self.bottom_tab = BottomTab::SolverLog;
                }
                Err(e) => self.messages.push(AppMessage::error(trf!(
                    "Viewport screenshot failed: {e}",
                    "视口截图失败：{e}"
                ))),
            }
        }

        // ── Persist settings ────────────────────────────────────────────
        // The theme is toggled directly by the menu module, so detect the
        // change here; also flush the latest window size on close.
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing
            || self.dark_mode != self.last_persisted_dark_mode
            || self.font_scale != self.last_persisted_font_scale
        {
            self.persist_settings();
        }

        // ── Persist the layout preset (Phase P7-3 C2) ───────────────────
        // The panels publish their live sizes while drawing (above), so the
        // capture is fresh here; persist whenever it changes, and on exit.
        let mut layout = ui::layout::capture(
            ctx,
            self.left_panel_collapsed,
            self.inspector_collapsed,
            self.bottom_dock_collapsed,
        );
        // Phase 159-D: also persist the right-panel mode (pure view state
        // carried on the same additive layout preset).
        layout.right_panel_mode = Some(self.right_panel_mode.index());
        if closing || Some(layout) != ui::layout::last_saved(ctx) {
            // Record the attempted value either way so a permanently failing
            // save does not retry (and re-warn) on every subsequent frame —
            // the same policy as `persist_settings`.
            ui::layout::set_last_saved(ctx, layout);
            if let Err(e) = persistence::save_layout(&self.settings_path, &layout) {
                self.messages.push(AppMessage::warning(trf!(
                    "Could not save layout: {e}",
                    "无法保存布局：{e}"
                )));
            }
        }
    }
}

/// Whether wgpu can find any adapter with eframe's default backend set
/// (`WGPU_BACKEND` env or primary + GL).
fn wgpu_adapter_available() -> bool {
    use eframe::egui_wgpu::wgpu;
    let backends =
        wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY | wgpu::Backends::GL);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapters = pollster::block_on(instance.enumerate_adapters(backends));
    if adapters.is_empty() {
        eprintln!("[apus] no wgpu adapter for {backends:?}; using glow.");
    }
    !adapters.is_empty()
}

// ── Command line (release D1 round) ─────────────────────────────────────

/// What the command line asked for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Cli {
    /// `--version` / `-V`: print the version block and exit.
    version: bool,
    /// `--help` / `-h`: print usage and exit.
    help: bool,
    /// First positional argument: a project file to open at startup
    /// (double-click / drag-onto-exe / file association all land here).
    project: Option<std::path::PathBuf>,
}

/// Parse arguments (excluding argv[0]).  Unknown flags are ignored so
/// a stray option never blocks startup; the first positional argument
/// wins and later ones are ignored.  A path is accepted as-is
/// here; `open_from_path` then refuses anything that is not a
/// `.apm` model file (EXT1) in the Messages dock instead of
/// failing to start.
fn parse_cli<I: IntoIterator<Item = std::ffi::OsString>>(args: I) -> Cli {
    let mut cli = Cli::default();
    for arg in args {
        match arg.to_str() {
            Some("--version" | "-V") => cli.version = true,
            Some("--help" | "-h") => cli.help = true,
            Some(flag) if flag.starts_with('-') && flag.len() > 1 => {}
            _ => {
                if cli.project.is_none() {
                    cli.project = Some(std::path::PathBuf::from(arg));
                }
            }
        }
    }
    cli
}

/// One-line version string for `--version`.
fn version_line() -> String {
    format!(
        "雨燕 Apus {} (git {}, build {})",
        env!("CARGO_PKG_VERSION"),
        ui::nx::about::git_hash(),
        ui::nx::about::build_date()
    )
}

/// Usage text for `--help`.
fn usage_text() -> String {
    format!(
        "{}\n\nUsage: apus [OPTIONS] [PROJECT.apm]\n\nOptions:\n  -h, --help     Print this help and exit\n  -V, --version  Print the version and exit\n\nWith a project file argument the project is opened at startup.\nUnknown options are ignored.  On Windows, NX_CONSOLE=1 restores\na console window for live output.",
        version_line()
    )
}

/// Windows release builds use the `windows` subsystem (no console),
/// so `--version` output would vanish when run from a terminal.
/// Attach to the parent console first when there is one.
#[cfg(windows)]
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // Safety: plain Win32 call; failure (no parent console, e.g.
    // double-clicked) just leaves output nowhere, which is fine.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

// ── Entry point ─────────────────────────────────────────────────────────
fn main() -> eframe::Result {
    let cli = parse_cli(std::env::args_os().skip(1));
    if cli.version || cli.help {
        attach_parent_console();
        println!(
            "{}",
            if cli.help {
                usage_text()
            } else {
                version_line()
            }
        );
        return Ok(());
    }
    ui::diagnostics::install();
    let settings_path = persistence::settings_path();
    let (settings, settings_warning) = persistence::load_settings_or_default(&settings_path);
    // Phase P7-3 C2: the layout preset shares the settings file under the
    // additive "layout" key; a file without it simply yields defaults.
    let (layout, layout_warning) = persistence::load_layout_or_default(&settings_path);
    let inner_size = settings
        .window
        .map(|w| {
            [
                w.width.max(MIN_INNER_SIZE[0]),
                w.height.max(MIN_INNER_SIZE[1]),
            ]
        })
        .unwrap_or([1200.0, 800.0]);
    // G4: restore position / maximized too.  The monitor size is not
    // known before the window exists, so only the origin rule applies
    // here; the first frames re-check against the real monitor and
    // rescue a clearly unreachable window (see `ui()`).
    let restore_pos = settings.window.and_then(|w| w.restore_position(None));
    let restore_maximized = settings.window.is_some_and(|w| w.maximized);

    // GUI optimisation round: the GPU backend (wgpu by default — DX12 on
    // Windows — or the OpenGL fallback) is picked here, before the window
    // exists, from the persisted setting (or the SP_RENDERER override).  A
    // machine without any usable wgpu adapter falls back to glow up front,
    // because winit cannot recreate its event loop for a second attempt.
    let requested = ui::gl_renderer::GpuBackend::from_code(
        std::env::var("SP_RENDERER")
            .ok()
            .as_deref()
            .or(settings.gpu_backend.as_deref()),
    );
    // Render quality (persisted; SP_QUALITY=legacy reproduces the look
    // before the render-quality step for comparisons).
    // SP_QUALITY=legacy | ssao (defaults + SSAO) | max (+ SSAO, 8× MSAA).
    apus::display::set_quality(match std::env::var("SP_QUALITY").as_deref() {
        Ok("legacy") => apus::display::RenderQuality::legacy(),
        Ok("ssao") => apus::display::RenderQuality {
            ssao: true,
            ..Default::default()
        },
        Ok("max") => apus::display::RenderQuality {
            ssao: true,
            msaa: 8,
            ..Default::default()
        },
        _ => settings.render,
    });
    let mut backend_note: Option<String> = None;
    let backend = if requested == ui::gl_renderer::GpuBackend::Wgpu && !wgpu_adapter_available() {
        backend_note =
            Some(tr("No wgpu adapter found; using the OpenGL (glow) backend.").to_string());
        ui::gl_renderer::GpuBackend::Glow
    } else {
        requested
    };

    // Zed-style custom window chrome: an undecorated (borderless) window whose
    // title bar and resize grips the app draws itself (`ui::titlebar`).  The
    // title string is unchanged — it is still what the taskbar / OS show — and
    // the persisted window size still drives the initial inner size.
    let options = eframe::NativeOptions {
        viewport: {
            let mut builder = egui::ViewportBuilder::default()
                .with_inner_size(inner_size)
                .with_min_inner_size(MIN_INNER_SIZE)
                .with_maximized(restore_maximized);
            if let Some([x, y]) = restore_pos {
                builder = builder.with_position(egui::pos2(x, y));
            }
            builder
        }
        .with_decorations(false)
        .with_title(WINDOW_TITLE)
        .with_icon(egui::IconData {
            // Embedded HD brand artwork at native 512×512; the OS
            // downscales for taskbar / title bar as needed.
            rgba: app_icon::render_rgba(512),
            width: 512,
            height: 512,
        }),
        // Request the adapter-specific format features (8× MSAA) when the
        // adapter offers them; otherwise egui-wgpu's default device.
        wgpu_options: {
            let mut o = eframe::egui_wgpu::WgpuConfiguration::default();
            if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut o.wgpu_setup {
                let base = c.device_descriptor.clone();
                c.device_descriptor = std::sync::Arc::new(move |adapter| {
                    let mut d = base(adapter);
                    let f = ui::wgpu_renderer::MSAA8_FEATURE;
                    if adapter.features().contains(f) {
                        d.required_features |= f;
                    }
                    d
                });
            }
            o
        },
        renderer: match backend {
            ui::gl_renderer::GpuBackend::Wgpu => eframe::Renderer::Wgpu,
            ui::gl_renderer::GpuBackend::Glow => eframe::Renderer::Glow,
        },
        ..Default::default()
    };
    let cli_project = cli.project.clone();
    eframe::run_native(
        "apus",
        options,
        Box::new(move |cc| {
            ui::theme::apply_theme(&cc.egui_ctx, settings.dark_mode);
            cc.egui_ctx.set_zoom_factor(settings.ui_font_scale());
            ui::fonts::install(&cc.egui_ctx);
            // U1: Lucide SVG icon rasterisation.
            egui_extras::install_image_loaders(&cc.egui_ctx);
            // Change 1: round the borderless window's corners natively via DWM
            // (Windows 11).  The window exists by the time the app creator runs,
            // so its handle is looked up here; a failure is only cosmetic and is
            // reported in the Messages dock rather than being swallowed.
            let corners = ui::titlebar::apply_rounded_corners(WINDOW_TITLE);
            // Phase P1: try to bring up the GPU (glow) viewport renderer.  Any
            // failure leaves the software renderer active and is reported in
            // the Messages dock.
            let gl_status = match backend {
                ui::gl_renderer::GpuBackend::Wgpu => {
                    ui::gl_renderer::init_wgpu(cc.wgpu_render_state.as_ref())
                }
                ui::gl_renderer::GpuBackend::Glow => ui::gl_renderer::init(cc.gl.clone()),
            };
            let mut app = ViewportApp::new(settings, settings_path, settings_warning);
            if let Err(e) = corners {
                // Translate the (English) reason before embedding it, so the
                // warning is fully Chinese in zh mode.
                let e = apus::i18n::trs(e.as_str());
                app.messages.push(AppMessage::warning(trf!(
                    "Rounded window corners unavailable ({e}); using square corners.",
                    "圆角窗口不可用（{e}）；使用直角窗口。"
                )));
            }
            // Phase P7-3 C2: restore the persisted layout preset.  The panel
            // widths are installed into egui's data map for the panels to
            // read back; the collapsed flags apply to the app directly.  The
            // theme stays owned by `AppSettings::dark_mode` (already applied
            // above) so there is a single source of truth.
            app.inspector_collapsed = layout.inspector_collapsed;
            app.bottom_dock_collapsed = layout.dock_collapsed;
            app.left_panel_collapsed = layout.tree_collapsed;
            // GUI optimisation round: restore the egui_dock layout (additive
            // "dock" settings key; absent / invalid → default arrangement).
            let (dock, dock_warning) = ui::dock::DockUi::load(&app.settings_path);
            app.dock = dock;
            #[cfg(debug_assertions)]
            if std::env::var("NX_DOCK_DIALOGS").as_deref() == Ok("1") {
                app.dock.dock_dialogs = true;
            }
            if let Some(w) = dock_warning {
                app.messages.push(AppMessage::warning(w));
            }
            #[cfg(debug_assertions)]
            ui::nx::p2::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::p3::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::p4::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::p5::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::p6::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::p7::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::p8::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::p9::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::steel::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::concrete::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::steel_intl::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::timber::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::seismic::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::composite::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::building::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::bridgedesign::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::capture::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::report::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::toolbox::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::viewport::apply_gui3_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::bridge::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::storey::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::connections::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::io::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::analysis::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::p10::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::general::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::plate::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::solid::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::toolbox::apply_demo(&mut app);
            // Debug-only screenshot hooks for the Chinese UI round:
            // NX_TAB=<ribbon tab name> selects a tab after the demos ran;
            // NX_OPEN=moving_code opens the moving-load code dialog.
            #[cfg(debug_assertions)]
            {
                if let Ok(t) = std::env::var("NX_TAB")
                    && let Some(i) = ui::nx::registry::tab_named(&t)
                {
                    app.nx_tab = i;
                    // A module-bound tab would be snapped back otherwise.
                    if let Some(m) = ui::nx::registry::TABS[i].module {
                        app.module = m;
                    }
                }
                // Render-quality comparison hooks: NX_VIEW=iso|front|top|right,
                // NX_ORBIT=<daz>,<del> (deg), NX_ZOOM=<factor>, NX_PAN=<dx>,<dy>,
                // NX_MODE=model|deformed|displacement, NX_PLAIN=1 (no result
                // overlays), NX_NODOCK=1 (hide the output dock).
                // View-options round: NX_PROJ=persp|ortho and the remaining
                // NX_VIEW values (back|left|bottom).
                match std::env::var("NX_PROJ").as_deref() {
                    Ok("persp") => app.camera.ortho = false,
                    Ok("ortho") => app.camera.ortho = true,
                    _ => {}
                }
                if let Ok(v) = std::env::var("NX_VIEW") {
                    use apus::camera::StandardView as SV;
                    let view = match v.as_str() {
                        "front" => Some(SV::Front),
                        "top" => Some(SV::Top),
                        "right" => Some(SV::Right),
                        "iso" => Some(SV::Iso),
                        "back" => Some(SV::Back),
                        "left" => Some(SV::Left),
                        "bottom" => Some(SV::Bottom),
                        _ => None,
                    };
                    if let Some(view) = view {
                        app.camera.set_view(view);
                    }
                }
                let pair = |k: &str| -> Option<(f64, f64)> {
                    let v = std::env::var(k).ok()?;
                    let (a, b) = v.split_once(',')?;
                    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
                };
                // NX_FIT=1: orientation-aware tight fit on the loaded scene
                // (same fit a view-tab click applies) — screenshot framing.
                // Runs after NX_VIEW/NX_PROJ (fit is orientation-aware) but
                // before NX_ZOOM/NX_PAN so those still adjust the fit.
                // NX_FIT_ASPECT overrides the aspect (default 3.35 = the
                // 1280×800 screenshot window's viewport: ribbon + dock
                // leave ≈380 px of height).
                if std::env::var("NX_FIT").as_deref() == Ok("1") {
                    let aspect = std::env::var("NX_FIT_ASPECT")
                        .ok()
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|a| a.is_finite() && *a > 0.0)
                        .unwrap_or(3.35);
                    app.fit_view_tight(aspect);
                }
                if let Some((a, e)) = pair("NX_ORBIT") {
                    app.camera.orbit(a.to_radians(), e.to_radians());
                }
                if let Some(z) = std::env::var("NX_ZOOM")
                    .ok()
                    .and_then(|v| v.parse::<f64>().ok())
                {
                    app.camera.zoom(z);
                }
                if let Some((x, y)) = pair("NX_PAN") {
                    app.camera.pan(x, y);
                }
                match std::env::var("NX_MODE").as_deref() {
                    Ok("model") => app.display.mode = apus::display::ResultViewMode::Model,
                    Ok("deformed") => app.display.mode = apus::display::ResultViewMode::Deformed,
                    Ok("displacement") => {
                        app.display.mode = apus::display::ResultViewMode::Displacement
                    }
                    _ => {}
                }
                if std::env::var("NX_PLAIN").as_deref() == Ok("1") {
                    app.p9.show_map = false;
                    app.steel.show_map = false;
                    app.concrete.show_map = false;
                    app.steel_intl.show_map = false;
                    app.timber.show_map = false;
                    app.seismic.show_map = false;
                    app.composite.show_map = false;
                    app.building.show_map = false;
                    app.bridge_design.show_map = false;
                    app.connections.show_map = false;
                    app.p10.show_forces = false;
                    app.p9.draft = None;
                    app.steel.draft = None;
                    app.concrete.draft = None;
                    app.steel_intl.draft = None;
                    app.timber.draft = None;
                    app.seismic.draft = None;
                    app.composite.draft = None;
                    app.building.draft = None;
                    app.bridge_design.draft = None;
                    app.bridge.draft = None;
                    app.storey.draft = None;
                    app.connections.draft = None;
                    app.p10.draft = None;
                    app.display.show_diagrams = false;
                }
                if std::env::var("NX_NODOCK").as_deref() == Ok("1") {
                    app.bottom_dock_collapsed = true;
                }
                // NX_CUT=1 turns the (capped) section cut on — renderer
                // comparison screenshots.
                if std::env::var("NX_CUT").as_deref() == Ok("1") {
                    app.set_cut_enabled(true);
                }
                // V1a screenshot hook: NX_SHRINK=1 turns Shrink on
                // (default coefficient) for on/off comparison.
                if std::env::var("NX_SHRINK").as_deref() == Ok("1") {
                    app.display.shrink = true;
                }
                // V1b screenshot hook: NX_V1B_DEMO=1 loads one vertical
                // plate (x 0..4, z 0..4 at y = 0) with a beam and a solid
                // cube behind it (y = +2), so a transparent plate shows
                // what it covers; NX_VIEW=front / back looks at either side.
                if std::env::var("NX_V1B_DEMO").as_deref() == Ok("1") {
                    let mut m = apus::edit_model::EditModel::new();
                    let q: Vec<_> = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]
                        .iter()
                        .filter_map(|&(x, z)| m.add_node(x, 0.0, z).ok())
                        .collect();
                    let _ = m.add_plate(&q);
                    if let (Ok(a), Ok(b)) = (m.add_node(-1.0, 2.0, 2.0), m.add_node(5.0, 2.0, 2.0))
                    {
                        let _ = m.add_member(a, b);
                    }
                    let mut cube = Vec::new();
                    for z in [0.5, 1.5] {
                        for y in [1.5, 2.5] {
                            for x in [2.5, 3.5] {
                                if let Ok(n) = m.add_node(x, y, z) {
                                    cube.push(n);
                                }
                            }
                        }
                    }
                    if cube.len() == 8 {
                        let hex = [
                            cube[0], cube[1], cube[3], cube[2], cube[4], cube[5], cube[7], cube[6],
                        ];
                        let _ = m.add_solid(&hex);
                    }
                    app.project.load_model("V1b transparency demo".into(), m);
                    app.history.clear();
                    app.rebuild_scene();
                    // Camera / cut hooks ran on the previous scene: re-apply.
                    use apus::camera::StandardView as SV;
                    let view = match std::env::var("NX_VIEW").as_deref() {
                        Ok("back") => SV::Back,
                        Ok("iso") => SV::Iso,
                        _ => SV::Front,
                    };
                    app.camera.set_view(view);
                    if let Some((a, e)) = pair("NX_ORBIT") {
                        app.camera.orbit(a.to_radians(), e.to_radians());
                    }
                    app.fit_view_tight(1.6);
                    if std::env::var("NX_CUT").as_deref() == Ok("1") {
                        // X plane at x = 3 through the plate and the
                        // cube (cube cap + transparent plate together).
                        app.display.section_cut.axis = apus::display::CutAxis::X;
                        app.display.section_cut.normal = None;
                        app.display.section_cut.offset = 3.0;
                        app.display.section_cut.positioned = true;
                        app.display.section_cut.flip =
                            std::env::var("NX_CUT_FLIP").as_deref() == Ok("1");
                        app.set_cut_enabled(true);
                    }
                }
                // V1b screenshot hook: NX_ALPHA=<a> sets the member /
                // plate / solid alphas (NX_ALPHA_PLATE / _MEMBER /
                // _SOLID override one category).
                let alpha_env = |k: &str| {
                    std::env::var(k)
                        .ok()
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(apus::display::sanitized_alpha)
                };
                if let Some(a) = alpha_env("NX_ALPHA") {
                    app.display.member_alpha = a;
                    app.display.plate_alpha = a;
                    app.display.solid_alpha = a;
                }
                if let Some(a) = alpha_env("NX_ALPHA_MEMBER") {
                    app.display.member_alpha = a;
                }
                if let Some(a) = alpha_env("NX_ALPHA_PLATE") {
                    app.display.plate_alpha = a;
                }
                if let Some(a) = alpha_env("NX_ALPHA_SOLID") {
                    app.display.solid_alpha = a;
                }
                // V2b screenshot hooks: NX_V2B_DEMO=iso loads a solid
                // box cantilever, solves, shows the von Mises contour
                // with the isosurface on and translucent solids;
                // =rigid loads a frame with a rigid link, a Rigid
                // general link and a linear constraint, solves and
                // opens the Rigid constraint force table.
                match std::env::var("NX_V2B_DEMO").as_deref() {
                    Ok("iso") => {
                        let mut m = apus::edit_model::EditModel::new();
                        let _ = m.generate_box_mesh(
                            [0.0, 0.0, 0.0],
                            [[4.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                            [8, 3, 3],
                            [1.0, 1.0, 1.0],
                            None,
                            apus::solid::SolidIntegration::Full,
                        );
                        let nodes: Vec<_> = m.nodes().iter().map(|n| (n.id, n.x)).collect();
                        for (id, x) in &nodes {
                            if *x == 0.0 {
                                let _ = m.fix_node(*id);
                            } else if *x == 4.0 {
                                let _ = m.set_nodal_load(
                                    *id,
                                    NodalLoadSpec::new(0.0, 0.0, -10_000.0, 0.0, 0.0, 0.0),
                                );
                            }
                        }
                        app.project.load_model("V2b isosurface demo".into(), m);
                        app.history.clear();
                        app.rebuild_scene();
                        app.run_solve();
                        app.solid_display.contour =
                            Some(structural_analysis::SolidComponent::VonMises);
                        app.display.solid_alpha = 0.35;
                        app.snapview.named.post_viz.isosurface = true;
                        app.display.show_node_labels = false;
                        app.snapview.mark_views_saved();
                        app.camera.set_view(apus::camera::StandardView::Iso);
                        app.fit_view_tight(1.6);
                    }
                    Ok("rigid") => {
                        let mut m = apus::edit_model::EditModel::new();
                        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
                        let b = m.add_node(3.0, 0.0, 0.0).unwrap();
                        let c = m.add_node(3.0, 0.0, 3.0).unwrap();
                        let d = m.add_node(6.0, 0.0, 3.0).unwrap();
                        let e = m.add_node(6.0, 0.0, 0.0).unwrap();
                        let f = m.add_node(6.0, 0.0, 3.0).unwrap();
                        for (i, j) in [(a, b), (b, c), (c, d), (d, e), (d, f)] {
                            let _ = m.add_member(i, j);
                        }
                        let _ = m.set_support(a, SupportSpec::fixed());
                        let _ = m.set_support(e, SupportSpec::fixed());
                        let _ = m.edit_boundary(|bd| {
                            bd.rigid_links.push(apus::boundary::RigidLink {
                                master: c.0,
                                slaves: vec![b.0],
                                dofs: [true, true, true, false, false, false],
                            });
                            bd.general_link_properties
                                .push(apus::boundary::GeneralLinkProperty {
                                    id: 1,
                                    name: "GL-R".into(),
                                    kind: apus::boundary::GeneralLinkKind::Rigid,
                                    k: [0.0; 6],
                                    dofs: [true; 6],
                                });
                            bd.general_links.push(apus::boundary::GeneralLink {
                                id: 7,
                                node_i: d.0,
                                node_j: f.0,
                                property_id: 1,
                                ref_vec: [0.0, 0.0, 1.0],
                            });
                            bd.linear_constraints
                                .push(apus::boundary::LinearConstraint {
                                    id: 3,
                                    slave_node: d.0,
                                    slave_dof: 0,
                                    terms: vec![apus::boundary::LinearConstraintTerm {
                                        node: c.0,
                                        dof: 0,
                                        coeff: 1.0,
                                    }],
                                    ..Default::default()
                                });
                            bd.next_linear_constraint_id = 4;
                        });
                        let _ = m.set_nodal_load(
                            c,
                            NodalLoadSpec::new(20_000.0, 0.0, -50_000.0, 0.0, 0.0, 0.0),
                        );
                        app.project.load_model("V2b rigid force demo".into(), m);
                        app.history.clear();
                        app.rebuild_scene();
                        app.run_solve();
                        app.open_table(ui::nx::panes::TableKind::ResultRigidForce);
                    }
                    _ => {}
                }
                if std::env::var("NX_OPEN").as_deref() == Ok("moving_code") {
                    app.open_moving_tool(ui::nx::p7::MovingTool::Code);
                }
                // Dialog screenshot hooks: NX_OPEN=structure_type opens
                // Structure Type (shear-deformation checkbox), section
                // opens the Section Properties dialog (FEM-after-OK note),
                // psc_parameters opens PSC Design Parameters (§6.1.5
                // stress-section option).  They need a loaded model, so
                // they run after the demos.
                match std::env::var("NX_OPEN").as_deref() {
                    Ok("structure_type") => {
                        app.open_dyn_tool(ui::nx::p6::DynTool::StructureType);
                    }
                    Ok("section") => {
                        app.open_prop_tool(ui::nx::p3::PropTool::Section);
                    }
                    Ok("psc_parameters") => {
                        app.open_psc_tool(ui::nx::p9::PscTool::Parameters);
                    }
                    _ => {}
                }
                if std::env::var("NX_OPEN").as_deref() == Ok("render_quality") {
                    app.open_preferences(ui::preferences::PrefSection::Render);
                }
                if std::env::var("NX_OPEN").as_deref() == Ok("view_options") {
                    app.open_preferences(ui::preferences::PrefSection::View);
                }
                if std::env::var("NX_OPEN").as_deref() == Ok("preferences") {
                    app.open_preferences(ui::preferences::PrefSection::General);
                }
            }
            #[cfg(debug_assertions)]
            ui::nx::select::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::snapview::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::batch::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::checker::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::about::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::results_view::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::tables::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::ai::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::draw::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::w1::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::gd::apply_demo(&mut app);
            #[cfg(debug_assertions)]
            ui::nx::initial_forces::apply_demo(&mut app);
            // NX_PRESET=composite|seismic loads that sample model
            // through the same path as File > New / Sample models
            // (quick-wins round screenshot hook).
            #[cfg(debug_assertions)]
            match std::env::var("NX_PRESET").as_deref() {
                Ok("composite") => app.load_preset(apus::model::PresetModel::CompositeBridge),
                Ok("seismic") => app.load_preset(apus::model::PresetModel::SeismicFrame),
                Ok("building") => app.load_preset(apus::model::PresetModel::BuildingDesign),
                Ok("bridgedesign") => app.load_preset(apus::model::PresetModel::BridgeDesign),
                Ok("nonlinear") => app.load_preset(apus::model::PresetModel::NonlinearDemo),
                _ => {}
            }
            #[cfg(debug_assertions)]
            {
                // U4c1 screenshot hook: NX_VIEWS=2|4 preset layout;
                // NX_VIEWS_MODE=deformed sets viewport 2 to the
                // deformed mode (per-view display proof).
                // U4c2: NX_VIEWS_COMPARE=1 puts viewport 2 on the
                // second solved case (or first combination), both
                // displacement mode with linked camera + legends
                // (result-comparison proof); NX_CAMERA_LINK=1 turns
                // camera linkage on; NX_WORKSPACE_PRESET=1..4 applies
                // a workspace preset.
                if let Ok(v) = std::env::var("NX_VIEWS") {
                    let n: u8 = v.parse().unwrap_or(1);
                    app.set_view_layout(ui::multiview::ViewLayout::from_count(n));
                    // V1b: NX_ALPHA_VIEW2=<a> sets viewport 2's three
                    // alphas (per-viewport transparency proof).
                    if let Some(a) = std::env::var("NX_ALPHA_VIEW2")
                        .ok()
                        .and_then(|v| v.parse::<f64>().ok())
                        && app.views.len() > 1
                    {
                        let a = apus::display::sanitized_alpha(a);
                        app.views[1].camera = app.camera.clone();
                        let d = &mut app.views[1].display;
                        d.member_alpha = a;
                        d.plate_alpha = a;
                        d.solid_alpha = a;
                    }
                    if std::env::var("NX_VIEWS_MODE").as_deref() == Ok("deformed")
                        && app.views.len() > 1
                    {
                        app.views[1].display.mode = apus::display::ResultViewMode::Deformed;
                    }
                    if std::env::var("NX_VIEWS_COMPARE").as_deref() == Ok("1")
                        && app.views.len() > 1
                    {
                        app.display.mode = apus::display::ResultViewMode::Displacement;
                        app.views[1].display.mode = apus::display::ResultViewMode::Displacement;
                        app.view_prefs.camera_link = true;
                        app.view_prefs.legend_link = true;
                        if let Some(a) = &app.project.analysis {
                            if a.cases.len() > 1 {
                                app.views[1].result =
                                    (apus::app_state::ActiveResult::Case, a.cases[1].case.0);
                            } else if let Some(c) = a.combinations.first() {
                                app.views[1].result =
                                    (apus::app_state::ActiveResult::Combination, c.combination.0);
                            }
                        }
                    }
                }
                if std::env::var("NX_CAMERA_LINK").as_deref() == Ok("1") {
                    app.view_prefs.camera_link = true;
                }
                if let Ok(v) = std::env::var("NX_WORKSPACE_PRESET")
                    && let Ok(n) = v.parse::<u8>()
                {
                    app.apply_workspace_preset(n);
                }
                // P3a screenshot hook: NX_FLOATING=1 opens one
                // floating window (copy of the active viewport).
                if std::env::var("NX_FLOATING").as_deref() == Ok("1") {
                    app.new_floating_window();
                }
            }
            #[cfg(debug_assertions)]
            ui::inspector::apply_demo(&mut app);
            // NX_BIG=<n> loads an n-node grid frame (≈ 2n elements) and
            // opens the node table — large-table / virtualisation checks and the
            // frame-time probe (`SP_FRAMETIME=1`); also in release builds.
            // NX_BIG_TABLE=0 keeps the table closed (viewport-only timing).
            if let Some(n) = std::env::var("NX_BIG")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
            {
                let mut m = apus::edit_model::EditModel::new();
                let cols = (n as f64).sqrt().ceil() as usize;
                let mut ids = Vec::with_capacity(n);
                for k in 0..n {
                    let (i, j) = (k % cols, k / cols);
                    ids.push(m.add_node(i as f64 * 2.0, 0.0, j as f64 * 2.0).unwrap());
                }
                for k in 0..n {
                    if (k % cols) + 1 < cols && k + 1 < n {
                        let _ = m.add_member(ids[k], ids[k + 1]);
                    }
                    if k + cols < n {
                        let _ = m.add_member(ids[k], ids[k + cols]);
                    }
                }
                // NX_BIG_RESULT=1: fix the first row, load every node and
                // solve, then show the moment diagrams of all members
                // (frame-time with result overlays).
                let with_result = std::env::var("NX_BIG_RESULT").as_deref() == Ok("1");
                if with_result {
                    for (k, &id) in ids.iter().enumerate() {
                        if k < cols {
                            let _ = m.set_support(id, apus::edit_model::SupportSpec::fixed());
                        } else {
                            let _ = m.set_nodal_load(
                                id,
                                apus::edit_model::NodalLoadSpec {
                                    fy: -1000.0,
                                    ..Default::default()
                                },
                            );
                        }
                    }
                }
                app.project.load_model(format!("Grid {n}"), m);
                if with_result {
                    // Large grid: conjugate gradient (no size cap, small memory).
                    app.project
                        .set_solver_backend(apus::app_state::SolverBackend::Cg);
                    if let Err(e) = app.project.solve() {
                        eprintln!("[NX_BIG] solve failed: {e}");
                    }
                    app.display.show_diagrams = true;
                    app.display.diagram_moment = true;
                    app.display.diagram_all_members = true;
                }
                app.rebuild_scene();
                if std::env::var("NX_BIG_TABLE").as_deref() != Ok("0") {
                    app.open_table(ui::nx::panes::TableKind::Node);
                } else {
                    app.bottom_dock_collapsed = true;
                }
            }
            // Phase 159-D: the right panel reopens on the mode the user left
            // it on (an additive layout field; absent → default).  The centre
            // is driven by the work module, which is not persisted.
            app.right_panel_mode = RightPanelMode::from_index(layout.right_panel_mode);
            if let Some(warning) = layout_warning {
                app.messages.push(AppMessage::warning(trf!(
                    "Settings: {warning}",
                    "设置：{warning}"
                )));
            }
            ui::layout::install_restored(&cc.egui_ctx, layout);
            #[cfg(debug_assertions)]
            ui::nx::p3::demo_ctx(&cc.egui_ctx);
            if let Some(note) = backend_note {
                app.messages.push(AppMessage::warning(note));
            }
            // Command-line project (double-click / drag-onto-exe):
            // opened last so it wins over the debug demo hooks above.
            // A bad path surfaces in the Messages dock via
            // `open_from_path`; startup itself never fails on it.
            if let Some(path) = &cli_project {
                app.open_from_path(path);
            }
            // Start page (GUI round G1): on by default, skipped with a CLI
            // project argument (see `ui::startpage`).
            ui::startpage::maybe_show_on_launch(&mut app, cli_project.is_some());
            // Debug screenshot hook: NX_PALETTE=<query> opens the command
            // palette with that query typed.
            #[cfg(debug_assertions)]
            if let Ok(q) = std::env::var("NX_PALETTE") {
                app.start_open = false;
                ui::palette::open_with_query(&mut app, &q);
            }
            match gl_status {
                Ok(()) => app.messages.push(AppMessage::info(trf!(
                    "GPU viewport renderer ready ({}).",
                    "GPU 视口渲染器就绪（{}）。",
                    ui::gl_renderer::backend_info()
                ))),
                Err(e) => app.messages.push(AppMessage::warning(trf!(
                    "GPU renderer unavailable ({e}); using the Software renderer.",
                    "GPU 渲染器不可用（{e}）；使用软件渲染器。"
                ))),
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        parse_cli(args.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn cli_no_args() {
        assert_eq!(parse(&[]), Cli::default());
    }

    #[test]
    fn cli_project_path() {
        let cli = parse(&["model.apm"]);
        assert_eq!(
            cli.project.as_deref(),
            Some(std::path::Path::new("model.apm"))
        );
        assert!(!cli.version && !cli.help);
    }

    #[test]
    fn cli_version_and_help_flags() {
        assert!(parse(&["--version"]).version);
        assert!(parse(&["-V"]).version);
        assert!(parse(&["--help"]).help);
        assert!(parse(&["-h"]).help);
    }

    #[test]
    fn cli_unknown_flags_ignored_first_positional_wins() {
        let cli = parse(&["--frobnicate", "-x", "a.apm", "b.apm"]);
        assert_eq!(cli.project.as_deref(), Some(std::path::Path::new("a.apm")));
        assert!(!cli.version && !cli.help);
    }

    #[test]
    fn cli_flag_with_project() {
        let cli = parse(&["--version", "a.apm"]);
        assert!(cli.version);
        assert!(cli.project.is_some());
    }

    #[test]
    fn version_line_carries_product_and_version() {
        let line = version_line();
        assert!(line.starts_with("雨燕 Apus "), "{line}");
        assert!(line.contains(env!("CARGO_PKG_VERSION")), "{line}");
        assert!(usage_text().contains("Usage: apus"), "{}", usage_text());
    }

    #[test]
    fn window_title_is_product_name() {
        assert_eq!(WINDOW_TITLE, "雨燕 Apus");
    }
}
