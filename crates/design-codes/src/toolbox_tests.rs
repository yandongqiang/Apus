use super::*;

fn close(a: f64, b: f64, rel: f64, what: &str) {
    assert!(
        (a - b).abs() <= rel * b.abs().max(1.0),
        "{what}: got {a}, hand calc {b}"
    );
}

fn row<'a>(r: &'a ToolboxResult, row: ToolboxRow) -> &'a RowSummary {
    r.rows.iter().find(|x| x.row == row).unwrap()
}

#[test]
fn steel_props_from_dims_i_section() {
    // H300×200×8×12 by rectangle decomposition (fillets ignored):
    // A = 2·200·12 + 276·8 = 7008 mm².
    let d = gb50017::PlateDims {
        h: 300.0,
        b: 200.0,
        tw: 8.0,
        tf: 12.0,
    };
    let (a, ix, iy, wx, wy, s) = steel_props_from_dims(gb50017::ShapeKind::I, &d).unwrap();
    close(a, 7008.0, 1e-12, "A");
    // Ix = 8·276³/12 + 2[200·12³/12 + 2400·144²] = 113,606, ... compute:
    let ix_hand = 8.0 * 276f64.powi(3) / 12.0
        + 2.0 * (200.0 * 12f64.powi(3) / 12.0 + 2400.0 * 144f64.powi(2));
    close(ix, ix_hand, 1e-12, "Ix");
    close(wx, ix_hand / 150.0, 1e-12, "Wx");
    let iy_hand = 2.0 * 12.0 * 200f64.powi(3) / 12.0 + 276.0 * 8f64.powi(3) / 12.0;
    close(iy, iy_hand, 1e-12, "Iy");
    close(wy, iy_hand / 100.0, 1e-12, "Wy");
    // S = 2400·144 + 8·138²/2.
    close(s, 2400.0 * 144.0 + 4.0 * 138f64.powi(2), 1e-12, "S");
    // Pipe / circle / rect closed forms.
    let (a, ..) = steel_props_from_dims(
        gb50017::ShapeKind::Pipe,
        &gb50017::PlateDims {
            h: 200.0,
            b: 200.0,
            tw: 10.0,
            tf: 10.0,
        },
    )
    .unwrap();
    close(
        a,
        std::f64::consts::PI / 4.0 * (200f64.powi(2) - 180f64.powi(2)),
        1e-12,
        "pipe A",
    );
    assert!(
        steel_props_from_dims(
            gb50017::ShapeKind::Pipe,
            &gb50017::PlateDims {
                h: 100.0,
                b: 100.0,
                tw: 60.0,
                tf: 60.0
            }
        )
        .is_err()
    );
}

