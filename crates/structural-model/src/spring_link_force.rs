//! V2a: **spring / link force recovery** — point springs, general
//! springs, elastic links, general-link spring types (General /
//! Comp.-only / Tens.-only) and seismic devices (equivalent-linear
//! static force, partial) recovered per linear static case and Add
//! combination, for the result tables + CSV.
//!
//! Identity: the solver model carries no source labels, so
//! [`EditModel::spring_link_identity`] builds a **full identity
//! registry** of every solver spring / link (manual classes, the
//! generated surface / soil springs, rigid links and Rigid-type
//! general links included) in assembly order, and
//! [`validate_identity`] checks it against the assembled solver
//! model in the release path: every solver spring / link index is
//! covered exactly once and the object at that index must match the
//! registry entry's node(s), stiffness, direction flag, reference
//! vector / DOF mask exactly.  Assembly-order drift therefore
//! errors out instead of silently labelling a force with the wrong
//! spring / link.  Report rows store their class / id / name /
//! node identity in-row (never re-joined against the current
//! boundary lists by index).
//!
//! Force conventions (also in the table headers):
//! - point / general springs: `F = −K·u` acting **on the node**, in
//!   the node axes (global when the node has no local axes);
//! - elastic / general links / devices: `F = k·δ` in the **link
//!   local axes**, `δ` from the solver's single kinematics helper
//!   `elastic_link_deformation` (the same recovery TH2a's
//!   general-link force channels use: `Fx > 0` = tension, swapping
//!   i / j flips `δ`);
//! - one-way components released by the B2a iteration report
//!   **exactly zero** force (the residual slack stiffness force is
//!   ignored, noted in the report); general-spring couplings from a
//!   released DOF are dropped with it (the `D·K·D` limit);
//! - combinations superpose per-case rows (Add only; envelope /
//!   Abs / SRSS / interval combinations are cleared with a note
//!   row) and a component active in one case and released in
//!   another is `mixed`, never `|=`-merged into `released`.
//!
//! Not covered (labelled partial): Rigid constraint forces (the
//! V2b rigid-force table), surface / soil springs (existing B1a /
//! B1b tables), stage /
//! spectrum / moving-load / modal / nonlinear / time-history
//! forces (the table lists ST + CB only; TH2a channels cover
//! general-link time histories), envelope combinations.

use std::collections::{HashMap, HashSet};

use nx_i18n::trf;
use structural_analysis::{FrameModel3D, Link3D};

use crate::boundary::SpringKind;
use crate::edit_model::{EditError, EditModel, NodeId};
use crate::soil_spring::GeneratedSoilSpring;
use crate::surface_spring::GeneratedSurfaceSpring;

/// Boundary class of an identity-registry entry / force row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SpringLinkClass {
    PointSpring,
    GeneralSpring,
    ElasticLink,
    GeneralLink,
    /// Seismic isolation / damping device (equivalent-linear).
    SeismicDevice,
    /// Generated surface spring (identity only; B1a table reports it).
    SurfaceSpring,
    /// Generated soil spring (identity only; B1b table reports it).
    SoilSpring,
    /// Rigid link slave (identity only; constraint force is V2b).
    RigidLink,
    /// Rigid-type general link (identity only; V2b).
    GeneralLinkRigid,
    /// Rigid-diaphragm storey constraint (identity only; assembled
    /// after the boundary links by `apply_diaphragms`).
    DiaphragmLink,
}

impl SpringLinkClass {
    /// Localised class label for tables.
    pub fn label(self) -> String {
        match self {
            SpringLinkClass::PointSpring => trf!("Point spring", "点弹簧"),
            SpringLinkClass::GeneralSpring => trf!("General spring", "通用弹簧"),
            SpringLinkClass::ElasticLink => trf!("Elastic link", "弹性连接"),
            SpringLinkClass::GeneralLink => trf!("General link", "一般连接"),
            SpringLinkClass::SeismicDevice => trf!("Seismic device", "隔震装置"),
            SpringLinkClass::SurfaceSpring => trf!("Surface spring", "面弹簧"),
            SpringLinkClass::SoilSpring => trf!("Soil spring", "土弹簧"),
            SpringLinkClass::RigidLink => trf!("Rigid link", "刚性连接"),
            SpringLinkClass::GeneralLinkRigid => trf!("General link (Rigid)", "一般连接（刚性）"),
            SpringLinkClass::DiaphragmLink => trf!("Rigid diaphragm", "刚性楼板"),
        }
    }

