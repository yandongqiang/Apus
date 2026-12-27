//! IFa geometric-stiffness initial forces (locked scope
//! 2026-12-27): *Initial Forces for Geometric Stiffness* +
//! *Initial Forces Control Data*.
//!
//! `N0` (tension +) enters geometric stiffness only — buckling
//! constant term, P-Δ coupling, optional modal/RS stress
//! stiffening.  It is not a load and is not included in design
//! axial forces / reactions (labelled in the dialog and the
//! design reports).  The equilibrium (eigenstress) mode is IFb;
//! switching mode freezes the non-current table without deleting
//! it.  Civil NX native fields unverified — partial.

use crate::ViewportApp;
use crate::ui::dock::DockableWindow;
use crate::ui::theme;
use apus::app_state::AppMessage;
use apus::i18n::trs;
use apus::initial_forces::{
    BucklingParticipation, GeometricInitialForce, InitialForceData, InitialForceMode,
    PDeltaCoupling,
};
use apus::trf;

/// Commands of this round (ribbon + palette only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IfTool {
    Geometric,
    ControlData,
}

impl IfTool {
    pub const ALL: [IfTool; 2] = [IfTool::Geometric, IfTool::ControlData];

    pub const fn label_en(self) -> &'static str {
        match self {
            IfTool::Geometric => "Initial Forces for Geometric Stiffness",
            IfTool::ControlData => "Initial Forces Control Data",
        }
    }

    pub fn label(self) -> String {
        trs(self.label_en()).to_string()
    }

    pub const fn category(self) -> crate::ui::commands::CommandCategory {
        crate::ui::commands::CommandCategory::Edit
    }

    pub const fn stage(self) -> super::registry::WorkflowStage {
        super::registry::WorkflowStage::Modeling
    }

    pub const fn slug(self) -> &'static str {
        match self {
            IfTool::Geometric => "load.initial_forces_geometric",
            IfTool::ControlData => "load.initial_forces_control_data",
        }
    }
}

/// Dialog state (session only; the draft is applied to the model
/// with one undo step).
pub struct IfState {
    pub open: Option<IfTool>,
    pub draft: InitialForceData,
    pub message: Option<String>,
    pub error: Option<String>,
}

impl Default for IfState {
    fn default() -> Self {
        Self {
            open: None,
            draft: InitialForceData::default(),
            message: None,
            error: None,
        }
    }
}

impl ViewportApp {
    pub(crate) fn open_if_tool(&mut self, tool: IfTool) {
        let Some(model) = self.project.model.as_ref() else {
            self.messages
                .push(AppMessage::error(trf!("No model loaded", "未加载模型")));
            return;
        };
        self.if_state.draft = model.loads().initial_forces.clone();
        self.if_state.open = Some(tool);
        self.if_state.error = None;
        self.if_state.message = None;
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

fn factor(ui: &mut egui::Ui, label: String, v: &mut f64) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(
            egui::DragValue::new(v)
                .range(-100.0..=100.0)
                .speed(0.01)
                .fixed_decimals(4),
        );
        if ui.button(trf!("Reset", "重置")).clicked() {
            *v = 1.0;
        }
    });
}

