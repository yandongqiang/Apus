//! CSa CS/PS data dialogs (locked scope 2026-12-28): Composite
//! Section for Construction Stage (definition shape frozen —
//! **not applied by the solver yet, CSb**, stated in the dialog),
//! Time Loads for Construction Stage (age offsets), Boundary
//! Change Assignment to Load Cases/Analyses (sets + assignment
//! table; non-core types named not-yet-effective) and External
//! Type Loadcase for Pretension (per-case marker).
//!
//! Input lives in `LoadsData::cs_ps`; Apply validates the whole
//! block (dangling stage/group/case references refused by name)
//! and commits as one undo step.  Coefficients are GUI-editable
//! with code defaults and Reset; provenance is stated inline.
//! Civil NX native fields unverified — partial.

use crate::ViewportApp;
use crate::ui::dock::DockableWindow;
use crate::ui::theme;
use apus::app_state::AppMessage;
use apus::cs_ps::{
    ANALYSIS_KINDS, BoundaryChangeActivation, BoundaryChangeAssignment, BoundaryChangeSet,
    BoundaryChangeTarget, BoundaryChangeType, CompositeSectionDef, CsPsData,
    ExternalPretensionCase, TimeLoadEntry, WetConcreteBearer,
};
use apus::i18n::trs;
use apus::trf;

/// Commands of this round (ribbon + palette only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CsPsTool {
    Composite,
    TimeLoads,
    BoundaryChange,
    ExternalType,
}

impl CsPsTool {
    pub const ALL: [CsPsTool; 4] = [
        CsPsTool::Composite,
        CsPsTool::TimeLoads,
        CsPsTool::BoundaryChange,
        CsPsTool::ExternalType,
    ];

    pub const fn label_en(self) -> &'static str {
        match self {
            CsPsTool::Composite => "Composite Section for Construction Stage",
            CsPsTool::TimeLoads => "Time Loads for Construction Stage",
            CsPsTool::BoundaryChange => "Boundary Change Assignment to Load Cases/Analyses",
            CsPsTool::ExternalType => "External Type Loadcase for Pretension",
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
            CsPsTool::Composite => "load.composite_section_cs",
            CsPsTool::TimeLoads => "load.time_loads_cs",
            CsPsTool::BoundaryChange => "analysis.boundary_change_assignment",
            CsPsTool::ExternalType => "load.external_type_pretension",
        }
    }
}

/// Dialog state (session only; the draft applies as one undo).
#[derive(Default)]
pub struct CsPsState {
    pub open: Option<CsPsTool>,
    pub draft: CsPsData,
    pub message: Option<String>,
    pub error: Option<String>,
}

impl ViewportApp {
    pub(crate) fn open_csps_tool(&mut self, tool: CsPsTool) {
        let Some(model) = self.project.model.as_ref() else {
            self.messages
                .push(AppMessage::error(trf!("No model loaded", "未加载模型")));
            return;
        };
        self.csps_state.draft = model.loads().cs_ps.clone();
        self.csps_state.open = Some(tool);
        self.csps_state.error = None;
        self.csps_state.message = None;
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

/// Optional-id combo: `(none)` plus `id — name` rows.
fn opt_id_combo(
    ui: &mut egui::Ui,
    id_salt: (&str, usize),
    value: &mut Option<u32>,
    options: &[(u32, String)],
) {
    let text = match value {
        Some(id) => options
            .iter()
            .find(|(o, _)| o == id)
            .map(|(_, n)| format!("#{id} {n}"))
            .unwrap_or_else(|| format!("#{id}")),
        None => trf!("(none)", "（无）"),
    };
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(text)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, trf!("(none)", "（无）"));
            for (id, name) in options {
                ui.selectable_value(value, Some(*id), format!("#{id} {name}"));
            }
        });
}

