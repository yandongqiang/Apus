//! Structural toolbox, first batch (T1, yan 2026-12-23): standalone
//! section checks independent of any model — axial tension /
//! compression, bending, shear, combined axial + bending, stability,
//! crack width and deflection — for steel (GB 50017-2017) and RC
//! (GB 50010-2010, 2015 ed.) members.
//!
//! This module is only the input/report surface: every formula is the
//! existing [`crate::gb50017::check_member`] /
//! [`crate::gb50010::check_member`], so the toolbox can never drift
//! from the design modules.  Units are the code units **mm / N / MPa**
//! for section and material values; actions are entered in kN and
//! kN·m (stated in the UI and in every report — the model itself is
//! SI, the toolbox is not).
//!
//! Torsion, punching shear and local bearing stay placeholder rows
//! (T2): no input for them exists here, so nothing can be mistaken
//! for a check.  Crack width / deflection coefficients keep the
//! partial labelling of the GB 50010 module; steel has no crack
//! check and the row says so instead of inventing one.

use crate::gb50010;
use crate::gb50017;
use crate::time_dependent::VerificationStatus;

/// The eight first-batch toolbox rows, in dialog order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolboxRow {
    AxialTension,
    AxialCompression,
    Bending,
    Shear,
    Combined,
    Stability,
    CrackWidth,
    Deflection,
}

impl ToolboxRow {
    pub const ALL: [ToolboxRow; 8] = [
        ToolboxRow::AxialTension,
        ToolboxRow::AxialCompression,
        ToolboxRow::Bending,
        ToolboxRow::Shear,
        ToolboxRow::Combined,
        ToolboxRow::Stability,
        ToolboxRow::CrackWidth,
        ToolboxRow::Deflection,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ToolboxRow::AxialTension => "Axial tension",
            ToolboxRow::AxialCompression => "Axial compression",
            ToolboxRow::Bending => "Bending",
            ToolboxRow::Shear => "Shear",
            ToolboxRow::Combined => "Combined axial force and bending",
            ToolboxRow::Stability => "Stability",
            ToolboxRow::CrackWidth => "Crack width",
            ToolboxRow::Deflection => "Deflection",
        }
    }
}

/// One line of the full check table (a `check_member` outcome,
/// flattened for the report).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolboxCheck {
    pub label: &'static str,
    pub clause: &'static str,
    /// Demand / capacity (≤ 1 passes).
    pub ratio: f64,
    pub demand: f64,
    pub capacity: f64,
    pub detail: Vec<(&'static str, f64)>,
}

impl ToolboxCheck {
    pub fn ok(&self) -> bool {
        self.ratio <= 1.0
    }
}

/// Summary of one toolbox row: the governing check of the row, or
/// `None` with a note when the row does not apply / has no input
/// (never a fabricated ratio).
#[derive(Debug, Clone, PartialEq)]
pub struct RowSummary {
    pub row: ToolboxRow,
    pub governing: Option<ToolboxCheck>,
    /// Why the row is empty, or a partial-labelling note.
    pub note: &'static str,
}

/// Result of one toolbox calculation.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolboxResult {
    /// "GB 50017-2017 steel" / "GB 50010-2010 RC".
    pub system: &'static str,
    /// One-line input echo for the report (section / material).
    pub input_echo: String,
    pub rows: Vec<RowSummary>,
    /// Every check `check_member` produced, in its report order.
    pub checks: Vec<ToolboxCheck>,
    pub warnings: Vec<String>,
    /// Verification status of the material values used.
    pub material_status: VerificationStatus,
}

impl ToolboxResult {
    pub fn governing(&self) -> Option<&ToolboxCheck> {
        self.checks
            .iter()
            .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
    }

