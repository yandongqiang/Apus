//! W1 cheap entries core (post-V2 scope check, 2026-12-26): GUI-free
//! helpers behind the W1 dialogs — construction-stage snapshot
//! (Save Current Stage As), load inventory (Misc. Load Tables),
//! section-manager rows, the AISC-style moment magnifier calculator
//! (entry level, coefficients secondary/partial), pushover step
//! stress rows from the W1 run-time recorded end forces, and
//! inelastic-hinge result rows from the nonlinear output.
//!
//! Honesty rules: the stage snapshot prunes inactive members and
//! inactive boundary-group supports/springs through the existing
//! delete cascade (X3 id registry), keeps every load case /
//! combination (labelled — loads are not pruned by stage), and
//! clears the stage list so the snapshot is a standalone model.
//! Pushover stresses are the same bounding-box extreme-fibre
//! estimate as the Results CSV beam-stress table (partial).

use structural_analysis::PushoverResult;

use crate::edit_model::{EditModel, MemberId, NodeId};
use crate::nonlinear::NonlinearOutput;
use crate::result_view::stage_active_members;
use nx_i18n::trf;

// ── Save Current Stage As ────────────────────────────────────────────

/// Outcome counts of [`stage_snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageSnapshotReport {
    pub members_kept: usize,
    pub members_removed: usize,
    pub supports_removed: usize,
    pub springs_removed: usize,
    /// 0.21 tier-1 (registry 3): named partial-scope warnings of the
    /// snapshot — the saved .apm itself carries no marker field, so
    /// the save completion message must repeat these verbatim.
    pub warnings: Vec<String>,
}

/// Registry 3 warning: what a stage snapshot does NOT bake in.
pub fn stage_snapshot_warning() -> String {
    trf!(
        "stage snapshot (partial): load cases/combinations are kept whole (loads are not pruned by stage), tendon/age state is not baked in, and plates/solids are kept (they have no structure groups) — the saved .apm carries no marker of this; check loads, prestress and plate/solid activation before analysing it as a standalone model",
        "阶段快照（partial）：荷载工况/组合整体保留（不按阶段裁剪荷载），钢束/龄期状态未固化，板/实体保留（无结构组）——保存的 .apm 本身无此标记；作为独立模型分析前请核对荷载、预应力与板/实体激活状态"
    )
}

/// Build a standalone model of construction stage `stage_idx`
/// (0-based, end of stage): members inactive at that stage are
/// deleted through the normal cascade; supports / point+general
/// springs at nodes whose boundary group is inactive are removed.
/// Load cases and combinations are kept whole (partial, labelled
/// in the dialog); the stage list is cleared.
pub fn stage_snapshot(
    model: &EditModel,
    stage_idx: usize,
) -> Result<(EditModel, StageSnapshotReport), String> {
    let cs = &model.loads().stage;
    if stage_idx >= cs.stages.len() {
        return Err(trf!(
            "no construction stage {} ({} defined)",
            "没有施工阶段 {}（共定义 {} 个）",
            stage_idx + 1,
            cs.stages.len()
        ));
    }
    let active = stage_active_members(cs, model, stage_idx);
    // Boundary-group activity at the end of the stage: a group starts
    // inactive, boundaries_on/off toggle cumulatively (same walk as
    // elements).  Nodes in no boundary group are always active.
    let mut group_on: std::collections::HashMap<&str, bool> = cs
        .boundary_groups
        .iter()
        .map(|g| (g.name.as_str(), false))
        .collect();
    for s in cs.stages.iter().take(stage_idx + 1) {
        for g in &s.boundaries_off {
            if let Some(v) = group_on.get_mut(g.as_str()) {
                *v = false;
            }
        }
        for g in &s.boundaries_on {
            if let Some(v) = group_on.get_mut(g.as_str()) {
                *v = true;
            }
        }
    }
    let inactive_nodes: std::collections::HashSet<u32> = cs
        .boundary_groups
        .iter()
        .filter(|g| !group_on.get(g.name.as_str()).copied().unwrap_or(false))
        .flat_map(|g| g.ids.iter().copied())
        .collect();

    let mut out = model.clone();
    let mut report = StageSnapshotReport {
        members_kept: 0,
        members_removed: 0,
        supports_removed: 0,
        springs_removed: 0,
        warnings: vec![stage_snapshot_warning()],
    };
    let remove: Vec<MemberId> = model
        .members()
        .iter()
        .zip(&active)
        .filter(|(_, on)| !**on)
        .map(|(m, _)| m.id)
        .collect();
    report.members_kept = model.members().len() - remove.len();
    report.members_removed = remove.len();
    for id in remove {
        out.delete_member(id).map_err(|e| e.message())?;
    }
    for (node, _) in model.supports() {
        if inactive_nodes.contains(&node.0) {
            out.clear_support(*node).map_err(|e| e.message())?;
            report.supports_removed += 1;
        }
    }
    let before = out.boundary().point_springs.len() + out.boundary().general_springs.len();
    out.edit_boundary(|b| {
        b.point_springs
            .retain(|s| !inactive_nodes.contains(&s.node));
        b.general_springs
            .retain(|s| !inactive_nodes.contains(&s.node));
    })
    .map_err(|e| e.message())?;
    let after = out.boundary().point_springs.len() + out.boundary().general_springs.len();
    report.springs_removed = before - after;
    // Standalone snapshot: no stage list (groups stay, already
    // filtered by the delete cascade).
    out.edit_loads(|l| l.stage.stages.clear())
        .map_err(|e| e.message())?;
    Ok((out, report))
}

