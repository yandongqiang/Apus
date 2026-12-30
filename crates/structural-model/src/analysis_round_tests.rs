//! Hand-calculation tests for the analysis round model layer.

use super::*;
use crate::model::build_portal_edit;

fn portal_with_cases() -> EditModel {
    let mut m = build_portal_edit();
    // Default case DL exists; add LL / WL / EQ.
    for name in ["LL", "WL", "EQ"] {
        m.add_load_case(name).unwrap();
    }
    m
}

#[test]
fn gb_auto_combinations_arithmetic() {
    let m = portal_with_cases();
    let combos = generate_combinations(&m);
    let find = |name: &str| combos.iter().find(|c| c.name == name).unwrap();
    // GB-ULS-L: 1.3·DL + 1.5·LL + 1.5·0.6·WL
    let c = find("GB-ULS-L");
    let factor =
        |c: &GeneratedCombo, case: u32| c.terms.iter().find(|(id, _)| *id == case).map(|(_, f)| *f);
    let dl = m.load_cases()[0].id.0;
    let ll = m.load_cases()[1].id.0;
    let wl = m.load_cases()[2].id.0;
    let eq = m.load_cases()[3].id.0;
    assert_eq!(factor(c, dl), Some(1.3));
    assert_eq!(factor(c, ll), Some(1.5));
    assert!((factor(c, wl).unwrap() - 0.9).abs() < 1e-12);
    // GB-SEIS: 1.2·DL + 1.3·EQ + 0.5·LL
    let c = find("GB-SEIS");
    assert_eq!(factor(c, dl), Some(1.2));
    assert_eq!(factor(c, eq), Some(1.3));
    assert_eq!(factor(c, ll), Some(0.5));
    // Applying twice adds nothing the second time.
    let mut m2 = m.clone();
    let n1 = apply_combinations(&mut m2, &combos).unwrap();
    assert_eq!(n1, combos.len());
    assert_eq!(apply_combinations(&mut m2, &combos).unwrap(), 0);
}

#[test]
fn asce_auto_combinations_arithmetic() {
    let mut m = portal_with_cases();
    m.edit_loads(|d| d.analysis_round.auto_combo.code = 1)
        .unwrap();
    let combos = generate_combinations(&m);
    assert_eq!(combos.len(), 7);
    let c5 = combos.iter().find(|c| c.name == "ASCE-LRFD-5").unwrap();
    // 1.2D + 1.0E + 0.5L
    let factors: Vec<f64> = c5.terms.iter().map(|(_, f)| *f).collect();
    assert!(factors.contains(&1.2) && factors.contains(&1.0) && factors.contains(&0.5));
    m.edit_loads(|d| d.analysis_round.auto_combo.code = 2)
        .unwrap();
    assert_eq!(generate_combinations(&m).len(), 8);
}

#[test]
fn wind_storey_forces_hand_calc() {
    // Portal: levels z=0 and z=3; tributary of roof = 1.5 m.
    // μz = max(1, (3/10)^0.3) = 1; wk = 1.0·1.3·1·0.45 kN/m² = 585 N/m²
    // F = 585 × width 12 × 1.5 = 10530 N.
    let m = build_portal_edit();
    let f = wind_storey_forces(&m);
    let roof = f.iter().find(|(z, _)| *z == 3.0).unwrap();
    assert!((roof.1 - 10530.0).abs() < 1e-6, "roof force {}", roof.1);
}

#[test]
fn seismic_elf_hand_calc() {
    let mut m = build_portal_edit();
    // Nodal masses 10000 kg at each roof node; period on the plateau.
    let (n2, n3) = (m.nodes()[2].id.0, m.nodes()[3].id.0);
    m.edit_loads(|d| {
        d.masses = vec![
            crate::loads::NodalMass {
                node: n2,
                m: [10000.0; 6],
            },
            crate::loads::NodalMass {
                node: n3,
                m: [10000.0; 6],
            },
        ];
        d.analysis_round.lateral.period = 0.3; // ≤ Tg = 0.4 → α = αmax
        d.analysis_round.lateral.alpha_max = 0.16;
    })
    .unwrap();
    let (forces, alpha, period) = seismic_storey_forces(&m).unwrap();
    assert!((alpha - 0.16).abs() < 1e-12 && (period - 0.3).abs() < 1e-12);
    // Member self-mass also counts; check ΣF = α·0.85·W instead of an
    // absolute value, with W from nodal_masses.
    let masses = nodal_masses(&m).unwrap();
    let w: f64 = masses.iter().sum::<f64>() * crate::edit_model::GRAVITY;
    let sum: f64 = forces.iter().map(|(_, f)| f).sum();
    assert!(
        (sum - 0.16 * 0.85 * w).abs() < 1e-6 * w,
        "sum {sum} vs {}",
        0.16 * 0.85 * w
    );
    // Base level (H=0) takes no force with k=1.
    assert_eq!(forces[0].1, 0.0);
}