#[test]
fn steel_rows_hand_checked() {
    // Values-mode section, Q235 t≤16: f=215, fv=125, fy=235.
    let mut inp = SteelInput {
        kind: gb50017::ShapeKind::Other,
        dims: gb50017::PlateDims {
            h: 300.0,
            b: 200.0,
            tw: 10.0,
            tf: 12.0,
        },
        a: 10_000.0,
        ix: 150e6,
        iy: 20e6,
        wx: 1.0e6,
        wy: 200_000.0,
        s_na: 600_000.0,
        grade: "Q235".into(),
        thickness: 12.0,
        // λx = 3000/√(150e6/1e4)=3000/122.47=24.49, λy=3000/44.72=67.08.
        l0x: 3000.0,
        l0y: 3000.0,
        l1: 3000.0,
        class_override: 3, // S3 → γx=1.05 (gamma_other), γy=1.05
        n_kn: 1000.0,      // tension: 100 MPa / 215
        mx_knm: 215.0,     // 215e6/(1.05·1e6)=204.76 MPa bending
        my_knm: 0.0,
        v_kn: 312.5,     // τ=312500·600000/(150e6·10)=125 MPa = fv
        defl_den: 500.0, // δ/L=1/500 vs limit 1/400 → 0.8
        ..SteelInput::default()
    };
    let r = check_steel(&inp).unwrap();
    close(
        row(&r, ToolboxRow::AxialTension)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        100.0 / 215.0,
        1e-9,
        "axial tension ratio",
    );
    assert!(row(&r, ToolboxRow::AxialCompression).governing.is_none());
    close(
        row(&r, ToolboxRow::Bending)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        (215e6 / (1.05 * 1e6)) / 215.0,
        1e-9,
        "bending ratio",
    );
    close(
        row(&r, ToolboxRow::Shear).governing.as_ref().unwrap().ratio,
        1.0,
        1e-9,
        "shear ratio",
    );
    // Combined strength §8.1.1: 100 + 204.76 = 304.76 MPa / 215.
    close(
        row(&r, ToolboxRow::Combined)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        (100.0 + 215e6 / (1.05 * 1e6)) / 215.0,
        1e-9,
        "combined ratio",
    );
    // Crack row is honestly not applicable; deflection 0.8.
    assert!(row(&r, ToolboxRow::CrackWidth).governing.is_none());
    close(
        row(&r, ToolboxRow::Deflection)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        0.8,
        1e-9,
        "deflection ratio",
    );

    // Compression + stability: N=−1000 kN, curve b both axes.
    inp.n_kn = -1000.0;
    inp.mx_knm = 0.0;
    inp.v_kn = 0.0;
    inp.curve_x = 1;
    inp.curve_y = 1;
    let r = check_steel(&inp).unwrap();
    let lam_y = 3000.0 / (20e6f64 / 10_000.0).sqrt();
    let phi_y = gb50017::phi(gb50017::BucklingCurve::B, lam_y, 235.0);
    // Axial stability demand = 1e6/(φy·A); ratio vs f=215.  (φy<φx
    // because λy>λx, so weak axis governs; slenderness 67.08/150 is
    // smaller.)
    close(
        row(&r, ToolboxRow::Stability)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        1e6 / (phi_y * 10_000.0) / 215.0,
        1e-9,
        "stability ratio",
    );
    close(
        row(&r, ToolboxRow::AxialCompression)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        100.0 / 215.0,
        1e-9,
        "axial compression strength ratio",
    );
    // Report carries clauses and the partial-coefficient note.
    let md = r.report_markdown();
    assert!(md.contains("7.2.1") && md.contains("verified 2026-12-24"));
    assert_eq!(r.rows.len(), 11);
    // Bad grade / partial properties are errors, never silent.
    inp.grade = "Q999".into();
    assert!(check_steel(&inp).is_err());
    inp.grade = "Q235".into();
    inp.wx = 0.0;
    assert!(check_steel(&inp).is_err());
}

