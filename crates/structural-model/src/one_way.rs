//! B2a: **generic one-way iteration** — compression- / tension-only
//! manual point springs, general springs, generated soil springs and
//! elastic links iterated for real in the linear static load cases,
//! sharing the active-set loop of the P10 tension-only cables and the
//! B1a surface springs (`app_state::compute_analysis`).
//!
//! Registry: [`EditModel::one_way_registry`] builds an explicit list
//! of one-way entries (source + solver spring / link index + node +
//! kind) in exactly the assembly order of `apply_boundary` — manual
//! point springs, manual general springs, B1a surface springs, B1b
//! soil springs; elastic links before seismic devices and rigid
//! links — and [`reconcile`] checks it against the solver model's
//! `only` flags (debug assertion in the analysis, pinned by tests),
//! so an index drift can never silently scale the wrong spring.
//!
//! Activity (per component, never the whole matrix): the measure
//! `q_a` follows the pinned sign convention **`q > 0` = tension /
//! separation**:
//!
//! | source | `q_a` | released stiffness |
//! |---|---|---|
//! | point spring | node-axis displacement `R·u` (global without node axes) | `K_aa × slack` |
//! | general spring | same | `D·K·D`, `D = diag(√f)` |
//! | soil spring | global `ux` / `uy` | `(f_x·Kx, f_y·Ky)` rebuilt, `R·diag·Rᵀ` with node axes |
//! | elastic link | local-axis midpoint deformation `δ` (solver helper) | `k_a × slack` |
//!
//! so a compression-only point / soil spring means "ground on the
//! negative side of the axis" (SDz: settling node `u_z < 0` is in
//! contact); ground on the positive side → choose tension-only; for
//! a link, swapping i / j flips `δ`.  Components with `k_a = 0` never
//! enter the set (no mechanical effect, no oscillation noise).
//! Dynamics / spectrum / moving load / stages / nonlinear stay
//! bidirectional, P-Δ axial forces are fixed before the iteration and
//! combinations superpose the per-case states (not exact) — the same
//! partial boundaries as B1a, stated in the report.

use std::collections::HashSet;

use nx_i18n::trf;
use structural_analysis::{FrameModel3D, Link3D};

use crate::boundary::SpringKind;
use crate::edit_model::{EditError, EditModel, NodeId};
use crate::soil_spring::GeneratedSoilSpring;

/// Where a one-way entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum OneWaySource {
    PointSpring,
    GeneralSpring,
    SoilSpring,
    ElasticLink,
    /// B2b Comp.-only / Tens.-only general link (named property).
    GeneralLink,
}

impl OneWaySource {
    /// Localised label.
    pub fn label(self) -> String {
        match self {
            OneWaySource::PointSpring => trf!("Point spring", "点弹簧"),
            OneWaySource::GeneralSpring => trf!("General spring", "通用弹簧"),
            OneWaySource::SoilSpring => trf!("Soil spring", "土弹簧"),
            OneWaySource::ElasticLink => trf!("Elastic link", "弹性连接"),
            OneWaySource::GeneralLink => trf!("General link", "一般连接"),
        }
    }

    /// Component name of index `a` (`SDx … SRz`; soil `Kx` / `Ky`).
    pub fn component(self, a: usize) -> &'static str {
        const SPRING: [&str; 6] = ["SDx", "SDy", "SDz", "SRx", "SRy", "SRz"];
        match self {
            OneWaySource::SoilSpring => ["Kx", "Ky"].get(a).copied().unwrap_or("?"),
            _ => SPRING.get(a).copied().unwrap_or("?"),
        }
    }
}

/// Solver object an entry acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OneWayTarget {
    /// Index into `FrameModel3D::springs()`.
    Spring(usize),
    /// Index into `FrameModel3D::links()`.
    Link(usize),
}

