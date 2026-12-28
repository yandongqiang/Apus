//! Civil NX P8: construction-stage analysis (incremental erection, creep by
//! the step-by-step method, shrinkage, support release, member removal).

use std::sync::Arc;

use structural_analysis::stage::{
    ConstructionStage, LoadPacket, StageBoundary, StageControl, StageSource, StageTendon,
    StagedModel, TendonSpan, TimeDependentLaw, tendon_packet,
};
use structural_analysis::{FrameMemberLoad, FrameModel3D, FrameSection3D};

const E: f64 = 3.45e7; // kN/m²
const G: f64 = 1.44e7;
const Q: f64 = -10.0; // kN/m (global −Z)

fn sec() -> FrameSection3D {
    FrameSection3D::new(E, G, 1.2, 0.9, 0.35, 0.5).unwrap()
}

/// Dischinger-type law (rate of creep): φ(t, τ) = Φ(t) − Φ(τ), constant E.
#[derive(Debug)]
struct Dischinger {
    phi_inf: f64,
    days: f64,
    sh_inf: f64,
}

impl Dischinger {
    fn big_phi(&self, t: f64) -> f64 {
        self.phi_inf * (1.0 - (-t / self.days).exp())
    }
}

impl TimeDependentLaw for Dischinger {
    fn creep(&self, t: f64, t0: f64) -> f64 {
        self.big_phi(t) - self.big_phi(t0)
    }
    fn shrinkage(&self, t: f64) -> f64 {
        self.sh_inf * (1.0 - (-t / self.days).exp())
    }
    fn modulus_ratio(&self, _t: f64) -> f64 {
        1.0
    }
}

/// Members along X from `xs`, planar in X–Z (local y = global Z).
fn chain(m: &mut FrameModel3D, xs: &[f64], s: FrameSection3D) -> (Vec<usize>, Vec<usize>) {
    let nodes: Vec<usize> = xs
        .iter()
        .map(|&x| m.add_node(x, 0.0, 0.0).unwrap())
        .collect();
    let mems = nodes
        .windows(2)
        .map(|w| m.add_member(w[0], w[1], s, [0.0, 0.0, 1.0]).unwrap())
        .collect();
    (nodes, mems)
}

fn lin(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect()
}

/// Out-of-plane restraint (Uy, Rx, Rz) of every node.
fn planar(n_nodes: usize) -> Vec<StageBoundary> {
    (0..n_nodes)
        .map(|n| StageBoundary::Fix {
            node: n,
            dofs: [false, true, false, true, false, true],
        })
        .collect()
}

fn fix(node: usize, ux: bool, uz: bool, ry: bool) -> StageBoundary {
    StageBoundary::Fix {
        node,
        dofs: [ux, false, uz, false, ry, false],
    }
}

fn udl(mems: &[usize], q: f64) -> LoadPacket {
    LoadPacket {
        nodal: vec![],
        member: mems
            .iter()
            .map(|&m| FrameMemberLoad::UniformY {
                member_idx: m,
                q_y: q,
            })
            .collect(),
        initial: vec![],
        ..Default::default()
    }
}

/// Mean bending moment conjugate m_z at node j of member (= −Mz_j sign
/// convention free): |Mz| at the j end.
fn mz_j(f: &[f64; 12]) -> f64 {
    f[11]
}

#[test]
fn staged_cantilever_matches_superposition() {
    let mut base = FrameModel3D::new();
    let (nodes, mems) = chain(&mut base, &lin(0.0, 10.0, 4), sec());
    let n = nodes.len();
    let mut bnd = planar(n);
    bnd.push(fix(0, true, true, true));
    let all_b: Vec<usize> = (0..bnd.len()).collect();
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        boundaries: bnd,
        packets: vec![udl(&mems[..2], Q), udl(&mems[2..], Q)],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                duration: 10.0,
                activate_members: vec![(mems[0], 7.0), (mems[1], 7.0)],
                activate_boundaries: all_b,
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                duration: 10.0,
                activate_members: vec![(mems[2], 7.0), (mems[3], 7.0)],
                activate_loads: vec![1],
                ..Default::default()
            },
        ],
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    let fin = r.stage_total(1).unwrap();
    // Root moment: determinate, q·L²/2 = 500 kN·m (|My| at the i end).
    let root = r.to_result(fin).member_end_forces[mems[0]];
    assert!((root[5].abs() - 500.0).abs() < 1e-6, "root {:?}", root);
    // Node at 5 m: stage 1 (5 m cantilever, q) + stage 2 (10 m cantilever,
    // q on [5, 10]); node at 10 m only moves in stage 2.
    let ei = E * 0.35;
    let d1 = Q * 5f64.powi(4) / (8.0 * ei);
    // Unit-load method for q on [a, L] (a = 5, L = 10), deflection at x0.
    let defl = |x0: f64| {
        let (a, l) = (5.0, 10.0);
        let m = |x: f64| {
            if x < a {
                Q * (l - a) * ((l + a) / 2.0 - x)
            } else {
                Q * (l - x).powi(2) / 2.0
            }
        };
        let nseg = 20000;
        let h = x0 / nseg as f64;
        (0..nseg)
            .map(|k| {
                let x = (k as f64 + 0.5) * h;
                m(x) * (x0 - x) * h
            })
            .sum::<f64>()
            / ei
    };
    let u5 = fin.u[nodes[2] * 6 + 2];
    let u10 = fin.u[nodes[4] * 6 + 2];
    assert!(
        (u5 - (d1 + defl(5.0))).abs() < 1e-6 * u5.abs(),
        "{u5} vs {}",
        d1 + defl(5.0)
    );
    assert!(
        (u10 - defl(10.0)).abs() < 1e-6 * u10.abs(),
        "{u10} vs {}",
        defl(10.0)
    );
    // Stage 1 end: node at 10 m not yet active → 0.
    let s1 = r.stage_total(0).unwrap();
    assert_eq!(s1.u[nodes[4] * 6 + 2], 0.0);
    // Everything came from loads.
    let e = &r.stage_ends[1];
    assert_eq!(e.by_source[StageSource::Load as usize], *fin);
}

fn ss_beam(nel: usize) -> (FrameModel3D, Vec<usize>, Vec<usize>, Vec<StageBoundary>) {
    let mut base = FrameModel3D::new();
    let (nodes, mems) = chain(&mut base, &lin(0.0, 20.0, nel), sec());
    let mut bnd = planar(nodes.len());
    bnd.push(fix(nodes[0], true, true, false));
    bnd.push(fix(nodes[nel], false, true, false));
    (base, nodes, mems, bnd)
}

