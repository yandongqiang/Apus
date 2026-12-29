//! X3a exhaustive regression tests: a model containing **every**
//! registered id-reference class, renumbered / merged / deleted, with
//! every slot asserted to still name the same entity (or to be gone).
//! If a new data class registers in the table but is missing here —
//! or appears in the visitor but not the table — these tests fail.

use std::collections::{BTreeMap, BTreeSet};

use super::super::ops::NumberingOrder;
use super::super::{
    EditModel, MemberId, MemberPointLoad3D, MemberUniformLoad3D, NodalLoadSpec, NodeId, SupportSpec,
};
use super::{MEMBER_ID_REF_CLASSES, NODE_ID_REF_CLASSES};

/// Node/member ids the full model hangs its references on.
const N: u32 = 2;
const N2: u32 = 5;
const M: u32 = 1;

/// A model with one entry in every registered class.  Nodes are
/// created out of coordinate order so renumbering really permutes.
fn full_model() -> EditModel {
    let mut m = EditModel::new();
    // ids 0..8 at shuffled x so Xyz renumbering is a real permutation.
    for (x, y, z) in [
        (30.0, 0.0, 0.0),
        (10.0, 0.0, 0.0),
        (50.0, 0.0, 3.0),
        (20.0, 4.0, 0.0),
        (60.0, 4.0, 3.0),
        (40.0, 4.0, 0.0),
        (80.0, 0.0, 3.0),
        (70.0, 4.0, 3.0),
    ] {
        m.add_node(x, y, z).unwrap();
    }
    // members 0..4
    for (i, j) in [(0, 1), (1, 2), (2, 4), (3, 5), (5, 7)] {
        m.add_member(NodeId(i), NodeId(j)).unwrap();
    }
    m.supports.push((NodeId(N), SupportSpec::fixed()));
    m.nodal_loads.push((
        NodeId(N),
        NodalLoadSpec::new(1.0, 2.0, 3.0, 0.0, 0.0, 0.0),
        super::super::LoadCaseId(0),
    ));
    m.member_uniform_loads.push((
        MemberId(M),
        MemberUniformLoad3D::new(0.0, 0.0, -100.0),
        super::super::LoadCaseId(0),
    ));
    m.member_point_loads.push((
        MemberId(M),
        MemberPointLoad3D::new(0.5, 0.0, 0.0, -50.0),
        super::super::LoadCaseId(0),
    ));
    m.plates.plates.push(crate::plate::EditPlate {
        id: 7,
        nodes: vec![0, 1, N, 3],
        thickness: 0.2,
        material: None,
        kind: Default::default(),
        edge_releases: [false; 4],
    });
    m.plates.next_id = 8;
    m.plates.pressures.push(crate::plate::PlatePressure {
        plate: 7,
        case: 0,
        p: -1000.0,
        dir: Default::default(),
    });
    m.solids.solids.push(crate::solid::EditSolid {
        id: 9,
        kind: Default::default(),
        nodes: vec![0, 1, N, 3, 4, N2, 6, 7],
        material: None,
        integration: Default::default(),
    });
    m.solids.next_id = 10;
    m.solids.pressures.push(crate::solid::SolidFacePressure {
        solid: 9,
        face: 0,
        case: 0,
        p: 500.0,
    });
    let shape = crate::properties::SectionShape::User(crate::properties::UserShape::default_of(4));
    m.tapered_groups.push(crate::properties::TaperedGroup {
        name: "TG".into(),
        members: vec![M],
        i: shape.clone(),
        j: shape,
        exponent: 1.0,
        symmetric: false,
        sections: Vec::new(),
    });

    let b = &mut m.boundary;
    b.point_springs.push(crate::boundary::PointSpring {
        node: N,
        k: [1.0e6; 6],
        kind: Default::default(),
    });
    b.general_springs.push(crate::boundary::GeneralSpring {
        node: N,
        k: [[0.0; 6]; 6],
        kind: Default::default(),
    });
    b.elastic_links.push(crate::boundary::ElasticLink {
        id: 1,
        node_i: N,
        node_j: N2,
        k: [1.0e6; 6],
        ref_vec: [0.0, 0.0, 1.0],
        kind: Default::default(),
    });
    b.rigid_links.push(crate::boundary::RigidLink {
        master: N,
        slaves: vec![N2],
        dofs: [true; 6],
    });
    b.node_axes.push(crate::boundary::NodeAxes {
        node: N,
        angles_deg: [0.0, 0.0, 30.0],
    });
    b.seismic_devices.push(crate::boundary::SeismicDevice {
        node_i: N,
        node_j: N2,
        ..Default::default()
    });
    b.general_links.push(crate::boundary::GeneralLink {
        id: 1,
        node_i: N,
        node_j: N2,
        property_id: 1,
        ref_vec: [0.0, 0.0, 1.0],
    });
    b.linear_constraints
        .push(crate::boundary::LinearConstraint {
            id: 1,
            slave_node: N2,
            slave_dof: 2,
            terms: vec![crate::boundary::LinearConstraintTerm {
                node: N,
                dof: 2,
                coeff: 1.0,
            }],
            ..Default::default()
        });
    b.end_offsets.push(crate::boundary::EndOffset {
        member: M,
        coord: Default::default(),
        i: [0.1, 0.0, 0.0],
        j: [0.2, 0.0, 0.0],
    });
    b.panel_zone
        .assignments
        .push(crate::panel_zone::PanelZoneAssignment::typical(M));
    b.soil_springs.push(crate::boundary::SoilSpringDef {
        members: vec![M],
        ..Default::default()
    });
    b.surface_springs.push(crate::boundary::SurfaceSpringDef {
        plates: vec![7],
        ..Default::default()
    });

    let l = &mut m.loads;
    l.trapezoids.push(crate::loads::TrapezoidLoad {
        case: 0,
        member: M,
        dir: Default::default(),
        xi1: 0.0,
        xi2: 1.0,
        q1: -10.0,
        q2: -20.0,
        projected: false,
    });
    l.element_temps.push(crate::loads::ElementTemperature {
        case: 0,
        member: M,
        dt: 15.0,
    });
    l.gradients.push(crate::loads::TemperatureGradient {
        case: 0,
        member: M,
        dt_y: 1.0,
        h_y: 0.5,
        dt_z: 2.0,
        h_z: 0.6,
    });
    l.section_temps.push(crate::loads::BeamSectionTemperature {
        case: 0,
        member: M,
        dir: 2,
        h: 0.6,
        t_top: 30.0,
        t_bottom: 10.0,
    });
    l.plate_temps.push(crate::loads::PlateTemperature {
        case: 0,
        plate: 7,
        t_top: 25.0,
        t_bottom: 15.0,
    });
    l.nodal_temps.push(crate::loads::NodalTemperature {
        case: 0,
        node: N,
        dt: 12.0,
    });
    l.body_forces.push(crate::loads::NodalBodyForce {
        case: 0,
        nodes: vec![N, N2],
        accel: [0.0, 0.0, -9.81],
    });
    l.moment_loads.push(crate::loads::BeamMomentLoad {
        case: 0,
        member: M,
        dir: Default::default(),
        kind: crate::loads::BeamMomentKind::Point { xi: 0.5, m: 100.0 },
    });
    l.settlements.push(crate::loads::SpecifiedDisplacement {
        case: 0,
        node: N,
        disp: [None, None, Some(-0.01), None, None, None],
    });
    l.masses.push(crate::loads::NodalMass {
        node: N,
        m: [100.0, 100.0, 100.0, 0.0, 0.0, 0.0],
    });
    l.dynamic
        .loads
        .push(crate::dynamic_loads::DynamicNodalLoad {
            id: 1,
            node: N,
            function: 1,
            factor: 1.0,
            components: [0.0, 0.0, -1000.0, 0.0, 0.0, 0.0],
            enabled: true,
            arrival: 0.0,
            phase_deg: 0.0,
        });
    l.dynamic
        .result_functions
        .push(crate::dynamic_loads::ResultFunction {
            id: 1,
            name: "RF1".into(),
            channel: crate::dynamic_loads::ResultChannel::Disp,
            node: N,
            dir: 2,
            member: 0,
            end: 0,
        });
    // Base-shear sentinel: node field ignored, must not be remapped.
    l.dynamic
        .result_functions
        .push(crate::dynamic_loads::ResultFunction {
            id: 2,
            name: "BS".into(),
            channel: crate::dynamic_loads::ResultChannel::BaseShear,
            node: 999,
            dir: 0,
            member: 0,
            end: 0,
        });
    // TH2a member-force channel: element reference must follow
    // member renumbering (registered class).
    l.dynamic
        .result_functions
        .push(crate::dynamic_loads::ResultFunction {
            id: 3,
            name: "MF".into(),
            channel: crate::dynamic_loads::ResultChannel::MemberForce,
            node: 999,
            dir: 5,
            member: M,
            end: 1,
        });
    // TH2a reaction channel: node reference.
    l.dynamic
        .result_functions
        .push(crate::dynamic_loads::ResultFunction {
            id: 4,
            name: "RX".into(),
            channel: crate::dynamic_loads::ResultChannel::Reaction,
            node: N,
            dir: 0,
            member: 0,
            end: 0,
        });
    // TH2a general-link-force channel: member field holds a
    // general-link id, must not be remapped by member renumbering.
    l.dynamic
        .result_functions
        .push(crate::dynamic_loads::ResultFunction {
            id: 5,
            name: "GLF".into(),
            channel: crate::dynamic_loads::ResultChannel::GeneralLinkForce,
            node: 999,
            dir: 0,
            member: 999,
            end: 0,
        });
    // IF initial forces (geometric on M, element on another
    // member: the two tables are mutually exclusive per member).
    l.initial_forces
        .geometric
        .push(crate::initial_forces::GeometricInitialForce {
            member: M,
            n: -1.0e6,
        });
    l.initial_forces
        .element
        .push(crate::initial_forces::ElementInitialForce {
            member: 2,
            ..Default::default()
        });
    // CSa CS/PS member classes.
    l.cs_ps
        .composite_sections
        .push(crate::cs_ps::CompositeSectionDef {
            name: "CS1".into(),
            member: M,
            ..Default::default()
        });
    // CSb CS/PS member classes (synthetic co-location on M, like
    // the mutually exclusive initial-force tables above).
    l.cs_ps
        .prestress_beam_loads
        .push(crate::cs_ps::PrestressBeamLoad {
            name: "PBL1".into(),
            case: 0,
            member: M,
            force: 1.0e6,
            e_end: 0.1,
            e_mid: 0.4,
            e_end_j: None,
        });
    l.cs_ps
        .tendon_locations
        .push(crate::cs_ps::TendonLocationEntry {
            tendon: "T1".into(),
            member: M,
            location: crate::cs_ps::TendonCompositeLocation::Part1,
        });
    l.cs_ps
        .pre_composite_sections
        .push(crate::cs_ps::PreCompositeSectionDef {
            name: "PC1".into(),
            member: M,
            ..Default::default()
        });
    l.cs_ps.time_loads.push(crate::cs_ps::TimeLoadEntry {
        name: "TL1".into(),
        group: "SG".into(),
        stage: "S2".into(),
        age_offset_days: 7.0,
    });
    l.stage.structure_groups.push(crate::stage::NamedGroup {
        name: "SG".into(),
        ids: vec![M],
    });
    l.stage.boundary_groups.push(crate::stage::NamedGroup {
        name: "BG".into(),
        ids: vec![N],
    });
    l.stage
        .tendons
        .profiles
        .push(crate::prestress_data::TendonProfileDef {
            name: "T1".into(),
            members: vec![M],
            ..Default::default()
        });
    l.stage
        .cable_install
        .cables
        .push(crate::backward::CableInstallValue {
            member: M,
            force: 100.0,
            l0: 10.0,
        });
    l.stage
        .cable_install
        .adjust_loads
        .push(crate::backward::ClosureLoadValue {
            node: N,
            ..Default::default()
        });
    l.cable.elements.push(crate::cable::CableDef {
        member: M,
        ..Default::default()
    });
    l.cable.pretensions.push(crate::cable::PretensionLoad {
        case: 0,
        member: M,
        force: 5000.0,
    });
    l.moving.lanes.push(crate::moving::TrafficLane {
        id: 1,
        name: "L1".into(),
        members: vec![M],
        eccentricity: 0.0,
        width: 3.0,
        direction: Default::default(),
        subdivisions: 10,
    });
    l.moving
        .surface_channels
        .push(crate::moving::SurfaceChannel {
            kind: crate::moving::ChannelKind::Reaction,
            id: N,
            component: 2,
        });
    l.moving
        .surface_channels
        .push(crate::moving::SurfaceChannel {
            kind: crate::moving::ChannelKind::MemberForce,
            id: M,
            component: 4,
        });
    l.moving.lane_supports.push(crate::moving::LaneSupport {
        id: 1,
        name: "Pier".into(),
        lane: 1,
        node: N,
        scope: Default::default(),
        width: 1.0,
        span_ref: 0.0,
        coefficient: 0.5,
        min_factor: 0.75,
        apply: true,
    });
    l.moving
        .reaction_positions
        .push(crate::moving::ReactionPosition {
            id: 1,
            name: "R".into(),
            lane: 1,
            node: N,
            angle_deg: 0.0,
            use_lane_heading: true,
        });
    l.moving
        .concurrent_groups
        .push(crate::x2cheap::ConcurrentGroup {
            kind: 0,
            governing_id: N,
            entity_ids: vec![N, N2],
            ..Default::default()
        });
    l.moving
        .concurrent_groups
        .push(crate::x2cheap::ConcurrentGroup {
            id: 2,
            kind: 1,
            governing_id: M,
            entity_ids: vec![M],
            ..Default::default()
        });
    l.storey.node_storey.push((N, 1));
    l.storey.member_storey.push((M, 1));
    l.storey.temp_groups.push(crate::storey::TempGroup {
        id: 1,
        name: "TG1".into(),
        case: 0,
        members: vec![M],
        dt: 10.0,
        dt_grad: 0.0,
        h: 0.5,
    });
    l.storey
        .settlement_groups
        .push(crate::storey::SettlementGroup {
            id: 1,
            name: "SG1".into(),
            case: 0,
            nodes: vec![N],
            disp: [None, None, Some(-0.005), None, None, None],
        });
    l.bridge.girder_lines.push(vec![0, N, 6]);
    l.bridge
        .ownership
        .push(crate::wizard_foundation::WizardOwnership {
            kind: "rc_slab".into(),
            nodes: vec![N],
            members: vec![M],
            ..Default::default()
        });
    l.precamber.rows.push(crate::precamber::CamberRow {
        node: N,
        ..Default::default()
    });
    l.precamber.applied.push((N, 0.01));
    l.analysis_round.th.out_node = N;
    l.analysis_round.harmonic.out_node = N;
    l.analysis_round.pushover.control_node = N;
    l.nonlinear.control_node = N;
    l.nonlinear.gaps.push(crate::nonlinear::GapDef {
        node_i: N,
        node_j: N2,
        ..Default::default()
    });
    l.nonlinear
        .assignments
        .push(crate::nonlinear::HingeAssignDef {
            member_id: M,
            ..Default::default()
        });
    l.nonlinear.fibre.member_ids.push(M);
    l.nonlinear
        .plastic_materials
        .push(crate::nonlinear::PlasticMaterialDef {
            name: "P1".into(),
            member_ids: vec![M],
            ..Default::default()
        });
    l.psc.members.push(M);
    l.psc.design_sections.push((M, 3));
    l.psc.shear_extra.push((M, true));
    l.steel
        .members
        .push(crate::steel_design::MemberDesignParam {
            member: M,
            ..Default::default()
        });
    l.concrete
        .members
        .push(crate::concrete_design::MemberDesignParam {
            member: M,
            ..Default::default()
        });
    l.steel_intl
        .members
        .push(crate::steel_intl_design::IntlMemberParam {
            member: M,
            ..Default::default()
        });
    l.timber
        .members
        .push(crate::timber_design::TimberMemberParam {
            member: M,
            ..Default::default()
        });
    l.connections
        .connections
        .push(crate::connection_design::ConnParam {
            member: M,
            ..Default::default()
        });
    l.seismic
        .members
        .push(crate::seismic_design::SeismicMemberParam {
            member: M,
            ..Default::default()
        });
    l.composite
        .members
        .push(crate::composite_design::CompositeAssign {
            member: M,
            ..Default::default()
        });
    l.building
        .src_members
        .push(crate::building_design::SrcMemberParam {
            member: M,
            ..Default::default()
        });
    l.building
        .punching
        .push(crate::building_design::PunchingParam {
            node: N,
            ..Default::default()
        });
    l.building
        .plates
        .push(crate::building_design::PlateDesignParam {
            plate: 7,
            ..Default::default()
        });
    l.building.walls.push(crate::building_design::WallParam {
        plate: 7,
        ..Default::default()
    });
    l.bridge_design
        .fatigue
        .push(crate::bridge_design::FatigueParam {
            member: M,
            ..Default::default()
        });
    l.bridge_design
        .stiffeners
        .push(crate::bridge_design::StiffenerParam {
            member: M,
            ..Default::default()
        });
    l.bridge_design
        .cracks
        .push(crate::bridge_design::CrackParam {
            member: M,
            ..Default::default()
        });
    l.bridge_design
        .bearings
        .push(crate::bridge_design::BearingParam {
            node: N,
            ..Default::default()
        });
    m
}

