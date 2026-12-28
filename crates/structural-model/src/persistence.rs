//! Versioned project persistence — save/load `.apm` files.
//!
//! The file format is JSON with an explicit `format_version` field.
//! Versions 1–5 are loadable; version 5 is written.
//!
//! # Transaction safety
//!
//! - **Save**: serialize to a temporary file, then rename atomically.
//! - **Load**: parse and validate fully before replacing the current model.
//!
//! # Stable IDs
//!
//! Node and member IDs are preserved exactly across save/load cycles.
//! The `next_node_id` / `next_member_id` counters are also preserved
//! so that new entities created after loading do not collide with
//! existing IDs.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::edit_model::{
    ComboTerm, DEFAULT_DENSITY, EditLoadCase, EditLoadCombination, EditMember, EditModel, EditNode,
    EndFixity, LoadCaseId, MemberId, MemberPointLoad3D, MemberUniformLoad3D, NodalLoadSpec, NodeId,
    SupportSpec,
};
use crate::section_def::SectionDef;
use structural_analysis::FrameSection3D;

// ── File format version ───────────────────────────────────────────────

/// Currently supported file format version.
///
/// Version 4 adds load cases, load combinations, per-member density and
/// case-tagged loads.  Versions 1–3 remain loadable: every legacy load is
/// migrated into load case 0 (`DL`) and members default to steel density.
///
/// Version 5 (2026-12-11) has the same layout as version 4 but a **Z-up**
/// global system (gravity −Z, as Civil NX).  Files of versions 1–4 were
/// Y-up and are rotated on load (see [`crate::zup`]);
/// [`LoadedProject::converted_from_y_up`] tells the GUI to show a notice.
pub const CURRENT_FORMAT_VERSION: u32 = 5;

/// Last format version written with the old Y-up global system.
pub const LAST_Y_UP_FORMAT_VERSION: u32 = 4;

/// Model file extension (no leading dot), EXT1: the one and only
/// extension the GUI opens / saves / associates.  The JSON format
/// itself is unchanged, so a model file written under any other
/// name opens after renaming it to `.apm` — but no other extension
/// is recognised (no backward-compatible alias).
pub const MODEL_EXTENSION: &str = "apm";

/// Whether `path` names an Apus model file (`.apm`, ASCII
/// case-insensitive so `MODEL.APM` from a Windows dialog opens).
/// The GUI entry points (Open / Save / CLI argument / merge /
/// reference-model compare) refuse anything else explicitly; the
/// core load/save functions stay path-agnostic for internal uses
/// (autosave / recovery already carry `.apm`).
pub fn is_model_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(MODEL_EXTENSION))
}

// ── DTO types ────────────────────────────────────────────────────────

/// Top-level project file.
#[derive(Serialize, Deserialize)]
pub struct ProjectFileV1 {
    pub format_version: u32,
    pub model: ModelFileV1,
}

/// Model data within a project file.
#[derive(Serialize, Deserialize)]
pub struct ModelFileV1 {
    pub next_node_id: u32,
    pub next_member_id: u32,
    pub nodes: Vec<NodeFileV1>,
    pub members: Vec<MemberFileV1>,
    pub supports: Vec<SupportFileV1>,
    pub nodal_loads: Vec<NodalLoadFileV1>,
}

/// Node DTO.
#[derive(Serialize, Deserialize, Clone)]
pub struct NodeFileV1 {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Member DTO.
#[derive(Serialize, Deserialize, Clone)]
pub struct MemberFileV1 {
    pub id: u32,
    pub node_i: u32,
    pub node_j: u32,
    pub ref_vec: [f64; 3],
    pub e: f64,
    pub g: f64,
    pub area: f64,
    pub iy: f64,
    pub iz: f64,
    pub j: f64,
}

// ── V4 DTO types ─────────────────────────────────────────────────────

/// Member DTO (version 4): the version-1 fields plus additive end releases
/// (`[false; 6]` when absent, so old-style payloads keep loading).
#[derive(Serialize, Deserialize, Clone)]
pub struct MemberFileV4 {
    pub id: u32,
    pub node_i: u32,
    pub node_j: u32,
    pub ref_vec: [f64; 3],
    pub e: f64,
    pub g: f64,
    pub area: f64,
    pub iy: f64,
    pub iz: f64,
    pub j: f64,
    /// Rotational end pins `(rx_i, ry_i, rz_i, rx_j, ry_j, rz_j)`
    /// (true = Pin).  Kept as the legacy bool mask so old files and
    /// old program versions keep loading.
    #[serde(default)]
    pub releases: [bool; 6],
    /// Semi-rigid end spring stiffnesses (N·m/rad), B3a additive:
    /// `Some(k)` at a DOF means Spring(k) and overrides the pin mask
    /// there.  Absent in old files (all `None`).  An old program
    /// version reading a new file ignores this field and reads
    /// springs as rigid — re-saving there loses them (documented
    /// additive downgrade).
    #[serde(default, skip_serializing_if = "release_springs_empty")]
    pub release_springs: [Option<f64>; 6],
    /// Assigned material number (P3, additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<u32>,
    /// Assigned section number (P3, additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<u32>,
}

fn release_springs_empty(s: &[Option<f64>; 6]) -> bool {
    s.iter().all(|v| v.is_none())
}

/// Split internal fixity into the DTO pin mask + spring stiffnesses.
fn fixity_to_dto(f: [EndFixity; 6]) -> ([bool; 6], [Option<f64>; 6]) {
    let mut pins = [false; 6];
    let mut springs = [None; 6];
    for (i, x) in f.into_iter().enumerate() {
        match x {
            EndFixity::Rigid => {}
            EndFixity::Pin => pins[i] = true,
            EndFixity::Spring(k) => springs[i] = Some(k),
        }
    }
    (pins, springs)
}

/// Rebuild internal fixity; a spring value wins over the pin mask.
/// Invalid spring values (non-finite / <= 0) degrade to Pin rather
/// than failing the whole load.
fn fixity_from_dto(pins: [bool; 6], springs: [Option<f64>; 6]) -> [EndFixity; 6] {
    std::array::from_fn(|i| match springs[i] {
        Some(k) if k.is_finite() && k > 0.0 => EndFixity::Spring(k),
        Some(_) => EndFixity::Pin,
        None => EndFixity::from_bool(pins[i]),
    })
}

/// Model data within a project file (version 4).
///
/// The load-case fields (`load_cases`, `combinations`, `next_case_id`,
/// `next_combination_id`) are the only *required* additions; the case tags
/// on the load lists and the member densities are additive with defaults,
/// so a version-4 file that predates those additions still loads.
#[derive(Serialize, Deserialize)]
pub struct ModelFileV4 {
    pub next_node_id: u32,
    pub next_member_id: u32,
    pub nodes: Vec<NodeFileV1>,
    pub members: Vec<MemberFileV4>,
    #[serde(default)]
    pub member_densities: Vec<MemberDensityFileV4>,
    pub supports: Vec<SupportFileV1>,
    #[serde(default)]
    pub load_cases: Vec<LoadCaseFileV4>,
    #[serde(default)]
    pub combinations: Vec<LoadCombinationFileV4>,
    #[serde(default)]
    pub next_case_id: u32,
    #[serde(default)]
    pub next_combination_id: u32,
    /// Case-tagged nodal loads; a missing `case` tag means load case 0.
    #[serde(default)]
    pub nodal_loads: Vec<NodalLoadFileV4>,
    /// Case-tagged member uniform loads.
    #[serde(default)]
    pub member_uniform_loads: Vec<MemberUniformLoadFileV4>,
    /// Case-tagged member point loads.
    #[serde(default)]
    pub member_point_loads: Vec<MemberPointLoadFileV4>,
    /// Display settings (units, UCS).  Additive: older files load as SI/GCS.
    #[serde(default)]
    pub settings: crate::ucs::ProjectSettings,
    /// Material library (P3, additive: older files load with none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<crate::properties::MaterialProp>,
    /// Section library (P3, additive).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<crate::properties::SectionProp>,
    /// Tapered section groups (P3, additive).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tapered_groups: Vec<crate::properties::TaperedGroup>,
    /// Boundary-tab data (P4, additive: older files load with none).
    #[serde(
        default,
        skip_serializing_if = "crate::boundary::BoundaryData::is_empty"
    )]
    pub boundary: crate::boundary::BoundaryData,
    /// Load-tab data (P5, additive: older files load with none).
    #[serde(default, skip_serializing_if = "crate::loads::LoadsData::is_empty")]
    pub loads: crate::loads::LoadsData,
    /// Plate elements + pressure loads (absent in older files).
    #[serde(default, skip_serializing_if = "crate::plate::PlateData::is_empty")]
    pub plates: crate::plate::PlateData,
    /// Solid elements + face pressure loads (absent in older files).
    #[serde(default, skip_serializing_if = "crate::solid::SolidData::is_empty")]
    pub solids: crate::solid::SolidData,
}

/// Nodal load DTO (version 4): the version-1 fields plus its case tag.
#[derive(Serialize, Deserialize)]
pub struct NodalLoadFileV4 {
    pub node_id: u32,
    #[serde(default)]
    pub case: u32,
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
    pub mx: f64,
    pub my: f64,
    pub mz: f64,
}

/// Member uniform load DTO (version 4).
#[derive(Serialize, Deserialize)]
pub struct MemberUniformLoadFileV4 {
    pub member_id: u32,
    #[serde(default)]
    pub case: u32,
    pub qx: f64,
    pub qy: f64,
    pub qz: f64,
}

/// Member point load DTO (version 4).
#[derive(Serialize, Deserialize)]
pub struct MemberPointLoadFileV4 {
    pub member_id: u32,
    #[serde(default)]
    pub case: u32,
    pub xi: f64,
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
}

/// Member mass density (kg/m³) entry, keyed by member ID.
#[derive(Serialize, Deserialize)]
pub struct MemberDensityFileV4 {
    pub member_id: u32,
    pub density: f64,
}

/// Load case DTO (version 4).
#[derive(Serialize, Deserialize)]
pub struct LoadCaseFileV4 {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub self_weight: bool,
    /// L1 self-weight factor (additive; absent = 1.0, written only
    /// when non-default so older files stay byte-identical).
    #[serde(
        default = "default_self_weight_factor",
        skip_serializing_if = "is_default_self_weight_factor"
    )]
    pub self_weight_factor: f64,
    /// L1 self-weight direction (additive; absent = -Z).
    #[serde(
        default = "default_self_weight_dir",
        skip_serializing_if = "is_default_self_weight_dir"
    )]
    pub self_weight_dir: [f64; 3],
    // CSa External Type marker persists once, in the cs_ps block.
}

fn default_self_weight_factor() -> f64 {
    EditLoadCase::DEFAULT_SELF_WEIGHT_FACTOR
}
fn is_default_self_weight_factor(v: &f64) -> bool {
    *v == EditLoadCase::DEFAULT_SELF_WEIGHT_FACTOR
}
fn default_self_weight_dir() -> [f64; 3] {
    EditLoadCase::DEFAULT_SELF_WEIGHT_DIR
}
fn is_default_self_weight_dir(v: &[f64; 3]) -> bool {
    *v == EditLoadCase::DEFAULT_SELF_WEIGHT_DIR
}

/// One term of a load combination DTO (version 4).
#[derive(Serialize, Deserialize)]
pub struct ComboTermFileV4 {
    pub case: u32,
    pub factor: f64,
}

/// Load combination DTO (version 4).
#[derive(Serialize, Deserialize)]
pub struct LoadCombinationFileV4 {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub terms: Vec<ComboTermFileV4>,
}

/// Top-level project file (version 4).
///
/// Like [`ProjectFileV3`], the `section` field is **additive and optional**.
#[derive(Serialize, Deserialize)]
pub struct ProjectFileV4 {
    pub format_version: u32,
    pub model: ModelFileV4,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<SectionDef>,
    /// Named views (snap & views round; additive, not written when empty).
    #[serde(default, skip_serializing_if = "crate::views::ProjectViews::is_empty")]
    pub views: crate::views::ProjectViews,
    /// Project Information (U4b; additive, absent in older files —
    /// the GUI then falls back to the file stem as the name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_info: Option<ProjectInfoFile>,
}

/// Project Information DTO (U4b): name + free-text description.
/// Additive optional field; old readers ignore it, old files load
/// with `None`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectInfoFile {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// Support DTO.
#[derive(Serialize, Deserialize, Clone)]
pub struct SupportFileV1 {
    pub node_id: u32,
    /// 6 DOF values: `None` = free, `Some(v)` = constrained to v.
    /// Order: Ux, Uy, Uz, Rx, Ry, Rz.
    pub dofs: [Option<f64>; 6],
}

/// Nodal load DTO.
#[derive(Serialize, Deserialize, Clone)]
pub struct NodalLoadFileV1 {
    pub node_id: u32,
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
    pub mx: f64,
    pub my: f64,
    pub mz: f64,
}

// ── V2 DTO types ─────────────────────────────────────────────────────

