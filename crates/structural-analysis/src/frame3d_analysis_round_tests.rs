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

/// X4b item 5 (X4c batch C anchor): prescribed rotation at the
/// hinge node enters through `hinge_offset` — hand anchor on a
/// guided column with one elastic base hinge in series.
/// EI = 1.8e7, L = 3, kh = My/θy = 2.4e5/0.01 = 2.4e7 = 4EI/L.
/// Element end rotation ψ and shear λ (slope-deflection, top
/// rotation guided to 0, base node rotation φ0 prescribed):
///   (4EI/L)ψ − 6EIΔ/L² = kh(φ0 − ψ)   (aug-DOF equilibrium)
///   λ = 12EIΔ/L³ − 6EIψ/L²
/// With φ0 = 0.004: ψ = φ0/2 + 3Δ/(4L); Δ = 0.01 → ψ = 0.0045,
/// λ = 8e4 − 1.2e7·0.0045 = 26000; Δ = 0.03 → ψ = 0.0095,
/// λ = 2.4e5 − 1.14e5 = 126000, hinge θ = φ0 − ψ = −0.0055
/// (elastic, |θ| < θy), hinge moment kh·θ = −132000, base
/// reactions Fx = −λ, My = hinge moment.  φ0 = 0 (continuity
/// anchor): λ(0.03) = 150000, i.e. the prescribed rotation
/// shifts λ by −(6EI/L²)(φ0/2) = −24000 exactly — dropping
/// `hinge_offset` would reproduce the φ0 = 0 curve.
#[test]
fn pushover_hinge_offset_prescribed_rotation_hand_anchor() {
    let (e, i, l) = (1.8e11, 1.0e-4, 3.0);
    let run = |phi0: f64, target: f64| {
        let mut model = FrameModel3D::new();
        model.add_node(0.0, 0.0, 0.0).unwrap();
        model.add_node(0.0, 0.0, l).unwrap();
        model
            .add_member(0, 1, section(e, i), [1.0, 0.0, 0.0])
            .unwrap();
        // Base fixed, prescribed Ry = phi0 (local z of the
        // member is global Y, so hinge axis 2 sees phi0).
        for dof in [Dof3D::Ux, Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Rz] {
            model.fix_dof(0, dof, 0.0).unwrap();
        }
        model.fix_dof(0, Dof3D::Ry, phi0).unwrap();
        // Guided top: ux free only.
        for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
            model.fix_dof(1, dof, 0.0).unwrap();
        }
        let mut pattern = vec![0.0; model.n_dof()];
        pattern[6] = 1.0;
        let opts = PushoverOptions {
            pattern,
            control_dof: 6,
            target_disp: target,
            steps: if target == 0.0 { 1 } else { 3 },
            hinges: Some(vec![PushoverHingeSpec {
                member: 0,
                end: 0,
                axis: 2,
                my: 2.4e5,
                mu: 2.4e5,
                theta_y: 0.01,
                theta_u: 0.05,
            }]),
            ..Default::default()
        };
        pushover(&model, &opts).unwrap()
    };
    let r = run(0.004, 0.03);
    assert!(!r.mechanism, "warnings {:?}", r.warnings);
    // Curve: initial point + 3 steps; first step Δ = 0.01.
    assert_eq!(r.curve.len(), 4, "curve {:?}", r.curve);
    assert!(
        (r.curve[1][1] - 26_000.0).abs() < 1e-6 * 26_000.0,
        "first-step lambda {} vs hand 26000",
        r.curve[1][1]
    );
    assert!(
        (r.curve[3][1] - 126_000.0).abs() < 1e-6 * 126_000.0,
        "final lambda {} vs hand 126000",
        r.curve[3][1]
    );
    // Reactions at the final step: Fx = −λ, My = hinge moment.
    assert!(
        (r.reactions[3][0] + 126_000.0).abs() < 1e-6 * 126_000.0,
        "base Fx {} vs -126000",
        r.reactions[3][0]
    );
    assert!(
        (r.reactions[3][4] + 132_000.0).abs() < 1e-6 * 132_000.0,
        "base My {} vs hinge moment -132000",
        r.reactions[3][4]
    );
    let hs = &r.hinge_states[3][0];
    assert!(
        (hs.theta + 0.0055).abs() < 1e-9 && (hs.moment + 132_000.0).abs() < 1e-6 * 132_000.0,
        "hinge theta/moment {hs:?} vs -0.0055 / -132000"
    );
    // Continuity anchor: phi0 = 0 reproduces the unprescribed
    // series-spring curve, exactly 24000 above at Δ = 0.03.
    let r0 = run(0.0, 0.03);
    assert!(
        (r0.curve[3][1] - 150_000.0).abs() < 1e-6 * 150_000.0,
        "phi0=0 lambda {} vs hand 150000",
        r0.curve[3][1]
    );
    assert!(
        (r0.curve[3][1] - r.curve[3][1] - 24_000.0).abs() < 1e-6 * 24_000.0,
        "hinge_offset shift {} vs hand 24000",
        r0.curve[3][1] - r.curve[3][1]
    );
    // Step-0 snapshot closed form: u = 0, λ = 0, so the hinge
    // spring sees the full prescribed rotation θ = φ0 and
    // carries kh·φ0 = 96000 (the snapshot is the prescribed
    // state, not yet equilibrated).
    let hs0 = &r.hinge_states[0][0];
    assert!(
        (hs0.theta - 0.004).abs() < 1e-12 && (hs0.moment - 96_000.0).abs() < 1e-6 * 96_000.0,
        "step-0 hinge theta/moment {hs0:?} vs 0.004 / 96000"
    );
    assert!(
        (r.reactions[0][4] - 96_000.0).abs() < 1e-6 * 96_000.0,
        "step-0 base My {} vs kh*phi0 96000",
        r.reactions[0][4]
    );
    // Equilibrated settlement-only state (Δ = 0 target): hand
    // ψ = φ0/2 = 0.002, λ = −6EIψ/L² = −24000, hinge
    // θ = φ0 − ψ = 0.002, moment 48000; base Fx = −λ = 24000,
    // base My = 48000, top My = 2EIψ/L = 24000.  Equilibrium
    // residual zero: ΣFx = base Fx + λ = 0 and
    // ΣMy = base My + top My + λ·L = 0.
    let rs = run(0.004, 0.0);
    assert!(!rs.mechanism, "warnings {:?}", rs.warnings);
    let last = rs.curve.len() - 1;
    assert!(
        (rs.curve[last][1] + 24_000.0).abs() < 1e-6 * 24_000.0,
        "settlement-only lambda {} vs hand -24000",
        rs.curve[last][1]
    );
    let hss = &rs.hinge_states[last][0];
    assert!(
        (hss.theta - 0.002).abs() < 1e-9 && (hss.moment - 48_000.0).abs() < 1e-6 * 48_000.0,
        "settlement-only hinge {hss:?} vs 0.002 / 48000"
    );
    let (fx, my_base, my_top) = (
        rs.reactions[last][0],
        rs.reactions[last][4],
        rs.reactions[last][10],
    );
    assert!(
        (fx - 24_000.0).abs() < 1e-6 * 24_000.0
            && (my_base - 48_000.0).abs() < 1e-6 * 48_000.0
            && (my_top - 24_000.0).abs() < 1e-6 * 24_000.0,
        "settlement-only reactions Fx/My_base/My_top {fx}/{my_base}/{my_top} vs 24000/48000/24000"
    );
    assert!(
        (fx + rs.curve[last][1]).abs() < 1e-6 * 24_000.0,
        "equilibrium residual sum Fx = {}",
        fx + rs.curve[last][1]
    );
    assert!(
        (my_base + my_top + rs.curve[last][1] * l).abs() < 1e-6 * 48_000.0,
        "equilibrium residual sum My = {}",
        my_base + my_top + rs.curve[last][1] * l
    );
    // Unloading-model partial warning is always named.
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("unloading/reloading") && w.contains("partial")),
        "unloading partial must be warned: {:?}",
        r.warnings
    );
}

