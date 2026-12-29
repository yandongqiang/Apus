//! Panel Zone Effects 数据层（0.17.0 PZ，partial）。
//!
//! 模式三选一（默认剪切弹簧，变柔明示；刚性偏置变刚；叠加警告），
//! 四系数 GUI 可编辑带 provenance（全 partial），指定按构件端+轴。
//! 求解接入：`EditModel::to_frame_model_for_case` 把剪切弹簧与杆端
//! 半刚性弹簧串联合成有效 `EndFixity::Spring`；铰端跳过具名警告；
//! 非线性骨架（屈服/屈服后）本轮只报告不进非线性求解（partial）。
//! 单位 SI：m / Pa。

use nx_i18n::trf;
use serde::{Deserialize, Serialize};
use structural_analysis::{
    EndFixity, PanelZoneCoefficients, PanelZoneInput, PanelZoneMode, PanelZoneSpring,
    panel_zone_spring, series_stiffness,
};

/// 模式（serde 镜像分析层枚举）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PanelZoneModeData {
    #[default]
    ShearSpring,
    RigidOffset,
    Combined,
}
impl PanelZoneModeData {
    pub const ALL: [Self; 3] = [Self::ShearSpring, Self::RigidOffset, Self::Combined];
    pub fn to_solver(self) -> PanelZoneMode {
        match self {
            Self::ShearSpring => PanelZoneMode::ShearSpring,
            Self::RigidOffset => PanelZoneMode::RigidOffset,
            Self::Combined => PanelZoneMode::Combined,
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::ShearSpring => "Shear spring (softening)",
            Self::RigidOffset => "Rigid offset (stiffening)",
            Self::Combined => "Combined (warning)",
        }
    }
}

/// 作用端。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PanelZoneEnd {
    #[default]
    Start,
    End,
    Both,
}
impl PanelZoneEnd {
    pub const ALL: [Self; 3] = [Self::Start, Self::End, Self::Both];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Start => "i end",
            Self::End => "j end",
            Self::Both => "Both ends",
        }
    }
    pub fn ends(self) -> &'static [usize] {
        match self {
            Self::Start => &[0],
            Self::End => &[1],
            Self::Both => &[0, 1],
        }
    }
}

/// 作用转动轴（局部）。强轴弯曲通常 ry（预应力偏心 z 向口径一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PanelZoneAxis {
    #[default]
    Ry,
    Rz,
}
impl PanelZoneAxis {
    pub const ALL: [Self; 2] = [Self::Ry, Self::Rz];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ry => "ry",
            Self::Rz => "rz",
        }
    }
    /// releases 数组内偏移（rx=0, ry=1, rz=2）。
    pub const fn offset(self) -> usize {
        match self {
            Self::Ry => 1,
            Self::Rz => 2,
        }
    }
}

