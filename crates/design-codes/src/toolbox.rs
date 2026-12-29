//! Structural toolbox (T1 first batch 2026-12-23; T2 torsion /
//! punching / local bearing 2026-12-24, yan): standalone section
//! checks independent of any model — axial tension / compression,
//! bending, shear, combined axial + bending, stability, crack
//! width, deflection, torsion (incl. combined bending–shear–
//! torsion), punching shear and local bearing — for steel
//! (GB 50017-2017) and RC (GB 50010-2010, 2015 ed.) members.
//!
//! This module is only the input/report surface: every formula is the
//! existing [`crate::gb50017::check_member`] /
//! [`crate::gb50010::check_member`], so the toolbox can never drift
//! from the design modules.  Units are the code units **mm / N / MPa**
//! for section and material values; actions are entered in kN and
//! kN·m (stated in the UI and in every report — the model itself is
//! SI, the toolbox is not).
//!
//! T2 scope: RC torsion reuses `gb50010::check_member` (pure
//! torsion §6.4.4, shear–torsion βt §6.4.8, axial ± torsion
//! §6.4.7/§6.4.11, stirrup superposition §6.4.13; bending–shear–
//! torsion is the superposition of the normal-section, shear–
//! torsion and torsion rows, §6.4.12/§6.4.13 style); RC punching
//! reuses [`crate::plate_rc::punching`] (§6.5.1/§6.5.3); RC local
//! bearing is §6.6.1/§6.6.3.  GB 50010 §6.4–§6.6 coefficients
//! verified 2026-12-24 against the printed pages supplied by yan
//! (book pp. 64–80).  Steel torsion is an elastic shear-stress
//! check (St Venant / Bredt, warping torsion not modelled,
//! partial) with a von Mises combined bending–shear–torsion
//! stress (partial); steel local bearing is the web
//! local-compression check §6.1.4 (cube-root lz Eq. 6.1.4-2 by
//! default, simplified Eq. 6.1.4-3 selectable) with the §6.1.5
//! converted stress — verified 2026-12-24 against the printed
//! GB 50017 pp. 38–39 supplied by yan.
//! Punching does not apply to steel members and the row says so.
//! Crack width / deflection coefficients keep the partial
//! labelling of the GB 50010 module; steel has no crack check.

use crate::gb50010;
use crate::gb50017;
use crate::plate_rc;
use crate::time_dependent::ParamInfo;
use crate::time_dependent::VerificationStatus;

/// The eleven toolbox rows, in dialog order (T1 eight + T2 three).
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
    Torsion,
    Punching,
    LocalBearing,
}

