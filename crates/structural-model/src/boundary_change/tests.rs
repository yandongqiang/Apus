//! CSa group-2 benchmarks: temporary-pier removal reaction
//! release, stress-free support fit, PostCS final-stage boundary
//! state, Boundary Change switching of the core types, one-way
//! neighbour warning, External Type force-pair equilibrium and
//! its named refusals.  CSb line B adds: beam / plate end
//! release, beam end offset and stiffness-reduction switching
//! against closed forms, PostCS baseline non-reactivation, and
//! the buckling / P-Delta / time-history / pushover / nonlinear
//! analysis hooks.

use super::*;
use crate::app_state::{SolverBackend, compute_analysis};
use crate::cs_ps::{BoundaryChangeAssignment, BoundaryChangeSet, BoundaryChangeType};

/// Assign the PERM-only set (types checked on the set — the single
/// place types are selected) to a load case.
fn assign_perm_only(m: &mut EditModel, case: u32, types: Vec<BoundaryChangeType>) {
    m.edit_loads(|l| {
        l.cs_ps.boundary_changes = vec![BoundaryChangeSet {
            name: "PermOnly".into(),
            boundary_groups: vec!["PERM".into()],
            types,
            stiffness_reduction_factor: 1.0,
        }];
        l.cs_ps.boundary_assignments = vec![BoundaryChangeAssignment {
            set: "PermOnly".into(),
            target: BoundaryChangeTarget::LoadCase(case),
            enabled: true,
        }];
    })
    .unwrap();
}

/// The eight CSa core types checked.
fn core_types() -> Vec<BoundaryChangeType> {
    BoundaryChangeType::ALL
        .into_iter()
        .filter(|t| t.activation() == crate::cs_ps::BoundaryChangeActivation::CoreCsa)
        .collect()
}
use crate::boundary::{
    ElasticLink, GeneralLink, GeneralLinkKind, GeneralLinkProperty, GeneralSpring,
    LinearConstraint, LinearConstraintTerm, PointSpring, RigidLink,
};
use crate::cable::PretensionLoad;
use crate::edit_model::{NodalLoadSpec, SupportSpec};
use crate::stage::{LoadGroup, NamedGroup, StageDef};

/// Beam 0–5–10 m, pinned supports at all three nodes, point load
/// `p` (N, downward) at midspan in case DL (id 0).  Boundary groups
/// PERM = end nodes, TEMP = mid node.
fn beam_with_temp_pier(p: f64) -> EditModel {
    let mut m = EditModel::new();
    let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
    let n1 = m.add_node(5.0, 0.0, 0.0).unwrap();
    let n2 = m.add_node(10.0, 0.0, 0.0).unwrap();
    for (a, b) in [(n0, n1), (n1, n2)] {
        let e = m.add_member(a, b).unwrap();
        m.set_member_section(e, 2.0e11, 8.0e10, 0.01, 1.0e-4, 1.0e-4, 1.0e-5)
            .unwrap();
    }
    for n in [n0, n1, n2] {
        // Pinned translations + torsion restraint (a plain pinned
        // beam line is a torsion mechanism in 3D).
        m.set_support(
            n,
            SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), Some(0.0), None, None]),
        )
        .unwrap();
    }
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    m.edit_loads(|l| {
        l.stage.boundary_groups = vec![
            NamedGroup {
                name: "PERM".into(),
                ids: vec![n0.0, n2.0],
            },
            NamedGroup {
                name: "TEMP".into(),
                ids: vec![n1.0],
            },
        ];
        l.stage.control.creep = false;
        l.stage.control.shrinkage = false;
    })
    .unwrap();
    m
}

fn stage(name: &str) -> StageDef {
    StageDef {
        name: name.into(),
        duration: 1.0,
        ..Default::default()
    }
}

#[test]
fn temporary_pier_removal_releases_its_reaction() {
    // Benchmark: load on the two-span beam, then the temporary
    // pier is removed — its reaction must be released onto the
    // remaining structure (ends end at P/2 each, mid reaction 0,
    // midspan deflection of the 10 m simply supported beam).
    let p = 100.0e3;
    let mut m = beam_with_temp_pier(p);
    m.edit_loads(|l| {
        l.stage.load_groups = vec![LoadGroup {
            name: "DL".into(),
            cases: vec![0],
        }];
        let mut cs1 = stage("CS1");
        cs1.boundaries_on = vec!["PERM".into(), "TEMP".into()];
        cs1.loads_on = vec!["DL".into()];
        let mut cs2 = stage("CS2 remove pier");
        cs2.boundaries_off = vec!["TEMP".into()];
        l.stage.stages = vec![cs1, cs2];
    })
    .unwrap();
    let r = m.run_stages().unwrap().unwrap();
    // CS1: two-span continuous beam, mid reaction 11P/8? No: point
    // load at the middle support of two equal spans — the load sits
    // on the support, reactions are P at mid, 0 at ends.
    let cs1 = &r.result.steps.iter().find(|s| s.stage == 0).unwrap().total;
    assert!(
        (cs1.r[1 * 6 + 2] - p).abs() < 1e-6 * p,
        "CS1 mid R {}",
        cs1.r[8]
    );
    let end = &r.result.steps.last().unwrap().total;
    assert!(
        end.r[1 * 6 + 2].abs() < 1e-6 * p,
        "mid R after removal {}",
        end.r[8]
    );
    assert!((end.r[2] - p / 2.0).abs() < 1e-6 * p, "left R {}", end.r[2]);
    assert!(
        (end.r[2 * 6 + 2] - p / 2.0).abs() < 1e-6 * p,
        "right R {}",
        end.r[14]
    );
    // SS beam midspan deflection PL³/(48EI), E=2e11, I=1e-4, L=10.
    let expect = p * 1000.0 / (48.0 * 2.0e11 * 1.0e-4);
    assert!(
        (end.u[1 * 6 + 2] + expect).abs() < 1e-6 * expect,
        "mid u {} vs -{expect}",
        end.u[8]
    );
}

#[test]
fn late_support_fits_stress_free() {
    // Benchmark: load first on the simply supported beam (midspan
    // deflects), then activate the mid support — it must fit the
    // displaced shape with zero reaction and no displacement
    // change; only later load engages it.
    let p = 100.0e3;
    let mut m = beam_with_temp_pier(p);
    let dl2 = m.add_load_case("DL2").unwrap();
    let n1 = m.nodes()[1].id;
    m.set_active_case(dl2).unwrap();
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    m.set_active_case(LoadCaseId(0)).unwrap();
    m.edit_loads(|l| {
        l.stage.load_groups = vec![
            LoadGroup {
                name: "DL".into(),
                cases: vec![0],
            },
            LoadGroup {
                name: "DL2".into(),
                cases: vec![dl2.0],
            },
        ];
        let mut cs1 = stage("CS1");
        cs1.boundaries_on = vec!["PERM".into()];
        cs1.loads_on = vec!["DL".into()];
        let mut cs2 = stage("CS2 fit pier");
        cs2.boundaries_on = vec!["TEMP".into()];
        let mut cs3 = stage("CS3");
        cs3.loads_on = vec!["DL2".into()];
        l.stage.stages = vec![cs1, cs2, cs3];
    })
    .unwrap();
    let r = m.run_stages().unwrap().unwrap();
    let at = |si: usize| {
        &r.result
            .steps
            .iter()
            .filter(|s| s.stage == si)
            .last()
            .unwrap()
            .total
    };
    let (s1, s2, s3) = (at(0), at(1), at(2));
    assert!(s1.u[8] < 0.0, "midspan deflects first: {}", s1.u[8]);
    assert!(
        (s2.u[8] - s1.u[8]).abs() < 1e-12,
        "fit changes no displacement: {} vs {}",
        s2.u[8],
        s1.u[8]
    );
    assert!(
        s2.r[8].abs() < 1e-6 * p,
        "stress-free fit reaction {}",
        s2.r[8]
    );
    // Second P at the (now supported) midspan goes straight into
    // the pier.
    assert!(
        (s3.r[8] - p).abs() < 1e-6 * p,
        "pier R after DL2 {}",
        s3.r[8]
    );
    assert!((s3.u[8] - s1.u[8]).abs() < 1e-12);
}

