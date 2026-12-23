//! Single-field geometry-triple input (U2, yan 2026-12-22): node
//! coordinates and other same-unit triples are typed as one
//! `x, y, z` field — never split xyz boxes.  Separators include the
//! Chinese comma; errors show inline in red under the field and the
//! typed text is kept.  Engineering components with mixed units
//! (load / stiffness six-components) stay split elsewhere.

use apus::i18n::tr;
use structural_model::modeling::parse_vec3_input;

use super::theme;

/// Format a triple for display in the single field.
pub fn fmt_vec3(v: [f64; 3]) -> String {
    let f = |x: f64| {
        if x == x.trunc() && x.abs() < 1e15 {
            format!("{}", x as i64)
        } else {
            let s = format!("{x:.6}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
    };
    format!("{}, {}, {}", f(v[0]), f(v[1]), f(v[2]))
}

/// One `x, y, z` text field bound to `value`.  The text is kept in
/// egui temp data keyed by `id_salt` while editing; Enter or losing
/// focus parses it (inline red error on failure, value unchanged).
/// When not focused the field mirrors `value` (pick buttons, resets
/// and external edits show up immediately).  Returns true when the
/// value changed by typing.
pub fn vec3_field(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut [f64; 3],
) -> bool {
    vec3_field_scaled(ui, id_salt, value, 1.0)
}

/// [`vec3_field`] in display units: the field shows `value * factor`
/// and typed values are divided back (SI storage unchanged).
pub fn vec3_field_scaled(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut [f64; 3],
    factor: f64,
) -> bool {
    let shown = [value[0] * factor, value[1] * factor, value[2] * factor];
    let id = ui.make_persistent_id(id_salt);
    let mut state: (String, Option<String>) = ui
        .ctx()
        .data(|d| d.get_temp(id))
        .unwrap_or_else(|| (fmt_vec3(shown), None));
    let focused = ui.ctx().memory(|m| m.focused() == Some(id));
    if !focused && state.1.is_none() {
        state.0 = fmt_vec3(shown);
    }
    let mut changed = false;
    let resp = ui.add(
        egui::TextEdit::singleline(&mut state.0)
            .id(id)
            .hint_text("x, y, z")
            .desired_width(170.0),
    );
    let commit =
        resp.lost_focus() || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
    if commit {
        match parse_vec3_input(&state.0) {
            Ok(v) => {
                let v = [v[0] / factor, v[1] / factor, v[2] / factor];
                if v != *value {
                    *value = v;
                    changed = true;
                }
                state = (
                    fmt_vec3([value[0] * factor, value[1] * factor, value[2] * factor]),
                    None,
                );
            }
            Err(e) => state.1 = Some(e),
        }
    }
    if let Some(e) = &state.1 {
        ui.colored_label(
            ui.visuals().error_fg_color,
            theme::small(format!("{}: {e}", tr("Invalid coordinate"))),
        );
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    changed
}
