//! CSa group 3: Time Loads age offset — dual-clock semantics,
//! hand-calculated creep/shrinkage with the offset, and the named
//! refusals (same-stage activation, Creep-source mutual exclusion,
//! double coverage, never activated).

use std::sync::Arc;

use structural_analysis::stage::{
    ConstructionStage, LoadPacket, StageBoundary, StageControl, StageSource, StagedModel,
    TimeDependentLaw, TimeLoadGroup,
};
use structural_analysis::{FrameMemberLoad, FrameModel3D, FrameSection3D};

const E: f64 = 3.45e7;
const G: f64 = 1.44e7;
const Q: f64 = -10.0;

/// Dischinger law: φ(t, τ) = Φ(t) − Φ(τ), Φ(t) = φ∞(1 − e^(−t/T));
/// shrinkage ε(t) = ε∞(1 − e^(−t/T)); constant modulus.
#[derive(Debug)]
struct Dischinger {
    phi_inf: f64,
    days: f64,
    sh_inf: f64,
}

impl Dischinger {
    fn big_phi(&self, t: f64) -> f64 {
        self.phi_inf * (1.0 - (-t / self.days).exp())
    }
}

impl TimeDependentLaw for Dischinger {
    fn creep(&self, t: f64, t0: f64) -> f64 {
        self.big_phi(t) - self.big_phi(t0)
    }
    fn shrinkage(&self, t: f64) -> f64 {
        self.sh_inf * (1.0 - (-t / self.days).exp())
    }
    fn modulus_ratio(&self, _t: f64) -> f64 {
        1.0
    }
}

fn sec() -> FrameSection3D {
    FrameSection3D::new(E, G, 1.2, 0.9, 0.35, 0.5).unwrap()
}

/// Simply supported 20 m beam, `nel` members along X (local y = global Z).
fn ss_beam(nel: usize) -> (FrameModel3D, Vec<usize>, Vec<usize>, Vec<StageBoundary>) {
    let mut base = FrameModel3D::new();
    let nodes: Vec<usize> = (0..=nel)
        .map(|i| {
            base.add_node(20.0 * i as f64 / nel as f64, 0.0, 0.0)
                .unwrap()
        })
        .collect();
    let mems: Vec<usize> = nodes
        .windows(2)
        .map(|w| base.add_member(w[0], w[1], sec(), [0.0, 0.0, 1.0]).unwrap())
        .collect();
    let mut bnd: Vec<StageBoundary> = (0..nodes.len())
        .map(|n| StageBoundary::Fix {
            node: n,
            dofs: [false, true, false, true, false, true],
        })
        .collect();
    bnd.push(StageBoundary::Fix {
        node: nodes[0],
        dofs: [true, false, true, false, false, false],
    });
    bnd.push(StageBoundary::Fix {
        node: nodes[nel],
        dofs: [false, false, true, false, false, false],
    });
    (base, nodes, mems, bnd)
}

fn udl(mems: &[usize]) -> LoadPacket {
    LoadPacket {
        name: "DL".into(),
        nodal: vec![],
        member: mems
            .iter()
            .map(|&m| FrameMemberLoad::UniformY {
                member_idx: m,
                q_y: Q,
            })
            .collect(),
        initial: vec![],
    }
}