#[test]
fn postcs_uses_final_stage_boundaries_only() {
    // Benchmark: TEMP deactivated in the final stage — the static
    // (PostCS) case must not see the temporary pier, even though
    // the model defines its support.
    let p = 100.0e3;
    let mut m = beam_with_temp_pier(p);
    m.edit_loads(|l| {
        l.stage.load_groups = vec![LoadGroup {
            name: "DL".into(),
            cases: vec![0],
        }];
        let mut cs1 = stage("CS1");
        cs1.boundaries_on = vec!["PERM".into(), "TEMP".into()];
        cs1.loads_on = vec!["DL".into()];
        let mut cs2 = stage("CS2");
        cs2.boundaries_off = vec!["TEMP".into()];
        l.stage.stages = vec![cs1, cs2];
    })
    .unwrap();
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(plan.filters(), "final-off TEMP must be removed: {plan:?}");
    assert!(
        plan.removed
            .iter()
            .any(|r| r.contains("node 2") || r.contains("support"))
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &a.cases[0].result;
    assert!(
        r.reactions[8].abs() < 1e-6 * p,
        "PostCS mid R {}",
        r.reactions[8]
    );
    assert!((r.reactions[2] - p / 2.0).abs() < 1e-6 * p);
    assert!((r.reactions[14] - p / 2.0).abs() < 1e-6 * p);
}

#[test]
fn boundary_change_assignment_switches_core_types() {
    // No stages: DL keeps every boundary, LL is assigned the
    // PERM-only set (core types checked) — TEMP drops out for LL.
    let p = 100.0e3;
    let mut m = beam_with_temp_pier(p);
    let ll = m.add_load_case("LL").unwrap();
    let n1 = m.nodes()[1].id;
    m.set_active_case(ll).unwrap();
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    m.set_active_case(LoadCaseId(0)).unwrap();
    assign_perm_only(&mut m, ll.0, core_types());
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let dl = &a.cases[0].result;
    let llr = &a.cases[1].result;
    assert!(
        (dl.reactions[8] - p).abs() < 1e-6 * p,
        "DL mid R {}",
        dl.reactions[8]
    );
    assert!(
        llr.reactions[8].abs() < 1e-6 * p,
        "LL mid R {}",
        llr.reactions[8]
    );
    assert!((llr.reactions[2] - p / 2.0).abs() < 1e-6 * p);
}

#[test]
fn boundary_change_kind_selection_and_csb_types_switch() {
    // Checking only PointSpring on the set leaves the TEMP support
    // in place (unchecked types apply as defined).  CSb types
    // checked with nothing to change (no releases defined,
    // stiffness factor 1.0) switch nothing and do not warn; a
    // recorded-only type still warns by name.
    let p = 100.0e3;
    let mut m = beam_with_temp_pier(p);
    assign_perm_only(
        &mut m,
        0,
        vec![
            BoundaryChangeType::PointSpring,
            BoundaryChangeType::StiffnessReduction,
            BoundaryChangeType::BeamEndRelease,
            BoundaryChangeType::SoilSpring,
        ],
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(!plan.filters(), "support not selected: {plan:?}");
    assert_eq!(plan.warnings.len(), 1, "{:?}", plan.warnings);
    assert!(plan.warnings[0].contains("not yet effective"));
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert!((a.cases[0].result.reactions[8] - p).abs() < 1e-6 * p);
    assert_eq!(a.warnings.len(), 1, "{:?}", a.warnings);
}

#[test]
fn boundary_change_filters_springs_links_and_constraints() {
    // Core-type coverage at the model level: point/general springs,
    // elastic/rigid/general links and a linear constraint in the
    // TEMP group all drop out of the filtered clone; ungrouped and
    // PERM objects stay.
    let mut m = beam_with_temp_pier(1.0e3);
    let (n0, n1, n2) = (m.nodes()[0].id.0, m.nodes()[1].id.0, m.nodes()[2].id.0);
    let n3 = m.add_node(5.0, 0.0, 3.0).unwrap().0;
    m.edit_boundary(|b| {
        b.point_springs.push(PointSpring {
            node: n1,
            k: [0.0, 0.0, 1.0e8, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        });
        b.general_springs.push(GeneralSpring {
            node: n1,
            k: [[0.0; 6]; 6],
            kind: SpringKind::Linear,
        });
        b.elastic_links.push(ElasticLink {
            id: 1,
            node_i: n1,
            node_j: n3,
            k: [1.0e8; 6],
            ref_vec: [0.0, 0.0, 1.0],
            kind: SpringKind::Linear,
        });
        b.rigid_links.push(RigidLink {
            master: n1,
            slaves: vec![n3],
            dofs: [true, true, true, false, false, false],
        });
        b.general_link_properties.push(GeneralLinkProperty {
            id: 1,
            name: "GL".into(),
            kind: GeneralLinkKind::General,
            k: [1.0e8; 6],
            dofs: [true; 6],
        });
        b.general_links.push(GeneralLink {
            id: 1,
            node_i: n1,
            node_j: n3,
            property_id: 1,
            ref_vec: [0.0, 0.0, 1.0],
        });
        b.linear_constraints.push(LinearConstraint {
            id: 1,
            slave_node: n1,
            slave_dof: 1,
            terms: vec![LinearConstraintTerm {
                node: n0,
                dof: 1,
                coeff: 1.0,
            }],
            label: String::new(),
            label_dir: [0.0; 3],
        });
        // Ungrouped point spring at n3 must stay.
        b.point_springs.push(PointSpring {
            node: n3,
            k: [1.0e8; 6],
            kind: SpringKind::Linear,
        });
        let _ = n2;
    })
    .unwrap();
    assign_perm_only(&mut m, 0, core_types());
    let (filtered, plan) = m
        .boundary_change_model(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    let f = filtered.expect("plan removes boundaries");
    assert!(plan.removed.len() >= 7, "{:?}", plan.removed);
    let b = f.boundary();
    assert_eq!(b.point_springs.len(), 1, "only the ungrouped spring stays");
    assert_eq!(b.point_springs[0].node, n3);
    assert!(b.general_springs.is_empty());
    assert!(b.elastic_links.is_empty());
    assert!(b.rigid_links.is_empty());
    assert!(b.general_links.is_empty());
    assert!(b.linear_constraints.is_empty());
    assert!(f.support(crate::edit_model::NodeId(n1)).is_none());
    assert!(f.support(crate::edit_model::NodeId(n0)).is_some());
}

#[test]
fn one_way_neighbour_of_switched_node_warns_bidirectional() {
    let mut m = beam_with_temp_pier(1.0e3);
    let n1 = m.nodes()[1].id.0;
    m.edit_boundary(|b| {
        b.point_springs.push(PointSpring {
            node: n1,
            k: [0.0, 0.0, 1.0e8, 0.0, 0.0, 0.0],
            kind: SpringKind::CompressionOnly,
        });
    })
    .unwrap();
    assign_perm_only(&mut m, 0, vec![BoundaryChangeType::Support]);
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(plan.filters());
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("one-way") && w.contains("bidirectional")),
        "{:?}",
        plan.warnings
    );
}

/// Truss bar between a fixed end and a spring-supported end;
/// pretension T in case PT.  Internal Type redistributes
/// (N < T); External Type holds N = T and the pair equilibrates.
fn pretension_bar(external: bool) -> (EditModel, LoadCaseId) {
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(10.0, 0.0, 0.0).unwrap();
    let e = m.add_member(a, b).unwrap();
    // EA/L = 2e11*0.01/10 = 2e8 N/m.
    m.set_member_section(e, 2.0e11, 8.0e10, 0.01, 1.0e-9, 1.0e-9, 1.0e-9)
        .unwrap();
    m.set_support(a, SupportSpec::fixed()).unwrap();
    // b: restrain everything except DX, held by a point spring
    // kx = 2e8 (same as the bar) — internal N = T/2.
    m.set_support(
        b,
        SupportSpec::custom([None, Some(0.0), Some(0.0), Some(0.0), Some(0.0), Some(0.0)]),
    )
    .unwrap();
    m.edit_boundary(|bd| {
        bd.point_springs.push(PointSpring {
            node: b.0,
            k: [2.0e8, 0.0, 0.0, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        });
    })
    .unwrap();
    let pt = m.add_load_case("PT").unwrap();
    m.edit_loads(|l| {
        l.cable.pretensions.push(PretensionLoad {
            case: pt.0,
            member: e.0,
            force: 1.0e6,
        });
    })
    .unwrap();
    if external {
        m.set_case_external_pretension(pt, true).unwrap();
    }
    (m, pt)
}

#[test]
fn external_pretension_pair_equilibrates_and_holds_force() {
    // Benchmark: External force pair — reactions + spring force
    // balance the pair, member force stays at T (internal type
    // would redistribute to T/2 with these stiffnesses).
    let (m, pt) = pretension_bar(true);
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &a.cases.iter().find(|c| c.case == pt).unwrap().result;
    let n = 0.5 * (r.member_end_forces[0][6] - r.member_end_forces[0][0]);
    assert!((n - 1.0e6).abs() < 1e-6 * 1.0e6, "external N {n}");
    // Pair: +T at a (fixed, reaction -T + bar/spring path) and -T
    // at b; global equilibrium of reactions + spring force: the
    // spring at b carries kx*u_b and u_b = -T/(kx + EA/L) = -2.5mm
    // (pair pulls b toward a against bar + spring).
    let ub = r.displacements[6];
    assert!((ub + 0.0025).abs() < 1e-9, "u_b {ub}");
    let spring_f = 2.0e8 * ub; // force exerted on node = -kx*u
    let total = r.reactions[0] + r.reactions[6] - spring_f;
    assert!(total.abs() < 1e-6 * 1.0e6, "equilibrium residual {total}");

    let (m2, pt2) = pretension_bar(false);
    let a2 = compute_analysis(&m2, SolverBackend::default()).unwrap();
    let r2 = &a2.cases.iter().find(|c| c.case == pt2).unwrap().result;
    let n2 = 0.5 * (r2.member_end_forces[0][6] - r2.member_end_forces[0][0]);
    assert!(
        (n2 - 5.0e5).abs() < 1e-6 * 1.0e6,
        "internal N {n2} (redistributed)"
    );
}

#[test]
fn external_pretension_refuses_pdelta_buckling_gap() {
    let (mut m, pt) = pretension_bar(true);
    // Gap/Hook present.
    m.edit_loads(|l| {
        l.nonlinear.gaps.push(crate::nonlinear::GapDef {
            node_i: 1,
            node_j: 2,
            ..Default::default()
        });
    })
    .unwrap();
    let err = m.validate_external_pretension().unwrap_err();
    assert!(err.contains("Gap/Hook"), "{err}");
    m.edit_loads(|l| l.nonlinear.gaps.clear()).unwrap();
    assert!(m.validate_external_pretension().is_ok());
    // Buckling control.
    m.edit_loads(|l| {
        l.analysis.buckling = Some(crate::dynamics::BucklingControl {
            n_modes: 1,
            positive_only: true,
            terms: vec![crate::dynamics::BucklingTerm {
                case: pt.0,
                factor: 1.0,
                constant: false,
            }],
        });
    })
    .unwrap();
    let err = m.validate_external_pretension().unwrap_err();
    assert!(err.contains("buckling"), "{err}");
    assert!(compute_analysis(&m, SolverBackend::default()).is_err());
    // P-Delta control (current NX wording: refused).
    m.edit_loads(|l| {
        l.analysis.buckling = None;
        l.analysis.p_delta = Some(crate::dynamics::PDeltaControl::default());
    })
    .unwrap();
    let err = m.validate_external_pretension().unwrap_err();
    assert!(err.contains("P-Delta"), "{err}");
    assert!(m.run_p_delta().is_err());
}

#[test]
fn external_flag_without_pretension_is_refused() {
    let mut m = beam_with_temp_pier(1.0e3);
    m.set_case_external_pretension(LoadCaseId(0), true).unwrap();
    let err = m.validate_external_pretension().unwrap_err();
    assert!(err.contains("no pretension load"), "{err}");
}

// ── CSb line B: release / offset / stiffness switching ─────────────

/// One set (name "S") with the given groups / types / factor,
/// assigned to `target`.
fn assign_set(
    m: &mut EditModel,
    groups: Vec<&str>,
    types: Vec<BoundaryChangeType>,
    factor: f64,
    target: BoundaryChangeTarget,
) {
    m.edit_loads(|l| {
        l.cs_ps.boundary_changes = vec![BoundaryChangeSet {
            name: "S".into(),
            boundary_groups: groups.iter().map(|g| g.to_string()).collect(),
            types,
            stiffness_reduction_factor: factor,
        }];
        l.cs_ps.boundary_assignments = vec![BoundaryChangeAssignment {
            set: "S".into(),
            target,
            enabled: true,
        }];
    })
    .unwrap();
}

/// Beam 0–5–10 m, both ends fully fixed, midspan point load `p`
/// in DL and LL.  Outer ends carry a ry pin release; groups:
/// TEMP = end nodes, PERM = mid node.
fn released_end_beam(p: f64) -> EditModel {
    let mut m = EditModel::new();
    let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
    let n1 = m.add_node(5.0, 0.0, 0.0).unwrap();
    let n2 = m.add_node(10.0, 0.0, 0.0).unwrap();
    let e0 = m.add_member(n0, n1).unwrap();
    let e1 = m.add_member(n1, n2).unwrap();
    for e in [e0, e1] {
        m.set_member_section(e, 2.0e11, 8.0e10, 0.01, 1.0e-4, 1.0e-4, 1.0e-5)
            .unwrap();
    }
    let pin_ry = [EndFixity::Rigid, EndFixity::Pin, EndFixity::Rigid];
    let rigid = [EndFixity::Rigid; 3];
    m.set_member_releases(e0, [pin_ry, rigid].concat().try_into().unwrap())
        .unwrap();
    m.set_member_releases(e1, [rigid, pin_ry].concat().try_into().unwrap())
        .unwrap();
    for n in [n0, n2] {
        m.set_support(n, SupportSpec::fixed()).unwrap();
    }
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    let ll = m.add_load_case("LL").unwrap();
    m.set_active_case(ll).unwrap();
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    m.set_active_case(LoadCaseId(0)).unwrap();
    m.edit_loads(|l| {
        l.stage.boundary_groups = vec![
            NamedGroup {
                name: "PERM".into(),
                ids: vec![n1.0],
            },
            NamedGroup {
                name: "TEMP".into(),
                ids: vec![n0.0, n2.0],
            },
        ];
        l.stage.control.creep = false;
        l.stage.control.shrinkage = false;
    })
    .unwrap();
    m
}

/// (end moment, midspan moment) magnitudes from member end
/// forces (local My at member 0 i-end / j-end).
fn beam_moments(r: &FrameAnalysisResult3D) -> (f64, f64) {
    (
        r.member_end_forces[0][4].abs(),
        r.member_end_forces[0][10].abs(),
    )
}

#[test]
fn beam_end_release_switching_matches_pinned_and_fixed_closed_forms() {
    // Independent benchmark: L = 10, midspan P.  Pinned ends
    // (release kept): M_end = 0, M_mid = PL/4.  Release removed
    // (rigid ends): M_end = M_mid = PL/8.
    let p = 100.0e3;
    let l = 10.0;
    let mut m = released_end_beam(p);
    assign_set(
        &mut m,
        vec!["PERM"],
        vec![BoundaryChangeType::BeamEndRelease],
        1.0,
        BoundaryChangeTarget::LoadCase(1),
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(1))
        .unwrap();
    assert!(plan.filters(), "{plan:?}");
    assert_eq!(plan.removed.len(), 2, "{:?}", plan.removed);
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("Beam End Release switching applied")),
        "{:?}",
        plan.warnings
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let (dl_end, dl_mid) = beam_moments(&a.cases[0].result);
    assert!(dl_end < 1e-6 * p * l, "DL pinned M_end {dl_end}");
    assert!(
        (dl_mid - p * l / 4.0).abs() < 1e-6 * p * l,
        "DL M_mid {dl_mid} vs {}",
        p * l / 4.0
    );
    let (ll_end, ll_mid) = beam_moments(&a.cases[1].result);
    assert!(
        (ll_end - p * l / 8.0).abs() < 1e-6 * p * l,
        "LL rigid M_end {ll_end} vs {}",
        p * l / 8.0
    );
    assert!(
        (ll_mid - p * l / 8.0).abs() < 1e-6 * p * l,
        "LL M_mid {ll_mid}"
    );
    // The original model keeps its releases (clone-only change).
    assert_eq!(
        m.member_releases(m.members()[0].id).unwrap()[1],
        EndFixity::Pin
    );
}

#[test]
fn unchecked_release_type_keeps_releases() {
    // Regression: a set that does not check Beam End Release
    // leaves the releases as defined (no stages → no baseline
    // removal either).
    let p = 100.0e3;
    let mut m = released_end_beam(p);
    assign_set(
        &mut m,
        vec!["PERM"],
        vec![BoundaryChangeType::PointSpring],
        1.0,
        BoundaryChangeTarget::LoadCase(1),
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(1))
        .unwrap();
    assert!(!plan.filters(), "{plan:?}");
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let (ll_end, ll_mid) = beam_moments(&a.cases[1].result);
    assert!(ll_end < 1e-6 * p * 10.0, "M_end {ll_end}");
    assert!((ll_mid - p * 10.0 / 4.0).abs() < 1e-6 * p * 10.0);
}

#[test]
fn postcs_baseline_release_not_reactivated_by_set() {
    // Internal hinge at midspan (member 0 j-end ry pin, mid node
    // in TEMP; end supports in PERM), TEMP deactivated in the
    // final stage: the PostCS baseline removes the release even
    // unchecked, and a set naming TEMP with the type checked
    // cannot reactivate it.  Closed forms (L = 10, midspan P):
    // hinged midspan M_end = PL/4 (two fixed–pinned halves),
    // rigid M_end = PL/8.
    let p = 100.0e3;
    let mut m = EditModel::new();
    let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
    let n1 = m.add_node(5.0, 0.0, 0.0).unwrap();
    let n2 = m.add_node(10.0, 0.0, 0.0).unwrap();
    let e0 = m.add_member(n0, n1).unwrap();
    let e1 = m.add_member(n1, n2).unwrap();
    for e in [e0, e1] {
        m.set_member_section(e, 2.0e11, 8.0e10, 0.01, 1.0e-4, 1.0e-4, 1.0e-5)
            .unwrap();
    }
    let mut releases = [EndFixity::Rigid; 6];
    releases[4] = EndFixity::Pin; // j-end ry
    m.set_member_releases(e0, releases).unwrap();
    for n in [n0, n2] {
        m.set_support(n, SupportSpec::fixed()).unwrap();
    }
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    m.edit_loads(|l| {
        l.stage.boundary_groups = vec![
            NamedGroup {
                name: "PERM".into(),
                ids: vec![n0.0, n2.0],
            },
            NamedGroup {
                name: "TEMP".into(),
                ids: vec![n1.0],
            },
        ];
        l.stage.control.creep = false;
        l.stage.control.shrinkage = false;
        l.stage.load_groups = vec![LoadGroup {
            name: "DL".into(),
            cases: vec![0],
        }];
        let mut cs1 = stage("CS1");
        cs1.boundaries_on = vec!["PERM".into(), "TEMP".into()];
        cs1.loads_on = vec!["DL".into()];
        let mut cs2 = stage("CS2");
        cs2.boundaries_off = vec!["TEMP".into()];
        l.stage.stages = vec![cs1, cs2];
    })
    .unwrap();
    // Unchecked, no assignment: baseline alone removes it.
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(
        plan.removed.iter().any(|r| r.contains("beam end release")),
        "{:?}",
        plan.removed
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let (end, _) = beam_moments(&a.cases[0].result);
    assert!(
        (end - p * 10.0 / 8.0).abs() < 1e-6 * p * 10.0,
        "PostCS rigid M_end {end} vs {}",
        p * 10.0 / 8.0
    );
    // Checked set naming TEMP: still rigid, named warning.
    assign_set(
        &mut m,
        vec!["TEMP"],
        vec![BoundaryChangeType::BeamEndRelease],
        1.0,
        BoundaryChangeTarget::LoadCase(0),
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(
        plan.removed.iter().any(|r| r.contains("beam end release")),
        "{:?}",
        plan.removed
    );
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("cannot reactivate")),
        "{:?}",
        plan.warnings
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let (end, _) = beam_moments(&a.cases[0].result);
    assert!(
        (end - p * 10.0 / 8.0).abs() < 1e-6 * p * 10.0,
        "set must not reactivate the hinge: M_end {end}"
    );
}

#[test]
fn plate_end_release_switching_by_edge_corner_groups() {
    // Quad plate, edge 1 (a–b) released.  a/b in TEMP, c/d in
    // PERM: a PERM-only set checking Plate End Release removes
    // the edge release in the clone; a TEMP set keeps it.
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(3.0, 0.0, 0.0).unwrap();
    let c = m.add_node(3.0, 3.0, 0.0).unwrap();
    let d = m.add_node(0.0, 3.0, 0.0).unwrap();
    let plate = m.add_plate(&[a, b, c, d]).unwrap();
    m.set_plate_edge_releases(plate, [true, false, false, false])
        .unwrap();
    m.edit_loads(|l| {
        l.stage.boundary_groups = vec![
            NamedGroup {
                name: "PERM".into(),
                ids: vec![c.0, d.0],
            },
            NamedGroup {
                name: "TEMP".into(),
                ids: vec![a.0, b.0],
            },
        ];
    })
    .unwrap();
    assign_set(
        &mut m,
        vec!["PERM"],
        vec![BoundaryChangeType::PlateEndRelease],
        1.0,
        BoundaryChangeTarget::LoadCase(0),
    );
    let (filtered, plan) = m
        .boundary_change_model(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(plan.filters(), "{plan:?}");
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("Plate End Release switching applied")),
        "{:?}",
        plan.warnings
    );
    let f = filtered.expect("edge release removed");
    assert_eq!(f.plate_edge_releases(plate), Some([false; 4]));
    // Original untouched.
    assert_eq!(
        m.plate_edge_releases(plate),
        Some([true, false, false, false])
    );
    // Set naming the edge's own group keeps the release.
    assign_set(
        &mut m,
        vec!["TEMP"],
        vec![BoundaryChangeType::PlateEndRelease],
        1.0,
        BoundaryChangeTarget::LoadCase(0),
    );
    let (filtered, plan) = m
        .boundary_change_model(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(!plan.filters(), "{plan:?}");
    assert!(filtered.is_none());
}

#[test]
fn beam_end_offset_zeroing_matches_rigid_zone_closed_form() {
    // Cantilever L = 4, i-end rigid zone a = 1, tip load P:
    // δ = P(L−a)³/(3EI) with the offset, PL³/(3EI) zeroed.
    use crate::boundary::{EndOffset, OffsetCoord};
    let p = 10.0e3;
    let (e, i) = (2.0e11, 1.0e-4);
    let mut m = EditModel::new();
    let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
    let n1 = m.add_node(4.0, 0.0, 0.0).unwrap();
    let mem = m.add_member(n0, n1).unwrap();
    m.set_member_section(mem, e, 8.0e10, 0.01, i, i, 1.0e-5)
        .unwrap();
    m.set_support(n0, SupportSpec::fixed()).unwrap();
    m.edit_boundary(|b| {
        b.end_offsets.push(EndOffset {
            member: mem.0,
            coord: OffsetCoord::Element,
            i: [1.0, 0.0, 0.0],
            j: [0.0; 3],
        })
    })
    .unwrap();
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    let ll = m.add_load_case("LL").unwrap();
    m.set_active_case(ll).unwrap();
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    m.set_active_case(LoadCaseId(0)).unwrap();
    m.edit_loads(|l| {
        l.stage.boundary_groups = vec![
            NamedGroup {
                name: "PERM".into(),
                ids: vec![n1.0],
            },
            NamedGroup {
                name: "TEMP".into(),
                ids: vec![n0.0],
            },
        ];
    })
    .unwrap();
    assign_set(
        &mut m,
        vec!["PERM"],
        vec![BoundaryChangeType::BeamEndOffset],
        1.0,
        BoundaryChangeTarget::LoadCase(1),
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let dl = a.cases[0].result.displacements[8].abs();
    let llr = a.cases[1].result.displacements[8].abs();
    let want_offset = p * 27.0 / (3.0 * e * i);
    let want_zeroed = p * 64.0 / (3.0 * e * i);
    assert!(
        (dl - want_offset).abs() < 1e-6 * want_offset,
        "DL δ {dl} vs {want_offset}"
    );
    assert!(
        (llr - want_zeroed).abs() < 1e-6 * want_zeroed,
        "LL δ {llr} vs {want_zeroed}"
    );
    assert_eq!(m.boundary().end_offsets.len(), 1, "original kept");
}

#[test]
fn stiffness_reduction_deflection_inverse_to_factor() {
    // Simply supported beam (pinned ends + torsion restraint),
    // midspan P: δ = PL³/(48EI); factor 0.5 on both members
    // (all nodes in the set group) doubles δ.  The shared
    // material library is not polluted: the clone carries one
    // extra scaled material, the original keeps its values.
    let p = 100.0e3;
    let (e, i, l) = (2.0e11, 1.0e-4, 10.0);
    let mut m = EditModel::new();
    let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
    let n1 = m.add_node(5.0, 0.0, 0.0).unwrap();
    let n2 = m.add_node(10.0, 0.0, 0.0).unwrap();
    let e0 = m.add_member(n0, n1).unwrap();
    let e1 = m.add_member(n1, n2).unwrap();
    for mem in [e0, e1] {
        m.set_member_section(mem, e, 8.0e10, 0.01, i, i, 1.0e-5)
            .unwrap();
    }
    let mat = m
        .add_material(crate::properties::MaterialProp::user(
            crate::properties::MaterialId(0),
            "BC-TEST",
            e,
            0.25,
            7850.0,
        ))
        .unwrap();
    // Material G = E/(2(1+ν)) = 8e10 matches the section values.
    m.assign_properties(&[e0, e1], Some(mat), None).unwrap();
    for n in [n0, n2] {
        m.set_support(
            n,
            SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), Some(0.0), None, None]),
        )
        .unwrap();
    }
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    let ll = m.add_load_case("LL").unwrap();
    m.set_active_case(ll).unwrap();
    m.set_nodal_load(
        n1,
        NodalLoadSpec {
            fz: -p,
            ..Default::default()
        },
    )
    .unwrap();
    m.set_active_case(LoadCaseId(0)).unwrap();
    m.edit_loads(|l| {
        l.stage.boundary_groups = vec![NamedGroup {
            name: "ALL".into(),
            ids: vec![n0.0, n1.0, n2.0],
        }];
    })
    .unwrap();
    assign_set(
        &mut m,
        vec!["ALL"],
        vec![BoundaryChangeType::StiffnessReduction],
        0.5,
        BoundaryChangeTarget::LoadCase(1),
    );
    let (filtered, plan) = m
        .boundary_change_model(&BoundaryChangeTarget::LoadCase(1))
        .unwrap();
    assert!(plan.filters(), "{plan:?}");
    assert_eq!(plan.stiffness_reductions.len(), 2, "{plan:?}");
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("Stiffness Reduction switching applied")),
        "{:?}",
        plan.warnings
    );
    let f = filtered.expect("stiffness scaled");
    assert_eq!(f.materials().len(), m.materials().len() + 1);
    assert_eq!(f.member_section(e0).unwrap().E(), e * 0.5);
    assert_eq!(f.member_section(e0).unwrap().G(), 8.0e10 * 0.5);
    // Original model and library untouched.
    assert_eq!(m.member_section(e0).unwrap().E(), e);
    assert_eq!(m.material(mat).unwrap().e, e);
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let dl = a.cases[0].result.displacements[8].abs();
    let llr = a.cases[1].result.displacements[8].abs();
    let want = p * l * l * l / (48.0 * e * i);
    assert!((dl - want).abs() < 1e-6 * want, "DL δ {dl} vs {want}");
    assert!(
        (llr - 2.0 * want).abs() < 1e-6 * want,
        "LL δ {llr} vs {}",
        2.0 * want
    );
}

