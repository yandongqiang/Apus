//! V2b Rigid constraint-force benchmarks (hand-checkable): partial
//! mask (`—` = `None`, never 0), general-link Rigid, linear
//! constraint multiplier with equation, slave local axes rotated to
//! global, Add-combination superposition with envelope clearing,
//! and identity validation catching drift.

use super::*;
use crate::app_state::{SolverBackend, compute_analysis};
use crate::boundary::{
    GeneralLink, GeneralLinkKind, GeneralLinkProperty, LinearConstraint, LinearConstraintTerm,
    NodeAxes, PointSpring, RigidLink, SpringKind,
};
use crate::edit_model::{ComboTerm, NodalLoadSpec, NodeId, SupportSpec};

const K: f64 = 1.0e7;

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

/// Fixed anchor + free node joined by a negligible member; `free`
/// lists the unrestrained DOFs of the second node.
fn anchor_and_node(free: [bool; 6]) -> (EditModel, NodeId, NodeId) {
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(1.0, 0.0, 0.0).unwrap();
    let e = m.add_member(a, b).unwrap();
    m.set_member_section(e, 2.0e11, 8.0e10, 1e-12, 1e-14, 1e-14, 1e-14)
        .unwrap();
    m.set_support(a, SupportSpec::fixed()).unwrap();
    let dofs = free.map(|f| if f { None } else { Some(0.0) });
    m.set_support(b, SupportSpec::custom(dofs)).unwrap();
    (m, a, b)
}

fn rows(an: &crate::app_state::AnalysisResult) -> &[RigidForceRow] {
    &an.rigid_forces.cases[0].rows
}

