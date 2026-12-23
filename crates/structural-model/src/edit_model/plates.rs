//! Plate elements of the editable model and their conversion to
//! `structural_analysis::ShellElement3D` (GUI-free).

use std::collections::HashMap;

use structural_analysis::{FrameModel3D, ShellElement3D, ShellFormulation};

use super::{DEFAULT_DENSITY, EditError, EditModel, LoadCaseId, NodeId};
use crate::loads::DEFAULT_ALPHA;
use crate::plate::{DEFAULT_THICKNESS, EditPlate, PlateData, PlateKind};

/// Default plate material (same as the default member: steel).
pub const DEFAULT_PLATE_E: f64 = 200e9;
pub const DEFAULT_PLATE_NU: f64 = 0.25;

impl EditModel {
    /// Plate data (elements + pressure loads).
    pub fn plates(&self) -> &PlateData {
        &self.plates
    }

    /// Replace the plate data (validated, undoable through the caller).
    /// B1a reference upkeep: surface-spring definitions lose plates
    /// that no longer exist (empty definitions are dropped), so every
    /// plate-deletion entry point (UI delete, AI delete, wizards
    /// replacing the plate set) cleans up centrally.  Refinement
    /// captures and restores the definitions with child inheritance
    /// around this call.
    pub fn set_plates(&mut self, data: PlateData) -> Result<(), EditError> {
        self.validate_plates(&data)?;
        if data != self.plates {
            let gone: Vec<u32> = self
                .plates
                .plates
                .iter()
                .map(|p| p.id)
                .filter(|id| data.plate(*id).is_none())
                .collect();
            self.plates = data;
            self.boundary.remove_plates(&gone);
            self.loads.remove_plates(&gone);
            self.bump_revision();
        }
        Ok(())
    }

    /// Edit the plate data through a closure (validated).
    pub fn edit_plates(&mut self, f: impl FnOnce(&mut PlateData)) -> Result<(), EditError> {
        let mut d = self.plates.clone();
        f(&mut d);
        self.set_plates(d)
    }

    /// Restore plate data (deserialization; no revision bump).
    pub fn set_plates_parts(&mut self, data: PlateData) {
        self.plates = data;
    }

    /// Check references and values.
    pub fn validate_plates(&self, d: &PlateData) -> Result<(), EditError> {
        let bad = |s: String| Err(EditError::InvalidOperation(s));
        let mut ids = std::collections::HashSet::new();
        for p in &d.plates {
            if !ids.insert(p.id) {
                return bad(format!("duplicate plate number {}", p.id));
            }
            if !(3..=4).contains(&p.nodes.len()) {
                return bad(format!("plate {} must have 3 or 4 nodes", p.id));
            }
            let mut v = p.nodes.clone();
            v.sort_unstable();
            v.dedup();
            if v.len() != p.nodes.len() {
                return bad(format!("plate {} repeats a node", p.id));
            }
            for n in &p.nodes {
                if self.node(NodeId(*n)).is_none() {
                    return bad(format!("plate {}: node {} does not exist", p.id, n));
                }
            }
            if !(p.thickness.is_finite() && p.thickness > 0.0) {
                return bad(format!("plate {}: thickness must be positive", p.id));
            }
            if p.nodes.len() == 3 && p.edge_releases[3] {
                return bad(format!("plate {}: triangle has no edge 4 to release", p.id));
            }
            if let Some(m) = p.material
                && self.material(crate::properties::MaterialId(m)).is_none()
            {
                return bad(format!("plate {}: material {} does not exist", p.id, m));
            }
            if p.id >= d.next_id {
                return bad(format!(
                    "plate {}: number not below the next free number",
                    p.id
                ));
            }
        }
        for l in &d.pressures {
            if !ids.contains(&l.plate) {
                return bad(format!("pressure load on missing plate {}", l.plate));
            }
            if self.load_case(LoadCaseId(l.case)).is_none() {
                return bad(format!("pressure load in missing load case {}", l.case));
            }
            if !l.p.is_finite() {
                return bad("pressure must be finite".into());
            }
        }
        Ok(())
    }

    /// Add a plate on 3 or 4 existing nodes (default thickness / material).
    pub fn add_plate(&mut self, nodes: &[NodeId]) -> Result<u32, EditError> {
        let mut d = self.plates.clone();
        let id = d.alloc_id();
        d.plates.push(EditPlate {
            id,
            nodes: nodes.iter().map(|n| n.0).collect(),
            thickness: DEFAULT_THICKNESS,
            material: None,
            kind: PlateKind::Thin,
            edge_releases: [false; 4],
        });
        self.set_plates(d)?;
        Ok(id)
    }