#[test]
fn vehicle_presets_totals() {
    let presets = vehicle_presets();
    let total = |name: &str| -> f64 {
        let p = presets.iter().find(|p| p.name == name).unwrap();
        match &p.kind {
            VehicleKind::UserTruck { axles } => axles.iter().map(|a| a[1]).sum::<f64>() / 1000.0,
            VehicleKind::UserLane { q, .. } => q / 1000.0,
            _ => 0.0,
        }
    };
    assert_eq!(total("HL-93 design truck"), 325.0);
    assert_eq!(total("HL-93 design tandem"), 220.0);
    assert_eq!(total("HL-93 lane load"), 9.3);
    assert_eq!(total("EN LM1 lane 1 tandem"), 600.0);
    assert_eq!(total("EN LM1 lane 1 UDL"), 27.0);
    assert_eq!(total("AS 5100 S1600 lane UDL"), 24.0);
    // Inserting a preset lands in the moving-load library.
    let mut m = build_portal_edit();
    let name = add_vehicle_preset(&mut m, &presets[0]).unwrap();
    assert_eq!(m.loads().moving.vehicles.len(), 1);
    assert_eq!(m.loads().moving.vehicles[0].name, name);
}

#[test]
fn record_parse_and_synthetic() {
    let (dt, a) = parse_record("# header\n0.00, 0.1\n0.02, -0.2\n0.04, 0.3\n", 0.01).unwrap();
    assert!((dt - 0.02).abs() < 1e-12 && a.len() == 3);
    let (dt, a) = parse_record("0.1\n-0.2\n0.3\n", 0.005).unwrap();
    assert!((dt - 0.005).abs() < 1e-12 && a.len() == 3);
    assert!(parse_record("no numbers\n", 0.01).is_err());
    let rec = synthetic_record(0.01, 5.0, 3.0);
    let peak = rec.iter().map(|v| v.abs()).fold(0.0, f64::max);
    assert!((peak - 3.0).abs() < 1e-9);
    assert_eq!(rec.len(), 501);
}

#[test]
fn runners_on_portal() {
    let mut m = build_portal_edit();
    m.edit_loads(|d| {
        d.analysis_round.th.duration = 2.0;
        d.analysis_round.harmonic.n_freq = 50;
        d.analysis_round.pushover.target_disp = 0.05;
        d.analysis_round.pushover.steps = 20;
    })
    .unwrap();
    match run_time_history(&m, None).unwrap() {
        AnalysisRoundOutput::TimeHistory { result, .. } => {
            assert_eq!(result.times.len(), 201);
            assert!(result.peak_disp > 0.0);
            let csv = th_csv(&result, 2, 0);
            // TH1a: excitation summary header + warning lines ride
            // the CSV (pitfall 7/12), then 201 data rows + header.
            assert!(csv.starts_with("# "), "{csv:.200}");
            assert!(csv.contains("time_s,disp_m"));
            assert_eq!(csv.lines().filter(|l| !l.starts_with('#')).count(), 202);
        }
        _ => panic!("wrong output"),
    }
    m.edit_loads(|d| d.analysis_round.th.method = 1).unwrap();
    assert!(run_time_history(&m, None).is_ok());
    match run_harmonic(&m).unwrap() {
        AnalysisRoundOutput::Harmonic { result, .. } => {
            assert_eq!(result.freqs_hz.len(), 50);
            assert!(result.peak.iter().all(|p| p.is_finite()));
        }
        _ => panic!("wrong output"),
    }
    match run_pushover(&m).unwrap() {
        AnalysisRoundOutput::Pushover { result, .. } => {
            assert!(result.peak_shear > 0.0);
            assert!(!result.curve.is_empty());
            assert_eq!(
                (result.capacity_gamma_phi, result.capacity_alpha),
                (1.3, 0.8)
            );
            let csv = pushover_csv(&result);
            assert!(csv.contains("control_disp_m"));
            assert!(csv.contains("Gamma*phi_roof = 1.3"));
            // Registry 244 clean case: no increment function.
            assert!(
                !result
                    .warnings
                    .iter()
                    .any(|w| w.contains("Increment Functions are enabled")
                        || w.contains("增量函数已启用")),
                "{:?}",
                result.warnings
            );
        }
        _ => panic!("wrong output"),
    }
    // Registry 244: enabled increment function + background run
    // warns by name in the result.
    m.edit_loads(|d| {
        d.pushover_increment.enabled = true;
        d.pushover_increment.points = vec![[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]];
    })
    .unwrap();
    match run_pushover(&m).unwrap() {
        AnalysisRoundOutput::Pushover { result, .. } => {
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|w| w.contains("Increment Functions are enabled")
                        || w.contains("增量函数已启用")),
                "{:?}",
                result.warnings
            );
        }
        _ => panic!("wrong output"),
    }
}