#[test]
fn rigid_link_partial_mask_uncoupled_is_none_not_zero() {
    // Master fixed, rigid link coupling DX only, spring + load at
    // the slave: u_slave = 0, constraint force FX = −100 kN on the
    // slave; every uncoupled DOF is None (shown —, never 0).
    let (mut m, a, b) = anchor_and_node([true, false, false, false, false, false]);
    m.edit_boundary(|d| {
        d.point_springs.push(PointSpring {
            node: b.0,
            k: [K, 0.0, 0.0, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        });
        d.rigid_links.push(RigidLink {
            master: a.0,
            slaves: vec![b.0],
            dofs: [true, false, false, false, false, false],
        });
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: 1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert!(an.rigid_forces.has_defs);
    let r = &rows(&an)[0];
    assert_eq!(r.class, RigidForceClass::RigidLink);
    assert_eq!((r.master, r.slave), (Some(a.0), b.0));
    assert_eq!(r.detail, "DX");
    assert!(rel(r.force[0].unwrap(), -1.0e5) < 1e-9, "{:?}", r.force);
    assert!(r.force[1..].iter().all(|f| f.is_none()), "{:?}", r.force);
    // Master reaction already includes the constraint force:
    // external balance is load + reaction, no double count.
    let reac = an.cases[0].result.reactions[0];
    assert!(
        rel(1.0e5 + reac, 0.0) < 1e-6 || (1.0e5 + reac).abs() < 1.0,
        "reac {reac}"
    );
}

#[test]
fn general_link_rigid_and_linear_constraint_rows() {
    // GL Rigid (DX) master fixed: FX = −100 kN at the slave.
    let (mut m, a, b) = anchor_and_node([true, false, false, false, false, false]);
    m.edit_boundary(|d| {
        d.general_link_properties.push(GeneralLinkProperty {
            id: 1,
            name: "GL-R".into(),
            kind: GeneralLinkKind::Rigid,
            k: [0.0; 6],
            dofs: [true, false, false, false, false, false],
        });
        d.general_links.push(GeneralLink {
            id: 7,
            node_i: a.0,
            node_j: b.0,
            property_id: 1,
            ref_vec: [0.0, 0.0, 1.0],
        });
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: 1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &rows(&an)[0];
    assert_eq!(r.class, RigidForceClass::GeneralLinkRigid);
    assert_eq!((r.id, r.name.as_str()), (7, "GL-R"));
    assert!(rel(r.force[0].unwrap(), -1.0e5) < 1e-9);

    // Linear constraint u_b.DX = 2·u_a.DX with both nodes on springs
    // (solver benchmark): multiplier −20 kN in the DX column, the
    // equation carried in-row, other DOFs None.
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(1.0, 0.0, 0.0).unwrap();
    for n in [a, b] {
        let dofs = [None, Some(0.0), Some(0.0), Some(0.0), Some(0.0), Some(0.0)];
        m.set_support(n, SupportSpec::custom(dofs)).unwrap();
    }
    m.edit_boundary(|d| {
        for n in [a, b] {
            d.point_springs.push(PointSpring {
                node: n.0,
                k: [K, 0.0, 0.0, 0.0, 0.0, 0.0],
                kind: SpringKind::Linear,
            });
        }
        d.linear_constraints.push(LinearConstraint {
            id: 3,
            slave_node: b.0,
            slave_dof: 0,
            terms: vec![LinearConstraintTerm {
                node: a.0,
                dof: 0,
                coeff: 2.0,
            }],
            ..Default::default()
        });
        d.next_linear_constraint_id = 4;
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: 1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &rows(&an)[0];
    assert_eq!(r.class, RigidForceClass::LinearConstraint);
    assert_eq!((r.id, r.master, r.slave), (3, None, b.0));
    assert!(r.detail.contains("= 2"), "equation: {}", r.detail);
    assert!(rel(r.force[0].unwrap(), -2.0e4) < 1e-9, "{:?}", r.force);
    assert!(r.force[1..].iter().all(|f| f.is_none()));
}

#[test]
fn slave_local_axes_rotate_to_global() {
    // Slave local x = global +Y (alphaZ = 90°), rigid link coupling
    // all DOFs to the fixed master, nodal load Fx = +100 kN in the
    // slave node frame (= global +Y): multiplier −100 kN in local
    // x, reported in global axes as FY = −100 kN, FX = 0 (coupled,
    // so Some).
    let (mut m, a, b) = anchor_and_node([true; 6]);
    m.edit_boundary(|d| {
        d.node_axes.push(NodeAxes {
            node: b.0,
            angles_deg: [0.0, 0.0, 90.0],
        });
        d.rigid_links.push(RigidLink {
            master: a.0,
            slaves: vec![b.0],
            dofs: [true; 6],
        });
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: 1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &rows(&an)[0];
    assert!(r.slave_local_axes);
    assert!(r.force[0].unwrap().abs() < 1e-6, "FX {:?}", r.force);
    assert!(rel(r.force[1].unwrap(), -1.0e5) < 1e-9, "FY {:?}", r.force);
    assert!(
        r.force[2..]
            .iter()
            .all(|f| f.is_some_and(|v| v.abs() < 1e-6))
    );
}

#[test]
fn add_combination_superposes_and_envelope_cleared() {
    // Rigid DX to fixed master; case 1 FX load +100 kN (force
    // −100), case 2 −40 kN (force +40): Add = −60 kN, envelope
    // cleared (None, note row in the table).
    let (mut m, a, b) = anchor_and_node([true, false, false, false, false, false]);
    m.edit_boundary(|d| {
        d.rigid_links.push(RigidLink {
            master: a.0,
            slaves: vec![b.0],
            dofs: [true, false, false, false, false, false],
        });
    })
    .unwrap();
    let case1 = m.load_cases()[0].id;
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: 1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let case2 = m.add_load_case("Back").unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: -4.0e4,
            ..Default::default()
        },
    )
    .unwrap();
    let add = m.add_load_combination("ADD").unwrap();
    m.set_combination_terms(
        add,
        vec![
            ComboTerm {
                case: case1,
                factor: 1.0,
            },
            ComboTerm {
                case: case2,
                factor: 1.0,
            },
        ],
    )
    .unwrap();
    let env = m.add_load_combination("ENV").unwrap();
    m.set_combination_terms(
        env,
        vec![ComboTerm {
            case: case1,
            factor: 1.0,
        }],
    )
    .unwrap();
    m.edit_loads(|l| {
        l.combos.push(crate::loads::ComboExt {
            combo: env.0,
            kind: crate::loads::ComboKind::EnvelopeMax,
            sub: Vec::new(),
            dyn_terms: Vec::new(),
        });
    })
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let rep = &an.rigid_forces;
    assert!(rel(rep.cases[0].rows[0].force[0].unwrap(), -1.0e5) < 1e-9);
    assert!(rel(rep.cases[1].rows[0].force[0].unwrap(), 4.0e4) < 1e-9);
    let combo = rep
        .combos
        .iter()
        .find(|(id, _)| *id == add.0)
        .and_then(|(_, r)| r.as_ref())
        .expect("add combo rows");
    assert!(rel(combo[0].force[0].unwrap(), -6.0e4) < 1e-9);
    assert!(
        combo[0].force[1].is_none(),
        "uncoupled stays None in combos"
    );
    let env_rows = rep
        .combos
        .iter()
        .find(|(id, _)| *id == env.0)
        .map(|(_, r)| r);
    assert_eq!(env_rows, Some(&None), "envelope cleared");
}

#[test]
fn identity_drift_is_an_error_not_a_mislabel() {
    // Solver rows that do not match the registry (wrong slave /
    // missing row / unclaimed owner) must error.
    let (mut m, a, b) = anchor_and_node([true, false, false, false, false, false]);
    m.edit_boundary(|d| {
        d.rigid_links.push(RigidLink {
            master: a.0,
            slaves: vec![b.0],
            dofs: [true, false, false, false, false, false],
        });
    })
    .unwrap();
    let identity = m.spring_link_identity(&[], &[]).unwrap();
    let fm = m.to_frame_model().unwrap();
    let good = vec![ConstraintForce3D {
        slave_node: 1,
        slave_dof: 0,
        owner: ConstraintOwner::RigidLink(0),
        force: -1.0,
    }];
    assert!(recover_rows(&m, &identity, &fm, &good).is_ok());
    // Missing row.
    assert!(recover_rows(&m, &identity, &fm, &[]).is_err());
    // Wrong slave node.
    let mut bad = good.clone();
    bad[0].slave_node = 0;
    assert!(recover_rows(&m, &identity, &fm, &bad).is_err());
    // Unclaimed owner.
    let mut bad = good.clone();
    bad.push(ConstraintForce3D {
        slave_node: 1,
        slave_dof: 1,
        owner: ConstraintOwner::RigidLink(9),
        force: 1.0,
    });
    assert!(recover_rows(&m, &identity, &fm, &bad).is_err());
}
