//! B2a: solver surface for the generic one-way iteration — per
//! spring / link stiffness replacement and the elastic-link
//! deformation recovery helper (single source of truth for the link
//! kinematics, checked against the assembled stiffness).

use structural_analysis::{FrameModel3D, FrameSection3D, Link3D, SpringDirection};

fn two_nodes(pj: (f64, f64, f64)) -> FrameModel3D {
    let mut m = FrameModel3D::new();
    m.add_node(0.0, 0.0, 0.0).unwrap();
    m.add_node(pj.0, pj.1, pj.2).unwrap();
    m
}

#[test]
fn set_spring_and_link_stiffness_validate() {
    let mut m = two_nodes((1.0, 0.0, 0.0));
    m.add_point_spring(0, [1.0; 6], SpringDirection::CompressionOnly)
        .unwrap();
    let mut k = [[0.0; 6]; 6];
    k[2][2] = 5.0;
    m.set_spring_stiffness(0, k).unwrap();
    assert_eq!(m.springs()[0].k[2][2], 5.0);
    assert_eq!(m.springs()[0].k[0][0], 0.0);
    assert_eq!(m.springs()[0].only, SpringDirection::CompressionOnly);
    // Asymmetric / negative diagonal / unknown index rejected.
    let mut bad = k;
    bad[0][1] = 1.0;
    assert!(m.set_spring_stiffness(0, bad).is_err());
    let mut neg = k;
    neg[1][1] = -1.0;
    assert!(m.set_spring_stiffness(0, neg).is_err());
    assert!(m.set_spring_stiffness(3, k).is_err());
    // Links: elastic ok, rigid rejected.
    m.add_link(Link3D::Elastic {
        node_i: 0,
        node_j: 1,
        k: [1.0; 6],
        ref_vec: [0.0, 0.0, 1.0],
        only: SpringDirection::TensionOnly,
    })
    .unwrap();
    m.add_node(2.0, 0.0, 0.0).unwrap();
    m.add_link(Link3D::Rigid {
        master: 1,
        slave: 2,
        dofs: [true; 6],
    })
    .unwrap();
    m.set_link_stiffness(0, [2.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        .unwrap();
    match m.links()[0] {
        Link3D::Elastic { k, only, .. } => {
            assert_eq!(k, [2.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            assert_eq!(only, SpringDirection::TensionOnly);
        }
        _ => panic!(),
    }
    assert!(m.set_link_stiffness(1, [1.0; 6]).is_err(), "rigid");
    assert!(m.set_link_stiffness(0, [-1.0; 6]).is_err());
    assert!(m.set_link_stiffness(9, [1.0; 6]).is_err());
    assert!(m.elastic_link_deformation(1, &[0.0; 18]).is_err());
    assert!(m.elastic_link_deformation(0, &[0.0; 6]).is_err(), "short");
}

#[test]
fn link_deformation_kinematics() {
    // Link along +X, length 2, ref = +Y: z = x × ref = +Z, y = z × x
    // = +Y (solver link-axes convention).
    let m = {
        let mut m = two_nodes((2.0, 0.0, 0.0));
        m.add_link(Link3D::Elastic {
            node_i: 0,
            node_j: 1,
            k: [1.0; 6],
            ref_vec: [0.0, 1.0, 0.0],
            only: SpringDirection::Linear,
        })
        .unwrap();
        m
    };
    // Pure elongation.
    let mut u = [0.0; 12];
    u[6] = 0.003;
    let d = m.elastic_link_deformation(0, &u).unwrap();
    assert!((d[0] - 0.003).abs() < 1e-15 && d[1].abs() < 1e-15);
    // Rigid-body rotation θz about node i: u_j = θ × (2,0,0) = (0, 2θ, 0).
    let th = 1e-3;
    let mut u = [0.0; 12];
    u[5] = th;
    u[11] = th;
    u[7] = 2.0 * th;
    let d = m.elastic_link_deformation(0, &u).unwrap();
    assert!(d.iter().all(|v| v.abs() < 1e-15), "rigid body: {d:?}");
    // Rotation of node i alone: midpoint from i moves θ × (1,0,0) =
    // (0, θ, 0) → δy = −θ (arm), θz rel = −θ.
    let mut u = [0.0; 12];
    u[5] = th;
    let d = m.elastic_link_deformation(0, &u).unwrap();
    assert!(
        (d[1] + th).abs() < 1e-15 && (d[5] + th).abs() < 1e-15,
        "{d:?}"
    );
    // Shear of node j in +Y: δy = +u.
    let mut u = [0.0; 12];
    u[7] = 0.002;
    let d = m.elastic_link_deformation(0, &u).unwrap();
    assert!((d[1] - 0.002).abs() < 1e-15);
}

#[test]
fn link_deformation_matches_assembled_force() {
    // Inclined link with arbitrary ref vector: the force k·δ must
    // equal the assembled stiffness action on node j (energy
    // consistency of the helper with `assemble_boundary`).
    let k = [3.0e7, 2.0e7, 1.0e7, 4.0e5, 5.0e5, 6.0e5];
    let mut m = two_nodes((1.0, 2.0, 0.5));
    m.add_link(Link3D::Elastic {
        node_i: 0,
        node_j: 1,
        k,
        ref_vec: [0.3, -0.2, 1.0],
        only: SpringDirection::Linear,
    })
    .unwrap();
    // Node 0 fixed, node 1 loaded with a generic force; the solved
    // displacement then gives 0.5·k·δ² = 0.5·F·u (strain energy).
    m.fix_node(0).unwrap();
    let f = [1.0e3, -2.0e3, 1.5e3, 30.0, -20.0, 10.0];
    m.add_nodal_load(1, f[0], f[1], f[2], f[3], f[4], f[5])
        .unwrap();
    let r = m.solve().unwrap();
    let d = m.elastic_link_deformation(0, &r.displacements).unwrap();
    let e_link: f64 = (0..6).map(|a| k[a] * d[a] * d[a]).sum::<f64>();
    let e_load: f64 = (0..6).map(|a| f[a] * r.displacements[6 + a]).sum::<f64>();
    assert!((e_link / e_load - 1.0).abs() < 1e-9, "{e_link} vs {e_load}");
    let _ = FrameSection3D::new;
}

#[test]
fn coincident_link_uses_global_axes() {
    let mut m = two_nodes((0.0, 0.0, 0.0));
    m.add_link(Link3D::Elastic {
        node_i: 0,
        node_j: 1,
        k: [1.0; 6],
        ref_vec: [0.0, 0.0, 1.0],
        only: SpringDirection::Linear,
    })
    .unwrap();
    let mut u = [0.0; 12];
    u[8] = -0.004;
    u[3] = 0.001;
    let d = m.elastic_link_deformation(0, &u).unwrap();
    assert!((d[2] + 0.004).abs() < 1e-15 && (d[3] + 0.001).abs() < 1e-15);
}
