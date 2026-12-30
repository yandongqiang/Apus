//! Model-layer tests for the nonlinear round (demo frame, serde compat,
//! CSV/report, control modes, stage carry-over).

use super::*;

#[test]
fn demo_frame_hinges_form_and_curve_peaks() {
    let m = nonlinear_demo();
    let out = run_nonlinear(&m).unwrap();
    // 3 members × 2 ends × 2 axes, none released.
    assert_eq!(out.hinges.len(), 12);
    assert!(
        out.hinges.iter().any(|h| h.state != "elastic"),
        "at least one hinge must yield: {:?}",
        out.hinges
    );
    assert!(out.peak_lambda > 0.0, "peak λ {}", out.peak_lambda);
    assert!(out.curve.len() > 10);
    assert!(!out.mechanism, "demo run should reach the target");
    assert!(
        (out.final_disp - 0.15).abs() < 0.01,
        "final disp {}",
        out.final_disp
    );
    // Slack diagonal tie engages under lateral drift.
    assert_eq!(out.gaps.len(), 1);
    assert!(
        out.gaps[0].active,
        "gap tie should engage: {:?}",
        out.gaps[0]
    );
    assert!(out.gaps[0].force_kn > 0.0);
    // Softening backbone (residual 0.7): λ after the peak does not exceed it.
    assert!(out.final_lambda <= out.peak_lambda + 1e-9);
    assert!(out.summary().contains("Nonlinear") || out.summary().contains("非线性"));
}

#[test]
fn settings_serde_roundtrip_and_old_file_default() {
    let s = NonlinearSettings {
        control: 2,
        assignments: vec![HingeAssignDef {
            member_id: 3,
            end: 1,
            axis: 1,
            my_knm: 42.0,
            property: String::new(),
        }],
        gaps: vec![GapDef::default()],
        stage_mode: true,
        stage_cases: vec![0, 1],
        ..Default::default()
    };
    let json = serde_json::to_string(&s).unwrap();
    let back: NonlinearSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(s, back);
    // Old project files have no `nonlinear` field / partial objects:
    // missing fields fall back to defaults (additive serde).
    let partial: NonlinearSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(partial, NonlinearSettings::default());
    assert!(NonlinearSettings::default().is_default());
    assert!(!s.is_default());
    // LoadsData without the field (pre-round file) still parses.
    let loads: crate::loads::LoadsData = serde_json::from_str("{}").unwrap();
    assert!(loads.nonlinear.is_default());
    // Default settings are skipped on save (old files stay byte-stable).
    let saved = serde_json::to_string(&crate::loads::LoadsData::default()).unwrap();
    assert!(!saved.contains("nonlinear"), "saved: {saved}");
}

#[test]
fn csv_and_report_contain_hinge_rows() {
    let m = nonlinear_demo();
    let out = run_nonlinear(&m).unwrap();
    let csv = nonlinear_csv(&out);
    assert!(csv.contains("control_disp_m,lambda"));
    // 0.20b: hinge rows gained axial_kN/pm_utilization/pm_factor.
    assert!(csv.contains(
        "hinge,member_id,end,axis,theta_rad,moment_kNm,state,axial_kN,pm_utilization,pm_factor"
    ));
    assert!(csv.contains("tension-only"));
    let hinge_rows = csv
        .lines()
        .filter(|l| {
            let cols: Vec<&str> = l.split(',').collect();
            cols.len() == 10 && ["elastic", "yielded", "ultimate", "residual"].contains(&cols[6])
        })
        .count();
    assert_eq!(hinge_rows, out.hinges.len());
    let report = nonlinear_report(&m.loads().nonlinear, &out);
    assert!(report.contains("My = 15.0"));
    assert!(report.contains("partial"));
}

