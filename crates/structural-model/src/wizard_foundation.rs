//! 0.18a wizard foundation: ownership marking, full regeneration,
//! default provenance and generation reports, shared by the bridge
//! wizards (R.C. Slab validates it in 0.18a; Frame/Box reuses it in 0.18b;
//! Prestressed Composite reuses it in 0.19a, extending the record
//! additively with name-keyed construction-stage / CS-PS classes:
//! stages, structure / boundary / load groups, time-dependent
//! materials, composite-section definitions and prestress beam
//! loads — name-keyed like the model data itself, so no new
//! id-reference slots appear).
//!
//! Locked semantics (yan, 2026-12-29):
//! * every object a wizard generates is recorded in a
//!   [`WizardOwnership`] (nodes / members / plates / materials /
//!   sections / load cases / combinations / surface lanes / vehicles /
//!   moving cases), persisted with the project;
//! * regeneration replaces **all** owned objects (zero residue) and
//!   leaves non-owned model data untouched;
//! * if the owned objects no longer match the generation fingerprint
//!   (manual edits, deletions, or non-owned objects now referencing
//!   owned ones), regeneration refuses by name until the user
//!   explicitly confirms discarding those edits;
//! * every default the wizard invents is listed in the
//!   [`GenerationReport`] with its provenance, and the report counts
//!   reconcile against the ownership record (full-list accounting,
//!   X4 silent-error rule).
//!
//! The fingerprint is id-invariant (geometry / names / values, not
//! ids), so renumbering or compacting ids does not masquerade as a
//! manual edit.  Node/member slots of the ownership record itself are
//! registered in the id-reference registry (`edit_model::id_refs`), so
//! renumber / merge / delete keep them pointing at the same entities
//! (or drop them, which the fingerprint then reports as an edit).

use serde::{Deserialize, Serialize};

use crate::edit_model::{EditModel, LoadCaseId, MemberId, NodeId};
use crate::properties::{MaterialId, SectionId};

/// One invented default with where it came from.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DefaultProvenance {
    /// Field / quantity name (English label; GUI translates).
    pub field: String,
    /// Value as generated (display string with unit).
    pub value: String,
    /// `"wizard default"`, `"JTG 3362-2018 material database"`,
    /// `"user input"`, … — never a code clause the value was not
    /// verified against.
    pub source: String,
}

/// Full-list accounting of one generation: counts reconcile against
/// the ownership record, defaults carry provenance, approximations
/// are named warnings (they also reach the wizard summary).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerationReport {
    pub kind: String,
    pub nodes: usize,
    pub members: usize,
    pub plates: usize,
    pub materials: usize,
    pub sections: usize,
    pub supports: usize,
    pub load_cases: usize,
    pub combinations: usize,
    pub surface_lanes: usize,
    /// Member-chain traffic lanes (0.18b frame/box).
    #[serde(default)]
    pub lanes: usize,
    pub vehicles: usize,
    pub moving_cases: usize,
    pub surface_channels: usize,
    /// Construction stages (0.19a prestressed composite).
    #[serde(default)]
    pub stages: usize,
    /// CS/PS composite-section definitions (0.19a).
    #[serde(default)]
    pub composite_sections: usize,
    /// CS/PS prestress beam loads (0.19a).
    #[serde(default)]
    pub prestress_loads: usize,
    /// One line per generated load / action, so double counting is
    /// visible before generating (e.g. self weight vs SIDL).
    pub load_items: Vec<String>,
    pub defaults: Vec<DefaultProvenance>,
    pub warnings: Vec<String>,
}

