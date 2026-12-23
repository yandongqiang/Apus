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
    // Report carries clauses and the T2 placeholder note.
    let md = r.report_markdown();
    assert!(md.contains("7.2.1") && md.contains("not implemented yet (T2"));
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
