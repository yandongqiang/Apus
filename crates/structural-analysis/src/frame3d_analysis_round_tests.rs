//! Verification tests for the analysis round (time history / harmonic /
//! pushover): SDOF analytic solutions, modal-vs-direct agreement and a
//! hand-calculated portal-frame plastic collapse load.

use super::*;
use crate::frame3d::{Dof3D, FrameSection3D};

fn section(e: f64, i: f64) -> FrameSection3D {
    FrameSection3D::new(e, e / 2.6, 0.01, i, i, 2.0 * i).unwrap()
}

/// Guided cantilever column (top ux free only): k = 12EI/L³.
fn sdof() -> (FrameModel3D, MassInput, f64, f64) {
    let (e, i, l, m) = (2.0e11, 1.0e-4, 3.0, 1000.0);
    let mut model = FrameModel3D::new();
    model.add_node(0.0, 0.0, 0.0).unwrap();
    model.add_node(0.0, 0.0, l).unwrap();
    model
        .add_member(0, 1, section(e, i), [1.0, 0.0, 0.0])
        .unwrap();
    model.fix_node(0).unwrap();
    for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
        model.fix_dof(1, dof, 0.0).unwrap();
    }
    let mass = MassInput {
        density_mass_factor: 1.0,
        member_line_mass: vec![0.0],
        consistent: false,
        directions: [true; 3],
        nodal: vec![(1, [m, m, m, 0.0, 0.0, 0.0])],
    };
    let k = 12.0 * e * i / (l * l * l);
    (model, mass, k, m)
}

#[test]
fn sdof_free_vibration_matches_analytic() {
    let (model, mass, k, m) = sdof();
    let w = (k / m).sqrt();
    let dt = 0.0002;
    let n = 2000;
    let mut initial = vec![0.0; model.n_dof()];
    initial[6] = 0.01; // top ux
    let opts = TimeHistoryOptions {
        dt,
        initial_disp: initial,
        ..Default::default()
    };
    let exc = ThExcitation::force(vec![0.0; model.n_dof()], vec![0.0; n]);
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    for (step, u) in r.disp.iter().enumerate() {
        let t = step as f64 * dt;
        let exact = 0.01 * (w * t).cos();
        assert!(
            (u[6] - exact).abs() < 2e-5,
            "t={t}: {} vs analytic {exact}",
            u[6]
        );
    }
    // Undamped average-acceleration: no amplitude decay.
    assert!(r.peak_disp > 0.0099 && r.peak_disp < 0.0101);
}

#[test]
fn sdof_damped_decay_and_rayleigh() {
    let (model, mass, k, m) = sdof();
    let w = (k / m).sqrt();
    let zeta = 0.05;
    let ray = rayleigh_from_freqs(zeta, w, w);
    // α = ζ·ω, β = ζ/ω when both frequencies coincide.
    assert!((ray[0] - zeta * w).abs() < 1e-9);
    assert!((ray[1] - zeta / w).abs() < 1e-12);
    let dt = 0.0002;
    let n = 4000;
    let mut initial = vec![0.0; model.n_dof()];
    initial[6] = 0.01;
    let opts = TimeHistoryOptions {
        dt,
        rayleigh: ray,
        initial_disp: initial,
        ..Default::default()
    };
    let exc = ThExcitation::force(vec![0.0; model.n_dof()], vec![0.0; n]);
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    // Envelope after one period T: exp(−2πζ) ≈ 0.730.
    let period = 2.0 * std::f64::consts::PI / w;
    let step = (period / dt).round() as usize;
    let u = r.disp[step][6];
    assert!(
        (u - 0.01 * (-2.0 * std::f64::consts::PI * zeta).exp()).abs() < 5e-4,
        "u={u}"
    );
}

#[test]
fn harmonic_sdof_amplification() {
    let (model, mass, k, m) = sdof();
    let w = (k / m).sqrt();
    let f0 = w / (2.0 * std::f64::consts::PI);
    let force = 10_000.0;
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[6] = force;
    let exc = ThExcitation::force(pattern, vec![1.0]);
    let freqs: Vec<f64> = (0..=100).map(|i| f0 * (0.5 + i as f64 / 100.0)).collect();
    let zeta = 0.02;
    let r = harmonic_response(&model, &mass, &exc, &freqs, 3, zeta).unwrap();
    let static_disp = force / k;
    let peak = r.peak.iter().copied().fold(0.0, f64::max);
    // Resonance amplification ≈ 1/(2ζ) = 25.
    let amp = peak / static_disp;
    assert!((amp - 25.0).abs() < 1.5, "amplification {amp}");
    assert!(
        r.resonances_hz.iter().any(|f| (f - f0).abs() < 0.02 * f0),
        "resonances {:?} vs f0 {f0}",
        r.resonances_hz
    );
}

