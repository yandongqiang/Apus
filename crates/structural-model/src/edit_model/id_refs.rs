//! X3a: the **id-reference registry** — the single enumeration of every
//! persisted data class that holds a node id or a member (element) id.
//!
//! Before X3a, node/member renumbering, compact numbering and node
//! merging each hand-listed the classes they remembered to re-point,
//! and the lists had fallen behind the data model: springs, links,
//! dynamic loads, groups, design parameters and more kept pointing at
//! the *old* id after a renumber — which usually still exists, so
//! validation passed and the model silently computed wrong (scope
//! check 2026-12-26, pitfalls 1–3).
//!
//! The registry fixes the root cause:
//!
//! * [`NODE_ID_REF_CLASSES`] / [`MEMBER_ID_REF_CLASSES`] name every
//!   class, its merge policy, and its copy-carry disposition (X3b:
//!   carried / carried-if-complete / warned-not-carried, implemented
//!   in `super::copy_carry`).
//! * [`EditModel::for_each_node_ref`] /
//!   [`EditModel::for_each_member_ref`] visit every id slot, tagged
//!   with its registry name.  Renumbering is then just "apply the map
//!   to every slot", and the exhaustive regression test in this file
//!   builds a model containing every registered class and asserts
//!   each slot still points at the same entity afterwards — a new
//!   data class that registers here but is missing from the test
//!   model (or vice versa) fails the test.
//! * Node merging re-points through the same visitor, then applies
//!   the per-class merge policies (sum / survivor-wins / dedup /
//!   drop-self-link …) so no dangling reference survives.
//! * Deleting a node/member drops its references through the
//!   container `remove_node` / `remove_member` chains, which the same
//!   exhaustive test ties to this registry (after a delete, the
//!   visitor must find no slot still naming the deleted id).
//!
//! **Adding a data class that stores node/member ids:** add a row to
//! the table, a slot line to the visitor, the merge policy to
//! [`EditModel::merge_node_references`] if it needs more than plain
//! re-pointing, the drop to the owning container's `remove_*`, the
//! copy disposition to `super::copy_carry`, and an entry to the
//! exhaustive test model.  The tests fail until all of these agree.
//!
//! Deliberately *not* node/member references (audited, X3a): load
//! case / combination ids (`combos`, `load_groups.cases`, ULF
//! `base`/`unknowns`, design `combos_*`, …), material ids
//! (`td_links`, grade overrides, PSC `materials`), section ids
//! (`optimize.candidate_ids`, PSC `design_sections.1`, `rebar.section`),
//! plate ids (`plate_temps`, `surface_springs.plates`, MVa surface-lane plates / plate channels,
//! `plane_loads.plates`, building plate/wall params — cleaned up by
//! `remove_plates` when a plate dies), solid ids (face pressures),
//! result-function ids (`dynamic.concurrent_groups`), lane/vehicle/
//! function/storey ids, and name-keyed references (stage group
//! activations, tendon profiles by name, creep overrides by group
//! name; CSa CS/PS composite effective stage, time-load
//! group/stage, boundary-change groups/sets — dangling names
//! refused by
//! `CsPsData::validate`, and its material/section/case ids).  App-level view state (selection, hidden sets) is not
//! persisted in the model; the GUI clears it on renumber.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::{EditModel, MemberId, NodeId};
use crate::dynamic_loads::ResultChannel;

/// Which entity an id slot names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdEntity {
    Node,
    Member,
}

/// What node merging (many ids → one survivor) does to a class beyond
/// plain re-pointing.  Member classes use this for the duplicate /
/// collapsed members a node merge can create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergePolicy {
    /// Re-point only; duplicates are meaningful (loads sum in
    /// assembly, several definitions may name one entity).
    Repoint,
    /// Re-point, then de-duplicate the id list.
    RepointDedupList,
    /// Entries landing on the survivor combine by summation
    /// (parallel springs, nodal masses, nodal loads).
    Sum,
    /// One entry per entity: the survivor's own entry wins, a merged
    /// entry is inherited only when the survivor has none.
    SurvivorWins,
    /// A link whose two ends merge into one node is dropped.
    DropSelfLink,
    /// Entries the merge makes invalid are dropped (linear
    /// constraints that become self-referential / duplicated).
    DropInvalid,
    /// Connectivity of an element that collapses (repeated nodes)
    /// drops the element and, through the drop chains, its own
    /// references.
    CollapseDrop,
    /// `0` is a sentinel ("highest node" / auto), not node 0: only a
    /// non-zero id is re-pointed.  Node renumbering/compacting clamp
    /// the start to ≥ 1 so no node ever takes id 0 (X4a); turning
    /// these settings into `Option` is the root fix, still partial.
    SentinelRepoint,
}

/// Copy-carry disposition (X3b, pitfall 4: array/mirror/transform
/// copies), implemented in `super::copy_carry`.  Carry is gated by
/// the copy options (boundary / loads / properties); an option that
/// is off carries nothing of its classes and warns about nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyPolicy {
    /// Cloned onto the copy (fresh ids, references remapped) or, for
    /// membership lists, the copy joins the same list.
    Carried,
    /// Pairwise / multi-node classes (links, rigid links, linear
    /// constraints, gaps): cloned only when every referenced node
    /// is part of the same copy, otherwise not carried with an
    /// explicit warning.
    CarriedIfComplete,
    /// Paths / elevation-derived assignments (tapered groups,
    /// tendon profiles, traffic lanes, storey assignments): joining
    /// or cloning would be semantically wrong, so the copy skips
    /// them with an explicit warning.
    WarnedNotCarried,
    /// Connectivity / analysis settings / derived data: copying an
    /// entity must not duplicate these.
    NotApplicable,
}

/// One registered id-reference class.
#[derive(Debug, Clone, Copy)]
pub struct IdRefClass {
    /// Stable dotted name, also the visitor tag.
    pub name: &'static str,
    pub entity: IdEntity,
    pub merge: MergePolicy,
    pub copy: CopyPolicy,
}

const fn node_class(name: &'static str, merge: MergePolicy, copy: CopyPolicy) -> IdRefClass {
    IdRefClass {
        name,
        entity: IdEntity::Node,
        merge,
        copy,
    }
}