/// Unreleased stiffness of an entry (as assembled).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OneWayBase {
    /// Point spring diagonal `[SDx … SRz]` (node DOF axes).
    Diag([f64; 6]),
    /// General spring matrix (node DOF axes).
    Matrix([[f64; 6]; 6]),
    /// Soil spring `(Kx, Ky)` in global X / Y.
    Soil(f64, f64),
    /// Elastic link `[SDx … SRz]` (link axes).
    Link([f64; 6]),
}

/// One one-way entry of the registry.
#[derive(Debug, Clone, PartialEq)]
pub struct OneWayEntry {
    pub source: OneWaySource,
    /// Index in its source list (point / general spring list,
    /// soil expansion, elastic-link list).
    pub source_index: usize,
    /// User-facing number: link id, soil definition id, otherwise
    /// the node id.
    pub id: u32,
    pub node: u32,
    /// j node of an elastic link.
    pub node_j: Option<u32>,
    /// Solver node index of `node`.
    pub node_index: usize,
    pub kind: SpringKind,
    /// Property name (general links only; empty otherwise).
    pub name: String,
    pub target: OneWayTarget,
    pub base: OneWayBase,
    /// Components that can release (`k_a > 0`, ascending).
    pub components: Vec<usize>,
}

impl OneWayEntry {
    /// Activity measures `q` (6 values; soil uses `[ux, uy, 0, …]`)
    /// from a **global** displacement vector.  `fm` is the assembled
    /// solver model (node axes, link geometry).
    pub fn measures(&self, fm: &FrameModel3D, disp: &[f64]) -> [f64; 6] {
        let b = self.node_index * 6;
        let g = |i: usize| disp.get(b + i).copied().unwrap_or(0.0);
        match self.source {
            OneWaySource::PointSpring | OneWaySource::GeneralSpring => {
                let u = [g(0), g(1), g(2)];
                let t = [g(3), g(4), g(5)];
                match fm.node_axes(self.node_index) {
                    None => [u[0], u[1], u[2], t[0], t[1], t[2]],
                    Some(r) => {
                        let rot = |v: [f64; 3], a: usize| {
                            r[a][0] * v[0] + r[a][1] * v[1] + r[a][2] * v[2]
                        };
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
            OneWaySource::SoilSpring => [g(0), g(1), 0.0, 0.0, 0.0, 0.0],
            OneWaySource::ElasticLink | OneWaySource::GeneralLink => match self.target {
                OneWayTarget::Link(i) => fm.elastic_link_deformation(i, disp).unwrap_or([0.0; 6]),
                OneWayTarget::Spring(_) => [0.0; 6],
            },
        }
    }

    /// Write the stiffness with factors `f` (1 = active, `slack` =
    /// released) into `fm`.
    pub fn apply(&self, fm: &mut FrameModel3D, f: [f64; 6]) -> Result<(), String> {
        let e = |e: structural_analysis::FemError| format!("{e}");
        match (self.base, self.target) {
            (OneWayBase::Diag(k), OneWayTarget::Spring(i)) => {
                let mut m = [[0.0; 6]; 6];
                for a in 0..6 {
                    m[a][a] = k[a] * f[a];
                }
                fm.set_spring_stiffness(i, m).map_err(e)
            }
            (OneWayBase::Matrix(k), OneWayTarget::Spring(i)) => {
                fm.set_spring_stiffness(i, scale_dkd(&k, f)).map_err(e)
            }
            (OneWayBase::Soil(kx, ky), OneWayTarget::Spring(i)) => {
                let d = [kx * f[0], ky * f[1], 0.0];
                let mut m = [[0.0; 6]; 6];
                match fm.node_axes(self.node_index) {
                    None => {
                        m[0][0] = d[0];
                        m[1][1] = d[1];
                    }
                    Some(r) => {
                        // Same expansion as `apply_boundary`.
                        for a in 0..3 {
                            for c in 0..3 {
                                m[a][c] = (0..3).map(|t| r[a][t] * d[t] * r[c][t]).sum();
                            }
                        }
                    }
                }
                fm.set_spring_stiffness(i, m).map_err(e)
            }
            (OneWayBase::Link(k), OneWayTarget::Link(i)) => {
                let mut kk = k;
                for a in 0..6 {
                    kk[a] *= f[a];
                }
                fm.set_link_stiffness(i, kk).map_err(e)
            }
            _ => Err("one-way entry: base / target mismatch".into()),
        }
    }
}

/// `D·K·D` with `D = diag(√f)`: symmetric, PSD-preserving per-
/// component scaling of a general spring (couplings scale with
/// `√(f_a·f_c)`, so a released DOF loses its couplings too).
pub fn scale_dkd(k: &[[f64; 6]; 6], f: [f64; 6]) -> [[f64; 6]; 6] {
    let d = f.map(f64::sqrt);
    let mut out = [[0.0; 6]; 6];
    for a in 0..6 {
        for c in 0..6 {
            out[a][c] = if a == c {
                k[a][c] * f[a]
            } else {
                d[a] * k[a][c] * d[c]
            };
        }
    }
    out
}

/// Released components `(entry index, component)`, sorted.
pub type ReleasedSet = Vec<(usize, usize)>;

/// Next released set from a solved displacement vector (hysteresis
/// band on `q`, shared `spring_active`).
pub fn next_released(
    entries: &[OneWayEntry],
    fm: &FrameModel3D,
    disp: &[f64],
    current: &[(usize, usize)],
    band: f64,
) -> ReleasedSet {
    let mut out = Vec::new();
    for (ei, e) in entries.iter().enumerate() {
        let q = e.measures(fm, disp);
        for &a in &e.components {
            let was_active = !current.contains(&(ei, a));
            if !crate::surface_spring::spring_active(e.kind, q[a], was_active, band) {
                out.push((ei, a));
            }
        }
    }
    out
}

/// Apply a released set to a clone of the assembled model.
pub fn apply_released(
    entries: &[OneWayEntry],
    fm: &mut FrameModel3D,
    released: &[(usize, usize)],
    slack: f64,
) -> Result<(), String> {
    let mut by_entry: Vec<[f64; 6]> = vec![[1.0; 6]; entries.len()];
    let mut touched: HashSet<usize> = HashSet::new();
    for &(ei, a) in released {
        if let Some(f) = by_entry.get_mut(ei) {
            f[a] = slack;
            touched.insert(ei);
        }
    }
    let mut ids: Vec<usize> = touched.into_iter().collect();
    ids.sort_unstable();
    for ei in ids {
        entries[ei].apply(fm, by_entry[ei])?;
    }
    Ok(())
}

/// Check the registry against the assembled solver model: every
/// target exists, sits on the entry's node and carries the entry's
/// direction flag, and every one-sided manual / soil spring and
/// elastic link of the solver model is in the registry (generated
/// surface springs, iterated by the B1a path, are passed in as
/// `surface_indices`; zero-stiffness one-sided objects may be
/// absent).  Returns the first mismatch.
pub fn reconcile(
    entries: &[OneWayEntry],
    fm: &FrameModel3D,
    surface_indices: &HashSet<usize>,
) -> Result<(), String> {
    let mut springs: HashSet<usize> = HashSet::new();
    let mut links: HashSet<usize> = HashSet::new();
    for e in entries {
        match e.target {
            OneWayTarget::Spring(i) => {
                let s = fm
                    .springs()
                    .get(i)
                    .ok_or_else(|| format!("one-way registry: spring {i} missing"))?;
                if s.node != e.node_index || s.only != e.kind.to_solver() {
                    return Err(format!(
                        "one-way registry: spring {i} node/flag mismatch ({e:?})"
                    ));
                }
                springs.insert(i);
            }
            OneWayTarget::Link(i) => match fm.links().get(i) {
                Some(Link3D::Elastic { node_i, only, .. })
                    if *node_i == e.node_index && *only == e.kind.to_solver() =>
                {
                    links.insert(i);
                }
                _ => return Err(format!("one-way registry: link {i} mismatch ({e:?})")),
            },
        }
    }
    for (i, s) in fm.springs().iter().enumerate() {
        let one_sided = s.only != structural_analysis::SpringDirection::Linear;
        let has_k = s.k.iter().flatten().any(|v| *v != 0.0);
        if one_sided && has_k && !springs.contains(&i) && !surface_indices.contains(&i) {
            return Err(format!(
                "one-way registry: one-sided spring {i} not registered"
            ));
        }
    }
    for (i, l) in fm.links().iter().enumerate() {
        if let Link3D::Elastic { only, k, .. } = l
            && *only != structural_analysis::SpringDirection::Linear
            && k.iter().any(|v| *v > 0.0)
            && !links.contains(&i)
        {
            return Err(format!(
                "one-way registry: one-sided link {i} not registered"
            ));
        }
    }
    Ok(())
}

/// One released component in a case report.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReleasedComponent {
    pub source: OneWaySource,
    pub id: u32,
    /// Property name (general links only; empty otherwise).
    pub name: String,
    pub node: u32,
    pub node_j: Option<u32>,
    pub component: usize,
    /// Activity measure at the final state (m or rad; `> 0` =
    /// tension / separation).
    pub q: f64,
}

impl ReleasedComponent {
    /// Short location label (`Point spring N3 SDz`, `Elastic link 2
    /// (N1–N4) SDx`, `Soil spring 1 N7 Kx`).
    pub fn location(&self) -> String {
        let src = self.source.label();
        let comp = self.source.component(self.component);
        match self.source {
            OneWaySource::GeneralLink => format!(
                "{src} {} '{}' (N{}–N{}) {comp}",
                self.id,
                self.name,
                self.node,
                self.node_j.unwrap_or(0)
            ),
            OneWaySource::ElasticLink => format!(
                "{src} {} (N{}–N{}) {comp}",
                self.id,
                self.node,
                self.node_j.unwrap_or(0)
            ),
            OneWaySource::SoilSpring => format!("{src} {} N{} {comp}", self.id, self.node),
            _ => format!("{src} N{} {comp}", self.node),
        }
    }
}

/// Per-case generic one-way outcome.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OneWayCaseReport {
    pub case: u32,
    pub name: String,
    /// Active-set iterations run (shared loop with cables / B1a).
    pub iterations: usize,
    pub converged: bool,
    pub oscillated: bool,
    pub released: Vec<ReleasedComponent>,
}

/// Generic one-way report of a whole analysis.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OneWayReport {
    pub cases: Vec<OneWayCaseReport>,
    /// The iteration ran (switch on + one-way entries exist).
    pub iterated: bool,
    /// One-way entries exist but the switch is off (analysed linear).
    pub switch_off: bool,
    /// Releasable components in the registry (all-released check).
    pub total_components: usize,
    /// Entries per source class (for the report header).
    pub classes: Vec<(OneWaySource, usize)>,
}