    /// Clause-referenced Markdown report (copyable from the dialog;
    /// also the AI `toolbox_check` answer body).
    pub fn report_markdown(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("# Structural toolbox check — {}\n\n", self.system));
        s.push_str(&format!("{}\n\n", self.input_echo));
        s.push_str("Units: section mm, actions kN / kN·m, stresses MPa. ");
        s.push_str("Ratio = demand / capacity, ≤ 1 passes.\n\n");
        s.push_str("| Check | Clause | Ratio | Demand | Capacity | Result |\n");
        s.push_str("|---|---|---:|---:|---:|---|\n");
        for r in &self.rows {
            match &r.governing {
                Some(c) => s.push_str(&format!(
                    "| {} — {} | {} | {:.3} | {:.4} | {:.4} | {} |\n",
                    r.row.label(),
                    c.label,
                    c.clause,
                    c.ratio,
                    c.demand,
                    c.capacity,
                    if c.ok() { "OK" } else { "NG" }
                )),
                None => s.push_str(&format!(
                    "| {} | — | — | — | — | {} |\n",
                    r.row.label(),
                    r.note
                )),
            }
            if !r.note.is_empty() && r.governing.is_some() {
                s.push_str(&format!("| note: {} | | | | | |\n", r.note));
            }
        }
        s.push_str("\n## All checks\n\n");
        s.push_str("| Check | Clause | Ratio | Demand | Capacity | Detail |\n");
        s.push_str("|---|---|---:|---:|---:|---|\n");
        for c in &self.checks {
            let detail = c
                .detail
                .iter()
                .map(|(k, v)| format!("{k}={v:.4}"))
                .collect::<Vec<_>>()
                .join(", ");
            s.push_str(&format!(
                "| {} | {} | {:.3} | {:.4} | {:.4} | {} |\n",
                c.label, c.clause, c.ratio, c.demand, c.capacity, detail
            ));
        }
        if !self.warnings.is_empty() {
            s.push_str("\n## Warnings\n\n");
            for w in &self.warnings {
                s.push_str(&format!("- {w}\n"));
            }
        }
        s.push_str(
            "\nTorsion / punching shear / local bearing are not implemented yet (T2 placeholder). \
             Partial-labelled coefficients keep the design modules' labelling and are GUI-editable.\n",
        );
        s
    }
}

fn finite(name: &str, v: f64) -> Result<(), String> {
    if v.is_finite() {
        Ok(())
    } else {
        Err(format!("{name} must be finite"))
    }
}

fn positive(name: &str, v: f64) -> Result<(), String> {
    finite(name, v)?;
    if v <= 0.0 {
        return Err(format!("{name} must be positive, got {v}"));
    }
    Ok(())
}

fn rows_from(map: &dyn Fn(ToolboxRow) -> (Option<ToolboxCheck>, &'static str)) -> Vec<RowSummary> {
    ToolboxRow::ALL
        .iter()
        .map(|&row| {
            let (governing, note) = map(row);
            RowSummary {
                row,
                governing,
                note,
            }
        })
        .collect()
}

fn governing_of<'a>(checks: &'a [ToolboxCheck], labels: &[&str]) -> Option<ToolboxCheck> {
    checks
        .iter()
        .filter(|c| labels.contains(&c.label))
        .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
        .cloned()
}

// ── Steel (GB 50017) ─────────────────────────────────────────────────────