    /// Whether rows of this class appear in the V2a force table.
    pub fn reported(self) -> bool {
        matches!(
            self,
            SpringLinkClass::PointSpring
                | SpringLinkClass::GeneralSpring
                | SpringLinkClass::ElasticLink
                | SpringLinkClass::GeneralLink
                | SpringLinkClass::SeismicDevice
        )
    }

    /// Sign / axis convention note for the table header.
    pub fn convention(self) -> &'static str {
        match self {
            SpringLinkClass::PointSpring | SpringLinkClass::GeneralSpring => {
                "F=-K*u on node, node axes"
            }
            _ => "F=k*delta, link local axes, Fx>0 tension",
        }
    }
}

/// Solver object an entry acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpringLinkTarget {
    Spring(usize),
    Link(usize),
}

/// Unreleased stiffness / constraint data of an entry, as assembled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpringLinkBase {
    /// Point spring diagonal `[SDx … SRz]` (node axes).
    Diag([f64; 6]),
    /// General spring matrix (node axes).
    Matrix([[f64; 6]; 6]),
    /// Elastic / general link / device `[SDx … SRz]` (link axes).
    LinkK([f64; 6]),
    /// Generated surface spring: unit normal + stiffness.
    Surface { n: [f64; 3], k: f64 },
    /// Generated soil spring `(Kx, Ky)` in global X / Y.
    Soil(f64, f64),
    /// Rigid constraint DOF mask.
    Rigid([bool; 6]),
}

impl SpringLinkBase {
    /// Components that can release (`k_a > 0`, ascending).
    fn releasable(self) -> Vec<usize> {
        match self {
            SpringLinkBase::Diag(k) | SpringLinkBase::LinkK(k) => {
                (0..6).filter(|&a| k[a] > 0.0).collect()
            }
            SpringLinkBase::Matrix(k) => (0..6).filter(|&a| k[a][a] > 0.0).collect(),
            _ => Vec::new(),
        }
    }
}

/// One identity-registry entry: a user boundary object and the
/// solver spring / link it assembled into.
#[derive(Debug, Clone, PartialEq)]
pub struct SpringLinkEntry {
    pub class: SpringLinkClass,
    /// Index in its source list (boundary list / expansion order).
    pub source_index: usize,
    /// User-facing number: link / device / definition id, otherwise
    /// the node id.
    pub id: u32,
    /// Property / definition / device-kind name (empty otherwise).
    pub name: String,
    pub node_i: u32,
    pub node_j: Option<u32>,
    pub node_i_index: usize,
    pub node_j_index: Option<usize>,
    pub kind: SpringKind,
    /// Type label (`Linear` / `Comp.-only` / `General` / …).
    pub type_label: String,
    pub target: SpringLinkTarget,
    pub base: SpringLinkBase,
    /// Link reference vector (elastic classes; zeros otherwise).
    pub ref_vec: [f64; 3],
}

impl SpringLinkEntry {
    fn describe(&self) -> String {
        format!(
            "{} #{} (source {}, N{}{})",
            self.class.label(),
            self.id,
            self.source_index,
            self.node_i,
            self.node_j.map_or(String::new(), |j| format!("-N{j}"))
        )
    }

