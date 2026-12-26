//! GD group damping: per-mode damping ratios from structure-group
//! damping definitions (Civil NX *Group Damping*, partial).
//!
//! Two formulations, selected in [`GroupDampingData::kind`]:
//!
//! - **Strain-energy proportional** —
//!   `zeta_i = (sum_g zeta_g * U_g + zeta_base * U_rest) / U_total`
//!   with `U_g` the modal strain energy of group `g`'s members and
//!   `U_total = omega_i^2 / 2` (mass-normalised shapes).  The rest
//!   share (ungrouped members, plates, solids, springs) takes the
//!   base ratio.
//! - **Element mass & stiffness proportional** —
//!   `zeta_i = (sum_g (alpha_g * M_g + beta_g * 2 U_g)
//!              + alpha_base * M_rest + beta_base * 2 U_rest) / (2 omega_i)`
//!   with `M_g = phi^T M_g phi` the group's modal mass share
//!   (member line mass lumped half-and-half at the ends; nodal
//!   masses and the consistent-mass / shell / solid remainder take
//!   the base coefficients).
//!
//! Member strain energy is `U_m = 1/2 d_local^T f_local` from the
//! nodal mode shape and the recovered end forces; releases and
//! end eccentricity make the internal displacement differ from the
//! nodal one, so this is an approximation there (labelled
//! partial).  A member listed in several entry groups uses the
//! first entry and warns — never double-counted.  An entry naming
//! a structure group that does not exist is an explicit error.
//!
//! Mutual exclusion: callers use these ratios *instead of* the
//! uniform zeta / Rayleigh settings, never in addition.

use nx_i18n::trf;
use structural_analysis::{MassInput, ModalResult};

use crate::dynamics::{GroupDampingData, GroupDampingKind};
use crate::edit_model::EditModel;

/// Computed per-mode damping ratios plus explicit warnings.
#[derive(Debug, Clone, Default)]
pub struct GroupDampingResult {
    /// One damping ratio per mode (same order as `modal.omega`).
    pub zeta: Vec<f64>,
    pub warnings: Vec<String>,
}

/// Local axes of a member, mirroring the solver convention
/// (`x` along the member, `z = normalize(x × ref)`, `y = z × x`).
fn local_axes(pi: [f64; 3], pj: [f64; 3], ref_vec: [f64; 3]) -> Option<[[f64; 3]; 3]> {
    let d = [pj[0] - pi[0], pj[1] - pi[1], pj[2] - pi[2]];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !(l > 0.0) {
        return None;
    }
    let x = [d[0] / l, d[1] / l, d[2] / l];
    let cross = [
        x[1] * ref_vec[2] - x[2] * ref_vec[1],
        x[2] * ref_vec[0] - x[0] * ref_vec[2],
        x[0] * ref_vec[1] - x[1] * ref_vec[0],
    ];
    let cl = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    if !(cl > 1e-12) {
        return None;
    }
    let z = [cross[0] / cl, cross[1] / cl, cross[2] / cl];
    let y = [
        z[1] * x[2] - z[2] * x[1],
        z[2] * x[0] - z[0] * x[2],
        z[0] * x[1] - z[1] * x[0],
    ];
    Some([x, y, z])
}