#[test]
fn control_modes_and_selected_hinges() {
    let m = nonlinear_demo();
    // Load control to λ = 0.5.
    let mut s = m.loads().nonlinear.clone();
    s.control = 0;
    s.target_lambda = 0.5;
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert!(
        (out.final_lambda - 0.5).abs() < 1e-6,
        "λ {}",
        out.final_lambda
    );
    // Arc-length: `steps` increments of ds in the displacement norm, so
    // the final control displacement lands short of target_disp.
    s.control = 2;
    s.target_disp = 0.15;
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert!(
        out.peak_lambda > 0.0 && out.final_disp > 0.03 && out.curve.len() > 10,
        "arc-length must trace toward +target_disp: peak λ {}, final disp {}",
        out.peak_lambda,
        out.final_disp
    );
    // Selected-members mode with an explicit assignment + a stale id.
    s.control = 1;
    s.hinge_mode = 1;
    let member_id = m.members()[0].id.0;
    s.assignments = vec![
        HingeAssignDef {
            member_id,
            end: 0,
            axis: 2,
            my_knm: 10.0,
            property: String::new(),
        },
        HingeAssignDef {
            member_id: 999_999,
            end: 0,
            axis: 2,
            my_knm: 0.0,
            property: String::new(),
        },
    ];
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert_eq!(out.hinges.len(), 1);
    assert!(out.warnings.iter().any(|w| w.contains("999999")));
}

#[test]
fn stage_mode_carries_state() {
    let m = nonlinear_demo();
    let mut s = m.loads().nonlinear.clone();
    s.stage_mode = true;
    // Stage 1: gravity case as pattern (small λ), stage 2: lateral push.
    s.stage_cases = vec![s.gravity_case, s.pattern_case];
    s.control = 0;
    s.target_lambda = 0.5;
    s.steps = 10;
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert_eq!(out.stages.len(), 2);
    assert_eq!(out.stages[1].case_name, "NL-PUSH");
    assert!(out.curve.len() > 10);
    // Stage mode without cases is an honest error.
    s.stage_cases.clear();
    assert!(run_nonlinear_settings(&m, &s).is_err());
}

#[test]
fn zero_pattern_is_an_error() {
    let mut m = crate::model::build_portal_edit();
    // Clear the only nodal load → pattern vector is zero.
    let roof = m.nodes()[2].id;
    m.set_nodal_load(roof, NodalLoadSpec::default()).unwrap();
    assert!(run_nonlinear(&m).is_err());
}

// ---- F2: fibre + hysteresis ----

#[test]
fn fibre_preview_benchmarks() {
    let s = NonlinearSettings::default();
    let p = fibre_preview(&s).unwrap();
    assert!(p.fibre_count > 100);
    assert!(p.mphi.len() > 50 && p.pm.len() > 50);
    // Default RC section 300x600, 3x20 top/bottom: My ~ 200 kN·m.
    let [_, m_y] = p.mphi_yield.expect("yield");
    assert!(m_y > 150.0 && m_y < 250.0, "M_y {m_y}");
    assert!(p.pm_n_compression_kn < -5000.0);
    assert!(p.pm_n_tension_kn > 500.0);
    assert!(p.pm_balanced.is_some());
    // Backbone loop dissipates nothing; Clough does.
    assert_eq!(p.loop_energy_j, 0.0);
    let mut s2 = s.clone();
    s2.hysteresis.model = 2;
    let p2 = fibre_preview(&s2).unwrap();
    assert!(p2.loop_energy_j > 0.0, "clough energy {}", p2.loop_energy_j);
}

#[test]
fn fibre_run_on_demo_frame() {
    let m = nonlinear_demo();
    let mut s = m.loads().nonlinear.clone();
    s.fibre.assign_mode = 1; // all members
    s.gaps.clear();
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert_eq!(out.fibres.len(), m.members().len());
    assert!(out.hinges.is_empty(), "hinges dropped on fibre members");
    assert!(out.peak_lambda > 0.0, "peak λ {}", out.peak_lambda);
    assert!(
        out.fibres.iter().any(|f| f.yielded_fibres > 0),
        "some fibres yield: {:?}",
        out.fibres
    );
    let csv = nonlinear_csv(&out);
    assert!(csv.contains("fibre,member_id"));
    let report = nonlinear_report(&s, &out);
    assert!(report.contains("partial"));
    assert!(out.summary().contains("fibre") || out.summary().contains("纤维"));
}