#[test]
fn stiffness_reduction_product_and_factor_one_noop() {
    // Two sets at 0.5 compose by product (0.25); a checked set
    // at factor 1.0 changes nothing and does not warn.
    let mut m = beam_with_temp_pier(1.0e3);
    m.edit_loads(|l| {
        let set = |name: &str, factor: f64| BoundaryChangeSet {
            name: name.into(),
            boundary_groups: vec!["PERM".into(), "TEMP".into()],
            types: vec![BoundaryChangeType::StiffnessReduction],
            stiffness_reduction_factor: factor,
        };
        l.cs_ps.boundary_changes = vec![set("A", 0.5), set("B", 0.5)];
        l.cs_ps.boundary_assignments = ["A", "B"]
            .iter()
            .map(|name| BoundaryChangeAssignment {
                set: name.to_string(),
                target: BoundaryChangeTarget::LoadCase(0),
                enabled: true,
            })
            .collect();
    })
    .unwrap();
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert_eq!(plan.stiffness_reductions.len(), 2, "{plan:?}");
    assert!(
        plan.stiffness_reductions
            .iter()
            .all(|(_, f)| (*f - 0.25).abs() < 1e-12),
        "{:?}",
        plan.stiffness_reductions
    );
    assign_set(
        &mut m,
        vec!["PERM"],
        vec![BoundaryChangeType::StiffnessReduction],
        1.0,
        BoundaryChangeTarget::LoadCase(0),
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(!plan.filters(), "{plan:?}");
    assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
}

// ── CSb analysis hooks ─────────────────────────────────────────────

#[test]
fn analysis_hook_coverage_and_unhooked_reasons() {
    for code in [
        "eigen",
        "response_spectrum",
        "moving_load",
        "buckling",
        "p_delta",
        "time_history",
        "pushover",
        "nonlinear",
    ] {
        assert!(analysis_solver_hooked(code), "{code}");
        assert!(unhooked_analysis_reason(code).is_none(), "{code}");
    }
    for code in ["construction_stage", "settlement"] {
        assert!(!analysis_solver_hooked(code), "{code}");
        assert!(unhooked_analysis_reason(code).is_some(), "{code}");
    }
    // The plan warning names the reason.
    let mut m = beam_with_temp_pier(1.0e3);
    assign_set(
        &mut m,
        vec!["PERM"],
        vec![BoundaryChangeType::Support],
        1.0,
        BoundaryChangeTarget::Analysis("settlement".into()),
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::Analysis("settlement".into()))
        .unwrap();
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("no separate settlement solver entry")),
        "{:?}",
        plan.warnings
    );
    // Helper semantics: no assignment → None (original solves);
    // assignment present → governed clone with assignments
    // cleared, even when nothing changes.
    let (none_model, _) = m.boundary_change_analysis_model("buckling").unwrap();
    assert!(none_model.is_none());
    assign_set(
        &mut m,
        vec!["PERM", "TEMP"],
        vec![BoundaryChangeType::Support],
        1.0,
        BoundaryChangeTarget::Analysis("buckling".into()),
    );
    let (some_model, plan) = m.boundary_change_analysis_model("buckling").unwrap();
    assert!(!plan.filters(), "{plan:?}");
    let governed = some_model.expect("assignment governs");
    assert!(governed.loads().cs_ps.boundary_assignments.is_empty());
}

