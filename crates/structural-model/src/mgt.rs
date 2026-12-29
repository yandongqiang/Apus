//! MIDAS Civil **MGT / MCT text command** interchange and Civil NX
//! **JSON (DBG)** import/export, shared by *File › Import / Export*
//! and the *MCT Command Shell*.
//!
//! EXT2 (2026-12-27): [`export_midas_json`] writes the DBG JSON
//! dialect for the same 14 keys the importer reads (plus `PJCF` /
//! `STYP` basics), field shapes per the 9.6.5 sample records and
//! the official MIDAS API Online Manual, units `KN`/`M`.  Sections
//! are `VALUE` stiffness records and materials isotropic
//! `P_TYPE: 2`; uncarried classes are counted in the export
//! warnings.  **Partial:** verified by Apus re-import round trips
//! only — Civil NX opening the file is unverified.
//!
//! # Calibration status (PP4b, 2026-12-21)
//!
//! The importer is calibrated against a real **Civil NX 9.6.5** sample
//! (one model exported as both `.mct`, GBK-encoded, KN/M, 39 sections,
//! and `.json` with a `DBG` wrapper of 211 keys; the sample itself is
//! not in the repo, tests use synthetic fixtures mirroring its record
//! shapes).  Real-format records now read: `*MATERIAL` DATA1 type 1
//! (standard/DB grade, `ELAST` last) and type 2 (E/ν/α/density),
//! `*SECTION` `DBUSER`/`DB` database names (`HW 100x100x6/8`,
//! `C 10.0`, `P 50x3` pipe) resolved against the crate section tables,
//! real `*THICKNESS`, `*ELEMENT` node extraction by kind (angle/sub
//! fields are not nodes), space-separated `*CONSTRAINT` node lists,
//! two-line `*FRAME-RLS` (`FLAG_I`/`FLAG_J`), real `*BEAMLOAD`
//! (`D1,P1,D2,P2` pairs) and `*PRESSURE`, `NAME=` `*LOADCOMB` headers
//! with several `ST,name,factor` triples per line, and GBK/UTF-8
//! auto-decoding ([`decode_text_bytes`], [`import_mgt_bytes`]).
//! [`import_civil_json`] reads the DBG JSON dialect for the same core
//! tables.  Every import returns a per-section coverage table
//! ([`ImportReport::coverage`]): imported / partial /
//! skipped-metadata / skipped-unsupported, with record counts and
//! reasons — nothing is dropped silently.
//!
//! Import validation (X4b): dangling core references (constraint /
//! support-value / nodal-load nodes, beam-load / end-release member
//! elements, pressure / plate-release plate elements, plate nodes
//! and material), duplicate material / section / element ids
//! (member-plate collisions included) and negative ids are hard
//! errors naming the record; shell-append duplicates (node /
//! support / nodal load / thickness / release) keep later-wins
//! semantics with counted warnings; load cases referenced by
//! `*USE-STLD` / `*LOADCOMB` without a `*STLDCASE` declaration are
//! auto-created with a warning and coverage partial.  The JSON
//! importer merges the inner MGT coverage and its own transcription
//! partials into the per-key table, required fields error by key /
//! record / field, and defaultable fields take their default with a
//! counted partial note.  Names are cleaned of `,` / `;` / control
//! characters on export and JSON transcription so a name cannot
//! inject extra MGT records; a member whose own values no longer
//! match its linked library material / section (decoupled) exports
//! its member values via a synthesised MAT-AUTO / SEC-AUTO entry,
//! counted in the warnings.
//!
//! Remaining partials (honest list): material ν/α/density are not in
//! the type-1 record and come from our material DB by grade (or kind
//! defaults); section offsets / shear-deformation / warping flags are
//! ignored; unknown DB section names are skipped with a warning and
//! elements referencing them then fail with a clear error;
//! translational and warping end releases are unsupported (rotational
//! `Mx/My/Mz` map to member releases); global-direction beam loads are
//! mapped to the same-index local axis (exact only for horizontal
//! members under `GZ`), trapezoidal loads use the mean intensity and
//! partial-span loads are applied over the full length, all warned;
//! groups, design overrides (`*DGN-*`), plane-load types, load-to-mass
//! and member grouping are reported in coverage but not applied;
//! tapered/PSC/user-dimension sections, stages, tendons and design
//! data are not imported (export counts them in its warnings).
//!
//! Boundary data (X1a/X1b): the real Civil dialect's spring /
//! link / constraint sections have **no sample calibration** (the
//! 9.6.5 sample has none), so point / general / surface / soil
//! springs, elastic / rigid / general links, node local axes, the
//! one-way iteration control, linear constraints, beam end
//! offsets, seismic devices, plate edge releases + plate kind and
//! prescribed support values travel in clearly marked **Apus
//! extension sections** (`*APUS-*`, not Civil NX dialect — other
//! software should skip them; how Civil NX reacts to unknown
//! sections is unverified).  That keeps Apus export → import
//! lossless for those classes; a real Civil file's own spring/link
//! sections are still unknown sections here and are reported
//! skipped-unsupported in coverage, never guessed.  Semi-rigid
//! end springs travel in the real two-line `*FRAME-RLS` record
//! (`bVALUE=YES` + rotational values, the only boundary record
//! with sample header evidence) — **partial**: the sample values
//! are all zero, so the value semantics (flagged rotational DOF =
//! spring stiffness in force·length/rad) are uncalibrated and
//! labelled as such on import/export.  Export
//! still writes the documented subset below plus the extension
//! sections (not the full real dialect); export → import
//! round-trips losslessly for everything written (tested), and the
//! importer keeps reading that subset.
//!
//! Export subset records (comma separated, `;` starts a comment,
//! keywords and type tokens are case-insensitive):
//!
//! ```text
//! *UNIT            ; force, length, heat, temperature
//!    N, M, KJ, C
//! *NODE            ; id, x, y, z
//! *MATERIAL        ; id, STEEL|CONC|USER, name, E, nu, alpha, density, G, strength
//! *SECTION         ; id, VALUE, name   (+ value line below)
//!    area, asy, asz, j, iy, iz, depth, width
//! *THICKNESS       ; id, VALUE, name, thickness
//! *ELEMENT         ; id, BEAM|TRUSS, mat, sec, n1, n2, beta_deg
//!                  ; id, PLATE, mat, thk, n1, n2, n3, n4 (n4 = 0: triangle)
//! *CONSTRAINT      ; node, mask(6 chars Dx Dy Dz Rx Ry Rz, 1 = fixed), group
//! *FRAME-RLS       ; elem, mask(6 chars, 1 = released), group
//! *STLDCASE        ; name, type, description
//! *USE-STLD, name  ; following loads belong to this case
//! *SELFWEIGHT      ; gx, gy, gz (direction factors; -1 in z = self weight)
//! *CONLOAD         ; node, fx, fy, fz, mx, my, mz, group
//! *BEAMLOAD        ; elem, UNILOAD|CONLOAD, LX|LY|LZ, x1, x2, p1, p2
//!                  ;   UNILOAD: uniform q = p1 along the local axis
//!                  ;   CONLOAD: point load p1 at ratio x1 (0..1)
//! *LOADCOMB        ; name, GEN, ACTIVE, 0, description
//!    ST, case_name, factor        (one term per line)
//! *APUS-POINT-SPRING    ; node, kind, SDx..SRz (extension, see above)
//! *APUS-GENERAL-SPRING  ; node, kind, 21 upper-triangular k values
//! *APUS-SURFACE-SPRING  ; id, name, ks, direction, flip, kind, plates...
//! *APUS-SOIL-SPRING     ; id, name, m, b0x, b0y, b0_factor, ground_z,
//!                       ;   kind, members...
//! *APUS-ELASTIC-LINK    ; id, node_i, node_j, kind, SDx..SRz, ref x,y,z
//! *APUS-RIGID-LINK      ; master, mask(6), slaves...
//! *APUS-GENERAL-LINK-PROPERTY ; id, name, kind, SDx..SRz, mask(6)
//! *APUS-GENERAL-LINK    ; id, node_i, node_j, property_id, ref x,y,z
//! *APUS-NODE-AXES       ; node, alpha_x, alpha_y, alpha_z (degrees)
//! *APUS-ONE-WAY-CONTROL ; enabled, max_iterations, tolerance,
//!                       ;   slack_factor, disp_band (non-default only)
//! *APUS-BOUNDARY-NEXT   ; next surface/soil/GL-property/GL/
//!                       ;   linear-constraint numbers
//! *APUS-LINEAR-CONSTRAINT ; id, slave_node, slave_dof, then
//!                       ;   node, dof, coeff triples (dof = DX..RZ)
//! *APUS-CONSTRAINT-LABEL ; constraint_id, dx, dy, dz, label (W1;
//!                       ;   annotation only, label has no , or ;)
//! *APUS-PLATE-RELEASE   ; plate, edge mask(4), THIN|THICK
//! *APUS-SUPPORT-VALUE   ; node, mask(6), prescribed values (6)
//! *APUS-END-OFFSET      ; member, ELEMENT|GLOBAL, i xyz, j xyz
//! *APUS-SEISMIC-DEVICE  ; id, node_i, node_j, kind, k1, k2, qd, dy,
//!                       ;   radius, mu, weight, c_damp, alpha_exp,
//!                       ;   f_max, k_vertical, rot_factor,
//!                       ;   design_disp, design_vel
//!                       ;   [, unload_alpha] (0.20b, optional)
//! *APUS-TIME-FUNCTION   ; id, name, unit, outside, source (TH1a)
//! *APUS-TIME-FUNCTION-POINT ; function_id, t, value (TH1a)
//! *APUS-DYNAMIC-NODAL-LOAD  ; id, node, function_id, factor,
//!                       ;   Fx..Mz (global, N / N·m), enabled
//!                       ;   [, arrival_s, phase_deg] (TH1a/TH2b)
//! *APUS-TIME-VARYING-STATIC ; id, case_name, function_id, factor,
//!                       ;   enabled[, arrival_s] (TH1b/TH2b)
//! *APUS-RESULT-FUNCTION ; id, name, channel, node, dir[, member, end] (TH1b/TH2a)
//! *APUS-CONCURRENT-RESULT-GROUP ; id, name, governing_id,
//!                       ;   member ids... (TH1b)
//! *APUS-DYNAMIC-NEXT    ; next function/dynamic/time-varying/
//!                       ;   result-function/concurrent-group numbers
//! *APUS-INITIAL-FORCE-GEOM ; member, n (N, tension +) (IFa)
//! *APUS-INITIAL-FORCE-ELEMENT ; member, f1..f12, stage_name|- (IFb)
//! *APUS-INITIAL-FORCE-CONTROL ; mode, global_factor, p_delta_coupling,
//!                       ;   p_delta_factor, buckling, buckling_factor,
//!                       ;   modal_stiffening, modal_factor
//!                       ;   [, balance_force_tol, balance_moment_tol,
//!                       ;    equilibrium_modal_stiffening] (IFa/IFb)
//! *APUS-LOAD-CONTRIBUTION ; case_name, factor (IFb, partial)
//! ```
//!
//! `*FRAME-RLS` with semi-rigid springs uses the real two-line
//! record (`elem, YES, FLAG_I(7), Fx..Mz, warping` / `FLAG_J(7),
//! values...`, partial — see above); pin-only members keep the
//! subset mask record.
//!
//! Node numbers are exported as `id + 1` and member element numbers
//! likewise (Civil numbers from 1; our internal IDs may start at 0);
//! plate element numbers continue after the largest member number so
//! members and plates never share an element number (plate ids start
//! at 1, member ids at 0 — `id + 1` for both collided, EXT2 audit
//! #1).  Import keeps the file numbers.
//! Units: the force/length tokens scale every quantity to SI on import
//! (`KN`, `TONF`, `KGF`, `MM`, `CM` understood).

use std::collections::HashMap;

use structural_analysis::FrameSection3D;

use nx_i18n::trf;

use crate::boundary::{
    BoundaryData, DOF_NAMES, ElasticLink, EndOffset, GeneralLink, GeneralLinkKind,
    GeneralLinkProperty, GeneralSpring, LinearConstraint, LinearConstraintTerm, NodeAxes,
    OffsetCoord, OneWayControl, PointSpring, RigidLink, SeismicDevice, SoilSpringDef, SpringKind,
    SurfaceSpringDef, SurfaceSpringDirection,
};
use crate::dynamic_loads::{
    ConcurrentResultGroup, DynamicLoadData, DynamicNodalLoad, OutsideInterval, ResultChannel,
    ResultFunction, TimeFunction, TimeFunctionUnit, TimeVaryingStaticLoad,
};
use crate::edit_model::{
    ComboTerm, DEFAULT_DENSITY, DEFAULT_PLATE_E, DEFAULT_PLATE_NU, EditLoadCase,
    EditLoadCombination, EditMember, EditModel, EditNode, EndFixity, LoadCaseId, MemberId,
    MemberPointLoad3D, MemberUniformLoad3D, NodalLoadSpec, NodeId, SupportSpec, civil_nx_beta,
    civil_nx_ref_vec,
};
use crate::plate::{EditPlate, PlateData, PlateKind, PlatePressure, PressureDir};
use crate::properties::{
    DbFamily, MATERIAL_DB, MaterialId, MaterialProp, MaterialType, SectionId, SectionProp,
    SectionShape, UserShape, ValueSection,
};

/// How one input section / JSON key was treated by the importer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverageStatus {
    /// Read into the model.
    Imported,
    /// Read, but with approximations or dropped sub-fields (see note).
    Partial,
    /// Known Civil metadata with no model meaning here (colours,
    /// project info, groups, analysis control, …); skipped on purpose.
    SkippedMetadata,
    /// Not understood / not implemented; skipped with a warning.
    SkippedUnsupported,
}

impl CoverageStatus {
    pub fn label(self) -> &'static str {
        match self {
            CoverageStatus::Imported => "imported",
            CoverageStatus::Partial => "partial",
            CoverageStatus::SkippedMetadata => "skipped-metadata",
            CoverageStatus::SkippedUnsupported => "skipped-unsupported",
        }
    }
}

/// Coverage of one input section (`*NODE`, …) or JSON key (`NODE`, …).
#[derive(Debug, Clone)]
pub struct SectionCoverage {
    pub section: String,
    /// Data records seen under the section (comment/blank lines excluded).
    pub records: usize,
    pub status: CoverageStatus,
    /// Reason for partial / skipped, empty when fully imported.
    pub note: String,
}

/// Outcome notes of an import (counts + coverage + non-fatal warnings).
#[derive(Debug, Default, Clone)]
pub struct ImportReport {
    pub nodes: usize,
    pub members: usize,
    pub plates: usize,
    pub materials: usize,
    pub sections: usize,
    pub load_cases: usize,
    pub combinations: usize,
    pub warnings: Vec<String>,
    /// Per-section coverage in first-seen order (empty for importers
    /// that do not classify, e.g. DXF/IFC/merge).
    pub coverage: Vec<SectionCoverage>,
}

impl ImportReport {
    /// One-line summary for the message window.
    pub fn summary(&self) -> String {
        format!(
            "{} nodes, {} elements, {} plates, {} materials, {} sections, {} load cases, {} combinations, {} warning(s)",
            self.nodes,
            self.members,
            self.plates,
            self.materials,
            self.sections,
            self.load_cases,
            self.combinations,
            self.warnings.len()
        )
    }

    /// Summary plus one line per coverage entry, for reports / logs.
    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines = vec![self.summary()];
        for c in &self.coverage {
            if c.note.is_empty() {
                lines.push(format!(
                    "{}: {} record(s), {}",
                    c.section,
                    c.records,
                    c.status.label()
                ));
            } else {
                lines.push(format!(
                    "{}: {} record(s), {} ({})",
                    c.section,
                    c.records,
                    c.status.label(),
                    c.note
                ));
            }
        }
        lines
    }
}

/// Sections that carry no model data for us (display / project /
/// grouping metadata): skipped, but classified, not warned as unknown.
fn metadata_note(section: &str) -> Option<&'static str> {
    Some(match section {
        "VERSION" | "PRODUCT-SOLVER-TYPE" | "ENDDATA" => "file header",
        "PROJINFO" => "project information",
        "STRUCTYPE" => "structure-type / design-code settings",
        "REBAR-MATL-CODE" => "rebar material code (design)",
        "GROUP" | "BNDR-GROUP" => "group definitions (membership not imported)",
        "DOMAIN-ELEMENT" | "MAIN-DOMAIN" => "domain / display grouping",
        "ANAL-CTRL" => "analysis control settings",
        "MEMBER" => "member grouping for design checks",
        _ if section.ends_with("-COLOR") => "display colours",
        _ if section.starts_with("SECTION MANAGER") => "section-manager stiffener data",
        _ => return None,
    })
}

/// Known sections we understand but deliberately do not apply.
fn partial_note(section: &str) -> Option<&'static str> {
    Some(match section {
        "DGN-SECT" => "design section overrides not applied",
        "DGN-MATL" => "design material overrides not applied",
        "LOADTOMASS" => "load-to-mass conversion not applied",
        "PNLOADTYPE" => "plane-load type definitions not applied",
        _ => return None,
    })
}

/// Record (or extend) the coverage entry for `section`.
fn coverage_touch(coverage: &mut Vec<SectionCoverage>, section: &str) -> usize {
    if let Some(i) = coverage.iter().position(|c| c.section == section) {
        return i;
    }
    coverage.push(SectionCoverage {
        section: section.to_string(),
        records: 0,
        status: CoverageStatus::Imported,
        note: String::new(),
    });
    coverage.len() - 1
}

/// Downgrade a section to partial, appending the reason once.
fn coverage_partial(coverage: &mut Vec<SectionCoverage>, section: &str, note: &str) {
    let i = coverage_touch(coverage, section);
    let c = &mut coverage[i];
    if c.status == CoverageStatus::Imported {
        c.status = CoverageStatus::Partial;
    }
    if !c.note.contains(note) {
        if !c.note.is_empty() {
            c.note.push_str("; ");
        }
        c.note.push_str(note);
    }
}

/// Format a float with enough digits for an exact-enough round trip.
fn num(v: f64) -> String {
    if !v.is_finite() {
        // Token the export-final scan rejects by name; formatting
        // NaN/inf with {:.12e} has no 'e' and would panic below.
        return format!("{v}");
    }
    if v == 0.0 {
        return "0".into();
    }
    let s = format!("{v:.12e}");
    // Trim trailing zeros in the mantissa for readability.
    let (m, e) = s.split_once('e').unwrap();
    let m = m.trim_end_matches('0').trim_end_matches('.');
    format!("{m}e{e}")
}

/// Refuse an export whose JSON tree contains `null`: the exporter
/// never writes a legitimate null, so every null is a non-finite
/// f64 (NaN / \u{221e}) that `serde_json` would silently write as
/// `null` — the same refusal style as the `.aps` result file.
/// Paths name the offending fields.
fn reject_non_finite_json(root: &serde_json::Value) -> Result<(), String> {
    fn walk(v: &serde_json::Value, path: &str, bad: &mut Vec<String>) {
        match v {
            serde_json::Value::Null => bad.push(path.to_string()),
            serde_json::Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    walk(item, &format!("{path}[{i}]"), bad);
                }
            }
            serde_json::Value::Object(map) => {
                for (k, item) in map {
                    walk(item, &format!("{path}.{k}"), bad);
                }
            }
            _ => {}
        }
    }
    let mut bad = Vec::new();
    walk(root, "DBG", &mut bad);
    if bad.is_empty() {
        return Ok(());
    }
    let shown = bad.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
    Err(trf!(
        "Export refused: the model contains non-finite numbers (NaN / infinity) at {shown} ({} field(s)); fix those values first — writing them would produce null / invalid numbers.",
        "导出已拒绝：模型含有非有限数值（NaN / 无穷大），位于 {shown}（共 {} 处）；请先修正这些数值——写出会变成 null / 非法数字。",
        bad.len()
    ))
}

/// MGT twin of [`reject_non_finite_json`]: scan the finished text
/// for standalone NaN / inf tokens (every numeric field goes
/// through `num` or a plain `{}` format, both of which spell
/// non-finite values that way) and refuse, naming the lines.
fn reject_non_finite_mgt(text: &str) -> Result<(), String> {
    let mut bad: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with(';') {
            continue;
        }
        let hit = line
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .any(|t| {
                matches!(
                    t,
                    "NaN" | "inf" | "-inf" | "+inf" | "infinity" | "-infinity"
                )
            });
        if hit {
            bad.push(line.trim().to_string());
        }
    }
    if bad.is_empty() {
        return Ok(());
    }
    let shown = bad.iter().take(3).cloned().collect::<Vec<_>>().join(" | ");
    Err(trf!(
        "Export refused: the model contains non-finite numbers (NaN / infinity) in {} record line(s): {shown}; fix those values first — writing them would produce invalid numbers.",
        "导出已拒绝：模型含有非有限数值（NaN / 无穷大），出现在 {} 条记录行中：{shown}；请先修正这些数值——写出会变成非法数字。",
        bad.len()
    ))
}

/// Names must not break the comma/semicolon record layout, nor
/// inject extra records: control characters (newline, carriage
/// return, tab, …) are replaced too, so a name coming from the
/// model or from a JSON string can never split a synthesised MGT
/// record into two (X4b).
fn clean_name(name: &str, fallback: &str) -> String {
    let n: String = name
        .chars()
        .map(|c| {
            if c == ',' || c == ';' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let n = n.trim().to_string();
    if n.is_empty() {
        fallback.to_string()
    } else {
        n
    }
}

fn spring_kind_token(k: SpringKind) -> &'static str {
    match k {
        SpringKind::Linear => "LINEAR",
        SpringKind::CompressionOnly => "COMP-ONLY",
        SpringKind::TensionOnly => "TENS-ONLY",
    }
}

fn parse_spring_kind(tok: &str) -> Option<SpringKind> {
    match tok.trim().to_ascii_uppercase().as_str() {
        "LINEAR" => Some(SpringKind::Linear),
        "COMP-ONLY" | "COMPRESSION-ONLY" => Some(SpringKind::CompressionOnly),
        "TENS-ONLY" | "TENSION-ONLY" => Some(SpringKind::TensionOnly),
        _ => None,
    }
}

fn general_link_kind_token(k: GeneralLinkKind) -> &'static str {
    match k {
        GeneralLinkKind::General => "GENERAL",
        GeneralLinkKind::Rigid => "RIGID",
        GeneralLinkKind::CompressionOnly => "COMP-ONLY",
        GeneralLinkKind::TensionOnly => "TENS-ONLY",
    }
}

fn parse_general_link_kind(tok: &str) -> Option<GeneralLinkKind> {
    match tok.trim().to_ascii_uppercase().as_str() {
        "GENERAL" => Some(GeneralLinkKind::General),
        "RIGID" => Some(GeneralLinkKind::Rigid),
        "COMP-ONLY" | "COMPRESSION-ONLY" => Some(GeneralLinkKind::CompressionOnly),
        "TENS-ONLY" | "TENSION-ONLY" => Some(GeneralLinkKind::TensionOnly),
        _ => None,
    }
}

fn mask6(dofs: &[bool; 6]) -> String {
    dofs.iter().map(|d| if *d { '1' } else { '0' }).collect()
}

fn parse_mask6(tok: &str) -> Option<[bool; 6]> {
    let t = tok.trim();
    if t.len() != 6 || !t.chars().all(|c| c == '0' || c == '1') {
        return None;
    }
    let mut out = [false; 6];
    for (i, c) in t.chars().enumerate() {
        out[i] = c == '1';
    }
    Some(out)
}

/// Warnings for model data the MGT subset + extension sections do
/// not carry, counted per class (X1a/X1b: no silent loss — every
/// boundary class now travels in `*APUS-*` sections or FRAME-RLS
/// values; what remains is loads / setting blocks).  Shared by
/// export and by merge (source data merge does not bring over).
fn uncarried_warnings(model: &EditModel, verb: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    // X1b: linear constraints, end offsets, seismic devices, plate
    // edge releases / kind, prescribed support values and semi-rigid
    // end springs are all carried now (extension sections /
    // FRAME-RLS values), so they no longer warn here.
    let l = model.loads();
    let n_loads = l.trapezoids.len()
        + l.system_temps.len()
        + l.element_temps.len()
        + l.gradients.len()
        + l.section_temps.len()
        + l.plate_temps.len()
        + l.nodal_temps.len()
        + l.body_forces.len()
        + l.moment_loads.len()
        + l.settlements.len();
    if n_loads > 0 {
        warnings.push(format!(
            "{n_loads} temperature / trapezoidal / beam-moment / body-force / settlement load(s) not {verb} (subset has no record for them)"
        ));
    }
    if !l.masses.is_empty() {
        warnings.push(format!(
            "{} nodal mass(es) not {verb} (subset has no mass record)",
            l.masses.len()
        ));
    }
    if !l.combos.is_empty() {
        warnings.push(format!(
            "{} extended combination definition(s) (type / sub-combinations) not {verb}; plain terms only",
            l.combos.len()
        ));
    }
    // Analysis / stage / design setting blocks: counted by name so
    // the export note can honestly say they are reported.
    let mut blocks: Vec<&str> = Vec::new();
    macro_rules! block {
        ($field:ident, $name:expr) => {
            if !l.$field.is_default() {
                blocks.push($name);
            }
        };
    }
    block!(analysis, "analysis control");
    block!(moving, "moving load");
    block!(stage, "construction stages/tendons");
    block!(psc, "PSC design");
    block!(cable, "cable/nonlinear control");
    block!(steel, "steel design");
    block!(concrete, "RC design");
    block!(steel_intl, "AISC/EC3 design");
    block!(timber, "timber design");
    block!(connections, "connection design");
    block!(analysis_round, "time-history/pushover settings");
    block!(seismic, "seismic design");
    block!(composite, "composite design");
    block!(bridge, "bridge wizard inputs");
    block!(wizards, "wizard inputs");
    block!(optimize, "section optimisation");
    block!(precamber, "precamber");
    block!(storey, "storey/grid/floor loads");
    block!(building, "building design");
    block!(bridge_design, "bridge design");
    block!(nonlinear, "nonlinear settings");
    block!(isolation, "isolation design");
    if !blocks.is_empty() {
        warnings.push(format!(
            "{} analysis/stage/design setting block(s) not {verb}: {}",
            blocks.len(),
            blocks.join(", ")
        ));
    }
    // X2 data classes named explicitly: concurrent groups and creep
    // overrides sit inside the moving / stage blocks above (so the
    // block warning fires), but the pushover increment function is a
    // top-level LoadsData field no block covers — without this it
    // would leave silently. Name all three with counts.
    if !l.moving.surface_lanes.is_empty() || !l.moving.surface_channels.is_empty() {
        warnings.push(format!(
            "{} surface lane(s) and {} influence-surface channel(s) not {verb} (subset has no record for them)",
            l.moving.surface_lanes.len(),
            l.moving.surface_channels.len()
        ));
    }
    if !l.moving.vehicle_classes.is_empty()
        || !l.moving.lane_supports.is_empty()
        || !l.moving.reaction_positions.is_empty()
    {
        warnings.push(format!(
            "{} vehicle class(es), {} lane support(s) and {} reaction-by-position definition(s) not {verb} (subset has no record for them)",
            l.moving.vehicle_classes.len(),
            l.moving.lane_supports.len(),
            l.moving.reaction_positions.len()
        ));
    }
    if !l.moving.concurrent_groups.is_empty() {
        warnings.push(format!(
            "{} concurrent reaction/joint-force group(s) not {verb} (subset has no record for them)",
            l.moving.concurrent_groups.len()
        ));
    }
    // GD group damping sits inside the analysis block above (so
    // the block warning fires); name it with its entry count too.
    if !l.analysis.group_damping.is_default() {
        warnings.push(format!(
            "group damping definition ({} entr(ies), enabled: {}) not {verb} (subset has no record for it)",
            l.analysis.group_damping.entries.len(),
            l.analysis.group_damping.enabled
        ));
    }
    if !l.stage.creep_overrides.is_empty() {
        warnings.push(format!(
            "{} creep-coefficient override(s) not {verb} (subset has no record for them)",
            l.stage.creep_overrides.len()
        ));
    }
    // TH1a/TH1b: time functions, dynamic nodal loads, time
    // varying static loads, result functions and concurrent
    // result groups travel in *APUS-* extension sections and
    // merge for real, so they do not warn here.  The
    // time-history settings (switches / ground function) sit in
    // the analysis_round block above and warn with it.
    // CSa CS/PS block: no record in the subset (and no invented
    // dialect section) — every class named with its count, like
    // the X2 classes above.  The GUI export additionally needs
    // an explicit confirmation when this block is non-empty.
    warnings.extend(l.cs_ps.uncarried_warnings(verb));
    // 0.18a wizard ownership records: generated objects travel as
    // ordinary model data, but the ownership/report record has no
    // record in the subset — regeneration after import would treat
    // them as manual model data, named here with the count.
    if !l.bridge.ownership.is_empty() {
        warnings.push(format!(
            "{} wizard ownership record(s) ({} owned object(s)) not {verb} (subset has no record for them)",
            l.bridge.ownership.len(),
            l.bridge
                .ownership
                .iter()
                .map(|o| {
                    o.nodes.len()
                        + o.plates.len()
                        + o.members.len()
                        + o.materials.len()
                        + o.sections.len()
                        + o.load_cases.len()
                        + o.combinations.len()
                        + o.surface_lanes.len()
                        + o.lanes.len()
                        + o.vehicles.len()
                        + o.moving_cases.len()
                        + o.stage_names.len()
                        + o.structure_groups.len()
                        + o.boundary_groups.len()
                        + o.load_groups.len()
                        + o.td_materials.len()
                        + o.composite_sections.len()
                        + o.prestress_loads.len()
                })
                .sum::<usize>()
        ));
    }
    // PZ panel-zone data: no record in the subset (neither MGT
    // nor JSON carries it).  Mode/coefficients edited without any
    // assignment still count as loss — name them instead of
    // reporting a misleading "0 assignment(s)".
    let pz = &model.boundary().panel_zone;
    if !pz.is_default() {
        let settings = if pz.assignments.is_empty() {
            " (mode/coefficients only, no assignments)"
        } else {
            ""
        };
        warnings.push(format!(
            "{} panel-zone assignment(s){settings} not {verb} (subset has no record for them)",
            pz.assignments.len()
        ));
    }
    // NL named libraries sit inside the nonlinear block above
    // (so the block warning fires); name each class with its
    // count too, like the CS/PS classes.
    if !l.nonlinear.hinge_properties.is_empty() {
        warnings.push(format!(
            "{} inelastic hinge propert(ies) not {verb} (subset has no record for them)",
            l.nonlinear.hinge_properties.len()
        ));
    }
    if !l.nonlinear.inelastic_materials.is_empty() {
        warnings.push(format!(
            "{} inelastic material set(s) not {verb} (subset has no record for them)",
            l.nonlinear.inelastic_materials.len()
        ));
    }
    if !l.nonlinear.plastic_materials.is_empty() {
        warnings.push(format!(
            "{} plastic material(s) ({} assigned member(s)) not {verb} (subset has no record for them)",
            l.nonlinear.plastic_materials.len(),
            l.nonlinear
                .plastic_materials
                .iter()
                .map(|m| m.member_ids.len())
                .sum::<usize>()
        ));
    }
    // 0.20b nonlinear-history hardening parameters sit inside
    // the nonlinear block above; name the non-default classes
    // with counts too (neither subset carries them).
    {
        let nl = &l.nonlinear;
        let d = crate::nonlinear::NonlinearSettings::default();
        let mut classes: Vec<&str> = Vec::new();
        if nl.pm_mode != d.pm_mode
            || nl.pm_reference_fy_mpa != d.pm_reference_fy_mpa
            || nl.pm_warn_ratio != d.pm_warn_ratio
            || nl.pm_min_factor != d.pm_min_factor
        {
            classes.push("P-M interaction settings");
        }
        if nl.energy_residual_threshold != d.energy_residual_threshold {
            classes.push("energy residual threshold");
        }
        if nl.hysteresis.unload_alpha != 0.0
            || nl.fibre.steel_unload_alpha != 0.0
            || nl.plastic_materials.iter().any(|m| m.unload_alpha != 0.0)
            || nl
                .inelastic_materials
                .iter()
                .any(|m| m.steel_unload_alpha != 0.0)
        {
            classes.push("unloading degradation exponents");
        }
        if !classes.is_empty() {
            warnings.push(format!(
                "{} nonlinear-history hardening setting class(es) not {verb}: {} (subset has no record for them)",
                classes.len(),
                classes.join(", ")
            ));
        }
    }
    if !l.pushover_increment.is_default() {
        warnings.push(format!(
            "pushover increment function ({} point(s)) not {verb} (subset has no record for it)",
            l.pushover_increment.points.len()
        ));
    }
    warnings
}

/// Export names for one namespace (load cases, combinations,
/// materials, sections): `clean_name` each, then suffix `-2`,
/// `-3`, … on collisions (case-insensitive, matching the
/// importer's case lookup) so e.g. `DL,1` and `DL;1` — both
/// cleaning to `DL_1` — stay distinct instead of silently
/// merging on re-import (EXT2 audit #11).  Returns the names in
/// input order plus `(original, exported)` for every rename.
fn dedupe_export_names(names: &[(&str, &str)]) -> (Vec<String>, Vec<(String, String)>) {
    let mut taken: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let mut renamed = Vec::new();
    for (name, fallback) in names {
        let base = clean_name(name, fallback);
        let mut candidate = base.clone();
        let mut k = 2u32;
        while taken.iter().any(|t| t.eq_ignore_ascii_case(&candidate)) {
            candidate = format!("{base}-{k}");
            k += 1;
        }
        if candidate != *name {
            renamed.push((name.to_string(), candidate.clone()));
        }
        taken.push(candidate.clone());
        out.push(candidate);
    }
    (out, renamed)
}

/// X4a export reference census helpers, shared by `prepare_export`
/// (counting / refusing) and the MGT writer (filtering), so the
/// counted drops and the written records can never disagree.
fn export_node_exists(model: &EditModel, id: u32) -> bool {
    model.node(NodeId(id)).is_some()
}

fn export_member_exists(model: &EditModel, id: u32) -> bool {
    model.member(MemberId(id)).is_some()
}

fn export_function_exists(model: &EditModel, id: u32) -> bool {
    model.loads().dynamic.functions.iter().any(|f| f.id == id)
}

fn export_result_function_valid(
    model: &EditModel,
    f: &crate::dynamic_loads::ResultFunction,
) -> bool {
    use crate::dynamic_loads::ResultChannel as C;
    if f.dir > f.channel.max_dir() {
        return false;
    }
    match f.channel {
        C::BaseShear => true,
        C::MemberForce => f.end <= 1 && export_member_exists(model, f.member),
        C::GeneralLinkForce => model
            .boundary()
            .general_links
            .iter()
            .any(|l| l.id == f.member),
        _ => export_node_exists(model, f.node),
    }
}

fn export_linear_constraint_valid(model: &EditModel, c: &LinearConstraint) -> bool {
    c.slave_dof < 6
        && export_node_exists(model, c.slave_node)
        && c.terms
            .iter()
            .all(|t| t.dof < 6 && export_node_exists(model, t.node))
}

/// Core-connection census (X4a): member / plate nodes, support
/// nodes and nodal / beam load references.  A dangling core
/// reference would export as a record pointing at a nonexistent
/// node / element / case, so the export is refused by name
/// instead of writing it (or silently dropping a real load).
fn core_dangling_refs(model: &EditModel) -> Vec<String> {
    let mut bad: Vec<String> = Vec::new();
    for m in model.members() {
        for (end, node) in [("i", m.node_i), ("j", m.node_j)] {
            if model.node(node).is_none() {
                bad.push(format!(
                    "member {} end {end} references nonexistent node {}",
                    m.id.0, node.0
                ));
            }
        }
    }
    for p in &model.plates().plates {
        if !(3..=4).contains(&p.nodes.len()) {
            bad.push(format!(
                "plate {} has {} nodes (3 or 4 expected)",
                p.id,
                p.nodes.len()
            ));
        }
        for n in &p.nodes {
            if !export_node_exists(model, *n) {
                bad.push(format!("plate {} references nonexistent node {n}", p.id));
            }
        }
    }
    for (node, _) in model.supports() {
        if model.node(*node).is_none() {
            bad.push(format!("support references nonexistent node {}", node.0));
        }
    }
    for (node, _, case) in model.nodal_loads_all() {
        if model.node(*node).is_none() {
            bad.push(format!("nodal load references nonexistent node {}", node.0));
        }
        if model.load_case(*case).is_none() {
            bad.push(format!(
                "nodal load on node {} references nonexistent load case {}",
                node.0, case.0
            ));
        }
    }
    for (member, _, case) in model.member_uniform_loads_all() {
        if model.member(*member).is_none() {
            bad.push(format!(
                "member uniform load references nonexistent member {}",
                member.0
            ));
        }
        if model.load_case(*case).is_none() {
            bad.push(format!(
                "member uniform load on member {} references nonexistent load case {}",
                member.0, case.0
            ));
        }
    }
    for (member, _, case) in model.member_point_loads_all() {
        if model.member(*member).is_none() {
            bad.push(format!(
                "member point load references nonexistent member {}",
                member.0
            ));
        }
        if model.load_case(*case).is_none() {
            bad.push(format!(
                "member point load on member {} references nonexistent load case {}",
                member.0, case.0
            ));
        }
    }
    bad
}

/// Extension-class census (X4a): dangling references in the
/// `*APUS-*` / dynamic / initial-force classes are dropped on
/// export and counted here, EXT2 style — never written pointing
/// at a nonexistent entity, never silently lost.  The MGT writer
/// filters with the same predicates.
fn extension_dangling_warnings(model: &EditModel) -> Vec<String> {
    let mut warnings: Vec<String> = Vec::new();
    let mut count = |n: usize, what: &str| {
        if n > 0 {
            warnings.push(format!(
                "{n} {what} reference a nonexistent entity and were dropped on export (not written)"
            ));
        }
    };
    let lc = &model.loads().load_contribution;
    count(
        lc.entries
            .iter()
            .filter(|e| model.load_case(LoadCaseId(e.case)).is_none())
            .count(),
        "load-contribution entr(ies)",
    );
    let dyn_data = &model.loads().dynamic;
    count(
        dyn_data
            .loads
            .iter()
            .filter(|l| {
                !export_node_exists(model, l.node) || !export_function_exists(model, l.function)
            })
            .count(),
        "dynamic nodal load(s)",
    );
    count(
        dyn_data
            .time_varying
            .iter()
            .filter(|l| !export_function_exists(model, l.function))
            .count(),
        "time-varying static load(s) (time function)",
    );
    let valid_rf: std::collections::HashSet<u32> = dyn_data
        .result_functions
        .iter()
        .filter(|f| export_result_function_valid(model, f))
        .map(|f| f.id)
        .collect();
    count(
        dyn_data.result_functions.len() - valid_rf.len(),
        "result function(s)",
    );
    count(
        dyn_data
            .concurrent_groups
            .iter()
            .filter(|g| !valid_rf.contains(&g.governing))
            .count(),
        "concurrent result group(s) (governing function)",
    );
    count(
        dyn_data
            .concurrent_groups
            .iter()
            .filter(|g| valid_rf.contains(&g.governing))
            .flat_map(|g| g.members.iter())
            .filter(|m| !valid_rf.contains(m))
            .count(),
        "concurrent result group member reference(s)",
    );
    let b = model.boundary();
    count(
        b.point_springs
            .iter()
            .filter(|s| !export_node_exists(model, s.node))
            .count(),
        "point spring(s)",
    );
    count(
        b.general_springs
            .iter()
            .filter(|s| !export_node_exists(model, s.node))
            .count(),
        "general spring(s)",
    );
    count(
        b.surface_springs
            .iter()
            .flat_map(|d| d.plates.iter())
            .filter(|p| !model.plates().plates.iter().any(|pl| pl.id == **p))
            .count(),
        "surface-spring plate reference(s)",
    );
    count(
        b.soil_springs
            .iter()
            .flat_map(|d| d.members.iter())
            .filter(|m| !export_member_exists(model, **m))
            .count(),
        "soil-spring member reference(s)",
    );
    count(
        b.elastic_links
            .iter()
            .filter(|l| {
                !export_node_exists(model, l.node_i) || !export_node_exists(model, l.node_j)
            })
            .count(),
        "elastic link(s)",
    );
    count(
        b.rigid_links
            .iter()
            .filter(|r| !export_node_exists(model, r.master))
            .count()
            + b.rigid_links
                .iter()
                .filter(|r| export_node_exists(model, r.master))
                .flat_map(|r| r.slaves.iter())
                .filter(|n| !export_node_exists(model, **n))
                .count(),
        "rigid link(s) / slave reference(s)",
    );
    count(
        b.general_links
            .iter()
            .filter(|l| {
                !export_node_exists(model, l.node_i)
                    || !export_node_exists(model, l.node_j)
                    || !b
                        .general_link_properties
                        .iter()
                        .any(|p| p.id == l.property_id)
            })
            .count(),
        "general link(s)",
    );
    count(
        b.node_axes
            .iter()
            .filter(|a| !export_node_exists(model, a.node))
            .count(),
        "node-axes entr(ies)",
    );
    count(
        b.linear_constraints
            .iter()
            .filter(|c| !export_linear_constraint_valid(model, c))
            .count(),
        "linear constraint(s) (node / DOF out of range)",
    );
    count(
        b.end_offsets
            .iter()
            .filter(|o| !export_member_exists(model, o.member))
            .count(),
        "end offset(s)",
    );
    count(
        b.seismic_devices
            .iter()
            .filter(|d| {
                !export_node_exists(model, d.node_i) || !export_node_exists(model, d.node_j)
            })
            .count(),
        "seismic device(s)",
    );
    let ifd = &model.loads().initial_forces;
    count(
        ifd.geometric
            .iter()
            .filter(|g| !export_member_exists(model, g.member))
            .count()
            + ifd
                .element
                .iter()
                .filter(|e| !export_member_exists(model, e.member))
                .count(),
        "initial-force entr(ies)",
    );
    warnings
}

/// Library materials/sections plus synthesised entries for unlinked
/// members/plates, shared by the MGT and MIDAS JSON exporters so
/// both assign identical material/section/thickness/element
/// numbers and share the counted export notes (`warnings`).
struct PreparedExport {
    materials: Vec<MaterialProp>,
    member_mat: HashMap<MemberId, MaterialId>,
    plate_mats: HashMap<u32, u32>,
    /// `(id, exported name, values, use_shear_deform)`; values
    /// carry the solver shear caliber (see `prepare_export`).
    sections: Vec<(SectionId, String, ValueSection, bool)>,
    member_sec: HashMap<MemberId, SectionId>,
    thicknesses: Vec<(u32, f64)>,
    plate_thk: HashMap<u32, u32>,
    /// Plate id → exported element number.  Members export as
    /// `id + 1`; plates continue after the largest member number
    /// in storage order, so a member and a plate can never share
    /// an element number (EXT2 audit #1: plate ids start at 1,
    /// member ids at 0, and `id + 1` for both collided).
    plate_elem: HashMap<u32, u32>,
    /// Load-case id → exported (cleaned, deduped) name.
    case_names: HashMap<LoadCaseId, String>,
    /// Combination id → exported (cleaned, deduped) name.
    combo_names: HashMap<LoadCaseId, String>,
    /// Counted notes shared by both exporters (synthetic plate
    /// material, shear caliber, name renames, dangling links).
    warnings: Vec<String>,
}

impl PreparedExport {
    /// Exported name of a load case, `None` when the case does
    /// not exist (X4a: no fabricated `#<id>` / `CASE<id>` name —
    /// dangling references are counted in `prepare_export` and
    /// filtered by the writers, so `None` is unreachable there).
    fn case_name(&self, id: LoadCaseId) -> Option<String> {
        self.case_names.get(&id).cloned()
    }
}

/// Relative closeness for the decoupled-member check in
/// `prepare_export` (X4b): linked members are synced from the
/// library exactly, so anything beyond float noise means the
/// member's own solver values no longer match its link.
fn export_value_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn prepare_export(model: &EditModel) -> Result<PreparedExport, String> {
    // X4a reference census: core dangling references refuse the
    // export by name; extension-class dangling references are
    // counted below and dropped by the writers.
    let core_bad = core_dangling_refs(model);
    if !core_bad.is_empty() {
        let shown: Vec<&str> = core_bad.iter().take(8).map(String::as_str).collect();
        return Err(format!(
            "Export refused: {} dangling core reference(s): {}{}; fix those references first — writing them would point at nonexistent nodes / elements / load cases.",
            core_bad.len(),
            shown.join("; "),
            if core_bad.len() > shown.len() {
                "; ..."
            } else {
                ""
            }
        ));
    }
    let mut warnings: Vec<String> = Vec::new();
    // X4b: names carrying `,` / `;` / control characters are
    // replaced on export (injection guard) — count and warn
    // instead of silently renaming.  Entry points refuse control
    // characters; this covers persistence-bypass names.
    let cleaned_names = model
        .materials()
        .iter()
        .map(|m| m.name.as_str())
        .chain(model.sections().iter().map(|x| x.name.as_str()))
        .chain(model.load_cases().iter().map(|c| c.name.as_str()))
        .chain(model.combinations().iter().map(|c| c.name.as_str()))
        .filter(|n| n.chars().any(|c| c == ',' || c == ';' || c.is_control()))
        .count();
    if cleaned_names > 0 {
        warnings.push(format!(
            "{cleaned_names} material/section/load-case/combination name(s) contain ',', ';' or control characters; those characters are replaced with '_' on export — rename them to keep the exported names identical"
        ));
    }
    let shear_on = model.loads().analysis.structure.shear_deformation;
    // ── Materials: library entries + synthesised ones for unlinked
    // members.  A link to a material that is not in the library is
    // treated as unlinked (the solver falls back the same way)
    // instead of exporting a dangling material number.
    let mut materials: Vec<MaterialProp> = model.materials().to_vec();
    let mut next_mat = materials.iter().map(|m| m.id.0).max().unwrap_or(0) + 1;
    let mut auto_mat: HashMap<(u64, u64, u64), MaterialId> = HashMap::new();
    let mut member_mat: HashMap<MemberId, MaterialId> = HashMap::new();
    let mut dangling_member_mats = 0usize;
    let mut decoupled_member_mats = 0usize;
    for m in model.members() {
        if let Some(id) = m.material {
            if let Some(lib) = model.materials().iter().find(|x| x.id == id) {
                // X4b: a linked member whose own E/G/density no
                // longer match the library (decoupled, e.g. via a
                // persistence bypass) must not silently export the
                // library values — the solver runs on the member
                // values, so fall through to the MAT-AUTO synthesis
                // from those values and count it below.  Shear
                // areas are not compared: `sync_member` never
                // copies them into the member.
                if export_value_close(m.section.E(), lib.e)
                    && export_value_close(m.section.G(), lib.g)
                    && export_value_close(m.density, lib.density)
                {
                    member_mat.insert(m.id, id);
                    continue;
                }
                decoupled_member_mats += 1;
            } else {
                dangling_member_mats += 1;
            }
        }
        let key = (
            m.section.E().to_bits(),
            m.section.G().to_bits(),
            m.density.to_bits(),
        );
        let id = *auto_mat.entry(key).or_insert_with(|| {
            let id = MaterialId(next_mat);
            next_mat += 1;
            let mut p = MaterialProp::user(
                id,
                &format!("MAT-AUTO-{}", id.0),
                m.section.E(),
                0.3,
                m.density,
            );
            p.g = m.section.G();
            materials.push(p);
            id
        });
        member_mat.insert(m.id, id);
    }
    if dangling_member_mats > 0 {
        warnings.push(format!(
            "{dangling_member_mats} member(s) link to a material that is not in the library; exported with a synthesised MAT-AUTO material from the member values"
        ));
    }
    if decoupled_member_mats > 0 {
        warnings.push(format!(
            "{decoupled_member_mats} member(s) link to a material whose library E/G/density differ from the member's own values (decoupled link); exported with a synthesised MAT-AUTO material from the member values, not the library values"
        ));
    }
    // Plates without a usable material link get one synthesised
    // MAT-AUTO-PLATE carrying the solver defaults
    // (`plate_material`: E = 200 GPa, nu = 0.25, rho = 7850) —
    // never the first library material, whose stiffness/self
    // weight would silently replace the solver caliber (EXT2
    // audit #3; MGT shares this logic).
    let mut plate_mats: HashMap<u32, u32> = HashMap::new();
    let mut auto_plate_mat: Option<u32> = None;
    let mut unlinked_plates = 0usize;
    for p in &model.plates().plates {
        let id = match p.material {
            Some(id) if materials.iter().any(|x| x.id.0 == id) => id,
            _ => {
                unlinked_plates += 1;
                *auto_plate_mat.get_or_insert_with(|| {
                    let id = next_mat;
                    next_mat += 1;
                    materials.push(MaterialProp::user(
                        MaterialId(id),
                        "MAT-AUTO-PLATE",
                        DEFAULT_PLATE_E,
                        DEFAULT_PLATE_NU,
                        DEFAULT_DENSITY,
                    ));
                    id
                })
            }
        };
        plate_mats.insert(p.id, id);
    }
    if unlinked_plates > 0 {
        warnings.push(format!(
            "{unlinked_plates} plate(s) without a usable linked material exported with synthesised MAT-AUTO-PLATE (solver defaults E=200 GPa, nu=0.25, density=7850 kg/m3)"
        ));
    }

    // ── Sections: library entries (as VALUE) + synthesised for
    // unlinked.  ASY/ASZ follow the solver caliber
    // (`SectionProp::shear_areas`: Off -> [0, 0], User -> user
    // values, Auto -> computed/estimated values) and the global
    // shear-deformation switch (off -> [0, 0], EXT2 audit #2);
    // `use_shear` is the matching USE_SHEAR_DEFORM flag.
    let effective_shear = |asy: f64, asz: f64| -> (f64, f64, bool) {
        if shear_on {
            (asy, asz, asy > 0.0 || asz > 0.0)
        } else {
            (0.0, 0.0, false)
        }
    };
    let mut sections: Vec<(SectionId, String, ValueSection, bool)> = model
        .sections()
        .iter()
        .map(|s| {
            let [asy, asz] = s.shear_areas();
            let (asy, asz, use_shear) = effective_shear(asy, asz);
            (
                s.id,
                s.name.clone(),
                ValueSection {
                    area: s.values.area,
                    iy: s.values.iy,
                    iz: s.values.iz,
                    j: s.values.j,
                    depth: s.values.depth,
                    width: s.values.width,
                    asy,
                    asz,
                },
                use_shear,
            )
        })
        .collect();
    let mut next_sec = sections.iter().map(|s| s.0.0).max().unwrap_or(0) + 1;
    let mut auto_sec: HashMap<[u64; 6], SectionId> = HashMap::new();
    let mut member_sec: HashMap<MemberId, SectionId> = HashMap::new();
    let mut dangling_member_secs = 0usize;
    let mut decoupled_member_secs = 0usize;
    for m in model.members() {
        if let Some(id) = m.section_id {
            if let Some(lib) = model
                .sections()
                .iter()
                .find(|x| x.id == id)
                .map(|x| &x.values)
            {
                // X4b decoupled-section twin of the material check
                // above: area/iy/iz/j are the fields `sync_member`
                // copies, so a mismatch means the member's own
                // values are what the solver uses — export those
                // via SEC-AUTO instead of the library values.
                let s = m.section;
                if export_value_close(s.area(), lib.area)
                    && export_value_close(s.iy(), lib.iy)
                    && export_value_close(s.iz(), lib.iz)
                    && export_value_close(s.j(), lib.j)
                {
                    member_sec.insert(m.id, id);
                    continue;
                }
                decoupled_member_secs += 1;
            } else {
                dangling_member_secs += 1;
            }
        }
        let s = m.section;
        let [asy, asz] = s.shear_areas();
        let (asy, asz, use_shear) = effective_shear(asy, asz);
        let key = [
            s.area().to_bits(),
            s.iy().to_bits(),
            s.iz().to_bits(),
            s.j().to_bits(),
            asy.to_bits(),
            asz.to_bits(),
        ];
        let id = *auto_sec.entry(key).or_insert_with(|| {
            let id = SectionId(next_sec);
            next_sec += 1;
            sections.push((
                id,
                format!("SEC-AUTO-{}", id.0),
                ValueSection {
                    area: s.area(),
                    iy: s.iy(),
                    iz: s.iz(),
                    j: s.j(),
                    depth: 0.0,
                    width: 0.0,
                    asy,
                    asz,
                },
                use_shear,
            ));
            id
        });
        member_sec.insert(m.id, id);
    }
    if dangling_member_secs > 0 {
        warnings.push(format!(
            "{dangling_member_secs} member(s) link to a section that is not in the library; exported with a synthesised SEC-AUTO section from the member values"
        ));
    }
    if decoupled_member_secs > 0 {
        warnings.push(format!(
            "{decoupled_member_secs} member(s) link to a section whose library area/iy/iz/j differ from the member's own values (decoupled link); exported with a synthesised SEC-AUTO section from the member values, not the library values"
        ));
    }
    // Shear notes, referenced library sections only (EXT2 audit
    // #12: unreferenced library items do not inflate the counts).
    let referenced_secs: std::collections::HashSet<SectionId> =
        member_sec.values().copied().collect();
    let shear_mode_secs = model
        .sections()
        .iter()
        .filter(|s| referenced_secs.contains(&s.id) && !s.shear.is_auto())
        .count();
    if shear_mode_secs > 0 {
        warnings.push(format!(
            "{shear_mode_secs} referenced section shear-area mode(s) (off/user) exported as effective ASY/ASZ values only; the mode itself is not carried"
        ));
    }
    if !shear_on {
        let zeroed = model
            .sections()
            .iter()
            .filter(|s| referenced_secs.contains(&s.id) && s.shear_areas().iter().any(|v| *v > 0.0))
            .count();
        if zeroed > 0 {
            warnings.push(format!(
                "global shear deformation is off: ASY/ASZ of {zeroed} referenced section(s) exported as 0 (USE_SHEAR_DEFORM=false), matching the solver caliber"
            ));
        }
    }
    // ── Plate thicknesses (one entry per distinct thickness).
    let mut thicknesses: Vec<(u32, f64)> = Vec::new();
    let mut plate_thk: HashMap<u32, u32> = HashMap::new();
    for p in &model.plates().plates {
        let id = match thicknesses.iter().find(|(_, t)| *t == p.thickness) {
            Some((id, _)) => *id,
            None => {
                let id = thicknesses.len() as u32 + 1;
                thicknesses.push((id, p.thickness));
                id
            }
        };
        plate_thk.insert(p.id, id);
    }
    // ── Plate element numbers continue after the members (#1).
    let member_max = model
        .members()
        .iter()
        .map(|m| m.id.0 + 1)
        .max()
        .unwrap_or(0);
    let mut plate_elem: HashMap<u32, u32> = HashMap::new();
    for (i, p) in model.plates().plates.iter().enumerate() {
        plate_elem.insert(p.id, member_max + 1 + i as u32);
    }
    // ── Export names: cleaned + deduped per namespace (#11).
    let mut renamed_all: Vec<(String, String)> = Vec::new();
    let (mat_names, renamed) = dedupe_export_names(
        &materials
            .iter()
            .map(|m| (m.name.as_str(), "MAT"))
            .collect::<Vec<_>>(),
    );
    renamed_all.extend(renamed);
    for (m, name) in materials.iter_mut().zip(mat_names) {
        m.name = name;
    }
    let (sec_names, renamed) = dedupe_export_names(
        &sections
            .iter()
            .map(|(_, name, _, _)| (name.as_str(), "SEC"))
            .collect::<Vec<_>>(),
    );
    renamed_all.extend(renamed);
    for ((_, name, _, _), exported) in sections.iter_mut().zip(sec_names) {
        *name = exported;
    }
    let (case_name_list, renamed) = dedupe_export_names(
        &model
            .load_cases()
            .iter()
            .map(|c| (c.name.as_str(), "CASE"))
            .collect::<Vec<_>>(),
    );
    renamed_all.extend(renamed);
    let case_names: HashMap<LoadCaseId, String> = model
        .load_cases()
        .iter()
        .map(|c| c.id)
        .zip(case_name_list)
        .collect();
    let (combo_name_list, renamed) = dedupe_export_names(
        &model
            .combinations()
            .iter()
            .map(|c| (c.name.as_str(), "COMB"))
            .collect::<Vec<_>>(),
    );
    renamed_all.extend(renamed);
    let combo_names: HashMap<LoadCaseId, String> = model
        .combinations()
        .iter()
        .map(|c| c.id)
        .zip(combo_name_list)
        .collect();
    if !renamed_all.is_empty() {
        let shown: Vec<String> = renamed_all
            .iter()
            .take(6)
            .map(|(from, to)| format!("'{from}' -> '{to}'"))
            .collect();
        warnings.push(format!(
            "{} name(s) cleaned/renamed on export to stay unique (names must not contain ',' or ';'): {}{}",
            renamed_all.len(),
            shown.join(", "),
            if renamed_all.len() > shown.len() {
                ", ..."
            } else {
                ""
            }
        ));
    }
    // Combination terms pointing at a nonexistent case are
    // dropped by both exporters (never written as a "#<id>"
    // reference nothing can resolve) and counted here.
    let dangling_terms = model
        .combinations()
        .iter()
        .flat_map(|c| c.terms.iter())
        .filter(|t| model.load_case(t.case).is_none())
        .count();
    if dangling_terms > 0 {
        warnings.push(format!(
            "{dangling_terms} combination term(s) reference a nonexistent load case and were dropped on export (not written)"
        ));
    }
    let dangling_tv = model
        .loads()
        .dynamic
        .time_varying
        .iter()
        .filter(|l| model.load_case(LoadCaseId(l.case)).is_none())
        .count();
    if dangling_tv > 0 {
        warnings.push(format!(
            "{dangling_tv} time-varying static load(s) reference a nonexistent load case and were dropped on export (not written)"
        ));
    }
    warnings.extend(extension_dangling_warnings(model));
    // 0.19b export audit: a member whose direction is degenerate
    // or whose reference vector is parallel to it has no Civil
    // beta angle; both exporters write beta = 0, which silently
    // re-orients the section — count it instead.
    let beta_fallback = model
        .members()
        .iter()
        .filter(|m| {
            let (Some(a), Some(b)) = (model.node(m.node_i), model.node(m.node_j)) else {
                return false;
            };
            civil_nx_beta([b.x - a.x, b.y - a.y, b.z - a.z], m.ref_vec).is_none()
        })
        .count();
    if beta_fallback > 0 {
        warnings.push(format!(
            "{beta_fallback} member(s) have a degenerate direction or a reference vector parallel to it; beta angle exported as 0 (section orientation not carried for them) — fix the member geometry/reference vector to keep the orientation"
        ));
    }
    // 0.19b export audit: display settings (units / UCS / coord
    // mode) have no record in either subset; coordinates export
    // in global SI regardless — name the loss when non-default
    // so a UCS-based workflow is not silently re-based.
    if *model.settings() != crate::ucs::ProjectSettings::default() {
        warnings.push(
            "project display settings (units / UCS / coordinate mode) not exported (subset has no record for them); coordinates are exported in global SI".into(),
        );
    }
    Ok(PreparedExport {
        materials,
        member_mat,
        plate_mats,
        sections,
        member_sec,
        thicknesses,
        plate_thk,
        plate_elem,
        case_names,
        combo_names,
        warnings,
    })
}

/// Export the model as MGT text (subset documented above).
///
/// Returns the text plus warnings for data the subset cannot carry
/// (stages, tendons, design data, …).  Plate pressure loads are
/// written as real `*PRESSURE` records (X2; the importer has read
/// them since PP4b) under their load case's `*USE-STLD`.
pub fn export_mgt(model: &EditModel) -> Result<(String, Vec<String>), String> {
    let mut warnings = Vec::new();
    let mut out = String::new();
    out.push_str("; MGT text command file (SectionProperties export)\n");
    out.push_str(
        "; Subset: UNIT NODE MATERIAL SECTION THICKNESS ELEMENT CONSTRAINT FRAME-RLS\n\
         ; STLDCASE USE-STLD SELFWEIGHT CONLOAD BEAMLOAD PRESSURE LOADCOMB\n\
         ; (export subset;\n\
         ; the importer also reads the real Civil NX 9.6.5 dialect).\n\
         ; *APUS-* sections are Apus extensions (not Civil NX dialect): boundary\n\
         ; data with no calibrated real-format record; other software should\n\
         ; skip them. Semi-rigid springs use FRAME-RLS values (partial).\n",
    );
    out.push_str("*VERSION\n   1.0\n");
    out.push_str("*UNIT    ; Force, Length, Heat, Temperature\n   N, M, KJ, C\n");
    let prep = prepare_export(model)?;
    warnings.extend(prep.warnings.iter().cloned());
    let (materials, member_mat, plate_mats, sections, member_sec, thicknesses, plate_thk) = (
        &prep.materials,
        &prep.member_mat,
        &prep.plate_mats,
        &prep.sections,
        &prep.member_sec,
        &prep.thicknesses,
        &prep.plate_thk,
    );
    let plate_elem = &prep.plate_elem;

    out.push_str("*MATERIAL    ; id, type, name, E, nu, alpha, density, G, strength\n");
    for m in materials {
        let ty = match m.kind {
            MaterialType::Steel => "STEEL",
            MaterialType::Concrete => "CONC",
            MaterialType::User => "USER",
        };
        out.push_str(&format!(
            "   {}, {}, {}, {}, {}, {}, {}, {}, {}\n",
            m.id.0,
            ty,
            clean_name(&m.name, "MAT"),
            num(m.e),
            num(m.nu),
            num(m.alpha),
            num(m.density),
            num(m.g),
            num(m.strength)
        ));
    }

    out.push_str("*SECTION    ; id, VALUE, name / area, asy, asz, j, iy, iz, depth, width\n");
    for (id, name, v, _use_shear) in sections {
        out.push_str(&format!(
            "   {}, VALUE, {}\n   {}, {}, {}, {}, {}, {}, {}, {}\n",
            id.0,
            clean_name(name, "SEC"),
            num(v.area),
            num(v.asy),
            num(v.asz),
            num(v.j),
            num(v.iy),
            num(v.iz),
            num(v.depth),
            num(v.width)
        ));
    }

    if !thicknesses.is_empty() {
        out.push_str("*THICKNESS    ; id, VALUE, name, thickness\n");
        for (id, t) in thicknesses {
            out.push_str(&format!("   {id}, VALUE, THK-{id}, {}\n", num(*t)));
        }
    }

    out.push_str("*NODE    ; id, x, y, z\n");
    for n in model.nodes() {
        out.push_str(&format!(
            "   {}, {}, {}, {}\n",
            n.id.0 + 1,
            num(n.x),
            num(n.y),
            num(n.z)
        ));
    }

    out.push_str("*ELEMENT    ; id, type, mat, pro, nodes..., beta\n");
    for m in model.members() {
        let truss = m.releases.iter().all(|r| r.is_pin());
        let (a, b) = (
            model
                .node(m.node_i)
                .map(|n| [n.x, n.y, n.z])
                .unwrap_or([0.0; 3]),
            model
                .node(m.node_j)
                .map(|n| [n.x, n.y, n.z])
                .unwrap_or([0.0; 3]),
        );
        let dir = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let beta = civil_nx_beta(dir, m.ref_vec).unwrap_or(0.0);
        out.push_str(&format!(
            "   {}, {}, {}, {}, {}, {}, {}\n",
            m.id.0 + 1,
            if truss { "TRUSS" } else { "BEAM" },
            member_mat[&m.id].0,
            member_sec[&m.id].0,
            m.node_i.0 + 1,
            m.node_j.0 + 1,
            num(beta)
        ));
    }
    for p in &model.plates().plates {
        let ns: Vec<String> = (0..4)
            .map(|k| {
                p.nodes
                    .get(k)
                    .map(|n| (n + 1).to_string())
                    .unwrap_or_else(|| "0".into())
            })
            .collect();
        out.push_str(&format!(
            "   {}, PLATE, {}, {}, {}\n",
            plate_elem[&p.id],
            plate_mats[&p.id],
            plate_thk[&p.id],
            ns.join(", ")
        ));
    }
    if !model.solids().solids.is_empty() {
        warnings.push(format!(
            "{} solid element(s) not exported (subset has no solid record; MGT calibration pending)",
            model.solids().solids.len()
        ));
    }
    if !model.solids().pressures.is_empty() {
        warnings.push(format!(
            "{} solid face pressure load(s) not exported (subset has no solid record)",
            model.solids().pressures.len()
        ));
    }
    // X1b: plate edge releases + plate kind travel in
    // *APUS-PLATE-RELEASE below.  X2: plate pressures are written
    // as *PRESSURE under their load case below.

    // ── Supports (mask here; prescribed values in
    // *APUS-SUPPORT-VALUE below, X1b).
    if !model.supports().is_empty() {
        out.push_str("*CONSTRAINT    ; node, mask, group\n");
        for (id, spec) in model.supports() {
            let mask: String = spec
                .dofs()
                .iter()
                .map(|d| if d.is_some() { '1' } else { '0' })
                .collect();
            if mask != "000000" {
                out.push_str(&format!("   {}, {mask}, \n", id.0 + 1));
            }
        }
    }

    // ── End releases (truss elements already imply full release).
    // X1b: semi-rigid springs use the real two-line FRAME-RLS
    // record (bVALUE=YES + rotational values; sample header
    // evidence only, value semantics uncalibrated — partial,
    // warned once).  Pin-only members keep the subset mask record.
    let released: Vec<&EditMember> = model
        .members()
        .iter()
        .filter(|m| {
            m.releases.iter().any(|r| !r.is_rigid()) && !m.releases.iter().all(|r| r.is_pin())
        })
        .collect();
    if !released.is_empty() {
        out.push_str(
            "*FRAME-RLS    ; elem, mask, group (two-line YES record = spring values, partial)\n",
        );
        let mut spring_members = 0usize;
        for m in released {
            if m.releases.iter().any(|r| r.is_spring()) {
                spring_members += 1;
                // FLAG_I / FLAG_J are 7 chars (Fx Fy Fz Mx My Mz
                // warping); translational + warping stay 0 (the
                // model has no such releases).
                let flag = |end: usize| -> String {
                    let mut f = String::from("000");
                    for k in 0..3 {
                        f.push(if m.releases[end + k].is_rigid() {
                            '0'
                        } else {
                            '1'
                        });
                    }
                    f.push('0');
                    f
                };
                let vals = |end: usize| -> String {
                    let mut v: Vec<String> = vec!["0".into(), "0".into(), "0".into()];
                    for k in 0..3 {
                        v.push(num(m.releases[end + k].spring_stiffness()));
                    }
                    v.push("0".into());
                    v.join(", ")
                };
                out.push_str(&format!(
                    "   {}, YES, {}, {}\n   {}, {}, \n",
                    m.id.0 + 1,
                    flag(0),
                    vals(0),
                    flag(3),
                    vals(3)
                ));
            } else {
                let mask: String = m
                    .releases
                    .iter()
                    .map(|r| if r.is_pin() { '1' } else { '0' })
                    .collect();
                out.push_str(&format!("   {}, {mask}, \n", m.id.0 + 1));
            }
        }
        if spring_members > 0 {
            warnings.push(format!(
                "{spring_members} member(s) with semi-rigid end springs exported as FRAME-RLS spring values (bVALUE=YES; value semantics uncalibrated against a real Civil sample, partial)"
            ));
        }
    }

    // ── Load cases and loads.
    out.push_str("*STLDCASE    ; name, type, description\n");
    for c in model.load_cases() {
        let ty = if c.name.eq_ignore_ascii_case("DL") {
            "DEAD"
        } else {
            "USER"
        };
        out.push_str(&format!("   {}, {ty}, \n", prep.case_names[&c.id]));
    }
    for c in model.load_cases() {
        out.push_str(&format!("*USE-STLD, {}\n", prep.case_names[&c.id]));
        if c.self_weight {
            let v = c.self_weight_vector();
            out.push_str(&format!(
                "*SELFWEIGHT    ; gx, gy, gz\n   {}, {}, {}\n",
                num(v[0]),
                num(v[1]),
                num(v[2])
            ));
        }
        let nodal = model.nodal_loads_in(c.id);
        if !nodal.is_empty() {
            out.push_str("*CONLOAD    ; node, fx, fy, fz, mx, my, mz, group\n");
            for (id, l) in nodal {
                out.push_str(&format!(
                    "   {}, {}, {}, {}, {}, {}, {}, \n",
                    id.0 + 1,
                    num(l.fx),
                    num(l.fy),
                    num(l.fz),
                    num(l.mx),
                    num(l.my),
                    num(l.mz)
                ));
            }
        }
        let uniform = model.member_uniform_loads_in(c.id);
        let point = model.member_point_loads_in(c.id);
        if !uniform.is_empty() || !point.is_empty() {
            out.push_str("*BEAMLOAD    ; elem, type, dir, x1, x2, p1, p2\n");
            for (id, q) in uniform {
                for (dir, v) in [("LX", q.qx), ("LY", q.qy), ("LZ", q.qz)] {
                    if v != 0.0 {
                        out.push_str(&format!(
                            "   {}, UNILOAD, {dir}, 0, 1, {}, {}\n",
                            id.0 + 1,
                            num(v),
                            num(v)
                        ));
                    }
                }
            }
            for (id, p) in point {
                for (dir, v) in [("LX", p.fx), ("LY", p.fy), ("LZ", p.fz)] {
                    if v != 0.0 {
                        out.push_str(&format!(
                            "   {}, CONLOAD, {dir}, {}, {}, {}, 0\n",
                            id.0 + 1,
                            num(p.xi),
                            num(p.xi),
                            num(v)
                        ));
                    }
                }
            }
        }
        // X2: plate face pressures as real *PRESSURE records, in
        // the exact field layout the importer parses (elem, PRES,
        // PLATE, FACE, dir, ..., PU at field 9; calibrated shape
        // from the Civil NX 9.6.5 sample).  Export units are N/m,
        // so p goes out raw (Pa).  LocalZ has no calibrated Civil
        // token; `LZ` mirrors the BEAMLOAD subset tokens and the
        // importer maps anything but GX/GY/GZ back to LocalZ
        // (partial: real Civil local-direction token unverified).
        let pressures: Vec<&PlatePressure> = model
            .plates()
            .pressures
            .iter()
            .filter(|pr| {
                pr.case == c.id.0 && model.plates().plates.iter().any(|pl| pl.id == pr.plate)
            })
            .collect();
        if !pressures.is_empty() {
            out.push_str(
                "*PRESSURE    ; elem, PRES, PLATE, FACE, dir, 0, 0, 0, NO, p, 0, 0, 0, 0, ,0\n",
            );
            for pr in pressures {
                let dir = match pr.dir {
                    PressureDir::LocalZ => "LZ",
                    PressureDir::GlobalX => "GX",
                    PressureDir::GlobalY => "GY",
                    PressureDir::GlobalZ => "GZ",
                };
                out.push_str(&format!(
                    "   {}, PRES, PLATE, FACE, {dir}, 0, 0, 0, NO, {}, 0, 0, 0, 0, ,0\n",
                    plate_elem[&pr.plate],
                    num(pr.p)
                ));
            }
        }
    }
    // Pressures pointing at a deleted case/plate cannot be placed
    // under any *USE-STLD: counted, never silently dropped.
    let orphan_pressures = model
        .plates()
        .pressures
        .iter()
        .filter(|pr| {
            model.load_case(LoadCaseId(pr.case)).is_none()
                || !model.plates().plates.iter().any(|pl| pl.id == pr.plate)
        })
        .count();
    if orphan_pressures > 0 {
        warnings.push(format!(
            "{orphan_pressures} plate pressure load(s) not exported (load case or plate no longer exists)"
        ));
    }

    // ── Combinations.
    if !model.combinations().is_empty() {
        out.push_str("*LOADCOMB    ; name, kind, active, type, description / ST, case, factor\n");
        for c in model.combinations() {
            out.push_str(&format!(
                "   {}, GEN, ACTIVE, 0, \n",
                prep.combo_names[&c.id]
            ));
            for t in c.terms.iter() {
                if let Some(name) = prep.case_name(t.case) {
                    out.push_str(&format!("   ST, {name}, {}\n", num(t.factor)));
                }
            }
        }
    }
    // ── Boundary springs/links: Apus extension sections (X1a).
    // Node/member references follow the +1 export numbering, plate
    // references the after-members element numbering (#1);
    // definition ids are already Civil-style (from 1) and go raw.
    let b = model.boundary();
    if b.point_springs
        .iter()
        .any(|s| export_node_exists(model, s.node))
    {
        out.push_str("*APUS-POINT-SPRING    ; node, kind, SDx, SDy, SDz, SRx, SRy, SRz\n");
        for s in b
            .point_springs
            .iter()
            .filter(|s| export_node_exists(model, s.node))
        {
            out.push_str(&format!(
                "   {}, {}, {}\n",
                s.node + 1,
                spring_kind_token(s.kind),
                s.k.iter().map(|v| num(*v)).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    if b.general_springs
        .iter()
        .any(|s| export_node_exists(model, s.node))
    {
        out.push_str(
            "*APUS-GENERAL-SPRING    ; node, kind, k11, k12, .. k66 (upper triangle, row-major)\n",
        );
        for s in b
            .general_springs
            .iter()
            .filter(|s| export_node_exists(model, s.node))
        {
            let vals: Vec<String> = (0..6)
                .flat_map(|a| (a..6).map(move |c| num(s.k[a][c])))
                .collect();
            out.push_str(&format!(
                "   {}, {}, {}\n",
                s.node + 1,
                spring_kind_token(s.kind),
                vals.join(", ")
            ));
        }
    }
    if b.surface_springs
        .iter()
        .any(|d| d.plates.iter().any(|p| plate_elem.contains_key(p)))
    {
        out.push_str("*APUS-SURFACE-SPRING    ; id, name, ks, direction, flip, kind, plates...\n");
        for d in &b.surface_springs {
            let dir = match d.direction {
                SurfaceSpringDirection::GlobalZ => "GLOBAL-Z",
                SurfaceSpringDirection::PlateNormal => "PLATE-NORMAL",
            };
            // Plate references use the exported element numbers
            // (after the members, #1); a reference to a deleted
            // plate is dropped and counted, never renumbered onto
            // a live element.
            let plates: Vec<String> = d
                .plates
                .iter()
                .filter_map(|p| plate_elem.get(p).map(|e| e.to_string()))
                .collect();
            if plates.is_empty() {
                continue;
            }
            out.push_str(&format!(
                "   {}, {}, {}, {dir}, {}, {}, {}\n",
                d.id,
                clean_name(&d.name, "SURFACE-SPRING"),
                num(d.ks),
                u8::from(d.flip),
                spring_kind_token(d.kind),
                plates.join(", ")
            ));
        }
    }
    if b.soil_springs
        .iter()
        .any(|d| d.members.iter().any(|m| export_member_exists(model, *m)))
    {
        out.push_str(
            "*APUS-SOIL-SPRING    ; id, name, m, b0x, b0y, b0_factor, ground_z, kind, members...\n",
        );
        for d in &b.soil_springs {
            let members: Vec<String> = d
                .members
                .iter()
                .filter(|m| export_member_exists(model, **m))
                .map(|m| (m + 1).to_string())
                .collect();
            if members.is_empty() {
                continue;
            }
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}, {}, {}, {}, {}\n",
                d.id,
                clean_name(&d.name, "SOIL-SPRING"),
                num(d.m),
                num(d.b0_x),
                num(d.b0_y),
                num(d.b0_factor),
                num(d.ground_z),
                spring_kind_token(d.kind),
                members.join(", ")
            ));
        }
    }
    if b.elastic_links
        .iter()
        .any(|l| export_node_exists(model, l.node_i) && export_node_exists(model, l.node_j))
    {
        out.push_str(
            "*APUS-ELASTIC-LINK    ; id, node_i, node_j, kind, SDx..SRz, ref_x, ref_y, ref_z\n",
        );
        for l in b
            .elastic_links
            .iter()
            .filter(|l| export_node_exists(model, l.node_i) && export_node_exists(model, l.node_j))
        {
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}, {}, {}, {}\n",
                l.id,
                l.node_i + 1,
                l.node_j + 1,
                spring_kind_token(l.kind),
                l.k.iter().map(|v| num(*v)).collect::<Vec<_>>().join(", "),
                num(l.ref_vec[0]),
                num(l.ref_vec[1]),
                num(l.ref_vec[2])
            ));
        }
    }
    if b.rigid_links
        .iter()
        .any(|r| export_node_exists(model, r.master))
    {
        out.push_str("*APUS-RIGID-LINK    ; master, mask(Dx Dy Dz Rx Ry Rz), slaves...\n");
        for r in b
            .rigid_links
            .iter()
            .filter(|r| export_node_exists(model, r.master))
        {
            let slaves: Vec<String> = r
                .slaves
                .iter()
                .filter(|n| export_node_exists(model, **n))
                .map(|n| (n + 1).to_string())
                .collect();
            out.push_str(&format!(
                "   {}, {}, {}\n",
                r.master + 1,
                mask6(&r.dofs),
                slaves.join(", ")
            ));
        }
    }
    if !b.general_link_properties.is_empty() {
        out.push_str("*APUS-GENERAL-LINK-PROPERTY    ; id, name, kind, SDx..SRz, mask\n");
        for p in &b.general_link_properties {
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}\n",
                p.id,
                clean_name(&p.name, "GENERAL-LINK"),
                general_link_kind_token(p.kind),
                p.k.iter().map(|v| num(*v)).collect::<Vec<_>>().join(", "),
                mask6(&p.dofs)
            ));
        }
    }
    if b.general_links.iter().any(|l| {
        export_node_exists(model, l.node_i)
            && export_node_exists(model, l.node_j)
            && b.general_link_properties
                .iter()
                .any(|p| p.id == l.property_id)
    }) {
        out.push_str(
            "*APUS-GENERAL-LINK    ; id, node_i, node_j, property_id, ref_x, ref_y, ref_z\n",
        );
        for l in b.general_links.iter().filter(|l| {
            export_node_exists(model, l.node_i)
                && export_node_exists(model, l.node_j)
                && b.general_link_properties
                    .iter()
                    .any(|p| p.id == l.property_id)
        }) {
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}, {}, {}\n",
                l.id,
                l.node_i + 1,
                l.node_j + 1,
                l.property_id,
                num(l.ref_vec[0]),
                num(l.ref_vec[1]),
                num(l.ref_vec[2])
            ));
        }
    }
    if b.node_axes
        .iter()
        .any(|a| export_node_exists(model, a.node))
    {
        out.push_str("*APUS-NODE-AXES    ; node, alpha_x, alpha_y, alpha_z (degrees)\n");
        for a in b
            .node_axes
            .iter()
            .filter(|a| export_node_exists(model, a.node))
        {
            out.push_str(&format!(
                "   {}, {}, {}, {}\n",
                a.node + 1,
                num(a.angles_deg[0]),
                num(a.angles_deg[1]),
                num(a.angles_deg[2])
            ));
        }
    }
    if !b.one_way_control.is_default() {
        let c = &b.one_way_control;
        out.push_str("*APUS-ONE-WAY-CONTROL    ; enabled, max_iterations, tolerance, slack_factor, disp_band\n");
        out.push_str(&format!(
            "   {}, {}, {}, {}, {}\n",
            u8::from(c.enabled),
            c.max_iterations,
            num(c.tolerance),
            num(c.slack_factor),
            num(c.disp_band)
        ));
    }
    // ── X1b extension sections: linear constraints, plate edge
    // releases + kind, prescribed support values, end offsets,
    // seismic devices.
    if b.linear_constraints
        .iter()
        .any(|c| export_linear_constraint_valid(model, c))
    {
        out.push_str(
            "*APUS-LINEAR-CONSTRAINT    ; id, slave_node, slave_dof, node, dof, coeff, ...\n",
        );
        for c in b
            .linear_constraints
            .iter()
            .filter(|c| export_linear_constraint_valid(model, c))
        {
            let mut fields = vec![
                c.id.to_string(),
                (c.slave_node + 1).to_string(),
                DOF_NAMES
                    .get(c.slave_dof)
                    .copied()
                    .unwrap_or("?")
                    .to_string(),
            ];
            for t in &c.terms {
                fields.push((t.node + 1).to_string());
                fields.push(DOF_NAMES.get(t.dof).copied().unwrap_or("?").to_string());
                fields.push(num(t.coeff));
            }
            out.push_str(&format!("   {}\n", fields.join(", ")));
        }
        // W1 constraint labels (annotation only).
        let labelled: Vec<_> = b
            .linear_constraints
            .iter()
            .filter(|c| {
                export_linear_constraint_valid(model, c)
                    && (!c.label.is_empty() || c.label_dir != [0.0; 3])
            })
            .collect();
        if !labelled.is_empty() {
            out.push_str("*APUS-CONSTRAINT-LABEL    ; constraint_id, dx, dy, dz, label\n");
            for c in labelled {
                // Same injection guard as `clean_name` (X4b):
                // control characters would split the record.
                let label: String = c
                    .label
                    .chars()
                    .map(|ch| {
                        if ch == ',' || ch == ';' || ch.is_control() {
                            ' '
                        } else {
                            ch
                        }
                    })
                    .collect();
                out.push_str(&format!(
                    "   {}, {}, {}, {}, {}\n",
                    c.id,
                    num(c.label_dir[0]),
                    num(c.label_dir[1]),
                    num(c.label_dir[2]),
                    label
                ));
            }
        }
    }
    let plate_ext: Vec<&EditPlate> = model
        .plates()
        .plates
        .iter()
        .filter(|p| p.has_edge_releases() || p.kind == PlateKind::Thick)
        .collect();
    if !plate_ext.is_empty() {
        out.push_str("*APUS-PLATE-RELEASE    ; plate, edge mask(4), THIN|THICK\n");
        for p in plate_ext {
            let mask: String = p
                .edge_releases
                .iter()
                .map(|r| if *r { '1' } else { '0' })
                .collect();
            let kind = match p.kind {
                PlateKind::Thin => "THIN",
                PlateKind::Thick => "THICK",
            };
            out.push_str(&format!("   {}, {mask}, {kind}\n", plate_elem[&p.id]));
        }
    }
    let prescribed: Vec<_> = model
        .supports()
        .iter()
        .filter(|(_, spec)| {
            spec.dofs()
                .iter()
                .any(|d| matches!(d, Some(v) if *v != 0.0))
        })
        .collect();
    if !prescribed.is_empty() {
        out.push_str("*APUS-SUPPORT-VALUE    ; node, mask(6), prescribed values (6)\n");
        for (id, spec) in prescribed {
            let mask: String = spec
                .dofs()
                .iter()
                .map(|d| if d.is_some() { '1' } else { '0' })
                .collect();
            let vals: Vec<String> = spec.dofs().iter().map(|d| num(d.unwrap_or(0.0))).collect();
            out.push_str(&format!("   {}, {mask}, {}\n", id.0 + 1, vals.join(", ")));
        }
    }
    if b.end_offsets
        .iter()
        .any(|o| export_member_exists(model, o.member))
    {
        out.push_str(
            "*APUS-END-OFFSET    ; member, ELEMENT|GLOBAL, i_x, i_y, i_z, j_x, j_y, j_z\n",
        );
        for o in b
            .end_offsets
            .iter()
            .filter(|o| export_member_exists(model, o.member))
        {
            let coord = match o.coord {
                OffsetCoord::Element => "ELEMENT",
                OffsetCoord::Global => "GLOBAL",
            };
            out.push_str(&format!(
                "   {}, {coord}, {}, {}, {}, {}, {}, {}\n",
                o.member + 1,
                num(o.i[0]),
                num(o.i[1]),
                num(o.i[2]),
                num(o.j[0]),
                num(o.j[1]),
                num(o.j[2])
            ));
        }
    }
    if b.seismic_devices
        .iter()
        .any(|d| export_node_exists(model, d.node_i) && export_node_exists(model, d.node_j))
    {
        out.push_str(
            "*APUS-SEISMIC-DEVICE    ; id, node_i, node_j, kind, k1, k2, qd, dy, radius, mu, weight, c_damp, alpha_exp, f_max, k_vertical, rot_factor, design_disp, design_vel, unload_alpha\n",
        );
        for d in b
            .seismic_devices
            .iter()
            .filter(|d| export_node_exists(model, d.node_i) && export_node_exists(model, d.node_j))
        {
            let params = [
                d.k1,
                d.k2,
                d.qd,
                d.dy,
                d.radius,
                d.mu,
                d.weight,
                d.c_damp,
                d.alpha_exp,
                d.f_max,
                d.k_vertical,
                d.rot_factor,
                d.design_disp,
                d.design_vel,
                d.unload_alpha,
            ];
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}\n",
                d.id,
                d.node_i + 1,
                d.node_j + 1,
                d.kind,
                params
                    .iter()
                    .map(|v| num(*v))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    if b.next_surface_spring_id != 0
        || b.next_soil_spring_id != 0
        || b.next_general_link_property_id != 0
        || b.next_general_link_id != 0
        || b.next_linear_constraint_id != 0
    {
        out.push_str(
            "*APUS-BOUNDARY-NEXT    ; next surface, soil, GL-property, GL, linear-constraint numbers\n",
        );
        out.push_str(&format!(
            "   {}, {}, {}, {}, {}\n",
            b.next_surface_spring_id,
            b.next_soil_spring_id,
            b.next_general_link_property_id,
            b.next_general_link_id,
            b.next_linear_constraint_id
        ));
    }
    // TH1a dynamic loads: extension sections, real carrying.
    let dyn_data = &model.loads().dynamic;
    if !dyn_data.functions.is_empty() {
        out.push_str(
            "*APUS-TIME-FUNCTION    ; id, name, unit(DIMENSIONLESS|G|MPS2), outside(ZERO|HOLD), source\n",
        );
        for f in &dyn_data.functions {
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}\n",
                f.id,
                clean_name(&f.name, "TIME-FUNCTION"),
                f.unit.token(),
                f.outside.token(),
                clean_name(&f.source, "-")
            ));
        }
        out.push_str("*APUS-TIME-FUNCTION-POINT    ; function_id, t, value\n");
        for f in &dyn_data.functions {
            for pt in &f.points {
                out.push_str(&format!("   {}, {}, {}\n", f.id, num(pt[0]), num(pt[1])));
            }
        }
    }
    if dyn_data
        .loads
        .iter()
        .any(|l| export_node_exists(model, l.node) && export_function_exists(model, l.function))
    {
        out.push_str(
            "*APUS-DYNAMIC-NODAL-LOAD    ; id, node, function_id, factor, Fx, Fy, Fz, Mx, My, Mz, enabled, arrival_s, phase_deg\n",
        );
        for l in dyn_data.loads.iter().filter(|l| {
            export_node_exists(model, l.node) && export_function_exists(model, l.function)
        }) {
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}, {}, {}, {}\n",
                l.id,
                l.node + 1,
                l.function,
                num(l.factor),
                l.components
                    .iter()
                    .map(|v| num(*v))
                    .collect::<Vec<_>>()
                    .join(", "),
                u8::from(l.enabled),
                num(l.arrival),
                num(l.phase_deg)
            ));
        }
    }
    // TH1b: time varying static loads (case by name — case ids
    // are reassigned on import), result functions, concurrent
    // result groups.
    if dyn_data.time_varying.iter().any(|l| {
        model.load_case(LoadCaseId(l.case)).is_some() && export_function_exists(model, l.function)
    }) {
        out.push_str(
            "*APUS-TIME-VARYING-STATIC    ; id, case_name, function_id, factor, enabled, arrival_s\n",
        );
        for l in dyn_data.time_varying.iter().filter(|l| {
            model.load_case(LoadCaseId(l.case)).is_some()
                && export_function_exists(model, l.function)
        }) {
            let Some(case_name) = prep.case_name(LoadCaseId(l.case)) else {
                continue;
            };
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}, {}\n",
                l.id,
                case_name,
                l.function,
                num(l.factor),
                u8::from(l.enabled),
                num(l.arrival)
            ));
        }
    }
    if dyn_data
        .result_functions
        .iter()
        .any(|f| export_result_function_valid(model, f))
    {
        out.push_str(
            "*APUS-RESULT-FUNCTION    ; id, name, channel(DISP|VEL|ACCEL-REL|ACCEL-ABS|BASE-SHEAR|MEMBER-FORCE|REACTION|GENERAL-LINK-FORCE), node(0 = base shear/member/link), dir(0..5), member(element+1 or general-link id, TH2a), end(0=i,1=j)\n",
        );
        for f in dyn_data
            .result_functions
            .iter()
            .filter(|f| export_result_function_valid(model, f))
        {
            out.push_str(&format!(
                "   {}, {}, {}, {}, {}, {}, {}\n",
                f.id,
                clean_name(&f.name, "RESULT-FUNCTION"),
                f.channel.token(),
                if matches!(
                    f.channel,
                    crate::dynamic_loads::ResultChannel::BaseShear
                        | crate::dynamic_loads::ResultChannel::MemberForce
                        | crate::dynamic_loads::ResultChannel::GeneralLinkForce
                ) {
                    0
                } else {
                    f.node + 1
                },
                f.dir,
                // Element ids export +1 like *ELEMENT; general-link
                // ids export as-is like *APUS-GENERAL-LINK.
                if f.channel == crate::dynamic_loads::ResultChannel::MemberForce {
                    f.member + 1
                } else {
                    f.member
                },
                f.end
            ));
        }
    }
    if dyn_data.concurrent_groups.iter().any(|g| {
        dyn_data
            .result_functions
            .iter()
            .any(|f| f.id == g.governing && export_result_function_valid(model, f))
    }) {
        out.push_str(
            "*APUS-CONCURRENT-RESULT-GROUP    ; id, name, governing_result_function_id, member_result_function_ids...\n",
        );
        for g in dyn_data.concurrent_groups.iter().filter(|g| {
            dyn_data
                .result_functions
                .iter()
                .any(|f| f.id == g.governing && export_result_function_valid(model, f))
        }) {
            out.push_str(&format!(
                "   {}, {}, {}, {}\n",
                g.id,
                clean_name(&g.name, "CONCURRENT-GROUP"),
                g.governing,
                g.members
                    .iter()
                    .filter(|m| {
                        dyn_data
                            .result_functions
                            .iter()
                            .any(|f| f.id == **m && export_result_function_valid(model, f))
                    })
                    .map(|m| m.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    if dyn_data.next_function_id > 1
        || dyn_data.next_load_id > 1
        || dyn_data.next_time_varying_id > 1
        || dyn_data.next_result_function_id > 1
        || dyn_data.next_concurrent_group_id > 1
    {
        out.push_str("*APUS-DYNAMIC-NEXT    ; next function, dynamic-load, time-varying, result-function, concurrent-group numbers\n");
        out.push_str(&format!(
            "   {}, {}, {}, {}, {}\n",
            dyn_data.next_function_id,
            dyn_data.next_load_id,
            dyn_data.next_time_varying_id,
            dyn_data.next_result_function_id,
            dyn_data.next_concurrent_group_id
        ));
    }
    // IF initial forces: extension sections, real carrying
    // (mode + both tables, so the frozen table round-trips
    // without silent activation).
    let ifd = &model.loads().initial_forces;
    if !ifd.is_default() {
        if ifd
            .geometric
            .iter()
            .any(|g| export_member_exists(model, g.member))
        {
            out.push_str("*APUS-INITIAL-FORCE-GEOM    ; member, n (N, tension +)\n");
            for g in ifd
                .geometric
                .iter()
                .filter(|g| export_member_exists(model, g.member))
            {
                out.push_str(&format!("   {}, {}\n", g.member + 1, num(g.n)));
            }
        }
        if ifd
            .element
            .iter()
            .any(|e| export_member_exists(model, e.member))
        {
            out.push_str("*APUS-INITIAL-FORCE-ELEMENT    ; member, f1..f12, stage_name|-\n");
            for e in ifd
                .element
                .iter()
                .filter(|e| export_member_exists(model, e.member))
            {
                let vals: Vec<String> = e.f.iter().map(|v| num(*v)).collect();
                let stage = e
                    .stage
                    .as_deref()
                    .map(|n| clean_name(n, "STAGE"))
                    .unwrap_or_else(|| "-".into());
                out.push_str(&format!(
                    "   {}, {}, {stage}\n",
                    e.member + 1,
                    vals.join(", ")
                ));
            }
        }
        use crate::initial_forces::{BucklingParticipation, InitialForceMode, PDeltaCoupling};
        out.push_str("*APUS-INITIAL-FORCE-CONTROL    ; mode, global_factor, p_delta_coupling, p_delta_factor, buckling, buckling_factor, modal_stiffening, modal_factor, balance_force_tol, balance_moment_tol, equilibrium_modal_stiffening\n");
        out.push_str(&format!(
            "   {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}\n",
            match ifd.mode {
                InitialForceMode::GeometricOnly => "GEOMETRIC",
                InitialForceMode::Equilibrium => "EQUILIBRIUM",
            },
            num(ifd.global_factor),
            match ifd.p_delta_coupling {
                PDeltaCoupling::Add => "ADD",
                PDeltaCoupling::Fixed => "FIXED",
                PDeltaCoupling::Ignore => "IGNORE",
            },
            num(ifd.p_delta_factor),
            match ifd.buckling {
                BucklingParticipation::Constant => "CONSTANT",
                BucklingParticipation::Variable => "VARIABLE",
                BucklingParticipation::Ignore => "IGNORE",
            },
            num(ifd.buckling_factor),
            u8::from(ifd.modal_stress_stiffening),
            num(ifd.modal_factor),
            num(ifd.balance_force_tol),
            num(ifd.balance_moment_tol),
            u8::from(ifd.equilibrium_modal_stiffening)
        ));
    }
    // IFb Load Contribution (entry-level partial): carried by
    // case name so renumbering cannot mis-point it.
    let lc = &model.loads().load_contribution;
    let lc_valid: Vec<_> = lc
        .entries
        .iter()
        .filter_map(|e| {
            prep.case_name(LoadCaseId(e.case))
                .map(|name| (name, e.factor))
        })
        .collect();
    if !lc_valid.is_empty() {
        out.push_str("*APUS-LOAD-CONTRIBUTION    ; case_name, factor\n");
        for (name, factor) in lc_valid {
            out.push_str(&format!("   {name}, {}\n", num(factor)));
        }
    }
    out.push_str("*ENDDATA\n");

    // Data the subset does not carry — counted per class instead of
    // dropping silently (X1a).
    warnings.extend(uncarried_warnings(model, "exported"));
    // 0.19b export audit: the MGT *MATERIAL record carries
    // kind/E/nu/alpha/density/G/strength but not standard/grade,
    // and *SECTION VALUE carries stiffness only — both losses
    // were counted on the JSON path but silent here.  Referenced
    // library items only, matching the JSON counting (#12).
    let referenced_mats: std::collections::HashSet<u32> = member_mat
        .values()
        .map(|id| id.0)
        .chain(plate_mats.values().copied())
        .collect();
    let grade_mats = materials
        .iter()
        .filter(|m| referenced_mats.contains(&m.id.0) && !m.grade.is_empty())
        .count();
    if grade_mats > 0 {
        warnings.push(format!(
            "{grade_mats} referenced material(s) exported as values; standard/grade not carried (MGT *MATERIAL record has no standard/grade field)"
        ));
    }
    let referenced_secs: std::collections::HashSet<SectionId> =
        member_sec.values().copied().collect();
    // Only profile-shaped library sections lose geometry; a
    // VALUE section (or a synthesised SEC-AUTO) is already
    // stiffness-only, so warning for it would be noise.
    let profile_secs = model
        .sections()
        .iter()
        .filter(|x| referenced_secs.contains(&x.id) && !matches!(x.shape, SectionShape::Value(_)))
        .count();
    if profile_secs > 0 {
        warnings.push(format!(
            "{profile_secs} referenced section(s) exported as VALUE stiffness only; profile geometry / offsets / warping not carried"
        ));
    }
    if !model.tapered_groups().is_empty() {
        warnings.push(format!(
            "{} tapered section group(s) exported as plain VALUE sections",
            model.tapered_groups().len()
        ));
    }
    reject_non_finite_mgt(&out)?;
    Ok((out, warnings))
}

/// Export the model as MIDAS Civil **JSON (DBG)** text (EXT2,
/// partial).
///
/// Coverage is aligned with [`import_civil_json`]: the same 14 keys
/// (`UNIT NODE ELEM MATL SECT THIK CONS FRLS STLD BODF CNLD BMLD
/// PRES LCOM-GEN`) plus sample-shaped `PJCF` / `STYP` basics, under
/// a `{"DBG": {...}}` wrapper.  Field shapes follow the real Civil
/// NX 9.6.5 sample records and the official MIDAS API Online Manual
/// (DB endpoint schemas; e.g. SECT `VALUE` carries
/// `SECT_BEFORE.SECT_I.STIFF`, MATL `P_TYPE: 2` carries
/// `ELAST/POISN/THERMAL/DEN/MASS`, BMLD items carry `D`/`P` arrays).
///
/// Units are `KN` / `M` (the sample's unit system), so every value
/// is scaled from internal SI: forces and moments /1000, pressures
/// and elastic moduli /1000 (kN/m²), `DEN` is weight density
/// (kN/m³ = density·g/1000) and `MASS` mass density (t/m³).
/// Node / member element numbers are `id + 1` and plate element
/// numbers continue after the members (no member/plate collision),
/// as in the MGT export; material / section / thickness numbers
/// are the library numbers.  Section `ASY`/`ASZ` and
/// `USE_SHEAR_DEFORM` follow the solver shear caliber (section
/// mode + global switch), and plates without a usable material
/// link get a synthesised `MAT-AUTO-PLATE` with the solver
/// defaults — both counted in the warnings.
///
/// Sections go out as `VALUE` stiffness records (`AREA/ASY/ASZ/
/// RXX/RYY/RZZ` = A/Asy/Asz/J/Iy/Iz, `vSIZE` = [depth, width, 0…]):
/// profile geometry is not carried (counted in the warnings).
/// Materials go out as isotropic `P_TYPE: 2` records so E/ν/α/
/// density survive exactly; grade/standard, strength and a
/// non-derived G are not carried (counted).  Boundary data beyond
/// `CONS`/`FRLS` (springs, links, linear constraints, end offsets,
/// node axes, seismic devices, plate kind/edge releases,
/// prescribed support values), dynamic-load data and everything
/// [`uncarried_warnings`] names are counted per class — no silent
/// loss.
///
/// **Partial:** verified only by re-importing through
/// [`import_civil_json`] (round-trip tests); whether Civil NX
/// itself opens the file is unverified, and the dialog / docs say
/// so.  Semi-rigid end springs use `FRLS` `bVALUE` values, whose
/// semantics are uncalibrated (same partial as FRAME-RLS).
pub fn export_midas_json(model: &EditModel) -> Result<(String, Vec<String>), String> {
    use serde_json::{Map, Value, json};
    // kN per newton; lengths stay in metres.
    const KF: f64 = 0.001;
    let prep = prepare_export(model)?;
    let mut warnings: Vec<String> = Vec::new();
    warnings.push(
        "MIDAS JSON export is partial: verified by Apus re-import only; \
         opening in Civil NX is unverified"
            .into(),
    );
    warnings.extend(prep.warnings.iter().cloned());
    let mut dbg = Map::new();
    let table = |rows: Vec<(u32, Value)>| -> Value {
        let mut m = Map::new();
        for (id, v) in rows {
            m.insert(id.to_string(), v);
        }
        Value::Object(m)
    };

    // PJCF / STYP basics, sample-shaped (project info / structure
    // type carry no model data here; gravity matches the sample).
    dbg.insert(
        "PJCF".into(),
        table(vec![(1, json!({"USER": "Apus", "ADDRESS": ""}))]),
    );
    dbg.insert(
        "UNIT".into(),
        table(vec![(
            1,
            json!({"FORCE": "KN", "DIST": "M", "HEAT": "KJ", "TEMPER": "C"}),
        )]),
    );
    dbg.insert(
        "STYP".into(),
        table(vec![(
            1,
            json!({
                "STYP": 0, "MASS": 1, "GRAV": 9.806, "TEMP": 0.0,
                "bALIGNBEAM": false, "bALIGNSLAB": false,
                "bMASSOFFSET": false, "bROTRIGID": false,
                "bSELFWEIGHT": false
            }),
        )]),
    );

    // NODE
    dbg.insert(
        "NODE".into(),
        table(
            model
                .nodes()
                .iter()
                .map(|n| (n.id.0 + 1, json!({"X": n.x, "Y": n.y, "Z": n.z})))
                .collect(),
        ),
    );

    // MATL: isotropic P_TYPE 2 for exact E/nu/alpha/density.
    // Loss counts cover referenced materials only (#12);
    // unreferenced library entries are still written.
    let referenced_mats: std::collections::HashSet<u32> = prep
        .member_mat
        .values()
        .map(|id| id.0)
        .chain(prep.plate_mats.values().copied())
        .collect();
    let mut grade_mats = 0usize;
    let mut strength_mats = 0usize;
    let mut g_mats = 0usize;
    dbg.insert(
        "MATL".into(),
        table(
            prep.materials
                .iter()
                .map(|m| {
                    if referenced_mats.contains(&m.id.0) {
                        if !m.grade.is_empty() {
                            grade_mats += 1;
                        }
                        if m.strength != 0.0 {
                            strength_mats += 1;
                        }
                        let g_derived = m.e / (2.0 * (1.0 + m.nu));
                        if (m.g - g_derived).abs() > 1e-9 * g_derived.abs().max(1.0) {
                            g_mats += 1;
                        }
                    }
                    let ty = match m.kind {
                        MaterialType::Steel => "STEEL",
                        MaterialType::Concrete => "CONC",
                        MaterialType::User => "USER",
                    };
                    let damp = match m.kind {
                        MaterialType::Steel => 0.02,
                        MaterialType::Concrete => 0.05,
                        MaterialType::User => 0.0,
                    };
                    (
                        m.id.0,
                        json!({
                            "TYPE": ty,
                            "NAME": clean_name(&m.name, "MAT"),
                            "HE_SPEC": 0.0, "HE_COND": 0.0, "PLMT": 0,
                            "P_NAME": "", "bMASS_DENS": true,
                            "DAMP_RAT": damp,
                            "PARAM": [{
                                "P_TYPE": 2,
                                "ELAST": m.e * KF,
                                "POISN": m.nu,
                                "THERMAL": m.alpha,
                                "DEN": m.density * 9.80665 * KF,
                                "MASS": m.density * KF
                            }]
                        }),
                    )
                })
                .collect(),
        ),
    );
    if grade_mats > 0 {
        warnings.push(format!(
            "{grade_mats} referenced material(s) exported as isotropic values; standard/grade not carried (MATL P_TYPE 2)"
        ));
    }
    if strength_mats > 0 {
        warnings.push(format!(
            "{strength_mats} referenced material strength value(s) not exported (MATL record has no strength field)"
        ));
    }
    if g_mats > 0 {
        warnings.push(format!(
            "{g_mats} referenced material shear modulus value(s) not exported (re-derived as E/2(1+nu) on import)"
        ));
    }

    // SECT: VALUE stiffness records (official manual shape).
    dbg.insert(
        "SECT".into(),
        table(
            prep.sections
                .iter()
                .map(|(id, name, v, use_shear)| {
                    (
                        id.0,
                        json!({
                            "SECTTYPE": "VALUE",
                            "SECT_NAME": clean_name(name, "SEC"),
                            "CALC_OPT": false,
                            "SECT_BEFORE": {
                                "OFFSET_PT": "CC", "OFFSET_CENTER": 0,
                                "USER_OFFSET_REF": 0, "HORZ_OFFSET_OPT": 0,
                                "USERDEF_OFFSET_YI": 0.0,
                                "VERT_OFFSET_OPT": 0,
                                "USERDEF_OFFSET_ZI": 0.0,
                                "USE_SHEAR_DEFORM": use_shear,
                                "USE_WARPING_EFFECT": false,
                                "SHAPE": "H",
                                "SECT_I": {
                                    "vSIZE": [v.depth, v.width, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                                    "BUILT_FLAG": 1,
                                    "STIFF": {
                                        "AREA": v.area, "ASY": v.asy,
                                        "ASZ": v.asz, "RXX": v.j,
                                        "RYY": v.iy, "RZZ": v.iz,
                                        "CYP": 0.0, "CYM": 0.0,
                                        "CZP": 0.0, "CZM": 0.0,
                                        "QYB": 0.0, "QZB": 0.0,
                                        "Y": [0.0, 0.0, 0.0, 0.0],
                                        "Z": [0.0, 0.0, 0.0, 0.0],
                                        "IW": 0.0,
                                        "W": [0.0, 0.0, 0.0, 0.0],
                                        "CXY": [0.0, 0.0, 0.0, 0.0],
                                        "CXZ": [0.0, 0.0, 0.0, 0.0],
                                        "YS_YC": 0.0, "ZS_ZC": 0.0,
                                        "IP": v.iy + v.iz
                                    }
                                }
                            }
                        }),
                    )
                })
                .collect(),
        ),
    );
    let referenced_secs: std::collections::HashSet<SectionId> =
        prep.member_sec.values().copied().collect();
    // Same caliber as MGT (0.19b): only profile-shaped library
    // sections lose geometry; VALUE / SEC-AUTO sections are
    // already stiffness-only.
    let profile_secs = model
        .sections()
        .iter()
        .filter(|x| referenced_secs.contains(&x.id) && !matches!(x.shape, SectionShape::Value(_)))
        .count();
    if profile_secs > 0 {
        warnings.push(format!(
            "{profile_secs} referenced section(s) exported as VALUE stiffness only; profile geometry / offsets / warping not carried"
        ));
    }
    if !model.tapered_groups().is_empty() {
        warnings.push(format!(
            "{} tapered section group(s) exported as plain VALUE sections",
            model.tapered_groups().len()
        ));
    }

    // THIK
    dbg.insert(
        "THIK".into(),
        table(
            prep.thicknesses
                .iter()
                .map(|(id, t)| {
                    (
                        *id,
                        json!({
                            "NAME": id.to_string(), "TYPE": "VALUE",
                            "bINOUT": false, "T_IN": t, "T_OUT": 0.0,
                            "O_VALUE": 0.0
                        }),
                    )
                })
                .collect(),
        ),
    );

    // ELEM: members (BEAM/TRUSS) + plates (PLATE).
    let mut elems: Vec<(u32, Value)> = Vec::new();
    for m in model.members() {
        let truss = m.releases.iter().all(|r| r.is_pin());
        let (a, b) = (
            model
                .node(m.node_i)
                .map(|n| [n.x, n.y, n.z])
                .unwrap_or([0.0; 3]),
            model
                .node(m.node_j)
                .map(|n| [n.x, n.y, n.z])
                .unwrap_or([0.0; 3]),
        );
        let dir = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let beta = civil_nx_beta(dir, m.ref_vec).unwrap_or(0.0);
        elems.push((
            m.id.0 + 1,
            json!({
                "TYPE": if truss { "TRUSS" } else { "BEAM" },
                "MATL": prep.member_mat[&m.id].0,
                "SECT": prep.member_sec[&m.id].0,
                "NODE": [m.node_i.0 + 1, m.node_j.0 + 1, 0, 0, 0, 0, 0, 0],
                "ANGLE": beta, "STYPE": 0
            }),
        ));
    }
    for p in &model.plates().plates {
        let nodes: Vec<u32> = (0..8)
            .map(|k| p.nodes.get(k).map(|n| n + 1).unwrap_or(0))
            .collect();
        elems.push((
            prep.plate_elem[&p.id],
            json!({
                "TYPE": "PLATE",
                "MATL": prep.plate_mats[&p.id],
                "SECT": prep.plate_thk[&p.id],
                "NODE": nodes,
                "ANGLE": 0.0, "STYPE": 0
            }),
        ));
    }
    dbg.insert("ELEM".into(), table(elems));
    if !model.solids().solids.is_empty() {
        warnings.push(format!(
            "{} solid element(s) not exported (JSON subset has no solid record)",
            model.solids().solids.len()
        ));
    }
    if !model.solids().pressures.is_empty() {
        warnings.push(format!(
            "{} solid face pressure load(s) not exported (JSON subset has no solid record)",
            model.solids().pressures.len()
        ));
    }
    let plate_kind = model
        .plates()
        .plates
        .iter()
        .filter(|p| p.kind != PlateKind::Thin || p.has_edge_releases())
        .count();
    if plate_kind > 0 {
        warnings.push(format!(
            "{plate_kind} plate(s) with thick kind / edge releases exported as plain PLATE (kind/releases not carried)"
        ));
    }

    // CONS: 7-char mask (Dx Dy Dz Rx Ry Rz + warping 0).  Prescribed
    // (non-zero) support values have no CONS field: counted.
    let mut cons: Vec<(u32, Value)> = Vec::new();
    let mut prescribed = 0usize;
    for (id, spec) in model.supports() {
        let dofs = spec.dofs();
        if dofs.iter().any(|d| d.is_some_and(|v| v != 0.0)) {
            prescribed += 1;
        }
        let mask: String = dofs
            .iter()
            .map(|d| if d.is_some() { '1' } else { '0' })
            .collect();
        if mask != "000000" {
            cons.push((
                id.0 + 1,
                json!({"ITEMS": [{
                    "ID": 1, "GROUP_NAME": "",
                    "CONSTRAINT": format!("{mask}0")
                }]}),
            ));
        }
    }
    dbg.insert("CONS".into(), table(cons));
    if prescribed > 0 {
        warnings.push(format!(
            "{prescribed} support(s) with prescribed (non-zero) values exported as plain constraints; values not carried"
        ));
    }

    // FRLS: pin releases as flags, semi-rigid springs as bVALUE
    // values (kN·m/rad; semantics uncalibrated, partial).
    let mut frls: Vec<(u32, Value)> = Vec::new();
    let mut spring_members = 0usize;
    for m in model.members() {
        if m.releases.iter().all(|r| r.is_pin()) || m.releases.iter().all(|r| r.is_rigid()) {
            continue;
        }
        let bvalue = m.releases.iter().any(|r| r.is_spring());
        if bvalue {
            spring_members += 1;
        }
        let flag = |end: usize| -> String {
            let mut f = String::from("000");
            for k in 0..3 {
                f.push(if m.releases[end + k].is_rigid() {
                    '0'
                } else {
                    '1'
                });
            }
            f.push('0');
            f
        };
        let vals = |end: usize| -> Vec<f64> {
            let mut v = vec![0.0, 0.0, 0.0];
            for k in 0..3 {
                v.push(m.releases[end + k].spring_stiffness() * KF);
            }
            v.push(0.0);
            v
        };
        frls.push((
            m.id.0 + 1,
            json!({"ITEMS": [{
                "ID": 1, "GROUP_NAME": "", "bVALUE": bvalue,
                "FLAG_I": flag(0), "VALUE_I": vals(0),
                "FLAG_J": flag(3), "VALUE_J": vals(3)
            }]}),
        ));
    }
    dbg.insert("FRLS".into(), table(frls));
    if spring_members > 0 {
        warnings.push(format!(
            "{spring_members} member(s) with semi-rigid end springs exported as FRLS spring values (bVALUE=true; value semantics uncalibrated against a real Civil sample, partial)"
        ));
    }

    // STLD + BODF (self weight) + CNLD / BMLD / PRES per case.
    dbg.insert(
        "STLD".into(),
        table(
            model
                .load_cases()
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    (
                        i as u32 + 1,
                        json!({
                            "NO": i as u32 + 1,
                            "NAME": prep.case_names[&c.id],
                            "TYPE": if c.name.eq_ignore_ascii_case("DL") {
                                "D"
                            } else {
                                "USER"
                            },
                            "DESC": ""
                        }),
                    )
                })
                .collect(),
        ),
    );
    let mut bodf: Vec<(u32, Value)> = Vec::new();
    // ITEMS tables keyed by node/element number, items in case order.
    let mut cnld: Vec<(u32, Vec<Value>)> = Vec::new();
    let mut bmld: Vec<(u32, Vec<Value>)> = Vec::new();
    let mut pres: Vec<(u32, Vec<Value>)> = Vec::new();
    fn push_item(rows: &mut Vec<(u32, Vec<Value>)>, key: u32, item: Value) {
        match rows.iter_mut().find(|(k, _)| *k == key) {
            Some((_, items)) => items.push(item),
            None => rows.push((key, vec![item])),
        }
    }
    for c in model.load_cases() {
        let lc = prep.case_names[&c.id].clone();
        if c.self_weight {
            let v = c.self_weight_vector();
            bodf.push((
                bodf.len() as u32 + 1,
                json!({"LCNAME": lc, "GROUP_NAME": "", "FV": [v[0], v[1], v[2]]}),
            ));
        }
        for (id, l) in model.nodal_loads_in(c.id) {
            push_item(
                &mut cnld,
                id.0 + 1,
                json!({
                    "ID": 1, "LCNAME": lc, "GROUP_NAME": "",
                    "FX": l.fx * KF, "FY": l.fy * KF, "FZ": l.fz * KF,
                    "MX": l.mx * KF, "MY": l.my * KF, "MZ": l.mz * KF
                }),
            );
        }
        for (id, q) in model.member_uniform_loads_in(c.id) {
            for (dir, v) in [("LX", q.qx), ("LY", q.qy), ("LZ", q.qz)] {
                if v != 0.0 {
                    push_item(
                        &mut bmld,
                        id.0 + 1,
                        json!({
                            "ID": 1, "LCNAME": lc, "GROUP_NAME": "",
                            "CMD": "BEAM", "TYPE": "UNILOAD",
                            "DIRECTION": dir,
                            "USE_PROJECTION": false, "USE_ECCEN": false,
                            "D": [0.0, 1.0, 0.0, 0.0],
                            "P": [v * KF, v * KF, 0.0, 0.0],
                            "USE_ADDITIONAL": false,
                            "ADDITIONAL_I_END": 0.0,
                            "ADDITIONAL_J_END": 0.0,
                            "USE_ADDITIONAL_J_END": false
                        }),
                    );
                }
            }
        }
        for (id, p) in model.member_point_loads_in(c.id) {
            for (dir, v) in [("LX", p.fx), ("LY", p.fy), ("LZ", p.fz)] {
                if v != 0.0 {
                    push_item(
                        &mut bmld,
                        id.0 + 1,
                        json!({
                            "ID": 1, "LCNAME": lc, "GROUP_NAME": "",
                            "CMD": "BEAM", "TYPE": "CONLOAD",
                            "DIRECTION": dir,
                            "USE_PROJECTION": false, "USE_ECCEN": false,
                            "D": [p.xi, p.xi, 0.0, 0.0],
                            "P": [v * KF, 0.0, 0.0, 0.0],
                            "USE_ADDITIONAL": false,
                            "ADDITIONAL_I_END": 0.0,
                            "ADDITIONAL_J_END": 0.0,
                            "USE_ADDITIONAL_J_END": false
                        }),
                    );
                }
            }
        }
        for pr in model
            .plates()
            .pressures
            .iter()
            .filter(|pr| pr.case == c.id.0)
        {
            if !model.plates().plates.iter().any(|pl| pl.id == pr.plate) {
                continue;
            }
            let dir = match pr.dir {
                PressureDir::LocalZ => "LZ",
                PressureDir::GlobalX => "GX",
                PressureDir::GlobalY => "GY",
                PressureDir::GlobalZ => "GZ",
            };
            push_item(
                &mut pres,
                prep.plate_elem[&pr.plate],
                json!({
                    "ID": 1, "LCNAME": lc, "GROUP_NAME": "",
                    "CMD": "PRES", "ELEM_TYPE": "PLATE",
                    "FACE_EDGE_TYPE": "FACE", "DIRECTION": dir,
                    "OPT_PROJECTION": false,
                    "FORCES": [pr.p * KF, 0.0, 0.0, 0.0, 0.0]
                }),
            );
        }
    }
    let orphan_pressures = model
        .plates()
        .pressures
        .iter()
        .filter(|pr| {
            model.load_case(LoadCaseId(pr.case)).is_none()
                || !model.plates().plates.iter().any(|pl| pl.id == pr.plate)
        })
        .count();
    if orphan_pressures > 0 {
        warnings.push(format!(
            "{orphan_pressures} plate pressure load(s) not exported (load case or plate no longer exists)"
        ));
    }
    dbg.insert("BODF".into(), table(bodf));
    let items_table = |rows: Vec<(u32, Vec<Value>)>| -> Value {
        table(
            rows.into_iter()
                .map(|(k, items)| (k, json!({"ITEMS": items})))
                .collect(),
        )
    };
    dbg.insert("CNLD".into(), items_table(cnld));
    dbg.insert("BMLD".into(), items_table(bmld));
    dbg.insert("PRES".into(), items_table(pres));

    // LCOM-GEN: keys from 2, NO from 1 (sample shape).
    dbg.insert(
        "LCOM-GEN".into(),
        table(
            model
                .combinations()
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    (
                        i as u32 + 2,
                        json!({
                            "NO": i as u32 + 1,
                            "NAME": prep.combo_names[&c.id],
                            "ACTIVE": "ACTIVE", "bCB": false,
                            "iTYPE": 0, "DESC": "",
                            "vCOMB": c.terms.iter()
                                .filter_map(|t| prep.case_name(t.case).map(|name| json!({
                                "ANAL": "ST",
                                "LCNAME": name,
                                "FACTOR": t.factor
                            }))).collect::<Vec<_>>()
                        }),
                    )
                })
                .collect(),
        ),
    );

    // Boundary / dynamic classes the 14 keys do not carry (MGT
    // carries them in *APUS-* extension sections; JSON has no such
    // extension here) — counted per class, never silent.
    let b = model.boundary();
    let boundary_classes: [(&str, usize); 13] = [
        ("point spring(s)", b.point_springs.len()),
        ("general spring(s)", b.general_springs.len()),
        ("elastic link(s)", b.elastic_links.len()),
        ("rigid link(s)", b.rigid_links.len()),
        ("general link(s)", b.general_links.len()),
        ("general link propertie(s)", b.general_link_properties.len()),
        ("linear constraint(s)", b.linear_constraints.len()),
        ("beam end offset(s)", b.end_offsets.len()),
        ("node local axes definition(s)", b.node_axes.len()),
        ("seismic device(s)", b.seismic_devices.len()),
        ("surface spring definition(s)", b.surface_springs.len()),
        ("soil spring definition(s)", b.soil_springs.len()),
        (
            "one-way iteration control setting(s)",
            usize::from(!b.one_way_control.is_default()),
        ),
    ];
    for (name, n) in boundary_classes {
        if n > 0 {
            warnings.push(format!(
                "{n} {name} not exported (JSON subset has no record for them; MGT export carries them in *APUS-* sections)"
            ));
        }
    }
    let dyn_data = &model.loads().dynamic;
    let dynamic_classes: [(&str, usize); 5] = [
        ("time function(s)", dyn_data.functions.len()),
        ("dynamic nodal load(s)", dyn_data.loads.len()),
        ("time-varying static load(s)", dyn_data.time_varying.len()),
        ("result function(s)", dyn_data.result_functions.len()),
        (
            "concurrent result group(s)",
            dyn_data.concurrent_groups.len(),
        ),
    ];
    for (name, n) in dynamic_classes {
        if n > 0 {
            warnings.push(format!(
                "{n} {name} not exported (JSON subset has no record for them)"
            ));
        }
    }
    // IF initial forces travel in MGT *APUS-* sections; the JSON
    // subset has no record for them — counted, never silent.
    let ifd = &model.loads().initial_forces;
    if !ifd.is_default() {
        warnings.push(format!(
            "initial-force definition ({} geometric, {} element entr(ies)) not exported (JSON subset has no record for them; MGT export carries them in *APUS-* sections)",
            ifd.geometric.len(),
            ifd.element.len()
        ));
    }
    if !model.loads().load_contribution.entries.is_empty() {
        warnings.push(format!(
            "{} load-contribution entr(ies) not exported (JSON subset has no record for them; MGT export carries them in *APUS-LOAD-CONTRIBUTION)",
            model.loads().load_contribution.entries.len()
        ));
    }
    // Panel-zone data is named here too: neither subset carries
    // it, so it must not ride the "MGT carries them" wording
    // above (0.19b export audit).
    warnings.extend(uncarried_warnings(model, "exported"));

    let root = json!({"DBG": Value::Object(dbg)});
    reject_non_finite_json(&root)?;
    let text = serde_json::to_string_pretty(&root).unwrap_or_else(|_| "{}".into());
    Ok((text, warnings))
}

/// Decode Civil text bytes: UTF-8 (with/without BOM) and UTF-16 BOMs
/// are honoured, anything else that is not valid UTF-8 falls back to
/// GBK (Civil NX Chinese exports and Chinese Excel CSVs).  Returns the
/// text and the encoding label actually used.
pub fn decode_text_bytes(bytes: &[u8]) -> (String, &'static str) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), "UTF-8");
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return (
            encoding_rs::UTF_16LE.decode(bytes).0.into_owned(),
            "UTF-16LE",
        );
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return (
            encoding_rs::UTF_16BE.decode(bytes).0.into_owned(),
            "UTF-16BE",
        );
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_string(), "UTF-8"),
        Err(_) => (encoding_rs::GBK.decode(bytes).0.into_owned(), "GBK"),
    }
}

/// Resolve a Civil DB section name (`HW 100x100x6/8`, `C 10.0`,
/// `P 50x3`, `I20a`, …) to a crate section shape.  Normalisation:
/// upper-case, spaces dropped, `/` → `X`, a trailing `.0` dropped
/// (`C10.0` → `C10`); then every [`DbFamily`] designation is tried,
/// and finally the pipe pattern `P<d>X<t>` (mm) becomes a user pipe.
/// `None` = not in our tables (caller warns and skips the section).
pub fn resolve_db_section(name: &str) -> Option<SectionShape> {
    let norm: String = name
        .trim()
        .to_ascii_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '/' || c == '×' { 'X' } else { c })
        .collect();
    let mut variants = vec![norm.clone()];
    if let Some(v) = norm.strip_suffix(".0") {
        variants.push(v.to_string());
    }
    // Civil writes GB channels as `C 10.0`; our GbChannel table keys
    // them `[10` (GB/T 706 notation).
    if let Some(rest) = norm.strip_prefix('C') {
        variants.push(format!("[{rest}"));
        if let Some(v) = rest.strip_suffix(".0") {
            variants.push(format!("[{v}"));
        }
    }
    for v in &variants {
        for family in DbFamily::ALL {
            if let Some(d) = family
                .designations()
                .iter()
                .find(|d| d.eq_ignore_ascii_case(v))
            {
                return Some(SectionShape::Db {
                    family,
                    designation: d.to_string(),
                });
            }
        }
    }
    // Pipe: P50X3 (outer diameter × wall, mm in Civil DB names).
    if let Some(rest) = norm.strip_prefix('P') {
        if let Some((d, t)) = rest.split_once('X') {
            if let (Ok(d), Ok(t)) = (d.parse::<f64>(), t.parse::<f64>()) {
                if d > 0.0 && t > 0.0 && 2.0 * t < d {
                    return Some(SectionShape::User(UserShape::Pipe {
                        d: d / 1000.0,
                        t: t / 1000.0,
                    }));
                }
            }
        }
    }
    None
}

/// True for a 6/7-char Civil flag mask (`111000`, `0000110`).
fn is_mask(s: &str) -> bool {
    (6..=7).contains(&s.len()) && s.chars().all(|c| c == '0' || c == '1')
}

// ── Parser ─────────────────────────────────────────────────────────────

struct Scales {
    force: f64,  // newtons per file force unit
    length: f64, // metres per file length unit
    mass: f64,   // kilograms per file mass unit (paired with force)
}

impl Default for Scales {
    fn default() -> Self {
        Scales {
            force: 1.0,
            length: 1.0,
            mass: 1.0,
        }
    }
}

fn fields(line: &str) -> Vec<String> {
    let line = line.split(';').next().unwrap_or("");
    line.split(',').map(|f| f.trim().to_string()).collect()
}

fn fnum(f: &[String], i: usize) -> Option<f64> {
    f.get(i).and_then(|s| {
        if s.is_empty() {
            None
        } else {
            s.parse::<f64>().ok().filter(|v| v.is_finite())
        }
    })
}

fn inum(f: &[String], i: usize) -> Option<i64> {
    f.get(i).and_then(|s| s.parse::<i64>().ok())
}

/// A record id as `u32`: negative (or > u32::MAX) ids are
/// malformed, never wrapped by an `as u32` cast (X4b).
fn uid(v: i64) -> Option<u32> {
    u32::try_from(v).ok()
}

/// Map Civil `FLAG_I`/`FLAG_J` masks (Fx Fy Fz Mx My Mz [warping])
/// plus the two-line record's values to member rotational fixity
/// `[rx_i, ry_i, rz_i, rx_j, ry_j, rz_j]` (X1b).
///
/// Value semantics are **partial / uncalibrated**: the 9.6.5 sample
/// header gives the fields but every value is zero, so a flagged
/// rotational DOF with `bVALUE=YES` and a positive value is read
/// as a semi-rigid spring of that stiffness (force·length/rad in
/// file units); flagged with no/zero value is a pin.  Translational
/// / warping releases and values have no model counterpart: warned
/// once and marked partial, never silently dropped.
#[allow(clippy::too_many_arguments)]
fn release_fixity(
    flag_i: &str,
    vals_i: [f64; 7],
    flag_j: &str,
    vals_j: [f64; 7],
    bvalue: bool,
    scales: &Scales,
    report: &mut ImportReport,
    warned: &mut std::collections::HashSet<String>,
) -> [EndFixity; 6] {
    let mut rel = [EndFixity::Rigid; 6];
    for (end, flag, vals) in [(0usize, flag_i, vals_i), (3usize, flag_j, vals_j)] {
        let chars: Vec<char> = flag.chars().collect();
        for k in 0..7 {
            let flagged = chars.get(k) == Some(&'1');
            let v = vals[k];
            match k {
                0..=2 => {
                    if flagged || (bvalue && v != 0.0) {
                        warn_once(
                            report,
                            warned,
                            "frame-rls-translational",
                            "translational end release (Fx/Fy/Fz) unsupported, ignored (partial)"
                                .into(),
                        );
                        coverage_partial(
                            &mut report.coverage,
                            "FRAME-RLS",
                            "translational releases unsupported",
                        );
                    }
                }
                3..=5 => {
                    if flagged {
                        if bvalue && v > 0.0 {
                            rel[end + (k - 3)] =
                                EndFixity::Spring(v * scales.force * scales.length);
                            warn_once(
                                report,
                                warned,
                                "frame-rls-spring-values",
                                "FRAME-RLS spring values read as semi-rigid stiffness (value semantics uncalibrated against a real Civil sample, partial)"
                                    .into(),
                            );
                            coverage_partial(
                                &mut report.coverage,
                                "FRAME-RLS",
                                "spring value semantics uncalibrated (partial)",
                            );
                        } else {
                            if bvalue && v < 0.0 {
                                warn_once(
                                    report,
                                    warned,
                                    "frame-rls-negative-value",
                                    "negative FRAME-RLS spring value read as fully released (partial)"
                                        .into(),
                                );
                                coverage_partial(
                                    &mut report.coverage,
                                    "FRAME-RLS",
                                    "negative spring value degraded to pin",
                                );
                            }
                            rel[end + (k - 3)] = EndFixity::Pin;
                        }
                    } else if bvalue && v != 0.0 {
                        warn_once(
                            report,
                            warned,
                            "frame-rls-unflagged-value",
                            "FRAME-RLS spring value on an unflagged DOF ignored, read as rigid (partial)"
                                .into(),
                        );
                        coverage_partial(
                            &mut report.coverage,
                            "FRAME-RLS",
                            "unflagged spring value ignored",
                        );
                    }
                }
                _ => {
                    if flagged || (bvalue && v != 0.0) {
                        warn_once(
                            report,
                            warned,
                            "frame-rls-warping",
                            "warping end release unsupported, ignored (partial)".into(),
                        );
                        coverage_partial(
                            &mut report.coverage,
                            "FRAME-RLS",
                            "warping release unsupported",
                        );
                    }
                }
            }
        }
    }
    rel
}

/// Parse a DOF token (`DX`..`RZ`, case-insensitive) for the
/// `*APUS-LINEAR-CONSTRAINT` extension record.
fn parse_dof(tok: &str) -> Option<usize> {
    DOF_NAMES
        .iter()
        .position(|d| d.eq_ignore_ascii_case(tok.trim()))
}

fn warn_once(
    report: &mut ImportReport,
    warned: &mut std::collections::HashSet<String>,
    key: &str,
    msg: String,
) {
    if warned.insert(key.to_string()) {
        report.warnings.push(msg);
    }
}

/// Parse MGT/MCT text into a fresh model: the real Civil NX 9.6.5
/// dialect (module doc) plus our export subset.
///
/// Tolerant: comments, blank lines, mixed-case keywords, unknown
/// sections (skipped + warned, classified in the coverage table).
/// Malformed records of known sections are errors with line numbers —
/// a half-read model is worse than none.
pub fn import_mgt(text: &str) -> Result<(EditModel, ImportReport), String> {
    let mut report = ImportReport::default();
    let mut scales = Scales::default();
    let mut nodes: Vec<EditNode> = Vec::new();
    let mut materials: Vec<MaterialProp> = Vec::new();
    let mut sections: Vec<SectionProp> = Vec::new();
    let mut thicknesses: HashMap<u32, f64> = HashMap::new();
    // Raw element records, resolved after all sections are read (MGT
    // files are not guaranteed to order sections as we export them).
    struct RawElem {
        id: u32,
        kind: String,
        mat: u32,
        pro: u32,
        nodes: Vec<u32>,
        beta: f64,
        line: usize,
    }
    let mut elems: Vec<RawElem> = Vec::new();
    let mut supports: Vec<(NodeId, SupportSpec)> = Vec::new();
    let mut releases: HashMap<u32, [EndFixity; 6]> = HashMap::new();
    let mut cases: Vec<EditLoadCase> = Vec::new();
    let mut case_by_name: HashMap<String, LoadCaseId> = HashMap::new();
    let mut nodal: Vec<(NodeId, NodalLoadSpec, LoadCaseId)> = Vec::new();
    let mut uniform: Vec<(MemberId, MemberUniformLoad3D, LoadCaseId)> = Vec::new();
    let mut point: Vec<(MemberId, MemberPointLoad3D, LoadCaseId)> = Vec::new();
    let mut combos: Vec<EditLoadCombination> = Vec::new();
    let mut pressures: Vec<PlatePressure> = Vec::new();
    // X1a Apus extension sections (boundary springs/links).
    let mut boundary = BoundaryData::default();
    // TH1a extension sections (time functions / dynamic loads).
    let mut dynamic = DynamicLoadData::default();
    // IF initial-force extension sections.
    let mut initial_forces = crate::initial_forces::InitialForceData::default();
    let mut pending_load_contribution: Vec<(String, f64)> = Vec::new();
    // TH1b time varying static loads reference the case by name;
    // resolved after all cases are known.
    let mut pending_time_varying: Vec<(u32, String, u32, f64, bool, f64)> = Vec::new();
    let mut warned: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Two-line *FRAME-RLS: (elem, FLAG_I, values_I, bVALUE)
    // awaiting the FLAG_J line.
    let mut pending_release: Option<(u32, String, [f64; 7], bool)> = None;
    // X1b extension data applied after assembly.
    let mut support_values: Vec<(u32, [bool; 6], [f64; 6])> = Vec::new();
    let mut plate_ext: HashMap<u32, ([bool; 4], PlateKind)> = HashMap::new();
    // Unsupported *SECTION type: swallow its continuation lines.
    let mut section_skip_rest = false;
    let mut current_case: Option<LoadCaseId> = None;
    let mut section = String::new();
    let mut pending_section: Option<(u32, String, usize)> = None; // (id, name, header line) awaiting values
    let mut pending_combo: Option<usize> = None; // index into combos
    let mut unknown_sections: Vec<String> = Vec::new();
    // X4b import validation state.  Sections may arrive in any
    // order, so reference / declaration checks run after the
    // parse loop against the complete tables: `ref_checks` logs
    // every core reference (section, kind, id, line) that must
    // resolve, `declared_cases` / `case_refs` track *STLDCASE
    // declarations vs *USE-STLD / *LOADCOMB references, and the
    // duplicate counters feed counted later-wins warnings.
    #[derive(Clone, Copy)]
    enum RefKind {
        Node,
        MemberElem,
        PlateElem,
    }
    struct RefCheck {
        section: &'static str,
        kind: RefKind,
        id: u32,
        line: usize,
    }
    let mut ref_checks: Vec<RefCheck> = Vec::new();
    let mut declared_cases: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut case_refs: Vec<(&'static str, String, usize)> = Vec::new();
    let mut dup_thickness_ids: Vec<u32> = Vec::new();
    let mut dup_release_records = 0usize;
    let mut dup_plate_ext_records = 0usize;

    let ensure_case = |name: &str,
                       cases: &mut Vec<EditLoadCase>,
                       by_name: &mut HashMap<String, LoadCaseId>|
     -> LoadCaseId {
        let key = name.to_ascii_uppercase();
        if let Some(id) = by_name.get(&key) {
            return *id;
        }
        let id = LoadCaseId(cases.len() as u32);
        cases.push(EditLoadCase {
            id,
            name: name.to_string(),
            self_weight: false,
            self_weight_factor: EditLoadCase::DEFAULT_SELF_WEIGHT_FACTOR,
            self_weight_dir: EditLoadCase::DEFAULT_SELF_WEIGHT_DIR,
        });
        by_name.insert(key, id);
        id
    };

    for (ln, raw) in text.lines().enumerate() {
        let line_no = ln + 1;
        let trimmed = raw.split(';').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('*') {
            let (kw, arg) = match rest.split_once(',') {
                Some((k, a)) => (k.trim().to_ascii_uppercase(), a.trim().to_string()),
                None => (rest.trim().to_ascii_uppercase(), String::new()),
            };
            section = kw.clone();
            pending_section = None;
            section_skip_rest = false;
            if kw != "LOADCOMB" {
                pending_combo = None;
            }
            if let Some((elem, flag_i, vals_i, bvalue)) = pending_release.take() {
                report.warnings.push(format!(
                    "line {line_no}: *FRAME-RLS for element {elem} missing its FLAG_J line, J end read as unreleased"
                ));
                releases.insert(
                    elem,
                    release_fixity(
                        &flag_i,
                        vals_i,
                        "000000",
                        [0.0; 7],
                        bvalue,
                        &scales,
                        &mut report,
                        &mut warned,
                    ),
                );
            }
            coverage_touch(&mut report.coverage, &kw);
            match kw.as_str() {
                "USE-STLD" => {
                    let name = if arg.is_empty() { "DL" } else { &arg };
                    case_refs.push(("USE-STLD", name.to_string(), line_no));
                    current_case = Some(ensure_case(name, &mut cases, &mut case_by_name));
                }
                "VERSION"
                | "UNIT"
                | "NODE"
                | "MATERIAL"
                | "SECTION"
                | "THICKNESS"
                | "ELEMENT"
                | "CONSTRAINT"
                | "FRAME-RLS"
                | "STLDCASE"
                | "SELFWEIGHT"
                | "CONLOAD"
                | "BEAMLOAD"
                | "PRESSURE"
                | "LOADCOMB"
                | "ENDDATA"
                | "APUS-POINT-SPRING"
                | "APUS-GENERAL-SPRING"
                | "APUS-SURFACE-SPRING"
                | "APUS-SOIL-SPRING"
                | "APUS-ELASTIC-LINK"
                | "APUS-RIGID-LINK"
                | "APUS-GENERAL-LINK-PROPERTY"
                | "APUS-GENERAL-LINK"
                | "APUS-NODE-AXES"
                | "APUS-ONE-WAY-CONTROL"
                | "APUS-BOUNDARY-NEXT"
                | "APUS-LINEAR-CONSTRAINT"
                | "APUS-CONSTRAINT-LABEL"
                | "APUS-PLATE-RELEASE"
                | "APUS-SUPPORT-VALUE"
                | "APUS-END-OFFSET"
                | "APUS-SEISMIC-DEVICE"
                | "APUS-TIME-FUNCTION"
                | "APUS-TIME-FUNCTION-POINT"
                | "APUS-DYNAMIC-NODAL-LOAD"
                | "APUS-TIME-VARYING-STATIC"
                | "APUS-RESULT-FUNCTION"
                | "APUS-CONCURRENT-RESULT-GROUP"
                | "APUS-DYNAMIC-NEXT"
                | "APUS-INITIAL-FORCE-GEOM"
                | "APUS-INITIAL-FORCE-ELEMENT"
                | "APUS-INITIAL-FORCE-CONTROL"
                | "APUS-LOAD-CONTRIBUTION" => {}
                _ if metadata_note(&kw).is_some() || partial_note(&kw).is_some() => {}
                _ => {
                    if !unknown_sections.contains(&kw) {
                        unknown_sections.push(kw);
                    }
                }
            }
            continue;
        }
        let f = fields(raw);
        if !section.is_empty() {
            let i = coverage_touch(&mut report.coverage, &section.clone());
            report.coverage[i].records += 1;
        }
        if section_skip_rest {
            continue;
        }
        let err = |what: &str| format!("line {line_no}: malformed {what} record: {}", raw.trim());
        match section.as_str() {
            "VERSION" | "ENDDATA" => {}
            "UNIT" => {
                let force = f
                    .first()
                    .map(|s| s.to_ascii_uppercase())
                    .unwrap_or_default();
                (scales.force, scales.mass) = match force.as_str() {
                    "N" => (1.0, 1.0),
                    "KN" => (1.0e3, 1.0e3),
                    "KGF" => (9.806_65, 1.0),
                    "TONF" | "TF" => (9_806.65, 1.0e3),
                    other => {
                        report
                            .warnings
                            .push(format!("unknown force unit '{other}', read as N"));
                        (1.0, 1.0)
                    }
                };
                let length = f.get(1).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
                scales.length = match length.as_str() {
                    "M" => 1.0,
                    "CM" => 0.01,
                    "MM" => 0.001,
                    other => {
                        report
                            .warnings
                            .push(format!("unknown length unit '{other}', read as m"));
                        1.0
                    }
                };
            }
            "NODE" => {
                let id = inum(&f, 0).ok_or_else(|| err("*NODE"))?;
                let (x, y, z) = (
                    fnum(&f, 1).ok_or_else(|| err("*NODE"))?,
                    fnum(&f, 2).ok_or_else(|| err("*NODE"))?,
                    fnum(&f, 3).unwrap_or(0.0),
                );
                let id = uid(id).ok_or_else(|| err("*NODE (negative id)"))?;
                nodes.push(EditNode {
                    id: NodeId(id),
                    x: x * scales.length,
                    y: y * scales.length,
                    z: z * scales.length,
                });
            }
            "MATERIAL" => {
                let id = inum(&f, 0)
                    .and_then(uid)
                    .ok_or_else(|| err("*MATERIAL (negative id)"))?;
                let ty = f.get(1).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
                let name = f
                    .get(2)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("MAT-{id}"));
                let kind = match ty.as_str() {
                    "STEEL" => MaterialType::Steel,
                    "CONC" | "CONCRETE" => MaterialType::Concrete,
                    _ => MaterialType::User,
                };
                let stress = scales.force / (scales.length * scales.length);
                // Real Civil record: id, TYPE, name, SPHEAT, HEATCO,
                // PLAST, TUNIT, bMASS, DAMPRATIO, DATA1... where DATA1
                // type 1 = 1, STANDARD, CODE, DB, USEELAST, ELAST and
                // type 2 = 2, ELAST, POISN, THERMAL, DEN, MASS.  Our
                // export subset (9 fields, E at index 3) stays readable.
                let real = f.len() >= 10 && matches!(f[9].trim(), "1" | "2");
                let (mut e, nu, alpha, density, mut g, strength, standard, grade);
                if real && f[9].trim() == "1" {
                    standard = f.get(10).cloned().unwrap_or_default();
                    grade = f
                        .get(12)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| name.clone());
                    e = fnum(&f, 14).unwrap_or(0.0) * stress;
                    // ν/α/density/strength are not in the record: take
                    // them from our material DB by grade, else kind
                    // defaults (partial, noted in coverage).
                    let row = MATERIAL_DB
                        .iter()
                        .find(|r| r.grade.eq_ignore_ascii_case(&grade));
                    match row {
                        Some(r) => {
                            nu = r.nu;
                            alpha = r.alpha;
                            density = r.density;
                            strength = r.strength;
                            if e <= 0.0 {
                                e = r.e;
                            }
                        }
                        None => {
                            let (d_nu, d_alpha, d_density) = match kind {
                                MaterialType::Concrete => (0.2, 1.0e-5, 2500.0),
                                _ => (0.3, 1.2e-5, 7850.0),
                            };
                            nu = d_nu;
                            alpha = d_alpha;
                            density = d_density;
                            strength = 0.0;
                        }
                    }
                    g = 0.0;
                    coverage_partial(
                        &mut report.coverage,
                        "MATERIAL",
                        "ν/α/density/strength from material DB or kind defaults (not in record)",
                    );
                } else if real {
                    standard = "User".into();
                    grade = String::new();
                    e = fnum(&f, 10).unwrap_or(0.0) * stress;
                    nu = fnum(&f, 11).unwrap_or(0.3);
                    alpha = fnum(&f, 12).unwrap_or(1.2e-5);
                    // DEN is weight density in file units in Civil;
                    // MASS is mass density (t/m3 in KN/M, kg/m3 in
                    // N/M — the mass unit paired with the force
                    // unit, EXT2).  A positive MASS wins (exact for
                    // light materials too); otherwise a DEN that
                    // scales to a plausible weight density is
                    // divided by g, and a small DEN is read as mass
                    // density instead (partial).
                    let den = fnum(&f, 13).unwrap_or(0.0);
                    let mass = fnum(&f, 14).unwrap_or(0.0);
                    let weight = den * scales.force / scales.length.powi(3);
                    density = if mass > 0.0 {
                        mass * scales.mass / scales.length.powi(3)
                    } else if weight > 20_000.0 {
                        weight / 9.806_65
                    } else if den > 0.0 {
                        // Ambiguous branch (EXT2 audit suggestion):
                        // a light material's weight density (e.g.
                        // timber ~5 kN/m3 in KN/M) lands here too
                        // and would be misread ~100x too light.
                        // The value is kept (heuristic), never
                        // silently: warn + coverage partial.
                        warn_once(
                            &mut report,
                            &mut warned,
                            "material-density-heuristic",
                            format!(
                                "material '{name}': MASS missing and DEN={den} is small, read as mass density {den} kg/m3 (heuristic, partial); if DEN is a light material's weight density the density is ~100x too small — check this material"
                            ),
                        );
                        coverage_partial(
                            &mut report.coverage,
                            "MATERIAL",
                            "density from DEN heuristic (MASS missing, small DEN read as mass density)",
                        );
                        den
                    } else {
                        7850.0
                    };
                    g = 0.0;
                    strength = 0.0;
                } else {
                    standard = "User".into();
                    grade = String::new();
                    e = fnum(&f, 3).unwrap_or(0.0) * stress;
                    nu = fnum(&f, 4).unwrap_or(0.3);
                    alpha = fnum(&f, 5).unwrap_or(1.2e-5);
                    density = fnum(&f, 6).unwrap_or(7850.0);
                    g = fnum(&f, 7).unwrap_or(0.0) * stress;
                    strength = fnum(&f, 8).unwrap_or(0.0) * stress;
                    if e <= 0.0 {
                        // DB materials in the subset carry no E; resolve
                        // the grade name against our material DB.
                        match MATERIAL_DB
                            .iter()
                            .find(|r| r.grade.eq_ignore_ascii_case(name.trim()))
                        {
                            Some(row) => {
                                e = row.e;
                                g = row.g();
                                report.warnings.push(format!(
                                    "material '{name}': E from database row {} {}",
                                    row.standard, row.grade
                                ));
                            }
                            None => {
                                return Err(format!(
                                    "line {line_no}: material '{name}' has no E and no database grade match"
                                ));
                            }
                        }
                    }
                }
                if e <= 0.0 {
                    return Err(format!("line {line_no}: material '{name}' has no usable E"));
                }
                if g <= 0.0 {
                    g = e / (2.0 * (1.0 + nu));
                }
                if materials.iter().any(|m| m.id.0 == id) {
                    return Err(format!(
                        "line {line_no}: duplicate material id {id} ('{name}'); material ids must be unique"
                    ));
                }
                materials.push(MaterialProp {
                    id: MaterialId(id),
                    name,
                    kind,
                    standard,
                    grade,
                    e,
                    nu,
                    g,
                    density,
                    alpha,
                    strength,
                    time_dependent: None,
                });
            }
            "SECTION" => {
                if let Some((id, name, header_line)) = pending_section.take() {
                    let l2 = scales.length.powi(2);
                    let l4 = scales.length.powi(4);
                    let v = ValueSection {
                        area: fnum(&f, 0).ok_or_else(|| err("*SECTION values"))? * l2,
                        asy: fnum(&f, 1).unwrap_or(0.0) * l2,
                        asz: fnum(&f, 2).unwrap_or(0.0) * l2,
                        j: fnum(&f, 3).ok_or_else(|| err("*SECTION values"))? * l4,
                        iy: fnum(&f, 4).ok_or_else(|| err("*SECTION values"))? * l4,
                        iz: fnum(&f, 5).ok_or_else(|| err("*SECTION values"))? * l4,
                        depth: fnum(&f, 6).unwrap_or(0.0) * scales.length,
                        width: fnum(&f, 7).unwrap_or(0.0) * scales.length,
                    };
                    let mut prop =
                        SectionProp::new(SectionId(id), &name, SectionShape::Value(v.clone()))
                            .map_err(|e| format!("line {line_no}: section '{name}': {e}"))?;
                    // Keep the file's exact values (compute() may derive
                    // depth/width placeholders for VALUE sections).
                    prop.values.area = v.area;
                    prop.values.iy = v.iy;
                    prop.values.iz = v.iz;
                    prop.values.j = v.j;
                    prop.values.asy = v.asy;
                    prop.values.asz = v.asz;
                    if v.depth > 0.0 {
                        prop.values.depth = v.depth;
                    }
                    if v.width > 0.0 {
                        prop.values.width = v.width;
                    }
                    if sections.iter().any(|x| x.id.0 == id) {
                        return Err(format!(
                            "line {header_line}: duplicate section id {id} ('{name}'); section ids must be unique"
                        ));
                    }
                    sections.push(prop);
                } else {
                    let id = inum(&f, 0)
                        .and_then(uid)
                        .ok_or_else(|| err("*SECTION (negative id)"))?;
                    let ty = f.get(1).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
                    let name = f
                        .get(2)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("SEC-{id}"));
                    match ty.as_str() {
                        "VALUE" | "" => pending_section = Some((id, name, line_no)),
                        "DBUSER" | "DB" => {
                            // Real record: id, DBUSER, name, OFFSET...,
                            // bSD, bWE, SHAPE, 1, DB_NAME, DB_SECT_NAME.
                            // Offsets / shear / warping flags are not
                            // applied (partial).
                            let db_name = f.last().map(|s| s.trim().to_string());
                            let shape = resolve_db_section(&name)
                                .or_else(|| db_name.as_deref().and_then(resolve_db_section));
                            match shape {
                                Some(shape) => {
                                    if sections.iter().any(|x| x.id.0 == id) {
                                        return Err(format!(
                                            "line {line_no}: duplicate section id {id} ('{name}'); section ids must be unique"
                                        ));
                                    }
                                    let prop = SectionProp::new(SectionId(id), &name, shape)
                                        .map_err(|e| {
                                            format!("line {line_no}: section '{name}': {e}")
                                        })?;
                                    sections.push(prop);
                                    coverage_partial(
                                        &mut report.coverage,
                                        "SECTION",
                                        "DB sections resolved by name; offsets/shear/warping flags ignored",
                                    );
                                }
                                None => {
                                    // Skip only this section; elements
                                    // referencing it fail clearly below.
                                    report.warnings.push(format!(
                                        "line {line_no}: DB section '{name}' not in the section tables, skipped (elements referencing section {id} will fail)"
                                    ));
                                    coverage_partial(
                                        &mut report.coverage,
                                        "SECTION",
                                        "unresolved DB section name(s) skipped",
                                    );
                                }
                            }
                        }
                        other => {
                            report.warnings.push(format!(
                                "line {line_no}: section type '{other}' ('{name}') unsupported, skipped (subset: VALUE/DBUSER/DB)"
                            ));
                            coverage_partial(
                                &mut report.coverage,
                                "SECTION",
                                "unsupported section type(s) skipped",
                            );
                            section_skip_rest = true;
                        }
                    }
                }
            }
            "THICKNESS" => {
                let id = inum(&f, 0)
                    .and_then(uid)
                    .ok_or_else(|| err("*THICKNESS (negative id)"))?;
                // Real: id, VALUE, name, YES/NO, t_in, t_out, ...;
                // subset: id, VALUE, name, t.
                let real = matches!(
                    f.get(3).map(|s| s.to_ascii_uppercase()).as_deref(),
                    Some("YES" | "NO")
                );
                let t = if real {
                    fnum(&f, 4)
                } else {
                    fnum(&f, 3).or_else(|| fnum(&f, 2))
                }
                .ok_or_else(|| err("*THICKNESS"))?;
                if thicknesses.insert(id, t * scales.length).is_some() {
                    // Shell-append semantics: later record wins,
                    // counted in a warning after the parse loop.
                    dup_thickness_ids.push(id);
                }
            }
            "ELEMENT" => {
                let id = inum(&f, 0)
                    .and_then(uid)
                    .ok_or_else(|| err("*ELEMENT (negative id)"))?;
                let kind = f.get(1).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
                // Material / property numbers: empty means none
                // (0); a present negative or non-numeric value is
                // malformed, never wrapped / silently zeroed.
                let mat = match f.get(2).map(|t| t.trim()) {
                    None | Some("") => 0,
                    Some(_) => inum(&f, 2)
                        .and_then(uid)
                        .ok_or_else(|| err("*ELEMENT material (negative id)"))?,
                };
                let pro = match f.get(3).map(|t| t.trim()) {
                    None | Some("") => 0,
                    Some(_) => inum(&f, 3)
                        .and_then(uid)
                        .ok_or_else(|| err("*ELEMENT property (negative id)"))?,
                };
                // Nodes by kind: frame elements carry 2 nodes then
                // ANGLE, iSUB (never nodes); plates carry 4 nodes
                // (0 = triangle corner) then type fields.  A
                // present negative / non-numeric node field is an
                // error (X4b: it used to be silently dropped,
                // turning a quad into a triangle); 0 / empty is
                // the triangle-corner sentinel.
                let elem_nodes = |range: std::ops::Range<usize>| -> Result<Vec<u32>, String> {
                    let mut ns = Vec::new();
                    for i in range {
                        match f.get(i).map(|t| t.trim()) {
                            None | Some("") | Some("0") => {}
                            Some(_) => {
                                let n = inum(&f, i)
                                    .and_then(uid)
                                    .ok_or_else(|| err("*ELEMENT node (negative id)"))?;
                                if n > 0 {
                                    ns.push(n);
                                }
                            }
                        }
                    }
                    Ok(ns)
                };
                let (ns, beta): (Vec<u32>, f64) = match kind.as_str() {
                    "PLATE" | "WALL" => (elem_nodes(4..8)?, 0.0),
                    "BEAM" | "TRUSS" | "TENSTR" | "COMPTR" => {
                        (elem_nodes(4..6)?, fnum(&f, 6).unwrap_or(0.0))
                    }
                    _ => (Vec::new(), 0.0),
                };
                elems.push(RawElem {
                    id,
                    kind,
                    mat,
                    pro,
                    nodes: ns,
                    beta,
                    line: line_no,
                });
            }
            "CONSTRAINT" => {
                // Real Civil lists several nodes space-separated in
                // field 0 (`1 12, 111000,`); the mask may carry a 7th
                // warping digit, which we do not model.
                let mask = f.get(1).map(|s| s.trim().to_string()).unwrap_or_default();
                let mut dofs = [None; 6];
                for (i, c) in mask.chars().take(6).enumerate() {
                    if c == '1' {
                        dofs[i] = Some(0.0);
                    }
                }
                if mask.chars().nth(6) == Some('1') {
                    warn_once(
                        &mut report,
                        &mut warned,
                        "constraint-warping",
                        "warping constraint (7th mask digit) unsupported, ignored (partial)".into(),
                    );
                    coverage_partial(
                        &mut report.coverage,
                        "CONSTRAINT",
                        "warping constraint unsupported",
                    );
                }
                let nodes_field = f.first().cloned().unwrap_or_default();
                let mut any = false;
                for tok in nodes_field.split_whitespace() {
                    let node: i64 = tok.parse().map_err(|_| err("*CONSTRAINT"))?;
                    let node = uid(node).ok_or_else(|| err("*CONSTRAINT (negative node id)"))?;
                    ref_checks.push(RefCheck {
                        section: "CONSTRAINT",
                        kind: RefKind::Node,
                        id: node,
                        line: line_no,
                    });
                    supports.push((NodeId(node), SupportSpec::custom(dofs)));
                    any = true;
                }
                if !any {
                    return Err(err("*CONSTRAINT"));
                }
            }
            "FRAME-RLS" => {
                if let Some((elem, flag_i, vals_i, bvalue)) = pending_release.take() {
                    // FLAG_J line: mask, values...
                    let flag_j = f.first().map(|s| s.trim().to_string()).unwrap_or_default();
                    if !is_mask(&flag_j) {
                        return Err(err("*FRAME-RLS (FLAG_J line)"));
                    }
                    let mut vals_j = [0.0; 7];
                    for (k, v) in vals_j.iter_mut().enumerate() {
                        *v = fnum(&f, 1 + k).unwrap_or(0.0);
                    }
                    let rel = release_fixity(
                        &flag_i,
                        vals_i,
                        &flag_j,
                        vals_j,
                        bvalue,
                        &scales,
                        &mut report,
                        &mut warned,
                    );
                    if releases.insert(elem, rel).is_some() {
                        dup_release_records += 1;
                    }
                } else {
                    let elem = inum(&f, 0)
                        .and_then(uid)
                        .ok_or_else(|| err("*FRAME-RLS (negative element id)"))?;
                    ref_checks.push(RefCheck {
                        section: "FRAME-RLS",
                        kind: RefKind::MemberElem,
                        id: elem,
                        line: line_no,
                    });
                    let f1 = f
                        .get(1)
                        .map(|s| s.trim().to_ascii_uppercase())
                        .unwrap_or_default();
                    if (f1 == "YES" || f1 == "NO")
                        && f.get(2).map(|s| is_mask(s.trim())).unwrap_or(false)
                    {
                        // Real two-line record: elem, bVALUE, FLAG_I,
                        // values... / FLAG_J, values...  Spring
                        // values are read by release_fixity (X1b,
                        // partial semantics).
                        let mut vals_i = [0.0; 7];
                        for (k, v) in vals_i.iter_mut().enumerate() {
                            *v = fnum(&f, 3 + k).unwrap_or(0.0);
                        }
                        pending_release =
                            Some((elem, f[2].trim().to_string(), vals_i, f1 == "YES"));
                    } else {
                        // Export subset: elem, mask6, group.
                        let mask = f.get(1).cloned().unwrap_or_default();
                        let mut rel = [EndFixity::Rigid; 6];
                        for (i, c) in mask.chars().take(6).enumerate() {
                            rel[i] = EndFixity::from_bool(c == '1');
                        }
                        if releases.insert(elem, rel).is_some() {
                            dup_release_records += 1;
                        }
                    }
                }
            }
            "STLDCASE" => {
                let name = f.first().cloned().unwrap_or_default();
                if !name.is_empty() {
                    declared_cases.insert(name.to_ascii_uppercase());
                    ensure_case(&name, &mut cases, &mut case_by_name);
                }
            }
            "SELFWEIGHT" => {
                // L1: (gx, gy, gz) is the factor x direction vector
                // (Civil NX -1.1 in z = factor 1.1 along -Z).
                let g = [
                    fnum(&f, 0).unwrap_or(0.0),
                    fnum(&f, 1).unwrap_or(0.0),
                    fnum(&f, 2).unwrap_or(-1.0),
                ];
                let case = match current_case {
                    Some(c) => c,
                    None => ensure_case("DL", &mut cases, &mut case_by_name),
                };
                let n = g[0].hypot(g[1]).hypot(g[2]);
                if n > 1e-12 && g.iter().all(|v| v.is_finite()) {
                    if let Some(c) = cases.iter_mut().find(|c| c.id == case) {
                        c.self_weight = true;
                        c.self_weight_factor = n;
                        c.self_weight_dir = [g[0] / n, g[1] / n, g[2] / n];
                    }
                } else {
                    report
                        .warnings
                        .push(format!("line {line_no}: zero self-weight vector ignored"));
                }
            }
            "CONLOAD" => {
                let node = inum(&f, 0)
                    .and_then(uid)
                    .ok_or_else(|| err("*CONLOAD (negative node id)"))?;
                ref_checks.push(RefCheck {
                    section: "CONLOAD",
                    kind: RefKind::Node,
                    id: node,
                    line: line_no,
                });
                let case = match current_case {
                    Some(c) => c,
                    None => ensure_case("DL", &mut cases, &mut case_by_name),
                };
                let fv = scales.force;
                let mv = scales.force * scales.length;
                nodal.push((
                    NodeId(node),
                    NodalLoadSpec::new(
                        fnum(&f, 1).unwrap_or(0.0) * fv,
                        fnum(&f, 2).unwrap_or(0.0) * fv,
                        fnum(&f, 3).unwrap_or(0.0) * fv,
                        fnum(&f, 4).unwrap_or(0.0) * mv,
                        fnum(&f, 5).unwrap_or(0.0) * mv,
                        fnum(&f, 6).unwrap_or(0.0) * mv,
                    ),
                    case,
                ));
            }
            "BEAMLOAD" => {
                let elem = inum(&f, 0)
                    .and_then(uid)
                    .ok_or_else(|| err("*BEAMLOAD (negative element id)"))?;
                let case = match current_case {
                    Some(c) => c,
                    None => ensure_case("DL", &mut cases, &mut case_by_name),
                };
                // Real: elem, BEAM, TYPE, DIR, bPROJ, bECC, ..., D1,
                // P1, D2, P2, ... (D at 10, P at 11/13).  Subset:
                // elem, TYPE, DIR, x1, x2, p1, p2.
                let real = matches!(
                    f.get(1).map(|s| s.to_ascii_uppercase()).as_deref(),
                    Some("BEAM" | "TRUSS")
                );
                let (ty, dir) = if real {
                    (
                        f.get(2).map(|s| s.to_ascii_uppercase()).unwrap_or_default(),
                        f.get(3).map(|s| s.to_ascii_uppercase()).unwrap_or_default(),
                    )
                } else {
                    (
                        f.get(1).map(|s| s.to_ascii_uppercase()).unwrap_or_default(),
                        f.get(2).map(|s| s.to_ascii_uppercase()).unwrap_or_default(),
                    )
                };
                let axis = match dir.as_str() {
                    "LX" | "GX" => 0,
                    "LY" | "GY" => 1,
                    _ => 2,
                };
                if dir.starts_with('G') {
                    // Member loads are local qx/qy/qz; a global load is
                    // mapped to the same-index local axis (exact for
                    // GZ on horizontal members), warned as partial.
                    warn_once(
                        &mut report,
                        &mut warned,
                        "beamload-global",
                        "global-direction beam load mapped to same-index local axis (partial)"
                            .into(),
                    );
                    coverage_partial(
                        &mut report.coverage,
                        "BEAMLOAD",
                        "global direction mapped to local axis",
                    );
                }
                if matches!(ty.as_str(), "UNILOAD" | "CONLOAD") {
                    ref_checks.push(RefCheck {
                        section: "BEAMLOAD",
                        kind: RefKind::MemberElem,
                        id: elem,
                        line: line_no,
                    });
                }
                match ty.as_str() {
                    "UNILOAD" => {
                        let (d1, d2, p1, p2) = if real {
                            (
                                fnum(&f, 10).unwrap_or(0.0),
                                fnum(&f, 12).unwrap_or(1.0),
                                fnum(&f, 11).unwrap_or(0.0),
                                fnum(&f, 13).unwrap_or(0.0),
                            )
                        } else {
                            (
                                fnum(&f, 3).unwrap_or(0.0),
                                fnum(&f, 4).unwrap_or(1.0),
                                fnum(&f, 5).unwrap_or(0.0),
                                fnum(&f, 6).unwrap_or(0.0),
                            )
                        };
                        if d1 > 1e-9 || d2 < 1.0 - 1e-9 {
                            warn_once(
                                &mut report,
                                &mut warned,
                                "beamload-span",
                                "partial-span uniform load applied over the full length (partial)"
                                    .into(),
                            );
                            coverage_partial(
                                &mut report.coverage,
                                "BEAMLOAD",
                                "partial span applied full-length",
                            );
                        }
                        if (p1 - p2).abs() > 1e-12 * p1.abs().max(p2.abs()).max(1.0) {
                            warn_once(
                                &mut report,
                                &mut warned,
                                "beamload-trapezoid",
                                "trapezoidal uniform load read as mean intensity (partial)".into(),
                            );
                            coverage_partial(
                                &mut report.coverage,
                                "BEAMLOAD",
                                "trapezoid read as mean intensity",
                            );
                        }
                        let q = 0.5 * (p1 + p2) * scales.force / scales.length;
                        let entry = uniform
                            .iter_mut()
                            .find(|(m, _, c)| m.0 == elem && *c == case);
                        let load = match entry {
                            Some((_, l, _)) => l,
                            None => {
                                uniform.push((MemberId(elem), MemberUniformLoad3D::zero(), case));
                                &mut uniform.last_mut().unwrap().1
                            }
                        };
                        match axis {
                            0 => load.qx += q,
                            1 => load.qy += q,
                            _ => load.qz += q,
                        }
                    }
                    "CONLOAD" => {
                        let (xi, p) = if real {
                            (
                                fnum(&f, 10).unwrap_or(0.5).clamp(0.0, 1.0),
                                fnum(&f, 11).unwrap_or(0.0) * scales.force,
                            )
                        } else {
                            (
                                fnum(&f, 3).unwrap_or(0.5).clamp(0.0, 1.0),
                                fnum(&f, 5).unwrap_or(0.0) * scales.force,
                            )
                        };
                        let mut load = MemberPointLoad3D::new(xi, 0.0, 0.0, 0.0);
                        match axis {
                            0 => load.fx = p,
                            1 => load.fy = p,
                            _ => load.fz = p,
                        }
                        if let Some((_, l, _)) = point
                            .iter_mut()
                            .find(|(m, l, c)| m.0 == elem && *c == case && l.xi == xi)
                        {
                            l.fx += load.fx;
                            l.fy += load.fy;
                            l.fz += load.fz;
                        } else {
                            point.push((MemberId(elem), load, case));
                        }
                    }
                    other => {
                        warn_once(
                            &mut report,
                            &mut warned,
                            &format!("beamload-type-{other}"),
                            format!(
                                "beam load type '{other}' skipped (subset: UNILOAD/CONLOAD; partial)"
                            ),
                        );
                        coverage_partial(
                            &mut report.coverage,
                            "BEAMLOAD",
                            "unsupported load type(s) skipped",
                        );
                    }
                }
            }
            "PRESSURE" => {
                // Real: elem, PRES, PLATE, FACE, DIR, ..., PU at 9.
                let elem = inum(&f, 0)
                    .and_then(uid)
                    .ok_or_else(|| err("*PRESSURE (negative element id)"))?;
                ref_checks.push(RefCheck {
                    section: "PRESSURE",
                    kind: RefKind::PlateElem,
                    id: elem,
                    line: line_no,
                });
                let case = match current_case {
                    Some(c) => c,
                    None => ensure_case("DL", &mut cases, &mut case_by_name),
                };
                let face = f.get(3).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
                if !face.is_empty() && face != "FACE" {
                    warn_once(
                        &mut report,
                        &mut warned,
                        "pressure-edge",
                        "edge pressure load read as face pressure (partial)".into(),
                    );
                    coverage_partial(
                        &mut report.coverage,
                        "PRESSURE",
                        "edge pressure read as face pressure",
                    );
                }
                let dir = match f.get(4).map(|s| s.to_ascii_uppercase()).as_deref() {
                    Some("GX") => PressureDir::GlobalX,
                    Some("GY") => PressureDir::GlobalY,
                    Some("GZ") => PressureDir::GlobalZ,
                    _ => PressureDir::LocalZ,
                };
                let pu = fnum(&f, 9).ok_or_else(|| err("*PRESSURE"))?;
                pressures.push(PlatePressure {
                    plate: elem,
                    case: case.0,
                    p: pu * scales.force / (scales.length * scales.length),
                    dir,
                });
            }
            "LOADCOMB" => {
                let first = f.first().cloned().unwrap_or_default();
                let first_up = first.to_ascii_uppercase();
                if matches!(first_up.as_str(), "ST" | "CB" | "RS" | "MV") {
                    // Term line: one or more TYPE,name,factor triples
                    // (real Civil packs several per line).
                    let mut i = 0;
                    while i + 2 < f.len() + 1 && i + 1 < f.len() {
                        let ty = f[i].to_ascii_uppercase();
                        if !matches!(ty.as_str(), "ST" | "CB" | "RS" | "MV") {
                            break;
                        }
                        let name = f.get(i + 1).cloned().unwrap_or_default();
                        let factor = fnum(&f, i + 2).unwrap_or(1.0);
                        if ty != "ST" {
                            warn_once(
                                &mut report,
                                &mut warned,
                                &format!("loadcomb-type-{ty}"),
                                format!(
                                    "combination term type '{ty}' skipped (only ST static cases; partial)"
                                ),
                            );
                            coverage_partial(
                                &mut report.coverage,
                                "LOADCOMB",
                                "non-ST terms skipped",
                            );
                        } else {
                            match pending_combo {
                                Some(idx) => {
                                    case_refs.push(("LOADCOMB", name.clone(), line_no));
                                    let case = ensure_case(&name, &mut cases, &mut case_by_name);
                                    combos[idx].terms.push(ComboTerm { case, factor });
                                }
                                None => {
                                    report.warnings.push(format!(
                                        "line {line_no}: combination term without a *LOADCOMB header, skipped"
                                    ));
                                }
                            }
                        }
                        i += 3;
                    }
                } else {
                    // Header: NAME=xxx, GEN, ACTIVE, ... (real) or the
                    // subset's plain name, GEN, ACTIVE, 0, description.
                    let name = first
                        .strip_prefix("NAME=")
                        .or_else(|| first.strip_prefix("name="))
                        .unwrap_or(&first)
                        .trim()
                        .to_string();
                    let name = if name.is_empty() { "COMB".into() } else { name };
                    combos.push(EditLoadCombination {
                        id: LoadCaseId(combos.len() as u32),
                        name,
                        terms: Vec::new(),
                    });
                    pending_combo = Some(combos.len() - 1);
                }
            }

            // ── Apus extension sections (X1a): boundary springs/links.
            // Self-invented format, so malformed records are hard
            // errors with line numbers, never silently dropped.
            // Stiffness scaling: translational F/L, rotational F·L,
            // ks F/L³, m F/L⁴, lengths L (export is always N/M).
            "APUS-POINT-SPRING" => {
                let node = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-POINT-SPRING"))?;
                let kind = f
                    .get(1)
                    .and_then(|t| parse_spring_kind(t))
                    .ok_or_else(|| err("*APUS-POINT-SPRING kind"))?;
                let mut k = [0.0; 6];
                for i in 0..6 {
                    let v = fnum(&f, 2 + i).ok_or_else(|| err("*APUS-POINT-SPRING"))?;
                    k[i] = v * if i < 3 {
                        scales.force / scales.length
                    } else {
                        scales.force * scales.length
                    };
                }
                boundary.point_springs.push(PointSpring {
                    node: node as u32,
                    k,
                    kind,
                });
            }
            "APUS-GENERAL-SPRING" => {
                let node = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-GENERAL-SPRING"))?;
                let kind = f
                    .get(1)
                    .and_then(|t| parse_spring_kind(t))
                    .ok_or_else(|| err("*APUS-GENERAL-SPRING kind"))?;
                let mut k = [[0.0; 6]; 6];
                let mut idx = 2;
                for a in 0..6 {
                    for c in a..6 {
                        let v = fnum(&f, idx).ok_or_else(|| err("*APUS-GENERAL-SPRING"))?;
                        idx += 1;
                        let scale = match (a < 3, c < 3) {
                            (true, true) => scales.force / scales.length,
                            (false, false) => scales.force * scales.length,
                            _ => scales.force,
                        };
                        k[a][c] = v * scale;
                        k[c][a] = k[a][c];
                    }
                }
                boundary.general_springs.push(GeneralSpring {
                    node: node as u32,
                    k,
                    kind,
                });
            }
            "APUS-SURFACE-SPRING" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-SURFACE-SPRING"))?;
                let name = f
                    .get(1)
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| err("*APUS-SURFACE-SPRING name"))?;
                let ks = fnum(&f, 2).ok_or_else(|| err("*APUS-SURFACE-SPRING"))? * scales.force
                    / scales.length.powi(3);
                let direction = match f.get(3).map(|t| t.trim().to_ascii_uppercase()).as_deref() {
                    Some("GLOBAL-Z") => SurfaceSpringDirection::GlobalZ,
                    Some("PLATE-NORMAL") => SurfaceSpringDirection::PlateNormal,
                    _ => return Err(err("*APUS-SURFACE-SPRING direction")),
                };
                let flip = match f.get(4).map(|t| t.trim()) {
                    Some("0") => false,
                    Some("1") => true,
                    _ => return Err(err("*APUS-SURFACE-SPRING flip")),
                };
                let kind = f
                    .get(5)
                    .and_then(|t| parse_spring_kind(t))
                    .ok_or_else(|| err("*APUS-SURFACE-SPRING kind"))?;
                let mut plates = Vec::new();
                for t in f.iter().skip(6) {
                    if t.trim().is_empty() {
                        continue;
                    }
                    let n: i64 = t
                        .trim()
                        .parse()
                        .map_err(|_| err("*APUS-SURFACE-SPRING plates"))?;
                    if n < 0 {
                        return Err(err("*APUS-SURFACE-SPRING plates"));
                    }
                    plates.push(n as u32);
                }
                boundary.surface_springs.push(SurfaceSpringDef {
                    id: id as u32,
                    name,
                    plates,
                    ks,
                    direction,
                    flip,
                    kind,
                });
            }
            "APUS-SOIL-SPRING" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-SOIL-SPRING"))?;
                let name = f
                    .get(1)
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| err("*APUS-SOIL-SPRING name"))?;
                let m = fnum(&f, 2).ok_or_else(|| err("*APUS-SOIL-SPRING"))? * scales.force
                    / scales.length.powi(4);
                let b0_x = fnum(&f, 3).ok_or_else(|| err("*APUS-SOIL-SPRING"))? * scales.length;
                let b0_y = fnum(&f, 4).ok_or_else(|| err("*APUS-SOIL-SPRING"))? * scales.length;
                let b0_factor = fnum(&f, 5).ok_or_else(|| err("*APUS-SOIL-SPRING"))?;
                let ground_z = fnum(&f, 6).ok_or_else(|| err("*APUS-SOIL-SPRING"))? * scales.length;
                let kind = f
                    .get(7)
                    .and_then(|t| parse_spring_kind(t))
                    .ok_or_else(|| err("*APUS-SOIL-SPRING kind"))?;
                let mut members = Vec::new();
                for t in f.iter().skip(8) {
                    if t.trim().is_empty() {
                        continue;
                    }
                    let n: i64 = t
                        .trim()
                        .parse()
                        .map_err(|_| err("*APUS-SOIL-SPRING members"))?;
                    if n < 0 {
                        return Err(err("*APUS-SOIL-SPRING members"));
                    }
                    members.push(n as u32);
                }
                boundary.soil_springs.push(SoilSpringDef {
                    id: id as u32,
                    name,
                    members,
                    m,
                    b0_x,
                    b0_y,
                    b0_factor,
                    ground_z,
                    kind,
                });
            }
            "APUS-ELASTIC-LINK" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-ELASTIC-LINK"))?;
                let ni = inum(&f, 1)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-ELASTIC-LINK"))?;
                let nj = inum(&f, 2)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-ELASTIC-LINK"))?;
                let kind = f
                    .get(3)
                    .and_then(|t| parse_spring_kind(t))
                    .ok_or_else(|| err("*APUS-ELASTIC-LINK kind"))?;
                let mut k = [0.0; 6];
                for i in 0..6 {
                    let v = fnum(&f, 4 + i).ok_or_else(|| err("*APUS-ELASTIC-LINK"))?;
                    k[i] = v * if i < 3 {
                        scales.force / scales.length
                    } else {
                        scales.force * scales.length
                    };
                }
                let ref_vec = [
                    fnum(&f, 10).ok_or_else(|| err("*APUS-ELASTIC-LINK ref"))?,
                    fnum(&f, 11).ok_or_else(|| err("*APUS-ELASTIC-LINK ref"))?,
                    fnum(&f, 12).ok_or_else(|| err("*APUS-ELASTIC-LINK ref"))?,
                ];
                boundary.elastic_links.push(ElasticLink {
                    id: id as u32,
                    node_i: ni as u32,
                    node_j: nj as u32,
                    k,
                    ref_vec,
                    kind,
                });
            }
            "APUS-RIGID-LINK" => {
                let master = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-RIGID-LINK"))?;
                let dofs = f
                    .get(1)
                    .and_then(|t| parse_mask6(t))
                    .ok_or_else(|| err("*APUS-RIGID-LINK mask"))?;
                let mut slaves = Vec::new();
                for t in f.iter().skip(2) {
                    if t.trim().is_empty() {
                        continue;
                    }
                    let n: i64 = t
                        .trim()
                        .parse()
                        .map_err(|_| err("*APUS-RIGID-LINK slaves"))?;
                    if n < 0 {
                        return Err(err("*APUS-RIGID-LINK slaves"));
                    }
                    slaves.push(n as u32);
                }
                boundary.rigid_links.push(RigidLink {
                    master: master as u32,
                    slaves,
                    dofs,
                });
            }
            "APUS-GENERAL-LINK-PROPERTY" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-GENERAL-LINK-PROPERTY"))?;
                let name = f
                    .get(1)
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| err("*APUS-GENERAL-LINK-PROPERTY name"))?;
                let kind = f
                    .get(2)
                    .and_then(|t| parse_general_link_kind(t))
                    .ok_or_else(|| err("*APUS-GENERAL-LINK-PROPERTY kind"))?;
                let mut k = [0.0; 6];
                for i in 0..6 {
                    let v = fnum(&f, 3 + i).ok_or_else(|| err("*APUS-GENERAL-LINK-PROPERTY"))?;
                    k[i] = v * if i < 3 {
                        scales.force / scales.length
                    } else {
                        scales.force * scales.length
                    };
                }
                let dofs = f
                    .get(9)
                    .and_then(|t| parse_mask6(t))
                    .ok_or_else(|| err("*APUS-GENERAL-LINK-PROPERTY mask"))?;
                boundary.general_link_properties.push(GeneralLinkProperty {
                    id: id as u32,
                    name,
                    kind,
                    k,
                    dofs,
                });
            }
            "APUS-GENERAL-LINK" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-GENERAL-LINK"))?;
                let ni = inum(&f, 1)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-GENERAL-LINK"))?;
                let nj = inum(&f, 2)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-GENERAL-LINK"))?;
                let property_id = inum(&f, 3)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-GENERAL-LINK property"))?;
                let ref_vec = [
                    fnum(&f, 4).ok_or_else(|| err("*APUS-GENERAL-LINK ref"))?,
                    fnum(&f, 5).ok_or_else(|| err("*APUS-GENERAL-LINK ref"))?,
                    fnum(&f, 6).ok_or_else(|| err("*APUS-GENERAL-LINK ref"))?,
                ];
                boundary.general_links.push(GeneralLink {
                    id: id as u32,
                    node_i: ni as u32,
                    node_j: nj as u32,
                    property_id: property_id as u32,
                    ref_vec,
                });
            }
            "APUS-NODE-AXES" => {
                let node = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-NODE-AXES"))?;
                let angles_deg = [
                    fnum(&f, 1).ok_or_else(|| err("*APUS-NODE-AXES"))?,
                    fnum(&f, 2).ok_or_else(|| err("*APUS-NODE-AXES"))?,
                    fnum(&f, 3).ok_or_else(|| err("*APUS-NODE-AXES"))?,
                ];
                boundary.node_axes.push(NodeAxes {
                    node: node as u32,
                    angles_deg,
                });
            }
            "APUS-ONE-WAY-CONTROL" => {
                let enabled = match f.first().map(|t| t.trim()) {
                    Some("0") => false,
                    Some("1") => true,
                    _ => return Err(err("*APUS-ONE-WAY-CONTROL enabled")),
                };
                let max_iterations = inum(&f, 1)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-ONE-WAY-CONTROL"))?
                    as usize;
                boundary.one_way_control = OneWayControl {
                    enabled,
                    max_iterations,
                    tolerance: fnum(&f, 2).ok_or_else(|| err("*APUS-ONE-WAY-CONTROL"))?,
                    slack_factor: fnum(&f, 3).ok_or_else(|| err("*APUS-ONE-WAY-CONTROL"))?,
                    disp_band: fnum(&f, 4).ok_or_else(|| err("*APUS-ONE-WAY-CONTROL"))?
                        * scales.length,
                };
            }
            "APUS-BOUNDARY-NEXT" => {
                let get = |i: usize| inum(&f, i).filter(|n| *n >= 0).map(|n| n as u32);
                boundary.next_surface_spring_id =
                    get(0).ok_or_else(|| err("*APUS-BOUNDARY-NEXT"))?;
                boundary.next_soil_spring_id = get(1).ok_or_else(|| err("*APUS-BOUNDARY-NEXT"))?;
                boundary.next_general_link_property_id =
                    get(2).ok_or_else(|| err("*APUS-BOUNDARY-NEXT"))?;
                boundary.next_general_link_id = get(3).ok_or_else(|| err("*APUS-BOUNDARY-NEXT"))?;
                // X1b fifth counter; X1a files have only four.
                if let Some(v) = get(4) {
                    boundary.next_linear_constraint_id = v;
                }
            }
            "APUS-LINEAR-CONSTRAINT" => {
                let mut f = f.clone();
                while f.last().map(|t| t.trim().is_empty()).unwrap_or(false) {
                    f.pop();
                }
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-LINEAR-CONSTRAINT"))?;
                let slave_node = inum(&f, 1)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-LINEAR-CONSTRAINT"))?;
                let slave_dof = f
                    .get(2)
                    .and_then(|t| parse_dof(t))
                    .ok_or_else(|| err("*APUS-LINEAR-CONSTRAINT slave dof"))?;
                if f.len() < 6 || (f.len() - 3) % 3 != 0 {
                    return Err(err("*APUS-LINEAR-CONSTRAINT terms"));
                }
                // Coefficient dimension: u_slave = sum coeff*u_term;
                // a translational DOF carries the length unit, a
                // rotational DOF is dimensionless (rad).
                let dim = |dof: usize| if dof < 3 { scales.length } else { 1.0 };
                let mut terms = Vec::new();
                let mut i = 3;
                while i < f.len() {
                    let node = inum(&f, i)
                        .filter(|n| *n >= 0)
                        .ok_or_else(|| err("*APUS-LINEAR-CONSTRAINT term node"))?;
                    let dof = f
                        .get(i + 1)
                        .and_then(|t| parse_dof(t))
                        .ok_or_else(|| err("*APUS-LINEAR-CONSTRAINT term dof"))?;
                    let coeff = fnum(&f, i + 2)
                        .ok_or_else(|| err("*APUS-LINEAR-CONSTRAINT coeff"))?
                        * dim(slave_dof)
                        / dim(dof);
                    terms.push(LinearConstraintTerm {
                        node: node as u32,
                        dof,
                        coeff,
                    });
                    i += 3;
                }
                boundary.linear_constraints.push(LinearConstraint {
                    id: id as u32,
                    slave_node: slave_node as u32,
                    slave_dof,
                    terms,
                    ..Default::default()
                });
            }
            "APUS-CONSTRAINT-LABEL" => {
                let id = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-CONSTRAINT-LABEL"))?;
                let dir = [
                    fnum(&f, 1).ok_or_else(|| err("*APUS-CONSTRAINT-LABEL dx"))?,
                    fnum(&f, 2).ok_or_else(|| err("*APUS-CONSTRAINT-LABEL dy"))?,
                    fnum(&f, 3).ok_or_else(|| err("*APUS-CONSTRAINT-LABEL dz"))?,
                ];
                let label = f.get(4..).map(|rest| rest.join(", ")).unwrap_or_default();
                let Some(c) = boundary
                    .linear_constraints
                    .iter_mut()
                    .find(|c| c.id == id as u32)
                else {
                    return Err(err("*APUS-CONSTRAINT-LABEL unknown constraint id"));
                };
                c.label = label.trim().to_string();
                c.label_dir = dir;
            }
            "APUS-PLATE-RELEASE" => {
                let plate = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-PLATE-RELEASE"))?;
                let mask = f.get(1).map(|t| t.trim().to_string()).unwrap_or_default();
                if mask.len() != 4 || !mask.chars().all(|c| c == '0' || c == '1') {
                    return Err(err("*APUS-PLATE-RELEASE mask"));
                }
                let mut edge_releases = [false; 4];
                for (i, c) in mask.chars().enumerate() {
                    edge_releases[i] = c == '1';
                }
                let kind = match f.get(2).map(|t| t.trim().to_ascii_uppercase()).as_deref() {
                    Some("THIN") => PlateKind::Thin,
                    Some("THICK") => PlateKind::Thick,
                    _ => return Err(err("*APUS-PLATE-RELEASE kind")),
                };
                ref_checks.push(RefCheck {
                    section: "APUS-PLATE-RELEASE",
                    kind: RefKind::PlateElem,
                    id: plate as u32,
                    line: line_no,
                });
                if plate_ext
                    .insert(plate as u32, (edge_releases, kind))
                    .is_some()
                {
                    dup_plate_ext_records += 1;
                }
            }
            "APUS-SUPPORT-VALUE" => {
                let node = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-SUPPORT-VALUE"))?;
                let mask = f
                    .get(1)
                    .and_then(|t| parse_mask6(t))
                    .ok_or_else(|| err("*APUS-SUPPORT-VALUE mask"))?;
                if !mask.iter().any(|m| *m) {
                    return Err(err("*APUS-SUPPORT-VALUE mask"));
                }
                let mut vals = [0.0; 6];
                for (i, v) in vals.iter_mut().enumerate() {
                    *v = fnum(&f, 2 + i).ok_or_else(|| err("*APUS-SUPPORT-VALUE"))?
                        * if i < 3 { scales.length } else { 1.0 };
                }
                ref_checks.push(RefCheck {
                    section: "APUS-SUPPORT-VALUE",
                    kind: RefKind::Node,
                    id: node as u32,
                    line: line_no,
                });
                support_values.push((node as u32, mask, vals));
            }
            "APUS-END-OFFSET" => {
                let member = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-END-OFFSET"))?;
                let coord = match f.get(1).map(|t| t.trim().to_ascii_uppercase()).as_deref() {
                    Some("ELEMENT") => OffsetCoord::Element,
                    Some("GLOBAL") => OffsetCoord::Global,
                    _ => return Err(err("*APUS-END-OFFSET coord")),
                };
                let mut ij = [0.0; 6];
                for (i, v) in ij.iter_mut().enumerate() {
                    *v = fnum(&f, 2 + i).ok_or_else(|| err("*APUS-END-OFFSET"))? * scales.length;
                }
                boundary.end_offsets.push(EndOffset {
                    member: member as u32,
                    coord,
                    i: [ij[0], ij[1], ij[2]],
                    j: [ij[3], ij[4], ij[5]],
                });
            }
            "APUS-SEISMIC-DEVICE" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-SEISMIC-DEVICE"))?;
                let ni = inum(&f, 1)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-SEISMIC-DEVICE"))?;
                let nj = inum(&f, 2)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-SEISMIC-DEVICE"))?;
                let kind = inum(&f, 3)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-SEISMIC-DEVICE kind"))?;
                let mut raw = [0.0; 14];
                for (i, v) in raw.iter_mut().enumerate() {
                    *v = fnum(&f, 4 + i).ok_or_else(|| err("*APUS-SEISMIC-DEVICE"))?;
                }
                let (force, len) = (scales.force, scales.length);
                boundary.seismic_devices.push(SeismicDevice {
                    id: id as u32,
                    node_i: ni as u32,
                    node_j: nj as u32,
                    kind: kind as usize,
                    k1: raw[0] * force / len,
                    k2: raw[1] * force / len,
                    qd: raw[2] * force,
                    dy: raw[3] * len,
                    radius: raw[4] * len,
                    mu: raw[5],
                    weight: raw[6] * force,
                    // C in force/(length/s)^alpha.
                    c_damp: raw[7] * force / len.powf(raw[8]),
                    alpha_exp: raw[8],
                    f_max: raw[9] * force,
                    k_vertical: raw[10] * force / len,
                    // rot_factor: kr = kh * rot_factor, so it
                    // carries length^2.
                    rot_factor: raw[11] * len * len,
                    design_disp: raw[12] * len,
                    design_vel: raw[13] * len,
                    // 0.20b optional trailing field (old files: 0).
                    unload_alpha: fnum(&f, 18).unwrap_or(0.0),
                });
            }
            "APUS-TIME-FUNCTION" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-TIME-FUNCTION"))?;
                let name = f
                    .get(1)
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| err("*APUS-TIME-FUNCTION name"))?;
                let unit = f
                    .get(2)
                    .and_then(|t| TimeFunctionUnit::from_token(t))
                    .ok_or_else(|| err("*APUS-TIME-FUNCTION unit"))?;
                let outside = f
                    .get(3)
                    .and_then(|t| OutsideInterval::from_token(t))
                    .ok_or_else(|| err("*APUS-TIME-FUNCTION outside"))?;
                let source = f
                    .get(4)
                    .map(|t| t.trim().to_string())
                    .filter(|t| t != "-")
                    .unwrap_or_default();
                dynamic.functions.push(TimeFunction {
                    id: id as u32,
                    name,
                    unit,
                    outside,
                    points: Vec::new(),
                    source,
                });
            }
            "APUS-TIME-FUNCTION-POINT" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-TIME-FUNCTION-POINT"))?;
                let t = fnum(&f, 1).ok_or_else(|| err("*APUS-TIME-FUNCTION-POINT"))?;
                let v = fnum(&f, 2).ok_or_else(|| err("*APUS-TIME-FUNCTION-POINT"))?;
                let func = dynamic
                    .functions
                    .iter_mut()
                    .find(|x| x.id == id as u32)
                    .ok_or_else(|| err("*APUS-TIME-FUNCTION-POINT function"))?;
                func.points.push([t, v]);
            }
            "APUS-DYNAMIC-NODAL-LOAD" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-DYNAMIC-NODAL-LOAD"))?;
                let node = inum(&f, 1)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-DYNAMIC-NODAL-LOAD"))?;
                let function = inum(&f, 2)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-DYNAMIC-NODAL-LOAD function"))?;
                let factor = fnum(&f, 3).ok_or_else(|| err("*APUS-DYNAMIC-NODAL-LOAD"))?;
                let mut components = [0.0; 6];
                for i in 0..6 {
                    let v = fnum(&f, 4 + i).ok_or_else(|| err("*APUS-DYNAMIC-NODAL-LOAD"))?;
                    components[i] = v * if i < 3 {
                        scales.force
                    } else {
                        scales.force * scales.length
                    };
                }
                let enabled = match f.get(10).map(|t| t.trim()) {
                    Some("0") => false,
                    Some("1") | None => true,
                    _ => return Err(err("*APUS-DYNAMIC-NODAL-LOAD enabled")),
                };
                // TH2b arrival/phase optional (older files end
                // at enabled; missing = 0).
                let arrival = match fnum(&f, 11) {
                    Some(v) => v,
                    None if f.get(11).is_none() => 0.0,
                    None => return Err(err("*APUS-DYNAMIC-NODAL-LOAD arrival")),
                };
                let phase_deg = match fnum(&f, 12) {
                    Some(v) => v,
                    None if f.get(12).is_none() => 0.0,
                    None => return Err(err("*APUS-DYNAMIC-NODAL-LOAD phase")),
                };
                dynamic.loads.push(DynamicNodalLoad {
                    id: id as u32,
                    node: node as u32,
                    function: function as u32,
                    factor,
                    components,
                    enabled,
                    arrival,
                    phase_deg,
                });
            }
            "APUS-TIME-VARYING-STATIC" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-TIME-VARYING-STATIC"))?;
                let case_name = f
                    .get(1)
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| err("*APUS-TIME-VARYING-STATIC case"))?;
                let function = inum(&f, 2)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-TIME-VARYING-STATIC function"))?;
                let factor = fnum(&f, 3).ok_or_else(|| err("*APUS-TIME-VARYING-STATIC"))?;
                let enabled = match f.get(4).map(|t| t.trim()) {
                    Some("0") => false,
                    Some("1") | None => true,
                    _ => return Err(err("*APUS-TIME-VARYING-STATIC enabled")),
                };
                let arrival = match fnum(&f, 5) {
                    Some(v) => v,
                    None if f.get(5).is_none() => 0.0,
                    None => return Err(err("*APUS-TIME-VARYING-STATIC arrival")),
                };
                pending_time_varying.push((
                    id as u32,
                    case_name,
                    function as u32,
                    factor,
                    enabled,
                    arrival,
                ));
            }
            "APUS-RESULT-FUNCTION" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-RESULT-FUNCTION"))?;
                let name = f
                    .get(1)
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| err("*APUS-RESULT-FUNCTION name"))?;
                let channel = f
                    .get(2)
                    .and_then(|t| ResultChannel::from_token(t))
                    .ok_or_else(|| err("*APUS-RESULT-FUNCTION channel"))?;
                let node = inum(&f, 3)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-RESULT-FUNCTION node"))?;
                let dir = inum(&f, 4)
                    .filter(|n| (0..=5).contains(n))
                    .ok_or_else(|| err("*APUS-RESULT-FUNCTION dir"))?;
                // TH2a member/end fields are optional (TH1b files
                // have five fields; missing = 0).
                let member = match inum(&f, 5) {
                    Some(n) if n >= 0 => n as u32,
                    Some(_) => return Err(err("*APUS-RESULT-FUNCTION member")),
                    None => 0,
                };
                let end = match inum(&f, 6) {
                    Some(n) if (0..=1).contains(&n) => n as u8,
                    Some(_) => return Err(err("*APUS-RESULT-FUNCTION end")),
                    None => 0,
                };
                dynamic.result_functions.push(ResultFunction {
                    id: id as u32,
                    name,
                    channel,
                    // File node numbers are kept as-is (export
                    // wrote id + 1, matching the imported nodes);
                    // 0 marks base shear / member / link channels.
                    // Member likewise keeps the file element number.
                    node: node as u32,
                    dir: dir as u8,
                    member,
                    end,
                });
            }
            "APUS-CONCURRENT-RESULT-GROUP" => {
                let id = inum(&f, 0)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-CONCURRENT-RESULT-GROUP"))?;
                let name = f
                    .get(1)
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| err("*APUS-CONCURRENT-RESULT-GROUP name"))?;
                let governing = inum(&f, 2)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| err("*APUS-CONCURRENT-RESULT-GROUP governing"))?;
                let mut members = Vec::new();
                for i in 3..f.len() {
                    let m = inum(&f, i)
                        .filter(|n| *n > 0)
                        .ok_or_else(|| err("*APUS-CONCURRENT-RESULT-GROUP member"))?;
                    members.push(m as u32);
                }
                if members.is_empty() {
                    return Err(err("*APUS-CONCURRENT-RESULT-GROUP members"));
                }
                dynamic.concurrent_groups.push(ConcurrentResultGroup {
                    id: id as u32,
                    name,
                    governing: governing as u32,
                    members,
                });
            }
            "APUS-INITIAL-FORCE-GEOM" => {
                let member = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-INITIAL-FORCE-GEOM"))?;
                let n = fnum(&f, 1).ok_or_else(|| err("*APUS-INITIAL-FORCE-GEOM"))? * scales.force;
                initial_forces
                    .geometric
                    .push(crate::initial_forces::GeometricInitialForce {
                        member: member as u32,
                        n,
                    });
            }
            "APUS-INITIAL-FORCE-ELEMENT" => {
                let member = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-INITIAL-FORCE-ELEMENT"))?;
                let mut fv = [0.0; 12];
                for (i, v) in fv.iter_mut().enumerate() {
                    // Force components scale with force, moment
                    // components with force x length.
                    let scale = if i % 6 < 3 {
                        scales.force
                    } else {
                        scales.force * scales.length
                    };
                    *v = fnum(&f, 1 + i).ok_or_else(|| err("*APUS-INITIAL-FORCE-ELEMENT"))? * scale;
                }
                let stage = match f.get(13).map(|t| t.trim()) {
                    None | Some("") | Some("-") => None,
                    Some(name) => Some(name.to_string()),
                };
                initial_forces
                    .element
                    .push(crate::initial_forces::ElementInitialForce {
                        member: member as u32,
                        f: fv,
                        stage,
                    });
            }
            "APUS-INITIAL-FORCE-CONTROL" => {
                use crate::initial_forces::{
                    BucklingParticipation, InitialForceMode, PDeltaCoupling,
                };
                let kw = |i: usize| {
                    f.get(i)
                        .map(|t| t.trim().to_ascii_uppercase())
                        .unwrap_or_default()
                };
                initial_forces.mode = match kw(0).as_str() {
                    "GEOMETRIC" => InitialForceMode::GeometricOnly,
                    "EQUILIBRIUM" => InitialForceMode::Equilibrium,
                    _ => return Err(err("*APUS-INITIAL-FORCE-CONTROL mode")),
                };
                initial_forces.global_factor =
                    fnum(&f, 1).ok_or_else(|| err("*APUS-INITIAL-FORCE-CONTROL"))?;
                initial_forces.p_delta_coupling = match kw(2).as_str() {
                    "ADD" => PDeltaCoupling::Add,
                    "FIXED" => PDeltaCoupling::Fixed,
                    "IGNORE" => PDeltaCoupling::Ignore,
                    _ => return Err(err("*APUS-INITIAL-FORCE-CONTROL p_delta_coupling")),
                };
                initial_forces.p_delta_factor =
                    fnum(&f, 3).ok_or_else(|| err("*APUS-INITIAL-FORCE-CONTROL"))?;
                initial_forces.buckling = match kw(4).as_str() {
                    "CONSTANT" => BucklingParticipation::Constant,
                    "VARIABLE" => BucklingParticipation::Variable,
                    "IGNORE" => BucklingParticipation::Ignore,
                    _ => return Err(err("*APUS-INITIAL-FORCE-CONTROL buckling")),
                };
                initial_forces.buckling_factor =
                    fnum(&f, 5).ok_or_else(|| err("*APUS-INITIAL-FORCE-CONTROL"))?;
                initial_forces.modal_stress_stiffening = match kw(6).as_str() {
                    "0" => false,
                    "1" => true,
                    _ => return Err(err("*APUS-INITIAL-FORCE-CONTROL modal_stiffening")),
                };
                initial_forces.modal_factor =
                    fnum(&f, 7).ok_or_else(|| err("*APUS-INITIAL-FORCE-CONTROL"))?;
                // IFb fields optional (IFa files have eight).
                if let Some(v) = fnum(&f, 8) {
                    initial_forces.balance_force_tol = v;
                }
                if let Some(v) = fnum(&f, 9) {
                    initial_forces.balance_moment_tol = v;
                }
                match kw(10).as_str() {
                    "" => {}
                    "0" => initial_forces.equilibrium_modal_stiffening = false,
                    "1" => initial_forces.equilibrium_modal_stiffening = true,
                    _ => {
                        return Err(err(
                            "*APUS-INITIAL-FORCE-CONTROL equilibrium_modal_stiffening",
                        ));
                    }
                }
            }
            "APUS-LOAD-CONTRIBUTION" => {
                let name = f
                    .first()
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| err("*APUS-LOAD-CONTRIBUTION"))?;
                let factor = fnum(&f, 1).ok_or_else(|| err("*APUS-LOAD-CONTRIBUTION"))?;
                pending_load_contribution.push((name, factor));
            }
            "APUS-DYNAMIC-NEXT" => {
                dynamic.next_function_id = inum(&f, 0)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-DYNAMIC-NEXT"))?
                    as u32;
                dynamic.next_load_id = inum(&f, 1)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| err("*APUS-DYNAMIC-NEXT"))?
                    as u32;
                // TH1b fields are optional (TH1a files have two).
                for (i, slot) in [
                    &mut dynamic.next_time_varying_id,
                    &mut dynamic.next_result_function_id,
                    &mut dynamic.next_concurrent_group_id,
                ]
                .into_iter()
                .enumerate()
                {
                    if let Some(v) = inum(&f, 2 + i) {
                        if v < 0 {
                            return Err(err("*APUS-DYNAMIC-NEXT"));
                        }
                        *slot = v as u32;
                    }
                }
            }
            _ => {} // unknown section: skipped, warned once below
        }
    }
    if let Some((elem, flag_i, vals_i, bvalue)) = pending_release.take() {
        report.warnings.push(format!(
            "*FRAME-RLS for element {elem} missing its FLAG_J line, J end read as unreleased"
        ));
        releases.insert(
            elem,
            release_fixity(
                &flag_i,
                vals_i,
                "000000",
                [0.0; 7],
                bvalue,
                &scales,
                &mut report,
                &mut warned,
            ),
        );
    }
    for kw in unknown_sections {
        report.warnings.push(format!(
            "section *{kw} not in the supported subset, skipped"
        ));
        let i = coverage_touch(&mut report.coverage, &kw);
        report.coverage[i].status = CoverageStatus::SkippedUnsupported;
        report.coverage[i].note = "unknown section".into();
    }
    // Classify known-but-not-applied sections in the coverage table.
    for c in &mut report.coverage {
        if c.status != CoverageStatus::Imported {
            continue;
        }
        if let Some(note) = metadata_note(&c.section) {
            c.status = CoverageStatus::SkippedMetadata;
            c.note = note.into();
        } else if let Some(note) = partial_note(&c.section) {
            c.status = CoverageStatus::Partial;
            c.note = note.into();
        }
    }
    if nodes.is_empty() {
        return Err("no *NODE records found".into());
    }
    if cases.is_empty() {
        ensure_case("DL", &mut cases, &mut case_by_name);
    }

    // ── X4b reference validation (whole-file, order-free).
    // Duplicate element ids — including a member and a plate
    // sharing one number — are ambiguous (find-first would pick
    // silently), so they are hard errors naming both records.
    {
        let mut elem_seen: HashMap<u32, (usize, &str)> = HashMap::new();
        for e in &elems {
            if let Some((line, kind)) = elem_seen.insert(e.id, (e.line, e.kind.as_str())) {
                return Err(format!(
                    "line {}: duplicate element id {} ({} element at line {line}, {} element here); element ids must be unique across members and plates",
                    e.line, e.id, kind, e.kind
                ));
            }
        }
    }
    // Dangling core references: a constraint / support value /
    // nodal load on a nonexistent node, a beam load / end release
    // on a nonexistent member element, or a pressure / plate
    // release on a nonexistent plate element would enter the
    // model pointing nowhere (or be dropped) — refuse by name
    // with line numbers instead.
    {
        let node_ids: std::collections::HashSet<u32> = nodes.iter().map(|n| n.id.0).collect();
        let member_elem_ids: std::collections::HashSet<u32> = elems
            .iter()
            .filter(|e| matches!(e.kind.as_str(), "BEAM" | "TRUSS" | "TENSTR" | "COMPTR"))
            .map(|e| e.id)
            .collect();
        let plate_elem_ids: std::collections::HashSet<u32> = elems
            .iter()
            .filter(|e| matches!(e.kind.as_str(), "PLATE" | "WALL"))
            .map(|e| e.id)
            .collect();
        let mut dangling: Vec<String> = Vec::new();
        for r in &ref_checks {
            let (ok, what) = match r.kind {
                RefKind::Node => (node_ids.contains(&r.id), "node"),
                RefKind::MemberElem => (member_elem_ids.contains(&r.id), "member element"),
                RefKind::PlateElem => (plate_elem_ids.contains(&r.id), "plate element"),
            };
            if !ok {
                dangling.push(format!(
                    "line {}: *{} references nonexistent {what} {}",
                    r.line, r.section, r.id
                ));
            }
        }
        if !dangling.is_empty() {
            let shown: Vec<&str> = dangling.iter().take(8).map(String::as_str).collect();
            return Err(format!(
                "{} dangling reference(s): {}{}",
                dangling.len(),
                shown.join("; "),
                if dangling.len() > shown.len() {
                    "; ..."
                } else {
                    ""
                }
            ));
        }
    }
    // Load cases referenced by *USE-STLD / *LOADCOMB but never
    // declared in *STLDCASE are auto-created (shell-append files
    // rely on it), but named: one warning per case + coverage
    // partial on the referencing section.
    {
        let mut reported: std::collections::HashSet<(&str, String)> =
            std::collections::HashSet::new();
        for (section, name, line) in &case_refs {
            let key = name.to_ascii_uppercase();
            if declared_cases.contains(&key) || !reported.insert((section, key)) {
                continue;
            }
            report.warnings.push(format!(
                "line {line}: *{section} references load case '{name}' that is not declared in *STLDCASE; auto-created (partial)"
            ));
            coverage_partial(
                &mut report.coverage,
                section,
                &format!("undeclared load case '{name}' auto-created"),
            );
        }
    }
    if !dup_thickness_ids.is_empty() {
        let shown: Vec<String> = dup_thickness_ids
            .iter()
            .take(6)
            .map(|id| id.to_string())
            .collect();
        report.warnings.push(format!(
            "{} duplicate *THICKNESS record(s) (id {}); the later record wins (shell-append semantics)",
            dup_thickness_ids.len(),
            shown.join(", ")
        ));
    }
    if dup_release_records > 0 {
        report.warnings.push(format!(
            "{dup_release_records} duplicate *FRAME-RLS record(s); the later record wins (shell-append semantics)"
        ));
    }
    if dup_plate_ext_records > 0 {
        report.warnings.push(format!(
            "{dup_plate_ext_records} duplicate *APUS-PLATE-RELEASE record(s); the later record wins (shell-append semantics)"
        ));
    }

    // Later records win on duplicate ids (the MCT shell appends
    // commands to an exported model and re-imports) — kept, but
    // counted in warnings, never silent (X4b).
    let nodes_before = nodes.len();
    let mut seen = std::collections::HashSet::new();
    nodes.reverse();
    nodes.retain(|n| seen.insert(n.id.0));
    nodes.reverse();
    if nodes.len() < nodes_before {
        report.warnings.push(format!(
            "{} duplicate *NODE record(s); the later record wins (shell-append semantics)",
            nodes_before - nodes.len()
        ));
    }
    let supports_before = supports.len();
    let mut sup_seen = std::collections::HashSet::new();
    supports.reverse();
    supports.retain(|(id, _)| sup_seen.insert(id.0));
    supports.reverse();
    if supports.len() < supports_before {
        report.warnings.push(format!(
            "{} duplicate *CONSTRAINT record(s); the later record wins (shell-append semantics)",
            supports_before - supports.len()
        ));
    }
    // X1b prescribed support values: later records win per node;
    // masked DOFs take the value, unmasked keep the *CONSTRAINT
    // state (a value record alone also constrains its masked DOFs).
    {
        let values_before = support_values.len();
        let mut seen = std::collections::HashSet::new();
        support_values.reverse();
        support_values.retain(|(n, _, _)| seen.insert(*n));
        support_values.reverse();
        if support_values.len() < values_before {
            report.warnings.push(format!(
                "{} duplicate *APUS-SUPPORT-VALUE record(s); the later record wins (shell-append semantics)",
                values_before - support_values.len()
            ));
        }
        for (node, mask, vals) in &support_values {
            let entry = supports.iter_mut().find(|(id, _)| id.0 == *node);
            match entry {
                Some((_, spec)) => {
                    let mut dofs = spec.dofs();
                    for i in 0..6 {
                        if mask[i] {
                            dofs[i] = Some(vals[i]);
                        }
                    }
                    *spec = SupportSpec::custom(dofs);
                }
                None => {
                    let mut dofs = [None; 6];
                    for i in 0..6 {
                        if mask[i] {
                            dofs[i] = Some(vals[i]);
                        }
                    }
                    supports.push((NodeId(*node), SupportSpec::custom(dofs)));
                }
            }
        }
    }
    let nodal_before = nodal.len();
    let mut load_seen = std::collections::HashSet::new();
    nodal.reverse();
    nodal.retain(|(id, _, c)| load_seen.insert((id.0, c.0)));
    nodal.reverse();
    if nodal.len() < nodal_before {
        report.warnings.push(format!(
            "{} duplicate *CONLOAD record(s) for the same node and load case; the later record wins (shell-append semantics)",
            nodal_before - nodal.len()
        ));
    }

    // ── Resolve elements against materials / sections / nodes.
    let node_by_id: HashMap<u32, &EditNode> = nodes.iter().map(|n| (n.id.0, n)).collect();
    let mut members: Vec<EditMember> = Vec::new();
    let mut plates: Vec<EditPlate> = Vec::new();
    for e in &elems {
        match e.kind.as_str() {
            "BEAM" | "TRUSS" | "TENSTR" | "COMPTR" => {
                if e.nodes.len() < 2 {
                    return Err(format!("line {}: element {} needs 2 nodes", e.line, e.id));
                }
                let (ni, nj) = (e.nodes[0], e.nodes[1]);
                let (a, b) = match (node_by_id.get(&ni), node_by_id.get(&nj)) {
                    (Some(a), Some(b)) => (*a, *b),
                    _ => {
                        let missing = if node_by_id.contains_key(&ni) { nj } else { ni };
                        return Err(format!(
                            "line {}: element {} references nonexistent node {missing}",
                            e.line, e.id
                        ));
                    }
                };
                let mat = materials.iter().find(|m| m.id.0 == e.mat);
                let sec = sections.iter().find(|s| s.id.0 == e.pro);
                let (e_mod, g_mod, density) = match mat {
                    Some(m) => (m.e, m.g, m.density),
                    None => {
                        report.warnings.push(format!(
                            "element {}: material {} not defined, steel defaults used",
                            e.id, e.mat
                        ));
                        (206.0e9, 79.0e9, 7850.0)
                    }
                };
                let (area, iy, iz, j, asy, asz) = match sec {
                    Some(s) => (
                        s.values.area,
                        s.values.iy,
                        s.values.iz,
                        s.values.j,
                        s.values.asy,
                        s.values.asz,
                    ),
                    None => {
                        return Err(format!(
                            "line {}: element {} references undefined section {}",
                            e.line, e.id, e.pro
                        ));
                    }
                };
                let section = FrameSection3D::new(e_mod, g_mod, area, iy, iz, j)
                    .and_then(|s| s.with_shear_areas(asy, asz))
                    .map_err(|err| format!("line {}: element {}: {err:?}", e.line, e.id))?;
                let dir = [b.x - a.x, b.y - a.y, b.z - a.z];
                let ref_vec = civil_nx_ref_vec(dir, e.beta).unwrap_or([0.0, 0.0, 1.0]);
                let rel = if e.kind == "BEAM" {
                    releases
                        .get(&e.id)
                        .copied()
                        .unwrap_or([EndFixity::Rigid; 6])
                } else {
                    [EndFixity::Pin; 6]
                };
                members.push(EditMember {
                    id: MemberId(e.id),
                    node_i: NodeId(ni),
                    node_j: NodeId(nj),
                    ref_vec,
                    section,
                    density,
                    releases: rel,
                    material: mat.map(|m| m.id),
                    section_id: sec.map(|s| s.id),
                });
            }
            "PLATE" | "WALL" => {
                if e.nodes.len() < 3 {
                    return Err(format!("line {}: plate {} needs 3-4 nodes", e.line, e.id));
                }
                // X4b: plate nodes / material were not validated
                // (a dangling node entered the model, a dangling
                // material silently fell back to solver defaults).
                for n in &e.nodes {
                    if !node_by_id.contains_key(n) {
                        return Err(format!(
                            "line {}: plate {} references nonexistent node {n}",
                            e.line, e.id
                        ));
                    }
                }
                if e.mat != 0 && !materials.iter().any(|m| m.id.0 == e.mat) {
                    return Err(format!(
                        "line {}: plate {} references undefined material {}",
                        e.line, e.id, e.mat
                    ));
                }
                let thickness = thicknesses.get(&e.pro).copied().unwrap_or_else(|| {
                    report.warnings.push(format!(
                        "plate {}: thickness {} not defined, 0.2 m used",
                        e.id, e.pro
                    ));
                    0.2
                });
                let (edge_releases, kind) = plate_ext
                    .get(&e.id)
                    .copied()
                    .unwrap_or(([false; 4], PlateKind::Thin));
                plates.push(EditPlate {
                    id: e.id,
                    nodes: e.nodes.clone(),
                    thickness,
                    material: (e.mat != 0).then_some(e.mat),
                    kind,
                    edge_releases,
                });
            }
            other => {
                report.warnings.push(format!(
                    "line {}: element type '{other}' skipped (subset: BEAM/TRUSS/PLATE)",
                    e.line
                ));
                coverage_partial(
                    &mut report.coverage,
                    "ELEMENT",
                    "unsupported element type(s) skipped",
                );
            }
        }
    }

    report.nodes = nodes.len();
    report.members = members.len();
    report.plates = plates.len();
    report.materials = materials.len();
    report.sections = sections.len();
    report.load_cases = cases.len();
    report.combinations = combos.len();

    let next_node = nodes.iter().map(|n| n.id.0).max().unwrap_or(0) + 1;
    let next_member = members
        .iter()
        .map(|m| m.id.0)
        .chain(plates.iter().map(|p| p.id))
        .max()
        .unwrap_or(0)
        + 1;
    let active = cases.first().map(|c| c.id).unwrap_or(LoadCaseId(0));
    let mut model = EditModel::from_parts(
        nodes,
        members,
        supports,
        cases.clone(),
        combos,
        active,
        nodal,
        uniform,
        point,
        cases.len() as u32,
        report.combinations as u32,
        next_node,
        next_member,
    );
    model.set_property_parts(materials, sections, Vec::new());
    let next_plate = plates.iter().map(|p| p.id).max().unwrap_or(0) + 1;
    model.set_plates_parts(PlateData {
        plates,
        pressures,
        next_id: next_plate,
    });
    // X1a boundary extension data: later records win on duplicate
    // keys (MCT shell append semantics, as for nodes/supports), then
    // the whole block is validated — references, overlap, duplicate
    // ids/names are hard errors, never silently dropped items.
    fn dedup<T>(v: &mut Vec<T>, key: impl Fn(&T) -> u32) {
        let mut seen = std::collections::HashSet::new();
        v.reverse();
        v.retain(|x| seen.insert(key(x)));
        v.reverse();
    }
    dedup(&mut boundary.point_springs, |s| s.node);
    dedup(&mut boundary.general_springs, |s| s.node);
    dedup(&mut boundary.node_axes, |a| a.node);
    dedup(&mut boundary.rigid_links, |r| r.master);
    dedup(&mut boundary.elastic_links, |l| l.id);
    dedup(&mut boundary.surface_springs, |d| d.id);
    dedup(&mut boundary.soil_springs, |d| d.id);
    dedup(&mut boundary.general_link_properties, |p| p.id);
    dedup(&mut boundary.general_links, |l| l.id);
    dedup(&mut boundary.linear_constraints, |c| c.id);
    dedup(&mut boundary.end_offsets, |o| o.member);
    dedup(&mut boundary.seismic_devices, |d| d.id);
    if !boundary.is_empty() {
        let node_ids: Vec<u32> = model.nodes().iter().map(|n| n.id.0).collect();
        let member_ids: Vec<u32> = model.members().iter().map(|m| m.id.0).collect();
        let plate_ids: Vec<u32> = model.plates().plates.iter().map(|p| p.id).collect();
        boundary
            .validate(&node_ids, &member_ids, &plate_ids)
            .map_err(|e| format!("boundary extension data: {e}"))?;
        model.set_boundary_parts(boundary);
    }
    // TH1a/TH1b dynamic extension data: validated as a whole
    // (function points, node/case/function references, unit
    // misuse) — hard error, never silently dropped items.
    // Time varying static loads resolve their case by name; an
    // unknown case name is an error, not a silently created case.
    for (id, case_name, function, factor, enabled, arrival) in pending_time_varying {
        let case = cases
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(&case_name))
            .map(|c| c.id.0)
            .ok_or_else(|| {
                format!(
                    "dynamic extension data: *APUS-TIME-VARYING-STATIC #{id} references unknown load case '{case_name}'"
                )
            })?;
        dynamic.time_varying.push(TimeVaryingStaticLoad {
            id,
            case,
            function,
            factor,
            enabled,
            arrival,
        });
    }
    if !dynamic.is_default()
        || dynamic.next_function_id > 1
        || dynamic.next_load_id > 1
        || dynamic.next_time_varying_id > 1
        || dynamic.next_result_function_id > 1
        || dynamic.next_concurrent_group_id > 1
    {
        dedup(&mut dynamic.functions, |f| f.id);
        dedup(&mut dynamic.loads, |l| l.id);
        dedup(&mut dynamic.time_varying, |l| l.id);
        dedup(&mut dynamic.result_functions, |f| f.id);
        dedup(&mut dynamic.concurrent_groups, |g| g.id);
        let node_ids: Vec<u32> = model.nodes().iter().map(|n| n.id.0).collect();
        let case_ids: Vec<u32> = cases.iter().map(|c| c.id.0).collect();
        let member_ids: Vec<u32> = model.members().iter().map(|m| m.id.0).collect();
        let gl_ids: Vec<u32> = model
            .boundary()
            .general_links
            .iter()
            .map(|l| l.id)
            .collect();
        dynamic
            .validate(&node_ids, &case_ids, &member_ids, &gl_ids)
            .map_err(|e| format!("dynamic extension data: {e}"))?;
        let mut loads = model.loads().clone();
        loads.dynamic = dynamic;
        model.set_loads_parts(loads);
    }
    // IF initial-force extension data: validated as a whole
    // (duplicates, both-tables, member existence) — hard error,
    // never silently dropped; mode + frozen table preserved.
    if !initial_forces.is_default() || !pending_load_contribution.is_empty() {
        let mut loads = model.loads().clone();
        loads.initial_forces = initial_forces;
        for (name, factor) in pending_load_contribution {
            let case = model
                .load_cases()
                .iter()
                .find(|c| c.name == name)
                .map(|c| c.id.0)
                .ok_or_else(|| {
                    format!("load-contribution extension data: load case '{name}' does not exist")
                })?;
            loads
                .load_contribution
                .entries
                .push(crate::initial_forces::LoadContributionEntry { case, factor });
        }
        loads
            .load_contribution
            .validate()
            .map_err(|e| format!("load-contribution extension data: {e}"))?;
        model.set_loads_parts(loads);
        // Full validation (balance / released ends / stage names
        // / cable rule) — hard error, never silently dropped;
        // mode + frozen table preserved without activation.
        let if_warnings = model
            .validate_initial_forces_opts(false, true)
            .map_err(|e| format!("initial-force extension data: {e}"))?;
        report.warnings.extend(if_warnings);
    }
    Ok((model, report))
}

/// Import MGT/MCT from raw bytes, auto-decoding GBK / UTF-8 / UTF-16
/// (see [`decode_text_bytes`]).  Non-UTF-8 input is noted in warnings.
pub fn import_mgt_bytes(bytes: &[u8]) -> Result<(EditModel, ImportReport), String> {
    let (text, encoding) = decode_text_bytes(bytes);
    let (model, mut report) = import_mgt(&text)?;
    if encoding != "UTF-8" {
        report.warnings.push(format!("input decoded as {encoding}"));
    }
    Ok((model, report))
}

// ── Civil NX JSON (DBG) import ─────────────────────────────────────────
//
// Calibrated against the same Civil NX 9.6.5 sample: root `{"DBG":
// {KEY: {id: record, ...}, ...}}` with 211 keys, most empty.  The
// core tables are converted to equivalent real-dialect MCT text and
// fed through `import_mgt`, so unit scaling, DB section resolution
// and warnings are shared; the coverage table is then rebuilt per
// JSON key (every key present is classified imported / partial /
// skipped-metadata / skipped-unsupported).

/// JSON keys read into the model.
const JSON_IMPORTED: &[&str] = &[
    "UNIT", "NODE", "ELEM", "MATL", "SECT", "THIK", "CONS", "FRLS", "STLD", "BODF", "CNLD", "BMLD",
    "PRES", "LCOM-GEN",
];
/// JSON keys understood but not applied (grouping / design / mass).
const JSON_PARTIAL: &[(&str, &str)] = &[
    ("GRUP", "group definitions not imported"),
    ("BNGR", "boundary groups not imported"),
    ("LDGR", "load groups not imported"),
    ("LTOM", "load-to-mass conversion not applied"),
    ("PNLD", "plane loads not applied"),
    ("MEMB", "member grouping for design checks"),
    ("DOEL", "domain / display grouping"),
    ("MADO", "domain / display grouping"),
    ("MATD", "design material overrides not applied"),
    ("ACTL", "analysis control settings"),
];

/// First numeric value among `keys`, `None` when every key is
/// missing or non-numeric.  (X4b: the old `json_f64` silently
/// read missing / non-numeric fields as 0 — a missing node
/// coordinate became 0, a missing combination FACTOR became 0
/// instead of 1, a missing POISN became 0.)
fn json_num(v: &serde_json::Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| v.get(k).and_then(|x| x.as_f64()))
        .filter(|x| x.is_finite())
}

/// Required numeric field: missing / non-numeric is a hard error
/// naming the JSON key, record and field.
fn json_req(v: &serde_json::Value, keys: &[&str], ctx: &str) -> Result<f64, String> {
    json_num(v, keys).ok_or_else(|| {
        format!(
            "JSON {ctx}: missing or non-numeric required field {}",
            keys.join("/")
        )
    })
}

/// Counted transcription-layer partial notes `(JSON key, note,
/// count)`: approximations / dropped sub-fields found while
/// converting JSON to MGT text.  They become coverage-partial
/// entries plus one counted warning each — never silent (X4b).
type JsonNotes = Vec<(String, String, usize)>;

fn json_note(notes: &mut JsonNotes, key: &str, note: &str) {
    if let Some((_, _, n)) = notes.iter_mut().find(|(k, t, _)| k == key && t == note) {
        *n += 1;
    } else {
        notes.push((key.to_string(), note.to_string(), 1));
    }
}

/// Defaultable numeric field: missing / non-numeric takes
/// `default` and records a counted partial note.
fn json_opt(
    v: &serde_json::Value,
    keys: &[&str],
    default: f64,
    notes: &mut JsonNotes,
    key: &str,
    note: &str,
) -> f64 {
    match json_num(v, keys) {
        Some(x) => x,
        None => {
            json_note(notes, key, note);
            default
        }
    }
}

fn json_str<'a>(v: &'a serde_json::Value, keys: &[&str]) -> &'a str {
    for k in keys {
        if let Some(x) = v.get(k).and_then(|x| x.as_str()) {
            return x;
        }
    }
    ""
}

/// Entries of a `{id: record}` table sorted by numeric id.
fn json_table<'a>(
    dbg: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Vec<(String, &'a serde_json::Value)> {
    let mut rows: Vec<(String, &serde_json::Value)> = match dbg.get(key) {
        Some(serde_json::Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v)).collect(),
        _ => Vec::new(),
    };
    rows.sort_by(|a, b| {
        let ka = a.0.parse::<i64>().unwrap_or(i64::MAX);
        let kb = b.0.parse::<i64>().unwrap_or(i64::MAX);
        ka.cmp(&kb).then_with(|| a.0.cmp(&b.0))
    });
    rows
}

/// Import a Civil NX JSON export (`DBG` wrapper, or the inner object
/// directly).  See the module doc for calibration and partials.
pub fn import_civil_json(text: &str) -> Result<(EditModel, ImportReport), String> {
    let root: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("invalid JSON: {e}"))?;
    let dbg = match root.get("DBG") {
        Some(serde_json::Value::Object(map)) => map.clone(),
        _ => match &root {
            serde_json::Value::Object(map) if map.contains_key("NODE") => map.clone(),
            _ => return Err("no DBG object (or NODE table) in JSON".into()),
        },
    };
    let mut out = String::new();
    let mut notes: JsonNotes = Vec::new();
    // UNIT (tokens go through clean_name: a JSON string must not
    // inject extra MGT records into the synthesised text, X4b)
    let unit = json_table(&dbg, "UNIT")
        .first()
        .map(|(_, v)| (*v).clone())
        .unwrap_or(serde_json::Value::Null);
    let force = {
        let f = json_str(&unit, &["FORCE"]);
        if f.is_empty() {
            json_note(&mut notes, "UNIT", "FORCE missing, read as N");
            "N".to_string()
        } else {
            clean_name(f, "N")
        }
    };
    let dist = {
        let d = json_str(&unit, &["DIST"]);
        if d.is_empty() {
            json_note(&mut notes, "UNIT", "DIST missing, read as M");
            "M".to_string()
        } else {
            clean_name(d, "M")
        }
    };
    out.push_str(&format!("*UNIT\n   {force}, {dist}, KJ, C\n"));
    // NODE (coordinates are required: missing/non-numeric is an
    // error, not a silent 0)
    out.push_str("*NODE\n");
    for (id, v) in json_table(&dbg, "NODE") {
        let ctx = format!("NODE record {id}");
        out.push_str(&format!(
            "   {id}, {}, {}, {}\n",
            num(json_req(v, &["X"], &ctx)?),
            num(json_req(v, &["Y"], &ctx)?),
            num(json_req(v, &["Z"], &ctx)?)
        ));
    }
    // MATL (emit the real DATA1 record shape)
    out.push_str("*MATERIAL\n");
    for (id, v) in json_table(&dbg, "MATL") {
        let ty = {
            let t = json_str(v, &["TYPE"]);
            if t.is_empty() {
                "USER".to_string()
            } else {
                clean_name(t, "USER")
            }
        };
        let name = clean_name(json_str(v, &["NAME"]), "MAT");
        let param = v
            .get("PARAM")
            .and_then(|p| p.as_array())
            .and_then(|a| a.first())
            .filter(|p| p.is_object())
            .cloned()
            .ok_or_else(|| format!("JSON MATL record {id}: missing PARAM array"))?;
        // P_TYPE 2 = isotropic values, 1 = DB grade.  Anything
        // else (or missing) used to be silently read as 1.
        let p_type = json_num(&param, &["P_TYPE"]).map(|x| x as i64);
        if !matches!(p_type, Some(1 | 2)) {
            json_note(
                &mut notes,
                "MATL",
                "P_TYPE missing or not 1/2, read as 1 (DB grade)",
            );
        }
        if p_type == Some(2) {
            let ctx = format!("MATL record {id}");
            let elast = json_req(&param, &["ELAST"], &ctx)?;
            let poisn = json_opt(
                &param,
                &["POISN", "POISSON"],
                0.3,
                &mut notes,
                "MATL",
                "POISN missing, read as 0.3",
            );
            let thermal = json_opt(
                &param,
                &["THERMAL"],
                1.2e-5,
                &mut notes,
                "MATL",
                "THERMAL missing, read as 1.2e-5",
            );
            let den = json_num(&param, &["DEN", "DENSITY"]);
            let mass = json_num(&param, &["MASS"]);
            if den.is_none() && mass.is_none() {
                json_note(
                    &mut notes,
                    "MATL",
                    "DEN and MASS missing, density read as 7850 kg/m3",
                );
            }
            out.push_str(&format!(
                "   {id}, {ty}, {name}, 0, 0, , C, NO, 0, 2, {}, {}, {}, {}, {}\n",
                num(elast),
                num(poisn),
                num(thermal),
                num(den.unwrap_or(0.0)),
                num(mass.unwrap_or(0.0))
            ));
        } else {
            let elast = match json_num(&param, &["ELAST"]) {
                Some(x) => x,
                None => {
                    json_note(
                        &mut notes,
                        "MATL",
                        "ELAST missing, taken from the material DB grade (error if unknown)",
                    );
                    0.0
                }
            };
            out.push_str(&format!(
                "   {id}, {ty}, {name}, 0, 0, , C, NO, 0, 1, {}, {}, {}, NO, {}\n",
                clean_name(json_str(&param, &["STANDARD"]), "User"),
                clean_name(json_str(&param, &["CODE"]), ""),
                clean_name(json_str(&param, &["DB"]), &name),
                num(elast)
            ));
        }
    }
    // SECT
    out.push_str("*SECTION\n");
    for (id, v) in json_table(&dbg, "SECT") {
        let before = v
            .get("SECT_BEFORE")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let sect_i = before
            .get("SECT_I")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let name = {
            let n = json_str(&sect_i, &["SECT_NAME"]);
            if n.is_empty() {
                json_str(v, &["SECT_NAME"])
            } else {
                n
            }
        };
        let shape = {
            let sh = json_str(&before, &["SHAPE"]);
            if sh.is_empty() {
                "H".to_string()
            } else {
                clean_name(sh, "H")
            }
        };
        let db = {
            let d = json_str(&sect_i, &["DB_NAME"]);
            if d.is_empty() {
                "GB-YB05".to_string()
            } else {
                clean_name(d, "GB-YB05")
            }
        };
        // EXT2: VALUE sections (official manual shape) carry
        // SECT_I.STIFF + vSIZE; transcribe to the subset VALUE
        // record.  DBUSER/DB sections keep the DB-name path.
        let secttype = json_str(v, &["SECTTYPE"]);
        if secttype.eq_ignore_ascii_case("VALUE") {
            let stiff = sect_i
                .get("STIFF")
                .filter(|x| x.is_object())
                .cloned()
                .ok_or_else(|| {
                    format!("JSON SECT record {id}: VALUE section missing SECT_I.STIFF")
                })?;
            let ctx = format!("SECT record {id} STIFF");
            let area = json_req(&stiff, &["AREA"], &ctx)?;
            let rxx = json_req(&stiff, &["RXX"], &ctx)?;
            let ryy = json_req(&stiff, &["RYY"], &ctx)?;
            let rzz = json_req(&stiff, &["RZZ"], &ctx)?;
            let asy = json_opt(
                &stiff,
                &["ASY"],
                0.0,
                &mut notes,
                "SECT",
                "VALUE section ASY missing, read as 0",
            );
            let asz = json_opt(
                &stiff,
                &["ASZ"],
                0.0,
                &mut notes,
                "SECT",
                "VALUE section ASZ missing, read as 0",
            );
            // vSIZE carries depth/width only here; a missing or
            // short/non-numeric array loses that geometry.
            let vsize = sect_i.get("vSIZE").and_then(|a| a.as_array());
            let g = |i: usize| {
                vsize
                    .and_then(|a| a.get(i))
                    .and_then(|x| x.as_f64())
                    .filter(|x| x.is_finite())
            };
            if g(0).is_none() || g(1).is_none() {
                json_note(
                    &mut notes,
                    "SECT",
                    "VALUE section vSIZE depth/width missing, read as 0",
                );
            }
            out.push_str(&format!(
                "   {id}, VALUE, {}\n   {}, {}, {}, {}, {}, {}, {}, {}\n",
                clean_name(name, "SEC"),
                num(area),
                num(asy),
                num(asz),
                num(rxx),
                num(ryy),
                num(rzz),
                num(g(0).unwrap_or(0.0)),
                num(g(1).unwrap_or(0.0))
            ));
        } else {
            // DBUSER/DB keep the DB-name path; any other (or
            // missing) SECTTYPE used to fall into it silently.
            if !secttype.eq_ignore_ascii_case("DBUSER") && !secttype.eq_ignore_ascii_case("DB") {
                json_note(
                    &mut notes,
                    "SECT",
                    "SECTTYPE missing or not VALUE/DBUSER/DB, read as DBUSER by name",
                );
            }
            out.push_str(&format!(
                "   {id}, DBUSER, {}, CC, 0, 0, 0, 0, 0, 0, YES, NO, {shape}, 1, {db}, {}\n",
                clean_name(name, "SEC"),
                clean_name(name, "SEC")
            ));
        }
    }
    // THIK
    out.push_str("*THICKNESS\n");
    for (id, v) in json_table(&dbg, "THIK") {
        let ctx = format!("THIK record {id}");
        let t_in = json_req(v, &["T_IN"], &ctx)?;
        // Only T_IN is modelled; a differing T_OUT (in/out
        // thickness) used to be dropped silently.
        match v.get("T_OUT") {
            None => {}
            Some(x) => match x.as_f64().filter(|t| t.is_finite()) {
                Some(t_out) if t_out != 0.0 && t_out != t_in => {
                    json_note(
                        &mut notes,
                        "THIK",
                        "T_OUT differs from T_IN and is not modelled, T_IN used",
                    );
                }
                Some(_) => {}
                None => {
                    json_note(&mut notes, "THIK", "T_OUT non-numeric, ignored");
                }
            },
        }
        out.push_str(&format!(
            "   {id}, VALUE, {}, YES, {}, {}, NO, 0, 0\n",
            clean_name(json_str(v, &["NAME"]), "THK"),
            num(t_in),
            num(json_num(v, &["T_OUT"]).unwrap_or(0.0))
        ));
    }
    // ELEM
    out.push_str("*ELEMENT\n");
    for (id, v) in json_table(&dbg, "ELEM") {
        let ty = {
            let t = json_str(v, &["TYPE"]);
            if t.is_empty() {
                json_note(&mut notes, "ELEM", "TYPE missing, read as BEAM");
                "BEAM".to_string()
            } else {
                clean_name(t, "BEAM")
            }
        };
        let ctx = format!("ELEM record {id}");
        let mat = json_req(v, &["MATL"], &ctx)? as i64;
        let pro = json_req(v, &["SECT"], &ctx)? as i64;
        let node_arr = v
            .get("NODE")
            .and_then(|n| n.as_array())
            .ok_or_else(|| format!("JSON ELEM record {id}: missing NODE array"))?;
        let mut nodes: Vec<i64> = Vec::new();
        for x in node_arr {
            nodes.push(
                x.as_i64()
                    .ok_or_else(|| format!("JSON ELEM record {id}: non-integer NODE entry"))?,
            );
        }
        let node = |i: usize| nodes.get(i).copied().unwrap_or(0);
        if ty.eq_ignore_ascii_case("PLATE") || ty.eq_ignore_ascii_case("WALL") {
            out.push_str(&format!(
                "   {id}, {ty}, {mat}, {pro}, {}, {}, {}, {}, 0, 0\n",
                node(0),
                node(1),
                node(2),
                node(3)
            ));
        } else {
            out.push_str(&format!(
                "   {id}, {ty}, {mat}, {pro}, {}, {}, {}, 0\n",
                node(0),
                node(1),
                num(json_opt(
                    v,
                    &["ANGLE"],
                    0.0,
                    &mut notes,
                    "ELEM",
                    "ANGLE missing, read as 0",
                ))
            ));
        }
    }
    // CONS: key = node, ITEMS[].CONSTRAINT is a 7-char mask.
    out.push_str("*CONSTRAINT\n");
    for (node, v) in json_table(&dbg, "CONS") {
        match v.get("ITEMS").and_then(|i| i.as_array()) {
            Some(items) if !items.is_empty() => {
                for item in items {
                    let mask = json_str(item, &["CONSTRAINT"]);
                    if mask.is_empty() {
                        json_note(
                            &mut notes,
                            "CONS",
                            "ITEMS entry without CONSTRAINT mask dropped",
                        );
                    } else {
                        out.push_str(&format!("   {node}, {},\n", clean_name(mask, "000000")));
                    }
                }
            }
            _ => json_note(
                &mut notes,
                "CONS",
                "record without ITEMS dropped (constraint not imported)",
            ),
        }
    }
    // FRLS: key = element, ITEMS[].FLAG_I / FLAG_J (7-char masks)
    // with bVALUE + VALUE_I / VALUE_J spring values (X1b: the
    // values used to be silently dropped here; they now transcribe
    // into the two-line record and share its partial semantics).
    out.push_str("*FRAME-RLS\n");
    for (elem, v) in json_table(&dbg, "FRLS") {
        let items = match v.get("ITEMS").and_then(|i| i.as_array()) {
            Some(items) if !items.is_empty() => items.clone(),
            _ => {
                json_note(
                    &mut notes,
                    "FRLS",
                    "record without ITEMS dropped (end release not imported)",
                );
                continue;
            }
        };
        {
            for item in &items {
                let flag_i_raw = json_str(item, &["FLAG_I"]);
                let flag_j_raw = json_str(item, &["FLAG_J"]);
                if flag_i_raw.is_empty() || flag_j_raw.is_empty() {
                    json_note(
                        &mut notes,
                        "FRLS",
                        "FLAG_I/FLAG_J missing, read as unreleased (0000000)",
                    );
                }
                let flag_i = clean_name(flag_i_raw, "0000000");
                let flag_j = clean_name(flag_j_raw, "0000000");
                let bvalue = item
                    .get("bVALUE")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false);
                let vals = |key: &str| -> String {
                    let arr = item.get(key).and_then(|a| a.as_array());
                    (0..7)
                        .map(|i| {
                            num(arr
                                .and_then(|a| a.get(i))
                                .and_then(|x| x.as_f64())
                                .unwrap_or(0.0))
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                out.push_str(&format!(
                    "   {elem}, {}, {flag_i}, {}\n   {flag_j}, {},\n",
                    if bvalue { "YES" } else { "NO" },
                    vals("VALUE_I"),
                    vals("VALUE_J")
                ));
            }
        }
    }
    // STLD + per-case loads (BODF / CNLD / BMLD / PRES carry LCNAME).
    let mut cases: Vec<String> = Vec::new();
    out.push_str("*STLDCASE\n");
    for (_, v) in json_table(&dbg, "STLD") {
        let name = json_str(v, &["NAME"]).to_string();
        if name.is_empty() {
            json_note(
                &mut notes,
                "STLD",
                "record without NAME dropped (load case not declared)",
            );
            continue;
        }
        let ty = {
            let t = json_str(v, &["TYPE"]);
            if t.is_empty() {
                "USER".to_string()
            } else {
                clean_name(t, "USER")
            }
        };
        out.push_str(&format!("   {}, {ty}, \n", clean_name(&name, "CASE")));
        cases.push(name);
    }
    // Collect load records per case name, preserving STLD order and
    // appending any case only referenced by loads.
    let mut per_case: Vec<(String, String)> = Vec::new();
    let push_case = |per_case: &mut Vec<(String, String)>, case: &str, text: String| {
        let case = if case.is_empty() { "DL" } else { case };
        match per_case.iter_mut().find(|(c, _)| c == case) {
            Some((_, buf)) => buf.push_str(&text),
            None => per_case.push((case.to_string(), text)),
        }
    };
    for (id, v) in json_table(&dbg, "BODF") {
        let fv_arr = v
            .get("FV")
            .and_then(|a| a.as_array())
            .filter(|a| a.len() >= 3)
            .ok_or_else(|| format!("JSON BODF record {id}: missing FV array (3 components)"))?;
        let mut fv: Vec<f64> = Vec::new();
        for x in fv_arr.iter().take(3) {
            fv.push(
                x.as_f64()
                    .filter(|t| t.is_finite())
                    .ok_or_else(|| format!("JSON BODF record {id}: non-numeric FV component"))?,
            );
        }
        let g = |i: usize| fv.get(i).copied().unwrap_or(0.0);
        if json_str(v, &["LCNAME"]).is_empty() {
            json_note(&mut notes, "BODF", "LCNAME missing, load put in case DL");
        }
        push_case(
            &mut per_case,
            json_str(v, &["LCNAME"]),
            format!(
                "*SELFWEIGHT\n   {}, {}, {},\n",
                num(g(0)),
                num(g(1)),
                num(g(2))
            ),
        );
    }
    for (node, v) in json_table(&dbg, "CNLD") {
        let items = match v.get("ITEMS").and_then(|i| i.as_array()) {
            Some(items) if !items.is_empty() => items.clone(),
            _ => {
                json_note(
                    &mut notes,
                    "CNLD",
                    "record without ITEMS dropped (nodal load not imported)",
                );
                continue;
            }
        };
        for item in &items {
            if json_str(item, &["LCNAME"]).is_empty() {
                json_note(&mut notes, "CNLD", "LCNAME missing, load put in case DL");
            }
            let comp = |key: &str, notes: &mut JsonNotes| {
                json_opt(
                    item,
                    &[key],
                    0.0,
                    notes,
                    "CNLD",
                    "load component (FX/FY/FZ/MX/MY/MZ) missing, read as 0",
                )
            };
            let (fx, fy, fz) = (
                comp("FX", &mut notes),
                comp("FY", &mut notes),
                comp("FZ", &mut notes),
            );
            let (mx, my, mz) = (
                comp("MX", &mut notes),
                comp("MY", &mut notes),
                comp("MZ", &mut notes),
            );
            push_case(
                &mut per_case,
                json_str(item, &["LCNAME"]),
                format!(
                    "*CONLOAD\n   {node}, {}, {}, {}, {}, {}, {}, ,\n",
                    num(fx),
                    num(fy),
                    num(fz),
                    num(mx),
                    num(my),
                    num(mz)
                ),
            );
        }
    }
    for (elem, v) in json_table(&dbg, "BMLD") {
        let items = match v.get("ITEMS").and_then(|i| i.as_array()) {
            Some(items) if !items.is_empty() => items.clone(),
            _ => {
                json_note(
                    &mut notes,
                    "BMLD",
                    "record without ITEMS dropped (beam load not imported)",
                );
                continue;
            }
        };
        for item in &items {
            if json_str(item, &["LCNAME"]).is_empty() {
                json_note(&mut notes, "BMLD", "LCNAME missing, load put in case DL");
            }
            // D/P position+intensity pairs; missing arrays or
            // entries used to default silently (D2 became 0 in
            // the record, read back as a partial span).
            let arr = |key: &str, notes: &mut JsonNotes| -> Vec<Option<f64>> {
                match item.get(key).and_then(|a| a.as_array()) {
                    Some(a) => a
                        .iter()
                        .map(|x| x.as_f64().filter(|t| t.is_finite()))
                        .collect(),
                    None => {
                        json_note(
                            notes,
                            "BMLD",
                            "D/P array missing, positions/intensities defaulted",
                        );
                        Vec::new()
                    }
                }
            };
            let (d, p) = (arr("D", &mut notes), arr("P", &mut notes));
            let mut g = |a: &[Option<f64>], i: usize, default: f64| -> f64 {
                match a.get(i).copied().flatten() {
                    Some(x) => x,
                    None => {
                        json_note(
                            &mut notes,
                            "BMLD",
                            "D/P entry missing or non-numeric, defaulted",
                        );
                        default
                    }
                }
            };
            let (d1, p1, d2, p2) = (g(&d, 0, 0.0), g(&p, 0, 0.0), g(&d, 1, 1.0), g(&p, 1, 0.0));
            let ty = {
                let t = json_str(item, &["TYPE"]);
                if t.is_empty() {
                    json_note(&mut notes, "BMLD", "TYPE missing, read as UNILOAD");
                    "UNILOAD".to_string()
                } else {
                    clean_name(t, "UNILOAD")
                }
            };
            let dir = {
                let t = json_str(item, &["DIRECTION"]);
                if t.is_empty() {
                    json_note(&mut notes, "BMLD", "DIRECTION missing, read as GZ");
                    "GZ".to_string()
                } else {
                    clean_name(t, "GZ")
                }
            };
            push_case(
                &mut per_case,
                json_str(item, &["LCNAME"]),
                format!(
                    "*BEAMLOAD\n   {elem}, BEAM, {ty}, {dir}, NO, NO, LY, , , , {}, {}, {}, {}, 0, 0, 0, 0, , NO, 0, 0, NO,\n",
                    num(d1),
                    num(p1),
                    num(d2),
                    num(p2)
                ),
            );
        }
    }
    for (elem, v) in json_table(&dbg, "PRES") {
        let items = match v.get("ITEMS").and_then(|i| i.as_array()) {
            Some(items) if !items.is_empty() => items.clone(),
            _ => {
                json_note(
                    &mut notes,
                    "PRES",
                    "record without ITEMS dropped (pressure load not imported)",
                );
                continue;
            }
        };
        for item in &items {
            if json_str(item, &["LCNAME"]).is_empty() {
                json_note(&mut notes, "PRES", "LCNAME missing, load put in case DL");
            }
            let forces: Vec<Option<f64>> = match item.get("FORCES").and_then(|a| a.as_array()) {
                Some(a) => a
                    .iter()
                    .map(|x| x.as_f64().filter(|t| t.is_finite()))
                    .collect(),
                None => Vec::new(),
            };
            let p = match forces.first().copied().flatten() {
                Some(x) => x,
                None => {
                    json_note(
                        &mut notes,
                        "PRES",
                        "FORCES missing or non-numeric, pressure read as 0",
                    );
                    0.0
                }
            };
            if forces
                .iter()
                .skip(1)
                .any(|x| matches!(x, Some(v) if *v != 0.0))
            {
                json_note(
                    &mut notes,
                    "PRES",
                    "FORCES entries beyond the first are not modelled, dropped",
                );
            }
            let dir = {
                let t = json_str(item, &["DIRECTION"]);
                if t.is_empty() {
                    json_note(&mut notes, "PRES", "DIRECTION missing, read as GZ");
                    "GZ".to_string()
                } else {
                    clean_name(t, "GZ")
                }
            };
            push_case(
                &mut per_case,
                json_str(item, &["LCNAME"]),
                format!(
                    "*PRESSURE\n   {elem}, PRES, PLATE, FACE, {dir}, 0, 0, 0, NO, {}, 0, 0, 0, 0, ,0\n",
                    num(p)
                ),
            );
        }
    }
    // Emit cases in STLD order first, then load-only cases.
    let mut emitted: Vec<String> = Vec::new();
    for case in cases.iter().chain(per_case.iter().map(|(c, _)| c)) {
        if emitted.contains(case) {
            continue;
        }
        emitted.push(case.clone());
        if let Some((_, buf)) = per_case.iter().find(|(c, _)| c == case) {
            out.push_str(&format!("*USE-STLD, {}\n", clean_name(case, "CASE")));
            out.push_str(buf);
        }
    }
    // LCOM-GEN
    out.push_str("*LOADCOMB\n");
    for (_, v) in json_table(&dbg, "LCOM-GEN") {
        if json_str(v, &["NAME"]).is_empty() {
            json_note(&mut notes, "LCOM-GEN", "NAME missing, read as COMB");
        }
        let name = clean_name(json_str(v, &["NAME"]), "COMB");
        out.push_str(&format!(
            "   NAME={name}, GEN, ACTIVE, 0, 0, , 0, 0, 0, 1\n"
        ));
        match v.get("vCOMB").and_then(|t| t.as_array()) {
            Some(terms) if !terms.is_empty() => {
                let mut parts: Vec<String> = Vec::new();
                for t in terms {
                    let anal = {
                        let a = json_str(t, &["ANAL"]);
                        if a.is_empty() {
                            json_note(&mut notes, "LCOM-GEN", "ANAL missing, read as ST");
                            "ST".to_string()
                        } else {
                            clean_name(a, "ST")
                        }
                    };
                    if json_str(t, &["LCNAME"]).is_empty() {
                        json_note(
                            &mut notes,
                            "LCOM-GEN",
                            "term LCNAME missing, read as CASE (undeclared)",
                        );
                    }
                    // X4b disposition: a missing combination
                    // coefficient is neither 0 nor 1 — refuse by
                    // name (combination + load case + field).
                    let factor = json_req(
                        t,
                        &["FACTOR"],
                        &format!(
                            "LCOM-GEN combination '{name}' term '{}'",
                            json_str(t, &["LCNAME"])
                        ),
                    )?;
                    parts.push(format!(
                        "{anal}, {}, {}",
                        clean_name(json_str(t, &["LCNAME"]), "CASE"),
                        num(factor)
                    ));
                }
                out.push_str(&format!("   {}\n", parts.join(", ")));
            }
            _ => json_note(
                &mut notes,
                "LCOM-GEN",
                "record without vCOMB terms imported as an empty combination",
            ),
        }
    }
    out.push_str("*ENDDATA\n");

    let (model, mut report) = import_mgt(&out)?;
    // X4b: merge the inner MGT coverage and the transcription
    // notes into the per-key table below instead of discarding
    // them (the 14 imported keys used to report Imported
    // unconditionally, hiding every inner partial).  Inner
    // section -> JSON key; *USE-STLD partials (undeclared case)
    // belong to STLD, where the declaration is missing.
    fn json_key_for_section(section: &str) -> Option<&'static str> {
        Some(match section {
            "UNIT" => "UNIT",
            "NODE" => "NODE",
            "MATERIAL" => "MATL",
            "SECTION" => "SECT",
            "THICKNESS" => "THIK",
            "ELEMENT" => "ELEM",
            "CONSTRAINT" => "CONS",
            "FRAME-RLS" => "FRLS",
            "STLDCASE" | "USE-STLD" => "STLD",
            "SELFWEIGHT" => "BODF",
            "CONLOAD" => "CNLD",
            "BEAMLOAD" => "BMLD",
            "PRESSURE" => "PRES",
            "LOADCOMB" => "LCOM-GEN",
            _ => return None,
        })
    }
    let mut merged_notes: Vec<(String, String)> = Vec::new();
    for c in &report.coverage {
        if c.status == CoverageStatus::Partial {
            if let Some(key) = json_key_for_section(&c.section) {
                merged_notes.push((key.to_string(), c.note.clone()));
            }
        }
    }
    for (key, note, count) in &notes {
        merged_notes.push((key.clone(), note.clone()));
        report
            .warnings
            .push(format!("JSON {key}: {note} ({count} record(s), partial)"));
    }
    // Rebuild coverage per JSON key: every key present is classified.
    let mut coverage: Vec<SectionCoverage> = Vec::new();
    for (key, value) in &dbg {
        let records = match value {
            serde_json::Value::Object(map) => map.len(),
            serde_json::Value::Array(a) => a.len(),
            _ => 1,
        };
        let (status, note) = if JSON_IMPORTED.contains(&key.as_str()) {
            (CoverageStatus::Imported, String::new())
        } else if matches!(key.as_str(), "PJCF" | "STYP" | "MDGN") {
            (
                CoverageStatus::SkippedMetadata,
                "project / structure-type / design settings".to_string(),
            )
        } else if let Some((_, note)) = JSON_PARTIAL.iter().find(|(k, _)| *k == key) {
            (CoverageStatus::Partial, note.to_string())
        } else if records == 0 {
            (CoverageStatus::SkippedMetadata, "empty table".to_string())
        } else if key.starts_with("CO_") || key.starts_with("LCOM-") {
            (
                CoverageStatus::SkippedMetadata,
                "colour / design-combination table".to_string(),
            )
        } else {
            (
                CoverageStatus::SkippedUnsupported,
                "not imported".to_string(),
            )
        };
        coverage.push(SectionCoverage {
            section: key.clone(),
            records,
            status,
            note,
        });
    }
    // Apply merged partial notes: an imported key with any
    // inner/transcription partial becomes Partial with the
    // reasons appended (deduplicated).
    for (key, note) in merged_notes {
        if note.is_empty() {
            continue;
        }
        // The key may be absent from the DBG object (e.g. loads
        // referencing an undeclared case with no STLD table):
        // synthesise its entry so the partial is not lost.
        let i = coverage_touch(&mut coverage, &key);
        let c = &mut coverage[i];
        if c.status == CoverageStatus::Imported {
            c.status = CoverageStatus::Partial;
        }
        if !c.note.contains(&note) {
            if !c.note.is_empty() {
                c.note.push_str("; ");
            }
            c.note.push_str(&note);
        }
    }
    coverage.sort_by(|a, b| a.section.cmp(&b.section));
    report.coverage = coverage;
    Ok((model, report))
}

/// Import Civil NX JSON from raw bytes (GBK / UTF-8 auto-decode).
pub fn import_civil_json_bytes(bytes: &[u8]) -> Result<(EditModel, ImportReport), String> {
    let (text, encoding) = decode_text_bytes(bytes);
    let (model, mut report) = import_civil_json(&text)?;
    if encoding != "UTF-8" {
        report.warnings.push(format!("input decoded as {encoding}"));
    }
    Ok((model, report))
}

/// Merge the source boundary block into the destination's (X1b
/// true merge): node / member / plate references shift by the
/// entity offsets, definition numbers shift above the destination
/// maxima / next counters, definition names rename on clash
/// (`-IMP<n>`, like load cases), and the one-way control is adopted
/// only when the destination still has the default (a differing
/// non-default destination control is kept and warned).  The
/// caller validates the result; on failure it keeps the
/// destination boundary and warns (never a silent half-merge).
fn merge_boundary(
    dst: &BoundaryData,
    src: &BoundaryData,
    node_off: u32,
    member_off: u32,
    plate_off: u32,
    report: &mut ImportReport,
) -> BoundaryData {
    let mut out = dst.clone();
    let base = |next: u32, max_id: u32| next.saturating_sub(1).max(max_id);
    let surf_base = base(
        dst.next_surface_spring_id,
        dst.surface_springs.iter().map(|d| d.id).max().unwrap_or(0),
    );
    let soil_base = base(
        dst.next_soil_spring_id,
        dst.soil_springs.iter().map(|d| d.id).max().unwrap_or(0),
    );
    let glp_base = base(
        dst.next_general_link_property_id,
        dst.general_link_properties
            .iter()
            .map(|p| p.id)
            .max()
            .unwrap_or(0),
    );
    let gl_base = base(
        dst.next_general_link_id,
        dst.general_links.iter().map(|l| l.id).max().unwrap_or(0),
    );
    let lc_base = base(
        dst.next_linear_constraint_id,
        dst.linear_constraints
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0),
    );
    let elastic_base = dst.elastic_links.iter().map(|l| l.id).max().unwrap_or(0);
    let device_base = dst.seismic_devices.iter().map(|d| d.id).max().unwrap_or(0);
    let rename = |name: &str, taken: &[String]| -> String {
        if !taken.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return name.to_string();
        }
        let mut i = 1;
        loop {
            let cand = format!("{name}-IMP{i}");
            if !taken.iter().any(|n| n.eq_ignore_ascii_case(&cand)) {
                return cand;
            }
            i += 1;
        }
    };

    for s in &src.point_springs {
        out.point_springs.push(PointSpring {
            node: s.node + node_off,
            ..*s
        });
    }
    for s in &src.general_springs {
        out.general_springs.push(GeneralSpring {
            node: s.node + node_off,
            ..*s
        });
    }
    for l in &src.elastic_links {
        out.elastic_links.push(ElasticLink {
            id: l.id + elastic_base,
            node_i: l.node_i + node_off,
            node_j: l.node_j + node_off,
            ..*l
        });
    }
    for r in &src.rigid_links {
        out.rigid_links.push(RigidLink {
            master: r.master + node_off,
            slaves: r.slaves.iter().map(|n| n + node_off).collect(),
            dofs: r.dofs,
        });
    }
    for o in &src.end_offsets {
        out.end_offsets.push(EndOffset {
            member: o.member + member_off,
            ..*o
        });
    }
    for a in &src.node_axes {
        out.node_axes.push(NodeAxes {
            node: a.node + node_off,
            ..*a
        });
    }
    for d in &src.seismic_devices {
        out.seismic_devices.push(SeismicDevice {
            id: d.id + device_base,
            node_i: d.node_i + node_off,
            node_j: d.node_j + node_off,
            ..*d
        });
    }
    for d in &src.surface_springs {
        let taken: Vec<String> = out.surface_springs.iter().map(|x| x.name.clone()).collect();
        out.surface_springs.push(SurfaceSpringDef {
            id: d.id + surf_base,
            name: rename(&d.name, &taken),
            plates: d.plates.iter().map(|p| p + plate_off).collect(),
            ..d.clone()
        });
    }
    for d in &src.soil_springs {
        let taken: Vec<String> = out.soil_springs.iter().map(|x| x.name.clone()).collect();
        out.soil_springs.push(SoilSpringDef {
            id: d.id + soil_base,
            name: rename(&d.name, &taken),
            members: d.members.iter().map(|m| m + member_off).collect(),
            ..d.clone()
        });
    }
    for p in &src.general_link_properties {
        let taken: Vec<String> = out
            .general_link_properties
            .iter()
            .map(|x| x.name.clone())
            .collect();
        out.general_link_properties.push(GeneralLinkProperty {
            id: p.id + glp_base,
            name: rename(&p.name, &taken),
            ..p.clone()
        });
    }
    for l in &src.general_links {
        out.general_links.push(GeneralLink {
            id: l.id + gl_base,
            node_i: l.node_i + node_off,
            node_j: l.node_j + node_off,
            property_id: l.property_id + glp_base,
            ..*l
        });
    }
    for c in &src.linear_constraints {
        out.linear_constraints.push(LinearConstraint {
            id: c.id + lc_base,
            slave_node: c.slave_node + node_off,
            terms: c
                .terms
                .iter()
                .map(|t| LinearConstraintTerm {
                    node: t.node + node_off,
                    ..*t
                })
                .collect(),
            ..c.clone()
        });
    }
    if dst.one_way_control.is_default() {
        out.one_way_control = src.one_way_control;
    } else if src.one_way_control != dst.one_way_control && !src.one_way_control.is_default() {
        report.warnings.push(
            "merge: source one-way iteration control differs from the destination's; destination kept (partial)"
                .into(),
        );
    }
    let bump = |next: u32, src_next: u32, base: u32, max_id: u32| -> u32 {
        let mut n = next;
        if src_next != 0 {
            n = n.max(src_next + base);
        }
        if max_id != 0 {
            n = n.max(max_id + 1);
        }
        n
    };
    out.next_surface_spring_id = bump(
        out.next_surface_spring_id,
        src.next_surface_spring_id,
        surf_base,
        out.surface_springs.iter().map(|d| d.id).max().unwrap_or(0),
    );
    out.next_soil_spring_id = bump(
        out.next_soil_spring_id,
        src.next_soil_spring_id,
        soil_base,
        out.soil_springs.iter().map(|d| d.id).max().unwrap_or(0),
    );
    out.next_general_link_property_id = bump(
        out.next_general_link_property_id,
        src.next_general_link_property_id,
        glp_base,
        out.general_link_properties
            .iter()
            .map(|p| p.id)
            .max()
            .unwrap_or(0),
    );
    out.next_general_link_id = bump(
        out.next_general_link_id,
        src.next_general_link_id,
        gl_base,
        out.general_links.iter().map(|l| l.id).max().unwrap_or(0),
    );
    out.next_linear_constraint_id = bump(
        out.next_linear_constraint_id,
        src.next_linear_constraint_id,
        lc_base,
        out.linear_constraints
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0),
    );
    out
}

/// Merge `src` into `dst`: every entity is renumbered above the current
/// maxima, load cases / combinations are appended (renamed on clash).
/// Returns the report of what was added.  Used by *Import › Merge* and
/// the MCT shell's merge mode; the caller commits it as one undo step.
pub fn merge_models(dst: &mut EditModel, src: &EditModel) -> ImportReport {
    let mut report = ImportReport::default();
    // Node / member offsets.
    let node_off = dst
        .nodes()
        .iter()
        .map(|n| n.id.0)
        .max()
        .map_or(0, |m| m + 1);
    let member_off = dst
        .members()
        .iter()
        .map(|m| m.id.0)
        .chain(dst.plates().plates.iter().map(|p| p.id))
        .max()
        .map_or(0, |m| m + 1);
    let mat_off = dst.materials().iter().map(|m| m.id.0).max().unwrap_or(0);
    let sec_off = dst.sections().iter().map(|s| s.id.0).max().unwrap_or(0);
    let plate_off = member_off;

    let mut merged = dst.clone();
    // Rebuild through from_parts with combined vectors.
    let mut nodes: Vec<EditNode> = merged.nodes().to_vec();
    for n in src.nodes() {
        nodes.push(EditNode {
            id: NodeId(n.id.0 + node_off),
            ..*n
        });
    }
    let mut members: Vec<EditMember> = merged.members().to_vec();
    for m in src.members() {
        let mut m = m.clone();
        m.id = MemberId(m.id.0 + member_off);
        m.node_i = NodeId(m.node_i.0 + node_off);
        m.node_j = NodeId(m.node_j.0 + node_off);
        m.material = m.material.map(|id| MaterialId(id.0 + mat_off));
        m.section_id = m.section_id.map(|id| SectionId(id.0 + sec_off));
        members.push(m);
    }
    let mut supports: Vec<(NodeId, SupportSpec)> = merged.supports().to_vec();
    for (id, spec) in src.supports() {
        supports.push((NodeId(id.0 + node_off), *spec));
    }
    // Load cases: append with fresh ids, rename on name clash.
    let mut cases: Vec<EditLoadCase> = merged.load_cases().to_vec();
    let mut case_map: HashMap<u32, LoadCaseId> = HashMap::new();
    for c in src.load_cases() {
        let id = LoadCaseId(cases.iter().map(|x| x.id.0).max().unwrap_or(0) + 1);
        let mut name = c.name.clone();
        if cases.iter().any(|x| x.name.eq_ignore_ascii_case(&name)) {
            name = format!("{name}-IMP{}", id.0);
        }
        case_map.insert(c.id.0, id);
        cases.push(EditLoadCase {
            id,
            name,
            self_weight: c.self_weight,
            self_weight_factor: c.self_weight_factor,
            self_weight_dir: c.self_weight_dir,
        });
    }
    let mut combos: Vec<EditLoadCombination> = merged.combinations().to_vec();
    for c in src.combinations() {
        let id = LoadCaseId(combos.iter().map(|x| x.id.0).max().map_or(0, |m| m + 1));
        combos.push(EditLoadCombination {
            id,
            name: c.name.clone(),
            terms: c
                .terms
                .iter()
                .filter_map(|t| {
                    case_map.get(&t.case.0).map(|case| ComboTerm {
                        case: *case,
                        factor: t.factor,
                    })
                })
                .collect(),
        });
    }
    let mut nodal: Vec<(NodeId, NodalLoadSpec, LoadCaseId)> = merged.nodal_loads_all().to_vec();
    for (id, l, c) in src.nodal_loads_all() {
        if let Some(case) = case_map.get(&c.0) {
            nodal.push((NodeId(id.0 + node_off), *l, *case));
        }
    }
    let mut uniform: Vec<(MemberId, MemberUniformLoad3D, LoadCaseId)> =
        merged.member_uniform_loads_all().to_vec();
    for (id, l, c) in src.member_uniform_loads_all() {
        if let Some(case) = case_map.get(&c.0) {
            uniform.push((MemberId(id.0 + member_off), *l, *case));
        }
    }
    let mut point: Vec<(MemberId, MemberPointLoad3D, LoadCaseId)> =
        merged.member_point_loads_all().to_vec();
    for (id, l, c) in src.member_point_loads_all() {
        if let Some(case) = case_map.get(&c.0) {
            point.push((MemberId(id.0 + member_off), *l, *case));
        }
    }
    let active = merged.active_case();
    let settings = *merged.settings();
    let dst_boundary = merged.boundary().clone();
    let loads = merged.loads().clone();
    let mut plates = merged.plates().clone();
    for p in &src.plates().plates {
        let mut p = p.clone();
        p.id += plate_off;
        p.nodes.iter_mut().for_each(|n| *n += node_off);
        p.material = p.material.map(|id| id + mat_off);
        plates.plates.push(p);
    }
    for pr in &src.plates().pressures {
        if let Some(case) = case_map.get(&pr.case) {
            plates.pressures.push(PlatePressure {
                plate: pr.plate + plate_off,
                case: case.0,
                ..*pr
            });
        }
    }
    plates.next_id = plates.plates.iter().map(|p| p.id).max().unwrap_or(0) + 1;
    let mut materials: Vec<MaterialProp> = merged.materials().to_vec();
    for m in src.materials() {
        let mut m = m.clone();
        m.id = MaterialId(m.id.0 + mat_off);
        materials.push(m);
    }
    let mut sections: Vec<SectionProp> = merged.sections().to_vec();
    for s in src.sections() {
        let mut s = s.clone();
        s.id = SectionId(s.id.0 + sec_off);
        sections.push(s);
    }
    let tapered = merged.tapered_groups().to_vec();
    let next_node = nodes.iter().map(|n| n.id.0).max().unwrap_or(0) + 1;
    let next_member = members.iter().map(|m| m.id.0).max().unwrap_or(0) + 1;
    let next_case = cases.iter().map(|c| c.id.0).max().unwrap_or(0) + 1;
    let next_combo = combos.iter().map(|c| c.id.0).max().map_or(0, |m| m + 1);
    let n_combos = combos.len();
    merged = EditModel::from_parts(
        nodes,
        members,
        supports,
        cases,
        combos,
        active,
        nodal,
        uniform,
        point,
        next_case,
        next_combo,
        next_node,
        next_member,
    );
    merged.set_settings(settings);
    merged.set_property_parts(materials, sections, tapered);
    // TH2a: general-link id base of the boundary merge, so
    // general-link-force result functions remap with their links.
    let gl_base_merge = dst_boundary.next_general_link_id.saturating_sub(1).max(
        dst_boundary
            .general_links
            .iter()
            .map(|l| l.id)
            .max()
            .unwrap_or(0),
    );
    // X1b: true boundary merge (renumbered), validated as a whole;
    // an invalid combination keeps the destination boundary with a
    // warning instead of applying a half-merge.
    {
        let candidate = merge_boundary(
            &dst_boundary,
            src.boundary(),
            node_off,
            member_off,
            plate_off,
            &mut report,
        );
        let node_ids: Vec<u32> = merged.nodes().iter().map(|n| n.id.0).collect();
        let member_ids: Vec<u32> = merged.members().iter().map(|m| m.id.0).collect();
        let plate_ids: Vec<u32> = plates.plates.iter().map(|p| p.id).collect();
        match candidate.validate(&node_ids, &member_ids, &plate_ids) {
            Ok(()) => merged.set_boundary_parts(candidate),
            Err(e) => {
                report.warnings.push(format!(
                    "merge: merged boundary data invalid ({e}); destination boundary kept (partial)"
                ));
                merged.set_boundary_parts(dst_boundary);
            }
        }
    }
    // TH1a/TH1b: time functions, dynamic nodal loads, time
    // varying static loads (case via the merge case map;
    // unmapped cases are skipped with a counted warning), result
    // functions and concurrent result groups merge for real
    // (renumbered above the destination maxima, nodes offset,
    // names renamed on clash); an invalid combination keeps the
    // destination data with a warning, never silent.
    let mut loads = loads;
    if !src.loads().dynamic.is_default() {
        let dst_dynamic = loads.dynamic.clone();
        let mut cand = dst_dynamic.clone();
        let fn_base = cand.functions.iter().map(|f| f.id).max().unwrap_or(0);
        let load_base = cand.loads.iter().map(|l| l.id).max().unwrap_or(0);
        let mut fn_map: HashMap<u32, u32> = HashMap::new();
        for f in &src.loads().dynamic.functions {
            let id = fn_base + f.id;
            fn_map.insert(f.id, id);
            let mut name = f.name.clone();
            if cand.functions.iter().any(|g| g.name == name) {
                name = format!("{name}-IMP{id}");
            }
            cand.functions.push(TimeFunction {
                id,
                name,
                ..f.clone()
            });
        }
        for l in &src.loads().dynamic.loads {
            cand.loads.push(DynamicNodalLoad {
                id: load_base + l.id,
                node: l.node + node_off,
                function: fn_map.get(&l.function).copied().unwrap_or(l.function),
                ..l.clone()
            });
        }
        let tv_base = cand.time_varying.iter().map(|l| l.id).max().unwrap_or(0);
        let mut tv_skipped = 0usize;
        for l in &src.loads().dynamic.time_varying {
            match case_map.get(&l.case) {
                Some(case) => cand.time_varying.push(TimeVaryingStaticLoad {
                    id: tv_base + l.id,
                    case: case.0,
                    function: fn_map.get(&l.function).copied().unwrap_or(l.function),
                    ..l.clone()
                }),
                None => tv_skipped += 1,
            }
        }
        if tv_skipped > 0 {
            report.warnings.push(format!(
                "merge: {tv_skipped} time varying static load(s) skipped — their load case was not merged (partial)"
            ));
        }
        let rf_base = cand
            .result_functions
            .iter()
            .map(|f| f.id)
            .max()
            .unwrap_or(0);
        let mut rf_map: HashMap<u32, u32> = HashMap::new();
        for f in &src.loads().dynamic.result_functions {
            let id = rf_base + f.id;
            rf_map.insert(f.id, id);
            let mut name = f.name.clone();
            if cand.result_functions.iter().any(|g| g.name == name) {
                name = format!("{name}-IMP{id}");
            }
            cand.result_functions.push(ResultFunction {
                id,
                name,
                node: if matches!(
                    f.channel,
                    ResultChannel::BaseShear
                        | ResultChannel::MemberForce
                        | ResultChannel::GeneralLinkForce
                ) {
                    0
                } else {
                    f.node + node_off
                },
                // TH2a: member-force channels follow the element
                // offset, general-link-force channels the link base.
                member: match f.channel {
                    ResultChannel::MemberForce => f.member + member_off,
                    ResultChannel::GeneralLinkForce => f.member + gl_base_merge,
                    _ => f.member,
                },
                ..f.clone()
            });
        }
        let cg_base = cand
            .concurrent_groups
            .iter()
            .map(|g| g.id)
            .max()
            .unwrap_or(0);
        for g in &src.loads().dynamic.concurrent_groups {
            let id = cg_base + g.id;
            let mut name = g.name.clone();
            if cand.concurrent_groups.iter().any(|h| h.name == name) {
                name = format!("{name}-IMP{id}");
            }
            cand.concurrent_groups.push(ConcurrentResultGroup {
                id,
                name,
                governing: rf_map.get(&g.governing).copied().unwrap_or(g.governing),
                members: g
                    .members
                    .iter()
                    .map(|m| rf_map.get(m).copied().unwrap_or(*m))
                    .collect(),
            });
        }
        cand.next_function_id = cand
            .functions
            .iter()
            .map(|f| f.id + 1)
            .max()
            .unwrap_or(1)
            .max(cand.next_function_id);
        cand.next_load_id = cand
            .loads
            .iter()
            .map(|l| l.id + 1)
            .max()
            .unwrap_or(1)
            .max(cand.next_load_id);
        cand.next_time_varying_id = cand
            .time_varying
            .iter()
            .map(|l| l.id + 1)
            .max()
            .unwrap_or(1)
            .max(cand.next_time_varying_id);
        cand.next_result_function_id = cand
            .result_functions
            .iter()
            .map(|f| f.id + 1)
            .max()
            .unwrap_or(1)
            .max(cand.next_result_function_id);
        cand.next_concurrent_group_id = cand
            .concurrent_groups
            .iter()
            .map(|g| g.id + 1)
            .max()
            .unwrap_or(1)
            .max(cand.next_concurrent_group_id);
        let node_ids: Vec<u32> = merged.nodes().iter().map(|n| n.id.0).collect();
        let case_ids: Vec<u32> = merged.load_cases().iter().map(|c| c.id.0).collect();
        let member_ids: Vec<u32> = merged.members().iter().map(|m| m.id.0).collect();
        let gl_ids: Vec<u32> = merged
            .boundary()
            .general_links
            .iter()
            .map(|l| l.id)
            .collect();
        match cand.validate(&node_ids, &case_ids, &member_ids, &gl_ids) {
            Ok(()) => loads.dynamic = cand,
            Err(e) => {
                report.warnings.push(format!(
                    "merge: merged dynamic-load data invalid ({e}); destination dynamic loads kept (partial)"
                ));
                loads.dynamic = dst_dynamic;
            }
        }
    }
    // IF initial forces merge for real: entries follow the
    // member offset; the destination control wins on conflict
    // (warned, so source entries frozen by a mode mismatch are
    // never silent); an invalid combination keeps destination.
    if !src.loads().initial_forces.is_default() {
        let src_if = &src.loads().initial_forces;
        let mut cand = loads.initial_forces.clone();
        if cand.is_default() {
            cand = src_if.clone();
            cand.geometric.clear();
            cand.element.clear();
        } else if cand.mode != src_if.mode
            || cand.global_factor != src_if.global_factor
            || cand.p_delta_coupling != src_if.p_delta_coupling
            || cand.buckling != src_if.buckling
            || cand.modal_stress_stiffening != src_if.modal_stress_stiffening
            || cand.balance_force_tol != src_if.balance_force_tol
            || cand.balance_moment_tol != src_if.balance_moment_tol
            || cand.equilibrium_modal_stiffening != src_if.equilibrium_modal_stiffening
        {
            report.warnings.push(
                "merge: initial-force control differs between destination and source; destination control kept, source entries merged under it (check the mode — frozen entries do not take effect, partial)"
                    .into(),
            );
        }
        for g in &src_if.geometric {
            cand.geometric
                .push(crate::initial_forces::GeometricInitialForce {
                    member: g.member + member_off,
                    n: g.n,
                });
        }
        for e in &src_if.element {
            cand.element
                .push(crate::initial_forces::ElementInitialForce {
                    member: e.member + member_off,
                    ..e.clone()
                });
        }
        let member_ids: Vec<u32> = merged.members().iter().map(|m| m.id.0).collect();
        match cand.validate_against(&member_ids, |_| false, |_| false) {
            Ok(_) => loads.initial_forces = cand,
            Err(e) => {
                report.warnings.push(format!(
                    "merge: merged initial-force data invalid ({e}); destination initial forces kept (partial)"
                ));
            }
        }
    }
    // IFb Load Contribution merges via the case map.
    for e in &src.loads().load_contribution.entries {
        match case_map.get(&e.case) {
            Some(case) => {
                if loads
                    .load_contribution
                    .entries
                    .iter()
                    .any(|x| x.case == case.0)
                {
                    report.warnings.push(format!(
                        "merge: load-contribution entry for case {} already exists; destination kept (partial)",
                        case.0
                    ));
                } else {
                    loads.load_contribution.entries.push(
                        crate::initial_forces::LoadContributionEntry {
                            case: case.0,
                            factor: e.factor,
                        },
                    );
                }
            }
            None => report.warnings.push(
                "merge: load-contribution entry skipped — its load case was not merged (partial)"
                    .into(),
            ),
        }
    }
    merged.set_loads_parts(loads);
    merged.set_plates_parts(plates);
    merged.ensure_revision_at_least(dst.revision() + 1);
    // What merge still does not bring over (loads / setting blocks,
    // tapered groups, solids) is counted, never silent.  Boundary
    // data merges for real above (X1b).
    {
        report.warnings.extend(uncarried_warnings(src, "merged"));
        if !src.tapered_groups().is_empty() {
            report.warnings.push(format!(
                "merge: {} tapered section group(s) not merged (partial)",
                src.tapered_groups().len()
            ));
        }
        if !src.solids().solids.is_empty() {
            report.warnings.push(format!(
                "merge: {} solid element(s) not merged (partial)",
                src.solids().solids.len()
            ));
        }
    }
    report.nodes = src.n_nodes();
    report.members = src.n_members();
    report.plates = src.plates().plates.len();
    report.materials = src.materials().len();
    report.sections = src.sections().len();
    report.load_cases = src.load_cases().len();
    report.combinations = n_combos - dst.combinations().len();
    *dst = merged;
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PresetModel;

    fn sorted_coords(m: &EditModel) -> Vec<(i64, i64, i64)> {
        let mut v: Vec<_> = m
            .nodes()
            .iter()
            .map(|n| {
                (
                    (n.x * 1e9).round() as i64,
                    (n.y * 1e9).round() as i64,
                    (n.z * 1e9).round() as i64,
                )
            })
            .collect();
        v.sort();
        v
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    /// X2: plate pressures export as real `*PRESSURE` records
    /// (importer has read them since PP4b) and round-trip with
    /// case, value and direction.  (Orphan pressures cannot be
    /// built through `set_plates` validation; the exporter's
    /// counted orphan warning is defensive for parts-level paths.)
    #[test]
    fn pressure_export_round_trip() {
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(6.0, 0.0, 0.0).unwrap();
        let n2 = m.add_node(6.0, 4.0, 0.0).unwrap();
        let n3 = m.add_node(0.0, 4.0, 0.0).unwrap();
        let ll = m.add_load_case("LL").unwrap();
        let mut plates = m.plates().clone();
        plates.plates.push(EditPlate {
            id: 7,
            nodes: vec![n0.0, n1.0, n2.0, n3.0],
            thickness: 0.25,
            material: None,
            kind: Default::default(),
            edge_releases: [false; 4],
        });
        plates.next_id = 8;
        plates.pressures.push(PlatePressure {
            plate: 7,
            case: LoadCaseId(0).0,
            p: -3500.0,
            dir: PressureDir::GlobalZ,
        });
        plates.pressures.push(PlatePressure {
            plate: 7,
            case: ll.0,
            p: 1200.0,
            dir: PressureDir::LocalZ,
        });
        m.set_plates(plates).unwrap();

        let (text, warnings) = export_mgt(&m).unwrap();
        assert!(
            !warnings.iter().any(|w| w.contains("pressure")),
            "{warnings:?}\n{text}"
        );
        assert!(text.contains("*PRESSURE"), "{text}");
        // Plate element numbers continue after the members (EXT2
        // audit #1); with no members the plate is element 1.
        assert!(
            text.contains("1, PRES, PLATE, FACE, GZ, 0, 0, 0, NO, -3.5e3,"),
            "{text}"
        );
        assert!(
            text.contains("1, PRES, PLATE, FACE, LZ, 0, 0, 0, NO, 1.2e3,"),
            "{text}"
        );

        let (back, _report) = import_mgt(&text).unwrap();
        let pr = &back.plates().pressures;
        assert_eq!(pr.len(), 2, "{pr:?}");
        // Import keeps the file element number as the plate id, and
        // the pressures follow it.
        assert_eq!(back.plates().plates[0].id, 1);
        let gz = pr.iter().find(|p| p.dir == PressureDir::GlobalZ).unwrap();
        assert_eq!(gz.plate, 1);
        assert!(close(gz.p, -3500.0));
        assert_eq!(gz.case, back.load_cases()[0].id.0);
        let lz = pr.iter().find(|p| p.dir == PressureDir::LocalZ).unwrap();
        assert_eq!(lz.plate, 1);
        assert!(close(lz.p, 1200.0));
        assert_eq!(back.load_case(LoadCaseId(lz.case)).unwrap().name, "LL");
    }

    #[test]
    fn portal_round_trip() {
        let model = PresetModel::Portal.build_edit();
        let (text, warnings) = export_mgt(&model).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (back, report) = import_mgt(&text).unwrap();
        assert_eq!(report.nodes, model.n_nodes());
        assert_eq!(report.members, model.n_members());
        assert_eq!(sorted_coords(&back), sorted_coords(&model));
        // Member section values survive.
        let mut a: Vec<_> = model
            .members()
            .iter()
            .map(|m| (m.section.area(), m.section.iy(), m.section.E()))
            .collect();
        let mut b: Vec<_> = back
            .members()
            .iter()
            .map(|m| (m.section.area(), m.section.iy(), m.section.E()))
            .collect();
        a.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
        b.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
        for (x, y) in a.iter().zip(&b) {
            assert!(close(x.0, y.0) && close(x.1, y.1) && close(x.2, y.2));
        }
        assert_eq!(back.supports().len(), model.supports().len());
        assert_eq!(back.load_cases().len(), model.load_cases().len());
        let loads: f64 = back
            .nodal_loads_all()
            .iter()
            .map(|(_, l, _)| l.fx + l.fz)
            .sum();
        let loads0: f64 = model
            .nodal_loads_all()
            .iter()
            .map(|(_, l, _)| l.fx + l.fz)
            .sum();
        assert!(close(loads, loads0), "{loads} vs {loads0}");
    }

    #[test]
    fn linear_constraints_counted_in_export_warning() {
        // X1b: linear constraints travel in the extension section
        // (this test used to assert the counted not-exported
        // warning); no warning, exact round trip.
        use crate::boundary::{LinearConstraint, LinearConstraintTerm};
        let mut model = PresetModel::Portal.build_edit();
        let (a, b) = (model.nodes()[0].id.0, model.nodes()[1].id.0);
        model
            .edit_boundary(|d| {
                let id = d.alloc_linear_constraint_id();
                d.linear_constraints.push(LinearConstraint {
                    id,
                    slave_node: b,
                    slave_dof: 2,
                    terms: vec![LinearConstraintTerm {
                        node: a,
                        dof: 2,
                        coeff: 1.5,
                    }],
                    ..Default::default()
                });
            })
            .unwrap();
        let (text, warnings) = export_mgt(&model).unwrap();
        assert!(
            !warnings.iter().any(|w| w.contains("linear constraint")),
            "{warnings:?}"
        );
        assert!(text.contains("*APUS-LINEAR-CONSTRAINT"), "{text}");
        let (back, report) = import_mgt(&text).unwrap();
        let lc = &back.boundary().linear_constraints[0];
        assert_eq!(lc.slave_node, b + 1);
        assert!(close(lc.terms[0].coeff, 1.5));
    }

    #[test]
    fn synthetic_round_trip_with_everything() {
        // Two cases, self weight, uniform + point loads, combination,
        // releases, a plate, beta angle, linked material/section.
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(6.0, 0.0, 0.0).unwrap();
        let n2 = m.add_node(6.0, 4.0, 0.0).unwrap();
        let n3 = m.add_node(0.0, 4.0, 3.0).unwrap();
        let beam = m.add_member(n0, n1).unwrap();
        let col = m.add_member(n1, n2).unwrap();
        let diag = m.add_member(n2, n3).unwrap();
        m.fix_node(n0).unwrap();
        m.set_support(
            n1,
            SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), None, None, None]),
        )
        .unwrap();
        m.set_member_releases(
            beam,
            [
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid,
            ],
        )
        .unwrap();
        m.set_member_releases(diag, [crate::edit_model::EndFixity::Pin; 6])
            .unwrap(); // -> TRUSS
        let ll = m.add_load_case("LL").unwrap();
        m.set_case_self_weight(LoadCaseId(0), true).unwrap();
        m.set_nodal_load(
            n3,
            NodalLoadSpec::new(1000.0, 0.0, -2000.0, 0.0, 300.0, 0.0),
        )
        .unwrap();
        m.set_member_uniform_load(beam, MemberUniformLoad3D::new(0.0, 0.0, -5000.0))
            .unwrap();
        m.set_active_case(ll).unwrap();
        m.add_member_point_load(beam, MemberPointLoad3D::new(0.25, 0.0, 0.0, -9000.0))
            .unwrap();
        let combo = m.add_load_combination("ULS1").unwrap();
        m.set_combination_terms(
            combo,
            vec![
                ComboTerm {
                    case: LoadCaseId(0),
                    factor: 1.35,
                },
                ComboTerm {
                    case: ll,
                    factor: 1.5,
                },
            ],
        )
        .unwrap();
        // Plate on the four nodes.
        let mut plates = m.plates().clone();
        plates.plates.push(EditPlate {
            id: 7,
            nodes: vec![n0.0, n1.0, n2.0, n3.0],
            thickness: 0.25,
            material: None,
            kind: Default::default(),
            edge_releases: [false; 4],
        });
        plates.next_id = 8;
        m.set_plates(plates).unwrap();
        let _ = col;

        let (text, warnings) = export_mgt(&m).unwrap();
        // The unlinked plate exports with the synthesised
        // MAT-AUTO-PLATE solver defaults, counted (EXT2 audit #3);
        // nothing else is lost for this model.
        assert_eq!(warnings.len(), 1, "{warnings:?}\n{text}");
        assert!(warnings[0].contains("MAT-AUTO-PLATE"), "{warnings:?}");
        let (back, report) = import_mgt(&text).unwrap();
        assert_eq!(report.nodes, 4);
        assert_eq!(report.members, 3);
        assert_eq!(report.plates, 1);
        assert_eq!(report.load_cases, 2);
        assert_eq!(report.combinations, 1);
        assert!(back.load_cases()[0].self_weight);
        assert_eq!(back.combinations()[0].terms.len(), 2);
        assert!(close(back.combinations()[0].terms[0].factor, 1.35));
        assert!(close(back.combinations()[0].terms[1].factor, 1.5));
        // Truss member keeps full releases; beam keeps partial releases.
        let truss = back
            .members()
            .iter()
            .find(|x| x.releases.iter().all(|r| r.is_pin()))
            .expect("truss member");
        assert_eq!(truss.node_i.0, n2.0 + 1);
        assert!(back.members().iter().any(|x| x.releases
            == [
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid
            ]));
        // Loads: uniform qz and point fz at xi=0.25.
        assert!(
            back.member_uniform_loads_all()
                .iter()
                .any(|(_, q, _)| close(q.qz, -5000.0))
        );
        assert!(
            back.member_point_loads_all()
                .iter()
                .any(|(_, p, _)| close(p.xi, 0.25) && close(p.fz, -9000.0))
        );
        assert!(close(back.plates().plates[0].thickness, 0.25));
        // Second export is stable (idempotent dialect).
        let (text2, _) = export_mgt(&back).unwrap();
        let (back2, _) = import_mgt(&text2).unwrap();
        assert_eq!(sorted_coords(&back2), sorted_coords(&back));
        assert_eq!(back2.n_members(), 3);
    }

    #[test]
    fn parser_tolerance_and_units() {
        let text = "\
; a comment
*unit
   kn, mm, kj, c
*Node
   1, 0, 0, 0
   2, 4000, 0, 3000   ; inline comment
*material
   1, steel, Q355, 0, 0.3, 0, 7850, 0, 0
*section
   1, value, SEC1
   10000, 0, 0, 1e6, 2e8, 1e8, 300, 200
*element
   1, beam, 1, 1, 1, 2, 0
*constraint
   1, 111111,
*stldcase
   DL, DEAD,
*use-stld, DL
*conload
   2, 10, 0, -20, 0, 0, 0,
*unknown-section
   1, 2, 3
";
        let (m, report) = import_mgt(text).unwrap();
        assert_eq!(report.nodes, 2);
        let n2 = m.node(NodeId(2)).unwrap();
        assert!(close(n2.x, 4.0) && close(n2.z, 3.0));
        let member = &m.members()[0];
        assert!(close(member.section.area(), 0.01));
        assert!(close(member.section.iy(), 2e-4));
        assert!(close(member.section.E(), 206.0e9)); // Q355 from DB
        let load = &m.nodal_loads_all()[0].1;
        assert!(close(load.fx, 10_000.0) && close(load.fz, -20_000.0));
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("UNKNOWN-SECTION"))
        );
    }

    #[test]
    fn malformed_input_errors() {
        assert!(import_mgt("*NODE\n  x, 0, 0, 0\n").is_err());
        assert!(import_mgt("*ELEMENT\n 1, BEAM, 1, 1, 1, 2, 0\n").is_err()); // no nodes
        let bad_sec = "*NODE\n1,0,0,0\n2,1,0,0\n*MATERIAL\n1,USER,M,2e11,0.3,1e-5,7850,8e10,0\n*ELEMENT\n1,BEAM,1,9,1,2,0\n";
        assert!(import_mgt(bad_sec).is_err());
    }

    #[test]
    fn shell_append_overrides_support_and_load() {
        // MCT shell semantics: export, append commands, re-import.
        let model = PresetModel::Portal.build_edit();
        let (mut text, _) = export_mgt(&model).unwrap();
        text.push_str(
            "*CONSTRAINT\n   1, 000000, \n*USE-STLD, DL\n*CONLOAD\n   2, 12345, 0, 0, 0, 0, 0, \n",
        );
        let (back, report) = import_mgt(&text).unwrap();
        // Node 1 (file id) support cleared by the later record.
        assert!(back.support(NodeId(1)).is_none() || back.support(NodeId(1)).unwrap().is_free());
        assert!(
            back.nodal_loads_all()
                .iter()
                .any(|(id, l, _)| id.0 == 2 && close(l.fx, 12345.0))
        );
    }

    #[test]
    fn merge_renumbers_and_appends() {
        let mut dst = PresetModel::Portal.build_edit();
        let (n0, m0, c0) = (dst.n_nodes(), dst.n_members(), dst.load_cases().len());
        let src = PresetModel::Portal.build_edit();
        let report = merge_models(&mut dst, &src);
        assert_eq!(dst.n_nodes(), n0 * 2);
        assert_eq!(dst.n_members(), m0 * 2);
        assert_eq!(dst.load_cases().len(), c0 * 2);
        assert_eq!(report.nodes, n0);
        // No duplicate node/member ids.
        let mut ids: Vec<u32> = dst.nodes().iter().map(|n| n.id.0).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), dst.n_nodes());
        let mut mids: Vec<u32> = dst.members().iter().map(|m| m.id.0).collect();
        mids.sort();
        mids.dedup();
        assert_eq!(mids.len(), dst.n_members());
        // Renamed duplicate case.
        assert!(dst.load_cases().iter().any(|c| c.name.contains("IMP")));
    }
    /// Synthetic fixture mirroring the real Civil NX 9.6.5 record
    /// shapes (KN/M, GBK sample): every calibrated format at once.
    const REAL_MCT: &str = "\
*VERSION
   9.6.5
*UNIT    ; Unit System
   KN   , M, KJ, C
*PROJINFO
   USER=SYNTHETIC
*NODE
   1, 0, 0, 0
   2, 4, 0, 0
   3, 4, 0, 3
   4, 0, 0, 3
   5, 4, 4, 0
*MATERIAL
   1, STEEL, Q235, 60, 0, , C, NO, 0.02, 1, GB50017-17(S), , Q235, NO, 2.06e+08
   2, CONC , C30 , 0, 0, , C, NO, 0.05, 1, GB/T10(RC), , C30, NO, 2.9791e+07
   3, USER , U1  , 0, 0, , C, NO, 0, 2, 2.0e+08, 0.3, 1.2e-05, 76.982, 0
*MATL-COLOR
   1, 131, 131, 131, 178, 178, 178, 131, 131, 131, NO, 0.5
*SECTION
   1, DBUSER, HW 100x100x6/8, CC, 0, 0, 0, 0, 0, 0, YES, NO, H, 1, GB-YB05, HW 100x100x6/8
   2, DBUSER, P 50x3, CC, 0, 0, 0, 0, 0, 0, YES, NO, P, 1, GB-YB05, P 50x3
   3, DBUSER, C 10.0, CC, 0, 0, 0, 0, 0, 0, YES, NO, C, 1, GB-YB05, C 10.0
*DGN-SECT
   1, DBUSER, HW 100x100x6/8, CC, 0, 0, 0, 0, 0, 0, YES, NO, H, 1, GB-YB05, HW 100x100x6/8
*THICKNESS
   1, VALUE, 1, YES, 0.12, 0, NO, 0, 0
*ELEMENT
   1, BEAM , 1, 1, 1, 2, 0, 7
   2, BEAM , 1, 3, 2, 3, 0, 0
   3, TRUSS, 1, 2, 3, 4, 0, 0
   4, PLATE, 2, 1, 1, 2, 5, 0, 3, 0
*GROUP
   G1, , , 0
*STLDCASE
   SW, D,
   DL, D,
   LL, L,
*CONSTRAINT
   1 5, 111000,
   4, 001000,
*FRAME-RLS
   1, NO, 100011, 0, 0, 0, 0, 0, 0
   000100, 0, 0, 0, 0, 0, 0,
*USE-STLD, SW
*SELFWEIGHT
   0, 0, -1.1,
*USE-STLD, DL
*PRESSURE
   4, PRES, PLATE, FACE, GZ, 0, 0, 0, NO, -2, 0, 0, 0, 0, ,0
*USE-STLD, LL
*CONLOAD
   3, 0, 0, -5, 0, 0, 0, ,
*BEAMLOAD
   1, BEAM, UNILOAD, GZ, NO, NO, LY, , , , 0, -5, 1, -5, 0, 0, 0, 0, , NO, 0, 0, NO,
   2, BEAM, UNILOAD, GZ, NO, NO, LY, , , , 0, -4, 1, -6, 0, 0, 0, 0, , NO, 0, 0, NO,
   2, BEAM, CONLOAD, GZ, NO, NO, LY, , , , 0.25, -10, 0.25, -10, 0, 0, 0, 0, , NO, 0, 0, NO,
*PNLOADTYPE
   NAME=PL1, POINT,
*LOADCOMB
   NAME=ULS, GEN, ACTIVE, 0, 0, , 0, 0, 0, 1
   ST, SW, 1.3, ST, DL, 1.3, ST, LL, 1.5
*UNKNOWN-X
   1, 2, 3
*ENDDATA
";

    fn coverage_of<'a>(report: &'a ImportReport, section: &str) -> &'a SectionCoverage {
        report
            .coverage
            .iter()
            .find(|c| c.section == section)
            .unwrap_or_else(|| panic!("no coverage for {section}: {:?}", report.summary_lines()))
    }

    #[test]
    fn spring_export_warns_and_import_j_values_warn() {
        // X1b: semi-rigid springs export as the real two-line
        // FRAME-RLS record with values (partial, warned); import
        // reads flagged positive values as springs, J end included.
        use crate::edit_model::EndFixity;
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(4.0, 0.0, 0.0).unwrap();
        let mem = m.add_member(a, b).unwrap();
        let mut fix = [EndFixity::Rigid; 6];
        fix[1] = EndFixity::Spring(2.0e7);
        fix[2] = EndFixity::Pin;
        m.set_member_releases(mem, fix).unwrap();
        let (text, warnings) = export_mgt(&m).unwrap();
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("FRAME-RLS") && w.contains("partial")),
            "{warnings:?}"
        );
        assert!(text.contains("YES, 0000110"), "{text}");
        assert!(text.contains("2e7"), "{text}");
        let (back, report) = import_mgt(&text).unwrap();
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("semi-rigid stiffness")),
            "{:?}",
            report.warnings
        );
        assert!(close(
            back.members()[0].releases[1].spring_stiffness(),
            2.0e7
        ));
        assert!(back.members()[0].releases[2].is_pin());
        // Import: bVALUE YES with a J-end value on a flagged DOF.
        let text = REAL_MCT.replace(
            "   1, NO, 100011, 0, 0, 0, 0, 0, 0\n   000100, 0, 0, 0, 0, 0, 0,",
            "   1, YES, 1000110, 0, 0, 0, 0, 0, 0, 0\n   0000100, 0, 0, 0, 0, 12345, 0, 0,",
        );
        assert_ne!(text, REAL_MCT);
        let (back, report) = import_mgt(&text).unwrap();
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("semi-rigid stiffness")),
            "{:?}",
            report.warnings
        );
        // J-end ry (index 4) is a spring; I-end pins per FLAG_I.
        assert!(close(
            back.members()[0].releases[4].spring_stiffness(),
            12345.0e3 // KN/M file units
        ));
        assert!(back.members()[0].releases[1].is_pin());
        // Negative value degrades to pin with a warning; unflagged
        // nonzero value is ignored (rigid) with a warning.
        let text = REAL_MCT.replace(
            "   1, NO, 100011, 0, 0, 0, 0, 0, 0\n   000100, 0, 0, 0, 0, 0, 0,",
            "   1, YES, 0000100, 0, 0, 0, 0, -5, 0, 0\n   0000000, 0, 0, 0, 777, 0, 0, 0,",
        );
        let (back, report) = import_mgt(&text).unwrap();
        assert!(back.members()[0].releases[1].is_pin());
        assert!(back.members()[0].releases[3].is_rigid());
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("negative FRAME-RLS")),
            "{:?}",
            report.warnings
        );
        assert!(
            report.warnings.iter().any(|w| w.contains("unflagged DOF")),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn json_frls_values_transcribed() {
        // X1b: JSON bVALUE / VALUE_I / VALUE_J reach the importer
        // (previously hardcoded NO / zeros — silent loss).
        let json = r#"{"DBG":{
            "UNIT":{"1":{"FORCE":"N","DIST":"M","HEAT":"KJ","TEMPER":"C"}},
            "NODE":{"1":{"X":0,"Y":0,"Z":0},"2":{"X":4,"Y":0,"Z":0}},
            "MATL":{"1":{"TYPE":"STEEL","NAME":"Q235","PARAM":[{"P_TYPE":1,"STANDARD":"GB50017-17(S)","CODE":"","DB":"Q235","bELAST":false,"ELAST":206000000.0}]}},
            "SECT":{"1":{"SECTTYPE":"DBUSER","SECT_NAME":"HW 100x100x6/8","SECT_BEFORE":{"SHAPE":"H","SECT_I":{"DB_NAME":"GB-YB05","SECT_NAME":"HW 100x100x6/8"}}}},
            "ELEM":{"1":{"TYPE":"BEAM","MATL":1,"SECT":1,"NODE":[1,2,0,0,0,0,0,0],"ANGLE":0}},
            "FRLS":{"1":{"ITEMS":[{"bVALUE":true,
                "FLAG_I":"0000100","VALUE_I":[0,0,0,0,3000000,0,0],
                "FLAG_J":"0000000","VALUE_J":[0,0,0,0,0,0,0]}]}}}}"#;
        let (m, report) = import_civil_json(json).unwrap();
        assert!(close(m.members()[0].releases[1].spring_stiffness(), 3.0e6));
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("semi-rigid stiffness")),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn real_civil_nx_mct_calibration() {
        let (m, report) = import_mgt(REAL_MCT).unwrap();
        assert_eq!(
            (report.nodes, report.members, report.plates),
            (5, 3, 1),
            "{:?}",
            report.summary_lines()
        );
        assert_eq!((report.materials, report.sections), (3, 3));
        assert_eq!((report.load_cases, report.combinations), (3, 1));
        // Materials: ELAST last in DATA1 type 1 (kN/m² → Pa); type 2.
        let q235 = m.materials().iter().find(|x| x.name == "Q235").unwrap();
        assert!(close(q235.e, 2.06e11), "{}", q235.e);
        assert!(close(q235.density, 7850.0));
        let c30 = m.materials().iter().find(|x| x.name == "C30").unwrap();
        assert!(close(c30.e, 2.9791e10), "{}", c30.e);
        let u1 = m.materials().iter().find(|x| x.name == "U1").unwrap();
        assert!(close(u1.e, 2.0e11) && (u1.density - 7850.0).abs() < 1.0);
        // DB sections resolved by Civil name.
        let shapes: Vec<String> = m
            .sections()
            .iter()
            .map(|x| format!("{:?}", x.shape))
            .collect();
        assert!(
            shapes
                .iter()
                .any(|x| x.contains("GbH") && x.contains("HW100X100X6X8")),
            "{shapes:?}"
        );
        assert!(
            shapes
                .iter()
                .any(|x| x.contains("GbChannel") && x.contains("\"[10\"")),
            "{shapes:?}"
        );
        assert!(shapes.iter().any(|x| x.contains("Pipe")), "{shapes:?}");
        // Angle/sub fields are not nodes; plate triangle keeps 3 nodes.
        let beam1 = m.members().iter().find(|x| x.id.0 == 1).unwrap();
        assert_eq!((beam1.node_i.0, beam1.node_j.0), (1, 2));
        assert_eq!(m.plates().plates[0].nodes, vec![1, 2, 5]);
        assert!(close(m.plates().plates[0].thickness, 0.12));
        // Space-separated constraint node list.
        assert!(m.support(NodeId(1)).is_some() && m.support(NodeId(5)).is_some());
        assert!(m.support(NodeId(4)).is_some());
        // FRAME-RLS: My/Mz at I, Mx at J; translational Fx warned.
        assert_eq!(
            beam1.releases,
            [
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid
            ]
        );
        assert!(report.warnings.iter().any(|w| w.contains("translational")));
        // L1: self-weight factor -1.1 imported as factor 1.1 along -Z.
        assert!(m.load_cases()[0].self_weight);
        assert!(close(m.load_cases()[0].self_weight_factor, 1.1));
        assert_eq!(m.load_cases()[0].self_weight_dir, [0.0, 0.0, -1.0]);
        // Pressure: -2 kN/m² global Z on plate 4 in DL.
        let pr = &m.plates().pressures;
        assert_eq!(pr.len(), 1);
        assert!(close(pr[0].p, -2000.0) && pr[0].dir == PressureDir::GlobalZ);
        assert_eq!(pr[0].case, m.load_cases()[1].id.0);
        // Beam loads: uniform GZ → qz, trapezoid mean, point load.
        let uniform = m.member_uniform_loads_all();
        assert!(
            uniform
                .iter()
                .any(|(id, q, _)| id.0 == 1 && close(q.qz, -5000.0))
        );
        assert!(
            uniform
                .iter()
                .any(|(id, q, _)| id.0 == 2 && close(q.qz, -5000.0))
        );
        assert!(report.warnings.iter().any(|w| w.contains("trapezoidal")));
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("global-direction"))
        );
        let point = m.member_point_loads_all();
        assert!(
            point
                .iter()
                .any(|(id, p, _)| id.0 == 2 && close(p.xi, 0.25) && close(p.fz, -10_000.0))
        );
        // Combination: NAME= header + three triples on one line.
        assert_eq!(m.combinations()[0].name, "ULS");
        assert_eq!(m.combinations()[0].terms.len(), 3);
        assert!(close(m.combinations()[0].terms[2].factor, 1.5));
        // Coverage classification.
        assert_eq!(
            coverage_of(&report, "NODE").status,
            CoverageStatus::Imported
        );
        assert_eq!(coverage_of(&report, "NODE").records, 5);
        assert_eq!(coverage_of(&report, "ELEMENT").records, 4);
        assert_eq!(coverage_of(&report, "FRAME-RLS").records, 2);
        assert_eq!(
            coverage_of(&report, "FRAME-RLS").status,
            CoverageStatus::Partial
        );
        assert_eq!(
            coverage_of(&report, "GROUP").status,
            CoverageStatus::SkippedMetadata
        );
        assert_eq!(
            coverage_of(&report, "MATL-COLOR").status,
            CoverageStatus::SkippedMetadata
        );
        assert_eq!(
            coverage_of(&report, "DGN-SECT").status,
            CoverageStatus::Partial
        );
        assert_eq!(
            coverage_of(&report, "PNLOADTYPE").status,
            CoverageStatus::Partial
        );
        assert_eq!(
            coverage_of(&report, "BEAMLOAD").status,
            CoverageStatus::Partial
        );
        // L1: factor x direction fully imported.
        assert_eq!(
            coverage_of(&report, "SELFWEIGHT").status,
            CoverageStatus::Imported
        );
        assert_eq!(
            coverage_of(&report, "UNKNOWN-X").status,
            CoverageStatus::SkippedUnsupported
        );
        assert!(report.warnings.iter().any(|w| w.contains("UNKNOWN-X")));
    }

    #[test]
    fn gbk_bytes_decode_and_import() {
        let text = REAL_MCT.replace("SW", "自重");
        let (bytes, _, had_errors) = encoding_rs::GBK.encode(&text);
        assert!(!had_errors);
        let (decoded, label) = decode_text_bytes(&bytes);
        assert_eq!(label, "GBK");
        assert!(decoded.contains("自重"));
        let (m, report) = import_mgt_bytes(&bytes).unwrap();
        assert_eq!(m.load_cases()[0].name, "自重");
        assert!(m.load_cases()[0].self_weight);
        assert!(report.warnings.iter().any(|w| w.contains("GBK")));
        // UTF-8 BOM and plain UTF-8 stay UTF-8.
        assert_eq!(decode_text_bytes("\u{feff}*NODE".as_bytes()).1, "UTF-8");
        assert_eq!(decode_text_bytes("*NODE".as_bytes()).1, "UTF-8");
    }

    #[test]
    fn unknown_db_section_skips_then_element_fails_clearly() {
        let base = "\
*UNIT
   KN, M, KJ, C
*NODE
   1, 0, 0, 0
   2, 1, 0, 0
*MATERIAL
   1, STEEL, Q235, 60, 0, , C, NO, 0.02, 1, GB50017-17(S), , Q235, NO, 2.06e+08
*SECTION
   9, DBUSER, XX 999x999, CC, 0, 0, 0, 0, 0, 0, YES, NO, H, 1, GB-YB05, XX 999x999
";
        let (_, report) = import_mgt(base).unwrap();
        assert!(report.warnings.iter().any(|w| w.contains("XX 999x999")));
        let with_elem = format!("{base}*ELEMENT\n   1, BEAM, 1, 9, 1, 2, 0, 0\n");
        let err = import_mgt(&with_elem).unwrap_err();
        assert!(err.contains("undefined section 9"), "{err}");
        // Name normalisation units.
        assert!(resolve_db_section("HW 100x100x6/8").is_some());
        assert!(resolve_db_section("C 10.0").is_some());
        assert!(matches!(
            resolve_db_section("P 50x3"),
            Some(SectionShape::User(UserShape::Pipe { d, t }))
                if close(d, 0.05) && close(t, 0.003)
        ));
        assert!(resolve_db_section("XX 999").is_none());
    }

    #[test]
    fn civil_json_dbg_import() {
        // Synthetic DBG fixture mirroring the 9.6.5 sample shapes.
        let text = r#"{"DBG":{
          "UNIT":{"1":{"FORCE":"KN","DIST":"M","HEAT":"KJ","TEMPER":"C"}},
          "NODE":{"1":{"X":0,"Y":0,"Z":0},"2":{"X":4,"Y":0,"Z":0},"3":{"X":4,"Y":4,"Z":0},"4":{"X":0,"Y":4,"Z":0}},
          "MATL":{"1":{"TYPE":"STEEL","NAME":"Q235","PARAM":[{"P_TYPE":1,"STANDARD":"GB50017-17(S)","CODE":"","DB":"Q235","bELAST":false,"ELAST":206000000.0}]},
                  "2":{"TYPE":"CONC","NAME":"C30","PARAM":[{"P_TYPE":1,"STANDARD":"GB/T10(RC)","CODE":"","DB":"C30","bELAST":false,"ELAST":29791000.0}]}},
          "SECT":{"1":{"SECTTYPE":"DBUSER","SECT_NAME":"HW 100x100x6/8","SECT_BEFORE":{"SHAPE":"H","SECT_I":{"DB_NAME":"GB-YB05","SECT_NAME":"HW 100x100x6/8"}}}},
          "THIK":{"1":{"NAME":"1","TYPE":"VALUE","T_IN":0.12,"T_OUT":0}},
          "ELEM":{"1":{"TYPE":"BEAM","MATL":1,"SECT":1,"NODE":[1,2,0,0,0,0,0,0],"ANGLE":0},
                  "2":{"TYPE":"PLATE","MATL":2,"SECT":1,"NODE":[1,2,3,4,0,0,0,0],"ANGLE":0}},
          "CONS":{"1":{"ITEMS":[{"ID":1,"GROUP_NAME":"","CONSTRAINT":"1110000"}]}},
          "FRLS":{"1":{"ITEMS":[{"ID":1,"FLAG_I":"0000110","FLAG_J":"0000000"}]}},
          "STLD":{"1":{"NO":1,"NAME":"SW","TYPE":"D"},"2":{"NO":2,"NAME":"DL","TYPE":"D"},"3":{"NO":3,"NAME":"LL","TYPE":"L"}},
          "BODF":{"1":{"LCNAME":"SW","FV":[0,0,-1.1]}},
          "CNLD":{"3":{"ITEMS":[{"LCNAME":"LL","FX":0,"FY":0,"FZ":-5,"MX":0,"MY":0,"MZ":0}]}},
          "BMLD":{"1":{"ITEMS":[{"LCNAME":"LL","TYPE":"UNILOAD","DIRECTION":"GZ","D":[0,1,0,0],"P":[-5,-5,0,0]}]}},
          "PRES":{"2":{"ITEMS":[{"LCNAME":"DL","DIRECTION":"GZ","FORCES":[-2,0,0,0,0]}]}},
          "LCOM-GEN":{"2":{"NO":1,"NAME":"ULS","ACTIVE":"ACTIVE","vCOMB":[{"ANAL":"ST","LCNAME":"SW","FACTOR":1.3},{"ANAL":"ST","LCNAME":"LL","FACTOR":1.5}]}},
          "GRUP":{"1":{"NAME":"G1"}},
          "NPLN":{},
          "ZZZZ":{"1":{"X":1}}
        }}"#;
        let (m, report) = import_civil_json(text).unwrap();
        assert_eq!((report.nodes, report.members, report.plates), (4, 1, 1));
        assert_eq!((report.load_cases, report.combinations), (3, 1));
        assert!(close(m.materials()[0].e, 2.06e11));
        assert_eq!(
            m.members()[0].releases,
            [
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Pin,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid,
                crate::edit_model::EndFixity::Rigid
            ]
        );
        assert!(m.support(NodeId(1)).is_some());
        assert!(m.load_cases()[0].self_weight);
        assert!(close(m.plates().plates[0].thickness, 0.12));
        assert_eq!(m.plates().pressures.len(), 1);
        assert!(close(m.plates().pressures[0].p, -2000.0));
        assert!(
            m.member_uniform_loads_all()
                .iter()
                .any(|(_, q, _)| close(q.qz, -5000.0))
        );
        assert_eq!(m.combinations()[0].terms.len(), 2);
        // Every JSON key classified.
        assert_eq!(report.coverage.len(), 17);
        assert_eq!(
            coverage_of(&report, "NODE").status,
            CoverageStatus::Imported
        );
        assert_eq!(coverage_of(&report, "GRUP").status, CoverageStatus::Partial);
        assert_eq!(
            coverage_of(&report, "NPLN").status,
            CoverageStatus::SkippedMetadata
        );
        assert_eq!(
            coverage_of(&report, "ZZZZ").status,
            CoverageStatus::SkippedUnsupported
        );
        assert!(import_civil_json("{}").is_err());
        assert!(import_civil_json("not json").is_err());
    }

    /// EXT2 round-trip benchmark: synthetic model -> MIDAS JSON ->
    /// `import_civil_json`, core data field-equal (nodes, elements,
    /// materials, sections, loads, combinations).  Export numbering
    /// is id+1 and import keeps file numbers, as in MGT.
    #[test]
    fn midas_json_export_round_trip() {
        use crate::edit_model::EndFixity;
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(6.0, 0.0, 0.0).unwrap();
        let n2 = m.add_node(6.0, 4.0, 0.0).unwrap();
        let n3 = m.add_node(0.0, 4.0, 3.0).unwrap();
        let beam = m.add_member(n0, n1).unwrap();
        let col = m.add_member(n1, n2).unwrap();
        let diag = m.add_member(n2, n3).unwrap();
        // Linked library material (light density: MASS must win over
        // the DEN heuristic) + section on the beam.
        let mut mat = MaterialProp::user(MaterialId(0), "TIMBER-X", 1.1e10, 0.35, 500.0);
        mat.alpha = 5.0e-6;
        let mat = m.add_material(mat).unwrap();
        let sec = m
            .add_section(
                "RECT-X",
                SectionShape::Value(ValueSection {
                    area: 0.02,
                    iy: 2.0e-4,
                    iz: 1.0e-4,
                    j: 3.0e-6,
                    depth: 0.4,
                    width: 0.2,
                    asy: 0.016,
                    asz: 0.012,
                }),
            )
            .unwrap();
        m.assign_properties(&[beam], Some(mat), Some(sec)).unwrap();
        m.fix_node(n0).unwrap();
        m.set_support(
            n1,
            SupportSpec::custom([Some(0.0), Some(0.0), Some(0.0), None, None, None]),
        )
        .unwrap();
        m.set_member_releases(
            beam,
            [
                EndFixity::Rigid,
                EndFixity::Pin,
                EndFixity::Pin,
                EndFixity::Rigid,
                EndFixity::Rigid,
                EndFixity::Rigid,
            ],
        )
        .unwrap();
        m.set_member_releases(diag, [EndFixity::Pin; 6]).unwrap();
        // Semi-rigid spring on the column (FRLS bVALUE values).
        let mut fix = [EndFixity::Rigid; 6];
        fix[1] = EndFixity::Spring(2.5e7);
        m.set_member_releases(col, fix).unwrap();
        let ll = m.add_load_case("LL").unwrap();
        m.set_case_self_weight(LoadCaseId(0), true).unwrap();
        m.set_nodal_load(
            n3,
            NodalLoadSpec::new(1000.0, 0.0, -2000.0, 0.0, 300.0, 0.0),
        )
        .unwrap();
        m.set_member_uniform_load(beam, MemberUniformLoad3D::new(0.0, 0.0, -5000.0))
            .unwrap();
        m.set_active_case(ll).unwrap();
        m.add_member_point_load(beam, MemberPointLoad3D::new(0.25, 0.0, 0.0, -9000.0))
            .unwrap();
        let combo = m.add_load_combination("ULS1").unwrap();
        m.set_combination_terms(
            combo,
            vec![
                ComboTerm {
                    case: LoadCaseId(0),
                    factor: 1.35,
                },
                ComboTerm {
                    case: ll,
                    factor: 1.5,
                },
            ],
        )
        .unwrap();
        let mut plates = m.plates().clone();
        plates.plates.push(EditPlate {
            id: 7,
            nodes: vec![n0.0, n1.0, n2.0, n3.0],
            thickness: 0.25,
            material: None,
            kind: Default::default(),
            edge_releases: [false; 4],
        });
        plates.next_id = 8;
        plates.pressures.push(PlatePressure {
            plate: 7,
            case: ll.0,
            p: -3500.0,
            dir: PressureDir::GlobalZ,
        });
        m.set_plates(plates).unwrap();

        let (text, warnings) = export_midas_json(&m).unwrap();
        // Partial label; the linked section is VALUE-shaped, so
        // no profile-geometry loss to count (0.19b caliber).
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("partial") && w.contains("Civil NX is unverified")),
            "{warnings:?}"
        );
        assert!(
            !warnings.iter().any(|w| w.contains("VALUE stiffness only")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("semi-rigid")),
            "{warnings:?}"
        );
        // Shape: DBG wrapper, KN/M, the 14 keys + PJCF/STYP.
        let root: serde_json::Value = serde_json::from_str(&text).unwrap();
        let dbg = root.get("DBG").unwrap().as_object().unwrap();
        for key in JSON_IMPORTED.iter().chain(["PJCF", "STYP"].iter()) {
            assert!(dbg.contains_key(*key), "missing {key}");
        }
        assert_eq!(dbg.len(), 16);
        assert_eq!(dbg["UNIT"]["1"]["FORCE"], "KN");
        assert_eq!(dbg["SECT"]["1"]["SECTTYPE"], "VALUE");
        assert_eq!(dbg["ELEM"]["3"]["TYPE"], "TRUSS");

        let (back, report) = import_civil_json(&text).unwrap();
        assert_eq!(
            (report.nodes, report.members, report.plates),
            (4, 3, 1),
            "{:?}",
            report.warnings
        );
        assert_eq!((report.load_cases, report.combinations), (2, 1));
        assert_eq!(sorted_coords(&back), sorted_coords(&m));
        // Material fields exact (incl. light density via MASS).
        let bm = back
            .materials()
            .iter()
            .find(|x| x.name == "TIMBER-X")
            .unwrap();
        assert!(close(bm.e, 1.1e10) && close(bm.nu, 0.35));
        assert!(close(bm.alpha, 5.0e-6) && close(bm.density, 500.0));
        // Section values exact.
        let bs = back.sections().iter().find(|x| x.name == "RECT-X").unwrap();
        assert!(close(bs.values.area, 0.02) && close(bs.values.iy, 2.0e-4));
        assert!(close(bs.values.iz, 1.0e-4) && close(bs.values.j, 3.0e-6));
        assert!(close(bs.values.asy, 0.016) && close(bs.values.asz, 0.012));
        assert!(close(bs.values.depth, 0.4) && close(bs.values.width, 0.2));
        // Supports + releases (pin, truss, semi-rigid spring).
        assert_eq!(back.supports().len(), 2);
        assert!(back.members().iter().any(|x| x.releases
            == [
                EndFixity::Rigid,
                EndFixity::Pin,
                EndFixity::Pin,
                EndFixity::Rigid,
                EndFixity::Rigid,
                EndFixity::Rigid
            ]));
        assert!(
            back.members()
                .iter()
                .any(|x| x.releases.iter().all(|r| r.is_pin()))
        );
        let spring = back
            .members()
            .iter()
            .find(|x| x.releases.iter().any(|r| r.is_spring()))
            .expect("semi-rigid spring member");
        assert!(close(spring.releases[1].spring_stiffness(), 2.5e7));
        // Loads + combination + plate pressure.
        assert!(back.load_cases()[0].self_weight);
        let nl = &back.nodal_loads_all()[0].1;
        assert!(close(nl.fx, 1000.0) && close(nl.fz, -2000.0) && close(nl.my, 300.0));
        assert!(
            back.member_uniform_loads_all()
                .iter()
                .any(|(_, q, _)| close(q.qz, -5000.0))
        );
        assert!(
            back.member_point_loads_all()
                .iter()
                .any(|(_, p, _)| close(p.xi, 0.25) && close(p.fz, -9000.0))
        );
        assert_eq!(back.combinations()[0].name, "ULS1");
        assert!(close(back.combinations()[0].terms[0].factor, 1.35));
        assert!(close(back.combinations()[0].terms[1].factor, 1.5));
        assert!(close(back.plates().plates[0].thickness, 0.25));
        assert_eq!(back.plates().pressures.len(), 1);
        assert!(close(back.plates().pressures[0].p, -3500.0));
        // Coverage: every exported key classified imported/metadata.
        assert_eq!(report.coverage.len(), 16);
        assert!(
            report
                .coverage
                .iter()
                .all(|c| c.status != CoverageStatus::SkippedUnsupported),
            "{:?}",
            report.coverage
        );
    }

    /// EXT2: a model imported from a synthetic DBG fixture (sample
    /// shapes: DBUSER section, P_TYPE 1 materials) exports to JSON
    /// and re-imports with the same core data.
    #[test]
    fn midas_json_export_of_imported_dbg_fixture() {
        let text = r#"{"DBG":{
          "UNIT":{"1":{"FORCE":"KN","DIST":"M","HEAT":"KJ","TEMPER":"C"}},
          "NODE":{"1":{"X":0,"Y":0,"Z":0},"2":{"X":4,"Y":0,"Z":0},"3":{"X":4,"Y":4,"Z":0},"4":{"X":0,"Y":4,"Z":0}},
          "MATL":{"1":{"TYPE":"STEEL","NAME":"Q235","PARAM":[{"P_TYPE":1,"STANDARD":"GB50017-17(S)","CODE":"","DB":"Q235","bELAST":false,"ELAST":206000000.0}]},
                  "2":{"TYPE":"CONC","NAME":"C30","PARAM":[{"P_TYPE":1,"STANDARD":"GB/T10(RC)","CODE":"","DB":"C30","bELAST":false,"ELAST":29791000.0}]}},
          "SECT":{"1":{"SECTTYPE":"DBUSER","SECT_NAME":"HW 100x100x6/8","SECT_BEFORE":{"SHAPE":"H","SECT_I":{"DB_NAME":"GB-YB05","SECT_NAME":"HW 100x100x6/8"}}}},
          "THIK":{"1":{"NAME":"1","TYPE":"VALUE","T_IN":0.12,"T_OUT":0}},
          "ELEM":{"1":{"TYPE":"BEAM","MATL":1,"SECT":1,"NODE":[1,2,0,0,0,0,0,0],"ANGLE":0},
                  "2":{"TYPE":"PLATE","MATL":2,"SECT":1,"NODE":[1,2,3,4,0,0,0,0],"ANGLE":0}},
          "CONS":{"1":{"ITEMS":[{"ID":1,"GROUP_NAME":"","CONSTRAINT":"1110000"}]}},
          "FRLS":{"1":{"ITEMS":[{"ID":1,"FLAG_I":"0000110","FLAG_J":"0000000"}]}},
          "STLD":{"1":{"NO":1,"NAME":"SW","TYPE":"D"},"2":{"NO":2,"NAME":"DL","TYPE":"D"},"3":{"NO":3,"NAME":"LL","TYPE":"L"}},
          "BODF":{"1":{"LCNAME":"SW","FV":[0,0,-1.1]}},
          "CNLD":{"3":{"ITEMS":[{"LCNAME":"LL","FX":0,"FY":0,"FZ":-5,"MX":0,"MY":0,"MZ":0}]}},
          "BMLD":{"1":{"ITEMS":[{"LCNAME":"LL","TYPE":"UNILOAD","DIRECTION":"GZ","D":[0,1,0,0],"P":[-5,-5,0,0]}]}},
          "PRES":{"2":{"ITEMS":[{"LCNAME":"DL","DIRECTION":"GZ","FORCES":[-2,0,0,0,0]}]}},
          "LCOM-GEN":{"2":{"NO":1,"NAME":"ULS","ACTIVE":"ACTIVE","vCOMB":[{"ANAL":"ST","LCNAME":"SW","FACTOR":1.3},{"ANAL":"ST","LCNAME":"LL","FACTOR":1.5}]}}
        }}"#;
        let (m, _) = import_civil_json(text).unwrap();
        let (out, warnings) = export_midas_json(&m).unwrap();
        // Grade/strength loss is counted, never silent.
        assert!(
            warnings.iter().any(|w| w.contains("standard/grade")),
            "{warnings:?}"
        );
        let (back, report) = import_civil_json(&out).unwrap();
        assert_eq!((report.nodes, report.members, report.plates), (4, 1, 1));
        assert_eq!((report.load_cases, report.combinations), (3, 1));
        assert_eq!(sorted_coords(&back), sorted_coords(&m));
        assert!(close(back.materials()[0].e, m.materials()[0].e));
        assert!(close(back.materials()[0].density, m.materials()[0].density));
        assert!(close(
            back.sections()[0].values.area,
            m.sections()[0].values.area
        ));
        assert!(close(
            back.sections()[0].values.iy,
            m.sections()[0].values.iy
        ));
        assert_eq!(back.members()[0].releases, m.members()[0].releases);
        assert!(back.load_cases()[0].self_weight);
        assert!(close(back.plates().plates[0].thickness, 0.12));
        assert!(close(back.plates().pressures[0].p, -2000.0));
        assert!(
            back.member_uniform_loads_all()
                .iter()
                .any(|(_, q, _)| close(q.qz, -5000.0))
        );
        assert_eq!(back.combinations()[0].terms.len(), 2);
        // Second export is stable (idempotent dialect).
        let (out2, _) = export_midas_json(&back).unwrap();
        let (back2, _) = import_civil_json(&out2).unwrap();
        assert_eq!(sorted_coords(&back2), sorted_coords(&back));
        assert_eq!(back2.n_members(), 1);
    }

    /// EXT2 warnings discipline: boundary/dynamic classes the JSON
    /// subset cannot carry are counted per class (the boundary
    /// fixture model carries one of nearly everything).
    #[test]
    fn midas_json_export_counts_uncarried_classes() {
        let m = boundary_model();
        let (_text, warnings) = export_midas_json(&m).unwrap();
        for needle in [
            "point spring(s) not exported",
            "elastic link(s) not exported",
            "rigid link(s) not exported",
            "linear constraint(s) not exported",
            "beam end offset(s) not exported",
            "seismic device(s) not exported",
            "prescribed (non-zero) values",
            "thick kind / edge releases",
        ] {
            assert!(
                warnings.iter().any(|w| w.contains(needle)),
                "missing '{needle}' in {warnings:?}"
            );
        }
    }

    /// EXT2 audit #1/#3 regression: member id=1 and plate id=1
    /// must not collide in the element table (JSON `ELEM` map
    /// overwrite / duplicate MGT `*ELEMENT` numbers), `PRES`
    /// follows the plate's after-members number, and the
    /// unlinked plate gets the synthesised MAT-AUTO-PLATE solver
    /// defaults instead of the first library material.
    #[test]
    fn ext2_audit_member_plate_id_collision() {
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(6.0, 0.0, 0.0).unwrap();
        let n2 = m.add_node(6.0, 4.0, 0.0).unwrap();
        let n3 = m.add_node(0.0, 4.0, 0.0).unwrap();
        let _beam = m.add_member(n0, n1).unwrap(); // member id 0
        let col = m.add_member(n1, n2).unwrap(); // member id 1
        assert_eq!(col.0, 1);
        // First library material is concrete-like: the unlinked
        // plate must not silently borrow it.
        let conc = m
            .add_material(MaterialProp::user(
                MaterialId(0),
                "CONC-X",
                3.0e10,
                0.2,
                2500.0,
            ))
            .unwrap();
        let mut plates = m.plates().clone();
        plates.plates.push(EditPlate {
            id: 1, // collides with member id 1 under id+1 numbering
            nodes: vec![n0.0, n1.0, n2.0, n3.0],
            thickness: 0.25,
            material: None,
            kind: Default::default(),
            edge_releases: [false; 4],
        });
        plates.next_id = 2;
        plates.pressures.push(PlatePressure {
            plate: 1,
            case: LoadCaseId(0).0,
            p: -3500.0,
            dir: PressureDir::GlobalZ,
        });
        m.set_plates(plates).unwrap();

        // JSON: members 1/2, plate 3, PRES keyed 3, both present.
        let (text, warnings) = export_midas_json(&m).unwrap();
        assert!(
            warnings.iter().any(|w| w.contains("MAT-AUTO-PLATE")),
            "{warnings:?}"
        );
        let root: serde_json::Value = serde_json::from_str(&text).unwrap();
        let dbg = root.get("DBG").unwrap().as_object().unwrap();
        let elem = dbg["ELEM"].as_object().unwrap();
        assert_eq!(elem.len(), 3, "{elem:?}");
        assert_eq!(elem["1"]["TYPE"], "BEAM");
        assert_eq!(elem["2"]["TYPE"], "BEAM");
        assert_eq!(elem["3"]["TYPE"], "PLATE");
        assert!(dbg["PRES"].as_object().unwrap().contains_key("3"));
        // Plate material is the synthetic solver-default one.
        let plate_mat = elem["3"]["MATL"].as_u64().unwrap() as u32;
        assert_ne!(plate_mat, conc.0);
        let matl = &dbg["MATL"][plate_mat.to_string()];
        assert_eq!(matl["NAME"], "MAT-AUTO-PLATE");
        let param = &matl["PARAM"][0];
        assert!(close(param["ELAST"].as_f64().unwrap(), 2.0e8)); // 200 GPa in kN/m2
        assert!(close(param["POISN"].as_f64().unwrap(), 0.25));
        assert!(close(param["MASS"].as_f64().unwrap(), 7.85));
        let (back, report) = import_civil_json(&text).unwrap();
        assert_eq!((report.members, report.plates), (2, 1));
        assert_eq!(back.plates().pressures.len(), 1);
        assert_eq!(back.plates().pressures[0].plate, back.plates().plates[0].id);

        // MGT: unique ELEMENT numbers, plate + pressure on 3.
        let (text, warnings) = export_mgt(&m).unwrap();
        assert!(
            warnings.iter().any(|w| w.contains("MAT-AUTO-PLATE")),
            "{warnings:?}"
        );
        assert!(text.contains("   3, PLATE,"), "{text}");
        assert!(text.contains("   3, PRES, PLATE, FACE, GZ,"), "{text}");
        let mut elem_ids: Vec<&str> = Vec::new();
        let mut in_elem = false;
        for line in text.lines() {
            if line.starts_with('*') {
                in_elem = line.starts_with("*ELEMENT");
                continue;
            }
            if in_elem && !line.trim().is_empty() {
                elem_ids.push(line.split(',').next().unwrap().trim());
            }
        }
        elem_ids.sort_unstable();
        assert_eq!(elem_ids, ["1", "2", "3"], "{text}");
        let (back, report) = import_mgt(&text).unwrap();
        assert_eq!((report.members, report.plates), (2, 1));
        assert_eq!(back.plates().pressures.len(), 1);
        assert_eq!(back.plates().pressures[0].plate, back.plates().plates[0].id);
        // Imported plate material carries the solver defaults.
        let pm = back
            .materials()
            .iter()
            .find(|x| x.name == "MAT-AUTO-PLATE")
            .unwrap();
        assert!(close(pm.e, 200.0e9) && close(pm.nu, 0.25) && close(pm.density, 7850.0));
    }

    /// EXT2 audit #2/#11/#12 regression: shear areas + flag follow
    /// the solver caliber (Off/User/Auto, global switch), cleaned
    /// name collisions are deduped with a counted warning,
    /// dangling combination terms are counted, unreferenced
    /// library items do not inflate loss counts, and solid face
    /// pressures are counted separately.
    #[test]
    fn ext2_audit_shear_names_and_counting() {
        use crate::properties::ShearAreaMode;
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(6.0, 0.0, 0.0).unwrap();
        let n2 = m.add_node(6.0, 4.0, 0.0).unwrap();
        let n3 = m.add_node(0.0, 4.0, 0.0).unwrap();
        let members = [
            m.add_member(n0, n1).unwrap(),
            m.add_member(n1, n2).unwrap(),
            m.add_member(n2, n3).unwrap(),
        ];
        let value = |asy: f64, asz: f64| {
            SectionShape::Value(ValueSection {
                area: 0.02,
                iy: 2.0e-4,
                iz: 1.0e-4,
                j: 3.0e-6,
                depth: 0.4,
                width: 0.2,
                asy,
                asz,
            })
        };
        let sec_off = m.add_section("SEC-OFF", value(0.016, 0.012)).unwrap();
        m.set_section_shear(sec_off, ShearAreaMode::Off).unwrap();
        let sec_user = m.add_section("SEC-USER", value(0.016, 0.012)).unwrap();
        m.set_section_shear(
            sec_user,
            ShearAreaMode::User {
                asy: 0.011,
                asz: 0.007,
            },
        )
        .unwrap();
        let sec_auto = m.add_section("SEC-AUTO", value(0.016, 0.012)).unwrap();
        // Unreferenced library section + graded material: written,
        // but must not inflate the loss counts (#12).
        let _sec_unused = m.add_section("SEC-UNUSED", value(0.01, 0.01)).unwrap();
        let mat = m
            .add_material(MaterialProp::user(
                MaterialId(0),
                "PLAIN",
                2.0e11,
                0.3,
                7850.0,
            ))
            .unwrap();
        let mut graded = MaterialProp::user(MaterialId(0), "GRADED", 2.06e11, 0.3, 7850.0);
        graded.grade = "Q355".into();
        graded.strength = 3.55e8;
        m.add_material(graded).unwrap();
        for (member, sec) in members.iter().zip([sec_off, sec_user, sec_auto]) {
            m.assign_properties(&[*member], Some(mat), Some(sec))
                .unwrap();
        }
        // Name collisions after cleaning + a dangling combo term.
        let case_a = m.add_load_case("DL,1").unwrap();
        let case_b = m.add_load_case("DL;1").unwrap();
        let case_gone = m.add_load_case("GONE").unwrap();
        let combo = m.add_load_combination("ULS").unwrap();
        m.set_combination_terms(
            combo,
            vec![
                ComboTerm {
                    case: case_a,
                    factor: 1.35,
                },
                ComboTerm {
                    case: case_b,
                    factor: 1.5,
                },
                ComboTerm {
                    case: case_gone,
                    factor: 1.0,
                },
            ],
        )
        .unwrap();
        m.delete_load_case(case_gone).unwrap();
        // Solid + face pressure, counted separately (#12).
        let solid = m.add_solid(&[n0, n1, n2, n3]).unwrap();
        m.edit_solids(|d| {
            d.pressures.push(crate::solid::SolidFacePressure {
                solid,
                face: 0,
                case: LoadCaseId(0).0,
                p: -1000.0,
            })
        })
        .unwrap();

        let (text, warnings) = export_midas_json(&m).unwrap();
        let root: serde_json::Value = serde_json::from_str(&text).unwrap();
        let dbg = root.get("DBG").unwrap().as_object().unwrap();
        let sect = |id: SectionId| &dbg["SECT"][id.0.to_string()];
        let stiff = |id: SectionId| &sect(id)["SECT_BEFORE"]["SECT_I"]["STIFF"];
        let use_shear = |id: SectionId| {
            sect(id)["SECT_BEFORE"]["USE_SHEAR_DEFORM"]
                .as_bool()
                .unwrap()
        };
        // Off -> [0, 0] + flag false; User -> user values; Auto -> values.
        assert!(close(stiff(sec_off)["ASY"].as_f64().unwrap(), 0.0));
        assert!(close(stiff(sec_off)["ASZ"].as_f64().unwrap(), 0.0));
        assert!(!use_shear(sec_off));
        assert!(close(stiff(sec_user)["ASY"].as_f64().unwrap(), 0.011));
        assert!(close(stiff(sec_user)["ASZ"].as_f64().unwrap(), 0.007));
        assert!(use_shear(sec_user));
        assert!(close(stiff(sec_auto)["ASY"].as_f64().unwrap(), 0.016));
        assert!(use_shear(sec_auto));
        // Counted notes: shear modes (referenced only), renames,
        // dangling term, solid face pressure; no grade/strength
        // count from the unreferenced graded material.
        for needle in [
            "2 referenced section shear-area mode(s)",
            "name(s) cleaned/renamed",
            "DL_1-2",
            "1 combination term(s) reference a nonexistent load case",
            "1 solid element(s) not exported",
            "1 solid face pressure load(s) not exported",
        ] {
            assert!(
                warnings.iter().any(|w| w.contains(needle)),
                "missing '{needle}' in {warnings:?}"
            );
        }
        assert!(
            !warnings.iter().any(|w| w.contains("standard/grade")),
            "{warnings:?}"
        );
        // 0.19b caliber: VALUE-shaped sections lose no profile
        // geometry, so no VALUE-stiffness warning for them.
        assert!(
            !warnings.iter().any(|w| w.contains("VALUE stiffness only")),
            "{warnings:?}"
        );
        // Deduped case names are distinct and combo terms follow.
        let stld_names: Vec<&str> = dbg["STLD"]
            .as_object()
            .unwrap()
            .values()
            .map(|v| v["NAME"].as_str().unwrap())
            .collect();
        assert!(stld_names.contains(&"DL_1"), "{stld_names:?}");
        assert!(stld_names.contains(&"DL_1-2"), "{stld_names:?}");
        let lcnames: Vec<&str> = dbg["LCOM-GEN"]["2"]["vCOMB"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["LCNAME"].as_str().unwrap())
            .collect();
        // The dangling term is dropped, never written as "#<id>".
        assert_eq!(lcnames, ["DL_1", "DL_1-2"]);
        assert!(!text.contains(&format!("#{}", case_gone.0)), "{text}");
        let (mgt, mgt_warnings) = export_mgt(&m).unwrap();
        assert!(!mgt.contains(&format!("#{}", case_gone.0)), "{mgt}");
        assert!(
            mgt_warnings.iter().any(|w| w.contains("dropped on export")),
            "{mgt_warnings:?}"
        );

        // Global shear off: every ASY/ASZ zero, flag false, counted.
        m.set_shear_deformation(false);
        let (text, warnings) = export_midas_json(&m).unwrap();
        let root: serde_json::Value = serde_json::from_str(&text).unwrap();
        let dbg = root.get("DBG").unwrap().as_object().unwrap();
        for id in [sec_off, sec_user, sec_auto] {
            let s = &dbg["SECT"][id.0.to_string()];
            assert_eq!(s["SECT_BEFORE"]["USE_SHEAR_DEFORM"], false);
            assert!(close(
                s["SECT_BEFORE"]["SECT_I"]["STIFF"]["ASY"].as_f64().unwrap(),
                0.0
            ));
        }
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("global shear deformation is off")),
            "{warnings:?}"
        );
        // MGT shares the caliber + counting.
        let (_text, warnings) = export_mgt(&m).unwrap();
        for needle in [
            "global shear deformation is off",
            "1 solid face pressure load(s) not exported",
            "name(s) cleaned/renamed",
        ] {
            assert!(
                warnings.iter().any(|w| w.contains(needle)),
                "missing '{needle}' in {warnings:?}"
            );
        }
    }

    /// 0.19b export audit: losses that were counted on one path
    /// but silent on the other (MGT material standard/grade,
    /// MGT section profile geometry, uncounted tapered groups),
    /// beta-angle fallback for degenerate members, display
    /// settings / UCS, and panel-zone mode/coefficients edited
    /// without assignments.  JSON must not claim MGT carries
    /// panel-zone data (neither subset does).
    #[test]
    fn export_audit_019b_counted_warnings() {
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(6.0, 0.0, 0.0).unwrap();
        let n2 = m.add_node(6.0, 4.0, 0.0).unwrap();
        let beam = m.add_member(n0, n1).unwrap();
        let degenerate = m.add_member(n1, n2).unwrap();
        // Referenced graded material + referenced section.
        let mut graded = MaterialProp::user(MaterialId(0), "Q355MAT", 2.06e11, 0.3, 7850.0);
        graded.standard = "GB 50017-2017".into();
        graded.grade = "Q355".into();
        let mat = m.add_material(graded).unwrap();
        let sec = m
            .add_section(
                "SEC1",
                SectionShape::User(UserShape::I {
                    h: 0.4,
                    b: 0.2,
                    tw: 0.01,
                    tf: 0.015,
                }),
            )
            .unwrap();
        m.assign_properties(&[beam], Some(mat), Some(sec)).unwrap();
        // Degenerate member: coincident ends -> no beta angle.
        m.update_node(n2, 6.0, 0.0, 0.0).unwrap();
        let _ = degenerate;
        // Non-default UCS display settings.
        let mut settings = *m.settings();
        settings.ucs = crate::ucs::Ucs::from_origin_angle([1.0, 2.0, 0.0], 30.0).unwrap();
        settings.coord_mode = crate::ucs::CoordMode::Ucs;
        m.set_settings(settings);
        // Panel-zone coefficients edited, zero assignments.
        m.edit_boundary(|d| {
            d.panel_zone.coefficients.shear_area_factor += 0.1;
        })
        .unwrap();

        let (_text, warnings) = export_mgt(&m).unwrap();
        for needle in [
            "1 referenced material(s) exported as values; standard/grade not carried",
            "1 referenced section(s) exported as VALUE stiffness only",
            "1 member(s) have a degenerate direction",
            "project display settings (units / UCS / coordinate mode) not exported",
            "0 panel-zone assignment(s) (mode/coefficients only, no assignments) not exported",
        ] {
            assert!(
                warnings.iter().any(|w| w.contains(needle)),
                "MGT missing '{needle}' in {warnings:?}"
            );
        }
        let (_text, warnings) = export_midas_json(&m).unwrap();
        for needle in [
            "1 member(s) have a degenerate direction",
            "project display settings (units / UCS / coordinate mode) not exported",
            "0 panel-zone assignment(s) (mode/coefficients only, no assignments) not exported",
        ] {
            assert!(
                warnings.iter().any(|w| w.contains(needle)),
                "JSON missing '{needle}' in {warnings:?}"
            );
        }
        assert!(
            !warnings
                .iter()
                .any(|w| w.contains("panel-zone") && w.contains("MGT export carries")),
            "JSON must not claim MGT carries panel-zone data: {warnings:?}"
        );
        // Clean model: none of the new warnings fire.
        let mut clean = EditModel::new();
        let a = clean.add_node(0.0, 0.0, 0.0).unwrap();
        let b = clean.add_node(6.0, 0.0, 0.0).unwrap();
        clean.add_member(a, b).unwrap();
        let (_t, warnings) = export_mgt(&clean).unwrap();
        for needle in [
            "standard/grade not carried",
            "degenerate direction",
            "display settings",
            "panel-zone",
        ] {
            assert!(
                !warnings.iter().any(|w| w.contains(needle)),
                "clean MGT unexpectedly warns '{needle}': {warnings:?}"
            );
        }
    }

    /// EXT2 cross-review: non-finite values refuse the export by
    /// name instead of writing JSON `null` / MGT `NaN` tokens
    /// (same refusal style as the `.aps` result file).
    #[test]
    fn export_refuses_non_finite_values() {
        // Section Iy + Iz overflows to infinity in the JSON IP
        // field: refused, field path named, no null written.
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(6.0, 0.0, 0.0).unwrap();
        let member = m.add_member(n0, n1).unwrap();
        let sec = m
            .add_section(
                "HUGE",
                SectionShape::Value(ValueSection {
                    area: 0.02,
                    iy: 1.0e308,
                    iz: 1.0e308,
                    j: 3.0e-6,
                    depth: 0.4,
                    width: 0.2,
                    asy: 0.016,
                    asz: 0.012,
                }),
            )
            .unwrap();
        m.assign_properties(&[member], None, Some(sec)).unwrap();
        let err = export_midas_json(&m).unwrap_err();
        assert!(err.contains("non-finite") && err.contains("IP"), "{err}");
        // MGT scan: standalone NaN/inf tokens refuse, naming the
        // line; comment lines and names containing the letters do
        // not trigger it.  `num` spells non-finite values as those
        // tokens instead of panicking.
        assert_eq!(num(f64::NAN), "NaN");
        assert_eq!(num(f64::INFINITY), "inf");
        let err = reject_non_finite_mgt("*NODE\n   1, NaN, 0, 0\n").unwrap_err();
        assert!(
            err.contains("non-finite") && err.contains("1, NaN"),
            "{err}"
        );
        assert!(reject_non_finite_mgt("; NaN in a comment\n   1, 0, 0, 0\n").is_ok());
        assert!(reject_non_finite_mgt("   1, USER, INFINITY-BEAM, 0\n").is_ok());
    }

    /// EXT2 audit suggestion: MASS missing + small DEN (a light
    /// material's weight density) warns instead of silently
    /// misreading density ~100x; MASS present stays exact and
    /// warning-free.
    #[test]
    fn ext2_audit_density_heuristic_warning() {
        let head = "*UNIT\n   KN, M, KJ, C\n*NODE\n   1, 0, 0, 0\n   2, 4, 0, 0\n";
        let tail = "*SECTION\n   1, VALUE, SEC\n   0.02, 0.016, 0.012, 3e-6, 2e-4, 1e-4, 0.4, 0.2\n*ELEMENT\n   1, BEAM, 1, 1, 1, 2, 0\n*ENDDATA\n";
        // DEN=5 (timber weight density kN/m3), MASS missing.
        let text = format!(
            "{head}*MATERIAL\n   1, USER, TIMBER, 0, 0, , C, NO, 0, 2, 1.1e7, 0.35, 5e-6, 5, 0\n{tail}"
        );
        let (m, report) = import_mgt(&text).unwrap();
        assert!(close(m.materials()[0].density, 5.0));
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("MASS missing") && w.contains("100x")),
            "{:?}",
            report.warnings
        );
        assert_eq!(
            coverage_of(&report, "MATERIAL").status,
            CoverageStatus::Partial
        );
        // MASS=0.5 t/m3 present: exact 500 kg/m3, no heuristic note.
        let text = format!(
            "{head}*MATERIAL\n   1, USER, TIMBER, 0, 0, , C, NO, 0, 2, 1.1e7, 0.35, 5e-6, 4.903, 0.5\n{tail}"
        );
        let (m, report) = import_mgt(&text).unwrap();
        assert!(close(m.materials()[0].density, 500.0));
        assert!(
            !report.warnings.iter().any(|w| w.contains("MASS missing")),
            "{:?}",
            report.warnings
        );
    }

    fn boundary_model() -> EditModel {
        use crate::boundary::{
            ElasticLink, EndOffset, GeneralLink, GeneralLinkKind, GeneralLinkProperty,
            GeneralSpring, LinearConstraint, LinearConstraintTerm, NodeAxes, OffsetCoord,
            OneWayControl, PointSpring, RigidLink, SeismicDevice, SoilSpringDef, SpringKind,
            SurfaceSpringDef, SurfaceSpringDirection,
        };
        use crate::edit_model::{EndFixity, SupportSpec};
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(6.0, 0.0, 0.0).unwrap();
        let n2 = m.add_node(6.0, 4.0, 0.0).unwrap();
        let n3 = m.add_node(0.0, 4.0, 0.0).unwrap();
        let beam = m.add_member(n0, n1).unwrap();
        let _col = m.add_member(n1, n2).unwrap();
        let mut plates = m.plates().clone();
        plates.plates.push(EditPlate {
            id: 7,
            nodes: vec![n0.0, n1.0, n2.0, n3.0],
            thickness: 0.25,
            material: None,
            kind: PlateKind::Thick,
            edge_releases: [true, false, true, false],
        });
        plates.next_id = 8;
        m.set_plates(plates).unwrap();
        // X1b: prescribed support values + semi-rigid end spring.
        m.set_support(
            n0,
            SupportSpec::custom([Some(0.01), Some(0.0), Some(-0.02), None, Some(0.001), None]),
        )
        .unwrap();
        let mut fix = [EndFixity::Rigid; 6];
        fix[1] = EndFixity::Spring(2.0e7);
        fix[2] = EndFixity::Pin;
        fix[5] = EndFixity::Spring(3.0e6);
        m.set_member_releases(beam, fix).unwrap();
        let mut k = [[0.0; 6]; 6];
        for a in 0..6 {
            for c in 0..6 {
                k[a][c] = (a.min(c) + 1) as f64 * 1.0e5 + (a.max(c)) as f64;
            }
        }
        m.edit_boundary(|d| {
            d.point_springs.push(PointSpring {
                node: n0.0,
                k: [1e7, 2e7, 3e7, 4e5, 5e5, 6e5],
                kind: SpringKind::CompressionOnly,
            });
            d.general_springs.push(GeneralSpring {
                node: n1.0,
                k,
                kind: SpringKind::TensionOnly,
            });
            d.surface_springs.push(SurfaceSpringDef {
                id: 3,
                name: "raft".into(),
                plates: vec![7],
                ks: 2.5e7,
                direction: SurfaceSpringDirection::PlateNormal,
                flip: true,
                kind: SpringKind::CompressionOnly,
            });
            d.next_surface_spring_id = 9;
            d.soil_springs.push(SoilSpringDef {
                id: 2,
                name: "pile".into(),
                members: vec![beam.0],
                m: 1.2e7,
                b0_x: 0.9,
                b0_y: 1.1,
                b0_factor: 1.3,
                ground_z: -0.5,
                kind: SpringKind::Linear,
            });
            d.next_soil_spring_id = 6;
            d.elastic_links.push(ElasticLink {
                id: 4,
                node_i: n0.0,
                node_j: n2.0,
                k: [7e6, 8e6, 9e6, 1e5, 2e5, 3e5],
                ref_vec: [0.0, 1.0, 0.0],
                kind: SpringKind::TensionOnly,
            });
            d.rigid_links.push(RigidLink {
                master: n1.0,
                slaves: vec![n2.0, n3.0],
                dofs: [true, true, false, false, false, true],
            });
            d.general_link_properties.push(GeneralLinkProperty {
                id: 5,
                name: "gap-link".into(),
                kind: GeneralLinkKind::CompressionOnly,
                k: [1e7, 1e7, 2e7, 3e5, 3e5, 3e5],
                dofs: [true; 6],
            });
            d.next_general_link_property_id = 11;
            d.general_links.push(GeneralLink {
                id: 6,
                node_i: n0.0,
                node_j: n3.0,
                property_id: 5,
                ref_vec: [1.0, 0.0, 0.0],
            });
            d.next_general_link_id = 12;
            d.node_axes.push(NodeAxes {
                node: n2.0,
                angles_deg: [10.0, -20.0, 30.0],
            });
            // X1b classes: linear constraint (mixed translational /
            // rotational terms), end offset, seismic device.
            d.linear_constraints.push(LinearConstraint {
                id: 8,
                slave_node: n3.0,
                slave_dof: 2,
                terms: vec![
                    LinearConstraintTerm {
                        node: n0.0,
                        dof: 2,
                        coeff: 2.0,
                    },
                    LinearConstraintTerm {
                        node: n1.0,
                        dof: 4,
                        coeff: -0.5,
                    },
                ],
                ..Default::default()
            });
            d.next_linear_constraint_id = 13;
            d.end_offsets.push(EndOffset {
                member: beam.0,
                coord: OffsetCoord::Global,
                i: [0.1, -0.2, 0.05],
                j: [0.0, 0.3, -0.05],
            });
            d.seismic_devices.push(SeismicDevice {
                id: 9,
                node_i: n0.0,
                node_j: n3.0,
                kind: 2,
                k1: 1.1e7,
                k2: 1.2e6,
                qd: 3.0e5,
                dy: 0.02,
                radius: 2.5,
                mu: 0.06,
                weight: 4.0e6,
                c_damp: 5.0e5,
                alpha_exp: 0.4,
                f_max: 6.0e5,
                k_vertical: 7.0e8,
                rot_factor: 0.8,
                design_disp: 0.25,
                design_vel: 0.9,
                unload_alpha: 0.0,
            });
            d.one_way_control = OneWayControl {
                enabled: false,
                max_iterations: 33,
                tolerance: 2e-6,
                slack_factor: 3e-6,
                disp_band: 4e-9,
            };
        })
        .unwrap();
        m
    }

    #[test]
    fn boundary_extension_round_trip_field_by_field() {
        // X1a/X1b: every carried boundary class survives
        // export->import exactly (node/member refs shift by the
        // +1 export numbering, plate refs follow the
        // after-members element numbering, definition ids and
        // counters raw).  Warnings: the labelled FRAME-RLS
        // spring-value partial plus the counted MAT-AUTO-PLATE
        // synthesis for the unlinked plate (EXT2 audit #3).
        let m = boundary_model();
        let (text, warnings) = export_mgt(&m).unwrap();
        assert_eq!(warnings.len(), 2, "{warnings:?}\n{text}");
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("FRAME-RLS") && w.contains("partial")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("MAT-AUTO-PLATE")),
            "{warnings:?}"
        );
        for sec in [
            "*APUS-POINT-SPRING",
            "*APUS-GENERAL-SPRING",
            "*APUS-SURFACE-SPRING",
            "*APUS-SOIL-SPRING",
            "*APUS-ELASTIC-LINK",
            "*APUS-RIGID-LINK",
            "*APUS-GENERAL-LINK-PROPERTY",
            "*APUS-GENERAL-LINK",
            "*APUS-NODE-AXES",
            "*APUS-ONE-WAY-CONTROL",
            "*APUS-BOUNDARY-NEXT",
            "*APUS-LINEAR-CONSTRAINT",
            "*APUS-PLATE-RELEASE",
            "*APUS-SUPPORT-VALUE",
            "*APUS-END-OFFSET",
            "*APUS-SEISMIC-DEVICE",
        ] {
            assert!(text.contains(sec), "missing {sec}");
        }
        let (back, report) = import_mgt(&text).unwrap();
        assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
        assert!(
            report.warnings[0].contains("semi-rigid stiffness"),
            "{:?}",
            report.warnings
        );
        let b = back.boundary();
        assert_eq!(b.point_springs.len(), 1);
        assert_eq!(b.point_springs[0].node, 1);
        assert_eq!(b.point_springs[0].k, [1e7, 2e7, 3e7, 4e5, 5e5, 6e5]);
        assert_eq!(
            b.point_springs[0].kind,
            crate::boundary::SpringKind::CompressionOnly
        );
        assert_eq!(b.general_springs.len(), 1);
        assert_eq!(b.general_springs[0].node, 2);
        for a in 0..6 {
            for c in 0..6 {
                assert!(close(
                    b.general_springs[0].k[a][c],
                    (a.min(c) + 1) as f64 * 1e5 + a.max(c) as f64
                ));
            }
        }
        assert_eq!(b.surface_springs.len(), 1);
        assert_eq!(b.surface_springs[0].id, 3);
        assert_eq!(b.surface_springs[0].name, "raft");
        assert_eq!(b.surface_springs[0].plates, vec![3]);
        assert!(close(b.surface_springs[0].ks, 2.5e7));
        assert!(b.surface_springs[0].flip);
        assert_eq!(b.next_surface_spring_id, 9);
        assert_eq!(b.soil_springs.len(), 1);
        assert_eq!(b.soil_springs[0].members, vec![1]);
        assert!(close(b.soil_springs[0].m, 1.2e7));
        assert!(close(b.soil_springs[0].b0_x, 0.9));
        assert!(close(b.soil_springs[0].b0_factor, 1.3));
        assert!(close(b.soil_springs[0].ground_z, -0.5));
        assert_eq!(b.next_soil_spring_id, 6);
        assert_eq!(b.elastic_links.len(), 1);
        assert_eq!(b.elastic_links[0].id, 4);
        assert_eq!(
            (b.elastic_links[0].node_i, b.elastic_links[0].node_j),
            (1, 3)
        );
        assert_eq!(b.elastic_links[0].ref_vec, [0.0, 1.0, 0.0]);
        assert_eq!(b.rigid_links.len(), 1);
        assert_eq!(b.rigid_links[0].master, 2);
        assert_eq!(b.rigid_links[0].slaves, vec![3, 4]);
        assert_eq!(
            b.rigid_links[0].dofs,
            [true, true, false, false, false, true]
        );
        assert_eq!(b.general_link_properties.len(), 1);
        assert_eq!(b.general_link_properties[0].name, "gap-link");
        assert_eq!(b.next_general_link_property_id, 11);
        assert_eq!(b.general_links.len(), 1);
        assert_eq!(b.general_links[0].property_id, 5);
        assert_eq!(b.next_general_link_id, 12);
        assert_eq!(b.node_axes.len(), 1);
        assert_eq!(b.node_axes[0].node, 3);
        assert_eq!(b.node_axes[0].angles_deg, [10.0, -20.0, 30.0]);
        // X1b classes, field by field.
        assert_eq!(b.linear_constraints.len(), 1);
        let lc = &b.linear_constraints[0];
        assert_eq!((lc.id, lc.slave_node, lc.slave_dof), (8, 4, 2));
        assert_eq!(lc.terms.len(), 2);
        assert_eq!((lc.terms[0].node, lc.terms[0].dof), (1, 2));
        assert!(close(lc.terms[0].coeff, 2.0));
        assert_eq!((lc.terms[1].node, lc.terms[1].dof), (2, 4));
        assert!(close(lc.terms[1].coeff, -0.5));
        assert_eq!(b.next_linear_constraint_id, 13);
        assert_eq!(b.end_offsets.len(), 1);
        assert_eq!(b.end_offsets[0].member, 1);
        assert_eq!(b.end_offsets[0].coord, crate::boundary::OffsetCoord::Global);
        assert_eq!(b.end_offsets[0].i, [0.1, -0.2, 0.05]);
        assert_eq!(b.end_offsets[0].j, [0.0, 0.3, -0.05]);
        assert_eq!(b.seismic_devices.len(), 1);
        let dev = &b.seismic_devices[0];
        assert_eq!((dev.id, dev.node_i, dev.node_j, dev.kind), (9, 1, 4, 2));
        assert!(close(dev.k1, 1.1e7) && close(dev.k2, 1.2e6));
        assert!(close(dev.qd, 3.0e5) && close(dev.dy, 0.02));
        assert!(close(dev.radius, 2.5) && close(dev.mu, 0.06));
        assert!(close(dev.weight, 4.0e6) && close(dev.c_damp, 5.0e5));
        assert!(close(dev.alpha_exp, 0.4) && close(dev.f_max, 6.0e5));
        assert!(close(dev.k_vertical, 7.0e8) && close(dev.rot_factor, 0.8));
        assert!(close(dev.design_disp, 0.25) && close(dev.design_vel, 0.9));
        // Plate kind + edge releases.
        let plate = &back.plates().plates[0];
        assert_eq!(plate.kind, PlateKind::Thick);
        assert_eq!(plate.edge_releases, [true, false, true, false]);
        // Prescribed support values (node 1 after +1 numbering).
        let sup = back.support(NodeId(1)).unwrap();
        assert_eq!(
            sup.dofs(),
            [Some(0.01), Some(0.0), Some(-0.02), None, Some(0.001), None]
        );
        // Semi-rigid springs + pin via FRAME-RLS values.
        let rel = back.members()[0].releases;
        assert!(close(rel[1].spring_stiffness(), 2.0e7));
        assert!(rel[2].is_pin());
        assert!(close(rel[5].spring_stiffness(), 3.0e6));
        assert!(!b.one_way_control.enabled);
        assert_eq!(b.one_way_control.max_iterations, 33);
        assert!(close(b.one_way_control.tolerance, 2e-6));
        assert!(close(b.one_way_control.disp_band, 4e-9));
        // Second round trip is stable (the plate is now linked to
        // the imported MAT-AUTO-PLATE, so only the FRAME-RLS
        // partial warning remains).
        let (text2, w2) = export_mgt(&back).unwrap();
        assert_eq!(w2.len(), 1, "{w2:?}");
        let (back2, _) = import_mgt(&text2).unwrap();
        assert_eq!(back2.boundary().point_springs[0].node, 2);
        assert_eq!(back2.boundary().surface_springs[0].plates, vec![4]);
    }

    #[test]
    fn boundary_extension_unit_scaling_kn_mm() {
        // Export is always N/M; relabelling the same numbers KN/MM
        // must scale translational stiffness F/L = 1e6, rotational
        // F*L = 1, ks F/L^3 = 1e12, m F/L^4 = 1e15, lengths L =
        // 1e-3 (synthetic scaling check).
        let (text, _) = export_mgt(&boundary_model()).unwrap();
        let text = text.replacen("N, M", "KN, MM", 1);
        assert!(text.contains("KN, MM"), "{text}");
        let (m, _) = import_mgt(&text).unwrap();
        let b = m.boundary();
        assert!(close(b.point_springs[0].k[0], 1e7 * 1e6));
        assert!(close(b.point_springs[0].k[3], 4e5));
        assert!(close(b.surface_springs[0].ks, 2.5e7 * 1e12));
        assert!(close(b.soil_springs[0].m, 1.2e7 * 1e15));
        assert!(close(b.soil_springs[0].b0_x, 0.9e-3));
        assert!(close(b.soil_springs[0].ground_z, -0.5e-3));
        assert!(close(b.one_way_control.disp_band, 4e-12));
        // General-spring coupling block scales by F alone.
        assert!(close(b.general_springs[0].k[0][3], (1.0e5 + 3.0) * 1e3));
        // X1b: LC coefficient DZ<-DZ dimensionless, DZ<-RY carries
        // the length unit (1e-3); offsets/values scale by length,
        // rotational prescribed value unchanged; device k F/L,
        // qd F, dy L, c_damp F/L^alpha, rot_factor L^2; FRAME-RLS
        // spring value F*L = 1.
        let lc = &b.linear_constraints[0];
        assert!(close(lc.terms[0].coeff, 2.0));
        assert!(close(lc.terms[1].coeff, -0.5e-3));
        assert!(close(b.end_offsets[0].i[0], 0.1e-3));
        assert!(close(b.end_offsets[0].j[1], 0.3e-3));
        let sup = m.support(NodeId(1)).unwrap();
        assert!(close(sup.dofs()[0].unwrap(), 0.01e-3));
        assert!(close(sup.dofs()[4].unwrap(), 0.001));
        let dev = &b.seismic_devices[0];
        assert!(close(dev.k1, 1.1e7 * 1e6));
        assert!(close(dev.qd, 3.0e5 * 1e3));
        assert!(close(dev.dy, 0.02e-3));
        assert!(close(dev.mu, 0.06));
        assert!(close(dev.c_damp, 5.0e5 * 1e3 / 1e-3f64.powf(0.4)));
        assert!(close(dev.rot_factor, 0.8e-6));
        assert!(close(dev.design_vel, 0.9e-3));
        assert!(close(m.members()[0].releases[1].spring_stiffness(), 2.0e7));
    }

    #[test]
    fn uncarried_classes_warn_per_class() {
        // X1b: boundary classes are all carried now (no warning);
        // what still cannot travel (uncarried load classes) keeps
        // its per-class counted warning.
        let base = || PresetModel::Portal.build_edit();
        // Thick plate + edge releases: carried, silent.
        let mut m = base();
        let nodes: Vec<u32> = m.nodes().iter().take(4).map(|n| n.id.0).collect();
        let mut plates = m.plates().clone();
        plates.plates.push(EditPlate {
            id: 1,
            nodes,
            thickness: 0.3,
            material: None,
            kind: PlateKind::Thick,
            edge_releases: [true, false, false, true],
        });
        plates.next_id = 2;
        m.set_plates(plates).unwrap();
        let (text, w) = export_mgt(&m).unwrap();
        assert!(!w.iter().any(|x| x.contains("thick")), "{w:?}");
        assert!(text.contains("*APUS-PLATE-RELEASE"), "{text}");
        let (back, report) = import_mgt(&text).unwrap();
        assert_eq!(back.plates().plates[0].kind, PlateKind::Thick);
        assert_eq!(
            back.plates().plates[0].edge_releases,
            [true, false, false, true]
        );
        // Still-uncarried load class: counted warning stays.
        let mut m = base();
        let node = m.nodes()[0].id.0;
        m.edit_loads(|d| {
            d.masses.push(crate::loads::NodalMass {
                node,
                m: [1000.0; 6],
            });
        })
        .unwrap();
        let (_, w) = export_mgt(&m).unwrap();
        assert!(w.iter().any(|x| x.contains("nodal mass")), "{w:?}");
        // X2 classes: concurrent groups, creep overrides and the
        // pushover increment function are named with counts, never
        // dropped silently (the increment function is top-level, so
        // no setting-block warning covers it).
        let mut m = base();
        let node = m.nodes()[0].id.0;
        let member = m.members()[0].id.0;
        m.edit_loads(|d| {
            d.moving.lanes.push(crate::moving::TrafficLane {
                id: 1,
                name: "Lane 1".into(),
                members: vec![member],
                eccentricity: 0.0,
                width: 3.5,
                direction: crate::moving::LaneDirection::Both,
                subdivisions: 4,
            });
            d.moving.cases.push(crate::moving::MovingLoadCase {
                id: 1,
                name: "MV".into(),
                vehicle: 1,
                lanes: vec![1],
                min_lanes: 1,
                max_lanes: 1,
                scale: 1.0,
                span: 0.0,
                lane_factors: true,
                surface_lanes: Vec::new(),
                vehicle_class: None,
            });
            d.moving.vehicles.push(crate::moving::Vehicle {
                id: 1,
                name: "V".into(),
                kind: crate::moving::VehicleKind::JtgTruck,
                wheel_track: 1.8,
            });
            d.moving
                .concurrent_groups
                .push(crate::x2cheap::ConcurrentGroup {
                    governing_id: node,
                    entity_ids: vec![node],
                    ..Default::default()
                });
            d.stage.creep_overrides.push(crate::stage::CreepOverride {
                group: "G1".into(),
                mode: 0,
                value: 1.2,
            });
            d.pushover_increment.enabled = true;
            d.pushover_increment.points = vec![[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]];
        })
        .unwrap();
        let (_, w) = export_mgt(&m).unwrap();
        assert!(w.iter().any(|x| x.contains("concurrent reaction")), "{w:?}");
        assert!(
            w.iter().any(|x| x.contains("creep-coefficient override")),
            "{w:?}"
        );
        assert!(
            w.iter().any(|x| x.contains("pushover increment function")),
            "{w:?}"
        );
        // NL named libraries: counted per class, never silent.
        let mut m = base();
        let member = m.members()[0].id.0;
        m.edit_loads(|d| {
            d.nonlinear
                .hinge_properties
                .push(crate::nonlinear::HingePropertyDef {
                    name: "H1".into(),
                    ..Default::default()
                });
            d.nonlinear
                .inelastic_materials
                .push(crate::nonlinear::InelasticMaterialDef {
                    name: "M1".into(),
                    ..Default::default()
                });
            d.nonlinear
                .plastic_materials
                .push(crate::nonlinear::PlasticMaterialDef {
                    name: "P1".into(),
                    member_ids: vec![member],
                    ..Default::default()
                });
        })
        .unwrap();
        let (_, w) = export_mgt(&m).unwrap();
        assert!(
            w.iter().any(|x| x.contains("inelastic hinge propert")),
            "{w:?}"
        );
        assert!(
            w.iter().any(|x| x.contains("inelastic material set")),
            "{w:?}"
        );
        assert!(w.iter().any(|x| x.contains("plastic material")), "{w:?}");
    }

    #[test]
    fn merge_warns_source_boundary_not_merged() {
        // X1b true merge: source boundary lands renumbered above
        // the destination, destination data kept, name clashes
        // renamed, counters above every merged id.
        let src = boundary_model();
        let mut dst = PresetModel::Portal.build_edit();
        let (dst_nodes, dst_members, dst_plates) = (
            dst.nodes().len(),
            dst.members().len(),
            dst.plates().plates.len(),
        );
        // Destination already owns a "raft" surface spring so the
        // source one must rename.
        let dst_plate = {
            let nodes: Vec<u32> = dst.nodes().iter().take(4).map(|n| n.id.0).collect();
            let mut plates = dst.plates().clone();
            plates.plates.push(EditPlate {
                id: 1,
                nodes,
                thickness: 0.3,
                material: None,
                kind: PlateKind::Thin,
                edge_releases: [false; 4],
            });
            plates.next_id = 2;
            dst.set_plates(plates).unwrap();
            1
        };
        dst.edit_boundary(|d| {
            d.surface_springs.push(crate::boundary::SurfaceSpringDef {
                id: 3,
                name: "raft".into(),
                plates: vec![dst_plate],
                ks: 1.0e7,
                direction: Default::default(),
                flip: false,
                kind: Default::default(),
            });
            d.next_surface_spring_id = 4;
        })
        .unwrap();
        let report = merge_models(&mut dst, &src);
        assert!(
            !report
                .warnings
                .iter()
                .any(|w| w.contains("boundary") && w.contains("not merged")),
            "{:?}",
            report.warnings
        );
        let b = dst.boundary();
        // Both surface springs present; source renamed, ids above.
        assert_eq!(b.surface_springs.len(), 2);
        assert_eq!(b.surface_springs[0].name, "raft");
        assert_eq!(b.surface_springs[1].name, "raft-IMP1");
        assert!(b.surface_springs[1].id > 3);
        assert_eq!(b.surface_springs[1].plates.len(), 1);
        assert!(b.surface_springs[1].plates[0] > dst_plate);
        assert!(b.next_surface_spring_id > b.surface_springs[1].id);
        // Every source class arrived exactly once.
        assert_eq!(b.point_springs.len(), 1);
        assert_eq!(b.general_springs.len(), 1);
        assert_eq!(b.soil_springs.len(), 1);
        assert_eq!(b.elastic_links.len(), 1);
        assert_eq!(b.rigid_links.len(), 1);
        assert_eq!(b.general_link_properties.len(), 1);
        assert_eq!(b.general_links.len(), 1);
        assert_eq!(
            b.general_links[0].property_id,
            b.general_link_properties[0].id
        );
        assert_eq!(b.node_axes.len(), 1);
        assert_eq!(b.linear_constraints.len(), 1);
        assert_eq!(b.end_offsets.len(), 1);
        assert_eq!(b.seismic_devices.len(), 1);
        // References point at merged entities, not destination ones.
        assert!(b.point_springs[0].node as usize >= dst_nodes);
        assert!(b.end_offsets[0].member as usize >= dst_members);
        assert!(b.linear_constraints[0].slave_node as usize >= dst_nodes);
        assert!(dst.plates().plates.len() > dst_plates);
        // Counters above merged ids; one-way control adopted (dst
        // was default, src non-default).
        assert!(b.next_linear_constraint_id > b.linear_constraints[0].id);
        assert!(!b.one_way_control.enabled);
        assert_eq!(b.one_way_control.max_iterations, 33);
    }

    #[test]
    fn malformed_extension_record_is_hard_error() {
        let text =
            "*NODE\n   1, 0, 0, 0\n*APUS-POINT-SPRING\n   1, BOGUS, 1, 2, 3, 4, 5, 6\n*ENDDATA\n";
        let e = import_mgt(text).unwrap_err();
        assert!(e.contains("line 4"), "{e}");
        let text2 = "*NODE\n   1, 0, 0, 0\n*APUS-RIGID-LINK\n   1, 11111, 1\n*ENDDATA\n";
        assert!(import_mgt(text2).is_err());
        // X1b sections: bad DOF token / bad plate mask / bad coord.
        for bad in [
            "*NODE\n   1, 0, 0, 0\n*APUS-LINEAR-CONSTRAINT\n   1, 1, DZ, 1, XX, 1\n*ENDDATA\n",
            "*NODE\n   1, 0, 0, 0\n*APUS-PLATE-RELEASE\n   1, 101, THICK\n*ENDDATA\n",
            "*NODE\n   1, 0, 0, 0\n*APUS-END-OFFSET\n   1, SIDEWAYS, 0, 0, 0, 0, 0, 0\n*ENDDATA\n",
            "*NODE\n   1, 0, 0, 0\n*APUS-SUPPORT-VALUE\n   1, 000000, 0, 0, 0, 0, 0, 0\n*ENDDATA\n",
        ] {
            assert!(import_mgt(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn th1a_dynamic_extension_round_trip_and_merge() {
        // TH1a pitfall 10: time functions + dynamic nodal loads
        // travel in *APUS-* sections (no uncarried warning) and
        // merge for real (renumbered, node offset, name renamed).
        let mut m = PresetModel::Portal.build_edit();
        let roof = m.nodes()[2].id.0;
        m.edit_loads(|d| {
            d.dynamic.functions.push(TimeFunction {
                id: 1,
                name: "Pulse".into(),
                unit: TimeFunctionUnit::Dimensionless,
                outside: OutsideInterval::Hold,
                points: vec![[0.0, 0.0], [0.25, 1.5], [0.5, -0.5]],
                source: String::new(),
            });
            d.dynamic.functions.push(TimeFunction {
                id: 2,
                name: "GM".into(),
                unit: TimeFunctionUnit::G,
                outside: OutsideInterval::Zero,
                points: vec![[0.0, 0.0], [0.1, 0.3]],
                source: "rec.txt".into(),
            });
            d.dynamic.next_function_id = 3;
            d.dynamic.loads.push(DynamicNodalLoad {
                id: 1,
                node: roof,
                function: 1,
                factor: 2.5,
                components: [1000.0, -2000.0, 3000.0, 400.0, -500.0, 600.0],
                enabled: false,
                arrival: 0.75,
                phase_deg: -30.0,
            });
            d.dynamic.next_load_id = 2;
        })
        .unwrap();
        let (text, warnings) = export_mgt(&m).unwrap();
        assert!(text.contains("*APUS-TIME-FUNCTION"));
        assert!(text.contains("*APUS-DYNAMIC-NODAL-LOAD"));
        assert!(
            !warnings.iter().any(|w| w.contains("dynamic")),
            "carried data must not warn: {warnings:?}"
        );
        let (back, _report) = import_mgt(&text).unwrap();
        let dyn_back = &back.loads().dynamic;
        assert_eq!(dyn_back.functions.len(), 2);
        let pulse = dyn_back.function_by_name("Pulse").unwrap();
        assert_eq!(pulse.outside, OutsideInterval::Hold);
        assert_eq!(pulse.points, vec![[0.0, 0.0], [0.25, 1.5], [0.5, -0.5]]);
        let gm = dyn_back.function_by_name("GM").unwrap();
        assert_eq!(gm.unit, TimeFunctionUnit::G);
        assert_eq!(gm.source, "rec.txt");
        assert_eq!(dyn_back.loads.len(), 1);
        let l = &dyn_back.loads[0];
        // Node references follow the +1 export numbering.
        assert_eq!(l.node, roof + 1);
        assert_eq!(l.factor, 2.5);
        assert_eq!(
            l.components,
            [1000.0, -2000.0, 3000.0, 400.0, -500.0, 600.0]
        );
        assert!(!l.enabled);
        // TH2b arrival/phase carried.
        assert_eq!(l.arrival, 0.75);
        assert_eq!(l.phase_deg, -30.0);
        assert_eq!(dyn_back.next_function_id, 3);
        assert_eq!(dyn_back.next_load_id, 2);

        // Merge into a destination that already owns "Pulse".
        let mut dst = PresetModel::Portal.build_edit();
        let dst_roof = dst.nodes()[2].id.0;
        dst.edit_loads(|d| {
            d.dynamic.functions.push(TimeFunction {
                id: 1,
                name: "Pulse".into(),
                unit: TimeFunctionUnit::Dimensionless,
                outside: OutsideInterval::Zero,
                points: vec![[0.0, 1.0]],
                source: String::new(),
            });
            d.dynamic.next_function_id = 2;
        })
        .unwrap();
        let n_dst_nodes = dst.nodes().len();
        let report = merge_models(&mut dst, &m);
        assert!(
            !report.warnings.iter().any(|w| w.contains("dynamic")),
            "{:?}",
            report.warnings
        );
        let merged = &dst.loads().dynamic;
        assert_eq!(merged.functions.len(), 3);
        assert!(
            merged
                .functions
                .iter()
                .any(|f| f.name.starts_with("Pulse-IMP")),
            "name clash renamed: {:?}",
            merged.functions.iter().map(|f| &f.name).collect::<Vec<_>>()
        );
        assert_eq!(merged.loads.len(), 1);
        assert!(merged.loads[0].node >= n_dst_nodes as u32);
        assert_ne!(merged.loads[0].node, dst_roof);
        // The merged load still references the merged Pulse copy.
        let f = merged.function(merged.loads[0].function).unwrap();
        assert!(f.name.starts_with("Pulse-IMP"));
        assert_eq!(f.points.len(), 3);
    }

    #[test]
    fn th1b_extension_round_trip_and_merge() {
        // TH1b pitfall 10: time varying static loads / result
        // functions / concurrent groups travel in *APUS-*
        // sections and merge for real.
        let mut m = PresetModel::Portal.build_edit();
        let roof = m.nodes()[2].id.0;
        let beam_id = m.members()[1].id.0;
        let case = m.load_cases()[0].id.0;
        m.edit_loads(|d| {
            d.dynamic.functions.push(TimeFunction {
                id: 1,
                name: "Ramp".into(),
                unit: TimeFunctionUnit::Dimensionless,
                outside: OutsideInterval::Hold,
                points: vec![[0.0, 0.0], [2.0, 1.0]],
                source: String::new(),
            });
            d.dynamic.next_function_id = 2;
            d.dynamic.time_varying.push(TimeVaryingStaticLoad {
                id: 1,
                case,
                function: 1,
                factor: 1.25,
                enabled: true,
                arrival: 1.25,
            });
            d.dynamic.next_time_varying_id = 2;
            d.dynamic.result_functions.push(ResultFunction {
                id: 1,
                name: "UxRoof".into(),
                channel: ResultChannel::Disp,
                node: roof,
                dir: 0,
                member: 0,
                end: 0,
            });
            d.dynamic.result_functions.push(ResultFunction {
                id: 2,
                name: "BaseX".into(),
                channel: ResultChannel::BaseShear,
                node: 0,
                dir: 0,
                member: 0,
                end: 0,
            });
            // TH2a member-force channel (element + end carried).
            d.dynamic.result_functions.push(ResultFunction {
                id: 3,
                name: "MzBeam".into(),
                channel: ResultChannel::MemberForce,
                node: 0,
                dir: 5,
                member: beam_id,
                end: 1,
            });
            d.dynamic.next_result_function_id = 4;
            d.dynamic.concurrent_groups.push(ConcurrentResultGroup {
                id: 1,
                name: "G1".into(),
                governing: 1,
                members: vec![1, 2, 3],
            });
            d.dynamic.next_concurrent_group_id = 2;
        })
        .unwrap();
        let (text, warnings) = export_mgt(&m).unwrap();
        for section in [
            "*APUS-TIME-VARYING-STATIC",
            "*APUS-RESULT-FUNCTION",
            "*APUS-CONCURRENT-RESULT-GROUP",
        ] {
            assert!(text.contains(section), "{section}");
        }
        assert!(
            !warnings
                .iter()
                .any(|w| w.contains("time varying") || w.contains("result function")),
            "carried data must not warn: {warnings:?}"
        );
        let (back, _report) = import_mgt(&text).unwrap();
        let dyn_back = &back.loads().dynamic;
        assert_eq!(dyn_back.time_varying.len(), 1);
        assert_eq!(dyn_back.time_varying[0].factor, 1.25);
        assert_eq!(dyn_back.time_varying[0].arrival, 1.25);
        // Case resolved by name to the imported case of that name.
        let case_name = m.load_cases()[0].name.clone();
        let back_case = back
            .load_cases()
            .iter()
            .find(|c| c.id.0 == dyn_back.time_varying[0].case)
            .unwrap();
        assert_eq!(back_case.name, case_name);
        assert_eq!(dyn_back.result_functions.len(), 3);
        assert_eq!(dyn_back.result_functions[0].node, roof + 1);
        assert_eq!(dyn_back.result_functions[1].node, 0);
        // Member-force channel: file element number (id + 1), end kept.
        assert_eq!(
            dyn_back.result_functions[2].channel,
            ResultChannel::MemberForce
        );
        assert_eq!(dyn_back.result_functions[2].member, beam_id + 1);
        assert_eq!(dyn_back.result_functions[2].end, 1);
        assert_eq!(dyn_back.concurrent_groups.len(), 1);
        assert_eq!(dyn_back.concurrent_groups[0].members, vec![1, 2, 3]);
        assert_eq!(dyn_back.next_time_varying_id, 2);
        assert_eq!(dyn_back.next_result_function_id, 4);
        assert_eq!(dyn_back.next_concurrent_group_id, 2);
        // Unknown case name: hard error, no silently created case.
        let bad = text.replace(&format!(", {case_name}, 1,"), ", NO-SUCH-CASE, 1,");
        assert_ne!(bad, text);
        assert!(import_mgt(&bad).is_err());
        // TH1a two-field *APUS-DYNAMIC-NEXT still imports.
        let old_next = "*NODE\n   1, 0, 0, 0\n*APUS-DYNAMIC-NEXT\n   3, 2\n*ENDDATA\n";
        let (old, _r) = import_mgt(old_next).unwrap();
        assert_eq!(old.loads().dynamic.next_function_id, 3);
        assert_eq!(old.loads().dynamic.next_time_varying_id, 1);

        // Merge: renumbered, node offset, case mapped, names
        // renamed on clash.
        let mut dst = PresetModel::Portal.build_edit();
        let dst_roof = dst.nodes()[2].id.0;
        dst.edit_loads(|d| {
            d.dynamic.result_functions.push(ResultFunction {
                id: 1,
                name: "UxRoof".into(),
                channel: ResultChannel::Disp,
                node: dst_roof,
                dir: 0,
                member: 0,
                end: 0,
            });
            d.dynamic.next_result_function_id = 2;
        })
        .unwrap();
        let n_dst_nodes = dst.nodes().len();
        let report = merge_models(&mut dst, &m);
        assert!(
            !report
                .warnings
                .iter()
                .any(|w| w.contains("time varying") || w.contains("dynamic-load")),
            "{:?}",
            report.warnings
        );
        let merged = &dst.loads().dynamic;
        assert_eq!(merged.time_varying.len(), 1);
        assert_eq!(merged.result_functions.len(), 4);
        // Merged member-force channel follows the element offset.
        let mf = merged
            .result_functions
            .iter()
            .find(|f| f.channel == ResultChannel::MemberForce)
            .unwrap();
        assert!(dst.members().iter().any(|x| x.id.0 == mf.member));
        assert_ne!(mf.member, beam_id);
        assert!(
            merged
                .result_functions
                .iter()
                .any(|f| f.name.starts_with("UxRoof-IMP")),
            "{:?}",
            merged
                .result_functions
                .iter()
                .map(|f| &f.name)
                .collect::<Vec<_>>()
        );
        let imported = merged
            .result_functions
            .iter()
            .find(|f| f.name.starts_with("UxRoof-IMP"))
            .unwrap();
        assert!(imported.node >= n_dst_nodes as u32);
        assert_eq!(merged.concurrent_groups.len(), 1);
        assert_eq!(merged.concurrent_groups[0].governing, imported.id);
        assert_eq!(merged.concurrent_groups[0].members.len(), 3);
    }

    #[test]
    fn unknown_real_section_coverage_skipped() {
        // A real-Civil-looking spring section we have no sample for
        // is never guessed: coverage skipped-unsupported + warning.
        let text = "*NODE\n   1, 0, 0, 0\n*SPRING\n   1, 1000\n*ENDDATA\n";
        let (_m, report) = import_mgt(text).unwrap();
        let cov = coverage_of(&report, "SPRING");
        assert_eq!(cov.status, CoverageStatus::SkippedUnsupported);
        assert!(
            report.warnings.iter().any(|w| w.contains("SPRING")),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn initial_forces_mgt_round_trip_and_json_warning() {
        // IFa: mode + both tables + control travel in *APUS-*
        // sections; the frozen table round-trips without silent
        // activation.  JSON counts the loss instead.
        use crate::initial_forces::{
            BucklingParticipation, GeometricInitialForce, InitialForceMode, PDeltaCoupling,
        };
        let mut m = PresetModel::Portal.build_edit();
        let col = m.members()[0].id.0;
        let beam = m.members()[1].id.0;
        let case0 = m.load_cases()[0].id.0;
        m.edit_loads(|l| {
            l.initial_forces.mode = InitialForceMode::Equilibrium;
            l.initial_forces.geometric = vec![GeometricInitialForce {
                member: col,
                n: -1.25e6,
            }];
            l.initial_forces.element = vec![crate::initial_forces::ElementInitialForce {
                member: beam,
                f: crate::initial_forces::constant_fill(2.0e5, 3.0e4, -1.0e4),
                stage: Some("CS1".into()),
            }];
            l.initial_forces.balance_force_tol = 1e-5;
            l.initial_forces.balance_moment_tol = 2e-5;
            l.initial_forces.equilibrium_modal_stiffening = false;
            l.load_contribution.entries = vec![crate::initial_forces::LoadContributionEntry {
                case: case0,
                factor: 0.75,
            }];
            l.initial_forces.global_factor = 1.5;
            l.initial_forces.p_delta_coupling = PDeltaCoupling::Fixed;
            l.initial_forces.buckling = BucklingParticipation::Variable;
            l.initial_forces.modal_stress_stiffening = true;
            l.initial_forces.modal_factor = 0.8;
        })
        .unwrap();
        let (text, w) = export_mgt(&m).unwrap();
        assert!(text.contains("*APUS-INITIAL-FORCE-GEOM"), "{text}");
        assert!(text.contains("*APUS-INITIAL-FORCE-CONTROL"), "{text}");
        assert!(text.contains("*APUS-INITIAL-FORCE-ELEMENT"), "{text}");
        assert!(text.contains("*APUS-LOAD-CONTRIBUTION"), "{text}");
        assert!(!w.iter().any(|x| x.contains("initial-force")), "{w:?}");
        let (back, report) = import_mgt(&text).unwrap();
        // Stage definition itself is uncarried (counted): the CS
        // entry is preserved with a warning, not applied.
        assert!(
            report.warnings.iter().any(|x| x.contains("CS1")),
            "{:?}",
            report.warnings
        );
        let ifd = &back.loads().initial_forces;
        assert_eq!(ifd.mode, InitialForceMode::Equilibrium);
        assert_eq!(ifd.geometric.len(), 1);
        assert_eq!(ifd.geometric[0].n, -1.25e6);
        assert_eq!(ifd.element.len(), 1);
        assert_eq!(ifd.element[0].stage.as_deref(), Some("CS1"));
        assert_eq!(ifd.global_factor, 1.5);
        assert_eq!(ifd.p_delta_coupling, PDeltaCoupling::Fixed);
        assert_eq!(ifd.buckling, BucklingParticipation::Variable);
        assert!(ifd.modal_stress_stiffening);
        assert_eq!(ifd.modal_factor, 0.8);
        assert_eq!(ifd.balance_force_tol, 1e-5);
        assert_eq!(ifd.balance_moment_tol, 2e-5);
        assert!(!ifd.equilibrium_modal_stiffening);
        assert_eq!(back.loads().load_contribution.entries.len(), 1);
        assert_eq!(back.loads().load_contribution.entries[0].factor, 0.75);
        // Frozen geometric table stays frozen after round-trip.
        assert!(!ifd.geometric_active());
        // JSON export counts the uncarried definition.
        let (_json, jw) = export_midas_json(&m).unwrap();
        assert!(jw.iter().any(|x| x.contains("initial-force")), "{jw:?}");
    }

    #[test]
    fn export_census_refuses_core_and_drops_extension_dangling() {
        // X4a core: dangling support / member node / beam load /
        // plate node refuse both exporters by name.
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(3.0, 0.0, 0.0).unwrap();
        m.add_member(a, b).unwrap();
        let nodes = m.nodes().to_vec();
        let members = m.members().to_vec();
        let core = EditModel::from_parts_single_case(
            nodes.clone(),
            members.clone(),
            vec![(NodeId(99), SupportSpec::fixed())],
            vec![],
            vec![(
                MemberId(77),
                MemberUniformLoad3D {
                    qx: 0.0,
                    qy: 0.0,
                    qz: -1.0,
                },
            )],
            vec![],
            100,
            100,
        );
        for err in [
            export_mgt(&core).unwrap_err(),
            export_midas_json(&core).unwrap_err(),
        ] {
            assert!(err.contains("dangling core"), "{err}");
            assert!(
                err.contains("support references nonexistent node 99"),
                "{err}"
            );
            assert!(err.contains("nonexistent member 77"), "{err}");
        }
        let mut plate_core = m.clone();
        let mut plates = plate_core.plates().clone();
        plates.plates.push(EditPlate {
            id: 1,
            nodes: vec![a.0, b.0, 98],
            thickness: 0.2,
            material: None,
            kind: PlateKind::Thin,
            edge_releases: [false; 4],
        });
        plate_core.set_plates_parts(plates);
        let err = export_mgt(&plate_core).unwrap_err();
        assert!(
            err.contains("plate 1 references nonexistent node 98"),
            "{err}"
        );

        // X4a extension: dangling load-contribution case (no
        // fabricated CASE999), result function, concurrent group,
        // dynamic load and an out-of-range linear-constraint DOF
        // are dropped + counted, never written, never panic.
        let mut loads = m.loads().clone();
        loads.load_contribution.entries = vec![
            crate::initial_forces::LoadContributionEntry {
                case: 999,
                factor: 0.5,
            },
            crate::initial_forces::LoadContributionEntry {
                case: m.load_cases()[0].id.0,
                factor: 0.75,
            },
        ];
        loads
            .dynamic
            .loads
            .push(crate::dynamic_loads::DynamicNodalLoad {
                id: 1,
                node: 99,
                function: 99,
                factor: 1.0,
                components: [0.0; 6],
                enabled: true,
                arrival: 0.0,
                phase_deg: 0.0,
            });
        loads
            .dynamic
            .result_functions
            .push(crate::dynamic_loads::ResultFunction {
                id: 1,
                name: "bad".into(),
                channel: crate::dynamic_loads::ResultChannel::Disp,
                node: 99,
                dir: 0,
                member: 0,
                end: 0,
            });
        loads
            .dynamic
            .concurrent_groups
            .push(crate::dynamic_loads::ConcurrentResultGroup {
                id: 1,
                name: "bad-group".into(),
                governing: 1,
                members: vec![1],
            });
        m.set_loads_parts(loads);
        let mut boundary = m.boundary().clone();
        boundary.linear_constraints.push(LinearConstraint {
            id: 1,
            slave_node: a.0,
            slave_dof: 9,
            terms: vec![LinearConstraintTerm {
                node: b.0,
                dof: 0,
                coeff: 1.0,
            }],
            label: String::new(),
            label_dir: [0.0; 3],
        });
        m.set_boundary_parts(boundary);
        let (text, w) = export_mgt(&m).unwrap();
        assert!(!text.contains("CASE999"), "{text}");
        assert!(text.contains("*APUS-LOAD-CONTRIBUTION"), "{text}");
        assert!(!text.contains("bad-group"), "{text}");
        assert!(!text.contains("*APUS-LINEAR-CONSTRAINT"), "{text}");
        for needle in [
            "load-contribution",
            "dynamic nodal load",
            "result function",
            "concurrent result group",
            "linear constraint",
        ] {
            assert!(
                w.iter()
                    .any(|x| x.contains(needle) && x.contains("dropped on export")),
                "missing {needle}: {w:?}"
            );
        }
        let (_json, jw) = export_midas_json(&m).unwrap();
        assert!(
            jw.iter()
                .any(|x| x.contains("load-contribution") && x.contains("dropped")),
            "{jw:?}"
        );
    }
    // ── X4b import validation ─────────────────────────────────────
    const X4B_BASE: &str = "*UNIT\nN, M, KJ, C\n*NODE\n1, 0, 0, 0\n2, 4, 0, 0\n3, 4, 4, 0\n4, 0, 4, 0\n\
        *MATERIAL\n1, USER, M1, 2e11, 0.3, 1.2e-5, 7850, 7.7e10, 0\n\
        *SECTION\n1, VALUE, S1\n0.02, 0.016, 0.012, 3e-6, 2e-4, 1e-4, 0.4, 0.2\n\
        *THICKNESS\n1, VALUE, T1, 0.2\n\
        *ELEMENT\n1, BEAM, 1, 1, 1, 2, 0\n2, PLATE, 1, 1, 1, 2, 3, 4\n\
        *STLDCASE\nDL, DEAD,\n";

    #[test]
    fn x4b_dangling_references_are_errors() {
        // Regression anchor: the clean base imports warning-free.
        let (_m, report) = import_mgt(X4B_BASE).unwrap();
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        for (extra, needle) in [
            (
                "*CONSTRAINT\n99, 111000,\n",
                "*CONSTRAINT references nonexistent node 99",
            ),
            (
                "*APUS-SUPPORT-VALUE\n99, 100000, 0.01, 0, 0, 0, 0, 0\n",
                "*APUS-SUPPORT-VALUE references nonexistent node 99",
            ),
            (
                "*USE-STLD, DL\n*CONLOAD\n99, 0, 0, -1, 0, 0, 0,\n",
                "*CONLOAD references nonexistent node 99",
            ),
            (
                "*USE-STLD, DL\n*BEAMLOAD\n99, UNILOAD, LZ, 0, 1, -1, -1\n",
                "*BEAMLOAD references nonexistent member element 99",
            ),
            // Beam load on the plate element is dangling as a member.
            (
                "*USE-STLD, DL\n*BEAMLOAD\n2, UNILOAD, LZ, 0, 1, -1, -1\n",
                "*BEAMLOAD references nonexistent member element 2",
            ),
            (
                "*USE-STLD, DL\n*PRESSURE\n99, PRES, PLATE, FACE, GZ, 0, 0, 0, NO, -1, 0, 0, 0, 0, ,0\n",
                "*PRESSURE references nonexistent plate element 99",
            ),
            // Pressure on the beam element is dangling as a plate.
            (
                "*USE-STLD, DL\n*PRESSURE\n1, PRES, PLATE, FACE, GZ, 0, 0, 0, NO, -1, 0, 0, 0, 0, ,0\n",
                "*PRESSURE references nonexistent plate element 1",
            ),
            (
                "*FRAME-RLS\n99, 010010,\n",
                "*FRAME-RLS references nonexistent member element 99",
            ),
            (
                "*FRAME-RLS\n2, 010010,\n",
                "*FRAME-RLS references nonexistent member element 2",
            ),
            (
                "*APUS-PLATE-RELEASE\n99, 1000, THIN\n",
                "*APUS-PLATE-RELEASE references nonexistent plate element 99",
            ),
            (
                "*APUS-PLATE-RELEASE\n1, 1000, THIN\n",
                "*APUS-PLATE-RELEASE references nonexistent plate element 1",
            ),
        ] {
            let err = import_mgt(&format!("{X4B_BASE}{extra}")).unwrap_err();
            assert!(err.contains(needle), "{needle} not in: {err}");
            assert!(err.contains("line "), "line number missing: {err}");
        }
        // Plate nodes / material.
        let bad_node =
            X4B_BASE.replace("2, PLATE, 1, 1, 1, 2, 3, 4", "2, PLATE, 1, 1, 1, 2, 3, 99");
        let err = import_mgt(&bad_node).unwrap_err();
        assert!(
            err.contains("plate 2 references nonexistent node 99"),
            "{err}"
        );
        let bad_mat = X4B_BASE.replace("2, PLATE, 1, 1,", "2, PLATE, 9, 1,");
        let err = import_mgt(&bad_mat).unwrap_err();
        assert!(
            err.contains("plate 2 references undefined material 9"),
            "{err}"
        );
    }

    #[test]
    fn x4b_duplicate_and_negative_ids() {
        for (extra, needle) in [
            (
                "*MATERIAL\n1, USER, M2, 2e11, 0.3, 1.2e-5, 7850, 7.7e10, 0\n",
                "duplicate material id 1",
            ),
            (
                "*SECTION\n1, VALUE, S2\n0.03, 0.016, 0.012, 3e-6, 2e-4, 1e-4, 0.4, 0.2\n",
                "duplicate section id 1",
            ),
            (
                "*SECTION\n1, DBUSER, HW 100x100x6/8, CC, 0, 0, 0, 0, 0, 0, YES, NO, H, 1, GB-YB05, HW 100x100x6/8\n",
                "duplicate section id 1",
            ),
            (
                "*ELEMENT\n1, BEAM, 1, 1, 2, 3, 0\n",
                "duplicate element id 1",
            ),
            // Member/plate cross-class collision.
            (
                "*ELEMENT\n1, PLATE, 1, 1, 1, 2, 3, 4\n",
                "duplicate element id 1",
            ),
            (
                "*ELEMENT\n2, BEAM, 1, 1, 2, 3, 0\n",
                "duplicate element id 2",
            ),
        ] {
            let err = import_mgt(&format!("{X4B_BASE}{extra}")).unwrap_err();
            assert!(err.contains(needle), "{needle} not in: {err}");
        }
        for extra in [
            "*MATERIAL\n-1, USER, M2, 2e11, 0.3, 1.2e-5, 7850, 7.7e10, 0\n",
            "*SECTION\n-1, VALUE, S2\n0.03, 0.016, 0.012, 3e-6, 2e-4, 1e-4, 0.4, 0.2\n",
            "*THICKNESS\n-1, VALUE, T2, 0.3\n",
            "*ELEMENT\n-3, BEAM, 1, 1, 1, 2, 0\n",
            "*ELEMENT\n3, BEAM, -1, 1, 1, 2, 0\n",
            "*ELEMENT\n3, BEAM, 1, -1, 1, 2, 0\n",
            "*ELEMENT\n3, BEAM, 1, 1, 1, -2, 0\n",
            "*ELEMENT\n3, PLATE, 1, 1, 1, 2, 3, -4\n",
            "*CONSTRAINT\n-1, 111000,\n",
            "*USE-STLD, DL\n*CONLOAD\n-1, 0, 0, -1, 0, 0, 0,\n",
            "*USE-STLD, DL\n*BEAMLOAD\n-1, UNILOAD, LZ, 0, 1, -1, -1\n",
            "*USE-STLD, DL\n*PRESSURE\n-2, PRES, PLATE, FACE, GZ, 0, 0, 0, NO, -1, 0, 0, 0, 0, ,0\n",
            "*FRAME-RLS\n-1, 010010,\n",
        ] {
            let err = import_mgt(&format!("{X4B_BASE}{extra}")).unwrap_err();
            assert!(err.contains("negative"), "{extra} -> {err}");
        }
        // Shell-append later-wins stays, with counted warnings:
        // thickness, node, support, nodal load, release, plate ext.
        let text = format!(
            "{X4B_BASE}*THICKNESS\n1, VALUE, T2, 0.3\n*NODE\n2, 9, 0, 0\n\
             *CONSTRAINT\n1, 111000,\n1, 000111,\n\
             *FRAME-RLS\n1, 010000,\n1, 000010,\n\
             *APUS-PLATE-RELEASE\n2, 1000, THIN\n2, 0100, THICK\n\
             *USE-STLD, DL\n*CONLOAD\n2, 0, 0, -1, 0, 0, 0,\n2, 0, 0, -2, 0, 0, 0,\n"
        );
        let (m, report) = import_mgt(&text).unwrap();
        assert!(close(m.plates().plates[0].thickness, 0.3));
        assert!(close(m.node(NodeId(2)).unwrap().x, 9.0));
        assert!(
            m.nodal_loads_all()
                .iter()
                .any(|(_, l, _)| close(l.fz, -2.0))
        );
        for needle in [
            "duplicate *THICKNESS",
            "duplicate *NODE",
            "duplicate *CONSTRAINT",
            "duplicate *FRAME-RLS",
            "duplicate *APUS-PLATE-RELEASE",
            "duplicate *CONLOAD",
        ] {
            assert!(
                report
                    .warnings
                    .iter()
                    .any(|w| w.contains(needle) && w.contains("later record wins")),
                "missing {needle}: {:?}",
                report.warnings
            );
        }
    }

    #[test]
    fn x4b_undeclared_load_case_warns_partial() {
        // Declared anchor: no warning, coverage stays imported.
        let text = format!("{X4B_BASE}*USE-STLD, DL\n*CONLOAD\n2, 0, 0, -1, 0, 0, 0,\n");
        let (_m, report) = import_mgt(&text).unwrap();
        assert!(
            !report.warnings.iter().any(|w| w.contains("undeclared")),
            "{:?}",
            report.warnings
        );
        assert_eq!(
            coverage_of(&report, "USE-STLD").status,
            CoverageStatus::Imported
        );
        // Undeclared via USE-STLD: auto-created, warned, partial.
        let text = format!("{X4B_BASE}*USE-STLD, LL\n*CONLOAD\n2, 0, 0, -1, 0, 0, 0,\n");
        let (m, report) = import_mgt(&text).unwrap();
        assert!(m.load_cases().iter().any(|c| c.name == "LL"));
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("'LL'") && w.contains("not declared")),
            "{:?}",
            report.warnings
        );
        assert_eq!(
            coverage_of(&report, "USE-STLD").status,
            CoverageStatus::Partial
        );
        // Undeclared via LOADCOMB term.
        let text = format!("{X4B_BASE}*LOADCOMB\nULS, GEN, ACTIVE, 0,\nST, DL, 1.2, ST, XX, 1.5\n");
        let (m, report) = import_mgt(&text).unwrap();
        assert!(m.load_cases().iter().any(|c| c.name == "XX"));
        assert_eq!(m.combinations()[0].terms.len(), 2);
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("'XX'") && w.contains("not declared")),
            "{:?}",
            report.warnings
        );
        assert_eq!(
            coverage_of(&report, "LOADCOMB").status,
            CoverageStatus::Partial
        );
        // Declaration after use (section order is free) is fine.
        let text = format!(
            "{X4B_BASE}*USE-STLD, LL\n*CONLOAD\n2, 0, 0, -1, 0, 0, 0,\n*STLDCASE\nLL, USER,\n"
        );
        let (_m, report) = import_mgt(&text).unwrap();
        assert!(
            !report.warnings.iter().any(|w| w.contains("not declared")),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn x4b_clean_name_control_characters() {
        assert_eq!(clean_name("A\nB\rC\tD,E;F", "X"), "A_B_C_D_E_F");
        assert_eq!(clean_name("plain-name_1", "X"), "plain-name_1");
        // Export injection: a load-case name carrying a fake record
        // must not create nodes on re-import.
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(4.0, 0.0, 0.0).unwrap();
        m.add_member(n0, n1).unwrap();
        // Entry refusal (X4b): control characters never enter.
        assert!(m.add_load_case("LL\n*NODE\n99, 0, 0, 0").is_err());
        // A comma name enters but is replaced + warned on export.
        m.add_load_case("LL,99").unwrap();
        let (text, w) = export_mgt(&m).unwrap();
        assert!(!text.contains("\n99, 0, 0, 0"), "{text}");
        assert!(w.iter().any(|x| x.contains("replaced with '_'")), "{w:?}");
        let (back, report) = import_mgt(&text).unwrap();
        assert_eq!(report.nodes, 2);
        assert!(back.load_cases().iter().all(|c| !c.name.contains('\n')));
        // Constraint-label injection, same guard.
        let mut boundary = m.boundary().clone();
        boundary.linear_constraints.push(LinearConstraint {
            id: 1,
            slave_node: n1.0,
            slave_dof: 2,
            terms: vec![LinearConstraintTerm {
                node: n0.0,
                dof: 2,
                coeff: 1.0,
            }],
            label: "tag\n*ELEMENT\n77, BEAM, 1, 1, 1, 2, 0".into(),
            label_dir: [0.0, 0.0, 1.0],
        });
        m.set_boundary_parts(boundary);
        let (text, _w) = export_mgt(&m).unwrap();
        assert!(!text.contains("\n77, BEAM"), "{text}");
        let (back, report) = import_mgt(&text).unwrap();
        assert_eq!(report.members, 1);
        assert!(
            back.boundary().linear_constraints[0]
                .label
                .chars()
                .all(|c| !c.is_control()),
            "{:?}",
            back.boundary().linear_constraints[0].label
        );
    }

    const X4B_JSON: &str = r#"{"DBG":{
        "UNIT":{"1":{"FORCE":"N","DIST":"M"}},
        "NODE":{"1":{"X":0,"Y":0,"Z":0},"2":{"X":4,"Y":0,"Z":0},"3":{"X":4,"Y":4,"Z":0},"4":{"X":0,"Y":4,"Z":0}},
        "MATL":{"1":{"TYPE":"USER","NAME":"M1","PARAM":[{"P_TYPE":2,"ELAST":2e11,"POISN":0.3,"THERMAL":1.2e-5,"DEN":0,"MASS":7850}]}},
        "SECT":{"1":{"SECTTYPE":"VALUE","SECT_NAME":"S1","SECT_BEFORE":{"SHAPE":"H","SECT_I":{"SECT_NAME":"S1","vSIZE":[0.4,0.2],"STIFF":{"AREA":0.02,"ASY":0.016,"ASZ":0.012,"RXX":3e-6,"RYY":2e-4,"RZZ":1e-4}}}}},
        "THIK":{"1":{"NAME":"T1","T_IN":0.2,"T_OUT":0}},
        "ELEM":{"1":{"TYPE":"BEAM","MATL":1,"SECT":1,"NODE":[1,2],"ANGLE":0},"2":{"TYPE":"PLATE","MATL":1,"SECT":1,"NODE":[1,2,3,4],"ANGLE":0}},
        "STLD":{"1":{"NAME":"DL","TYPE":"D"}}}}"#;

    #[test]
    fn x4b_json_clean_anchor_and_required_fields() {
        // Regression anchor: a complete fixture is all-imported,
        // warning-free (correct-path values/text unchanged).
        let (m, report) = import_civil_json(X4B_JSON).unwrap();
        assert_eq!((report.nodes, report.members, report.plates), (4, 1, 1));
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert!(
            report
                .coverage
                .iter()
                .all(|c| c.status == CoverageStatus::Imported),
            "{:?}",
            report.summary_lines()
        );
        assert!(close(m.members()[0].section.E(), 2e11));
        for (text, needle) in [
            (X4B_JSON.replace(r#","Z":0},"2""#, r#"},"2""#), "NODE record 1: missing or non-numeric required field Z"),
            (X4B_JSON.replace(r#""X":0,"Y":0,"Z":0"#, r#""X":"0","Y":0,"Z":0"#), "required field X"),
            (X4B_JSON.replace(r#""PARAM":[{"P_TYPE":2,"ELAST":2e11,"POISN":0.3,"THERMAL":1.2e-5,"DEN":0,"MASS":7850}]"#, r#""PARAM":[]"#), "MATL record 1: missing PARAM"),
            (X4B_JSON.replace(r#""ELAST":2e11,"#, ""), "MATL record 1: missing or non-numeric required field ELAST"),
            (X4B_JSON.replace(r#""STIFF":{"AREA":0.02,"ASY":0.016,"ASZ":0.012,"RXX":3e-6,"RYY":2e-4,"RZZ":1e-4}"#, r#""STIFF":null"#), "SECT record 1: VALUE section missing SECT_I.STIFF"),
            (X4B_JSON.replace(r#""AREA":0.02,"#, ""), "SECT record 1 STIFF: missing or non-numeric required field AREA"),
            (X4B_JSON.replace(r#""T_IN":0.2,"#, ""), "THIK record 1: missing or non-numeric required field T_IN"),
            (X4B_JSON.replace(r#""TYPE":"BEAM","MATL":1,"#, r#""TYPE":"BEAM","#), "ELEM record 1: missing or non-numeric required field MATL"),
            (X4B_JSON.replace(r#""NODE":[1,2],"ANGLE":0"#, r#""ANGLE":0"#), "ELEM record 1: missing NODE array"),
            (X4B_JSON.replace(r#""NODE":[1,2]"#, r#""NODE":[1,"x"]"#), "ELEM record 1: non-integer NODE entry"),
        ] {
            let err = import_civil_json(&text).unwrap_err();
            assert!(err.contains(needle), "{needle} not in: {err}");
        }
        // BODF FV is required.
        let text = X4B_JSON.replace(
            r#""STLD":{"1":{"NAME":"DL","TYPE":"D"}}"#,
            r#""STLD":{"1":{"NAME":"DL","TYPE":"D"}},"BODF":{"1":{"LCNAME":"DL"}}"#,
        );
        let err = import_civil_json(&text).unwrap_err();
        assert!(err.contains("BODF record 1: missing FV"), "{err}");
        // Defaultable: POISN missing -> 0.3 + counted partial,
        // never the old silent 0.
        let text = X4B_JSON.replace(r#""POISN":0.3,"#, "");
        let (m, report) = import_civil_json(&text).unwrap();
        assert!(close(m.materials()[0].nu, 0.3), "{}", m.materials()[0].nu);
        assert_eq!(coverage_of(&report, "MATL").status, CoverageStatus::Partial);
        assert!(coverage_of(&report, "MATL").note.contains("POISN missing"));
        assert!(
            report.warnings.iter().any(|w| w.contains("POISN missing")),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn x4b_json_coverage_merge_and_transcription_partials() {
        // Inner partials (MATL type-1 DB defaults, SECT DBUSER
        // flags, FRLS spring semantics) merge into their JSON keys;
        // transcription partials (P_TYPE, SECTTYPE, T_OUT, ITEMS,
        // undeclared LCNAME) are counted, not silent.
        let text = r#"{"DBG":{
            "UNIT":{"1":{"FORCE":"KN","DIST":"M"}},
            "NODE":{"1":{"X":0,"Y":0,"Z":0},"2":{"X":4,"Y":0,"Z":0},"3":{"X":4,"Y":4,"Z":0},"4":{"X":0,"Y":4,"Z":0}},
            "MATL":{"1":{"TYPE":"STEEL","NAME":"Q235","PARAM":[{"P_TYPE":3,"STANDARD":"GB50017-17(S)","CODE":"","DB":"Q235","ELAST":206000000.0}]}},
            "SECT":{"1":{"SECTTYPE":"SRC","SECT_NAME":"HW 100x100x6/8","SECT_BEFORE":{"SHAPE":"H","SECT_I":{"DB_NAME":"GB-YB05","SECT_NAME":"HW 100x100x6/8"}}}},
            "THIK":{"1":{"NAME":"T1","T_IN":0.12,"T_OUT":0.3}},
            "ELEM":{"1":{"TYPE":"BEAM","MATL":1,"SECT":1,"NODE":[1,2],"ANGLE":0},"2":{"TYPE":"PLATE","MATL":1,"SECT":1,"NODE":[1,2,3,4],"ANGLE":0}},
            "CONS":{"1":{"ITEMS":[{"CONSTRAINT":"1110000"}]},"2":{}},
            "FRLS":{"1":{"ITEMS":[{"bVALUE":true,"FLAG_I":"0000100","VALUE_I":[0,0,0,0,3000,0,0],"FLAG_J":"0000000","VALUE_J":[0,0,0,0,0,0,0]}]}},
            "STLD":{"1":{"NAME":"DL","TYPE":"D"}},
            "CNLD":{"3":{"ITEMS":[{"LCNAME":"XX","FX":0,"FY":0,"FZ":-5,"MX":0,"MY":0,"MZ":0}]},"4":{}},
            "BMLD":{"1":{}},
            "PRES":{"2":{}},
            "LCOM-GEN":{"2":{"NAME":"ULS","vCOMB":[{"ANAL":"ST","LCNAME":"ZZ","FACTOR":1.0}]}}}}"#;
        let (m, report) = import_civil_json(text).unwrap();
        assert!(close(m.plates().plates[0].thickness, 0.12));
        // Undeclared LCNAME term is named partial, factor kept.
        assert!(close(m.combinations()[0].terms[0].factor, 1.0));
        for (key, needle) in [
            ("MATL", "P_TYPE missing or not 1/2"),
            ("MATL", "from material DB or kind defaults"),
            ("SECT", "SECTTYPE missing or not VALUE/DBUSER/DB"),
            ("SECT", "DB sections resolved by name"),
            ("THIK", "T_OUT differs from T_IN"),
            ("CONS", "record without ITEMS dropped"),
            ("FRLS", "spring value semantics uncalibrated"),
            ("CNLD", "record without ITEMS dropped"),
            ("BMLD", "record without ITEMS dropped"),
            ("PRES", "record without ITEMS dropped"),
            ("LCOM-GEN", "undeclared load case 'ZZ'"),
            ("STLD", "undeclared load case 'XX'"),
        ] {
            let c = coverage_of(&report, key);
            assert_eq!(
                c.status,
                CoverageStatus::Partial,
                "{key}: {:?}",
                report.summary_lines()
            );
            assert!(
                c.note.contains(needle),
                "{key} note {:?} missing {needle}",
                c.note
            );
        }
        assert_eq!(
            coverage_of(&report, "NODE").status,
            CoverageStatus::Imported
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("JSON THIK: T_OUT differs")),
            "{:?}",
            report.warnings
        );
        // JSON name injection into the synthesised MGT is cleaned.
        let text = X4B_JSON.replace(r#""NAME":"M1""#, r#""NAME":"M1\n*NODE\n99,0,0,0""#);
        let (m, report) = import_civil_json(&text).unwrap();
        assert_eq!(report.nodes, 4);
        assert!(
            !m.materials()[0].name.contains('\n'),
            "{:?}",
            m.materials()[0].name
        );
    }

    #[test]
    fn x4b_json_missing_combination_factor_refused() {
        // Coefficient missing: neither 0 nor 1 — named refusal.
        let text =
            r#"{"DBG":{"LCOM-GEN":{"2":{"NAME":"ULS","vCOMB":[{"ANAL":"ST","LCNAME":"DL"}]}}}}"#;
        let err = import_civil_json(text).unwrap_err();
        assert!(err.contains("FACTOR") && err.contains("ULS"), "{err}");
    }

    #[test]
    fn x4b_decoupled_member_exports_member_values() {
        let mut m = EditModel::new();
        let n0 = m.add_node(0.0, 0.0, 0.0).unwrap();
        let n1 = m.add_node(4.0, 0.0, 0.0).unwrap();
        let beam = m.add_member(n0, n1).unwrap();
        let mat = m
            .add_material(MaterialProp::user(
                MaterialId(0),
                "LIB-MAT",
                2.0e11,
                0.3,
                7850.0,
            ))
            .unwrap();
        let sec = m
            .add_section(
                "LIB-SEC",
                SectionShape::Value(ValueSection {
                    area: 0.02,
                    iy: 2.0e-4,
                    iz: 1.0e-4,
                    j: 3.0e-6,
                    depth: 0.4,
                    width: 0.2,
                    asy: 0.016,
                    asz: 0.012,
                }),
            )
            .unwrap();
        m.assign_properties(&[beam], Some(mat), Some(sec)).unwrap();
        // Anchor: synced link exports the library entries, no
        // decoupled warning.
        let (text, warnings) = export_mgt(&m).unwrap();
        assert!(
            text.contains("LIB-MAT") && text.contains("LIB-SEC"),
            "{text}"
        );
        assert!(
            !warnings.iter().any(|w| w.contains("decoupled")),
            "{warnings:?}"
        );
        // Decouple (persistence-bypass shape): library values move,
        // member solver values stay.  Export must carry the member
        // values via MAT-AUTO / SEC-AUTO, counted — both formats.
        let mut mats = m.materials().to_vec();
        mats[0].e = 1.0e11;
        mats[0].g = 3.8e10;
        mats[0].density = 2500.0;
        let mut secs = m.sections().to_vec();
        secs[0].values.area = 0.05;
        secs[0].values.iy = 9.0e-4;
        m.set_property_parts(mats, secs, Vec::new());
        for (text, warnings) in [export_mgt(&m).unwrap(), export_midas_json(&m).unwrap()] {
            assert!(text.contains("MAT-AUTO"), "{text}");
            assert!(text.contains("SEC-AUTO"), "{text}");
            assert!(
                warnings
                    .iter()
                    .any(|w| w.contains("decoupled link") && w.contains("material")),
                "{warnings:?}"
            );
            assert!(
                warnings
                    .iter()
                    .any(|w| w.contains("decoupled link") && w.contains("section")),
                "{warnings:?}"
            );
        }
        let (text, _w) = export_mgt(&m).unwrap();
        let (back, _report) = import_mgt(&text).unwrap();
        assert!(
            close(back.members()[0].section.E(), 2.0e11),
            "{}",
            back.members()[0].section.E()
        );
        assert!(close(back.members()[0].section.area(), 0.02));
        assert!(close(back.members()[0].density, 7850.0));
    }
}
