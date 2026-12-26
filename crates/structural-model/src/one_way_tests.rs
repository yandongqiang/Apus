//! B2a generic one-way iteration benchmarks (hand-checkable, scope
//! §6): rigid beam on three compression-only springs, sign
//! convention with parallel springs, tension-only links (incl. an
//! X-brace), per-component release, coupled general spring `D·K·D`,
//! node local axes, link shear / rotation sign, guards and
//! persistence.

use super::*;
use crate::app_state::{AnalysisResult, SolverBackend, compute_analysis};
use crate::boundary::{
    BoundaryData, ElasticLink, GeneralSpring, NodeAxes, PointSpring, SoilSpringDef, SpringKind,
};
use crate::edit_model::{ComboTerm, MemberId, NodalLoadSpec, NodeId, SupportSpec};

const K: f64 = 1.0e7;

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

fn load(m: &mut EditModel, n: NodeId, spec: NodalLoadSpec) {
    m.set_nodal_load(n, spec).unwrap();
}

fn ps(node: NodeId, k: [f64; 6], kind: SpringKind) -> PointSpring {
    PointSpring {
        node: node.0,
        k,
        kind,
    }
}

fn sdz(k: f64) -> [f64; 6] {
    [0.0, 0.0, k, 0.0, 0.0, 0.0]
}

fn sdx(k: f64) -> [f64; 6] {
    [k, 0.0, 0.0, 0.0, 0.0, 0.0]
}

fn uz(an: &AnalysisResult, n: usize) -> f64 {
    an.cases[0].result.displacements[n * 6 + 2]
}

fn u(an: &AnalysisResult, n: usize, dof: usize) -> f64 {
    an.cases[0].result.displacements[n * 6 + dof]
}

/// A fixed anchor node plus a free node joined by a negligible
/// member (EA, EI ≈ 0) so the model is a valid frame; `free` lists
/// the unrestrained DOFs of the second node.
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

/// Benchmark 1: near-rigid beam x = 0 / 1 / 2 m on three SDz
/// compression-only springs k = 1e7 N/m, P = 300 kN down at x = 1.8.
fn three_spring_beam() -> (EditModel, Vec<NodeId>) {
    let mut m = EditModel::new();
    let n: Vec<NodeId> = [0.0, 1.0, 1.8, 2.0]
        .iter()
        .map(|&x| m.add_node(x, 0.0, 0.0).unwrap())
        .collect();
    for w in n.windows(2) {
        let e = m.add_member(w[0], w[1]).unwrap();
        m.set_member_section(e, 2.0e16, 8.0e15, 1.0, 1.0, 1.0, 1.0)
            .unwrap();
    }
    // Planar x-z: Uz / Ry free.
    for &id in &n {
        m.set_support(
            id,
            SupportSpec::custom([Some(0.0), Some(0.0), None, Some(0.0), None, Some(0.0)]),
        )
        .unwrap();
    }
    m.edit_boundary(|b| {
        for &i in &[0usize, 1, 3] {
            b.point_springs
                .push(ps(n[i], sdz(K), SpringKind::CompressionOnly));
        }
    })
    .unwrap();
    load(
        &mut m,
        n[2],
        NodalLoadSpec {
            fz: -3.0e5,
            ..Default::default()
        },
    );
    (m, n)
}

#[test]
fn b1_rigid_beam_three_springs_uplift() {
    // Linear reference (control off): R = (−20, 100, 220) kN.
    let (mut m, _n) = three_spring_beam();
    m.edit_boundary(|b| b.one_way_control.enabled = false)
        .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let r: Vec<f64> = [0usize, 1, 3].iter().map(|&i| -K * uz(&an, i)).collect();
    println!(
        "B2a bench1 linear R = {:.3} / {:.3} / {:.3} kN",
        r[0] / 1e3,
        r[1] / 1e3,
        r[2] / 1e3
    );
    // 2e-3: residual beam flexibility (E = 2e16 is finite).
    assert!(rel(r[0], -20e3) < 2e-3 && rel(r[1], 100e3) < 2e-3 && rel(r[2], 220e3) < 2e-3);
    assert!(an.one_way.switch_off && !an.one_way.iterated);
    assert!(
        an.one_way
            .messages()
            .iter()
            .any(|(w, t)| *w && t.contains("switch is OFF"))
    );
    // One-way (default on): x = 0 released, R = (0, 60, 240) kN,
    // w(x=1) = 6 mm, w(x=2) = 24 mm, w(x=0) = −12 mm (uplift).
    let (m, n) = three_spring_beam();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let c = &an.one_way.cases[0];
    let r: Vec<f64> = [0usize, 1, 3].iter().map(|&i| -K * uz(&an, i)).collect();
    println!(
        "B2a bench1 one-way: it {} conv {} released {:?}; R1 {:.3} R2 {:.3} kN; w0 {:.3} w1 {:.3} w2 {:.3} mm",
        c.iterations,
        c.converged,
        c.released.iter().map(|r| r.location()).collect::<Vec<_>>(),
        r[1] / 1e3,
        r[2] / 1e3,
        uz(&an, 0) * 1e3,
        uz(&an, 1) * 1e3,
        uz(&an, 3) * 1e3
    );
    assert!(c.converged && !c.oscillated);
    assert_eq!(c.released.len(), 1);
    assert_eq!(c.released[0].node, n[0].0);
    assert_eq!(c.released[0].component, 2);
    assert!(c.released[0].q > 0.0, "released = separation");
    // 1e-3: residual beam flexibility (finite E).
    assert!(rel(r[1], 60e3) < 1e-3 && rel(r[2], 240e3) < 1e-3);
    assert!(rel(uz(&an, 1), -0.006) < 1e-3);
    assert!(rel(uz(&an, 3), -0.024) < 1e-3);
    assert!(rel(uz(&an, 0), 0.012) < 1e-3);
    // Released spring keeps only slack: its force is ~0.
    assert!((K * 1e-6 * uz(&an, 0)).abs() < 1.0);
    assert!(
        an.one_way
            .messages()
            .iter()
            .any(|(w, t)| !w && t.contains("One-way iteration ran"))
    );
}

