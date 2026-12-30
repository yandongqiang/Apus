//! JTG D60-2015 (公路桥涵设计通用规范) helpers.  Units: kN, m, Hz.
//!
//! Every code value is carried in [`Params`] (its `Default` is the
//! code value) so callers can let the user override each one; the free
//! functions use the defaults.
//!
//! Moved from `structural_analysis::moving::jtg_d60` in the crate-restructure
//! round; content unchanged.

use crate::time_dependent::{ParamInfo, VerificationStatus};

/// Highway load class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighwayClass {
    /// 公路-I级.
    I,
    /// 公路-II级 (`class_ii_ratio` × 公路-I级, 0.75 by default).
    II,
}

/// User-editable JTG D60 moving-load values (defaults = code values).
#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    /// Uniform lane load qk of 公路-I级 (kN/m).
    pub qk: f64,
    /// Pk (kN) for L0 ≤ `pk_span_lo`.
    pub pk_lo: f64,
    /// Pk (kN) for L0 ≥ `pk_span_hi`.
    pub pk_hi: f64,
    /// Lower span breakpoint of Pk (m).
    pub pk_span_lo: f64,
    /// Upper span breakpoint of Pk (m); linear in between (= 2(L0+130)
    /// with the code values).
    pub pk_span_hi: f64,
    /// 公路-II级 / 公路-I级 ratio of qk and Pk.
    pub class_ii_ratio: f64,
    /// Multiplier on Pk for shear effects.
    pub pk_shear_factor: f64,
    /// Transverse multi-lane factors ξk for k = 1..8 loaded lanes.
    pub lane_factors: [f64; 8],
    /// Longitudinal reduction: `(L0 lower bound m, factor)` ascending;
    /// 1.0 below the first bound.
    pub longitudinal: Vec<(f64, f64)>,
    /// Impact μ = `mu_a`·ln f − `mu_b` for `mu_f_lo` ≤ f ≤ `mu_f_hi`.
    pub mu_a: f64,
    /// See `mu_a`.
    pub mu_b: f64,
    /// Lower frequency bound (Hz).
    pub mu_f_lo: f64,
    /// Upper frequency bound (Hz).
    pub mu_f_hi: f64,
    /// μ below `mu_f_lo`.
    pub mu_lo: f64,
    /// μ above `mu_f_hi`.
    pub mu_hi: f64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            qk: 10.5,
            pk_lo: 270.0,
            pk_hi: 360.0,
            pk_span_lo: 5.0,
            pk_span_hi: 50.0,
            class_ii_ratio: 0.75,
            pk_shear_factor: 1.2,
            lane_factors: LANE_FACTORS,
            longitudinal: vec![
                (150.0, 0.97),
                (400.0, 0.96),
                (600.0, 0.95),
                (800.0, 0.94),
                (1000.0, 0.93),
            ],
            mu_a: 0.1767,
            mu_b: 0.0157,
            mu_f_lo: 1.5,
            mu_f_hi: 14.0,
            mu_lo: 0.05,
            mu_hi: 0.45,
        }
    }
}

