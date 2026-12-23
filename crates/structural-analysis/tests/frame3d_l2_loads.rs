//! L2: beam moment loads (concentrated / distributed) and shell
//! thickness temperatures against closed-form results.

use structural_analysis::{
    Dof3D, FrameModel3D, FrameSection3D, ShellElement3D, ShellFormulation, Taper3D, TaperVariation,
};

const E: f64 = 2.0e11;
const G: f64 = 8.0e10;
const A: f64 = 1.0e-2;
const IZ: f64 = 1.0e-5;
const IY: f64 = 2.0e-5;
const J: f64 = 3.0e-6;
const L: f64 = 5.0;

fn sec() -> FrameSection3D {
    FrameSection3D::new(E, G, A, IY, IZ, J).unwrap()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0) || (a - b).abs() < 1e-12
}

fn cantilever() -> FrameModel3D {
    let mut m = FrameModel3D::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(L, 0.0, 0.0).unwrap();
    m.add_member(a, b, sec(), [0.0, 1.0, 0.0]).unwrap();
    m.fix_node(a).unwrap();
    m
}

/// Concentrated moment Mz at the tip of a cantilever: constant internal
/// moment, θz = ML/EIz, v = ML²/(2EIz), no shear.
#[test]
fn point_moment_tip_cantilever() {
    let m_z = 40_000.0;
    let mut m = cantilever();
    m.add_point_moment(0, 1.0, 0.0, 0.0, m_z).unwrap();
    let r = m.solve().unwrap();
    assert!(close(
        r.displacement(1, Dof3D::Rz).unwrap(),
        m_z * L / (E * IZ),
        1e-12
    ));
    assert!(close(
        r.displacement(1, Dof3D::Uy).unwrap(),
        m_z * L * L / (2.0 * E * IZ),
        1e-12
    ));
    assert!(r.reaction(0, Dof3D::Uy).unwrap().abs() < 1e-6);
    assert!(close(r.reaction(0, Dof3D::Rz).unwrap(), -m_z, 1e-12));
}

/// Concentrated moment My at the tip: θy = ML/EIy, w = −ML²/(2EIy)
/// (θy = −dw/dx).
#[test]
fn point_moment_y_tip_cantilever() {
    let m_y = 30_000.0;
    let mut m = cantilever();
    m.add_point_moment(0, 1.0, 0.0, m_y, 0.0).unwrap();
    let r = m.solve().unwrap();
    assert!(close(
        r.displacement(1, Dof3D::Ry).unwrap(),
        m_y * L / (E * IY),
        1e-12
    ));
    assert!(close(
        r.displacement(1, Dof3D::Uz).unwrap(),
        -m_y * L * L / (2.0 * E * IY),
        1e-12
    ));
    assert!(close(r.reaction(0, Dof3D::Ry).unwrap(), -m_y, 1e-12));
}

/// Concentrated torsional moment at midspan, both ends fixed:
/// reactions Mx/2 each, twist at the load point Mx·L/(4GJ).
#[test]
fn point_torsion_midspan_fixed_fixed() {
    let m_x = 10_000.0;
    let mut m = cantilever();
    m.fix_node(1).unwrap();
    m.add_point_moment(0, 0.5, m_x, 0.0, 0.0).unwrap();
    let r = m.solve().unwrap();
    assert!(close(r.reaction(0, Dof3D::Rx).unwrap(), -m_x / 2.0, 1e-12));
    assert!(close(r.reaction(1, Dof3D::Rx).unwrap(), -m_x / 2.0, 1e-12));
}

/// Uniform distributed moment mz on a cantilever: equivalent to a tip
/// force mz (plus the fixed-end share), v = mz·L³/(3EIz),
/// θz = mz·L²/(2EIz); reactions: no force, moment −mz·L.
#[test]
fn distributed_moment_cantilever() {
    let mz = 2_000.0; // N·m/m
    let mut m = cantilever();
    m.add_moment_trapezoid(0, 2, 0.0, 1.0, mz, mz).unwrap();
    let r = m.solve().unwrap();
    assert!(close(
        r.displacement(1, Dof3D::Uy).unwrap(),
        mz * L.powi(3) / (3.0 * E * IZ),
        1e-12
    ));
    assert!(close(
        r.displacement(1, Dof3D::Rz).unwrap(),
        mz * L * L / (2.0 * E * IZ),
        1e-12
    ));
    assert!(r.reaction(0, Dof3D::Uy).unwrap().abs() < 1e-6);
    assert!(close(r.reaction(0, Dof3D::Rz).unwrap(), -mz * L, 1e-12));
}