/// 四系数（GUI 可编辑，partial，Reset 回默认）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PanelZoneCoefficientsData {
    pub shear_area_factor: f64,
    pub rotation_factor: f64,
    pub shear_yield_factor: f64,
    pub post_yield_ratio: f64,
}
impl Default for PanelZoneCoefficientsData {
    fn default() -> Self {
        let d = PanelZoneCoefficients::default();
        Self {
            shear_area_factor: d.shear_area_factor,
            rotation_factor: d.rotation_factor,
            shear_yield_factor: d.shear_yield_factor,
            post_yield_ratio: d.post_yield_ratio,
        }
    }
}
impl PanelZoneCoefficientsData {
    pub fn to_solver(self) -> PanelZoneCoefficients {
        PanelZoneCoefficients {
            shear_area_factor: self.shear_area_factor,
            rotation_factor: self.rotation_factor,
            shear_yield_factor: self.shear_yield_factor,
            post_yield_ratio: self.post_yield_ratio,
        }
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// 一条节点域指定（构件端）。几何/材料 SI。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PanelZoneAssignment {
    pub member: u32,
    #[serde(default)]
    pub end: PanelZoneEnd,
    #[serde(default)]
    pub axis: PanelZoneAxis,
    pub column_depth: f64,
    pub column_web_thickness: f64,
    #[serde(default)]
    pub column_flange_thickness: f64,
    #[serde(default)]
    pub doubler_thickness: f64,
    pub beam_depth: f64,
    pub beam_flange_thickness: f64,
    pub shear_modulus: f64,
    pub yield_strength: f64,
}
impl PanelZoneAssignment {
    pub fn input(&self) -> PanelZoneInput {
        PanelZoneInput {
            column_depth: self.column_depth,
            column_web_thickness: self.column_web_thickness,
            column_flange_thickness: self.column_flange_thickness,
            doubler_thickness: self.doubler_thickness,
            beam_depth: self.beam_depth,
            beam_flange_thickness: self.beam_flange_thickness,
            shear_modulus: self.shear_modulus,
            yield_strength: self.yield_strength,
        }
    }
    /// 典型钢框架默认值（柱 H400×12、梁 H500×16、Q355），GUI 起点。
    pub fn typical(member: u32) -> Self {
        Self {
            member,
            end: PanelZoneEnd::Both,
            axis: PanelZoneAxis::Ry,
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
}

/// Panel Zone 全部数据（additive serde，旧文件默认空）。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PanelZoneData {
    #[serde(default, skip_serializing_if = "is_default_mode")]
    pub mode: PanelZoneModeData,
    #[serde(default, skip_serializing_if = "PanelZoneCoefficientsData::is_default")]
    pub coefficients: PanelZoneCoefficientsData,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assignments: Vec<PanelZoneAssignment>,
}
fn is_default_mode(m: &PanelZoneModeData) -> bool {
    *m == PanelZoneModeData::default()
}
impl PanelZoneData {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn is_empty(&self) -> bool {
        self.assignments.is_empty()
    }
    pub fn remove_member(&mut self, m: u32) {
        self.assignments.retain(|a| a.member != m);
    }
    /// 校验：悬空构件、重复指定（同构件端轴重叠）、输入/系数具名拒绝。
    pub fn validate(&self, members: &[u32]) -> Result<(), String> {
        let coeff = self.coefficients.to_solver();
        let mut seen: Vec<(u32, usize, PanelZoneAxis)> = Vec::new();
        for a in &self.assignments {
            if !members.contains(&a.member) {
                return Err(trf!(
                    "panel zone: element {} does not exist",
                    "节点域：单元 {} 不存在",
                    a.member
                ));
            }
            panel_zone_spring(&a.input(), &coeff)
                .map_err(|e| trf!("panel zone element {}: {e}", "节点域单元 {}：{e}", a.member))?;
            for &end in a.end.ends() {
                let key = (a.member, end, a.axis);
                if seen.contains(&key) {
                    return Err(trf!(
                        "panel zone: duplicate assignment on element {} end {} {}",
                        "节点域：单元 {} {} 端 {} 重复指定",
                        a.member,
                        end,
                        a.axis.label()
                    ));
                }
                seen.push(key);
            }
        }
        Ok(())
    }
    /// 某构件指定算得的弹簧（报告/GUI 预览）。
    pub fn spring_of(&self, a: &PanelZoneAssignment) -> Result<PanelZoneSpring, String> {
        panel_zone_spring(&a.input(), &self.coefficients.to_solver()).map_err(|e| e.to_string())
    }
    /// 把本构件的节点域弹簧串联进杆端 fixity，返回 (有效 fixity, 警告)。
    /// RigidOffset 模式不加弹簧；铰端跳过警告；Combined 警告。
    pub fn effective_releases(
        &self,
        member: u32,
        releases: [EndFixity; 6],
    ) -> Result<([EndFixity; 6], Vec<String>), String> {
        let mut out = releases;
        let mut warnings = Vec::new();
        let mine: Vec<&PanelZoneAssignment> = self
            .assignments
            .iter()
            .filter(|a| a.member == member)
            .collect();
        if mine.is_empty() {
            return Ok((out, warnings));
        }
        if let Some(w) = self.mode.to_solver().warning() {
            warnings.push(w.to_string());
        }
        if !self.mode.to_solver().applies_spring() {
            return Ok((out, warnings));
        }
        for a in mine {
            let spring = self.spring_of(a)?;
            for &end in a.end.ends() {
                let slot = end * 3 + a.axis.offset();
                match out[slot] {
                    EndFixity::Pin => warnings.push(trf!(
                        "panel zone element {} end {} {}: pinned end skipped (no moment transfer)",
                        "节点域单元 {} {} 端 {}：铰端跳过（无弯矩传递）",
                        member,
                        end,
                        a.axis.label()
                    )),
                    EndFixity::Rigid => out[slot] = EndFixity::Spring(spring.k_theta),
                    EndFixity::Spring(k) => {
                        let eff =
                            series_stiffness(&[k, spring.k_theta]).map_err(|e| e.to_string())?;
                        out[slot] = EndFixity::Spring(eff);
                    }
                }
            }
        }
        Ok((out, warnings))
    }
}

impl PanelZoneData {
    /// Run warnings: mode direction (softening/stiffening), Combined
    /// double-count, pinned-end skips, nonlinear skeleton not wired.
    pub fn solver_warnings(
        &self,
        releases_of: impl Fn(u32) -> Option<[EndFixity; 6]>,
    ) -> Vec<String> {
        let mut out = Vec::new();
        if self.assignments.is_empty() {
            return out;
        }
        match self.mode {
            PanelZoneModeData::ShearSpring => out.push(trf!(
                "{} panel-zone assignment(s): shear-spring mode adds joint flexibility (structure softens, partial coefficients)",
                "{} 条节点域指定：剪切弹簧模式增加节点柔度（结构变柔，系数 partial）",
                self.assignments.len()
            )),
            PanelZoneModeData::RigidOffset => out.push(trf!(
                "{} panel-zone assignment(s): rigid-offset mode, no shear spring applied (structure stiffens via end offsets only)",
                "{} 条节点域指定：刚性偏置模式，不施加剪切弹簧（仅靠端偏置变刚）",
                self.assignments.len()
            )),
            PanelZoneModeData::Combined => out.push(trf!(
                "{} panel-zone assignment(s): Combined mode — rigid offset + shear spring may double-count joint flexibility (partial)",
                "{} 条节点域指定：叠加模式——刚性偏置+剪切弹簧可能重复计入节点柔度（partial）",
                self.assignments.len()
            )),
        }
        for a in &self.assignments {
            if let Some(rel) = releases_of(a.member) {
                if let Ok((_, w)) = self.effective_releases(a.member, rel) {
                    for x in w {
                        if !out.contains(&x) {
                            out.push(x);
                        }
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_release_series_and_pin_skip() {
        let mut d = PanelZoneData::default();
        d.assignments.push(PanelZoneAssignment::typical(7));
        // Rigid 两端 ry → Spring(Kθ=184.0689e6)
        let (r, w) = d.effective_releases(7, [EndFixity::Rigid; 6]).unwrap();
        assert!(w.is_empty());
        assert!((r[1].spring_stiffness() - 184_068_900.0).abs() / 184_068_900.0 < 1e-4);
        assert!((r[4].spring_stiffness() - 184_068_900.0).abs() / 184_068_900.0 < 1e-4);
        assert!(r[2].is_rigid());
        // 半刚性 50e6 串联 → 39.3194e6
        let mut rel = [EndFixity::Rigid; 6];
        rel[1] = EndFixity::Spring(50.0e6);
        let (r, _) = d.effective_releases(7, rel).unwrap();
        assert!((r[1].spring_stiffness() - 39_319_400.0).abs() / 39_319_400.0 < 1e-4);
        // 铰端跳过 + 警告
        rel[1] = EndFixity::Pin;
        let (r, w) = d.effective_releases(7, rel).unwrap();
        assert!(r[1].is_pin());
        assert_eq!(w.len(), 1);
        // RigidOffset 不加弹簧
        d.mode = PanelZoneModeData::RigidOffset;
        let (r, _) = d.effective_releases(7, [EndFixity::Rigid; 6]).unwrap();
        assert!(r.iter().all(|f| f.is_rigid()));
        // Combined 警告
        d.mode = PanelZoneModeData::Combined;
        let (_, w) = d.effective_releases(7, [EndFixity::Rigid; 6]).unwrap();
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn validate_dangling_duplicate_invalid() {
        let mut d = PanelZoneData::default();
        d.assignments.push(PanelZoneAssignment::typical(7));
        assert!(d.validate(&[7]).is_ok());
        assert!(d.validate(&[8]).is_err());
        d.assignments.push(PanelZoneAssignment::typical(7));
        assert!(d.validate(&[7]).is_err(), "duplicate Both-ends");
        let mut d2 = PanelZoneData::default();
        let mut a = PanelZoneAssignment::typical(7);
        a.column_web_thickness = 0.0;
        d2.assignments.push(a);
        assert!(d2.validate(&[7]).is_err());
    }

    #[test]
    fn serde_additive_default() {
        let d: PanelZoneData = serde_json::from_str("{}").unwrap();
        assert!(d.is_default());
        assert_eq!(
            serde_json::to_string(&PanelZoneData::default()).unwrap(),
            "{}"
        );
    }

    #[test]
    fn portal_frame_drift_softens_with_shear_spring() {
        // Frame side-sway benchmark: portal frame (build_portal_edit,
        // 5 kN lateral at top-left) — shear-spring PZ on the beam ends
        // must increase drift vs rigid joints; RigidOffset mode must
        // reproduce the rigid drift exactly (no spring applied).
        use crate::edit_model::MemberId;
        let base = crate::model::build_portal_edit();
        let drift = |m: &crate::edit_model::EditModel| {
            let res = m.to_frame_model().unwrap().solve().unwrap();
            res.displacements[2 * 6] // node 2 ux
        };
        let d0 = drift(&base);
        assert!(d0 > 0.0);
        let beam = base.members()[1].id;
        let mut m = base.clone();
        m.edit_boundary(|b| {
            // Thin web (2 mm) so Kθ is comparable to beam EI/L and
            // the drift effect is measurable, not numerical noise.
            let mut a = PanelZoneAssignment::typical(beam.0);
            a.column_web_thickness = 0.002;
            b.panel_zone.assignments.push(a);
        })
        .unwrap();
        let d1 = drift(&m);
        assert!(d1 > d0 * 1.001, "PZ softens: {d1} vs {d0}");
        let mut m2 = base.clone();
        m2.edit_boundary(|b| {
            b.panel_zone.mode = PanelZoneModeData::RigidOffset;
            b.panel_zone
                .assignments
                .push(PanelZoneAssignment::typical(beam.0));
        })
        .unwrap();
        assert!((drift(&m2) - d0).abs() < 1e-12 * d0.abs().max(1.0));
        let _ = MemberId(0);
    }
}
