//! X3b: copy carry-over for array / mirror / transform copies
//! (scope check 2026-12-26, pitfall 4).
//!
//! Before X3b, copying with attributes carried only supports, nodal
//! loads, nodal temperatures and member uniform/point/moment loads
//! (plus, on the M2 path, plate/solid pressures, plate temperatures
//! and surface/soil spring definitions).  Dynamic nodal loads,
//! masses, settlements, springs, links, groups, design parameters
//! and every other registered id-reference class silently stayed
//! behind.
//!
//! This module is the single carry implementation for both copy
//! paths (the classic translate/rotate/mirror `CopyWithAttributes`
//! and the M2 `transform_selection`), driven by the copy column of
//! the id-reference registry ([`super::id_refs`]):
//!
//! * `Carried` classes are cloned onto the copy (fresh ids where the
//!   class has its own id, references remapped to the copies,
//!   function / property / section references shared), or — for
//!   membership lists (groups, PSC set, fibre set, …) — the copy
//!   joins the same list.
//! * `CarriedIfComplete` classes (elastic / general / seismic links,
//!   rigid links, linear constraints, gaps) are cloned only when
//!   every node they reference is part of the same copy; otherwise
//!   they are **not** carried and a warning names the class — tying
//!   a copy back to the original would silently change the model.
//! * `WarnedNotCarried` classes (tapered groups, tendon profiles,
//!   traffic lanes, storey assignments) are paths / elevation-derived
//!   assignments where joining or cloning would be semantically
//!   wrong; the copy skips them with an explicit warning.
//!
//! Carry is gated by [`CopyOptions`]: `boundary` (supports, springs,
//! links, constraints, node axes, boundary groups, soil springs,
//! gaps), `loads` (nodal/member/dynamic loads, temperatures,
//! settlements, masses, body forces, pretensions, temperature /
//! settlement groups, cable-install adjust loads) and `properties`
//! (end offsets, design parameters, structure groups, PSC, cable
//! definitions, hinge/fibre assignments, punching/bearing params).
//! An option that is off carries nothing of its classes and warns
//! about nothing — the unchecked box is the explicit statement.
//! The classic path maps `CopyWithAttributes` to all three on.
//!
//! Vector-valued data is transformed with the copy: forces rotate,
//! moments as pseudovectors, diagonal spring/mass values permute
//! under axis-aligned transforms, general-spring matrices transform
//! exactly under orthogonal transforms, node axes re-derive their
//! Euler angles.  Where a transform cannot be represented exactly
//! (a diagonal spring under a general rotation, a settlement or
//! linear constraint whose DOFs mix), the entry is either carried
//! unchanged with a warning or not carried with a warning — never
//! silently approximate.  Copies that land on an existing (reused)
//! node never overwrite it; if the source carried data, that is
//! warned once.

use std::collections::{HashMap, HashSet};

use super::ops::{CopyOptions, Xform};
use super::{EditModel, MemberId, NodeId};
use crate::project::{length, normalize};
use nx_i18n::trf;

/// Warnings accumulated over one copy operation (all copy steps),
/// de-duplicated per registry class so a 100-copy array warns once
/// per class, not once per copy.
#[derive(Debug, Default)]
pub(crate) struct CopyCarry {
    pub warnings: Vec<String>,
    warned: HashSet<&'static str>,
}

impl CopyCarry {
    pub fn warn_once(&mut self, class: &'static str, msg: String) {
        if self.warned.insert(class) {
            self.warnings.push(msg);
        }
    }
}

/// Axis permutation of the linear part: `Some((perm, sign))` when
/// every row is a single ±1 (translation / axis rotation / mirror /
/// negative scale), meaning output axis `a` takes input axis
/// `perm[a]` with `sign[a]`.
fn axis_perm(x: &Xform) -> Option<([usize; 3], [f64; 3])> {
    let mut perm = [0usize; 3];
    let mut sign = [1.0f64; 3];
    let mut used = [false; 3];
    for a in 0..3 {
        let row = x.m[a];
        let mut found = None;
        for b in 0..3 {
            if (row[b].abs() - 1.0).abs() < 1e-9 {
                if found.is_some() {
                    return None;
                }
                found = Some(b);
            } else if row[b].abs() > 1e-9 {
                return None;
            }
        }
        let b = found?;
        if used[b] {
            return None;
        }
        used[b] = true;
        perm[a] = b;
        sign[a] = row[b].signum();
    }
    Some((perm, sign))
}

fn is_identity_lin(x: &Xform) -> bool {
    axis_perm(x).is_some_and(|(p, s)| p == [0, 1, 2] && s == [1.0, 1.0, 1.0])
}

fn is_orthogonal(x: &Xform) -> bool {
    (0..3).all(|a| (length(x.m[a]) - 1.0).abs() < 1e-9)
        && (0..3)
            .all(|a| (0..3).all(|b| a == b || crate::project::dot(x.m[a], x.m[b]).abs() < 1e-9))
}

/// Permute a diagonal 6-vector (`[x, y, z, rx, ry, rz]`); signs do
/// not matter for diagonal stiffness / mass values.
fn permute6(v: [f64; 6], perm: [usize; 3]) -> [f64; 6] {
    let mut out = [0.0; 6];
    for a in 0..3 {
        out[a] = v[perm[a]];
        out[a + 3] = v[perm[a] + 3];
    }
    out
}

/// Force + moment pair under the transform (moments pseudovectors).
fn transform6(x: &Xform, v: [f64; 6]) -> [f64; 6] {
    let f = x.lin([v[0], v[1], v[2]]);
    let m = x.lin([v[3], v[4], v[5]]);
    let s = x.det().signum();
    [f[0], f[1], f[2], s * m[0], s * m[1], s * m[2]]
}

