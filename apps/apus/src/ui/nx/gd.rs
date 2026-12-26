//! GD group damping (post-V2 scope check, 2026-12-26): the two
//! Civil NX *Group Damping* entries (element mass & stiffness
//! proportional / strain-energy proportional) and *Modal Damping
//! Ratio based on Group Damping*.
//!
//! Mutual exclusion (yan-locked): enabling group damping replaces
//! the uniform modal ζ / Rayleigh settings in response spectrum,
//! modal / direct / nonlinear time history and harmonic response —
//! never superposed.  Values are GUI-editable with defaults +
//! Reset; partials labelled in the dialog.

use crate::ViewportApp;
use crate::ui::dock::DockableWindow;
use crate::ui::theme;
use apus::app_state::AppMessage;
use apus::dynamics::{GroupDampingData, GroupDampingEntry, GroupDampingKind};
use apus::i18n::trs;
use apus::trf;

/// Commands of this round (ribbon + palette only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GdTool {
    MassStiffness,
    StrainEnergy,
    ModalRatio,
}

impl GdTool {
    pub const ALL: [GdTool; 3] = [
        GdTool::MassStiffness,
        GdTool::StrainEnergy,
        GdTool::ModalRatio,
    ];

    pub const fn label_en(self) -> &'static str {
        match self {
            GdTool::MassStiffness => "Group Damping : Element Mass & Stiffness Proportional",
            GdTool::StrainEnergy => "Group Damping : Strain Energy Proportional",
            GdTool::ModalRatio => "Modal Damping Ratio based on Group Damping",
        }
    }

    pub fn label(self) -> String {
        trs(self.label_en()).to_string()
    }

    pub const fn category(self) -> crate::ui::commands::CommandCategory {
        use crate::ui::commands::CommandCategory as C;
        match self {
            GdTool::ModalRatio => C::View,
            _ => C::Edit,
        }
    }

    pub const fn stage(self) -> super::registry::WorkflowStage {
        use super::registry::WorkflowStage as W;
        match self {
            GdTool::ModalRatio => W::Results,
            _ => W::Modeling,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            GdTool::MassStiffness => "property.group_damping_mass_stiffness",
            GdTool::StrainEnergy => "property.group_damping_strain_energy",
            GdTool::ModalRatio => "results.modal_damping_ratio_group",
        }
    }
}

/// Dialog state (session only; the draft is applied to the model
/// with one undo step).
pub struct GdState {
    pub open: Option<GdTool>,
    pub draft: GroupDampingData,
    pub message: Option<String>,
    pub error: Option<String>,
}

impl Default for GdState {
    fn default() -> Self {
        Self {
            open: None,
            draft: GroupDampingData::default(),
            message: None,
            error: None,
        }
    }
}

impl ViewportApp {
    pub(crate) fn open_gd_tool(&mut self, tool: GdTool) {
        let Some(model) = self.project.model.as_ref() else {
            self.messages
                .push(AppMessage::error(trf!("No model loaded", "未加载模型")));
            return;
        };
        let mut draft = model.analysis_control().group_damping.clone();
        // The two definition entries preset the formulation; the
        // modal-ratio entry keeps the stored kind.
        match tool {
            GdTool::MassStiffness => draft.kind = GroupDampingKind::MassStiffness,
            GdTool::StrainEnergy => draft.kind = GroupDampingKind::StrainEnergy,
            GdTool::ModalRatio => {}
        }
        // Draft an entry for every structure group without one, so
        // values can be set without a separate add step.
        for g in &model.loads().stage.structure_groups {
            if !draft.entries.iter().any(|e| e.group == g.name) {
                draft.entries.push(GroupDampingEntry {
                    group: g.name.clone(),
                    ..Default::default()
                });
            }
        }
        self.gd.draft = draft;
        self.gd.open = Some(tool);
        self.gd.error = None;
        self.gd.message = None;
    }
}

fn partial_note(ui: &mut egui::Ui, en: &str, zh: &str) {
    ui.horizontal(|ui| {
        theme::partial_badge(ui);
        ui.label(theme::small(
            if apus::i18n::is_zh() { zh } else { en }.to_string(),
        ));
    });
}