#[test]
fn lateral_case_generation() {
    let mut m = build_portal_edit();
    let name = generate_lateral_case(&mut m).unwrap();
    assert_eq!(name, "WIND-GEN");
    assert!(m.load_cases().iter().any(|c| c.name == "WIND-GEN"));
    // Roof nodes carry the wind force in +X.
    let loads = m.nodal_loads();
    assert!(loads.iter().any(|(_, l)| l.fx > 0.0));
}

/// X2: the Nonlinear dialog's selected-members hinge assignment
/// reaches pushover (only assigned ends hinge, with a warning
/// saying so); turning the pushover switch off warns that the
/// assignment is ignored; selected mode with no assignment errors
/// instead of silently hinging everywhere.
#[test]
fn pushover_uses_nonlinear_hinge_assignment() {
    use crate::nonlinear::HingeAssignDef;
    let mut m = build_portal_edit();
    // Members: 0 = left column, 1 = beam, 2 = right column.
    let (c0, c2) = (m.members()[0].id.0, m.members()[2].id.0);
    m.edit_loads(|d| {
        d.analysis_round.pushover.target_disp = 0.05;
        d.analysis_round.pushover.steps = 20;
        d.nonlinear.hinge_mode = 1;
        d.nonlinear.assignments = [c0, c2]
            .iter()
            .flat_map(|&id| {
                [1u8, 2].map(|axis| HingeAssignDef {
                    member_id: id,
                    end: 0,
                    axis,
                    my_knm: 0.0,
                    property: String::new(),
                })
            })
            .collect();
    })
    .unwrap();
    let assigned_peak = match run_pushover(&m).unwrap() {
        AnalysisRoundOutput::Pushover { result, .. } => {
            assert!(
                result
                    .hinges
                    .iter()
                    .all(|h| (h.member == 0 || h.member == 2) && h.end == 0),
                "hinges outside assignment: {:?}",
                result
                    .hinges
                    .iter()
                    .map(|h| (h.member, h.end, h.axis))
                    .collect::<Vec<_>>()
            );
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|w| w.contains("assigned Nonlinear hinge")),
                "warnings {:?}",
                result.warnings
            );
            result.peak_shear
        }
        _ => panic!("wrong output"),
    };
    // Switch off: all ends hinge again, assignment-ignored warning.
    m.edit_loads(|d| d.analysis_round.pushover.use_nonlinear_hinges = false)
        .unwrap();
    match run_pushover(&m).unwrap() {
        AnalysisRoundOutput::Pushover { result, .. } => {
            assert!(
                result.warnings.iter().any(|w| w.contains("ignored")),
                "warnings {:?}",
                result.warnings
            );
            assert!(
                (result.peak_shear - assigned_peak).abs() > 1.0,
                "all-ends peak {} vs assigned {assigned_peak}",
                result.peak_shear
            );
        }
        _ => panic!("wrong output"),
    }
    // Selected mode, no assignments, switch on: explicit error.
    m.edit_loads(|d| {
        d.analysis_round.pushover.use_nonlinear_hinges = true;
        d.nonlinear.assignments.clear();
    })
    .unwrap();
    let err = run_pushover(&m).unwrap_err();
    assert!(err.contains("no hinge is assigned"), "{err}");
}

/// X2: capacity-spectrum coefficients are settings (defaults
/// 1.3 / 0.8), drive the conversion, and are reported; invalid
/// values error.  Old project JSON without the fields loads with
/// the defaults.
#[test]
fn pushover_capacity_coefficients_editable() {
    let mut m = build_portal_edit();
    m.edit_loads(|d| {
        d.analysis_round.pushover.target_disp = 0.05;
        d.analysis_round.pushover.steps = 20;
        d.analysis_round.pushover.capacity_gamma_phi = 2.6;
        d.analysis_round.pushover.capacity_alpha = 0.4;
    })
    .unwrap();
    match run_pushover(&m).unwrap() {
        AnalysisRoundOutput::Pushover {
            result, capacity, ..
        } => {
            assert_eq!(
                (result.capacity_gamma_phi, result.capacity_alpha),
                (2.6, 0.4)
            );
            let last = result.curve.last().unwrap();
            let cap = capacity.last().unwrap();
            assert!((cap[0] - last[0] / 2.6).abs() < 1e-12);
            let csv = pushover_csv(&result);
            assert!(csv.contains("Gamma*phi_roof = 2.6"), "{csv}");
            assert!(csv.contains("alpha = 0.4"), "{csv}");
        }
        _ => panic!("wrong output"),
    }
    m.edit_loads(|d| d.analysis_round.pushover.capacity_gamma_phi = 0.0)
        .unwrap();
    assert!(run_pushover(&m).is_err());
    // Serde: pre-X2 settings JSON (no new fields) → defaults.
    let s: PushoverSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(s.capacity_gamma_phi, 1.3);
    assert_eq!(s.capacity_alpha, 0.8);
    assert!(s.use_nonlinear_hinges);
}