    /// Expected solver spring matrix of a spring entry, mirroring
    /// `apply_boundary` (surface / soil expansions included).
    fn expected_spring_matrix(&self, fm: &FrameModel3D) -> [[f64; 6]; 6] {
        let mut m = [[0.0; 6]; 6];
        match self.base {
            SpringLinkBase::Diag(k) => {
                for a in 0..6 {
                    m[a][a] = k[a];
                }
            }
            SpringLinkBase::Matrix(k) => return k,
            SpringLinkBase::Surface { n, k } => {
                let vertical = n[0].abs() < 1e-12 && n[1].abs() < 1e-12;
                if vertical && fm.node_axes(self.node_i_index).is_none() {
                    m[2][2] = k;
                } else {
                    let v = match fm.node_axes(self.node_i_index) {
                        Some(r) => [
                            r[0][0] * n[0] + r[0][1] * n[1] + r[0][2] * n[2],
                            r[1][0] * n[0] + r[1][1] * n[1] + r[1][2] * n[2],
                            r[2][0] * n[0] + r[2][1] * n[1] + r[2][2] * n[2],
                        ],
                        None => n,
                    };
                    for a in 0..3 {
                        for c in 0..3 {
                            m[a][c] = k * v[a] * v[c];
                        }
                    }
                }
            }
            SpringLinkBase::Soil(kx, ky) => match fm.node_axes(self.node_i_index) {
                None => {
                    m[0][0] = kx;
                    m[1][1] = ky;
                }
                Some(r) => {
                    let d = [kx, ky, 0.0];
                    for a in 0..3 {
                        for c in 0..3 {
                            m[a][c] = (0..3).map(|t| r[a][t] * d[t] * r[c][t]).sum();
                        }
                    }
                }
            },
            _ => {}
        }
        m
    }
}

/// Formal release-path identity validation: every solver spring /
/// link is covered exactly once and matches its registry entry
/// exactly (node(s), stiffness, direction flag, ref vector / DOF
/// mask).  Any assembly-order drift is an error here, never a
/// silently mislabelled force.
pub fn validate_identity(entries: &[SpringLinkEntry], fm: &FrameModel3D) -> Result<(), String> {
    let mut springs: HashSet<usize> = HashSet::new();
    let mut links: HashSet<usize> = HashSet::new();
    for e in entries {
        match e.target {
            SpringLinkTarget::Spring(i) => {
                if !springs.insert(i) {
                    return Err(format!(
                        "spring/link identity: solver spring {i} claimed twice ({})",
                        e.describe()
                    ));
                }
                let s = fm.springs().get(i).ok_or_else(|| {
                    format!(
                        "spring/link identity: solver spring {i} missing for {}",
                        e.describe()
                    )
                })?;
                if s.node != e.node_i_index
                    || s.only != e.kind.to_solver()
                    || s.k != e.expected_spring_matrix(fm)
                {
                    return Err(format!(
                        "spring/link identity: solver spring {i} does not match {} \
                         (node {} vs {}, direction {:?} vs {:?}, stiffness differs: {}) — \
                         assembly order drift, refusing to label forces",
                        e.describe(),
                        s.node,
                        e.node_i_index,
                        s.only,
                        e.kind.to_solver(),
                        s.k != e.expected_spring_matrix(fm)
                    ));
                }
            }
            SpringLinkTarget::Link(i) => {
                if !links.insert(i) {
                    return Err(format!(
                        "spring/link identity: solver link {i} claimed twice ({})",
                        e.describe()
                    ));
                }
                let l = fm.links().get(i).ok_or_else(|| {
                    format!(
                        "spring/link identity: solver link {i} missing for {}",
                        e.describe()
                    )
                })?;
                let ok = match (l, e.base) {
                    (
                        Link3D::Elastic {
                            node_i,
                            node_j,
                            k,
                            ref_vec,
                            only,
                        },
                        SpringLinkBase::LinkK(ek),
                    ) => {
                        *node_i == e.node_i_index
                            && Some(*node_j) == e.node_j_index
                            && *k == ek
                            && *ref_vec == e.ref_vec
                            && *only == e.kind.to_solver()
                    }
                    (
                        Link3D::Rigid {
                            master,
                            slave,
                            dofs,
                        },
                        SpringLinkBase::Rigid(edofs),
                    ) => {
                        *master == e.node_i_index
                            && Some(*slave) == e.node_j_index
                            && *dofs == edofs
                    }
                    _ => false,
                };
                if !ok {
                    return Err(format!(
                        "spring/link identity: solver link {i} does not match {} \
                         — assembly order drift, refusing to label forces",
                        e.describe()
                    ));
                }
            }
        }
    }
    if springs.len() != fm.springs().len() {
        return Err(format!(
            "spring/link identity: {} of {} solver springs registered — \
             an unregistered spring class reached the solver",
            springs.len(),
            fm.springs().len()
        ));
    }
    if links.len() != fm.links().len() {
        return Err(format!(
            "spring/link identity: {} of {} solver links registered — \
             an unregistered link class reached the solver",
            links.len(),
            fm.links().len()
        ));
    }
    Ok(())
}