/// Top-level project file (version 2).
#[derive(Serialize, Deserialize)]
pub struct ProjectFileV2 {
    pub format_version: u32,
    pub model: ModelFileV2,
}

/// Model data within a project file (version 2).
#[derive(Serialize, Deserialize)]
pub struct ModelFileV2 {
    pub next_node_id: u32,
    pub next_member_id: u32,
    pub nodes: Vec<NodeFileV1>,
    pub members: Vec<MemberFileV1>,
    pub supports: Vec<SupportFileV1>,
    pub nodal_loads: Vec<NodalLoadFileV1>,
    pub member_uniform_loads: Vec<MemberUniformLoadFileV2>,
}

/// Member uniform load DTO (version 2).
#[derive(Serialize, Deserialize)]
pub struct MemberUniformLoadFileV2 {
    pub member_id: u32,
    pub qx: f64,
    pub qy: f64,
    pub qz: f64,
}

// ── V3 DTO types ─────────────────────────────────────────────────────

/// Model data within a project file (version 3).
#[derive(Serialize, Deserialize)]
pub struct ModelFileV3 {
    pub next_node_id: u32,
    pub next_member_id: u32,
    pub nodes: Vec<NodeFileV1>,
    pub members: Vec<MemberFileV1>,
    pub supports: Vec<SupportFileV1>,
    pub nodal_loads: Vec<NodalLoadFileV1>,
    pub member_uniform_loads: Vec<MemberUniformLoadFileV2>,
    pub member_point_loads: Vec<MemberPointLoadFileV3>,
}

/// Member point load DTO (version 3).
#[derive(Serialize, Deserialize)]
pub struct MemberPointLoadFileV3 {
    pub member_id: u32,
    pub xi: f64,
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
}

// ── Section-module state (additive, optional) ────────────────────────

/// Top-level project file (version 3).
///
/// The `section` field is an **additive, optional** extension: it is skipped
/// when `None` (so files written before this feature existed are byte-for-byte
/// unchanged) and defaults to `None` when absent (so old files still load).
/// Readers that do not know the field ignore it, since this format does not
/// use `deny_unknown_fields`.
#[derive(Serialize, Deserialize)]
pub struct ProjectFileV3 {
    pub format_version: u32,
    pub model: ModelFileV3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<SectionDef>,
}

// ── Errors ───────────────────────────────────────────────────────────

/// Persistence error.
#[derive(Debug, Clone, PartialEq)]
pub enum PersistenceError {
    /// File format version is not supported.
    UnsupportedVersion { found: u32, supported: u32 },
    /// JSON parsing failed.
    JsonError(String),
    /// File I/O failed.
    IoError(String),
    /// Engineering data validation failed.
    Validation(String),
    /// ID counter would overflow.
    IdExhaustion(String),
}

impl std::fmt::Display for PersistenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedVersion { found, supported } => {
                write!(
                    f,
                    "unsupported format version {found} (only version {supported} is supported)"
                )
            }
            Self::JsonError(msg) => write!(f, "JSON error: {msg}"),
            Self::IoError(msg) => write!(f, "I/O error: {msg}"),
            Self::Validation(msg) => write!(f, "validation error: {msg}"),
            Self::IdExhaustion(msg) => write!(f, "ID exhaustion: {msg}"),
        }
    }
}

impl std::error::Error for PersistenceError {}

// ── DTO conversion: EditModel → DTO ──────────────────────────────────

fn model_to_dto_v4(model: &EditModel) -> ModelFileV4 {
    let nodes: Vec<NodeFileV1> = model
        .nodes()
        .iter()
        .map(|n| NodeFileV1 {
            id: n.id.0,
            x: n.x,
            y: n.y,
            z: n.z,
        })
        .collect();

    let members: Vec<MemberFileV4> = model
        .members()
        .iter()
        .map(|m| MemberFileV4 {
            id: m.id.0,
            node_i: m.node_i.0,
            node_j: m.node_j.0,
            ref_vec: m.ref_vec,
            e: m.section.E(),
            g: m.section.G(),
            area: m.section.area(),
            iy: m.section.iy(),
            iz: m.section.iz(),
            j: m.section.j(),
            releases: fixity_to_dto(m.releases).0,
            release_springs: fixity_to_dto(m.releases).1,
            material: m.material.map(|x| x.0),
            section_id: m.section_id.map(|x| x.0),
        })
        .collect();

    // Only non-default densities are written, so a model with uniform
    // (steel) members serializes compactly and a hand-written file stays valid.
    let member_densities: Vec<MemberDensityFileV4> = model
        .members()
        .iter()
        .filter(|m| m.density != DEFAULT_DENSITY)
        .map(|m| MemberDensityFileV4 {
            member_id: m.id.0,
            density: m.density,
        })
        .collect();

    let supports: Vec<SupportFileV1> = model
        .supports()
        .iter()
        .map(|(nid, spec)| SupportFileV1 {
            node_id: nid.0,
            dofs: spec.dofs(),
        })
        .collect();

    let load_cases: Vec<LoadCaseFileV4> = model
        .load_cases()
        .iter()
        .map(|c| LoadCaseFileV4 {
            id: c.id.0,
            name: c.name.clone(),
            self_weight: c.self_weight,
            self_weight_factor: c.self_weight_factor,
            self_weight_dir: c.self_weight_dir,
        })
        .collect();

    let combinations: Vec<LoadCombinationFileV4> = model
        .combinations()
        .iter()
        .map(|c| LoadCombinationFileV4 {
            id: c.id.0,
            name: c.name.clone(),
            terms: c
                .terms
                .iter()
                .map(|t| ComboTermFileV4 {
                    case: t.case.0,
                    factor: t.factor,
                })
                .collect(),
        })
        .collect();

    // Loads carry the case they belong to, so round-tripping preserves
    // every case exactly (the active-case selection is view state, not data).
    let nodal_loads: Vec<NodalLoadFileV4> = model
        .nodal_loads_all()
        .iter()
        .map(|(nid, load, case)| NodalLoadFileV4 {
            node_id: nid.0,
            case: case.0,
            fx: load.fx,
            fy: load.fy,
            fz: load.fz,
            mx: load.mx,
            my: load.my,
            mz: load.mz,
        })
        .collect();

    let member_uniform_loads: Vec<MemberUniformLoadFileV4> = model
        .member_uniform_loads_all()
        .iter()
        .map(|(mid, load, case)| MemberUniformLoadFileV4 {
            member_id: mid.0,
            case: case.0,
            qx: load.qx,
            qy: load.qy,
            qz: load.qz,
        })
        .collect();

    let member_point_loads: Vec<MemberPointLoadFileV4> = model
        .member_point_loads_all()
        .iter()
        .map(|(mid, load, case)| MemberPointLoadFileV4 {
            member_id: mid.0,
            case: case.0,
            xi: load.xi,
            fx: load.fx,
            fy: load.fy,
            fz: load.fz,
        })
        .collect();

    ModelFileV4 {
        next_node_id: model.next_node_id(),
        next_member_id: model.next_member_id(),
        next_case_id: model.next_load_case_id(),
        next_combination_id: model.next_combination_id(),
        nodes,
        members,
        member_densities,
        supports,
        load_cases,
        combinations,
        nodal_loads,
        member_uniform_loads,
        member_point_loads,
        settings: *model.settings(),
        materials: model.materials().to_vec(),
        sections: model.sections().to_vec(),
        tapered_groups: model.tapered_groups().to_vec(),
        boundary: model.boundary().clone(),
        loads: model.loads().clone(),
        plates: model.plates().clone(),
        solids: model.solids().clone(),
    }
}
// ── DTO conversion: DTO → EditModel (with validation) ────────────────

fn dto_to_model(dto: &ModelFileV1) -> Result<EditModel, PersistenceError> {
    validate_dto(dto)?;

    let nodes: Vec<EditNode> = dto
        .nodes
        .iter()
        .map(|n| EditNode {
            id: NodeId(n.id),
            x: n.x,
            y: n.y,
            z: n.z,
        })
        .collect();

    let members: Vec<EditMember> = dto
        .members
        .iter()
        .map(|m| EditMember {
            id: MemberId(m.id),
            node_i: NodeId(m.node_i),
            node_j: NodeId(m.node_j),
            ref_vec: m.ref_vec,
            section: FrameSection3D::new(m.e, m.g, m.area, m.iy, m.iz, m.j)
                .expect("validated above"),
            density: DEFAULT_DENSITY,
            releases: [EndFixity::Rigid; 6],
            material: None,
            section_id: None,
        })
        .collect();

    let supports: Vec<(NodeId, SupportSpec)> = dto
        .supports
        .iter()
        .map(|s| (NodeId(s.node_id), SupportSpec::custom(s.dofs)))
        .collect();

    let nodal_loads: Vec<(NodeId, NodalLoadSpec)> = dto
        .nodal_loads
        .iter()
        .map(|l| {
            (
                NodeId(l.node_id),
                NodalLoadSpec {
                    fx: l.fx,
                    fy: l.fy,
                    fz: l.fz,
                    mx: l.mx,
                    my: l.my,
                    mz: l.mz,
                },
            )
        })
        .collect();

    Ok(EditModel::from_parts_single_case(
        nodes,
        members,
        supports,
        nodal_loads,
        Vec::new(),
        Vec::new(),
        dto.next_node_id,
        dto.next_member_id,
    ))
}

// ── DTO conversion: V2 DTO → EditModel (with validation) ─────────────

fn dto_v2_to_model(dto: &ModelFileV2) -> Result<EditModel, PersistenceError> {
    let v1 = ModelFileV1 {
        next_node_id: dto.next_node_id,
        next_member_id: dto.next_member_id,
        nodes: dto.nodes.clone(),
        members: dto.members.clone(),
        supports: dto.supports.clone(),
        nodal_loads: dto.nodal_loads.clone(),
    };
    validate_dto(&v1)?;

    use PersistenceError::Validation as V;

    let mut seen_member_loads = std::collections::HashSet::new();
    let member_exists = |id: u32| dto.members.iter().any(|m| m.id == id);
    for ml in &dto.member_uniform_loads {
        if !member_exists(ml.member_id) {
            return Err(V(format!(
                "member uniform load references nonexistent member {}",
                ml.member_id
            )));
        }
        if !seen_member_loads.insert(ml.member_id) {
            return Err(V(format!(
                "duplicate member uniform load for member {}",
                ml.member_id
            )));
        }
        if !ml.qx.is_finite() || !ml.qy.is_finite() || !ml.qz.is_finite() {
            return Err(V(format!(
                "member uniform load for member {} has non-finite values",
                ml.member_id
            )));
        }
    }

    let nodes: Vec<EditNode> = dto
        .nodes
        .iter()
        .map(|n| EditNode {
            id: NodeId(n.id),
            x: n.x,
            y: n.y,
            z: n.z,
        })
        .collect();

    let members: Vec<EditMember> = dto
        .members
        .iter()
        .map(|m| EditMember {
            id: MemberId(m.id),
            node_i: NodeId(m.node_i),
            node_j: NodeId(m.node_j),
            ref_vec: m.ref_vec,
            section: FrameSection3D::new(m.e, m.g, m.area, m.iy, m.iz, m.j)
                .expect("validated above"),
            density: DEFAULT_DENSITY,
            releases: [EndFixity::Rigid; 6],
            material: None,
            section_id: None,
        })
        .collect();

    let supports: Vec<(NodeId, SupportSpec)> = dto
        .supports
        .iter()
        .map(|s| (NodeId(s.node_id), SupportSpec::custom(s.dofs)))
        .collect();

    let nodal_loads: Vec<(NodeId, NodalLoadSpec)> = dto
        .nodal_loads
        .iter()
        .map(|l| {
            (
                NodeId(l.node_id),
                NodalLoadSpec {
                    fx: l.fx,
                    fy: l.fy,
                    fz: l.fz,
                    mx: l.mx,
                    my: l.my,
                    mz: l.mz,
                },
            )
        })
        .collect();

    let member_uniform_loads: Vec<(MemberId, MemberUniformLoad3D)> = dto
        .member_uniform_loads
        .iter()
        .map(|ml| {
            (
                MemberId(ml.member_id),
                MemberUniformLoad3D {
                    qx: ml.qx,
                    qy: ml.qy,
                    qz: ml.qz,
                },
            )
        })
        .collect();

    Ok(EditModel::from_parts_single_case(
        nodes,
        members,
        supports,
        nodal_loads,
        member_uniform_loads,
        Vec::new(),
        dto.next_node_id,
        dto.next_member_id,
    ))
}

// ── DTO conversion: V3 DTO → EditModel (with validation) ─────────────

