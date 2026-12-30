//! Coefficient census / registry (0.20a design-coefficient hardening).
//!
//! Every code-derived coefficient in the design paths is dispositioned
//! exactly one of two ways:
//!
//! * **GUI-editable** — a field of a parameter struct with a
//!   `provenance()` entry (default + verification status + source),
//!   exposed in a design dialog coefficient grid with Reset, persisted
//!   in the project (serde mirror, additive), undoable through the
//!   dialog draft.  [`editable_sets`] aggregates every such set.
//! * **Explicit named constant exception** — a table body that is not
//!   edited cell-by-cell (material/grade tables whose *effective*
//!   values are editable per material via override, the GB 50010
//!   Table 6.2.15 φ table, preset/axis tables, numerical constants).
//!   [`constant_exceptions`] lists each one with provenance and the
//!   reason it is not a coefficient-grid field.
//!
//! Boundary of the census (stated honestly): formula-internal numeric
//! literals that are part of a formula's structure (exponents, the
//! 0.38 in λpf = 0.38√(E/Fy), geometric 1/2, …) are not separate
//! coefficients and are not individually editable; the formula as a
//! whole carries the module's verification status.  The master
//! benchmark (`coefficient_registry_tests`) mechanically catches:
//! a new `*Coefficients`/`*Params` struct or field without a
//! provenance entry, a provenance set not registered here, a new
//! top-level numeric/array `const` in this crate not dispositioned
//! here, and a new module not registered here.  It does **not** catch
//! a new formula-internal literal or a new embedded table written as
//! match arms / array literals inside a function body — those remain
//! a review responsibility (0.20a GUI-ized the ones found by audit:
//! GB 50011 Tg / λv / stirrup-limit tables, EC5 kmod/kdef, GB 50017
//! flange/box/pipe class limits + E, bridge bearing thresholds,
//! isolation device damping cap, toolbox solid-rectangle torsion
//! α/β table, timber notch ratio, JTG D60 provenance).

use crate::time_dependent::{ParamInfo, VerificationStatus};

/// One GUI-editable coefficient set: module key + provenance rows.
pub struct EditableSet {
    /// Stable module/set key, e.g. `"gb50017"`.
    pub module: &'static str,
    /// Provenance rows (key, label, unit, default, status, source).
    pub rows: Vec<ParamInfo>,
}

/// Every GUI-editable coefficient set in this crate.  The structural-
/// model mirrors (`fields_mut`) must match these key sets exactly —
/// asserted by the master benchmark in structural-model.
pub fn editable_sets() -> Vec<EditableSet> {
    let s = |module, rows| EditableSet { module, rows };
    vec![
        s("aisc360", crate::aisc360::Coefficients::provenance()),
        s(
            "bridge_design",
            crate::bridge_design::Coefficients::provenance(),
        ),
        s(
            "composite",
            crate::composite::CompositeCoefficients::provenance(),
        ),
        s(
            "connections_gb",
            crate::connections::GbConnCoefficients::provenance(),
        ),
        s(
            "connections_aisc",
            crate::connections::AiscConnCoefficients::provenance(),
        ),
        s("en1993", crate::en1993::Coefficients::provenance()),
        s(
            "frame_length",
            crate::frame_length::Coefficients::provenance(),
        ),
        s("gb50010", crate::gb50010::Coefficients::provenance()),
        s("gb50011", crate::gb50011::Coefficients::provenance()),
        s("gb50017", crate::gb50017::Coefficients::provenance()),
        s("isolation", crate::isolation::Coefficients::provenance()),
        s("jtg_d60", crate::jtg_d60::Params::provenance()),
        s("plate_rc", crate::plate_rc::Coefficients::provenance()),
        s(
            "prestress_strand",
            crate::prestress::StrandProperties::provenance(),
        ),
        s(
            "prestress_duct_friction",
            crate::prestress::DuctFrictionTable::provenance(),
        ),
        s(
            "prestress_anchor_slip",
            crate::prestress::AnchorSlipTable::provenance(),
        ),
        s(
            "prestress_temperature_loss",
            crate::prestress::TemperatureLossParams::provenance(),
        ),
        s(
            "prestress_elastic_shortening",
            crate::prestress::ElasticShorteningParams::provenance(),
        ),
        s(
            "prestress_relaxation",
            crate::prestress::RelaxationParams::provenance(),
        ),
        s(
            "prestress_creep_shrinkage_loss",
            crate::prestress::CreepShrinkageLossParams::provenance(),
        ),
        s(
            "psc_design",
            crate::psc_design::DesignCoefficients::provenance(),
        ),
        s("src_design", crate::src_design::Coefficients::provenance()),
        s("timber_gb", crate::timber::GbCoefficients::provenance()),
        s("timber_ec5", crate::timber::Ec5Coefficients::provenance()),
        s(
            "time_dependent_shared",
            crate::time_dependent::CreepShrinkageCoefficients::provenance(),
        ),
        s(
            "time_dependent_jtg",
            crate::time_dependent::Jtg3362CreepShrinkage::provenance(),
        ),
        s(
            "time_dependent_ceb",
            crate::time_dependent::CebFip1990CreepShrinkage::provenance(),
        ),
        s("toolbox_t2", crate::toolbox::T2Coefficients::provenance()),
    ]
}

