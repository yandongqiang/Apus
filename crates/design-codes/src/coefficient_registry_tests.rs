//! Master benchmark★ (0.20a): mechanical coefficient reconciliation.
//!
//! Asserts the registry set vs GUI-editable set difference is empty
//! at the design-codes level (the structural-model mirror/GUI side
//! is asserted in structural-model's census test):
//!
//! * every editable set has unique keys, finite defaults, non-empty
//!   label/source;
//! * source scan: every `*Coefficients` / parameter struct in this
//!   crate has exactly the fields its provenance table lists (a new
//!   field without provenance, or a new coefficient struct not
//!   registered, fails);
//! * source scan: every top-level numeric/array `const` is either an
//!   explicit named constant exception or the default source of a
//!   GUI-editable field (a new hard-coded table fails);
//! * source scan: every module in `lib.rs` is registered here (a new
//!   design module without census disposition fails).
//!
//! What it does **not** catch (stated in the module docs): a new
//! formula-internal literal or an embedded table written as match
//! arms / array literals inside a function body.

use super::*;
use std::collections::BTreeSet;

const SOURCES: &[(&str, &str)] = &[
    ("aisc360", include_str!("aisc360.rs")),
    ("bridge_design", include_str!("bridge_design.rs")),
    ("composite", include_str!("composite.rs")),
    ("connections", include_str!("connections.rs")),
    ("en1993", include_str!("en1993.rs")),
    ("frame_length", include_str!("frame_length.rs")),
    ("gb50010", include_str!("gb50010.rs")),
    ("gb50011", include_str!("gb50011.rs")),
    ("gb50017", include_str!("gb50017.rs")),
    ("isolation", include_str!("isolation.rs")),
    ("jtg_d60", include_str!("jtg_d60.rs")),
    ("materials", include_str!("materials.rs")),
    ("plate_rc", include_str!("plate_rc.rs")),
    ("prestress", include_str!("prestress.rs")),
    ("psc_design", include_str!("psc_design.rs")),
    ("src_design", include_str!("src_design.rs")),
    ("stage_section", include_str!("stage_section.rs")),
    ("steel_member", include_str!("steel_member.rs")),
    ("timber", include_str!("timber.rs")),
    ("time_dependent", include_str!("time_dependent.rs")),
    ("toolbox", include_str!("toolbox.rs")),
];

/// Parameter structs whose fields are coefficients, mapped to their
/// registry set.  Structs not listed here and not named
/// `*Coefficients` are inputs/results, not coefficient sets; the
/// scan below fails if a `*Coefficients` struct is missing here.
const STRUCT_SETS: &[(&str, &str, &str)] = &[
    // (module, struct, registry set)
    ("aisc360", "Coefficients", "aisc360"),
    ("bridge_design", "Coefficients", "bridge_design"),
    ("composite", "CompositeCoefficients", "composite"),
    ("connections", "GbConnCoefficients", "connections_gb"),
    ("connections", "AiscConnCoefficients", "connections_aisc"),
    ("en1993", "Coefficients", "en1993"),
    ("frame_length", "Coefficients", "frame_length"),
    ("gb50010", "Coefficients", "gb50010"),
    ("gb50011", "Coefficients", "gb50011"),
    ("gb50017", "Coefficients", "gb50017"),
    ("isolation", "Coefficients", "isolation"),
    ("plate_rc", "Coefficients", "plate_rc"),
    ("prestress", "StrandProperties", "prestress_strand"),
    ("prestress", "AnchorSlipTable", "prestress_anchor_slip"),
    (
        "prestress",
        "TemperatureLossParams",
        "prestress_temperature_loss",
    ),
    (
        "prestress",
        "ElasticShorteningParams",
        "prestress_elastic_shortening",
    ),
    ("prestress", "RelaxationParams", "prestress_relaxation"),
    (
        "prestress",
        "CreepShrinkageLossParams",
        "prestress_creep_shrinkage_loss",
    ),
    ("psc_design", "DesignCoefficients", "psc_design"),
    ("src_design", "Coefficients", "src_design"),
    ("timber", "GbCoefficients", "timber_gb"),
    ("timber", "Ec5Coefficients", "timber_ec5"),
    (
        "time_dependent",
        "CreepShrinkageCoefficients",
        "time_dependent_shared",
    ),
    ("toolbox", "T2Coefficients", "toolbox_t2"),
];

fn struct_f64_fields(src: &str, name: &str) -> Vec<String> {
    let needle = format!("pub struct {name} {{");
    let start = src
        .find(&needle)
        .unwrap_or_else(|| panic!("struct {name} not found"))
        + needle.len();
    let body = &src[start..];
    let end = body.find("\n}\n").expect("struct end");
    body[..end]
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix("pub ")?;
            let (field, ty) = rest.split_once(':')?;
            (ty.trim() == "f64,").then(|| field.trim().to_string())
        })
        .collect()
}