// ── Misc. Load Tables (load inventory) ───────────────────────────────

/// One load-inventory row: a load class and its record count.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadInventoryRow {
    pub class: &'static str,
    pub count: usize,
}

/// Counts of every load record class in the model (Misc. Load
/// Tables).  IFa: initial-force records are counted here and the
/// geometric sub-table is a real Table window table.
pub fn load_inventory(model: &EditModel) -> Vec<LoadInventoryRow> {
    let l = model.loads();
    let row = |class, count| LoadInventoryRow { class, count };
    vec![
        row("Load cases", model.load_cases().len()),
        row("Load combinations", model.combinations().len()),
        row("Nodal loads", model.nodal_loads_all().len()),
        row(
            "Member uniform loads",
            model.member_uniform_loads_all().len(),
        ),
        row("Member point loads", model.member_point_loads_all().len()),
        row("Trapezoidal loads", l.trapezoids.len()),
        row("Beam moment loads", l.moment_loads.len()),
        row("System temperatures", l.system_temps.len()),
        row("Element temperatures", l.element_temps.len()),
        row("Temperature gradients", l.gradients.len()),
        row("Section temperatures", l.section_temps.len()),
        row("Plate temperatures", l.plate_temps.len()),
        row("Nodal temperatures", l.nodal_temps.len()),
        row("Nodal body forces", l.body_forces.len()),
        row("Specified displacements", l.settlements.len()),
        row("Nodal masses", l.masses.len()),
        row("Dynamic nodal loads", l.dynamic.loads.len()),
        row("Time varying static loads", l.dynamic.time_varying.len()),
        row("Time functions", l.dynamic.functions.len()),
        row("Result functions", l.dynamic.result_functions.len()),
        row(
            "Concurrent result groups",
            l.dynamic.concurrent_groups.len(),
        ),
        row("Structure groups", l.stage.structure_groups.len()),
        row("Boundary groups", l.stage.boundary_groups.len()),
        row("Load groups", l.stage.load_groups.len()),
        row("Construction stages", l.stage.stages.len()),
        row("Tendon profiles", l.stage.tendons.profiles.len()),
        row(
            "Initial forces (geometric)",
            l.initial_forces.geometric.len(),
        ),
        row("Initial forces (element)", l.initial_forces.element.len()),
    ]
}

/// CSV of [`load_inventory`].
pub fn load_inventory_csv(model: &EditModel) -> String {
    let mut out = String::from(
        "# Misc. load tables: record counts per load class; IFa geometric initial-force sub-table is in the Table window (partial: read-only there)\nclass,count\n",
    );
    for r in load_inventory(model) {
        out.push_str(&format!("{},{}\n", r.class, r.count));
    }
    out
}

// ── Section Manager ──────────────────────────────────────────────────

/// One section-manager row.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionManagerRow {
    pub id: u32,
    pub name: String,
    pub members: usize,
    pub area_m2: f64,
    pub iy_m4: f64,
    pub iz_m4: f64,
    pub j_m4: f64,
    pub depth_m: f64,
    pub width_m: f64,
}

