//! Civil NX *Design › RC Design* to GB 50010-2010 (2015 edition)
//! (legacy-rewrite round 2, 2026-12; legacy-main was reference only).
//!
//! [`ConcreteDesignData`] (saved in `LoadsData::concrete`) holds the
//! editable code coefficients, the design combinations (ULS /
//! quasi-permanent / standard roles), per-material concrete grade
//! overrides and per-member design parameters (effective lengths,
//! reinforcement, stirrups, cover, section override, design mode).
//! [`run`] collects member forces at i / mid / j from every ULS
//! combination (max and min sides), runs
//! [`design_codes::gb50010::check_member`] and keeps, per member and
//! check kind, the governing row; crack width and deflection use the
//! quasi-permanent combinations (deflection stiffness B from §7.2,
//! elastic chord-relative deflection scaled by Ec·Ig/B).
//!
//! Axis mapping: strong-axis bending `M = My`, web-plane shear
//! `V = Vz`, torsion `T = Mx` (member local).  Weak-axis moment `Mz`
//! enters the biaxial eccentric-compression contour check
//! (§6.2.21 style, building round 4) under compression; a warning
//! is raised when it is significant in tension.  Members with
//! `k_source = 1` take K from the frame connectivity
//! ([`crate::building_design::frame_k`]).  Midspan moments are
//! reconstructed from the end forces assuming uniform transverse load
//! (same assumption as the steel round).

use std::collections::HashMap;

use design_codes::gb50010::{
    self as gb, CheckKind, Coefficients, Forces, Materials, MemberParams, Required, Section,
    ServiceForces, ShapeKind,
};
use design_codes::materials::MaterialType;
use nx_i18n::trf;
use serde::{Deserialize, Serialize};
use structural_analysis::FrameAnalysisResult3D;

use crate::app_state::AnalysisResult;
use crate::edit_model::{EditMember, EditModel};
use crate::properties::{SectionShape, UserShape};

// ── Coefficient mirror (serde) ───────────────────────────────────────────

macro_rules! coeff_mirror {
    ([$($f:ident),* $(,)?]) => {
        /// Serde mirror of [`Coefficients`] (code defaults).
        #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct ConcreteCoeffMirror { $(pub $f: f64,)* }
        impl Default for ConcreteCoeffMirror {
            fn default() -> Self { Self::from(Coefficients::default()) }
        }
        impl From<Coefficients> for ConcreteCoeffMirror {
            fn from(c: Coefficients) -> Self { Self { $($f: c.$f,)* } }
        }
        impl ConcreteCoeffMirror {
            pub fn to_crate(&self) -> Coefficients {
                Coefficients { $($f: self.$f,)* }
            }
            /// `(key, value)` mutable access for the GUI grid.
            pub fn fields_mut(&mut self) -> Vec<(&'static str, &mut f64)> {
                vec![$((stringify!($f), &mut self.$f),)*]
            }
        }
    };
}

coeff_mirror!([
    gamma0,
    eps_cu_base,
    eps_cu_slope,
    ea_min_mm,
    ea_div,
    cm_a,
    cm_b,
    eta_ns_den,
    zeta_c_k,
    axial_comp_factor,
    alpha_cv_flex,
    shear_conc_ecc,
    shear_n_comp,
    shear_n_tens,
    shear_section_4,
    shear_section_6,
    torsion_conc,
    torsion_steel,
    zeta_min,
    zeta_max,
    beta_t_num,
    beta_t_k,
    beta_t_k_conc,
    beta_t_min,
    beta_t_max,
    torsion_axial_comp_k,
    torsion_axial_comp_cap,
    torsion_axial_tens_k,
    torsion_axial_tens_cap,
    crack_alpha_flex,
    crack_alpha_axial,
    crack_alpha_ecc_tens,
    crack_psi_a,
    crack_psi_b,
    w_lim,
    bs_a,
    bs_b,
    bs_c,
    bs_d,
    theta_a,
    theta_b,
    defl_limit_den,
    rho_min_tens_base,
    rho_min_tens_k,
    rho_min_comp_side,
    rho_min_comp_total_300,
    rho_min_comp_total_400,
    rho_min_comp_total_500,
    rho_max_comp,
    rho_sv_min_k,
    cover_min,
    lambda_limit_l0b,
    biaxial_alpha,
]);

// ── Input data ───────────────────────────────────────────────────────────

/// Per-material concrete grade override.  `fc` / `ft` / `ftk` / `ec`
/// of 0 = Table 4.1.4/4.1.5 value of the grade.  The material table
/// bodies are constants; the effective values are editable here per
/// material (rebar effective values via the `rebar_*` / `stirrup_fyv`
/// overrides on [`ConcreteDesignData`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GradeOverride {
    pub material: u32,
    /// GB 50010 grade name (C15–C80); empty = from the material.
    pub grade: String,
    pub fc: f64,
    pub ft: f64,
    pub ftk: f64,
    pub ec: f64,
}

impl Default for GradeOverride {
    fn default() -> Self {
        Self {
            material: 0,
            grade: String::new(),
            fc: 0.0,
            ft: 0.0,
            ftk: 0.0,
            ec: 0.0,
        }
    }
}

/// Per-member design parameters (only members that differ from the
/// defaults need an entry).  Zero numeric fields inherit the model
/// defaults in [`ConcreteDesignData`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemberDesignParam {
    pub member: u32,
    pub kx: f64,
    pub ky: f64,
    /// Explicit effective lengths (m); 0 = K × member length.
    pub l0x: f64,
    pub l0y: f64,
    /// Longitudinal areas As (bottom) / As' (top), mm²; 0 = default
    /// ratio × b·h0.
    pub as_bot: f64,
    pub as_top: f64,
    /// Stirrup Av/s (mm²/mm); 0 = from dia/legs/spacing.
    pub av_s: f64,
    pub stirrup_dia: f64,
    pub stirrup_legs: u32,
    pub stirrup_spacing: f64,
    /// Cover to stirrup outside (mm); 0 = model default.
    pub cover: f64,
    /// Longitudinal bar diameter (mm); 0 = model default.
    pub bar_dia: f64,
    /// Steel centroid distance a_s (mm); 0 = cover + stirrup + dia/2.
    pub a_s: f64,
    /// Rebar grade override; empty = model default.
    pub rebar: String,
    /// Stirrup grade override; empty = model default.
    pub stirrup_grade: String,
    /// Design mode: −1 inherit, 0 check given rebar, 1 design required.
    pub design_mode: i8,
    /// Symmetric reinforcement in design mode: −1 inherit, 0/1.
    pub symmetric: i8,
    /// Section override kind: 0 auto, 1 rect, 2 T, 3 I, 4 circular.
    pub section_kind: u8,
    /// Section override dimensions (m); 0 = from the model section.
    pub sec_b: f64,
    pub sec_h: f64,
    pub sec_bf: f64,
    pub sec_hf: f64,
    pub sec_bf_bot: f64,
    pub sec_hf_bot: f64,
    pub concentrated_shear: bool,
    pub exclude: bool,
    /// Effective-length source: 0 = manual kx/ky (default),
    /// 1 = frame K from connectivity (building design round;
    /// explicit l0x/l0y still win).
    pub k_source: u8,
    /// Braced (no sway) for frame K: −1 inherit building setting,
    /// 0 unbraced, 1 braced.
    pub braced: i8,
    /// Side-face longitudinal area per face (mm²) for biaxial
    /// eccentric compression; 0 = mean of As/As'.
    pub as_side: f64,
    /// W1 Scale Up Factor for Column: multiplies the ULS design
    /// moments (both axes) of this member; 0 = inherit the model
    /// default, which itself defaults to 1.0 (no scaling).
    pub column_scale_up: f64,
}