/// Per-component one-way state of a force row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CompState {
    Active,
    Released,
    /// Active in one combined case, released in another.
    Mixed,
    /// One-way kind analysed bidirectionally (iteration switch off).
    Bidirectional,
}

impl CompState {
    fn combine(self, other: CompState) -> CompState {
        if self == other {
            self
        } else {
            CompState::Mixed
        }
    }
}

/// One recovered spring / link force row (identity stored in-row).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpringLinkForceRow {
    pub class: SpringLinkClass,
    pub source_index: usize,
    pub id: u32,
    pub name: String,
    pub node_i: u32,
    pub node_j: Option<u32>,
    pub type_label: String,
    /// Force components (see module conventions).
    pub force: [f64; 6],
    /// Node displacement in node axes (springs) or link deformation
    /// `δ` in link axes (links / devices).
    pub deform: [f64; 6],
    pub comp_state: [CompState; 6],
    /// Releasable components (`k_a > 0`) the status summarises.
    pub releasable: Vec<usize>,
}

impl SpringLinkForceRow {
    /// Status token: `active` / `released` / `partially released` /
    /// `mixed` / `bidirectional (partial)`.
    pub fn status(&self) -> &'static str {
        let states: Vec<CompState> = self
            .releasable
            .iter()
            .map(|&a| self.comp_state[a])
            .collect();
        if states.contains(&CompState::Mixed) {
            "mixed"
        } else if states.contains(&CompState::Bidirectional) {
            "bidirectional (partial)"
        } else if !states.is_empty() && states.iter().all(|s| *s == CompState::Released) {
            "released"
        } else if states.contains(&CompState::Released) {
            "partially released"
        } else {
            "active"
        }
    }

    fn scaled(&self, factor: f64) -> Self {
        let mut r = self.clone();
        for v in r.force.iter_mut().chain(r.deform.iter_mut()) {
            *v *= factor;
        }
        r
    }

    fn add(&mut self, other: &SpringLinkForceRow) {
        for a in 0..6 {
            self.force[a] += other.force[a];
            self.deform[a] += other.deform[a];
            self.comp_state[a] = self.comp_state[a].combine(other.comp_state[a]);
        }
    }
}

/// Per-case spring / link force rows.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpringLinkCaseReport {
    pub case: u32,
    pub name: String,
    /// One-way iteration convergence of this case (`true` when no
    /// iteration ran).
    pub converged: bool,
    pub rows: Vec<SpringLinkForceRow>,
}

/// Spring / link force report of a whole analysis.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpringLinkForceReport {
    pub cases: Vec<SpringLinkCaseReport>,
    /// Per combination: superposed rows (Add) or `None` (cleared:
    /// envelope / Abs / SRSS / interval — note row in the table).
    pub combos: Vec<(u32, Option<Vec<SpringLinkForceRow>>)>,
    /// Reported boundary objects exist (table worth showing).
    pub has_defs: bool,
    /// The one-way iteration ran (released components are masked).
    pub iterated: bool,
    /// One-way kinds exist but the iteration switch is off
    /// (forces recovered bidirectionally, labelled).
    pub switch_off: bool,
}

