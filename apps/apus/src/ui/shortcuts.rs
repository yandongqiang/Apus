//! Shortcut binding table (GUI round G3, item ⑦): the single registry
//! of keyboard / mouse bindings that used to be scattered across
//! `actions::handle_shortcuts`, `viewport.rs`, snapview, results_view,
//! the palette and the hand-written viewport help line.
//!
//! The table is descriptive (the handlers stay where they are), but it
//! is now the source for:
//! * the viewport bottom help line (EN + ZH, generated — no longer a
//!   hand-written constant that drifts from the handlers);
//! * a conflict test (same keys twice in one scope);
//! * a cross-check against `Command::shortcut()` metadata;
//! * a consistency test against manual chapter 9 (`docs/09-快捷键.md`),
//!   which must list every binding's keys.
//!
//! Scopes keep context-dependent keys apart: Enter confirms a dialog
//! footer primary button, executes the palette row, and closes a
//! polygon — three scopes, no conflict.  Enter-confirm (G3 closure of
//! the G2 footer decision) fires only from the footer primary button
//! with no text-edit focus; see `theme::footer_button`.

/// Where a binding applies.
#[allow(dead_code)] // read by the registry tests
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// Whole window (no text-edit focus).
    Global,
    /// Viewport canvas.
    Viewport,
    /// Polygon selection in progress.
    Polygon,
    /// Command palette open.
    Palette,
    /// Dialog with a footer (primary button).
    Dialog,
    /// Construction-stage slider over the viewport.
    Stage,
    /// Direct modeling in progress (MODELING M1).
    Modeling,
}

/// One binding.
#[allow(dead_code)] // scope/command_id read by the registry tests
#[derive(Debug, Clone, Copy)]
pub struct Binding {
    /// Key / gesture display, e.g. `"Shift+F"`, `"L-drag"`.
    pub keys: &'static str,
    pub scope: Scope,
    /// Action, English.
    pub action_en: &'static str,
    /// Action, Simplified Chinese.
    pub action_zh: &'static str,
    /// `Command::id()` when this binding runs a registry command
    /// (cross-checked against `Command::shortcut()`).
    pub command_id: Option<&'static str>,
}

const fn b(
    keys: &'static str,
    scope: Scope,
    action_en: &'static str,
    action_zh: &'static str,
) -> Binding {
    Binding {
        keys,
        scope,
        action_en,
        action_zh,
        command_id: None,
    }
}

const fn bc(
    keys: &'static str,
    scope: Scope,
    action_en: &'static str,
    action_zh: &'static str,
    command_id: &'static str,
) -> Binding {
    Binding {
        keys,
        scope,
        action_en,
        action_zh,
        command_id: Some(command_id),
    }
}

