//! The single Civil NX command registry.
//!
//! Every tab → panel → command of the replicated MIDAS Civil NX ribbon is
//! declared here **once**, with its implementation status.  The ribbon, the
//! Tree Menu's *Menu* tab, the placeholder dialog and the generated feature
//! map all read this table, so the status of any command is greppable:
//!
//! ```text
//! rg 'todo\("' apps/apus/src/ui/nx/registry.rs      # placeholders
//! rg 'part\("' apps/apus/src/ui/nx/registry.rs      # partial
//! rg 'done\("' apps/apus/src/ui/nx/registry.rs      # implemented
//! ```
//!
//! Wiring a placeholder later is a one-line change: replace `todo(label,
//! phase)` with `done(label, Command::…)` (adding the `Command` first).

use apus::app_state::SolverBackend;
use apus::camera::StandardView;
use apus::display::ResultViewMode;

use super::super::commands::Command;
use super::super::module::WorkModule;

/// Implementation status of one Civil NX command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Wired to an existing command with equivalent behaviour.
    Done,
    /// Wired, but narrower than Civil NX (see the item's note).
    Partial,
    /// Placeholder — nothing behind it yet.
    Todo,
}

impl Status {
    /// Marker used in the generated feature map.
    #[cfg_attr(not(test), allow(dead_code))]
    pub const fn label(self) -> &'static str {
        match self {
            Status::Done => "已实现",
            Status::Partial => "部分",
            Status::Todo => "占位",
        }
    }

    /// ASCII marker used in the UI (the bundled egui fonts carry no CJK
    /// glyphs, so on-screen text stays English).
    pub const fn ui_label(self) -> &'static str {
        match self {
            Status::Done => "Implemented",
            Status::Partial => "Partially implemented",
            Status::Todo => "Not implemented",
        }
    }
}

/// One ribbon command.
#[derive(Debug, Clone, Copy)]
pub struct NxItem {
    /// Civil NX command name (English, as in Civil NX).
    pub label: &'static str,
    /// Command run on click (`None` for placeholders).
    pub command: Option<Command>,
    pub status: Status,
    /// Roadmap phase that will implement / complete it (0 = already done).
    pub phase: u8,
    /// Short note: what is missing (Partial / Todo) or how it maps (Done).
    pub note: &'static str,
    /// Civil NX drop-down entries under this command (placeholders unless
    /// listed as separate items).
    pub sub: &'static [&'static str],
    /// Shortcut to a command registered elsewhere (the Bridge tab's
    /// *Bridge Analysis* panel).  Shortcuts are not counted in the status
    /// statistics and not listed as separate rows of the feature map.
    pub shortcut: bool,
    /// Deep-link target section inside the command's dialog (U2:
    /// multi-label commands sharing one dialog carry their label as
    /// the section; empty = the label itself).
    pub section: &'static str,
}

/// Implemented command.
pub const fn done(label: &'static str, command: Command) -> NxItem {
    NxItem {
        label,
        command: Some(command),
        status: Status::Done,
        phase: 0,
        note: "",
        sub: &[],
        shortcut: false,
        section: "",
    }
}

/// Partially implemented command: runs `command`, `note` says what is missing.
pub const fn part(label: &'static str, command: Command, phase: u8, note: &'static str) -> NxItem {
    NxItem {
        label,
        command: Some(command),
        status: Status::Partial,
        phase,
        note,
        sub: &[],
        shortcut: false,
        section: "",
    }
}

/// Partially available through direct viewport interaction (mouse), with no
/// discrete command behind it.
pub const fn builtin(label: &'static str, phase: u8, note: &'static str) -> NxItem {
    NxItem {
        label,
        command: None,
        status: Status::Partial,
        phase,
        note,
        sub: &[],
        shortcut: false,
        section: "",
    }
}

/// Placeholder planned for roadmap `phase`.
pub const fn todo(label: &'static str, phase: u8) -> NxItem {
    NxItem {
        label,
        command: None,
        status: Status::Todo,
        phase,
        note: "",
        sub: &[],
        shortcut: false,
        section: "",
    }
}

/// Shortcut to a command whose registry entry lives in another tab.  The
/// status shown is that of the referenced command; it is not counted twice.
pub const fn shortcut(label: &'static str, command: Command) -> NxItem {
    NxItem {
        label,
        command: Some(command),
        status: Status::Done,
        phase: 0,
        note: "",
        sub: &[],
        shortcut: true,
        section: "",
    }
}

impl NxItem {
    /// Attach a note.
    pub const fn note(mut self, note: &'static str) -> Self {
        self.note = note;
        self
    }

    /// Attach a deep-link section inside the dialog.
    pub const fn section(mut self, section: &'static str) -> Self {
        self.section = section;
        self
    }

    /// Attach Civil NX drop-down entries.
    pub const fn sub(mut self, sub: &'static [&'static str]) -> Self {
        self.sub = sub;
        self
    }
}

/// A ribbon panel (group) inside a tab.
#[derive(Debug, Clone, Copy)]
pub struct NxPanel {
    pub name: &'static str,
    pub items: &'static [NxItem],
}

/// One panel set of a tab.  Civil NX's *Load* and *Results* tabs switch
/// their panels with a *Load Type* / *Result Type* selector; every other
/// tab has a single unnamed mode.
#[derive(Debug, Clone, Copy)]
pub struct NxMode {
    /// Selector entry (empty for single-mode tabs).
    pub name: &'static str,
    pub panels: &'static [NxPanel],
}

/// A main ribbon tab.
#[derive(Debug, Clone, Copy)]
pub struct NxTab {
    pub name: &'static str,
    /// Work module the tab activates (drives the inspector / centre content).
    pub module: Option<WorkModule>,
    pub modes: &'static [NxMode],
}

impl NxTab {
    /// Whether the tab has a mode selector.
    pub fn has_modes(&self) -> bool {
        self.modes.len() > 1
    }

    /// Panels of mode `mode` (clamped).
    pub fn panels(&self, mode: usize) -> &'static [NxPanel] {
        self.modes
            .get(mode)
            .or(self.modes.first())
            .map_or(&[], |m| m.panels)
    }

    /// Every item of every mode.
    pub fn items(
        &self,
    ) -> impl Iterator<Item = (&'static NxMode, &'static NxPanel, &'static NxItem)> {
        self.modes.iter().flat_map(|m| {
            m.panels
                .iter()
                .flat_map(move |p| p.items.iter().map(move |i| (m, p, i)))
        })
    }
}

const fn panel(name: &'static str, items: &'static [NxItem]) -> NxPanel {
    NxPanel { name, items }
}

const fn mode(name: &'static str, panels: &'static [NxPanel]) -> NxMode {
    NxMode { name, panels }
}

const fn tab(name: &'static str, module: Option<WorkModule>, modes: &'static [NxMode]) -> NxTab {
    NxTab {
        name,
        module,
        modes,
    }
}

/// Index of the tab whose module is `module`, if any (the first match).
pub fn tab_for_module(module: WorkModule) -> Option<usize> {
    TABS.iter().position(|t| t.module == Some(module))
}

/// The registry item a drop-down sub-entry stands for: an implemented
/// command from [`SUB_COMMANDS`], otherwise a placeholder.
pub fn sub_item(parent: &NxItem, sub: &'static str) -> NxItem {
    match SUB_COMMANDS
        .iter()
        .find(|(p, s, _)| *p == parent.label && *s == sub)
    {
        Some((_, _, c)) => done(sub, *c),
        None => todo(sub, parent.phase.max(1)),
    }
}

/// Index of the tab named `name`.
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub fn tab_named(name: &str) -> Option<usize> {
    TABS.iter().position(|t| t.name == name)
}