fn definition_ui(app: &mut ViewportApp, ui: &mut egui::Ui) {
    partial_note(
        ui,
        "Per-member axial initial force N0 (tension +) entering geometric stiffness K_G(N0) only: buckling constant term, P-Delta coupling and optional modal/RS stress stiffening. N0 is NOT a load, does not enter the static right-hand side and is NOT included in design axial forces / reactions — if N0 is a real preload, check design forces separately. Unlisted members take N0 = 0. Plate/solid initial stress is not supported. Initial force is not an initial geometric imperfection. Partial: Civil NX native fields unverified; bending/torsion/shear geometric stiffness and axial variation along the member are not included.",
        "逐构件轴向初始力 N0（拉 +），仅进入几何刚度 K_G(N0)：屈曲常数项、P-Delta 耦合与可选模态/反应谱应力刚化。N0 不是荷载，不进静力右端项，也未计入设计轴力/反力——若 N0 是真实预载，设计内力须另行核对。未列构件按 N0 = 0。板/实体初始应力不支持。初始力不是初始几何缺陷。Partial：Civil NX 原生字段未核实；弯/扭/剪几何刚度与轴力沿构件变化未包含。",
    );
    let Some(model) = app.project.model.clone() else {
        return;
    };
    let member_ids: Vec<u32> = model.members().iter().map(|m| m.id.0).collect();
    let ctl = model.analysis_control();
    let (has_p_delta, has_buckling, has_modal) = (
        ctl.p_delta.is_some(),
        ctl.buckling.is_some(),
        ctl.eigen.is_some() || !ctl.rs_cases.is_empty(),
    );
    let selected: Vec<u32> = app.selected.members().iter().map(|m| m.0).collect();

    let draft = &mut app.if_state.draft;
    // Mode (mutual exclusion; non-current table frozen).
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Mode", "模式"));
        for mode in InitialForceMode::ALL {
            ui.radio_value(&mut draft.mode, mode, trs(mode.label()));
        }
    });
    if draft.mode == InitialForceMode::Equilibrium {
        theme::warning_row(
            ui,
            &trf!(
                "Equilibrium (eigenstress) mode is not implemented yet (IFb, partial). The geometric table below is frozen and does not take effect; it is preserved, not deleted.",
                "平衡（本征应力）模式尚未实现（IFb，partial）。下方几何刚度表处于冻结状态、不生效；数据保留，不删除。"
            ),
        );
    }
    if !draft.element.is_empty() && draft.mode == InitialForceMode::GeometricOnly {
        theme::warning_row(
            ui,
            &trf!(
                "{} element-table entr(ies) are frozen (non-current mode) and do not take effect.",
                "{} 条单元内力表条目处于冻结状态（非当前模式），不生效。",
                draft.element.len()
            ),
        );
    }
    factor(
        ui,
        trf!("Global factor", "全局系数"),
        &mut draft.global_factor,
    );

    ui.separator();
    ui.strong(trf!(
        "Geometric initial forces (N0, tension +)",
        "几何初始力（N0，拉 +）"
    ));
    let cov = draft.coverage(member_ids.len());
    ui.label(theme::small(trf!(
        "Coverage: {}/{} members listed (unlisted take N0 = 0); {} tension, {} compression; max |effective N0| = {:.4e} N at analysis factor 1.",
        "覆盖：已列 {}/{} 个构件（未列按 N0 = 0）；拉 {}、压 {}；分析系数 1 时最大 |实际生效 N0| = {:.4e} N。",
        cov.listed,
        cov.total_members,
        cov.n_tension,
        cov.n_compression,
        cov.max_abs_n0
    )));
    let paths = draft.effective_paths(has_p_delta, has_buckling, has_modal);
    if draft.geometric_active() && paths.is_empty() {
        theme::warning_row(
            ui,
            &trf!(
                "No effective path: no P-Delta coupling, buckling participation or modal stress stiffening is active — results will not include these initial forces. Configure P-Delta / Buckling / Eigenvalue analysis or the control data below.",
                "无生效路径：P-Delta 耦合、屈曲参与、模态应力刚化均未启用——结果不含这些初始力。请配置 P-Delta / 屈曲 / 特征值分析或下方控制数据。"
            ),
        );
    } else if !paths.is_empty() {
        ui.label(theme::small(trf!(
            "Effective in: {}",
            "生效于：{}",
            paths.join(", ")
        )));
    }

    let frozen = draft.mode != InitialForceMode::GeometricOnly;
    ui.add_enabled_ui(!frozen, |ui| {
        let mut remove: Option<usize> = None;
        for (i, g) in draft.geometric.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(trf!("Element", "单元"));
                let mut id = g.member as i64;
                ui.add(egui::DragValue::new(&mut id).range(0..=1_000_000));
                g.member = id.max(0) as u32;
                ui.label(trf!("N0 (N, tension +)", "N0（N，拉 +）"));
                ui.add(
                    egui::DragValue::new(&mut g.n)
                        .speed(1000.0)
                        .fixed_decimals(1),
                );
                ui.label(theme::small(format!("= {:.4e}", g.n * draft.global_factor)));
                if ui.button(trf!("Remove", "删除")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            draft.geometric.remove(i);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(trf!("Add entry", "添加条目")).clicked() {
                let next = member_ids
                    .iter()
                    .find(|id| !draft.geometric.iter().any(|g| g.member == **id))
                    .copied()
                    .unwrap_or(0);
                draft.geometric.push(GeometricInitialForce {
                    member: next,
                    n: 0.0,
                });
            }
            let add_sel = ui.add_enabled(
                !selected.is_empty(),
                egui::Button::new(trf!(
                    "Add selected members ({})",
                    "添加所选构件（{}）",
                    selected.len()
                )),
            );
            if add_sel.clicked() {
                for id in &selected {
                    if !draft.geometric.iter().any(|g| g.member == *id) {
                        draft.geometric.push(GeometricInitialForce {
                            member: *id,
                            n: 0.0,
                        });
                    }
                }
            }
            if !draft.geometric.is_empty() && ui.button(trf!("Clear table", "清空表")).clicked()
            {
                draft.geometric.clear();
            }
        });
    });

    ui.separator();
    ui.strong(trf!("Control data", "控制数据"));
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("P-Delta coupling", "P-Delta 耦合"));
        for c in PDeltaCoupling::ALL {
            ui.radio_value(&mut draft.p_delta_coupling, c, trs(c.label()));
        }
    });
    ui.label(theme::small(trf!(
        "Add: N_total = N0 + N_combination(u) iterated. If N0 was taken from the same dead-load combination result, adding double-counts the dead-load axial force.",
        "叠加：N_total = N0 + N_组合(u) 迭代。若 N0 取自同一恒载组合结果，叠加会双算恒载轴力。"
    )));
    factor(
        ui,
        trf!("P-Delta factor", "P-Delta 系数"),
        &mut draft.p_delta_factor,
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!("Buckling participation", "屈曲参与"));
        for b in BucklingParticipation::ALL {
            ui.radio_value(&mut draft.buckling, b, trs(b.label()));
        }
    });
    factor(
        ui,
        trf!("Buckling factor", "屈曲系数"),
        &mut draft.buckling_factor,
    );
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(
            &mut draft.modal_stress_stiffening,
            trf!(
                "Modal / RS stress stiffening K + K_G(N0) (default off)",
                "模态/反应谱应力刚化 K + K_G(N0)（默认关）"
            ),
        );
    });
    ui.label(theme::small(trf!(
        "Time history and moving load do not follow stress stiffening (linear stiffness, warned on the result).",
        "时程与移动荷载不跟随应力刚化（线性刚度，结果面警告）。"
    )));
    factor(
        ui,
        trf!("Modal factor", "模态系数"),
        &mut draft.modal_factor,
    );

    ui.separator();
    if ui.button(trf!("Apply", "应用")).clicked() {
        let draft = app.if_state.draft.clone();
        let cable = &model.loads().cable;
        let check = draft.validate_against(
            &member_ids,
            |m| cable.element(m).is_some(),
            |m| {
                cable.element(m).is_some_and(|c| c.ernst)
                    || cable
                        .pretensions
                        .iter()
                        .any(|p| p.member == m && p.force != 0.0)
            },
        );
        match check {
            Err(e) => app.if_state.error = Some(e),
            Ok(warnings) => {
                let mut m = model.clone();
                match m.edit_loads(|l| l.initial_forces = draft.clone()) {
                    Ok(()) => {
                        if app.commit_edit(m, trf!("Initial Forces", "初始力")) {
                            let mut msg = trf!(
                                "Applied (one undo step). Re-run the analysis.",
                                "已应用（一步撤销）。请重新运行分析。"
                            );
                            for w in &warnings {
                                msg.push('\n');
                                msg.push_str(w);
                            }
                            app.if_state.message = Some(msg);
                            app.if_state.error = None;
                        }
                    }
                    Err(e) => app.if_state.error = Some(e.message()),
                }
            }
        }
    }
}