/// X2: Rayleigh anchoring failure warns (never silent zero
/// damping); ζ = 0 is the user's choice and stays quiet.
#[test]
fn rayleigh_anchoring_failure_warns() {
    use structural_analysis::{FrameSolver3D, MassInput};
    let m = build_portal_edit();
    let first = m.load_cases()[0].id;
    let frame = m.to_frame_model_for_case(first).unwrap();
    let solver = FrameSolver3D::from_model(&frame).unwrap();
    // No mass at all: no modes to anchor at.
    let (coef, warn) = crate::nonlinear::rayleigh_anchored(&solver, &MassInput::default(), 0.05);
    assert_eq!(coef, [0.0, 0.0]);
    let warn = warn.expect("anchoring failure must warn");
    assert!(warn.contains("ZERO damping"), "{warn}");
    let (coef, warn) = crate::nonlinear::rayleigh_anchored(&solver, &MassInput::default(), 0.0);
    assert_eq!(coef, [0.0, 0.0]);
    assert!(warn.is_none());
    // With real masses anchoring succeeds quietly.
    let mass = m.mass_input().unwrap();
    let (coef, warn) = crate::nonlinear::rayleigh_anchored(&solver, &mass, 0.05);
    assert!(coef[0] > 0.0 && coef[1] > 0.0, "{coef:?}");
    assert!(warn.is_none(), "{warn:?}");
}

