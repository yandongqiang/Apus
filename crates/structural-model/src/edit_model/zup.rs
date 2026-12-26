//! Y-up → Z-up rotation of a whole model (see [`crate::zup`]).

use super::{EditModel, SupportSpec};
use crate::dynamics::AnalysisDim;
use crate::loads::LoadDir;
use crate::plate::PressureDir;
use crate::zup::{perm6, rot, rot_comp, rot_node_angles, rot6, rot6_opt, rot66};

impl EditModel {
    /// Rotate a model read from a Y-up file (format ≤ 4) into the Z-up
    /// convention: `(x, y, z) → (x, −z, y)` for everything stored in global
    /// coordinates.  Results of the rotated model are the old results
    /// rotated (displacements / reactions) or identical (element forces).
    pub(crate) fn rotate_y_up_to_z_up(&mut self) {
        let framed: std::collections::HashSet<u32> =
            self.boundary.node_axes.iter().map(|a| a.node).collect();
        for n in &mut self.nodes {
            let [x, y, z] = rot([n.x, n.y, n.z]);
            (n.x, n.y, n.z) = (x, y, z);
        }
        for m in &mut self.members {
            m.ref_vec = rot(m.ref_vec);
        }
        for (id, s) in &mut self.supports {
            if !framed.contains(&id.0) {
                *s = SupportSpec::custom(rot6_opt(s.dofs()));
            }
        }
        for (id, l, _) in &mut self.nodal_loads {
            if !framed.contains(&id.0) {
                let v = rot6([l.fx, l.fy, l.fz, l.mx, l.my, l.mz]);
                (l.fx, l.fy, l.fz, l.mx, l.my, l.mz) = (v[0], v[1], v[2], v[3], v[4], v[5]);
            }
        }
        // Boundary.
        let b = &mut self.boundary;
        for s in &mut b.point_springs {
            if !framed.contains(&s.node) {
                s.k = perm6(s.k);
            }
        }
        for s in &mut b.general_springs {
            if !framed.contains(&s.node) {
                s.k = rot66(s.k);
            }
        }
        for l in &mut b.elastic_links {
            l.ref_vec = rot(l.ref_vec);
        }
        for l in &mut b.general_links {
            l.ref_vec = rot(l.ref_vec);
        }
        for r in &mut b.rigid_links {
            r.dofs = perm6(r.dofs);
        }
        // B3b linear constraints: coefficients live in node frames.
        // A framed node's local axes rotate with the model, so its
        // components are unchanged; an unframed node's global
        // component maps (comp, σ) with u'_comp' = σ·u_comp, hence
        // coeff' = coeff · σ_slave · σ_term.
        for c in &mut b.linear_constraints {
            let (sd, ss) = if framed.contains(&c.slave_node) {
                (c.slave_dof, 1.0)
            } else {
                rot_comp(c.slave_dof)
            };
            c.slave_dof = sd;
            for t in &mut c.terms {
                let (td, ts) = if framed.contains(&t.node) {
                    (t.dof, 1.0)
                } else {
                    rot_comp(t.dof)
                };
                t.dof = td;
                t.coeff *= ss * ts;
            }
        }
        for o in &mut b.end_offsets {
            if o.coord == crate::boundary::OffsetCoord::Global {
                o.i = rot(o.i);
                o.j = rot(o.j);
            }
        }
        for a in &mut b.node_axes {
            a.angles_deg = rot_node_angles(a.angles_deg);
        }
        // Loads.
        let l = &mut self.loads;
        let rot_dir = |d: LoadDir| match d {
            LoadDir::GlobalY => (LoadDir::GlobalZ, 1.0),
            LoadDir::GlobalZ => (LoadDir::GlobalY, -1.0),
            d => (d, 1.0),
        };
        for t in &mut l.trapezoids {
            let (d, s) = rot_dir(t.dir);
            t.dir = d;
            t.q1 *= s;
            t.q2 *= s;
        }
        // L2: body-force acceleration is a global vector; beam
        // moment direction rotates like a trapezoid direction
        // (proper rotation: pseudovector = vector).  Plate / nodal
        // temperatures are scalars.
        for b in &mut l.body_forces {
            b.accel = rot(b.accel);
        }
        for t in &mut l.moment_loads {
            let (d, s) = rot_dir(t.dir);
            t.dir = d;
            t.kind = match t.kind {
                crate::loads::BeamMomentKind::Point { xi, m } => {
                    crate::loads::BeamMomentKind::Point { xi, m: m * s }
                }
                crate::loads::BeamMomentKind::Distributed { xi1, xi2, m1, m2 } => {
                    crate::loads::BeamMomentKind::Distributed {
                        xi1,
                        xi2,
                        m1: m1 * s,
                        m2: m2 * s,
                    }
                }
            };
        }
        for s in &mut l.settlements {
            if !framed.contains(&s.node) {
                s.disp = rot6_opt(s.disp);
            }
        }
        for m in &mut l.masses {
            m.m = perm6(m.m);
        }
        // TH1a dynamic nodal load components are global-axis
        // vectors (unlike nodal loads they never live in node
        // frames), so they always rotate.
        for d in &mut l.dynamic.loads {
            d.components = rot6(d.components);
        }
        let st = &mut l.analysis.structure;
        st.dim = match st.dim {
            // Old vertical X–Y frame → X–Z; old horizontal X–Z → X–Y; old
            // Z–Y (loaded through the serde alias) is the Y–Z frame.
            AnalysisDim::PlaneXY => AnalysisDim::PlaneXZ,
            AnalysisDim::PlaneXZ => AnalysisDim::PlaneXY,
            d => d,
        };
        for r in &mut l.analysis.rs_cases {
            r.dirs = [r.dirs[0], r.dirs[2], r.dirs[1]];
        }
        for u in &mut l.cable.ulf {
            for c in &mut u.constraints {
                // Displacement / reaction components are global.
                if c.kind == 0 || c.kind == 2 {
                    let (n, s) = rot_comp(c.comp as usize);
                    c.comp = n as u8;
                    if s < 0.0 {
                        // Value negates: = v → = −v; ≤ v → ≥ −v; ≥ v → ≤ −v;
                        // range [a, b] → [−b, −a].
                        if c.bound == 3 {
                            (c.v1, c.v2) = (-c.v2, -c.v1);
                        } else {
                            c.v1 = -c.v1;
                            c.bound = match c.bound {
                                1 => 2,
                                2 => 1,
                                b => b,
                            };
                        }
                    }
                }
            }
        }
        for a in &mut l.stage.cable_install.adjust_loads {
            a.force = rot(a.force);
        }
        for p in &mut self.plates.pressures {
            match p.dir {
                PressureDir::GlobalY => p.dir = PressureDir::GlobalZ,
                PressureDir::GlobalZ => {
                    p.dir = PressureDir::GlobalY;
                    p.p = -p.p;
                }
                _ => {}
            }
        }
        // UCS (display setting; origin and axes are global).
        let u = &mut self.settings.ucs;
        u.origin = rot(u.origin);
        u.x_axis = rot(u.x_axis);
        u.y_axis = rot(u.y_axis);
        self.bump_revision();
    }
}