/// A named constant table/value that is deliberately not a
/// coefficient-grid field, with provenance and justification.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstantException {
    /// Stable name, e.g. `"gb50010::PHI_TABLE"`.
    pub name: &'static str,
    /// Verification status of the table body.
    pub status: VerificationStatus,
    /// Source / provenance.
    pub source: &'static str,
    /// Why it is a constant exception rather than GUI-editable, and
    /// how the user overrides the effective value where applicable.
    pub reason: &'static str,
}

const MAT_REASON: &str = "material/grade table body (constant); the effective design values are editable per material via override fields (0 = table value) in the design dialogs";
const AXIS_REASON: &str =
    "table axis / preset abscissa, not a coefficient; the selected/entered value is user-editable";

/// Every explicit named constant exception in the design paths.
pub fn constant_exceptions() -> Vec<ConstantException> {
    use VerificationStatus::*;
    let e = |name, status, source, reason| ConstantException {
        name,
        status,
        source,
        reason,
    };
    vec![
        e(
            "gb50010::PHI_TABLE",
            VerifiedSecondary,
            "GB 50010-2010 Table 6.2.15 (verified-secondary)",
            "stability-coefficient table body, stated exception since X4c; l0/i beyond the table clamps to the last row with a named member warning (existing φ clamp warning, kept)",
        ),
        e(
            "gb50010::alpha1/beta1/beta_c",
            Verified,
            "GB 50010-2010 §6.2.6 / §6.3.1 (verified, C50/C80 anchors with linear interpolation)",
            "verified stress-block factor functions of concrete grade, not free coefficients; grade values themselves are override-editable",
        ),
        e(
            "materials::MATERIAL_DB",
            Partial,
            "bundled material database rows, each row carrying its own verification status",
            MAT_REASON,
        ),
        e(
            "gb50017::GRADES",
            Partial,
            "GB 50017-2017 Table 4.4.1 (Q420/Q460 rows partial)",
            MAT_REASON,
        ),
        e(
            "aisc360::GRADES",
            VerifiedSecondary,
            "AISC 360 grade table (Fy/Fu)",
            MAT_REASON,
        ),
        e(
            "en1993::GRADES",
            Partial,
            "EN 1993-1-1 grade table (fy/fu by thickness band, partial)",
            MAT_REASON,
        ),
        e(
            "connections::GB_CONN_STEELS",
            Partial,
            "GB 50017-2017 Ch. 11 connection steel values (partial)",
            MAT_REASON,
        ),
        e(
            "connections::GB_BOLT_GRADES",
            Partial,
            "GB 50017-2017 bolt grade values (partial)",
            MAT_REASON,
        ),
        e(
            "connections::gb_pretension_kn table",
            Partial,
            "GB 50017-2017 high-strength bolt pretension by grade/diameter (partial)",
            "table body; effective pretension editable via pretension_override_kn (0 = table)",
        ),
        e(
            "connections::AISC_BOLT_GROUPS",
            VerifiedSecondary,
            "AISC 360 Ch. J bolt group values",
            MAT_REASON,
        ),
        e(
            "timber::GB_GRADES",
            Partial,
            "GB 50005-2017 timber grade design values (partial rows labelled in GUI)",
            MAT_REASON,
        ),
        e(
            "timber::EC5_CLASSES",
            Partial,
            "EN 338 / EN 1995 strength-class values (partial)",
            MAT_REASON,
        ),
        e(
            "timber::GB_KL_PRESETS",
            Verified,
            "GB 50005-2017 Table 5.1.5 length-factor presets (printed p.33)",
            AXIS_REASON,
        ),
        e(
            "psc_design::FCK",
            Verified,
            "JTG 3362-2018 Tables 3.1.3/3.1.4/3.1.5",
            MAT_REASON,
        ),
        e(
            "psc_design::FTK",
            Verified,
            "JTG 3362-2018 Tables 3.1.3/3.1.4/3.1.5",
            MAT_REASON,
        ),
        e(
            "psc_design::FCD",
            Verified,
            "JTG 3362-2018 Tables 3.1.3/3.1.4/3.1.5",
            MAT_REASON,
        ),
        e(
            "psc_design::FTD",
            Verified,
            "JTG 3362-2018 Tables 3.1.3/3.1.4/3.1.5",
            MAT_REASON,
        ),
        e(
            "psc_design::EC",
            Verified,
            "JTG 3362-2018 Tables 3.1.3/3.1.4/3.1.5",
            MAT_REASON,
        ),
        e(
            "psc_design::CONCRETE_GRADES",
            Verified,
            "JTG 3362-2018 concrete grade axis C25–C80",
            AXIS_REASON,
        ),
        e(
            "psc_design::RebarGrade/TendonSteel values",
            Partial,
            "JTG 3362-2018 rebar/tendon design values (partial)",
            MAT_REASON,
        ),
        e(
            "gb50010::concrete_grades/rebar_grades",
            Verified,
            "GB 50010-2010 Tables 4.1.4/4.1.5/4.2.2-1/4.2.3-1/4.2.5 via materials database",
            MAT_REASON,
        ),
        e(
            "jtg_d60::STANDARD_TRUCK",
            Verified,
            "JTG D60-2015 Table 4.3.1-3 standard 550 kN vehicle (30/120/120/140/140 kN, 3+1.4+7+1.4 m) — verified 2026-12-30",
            "vehicle definition preset; vehicles are user-editable in Moving Load",
        ),
        e(
            "time_dependent::table axes (h/t0/RH/fly-ash)",
            Verified,
            "JTG 3362-2018 Appendix C Tables C.1.2/C.2.2 axes",
            AXIS_REASON,
        ),
        e(
            "prestress::GAUSS8",
            Verified,
            "8-point Gauss–Legendre quadrature nodes/weights (numerical constant, not a code value)",
            "numerical integration constant, not code-derived",
        ),
        e(
            "materials::MPA",
            Verified,
            "unit conversion constants (1 MPa = 1e6 Pa), not code values",
            "unit conversion, not code-derived",
        ),
        e(
            "materials::GPA",
            Verified,
            "unit conversion constants (1 MPa = 1e6 Pa), not code values",
            "unit conversion, not code-derived",
        ),
        e(
            "materials::Q235_D64",
            Partial,
            "steel thickness-band rows feeding MATERIAL_DB (partial)",
            MAT_REASON,
        ),
        e(
            "materials::Q345_D64",
            Partial,
            "steel thickness-band rows feeding MATERIAL_DB (partial)",
            MAT_REASON,
        ),
        e(
            "stage_section::SECTION_BASIS_DEFAULT",
            Partial,
            "default section-basis index (GUI-selectable)",
            AXIS_REASON,
        ),
        e(
            "stage_section::SECTION_BASIS",
            Partial,
            "section-basis labels (text, no numeric coefficient)",
            "label table, no numeric coefficient",
        ),
    ]
}

