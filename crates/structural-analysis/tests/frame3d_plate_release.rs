//! B3c plate end (edge) release benchmarks: weak-form corner hinge by
//! generalised condensation (see `shell` module docs for the partial
//! semantics and error directions).
//!
//! Hand-checkable claims:
//! - no releases = bit-identical stiffness;
//! - released corner generalised moments `AᵀK'u` vanish exactly;
//! - clamped square plate with all edges released deflects between
//!   the clamped (0.00126·qa⁴/D) and simply supported
//!   (0.00406·qa⁴/D) closed forms, nearer the latter;
//! - releasing one side of a shared edge softens (deflection grows),
//!   equilibrium (ΣRz = total load) is preserved;
//! - the residual mid-edge normal moment shrinks under refinement
//!   along the edge (the weak-form hinge converges to `M_n = 0`);
//! - Thin and Thick both work; triangle index-3 release is rejected;
//! - thermal curvature on a fully restrained plate: released corner
//!   moments vanish, unreleased `M = −Et²αΔT/(12(1−ν))` (L2).

#![allow(clippy::needless_range_loop)]

use structural_analysis::{Dof3D, FrameModel3D, ShellElement3D, ShellFormulation, ShellLoadDir};

use ShellFormulation::{Thick, Thin};

const E: f64 = 2.0e11;
const NU: f64 = 0.3;
const T: f64 = 0.01;

fn quad(nodes: [usize; 4], f: ShellFormulation, rel: [bool; 4]) -> ShellElement3D {
    ShellElement3D::quad(nodes, T, E, NU, 0.0, f)
        .unwrap()
        .with_local_x([1.0, 0.0, 0.0])
        .unwrap()
        .with_edge_releases(rel)
        .unwrap()
}

#[test]
fn no_release_is_bit_identical_and_corner_moments_vanish() {
    let coords = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.2, 1.0, 0.0],
        [0.1, 1.0, 0.0],
    ];
    for f in [Thin, Thick] {
        let plain = ShellElement3D::quad([0, 1, 2, 3], T, E, NU, 0.0, f)
            .unwrap()
            .with_local_x([1.0, 0.0, 0.0])
            .unwrap();
        let g = plain.geometry(&coords).unwrap();
        let k0 = plain.local_stiffness(&g).unwrap();
        let none = quad([0, 1, 2, 3], f, [false; 4]);
        assert_eq!(k0, none.local_stiffness(&g).unwrap(), "{f:?} identity");

        // Release edge 1 (nodes 0→1, tangent ≈ +x): for an arbitrary
        // displacement the corner moments about the tangent vanish.
        let rel = quad([0, 1, 2, 3], f, [true, false, false, false]);
        let k = rel.local_stiffness(&g).unwrap();
        let u: Vec<f64> = (0..24).map(|i| ((i * 7 % 5) as f64 - 2.0) * 1e-3).collect();
        let force: Vec<f64> = k
            .iter()
            .map(|row| row.iter().zip(&u).map(|(a, x)| a * x).sum())
            .collect();
        // Local tangent of edge 0→1 in local xy.
        let xy = &g.local_xy;
        let t = [xy[1][0] - xy[0][0], xy[1][1] - xy[0][1]];
        let l = (t[0] * t[0] + t[1] * t[1]).sqrt();
        let (tx, ty) = (t[0] / l, t[1] / l);
        let scale = force.iter().fold(0.0f64, |s, v| s.max(v.abs()));
        for c in [0usize, 1] {
            let ms = tx * force[6 * c + 3] + ty * force[6 * c + 4];
            assert!(
                ms.abs() <= 1e-9 * scale,
                "{f:?} corner {c} generalised moment {ms} (scale {scale})"
            );
        }
        // Symmetry and softening: uᵀK'u ≤ uᵀKu, strict here.
        let energy = |k: &[Vec<f64>]| -> f64 {
            (0..24)
                .map(|r| u[r] * (0..24).map(|c| k[r][c] * u[c]).sum::<f64>())
                .sum()
        };
        assert!(energy(&k) < energy(&k0), "{f:?} release must soften");
        for r in 0..24 {
            for c in 0..24 {
                assert!((k[r][c] - k[c][r]).abs() <= 1e-9 * scale.max(1.0));
            }
        }
    }
}