fn dto_v3_to_model(dto: &ModelFileV3) -> Result<EditModel, PersistenceError> {
    let v1 = ModelFileV1 {
        next_node_id: dto.next_node_id,
        next_member_id: dto.next_member_id,
        nodes: dto.nodes.clone(),
        members: dto.members.clone(),
        supports: dto.supports.clone(),
        nodal_loads: dto.nodal_loads.clone(),
    };
    validate_dto(&v1)?;

    use PersistenceError::Validation as V;

    let member_exists = |id: u32| dto.members.iter().any(|m| m.id == id);

    let mut seen_member_loads = std::collections::HashSet::new();
    for ml in &dto.member_uniform_loads {
        if !member_exists(ml.member_id) {
            return Err(V(format!(
                "member uniform load references nonexistent member {}",
                ml.member_id
            )));
        }
        if !seen_member_loads.insert(ml.member_id) {
            return Err(V(format!(
                "duplicate member uniform load for member {}",
                ml.member_id
            )));
        }
        if !ml.qx.is_finite() || !ml.qy.is_finite() || !ml.qz.is_finite() {
            return Err(V(format!(
                "member uniform load for member {} has non-finite values",
                ml.member_id
            )));
        }
    }

    for pl in &dto.member_point_loads {
        if !member_exists(pl.member_id) {
            return Err(V(format!(
                "member point load references nonexistent member {}",
                pl.member_id
            )));
        }
        if !pl.xi.is_finite() || !pl.fx.is_finite() || !pl.fy.is_finite() || !pl.fz.is_finite() {
            return Err(V(format!(
                "member point load for member {} has non-finite values",
                pl.member_id
            )));
        }
        if !(0.0..=1.0).contains(&pl.xi) {
            return Err(V(format!(
                "member point load for member {} has xi = {} outside [0, 1]",
                pl.member_id, pl.xi
            )));
        }
    }

    let nodes: Vec<EditNode> = dto
        .nodes
        .iter()
        .map(|n| EditNode {
            id: NodeId(n.id),
            x: n.x,
            y: n.y,
            z: n.z,
        })
        .collect();

    let members: Vec<EditMember> = dto
        .members
        .iter()
        .map(|m| EditMember {
            id: MemberId(m.id),
            node_i: NodeId(m.node_i),
            node_j: NodeId(m.node_j),
            ref_vec: m.ref_vec,
            section: FrameSection3D::new(m.e, m.g, m.area, m.iy, m.iz, m.j)
                .expect("validated above"),
            density: DEFAULT_DENSITY,
            releases: [EndFixity::Rigid; 6],
            material: None,
            section_id: None,
        })
        .collect();

    let supports: Vec<(NodeId, SupportSpec)> = dto
        .supports
        .iter()
        .map(|s| (NodeId(s.node_id), SupportSpec::custom(s.dofs)))
        .collect();

    let nodal_loads: Vec<(NodeId, NodalLoadSpec)> = dto
        .nodal_loads
        .iter()
        .map(|l| {
            (
                NodeId(l.node_id),
                NodalLoadSpec {
                    fx: l.fx,
                    fy: l.fy,
                    fz: l.fz,
                    mx: l.mx,
                    my: l.my,
                    mz: l.mz,
                },
            )
        })
        .collect();

    let member_uniform_loads: Vec<(MemberId, MemberUniformLoad3D)> = dto
        .member_uniform_loads
        .iter()
        .map(|ml| {
            (
                MemberId(ml.member_id),
                MemberUniformLoad3D {
                    qx: ml.qx,
                    qy: ml.qy,
                    qz: ml.qz,
                },
            )
        })
        .collect();

    let member_point_loads: Vec<(MemberId, MemberPointLoad3D)> = dto
        .member_point_loads
        .iter()
        .map(|pl| {
            (
                MemberId(pl.member_id),
                MemberPointLoad3D {
                    xi: pl.xi,
                    fx: pl.fx,
                    fy: pl.fy,
                    fz: pl.fz,
                },
            )
        })
        .collect();

    Ok(EditModel::from_parts_single_case(
        nodes,
        members,
        supports,
        nodal_loads,
        member_uniform_loads,
        member_point_loads,
        dto.next_node_id,
        dto.next_member_id,
    ))
}

// ── DTO conversion: V4 DTO → EditModel (with validation) ─────────────

/// Convert a version-4 model DTO to an [`EditModel`], validating fully
/// before any construction (the legacy DTO-level checks in
/// [`validate_dto`] run first, so the total count of nodes / members /
/// supports and the load-to-entity references are already known sane).
fn dto_v4_to_model(dto: &ModelFileV4) -> Result<EditModel, PersistenceError> {
    use PersistenceError::Validation as V;

    // Reuse the legacy structural validation (IDs, finiteness, endpoints,
    // supports) by projecting down to a V1 view.
    validate_dto(&ModelFileV1 {
        next_node_id: dto.next_node_id,
        next_member_id: dto.next_member_id,
        nodes: dto.nodes.clone(),
        members: dto
            .members
            .iter()
            .map(|m| MemberFileV1 {
                id: m.id,
                node_i: m.node_i,
                node_j: m.node_j,
                ref_vec: m.ref_vec,
                e: m.e,
                g: m.g,
                area: m.area,
                iy: m.iy,
                iz: m.iz,
                j: m.j,
            })
            .collect(),
        supports: dto.supports.clone(),
        nodal_loads: Vec::new(),
    })?;

    let node_exists = |id: u32| dto.nodes.iter().any(|n| n.id == id);
    let member_exists = |id: u32| dto.members.iter().any(|m| m.id == id);

    // ── Load cases: non-empty, unique IDs, unique non-empty names ──
    if dto.load_cases.is_empty() {
        return Err(V("model must define at least one load case".into()));
    }
    let mut seen_case_ids = std::collections::HashSet::new();
    let mut seen_case_names = std::collections::HashSet::new();
    for c in &dto.load_cases {
        if !seen_case_ids.insert(c.id) {
            return Err(V(format!("duplicate load case ID {}", c.id)));
        }
        if c.name.trim().is_empty() {
            return Err(V(format!("load case {} has an empty name", c.id)));
        }
        if !seen_case_names.insert(c.name.clone()) {
            return Err(V(format!("duplicate load case name '{}'", c.name)));
        }
    }
    let max_case_id = dto.load_cases.iter().map(|c| c.id).max().unwrap_or(0);
    if dto.next_case_id <= max_case_id {
        return Err(V(format!(
            "next_case_id {} must exceed the largest load case ID {}",
            dto.next_case_id, max_case_id
        )));
    }

    // ── Combinations: unique IDs/names, valid case references, finite factors ──
    let mut seen_combo_ids = std::collections::HashSet::new();
    let mut seen_combo_names = std::collections::HashSet::new();
    for combo in &dto.combinations {
        if !seen_combo_ids.insert(combo.id) {
            return Err(V(format!("duplicate load combination ID {}", combo.id)));
        }
        if combo.name.trim().is_empty() {
            return Err(V(format!(
                "load combination {} has an empty name",
                combo.id
            )));
        }
        if !seen_combo_names.insert(combo.name.clone()) {
            return Err(V(format!(
                "duplicate load combination name '{}'",
                combo.name
            )));
        }
        for t in &combo.terms {
            if !dto.load_cases.iter().any(|c| c.id == t.case) {
                return Err(V(format!(
                    "load combination '{}' references unknown load case {}",
                    combo.name, t.case
                )));
            }
            if !t.factor.is_finite() {
                return Err(V(format!(
                    "load combination '{}' has a non-finite factor for case {}",
                    combo.name, t.case
                )));
            }
        }
    }
    if let Some(max_combo_id) = dto.combinations.iter().map(|c| c.id).max()
        && dto.next_combination_id <= max_combo_id
    {
        return Err(V(format!(
            "next_combination_id {} must exceed the largest combination ID {}",
            dto.next_combination_id, max_combo_id
        )));
    }

    // ── Nodal / member loads: existing owners, existing cases, finite values ──
    let case_exists = |id: u32| dto.load_cases.iter().any(|c| c.id == id);
    let mut seen_loads = std::collections::HashSet::new();
    for l in &dto.nodal_loads {
        if !node_exists(l.node_id) {
            return Err(V(format!(
                "nodal load references nonexistent node {}",
                l.node_id
            )));
        }
        if !case_exists(l.case) {
            return Err(V(format!(
                "nodal load on node {} references unknown load case {}",
                l.node_id, l.case
            )));
        }
        if !seen_loads.insert((l.node_id, l.case)) {
            return Err(V(format!(
                "duplicate nodal load on node {} in case {}",
                l.node_id, l.case
            )));
        }
        if ![l.fx, l.fy, l.fz, l.mx, l.my, l.mz]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err(V(format!(
                "nodal load on node {} has non-finite values",
                l.node_id
            )));
        }
    }

    let mut seen_uniform = std::collections::HashSet::new();
    for ml in &dto.member_uniform_loads {
        if !member_exists(ml.member_id) {
            return Err(V(format!(
                "member uniform load references nonexistent member {}",
                ml.member_id
            )));
        }
        if !case_exists(ml.case) {
            return Err(V(format!(
                "uniform load on member {} references unknown load case {}",
                ml.member_id, ml.case
            )));
        }
        if !seen_uniform.insert((ml.member_id, ml.case)) {
            return Err(V(format!(
                "duplicate uniform load on member {} in case {}",
                ml.member_id, ml.case
            )));
        }
        if ![ml.qx, ml.qy, ml.qz].iter().all(|v| v.is_finite()) {
            return Err(V(format!(
                "uniform load on member {} has non-finite values",
                ml.member_id
            )));
        }
    }

    for pl in &dto.member_point_loads {
        if !member_exists(pl.member_id) {
            return Err(V(format!(
                "member point load references nonexistent member {}",
                pl.member_id
            )));
        }
        if !case_exists(pl.case) {
            return Err(V(format!(
                "point load on member {} references unknown load case {}",
                pl.member_id, pl.case
            )));
        }
        if ![pl.xi, pl.fx, pl.fy, pl.fz].iter().all(|v| v.is_finite()) {
            return Err(V(format!(
                "point load on member {} has non-finite values",
                pl.member_id
            )));
        }
        if !(0.0..=1.0).contains(&pl.xi) {
            return Err(V(format!(
                "point load on member {} has xi = {} outside [0, 1]",
                pl.member_id, pl.xi
            )));
        }
    }

    // ── Member densities: existing members, positive and finite ──
    let mut seen_densities = std::collections::HashSet::new();
    for d in &dto.member_densities {
        if !member_exists(d.member_id) {
            return Err(V(format!(
                "density references nonexistent member {}",
                d.member_id
            )));
        }
        if !seen_densities.insert(d.member_id) {
            return Err(V(format!("duplicate density for member {}", d.member_id)));
        }
        if !d.density.is_finite() || d.density <= 0.0 {
            return Err(V(format!(
                "density for member {} must be positive and finite",
                d.member_id
            )));
        }
    }
    let density_of = |id: MemberId| -> f64 {
        dto.member_densities
            .iter()
            .find(|d| d.member_id == id.0)
            .map(|d| d.density)
            .unwrap_or(DEFAULT_DENSITY)
    };

    // ── Build the model ──
    let nodes: Vec<EditNode> = dto
        .nodes
        .iter()
        .map(|n| EditNode {
            id: NodeId(n.id),
            x: n.x,
            y: n.y,
            z: n.z,
        })
        .collect();

    let members: Vec<EditMember> = dto
        .members
        .iter()
        .map(|m| EditMember {
            id: MemberId(m.id),
            node_i: NodeId(m.node_i),
            node_j: NodeId(m.node_j),
            ref_vec: m.ref_vec,
            section: FrameSection3D::new(m.e, m.g, m.area, m.iy, m.iz, m.j)
                .expect("validated above"),
            density: density_of(MemberId(m.id)),
            releases: fixity_from_dto(m.releases, m.release_springs),
            material: m.material.map(crate::properties::MaterialId),
            section_id: m.section_id.map(crate::properties::SectionId),
        })
        .collect();

    let supports: Vec<(NodeId, SupportSpec)> = dto
        .supports
        .iter()
        .map(|s| (NodeId(s.node_id), SupportSpec::custom(s.dofs)))
        .collect();

    let load_cases: Vec<EditLoadCase> = dto
        .load_cases
        .iter()
        .map(|c| EditLoadCase {
            id: LoadCaseId(c.id),
            name: c.name.clone(),
            self_weight: c.self_weight,
            self_weight_factor: if c.self_weight_factor.is_finite() {
                c.self_weight_factor
            } else {
                EditLoadCase::DEFAULT_SELF_WEIGHT_FACTOR
            },
            self_weight_dir: {
                let d = c.self_weight_dir;
                let n = d[0].hypot(d[1]).hypot(d[2]);
                if n.is_finite() && n > 1e-12 {
                    [d[0] / n, d[1] / n, d[2] / n]
                } else {
                    EditLoadCase::DEFAULT_SELF_WEIGHT_DIR
                }
            },
        })
        .collect();

    let combinations: Vec<EditLoadCombination> = dto
        .combinations
        .iter()
        .map(|c| EditLoadCombination {
            id: LoadCaseId(c.id),
            name: c.name.clone(),
            terms: c
                .terms
                .iter()
                .map(|t| ComboTerm {
                    case: LoadCaseId(t.case),
                    factor: t.factor,
                })
                .collect(),
        })
        .collect();

    let nodal_loads: Vec<(NodeId, NodalLoadSpec, LoadCaseId)> = dto
        .nodal_loads
        .iter()
        .map(|l| {
            (
                NodeId(l.node_id),
                NodalLoadSpec {
                    fx: l.fx,
                    fy: l.fy,
                    fz: l.fz,
                    mx: l.mx,
                    my: l.my,
                    mz: l.mz,
                },
                LoadCaseId(l.case),
            )
        })
        .collect();

    let member_uniform_loads: Vec<(MemberId, MemberUniformLoad3D, LoadCaseId)> = dto
        .member_uniform_loads
        .iter()
        .map(|ml| {
            (
                MemberId(ml.member_id),
                MemberUniformLoad3D {
                    qx: ml.qx,
                    qy: ml.qy,
                    qz: ml.qz,
                },
                LoadCaseId(ml.case),
            )
        })
        .collect();

    let member_point_loads: Vec<(MemberId, MemberPointLoad3D, LoadCaseId)> = dto
        .member_point_loads
        .iter()
        .map(|pl| {
            (
                MemberId(pl.member_id),
                MemberPointLoad3D {
                    xi: pl.xi,
                    fx: pl.fx,
                    fy: pl.fy,
                    fz: pl.fz,
                },
                LoadCaseId(pl.case),
            )
        })
        .collect();

    // The active case is view state: restore the first case rather than
    // trusting a file-field that could have gone stale.
    let mut model = EditModel::from_parts(
        nodes,
        members,
        supports,
        load_cases,
        combinations,
        LoadCaseId(dto.load_cases[0].id),
        nodal_loads,
        member_uniform_loads,
        member_point_loads,
        dto.next_case_id,
        dto.next_combination_id,
        dto.next_node_id,
        dto.next_member_id,
    );
    model.set_settings(dto.settings);
    validate_properties(dto)?;
    model.set_property_parts(
        dto.materials.clone(),
        dto.sections.clone(),
        dto.tapered_groups.clone(),
    );
    // B1a: plates before boundary — surface-spring definitions
    // reference plate ids, so boundary validation needs them loaded.
    model
        .validate_plates(&dto.plates)
        .map_err(|e| PersistenceError::Validation(format!("plates: {}", e.message())))?;
    model.set_plates_parts(dto.plates.clone());
    model
        .validate_boundary(&dto.boundary)
        .map_err(|e| PersistenceError::Validation(format!("boundary: {}", e.message())))?;
    model.set_boundary_parts(dto.boundary.clone());
    model
        .validate_loads(&dto.loads)
        .map_err(|e| PersistenceError::Validation(format!("loads: {}", e.message())))?;
    model.set_loads_parts(dto.loads.clone());
    model
        .validate_solids(&dto.solids)
        .map_err(|e| PersistenceError::Validation(format!("solids: {}", e.message())))?;
    model.set_solids_parts(dto.solids.clone());
    Ok(model)
}