impl Default for MemberDesignParam {
    fn default() -> Self {
        Self {
            member: 0,
            kx: 1.0,
            ky: 1.0,
            l0x: 0.0,
            l0y: 0.0,
            as_bot: 0.0,
            as_top: 0.0,
            av_s: 0.0,
            stirrup_dia: 0.0,
            stirrup_legs: 0,
            stirrup_spacing: 0.0,
            cover: 0.0,
            bar_dia: 0.0,
            a_s: 0.0,
            rebar: String::new(),
            stirrup_grade: String::new(),
            design_mode: -1,
            symmetric: -1,
            section_kind: 0,
            sec_b: 0.0,
            sec_h: 0.0,
            sec_bf: 0.0,
            sec_hf: 0.0,
            sec_bf_bot: 0.0,
            sec_hf_bot: 0.0,
            concentrated_shear: false,
            exclude: false,
            k_source: 0,
            braced: -1,
            as_side: 0.0,
            column_scale_up: 0.0,
        }
    }
}

impl MemberDesignParam {
    pub fn is_default(&self) -> bool {
        *self
            == Self {
                member: self.member,
                ..Self::default()
            }
    }
}

/// RC design input (GB 50010-2010, 2015 edition).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConcreteDesignData {
    pub coeff: ConcreteCoeffMirror,
    /// ULS combination ids; empty = all combinations.
    pub combos_uls: Vec<u32>,
    /// Quasi-permanent combination ids (crack / deflection).
    pub combos_quasi: Vec<u32>,
    /// Standard combination ids (Mk for long-term stiffness).
    pub combos_std: Vec<u32>,
    pub grades: Vec<GradeOverride>,
    pub members: Vec<MemberDesignParam>,
    pub default_kx: f64,
    pub default_ky: f64,
    /// Default longitudinal rebar grade.
    pub rebar: String,
    /// Default stirrup grade.
    pub stirrup_grade: String,
    /// Default cover (mm), bar diameter (mm).
    pub cover: f64,
    pub bar_dia: f64,
    /// Default stirrup diameter (mm), legs, spacing (mm).
    pub stirrup_dia: f64,
    pub stirrup_legs: u32,
    pub stirrup_spacing: f64,
    /// Default reinforcement ratio when As is not given (GUI default,
    /// not a code value).
    pub default_rho: f64,
    /// Design required reinforcement instead of checking given rebar.
    pub design_mode: bool,
    pub symmetric: bool,
    /// W1 model default of the column moment scale-up factor
    /// (1.0 = no scaling; per-member override in MemberDesignParam).
    pub column_scale_up_default: f64,
    /// Rebar fy override (MPa); 0 = Table 4.2.3 value of the grade.
    pub rebar_fy: f64,
    /// Rebar fy′ (compression) override (MPa); 0 = table.
    pub rebar_fy_c: f64,
    /// Stirrup fyv override (MPa); 0 = table value of the stirrup grade.
    pub stirrup_fyv: f64,
    /// Rebar Es override (MPa); 0 = Table 4.2.5 value.
    pub rebar_es: f64,
}

impl Default for ConcreteDesignData {
    fn default() -> Self {
        Self {
            coeff: ConcreteCoeffMirror::default(),
            combos_uls: Vec::new(),
            combos_quasi: Vec::new(),
            combos_std: Vec::new(),
            grades: Vec::new(),
            members: Vec::new(),
            default_kx: 1.0,
            default_ky: 1.0,
            rebar: "HRB400".into(),
            stirrup_grade: "HPB300".into(),
            cover: 25.0,
            bar_dia: 20.0,
            stirrup_dia: 8.0,
            stirrup_legs: 2,
            stirrup_spacing: 150.0,
            default_rho: 0.01,
            design_mode: false,
            symmetric: true,
            column_scale_up_default: 1.0,
            rebar_fy: 0.0,
            rebar_fy_c: 0.0,
            stirrup_fyv: 0.0,
            rebar_es: 0.0,
        }
    }
}

impl ConcreteDesignData {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn param_for(&self, member: u32) -> MemberDesignParam {
        self.members
            .iter()
            .find(|p| p.member == member)
            .cloned()
            .unwrap_or(MemberDesignParam {
                member,
                kx: self.default_kx,
                ky: self.default_ky,
                ..Default::default()
            })
    }
    pub fn grade_override(&self, material: u32) -> Option<&GradeOverride> {
        self.grades.iter().find(|g| g.material == material)
    }
    pub fn validate(&self) -> Result<(), String> {
        // Coefficients: finite and positive, named (X4c batch B).
        // Material/rebar overrides keep 0 = table value, so they are
        // only checked finite and non-negative.
        let mut coeff = self.coeff;
        for (key, v) in coeff.fields_mut() {
            if !v.is_finite() || *v <= 0.0 {
                return Err(trf!(
                    "concrete coefficient {key} must be finite and positive (got {value})",
                    "混凝土系数 {key} 必须有限且为正（当前 {value}）",
                    key = key,
                    value = *v
                ));
            }
        }
        for g in &self.grades {
            for (key, v) in [("fc", g.fc), ("ft", g.ft), ("ftk", g.ftk), ("Ec", g.ec)] {
                if !v.is_finite() || v < 0.0 {
                    return Err(trf!(
                        "material {material}: concrete {key} override must be finite and non-negative (0 = table value, got {value})",
                        "材料 {material}：混凝土 {key} 覆盖值必须有限且非负（0 = 表值，当前 {value}）",
                        material = g.material,
                        key = key,
                        value = v
                    ));
                }
            }
        }
        for (key, v) in [
            ("rebar fy", self.rebar_fy),
            ("rebar fy′", self.rebar_fy_c),
            ("stirrup fyv", self.stirrup_fyv),
            ("rebar Es", self.rebar_es),
        ] {
            if !v.is_finite() || v < 0.0 {
                return Err(trf!(
                    "{key} override must be finite and non-negative (0 = table value, got {value})",
                    "{key} 覆盖值必须有限且非负（0 = 表值，当前 {value}）",
                    key = key,
                    value = v
                ));
            }
        }
        if !(self.default_kx.is_finite() && self.default_kx > 0.0)
            || !(self.default_ky.is_finite() && self.default_ky > 0.0)
        {
            return Err(trf!(
                "default Kx/Ky must be finite and positive",
                "默认 Kx/Ky 必须有限且为正"
            ));
        }
        for p in &self.members {
            if !(p.kx > 0.0
                && p.ky > 0.0
                && p.as_bot >= 0.0
                && p.as_top >= 0.0
                && p.av_s >= 0.0
                && p.k_source <= 1
                && p.as_side >= 0.0
                && p.column_scale_up >= 0.0
                && p.column_scale_up.is_finite())
            {
                return Err(trf!(
                    "member {member}: K must be positive and reinforcement areas non-negative",
                    "构件 {member}：K 必须为正，配筋面积不得为负",
                    member = p.member
                ));
            }
        }
        if !(self.column_scale_up_default > 0.0) || !self.column_scale_up_default.is_finite() {
            return Err(trf!(
                "column scale-up default must be positive",
                "柱弯矩放大系数默认值必须为正"
            ));
        }
        if gb::rebar_grade(&self.rebar).is_none() || gb::rebar_grade(&self.stirrup_grade).is_none()
        {
            return Err(trf!(
                "unknown rebar grade (use HPB300 / HRB400 / HRB500)",
                "未知钢筋牌号（请用 HPB300 / HRB400 / HRB500）"
            ));
        }
        Ok(())
    }
}