/// Top-level numeric/array `const` names in this crate that are the
/// *default source* of a GUI-editable field (not exceptions): the
/// editable field carries the value; the const only seeds `Default`.
pub const EDITABLE_DEFAULT_CONSTS: &[&str] = &[
    "aisc360::E_STEEL",
    "en1993::E_STEEL",
    "en1993::G_STEEL",
    "gb50017::E_STEEL",
    "jtg_d60::PK_SHEAR_FACTOR",
    "jtg_d60::LANE_FACTORS",
    "isolation::ZETA_DEVICE_CAP_DEFAULT",
];

/// Coefficients for which 0 is a meaningful user value even though
/// the code default is positive (additive increments, physical
/// zero).  Every other positive-default coefficient must stay
/// positive; a zero/negative/non-finite value is a named refusal,
/// never a silent clamp.  `(module, key, reason)`.
pub const ALLOW_ZERO: &[(&str, &str, &str)] = &[
    ("composite", "creep_phi", "no creep is a physical choice"),
    (
        "composite",
        "shrinkage_strain",
        "no shrinkage is a physical choice",
    ),
    (
        "gb50011",
        "tg_rare_add",
        "additive rare-earthquake Tg increment",
    ),
    (
        "gb50011",
        "col_rho_min_corner_add",
        "additive corner-column increment",
    ),
    (
        "bridge_design",
        "movement_shrinkage_strain",
        "no shrinkage movement is a physical choice",
    ),
    (
        "bridge_design",
        "movement_creep_strain",
        "no creep movement is a physical choice",
    ),
    (
        "composite",
        "thermal_alpha",
        "no thermal expansion is a physical choice",
    ),
    (
        "timber_gb",
        "phi_form",
        "0 selects the GB 50005-2003 segmented φ form (documented switch)",
    ),
    (
        "timber_ec5",
        "creep_mult",
        "0 = auto (1 + kdef), documented in the field",
    ),
];