// ── Workflow grouping (GUI round G1) ────────────────────────────────────
//
// The registry above keeps the Civil NX tab/panel structure (it is the
// feature-map source and the placeholder paths quote it), so the G1
// "regroup by workflow" is a *display* regrouping: the Ribbon tab row
// orders the existing tabs by engineering workflow stage —
// 建模 → 荷载 → 分析 → 设计 → 结果 → 工具 — with a stage strip over the
// tab row, and no tab, panel or command is removed or renamed.  The
// old → new tab order is:
//
//   old: Project, View, Structure, Bridge, Node/Element, Properties,
//        Boundary, Load, Analysis, Results, Pushover, Design, Rating, Apps
//   new: Structure, Bridge, Node/Element, Properties, Boundary (建模),
//        Load (荷载), Analysis, Pushover (分析), Design, Rating (设计),
//        Results (结果), Project, View, Apps (工具)
//
// `nx_tab` stays an index into `TABS`; only the tab-row iteration order
// changes (`display_order`), so module sync, `NX_TAB=<name>` and every
// registry test are unaffected.

/// Engineering workflow stage a Ribbon tab (or command) belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkflowStage {
    /// 建模 — structure / bridge / node-element / properties / boundary.
    Modeling,
    /// 荷载 — load definition.
    Loads,
    /// 分析 — analysis control / perform / pushover.
    Analysis,
    /// 设计 — design checks / rating.
    Design,
    /// 结果 — result display / tables.
    Results,
    /// 工具 — project settings / view / apps.
    Tools,
}

impl WorkflowStage {
    /// All stages in workflow order.
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ALL: [WorkflowStage; 6] = [
        WorkflowStage::Modeling,
        WorkflowStage::Loads,
        WorkflowStage::Analysis,
        WorkflowStage::Design,
        WorkflowStage::Results,
        WorkflowStage::Tools,
    ];

    /// English label (the string-table key; Chinese via `tr`).
    pub const fn label(self) -> &'static str {
        match self {
            WorkflowStage::Modeling => "Modeling",
            WorkflowStage::Loads => "Loads",
            WorkflowStage::Analysis => "Analysis",
            WorkflowStage::Design => "Design",
            WorkflowStage::Results => "Results",
            WorkflowStage::Tools => "Tools",
        }
    }
}

/// Workflow stage of the Ribbon tab named `name` (`None` for an unknown
/// name — the tab row then treats it as 工具 so nothing disappears).
pub fn tab_stage(name: &str) -> Option<WorkflowStage> {
    Some(match name {
        "Structure" | "Bridge" | "Node / Element" | "Properties" | "Boundary" => {
            WorkflowStage::Modeling
        }
        "Load" => WorkflowStage::Loads,
        "Analysis" | "Pushover" => WorkflowStage::Analysis,
        "Design" | "Rating" => WorkflowStage::Design,
        "Results" => WorkflowStage::Results,
        "Project" | "View" | "Apps" | "File" => WorkflowStage::Tools,
        _ => return None,
    })
}

/// Ribbon tab-row display order: indices into [`TABS`], grouped by
/// workflow stage (stable within a stage).  A permutation of `0..TABS.len()`
/// — every tab stays reachable, only the order changes.
pub fn display_order() -> Vec<usize> {
    let mut order: Vec<usize> = (0..TABS.len()).collect();
    order.sort_by_key(|&i| tab_stage(TABS[i].name).unwrap_or(WorkflowStage::Tools));
    order
}

/// Where a command lives in the Ribbon: `(tab, panel, status)` of the
/// first non-shortcut registry item wired to it (File menu included;
/// drop-down sub-commands resolve to their parent item).  `None` when the
/// command has no Ribbon entry (palette / shortcut only) — the palette
/// then shows no location hint instead of inventing one.
pub fn command_location(cmd: Command) -> Option<(&'static str, &'static str, Status)> {
    for tab in std::iter::once(&FILE_MENU).chain(TABS.iter()) {
        for (_, panel, item) in tab.items() {
            if item.shortcut {
                continue;
            }
            if item.command == Some(cmd) {
                return Some((tab.name, panel.name, item.status));
            }
            for sub in item.sub {
                if sub_item(item, sub).command == Some(cmd) {
                    return Some((tab.name, panel.name, item.status));
                }
            }
        }
    }
    None
}

/// Distinct Ribbon labels wired to `cmd` (File menu included, shortcuts
/// excluded, drop-down sub-entries counted under their own label).
/// U3a: the deep-link section banner is only shown when this is ≥ 2
/// (several labels share one dialog) or the item carries an explicit
/// `.section()` — a single-label command needs no banner.
pub fn command_labels(cmd: Command) -> Vec<&'static str> {
    let mut labels: Vec<&'static str> = Vec::new();
    for tab in std::iter::once(&FILE_MENU).chain(TABS.iter()) {
        for (_, _, item) in tab.items() {
            if item.shortcut {
                continue;
            }
            if item.command == Some(cmd) && !labels.contains(&item.label) {
                labels.push(item.label);
            }
            for sub in item.sub {
                if sub_item(item, sub).command == Some(cmd) && !labels.contains(sub) {
                    labels.push(sub);
                }
            }
        }
    }
    labels
}

pub fn command_label_count(cmd: Command) -> usize {
    command_labels(cmd).len()
}

/// One U3b deep-link anchor registration: a Ribbon `label` for
/// `command` scrolls to the dialog block carrying `key` (inserted at
/// the semantic position in the dialog, not matched by title text).
#[derive(Debug, Clone, Copy)]
pub struct DeepLinkAnchor {
    pub command: Command,
    pub label: &'static str,
    pub key: &'static str,
}

/// One head-command label that deliberately stays on the banner:
/// the dialog has no corresponding section (result-table labels),
/// so pretending to position would be a false success.
#[derive(Debug, Clone, Copy)]
pub struct DeepLinkPartial {
    pub command: Command,
    pub label: &'static str,
    pub reason: &'static str,
}

/// U3b head commands: the eight ≥5-label commands plus the two
/// 4-label complements (Nonlinear / Building Parameters).  Capture
/// and Plate Results are deliberately not in the head — their
/// labels have no distinguishable dialog sections.
pub const DEEP_LINK_HEAD_COMMANDS: &[Command] = &[
    C::AnalysisRound(An::TimeHistory),
    C::AnalysisRound(An::Pushover),
    C::AnalysisRound(An::Nonlinear),
    C::Building(Bd::PlateWall),
    C::Steel(Sd::MemberParams),
    C::Concrete(Cd::MemberParams),
    C::BridgeDesign(Bg::Stiffeners),
    C::Building(Bd::Perform),
    C::Composite(Cp::Sections),
    C::Building(Bd::Parameters),
];

macro_rules! anchor {
    ($cmd:expr, $label:literal, $key:literal) => {
        DeepLinkAnchor {
            command: $cmd,
            label: $label,
            key: $key,
        }
    };
}