fn composite_ui(app: &mut ViewportApp, ui: &mut egui::Ui, model: &apus::edit_model::EditModel) {
    theme::warning_row(
        ui,
        &trf!(
            "Definitions are recorded only — the solver does NOT apply composite-section action yet (CSb). Results do not include it. The data shape (member, two material/section parts, effective stage, wet-concrete bearer) is frozen in the project format.",
            "定义仅记录——求解器尚未应用组合截面作用（CSb），结果不含组合截面。数据形态（构件、两部分材料/截面、生效阶段、湿混凝土承担方）已冻结进项目格式。"
        ),
    );
    partial_note(
        ui,
        "Wet-concrete self weight defaults to the steel part alone (switchable per definition). Wet-concrete factor: user coefficient, default 1.0. Partial: Civil NX native fields unverified.",
        "湿混凝土自重默认由钢梁部分单独承担（逐定义可切换）。湿混凝土系数：用户系数，默认 1.0。Partial：Civil NX 原生字段未核实。",
    );
    let materials: Vec<(u32, String)> = model
        .materials()
        .iter()
        .map(|m| (m.id.0, m.name.clone()))
        .collect();
    let sections: Vec<(u32, String)> = model
        .sections()
        .iter()
        .map(|s| (s.id.0, s.name.clone()))
        .collect();
    let stage_names: Vec<String> = model
        .construction()
        .stages
        .iter()
        .map(|s| s.name.clone())
        .collect();
    let selected: Vec<u32> = app.selected.members().iter().map(|m| m.0).collect();
    let draft = &mut app.csps_state.draft;
    let mut remove: Option<usize> = None;
    for (i, c) in draft.composite_sections.iter_mut().enumerate() {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Name", "名称"));
            ui.text_edit_singleline(&mut c.name);
            ui.label(trf!("Element", "单元"));
            let mut id = c.member as i64;
            ui.add(egui::DragValue::new(&mut id).range(0..=1_000_000));
            c.member = id.max(0) as u32;
            if ui.button(trf!("Remove", "删除")).clicked() {
                remove = Some(i);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Part 1 (steel) material", "部分 1（钢）材料"));
            opt_id_combo(ui, ("csps_p1m", i), &mut c.part1_material, &materials);
            ui.label(trf!("section", "截面"));
            opt_id_combo(ui, ("csps_p1s", i), &mut c.part1_section, &sections);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Part 2 (concrete) material", "部分 2（混凝土）材料"));
            opt_id_combo(ui, ("csps_p2m", i), &mut c.part2_material, &materials);
            ui.label(trf!("section", "截面"));
            opt_id_combo(ui, ("csps_p2s", i), &mut c.part2_section, &sections);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Effective stage", "生效阶段"));
            let text = if c.effective_stage.is_empty() {
                trf!("(not assigned)", "（未指定）")
            } else {
                c.effective_stage.clone()
            };
            egui::ComboBox::from_id_salt(("csps_stage", i))
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut c.effective_stage,
                        String::new(),
                        trf!("(not assigned)", "（未指定）"),
                    );
                    for s in &stage_names {
                        ui.selectable_value(&mut c.effective_stage, s.clone(), s);
                    }
                });
            if stage_names.is_empty() {
                ui.label(theme::small(trf!(
                    "no construction stages defined yet",
                    "尚未定义施工阶段"
                )));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Wet-concrete bearer", "湿混凝土承担方"));
            for b in WetConcreteBearer::ALL {
                ui.radio_value(&mut c.wet_concrete_bearer, b, trs(b.label()));
            }
            ui.label(trf!("factor", "系数"));
            ui.add(
                egui::DragValue::new(&mut c.wet_concrete_factor)
                    .range(0.0..=10.0)
                    .speed(0.01)
                    .fixed_decimals(4),
            );
            if ui.button(trf!("Reset", "重置")).clicked() {
                c.wet_concrete_factor = 1.0;
            }
        });
    }
    if let Some(i) = remove {
        draft.composite_sections.remove(i);
    }
    ui.separator();
    if ui
        .button(trf!(
            "Add definition (selected elements, else first)",
            "添加定义（选中单元，否则第一个）"
        ))
        .clicked()
    {
        let members: Vec<u32> = if selected.is_empty() {
            model
                .members()
                .first()
                .map(|m| vec![m.id.0])
                .unwrap_or_default()
        } else {
            selected
        };
        for m in members {
            if draft.composite_of(m).is_none() {
                draft.composite_sections.push(CompositeSectionDef {
                    name: format!("Composite {m}"),
                    member: m,
                    effective_stage: stage_names.first().cloned().unwrap_or_default(),
                    ..Default::default()
                });
            }
        }
    }
}