/// Two-stage beam: CS1 activates at age 10 d under load, duration 90 d
/// (age 10 → 100); CS2 activates the Time Load group (offset 200 d),
/// duration 100 d (age clock 300 → 400, global clock 90 → 190).
fn two_stage(creep: bool, shrinkage: bool, sh_inf: f64) -> (StagedModel, Vec<usize>, Vec<usize>) {
    let (base, nodes, mems, bnd) = ss_beam(20);
    let law = Dischinger {
        phi_inf: 2.0,
        days: 300.0,
        sh_inf,
    };
    let sm = StagedModel {
        laws: vec![Arc::new(law)],
        member_law: vec![Some(0); mems.len()],
        control: StageControl {
            creep,
            shrinkage,
            auto_steps: 40,
        },
        packets: vec![udl(&mems)],
        time_loads: vec![TimeLoadGroup {
            name: "TL-old".into(),
            members: mems.clone(),
            age_offset_days: 200.0,
        }],
        stages: vec![
            ConstructionStage {
                name: "CS1".into(),
                duration: 90.0,
                activate_members: mems.iter().map(|&m| (m, 10.0)).collect(),
                activate_boundaries: (0..bnd.len()).collect(),
                activate_loads: vec![0],
                ..Default::default()
            },
            ConstructionStage {
                name: "CS2".into(),
                duration: 100.0,
                activate_time_loads: vec![0],
                ..Default::default()
            },
        ],
        boundaries: bnd,
        base,
        ..Default::default()
    };
    (sm, nodes, mems)
}

/// Hand calculation: creep deflection of the determinate beam grows by
/// Δφ₁ = Φ(100) − Φ(10) in CS1 and, after the one-off 200 d offset,
/// by Δφ₂ = Φ(400) − Φ(300) in CS2 — the offset is counted once and
/// the stage durations advance the age clock exactly once (dual
/// clock, no double counting; without the offset CS2 would add
/// Φ(200) − Φ(100), with a per-stage re-added offset Φ(600) − Φ(500)).
#[test]
fn csa3_time_load_age_offset_creep_hand_calc() {
    let (sm, nodes, mems) = two_stage(true, false, 0.0);
    let law = Dischinger {
        phi_inf: 2.0,
        days: 300.0,
        sh_inf: 0.0,
    };
    let r = sm.analyze().unwrap();
    let mid = nodes[10] * 6 + 2;
    let d0 = r.steps[0].total.u[mid];
    let exact0 = 5.0 * Q * 20f64.powi(4) / (384.0 * E * 0.35);
    assert!((d0 - exact0).abs() < 1e-9 * exact0.abs());
    let dphi = (law.big_phi(100.0) - law.big_phi(10.0)) + (law.big_phi(400.0) - law.big_phi(300.0));
    let ratio = r.steps.last().unwrap().total.u[mid] / d0;
    assert!(
        (ratio - (1.0 + dphi)).abs() < 2e-3 * (1.0 + dphi),
        "ratio {ratio} vs hand 1+Δφ = {}",
        1.0 + dphi
    );
    // Dual clock at the stage ends: global time 90 / 190 d, member
    // age 100 / 400 d (10 + 90, then +200 once + 100).
    assert_eq!(r.stage_ends[0].time, 90.0);
    assert_eq!(r.stage_ends[1].time, 190.0);
    assert_eq!(r.stage_ends[0].member_ages[mems[0]], Some(100.0));
    assert_eq!(r.stage_ends[1].member_ages[mems[0]], Some(400.0));
    // No creep jump at the CS2 activation instant: the CS2 first step
    // total equals the CS1 end total.
    let cs1_end = r.stage_total(0).unwrap().u[mid];
    let cs2_first = r
        .steps
        .iter()
        .find(|s| s.stage == 1 && s.step == 0)
        .unwrap()
        .total
        .u[mid];
    assert!((cs2_first - cs1_end).abs() < 1e-12);
    // Source mapping: the Time Load creep increment lands in the
    // Creep source, which Summation/design include by default.
    assert!(StageSource::Creep.in_summation_by_default());
    assert!(StageSource::Erection.in_summation_by_default());
    assert!(StageSource::Tendon.in_summation_by_default());
    let creep_u = r.stage_ends[1].by_source[StageSource::Creep as usize].u[mid];
    assert!((creep_u / d0 - dphi).abs() < 2e-3 * dphi, "{creep_u}");
}