#[test]
fn buckling_hook_removes_temp_lateral_support() {
    // Column 2×5 m, axial reference P, mid lateral support in
    // TEMP.  Without a buckling assignment λ ≈ 4π²EI/(PL²)
    // (half-length); a PERM-only buckling assignment removes
    // the mid support → λ ≈ π²EI/(PL²).  An eigenvalue
    // assignment alone must not govern buckling.
    use crate::dynamics::{BucklingControl, BucklingTerm};
    let (e, i, p) = (2.0e11, 1.0e-4, 1.0e5);
    let build = |target: Option<&str>| {
        let mut m = EditModel::new();
        // Four segments so the FE buckling factor is close to
        // the closed form in both configurations.
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let nq1 = m.add_node(0.0, 0.0, 2.5).unwrap();
        let n1 = m.add_node(0.0, 0.0, 5.0).unwrap();
        let nq3 = m.add_node(0.0, 0.0, 7.5).unwrap();
        let n2 = m.add_node(0.0, 0.0, 10.0).unwrap();
        for (a, b) in [(n0, nq1), (nq1, n1), (n1, nq3), (nq3, n2)] {
            let mem = m.add_member(a, b).unwrap();
            m.set_member_section(mem, e, 8.0e10, 0.01, i, i, 1.0e-5)
                .unwrap();
        }
        m.set_support(
            n0,
            SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), None, None, Some(0.0)]),
        )
        .unwrap();
        m.set_support(
            n1,
            SupportSpec::custom([Some(0.0), Some(0.0), None, None, None, Some(0.0)]),
        )
        .unwrap();
        m.set_support(
            n2,
            SupportSpec::custom([Some(0.0), Some(0.0), None, None, None, Some(0.0)]),
        )
        .unwrap();
        m.set_nodal_load(
            n2,
            NodalLoadSpec {
                fz: -p,
                ..Default::default()
            },
        )
        .unwrap();
        m.edit_loads(|l| {
            l.stage.boundary_groups = vec![
                NamedGroup {
                    name: "PERM".into(),
                    ids: vec![n0.0, n2.0],
                },
                NamedGroup {
                    name: "TEMP".into(),
                    ids: vec![n1.0],
                },
            ];
            l.analysis.buckling = Some(BucklingControl {
                n_modes: 1,
                positive_only: true,
                terms: vec![BucklingTerm {
                    case: 0,
                    factor: 1.0,
                    constant: false,
                }],
            });
        })
        .unwrap();
        if let Some(code) = target {
            assign_set(
                &mut m,
                vec!["PERM"],
                vec![BoundaryChangeType::Support],
                1.0,
                BoundaryChangeTarget::Analysis(code.into()),
            );
        }
        m.run_dynamics(section_properties::SolverSelection::Auto, None)
            .unwrap()
            .buckling
            .unwrap()
            .factors[0]
    };
    let lambda_full = std::f64::consts::PI.powi(2) * e * i / (p * 100.0);
    let with_mid = build(None);
    let without_mid = build(Some("buckling"));
    let eigen_only = build(Some("eigen"));
    assert!(
        (without_mid / lambda_full - 1.0).abs() < 0.05,
        "buckling-assigned λ {without_mid} vs {lambda_full}"
    );
    assert!(
        (with_mid / without_mid - 4.0).abs() < 0.2,
        "mid support λ ratio {}",
        with_mid / without_mid
    );
    assert!(
        (eigen_only / with_mid - 1.0).abs() < 1e-9,
        "eigen assignment must not govern buckling: {eigen_only} vs {with_mid}"
    );
}