fn time_loads_ui(app: &mut ViewportApp, ui: &mut egui::Ui, model: &apus::edit_model::EditModel) {
    partial_note(
        ui,
        "Named age-offset entries: a structure group's members take a one-off age_offset_days when the named stage activates it, which must come after the members' activation stage (same stage is refused by name on Apply). The offset enters creep / shrinkage / modulus through the age clock; stage durations stay the single source of elapsed time (no double counting). Overlapping entries and overlap with a creep-coefficient-override group are refused (one creep path per member). Age offset: user erection/curing record, default 0. Partial: native Time Loads semantics unverified.",
        "具名龄期偏置条目：结构组成员在指定阶段激活时获得一次性 age_offset_days，该阶段须在成员激活阶段之后（同阶段在应用时具名拒绝）。偏置经龄期时钟进入徐变/收缩/弹模；阶段时长为流逝时间的单一数据源（不双计）。条目重叠、与徐变系数覆盖组重叠均拒绝（每构件一条徐变路径）。龄期偏置：用户架设/养护记录，默认 0。Partial：原生 Time Loads 语义未核实。",
    );
    let group_names: Vec<String> = model
        .construction()
        .structure_groups
        .iter()
        .map(|g| g.name.clone())
        .collect();
    let stage_names: Vec<String> = model
        .construction()
        .stages
        .iter()
        .map(|s| s.name.clone())
        .collect();
    let draft = &mut app.csps_state.draft;
    let mut remove: Option<usize> = None;
    for (i, t) in draft.time_loads.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Name", "名称"));
            ui.text_edit_singleline(&mut t.name);
            ui.label(trf!("Structure group", "结构组"));
            egui::ComboBox::from_id_salt(("csps_tl_group", i))
                .selected_text(if t.group.is_empty() {
                    trf!("(no group)", "（无组）")
                } else {
                    t.group.clone()
                })
                .show_ui(ui, |ui| {
                    for name in &group_names {
                        ui.selectable_value(&mut t.group, name.clone(), name);
                    }
                });
            ui.label(trf!("Activating stage", "激活阶段"));
            egui::ComboBox::from_id_salt(("csps_tl_stage", i))
                .selected_text(if t.stage.is_empty() {
                    trf!("(no stage)", "（无阶段）")
                } else {
                    t.stage.clone()
                })
                .show_ui(ui, |ui| {
                    for name in &stage_names {
                        ui.selectable_value(&mut t.stage, name.clone(), name);
                    }
                });
            ui.label(trf!("Age offset (days)", "龄期偏置（天）"));
            ui.add(
                egui::DragValue::new(&mut t.age_offset_days)
                    .range(0.0..=36500.0)
                    .speed(0.5)
                    .fixed_decimals(2),
            );
            if ui.button(trf!("Reset", "重置")).clicked() {
                t.age_offset_days = 0.0;
            }
            if ui.button(trf!("Remove", "删除")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        draft.time_loads.remove(i);
    }
    if group_names.is_empty() || stage_names.is_empty() {
        ui.label(theme::small(trf!(
            "define structure groups and construction stages first (Define Construction Stage)",
            "请先定义结构组与施工阶段（定义施工阶段）"
        )));
    }
    if ui.button(trf!("Add time load", "添加时间荷载")).clicked()
        && let Some(g) = group_names
            .iter()
            .find(|g| !draft.time_loads.iter().any(|t| &t.group == *g))
    {
        let mut n = draft.time_loads.len() + 1;
        while draft.time_loads.iter().any(|t| t.name == format!("TL{n}")) {
            n += 1;
        }
        draft.time_loads.push(TimeLoadEntry {
            name: format!("TL{n}"),
            group: g.clone(),
            // Last stage by default: the activating stage must
            // follow the members' activation stage.
            stage: stage_names.last().cloned().unwrap_or_default(),
            age_offset_days: 0.0,
        });
    }
}