#[test]
fn b2_parallel_springs_sign_convention() {
    for (kind, push, want_down, want_up) in [
        // CompOnly: down (q < 0) both active, up only the linear one.
        (SpringKind::CompressionOnly, -1.0e5, -0.005, 0.0),
        (SpringKind::CompressionOnly, 1.0e5, 0.0, 0.010),
        // TensOnly mirrors.
        (SpringKind::TensionOnly, -1.0e5, -0.010, 0.0),
        (SpringKind::TensionOnly, 1.0e5, 0.0, 0.005),
    ] {
        let (mut m, _a, b) = anchor_and_node([false, false, true, false, false, false]);
        m.edit_boundary(|d| {
            d.point_springs.push(ps(b, sdz(K), kind));
            d.point_springs.push(ps(b, sdz(K), SpringKind::Linear));
        })
        .unwrap();
        load(
            &mut m,
            b,
            NodalLoadSpec {
                fz: push,
                ..Default::default()
            },
        );
        let an = compute_analysis(&m, SolverBackend::default()).unwrap();
        let w = uz(&an, 1);
        let want = if push < 0.0 { want_down } else { want_up };
        println!("B2a bench2 {kind:?} F={push} → u = {:.4} mm", w * 1e3);
        assert!(rel(w, want) < 1e-5, "{kind:?} {push}: {w} vs {want}");
        let released = !an.one_way.cases[0].released.is_empty();
        assert_eq!(released, (want - push / (2.0 * K)).abs() > 1e-9);
    }
}

#[test]
fn b3_tension_only_link_and_x_brace() {
    for (f, want, released) in [(1.0e5, 0.005, false), (-1.0e5, -0.010, true)] {
        let (mut m, a, b) = anchor_and_node([true, false, false, false, false, false]);
        m.edit_boundary(|d| {
            d.elastic_links.push(ElasticLink {
                id: 1,
                node_i: a.0,
                node_j: b.0,
                k: sdx(K),
                ref_vec: [0.0, 0.0, 1.0],
                kind: SpringKind::TensionOnly,
            });
            d.point_springs.push(ps(b, sdx(K), SpringKind::Linear));
        })
        .unwrap();
        load(
            &mut m,
            b,
            NodalLoadSpec {
                fx: f,
                ..Default::default()
            },
        );
        let an = compute_analysis(&m, SolverBackend::default()).unwrap();
        let ux = u(&an, 1, 0);
        println!("B2a bench3 link F={f} → δ = {:.4} mm", ux * 1e3);
        assert!(rel(ux, want) < 1e-5, "{ux}");
        assert_eq!(!an.one_way.cases[0].released.is_empty(), released);
    }
    // X-brace: portal 4 m × 3 m, pinned bases, two tension-only
    // diagonal links; lateral H = 100 kN at the top-left node.
    let mut m = EditModel::new();
    let n1 = m.add_node(0.0, 0.0, 0.0).unwrap();
    let n2 = m.add_node(4.0, 0.0, 0.0).unwrap();
    let n3 = m.add_node(0.0, 0.0, 3.0).unwrap();
    let n4 = m.add_node(4.0, 0.0, 3.0).unwrap();
    for (i, j) in [(n1, n3), (n2, n4), (n3, n4)] {
        let e = m.add_member(i, j).unwrap();
        m.set_member_section(e, 2.0e11, 8.0e10, 1e-2, 1e-5, 1e-5, 1e-5)
            .unwrap();
    }
    let planar = |base: bool| {
        SupportSpec::custom([
            base.then_some(0.0),
            Some(0.0),
            base.then_some(0.0),
            Some(0.0),
            None,
            Some(0.0),
        ])
    };
    m.set_support(n1, planar(true)).unwrap();
    m.set_support(n2, planar(true)).unwrap();
    m.set_support(n3, planar(false)).unwrap();
    m.set_support(n4, planar(false)).unwrap();
    m.edit_boundary(|d| {
        for (id, i, j) in [(1, n1, n4), (2, n2, n3)] {
            d.elastic_links.push(ElasticLink {
                id,
                node_i: i.0,
                node_j: j.0,
                k: sdx(1.0e8),
                ref_vec: [0.0, 0.0, 1.0],
                kind: SpringKind::TensionOnly,
            });
        }
    })
    .unwrap();
    let h = 1.0e5;
    load(
        &mut m,
        n3,
        NodalLoadSpec {
            fx: h,
            ..Default::default()
        },
    );
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let c = &an.one_way.cases[0];
    assert!(c.converged);
    assert_eq!(c.released.len(), 1, "{:?}", c.released);
    assert_eq!(c.released[0].id, 2, "compressed diagonal 2→3 slack");
    let res = &an.cases[0].result.reactions;
    let sum_rx = res[0] + res[6];
    let sum_rz = res[2] + res[8];
    println!(
        "B2a bench3 X-brace: released link {} q={:.3e}; ΣRx = {:.3} kN (H = 100), ΣRz = {:.3e}",
        c.released[0].id,
        c.released[0].q,
        sum_rx / 1e3,
        sum_rz
    );
    assert!(rel(sum_rx, -h) < 1e-6, "ΣFx: {sum_rx}");
    assert!(sum_rz.abs() < 1e-6 * h, "ΣFz: {sum_rz}");
}