/// Every anchored head label.  The registry test partitions each
/// head command's labels into this table plus
/// [`DEEP_LINK_PARTIALS`], so a newly added label cannot silently
/// lose its deep link.
pub const DEEP_LINK_ANCHORS: &[DeepLinkAnchor] = &[
    // Time History (analysis.rs)
    anchor!(
        C::AnalysisRound(An::TimeHistory),
        "Time History Load Cases",
        "analysis.time_history.load_cases"
    ),
    anchor!(
        C::AnalysisRound(An::TimeHistoryFunctions),
        "Time History Functions",
        "analysis.time_history.functions"
    ),
    anchor!(
        C::AnalysisRound(An::DynamicNodalLoads),
        "Dynamic Nodal Loads",
        "analysis.dynamic_nodal_loads"
    ),
    anchor!(
        C::AnalysisRound(An::TimeHistory),
        "Time Varying Static Loads",
        "analysis.time_history.time_varying"
    ),
    anchor!(
        C::AnalysisRound(An::ResultFunctions),
        "Define Result Functions",
        "analysis.result_functions"
    ),
    anchor!(
        C::AnalysisRound(An::ResultFunctions),
        "Define Concurrent Result Groups",
        "analysis.concurrent_result_groups"
    ),
    anchor!(
        C::AnalysisRound(An::TimeHistory),
        "Ground Acceleration",
        "analysis.time_history.ground"
    ),
    anchor!(
        C::AnalysisRound(An::TimeHistory),
        "Time History Analysis",
        "analysis.time_history.analysis"
    ),
    anchor!(
        C::AnalysisRound(An::TimeHistory),
        "Nonlinear Time History (F4)",
        "analysis.time_history.nonlinear"
    ),
    anchor!(
        C::AnalysisRound(An::TimeHistory),
        "Displ./Velo./Accel.",
        "analysis.time_history.output"
    ),
    anchor!(
        C::AnalysisRound(An::TimeHistory),
        "Time History Graph",
        "analysis.time_history.graph"
    ),
    // Pushover (analysis.rs)
    anchor!(
        C::AnalysisRound(An::Pushover),
        "Pushover Global Control",
        "analysis.pushover.global"
    ),
    anchor!(
        C::AnalysisRound(An::Pushover),
        "Pushover Load Case",
        "analysis.pushover.load_case"
    ),
    anchor!(
        C::AnalysisRound(An::Pushover),
        "Define Pushover Hinge Properties",
        "analysis.pushover.hinge"
    ),
    anchor!(
        C::AnalysisRound(An::Pushover),
        "Perform Pushover Analysis(All)",
        "analysis.pushover.perform"
    ),
    anchor!(
        C::AnalysisRound(An::Pushover),
        "Pushover Curve",
        "analysis.pushover.curve"
    ),
    anchor!(
        C::AnalysisRound(An::Pushover),
        "Pushover Hinge Status Results",
        "analysis.pushover.hinge_status"
    ),
    anchor!(
        C::AnalysisRound(An::Pushover),
        "Pushover Graph",
        "analysis.pushover.graph"
    ),
    // Nonlinear (analysis.rs)
    anchor!(
        C::AnalysisRound(An::Nonlinear),
        "Load Sequence for Nonlinear",
        "analysis.nonlinear.load_sequence"
    ),
    anchor!(
        C::AnalysisRound(An::Nonlinear),
        "Nonlinear (Hinge/Gap/Arc-Length)",
        "analysis.nonlinear.control"
    ),
    anchor!(
        C::AnalysisRound(An::Nonlinear),
        "Hinge Hysteresis (Bilinear/Clough/Takeda)",
        "analysis.nonlinear.hysteresis"
    ),
    anchor!(
        C::AnalysisRound(An::Nonlinear),
        "Inel. Control Data",
        "analysis.nonlinear.control"
    ),
    anchor!(
        C::AnalysisRound(An::Nonlinear),
        "Assign Pushover Hinge Properties",
        "analysis.nonlinear.hinge_assignment"
    ),
    anchor!(
        C::AnalysisRound(An::Nonlinear),
        "Inelastic Hinge",
        "analysis.nonlinear.hinge_properties"
    ),
    anchor!(
        C::AnalysisRound(An::Nonlinear),
        "Inelastic Material",
        "analysis.nonlinear.inelastic_materials"
    ),
    anchor!(
        C::AnalysisRound(An::Nonlinear),
        "Plastic Material",
        "analysis.nonlinear.plastic_materials"
    ),
    // Plate / wall RC assignment (building.rs)
    anchor!(
        C::Building(Bd::PlateWall),
        "Meshed Design",
        "building.plate_wall.plate"
    ),
    anchor!(
        C::Building(Bd::PlateWall),
        "Plate Beam Data for Design",
        "building.plate_wall.plate_beam_data"
    ),
    anchor!(
        C::Building(Bd::PlateWall),
        "Rebar Input for Plate Beam",
        "building.plate_wall.plate_rebar"
    ),
    anchor!(
        C::Building(Bd::PlateWall),
        "Plate Beam Data for Checking",
        "building.plate_wall.plate_beam_checking"
    ),
    anchor!(
        C::Building(Bd::PlateWall),
        "Plate Column Data for Design",
        "building.plate_wall.wall"
    ),
    anchor!(
        C::Building(Bd::PlateWall),
        "Rebar Input for Plate Column",
        "building.plate_wall.wall_rebar"
    ),
    anchor!(
        C::Building(Bd::PlateWall),
        "Plate Column Data for Checking",
        "building.plate_wall.wall_checking"
    ),
    anchor!(
        C::Building(Bd::PlateWall),
        "Plate/Wall RC Assignment",
        "building.plate_wall.assignment"
    ),
    // Steel member parameters (steel.rs)
    anchor!(
        C::Steel(Sd::MemberParams),
        "Unbraced Length (L,Lb)",
        "steel.member.unbraced"
    ),
    anchor!(
        C::Steel(Sd::MemberParams),
        "Effective Length Factor (K)",
        "steel.member.effective_length"
    ),
    anchor!(
        C::Steel(Sd::MemberParams),
        "Equivalent Moment correction Factor (Cm)",
        "steel.member.equivalent_moment"
    ),
    anchor!(
        C::Steel(Sd::MemberParams),
        "Modify Member Type",
        "steel.member.member_type"
    ),
    anchor!(
        C::Steel(Sd::MemberParams),
        "Bending Coefficient /Equivalent Moment Factor",
        "steel.member.bending_coefficient"
    ),
    // Concrete member parameters (concrete.rs)
    anchor!(
        C::Concrete(Cd::MemberParams),
        "Beam Section Data for Design",
        "concrete.member.beam_design"
    ),
    anchor!(
        C::Concrete(Cd::MemberParams),
        "Column Section Data for Design",
        "concrete.member.column_design"
    ),
    anchor!(
        C::Concrete(Cd::MemberParams),
        "Beam Section Data for Checking",
        "concrete.member.beam_checking"
    ),
    anchor!(
        C::Concrete(Cd::MemberParams),
        "Column Section Data for Checking",
        "concrete.member.column_checking"
    ),
    anchor!(
        C::Concrete(Cd::MemberParams),
        "Column General Section Data for Checking",
        "concrete.member.column_general"
    ),
    // Bridge stiffeners (bridgedesign.rs)
    anchor!(
        C::BridgeDesign(Bg::Stiffeners),
        "Transverse Stiffener of Section",
        "bridge.stiffeners.transverse_section"
    ),
    anchor!(
        C::BridgeDesign(Bg::Stiffeners),
        "Longitudinal Stiffener",
        "bridge.stiffeners.longitudinal"
    ),
    anchor!(
        C::BridgeDesign(Bg::Stiffeners),
        "Transverse Stiffener",
        "bridge.stiffeners.transverse"
    ),
    anchor!(
        C::BridgeDesign(Bg::Stiffeners),
        "Transverse Stiffener of End Support",
        "bridge.stiffeners.end_support"
    ),
    anchor!(
        C::BridgeDesign(Bg::Stiffeners),
        "Stiffener Assignment",
        "bridge.stiffeners.assignment"
    ),
    // Building design execution / results (building.rs)
    anchor!(
        C::Building(Bd::Perform),
        "SRC Code Check",
        "building.perform.src_check"
    ),
    anchor!(
        C::Building(Bd::Perform),
        "SRC Optimal Design",
        "building.perform.src_optimal"
    ),
    anchor!(
        C::Building(Bd::Perform),
        "SRC Design Result",
        "building.perform.src_result"
    ),
    anchor!(
        C::Building(Bd::Perform),
        "Punching Shear Check",
        "building.perform.punching"
    ),
    anchor!(
        C::Building(Bd::Perform),
        "Plate/Wall RC Result",
        "building.perform.plate_result"
    ),
    // Composite sections (composite.rs)
    anchor!(
        C::Composite(Cp::Sections),
        "Design Material",
        "composite.sections.material"
    ),
    anchor!(
        C::Composite(Cp::Sections),
        "Longitudinal Reinforcement",
        "composite.sections.longitudinal_rebar"
    ),
    anchor!(
        C::Composite(Cp::Sections),
        "Define Flange & Web",
        "composite.sections.flange_web"
    ),
    anchor!(
        C::Composite(Cp::Sections),
        "Unbraced Length",
        "composite.sections.unbraced"
    ),
    anchor!(
        C::Composite(Cp::Sections),
        "Lateral Torsional Buckling Data",
        "composite.sections.ltb"
    ),
    // Building parameters (building.rs)
    anchor!(
        C::Building(Bd::Parameters),
        "Definition of Frame",
        "building.parameters.frame"
    ),
    anchor!(
        C::Building(Bd::Parameters),
        "Design Code",
        "building.parameters.design_code"
    ),
    anchor!(
        C::Building(Bd::Parameters),
        "Modify SRC Material",
        "building.parameters.src_material"
    ),
    anchor!(
        C::Building(Bd::Parameters),
        "Plate/Wall RC Parameters",
        "building.parameters.plate"
    ),
];