fn node_slots(m: &mut EditModel) -> BTreeMap<&'static str, Vec<u32>> {
    let mut out: BTreeMap<&'static str, Vec<u32>> = BTreeMap::new();
    m.for_each_node_ref(&mut |class, slot| out.entry(class).or_default().push(*slot));
    for v in out.values_mut() {
        v.sort_unstable();
    }
    out
}

fn member_slots(m: &mut EditModel) -> BTreeMap<&'static str, Vec<u32>> {
    let mut out: BTreeMap<&'static str, Vec<u32>> = BTreeMap::new();
    m.for_each_member_ref(&mut |class, slot| out.entry(class).or_default().push(*slot));
    for v in out.values_mut() {
        v.sort_unstable();
    }
    out
}

#[test]
fn registry_table_matches_visitor_on_full_model() {
    let mut m = full_model();
    let node_classes: BTreeSet<&str> = node_slots(&mut m).keys().copied().collect();
    let table: BTreeSet<&str> = NODE_ID_REF_CLASSES.iter().map(|c| c.name).collect();
    assert_eq!(
        node_classes, table,
        "node registry table vs visitor/full model"
    );
    let member_classes: BTreeSet<&str> = member_slots(&mut m).keys().copied().collect();
    let table: BTreeSet<&str> = MEMBER_ID_REF_CLASSES.iter().map(|c| c.name).collect();
    assert_eq!(
        member_classes, table,
        "member registry table vs visitor/full model"
    );
    // No duplicate rows.
    let uniq: BTreeSet<&str> = NODE_ID_REF_CLASSES.iter().map(|c| c.name).collect();
    assert_eq!(uniq.len(), NODE_ID_REF_CLASSES.len());
    let uniq: BTreeSet<&str> = MEMBER_ID_REF_CLASSES.iter().map(|c| c.name).collect();
    assert_eq!(uniq.len(), MEMBER_ID_REF_CLASSES.len());
}