#[cfg(test)]
mod tests {
    use crate::boundary::{LinearConstraint, LinearConstraintTerm, NodeAxes};
    use crate::edit_model::EditModel;

    #[test]
    fn linear_constraint_components_rotate_with_signs() {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(1.0, 0.0, 0.0).unwrap();
        let c = m.add_node(2.0, 0.0, 0.0).unwrap();
        m.edit_boundary(|d| {
            // Unframed: u_b.DZ = 2 u_a.DY -> DY' = -DZ, DZ' = DY,
            // so -u_b.DY = 2 u_a.DZ, i.e. coeff -2 on (DY, DZ).
            let id = d.alloc_linear_constraint_id();
            d.linear_constraints.push(LinearConstraint {
                id,
                slave_node: b.0,
                slave_dof: 2,
                terms: vec![LinearConstraintTerm {
                    node: a.0,
                    dof: 1,
                    coeff: 2.0,
                }],
                ..Default::default()
            });
            // Framed slave: local components unchanged; the
            // unframed term still maps with its sign.
            d.node_axes.push(NodeAxes {
                node: c.0,
                angles_deg: [0.0, 0.0, 30.0],
            });
            let id = d.alloc_linear_constraint_id();
            d.linear_constraints.push(LinearConstraint {
                id,
                slave_node: c.0,
                slave_dof: 2,
                terms: vec![LinearConstraintTerm {
                    node: a.0,
                    dof: 2,
                    coeff: 3.0,
                }],
                ..Default::default()
            });
        })
        .unwrap();
        m.rotate_y_up_to_z_up();
        let lcs = &m.boundary().linear_constraints;
        assert_eq!((lcs[0].slave_dof, lcs[0].terms[0].dof), (1, 2));
        assert_eq!(lcs[0].terms[0].coeff, -2.0);
        assert_eq!((lcs[1].slave_dof, lcs[1].terms[0].dof), (2, 1));
        assert_eq!(lcs[1].terms[0].coeff, -3.0);
    }
}