/// Every binding, grouped by scope (U1: the viewport help line is
/// gone; this table now feeds the manual ch.9 consistency test).  Handlers: global keys in
/// `actions::handle_shortcuts` + `main.rs` (screenshot / palette),
/// viewport gestures in `viewport.rs` (`drag_action` / `click_select`),
/// F9 in snapview, stage arrows in results_view, palette keys in
/// `palette.rs`, dialog Enter/Esc in `theme` footer components.
#[allow(dead_code)] // manual/test source since U1
pub const BINDINGS: &[Binding] = &[
    // ── Global ──
    bc("Ctrl+Z", Scope::Global, "undo", "撤销", "edit.undo"),
    bc("Ctrl+Y", Scope::Global, "redo", "重做", "edit.redo"),
    bc("Ctrl+Shift+Z", Scope::Global, "redo", "重做", "edit.redo"),
    bc(
        "Ctrl+A",
        Scope::Global,
        "select all visible",
        "全选可见",
        "selection.all",
    ),
    bc(
        "Del",
        Scope::Global,
        "delete selection",
        "删除选择",
        "edit.delete",
    ),
    bc(
        "Ctrl+M",
        Scope::Global,
        "toggle bottom dock",
        "开关底部面板",
        "panel.bottom",
    ),
    bc(
        "Ctrl+I",
        Scope::Global,
        "toggle inspector",
        "开关检查器",
        "panel.right",
    ),
    bc(
        "Ctrl+Shift+S",
        Scope::Global,
        "BMP screenshot",
        "BMP 截图",
        "tools.screenshot",
    ),
    bc(
        "Ctrl+K",
        Scope::Global,
        "command palette",
        "命令面板",
        "tools.palette",
    ),
    bc(
        "Ctrl+Shift+P",
        Scope::Global,
        "command palette (alias)",
        "命令面板（别名）",
        "tools.palette",
    ),
    bc(
        "M",
        Scope::Global,
        "modeling / selection mode",
        "建模/选择模式切换",
        "modeling.mode",
    ),
    bc(
        "N",
        Scope::Global,
        "draw node",
        "绘制节点",
        "modeling.draw_node",
    ),
    bc(
        "B",
        Scope::Global,
        "draw beam",
        "绘制梁",
        "modeling.draw_beam",
    ),
    bc(
        "P",
        Scope::Global,
        "draw plate",
        "绘制板",
        "modeling.draw_plate",
    ),
    bc(
        "Ctrl+D",
        Scope::Global,
        "linear array",
        "线性阵列",
        "node_element.linear_array",
    ),
    bc(
        "Shift+M",
        Scope::Global,
        "mirror selection",
        "镜像选择集",
        "node_element.mirror_selection",
    ),
    bc(
        "F9",
        Scope::Global,
        "toggle snap",
        "开关捕捉",
        "snap.toggle",
    ),
    // ── Viewport gestures + keys (help line) ──
    b("L-click", Scope::Viewport, "select", "选择"),
    b(
        "L-drag",
        Scope::Viewport,
        "box select (right-to-left: crossing)",
        "框选（右向左：交叉）",
    ),
    b("Shift/Ctrl+L-click", Scope::Viewport, "add", "加选"),
    b("Ctrl+Shift+L-click", Scope::Viewport, "remove", "减选"),
    b("M-drag", Scope::Viewport, "pan", "平移"),
    b("Shift+M-drag", Scope::Viewport, "orbit", "旋转"),
    b("R-drag", Scope::Viewport, "pan", "平移"),
    b("Wheel", Scope::Viewport, "zoom", "缩放"),
    bc(
        "Z",
        Scope::Viewport,
        "zoom window",
        "窗口缩放",
        "view.zoom_window",
    ),
    bc(
        "Shift+Z",
        Scope::Viewport,
        "previous view",
        "上一视图",
        "view.previous",
    ),
    bc("R", Scope::Viewport, "reset", "重置视图", "view.reset"),
    bc("F", Scope::Viewport, "fit", "全图", "view.fit"),
    bc(
        "Shift+F",
        Scope::Viewport,
        "zoom to selection",
        "缩放至选择集",
        "view.zoom_selection",
    ),
    b("1-7", Scope::Viewport, "views", "标准视图"),
    b("R-click", Scope::Viewport, "menu", "菜单"),
    bc(
        "Esc",
        Scope::Viewport,
        "clear selection",
        "清除选择",
        "edit.clear_selection",
    ),
    // Standard-view number keys (command metadata cross-check; the
    // help line shows them compactly as 1-7 above).
    bc(
        "1",
        Scope::Viewport,
        "iso view",
        "轴测视图",
        "view.standard.iso",
    ),
    bc(
        "2",
        Scope::Viewport,
        "front view",
        "前视图",
        "view.standard.front",
    ),
    bc(
        "3",
        Scope::Viewport,
        "top view",
        "顶视图",
        "view.standard.top",
    ),
    bc(
        "4",
        Scope::Viewport,
        "right view",
        "右视图",
        "view.standard.right",
    ),
    bc(
        "5",
        Scope::Viewport,
        "back view",
        "后视图",
        "view.standard.back",
    ),
    bc(
        "6",
        Scope::Viewport,
        "left view",
        "左视图",
        "view.standard.left",
    ),
    bc(
        "7",
        Scope::Viewport,
        "bottom view",
        "底视图",
        "view.standard.bottom",
    ),
    // ── Polygon select ──
    b("L-click", Scope::Polygon, "add vertex", "添加顶点"),
    b("Enter", Scope::Polygon, "close polygon", "闭合多边形"),
    b("Backspace", Scope::Polygon, "undo vertex", "撤销顶点"),
    b("Esc", Scope::Polygon, "cancel", "取消"),
    // ── Direct modeling (M1) ──
    b("L-click", Scope::Modeling, "place point", "放置点"),
    b(
        "R-click",
        Scope::Modeling,
        "finish chain / close plate",
        "结束链/闭合板",
    ),
    b(
        "Enter",
        Scope::Modeling,
        "finish chain / close plate",
        "结束链/闭合板",
    ),
    b("Backspace", Scope::Modeling, "undo vertex", "撤销顶点"),
    b(
        "Esc",
        Scope::Modeling,
        "cancel, then selection mode",
        "取消，再按回选择模式",
    ),
    // ── Command palette ──
    b("Enter", Scope::Palette, "execute", "执行"),
    b("Esc", Scope::Palette, "close", "关闭"),
    b("\u{2191}/\u{2193}", Scope::Palette, "move", "移动选择"),
    b("Tab", Scope::Palette, "move", "移动选择"),
    // ── Dialog footer ──
    b(
        "Enter",
        Scope::Dialog,
        "confirm primary button (no text-edit focus)",
        "确认主按钮（无文本编辑焦点时）",
    ),
    b("Esc", Scope::Dialog, "close dialog", "关闭对话框"),
    // ── Stage slider ──
    bc(
        "\u{2190}",
        Scope::Stage,
        "previous stage step",
        "上一施工阶段步",
        "results.stage_prev",
    ),
    bc(
        "\u{2192}",
        Scope::Stage,
        "next stage step",
        "下一施工阶段步",
        "results.stage_next",
    ),
];