/// Section library with usage counts (Section Manager, partial:
/// stiffness scale factors / reinforcement / stress points are not
/// modelled — labelled in the dialog).
pub fn section_manager_rows(model: &EditModel) -> Vec<SectionManagerRow> {
    model
        .sections()
        .iter()
        .map(|s| SectionManagerRow {
            id: s.id.0,
            name: s.name.clone(),
            members: model.members_with_section(s.id).len(),
            area_m2: s.values.area,
            iy_m4: s.values.iy,
            iz_m4: s.values.iz,
            j_m4: s.values.j,
            depth_m: s.values.depth,
            width_m: s.values.width,
        })
        .collect()
}

// ── Moment Magnifier (B1 / B2, entry level) ──────────────────────────

/// Inputs of the moment-magnifier calculator (AISC 360 App. 8 style,
/// secondary source — partial; every value GUI-editable).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MomentMagnifierInput {
    /// Equivalent uniform moment factor Cm (default 1.0).
    pub cm: f64,
    /// α = 1.0 (LRFD) / 1.6 (ASD).
    pub alpha: f64,
    /// Required axial strength Pr (kN, compression +).
    pub pr_kn: f64,
    /// Elastic critical buckling strength Pe1 (kN, no sidesway).
    pub pe1_kn: f64,
    /// Total vertical load in the storey Pstory (kN).
    pub p_story_kn: f64,
    /// Storey elastic critical load Pe,story (kN).
    pub pe_story_kn: f64,
    /// Non-sway moment Mnt (kN·m).
    pub m_nt_knm: f64,
    /// Sway moment Mlt (kN·m).
    pub m_lt_knm: f64,
}

impl Default for MomentMagnifierInput {
    fn default() -> Self {
        Self {
            cm: 1.0,
            alpha: 1.0,
            pr_kn: 0.0,
            pe1_kn: 0.0,
            p_story_kn: 0.0,
            pe_story_kn: 0.0,
            m_nt_knm: 0.0,
            m_lt_knm: 0.0,
        }
    }
}

/// B1 = Cm / (1 − α·Pr/Pe1) ≥ 1; B2 = 1 / (1 − α·Pstory/Pe,story) ≥ 1;
/// Mr = B1·Mnt + B2·Mlt.  A zero Pe means "not entered": that
/// magnifier is 1 and flagged in the returned notes.  α·P/Pe ≥ 1 is
/// an error (the storey/member is beyond elastic critical), never
/// silently clamped.
pub fn moment_magnifier(
    inp: &MomentMagnifierInput,
) -> Result<(f64, f64, f64, Vec<String>), String> {
    let mut notes = Vec::new();
    let b1 = if inp.pe1_kn > 0.0 {
        let r = inp.alpha * inp.pr_kn / inp.pe1_kn;
        if r >= 1.0 {
            return Err(trf!(
                "α·Pr/Pe1 = {r:.3} ≥ 1: beyond the elastic critical load, B1 is undefined",
                "α·Pr/Pe1 = {r:.3} ≥ 1：已超过弹性临界荷载，B1 无定义"
            ));
        }
        (inp.cm / (1.0 - r)).max(1.0)
    } else {
        notes.push(trf!(
            "Pe1 not entered: B1 = 1 (partial)",
            "未输入 Pe1：B1 = 1（partial）"
        ));
        1.0
    };
    let b2 = if inp.pe_story_kn > 0.0 {
        let r = inp.alpha * inp.p_story_kn / inp.pe_story_kn;
        if r >= 1.0 {
            return Err(trf!(
                "α·Pstory/Pe,story = {r:.3} ≥ 1: beyond the storey elastic critical load, B2 is undefined",
                "α·Pstory/Pe,story = {r:.3} ≥ 1：已超过楼层弹性临界荷载，B2 无定义"
            ));
        }
        (1.0 / (1.0 - r)).max(1.0)
    } else {
        notes.push(trf!(
            "Pe,story not entered: B2 = 1 (partial)",
            "未输入 Pe,story：B2 = 1（partial）"
        ));
        1.0
    };
    Ok((b1, b2, b1 * inp.m_nt_knm + b2 * inp.m_lt_knm, notes))
}

// ── Pushover step stresses ───────────────────────────────────────────