impl GenerationReport {
    /// Reconcile the report counts against an ownership record.
    /// Returns the named mismatches (empty = reconciled).
    pub fn reconcile(&self, o: &WizardOwnership) -> Vec<String> {
        let mut bad = Vec::new();
        let mut chk = |name: &str, a: usize, b: usize| {
            if a != b {
                bad.push(format!("{name}: report {a} vs ownership {b}"));
            }
        };
        chk("nodes", self.nodes, o.nodes.len());
        chk("members", self.members, o.members.len());
        chk("plates", self.plates, o.plates.len());
        chk("materials", self.materials, o.materials.len());
        chk("sections", self.sections, o.sections.len());
        chk("load_cases", self.load_cases, o.load_cases.len());
        chk("combinations", self.combinations, o.combinations.len());
        chk("surface_lanes", self.surface_lanes, o.surface_lanes.len());
        chk("lanes", self.lanes, o.lanes.len());
        chk("vehicles", self.vehicles, o.vehicles.len());
        chk("moving_cases", self.moving_cases, o.moving_cases.len());
        chk(
            "surface_channels",
            self.surface_channels,
            o.surface_channels.len(),
        );
        chk("stages", self.stages, o.stage_names.len());
        chk(
            "composite_sections",
            self.composite_sections,
            o.composite_sections.len(),
        );
        chk(
            "prestress_loads",
            self.prestress_loads,
            o.prestress_loads.len(),
        );
        if self.kind != o.kind {
            bad.push(format!(
                "kind: report {} vs ownership {}",
                self.kind, o.kind
            ));
        }
        bad
    }
}

/// Ownership record of one wizard generation.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WizardOwnership {
    /// `"rc_slab"` / `"rc_frame_box"` / `"prestressed_composite"`.
    pub kind: String,
    pub nodes: Vec<u32>,
    pub members: Vec<u32>,
    pub plates: Vec<u32>,
    pub materials: Vec<u32>,
    pub sections: Vec<u32>,
    pub load_cases: Vec<u32>,
    pub combinations: Vec<u32>,
    pub surface_lanes: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<u32>,
    pub vehicles: Vec<u32>,
    pub moving_cases: Vec<u32>,
    /// Influence-surface channels as `"plate:{id}:{component}"` /
    /// `"node:{id}:{component}"` / `"member:{id}:{component}"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_channels: Vec<String>,
    /// Owned construction stage names (0.19a; name-keyed like
    /// the stage data itself).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage_names: Vec<String>,
    /// Owned structure group names (0.19a).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub structure_groups: Vec<String>,
    /// Owned boundary group names (0.19a).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boundary_groups: Vec<String>,
    /// Owned load group names (0.19a).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_groups: Vec<String>,
    /// Owned time-dependent material names (0.19a).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub td_materials: Vec<String>,
    /// Owned CS/PS composite-section definition names (0.19a).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub composite_sections: Vec<String>,
    /// Owned CS/PS prestress beam load names (0.19a).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prestress_loads: Vec<String>,
    /// Id-invariant fingerprint of the owned objects at generation.
    pub fingerprint: String,
    pub report: GenerationReport,
}

impl WizardOwnership {
    pub fn is_empty(&self) -> bool {
        self.kind.is_empty()
    }

    /// Stamp the fingerprint from the model as generated and check
    /// the report reconciles; a mismatch is a wizard bug, refused
    /// by name rather than persisted.
    pub fn seal(&mut self, model: &EditModel) -> Result<(), String> {
        let bad = self.report.reconcile(self);
        if !bad.is_empty() {
            return Err(format!(
                "wizard generation report does not reconcile: {}",
                bad.join("; ")
            ));
        }
        self.fingerprint = fingerprint(model, self);
        Ok(())
    }
}

fn fmt3(v: [f64; 3]) -> String {
    format!("{:.6},{:.6},{:.6}", v[0], v[1], v[2])
}