/// TH1a: dynamic nodal loads + embedded ground function through
/// the model runner — superposition vs single runs, unit misuse
/// rejection, revision bump on definition edit, record warnings.
#[test]
fn th1a_dynamic_loads_runner() {
    use crate::dynamic_loads::{DynamicNodalLoad, OutsideInterval, TimeFunction, TimeFunctionUnit};
    let mut m = build_portal_edit();
    let roof = m.nodes()[2].id.0;
    let roof_idx = 2usize;
    m.edit_loads(|d| {
        d.analysis_round.th.duration = 1.0;
        d.analysis_round.th.dt = 0.01;
        d.dynamic.functions.push(TimeFunction {
            id: 1,
            name: "Pulse".into(),
            unit: TimeFunctionUnit::Dimensionless,
            outside: OutsideInterval::Zero,
            points: vec![[0.0, 0.0], [0.2, 1.0], [0.4, 0.0]],
            source: String::new(),
        });
        d.dynamic.functions.push(TimeFunction {
            id: 2,
            name: "GM".into(),
            unit: TimeFunctionUnit::G,
            outside: OutsideInterval::Hold,
            points: vec![[0.0, 0.0], [0.5, 0.2], [1.0, 0.0]],
            source: "record.txt".into(),
        });
        d.dynamic.next_function_id = 3;
        d.dynamic.loads.push(DynamicNodalLoad {
            id: 1,
            node: roof,
            function: 1,
            factor: 2.0,
            components: [50_000.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            enabled: true,
            arrival: 0.0,
            phase_deg: 0.0,
        });
        d.dynamic.next_load_id = 2;
    })
    .unwrap();

    let peak = |m: &EditModel| match run_time_history(m, None).unwrap() {
        AnalysisRoundOutput::TimeHistory { result, .. } => {
            assert!(!result.summary.is_empty(), "summary header");
            result
        }
        _ => panic!("wrong output"),
    };
    // Ground (library, g units) + dynamic together.
    let mut both = m.clone();
    both.edit_loads(|d| {
        d.analysis_round.th.source = GroundSource::Library;
        d.analysis_round.th.ground_function = 2;
        d.analysis_round.th.scale_to_pga = false;
    })
    .unwrap();
    let r_both = peak(&both);
    assert!(r_both.summary.contains("GM") && r_both.summary.contains("Pulse"));
    assert!(r_both.ground_accel.iter().any(|g| g[0].abs() > 0.1));
    // Dynamic only.
    let mut dyn_only = both.clone();
    dyn_only
        .edit_loads(|d| d.analysis_round.th.ground_enabled = false)
        .unwrap();
    let r_dyn = peak(&dyn_only);
    assert!(r_dyn.ground_accel.iter().all(|g| g[0] == 0.0));
    assert!(r_dyn.peak_disp > 0.0);
    // Ground only.
    let mut gnd_only = both.clone();
    gnd_only
        .edit_loads(|d| d.analysis_round.th.dynamic_enabled = false)
        .unwrap();
    let r_gnd = peak(&gnd_only);
    // Superposition: both = dyn + gnd at the roof DOF.
    let dof = 6 * roof_idx;
    for i in 0..r_both.times.len() {
        let sum = r_dyn.disp[i][dof] + r_gnd.disp[i][dof];
        assert!(
            (r_both.disp[i][dof] - sum).abs() < 1e-10,
            "step {i}: {} vs {sum}",
            r_both.disp[i][dof]
        );
    }
    // Both switches off: explicit error, not a silent zero run.
    let mut off = both.clone();
    off.edit_loads(|d| {
        d.analysis_round.th.ground_enabled = false;
        d.analysis_round.th.dynamic_enabled = false;
    })
    .unwrap();
    assert!(run_time_history(&off, None).is_err());
    // Dimensionless function as ground motion: rejected.
    let mut bad = both.clone();
    bad.edit_loads(|d| d.analysis_round.th.ground_function = 1)
        .unwrap();
    assert!(run_time_history(&bad, None).is_err());
    // Definition edit bumps revision (stale results invalidate).
    let rev = both.revision();
    let fp = both.fingerprint();
    both.edit_loads(|d| d.dynamic.functions[0].points[1][1] = 1.5)
        .unwrap();
    assert!(both.revision() > rev, "revision must bump");
    assert_ne!(both.fingerprint(), fp, "fingerprint must change");
    // Harmonic dynamic-amplitude entry.
    let mut harm = m.clone();
    harm.edit_loads(|d| d.analysis_round.harmonic.excitation = 1)
        .unwrap();
    match run_harmonic(&harm).unwrap() {
        AnalysisRoundOutput::Harmonic { result, .. } => {
            assert!(result.peak.iter().any(|p| *p > 0.0));
            assert!(result.summary.contains("harmonic") || result.summary.contains("谐响应"));
            let csv = harmonic_csv(&result, roof_idx, 0);
            assert!(csv.starts_with("# "));
        }
        _ => panic!("wrong output"),
    }
    // Mass source + Rayleigh anchor helpers.
    assert!(mass_source_summary(&m).contains("kg"));
    let w = rayleigh_anchor_freqs(&m).unwrap();
    assert!(w[0] > 0.0 && w[1] >= w[0]);
    // Non-uniform record: warning + original points preserved.
    let rec = parse_record_detailed("0.0, 0.1\n0.02, 0.2\n0.05, 0.3\n0.06, 0.1\n", 0.01).unwrap();
    assert!(
        rec.warnings
            .iter()
            .any(|w| w.contains("non-uniform") || w.contains("非均匀")),
        "{:?}",
        rec.warnings
    );
    assert_eq!(rec.points[2], [0.05, 0.3]);
    assert!(parse_record_detailed("0.02, 0.1\n0.01, 0.2\n", 0.01).is_err());
}

/// TH1b benchmark: Time Varying Static Load ramped slowly to the
/// full case load and held settles to the static solution of that
/// case (nodal + member uniform load equivalent nodal loads in
/// the pattern); warnings for sudden application / zero case /
/// settlements; harmonic labels TV as not participating.
#[test]
fn th1b_time_varying_static_runner() {
    use crate::dynamic_loads::{
        ConcurrentResultGroup, OutsideInterval, ResultChannel, ResultFunction, TimeFunction,
        TimeFunctionUnit, TimeVaryingStaticLoad, evaluate_concurrent_groups,
        evaluate_result_functions,
    };
    use crate::edit_model::MemberUniformLoad3D;
    let mut m = build_portal_edit();
    // Beam uniform load in the default case (member index 1).
    let beam = m.members()[1].id;
    m.set_member_uniform_load(beam, MemberUniformLoad3D::new(0.0, 0.0, -10_000.0))
        .unwrap();
    let case = m.load_cases()[0].id;
    let roof = m.nodes()[2].id.0;
    // Static reference solution of the same case.
    let frame = m.to_frame_model_for_case(case).unwrap();
    let statik = frame.solve().unwrap();
    m.edit_loads(|d| {
        d.analysis_round.th.duration = 8.0;
        d.analysis_round.th.dt = 0.01;
        d.analysis_round.th.zeta = 0.2;
        d.analysis_round.th.ground_enabled = false;
        d.analysis_round.th.dynamic_enabled = false;
        d.dynamic.functions.push(TimeFunction {
            id: 1,
            name: "RampHold".into(),
            unit: TimeFunctionUnit::Dimensionless,
            outside: OutsideInterval::Hold,
            points: vec![[0.0, 0.0], [4.0, 1.0]],
            source: String::new(),
        });
        d.dynamic.next_function_id = 2;
        d.dynamic.time_varying.push(TimeVaryingStaticLoad {
            id: 1,
            case: case.0,
            function: 1,
            factor: 1.0,
            enabled: true,
            arrival: 0.0,
        });
        d.dynamic.next_time_varying_id = 2;
        d.dynamic.result_functions.push(ResultFunction {
            id: 1,
            name: "UxRoof".into(),
            channel: ResultChannel::Disp,
            node: roof,
            dir: 0,
            member: 0,
            end: 0,
        });
        d.dynamic.result_functions.push(ResultFunction {
            id: 2,
            name: "BaseX".into(),
            channel: ResultChannel::BaseShear,
            node: 0,
            dir: 0,
            member: 0,
            end: 0,
        });
        d.dynamic.next_result_function_id = 3;
        d.dynamic.concurrent_groups.push(ConcurrentResultGroup {
            id: 1,
            name: "G".into(),
            governing: 1,
            members: vec![1, 2],
        });
        d.dynamic.next_concurrent_group_id = 2;
    })
    .unwrap();
    let result = match run_time_history(&m, None).unwrap() {
        AnalysisRoundOutput::TimeHistory { result, .. } => result,
        _ => panic!("wrong output"),
    };
    assert!(
        result.summary.contains("RampHold")
            && (result.summary.contains("total load history")
                || result.summary.contains("总荷载历程")),
        "{}",
        result.summary
    );
    // Settled final displacement ≈ static solution (all DOFs).
    let last = result.disp.last().unwrap();
    let scale = statik
        .displacements
        .iter()
        .map(|v| v.abs())
        .fold(0.0, f64::max);
    assert!(scale > 0.0);
    for (i, (u, us)) in last.iter().zip(&statik.displacements).enumerate() {
        assert!(
            (u - us).abs() <= 0.02 * scale,
            "dof {i}: settled {u} vs static {us} (scale {scale})"
        );
    }
    // Result functions on the real run + concurrent read.
    let hist = crate::signal::ThHistories {
        times: &result.times,
        disp: &result.disp,
        vel: &result.vel,
        accel: &result.accel,
        ground_accel: &result.ground_accel,
        base_shear: &result.base_shear,
        force_channels: &result.force_channels,
    };
    let values = evaluate_result_functions(&m.loads().dynamic, &hist, &|id| {
        m.node_index(crate::edit_model::NodeId(id))
    })
    .unwrap();
    assert_eq!(values.len(), 2);
    assert!(values[0].peak.abs() > 0.0);
    let rows = evaluate_concurrent_groups(&m.loads().dynamic, &values);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].concurrent, values[0].peak);
    // Definition edit bumps revision.
    let rev = m.revision();
    m.edit_loads(|d| d.dynamic.time_varying[0].factor = 1.5)
        .unwrap();
    assert!(m.revision() > rev);
    // Sudden application warning: function starting at 1.
    let mut sudden = m.clone();
    sudden
        .edit_loads(|d| {
            d.dynamic.functions[0].points = vec![[0.0, 1.0], [4.0, 1.0]];
            d.analysis_round.th.duration = 0.5;
        })
        .unwrap();
    match run_time_history(&sudden, None).unwrap() {
        AnalysisRoundOutput::TimeHistory { result, .. } => {
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|w| w.contains("suddenly") || w.contains("突加")),
                "{:?}",
                result.warnings
            );
        }
        _ => panic!("wrong output"),
    }
    // Zero-load case warning (new empty case).
    let mut zero = m.clone();
    let empty = zero.add_load_case("EMPTY").unwrap();
    zero.edit_loads(|d| {
        d.dynamic.time_varying[0].case = empty.0;
        d.analysis_round.th.duration = 0.5;
    })
    .unwrap();
    match run_time_history(&zero, None).unwrap() {
        AnalysisRoundOutput::TimeHistory { result, .. } => {
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|w| w.contains("zero assembled") || w.contains("为零")),
                "{:?}",
                result.warnings
            );
        }
        _ => panic!("wrong output"),
    }
    // Harmonic: TV loads labelled not participating.
    match run_harmonic(&m).unwrap() {
        AnalysisRoundOutput::Harmonic { result, .. } => {
            assert!(
                result.summary.contains("time varying static")
                    || result.summary.contains("时变静力"),
                "{}",
                result.summary
            );
        }
        _ => panic!("wrong output"),
    }
    // All three switches off: explicit error.
    let mut off = m.clone();
    off.edit_loads(|d| d.analysis_round.th.time_varying_enabled = false)
        .unwrap();
    assert!(run_time_history(&off, None).is_err());
}