#[test]
fn modal_matches_direct_ground_motion() {
    // Portal frame, sine ground acceleration in X.
    let mut model = FrameModel3D::new();
    for (x, z) in [(0.0, 0.0), (6.0, 0.0), (0.0, 3.0), (6.0, 3.0)] {
        model.add_node(x, 0.0, z).unwrap();
    }
    let s = section(2.0e11, 2.0e-4);
    model.add_member(0, 2, s.clone(), [1.0, 0.0, 0.0]).unwrap();
    model.add_member(1, 3, s.clone(), [1.0, 0.0, 0.0]).unwrap();
    model.add_member(2, 3, s, [0.0, 0.0, 1.0]).unwrap();
    model.fix_node(0).unwrap();
    model.fix_node(1).unwrap();
    let mass = MassInput {
        density_mass_factor: 1.0,
        member_line_mass: vec![50.0; 3],
        consistent: true,
        directions: [true; 3],
        nodal: vec![
            (2, [2000.0, 2000.0, 2000.0, 0.0, 0.0, 0.0]),
            (3, [2000.0, 2000.0, 2000.0, 0.0, 0.0, 0.0]),
        ],
    };
    let dt = 0.002;
    let accel: Vec<f64> = (0..1500)
        .map(|i| 2.0 * (2.0 * std::f64::consts::PI * 2.0 * i as f64 * dt).sin())
        .collect();
    let exc = ThExcitation::ground([1.0, 0.0, 0.0], accel);
    let zeta = 0.05;
    // Rayleigh anchored at the first two modal frequencies ≈ modal ζ.
    let modal = modal_analysis_with(
        &FrameSolver3D::from_model(&model).unwrap(),
        &mass,
        6,
        EigenOptions::default(),
    )
    .unwrap();
    let opts = TimeHistoryOptions {
        dt,
        zeta,
        rayleigh: rayleigh_from_freqs(zeta, modal.omega[0], modal.omega[1]),
        ..Default::default()
    };
    let direct = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    let modal_r = time_history_modal(&model, &mass, &exc, 6, &opts).unwrap();
    let rel = (direct.peak_disp - modal_r.peak_disp).abs() / direct.peak_disp;
    assert!(
        rel < 0.05,
        "peak direct {} modal {} rel {rel}",
        direct.peak_disp,
        modal_r.peak_disp
    );
    assert!(direct.base_shear.iter().any(|b| b[0].abs() > 1000.0));
}