#[test]
fn b4_per_component_not_whole_matrix() {
    // Point spring SDx + SDz comp-only: +X releases SDx, SDz stays.
    let (mut m, _a, b) = anchor_and_node([true, false, true, false, false, false]);
    m.edit_boundary(|d| {
        d.point_springs.push(ps(
            b,
            [K, 0.0, K, 0.0, 0.0, 0.0],
            SpringKind::CompressionOnly,
        ));
        d.point_springs.push(ps(b, sdx(K), SpringKind::Linear));
    })
    .unwrap();
    load(
        &mut m,
        b,
        NodalLoadSpec {
            fx: 1.0e5,
            fz: -1.0e5,
            ..Default::default()
        },
    );
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let c = &an.one_way.cases[0];
    assert_eq!(c.released.len(), 1);
    assert_eq!(c.released[0].component, 0, "SDx released");
    assert!(rel(u(&an, 1, 0), 0.010) < 1e-5, "only the linear SDx");
    assert!(rel(u(&an, 1, 2), -0.010) < 1e-7, "SDz keeps full k");

    // Soil spring comp-only: +X load releases Kx, Ky stays.
    let mut m = EditModel::new();
    let nodes: Vec<NodeId> = [0.0, -2.0, -4.0]
        .iter()
        .map(|&z| m.add_node(0.0, 0.0, z).unwrap())
        .collect();
    let members: Vec<MemberId> = nodes
        .windows(2)
        .map(|w| m.add_member(w[0], w[1]).unwrap())
        .collect();
    for &e in &members {
        m.set_member_section(e, 3.0e10, 1.25e10, 1.13, 0.1, 0.1, 0.2)
            .unwrap();
    }
    m.set_support(nodes[2], SupportSpec::fixed()).unwrap();
    m.edit_boundary(|b| {
        let id = b.alloc_soil_spring_id();
        b.soil_springs.push(SoilSpringDef {
            id,
            name: "Pile".into(),
            members: members.iter().map(|x| x.0).collect(),
            kind: SpringKind::CompressionOnly,
            ..Default::default()
        });
    })
    .unwrap();
    load(
        &mut m,
        nodes[0],
        NodalLoadSpec {
            fx: 1.0e5,
            fy: -1.0e5,
            ..Default::default()
        },
    );
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let c = &an.one_way.cases[0];
    println!(
        "B2a bench4 soil: released {:?}",
        c.released.iter().map(|r| r.location()).collect::<Vec<_>>()
    );
    assert!(c.converged);
    assert!(!c.released.is_empty());
    assert!(c.released.iter().all(|r| r.component == 0), "only Kx");
    let row = an.soil_springs.cases[0]
        .rows
        .iter()
        .find(|r| r.node == nodes[1].0)
        .unwrap();
    assert_eq!(row.status(), "Kx released");
    assert_eq!(row.fx, 0.0);
    assert_eq!(row.px, 0.0);
    assert!(row.fy > 0.0, "Ky active resists −Y: {row:?}");
    // Equilibrium in Y: load + soil + toe reaction = 0.
    let soil_fy: f64 = an.soil_springs.cases[0].rows.iter().map(|r| r.fy).sum();
    let ry = an.cases[0].result.reactions[2 * 6 + 1];
    assert!(
        (soil_fy + ry - 1.0e5).abs() < 1e-6 * 1.0e5,
        "{soil_fy} {ry}"
    );
    assert!(
        !an.soil_springs
            .messages()
            .iter()
            .any(|(_, t)| t.contains("B2"))
    );
}

#[test]
fn b5_general_spring_dkd() {
    // Pure helper: D·K·D scaling.
    let mut k = [[0.0; 6]; 6];
    k[0][0] = 2.0 * K;
    k[2][2] = 2.0 * K;
    k[0][2] = K;
    k[2][0] = K;
    let s = 1e-6;
    let f = [1.0, 1.0, s, 1.0, 1.0, 1.0];
    let d = scale_dkd(&k, f);
    assert_eq!(d[0][0], 2.0 * K);
    assert!(rel(d[2][2], 2.0 * K * s) < 1e-15);
    assert!(rel(d[0][2], K * s.sqrt()) < 1e-15 && d[0][2] == d[2][0]);
    // Model: general spring comp-only (x/z coupled) + linear SDz.
    let (mut m, _a, b) = anchor_and_node([true, false, true, false, false, false]);
    m.edit_boundary(|bd| {
        bd.general_springs.push(GeneralSpring {
            node: b.0,
            k,
            kind: SpringKind::CompressionOnly,
        });
        bd.point_springs.push(ps(b, sdz(K), SpringKind::Linear));
    })
    .unwrap();
    load(
        &mut m,
        b,
        NodalLoadSpec {
            fz: 1.0e5,
            ..Default::default()
        },
    );
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let c = &an.one_way.cases[0];
    assert_eq!(c.released.len(), 1);
    assert_eq!(c.released[0].component, 2);
    // Hand: K' = [[2, √s], [√s, 2s+1]]·1e7, F = (0, 1e5).
    let det = 1e14 * (3.0 * s + 2.0);
    let ux = -s.sqrt() * K * 1e5 / det;
    let uz_ = 2.0 * K * 1e5 / det;
    println!(
        "B2a bench5 D·K·D: ux {:.6e} (hand {:.6e}), uz {:.6e} (hand {:.6e})",
        u(&an, 1, 0),
        ux,
        u(&an, 1, 2),
        uz_
    );
    assert!(rel(u(&an, 1, 2), uz_) < 1e-6);
    assert!(rel(u(&an, 1, 0), ux) < 1e-4);
}