/// One pushover stress row (extreme-fibre estimate, partial — same
/// bounding-box formula as the Results CSV beam-stress table).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PushoverStressRow {
    pub member_id: u32,
    /// 0 = i end, 1 = j end.
    pub end: usize,
    pub axial_mpa: f64,
    pub bending_y_mpa: f64,
    pub bending_z_mpa: f64,
    pub max_abs_mpa: f64,
}

/// Stress rows at pushover step `step` from the recorded end
/// forces.  Empty when the run recorded none (fibre path).
pub fn pushover_stress_rows(
    model: &EditModel,
    result: &PushoverResult,
    step: usize,
) -> Vec<PushoverStressRow> {
    let Some(forces) = result.member_forces.get(step) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (mi, m) in model.members().iter().enumerate() {
        let Some(e) = forces.get(mi) else { continue };
        let s = m.section;
        let (depth, width) = match m.section_id.and_then(|id| model.section_prop(id)) {
            Some(p) if p.values.depth > 0.0 && p.values.width > 0.0 => {
                (p.values.depth, p.values.width)
            }
            _ => (
                (12.0 * s.iy() / s.area()).sqrt(),
                (12.0 * s.iz() / s.area()).sqrt(),
            ),
        };
        for end in 0..2 {
            let off = end * 6;
            let axial = e[off] / s.area() / 1.0e6;
            let by = e[off + 4] * (depth / 2.0) / s.iy() / 1.0e6;
            let bz = e[off + 5] * (width / 2.0) / s.iz() / 1.0e6;
            out.push(PushoverStressRow {
                member_id: m.id.0,
                end,
                axial_mpa: axial,
                bending_y_mpa: by,
                bending_z_mpa: bz,
                max_abs_mpa: axial.abs() + by.abs() + bz.abs(),
            });
        }
    }
    out
}

// ── Inelastic Hinge Result Tables ────────────────────────────────────

/// One inelastic-hinge result row with ductility θ/θy.
#[derive(Debug, Clone, PartialEq)]
pub struct InelasticHingeRow {
    pub member_id: u32,
    pub end: usize,
    pub axis: usize,
    pub theta: f64,
    pub moment_knm: f64,
    pub state: String,
    /// |θ| / θy of the hinge backbone (0 when θy unknown).
    pub ductility: f64,
    pub dissipated_j: f64,
}

/// Hinge rows of the last nonlinear run (Inelastic Hinge Result
/// Tables, partial: event times are not stored; truss / GL-link /
/// deformation sub-tables are not recorded).
pub fn inelastic_hinge_rows(model: &EditModel, output: &NonlinearOutput) -> Vec<InelasticHingeRow> {
    let nl = &model.loads().nonlinear;
    output
        .hinges
        .iter()
        .map(|h| {
            // Backbone θy: per-assignment override, else the global.
            // θy is the global backbone value (assignments carry
            // only a My override).
            let theta_y = nl.theta_y;
            InelasticHingeRow {
                member_id: h.member_id,
                end: h.end,
                axis: h.axis,
                theta: h.theta,
                moment_knm: h.moment_knm,
                state: h.state.clone(),
                ductility: if theta_y > 0.0 {
                    h.theta.abs() / theta_y
                } else {
                    0.0
                },
                dissipated_j: h.dissipated_j,
            }
        })
        .collect()
}

/// CSV of [`inelastic_hinge_rows`].
pub fn inelastic_hinge_csv(model: &EditModel, output: &NonlinearOutput) -> String {
    let mut out = String::from(
        "# Inelastic hinge result table (W1): final hinge state of the nonlinear run; event times not stored (partial)\nmember,end,axis,theta_rad,moment_kNm,state,ductility_theta_over_theta_y,dissipated_J\n",
    );
    for r in inelastic_hinge_rows(model, output) {
        out.push_str(&format!(
            "{},{},{},{:.6e},{:.4},{},{:.4},{:.4}\n",
            r.member_id,
            if r.end == 0 { "i" } else { "j" },
            r.axis,
            r.theta,
            r.moment_knm,
            r.state,
            r.ductility,
            r.dissipated_j
        ));
    }
    out
}