/// Analytic section properties from plate dimensions (mm):
/// `(A, Ix, Iy, Wx, Wy, S)` with GB axes (x strong).  Rectangle
/// decomposition, fillets ignored (rolled library sections should
/// pass their tabulated values instead — the GUI does that).
pub fn steel_props_from_dims(
    kind: gb50017::ShapeKind,
    d: &gb50017::PlateDims,
) -> Result<(f64, f64, f64, f64, f64, f64), String> {
    use gb50017::ShapeKind as K;
    use std::f64::consts::PI;
    let (h, b, tw, tf) = (d.h, d.b, d.tw, d.tf);
    match kind {
        K::Pipe => {
            positive("pipe diameter d", h)?;
            positive("pipe wall t", tw)?;
            let di = h - 2.0 * tw;
            if di <= 0.0 {
                return Err("pipe wall too thick: 2t must be < d".into());
            }
            let a = PI / 4.0 * (h * h - di * di);
            let i = PI / 64.0 * (h.powi(4) - di.powi(4));
            Ok((
                a,
                i,
                i,
                2.0 * i / h,
                2.0 * i / h,
                (h.powi(3) - di.powi(3)) / 12.0,
            ))
        }
        K::SolidCircle => {
            positive("diameter d", h)?;
            let a = PI * h * h / 4.0;
            let i = PI * h.powi(4) / 64.0;
            Ok((
                a,
                i,
                i,
                PI * h.powi(3) / 32.0,
                PI * h.powi(3) / 32.0,
                h.powi(3) / 12.0,
            ))
        }
        K::SolidRect => {
            positive("width b", b)?;
            positive("height h", h)?;
            Ok((
                b * h,
                b * h.powi(3) / 12.0,
                h * b.powi(3) / 12.0,
                b * h * h / 6.0,
                h * b * b / 6.0,
                b * h * h / 8.0,
            ))
        }
        K::Other => Err("hand properties (A, Ix, Iy, Wx, Wy) are required for this shape".into()),
        _ => {
            positive("height h", h)?;
            positive("width b", b)?;
            positive("web thickness tw", tw)?;
            positive("flange thickness tf", tf)?;
            // Rectangles (width, height, centre x, centre y), y up.
            let rects: Vec<(f64, f64, f64, f64)> = match kind {
                K::I => vec![
                    (b, tf, 0.0, (h - tf) / 2.0),
                    (b, tf, 0.0, -(h - tf) / 2.0),
                    (tw, h - 2.0 * tf, 0.0, 0.0),
                ],
                K::Box => vec![
                    (b, tf, 0.0, (h - tf) / 2.0),
                    (b, tf, 0.0, -(h - tf) / 2.0),
                    (tw, h - 2.0 * tf, (b - tw) / 2.0, 0.0),
                    (tw, h - 2.0 * tf, -(b - tw) / 2.0, 0.0),
                ],
                K::Channel => vec![
                    (tw, h, tw / 2.0, 0.0),
                    (b - tw, tf, tw + (b - tw) / 2.0, (h - tf) / 2.0),
                    (b - tw, tf, tw + (b - tw) / 2.0, -(h - tf) / 2.0),
                ],
                K::Tee => vec![
                    (b, tf, 0.0, h / 2.0 - tf / 2.0),
                    (tw, h - tf, 0.0, -tf / 2.0),
                ],
                K::Angle => vec![
                    (tw, h, tw / 2.0, 0.0),
                    (b - tw, tf, tw + (b - tw) / 2.0, -(h - tf) / 2.0),
                ],
                _ => unreachable!(),
            };
            if rects.iter().any(|r| r.0 <= 0.0 || r.1 <= 0.0) {
                return Err("plate dimensions leave a non-positive plate".into());
            }
            let a: f64 = rects.iter().map(|r| r.0 * r.1).sum();
            let cx: f64 = rects.iter().map(|r| r.0 * r.1 * r.2).sum::<f64>() / a;
            let cy: f64 = rects.iter().map(|r| r.0 * r.1 * r.3).sum::<f64>() / a;
            let ix: f64 = rects
                .iter()
                .map(|r| r.0 * r.1.powi(3) / 12.0 + r.0 * r.1 * (r.3 - cy).powi(2))
                .sum();
            let iy: f64 = rects
                .iter()
                .map(|r| r.1 * r.0.powi(3) / 12.0 + r.0 * r.1 * (r.2 - cx).powi(2))
                .sum();
            let ymax = rects
                .iter()
                .map(|r| {
                    (r.3 + r.1 / 2.0 - cy)
                        .abs()
                        .max((r.3 - r.1 / 2.0 - cy).abs())
                })
                .fold(0.0, f64::max);
            let xmax = rects
                .iter()
                .map(|r| {
                    (r.2 + r.0 / 2.0 - cx)
                        .abs()
                        .max((r.2 - r.0 / 2.0 - cx).abs())
                })
                .fold(0.0, f64::max);
            // First moment of the area above the neutral axis.
            let s: f64 = rects
                .iter()
                .map(|r| {
                    let top = r.3 + r.1 / 2.0;
                    let bot = (r.3 - r.1 / 2.0).max(cy);
                    if top <= bot {
                        0.0
                    } else {
                        r.0 * (top - bot) * ((top + bot) / 2.0 - cy)
                    }
                })
                .sum();
            Ok((a, ix, iy, ix / ymax, iy / xmax, s))
        }
    }
}

