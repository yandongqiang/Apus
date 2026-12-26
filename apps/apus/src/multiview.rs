//! Multi-viewport split tree + persisted layout (U4c1 presets,
//! U4c2 free splitting + save / restore).  The drawing and state
//! swapping live in the binary crate (`ui::multiview`); the tree
//! and the settings-file form live here so `persistence` can carry
//! them.

use serde::{Deserialize, Serialize};

use crate::camera::Camera3D;

/// Preset viewport layouts (U4c1 P1).  Free splitting beyond the
/// presets is the split tree below.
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

    /// The preset split tree (leaf = viewport index).
    pub fn tree(self) -> SplitNode {
        match self {
            ViewLayout::Single => SplitNode::Leaf(0),
            ViewLayout::Two => SplitNode::split(true, 0.5, SplitNode::Leaf(0), SplitNode::Leaf(1)),
            ViewLayout::Four => SplitNode::split(
                false,
                0.5,
                SplitNode::split(true, 0.5, SplitNode::Leaf(0), SplitNode::Leaf(1)),
                SplitNode::split(true, 0.5, SplitNode::Leaf(2), SplitNode::Leaf(3)),
            ),
        }
    }
}

/// Recursive viewport split tree (U4c2 free splitting).  A leaf is
/// a viewport index; a split divides its rect vertically
/// (`vertical`, side by side) or horizontally at fraction `frac`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SplitNode {
    Leaf(usize),
    Split {
        vertical: bool,
        frac: f32,
        a: Box<SplitNode>,
        b: Box<SplitNode>,
    },
}

impl Default for SplitNode {
    fn default() -> Self {
        SplitNode::Leaf(0)
    }
}

/// Splitter thickness (points) between viewports.
pub const SPLITTER: f32 = 5.0;
/// A viewport narrower than this still renders (legend / triad
/// degrade), it just cannot be shrunk further by dragging.
pub const MIN_VIEW: f32 = 120.0;

impl SplitNode {
    pub fn split(vertical: bool, frac: f32, a: SplitNode, b: SplitNode) -> Self {
        SplitNode::Split {
            vertical,
            frac,
            a: Box::new(a),
            b: Box::new(b),
        }
    }

    /// Leaf viewport indices in draw order.
    pub fn leaves(&self) -> Vec<usize> {
        let mut out = Vec::new();
        self.collect_leaves(&mut out);
        out
    }

    fn collect_leaves(&self, out: &mut Vec<usize>) {
        match self {
            SplitNode::Leaf(i) => out.push(*i),
            SplitNode::Split { a, b, .. } => {
                a.collect_leaves(out);
                b.collect_leaves(out);
            }
        }
    }

    pub fn count(&self) -> usize {
        match self {
            SplitNode::Leaf(_) => 1,
            SplitNode::Split { a, b, .. } => a.count() + b.count(),
        }
    }

    /// The preset this tree matches structurally (fractions
    /// ignored), for the toolbar highlight; `None` = free split.
    pub fn preset(&self) -> Option<ViewLayout> {
        fn shape(n: &SplitNode) -> String {
            match n {
                SplitNode::Leaf(_) => "L".into(),
                SplitNode::Split { vertical, a, b, .. } => {
                    format!(
                        "{}{}{}",
                        if *vertical { "V" } else { "H" },
                        shape(a),
                        shape(b)
                    )
                }
            }
        }
        [ViewLayout::Single, ViewLayout::Two, ViewLayout::Four]
            .into_iter()
            .find(|l| shape(&l.tree()) == shape(self))
    }

    /// Split leaf `idx` into itself + new leaf `new_idx`.
    /// Returns `false` when `idx` is not a leaf.
    pub fn split_leaf(&mut self, idx: usize, vertical: bool, new_idx: usize) -> bool {
        match self {
            SplitNode::Leaf(i) if *i == idx => {
                *self = SplitNode::split(
                    vertical,
                    0.5,
                    SplitNode::Leaf(idx),
                    SplitNode::Leaf(new_idx),
                );
                true
            }
            SplitNode::Leaf(_) => false,
            SplitNode::Split { a, b, .. } => {
                a.split_leaf(idx, vertical, new_idx) || b.split_leaf(idx, vertical, new_idx)
            }
        }
    }

    /// Remove leaf `idx`, collapsing its parent split into the
    /// sibling.  Returns `false` for the last remaining leaf.
    pub fn remove_leaf(&mut self, idx: usize) -> bool {
        match self {
            SplitNode::Leaf(_) => false,
            SplitNode::Split { a, b, .. } => {
                if **a == SplitNode::Leaf(idx) {
                    *self = (**b).clone();
                    true
                } else if **b == SplitNode::Leaf(idx) {
                    *self = (**a).clone();
                    true
                } else {
                    a.remove_leaf(idx) || b.remove_leaf(idx)
                }
            }
        }
    }

