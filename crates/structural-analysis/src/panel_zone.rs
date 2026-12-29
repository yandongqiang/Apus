//! Panel Zone 节点域剪切变形（Apus 0.17.0 PZ，partial）。
//!
//! 钢框架梁柱节点域（柱腹板区）在梁端弯矩形成的水平剪力下发生剪切
//! 畸变 γ，等效为串联在杆端转动自由度上的转动弹簧：
//!
//! ```text
//!   V_pz = G · A_v · γ        M = V_pz · h_p       θ_pz = c_r · γ
//!   K_θ  = G · A_v · h_p / c_r
//!   V_y  = c_y · F_y · A_v    M_y = V_y · h_p
//!   A_v  = c_a · d_c · (t_w + t_d)     h_p = d_b − t_fb
//! ```
//!
//! ## 公式来源与 partial 标注
//! 上式是节点域剪切变形的力学推导（τ=V/A_v、γ=τ/G、力偶 M=V·h_p），
//! A_v 取柱全高×腹板厚、h_p 取翼缘形心距是文献中常见的 panel-zone
//! spring 建模口径（Krawinkler 一脉），但未对照原文/规范条文核实，
//! 故整体标 partial：四系数（c_a/c_r/c_y/alpha）全部 GUI 可编辑，
//! provenance 见 [`coefficient_provenance`]，核销前不得当作已核实
//! 系数。未包含：柱轴力影响、翼缘/加劲肋屈服后贡献、双向弯矩、
//! 楼板组合作用、滞回卸载规则（骨架为单调双折线）。
//!
//! ## 与 MIDAS Civil「Panel Zone Effects」的区别（防混）
//! Civil 的 Panel Zone Effects 是**刚性偏置区**模型（柔性段缩短，
//! 结构变刚），没有节点域剪切弹簧。本模块默认是**剪切变形弹簧**
//! （串联附加柔度，结构变柔）。[`PanelZoneMode`] 三选一：
//! `ShearSpring`（默认，变柔）、`RigidOffset`（只用既有刚性偏置，
//! 变刚，不加弹簧）、`Combined`（叠加，可能重复计入节点区柔度，
//! 调用方必须具名警告）。半刚性端与节点域弹簧串联：柔度相加
//! （[`series_stiffness`]）。铰释放端无弯矩传递，应跳过并警告。
//!
//! ## 单位
//! SI 主接口：长度 m、应力 Pa、力 N、弯矩 N·m、刚度 N·m/rad。
//! 调用方负责换算（模型层 GUI 以 mm/MPa 录入时在边界换算）。

/// 节点域处理模式。默认剪切弹簧（结构变柔，明示）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PanelZoneMode {
    /// 节点域剪切弹簧串联进杆端（附加柔度，变柔）。默认。
    #[default]
    ShearSpring,
    /// 只用刚性偏置区（Civil 口径，柔性段缩短，变刚），不加弹簧。
    RigidOffset,
    /// 刚性偏置 + 剪切弹簧叠加；可能重复计入柔度，必须警告。
    Combined,
}

impl PanelZoneMode {
    /// 是否施加剪切弹簧。
    pub const fn applies_spring(self) -> bool {
        matches!(self, Self::ShearSpring | Self::Combined)
    }
    /// 模式具名警告（Combined 必有；其余 None，方向说明由 UI 明示）。
    pub const fn warning(self) -> Option<&'static str> {
        match self {
            Self::Combined => Some(
                "Panel Zone Combined: rigid offset + shear spring may double-count joint flexibility (partial)",
            ),
            _ => None,
        }
    }
    /// 稳定机器名（serde/AI/导出共用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ShearSpring => "shear_spring",
            Self::RigidOffset => "rigid_offset",
            Self::Combined => "combined",
        }
    }
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s {
            "shear_spring" => Some(Self::ShearSpring),
            "rigid_offset" => Some(Self::RigidOffset),
            "combined" => Some(Self::Combined),
            _ => None,
        }
    }
}