const fn member_class(name: &'static str, merge: MergePolicy, copy: CopyPolicy) -> IdRefClass {
    IdRefClass {
        name,
        entity: IdEntity::Member,
        merge,
        copy,
    }
}

use CopyPolicy::{Carried, CarriedIfComplete, NotApplicable, WarnedNotCarried};
use MergePolicy::{
    CollapseDrop, DropInvalid, DropSelfLink, Repoint, RepointDedupList, SentinelRepoint, Sum,
    SurvivorWins,
};

/// Every persisted class holding a **node** id.
pub const NODE_ID_REF_CLASSES: &[IdRefClass] = &[
    node_class("members.node_i/node_j", CollapseDrop, NotApplicable),
    node_class("plates.nodes", CollapseDrop, NotApplicable),
    node_class("solids.nodes", CollapseDrop, NotApplicable),
    node_class("supports", SurvivorWins, Carried),
    node_class("nodal_loads", Sum, Carried),
    node_class("boundary.point_springs.node", Sum, Carried),
    node_class("boundary.general_springs.node", Sum, Carried),
    node_class(
        "boundary.elastic_links.node_i/node_j",
        DropSelfLink,
        CarriedIfComplete,
    ),
    node_class(
        "boundary.rigid_links.master/slaves",
        RepointDedupList,
        CarriedIfComplete,
    ),
    node_class("boundary.node_axes.node", SurvivorWins, Carried),
    node_class(
        "boundary.seismic_devices.node_i/node_j",
        DropSelfLink,
        CarriedIfComplete,
    ),
    node_class(
        "boundary.general_links.node_i/node_j",
        DropSelfLink,
        CarriedIfComplete,
    ),
    node_class(
        "boundary.linear_constraints.slave_node/terms.node",
        DropInvalid,
        CarriedIfComplete,
    ),
    node_class("loads.nodal_temps.node", SurvivorWins, Carried),
    node_class("loads.body_forces.nodes", RepointDedupList, Carried),
    node_class("loads.settlements.node", SurvivorWins, Carried),
    node_class("loads.masses.node", Sum, Carried),
    node_class("loads.dynamic.loads.node", Repoint, Carried),
    // BaseShear result functions store node 0 as a sentinel; the
    // visitor skips them entirely.
    node_class(
        "loads.dynamic.result_functions.node",
        Repoint,
        NotApplicable,
    ),
    node_class("loads.stage.boundary_groups.ids", RepointDedupList, Carried),
    node_class(
        "loads.stage.cable_install.adjust_loads.node",
        Repoint,
        Carried,
    ),
    node_class("loads.storey.node_storey", SurvivorWins, WarnedNotCarried),
    node_class(
        "loads.storey.settlement_groups.nodes",
        RepointDedupList,
        Carried,
    ),
    node_class("loads.bridge.girder_lines", RepointDedupList, NotApplicable),
    node_class(
        "loads.bridge.ownership.nodes",
        RepointDedupList,
        NotApplicable,
    ),
    node_class("loads.precamber.rows.node", SurvivorWins, NotApplicable),
    node_class("loads.precamber.applied", SurvivorWins, NotApplicable),
    node_class(
        "loads.moving.concurrent_groups(kind=0).governing_id/entity_ids",
        RepointDedupList,
        NotApplicable,
    ),
    node_class(
        "loads.moving.surface_channels.node",
        Repoint,
        WarnedNotCarried,
    ),
    node_class("loads.moving.lane_supports.node", Repoint, WarnedNotCarried),
    node_class(
        "loads.moving.reaction_positions.node",
        Repoint,
        WarnedNotCarried,
    ),
    node_class(
        "loads.analysis_round.th.out_node",
        SentinelRepoint,
        NotApplicable,
    ),
    node_class(
        "loads.analysis_round.harmonic.out_node",
        SentinelRepoint,
        NotApplicable,
    ),
    node_class(
        "loads.analysis_round.pushover.control_node",
        SentinelRepoint,
        NotApplicable,
    ),
    node_class(
        "loads.nonlinear.control_node",
        SentinelRepoint,
        NotApplicable,
    ),
    node_class(
        "loads.nonlinear.gaps.node_i/node_j",
        DropSelfLink,
        CarriedIfComplete,
    ),
    node_class("loads.building.punching.node", SurvivorWins, Carried),
    node_class("loads.bridge_design.bearings.node", SurvivorWins, Carried),
];