fn boundary_change_ui(
    app: &mut ViewportApp,
    ui: &mut egui::Ui,
    model: &apus::edit_model::EditModel,
) {
    partial_note(
        ui,
        "A change set names boundary groups plus the boundary types checked to participate (the one place types are selected; no type checked = nothing switches, named on analysis); assignments apply sets to load cases / analyses (several enabled sets per target union; eigen / response-spectrum / moving-load hooks applied, other analysis assignments stored with a named warning; PostCS final-stage baseline applies). Core types switch in CSa; stiffness-reduction / release / offset types close in CSb and the remaining types are not in CSa — checked non-core types are named on Apply, never silently ignored. Stiffness-reduction factor: user coefficient, default 1.0 (no reduction). Partial: the Civil NX 16-type list is unverified; this is the Apus boundary-class mapping.",
        "变更集指定边界组与勾选参与切换的边界类型（类型勾选的唯一位置；未勾选任何类型=不切换，分析时具名提示）；指派表将变更集用于工况/分析（同一目标多个启用变更集取并集；特征值/反应谱/移动荷载钩子已接通，其余分析指派存储并具名警告；PostCS 最终阶段基线适用）。核心类型在 CSa 切换；刚度折减/释放/偏置类在 CSb 收口，其余类型不在 CSa——勾选的非核心类型在应用时具名提示，绝不静默忽略。刚度折减系数：用户系数，默认 1.0（不折减）。Partial：Civil NX 16 类清单未核实，此为 Apus 边界类映射。",
    );
    let group_names: Vec<String> = model
        .construction()
        .boundary_groups
        .iter()
        .map(|g| g.name.clone())
        .collect();
    let cases: Vec<(u32, String)> = model
        .load_cases()
        .iter()
        .map(|c| (c.id.0, c.name.clone()))
        .collect();
    let draft = &mut app.csps_state.draft;
    let mut remove_set: Option<usize> = None;
    for (i, s) in draft.boundary_changes.iter_mut().enumerate() {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("Set name", "变更集名称"));
            ui.text_edit_singleline(&mut s.name);
            if ui.button(trf!("Remove set", "删除变更集")).clicked() {
                remove_set = Some(i);
            }
        });
        ui.label(trf!("Boundary groups", "边界组"));
        if group_names.is_empty() {
            ui.label(theme::small(trf!(
                "no boundary groups defined yet (Define Construction Stage)",
                "尚未定义边界组（定义施工阶段）"
            )));
        }
        ui.horizontal_wrapped(|ui| {
            for g in &group_names {
                let mut on = s.boundary_groups.contains(g);
                if ui.checkbox(&mut on, g).changed() {
                    if on {
                        s.boundary_groups.push(g.clone());
                    } else {
                        s.boundary_groups.retain(|x| x != g);
                    }
                }
            }
        });
        ui.label(trf!("Boundary types (16)", "边界类型（16 类）"));
        for t in BoundaryChangeType::ALL {
            let mut on = s.types.contains(&t);
            let suffix = match t.activation() {
                BoundaryChangeActivation::CoreCsa => trf!(" — CSa core", " — CSa 核心"),
                BoundaryChangeActivation::DeferredCsb => {
                    trf!(
                        " — closes in CSb, does not switch in CSa",
                        " — CSb 收口，CSa 不切换"
                    )
                }
                BoundaryChangeActivation::NotInCsa => {
                    trf!(" — not in CSa, does not switch", " — 不在 CSa，不切换")
                }
            };
            if ui
                .checkbox(&mut on, format!("{}{suffix}", trs(t.label())))
                .changed()
            {
                if on {
                    s.types.push(t);
                } else {
                    s.types.retain(|x| *x != t);
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!(
                "Stiffness-reduction factor (0, 1]",
                "刚度折减系数 (0, 1]"
            ));
            ui.add(
                egui::DragValue::new(&mut s.stiffness_reduction_factor)
                    .range(0.01..=1.0)
                    .speed(0.01)
                    .fixed_decimals(4),
            );
            if ui.button(trf!("Reset", "重置")).clicked() {
                s.stiffness_reduction_factor = 1.0;
            }
        });
    }
    if let Some(i) = remove_set {
        let name = draft.boundary_changes[i].name.clone();
        draft.boundary_changes.remove(i);
        draft.boundary_assignments.retain(|a| a.set != name);
    }
    if ui.button(trf!("Add change set", "添加变更集")).clicked() {
        let mut n = draft.boundary_changes.len() + 1;
        while draft
            .boundary_changes
            .iter()
            .any(|s| s.name == format!("BC{n}"))
        {
            n += 1;
        }
        draft.boundary_changes.push(BoundaryChangeSet {
            name: format!("BC{n}"),
            boundary_groups: group_names.first().cloned().into_iter().collect(),
            types: vec![BoundaryChangeType::Support],
            stiffness_reduction_factor: 1.0,
        });
    }

    ui.separator();
    ui.strong(trf!("Assignments", "指派表"));
    let set_names: Vec<String> = draft
        .boundary_changes
        .iter()
        .map(|s| s.name.clone())
        .collect();
    let mut remove_assign: Option<usize> = None;
    for (i, a) in draft.boundary_assignments.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut a.enabled, trf!("Enabled", "启用"));
            egui::ComboBox::from_id_salt(("csps_assign_set", i))
                .selected_text(a.set.clone())
                .show_ui(ui, |ui| {
                    for name in &set_names {
                        ui.selectable_value(&mut a.set, name.clone(), name);
                    }
                });
            let mut by_analysis = matches!(a.target, BoundaryChangeTarget::Analysis(_));
            if ui
                .checkbox(&mut by_analysis, trf!("Analysis", "分析"))
                .changed()
            {
                a.target = if by_analysis {
                    BoundaryChangeTarget::Analysis(ANALYSIS_KINDS[0].0.to_string())
                } else {
                    BoundaryChangeTarget::LoadCase(cases.first().map(|c| c.0).unwrap_or(0))
                };
            }
            match &mut a.target {
                BoundaryChangeTarget::LoadCase(case) => {
                    let text = cases
                        .iter()
                        .find(|(id, _)| id == case)
                        .map(|(_, n)| format!("#{case} {n}"))
                        .unwrap_or_else(|| format!("#{case}"));
                    egui::ComboBox::from_id_salt(("csps_assign_case", i))
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            for (id, name) in &cases {
                                ui.selectable_value(case, *id, format!("#{id} {name}"));
                            }
                        });
                }
                BoundaryChangeTarget::Analysis(kind) => {
                    let text = apus::cs_ps::analysis_kind_label(kind)
                        .map(|l| trs(l).to_string())
                        .unwrap_or_else(|| kind.clone());
                    egui::ComboBox::from_id_salt(("csps_assign_kind", i))
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            for (code, label) in ANALYSIS_KINDS {
                                ui.selectable_value(
                                    kind,
                                    code.to_string(),
                                    trs(*label).to_string(),
                                );
                            }
                        });
                }
            }
            if ui.button(trf!("Remove", "删除")).clicked() {
                remove_assign = Some(i);
            }
        });
    }
    if let Some(i) = remove_assign {
        draft.boundary_assignments.remove(i);
    }
    if ui.button(trf!("Add assignment", "添加指派")).clicked()
        && let Some(set) = set_names.first()
    {
        draft.boundary_assignments.push(BoundaryChangeAssignment {
            set: set.clone(),
            target: BoundaryChangeTarget::LoadCase(cases.first().map(|c| c.0).unwrap_or(0)),
            enabled: true,
        });
    }
}