/// Specified-displacement array under an axis permutation.
fn permute_disp(
    d: [Option<f64>; 6],
    perm: [usize; 3],
    sign: [f64; 3],
    det_sign: f64,
) -> [Option<f64>; 6] {
    let mut out = [None; 6];
    for a in 0..3 {
        out[a] = d[perm[a]].map(|v| sign[a] * v);
        out[a + 3] = d[perm[a] + 3].map(|v| det_sign * sign[a] * v);
    }
    out
}

/// Euler angles `[αX, αY, αZ]` (degrees, `Rz·Ry·Rx` convention of
/// [`crate::boundary::NodeAxes`]) for a rotation matrix.
fn euler_deg(r: [[f64; 3]; 3]) -> [f64; 3] {
    let b = (-r[2][0]).clamp(-1.0, 1.0).asin();
    let (a, c) = if b.cos().abs() > 1e-9 {
        (r[2][1].atan2(r[2][2]), r[1][0].atan2(r[0][0]))
    } else {
        // Gimbal lock: fold the z rotation into x.
        ((-r[1][2]).atan2(r[1][1]), 0.0)
    };
    [a.to_degrees(), b.to_degrees(), c.to_degrees()]
}

fn mat_mul(p: [[f64; 3]; 3], q: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = (0..3).map(|k| p[i][k] * q[k][j]).sum();
        }
    }
    o
}