/// Every persisted class holding a **member** (element) id.  The merge
/// policy describes what happens when a node merge collapses a member
/// (its references drop) or duplicates one (load classes drop like the
/// long-standing uniform/point-load rule; property / design / group
/// classes transfer to the surviving duplicate, survivor wins).
pub const MEMBER_ID_REF_CLASSES: &[IdRefClass] = &[
    member_class("member_uniform_loads", Repoint, Carried),
    member_class("member_point_loads", Repoint, Carried),
    member_class("boundary.end_offsets.member", SurvivorWins, Carried),
    member_class(
        "boundary.panel_zone.assignments.member",
        SurvivorWins,
        Carried,
    ),
    member_class(
        "loads.bridge.ownership.members",
        RepointDedupList,
        NotApplicable,
    ),
    member_class("boundary.soil_springs.members", RepointDedupList, Carried),
    member_class("loads.trapezoids.member", Repoint, Carried),
    member_class("loads.element_temps.member", Repoint, Carried),
    member_class("loads.gradients.member", Repoint, Carried),
    member_class("loads.section_temps.member", Repoint, Carried),
    member_class("loads.moment_loads.member", Repoint, Carried),
    member_class("tapered_groups.members", RepointDedupList, WarnedNotCarried),
    member_class(
        "loads.stage.structure_groups.ids",
        RepointDedupList,
        Carried,
    ),
    member_class(
        "loads.stage.tendons.profiles.members",
        RepointDedupList,
        WarnedNotCarried,
    ),
    member_class(
        "loads.stage.cable_install.cables.member",
        SurvivorWins,
        Carried,
    ),
    member_class("loads.cable.elements.member", SurvivorWins, Carried),
    member_class("loads.cable.pretensions.member", Repoint, Carried),
    member_class(
        "loads.moving.lanes.members",
        RepointDedupList,
        WarnedNotCarried,
    ),
    member_class(
        "loads.moving.concurrent_groups(kind=1).governing_id/entity_ids",
        RepointDedupList,
        NotApplicable,
    ),
    member_class(
        "loads.moving.surface_channels.member",
        Repoint,
        WarnedNotCarried,
    ),
    member_class("loads.storey.member_storey", SurvivorWins, WarnedNotCarried),
    member_class(
        "loads.storey.temp_groups.members",
        RepointDedupList,
        Carried,
    ),
    member_class("loads.psc.members", RepointDedupList, Carried),
    member_class("loads.psc.design_sections", SurvivorWins, Carried),
    member_class("loads.psc.shear_extra", RepointDedupList, Carried),
    member_class("loads.steel.members.member", SurvivorWins, Carried),
    member_class("loads.concrete.members.member", SurvivorWins, Carried),
    member_class("loads.steel_intl.members.member", SurvivorWins, Carried),
    member_class("loads.timber.members.member", SurvivorWins, Carried),
    member_class("loads.connections.connections.member", Repoint, Carried),
    member_class("loads.seismic.members.member", SurvivorWins, Carried),
    member_class("loads.composite.members.member", SurvivorWins, Carried),
    member_class("loads.building.src_members.member", SurvivorWins, Carried),
    member_class("loads.bridge_design.fatigue.member", SurvivorWins, Carried),
    member_class(
        "loads.bridge_design.stiffeners.member",
        SurvivorWins,
        Carried,
    ),
    member_class("loads.bridge_design.cracks.member", SurvivorWins, Carried),
    member_class(
        "loads.nonlinear.assignments.member_id",
        SurvivorWins,
        Carried,
    ),
    member_class(
        "loads.nonlinear.fibre.member_ids",
        RepointDedupList,
        Carried,
    ),
    // NL plastic-material assignment lists (membership list:
    // copies join the same named material).
    member_class(
        "loads.nonlinear.plastic_materials.member_ids",
        RepointDedupList,
        Carried,
    ),
    // TH2a member-force result functions (element id; the
    // general-link-force channel stores a general-link id in the
    // same field and is remapped by the merge path, not here).
    member_class(
        "loads.dynamic.result_functions.member",
        Repoint,
        NotApplicable,
    ),
    // IF initial forces: one record per member per table
    // (duplicate definition is a data-layer error).
    member_class(
        "loads.initial_forces.geometric.member",
        SurvivorWins,
        Carried,
    ),
    member_class("loads.initial_forces.element.member", SurvivorWins, Carried),
    // CSa CS/PS: one composite-section definition per member
    // (property-like class).  Time loads / boundary changes /
    // external markers name groups, stages and cases, not
    // members — no member-id class.
    member_class(
        "loads.cs_ps.composite_sections.member",
        SurvivorWins,
        Carried,
    ),
    // CSb CS/PS: prestress beam loads are load-like (several
    // may name one member; equivalent loads sum in assembly,
    // names stay unique), tendon locations name a tendon path
    // (copy warns, like tendon profiles; merge dedups by
    // (tendon, member) in `merge_member_references`), and
    // pre-composite is one definition per member like composite.
    member_class("loads.cs_ps.prestress_beam_loads.member", Repoint, Carried),
    member_class(
        "loads.cs_ps.tendon_locations.member",
        Repoint,
        WarnedNotCarried,
    ),
    member_class(
        "loads.cs_ps.pre_composite_sections.member",
        SurvivorWins,
        Carried,
    ),
];