/// 节点域几何与材料输入（SI：m / Pa）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelZoneInput {
    /// 柱截面高度 d_c (m)
    pub column_depth: f64,
    /// 柱腹板厚度 t_w (m)
    pub column_web_thickness: f64,
    /// 柱翼缘厚度 t_cf (m)；当前公式未用，预留翼缘贡献硬化项
    pub column_flange_thickness: f64,
    /// 腹板补强板总厚度 t_d (m)，无则 0
    pub doubler_thickness: f64,
    /// 梁截面高度 d_b (m)
    pub beam_depth: f64,
    /// 梁翼缘厚度 t_fb (m)
    pub beam_flange_thickness: f64,
    /// 钢材剪切模量 G (Pa)
    pub shear_modulus: f64,
    /// 钢材屈服强度 F_y (Pa)
    pub yield_strength: f64,
}

/// 可编辑系数（partial，默认值依据见 [`coefficient_provenance`]）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelZoneCoefficients {
    /// c_a：剪切面积系数，默认 1.0（待核销）
    pub shear_area_factor: f64,
    /// c_r：畸变→附加转角折算系数，默认 1.0（待核销）
    pub rotation_factor: f64,
    /// c_y：剪切屈服系数，默认 0.6（待核销）
    pub shear_yield_factor: f64,
    /// alpha：屈服后切线刚度比，默认 0.03（待核销）
    pub post_yield_ratio: f64,
}

impl Default for PanelZoneCoefficients {
    fn default() -> Self {
        Self {
            shear_area_factor: 1.0,
            rotation_factor: 1.0,
            shear_yield_factor: 0.6,
            post_yield_ratio: 0.03,
        }
    }
}

/// 系数 provenance：(机器名, 默认值, 依据, 是否已核实)。
/// 四系数全部 partial（未核实），GUI/报告逐项标注。
pub fn coefficient_provenance() -> [(&'static str, f64, &'static str, bool); 4] {
    let d = PanelZoneCoefficients::default();
    [
        (
            "shear_area_factor",
            d.shear_area_factor,
            "A_v = c_a*d_c*(t_w+t_d), full column depth (partial, unverified)",
            false,
        ),
        (
            "rotation_factor",
            d.rotation_factor,
            "theta_pz = c_r*gamma, scissor-model caliber (partial, unverified)",
            false,
        ),
        (
            "shear_yield_factor",
            d.shear_yield_factor,
            "V_y = c_y*F_y*A_v, 0.6 magnitude (von Mises 0.577; clause unverified, partial)",
            false,
        ),
        (
            "post_yield_ratio",
            d.post_yield_ratio,
            "bilinear post-yield tangent ratio (partial, unverified)",
            false,
        ),
    ]
}

/// 节点域转动弹簧（双折线骨架，SI）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelZoneSpring {
    /// 弹性转动刚度 K_θ (N·m/rad)
    pub k_theta: f64,
    /// 屈服弯矩 M_y (N·m)
    pub m_yield: f64,
    /// 屈服转角 θ_y (rad)
    pub theta_yield: f64,
    /// 屈服后切线刚度比 alpha
    pub post_yield_ratio: f64,
    /// 剪切面积 A_v (m²)
    pub shear_area: f64,
    /// 力偶臂 h_p (m)
    pub lever_arm: f64,
    /// 屈服剪力 V_y (N)
    pub v_yield: f64,
}

/// 具名校验错误（字段名随行，调用方不得静默钳制）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelZoneError {
    /// 几何/材料输入非正或非有限（字段机器名）
    InvalidInput(&'static str),
    /// 系数非正（alpha 允许 0）或非有限（字段机器名）
    InvalidCoefficient(&'static str),
    /// 串联刚度表为空
    EmptySeries,
    /// 串联刚度非正或 NaN
    InvalidStiffness,
    /// 杆端下标越界（须 0/1）
    InvalidEnd(usize),
}

impl std::fmt::Display for PanelZoneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(field) => {
                write!(f, "panel zone input {field} must be finite and in range")
            }
            Self::InvalidCoefficient(field) => {
                write!(
                    f,
                    "panel zone coefficient {field} must be finite and in range (partial default)"
                )
            }
            Self::EmptySeries => write!(f, "panel zone series stiffness: empty list"),
            Self::InvalidStiffness => write!(f, "panel zone series stiffness: non-positive or NaN"),
            Self::InvalidEnd(e) => write!(f, "panel zone end {e} out of range (0 or 1)"),
        }
    }
}
impl std::error::Error for PanelZoneError {}