#[test]
fn rc_rows_hand_checked() {
    // C30 fc=14.3 ft=1.43, HRB400 fy=fy'=fyv=360.
    // Rect 300×600, As=1500, As'=500, a_s=40 → h0=560.
    // Flexure: x=(fy·As−fy'·As')/(α1·fc·b)=(360·1000)/(14.3·300)
    //   =83.92 mm (<2a_s'=80? no, 83.92>80, compression steel yields)
    // Mu=α1·fc·b·x·(h0−x/2)+fy'·As'·(h0−a_s')
    //   =360000·(560−41.96)+180000·520 = 186.49+93.60=280.09 kN·m.
    let x = 360.0 * 1000.0 / (14.3 * 300.0);
    let mu = (360_000.0 * (560.0 - x / 2.0) + 180_000.0 * 520.0) / 1e6;
    let mut inp = RcInput {
        m_knm: mu,
        v_kn: 0.0,
        mq_knm: 0.0,
        ..RcInput::default()
    };
    let r = check_rc(&inp).unwrap();
    close(
        row(&r, ToolboxRow::Bending)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        1.0,
        1e-6,
        "RC flexure ratio at Mu",
    );
    // Shear §6.3.4 (flexural member, no axial force):
    // V = αcv·ft·b·h0 + fyv·(Av/s)·h0, αcv=0.7 default coeff.
    let v_cap = (0.7 * 1.43 * 300.0 * 560.0 + 360.0 * 0.5 * 560.0) / 1e3;
    inp.m_knm = 0.0;
    inp.v_kn = v_cap;
    let r = check_rc(&inp).unwrap();
    let shear = r
        .checks
        .iter()
        .find(|c| c.label.starts_with("Shear (inclined"))
        .unwrap();
    close(shear.ratio, 1.0, 1e-6, "RC shear ratio at capacity");
    // Axial tension §6.2.22: cap = fy(As+As') = 360·2000 = 720 kN.
    inp.v_kn = 0.0;
    inp.n_kn = 720.0;
    let r = check_rc(&inp).unwrap();
    close(
        row(&r, ToolboxRow::AxialTension)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        1.0,
        1e-9,
        "RC axial tension ratio",
    );
    // Axial compression §6.2.15: l0/i: i_weak=300/√12=86.60,
    // l0y=3000 → 34.64 → φ interp 28→1.00, 35→0.98:
    // φ=1−0.02·(34.64−28)/7=0.98103.  Cap=0.9φ(fc·A+fy'·As_tot)
    // (As_tot/A=2000/180000<3% so A not reduced).
    inp.n_kn = -1000.0;
    let r = check_rc(&inp).unwrap();
    let lam = 3000.0 / (300.0 / 12f64.sqrt());
    let phi = 1.0 - 0.02 * (lam - 28.0) / 7.0;
    let cap = 0.9 * phi * (14.3 * 180_000.0 + 360.0 * 2000.0) / 1e3;
    close(
        row(&r, ToolboxRow::AxialCompression)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        1000.0 / cap,
        1e-6,
        "RC axial compression φ ratio",
    );
    // Eccentric compression row appears with N+M; crack/deflection
    // need service input.
    inp.m_knm = 100.0;
    let r = check_rc(&inp).unwrap();
    assert!(row(&r, ToolboxRow::Combined).governing.is_some());
    assert!(row(&r, ToolboxRow::CrackWidth).governing.is_none());
    inp.n_kn = 0.0;
    inp.mq_knm = 120.0;
    inp.defl_den = 300.0;
    let r = check_rc(&inp).unwrap();
    let crack = row(&r, ToolboxRow::CrackWidth).governing.as_ref().unwrap();
    assert!(crack.ratio > 0.0 && crack.capacity > 0.0, "crack {crack:?}");
    assert!(row(&r, ToolboxRow::Deflection).governing.is_some());
    // Unknown grades are errors.
    inp.concrete = "C999".into();
    assert!(check_rc(&inp).is_err());
}

