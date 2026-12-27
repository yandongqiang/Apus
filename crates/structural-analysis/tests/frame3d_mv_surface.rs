//! MVa: adjoint influence surfaces vs the direct method.
//!
//! The g-vector of every channel class (displacement / reaction /
//! member end force / plate centroid resultant) is pinned against
//! per-load-point unit-load solves on a deck that combines the
//! transpose traps of the scope check: member end releases (pin +
//! semi-rigid spring), rigid end offsets (eccentricity), a rigid-link
//! slave load point, a node with local axes, and a plate edge
//! release.  A sign benchmark locks the plate convention (Mx > 0 =
//! top-face tension, so a downward load on a z-up deck gives a
//! negative sagging Mx ordinate), and a mesh-refinement check shows
//! the load-point peak ordinate converging instead of silently
//! shrinking on a coarse mesh.

use structural_analysis::moving::{SurfaceComponent, surface_component_value};
use structural_analysis::{
    Dof3D, EndFixity, EndReleases3D, FrameModel3D, FrameSection3D, FrameSolver3D, Link3D,
    ShellElement3D, ShellFormulation,
};

const E: f64 = 3.45e10;
const G: f64 = 1.44e10;

fn deck(nx: usize, ny: usize, traps: bool) -> (FrameModel3D, usize) {
    // Deck 8 m (x) × 4 m (y), z = 0, quad shells + edge beams.
    let mut m = FrameModel3D::new();
    let mut id = vec![vec![0usize; ny + 1]; nx + 1];
    for i in 0..=nx {
        for j in 0..=ny {
            id[i][j] = m
                .add_node(8.0 * i as f64 / nx as f64, 4.0 * j as f64 / ny as f64, 0.0)
                .unwrap();
        }
    }
    for i in 0..nx {
        for j in 0..ny {
            let mut s = ShellElement3D::quad(
                [id[i][j], id[i + 1][j], id[i + 1][j + 1], id[i][j + 1]],
                0.25,
                E,
                0.2,
                0.0,
                ShellFormulation::Thick,
            )
            .unwrap();
            if traps && i == 0 && j == 0 {
                s = s.with_edge_releases([true, false, false, false]).unwrap();
            }
            m.add_shell(s).unwrap();
        }
    }
    let sec = FrameSection3D::new(E, G, 0.6, 0.08, 0.02, 0.01).unwrap();
    let mut beams = Vec::new();
    for &j in &[0usize, ny] {
        for i in 0..nx {
            let b = m
                .add_member(id[i][j], id[i + 1][j], sec, [0.0, 0.0, 1.0])
                .unwrap();
            beams.push(b);
        }
    }
    if traps {
        // Pin release on one beam, semi-rigid spring on another,
        // rigid end offsets (eccentricity) on a third.
        let mut rel = EndReleases3D::none();
        rel.start_ry = EndFixity::Pin;
        m.set_member_releases(beams[1], rel).unwrap();
        let mut rel2 = EndReleases3D::none();
        rel2.end_ry = EndFixity::Spring(2.0e8);
        rel2.start_rx = EndFixity::Spring(5.0e7);
        m.set_member_releases(beams[2], rel2).unwrap();
        m.set_member_offsets(beams[3], [[0.0, 0.0, 0.3], [0.0, 0.0, 0.3]])
            .unwrap();
    }
    // Supports on the x = 0 / x = 8 edges.
    for j in 0..=ny {
        m.fix_dof(id[0][j], Dof3D::Uz, 0.0).unwrap();
        m.fix_dof(id[nx][j], Dof3D::Uz, 0.0).unwrap();
    }
    m.fix_dof(id[0][0], Dof3D::Ux, 0.0).unwrap();
    m.fix_dof(id[0][ny], Dof3D::Ux, 0.0).unwrap();
    m.fix_dof(id[0][0], Dof3D::Uy, 0.0).unwrap();
    m.fix_dof(id[nx][0], Dof3D::Uy, 0.0).unwrap();
    if traps {
        // Node local axes (30° about z) at a support corner.
        let (c, s) = ((30f64).to_radians().cos(), (30f64).to_radians().sin());
        m.set_node_axes(id[0][0], [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]])
            .unwrap();
    }
    // Rigid-link slave above the deck centre.
    let centre = id[nx / 2][ny / 2];
    let slave = m.add_node(4.0, 2.0, 1.0).unwrap();
    m.add_link(Link3D::Rigid {
        master: centre,
        slave,
        dofs: [true; 6],
    })
    .unwrap();
    (m, slave)
}