#[test]
fn time_history_pushover_nonlinear_hooks_apply_stiffness_reduction() {
    // A stiffness-reduction assignment (factor 0.25, every node
    // in the set group) governs each entry: softer response and
    // the switching note in the output warnings.
    use crate::analysis_round::{AnalysisRoundOutput, run_pushover, run_time_history};
    let soften = |m: &mut EditModel, code: &str| {
        let ids: Vec<u32> = m.nodes().iter().map(|n| n.id.0).collect();
        m.edit_loads(|l| {
            l.stage.boundary_groups = vec![NamedGroup {
                name: "ALL".into(),
                ids,
            }];
        })
        .unwrap();
        assign_set(
            m,
            vec!["ALL"],
            vec![BoundaryChangeType::StiffnessReduction],
            0.25,
            BoundaryChangeTarget::Analysis(code.into()),
        );
    };
    // Time history on the portal frame.
    let mut m = crate::model::build_portal_edit();
    m.edit_loads(|d| d.analysis_round.th.duration = 2.0)
        .unwrap();
    let peak = |m: &EditModel| match run_time_history(m, None).unwrap() {
        AnalysisRoundOutput::TimeHistory { result, .. } => {
            (result.peak_disp, result.warnings.clone())
        }
        _ => panic!("wrong output"),
    };
    let (base_peak, _) = peak(&m);
    soften(&mut m, "time_history");
    let (soft_peak, warnings) = peak(&m);
    assert!(
        soft_peak > base_peak,
        "TH peak {soft_peak} vs base {base_peak}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("Stiffness Reduction switching applied")),
        "{warnings:?}"
    );
    // Pushover on the portal frame.
    let mut m = crate::model::build_portal_edit();
    m.edit_loads(|d| {
        d.analysis_round.pushover.target_disp = 0.05;
        d.analysis_round.pushover.steps = 20;
    })
    .unwrap();
    let shear = |m: &EditModel| match run_pushover(m).unwrap() {
        AnalysisRoundOutput::Pushover { result, .. } => {
            (result.peak_shear, result.warnings.clone())
        }
        _ => panic!("wrong output"),
    };
    let (base_shear, _) = shear(&m);
    soften(&mut m, "pushover");
    let (soft_shear, warnings) = shear(&m);
    assert!(
        soft_shear < base_shear,
        "pushover peak shear {soft_shear} vs base {base_shear}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("Stiffness Reduction switching applied")),
        "{warnings:?}"
    );
    // Nonlinear on the demo frame.
    let mut m = crate::nonlinear::nonlinear_demo();
    let base = crate::nonlinear::run_nonlinear(&m).unwrap();
    soften(&mut m, "nonlinear");
    let soft = crate::nonlinear::run_nonlinear(&m).unwrap();
    assert!(
        soft.peak_lambda < base.peak_lambda,
        "nonlinear peak λ {} vs base {}",
        soft.peak_lambda,
        base.peak_lambda
    );
    assert!(
        soft.warnings
            .iter()
            .any(|w| w.contains("Stiffness Reduction switching applied")),
        "{:?}",
        soft.warnings
    );
}

