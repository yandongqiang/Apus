//! Lucide SVG icons (U1), ISC-licensed (see
//! `assets/icons/LICENSE-lucide.txt`; lucide-static 0.469.0).
//!
//! Icons are text SVG files under `assets/icons/lucide/`, embedded with
//! `include_str!` and rasterised by egui_extras' svg loader.  The stroke
//! colour is substituted per theme/state at draw time (`currentColor`
//! in the source files), and the cache URI carries the colour so dark
//! and light variants never collide — the audit prototype hardcoded a
//! light stroke that washed out on the light theme.

/// SVG source for `name`, if bundled.
pub fn svg(name: &str) -> Option<&'static str> {
    Some(match name {
        "activity" => include_str!("../../assets/icons/lucide/activity.svg"),
        "anchor" => include_str!("../../assets/icons/lucide/anchor.svg"),
        "arrow-down" => include_str!("../../assets/icons/lucide/arrow-down.svg"),
        "arrow-up" => include_str!("../../assets/icons/lucide/arrow-up.svg"),
        "axis-3d" => include_str!("../../assets/icons/lucide/axis-3d.svg"),
        "book-open" => include_str!("../../assets/icons/lucide/book-open.svg"),
        "bot" => include_str!("../../assets/icons/lucide/bot.svg"),
        "box" => include_str!("../../assets/icons/lucide/box.svg"),
        "boxes" => include_str!("../../assets/icons/lucide/boxes.svg"),
        "brick-wall" => include_str!("../../assets/icons/lucide/brick-wall.svg"),
        "building" => include_str!("../../assets/icons/lucide/building.svg"),
        "building-2" => include_str!("../../assets/icons/lucide/building-2.svg"),
        "calculator" => include_str!("../../assets/icons/lucide/calculator.svg"),
        "camera" => include_str!("../../assets/icons/lucide/camera.svg"),
        "chart-bar" => include_str!("../../assets/icons/lucide/chart-bar.svg"),
        "chart-line" => include_str!("../../assets/icons/lucide/chart-line.svg"),
        "check" => include_str!("../../assets/icons/lucide/check.svg"),
        "circle-dot" => include_str!("../../assets/icons/lucide/circle-dot.svg"),
        "combine" => include_str!("../../assets/icons/lucide/combine.svg"),
        "compass" => include_str!("../../assets/icons/lucide/compass.svg"),
        "construction" => include_str!("../../assets/icons/lucide/construction.svg"),
        "copy" => include_str!("../../assets/icons/lucide/copy.svg"),
        "crosshair" => include_str!("../../assets/icons/lucide/crosshair.svg"),
        "cylinder" => include_str!("../../assets/icons/lucide/cylinder.svg"),
        "download" => include_str!("../../assets/icons/lucide/download.svg"),
        "expand" => include_str!("../../assets/icons/lucide/expand.svg"),
        "eye" => include_str!("../../assets/icons/lucide/eye.svg"),
        "eye-off" => include_str!("../../assets/icons/lucide/eye-off.svg"),
        "factory" => include_str!("../../assets/icons/lucide/factory.svg"),
        "file-check" => include_str!("../../assets/icons/lucide/file-check.svg"),
        "file-plus" => include_str!("../../assets/icons/lucide/file-plus.svg"),
        "file-text" => include_str!("../../assets/icons/lucide/file-text.svg"),
        "filter" => include_str!("../../assets/icons/lucide/filter.svg"),
        "flip-horizontal-2" => include_str!("../../assets/icons/lucide/flip-horizontal-2.svg"),
        "flip-vertical-2" => include_str!("../../assets/icons/lucide/flip-vertical-2.svg"),
        "folder-open" => include_str!("../../assets/icons/lucide/folder-open.svg"),
        "frame" => include_str!("../../assets/icons/lucide/frame.svg"),
        "git-branch" => include_str!("../../assets/icons/lucide/git-branch.svg"),
        "grid-3x3" => include_str!("../../assets/icons/lucide/grid-3x3.svg"),
        "group" => include_str!("../../assets/icons/lucide/group.svg"),
        "hammer" => include_str!("../../assets/icons/lucide/hammer.svg"),
        "hard-hat" => include_str!("../../assets/icons/lucide/hard-hat.svg"),
        "house" => include_str!("../../assets/icons/lucide/house.svg"),
        "layout-grid" => include_str!("../../assets/icons/lucide/layout-grid.svg"),
        "layers" => include_str!("../../assets/icons/lucide/layers.svg"),
        "link" => include_str!("../../assets/icons/lucide/link.svg"),
        "list" => include_str!("../../assets/icons/lucide/list.svg"),
        "list-tree" => include_str!("../../assets/icons/lucide/list-tree.svg"),
        "locate-fixed" => include_str!("../../assets/icons/lucide/locate-fixed.svg"),
        "lock" => include_str!("../../assets/icons/lucide/lock.svg"),
        "lock-open" => include_str!("../../assets/icons/lucide/lock-open.svg"),
        "magnet" => include_str!("../../assets/icons/lucide/magnet.svg"),
        "minus" => include_str!("../../assets/icons/lucide/minus.svg"),
        "move" => include_str!("../../assets/icons/lucide/move.svg"),
        "move-3d" => include_str!("../../assets/icons/lucide/move-3d.svg"),
        "network" => include_str!("../../assets/icons/lucide/network.svg"),
        "package" => include_str!("../../assets/icons/lucide/package.svg"),
        "palette" => include_str!("../../assets/icons/lucide/palette.svg"),
        "panel-left" => include_str!("../../assets/icons/lucide/panel-left.svg"),
        "panel-right" => include_str!("../../assets/icons/lucide/panel-right.svg"),
        "pen-tool" => include_str!("../../assets/icons/lucide/pen-tool.svg"),
        "pencil" => include_str!("../../assets/icons/lucide/pencil.svg"),
        "pin" => include_str!("../../assets/icons/lucide/pin.svg"),
        "play" => include_str!("../../assets/icons/lucide/play.svg"),
        "plus" => include_str!("../../assets/icons/lucide/plus.svg"),
        "rectangle-horizontal" => {
            include_str!("../../assets/icons/lucide/rectangle-horizontal.svg")
        }
        "redo-2" => include_str!("../../assets/icons/lucide/redo-2.svg"),
        "refresh-cw" => include_str!("../../assets/icons/lucide/refresh-cw.svg"),
        "rotate-3d" => include_str!("../../assets/icons/lucide/rotate-3d.svg"),
        "rotate-cw" => include_str!("../../assets/icons/lucide/rotate-cw.svg"),
        "route" => include_str!("../../assets/icons/lucide/route.svg"),
        "ruler" => include_str!("../../assets/icons/lucide/ruler.svg"),
        "save" => include_str!("../../assets/icons/lucide/save.svg"),
        "scale" => include_str!("../../assets/icons/lucide/scale.svg"),
        "scan" => include_str!("../../assets/icons/lucide/scan.svg"),
        "scissors" => include_str!("../../assets/icons/lucide/scissors.svg"),
        "settings" => include_str!("../../assets/icons/lucide/settings.svg"),
        "sigma" => include_str!("../../assets/icons/lucide/sigma.svg"),
        "sliders-horizontal" => include_str!("../../assets/icons/lucide/sliders-horizontal.svg"),
        "sparkles" => include_str!("../../assets/icons/lucide/sparkles.svg"),
        "spline" => include_str!("../../assets/icons/lucide/spline.svg"),
        "split" => include_str!("../../assets/icons/lucide/split.svg"),
        "square" => include_str!("../../assets/icons/lucide/square.svg"),
        "square-dashed" => include_str!("../../assets/icons/lucide/square-dashed.svg"),
        "square-function" => include_str!("../../assets/icons/lucide/square-function.svg"),
        "thermometer" => include_str!("../../assets/icons/lucide/thermometer.svg"),
        "trash-2" => include_str!("../../assets/icons/lucide/trash-2.svg"),
        "triangle-alert" => include_str!("../../assets/icons/lucide/triangle-alert.svg"),
        "undo-2" => include_str!("../../assets/icons/lucide/undo-2.svg"),
        "ungroup" => include_str!("../../assets/icons/lucide/ungroup.svg"),
        "unlink" => include_str!("../../assets/icons/lucide/unlink.svg"),
        "upload" => include_str!("../../assets/icons/lucide/upload.svg"),
        "wand-sparkles" => include_str!("../../assets/icons/lucide/wand-sparkles.svg"),
        "waves" => include_str!("../../assets/icons/lucide/waves.svg"),
        "waypoints" => include_str!("../../assets/icons/lucide/waypoints.svg"),
        "wind" => include_str!("../../assets/icons/lucide/wind.svg"),
        "workflow" => include_str!("../../assets/icons/lucide/workflow.svg"),
        "wrench" => include_str!("../../assets/icons/lucide/wrench.svg"),
        "x" => include_str!("../../assets/icons/lucide/x.svg"),
        "zap" => include_str!("../../assets/icons/lucide/zap.svg"),
        "zoom-in" => include_str!("../../assets/icons/lucide/zoom-in.svg"),
        "zoom-out" => include_str!("../../assets/icons/lucide/zoom-out.svg"),
        "arrow-down-to-line" => include_str!("../../assets/icons/lucide/arrow-down-to-line.svg"),
        "blend" => include_str!("../../assets/icons/lucide/blend.svg"),
        "cable" => include_str!("../../assets/icons/lucide/cable.svg"),
        "car" => include_str!("../../assets/icons/lucide/car.svg"),
        "chevron-left" => include_str!("../../assets/icons/lucide/chevron-left.svg"),
        "chevron-right" => include_str!("../../assets/icons/lucide/chevron-right.svg"),
        "clipboard-list" => include_str!("../../assets/icons/lucide/clipboard-list.svg"),
        "columns-2" => include_str!("../../assets/icons/lucide/columns-2.svg"),
        "flag" => include_str!("../../assets/icons/lucide/flag.svg"),
        "flame" => include_str!("../../assets/icons/lucide/flame.svg"),
        "hand" => include_str!("../../assets/icons/lucide/hand.svg"),
        "hash" => include_str!("../../assets/icons/lucide/hash.svg"),
        "info" => include_str!("../../assets/icons/lucide/info.svg"),
        "landmark" => include_str!("../../assets/icons/lucide/landmark.svg"),
        "languages" => include_str!("../../assets/icons/lucide/languages.svg"),
        "log-out" => include_str!("../../assets/icons/lucide/log-out.svg"),
        "moon" => include_str!("../../assets/icons/lucide/moon.svg"),
        "mouse-pointer-2" => include_str!("../../assets/icons/lucide/mouse-pointer-2.svg"),
        "puzzle" => include_str!("../../assets/icons/lucide/puzzle.svg"),
        "search" => include_str!("../../assets/icons/lucide/search.svg"),
        "snowflake" => include_str!("../../assets/icons/lucide/snowflake.svg"),
        "terminal" => include_str!("../../assets/icons/lucide/terminal.svg"),
        "train-track" => include_str!("../../assets/icons/lucide/train-track.svg"),
        "weight" => include_str!("../../assets/icons/lucide/weight.svg"),
        _ => return None,
    })
}