impl SpringLinkForceReport {
    pub fn is_empty(&self) -> bool {
        !self.has_defs
    }

    /// Solver-log / Problems lines `(is_warning, text)`.
    pub fn messages(&self) -> Vec<(bool, String)> {
        if !self.has_defs {
            return Vec::new();
        }
        let mut out = vec![(
            false,
            trf!(
                "Spring/link forces recovered per static case and Add combination (point/general springs F=-K*u on the node in node axes; elastic/general links and seismic devices F=k*delta in link axes, Fx > 0 = tension; devices equivalent-linear, partial). Released one-way components report exactly zero (residual slack force ignored). Envelope/Abs/SRSS combinations, stages, spectrum and moving load are not included (partial); Rigid constraint forces are in the separate V2b table.",
                "弹簧/连接力已逐静力工况与 Add 组合恢复（点/通用弹簧 F=-K*u，作用于节点、节点轴；弹性/一般连接与隔震装置 F=k*delta，连接局部轴，Fx > 0 = 受拉；隔震为等效线性，partial）。失活单向分量精确报零（残余脱开刚度力忽略）。包络/Abs/SRSS 组合、施工阶段、反应谱与移动荷载未含（partial）；Rigid 约束力见 V2b 独立表。"
            ),
        )];
        if self.switch_off {
            out.push((
                true,
                trf!(
                    "Spring/link force table: one-way springs/links were analysed bidirectionally (iteration switch off) — their rows are labelled bidirectional (partial).",
                    "弹簧/连接力表：单向弹簧/连接按双向计算（迭代开关关闭）——其行已标注 bidirectional (partial)。"
                ),
            ));
        }
        out
    }
}

/// Released components keyed by `(class, source_index)`.
pub type ReleasedMap = HashMap<(SpringLinkClass, usize), [bool; 6]>;

/// Pure force recovery for one solved case.  `disp` is the global
/// displacement vector (6 DOF per node, storage order); `released`
/// masks one-way components to exactly zero when `iterated`.
pub fn recover_rows(
    entries: &[SpringLinkEntry],
    fm: &FrameModel3D,
    disp: &[f64],
    released: &ReleasedMap,
    iterated: bool,
) -> Result<Vec<SpringLinkForceRow>, String> {
    let mut rows = Vec::new();
    for e in entries.iter().filter(|e| e.class.reported()) {
        let mask = released
            .get(&(e.class, e.source_index))
            .copied()
            .unwrap_or([false; 6]);
        let releasable = e.base.releasable();
        let mut comp_state = [CompState::Active; 6];
        for &a in &releasable {
            comp_state[a] = if e.kind == SpringKind::Linear {
                CompState::Active
            } else if iterated {
                if mask[a] {
                    CompState::Released
                } else {
                    CompState::Active
                }
            } else {
                CompState::Bidirectional
            };
        }
        let is_released = |a: usize| iterated && e.kind != SpringKind::Linear && mask[a];
        let (force, deform) = match e.base {
            SpringLinkBase::Diag(k) => {
                let u = node_disp_local(fm, e.node_i_index, disp);
                let mut f = [0.0; 6];
                for a in 0..6 {
                    f[a] = if is_released(a) { 0.0 } else { -k[a] * u[a] };
                }
                (f, u)
            }
            SpringLinkBase::Matrix(k) => {
                let u = node_disp_local(fm, e.node_i_index, disp);
                // D·K·D limit: a released DOF neither carries force
                // nor couples into the active rows.
                let um: [f64; 6] = std::array::from_fn(|a| if is_released(a) { 0.0 } else { u[a] });
                let mut f = [0.0; 6];
                for a in 0..6 {
                    f[a] = if is_released(a) {
                        0.0
                    } else {
                        -(0..6).map(|c| k[a][c] * um[c]).sum::<f64>()
                    };
                }
                (f, u)
            }
            SpringLinkBase::LinkK(k) => {
                let SpringLinkTarget::Link(i) = e.target else {
                    return Err(format!(
                        "spring/link force: {} has no link target",
                        e.describe()
                    ));
                };
                // TH2a's recovery kinematics, reused: δ in link
                // axes, F = k·δ, Fx > 0 = tension.
                let delta = fm
                    .elastic_link_deformation(i, disp)
                    .map_err(|err| format!("spring/link force: {}: {err}", e.describe()))?;
                let mut f = [0.0; 6];
                for a in 0..6 {
                    f[a] = if is_released(a) { 0.0 } else { k[a] * delta[a] };
                }
                (f, delta)
            }
            _ => continue,
        };
        rows.push(SpringLinkForceRow {
            class: e.class,
            source_index: e.source_index,
            id: e.id,
            name: e.name.clone(),
            node_i: e.node_i,
            node_j: e.node_j,
            type_label: e.type_label.clone(),
            force,
            deform,
            comp_state,
            releasable,
        });
    }
    Ok(rows)
}