impl EditModel {
    /// Visit every node-id slot in the model, tagged with its
    /// registry class name.  This is the canonical enumeration; the
    /// registry test asserts the visited names are exactly
    /// [`NODE_ID_REF_CLASSES`] on a model containing every class.
    pub(crate) fn for_each_node_ref(&mut self, f: &mut dyn FnMut(&'static str, &mut u32)) {
        for m in &mut self.members {
            f("members.node_i/node_j", &mut m.node_i.0);
            f("members.node_i/node_j", &mut m.node_j.0);
        }
        for p in &mut self.plates.plates {
            for n in &mut p.nodes {
                f("plates.nodes", n);
            }
        }
        for s in &mut self.solids.solids {
            for n in &mut s.nodes {
                f("solids.nodes", n);
            }
        }
        for s in &mut self.supports {
            f("supports", &mut s.0.0);
        }
        for l in &mut self.nodal_loads {
            f("nodal_loads", &mut l.0.0);
        }
        let b = &mut self.boundary;
        for s in &mut b.point_springs {
            f("boundary.point_springs.node", &mut s.node);
        }
        for s in &mut b.general_springs {
            f("boundary.general_springs.node", &mut s.node);
        }
        for l in &mut b.elastic_links {
            f("boundary.elastic_links.node_i/node_j", &mut l.node_i);
            f("boundary.elastic_links.node_i/node_j", &mut l.node_j);
        }
        for r in &mut b.rigid_links {
            f("boundary.rigid_links.master/slaves", &mut r.master);
            for n in &mut r.slaves {
                f("boundary.rigid_links.master/slaves", n);
            }
        }
        for a in &mut b.node_axes {
            f("boundary.node_axes.node", &mut a.node);
        }
        for d in &mut b.seismic_devices {
            f("boundary.seismic_devices.node_i/node_j", &mut d.node_i);
            f("boundary.seismic_devices.node_i/node_j", &mut d.node_j);
        }
        for l in &mut b.general_links {
            f("boundary.general_links.node_i/node_j", &mut l.node_i);
            f("boundary.general_links.node_i/node_j", &mut l.node_j);
        }
        for c in &mut b.linear_constraints {
            f(
                "boundary.linear_constraints.slave_node/terms.node",
                &mut c.slave_node,
            );
            for t in &mut c.terms {
                f(
                    "boundary.linear_constraints.slave_node/terms.node",
                    &mut t.node,
                );
            }
        }
        let l = &mut self.loads;
        for t in &mut l.nodal_temps {
            f("loads.nodal_temps.node", &mut t.node);
        }
        for bf in &mut l.body_forces {
            for n in &mut bf.nodes {
                f("loads.body_forces.nodes", n);
            }
        }
        for s in &mut l.settlements {
            f("loads.settlements.node", &mut s.node);
        }
        for m in &mut l.masses {
            f("loads.masses.node", &mut m.node);
        }
        for d in &mut l.dynamic.loads {
            f("loads.dynamic.loads.node", &mut d.node);
        }
        for r in &mut l.dynamic.result_functions {
            // BaseShear / MemberForce / GeneralLinkForce store
            // node 0 as a sentinel; only nodal channels visit.
            if !matches!(
                r.channel,
                ResultChannel::BaseShear
                    | ResultChannel::MemberForce
                    | ResultChannel::GeneralLinkForce
            ) {
                f("loads.dynamic.result_functions.node", &mut r.node);
            }
        }
        for g in &mut l.stage.boundary_groups {
            for n in &mut g.ids {
                f("loads.stage.boundary_groups.ids", n);
            }
        }
        for a in &mut l.stage.cable_install.adjust_loads {
            f("loads.stage.cable_install.adjust_loads.node", &mut a.node);
        }
        for (n, _) in &mut l.storey.node_storey {
            f("loads.storey.node_storey", n);
        }
        for g in &mut l.storey.settlement_groups {
            for n in &mut g.nodes {
                f("loads.storey.settlement_groups.nodes", n);
            }
        }
        for line in &mut l.bridge.girder_lines {
            for n in line {
                f("loads.bridge.girder_lines", n);
            }
        }
        for o in &mut l.bridge.ownership {
            for n in &mut o.nodes {
                f("loads.bridge.ownership.nodes", n);
            }
        }
        for r in &mut l.precamber.rows {
            f("loads.precamber.rows.node", &mut r.node);
        }
        for (n, _) in &mut l.precamber.applied {
            f("loads.precamber.applied", n);
        }
        for ch in &mut l.moving.surface_channels {
            if matches!(
                ch.kind,
                crate::moving::ChannelKind::Displacement | crate::moving::ChannelKind::Reaction
            ) {
                f("loads.moving.surface_channels.node", &mut ch.id);
            }
        }
        for x in &mut l.moving.lane_supports {
            f("loads.moving.lane_supports.node", &mut x.node);
        }
        for x in &mut l.moving.reaction_positions {
            f("loads.moving.reaction_positions.node", &mut x.node);
        }
        for g in &mut l.moving.concurrent_groups {
            if g.kind == 0 {
                f(
                    "loads.moving.concurrent_groups(kind=0).governing_id/entity_ids",
                    &mut g.governing_id,
                );
                for n in &mut g.entity_ids {
                    f(
                        "loads.moving.concurrent_groups(kind=0).governing_id/entity_ids",
                        n,
                    );
                }
            }
        }
        if l.analysis_round.th.out_node != 0 {
            f(
                "loads.analysis_round.th.out_node",
                &mut l.analysis_round.th.out_node,
            );
        }
        if l.analysis_round.harmonic.out_node != 0 {
            f(
                "loads.analysis_round.harmonic.out_node",
                &mut l.analysis_round.harmonic.out_node,
            );
        }
        if l.analysis_round.pushover.control_node != 0 {
            f(
                "loads.analysis_round.pushover.control_node",
                &mut l.analysis_round.pushover.control_node,
            );
        }
        if l.nonlinear.control_node != 0 {
            f(
                "loads.nonlinear.control_node",
                &mut l.nonlinear.control_node,
            );
        }
        for g in &mut l.nonlinear.gaps {
            f("loads.nonlinear.gaps.node_i/node_j", &mut g.node_i);
            f("loads.nonlinear.gaps.node_i/node_j", &mut g.node_j);
        }
        for p in &mut l.building.punching {
            f("loads.building.punching.node", &mut p.node);
        }
        for p in &mut l.bridge_design.bearings {
            f("loads.bridge_design.bearings.node", &mut p.node);
        }
    }

    /// Visit every member-id slot; see [`Self::for_each_node_ref`].
    pub(crate) fn for_each_member_ref(&mut self, f: &mut dyn FnMut(&'static str, &mut u32)) {
        for l in &mut self.member_uniform_loads {
            f("member_uniform_loads", &mut l.0.0);
        }
        for l in &mut self.member_point_loads {
            f("member_point_loads", &mut l.0.0);
        }
        for o in &mut self.boundary.end_offsets {
            f("boundary.end_offsets.member", &mut o.member);
        }
        for a in &mut self.boundary.panel_zone.assignments {
            f("boundary.panel_zone.assignments.member", &mut a.member);
        }
        for o in &mut self.loads.bridge.ownership {
            for m in &mut o.members {
                f("loads.bridge.ownership.members", m);
            }
        }
        for d in &mut self.boundary.soil_springs {
            for m in &mut d.members {
                f("boundary.soil_springs.members", m);
            }
        }
        let l = &mut self.loads;
        for t in &mut l.trapezoids {
            f("loads.trapezoids.member", &mut t.member);
        }
        for t in &mut l.element_temps {
            f("loads.element_temps.member", &mut t.member);
        }
        for t in &mut l.gradients {
            f("loads.gradients.member", &mut t.member);
        }
        for t in &mut l.section_temps {
            f("loads.section_temps.member", &mut t.member);
        }
        for t in &mut l.moment_loads {
            f("loads.moment_loads.member", &mut t.member);
        }
        for g in &mut self.tapered_groups {
            for m in &mut g.members {
                f("tapered_groups.members", m);
            }
        }
        for g in &mut l.stage.structure_groups {
            for m in &mut g.ids {
                f("loads.stage.structure_groups.ids", m);
            }
        }
        for p in &mut l.stage.tendons.profiles {
            for m in &mut p.members {
                f("loads.stage.tendons.profiles.members", m);
            }
        }
        for c in &mut l.stage.cable_install.cables {
            f("loads.stage.cable_install.cables.member", &mut c.member);
        }
        for c in &mut l.cable.elements {
            f("loads.cable.elements.member", &mut c.member);
        }
        for p in &mut l.cable.pretensions {
            f("loads.cable.pretensions.member", &mut p.member);
        }
        for lane in &mut l.moving.lanes {
            for m in &mut lane.members {
                f("loads.moving.lanes.members", m);
            }
        }
        for ch in &mut l.moving.surface_channels {
            if ch.kind == crate::moving::ChannelKind::MemberForce {
                f("loads.moving.surface_channels.member", &mut ch.id);
            }
        }
        for g in &mut l.moving.concurrent_groups {
            if g.kind == 1 {
                f(
                    "loads.moving.concurrent_groups(kind=1).governing_id/entity_ids",
                    &mut g.governing_id,
                );
                for m in &mut g.entity_ids {
                    f(
                        "loads.moving.concurrent_groups(kind=1).governing_id/entity_ids",
                        m,
                    );
                }
            }
        }
        for (m, _) in &mut l.storey.member_storey {
            f("loads.storey.member_storey", m);
        }
        for g in &mut l.storey.temp_groups {
            for m in &mut g.members {
                f("loads.storey.temp_groups.members", m);
            }
        }
        for m in &mut l.psc.members {
            f("loads.psc.members", m);
        }
        for (m, _) in &mut l.psc.design_sections {
            f("loads.psc.design_sections", m);
        }
        for (m, _) in &mut l.psc.shear_extra {
            f("loads.psc.shear_extra", m);
        }
        for p in &mut l.steel.members {
            f("loads.steel.members.member", &mut p.member);
        }
        for p in &mut l.concrete.members {
            f("loads.concrete.members.member", &mut p.member);
        }
        for p in &mut l.steel_intl.members {
            f("loads.steel_intl.members.member", &mut p.member);
        }
        for p in &mut l.timber.members {
            f("loads.timber.members.member", &mut p.member);
        }
        for p in &mut l.connections.connections {
            f("loads.connections.connections.member", &mut p.member);
        }
        for p in &mut l.seismic.members {
            f("loads.seismic.members.member", &mut p.member);
        }
        for p in &mut l.composite.members {
            f("loads.composite.members.member", &mut p.member);
        }
        for p in &mut l.building.src_members {
            f("loads.building.src_members.member", &mut p.member);
        }
        for p in &mut l.bridge_design.fatigue {
            f("loads.bridge_design.fatigue.member", &mut p.member);
        }
        for p in &mut l.bridge_design.stiffeners {
            f("loads.bridge_design.stiffeners.member", &mut p.member);
        }
        for p in &mut l.bridge_design.cracks {
            f("loads.bridge_design.cracks.member", &mut p.member);
        }
        for a in &mut l.nonlinear.assignments {
            f("loads.nonlinear.assignments.member_id", &mut a.member_id);
        }
        for m in &mut l.nonlinear.fibre.member_ids {
            f("loads.nonlinear.fibre.member_ids", m);
        }
        for def in &mut l.nonlinear.plastic_materials {
            for m in &mut def.member_ids {
                f("loads.nonlinear.plastic_materials.member_ids", m);
            }
        }
        for r in &mut l.dynamic.result_functions {
            if r.channel == ResultChannel::MemberForce {
                f("loads.dynamic.result_functions.member", &mut r.member);
            }
        }
        for g in &mut l.initial_forces.geometric {
            f("loads.initial_forces.geometric.member", &mut g.member);
        }
        for e in &mut l.initial_forces.element {
            f("loads.initial_forces.element.member", &mut e.member);
        }
        for c in &mut l.cs_ps.composite_sections {
            f("loads.cs_ps.composite_sections.member", &mut c.member);
        }
        for p in &mut l.cs_ps.prestress_beam_loads {
            f("loads.cs_ps.prestress_beam_loads.member", &mut p.member);
        }
        for t in &mut l.cs_ps.tendon_locations {
            f("loads.cs_ps.tendon_locations.member", &mut t.member);
        }
        for p in &mut l.cs_ps.pre_composite_sections {
            f("loads.cs_ps.pre_composite_sections.member", &mut p.member);
        }
    }

    /// Apply a node-id permutation (renumber / compact) to every
    /// registered slot.  The caller renames the nodes themselves.
    pub(crate) fn remap_node_references(&mut self, map: &HashMap<NodeId, NodeId>) {
        self.for_each_node_ref(&mut |_, slot| {
            if let Some(new) = map.get(&NodeId(*slot)) {
                *slot = new.0;
            }
        });
    }

    /// Apply a member-id permutation to every registered slot.
    pub(crate) fn remap_member_references(&mut self, map: &HashMap<MemberId, MemberId>) {
        self.for_each_member_ref(&mut |_, slot| {
            if let Some(new) = map.get(&MemberId(*slot)) {
                *slot = new.0;
            }
        });
    }

    /// Registry classes that currently name node `id` (connectivity
    /// included).  Used to refuse element merges that would strand
    /// references on the removed shared node.
    pub fn node_reference_classes(&mut self, id: u32) -> BTreeSet<&'static str> {
        let mut out = BTreeSet::new();
        self.for_each_node_ref(&mut |class, slot| {
            if *slot == id {
                out.insert(class);
            }
        });
        out
    }

    /// Drop every reference to the given members (they are being
    /// deleted or collapsed): core loads, tapered groups, and the
    /// boundary/loads container chains.
    pub(crate) fn drop_member_references(&mut self, gone: &HashSet<u32>) {
        if gone.is_empty() {
            return;
        }
        self.member_uniform_loads
            .retain(|(m, _, _)| !gone.contains(&m.0));
        self.member_point_loads
            .retain(|(m, _, _)| !gone.contains(&m.0));
        for g in &mut self.tapered_groups {
            g.members.retain(|m| !gone.contains(m));
        }
        for &m in gone {
            self.boundary.remove_member(m);
            self.loads.remove_member(m);
        }
    }

    /// Drop plate-id references to plates that died (collapse /
    /// deletion): pressures, plate temperatures, surface-spring
    /// definitions, plane loads, building plate/wall design params.
    pub(crate) fn drop_plate_references(&mut self, gone: &[u32]) {
        if gone.is_empty() {
            return;
        }
        self.plates.pressures.retain(|p| !gone.contains(&p.plate));
        self.boundary.remove_plates(gone);
        self.loads.remove_plates(gone);
    }

    /// Node merging, registry-wide: re-point every slot from the
    /// merged-away nodes to their survivors, apply each class's
    /// merge policy, drop members/plates/solids that collapse, and
    /// transfer a duplicate member's non-load references to the
    /// surviving duplicate.  The caller removes the merged-away
    /// nodes themselves.  `remap` values must not be keys (survivors
    /// survive), which `merge_nodes` guarantees.
    pub(crate) fn merge_node_references(&mut self, remap: &HashMap<NodeId, NodeId>) {
        debug_assert!(remap.values().all(|v| !remap.contains_key(v)));
        let r = |n: u32| remap.get(&NodeId(n)).map_or(n, |v| v.0);
        let was_survivor = |n: u32| !remap.contains_key(&NodeId(n));

        // An empty remap is the *Remove Duplicate Elements* path:
        // only the element collapse/duplicate cleanup below runs, not
        // a whole-model normalisation of springs/supports/links.
        if !remap.is_empty() {
            // ── Survivor-wins / sum classes, handled before the generic
            // re-point so the entry's origin (survivor vs merged) is
            // still known.  Each block re-points its own slots; the
            // generic pass below is then the identity on them because
            // survivors are not remap keys.
            {
                // Supports: survivor keeps its own, else inherits.
                let mut supports: Vec<(NodeId, super::SupportSpec)> = Vec::new();
                for (n, s) in self.supports.drain(..) {
                    let t = NodeId(r(n.0));
                    if !supports.iter().any(|(x, _)| *x == t) {
                        supports.push((t, s));
                    } else if was_survivor(n.0) {
                        if let Some(e) = supports.iter_mut().find(|(x, _)| *x == t) {
                            e.1 = s;
                        }
                    }
                }
                self.supports = supports;
                // Nodal loads: sum per (node, case).
                let mut loads: Vec<(NodeId, super::NodalLoadSpec, super::LoadCaseId)> = Vec::new();
                for (n, l, c) in self.nodal_loads.drain(..) {
                    let t = NodeId(r(n.0));
                    if let Some(e) = loads.iter_mut().find(|(x, _, cc)| *x == t && *cc == c) {
                        e.1.fx += l.fx;
                        e.1.fy += l.fy;
                        e.1.fz += l.fz;
                        e.1.mx += l.mx;
                        e.1.my += l.my;
                        e.1.mz += l.mz;
                    } else {
                        loads.push((t, l, c));
                    }
                }
                self.nodal_loads = loads;
            }
            {
                // Point springs in parallel sum; the survivor's kind wins
                // when kinds differ.
                let mut out: Vec<crate::boundary::PointSpring> = Vec::new();
                for mut s in self.boundary.point_springs.drain(..) {
                    let orig = s.node;
                    s.node = r(s.node);
                    if let Some(e) = out.iter_mut().find(|e| e.node == s.node) {
                        for a in 0..6 {
                            e.k[a] += s.k[a];
                        }
                        if was_survivor(orig) {
                            e.kind = s.kind;
                        }
                    } else {
                        out.push(s);
                    }
                }
                self.boundary.point_springs = out;
                // General springs likewise (matrix sum).
                let mut out: Vec<crate::boundary::GeneralSpring> = Vec::new();
                for mut s in self.boundary.general_springs.drain(..) {
                    let orig = s.node;
                    s.node = r(s.node);
                    if let Some(e) = out.iter_mut().find(|e| e.node == s.node) {
                        for a in 0..6 {
                            for b in 0..6 {
                                e.k[a][b] += s.k[a][b];
                            }
                        }
                        if was_survivor(orig) {
                            e.kind = s.kind;
                        }
                    } else {
                        out.push(s);
                    }
                }
                self.boundary.general_springs = out;
                // Node axes: survivor wins.
                dedup_survivor_wins(
                    &mut self.boundary.node_axes,
                    |a| a.node,
                    |a| a.node = r(a.node),
                    &was_survivor,
                );
            }
            {
                let l = &mut self.loads;
                // Nodal masses sum.
                let mut out: Vec<crate::loads::NodalMass> = Vec::new();
                for mut m in l.masses.drain(..) {
                    m.node = r(m.node);
                    if let Some(e) = out.iter_mut().find(|e| e.node == m.node) {
                        for a in 0..6 {
                            e.m[a] += m.m[a];
                        }
                    } else {
                        out.push(m);
                    }
                }
                l.masses = out;
                // Nodal temperatures / settlements: one per (case, node),
                // survivor wins.
                dedup_survivor_wins_keyed(
                    &mut l.nodal_temps,
                    |t| (t.case, t.node),
                    |t| t.node = r(t.node),
                    &was_survivor,
                );
                dedup_survivor_wins_keyed(
                    &mut l.settlements,
                    |s| (s.case, s.node),
                    |s| s.node = r(s.node),
                    &was_survivor,
                );
                dedup_survivor_wins(
                    &mut l.storey.node_storey,
                    |e| e.0,
                    |e| e.0 = r(e.0),
                    &was_survivor,
                );
                dedup_survivor_wins_keyed(
                    &mut l.precamber.rows,
                    |row| (row.line, row.node),
                    |row| row.node = r(row.node),
                    &was_survivor,
                );
                dedup_survivor_wins(
                    &mut l.precamber.applied,
                    |e| e.0,
                    |e| e.0 = r(e.0),
                    &was_survivor,
                );
                dedup_survivor_wins(
                    &mut l.building.punching,
                    |p| p.node,
                    |p| p.node = r(p.node),
                    &was_survivor,
                );
                dedup_survivor_wins(
                    &mut l.bridge_design.bearings,
                    |p| p.node,
                    |p| p.node = r(p.node),
                    &was_survivor,
                );
            }

            // ── Generic re-point of every remaining slot.
            self.remap_node_references(remap);

            // ── Post-merge cleanup of list / link classes.
            {
                let b = &mut self.boundary;
                b.elastic_links.retain(|l| l.node_i != l.node_j);
                b.seismic_devices.retain(|d| d.node_i != d.node_j);
                b.general_links.retain(|l| l.node_i != l.node_j);
                for link in &mut b.rigid_links {
                    link.slaves.retain(|s| *s != link.master);
                    dedup_list(&mut link.slaves);
                }
                b.rigid_links.retain(|l| !l.slaves.is_empty());
                // Linear constraints the merge made self-referential or
                // duplicated are dropped rather than left invalid.
                let mut seen_slaves: BTreeSet<(u32, usize)> = BTreeSet::new();
                b.linear_constraints.retain(|c| {
                    let mut seen_terms: BTreeSet<(u32, usize)> = BTreeSet::new();
                    seen_slaves.insert((c.slave_node, c.slave_dof))
                        && c.terms.iter().all(|t| {
                            (t.node, t.dof) != (c.slave_node, c.slave_dof)
                                && seen_terms.insert((t.node, t.dof))
                        })
                });
            }
            {
                let l = &mut self.loads;
                l.nonlinear.gaps.retain(|g| g.node_i != g.node_j);
                for bf in &mut l.body_forces {
                    dedup_list(&mut bf.nodes);
                }
                // X4a: no empty-list cleanup here — dedup cannot
                // empty a scoped list, and an originally empty list
                // is the global scope, which a merge must keep.
                for g in &mut l.stage.boundary_groups {
                    dedup_list(&mut g.ids);
                }
                for g in &mut l.storey.settlement_groups {
                    dedup_list(&mut g.nodes);
                }
                l.storey.settlement_groups.retain(|g| !g.nodes.is_empty());
                for line in &mut l.bridge.girder_lines {
                    line.dedup();
                }
                for o in &mut l.bridge.ownership {
                    dedup_list(&mut o.nodes);
                }
                for g in &mut l.moving.concurrent_groups {
                    if g.kind == 0 {
                        dedup_list(&mut g.entity_ids);
                    }
                }
            }
        } // !remap.is_empty()

        // ── Elements that collapse or duplicate because of the merge.
        let gone_plates: Vec<u32> = self
            .plates
            .plates
            .iter()
            .filter(|p| {
                let mut v = p.nodes.clone();
                v.sort_unstable();
                v.dedup();
                v.len() != p.nodes.len()
            })
            .map(|p| p.id)
            .collect();
        if !gone_plates.is_empty() {
            self.plates.plates.retain(|p| !gone_plates.contains(&p.id));
            self.drop_plate_references(&gone_plates);
        }
        let gone_solids: Vec<u32> = self
            .solids
            .solids
            .iter()
            .filter(|s| {
                let mut v = s.nodes.clone();
                v.sort_unstable();
                v.dedup();
                v.len() != s.nodes.len()
            })
            .map(|s| s.id)
            .collect();
        if !gone_solids.is_empty() {
            self.solids.solids.retain(|s| !gone_solids.contains(&s.id));
            self.solids
                .pressures
                .retain(|p| !gone_solids.contains(&p.solid));
        }
        // Members: collapsed drop outright; duplicates (same end
        // pair, lowest id survives) drop their load-class references
        // and transfer the rest to the survivor.
        let mut order: Vec<usize> = (0..self.members.len()).collect();
        order.sort_by_key(|&i| self.members[i].id.0);
        let mut seen: HashMap<(u32, u32), MemberId> = HashMap::new();
        let mut collapsed: HashSet<u32> = HashSet::new();
        let mut duplicate_of: HashMap<u32, u32> = HashMap::new();
        for i in order {
            let m = &self.members[i];
            if m.node_i == m.node_j {
                collapsed.insert(m.id.0);
                continue;
            }
            let key = (m.node_i.0.min(m.node_j.0), m.node_i.0.max(m.node_j.0));
            match seen.get(&key) {
                Some(&survivor) => {
                    duplicate_of.insert(m.id.0, survivor.0);
                }
                None => {
                    seen.insert(key, m.id);
                }
            }
        }
        if !collapsed.is_empty() {
            self.drop_member_references(&collapsed);
        }
        if !duplicate_of.is_empty() {
            self.transfer_duplicate_member_references(&duplicate_of);
        }
        let dropped: HashSet<u32> = collapsed
            .iter()
            .copied()
            .chain(duplicate_of.keys().copied())
            .collect();
        if !dropped.is_empty() {
            self.members.retain(|m| !dropped.contains(&m.id.0));
        }
    }

    /// A duplicate member (same end pair as the survivor) is being
    /// removed by a node merge: its load-class references drop (the
    /// long-standing uniform/point rule, extended to every load
    /// class so loads never double on the survivor), while property /
    /// design / group references transfer to the survivor —
    /// survivor's own entry wins where both exist.
    pub(crate) fn transfer_duplicate_member_references(&mut self, dup: &HashMap<u32, u32>) {
        let is_dup = |m: u32| dup.contains_key(&m);
        // Load classes drop.
        self.member_uniform_loads.retain(|(m, _, _)| !is_dup(m.0));
        self.member_point_loads.retain(|(m, _, _)| !is_dup(m.0));
        {
            let l = &mut self.loads;
            l.trapezoids.retain(|t| !is_dup(t.member));
            l.element_temps.retain(|t| !is_dup(t.member));
            l.gradients.retain(|t| !is_dup(t.member));
            l.section_temps.retain(|t| !is_dup(t.member));
            l.moment_loads.retain(|t| !is_dup(t.member));
            l.cable.pretensions.retain(|p| !is_dup(p.member));
            // Connection design rows are per connection, not per
            // member property: a duplicate's rows would double-count
            // the same joint, so they drop like loads.
            l.connections.connections.retain(|p| !is_dup(p.member));
        }
        // Survivor-wins classes: remove a duplicate's entry where the
        // survivor already has one, then re-point the rest.
        macro_rules! survivor_wins {
            ($vec:expr, $get:expr) => {{
                let get = $get;
                let survivors: HashSet<u32> = $vec
                    .iter()
                    .map(|e| get(e))
                    .filter(|m| !is_dup(*m))
                    .collect();
                $vec.retain(|e| {
                    let m = get(e);
                    !is_dup(m) || !survivors.contains(&dup[&m])
                });
            }};
        }
        survivor_wins!(
            self.boundary.end_offsets,
            |o: &crate::boundary::EndOffset| o.member
        );
        survivor_wins!(
            self.boundary.panel_zone.assignments,
            |a: &crate::panel_zone::PanelZoneAssignment| a.member
        );
        survivor_wins!(
            self.loads.stage.cable_install.cables,
            |c: &crate::backward::CableInstallValue| c.member
        );
        survivor_wins!(self.loads.cable.elements, |c: &crate::cable::CableDef| c
            .member);
        survivor_wins!(self.loads.storey.member_storey, |e: &(u32, u32)| e.0);
        survivor_wins!(self.loads.psc.design_sections, |e: &(u32, u32)| e.0);
        survivor_wins!(
            self.loads.steel.members,
            |p: &crate::steel_design::MemberDesignParam| p.member
        );
        survivor_wins!(
            self.loads.concrete.members,
            |p: &crate::concrete_design::MemberDesignParam| p.member
        );
        survivor_wins!(
            self.loads.steel_intl.members,
            |p: &crate::steel_intl_design::IntlMemberParam| p.member
        );
        survivor_wins!(
            self.loads.timber.members,
            |p: &crate::timber_design::TimberMemberParam| p.member
        );
        survivor_wins!(
            self.loads.seismic.members,
            |p: &crate::seismic_design::SeismicMemberParam| p.member
        );
        survivor_wins!(
            self.loads.composite.members,
            |p: &crate::composite_design::CompositeAssign| p.member
        );
        survivor_wins!(
            self.loads.building.src_members,
            |p: &crate::building_design::SrcMemberParam| p.member
        );
        survivor_wins!(
            self.loads.bridge_design.fatigue,
            |p: &crate::bridge_design::FatigueParam| p.member
        );
        survivor_wins!(
            self.loads.bridge_design.stiffeners,
            |p: &crate::bridge_design::StiffenerParam| p.member
        );
        survivor_wins!(
            self.loads.bridge_design.cracks,
            |p: &crate::bridge_design::CrackParam| p.member
        );
        survivor_wins!(
            self.loads.initial_forces.geometric,
            |g: &crate::initial_forces::GeometricInitialForce| g.member
        );
        survivor_wins!(
            self.loads.initial_forces.element,
            |e: &crate::initial_forces::ElementInitialForce| e.member
        );
        survivor_wins!(
            self.loads.cs_ps.composite_sections,
            |c: &crate::cs_ps::CompositeSectionDef| c.member
        );
        survivor_wins!(
            self.loads.cs_ps.pre_composite_sections,
            |p: &crate::cs_ps::PreCompositeSectionDef| p.member
        );
        // CSb tendon locations key on (tendon, member): a merged
        // duplicate pair would be a data-layer error, so the
        // survivor's entry wins per tendon.
        {
            let existing: HashSet<(String, u32)> = self
                .loads
                .cs_ps
                .tendon_locations
                .iter()
                .filter(|t| !is_dup(t.member))
                .map(|t| (t.tendon.clone(), t.member))
                .collect();
            self.loads.cs_ps.tendon_locations.retain(|t| {
                !is_dup(t.member) || !existing.contains(&(t.tendon.clone(), dup[&t.member]))
            });
        }
        // Hinge assignments key on (member, end, axis).
        {
            let existing: HashSet<(u32, u8, u8)> = self
                .loads
                .nonlinear
                .assignments
                .iter()
                .filter(|a| !is_dup(a.member_id))
                .map(|a| (a.member_id, a.end, a.axis))
                .collect();
            self.loads.nonlinear.assignments.retain(|a| {
                !is_dup(a.member_id) || !existing.contains(&(dup[&a.member_id], a.end, a.axis))
            });
        }
        // Re-point everything that remains, then dedup the lists.
        let map: HashMap<MemberId, MemberId> = dup
            .iter()
            .map(|(d, s)| (MemberId(*d), MemberId(*s)))
            .collect();
        self.remap_member_references(&map);
        for d in &mut self.boundary.soil_springs {
            dedup_list(&mut d.members);
        }
        self.boundary.soil_springs.retain(|d| !d.members.is_empty());
        for g in &mut self.tapered_groups {
            dedup_list(&mut g.members);
        }
        let l = &mut self.loads;
        for g in &mut l.stage.structure_groups {
            dedup_list(&mut g.ids);
        }
        for p in &mut l.stage.tendons.profiles {
            dedup_list(&mut p.members);
        }
        for lane in &mut l.moving.lanes {
            dedup_list(&mut lane.members);
        }
        // MVa: merging members can make two member-force channels
        // identical; keep one (channels are a set, duplicates are
        // rejected by validation).
        {
            let mut seen = std::collections::HashSet::new();
            l.moving
                .surface_channels
                .retain(|ch| seen.insert((ch.kind, ch.id, ch.component)));
        }
        for g in &mut l.moving.concurrent_groups {
            if g.kind == 1 {
                dedup_list(&mut g.entity_ids);
            }
        }
        for g in &mut l.storey.temp_groups {
            dedup_list(&mut g.members);
        }
        dedup_list(&mut l.psc.members);
        l.psc.shear_extra.sort_unstable();
        l.psc.shear_extra.dedup();
        dedup_list(&mut l.nonlinear.fibre.member_ids);
        for def in &mut l.nonlinear.plastic_materials {
            dedup_list(&mut def.member_ids);
        }
    }
}

/// De-duplicate keeping first occurrence order.
fn dedup_list(v: &mut Vec<u32>) {
    let mut seen = HashSet::new();
    v.retain(|x| seen.insert(*x));
}

/// One entry per node: re-point `get` slots with `set`, then keep a
/// single entry per node — the survivor's own when present.
fn dedup_survivor_wins<T>(
    vec: &mut Vec<T>,
    get: impl Fn(&T) -> u32,
    set: impl FnMut(&mut T),
    was_survivor: &dyn Fn(u32) -> bool,
) {
    dedup_survivor_wins_keyed(vec, |e| (0u32, get(e)), set, was_survivor)
}

/// Keyed variant: one entry per `(key, node)`; `get` returns the pair
/// with the node last.  `set` re-points the node slot in place.
fn dedup_survivor_wins_keyed<T, K: Eq + std::hash::Hash>(
    vec: &mut Vec<T>,
    get: impl Fn(&T) -> (K, u32),
    mut set: impl FnMut(&mut T),
    was_survivor: &dyn Fn(u32) -> bool,
) {
    // Remember which entries sat on a survivor before re-pointing.
    let mut entries: Vec<(bool, T)> = vec
        .drain(..)
        .map(|mut e| {
            let orig = get(&e).1;
            let surv = was_survivor(orig);
            set(&mut e);
            (surv, e)
        })
        .collect();
    let mut out: Vec<T> = Vec::new();
    let mut out_keys: Vec<(K, u32)> = Vec::new();
    for (surv, e) in entries.drain(..) {
        let key = get(&e);
        match out_keys.iter().position(|k| *k == key) {
            None => {
                out_keys.push(key);
                out.push(e);
            }
            Some(at) if surv => {
                out[at] = e;
            }
            Some(_) => {}
        }
    }
    *vec = out;
}

#[cfg(test)]
mod tests;