fn allow_zero(module: &str, key: &str) -> bool {
    ALLOW_ZERO.iter().any(|(m, k, _)| *m == module && *k == key)
}

/// Validate user-edited coefficient values against their provenance
/// defaults.  Named bilingual refusal (X4 disposition): non-finite
/// always refused; sign must match the code default (positive
/// default ⇒ positive value, except [`ALLOW_ZERO`] and zero-default
/// override fields which must stay non-negative).  No clamping.
pub fn validate_values(
    module: &str,
    rows: &[ParamInfo],
    values: &[(&str, f64)],
) -> Result<(), String> {
    for (key, v) in values {
        let Some(info) = rows.iter().find(|r| r.key == *key) else {
            return Err(format!(
                "{module} coefficient {key} is not in the coefficient registry / {module} 系数 {key} 不在系数注册表中"
            ));
        };
        if !v.is_finite() {
            return Err(format!(
                "{module} coefficient {key} must be finite (got {v}); refusing to run with a non-finite coefficient / {module} 系数 {key} 必须有限（当前 {v}），拒绝以非有限系数运行"
            ));
        }
        let bad = if info.default > 0.0 {
            if allow_zero(module, key) {
                *v < 0.0
            } else {
                *v <= 0.0
            }
        } else if info.default < 0.0 {
            *v >= 0.0
        } else {
            *v < 0.0
        };
        if bad {
            return Err(format!(
                "{module} coefficient {key} is out of range (got {v}, code default {}); refusing instead of clamping / {module} 系数 {key} 超出范围（当前 {v}，规范默认值 {}），拒绝运行而不做钳制",
                info.default, info.default
            ));
        }
    }
    Ok(())
}

/// Report marking for coefficients the user edited away from the
/// code default: value + default + provenance, so a changed
/// coefficient never poses as the code value.  Empty string when
/// every value equals its default (negative benchmark).
pub fn modified_markdown(module: &str, rows: &[ParamInfo], values: &[(&str, f64)]) -> String {
    let mut out = String::new();
    for (key, v) in values {
        let Some(info) = rows.iter().find(|r| r.key == *key) else {
            continue;
        };
        if *v != info.default {
            if out.is_empty() {
                out.push_str(&format!(
                    "\n> ⚠ **User-modified coefficients 用户修改系数 ({module})** — the values below differ from the code defaults and are **not** code values / 以下数值已偏离规范默认值，**不是**规范值:\n"
                ));
            }
            let unit = if info.unit.is_empty() {
                String::new()
            } else {
                format!(" {}", info.unit)
            };
            out.push_str(&format!(
                "> - `{key}` {} = {v}{unit} (code default 规范默认 {}{unit}; provenance 出处: {}; status 状态: {:?})\n",
                info.label, info.default, info.source, info.status
            ));
        }
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Census totals: (editable coefficient count, editable set count,
/// constant-exception count).
pub fn census() -> (usize, usize, usize) {
    let sets = editable_sets();
    (
        sets.iter().map(|s| s.rows.len()).sum(),
        sets.len(),
        constant_exceptions().len(),
    )
}

#[cfg(test)]
#[path = "coefficient_registry_tests.rs"]
mod tests;