    /// Leaf rects inside `rect` (splitter gaps excluded), in draw
    /// order.  Fractions clamp so no viewport vanishes.
    pub fn rects(&self, rect: egui::Rect, out: &mut Vec<(usize, egui::Rect)>) {
        match self {
            SplitNode::Leaf(i) => out.push((*i, rect)),
            SplitNode::Split {
                vertical,
                frac,
                a,
                b,
            } => {
                let (ra, rb) = split_rect(rect, *vertical, *frac);
                a.rects(ra, out);
                b.rects(rb, out);
            }
        }
    }

    /// Splitter handles: `(path, vertical, handle rect)` where the
    /// path is the child choices (`false` = a, `true` = b) from
    /// the root to the split node.
    pub fn splitters(
        &self,
        rect: egui::Rect,
        path: &mut Vec<bool>,
        out: &mut Vec<(Vec<bool>, bool, egui::Rect)>,
    ) {
        if let SplitNode::Split {
            vertical,
            frac,
            a,
            b,
        } = self
        {
            let (ra, rb) = split_rect(rect, *vertical, *frac);
            let handle = if *vertical {
                egui::Rect::from_min_max(
                    egui::pos2(ra.max.x, rect.min.y),
                    egui::pos2(ra.max.x + SPLITTER, rect.max.y),
                )
            } else {
                egui::Rect::from_min_max(
                    egui::pos2(rect.min.x, ra.max.y),
                    egui::pos2(rect.max.x, ra.max.y + SPLITTER),
                )
            };
            out.push((path.clone(), *vertical, handle));
            path.push(false);
            a.splitters(ra, path, out);
            path.pop();
            path.push(true);
            b.splitters(rb, path, out);
            path.pop();
        }
    }

    pub fn node_mut(&mut self, path: &[bool]) -> Option<&mut SplitNode> {
        let mut cur = self;
        for &go_b in path {
            match cur {
                SplitNode::Split { a, b, .. } => cur = if go_b { b } else { a },
                SplitNode::Leaf(_) => return None,
            }
        }
        Some(cur)
    }

    /// Rect of the split node at `path` inside `rect`.
    pub fn node_rect(&self, rect: egui::Rect, path: &[bool]) -> egui::Rect {
        let mut cur = self;
        let mut r = rect;
        for &go_b in path {
            match cur {
                SplitNode::Split {
                    vertical,
                    frac,
                    a,
                    b,
                } => {
                    let (ra, rb) = split_rect(r, *vertical, *frac);
                    if go_b {
                        cur = b;
                        r = rb;
                    } else {
                        cur = a;
                        r = ra;
                    }
                }
                SplitNode::Leaf(_) => break,
            }
        }
        r
    }

    /// Validate a restored tree: 1..=`max` leaves, unique indices
    /// below `n_views`.
    pub fn is_valid(&self, n_views: usize, max: usize) -> bool {
        let leaves = self.leaves();
        if leaves.is_empty() || leaves.len() > max.max(1) {
            return false;
        }
        let mut seen = std::collections::HashSet::new();
        leaves.iter().all(|&i| i < n_views && seen.insert(i))
    }
}

pub fn clamp_frac(f: f32, total: f32) -> f32 {
    let lo = ((MIN_VIEW + SPLITTER) / total.max(1.0)).min(0.45);
    if f.is_finite() {
        f.clamp(lo, 1.0 - lo)
    } else {
        0.5
    }
}

/// Divide `rect` at `frac`, leaving a [`SPLITTER`] gap.
pub fn split_rect(rect: egui::Rect, vertical: bool, frac: f32) -> (egui::Rect, egui::Rect) {
    if vertical {
        let usable = (rect.width() - SPLITTER).max(0.0);
        let x = rect.min.x + usable * clamp_frac(frac, rect.width());
        (
            egui::Rect::from_min_max(rect.min, egui::pos2(x, rect.max.y)),
            egui::Rect::from_min_max(egui::pos2(x + SPLITTER, rect.min.y), rect.max),
        )
    } else {
        let usable = (rect.height() - SPLITTER).max(0.0);
        let y = rect.min.y + usable * clamp_frac(frac, rect.height());
        (
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, y)),
            egui::Rect::from_min_max(egui::pos2(rect.min.x, y + SPLITTER), rect.max),
        )
    }
}