/// Node displacement in node axes (global without local axes).
fn node_disp_local(fm: &FrameModel3D, node_index: usize, disp: &[f64]) -> [f64; 6] {
    let b = node_index * 6;
    let g = |i: usize| disp.get(b + i).copied().unwrap_or(0.0);
    match fm.node_axes(node_index) {
        None => [g(0), g(1), g(2), g(3), g(4), g(5)],
        Some(r) => {
            let rot = |v: [f64; 3], a: usize| r[a][0] * v[0] + r[a][1] * v[1] + r[a][2] * v[2];
            let u = [g(0), g(1), g(2)];
            let t = [g(3), g(4), g(5)];
            [
                rot(u, 0),
                rot(u, 1),
                rot(u, 2),
                rot(t, 0),
                rot(t, 1),
                rot(t, 2),
            ]
        }
    }
}

/// Superpose force rows for an Add combination: `Σ factor · rows`
/// matched by in-row identity `(class, source_index)`; component
/// states combine to `mixed` on disagreement (never `|=`).
/// `None` when a term's rows are missing or identities drift.
pub fn combine_rows(terms: &[(&[SpringLinkForceRow], f64)]) -> Option<Vec<SpringLinkForceRow>> {
    let mut acc: Option<Vec<SpringLinkForceRow>> = None;
    for (src, factor) in terms {
        match &mut acc {
            None => {
                acc = Some(src.iter().map(|r| r.scaled(*factor)).collect());
            }
            Some(rows) => {
                if rows.len() != src.len() {
                    return None;
                }
                for row in rows.iter_mut() {
                    let s = src
                        .iter()
                        .find(|s| s.class == row.class && s.source_index == row.source_index)?;
                    row.add(&s.scaled(*factor));
                }
            }
        }
    }
    acc
}