/// Head labels with no dialog section: banner stays, named here
/// and in the partial list instead of faking a position.
pub const DEEP_LINK_PARTIALS: &[DeepLinkPartial] = &[
    DeepLinkPartial {
        command: C::AnalysisRound(An::TimeHistory),
        label: "Time History Result Tables",
        reason: "result tables; the dialog only exports CSV histories",
    },
    DeepLinkPartial {
        command: C::AnalysisRound(An::Pushover),
        label: "Pushover Hinge Result Tables",
        reason: "result table; hinge sequence is in the CSV export",
    },
];

/// Anchor key for one Ribbon label of `cmd`, if U3b anchored it.
pub fn deep_link_anchor(cmd: Command, label: &str) -> Option<&'static str> {
    DEEP_LINK_ANCHORS
        .iter()
        .find(|a| a.command == cmd && a.label == label)
        .map(|a| a.key)
}

/// Whether one Ribbon label of `cmd` is an explicit banner partial.
pub fn deep_link_is_partial(cmd: Command, label: &str) -> bool {
    DEEP_LINK_PARTIALS
        .iter()
        .any(|p| p.command == cmd && p.label == label)
}

/// Resolve a Ribbon label to its command + deep-link section
/// (debug screenshot hook; sub-entries resolve through
/// [`SUB_COMMANDS`]).
pub fn deep_link_item(label: &str) -> Option<(Command, &'static str)> {
    for tab in std::iter::once(&FILE_MENU).chain(TABS.iter()) {
        for (_, _, item) in tab.items() {
            if item.shortcut {
                continue;
            }
            if item.label == label
                && let Some(cmd) = item.command
            {
                return Some((
                    cmd,
                    if item.section.is_empty() {
                        item.label
                    } else {
                        item.section
                    },
                ));
            }
            for sub in item.sub {
                if *sub == label
                    && let Some(cmd) = sub_item(item, sub).command
                {
                    return Some((cmd, sub));
                }
            }
        }
    }
    None
}

/// Counts of (done, partial, todo) items over the whole registry.
pub fn status_counts() -> (usize, usize, usize) {
    let mut c = (0, 0, 0);
    for t in TABS.iter().chain(std::iter::once(&FILE_MENU)) {
        for (_, _, i) in t.items().filter(|(_, _, i)| !i.shortcut) {
            match i.status {
                Status::Done => c.0 += 1,
                Status::Partial => c.1 += 1,
                Status::Todo => c.2 += 1,
            }
        }
    }
    c
}

/// Render the registry as the Markdown feature map table.
#[cfg_attr(not(test), allow(dead_code))]
pub fn to_markdown() -> String {
    let mut out = String::new();
    let (d, p, t) = status_counts();
    out.push_str(&format!(
        "> 由 `apps/apus/src/ui/nx/registry.rs` 生成：已实现 {d} · 部分 {p} · 占位 {t}（共 {}）。\n\n",
        d + p + t
    ));
    for tab in std::iter::once(&FILE_MENU).chain(TABS.iter()) {
        let zh = |en: &str| apus::i18n::zh(en).unwrap_or(en).to_string();
        out.push_str(&format!("### {} {}\n\n", tab.name, zh(tab.name)));
        out.push_str(
            "| 面板 | 命令 | 中文名 | 状态 | 阶段 | 现有实现 / 说明 |\n|---|---|---|---|---|---|\n",
        );
        let shortcuts: Vec<&str> = tab
            .items()
            .filter(|(_, _, i)| i.shortcut)
            .map(|(_, _, i)| i.label)
            .collect();
        if !shortcuts.is_empty() {
            out.push_str(&format!(
                "> 快捷按钮（指向其他选项卡中已登记的命令，不重复计数）：{}\n\n",
                shortcuts.join(" / ")
            ));
        }
        for (m, p, i) in tab.items().filter(|(_, _, i)| !i.shortcut) {
            {
                let panel = if m.name.is_empty() {
                    p.name.to_string()
                } else {
                    format!("{} › {}", m.name, p.name)
                };
                let phase = if i.phase == 0 {
                    "—".to_string()
                } else {
                    format!("P{}", i.phase)
                };
                let mut note = String::new();
                if let Some(cmd) = i.command {
                    note.push_str(&format!("`{}`", cmd.id()));
                }
                if !i.note.is_empty() {
                    if !note.is_empty() {
                        note.push('；');
                    }
                    note.push_str(i.note);
                }
                if !i.sub.is_empty() {
                    if !note.is_empty() {
                        note.push('；');
                    }
                    note.push_str(&format!("子项：{}", i.sub.join(" / ")));
                }
                let cell = |s: &str| s.replace('|', "\\|");
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} |\n",
                    cell(&panel),
                    cell(i.label),
                    cell(&zh(i.label)),
                    i.status.label(),
                    phase,
                    cell(&note)
                ));
            }
        }
        out.push('\n');
    }
    out
}

// ════════════════════════════════════════════════════════════════════════
// Registry data
// ════════════════════════════════════════════════════════════════════════

use super::super::draw::DrawTool as Dr;
use super::analysis::AnalysisTool as An;
use super::bridge::BridgeTool as Br;
use super::bridgedesign::BridgeDesignTool as Bg;
use super::building::BuildingTool as Bd;
use super::capture::CaptureTool as Cap;
use super::composite::CompositeTool as Cp;
use super::concrete::ConcreteTool as Cd;
use super::connections::ConnTool as Cn;
use super::csps::CsPsTool as CsP;
use super::gd::GdTool as Gd;
use super::general::GenTool as G;
use super::initial_forces::IfTool as IfT;
use super::io::IoTool as Io;
use super::p2::ModelOp as Op;
use super::p3::PropTool as Pt;
use super::p4::BoundaryTool as Bt;
use super::p5::LoadTool as Lt;
use super::p6::DynTool as Dt;
use super::p7::MovingTool as Mv;
use super::p8::StageTool as St;
use super::p9::PscTool as Ps;
use super::p10::CableTool as Cb;
use super::panes::TableKind;
use super::plate::PlateTool as Pl;
use super::report::ReportTool as Rp;
use super::results_view::RvCmd as Rv;
use super::seismic::SeismicTool as Se;
use super::select::SelectTool as Sl;
use super::snapview::SvCmd as Sv;
use super::solid::SolidTool as So;
use super::steel::SteelTool as Sd;
use super::steel_intl::SteelIntlTool as Si;
use super::storey::StoreyTool as Sy;
use super::timber::TimberTool as Td;
use super::w1::W1Tool as W1;
use super::x2cheap::X2Tool as X2;
use Command as C;
use WorkModule as M;
use apus::model::PresetModel;