#[test]
fn steel_torsion_local_hand_checked() {
    // Box 300×200, tw=8, tf=12: Bredt Am=(200−8)(300−12)=55296 mm²,
    // τ = T/(2·Am·tmin) = 20e6/(2·55296·8) = 22.606 MPa.
    let (tau, _j) = steel_torsion_shear(
        gb50017::ShapeKind::Box,
        &gb50017::PlateDims {
            h: 300.0,
            b: 200.0,
            tw: 8.0,
            tf: 12.0,
        },
        20e6,
        0.0,
        &T2Coefficients::default(),
    )
    .unwrap();
    close(tau, 20e6 / (2.0 * 55296.0 * 8.0), 1e-12, "box Bredt tau");
    // I 300×200×8×12 open section: J = Σl·t³/3
    // = 2·200·12³/3 + 276·8³/3 = 277504 mm⁴, τ = T·tmax/J.
    let (tau_i, j_i) = steel_torsion_shear(
        gb50017::ShapeKind::I,
        &gb50017::PlateDims {
            h: 300.0,
            b: 200.0,
            tw: 8.0,
            tf: 12.0,
        },
        5e6,
        0.0,
        &T2Coefficients::default(),
    )
    .unwrap();
    close(j_i, 277504.0, 1e-12, "I-section J");
    close(tau_i, 5e6 * 12.0 / 277504.0, 1e-12, "I-section tau");
    // Pipe D=200 t=8: J = π/32·(200⁴−184⁴), τ = T·100/J.
    let (tau_p, j_p) = steel_torsion_shear(
        gb50017::ShapeKind::Pipe,
        &gb50017::PlateDims {
            h: 200.0,
            b: 200.0,
            tw: 8.0,
            tf: 8.0,
        },
        10e6,
        0.0,
        &T2Coefficients::default(),
    )
    .unwrap();
    let j_exp = std::f64::consts::PI / 32.0 * (200f64.powi(4) - 184f64.powi(4));
    close(j_p, j_exp, 1e-12, "pipe J");
    close(tau_p, 10e6 * 100.0 / j_exp, 1e-12, "pipe tau");

    // Full steel check: torsion + bending/shear combined row and
    // web local compression.  Default lz is the cube-root
    // Eq. (6.1.4-2) (verified GB 50017 p. 38): If = b*tf^3/12
    // = 200*1728/12 = 28800, IR = 0, tw = 8 ->
    // lz = 3.25*cbrt(28800/8) = 3.25*cbrt(3600); sigma_c =
    // 500e3/(8*lz).
    let inp = SteelInput {
        t_knm: 5.0,
        local_f_kn: 500.0,
        local_a_mm: 100.0,
        ..SteelInput::default()
    };
    let r = check_steel(&inp).unwrap();
    assert_eq!(r.rows.len(), 11);
    let tor = row(&r, ToolboxRow::Torsion).governing.as_ref().unwrap();
    close(tor.demand, tau_i, 1e-9, "steel torsion demand");
    assert!(row(&r, ToolboxRow::Combined).governing.is_some());
    assert!(
        r.checks
            .iter()
            .any(|c| c.label.starts_with("Combined bending-shear-torsion")),
        "combined von Mises check present"
    );
    let loc = r
        .checks
        .iter()
        .find(|c| c.label == "Web local compression")
        .unwrap();
    let lz_cube = 3.25 * (28800.0f64 / 8.0).cbrt();
    close(
        loc.demand,
        500e3 / (8.0 * lz_cube),
        1e-12,
        "web local sigma_c cube-root lz",
    );
    // Simplified Eq. (6.1.4-3): lz = a+5*hy+2*hR = 100+5*12 = 160,
    // sigma_c = 500e3/(8*160) = 390.625 MPa.
    let inp_s = SteelInput {
        local_lz_cube: false,
        ..inp.clone()
    };
    let r_s = check_steel(&inp_s).unwrap();
    let loc_s = r_s
        .checks
        .iter()
        .find(|c| c.label == "Web local compression")
        .unwrap();
    close(
        loc_s.demand,
        390.625,
        1e-12,
        "web local sigma_c simplified lz",
    );
    // Converted stress beta1: sagging Mx puts the top web edge in
    // compression, same sign as sigma_c -> beta1 = 1.1 (default
    // input N = -500 kN compression, Mx = 100 kN*m sagging).
    let conv = r
        .checks
        .iter()
        .find(|c| c.label.starts_with("Converted stress"))
        .unwrap();
    let beta1 = conv.detail.iter().find(|(k, _)| *k == "beta1").unwrap().1;
    close(beta1, 1.1, 1e-12, "converted stress beta1 same sign");
    assert!(
        r.checks
            .iter()
            .any(|c| c.label.starts_with("Converted stress")),
        "converted stress present"
    );
    // Punching does not apply to steel.
    assert!(row(&r, ToolboxRow::Punching).governing.is_none());
}