/// 计算节点域剪切弹簧。输入非法返回具名 Err，不静默钳制。
pub fn panel_zone_spring(
    input: &PanelZoneInput,
    coeff: &PanelZoneCoefficients,
) -> Result<PanelZoneSpring, PanelZoneError> {
    for (v, name) in [
        (input.column_depth, "column_depth"),
        (input.column_web_thickness, "column_web_thickness"),
        (input.beam_depth, "beam_depth"),
        (input.shear_modulus, "shear_modulus"),
        (input.yield_strength, "yield_strength"),
    ] {
        if !v.is_finite() || v <= 0.0 {
            return Err(PanelZoneError::InvalidInput(name));
        }
    }
    for (v, name) in [
        (input.column_flange_thickness, "column_flange_thickness"),
        (input.doubler_thickness, "doubler_thickness"),
        (input.beam_flange_thickness, "beam_flange_thickness"),
    ] {
        if !v.is_finite() || v < 0.0 {
            return Err(PanelZoneError::InvalidInput(name));
        }
    }
    if input.beam_flange_thickness >= input.beam_depth {
        return Err(PanelZoneError::InvalidInput("beam_flange_thickness"));
    }
    for (v, name) in [
        (coeff.shear_area_factor, "shear_area_factor"),
        (coeff.rotation_factor, "rotation_factor"),
        (coeff.shear_yield_factor, "shear_yield_factor"),
    ] {
        if !v.is_finite() || v <= 0.0 {
            return Err(PanelZoneError::InvalidCoefficient(name));
        }
    }
    if !coeff.post_yield_ratio.is_finite() || coeff.post_yield_ratio < 0.0 {
        return Err(PanelZoneError::InvalidCoefficient("post_yield_ratio"));
    }
    let shear_area = coeff.shear_area_factor
        * input.column_depth
        * (input.column_web_thickness + input.doubler_thickness);
    let lever_arm = input.beam_depth - input.beam_flange_thickness;
    let k_theta = input.shear_modulus * shear_area * lever_arm / coeff.rotation_factor;
    let v_yield = coeff.shear_yield_factor * input.yield_strength * shear_area;
    let m_yield = v_yield * lever_arm;
    Ok(PanelZoneSpring {
        k_theta,
        m_yield,
        theta_yield: m_yield / k_theta,
        post_yield_ratio: coeff.post_yield_ratio,
        shear_area,
        lever_arm,
        v_yield,
    })
}

impl PanelZoneSpring {
    /// 弹性柔度 1/K_θ (rad/(N·m))。
    pub fn flexibility(&self) -> f64 {
        1.0 / self.k_theta
    }
    /// 双折线骨架弯矩（单调加载，无滞回历史，partial）。
    pub fn moment_at(&self, theta: f64) -> f64 {
        let a = theta.abs();
        let m = if a <= self.theta_yield {
            self.k_theta * a
        } else {
            self.m_yield + self.post_yield_ratio * self.k_theta * (a - self.theta_yield)
        };
        m.copysign(theta)
    }
    /// 切线刚度（双折线）。
    pub fn tangent_stiffness(&self, theta: f64) -> f64 {
        if theta.abs() <= self.theta_yield {
            self.k_theta
        } else {
            self.post_yield_ratio * self.k_theta
        }
    }
}

/// 串联刚度 1/K = Σ 1/K_i。∞（刚性）柔度为 0；空表/非正/NaN 具名 Err
/// （旧草案空表返回 ∞ 的静默路径已封）。
pub fn series_stiffness(stiffnesses: &[f64]) -> Result<f64, PanelZoneError> {
    if stiffnesses.is_empty() {
        return Err(PanelZoneError::EmptySeries);
    }
    let mut flex = 0.0;
    for &k in stiffnesses {
        if k.is_nan() || k <= 0.0 {
            return Err(PanelZoneError::InvalidStiffness);
        }
        flex += 1.0 / k; // 1/∞ = 0
    }
    Ok(1.0 / flex)
}