fn external_type_ui(app: &mut ViewportApp, ui: &mut egui::Ui, model: &apus::edit_model::EditModel) {
    partial_note(
        ui,
        "Marks a pretension load case as External Type: applied as an external force pair, not redistributed through stiffness. Not combinable with P-Delta / buckling / Gap-Hook (refused by name at analysis; current NX manual — older manuals allowed P-Delta). Single-field switch, no numeric fields. Partial: Civil NX native fields unverified.",
        "将预张力工况标为体外型（External）：按外力对施加、不进刚度重分布。与 P-Delta/屈曲/Gap-Hook 不可同用（分析时具名报错；按新版 NX 手册——旧版手册写 P-Delta 可同用）。单字段开关，无数值字段。Partial：Civil NX 原生字段未核实。",
    );
    let cases: Vec<(u32, String)> = model
        .load_cases()
        .iter()
        .map(|c| (c.id.0, c.name.clone()))
        .collect();
    let draft = &mut app.csps_state.draft;
    for (id, name) in &cases {
        let mut on = draft.is_external_case(*id);
        if ui
            .checkbox(
                &mut on,
                trf!(
                    "#{} {} — external_pretension",
                    "#{} {} — external_pretension（体外型）",
                    id,
                    name
                ),
            )
            .changed()
        {
            draft.external_cases.retain(|e| e.case != *id);
            if on {
                draft.external_cases.push(ExternalPretensionCase {
                    case: *id,
                    external_pretension: true,
                });
            }
        }
    }
    if cases.is_empty() {
        ui.label(theme::small(trf!("no load cases", "无荷载工况")));
    }
}

