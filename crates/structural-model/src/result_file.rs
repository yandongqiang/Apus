//! EXT1 result file (`.aps`): analysis results saved beside the
//! model file (`<stem>.apm` → `<stem>.aps`) so a solved model can
//! be reopened and its results viewed without re-running.
//!
//! # What is stored
//!
//! - The main [`AnalysisResult`]: per-case and per-combination
//!   results, dynamics (modal / buckling / P-Δ / response
//!   spectrum), moving-load results, construction-stage results,
//!   cable results and the spring / link / rigid-constraint force
//!   reports — everything the result views read.
//! - The analysis-round result slots (time history, nonlinear time
//!   history, harmonic, pushover, nonlinear, section optimisation)
//!   that were current when the file was written.
//! - The solver backend that produced the main result.
//!
//! # What is not stored (partial, recorded in `not_stored`)
//!
//! - The moving-load surface re-solve base model (solver-internal
//!   state, not a result): after loading, the surface concurrent
//!   re-solve reports its base missing explicitly until the
//!   analysis is re-run.
//! - Design-check results (steel / concrete / …): recomputed from
//!   the loaded analysis on demand, as after a fresh solve.
//! - Stale results are never written: the caller passes only
//!   current results and names excluded stale slots in
//!   `not_stored`, so nothing is dropped silently.
//!
//! # Model fingerprint
//!
//! The file carries `model_fingerprint`: SHA-256 over the
//! canonical model JSON (the `.apm` serialization of the model
//! alone, display settings reset to defaults, round-tripped
//! through the loader so a reopened model fingerprints identically
//! to the in-memory one).  Loading compares it against the current
//! model and **refuses** on mismatch — results are never silently
//! applied to a different model.  Once loaded, results are tagged
//! with the current model revision, so the existing staleness
//! rules take over: any later edit marks them stale and hides
//! them, exactly like a fresh solve.
//!
//! The format is versioned JSON with additive top-level fields
//! (`#[serde(default)]`); an unknown `format_version` is refused
//! explicitly.  Nested result layouts are version-locked to
//! `format_version` 1.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::analysis_round::AnalysisRoundOutput;
use crate::app_state::{AnalysisResult, SolverBackend};
use crate::edit_model::EditModel;
use crate::persistence::{deserialize_project, serialize_project, write_atomic};
use nx_i18n::trf;

/// Result file extension (no leading dot).
pub const RESULT_EXTENSION: &str = "aps";

/// Current `.aps` format version.
pub const RESULT_FORMAT_VERSION: u32 = 1;

/// `not_stored` code: moving-load surface re-solve base model.
pub const NOT_STORED_SURFACE_BASE: &str = "surface_resolve_base";

/// `not_stored` code: design-check results existed (current) at
/// save time but are not stored — they recompute from the loaded
/// analysis (audit #9).
pub const NOT_STORED_DESIGN_RESULTS: &str = "design_results";

/// The result file belonging to a model file: same directory and
/// stem, `.aps` extension (`bridge.apm` → `bridge.aps`,
/// `bridge.autosave.apm` → `bridge.autosave.aps`).
pub fn result_path_for(model_path: &Path) -> PathBuf {
    model_path.with_extension(RESULT_EXTENSION)
}

/// SHA-256 fingerprint of the model's engineering content, as
/// `sha256:<hex>`.  Display settings (units / UCS / coordinate
/// mode) are reset first — they never affect results, so changing
/// them must not orphan a result file.  The model is round-tripped
/// through the project loader before hashing so the fingerprint
/// of a reopened `.apm` equals the fingerprint computed in the
/// session that solved it.  Id-allocation counters (`next_*`)
/// are stripped before hashing: adding then deleting an entity
/// moves a counter without changing the model the results belong
/// to, and must not orphan the result file either (audit #8).
/// Names and design/wizard inputs stay in the fingerprint —
/// renaming a case or changing a design parameter still refuses,
/// and the refusal message says so.
pub fn model_fingerprint(model: &EditModel) -> Result<String, String> {
    let mut canonical = model.clone();
    canonical.set_settings(Default::default());
    let json = serialize_project(&canonical).map_err(|e| e.to_string())?;
    let reopened = deserialize_project(&json).map_err(|e| e.to_string())?;
    let json = serialize_project(&reopened).map_err(|e| e.to_string())?;
    let mut value: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    strip_id_counters(&mut value);
    let json = serde_json::to_string(&value).map_err(|e| e.to_string())?;
    Ok(format!("sha256:{}", sha256_hex(json.as_bytes())))
}