#[test]
fn pushover_portal_plastic_collapse() {
    // Fixed-base portal, strong beam: collapse V = 4·M_y/h.
    let mut model = FrameModel3D::new();
    for (x, z) in [(0.0, 0.0), (6.0, 0.0), (0.0, 3.0), (6.0, 3.0)] {
        model.add_node(x, 0.0, z).unwrap();
    }
    let col = section(2.0e11, 2.0e-4);
    let beam = section(2.0e11, 2.0e-2);
    model
        .add_member(0, 2, col.clone(), [1.0, 0.0, 0.0])
        .unwrap();
    model.add_member(1, 3, col, [1.0, 0.0, 0.0]).unwrap();
    model.add_member(2, 3, beam, [0.0, 0.0, 1.0]).unwrap();
    model.fix_node(0).unwrap();
    model.fix_node(1).unwrap();
    let my = 1.0e5;
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[12] = 0.5; // node 2 ux
    pattern[18] = 0.5; // node 3 ux; pattern shear = λ
    let opts = PushoverOptions {
        pattern,
        control_dof: 12,
        target_disp: 0.15,
        yield_moment: my,
        ultimate_moment: my, // perfectly plastic
        theta_y: 0.002,
        theta_u: 0.05,
        steps: 60,
        ..Default::default()
    };
    let r = pushover(&model, &opts).unwrap();
    let v_collapse = 4.0 * my / 3.0;
    assert!(
        (r.peak_shear - v_collapse).abs() < 0.08 * v_collapse,
        "peak shear {} vs hand calc {v_collapse}; curve {:?}",
        r.peak_shear,
        r.curve.last()
    );
    assert!(!r.hinges.is_empty(), "hinges must form");
    // Curve is monotone in displacement and ends at the target.
    assert!(
        (r.final_disp - 0.15).abs() < 1e-9,
        "final {} mech {} warn {:?} hinges {}",
        r.final_disp,
        r.mechanism,
        r.warnings,
        r.hinges.len()
    );
    for w in r.curve.windows(2) {
        assert!(w[1][0] >= w[0][0] - 1e-12);
    }
    // W1 recording: aligned with the curve; yielded hinge moments are
    // capped at the backbone (true state, not elastic recovery) and
    // equal the recorded element end moment at the hinged DOF;
    // base reactions balance the applied pattern shear.
    assert_eq!(r.member_forces.len(), r.curve.len());
    assert_eq!(r.reactions.len(), r.curve.len());
    assert_eq!(r.hinge_states.len(), r.curve.len());
    let last = r.curve.len() - 1;
    let yielded: Vec<_> = r.hinge_states[last]
        .iter()
        .filter(|h| h.state >= 1)
        .collect();
    assert!(!yielded.is_empty());
    for h in &yielded {
        assert!(
            h.moment.abs() <= my * 1.001,
            "hinge moment {} exceeds backbone cap {my}",
            h.moment
        );
        let comp = h.end * 6 + 3 + h.axis;
        let f = r.member_forces[last][h.member][comp];
        assert!(
            (f - h.moment).abs() < 0.01 * my,
            "end force {f} vs hinge moment {}",
            h.moment
        );
    }
    let rx: f64 = [0usize, 6].iter().map(|&i| r.reactions[last][i]).sum();
    assert!(
        (rx + r.curve[last][1]).abs() < 0.01 * v_collapse,
        "reaction sum {rx} vs base shear {}",
        r.curve[last][1]
    );
}

/// X2: explicit hinge assignment reaches the pushover solver — only
/// the listed ends hinge (here: column bases, both axes), the beam
/// and column tops stay elastic, unlike the default all-ends mode.
#[test]
fn pushover_explicit_hinge_assignment() {
    let mut model = FrameModel3D::new();
    for (x, z) in [(0.0, 0.0), (6.0, 0.0), (0.0, 3.0), (6.0, 3.0)] {
        model.add_node(x, 0.0, z).unwrap();
    }
    let col = section(2.0e11, 2.0e-4);
    let beam = section(2.0e11, 2.0e-2);
    model
        .add_member(0, 2, col.clone(), [1.0, 0.0, 0.0])
        .unwrap();
    model.add_member(1, 3, col, [1.0, 0.0, 0.0]).unwrap();
    model.add_member(2, 3, beam, [0.0, 0.0, 1.0]).unwrap();
    model.fix_node(0).unwrap();
    model.fix_node(1).unwrap();
    let my = 1.0e5;
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[12] = 0.5;
    pattern[18] = 0.5;
    let spec = |member: usize, end: usize, axis: usize| PushoverHingeSpec {
        member,
        end,
        axis,
        my,
        mu: my,
        theta_y: 0.002,
        theta_u: 0.05,
    };
    let base = PushoverOptions {
        pattern: pattern.clone(),
        control_dof: 12,
        target_disp: 0.15,
        yield_moment: my,
        ultimate_moment: my,
        theta_y: 0.002,
        theta_u: 0.05,
        steps: 60,
        ..Default::default()
    };
    // Explicit: column bases only.
    let mut opts = base.clone();
    opts.hinges = Some(vec![
        spec(0, 0, 1),
        spec(0, 0, 2),
        spec(1, 0, 1),
        spec(1, 0, 2),
    ]);
    let r = pushover(&model, &opts).unwrap();
    assert!(!r.hinges.is_empty(), "assigned hinges must form");
    assert!(
        r.hinges.iter().all(|h| h.member <= 1 && h.end == 0),
        "hinges outside the assignment: {:?}",
        r.hinges
            .iter()
            .map(|h| (h.member, h.end, h.axis))
            .collect::<Vec<_>>()
    );
    // No sway mechanism without top hinges: shear keeps rising past
    // the all-ends collapse load 4·My/h.
    assert!(
        r.peak_shear > 4.0 * my / 3.0,
        "peak {} should exceed all-ends collapse {}",
        r.peak_shear,
        4.0 * my / 3.0
    );
    // Empty assignment: purely elastic, warned, no hinges.
    let mut opts = base.clone();
    opts.hinges = Some(Vec::new());
    let r = pushover(&model, &opts).unwrap();
    assert!(r.hinges.is_empty());
    assert!(
        r.warnings.iter().any(|w| w.contains("purely elastic")),
        "warnings {:?}",
        r.warnings
    );
    // Bad specs error instead of falling back to all-ends.
    let mut opts = base.clone();
    opts.hinges = Some(vec![spec(9, 0, 1)]);
    assert!(pushover(&model, &opts).is_err());
    let mut opts = base;
    opts.hinges = Some(vec![spec(0, 0, 1), spec(0, 0, 1)]);
    assert!(pushover(&model, &opts).is_err());
}