#[test]
fn hysteresis_run_dissipates() {
    let m = nonlinear_demo();
    let mut s = m.loads().nonlinear.clone();
    s.hysteresis.model = 3; // Takeda
    s.stage_mode = true;
    s.stage_cases = vec![s.pattern_case, s.pattern_case];
    s.target_disp = 0.1;
    let out = run_nonlinear_settings(&m, &s).unwrap();
    // Monotonic stages: dissipation may be small but the run works
    // and reports per-hinge values.
    assert!(out.hinges.iter().all(|h| h.dissipated_j >= 0.0));
    assert!(out.peak_lambda > 0.0);
}

#[test]
fn fibre_settings_serde_old_file() {
    // Pre-F2 settings JSON has no fibre/hysteresis fields.
    let old: NonlinearSettings = serde_json::from_str(r#"{"control":1,"my_knm":50.0}"#).unwrap();
    assert_eq!(old.fibre, FibreSettings::default());
    assert_eq!(old.hysteresis, HysteresisSettings::default());
    let mut s = NonlinearSettings::default();
    s.fibre.assign_mode = 2;
    s.fibre.member_ids = vec![1, 2];
    s.hysteresis.model = 2;
    let json = serde_json::to_string(&s).unwrap();
    let back: NonlinearSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(s, back);
}

/// X4c: a dangling pattern/gravity case id (deleted after
/// being selected) is refused by name instead of silently
/// substituting the first case / no gravity; the u32::MAX
/// sentinel keeps its "not set" meaning.
#[test]
fn dangling_pattern_and_gravity_cases_refused_by_name() {
    let m = nonlinear_demo();
    // Sentinel resolution (unit): MAX = not set, existing id
    // resolves, dangling id errors naming id + role.
    assert_eq!(resolve_case(&m, u32::MAX, "pattern", "模式").unwrap(), None);
    let dl = m.load_cases()[0].id;
    assert_eq!(resolve_case(&m, dl.0, "gravity", "重力").unwrap(), Some(dl));
    let err = resolve_case(&m, 999_999, "gravity", "重力").unwrap_err();
    assert!(err.contains("999999") && err.contains("gravity"), "{err}");

    let mut s = m.loads().nonlinear.clone();
    s.pattern_case = 999_999;
    let err = run_nonlinear_settings(&m, &s).err().unwrap();
    assert!(
        err.contains("999999") && (err.contains("pattern") || err.contains("模式")),
        "dangling pattern must be named: {err}"
    );
    let mut s = m.loads().nonlinear.clone();
    s.gravity_case = 999_998;
    let err = run_nonlinear_settings(&m, &s).err().unwrap();
    assert!(
        err.contains("999998") && (err.contains("gravity") || err.contains("重力")),
        "dangling gravity must be named: {err}"
    );
    // Sentinel gravity = no preload: the demo still runs.
    let mut s = m.loads().nonlinear.clone();
    s.gravity_case = u32::MAX;
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert!(out.peak_lambda > 0.0);
}

/// X4c: the run-level mechanism flag is the OR over stages
/// and names the first mechanism stage — an intermediate
/// mechanism followed by a converging stage must not read
/// as clean.  (Unit-level: every stage shares one control
/// target in the model layer, so a real two-stage
/// mechanism-then-converge run cannot be staged through the
/// settings; the summary is the exact code the merge uses.)
#[test]
fn mechanism_flag_is_any_stage_and_names_first() {
    let names = vec!["DL".to_string(), "PUSH".to_string(), "UNLOAD".to_string()];
    assert_eq!(
        mechanism_summary(&[false, true, false], &names),
        (true, Some("PUSH".to_string()))
    );
    assert_eq!(
        mechanism_summary(&[true, true, false], &names),
        (true, Some("DL".to_string())),
        "first mechanism stage is named"
    );
    assert_eq!(mechanism_summary(&[false, false], &names), (false, None));
    // Non-stage mode (no names): flag still ORs, no name.
    assert_eq!(mechanism_summary(&[true], &[]), (true, None));
    assert_eq!(mechanism_summary(&[false], &[]), (false, None));
}

/// X4d benchmark 10c (mechanism marking, integration): a
/// stage that stops as a mechanism (load control far past
/// collapse) followed by another stage.  Current semantics:
/// later stages DO still run from the stopped state and
/// produce rows — so they must never read as a clean run:
/// the run-level mechanism flag is true, the first mechanism
/// stage is named in the warnings, its stage row is marked,
/// and the summary says stopped/mechanism.
#[test]
fn x4d_mechanism_stage_marks_run_and_names_stage() {
    let m = nonlinear_demo();
    let mut s = m.loads().nonlinear.clone();
    s.stage_mode = true;
    s.stage_cases = vec![s.pattern_case, s.pattern_case];
    s.control = 0; // load control
    s.target_lambda = 5.0; // far past the portal collapse λ
    s.steps = 20;
    // No gap tie to carry the sway after hinge collapse and
    // no residual hinge strength: a true sway mechanism.
    s.gaps.clear();
    s.residual_ratio = 0.0;
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert_eq!(out.stages.len(), 2, "later stage still produces a row");
    // Independent truth: sway collapse V = 4·My/h = 4·15/3
    // = 20 kN on a 50 kN pattern → λc ≈ 0.4; the stopped
    // stage must sit at collapse, not at the λ = 5 target.
    assert!(
        (out.stages[0].final_lambda - 0.4).abs() < 0.05,
        "stopped lambda {} vs hand collapse 0.4",
        out.stages[0].final_lambda
    );
    assert!(
        out.stages[0].mechanism,
        "first stage must stop as mechanism: {:?}",
        out.stages[0]
    );
    assert!(out.mechanism, "run-level flag must be set");
    assert!(
        out.warnings.iter().any(|w| w.contains("NL-PUSH")
            && (w.contains("mechanism") || w.contains("机构"))
            && w.contains("partial")),
        "first mechanism stage must be named: {:?}",
        out.warnings
    );
    let summary = out.summary();
    assert!(
        summary.contains("mechanism") || summary.contains("机构"),
        "summary must not read clean: {summary}"
    );
}

// ---- NL: named hinge / inelastic-material / plastic libraries ----

#[test]
fn nl_library_validation_refuses_by_name() {
    let mut s = NonlinearSettings::default();
    // Duplicate + empty names, per library class.
    s.hinge_properties = vec![
        HingePropertyDef {
            name: "H1".into(),
            ..Default::default()
        },
        HingePropertyDef {
            name: "H1".into(),
            ..Default::default()
        },
    ];
    let e = s.validate_libraries().unwrap_err();
    assert!(
        e.contains("H1") && (e.contains("duplicate") || e.contains("重复")),
        "{e}"
    );
    s.hinge_properties = vec![HingePropertyDef::default()];
    assert!(s.validate_libraries().is_err(), "empty name refused");
    // Illegal hinge parameters name the entry.
    s.hinge_properties = vec![HingePropertyDef {
        name: "BAD".into(),
        theta_y: 0.03,
        theta_u: 0.02,
        ..Default::default()
    }];
    let e = s.validate_libraries().unwrap_err();
    assert!(e.contains("BAD"), "{e}");
    // Dangling hinge-property reference.
    s.hinge_properties.clear();
    s.assignments = vec![HingeAssignDef {
        member_id: 1,
        property: "GHOST".into(),
        ..Default::default()
    }];
    let e = s.validate_libraries().unwrap_err();
    assert!(e.contains("GHOST"), "{e}");
    s.assignments.clear();
    // Dangling inelastic-material reference + illegal set.
    s.fibre.material_set = "GHOST".into();
    let e = s.validate_libraries().unwrap_err();
    assert!(e.contains("GHOST"), "{e}");
    s.fibre.material_set.clear();
    s.inelastic_materials = vec![InelasticMaterialDef {
        name: "M1".into(),
        eps_cu: 0.001,
        ..Default::default()
    }];
    let e = s.validate_libraries().unwrap_err();
    assert!(e.contains("M1"), "{e}");
    s.inelastic_materials.clear();
    // Plastic: illegal fy / hardening / model, duplicate member.
    s.plastic_materials = vec![PlasticMaterialDef {
        name: "P1".into(),
        fy_mpa: 0.0,
        ..Default::default()
    }];
    assert!(s.validate_libraries().unwrap_err().contains("P1"));
    s.plastic_materials[0].fy_mpa = 355.0;
    s.plastic_materials[0].hardening_ratio = 1.0;
    assert!(s.validate_libraries().unwrap_err().contains("P1"));
    s.plastic_materials[0].hardening_ratio = 0.01;
    s.plastic_materials[0].model = 1;
    assert!(s.validate_libraries().unwrap_err().contains("P1"));
    s.plastic_materials[0].model = 0;
    s.plastic_materials[0].member_ids = vec![7];
    s.plastic_materials.push(PlasticMaterialDef {
        name: "P2".into(),
        member_ids: vec![7],
        ..Default::default()
    });
    let e = s.validate_libraries().unwrap_err();
    assert!(
        e.contains('7') && e.contains("P1") && e.contains("P2"),
        "{e}"
    );
}

#[test]
fn nl_hinge_property_priority_and_run() {
    let m = nonlinear_demo();
    let mut s = m.loads().nonlinear.clone();
    s.hinge_properties = vec![HingePropertyDef {
        name: "WEAK".into(),
        my_knm: 5.0,
        mu_knm: 6.0,
        theta_y: 0.002,
        theta_u: 0.01,
        residual_ratio: 0.5,
    }];
    let member_id = m.members()[0].id.0;
    // Priority: property backbone as entered...
    let a = HingeAssignDef {
        member_id,
        end: 0,
        axis: 2,
        my_knm: 0.0,
        property: "WEAK".into(),
    };
    let bb = s.backbone_for_assignment(&a).unwrap();
    assert_eq!((bb.my, bb.mu, bb.theta_y), (5000.0, 6000.0, 0.002));
    // ...My override wins and scales Mu by the ratio...
    let a2 = HingeAssignDef {
        my_knm: 10.0,
        ..a.clone()
    };
    let bb = s.backbone_for_assignment(&a2).unwrap();
    assert_eq!((bb.my, bb.mu), (10000.0, 12000.0));
    // ...empty property = global backbone (pre-NL behaviour).
    let a3 = HingeAssignDef {
        property: String::new(),
        ..a.clone()
    };
    let bb = s.backbone_for_assignment(&a3).unwrap();
    assert_eq!(bb.my, s.my_knm * 1000.0);
    // Run with the weak property at both column bases: hinge
    // moments stay at/below the property Mu (softening to
    // residual 0.5*Mu past theta_r).
    s.hinge_mode = 1;
    s.assignments = [0usize, 2]
        .iter()
        .map(|&mi| HingeAssignDef {
            member_id: m.members()[mi].id.0,
            end: 0,
            axis: 1,
            my_knm: 0.0,
            property: "WEAK".into(),
        })
        .collect();
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert_eq!(out.hinges.len(), 2);
    assert!(
        out.hinges.iter().all(|h| h.moment_knm.abs() <= 6.0 + 1e-9),
        "property Mu caps the moment: {:?}",
        out.hinges
    );
    assert!(out.hinges.iter().any(|h| h.state != "elastic"));
}

#[test]
fn nl_inelastic_material_set_applies_and_runs() {
    let mut s = NonlinearSettings::default();
    let base = fibre_preview(&s).unwrap();
    // A stronger named set referenced by the fibre section
    // changes the preview (higher steel fy -> higher My).
    let mut strong = InelasticMaterialDef::from_fibre("STRONG", &s.fibre);
    strong.fy_mpa = 600.0;
    strong.fck_mpa = 50.0;
    s.inelastic_materials = vec![strong];
    s.fibre.material_set = "STRONG".into();
    let eff = s.effective_fibre().unwrap();
    assert_eq!((eff.fy_mpa, eff.fck_mpa), (600.0, 50.0));
    assert_eq!(eff.depth_mm, s.fibre.depth_mm, "geometry untouched");
    let p = fibre_preview(&s).unwrap();
    assert!(
        p.mphi_yield.unwrap()[1] > base.mphi_yield.unwrap()[1],
        "stronger set raises My: {:?} vs {:?}",
        p.mphi_yield,
        base.mphi_yield
    );
    // Empty reference = embedded parameters, unchanged preview.
    s.fibre.material_set.clear();
    let p2 = fibre_preview(&s).unwrap();
    assert_eq!(p2.mphi_yield, base.mphi_yield);
    // Fibre run on the demo frame through the named set.
    let m = nonlinear_demo();
    let mut s = m.loads().nonlinear.clone();
    s.fibre.assign_mode = 1;
    s.gaps.clear();
    s.inelastic_materials = vec![InelasticMaterialDef {
        name: "RC40".into(),
        fck_mpa: 40.0,
        ..Default::default()
    }];
    s.fibre.material_set = "RC40".into();
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert_eq!(out.fibres.len(), m.members().len());
    assert!(out.peak_lambda > 0.0);
}

#[test]
fn nl_plastic_material_run_and_conflicts() {
    let m = nonlinear_demo();
    let mut s = m.loads().nonlinear.clone();
    // Plastic axial on both columns with a low fy so they yield
    // under the gravity preload + sway (axial force from the
    // 20 kN roof loads; section area of the demo columns makes
    // Ny = fy*A small at fy = 5 MPa).
    let cols: Vec<u32> = [0usize, 2].iter().map(|&mi| m.members()[mi].id.0).collect();
    s.plastic_materials = vec![PlasticMaterialDef {
        name: "SOFT".into(),
        fy_mpa: 5.0,
        hardening_ratio: 0.05,
        model: 0,
        unload_alpha: 0.0,
        member_ids: cols.clone(),
    }];
    let out = run_nonlinear_settings(&m, &s).unwrap();
    assert_eq!(out.plastics.len(), 2);
    assert!(out.plastics.iter().all(|p| p.material == "SOFT"));
    assert!(
        out.plastics.iter().all(|p| p.yield_kn > 0.0),
        "Ny = fy*A reported: {:?}",
        out.plastics
    );
    assert!(
        out.warnings
            .iter()
            .any(|w| w.contains("P-M") || w.contains("plastic")),
        "plastic partial warning present: {:?}",
        out.warnings
    );
    let csv = nonlinear_csv(&out);
    assert!(csv.contains("plastic,member_id,material"), "{csv}");
    let report = nonlinear_report(&s, &out);
    assert!(report.contains("SOFT"), "{report}");
    // Dangling plastic member refuses by name.
    s.plastic_materials[0].member_ids = vec![999_999];
    let e = run_nonlinear_settings(&m, &s).err().unwrap();
    assert!(e.contains("999999") && e.contains("SOFT"), "{e}");
    // Fibre + plastic on one member refuses by name.
    s.plastic_materials[0].member_ids = cols;
    s.fibre.assign_mode = 1;
    let e = run_nonlinear_settings(&m, &s).err().unwrap();
    assert!(
        e.contains("SOFT") && (e.contains("fibre") || e.contains("纤维")),
        "{e}"
    );
}

#[test]
fn nl_libraries_serde_old_file_compat() {
    // Pre-NL settings: no libraries, assignment without
    // property, fibre without material_set.
    let old: NonlinearSettings = serde_json::from_str(
        r#"{"control":1,"assignments":[{"member_id":3,"end":0,"axis":2,"my_knm":10.0}],"fibre":{"assign_mode":2,"member_ids":[1]}}"#,
    )
    .unwrap();
    assert!(old.hinge_properties.is_empty());
    assert!(old.inelastic_materials.is_empty());
    assert!(old.plastic_materials.is_empty());
    assert_eq!(old.assignments[0].property, "");
    assert_eq!(old.fibre.material_set, "");
    old.validate_libraries().unwrap();
    // Round-trip with all three libraries populated.
    let mut s = NonlinearSettings::default();
    s.hinge_properties = vec![HingePropertyDef {
        name: "H1".into(),
        ..Default::default()
    }];
    s.inelastic_materials = vec![InelasticMaterialDef {
        name: "M1".into(),
        ..Default::default()
    }];
    s.plastic_materials = vec![PlasticMaterialDef {
        name: "P1".into(),
        member_ids: vec![1, 2],
        ..Default::default()
    }];
    s.assignments = vec![HingeAssignDef {
        property: "H1".into(),
        ..Default::default()
    }];
    s.fibre.material_set = "M1".into();
    let json = serde_json::to_string(&s).unwrap();
    let back: NonlinearSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(s, back);
    back.validate_libraries().unwrap();
}

#[test]
fn nonlinear_history_hardening_020b() {
    // Demo run carries P-M + energy headlines (coupled default).
    let m = nonlinear_demo();
    let out = run_nonlinear(&m).unwrap();
    assert_eq!(m.loads().nonlinear.pm_mode, 1, "coupled is the GUI default");
    assert!(out.pm_status.max_utilization > 0.0);
    assert!(
        out.hinges
            .iter()
            .all(|h| h.pm_factor > 0.0 && h.pm_factor <= 1.0)
    );
    assert!(out.energy.external_work != 0.0);
    assert!(out.energy.residual_ratio.is_finite());
    let csv = nonlinear_csv(&out);
    assert!(csv.contains("pm_utilization"), "csv: {csv}");
    assert!(csv.contains("energy,external_work_J"), "csv: {csv}");
    let report = nonlinear_report(&m.loads().nonlinear, &out);
    assert!(report.contains("P-M"), "report: {report}");
    assert!(
        report.contains("Energy balance") || report.contains("能量平衡"),
        "report: {report}"
    );
    // Illegal hardening settings refuse by name (no clamping).
    for mutate in [
        (|s: &mut NonlinearSettings| s.pm_mode = 7) as fn(&mut NonlinearSettings),
        |s: &mut NonlinearSettings| s.pm_reference_fy_mpa = 0.0,
        |s: &mut NonlinearSettings| s.pm_min_factor = 0.0,
        |s: &mut NonlinearSettings| s.energy_residual_threshold = -0.1,
        |s: &mut NonlinearSettings| s.hysteresis.unload_alpha = 2.5,
        |s: &mut NonlinearSettings| s.fibre.steel_unload_alpha = -0.1,
    ] {
        let mut s = NonlinearSettings::default();
        mutate(&mut s);
        let e = s.validate_libraries().unwrap_err();
        assert!(
            e.contains("P-M")
                || e.contains("hysteresis")
                || e.contains("滞回")
                || e.contains("fibre")
                || e.contains("纤维")
                || e.contains("energy")
                || e.contains("能量"),
            "{e}"
        );
    }
    // Plastic unload exponent illegal refuses naming the entry.
    let mut s = NonlinearSettings::default();
    s.plastic_materials.push(PlasticMaterialDef {
        name: "P1".into(),
        unload_alpha: 3.0,
        ..Default::default()
    });
    let e = s.validate_libraries().unwrap_err();
    assert!(e.contains("P1"), "{e}");
    // Additive serde: pre-0.20b settings JSON (no new fields)
    // loads with the new defaults.
    let old: NonlinearSettings = serde_json::from_str(r#"{"control":0,"my_knm":42.0}"#).unwrap();
    assert_eq!(old.pm_mode, 1);
    assert_eq!(old.pm_reference_fy_mpa, 355.0);
    assert_eq!(old.energy_residual_threshold, 0.01);
    assert_eq!(old.hysteresis.unload_alpha, 0.0);
    assert_eq!(old.fibre.steel_unload_alpha, 0.0);
    // Check mode on the demo: utilization reported, coupled
    // factor stays 1.
    let mut s = m.loads().nonlinear.clone();
    s.pm_mode = 0;
    let out_check = run_nonlinear_settings(&m, &s).unwrap();
    assert!(out_check.hinges.iter().all(|h| h.pm_factor == 1.0));
    assert!(out_check.pm_status.max_utilization > 0.0);
    // Off mode warns by name at the result layer.
    s.pm_mode = 2;
    let out_off = run_nonlinear_settings(&m, &s).unwrap();
    assert!(
        out_off
            .warnings
            .iter()
            .any(|w| w.contains("P-M") && (w.contains("OFF") || w.contains("关闭"))),
        "off warnings: {:?}",
        out_off.warnings
    );
}