/// Hand calculation: free shrinkage shortening is
/// L·[(ε(100) − ε(10)) + (ε(400) − ε(300))] — the offset shifts the
/// shrinkage clock once, with no jump for the skipped 100 → 300 d
/// interval.
#[test]
fn csa3_time_load_age_offset_shrinkage_hand_calc() {
    let (mut sm, nodes, _mems) = two_stage(false, true, 3e-4);
    sm.packets.clear();
    sm.stages[0].activate_loads.clear();
    let law = Dischinger {
        phi_inf: 2.0,
        days: 300.0,
        sh_inf: 3e-4,
    };
    let r = sm.analyze().unwrap();
    let ux = r.steps.last().unwrap().total.u[nodes[20] * 6];
    let expect = -20.0
        * ((law.shrinkage(100.0) - law.shrinkage(10.0))
            + (law.shrinkage(400.0) - law.shrinkage(300.0)));
    assert!((ux - expect).abs() < 1e-9, "{ux} vs hand {expect}");
    // Shrinkage source carries it (Summation includes by default).
    let sh_u = r.stage_ends[1].by_source[StageSource::Shrinkage as usize].u[nodes[20] * 6];
    assert!((sh_u - expect).abs() < 1e-9);
}

/// Negative benchmark: a Time Load group activated in the same stage
/// as its members is refused by name (the offset would not count).
#[test]
fn csa3_time_load_same_stage_activation_refused_by_name() {
    let (mut sm, _nodes, _mems) = two_stage(true, false, 0.0);
    sm.stages[1].activate_time_loads.clear();
    sm.stages[0].activate_time_loads.push(0);
    let err = sm.analyze().unwrap_err().to_string();
    assert!(err.contains("TL-old"), "{err}");
    assert!(err.contains("same stage"), "{err}");
    assert!(err.contains("CS1"), "{err}");
}

/// Negative benchmark: one creep path per member — a Time Load group
/// overlapping a named Creep source is refused by name.
#[test]
fn csa3_time_load_creep_source_mutual_exclusion_refused_by_name() {
    let (mut sm, _nodes, mems) = two_stage(true, false, 0.0);
    sm.creep_sources = vec![None; mems.len()];
    sm.creep_sources[mems[3]] = Some("CreepCoeff-G1".into());
    let err = sm.analyze().unwrap_err().to_string();
    assert!(err.contains("TL-old"), "{err}");
    assert!(err.contains("CreepCoeff-G1"), "{err}");
    assert!(err.contains("one creep path"), "{err}");
}

/// Negative benchmarks: double coverage, never activated, negative
/// offset and activation before the member exists are all refused.
#[test]
fn csa3_time_load_other_refusals() {
    // Double coverage.
    let (mut sm, _n, mems) = two_stage(true, false, 0.0);
    sm.time_loads.push(TimeLoadGroup {
        name: "TL2".into(),
        members: vec![mems[0]],
        age_offset_days: 10.0,
    });
    sm.stages[1].activate_time_loads.push(1);
    let err = sm.analyze().unwrap_err().to_string();
    assert!(err.contains("double-counted"), "{err}");

    // Never activated.
    let (mut sm, _n, _m) = two_stage(true, false, 0.0);
    sm.stages[1].activate_time_loads.clear();
    let err = sm.analyze().unwrap_err().to_string();
    assert!(err.contains("never activated"), "{err}");

    // Negative offset.
    let (mut sm, _n, _m) = two_stage(true, false, 0.0);
    sm.time_loads[0].age_offset_days = -1.0;
    let err = sm.analyze().unwrap_err().to_string();
    assert!(err.contains("age_offset_days"), "{err}");

    // Member not yet active at the group's stage.
    let (mut sm, _n, _m) = two_stage(true, false, 0.0);
    sm.stages[0].activate_members.clear();
    sm.stages[1].activate_members = sm.time_loads[0]
        .members
        .iter()
        .map(|&m| (m, 10.0))
        .collect();
    let err = sm.analyze().unwrap_err().to_string();
    assert!(err.contains("same stage"), "{err}");
}
