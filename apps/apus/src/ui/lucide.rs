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
        _ => return None,
    })
}

/// All bundled icon names (sorted).
#[allow(dead_code)] // exercised by tests / future pickers
pub const NAMES: &[&str] = &[
    "activity",
    "anchor",
    "arrow-down",
    "arrow-up",
    "axis-3d",
    "book-open",
    "bot",
    "box",
    "boxes",
    "brick-wall",
    "building",
    "building-2",
    "calculator",
    "camera",
    "chart-bar",
    "chart-line",
    "check",
    "circle-dot",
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
    "flip-horizontal-2",
    "flip-vertical-2",
    "folder-open",
    "frame",
    "git-branch",
    "grid-3x3",
    "group",
    "hammer",
    "hard-hat",
    "house",
    "layout-grid",
    "layers",
    "link",
    "list",
    "list-tree",
    "locate-fixed",
    "lock",
    "lock-open",
    "magnet",
    "minus",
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
    "settings",
    "sigma",
    "sliders-horizontal",
    "sparkles",
    "spline",
    "split",
    "square",
    "square-dashed",
    "square-function",
    "thermometer",
    "trash-2",
    "triangle-alert",
    "undo-2",
    "ungroup",
    "unlink",
    "upload",
    "wand-sparkles",
    "waves",
    "waypoints",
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
    Some(if has(&["ai assistant", "ai settings"]) {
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
    } else if has(&["support", "boundary", "spring", "link", "hinge", "release"]) {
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
        "layers"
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
}