#[test]
fn rc_torsion_punching_local_hand_checked() {
    // Bending–shear–torsion: M=200, V=150, T=20 on 300×600 C30.
    let mut inp = RcInput {
        t_knm: 20.0,
        ..RcInput::default()
    };
    let r = check_rc(&inp).unwrap();
    assert_eq!(r.rows.len(), 11);
    assert!(row(&r, ToolboxRow::Torsion).governing.is_some());
    assert!(row(&r, ToolboxRow::Combined).governing.is_some());
    assert!(
        r.checks
            .iter()
            .any(|c| c.label.starts_with("Shear-torsion interaction")),
        "beta-t allocation check present"
    );
    // Punching: interior 400x400, h=250, h0=210, um=2440,
    // beta-s = 1 clamped to 2 (section 6.5.1) so eta1 = 1.0
    // governs over eta2 = 1.36066; ft=1.43:
    // cap = 0.7*1.43*1.0*2440*210 N.
    let eta = 1.0;
    let cap_kn = 0.7 * 1.43 * eta * 2440.0 * 210.0 / 1e3;
    inp.t_knm = 0.0;
    inp.punch_fl_kn = cap_kn;
    let r = check_rc(&inp).unwrap();
    close(
        row(&r, ToolboxRow::Punching)
            .governing
            .as_ref()
            .unwrap()
            .ratio,
        1.0,
        1e-9,
        "punching ratio at capacity",
    );
    // With Asv=1000 mm2, fyv=360: cap = min(1.2*base,
    // 0.5*base+0.8*360*1000) where base=1.43*eta*2440*210
    // (section 6.5.3, no beta-h).
    inp.punch_asv = 1000.0;
    let r = check_rc(&inp).unwrap();
    let base = 1.43 * eta * 2440.0 * 210.0;
    let cap2 = (0.5 * base + 0.8 * 360.0 * 1000.0).min(1.2 * base);
    close(
        row(&r, ToolboxRow::Punching)
            .governing
            .as_ref()
            .unwrap()
            .capacity,
        cap2,
        1e-9,
        "punching capacity with stirrups",
    );
    // Local bearing: Al=90000, Ab=360000 → βl=2, βc=1 (C30),
    // fc=14.3: cap=0.9·2·14.3·90000=2316.6 kN,
    // section limit=1.35·2·14.3·90000=3474.9 kN.
    inp.punch_fl_kn = 0.0;
    inp.local_fl_kn = 2316.6;
    let r = check_rc(&inp).unwrap();
    let loc = r
        .checks
        .iter()
        .find(|c| c.label == "Local bearing")
        .unwrap();
    close(loc.ratio, 1.0, 1e-9, "local bearing ratio at capacity");
    let sec_lim = r
        .checks
        .iter()
        .find(|c| c.label == "Local bearing section limit")
        .unwrap();
    close(sec_lim.capacity, 3474.9e3, 1e-9, "local section limit");
    // Indirect reinforcement ρv=1%, Acor=180000 → βcor=√2:
    // cap=0.9·(28.6+2·0.01·√2·360)·90000.
    inp.local_rho_v = 0.01;
    inp.local_acor = 180000.0;
    let r = check_rc(&inp).unwrap();
    let loc = r
        .checks
        .iter()
        .find(|c| c.label == "Local bearing")
        .unwrap();
    close(
        loc.capacity,
        0.9 * (28.6 + 2.0 * 0.01 * 2f64.sqrt() * 360.0) * 90000.0,
        1e-9,
        "local bearing with indirect reinforcement",
    );
    // Indirect alpha interpolation (section 6.2.16, partial):
    // C80 alpha = 0.85, beta-c = 0.8, fc(C80) = 35.9.
    inp.concrete = "C80".into();
    let r = check_rc(&inp).unwrap();
    let loc = r
        .checks
        .iter()
        .find(|c| c.label == "Local bearing")
        .unwrap();
    close(
        loc.capacity,
        0.9 * (0.8 * 2.0 * 35.9 + 2.0 * 0.85 * 0.01 * 2f64.sqrt() * 360.0) * 90000.0,
        1e-9,
        "local bearing C80 alpha/beta-c",
    );
    // T2 coefficient provenance covers every field once.
    let prov = T2Coefficients::provenance();
    assert_eq!(prov.len(), T2Coefficients::default().fields_mut().len());
}