/// Steel toolbox input (mm / kN / kN·m / MPa).  Zero means "derive /
/// code default" where documented.
#[derive(Debug, Clone, PartialEq)]
pub struct SteelInput {
    pub kind: gb50017::ShapeKind,
    pub dims: gb50017::PlateDims,
    /// Section properties; all zero = analytic from `dims`.
    pub a: f64,
    pub ix: f64,
    pub iy: f64,
    pub wx: f64,
    pub wy: f64,
    /// First moment S; 0 = analytic / approximation in check.
    pub s_na: f64,
    /// Net area; 0 = gross area (no holes).
    pub a_net: f64,
    pub grade: String,
    /// Governing plate thickness (mm); 0 = thickest plate of `dims`.
    pub thickness: f64,
    /// Design-value overrides (MPa); 0 = Table 4.4.1.
    pub f: f64,
    pub fv: f64,
    pub fy: f64,
    pub l0x: f64,
    pub l0y: f64,
    pub l1: f64,
    /// Buckling curves: −1 auto (Table 7.2.1 rules), 0–3 = a–d.
    pub curve_x: i8,
    pub curve_y: i8,
    pub rolled: bool,
    pub flame_cut: bool,
    /// Equivalent-moment / βb factors; 0 = coefficient default.
    pub beta_mx: f64,
    pub beta_tx: f64,
    pub beta_my: f64,
    pub beta_ty: f64,
    pub beta_b: f64,
    /// Section class override: 0 auto, 1–5 = S1–S5.
    pub class_override: u8,
    pub flange_restrained: bool,
    /// 0 main member, 1 other / support (slenderness limit).
    pub member_type: u8,
    /// Actions: N tension +, moments / shear magnitudes used.
    pub n_kn: f64,
    pub mx_knm: f64,
    pub my_knm: f64,
    pub v_kn: f64,
    /// Actual deflection ratio denominator: δ/L = 1/`defl_den`;
    /// 0 = no deflection check.
    pub defl_den: f64,
    pub coeff: gb50017::Coefficients,
}

impl Default for SteelInput {
    fn default() -> Self {
        Self {
            kind: gb50017::ShapeKind::I,
            dims: gb50017::PlateDims {
                h: 300.0,
                b: 200.0,
                tw: 8.0,
                tf: 12.0,
            },
            a: 0.0,
            ix: 0.0,
            iy: 0.0,
            wx: 0.0,
            wy: 0.0,
            s_na: 0.0,
            a_net: 0.0,
            grade: "Q355".into(),
            thickness: 0.0,
            f: 0.0,
            fv: 0.0,
            fy: 0.0,
            l0x: 3000.0,
            l0y: 3000.0,
            l1: 3000.0,
            curve_x: -1,
            curve_y: -1,
            rolled: false,
            flame_cut: false,
            beta_mx: 0.0,
            beta_tx: 0.0,
            beta_my: 0.0,
            beta_ty: 0.0,
            beta_b: 0.0,
            class_override: 0,
            flange_restrained: false,
            member_type: 0,
            n_kn: -500.0,
            mx_knm: 100.0,
            my_knm: 0.0,
            v_kn: 150.0,
            defl_den: 0.0,
            coeff: gb50017::Coefficients::default(),
        }
    }
}

