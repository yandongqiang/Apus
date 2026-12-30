use super::*;
use crate::app_state::Project;

fn demo_results() -> (EditModel, ConcreteResults) {
    let mut proj = Project::empty();
    proj.load_model("concrete demo".into(), concrete_demo_frame());
    proj.solve().unwrap();
    let model = proj.model.as_ref().unwrap().clone();
    let res = run(&model, proj.analysis.as_ref().unwrap()).unwrap();
    (model, res)
}

#[test]
fn demo_frame_checks_all_members() {
    let (_m, res) = demo_results();
    // 9 columns + 12 beam halves.
    assert_eq!(res.members.len(), 21, "warnings: {:?}", res.warnings);
    assert_eq!(res.n_skipped, 0);
    for m in &res.members {
        assert!(m.ratio.is_finite() && m.ratio > 0.0, "{m:?}");
        assert!(m.governing.is_some());
    }
    // Strength + serviceability rows present.
    for kind in [
        CheckKind::Shear,
        CheckKind::ShearSection,
        CheckKind::CrackWidth,
        CheckKind::Deflection,
        CheckKind::MinReinforcement,
        CheckKind::EccentricCompression,
    ] {
        assert!(
            res.rows.iter().any(|r| r.kind == kind),
            "missing {kind:?} rows"
        );
    }
    let report = res.report_markdown(&ConcreteDesignData::default());
    assert!(report.contains("GB 50010-2010"));
    assert!(report.contains("not modelled"));
    assert!(report.contains("element-chord"), "deflection note EN");
    assert!(report.contains("单元弦线"), "deflection note ZH");
}

#[test]
fn default_data_is_skipped_and_old_files_load() {
    let data = ConcreteDesignData::default();
    assert!(data.is_default());
    let loads = crate::loads::LoadsData::default();
    let json = serde_json::to_string(&loads).unwrap();
    assert!(
        !json.contains("concrete"),
        "default concrete data saved: {json}"
    );
    // Old file without the field.
    let back: crate::loads::LoadsData = serde_json::from_str("{}").unwrap();
    assert!(back.concrete.is_default());
    // Round-trip with content.
    let mut d = ConcreteDesignData {
        design_mode: true,
        ..Default::default()
    };
    d.members.push(MemberDesignParam {
        member: 3,
        as_bot: 1520.0,
        ..Default::default()
    });
    let s = serde_json::to_string(&d).unwrap();
    let back: ConcreteDesignData = serde_json::from_str(&s).unwrap();
    assert_eq!(back, d);
}

#[test]
fn design_mode_reports_required_reinforcement() {
    let mut model = concrete_demo_frame();
    model
        .edit_loads(|l| {
            l.concrete.design_mode = true;
            for p in &mut l.concrete.members {
                p.design_mode = -1;
            }
        })
        .unwrap();
    let mut proj = Project::empty();
    proj.load_model("concrete demo".into(), model.clone());
    proj.solve().unwrap();
    let res = run(&model, proj.analysis.as_ref().unwrap()).unwrap();
    assert!(res.members.iter().all(|m| m.required.as_bot > 0.0));
    assert!(res.members.iter().any(|m| m.required.av_s > 0.0));
}

/// Quick-wins round: explicit write-back of design-mode required As.
/// Design itself must not modify parameters; the write overwrites
/// hand-entered As/As', skips check-mode and insufficient members,
/// and keeps a side whose required area is 0.
#[test]
fn apply_required_as_writes_design_members_only() {
    let mut model = concrete_demo_frame();
    model
        .edit_loads(|l| {
            l.concrete.design_mode = true;
            for p in &mut l.concrete.members {
                p.design_mode = -1;
                p.as_bot = 111.0;
                p.as_top = 222.0;
            }
        })
        .unwrap();
    let mut proj = Project::empty();
    proj.load_model("concrete demo".into(), model.clone());
    proj.solve().unwrap();
    let mut res = run(&model, proj.analysis.as_ref().unwrap()).unwrap();
    assert!(res.members.iter().all(|m| m.design_mode));
    // Design alone wrote nothing back.
    assert!(
        model
            .loads()
            .concrete
            .members
            .iter()
            .all(|p| p.as_bot == 111.0 && p.as_top == 222.0)
    );
    // One check-mode member, one insufficient, one zero-required side.
    res.members[0].design_mode = false;
    res.members[1].required.insufficient = true;
    res.members[2].required.as_top = 0.0;
    let mut data = model.loads().concrete.clone();
    let out = apply_required_as(&mut data, &res);
    assert_eq!(out.written, res.members.len() - 2);
    assert_eq!(out.skipped_not_design, 1);
    assert_eq!(out.skipped_insufficient, 1);
    for m in &res.members[2..] {
        let p = data.param_for(m.member);
        assert_eq!(p.as_bot, m.required.as_bot, "member {}", m.member);
        if m.required.as_top > 0.0 {
            assert_eq!(p.as_top, m.required.as_top, "member {}", m.member);
        } else {
            assert_eq!(p.as_top, 222.0, "zero-required side keeps hand value");
        }
    }
    // Skipped members keep their hand-entered values.
    for m in &res.members[..2] {
        let p = data.param_for(m.member);
        assert_eq!((p.as_bot, p.as_top), (111.0, 222.0));
    }
}

