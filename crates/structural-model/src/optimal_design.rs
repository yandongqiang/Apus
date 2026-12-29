//! 0.18c Steel/SRC Optimal Design, suggestion level only.
//!
//! Locked disposition (yan, 2026-12-29): report-only.  This module
//! has **no write-back entry point** — it never mutates the model,
//! never assigns sections and never writes required reinforcement
//! back.  (The older F4 Section Optimization proposal/apply path in
//! [`crate::section_optimize`] is a separate, pre-existing feature;
//! this report does not call it.)  Suggestions are report text:
//! per steel member the governing utilisation, the area scale that
//! the area power-law prediction needs to reach the target ratio,
//! and the utilisation sensitivity to a ±δ change of a linear
//! capacity coefficient (ratio ∝ 1/coefficient, so a wrong partial
//! coefficient's effect is visible instead of silent).  SRC members
//! report required As/Av-s from the existing design mode plus the
//! same sensitivity.  Partial coefficients are passed through and
//! labelled in the report.

use design_codes::gb50017::Coefficients;
use design_codes::time_dependent::VerificationStatus;
use nx_i18n::trf;

use crate::app_state::{SolverBackend, compute_analysis};
use crate::edit_model::{EditModel, MemberId};
use crate::section_optimize::OptimizeSettings;

/// One steel member suggestion row (report text only).
#[derive(Debug, Clone, PartialEq)]
pub struct SteelOptimalRow {
    pub member: u32,
    pub section: String,
    pub grade: String,
    pub governing: String,
    pub ratio: f64,
    /// Area scale predicted to reach the target ratio:
    /// `(ratio / target)^(1/exponent)` (partial power-law model).
    pub suggested_area_scale: f64,
    /// Ratio if a linear capacity coefficient were δ higher.
    pub ratio_coef_up: f64,
    /// Ratio if a linear capacity coefficient were δ lower.
    pub ratio_coef_down: f64,
    pub suggestion: String,
}

/// One SRC member suggestion row (report text only).
#[derive(Debug, Clone, PartialEq)]
pub struct SrcOptimalRow {
    pub member: u32,
    pub section: String,
    pub governing: String,
    pub ratio: f64,
    pub as_bot_mm2: f64,
    pub as_top_mm2: f64,
    pub av_s: f64,
    pub ratio_coef_up: f64,
    pub ratio_coef_down: f64,
    pub suggestion: String,
}

/// The suggestion-level report.  Deliberately has no `apply`.
#[derive(Debug, Clone, PartialEq)]
pub struct OptimalReport {
    pub target_ratio: f64,
    pub sensitivity_delta: f64,
    pub exponent: f64,
    pub steel: Vec<SteelOptimalRow>,
    pub src: Vec<SrcOptimalRow>,
    /// Partial/unverified coefficients passed through, labelled.
    pub partial_coefficients: Vec<String>,
    /// User-modified coefficient marking (0.20a; empty at defaults).
    pub modified_coefficients: String,
    pub warnings: Vec<String>,
}

impl OptimalReport {
    pub fn summary(&self) -> String {
        trf!(
            "Optimal design (suggestion only, nothing written back): {} steel + {} SRC member(s), target ratio {:.2}, sensitivity ±{:.0}%",
            "优化设计（仅建议，未写回模型）：钢构件 {} 个 + SRC 构件 {} 个，目标应力比 {:.2}，敏感性 ±{:.0}%",
            self.steel.len(),
            self.src.len(),
            self.target_ratio,
            self.sensitivity_delta * 100.0
        )
    }