fn num(ui: &mut egui::Ui, v: &mut f64, range: std::ops::RangeInclusive<f64>, decimals: usize) {
    ui.add(
        egui::DragValue::new(v)
            .range(range)
            .speed(0.001)
            .fixed_decimals(decimals),
    );
}

fn definition_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Per-structure-group damping. When enabled it REPLACES the uniform modal ζ / Rayleigh settings in response spectrum, time history (modal per-mode; direct/nonlinear equivalent Rayleigh pair anchored at ζ1/ζ2, partial) and harmonic response — mutual exclusion, never superposed. Ungrouped members and plate/solid/spring/nodal-mass shares take the base values. Partial: Civil NX native fields unverified; member strain energy from nodal mode shape + end forces (releases/eccentricity approximated), member mass lumped half-and-half; spectrum ordinates unchanged (no damping correction).",
        "逐结构组阻尼。启用后在反应谱、时程（振型叠加逐振型；直接/非线性用等效 Rayleigh 对锚定 ζ1/ζ2，partial）与谐响应中替代统一模态 ζ / Rayleigh 设置——互斥，绝不叠加。未分组单元与板/实体/弹簧/节点质量份额取基础值。Partial：Civil NX 原生字段未核实；单元应变能由节点振型+端内力估算（释放/偏心近似），单元质量两端均分；反应谱谱值不变（无阻尼修正）。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let groups: Vec<(String, usize)> = model
        .loads()
        .stage
        .structure_groups
        .iter()
        .map(|g| (g.name.clone(), g.ids.len()))
        .collect();
    if groups.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No structure groups defined — define them first (Structure Group), then set group damping.",
                "未定义结构组——请先定义结构组，再设置组阻尼。"
            ),
        );
    }
    let draft = &mut app.gd.draft;
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(
            &mut draft.enabled,
            trf!(
                "Enable group damping (replaces uniform ζ / Rayleigh)",
                "启用组阻尼（替代统一 ζ / Rayleigh）"
            ),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Formulation", "公式"));
        for kind in GroupDampingKind::ALL {
            ui.radio_value(&mut draft.kind, kind, trs(kind.label()));
        }
    });
    // Base values.
    ui.horizontal_wrapped(|ui| {
        ui.strong(trf!("Base (ungrouped shares)", "基础值（未分组份额）"));
        match draft.kind {
            GroupDampingKind::StrainEnergy => {
                ui.label("ζ");
                num(ui, &mut draft.base_zeta, 0.0..=0.999, 4);
                if ui.button(trf!("Reset", "重置")).clicked() {
                    draft.base_zeta = 0.05;
                }
            }
            GroupDampingKind::MassStiffness => {
                ui.label("α (1/s)");
                num(ui, &mut draft.base_alpha, 0.0..=100.0, 4);
                ui.label("β (s)");
                num(ui, &mut draft.base_beta, 0.0..=1.0, 6);
                if ui.button(trf!("Reset", "重置")).clicked() {
                    draft.base_alpha = 0.0;
                    draft.base_beta = 0.0;
                }
            }
        }
    });
    ui.separator();
    let mut remove: Option<usize> = None;
    for (i, e) in draft.entries.iter_mut().enumerate() {
        let count = groups.iter().find(|(n, _)| n == &e.group).map(|(_, c)| *c);
        ui.horizontal_wrapped(|ui| {
            match count {
                Some(c) => {
                    ui.strong(format!("{} ({})", e.group, c));
                }
                None => {
                    ui.strong(format!("{} ⚠", e.group));
                    ui.label(theme::small(trf!(
                        "structure group does not exist",
                        "结构组不存在"
                    )));
                }
            }
            match draft.kind {
                GroupDampingKind::StrainEnergy => {
                    ui.label("ζ");
                    num(ui, &mut e.zeta, 0.0..=0.999, 4);
                    if ui.button(trf!("Reset", "重置")).clicked() {
                        e.zeta = 0.05;
                    }
                }
                GroupDampingKind::MassStiffness => {
                    ui.label("α (1/s)");
                    num(ui, &mut e.alpha, 0.0..=100.0, 4);
                    ui.label("β (s)");
                    num(ui, &mut e.beta, 0.0..=1.0, 6);
                    if ui.button(trf!("Reset", "重置")).clicked() {
                        e.alpha = 0.0;
                        e.beta = 0.0;
                    }
                }
            }
            if ui.button(trf!("Remove", "删除")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        draft.entries.remove(i);
    }
    // Add entries for groups not listed (e.g. after Remove).
    let missing: Vec<String> = groups
        .iter()
        .map(|(n, _)| n.clone())
        .filter(|n| !draft.entries.iter().any(|e| &e.group == n))
        .collect();
    for name in missing {
        if ui.button(trf!("Add group {}", "添加组 {}", name)).clicked() {
            draft.entries.push(GroupDampingEntry {
                group: name,
                ..Default::default()
            });
        }
    }
    ui.separator();
    if ui.button(trf!("Apply", "应用")).clicked() {
        let draft = app.gd.draft.clone();
        match draft.validate() {
            Err(e) => app.gd.error = Some(e),
            Ok(()) => {
                let unknown: Vec<&str> = draft
                    .entries
                    .iter()
                    .map(|e| e.group.as_str())
                    .filter(|g| !groups.iter().any(|(n, _)| n == g))
                    .collect();
                if draft.enabled && !unknown.is_empty() {
                    app.gd.error = Some(trf!(
                        "Structure group(s) do not exist: {} — remove those entries or define the groups.",
                        "结构组不存在：{}——请删除这些条目或先定义组。",
                        unknown.join(", ")
                    ));
                } else if let Some(model) = app.project.model.clone() {
                    let mut m = model;
                    let r = m.edit_loads(|l| l.analysis.group_damping = draft.clone());
                    match r {
                        Ok(()) => {
                            if app.commit_edit(m, trf!("Group Damping", "组阻尼")) {
                                app.gd.message = Some(trf!(
                                    "Applied (one undo step). Re-run the analysis; modal ratios appear under Modal Damping Ratio based on Group Damping.",
                                    "已应用（一步撤销）。重新运行分析；振型阻尼比见“基于组阻尼的振型阻尼比”。"
                                ));
                                app.gd.error = None;
                            }
                        }
                        Err(e) => app.gd.error = Some(e.message()),
                    }
                }
            }
        }
    }
}

fn modal_ratio_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Per-mode damping ratios computed from the group damping definition at the last modal analysis. Partial: same approximations as the definition dialog; stale results are hidden.",
        "上次模态分析时由组阻尼定义计算的逐振型阻尼比。Partial：近似口径同定义对话框；过期结果隐藏。",
    );
    let gd_enabled = app
        .project
        .model
        .as_ref()
        .map(|m| m.analysis_control().group_damping.enabled)
        .unwrap_or(false);
    if !gd_enabled {
        theme::warning_row(
            ui,
            &trf!(
                "Group damping is disabled — enable it in Group Damping (Properties ▸ Damping), then re-run.",
                "组阻尼未启用——请在组阻尼（属性 ▸ 阻尼）中启用后重新运行。"
            ),
        );
    }
    let data = app
        .project
        .analysis
        .as_ref()
        .filter(|_| app.project.has_results())
        .and_then(|a| {
            a.dynamics.modal.as_ref().map(|m| {
                (
                    m.clone(),
                    a.dynamics.modal_damping.clone(),
                    a.dynamics.group_damping_warnings.clone(),
                )
            })
        });
    let Some((modal, zeta, warnings)) = data else {
        theme::warning_row(
            ui,
            &trf!(
                "No current modal result — run Eigenvalue Analysis first.",
                "无当前模态结果——请先运行特征值分析。"
            ),
        );
        return;
    };
    if zeta.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "The last modal run had group damping disabled — enable it and re-run to compute modal ratios.",
                "上次模态运行时组阻尼未启用——启用后重新运行计算振型阻尼比。"
            ),
        );
        return;
    }
    for w in &warnings {
        theme::warning_row(ui, w);
    }
    let header: Vec<String> = [
        trf!("Mode", "振型"),
        trf!("Period (s)", "周期 (s)"),
        trf!("Frequency (Hz)", "频率 (Hz)"),
        "ζ".to_string(),
        "ζ (%)".to_string(),
    ]
    .into_iter()
    .collect();
    let rows: Vec<Vec<String>> = (0..modal.omega.len())
        .map(|i| {
            let z = zeta.get(i).copied().unwrap_or(0.0);
            vec![
                (i + 1).to_string(),
                format!("{:.4}", modal.period.get(i).copied().unwrap_or(0.0)),
                format!("{:.4}", modal.frequency.get(i).copied().unwrap_or(0.0)),
                format!("{z:.5}"),
                format!("{:.3}", z * 100.0),
            ]
        })
        .collect();
    egui::Grid::new("gd_modal_ratio")
        .striped(true)
        .num_columns(header.len())
        .show(ui, |ui| {
            for h in &header {
                ui.strong(h);
            }
            ui.end_row();
            for row in &rows {
                for c in row {
                    ui.label(c);
                }
                ui.end_row();
            }
        });
    let mut csv = String::from("mode,period_s,frequency_hz,zeta,zeta_percent\n");
    for (i, row) in rows.iter().enumerate() {
        csv.push_str(&format!("{},{}\n", i + 1, row[1..].join(",")));
    }
    if ui.button(trf!("Copy CSV", "复制 CSV")).clicked() {
        ui.ctx().copy_text(csv);
    }
}