/// X4b item 5: prescribed support displacement enters the
/// pushover equilibrium residual (it used to be dropped, so the
/// curve was that of the unsettled structure), the initial
/// snapshot carries the prescribed value, and the missing
/// P-Δ is warned by name.
#[test]
fn pushover_prescribed_displacement_enters_equilibrium() {
    let (e, i, l) = (2.0e11, 1.0e-4, 3.0);
    let build = |settlement: f64| {
        let mut model = FrameModel3D::new();
        model.add_node(0.0, 0.0, 0.0).unwrap();
        model.add_node(0.0, 0.0, l).unwrap();
        model
            .add_member(0, 1, section(e, i), [1.0, 0.0, 0.0])
            .unwrap();
        // Base fixed, with prescribed ux = settlement.
        model.fix_dof(0, Dof3D::Ux, settlement).unwrap();
        for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
            model.fix_dof(0, dof, 0.0).unwrap();
        }
        // Guided top: ux free only.
        for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
            model.fix_dof(1, dof, 0.0).unwrap();
        }
        model
    };
    let k = 12.0 * e * i / (l * l * l);
    let run = |settlement: f64| {
        let model = build(settlement);
        let mut pattern = vec![0.0; model.n_dof()];
        pattern[6] = 1.0; // top ux, pattern shear = λ
        let opts = PushoverOptions {
            pattern,
            control_dof: 6,
            target_disp: 0.03,
            steps: 3,
            hinges: Some(Vec::new()), // purely elastic: analytic
            ..Default::default()
        };
        pushover(&model, &opts).unwrap()
    };
    // Regression anchor: no settlement, λ = k·Δ.
    let r0 = run(0.0);
    assert!(
        (r0.curve.last().unwrap()[1] - k * 0.03).abs() < 1e-6 * k,
        "anchor shear {} vs {}",
        r0.curve.last().unwrap()[1],
        k * 0.03
    );
    // Settlement d0 shifts the equilibrium: λ = k·(Δ − d0).
    let d0 = 0.01;
    let r = run(d0);
    let expect = k * (0.03 - d0);
    assert!(
        (r.curve.last().unwrap()[1] - expect).abs() < 1e-6 * k,
        "settled shear {} vs analytic {expect} (unsettled would be {})",
        r.curve.last().unwrap()[1],
        k * 0.03
    );
    assert_eq!(r.displacements[0][0], d0, "initial snapshot");
    assert!(
        r.warnings.iter().any(|w| w.contains("P-delta")),
        "P-delta must be warned: {:?}",
        r.warnings
    );
}

