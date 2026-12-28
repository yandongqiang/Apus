//! B3a — semi-rigid (spring) beam end fixity benchmarks.
//!
//! Independent closed-form references (slope–deflection with end
//! springs), evaluated independently of the condensation code:
//!
//! * cantilever, wall spring `Ks`, tip load `P`:
//!   `δ = PL³/(3EI) + PL²/Ks`, wall moment `PL` (spring moment is
//!   recovered, not masked — pitfall 1);
//! * both ends spring `Ks`, UDL, nodes rotationally fixed:
//!   `M = (qL²/12)·Ks/(Ks + 2EI/L)`;
//! * one spring end + one rigid end, UDL:
//!   `M_spring = (qL²/12)·Ks/(Ks + 4EI/L)`,
//!   `M_rigid = (qL²/12)·(Ks + 6EI/L)/(Ks + 4EI/L)`;
//! * torsion spring: `θ = TL/(GJ) + T/Ks`;
//! * limits `Ks → 0` = pin, `Ks → ∞` = rigid;
//! * buckling load factor strictly between pinned and rigid
//!   (geometric stiffness must not treat a spring as rigid —
//!   pitfall 3).

#![allow(non_snake_case)]

use structural_analysis::{
    Dof3D, EigenOptions, EndFixity, EndReleases3D, FrameModel3D, FrameSection3D, FrameSolver3D,
    buckling_analysis,
};

fn section() -> FrameSection3D {
    // E=200GPa G=80GPa A=1e-3 Iy=1e-6 Iz=2e-6 J=3e-6.
    FrameSection3D::new(200e9, 80e9, 1e-3, 1e-6, 2e-6, 3e-6).unwrap()
}