pub fn check_steel(input: &SteelInput) -> Result<ToolboxResult, String> {
    let grade = gb50017::grade(&input.grade)
        .ok_or_else(|| format!("unknown steel grade {:?}", input.grade))?;
    let (a, ix, iy, wx, wy, s_auto) = if input.a > 0.0
        && input.ix > 0.0
        && input.iy > 0.0
        && input.wx > 0.0
        && input.wy > 0.0
    {
        (input.a, input.ix, input.iy, input.wx, input.wy, 0.0)
    } else if input.a == 0.0 && input.ix == 0.0 && input.iy == 0.0 {
        steel_props_from_dims(input.kind, &input.dims)?
    } else {
        return Err("section properties A/Ix/Iy/Wx/Wy must be all given or all zero (analytic from dimensions)".into());
    };
    positive("area A", a)?;
    positive("Ix", ix)?;
    positive("Iy", iy)?;
    positive("Wx", wx)?;
    positive("Wy", wy)?;
    positive("effective length l0x", input.l0x)?;
    positive("effective length l0y", input.l0y)?;
    positive("lateral support spacing l1", input.l1)?;
    for (n, v) in [
        ("N", input.n_kn),
        ("Mx", input.mx_knm),
        ("My", input.my_knm),
        ("V", input.v_kn),
    ] {
        finite(n, v)?;
    }
    let t = if input.thickness > 0.0 {
        input.thickness
    } else {
        input.dims.t_max()
    };
    let band = grade.band(t);
    let f = if input.f > 0.0 { input.f } else { band.f };
    let fv = if input.fv > 0.0 { input.fv } else { band.fv };
    let fy = if input.fy > 0.0 { input.fy } else { band.fy };
    let (auto_x, auto_y) = gb50017::default_curves(
        input.kind,
        input.rolled,
        input.flame_cut,
        if input.dims.h > 0.0 {
            input.dims.b / input.dims.h
        } else {
            0.0
        },
        t,
        grade.name,
    );
    let curve = |v: i8, auto: gb50017::BucklingCurve| -> Result<gb50017::BucklingCurve, String> {
        if v < 0 {
            Ok(auto)
        } else {
            gb50017::BucklingCurve::from_u8(v as u8)
                .ok_or_else(|| "buckling curve must be auto or a/b/c/d".to_string())
        }
    };
    let beta_m = if input.beta_mx > 0.0 {
        input.beta_mx
    } else {
        input.coeff.beta_m_default
    };
    let par = gb50017::MemberParams {
        l0x: input.l0x,
        l0y: input.l0y,
        l1: input.l1,
        curve_x: curve(input.curve_x, auto_x)?,
        curve_y: curve(input.curve_y, auto_y)?,
        beta_mx: beta_m,
        beta_tx: if input.beta_tx > 0.0 {
            input.beta_tx
        } else {
            beta_m
        },
        beta_my: if input.beta_my > 0.0 {
            input.beta_my
        } else {
            beta_m
        },
        beta_ty: if input.beta_ty > 0.0 {
            input.beta_ty
        } else {
            beta_m
        },
        beta_b: if input.beta_b > 0.0 {
            input.beta_b
        } else {
            input.coeff.beta_b_default
        },
        class_override: if input.class_override == 0 {
            None
        } else {
            Some(
                gb50017::SectionClass::from_u8(input.class_override)
                    .ok_or("section class override must be auto or S1–S5")?,
            )
        },
        flange_restrained: input.flange_restrained,
        member_type: input.member_type,
    };
    let sec = gb50017::SectionProps {
        kind: input.kind,
        dims: input.dims,
        a,
        a_net: if input.a_net > 0.0 { input.a_net } else { a },
        ix,
        iy,
        wx1: wx,
        wx2: wx,
        wy,
        s_na: if input.s_na > 0.0 { input.s_na } else { s_auto },
        j: 0.0,
    };
    let fc = gb50017::Forces {
        n: input.n_kn * 1e3,
        mx: input.mx_knm * 1e6,
        my: input.my_knm * 1e6,
        v: input.v_kn * 1e3,
    };
    let defl = if input.defl_den > 0.0 {
        Some(1.0 / input.defl_den)
    } else {
        None
    };
    let res = gb50017::check_member(
        &sec,
        &par,
        &fc,
        f,
        fv,
        fy,
        grade.fu,
        grade.eps_k(),
        defl,
        &input.coeff,
    );
    let checks: Vec<ToolboxCheck> = res
        .checks
        .iter()
        .map(|c| ToolboxCheck {
            label: c.kind.label(),
            clause: c.kind.clause(),
            ratio: c.ratio,
            demand: c.demand,
            capacity: c.capacity,
            detail: c.detail.clone(),
        })
        .collect();
    use gb50017::CheckKind as K;
    let by_kind = |kinds: &[K]| -> Option<ToolboxCheck> {
        let labels: Vec<&str> = kinds.iter().map(|k| k.label()).collect();
        governing_of(&checks, &labels)
    };
    let rows = rows_from(&|row| match row {
        ToolboxRow::AxialTension => {
            if input.n_kn > 0.0 {
                (by_kind(&[K::AxialStrength, K::NetFracture]), "")
            } else {
                (None, "no tensile axial force entered")
            }
        }
        ToolboxRow::AxialCompression => {
            if input.n_kn < 0.0 {
                (by_kind(&[K::AxialStrength]), "")
            } else {
                (None, "no compressive axial force entered")
            }
        }
        ToolboxRow::Bending => (by_kind(&[K::BendingStrength]), ""),
        ToolboxRow::Shear => (by_kind(&[K::ShearStrength]), ""),
        ToolboxRow::Combined => {
            if input.n_kn != 0.0 && (input.mx_knm != 0.0 || input.my_knm != 0.0) {
                (by_kind(&[K::CombinedStrength]), "")
            } else {
                (None, "enter both axial force and moment to check")
            }
        }
        ToolboxRow::Stability => (
            by_kind(&[
                K::AxialStability,
                K::BendingStability,
                K::CombinedInPlane,
                K::CombinedOutPlane,
                K::Slenderness,
            ]),
            "",
        ),
        ToolboxRow::CrackWidth => (None, "not applicable to steel members"),
        ToolboxRow::Deflection => {
            if input.defl_den > 0.0 {
                (
                    by_kind(&[K::Deflection]),
                    "limit table body partial; denominator GUI-editable",
                )
            } else {
                (None, "enter the actual deflection ratio δ/L to check")
            }
        }
    });
    Ok(ToolboxResult {
        system: "GB 50017-2017 steel",
        input_echo: format!(
            "{} section h={:.0} b={:.0} tw={:.0} tf={:.0} mm, A={:.0} mm², Ix={:.3e} mm⁴, Iy={:.3e} mm⁴, Wx={:.3e} mm³, Wy={:.3e} mm³; {} t={:.0} mm, f={:.0} fv={:.0} fy={:.0} MPa, class {}; N={:.1} kN, Mx={:.1} kN·m, My={:.1} kN·m, V={:.1} kN; l0x={:.0} l0y={:.0} l1={:.0} mm",
            input.kind.label(),
            input.dims.h,
            input.dims.b,
            input.dims.tw,
            input.dims.tf,
            a,
            ix,
            iy,
            wx,
            wy,
            input.grade,
            t,
            f,
            fv,
            fy,
            res.class.label(),
            input.n_kn,
            input.mx_knm,
            input.my_knm,
            input.v_kn,
            input.l0x,
            input.l0y,
            input.l1,
        ),
        rows,
        checks,
        warnings: res.warnings.iter().map(|w| w.to_string()).collect(),
        material_status: grade.status,
    })
}