impl OneWayReport {
    pub fn is_empty(&self) -> bool {
        self.cases.is_empty() && !self.switch_off
    }

    /// Released components of a load case (`None` = not iterated).
    pub fn released_of(&self, case: u32) -> Option<&[ReleasedComponent]> {
        self.cases
            .iter()
            .find(|c| c.case == case)
            .map(|c| c.released.as_slice())
    }

    /// Solver-log / Problems lines `(is_warning, text)`.
    pub fn messages(&self) -> Vec<(bool, String)> {
        let mut out = Vec::new();
        let classes = self
            .classes
            .iter()
            .map(|(s, n)| format!("{} ×{n}", s.label()))
            .collect::<Vec<_>>()
            .join(", ");
        if self.iterated {
            out.push((
                false,
                trf!(
                    "One-way iteration ran per linear static case ({}): compression/tension-only components are released per component (q > 0 = tension / separation).",
                    "单向迭代已逐线性静力工况运行（{}）：仅受压/仅受拉分量逐分量失活（q > 0 = 受拉/脱开）。",
                    classes
                ),
            ));
        }
        for c in &self.cases {
            if c.iterations == 0 && c.released.is_empty() && c.converged {
                continue;
            }
            let list = c
                .released
                .iter()
                .take(8)
                .map(|r| format!("{} q={:.3e}", r.location(), r.q))
                .collect::<Vec<_>>()
                .join("; ");
            let more = if c.released.len() > 8 {
                format!(" …(+{})", c.released.len() - 8)
            } else {
                String::new()
            };
            out.push((
                !c.converged,
                trf!(
                    "One-way, case '{}': {} iteration(s), {} released component(s){}{}",
                    "单向，工况“{}”：迭代 {} 次，失活分量 {} 个{}{}",
                    c.name,
                    c.iterations,
                    c.released.len(),
                    if c.released.is_empty() {
                        String::new()
                    } else {
                        format!(" ({list}{more})")
                    },
                    if c.converged {
                        String::new()
                    } else if c.oscillated {
                        trf!(
                            " — NOT converged (active set oscillates; result flagged, check stiffness / band / load)",
                            "——未收敛（失活集合振荡；结果已标注，请检查刚度/容差带/荷载）"
                        )
                    } else {
                        trf!(
                            " — NOT converged (iteration cap; result flagged)",
                            "——未收敛（达到迭代上限；结果已标注）"
                        )
                    }
                ),
            ));
        }
        for c in &self.cases {
            if self.total_components > 0 && c.released.len() == self.total_components {
                out.push((
                    true,
                    trf!(
                        "One-way, case '{}': ALL one-way components released — only the slack stiffness holds them; check supports / load direction (uplift, overturning, sign convention).",
                        "单向，工况“{}”：全部单向分量均已失活——仅靠脱开残余刚度维持；请检查支承/荷载方向（上拔、倾覆、符号口径）。",
                        c.name
                    ),
                ));
            }
        }
        if self.iterated {
            out.push((
                false,
                trf!(
                    "One-way springs/links: combinations superpose the per-case active states and are not exact (analyse such a combination as one load case). Dynamics / response spectrum / moving load / stages / nonlinear use bidirectional springs/links; P-Δ axial forces are fixed before the iteration (partial).",
                    "单向弹簧/连接：组合按各工况失活状态叠加、非精确解（如需精确请将组合作为单一工况分析）。动力/反应谱/移动荷载/施工阶段/非线性按双向弹簧/连接计算；P-Δ 轴力在迭代前固定（partial）。"
                ),
            ));
        }
        if self.switch_off {
            out.push((
                true,
                trf!(
                    "Point/general/soil springs or elastic/general links are marked compression/tension-only ({}) but the one-way iteration switch is OFF — analysed as linear.",
                    "点/通用/土弹簧或弹性/一般连接标记为仅受压/仅受拉（{}），但单向迭代开关已关闭——按线性计算。",
                    classes
                ),
            ));
        }
        out
    }
}

