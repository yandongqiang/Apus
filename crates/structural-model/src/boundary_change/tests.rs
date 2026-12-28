//! CSa group-2 benchmarks: temporary-pier removal reaction
//! release, stress-free support fit, PostCS final-stage boundary
//! state, Boundary Change switching of the core types, deferred-kind
//! warnings, one-way neighbour warning, External Type force-pair
//! equilibrium and its named refusals.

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
fn boundary_change_kind_selection_and_deferred_warning() {
    // Checking only PointSpring on the set leaves the TEMP support
    // in place (unchecked types apply as defined); checking a
    // deferred type warns by name and switches nothing.
    let p = 100.0e3;
    let mut m = beam_with_temp_pier(p);
    assign_perm_only(
        &mut m,
        0,
        vec![
            BoundaryChangeType::PointSpring,
            BoundaryChangeType::StiffnessReduction,
            BoundaryChangeType::BeamEndRelease,
        ],
    );
    let plan = m
        .boundary_change_plan(&BoundaryChangeTarget::LoadCase(0))
        .unwrap();
    assert!(!plan.filters(), "support not selected: {plan:?}");
    assert_eq!(plan.warnings.len(), 2, "{:?}", plan.warnings);
    assert!(
        plan.warnings
            .iter()
            .all(|w| w.contains("not yet effective"))
    );
    let a = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert!((a.cases[0].result.reactions[8] - p).abs() < 1e-6 * p);
    assert_eq!(a.warnings.len(), 2, "{:?}", a.warnings);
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