pub(crate) fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(tool) = app.if_state.open else {
        return;
    };
    let mut open = true;
    let id = egui::Id::unique(("if_tool", tool.slug()));
    let title = tool.label();
    egui::Window::new(title.clone())
        .id(id)
        .dockable(ctx, id, &title)
        .default_width(680.0)
        .open(&mut open)
        .show_scrolled(ctx, |ui| {
            if let Some(e) = app.if_state.error.clone() {
                theme::warning_row(ui, &e);
            }
            if let Some(m) = app.if_state.message.clone() {
                ui.label(theme::small(m));
            }
            definition_ui(app, ui);
        });
    if !open {
        app.if_state.open = None;
    }
}

/// Screenshot hook (debug builds): `NX_IF_DEMO=1` loads the portal
/// frame with compressive N0 on both columns, P-Delta + buckling +
/// modal stress stiffening configured, runs the analysis and
/// opens the geometric initial-force dialog.
#[cfg(debug_assertions)]
pub(crate) fn apply_demo(app: &mut ViewportApp) {
    if std::env::var("NX_IF_DEMO").as_deref() != Ok("1") {
        return;
    }
    let mut m = apus::model::build_portal_edit();
    let cols: Vec<u32> = vec![m.members()[0].id.0, m.members()[2].id.0];
    let case = m.load_cases()[0].id.0;
    let _ = m.edit_loads(|l| {
        l.initial_forces.geometric = cols
            .iter()
            .map(|&member| GeometricInitialForce { member, n: -1.0e5 })
            .collect();
        l.initial_forces.modal_stress_stiffening = true;
        l.analysis.p_delta = Some(apus::dynamics::PDeltaControl {
            max_iterations: 20,
            tolerance: 1e-10,
            terms: vec![(case, 1.0)],
        });
        l.analysis.eigen = Some(apus::dynamics::EigenControl {
            n_modes: 3,
            ..Default::default()
        });
    });
    app.project.load_model("IF initial forces demo".into(), m);
    app.history.clear();
    app.rebuild_scene();
    app.run_solve();
    app.open_if_tool(IfTool::Geometric);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn if_tool_slugs_unique() {
        let mut slugs: Vec<&str> = IfTool::ALL.iter().map(|t| t.slug()).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), IfTool::ALL.len());
    }
}