fn definition_ui(app: &mut ViewportApp, ui: &mut egui::Ui, tool: CsPsTool) {
    let Some(model) = app.project.model.clone() else {
        return;
    };
    match tool {
        CsPsTool::Composite => composite_ui(app, ui, &model),
        CsPsTool::TimeLoads => time_loads_ui(app, ui, &model),
        CsPsTool::BoundaryChange => boundary_change_ui(app, ui, &model),
        CsPsTool::ExternalType => external_type_ui(app, ui, &model),
    }
    ui.separator();
    if ui.button(trf!("Apply", "应用")).clicked() {
        let draft = app.csps_state.draft.clone();
        let mut m = model.clone();
        match m.edit_loads(|l| l.cs_ps = draft.clone()) {
            Err(e) => app.csps_state.error = Some(e.message()),
            Ok(()) => {
                let warnings = m.validate_cs_ps(m.loads()).unwrap_or_default();
                if app.commit_edit(m, trf!("CS/PS Data", "施工阶段/预应力数据")) {
                    let mut msg = trf!(
                        "Applied (one undo step). Re-run the analysis.",
                        "已应用（一步撤销）。请重新运行分析。"
                    );
                    for w in &warnings {
                        msg.push('\n');
                        msg.push_str(w);
                    }
                    app.csps_state.message = Some(msg);
                    app.csps_state.error = None;
                }
            }
        }
    }
}

pub(crate) fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(tool) = app.csps_state.open else {
        return;
    };
    let mut open = true;
    let id = egui::Id::unique(("csps_tool", tool.slug()));
    let title = tool.label();
    egui::Window::new(title.clone())
        .id(id)
        .dockable(ctx, id, &title)
        .default_width(680.0)
        .open(&mut open)
        .show_scrolled(ctx, |ui| {
            if let Some(e) = app.csps_state.error.clone() {
                theme::warning_row(ui, &e);
            }
            if let Some(m) = app.csps_state.message.clone() {
                ui.label(theme::small(m));
            }
            definition_ui(app, ui, tool);
        });
    if !open {
        app.csps_state.open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csps_tool_slugs_unique() {
        let mut slugs: Vec<&str> = CsPsTool::ALL.iter().map(|t| t.slug()).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), CsPsTool::ALL.len());
    }
}