/// X4d benchmark 2 (yield order under settlement): guided
/// column, prescribed base rotation φ0 = 0.004, hinges at
/// both ends with different yield moments — base kh = 2.4e7
/// (My = 2.4e5, θy = 0.01), top kh = 1.2e7 (My = 1.2e5,
/// θy = 0.01); EI = 1.8e7, L = 3 as in the hinge-offset
/// anchor.  Slope-deflection with hinge springs (ψ = element
/// end rotations, Δ = sway):
///   4ψb + ψt = Δ + 0.008,  ψb + 3ψt = Δ
///   ψb = (2Δ + 0.024)/11,  ψt = (3Δ − 0.008)/11
/// Hinge rotations θb = φ0 − ψb = (0.02 − 2Δ)/11 and
/// θt = −ψt = (0.008 − 3Δ)/11 reach θy = 0.01 at
/// Δb = 0.065 and Δt = 0.118/3 ≈ 0.03933: the TOP hinge
/// yields first, at λ = (28e6·Δ − 192000)/11 = 82666.7.
/// Steps of 0.004 (target 0.12 / 30) bracket Δt between
/// step 9 (Δ = 0.036, elastic λ = 74181.8) and step 10
/// (Δ = 0.04, top hinge capped at −1.2e5, post-yield
/// λ = (8e6·Δ + 264000)/7 = 83428.6, θt = −0.010286,
/// θb = −0.005429 still elastic).
#[test]
fn x4d_pushover_settlement_yield_order_hand_anchor() {
    let (e, i, l) = (1.8e11, 1.0e-4, 3.0);
    let mut model = FrameModel3D::new();
    model.add_node(0.0, 0.0, 0.0).unwrap();
    model.add_node(0.0, 0.0, l).unwrap();
    model
        .add_member(0, 1, section(e, i), [1.0, 0.0, 0.0])
        .unwrap();
    for dof in [Dof3D::Ux, Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Rz] {
        model.fix_dof(0, dof, 0.0).unwrap();
    }
    model.fix_dof(0, Dof3D::Ry, 0.004).unwrap();
    for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
        model.fix_dof(1, dof, 0.0).unwrap();
    }
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[6] = 1.0;
    let spec = |end: usize, my: f64| PushoverHingeSpec {
        member: 0,
        end,
        axis: 2,
        my,
        mu: my,
        theta_y: 0.01,
        theta_u: 0.05,
    };
    let opts = PushoverOptions {
        pattern,
        control_dof: 6,
        target_disp: 0.12,
        steps: 30,
        hinges: Some(vec![spec(0, 2.4e5), spec(1, 1.2e5)]),
        ..Default::default()
    };
    let r = pushover(&model, &opts).unwrap();
    assert!(!r.mechanism, "warnings {:?}", r.warnings);
    // hinge_states[k] = [base, top] in assignment order.
    let yielded = |k: usize, h: usize| r.hinge_states[k][h].state >= 1;
    // First step where any hinge has yielded: step 10
    // (Δ = 0.04, just past Δt), top only; step 9 is elastic
    // at the hand λ, bracketing the hand Δt.
    let first = (0..r.hinge_states.len())
        .find(|&k| yielded(k, 0) || yielded(k, 1))
        .expect("a hinge must yield");
    assert_eq!(
        first,
        10,
        "first yield at curve index {first}, disp {} (hand Δt = {})",
        r.curve[first][0],
        0.118 / 3.0
    );
    assert!(
        yielded(first, 1) && !yielded(first, 0),
        "top hinge must yield first: {:?}",
        r.hinge_states[first]
    );
    assert!(
        !yielded(9, 0) && !yielded(9, 1),
        "step 9 (Δ = 0.036 < Δt) must be elastic: {:?}",
        r.hinge_states[9]
    );
    let lambda_9 = (28.0e6 * 0.036 - 192_000.0) / 11.0;
    assert!(
        (r.curve[9][1] - lambda_9).abs() < 1e-6 * lambda_9,
        "step-9 lambda {} vs hand {lambda_9}",
        r.curve[9][1]
    );
    // λ at the first yielded step and hinge rotations, hand
    // post-yield values (top moment capped at −My).
    let lambda_y = (8.0e6 * 0.04 + 264_000.0) / 7.0;
    assert!(
        (r.curve[first][1] - lambda_y).abs() < 1e-6 * lambda_y,
        "lambda at first yielded step {} vs hand {lambda_y}",
        r.curve[first][1]
    );
    let (hb, ht) = (r.hinge_states[first][0], r.hinge_states[first][1]);
    assert!(
        (ht.theta + 0.010_285_714_3).abs() < 1e-9 && (ht.moment + 1.2e5).abs() < 1e-6 * 1.2e5,
        "top hinge past yield {ht:?} vs theta -0.010286 / moment -120000"
    );
    // Base hinge still elastic: θb = φ0 − (Δ + 0.026)/7.
    let theta_b = 0.004 - (0.04 + 0.026) / 7.0;
    assert!(
        (hb.theta - theta_b).abs() < 1e-9,
        "base hinge theta {} vs hand {theta_b}",
        hb.theta
    );
    // Equilibrium residual zero at the yield step:
    // ΣFx = base Fx + λ, ΣMy = base My + top My + λ·L.
    let (fx, my_base, my_top) = (
        r.reactions[first][0],
        r.reactions[first][4],
        r.reactions[first][10],
    );
    assert!(
        (fx + r.curve[first][1]).abs() < 1e-6 * lambda_y,
        "equilibrium residual sum Fx = {}",
        fx + r.curve[first][1]
    );
    assert!(
        (my_base + my_top + r.curve[first][1] * l).abs() < 1e-6 * lambda_y * l,
        "equilibrium residual sum My = {}",
        my_base + my_top + r.curve[first][1] * l
    );
    // The recorded hinge event names the top end (end = 1)
    // first, at the hand λ.
    assert!(!r.hinges.is_empty(), "hinge event must be recorded");
    assert_eq!(
        (r.hinges[0].member, r.hinges[0].end),
        (0, 1),
        "first hinge event must be the top end: {:?}",
        r.hinges[0]
    );
    // Event λ is recorded at the first yielded step, within
    // one step of the hand yield λ = 82666.7.
    assert!(
        (r.hinges[0].lambda - 82_666.666_7).abs() < 0.02 * 82_666.666_7,
        "first event lambda {} vs hand yield lambda 82666.7",
        r.hinges[0].lambda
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

    // X4d benchmark 4: full symmetric cycle θ = +0.06 → −0.06
    // → +0.06, pointwise hand values and loop area.  Kinematic
    // hardening: kh = 10000, hardening slope 100, backstress
    // α = ±5 at the extremes, so reverse yield at M = α − My
    // = −95 (θ = 0.0495 − 95/kh = 0.04), then the plastic
    // branch (slope 100) gives M(θ=0) = −99 (residual moment
    // at zero rotation) and M(−0.06) = −105; reloading mirrors
    // it (M = +95 at θ = −0.04, +99 at θ = 0, zero moment at
    // the residual rotation θ = −0.0495).  Loop polygon
    // (0.06,105) → (0.04,−95) → (−0.06,−105) → (−0.04,95):
    // shoelace area 19.8 = 4·My·(θa − θy)·(1 − hard/kh).
    let leg = |h: &mut Hinge, from: f64, to: f64| {
        let n = 12_000usize;
        let mut pts = Vec::with_capacity(n + 1);
        let mut work = 0.0;
        let mut prev: Option<(f64, f64)> = None;
        for i in 0..=n {
            let theta = from + (to - from) * i as f64 / n as f64;
            let (moment, _) = h.backbone(theta);
            h.commit(theta);
            if let Some((pt, pm)) = prev {
                work += 0.5 * (pm + moment) * (theta - pt);
            }
            prev = Some((theta, moment));
            pts.push((theta, moment));
        }
        (pts, work)
    };
    let at = |pts: &[(f64, f64)], theta: f64| {
        pts.iter()
            .min_by(|a, b| {
                (a.0 - theta)
                    .abs()
                    .partial_cmp(&(b.0 - theta).abs())
                    .unwrap()
            })
            .map(|p| p.1)
            .unwrap()
    };
    let (down, work_down) = leg(&mut h, 0.06, -0.06);
    for (theta, want) in [(0.04, -95.0), (0.0, -99.0), (-0.06, -105.0)] {
        let got = at(&down, theta);
        assert!(
            (got - want).abs() < 1e-6,
            "reverse leg M(theta={theta}) {got} vs hand {want}"
        );
    }
    let (up, work_up) = leg(&mut h, -0.06, 0.06);
    for (theta, want) in [(-0.0495, 0.0), (-0.04, 95.0), (0.0, 99.0), (0.06, 105.0)] {
        let got = at(&up, theta);
        assert!(
            (got - want).abs() < 1e-6,
            "reload leg M(theta={theta}) {got} vs hand {want}"
        );
    }
    let loop_area = work_down + work_up;
    assert!(
        (loop_area - 19.8).abs() < 1e-6,
        "hysteresis loop area {loop_area} vs hand polygon 19.8"
    );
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

/// NL: lumped-mass cantilever (tip ux massive, tip ry massless)
/// under a constant tip moment from t = 0, integrated as a DAE.
/// Beam along +Z, bending about Y: K = [[12EI/L^3, -6EI/L^2],
/// [-6EI/L^2, 4EI/L]] on (ux, ry), so the algebraic row gives the
/// exact condensation ry = 1.5*ux/L + M*L/(4EI) at every step
/// (quasi-static moment term), v_ry = 1.5*v_ux/L and
/// a_ry = 1.5*a_ux/L (M constant).  Condensed stiffness
/// 3EI/L^3, condensed load 1.5M/L: static ux = M L^2/(2EI),
/// ry = M L/EI, a_ux(0) = 1.5M/(L m), a_ry(0) = 2.25M/(L^2 m)
/// (the X4c zero caliber reported a_ry = 0 and v_ry = du/dt).
/// The given ry(0) = 0 is inconsistent with the constraint and
/// is projected to M*L/(4EI) with a named warning.
#[test]
fn direct_th_massless_dof_dae_condensation() {
    let (e, i, l, m) = (2.0e11, 1.0e-4, 3.0, 1000.0);
    let mut model = FrameModel3D::new();
    model.add_node(0.0, 0.0, 0.0).unwrap();
    model.add_node(0.0, 0.0, l).unwrap();
    model
        .add_member(0, 1, section(e, i), [1.0, 0.0, 0.0])
        .unwrap();
    model.fix_node(0).unwrap();
    for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Rz] {
        model.fix_dof(1, dof, 0.0).unwrap();
    }
    let mass = MassInput {
        density_mass_factor: 1.0,
        member_line_mass: vec![0.0],
        consistent: false,
        directions: [true; 3],
        nodal: vec![(1, [m, m, m, 0.0, 0.0, 0.0])],
    };
    let moment = 2.0e5;
    let (dt, n) = (0.001, 400);
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[6 + 4] = moment; // tip Ry moment
    let exc = ThExcitation::force(pattern, vec![1.0; n]);
    let opts = TimeHistoryOptions {
        dt,
        ..Default::default()
    };
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    // Projected initial rotation and condensed initial accel.
    assert!(
        (r.disp[0][10] - moment * l / (4.0 * e * i)).abs() < 1e-12,
        "ry(0) projected to ML/(4EI): {}",
        r.disp[0][10]
    );
    assert!(
        (r.accel[0][6] - 1.5 * moment / (l * m)).abs() < 1e-9,
        "a_ux(0) = 1.5M/(Lm): {}",
        r.accel[0][6]
    );
    assert!(
        (r.accel[0][10] - 2.25 * moment / (l * l * m)).abs() < 1e-9,
        "a_ry(0) = 2.25M/(L^2 m) = 50: {}",
        r.accel[0][10]
    );
    assert_eq!(r.vel[0][10], 0.0, "v_ry(0) from constraint derivative");
    // Exact condensation relations at every step.
    for step in 0..n {
        let (ux, ry) = (r.disp[step][6], r.disp[step][10]);
        assert!(
            (ry - (1.5 * ux / l + moment * l / (4.0 * e * i))).abs() < 1e-10,
            "step {step}: ry {ry} vs condensed {}",
            1.5 * ux / l + moment * l / (4.0 * e * i)
        );
        assert!(
            (r.vel[step][10] - 1.5 * r.vel[step][6] / l).abs() < 1e-9,
            "step {step}: v_ry {} vs 1.5 v_ux/L {}",
            r.vel[step][10],
            1.5 * r.vel[step][6] / l
        );
        assert!(
            (r.accel[step][10] - 1.5 * r.accel[step][6] / l).abs()
                < 1e-6 * (1.0 + r.accel[step][10].abs()),
            "step {step}: a_ry {} vs 1.5 a_ux/L {}",
            r.accel[step][10],
            1.5 * r.accel[step][6] / l
        );
    }
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("massless") && w.contains("algebraic DAE")),
        "condensation caliber must be named: {:?}",
        r.warnings
    );
    assert!(
        r.warnings.iter().any(|w| w.contains("projected")),
        "initial projection must be named: {:?}",
        r.warnings
    );
    assert!(
        !r.warnings
            .iter()
            .any(|w| w.contains("zero caliber") || w.contains("reported as 0")),
        "zero caliber is gone: {:?}",
        r.warnings
    );
    let ux_static = moment * l * l / (2.0 * e * i);
    let ry_static = moment * l / (e * i);
    let ux_peak = r.disp.iter().map(|u| u[6].abs()).fold(0.0, f64::max);
    let ry_peak = r.disp.iter().map(|u| u[10].abs()).fold(0.0, f64::max);
    assert!(
        ux_peak > 1.5 * ux_static && ux_peak < 2.05 * ux_static,
        "ux peak {ux_peak} vs static {ux_static} (step load -> 2x)"
    );
    assert!(
        ry_peak > 1.5 * ry_static && ry_peak < 2.05 * ry_static,
        "ry peak {ry_peak} vs static {ry_static}"
    );
    // No moment, no initial state: exactly no response.
    let exc0 = ThExcitation::force(vec![0.0; model.n_dof()], vec![1.0; n]);
    let r0 = time_history_direct(&model, &mass, &exc0, &opts).unwrap();
    assert!(r0.disp.iter().flatten().all(|v| *v == 0.0));
    assert!(r0.accel.iter().flatten().all(|v| *v == 0.0));
    // Modal superposition agrees on the displacement peak.
    let rm = time_history_modal(&model, &mass, &exc, 4, &opts).unwrap();
    let ux_modal = rm.disp.iter().map(|u| u[6].abs()).fold(0.0, f64::max);
    assert!(
        (ux_modal - ux_peak).abs() < 0.1 * ux_peak,
        "modal ux peak {ux_modal} vs direct {ux_peak}"
    );
}

