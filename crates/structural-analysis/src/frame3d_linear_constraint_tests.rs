//! B3b linear-constraint verification: hand-checkable benchmarks
//! (scope check §6) — two-spring closed form, rigid-link
//! equivalence, mixed chains both ways, cycle / duplicate /
//! restrained rejection, prescribed term DOF, modal participation
//! with an arbitrary coefficient, and time-history / harmonic
//! slave output (previously恒 0 for dependent DOFs).

use super::analysis_round::{
    ThExcitation, TimeHistoryOptions, harmonic_response, time_history_direct,
};
use super::dynamics::{MassInput, modal_analysis};
use super::*;

const K: f64 = 1.0e7;

/// `n` nodes, every DOF fixed except ux, point spring `K` in ux at
/// each node.  Node `i` ux is global DOF `6i`.
fn spring_nodes(n: usize) -> FrameModel3D {
    let mut m = FrameModel3D::new();
    for i in 0..n {
        m.add_node(i as f64, 0.0, 0.0).unwrap();
        for dof in [Dof3D::Uy, Dof3D::Uz, Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
            m.fix_dof(i, dof, 0.0).unwrap();
        }
        m.add_point_spring(i, [K, 0.0, 0.0, 0.0, 0.0, 0.0], SpringDirection::Linear)
            .unwrap();
    }
    m
}

fn lc(slave: usize, terms: Vec<(usize, usize, f64)>) -> LinearConstraint3D {
    LinearConstraint3D {
        slave_node: slave,
        slave_dof: 0,
        terms,
    }
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} vs hand calc {b}");
}