/// Node id helper re-exported for the GUI snapshot preview.
pub fn node_id(id: u32) -> NodeId {
    NodeId(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit_model::SupportSpec;
    use crate::stage::{GroupActivation, NamedGroup, StageDef};

    fn staged_model() -> EditModel {
        let mut m = EditModel::new();
        let n1 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n2 = m.add_node(0.0, 0.0, 3.0).unwrap();
        let n3 = m.add_node(0.0, 0.0, 6.0).unwrap();
        let c1 = m.add_member(n1, n2).unwrap();
        let c2 = m.add_member(n2, n3).unwrap();
        m.set_support(n1, SupportSpec::fixed()).unwrap();
        m.set_support(n3, SupportSpec::fixed()).unwrap();
        m.edit_loads(|l| {
            l.stage.structure_groups = vec![
                NamedGroup {
                    name: "G1".into(),
                    ids: vec![c1.0],
                },
                NamedGroup {
                    name: "G2".into(),
                    ids: vec![c2.0],
                },
            ];
            l.stage.boundary_groups = vec![NamedGroup {
                name: "B2".into(),
                ids: vec![n3.0],
            }];
            l.stage.stages = vec![
                StageDef {
                    name: "S1".into(),
                    elements_on: vec![GroupActivation {
                        group: "G1".into(),
                        age: 28.0,
                    }],
                    ..Default::default()
                },
                StageDef {
                    name: "S2".into(),
                    elements_on: vec![GroupActivation {
                        group: "G2".into(),
                        age: 28.0,
                    }],
                    boundaries_on: vec!["B2".into()],
                    ..Default::default()
                },
            ];
        })
        .unwrap();
        m
    }

    #[test]
    fn stage_snapshot_prunes_inactive() {
        let m = staged_model();
        let (snap, rep) = stage_snapshot(&m, 0).unwrap();
        assert_eq!(rep.members_kept, 1);
        assert_eq!(rep.members_removed, 1);
        assert_eq!(rep.supports_removed, 1);
        assert_eq!(snap.members().len(), 1);
        assert_eq!(snap.supports().len(), 1);
        assert!(snap.loads().stage.stages.is_empty());
        // Registry 3: the named warning rides the report (the saved
        // file has no marker field) and names all three gaps.
        assert_eq!(rep.warnings.len(), 1);
        let w = &rep.warnings[0];
        assert!(
            w.contains("kept whole") || w.contains("整体保留"),
            "warning: {w}"
        );
        assert!(
            w.contains("not baked") || w.contains("未固化"),
            "warning: {w}"
        );
        assert!(
            w.contains("plates/solids") || w.contains("板/实体"),
            "warning: {w}"
        );
        // Original untouched.
        assert_eq!(m.members().len(), 2);
        let (snap2, rep2) = stage_snapshot(&m, 1).unwrap();
        assert_eq!(rep2.members_removed, 0);
        assert_eq!(rep2.supports_removed, 0);
        assert_eq!(snap2.members().len(), 2);
        assert!(stage_snapshot(&m, 2).is_err());
    }

    #[test]
    fn moment_magnifier_hand_values() {
        let inp = MomentMagnifierInput {
            cm: 0.85,
            alpha: 1.0,
            pr_kn: 500.0,
            pe1_kn: 5000.0,
            p_story_kn: 4000.0,
            pe_story_kn: 20000.0,
            m_nt_knm: 100.0,
            m_lt_knm: 50.0,
        };
        let (b1, b2, mr, notes) = moment_magnifier(&inp).unwrap();
        // B1 = max(1, 0.85/0.9) = 1; B2 = 1/0.8 = 1.25; Mr = 162.5.
        assert!((b1 - 1.0).abs() < 1e-12);
        assert!((b2 - 1.25).abs() < 1e-12);
        assert!((mr - 162.5).abs() < 1e-9);
        assert!(notes.is_empty());
        let bad = MomentMagnifierInput {
            pr_kn: 6000.0,
            ..inp
        };
        assert!(moment_magnifier(&bad).is_err());
        let partial = MomentMagnifierInput::default();
        let (_, _, _, notes) = moment_magnifier(&partial).unwrap();
        assert_eq!(notes.len(), 2);
    }

    #[test]
    fn load_inventory_and_section_rows() {
        let m = staged_model();
        let inv = load_inventory(&m);
        assert!(
            inv.iter()
                .any(|r| r.class == "Construction stages" && r.count == 2)
        );
        assert!(load_inventory_csv(&m).contains("Construction stages,2"));
        // No library sections assigned in the fixture.
        assert!(section_manager_rows(&m).is_empty());
    }
}