#[test]
fn b6_node_local_axes_judge_in_local() {
    // Node axes rotated 90° about Z: local x = +Y, local y = −X.
    // Comp-only + linear SDy (local).  A local +y load moves the
    // node to local uy > 0 (global ux < 0): comp-only releases.
    let (mut m, _a, b) = anchor_and_node([false, true, false, false, false, false]);
    m.edit_boundary(|d| {
        d.node_axes.push(NodeAxes {
            node: b.0,
            angles_deg: [0.0, 0.0, 90.0],
        });
        let k = [0.0, K, 0.0, 0.0, 0.0, 0.0];
        d.point_springs.push(ps(b, k, SpringKind::CompressionOnly));
        d.point_springs.push(ps(b, k, SpringKind::Linear));
    })
    .unwrap();
    load(
        &mut m,
        b,
        NodalLoadSpec {
            fy: 1.0e5,
            ..Default::default()
        },
    );
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let local_uy = -u(&an, 1, 0);
    println!(
        "B2a bench6 local axes: global ux {:.4} mm, local uy {:.4} mm, released {}",
        u(&an, 1, 0) * 1e3,
        local_uy * 1e3,
        an.one_way.cases[0].released.len()
    );
    assert!(rel(local_uy, 0.010) < 1e-5, "{local_uy}");
    assert_eq!(an.one_way.cases[0].released.len(), 1);
    assert_eq!(an.one_way.cases[0].released[0].component, 1);
    assert!(an.one_way.cases[0].released[0].q > 0.0);
}

#[test]
fn b7_link_shear_rotation_and_coincident() {
    // Link along +X, ref +Z: solver local y = +Z (z = x × ref = −Y).
    // Shear SDy tension-only + linear SDz spring at j.
    for (fz, released) in [(1.0e5, false), (-1.0e5, true)] {
        let (mut m, a, b) = anchor_and_node([false, false, true, false, false, false]);
        m.edit_boundary(|d| {
            d.elastic_links.push(ElasticLink {
                id: 1,
                node_i: a.0,
                node_j: b.0,
                k: [0.0, K, 0.0, 0.0, 0.0, 0.0],
                ref_vec: [0.0, 0.0, 1.0],
                kind: SpringKind::TensionOnly,
            });
            d.point_springs.push(ps(b, sdz(K), SpringKind::Linear));
        })
        .unwrap();
        load(
            &mut m,
            b,
            NodalLoadSpec {
                fz,
                ..Default::default()
            },
        );
        let an = compute_analysis(&m, SolverBackend::default()).unwrap();
        let c = &an.one_way.cases[0];
        assert_eq!(!c.released.is_empty(), released, "fz {fz}");
        let want = if released { -0.010 } else { 0.005 };
        assert!(rel(uz(&an, 1), want) < 1e-5);
    }
    // Rotation SRz (local z = −Y): My > 0 gives θz_local < 0 →
    // tension-only releases.
    for (my, released, want) in [(1.0e3, true, 1.0e-3), (-1.0e3, false, -5.0e-4)] {
        let (mut m, a, b) = anchor_and_node([false, false, false, false, true, false]);
        m.edit_boundary(|d| {
            d.elastic_links.push(ElasticLink {
                id: 1,
                node_i: a.0,
                node_j: b.0,
                k: [0.0, 0.0, 0.0, 0.0, 0.0, 1.0e6],
                ref_vec: [0.0, 0.0, 1.0],
                kind: SpringKind::TensionOnly,
            });
            d.point_springs
                .push(ps(b, [0.0, 0.0, 0.0, 0.0, 1.0e6, 0.0], SpringKind::Linear));
        })
        .unwrap();
        load(
            &mut m,
            b,
            NodalLoadSpec {
                my,
                ..Default::default()
            },
        );
        let an = compute_analysis(&m, SolverBackend::default()).unwrap();
        let c = &an.one_way.cases[0];
        assert_eq!(!c.released.is_empty(), released, "My {my}");
        if released {
            assert_eq!(c.released[0].component, 5);
        }
        assert!(rel(u(&an, 1, 4), want) < 1e-5, "θy {}", u(&an, 1, 4));
    }
    // Coincident-node link (global axes): comp-only SDz, j pulled up.
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(5.0, 0.0, 0.0).unwrap();
    let c = m.add_node(5.0, 0.0, 0.0);
    let Ok(c) = c else {
        // Coincident nodes rejected by the model: nothing to test.
        return;
    };
    let e = m.add_member(a, b).unwrap();
    m.set_member_section(e, 2.0e11, 8.0e10, 1e-2, 1e-5, 1e-5, 1e-5)
        .unwrap();
    m.set_support(a, SupportSpec::fixed()).unwrap();
    m.set_support(b, SupportSpec::fixed()).unwrap();
    m.set_support(
        c,
        SupportSpec::custom([Some(0.0), Some(0.0), None, Some(0.0), Some(0.0), Some(0.0)]),
    )
    .unwrap();
    m.edit_boundary(|d| {
        d.elastic_links.push(ElasticLink {
            id: 1,
            node_i: b.0,
            node_j: c.0,
            k: sdz(K),
            ref_vec: [0.0, 0.0, 1.0],
            kind: SpringKind::CompressionOnly,
        });
        d.point_springs.push(ps(c, sdz(K), SpringKind::Linear));
    })
    .unwrap();
    load(
        &mut m,
        c,
        NodalLoadSpec {
            fz: 1.0e5,
            ..Default::default()
        },
    );
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let cr = &an.one_way.cases[0];
    assert_eq!(cr.released.len(), 1, "coincident comp-only lifts");
    assert_eq!(cr.released[0].component, 2);
    assert!(rel(uz(&an, 2), 0.010) < 1e-5);
}