/// All bundled icon names (sorted).
#[allow(dead_code)] // exercised by tests / future pickers
pub const NAMES: &[&str] = &[
    "activity",
    "anchor",
    "arrow-down",
    "arrow-down-to-line",
    "arrow-up",
    "axis-3d",
    "blend",
    "book-open",
    "bot",
    "box",
    "boxes",
    "brick-wall",
    "building",
    "building-2",
    "cable",
    "calculator",
    "camera",
    "car",
    "chart-bar",
    "chart-line",
    "check",
    "chevron-left",
    "chevron-right",
    "circle-dot",
    "clipboard-list",
    "columns-2",
    "combine",
    "compass",
    "construction",
    "copy",
    "crosshair",
    "cylinder",
    "download",
    "expand",
    "eye",
    "eye-off",
    "factory",
    "file-check",
    "file-plus",
    "file-text",
    "filter",
    "flag",
    "flame",
    "flip-horizontal-2",
    "flip-vertical-2",
    "folder-open",
    "frame",
    "git-branch",
    "grid-3x3",
    "group",
    "hammer",
    "hand",
    "hard-hat",
    "hash",
    "house",
    "info",
    "landmark",
    "languages",
    "layers",
    "layout-grid",
    "link",
    "list",
    "list-tree",
    "locate-fixed",
    "lock",
    "lock-open",
    "log-out",
    "magnet",
    "minus",
    "moon",
    "mouse-pointer-2",
    "move",
    "move-3d",
    "network",
    "package",
    "palette",
    "panel-left",
    "panel-right",
    "pen-tool",
    "pencil",
    "pin",
    "play",
    "plus",
    "puzzle",
    "rectangle-horizontal",
    "redo-2",
    "refresh-cw",
    "rotate-3d",
    "rotate-cw",
    "route",
    "ruler",
    "save",
    "scale",
    "scan",
    "scissors",
    "search",
    "settings",
    "sigma",
    "sliders-horizontal",
    "snowflake",
    "sparkles",
    "spline",
    "split",
    "square",
    "square-dashed",
    "square-function",
    "terminal",
    "thermometer",
    "train-track",
    "trash-2",
    "triangle-alert",
    "undo-2",
    "ungroup",
    "unlink",
    "upload",
    "wand-sparkles",
    "waves",
    "waypoints",
    "weight",
    "wind",
    "workflow",
    "wrench",
    "x",
    "zap",
    "zoom-in",
    "zoom-out",
];