/// P3 property library consistency: unique numbers, valid materials,
/// every member link resolves.
fn validate_properties(dto: &ModelFileV4) -> Result<(), PersistenceError> {
    use PersistenceError::Validation as V;
    let mut mats = std::collections::BTreeSet::new();
    for m in &dto.materials {
        m.validate()
            .map_err(|e| V(format!("material {}: {e}", m.id.0)))?;
        if m.id.0 == 0 || !mats.insert(m.id.0) {
            return Err(V(format!("duplicate or zero material number {}", m.id.0)));
        }
    }
    let mut secs = std::collections::BTreeSet::new();
    for s in &dto.sections {
        let v = &s.values;
        if s.id.0 == 0 || !secs.insert(s.id.0) {
            return Err(V(format!("duplicate or zero section number {}", s.id.0)));
        }
        if ![v.area, v.iy, v.iz, v.j]
            .iter()
            .all(|x| x.is_finite() && *x > 0.0)
        {
            return Err(V(format!("section {}: non-positive properties", s.id.0)));
        }
    }
    for m in &dto.members {
        if let Some(x) = m.material
            && !mats.contains(&x)
        {
            return Err(V(format!(
                "member {} references unknown material {x}",
                m.id
            )));
        }
        if let Some(x) = m.section_id
            && !secs.contains(&x)
        {
            return Err(V(format!("member {} references unknown section {x}", m.id)));
        }
    }
    for g in &dto.tapered_groups {
        if let Some(x) = g.sections.iter().find(|x| !secs.contains(&x.0)) {
            return Err(V(format!(
                "tapered group '{}' references unknown section {}",
                g.name, x.0
            )));
        }
    }
    Ok(())
}

// ── Validation ───────────────────────────────────────────────────────

/// Validate a DTO before converting to EditModel.
fn validate_dto(dto: &ModelFileV1) -> Result<(), PersistenceError> {
    use PersistenceError::Validation as V;

    // ── Unique node IDs ──
    let mut seen_nodes = std::collections::HashSet::new();
    for n in &dto.nodes {
        if !seen_nodes.insert(n.id) {
            return Err(V(format!("duplicate node ID {}", n.id)));
        }
    }

    // ── Unique member IDs ──
    let mut seen_members = std::collections::HashSet::new();
    for m in &dto.members {
        if !seen_members.insert(m.id) {
            return Err(V(format!("duplicate member ID {}", m.id)));
        }
    }

    // ── Finite node coordinates ──
    for n in &dto.nodes {
        if !n.x.is_finite() || !n.y.is_finite() || !n.z.is_finite() {
            return Err(V(format!("node {} has non-finite coordinates", n.id)));
        }
    }

    // ── Valid member endpoints, no self-connection, no zero-length ──
    let node_exists = |id: u32| seen_nodes.contains(&id);
    for m in &dto.members {
        if m.node_i == m.node_j {
            return Err(V(format!(
                "member {} is self-connected (node_i == node_j == {})",
                m.id, m.node_i
            )));
        }
        if !node_exists(m.node_i) {
            return Err(V(format!(
                "member {} references nonexistent node_i {}",
                m.id, m.node_i
            )));
        }
        if !node_exists(m.node_j) {
            return Err(V(format!(
                "member {} references nonexistent node_j {}",
                m.id, m.node_j
            )));
        }
        let ni = dto.nodes.iter().find(|n| n.id == m.node_i).unwrap();
        let nj = dto.nodes.iter().find(|n| n.id == m.node_j).unwrap();
        let dx = nj.x - ni.x;
        let dy = nj.y - ni.y;
        let dz = nj.z - ni.z;
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        if len < 1e-12 {
            return Err(V(format!("member {} has zero length", m.id)));
        }
    }

    // ── Valid section parameters ──
    for m in &dto.members {
        for (label, val) in [
            ("E", m.e),
            ("G", m.g),
            ("area", m.area),
            ("Iy", m.iy),
            ("Iz", m.iz),
            ("J", m.j),
        ] {
            if !val.is_finite() {
                return Err(V(format!(
                    "member {} has non-finite section {}",
                    m.id, label
                )));
            }
            if val <= 0.0 {
                return Err(V(format!(
                    "member {} has non-positive section {} = {}",
                    m.id, label, val
                )));
            }
        }
    }

    // ── Valid reference vectors ──
    for m in &dto.members {
        if !m.ref_vec.iter().all(|v| v.is_finite()) {
            return Err(V(format!(
                "member {} has non-finite reference vector",
                m.id
            )));
        }
        let norm = (m.ref_vec[0] * m.ref_vec[0]
            + m.ref_vec[1] * m.ref_vec[1]
            + m.ref_vec[2] * m.ref_vec[2])
            .sqrt();
        if norm < 1e-12 {
            return Err(V(format!("member {} has zero reference vector", m.id)));
        }
        // Check not parallel to member axis.
        let ni = dto.nodes.iter().find(|n| n.id == m.node_i).unwrap();
        let nj = dto.nodes.iter().find(|n| n.id == m.node_j).unwrap();
        let axis = [nj.x - ni.x, nj.y - ni.y, nj.z - ni.z];
        let axis_norm = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        let axis_unit = [
            axis[0] / axis_norm,
            axis[1] / axis_norm,
            axis[2] / axis_norm,
        ];
        let ref_unit = [
            m.ref_vec[0] / norm,
            m.ref_vec[1] / norm,
            m.ref_vec[2] / norm,
        ];
        let cross = [
            axis_unit[1] * ref_unit[2] - axis_unit[2] * ref_unit[1],
            axis_unit[2] * ref_unit[0] - axis_unit[0] * ref_unit[2],
            axis_unit[0] * ref_unit[1] - axis_unit[1] * ref_unit[0],
        ];
        let sin_angle = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
        if sin_angle < 1e-8 {
            return Err(V(format!(
                "member {} has reference vector parallel to member axis",
                m.id
            )));
        }
    }

    // ── Valid support references, no duplicates ──
    let mut seen_supports = std::collections::HashSet::new();
    for s in &dto.supports {
        if !node_exists(s.node_id) {
            return Err(V(format!(
                "support references nonexistent node {}",
                s.node_id
            )));
        }
        if !seen_supports.insert(s.node_id) {
            return Err(V(format!("duplicate support for node {}", s.node_id)));
        }
        for (i, dof) in s.dofs.iter().enumerate() {
            if let Some(v) = dof
                && !v.is_finite()
            {
                return Err(V(format!(
                    "support for node {} has non-finite DOF {}",
                    s.node_id, i
                )));
            }
        }
    }

    // ── Valid nodal loads, no duplicates ──
    let mut seen_loads = std::collections::HashSet::new();
    for l in &dto.nodal_loads {
        if !node_exists(l.node_id) {
            return Err(V(format!(
                "nodal load references nonexistent node {}",
                l.node_id
            )));
        }
        if !seen_loads.insert(l.node_id) {
            return Err(V(format!("duplicate nodal load for node {}", l.node_id)));
        }
        let load = NodalLoadSpec {
            fx: l.fx,
            fy: l.fy,
            fz: l.fz,
            mx: l.mx,
            my: l.my,
            mz: l.mz,
        };
        if !load.is_finite() {
            return Err(V(format!(
                "nodal load for node {} has non-finite values",
                l.node_id
            )));
        }
    }

    // ── ID counters must exceed all existing IDs ──
    for n in &dto.nodes {
        if dto.next_node_id <= n.id {
            return Err(V(format!(
                "next_node_id {} is not greater than existing node ID {}",
                dto.next_node_id, n.id
            )));
        }
    }
    for m in &dto.members {
        if dto.next_member_id <= m.id {
            return Err(V(format!(
                "next_member_id {} is not greater than existing member ID {}",
                dto.next_member_id, m.id
            )));
        }
    }

    Ok(())
}

// ── Non-finite checking serializer (X4a) ─────────────────────────────
//
// `serde_json` silently writes NaN / ±∞ as `null`, which is
// indistinguishable from a legitimate `Option::None` on reload — a
// support prescribed value `Some(∞)` or an infinite coefficient
// would come back as "free" / default without any error.  Saving
// therefore goes through this checking serializer: it builds the
// same JSON value tree `serde_json::to_string_pretty` would write
// (field order preserved, identical pretty layout and number
// spelling), but `serialize_f32` / `serialize_f64` refuse
// non-finite values, naming the field path.  Legitimate `null`
// (`Option::None`, unit) is untouched.  The refusal happens in
// `serialize_project_full_info`, i.e. before `write_atomic`, so a
// refused save leaves the existing file byte-identical.

/// JSON value tree built by [`CheckingSerializer`].
enum CheckedValue {
    Null,
    Bool(bool),
    /// Already-spelled JSON number.
    Number(String),
    String(String),
    Array(Vec<CheckedValue>),
    Object(Vec<(String, CheckedValue)>),
}

impl CheckedValue {
    /// Pretty-print exactly like `serde_json::to_string_pretty`
    /// (two-space indent, `": "` separator, empty containers inline).
    fn write_pretty(&self, indent: usize, out: &mut String) {
        match self {
            CheckedValue::Null => out.push_str("null"),
            CheckedValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            CheckedValue::Number(n) => out.push_str(n),
            CheckedValue::String(s) => {
                out.push_str(&serde_json::to_string(s).expect("string escaping cannot fail"));
            }
            CheckedValue::Array(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    out.push_str(&"  ".repeat(indent + 1));
                    item.write_pretty(indent + 1, out);
                    if i + 1 < items.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&"  ".repeat(indent));
                out.push(']');
            }
            CheckedValue::Object(entries) => {
                if entries.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                for (i, (k, v)) in entries.iter().enumerate() {
                    out.push_str(&"  ".repeat(indent + 1));
                    out.push_str(&serde_json::to_string(k).expect("string escaping cannot fail"));
                    out.push_str(": ");
                    v.write_pretty(indent + 1, out);
                    if i + 1 < entries.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&"  ".repeat(indent));
                out.push('}');
            }
        }
    }
}

/// Serializer error carrying the named refusal message.
#[derive(Debug)]
struct CheckingError(String);