/// Recursively drop `next_*` id-allocation counter keys from the
/// canonical model JSON (see [`model_fingerprint`]).  Every
/// `next_*` field in the model serialization is such a counter.
fn strip_id_counters(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.retain(|k, _| !k.starts_with("next_"));
            for v in map.values_mut() {
                strip_id_counters(v);
            }
        }
        serde_json::Value::Array(items) => {
            for v in items {
                strip_id_counters(v);
            }
        }
        _ => {}
    }
}

/// One analysis-round slot in the file: stable kind code (see
/// [`round_kind_code`]) plus the output itself.
#[derive(Serialize, Deserialize)]
struct RoundOutputFile {
    kind: String,
    output: AnalysisRoundOutput,
}

/// Top-level `.aps` document (version 1).  Every field after
/// `model_fingerprint` is additive (`#[serde(default)]`).
#[derive(Serialize, Deserialize)]
struct ResultFileV1 {
    format_version: u32,
    model_fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    solver_backend: Option<SolverBackend>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    analysis: Option<AnalysisResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    round_outputs: Vec<RoundOutputFile>,
    /// Codes naming result state that existed at save time but is
    /// not in the file (never a silent drop).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    not_stored: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved_unix_seconds: Option<i64>,
}

/// Results loaded from a `.aps` file, fingerprint-checked against
/// the model they were loaded for.  `analysis` is already tagged
/// with that model's current revision.
pub struct LoadedResults {
    pub analysis: Option<AnalysisResult>,
    /// `(kind code, output)` per stored analysis-round slot.
    pub round_outputs: Vec<(String, AnalysisRoundOutput)>,
    pub solver_backend: Option<SolverBackend>,
    pub not_stored: Vec<String>,
}

/// Stable kind code of an analysis-round output (the GUI slot key).
pub fn round_kind_code(output: &AnalysisRoundOutput) -> &'static str {
    match output {
        AnalysisRoundOutput::TimeHistory { .. } => "time_history",
        AnalysisRoundOutput::NonlinearTimeHistory { .. } => "nonlinear_time_history",
        AnalysisRoundOutput::Harmonic { .. } => "harmonic",
        AnalysisRoundOutput::Pushover { .. } => "pushover",
        AnalysisRoundOutput::Nonlinear { .. } => "nonlinear",
        AnalysisRoundOutput::Optimize { .. } => "optimize",
    }
}

/// Whether `code` is a known analysis-round kind code.
pub fn is_round_kind_code(code: &str) -> bool {
    matches!(
        code,
        "time_history"
            | "nonlinear_time_history"
            | "harmonic"
            | "pushover"
            | "nonlinear"
            | "optimize"
    )
}

/// Serialize current results for `model` to `.aps` JSON.
///
/// Refuses when there is nothing to store, and when the results
/// contain non-finite values (JSON cannot carry NaN / ∞ — writing
/// them would produce a file that cannot be read back, a silent
/// loss; the round-trip parse below catches that before any byte
/// reaches disk).
pub fn serialize_results(
    model: &EditModel,
    analysis: Option<&AnalysisResult>,
    round_outputs: &[(String, &AnalysisRoundOutput)],
    not_stored: &[String],
) -> Result<String, String> {
    if analysis.is_none() && round_outputs.is_empty() {
        return Err(trf!(
            "No current analysis results to save. Run the analysis first (stale results are not saved).",
            "没有可保存的当前分析结果。请先运行分析（过期结果不会保存）。"
        ));
    }
    // `Option<f64>` fields serialize a non-finite `Some` as
    // `null` and read back as `None` — the round-trip parse below
    // cannot catch that silent loss, so the optional-float fields
    // of the stored results are scanned explicitly (audit #6).
    if let Some(a) = analysis {
        check_optional_floats_finite(a)?;
    }
    let mut not_stored = not_stored.to_vec();
    if let Some(a) = analysis
        && a.moving.as_ref().is_some_and(|m| m.surface_base.is_some())
        && !not_stored.iter().any(|c| c == NOT_STORED_SURFACE_BASE)
    {
        not_stored.push(NOT_STORED_SURFACE_BASE.to_string());
    }
    let file = ResultFileV1 {
        format_version: RESULT_FORMAT_VERSION,
        model_fingerprint: model_fingerprint(model)?,
        solver_backend: analysis.map(|a| a.solved_backend()),
        analysis: analysis.cloned(),
        round_outputs: round_outputs
            .iter()
            .map(|(kind, output)| RoundOutputFile {
                kind: kind.clone(),
                output: (*output).clone(),
            })
            .collect(),
        not_stored,
        saved_unix_seconds: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs() as i64),
    };
    let json = serde_json::to_string(&file).map_err(|e| e.to_string())?;
    // Non-finite f64 values serialize as `null` and would fail to
    // parse back into f64 fields: refuse instead of writing an
    // unreadable file.
    serde_json::from_str::<ResultFileV1>(&json).map_err(|e| {
        trf!(
            "Results contain values that cannot be stored in a result file (non-finite numbers): {e}",
            "结果含有无法存入结果文件的数值（非有限数）：{e}"
        )
    })?;
    Ok(json)
}