/// Compute per-mode damping ratios for `modal` under the model's
/// group-damping data.  `Ok(None)` when group damping is disabled.
pub fn modal_group_damping(
    model: &EditModel,
    modal: &ModalResult,
    mass: &MassInput,
) -> Result<Option<GroupDampingResult>, String> {
    let gd = &model.analysis_control().group_damping;
    if !gd.enabled {
        return Ok(None);
    }
    gd.validate()?;
    let groups = &model.loads().stage.structure_groups;
    // Resolve entries to member-id sets; unknown group = error.
    let mut entry_members: Vec<std::collections::HashSet<u32>> = Vec::new();
    for e in &gd.entries {
        let Some(g) = groups.iter().find(|g| g.name == e.group) else {
            return Err(trf!(
                "group damping: structure group '{}' does not exist — fix or remove the entry",
                "组阻尼：结构组“{}”不存在——请修正或删除该条目",
                e.group
            ));
        };
        entry_members.push(g.ids.iter().copied().collect());
    }
    // Member -> entry index (first entry wins) + multi-group warning.
    let members = model.members();
    let mut member_entry: Vec<Option<usize>> = vec![None; members.len()];
    let mut multi = 0usize;
    for (mi, m) in members.iter().enumerate() {
        let hits: Vec<usize> = entry_members
            .iter()
            .enumerate()
            .filter(|(_, ids)| ids.contains(&m.id.0))
            .map(|(i, _)| i)
            .collect();
        if hits.len() > 1 {
            multi += 1;
        }
        member_entry[mi] = hits.first().copied();
    }
    let mut warnings = Vec::new();
    if multi > 0 {
        warnings.push(trf!(
            "group damping: {multi} member(s) belong to several listed groups — the first entry wins, damping is not double-counted",
            "组阻尼：{multi} 个单元同属多个所列组——以第一个条目为准，阻尼不重复计量"
        ));
    }
    // Node id -> shape index (frame node order = model node order).
    let node_pos: std::collections::HashMap<u32, usize> = model
        .nodes()
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.0, i))
        .collect();
    let mut zeta = Vec::with_capacity(modal.omega.len());
    let mut clamped = false;
    for (mode, &w) in modal.omega.iter().enumerate() {
        if !(w > 0.0) || mode >= modal.shapes.len() || mode >= modal.mode_results.len() {
            zeta.push(gd.base_zeta);
            continue;
        }
        let shape = &modal.shapes[mode];
        let forces = &modal.mode_results[mode].member_end_forces;
        let n_entry = gd.entries.len();
        let mut u_entry = vec![0.0f64; n_entry];
        let mut m_entry = vec![0.0f64; n_entry];
        let mut u_members = 0.0f64;
        let mut m_members = 0.0f64;
        for (mi, m) in members.iter().enumerate() {
            let (Some(&ia), Some(&ib)) = (node_pos.get(&m.node_i.0), node_pos.get(&m.node_j.0))
            else {
                continue;
            };
            let (Some(na), Some(nb)) = (model.node(m.node_i), model.node(m.node_j)) else {
                continue;
            };
            // Strain energy 1/2 d_local^T f_local (clamped at 0:
            // releases / eccentricity can make the nodal estimate
            // slightly negative for a near-rigid member).
            let mut u_m = 0.0;
            if mi < forces.len() {
                if let Some(axes) = local_axes([na.x, na.y, na.z], [nb.x, nb.y, nb.z], m.ref_vec) {
                    let mut dot = 0.0;
                    for end in 0..2 {
                        let node = if end == 0 { ia } else { ib };
                        for comp in 0..6 {
                            let local = axes[comp % 3][0] * shape[node * 6 + 3 * (comp / 3)]
                                + axes[comp % 3][1] * shape[node * 6 + 3 * (comp / 3) + 1]
                                + axes[comp % 3][2] * shape[node * 6 + 3 * (comp / 3) + 2];
                            dot += local * forces[mi][end * 6 + comp];
                        }
                    }
                    u_m = 0.5 * dot;
                    if u_m < 0.0 {
                        if u_m < -1e-9 * (0.5 * w * w) {
                            clamped = true;
                        }
                        u_m = 0.0;
                    }
                }
            }
            // Lumped member mass share phi^T M_m phi (translational,
            // half the line mass at each end, direction mask applied).
            let line = mass.member_line_mass.get(mi).copied().unwrap_or(0.0);
            let len =
                ((na.x - nb.x).powi(2) + (na.y - nb.y).powi(2) + (na.z - nb.z).powi(2)).sqrt();
            let mut m_m = 0.0;
            if line > 0.0 && len > 0.0 {
                for node in [ia, ib] {
                    for d in 0..3 {
                        if mass.directions[d] {
                            let v = shape[node * 6 + d];
                            m_m += 0.5 * line * len * v * v;
                        }
                    }
                }
            }
            u_members += u_m;
            m_members += m_m;
            if let Some(ei) = member_entry[mi] {
                u_entry[ei] += u_m;
                m_entry[ei] += m_m;
            }
        }
        // Nodal-mass share (base coefficients).
        let mut m_nodal = 0.0;
        for (node, mv) in &mass.nodal {
            for d in 0..6 {
                let v = shape.get(node * 6 + d).copied().unwrap_or(0.0);
                m_nodal += mv[d] * v * v;
            }
        }
        let u_total = 0.5 * w * w;
        let u_rest = (u_total - u_members).max(0.0);
        if u_members > u_total * 1.000_001 {
            clamped = true;
        }
        let z = match gd.kind {
            GroupDampingKind::StrainEnergy => {
                let mut num = gd.base_zeta * u_rest;
                // Ungrouped member energy also takes the base ratio:
                // u_rest above only holds the non-member remainder,
                // so add ungrouped members explicitly.
                let u_grouped: f64 = u_entry.iter().sum();
                num += gd.base_zeta * (u_members - u_grouped).max(0.0);
                for (ei, e) in gd.entries.iter().enumerate() {
                    num += e.zeta * u_entry[ei];
                }
                if u_total > 0.0 {
                    num / u_total
                } else {
                    gd.base_zeta
                }
            }
            GroupDampingKind::MassStiffness => {
                // phi^T M phi = 1 (mass-normalised); the remainder
                // (consistent-mass / shell / solid shares not in the
                // lumped member + nodal sums) takes base alpha.
                let m_rest = (1.0 - m_members - m_nodal).max(0.0);
                let m_grouped: f64 = m_entry.iter().sum();
                let mut num = gd.base_alpha * (m_rest + m_nodal + (m_members - m_grouped).max(0.0))
                    + gd.base_beta * 2.0 * u_rest;
                let u_grouped: f64 = u_entry.iter().sum();
                num += gd.base_beta * 2.0 * (u_members - u_grouped).max(0.0);
                for (ei, e) in gd.entries.iter().enumerate() {
                    num += e.alpha * m_entry[ei] + e.beta * 2.0 * u_entry[ei];
                }
                num / (2.0 * w)
            }
        };
        zeta.push(z.max(0.0));
    }
    if clamped {
        warnings.push(trf!(
            "group damping: member strain-energy shares were clamped (releases / eccentricity / plate-solid shares are approximated, partial)",
            "组阻尼：单元应变能份额经钳制（释放/偏心/板实体份额为近似，partial）"
        ));
    }
    Ok(Some(GroupDampingResult { zeta, warnings }))
}