// ── RC (GB 50010) ────────────────────────────────────────────────────────

/// RC toolbox input (mm / kN / kN·m / MPa).  Zero means "derive /
/// code default" where documented.  No torsion input in T1.
#[derive(Debug, Clone, PartialEq)]
pub struct RcInput {
    pub kind: gb50010::ShapeKind,
    pub b: f64,
    pub h: f64,
    pub bf_top: f64,
    pub hf_top: f64,
    pub bf_bot: f64,
    pub hf_bot: f64,
    pub concrete: String,
    pub rebar: String,
    /// Stirrup grade; empty = same as `rebar`.
    pub stirrup: String,
    /// Design-value overrides (MPa); 0 = grade table.
    pub fc: f64,
    pub ft: f64,
    pub fy: f64,
    pub fyv: f64,
    pub as_bot: f64,
    pub as_top: f64,
    /// Stirrup area per spacing Av/s (mm²/mm).
    pub av_s: f64,
    pub cover: f64,
    pub a_s: f64,
    pub a_s_top: f64,
    pub bar_dia: f64,
    pub l0x: f64,
    pub l0y: f64,
    pub length: f64,
    pub concentrated_shear: bool,
    /// Actions: N tension +, M sagging +.
    pub n_kn: f64,
    pub m_knm: f64,
    pub v_kn: f64,
    /// Serviceability: quasi-permanent Nq/Mq, standard |Mk|
    /// (0 = Mq).  All zero = no crack / deflection check.
    pub nq_kn: f64,
    pub mq_knm: f64,
    pub mk_knm: f64,
    /// Elastic deflection ratio denominator δ/L = 1/`defl_den`;
    /// 0 = no deflection check.
    pub defl_den: f64,
    pub coeff: gb50010::Coefficients,
}