#[test]
fn renumber_nodes_and_members_repoints_every_class() {
    let mut m = full_model();
    let before_nodes = node_slots(&mut m);
    let before_members = member_slots(&mut m);
    let node_map = m.renumber_nodes(NumberingOrder::Xyz, 101);
    let member_map = m.renumber_members(NumberingOrder::Zxy, 201);
    // The permutation is real (not identity).
    assert!(
        node_map.iter().any(|(a, b)| a.0 + 101 != b.0) || node_map[&NodeId(N)] != NodeId(101 + N)
    );
    let after_nodes = node_slots(&mut m);
    for (class, slots) in &before_nodes {
        let mut expected: Vec<u32> = slots.iter().map(|s| node_map[&NodeId(*s)].0).collect();
        expected.sort_unstable();
        assert_eq!(
            after_nodes.get(class),
            Some(&expected),
            "node class {class} did not follow renumbering"
        );
    }
    let after_members = member_slots(&mut m);
    for (class, slots) in &before_members {
        let mut expected: Vec<u32> = slots.iter().map(|s| member_map[&MemberId(*s)].0).collect();
        expected.sort_unstable();
        assert_eq!(
            after_members.get(class),
            Some(&expected),
            "member class {class} did not follow renumbering"
        );
    }
    // Base-shear sentinel untouched.
    assert_eq!(m.loads.dynamic.result_functions[1].node, 999);
    // Compact numbering goes through the same registry.
    let before_nodes = node_slots(&mut m);
    let node_map = m.compact_node_ids(1);
    let after_nodes = node_slots(&mut m);
    for (class, slots) in &before_nodes {
        let mut expected: Vec<u32> = slots.iter().map(|s| node_map[&NodeId(*s)].0).collect();
        expected.sort_unstable();
        assert_eq!(after_nodes.get(class), Some(&expected), "compact {class}");
    }
    let before_members = member_slots(&mut m);
    let member_map = m.compact_member_ids(1);
    let after_members = member_slots(&mut m);
    for (class, slots) in &before_members {
        let mut expected: Vec<u32> = slots.iter().map(|s| member_map[&MemberId(*s)].0).collect();
        expected.sort_unstable();
        assert_eq!(after_members.get(class), Some(&expected), "compact {class}");
    }
}