impl ToolboxRow {
    pub const ALL: [ToolboxRow; 11] = [
        ToolboxRow::AxialTension,
        ToolboxRow::AxialCompression,
        ToolboxRow::Bending,
        ToolboxRow::Shear,
        ToolboxRow::Combined,
        ToolboxRow::Stability,
        ToolboxRow::CrackWidth,
        ToolboxRow::Deflection,
        ToolboxRow::Torsion,
        ToolboxRow::Punching,
        ToolboxRow::LocalBearing,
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
            ToolboxRow::Torsion => "Torsion",
            ToolboxRow::Punching => "Punching shear",
            ToolboxRow::LocalBearing => "Local bearing",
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
    /// User-modified coefficient marking (0.20a; empty at defaults).
    pub modified_coefficients: String,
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
        s.push_str(&self.modified_coefficients);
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
            "\nGB 50010 §6.4-§6.6 / GB 50017 §6.1.4-§6.1.5 coefficients verified 2026-12-24 against printed pages; remaining partial items (steel elastic torsion, punching moment transfer, T/I flange torsion split) keep their labelling and are GUI-editable.
",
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

// ── T2 coefficients (torsion / punching / local bearing) ────────────────

const SRC_T2_PARTIAL: &str = "secondary sources / memory — verify against the printed standard pages named in the partial list";

/// GUI-editable T2 coefficients (all partial / verified-secondary;
/// defaults shown in the dialog with reset).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct T2Coefficients {
    /// Steel elastic torsion: τ ≤ k·fv.
    pub steel_torsion_k: f64,
    /// Steel converted stress β1, σ/σc same sign or σc = 0 (§6.1.5).
    pub steel_eq_beta1_same: f64,
    /// Steel converted stress β1, σ/σc opposite signs (§6.1.5).
    pub steel_eq_beta1_opp: f64,
    /// Steel web local compression ψ (§6.1.4; 1.35 heavy crane).
    pub steel_local_psi: f64,
    /// Steel lz = a + k·hy + k2·hR simplified form (§6.1.4-3): k.
    pub steel_local_lz_hy: f64,
    /// Steel lz simplified form: k2.
    pub steel_local_lz_hr: f64,
    /// Steel lz cube-root form lz = k·cbrt((IR+If)/tw) (§6.1.4-2).
    pub steel_local_lz_k: f64,
    /// RC local bearing section limit k·βc·βl·fc·Aln (§6.6.1).
    pub rc_local_section_k: f64,
    /// RC local bearing capacity factor k·(…)·Aln (§6.6.3).
    pub rc_local_k: f64,
    /// RC local bearing indirect-reinforcement term k·α·ρv·βcor·fy.
    pub rc_local_indirect_k: f64,
    /// RC local bearing α at ≤ C50 (indirect reinforcement, §6.2.16
    /// via §6.6.3; partial — §6.2.16 page not yet supplied).
    pub rc_local_alpha: f64,
    /// RC local bearing α at C80 (linear interpolation C50–C80).
    pub rc_local_alpha_80: f64,
    /// βcor = 1 when Acor ≤ k·Al (§6.6.3).
    pub rc_local_beta_cor_ratio: f64,
    /// Solid-rectangle torsion α/β table by long/short ratio
    /// (mechanics of materials, partial; GUI-editable since 0.20a,
    /// was an embedded table; ratio axis is a constant exception).
    pub rect_torsion_alpha_r1: f64,
    pub rect_torsion_beta_r1: f64,
    pub rect_torsion_alpha_r15: f64,
    pub rect_torsion_beta_r15: f64,
    pub rect_torsion_alpha_r2: f64,
    pub rect_torsion_beta_r2: f64,
    pub rect_torsion_alpha_r3: f64,
    pub rect_torsion_beta_r3: f64,
    pub rect_torsion_alpha_r4: f64,
    pub rect_torsion_beta_r4: f64,
    pub rect_torsion_alpha_r6: f64,
    pub rect_torsion_beta_r6: f64,
    pub rect_torsion_alpha_r10: f64,
    pub rect_torsion_beta_r10: f64,
}

impl Default for T2Coefficients {
    fn default() -> Self {
        Self {
            steel_torsion_k: 1.0,
            steel_eq_beta1_same: 1.1,
            steel_eq_beta1_opp: 1.2,
            steel_local_psi: 1.0,
            steel_local_lz_hy: 5.0,
            steel_local_lz_hr: 2.0,
            steel_local_lz_k: 3.25,
            rc_local_section_k: 1.35,
            rc_local_k: 0.9,
            rc_local_indirect_k: 2.0,
            rc_local_alpha: 1.0,
            rc_local_alpha_80: 0.85,
            rc_local_beta_cor_ratio: 1.25,
            rect_torsion_alpha_r1: 0.208,
            rect_torsion_beta_r1: 0.141,
            rect_torsion_alpha_r15: 0.231,
            rect_torsion_beta_r15: 0.196,
            rect_torsion_alpha_r2: 0.246,
            rect_torsion_beta_r2: 0.229,
            rect_torsion_alpha_r3: 0.267,
            rect_torsion_beta_r3: 0.263,
            rect_torsion_alpha_r4: 0.282,
            rect_torsion_beta_r4: 0.281,
            rect_torsion_alpha_r6: 0.299,
            rect_torsion_beta_r6: 0.299,
            rect_torsion_alpha_r10: 0.312,
            rect_torsion_beta_r10: 0.312,
        }
    }
}

impl T2Coefficients {
    pub fn provenance() -> Vec<ParamInfo> {
        let d = T2Coefficients::default();
        let p = |key, label, default, status, source| ParamInfo {
            key,
            label,
            unit: "",
            default,
            status,
            source,
        };
        use VerificationStatus::{Partial, Verified};
        // Verified 2026-12-24 against printed pages supplied by yan:
        // GB 50017 pp. 38–39 (§6.1.4/§6.1.5), GB 50010 pp. 77–79
        // (§6.6.1/§6.6.3).
        const SRC_STEEL: &str = "GB 50017-2017 §6.1.4/§6.1.5, printed pp. 38-39 (yan 2026-12-24)";
        const SRC_RC: &str = "GB 50010-2010 §6.6.1/§6.6.3, printed pp. 77-79 (yan 2026-12-24)";
        vec![
            p(
                "steel_torsion_k",
                "钢弹性扭转 τ≤k·fv 之 k",
                d.steel_torsion_k,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "steel_eq_beta1_same",
                "钢折算应力 β1（σ/σc 同号或 σc=0）",
                d.steel_eq_beta1_same,
                Verified,
                SRC_STEEL,
            ),
            p(
                "steel_eq_beta1_opp",
                "钢折算应力 β1（σ/σc 异号）",
                d.steel_eq_beta1_opp,
                Verified,
                SRC_STEEL,
            ),
            p(
                "steel_local_psi",
                "钢腹板局压 ψ",
                d.steel_local_psi,
                Verified,
                SRC_STEEL,
            ),
            p(
                "steel_local_lz_hy",
                "钢 lz=a+k·hy+k2·hR 之 k",
                d.steel_local_lz_hy,
                Verified,
                SRC_STEEL,
            ),
            p(
                "steel_local_lz_hr",
                "钢 lz 简化式 k2",
                d.steel_local_lz_hr,
                Verified,
                SRC_STEEL,
            ),
            p(
                "steel_local_lz_k",
                "钢 lz 立方根式 k·cbrt((IR+If)/tw)",
                d.steel_local_lz_k,
                Verified,
                SRC_STEEL,
            ),
            p(
                "rc_local_section_k",
                "RC 局压截面限制 k·βc·βl·fc·Aln",
                d.rc_local_section_k,
                Verified,
                SRC_RC,
            ),
            p(
                "rc_local_k",
                "RC 局压承载力系数 k",
                d.rc_local_k,
                Verified,
                SRC_RC,
            ),
            p(
                "rc_local_indirect_k",
                "RC 局压间接钢筋项 k·α·ρv·βcor·fy",
                d.rc_local_indirect_k,
                Verified,
                SRC_RC,
            ),
            p(
                "rc_local_alpha",
                "RC 局压 α（≤C50，§6.2.16）",
                d.rc_local_alpha,
                Partial,
                "GB 50010-2010 §6.2.16 via §6.6.3 (secondary; §6.2.16 page not supplied)",
            ),
            p(
                "rc_local_alpha_80",
                "RC 局压 α（C80，C50–C80 插值）",
                d.rc_local_alpha_80,
                Partial,
                "GB 50010-2010 §6.2.16 via §6.6.3 (secondary; §6.2.16 page not supplied)",
            ),
            p(
                "rc_local_beta_cor_ratio",
                "βcor=1 界限 Acor/Al",
                d.rc_local_beta_cor_ratio,
                Verified,
                SRC_RC,
            ),
            p(
                "rect_torsion_alpha_r1",
                "实心矩形扭转 α（长短边比 1.0）",
                d.rect_torsion_alpha_r1,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_beta_r1",
                "实心矩形扭转 β（长短边比 1.0）",
                d.rect_torsion_beta_r1,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_alpha_r15",
                "实心矩形扭转 α（长短边比 1.5）",
                d.rect_torsion_alpha_r15,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_beta_r15",
                "实心矩形扭转 β（长短边比 1.5）",
                d.rect_torsion_beta_r15,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_alpha_r2",
                "实心矩形扭转 α（长短边比 2.0）",
                d.rect_torsion_alpha_r2,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_beta_r2",
                "实心矩形扭转 β（长短边比 2.0）",
                d.rect_torsion_beta_r2,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_alpha_r3",
                "实心矩形扭转 α（长短边比 3.0）",
                d.rect_torsion_alpha_r3,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_beta_r3",
                "实心矩形扭转 β（长短边比 3.0）",
                d.rect_torsion_beta_r3,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_alpha_r4",
                "实心矩形扭转 α（长短边比 4.0）",
                d.rect_torsion_alpha_r4,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_beta_r4",
                "实心矩形扭转 β（长短边比 4.0）",
                d.rect_torsion_beta_r4,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_alpha_r6",
                "实心矩形扭转 α（长短边比 6.0）",
                d.rect_torsion_alpha_r6,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_beta_r6",
                "实心矩形扭转 β（长短边比 6.0）",
                d.rect_torsion_beta_r6,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_alpha_r10",
                "实心矩形扭转 α（长短边比 10.0）",
                d.rect_torsion_alpha_r10,
                Partial,
                SRC_T2_PARTIAL,
            ),
            p(
                "rect_torsion_beta_r10",
                "实心矩形扭转 β（长短边比 10.0）",
                d.rect_torsion_beta_r10,
                Partial,
                SRC_T2_PARTIAL,
            ),
        ]
    }