/// Persisted multi-viewport layout (settings file, additive
/// `"multiview"` key; absent = single viewport as before U4c2).
/// Hidden-entity sets and the section cut are deliberately not
/// persisted: entity IDs belong to one project and could hide the
/// wrong entities in the next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedMultiView {
    pub tree: SplitNode,
    pub active: usize,
    pub views: Vec<SavedView>,
}

impl Default for SavedMultiView {
    fn default() -> Self {
        Self {
            tree: SplitNode::Leaf(0),
            active: 0,
            views: vec![SavedView::default()],
        }
    }
}

impl SavedMultiView {
    /// `None` when the saved data is unusable (hand-edited file):
    /// the app then starts single-viewport instead of guessing.
    pub fn sanitized(self) -> Option<Self> {
        if self.views.is_empty() || self.views.len() > 8 {
            return None;
        }
        if !self.tree.is_valid(self.views.len(), 8) {
            return None;
        }
        if !self.tree.leaves().contains(&self.active) {
            return None;
        }
        Some(Self {
            tree: self.tree,
            active: self.active,
            views: self.views.into_iter().map(|v| v.sanitized()).collect(),
        })
    }
}

/// One persisted floating window (P3b, settings additive key
/// `floating_views`): OS-window geometry plus a reference to its
/// viewport state, which lives in [`SavedMultiView::views`] at
/// `view_idx` (camera / display / result selection — one home for
/// view state, no duplicated snapshot to drift).  `active` marks
/// the floating window that was active at save time (the
/// `multiview` key's own `active` stays a tree leaf, so its
/// semantics are unchanged for older builds).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedFloatingView {
    pub view_idx: usize,
    /// Inner-window position in egui points (the builder /
    /// `inner_rect` coordinate space); `None` = cascade from the
    /// root window on reopen.
    pub position: Option<[f32; 2]>,
    /// Inner-window size in egui points.
    pub size: [f32; 2],
    #[serde(default, skip_serializing_if = "is_false")]
    pub active: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl Default for SavedFloatingView {
    fn default() -> Self {
        Self {
            view_idx: 0,
            position: None,
            size: [800.0, 600.0],
            active: false,
        }
    }
}

impl SavedFloatingView {
    /// Smallest floating window the host allows (builder minimum).
    pub const MIN_SIZE: [f32; 2] = [320.0, 240.0];
    pub const MAX_SIZE: [f32; 2] = [16384.0, 16384.0];
    /// Positions further out are corrupt, not a far monitor
    /// (same bound as the root window's `WindowPrefs`).
    pub const MAX_POSITION: f32 = 30_000.0;
}

/// Validate a restored `floating_views` list against the restored
/// split tree (P3b).  `None` when the data is unusable
/// (hand-edited file): the caller refuses the whole floating set
/// with a hint instead of guessing — never a silent drop.
/// Structural problems reject; sizes merely clamp to the host
/// range.  Over-cap lists are *not* rejected here: the caller
/// truncates to the GUI-editable `max_viewports` cap with a hint
/// (the user may have lowered the cap since saving).
pub fn sanitized_floating_views(
    list: Vec<SavedFloatingView>,
    tree: &SplitNode,
    n_views: usize,
) -> Option<Vec<SavedFloatingView>> {
    if list.len() > 64 {
        return None;
    }
    let leaves = tree.leaves();
    let mut seen = std::collections::HashSet::new();
    let mut active_seen = false;
    let mut out = Vec::with_capacity(list.len());
    for mut f in list {
        if f.view_idx >= n_views || leaves.contains(&f.view_idx) || !seen.insert(f.view_idx) {
            return None;
        }
        if f.active {
            if active_seen {
                return None;
            }
            active_seen = true;
        }
        if let Some([x, y]) = f.position
            && !(x.is_finite()
                && y.is_finite()
                && x.abs() <= SavedFloatingView::MAX_POSITION
                && y.abs() <= SavedFloatingView::MAX_POSITION)
        {
            return None;
        }
        if !f.size[0].is_finite() || !f.size[1].is_finite() {
            return None;
        }
        f.size = [
            f.size[0].clamp(
                SavedFloatingView::MIN_SIZE[0],
                SavedFloatingView::MAX_SIZE[0],
            ),
            f.size[1].clamp(
                SavedFloatingView::MIN_SIZE[1],
                SavedFloatingView::MAX_SIZE[1],
            ),
        ];
        out.push(f);
    }
    Some(out)
}

fn default_shrink_coeff() -> f64 {
    crate::display::DEFAULT_SHRINK
}