// ── Section / material resolution ────────────────────────────────────────

/// How [`section_of`] obtained a member's design geometry (0.21
/// items 287/318/325: the two approximate bases must be named in
/// design warnings, never silent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SectionBasis {
    /// User shape with real geometry.
    Exact,
    /// Tapered section checked on its i-end shape only.
    TaperedIEnd,
    /// Value / PSC / DB section replaced by its width×depth
    /// bounding rectangle.
    BoundingRect,
}

pub(crate) fn section_basis(model: &EditModel, m: &EditMember) -> SectionBasis {
    match m.section_id.and_then(|id| model.section_prop(id)) {
        Some(sp) => match &sp.shape {
            SectionShape::User(_) => SectionBasis::Exact,
            SectionShape::Tapered { .. } => SectionBasis::TaperedIEnd,
            _ => SectionBasis::BoundingRect,
        },
        None => SectionBasis::BoundingRect,
    }
}

/// GB section geometry (mm) of a model member, or `None` when the
/// member has no usable section values.
pub fn section_of(model: &EditModel, m: &EditMember, p: &MemberDesignParam) -> Option<Section> {
    let sp = m.section_id.and_then(|id| model.section_prop(id));
    let mut sec = match sp.map(|s| &s.shape) {
        Some(SectionShape::User(u)) => match *u {
            UserShape::SolidRect { b, h } => Section::rect(b * 1e3, h * 1e3),
            UserShape::SolidCircle { d } => Section {
                kind: ShapeKind::Circular,
                b: d * 1e3,
                h: d * 1e3,
                bf_top: d * 1e3,
                hf_top: 0.0,
                bf_bot: d * 1e3,
                hf_bot: 0.0,
            },
            UserShape::Tee { h, b, tw, tf } => Section {
                kind: ShapeKind::Tee,
                b: tw * 1e3,
                h: h * 1e3,
                bf_top: b * 1e3,
                hf_top: tf * 1e3,
                bf_bot: tw * 1e3,
                hf_bot: 0.0,
            },
            UserShape::I { h, b, tw, tf } | UserShape::Box { h, b, tw, tf } => Section {
                kind: ShapeKind::I,
                b: if matches!(u, UserShape::Box { .. }) {
                    2.0 * tw * 1e3
                } else {
                    tw * 1e3
                },
                h: h * 1e3,
                bf_top: b * 1e3,
                hf_top: tf * 1e3,
                bf_bot: b * 1e3,
                hf_bot: tf * 1e3,
            },
            _ => return None,
        },
        Some(SectionShape::Tapered { i, .. }) => match &**i {
            SectionShape::User(UserShape::SolidRect { b, h }) => Section::rect(b * 1e3, h * 1e3),
            SectionShape::User(UserShape::Tee { h, b, tw, tf }) => Section {
                kind: ShapeKind::Tee,
                b: tw * 1e3,
                h: h * 1e3,
                bf_top: b * 1e3,
                hf_top: tf * 1e3,
                bf_bot: tw * 1e3,
                hf_bot: 0.0,
            },
            _ => return None,
        },
        _ => {
            // Value / PSC / DB: bounding rectangle from section values.
            let v = sp.map(|s| s.values)?;
            if v.width <= 0.0 || v.depth <= 0.0 {
                return None;
            }
            Section::rect(v.width * 1e3, v.depth * 1e3)
        }
    };
    // Per-member overrides (m → mm).
    if p.section_kind != 0 {
        sec.kind = match p.section_kind {
            2 => ShapeKind::Tee,
            3 => ShapeKind::I,
            4 => ShapeKind::Circular,
            _ => ShapeKind::Rect,
        };
    }
    if p.sec_b > 0.0 {
        sec.b = p.sec_b * 1e3;
    }
    if p.sec_h > 0.0 {
        sec.h = p.sec_h * 1e3;
    }
    if p.sec_bf > 0.0 {
        sec.bf_top = p.sec_bf * 1e3;
    }
    if p.sec_hf > 0.0 {
        sec.hf_top = p.sec_hf * 1e3;
    }
    if p.sec_bf_bot > 0.0 {
        sec.bf_bot = p.sec_bf_bot * 1e3;
    }
    if p.sec_hf_bot > 0.0 {
        sec.hf_bot = p.sec_hf_bot * 1e3;
    }
    if sec.kind == ShapeKind::Rect {
        sec.bf_top = sec.b;
        sec.bf_bot = sec.b;
        sec.hf_top = 0.0;
        sec.hf_bot = 0.0;
    }
    if sec.kind == ShapeKind::Circular {
        sec.b = sec.h;
        sec.bf_top = sec.h;
        sec.bf_bot = sec.h;
    }
    if sec.b <= 0.0 || sec.h <= 0.0 {
        return None;
    }
    Some(sec)
}

/// Resolved design values of one member.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedMaterials {
    pub concrete: String,
    pub rebar: String,
    pub stirrup: String,
    pub mat: Materials,
    pub status: design_codes::time_dependent::VerificationStatus,
}

/// Resolve concrete + rebar design values: override → material grade →
/// nearest grade by fck.  `None` for non-concrete materials.
pub fn resolve_materials(
    model: &EditModel,
    data: &ConcreteDesignData,
    m: &EditMember,
    p: &MemberDesignParam,
) -> Option<ResolvedMaterials> {
    let mat = m.material.and_then(|id| model.material(id));
    let ov = m.material.and_then(|id| data.grade_override(id.0));
    let name = ov
        .map(|o| o.grade.clone())
        .filter(|g| !g.is_empty())
        .or_else(|| mat.map(|x| x.grade.clone()))
        .unwrap_or_default();
    let grade = gb::concrete_grade(&name).or_else(|| {
        let fck = mat.map(|x| x.strength / 1e6).unwrap_or(0.0);
        if mat.is_some_and(|x| x.kind == MaterialType::Concrete) && fck > 0.0 {
            gb::concrete_grades()
                .into_iter()
                .min_by(|a, b| (a.fck - fck).abs().total_cmp(&(b.fck - fck).abs()))
        } else {
            None
        }
    })?;
    let rebar_name = if p.rebar.is_empty() {
        data.rebar.clone()
    } else {
        p.rebar.clone()
    };
    let stirrup_name = if p.stirrup_grade.is_empty() {
        data.stirrup_grade.clone()
    } else {
        p.stirrup_grade.clone()
    };
    let rebar = gb::rebar_grade(&rebar_name)?;
    let stirrup = gb::rebar_grade(&stirrup_name)?;
    let mut mat_values = Materials {
        fcu_k: grade.fcu_k,
        fc: grade.fc,
        ft: grade.ft,
        ftk: grade.ftk,
        ec: grade.ec,
        fy: rebar.fy,
        fy_c: rebar.fy_c,
        fyv: stirrup.fy,
        es: rebar.es,
        plain_bar: rebar.plain,
    };
    if let Some(o) = ov {
        if o.fc > 0.0 {
            mat_values.fc = o.fc;
        }
        if o.ft > 0.0 {
            mat_values.ft = o.ft;
        }
        if o.ftk > 0.0 {
            mat_values.ftk = o.ftk;
        }
        if o.ec > 0.0 {
            mat_values.ec = o.ec;
        }
    }
    if data.rebar_fy > 0.0 {
        mat_values.fy = data.rebar_fy;
    }
    if data.rebar_fy_c > 0.0 {
        mat_values.fy_c = data.rebar_fy_c;
    }
    if data.stirrup_fyv > 0.0 {
        mat_values.fyv = data.stirrup_fyv;
    }
    if data.rebar_es > 0.0 {
        mat_values.es = data.rebar_es;
    }
    Some(ResolvedMaterials {
        concrete: grade.name.to_string(),
        rebar: rebar.name.to_string(),
        stirrup: stirrup.name.to_string(),
        mat: mat_values,
        status: grade.status,
    })
}

