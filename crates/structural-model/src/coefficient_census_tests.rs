//! 0.20a coefficient census (structural-model side): the GUI-editable
//! mirror set vs the design-codes registry set difference is empty,
//! changed coefficients are marked in every design report, and
//! illegal coefficient values are refused by name at validate/run.

use std::collections::BTreeSet;

fn keys(fields: Vec<(&'static str, &mut f64)>) -> BTreeSet<&'static str> {
    fields.into_iter().map(|(k, _)| k).collect()
}

fn prov_keys(rows: Vec<design_codes::time_dependent::ParamInfo>) -> BTreeSet<&'static str> {
    rows.into_iter().map(|r| r.key).collect()
}

#[test]
fn coefficient_mirror_census_difference_empty() {
    use design_codes::*;
    // (mirror fields, registry provenance) — difference must be empty.
    let mut steel = crate::steel_design::SteelDesignData::default();
    assert_eq!(
        keys(steel.coeff.fields_mut()),
        prov_keys(gb50017::Coefficients::provenance()),
        "steel mirror vs gb50017 registry"
    );
    let mut concrete = crate::concrete_design::ConcreteDesignData::default();
    assert_eq!(
        keys(concrete.coeff.fields_mut()),
        prov_keys(gb50010::Coefficients::provenance())
    );
    let mut intl = crate::steel_intl_design::SteelIntlData::default();
    assert_eq!(
        keys(intl.aisc_coeff.fields_mut()),
        prov_keys(aisc360::Coefficients::provenance())
    );
    assert_eq!(
        keys(intl.ec3_coeff.fields_mut()),
        prov_keys(en1993::Coefficients::provenance())
    );
    let mut timber = crate::timber_design::TimberData::default();
    assert_eq!(
        keys(timber.gb_coeff.fields_mut()),
        prov_keys(timber::GbCoefficients::provenance())
    );
    assert_eq!(
        keys(timber.ec5_coeff.fields_mut()),
        prov_keys(timber::Ec5Coefficients::provenance())
    );
    let mut seismic = crate::seismic_design::SeismicData::default();
    assert_eq!(
        keys(seismic.coeff.fields_mut()),
        prov_keys(gb50011::Coefficients::provenance())
    );
    let mut composite = crate::composite_design::CompositeData::default();
    assert_eq!(
        keys(composite.coeff.fields_mut()),
        prov_keys(composite::CompositeCoefficients::provenance())
    );
    let mut building = crate::building_design::BuildingDesignData::default();
    assert_eq!(
        keys(building.coeff_src.fields_mut()),
        prov_keys(src_design::Coefficients::provenance())
    );
    assert_eq!(
        keys(building.coeff_plate.fields_mut()),
        prov_keys(plate_rc::Coefficients::provenance())
    );
    assert_eq!(
        keys(building.coeff_frame.fields_mut()),
        prov_keys(frame_length::Coefficients::provenance())
    );
    let mut bridge = crate::bridge_design::BridgeDesignData::default();
    assert_eq!(
        keys(bridge.coeff.fields_mut()),
        prov_keys(bridge_design::Coefficients::provenance())
    );
    let mut conn = crate::connection_design::ConnectionData::default();
    assert_eq!(
        keys(conn.gb_coeff.fields_mut()),
        prov_keys(connections::GbConnCoefficients::provenance())
    );
    assert_eq!(
        keys(conn.aisc_coeff.fields_mut()),
        prov_keys(connections::AiscConnCoefficients::provenance())
    );
    let mut psc = crate::psc_design::PscDesignData::default();
    assert_eq!(
        keys(psc.coeffs.fields_mut()),
        prov_keys(psc_design::DesignCoefficients::provenance())
    );
    assert_eq!(
        keys(psc.d60.fields_mut()),
        prov_keys(crate::psc_design::D60Factors::provenance()),
        "D60 combination factors (structural-model set)"
    );
    let mut iso = crate::isolation::IsolationData::default();
    assert_eq!(
        keys(iso.coeff.fields_mut()),
        prov_keys(isolation::Coefficients::provenance())
    );
    // Toolbox T2 (edited in the toolbox dialogs, not persisted in a
    // design data block).
    let mut t2 = toolbox::T2Coefficients::default();
    assert_eq!(
        keys(t2.fields_mut()),
        prov_keys(toolbox::T2Coefficients::provenance())
    );
    // JTG D60 moving-load settings vs the new provenance table.
    let d60 = crate::moving::JtgD60Settings::default();
    let d60_keys: BTreeSet<&str> = d60
        .coefficient_values()
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(d60_keys, prov_keys(jtg_d60::Params::provenance()));
    // Prestress / time-dependent mirrors.
    let mut coeff_set = crate::prestress_data::CoeffSet::default();
    assert_eq!(
        keys(coeff_set.fields_mut()),
        prov_keys(time_dependent::CreepShrinkageCoefficients::provenance())
    );
    let mut loss6 = crate::prestress_data::Loss6Set::default();
    assert_eq!(
        keys(loss6.fields_mut()),
        prov_keys(prestress::CreepShrinkageLossParams::provenance())
    );
    // RelaxSet covers the scalar relaxation coefficients; the
    // time_ratio[5] cells are edited as an array in the tendon
    // property dialog (keys time_ratio_2d…40d).
    let mut relax = crate::prestress_data::RelaxSet::default();
    let mut relax_keys = keys(relax.fields_mut());
    for d in [2, 10, 20, 30, 40] {
        relax_keys.insert(match d {
            2 => "time_ratio_2d",
            10 => "time_ratio_10d",
            20 => "time_ratio_20d",
            30 => "time_ratio_30d",
            _ => "time_ratio_40d",
        });
    }
    assert_eq!(
        relax_keys,
        prov_keys(prestress::RelaxationParams::provenance())
    );
}

#[test]
fn changed_coefficient_marked_in_reports_default_unmarked() {
    // Steel (GB 50017).
    let mut data = crate::steel_design::SteelDesignData::default();
    let md = crate::steel_design::SteelResults::default().report_markdown(&data);
    assert!(!md.contains("User-modified"), "default unmarked: {md}");
    data.coeff.gamma_x_i = 1.20;
    let md = crate::steel_design::SteelResults::default().report_markdown(&data);
    assert!(
        md.contains("User-modified") && md.contains("gamma_x_i"),
        "{md}"
    );
    assert!(
        md.contains("1.2") && md.contains("1.05"),
        "value+default: {md}"
    );

    // Concrete (GB 50010).
    let mut data = crate::concrete_design::ConcreteDesignData::default();
    assert!(
        !crate::concrete_design::ConcreteResults::default()
            .report_markdown(&data)
            .contains("User-modified")
    );
    data.coeff.gamma0 = 0.9;
    let md = crate::concrete_design::ConcreteResults::default().report_markdown(&data);
    assert!(
        md.contains("User-modified") && md.contains("gamma0"),
        "{md}"
    );

    // Seismic (GB 50011, incl. the 0.20a Tg table).
    let mut data = crate::seismic_design::SeismicData::default();
    data.coeff.tg_ii_g1 = 0.99;
    let md = crate::seismic_design::SeismicResults::default().report_markdown(&data);
    assert!(
        md.contains("User-modified") && md.contains("tg_ii_g1"),
        "{md}"
    );

    // Timber EC5 kmod table (0.20a).
    let mut data = crate::timber_design::TimberData::default();
    data.ec5_coeff.kmod_sc12_medium = 0.5;
    let md = crate::timber_design::TimberResults::default().report_markdown(&data);
    assert!(
        md.contains("User-modified") && md.contains("kmod_sc12_medium"),
        "{md}"
    );

    // Bridge bearing threshold (0.20a) + composite + building +
    // connections + PSC + isolation + steel-intl: marking present
    // when edited, absent at defaults.
    let mut data = crate::bridge_design::BridgeDesignData::default();
    assert!(
        !crate::bridge_design::BridgeResults::default()
            .report_markdown(&data)
            .contains("User-modified")
    );
    data.coeff.bearing_rubber_max_kn = 3000.0;
    assert!(
        crate::bridge_design::BridgeResults::default()
            .report_markdown(&data)
            .contains("bearing_rubber_max_kn")
    );

    let mut data = crate::composite_design::CompositeData::default();
    data.coeff.creep_phi = 3.0;
    assert!(
        crate::composite_design::CompositeResults::default()
            .report_markdown(&data)
            .contains("creep_phi")
    );

    let mut data = crate::building_design::BuildingDesignData::default();
    data.coeff_src.gamma0 = 0.9;
    assert!(
        crate::building_design::BuildingResults::default()
            .report_markdown(&data)
            .contains("gamma0")
    );

    let mut data = crate::connection_design::ConnectionData::default();
    data.gb_coeff.beta_f = 1.3;
    assert!(
        crate::connection_design::ConnResults::default()
            .report_markdown(&data)
            .contains("beta_f")
    );

    let mut data = crate::psc_design::PscDesignData::default();
    data.d60.gamma_q1 = 1.5;
    assert!(
        crate::psc_design::PscResults::default()
            .report_markdown(&data)
            .contains("gamma_q1")
    );

    let mut data = crate::isolation::IsolationData::default();
    data.coeff.zeta_device_cap = 0.4;
    assert!(
        crate::isolation::IsolationOutcome {
            iso: design_codes::isolation::IsolationResults {
                k_total: 0.0,
                period_iso_s: 0.0,
                zeta_total: 0.0,
                alpha_iso: 0.0,
                alpha_fixed: 0.0,
                beta: 0.0,
                disp_demand_m: 0.0,
                rows: Vec::new(),
            },
            performance: Vec::new(),
            bridge: Vec::new(),
        }
        .report_markdown(&data)
        .contains("zeta_device_cap")
    );

    let mut data = crate::steel_intl_design::SteelIntlData::default();
    data.aisc_coeff.phi_b = 0.85;
    assert!(
        crate::steel_intl_design::IntlResults::default()
            .report_markdown(&data)
            .contains("phi_b")
    );
}

#[test]
fn illegal_coefficient_values_refused_by_name() {
    // Previously only steel/concrete validated coefficients; every
    // design kind now refuses non-finite / out-of-range by name.
    let mut data = crate::bridge_design::BridgeDesignData::default();
    data.coeff.fatigue_gamma = f64::NAN;
    let e = data.validate().unwrap_err();
    assert!(e.contains("fatigue_gamma"), "{e}");

    let mut data = crate::seismic_design::SeismicData::default();
    data.coeff.tg_ii_g1 = -0.35;
    assert!(data.validate().unwrap_err().contains("tg_ii_g1"));

    let mut data = crate::timber_design::TimberData::default();
    data.ec5_coeff.kmod_sc3_long = 0.0;
    assert!(data.validate().unwrap_err().contains("kmod_sc3_long"));
    // Allow-zero switch remains legal.
    let mut data = crate::timber_design::TimberData::default();
    data.gb_coeff.phi_form = 0.0;
    assert!(data.validate().is_ok());

    let mut data = crate::psc_design::PscDesignData::default();
    data.d60.psi_f = f64::INFINITY;
    assert!(data.validate().unwrap_err().contains("psi_f"));

    let mut data = crate::isolation::IsolationData::default();
    data.coeff.zeta_device_cap = -0.5;
    assert!(data.validate().unwrap_err().contains("zeta_device_cap"));

    let mut data = crate::connection_design::ConnectionData::default();
    data.aisc_coeff.phi = 0.0;
    assert!(data.validate().is_err());

    let mut data = crate::composite_design::CompositeData::default();
    data.coeff.stud_steel_coeff = -0.7;
    assert!(data.validate().unwrap_err().contains("stud_steel_coeff"));

    let mut data = crate::building_design::BuildingDesignData::default();
    data.coeff_plate.punching_k = f64::NAN;
    assert!(data.validate().is_err());

    let mut data = crate::steel_intl_design::SteelIntlData::default();
    data.ec3_coeff.gamma_m0 = 0.0;
    assert!(data.validate().unwrap_err().contains("gamma_m0"));
}
