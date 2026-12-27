//! V2b: **Rigid constraint force recovery** — rigid links,
//! Rigid-type general links, rigid-diaphragm storey constraints and
//! linear-constraint multipliers, per linear static case and Add
//! combination, for the result table + CSV.
//!
//! The solver recovers one multiplier per direct constraint row
//! from the full residual `r = K·u − f` by chain back-substitution
//! (`structural_analysis::constraint_multipliers`): `μ_g` is the
//! force / moment the constraint exerts **on the slave node**.
//! Identity comes from the V2a full registry (rigid classes) plus
//! the boundary linear-constraint list, and is formally validated
//! here in the release path: every solver constraint row must match
//! exactly one registry entry / list item (owner, slave node, DOF
//! mask), so assembly-order drift errors instead of mislabelling a
//! force.  Report rows store their identity in-row.
//!
//! Conventions (also in the table header):
//! - rigid classes: force at the **slave**, in **global axes**
//!   (rotated out of the slave node frame when it has local axes;
//!   the solver requires all-or-none coupling per translation /
//!   rotation block then, so the rotation is exact);
//! - uncoupled DOFs are `None` — shown as `—`, never 0;
//! - linear constraints: the scalar multiplier in the slave DOF
//!   column, in the slave **node frame** (labelled; the equation is
//!   shown in-row);
//! - **the master support reaction already includes the constraint
//!   force** (the solver's `Cᵀ` residual merge): this table and the
//!   reaction table must not be added for a balance check.
//!
//! Combinations superpose per-case rows (Add only; envelope / Abs /
//! SRSS / interval combinations are cleared with a note row).
//! Not covered (labelled partial): stage / spectrum / moving-load /
//! modal / nonlinear / time-history constraint forces (the table
//! lists ST + CB only), envelope combinations.

use std::collections::HashMap;

use nx_i18n::trf;
use structural_analysis::{ConstraintForce3D, ConstraintOwner, FrameModel3D};

use crate::edit_model::{EditModel, NodeId};
use crate::spring_link_force::{
    SpringLinkBase, SpringLinkClass, SpringLinkEntry, SpringLinkTarget,
};

/// Constraint class of a force row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum RigidForceClass {
    RigidLink,
    GeneralLinkRigid,
    Diaphragm,
    LinearConstraint,
}

impl RigidForceClass {
    /// Localised class label for tables.
    pub fn label(self) -> String {
        match self {
            RigidForceClass::RigidLink => trf!("Rigid link", "刚性连接"),
            RigidForceClass::GeneralLinkRigid => {
                trf!("General link (Rigid)", "一般连接（刚性）")
            }
            RigidForceClass::Diaphragm => trf!("Rigid diaphragm", "刚性楼板"),
            RigidForceClass::LinearConstraint => trf!("Linear constraint", "线性约束"),
        }
    }
}

/// One recovered constraint-force row (identity stored in-row).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RigidForceRow {
    pub class: RigidForceClass,
    /// Index in its source list (identity registry / boundary list).
    pub source_index: usize,
    /// User-facing number: master node (rigid link), link id
    /// (general link), storey id (diaphragm), constraint id (LC).
    pub id: u32,
    /// Property / storey name (empty otherwise).
    pub name: String,
    /// Master node id (rigid classes; `None` for linear constraints).
    pub master: Option<u32>,
    /// Slave node id (force acts here).
    pub slave: u32,
    /// Coupled-DOF mask text (rigid classes) or the constraint
    /// equation (linear constraints, node frames).
    pub detail: String,
    /// Force components at the slave: global axes for the rigid
    /// classes, the single multiplier in its DOF column (slave node
    /// frame) for linear constraints.  `None` = uncoupled DOF.
    pub force: [Option<f64>; 6],
    /// Slave has node local axes (LC multiplier is in that frame).
    pub slave_local_axes: bool,
}

impl RigidForceRow {
    fn scaled(&self, factor: f64) -> Self {
        let mut r = self.clone();
        for v in r.force.iter_mut().flatten() {
            *v *= factor;
        }
        r
    }

    fn add(&mut self, other: &RigidForceRow) {
        for a in 0..6 {
            self.force[a] = match (self.force[a], other.force[a]) {
                (Some(x), Some(y)) => Some(x + y),
                (x, None) => x,
                (None, y) => y,
            };
        }
    }
}

/// Per-case constraint-force rows.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RigidCaseReport {
    pub case: u32,
    pub name: String,
    /// One-way iteration convergence of this case (`true` when no
    /// iteration ran).
    pub converged: bool,
    pub rows: Vec<RigidForceRow>,
}

/// Constraint-force report of a whole analysis.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RigidForceReport {
    pub cases: Vec<RigidCaseReport>,
    /// Per combination: superposed rows (Add) or `None` (cleared:
    /// envelope / Abs / SRSS / interval — note row in the table).
    pub combos: Vec<(u32, Option<Vec<RigidForceRow>>)>,
    /// Rigid / linear-constraint definitions exist.
    pub has_defs: bool,
}

impl RigidForceReport {
    pub fn is_empty(&self) -> bool {
        !self.has_defs
    }