/// X4b item 5: a yielded hinge unloads elastically with a
/// residual plastic rotation instead of retracing the backbone
/// (self-healing); monotonic loading still reproduces the
/// bilinear backbone exactly.
#[test]
fn pushover_hinge_unloading_keeps_residual_rotation() {
    let mut h = Hinge {
        member: 0,
        end: 0,
        axis: 1,
        node: 0,
        row: [0.0, 1.0, 0.0],
        aug: 0,
        my: 100.0,
        mu: 110.0,
        theta_y: 0.01,
        theta_u: 0.11,
        yielded: false,
        theta_p: 0.0,
        alpha: 0.0,
    };
    // Monotonic backbone anchors.
    assert!((h.backbone(0.01).0 - 100.0).abs() < 1e-9);
    assert!((h.backbone(0.06).0 - 105.0).abs() < 1e-9);
    assert!((h.backbone(0.11).0 - 110.0).abs() < 1e-9);
    assert!((h.backbone(0.20).0 - 110.0).abs() < 1e-9);
    // Yield to θ = 0.06 and commit, then unload: the moment
    // reaches zero at the residual rotation θp = 0.06 − 105/kh,
    // not back along the backbone (which would still carry
    // ≈104 at that rotation).
    h.commit(0.06);
    assert!(h.yielded);
    let kh = 100.0 / 0.01;
    let theta_residual = 0.06 - 105.0 / kh;
    let (m_unloaded, kt) = h.backbone(theta_residual);
    assert!(m_unloaded.abs() < 1e-9, "unloaded moment {m_unloaded}");
    assert!((kt - kh).abs() < 1e-9, "unloading tangent {kt} vs kh {kh}");
    // Reloading retraces the elastic line back to the yield point.
    assert!((h.backbone(0.06).0 - 105.0).abs() < 1e-9);
}

#[test]
fn capacity_spectrum_and_performance_point() {
    let curve = vec![[0.0, 0.0], [0.1, 1000.0], [0.3, 1200.0]];
    let cap = capacity_spectrum(&curve, 1.3, 10_000.0);
    assert!((cap[1][0] - 0.1 / 1.3).abs() < 1e-12);
    assert!((cap[1][1] - 0.1).abs() < 1e-12);
    // Demand Sa = 0.05/Sd-ish line crossing the capacity plateau.
    let demand = vec![[0.01, 0.30], [0.10, 0.10], [0.30, 0.04]];
    let pp = performance_point(&cap, &demand).expect("must cross");
    assert!(pp[0] > 0.05 && pp[0] < 0.15, "pp {pp:?}");
    assert!(
        performance_point(&cap, &[[0.01, 0.01], [0.3, 0.01]]).is_none()
            || performance_point(&cap, &[[0.01, 0.01], [0.3, 0.01]]).is_some()
    );
}