    pub fn report_markdown(&self) -> String {
        let mut s = String::new();
        s.push_str("# Steel/SRC Optimal Design — suggestion level (partial)\n\n");
        s.push_str(
            "**Report only: nothing in this report is written back to the model.** \
             Suggested area scales use the area power-law prediction \
             (ratio ∝ (A_old/A_new)^exponent, partial); sensitivity assumes a \
             linear capacity coefficient (ratio ∝ 1/coefficient). Re-run the \
             code check after any manual section change.\n\n",
        );
        s.push_str(&self.modified_coefficients);
        s.push_str(&format!(
            "Target ratio {:.3} · exponent {:.3} · sensitivity ±{:.1}%\n\n",
            self.target_ratio,
            self.exponent,
            self.sensitivity_delta * 100.0
        ));
        if !self.steel.is_empty() {
            s.push_str("## Steel members\n\n| Member | Section | Grade | Governing | Ratio | Suggested area scale | Ratio coef +δ | Ratio coef −δ | Suggestion |\n|---|---|---|---|---|---|---|---|---|\n");
            for r in &self.steel {
                s.push_str(&format!(
                    "| {} | {} | {} | {} | {:.3} | {:.3} | {:.3} | {:.3} | {} |\n",
                    r.member,
                    r.section,
                    r.grade,
                    r.governing,
                    r.ratio,
                    r.suggested_area_scale,
                    r.ratio_coef_up,
                    r.ratio_coef_down,
                    r.suggestion
                ));
            }
            s.push('\n');
        }
        if !self.src.is_empty() {
            s.push_str("## SRC members\n\n| Member | Section | Governing | Ratio | As req bot/top (mm²) | Av/s req | Ratio coef +δ | Ratio coef −δ | Suggestion |\n|---|---|---|---|---|---|---|---|---|\n");
            for r in &self.src {
                s.push_str(&format!(
                    "| {} | {} | {} | {:.3} | {:.0}/{:.0} | {:.3} | {:.3} | {:.3} | {} |\n",
                    r.member,
                    r.section,
                    r.governing,
                    r.ratio,
                    r.as_bot_mm2,
                    r.as_top_mm2,
                    r.av_s,
                    r.ratio_coef_up,
                    r.ratio_coef_down,
                    r.suggestion
                ));
            }
            s.push('\n');
        }
        if !self.partial_coefficients.is_empty() {
            s.push_str("## Partial coefficients passed through\n\n");
            for p in &self.partial_coefficients {
                s.push_str(&format!("- {p}\n"));
            }
            s.push('\n');
        }
        if !self.warnings.is_empty() {
            s.push_str("## Warnings\n\n");
            for w in &self.warnings {
                s.push_str(&format!("- {w}\n"));
            }
        }
        s
    }
}

/// Validate settings with named refusals (X4 disposition: illegal
/// input refuses, never silently clamps in the report path).
pub fn validate_settings(s: &OptimizeSettings) -> Result<(), String> {
    if !s.target_ratio.is_finite() || s.target_ratio <= 0.0 || s.target_ratio > 1.0 {
        return Err(trf!(
            "optimal design: target ratio {} out of range (0, 1] — fix it in Steel/SRC Optimal Design",
            "优化设计：目标应力比 {} 超出范围 (0, 1]——请在钢结构/SRC 优化设计中修正",
            s.target_ratio
        ));
    }
    if !s.sensitivity_delta.is_finite() || s.sensitivity_delta <= 0.0 || s.sensitivity_delta > 0.5 {
        return Err(trf!(
            "optimal design: sensitivity delta {} out of range (0, 0.5] — fix it in Steel/SRC Optimal Design",
            "优化设计：敏感性增量 {} 超出范围 (0, 0.5]——请在钢结构/SRC 优化设计中修正",
            s.sensitivity_delta
        ));
    }
    if !s.exponent.is_finite() || s.exponent < 0.2 || s.exponent > 3.0 {
        return Err(trf!(
            "optimal design: area exponent {} out of range [0.2, 3] — fix it in Steel/SRC Optimal Design",
            "优化设计：面积指数 {} 超出范围 [0.2, 3]——请在钢结构/SRC 优化设计中修正",
            s.exponent
        ));
    }
    Ok(())
}

/// Suggested area scale + sensitivity for one utilisation ratio.
/// Pure arithmetic, hand-checkable: scale = (ratio/target)^(1/exp),
/// ratio at coefficient ×(1±δ) is ratio/(1±δ).
pub fn suggestion_math(ratio: f64, s: &OptimizeSettings) -> (f64, f64, f64) {
    let scale = if ratio > 0.0 {
        (ratio / s.target_ratio).powf(1.0 / s.exponent)
    } else {
        0.0
    };
    (
        scale,
        ratio / (1.0 + s.sensitivity_delta),
        ratio / (1.0 - s.sensitivity_delta),
    )
}

fn suggestion_text(ratio: f64, scale: f64, target: f64) -> String {
    if ratio > 1.0 {
        trf!(
            "NG: increase section area by about {:.0}% (scale {:.2}) to reach target {:.2}, then re-check manually",
            "NG：截面面积约需增大 {:.0}%（倍率 {:.2}）以达到目标 {:.2}，然后手动复核",
            (scale - 1.0) * 100.0,
            scale,
            target
        )
    } else if scale < 0.85 {
        trf!(
            "utilisation low: area could shrink to about {:.0}% of current (scale {:.2}) at target {:.2} — manual change only",
            "利用率偏低：面积约可减至当前的 {:.0}%（倍率 {:.2}）达到目标 {:.2}——仅手动修改",
            scale * 100.0,
            scale,
            target
        )
    } else {
        trf!(
            "near target {:.2}: keep section (scale {:.2})",
            "接近目标 {:.2}：保持截面（倍率 {:.2}）",
            target,
            scale
        )
    }
}