/// Help line while a polygon selection is being drawn.
pub fn polygon_help_line() -> String {
    if apus::i18n::is_zh() {
        "多边形选择：左键添加顶点 | 点击首顶点/双击/Enter/右键闭合 | \
         Backspace 撤销顶点 | Shift/Ctrl 加选 | Ctrl+Shift 减选 | Esc 取消"
            .into()
    } else {
        "Polygon select: L-click: add vertex | click first vertex / double-click / Enter / \
         R-click: close | Backspace: undo vertex | Shift/Ctrl: add | Ctrl+Shift: remove | \
         Esc: cancel"
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::commands::Command;
    use std::collections::HashSet;

    /// No two bindings share keys within one scope (context-dependent
    /// reuse across scopes — Enter, Esc — is intentional).
    #[test]
    fn no_conflicts_within_a_scope() {
        let mut seen: HashSet<(Scope, &str)> = HashSet::new();
        for x in BINDINGS {
            assert!(
                seen.insert((x.scope, x.keys)),
                "conflict: {:?} {}",
                x.scope,
                x.keys
            );
        }
    }

    /// Every command with shortcut metadata is registered here with
    /// the same keys, and every registered command id exists with
    /// matching metadata (Ctrl+Shift+Z redo alias and Ctrl+Shift+P
    /// palette alias have no metadata entry of their own).
    #[test]
    fn command_shortcut_metadata_cross_check() {
        for cmd in Command::ALL {
            if let Some(keys) = cmd.shortcut() {
                let id = cmd.id();
                assert!(
                    BINDINGS
                        .iter()
                        .any(|x| x.command_id == Some(id.as_str()) && x.keys == keys),
                    "{id} shortcut {keys} missing from binding table"
                );
            }
        }
        for x in BINDINGS {
            if let Some(id) = x.command_id {
                let cmd = Command::by_id(id).unwrap_or_else(|| panic!("unknown command {id}"));
                if x.keys == "Ctrl+Shift+Z" || x.keys == "Ctrl+Shift+P" {
                    continue; // aliases; metadata shows Ctrl+Y / Ctrl+K
                }
                assert_eq!(cmd.shortcut(), Some(x.keys), "{id}");
            }
        }
    }

    /// Manual chapter 9 lists every binding's keys (consistency test;
    /// the manual table is generated from this registry by hand and
    /// this test keeps it from drifting).
    #[test]
    fn manual_chapter_9_lists_every_binding() {
        let manual = include_str!("../../../../docs/09-快捷键.md");
        for x in BINDINGS {
            // The help-line compact forms are listed expanded in the
            // manual table; check the canonical key token.
            let token = match x.keys {
                "Shift/Ctrl+L-click" | "Ctrl+Shift+L-click" => "L-click",
                "1-7" => "1",
                other => other,
            };
            assert!(
                manual.contains(token),
                "manual ch.9 missing {} ({:?})",
                x.keys,
                x.scope
            );
        }
        assert!(manual.contains("348"), "manual command count updated");
    }
}