impl EditModel {
    /// The full spring / link identity registry in assembly order
    /// (see module docs).  `surface` / `soil` are the generated
    /// expansions (their `spring_index` is absolute).
    pub fn spring_link_identity(
        &self,
        surface: &[GeneratedSurfaceSpring],
        soil: &[GeneratedSoilSpring],
    ) -> Result<Vec<SpringLinkEntry>, EditError> {
        let b = self.boundary();
        let ni = |n: u32| {
            self.node_index(NodeId(n))
                .ok_or(EditError::NodeNotFound(NodeId(n)))
        };
        let mut out = Vec::new();
        for (i, s) in b.point_springs.iter().enumerate() {
            out.push(SpringLinkEntry {
                class: SpringLinkClass::PointSpring,
                source_index: i,
                id: s.node,
                name: String::new(),
                node_i: s.node,
                node_j: None,
                node_i_index: ni(s.node)?,
                node_j_index: None,
                kind: s.kind,
                type_label: s.kind.label().to_string(),
                target: SpringLinkTarget::Spring(i),
                base: SpringLinkBase::Diag(s.k),
                ref_vec: [0.0; 3],
            });
        }
        let np = b.point_springs.len();
        for (i, s) in b.general_springs.iter().enumerate() {
            out.push(SpringLinkEntry {
                class: SpringLinkClass::GeneralSpring,
                source_index: i,
                id: s.node,
                name: String::new(),
                node_i: s.node,
                node_j: None,
                node_i_index: ni(s.node)?,
                node_j_index: None,
                kind: s.kind,
                type_label: s.kind.label().to_string(),
                target: SpringLinkTarget::Spring(np + i),
                base: SpringLinkBase::Matrix(s.k),
                ref_vec: [0.0; 3],
            });
        }
        for (i, g) in surface.iter().enumerate() {
            out.push(SpringLinkEntry {
                class: SpringLinkClass::SurfaceSpring,
                source_index: i,
                id: g.def_id,
                name: g.def_name.clone(),
                node_i: g.node,
                node_j: None,
                node_i_index: g.node_index,
                node_j_index: None,
                kind: g.kind,
                type_label: g.kind.label().to_string(),
                target: SpringLinkTarget::Spring(g.spring_index),
                base: SpringLinkBase::Surface { n: g.n, k: g.k },
                ref_vec: [0.0; 3],
            });
        }
        for (i, g) in soil.iter().enumerate() {
            out.push(SpringLinkEntry {
                class: SpringLinkClass::SoilSpring,
                source_index: i,
                id: g.def_id,
                name: g.def_name.clone(),
                node_i: g.node,
                node_j: None,
                node_i_index: g.node_index,
                node_j_index: None,
                kind: g.kind,
                type_label: g.kind.label().to_string(),
                target: SpringLinkTarget::Spring(g.spring_index),
                base: SpringLinkBase::Soil(g.k.0, g.k.1),
                ref_vec: [0.0; 3],
            });
        }
        // Links, in `apply_boundary` order: elastic, general-link
        // spring types, seismic devices, rigid links, Rigid-type
        // general links.
        let mut link_index = 0usize;
        for (i, l) in b.elastic_links.iter().enumerate() {
            out.push(SpringLinkEntry {
                class: SpringLinkClass::ElasticLink,
                source_index: i,
                id: l.id,
                name: String::new(),
                node_i: l.node_i,
                node_j: Some(l.node_j),
                node_i_index: ni(l.node_i)?,
                node_j_index: Some(ni(l.node_j)?),
                kind: l.kind,
                type_label: l.kind.label().to_string(),
                target: SpringLinkTarget::Link(link_index),
                base: SpringLinkBase::LinkK(l.k),
                ref_vec: l.ref_vec,
            });
            link_index += 1;
        }
        for (i, l) in b.general_links.iter().enumerate() {
            let p = b.general_link_property(l.property_id).ok_or_else(|| {
                EditError::InvalidOperation(format!(
                    "general link {} references missing property {} — refusing to label forces",
                    l.id, l.property_id
                ))
            })?;
            if let Some(kind) = p.kind.spring_kind() {
                out.push(SpringLinkEntry {
                    class: SpringLinkClass::GeneralLink,
                    source_index: i,
                    id: l.id,
                    name: p.name.clone(),
                    node_i: l.node_i,
                    node_j: Some(l.node_j),
                    node_i_index: ni(l.node_i)?,
                    node_j_index: Some(ni(l.node_j)?),
                    kind,
                    type_label: p.kind.label().to_string(),
                    target: SpringLinkTarget::Link(link_index),
                    base: SpringLinkBase::LinkK(p.k),
                    ref_vec: l.ref_vec,
                });
                link_index += 1;
            }
        }
        for (i, d) in b.seismic_devices.iter().enumerate() {
            out.push(SpringLinkEntry {
                class: SpringLinkClass::SeismicDevice,
                source_index: i,
                id: d.id,
                name: design_codes::isolation::DeviceKind::from_index(d.kind)
                    .label_en()
                    .to_string(),
                node_i: d.node_i,
                node_j: Some(d.node_j),
                node_i_index: ni(d.node_i)?,
                node_j_index: Some(ni(d.node_j)?),
                kind: SpringKind::Linear,
                type_label: "Equivalent-linear (partial)".to_string(),
                target: SpringLinkTarget::Link(link_index),
                base: SpringLinkBase::LinkK(d.solver_k()),
                ref_vec: [0.0, 0.0, 1.0],
            });
            link_index += 1;
        }
        let mut rigid_source = 0usize;
        for r in &b.rigid_links {
            for &s in &r.slaves {
                out.push(SpringLinkEntry {
                    class: SpringLinkClass::RigidLink,
                    source_index: rigid_source,
                    id: r.master,
                    name: String::new(),
                    node_i: r.master,
                    node_j: Some(s),
                    node_i_index: ni(r.master)?,
                    node_j_index: Some(ni(s)?),
                    kind: SpringKind::Linear,
                    type_label: "Rigid".to_string(),
                    target: SpringLinkTarget::Link(link_index),
                    base: SpringLinkBase::Rigid(r.dofs),
                    ref_vec: [0.0; 3],
                });
                rigid_source += 1;
                link_index += 1;
            }
        }
        for (i, l) in b.general_links.iter().enumerate() {
            let p = b.general_link_property(l.property_id).ok_or_else(|| {
                EditError::InvalidOperation(format!(
                    "general link {} references missing property {} — refusing to label forces",
                    l.id, l.property_id
                ))
            })?;
            if p.kind.spring_kind().is_none() {
                out.push(SpringLinkEntry {
                    class: SpringLinkClass::GeneralLinkRigid,
                    source_index: i,
                    id: l.id,
                    name: p.name.clone(),
                    node_i: l.node_i,
                    node_j: Some(l.node_j),
                    node_i_index: ni(l.node_i)?,
                    node_j_index: Some(ni(l.node_j)?),
                    kind: SpringKind::Linear,
                    type_label: p.kind.label().to_string(),
                    target: SpringLinkTarget::Link(link_index),
                    base: SpringLinkBase::Rigid(p.dofs),
                    ref_vec: [0.0; 3],
                });
                link_index += 1;
            }
        }
        // Rigid-diaphragm storey constraints assemble after every
        // boundary link (`apply_diaphragms`): in-plane UX/UY/RZ
        // rigid links from the floor node nearest the centroid.
        let storey = &self.loads().storey;
        let mut diaphragm_source = 0usize;
        for st in storey.storeys.iter().filter(|s| s.rigid_diaphragm) {
            let floor = storey.floor_nodes(self, st.id);
            if floor.len() < 2 {
                continue;
            }
            let pts: Vec<(u32, [f64; 3])> = floor
                .iter()
                .filter_map(|n| self.node(NodeId(*n)).map(|x| (*n, [x.x, x.y, x.z])))
                .collect();
            if pts.len() < 2 {
                continue;
            }
            let cen = [
                pts.iter().map(|p| p.1[0]).sum::<f64>() / pts.len() as f64,
                pts.iter().map(|p| p.1[1]).sum::<f64>() / pts.len() as f64,
            ];
            let master = pts
                .iter()
                .min_by(|a, b| {
                    let da = (a.1[0] - cen[0]).hypot(a.1[1] - cen[1]);
                    let db = (b.1[0] - cen[0]).hypot(b.1[1] - cen[1]);
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap()
                .0;
            for (n, _) in &pts {
                if *n == master {
                    continue;
                }
                out.push(SpringLinkEntry {
                    class: SpringLinkClass::DiaphragmLink,
                    source_index: diaphragm_source,
                    id: st.id,
                    name: st.name.clone(),
                    node_i: master,
                    node_j: Some(*n),
                    node_i_index: ni(master)?,
                    node_j_index: Some(ni(*n)?),
                    kind: SpringKind::Linear,
                    type_label: "Rigid diaphragm".to_string(),
                    target: SpringLinkTarget::Link(link_index),
                    base: SpringLinkBase::Rigid([true, true, false, false, false, true]),
                    ref_vec: [0.0; 3],
                });
                diaphragm_source += 1;
                link_index += 1;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "spring_link_force_tests.rs"]
mod tests;