/// Equivalent Rayleigh coefficients `[alpha, beta]` matching group
/// damping ratios `z1`, `z2` at circular frequencies `w1`, `w2`
/// (direct / nonlinear time history, partial approximation).
/// Falls back to the mean ratio anchored at both frequencies when
/// they nearly coincide.
pub fn equivalent_rayleigh(z1: f64, w1: f64, z2: f64, w2: f64) -> [f64; 2] {
    if !(w1 > 0.0) || !(w2 > 0.0) {
        return [0.0, 0.0];
    }
    // zeta(w) = alpha / (2w) + beta * w / 2.
    let det = (w2 / w1 - w1 / w2) / 4.0;
    if det.abs() < 1e-12 {
        let z = 0.5 * (z1 + z2);
        let s = w1 + w2;
        return [2.0 * z * w1 * w2 / s, 2.0 * z / s];
    }
    // Solve [1/(2w1) w1/2; 1/(2w2) w2/2] [alpha; beta] = [z1; z2].
    let a11 = 1.0 / (2.0 * w1);
    let a12 = w1 / 2.0;
    let a21 = 1.0 / (2.0 * w2);
    let a22 = w2 / 2.0;
    let d = a11 * a22 - a12 * a21;
    let alpha = (z1 * a22 - z2 * a12) / d;
    let beta = (a11 * z2 - a21 * z1) / d;
    [alpha, beta]
}