/// Member parameters in design-codes units (mm), defaults resolved.
pub fn member_params(
    data: &ConcreteDesignData,
    p: &MemberDesignParam,
    sec: &Section,
    len_m: f64,
) -> MemberParams {
    let cover = if p.cover > 0.0 { p.cover } else { data.cover };
    let bar_dia = if p.bar_dia > 0.0 {
        p.bar_dia
    } else {
        data.bar_dia
    };
    let stirrup_dia = if p.stirrup_dia > 0.0 {
        p.stirrup_dia
    } else {
        data.stirrup_dia
    };
    let legs = if p.stirrup_legs > 0 {
        p.stirrup_legs
    } else {
        data.stirrup_legs
    };
    let spacing = if p.stirrup_spacing > 0.0 {
        p.stirrup_spacing
    } else {
        data.stirrup_spacing
    };
    let av_s = if p.av_s > 0.0 {
        p.av_s
    } else {
        legs as f64 * std::f64::consts::PI * stirrup_dia * stirrup_dia / 4.0 / spacing
    };
    let a_s = if p.a_s > 0.0 {
        p.a_s
    } else {
        cover + stirrup_dia + bar_dia / 2.0
    };
    let h0 = (sec.h - a_s).max(1.0);
    let as_default = data.default_rho * sec.b * h0;
    MemberParams {
        as_bot: if p.as_bot > 0.0 { p.as_bot } else { as_default },
        as_top: if p.as_top > 0.0 { p.as_top } else { as_default },
        av_s,
        ast1_s: av_s / legs.max(1) as f64,
        astl: 0.0,
        cover,
        a_s,
        a_s_top: a_s,
        bar_dia,
        l0x: if p.l0x > 0.0 {
            p.l0x * 1e3
        } else {
            p.kx * len_m * 1e3
        },
        l0y: if p.l0y > 0.0 {
            p.l0y * 1e3
        } else {
            p.ky * len_m * 1e3
        },
        length: len_m * 1e3,
        concentrated_shear: p.concentrated_shear,
        design_mode: match p.design_mode {
            0 => false,
            1 => true,
            _ => data.design_mode,
        },
        symmetric: match p.symmetric {
            0 => false,
            1 => true,
            _ => data.symmetric,
        },
    }
}

// ── Force extraction ─────────────────────────────────────────────────────

/// Section forces at i / mid / j (N tension +, M sagging + N·mm,
/// V/T N / N·mm) plus weak-axis moments for the biaxial warning.
pub(crate) fn member_forces(
    r: &FrameAnalysisResult3D,
    mi: usize,
    len_m: f64,
) -> ([Forces; 3], [f64; 3]) {
    let g = r.member_end_forces[mi];
    let n = -g[0];
    // Section-force signs (sagging +): unlike the steel round, whose
    // symmetric checks are sign-insensitive, RC top/bottom steel makes
    // the sign matter — hogging at a support must come out negative.
    let (vy_i, vz_i, my_i, mz_i) = (g[1], g[2], g[4], g[5]);
    let (vy_j, vz_j, my_j, mz_j) = (-g[7], -g[8], -g[10], -g[11]);
    let mid = |mi_: f64, vi: f64, vj: f64| mi_ + vi * len_m / 2.0 + (vj - vi) * len_m / 8.0;
    let mk = |m: f64, v: f64, t: f64| Forces {
        n,
        m: m * 1e3,
        v,
        t: t * 1e3,
    };
    (
        [
            mk(my_i, vz_i, g[3]),
            mk(
                mid(my_i, vz_i, vz_j),
                (vz_i + vz_j) / 2.0,
                (g[3] - g[9]) / 2.0,
            ),
            mk(my_j, vz_j, -g[9]),
        ],
        [mz_i * 1e3, mid(mz_i, -vy_i, -vy_j) * 1e3, mz_j * 1e3],
    )
}

/// Chord-relative mid-point deflection ratio |δ|/L (Hermite), as in
/// the steel round.
fn deflection_ratio(r: &FrameAnalysisResult3D, mi: usize, len_m: f64) -> Option<f64> {
    let (ni, nj) = *r.member_nodes.get(mi)?;
    let (_, y, z) = r.member_local_axes(mi).ok()?;
    let u = |node: usize| -> [f64; 6] {
        let mut a = [0.0; 6];
        a.copy_from_slice(&r.displacements[node * 6..node * 6 + 6]);
        a
    };
    let (ui, uj) = (u(ni), u(nj));
    let dot = |a: [f64; 3], v: [f64; 3]| a[0] * v[0] + a[1] * v[1] + a[2] * v[2];
    let (wi, wj) = (dot([ui[0], ui[1], ui[2]], z), dot([uj[0], uj[1], uj[2]], z));
    let (swi, swj) = (
        -dot([ui[3], ui[4], ui[5]], y),
        -dot([uj[3], uj[4], uj[5]], y),
    );
    let dw = (len_m * (swi - swj) / 8.0).abs();
    let _ = (wi, wj);
    Some(dw / len_m)
}

// ── Results ──────────────────────────────────────────────────────────────