#[test]
fn merge_nodes_leaves_no_dangling_reference() {
    let mut m = full_model();
    // Move N2 next to N and merge: N (lower id) survives.
    let p = m.node(NodeId(N)).unwrap();
    let (x, y, z) = (p.x, p.y, p.z);
    m.update_node(NodeId(N2), x + 1e-9, y, z).unwrap();
    // A spring + mass + temperature on the merged-away node too, to
    // exercise sum / survivor-wins.
    m.boundary.point_springs.push(crate::boundary::PointSpring {
        node: N2,
        k: [2.0e6; 6],
        kind: Default::default(),
    });
    m.loads.masses.push(crate::loads::NodalMass {
        node: N2,
        m: [50.0, 50.0, 50.0, 0.0, 0.0, 0.0],
    });
    let removed = m.merge_nodes(None, 1e-6).unwrap();
    assert_eq!(removed, vec![NodeId(N2)]);
    // No slot anywhere still names the merged-away node.
    let classes = m.node_reference_classes(N2);
    assert!(
        classes.is_empty(),
        "dangling refs to merged node: {classes:?}"
    );
    // Self-links between N and N2 dropped, not left as N–N.
    assert!(m.boundary.elastic_links.is_empty());
    assert!(m.boundary.seismic_devices.is_empty());
    assert!(m.boundary.general_links.is_empty());
    assert!(m.loads.nonlinear.gaps.is_empty());
    // Rigid link lost its only slave; linear constraint became
    // self-referential and dropped.
    assert!(m.boundary.rigid_links.is_empty());
    assert!(m.boundary.linear_constraints.is_empty());
    // Springs summed, masses summed.
    assert_eq!(m.boundary.point_springs.len(), 1);
    assert_eq!(m.boundary.point_springs[0].node, N);
    assert_eq!(m.boundary.point_springs[0].k[0], 3.0e6);
    assert_eq!(m.loads.masses.len(), 1);
    assert_eq!(m.loads.masses[0].m[0], 150.0);
    // Every remaining slot names an existing node/member.
    let nodes: BTreeSet<u32> = m.nodes().iter().map(|n| n.id.0).collect();
    for (class, slots) in node_slots(&mut m) {
        for s in slots {
            assert!(nodes.contains(&s), "{class} -> missing node {s}");
        }
    }
    let members: BTreeSet<u32> = m.members().iter().map(|x| x.id.0).collect();
    for (class, slots) in member_slots(&mut m) {
        for s in slots {
            assert!(members.contains(&s), "{class} -> missing member {s}");
        }
    }
}