/// Short ZH/EN description of the active damping source for result
/// summaries (mutual exclusion stated, never silent).
pub fn damping_source_note(gd: &GroupDampingData) -> Option<String> {
    if !gd.enabled {
        return None;
    }
    Some(match gd.kind {
        GroupDampingKind::StrainEnergy => trf!(
            "group damping (strain-energy proportional, {} group(s) + base ζ = {:.4}) — uniform ζ / Rayleigh NOT used (mutual exclusion, no double-counting)",
            "组阻尼（应变能比例，{} 组 + 基础 ζ = {:.4}）——统一 ζ / Rayleigh 不参与（互斥，不重复计量）",
            gd.entries.len(),
            gd.base_zeta
        ),
        GroupDampingKind::MassStiffness => trf!(
            "group damping (element mass & stiffness proportional, {} group(s) + base α = {:.4} / β = {:.6}) — uniform ζ / Rayleigh NOT used (mutual exclusion, no double-counting)",
            "组阻尼（单元质量与刚度比例，{} 组 + 基础 α = {:.4} / β = {:.6}）——统一 ζ / Rayleigh 不参与（互斥，不重复计量）",
            gd.entries.len(),
            gd.base_alpha,
            gd.base_beta
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dynamics::{GroupDampingEntry, GroupDampingKind};
    use crate::edit_model::EditModel;
    use crate::stage::NamedGroup;

    /// Portal frame with both columns in group COL, beam in BEAM.
    fn portal_grouped(kind: GroupDampingKind) -> EditModel {
        let mut m = crate::model::build_portal_edit();
        let ids: Vec<u32> = m.members().iter().map(|x| x.id.0).collect();
        m.edit_loads(|l| {
            l.stage.structure_groups = vec![
                NamedGroup {
                    name: "COL".into(),
                    ids: vec![ids[0], ids[2]],
                },
                NamedGroup {
                    name: "BEAM".into(),
                    ids: vec![ids[1]],
                },
            ];
            l.analysis.group_damping = GroupDampingData {
                enabled: true,
                kind,
                entries: vec![
                    GroupDampingEntry {
                        group: "COL".into(),
                        alpha: 0.0,
                        beta: 0.0,
                        zeta: 0.02,
                    },
                    GroupDampingEntry {
                        group: "BEAM".into(),
                        alpha: 0.0,
                        beta: 0.0,
                        zeta: 0.10,
                    },
                ],
                base_zeta: 0.05,
                base_alpha: 0.0,
                base_beta: 0.0,
            };
        });
        m
    }

    fn modal_of(m: &EditModel) -> (ModalResult, MassInput) {
        let frame = m.to_frame_model().unwrap();
        let solver = structural_analysis::FrameSolver3D::from_model(&frame).unwrap();
        let mass = m.mass_input().unwrap();
        let modal = structural_analysis::modal_analysis_with(
            &solver,
            &mass,
            3,
            structural_analysis::EigenOptions::default(),
        )
        .unwrap();
        (modal, mass)
    }

    #[test]
    fn strain_energy_uniform_group_zeta() {
        // Every member grouped with the same zeta and base zeta:
        // every mode must return exactly that ratio (energy shares
        // sum to the total).
        let mut m = portal_grouped(GroupDampingKind::StrainEnergy);
        m.edit_loads(|l| {
            for e in &mut l.analysis.group_damping.entries {
                e.zeta = 0.07;
            }
            l.analysis.group_damping.base_zeta = 0.07;
        });
        let (modal, mass) = modal_of(&m);
        let r = modal_group_damping(&m, &modal, &mass).unwrap().unwrap();
        assert_eq!(r.zeta.len(), modal.omega.len());
        for z in &r.zeta {
            assert!((z - 0.07).abs() < 1e-9, "zeta {z}");
        }
    }

    #[test]
    fn strain_energy_split_between_bounds() {
        // COL 0.02 / BEAM 0.10: each modal ratio is an energy-weighted
        // mean, strictly between, and mode 1 (sway, column-dominated)
        // sits below the midpoint.
        let m = portal_grouped(GroupDampingKind::StrainEnergy);
        let (modal, mass) = modal_of(&m);
        let r = modal_group_damping(&m, &modal, &mass).unwrap().unwrap();
        for z in &r.zeta {
            assert!(*z >= 0.02 - 1e-12 && *z <= 0.10 + 1e-12, "zeta {z}");
        }
        assert!(r.zeta[0] < 0.06, "mode1 zeta {}", r.zeta[0]);
    }

    #[test]
    fn mass_stiffness_beta_only_matches_rayleigh() {
        // beta-only with the same beta everywhere (entries + base):
        // zeta_i = beta * omega_i / 2 exactly (stiffness shares sum
        // to omega^2), independent of the grouping.
        let beta = 0.001;
        let mut m = portal_grouped(GroupDampingKind::MassStiffness);
        m.edit_loads(|l| {
            for e in &mut l.analysis.group_damping.entries {
                e.beta = beta;
            }
            l.analysis.group_damping.base_beta = beta;
        });
        let (modal, mass) = modal_of(&m);
        let r = modal_group_damping(&m, &modal, &mass).unwrap().unwrap();
        for (z, w) in r.zeta.iter().zip(&modal.omega) {
            let expect = beta * w / 2.0;
            assert!(
                (z - expect).abs() < 1e-9 * expect.max(1.0),
                "z {z} expect {expect}"
            );
        }
    }

    #[test]
    fn unknown_group_and_multi_group() {
        let mut m = portal_grouped(GroupDampingKind::StrainEnergy);
        let (modal, mass) = modal_of(&m);
        m.edit_loads(|l| {
            l.analysis.group_damping.entries.push(GroupDampingEntry {
                group: "NOPE".into(),
                ..Default::default()
            });
        });
        assert!(modal_group_damping(&m, &modal, &mass).is_err());
        // Beam also in COL: first entry (COL) wins + warning, and the
        // result equals COL-only grouping for the beam.
        let mut m2 = portal_grouped(GroupDampingKind::StrainEnergy);
        let beam = m2.members()[1].id.0;
        m2.edit_loads(|l| {
            l.stage.structure_groups[0].ids.push(beam);
        });
        let r = modal_group_damping(&m2, &modal, &mass).unwrap().unwrap();
        assert_eq!(r.warnings.len(), 1);
        assert!(r.zeta[0] < 0.06);
    }

    #[test]
    fn equivalent_rayleigh_round_trip() {
        let (z1, w1, z2, w2) = (0.02, 10.0, 0.08, 40.0);
        let [a, b] = equivalent_rayleigh(z1, w1, z2, w2);
        let at = |w: f64| a / (2.0 * w) + b * w / 2.0;
        assert!((at(w1) - z1).abs() < 1e-12);
        assert!((at(w2) - z2).abs() < 1e-12);
    }
}