#[path = "registry_data.rs"]
mod data;
pub use data::{FILE_MENU, SUB_COMMANDS, TABS};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn all_tabs() -> impl Iterator<Item = &'static NxTab> {
        std::iter::once(&FILE_MENU).chain(TABS.iter())
    }

    #[test]
    fn tabs_follow_civil_nx_order() {
        let names: Vec<_> = TABS.iter().map(|t| t.name).collect();
        assert_eq!(
            names,
            [
                "Project",
                "View",
                "Structure",
                "Bridge",
                "Node / Element",
                "Properties",
                "Boundary",
                "Load",
                "Analysis",
                "Results",
                "Pushover",
                "Design",
                "Rating",
                "Apps"
            ]
        );
    }

    #[test]
    fn every_tab_mode_and_panel_is_non_empty() {
        for t in all_tabs() {
            assert!(!t.modes.is_empty(), "{}", t.name);
            for m in t.modes {
                assert!(!m.panels.is_empty(), "{} {}", t.name, m.name);
                for p in m.panels {
                    assert!(!p.items.is_empty(), "{} {} {}", t.name, m.name, p.name);
                }
            }
        }
    }

    #[test]
    fn labels_are_unique_within_a_panel() {
        for t in all_tabs() {
            for m in t.modes {
                for p in m.panels {
                    let mut seen = HashSet::new();
                    for i in p.items {
                        assert!(
                            seen.insert(i.label),
                            "{} › {} › {}",
                            t.name,
                            p.name,
                            i.label
                        );
                    }
                }
            }
        }
    }

    /// GUI round G1: the workflow display order is a permutation of all
    /// tabs (none removed), grouped 建模→荷载→分析→设计→结果→工具， and every
    /// one of the 442 palette commands stays reachable (palette lists the
    /// whole registry; Ribbon location resolves for the wired majority).
    #[test]
    fn workflow_display_order_keeps_every_tab_and_command() {
        let order = display_order();
        assert_eq!(order.len(), TABS.len());
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..TABS.len()).collect::<Vec<_>>());
        let stages: Vec<WorkflowStage> = order
            .iter()
            .map(|&i| tab_stage(TABS[i].name).expect("every tab has a stage"))
            .collect();
        assert!(
            stages.windows(2).all(|w| w[0] <= w[1]),
            "stages must be grouped in workflow order: {stages:?}"
        );
        for stage in WorkflowStage::ALL {
            assert!(stages.contains(&stage), "stage {stage:?} has a tab");
        }
        // All 442 commands reachable through the palette registry
        // (IFa +2 / IFb +4 initial-force entries).
        assert_eq!(Command::ALL.len(), 442);
        let located = Command::ALL
            .iter()
            .filter(|&&c| command_location(c).is_some())
            .count();
        println!("commands with a Ribbon location: {located}/429");
        assert!(
            located >= 250,
            "most commands carry a Ribbon location hint, got {located}"
        );
        // Spot-check the hint + badge source.
        let (tab, _panel, _status) =
            command_location(Command::RunAnalysis).expect("Run Analysis is on the Ribbon");
        assert_eq!(tab, "Analysis");
    }

    /// U3a banner-noise fix: some commands are shared by several
    /// labels (banner warranted), most have exactly one (no banner).
    #[test]
    fn command_label_count_separates_multi_from_single_label() {
        let counts: Vec<usize> = Command::ALL
            .iter()
            .map(|&c| command_label_count(c))
            .collect();
        assert!(counts.iter().any(|&n| n >= 2), "multi-label commands exist");
        assert!(
            counts.iter().filter(|&&n| n == 1).count() > counts.iter().filter(|&&n| n >= 2).count(),
            "single-label commands are the majority"
        );
    }

    /// V1a: Change Boundary / Load Group reuse the group-dialog
    /// commands, adding two multi-label commands (55 / 102).
    /// V1b: Transparency shares DisplaySettings (Inspector Display
    /// group) with Display: 56 / 103.
    /// X2 Apps labelling maps 7 labels onto existing commands;
    /// four were single-label (Report, MctShell, Preferences,
    /// AiSettings) and become multi-label, the other three join
    /// already-multi commands: 60 / 110.
    /// U3b anti-missing registration: every label of every head
    /// command is either anchored or an explicit banner partial
    /// (never both, never neither), the anchor key is actually
    /// inserted in a dialog source, and the multi-label census
    /// matches the addendum (51 commands; 98 redundant distinct
    /// labels — the addendum's 99 counted one duplicated label
    /// occurrence).  U4b adds two shared commands (ViewOptions =
    /// Display Option + View Options; ProjectInformation =
    /// Project Information + Project Status): 53 / 100.
    /// P3b: Next reuses CycleViewport (Next + Next Viewport),
    /// Tile Horizontally / Vertically map onto ViewLayout(2) /
    /// SplitViewportDown — three more multi-label commands:
    /// 64 / 115.
    /// TH1a: Time History Functions / Dynamic Nodal Loads /
    /// Dynamic Nodal Loads Table leave the TimeHistory command
    /// for their own commands/table: redundant labels 115 -> 113.
    /// TH1b: ResultFunctions carries Define Result Functions +
    /// Define Concurrent Result Groups and TimeHistory gains
    /// Time Varying Static Loads: 65 / 115.
    /// TH2a: Force (Beam/Truss/General Link) joins the same
    /// ResultFunctions dialog: 65 / 116.
    /// TH2b: Force Diagram joins it too: 65 / 117.
    /// V2b: Named Plane joins DefineUcs: 66 / 118.
    /// MVa: Traffic Surface Lanes + Plate Elements for Influence
    /// Surface share the SurfaceLanes dialog: 67 / 119.
    /// MVb: the three Lane Supports entries share the LaneSupports
    /// dialog: 68 / 121 (EXT1 Save/Load Results are single-label
    /// commands and do not change the census).
    /// NL: Inelastic Hinge / Inelastic Material / Plastic Material
    /// join the Nonlinear dialog: 68 / 124.
    #[test]
    fn deep_link_head_labels_are_all_registered() {
        let multi: Vec<usize> = Command::ALL
            .iter()
            .map(|&c| command_label_count(c))
            .filter(|&n| n >= 2)
            .collect();
        assert_eq!(multi.len(), 68, "multi-label commands");
        assert_eq!(
            multi.iter().map(|n| n - 1).sum::<usize>(),
            124,
            "redundant labels"
        );
        let dialog_src = [
            include_str!("analysis.rs"),
            include_str!("building.rs"),
            include_str!("steel.rs"),
            include_str!("concrete.rs"),
            include_str!("bridgedesign.rs"),
            include_str!("composite.rs"),
        ]
        .join("\n");
        let mut anchored = 0;
        let mut partial = 0;
        for &cmd in DEEP_LINK_HEAD_COMMANDS {
            let labels = command_labels(cmd);
            assert!(labels.len() >= 4, "{cmd:?} is a head command");
            for label in labels {
                let anchor = deep_link_anchor(cmd, label);
                let is_partial = deep_link_is_partial(cmd, label);
                assert!(
                    anchor.is_some() ^ is_partial,
                    "{cmd:?} label {label:?}: anchored={anchor:?} partial={is_partial}"
                );
                if let Some(key) = anchor {
                    anchored += 1;
                    assert!(
                        dialog_src.contains(&format!("\"{key}\"")),
                        "anchor key {key} not inserted in any head dialog"
                    );
                } else {
                    partial += 1;
                }
            }
        }
        // TH1a/TH1b: anchors also exist for the single-label
        // dynamic-load commands (not head commands).
        assert_eq!(
            anchored,
            DEEP_LINK_ANCHORS
                .iter()
                .filter(|a| DEEP_LINK_HEAD_COMMANDS.contains(&a.command))
                .count()
        );
        assert_eq!(partial, DEEP_LINK_PARTIALS.len());
        // No registration points at a label the registry dropped.
        for a in DEEP_LINK_ANCHORS {
            assert!(command_labels(a.command).contains(&a.label), "{a:?}");
        }
        for p in DEEP_LINK_PARTIALS {
            assert!(command_labels(p.command).contains(&p.label), "{p:?}");
            assert!(!p.reason.is_empty());
        }
    }

    #[test]
    fn status_is_consistent_with_command_and_phase() {
        for t in all_tabs() {
            for (_, p, i) in t.items() {
                let at = format!("{} › {} › {}", t.name, p.name, i.label);
                match i.status {
                    Status::Done => {
                        assert!(i.command.is_some(), "{at}: done without command");
                        assert_eq!(i.phase, 0, "{at}");
                    }
                    Status::Partial => {
                        assert!(i.phase >= 1, "{at}");
                        assert!(!i.note.is_empty(), "{at}: partial needs a note");
                    }
                    Status::Todo => {
                        assert!(i.command.is_none(), "{at}");
                        assert!(i.phase >= 1, "{at}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_wired_command_is_registered() {
        for t in all_tabs() {
            for (_, _, i) in t.items() {
                if let Some(cmd) = i.command {
                    // OpenTable / presets / backends are parameterised; check
                    // the id is well-formed instead of membership in ALL.
                    assert!(cmd.id().contains('.'), "{}", cmd.id());
                    assert!(!cmd.label().is_empty());
                }
            }
        }
    }

    #[test]
    fn tab_modules_resolve() {
        for m in [
            WorkModule::Model,
            WorkModule::Load,
            WorkModule::Analysis,
            WorkModule::Results,
        ] {
            let i = tab_for_module(m).expect("tab for module");
            assert_eq!(TABS[i].module, Some(m));
        }
        let (d, p, t) = status_counts();
        // Capture round H: 122 done / 172 partial / 209 todo (503);
        // quick-wins round adds 2 sample-model entries, the Model
        // Checker (partial) and About (done) → 125/173/209 (507);
        // bridge wizards + precamber round wires 10 placeholders
        // (PSC box/option, composite option/girder, General + FCM
        // camber control/graph/table) → 125/183/199 (507);
        // building-design round 4 wires the 7 SRC placeholders, the
        // frame definition, meshed design and the 6 plate beam/column
        // entries, and adds the Plate/Wall RC panel (4 partial) and
        // the Building Design sample (done) -> 127/215/173 (515);
        // bridge-design deepening wires 5 placeholders (longitudinal/
        // transverse/end-support stiffeners, transverse stiffener of
        // section, damage equivalence factor) and adds the Bridge
        // Design panel (5 partial) and sample (done) -> 128/225/168
        // (521).
        // storey/grid + load-completion round wires 11 placeholders
        // (Define Grid, Bill of Material, pressure/plane/floor load
        // types + assignment, hydrostatic, finishing, settlement
        // group/cases) and adds Storeys + Group Temperature (partial)
        // and the Storey Frame sample (done) → 126/196/188 (510).
        // nonlinear-deepening round adds the Nonlinear
        // (Hinge/Gap/Arc-Length) entry (partial) and the Nonlinear
        // Demo sample (done), and wires Assign Pushover Hinge
        // Properties + Load Sequence for Nonlinear (partial)
        // -> 129/228/166 (523).
        // mesh-deepening round wires Define Domain + Define
        // Sub-Domain (minimal point/line refinement, partial) and
        // adds Mesh Smoothing / Quality Optimization + Adaptive
        // Mesh Refinement (partial) -> 129/232/164 (525).
        // AI round 1 adds AI Assistant + AI Settings (both partial,
        // extra non-Civil-NX entries in Apps > This App)
        // -> 129/234/164 (527).
        // MODELING M1 adds the Direct Modeling panel (mode switch +
        // draw node done, draw beam / plate partial)
        // -> 131/236/164 (531).
        // MODELING M2 adds the Edit panel (linear / polar array,
        // transform, split done; mirror / extend-trim partial)
        // -> 135/238/164 (537).
        // MODELING M3 adds Select by Rule (done, extra); grid /
        // storey drive, batch copy and wizard persistence deepen the
        // existing Define Grid / Storeys / wizard partials
        // -> 136/238/164 (538).
        // MODELING M4a adds the DXF Underlay entry (partial, extra)
        // and deepens Import (DXF entities/units/layer mapping);
        // -> 136/239/164 (539).
        // MODELING M4b adds Table Import + IFC Import entries (both
        // partial, extra) and deepens Import / AI Assistant notes;
        // -> 136/241/164 (541).
        // AI round 3 adds AI Template Library + AI Screenshot
        // Attachment entries (both partial, extra) and deepens the
        // AI Assistant / AI Settings notes (feedback loop, stage /
        // mesh / design commands);
        // -> 136/243/164 (543).
        // F2 nonlinear deepening adds Fibre Section (M-phi / P-M)
        // + Hinge Hysteresis entries (both partial, extra) and
        // deepens Nonlinear / Pushover notes;
        // -> 136/245/164 (545).
        // F3 design deepening wires Seismic Device (todo -> partial)
        // and adds Isolation / Damping Design (partial, extra)
        // -> 136/247/163 (546).
        // PP1 post-processing visualisation adds Contour Lines +
        // Extrema Markers + Probe (partial, extra) and wires Local
        // Direction Force Sum (todo -> partial, section-cut resultant);
        // legend note deepened (vertical default / stacking)
        // -> 136/253/162 (551).
        // PP2a data deepening adds Envelope Governing Source +
        // Time History Spectrum (FFT) + Influence Line Linkage
        // (partial, extra); hover note deepened
        // -> 136/256/162 (554).
        // PP2b adds Hysteresis Viewer (partial, extra) and deepens
        // the table note (grouping + conditional formatting);
        // -> 136/257/162 (555).
        // PP3a adds Calculation Report + Drawing Atlas (partial,
        // extra); -> 136/259/162 (557).
        // PP3b adds Reinforcement Section DXF (partial, extra);
        // -> 136/260/162 (558).
        // PP4a adds Dual-Model Comparison (partial, extra);
        // -> 136/261/162 (559).
        // PP4b adds External Comparison + Sanity Checks (partial,
        // extra); -> 136/263/162 (561).
        // L1 load deepening wires two placeholders to partial and
        // deepens load notes; -> 136/265/160 (561).
        // B1a wires Surface Spring Supports (todo -> partial) and
        // deepens spring / boundary-table / reaction notes;
        // -> 136/266/159 (561).
        // B1b wires Soil Spring (todo -> partial, m-method) and
        // deepens surface-spring / boundary-table / reaction notes;
        // -> 136/267/158 (561).
        // B2a generic one-way iteration deepens the Point / General /
        // Elastic Link / Soil Spring notes only (one-sided kinds now
        // iterated per component); counts unchanged 136/267/158,
        // commands 339.
        // U1 model-window simplification removes the Global Axes /
        // View Cube / View Tabs extras (done) and their commands;
        // -> 133/267/158 (558), commands 336.
        // U2 de-duplication removes the Classic Menu extra (done)
        // and wires Preferences (todo -> done); commands stay 336
        // (-classic-shell toggle, +Preferences).
        // -> 133/267/157 (557), commands 336.
        // B2b wires General Link (todo -> partial, named property
        // layer, four types); -> 133/268/156 (557), commands 337,
        // tables 93 -> 95.
        // U3b adds the Structural Toolbox placeholder (partial,
        // extra, yan 2026-12-23); -> 133/269/156 (558),
        // commands 338.
        // L2 wires Create Load Cases Using Load Combinations
        // (todo -> partial, Add only), Nodal Body Force (todo ->
        // partial subset), Plate Thickness Temperatures (todo ->
        // done), Nodal Temperatures (todo -> partial averaging) and
        // deepens Element Beam Loads (moment loads) + load /
        // temperature table notes; -> 134/272/152 (558),
        // commands 343, tables 95 -> 99.
        // B3a wires Beam End Release dialog (commands 344).
        // B3b wires Linear Constraints (todo -> partial subset);
        // commands 345, tables 99 -> 100.  (The running tally in
        // this comment had drifted one low in done/total; B3c
        // recounted from source: 135/273/151 (559) after B3b.)
        // B3c wires Plate End Release (todo -> partial weak-form
        // hinge); -> 135/274/150 (559), commands 346, tables
        // 100 -> 101.
        // U4a XS: Hidden todo -> partial + Hide Others extra
        // (done), Select Intersect todo -> partial (crossing drag
        // rule), RSI notes deferred; -> 136/276/148 (560),
        // commands 348.
        // U4b: Display / Display Option / Project Information /
        // Project Status todo -> partial (Inspector layer 2 /
        // no-selection summary, single homes); -> 136/280/144
        // (560), commands 350.
        // U4c1: Single/Two/Four Viewports extra (done);
        // -> 139/280/144 (563), commands 353.
        // U4c2: camera/legend linkage, free split/close/cycle and
        // 4 workspace presets extra (done); -> 149/280/144 (573),
        // commands 363.
        // V1a: Shrink todo -> partial, Select Volume + Change
        // Boundary / Load Group todo -> done; -> 152/281/140
        // (573), commands 365.
        // V1b: Transparency todo -> partial; -> 152/282/139 (573),
        // commands 365 (no new command: it opens the Inspector
        // Display group like Display).
        // X2 labelling (post-V1 scope check, 拍板点 6): Apps 7 todo
        // -> partial mapped onto existing counterparts (Tendon
        // Profile Generator / Dynamic Report / Text Editor /
        // Graphic Editor / Customize / API Settings / Connect),
        // Apps 2 (Convert Meta Files / Plug-in) and Design US 3
        // (R / strength reduction RC / Special Provision
        // 2.35.2(e)) stay Todo with deferred/not-planned notes;
        // -> 152/289/132 (573), commands 365 (no new command).
        // Rating's 10 placeholders carry a deferred/not-planned note
        // (yan decision 2026-12-14) but stay Todo: Status has no
        // deferred variant, so the counts above are unaffected.
        // Heat of Hydration / Railway notes re-verified still
        // deferred/not planned (2026-12-21); Train Load Generator
        // left as-is (railway boundary unconfirmed).
        // X2 cheap entries: Redraw + Pushover Text todo -> done, 19
        // todo -> partial (Inel. Control Data / Moment Curvature
        // re-homed, Change Tendon Profile, Concurrent Reaction /
        // Joint Force Group, Creep Coefficient, Main Control Data,
        // Beam / Element Detail, Nodal Results of RS, Bridge Girder
        // Diagrams, Time History Text, Fiber Section results,
        // Pushover Increment Functions / Deformations / Hinge
        // Table, General Design Table, Batch Design, Section for
        // Design); -> 154/308/111 (573), commands 384 (+18 X2
        // tools, +Redraw).
        // P3a floating windows: Window New Window / Close /
        // Close All todo -> done (old 2026-12-21 not-planned
        // notes rewritten; Next/Previous/Tile/Cascade notes now
        // carry the P3b disposition, statuses unchanged);
        // -> 157/308/108 (573), commands 387 (+NewWindow /
        // +CloseWindow / +CloseAllWindows).
        // P3b floating linkage + persistence: Window Next /
        // Previous todo -> done (Next reuses CycleViewport
        // extended over floating windows, Previous is the new
        // CycleViewportPrev), Tile Horizontally / Vertically
        // todo -> partial degraded mapping onto in-tree tiling,
        // Cascade stays todo (not planned, P3 decision);
        // -> 159/310/104 (573), commands 388.
        // TH1a dynamic loads: Dynamic Nodal Loads todo -> partial,
        // Dynamic Nodal Loads Table partial -> done (real table),
        // Functions / Load Cases / Ground Acceleration notes
        // updated (still partial); -> 160/310/103 (573),
        // commands 390 (+TimeHistoryFunctions / +DynamicNodalLoads).
        // TH1b: Time Varying Static Loads / Define Result
        // Functions / Define Concurrent Result Groups todo ->
        // partial (displacement-class subset), Multiple Support
        // / Train deferred notes; -> 160/313/100 (573),
        // commands 391 (+ResultFunctions; 760 lives in the Time
        // History dialog, no new command).
        // X3b: Merge data file todo -> partial (independent entry,
        // preview/confirm, uncarried warnings); copy carry-over
        // notes on Linear/Polar Array updated (statuses unchanged);
        // -> 160/314/99 (573), commands 392 (+MergeDataFile).
        // TH2a/TH2b/V2a/V2b: -> 160/317/96 (573), commands 392.
        // W1 cheap entries: 17 todo -> partial (pushover surfaces
        // 5, Print 3, Save Current Stage As, Section Manager,
        // Effective Width Scale Factor, Constraint Label Direction,
        // Misc. Load Tables, Diagram, Inelastic Hinge Result
        // Tables, Moment Magnifier, Scale Up Factor for Column);
        // Print Meta Files marked not planned;
        // -> 160/334/79 (573), commands 409 (+17 W1).
        // GD group damping: 3 todo -> partial (mass/stiffness,
        // strain-energy, modal ratio table);
        // -> 160/337/76 (573), commands 412 (+3 GD).
        // MVa surface lanes: 3 todo -> partial (Traffic Surface
        // Lanes, Plate Elements for Influence Surface, Influ.
        // Surfaces; selected-channel adjoint influence surfaces);
        // -> 160/340/73 (573), commands 414 (+2 MVa).
        // MVb: Vehicle Classes + Lane Supports x3 + Optimization x2
        // + Reaction by Position x3 + Reduction Moment todo ->
        // partial (10 entries; the scope estimate 347/66 undercounted
        // by 3) -> 160/350/63 (573), commands 420 (+6 MVb).
        // EXT1: Save/Load Results (.aps) added as partial extras
        // -> 160/352/63 (575), commands 422 (+2 EXT1).
        // EXT2: Export MIDAS JSON rides the Export drop-down (no new
        // registry item) -> counts unchanged, commands 423 (+1 EXT2).
        // IFa geometric initial forces: 2 todo -> partial
        // (geometric definition + control data; equilibrium entries
        // stay todo for IFb) -> 160/354/61 (575), commands 425
        // (+2 IFa), tables 118 (+1 Misc sub-table).
        // IFb equilibrium initial forces: 4 todo -> partial
        // (element forces, equilibrium nodal forces, element
        // forces CS, load contribution) -> 160/358/57 (575),
        // commands 429 (+4 IFb), tables 119 (+1 equilibrium
        // nodal-force table).
        // CSa group 1 CS/PS data: Composite Section / Time Loads /
        // Boundary Change / External Type todo -> partial (data
        // class + sync surfaces; composite solver is CSb);
        // Set-Back + Steel/SRC Optimal Design deferred notes
        // (placeholders kept) -> 160/365/50 (575), commands 436
        // (+4 CSa).
        // NL (0.17.0 first round): Inelastic Hinge / Inelastic
        // Material / Plastic Material todo -> partial (named
        // libraries in the Nonlinear dialog; Panel Zone stays
        // todo) -> 160/368/47 (575), commands 436 (no new
        // command).
        // PZ (0.17.0 second round): Panel Zone Effects todo ->
        // partial (shear-spring mode default) -> 160/369/46
        // (575), commands 437 (+1 PanelZone).  0.18a: R.C. Slab
        // Bridge Wizard todo -> partial, commands 438 (+1 RcSlab):
        // 160/370/45 (575).  0.18b: R.C. Frame/Box Wizard + Deck
        // Overhang Loads todo -> partial, commands 440 (+2):
        // 160/372/43 (575).  0.18c: Steel/SRC Optimal Design
        // todo -> partial (suggestion level, no write-back),
        // commands 441 (+1): 160/373/42 (575).  0.19a:
        // Prestressed Composite Bridge Wizard todo -> partial,
        // commands 442 (+1): 160/374/41 (575).
        assert_eq!((d, p, t), (160, 374, 41), "registry status counts");
    }

    #[test]
    fn readme_and_partial_list_counts_match_registry() {
        // X4a anti-drift: README (zh + en) and docs/partial-清单.md
        // must carry the current registry triple, command count
        // and table count — derived here, never hard-coded twice.
        let (d, p, t) = status_counts();
        let commands = Command::ALL.len();
        let tables = TableKind::ALL.len();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let readme = std::fs::read_to_string(root.join("README.md")).unwrap();
        let partial = std::fs::read_to_string(root.join("docs/partial-清单.md")).unwrap();
        for needle in [
            format!("{d} 已实现"),
            format!("{p} 部分实现"),
            format!("{t} 占位"),
            format!("命令 {commands} 条"),
            format!("表格 {tables} 种"),
            format!("{p} partial and {t} placeholders ({commands} commands, {tables} tables)"),
        ] {
            assert!(readme.contains(&needle), "README missing {needle}");
        }
        for needle in [
            format!("{d} 已实现、{p} 部分实现（partial）、{t} 占位"),
            format!("命令 {commands} 条、表格 {tables} 种"),
        ] {
            assert!(partial.contains(&needle), "partial list missing {needle}");
        }
    }

    #[test]
    fn partial_census_table_covers_all_partials() {
        // 0.21 census: docs/partial-census.md classifies every
        // partial into A (silent wrong-result risk, hardened this
        // round) / B (misleading labelling, fixed) / C (honest
        // missing). The table must cover all partials in registry
        // file order with tier counts 28/22/324; a new partial
        // forces a census row and a tier decision.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let census = std::fs::read_to_string(root.join("docs/partial-census.md")).unwrap();
        let (_, p, _) = status_counts();
        let mut tiers = (0usize, 0usize, 0usize);
        let mut rows = 0usize;
        for line in census.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            // | idx | name | registry line | tier |
            if cells.len() == 6
                && cells[1].parse::<usize>().is_ok()
                && cells[3].parse::<usize>().is_ok()
            {
                rows += 1;
                match cells[4] {
                    "A" => tiers.0 += 1,
                    "B" => tiers.1 += 1,
                    "C" => tiers.2 += 1,
                    other => panic!("unknown census tier {other}"),
                }
            }
        }
        assert_eq!(rows, p, "census rows must cover every partial");
        assert_eq!(tiers, (28, 22, 324), "census tier counts");
    }

    #[test]
    fn markdown_lists_every_item() {
        let md = to_markdown();
        let rows = md
            .lines()
            .filter(|l| l.starts_with("| ") && !l.starts_with("| 面板"))
            .count();
        let (d, p, t) = status_counts();
        assert_eq!(rows, d + p + t);
    }

    #[test]
    fn translation_coverage_of_the_ribbon() {
        // Every tab / mode / panel caption and command label must have a
        // Chinese entry; dropdown sub-items and notes are reported.
        let zh = |s: &str| apus::i18n::zh(s).is_some();
        let mut missing = Vec::new();
        let (mut n, mut ok) = (0usize, 0usize);
        let (mut ns, mut oks) = (0usize, 0usize);
        for tab in std::iter::once(&FILE_MENU).chain(TABS.iter()) {
            for name in std::iter::once(tab.name)
                .chain(tab.modes.iter().map(|m| m.name).filter(|m| !m.is_empty()))
            {
                n += 1;
                if zh(name) {
                    ok += 1
                } else {
                    missing.push(name.to_string())
                }
            }
            for (_, p, i) in tab.items() {
                for t in [p.name, i.label] {
                    n += 1;
                    if zh(t) {
                        ok += 1
                    } else {
                        missing.push(t.to_string())
                    }
                }
                for t in i
                    .sub
                    .iter()
                    .copied()
                    .chain((!i.note.is_empty()).then_some(i.note))
                {
                    ns += 1;
                    if zh(t) {
                        oks += 1
                    } else {
                        missing.push(format!("(sub/note) {t}"))
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        println!(
            "ribbon labels {ok}/{n} ({:.1} %), sub-items + notes {oks}/{ns} ({:.1} %)",
            100.0 * ok as f64 / n as f64,
            100.0 * oks as f64 / ns.max(1) as f64
        );
        for m in &missing {
            println!("  untranslated: {m}");
        }
        assert!(
            missing.iter().all(|m| m.starts_with("(sub/note)")),
            "untranslated ribbon labels: {missing:?}"
        );
        // Results round: sub-items and notes are complete too (the select /
        // snap round notes were the last gaps) — keep them complete.
        assert!(
            missing.is_empty(),
            "untranslated ribbon sub-items / notes: {missing:?}"
        );
    }

    /// Regenerate the feature map table:
    /// `NX_MAP_OUT=<file> cargo test -p apus dump_nx_feature_map -- --ignored`
    /// P10/P10b dialogs: no raw English literal may reach an egui text call
    /// (label / button / checkbox / radio / selectable / window title /
    /// selected_text / hover text / AppMessage). Text must go through
    /// `tr` / `trs` / `trf!` (or a helper that does, e.g. `row`, `theme::small`,
    /// the `s` header closure in `p10b::result_rows`).
    #[test]
    fn p10_p10b_dialog_labels_are_translated() {
        // Split top-level comma arguments of the call starting at `open`.
        fn args(src: &str, open: usize) -> Vec<String> {
            let mut out = Vec::new();
            let b = src.as_bytes();
            let mut depth = 0i32;
            let mut instr = false;
            let mut start = open + 1;
            let mut j = open + 1;
            while j < b.len() {
                let c = b[j] as char;
                if instr {
                    if c == '\\' {
                        j += 1;
                    } else if c == '"' {
                        instr = false;
                    }
                } else if c == '"' {
                    instr = true;
                } else if c == '(' || c == '[' || c == '{' {
                    depth += 1;
                } else if c == ')' || c == ']' || c == '}' {
                    if depth == 0 {
                        out.push(src[start..j].trim().to_string());
                        return out;
                    }
                    depth -= 1;
                } else if c == ',' && depth == 0 {
                    out.push(src[start..j].trim().to_string());
                    start = j + 1;
                }
                j += 1;
            }
            out
        }
        // Raw string literal (not empty, not a one-character marker).
        fn raw_lit(arg: &str) -> Option<String> {
            let a = arg.trim();
            if a.len() >= 2 && a.starts_with('"') && a.ends_with('"') {
                let inner = &a[1..a.len() - 1];
                // Status codes stay as they are in Chinese too.
                if inner == "NG" || inner == "OK" {
                    return None;
                }
                if inner.chars().count() > 1 && inner.chars().any(|c| c.is_ascii_alphabetic()) {
                    return Some(inner.to_string());
                }
            }
            None
        }
        let mut bad: Vec<String> = Vec::new();
        for (name, src) in [
            ("p10.rs", include_str!("p10.rs")),
            ("p10b.rs", include_str!("p10b.rs")),
        ] {
            // call name -> text argument index
            let calls: &[(&str, usize)] = &[
                ("ui.label", 0),
                ("ui.button", 0),
                ("ui.small_button", 0),
                ("ui.heading", 0),
                ("ui.weak", 0),
                ("ui.strong", 0),
                ("ui.menu_button", 0),
                ("ui.collapsing", 0),
                ("ui.checkbox", 1),
                ("ui.radio_value", 2),
                ("ui.selectable_value", 2),
                ("ui.selectable_label", 1),
                ("ui.colored_label", 1),
                ("egui::Button::new", 0),
                ("egui::Label::new", 0),
                ("egui::RichText::new", 0),
                ("egui::Window::new", 0),
                ("egui::CollapsingHeader::new", 0),
                ("ComboBox::from_label", 0),
                (".selected_text", 0),
                (".hint_text", 0),
                (".on_hover_text", 0),
                ("AppMessage::error", 0),
                ("AppMessage::warning", 0),
                ("AppMessage::info", 0),
            ];
            for (call, idx) in calls {
                let mut from = 0;
                while let Some(pos) = src[from..].find(call) {
                    let p = from + pos;
                    // must be followed by '(' (not part of a longer name)
                    let after = p + call.len();
                    if src[after..].starts_with('(') {
                        let a = args(src, after);
                        if let Some(arg) = a.get(*idx)
                            && let Some(lit) = raw_lit(arg)
                        {
                            let line = src[..p].matches('\n').count() + 1;
                            bad.push(format!("{name}:{line} {call} -> {lit:?}"));
                        }
                    }
                    from = after;
                }
            }
            // format! templates with letters must have become trf! already.
            let mut from = 0;
            while let Some(pos) = src[from..].find("format!(\"") {
                let p = from + pos + 9;
                let end = src[p..].find('"').map(|e| p + e).unwrap_or(p);
                let lit = &src[p..end];
                // Letters inside {} are format specifiers (variable names),
                // not text; only literal text outside braces counts.
                let outside: String = lit
                    .split('{')
                    .enumerate()
                    .flat_map(|(i, part)| {
                        if i == 0 {
                            part.chars().collect::<Vec<_>>()
                        } else {
                            part.split('}')
                                .nth(1)
                                .unwrap_or("")
                                .chars()
                                .collect::<Vec<_>>()
                        }
                    })
                    .collect();
                if outside.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2 {
                    let line = src[..p].matches('\n').count() + 1;
                    bad.push(format!("{name}:{line} format! not converted: {lit:?}"));
                }
                from = end.max(p + 1);
            }
        }
        bad.sort();
        bad.dedup();
        assert!(
            bad.is_empty(),
            "untranslated P10/P10b dialog strings:\n{}",
            bad.join("\n")
        );
    }

    #[test]
    #[ignore]
    fn dump_nx_feature_map() {
        let out = std::env::var("NX_MAP_OUT").unwrap_or_else(|_| "nx_feature_map.md".into());
        std::fs::write(&out, to_markdown()).expect("write map");
    }
}