    /// Solver-log / Problems lines `(is_warning, text)`.
    pub fn messages(&self) -> Vec<(bool, String)> {
        if !self.has_defs {
            return Vec::new();
        }
        vec![(
            false,
            trf!(
                "Rigid constraint forces recovered per static case and Add combination (force on the slave, global axes; linear-constraint multipliers in the slave node frame; uncoupled DOFs shown as —). The master support reaction already includes the constraint force — do not add this table to the reaction table for a balance check. Envelope/Abs/SRSS combinations, stages, spectrum and moving load are not included (partial).",
                "Rigid 约束力已逐静力工况与 Add 组合恢复（作用于从节点、全局轴；线性约束乘子为从节点坐标系；未耦合自由度显示 —）。主节点支座反力已包含约束力——平衡校核时勿将本表与反力表相加。包络/Abs/SRSS 组合、施工阶段、反应谱与移动荷载未含（partial）。"
            ),
        )]
    }
}

/// Whether the identity registry / boundary list carries any rigid
/// or linear-constraint definition worth reporting.
pub fn has_rigid_defs(model: &EditModel, identity: &[SpringLinkEntry]) -> bool {
    identity.iter().any(|e| {
        matches!(
            e.class,
            SpringLinkClass::RigidLink
                | SpringLinkClass::GeneralLinkRigid
                | SpringLinkClass::DiaphragmLink
        )
    }) || !model.boundary().linear_constraints.is_empty()
}

fn mask_text(dofs: [bool; 6]) -> String {
    const NAMES: [&str; 6] = ["DX", "DY", "DZ", "RX", "RY", "RZ"];
    let coupled: Vec<&str> = (0..6).filter(|&a| dofs[a]).map(|a| NAMES[a]).collect();
    if coupled.is_empty() {
        "-".to_string()
    } else {
        coupled.join(" ")
    }
}