/// One governing row: member × check kind.
#[derive(Debug, Clone, PartialEq)]
pub struct ConcreteRow {
    pub member: u32,
    pub kind: CheckKind,
    pub ratio: f64,
    pub demand: f64,
    pub capacity: f64,
    pub combo: String,
    pub position: u8,
    pub detail: Vec<(&'static str, f64)>,
}

impl ConcreteRow {
    pub fn ok(&self) -> bool {
        self.ratio <= 1.0
    }
}

/// Per-member summary.
#[derive(Debug, Clone, PartialEq)]
pub struct ConcreteMemberSummary {
    pub member: u32,
    pub concrete: String,
    pub rebar: String,
    pub section: String,
    pub governing: Option<CheckKind>,
    pub ratio: f64,
    pub combo: String,
    pub required: Required,
    /// Effective design mode for this member (required As is only
    /// solved in design mode; in check mode it stays ~0).
    pub design_mode: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConcreteResults {
    pub rows: Vec<ConcreteRow>,
    pub members: Vec<ConcreteMemberSummary>,
    pub warnings: Vec<String>,
    pub n_skipped: usize,
}

fn status_label(status: design_codes::time_dependent::VerificationStatus) -> &'static str {
    use design_codes::time_dependent::VerificationStatus::*;
    match status {
        Verified => "verified",
        VerifiedSecondary => "verified (secondary)",
        Partial => "partial",
        Unverified => "unverified",
    }
}

impl ConcreteResults {
    pub fn n_ng(&self) -> usize {
        self.members.iter().filter(|m| m.ratio > 1.0).count()
    }
    pub fn member_ratios(&self) -> HashMap<u32, f64> {
        self.members.iter().map(|m| (m.member, m.ratio)).collect()
    }
    pub fn member_ratios_for(&self, group: Option<u8>) -> HashMap<u32, f64> {
        let mut out: HashMap<u32, f64> = HashMap::new();
        for r in &self.rows {
            if group.is_none_or(|g| r.kind.group() == g) {
                let e = out.entry(r.member).or_insert(0.0);
                *e = e.max(r.ratio);
            }
        }
        out
    }
    pub fn report_markdown(&self, data: &ConcreteDesignData) -> String {
        let mut s = String::new();
        s.push_str("# RC design check — GB 50010-2010 (2015 edition)\n\n");
        // 0.20a: user-modified coefficients are marked with
        // value + code default + provenance (empty at defaults).
        {
            let mut c0 = data.coeff;
            s.push_str(&crate::modified_coeff_markdown(
                "gb50010",
                &design_codes::gb50010::Coefficients::provenance(),
                c0.fields_mut(),
            ));
        }
        s.push_str(&format!(
            "Members checked: {} · NG: {} · skipped (non-concrete / excluded): {}\n\n",
            self.members.len(),
            self.n_ng(),
            self.n_skipped
        ));
        s.push_str(crate::DEFLECTION_CHORD_NOTE);
        s.push_str(crate::INITIAL_FORCE_DESIGN_NOTE);
        s.push_str(
            "| Member | Concrete | Rebar | Section | Governing check | Clause | Ratio | Combination | As req bot/top (mm²) | Av/s req | Result |\n",
        );
        s.push_str("|---|---|---|---|---|---|---|---|---|---|---|\n");
        for m in &self.members {
            let (check, clause) = m
                .governing
                .map(|k| (k.label(), k.clause()))
                .unwrap_or(("—", "—"));
            s.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {:.3} | {} | {:.0}/{:.0} | {:.3} | {} |\n",
                m.member,
                m.concrete,
                m.rebar,
                m.section,
                check,
                clause,
                m.ratio,
                m.combo,
                m.required.as_bot,
                m.required.as_top,
                m.required.av_s,
                if m.ratio <= 1.0 { "OK" } else { "**NG**" }
            ));
        }
        s.push_str("\n## Governing rows per check\n\n");
        s.push_str(
            "| Member | Check | Clause | Demand | Capacity | Ratio | Combination | Position |\n",
        );
        s.push_str("|---|---|---|---|---|---|---|---|\n");
        for r in &self.rows {
            s.push_str(&format!(
                "| {} | {} | {} | {:.3} | {:.3} | {:.3} | {} | {} |\n",
                r.member,
                r.kind.label(),
                r.kind.clause(),
                r.demand,
                r.capacity,
                r.ratio,
                r.combo,
                ["i", "mid", "j"][r.position as usize]
            ));
        }
        if !self.warnings.is_empty() {
            s.push_str("\n## Warnings\n\n");
            for w in &self.warnings {
                s.push_str(&format!("- {w}\n"));
            }
        }
        // Per-member warnings (incl. the Table 6.2.15 φ clamp at
        // l0/i > 174, named by check_member).
        let mut member_warn: Vec<String> = Vec::new();
        for m in &self.members {
            for w in &m.warnings {
                let line = format!("member {}: {w}", m.member);
                if !member_warn.contains(&line) {
                    member_warn.push(line);
                }
            }
        }
        if !member_warn.is_empty() {
            s.push_str("\n## Member warnings\n\n");
            for w in &member_warn {
                s.push_str(&format!("- {w}\n"));
            }
        }
        // Grade status + non-default coefficients / overrides echo
        // (X4c batch B): material table bodies are constants, the
        // effective values below are what actually ran.  The Table
        // 6.2.15 φ table is a verified-secondary constant and is not
        // editable (stated exception).
        s.push_str("\n## Grades, coefficients and overrides\n\n");
        s.push_str("- Table 6.2.15 φ: verified-secondary constant, not editable (l0/i > 174 clamps at φ = 0.19, named in member warnings).\n");
        let mut grades: Vec<&str> = Vec::new();
        for m in &self.members {
            if !grades.contains(&m.concrete.as_str()) {
                grades.push(&m.concrete);
            }
        }
        for gname in grades {
            if let Some(g) = gb::concrete_grade(gname) {
                s.push_str(&format!(
                    "- Concrete {}: Tables 4.1.4/4.1.5 status {}\n",
                    g.name,
                    status_label(g.status)
                ));
            }
        }
        let mut rebars: Vec<&str> = Vec::new();
        for m in &self.members {
            if !rebars.contains(&m.rebar.as_str()) {
                rebars.push(&m.rebar);
            }
        }
        for gname in rebars {
            if let Some(g) = gb::rebar_grade(gname) {
                s.push_str(&format!(
                    "- Rebar {}: Table 4.2.3 status {}\n",
                    g.name,
                    status_label(g.status)
                ));
            }
        }
        let prov = Coefficients::provenance();
        let mut coeff = data.coeff;
        let mut any = false;
        for (key, v) in coeff.fields_mut() {
            if let Some(info) = prov.iter().find(|r| r.key == key) {
                if *v != info.default {
                    s.push_str(&format!(
                        "- Coefficient {key} = {v} (code default {}, {})\n",
                        info.default,
                        status_label(info.status)
                    ));
                    any = true;
                }
            }
        }
        for g in &data.grades {
            for (key, v) in [("fc", g.fc), ("ft", g.ft), ("ftk", g.ftk), ("Ec", g.ec)] {
                if v > 0.0 {
                    s.push_str(&format!(
                        "- Material {} override {key} = {v} MPa (table value replaced)\n",
                        g.material
                    ));
                    any = true;
                }
            }
            if !g.grade.is_empty() {
                s.push_str(&format!(
                    "- Material {} grade override = {}\n",
                    g.material, g.grade
                ));
                any = true;
            }
        }
        for (key, v) in [
            ("rebar fy", data.rebar_fy),
            ("rebar fy′", data.rebar_fy_c),
            ("stirrup fyv", data.stirrup_fyv),
            ("rebar Es", data.rebar_es),
        ] {
            if v > 0.0 {
                s.push_str(&format!(
                    "- Override {key} = {v} MPa (table value replaced)\n"
                ));
                any = true;
            }
        }
        if !any {
            s.push_str("- All coefficients at code defaults; no material/rebar overrides.\n");
        }
        s.push_str(
            "\nNotes: biaxial eccentric compression uses the §6.2.21 contour method \
             (α partial, side steel = As,side or mean of As/As'); web-uniform rebar \
             (§6.2.19), spiral confinement (§6.2.16), shear–torsion interaction βt \
             (§6.4.8), local bearing, fatigue and seismic detailing are not modelled. \
             Punching and plate/wall RC live in the building-design round. Table bodies \
             marked partial in the GUI should be re-checked against the printed standard. \
             Deflection scales the elastic chord-relative deflection by Ec·Ig/B (§7.2). \
             Frame-K effective lengths that hit the cap, or fall back to the manual K, \
             are named in the member warnings; tapered members are checked at the \
             i-end section only and Value/PSC/DB sections as width×depth bounding \
             rectangles (both counted in Warnings when present).\n",
        );
        s
    }
}