impl Default for RcInput {
    fn default() -> Self {
        Self {
            kind: gb50010::ShapeKind::Rect,
            b: 300.0,
            h: 600.0,
            bf_top: 0.0,
            hf_top: 0.0,
            bf_bot: 0.0,
            hf_bot: 0.0,
            concrete: "C30".into(),
            rebar: "HRB400".into(),
            stirrup: String::new(),
            fc: 0.0,
            ft: 0.0,
            fy: 0.0,
            fyv: 0.0,
            as_bot: 1500.0,
            as_top: 500.0,
            av_s: 0.5,
            cover: 25.0,
            a_s: 40.0,
            a_s_top: 40.0,
            bar_dia: 20.0,
            l0x: 3000.0,
            l0y: 3000.0,
            length: 6000.0,
            concentrated_shear: false,
            n_kn: 0.0,
            m_knm: 200.0,
            v_kn: 150.0,
            nq_kn: 0.0,
            mq_knm: 120.0,
            mk_knm: 0.0,
            defl_den: 0.0,
            coeff: gb50010::Coefficients::default(),
        }
    }
}

pub fn check_rc(input: &RcInput) -> Result<ToolboxResult, String> {
    let conc = gb50010::concrete_grade(&input.concrete)
        .ok_or_else(|| format!("unknown concrete grade {:?}", input.concrete))?;
    let rebar = gb50010::rebar_grade(&input.rebar)
        .ok_or_else(|| format!("unknown rebar grade {:?}", input.rebar))?;
    let stirrup_name = if input.stirrup.is_empty() {
        &input.rebar
    } else {
        &input.stirrup
    };
    let stirrup = gb50010::rebar_grade(stirrup_name)
        .ok_or_else(|| format!("unknown stirrup grade {stirrup_name:?}"))?;
    positive("width b", input.b)?;
    positive("height h", input.h)?;
    positive("effective length l0x", input.l0x)?;
    positive("effective length l0y", input.l0y)?;
    positive("member length", input.length)?;
    for (n, v) in [
        ("As", input.as_bot),
        ("As'", input.as_top),
        ("Av/s", input.av_s),
        ("N", input.n_kn),
        ("M", input.m_knm),
        ("V", input.v_kn),
        ("Nq", input.nq_kn),
        ("Mq", input.mq_knm),
    ] {
        finite(n, v)?;
    }
    if input.as_bot < 0.0 || input.as_top < 0.0 || input.av_s < 0.0 {
        return Err("reinforcement areas must not be negative".into());
    }
    let sec = match input.kind {
        gb50010::ShapeKind::Rect => gb50010::Section::rect(input.b, input.h),
        gb50010::ShapeKind::Circular => gb50010::Section {
            kind: input.kind,
            b: input.h,
            h: input.h,
            bf_top: input.h,
            hf_top: 0.0,
            bf_bot: input.h,
            hf_bot: 0.0,
        },
        _ => gb50010::Section {
            kind: input.kind,
            b: input.b,
            h: input.h,
            bf_top: if input.bf_top > 0.0 {
                input.bf_top
            } else {
                input.b
            },
            hf_top: input.hf_top,
            bf_bot: if input.bf_bot > 0.0 {
                input.bf_bot
            } else {
                input.b
            },
            hf_bot: input.hf_bot,
        },
    };
    let mat = gb50010::Materials {
        fcu_k: conc.fcu_k,
        fc: if input.fc > 0.0 { input.fc } else { conc.fc },
        ft: if input.ft > 0.0 { input.ft } else { conc.ft },
        ftk: conc.ftk,
        ec: conc.ec,
        fy: if input.fy > 0.0 { input.fy } else { rebar.fy },
        fy_c: rebar.fy_c,
        fyv: if input.fyv > 0.0 {
            input.fyv
        } else {
            stirrup.fy
        },
        es: rebar.es,
        plain_bar: rebar.plain,
    };
    let par = gb50010::MemberParams {
        as_bot: input.as_bot,
        as_top: input.as_top,
        av_s: input.av_s,
        ast1_s: input.av_s / 2.0,
        astl: 0.0,
        cover: input.cover,
        a_s: input.a_s,
        a_s_top: input.a_s_top,
        bar_dia: input.bar_dia,
        l0x: input.l0x,
        l0y: input.l0y,
        length: input.length,
        concentrated_shear: input.concentrated_shear,
        design_mode: false,
        symmetric: false,
    };
    let fc = gb50010::Forces {
        n: input.n_kn * 1e3,
        m: input.m_knm * 1e6,
        v: input.v_kn * 1e3,
        t: 0.0,
    };
    let has_service = input.nq_kn != 0.0 || input.mq_knm != 0.0;
    let svc = if has_service {
        Some(gb50010::ServiceForces {
            nq: input.nq_kn * 1e3,
            mq: input.mq_knm * 1e6,
            mk: input.mk_knm.abs() * 1e6,
            defl_ratio_elastic: if input.defl_den > 0.0 {
                Some(1.0 / input.defl_den)
            } else {
                None
            },
        })
    } else {
        None
    };
    let res = gb50010::check_member(&sec, &mat, &par, &fc, None, svc.as_ref(), &input.coeff);
    let checks: Vec<ToolboxCheck> = res
        .checks
        .iter()
        .map(|c| ToolboxCheck {
            label: c.kind.label(),
            clause: c.kind.clause(),
            ratio: c.ratio,
            demand: c.demand,
            capacity: c.capacity,
            detail: c.detail.clone(),
        })
        .collect();
    use gb50010::CheckKind as K;
    let by_kind = |kinds: &[K]| -> Option<ToolboxCheck> {
        let labels: Vec<&str> = kinds.iter().map(|k| k.label()).collect();
        governing_of(&checks, &labels)
    };
    let rows = rows_from(&|row| match row {
        ToolboxRow::AxialTension => {
            if input.n_kn > 0.0 {
                (by_kind(&[K::AxialTension, K::EccentricTension]), "")
            } else {
                (None, "no tensile axial force entered")
            }
        }
        ToolboxRow::AxialCompression => {
            if input.n_kn < 0.0 && input.m_knm == 0.0 {
                (by_kind(&[K::AxialCompression]), "")
            } else if input.n_kn < 0.0 {
                (
                    by_kind(&[K::AxialCompression]),
                    "with moment present the eccentric-compression row governs",
                )
            } else {
                (None, "no compressive axial force entered")
            }
        }
        ToolboxRow::Bending => {
            if input.n_kn == 0.0 {
                (by_kind(&[K::Flexure]), "")
            } else {
                (None, "with axial force present, see the combined row")
            }
        }
        ToolboxRow::Shear => (by_kind(&[K::Shear, K::ShearSection]), ""),
        ToolboxRow::Combined => (by_kind(&[K::EccentricCompression, K::EccentricTension]), ""),
        ToolboxRow::Stability => (
            by_kind(&[K::AxialCompression]),
            "φ stability of §6.2.15 (same check as axial compression); slenderness detailing in the full table",
        ),
        ToolboxRow::CrackWidth => {
            if has_service {
                (
                    by_kind(&[K::CrackWidth]),
                    "ψ/αcr coefficients partial; GUI-editable",
                )
            } else {
                (None, "enter quasi-permanent Nq/Mq to check")
            }
        }
        ToolboxRow::Deflection => {
            if has_service && input.defl_den > 0.0 {
                (
                    by_kind(&[K::Deflection]),
                    "stiffness coefficients partial; GUI-editable",
                )
            } else {
                (
                    None,
                    "enter Mq and the elastic deflection ratio δ/L to check",
                )
            }
        }
    });
    Ok(ToolboxResult {
        system: "GB 50010-2010 RC",
        input_echo: format!(
            "{} section b={:.0} h={:.0} mm; {} fc={:.1} ft={:.2} MPa, {} fy={:.0} MPa, stirrup fyv={:.0} MPa; As={:.0} As'={:.0} mm², Av/s={:.3} mm²/mm; N={:.1} kN, M={:.1} kN·m, V={:.1} kN; l0x={:.0} l0y={:.0} L={:.0} mm",
            input.kind.label(),
            input.b,
            input.h,
            input.concrete,
            mat.fc,
            mat.ft,
            input.rebar,
            mat.fy,
            mat.fyv,
            input.as_bot,
            input.as_top,
            input.av_s,
            input.n_kn,
            input.m_knm,
            input.v_kn,
            input.l0x,
            input.l0y,
            input.length,
        ),
        rows,
        checks,
        warnings: res.warnings.iter().map(|w| w.to_string()).collect(),
        material_status: conc.status,
    })
}

#[cfg(test)]
#[path = "toolbox_tests.rs"]
mod tests;