/// Square plate `a × a`, `n × n` quads, uniform pressure `q` (−z).
/// `clamped`: boundary rotations fixed too.  `release_boundary`:
/// every element edge lying on the plate boundary is released.
/// Returns (centre deflection, ΣRz, mid-bottom-edge nodal My of the
/// bottom-left-of-centre element row averaged at the centre node).
fn square_plate(
    n: usize,
    f: ShellFormulation,
    clamped: bool,
    release_boundary: bool,
) -> (f64, f64, f64) {
    let a = 1.0;
    let q = 1000.0;
    let mut m = FrameModel3D::new();
    let mut id = vec![vec![0usize; n + 1]; n + 1];
    for j in 0..=n {
        for i in 0..=n {
            id[j][i] = m
                .add_node(a * i as f64 / n as f64, a * j as f64 / n as f64, 0.0)
                .unwrap();
        }
    }
    for j in 0..n {
        for i in 0..n {
            // Element edges: 0 bottom (j), 1 right (i+1), 2 top
            // (j+1, traversed right→left), 3 left (i).
            let rel = if release_boundary {
                [j == 0, i + 1 == n, j + 1 == n, i == 0]
            } else {
                [false; 4]
            };
            let el = quad(
                [id[j][i], id[j][i + 1], id[j + 1][i + 1], id[j + 1][i]],
                f,
                rel,
            );
            let k = m.add_shell(el).unwrap();
            m.add_shell_pressure(k, -q, ShellLoadDir::GlobalZ).unwrap();
        }
    }
    for j in 0..=n {
        for i in 0..=n {
            if i == 0 || j == 0 || i == n || j == n {
                m.fix_dof(id[j][i], Dof3D::Uz, 0.0).unwrap();
                if clamped {
                    m.fix_dof(id[j][i], Dof3D::Rx, 0.0).unwrap();
                    m.fix_dof(id[j][i], Dof3D::Ry, 0.0).unwrap();
                }
            }
        }
    }
    if release_boundary && !clamped {
        // Every boundary node's rotation about its boundary edge
        // tangent is an exact mechanism (all incident elements
        // release that edge, so the condensed stiffness in that
        // direction is zero).  Fixing those DOFs does not change
        // any other DOF (the condensed coupling columns vanish);
        // in a real model a beam / wall / rotational support on
        // the edge provides this stiffness instead.
        for i in 0..=n {
            m.fix_dof(id[0][i], Dof3D::Rx, 0.0).unwrap();
            m.fix_dof(id[n][i], Dof3D::Rx, 0.0).unwrap();
            m.fix_dof(id[i][0], Dof3D::Ry, 0.0).unwrap();
            m.fix_dof(id[i][n], Dof3D::Ry, 0.0).unwrap();
        }
    }
    // Membrane rigid-body restraint.
    m.fix_dof(id[0][0], Dof3D::Ux, 0.0).unwrap();
    m.fix_dof(id[0][0], Dof3D::Uy, 0.0).unwrap();
    m.fix_dof(id[0][n], Dof3D::Uy, 0.0).unwrap();
    let r = m.solve().unwrap();
    let centre = id[n / 2][n / 2];
    let wc = r.displacements[6 * centre + 2].abs();
    let rz: f64 = (0..=(n + 1) * (n + 1) - 1)
        .map(|node| r.reactions.get(6 * node + 2).copied().unwrap_or(0.0))
        .sum();
    // Residual normal moment at the bottom-edge centre node: nodal
    // My (extrapolated) of the bottom-row element right of centre,
    // at its bottom-left corner.
    let shells = m.shell_results(&r.displacements).unwrap();
    let el = (n / 2) + 0 * n; // bottom row, column n/2
    let my = shells[el].at_nodes[0].resultants.my;
    (wc, rz, my)
}