/// Outcome of [`apply_required_as`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WriteAsOutcome {
    /// Members whose As / As' were written.
    pub written: usize,
    /// Design-mode members skipped because even the search bound was
    /// insufficient (writing the bound would look like a design).
    pub skipped_insufficient: usize,
    /// Members skipped because they were checked, not designed
    /// (required As is not solved in check mode).
    pub skipped_not_design: usize,
}

/// Write design-mode required As / As' into the member parameters.
///
/// Explicit user action only (the GUI confirms first and commits as
/// one undo step); never called by [`run`].  Only sides with a
/// positive required area are written — a required 0 means "no
/// tension steel solved for this side", and writing 0 into the
/// parameter would silently revert it to the default-ratio area, so
/// the existing value is kept.  Stirrup Av/s is not written.
pub fn apply_required_as(
    data: &mut ConcreteDesignData,
    results: &ConcreteResults,
) -> WriteAsOutcome {
    let mut out = WriteAsOutcome::default();
    for m in &results.members {
        if !m.design_mode {
            out.skipped_not_design += 1;
            continue;
        }
        if m.required.insufficient {
            out.skipped_insufficient += 1;
            continue;
        }
        if m.required.as_bot <= 0.0 && m.required.as_top <= 0.0 {
            continue;
        }
        if !data.members.iter().any(|p| p.member == m.member) {
            let p = data.param_for(m.member);
            data.members.push(p);
        }
        let p = data
            .members
            .iter_mut()
            .find(|p| p.member == m.member)
            .expect("member param just ensured");
        if m.required.as_bot > 0.0 {
            p.as_bot = m.required.as_bot;
        }
        if m.required.as_top > 0.0 {
            p.as_top = m.required.as_top;
        }
        out.written += 1;
    }
    out
}

/// Named warnings for a frame-K lookup (0.21 item 268): capped K,
/// or the manual-K fallback when frame K is unavailable.  `kx`/`ky`
/// are the effective values after the lookup.  Shared wording with
/// the SRC path in `building_design`.
pub(crate) fn frame_k_warnings(
    fk: Option<crate::building_design::FrameKMember>,
    kx: f64,
    ky: f64,
) -> Vec<String> {
    match fk {
        Some(fk) if fk.capped_x || fk.capped_y => vec![trf!(
            "frame K capped (Kx={:.2}, Ky={:.2}); check bracing/restraint",
            "框架计算长度系数 K 已封顶（Kx={:.2}，Ky={:.2}）；请核查支撑/约束",
            fk.kx,
            fk.ky
        )],
        Some(_) => Vec::new(),
        None => vec![trf!(
            "frame K unavailable: manual K used instead (Kx={:.2}, Ky={:.2})",
            "框架计算长度系数 K 不可用：改用手动 K（Kx={:.2}，Ky={:.2}）",
            kx,
            ky
        )],
    }
}