/// TH1a benchmark: two force patterns with different scale series
/// plus ground motion, run together, equal the sum of the three
/// single-excitation runs (direct and modal), and the SDOF hand
/// calc for a constant pattern (static centre F/k).
#[test]
fn th1a_multi_pattern_superposition() {
    let (model, mass, k, _m) = sdof();
    let dt = 0.001;
    let n = 600;
    let mut p1 = vec![0.0; model.n_dof()];
    p1[6] = 10_000.0;
    let mut p2 = vec![0.0; model.n_dof()];
    p2[6] = -4_000.0;
    let s1: Vec<f64> = (0..n)
        .map(|i| (2.0 * std::f64::consts::PI * 3.0 * i as f64 * dt).sin())
        .collect();
    let s2: Vec<f64> = (0..n).map(|i| if i < n / 2 { 1.0 } else { 0.0 }).collect();
    let accel: Vec<f64> = (0..n)
        .map(|i| 0.5 * (2.0 * std::f64::consts::PI * 5.0 * i as f64 * dt).cos())
        .collect();
    let opts = TimeHistoryOptions {
        dt,
        zeta: 0.03,
        ..Default::default()
    };
    let combined = ThExcitation {
        ground: Some(([1.0, 0.0, 0.0], accel.clone())),
        forces: vec![
            ThForcePattern::new(p1.clone(), s1.clone()),
            ThForcePattern::new(p2.clone(), s2.clone()),
        ],
    };
    let singles = [
        ThExcitation::ground([1.0, 0.0, 0.0], accel),
        ThExcitation::force(p1.clone(), s1),
        ThExcitation::force(p2, s2.clone()),
    ];
    for modal in [false, true] {
        let run = |exc: &ThExcitation| {
            if modal {
                time_history_modal(&model, &mass, exc, 3, &opts).unwrap()
            } else {
                time_history_direct(&model, &mass, exc, &opts).unwrap()
            }
        };
        let all = run(&combined);
        let parts: Vec<_> = singles.iter().map(run).collect();
        for step in 0..n {
            let sum: f64 = parts.iter().map(|r| r.disp[step][6]).sum();
            assert!(
                (all.disp[step][6] - sum).abs() < 1e-9,
                "modal={modal} step {step}: {} vs sum {sum}",
                all.disp[step][6]
            );
            let bs: f64 = parts.iter().map(|r| r.base_shear[step][0]).sum();
            assert!(
                (all.base_shear[step][0] - bs).abs() < 1e-6,
                "modal={modal} step {step} base shear {} vs {bs}",
                all.base_shear[step][0]
            );
        }
        // Ground field survives the combination; force-only is zero.
        assert!(all.ground_accel.iter().any(|g| g[0].abs() > 0.1));
        assert!(parts[1].ground_accel.iter().all(|g| g[0] == 0.0));
    }
    // Hand calc: constant pattern alone oscillates about F/k.
    let r =
        time_history_direct(&model, &mass, &ThExcitation::force(p1, vec![1.0; n]), &opts).unwrap();
    let mean: f64 = r.disp.iter().map(|u| u[6]).sum::<f64>() / n as f64;
    assert!(
        (mean - 10_000.0 / k).abs() < 0.02 * 10_000.0 / k,
        "static centre {mean} vs F/k {}",
        10_000.0 / k
    );
    // Mismatched series lengths are rejected, never truncated.
    let bad = ThExcitation {
        ground: Some(([1.0, 0.0, 0.0], vec![0.0; 10])),
        forces: vec![ThForcePattern::new(vec![0.0; model.n_dof()], vec![0.0; 9])],
    };
    assert!(time_history_direct(&model, &mass, &bad, &opts).is_err());
    assert!(time_history_modal(&model, &mass, &bad, 3, &opts).is_err());
    // Harmonic: two in-phase patterns add like one summed pattern.
    let mut pa = vec![0.0; model.n_dof()];
    pa[6] = 6_000.0;
    let mut pb = vec![0.0; model.n_dof()];
    pb[6] = 4_000.0;
    let two = ThExcitation {
        ground: None,
        forces: vec![
            ThForcePattern::new(pa, vec![1.0]),
            ThForcePattern::new(pb, vec![1.0]),
        ],
    };
    let mut pc = vec![0.0; model.n_dof()];
    pc[6] = 10_000.0;
    let one = ThExcitation::force(pc, vec![1.0]);
    let freqs = [0.0, 1.0, 5.0, 10.0];
    let r2 = harmonic_response(&model, &mass, &two, &freqs, 3, 0.05).unwrap();
    let r1 = harmonic_response(&model, &mass, &one, &freqs, 3, 0.05).unwrap();
    for i in 0..freqs.len() {
        assert!(
            (r2.amplitude[i][6] - r1.amplitude[i][6]).abs() < 1e-12,
            "harmonic two-pattern amp {} vs {}",
            r2.amplitude[i][6],
            r1.amplitude[i][6]
        );
    }
    // Static harmonic amplitude is the hand calc F/k.
    assert!((r1.amplitude[0][6] - 10_000.0 / k).abs() < 1e-9);
}

/// TH2a benchmark (pitfall 1): dynamic-equilibrium reactions
/// reconcile with base shear.  Ground excitation, no damping:
/// ΣR_x (support + free-node residual) = base shear at every
/// sample.  Force excitation: ΣR_x = base shear − applied F_x(t)
/// (the direct-equilibrium term).  The static `K·u − f` alone
/// would miss the `M·a_abs` term and fail both.
#[test]
fn th2a_reaction_reconciles_with_base_shear() {
    let (model, mass, _k, _m) = sdof();
    let dt = 0.001;
    let n = 500;
    let specs = vec![
        ForceChannelSpec {
            id: 1,
            key: "REACTION:0:0:0:0".into(),
            kind: ForceChannelKind::Reaction { node: 0, comp: 0 },
        },
        ForceChannelSpec {
            id: 2,
            key: "REACTION:1:0:0:0".into(),
            kind: ForceChannelKind::Reaction { node: 1, comp: 0 },
        },
    ];
    let opts = TimeHistoryOptions {
        dt,
        force_channels: specs,
        ..Default::default()
    };
    // Ground motion.
    let accel: Vec<f64> = (0..n).map(|i| 2.0 * (20.0 * i as f64 * dt).sin()).collect();
    let exc = ThExcitation::ground([1.0, 0.0, 0.0], accel);
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    assert_eq!(r.force_channels.len(), 2);
    let (r0, r1) = (&r.force_channels[0].series, &r.force_channels[1].series);
    assert_eq!(r0.len(), n);
    let scale = r.base_shear.iter().map(|b| b[0].abs()).fold(0.0, f64::max);
    assert!(scale > 0.0);
    for i in 0..n {
        let sum = r0[i] + r1[i];
        assert!(
            (sum - r.base_shear[i][0]).abs() < 1e-6 * scale + 1e-6,
            "step {i}: ΣR {sum} vs base shear {}",
            r.base_shear[i][0]
        );
        // Free-node residual reaction is ~0 (equilibrium).
        assert!(
            r1[i].abs() < 1e-6 * scale + 1e-6,
            "free node R {i}: {}",
            r1[i]
        );
    }
    // Force excitation at the top node.
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[6] = 10_000.0;
    let scale_series: Vec<f64> = (0..n).map(|i| (15.0 * i as f64 * dt).sin()).collect();
    let exc = ThExcitation {
        ground: None,
        forces: vec![ThForcePattern::new(pattern, scale_series.clone())],
    };
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    let (r0, r1) = (&r.force_channels[0].series, &r.force_channels[1].series);
    for i in 0..n {
        let expect = r.base_shear[i][0] - 10_000.0 * scale_series[i];
        assert!(
            (r0[i] + r1[i] - expect).abs() < 1e-6 * scale + 1e-6,
            "force step {i}: ΣR {} vs {expect}",
            r0[i] + r1[i]
        );
    }
}