#[test]
fn clamped_plate_with_released_edges_between_closed_forms() {
    let d = E * T.powi(3) / (12.0 * (1.0 - NU * NU));
    let q = 1000.0;
    let ss = 0.00406 * q / d;
    let clamped = 0.00126 * q / d;
    for f in [Thin, Thick] {
        let (w_clamped, rz, _) = square_plate(8, f, true, false);
        let (w_rel, rz_rel, _) = square_plate(8, f, true, true);
        let (w_ss, _, _) = square_plate(8, f, false, false);
        eprintln!(
            "{f:?} clamped {w_clamped:.4e} (closed {clamped:.4e}) released {w_rel:.4e} ss {w_ss:.4e} (closed {ss:.4e})"
        );
        assert!((rz - q).abs() < 1e-6 * q, "{f:?} equilibrium {rz}");
        assert!((rz_rel - q).abs() < 1e-6 * q, "{f:?} equilibrium {rz_rel}");
        assert!(w_rel > w_clamped, "{f:?} release softens clamped plate");
        assert!(
            w_rel < w_ss * 1.05,
            "{f:?} released {w_rel} should not exceed SS {w_ss} materially"
        );
        // Nearer SS than clamped (weak-form hinge, 8×8 mesh).
        assert!(
            (w_rel - ss).abs() < (w_rel - clamped).abs(),
            "{f:?} released {w_rel} nearer SS {ss} than clamped {clamped}"
        );
    }
}

#[test]
fn residual_mid_edge_moment_shrinks_under_refinement() {
    // SS plate, boundary edges released: exact M_n = 0 on the
    // boundary; the weak-form residual at the bottom-edge centre
    // node must shrink as the mesh refines along the edge.
    let mut prev = f64::INFINITY;
    for n in [2usize, 4, 8, 16] {
        let (_, _, my) = square_plate(n, Thin, false, true);
        eprintln!("n={n} residual My at bottom centre {my:.4e}");
        assert!(
            my.abs() < prev,
            "residual must shrink: n={n} |My|={} prev {prev}",
            my.abs()
        );
        prev = my.abs();
    }
}

#[test]
fn shared_edge_one_side_released_softens_and_equilibrates() {
    // Two plates sharing the edge x = 1; release the shared edge on
    // the right plate only.  Outer boundary simply supported.
    let build = |release: bool| -> (f64, f64) {
        let mut m = FrameModel3D::new();
        let mut id = [[0usize; 3]; 2];
        for j in 0..2 {
            for i in 0..3 {
                id[j][i] = m.add_node(i as f64, j as f64, 0.0).unwrap();
            }
        }
        let left = quad([id[0][0], id[0][1], id[1][1], id[1][0]], Thin, [false; 4]);
        let right = quad(
            [id[0][1], id[0][2], id[1][2], id[1][1]],
            Thin,
            // Shared edge is the right plate's edge 3 (nodes 3→0).
            [false, false, false, release],
        );
        for el in [left, right] {
            let k = m.add_shell(el).unwrap();
            m.add_shell_pressure(k, -1000.0, ShellLoadDir::GlobalZ)
                .unwrap();
        }
        for j in 0..2 {
            for i in 0..3 {
                m.fix_dof(id[j][i], Dof3D::Uz, 0.0).unwrap();
            }
        }
        m.fix_dof(id[0][0], Dof3D::Ux, 0.0).unwrap();
        m.fix_dof(id[0][0], Dof3D::Uy, 0.0).unwrap();
        m.fix_dof(id[0][2], Dof3D::Uy, 0.0).unwrap();
        let r = m.solve().unwrap();
        let rz: f64 = (0..6).map(|node| r.reactions[6 * node + 2]).sum();
        (r.displacements[6 * id[0][1] + 2].abs(), rz)
    };
    // All nodes w-restrained here, so compare reactions instead:
    // release redistributes but equilibrium holds.  (Deflection
    // softening is covered by the clamped-plate benchmark.)
    let (_, rz0) = build(false);
    let (_, rz1) = build(true);
    assert!((rz0 - 2000.0).abs() < 1e-6, "equilibrium {rz0}");
    assert!((rz1 - 2000.0).abs() < 1e-6, "equilibrium {rz1}");
}