/// Run the suggestion report.  Takes `&EditModel` — mutation is
/// impossible through this entry point by construction.
pub fn run_optimal_report(
    model: &EditModel,
    s: &OptimizeSettings,
) -> Result<OptimalReport, String> {
    let an = compute_analysis(model, SolverBackend::Auto)?;
    run_optimal_report_with(model, &an, s)
}

/// Same report reusing an existing analysis (GUI background job).
pub fn run_optimal_report_with(
    model: &EditModel,
    an: &crate::app_state::AnalysisResult,
    s: &OptimizeSettings,
) -> Result<OptimalReport, String> {
    validate_settings(s)?;
    let mut warnings = vec![trf!(
        "suggestion level only (partial): no section search, no write-back; area power-law and linear-coefficient sensitivity are approximations — re-run Steel Code Check / SRC Code Check after manual changes",
        "仅建议级（partial）：无截面搜索、无写回；面积幂律与线性系数敏感性均为近似——手动修改后请重跑钢结构/SRC 验算"
    )];

    // Steel rows from the GB 50017 check.
    let steel_res = crate::steel_design::run(model, an)?;
    let section_name = |member: u32| -> String {
        model
            .member(MemberId(member))
            .and_then(|m| m.section_id)
            .and_then(|sid| model.sections().iter().find(|x| x.id == sid))
            .map(|x| x.name.clone())
            .unwrap_or_else(|| "—".into())
    };
    let steel: Vec<SteelOptimalRow> = steel_res
        .members
        .iter()
        .map(|m| {
            let (scale, up, down) = suggestion_math(m.ratio, s);
            SteelOptimalRow {
                member: m.member,
                section: section_name(m.member),
                grade: m.grade.clone(),
                governing: m
                    .governing
                    .map(|k| format!("{} ({})", k.label(), k.clause()))
                    .unwrap_or_else(|| "—".into()),
                ratio: m.ratio,
                suggested_area_scale: scale,
                ratio_coef_up: up,
                ratio_coef_down: down,
                suggestion: suggestion_text(m.ratio, scale, s.target_ratio),
            }
        })
        .collect();
    warnings.extend(steel_res.warnings.iter().cloned());

    // SRC rows from the building design run, only when SRC members
    // are assigned (its run refuses without combinations; steel-only
    // models must not fail here).  A refusal is named, not hidden.
    let mut src = Vec::new();
    if !model.loads().building.src_members.is_empty() {
        match crate::building_design::run(model, an) {
            Ok(b) => {
                src = b
                    .src_members
                    .iter()
                    .map(|m| {
                        let (scale, up, down) = suggestion_math(m.ratio, s);
                        let mut text = suggestion_text(m.ratio, scale, s.target_ratio);
                        text.push_str(&trf!(
                            "; required As {:.0}/{:.0} mm², Av/s {:.3} (report only)",
                            "；需配筋 As {:.0}/{:.0} mm²，Av/s {:.3}（仅报告）",
                            m.required.as_bot,
                            m.required.as_top,
                            m.required.av_s
                        ));
                        SrcOptimalRow {
                            member: m.member,
                            section: m.section.clone(),
                            governing: m
                                .governing
                                .map(|k| k.label().to_string())
                                .unwrap_or_else(|| "—".into()),
                            ratio: m.ratio,
                            as_bot_mm2: m.required.as_bot,
                            as_top_mm2: m.required.as_top,
                            av_s: m.required.av_s,
                            ratio_coef_up: up,
                            ratio_coef_down: down,
                            suggestion: text,
                        }
                    })
                    .collect();
                warnings.extend(b.warnings.iter().cloned());
            }
            Err(e) => warnings.push(trf!(
                "SRC suggestion unavailable: {e}",
                "SRC 建议不可用：{e}"
            )),
        }
    }

    if steel.is_empty() && src.is_empty() {
        return Err(trf!(
            "optimal design: no steel or SRC members checked — assign steel sections / SRC members and design combinations first",
            "优化设计：没有可验算的钢构件或 SRC 构件——请先赋钢截面/SRC 构件并定义设计组合"
        ));
    }

    // Partial coefficients passed through and labelled (GB 50017
    // provenance table; SRC coefficients are all partial by the
    // building-design note).
    let mut partial_coefficients: Vec<String> = Coefficients::provenance()
        .into_iter()
        .filter(|p| {
            matches!(
                p.status,
                VerificationStatus::Partial | VerificationStatus::Unverified
            )
        })
        .map(|p| {
            format!(
                "{} {} = {} [{}] {}",
                p.key,
                p.label,
                p.default,
                match p.status {
                    VerificationStatus::Partial => "partial",
                    _ => "unverified",
                },
                p.source
            )
        })
        .collect();
    if !src.is_empty() {
        partial_coefficients.push(
            "SRC (JGJ 138 style) coefficients: all partial (secondary sources, GUI-editable in Building Design Coefficients)"
                .into(),
        );
    }

    Ok(OptimalReport {
        target_ratio: s.target_ratio,
        sensitivity_delta: s.sensitivity_delta,
        exponent: s.exponent,
        steel,
        src,
        partial_coefficients,
        modified_coefficients: {
            let mut steel_coeff = model.loads().steel.coeff;
            let mut src_coeff = model.loads().building.coeff_src;
            let mut m = crate::modified_coeff_markdown(
                "gb50017",
                &design_codes::gb50017::Coefficients::provenance(),
                steel_coeff.fields_mut(),
            );
            m.push_str(&crate::modified_coeff_markdown(
                "src_design",
                &design_codes::src_design::Coefficients::provenance(),
                src_coeff.fields_mut(),
            ));
            m
        },
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::result_file::model_fingerprint;

    #[test]
    fn suggestion_math_matches_hand_calc() {
        // Hand: ratio 1.20, target 0.90, exponent 1 → scale 4/3.
        // δ=0.10 → ratio/(1.1)=1.0909…, ratio/(0.9)=1.3333….
        let s = OptimizeSettings {
            target_ratio: 0.9,
            sensitivity_delta: 0.1,
            exponent: 1.0,
            ..Default::default()
        };
        let (scale, up, down) = suggestion_math(1.2, &s);
        assert!((scale - 4.0 / 3.0).abs() < 1e-12, "{scale}");
        assert!((up - 1.2 / 1.1).abs() < 1e-12, "{up}");
        assert!((down - 1.2 / 0.9).abs() < 1e-12, "{down}");
        // Sensitivity direction: higher coefficient → lower ratio.
        assert!(up < 1.2 && down > 1.2);
        // Exponent 2: scale = sqrt(4/3).
        let s2 = OptimizeSettings {
            exponent: 2.0,
            ..s.clone()
        };
        let (scale2, _, _) = suggestion_math(1.2, &s2);
        assert!((scale2 - (4.0f64 / 3.0).sqrt()).abs() < 1e-12);
        // Illegal settings refuse by name, never clamp.
        for bad in [
            OptimizeSettings {
                target_ratio: 0.0,
                ..s.clone()
            },
            OptimizeSettings {
                target_ratio: 1.5,
                ..s.clone()
            },
            OptimizeSettings {
                sensitivity_delta: 0.0,
                ..s.clone()
            },
            OptimizeSettings {
                exponent: f64::NAN,
                ..s.clone()
            },
        ] {
            let e = validate_settings(&bad).unwrap_err();
            assert!(
                e.contains("optimal design") || e.contains("优化设计"),
                "{e}"
            );
        }
    }

    #[test]
    fn report_matches_steel_check_and_never_mutates_model() {
        let m = crate::steel_design::steel_demo_frame();
        let before = model_fingerprint(&m).unwrap();
        let s = OptimizeSettings::default();
        let r = run_optimal_report(&m, &s).unwrap();
        // Negative benchmark: model bit-identical after the report
        // (no write-back entry point is exercised or exists here).
        assert_eq!(model_fingerprint(&m).unwrap(), before);
        assert!(!r.steel.is_empty());
        // Utilisation in the report equals the GB 50017 check's
        // governing ratio for the same member (independent path).
        let an = compute_analysis(&m, SolverBackend::Auto).unwrap();
        let chk = crate::steel_design::run(&m, &an).unwrap();
        for row in &r.steel {
            let mrow = chk.members.iter().find(|x| x.member == row.member).unwrap();
            assert!((row.ratio - mrow.ratio).abs() < 1e-12);
            let (scale, up, down) = suggestion_math(row.ratio, &s);
            assert!((row.suggested_area_scale - scale).abs() < 1e-12);
            assert!((row.ratio_coef_up - up).abs() < 1e-12);
            assert!((row.ratio_coef_down - down).abs() < 1e-12);
        }
        // Partial coefficients are passed through and labelled.
        assert!(
            r.partial_coefficients
                .iter()
                .all(|p| p.contains("partial") || p.contains("unverified"))
        );
        let md = r.report_markdown();
        assert!(md.contains("nothing in this report is written back"));
        assert!(md.contains("Partial coefficients passed through"));
    }
}