#[test]
fn two_spring_arbitrary_coefficient_closed_form() {
    // u_s = 2 u_m, springs k each, force F on the slave:
    // K_red = k + 4k = 5k, generalised force 2F
    // => u_m = 2F/5k = 0.004, u_s = 0.008 (F = 100 kN, k = 1e7).
    let mut m = spring_nodes(2);
    m.add_linear_constraint(lc(1, vec![(0, 0, 2.0)])).unwrap();
    m.add_nodal_load(1, 1.0e5, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let r = m.solve().unwrap();
    close(r.displacements[0], 0.004, 1e-12, "master ux");
    close(r.displacements[6], 0.008, 1e-12, "slave ux = 2 master");
}

#[test]
fn coefficient_one_reproduces_rigid_link() {
    // LC u_s = u_m must match a rigid link coupling ux only.
    let build = |rigid: bool| {
        let mut m = spring_nodes(2);
        if rigid {
            m.add_link(Link3D::Rigid {
                master: 0,
                slave: 1,
                dofs: [true, false, false, false, false, false],
            })
            .unwrap();
        } else {
            m.add_linear_constraint(lc(1, vec![(0, 0, 1.0)])).unwrap();
        }
        m.add_nodal_load(1, 1.0e5, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
        m.solve().unwrap().displacements
    };
    let (a, b) = (build(true), build(false));
    for g in 0..12 {
        close(a[g], b[g], 1e-15, "rigid vs LC displacement");
    }
    close(a[0], 0.005, 1e-12, "shared ux = F/2k");
}

#[test]
fn chain_term_is_rigid_slave() {
    // u1 = u0 (rigid), u2 = 3 u1 (LC): K_red = k + k + 9k = 11k,
    // generalised force 3F => u0 = 3F/11k, u2 = 9F/11k.
    let mut m = spring_nodes(3);
    m.add_link(Link3D::Rigid {
        master: 0,
        slave: 1,
        dofs: [true, false, false, false, false, false],
    })
    .unwrap();
    m.add_linear_constraint(lc(2, vec![(1, 0, 3.0)])).unwrap();
    m.add_nodal_load(2, 1.1e5, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let r = m.solve().unwrap();
    close(r.displacements[0], 0.003, 1e-12, "u0 = 3F/11k");
    close(r.displacements[6], 0.003, 1e-12, "u1 = u0");
    close(r.displacements[12], 0.009, 1e-12, "u2 = 3 u1");
}

#[test]
fn chain_rigid_slave_follows_lc_slave() {
    // u1 = 2 u0 (LC), u2 = u1 (rigid): K_red = k + 4k + 4k = 9k,
    // generalised force 2F (load on node 2) => u0 = 2F/9k.
    let mut m = spring_nodes(3);
    m.add_linear_constraint(lc(1, vec![(0, 0, 2.0)])).unwrap();
    m.add_link(Link3D::Rigid {
        master: 1,
        slave: 2,
        dofs: [true, false, false, false, false, false],
    })
    .unwrap();
    m.add_nodal_load(2, 9.0e4, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let r = m.solve().unwrap();
    close(r.displacements[0], 0.002, 1e-12, "u0 = 2F/9k");
    close(r.displacements[6], 0.004, 1e-12, "u1 = 2 u0");
    close(r.displacements[12], 0.004, 1e-12, "u2 = u1");
}

#[test]
fn cycle_duplicate_and_restrained_slaves_are_rejected() {
    // Cycle u0 = u1, u1 = u0.
    let mut m = spring_nodes(2);
    m.add_linear_constraint(lc(0, vec![(1, 0, 1.0)])).unwrap();
    m.add_linear_constraint(lc(1, vec![(0, 0, 1.0)])).unwrap();
    let e = m.solve().unwrap_err().to_string();
    assert!(e.contains("cycle"), "{e}");

    // Duplicate slave: two LCs on node 1 ux.
    let mut m = spring_nodes(3);
    m.add_linear_constraint(lc(1, vec![(0, 0, 1.0)])).unwrap();
    m.add_linear_constraint(lc(1, vec![(2, 0, 1.0)])).unwrap();
    let e = m.solve().unwrap_err().to_string();
    assert!(e.contains("more than once"), "{e}");

    // Duplicate across kinds: rigid link + LC on the same slave DOF.
    let mut m = spring_nodes(2);
    m.add_link(Link3D::Rigid {
        master: 0,
        slave: 1,
        dofs: [true, false, false, false, false, false],
    })
    .unwrap();
    m.add_linear_constraint(lc(1, vec![(0, 0, 2.0)])).unwrap();
    let e = m.solve().unwrap_err().to_string();
    assert!(e.contains("more than once"), "{e}");

    // Restrained slave DOF.
    let mut m = spring_nodes(2);
    m.fix_dof(1, Dof3D::Ux, 0.0).unwrap();
    m.add_linear_constraint(lc(1, vec![(0, 0, 1.0)])).unwrap();
    let e = m.solve().unwrap_err().to_string();
    assert!(e.contains("restrained"), "{e}");
}

#[test]
fn prescribed_term_dof_drives_slave() {
    // Master ux prescribed 10 mm, u_s = 2 u_m => slave 20 mm even
    // against its own spring (exact elimination, no penalty).
    let mut m = spring_nodes(2);
    m.fix_dof(0, Dof3D::Ux, 0.01).unwrap();
    m.add_linear_constraint(lc(1, vec![(0, 0, 2.0)])).unwrap();
    let r = m.solve().unwrap();
    close(
        r.displacements[6],
        0.02,
        1e-12,
        "slave follows prescribed term",
    );
}

fn modal_model() -> (FrameModel3D, MassInput) {
    let mut m = spring_nodes(2);
    m.add_linear_constraint(lc(1, vec![(0, 0, 2.0)])).unwrap();
    let mass = MassInput {
        density_mass_factor: 1.0,
        member_line_mass: vec![],
        consistent: false,
        directions: [true; 3],
        nodal: vec![
            (0, [1000.0, 1000.0, 1000.0, 0.0, 0.0, 0.0]),
            (1, [1000.0, 1000.0, 1000.0, 0.0, 0.0, 0.0]),
        ],
    };
    (m, mass)
}

#[test]
fn modal_participation_arbitrary_coefficient() {
    // u_s = 2 u_m, springs k, masses m each: K_red = 5k,
    // M_red = 5m, omega = sqrt(k/m) = 100 rad/s.
    // Gamma_TX = phi^T M_r r_free: M_r = 5m, phi_m = 1/sqrt(5m)
    // => Gamma = sqrt(5m), eff = 5m = total_mass (the single mode
    // carries 100 %; the ground-motion load C^T M r = 3m is a
    // different vector, used by time history, not participation).
    let (m, mass) = modal_model();
    let r = modal_analysis(&m, &mass, 1, EigenOptions::default()).unwrap();
    close(r.omega[0], 100.0, 1e-6, "omega = sqrt(k/m)");
    close(
        r.participation[0][0].abs(),
        (5000.0f64).sqrt(),
        1e-6,
        "Gamma_TX = sqrt(5m)",
    );
    close(r.effective_mass[0][0], 5000.0, 1e-3, "eff mass = 5m");
    close(
        r.total_mass[0],
        5000.0,
        1e-3,
        "total = r_free^T M_r r_free = 5m",
    );
    // X4a excitation caliber: Gamma_exc = phi^T C^T M r_full
    // = 3000/sqrt(5000) = sqrt(1800) — the ground-motion load
    // factor RS / modal TH / harmonic must use (table Gamma
    // above stays sqrt(5000) for effective mass).
    close(
        r.excitation_participation[0][0].abs(),
        (1800.0f64).sqrt(),
        1e-6,
        "Gamma_exc = sqrt(1800)",
    );
    // Mode shape slave = 2 x master.
    let s = &r.shapes[0];
    close(s[6], 2.0 * s[0], 1e-9, "shape slave = 2 master");
}

#[test]
fn time_history_slave_output_follows_constraint() {
    // Free vibration from master ux = 10 mm: slave disp / vel /
    // accel are exactly 2x master at every step (dependent DOFs
    // used to report 0).
    let (m, mass) = modal_model();
    let mut initial = vec![0.0; 12];
    initial[0] = 0.01;
    let opts = TimeHistoryOptions {
        dt: 0.001,
        initial_disp: initial,
        ..Default::default()
    };
    let exc = ThExcitation::force(vec![0.0; 12], vec![0.0; 200]);
    let r = time_history_direct(&m, &mass, &exc, &opts).unwrap();
    for (i, u) in r.disp.iter().enumerate() {
        close(u[6], 2.0 * u[0], 1e-12, "TH slave disp");
        close(r.vel[i][6], 2.0 * r.vel[i][0], 1e-9, "TH slave vel");
        close(r.accel[i][6], 2.0 * r.accel[i][0], 1e-6, "TH slave accel");
    }
    // omega = 100: u_m(t) = 0.01 cos(100 t).
    // Newmark period elongation at omega*dt = 0.1 is ~5e-5 here.
    close(r.disp[100][0], 0.01 * (10.0f64).cos(), 1e-4, "TH analytic");
}

#[test]
fn time_history_force_on_slave_and_ground_load() {
    let (m, mass) = modal_model();
    // Constant force F on the slave: static u_m = 2F/5k; the
    // response oscillates about it (force carried via C^T, not
    // dropped with the dependent DOF).
    let mut pattern = vec![0.0; 12];
    pattern[6] = 1.0e5;
    let exc = ThExcitation::force(pattern, vec![1.0; 400]);
    let opts = TimeHistoryOptions {
        dt: 0.001,
        ..Default::default()
    };
    let r = time_history_direct(&m, &mass, &exc, &opts).unwrap();
    let mean: f64 = r.disp.iter().map(|u| u[0]).sum::<f64>() / r.disp.len() as f64;
    close(mean, 0.004, 5e-4, "TH slave-force static centre 2F/5k");
    for u in &r.disp {
        close(u[6], 2.0 * u[0], 1e-12, "TH slave disp (force)");
    }
    // Ground acceleration: slave still follows, base shear real.
    let exc = ThExcitation::ground([1.0, 0.0, 0.0], vec![1.0; 400]);
    let r = time_history_direct(&m, &mass, &exc, &opts).unwrap();
    for u in &r.disp {
        close(u[6], 2.0 * u[0], 1e-12, "TH slave disp (ground)");
    }
    assert!(
        r.base_shear.iter().any(|b| b[0].abs() > 1.0),
        "base shear must be non-zero under ground motion"
    );
}

#[test]
fn harmonic_slave_amplitude_and_phase_sign() {
    // Static (0 Hz) force F on slave: u_m = 2F/5k, u_s = 4F/5k,
    // same phase.  With coeff -2 the slave amplitude is still
    // 2x master but the phase flips by pi (sign preserved through
    // the complex expansion, not magnitude-only).
    let (m, mass) = modal_model();
    let mut pattern = vec![0.0; 12];
    pattern[6] = 1.0e5;
    let exc = ThExcitation::force(pattern.clone(), vec![1.0]);
    let r = harmonic_response(&m, &mass, &exc, &[0.0], 1, 0.05).unwrap();
    close(r.amplitude[0][0], 0.004, 1e-9, "harmonic master amp");
    close(r.amplitude[0][6], 0.008, 1e-9, "harmonic slave amp");
    close(
        (r.phase[0][6] - r.phase[0][0]).abs(),
        0.0,
        1e-9,
        "harmonic same phase",
    );

    let mut m2 = spring_nodes(2);
    m2.add_linear_constraint(lc(1, vec![(0, 0, -2.0)])).unwrap();
    let r = harmonic_response(&m2, &mass, &exc, &[0.0], 1, 0.05).unwrap();
    close(
        r.amplitude[0][6],
        2.0 * r.amplitude[0][0],
        1e-12,
        "neg coeff amp ratio",
    );
    let dphi = (r.phase[0][6] - r.phase[0][0]).abs();
    close(
        dphi,
        std::f64::consts::PI,
        1e-6,
        "neg coeff phase flips by pi",
    );
}

// ── V2b constraint-force recovery benchmarks ────────────────────────

fn solve_with_forces(m: &FrameModel3D) -> (FrameAnalysisResult3D, Vec<ConstraintForce3D>) {
    let solver = FrameSolver3D::from_model(m).unwrap();
    let r = solver.solve().unwrap();
    let forces = solver.constraint_forces(&r.displacements).unwrap();
    (r, forces)
}

#[test]
fn v2b_constraint_force_single_rigid_link() {
    // u1 = u0 (rigid, ux only), springs k, F = 100 kN on the slave:
    // u = F/2k, residual at the slave r1 = k·u − F = −F/2, so the
    // constraint exerts −50 kN on the slave (spring −50, load +100,
    // constraint −50).  Uncoupled DOFs produce no rows.
    let mut m = spring_nodes(2);
    m.add_link(Link3D::Rigid {
        master: 0,
        slave: 1,
        dofs: [true, false, false, false, false, false],
    })
    .unwrap();
    m.add_nodal_load(1, 1.0e5, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let rows = m.constraint_direct_rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].owner, ConstraintOwner::RigidLink(0));
    assert_eq!((rows[0].slave_node, rows[0].slave_dof), (1, 0));
    let (_r, forces) = solve_with_forces(&m);
    assert_eq!(forces.len(), 1);
    close(
        forces[0].force,
        -5.0e4,
        1e-6,
        "rigid constraint force on slave",
    );
}

#[test]
fn v2b_constraint_force_master_reaction_not_double_counted() {
    // Master ux fixed, load F on the slave, u = 0: constraint force
    // on the slave is −F and the merged master reaction is also −F
    // (it already includes the constraint force).  External balance
    // is load + reaction = 0; adding the constraint force again
    // would give −2F.
    let mut m = spring_nodes(2);
    m.fix_dof(0, Dof3D::Ux, 0.0).unwrap();
    m.add_link(Link3D::Rigid {
        master: 0,
        slave: 1,
        dofs: [true, false, false, false, false, false],
    })
    .unwrap();
    m.add_nodal_load(1, 1.0e5, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let (r, forces) = solve_with_forces(&m);
    close(forces[0].force, -1.0e5, 1e-6, "constraint force = -F");
    close(
        r.reactions[0],
        -1.0e5,
        1e-6,
        "master reaction already includes it",
    );
    close(
        1.0e5 + r.reactions[0],
        0.0,
        1e-6,
        "external balance without double count",
    );
}

#[test]
fn v2b_constraint_force_chain_back_substitution() {
    // u1 = u0 (rigid), u2 = 3·u1 (LC), F = 110 kN on node 2,
    // u = (0.003, 0.003, 0.009), k = 1e7.
    // r2 = 9e4 − 11e4 = −2e4 ⇒ μ_LC = −20 kN.
    // r1 = 3e4; μ_rigid = r1 + 3·μ_LC = 3e4 − 6e4 = −30 kN
    // (node 1: spring −30, rigid-on-slave −30, LC master side
    // −3·μ_LC = +60; sum 0).
    let mut m = spring_nodes(3);
    m.add_link(Link3D::Rigid {
        master: 0,
        slave: 1,
        dofs: [true, false, false, false, false, false],
    })
    .unwrap();
    m.add_linear_constraint(lc(2, vec![(1, 0, 3.0)])).unwrap();
    m.add_nodal_load(2, 1.1e5, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let (_r, forces) = solve_with_forces(&m);
    assert_eq!(forces.len(), 2);
    let rigid = forces
        .iter()
        .find(|f| f.owner == ConstraintOwner::RigidLink(0))
        .unwrap();
    let lin = forces
        .iter()
        .find(|f| f.owner == ConstraintOwner::LinearConstraint(0))
        .unwrap();
    close(lin.force, -2.0e4, 1e-6, "LC multiplier");
    close(
        rigid.force,
        -3.0e4,
        1e-6,
        "rigid force after back-substitution",
    );
}

#[test]
fn v2b_constraint_force_linear_coefficient_two() {
    // u_s = 2·u_m, F = 100 kN on the slave, u_m = 0.004,
    // u_s = 0.008: r_s = 8e4 − 1e5 = −2e4 ⇒ μ = −20 kN
    // (master: spring −40, constraint master side −2μ = +40).
    let mut m = spring_nodes(2);
    m.add_linear_constraint(lc(1, vec![(0, 0, 2.0)])).unwrap();
    m.add_nodal_load(1, 1.0e5, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let (_r, forces) = solve_with_forces(&m);
    assert_eq!(forces.len(), 1);
    assert_eq!(forces[0].owner, ConstraintOwner::LinearConstraint(0));
    close(forces[0].force, -2.0e4, 1e-6, "LC multiplier, coeff 2");
}

#[test]
fn v2b_constraint_force_slave_local_axes() {
    // Slave local x along global +Y.  Master fully fixed, rigid
    // link coupling all DOFs, nodal load in the slave node frame
    // Fx = 100 kN (global +Y): u = 0 and the constraint force on
    // the slave is −100 kN in its local x, zero elsewhere — rows
    // are reported in the slave node frame.
    let mut m = FrameModel3D::new();
    m.add_node(0.0, 0.0, 0.0).unwrap();
    m.add_node(1.0, 0.0, 0.0).unwrap();
    for dof in [
        Dof3D::Ux,
        Dof3D::Uy,
        Dof3D::Uz,
        Dof3D::Rx,
        Dof3D::Ry,
        Dof3D::Rz,
    ] {
        m.fix_dof(0, dof, 0.0).unwrap();
    }
    m.set_node_axes(1, [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]])
        .unwrap();
    m.add_link(Link3D::Rigid {
        master: 0,
        slave: 1,
        dofs: [true; 6],
    })
    .unwrap();
    m.add_nodal_load(1, 1.0e5, 0.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let (_r, forces) = solve_with_forces(&m);
    assert_eq!(forces.len(), 6);
    for f in &forces {
        let expect = if f.slave_dof == 0 { -1.0e5 } else { 0.0 };
        close(f.force, expect, 1e-6, "slave-frame constraint force");
    }
}

#[test]
fn v2b_constraint_multipliers_pure_chain() {
    // Synthetic rows: u1 = 2·u0 (row A), u2 = −3·u1 + 0.5·u0
    // (row B).  Residual r1 = 10, r2 = 4 ⇒ μ_B = 4,
    // μ_A = r1 + (−3)·μ_B = 10 − 12 = −2.
    let rows = vec![
        DirectConstraintRow {
            slave_node: 1,
            slave_dof: 0,
            terms: vec![(0, 0, 2.0)],
            owner: ConstraintOwner::LinearConstraint(0),
        },
        DirectConstraintRow {
            slave_node: 2,
            slave_dof: 0,
            terms: vec![(1, 0, -3.0), (0, 0, 0.5)],
            owner: ConstraintOwner::LinearConstraint(1),
        },
    ];
    let mut residual = vec![0.0; 18];
    residual[6] = 10.0;
    residual[12] = 4.0;
    let mu = constraint_multipliers(&rows, &residual).unwrap();
    close(mu[1], 4.0, 1e-12, "downstream multiplier");
    close(mu[0], -2.0, 1e-12, "back-substituted multiplier");
}