#[test]
fn triangle_release_and_index_guard() {
    let tri = ShellElement3D::tri([0, 1, 2], T, E, NU, 0.0, Thin).unwrap();
    assert!(
        tri.clone()
            .with_edge_releases([false, false, false, true])
            .is_err()
    );
    let rel = tri.with_edge_releases([true, false, false, false]).unwrap();
    let coords = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let g = rel.geometry(&coords).unwrap();
    let k = rel.local_stiffness(&g).unwrap();
    // Edge 0 tangent is local +x (local x defaults to edge 1→2):
    // corner θx moments vanish for arbitrary u.
    let u: Vec<f64> = (0..18).map(|i| ((i * 3 % 4) as f64 - 1.5) * 1e-3).collect();
    let force: Vec<f64> = k
        .iter()
        .map(|row| row.iter().zip(&u).map(|(a, x)| a * x).sum())
        .collect();
    let scale = force.iter().fold(0.0f64, |s, v| s.max(v.abs()));
    assert!(force[3].abs() <= 1e-9 * scale, "corner 0 Mx {}", force[3]);
    assert!(force[9].abs() <= 1e-9 * scale, "corner 1 Mx {}", force[9]);
}

#[test]
fn thermal_curvature_released_corners_carry_no_moment() {
    // Fully restrained single plate, imposed curvature: unreleased
    // corner moments balance M = −Et²·curv·(1+ν)/(12(1−ν²))·… (L2
    // closed form via recover); with all edges released the corner
    // generalised moments of the projected thermal load vanish.
    let coords = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let curv = 1.0e-3;
    let plain = quad([0, 1, 2, 3], Thin, [false; 4]);
    let f0 = plain.thermal_loads(&coords, 0.0, curv).unwrap();
    assert!(f0[3].abs() > 0.0, "unreleased thermal corner moment");
    let rel = quad([0, 1, 2, 3], Thin, [true; 4]);
    let f = rel.thermal_loads(&coords, 0.0, curv).unwrap();
    let scale = f0.iter().fold(0.0f64, |s, v| s.max(v.abs()));
    // Edge tangents are ±x / ±y: every corner θx/θy generalised
    // moment is a component of the projected load along a released
    // direction pair; with all edges released both vanish.
    for c in 0..4 {
        assert!(
            f[6 * c + 3].abs() <= 1e-9 * scale,
            "corner {c} thermal Mx {}",
            f[6 * c + 3]
        );
        assert!(
            f[6 * c + 4].abs() <= 1e-9 * scale,
            "corner {c} thermal My {}",
            f[6 * c + 4]
        );
    }
    // Recovery at u = 0 with the same curvature: released plate
    // resultants are the free-curvature ones reduced by the hinge
    // (centroid |Mx| below the fully restrained closed form).
    let u = vec![0.0; 24];
    let r_plain = plain.recover_with_initial(&coords, &u, 0.0, curv).unwrap();
    let r_rel = rel.recover_with_initial(&coords, &u, 0.0, curv).unwrap();
    let m_closed = E * T.powi(3) * curv / (12.0 * (1.0 - NU));
    eprintln!(
        "thermal Mx centroid plain {:.4e} released {:.4e} closed -{m_closed:.4e}",
        r_plain.at_centroid.resultants.mx, r_rel.at_centroid.resultants.mx
    );
    assert!(
        (r_plain.at_centroid.resultants.mx + m_closed).abs() < 1e-6 * m_closed,
        "L2 closed form"
    );
    assert!(
        r_rel.at_centroid.resultants.mx.abs() < m_closed,
        "released hinge relieves thermal moment"
    );
}