/// Run the RC design check.
pub fn run(model: &EditModel, an: &AnalysisResult) -> Result<ConcreteResults, String> {
    let data = &model.loads().concrete;
    an.validate_design_combos(model.loads(), "concrete")?;
    data.validate()?;
    let coeff = data.coeff.to_crate();
    let uls: Vec<_> = an
        .combinations
        .iter()
        .filter(|c| data.combos_uls.is_empty() || data.combos_uls.contains(&c.combination.0))
        .collect();
    if uls.is_empty() {
        return Err(trf!(
            "no design combinations: define load combinations first",
            "没有设计组合：请先定义荷载组合"
        ));
    }
    let quasi: Vec<_> = an
        .combinations
        .iter()
        .filter(|c| data.combos_quasi.contains(&c.combination.0))
        .collect();
    let std_combos: Vec<_> = an
        .combinations
        .iter()
        .filter(|c| data.combos_std.contains(&c.combination.0))
        .collect();
    let mut out = ConcreteResults::default();
    // 0.21 item 287: approximate section bases are counted and named.
    let (mut n_tapered_i_end, mut n_bounding_rect) = (0usize, 0usize);
    for (mi, m) in model.members().iter().enumerate() {
        let mut par_in = data.param_for(m.id.0);
        if par_in.exclude {
            out.n_skipped += 1;
            continue;
        }
        let mut early_warnings: Vec<String> = Vec::new();
        // Frame-K effective length (building round): overrides the
        // manual kx/ky; explicit l0x/l0y in member_params still win.
        // 0.21 item 268: capped K and the manual-K fallback are named
        // (the SRC path already warned on capped; RC was silent).
        if par_in.k_source == 1 {
            let braced = match par_in.braced {
                0 => false,
                1 => true,
                _ => model.loads().building.frame_braced,
            };
            let fk = crate::building_design::frame_k(model, m.id, braced);
            if let Some(fk) = fk {
                par_in.kx = fk.kx;
                par_in.ky = fk.ky;
            }
            early_warnings.extend(frame_k_warnings(fk, par_in.kx, par_in.ky));
        }
        let Some(sec) = section_of(model, m, &par_in) else {
            out.n_skipped += 1;
            continue;
        };
        let Some(res) = resolve_materials(model, data, m, &par_in) else {
            out.n_skipped += 1;
            continue;
        };
        let len_m = model.member_length(m.id).unwrap_or(0.0);
        if len_m <= 0.0 {
            out.n_skipped += 1;
            continue;
        }
        let par = member_params(data, &par_in, &sec, len_m);
        let mat_values = res.mat;
        let mut best: HashMap<CheckKind, ConcreteRow> = HashMap::new();
        let mut member_warnings: Vec<String> = early_warnings;
        match section_basis(model, m) {
            SectionBasis::TaperedIEnd => {
                n_tapered_i_end += 1;
                member_warnings.push(trf!(
                    "tapered section checked at the i-end section only (partial)",
                    "变截面仅按 i 端截面验算（partial）"
                ));
            }
            SectionBasis::BoundingRect => {
                n_bounding_rect += 1;
                member_warnings.push(trf!(
                    "Value/PSC/DB section checked as its width×depth bounding rectangle (partial)",
                    "数值/PSC/DB 截面按宽×高包络矩形验算（partial）"
                ));
            }
            SectionBasis::Exact => {}
        }
        let mut required = Required::default();
        let consider = |res: &gb::MemberResult,
                        combo: &str,
                        pos: u8,
                        kinds: Option<&[CheckKind]>,
                        best: &mut HashMap<CheckKind, ConcreteRow>| {
            for c in &res.checks {
                if kinds.is_some_and(|ks| !ks.contains(&c.kind)) {
                    continue;
                }
                let row = ConcreteRow {
                    member: m.id.0,
                    kind: c.kind,
                    ratio: c.ratio,
                    demand: c.demand,
                    capacity: c.capacity,
                    combo: combo.to_string(),
                    position: pos,
                    detail: c.detail.clone(),
                };
                match best.get(&c.kind) {
                    Some(old) if old.ratio >= row.ratio => {}
                    _ => {
                        best.insert(c.kind, row);
                    }
                }
            }
        };
        for combo in &uls {
            let sides: Vec<(&FrameAnalysisResult3D, String)> = match &combo.min {
                Some(mn) => vec![
                    (&combo.result, format!("{} (max)", combo.name)),
                    (mn, format!("{} (min)", combo.name)),
                ],
                None => vec![(&combo.result, combo.name.clone())],
            };
            for (r, label) in sides {
                if mi >= r.member_end_forces.len() {
                    continue;
                }
                let (mut forces, mut weak) = member_forces(r, mi, len_m);
                // W1 Scale Up Factor for Column: ULS design moments
                // (strong + weak axis) scaled before every check;
                // axial/shear untouched, serviceability untouched.
                let scale_up = if par_in.column_scale_up > 0.0 {
                    par_in.column_scale_up
                } else {
                    data.column_scale_up_default
                };
                if scale_up != 1.0 {
                    for fc in &mut forces {
                        fc.m *= scale_up;
                    }
                    for w in &mut weak {
                        *w *= scale_up;
                    }
                    let note = trf!(
                        "column scale-up factor {scale_up:.3} applied to ULS design moments (W1, partial)",
                        "柱弯矩放大系数 {scale_up:.3} 已用于 ULS 设计弯矩（W1，partial）"
                    );
                    if !member_warnings.contains(&note) {
                        member_warnings.push(note);
                    }
                }
                // End moments for Cm·ηns: (smaller, larger) signed.
                let (m_small, m_big, big_pos) = if forces[0].m.abs() >= forces[2].m.abs() {
                    (forces[2].m, forces[0].m, 0usize)
                } else {
                    (forces[0].m, forces[2].m, 2usize)
                };
                // Weak-axis end moments for biaxial magnification.
                let (w_small, w_big, w_big_pos) = if weak[0].abs() >= weak[2].abs() {
                    (weak[2], weak[0], 0usize)
                } else {
                    (weak[0], weak[2], 2usize)
                };
                for (pos, fc) in forces.iter().enumerate() {
                    if fc.n >= 0.0
                        && weak[pos].abs() > 0.1 * fc.m.abs().max(1.0)
                        && weak[pos].abs() > 1e6
                        && !member_warnings.iter().any(|w| w.contains("biaxial"))
                    {
                        member_warnings.push(
                            "weak-axis moment significant in tension: biaxial tension not modelled"
                                .to_string(),
                        );
                    }
                    let m_end = if pos == big_pos && fc.n < 0.0 {
                        Some((m_small, m_big))
                    } else {
                        None
                    };
                    let res = gb::check_member(&sec, &res.mat, &par, fc, m_end, None, &coeff);
                    for w in &res.warnings {
                        let w = w.to_string();
                        if !member_warnings.contains(&w) {
                            member_warnings.push(w);
                        }
                    }
                    required.as_bot = required.as_bot.max(res.required.as_bot);
                    required.as_top = required.as_top.max(res.required.as_top);
                    required.av_s = required.av_s.max(res.required.av_s);
                    required.insufficient |= res.required.insufficient;
                    consider(&res, &label, pos as u8, None, &mut best);
                    // Biaxial eccentric compression (§6.2.21 contour):
                    // strong/weak moments magnified per axis at the
                    // governing end, position moments elsewhere.
                    if fc.n < 0.0 {
                        let nc = -fc.n * coeff.gamma0;
                        let (i_strong, i_weak) = sec.radii();
                        let mx = if pos == big_pos {
                            gb::magnified_moment(
                                m_small * coeff.gamma0,
                                m_big * coeff.gamma0,
                                nc,
                                par.l0x,
                                i_strong,
                                sec.h,
                                (sec.h - par.a_s).max(1.0),
                                sec.area(),
                                &mat_values,
                                &coeff,
                            )
                            .0
                            .copysign(m_big)
                        } else {
                            fc.m * coeff.gamma0
                        };
                        let my = if pos == w_big_pos {
                            gb::magnified_moment(
                                w_small * coeff.gamma0,
                                w_big * coeff.gamma0,
                                nc,
                                par.l0y,
                                i_weak,
                                sec.b,
                                (sec.b - par.a_s).max(1.0),
                                sec.area(),
                                &mat_values,
                                &coeff,
                            )
                            .0
                            .copysign(w_big)
                        } else {
                            weak[pos] * coeff.gamma0
                        };
                        let as_side = if par_in.as_side > 0.0 {
                            par_in.as_side
                        } else {
                            (par.as_bot + par.as_top) / 2.0
                        };
                        if let Some(chk) =
                            gb::biaxial_check(&sec, &mat_values, &par, nc, mx, my, as_side, &coeff)
                        {
                            let row = ConcreteRow {
                                member: m.id.0,
                                kind: chk.kind,
                                ratio: chk.ratio,
                                demand: chk.demand,
                                capacity: chk.capacity,
                                combo: label.clone(),
                                position: pos as u8,
                                detail: chk.detail.clone(),
                            };
                            match best.get(&chk.kind) {
                                Some(old) if old.ratio >= row.ratio => {}
                                _ => {
                                    best.insert(chk.kind, row);
                                }
                            }
                        }
                    }
                }
            }
        }
        // Serviceability: crack width + deflection from quasi-permanent
        // combinations (Mk from standard combinations when given).
        for combo in &quasi {
            let sides: Vec<(&FrameAnalysisResult3D, String)> = match &combo.min {
                Some(mn) => vec![
                    (&combo.result, format!("{} (max)", combo.name)),
                    (mn, format!("{} (min)", combo.name)),
                ],
                None => vec![(&combo.result, combo.name.clone())],
            };
            for (r, label) in sides {
                if mi >= r.member_end_forces.len() {
                    continue;
                }
                let (forces, _) = member_forces(r, mi, len_m);
                let dr = deflection_ratio(r, mi, len_m);
                for (pos, fc) in forces.iter().enumerate() {
                    let mk = std_combos
                        .iter()
                        .filter_map(|c| {
                            if mi < c.result.member_end_forces.len() {
                                Some(member_forces(&c.result, mi, len_m).0[pos].m.abs())
                            } else {
                                None
                            }
                        })
                        .fold(0.0f64, f64::max);
                    let svc = ServiceForces {
                        nq: fc.n,
                        mq: fc.m,
                        mk,
                        defl_ratio_elastic: if pos == 1 { dr } else { None },
                    };
                    let zero = Forces::default();
                    let res =
                        gb::check_member(&sec, &res.mat, &par, &zero, None, Some(&svc), &coeff);
                    consider(
                        &res,
                        &label,
                        pos as u8,
                        Some(&[CheckKind::CrackWidth, CheckKind::Deflection]),
                        &mut best,
                    );
                }
            }
        }
        let mut rows: Vec<ConcreteRow> = CheckKind::ALL
            .iter()
            .filter_map(|k| best.remove(k))
            .collect();
        let governing = rows
            .iter()
            .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
            .cloned();
        out.members.push(ConcreteMemberSummary {
            member: m.id.0,
            concrete: res.concrete.clone(),
            rebar: res.rebar.clone(),
            section: format!("{:.0}×{:.0}", sec.b, sec.h),
            governing: governing.as_ref().map(|g| g.kind),
            ratio: governing.as_ref().map_or(0.0, |g| g.ratio),
            combo: governing.map_or(String::new(), |g| g.combo),
            required,
            design_mode: par.design_mode,
            warnings: member_warnings,
        });
        out.rows.append(&mut rows);
    }
    if n_tapered_i_end > 0 {
        out.warnings.push(trf!(
            "{n_tapered_i_end} tapered member(s) checked at the i-end section only (partial)",
            "{n_tapered_i_end} 个变截面构件仅按 i 端截面验算（partial）"
        ));
    }
    if n_bounding_rect > 0 {
        out.warnings.push(trf!(
            "{n_bounding_rect} member(s) with Value/PSC/DB sections checked as width×depth bounding rectangles (partial)",
            "{n_bounding_rect} 个数值/PSC/DB 截面构件按宽×高包络矩形验算（partial）"
        ));
    }
    if out.members.is_empty() {
        out.warnings.push(trf!(
            "no RC members found (assign a concrete material and a rectangular/T/I/circular section first)",
            "没有找到钢筋混凝土构件（请先赋予混凝土材料和矩形/T形/I形/圆形截面）"
        ));
    }
    Ok(out)
}