/// TH2a benchmark: force channels recorded at run time through
/// the model runner — member force settles to the static end
/// force (fixed-end terms of the beam uniform load included),
/// concurrent group governed by the member force reads the
/// displacement at the same instant (not its own peak), a
/// re-pointed channel is explicitly unavailable (rerun hint,
/// never fabricated), and the channel cap refuses the run.
#[test]
fn th2a_force_channels_runner() {
    use crate::dynamic_loads::{
        ConcurrentResultGroup, OutsideInterval, ResultChannel, ResultFunction, TimeFunction,
        TimeFunctionUnit, TimeVaryingStaticLoad, evaluate_concurrent_groups,
        evaluate_result_functions,
    };
    use crate::edit_model::MemberUniformLoad3D;
    let mut m = build_portal_edit();
    let beam = m.members()[1].id;
    m.set_member_uniform_load(beam, MemberUniformLoad3D::new(0.0, 0.0, -10_000.0))
        .unwrap();
    let case = m.load_cases()[0].id;
    let roof = m.nodes()[2].id.0;
    let base = m.nodes()[0].id.0;
    let frame = m.to_frame_model_for_case(case).unwrap();
    let statik = frame.solve().unwrap();
    // Beam is member index 1 (along X, vertical load bends
    // about local y); j-end My static reference.
    let static_mz = statik.member_end_forces[1][10];
    assert!(static_mz.abs() > 100.0, "static Mz {static_mz}");
    m.edit_loads(|d| {
        d.analysis_round.th.duration = 8.0;
        d.analysis_round.th.dt = 0.01;
        d.analysis_round.th.zeta = 0.2;
        d.analysis_round.th.ground_enabled = false;
        d.analysis_round.th.dynamic_enabled = false;
        d.dynamic.functions.push(TimeFunction {
            id: 1,
            name: "RampHold".into(),
            unit: TimeFunctionUnit::Dimensionless,
            outside: OutsideInterval::Hold,
            points: vec![[0.0, 0.0], [4.0, 1.0]],
            source: String::new(),
        });
        d.dynamic.next_function_id = 2;
        d.dynamic.time_varying.push(TimeVaryingStaticLoad {
            id: 1,
            case: case.0,
            function: 1,
            factor: 1.0,
            enabled: true,
            arrival: 0.0,
        });
        d.dynamic.next_time_varying_id = 2;
        for (id, name, channel, node, dir, member, end) in [
            (1, "MyBeam", ResultChannel::MemberForce, 0, 4, beam.0, 1),
            (2, "UxRoof", ResultChannel::Disp, roof, 0, 0, 0),
            (3, "RzBase", ResultChannel::Reaction, base, 2, 0, 0),
        ] {
            d.dynamic.result_functions.push(ResultFunction {
                id,
                name: name.into(),
                channel,
                node,
                dir,
                member,
                end,
            });
        }
        d.dynamic.next_result_function_id = 4;
        d.dynamic.concurrent_groups.push(ConcurrentResultGroup {
            id: 1,
            name: "G".into(),
            governing: 1,
            members: vec![1, 2, 3],
        });
        d.dynamic.next_concurrent_group_id = 2;
    })
    .unwrap();
    let result = match run_time_history(&m, None).unwrap() {
        AnalysisRoundOutput::TimeHistory { result, .. } => result,
        _ => panic!("wrong output"),
    };
    assert_eq!(result.force_channels.len(), 2);
    assert!(
        result.summary.contains("force channel") || result.summary.contains("内力通道"),
        "{}",
        result.summary
    );
    let hist = crate::signal::ThHistories {
        times: &result.times,
        disp: &result.disp,
        vel: &result.vel,
        accel: &result.accel,
        ground_accel: &result.ground_accel,
        base_shear: &result.base_shear,
        force_channels: &result.force_channels,
    };
    let values = evaluate_result_functions(&m.loads().dynamic, &hist, &|id| {
        m.node_index(crate::edit_model::NodeId(id))
    })
    .unwrap();
    assert!(values.iter().all(|v| v.unavailable.is_none()));
    // Settled member force ≈ static end force (fixed-end terms).
    let settled = *values[0].series.last().unwrap();
    assert!(
        (settled - static_mz).abs() < 0.02 * static_mz.abs(),
        "settled {settled} vs static {static_mz}"
    );
    // Concurrent: governing = member force; displacement read at
    // the governing peak instant, exactly the series value there.
    let rows = evaluate_concurrent_groups(&m.loads().dynamic, &values);
    assert_eq!(rows.len(), 3);
    let gov = &values[0];
    assert_eq!(rows[1].concurrent, values[1].series[gov.peak_index]);
    assert_eq!(rows[2].concurrent, values[2].series[gov.peak_index]);
    // Re-pointed channel (different end) after the run:
    // explicitly unavailable with a rerun hint, empty series.
    let mut repointed = m.loads().dynamic.clone();
    repointed.result_functions[0].end = 0;
    let values2 = evaluate_result_functions(&repointed, &hist, &|id| {
        m.node_index(crate::edit_model::NodeId(id))
    })
    .unwrap();
    assert!(values2[0].unavailable.is_some());
    assert!(values2[0].series.is_empty());
    // Cap below the defined channel count refuses the run.
    let mut capped = m.clone();
    capped
        .edit_loads(|d| d.analysis_round.th.force_channel_cap = 1)
        .unwrap();
    let err = run_time_history(&capped, None).unwrap_err();
    assert!(err.contains("cap") || err.contains("上限"), "{err}");
}