/// Refuse when an `Option<f64>` result field holds a non-finite
/// value (JSON would write it as `null` and read it back as
/// `None` — a silent loss the round-trip parse cannot see).
/// Covers every optional-float field reachable from
/// [`AnalysisResult`]: moving-case frequency, tracer lane-pattern
/// point, pier reduction-row envelopes and rigid-constraint force
/// components.  Plain `f64` fields are covered by the round-trip
/// parse in [`serialize_results`].
fn check_optional_floats_finite(a: &AnalysisResult) -> Result<(), String> {
    fn bad(v: Option<f64>) -> bool {
        v.is_some_and(|x| !x.is_finite())
    }
    let mut found = false;
    if let Some(m) = &a.moving {
        found |= m.cases.iter().any(|c| bad(c.frequency));
        if let Some(t) = &m.tracer {
            found |= t.arrangement.lanes.iter().any(|(_, lane)| {
                matches!(
                    lane,
                    structural_analysis::moving::LaneArrangement::Lane(p) if bad(p.point)
                )
            });
        }
        found |= m.reduction_rows.iter().any(|r| {
            [
                r.moment_min_before,
                r.moment_max_before,
                r.moment_min_after,
                r.moment_max_after,
                r.reaction_min_before,
                r.reaction_max_before,
                r.reaction_min_after,
                r.reaction_max_after,
            ]
            .into_iter()
            .any(bad)
        });
    }
    let rigid_rows = a.rigid_forces.cases.iter().flat_map(|c| &c.rows).chain(
        a.rigid_forces
            .combos
            .iter()
            .filter_map(|(_, rows)| rows.as_ref())
            .flatten(),
    );
    found |= rigid_rows.flat_map(|r| r.force).any(|v| bad(v));
    if found {
        Err(trf!(
            "Results contain values that cannot be stored in a result file (non-finite numbers in optional result fields).",
            "结果含有无法存入结果文件的数值（可选结果字段中的非有限数）。"
        ))
    } else {
        Ok(())
    }
}