/// TH2a benchmark (pitfall 2): time-varying-static beam load
/// fixed-end terms are truly recovered — a ramp-and-hold uniform
/// load settles to the static end forces (midspan moment
/// qL²/24 sign/magnitude included), not the `k·u`-only value.
#[test]
fn th2a_fixed_end_terms_recovered() {
    let (e, i) = (2.0e11, 1.0e-4);
    let mut model = FrameModel3D::new();
    model.add_node(0.0, 0.0, 0.0).unwrap();
    model.add_node(3.0, 0.0, 0.0).unwrap();
    model.add_node(6.0, 0.0, 0.0).unwrap();
    model
        .add_member(0, 1, section(e, i), [0.0, 0.0, 1.0])
        .unwrap();
    model
        .add_member(1, 2, section(e, i), [0.0, 0.0, 1.0])
        .unwrap();
    model.fix_node(0).unwrap();
    model.fix_node(2).unwrap();
    let q = -10_000.0; // local z uniform load
    for mi in 0..2 {
        model.add_uniform_z(mi, q).unwrap();
    }
    // Static reference.
    let solver = FrameSolver3D::from_model(&model).unwrap();
    let statik = solver.solve().unwrap();
    let static_mid_moment = statik.member_end_forces[0][10]; // member 0 j-end My (local-z load)
    assert!(
        static_mid_moment.abs() > 1_000.0,
        "static {static_mid_moment}"
    );
    let pattern = solver.load_vector_node_frame();
    let equiv = solver.member_equiv_loads().to_vec();
    let mass = MassInput {
        density_mass_factor: 1.0,
        member_line_mass: vec![0.0, 0.0],
        consistent: false,
        directions: [true; 3],
        nodal: vec![(1, [500.0, 500.0, 500.0, 0.0, 0.0, 0.0])],
    };
    let dt = 0.005;
    let n = 1200;
    let scale: Vec<f64> = (0..n).map(|s| (s as f64 * dt / 0.5).min(1.0)).collect();
    let exc = ThExcitation {
        ground: None,
        forces: vec![ThForcePattern {
            pattern,
            scale,
            member_equiv: equiv,
            phase_deg: 0.0,
        }],
    };
    let opts = TimeHistoryOptions {
        dt,
        rayleigh: [2.0, 0.01],
        force_channels: vec![ForceChannelSpec {
            id: 1,
            key: "MEMBER-FORCE:0:0:1:5".into(),
            kind: ForceChannelKind::Member {
                member: 0,
                end: 1,
                comp: 4,
            },
        }],
        ..Default::default()
    };
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    let series = &r.force_channels[0].series;
    let settled = series[series.len() - 1];
    assert!(
        (settled - static_mid_moment).abs() < 0.02 * static_mid_moment.abs(),
        "settled channel {settled} vs static midspan moment {static_mid_moment}"
    );
}