fn default_alpha() -> f64 {
    crate::display::DEFAULT_ALPHA
}

/// One viewport's persisted state (camera / display subset /
/// result selection; see [`SavedMultiView`] for exclusions).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedView {
    pub camera: structural_model::views::ViewState,
    /// Result view mode by label (`Model` / `Deformed` / …).
    pub mode: String,
    pub deformation_scale: f64,
    pub show_undeformed: bool,
    pub show_grid: bool,
    pub show_node_labels: bool,
    pub show_element_labels: bool,
    pub show_diagrams: bool,
    pub diagram_axial: bool,
    pub diagram_shear: bool,
    pub diagram_moment: bool,
    pub diagram_scale: f64,
    pub diagram_all_members: bool,
    /// V1a Shrink toggle + coefficient (serde default: layouts
    /// saved before V1a load with shrink off at the GUI default).
    #[serde(default)]
    pub shrink: bool,
    #[serde(default = "default_shrink_coeff")]
    pub shrink_coeff: f64,
    /// V1b Transparency alphas (serde default: layouts saved before
    /// V1b load fully opaque).
    #[serde(default = "default_alpha")]
    pub member_alpha: f64,
    #[serde(default = "default_alpha")]
    pub plate_alpha: f64,
    #[serde(default = "default_alpha")]
    pub solid_alpha: f64,
    /// V2a per-structure-group member alphas by group name (serde
    /// default: layouts saved before V2a load with no group alpha;
    /// empty map omitted so untouched layouts stay byte-identical).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub group_alphas: crate::display::GroupAlphas,
    pub plate_show: bool,
    /// Plate contour component by label, if on.
    pub plate_contour: Option<String>,
    pub plate_free_edges: bool,
    pub solid_show: bool,
    pub solid_contour: Option<String>,
    pub solid_free_faces: bool,
    /// Result selection kind code (`ActiveResult::code`) + id.
    pub result_kind: String,
    pub result_id: u32,
}

impl Default for SavedView {
    fn default() -> Self {
        Self {
            camera: Camera3D::default().state(),
            mode: "Model".into(),
            deformation_scale: 100.0,
            show_undeformed: true,
            show_grid: true,
            show_node_labels: true,
            show_element_labels: false,
            show_diagrams: false,
            diagram_axial: true,
            diagram_shear: true,
            diagram_moment: true,
            diagram_scale: 1.0,
            diagram_all_members: false,
            shrink: false,
            shrink_coeff: crate::display::DEFAULT_SHRINK,
            member_alpha: crate::display::DEFAULT_ALPHA,
            plate_alpha: crate::display::DEFAULT_ALPHA,
            solid_alpha: crate::display::DEFAULT_ALPHA,
            group_alphas: crate::display::GroupAlphas::new(),
            plate_show: true,
            plate_contour: None,
            plate_free_edges: false,
            solid_show: true,
            solid_contour: None,
            solid_free_faces: false,
            result_kind: "case".into(),
            result_id: 0,
        }
    }
}

