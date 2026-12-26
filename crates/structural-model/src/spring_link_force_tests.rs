//! V2a spring / link force benchmarks (hand-checkable): point /
//! general spring and elastic / general link / device forces,
//! inactive-component exact zeroing, support + spring same-node
//! reconciliation, identity validation catching assembly drift,
//! Add-combination superposition with `mixed` status and envelope
//! clearing.

use super::*;
use crate::app_state::{SolverBackend, compute_analysis};
use crate::boundary::{
    ElasticLink, GeneralLink, GeneralLinkKind, GeneralLinkProperty, GeneralSpring, PointSpring,
    SeismicDevice, SpringKind,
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

fn rows(an: &crate::app_state::AnalysisResult) -> &[SpringLinkForceRow] {
    &an.spring_link_forces.cases[0].rows
}

#[test]
fn hand_point_spring_and_elastic_link_forces() {
    // Point spring SDz k=1e7, P=100 kN down: uz=-10 mm, Fz=+100 kN
    // on the node (F=-K*u).
    let (mut m, _a, b) = anchor_and_node([false, false, true, false, false, false]);
    m.edit_boundary(|d| {
        d.point_springs.push(PointSpring {
            node: b.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        })
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fz: -1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &rows(&an)[0];
    assert_eq!(r.class, SpringLinkClass::PointSpring);
    assert_eq!(r.node_i, b.0);
    assert!(rel(r.deform[2], -0.01) < 1e-6, "uz {}", r.deform[2]);
    assert!(rel(r.force[2], 1.0e5) < 1e-6, "Fz {}", r.force[2]);
    assert_eq!(r.status(), "active");

    // Elastic link SDx k=2e7 along x, P=100 kN in +x at j:
    // delta_x = ux_j = 5 mm, Fx = k*delta = +100 kN (tension +).
    let (mut m, a, b) = anchor_and_node([true, false, false, false, false, false]);
    m.edit_boundary(|d| {
        d.elastic_links.push(ElasticLink {
            id: 1,
            node_i: a.0,
            node_j: b.0,
            k: [2.0 * K, 0.0, 0.0, 0.0, 0.0, 0.0],
            ref_vec: [0.0, 0.0, 1.0],
            kind: SpringKind::Linear,
        })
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
    assert_eq!(r.class, SpringLinkClass::ElasticLink);
    assert_eq!((r.id, r.node_i, r.node_j), (1, a.0, Some(b.0)));
    assert!(rel(r.deform[0], 0.005) < 1e-6, "delta {}", r.deform[0]);
    assert!(rel(r.force[0], 1.0e5) < 1e-6, "Fx {}", r.force[0]);
}

#[test]
fn general_spring_coupling_and_general_link_and_device() {
    // General spring with coupling K[2][2]=1e7, K[2][4]=K[4][2]=2e6:
    // prescribed uz via load; F = -K*u row-wise.
    let (mut m, _a, b) = anchor_and_node([false, false, true, false, true, false]);
    let mut k = [[0.0; 6]; 6];
    k[2][2] = K;
    k[2][4] = 2.0e6;
    k[4][2] = 2.0e6;
    k[4][4] = 5.0e6;
    m.edit_boundary(|d| {
        d.general_springs.push(GeneralSpring {
            node: b.0,
            k,
            kind: SpringKind::Linear,
        })
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fz: -1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &rows(&an)[0];
    assert_eq!(r.class, SpringLinkClass::GeneralSpring);
    // Equilibrium: spring force on node balances the load in z and
    // is self-balanced in ry (no applied moment).
    assert!(rel(r.force[2], 1.0e5) < 1e-6, "Fz {}", r.force[2]);
    assert!(r.force[4].abs() < 1e-3, "My {}", r.force[4]);
    // Hand check F = -K*u with the reported deform.
    let expect_z = -(k[2][2] * r.deform[2] + k[2][4] * r.deform[4]);
    assert!(rel(r.force[2], expect_z) < 1e-12);

    // General link (Comp.-only property) in compression + seismic
    // device equivalent-linear row.
    let (mut m, a, b) = anchor_and_node([true, false, false, false, false, false]);
    m.edit_boundary(|d| {
        d.general_link_properties.push(GeneralLinkProperty {
            id: 1,
            name: "GL-C".into(),
            kind: GeneralLinkKind::CompressionOnly,
            k: [K, 0.0, 0.0, 0.0, 0.0, 0.0],
            dofs: [true; 6],
        });
        d.general_links.push(GeneralLink {
            id: 7,
            node_i: a.0,
            node_j: b.0,
            property_id: 1,
            ref_vec: [0.0, 0.0, 1.0],
        });
        d.seismic_devices.push(SeismicDevice {
            id: 3,
            node_i: a.0,
            node_j: b.0,
            ..Default::default()
        });
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fx: -1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let gl = rows(&an)
        .iter()
        .find(|r| r.class == SpringLinkClass::GeneralLink)
        .expect("general link row");
    assert_eq!((gl.id, gl.name.as_str()), (7, "GL-C"));
    assert_eq!(gl.type_label, "Comp.-only");
    // Compression: delta_x < 0, Fx = k*delta < 0, active.
    assert!(gl.deform[0] < 0.0 && gl.force[0] < 0.0);
    assert!(rel(gl.force[0], K * gl.deform[0]) < 1e-12);
    assert_eq!(gl.status(), "active");
    let dev = rows(&an)
        .iter()
        .find(|r| r.class == SpringLinkClass::SeismicDevice)
        .expect("device row");
    assert_eq!(dev.id, 3);
    assert!(dev.type_label.contains("Equivalent-linear"));
    // Device + GL together balance the applied load (link forces
    // tension-positive: sum of Fx = applied Fx at j, sign per
    // F = k*delta with delta<0 in compression).
    assert!(
        rel(gl.force[0] + dev.force[0], -1.0e5) < 1e-6,
        "GL {} + device {} vs load",
        gl.force[0],
        dev.force[0]
    );
}

#[test]
fn inactive_components_exactly_zero_and_status() {
    // Linear + compression-only SDz springs in parallel, uplift
    // load: the comp-only spring releases and reports exactly 0.
    let (mut m, _a, b) = anchor_and_node([false, false, true, false, false, false]);
    m.edit_boundary(|d| {
        d.point_springs.push(PointSpring {
            node: b.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        });
        d.point_springs.push(PointSpring {
            node: b.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::CompressionOnly,
        });
    })
    .unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fz: 1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert!(an.spring_link_forces.iterated);
    let lin = &rows(&an)[0];
    let comp = &rows(&an)[1];
    // 1e-5: the released spring keeps slack stiffness (1e-6 x k).
    assert!(
        rel(lin.force[2], -1.0e5) < 1e-5,
        "linear Fz {}",
        lin.force[2]
    );
    assert_eq!(comp.force[2], 0.0, "released force exactly zero");
    assert_eq!(comp.status(), "released");
    assert!(comp.deform[2] > 0.0, "uplift deform still reported");

    // Switch off: same model analysed bidirectionally, labelled.
    let (mut m2, _a, b2) = anchor_and_node([false, false, true, false, false, false]);
    m2.edit_boundary(|d| {
        d.point_springs.push(PointSpring {
            node: b2.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::CompressionOnly,
        });
        d.point_springs.push(PointSpring {
            node: b2.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        });
        d.one_way_control.enabled = false;
    })
    .unwrap();
    m2.set_nodal_load(
        b2,
        NodalLoadSpec {
            fz: 1.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let an2 = compute_analysis(&m2, SolverBackend::default()).unwrap();
    assert!(an2.spring_link_forces.switch_off);
    let comp2 = &rows(&an2)[0];
    assert_eq!(comp2.status(), "bidirectional (partial)");
    assert!(comp2.force[2] < 0.0, "bidirectional force recovered");
}

#[test]
fn support_and_spring_same_node_reconciliation() {
    // Node b: Uz supported with prescribed settlement +10 mm and a
    // point spring SDz k=1e7 at the same node.  Spring force on the
    // node F=-k*u=-100 kN; the support reaction (total, K*u-f)
    // balances it: R + F_spring = member contribution only (~0).
    let (mut m, _a, b) = anchor_and_node([false; 6]);
    m.set_support(
        b,
        SupportSpec::custom([
            Some(0.0),
            Some(0.0),
            Some(0.01),
            Some(0.0),
            Some(0.0),
            Some(0.0),
        ]),
    )
    .unwrap();
    m.edit_boundary(|d| {
        d.point_springs.push(PointSpring {
            node: b.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        })
    })
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r = &rows(&an)[0];
    assert!(rel(r.force[2], -1.0e5) < 1e-9, "spring Fz {}", r.force[2]);
    // Node b is storage index 1; reaction Fz is the total.
    let reaction = an.cases[0].result.reactions[6 + 2];
    assert!(
        (reaction + r.force[2]).abs() < 1.0,
        "reaction {reaction} + spring force {} should cancel (member ~0)",
        r.force[2]
    );
}

#[test]
fn identity_validation_catches_drift() {
    let (mut m, a, b) = anchor_and_node([true, false, true, false, false, false]);
    m.edit_boundary(|d| {
        d.point_springs.push(PointSpring {
            node: b.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        });
        d.general_springs.push(GeneralSpring {
            node: a.0,
            k: {
                let mut k = [[0.0; 6]; 6];
                k[0][0] = 3.0 * K;
                k
            },
            kind: SpringKind::TensionOnly,
        });
        d.elastic_links.push(ElasticLink {
            id: 1,
            node_i: a.0,
            node_j: b.0,
            k: [K, 0.0, 0.0, 0.0, 0.0, 0.0],
            ref_vec: [0.0, 0.0, 1.0],
            kind: SpringKind::Linear,
        });
    })
    .unwrap();
    let identity = m.spring_link_identity(&[], &[]).unwrap();
    let fm = m.to_frame_model().unwrap();
    validate_identity(&identity, &fm).expect("assembled identity validates");

    // Simulated assembly-order drift: point/general targets swapped.
    let mut drifted = identity.clone();
    drifted[0].target = SpringLinkTarget::Spring(1);
    drifted[1].target = SpringLinkTarget::Spring(0);
    let err = validate_identity(&drifted, &fm).expect_err("drift must error");
    assert!(err.contains("identity"), "{err}");

    // Tampered stiffness.
    let mut tampered = identity.clone();
    tampered[0].base = SpringLinkBase::Diag([0.0, 0.0, 2.0 * K, 0.0, 0.0, 0.0]);
    assert!(validate_identity(&tampered, &fm).is_err());

    // Dropped entry: unregistered solver object.
    let dropped = identity[..identity.len() - 1].to_vec();
    assert!(validate_identity(&dropped, &fm).is_err());

    // Wrong node on the link.
    let mut wrong_node = identity.clone();
    wrong_node[2].node_j_index = Some(0);
    assert!(validate_identity(&wrong_node, &fm).is_err());
}

#[test]
fn add_combination_mixed_status_and_envelope_cleared() {
    // Comp-only SDz spring + linear SDz spring; case 1 down (both
    // active), case 2 up (comp released).  Add combo: comp row is
    // `mixed` with the superposed force; envelope combo cleared.
    let (mut m, _a, b) = anchor_and_node([false, false, true, false, false, false]);
    m.edit_boundary(|d| {
        d.point_springs.push(PointSpring {
            node: b.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::CompressionOnly,
        });
        d.point_springs.push(PointSpring {
            node: b.0,
            k: [0.0, 0.0, K, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
        });
    })
    .unwrap();
    let case1 = m.load_cases()[0].id;
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fz: -2.0e5,
            ..Default::default()
        },
    )
    .unwrap();
    let case2 = m.add_load_case("Up").unwrap();
    m.set_nodal_load(
        b,
        NodalLoadSpec {
            fz: 1.0e5,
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
    let rep = &an.spring_link_forces;
    // Case 1: uz=-10mm, comp Fz=+100kN active. Case 2: comp
    // released exactly 0, linear carries -100kN.
    assert!(rel(rep.cases[0].rows[0].force[2], 1.0e5) < 1e-6);
    assert_eq!(rep.cases[0].rows[0].status(), "active");
    assert_eq!(rep.cases[1].rows[0].force[2], 0.0);
    assert_eq!(rep.cases[1].rows[0].status(), "released");
    let combo = rep
        .combos
        .iter()
        .find(|(id, _)| *id == add.0)
        .and_then(|(_, r)| r.as_ref())
        .expect("add combo rows");
    assert!(
        rel(combo[0].force[2], 1.0e5) < 1e-6,
        "combo Fz {}",
        combo[0].force[2]
    );
    assert_eq!(combo[0].status(), "mixed");
    assert_eq!(combo[1].status(), "active");
    let env_rows = rep
        .combos
        .iter()
        .find(|(id, _)| *id == env.0)
        .map(|(_, r)| r);
    assert_eq!(env_rows, Some(&None), "envelope cleared");
}

#[test]
fn diaphragm_links_are_registered_identity() {
    // Rigid-diaphragm storey constraints assemble after the
    // boundary links; the identity registry must cover them or
    // every storey model would fail validation (preset regression).
    let m = crate::model::PresetModel::StoreyFrame.build_edit();
    let identity = m.spring_link_identity(&[], &[]).unwrap();
    assert!(
        identity
            .iter()
            .any(|e| e.class == SpringLinkClass::DiaphragmLink),
        "diaphragm entries registered"
    );
    let fm = m.to_frame_model().unwrap();
    validate_identity(&identity, &fm).expect("diaphragm identity validates");
    compute_analysis(&m, SolverBackend::default()).expect("preset solves");
}