// ── Demo model ───────────────────────────────────────────────────────────

/// RC frame demo: 2 bays × 3 storeys, C40 columns 400×400, C30 beams
/// 300×600, DL / LL / Wind cases and ULS / quasi-permanent / standard
/// design combinations, with given reinforcement.
pub fn concrete_demo_frame() -> EditModel {
    use crate::edit_model::{LoadCaseId, MemberId, NodeId, SupportSpec};
    use crate::properties::{MATERIAL_DB, MaterialId, MaterialProp};
    let mut m = EditModel::new();
    let mk_mat = |m: &mut EditModel, grade: &str| {
        let row = MATERIAL_DB
            .iter()
            .find(|r| r.standard == "GB 50010-2010" && r.grade == grade)
            .unwrap();
        m.add_material(MaterialProp::from_db(MaterialId(0), row))
            .unwrap()
    };
    let col_mat = mk_mat(&mut m, "C40");
    let beam_mat = mk_mat(&mut m, "C30");
    let col_sec = m
        .add_section(
            "C400x400",
            SectionShape::User(UserShape::SolidRect { b: 0.400, h: 0.400 }),
        )
        .unwrap();
    let beam_sec = m
        .add_section(
            "B300x600",
            SectionShape::User(UserShape::SolidRect { b: 0.300, h: 0.600 }),
        )
        .unwrap();
    let (bay, storey, ns) = (7.5, 3.6, 3usize);
    let mut grid = vec![vec![NodeId(0); 3]; ns + 1];
    for (k, row) in grid.iter_mut().enumerate() {
        for (i, n) in row.iter_mut().enumerate() {
            *n = m.add_node(i as f64 * bay, 0.0, k as f64 * storey).unwrap();
        }
    }
    let mut columns: Vec<MemberId> = Vec::new();
    let mut beams: Vec<MemberId> = Vec::new();
    for k in 1..=ns {
        for i in 0..3 {
            columns.push(m.add_member(grid[k - 1][i], grid[k][i]).unwrap());
        }
        for i in 0..2 {
            let (a, b) = (grid[k][i], grid[k][i + 1]);
            let (pa, pb) = (m.node(a).unwrap().clone(), m.node(b).unwrap().clone());
            let mid = m.add_node((pa.x + pb.x) / 2.0, 0.0, pa.z).unwrap();
            beams.push(m.add_member(a, mid).unwrap());
            beams.push(m.add_member(mid, b).unwrap());
        }
    }
    for &n in &grid[0] {
        m.set_support(n, SupportSpec::fixed()).unwrap();
    }
    m.assign_properties(&columns, Some(col_mat), Some(col_sec))
        .unwrap();
    m.assign_properties(&beams, Some(beam_mat), Some(beam_sec))
        .unwrap();
    m.set_case_self_weight(LoadCaseId(0), true).unwrap();
    let ll = m.add_load_case("LL").unwrap();
    let wind = m.add_load_case("Wind").unwrap();
    use crate::edit_model::MemberUniformLoad3D;
    m.set_active_case(LoadCaseId(0)).unwrap();
    for &id in &beams {
        m.set_member_uniform_load(id, MemberUniformLoad3D::new(0.0, 0.0, -18e3))
            .unwrap();
    }
    m.set_active_case(ll).unwrap();
    for &id in &beams {
        m.set_member_uniform_load(id, MemberUniformLoad3D::new(0.0, 0.0, -12e3))
            .unwrap();
    }
    m.set_active_case(wind).unwrap();
    for row in &grid[1..=ns] {
        m.set_nodal_load(
            row[0],
            crate::edit_model::NodalLoadSpec::new(28e3, 0.0, 0.0, 0.0, 0.0, 0.0),
        )
        .unwrap();
    }
    m.set_active_case(LoadCaseId(0)).unwrap();
    use crate::edit_model::ComboTerm;
    let mk = |m: &mut EditModel, name: &str, terms: &[(LoadCaseId, f64)]| {
        let id = m.add_load_combination(name).unwrap();
        m.set_combination_terms(
            id,
            terms
                .iter()
                .map(|&(case, factor)| ComboTerm { case, factor })
                .collect(),
        )
        .unwrap();
        id.0
    };
    let uls1 = mk(&mut m, "ULS1", &[(LoadCaseId(0), 1.3), (ll, 1.5)]);
    let uls2 = mk(
        &mut m,
        "ULS2",
        &[(LoadCaseId(0), 1.3), (wind, 1.5), (ll, 0.9)],
    );
    let quasi = mk(&mut m, "Quasi", &[(LoadCaseId(0), 1.0), (ll, 0.4)]);
    let std_c = mk(&mut m, "Std", &[(LoadCaseId(0), 1.0), (ll, 1.0)]);
    m.edit_loads(|l| {
        l.concrete.combos_uls = vec![uls1, uls2];
        l.concrete.combos_quasi = vec![quasi];
        l.concrete.combos_std = vec![std_c];
        for &id in &columns {
            l.concrete.members.push(MemberDesignParam {
                member: id.0,
                kx: 1.2,
                as_bot: 1608.0,
                as_top: 1608.0,
                stirrup_spacing: 100.0,
                bar_dia: 20.0,
                ..Default::default()
            });
        }
        for &id in &beams {
            l.concrete.members.push(MemberDesignParam {
                member: id.0,
                as_bot: 1963.0,
                as_top: 1520.0,
                stirrup_spacing: 150.0,
                bar_dia: 25.0,
                ..Default::default()
            });
        }
    })
    .unwrap();
    m
}

#[cfg(test)]
#[path = "concrete_design_tests.rs"]
mod tests;