/// Id-invariant canonical snapshot of the owned objects.
fn snapshot(model: &EditModel, o: &WizardOwnership) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let coord = |id: u32| {
        model
            .node(NodeId(id))
            .map(|n| fmt3([n.x, n.y, n.z]))
            .unwrap_or_else(|| format!("missing-node-{id}"))
    };
    for &id in &o.nodes {
        lines.push(format!("node {}", coord(id)));
    }
    for (n, s) in model.supports() {
        if o.nodes.contains(&n.0) {
            lines.push(format!("support {} {:?}", coord(n.0), s.dofs()));
        }
    }
    for &id in &o.members {
        match model.member(MemberId(id)) {
            Some(m) => lines.push(format!(
                "member {} {} density {:.3} releases {:?}",
                coord(m.node_i.0),
                coord(m.node_j.0),
                m.density,
                m.releases
            )),
            None => lines.push(format!("member missing-{id}")),
        }
    }
    for &id in &o.plates {
        match model.plates().plate(id) {
            Some(p) => {
                let mut cs: Vec<String> = p.nodes.iter().map(|&n| coord(n)).collect();
                cs.sort();
                lines.push(format!(
                    "plate {} t {:.6} kind {:?} material {}",
                    cs.join(" "),
                    p.thickness,
                    p.kind,
                    p.material
                        .and_then(|m| model.material(MaterialId(m)))
                        .map(|m| m.name.clone())
                        .unwrap_or_else(|| "default".into())
                ));
            }
            None => lines.push(format!("plate missing-{id}")),
        }
    }
    for pr in &model.plates().pressures {
        if o.plates.contains(&pr.plate) && o.load_cases.contains(&pr.case) {
            let case = model
                .load_case(LoadCaseId(pr.case))
                .map(|c| c.name.clone())
                .unwrap_or_default();
            lines.push(format!(
                "pressure plate-{} {case} {:.3} {:?}",
                pr.plate, pr.p, pr.dir
            ));
        }
    }
    // 0.18b: member/nodal loads and point springs on owned objects
    // are part of the generation (SIDL / deck-overhang loads, soil
    // springs) — a manual change to them must refuse regeneration
    // like any other manual edit, not silently ride along.
    for (m, load, case) in model.member_uniform_loads_all() {
        if o.members.contains(&m.0) && o.load_cases.contains(&case.0) {
            let cname = model
                .load_case(*case)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            let ends = model
                .member(*m)
                .map(|mm| format!("{} {}", coord(mm.node_i.0), coord(mm.node_j.0)))
                .unwrap_or_else(|| format!("missing-{}", m.0));
            lines.push(format!(
                "member-load {ends} {cname} {:.3} {:.3} {:.3}",
                load.qx, load.qy, load.qz
            ));
        }
    }
    for (n, load, case) in model.nodal_loads_all() {
        if o.nodes.contains(&n.0) && o.load_cases.contains(&case.0) {
            let cname = model
                .load_case(*case)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            lines.push(format!(
                "nodal-load {} {cname} {:.3} {:.3} {:.3} {:.3} {:.3} {:.3}",
                coord(n.0),
                load.fx,
                load.fy,
                load.fz,
                load.mx,
                load.my,
                load.mz
            ));
        }
    }
    for sp in &model.boundary().point_springs {
        if o.nodes.contains(&sp.node) {
            lines.push(format!(
                "point-spring {} {:?} {:?}",
                coord(sp.node),
                sp.k,
                sp.kind
            ));
        }
    }
    for &id in &o.materials {
        match model.material(MaterialId(id)) {
            Some(m) => lines.push(format!(
                "material {} E {:.6e} nu {:.4} rho {:.3}",
                m.name, m.e, m.nu, m.density
            )),
            None => lines.push(format!("material missing-{id}")),
        }
    }
    for &id in &o.sections {
        match model.section_prop(SectionId(id)) {
            Some(s) => lines.push(format!("section {} {:?}", s.name, s.shape)),
            None => lines.push(format!("section missing-{id}")),
        }
    }
    for &id in &o.load_cases {
        match model.load_case(LoadCaseId(id)) {
            Some(c) => lines.push(format!(
                "case {} sw {} factor {:.4} dir {}",
                c.name,
                c.self_weight,
                c.self_weight_factor,
                fmt3(c.self_weight_dir)
            )),
            None => lines.push(format!("case missing-{id}")),
        }
    }
    for &id in &o.combinations {
        match model.combinations().iter().find(|c| c.id.0 == id) {
            Some(c) => {
                let terms: Vec<String> = c
                    .terms
                    .iter()
                    .map(|t| {
                        format!(
                            "{}x{:.4}",
                            model
                                .load_case(t.case)
                                .map(|x| x.name.clone())
                                .unwrap_or_else(|| format!("case-{}", t.case.0)),
                            t.factor
                        )
                    })
                    .collect();
                lines.push(format!("combo {} {}", c.name, terms.join("+")));
            }
            None => lines.push(format!("combo missing-{id}")),
        }
    }
    let mv = &model.loads().moving;
    for &id in &o.surface_lanes {
        match mv.surface_lanes.iter().find(|l| l.id == id) {
            Some(l) => lines.push(format!(
                "surface-lane {} plates {} heading {:.3} offset {:.4} width {:.4}",
                l.name,
                l.plates.len(),
                l.heading_deg,
                l.offset,
                l.width
            )),
            None => lines.push(format!("surface-lane missing-{id}")),
        }
    }
    for &id in &o.lanes {
        match mv.lanes.iter().find(|l| l.id == id) {
            Some(l) => lines.push(format!(
                "lane {} members {} ecc {:.4} width {:.4}",
                l.name,
                l.members.len(),
                l.eccentricity,
                l.width
            )),
            None => lines.push(format!("lane missing-{id}")),
        }
    }
    for &id in &o.vehicles {
        match mv.vehicles.iter().find(|v| v.id == id) {
            Some(v) => lines.push(format!("vehicle {} {:?}", v.name, v.kind)),
            None => lines.push(format!("vehicle missing-{id}")),
        }
    }
    for &id in &o.moving_cases {
        match mv.cases.iter().find(|c| c.id == id) {
            Some(c) => lines.push(format!(
                "moving-case {} vehicle {} lanes {} scale {:.4}",
                c.name,
                c.vehicle,
                c.surface_lanes.len() + c.lanes.len(),
                c.scale
            )),
            None => lines.push(format!("moving-case missing-{id}")),
        }
    }
    for ch in &mv.surface_channels {
        let owned = match ch.kind {
            crate::moving::ChannelKind::PlateCentroid => o.plates.contains(&ch.id),
            crate::moving::ChannelKind::Displacement | crate::moving::ChannelKind::Reaction => {
                o.nodes.contains(&ch.id)
            }
            crate::moving::ChannelKind::MemberForce => o.members.contains(&ch.id),
        };
        if owned {
            lines.push(format!("channel {:?} {} {}", ch.kind, ch.id, ch.component));
        }
    }
    // 0.19a: construction-stage / CS-PS classes.  Group and
    // stage membership is rendered through coordinates / case
    // names, never ids, so renumbering stays invisible while a
    // manual change to a stage, group, composite definition or
    // prestress load changes the fingerprint.
    let cs = &model.loads().stage;
    let member_ends = |id: u32| {
        model
            .member(MemberId(id))
            .map(|mm| format!("{} {}", coord(mm.node_i.0), coord(mm.node_j.0)))
            .unwrap_or_else(|| format!("missing-{id}"))
    };
    for name in &o.structure_groups {
        match cs.structure_groups.iter().find(|g| &g.name == name) {
            Some(g) => {
                let mut ends: Vec<String> = g.ids.iter().map(|&id| member_ends(id)).collect();
                ends.sort();
                lines.push(format!("structure-group {name} {}", ends.join(" ")));
            }
            None => lines.push(format!("structure-group missing-{name}")),
        }
    }
    for name in &o.boundary_groups {
        match cs.boundary_groups.iter().find(|g| &g.name == name) {
            Some(g) => {
                let mut cs2: Vec<String> = g.ids.iter().map(|&id| coord(id)).collect();
                cs2.sort();
                lines.push(format!("boundary-group {name} {}", cs2.join(" ")));
            }
            None => lines.push(format!("boundary-group missing-{name}")),
        }
    }
    for name in &o.load_groups {
        match cs.load_groups.iter().find(|g| &g.name == name) {
            Some(g) => {
                let cases: Vec<String> = g
                    .cases
                    .iter()
                    .map(|&c| {
                        model
                            .load_case(LoadCaseId(c))
                            .map(|x| x.name.clone())
                            .unwrap_or_else(|| format!("case-{c}"))
                    })
                    .collect();
                lines.push(format!("load-group {name} {}", cases.join("+")));
            }
            None => lines.push(format!("load-group missing-{name}")),
        }
    }
    for name in &o.stage_names {
        match cs.stages.iter().find(|st| &st.name == name) {
            Some(st) => lines.push(format!(
                "stage {name} dur {:.4} steps {:?} on {:?} off {:?} bnd-on {:?} bnd-off {:?} loads-on {:?} loads-off {:?} tendons {:?}",
                st.duration,
                st.extra_steps,
                st.elements_on
                    .iter()
                    .map(|a| format!("{}@{:.3}", a.group, a.age))
                    .collect::<Vec<_>>(),
                st.elements_off,
                st.boundaries_on,
                st.boundaries_off,
                st.loads_on,
                st.loads_off,
                st.tendons_on
            )),
            None => lines.push(format!("stage missing-{name}")),
        }
    }
    for name in &o.td_materials {
        match cs.td_materials.iter().find(|t| &t.name == name) {
            Some(t) => lines.push(format!("td-material {name} {t:?}")),
            None => lines.push(format!("td-material missing-{name}")),
        }
        for (mat, td) in &cs.td_links {
            if td == name {
                let mname = model
                    .material(MaterialId(*mat))
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| format!("material-{mat}"));
                lines.push(format!("td-link {mname} {name}"));
            }
        }
    }
    let mat_name = |id: Option<u32>| {
        id.and_then(|i| model.material(MaterialId(i)))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "none".into())
    };
    let sec_name = |id: Option<u32>| {
        id.and_then(|i| model.section_prop(SectionId(i)))
            .map(|x| x.name.clone())
            .unwrap_or_else(|| "none".into())
    };
    for name in &o.composite_sections {
        match model
            .loads()
            .cs_ps
            .composite_sections
            .iter()
            .find(|c| &c.name == name)
        {
            Some(c) => {
                // The element's own assignment must stay part 1;
                // reassigning it is a manual edit too.
                if let Some(mm) = model.member(MemberId(c.member)) {
                    lines.push(format!(
                        "composite-member {name} mat {} sec {}",
                        mm.material
                            .and_then(|i| model.material(i))
                            .map(|x| x.name.clone())
                            .unwrap_or_else(|| "none".into()),
                        mm.section_id
                            .and_then(|i| model.section_prop(i))
                            .map(|x| x.name.clone())
                            .unwrap_or_else(|| "none".into())
                    ));
                }
                lines.push(format!(
                    "composite-section {name} {} p1 {}/{} p2 {}/{} eff {} bearer {:?} factor {:.4}",
                    member_ends(c.member),
                    mat_name(c.part1_material),
                    sec_name(c.part1_section),
                    mat_name(c.part2_material),
                    sec_name(c.part2_section),
                    c.effective_stage,
                    c.wet_concrete_bearer,
                    c.wet_concrete_factor
                ))
            }
            None => lines.push(format!("composite-section missing-{name}")),
        }
    }
    for name in &o.prestress_loads {
        match model
            .loads()
            .cs_ps
            .prestress_beam_loads
            .iter()
            .find(|c| &c.name == name)
        {
            Some(c) => lines.push(format!(
                "prestress-load {name} {} case {} P {:.3} e {:.6} {:.6} {:.6}",
                member_ends(c.member),
                model
                    .load_case(LoadCaseId(c.case))
                    .map(|x| x.name.clone())
                    .unwrap_or_else(|| format!("case-{}", c.case)),
                c.force,
                c.e_end,
                c.e_mid,
                c.e_end_j()
            )),
            None => lines.push(format!("prestress-load missing-{name}")),
        }
    }
    lines.sort();
    lines
}