    /// B3c: set the edge releases of plate `id` (bulk dialog / AI).
    /// Edge `i` runs from node `i` to node `(i + 1) % n`.
    ///
    /// # Errors
    ///
    /// [`EditError::InvalidOperation`] for a missing plate or edge
    /// index 3 on a triangle.
    pub fn set_plate_edge_releases(
        &mut self,
        id: u32,
        releases: [bool; 4],
    ) -> Result<(), EditError> {
        let p = self
            .plates
            .plates
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| EditError::InvalidOperation(format!("plate {id} does not exist")))?;
        if p.nodes.len() == 3 && releases[3] {
            return Err(EditError::InvalidOperation(format!(
                "plate {id}: triangle has no edge 4 to release"
            )));
        }
        if p.edge_releases == releases {
            return Ok(());
        }
        p.edge_releases = releases;
        self.bump_revision();
        Ok(())
    }

    /// Edge releases of plate `id`, if it exists.
    pub fn plate_edge_releases(&self, id: u32) -> Option<[bool; 4]> {
        self.plates.plate(id).map(|p| p.edge_releases)
    }

    /// Material values `(E, ν, ρ)` of a plate.
    pub fn plate_material(&self, p: &EditPlate) -> (f64, f64, f64) {
        match p
            .material
            .and_then(|m| self.material(crate::properties::MaterialId(m)))
        {
            Some(m) => (m.e, m.nu, m.density),
            None => (DEFAULT_PLATE_E, DEFAULT_PLATE_NU, DEFAULT_DENSITY),
        }
    }

    /// Thermal expansion coefficient of a plate (its material's, else
    /// [`DEFAULT_ALPHA`]).
    pub fn plate_alpha(&self, p: &EditPlate) -> f64 {
        p.material
            .and_then(|m| self.material(crate::properties::MaterialId(m)))
            .map(|m| m.alpha)
            .unwrap_or(DEFAULT_ALPHA)
    }

    /// Common in-plane reference for the element local x: global X, or
    /// global Z for plates (nearly) normal to X — so neighbouring elements
    /// share their result axes and nodal averaging is meaningful.
    pub fn plate_local_x(&self, p: &EditPlate) -> Option<[f64; 3]> {
        let pts: Vec<[f64; 3]> = p
            .nodes
            .iter()
            .filter_map(|n| self.node(NodeId(*n)).map(|q| [q.x, q.y, q.z]))
            .collect();
        if pts.len() < 3 {
            return None;
        }
        let a = [
            pts[1][0] - pts[0][0],
            pts[1][1] - pts[0][1],
            pts[1][2] - pts[0][2],
        ];
        let b = [
            pts[2][0] - pts[0][0],
            pts[2][1] - pts[0][1],
            pts[2][2] - pts[0][2],
        ];
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let ln = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if ln < 1e-12 {
            return None;
        }
        Some(if (n[0] / ln).abs() > 0.95 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        })
    }

    /// Add the plates (and their loads of `case`) to a solver model.
    /// Returns the solver shell index of every plate (storage order).
    pub(super) fn add_plates_to_frame_model(
        &self,
        model: &mut FrameModel3D,
        id_to_idx: &HashMap<NodeId, usize>,
        case: LoadCaseId,
        self_weight: Option<[f64; 3]>,
    ) -> Result<(), EditError> {
        let build = |e: structural_analysis::FemError| EditError::FrameModelBuild(format!("{e}"));
        let mut index = HashMap::new();
        for p in &self.plates.plates {
            let (e, nu, rho) = self.plate_material(p);
            let f = match p.kind {
                PlateKind::Thin => ShellFormulation::Thin,
                PlateKind::Thick => ShellFormulation::Thick,
            };
            let idx: Vec<usize> = p
                .nodes
                .iter()
                .map(|n| {
                    id_to_idx
                        .get(&NodeId(*n))
                        .copied()
                        .ok_or(EditError::NodeNotFound(NodeId(*n)))
                })
                .collect::<Result<_, _>>()?;
            let mut el = if idx.len() == 4 {
                ShellElement3D::quad([idx[0], idx[1], idx[2], idx[3]], p.thickness, e, nu, rho, f)
            } else {
                ShellElement3D::tri([idx[0], idx[1], idx[2]], p.thickness, e, nu, rho, f)
            }
            .map_err(build)?;
            if p.has_edge_releases() {
                el = el.with_edge_releases(p.edge_releases).map_err(build)?;
            }
            if let Some(x) = self.plate_local_x(p) {
                // Falls back to edge 1→2 when x is normal to the plate.
                el = el.clone().with_local_x(x).unwrap_or(el);
            }
            let k = model
                .add_shell(el)
                .map_err(|e| EditError::FrameModelBuild(format!("plate {}: {e}", p.id)))?;
            index.insert(p.id, k);
        }
        for l in self.plates.pressures.iter().filter(|l| l.case == case.0) {
            if let Some(&k) = index.get(&l.plate) {
                model
                    .add_shell_pressure(k, l.p, l.dir.solver())
                    .map_err(build)?;
            }
        }
        // L2 temperatures on plates: system temperature (membrane;
        // previously members only — behaviour change, see CHANGELOG),
        // nodal temperatures (corner average, undefined = 0, membrane) and
        // plate thickness temperatures (mean membrane + gradient
        // curvature).  α from the plate material else DEFAULT_ALPHA.
        let sys_dt: f64 = self
            .loads
            .system_temps
            .iter()
            .filter(|t| t.case == case.0)
            .map(|t| t.final_t - t.initial)
            .sum();
        for p in &self.plates.plates {
            let alpha = self.plate_alpha(p);
            let mut dt_mean = sys_dt;
            if !p.nodes.is_empty() {
                let corner_sum: f64 = p
                    .nodes
                    .iter()
                    .map(|n| {
                        self.loads
                            .nodal_temps
                            .iter()
                            .find(|t| t.case == case.0 && t.node == *n)
                            .map_or(0.0, |t| t.dt)
                    })
                    .sum();
                dt_mean += corner_sum / p.nodes.len() as f64;
            }
            let mut dt_through = 0.0;
            for t in self
                .loads
                .plate_temps
                .iter()
                .filter(|t| t.case == case.0 && t.plate == p.id)
            {
                dt_mean += 0.5 * (t.t_top + t.t_bottom);
                dt_through += t.t_top - t.t_bottom;
            }
            let strain = alpha * dt_mean;
            let curv = alpha * dt_through / p.thickness;
            if strain != 0.0 || curv != 0.0 {
                model
                    .add_shell_temperature(index[&p.id], strain, curv)
                    .map_err(build)?;
            }
        }
        if let Some(sw) = self_weight
            && !self.plates.plates.is_empty()
        {
            // L1: factor × direction vector (default -Z x 1) times g.
            model
                .add_shell_self_weight(sw.map(|c| c * self.gravity()))
                .map_err(build)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plate::{PlatePressure, PressureDir};

    /// Simply supported square plate (thin), uniform pressure: centre
    /// deflection 0.00406 q a⁴ / D (Timoshenko & Woinowsky-Krieger,
    /// Table 8) through the whole edit-model path.
    #[test]
    fn ss_square_plate_through_the_edit_model() {
        let (a, n) = (4.0f64, 8usize);
        let t = DEFAULT_THICKNESS;
        let mut m = EditModel::new();
        let mut ids = vec![vec![NodeId(0); n + 1]; n + 1];
        for (i, row) in ids.iter_mut().enumerate() {
            for (j, id) in row.iter_mut().enumerate() {
                // Plate in the X–Y plane (horizontal), normal +Z.
                *id = m
                    .add_node(a * j as f64 / n as f64, a * i as f64 / n as f64, 0.0)
                    .unwrap();
            }
        }
        for i in 0..n {
            for j in 0..n {
                m.add_plate(&[ids[i][j], ids[i][j + 1], ids[i + 1][j + 1], ids[i + 1][j]])
                    .unwrap();
            }
        }
        for (i, row) in ids.iter().enumerate() {
            for (j, &id) in row.iter().enumerate() {
                let edge = i == 0 || j == 0 || i == n || j == n;
                let mut s = crate::edit_model::SupportSpec::free();
                if edge {
                    s.set_dof(structural_analysis::frame3d::Dof3D::Uz, Some(0.0));
                }
                // In-plane / drilling restraints (membrane not loaded).
                s.set_dof(structural_analysis::frame3d::Dof3D::Ux, Some(0.0));
                s.set_dof(structural_analysis::frame3d::Dof3D::Uy, Some(0.0));
                s.set_dof(structural_analysis::frame3d::Dof3D::Rz, Some(0.0));
                m.set_support(id, s).unwrap();
            }
        }
        let q = 10_000.0;
        let case = m.active_case().0;
        m.edit_plates(|d| {
            for p in d.plates.clone() {
                d.pressures.push(PlatePressure {
                    plate: p.id,
                    case,
                    p: -q,
                    dir: PressureDir::GlobalZ,
                });
            }
        })
        .unwrap();
        let r = m.to_frame_model().unwrap().solve().unwrap();
        let centre = m
            .nodes()
            .iter()
            .position(|nd| nd.id == ids[n / 2][n / 2])
            .unwrap();
        let w = -r.displacements[centre * 6 + 2];
        let d = DEFAULT_PLATE_E * t.powi(3) / (12.0 * (1.0 - DEFAULT_PLATE_NU * DEFAULT_PLATE_NU));
        let w_ref = 0.00406 * q * a.powi(4) / d;
        println!(
            "edit-model SS plate 8x8 DKQ: err {:+.3} %",
            100.0 * (w / w_ref - 1.0)
        );
        assert!((w - w_ref).abs() / w_ref < 0.01, "w = {w}, ref {w_ref}");
        assert_eq!(r.shell_results.len(), n * n);
        // Total reaction = load.
        let sum: f64 = (0..m.nodes().len()).map(|i| r.reactions[i * 6 + 2]).sum();
        assert!((sum - q * a * a).abs() < 1e-6 * q * a * a);
    }

    #[test]
    fn plate_self_weight_and_validation() {
        let mut m = EditModel::new();
        let n: Vec<NodeId> = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ]
        .iter()
        .map(|p| m.add_node(p[0], p[1], p[2]).unwrap())
        .collect();
        let pid = m.add_plate(&n).unwrap();
        for id in &n {
            m.set_support(*id, crate::edit_model::SupportSpec::pinned())
                .unwrap();
        }
        let case = m.active_case();
        m.set_case_self_weight(case, true).unwrap();
        let r = m.to_frame_model().unwrap().solve().unwrap();
        let sum: f64 = (0..4).map(|i| r.reactions[i * 6 + 2]).sum();
        let w = DEFAULT_DENSITY * m.gravity() * DEFAULT_THICKNESS * 2.0;
        assert!((sum - w).abs() < 1e-6 * w, "{sum} vs {w}");
        // Project file round trip (plates + pressures) and old files.
        let pcase = m.active_case().0;
        m.edit_plates(|d| {
            d.pressures.push(PlatePressure {
                plate: pid,
                case: pcase,
                p: 5.0,
                dir: PressureDir::LocalZ,
            })
        })
        .unwrap();
        let json = crate::persistence::serialize_project(&m).unwrap();
        let back = crate::persistence::deserialize_project(&json).unwrap();
        assert_eq!(back.plates(), m.plates());
        assert!(
            !crate::persistence::serialize_project(&EditModel::new())
                .unwrap()
                .contains("plates")
        );
        assert!(m.add_plate(&[n[0], n[0], n[1]]).is_err());
        assert!(m.edit_plates(|d| d.plates[0].thickness = 0.0).is_err());
        // Deleting a node removes its plates.
        m.delete_node_cascade(n[0]).unwrap();
        assert!(m.plates().plate(pid).is_none());
    }

    #[test]
    fn plate_edge_releases_round_trip_and_fingerprint() {
        // B3c: setter validation, solver conversion carries the
        // releases, fingerprint changes, old JSON (no field) reads
        // all-rigid.
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(1.0, 0.0, 0.0).unwrap();
        let c = m.add_node(1.0, 1.0, 0.0).unwrap();
        let d = m.add_node(0.0, 1.0, 0.0).unwrap();
        let pid = m.add_plate(&[a, b, c, d]).unwrap();
        let tri = m.add_plate(&[a, b, c]).unwrap();
        assert!(
            m.set_plate_edge_releases(tri, [false, false, false, true])
                .is_err()
        );
        assert!(
            m.set_plate_edge_releases(999, [true, false, false, false])
                .is_err()
        );
        let fp0 = m.fingerprint();
        m.set_plate_edge_releases(pid, [true, false, true, false])
            .unwrap();
        assert_eq!(m.plate_edge_releases(pid), Some([true, false, true, false]));
        assert_ne!(m.fingerprint(), fp0);
        let fm = m.to_frame_model().unwrap();
        assert_eq!(
            fm.shell(0).unwrap().edge_releases(),
            [true, false, true, false]
        );
        assert_eq!(fm.shell(1).unwrap().edge_releases(), [false; 4]);
        // Serde: released plate writes the field, rigid plate omits
        // it, and a payload without the field loads all-rigid.
        let json = serde_json::to_string(m.plates()).unwrap();
        assert!(json.contains("edge_releases"), "{json}");
        let back: crate::plate::PlateData = serde_json::from_str(&json).unwrap();
        assert_eq!(back.plates[0].edge_releases, [true, false, true, false]);
        let old: crate::plate::EditPlate =
            serde_json::from_str(r#"{"id":1,"nodes":[1,2,3,4],"thickness":0.2}"#).unwrap();
        assert_eq!(old.edge_releases, [false; 4]);
        assert_eq!(old.edge_release_label(), "-");
        assert_eq!(back.plates[0].edge_release_label(), "1,3");
    }
}