#[test]
fn creep_of_determinate_beam_is_one_plus_phi() {
    let (base, nodes, mems, bnd) = ss_beam(20);
    let law = Dischinger {
        phi_inf: 2.0,
        days: 300.0,
        sh_inf: 0.0,
    };
    let dphi = law.creep(1010.0, 10.0);
    let sm = StagedModel {
        laws: vec![Arc::new(law)],
        member_law: vec![Some(0); mems.len()],
        control: StageControl {
            creep: true,
            shrinkage: false,
            auto_steps: 10,
        },
        packets: vec![udl(&mems, Q)],
        stages: vec![ConstructionStage {
            name: "CS1".into(),
            duration: 1000.0,
            activate_members: mems.iter().map(|&m| (m, 10.0)).collect(),
            activate_boundaries: (0..bnd.len()).collect(),
            activate_loads: vec![0],
            ..Default::default()
        }],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    let mid = nodes[10] * 6 + 2;
    let d0 = r.steps[0].total.u[mid];
    let exact0 = 5.0 * Q * 20f64.powi(4) / (384.0 * E * 0.35);
    assert!((d0 - exact0).abs() < 1e-9 * exact0.abs());
    let dt = r.steps.last().unwrap().total.u[mid];
    let ratio = dt / d0;
    eprintln!("creep ratio {ratio} vs 1+Δφ = {}", 1.0 + dphi);
    assert!(
        (ratio - (1.0 + dphi)).abs() < 2e-3 * (1.0 + dphi),
        "{ratio}"
    );
    // No redistribution in a determinate beam.
    let e = &r.stage_ends[0];
    let cr = &e.by_source[StageSource::Creep as usize];
    assert!(
        cr.f.iter().flatten().all(|v| v.abs() < 1e-6),
        "creep forces {:?}",
        cr.f[10]
    );
    assert!(cr.u[mid] / d0 > 0.0);
}

#[test]
fn shrinkage_shortens_free_beam_without_forces() {
    let (base, nodes, mems, bnd) = ss_beam(4);
    let law = Dischinger {
        phi_inf: 2.0,
        days: 100.0,
        sh_inf: 3e-4,
    };
    let esh = law.shrinkage(507.0) - law.shrinkage(7.0);
    let sm = StagedModel {
        laws: vec![Arc::new(law)],
        member_law: vec![Some(0); mems.len()],
        packets: vec![],
        stages: vec![ConstructionStage {
            name: "CS1".into(),
            duration: 500.0,
            activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
            activate_boundaries: (0..bnd.len()).collect(),
            ..Default::default()
        }],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    let fin = &r.steps.last().unwrap().total;
    let ux = fin.u[nodes[4] * 6];
    assert!((ux + esh * 20.0).abs() < 1e-9, "{ux} vs {}", -esh * 20.0);
    assert!(fin.f.iter().flatten().all(|v| v.abs() < 1e-6));
}

/// X4a: with creep switched off, the step modulus must not keep the
/// φ term — a shrinkage-only run on a restrained beam (where the
/// step modulus sets the restraint force) matches a φ ≡ 0 law
/// exactly, and differs from the creep-on run.
#[test]
fn creep_off_shrinkage_only_matches_zero_phi_law() {
    let run = |phi_inf: f64, creep: bool| {
        let (base, nodes, mems, mut bnd) = ss_beam(4);
        // Restrain axial shortening at both ends.
        bnd.push(fix(nodes[4], true, false, false));
        let law = Dischinger {
            phi_inf,
            days: 100.0,
            sh_inf: 3e-4,
        };
        let sm = StagedModel {
            laws: vec![Arc::new(law)],
            member_law: vec![Some(0); mems.len()],
            control: StageControl {
                creep,
                shrinkage: true,
                auto_steps: 10,
            },
            packets: vec![],
            stages: vec![ConstructionStage {
                name: "CS1".into(),
                duration: 500.0,
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                ..Default::default()
            }],
            boundaries: bnd,
            base,
            ..Default::default()
        };
        let r = sm.analyze().unwrap();
        let fin = &r.steps.last().unwrap().total;
        (fin.u.clone(), fin.f.clone())
    };
    let (u_off, f_off) = run(2.0, false);
    let (u_zero, f_zero) = run(0.0, false);
    assert_eq!(u_off, u_zero, "creep off must match the φ ≡ 0 law");
    assert_eq!(f_off, f_zero, "creep off must match the φ ≡ 0 law");
    // The restraint force is real (test is modulus-sensitive) and
    // creep-on relaxes it, so the three runs are distinguishable.
    let n_off = f_off[0][0].abs();
    assert!(n_off > 1.0, "restrained shrinkage force {n_off}");
    let (_, f_on) = run(2.0, true);
    assert!(
        f_on[0][0].abs() < 0.9 * n_off,
        "creep should relax: {} vs {n_off}",
        f_on[0][0]
    );
}

#[test]
fn temporary_support_release_gives_simple_span_moment() {
    let (base, nodes, mems, mut bnd) = ss_beam(8);
    bnd.push(fix(nodes[4], false, true, false));
    let tmp = bnd.len() - 1;
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        packets: vec![udl(&mems, Q)],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                duration: 0.0,
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                duration: 0.0,
                deactivate_boundaries: vec![tmp],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    // Stage 1: two-span continuous, M over the prop = qL²/8 (L = 10).
    let s1 = r.stage_total(0).unwrap();
    assert!((mz_j(&s1.f[mems[3]]).abs() - 125.0).abs() < 1e-6);
    // Stage 2: simple span 20 m, midspan moment qL²/8 = 500, prop reaction 0.
    let s2 = r.stage_total(1).unwrap();
    assert!(
        (mz_j(&s2.f[mems[3]]).abs() - 500.0).abs() < 1e-6,
        "{:?}",
        s2.f[mems[3]]
    );
    assert!(s2.r[nodes[4] * 6 + 2].abs() < 1e-9);
    let ex = &r.stage_ends[1].by_source[StageSource::Erection as usize];
    assert!(ex.f[mems[3]][11].abs() > 1.0);
}

#[test]
fn member_removal_releases_its_forces() {
    // A beam propped by a vertical strut, strut removed in stage 2.
    let (mut base, nodes, mems, mut bnd) = ss_beam(4);
    let bot = base.add_node(10.0, 0.0, -3.0).unwrap();
    let strut = base
        .add_member(bot, nodes[2], sec(), [1.0, 0.0, 0.0])
        .unwrap();
    bnd.push(StageBoundary::Fix {
        node: bot,
        dofs: [true; 6],
    });
    let mut all = mems.clone();
    all.push(strut);
    let sm = StagedModel {
        member_law: vec![None; all.len()],
        packets: vec![udl(&mems, Q)],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: all.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                deactivate_members: vec![strut],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    let s2 = r.stage_total(1).unwrap();
    // Simple span again: midspan moment 500, both end reactions qL/2 = 100.
    assert!(
        (mz_j(&s2.f[mems[1]]).abs() - 500.0).abs() < 1e-6,
        "{:?}",
        s2.f[mems[1]]
    );
    assert!((s2.r[nodes[0] * 6 + 2] - 100.0).abs() < 1e-6);
    assert!(s2.f[strut].iter().all(|v| *v == 0.0));
}

#[test]
fn creep_redistribution_after_continuity_matches_dischinger() {
    // Two simply supported 20 m spans (10 elements each), made continuous by
    // a short stiff closure at t0 = 28 d; the prop of span B's left end is
    // removed at the same time.  Dischinger (rate-of-creep law, constant
    // E): M_sup(t) = M_cont · (1 − e^{−Δφ}).
    let law = Dischinger {
        phi_inf: 2.0,
        days: 200.0,
        sh_inf: 0.0,
    };
    let gap = 0.002;
    let mut base = FrameModel3D::new();
    let (na, ma) = chain(&mut base, &lin(0.0, 20.0, 10), sec());
    let (nb, mb) = chain(&mut base, &lin(20.0 + gap, 40.0 + gap, 10), sec());
    let stiff = FrameSection3D::new(E, G, 120.0, 90.0, 35.0, 50.0).unwrap();
    let closure = base
        .add_member(na[10], nb[0], stiff, [0.0, 0.0, 1.0])
        .unwrap();
    let mut bnd = planar(base.n_nodes());
    bnd.push(fix(na[0], true, true, false));
    bnd.push(fix(na[10], false, true, false));
    bnd.push(StageBoundary::Fix {
        node: nb[0],
        dofs: [true, false, true, false, false, false],
    });
    let prop_b = bnd.len() - 1;
    bnd.push(fix(nb[10], false, true, false));
    let spans: Vec<usize> = ma.iter().chain(&mb).copied().collect();
    let mut law_of = vec![Some(0); base.n_members()];
    law_of[closure] = None;
    let t_end = 10_000.0;
    let dphi = law.creep(28.0 + t_end, 28.0);
    let sm = StagedModel {
        laws: vec![Arc::new(law)],
        member_law: law_of,
        packets: vec![udl(&spans, Q)],
        control: StageControl {
            creep: true,
            shrinkage: false,
            auto_steps: 48,
        },
        stages: vec![
            ConstructionStage {
                name: "Spans".into(),
                duration: 0.0,
                activate_members: spans.iter().map(|&m| (m, 28.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "Continuity".into(),
                duration: t_end,
                activate_members: vec![(closure, 28.0)],
                deactivate_boundaries: vec![prop_b],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    let fin = r.stage_total(1).unwrap();
    let m_sup = fin.f[closure][5].abs();
    let m_cont = 10.0 * 20f64.powi(2) / 8.0;
    let exact = m_cont * (1.0 - (-dphi).exp());
    eprintln!("support moment {m_sup:.3} vs Dischinger {exact:.3} (Δφ = {dphi:.4})");
    assert!((m_sup - exact).abs() < 0.005 * exact, "{m_sup} vs {exact}");
    // Right after closure: no moment yet.
    let first = r.steps.iter().find(|s| s.stage == 1).unwrap();
    assert!(first.total.f[closure][5].abs() < 0.01 * m_cont);
    // The redistribution is a creep effect.
    let cr = &r.stage_ends[1].by_source[StageSource::Creep as usize];
    assert!((cr.f[closure][5].abs() - m_sup).abs() < 0.02 * m_sup);
}

#[test]
fn tendon_force_fraction_interpolates() {
    let t = StageTendon {
        loads: LoadPacket::default(),
        remaining: vec![(10.0, 0.9), (100.0, 0.8)],
        ..Default::default()
    };
    assert_eq!(t.fraction(0.0), 1.0);
    assert!((t.fraction(5.0) - 0.95).abs() < 1e-12);
    assert!((t.fraction(55.0) - 0.85).abs() < 1e-12);
    assert_eq!(t.fraction(1e4), 0.8);
}

#[test]
fn validation_errors() {
    let (base, _n, mems, bnd) = ss_beam(2);
    let mut sm = StagedModel {
        member_law: vec![None; mems.len()],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    assert!(sm.validate().is_err()); // no stage
    sm.stages.push(ConstructionStage {
        name: "x".into(),
        activate_members: vec![(0, 0.0)],
        ..Default::default()
    });
    assert!(sm.validate().is_err()); // age 0
    sm.stages[0].activate_members = vec![(0, 5.0)];
    sm.stages[0].extra_steps = vec![3.0]; // beyond duration 0
    assert!(sm.validate().is_err());
}

#[test]
fn parabolic_tendon_equivalent_load_is_8pe_over_l2() {
    use structural_analysis::stage::{TendonSpan, tendon_packet};
    // One 20 m member, P = 2000 kN, e = 0 at the ends, −0.5 m at midspan
    // (local y = global Z here).
    let mut base = FrameModel3D::new();
    let (_n, m) = chain(&mut base, &lin(0.0, 20.0, 1), sec());
    let p = 2000.0;
    let pk = tendon_packet(
        &base,
        &[TendonSpan {
            member: m[0],
            dir: 1,
            e: [0.0, -0.5, 0.0],
            p: [p, p],
        }],
    )
    .unwrap();
    let w = 8.0 * p * 0.5 / 400.0; // 20 kN/m upward
    match pk.member[..] {
        [FrameMemberLoad::LinearY { q_i, q_j, .. }] => {
            assert!(
                (q_i - w).abs() < 1e-9 && (q_j - w).abs() < 1e-9,
                "{q_i} {q_j}"
            );
        }
        ref other => panic!("{other:?}"),
    }
    // Anchor forces: ±P along X and the vertical P·e' = ∓P·4f/L = ∓200 kN.
    let (ni, fi) = pk.nodal[0];
    let (_nj, fj) = pk.nodal[1];
    assert_eq!(ni, 0);
    assert!((fi[0] - p).abs() < 1e-9 && (fj[0] + p).abs() < 1e-9);
    assert!(
        (fi[2] + 200.0).abs() < 1e-9 && (fj[2] + 200.0).abs() < 1e-9,
        "{fi:?} {fj:?}"
    );
    // Self-equilibrated: ΣFz = 20·20 − 200 − 200 = 0.
    assert!((w * 20.0 + fi[2] + fj[2]).abs() < 1e-9);
}

#[test]
fn tendon_packet_is_self_equilibrated_with_friction_and_eccentric_ends() {
    use structural_analysis::stage::{TendonSpan, tendon_packet};
    let mut base = FrameModel3D::new();
    let (nodes, m) = chain(&mut base, &lin(0.0, 30.0, 3), sec());
    // Eccentric anchors (0.3 m above), sagging to −0.6, varying force.
    let path = [
        TendonSpan {
            member: m[0],
            dir: 1,
            e: [0.3, -0.2, -0.5],
            p: [3000.0, 2900.0],
        },
        TendonSpan {
            member: m[1],
            dir: 1,
            e: [-0.5, -0.6, -0.5],
            p: [2900.0, 2800.0],
        },
        TendonSpan {
            member: m[2],
            dir: 1,
            e: [-0.5, -0.2, 0.3],
            p: [2800.0, 2700.0],
        },
    ];
    let pk = tendon_packet(&base, &path).unwrap();
    // Sum of forces (X, Z) and moment about Y at the origin.
    let (mut fx, mut fz, mut my) = (0.0, 0.0, 0.0);
    let xs = lin(0.0, 30.0, 3);
    for (n, f) in &pk.nodal {
        let x = xs[nodes.iter().position(|k| k == n).unwrap()];
        fx += f[0];
        fz += f[2];
        // M_Y = z·Fx − x·Fz (z = 0 on the axis).
        my += f[4] - x * f[2];
    }
    for l in &pk.member {
        let i = l.member_idx();
        let x0 = xs[i];
        match *l {
            FrameMemberLoad::UniformAxial { q_x, .. } => fx += q_x * 10.0,
            FrameMemberLoad::LinearY { q_i, q_j, .. } => {
                let r = (q_i + q_j) / 2.0 * 10.0;
                let xc = x0 + 10.0 * (q_i + 2.0 * q_j) / (3.0 * (q_i + q_j));
                fz += r;
                my -= xc * r;
            }
            ref o => panic!("{o:?}"),
        }
    }
    assert!(
        fx.abs() < 1e-6 && fz.abs() < 1e-6 && my.abs() < 1e-5,
        "{fx} {fz} {my}"
    );
    // Applied to a simply supported beam: reactions vanish (internal load).
    let mut bnd = planar(nodes.len());
    bnd.push(fix(nodes[0], true, true, false));
    bnd.push(fix(nodes[3], false, true, false));
    let sm = StagedModel {
        member_law: vec![None; m.len()],
        tendons: vec![StageTendon {
            loads: pk,
            remaining: vec![],
            ..Default::default()
        }],
        stages: vec![ConstructionStage {
            name: "PS".into(),
            activate_members: m.iter().map(|&k| (k, 7.0)).collect(),
            activate_boundaries: (0..bnd.len()).collect(),
            activate_tendons: vec![0],
            ..Default::default()
        }],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    let t = r.stage_total(0).unwrap();
    for n in [nodes[0], nodes[3]] {
        for d in [0, 2] {
            assert!(
                t.r[n * 6 + d].abs() < 1e-6,
                "reaction {n}/{d} = {}",
                t.r[n * 6 + d]
            );
        }
    }
    // Concrete axial force = −P at each member (determinate).
    let f = r.to_result(t).member_end_forces;
    assert!((f[m[1]][0] - 2900.0).abs() < 1e-6, "{:?}", f[m[1]]);
    // Moment at midspan = −P·e (primary only, determinate): P = 2850 at the
    // middle of member 1? use the i end of member 1: M = P·e = 2900·(−0.5).
    assert!(
        (f[m[1]][5].abs() - 2900.0 * 0.5).abs() < 1e-6,
        "{:?}",
        f[m[1]]
    );
}

#[test]
fn tendon_span_remaining_fractions_act_per_span() {
    // F4: per-span remaining curves scale each span packet
    // independently in the time steps.
    let build = |span_mode: bool| {
        let mut base = FrameModel3D::new();
        let (nodes, m) = chain(&mut base, &lin(0.0, 20.0, 2), sec());
        let path: Vec<TendonSpan> = (0..2)
            .map(|i| TendonSpan {
                member: m[i],
                dir: 1,
                e: [-0.4, -0.5, -0.4],
                p: [2000.0, 2000.0],
            })
            .collect();
        let pk = tendon_packet(&base, &path).unwrap();
        let (span_loads, span_remaining) = if span_mode {
            (
                path.iter()
                    .map(|sp| tendon_packet(&base, std::slice::from_ref(sp)).unwrap())
                    .collect(),
                vec![vec![(100.0, 0.5)], vec![(100.0, 0.9)]],
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let mut bnd = planar(nodes.len());
        bnd.push(fix(nodes[0], true, true, false));
        bnd.push(fix(nodes[2], false, true, false));
        let sm = StagedModel {
            member_law: vec![None; m.len()],
            tendons: vec![StageTendon {
                name: String::new(),
                loads: pk,
                remaining: vec![(100.0, 0.7)],
                span_loads,
                span_remaining,
            }],
            stages: vec![ConstructionStage {
                name: "PS".into(),
                duration: 100.0,
                activate_members: m.iter().map(|&k| (k, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_tendons: vec![0],
                ..Default::default()
            }],
            boundaries: bnd,
            base,
            ..Default::default()
        };
        let r = sm.analyze().unwrap();
        let t = r.stage_total(0).unwrap().clone();
        r.to_result(&t).member_end_forces
    };
    let uniform = build(false);
    let spanned = build(true);
    // Axial force in member 0 follows its span fraction (0.5 vs 0.7).
    assert!(
        (spanned[0][0] - 1000.0).abs() < 1.0,
        "span0 axial {}",
        spanned[0][0]
    );
    assert!(
        (uniform[0][0] - 1400.0).abs() < 1.0,
        "uniform axial {}",
        uniform[0][0]
    );
    assert!(
        (spanned[1][0] - 1800.0).abs() < 1.0,
        "span1 {}",
        spanned[1][0]
    );
}

/// X4c (upgrading X4b item 7): a load group / tendon first
/// applied while part of it lands on an inactive member or a
/// node with no active member is refused by name (stage,
/// source, group/tendon name, member/node) instead of the
/// load silently never acting.
#[test]
fn load_and_tendon_on_inactive_member_warn_by_name() {
    let build = |loads: bool, tendons: bool| {
        let (base, nodes, mems, mut bnd) = ss_beam(2);
        // Clamp the root rotation: with only member 0 erected
        // it is a cantilever.
        bnd.push(fix(nodes[0], false, false, true));
        let mut packet = udl(&mems, Q);
        packet.name = "LG1".into();
        packet
            .nodal
            .push((nodes[2], [0.0, 0.0, -50.0, 0.0, 0.0, 0.0]));
        StagedModel {
            member_law: vec![None; mems.len()],
            packets: vec![packet],
            tendons: vec![StageTendon {
                name: "T1".into(),
                loads: udl(&mems[1..], -Q),
                remaining: vec![],
                ..Default::default()
            }],
            stages: vec![ConstructionStage {
                name: "CS1".into(),
                // Only the first member is erected; the packet
                // and the tendon also load the second.
                activate_members: vec![(mems[0], 7.0)],
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: if loads { vec![0] } else { vec![] },
                activate_tendons: if tendons { vec![0] } else { vec![] },
                ..Default::default()
            }],
            boundaries: bnd,
            base,
            ..Default::default()
        }
    };
    let err = build(true, false).analyze().unwrap_err().to_string();
    assert!(
        err.contains("CS1")
            && err.contains("Dead Load")
            && err.contains("LG1")
            && err.contains("inactive member(s) [1]")
            && err.contains("node(s) [2]")
            && err.contains("activate the elements first"),
        "load-group refusal must be named: {err}"
    );
    let err = build(false, true).analyze().unwrap_err().to_string();
    assert!(
        err.contains("CS1")
            && err.contains("Tendon")
            && err.contains("T1")
            && err.contains("inactive member(s) [1]"),
        "tendon refusal must be named: {err}"
    );
    // Legal: defined but never activated — no error, no force.
    let r = build(false, false).analyze().unwrap();
    let t = r.stage_total(0).unwrap();
    assert!(t.f.iter().flatten().all(|v| *v == 0.0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

/// X4c legal anchor: activating members and applying their
/// load group / tendon in the same stage is legal and gives
/// exactly the two-stage (erect, then load) result; a zero
/// load on an inactive member is legal too.
#[test]
fn same_stage_activation_and_load_is_legal_and_unchanged() {
    let build = |same_stage: bool| {
        let (base, nodes, mems, mut bnd) = ss_beam(2);
        bnd.push(fix(nodes[0], false, false, true));
        let mut packet = udl(&mems, Q);
        packet.name = "LG1".into();
        let mut zero = udl(&mems[1..], 0.0);
        zero.name = "ZERO".into();
        let mut stages = vec![ConstructionStage {
            name: "CS1".into(),
            activate_members: if same_stage {
                mems.iter().map(|&m| (m, 7.0)).collect()
            } else {
                vec![(mems[0], 7.0)]
            },
            activate_boundaries: (0..bnd.len()).collect(),
            activate_loads: if same_stage { vec![0, 1] } else { vec![1] },
            activate_tendons: if same_stage { vec![0] } else { vec![] },
            ..Default::default()
        }];
        if !same_stage {
            stages.push(ConstructionStage {
                name: "CS2".into(),
                activate_members: vec![(mems[1], 7.0)],
                activate_loads: vec![0],
                activate_tendons: vec![0],
                ..Default::default()
            });
        }
        StagedModel {
            member_law: vec![None; mems.len()],
            packets: vec![packet, zero],
            tendons: vec![StageTendon {
                name: "T1".into(),
                loads: udl(&mems[1..], -Q),
                remaining: vec![],
                ..Default::default()
            }],
            stages,
            boundaries: bnd,
            base,
            ..Default::default()
        }
    };
    let a = build(true).analyze().unwrap();
    let b = build(false).analyze().unwrap();
    let (ta, tb) = (a.stage_total(0).unwrap(), b.stage_total(1).unwrap());
    for m in 0..2 {
        for k in 0..12 {
            assert!(
                (ta.f[m][k] - tb.f[m][k]).abs() < 1e-9 * tb.f[m][k].abs().max(1.0),
                "member {m} comp {k}: {} vs {}",
                ta.f[m][k],
                tb.f[m][k]
            );
        }
    }
    // X4d: displacements and reactions also agree value by
    // value, not only member forces.
    for (label, va, vb) in [("u", &ta.u, &tb.u), ("r", &ta.r, &tb.r)] {
        assert_eq!(va.len(), vb.len(), "{label} length");
        for (i, (x, y)) in va.iter().zip(vb).enumerate() {
            assert!(
                (x - y).abs() < 1e-9 * y.abs().max(1.0),
                "{label}[{i}] same-stage {x} vs two-stage {y}"
            );
        }
    }
    assert!(a.warnings.is_empty() && b.warnings.is_empty());
}

/// X4c: switching a load group off after its member was
/// removed is a phantom subtraction — refused by name (the
/// removal already released the load).  Switching it off
/// while the member is still active stays legal.
#[test]
fn loads_off_after_member_removal_is_refused_by_name() {
    let build = |off_stage: usize| {
        let (base, nodes, mems, mut bnd) = ss_beam(2);
        bnd.push(fix(nodes[0], false, false, true));
        let mut packet = udl(&mems[1..], Q);
        packet.name = "LG1".into();
        let mut stages = vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                deactivate_members: vec![mems[1]],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS3".into(),
                ..Default::default()
            },
        ];
        stages[off_stage].deactivate_loads = vec![0];
        StagedModel {
            member_law: vec![None; mems.len()],
            packets: vec![packet],
            stages,
            boundaries: bnd,
            base,
            ..Default::default()
        }
    };
    // Off in CS3, after the CS2 removal: phantom.
    let err = build(2).analyze().unwrap_err().to_string();
    assert!(
        err.contains("CS3")
            && err.contains("LG1")
            && err.contains("phantom")
            && err.contains("before removing"),
        "phantom subtraction must be named: {err}"
    );
    // Off in the same stage as the removal is the same
    // phantom (members deactivate before loads switch off).
    let err = build(1).analyze().unwrap_err().to_string();
    assert!(err.contains("phantom"), "{err}");
    // Off while still active (CS1 itself is a no-op ordering
    // in one stage, so use a dedicated legal sequence):
    let (base, nodes, mems, mut bnd) = ss_beam(2);
    bnd.push(fix(nodes[0], false, false, true));
    let mut packet = udl(&mems[1..], Q);
    packet.name = "LG1".into();
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        packets: vec![packet],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                deactivate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS3".into(),
                deactivate_members: vec![mems[1]],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    let t = r.stage_total(2).unwrap();
    assert!(
        t.f[mems[0]].iter().all(|v| v.abs() < 1e-9),
        "load off then removal leaves no force: {:?}",
        t.f[mems[0]]
    );
}

/// X4c: a tendon time-dependent loss increment on a removed
/// member keeps the named warning + partial (no tendons-off
/// switch exists), and reinstalling the member afterwards
/// names the stale tendon — neither refuses the run.
#[test]
fn tendon_loss_on_removed_member_warns_by_name() {
    let (base, nodes, mems, mut bnd) = ss_beam(2);
    bnd.push(fix(nodes[0], false, false, true));
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        tendons: vec![StageTendon {
            name: "T1".into(),
            loads: udl(&mems[1..], -Q),
            remaining: vec![(10.0, 0.5)],
            ..Default::default()
        }],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_tendons: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                duration: 100.0,
                deactivate_members: vec![mems[1]],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS3".into(),
                activate_members: vec![(mems[1], 7.0)],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    assert!(
        r.warnings.iter().any(|w| w.contains("T1")
            && w.contains("loss increment dropped")
            && w.contains("no tendons-off switch")
            && w.contains("partial")),
        "tendon loss drop must be named: {:?}",
        r.warnings
    );
    assert!(
        r.warnings.iter().any(|w| w.contains("CS3")
            && w.contains("T1")
            && w.contains("reactivated after removal")
            && w.contains("partial")),
        "stale tendon on reinstallation must be named: {:?}",
        r.warnings
    );
}

/// X4b item 8: removing a spring releases its current force —
/// a propped beam returns to the simple-span state, exactly as
/// with a released rigid prop.
#[test]
fn spring_removal_releases_its_force() {
    let (base, nodes, mems, mut bnd) = ss_beam(4);
    let mut k = [[0.0; 6]; 6];
    k[2][2] = 1.0e6; // stiff vertical spring at midspan
    bnd.push(StageBoundary::Spring(structural_analysis::NodeSpring3D {
        node: nodes[2],
        k,
        only: Default::default(),
    }));
    let spring_b = bnd.len() - 1;
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        packets: vec![udl(&mems, Q)],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                deactivate_boundaries: vec![spring_b],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    // Stage 1: propped, midspan moment well below simple span.
    let s1 = r.stage_total(0).unwrap();
    assert!(
        mz_j(&s1.f[mems[1]]).abs() < 400.0,
        "propped moment {:?}",
        s1.f[mems[1]]
    );
    // Stage 2: spring gone, simple span qL²/8 = 500, end
    // reactions qL/2 = 100 — the release did the work.
    let s2 = r.stage_total(1).unwrap();
    assert!(
        (mz_j(&s2.f[mems[1]]).abs() - 500.0).abs() < 1e-4,
        "released moment {:?}",
        s2.f[mems[1]]
    );
    assert!((s2.r[nodes[0] * 6 + 2] - 100.0).abs() < 1e-4);
    assert!((s2.r[nodes[4] * 6 + 2] - 100.0).abs() < 1e-4);
    let ex = &r.stage_ends[1].by_source[StageSource::Erection as usize];
    assert!(
        ex.f[mems[1]][11].abs() > 1.0,
        "erection source carries the release"
    );
}

/// X4b item 8: removing an elastic link releases its internal
/// force — two linked beams, load on one, link removed: the
/// loaded beam returns to simple-span, the other to zero.
#[test]
fn elastic_link_removal_releases_its_force() {
    let mut base = FrameModel3D::new();
    let (na, ma) = chain(&mut base, &lin(0.0, 20.0, 4), sec());
    // Second beam offset in +Y (chain builds along X at y = 0;
    // add its nodes manually).
    let nb: Vec<usize> = lin(0.0, 20.0, 4)
        .iter()
        .map(|&x| base.add_node(x, 5.0, 0.0).unwrap())
        .collect();
    let mb: Vec<usize> = nb
        .windows(2)
        .map(|w| base.add_member(w[0], w[1], sec(), [0.0, 0.0, 1.0]).unwrap())
        .collect();
    let mut bnd = planar(base.n_nodes());
    for n in [na[0], nb[0]] {
        bnd.push(fix(n, true, true, false));
    }
    for n in [na[4], nb[4]] {
        bnd.push(fix(n, false, true, false));
    }
    // Vertical link at midspan (local z = −global Z here).
    bnd.push(StageBoundary::Link(structural_analysis::Link3D::Elastic {
        node_i: na[2],
        node_j: nb[2],
        k: [0.0, 0.0, 1.0e7, 0.0, 0.0, 0.0],
        ref_vec: [1.0, 0.0, 0.0],
        only: Default::default(),
    }));
    let link_b = bnd.len() - 1;
    let all: Vec<usize> = ma.iter().chain(&mb).copied().collect();
    let sm = StagedModel {
        member_law: vec![None; all.len()],
        packets: vec![udl(&ma, Q)],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: all.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                deactivate_boundaries: vec![link_b],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    // Stage 1: the link shares the load with beam B.
    let s1 = r.stage_total(0).unwrap();
    assert!(
        mz_j(&s1.f[mb[1]]).abs() > 50.0,
        "beam B must carry load via the link: {:?}",
        s1.f[mb[1]]
    );
    // Stage 2: link removed with release — beam A simple span
    // (500), beam B back to zero.
    let s2 = r.stage_total(1).unwrap();
    assert!(
        (mz_j(&s2.f[ma[1]]).abs() - 500.0).abs() < 1e-3,
        "beam A moment {:?}",
        s2.f[ma[1]]
    );
    assert!(
        s2.f[mb[1]].iter().all(|v| v.abs() < 1e-3),
        "beam B must unload fully: {:?}",
        s2.f[mb[1]]
    );
}

/// X4b item 8: rigid-link removal is refused by name (its
/// constraint force is not tracked), never silently dropped.
#[test]
fn rigid_link_removal_is_refused() {
    let (base, nodes, mems, mut bnd) = ss_beam(2);
    bnd.push(StageBoundary::Link(structural_analysis::Link3D::Rigid {
        master: nodes[0],
        slave: nodes[2],
        dofs: [false, false, true, false, false, false],
    }));
    let link_b = bnd.len() - 1;
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        packets: vec![udl(&mems, Q)],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                deactivate_boundaries: vec![link_b],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let err = sm.analyze().unwrap_err();
    assert!(
        format!("{err}").contains("rigid link"),
        "error must name the rigid link: {err}"
    );
}

/// X4b item 8 (residual): a member removed and reinstalled
/// while its load packet stays active is named — the member
/// loads are not reapplied and a later deactivation would
/// subtract a load that is not acting.
#[test]
fn reactivation_under_active_packet_warns() {
    let (base, nodes, mems, mut bnd) = ss_beam(4);
    // Clamped ends: removing a middle member leaves two stable
    // cantilevers.
    bnd.push(fix(nodes[0], false, false, true));
    bnd.push(fix(nodes[4], true, false, true));
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        packets: vec![udl(&mems, Q)],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                deactivate_members: vec![mems[1]],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS3".into(),
                activate_members: vec![(mems[1], 7.0)],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("reactivated after removal")),
        "reactivation must be named: {:?}",
        r.warnings
    );
}

/// X4b item 8 (X4c batch C): removing a spring / elastic link
/// whose node carries no active member skips the force
/// release — named as a partial warning per kind, never
/// silent.  CS2 removes member 1 (isolating node 2) and the
/// boundary in the same stage; member 0 stays a cantilever.
#[test]
fn spring_and_link_removal_without_active_member_warns() {
    let build = |link: bool| {
        let (base, nodes, mems, mut bnd) = ss_beam(2);
        bnd.push(fix(nodes[0], false, false, true));
        if link {
            bnd.push(StageBoundary::Link(structural_analysis::Link3D::Elastic {
                node_i: nodes[1],
                node_j: nodes[2],
                k: [0.0, 0.0, 1.0e7, 0.0, 0.0, 0.0],
                ref_vec: [1.0, 0.0, 0.0],
                only: Default::default(),
            }));
        } else {
            let mut k = [[0.0; 6]; 6];
            k[2][2] = 1.0e6;
            bnd.push(StageBoundary::Spring(structural_analysis::NodeSpring3D {
                node: nodes[2],
                k,
                only: Default::default(),
            }));
        }
        let boundary = bnd.len() - 1;
        StagedModel {
            member_law: vec![None; mems.len()],
            packets: vec![udl(&mems, Q)],
            stages: vec![
                ConstructionStage {
                    name: "CS1".into(),
                    activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                    activate_boundaries: (0..bnd.len()).collect(),
                    activate_loads: vec![0],
                    ..Default::default()
                },
                ConstructionStage {
                    name: "CS2".into(),
                    deactivate_members: vec![mems[1]],
                    deactivate_boundaries: vec![boundary],
                    ..Default::default()
                },
            ],
            boundaries: bnd,
            base,
            ..Default::default()
        }
    };
    let r = build(false).analyze().unwrap();
    assert!(
        r.warnings.iter().any(|w| w.contains("CS2")
            && w.contains("spring at node 2")
            && w.contains("no active member")
            && w.contains("release is skipped")
            && w.contains("partial")),
        "spring skip must be named: {:?}",
        r.warnings
    );
    let r = build(true).analyze().unwrap();
    assert!(
        r.warnings.iter().any(|w| w.contains("CS2")
            && w.contains("elastic link 1–2")
            && w.contains("no active member")
            && w.contains("release is skipped")
            && w.contains("partial")),
        "link skip must be named: {:?}",
        r.warnings
    );
}

/// X4c batch C: tendon stale branch without any loss
/// increment — stressed in CS1, its member removed in CS2
/// and reinstalled in CS3: the reinstallation warning names
/// the tendon (batch A naming), and no loss-drop warning
/// appears (remaining is empty).
#[test]
fn tendon_stale_on_reinstallation_warns_by_name() {
    let (base, nodes, mems, mut bnd) = ss_beam(2);
    bnd.push(fix(nodes[0], false, false, true));
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        tendons: vec![StageTendon {
            name: "T1".into(),
            loads: udl(&mems[1..], -Q),
            remaining: vec![],
            ..Default::default()
        }],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_tendons: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                deactivate_members: vec![mems[1]],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS3".into(),
                activate_members: vec![(mems[1], 7.0)],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    assert!(
        r.warnings.iter().any(|w| w.contains("CS3")
            && w.contains("tendon(s) ['T1']")
            && w.contains("reactivated after removal")
            && w.contains("not reapplied")
            && w.contains("partial")),
        "stale tendon must be named: {:?}",
        r.warnings
    );
    assert!(
        !r.warnings.iter().any(|w| w.contains("loss increment")),
        "no loss increment exists in this model: {:?}",
        r.warnings
    );
}

/// X4d benchmark 1 (negative triplet, isolated): a member
/// load, a nodal load and a tendon each landing on inactive
/// structure on their own are refused by name and produce no
/// result at all (`Err`, not a partial result).  The batch-A
/// test above combines member+nodal in one packet; here each
/// leg stands alone so one leg cannot mask another.
#[test]
fn x4d_inactive_refusal_triplet_member_nodal_tendon() {
    // Only member 0 erected (cantilever from the clamped
    // root); member 1 / node 2 carry no active member.
    let build = |packet: LoadPacket, tendon: Option<LoadPacket>| {
        let (base, nodes, mems, mut bnd) = ss_beam(2);
        bnd.push(fix(nodes[0], false, false, true));
        let has_tendon = tendon.is_some();
        StagedModel {
            member_law: vec![None; mems.len()],
            packets: vec![packet],
            tendons: tendon
                .map(|loads| StageTendon {
                    name: "T1".into(),
                    loads,
                    remaining: vec![],
                    ..Default::default()
                })
                .into_iter()
                .collect(),
            stages: vec![ConstructionStage {
                name: "CS1".into(),
                activate_members: vec![(mems[0], 7.0)],
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                activate_tendons: if has_tendon { vec![0] } else { vec![] },
                ..Default::default()
            }],
            boundaries: bnd,
            base,
            ..Default::default()
        }
    };
    // (a) Member load only, on the inactive member 1.
    let mut p = udl(&[1], Q);
    p.name = "LG-M".into();
    let err = build(p, None).analyze().unwrap_err().to_string();
    assert!(
        err.contains("CS1")
            && err.contains("LG-M")
            && err.contains("inactive member(s) [1]")
            && !err.contains("node(s)"),
        "member-only refusal must be named: {err}"
    );
    // (b) Nodal load only, on node 2 (no active member).
    let p = LoadPacket {
        name: "LG-N".into(),
        nodal: vec![(2, [0.0, 0.0, -50.0, 0.0, 0.0, 0.0])],
        ..Default::default()
    };
    let err = build(p, None).analyze().unwrap_err().to_string();
    assert!(
        err.contains("CS1")
            && err.contains("LG-N")
            && err.contains("node(s) [2]")
            && !err.contains("inactive member"),
        "nodal-only refusal must be named: {err}"
    );
    // (c) Tendon only, on the inactive member 1 (legal empty
    // load packet alongside, so the tendon is the culprit).
    let err = build(LoadPacket::default(), Some(udl(&[1], -Q)))
        .analyze()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("CS1")
            && err.contains("Tendon")
            && err.contains("T1")
            && err.contains("inactive member(s) [1]"),
        "tendon-only refusal must be named: {err}"
    );
}

/// X4d benchmark 5 (indeterminate removal): a clamped–
/// clamped beam propped at midspan by a stiff spring; the
/// spring is removed in CS2.  The post-removal state must
/// equal the one-shot (never propped) clamped–clamped beam
/// value by value (u / f / r), match the closed form
/// (end moment qL²/12, midspan qL²/24, reactions qL/2), and
/// every stage must balance: ΣRz = −Q·L = 200 (the spring
/// reaction included in CS1).
#[test]
fn x4d_indeterminate_spring_removal_matches_one_shot_and_balance() {
    let build = |propped: bool| {
        let (base, nodes, mems, mut bnd) = ss_beam(4);
        // Clamp both end rotations: clamped–clamped (twice
        // indeterminate in bending), spring adds a third.
        bnd.push(fix(nodes[0], false, false, true));
        bnd.push(fix(nodes[4], true, false, true));
        let mut stages = vec![ConstructionStage {
            name: "CS1".into(),
            activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
            activate_boundaries: (0..bnd.len()).collect(),
            activate_loads: vec![0],
            ..Default::default()
        }];
        if propped {
            let mut k = [[0.0; 6]; 6];
            k[2][2] = 1.0e6;
            bnd.push(StageBoundary::Spring(structural_analysis::NodeSpring3D {
                node: nodes[2],
                k,
                only: Default::default(),
            }));
            let spring_b = bnd.len() - 1;
            stages[0].activate_boundaries = (0..bnd.len()).collect();
            stages.push(ConstructionStage {
                name: "CS2".into(),
                deactivate_boundaries: vec![spring_b],
                ..Default::default()
            });
        }
        StagedModel {
            member_law: vec![None; mems.len()],
            packets: vec![udl(&mems, Q)],
            stages,
            boundaries: bnd,
            base,
            ..Default::default()
        }
    };
    let staged = build(true).analyze().unwrap();
    let one_shot = build(false).analyze().unwrap();
    // Per-stage equilibrium identity: ΣRz (+ spring force in
    // CS1) = −Q·L = 200.  Reactions carry constrained DOFs
    // only (the spring force is not a constrained reaction —
    // the same caliber as the static solver), so the spring
    // term enters explicitly as −k·u_mid.
    for (label, r, stage, spring) in [
        ("propped CS1", &staged, 0usize, true),
        ("released CS2", &staged, 1, false),
        ("one-shot", &one_shot, 0, false),
    ] {
        let t = r.stage_total(stage).unwrap();
        let sum_rz: f64 = (0..5).map(|n| t.r[n * 6 + 2]).sum();
        let spring_force = if spring { -1.0e6 * t.u[2 * 6 + 2] } else { 0.0 };
        assert!(
            (sum_rz + spring_force + Q * 20.0).abs() < 1e-6 * 200.0,
            "{label}: sum Rz {sum_rz} + spring {spring_force} vs hand {}",
            -Q * 20.0
        );
    }
    // CS1 really is propped: the spring carries a real share
    // (hand: it is the only other vertical support, and the
    // end reactions alone sum to well under 200).
    let s1 = staged.stage_total(0).unwrap();
    let spring_force = -1.0e6 * s1.u[2 * 6 + 2];
    assert!(
        spring_force > 10.0,
        "spring must carry load in CS1: {spring_force}"
    );
    // Post-removal = one-shot, value by value.
    let (a, b) = (
        staged.stage_total(1).unwrap(),
        one_shot.stage_total(0).unwrap(),
    );
    for (label, va, vb) in [("u", &a.u, &b.u), ("r", &a.r, &b.r)] {
        assert_eq!(va.len(), vb.len());
        for (i, (x, y)) in va.iter().zip(vb).enumerate() {
            assert!(
                (x - y).abs() < 1e-9 * y.abs().max(1.0),
                "{label}[{i}] post-removal {x} vs one-shot {y}"
            );
        }
    }
    for m in 0..4 {
        for k in 0..12 {
            assert!(
                (a.f[m][k] - b.f[m][k]).abs() < 1e-9 * b.f[m][k].abs().max(1.0),
                "f[{m}][{k}] post-removal {} vs one-shot {}",
                a.f[m][k],
                b.f[m][k]
            );
        }
    }
    // Closed form (clamped–clamped, q = |Q| = 10, L = 20):
    // end moment qL²/12, midspan qL²/24, end reactions qL/2.
    let q = Q.abs();
    assert!(
        (a.f[0][5].abs() - q * 400.0 / 12.0).abs() < 1e-6 * q * 400.0,
        "end moment {} vs hand {}",
        a.f[0][5],
        q * 400.0 / 12.0
    );
    assert!(
        (mz_j(&a.f[1]).abs() - q * 400.0 / 24.0).abs() < 1e-6 * q * 400.0,
        "midspan moment {} vs hand {}",
        mz_j(&a.f[1]),
        q * 400.0 / 24.0
    );
    assert!(
        (a.r[2] - q * 10.0).abs() < 1e-6 * q * 10.0,
        "Rz0 {}",
        a.r[2]
    );
    assert!(
        (a.r[4 * 6 + 2] - q * 10.0).abs() < 1e-6 * q * 10.0,
        "Rz4 {}",
        a.r[4 * 6 + 2]
    );
    assert!(a.r[2 * 6 + 2].abs() < 1e-9, "spring reaction released");
}

/// X4d benchmark 10a (stage/linear cross-caliber): one stage
/// with everything active from the start must reproduce the
/// plain static case of the same model value by value
/// (displacements, reactions, member end forces), and the
/// closed-form midspan moment qL²/8 anchors both.
#[test]
fn x4d_single_stage_all_active_matches_static_case() {
    use structural_analysis::Dof3D;
    let (base, nodes, mems, bnd) = ss_beam(4);
    let sm = StagedModel {
        member_law: vec![None; mems.len()],
        packets: vec![udl(&mems, Q)],
        stages: vec![ConstructionStage {
            name: "CS1".into(),
            activate_members: mems.iter().map(|&m| (m, 7.0)).collect(),
            activate_boundaries: (0..bnd.len()).collect(),
            activate_loads: vec![0],
            ..Default::default()
        }],
        boundaries: bnd,
        base: base.clone(),
        ..Default::default()
    };
    let staged = sm.analyze().unwrap();
    let t = staged.stage_total(0).unwrap().clone();
    let staged_result = staged.to_result(&t);
    // Static twin: same members, same restraints (planar +
    // pin/roller), same member loads (local y = global Z).
    let mut m = base;
    for n in &nodes {
        for dof in [Dof3D::Uy, Dof3D::Rx, Dof3D::Rz] {
            m.fix_dof(*n, dof, 0.0).unwrap();
        }
    }
    m.fix_dof(nodes[0], Dof3D::Ux, 0.0).unwrap();
    m.fix_dof(nodes[0], Dof3D::Uz, 0.0).unwrap();
    m.fix_dof(nodes[4], Dof3D::Uz, 0.0).unwrap();
    for &mem in &mems {
        m.add_uniform_y(mem, Q).unwrap();
    }
    let statik = m.solve().unwrap();
    for (label, va, vb) in [
        ("u", &staged_result.displacements, &statik.displacements),
        ("r", &staged_result.reactions, &statik.reactions),
    ] {
        assert_eq!(va.len(), vb.len(), "{label} length");
        for (i, (x, y)) in va.iter().zip(vb).enumerate() {
            assert!(
                (x - y).abs() < 1e-9 * y.abs().max(1.0),
                "{label}[{i}] staged {x} vs static {y}"
            );
        }
    }
    for mem in 0..mems.len() {
        for k in 0..12 {
            let (x, y) = (
                staged_result.member_end_forces[mem][k],
                statik.member_end_forces[mem][k],
            );
            assert!(
                (x - y).abs() < 1e-9 * y.abs().max(1.0),
                "f[{mem}][{k}] staged {x} vs static {y}"
            );
        }
    }
    // Closed-form anchor on both calibers: qL²/8 = 500.
    assert!((mz_j(&t.f[mems[1]]).abs() - 500.0).abs() < 1e-6);
    assert!((statik.member_end_forces[mems[1]][11].abs() - 500.0).abs() < 1e-6);
}