/// FNV-1a over the canonical snapshot (stable across runs/platforms).
pub fn fingerprint(model: &EditModel, o: &WizardOwnership) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for line in snapshot(model, o) {
        for b in line.bytes().chain(std::iter::once(b'\n')) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// Manual-edit / interference detection: owned objects changed since
/// generation, or non-owned objects now reference owned ones (those
/// references would dangle or silently change meaning on
/// regeneration).  Empty = clean regeneration.
pub fn manual_edits(model: &EditModel, o: &WizardOwnership) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if fingerprint(model, o) != o.fingerprint {
        out.push(format!(
            "{} owned objects differ from the generation fingerprint (manual edits or deletions)",
            o.kind
        ));
    }
    // Non-owned plates/members using owned nodes or material.
    let ext_plates = model
        .plates()
        .plates
        .iter()
        .filter(|p| !o.plates.contains(&p.id))
        .filter(|p| {
            p.nodes.iter().any(|n| o.nodes.contains(n))
                || p.material.is_some_and(|m| o.materials.contains(&m))
        })
        .count();
    if ext_plates > 0 {
        out.push(format!(
            "{ext_plates} non-owned plate(s) reference owned nodes/material"
        ));
    }
    let ext_members = model
        .members()
        .iter()
        .filter(|m| !o.members.contains(&m.id.0))
        .filter(|m| {
            o.nodes.contains(&m.node_i.0)
                || o.nodes.contains(&m.node_j.0)
                || m.material.is_some_and(|x| o.materials.contains(&x.0))
                || m.section_id.is_some_and(|x| o.sections.contains(&x.0))
        })
        .count();
    if ext_members > 0 {
        out.push(format!(
            "{ext_members} non-owned member(s) reference owned nodes/material/section"
        ));
    }
    let ext_combos = model
        .combinations()
        .iter()
        .filter(|c| !o.combinations.contains(&c.id.0))
        .filter(|c| c.terms.iter().any(|t| o.load_cases.contains(&t.case.0)))
        .count();
    if ext_combos > 0 {
        out.push(format!(
            "{ext_combos} non-owned combination(s) reference owned load cases"
        ));
    }
    let mv = &model.loads().moving;
    let ext_lanes = mv
        .surface_lanes
        .iter()
        .filter(|l| !o.surface_lanes.contains(&l.id))
        .filter(|l| l.plates.iter().any(|p| o.plates.contains(p)))
        .count();
    let ext_tlanes = mv
        .lanes
        .iter()
        .filter(|l| !o.lanes.contains(&l.id))
        .filter(|l| l.members.iter().any(|m| o.members.contains(m)))
        .count();
    if ext_tlanes > 0 {
        out.push(format!(
            "{ext_tlanes} non-owned traffic lane(s) reference owned members"
        ));
    }
    if ext_lanes > 0 {
        out.push(format!(
            "{ext_lanes} non-owned surface lane(s) reference owned plates"
        ));
    }
    // 0.19a: non-owned stage / CS-PS data referencing owned
    // objects would dangle or change meaning on regeneration.
    let cs = &model.loads().stage;
    let ext_sgroups = cs
        .structure_groups
        .iter()
        .filter(|g| !o.structure_groups.contains(&g.name))
        .filter(|g| g.ids.iter().any(|id| o.members.contains(id)))
        .count();
    if ext_sgroups > 0 {
        out.push(format!(
            "{ext_sgroups} non-owned structure group(s) reference owned members"
        ));
    }
    let ext_bgroups = cs
        .boundary_groups
        .iter()
        .filter(|g| !o.boundary_groups.contains(&g.name))
        .filter(|g| g.ids.iter().any(|id| o.nodes.contains(id)))
        .count();
    if ext_bgroups > 0 {
        out.push(format!(
            "{ext_bgroups} non-owned boundary group(s) reference owned nodes"
        ));
    }
    let ext_lgroups = cs
        .load_groups
        .iter()
        .filter(|g| !o.load_groups.contains(&g.name))
        .filter(|g| g.cases.iter().any(|c| o.load_cases.contains(c)))
        .count();
    if ext_lgroups > 0 {
        out.push(format!(
            "{ext_lgroups} non-owned load group(s) reference owned load cases"
        ));
    }
    let owned_group_names: Vec<&String> = o
        .structure_groups
        .iter()
        .chain(o.boundary_groups.iter())
        .chain(o.load_groups.iter())
        .collect();
    let ext_stages = cs
        .stages
        .iter()
        .filter(|st| !o.stage_names.contains(&st.name))
        .filter(|st| {
            st.elements_on
                .iter()
                .any(|a| owned_group_names.contains(&&a.group))
                || st
                    .elements_off
                    .iter()
                    .chain(st.boundaries_on.iter())
                    .chain(st.boundaries_off.iter())
                    .chain(st.loads_on.iter())
                    .chain(st.loads_off.iter())
                    .any(|g| owned_group_names.contains(&g))
        })
        .count();
    if ext_stages > 0 {
        out.push(format!(
            "{ext_stages} non-owned construction stage(s) reference owned groups"
        ));
    }
    let ext_csps = model
        .loads()
        .cs_ps
        .composite_sections
        .iter()
        .filter(|c| !o.composite_sections.contains(&c.name))
        .filter(|c| o.members.contains(&c.member))
        .count()
        + model
            .loads()
            .cs_ps
            .prestress_beam_loads
            .iter()
            .filter(|c| !o.prestress_loads.contains(&c.name))
            .filter(|c| o.members.contains(&c.member) || o.load_cases.contains(&c.case))
            .count()
        + model
            .loads()
            .cs_ps
            .pre_composite_sections
            .iter()
            .filter(|c| o.members.contains(&c.member))
            .count()
        + model
            .loads()
            .cs_ps
            .tendon_locations
            .iter()
            .filter(|c| o.members.contains(&c.member))
            .count();
    if ext_csps > 0 {
        out.push(format!(
            "{ext_csps} non-owned CS/PS entr(ies) reference owned members/cases"
        ));
    }
    let ext_tdlinks = cs
        .td_links
        .iter()
        .filter(|(mat, td)| o.materials.contains(mat) && !o.td_materials.contains(td))
        .count();
    if ext_tdlinks > 0 {
        out.push(format!(
            "{ext_tdlinks} non-owned time-dependent link(s) reference owned materials"
        ));
    }
    let ext_tendons = cs
        .tendons
        .profiles
        .iter()
        .filter(|t| t.members.iter().any(|m| o.members.contains(m)))
        .count();
    if ext_tendons > 0 && !o.prestress_loads.is_empty() {
        out.push(format!(
            "{ext_tendons} tendon profile(s) cover owned members that also carry wizard prestress beam loads (double prestress)"
        ));
    }
    out
}