#[test]
fn coefficient_census_master_benchmark() {
    let sets = editable_sets();
    // Registry hygiene: unique module keys, unique row keys, finite
    // defaults, provenance present.
    let mut modules = BTreeSet::new();
    for set in &sets {
        assert!(modules.insert(set.module), "duplicate set {}", set.module);
        assert!(!set.rows.is_empty(), "empty set {}", set.module);
        let mut keys = BTreeSet::new();
        for r in &set.rows {
            assert!(keys.insert(r.key), "duplicate key {}.{}", set.module, r.key);
            assert!(
                r.default.is_finite(),
                "non-finite default {}.{}",
                set.module,
                r.key
            );
            assert!(!r.label.is_empty() && !r.source.is_empty());
        }
    }
    // Every coefficient struct's fields == its provenance keys.
    for (module, strukt, set_name) in STRUCT_SETS {
        let src = SOURCES.iter().find(|(m, _)| m == module).unwrap().1;
        let mut fields: BTreeSet<String> = struct_f64_fields(src, strukt).into_iter().collect();
        if *strukt == "RelaxationParams" {
            // Array field `time_ratio[5]` is GUI-edited per cell;
            // `time_axis` is the table axis (constant exception).
            for d in [2, 10, 20, 30, 40] {
                fields.insert(format!("time_ratio_{d}d"));
            }
        }
        let rows: BTreeSet<String> = sets
            .iter()
            .find(|s| s.module == *set_name)
            .unwrap_or_else(|| panic!("registry set {set_name} missing"))
            .rows
            .iter()
            .map(|r| r.key.to_string())
            .collect();
        assert_eq!(
            fields, rows,
            "{module}::{strukt} fields vs provenance keys differ (symmetric difference must be empty)"
        );
    }
    // No unregistered *Coefficients struct anywhere in the crate.
    for (module, src) in SOURCES {
        for line in src.lines() {
            if let Some(rest) = line.strip_prefix("pub struct ") {
                let name = rest.split_whitespace().next().unwrap_or("");
                // FrictionCoefficients is a result (μ, k actually
                // used), not a coefficient set.
                if name.ends_with("Coefficients") && name != "FrictionCoefficients" {
                    assert!(
                        STRUCT_SETS
                            .iter()
                            .any(|(m, s, _)| m == module && *s == name),
                        "unregistered coefficient struct {module}::{name} — add provenance + registry entry"
                    );
                }
            }
        }
    }
    // Every top-level numeric/array const is dispositioned.
    let exceptions = constant_exceptions();
    for (module, src) in SOURCES {
        for line in src.lines() {
            let rest = line
                .strip_prefix("pub const ")
                .or_else(|| line.strip_prefix("const "));
            let Some(rest) = rest else { continue };
            if rest.starts_with("fn ") {
                continue;
            }
            let Some((name, ty)) = rest.split_once(':') else {
                continue;
            };
            let ty = ty.trim();
            if ty.starts_with("&str") || ty.starts_with("fn") {
                continue;
            }
            let qualified = format!("{module}::{}", name.trim());
            let dispositioned = EDITABLE_DEFAULT_CONSTS.contains(&qualified.as_str())
                || exceptions.iter().any(|e| e.name.contains(&qualified));
            assert!(
                dispositioned,
                "undispositioned constant {qualified} — GUI-ize it or register an explicit exception"
            );
        }
    }
    // Every lib.rs module is registered (editable set, exception, or
    // the registry itself / shared member types).
    let lib = include_str!("lib.rs");
    for line in lib.lines() {
        if let Some(rest) = line.strip_prefix("pub mod ") {
            let module = rest.trim_end_matches(';').trim();
            let known =
                module == "coefficient_registry" || SOURCES.iter().any(|(m, _)| *m == module);
            assert!(
                known,
                "module {module} not in the coefficient census — disposition its coefficients"
            );
        }
    }
    // Census numbers are pinned so silent drift is visible in review.
    let (editable, set_count, exception_count) = census();
    assert_eq!(set_count, 28);
    for set in &sets {
        println!("{} {}", set.module, set.rows.len());
    }
    assert_eq!(editable, 738, "editable coefficient census");
    assert_eq!(exception_count, exceptions.len());
}

#[test]
fn modified_marking_and_validation_benchmarks() {
    let rows = crate::gb50017::Coefficients::provenance();
    let d = crate::gb50017::Coefficients::default();
    // Negative benchmark: all-default → no marking.
    let vals = [("gamma_x_i", d.gamma_x_i), ("e_mpa", d.e_mpa)];
    assert!(modified_markdown("gb50017", &rows, &vals).is_empty());
    // Edited coefficient → marking with value, default, provenance.
    let vals = [("gamma_x_i", 1.20)];
    let md = modified_markdown("gb50017", &rows, &vals);
    assert!(md.contains("User-modified"), "{md}");
    assert!(md.contains("gamma_x_i") && md.contains("1.2"), "{md}");
    assert!(md.contains("1.05"), "default shown: {md}");
    assert!(md.contains("GB 50017"), "provenance shown: {md}");
    // Illegal values: named refusal, no clamp.
    assert!(validate_values("gb50017", &rows, &[("gamma_x_i", f64::NAN)]).is_err());
    assert!(validate_values("gb50017", &rows, &[("gamma_x_i", 0.0)]).is_err());
    assert!(validate_values("gb50017", &rows, &[("gamma_x_i", -1.0)]).is_err());
    assert!(validate_values("gb50017", &rows, &[("nope", 1.0)]).is_err());
    assert!(validate_values("gb50017", &rows, &[("gamma_x_i", 1.2)]).is_ok());
    // Allow-zero switch stays legal.
    let trows = crate::timber::GbCoefficients::provenance();
    assert!(validate_values("timber_gb", &trows, &[("phi_form", 0.0)]).is_ok());
}