impl std::fmt::Display for CheckingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CheckingError {}

impl serde::ser::Error for CheckingError {
    fn custom<T: std::fmt::Display>(msg: T) -> Self {
        CheckingError(msg.to_string())
    }
}

/// `serde::Serializer` producing a [`CheckedValue`]; `path` is the
/// dotted field path used to name a non-finite value.
struct CheckingSerializer {
    path: String,
}

impl CheckingSerializer {
    fn child(&self, segment: &str) -> Self {
        CheckingSerializer {
            path: if self.path.is_empty() {
                segment.to_string()
            } else {
                format!("{}.{}", self.path, segment)
            },
        }
    }
    fn index_child(&self, index: usize) -> Self {
        CheckingSerializer {
            path: format!("{}[{}]", self.path, index),
        }
    }
    fn non_finite(&self, what: &str) -> CheckingError {
        CheckingError(format!(
            "non-finite number ({what}) at {}; save refused — fix that value first \
             (writing it would silently become null)",
            if self.path.is_empty() {
                "<root>"
            } else {
                &self.path
            }
        ))
    }
}

macro_rules! checking_int {
    ($name:ident, $ty:ty) => {
        fn $name(self, v: $ty) -> Result<CheckedValue, CheckingError> {
            Ok(CheckedValue::Number(v.to_string()))
        }
    };
}

impl serde::Serializer for CheckingSerializer {
    type Ok = CheckedValue;
    type Error = CheckingError;
    type SerializeSeq = CheckingSeq;
    type SerializeTuple = CheckingSeq;
    type SerializeTupleStruct = CheckingSeq;
    type SerializeTupleVariant = CheckingTupleVariant;
    type SerializeMap = CheckingMap;
    type SerializeStruct = CheckingMap;
    type SerializeStructVariant = CheckingStructVariant;

    fn serialize_bool(self, v: bool) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Bool(v))
    }
    checking_int!(serialize_i8, i8);
    checking_int!(serialize_i16, i16);
    checking_int!(serialize_i32, i32);
    checking_int!(serialize_i64, i64);
    checking_int!(serialize_i128, i128);
    checking_int!(serialize_u8, u8);
    checking_int!(serialize_u16, u16);
    checking_int!(serialize_u32, u32);
    checking_int!(serialize_u64, u64);
    checking_int!(serialize_u128, u128);
    fn serialize_f32(self, v: f32) -> Result<CheckedValue, CheckingError> {
        self.serialize_f64(f64::from(v))
    }
    fn serialize_f64(self, v: f64) -> Result<CheckedValue, CheckingError> {
        if !v.is_finite() {
            return Err(self.non_finite(if v.is_nan() {
                "NaN"
            } else if v > 0.0 {
                "+infinity"
            } else {
                "-infinity"
            }));
        }
        // Same spelling as serde_json (ryu shortest round-trip).
        Ok(CheckedValue::Number(
            serde_json::Number::from_f64(v)
                .expect("finite f64 is a JSON number")
                .to_string(),
        ))
    }
    fn serialize_char(self, v: char) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::String(v.to_string()))
    }
    fn serialize_str(self, v: &str) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::String(v.to_string()))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Array(
            v.iter()
                .map(|b| CheckedValue::Number(b.to_string()))
                .collect(),
        ))
    }
    fn serialize_none(self) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Null)
    }
    fn serialize_some<T: ?Sized + Serialize>(
        self,
        value: &T,
    ) -> Result<CheckedValue, CheckingError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Null)
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Null)
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::String(variant.to_string()))
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<CheckedValue, CheckingError> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Object(vec![(
            variant.to_string(),
            value.serialize(self.child(variant))?,
        )]))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<CheckingSeq, CheckingError> {
        Ok(CheckingSeq {
            path: self.path,
            items: Vec::with_capacity(len.unwrap_or(0)),
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<CheckingSeq, CheckingError> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<CheckingSeq, CheckingError> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<CheckingTupleVariant, CheckingError> {
        Ok(CheckingTupleVariant {
            variant: variant.to_string(),
            seq: CheckingSeq {
                path: self.child(variant).path,
                items: Vec::with_capacity(len),
            },
        })
    }
    fn serialize_map(self, len: Option<usize>) -> Result<CheckingMap, CheckingError> {
        Ok(CheckingMap {
            path: self.path,
            entries: Vec::with_capacity(len.unwrap_or(0)),
            pending_key: None,
        })
    }
    fn serialize_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<CheckingMap, CheckingError> {
        self.serialize_map(Some(len))
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<CheckingStructVariant, CheckingError> {
        Ok(CheckingStructVariant {
            variant: variant.to_string(),
            map: CheckingMap {
                path: self.child(variant).path,
                entries: Vec::with_capacity(len),
                pending_key: None,
            },
        })
    }
}

struct CheckingSeq {
    path: String,
    items: Vec<CheckedValue>,
}

impl serde::ser::SerializeSeq for CheckingSeq {
    type Ok = CheckedValue;
    type Error = CheckingError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CheckingError> {
        let ser = CheckingSerializer {
            path: self.path.clone(),
        }
        .index_child(self.items.len());
        self.items.push(value.serialize(ser)?);
        Ok(())
    }
    fn end(self) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Array(self.items))
    }
}

impl serde::ser::SerializeTuple for CheckingSeq {
    type Ok = CheckedValue;
    type Error = CheckingError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CheckingError> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<CheckedValue, CheckingError> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl serde::ser::SerializeTupleStruct for CheckingSeq {
    type Ok = CheckedValue;
    type Error = CheckingError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CheckingError> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<CheckedValue, CheckingError> {
        serde::ser::SerializeSeq::end(self)
    }
}

struct CheckingTupleVariant {
    variant: String,
    seq: CheckingSeq,
}

impl serde::ser::SerializeTupleVariant for CheckingTupleVariant {
    type Ok = CheckedValue;
    type Error = CheckingError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CheckingError> {
        serde::ser::SerializeSeq::serialize_element(&mut self.seq, value)
    }
    fn end(self) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Object(vec![(
            self.variant,
            CheckedValue::Array(self.seq.items),
        )]))
    }
}

struct CheckingMap {
    path: String,
    entries: Vec<(String, CheckedValue)>,
    pending_key: Option<String>,
}

impl CheckingMap {
    fn push_value<T: ?Sized + Serialize>(
        &mut self,
        key: String,
        value: &T,
    ) -> Result<(), CheckingError> {
        let ser = CheckingSerializer {
            path: self.path.clone(),
        }
        .child(&key);
        let v = value.serialize(ser)?;
        self.entries.push((key, v));
        Ok(())
    }
}

impl serde::ser::SerializeMap for CheckingMap {
    type Ok = CheckedValue;
    type Error = CheckingError;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), CheckingError> {
        self.pending_key = Some(key.serialize(CheckingKeySerializer {
            path: self.path.clone(),
        })?);
        Ok(())
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CheckingError> {
        let key = self
            .pending_key
            .take()
            .ok_or_else(|| CheckingError("map value without key".into()))?;
        self.push_value(key, value)
    }
    fn serialize_entry<K: ?Sized + Serialize, V: ?Sized + Serialize>(
        &mut self,
        key: &K,
        value: &V,
    ) -> Result<(), CheckingError> {
        let key = key.serialize(CheckingKeySerializer {
            path: self.path.clone(),
        })?;
        self.push_value(key, value)
    }
    fn end(self) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Object(self.entries))
    }
}

impl serde::ser::SerializeStruct for CheckingMap {
    type Ok = CheckedValue;
    type Error = CheckingError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), CheckingError> {
        self.push_value(key.to_string(), value)
    }
    fn end(self) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Object(self.entries))
    }
}

struct CheckingStructVariant {
    variant: String,
    map: CheckingMap,
}

impl serde::ser::SerializeStructVariant for CheckingStructVariant {
    type Ok = CheckedValue;
    type Error = CheckingError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), CheckingError> {
        serde::ser::SerializeStruct::serialize_field(&mut self.map, key, value)
    }
    fn end(self) -> Result<CheckedValue, CheckingError> {
        Ok(CheckedValue::Object(vec![(
            self.variant,
            CheckedValue::Object(self.map.entries),
        )]))
    }
}

/// Map-key serializer: JSON object keys are strings; integer / bool
/// keys spell as their JSON text (as `serde_json` does), float keys
/// are refused when non-finite.
struct CheckingKeySerializer {
    path: String,
}

macro_rules! checking_key_int {
    ($name:ident, $ty:ty) => {
        fn $name(self, v: $ty) -> Result<String, CheckingError> {
            Ok(v.to_string())
        }
    };
}

impl serde::Serializer for CheckingKeySerializer {
    type Ok = String;
    type Error = CheckingError;
    type SerializeSeq = serde::ser::Impossible<String, CheckingError>;
    type SerializeTuple = serde::ser::Impossible<String, CheckingError>;
    type SerializeTupleStruct = serde::ser::Impossible<String, CheckingError>;
    type SerializeTupleVariant = serde::ser::Impossible<String, CheckingError>;
    type SerializeMap = serde::ser::Impossible<String, CheckingError>;
    type SerializeStruct = serde::ser::Impossible<String, CheckingError>;
    type SerializeStructVariant = serde::ser::Impossible<String, CheckingError>;