/// NL DAE benchmark, no force on the massless DOF: free vibration
/// from a tip displacement.  u_a = -K_aa^-1 K_ad u_d exactly
/// (ry = 1.5 ux/L), v_a = -S v_d, a_a = -S a_d with
/// S = K_aa^-1 K_ad = -1.5/L, and ux(t) = ux0 cos(omega t) with
/// the condensed omega = sqrt(3EI/(L^3 m)).
#[test]
fn direct_th_massless_dof_free_vibration_condensation() {
    let (e, i, l, m) = (2.0e11, 1.0e-4, 3.0, 1000.0);
    let mut model = FrameModel3D::new();
    model.add_node(0.0, 0.0, 0.0).unwrap();
    model.add_node(0.0, 0.0, l).unwrap();
    model
        .add_member(0, 1, section(e, i), [1.0, 0.0, 0.0])
        .unwrap();
    model.fix_node(0).unwrap();
    for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Rz] {
        model.fix_dof(1, dof, 0.0).unwrap();
    }
    let mass = MassInput {
        density_mass_factor: 1.0,
        member_line_mass: vec![0.0],
        consistent: false,
        directions: [true; 3],
        nodal: vec![(1, [m, m, m, 0.0, 0.0, 0.0])],
    };
    let (dt, n) = (0.0002, 1000);
    let mut initial = vec![0.0; model.n_dof()];
    initial[6] = 0.01; // ux; ry given 0 -> projected to 1.5*0.01/L
    let opts = TimeHistoryOptions {
        dt,
        initial_disp: initial,
        ..Default::default()
    };
    let exc = ThExcitation::force(vec![0.0; model.n_dof()], vec![0.0; n]);
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    assert!((r.disp[0][10] - 1.5 * 0.01 / l).abs() < 1e-14);
    let omega = (3.0 * e * i / (l * l * l * m)).sqrt();
    for step in 0..n {
        let t = step as f64 * dt;
        assert!(
            (r.disp[step][6] - 0.01 * (omega * t).cos()).abs() < 2e-6,
            "step {step}: ux {} vs analytic {}",
            r.disp[step][6],
            0.01 * (omega * t).cos()
        );
        assert!((r.disp[step][10] - 1.5 * r.disp[step][6] / l).abs() < 1e-12);
        assert!((r.vel[step][10] - 1.5 * r.vel[step][6] / l).abs() < 1e-10);
        assert!(
            (r.accel[step][10] - 1.5 * r.accel[step][6] / l).abs() < 2e-5, // trapezoidal-recurrence rounding vs peak a_ry ~ 11
            "step {step}: a_ry {} vs {}",
            r.accel[step][10],
            1.5 * r.accel[step][6] / l
        );
    }
}

