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
    BucklingParticipation, ElementInitialForce, GeometricInitialForce, InitialForceData,
    InitialForceMode, LoadContributionData, LoadContributionEntry, PDeltaCoupling, constant_fill,
};
use apus::trf;

/// Commands of this round (ribbon + palette only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IfTool {
    Geometric,
    ControlData,
    Element,
    EquilibriumNodal,
    ElementCs,
    LoadContribution,
}

impl IfTool {
    pub const ALL: [IfTool; 6] = [
        IfTool::Geometric,
        IfTool::ControlData,
        IfTool::Element,
        IfTool::EquilibriumNodal,
        IfTool::ElementCs,
        IfTool::LoadContribution,
    ];

    pub const fn label_en(self) -> &'static str {
        match self {
            IfTool::Geometric => "Initial Forces for Geometric Stiffness",
            IfTool::ControlData => "Initial Forces Control Data",
            IfTool::Element => "Initial Element Forces",
            IfTool::EquilibriumNodal => "Equilibrium Element Nodal Forces",
            IfTool::ElementCs => "Initial Element Forces (CS)",
            IfTool::LoadContribution => "Load Contribution for Non Linear Load Case",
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
            IfTool::Element => "load.initial_element_forces",
            IfTool::EquilibriumNodal => "load.equilibrium_element_nodal_forces",
            IfTool::ElementCs => "load.initial_element_forces_cs",
            IfTool::LoadContribution => "design.load_contribution_nonlinear",
        }
    }
}

/// Dialog state (session only; the draft is applied to the model
/// with one undo step).
pub struct IfState {
    pub open: Option<IfTool>,
    pub draft: InitialForceData,
    pub draft_lc: LoadContributionData,
    /// f0 rows as one comma-separated field each (12 values).
    pub element_text: Vec<String>,
    /// N/My/Mz constant-fill values (kN / kN*m in the dialog).
    pub fill: [f64; 3],
    pub message: Option<String>,
    pub error: Option<String>,
}