    fn serialize_bool(self, v: bool) -> Result<String, CheckingError> {
        Ok(v.to_string())
    }
    checking_key_int!(serialize_i8, i8);
    checking_key_int!(serialize_i16, i16);
    checking_key_int!(serialize_i32, i32);
    checking_key_int!(serialize_i64, i64);
    checking_key_int!(serialize_i128, i128);
    checking_key_int!(serialize_u8, u8);
    checking_key_int!(serialize_u16, u16);
    checking_key_int!(serialize_u32, u32);
    checking_key_int!(serialize_u64, u64);
    checking_key_int!(serialize_u128, u128);
    fn serialize_f32(self, v: f32) -> Result<String, CheckingError> {
        self.serialize_f64(f64::from(v))
    }
    fn serialize_f64(self, v: f64) -> Result<String, CheckingError> {
        if !v.is_finite() {
            return Err(CheckingSerializer { path: self.path }.non_finite("map key"));
        }
        Ok(serde_json::Number::from_f64(v)
            .expect("finite f64 is a JSON number")
            .to_string())
    }
    fn serialize_char(self, v: char) -> Result<String, CheckingError> {
        Ok(v.to_string())
    }
    fn serialize_str(self, v: &str) -> Result<String, CheckingError> {
        Ok(v.to_string())
    }
    fn serialize_bytes(self, _v: &[u8]) -> Result<String, CheckingError> {
        Err(CheckingError("bytes cannot be a JSON object key".into()))
    }
    fn serialize_none(self) -> Result<String, CheckingError> {
        Err(CheckingError("null cannot be a JSON object key".into()))
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<String, CheckingError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<String, CheckingError> {
        Err(CheckingError("unit cannot be a JSON object key".into()))
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<String, CheckingError> {
        Err(CheckingError("unit cannot be a JSON object key".into()))
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<String, CheckingError> {
        Ok(variant.to_string())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<String, CheckingError> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<String, CheckingError> {
        Err(CheckingError(
            "enum variant cannot be a JSON object key".into(),
        ))
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, CheckingError> {
        Err(CheckingError("sequence cannot be a JSON object key".into()))
    }
    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, CheckingError> {
        Err(CheckingError("tuple cannot be a JSON object key".into()))
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, CheckingError> {
        Err(CheckingError("tuple cannot be a JSON object key".into()))
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, CheckingError> {
        Err(CheckingError(
            "enum variant cannot be a JSON object key".into(),
        ))
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, CheckingError> {
        Err(CheckingError("map cannot be a JSON object key".into()))
    }
    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, CheckingError> {
        Err(CheckingError("struct cannot be a JSON object key".into()))
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, CheckingError> {
        Err(CheckingError(
            "enum variant cannot be a JSON object key".into(),
        ))
    }
}

/// Serialize `value` to pretty JSON, refusing non-finite floats by
/// field path (X4a).  Byte-identical to
/// `serde_json::to_string_pretty` for finite values.
fn to_string_pretty_checked<T: Serialize>(value: &T) -> Result<String, PersistenceError> {
    let tree = value
        .serialize(CheckingSerializer {
            path: String::new(),
        })
        .map_err(|e| PersistenceError::Validation(e.0))?;
    let mut out = String::new();
    tree.write_pretty(0, &mut out);
    Ok(out)
}

// ── Serialization API ───────────────────────────────────────────────

/// A project loaded from disk: the structural model plus the optional
/// Section-module state stored alongside it.
///
/// `section` is `None` for project files written before the section state was
/// persisted (or when the writing app had no section to store).
pub struct LoadedProject {
    pub model: EditModel,
    pub section: Option<SectionDef>,
    /// The file was Y-up (format ≤ 4) and the model has been rotated to Z-up.
    pub converted_from_y_up: bool,
    /// Named views saved with the project (empty for older files).
    pub views: crate::views::ProjectViews,
    /// Project Information saved with the project (U4b; `None`
    /// for older files).
    pub project_info: Option<ProjectInfoFile>,
}

/// Serialize an EditModel to a JSON string (no section state).
pub fn serialize_project(model: &EditModel) -> Result<String, PersistenceError> {
    serialize_project_with_section(model, None)
}

/// Serialize an EditModel plus optional Section-module state to JSON.
///
/// The section is an **additive, optional** top-level field, so a call with
/// `None` produces exactly the same bytes as [`serialize_project`].
pub fn serialize_project_with_section(
    model: &EditModel,
    section: Option<&SectionDef>,
) -> Result<String, PersistenceError> {
    serialize_project_full(model, section, &crate::views::ProjectViews::default())
}

/// Serialize the model, the optional Section-module state and the named
/// views.  With no named views the bytes equal
/// [`serialize_project_with_section`].
pub fn serialize_project_full(
    model: &EditModel,
    section: Option<&SectionDef>,
    views: &crate::views::ProjectViews,
) -> Result<String, PersistenceError> {
    serialize_project_full_info(model, section, views, None)
}

/// Serialize with Project Information (U4b).  `None` produces
/// exactly the same bytes as [`serialize_project_full`].
pub fn serialize_project_full_info(
    model: &EditModel,
    section: Option<&SectionDef>,
    views: &crate::views::ProjectViews,
    project_info: Option<&ProjectInfoFile>,
) -> Result<String, PersistenceError> {
    let file = ProjectFileV4 {
        format_version: CURRENT_FORMAT_VERSION,
        model: model_to_dto_v4(model),
        section: section.cloned(),
        views: views.clone(),
        project_info: project_info.cloned(),
    };
    // X4a: refuse non-finite values here, before write_atomic,
    // instead of letting serde_json write them as null.
    to_string_pretty_checked(&file)
}

/// Deserialize a JSON string to an EditModel (dropping any section state).
///
/// Supports version 1 (legacy, no member loads), version 2 (member
/// uniform loads only), version 3 (member uniform and point loads), and
/// version 4 (current: named load cases, load combinations, self-weight
/// toggles, per-member density).
pub fn deserialize_project(json: &str) -> Result<EditModel, PersistenceError> {
    Ok(deserialize_loaded_project(json)?.model)
}

/// Deserialize a JSON string into a [`LoadedProject`] (model + section state).
///
/// Version 1 and 2 files carry no section state; version 3 files may or may
/// not (the field is optional), so both old-style and new-style payloads load.
pub fn deserialize_loaded_project(json: &str) -> Result<LoadedProject, PersistenceError> {
    let (mut loaded, version) = deserialize_raw(json)?;
    if version <= LAST_Y_UP_FORMAT_VERSION {
        crate::zup::convert_y_up_model(&mut loaded.model);
        loaded.converted_from_y_up = true;
        // Older files were analysed without shear deformation: keep their
        // results (the option can be switched on in Structure Type); the
        // automatic section FEM is off too, so edited sections keep J.
        loaded.model.set_shear_deformation_raw(false);
    }
    Ok(loaded)
}

/// Parse without the Y-up → Z-up conversion: `(project, format version)`.
/// Test and migration helper; the model is in the file's own convention.
pub fn deserialize_raw(json: &str) -> Result<(LoadedProject, u32), PersistenceError> {
    #[derive(Deserialize)]
    struct VersionProbe {
        format_version: u32,
    }

    let probe: VersionProbe =
        serde_json::from_str(json).map_err(|e| PersistenceError::JsonError(e.to_string()))?;

    match probe.format_version {
        1 => {
            let file: ProjectFileV1 = serde_json::from_str(json)
                .map_err(|e| PersistenceError::JsonError(e.to_string()))?;
            Ok((
                LoadedProject {
                    model: dto_to_model(&file.model)?,
                    section: None,
                    converted_from_y_up: false,
                    views: Default::default(),
                    project_info: None,
                },
                1,
            ))
        }
        2 => {
            let file: ProjectFileV2 = serde_json::from_str(json)
                .map_err(|e| PersistenceError::JsonError(e.to_string()))?;
            Ok((
                LoadedProject {
                    model: dto_v2_to_model(&file.model)?,
                    section: None,
                    converted_from_y_up: false,
                    views: Default::default(),
                    project_info: None,
                },
                2,
            ))
        }
        3 => {
            let file: ProjectFileV3 = serde_json::from_str(json)
                .map_err(|e| PersistenceError::JsonError(e.to_string()))?;
            Ok((
                LoadedProject {
                    model: dto_v3_to_model(&file.model)?,
                    section: file.section,
                    converted_from_y_up: false,
                    views: Default::default(),
                    project_info: None,
                },
                3,
            ))
        }
        4 | 5 => {
            let file: ProjectFileV4 = serde_json::from_str(json)
                .map_err(|e| PersistenceError::JsonError(e.to_string()))?;
            Ok((
                LoadedProject {
                    model: dto_v4_to_model(&file.model)?,
                    section: file.section,
                    converted_from_y_up: false,
                    views: file.views.sanitized(),
                    project_info: file.project_info,
                },
                probe.format_version,
            ))
        }
        found => Err(PersistenceError::UnsupportedVersion {
            found,
            supported: CURRENT_FORMAT_VERSION,
        }),
    }
}

/// Write `contents` to `path` via a temporary file, then rename atomically.
/// (Also used by the GUI for its settings file.)
///
/// The parent directory is created if necessary.  On Windows, rename-over-
/// existing is not guaranteed atomic, but is the best available strategy
/// without requiring filesystem locks.
pub fn write_atomic(path: &Path, contents: &str) -> Result<(), PersistenceError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| PersistenceError::IoError(e.to_string()))?;
    }

    let mut tmp_path = path.to_path_buf();
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "tmp".to_string());
    tmp_path.set_file_name(format!(".{file_name}.tmp"));

    std::fs::write(&tmp_path, contents.as_bytes())
        .map_err(|e| PersistenceError::IoError(e.to_string()))?;

    std::fs::rename(&tmp_path, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        PersistenceError::IoError(e.to_string())
    })?;

    Ok(())
}

/// Save an EditModel to a `.apm` file (no section state).
pub fn save_project(path: &Path, model: &EditModel) -> Result<(), PersistenceError> {
    save_project_with_section(path, model, None)
}

/// Save an EditModel plus optional Section-module state to a `.apm` file.
///
/// Writes to a temporary file first, then renames atomically.
pub fn save_project_with_section(
    path: &Path,
    model: &EditModel,
    section: Option<&SectionDef>,
) -> Result<(), PersistenceError> {
    let json = serialize_project_with_section(model, section)?;
    write_atomic(path, &json)
}

/// Save the model, Section-module state and named views (atomic write).
pub fn save_project_full(
    path: &Path,
    model: &EditModel,
    section: Option<&SectionDef>,
    views: &crate::views::ProjectViews,
) -> Result<(), PersistenceError> {
    save_project_full_info(path, model, section, views, None)
}

/// Save with Project Information (U4b; atomic write).
pub fn save_project_full_info(
    path: &Path,
    model: &EditModel,
    section: Option<&SectionDef>,
    views: &crate::views::ProjectViews,
    project_info: Option<&ProjectInfoFile>,
) -> Result<(), PersistenceError> {
    let json = serialize_project_full_info(model, section, views, project_info)?;
    write_atomic(path, &json)
}

/// Load an EditModel from a `.apm` file (dropping any section state).
pub fn load_project(path: &Path) -> Result<EditModel, PersistenceError> {
    Ok(load_project_with_section(path)?.model)
}

/// Load a [`LoadedProject`] (model + section state) from a `.apm` file.
///
/// Reads and validates the file fully before returning.  Does not modify any
/// existing model — the caller is responsible for transactional replacement.
pub fn load_project_with_section(path: &Path) -> Result<LoadedProject, PersistenceError> {
    let contents =
        std::fs::read_to_string(path).map_err(|e| PersistenceError::IoError(e.to_string()))?;
    deserialize_loaded_project(&contents)
}

// ── Project path resolution (Open / Save) ────────────────────────────

/// Choose the project path for an Open / Save operation.
///
/// A non-empty `typed` path (exactly what the user entered in the "Project
/// file" field) always wins; otherwise the caller-provided `known` path — the
/// current project path, or the one remembered from a previous session — is
/// used.  Returns `None` when neither is usable, so the caller can instead
/// guide the user to enter a path (rather than dead-ending with an error).
///
/// Whitespace-only input counts as empty.  This is the single, testable rule
/// behind "Open / Save never dead-end".
pub fn choose_project_path(typed: &str, known: Option<&Path>) -> Option<PathBuf> {
    let typed = typed.trim();
    if !typed.is_empty() {
        Some(PathBuf::from(typed))
    } else {
        known.map(Path::to_path_buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit_model::{EditModel, MemberId, NodalLoadSpec, SupportSpec};
    use crate::section_def::{MaterialPreset, SectionKind, SectionMaterial, SectionParams};

    fn sample_model() -> EditModel {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(3.0, 0.0, 0.0).unwrap();
        m.add_member(a, b).unwrap();
        m.set_member_section(MemberId(0), 200e9, 80e9, 1e-3, 2e-6, 1e-6, 3e-6)
            .unwrap();
        m.set_support(a, SupportSpec::fixed()).unwrap();
        m.set_support(b, SupportSpec::pinned()).unwrap();
        m.set_nodal_load(
            b,
            NodalLoadSpec {
                fx: 0.0,
                fy: 0.0,
                fz: -1000.0,
                mx: 0.0,
                my: 0.0,
                mz: 0.0,
            },
        )
        .unwrap();
        m
    }

    #[test]
    fn settings_round_trip_and_old_files_default_to_si() {
        use crate::ucs::{CoordMode, ProjectSettings, Ucs};
        use crate::units::{ForceUnit, LengthUnit, UnitSystem};
        let mut m = sample_model();
        let s = ProjectSettings {
            units: UnitSystem::new(ForceUnit::KN, LengthUnit::Mm),
            ucs: Ucs::from_origin_angle([1.0, 2.0, 0.0], 30.0).unwrap(),
            coord_mode: CoordMode::Ucs,
        };
        let fp = m.fingerprint();
        let rev = m.revision();
        m.set_settings(s);
        assert_eq!(m.revision(), rev, "settings are not engineering data");
        assert_ne!(m.fingerprint(), fp, "but they make the project dirty");
        let json = serialize_project(&m).unwrap();
        assert!(json.contains("\"settings\""));
        let m2 = deserialize_project(&json).unwrap();
        assert_eq!(*m2.settings(), s);
        // A file written before P2 has no `settings` key → SI / GCS.
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v["model"].as_object_mut().unwrap().remove("settings");
        let old = deserialize_project(&v.to_string()).unwrap();
        assert_eq!(*old.settings(), ProjectSettings::default());
        assert_eq!(old.nodes().len(), 2);
    }

    #[test]
    fn project_info_round_trip_and_absent_in_old_files() {
        // U4b: name + description persist additively; files
        // without the field load with project_info = None, and
        // serializing with None is byte-identical to the old
        // full serializer.
        let m = sample_model();
        let views = crate::views::ProjectViews::default();
        let info = ProjectInfoFile {
            name: "Bridge A".to_string(),
            description: "two-span".to_string(),
        };
        let json = serialize_project_full_info(&m, None, &views, Some(&info)).unwrap();
        let loaded = deserialize_loaded_project(&json).unwrap();
        assert_eq!(loaded.project_info, Some(info));
        let plain = serialize_project_full(&m, None, &views).unwrap();
        assert!(!plain.contains("project_info"));
        let loaded_old = deserialize_loaded_project(&plain).unwrap();
        assert_eq!(loaded_old.project_info, None);
    }

    #[test]
    fn round_trip_empty() {
        let m = EditModel::new();
        let json = serialize_project(&m).unwrap();
        let m2 = deserialize_project(&json).unwrap();
        assert_eq!(m2.nodes().len(), 0);
        assert_eq!(m2.members().len(), 0);
        assert_eq!(m2.next_node_id(), 0);
        assert_eq!(m2.next_member_id(), 0);
    }

    #[test]
    fn round_trip_sample() {
        let m = sample_model();
        let json = serialize_project(&m).unwrap();
        let m2 = deserialize_project(&json).unwrap();

        assert_eq!(m2.nodes().len(), 2);
        assert_eq!(m2.members().len(), 1);
        assert_eq!(m2.supports().len(), 2);
        assert_eq!(m2.nodal_loads().len(), 1);

        assert_eq!(m2.nodes()[0].id, m.nodes()[0].id);
        assert_eq!(m2.nodes()[1].id, m.nodes()[1].id);
        assert_eq!(m2.members()[0].id, m.members()[0].id);
        assert_eq!(m2.next_node_id(), m.next_node_id());
        assert_eq!(m2.next_member_id(), m.next_member_id());
    }

    #[test]
    fn stable_id_preservation() {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(1.0, 0.0, 0.0).unwrap();
        let c = m.add_node(2.0, 0.0, 0.0).unwrap();
        m.delete_node(b).unwrap();
        let d = m.add_node(3.0, 0.0, 0.0).unwrap();

        let json = serialize_project(&m).unwrap();
        let m2 = deserialize_project(&json).unwrap();

        let ids: Vec<u32> = m2.nodes().iter().map(|n| n.id.0).collect();
        assert!(ids.contains(&a.0));
        assert!(!ids.contains(&b.0));
        assert!(ids.contains(&c.0));
        assert!(ids.contains(&d.0));
        assert_eq!(m2.next_node_id(), m.next_node_id());
    }

    #[test]
    fn deterministic_serialization() {
        let m = sample_model();
        let j1 = serialize_project(&m).unwrap();
        let j2 = serialize_project(&m).unwrap();
        assert_eq!(j1, j2);
    }

    #[test]
    fn unsupported_version_rejected() {
        let json = r#"{"format_version":99,"model":{"next_node_id":0,"next_member_id":0,"nodes":[],"members":[],"supports":[],"nodal_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::UnsupportedVersion { .. }));
    }

    #[test]
    fn malformed_json_rejected() {
        let json = r#"{"format_version":1,"model":invalid}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::JsonError(_)));
    }

    #[test]
    fn duplicate_node_id_rejected() {
        let json = r#"{"format_version":1,"model":{"next_node_id":2,"next_member_id":0,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0},{"id":0,"x":1.0,"y":0.0,"z":0.0}],"members":[],"supports":[],"nodal_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::Validation(_)));
    }

    #[test]
    fn missing_member_endpoint_rejected() {
        let json = r#"{"format_version":1,"model":{"next_node_id":1,"next_member_id":1,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0}],"members":[{"id":0,"node_i":0,"node_j":5,"ref_vec":[0.0,0.0,1.0],"e":200e9,"g":80e9,"area":1e-3,"iy":2e-6,"iz":1e-6,"j":3e-6}],"supports":[],"nodal_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::Validation(_)));
    }

    #[test]
    fn invalid_section_rejected() {
        let json = r#"{"format_version":1,"model":{"next_node_id":2,"next_member_id":1,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0},{"id":1,"x":1.0,"y":0.0,"z":0.0}],"members":[{"id":0,"node_i":0,"node_j":1,"ref_vec":[0.0,0.0,1.0],"e":-1.0,"g":80e9,"area":1e-3,"iy":2e-6,"iz":1e-6,"j":3e-6}],"supports":[],"nodal_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::Validation(_)));
    }

    #[test]
    fn invalid_ref_vec_rejected() {
        let json = r#"{"format_version":1,"model":{"next_node_id":2,"next_member_id":1,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0},{"id":1,"x":1.0,"y":0.0,"z":0.0}],"members":[{"id":0,"node_i":0,"node_j":1,"ref_vec":[0.0,0.0,0.0],"e":200e9,"g":80e9,"area":1e-3,"iy":2e-6,"iz":1e-6,"j":3e-6}],"supports":[],"nodal_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::Validation(_)));
    }

    #[test]
    fn invalid_support_reference_rejected() {
        let json = r#"{"format_version":1,"model":{"next_node_id":1,"next_member_id":0,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0}],"members":[],"supports":[{"node_id":5,"dofs":[null,null,null,null,null,null]}],"nodal_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::Validation(_)));
    }

    #[test]
    fn duplicate_support_rejected() {
        let json = r#"{"format_version":1,"model":{"next_node_id":1,"next_member_id":0,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0}],"members":[],"supports":[{"node_id":0,"dofs":[0.0,0.0,0.0,0.0,0.0,0.0]},{"node_id":0,"dofs":[0.0,0.0,0.0,null,null,null]}],"nodal_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::Validation(_)));
    }

    #[test]
    fn next_id_below_existing_rejected() {
        let json = r#"{"format_version":1,"model":{"next_node_id":1,"next_member_id":0,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0},{"id":2,"x":1.0,"y":0.0,"z":0.0}],"members":[],"supports":[],"nodal_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::Validation(_)));
    }

    #[test]
    fn filesystem_round_trip() {
        let dir = std::env::temp_dir();
        let path = dir.join("test_apm_phase150.apm");

        let m = sample_model();
        save_project(&path, &m).unwrap();
        let m2 = load_project(&path).unwrap();

        assert_eq!(m2.nodes().len(), 2);
        assert_eq!(m2.members().len(), 1);
        assert_eq!(m2.nodes()[0].id, m.nodes()[0].id);
        assert_eq!(m2.members()[0].id, m.members()[0].id);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn non_finite_save_refused_named_and_file_unchanged() {
        // X4a: Some(inf) support value / infinite coefficient must
        // refuse the save by field path instead of writing null
        // (indistinguishable from a legitimate Option::None), and
        // the refusal precedes write_atomic: the existing file
        // stays byte-identical.
        let path = std::env::temp_dir().join("test_x4a_non_finite.apm");
        let good = sample_model();
        save_project(&path, &good).unwrap();
        let before = std::fs::read(&path).unwrap();
        // Normal model still saves / reopens unchanged, and its
        // legitimate nulls (pinned rotations) survive.
        let reopened = load_project(&path).unwrap();
        assert_eq!(
            serialize_project(&reopened).unwrap(),
            serialize_project(&good).unwrap()
        );

        let mut bad = sample_model();
        bad.set_support(
            NodeId(0),
            SupportSpec::custom([Some(f64::INFINITY), None, None, None, None, None]),
        )
        .unwrap();
        let err = save_project(&path, &bad).unwrap_err().to_string();
        assert!(
            err.contains("non-finite") && err.contains("supports"),
            "{err}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);

        let mut bad2 = sample_model();
        let mut loads = bad2.loads().clone();
        loads.psc.coeffs.gamma0 = f64::INFINITY;
        bad2.set_loads_parts(loads);
        let err = save_project(&path, &bad2).unwrap_err().to_string();
        assert!(
            err.contains("non-finite") && err.contains("gamma0"),
            "{err}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn failed_load_preserves_existing_file() {
        let dir = std::env::temp_dir();
        let path_good = dir.join("test_good_phase150.apm");
        let path_bad = dir.join("test_bad_phase150.apm");

        let m = sample_model();
        save_project(&path_good, &m).unwrap();
        std::fs::write(&path_bad, b"not valid json").unwrap();

        assert!(load_project(&path_bad).is_err());
        let m2 = load_project(&path_good).unwrap();
        assert_eq!(m2.nodes().len(), 2);

        let _ = std::fs::remove_file(&path_good);
        let _ = std::fs::remove_file(&path_bad);
    }

    // ── App settings ─────────────────────────────────────────────────

    // ── Project path resolution (Open / Save) ────────────────────────────

    #[test]
    fn choose_project_path_prefers_the_typed_path() {
        let known = PathBuf::from("remembered.apm");
        assert_eq!(
            choose_project_path("  typed.apm  ", Some(&known)),
            Some(PathBuf::from("typed.apm")),
            "a typed path wins, trimmed, over the known path"
        );
    }

    #[test]
    fn choose_project_path_falls_back_to_the_known_path() {
        let known = PathBuf::from("remembered.apm");
        assert_eq!(choose_project_path("", Some(&known)), Some(known.clone()));
        assert_eq!(
            choose_project_path("   ", Some(&known)),
            Some(known),
            "whitespace-only input counts as empty"
        );
    }

    #[test]
    fn choose_project_path_is_none_when_nothing_is_known() {
        assert_eq!(choose_project_path("", None), None);
        assert_eq!(choose_project_path("  ", None), None);
    }

    // ── Layout preset (additive extension of the settings file) ─────────

    // ── Section state in the project file ─────────────────────────────

    fn sample_section() -> SectionDef {
        SectionDef {
            kind: SectionKind::IBeam,
            params: SectionParams {
                height: 300.0,
                width: 150.0,
                web_thickness: 7.0,
                thickness: 10.0,
                radius: 12.0,
                ..SectionKind::IBeam.default_params()
            },
            material: SectionMaterial {
                preset: MaterialPreset::Steel,
                custom_e: 210e9,
                custom_nu: 0.3,
            },
        }
    }

    /// Named views ride along in the project file; without any the file is
    /// byte-identical to the old writer, and old files load with none.
    #[test]
    fn named_views_in_project_round_trip() {
        use crate::views::{ProjectViews, ViewState};
        let model = sample_model();
        let plain = serialize_project_with_section(&model, None).unwrap();
        assert_eq!(
            serialize_project_full(&model, None, &ProjectViews::default()).unwrap(),
            plain
        );
        assert!(!plain.contains("\"views\""));
        assert!(deserialize_loaded_project(&plain).unwrap().views.is_empty());
        let mut views = ProjectViews::default();
        let v = ViewState {
            target: [1.5, -2.0, 3.25],
            azimuth: 0.7,
            elevation: -0.2,
            distance: 42.0,
            fov: 0.9,
            ortho: false,
        };
        views.save("Pier 2", v).unwrap();
        views.save("Deck", ViewState { ortho: true, ..v }).unwrap();
        let json = serialize_project_full(&model, None, &views).unwrap();
        let back = deserialize_loaded_project(&json).unwrap();
        assert_eq!(back.views, views);
        assert_eq!(back.model.fingerprint(), model.fingerprint());
        // Invalid entries from a hand-edited file are dropped on load.
        let bad = json.replace("42.0", "-1.0");
        assert!(deserialize_loaded_project(&bad).unwrap().views.is_empty());
    }

    #[test]
    fn dxf_underlay_ref_in_project_round_trip() {
        use crate::dxf_model::UnderlayRef;
        use crate::views::ProjectViews;
        let model = sample_model();
        let plain = serialize_project(&model).unwrap();
        assert!(!plain.contains("underlays"));
        // Older file (no underlays key) loads with none.
        assert!(
            deserialize_loaded_project(&plain)
                .unwrap()
                .views
                .underlays
                .is_empty()
        );
        let mut views = ProjectViews::default();
        views.underlays.push(UnderlayRef {
            offset: [1.0, 2.0, 3.0],
            scale: 0.5,
            rotation_deg: 30.0,
            opacity: 0.4,
            ..UnderlayRef::new("drawings/plan.dxf".into(), 0.001, 48)
        });
        let json = serialize_project_full(&model, None, &views).unwrap();
        assert!(json.contains("\"underlays\""));
        // Path + transform only: no drawing content is embedded.
        assert!(!json.contains("LWPOLYLINE"));
        let back = deserialize_loaded_project(&json).unwrap();
        assert_eq!(back.views.underlays, views.underlays);
        assert_eq!(back.model.fingerprint(), model.fingerprint());
        // A missing underlay file is not a load error (the GUI marks
        // it invalid); hand-edited junk values are sanitised.
        let bad = json.replace("0.4", "9.0");
        let back = deserialize_loaded_project(&bad).unwrap();
        assert_eq!(back.views.underlays[0].opacity, 1.0);
    }

    #[test]
    fn cs_view_options_and_legends_round_trip_and_defaults_are_not_written() {
        use crate::result_view::{
            CsViewOptions, InactiveStyle, LegendSettings, OutOfRange, StageResultSource,
        };
        use crate::views::ProjectViews;
        let model = sample_model();
        let plain = serialize_project_with_section(&model, None).unwrap();
        let mut views = ProjectViews::default();
        // Default legend entries are dropped: still byte-identical.
        views.set_legend("displacement", LegendSettings::default());
        assert_eq!(serialize_project_full(&model, None, &views).unwrap(), plain);
        views.cs = CsViewOptions {
            inactive_style: InactiveStyle::Wireframe,
            show_unborn: false,
            highlight_new: true,
            result_source: StageResultSource::Increment,
        };
        views.set_legend(
            "plate:Mx",
            LegendSettings {
                manual: true,
                min: -12.5,
                max: 30.0,
                auto_divisions: false,
                divisions: 6,
                symmetric: false,
                out_of_range: OutOfRange::Magenta,
                // PP1 legend layout fields round-trip too.
                orientation: crate::result_view::LegendOrientation::Horizontal,
                length_px: 320.0,
                offset_x: 40.0,
                offset_y: 28.0,
                // U4c2 transient linkage range is never persisted.
                linked_range: Some((-99.0, 99.0)),
            },
        );
        // PP1 post-viz settings ride along; defaults stay unwritten.
        views.post_viz = crate::result_view::PostVizSettings {
            contour_levels: 12,
            probe_samples: 81,
            ..Default::default()
        };
        let json = serialize_project_full(&model, None, &views).unwrap();
        assert!(json.contains("\"views\""));
        assert!(json.contains("\"post_viz\""));
        assert!(!json.contains("linked_range"), "transient range not saved");
        let back = deserialize_loaded_project(&json).unwrap();
        assert_eq!(back.views, views);
        assert_eq!(back.model.fingerprint(), model.fingerprint());
    }

    /// Table filter/sort/column preferences (tail round G) ride in the
    /// "views" block; defaults are not written and old files load none.
    #[test]
    fn table_prefs_in_project_round_trip() {
        use crate::table_view::{ColumnFilter, FilterMode, SortKey, TablePrefs};
        use crate::views::ProjectViews;
        let model = sample_model();
        let plain = serialize_project_with_section(&model, None).unwrap();
        let mut views = ProjectViews::default();
        views.set_table_prefs("node", TablePrefs::default());
        assert_eq!(serialize_project_full(&model, None, &views).unwrap(), plain);
        assert!(
            deserialize_loaded_project(&plain)
                .unwrap()
                .views
                .tables
                .is_empty()
        );
        let mut prefs = TablePrefs::default();
        let mut f = ColumnFilter::new(1);
        f.mode = FilterMode::Range;
        f.min = "-1".into();
        f.max = "2.5".into();
        prefs.filters.push(f);
        prefs.sort.push(SortKey {
            column: 0,
            descending: true,
        });
        prefs.hidden = vec![2];
        prefs.order = vec![0, 2, 1];
        views.set_table_prefs("node", prefs.clone());
        let json = serialize_project_full(&model, None, &views).unwrap();
        assert!(json.contains("\"tables\""));
        let back = deserialize_loaded_project(&json).unwrap();
        assert_eq!(back.views, views);
        assert_eq!(back.views.table_prefs("node"), prefs);
        assert_eq!(back.model.fingerprint(), model.fingerprint());
    }

    /// Mesh-quality thresholds (quick-wins round) ride in the "views"
    /// block; defaults are not written and old files load defaults.
    #[test]
    fn mesh_quality_thresholds_in_project_round_trip() {
        use crate::mesh_gen::QualityThresholds;
        use crate::views::ProjectViews;
        let model = sample_model();
        let plain = serialize_project_with_section(&model, None).unwrap();
        assert!(!plain.contains("mesh_quality"));
        assert!(
            deserialize_loaded_project(&plain)
                .unwrap()
                .views
                .mesh_quality
                .is_default()
        );
        let mut views = ProjectViews::default();
        views.mesh_quality = QualityThresholds {
            max_aspect_ratio: 8.0,
            max_skewness: 0.7,
            ..Default::default()
        };
        let json = serialize_project_full(&model, None, &views).unwrap();
        assert!(json.contains("\"mesh_quality\""));
        let back = deserialize_loaded_project(&json).unwrap();
        assert_eq!(back.views, views);
        assert_eq!(back.views.mesh_quality.max_aspect_ratio, 8.0);
    }

    #[test]
    fn section_def_in_project_round_trip() {
        let model = sample_model();
        let section = sample_section();
        let json = serialize_project_with_section(&model, Some(&section)).unwrap();
        let loaded = deserialize_loaded_project(&json).unwrap();
        assert_eq!(loaded.model.nodes().len(), model.nodes().len());
        assert_eq!(loaded.section, Some(section));
    }

    #[test]
    fn section_def_filesystem_round_trip() {
        let path = std::env::temp_dir().join("test_section_state_round_trip.apm");
        let model = sample_model();
        let section = sample_section();
        save_project_with_section(&path, &model, Some(&section)).unwrap();
        let loaded = load_project_with_section(&path).unwrap();
        assert_eq!(loaded.section, Some(section));
        assert_eq!(loaded.model.members().len(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn serialized_project_without_section_omits_field() {
        // Backward compatibility: the legacy API must not emit the new field,
        // so files written before this feature are byte-for-byte unchanged.
        let json = serialize_project(&sample_model()).unwrap();
        assert!(!json.contains("\"section\""), "{json}");
    }

    #[test]
    fn old_style_v3_payload_loads_without_section() {
        // A version-3 file with no `section` key (as written before this feature).
        let json = r#"{"format_version":3,"model":{"next_node_id":2,"next_member_id":1,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0},{"id":1,"x":3.0,"y":0.0,"z":0.0}],"members":[{"id":0,"node_i":0,"node_j":1,"ref_vec":[0.0,0.0,1.0],"e":200e9,"g":80e9,"area":1e-3,"iy":2e-6,"iz":1e-6,"j":3e-6}],"supports":[],"nodal_loads":[],"member_uniform_loads":[],"member_point_loads":[]}}"#;
        let loaded = deserialize_loaded_project(json).unwrap();
        assert!(loaded.section.is_none());
        assert_eq!(loaded.model.n_members(), 1);
    }

    #[test]
    fn old_style_v1_payload_loads_without_section() {
        let json = r#"{"format_version":1,"model":{"next_node_id":2,"next_member_id":1,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0},{"id":1,"x":3.0,"y":0.0,"z":0.0}],"members":[{"id":0,"node_i":0,"node_j":1,"ref_vec":[0.0,0.0,1.0],"e":200e9,"g":80e9,"area":1e-3,"iy":2e-6,"iz":1e-6,"j":3e-6}],"supports":[],"nodal_loads":[]}}"#;
        let loaded = deserialize_loaded_project(json).unwrap();
        assert!(loaded.section.is_none());
        assert_eq!(loaded.model.n_members(), 1);
    }

    #[test]
    fn unknown_fields_in_project_file_are_ignored() {
        // Forward compatibility: a future writer that adds fields must not
        // break this reader.
        let json = r#"{"format_version":3,"future_extra":42,"model":{"next_node_id":0,"next_member_id":0,"nodes":[],"members":[],"supports":[],"nodal_loads":[],"member_uniform_loads":[],"member_point_loads":[]}}"#;
        let loaded = deserialize_loaded_project(json).unwrap();
        assert!(loaded.section.is_none());
        assert_eq!(loaded.model.n_nodes(), 0);
    }
    // ── Version-4 load cases / combinations / releases ─────────────────

    #[test]
    fn v4_round_trips_load_cases_combinations_and_releases() {
        use crate::edit_model::{ComboTerm, LoadCaseId};

        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(4.0, 0.0, 0.0).unwrap();
        let mem = m.add_member(a, b).unwrap();
        m.set_member_density(mem, 2700.0).unwrap();
        m.set_member_releases(
            mem,
            [
                EndFixity::Rigid,
                EndFixity::Rigid,
                EndFixity::Rigid,
                EndFixity::Pin,
                EndFixity::Pin,
                EndFixity::Pin,
            ],
        )
        .unwrap();
        m.set_member_uniform_load(mem, MemberUniformLoad3D::new(0.0, -1e3, 0.0))
            .unwrap();
        let ll = m.add_load_case("LL").unwrap();
        m.set_nodal_load(
            b,
            crate::edit_model::NodalLoadSpec::new(0.0, -5e3, 0.0, 0.0, 0.0, 0.0),
        )
        .unwrap();
        m.set_case_self_weight(ll, true).unwrap();
        let combo = m.add_load_combination("1.35DL+1.4LL").unwrap();
        m.set_combination_terms(
            combo,
            vec![
                ComboTerm {
                    case: LoadCaseId(0),
                    factor: 1.35,
                },
                ComboTerm {
                    case: ll,
                    factor: 1.4,
                },
            ],
        )
        .unwrap();

        let json = serialize_project(&m).unwrap();
        assert!(json.contains("\"format_version\": 5"));
        let back = deserialize_project(&json).unwrap();

        // Cases, loads, self-weight and combinations survive.
        assert_eq!(back.n_load_cases(), 2);
        assert_eq!(back.load_cases()[1].name, "LL");
        assert!(back.load_case(ll).unwrap().self_weight);
        assert_eq!(back.nodal_loads_in(ll).len(), 1);
        assert_eq!(back.nodal_loads_in(LoadCaseId(0)).len(), 0);
        assert_eq!(back.member_uniform_loads().len(), 1);
        assert_eq!(back.member_density(mem), Some(2700.0));

        // Releases survive exactly.
        assert_eq!(
            back.member_releases(mem),
            Some([
                EndFixity::Rigid,
                EndFixity::Rigid,
                EndFixity::Rigid,
                EndFixity::Pin,
                EndFixity::Pin,
                EndFixity::Pin
            ])
        );
        assert_eq!(
            back.combination(combo).unwrap().terms.len(),
            2,
            "duplicate cases merge on write"
        );
        assert!((back.combination(combo).unwrap().terms[1].factor - 1.4).abs() < 1e-15);

        // The restored model solves identically (same fingerprint).
        assert_eq!(back.fingerprint(), m.fingerprint());
    }

    #[test]
    fn spring_fixity_round_trip_and_fingerprint() {
        // B3a: release_springs additive field round-trips; changing
        // k changes the fingerprint (pitfall 6); a file without the
        // field (old program) still loads pins losslessly.
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(3.0, 0.0, 0.0).unwrap();
        let mem = m.add_member(a, b).unwrap();
        m.set_member_releases(
            mem,
            [
                EndFixity::Spring(3.0e6),
                EndFixity::Pin,
                EndFixity::Rigid,
                EndFixity::Rigid,
                EndFixity::Spring(4.0e6),
                EndFixity::Rigid,
            ],
        )
        .unwrap();
        let json = serialize_project(&m).unwrap();
        assert!(json.contains("release_springs"), "{json}");
        let back = deserialize_project(&json).unwrap();
        assert_eq!(back.member_releases(mem), m.member_releases(mem));
        assert_eq!(back.fingerprint(), m.fingerprint());
        // Stiffness change dirties fingerprint + revision.
        let (fp, rev) = (m.fingerprint(), m.revision());
        let mut r = m.member_releases(mem).unwrap();
        r[0] = EndFixity::Spring(3.5e6);
        m.set_member_releases(mem, r).unwrap();
        assert_ne!(m.fingerprint(), fp);
        assert_eq!(m.revision(), rev + 1);
        // Invalid spring rejected.
        r[0] = EndFixity::Spring(-1.0);
        assert!(m.set_member_releases(mem, r).is_err());
        r[0] = EndFixity::Spring(f64::NAN);
        assert!(m.set_member_releases(mem, r).is_err());
    }

    #[test]
    fn v3_files_load_with_default_releases_and_density() {
        let json = r#"{"format_version":3,"model":{"next_node_id":2,"next_member_id":1,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0},{"id":1,"x":3.0,"y":0.0,"z":0.0}],"members":[{"id":0,"node_i":0,"node_j":1,"ref_vec":[0.0,0.0,1.0],"e":200e9,"g":80e9,"area":1e-3,"iy":2e-6,"iz":1e-6,"j":3e-6}],"supports":[{"node_id":0,"dofs":[0.0,0.0,0.0,null,null,null]}],"nodal_loads":[{"node_id":1,"fx":0.0,"fy":-1000.0,"fz":0.0,"mx":0.0,"my":0.0,"mz":0.0}],"member_uniform_loads":[],"member_point_loads":[]}}"#;
        let m = deserialize_project(json).unwrap();
        let mem = MemberId(0);
        assert_eq!(m.member_releases(mem), Some([EndFixity::Rigid; 6]));
        assert_eq!(m.member_density(mem), Some(DEFAULT_DENSITY));
        assert_eq!(m.n_load_cases(), 1);
        assert_eq!(m.nodal_loads_in(LoadCaseId(0)).len(), 1);
        // (Solving this particular two-node cantilever would be a mechanism —
        // the pinned support leaves the beam's rotations unrestrained — so
        // only the migration of the data is asserted here.)
    }

    #[test]
    fn v4_member_without_release_field_defaults_to_rigid() {
        let json = r#"{"format_version":4,"model":{"next_node_id":2,"next_member_id":1,"next_case_id":1,"next_combination_id":0,"nodes":[{"id":0,"x":0.0,"y":0.0,"z":0.0},{"id":1,"x":3.0,"y":0.0,"z":0.0}],"members":[{"id":0,"node_i":0,"node_j":1,"ref_vec":[0.0,0.0,1.0],"e":200e9,"g":80e9,"area":1e-3,"iy":2e-6,"iz":1e-6,"j":3e-6}],"supports":[{"node_id":0,"dofs":[0.0,0.0,0.0,null,null,null]}],"load_cases":[{"id":0,"name":"DL"}],"combinations":[],"nodal_loads":[{"node_id":1,"fx":0.0,"fy":-1000.0,"fz":0.0,"mx":0.0,"my":0.0,"mz":0.0,"case":0}],"member_uniform_loads":[],"member_point_loads":[]}}"#;
        let m = deserialize_project(json).unwrap();
        assert_eq!(m.member_releases(MemberId(0)), Some([EndFixity::Rigid; 6]));
        assert_eq!(m.member_density(MemberId(0)), Some(DEFAULT_DENSITY));
    }

    #[test]
    fn v4_rejects_an_empty_load_case_list() {
        let json = r#"{"format_version":4,"model":{"next_node_id":1,"next_member_id":0,"next_case_id":0,"next_combination_id":0,"nodes":[],"members":[],"supports":[],"load_cases":[],"combinations":[],"nodal_loads":[],"member_uniform_loads":[],"member_point_loads":[]}}"#;
        let err = deserialize_project(json).unwrap_err();
        assert!(matches!(err, PersistenceError::Validation(_)));
        assert!(err.to_string().contains("load case"));
    }
}