// ── CS closing gates: intersection formula + External identity ────

#[test]
fn spring_counted_once_under_stage_and_assignment_intersection() {
    // Negative benchmark for double counting: bar EA/L = 2e8 in
    // parallel with a point spring k = 2e8 at the loaded end.
    // The spring's group is stage-activated AND in the assigned
    // set with Point Spring checked (intersection semantics) —
    // it must enter exactly once: δ = P/(EA/L + k), spring
    // force = k·δ (not 2k·δ, δ ≠ P/(EA/L + 2k)).
    let p = 4.0e5;
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(10.0, 0.0, 0.0).unwrap();
    let e = m.add_member(a, b).unwrap();
    m.set_member_section(e, 2.0e11, 8.0e10, 0.01, 1.0e-9, 1.0e-9, 1.0e-9)
        .unwrap();
    m.set_support(a, SupportSpec::fixed()).unwrap();
    m.set_support(
        b,
        SupportSpec::custom([None, Some(0.0), Some(0.0), Some(0.0), Some(0.0), Some(0.0)]),
    )
    .unwrap();
    m.edit_boundary(|bd| {
        bd.point_springs.push(PointSpring {
            node: b.0,
            k: [2.0e8, 0.0, 0.0, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        });
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: p,
            ..Default::default()
        },
    )
    .unwrap();
    m.edit_loads(|l| {
        l.stage.boundary_groups = vec![NamedGroup {
            name: "SPR".into(),
            ids: vec![b.0],
        }];
        l.stage.control.creep = false;
        l.stage.control.shrinkage = false;
        l.stage.load_groups = vec![LoadGroup {
            name: "DL".into(),
            cases: vec![0],
        }];
        let mut cs1 = stage("CS1");
        cs1.boundaries_on = vec!["SPR".into()];
        cs1.loads_on = vec!["DL".into()];
        l.stage.stages = vec![cs1];
    })
    .unwrap();
    assign_set(
        &mut m,
        vec!["SPR"],
        vec![BoundaryChangeType::PointSpring],
        1.0,
        BoundaryChangeTarget::LoadCase(0),
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(
        !plan.filters(),
        "spring kept once, nothing removed: {plan:?}"
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &a.cases[0].result;
    let delta = r.displacements[6];
    let want = p / (2.0e8 + 2.0e8);
    assert!(
        (delta - want).abs() < 1e-9,
        "δ {delta} vs {want} (double-counted would be {})",
        p / (2.0e8 + 4.0e8)
    );
    // Equilibrium: fixed-end reaction + spring force = P, with
    // spring force exactly k·δ.
    let spring_f = 2.0e8 * delta;
    assert!(
        (r.reactions[0] - spring_f + p).abs() < 1e-6 * p,
        "reaction {} - spring {spring_f} + P {p}",
        r.reactions[0]
    );
}

#[test]
fn deactivated_group_postcs_matches_model_without_group() {
    // TEMP pier deactivated in the final stage and referenced by
    // an assignment: it does not participate in PostCS, the
    // assignment cannot reactivate it (named warning), and the
    // result equals — value by value — the same model built
    // without the pier support / group / stages / assignment.
    let p = 100.0e3;
    let mut m = beam_with_temp_pier(p);
    m.edit_loads(|l| {
        l.stage.load_groups = vec![LoadGroup {
            name: "DL".into(),
            cases: vec![0],
        }];
        let mut cs1 = stage("CS1");
        cs1.boundaries_on = vec!["PERM".into(), "TEMP".into()];
        cs1.loads_on = vec!["DL".into()];
        let mut cs2 = stage("CS2");
        cs2.boundaries_off = vec!["TEMP".into()];
        l.stage.stages = vec![cs1, cs2];
    })
    .unwrap();
    assign_set(
        &mut m,
        vec!["PERM", "TEMP"],
        vec![BoundaryChangeType::Support],
        1.0,
        BoundaryChangeTarget::LoadCase(0),
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("cannot reactivate")),
        "{:?}",
        plan.warnings
    );
    assert!(
        plan.warnings.iter().any(|w| w.contains("PostCS baseline")),
        "baseline removal must be named: {:?}",
        plan.warnings
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    // Reference: no mid support, no stages, no assignment.
    let mut reference = beam_with_temp_pier(p);
    let n1 = reference.nodes()[1].id;
    reference.clear_support(n1).unwrap();
    reference
        .edit_loads(|l| {
            l.stage.boundary_groups.retain(|g| g.name == "PERM");
        })
        .unwrap();
    let b = compute_analysis(&reference, SolverBackend::default()).unwrap();
    let (ra, rb) = (&a.cases[0].result, &b.cases[0].result);
    assert_eq!(ra.displacements, rb.displacements);
    assert_eq!(ra.reactions, rb.reactions);
    assert_eq!(ra.member_end_forces, rb.member_end_forces);
}

#[test]
fn unchecked_csb_types_value_identical_checked_switches() {
    // Releases defined and a stiffness factor set, but neither
    // type checked: the assigned case is value-identical to the
    // unassigned case and the unused factor warns in the
    // results.  Checking both types switches for real (actual
    // switching notes replace the unused-factor warning).
    let p = 100.0e3;
    let mut m = released_end_beam(p);
    assign_set(
        &mut m,
        vec!["PERM", "TEMP"],
        vec![BoundaryChangeType::PointSpring],
        0.5,
        BoundaryChangeTarget::LoadCase(1),
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert_eq!(
        a.cases[0].result.displacements,
        a.cases[1].result.displacements
    );
    assert_eq!(
        a.cases[0].result.member_end_forces,
        a.cases[1].result.member_end_forces
    );
    assert!(
        a.warnings.iter().any(|w| w.contains("has no effect")),
        "unused factor must warn in results: {:?}",
        a.warnings
    );
    assign_set(
        &mut m,
        vec!["PERM"],
        vec![
            BoundaryChangeType::BeamEndRelease,
            BoundaryChangeType::StiffnessReduction,
        ],
        0.5,
        BoundaryChangeTarget::LoadCase(1),
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert_ne!(
        a.cases[0].result.displacements,
        a.cases[1].result.displacements
    );
    assert!(
        a.warnings
            .iter()
            .any(|w| w.contains("Beam End Release switching applied")),
        "{:?}",
        a.warnings
    );
    assert!(
        !a.warnings.iter().any(|w| w.contains("has no effect")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn external_force_identity_under_combination_superposition() {
    // Combination = External PT case + LL axial load.  The
    // External contribution to the member force stays exactly
    // the specified pretension P (identity: N_combo = P +
    // N_LL, where N_LL is the LL-only increment), and the
    // combination equilibrates (reactions + spring force +
    // applied LL load residual zero).
    let (mut m, pt) = pretension_bar(true);
    let b = m.nodes()[1].id;
    let ll = m.add_load_case("LL").unwrap();
    m.set_active_case(ll).unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: 2.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    m.set_active_case(LoadCaseId(0)).unwrap();
    let combo = m.add_load_combination("PT+LL").unwrap();
    m.set_combination_terms(
        combo,
        vec![
            crate::edit_model::ComboTerm {
                case: pt,
                factor: 1.0,
            },
            crate::edit_model::ComboTerm {
                case: ll,
                factor: 1.0,
            },
        ],
    )
    .unwrap();
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    let axial =
        |r: &FrameAnalysisResult3D| 0.5 * (r.member_end_forces[0][6] - r.member_end_forces[0][0]);
    let r_ll = &a.cases.iter().find(|c| c.case == ll).unwrap().result;
    // LL increment closed form: δ = 2e5/(EA/L + k) = 5e-4,
    // ΔN = (EA/L)·δ = 1e5.
    assert!(
        (axial(r_ll) - 1.0e5).abs() < 1e-6 * 1.0e6,
        "ΔN {}",
        axial(r_ll)
    );
    let r_combo = &a
        .combinations
        .iter()
        .find(|c| c.combination == combo)
        .unwrap()
        .result;
    assert!(
        (axial(r_combo) - (1.0e6 + axial(r_ll))).abs() < 1e-6 * 1.0e6,
        "N_combo {} vs P + ΔN {}",
        axial(r_combo),
        1.0e6 + axial(r_ll)
    );
    // Equilibrium residual of the combination (x): fixed-end
    // reaction + spring force (−k·u_b) + applied LL load = 0.
    // The External pair itself is self-equilibrating.
    let residual = r_combo.reactions[0] - 2.0e8 * r_combo.displacements[6] + 2.0e5;
    assert!(residual.abs() < 1e-6 * 1.0e6, "residual {residual}");
}

#[test]
fn external_refusal_matrix_includes_combination_reference() {
    // P-Delta / buckling / Gap-Hook each refuse by name through
    // compute_analysis when a combination references the
    // External case (not only via the direct validator).
    for forbidden in ["p_delta", "buckling", "gap"] {
        let (mut m, pt) = pretension_bar(true);
        let combo = m.add_load_combination("USE-PT").unwrap();
        m.set_combination_terms(
            combo,
            vec![crate::edit_model::ComboTerm {
                case: pt,
                factor: 1.0,
            }],
        )
        .unwrap();
        m.edit_loads(|l| match forbidden {
            "p_delta" => l.analysis.p_delta = Some(crate::dynamics::PDeltaControl::default()),
            "buckling" => {
                l.analysis.buckling = Some(crate::dynamics::BucklingControl {
                    n_modes: 1,
                    positive_only: true,
                    terms: vec![crate::dynamics::BucklingTerm {
                        case: 0,
                        factor: 1.0,
                        constant: false,
                    }],
                })
            }
            _ => l.nonlinear.gaps.push(crate::nonlinear::GapDef {
                node_i: 1,
                node_j: 2,
                ..Default::default()
            }),
        })
        .unwrap();
        let err = compute_analysis(&m, SolverBackend::default())
            .err()
            .unwrap();
        let want = match forbidden {
            "p_delta" => "P-Delta",
            "buckling" => "buckling",
            _ => "Gap/Hook",
        };
        assert!(
            err.contains(want) && err.contains("External Type"),
            "{forbidden}: {err}"
        );
    }
}