#[test]
fn delete_node_and_member_drop_every_reference() {
    // Member delete: no member slot may still name M.
    let mut m = full_model();
    m.delete_member(MemberId(M)).unwrap();
    for (class, slots) in member_slots(&mut m) {
        assert!(
            !slots.contains(&M),
            "member class {class} still references deleted member"
        );
    }
    // Node cascade delete: no node slot may still name N, and the
    // plate that died with it leaves no plate reference behind.
    let mut m = full_model();
    m.delete_node_cascade(NodeId(N)).unwrap();
    for (class, slots) in node_slots(&mut m) {
        assert!(
            !slots.contains(&N),
            "node class {class} still references deleted node"
        );
    }
    assert!(m.plates.plates.iter().all(|p| p.id != 7));
    assert!(m.loads.plate_temps.is_empty());
    assert!(m.boundary.surface_springs.is_empty());
    assert!(m.loads.building.plates.is_empty());
    assert!(m.loads.building.walls.is_empty());
    // Sentinel settings fell back to 0, not a dangling id.
    assert_eq!(m.loads.analysis_round.th.out_node, 0);
    assert_eq!(m.loads.nonlinear.control_node, 0);
}

#[test]
fn renumber_keeps_solve_result_invariant() {
    // A small frame whose spring / settlement / temperature /
    // trapezoid references all used to break under renumbering.
    let build = || {
        let mut m = EditModel::new();
        let a = m.add_node(6.0, 0.0, 0.0).unwrap();
        let b = m.add_node(0.0, 0.0, 0.0).unwrap();
        let c = m.add_node(6.0, 0.0, 3.0).unwrap();
        let d = m.add_node(0.0, 0.0, 3.0).unwrap();
        m.add_member(b, d).unwrap();
        let beam = m.add_member(d, c).unwrap();
        m.add_member(a, c).unwrap();
        m.set_support(b, SupportSpec::fixed()).unwrap();
        m.set_support(a, SupportSpec::pinned()).unwrap();
        m.set_nodal_load(
            c,
            NodalLoadSpec::new(10_000.0, 0.0, -20_000.0, 0.0, 0.0, 0.0),
        )
        .unwrap();
        m.boundary.point_springs.push(crate::boundary::PointSpring {
            node: c.0,
            k: [0.0, 0.0, 5.0e6, 0.0, 0.0, 0.0],
            kind: Default::default(),
        });
        m.loads.trapezoids.push(crate::loads::TrapezoidLoad {
            case: 0,
            member: beam.0,
            dir: Default::default(),
            xi1: 0.0,
            xi2: 1.0,
            q1: -5_000.0,
            q2: -5_000.0,
            projected: false,
        });
        m.loads
            .element_temps
            .push(crate::loads::ElementTemperature {
                case: 0,
                member: beam.0,
                dt: 20.0,
            });
        m
    };
    let disp_by_coord = |m: &EditModel| -> BTreeMap<(i64, i64, i64), [f64; 6]> {
        let mut p = crate::app_state::Project::empty();
        p.load_model("x3a".into(), m.clone());
        p.solve().unwrap();
        let result = &p.analysis.as_ref().unwrap().cases[0].result;
        m.nodes()
            .iter()
            .zip(result.displacements.chunks_exact(6))
            .map(|(n, d)| {
                let mut a = [0.0; 6];
                a.copy_from_slice(d);
                ((n.x as i64, n.y as i64, n.z as i64), a)
            })
            .collect()
    };
    let m = build();
    let before = disp_by_coord(&m);
    let mut m2 = m.clone();
    m2.renumber_nodes(NumberingOrder::Xyz, 101);
    m2.renumber_members(NumberingOrder::Zxy, 201);
    let after = disp_by_coord(&m2);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    for (k, d) in &before {
        for a in 0..6 {
            assert!(
                (d[a] - after[k][a]).abs() <= 1e-9 * d[a].abs().max(1.0),
                "displacement changed at {k:?} dof {a}: {} vs {}",
                d[a],
                after[k][a]
            );
        }
    }
}