#[test]
fn validation_and_resolution() {
    let d = ConcreteDesignData {
        rebar: "HRB999".into(),
        ..Default::default()
    };
    assert!(d.validate().is_err());
    let model = concrete_demo_frame();
    let m = &model.members()[0];
    let p = model.loads().concrete.param_for(m.id.0);
    let sec = section_of(&model, m, &p).unwrap();
    assert_eq!(sec.kind, ShapeKind::Rect);
    assert!((sec.b - 400.0).abs() < 1e-9);
    let res = resolve_materials(&model, &model.loads().concrete, m, &p).unwrap();
    assert_eq!(res.concrete, "C40");
    assert_eq!(res.rebar, "HRB400");
    assert!((res.mat.fc - 19.1).abs() < 1e-9);
    let par = member_params(&model.loads().concrete, &p, &sec, 3.6);
    assert!((par.l0x - 4320.0).abs() < 1e-9);
    assert!(par.av_s > 0.5);
}

#[test]
fn rebar_overrides_validate_and_report_echo() {
    let model = concrete_demo_frame();
    let m = &model.members()[0];
    let p = model.loads().concrete.param_for(m.id.0);
    let mut data = model.loads().concrete.clone();
    // Table defaults first (HRB400 fy/fy′ = 360, HPB300 fyv = 270).
    let base = resolve_materials(&model, &data, m, &p).unwrap();
    assert_eq!(base.mat.fy, 360.0);
    data.rebar_fy = 400.0;
    data.rebar_fy_c = 380.0;
    data.stirrup_fyv = 300.0;
    data.rebar_es = 190_000.0;
    let res = resolve_materials(&model, &data, m, &p).unwrap();
    assert_eq!(
        (res.mat.fy, res.mat.fy_c, res.mat.fyv, res.mat.es),
        (400.0, 380.0, 300.0, 190_000.0)
    );
    assert!(data.validate().is_ok());
    data.coeff.gamma0 = 0.0;
    assert!(data.validate().unwrap_err().contains("gamma0"));
    data.coeff.gamma0 = 1.0;
    data.rebar_fy = -1.0;
    assert!(data.validate().unwrap_err().contains("rebar fy"));
    data.rebar_fy = 400.0;
    data.grades.push(GradeOverride {
        material: 3,
        fc: f64::NAN,
        ..Default::default()
    });
    assert!(data.validate().unwrap_err().contains("fc"));
    data.grades.clear();
    // Report echoes overrides + the φ-table exception.
    data.coeff.w_lim = 0.2;
    let report = ConcreteResults::default().report_markdown(&data);
    assert!(report.contains("Table 6.2.15 φ"), "{report}");
    assert!(report.contains("not editable"), "{report}");
    assert!(report.contains("rebar fy = 400"), "{report}");
    assert!(report.contains("w_lim = 0.2"), "{report}");
}

/// 0.21 item 268: capped frame K and the manual-K fallback are
/// named; an uncapped frame K stays quiet.
#[test]
fn frame_k_capped_and_fallback_are_named() {
    let fk = |capped: bool| crate::building_design::FrameKMember {
        member: 1,
        kx: 3.0,
        ky: 1.0,
        psi_x: [0.0, 0.0],
        psi_y: [0.0, 0.0],
        alpha_x: [0.0, 0.0],
        alpha_y: [0.0, 0.0],
        capped_x: capped,
        capped_y: false,
        braced: false,
    };
    let w = frame_k_warnings(Some(fk(true)), 3.0, 1.0);
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("capped") || w[0].contains("封顶"), "{w:?}");
    assert!(frame_k_warnings(Some(fk(false)), 1.0, 1.0).is_empty());
    let w = frame_k_warnings(None, 1.2, 1.5);
    assert_eq!(w.len(), 1);
    assert!(
        w[0].contains("manual K") || w[0].contains("手动 K"),
        "{w:?}"
    );
}

/// 0.21 item 287: Value-section (bounding rectangle) and tapered
/// (i-end only) members are named per member and counted in the
/// report warnings; the plain demo is quiet.
#[test]
fn bounding_rect_and_tapered_members_are_named_and_counted() {
    let (_m, res) = demo_results();
    assert!(
        !res.warnings.iter().any(|w| w.contains("bounding")
            || w.contains("tapered")
            || w.contains("包络")
            || w.contains("变截面")),
        "clean demo warned: {:?}",
        res.warnings
    );
    let mut model = concrete_demo_frame();
    let value_sec = model
        .add_section(
            "value-rect",
            SectionShape::Value(crate::properties::ValueSection {
                area: 0.18,
                iy: 0.0054,
                iz: 0.00135,
                j: 0.001,
                depth: 0.6,
                width: 0.3,
                ..Default::default()
            }),
        )
        .unwrap();
    let rect = SectionShape::User(UserShape::SolidRect { b: 0.3, h: 0.6 });
    let tapered_sec = model
        .add_section(
            "tapered-rect",
            SectionShape::Tapered {
                i: Box::new(rect.clone()),
                j: Box::new(rect),
                y_var: crate::properties::Variation::Linear,
                z_var: crate::properties::Variation::Linear,
            },
        )
        .unwrap();
    let ids: Vec<_> = model.members().iter().take(2).map(|m| m.id).collect();
    model
        .assign_properties(&ids[0..1], None, Some(value_sec))
        .unwrap();
    model
        .assign_properties(&ids[1..2], None, Some(tapered_sec))
        .unwrap();
    let mut proj = Project::empty();
    proj.load_model("rc basis".into(), model.clone());
    proj.solve().unwrap();
    let res = run(&model, proj.analysis.as_ref().unwrap()).unwrap();
    assert!(
        res.warnings
            .iter()
            .any(|w| w.starts_with("1 ") && (w.contains("bounding") || w.contains("包络"))),
        "warnings: {:?}",
        res.warnings
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.starts_with("1 ") && (w.contains("tapered") || w.contains("变截面"))),
        "warnings: {:?}",
        res.warnings
    );
    let report = res.report_markdown(&model.loads().concrete);
    assert!(report.contains("bounding") || report.contains("包络"));
    assert!(report.contains("i-end") || report.contains("i 端"));
}