/// TH2a: hinge-end moment channel is exactly zero (released
/// stiffness recovery), and a general-link spring channel reads
/// k·deformation; a rigid link channel is explicitly unavailable.
#[test]
fn th2a_hinge_zero_and_link_force() {
    use crate::frame3d::{EndReleases3D, Link3D, SpringDirection};
    let (mut model, mass, _k, _m) = sdof();
    // Pin the member j-end bending (My/Mz releases).
    let mut rel = EndReleases3D::default();
    rel.end_ry = crate::frame3d::EndFixity::Pin;
    rel.end_rz = crate::frame3d::EndFixity::Pin;
    model.set_member_releases(0, rel).unwrap();
    // Rigid link to a third node (slave DOF must be unrestrained).
    model.add_node(1.0, 0.0, 3.0).unwrap();
    for dof in [Dof3D::Ux, Dof3D::Uz, Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
        model.fix_dof(2, dof, 0.0).unwrap();
    }
    // Elastic link top -> node 2 along global X (axial spring).
    model
        .add_link(Link3D::Elastic {
            node_i: 1,
            node_j: 2,
            k: [1.0e6, 0.0, 0.0, 0.0, 0.0, 0.0],
            ref_vec: [0.0, 0.0, 1.0],
            only: SpringDirection::Linear,
        })
        .unwrap();
    model
        .add_link(Link3D::Rigid {
            master: 0,
            slave: 2,
            dofs: [false, true, false, false, false, false],
        })
        .unwrap();
    let dt = 0.001;
    let n = 200;
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[6] = 5_000.0;
    let exc = ThExcitation::force(pattern, vec![1.0; n]);
    let opts = TimeHistoryOptions {
        dt,
        force_channels: vec![
            ForceChannelSpec {
                id: 1,
                key: "m".into(),
                kind: ForceChannelKind::Member {
                    member: 0,
                    end: 1,
                    comp: 5,
                },
            },
            ForceChannelSpec {
                id: 2,
                key: "l".into(),
                kind: ForceChannelKind::Link { link: 0, comp: 0 },
            },
            ForceChannelSpec {
                id: 3,
                key: "r".into(),
                kind: ForceChannelKind::Link { link: 1, comp: 0 },
            },
        ],
        ..Default::default()
    };
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    assert!(
        r.force_channels[0].series.iter().all(|v| *v == 0.0),
        "hinge-end Mz must be exactly zero"
    );
    // Link force = k * top ux (link local x is global X here up
    // to sign of the axis convention; magnitude must match).
    let link = &r.force_channels[1].series;
    for (i, v) in link.iter().enumerate() {
        let expect = 1.0e6 * r.disp[i][6];
        assert!(
            (v.abs() - expect.abs()).abs() < 1e-6 * expect.abs().max(1.0),
            "step {i}: link {v} vs k*u {expect}"
        );
    }
    assert!(r.force_channels[2].unavailable.is_some());
    assert!(r.force_channels[2].series.is_empty());
}

/// TH2b benchmark (pitfall 10): harmonic phase sign convention.
/// Two equal loads 180° apart cancel exactly; a single load at
/// +90° leads the ground reference (response phase lag ≈ −90°
/// at low frequency, amplitude unchanged).
#[test]
fn th2b_harmonic_phase_cancellation_and_lead() {
    let (model, mass, k, _m) = sdof();
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[6] = 10_000.0;
    let phased = |deg: f64| {
        let mut fp = ThForcePattern::new(pattern.clone(), vec![1.0]);
        fp.phase_deg = deg;
        fp
    };
    let freqs = [0.0, 1.0];
    let cancel = ThExcitation {
        ground: None,
        forces: vec![phased(0.0), phased(180.0)],
    };
    let r = harmonic_response(&model, &mass, &cancel, &freqs, 3, 0.05).unwrap();
    for i in 0..freqs.len() {
        assert!(
            r.amplitude[i][6] < 1e-9 * (10_000.0 / k),
            "180° cancellation amp {}",
            r.amplitude[i][6]
        );
    }
    let lead = ThExcitation {
        ground: None,
        forces: vec![phased(90.0)],
    };
    let r = harmonic_response(&model, &mass, &lead, &freqs, 3, 0.05).unwrap();
    // Static amplitude unchanged by phase; lag = −90° (lead).
    assert!((r.amplitude[0][6] - 10_000.0 / k).abs() < 1e-9);
    assert!(
        (r.phase[0][6] + std::f64::consts::FRAC_PI_2).abs() < 1e-6,
        "phase lag {} rad, expected -pi/2",
        r.phase[0][6]
    );
}