impl EditModel {
    /// The one-way entry registry (B2a) in assembly order; `soil` is
    /// the B1b soil expansion (its `spring_index` is absolute).
    /// Linear entries and entries without releasable stiffness are
    /// left out.
    pub fn one_way_registry(
        &self,
        soil: &[GeneratedSoilSpring],
    ) -> Result<Vec<OneWayEntry>, EditError> {
        let b = self.boundary();
        let ni = |n: u32| {
            self.node_index(NodeId(n))
                .ok_or(EditError::NodeNotFound(NodeId(n)))
        };
        let mut out = Vec::new();
        for (i, s) in b.point_springs.iter().enumerate() {
            let components: Vec<usize> = (0..6).filter(|&a| s.k[a] > 0.0).collect();
            if s.kind == SpringKind::Linear || components.is_empty() {
                continue;
            }
            out.push(OneWayEntry {
                source: OneWaySource::PointSpring,
                source_index: i,
                id: s.node,
                node: s.node,
                node_j: None,
                node_index: ni(s.node)?,
                kind: s.kind,
                name: String::new(),
                target: OneWayTarget::Spring(i),
                base: OneWayBase::Diag(s.k),
                components,
            });
        }
        let np = b.point_springs.len();
        for (i, s) in b.general_springs.iter().enumerate() {
            let components: Vec<usize> = (0..6).filter(|&a| s.k[a][a] > 0.0).collect();
            if s.kind == SpringKind::Linear || components.is_empty() {
                continue;
            }
            out.push(OneWayEntry {
                source: OneWaySource::GeneralSpring,
                source_index: i,
                id: s.node,
                node: s.node,
                node_j: None,
                node_index: ni(s.node)?,
                kind: s.kind,
                name: String::new(),
                target: OneWayTarget::Spring(np + i),
                base: OneWayBase::Matrix(s.k),
                components,
            });
        }
        for (i, g) in soil.iter().enumerate() {
            let components: Vec<usize> = [(0usize, g.k.0), (1, g.k.1)]
                .iter()
                .filter(|(_, k)| *k > 0.0)
                .map(|(a, _)| *a)
                .collect();
            if g.kind == SpringKind::Linear || components.is_empty() {
                continue;
            }
            out.push(OneWayEntry {
                source: OneWaySource::SoilSpring,
                source_index: i,
                id: g.def_id,
                node: g.node,
                node_j: None,
                node_index: g.node_index,
                kind: g.kind,
                name: String::new(),
                target: OneWayTarget::Spring(g.spring_index),
                base: OneWayBase::Soil(g.k.0, g.k.1),
                components,
            });
        }
        // Elastic links are assembled first among the links.
        for (i, l) in b.elastic_links.iter().enumerate() {
            let components: Vec<usize> = (0..6).filter(|&a| l.k[a] > 0.0).collect();
            if l.kind == SpringKind::Linear || components.is_empty() {
                continue;
            }
            out.push(OneWayEntry {
                source: OneWaySource::ElasticLink,
                source_index: i,
                id: l.id,
                node: l.node_i,
                node_j: Some(l.node_j),
                node_index: ni(l.node_i)?,
                kind: l.kind,
                name: String::new(),
                target: OneWayTarget::Link(i),
                base: OneWayBase::Link(l.k),
                components,
            });
        }
        // B2b general links (spring types) expand right after the
        // manual elastic links; Rigid-type assignments expand to
        // constraints later and never enter the registry.  The
        // link index counts every spring-type assignment (Linear
        // ones included), matching `apply_boundary`.
        let mut link_index = b.elastic_links.len();
        for (i, l) in b.general_links.iter().enumerate() {
            let Some(p) = b.general_link_property(l.property_id) else {
                continue;
            };
            let Some(kind) = p.kind.spring_kind() else {
                continue;
            };
            let components: Vec<usize> = (0..6).filter(|&a| p.k[a] > 0.0).collect();
            if kind != SpringKind::Linear && !components.is_empty() {
                out.push(OneWayEntry {
                    source: OneWaySource::GeneralLink,
                    source_index: i,
                    id: l.id,
                    node: l.node_i,
                    node_j: Some(l.node_j),
                    node_index: ni(l.node_i)?,
                    kind,
                    name: p.name.clone(),
                    target: OneWayTarget::Link(link_index),
                    base: OneWayBase::Link(p.k),
                    components,
                });
            }
            link_index += 1;
        }
        Ok(out)
    }

    /// One-way flags present on manual springs / links or soil
    /// definitions (whether or not they have stiffness).
    pub fn has_one_way_flags(&self) -> bool {
        let b = self.boundary();
        b.point_springs.iter().any(|s| s.kind != SpringKind::Linear)
            || b.general_springs
                .iter()
                .any(|s| s.kind != SpringKind::Linear)
            || b.elastic_links.iter().any(|s| s.kind != SpringKind::Linear)
            || b.soil_springs.iter().any(|s| s.kind != SpringKind::Linear)
            || b.general_link_properties.iter().any(|p| {
                matches!(
                    p.kind.spring_kind(),
                    Some(SpringKind::CompressionOnly | SpringKind::TensionOnly)
                ) && b.general_links.iter().any(|l| l.property_id == p.id)
            })
    }
}

#[cfg(test)]
#[path = "one_way_tests.rs"]
mod tests;