    pub fn fields_mut(&mut self) -> Vec<(&'static str, &mut f64)> {
        vec![
            ("steel_torsion_k", &mut self.steel_torsion_k),
            ("steel_eq_beta1_same", &mut self.steel_eq_beta1_same),
            ("steel_eq_beta1_opp", &mut self.steel_eq_beta1_opp),
            ("steel_local_psi", &mut self.steel_local_psi),
            ("steel_local_lz_hy", &mut self.steel_local_lz_hy),
            ("steel_local_lz_hr", &mut self.steel_local_lz_hr),
            ("steel_local_lz_k", &mut self.steel_local_lz_k),
            ("rc_local_section_k", &mut self.rc_local_section_k),
            ("rc_local_k", &mut self.rc_local_k),
            ("rc_local_indirect_k", &mut self.rc_local_indirect_k),
            ("rc_local_alpha", &mut self.rc_local_alpha),
            ("rc_local_alpha_80", &mut self.rc_local_alpha_80),
            ("rc_local_beta_cor_ratio", &mut self.rc_local_beta_cor_ratio),
            ("rect_torsion_alpha_r1", &mut self.rect_torsion_alpha_r1),
            ("rect_torsion_beta_r1", &mut self.rect_torsion_beta_r1),
            ("rect_torsion_alpha_r15", &mut self.rect_torsion_alpha_r15),
            ("rect_torsion_beta_r15", &mut self.rect_torsion_beta_r15),
            ("rect_torsion_alpha_r2", &mut self.rect_torsion_alpha_r2),
            ("rect_torsion_beta_r2", &mut self.rect_torsion_beta_r2),
            ("rect_torsion_alpha_r3", &mut self.rect_torsion_alpha_r3),
            ("rect_torsion_beta_r3", &mut self.rect_torsion_beta_r3),
            ("rect_torsion_alpha_r4", &mut self.rect_torsion_alpha_r4),
            ("rect_torsion_beta_r4", &mut self.rect_torsion_beta_r4),
            ("rect_torsion_alpha_r6", &mut self.rect_torsion_alpha_r6),
            ("rect_torsion_beta_r6", &mut self.rect_torsion_beta_r6),
            ("rect_torsion_alpha_r10", &mut self.rect_torsion_alpha_r10),
            ("rect_torsion_beta_r10", &mut self.rect_torsion_beta_r10),
        ]
    }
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

/// Elastic torsion shear stress τ (MPa) and torsion constant J
/// (mm⁴) for torque `t_nmm`: closed sections by Bredt, open
/// sections by St Venant Σl·t³/3 with τ = T·tmax/J, solid
/// rectangle by the α/β coefficient table (mechanics of materials,
/// partial).  Warping (restrained) torsion is not modelled.
pub fn steel_torsion_shear(
    kind: gb50017::ShapeKind,
    d: &gb50017::PlateDims,
    t_nmm: f64,
    j_override: f64,
    c: &T2Coefficients,
) -> Result<(f64, f64), String> {
    use gb50017::ShapeKind as K;
    use std::f64::consts::PI;
    let (h, b, tw, tf) = (d.h, d.b, d.tw, d.tf);
    let t = t_nmm.abs();
    match kind {
        K::Pipe => {
            positive("pipe diameter d", h)?;
            positive("pipe wall t", tw)?;
            let di = h - 2.0 * tw;
            if di <= 0.0 {
                return Err("pipe wall too thick: 2t must be < d".into());
            }
            let j = if j_override > 0.0 {
                j_override
            } else {
                PI / 32.0 * (h.powi(4) - di.powi(4))
            };
            Ok((t * (h / 2.0) / j, j))
        }
        K::SolidCircle => {
            positive("diameter d", h)?;
            let j = if j_override > 0.0 {
                j_override
            } else {
                PI * h.powi(4) / 64.0
            };
            Ok((t * (h / 2.0) / j, j))
        }
        K::SolidRect => {
            positive("width b", b)?;
            positive("height h", h)?;
            let (long, short) = if h >= b { (h, b) } else { (b, h) };
            // α/β table by long/short ratio (partial, secondary).
            let table = [
                (1.0, c.rect_torsion_alpha_r1, c.rect_torsion_beta_r1),
                (1.5, c.rect_torsion_alpha_r15, c.rect_torsion_beta_r15),
                (2.0, c.rect_torsion_alpha_r2, c.rect_torsion_beta_r2),
                (3.0, c.rect_torsion_alpha_r3, c.rect_torsion_beta_r3),
                (4.0, c.rect_torsion_alpha_r4, c.rect_torsion_beta_r4),
                (6.0, c.rect_torsion_alpha_r6, c.rect_torsion_beta_r6),
                (10.0, c.rect_torsion_alpha_r10, c.rect_torsion_beta_r10),
            ];
            let r = long / short;
            let (alpha, beta) = if r >= 10.0 {
                (1.0 / 3.0, 1.0 / 3.0)
            } else {
                let mut ab = (table[0].1, table[0].2);
                for w in table.windows(2) {
                    if r >= w[0].0 && r <= w[1].0 {
                        let f = (r - w[0].0) / (w[1].0 - w[0].0);
                        ab = (
                            w[0].1 + f * (w[1].1 - w[0].1),
                            w[0].2 + f * (w[1].2 - w[0].2),
                        );
                    }
                }
                ab
            };
            let j = if j_override > 0.0 {
                j_override
            } else {
                beta * long * short.powi(3)
            };
            Ok((t / (alpha * long * short * short), j))
        }
        K::Box => {
            positive("height h", h)?;
            positive("width b", b)?;
            positive("web thickness tw", tw)?;
            positive("flange thickness tf", tf)?;
            let am = (b - tw) * (h - tf);
            if am <= 0.0 {
                return Err("box dimensions leave no enclosed area".into());
            }
            let j = if j_override > 0.0 {
                j_override
            } else {
                4.0 * am * am / (2.0 * (b - tw) / tf + 2.0 * (h - tf) / tw)
            };
            Ok((t / (2.0 * am * tw.min(tf)), j))
        }
        K::Other => {
            if j_override > 0.0 && tw.max(tf) > 0.0 {
                Ok((t * tw.max(tf) / j_override, j_override))
            } else {
                Err("torsion needs J (mm⁴) and plate thickness for this shape".into())
            }
        }
        _ => {
            positive("height h", h)?;
            positive("width b", b)?;
            positive("web thickness tw", tw)?;
            positive("flange thickness tf", tf)?;
            // Open-section St Venant: J = Σ l·t³/3 (rectangle lengths).
            let parts: &[(f64, f64)] = match kind {
                K::I => &[(b, tf), (b, tf), (h - 2.0 * tf, tw)],
                K::Channel => &[(h, tw), (b - tw, tf), (b - tw, tf)],
                K::Tee => &[(b, tf), (h - tf, tw)],
                K::Angle => &[(h, tw), (b - tw, tf)],
                _ => unreachable!(),
            };
            if parts.iter().any(|p| p.0 <= 0.0) {
                return Err("plate dimensions leave a non-positive plate".into());
            }
            let j = if j_override > 0.0 {
                j_override
            } else {
                parts.iter().map(|p| p.0 * p.1.powi(3) / 3.0).sum()
            };
            Ok((t * tw.max(tf) / j, j))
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
    /// Torque (kN·m, magnitude; elastic torsion check, partial).
    pub t_knm: f64,
    /// Torsion constant J (mm⁴); 0 = analytic from `dims`.
    pub j_mm4: f64,
    /// Concentrated local load F (kN) for web local compression
    /// (§6.1.4); 0 = no local-bearing check.
    pub local_f_kn: f64,
    /// Bearing length a along the beam (mm).
    pub local_a_mm: f64,
    /// hy: top face to web calculation-height edge (mm); 0 = tf.
    pub local_hy_mm: f64,
    /// Rail height hR (mm); 0 = no rail.
    pub local_hr_mm: f64,
    /// Rail inertia IR (mm⁴, §6.1.4-2); 0 = no rail.
    pub local_ir_mm4: f64,
    /// Top-flange inertia If about its own mid-plane (mm⁴,
    /// §6.1.4-2); 0 = derive b·tf³/12 from dims.
    pub local_if_mm4: f64,
    /// lz method: true = cube-root Eq. (6.1.4-2) (the clause's
    /// recommended form, default), false = simplified Eq. (6.1.4-3)
    /// (also the support-reaction form, §6.1.4 item 2, with ψ = 1).
    pub local_lz_cube: bool,
    pub t2: T2Coefficients,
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
            t_knm: 0.0,
            j_mm4: 0.0,
            local_f_kn: 0.0,
            local_a_mm: 100.0,
            local_hy_mm: 0.0,
            local_hr_mm: 0.0,
            local_ir_mm4: 0.0,
            local_if_mm4: 0.0,
            local_lz_cube: true,
            t2: T2Coefficients::default(),
            defl_den: 0.0,
            coeff: gb50017::Coefficients::default(),
        }
    }
}

pub fn check_steel(input: &SteelInput) -> Result<ToolboxResult, String> {
    input.coeff.validate_web_limits()?;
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
        ("T", input.t_knm),
        ("local F", input.local_f_kn),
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
    let mut checks: Vec<ToolboxCheck> = res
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
    let mut warnings: Vec<String> = res.warnings.iter().map(|w| w.to_string()).collect();
    // ── T2 steel torsion (elastic, partial) + combined von Mises ──
    let s_na = if input.s_na > 0.0 { input.s_na } else { s_auto };
    let yw = (input.dims.h / 2.0 - input.dims.tf).max(0.0);
    let xw = (input.dims.b / 2.0 - input.dims.tw).max(0.0);
    let mut tau_torsion = 0.0;
    if input.t_knm != 0.0 {
        match steel_torsion_shear(
            input.kind,
            &input.dims,
            input.t_knm * 1e6,
            input.j_mm4,
            &input.t2,
        ) {
            Ok((tau, j)) => {
                tau_torsion = tau;
                let cap = input.t2.steel_torsion_k * fv;
                checks.push(ToolboxCheck {
                    label: "Steel torsion shear stress",
                    clause: "elastic (partial)",
                    ratio: tau / cap.max(1e-9),
                    demand: tau,
                    capacity: cap,
                    detail: vec![
                        ("T(kN·m)", input.t_knm.abs()),
                        ("J(mm4)", j),
                        ("tau(MPa)", tau),
                    ],
                });
                warnings.push(
                    "steel torsion: elastic St Venant/Bredt only, warping torsion not modelled (partial)"
                        .to_string(),
                );
            }
            Err(e) => warnings.push(format!("steel torsion not checked: {e}")),
        }
    }
    if input.t_knm != 0.0
        && tau_torsion > 0.0
        && (input.n_kn != 0.0 || input.mx_knm != 0.0 || input.my_knm != 0.0 || input.v_kn != 0.0)
    {
        // Combined bending–shear–torsion at the web/flange junction
        // (elastic von Mises, partial): σ from N/Mx/My, τ from
        // transverse shear plus torsion (worst-sign addition).
        let sigma = input.n_kn.abs() * 1e3 / a
            + input.mx_knm.abs() * 1e6 * yw / ix
            + input.my_knm.abs() * 1e6 * xw / iy;
        let tau_v = if input.dims.tw > 0.0 && s_na > 0.0 {
            input.v_kn.abs() * 1e3 * s_na / (ix * input.dims.tw)
        } else {
            0.0
        };
        let tau = tau_v + tau_torsion;
        let seq = (sigma * sigma + 3.0 * tau * tau).sqrt();
        let cap = input.t2.steel_eq_beta1_same * f;
        checks.push(ToolboxCheck {
            label: "Combined bending-shear-torsion (von Mises)",
            clause: "elastic von Mises (partial)",
            ratio: seq / cap.max(1e-9),
            demand: seq,
            capacity: cap,
            detail: vec![
                ("sigma(MPa)", sigma),
                ("tau V(MPa)", tau_v),
                ("tau T(MPa)", tau_torsion),
                ("sigma_eq(MPa)", seq),
            ],
        });
    }
    // ── T2 steel web local compression (§6.1.4/§6.1.5, partial) ──
    if input.local_f_kn != 0.0 {
        if input.dims.tw <= 0.0 {
            warnings.push("web local compression needs web thickness tw".to_string());
        } else {
            let hy = if input.local_hy_mm > 0.0 {
                input.local_hy_mm
            } else {
                input.dims.tf
            };
            // §6.1.4: lz should use the cube-root Eq. (6.1.4-2);
            // the simplified Eq. (6.1.4-3) is also permitted (and
            // is the support-reaction form).  If = b·tf³/12 about
            // the flange mid-plane when not entered.
            let iflange = if input.local_if_mm4 > 0.0 {
                input.local_if_mm4
            } else {
                input.dims.b * input.dims.tf.powi(3) / 12.0
            };
            let lz = if input.local_lz_cube {
                input.t2.steel_local_lz_k
                    * ((input.local_ir_mm4.max(0.0) + iflange) / input.dims.tw).cbrt()
            } else {
                input.local_a_mm
                    + input.t2.steel_local_lz_hy * hy
                    + input.t2.steel_local_lz_hr * input.local_hr_mm
            };
            let webs = if input.kind == gb50017::ShapeKind::Box {
                2.0
            } else {
                1.0
            };
            let sigma_c = input.t2.steel_local_psi * input.local_f_kn.abs() * 1e3
                / (webs * input.dims.tw * lz.max(1.0));
            checks.push(ToolboxCheck {
                label: "Web local compression",
                clause: "6.1.4",
                ratio: sigma_c / f.max(1e-9),
                demand: sigma_c,
                capacity: f,
                detail: vec![
                    ("F(kN)", input.local_f_kn.abs()),
                    ("lz(mm)", lz),
                    ("sigma_c(MPa)", sigma_c),
                ],
            });
            if input.mx_knm != 0.0 || input.v_kn != 0.0 || input.n_kn != 0.0 {
                // §6.1.5 converted stress at the web calculation
                // height edge (top flange loaded): σ tensile +,
                // σc compressive −; sagging Mx (positive) puts the
                // top edge in compression, so σ and σc share a sign
                // and β1 = 1.1 unless axial tension dominates.
                let sigma = input.n_kn * 1e3 / a - input.mx_knm * 1e6 * yw / ix;
                let sc = -sigma_c;
                let tau_v = if s_na > 0.0 {
                    input.v_kn.abs() * 1e3 * s_na / (ix * input.dims.tw)
                } else {
                    0.0
                };
                let tau = tau_v + tau_torsion;
                let seq = (sigma * sigma + sc * sc - sigma * sc + 3.0 * tau * tau)
                    .max(0.0)
                    .sqrt();
                let beta1 = if sigma * sc < 0.0 {
                    input.t2.steel_eq_beta1_opp
                } else {
                    input.t2.steel_eq_beta1_same
                };
                let cap = beta1 * f;
                checks.push(ToolboxCheck {
                    label: "Converted stress (sigma, tau, sigma_c)",
                    clause: "6.1.5",
                    ratio: seq / cap.max(1e-9),
                    demand: seq,
                    capacity: cap,
                    detail: vec![
                        ("sigma(MPa)", sigma),
                        ("sigma_c(MPa)", sc),
                        ("tau(MPa)", tau),
                        ("beta1", beta1),
                    ],
                });
            }
        }
    }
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
            if input.t_knm != 0.0 {
                (
                    governing_of(
                        &checks,
                        &[
                            K::CombinedStrength.label(),
                            "Combined bending-shear-torsion (von Mises)",
                        ],
                    ),
                    "bending-shear-torsion von Mises partial; warping not modelled",
                )
            } else if input.n_kn != 0.0 && (input.mx_knm != 0.0 || input.my_knm != 0.0) {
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
        ToolboxRow::Torsion => {
            if input.t_knm != 0.0 {
                (
                    governing_of(&checks, &["Steel torsion shear stress"]),
                    "elastic torsion partial; warping not modelled",
                )
            } else {
                (None, "enter torque T to check")
            }
        }
        ToolboxRow::Punching => (None, "not applicable to steel members"),
        ToolboxRow::LocalBearing => {
            if input.local_f_kn != 0.0 {
                (
                    governing_of(
                        &checks,
                        &[
                            "Web local compression",
                            "Converted stress (sigma, tau, sigma_c)",
                        ],
                    ),
                    "web local compression §6.1.4/§6.1.5 (lz cube-root default)",
                )
            } else {
                (None, "enter local load F to check")
            }
        }
    });
    Ok(ToolboxResult {
        system: "GB 50017-2017 steel",
        input_echo: format!(
            "{} section h={:.0} b={:.0} tw={:.0} tf={:.0} mm, A={:.0} mm², Ix={:.3e} mm⁴, Iy={:.3e} mm⁴, Wx={:.3e} mm³, Wy={:.3e} mm³; {} t={:.0} mm, f={:.0} fv={:.0} fy={:.0} MPa, class {}; N={:.1} kN, Mx={:.1} kN·m, My={:.1} kN·m, V={:.1} kN, T={:.1} kN·m, local F={:.1} kN; l0x={:.0} l0y={:.0} l1={:.0} mm",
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
            input.t_knm,
            input.local_f_kn,
            input.l0x,
            input.l0y,
            input.l1,
        ),
        rows,
        checks,
        warnings,
        material_status: grade.status,
        modified_coefficients: {
            let mut t2 = input.t2;
            let mut coeff = input.coeff;
            let mut m = crate::coefficient_registry::modified_markdown(
                "toolbox_t2",
                &T2Coefficients::provenance(),
                &t2.fields_mut()
                    .iter()
                    .map(|(k, v)| (*k, **v))
                    .collect::<Vec<_>>(),
            );
            m.push_str(&crate::coefficient_registry::modified_markdown(
                "gb50017",
                &gb50017::Coefficients::provenance(),
                &coeff
                    .fields_mut()
                    .iter()
                    .map(|(k, v)| (*k, **v))
                    .collect::<Vec<_>>(),
            ));
            m
        },
    })
}

// ── RC (GB 50010) ────────────────────────────────────────────────────────

/// RC toolbox input (mm / kN / kN·m / MPa).  Zero means "derive /
/// code default" where documented.  T2 adds torsion, punching
/// and local-bearing inputs (0 = row not checked).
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
    /// Torque (kN·m, magnitude).
    pub t_knm: f64,
    /// Torsion longitudinal area Astl (mm²); 0 = As + As'.
    pub astl: f64,
    /// Torsion single-leg stirrup Ast1/s (mm²/mm); 0 = Av/s / 2
    /// (used for ζ; superposition allocation uses total Av/s).
    pub ast1_s: f64,
    /// Punching force Fl (kN); 0 = no punching check.
    pub punch_fl_kn: f64,
    /// Punching column / loaded area cx × cy (mm).
    pub punch_cx: f64,
    pub punch_cy: f64,
    /// Slab thickness h (mm) and effective depth h0 (0 = h − 40).
    pub punch_h: f64,
    pub punch_h0: f64,
    /// Column position: 0 interior, 1 edge, 2 corner.
    pub punch_pos: u8,
    /// Total punching stirrup area Asv crossing the critical
    /// section (mm²).
    pub punch_asv: f64,
    /// Unbalanced moment (kN·m); only via the editable
    /// punching_moment_k coefficient (0 = not modelled, warned).
    pub punch_m_knm: f64,
    /// Effective prestress σpc,m (MPa, §6.5.1); 0 = none.
    pub punch_sigma_pc_m: f64,
    /// Local bearing force Fl (kN); 0 = no local-bearing check.
    pub local_fl_kn: f64,
    /// Local loaded area Al (mm²) and net area Aln (0 = Al).
    pub local_al: f64,
    pub local_aln: f64,
    /// Calculation base area Ab (mm², §6.6.2 concentric rule).
    pub local_ab: f64,
    /// Indirect-reinforcement core area Acor (mm²); 0 = none.
    pub local_acor: f64,
    /// Indirect reinforcement volumetric ratio ρv (fraction).
    pub local_rho_v: f64,
    /// Indirect reinforcement fy (MPa); 0 = stirrup fyv.
    pub local_fy: f64,
    pub coeff: gb50010::Coefficients,
    pub punching_coeff: plate_rc::Coefficients,
    pub t2: T2Coefficients,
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
            t_knm: 0.0,
            astl: 0.0,
            ast1_s: 0.0,
            punch_fl_kn: 0.0,
            punch_cx: 400.0,
            punch_cy: 400.0,
            punch_h: 250.0,
            punch_h0: 0.0,
            punch_pos: 0,
            punch_asv: 0.0,
            punch_m_knm: 0.0,
            punch_sigma_pc_m: 0.0,
            local_fl_kn: 0.0,
            local_al: 90000.0,
            local_aln: 0.0,
            local_ab: 360000.0,
            local_acor: 0.0,
            local_rho_v: 0.0,
            local_fy: 0.0,
            coeff: gb50010::Coefficients::default(),
            punching_coeff: plate_rc::Coefficients::default(),
            t2: T2Coefficients::default(),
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
        ast1_s: if input.ast1_s > 0.0 {
            input.ast1_s
        } else {
            input.av_s / 2.0
        },
        astl: input.astl,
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
        t: input.t_knm * 1e6,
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
    let mut warnings: Vec<String> = res.warnings.iter().map(|w| w.to_string()).collect();
    let mut extra_checks: Vec<ToolboxCheck> = Vec::new();
    // ── T2 punching (§6.5 form via plate_rc, partial) ──
    if input.punch_fl_kn != 0.0 {
        positive("punching cx", input.punch_cx)?;
        positive("punching cy", input.punch_cy)?;
        positive("slab thickness h", input.punch_h)?;
        let h0 = if input.punch_h0 > 0.0 {
            input.punch_h0
        } else {
            input.punch_h - 40.0
        };
        positive("slab effective depth h0", h0)?;
        let pos = match input.punch_pos {
            0 => plate_rc::ColumnPosition::Interior,
            1 => plate_rc::ColumnPosition::Edge,
            2 => plate_rc::ColumnPosition::Corner,
            _ => return Err("punching position must be interior/edge/corner".into()),
        };
        let pmat = plate_rc::Materials {
            fcu_k: mat.fcu_k,
            fc: mat.fc,
            ft: mat.ft,
            ftk: mat.ftk,
            ec: mat.ec,
            fy: mat.fy,
            fy_c: mat.fy_c,
            fyv: mat.fyv,
            es: mat.es,
            plain_bar: mat.plain_bar,
        };
        let r = plate_rc::punching(
            &plate_rc::PunchingInput {
                cx: input.punch_cx,
                cy: input.punch_cy,
                thickness: input.punch_h,
                h0,
                position: pos,
                fl: input.punch_fl_kn.abs() * 1e3,
                moment: input.punch_m_knm.abs() * 1e6,
                asv: input.punch_asv.max(0.0),
                sigma_pc_m: input.punch_sigma_pc_m.max(0.0),
            },
            &pmat,
            &input.punching_coeff,
        );
        let cap = if input.punch_asv > 0.0 {
            r.capacity_with_stirrups
        } else {
            r.capacity
        };
        extra_checks.push(ToolboxCheck {
            label: "Punching shear",
            clause: "6.5.1/6.5.3",
            ratio: r.ratio,
            demand: r.demand,
            capacity: cap,
            detail: vec![
                ("Fl(kN)", input.punch_fl_kn.abs()),
                ("um(mm)", r.um),
                ("eta", r.eta),
                ("beta-h", r.beta_h),
                ("cap no stirrup(kN)", r.capacity / 1e3),
                ("section limit(kN)", r.section_limit / 1e3),
            ],
        });
        if input.punch_m_knm != 0.0 && input.punching_coeff.punching_moment_k == 0.0 {
            warnings.push(
                "punching unbalanced moment entered but punching_moment_k = 0: moment transfer not modelled (partial)"
                    .to_string(),
            );
        }
    }
    // ── T2 local bearing (§6.6.1/§6.6.3, partial) ──
    if input.local_fl_kn != 0.0 {
        positive("local area Al", input.local_al)?;
        positive("local base area Ab", input.local_ab)?;
        let al = input.local_al;
        let aln = if input.local_aln > 0.0 {
            input.local_aln
        } else {
            al
        };
        let beta_l = (input.local_ab / al).sqrt();
        let beta_c = gb50010::beta_c(mat.fcu_k);
        let beta_cor = if input.local_acor <= input.t2.rc_local_beta_cor_ratio * al {
            1.0
        } else {
            (input.local_acor.min(input.local_ab) / al).sqrt()
        };
        let fy_ind = if input.local_fy > 0.0 {
            input.local_fy
        } else {
            mat.fyv
        };
        let cap_section = input.t2.rc_local_section_k * beta_c * beta_l * mat.fc * aln;
        // α (§6.2.16 via §6.6.3, partial): 1.0 up to C50, 0.85 at
        // C80, linear between — both ends GUI-editable.
        let alpha = if mat.fcu_k <= 50.0 {
            input.t2.rc_local_alpha
        } else if mat.fcu_k >= 80.0 {
            input.t2.rc_local_alpha_80
        } else {
            input.t2.rc_local_alpha
                + (input.t2.rc_local_alpha_80 - input.t2.rc_local_alpha) * (mat.fcu_k - 50.0) / 30.0
        };
        let cap = input.t2.rc_local_k
            * (beta_c * beta_l * mat.fc
                + input.t2.rc_local_indirect_k
                    * alpha
                    * input.local_rho_v.max(0.0)
                    * beta_cor
                    * fy_ind)
            * aln;
        let fl = input.local_fl_kn.abs() * 1e3;
        extra_checks.push(ToolboxCheck {
            label: "Local bearing",
            clause: "6.6.3",
            ratio: fl / cap.max(1.0),
            demand: fl,
            capacity: cap,
            detail: vec![
                ("Fl(kN)", input.local_fl_kn.abs()),
                ("beta-l", beta_l),
                ("beta-c", beta_c),
                ("beta-cor", beta_cor),
                ("rho-v", input.local_rho_v),
            ],
        });
        extra_checks.push(ToolboxCheck {
            label: "Local bearing section limit",
            clause: "6.6.1",
            ratio: fl / cap_section.max(1.0),
            demand: fl,
            capacity: cap_section,
            detail: vec![
                ("Al(mm2)", al),
                ("Aln(mm2)", aln),
                ("Ab(mm2)", input.local_ab),
            ],
        });
        if input.local_rho_v > 0.0 && input.local_acor <= 0.0 {
            warnings.push(
                "local bearing indirect reinforcement rho-v entered without Acor: beta-cor taken as 1.0 (partial)"
                    .to_string(),
            );
        }
    }
    let mut checks: Vec<ToolboxCheck> = res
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
    checks.extend(extra_checks);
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
        ToolboxRow::Combined => {
            if input.t_knm != 0.0 {
                (
                    by_kind(&[
                        K::EccentricCompression,
                        K::EccentricTension,
                        K::Flexure,
                        K::ShearTorsion,
                        K::Torsion,
                    ]),
                    "bending-shear-torsion superposition §6.4.13 (flange split partial)",
                )
            } else {
                (by_kind(&[K::EccentricCompression, K::EccentricTension]), "")
            }
        }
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
        ToolboxRow::Torsion => {
            if input.t_knm != 0.0 {
                (
                    by_kind(&[K::Torsion, K::ShearTorsion]),
                    "shear-torsion βt §6.4.8 verified; stirrup superposition §6.4.13",
                )
            } else {
                (None, "enter torque T to check")
            }
        }
        ToolboxRow::Punching => {
            if input.punch_fl_kn != 0.0 {
                (
                    governing_of(&checks, &["Punching shear"]),
                    "punching §6.5.1/§6.5.3 verified; moment transfer partial",
                )
            } else {
                (None, "enter punching force Fl to check")
            }
        }
        ToolboxRow::LocalBearing => {
            if input.local_fl_kn != 0.0 {
                (
                    governing_of(&checks, &["Local bearing", "Local bearing section limit"]),
                    "local bearing §6.6.1/§6.6.3 verified; α/ρv input partial",
                )
            } else {
                (None, "enter local bearing force Fl to check")
            }
        }
    });
    Ok(ToolboxResult {
        system: "GB 50010-2010 RC",
        input_echo: format!(
            "{} section b={:.0} h={:.0} mm; {} fc={:.1} ft={:.2} MPa, {} fy={:.0} MPa, stirrup fyv={:.0} MPa; As={:.0} As'={:.0} mm², Av/s={:.3} mm²/mm; N={:.1} kN, M={:.1} kN·m, V={:.1} kN, T={:.1} kN·m, punch Fl={:.1} kN, local Fl={:.1} kN; l0x={:.0} l0y={:.0} L={:.0} mm",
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
            input.t_knm,
            input.punch_fl_kn,
            input.local_fl_kn,
            input.l0x,
            input.l0y,
            input.length,
        ),
        rows,
        checks,
        warnings,
        material_status: conc.status,
        modified_coefficients: {
            let mut t2 = input.t2;
            let mut coeff = input.coeff;
            let mut m = crate::coefficient_registry::modified_markdown(
                "toolbox_t2",
                &T2Coefficients::provenance(),
                &t2.fields_mut()
                    .iter()
                    .map(|(k, v)| (*k, **v))
                    .collect::<Vec<_>>(),
            );
            m.push_str(&crate::coefficient_registry::modified_markdown(
                "gb50010",
                &gb50010::Coefficients::provenance(),
                &coeff
                    .fields_mut()
                    .iter()
                    .map(|(k, v)| (*k, **v))
                    .collect::<Vec<_>>(),
            ));
            m
        },
    })
}

#[cfg(test)]
#[path = "toolbox_tests.rs"]
mod tests;