pub(crate) fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(tool) = app.gd.open else {
        return;
    };
    let mut open = true;
    let id = egui::Id::unique(("gd_tool", tool.slug()));
    let title = tool.label();
    egui::Window::new(title.clone())
        .id(id)
        .dockable(ctx, id, &title)
        .default_width(640.0)
        .open(&mut open)
        .show_scrolled(ctx, |ui| {
            if let Some(e) = app.gd.error.clone() {
                theme::warning_row(ui, &e);
            }
            if let Some(m) = app.gd.message.clone() {
                ui.label(theme::small(m));
            }
            match tool {
                GdTool::ModalRatio => modal_ratio_ui(app, ui),
                _ => definition_ui(app, ui),
            }
        });
    if !open {
        app.gd.open = None;
    }
}

/// Screenshot hook (debug builds): `NX_GD_DEMO=1` loads the portal
/// frame with COL/BEAM structure groups, strain-energy group
/// damping enabled (COL ζ=0.02, BEAM ζ=0.10), runs the modal
/// analysis and opens the modal-ratio table.
#[cfg(debug_assertions)]
pub(crate) fn apply_demo(app: &mut ViewportApp) {
    if std::env::var("NX_GD_DEMO").as_deref() != Ok("1") {
        return;
    }
    let mut m = apus::model::build_portal_edit();
    let ids: Vec<u32> = m.members().iter().map(|x| x.id.0).collect();
    let _ = m.edit_loads(|l| {
        l.stage.structure_groups = vec![
            apus::stage::NamedGroup {
                name: "COL".into(),
                ids: vec![ids[0], ids[2]],
            },
            apus::stage::NamedGroup {
                name: "BEAM".into(),
                ids: vec![ids[1]],
            },
        ];
        l.analysis.eigen = Some(apus::dynamics::EigenControl {
            n_modes: 3,
            max_iterations: 300,
            tolerance: 1e-8,
            method: Default::default(),
            shift: None,
        });
        l.analysis.group_damping = GroupDampingData {
            enabled: true,
            kind: GroupDampingKind::StrainEnergy,
            entries: vec![
                GroupDampingEntry {
                    group: "COL".into(),
                    zeta: 0.02,
                    ..Default::default()
                },
                GroupDampingEntry {
                    group: "BEAM".into(),
                    zeta: 0.10,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
    });
    app.project.load_model("GD group damping demo".into(), m);
    app.history.clear();
    app.rebuild_scene();
    app.run_solve();
    app.open_gd_tool(GdTool::ModalRatio);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gd_tool_slugs_unique() {
        let mut slugs: Vec<&str> = GdTool::ALL.iter().map(|t| t.slug()).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), GdTool::ALL.len());
    }
}