#[test]
fn b8_guards_bit_identity_and_reports() {
    // Control off ≡ linear kinds, bit for bit.
    let (mut off, _n) = three_spring_beam();
    off.edit_boundary(|b| b.one_way_control.enabled = false)
        .unwrap();
    let (mut lin, _n) = three_spring_beam();
    lin.edit_boundary(|b| {
        for s in &mut b.point_springs {
            s.kind = SpringKind::Linear;
        }
    })
    .unwrap();
    let a1 = compute_analysis(&off, SolverBackend::default()).unwrap();
    let a2 = compute_analysis(&lin, SolverBackend::default()).unwrap();
    assert_eq!(
        a1.cases[0].result.displacements, a2.cases[0].result.displacements,
        "control off = linear, bit-identical"
    );
    assert!(a2.one_way.is_empty() && !a2.one_way.iterated && a2.one_way.messages().is_empty());
    // Registry reconciles with the solver flags; a drifted index is caught.
    let (m, _n) = three_spring_beam();
    let reg = m.one_way_registry(&[]).unwrap();
    let fm = m.to_frame_model().unwrap();
    let none = std::collections::HashSet::new();
    reconcile(&reg, &fm, &none).unwrap();
    let mut bad = reg.clone();
    bad[0].target = OneWayTarget::Spring(7);
    assert!(reconcile(&bad, &fm, &none).is_err());
    assert!(
        reconcile(&reg[1..], &fm, &none).is_err(),
        "unregistered one-sided spring"
    );
    // Iteration cap flags not converged.
    let (mut m, _n) = three_spring_beam();
    m.edit_boundary(|b| b.one_way_control.max_iterations = 1)
        .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let c = &an.one_way.cases[0];
    assert!(!c.converged && c.iterations == 1);
    assert!(
        an.one_way
            .messages()
            .iter()
            .any(|(w, t)| *w && t.contains("NOT converged"))
    );
    // Oscillation wording (synthetic report).
    let rep = OneWayReport {
        cases: vec![OneWayCaseReport {
            case: 1,
            name: "LC".into(),
            iterations: 3,
            converged: false,
            oscillated: true,
            released: Vec::new(),
        }],
        iterated: true,
        ..Default::default()
    };
    assert!(
        rep.messages()
            .iter()
            .any(|(w, t)| *w && t.contains("oscillates"))
    );
    // All released: warning (single comp-only spring + linear one).
    let (mut m, _a, b) = anchor_and_node([false, false, true, false, false, false]);
    m.edit_boundary(|d| {
        d.point_springs
            .push(ps(b, sdz(K), SpringKind::CompressionOnly));
        d.point_springs.push(ps(b, sdz(K), SpringKind::Linear));
    })
    .unwrap();
    load(
        &mut m,
        b,
        NodalLoadSpec {
            fz: 1.0e5,
            ..Default::default()
        },
    );
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert!(
        an.one_way
            .messages()
            .iter()
            .any(|(w, t)| *w && t.contains("ALL one-way components released"))
    );
    // Mechanism after release: only a comp-only spring holds the
    // node and the slack factor is tiny — either a readable error
    // (no panic) or a flagged all-released result.
    let (mut m, _a, b) = anchor_and_node([false, false, true, false, false, false]);
    m.edit_boundary(|d| {
        d.point_springs
            .push(ps(b, sdz(K), SpringKind::CompressionOnly));
        d.one_way_control.slack_factor = 1e-300;
    })
    .unwrap();
    load(
        &mut m,
        b,
        NodalLoadSpec {
            fz: 1.0e5,
            ..Default::default()
        },
    );
    match compute_analysis(&m, SolverBackend::default()) {
        Ok(an) => assert!(
            an.one_way
                .messages()
                .iter()
                .any(|(w, t)| *w && t.contains("ALL one-way"))
        ),
        Err(e) => assert!(e.contains("mechanism"), "{e}"),
    }
    // Combination warning present.
    let (mut m, _n) = three_spring_beam();
    let case = m.load_cases()[0].id;
    let combo = m.add_load_combination("ULS").unwrap();
    m.set_combination_terms(combo, vec![ComboTerm { case, factor: 1.5 }])
        .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert!(
        an.one_way
            .messages()
            .iter()
            .any(|(_, t)| t.contains("not exact"))
    );
}