/// Uniform distributed moment on a simply supported beam is balanced
/// by the reaction couple (R = ±mz): internal moment is zero
/// everywhere, so there is no deflection.
#[test]
fn distributed_moment_simply_supported_no_bending() {
    let mz = 2_000.0;
    let mut m = FrameModel3D::new();
    let a = m.add_node(0.0, 0.0, 0.0).unwrap();
    let b = m.add_node(L, 0.0, 0.0).unwrap();
    m.add_member(a, b, sec(), [0.0, 1.0, 0.0]).unwrap();
    m.pin_node(a).unwrap();
    m.fix_dof(a, Dof3D::Rx, 0.0).unwrap();
    m.fix_dof(b, Dof3D::Uy, 0.0).unwrap();
    m.fix_dof(b, Dof3D::Uz, 0.0).unwrap();
    m.add_moment_trapezoid(0, 2, 0.0, 1.0, mz, mz).unwrap();
    let r = m.solve().unwrap();
    assert!(close(r.reaction(a, Dof3D::Uy).unwrap(), mz, 1e-12));
    assert!(close(r.reaction(b, Dof3D::Uy).unwrap(), -mz, 1e-12));
    assert!(r.displacements.iter().all(|u| u.abs() < 1e-14));
    let f = r.member_end_forces(0).unwrap();
    assert!(f[5].abs() < 1e-6 && f[11].abs() < 1e-6, "{f:?}");
}

/// Partial-span trapezoidal distributed moment about y on a cantilever,
/// checked against the equivalent point-moment superposition limit:
/// a narrow segment [0.49, 0.51] with intensity m ≈ point moment
/// M = m·0.02·L at midspan (tolerance covers the finite width).
#[test]
fn distributed_moment_partial_span_near_point() {
    let m_int = 500_000.0; // N·m/m over 0.02·L = 0.1 m → M = 50 kN·m
    let mut a = cantilever();
    a.add_moment_trapezoid(0, 1, 0.49, 0.51, m_int, m_int)
        .unwrap();
    let ra = a.solve().unwrap();
    let mut b = cantilever();
    b.add_point_moment(0, 0.5, 0.0, m_int * 0.02 * L, 0.0)
        .unwrap();
    let rb = b.solve().unwrap();
    for dof in [Dof3D::Uz, Dof3D::Ry] {
        let (x, y) = (
            ra.displacement(1, dof).unwrap(),
            rb.displacement(1, dof).unwrap(),
        );
        assert!(close(x, y, 2e-3), "{dof:?} {x} vs {y}");
    }
    assert!(close(
        ra.reaction(0, Dof3D::Ry).unwrap(),
        -m_int * 0.02 * L,
        1e-12
    ));
}

/// Tapered path (prismatic taper) reproduces the prismatic result for
/// point + distributed moments.
#[test]
fn moment_loads_tapered_prismatic_equivalence() {
    let build = |tapered: bool| {
        let mut m = cantilever();
        if tapered {
            m.set_member_taper(
                0,
                Some(Taper3D {
                    section_j: sec(),
                    var_y: TaperVariation::Linear,
                    var_z: TaperVariation::Linear,
                }),
            )
            .unwrap();
        }
        m.add_point_moment(0, 0.4, 3_000.0, -20_000.0, 25_000.0)
            .unwrap();
        m.add_moment_trapezoid(0, 2, 0.1, 0.9, 1_000.0, -500.0)
            .unwrap();
        m.add_moment_trapezoid(0, 0, 0.0, 1.0, 800.0, 800.0)
            .unwrap();
        m.solve().unwrap()
    };
    let (ra, rb) = (build(false), build(true));
    for (x, y) in ra.displacements.iter().zip(&rb.displacements) {
        assert!(close(*x, *y, 1e-9), "{x} vs {y}");
    }
    for dof in Dof3D::ALL {
        assert!(close(
            ra.reaction(0, dof).unwrap(),
            rb.reaction(0, dof).unwrap(),
            1e-9
        ));
    }
}