impl SavedView {
    pub fn sanitized(mut self) -> Self {
        if !self.camera.is_valid() {
            self.camera = Camera3D::default().state();
        }
        if !self.deformation_scale.is_finite() || self.deformation_scale < 0.0 {
            self.deformation_scale = 100.0;
        }
        if !self.diagram_scale.is_finite() || self.diagram_scale <= 0.0 {
            self.diagram_scale = 1.0;
        }
        self.shrink_coeff = crate::display::sanitized_shrink(self.shrink_coeff);
        self.member_alpha = crate::display::sanitized_alpha(self.member_alpha);
        self.plate_alpha = crate::display::sanitized_alpha(self.plate_alpha);
        self.solid_alpha = crate::display::sanitized_alpha(self.solid_alpha);
        self.group_alphas = crate::display::sanitized_group_alphas(&self.group_alphas);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// V1a: a layout saved before Shrink existed loads with shrink
    /// off at the GUI-default coefficient (serde default), and a
    /// saved shrink state round-trips; out-of-range coefficients
    /// are sanitised on load.
    #[test]
    fn saved_view_shrink_defaults_and_round_trips() {
        let old: SavedView = serde_json::from_str("{}").unwrap();
        assert!(!old.shrink);
        assert_eq!(old.shrink_coeff, crate::display::DEFAULT_SHRINK);
        let mut v = SavedView {
            shrink: true,
            shrink_coeff: 0.7,
            ..Default::default()
        };
        let back: SavedView = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert!(back.shrink && back.shrink_coeff == 0.7);
        v.shrink_coeff = 0.05;
        assert_eq!(
            v.sanitized().shrink_coeff,
            crate::display::SHRINK_RANGE.0,
            "hand-edited coefficient clamped to the GUI range"
        );
    }

    /// V1b: a layout saved before Transparency existed loads fully
    /// opaque (serde default), saved alphas round-trip, and
    /// out-of-range alphas are sanitised on load.
    #[test]
    fn saved_view_alpha_defaults_and_round_trips() {
        let old: SavedView = serde_json::from_str("{}").unwrap();
        assert_eq!(
            (old.member_alpha, old.plate_alpha, old.solid_alpha),
            (1.0, 1.0, 1.0)
        );
        let v = SavedView {
            member_alpha: 0.4,
            plate_alpha: 0.5,
            solid_alpha: 0.6,
            ..Default::default()
        };
        let back: SavedView = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(
            (back.member_alpha, back.plate_alpha, back.solid_alpha),
            (0.4, 0.5, 0.6)
        );
        let bad = SavedView {
            plate_alpha: 0.0,
            solid_alpha: 3.0,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(bad.plate_alpha, crate::display::ALPHA_RANGE.0);
        assert_eq!(bad.solid_alpha, 1.0);
    }

    /// V2a: a layout saved before per-group alpha existed loads
    /// with an empty map, a saved map round-trips, an empty map is
    /// omitted from the JSON, and hand-edited entries are sanitised
    /// (clamped / dropped) on load.
    #[test]
    fn saved_view_group_alphas_default_round_trip_and_sanitise() {
        let old: SavedView = serde_json::from_str("{}").unwrap();
        assert!(old.group_alphas.is_empty());
        let plain = serde_json::to_string(&SavedView::default()).unwrap();
        assert!(
            !plain.contains("group_alphas"),
            "empty map omitted: {plain}"
        );
        let mut v = SavedView::default();
        v.group_alphas.insert("Tower".into(), 0.35);
        v.group_alphas.insert("Podium".into(), 0.6);
        let back: SavedView = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(back.group_alphas, v.group_alphas);
        let mut bad = SavedView::default();
        bad.group_alphas.insert("A".into(), 0.0);
        bad.group_alphas.insert("B".into(), 1.0);
        bad.group_alphas.insert("C".into(), f64::NAN);
        let clean = bad.sanitized();
        assert_eq!(clean.group_alphas.len(), 1);
        assert_eq!(clean.group_alphas["A"], crate::display::ALPHA_RANGE.0);
    }

    /// P3b: `floating_views` validation — a well-formed list
    /// round-trips (size clamped), structural damage (tree-leaf
    /// collision, duplicate / out-of-range index, two actives,
    /// non-finite geometry) rejects the whole set so the caller
    /// can refuse it with a hint instead of guessing.
    #[test]
    fn saved_floating_views_validation() {
        let tree = SplitNode::Leaf(0);
        let good = vec![SavedFloatingView {
            view_idx: 1,
            position: Some([120.0, 90.0]),
            size: [100.0, 700.0],
            active: true,
        }];
        let back: Vec<SavedFloatingView> =
            serde_json::from_str(&serde_json::to_string(&good).unwrap()).unwrap();
        let clean = sanitized_floating_views(back, &tree, 2).expect("valid");
        assert_eq!(clean[0].size, [320.0, 700.0], "size clamped to host min");
        assert!(clean[0].active);
        let entry = |view_idx: usize| SavedFloatingView {
            view_idx,
            ..Default::default()
        };
        // Tree-leaf collision / duplicate / out of range.
        assert!(sanitized_floating_views(vec![entry(0)], &tree, 2).is_none());
        assert!(sanitized_floating_views(vec![entry(1), entry(1)], &tree, 3).is_none());
        assert!(sanitized_floating_views(vec![entry(5)], &tree, 2).is_none());
        // Two actives.
        let mut a = entry(1);
        a.active = true;
        let mut b = entry(2);
        b.active = true;
        assert!(sanitized_floating_views(vec![a, b], &tree, 3).is_none());
        // Non-finite / implausible geometry.
        let mut bad = entry(1);
        bad.position = Some([f32::INFINITY, 0.0]);
        assert!(sanitized_floating_views(vec![bad], &tree, 2).is_none());
        let mut bad = entry(1);
        bad.size = [f32::NAN, 600.0];
        assert!(sanitized_floating_views(vec![bad], &tree, 2).is_none());
        // Empty list is valid (old settings without the key).
        assert_eq!(sanitized_floating_views(vec![], &tree, 1), Some(vec![]));
    }
}