/// TH2b benchmark (pitfall 9): arrival time is exactly zero
/// before arrival even when the function outside interval is
/// HOLD with a non-zero first ordinate, for both dynamic nodal
/// and time-varying static loads; response starts only after.
#[test]
fn th2b_arrival_zero_before() {
    use crate::dynamic_loads::{
        DynamicNodalLoad, OutsideInterval, TimeFunction, TimeFunctionUnit, TimeVaryingStaticLoad,
    };
    // Unit level: HOLD function starting at 1.
    let f = TimeFunction {
        id: 1,
        name: "Hold1".into(),
        unit: TimeFunctionUnit::Dimensionless,
        outside: OutsideInterval::Hold,
        points: vec![[0.0, 1.0], [1.0, 1.0]],
        source: String::new(),
    };
    let s = f.sample_with_arrival(0.1, 30, 1.0);
    assert!(s[..10].iter().all(|v| *v == 0.0), "{s:?}");
    assert_eq!(s[10], 1.0);
    // Runner level: dynamic load arriving at t = 1 s.
    let mut m = build_portal_edit();
    let roof = m.nodes()[2].id.0;
    let case = m.load_cases()[0].id.0;
    m.edit_loads(|d| {
        d.analysis_round.th.duration = 2.0;
        d.analysis_round.th.dt = 0.01;
        d.analysis_round.th.ground_enabled = false;
        d.dynamic.functions.push(f.clone());
        d.dynamic.next_function_id = 2;
        d.dynamic.loads.push(DynamicNodalLoad {
            id: 1,
            node: roof,
            function: 1,
            factor: 1.0,
            components: [50_000.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            enabled: true,
            arrival: 1.0,
            phase_deg: 0.0,
        });
        d.dynamic.next_load_id = 2;
        d.dynamic.time_varying.push(TimeVaryingStaticLoad {
            id: 1,
            case,
            function: 1,
            factor: 1.0,
            enabled: true,
            arrival: 1.0,
        });
        d.dynamic.next_time_varying_id = 2;
    })
    .unwrap();
    let result = match run_time_history(&m, None).unwrap() {
        AnalysisRoundOutput::TimeHistory { result, .. } => result,
        _ => panic!("wrong output"),
    };
    let roof_idx = m.node_index(crate::edit_model::NodeId(roof)).unwrap();
    for (i, t) in result.times.iter().enumerate() {
        if *t < 1.0 {
            assert_eq!(
                result.disp[i][roof_idx * 6],
                0.0,
                "disp before arrival at t={t}"
            );
        }
    }
    assert!(result.peak_disp > 0.0);
    // Harmonic warns arrival does not participate.
    let mut h = m.clone();
    h.edit_loads(|d| {
        d.analysis_round.harmonic.excitation = 1;
    })
    .unwrap();
    match run_harmonic(&h).unwrap() {
        AnalysisRoundOutput::Harmonic { result, .. } => {
            assert!(
                result.summary.contains("arrival") || result.summary.contains("到达时间"),
                "{}",
                result.summary
            );
        }
        _ => panic!("wrong output"),
    }
}

/// X4c: a dangling pushover gravity case id is refused by
/// name instead of silently running without the preload;
/// the u32::MAX sentinel (none) and the default 0 (case 0)
/// keep their meaning.
#[test]
fn pushover_dangling_gravity_case_refused_by_name() {
    let mut m = build_portal_edit();
    m.edit_loads(|d| {
        d.analysis_round.pushover.target_disp = 0.05;
        d.analysis_round.pushover.steps = 20;
        d.analysis_round.pushover.gravity_case = 999_999;
    })
    .unwrap();
    let err = run_pushover(&m).err().unwrap();
    assert!(
        err.contains("999999") && (err.contains("gravity") || err.contains("重力")),
        "dangling pushover gravity must be named: {err}"
    );
    // Sentinel = no gravity preload: runs.
    m.edit_loads(|d| d.analysis_round.pushover.gravity_case = u32::MAX)
        .unwrap();
    assert!(run_pushover(&m).is_ok());
    // Default 0 = case 0 exists here: runs (unchanged).
    m.edit_loads(|d| d.analysis_round.pushover.gravity_case = 0)
        .unwrap();
    assert!(run_pushover(&m).is_ok());
}

/// X4d benchmark 3: pushover has no P-Δ — the named warning
/// must reach BOTH the result warnings and the exported
/// report text (pushover CSV header), verbatim, so neither
/// surface can silently present the curve as geometric-
/// nonlinear.
#[test]
fn x4d_pushover_no_pdelta_warning_in_result_and_report() {
    let mut m = build_portal_edit();
    m.edit_loads(|d| {
        d.analysis_round.pushover.target_disp = 0.05;
        d.analysis_round.pushover.steps = 20;
    })
    .unwrap();
    match run_pushover(&m).unwrap() {
        AnalysisRoundOutput::Pushover { result, .. } => {
            let warning = result
                .warnings
                .iter()
                .find(|w| w.contains("P-delta") && w.contains("partial"))
                .unwrap_or_else(|| panic!("no P-delta warning in result: {:?}", result.warnings))
                .clone();
            let csv = pushover_csv(&result);
            assert!(
                csv.contains(&format!("# warning: {warning}")),
                "report text must carry the P-delta warning verbatim:\n{csv:.400}"
            );
        }
        _ => panic!("wrong output"),
    }
}