/// Remove every owned object from a clone of `model` (zero residue),
/// preserving all non-owned data.  The ownership record itself is
/// cleared from the bridge wizard data.
pub fn remove_owned(model: &EditModel, o: &WizardOwnership) -> Result<EditModel, String> {
    let mut m = model.clone();
    // Moving data first (lanes reference plates; cases reference
    // lanes/vehicles), then combinations, then load cases.
    m.edit_loads(|l| {
        let mv = &mut l.moving;
        mv.cases.retain(|c| !o.moving_cases.contains(&c.id));
        mv.surface_channels.retain(|ch| {
            let key = match ch.kind {
                crate::moving::ChannelKind::PlateCentroid => {
                    format!("plate:{}:{}", ch.id, ch.component)
                }
                crate::moving::ChannelKind::Displacement | crate::moving::ChannelKind::Reaction => {
                    format!("node:{}:{}", ch.id, ch.component)
                }
                crate::moving::ChannelKind::MemberForce => {
                    format!("member:{}:{}", ch.id, ch.component)
                }
            };
            !o.surface_channels.contains(&key)
        });
        mv.surface_lanes
            .retain(|x| !o.surface_lanes.contains(&x.id));
        mv.lanes.retain(|x| !o.lanes.contains(&x.id));
        mv.vehicles.retain(|v| !o.vehicles.contains(&v.id));
        l.combos.retain(|c| !o.combinations.contains(&c.combo));
        // 0.19a name-keyed classes.  Removal matches by owned
        // name OR by linkage to owned objects (a renamed owned
        // stage/group/entry is a manual edit the fingerprint
        // already refused; on confirmed discard it must still
        // not leave residue, while a group the user repointed
        // at their own objects is theirs and stays).
        let subset =
            |ids: &[u32], owned: &[u32]| !ids.is_empty() && ids.iter().all(|id| owned.contains(id));
        let mut gone_groups: Vec<String> = Vec::new();
        l.stage.structure_groups.retain(|g| {
            let gone = o.structure_groups.contains(&g.name) || subset(&g.ids, &o.members);
            if gone {
                gone_groups.push(g.name.clone());
            }
            !gone
        });
        l.stage.boundary_groups.retain(|g| {
            let gone = o.boundary_groups.contains(&g.name) || subset(&g.ids, &o.nodes);
            if gone {
                gone_groups.push(g.name.clone());
            }
            !gone
        });
        l.stage.load_groups.retain(|g| {
            let gone = o.load_groups.contains(&g.name) || subset(&g.cases, &o.load_cases);
            if gone {
                gone_groups.push(g.name.clone());
            }
            !gone
        });
        l.stage.stages.retain(|st| {
            !(o.stage_names.contains(&st.name)
                || st
                    .elements_on
                    .iter()
                    .any(|a| gone_groups.contains(&a.group))
                || st
                    .elements_off
                    .iter()
                    .chain(st.boundaries_on.iter())
                    .chain(st.boundaries_off.iter())
                    .chain(st.loads_on.iter())
                    .chain(st.loads_off.iter())
                    .any(|g| gone_groups.contains(g)))
        });
        l.stage
            .td_materials
            .retain(|t| !o.td_materials.contains(&t.name));
        l.stage
            .td_links
            .retain(|(mat, td)| !o.td_materials.contains(td) && !o.materials.contains(mat));
        l.cs_ps
            .composite_sections
            .retain(|c| !(o.composite_sections.contains(&c.name) || o.members.contains(&c.member)));
        l.cs_ps.prestress_beam_loads.retain(|c| {
            !(o.prestress_loads.contains(&c.name)
                || o.members.contains(&c.member)
                || o.load_cases.contains(&c.case))
        });
        l.bridge.ownership.retain(|x| x.kind != o.kind);
    })
    .map_err(|e| e.message())?;
    for &id in &o.combinations {
        if m.combinations().iter().any(|c| c.id.0 == id) {
            m.delete_load_combination(LoadCaseId(id))
                .map_err(|e| e.message())?;
        }
    }
    for &id in &o.load_cases {
        if m.load_case(LoadCaseId(id)).is_some() {
            if m.load_cases().len() <= 1 {
                // Never strand the model without a case: rename the
                // survivor back to the plain default instead of
                // deleting it (it stops being wizard-owned).
                m.rename_load_case(LoadCaseId(id), crate::edit_model::DEFAULT_CASE_NAME)
                    .map_err(|e| e.message())?;
                m.set_case_self_weight(LoadCaseId(id), false)
                    .map_err(|e| e.message())?;
            } else {
                m.delete_load_case(LoadCaseId(id))
                    .map_err(|e| e.message())?;
            }
        }
    }
    if !o.plates.is_empty() {
        let gone = o.plates.clone();
        m.edit_plates(|d| d.remove_plates(&gone))
            .map_err(|e| e.message())?;
    }
    for &id in &o.members {
        if m.member(MemberId(id)).is_some() {
            m.delete_member(MemberId(id)).map_err(|e| e.message())?;
        }
    }
    for &id in &o.nodes {
        if m.node(NodeId(id)).is_some() {
            m.delete_node_cascade(NodeId(id)).map_err(|e| e.message())?;
        }
    }
    for &id in &o.materials {
        if m.material(MaterialId(id)).is_some() {
            m.delete_material(MaterialId(id)).map_err(|e| e.message())?;
        }
    }
    for &id in &o.sections {
        if m.section_prop(SectionId(id)).is_some() {
            m.delete_section(SectionId(id)).map_err(|e| e.message())?;
        }
    }
    Ok(m)
}

/// Prepare regeneration: returns the model with the previous owned
/// objects removed.  Refuses by name when manual edits exist and
/// `confirm_discard_edits` is false.
pub fn prepare_regeneration(
    model: &EditModel,
    kind: &str,
    confirm_discard_edits: bool,
) -> Result<(EditModel, Vec<String>), String> {
    let Some(o) = model
        .loads()
        .bridge
        .ownership
        .iter()
        .find(|x| x.kind == kind)
        .cloned()
    else {
        return Ok((model.clone(), Vec::new()));
    };
    let edits = manual_edits(model, &o);
    if !edits.is_empty() && !confirm_discard_edits {
        return Err(format!(
            "regeneration would discard manual edits to wizard-owned objects: {}; confirm explicitly to replace them",
            edits.join("; ")
        ));
    }
    let cleaned = remove_owned(model, &o)?;
    Ok((cleaned, edits))
}