/// Beam along global X, ref [0,0,1]: local y = global Z (bending about
/// local y, index 1/4, stiffness E·Iy), local z = −global Y.
fn beam(L: f64, fixity: [EndFixity; 6]) -> FrameModel3D {
    let mut m = FrameModel3D::new();
    let i = m.add_node(0.0, 0.0, 0.0).unwrap();
    let j = m.add_node(L, 0.0, 0.0).unwrap();
    let idx = m.add_member(i, j, section(), [0.0, 0.0, 1.0]).unwrap();
    m.set_member_releases(idx, EndReleases3D::from_fixity_array(fixity))
        .unwrap();
    m
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

#[test]
fn cantilever_wall_spring_deflection_and_moment() {
    let (l, p) = (4.0_f64, 10_000.0_f64);
    let ei = section().E() * section().iy();
    let ks = 2.0 * ei / l;
    let mut fix = [EndFixity::Rigid; 6];
    fix[1] = EndFixity::Spring(ks);
    let mut m = beam(l, fix);
    m.fix_node(0).unwrap();
    m.add_nodal_load(1, 0.0, -p, 0.0, 0.0, 0.0, 0.0).unwrap();
    let res = FrameSolver3D::from_model(&m).unwrap().solve().unwrap();
    let uy = res.displacement(1, Dof3D::Uy).unwrap();
    let expect = p * l.powi(3) / (3.0 * ei) + p * l * l / ks;
    assert!(rel(uy.abs(), expect) < 1e-9, "δ={uy} expect {expect}");
    let f = res.member_end_forces(0).unwrap();
    // Spring end moment recovered (not masked): |M_i| = P·L.
    assert!(
        rel(f[4].abs(), p * l) < 1e-9,
        "M_i={} expect {}",
        f[4],
        p * l
    );
}

#[test]
fn both_end_springs_udl_end_moment() {
    let (l, q) = (4.0_f64, 5_000.0_f64);
    let ei = section().E() * section().iy();
    let ks = 3.0 * ei / l;
    let mut fix = [EndFixity::Rigid; 6];
    fix[1] = EndFixity::Spring(ks);
    fix[4] = EndFixity::Spring(ks);
    let mut m = beam(l, fix);
    m.fix_node(0).unwrap();
    m.fix_node(1).unwrap();
    m.add_uniform_z(0, q).unwrap();
    let res = FrameSolver3D::from_model(&m).unwrap().solve().unwrap();
    let f = res.member_end_forces(0).unwrap();
    let expect = (q * l * l / 12.0) * ks / (ks + 2.0 * ei / l);
    assert!(
        rel(f[4].abs(), expect) < 1e-9,
        "M_i={} expect {expect}",
        f[4]
    );
    assert!(
        rel(f[10].abs(), expect) < 1e-9,
        "M_j={} expect {expect}",
        f[10]
    );
}

#[test]
fn one_spring_one_rigid_udl_end_moments() {
    let (l, q) = (4.0_f64, 5_000.0_f64);
    let ei = section().E() * section().iy();
    let ks = 1.5 * ei / l;
    let mut fix = [EndFixity::Rigid; 6];
    fix[1] = EndFixity::Spring(ks);
    let mut m = beam(l, fix);
    m.fix_node(0).unwrap();
    m.fix_node(1).unwrap();
    m.add_uniform_z(0, q).unwrap();
    let res = FrameSolver3D::from_model(&m).unwrap().solve().unwrap();
    let f = res.member_end_forces(0).unwrap();
    let m_spring = (q * l * l / 12.0) * ks / (ks + 4.0 * ei / l);
    let m_rigid = (q * l * l / 12.0) * (ks + 6.0 * ei / l) / (ks + 4.0 * ei / l);
    assert!(
        rel(f[4].abs(), m_spring) < 1e-9,
        "M_i={} expect {m_spring}",
        f[4]
    );
    assert!(
        rel(f[10].abs(), m_rigid) < 1e-9,
        "M_j={} expect {m_rigid}",
        f[10]
    );
}

#[test]
fn torsion_spring_rotation() {
    let (l, t) = (3.0_f64, 2_000.0_f64);
    let gj = section().G() * section().j();
    let ks = gj / l;
    let mut fix = [EndFixity::Rigid; 6];
    fix[0] = EndFixity::Spring(ks);
    let mut m = beam(l, fix);
    m.fix_node(0).unwrap();
    m.add_nodal_load(1, 0.0, 0.0, 0.0, t, 0.0, 0.0).unwrap();
    let res = FrameSolver3D::from_model(&m).unwrap().solve().unwrap();
    let rx = res.displacement(1, Dof3D::Rx).unwrap();
    let expect = t * l / gj + t / ks;
    assert!(rel(rx.abs(), expect) < 1e-9, "θ={rx} expect {expect}");
    let f = res.member_end_forces(0).unwrap();
    assert!(
        rel(f[3].abs(), t) < 1e-9,
        "spring torque recovered: {}",
        f[3]
    );
}

#[test]
fn spring_limits_match_pin_and_rigid() {
    let (l, q) = (4.0_f64, 5_000.0_f64);
    let ei = section().E() * section().iy();
    let run = |f1: EndFixity| {
        let mut fix = [EndFixity::Rigid; 6];
        fix[1] = f1;
        fix[4] = f1;
        let mut m = beam(l, fix);
        m.fix_node(0).unwrap();
        m.fix_node(1).unwrap();
        m.add_uniform_z(0, q).unwrap();
        let res = FrameSolver3D::from_model(&m).unwrap().solve().unwrap();
        res.member_end_forces(0).unwrap()[4].abs()
    };
    let pin = run(EndFixity::Pin);
    let rigid = run(EndFixity::Rigid);
    assert!(pin < 1e-6, "pin end moment {pin}");
    assert!(rel(rigid, q * l * l / 12.0) < 1e-9);
    let tiny = run(EndFixity::Spring(1e-9 * ei / l));
    let huge = run(EndFixity::Spring(1e9 * ei / l));
    assert!(tiny < 1e-5 * rigid, "Ks→0 tends to pin: {tiny} vs {rigid}");
    assert!(
        rel(huge, rigid) < 1e-6,
        "Ks→∞ tends to rigid: {huge} vs {rigid}"
    );
}

#[test]
fn condensed_spring_stiffness_symmetric() {
    let ei = section().E() * section().iy();
    let mut fix = [EndFixity::Rigid; 6];
    fix[0] = EndFixity::Spring(1.0e6);
    fix[1] = EndFixity::Spring(2.0 * ei / 4.0);
    fix[5] = EndFixity::Pin;
    let m = beam(4.0, fix);
    let elem = m.member(0).unwrap();
    let k = elem
        .stiffness_with_releases((0.0, 0.0, 0.0), (4.0, 0.0, 0.0))
        .unwrap();
    for i in 0..12 {
        for j in 0..12 {
            let scale = k[i][j].abs().max(k[j][i].abs()).max(1.0);
            assert!(
                (k[i][j] - k[j][i]).abs() / scale < 1e-9,
                "K[{i}][{j}] asymmetric"
            );
        }
    }
    // Spring DOF keeps a positive diagonal (not zeroed like a pin).
    assert!(k[4][4] > 0.0, "spring diagonal {}", k[4][4]);
    // Pin DOF row/column exactly zero.
    for j in 0..12 {
        assert_eq!(k[11][j], 0.0);
        assert_eq!(k[j][11], 0.0);
    }
}

#[test]
fn buckling_factor_between_pinned_and_rigid() {
    // Segmented beam, end fixity on the two outer ends only, end
    // translations pinned and end node rotations fixed: Pin =
    // pinned-pinned, Rigid = fixed-fixed, Spring strictly between.
    // If geometric stiffness treated a spring as rigid (pitfall 3)
    // the spring factor would equal the rigid one.
    let l = 4.0_f64;
    let n = 8usize;
    let ei = section().E() * section().iz();
    let run = |f: EndFixity| {
        let mut m = FrameModel3D::new();
        for i in 0..=n {
            let id = m.add_node(l * i as f64 / n as f64, 0.0, 0.0).unwrap();
            m.fix_dof(id, Dof3D::Uz, 0.0).unwrap();
            m.fix_dof(id, Dof3D::Rx, 0.0).unwrap();
            m.fix_dof(id, Dof3D::Ry, 0.0).unwrap();
        }
        for i in 0..n {
            m.add_member(i, i + 1, section(), [0.0, 1.0, 0.0]).unwrap();
        }
        let mut first = [EndFixity::Rigid; 6];
        first[2] = f;
        m.set_member_releases(0, EndReleases3D::from_fixity_array(first))
            .unwrap();
        let mut last = [EndFixity::Rigid; 6];
        last[5] = f;
        m.set_member_releases(n - 1, EndReleases3D::from_fixity_array(last))
            .unwrap();
        m.fix_dof(0, Dof3D::Ux, 0.0).unwrap();
        m.fix_dof(0, Dof3D::Uy, 0.0).unwrap();
        m.fix_dof(0, Dof3D::Rz, 0.0).unwrap();
        m.fix_dof(n, Dof3D::Uy, 0.0).unwrap();
        m.fix_dof(n, Dof3D::Rz, 0.0).unwrap();
        let unit = vec![-1.0; n];
        buckling_analysis(&m, &unit, None, 1, true, EigenOptions::default())
            .unwrap()
            .factors[0]
    };
    let pinned = run(EndFixity::Pin);
    let spring = run(EndFixity::Spring(2.0 * ei / l));
    let rigid = run(EndFixity::Rigid);
    assert!(pinned < spring, "pinned {pinned} < spring {spring}");
    assert!(spring < rigid, "spring {spring} < rigid {rigid}");
}

#[test]
fn moving_load_influence_spring_end_moment() {
    // Pitfall 2 (moving-load path): unit load at midspan of a beam
    // with both-end springs Ks: end moment (PL/8)·Ks/(Ks+2EI/L),
    // read off the influence line (equivalent loads condensed with
    // the spring share, not the pin formula).
    use structural_analysis::moving::{LaneGeometry, ResponseComponent};
    let l = 4.0_f64;
    let ei = section().E() * section().iy();
    let ks = 2.0 * ei / l;
    let mut fix = [EndFixity::Rigid; 6];
    fix[1] = EndFixity::Spring(ks);
    fix[4] = EndFixity::Spring(ks);
    let mut m = beam(l, fix);
    // Translations fixed both ends, rotations free (spring-restrained
    // through the member); out-of-plane restrained.
    for n in 0..2 {
        for d in [Dof3D::Ux, Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Rz] {
            m.fix_dof(n, d, 0.0).unwrap();
        }
    }
    let lane = LaneGeometry {
        members: vec![0],
        eccentricity: 0.0,
        subdivisions: 4,
    };
    let st = m.lane_stations(&lane).unwrap();
    let t = FrameSolver3D::from_model(&m)
        .unwrap()
        .influence_table(&st, [0.0, -1.0, 0.0], 0.0)
        .unwrap();
    let idx = ResponseComponent::MemberForce {
        member: 0,
        index: 4,
    }
    .index(t.n_nodes);
    let line = t.line(idx);
    let s = t.s();
    let mid = s
        .iter()
        .zip(&line)
        .min_by(|a, b| {
            (a.0 - l / 2.0)
                .abs()
                .partial_cmp(&(b.0 - l / 2.0).abs())
                .unwrap()
        })
        .map(|(_, v)| *v)
        .unwrap();
    let expect = (l / 8.0) * ks / (ks + 2.0 * ei / l);
    assert!(
        rel(mid.abs(), expect) < 1e-9,
        "moving IL midspan spring moment {mid} expect {expect}"
    );
}

#[test]
fn p_delta_spring_between_pin_and_rigid() {
    // Pitfall 3 (P-Δ path): axial + lateral load on a cantilever
    // column; tip drift with a base spring lies strictly between
    // rigid-base and pinned-base (pinned via a soft spring, a true
    // pin base is a mechanism for a lone column).
    use structural_analysis::p_delta_iterate;
    let (l, p_ax, p_lat) = (4.0_f64, 2_000.0_f64, 1_000.0_f64);
    let ei = section().E() * section().iy();
    let drift = |fixity: EndFixity| -> f64 {
        let mut fix = [EndFixity::Rigid; 6];
        fix[1] = fixity;
        let mut m = beam(l, fix);
        m.fix_node(0).unwrap();
        // Axial compression + lateral tip load (local y bending).
        m.add_nodal_load(1, -p_ax, -p_lat, 0.0, 0.0, 0.0, 0.0)
            .unwrap();
        let out = p_delta_iterate(&[(&m, 1.0)], 50, 1e-12).unwrap();
        assert!(out.converged);
        let r = FrameSolver3D::from_model_with_axial(&m, Some(&out.axial))
            .unwrap()
            .solve()
            .unwrap();
        r.displacement(1, Dof3D::Uy).unwrap().abs()
    };
    let rigid = drift(EndFixity::Rigid);
    let spring = drift(EndFixity::Spring(2.0 * ei / l));
    let soft = drift(EndFixity::Spring(0.01 * ei / l));
    assert!(rigid < spring && spring < soft, "{rigid} {spring} {soft}");
    // P-Δ amplification present in all three (drift > linear).
    let linear = p_lat * l.powi(3) / (3.0 * ei);
    assert!(rigid > linear, "rigid {rigid} linear {linear}");
}

#[test]
fn stage_creep_spring_end_moment_unchanged() {
    // Pitfall 10: homogeneous creep of a both-ends-spring beam under
    // UDL must not redistribute the end moment (the creep-history
    // correction uses condensed equivalent loads; the uncondensed
    // form distorted spring/pin ends).
    use std::sync::Arc;
    use structural_analysis::FrameMemberLoad;
    use structural_analysis::stage::{
        ConstructionStage, LoadPacket, StageBoundary, StageControl, StagedModel, TimeDependentLaw,
    };
    #[derive(Debug)]
    struct Law;
    impl TimeDependentLaw for Law {
        fn creep(&self, t: f64, t0: f64) -> f64 {
            2.0 * ((1.0 - (-t / 100.0).exp()) - (1.0 - (-t0 / 100.0).exp()))
        }
        fn shrinkage(&self, _t: f64) -> f64 {
            0.0
        }
        fn modulus_ratio(&self, _t: f64) -> f64 {
            1.0
        }
    }
    let (l, q) = (4.0_f64, 5_000.0_f64);
    let ei = section().E() * section().iy();
    let ks = 3.0 * ei / l;
    let mut fix = [EndFixity::Rigid; 6];
    fix[1] = EndFixity::Spring(ks);
    fix[4] = EndFixity::Spring(ks);
    let base = beam(l, fix);
    let bnd: Vec<StageBoundary> = (0..2)
        .map(|n| StageBoundary::Fix {
            node: n,
            dofs: [true; 6],
        })
        .collect();
    let sm = StagedModel {
        laws: vec![Arc::new(Law)],
        member_law: vec![Some(0)],
        control: StageControl {
            creep: true,
            shrinkage: false,
            auto_steps: 10,
        },
        packets: vec![LoadPacket {
            nodal: vec![],
            member: vec![FrameMemberLoad::UniformZ {
                member_idx: 0,
                q_z: q,
            }],
            initial: vec![],
            ..Default::default()
        }],
        stages: vec![ConstructionStage {
            name: "CS1".into(),
            duration: 1000.0,
            activate_members: vec![(0, 10.0)],
            activate_boundaries: vec![0, 1],
            activate_loads: vec![0],
            ..Default::default()
        }],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    let r = sm.analyze().unwrap();
    let fin = r.steps.last().unwrap().total.f[0];
    let expect = (q * l * l / 12.0) * ks / (ks + 2.0 * ei / l);
    assert!(
        rel(fin[4].abs(), expect) < 1e-6,
        "creep spring end moment {} expect {expect}",
        fin[4]
    );
}