#[test]
fn merge_members_transfers_references_and_refuses_stranding() {
    // Two collinear pieces with a trapezoid + design param + group
    // on the second piece: merging re-parametrises / transfers.
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(3.0, 0.0, 0.0).unwrap();
    let c = m.add_node(6.0, 0.0, 0.0).unwrap();
    let e1 = m.add_member(a, b).unwrap();
    let e2 = m.add_member(b, c).unwrap();
    m.loads.trapezoids.push(crate::loads::TrapezoidLoad {
        case: 0,
        member: e2.0,
        dir: Default::default(),
        xi1: 0.0,
        xi2: 1.0,
        q1: -10.0,
        q2: -10.0,
        projected: false,
    });
    m.loads
        .steel
        .members
        .push(crate::steel_design::MemberDesignParam {
            member: e2.0,
            ..Default::default()
        });
    m.loads
        .stage
        .structure_groups
        .push(crate::stage::NamedGroup {
            name: "SG".into(),
            ids: vec![e2.0],
        });
    let removed = m.merge_members(&[e1, e2]).unwrap();
    assert_eq!(removed, vec![e2]);
    assert_eq!(m.loads.trapezoids.len(), 1);
    assert_eq!(m.loads.trapezoids[0].member, e1.0);
    assert!((m.loads.trapezoids[0].xi1 - 0.5).abs() < 1e-12);
    assert_eq!(m.loads.steel.members[0].member, e1.0);
    assert_eq!(m.loads.stage.structure_groups[0].ids, vec![e1.0]);
    for (class, slots) in member_slots(&mut m) {
        assert!(
            !slots.contains(&e2.0),
            "{class} dangles after merge_members"
        );
    }

    // A spring on the shared node blocks the merge (removing the
    // node would strand it) instead of silently dropping it.
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(3.0, 0.0, 0.0).unwrap();
    let c = m.add_node(6.0, 0.0, 0.0).unwrap();
    let e1 = m.add_member(a, b).unwrap();
    let e2 = m.add_member(b, c).unwrap();
    m.boundary.point_springs.push(crate::boundary::PointSpring {
        node: b.0,
        k: [1.0e6; 6],
        kind: Default::default(),
    });
    assert!(m.merge_members(&[e1, e2]).is_err());
    assert_eq!(m.members().len(), 2);
    assert_eq!(m.boundary.point_springs.len(), 1);
}

#[test]
fn divide_member_expands_references_to_pieces() {
    let mut m = EditModel::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(6.0, 0.0, 0.0).unwrap();
    let e = m.add_member(a, b).unwrap();
    m.loads.trapezoids.push(crate::loads::TrapezoidLoad {
        case: 0,
        member: e.0,
        dir: Default::default(),
        xi1: 0.0,
        xi2: 1.0,
        q1: -10.0,
        q2: -20.0,
        projected: false,
    });
    m.loads
        .element_temps
        .push(crate::loads::ElementTemperature {
            case: 0,
            member: e.0,
            dt: 15.0,
        });
    m.loads
        .stage
        .structure_groups
        .push(crate::stage::NamedGroup {
            name: "SG".into(),
            ids: vec![e.0],
        });
    m.boundary.end_offsets.push(crate::boundary::EndOffset {
        member: e.0,
        coord: Default::default(),
        i: [0.1, 0.0, 0.0],
        j: [0.2, 0.0, 0.0],
    });
    let pieces = m.divide_members(&[e], 3).unwrap();
    assert_eq!(pieces.len(), 3);
    // Trapezoid clipped onto every piece with interpolated q.
    assert_eq!(m.loads.trapezoids.len(), 3);
    let mut covered: Vec<u32> = m.loads.trapezoids.iter().map(|t| t.member).collect();
    covered.sort_unstable();
    let mut piece_ids: Vec<u32> = pieces.iter().map(|p| p.0).collect();
    piece_ids.sort_unstable();
    assert_eq!(covered, piece_ids);
    // Temperature + group cover every piece.
    assert_eq!(m.loads.element_temps.len(), 3);
    assert_eq!(m.loads.stage.structure_groups[0].ids.len(), 3);
    // End offset: i stays on first piece, j moves to last.
    let first = m
        .boundary
        .end_offsets
        .iter()
        .find(|o| o.member == pieces[0].0)
        .unwrap();
    assert_eq!(first.i, [0.1, 0.0, 0.0]);
    assert_eq!(first.j, [0.0; 3]);
    let last = m
        .boundary
        .end_offsets
        .iter()
        .find(|o| o.member == pieces[2].0)
        .unwrap();
    assert_eq!(last.j, [0.2, 0.0, 0.0]);
}