/// An egui image for `name` stroked in `color`, fitted to `size` points.
/// Rasterisation happens at display size × pixels-per-point via the
/// egui_extras svg loader (installed in `main`).
pub fn image(name: &str, color: egui::Color32, size: f32) -> Option<egui::Image<'static>> {
    let src = svg(name)?;
    let hex = format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
    let tinted = src.replace("currentColor", &hex);
    let uri = format!("bytes://lucide-{name}-{}.svg", &hex[1..]);
    Some(
        egui::Image::from_bytes(uri, tinted.into_bytes()).fit_to_exact_size(egui::vec2(size, size)),
    )
}

/// Semantic icon for a ribbon/command label, by keyword.  `None` means
/// text-only (no forced glyph).  Order matters: specific first.
pub fn for_label(label: &str) -> Option<&'static str> {
    let l = label.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| l.contains(k));
    // G-a: exact short labels first (substring rules would hijack longer
    // labels, e.g. "pan" inside "Panel Zone", "frame" inside wizards).
    // Direction labels (Front/Top/Right) stay text-only by design.
    let exact = match l.as_str() {
        "pan" => Some("hand"),
        "arch" => Some("landmark"),
        "frame" => Some("frame"),
        "active" => Some("circle-dot"),
        "connect" => Some("link"),
        "graphic files" => Some("file-text"),
        "front" | "top" | "right" => return None,
        _ => None,
    };
    if exact.is_some() {
        return exact;
    }
    Some(if has(&["panel zone"]) {
        "grid-3x3"
    } else if has(&["railway"]) {
        "train-track"
    } else if has(&["traffic", "vehicle"]) {
        "car"
    } else if has(&["sample"]) {
        "layout-grid"
    } else if has(&["exit"]) {
        "log-out"
    } else if has(&["close"]) {
        "x"
    } else if has(&["project information"]) {
        "info"
    } else if has(&["project status"]) {
        "clipboard-list"
    } else if has(&["structure type"]) {
        "building-2"
    } else if has(&["redraw", "refresh"]) {
        "refresh-cw"
    } else if has(&["named plane", "domain"]) {
        "square-dashed"
    } else if has(&["hidden", "hide"]) {
        "eye-off"
    } else if has(&["shrink"]) {
        "zoom-out"
    } else if has(&["transparency"]) {
        "blend"
    } else if has(&["axes"]) {
        "axis-3d"
    } else if has(&["msaa"]) {
        "scan"
    } else if has(&["light / dark"]) {
        "moon"
    } else if has(&["\u{4e2d}\u{6587}"]) {
        "languages"
    } else if has(&["next"]) {
        "chevron-right"
    } else if has(&["previous"]) {
        "chevron-left"
    } else if has(&["cascade", "tile", "workspace", "reset layout"]) {
        "layout-grid"
    } else if has(&["tree menu"]) {
        "list-tree"
    } else if has(&["properties", "parameters", "change property", "customize"]) {
        "sliders-horizontal"
    } else if has(&["full screen"]) {
        "expand"
    } else if has(&["dock"]) {
        "panel-left"
    } else if has(&["extend", "trim"]) {
        "scissors"
    } else if has(&["numbering", "renumbering", "compact"]) {
        "hash"
    } else if has(&["text editor", "edit"]) {
        "pencil"
    } else if has(&["graphic editor"]) {
        "pen-tool"
    } else if has(&["advanced create"]) {
        "plus"
    } else if has(&["batch modify"]) {
        "boxes"
    } else if has(&["query"]) {
        "search"
    } else if has(&["thickness"]) {
        "ruler"
    } else if has(&["curvature"]) {
        "chart-line"
    } else if has(&["linear constraints", "constraint label"]) {
        "lock"
    } else if has(&["self weight"]) {
        "arrow-down-to-line"
    } else if has(&["masses"]) {
        "weight"
    } else if has(&["ground acceleration"]) {
        "activity"
    } else if has(&["cooling"]) {
        "snowflake"
    } else if has(&["convection", "heat"]) {
        "flame"
    } else if has(&["main control", "control data"]) {
        "settings"
    } else if has(&["stresses"]) {
        "chart-bar"
    } else if has(&["model only"]) {
        "box"
    } else if has(&["legend"]) {
        "list"
    } else if has(&["extrema"]) {
        "flag"
    } else if has(&["probe"]) {
        "crosshair"
    } else if has(&["hover"]) {
        "mouse-pointer-2"
    } else if has(&["dual-model", "comparison"]) {
        "columns-2"
    } else if has(&["influ"]) {
        "chart-line"
    } else if has(&["tracer"]) {
        "route"
    } else if has(&["camber"]) {
        "spline"
    } else if has(&["displ"]) {
        "activity"
    } else if has(&["length", "slenderness", "stiffener", "flange"]) {
        "ruler"
    } else if has(&[
        "factor",
        "coefficient",
        "parameter",
        "allowable",
        "provision",
        "aashto",
        "cs454",
        "damage",
        "residual",
        "serviceability",
        "magnifier",
        "connector",
        "definition of frame",
    ]) {
        "calculator"
    } else if has(&["plug-in"]) {
        "puzzle"
    } else if has(&["command palette"]) {
        "terminal"
    } else if has(&["toolbox"]) {
        "wrench"
    } else if has(&["ai assistant", "ai settings"]) {
        "sparkles"
    } else if has(&["undo"]) {
        "undo-2"
    } else if has(&["redo"]) {
        "redo-2"
    } else if has(&["save"]) {
        "save"
    } else if has(&["open", "import"]) {
        "folder-open"
    } else if has(&["export", "download"]) {
        "download"
    } else if has(&["upload"]) {
        "upload"
    } else if has(&["new", "create node", "create element"]) {
        "file-plus"
    } else if has(&["delete", "remove"]) {
        "trash-2"
    } else if has(&["copy", "duplicate", "replicate"]) {
        "copy"
    } else if has(&["mirror", "flip"]) {
        "flip-horizontal-2"
    } else if has(&["array", "pattern"]) {
        "grid-3x3"
    } else if has(&["move", "translate", "offset"]) {
        "move"
    } else if has(&["rotate", "rotation"]) {
        "rotate-cw"
    } else if has(&["scale", "resize"]) {
        "scale"
    } else if has(&["split", "divide", "mesh"]) {
        "split"
    } else if has(&["merge", "combine", "join"]) {
        "combine"
    } else if has(&["group"]) {
        "group"
    } else if has(&["node"]) {
        "circle-dot"
    } else if has(&["beam", "truss", "frame element", "member"]) {
        "spline"
    } else if has(&["plate", "shell", "wall", "slab"]) {
        "square"
    } else if has(&["solid", "volume"]) {
        "box"
    } else if has(&["section", "profile"]) {
        "rectangle-horizontal"
    } else if has(&["material", "concrete", "steel", "timber"]) {
        "layers"
    } else if has(&["spring"]) {
        "waves"
    } else if has(&["release"]) {
        "unlink"
    } else if has(&["link"]) {
        "link"
    } else if has(&["support", "boundary", "hinge"]) {
        "anchor"
    } else if has(&["load", "pressure", "force"]) {
        "arrow-down"
    } else if has(&["temperature", "thermal"]) {
        "thermometer"
    } else if has(&["wind"]) {
        "wind"
    } else if has(&[
        "seismic",
        "earthquake",
        "spectrum",
        "time history",
        "pushover",
    ]) {
        "activity"
    } else if has(&["modal", "eigen", "vibration", "harmonic"]) {
        "waves"
    } else if has(&["buckling", "stability"]) {
        "triangle-alert"
    } else if has(&["analysis", "run", "solve", "perform"]) {
        "play"
    } else if has(&["combination", "envelope"]) {
        "sigma"
    } else if has(&["design", "check", "verify", "rating"]) {
        "file-check"
    } else if has(&[
        "result",
        "diagram",
        "contour",
        "deform",
        "reaction",
        "displacement",
    ]) {
        "chart-line"
    } else if has(&["table", "list", "report", "calculation"]) {
        "list"
    } else if has(&["grid", "storey", "story", "axis", "ucs", "coordinate"]) {
        "axis-3d"
    } else if has(&["cable", "tendon", "prestress"]) {
        "cable"
    } else if has(&[
        "bridge",
        "girder",
        "deck",
        "pier",
        "abutment",
        "bearing",
        "tendon",
        "prestress",
        "cable",
        "suspension",
    ]) {
        "route"
    } else if has(&["building", "column", "storey"]) {
        "building"
    } else if has(&["foundation", "pile", "soil", "footing"]) {
        "brick-wall"
    } else if has(&["wizard", "template", "generate"]) {
        "wand-sparkles"
    } else if has(&["view", "display", "render", "camera", "perspective"]) {
        "eye"
    } else if has(&["setting", "option", "preference", "unit"]) {
        "settings"
    } else if has(&["zoom", "fit"]) {
        "zoom-in"
    } else if has(&["select", "selection", "filter"]) {
        "filter"
    } else if has(&["snap", "magnet"]) {
        "magnet"
    } else if has(&["measure", "distance", "dimension"]) {
        "ruler"
    } else if has(&["capture", "screenshot", "animation"]) {
        "camera"
    } else if has(&["stage", "construction", "creep", "shrinkage"]) {
        "construction"
    } else if has(&["connection", "bolt", "weld", "joint"]) {
        "link"
    } else if has(&["reinforcement", "rebar"]) {
        "brick-wall"
    } else if has(&["fatigue", "crack"]) {
        "zap"
    } else if has(&["isolation", "damping", "damper"]) {
        "waves"
    } else if has(&["nonlinear", "plastic", "hinge"]) {
        "square-function"
    } else if has(&["print", "drawing", "dxf", "ifc"]) {
        "file-text"
    } else if has(&["help", "about", "manual", "shortcut"]) {
        "book-open"
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_named_icon_is_bundled_and_tintable() {
        assert!(NAMES.len() >= 90);
        for n in NAMES {
            let s = svg(n).expect(n);
            assert!(s.contains("<svg"), "{n}");
            assert!(s.contains("currentColor"), "{n} must tint");
            assert!(image(n, egui::Color32::WHITE, 16.0).is_some());
        }
        assert!(svg("no-such-icon").is_none());
    }

    #[test]
    fn label_mapping_covers_high_frequency_commands() {
        for (label, icon) in [
            ("AI Assistant", "sparkles"),
            ("Save", "save"),
            ("Create Nodes", "file-plus"),
            ("Nodal Loads", "arrow-down"),
            ("Perform Analysis", "play"),
            ("View Options", "eye"),
        ] {
            assert_eq!(for_label(label), Some(icon), "{label}");
        }
        assert_eq!(for_label("Zzzqqq"), None);
    }

    #[test]
    fn registry_icon_coverage_at_least_95_percent() {
        // G-a acceptance gate: every registry command label should map
        // to an icon, except the deliberate text-only direction labels.
        use crate::ui::nx::registry::{FILE_MENU, TABS};
        let mut total = 0usize;
        let mut covered = 0usize;
        let mut missing: Vec<&str> = Vec::new();
        for tab in std::iter::once(&FILE_MENU).chain(TABS.iter()) {
            for mode in tab.modes {
                for panel in mode.panels {
                    for item in panel.items {
                        total += 1;
                        if for_label(item.label).is_some() {
                            covered += 1;
                        } else {
                            missing.push(item.label);
                        }
                    }
                }
            }
        }
        eprintln!(
            "icon coverage {covered}/{total} = {:.1}%; missing: {missing:?}",
            covered as f64 * 100.0 / total as f64
        );
        assert!(
            covered * 20 >= total * 19,
            "icon coverage {covered}/{total} below 95%; missing: {missing:?}"
        );
        // Direction labels stay text-only by design (word is the meaning).
        for label in ["Front", "Top", "Right"] {
            assert_eq!(for_label(label), None, "{label}");
        }
    }
}