#[test]
fn old_file_switch_off_is_respected() {
    // B1a files store the control under `surface_spring_control`.
    let b: BoundaryData =
        serde_json::from_str(r#"{"surface_spring_control":{"enabled":false,"max_iterations":7}}"#)
            .unwrap();
    assert!(!b.one_way_control.enabled);
    assert_eq!(b.one_way_control.max_iterations, 7);
    let b: BoundaryData = serde_json::from_str("{}").unwrap();
    assert!(b.one_way_control.enabled, "default on");
    // A project whose old control was off analyses one-way flags as linear.
    let (m, _n) = three_spring_beam();
    let json = crate::persistence::serialize_project(&m).unwrap();
    assert!(!json.contains("one_way_control"), "default not written");
    let (mut m_off, _n) = three_spring_beam();
    m_off
        .edit_boundary(|b| b.one_way_control.enabled = false)
        .unwrap();
    let json_off = crate::persistence::serialize_project(&m_off).unwrap();
    assert!(json_off.contains("one_way_control"));
    let old = json_off.replace("one_way_control", "surface_spring_control");
    let back = crate::persistence::deserialize_project(&old).unwrap();
    assert!(!back.boundary().one_way_control.enabled);
    let an = compute_analysis(&back, SolverBackend::default()).unwrap();
    assert!(an.one_way.switch_off && an.one_way.cases.is_empty());
}

// ── B2b general links (named property layer) ─────────────────────────

use crate::boundary::{GeneralLink, GeneralLinkKind, GeneralLinkProperty};

fn gl_property(id: u32, name: &str, kind: GeneralLinkKind, k: [f64; 6]) -> GeneralLinkProperty {
    GeneralLinkProperty {
        id,
        name: name.to_string(),
        kind,
        k,
        dofs: [true; 6],
    }
}

/// Anchor a (fixed) — free node b (Ux only), parallel linear point
/// spring SDx = K at b, and ONE one-way object between a and b:
/// either a Comp.-only general link (property "GL1") or the
/// equivalent Comp.-only elastic link.  No other one-way object
/// exists, so the iteration can only start if the general link is
/// registered (B2b addendum guard).
fn comp_only_link_model(general: bool, fx: f64) -> (EditModel, NodeId, NodeId) {
    let (mut m, a, b) = anchor_and_node([true, false, false, false, false, false]);
    m.edit_boundary(|bd| {
        bd.point_springs.push(ps(b, sdx(K), SpringKind::Linear));
        if general {
            bd.general_link_properties.push(gl_property(
                1,
                "GL1",
                GeneralLinkKind::CompressionOnly,
                sdx(K),
            ));
            bd.next_general_link_property_id = 2;
            bd.general_links.push(GeneralLink {
                id: 1,
                node_i: a.0,
                node_j: b.0,
                property_id: 1,
                ref_vec: [0.0, 0.0, 1.0],
            });
            bd.next_general_link_id = 2;
        } else {
            bd.elastic_links.push(ElasticLink {
                id: 1,
                node_i: a.0,
                node_j: b.0,
                k: sdx(K),
                ref_vec: [0.0, 0.0, 1.0],
                kind: SpringKind::CompressionOnly,
            });
        }
    })
    .unwrap();
    load(
        &mut m,
        b,
        NodalLoadSpec {
            fx,
            ..Default::default()
        },
    );
    (m, a, b)
}

#[test]
fn b2b_only_comp_only_general_link_iterates_like_elastic() {
    // Tension +100 kN: δ > 0, the comp.-only link releases, only
    // the parallel linear spring holds b: u = 100 kN / 1e7 = 10 mm.
    let (m, _a, b) = comp_only_link_model(true, 1.0e5);
    assert!(m.has_one_way_flags());
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert!(
        an.one_way.iterated,
        "iteration must start: {:?}",
        an.one_way
    );
    let released = an.one_way.released_of(an.cases[0].case.0).unwrap();
    assert_eq!(released.len(), 1, "{released:?}");
    assert_eq!(released[0].source, OneWaySource::GeneralLink);
    assert_eq!(released[0].name, "GL1");
    assert!(
        released[0].location().contains("GL1"),
        "{}",
        released[0].location()
    );
    let u_gl = u(&an, 1, 0);
    println!("B2b bench comp-only GL tension u = {:.6} m", u_gl);
    assert!(rel(u_gl, 0.010) < 1e-3, "u={u_gl}");
    // Equivalent elastic link: bit-identical displacement.
    let (m2, _a2, _b2) = comp_only_link_model(false, 1.0e5);
    let an2 = compute_analysis(&m2, SolverBackend::default()).unwrap();
    assert_eq!(u_gl, u(&an2, 1, 0), "general == elastic, bit-identical");
    let _ = b;
    // Compression −100 kN: link active, two springs: u = −5 mm.
    let (m3, _a3, _b3) = comp_only_link_model(true, -1.0e5);
    let an3 = compute_analysis(&m3, SolverBackend::default()).unwrap();
    let u3 = u(&an3, 1, 0);
    println!("B2b bench comp-only GL compression u = {:.6} m", u3);
    assert!(rel(u3, -0.005) < 1e-3, "u={u3}");
    assert!(
        an3.one_way
            .released_of(an3.cases[0].case.0)
            .is_none_or(|r| r.is_empty())
    );
    // Switch off: warning must name the general link class.
    let (mut m4, _a4, _b4) = comp_only_link_model(true, 1.0e5);
    m4.edit_boundary(|bd| bd.one_way_control.enabled = false)
        .unwrap();
    let an4 = compute_analysis(&m4, SolverBackend::default()).unwrap();
    assert!(an4.one_way.switch_off);
    assert!(
        an4.one_way
            .messages()
            .iter()
            .any(|(_, t)| t.contains("General link") || t.contains("一般连接")),
        "{:?}",
        an4.one_way.messages()
    );
}

#[test]
fn b2b_property_edit_changes_every_assignment() {
    // Two free nodes, each held only by a general link of the same
    // property (SDx = K); F = 100 kN each: u = 10 mm.  Doubling
    // the property stiffness halves both displacements at once.
    let mut m = EditModel::new();
    let mut free = Vec::new();
    let mut anchors = Vec::new();
    for y in [0.0, 2.0] {
        let a = m.add_node(0.0, y, 0.0).unwrap();
        m.set_support(a, SupportSpec::fixed()).unwrap();
        anchors.push(a);
        let b = m.add_node(1.0, y, 0.0).unwrap();
        let e = m.add_member(a, b).unwrap();
        m.set_member_section(e, 2.0e11, 8.0e10, 1e-12, 1e-14, 1e-14, 1e-14)
            .unwrap();
        m.set_support(
            b,
            SupportSpec::custom([None, Some(0.0), Some(0.0), Some(0.0), Some(0.0), Some(0.0)]),
        )
        .unwrap();
        load(
            &mut m,
            b,
            NodalLoadSpec {
                fx: 1.0e5,
                ..Default::default()
            },
        );
        free.push(b);
    }
    m.edit_boundary(|bd| {
        bd.general_link_properties
            .push(gl_property(1, "GL", GeneralLinkKind::General, sdx(K)));
        bd.next_general_link_property_id = 2;
        for (n, (&a, &b)) in anchors.iter().zip(&free).enumerate() {
            bd.general_links.push(GeneralLink {
                id: n as u32 + 1,
                node_i: a.0,
                node_j: b.0,
                property_id: 1,
                ref_vec: [0.0, 0.0, 1.0],
            });
        }
        bd.next_general_link_id = 3;
    })
    .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let (u1, u2) = (u(&an, 1, 0), u(&an, 3, 0));
    println!("B2b bench property k=K u = {u1:.6} / {u2:.6} m");
    assert!(rel(u1, 0.010) < 1e-3 && rel(u2, 0.010) < 1e-3);
    m.edit_boundary(|bd| bd.general_link_properties[0].k[0] = 2.0 * K)
        .unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let (u1, u2) = (u(&an, 1, 0), u(&an, 3, 0));
    println!("B2b bench property k=2K u = {u1:.6} / {u2:.6} m");
    assert!(rel(u1, 0.005) < 1e-3 && rel(u2, 0.005) < 1e-3);
}

#[test]
fn b2b_rigid_general_link_exact_slave_motion() {
    // Cantilever a–b (3 m), slave c 1 m above b, rigid general
    // link master b → slave c, Fz = −10 kN at c.  Exact rigid-body
    // kinematics: u_c = u_b + θ_b × r, r = (0,0,1):
    // ux_c = ux_b + θy_b·1, uz_c = uz_b.
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(3.0, 0.0, 0.0).unwrap();
    let c = m.add_node(3.0, 0.0, 1.0).unwrap();
    let e = m.add_member(a, b).unwrap();
    m.set_member_section(e, 2.0e11, 8.0e10, 0.01, 1e-4, 1e-4, 1e-4)
        .unwrap();
    let e2 = m.add_member(b, c).unwrap();
    m.set_member_section(e2, 2.0e11, 8.0e10, 1e-12, 1e-14, 1e-14, 1e-14)
        .unwrap();
    m.set_support(a, SupportSpec::fixed()).unwrap();
    m.edit_boundary(|bd| {
        bd.general_link_properties
            .push(gl_property(1, "RIG", GeneralLinkKind::Rigid, [0.0; 6]));
        bd.next_general_link_property_id = 2;
        bd.general_links.push(GeneralLink {
            id: 1,
            node_i: b.0,
            node_j: c.0,
            property_id: 1,
            ref_vec: [0.0, 0.0, 1.0],
        });
        bd.next_general_link_id = 2;
    })
    .unwrap();
    load(
        &mut m,
        c,
        NodalLoadSpec {
            fz: -1.0e4,
            ..Default::default()
        },
    );
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    let d = &an.cases[0].result.displacements;
    let (uxb, uzb, thyb) = (d[6], d[8], d[10]);
    let (uxc, uzc) = (d[12], d[14]);
    println!(
        "B2b bench rigid GL: b ux={uxb:.6} uz={uzb:.6} θy={thyb:.6}; c ux={uxc:.6} uz={uzc:.6}"
    );
    assert!(uzb < 0.0 && thyb != 0.0);
    assert!((uzc - uzb).abs() < 1e-12, "uz slave == master");
    assert!(
        (uxc - (uxb + thyb)).abs() < 1e-9,
        "ux_c = ux_b + θy_b·1: {uxc} vs {}",
        uxb + thyb
    );
}

#[test]
fn b2b_registry_index_alignment_with_elastic_first() {
    // A linear elastic link assembled before a comp.-only general
    // link: the registry target must be link index 1 and reconcile
    // against the solver model (addendum §1.2).
    let (mut m, a, b) = comp_only_link_model(true, 1.0e5);
    m.edit_boundary(|bd| {
        bd.elastic_links.push(ElasticLink {
            id: 7,
            node_i: a.0,
            node_j: b.0,
            k: sdx(1.0), // negligible, linear
            ref_vec: [0.0, 0.0, 1.0],
            kind: SpringKind::Linear,
        });
    })
    .unwrap();
    let soil = m.soil_spring_expansion().unwrap();
    let registry = m.one_way_registry(&soil).unwrap();
    assert_eq!(registry.len(), 1);
    assert_eq!(registry[0].source, OneWaySource::GeneralLink);
    assert_eq!(registry[0].target, OneWayTarget::Link(1));
    let fm = m.to_frame_model().unwrap();
    reconcile(&registry, &fm, &std::collections::HashSet::new()).unwrap();
    let an = compute_analysis(&m, SolverBackend::default()).unwrap();
    assert!(an.one_way.iterated);
    assert!(rel(u(&an, 1, 0), 0.010) < 1e-3);
}

#[test]
fn b2b_validation_guards_and_old_files() {
    // Old project JSON without the general-link fields loads.
    let b: BoundaryData = serde_json::from_str("{}").unwrap();
    assert!(b.general_links.is_empty() && b.general_link_properties.is_empty());
    // Duplicate name / referenced delete / cascade.
    let (mut m, _a, bnode) = comp_only_link_model(true, 0.0);
    let dup = m.edit_boundary(|bd| {
        bd.general_link_properties
            .push(gl_property(2, "GL1", GeneralLinkKind::General, sdx(K)));
        bd.next_general_link_property_id = 3;
    });
    assert!(dup.is_err(), "duplicate name hard-rejected");
    let mut bd = m.boundary().clone();
    let err = bd.remove_general_link_property(1).unwrap_err();
    assert!(err.contains('1'), "{err}");
    assert_eq!(bd.general_link_properties.len(), 1, "not deleted");
    // Deleting node b cascades the assignment; property deletable.
    m.delete_node_cascade(bnode).unwrap();
    assert!(m.boundary().general_links.is_empty());
    let mut bd = m.boundary().clone();
    bd.remove_general_link_property(1).unwrap();
    assert!(bd.general_link_properties.is_empty());
    // Rigid with no DOF / dangling property rejected.
    let mut bd = BoundaryData::default();
    let mut p = gl_property(1, "R", GeneralLinkKind::Rigid, [0.0; 6]);
    p.dofs = [false; 6];
    bd.general_link_properties.push(p);
    bd.next_general_link_property_id = 2;
    assert!(bd.validate(&[1, 2], &[], &[]).is_err());
    let mut bd = BoundaryData::default();
    bd.general_links.push(GeneralLink {
        id: 1,
        node_i: 1,
        node_j: 2,
        property_id: 9,
        ref_vec: [0.0, 0.0, 1.0],
    });
    bd.next_general_link_id = 2;
    assert!(bd.validate(&[1, 2], &[], &[]).is_err());
}

#[test]
fn b3b_one_way_spring_on_linear_constraint_slave() {
    // Master b: linear SDz spring k.  Slave c: c.DZ = b.DZ (LC)
    // with a compression-only SDz spring k.  Downward load on c:
    // both springs share, u = -F/2k.  Upward load: the slave
    // spring separates and deactivates in the iteration, u = +F/k
    // (the LC is carried through every iteration solve).
    use crate::boundary::{LinearConstraint, LinearConstraintTerm};
    let build = |fz: f64| {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(1.0, 0.0, 0.0).unwrap();
        let c = m.add_node(2.0, 0.0, 0.0).unwrap();
        for n in [b, c] {
            let e = m.add_member(a, n).unwrap();
            m.set_member_section(e, 2.0e11, 8.0e10, 1e-12, 1e-14, 1e-14, 1e-14)
                .unwrap();
            m.set_support(
                n,
                SupportSpec::custom([Some(0.0), Some(0.0), None, Some(0.0), Some(0.0), Some(0.0)]),
            )
            .unwrap();
        }
        m.set_support(a, SupportSpec::fixed()).unwrap();
        m.edit_boundary(|d| {
            d.point_springs.push(ps(b, sdz(K), SpringKind::Linear));
            d.point_springs
                .push(ps(c, sdz(K), SpringKind::CompressionOnly));
            let id = d.alloc_linear_constraint_id();
            d.linear_constraints.push(LinearConstraint {
                id,
                slave_node: c.0,
                slave_dof: 2,
                terms: vec![LinearConstraintTerm {
                    node: b.0,
                    dof: 2,
                    coeff: 1.0,
                }],
                ..Default::default()
            });
        })
        .unwrap();
        load(
            &mut m,
            c,
            NodalLoadSpec {
                fz,
                ..Default::default()
            },
        );
        m
    };
    let an = compute_analysis(&build(-2.0e5), SolverBackend::default()).unwrap();
    assert!(rel(uz(&an, 1), -0.01) < 1e-4, "down: {}", uz(&an, 1));
    assert!(rel(uz(&an, 2), -0.01) < 1e-4, "down slave: {}", uz(&an, 2));
    let an = compute_analysis(&build(2.0e5), SolverBackend::default()).unwrap();
    assert!(rel(uz(&an, 1), 0.02) < 1e-4, "up: {}", uz(&an, 1));
    assert!(rel(uz(&an, 2), 0.02) < 1e-4, "up slave: {}", uz(&an, 2));
    assert!(
        an.one_way.cases[0]
            .released
            .iter()
            .any(|r| r.component == 2),
        "slave spring must be released upward"
    );
}