/// Parse `.aps` JSON and check it against `model`.
///
/// Refuses (never partially applies) on: unknown format version,
/// model-fingerprint mismatch, unknown round-output kind, or a
/// stored case / combination id the model does not have (a
/// hand-edited file).  On success the analysis is re-tagged with
/// the model's current revision so existing staleness rules apply
/// from here on.
pub fn deserialize_results(json: &str, model: &EditModel) -> Result<LoadedResults, String> {
    #[derive(Deserialize)]
    struct VersionProbe {
        format_version: u32,
    }
    let probe: VersionProbe = serde_json::from_str(json)
        .map_err(|e| trf!("Not a valid result file: {e}", "不是有效的结果文件：{e}"))?;
    if probe.format_version != RESULT_FORMAT_VERSION {
        return Err(trf!(
            "Unsupported result file version {} (this Apus reads version {}). Re-run the analysis and save the results again.",
            "不支持的结果文件版本 {}（本版 Apus 读取版本 {}）。请重新运行分析并再次保存结果。",
            probe.format_version,
            RESULT_FORMAT_VERSION
        ));
    }
    let file: ResultFileV1 = serde_json::from_str(json)
        .map_err(|e| trf!("Not a valid result file: {e}", "不是有效的结果文件：{e}"))?;
    let current = model_fingerprint(model)?;
    if file.model_fingerprint != current {
        return Err(trf!(
            "Result file does not match the current model (model fingerprint mismatch) — the model differs from the one these results were saved for, or the file belongs to another model. The fingerprint also covers non-result factors such as names and design/wizard inputs, so renaming a case or changing a design parameter refuses too. Results were not loaded; re-run the analysis, save the model (.apm) first and then save the results again.",
            "结果文件与当前模型不匹配（模型指纹不一致）——当前模型与保存这些结果时的模型不同，或该文件属于另一个模型。指纹还包含名称、设计/向导输入等非结果因素，改工况名或改设计参数同样会被拒绝。结果未加载；请重新运行分析，先保存模型（.apm），再重新保存结果。"
        ));
    }
    for slot in &file.round_outputs {
        if !is_round_kind_code(&slot.kind) {
            return Err(trf!(
                "Result file carries an unknown analysis result kind \"{}\" — refusing to load it partially.",
                "结果文件含有未知的结果类型“{}”——拒绝部分加载。",
                slot.kind
            ));
        }
        if round_kind_code(&slot.output) != slot.kind {
            return Err(trf!(
                "Result file slot \"{}\" holds a different result kind — refusing to load it.",
                "结果文件槽位“{}”存放了不同类型的结果——拒绝加载。",
                slot.kind
            ));
        }
    }
    let analysis = match file.analysis {
        Some(mut a) => {
            for case in &a.cases {
                if model.load_case(case.case).is_none() {
                    return Err(trf!(
                        "Result file refers to load case {} which the model does not have — refusing to load it.",
                        "结果文件引用了模型中不存在的荷载工况 {}——拒绝加载。",
                        case.case.0
                    ));
                }
                check_frame_result(&case.result, model)?;
            }
            for combo in &a.combinations {
                if model.combination(combo.combination).is_none() {
                    return Err(trf!(
                        "Result file refers to load combination {} which the model does not have — refusing to load it.",
                        "结果文件引用了模型中不存在的荷载组合 {}——拒绝加载。",
                        combo.combination.0
                    ));
                }
                check_frame_result(&combo.result, model)?;
                if let Some(min) = &combo.min {
                    check_frame_result(min, model)?;
                }
            }
            a.retag(model.revision(), file.solver_backend);
            Some(a)
        }
        None => None,
    };
    Ok(LoadedResults {
        analysis,
        round_outputs: file
            .round_outputs
            .into_iter()
            .map(|s| (s.kind, s.output))
            .collect(),
        solver_backend: file.solver_backend,
        not_stored: file.not_stored,
    })
}

/// Internal-consistency check of one frame result (a hand-edited
/// file must not reach the result views with ragged vectors, nor
/// with node/member counts that are not the model's — the solver
/// model is built 1:1 from the edit model, so a stored case /
/// combination result always carries the model's counts).
fn check_frame_result(
    r: &structural_analysis::FrameAnalysisResult3D,
    model: &EditModel,
) -> Result<(), String> {
    let ok = r.n_nodes == model.n_nodes()
        && r.n_members == model.n_members()
        && r.displacements.len() == 6 * r.n_nodes
        && r.reactions.len() == 6 * r.n_nodes
        && r.node_coords.len() == r.n_nodes
        && r.member_end_forces.len() == r.n_members
        && r.member_nodes.len() == r.n_members
        && r.member_ref_vecs.len() == r.n_members;
    if ok {
        Ok(())
    } else {
        Err(trf!(
            "Result file contains an inconsistent frame result (vector lengths or node/member counts do not match the model) — refusing to load it.",
            "结果文件含有不一致的框架结果（向量长度或节点/单元数与模型不符）——拒绝加载。"
        ))
    }
}

/// Save current results to `path` (atomic write, like the model).
pub fn save_results(
    path: &Path,
    model: &EditModel,
    analysis: Option<&AnalysisResult>,
    round_outputs: &[(String, &AnalysisRoundOutput)],
    not_stored: &[String],
) -> Result<(), String> {
    let json = serialize_results(model, analysis, round_outputs, not_stored)?;
    write_atomic(path, &json).map_err(|e| e.to_string())
}