impl Params {
    /// Provenance of every editable value (0.20a census: this set
    /// previously had editable fields but no provenance table).
    /// Lane/longitudinal table entries are expanded per row.
    pub fn provenance() -> Vec<ParamInfo> {
        use VerificationStatus::Verified;
        let d = Params::default();
        let p = |key, label, unit, default, status, source| ParamInfo {
            key,
            label,
            unit,
            default,
            status,
            source,
        };
        const S431: &str =
            "JTG D60-2015 §4.3.1(4) Table 4.3.1-2 — verified MoT official PDF 2026-12-30";
        const S432: &str = "JTG D60-2015 §4.3.2 Eq. (4.3.2) — verified MoT official PDF 2026-12-30";
        let mut v = vec![
            p(
                "qk",
                "车道荷载 qk（公路-I级）",
                "kN/m",
                d.qk,
                Verified,
                S431,
            ),
            p(
                "pk_lo",
                "集中荷载 Pk（L0≤下限）",
                "kN",
                d.pk_lo,
                Verified,
                S431,
            ),
            p(
                "pk_hi",
                "集中荷载 Pk（L0≥上限）",
                "kN",
                d.pk_hi,
                Verified,
                S431,
            ),
            p(
                "pk_span_lo",
                "Pk 跨径下限",
                "m",
                d.pk_span_lo,
                Verified,
                S431,
            ),
            p(
                "pk_span_hi",
                "Pk 跨径上限",
                "m",
                d.pk_span_hi,
                Verified,
                S431,
            ),
            p(
                "class_ii_ratio",
                "公路-II级/公路-I级 比值",
                "",
                d.class_ii_ratio,
                Verified,
                "JTG D60-2015 §4.3.1(4) class-II = 0.75 x class-I — verified 2026-12-30",
            ),
            p(
                "pk_shear_factor",
                "剪力效应 Pk 放大系数",
                "",
                d.pk_shear_factor,
                Verified,
                "JTG D60-2015 §4.3.1(4) 1.2Pk for shear — verified 2026-12-30",
            ),
            p("mu_a", "冲击系数 μ 公式系数 a", "", d.mu_a, Verified, S432),
            p("mu_b", "冲击系数 μ 公式系数 b", "", d.mu_b, Verified, S432),
            p(
                "mu_f_lo",
                "冲击系数频率下限",
                "Hz",
                d.mu_f_lo,
                Verified,
                S432,
            ),
            p(
                "mu_f_hi",
                "冲击系数频率上限",
                "Hz",
                d.mu_f_hi,
                Verified,
                S432,
            ),
            p("mu_lo", "冲击系数 μ（低频）", "", d.mu_lo, Verified, S432),
            p("mu_hi", "冲击系数 μ（高频）", "", d.mu_hi, Verified, S432),
        ];
        const LANE_KEYS: [&str; 8] = [
            "lane_factor_1",
            "lane_factor_2",
            "lane_factor_3",
            "lane_factor_4",
            "lane_factor_5",
            "lane_factor_6",
            "lane_factor_7",
            "lane_factor_8",
        ];
        const LANE_LABELS: [&str; 8] = [
            "横向车道布载系数 ξ1",
            "横向车道布载系数 ξ2",
            "横向车道布载系数 ξ3",
            "横向车道布载系数 ξ4",
            "横向车道布载系数 ξ5",
            "横向车道布载系数 ξ6",
            "横向车道布载系数 ξ7",
            "横向车道布载系数 ξ8",
        ];
        for i in 0..8 {
            v.push(p(
                LANE_KEYS[i],
                LANE_LABELS[i],
                "",
                d.lane_factors[i],
                Verified,
                "JTG D60-2015 Table 4.3.1-5 — verified MoT official PDF 2026-12-30",
            ));
        }
        const LONG_KEYS: [&str; 5] = [
            "longitudinal_150",
            "longitudinal_400",
            "longitudinal_600",
            "longitudinal_800",
            "longitudinal_1000",
        ];
        const LONG_LABELS: [&str; 5] = [
            "纵向折减系数（L0≥150 m）",
            "纵向折减系数（L0≥400 m）",
            "纵向折减系数（L0≥600 m）",
            "纵向折减系数（L0≥800 m）",
            "纵向折减系数（L0≥1000 m）",
        ];
        for i in 0..5 {
            v.push(p(
                LONG_KEYS[i],
                LONG_LABELS[i],
                "",
                d.longitudinal[i].1,
                Verified,
                "JTG D60-2015 Table 4.3.1-6 — verified MoT official PDF 2026-12-30",
            ));
        }
        v
    }
    /// Lane load `(qk kN/m, Pk kN)` for the computed span `l0` (m).
    pub fn lane_load(&self, class: HighwayClass, l0: f64) -> (f64, f64) {
        let pk = if l0 <= self.pk_span_lo {
            self.pk_lo
        } else if l0 >= self.pk_span_hi {
            self.pk_hi
        } else {
            let t = (l0 - self.pk_span_lo) / (self.pk_span_hi - self.pk_span_lo);
            self.pk_lo + t * (self.pk_hi - self.pk_lo)
        };
        let f = match class {
            HighwayClass::I => 1.0,
            HighwayClass::II => self.class_ii_ratio,
        };
        (self.qk * f, pk * f)
    }

    /// Longitudinal reduction factor for the span `l0` (m).
    pub fn longitudinal_factor(&self, l0: f64) -> f64 {
        let mut f = 1.0;
        for &(lo, v) in &self.longitudinal {
            if l0 >= lo {
                f = v;
            }
        }
        f
    }

    /// Impact factor μ of the fundamental frequency `f` (Hz).
    pub fn impact_factor(&self, f: f64) -> f64 {
        if f < self.mu_f_lo {
            self.mu_lo
        } else if f <= self.mu_f_hi {
            self.mu_a * f.ln() - self.mu_b
        } else {
            self.mu_hi
        }
    }