impl EditModel {
    /// Carry every registered class for one copy step.
    ///
    /// `node_map` maps each source node to its copy (fresh or
    /// reused); `fresh_nodes` are the copies that were newly created
    /// (reused nodes are never overwritten).  `member_map` maps each
    /// source member to its newly created copy (skipped duplicates
    /// are absent).  `copy_index`/`times` only name cloned
    /// definitions.  Source data is snapshotted first so copies
    /// never copy copies within the step.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn carry_copy_batch(
        &mut self,
        node_map: &HashMap<NodeId, NodeId>,
        fresh_nodes: &HashSet<NodeId>,
        member_map: &HashMap<MemberId, MemberId>,
        x: &Xform,
        opts: CopyOptions,
        copy_index: u32,
        times: u32,
        carry: &mut CopyCarry,
    ) {
        if !opts.boundary && !opts.loads && !opts.properties {
            return;
        }
        let flip = x.det() < 0.0;
        let perm = axis_perm(x);
        let identity = is_identity_lin(x);
        let orthogonal = is_orthogonal(x);
        let dst_node = |src: u32| node_map.get(&NodeId(src)).map(|n| n.0);
        let dst_fresh_node = |src: u32| {
            node_map
                .get(&NodeId(src))
                .filter(|n| fresh_nodes.contains(n))
                .map(|n| n.0)
        };
        let dst_member = |src: u32| member_map.get(&MemberId(src)).map(|m| m.0);

        // ── snapshots of the source classes ─────────────────────────
        let supports = self.supports.clone();
        let nodal_loads = self.nodal_loads.clone();
        let uniform = self.member_uniform_loads.clone();
        let point = self.member_point_loads.clone();
        let b = self.boundary.clone();
        let l = self.loads.clone();
        let tapered_members: HashSet<u32> = self
            .tapered_groups
            .iter()
            .flat_map(|g| g.members.iter().copied())
            .collect();

        // Reused-node notice: a source with carried data whose copy
        // landed on an existing node keeps that node untouched.
        if opts.boundary || opts.loads || opts.properties {
            let reused_with_data = node_map.iter().any(|(src, dst)| {
                !fresh_nodes.contains(dst)
                    && (supports.iter().any(|(n, _)| n == src)
                        || nodal_loads.iter().any(|(n, _, _)| n == src)
                        || b.point_springs.iter().any(|s| s.node == src.0)
                        || l.masses.iter().any(|s| s.node == src.0)
                        || l.dynamic.loads.iter().any(|s| s.node == src.0)
                        || l.settlements.iter().any(|s| s.node == src.0))
            });
            if reused_with_data {
                carry.warn_once(
                    "reused-node",
                    trf!(
                        "Copy: a copied node reused an existing node — its support/loads were not overwritten (partial)",
                        "复制：复制节点与已有节点重合而复用——其支承/荷载未被覆盖（partial）"
                    ),
                );
            }
        }

        // ── boundary: supports, springs, axes ───────────────────────
        if opts.boundary {
            for (src, spec) in &supports {
                if let Some(dst) = dst_fresh_node(src.0) {
                    self.supports.push((NodeId(dst), *spec));
                }
            }
            for s in &b.point_springs {
                if let Some(dst) = dst_fresh_node(s.node) {
                    let mut ns = s.clone();
                    ns.node = dst;
                    // Springs act in the node frame: with node axes
                    // carried alongside, diagonal values stay exact.
                    let has_axes = b.node_axes.iter().any(|a| a.node == s.node);
                    if !has_axes {
                        match perm {
                            Some((p, _)) => ns.k = permute6(ns.k, p),
                            None if orthogonal => carry.warn_once(
                                "boundary.point_springs.node",
                                trf!(
                                    "Copy: point-spring stiffness carried unchanged — a diagonal spring cannot follow a general rotation exactly; check the copied springs (partial)",
                                    "复制：点弹簧刚度按原值携带——对角弹簧无法精确跟随一般旋转；请复核复制出的弹簧（partial）"
                                ),
                            ),
                            None => {}
                        }
                    }
                    self.boundary.point_springs.push(ns);
                }
            }
            for s in &b.general_springs {
                if let Some(dst) = dst_fresh_node(s.node) {
                    let mut ns = s.clone();
                    ns.node = dst;
                    let has_axes = b.node_axes.iter().any(|a| a.node == s.node);
                    if !has_axes && orthogonal && !identity {
                        // K' = T·K·Tᵀ, T = diag(R, det·R).
                        let r = x.m;
                        let sgn = x.det().signum();
                        let mut t = [[0.0; 6]; 6];
                        for a in 0..3 {
                            for c in 0..3 {
                                t[a][c] = r[a][c];
                                t[a + 3][c + 3] = sgn * r[a][c];
                            }
                        }
                        let mut out = [[0.0; 6]; 6];
                        for a in 0..6 {
                            for c in 0..6 {
                                out[a][c] = (0..6)
                                    .map(|i| {
                                        (0..6).map(|j| t[a][i] * s.k[i][j] * t[c][j]).sum::<f64>()
                                    })
                                    .sum();
                            }
                        }
                        ns.k = out;
                    }
                    self.boundary.general_springs.push(ns);
                }
            }
            for a in &b.node_axes {
                if let Some(dst) = dst_fresh_node(a.node) {
                    let mut na = a.clone();
                    na.node = dst;
                    if orthogonal && !identity {
                        // Local axes (columns of Rz·Ry·Rx) transform
                        // with the copy; a reflection uses the proper
                        // rotation det·M so the frame stays
                        // right-handed (partial: mirrored axes differ
                        // by sign flips from the true mirror frame).
                        let rows = a.matrix(); // rows = local axes
                        let r = [
                            [rows[0][0], rows[1][0], rows[2][0]],
                            [rows[0][1], rows[1][1], rows[2][1]],
                            [rows[0][2], rows[1][2], rows[2][2]],
                        ];
                        let sgn = x.det().signum();
                        let m = [
                            [sgn * x.m[0][0], sgn * x.m[0][1], sgn * x.m[0][2]],
                            [sgn * x.m[1][0], sgn * x.m[1][1], sgn * x.m[1][2]],
                            [sgn * x.m[2][0], sgn * x.m[2][1], sgn * x.m[2][2]],
                        ];
                        na.angles_deg = euler_deg(mat_mul(m, r));
                        if flip {
                            carry.warn_once(
                                "boundary.node_axes.node",
                                trf!(
                                    "Copy: node local axes mirrored as the nearest right-handed frame — check axis directions on the copies (partial)",
                                    "复制：节点局部轴按最接近的右手坐标系镜像——请复核复制节点的轴向（partial）"
                                ),
                            );
                        }
                    }
                    self.boundary.node_axes.push(na);
                }
            }
            // Boundary groups: copies join the same group.
            for (gi, g) in l.stage.boundary_groups.iter().enumerate() {
                for &src in &g.ids {
                    if let Some(dst) = dst_fresh_node(src)
                        && !self.loads.stage.boundary_groups[gi].ids.contains(&dst)
                    {
                        self.loads.stage.boundary_groups[gi].ids.push(dst);
                    }
                }
            }
        }

        // ── boundary: pairwise links / constraints / gaps ───────────
        if opts.boundary {
            for link in &b.elastic_links {
                match (dst_node(link.node_i), dst_node(link.node_j)) {
                    (Some(i), Some(j)) if i != j => {
                        let dup = self
                            .boundary
                            .elastic_links
                            .iter()
                            .any(|e| (e.node_i == i && e.node_j == j) || (e.node_i == j && e.node_j == i));
                        if !dup {
                            let mut nl = link.clone();
                            nl.id = self.boundary.next_link_id();
                            nl.node_i = i;
                            nl.node_j = j;
                            nl.ref_vec = x.lin(link.ref_vec);
                            self.boundary.elastic_links.push(nl);
                        }
                    }
                    (Some(_), Some(_)) => {}
                    (None, None) => {}
                    _ => carry.warn_once(
                        "boundary.elastic_links.node_i/node_j",
                        trf!(
                            "Copy: elastic link not carried — only one end was copied; select both ends to copy the link",
                            "复制：弹性连接未携带——仅复制了一端；请同时选择两端以复制连接"
                        ),
                    ),
                }
            }
            for link in &b.general_links {
                match (dst_node(link.node_i), dst_node(link.node_j)) {
                    (Some(i), Some(j)) if i != j => {
                        let dup = self.boundary.general_links.iter().any(|e| {
                            e.property_id == link.property_id
                                && ((e.node_i == i && e.node_j == j)
                                    || (e.node_i == j && e.node_j == i))
                        });
                        if !dup {
                            let mut nl = link.clone();
                            nl.id = self.boundary.alloc_general_link_id();
                            nl.node_i = i;
                            nl.node_j = j;
                            nl.ref_vec = x.lin(link.ref_vec);
                            self.boundary.general_links.push(nl);
                        }
                    }
                    (Some(_), Some(_)) => {}
                    (None, None) => {}
                    _ => carry.warn_once(
                        "boundary.general_links.node_i/node_j",
                        trf!(
                            "Copy: general link not carried — only one end was copied; select both ends to copy the link",
                            "复制：一般连接未携带——仅复制了一端；请同时选择两端以复制连接"
                        ),
                    ),
                }
            }
            for d in &b.seismic_devices {
                match (dst_node(d.node_i), dst_node(d.node_j)) {
                    (Some(i), Some(j)) if i != j => {
                        let dup = self.boundary.seismic_devices.iter().any(|e| {
                            (e.node_i == i && e.node_j == j) || (e.node_i == j && e.node_j == i)
                        });
                        if !dup {
                            let mut nd = d.clone();
                            nd.id = self
                                .boundary
                                .seismic_devices
                                .iter()
                                .map(|e| e.id)
                                .max()
                                .unwrap_or(0)
                                + 1;
                            nd.node_i = i;
                            nd.node_j = j;
                            self.boundary.seismic_devices.push(nd);
                        }
                    }
                    (Some(_), Some(_)) => {}
                    (None, None) => {}
                    _ => carry.warn_once(
                        "boundary.seismic_devices.node_i/node_j",
                        trf!(
                            "Copy: seismic device not carried — only one end was copied; select both ends to copy the device",
                            "复制：隔震/减震装置未携带——仅复制了一端；请同时选择两端以复制装置"
                        ),
                    ),
                }
            }
            for link in &b.rigid_links {
                let master = dst_fresh_node(link.master);
                let slaves: Vec<u32> = link
                    .slaves
                    .iter()
                    .filter_map(|s| dst_fresh_node(*s))
                    .collect();
                match master {
                    Some(m) if !slaves.is_empty() => {
                        if slaves.len() != link.slaves.len() {
                            carry.warn_once(
                                "boundary.rigid_links.master/slaves",
                                trf!(
                                    "Copy: rigid link carried with only the copied slaves — uncopied slaves stay on the original link (partial)",
                                    "复制：刚性连接仅携带已复制的从节点——未复制的从节点仍属原连接（partial）"
                                ),
                            );
                        }
                        self.boundary.rigid_links.push(crate::boundary::RigidLink {
                            master: m,
                            slaves,
                            dofs: link.dofs,
                        });
                    }
                    Some(_) => carry.warn_once(
                        "boundary.rigid_links.master/slaves",
                        trf!(
                            "Copy: rigid link not carried — its slaves were not copied",
                            "复制：刚性连接未携带——其从节点未被复制"
                        ),
                    ),
                    None if !slaves.is_empty() => carry.warn_once(
                        "boundary.rigid_links.master/slaves",
                        trf!(
                            "Copy: rigid link not carried — its master node was not copied",
                            "复制：刚性连接未携带——其主节点未被复制"
                        ),
                    ),
                    None => {}
                }
            }
            for c in &b.linear_constraints {
                let slave = dst_fresh_node(c.slave_node);
                let terms: Option<Vec<crate::boundary::LinearConstraintTerm>> = c
                    .terms
                    .iter()
                    .map(|t| {
                        dst_node(t.node).map(|n| crate::boundary::LinearConstraintTerm {
                            node: n,
                            dof: t.dof,
                            coeff: t.coeff,
                        })
                    })
                    .collect();
                match (slave, terms) {
                    (Some(s), Some(mut ts)) => {
                        if identity {
                            // Equation copies as-is.
                        } else if let Some((p, sign)) = perm {
                            // Remap DOFs: output axis a takes input
                            // axis p[a]; rotational DOFs also flip
                            // with det.  coeff' = σ_slave·σ_term·coeff.
                            let dof_sign = |dof: usize| {
                                let a = dof % 3;
                                let out_axis = (0..3).find(|&o| p[o] == a).unwrap();
                                let s = sign[out_axis]
                                    * if dof >= 3 { x.det().signum() } else { 1.0 };
                                (out_axis + if dof >= 3 { 3 } else { 0 }, s)
                            };
                            let (slave_dof, slave_sign) = dof_sign(c.slave_dof);
                            for t in &mut ts {
                                let (d, s) = dof_sign(t.dof);
                                t.dof = d;
                                t.coeff *= slave_sign * s;
                            }
                            // W1 label carries; direction permutes
                            // with the axes (annotation only).
                            let mut label_dir = [0.0; 3];
                            for a in 0..3 {
                                let out_axis = (0..3).find(|&o| p[o] == a).unwrap();
                                label_dir[out_axis] = sign[out_axis] * c.label_dir[a];
                            }
                            let id = self.boundary.alloc_linear_constraint_id();
                            self.boundary.linear_constraints.push(
                                crate::boundary::LinearConstraint {
                                    id,
                                    slave_node: s,
                                    slave_dof,
                                    terms: ts,
                                    label: c.label.clone(),
                                    label_dir,
                                },
                            );
                            continue;
                        } else if orthogonal {
                            carry.warn_once(
                                "boundary.linear_constraints.slave_node/terms.node",
                                trf!(
                                    "Copy: linear constraint not carried — its DOFs mix under a general rotation; recreate it on the copies (partial)",
                                    "复制：线性约束未携带——一般旋转下其自由度耦合；请在复制节点上重建（partial）"
                                ),
                            );
                            continue;
                        }
                        let id = self.boundary.alloc_linear_constraint_id();
                        self.boundary
                            .linear_constraints
                            .push(crate::boundary::LinearConstraint {
                                id,
                                slave_node: s,
                                slave_dof: c.slave_dof,
                                terms: ts,
                                label: c.label.clone(),
                                label_dir: c.label_dir,
                            });
                    }
                    (None, Some(_)) | (Some(_), None) => carry.warn_once(
                        "boundary.linear_constraints.slave_node/terms.node",
                        trf!(
                            "Copy: linear constraint not carried — select the slave and every term node to copy it",
                            "复制：线性约束未携带——请同时选择从节点与全部项节点以复制约束"
                        ),
                    ),
                    _ => {}
                }
            }
            for g in &l.nonlinear.gaps {
                match (dst_node(g.node_i), dst_node(g.node_j)) {
                    (Some(i), Some(j)) if i != j => {
                        let mut ng = g.clone();
                        ng.node_i = i;
                        ng.node_j = j;
                        ng.dir = normalize(x.lin(g.dir));
                        if length(ng.dir) == 0.0 {
                            ng.dir = g.dir;
                        }
                        self.loads.nonlinear.gaps.push(ng);
                    }
                    (Some(_), Some(_)) => {}
                    (None, None) => {}
                    _ => carry.warn_once(
                        "loads.nonlinear.gaps.node_i/node_j",
                        trf!(
                            "Copy: gap link not carried — only one end was copied; select both ends to copy the gap",
                            "复制：间隙连接未携带——仅复制了一端；请同时选择两端以复制间隙"
                        ),
                    ),
                }
            }
            // Soil-spring definitions follow copied pile members
            // (cloned definition, ground elevation transformed;
            // b0x/b0y are not swapped under rotation — partial).
            for def in &b.soil_springs {
                let members: Vec<u32> = def.members.iter().filter_map(|m| dst_member(*m)).collect();
                if members.is_empty() {
                    continue;
                }
                let mut nd = def.clone();
                nd.id = self.boundary.alloc_soil_spring_id();
                nd.name = if def.name.is_empty() {
                    format!("Soil spring {} (copy)", def.id)
                } else if times > 1 {
                    format!("{} (copy {})", def.name, copy_index)
                } else {
                    format!("{} (copy)", def.name)
                };
                nd.members = members;
                nd.ground_z = x.apply([0.0, 0.0, def.ground_z])[2];
                self.boundary.soil_springs.push(nd);
            }
        }

        // ── loads: nodal ────────────────────────────────────────────
        if opts.loads {
            for (src, load, case) in &nodal_loads {
                if let Some(dst) = dst_fresh_node(src.0) {
                    let v = transform6(x, [load.fx, load.fy, load.fz, load.mx, load.my, load.mz]);
                    self.nodal_loads.push((
                        NodeId(dst),
                        super::NodalLoadSpec {
                            fx: v[0],
                            fy: v[1],
                            fz: v[2],
                            mx: v[3],
                            my: v[4],
                            mz: v[5],
                        },
                        *case,
                    ));
                }
            }
            for t in &l.nodal_temps {
                if let Some(dst) = dst_fresh_node(t.node) {
                    let mut nt = t.clone();
                    nt.node = dst;
                    self.loads.nodal_temps.push(nt);
                }
            }
            for s in &l.settlements {
                if let Some(dst) = dst_fresh_node(s.node) {
                    let disp = if identity {
                        Some(s.disp)
                    } else if let Some((p, sign)) = perm {
                        Some(permute_disp(s.disp, p, sign, x.det().signum()))
                    } else if orthogonal {
                        carry.warn_once(
                            "loads.settlements.node",
                            trf!(
                                "Copy: specified displacement (settlement) not carried — its DOFs mix under a general rotation; re-enter it on the copies (partial)",
                                "复制：指定位移（沉降）未携带——一般旋转下其自由度耦合；请在复制节点上重新输入（partial）"
                            ),
                        );
                        None
                    } else {
                        Some(s.disp)
                    };
                    if let Some(disp) = disp {
                        self.loads
                            .settlements
                            .push(crate::loads::SpecifiedDisplacement {
                                case: s.case,
                                node: dst,
                                disp,
                            });
                    }
                }
            }
            for m in &l.masses {
                if let Some(dst) = dst_fresh_node(m.node) {
                    let mut nm = m.clone();
                    nm.node = dst;
                    match perm {
                        Some((p, _)) => nm.m = permute6(nm.m, p),
                        None if orthogonal => carry.warn_once(
                            "loads.masses.node",
                            trf!(
                                "Copy: nodal mass carried unchanged — diagonal masses cannot follow a general rotation exactly; check the copied masses (partial)",
                                "复制：节点质量按原值携带——对角质量无法精确跟随一般旋转；请复核复制出的质量（partial）"
                            ),
                        ),
                        None => {}
                    }
                    self.loads.masses.push(nm);
                }
            }
            for d in &l.dynamic.loads {
                if let Some(dst) = dst_fresh_node(d.node) {
                    let mut nd = d.clone();
                    nd.id = self.loads.dynamic.next_load_id.max(
                        self.loads
                            .dynamic
                            .loads
                            .iter()
                            .map(|e| e.id + 1)
                            .max()
                            .unwrap_or(1),
                    );
                    self.loads.dynamic.next_load_id = nd.id + 1;
                    nd.node = dst;
                    nd.components = transform6(x, d.components);
                    // `function` is shared with the source load.
                    self.loads.dynamic.loads.push(nd);
                }
            }
            for (gi, g) in l.body_forces.iter().enumerate() {
                let dsts: Vec<u32> = g.nodes.iter().filter_map(|n| dst_fresh_node(*n)).collect();
                if dsts.is_empty() {
                    continue;
                }
                if identity || !orthogonal {
                    // Same acceleration: copies join the record.
                    for dst in dsts {
                        if !self.loads.body_forces[gi].nodes.contains(&dst) {
                            self.loads.body_forces[gi].nodes.push(dst);
                        }
                    }
                } else {
                    // Rotated acceleration needs its own record.
                    self.loads.body_forces.push(crate::loads::NodalBodyForce {
                        case: g.case,
                        nodes: dsts,
                        accel: x.lin(g.accel),
                    });
                }
            }
            for a in &l.stage.cable_install.adjust_loads {
                if let Some(dst) = dst_fresh_node(a.node) {
                    let mut na = a.clone();
                    na.node = dst;
                    na.force = x.lin(a.force);
                    self.loads.stage.cable_install.adjust_loads.push(na);
                }
            }
            // Settlement groups: join when the displacement is
            // unchanged, clone with transformed displacement under an
            // axis permutation, warn otherwise.
            for (gi, g) in l.storey.settlement_groups.iter().enumerate() {
                let dsts: Vec<u32> = g.nodes.iter().filter_map(|n| dst_fresh_node(*n)).collect();
                if dsts.is_empty() {
                    continue;
                }
                if identity || !orthogonal {
                    for dst in dsts {
                        if !self.loads.storey.settlement_groups[gi].nodes.contains(&dst) {
                            self.loads.storey.settlement_groups[gi].nodes.push(dst);
                        }
                    }
                } else if let Some((p, sign)) = perm {
                    let mut ng = g.clone();
                    ng.id = self
                        .loads
                        .storey
                        .settlement_groups
                        .iter()
                        .map(|e| e.id + 1)
                        .max()
                        .unwrap_or(1);
                    ng.name = format!("{} (copy)", g.name);
                    ng.nodes = dsts;
                    ng.disp = permute_disp(g.disp, p, sign, x.det().signum());
                    self.loads.storey.settlement_groups.push(ng);
                } else {
                    carry.warn_once(
                        "loads.storey.settlement_groups.nodes",
                        trf!(
                            "Copy: settlement-group membership not carried — its displacement mixes under a general rotation (partial)",
                            "复制：沉降组归属未携带——一般旋转下其位移耦合（partial）"
                        ),
                    );
                }
            }
        }

        // ── loads: member ───────────────────────────────────────────
        if opts.loads {
            let s = if flip { -1.0 } else { 1.0 };
            for (src, load, case) in &uniform {
                if let Some(dst) = dst_member(src.0) {
                    let mut nl = *load;
                    nl.qz *= s;
                    self.member_uniform_loads.push((MemberId(dst), nl, *case));
                }
            }
            for (src, load, case) in &point {
                if let Some(dst) = dst_member(src.0) {
                    let mut nl = *load;
                    nl.fz *= s;
                    self.member_point_loads.push((MemberId(dst), nl, *case));
                }
            }
            for t in &l.trapezoids {
                if let Some(dst) = dst_member(t.member) {
                    let mut nt = t.clone();
                    nt.member = dst;
                    use crate::loads::LoadDir as D;
                    match t.dir {
                        D::LocalZ => {
                            nt.q1 *= s;
                            nt.q2 *= s;
                        }
                        D::LocalX | D::LocalY => {}
                        D::GlobalX | D::GlobalY | D::GlobalZ => {
                            if identity {
                            } else if let Some((p, sign)) = perm {
                                let axis = match t.dir {
                                    D::GlobalX => 0,
                                    D::GlobalY => 1,
                                    _ => 2,
                                };
                                let out = (0..3).find(|&o| p[o] == axis).unwrap();
                                nt.dir = [D::GlobalX, D::GlobalY, D::GlobalZ][out];
                                nt.q1 *= sign[out];
                                nt.q2 *= sign[out];
                            } else if orthogonal {
                                carry.warn_once(
                                    "loads.trapezoids.member",
                                    trf!(
                                        "Copy: global-direction trapezoid load not carried — its direction is not axis-aligned after a general rotation (partial)",
                                        "复制：全局方向梯形荷载未携带——一般旋转后其方向不再沿坐标轴（partial）"
                                    ),
                                );
                                continue;
                            }
                        }
                    }
                    self.loads.trapezoids.push(nt);
                }
            }
            for t in &l.element_temps {
                if let Some(dst) = dst_member(t.member) {
                    let mut nt = t.clone();
                    nt.member = dst;
                    self.loads.element_temps.push(nt);
                }
            }
            for g in &l.gradients {
                if let Some(dst) = dst_member(g.member) {
                    let mut ng = g.clone();
                    ng.member = dst;
                    if flip {
                        // Local z flips: T(+z) − T(−z) negates.
                        ng.dt_z = -ng.dt_z;
                    }
                    self.loads.gradients.push(ng);
                }
            }
            for t in &l.section_temps {
                if let Some(dst) = dst_member(t.member) {
                    let mut nt = t.clone();
                    nt.member = dst;
                    if flip && t.dir == 2 {
                        std::mem::swap(&mut nt.t_top, &mut nt.t_bottom);
                    }
                    self.loads.section_temps.push(nt);
                }
            }
            for m in &l.moment_loads {
                if let Some(dst) = dst_member(m.member) {
                    let mut nm = m.clone();
                    nm.member = dst;
                    if flip
                        && matches!(
                            m.dir,
                            crate::loads::LoadDir::LocalX | crate::loads::LoadDir::LocalY
                        )
                    {
                        nm.kind = match m.kind {
                            crate::loads::BeamMomentKind::Point { xi, m } => {
                                crate::loads::BeamMomentKind::Point { xi, m: -m }
                            }
                            crate::loads::BeamMomentKind::Distributed { xi1, xi2, m1, m2 } => {
                                crate::loads::BeamMomentKind::Distributed {
                                    xi1,
                                    xi2,
                                    m1: -m1,
                                    m2: -m2,
                                }
                            }
                        };
                    }
                    self.loads.moment_loads.push(nm);
                }
            }
            for p in &l.cable.pretensions {
                if let Some(dst) = dst_member(p.member) {
                    let mut np = p.clone();
                    np.member = dst;
                    self.loads.cable.pretensions.push(np);
                }
            }
            // CSb Prestress Beam Loads follow the copy (load
            // class): fresh unique name; a reflection flips the
            // local-z eccentricity sign, like section-temperature
            // gradients above.
            for p in &l.cs_ps.prestress_beam_loads {
                if let Some(dst) = dst_member(p.member) {
                    let mut np = p.clone();
                    np.member = dst;
                    if flip {
                        np.e_end = -np.e_end;
                        np.e_mid = -np.e_mid;
                        np.e_end_j = np.e_end_j.map(|v| -v);
                    }
                    let mut name = format!("{} (copy)", p.name);
                    let mut k = 2;
                    while self
                        .loads
                        .cs_ps
                        .prestress_beam_loads
                        .iter()
                        .any(|e| e.name == name)
                    {
                        name = format!("{} (copy {k})", p.name);
                        k += 1;
                    }
                    np.name = name;
                    self.loads.cs_ps.prestress_beam_loads.push(np);
                }
            }
            // Temperature groups: join, or clone with the gradient
            // negated under a reflection.
            for (gi, g) in l.storey.temp_groups.iter().enumerate() {
                let dsts: Vec<u32> = g.members.iter().filter_map(|m| dst_member(*m)).collect();
                if dsts.is_empty() {
                    continue;
                }
                if flip && g.dt_grad != 0.0 {
                    let mut ng = g.clone();
                    ng.id = self
                        .loads
                        .storey
                        .temp_groups
                        .iter()
                        .map(|e| e.id + 1)
                        .max()
                        .unwrap_or(1);
                    ng.name = format!("{} (copy)", g.name);
                    ng.members = dsts;
                    ng.dt_grad = -ng.dt_grad;
                    self.loads.storey.temp_groups.push(ng);
                } else {
                    for dst in dsts {
                        if !self.loads.storey.temp_groups[gi].members.contains(&dst) {
                            self.loads.storey.temp_groups[gi].members.push(dst);
                        }
                    }
                }
            }
        }

        // ── properties: member / node parameters ────────────────────
        if opts.properties {
            for o in &b.end_offsets {
                if let Some(dst) = dst_member(o.member) {
                    let mut no = o.clone();
                    no.member = dst;
                    if o.coord == crate::boundary::OffsetCoord::Global {
                        no.i = x.lin(o.i);
                        no.j = x.lin(o.j);
                    }
                    self.boundary.end_offsets.push(no);
                }
            }
            for a in &b.panel_zone.assignments {
                if let Some(dst) = dst_member(a.member) {
                    let mut na = *a;
                    na.member = dst;
                    if !self.boundary.panel_zone.assignments.contains(&na) {
                        self.boundary.panel_zone.assignments.push(na);
                    }
                }
            }
            // Structure groups: copies join the same group.
            for (gi, g) in l.stage.structure_groups.iter().enumerate() {
                for &src in &g.ids {
                    if let Some(dst) = dst_member(src)
                        && !self.loads.stage.structure_groups[gi].ids.contains(&dst)
                    {
                        self.loads.stage.structure_groups[gi].ids.push(dst);
                    }
                }
            }
            for c in &l.stage.cable_install.cables {
                if let Some(dst) = dst_member(c.member) {
                    let mut nc = c.clone();
                    nc.member = dst;
                    self.loads.stage.cable_install.cables.push(nc);
                }
            }
            for c in &l.cable.elements {
                if let Some(dst) = dst_member(c.member) {
                    let mut nc = c.clone();
                    nc.member = dst;
                    self.loads.cable.elements.push(nc);
                }
            }
            // PSC design set: copies join; per-member rows clone
            // (the design-section reference is shared).
            for &src in &l.psc.members {
                if let Some(dst) = dst_member(src)
                    && !self.loads.psc.members.contains(&dst)
                {
                    self.loads.psc.members.push(dst);
                }
            }
            for &(src, sec) in &l.psc.design_sections {
                if let Some(dst) = dst_member(src) {
                    self.loads.psc.design_sections.push((dst, sec));
                }
            }
            for &(src, v) in &l.psc.shear_extra {
                if let Some(dst) = dst_member(src) {
                    self.loads.psc.shear_extra.push((dst, v));
                }
            }
            macro_rules! clone_member_params {
                ($src:expr, $dst:expr) => {
                    for p in &$src {
                        if let Some(dst) = dst_member(p.member) {
                            let mut np = p.clone();
                            np.member = dst;
                            $dst.push(np);
                        }
                    }
                };
            }
            clone_member_params!(l.steel.members, self.loads.steel.members);
            clone_member_params!(l.concrete.members, self.loads.concrete.members);
            clone_member_params!(l.steel_intl.members, self.loads.steel_intl.members);
            clone_member_params!(l.timber.members, self.loads.timber.members);
            clone_member_params!(
                l.connections.connections,
                self.loads.connections.connections
            );
            clone_member_params!(l.seismic.members, self.loads.seismic.members);
            clone_member_params!(l.composite.members, self.loads.composite.members);
            clone_member_params!(l.building.src_members, self.loads.building.src_members);
            clone_member_params!(l.bridge_design.fatigue, self.loads.bridge_design.fatigue);
            clone_member_params!(
                l.bridge_design.stiffeners,
                self.loads.bridge_design.stiffeners
            );
            clone_member_params!(l.bridge_design.cracks, self.loads.bridge_design.cracks);
            // IF initial forces follow the copy (axial N0 is
            // reflection-invariant; the element table is carried
            // verbatim, its local-frame transform under reflection
            // is IFb scope, partial).
            clone_member_params!(
                l.initial_forces.geometric,
                self.loads.initial_forces.geometric
            );
            clone_member_params!(l.initial_forces.element, self.loads.initial_forces.element);
            // CSa CS/PS member class follows the copy (composite
            // definition is recorded-only until CSb).  Time loads,
            // boundary-change sets/assignments and external-type
            // markers name groups/stages/cases, not members, and
            // are not duplicated by a member copy.  CSb
            // pre-composite follows like composite; prestress
            // beam loads carry with the loads above; tendon
            // locations name a tendon path and warn below.
            clone_member_params!(
                l.cs_ps.composite_sections,
                self.loads.cs_ps.composite_sections
            );
            clone_member_params!(
                l.cs_ps.pre_composite_sections,
                self.loads.cs_ps.pre_composite_sections
            );
            for p in &l.building.punching {
                if let Some(dst) = dst_fresh_node(p.node) {
                    let mut np = p.clone();
                    np.node = dst;
                    self.loads.building.punching.push(np);
                }
            }
            for p in &l.bridge_design.bearings {
                if let Some(dst) = dst_fresh_node(p.node) {
                    let mut np = p.clone();
                    np.node = dst;
                    self.loads.bridge_design.bearings.push(np);
                }
            }
            for a in &l.nonlinear.assignments {
                if let Some(dst) = dst_member(a.member_id) {
                    let mut na = a.clone();
                    na.member_id = dst;
                    self.loads.nonlinear.assignments.push(na);
                }
            }
            for &src in &l.nonlinear.fibre.member_ids {
                if let Some(dst) = dst_member(src)
                    && !self.loads.nonlinear.fibre.member_ids.contains(&dst)
                {
                    self.loads.nonlinear.fibre.member_ids.push(dst);
                }
            }
            // NL: plastic-material copies join the same named
            // material's member list (library entry is shared).
            for def in &l.nonlinear.plastic_materials {
                let copied: Vec<u32> = def
                    .member_ids
                    .iter()
                    .filter_map(|&src| dst_member(src))
                    .collect();
                if copied.is_empty() {
                    continue;
                }
                if let Some(dst_def) = self
                    .loads
                    .nonlinear
                    .plastic_materials
                    .iter_mut()
                    .find(|d| d.name == def.name)
                {
                    for dst in copied {
                        if !dst_def.member_ids.contains(&dst) {
                            dst_def.member_ids.push(dst);
                        }
                    }
                } else {
                    let mut nd = def.clone();
                    nd.member_ids = copied;
                    self.loads.nonlinear.plastic_materials.push(nd);
                }
            }

            // ── warned-not-carried classes ──────────────────────────
            if member_map.keys().any(|m| tapered_members.contains(&m.0)) {
                carry.warn_once(
                    "tapered_groups.members",
                    trf!(
                        "Copy: tapered-section group membership not carried — a tapered group is an ordered path; add the copies to a group manually",
                        "复制：变截面组归属未携带——变截面组是有序路径；请手动将复制单元加入组"
                    ),
                );
            }
            if l.stage
                .tendons
                .profiles
                .iter()
                .any(|p| p.members.iter().any(|m| dst_member(*m).is_some()))
            {
                carry.warn_once(
                    "loads.stage.tendons.profiles.members",
                    trf!(
                        "Copy: tendon profile membership not carried — a profile is a path; define a profile for the copies manually",
                        "复制：预应力筋线形归属未携带——线形是路径；请为复制单元手动定义线形"
                    ),
                );
            }
            if l.cs_ps
                .tendon_locations
                .iter()
                .any(|t| dst_member(t.member).is_some())
            {
                carry.warn_once(
                    "loads.cs_ps.tendon_locations.member",
                    trf!(
                        "Copy: tendon-location-for-composite-section entries not carried — they name a tendon path; define entries for the copies manually",
                        "复制：组合截面钢束位置条目未携带——条目指名钢束路径；请为复制单元手动定义"
                    ),
                );
            }
            if l.moving
                .lanes
                .iter()
                .any(|lane| lane.members.iter().any(|m| dst_member(*m).is_some()))
            {
                carry.warn_once(
                    "loads.moving.lanes.members",
                    trf!(
                        "Copy: traffic-lane membership not carried — a lane is a path; add the copies to a lane manually",
                        "复制：车道归属未携带——车道是路径；请手动将复制单元加入车道"
                    ),
                );
            }
            if l.moving.surface_channels.iter().any(|ch| {
                (matches!(
                    ch.kind,
                    crate::moving::ChannelKind::Displacement | crate::moving::ChannelKind::Reaction
                ) && dst_fresh_node(ch.id).is_some())
                    || (ch.kind == crate::moving::ChannelKind::MemberForce
                        && dst_member(ch.id).is_some())
            }) {
                carry.warn_once(
                    "loads.moving.surface_channels.node",
                    trf!(
                        "Copy: influence-surface channels not carried — select channels for the copies manually",
                        "复制：影响面通道未携带——请手动为复制实体选定通道"
                    ),
                );
            }
            if !l.moving.surface_lanes.is_empty()
                && self.plates.plates.iter().any(|pl| {
                    l.moving
                        .surface_lanes
                        .iter()
                        .any(|lane| lane.plates.contains(&pl.id))
                        && pl.nodes.iter().any(|n| dst_fresh_node(*n).is_some())
                })
            {
                carry.warn_once(
                    "loads.moving.surface_lanes.plates",
                    trf!(
                        "Copy: surface-lane plate membership not carried — add the copied plates to a surface lane manually",
                        "复制：面车道板归属未携带——请手动将复制板加入面车道"
                    ),
                );
            }
            if l.moving
                .lane_supports
                .iter()
                .any(|x| dst_fresh_node(x.node).is_some())
            {
                carry.warn_once(
                    "loads.moving.lane_supports.node",
                    trf!(
                        "Copy: lane support definitions not carried — define them for the copies manually",
                        "复制：车道支承定义未携带——请手动为复制实体定义"
                    ),
                );
            }
            if l.moving
                .reaction_positions
                .iter()
                .any(|x| dst_fresh_node(x.node).is_some())
            {
                carry.warn_once(
                    "loads.moving.reaction_positions.node",
                    trf!(
                        "Copy: reaction-by-position definitions not carried — define them for the copies manually",
                        "复制：按位置反力定义未携带——请手动为复制实体定义"
                    ),
                );
            }
            if l.storey
                .node_storey
                .iter()
                .any(|(n, _)| dst_fresh_node(*n).is_some())
                || l.storey
                    .member_storey
                    .iter()
                    .any(|(m, _)| dst_member(*m).is_some())
            {
                carry.warn_once(
                    "loads.storey.node_storey",
                    trf!(
                        "Copy: storey assignment not carried — it follows elevation; reassign the copies to a storey manually",
                        "复制：楼层归属未携带——楼层由标高决定；请手动为复制实体指定楼层"
                    ),
                );
            }
        }
    }
}