fn plate(form: ShellFormulation, tri: bool) -> FrameModel3D {
    let mut m = FrameModel3D::new();
    let n: Vec<usize> = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
        .iter()
        .map(|&(x, y)| m.add_node(x, y, 0.0).unwrap())
        .collect();
    let (t, e, nu) = (0.1, 3.0e10, 0.2);
    if tri {
        for tri_nodes in [[n[0], n[1], n[2]], [n[0], n[2], n[3]]] {
            let s = ShellElement3D::tri(tri_nodes, t, e, nu, 0.0, form).unwrap();
            m.add_shell(s).unwrap();
        }
    } else {
        let s = ShellElement3D::quad([n[0], n[1], n[2], n[3]], t, e, nu, 0.0, form).unwrap();
        m.add_shell(s).unwrap();
    }
    m
}

/// Fully restrained plate, uniform ΔT + through-thickness gradient:
/// N = −Et·αΔT/(1−ν), M = −Et²·αΔT_through/(12(1−ν)), no motion,
/// self-equilibrating reactions.  Thin/Thick, quad/tri.
#[test]
fn shell_temperature_fully_restrained() {
    let (t, e, nu) = (0.1, 3.0e10, 0.2);
    let alpha = 1.0e-5;
    let (dt_mean, dt_through) = (20.0, 10.0);
    let strain = alpha * dt_mean;
    let curv = alpha * dt_through / t;
    let want_n = -e * t * strain / (1.0 - nu);
    let want_m = -e * t * t * alpha * dt_through / (12.0 * (1.0 - nu));
    for form in [ShellFormulation::Thin, ShellFormulation::Thick] {
        for tri in [false, true] {
            let mut m = plate(form, tri);
            for n in 0..4 {
                m.fix_node(n).unwrap();
            }
            for s in 0..m.n_shells() {
                m.add_shell_temperature(s, strain, curv).unwrap();
            }
            let r = m.solve().unwrap();
            assert!(r.displacements.iter().all(|u| u.abs() < 1e-15));
            for sr in &r.shell_results {
                let c = sr.at_centroid.resultants;
                assert!(close(c.nx, want_n, 1e-9), "{form:?} tri={tri} nx {}", c.nx);
                assert!(close(c.ny, want_n, 1e-9), "ny {}", c.ny);
                assert!(c.nxy.abs() < 1e-6 * want_n.abs());
                assert!(close(c.mx, want_m, 1e-9), "{form:?} tri={tri} mx {}", c.mx);
                assert!(close(c.my, want_m, 1e-9), "my {}", c.my);
                assert!(c.mxy.abs() < 1e-6 * want_m.abs());
            }
            // Self-equilibrating: reaction force/moment sums vanish.
            for dof in [Dof3D::Ux, Dof3D::Uy, Dof3D::Uz] {
                let sum: f64 = (0..4).map(|n| r.reaction(n, dof).unwrap()).sum();
                assert!(sum.abs() < 1e-6 * want_n.abs(), "{dof:?} sum {sum}");
            }
        }
    }
}

/// Free plate under uniform ΔT expands stress-free: u = αΔT·x,
/// v = αΔT·y, resultants ≈ 0.
#[test]
fn shell_temperature_free_expansion() {
    let alpha = 1.0e-5;
    let strain = alpha * 30.0;
    for form in [ShellFormulation::Thin, ShellFormulation::Thick] {
        let mut m = plate(form, false);
        // Minimal rigid-body restraint.
        m.fix_dof(0, Dof3D::Ux, 0.0).unwrap();
        m.fix_dof(0, Dof3D::Uy, 0.0).unwrap();
        m.fix_dof(0, Dof3D::Uz, 0.0).unwrap();
        m.fix_dof(1, Dof3D::Uy, 0.0).unwrap();
        m.fix_dof(1, Dof3D::Uz, 0.0).unwrap();
        m.fix_dof(3, Dof3D::Uz, 0.0).unwrap();
        // Rotations restrained (membrane-only test; drilling DOFs
        // would otherwise be near-singular).
        for n in 0..4 {
            for dof in [Dof3D::Rx, Dof3D::Ry, Dof3D::Rz] {
                m.fix_dof(n, dof, 0.0).unwrap();
            }
        }
        m.add_shell_temperature(0, strain, 0.0).unwrap();
        let r = m.solve().unwrap();
        assert!(close(r.displacement(2, Dof3D::Ux).unwrap(), strain, 1e-9));
        assert!(close(r.displacement(2, Dof3D::Uy).unwrap(), strain, 1e-9));
        let c = r.shell_results[0].at_centroid.resultants;
        let scale = 3.0e10 * 0.1 * strain;
        assert!(
            c.nx.abs() < 1e-6 * scale && c.ny.abs() < 1e-6 * scale,
            "{form:?} {c:?}"
        );
    }
}