// ── X3b: copy carry-over ────────────────────────────────────────────

use super::super::ops::{CopyMode, CopyOptions, EditSelection, TransformMode, TransformSpec};
use super::CopyPolicy;

/// Copy the whole full model by +100 in x through the M2 path and
/// return (model, node copy of N, node copy of N2, member copy of M,
/// warnings).  Copies are located by coordinates, not by outcome
/// order.
fn copy_full_model(opts: CopyOptions) -> (EditModel, u32, u32, u32, Vec<String>) {
    let mut m = full_model();
    let sel = EditSelection {
        nodes: m.nodes().iter().map(|n| n.id).collect(),
        members: m.members().iter().map(|x| x.id).collect(),
        plates: Vec::new(),
        solids: Vec::new(),
    };
    let src: Vec<(u32, f64, f64, f64)> =
        m.nodes().iter().map(|n| (n.id.0, n.x, n.y, n.z)).collect();
    let out = m
        .transform_selection(
            &sel,
            &TransformSpec::Translate {
                delta: [100.0, 0.0, 0.0],
            },
            TransformMode::Copy { times: 1 },
            opts,
        )
        .unwrap();
    let copy_of = |id: u32| {
        let (_, x, y, z) = src.iter().find(|(i, ..)| *i == id).unwrap();
        m.nodes()
            .iter()
            .find(|n| (n.x - (x + 100.0)).abs() < 1e-9 && n.y == *y && n.z == *z)
            .unwrap()
            .id
            .0
    };
    let (cn, cn2) = (copy_of(N), copy_of(N2));
    let proto = m.members().iter().find(|x| x.id.0 == M).unwrap().clone();
    let (ci, cj) = (copy_of(proto.node_i.0), copy_of(proto.node_j.0));
    let cm = m
        .members()
        .iter()
        .find(|x| x.id.0 != M && x.node_i.0 == ci && x.node_j.0 == cj)
        .unwrap()
        .id
        .0;
    (m, cn, cn2, cm, out.warnings)
}

#[test]
fn copy_carries_every_registered_class_or_warns() {
    let (mut m, cn, cn2, cm, warnings) = copy_full_model(CopyOptions::default());
    // Every Carried / CarriedIfComplete class now also names the
    // copy; every WarnedNotCarried class does not, and warned.
    let node_after = node_slots(&mut m);
    for class in NODE_ID_REF_CLASSES {
        let slots = node_after.get(class.name).cloned().unwrap_or_default();
        match class.copy {
            CopyPolicy::Carried | CopyPolicy::CarriedIfComplete => {
                // Classes hanging on N or N2 in the full model.
                if slots.contains(&N) || slots.contains(&N2) {
                    assert!(
                        slots.contains(&cn) || slots.contains(&cn2),
                        "node class {} did not carry onto the copy: {slots:?}",
                        class.name
                    );
                }
            }
            CopyPolicy::WarnedNotCarried => {
                assert!(
                    !slots.contains(&cn) && !slots.contains(&cn2),
                    "warned class {} must not carry: {slots:?}",
                    class.name
                );
            }
            CopyPolicy::NotApplicable => {}
        }
    }
    let member_after = member_slots(&mut m);
    for class in MEMBER_ID_REF_CLASSES {
        let slots = member_after.get(class.name).cloned().unwrap_or_default();
        match class.copy {
            CopyPolicy::Carried | CopyPolicy::CarriedIfComplete => {
                if slots.contains(&M) {
                    assert!(
                        slots.contains(&cm),
                        "member class {} did not carry onto the copy: {slots:?}",
                        class.name
                    );
                }
            }
            CopyPolicy::WarnedNotCarried => {
                assert!(
                    !slots.contains(&cm),
                    "warned class {} must not carry: {slots:?}",
                    class.name
                );
            }
            CopyPolicy::NotApplicable => {}
        }
    }
    // The warned classes each produced a warning, and
    // nothing else warned on a plain translation (MVa added the
    // influence-surface channel warning; MVb added the lane
    // support and reaction-by-position warnings — the MVb
    // baseline asserted 5 and failed, EXT1/MVb-fix corrected
    // the count to 7; CSb tendon locations add the eighth).
    assert_eq!(warnings.len(), 8, "{warnings:?}");
    // Fresh ids / shared references: dynamic load is a new record
    // sharing the time function; general link shares its property.
    let dyn_loads = &m.loads.dynamic.loads;
    assert_eq!(dyn_loads.len(), 2);
    let copied = dyn_loads.iter().find(|d| d.node == cn).unwrap();
    assert_ne!(copied.id, 1);
    assert_eq!(copied.function, 1);
    let links = &m.boundary.general_links;
    assert_eq!(links.len(), 2);
    let copied = links.iter().find(|l| l.node_i == cn).unwrap();
    assert_ne!(copied.id, 1);
    assert_eq!(copied.property_id, 1);
    assert_eq!(copied.node_j, cn2);
    // Soil definition cloned for the copied pile member.
    assert_eq!(m.boundary.soil_springs.len(), 2);
    assert!(
        m.boundary
            .soil_springs
            .iter()
            .any(|d| d.members == vec![cm])
    );
}