#[test]
fn adjoint_matches_direct_with_releases_offsets_and_rigid_link() {
    let (m, slave) = deck(4, 2, true);
    let solver = FrameSolver3D::from_model(&m).unwrap();
    let centre_shell = 3; // i=1..2, j=0..1 area near midspan
    let comps = vec![
        SurfaceComponent::Displacement { node: 7, dof: 2 },
        SurfaceComponent::Displacement {
            node: slave,
            dof: 2,
        },
        SurfaceComponent::Reaction { node: 0, dof: 2 },
        SurfaceComponent::Reaction { node: 0, dof: 0 },
        SurfaceComponent::MemberForce {
            member: 1,
            index: 4,
        },
        SurfaceComponent::MemberForce {
            member: 1,
            index: 10,
        },
        SurfaceComponent::MemberForce {
            member: 2,
            index: 4,
        },
        SurfaceComponent::MemberForce {
            member: 3,
            index: 4,
        },
        SurfaceComponent::MemberForce {
            member: 3,
            index: 1,
        },
        SurfaceComponent::PlateCentroid {
            shell: centre_shell,
            component: 3,
        },
        SurfaceComponent::PlateCentroid {
            shell: centre_shell,
            component: 4,
        },
        SurfaceComponent::PlateCentroid {
            shell: centre_shell,
            component: 5,
        },
        SurfaceComponent::PlateCentroid {
            shell: centre_shell,
            component: 6,
        },
        SurfaceComponent::PlateCentroid {
            shell: 0,
            component: 3,
        },
        SurfaceComponent::PlateCentroid {
            shell: centre_shell,
            component: 0,
        },
    ];
    let load_nodes: Vec<usize> = (0..m.n_nodes()).collect();
    let surf = solver
        .influence_surface(&comps, &load_nodes, [0.0, 0.0, -1.0])
        .unwrap();
    for (ci, &comp) in comps.iter().enumerate() {
        let scale = surf.ordinates[ci]
            .iter()
            .fold(0.0f64, |a, v| a.max(v.abs()))
            .max(1e-30);
        for (p, &node) in load_nodes.iter().enumerate() {
            let direct = solver
                .solve_nodal_loads(&[(node, [0.0, 0.0, -1.0, 0.0, 0.0, 0.0])])
                .unwrap();
            let want = surface_component_value(&direct, comp).unwrap();
            let got = surf.ordinates[ci][p];
            assert!(
                (got - want).abs() <= 1e-7 * scale,
                "comp {comp:?} load node {node}: adjoint {got:.6e} direct {want:.6e} (scale {scale:.3e})"
            );
        }
    }
    // Released end moment is exactly zero in both methods.
    assert!(surf.ordinates[4].iter().all(|v| v.abs() < 1e-12));
}

#[test]
fn plate_sign_and_reaction_equilibrium() {
    let (m, _slave) = deck(4, 2, false);
    let solver = FrameSolver3D::from_model(&m).unwrap();
    // Centre shell Mx/My ordinate under a downward centre load:
    // sagging => bottom-face tension => negative (Mx > 0 is
    // top-face tension in the shell convention).
    let centre_node = 7; // (x=4, y=2) in the 5×3 grid, id order i-major
    let comps = vec![
        SurfaceComponent::PlateCentroid {
            shell: 3,
            component: 3,
        },
        SurfaceComponent::PlateCentroid {
            shell: 3,
            component: 4,
        },
        SurfaceComponent::Displacement {
            node: centre_node,
            dof: 2,
        },
    ];
    let surf = solver
        .influence_surface(&comps, &[centre_node], [0.0, 0.0, -1.0])
        .unwrap();
    assert!(
        surf.ordinates[0][0] < 0.0,
        "Mx ordinate {}",
        surf.ordinates[0][0]
    );
    assert!(
        surf.ordinates[1][0] < 0.0,
        "My ordinate {}",
        surf.ordinates[1][0]
    );
    assert!(
        surf.ordinates[2][0] < 0.0,
        "uz ordinate {}",
        surf.ordinates[2][0]
    );
    // Reaction ordinates over all supports sum to the unit load.
    let supports = [0usize, 1, 2, 12, 13, 14];
    let rcomps: Vec<SurfaceComponent> = supports
        .iter()
        .map(|&node| SurfaceComponent::Reaction { node, dof: 2 })
        .collect();
    let surf = solver
        .influence_surface(&rcomps, &[centre_node], [0.0, 0.0, -1.0])
        .unwrap();
    let sum: f64 = surf.ordinates.iter().map(|r| r[0]).sum();
    assert!((sum - 1.0).abs() < 1e-9, "reaction ordinate sum {sum}");
}

#[test]
fn peak_ordinate_mesh_convergence_is_reported() {
    // Centre displacement ordinate (unit load at the centre node) on
    // successively refined decks: the coarse mesh under-reads the
    // peak (pitfall 4); refinement moves it monotonically towards
    // the fine value.  Numbers are printed for the feature map.
    let mut vals = Vec::new();
    for (nx, ny) in [(2usize, 2usize), (4, 2), (8, 4), (16, 8)] {
        let (m, _slave) = deck(nx, ny, false);
        let solver = FrameSolver3D::from_model(&m).unwrap();
        let centre = (nx / 2) * (ny + 1) + ny / 2;
        let surf = solver
            .influence_surface(
                &[SurfaceComponent::Displacement {
                    node: centre,
                    dof: 2,
                }],
                &[centre],
                [0.0, 0.0, -1.0],
            )
            .unwrap();
        vals.push(surf.ordinates[0][0].abs());
    }
    eprintln!("centre uz ordinate by mesh: {vals:?}");
    assert!(vals[3] > vals[0], "fine mesh peak above coarse: {vals:?}");
    let rel_step = (vals[3] - vals[2]).abs() / vals[3];
    assert!(rel_step < 0.05, "last refinement step {rel_step:.3}");
}

#[test]
fn nodal_resolve_equilibrium_and_plate_recovery() {
    let (m, _slave) = deck(4, 2, true);
    let solver = FrameSolver3D::from_model(&m).unwrap();
    // Two downward loads; reactions balance, plate results present.
    let r = solver
        .solve_nodal_loads(&[
            (7, [0.0, 0.0, -1000.0, 0.0, 0.0, 0.0]),
            (8, [0.0, 0.0, -500.0, 0.0, 0.0, 0.0]),
        ])
        .unwrap();
    let rz: f64 = (0..m.n_nodes()).map(|n| r.reactions[n * 6 + 2]).sum();
    assert!((rz - 1500.0).abs() < 1e-6, "ΣRz {rz}");
    assert_eq!(r.shell_results.len(), m.n_shells());
    assert!(r.shell_results[3].at_centroid.resultants.mx.abs() > 0.0);
    let a = r.applied_resultant.unwrap();
    assert!((a[2] + 1500.0).abs() < 1e-9, "applied Fz {}", a[2]);
}