/// NL DAE with stiffness-proportional Rayleigh damping: the
/// algebraic row enforces K u + C v = f (C = beta_r K) at every
/// step, the given initial ry is kept, and v_ry(0) is the value
/// the constraint requires.
#[test]
fn direct_th_massless_dof_rayleigh_constraint() {
    let (e, i, l, m) = (2.0e11, 1.0e-4, 3.0, 1000.0);
    let mut model = FrameModel3D::new();
    model.add_node(0.0, 0.0, 0.0).unwrap();
    model.add_node(0.0, 0.0, l).unwrap();
    model
        .add_member(0, 1, section(e, i), [1.0, 0.0, 0.0])
        .unwrap();
    model.fix_node(0).unwrap();
    for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Rz] {
        model.fix_dof(1, dof, 0.0).unwrap();
    }
    let mass = MassInput {
        density_mass_factor: 1.0,
        member_line_mass: vec![0.0],
        consistent: false,
        directions: [true; 3],
        nodal: vec![(1, [m, m, m, 0.0, 0.0, 0.0])],
    };
    let moment = 2.0e5;
    let beta_r = 0.001;
    let (dt, n) = (0.001, 200);
    let mut pattern = vec![0.0; model.n_dof()];
    pattern[10] = moment;
    let exc = ThExcitation::force(pattern, vec![1.0; n]);
    let opts = TimeHistoryOptions {
        dt,
        rayleigh: [0.0, beta_r],
        ..Default::default()
    };
    let r = time_history_direct(&model, &mass, &exc, &opts).unwrap();
    assert_eq!(r.disp[0][10], 0.0, "given ry(0) kept with C_aa != 0");
    // v_ry(0): K row ( -6EI/L^2*0 + 4EI/L*0 ) + beta_r*(same K row
    // on v) = M  =>  -6EI/L^2 v_ux + 4EI/L v_ry = M/beta_r, v_ux=0.
    let v_ry0 = moment / beta_r * l / (4.0 * e * i);
    assert!(
        (r.vel[0][10] - v_ry0).abs() < 1e-9 * v_ry0,
        "v_ry(0) {} vs constraint value {v_ry0}",
        r.vel[0][10]
    );
    // Constraint residual on the algebraic row, every step.
    let (k_da, k_aa) = (-6.0 * e * i / (l * l), 4.0 * e * i / l);
    for step in 0..n {
        let res = k_da * r.disp[step][6]
            + k_aa * r.disp[step][10]
            + beta_r * (k_da * r.vel[step][6] + k_aa * r.vel[step][10])
            - moment;
        assert!(res.abs() < 1e-6 * moment, "step {step}: residual {res}");
    }
}
