//! # structural-model
//!
//! The Civil NX model layer, GUI-free (crate-restructure round, 2026-12):
//! the editable model ([`edit_model`]: nodes, elements, plates, properties,
//! boundaries, loads, groups, construction / moving-load / cable data), its
//! undo history, units and UCS, the structure wizards, the project file
//! format ([`persistence`]) and the *analysis assembly* that turns a model
//! into solver input and solver output back into result records
//! ([`app_state::Project`]: linear static, combinations, dynamics, moving
//! load, construction stages incl. creep and tendons, cables, backward CS,
//! PSC design).
//!
//! Layering (no cycles):
//!
//! ```text
//! nx-i18n ─┬─> section-properties ─┬─> structural-analysis ─┐
//!          │                       └─> design-codes ────────┼─> structural-model ─> apus (GUI)
//!          └────────────────────────────────────────────────┘
//! ```
//!
//! This crate must not depend on egui / eframe; `scripts/check-no-egui.sh`
//! and the `no_gui_dependency` test enforce it.  User-facing messages are
//! bilingual through `nx-i18n`; numbers never depend on the language.

pub mod analysis_round;
pub mod app_state;
#[cfg(test)]
mod axis_convention_tests;
pub mod backward;
pub mod boundary;
pub mod boundary_change;
pub mod bridge_design;
pub mod bridge_wizards;
pub mod building_design;
pub mod cable;
pub mod capture;
#[cfg(test)]
mod coefficient_census_tests;
pub mod composite_design;
pub mod concrete_design;
pub mod connection_design;
pub mod cs_ps;
pub mod dxf_model;
pub mod dynamic_loads;
pub mod dynamics;
pub mod edit_history;
pub mod edit_model;
pub mod envelope;
pub mod external_compare;
pub mod free_mesh;
pub mod group_damping;
pub mod ifc;
pub mod ifc_import;
pub mod initial_forces;
pub mod isolation;
pub mod loads;
pub mod mesh_gen;
pub mod mgt;
pub mod model;
pub mod model_check;
pub mod model_compare;
pub mod modeling;
pub mod moving;
pub mod moving_mvb;
pub mod moving_surface;
pub mod nonlinear;
pub mod one_way;
pub mod optimal_design;
pub mod panel_zone;
pub mod persistence;
pub mod plate;
pub mod precamber;
pub mod prestress_data;
pub mod progress;
pub mod project;
pub mod properties;
pub mod psc_design;
pub mod rebar_drawing;
pub mod report;
pub mod result_file;
pub mod result_stats;
pub mod result_view;
pub mod results_export;
pub mod rigid_force;
pub mod sanity;
pub mod section_optimize;
pub mod seismic_design;
pub mod select;
pub mod signal;
pub mod snap;
pub mod soil_spring;
pub mod solid;
pub mod spring_link_force;
pub mod stage;
pub mod steel_design;
pub mod steel_intl_design;
pub mod storey;
pub mod surface_spring;
pub mod table_import;
pub mod table_view;
pub mod timber_design;
pub mod ucs;
pub mod units;
pub mod views;
pub mod w1;
pub mod wizard_foundation;
pub mod wizards;
pub mod x2cheap;
pub mod zup;

/// UI language and string table (crate `nx-i18n`).
pub use nx_i18n as i18n;
pub use nx_i18n::trf;
/// Section layer (crate `section-properties`, module `civil`).
pub use section_properties::civil::section_def;
pub use section_properties::civil::solid as section_solid;

pub use app_state::{AppMessage, MessageLevel, Project};

/// Prominent bilingual deflection-caliber note printed at the top of
/// the GB 50017 / GB 50010 / timber / AISC-EC3 design reports (yan
/// decision 2026-12-14).  Deflection is the element-chord relative
/// value, so a span modelled as several collinear elements
/// underestimates the full-span deflection — a known bias; the
/// full-span curvature redo is deferred.
/// IF initial-force design note printed with the design reports:
/// geometric initial force N0 enters geometric stiffness only and
/// is not part of the design axial forces / reactions (partial,
/// potentially unconservative if N0 is a real preload).
pub const INITIAL_FORCE_DESIGN_NOTE: &str = "> **Initial forces / 初始力**: in GeometricOnly mode N0 (if defined) enters geometric stiffness only and is **not included in design axial forces / reactions** （未计入设计轴力/反力，partial) — if N0 is a real preload, check design forces separately. In Equilibrium (eigenstress) mode the baseline initial forces **are included in design forces exactly once** （平衡型基准已计入设计内力且只计一次） and CS initial forces enter through Summation (CS) by default.\n\n";
pub const DEFLECTION_CHORD_NOTE: &str = "> **Deflection caliber / 挠度口径**: deflection is the element-chord relative value （单元弦线相对值）. A span modelled as several collinear elements therefore **underestimates** the full-span deflection （分段建模会低估整跨挠度） — a known bias. The full-span curvature redo is deferred （整跨曲率重做后置）.\n\n";
/// User-modified coefficient marking for design reports (0.20a):
/// empty when every coefficient equals its code default, otherwise
/// a bilingual block naming each edited coefficient with value,
/// code default and provenance, so a changed coefficient never
/// poses as the code value.
pub fn modified_coeff_markdown(
    module: &str,
    rows: &[design_codes::time_dependent::ParamInfo],
    fields: Vec<(&'static str, &mut f64)>,
) -> String {
    let values: Vec<(&str, f64)> = fields.iter().map(|(k, v)| (*k, **v)).collect();
    design_codes::coefficient_registry::modified_markdown(module, rows, &values)
}

/// Named refusal for illegal user-edited coefficients (0.20a):
/// non-finite or out-of-range values are refused at design run,
/// never silently clamped.
pub fn validate_coeff_values(
    module: &str,
    rows: &[design_codes::time_dependent::ParamInfo],
    fields: Vec<(&'static str, &mut f64)>,
) -> Result<(), String> {
    let values: Vec<(&str, f64)> = fields.iter().map(|(k, v)| (*k, **v)).collect();
    design_codes::coefficient_registry::validate_values(module, rows, &values)
}

pub use edit_history::EditHistory;
pub use edit_model::{
    EditError, EditMember, EditModel, EditNode, EndFixity, MemberId, MemberPointLoad3D,
    MemberUniformLoad3D, NodalLoadSpec, NodeId, SupportSpec,
};
pub use section_def::{
    GeometryProperties, MaterialPreset, SectionDef, SectionKind, SectionMaterial, SectionParams,
    SectionResult, TorsionProperties,
};