/// Build the force rows of one solved case from the solver's
/// per-row multipliers, formally validating identity (see module
/// docs).  `forces` is `FrameSolver3D::constraint_forces` of the
/// actually-solved model; `fm` is the assembled model of the case
/// (node axes / linear-constraint list validation).
pub fn recover_rows(
    model: &EditModel,
    identity: &[SpringLinkEntry],
    fm: &FrameModel3D,
    forces: &[ConstraintForce3D],
) -> Result<Vec<RigidForceRow>, String> {
    // Solver rows by owner.
    let mut by_owner: HashMap<ConstraintOwner, Vec<&ConstraintForce3D>> = HashMap::new();
    for f in forces {
        by_owner.entry(f.owner).or_default().push(f);
    }
    let mut rows = Vec::new();
    let mut claimed_links: Vec<usize> = Vec::new();
    for e in identity {
        let class = match e.class {
            SpringLinkClass::RigidLink => RigidForceClass::RigidLink,
            SpringLinkClass::GeneralLinkRigid => RigidForceClass::GeneralLinkRigid,
            SpringLinkClass::DiaphragmLink => RigidForceClass::Diaphragm,
            _ => continue,
        };
        let SpringLinkTarget::Link(link_index) = e.target else {
            return Err(format!(
                "rigid constraint force: {} #{} has no link target",
                e.class.label(),
                e.id
            ));
        };
        let SpringLinkBase::Rigid(dofs) = e.base else {
            return Err(format!(
                "rigid constraint force: {} #{} has no DOF mask",
                e.class.label(),
                e.id
            ));
        };
        claimed_links.push(link_index);
        let slave_index = e.node_j_index.ok_or_else(|| {
            format!(
                "rigid constraint force: {} #{} has no slave node",
                e.class.label(),
                e.id
            )
        })?;
        let solver_rows = by_owner
            .get(&ConstraintOwner::RigidLink(link_index))
            .cloned()
            .unwrap_or_default();
        // Formal validation: exactly the coupled DOFs, at the
        // registered slave node — nothing more, nothing less.
        let mut mu: [Option<f64>; 6] = [None; 6];
        for f in &solver_rows {
            if f.slave_node != slave_index || f.slave_dof >= 6 || !dofs[f.slave_dof] {
                return Err(format!(
                    "rigid constraint force: solver row (node {}, DOF {}) does not match \
                     {} #{} (slave index {}, mask {}) — assembly order drift, \
                     refusing to label forces",
                    f.slave_node,
                    f.slave_dof,
                    e.class.label(),
                    e.id,
                    slave_index,
                    mask_text(dofs)
                ));
            }
            if mu[f.slave_dof].is_some() {
                return Err(format!(
                    "rigid constraint force: duplicate solver row for {} #{} DOF {}",
                    e.class.label(),
                    e.id,
                    f.slave_dof
                ));
            }
            mu[f.slave_dof] = Some(f.force);
        }
        for a in 0..6 {
            if dofs[a] && mu[a].is_none() {
                return Err(format!(
                    "rigid constraint force: missing solver row for {} #{} DOF {} — \
                     assembly order drift, refusing to label forces",
                    e.class.label(),
                    e.id,
                    a
                ));
            }
        }
        // Rotate out of the slave node frame into global axes
        // (all-or-none per block when local axes exist, enforced by
        // the solver, so each coupled block rotates exactly).
        let axes = fm.node_axes(slave_index);
        let force = match axes {
            None => mu,
            Some(r) => {
                let mut out: [Option<f64>; 6] = [None; 6];
                for blk in 0..2 {
                    if (0..3).all(|a| mu[blk * 3 + a].is_some()) {
                        let v: [f64; 3] = std::array::from_fn(|a| mu[blk * 3 + a].unwrap_or(0.0));
                        for a in 0..3 {
                            out[blk * 3 + a] =
                                Some(r[0][a] * v[0] + r[1][a] * v[1] + r[2][a] * v[2]);
                        }
                    } else if (0..3).any(|a| mu[blk * 3 + a].is_some()) {
                        return Err(format!(
                            "rigid constraint force: {} #{} partially couples a block at a \
                             slave with local axes — cannot rotate to global axes",
                            e.class.label(),
                            e.id
                        ));
                    }
                }
                out
            }
        };
        rows.push(RigidForceRow {
            class,
            source_index: e.source_index,
            id: e.id,
            name: e.name.clone(),
            master: Some(e.node_i),
            slave: e.node_j.unwrap_or(0),
            detail: mask_text(dofs),
            force,
            slave_local_axes: axes.is_some(),
        });
    }
    // Linear constraints: boundary list order is the solver order
    // (apply_boundary); validate each against the assembled model.
    let solver_lcs = fm.linear_constraints();
    let boundary_lcs = &model.boundary().linear_constraints;
    if solver_lcs.len() != boundary_lcs.len() {
        return Err(format!(
            "rigid constraint force: {} solver linear constraints vs {} in the boundary \
             list — assembly order drift, refusing to label forces",
            solver_lcs.len(),
            boundary_lcs.len()
        ));
    }
    for (i, c) in boundary_lcs.iter().enumerate() {
        let sc = &solver_lcs[i];
        let slave_index = model.node_index(NodeId(c.slave_node)).ok_or_else(|| {
            format!(
                "rigid constraint force: linear constraint {} slave node {} missing",
                c.id, c.slave_node
            )
        })?;
        let terms_ok = sc.terms.len() == c.terms.len()
            && sc
                .terms
                .iter()
                .zip(&c.terms)
                .all(|(&(node, dof, coeff), t)| {
                    model.node_index(NodeId(t.node)) == Some(node)
                        && dof == t.dof
                        && coeff == t.coeff
                });
        if sc.slave_node != slave_index || sc.slave_dof != c.slave_dof || !terms_ok {
            return Err(format!(
                "rigid constraint force: solver linear constraint {i} does not match \
                 boundary constraint {} — assembly order drift, refusing to label forces",
                c.id
            ));
        }
        let solver_rows = by_owner
            .get(&ConstraintOwner::LinearConstraint(i))
            .cloned()
            .unwrap_or_default();
        if solver_rows.len() != 1
            || solver_rows[0].slave_node != slave_index
            || solver_rows[0].slave_dof != c.slave_dof
        {
            return Err(format!(
                "rigid constraint force: expected exactly one solver row for linear \
                 constraint {}, got {} — refusing to label forces",
                c.id,
                solver_rows.len()
            ));
        }
        let mut force: [Option<f64>; 6] = [None; 6];
        force[c.slave_dof] = Some(solver_rows[0].force);
        rows.push(RigidForceRow {
            class: RigidForceClass::LinearConstraint,
            source_index: i,
            id: c.id,
            name: String::new(),
            master: None,
            slave: c.slave_node,
            detail: c.equation(),
            force,
            slave_local_axes: fm.node_axes(slave_index).is_some(),
        });
    }
    // No unclaimed solver rows.
    for owner in by_owner.keys() {
        let claimed = match owner {
            ConstraintOwner::RigidLink(i) => claimed_links.contains(i),
            ConstraintOwner::LinearConstraint(i) => *i < boundary_lcs.len(),
        };
        if !claimed {
            return Err(format!(
                "rigid constraint force: solver constraint rows of {owner:?} have no \
                 registered owner — refusing to label forces"
            ));
        }
    }
    Ok(rows)
}

/// Superpose force rows for an Add combination: `Σ factor · rows`
/// matched by in-row identity `(class, source_index)`.  `None` when
/// a term's rows are missing or identities drift.
pub fn combine_rows(terms: &[(&[RigidForceRow], f64)]) -> Option<Vec<RigidForceRow>> {
    let mut acc: Option<Vec<RigidForceRow>> = None;
    for (src, factor) in terms {
        match &mut acc {
            None => {
                acc = Some(src.iter().map(|r| r.scaled(*factor)).collect());
            }
            Some(rows) => {
                if rows.len() != src.len() {
                    return None;
                }
                for row in rows.iter_mut() {
                    let s = src
                        .iter()
                        .find(|s| s.class == row.class && s.source_index == row.source_index)?;
                    row.add(&s.scaled(*factor));
                }
            }
        }
    }
    acc
}

#[cfg(test)]
#[path = "rigid_force_tests.rs"]
mod tests;