    /// Problems with user-edited values (empty = OK).
    pub fn validate(&self) -> Vec<String> {
        let mut e = Vec::new();
        let pos = |v: f64| v.is_finite() && v > 0.0;
        if !pos(self.qk) || !pos(self.pk_lo) || !pos(self.pk_hi) {
            e.push("qk and Pk must be positive".into());
        }
        if !(self.pk_span_hi > self.pk_span_lo && self.pk_span_lo >= 0.0) {
            e.push("Pk span breakpoints: need 0 ≤ lower < upper".into());
        }
        if !pos(self.class_ii_ratio) || !pos(self.pk_shear_factor) {
            e.push("Class II ratio and shear factor must be positive".into());
        }
        if self.lane_factors.iter().any(|v| !v.is_finite() || *v < 0.0) {
            e.push("multi-lane factors must be ≥ 0".into());
        }
        if self.longitudinal.windows(2).any(|w| w[1].0 <= w[0].0)
            || self.longitudinal.iter().any(|p| !pos(p.1))
        {
            e.push("longitudinal table: spans strictly ascending, factors > 0".into());
        }
        if !(self.mu_f_hi > self.mu_f_lo && self.mu_f_lo > 0.0) {
            e.push("impact factor frequency bounds: need 0 < lower < upper".into());
        }
        e
    }
}

/// Lane load `(qk kN/m, Pk kN)` for the computed span `l0` (m),
/// §4.3.1-4: qk = 10.5; Pk = 270 (l0 ≤ 5), 360 (l0 ≥ 50), linear
/// between (= 2(l0 + 130)); 公路-II级 = 0.75 ×.
pub fn lane_load(class: HighwayClass, l0: f64) -> (f64, f64) {
    Params::default().lane_load(class, l0)
}

/// Shear-effect multiplier on Pk (§4.3.1-4).
pub const PK_SHEAR_FACTOR: f64 = 1.2;

/// Standard 550 kN vehicle (车辆荷载): `(offset from front axle m, axle load kN)`.
pub const STANDARD_TRUCK: [(f64, f64); 5] = [
    (0.0, 30.0),
    (3.0, 120.0),
    (4.4, 120.0),
    (11.4, 140.0),
    (12.8, 140.0),
];

/// Transverse multi-lane factors (横向车道布载系数), k = 1..8.
pub const LANE_FACTORS: [f64; 8] = [1.20, 1.00, 0.78, 0.67, 0.60, 0.55, 0.52, 0.50];

/// Longitudinal reduction factor (纵向折减系数) for the span `l0` (m).
pub fn longitudinal_factor(l0: f64) -> f64 {
    Params::default().longitudinal_factor(l0)
}

/// Impact factor μ of the fundamental frequency `f` (Hz), §4.3.2.
pub fn impact_factor(f: f64) -> f64 {
    Params::default().impact_factor(f)
}

#[cfg(test)]
mod jtg_verification_benchmarks {
    use super::*;

    /// Comparison benchmark vs JTG D60-2015 official text (MoT PDF,
    /// verified 2026-12-30): §4.3.1 lane load / Tables 4.3.1-5/6,
    /// §4.3.2 impact, Table 4.3.1-3 standard vehicle.
    #[test]
    fn d60_tables_match_standard() {
        let (qk, pk) = lane_load(HighwayClass::I, 5.0);
        assert_eq!((qk, pk), (10.5, 270.0));
        assert_eq!(lane_load(HighwayClass::I, 20.0).1, 300.0); // 2(20+130)
        assert_eq!(lane_load(HighwayClass::I, 50.0).1, 360.0);
        assert_eq!(lane_load(HighwayClass::II, 50.0), (7.875, 270.0));
        assert_eq!(PK_SHEAR_FACTOR, 1.2);
        assert_eq!(
            LANE_FACTORS,
            [1.20, 1.00, 0.78, 0.67, 0.60, 0.55, 0.52, 0.50]
        );
        assert_eq!(longitudinal_factor(200.0), 0.97);
        assert_eq!(longitudinal_factor(500.0), 0.96);
        assert_eq!(longitudinal_factor(700.0), 0.95);
        assert_eq!(longitudinal_factor(900.0), 0.94);
        assert_eq!(longitudinal_factor(1200.0), 0.93);
        assert_eq!(impact_factor(1.0), 0.05);
        assert!((impact_factor(5.0) - (0.1767 * 5.0_f64.ln() - 0.0157)).abs() < 1e-12);
        assert_eq!(impact_factor(20.0), 0.45);
        let total: f64 = STANDARD_TRUCK.iter().map(|a| a.1).sum();
        assert_eq!(total, 550.0);
        assert_eq!(STANDARD_TRUCK[4].0, 12.8);
    }
}