/// 把节点域柔度叠加进杆端转动柔度矩阵（2×2）。end 须 0/1，越界 Err。
/// 铰释放端不要调用（无弯矩传递，调用方具名警告）。
pub fn add_to_end_flexibility(
    flex: &mut [[f64; 2]; 2],
    end: usize,
    spring: &PanelZoneSpring,
) -> Result<(), PanelZoneError> {
    if end >= 2 {
        return Err(PanelZoneError::InvalidEnd(end));
    }
    flex[end][end] += spring.flexibility();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input() -> PanelZoneInput {
        // 手算：柱 H400×12 腹板，梁 H500 翼缘 16mm，Q355，SI。
        // G = 206e9/2.6 = 79.230769 GPa。
        PanelZoneInput {
            column_depth: 0.400,
            column_web_thickness: 0.012,
            column_flange_thickness: 0.020,
            doubler_thickness: 0.0,
            beam_depth: 0.500,
            beam_flange_thickness: 0.016,
            shear_modulus: 206.0e9 / 2.6,
            yield_strength: 355.0e6,
        }
    }

    #[test]
    fn hand_calculation_benchmark_si() {
        // A_v=0.0048 m², h_p=0.484 m
        // K_θ=79.230769e9*0.0048*0.484=184.0689e6 N·m/rad
        // V_y=0.6*355e6*0.0048=1.0224e6 N, M_y=494841.6 N·m
        // θ_y=0.0026883 rad
        let s = panel_zone_spring(&sample_input(), &PanelZoneCoefficients::default()).unwrap();
        assert!((s.shear_area - 0.0048).abs() < 1e-12);
        assert!((s.lever_arm - 0.484).abs() < 1e-12);
        assert!(
            (s.k_theta - 184_068_900.0).abs() / 184_068_900.0 < 1e-4,
            "K={}",
            s.k_theta
        );
        assert!((s.v_yield - 1_022_400.0).abs() < 1e-3);
        assert!((s.m_yield - 494_841.6).abs() < 1e-3);
        assert!((s.theta_yield - 0.0026883).abs() < 1e-6);
    }

    #[test]
    fn doubler_plate_scales() {
        let mut input = sample_input();
        input.doubler_thickness = 0.012;
        let s = panel_zone_spring(&input, &PanelZoneCoefficients::default()).unwrap();
        assert!((s.k_theta - 2.0 * 184_068_900.0).abs() / s.k_theta < 1e-4);
        assert!((s.theta_yield - 0.0026883).abs() < 1e-6);
    }

    #[test]
    fn bilinear_skeleton() {
        let s = panel_zone_spring(&sample_input(), &PanelZoneCoefficients::default()).unwrap();
        assert!((s.moment_at(s.theta_yield / 2.0) - s.m_yield / 2.0).abs() < 1e-6);
        assert!((s.moment_at(2.0 * s.theta_yield) - 1.03 * s.m_yield).abs() < 1e-6);
        assert!((s.moment_at(-2.0 * s.theta_yield) + 1.03 * s.m_yield).abs() < 1e-6);
        assert_eq!(s.tangent_stiffness(0.0), s.k_theta);
        assert!((s.tangent_stiffness(2.0 * s.theta_yield) - 0.03 * s.k_theta).abs() < 1e-3);
    }

    #[test]
    fn series_with_semi_rigid_end() {
        // K_pz=184.0689e6 与 K_semi=50e6 串联 → 39.3194e6
        let k = series_stiffness(&[184_068_923.0, 50_000_000.0]).unwrap();
        assert!((k - 39_319_400.0).abs() / 39_319_400.0 < 1e-4, "K={k}");
        assert!(
            (series_stiffness(&[184_068_923.0, f64::INFINITY]).unwrap() - 184_068_923.0).abs()
                < 1.0
        );
    }

    #[test]
    fn series_empty_and_invalid_rejected() {
        assert_eq!(series_stiffness(&[]), Err(PanelZoneError::EmptySeries));
        assert_eq!(
            series_stiffness(&[0.0]),
            Err(PanelZoneError::InvalidStiffness)
        );
        assert_eq!(
            series_stiffness(&[f64::NAN]),
            Err(PanelZoneError::InvalidStiffness)
        );
        assert_eq!(
            series_stiffness(&[-1.0]),
            Err(PanelZoneError::InvalidStiffness)
        );
    }

    #[test]
    fn flexibility_superposition_and_end_check() {
        let s = panel_zone_spring(&sample_input(), &PanelZoneCoefficients::default()).unwrap();
        assert!((s.flexibility() - 5.4327e-9).abs() / 5.4327e-9 < 1e-4);
        let mut flex = [[1.0e-8, -5.0e-9], [-5.0e-9, 1.0e-8]];
        add_to_end_flexibility(&mut flex, 0, &s).unwrap();
        assert!((flex[0][0] - (1.0e-8 + s.flexibility())).abs() < 1e-18);
        assert_eq!(flex[1][1], 1.0e-8);
        assert_eq!(
            add_to_end_flexibility(&mut flex, 2, &s),
            Err(PanelZoneError::InvalidEnd(2))
        );
    }

    #[test]
    fn coefficients_are_editable() {
        let coeff = PanelZoneCoefficients {
            shear_yield_factor: 0.577,
            rotation_factor: 2.0,
            ..Default::default()
        };
        let s = panel_zone_spring(&sample_input(), &coeff).unwrap();
        assert!((s.v_yield - 0.577 * 355.0e6 * 0.0048).abs() < 1e-3);
        assert!((s.k_theta - 184_068_900.0 / 2.0).abs() / s.k_theta < 1e-4);
    }

    #[test]
    fn invalid_inputs_named() {
        let coeff = PanelZoneCoefficients::default();
        let mut bad = sample_input();
        bad.column_web_thickness = 0.0;
        assert_eq!(
            panel_zone_spring(&bad, &coeff),
            Err(PanelZoneError::InvalidInput("column_web_thickness"))
        );
        bad = sample_input();
        bad.beam_flange_thickness = 0.500;
        assert_eq!(
            panel_zone_spring(&bad, &coeff),
            Err(PanelZoneError::InvalidInput("beam_flange_thickness"))
        );
        bad = sample_input();
        bad.shear_modulus = f64::NAN;
        assert_eq!(
            panel_zone_spring(&bad, &coeff),
            Err(PanelZoneError::InvalidInput("shear_modulus"))
        );
        let bad_coeff = PanelZoneCoefficients {
            shear_area_factor: 0.0,
            ..Default::default()
        };
        assert_eq!(
            panel_zone_spring(&sample_input(), &bad_coeff),
            Err(PanelZoneError::InvalidCoefficient("shear_area_factor"))
        );
        let bad_alpha = PanelZoneCoefficients {
            post_yield_ratio: -0.1,
            ..Default::default()
        };
        assert_eq!(
            panel_zone_spring(&sample_input(), &bad_alpha),
            Err(PanelZoneError::InvalidCoefficient("post_yield_ratio"))
        );
    }

    #[test]
    fn mode_default_and_combined_warning() {
        assert_eq!(PanelZoneMode::default(), PanelZoneMode::ShearSpring);
        assert!(PanelZoneMode::ShearSpring.applies_spring());
        assert!(!PanelZoneMode::RigidOffset.applies_spring());
        assert!(PanelZoneMode::Combined.applies_spring());
        assert!(PanelZoneMode::Combined.warning().is_some());
        assert!(PanelZoneMode::ShearSpring.warning().is_none());
        for m in [
            PanelZoneMode::ShearSpring,
            PanelZoneMode::RigidOffset,
            PanelZoneMode::Combined,
        ] {
            assert_eq!(PanelZoneMode::from_str_name(m.as_str()), Some(m));
        }
    }

    #[test]
    fn provenance_all_partial() {
        let p = coefficient_provenance();
        assert_eq!(p.len(), 4);
        assert!(p.iter().all(|(_, _, _, verified)| !verified));
        let d = PanelZoneCoefficients::default();
        assert_eq!(p[0].1, d.shear_area_factor);
        assert_eq!(p[2].1, d.shear_yield_factor);
    }
}