#[test]
fn copy_partial_selection_warns_for_incomplete_links() {
    // Copy only member M (nodes 1–2): the elastic/general/seismic
    // links and the gap span N–N2, so only one end is copied.
    let mut m = full_model();
    let sel = EditSelection {
        nodes: Vec::new(),
        members: vec![MemberId(M)],
        plates: Vec::new(),
        solids: Vec::new(),
    };
    let out = m
        .transform_selection(
            &sel,
            &TransformSpec::Translate {
                delta: [100.0, 0.0, 0.0],
            },
            TransformMode::Copy { times: 1 },
            CopyOptions::default(),
        )
        .unwrap();
    assert_eq!(m.boundary.elastic_links.len(), 1, "link must not carry");
    assert_eq!(m.boundary.general_links.len(), 1);
    assert_eq!(m.boundary.seismic_devices.len(), 1);
    assert_eq!(m.loads.nonlinear.gaps.len(), 1);
    assert_eq!(m.boundary.rigid_links.len(), 1);
    assert_eq!(m.boundary.linear_constraints.len(), 1);
    // …but the dynamic load / mass / settlement on copied node N did.
    assert_eq!(m.loads.dynamic.loads.len(), 2);
    assert_eq!(m.loads.masses.len(), 2);
    assert_eq!(m.loads.settlements.len(), 2);
    // One warning per incomplete class (plus the warned classes).
    assert!(
        out.warnings.len() >= 6,
        "expected per-class warnings: {:?}",
        out.warnings
    );
}

#[test]
fn copy_options_off_carry_nothing_and_warn_nothing() {
    let opts = CopyOptions {
        properties: false,
        boundary: false,
        loads: false,
        ..Default::default()
    };
    let (m, cn, _cn2, cm, warnings) = copy_full_model(opts);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(m.loads.dynamic.loads.len(), 1);
    assert_eq!(m.loads.masses.len(), 1);
    assert_eq!(m.boundary.point_springs.len(), 1);
    assert!(m.loads.steel.members.iter().all(|p| p.member != cm));
    assert!(m.supports().iter().all(|(n, _)| n.0 != cn));
}

#[test]
fn classic_copy_with_attributes_carries_and_warns() {
    let mut m = full_model();
    let created = m
        .translate_members(
            &[MemberId(M)],
            [100.0, 0.0, 0.0],
            CopyMode::CopyWithAttributes { times: 1 },
        )
        .unwrap();
    assert_eq!(created.len(), 1);
    // Dynamic load, mass, settlement, spring, trapezoid, design
    // parameter all followed (none did before X3b except loads).
    assert_eq!(m.loads.dynamic.loads.len(), 2);
    assert_eq!(m.loads.masses.len(), 2);
    assert_eq!(m.loads.settlements.len(), 2);
    assert_eq!(m.boundary.point_springs.len(), 2);
    assert_eq!(m.loads.trapezoids.len(), 2);
    assert_eq!(m.loads.steel.members.len(), 2);
    let warnings = m.take_copy_warnings();
    assert!(!warnings.is_empty(), "incomplete links must warn");
    assert!(m.take_copy_warnings().is_empty(), "warnings drain once");
    // Without attributes nothing carries and nothing warns.
    let mut m = full_model();
    m.translate_members(
        &[MemberId(M)],
        [100.0, 0.0, 0.0],
        CopyMode::Copy { times: 1 },
    )
    .unwrap();
    assert_eq!(m.loads.dynamic.loads.len(), 1);
    assert!(m.take_copy_warnings().is_empty());
}

#[test]
fn mirror_copy_flips_local_load_signs_and_carries() {
    let mut m = full_model();
    let sel = EditSelection {
        nodes: Vec::new(),
        members: vec![MemberId(M)],
        plates: Vec::new(),
        solids: Vec::new(),
    };
    m.transform_selection(
        &sel,
        &TransformSpec::Mirror {
            point: [100.0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        },
        TransformMode::Copy { times: 1 },
        CopyOptions::default(),
    )
    .unwrap();
    // Trapezoid (local z) and gradient dt_z flip under reflection.
    assert_eq!(m.loads.trapezoids.len(), 2);
    let q: Vec<f64> = m.loads.trapezoids.iter().map(|t| t.q1).collect();
    assert!(q.contains(&-10.0) && q.contains(&10.0), "{q:?}");
    let dtz: Vec<f64> = m.loads.gradients.iter().map(|g| g.dt_z).collect();
    assert!(dtz.contains(&2.0) && dtz.contains(&-2.0), "{dtz:?}");
    assert_eq!(m.loads.dynamic.loads.len(), 2);
}