/// Load and fingerprint-check the result file at `path` against
/// `model`.  Nothing is applied by this function; the caller
/// installs the returned results only on `Ok`.
pub fn load_results(path: &Path, model: &EditModel) -> Result<LoadedResults, String> {
    let json = std::fs::read_to_string(path).map_err(|e| {
        trf!(
            "Cannot read result file {}: {e}",
            "无法读取结果文件 {}：{e}",
            path.display()
        )
    })?;
    deserialize_results(&json, model)
}

// ── SHA-256 (dependency-free; fingerprint use only) ─────────────

/// SHA-256 hex digest.  Hand-rolled to avoid a new dependency for
/// one fingerprint; verified against the standard test vectors in
/// the unit tests below.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (hi, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *hi = hi.wrapping_add(v);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_state::Project;
    use crate::edit_model::{MemberId, NodalLoadSpec, SupportSpec};

    #[test]
    fn sha256_matches_standard_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(&[b'a'; 1_000_000]),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    /// A solved 4 m cantilever project.
    fn solved_project() -> Project {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(4.0, 0.0, 0.0).unwrap();
        let mid = m.add_member(a, b).unwrap();
        m.set_member_section(MemberId(mid.0), 200e9, 80e9, 1e-3, 2e-6, 1e-6, 3e-6)
            .unwrap();
        m.set_support(a, SupportSpec::fixed()).unwrap();
        m.set_nodal_load(
            b,
            NodalLoadSpec {
                fx: 0.0,
                fy: 0.0,
                fz: -10_000.0,
                mx: 0.0,
                my: 0.0,
                mz: 0.0,
            },
        )
        .unwrap();
        let mut p = Project::empty();
        p.load_model("cantilever".into(), m);
        p.solve().unwrap();
        p
    }

    #[test]
    fn fingerprint_survives_save_reopen_and_ignores_display_settings() {
        let p = solved_project();
        let model = p.model.as_ref().unwrap();
        let fp = model_fingerprint(model).unwrap();
        // Reopened from the .apm JSON: identical fingerprint.
        let json = serialize_project(model).unwrap();
        let reopened = deserialize_project(&json).unwrap();
        assert_eq!(model_fingerprint(&reopened).unwrap(), fp);
        // Display settings do not move the fingerprint.
        let mut renamed_units = model.clone();
        let mut settings = *renamed_units.settings();
        settings.coord_mode = crate::ucs::CoordMode::Ucs;
        renamed_units.set_settings(settings);
        assert_eq!(model_fingerprint(&renamed_units).unwrap(), fp);
        // An engineering edit does.
        let mut edited = model.clone();
        edited.add_node(9.0, 0.0, 0.0).unwrap();
        assert_ne!(model_fingerprint(&edited).unwrap(), fp);
    }

    #[test]
    fn results_round_trip_bit_exact() {
        let p = solved_project();
        let model = p.model.as_ref().unwrap();
        let analysis = p.analysis.as_ref().unwrap();
        let json = serialize_results(model, Some(analysis), &[], &[]).unwrap();
        assert!(json.contains("\"format_version\":1"));
        let loaded = deserialize_results(&json, model).unwrap();
        let a = loaded.analysis.expect("analysis stored");
        assert_eq!(a.cases.len(), analysis.cases.len());
        assert_eq!(
            a.cases[0].result.displacements,
            analysis.cases[0].result.displacements
        );
        assert_eq!(
            a.cases[0].result.member_end_forces,
            analysis.cases[0].result.member_end_forces
        );
        assert_eq!(a.solved_revision(), model.revision());
        assert_eq!(loaded.solver_backend, Some(SolverBackend::Auto));
        assert!(loaded.not_stored.is_empty());
    }

    #[test]
    fn fingerprint_mismatch_is_refused_never_applied() {
        let p = solved_project();
        let model = p.model.as_ref().unwrap();
        let json = serialize_results(model, p.analysis.as_ref(), &[], &[]).unwrap();
        let mut edited = model.clone();
        edited.add_node(9.0, 0.0, 0.0).unwrap();
        let err = deserialize_results(&json, &edited).err().unwrap();
        assert!(err.contains("fingerprint") || err.contains("指纹"), "{err}");
    }

    #[test]
    fn empty_and_non_finite_results_are_refused() {
        let p = solved_project();
        let model = p.model.as_ref().unwrap();
        assert!(serialize_results(model, None, &[], &[]).is_err());
        let mut bad = p.analysis.clone().unwrap();
        bad.cases[0].result.displacements[0] = f64::NAN;
        let err = serialize_results(model, Some(&bad), &[], &[]).unwrap_err();
        assert!(
            err.contains("non-finite") || err.contains("非有限"),
            "{err}"
        );
    }

    #[test]
    fn unknown_version_and_bogus_case_are_refused() {
        let p = solved_project();
        let model = p.model.as_ref().unwrap();
        let json = serialize_results(model, p.analysis.as_ref(), &[], &[]).unwrap();
        let v2 = json.replace("\"format_version\":1", "\"format_version\":2");
        assert!(deserialize_results(&v2, model).is_err());
        // Hand-edited case id (fingerprint still matches the model).
        let bogus = json.replace("\"case\":0", "\"case\":77");
        assert_ne!(bogus, json, "case id present in the file");
        assert!(deserialize_results(&bogus, model).is_err());
    }

    #[test]
    fn fingerprint_ignores_id_counters() {
        // Audit #8: add-then-delete moves next_* counters without
        // changing the model; the fingerprint must not move.
        let p = solved_project();
        let model = p.model.as_ref().unwrap();
        let fp = model_fingerprint(model).unwrap();
        let json = serialize_project(model).unwrap();
        let bumped = json.replace(
            &format!("\"next_node_id\": {}", model.n_nodes()),
            &format!("\"next_node_id\": {}", model.n_nodes() + 5),
        );
        assert_ne!(bumped, json, "counter present in the model JSON");
        let reopened = deserialize_project(&bumped).unwrap();
        assert_eq!(model_fingerprint(&reopened).unwrap(), fp);
    }

    #[test]
    fn optional_float_non_finite_is_refused() {
        // Audit #6: Option<f64> NaN would serialize as null and
        // read back as None — refused before writing.
        let p = solved_project();
        let model = p.model.as_ref().unwrap();
        let mut bad = p.analysis.clone().unwrap();
        bad.rigid_forces
            .cases
            .push(crate::rigid_force::RigidCaseReport {
                case: 0,
                name: "DL".into(),
                converged: true,
                rows: vec![crate::rigid_force::RigidForceRow {
                    class: crate::rigid_force::RigidForceClass::RigidLink,
                    source_index: 0,
                    id: 1,
                    name: String::new(),
                    master: Some(0),
                    slave: 1,
                    detail: String::new(),
                    force: [Some(f64::NAN), None, None, None, None, None],
                    slave_local_axes: false,
                }],
            });
        let err = serialize_results(model, Some(&bad), &[], &[]).unwrap_err();
        assert!(
            err.contains("non-finite") || err.contains("非有限"),
            "{err}"
        );
        // A finite optional value round-trips as Some.
        let mut good = bad.clone();
        good.rigid_forces.cases[0].rows[0].force[0] = Some(1.5);
        let json = serialize_results(model, Some(&good), &[], &[]).unwrap();
        let loaded = deserialize_results(&json, model).unwrap();
        assert_eq!(
            loaded.analysis.unwrap().rigid_forces.cases[0].rows[0].force[0],
            Some(1.5)
        );
    }

    #[test]
    fn hand_edited_vector_counts_are_refused() {
        // Stored n_nodes that is not the model's (fingerprint
        // still matches) is refused whole.
        let p = solved_project();
        let model = p.model.as_ref().unwrap();
        let json = serialize_results(model, p.analysis.as_ref(), &[], &[]).unwrap();
        let bogus = json.replace("\"n_nodes\":2", "\"n_nodes\":3");
        assert_ne!(bogus, json, "n_nodes present in the file");
        assert!(deserialize_results(&bogus, model).is_err());
    }

    #[test]
    fn result_path_is_same_stem_aps() {
        assert_eq!(
            result_path_for(Path::new("/m/bridge.apm")),
            PathBuf::from("/m/bridge.aps")
        );
        assert_eq!(
            result_path_for(Path::new("/m/bridge.autosave.apm")),
            PathBuf::from("/m/bridge.autosave.aps")
        );
    }
}