impl Default for IfState {
    fn default() -> Self {
        Self {
            open: None,
            draft: InitialForceData::default(),
            draft_lc: LoadContributionData::default(),
            element_text: Vec::new(),
            fill: [0.0; 3],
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
        self.if_state.draft_lc = model.loads().load_contribution.clone();
        self.if_state.element_text = self
            .if_state
            .draft
            .element
            .iter()
            .map(|e| {
                e.f.iter()
                    .map(|v| format!("{v:.6e}"))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect();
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

fn definition_ui(app: &mut ViewportApp, ui: &mut egui::Ui, tool: IfTool) {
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

    let IfState {
        draft,
        draft_lc,
        element_text,
        fill,
        ..
    } = &mut app.if_state;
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
                "Equilibrium (eigenstress) mode: f = k*u + f0 with RHS -A^T f0; deformation releases/redistributes f0. The baseline is counted exactly once in cases/combinations/design. The geometric table is frozen and does not take effect; it is preserved, not deleted. Partial: Civil NX native semantics unverified.",
                "平衡（本征应力）模式：f = k*u + f0，右端项 -A^T f0；变形会释放/重分布 f0。基准在工况/组合/设计中只计一次。几何刚度表冻结、不生效；数据保留，不删除。Partial：Civil NX 原生语义未核实。"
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

    if matches!(tool, IfTool::Geometric | IfTool::ControlData) {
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
    }
    if matches!(tool, IfTool::Element | IfTool::ElementCs) {
        ui.separator();
        ui.strong(trf!(
            "Initial element forces f0 (local, N / N*m)",
            "初始单元内力 f0（局部系，N / N·m）"
        ));
        ui.label(theme::small(trf!(
            "f0 is the eigenstress end force without member loads (deduct member-load fixed-end forces from extracted results first). Unbalanced f0 is rejected; pin-released ends cannot carry f0. Empty stage = global baseline (counted once); a stage name applies it in that construction stage under the Initial source (Summation (CS) and design include it by default; fill the force at application time, not the final force). Design forces include the baseline. Partial: Civil NX native semantics unverified; plate/solid initial stress and hinge/fibre coupling are not included.",
            "f0 是无构件荷载时的本征端力（从结果提取时须先扣除构件荷载固端力）。不平衡 f0 会被拒绝；铰释放端不能承受 f0。阶段名为空 = 全局基准（只计一次）；填写阶段名则在该施工阶段以 Initial 来源施加（Summation (CS) 与设计默认包含；填施加时内力，不要填最终内力）。设计内力含基准。Partial：Civil NX 原生语义未核实；板/实体初始应力与铰/纤维耦合未包含。"
        )));
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!(
                "Constant fill N / My / Mz (kN, kN*m, tension +)",
                "常值填充 N / My / Mz（kN、kN·m，拉 +）"
            ));
            for v in fill.iter_mut() {
                ui.add(egui::DragValue::new(v).speed(10.0).fixed_decimals(3));
            }
            if ui.button(trf!("Reset", "重置")).clicked() {
                *fill = [0.0; 3];
            }
        });
        let frozen = draft.mode != InitialForceMode::Equilibrium;
        if frozen {
            theme::warning_row(
                ui,
                &trf!(
                    "Element table is frozen (non-current mode) and does not take effect; switch the mode to Equilibrium to activate it.",
                    "单元内力表处于冻结状态（非当前模式）、不生效；切换到平衡模式后生效。"
                ),
            );
        }
        ui.add_enabled_ui(!frozen, |ui| {
            let mut remove: Option<usize> = None;
            for i in 0..draft.element.len() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(trf!("Element", "单元"));
                    let mut id = draft.element[i].member as i64;
                    ui.add(egui::DragValue::new(&mut id).range(0..=1_000_000));
                    draft.element[i].member = id.max(0) as u32;
                    ui.label(trf!("Stage (empty = baseline)", "阶段（空 = 基准）"));
                    let mut stage = draft.element[i].stage.clone().unwrap_or_default();
                    ui.add(egui::TextEdit::singleline(&mut stage).desired_width(90.0));
                    draft.element[i].stage = if stage.trim().is_empty() {
                        None
                    } else {
                        Some(stage.trim().to_string())
                    };
                    if ui.button(trf!("Fill N/My/Mz", "填充 N/My/Mz")).clicked() {
                        let f = constant_fill(fill[0] * 1000.0, fill[1] * 1000.0, fill[2] * 1000.0);
                        draft.element[i].f = f;
                        if let Some(t) = element_text.get_mut(i) {
                            *t = f
                                .iter()
                                .map(|v| format!("{v:.6e}"))
                                .collect::<Vec<_>>()
                                .join(",");
                        }
                    }
                    if ui.button(trf!("Remove", "删除")).clicked() {
                        remove = Some(i);
                    }
                });
                if let Some(t) = element_text.get_mut(i) {
                    ui.add(
                        egui::TextEdit::singleline(t)
                            .desired_width(f32::INFINITY)
                            .hint_text("fxi,fyi,fzi,mxi,myi,mzi,fxj,fyj,fzj,mxj,myj,mzj"),
                    );
                }
            }
            if let Some(i) = remove {
                draft.element.remove(i);
                if i < element_text.len() {
                    element_text.remove(i);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(trf!("Add entry", "添加条目")).clicked() {
                    let next = member_ids
                        .iter()
                        .find(|id| !draft.element.iter().any(|e| e.member == **id))
                        .copied()
                        .unwrap_or(0);
                    draft.element.push(ElementInitialForce {
                        member: next,
                        f: constant_fill(fill[0] * 1000.0, fill[1] * 1000.0, fill[2] * 1000.0),
                        stage: None,
                    });
                    let f = draft.element.last().unwrap().f;
                    element_text.push(
                        f.iter()
                            .map(|v| format!("{v:.6e}"))
                            .collect::<Vec<_>>()
                            .join(","),
                    );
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
                        if !draft.element.iter().any(|e| e.member == *id) {
                            let f =
                                constant_fill(fill[0] * 1000.0, fill[1] * 1000.0, fill[2] * 1000.0);
                            draft.element.push(ElementInitialForce {
                                member: *id,
                                f,
                                stage: None,
                            });
                            element_text.push(
                                f.iter()
                                    .map(|v| format!("{v:.6e}"))
                                    .collect::<Vec<_>>()
                                    .join(","),
                            );
                        }
                    }
                }
                if !draft.element.is_empty() && ui.button(trf!("Clear table", "清空表")).clicked()
                {
                    draft.element.clear();
                    element_text.clear();
                }
            });
        });
    }
    if tool == IfTool::EquilibriumNodal {
        ui.separator();
        ui.strong(trf!(
            "Equilibrium element nodal forces (-A^T f0, global, read-only)",
            "平衡单元节点力（-A^T f0，全局系，只读）"
        ));
        ui.label(theme::small(trf!(
            "Read-only export of the baseline equivalent nodal forces; they are NOT applied as nodal loads. Converting them to nodal loads changes the semantics to a maintained preload (u = 0 state held by external forces) — only do this explicitly. Full table with CSV: Table window > Equilibrium Element Nodal Forces Table. Partial.",
            "基准等效节点力的只读导出；不会自动作为节点荷载施加。转为节点荷载会把语义变为维持型预载（靠外力维持 u = 0 状态）——只能显式操作。完整表格与 CSV：表格窗口 > 平衡单元节点力表。Partial。"
        )));
        match model.equilibrium_nodal_rows() {
            Ok(rows) => {
                for (mem, node, f) in rows.iter().take(50) {
                    ui.label(theme::small(format!(
                        "E{mem} N{node}: [{:.4e}, {:.4e}, {:.4e}, {:.4e}, {:.4e}, {:.4e}]",
                        f[0], f[1], f[2], f[3], f[4], f[5]
                    )));
                }
                if rows.len() > 50 {
                    ui.label(theme::small(trf!(
                        "... {} rows total",
                        "…共 {} 行",
                        rows.len()
                    )));
                }
                if rows.is_empty() {
                    ui.label(theme::small(trf!(
                        "No baseline entries (equilibrium mode with non-stage entries required).",
                        "无基准条目（需要平衡模式且有无阶段名条目）。"
                    )));
                }
            }
            Err(e) => theme::warning_row(ui, &e),
        }
    }
    if tool == IfTool::LoadContribution {
        ui.separator();
        ui.strong(trf!(
            "Load contribution factors (entry-level partial)",
            "荷载贡献系数（入口级 partial）"
        ));
        theme::warning_row(
            ui,
            &trf!(
                "Partial: factors are recorded, validated and carried (project file + MGT), but NOT applied to design combinations — Civil NX native semantics are unverified and no algorithm is invented here.",
                "Partial：系数仅记录、校验与携带（项目文件 + MGT），不应用于设计组合——Civil NX 原生语义未核实，此处不发明算法。"
            ),
        );
        let mut remove: Option<usize> = None;
        for (i, e) in draft_lc.entries.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(trf!("Load case", "荷载工况"));
                let mut id = e.case as i64;
                ui.add(egui::DragValue::new(&mut id).range(0..=1_000_000));
                e.case = id.max(0) as u32;
                if let Some(c) = model.load_cases().iter().find(|c| c.id.0 == e.case) {
                    ui.label(theme::small(c.name.clone()));
                }
                ui.label(trf!("Factor", "系数"));
                ui.add(
                    egui::DragValue::new(&mut e.factor)
                        .speed(0.01)
                        .fixed_decimals(4),
                );
                if ui.button(trf!("Reset", "重置")).clicked() {
                    e.factor = 1.0;
                }
                if ui.button(trf!("Remove", "删除")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            draft_lc.entries.remove(i);
        }
        if ui.button(trf!("Add entry", "添加条目")).clicked() {
            let next = model
                .load_cases()
                .iter()
                .map(|c| c.id.0)
                .find(|id| !draft_lc.entries.iter().any(|e| e.case == *id))
                .unwrap_or(0);
            draft_lc.entries.push(LoadContributionEntry {
                case: next,
                factor: 1.0,
            });
        }
    }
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
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(
            &mut draft.equilibrium_modal_stiffening,
            trf!(
                "Equilibrium baseline modal / RS stress stiffening (default on)",
                "平衡基准模态/反应谱应力刚化（默认开）"
            ),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!(
            "Balance force tolerance (relative)",
            "平衡力容差（相对）"
        ));
        ui.add(
            egui::DragValue::new(&mut draft.balance_force_tol)
                .range(0.0..=0.1)
                .speed(1e-7)
                .fixed_decimals(8),
        );
        if ui.button(trf!("Reset", "重置")).clicked() {
            draft.balance_force_tol = 1e-6;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(trf!(
            "Balance moment tolerance (relative)",
            "平衡力矩容差（相对）"
        ));
        ui.add(
            egui::DragValue::new(&mut draft.balance_moment_tol)
                .range(0.0..=0.1)
                .speed(1e-7)
                .fixed_decimals(8),
        );
        if ui.button(trf!("Reset", "重置")).clicked() {
            draft.balance_moment_tol = 1e-6;
        }
    });

    ui.separator();
    if ui.button(trf!("Apply", "应用")).clicked() {
        // Parse the f0 single-field rows first.
        let mut draft = app.if_state.draft.clone();
        let mut parse_err: Option<String> = None;
        for (i, e) in draft.element.iter_mut().enumerate() {
            if let Some(t) = app.if_state.element_text.get(i) {
                let vals: Vec<&str> = t.split(',').map(|v| v.trim()).collect();
                if vals.len() != 12 {
                    parse_err = Some(trf!(
                        "element {} f0 needs 12 comma-separated values, got {}",
                        "单元 {} 的 f0 需要 12 个逗号分隔值，现有 {} 个",
                        e.member,
                        vals.len()
                    ));
                    break;
                }
                for (k, v) in vals.iter().enumerate() {
                    match v.parse::<f64>() {
                        Ok(x) if x.is_finite() => e.f[k] = x,
                        _ => {
                            parse_err = Some(trf!(
                                "element {} f0 component {} is not a finite number: {}",
                                "单元 {} 的 f0 分量 {} 不是有限数：{}",
                                e.member,
                                k,
                                v
                            ));
                            break;
                        }
                    }
                }
                if parse_err.is_some() {
                    break;
                }
            }
        }
        if let Some(e) = parse_err {
            app.if_state.error = Some(e);
        } else {
            let draft_lc = app.if_state.draft_lc.clone();
            let mut m = model.clone();
            let applied = m.edit_loads(|l| {
                l.initial_forces = draft.clone();
                l.load_contribution = draft_lc.clone();
            });
            match applied {
                Err(e) => app.if_state.error = Some(e.message()),
                Ok(()) => match m.validate_initial_forces(false) {
                    Err(e) => app.if_state.error = Some(e),
                    Ok(warnings) => {
                        if let Err(e) = draft_lc.validate() {
                            app.if_state.error = Some(e);
                        } else if app.commit_edit(m, trf!("Initial Forces", "初始力")) {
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
                },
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
            definition_ui(app, ui, tool);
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
