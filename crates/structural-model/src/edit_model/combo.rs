//! L2 *Create Load Cases Using Load Combinations*: solidify an
//! Add-type combination into a new load case by copying and scaling
//! every case-tagged load of its (recursively expanded) terms.
//!
//! Only Add combinations can be solidified: Envelope / ABS / SRSS
//! are not load fields, and response-spectrum / moving /
//! construction-stage terms have no static load records — both are
//! rejected with an explanation instead of silently dropping terms.
//! The copy is exact under linear superposition: solving the new
//! case reproduces the combination result component-wise (asserted
//! by the regression test).  Not copied (partial): analysis
//! references to the source cases (loads-to-masses, buckling, P-Δ),
//! construction-stage membership, and design-input case references.

use std::collections::BTreeMap;

use nx_i18n::trf;

use super::{EditError, EditLoadCase, EditModel, LoadCaseId};
use crate::loads::{BeamMomentKind, ComboKind};
use crate::storey::PlaneKind;

fn op(msg: String) -> EditError {
    EditError::InvalidOperation(msg)
}

impl EditModel {
    /// Expand combination `combo` into `(case, total factor)` pairs,
    /// recursively through sub-combinations.  Rejects (with an
    /// explanation) non-Add kinds and RS / moving / CS terms at any
    /// level, empty combinations and missing cases.
    pub fn expand_combination(
        &self,
        combo: LoadCaseId,
    ) -> Result<Vec<(LoadCaseId, f64)>, EditError> {
        let mut factors: BTreeMap<u32, f64> = BTreeMap::new();
        self.expand_into(combo, 1.0, &mut factors, 0)?;
        Ok(factors
            .into_iter()
            .map(|(c, f)| (LoadCaseId(c), f))
            .collect())
    }

    fn expand_into(
        &self,
        combo: LoadCaseId,
        scale: f64,
        factors: &mut BTreeMap<u32, f64>,
        depth: usize,
    ) -> Result<(), EditError> {
        if depth > 64 {
            return Err(op(trf!(
                "load combination nesting is too deep (cycle?)",
                "荷载组合嵌套过深（可能存在循环引用）"
            )));
        }
        let c = self.combination(combo).ok_or_else(|| {
            op(trf!(
                "load combination #{} does not exist",
                "荷载组合 #{} 不存在",
                combo.0
            ))
        })?;
        let kind = self.loads.combo_kind(combo.0);
        if kind != ComboKind::Add {
            return Err(op(trf!(
                "combination \"{}\" is {} type: only Add combinations can be turned into a load case (Envelope / ABS / SRSS are result operations, not load fields)",
                "组合“{}”为 {} 类型：只有 Add（叠加）组合才能生成荷载工况（包络 / ABS / SRSS 是结果运算，不是荷载场）",
                c.name,
                kind.label()
            )));
        }
        if let Some(ext) = self.loads.combo(combo.0)
            && !ext.dyn_terms.is_empty()
        {
            return Err(op(trf!(
                "combination \"{}\" contains response-spectrum / moving-load / construction-stage terms, which have no static load records to copy",
                "组合“{}”含反应谱 / 移动荷载 / 施工阶段项，没有可复制的静力荷载记录",
                c.name
            )));
        }
        let sub: Vec<(u32, f64)> = self
            .loads
            .combo(combo.0)
            .map(|e| e.sub.clone())
            .unwrap_or_default();
        if c.terms.is_empty() && sub.is_empty() {
            return Err(op(trf!(
                "combination \"{}\" has no terms",
                "组合“{}”没有任何组合项",
                c.name
            )));
        }
        for t in &c.terms {
            if self.load_case(t.case).is_none() {
                return Err(op(trf!(
                    "combination \"{}\" references load case #{} which does not exist",
                    "组合“{}”引用的荷载工况 #{} 不存在",
                    c.name,
                    t.case.0
                )));
            }
            if !t.factor.is_finite() {
                return Err(EditError::NonFiniteLoad);
            }
            *factors.entry(t.case.0).or_insert(0.0) += scale * t.factor;
        }
        for (s, f) in sub {
            if !f.is_finite() {
                return Err(EditError::NonFiniteLoad);
            }
            self.expand_into(LoadCaseId(s), scale * f, factors, depth + 1)?;
        }
        Ok(())
    }

    /// Solidify Add combination `combo` into a new load case named
    /// `name` (must be non-empty and not clash with an existing case
    /// name), copying and scaling every case-tagged load.  One
    /// revision bump; the caller's snapshot makes it one undo step.
    /// The new case becomes active.
    pub fn solidify_combination(
        &mut self,
        combo: LoadCaseId,
        name: &str,
    ) -> Result<LoadCaseId, EditError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(op(trf!(
                "load case name must not be empty",
                "荷载工况名称不能为空"
            )));
        }
        if self.load_cases.iter().any(|c| c.name == name) {
            return Err(op(trf!(
                "a load case named \"{name}\" already exists",
                "已存在名为“{name}”的荷载工况"
            )));
        }
        let terms = self.expand_combination(combo)?;
        let factor = |case: u32| -> Option<f64> {
            terms
                .iter()
                .find(|(c, _)| c.0 == case)
                .map(|(_, f)| *f)
                .filter(|f| *f != 0.0)
        };

        // Self-weight: the load is linear in factor × direction, so
        // the sum collapses to one vector (exact).
        let mut sw = [0.0; 3];
        for (case, f) in &terms {
            if let Some(c) = self.load_case(*case)
                && c.self_weight
            {
                let v = c.self_weight_vector();
                for k in 0..3 {
                    sw[k] += f * v[k];
                }
            }
        }
        let sw_len = sw[0].hypot(sw[1]).hypot(sw[2]);

        let id = LoadCaseId(self.next_case_id);
        self.next_case_id += 1;
        self.load_cases.push(EditLoadCase {
            id,
            name: name.to_string(),
            self_weight: sw_len > 1e-15,
            self_weight_factor: if sw_len > 1e-15 { sw_len } else { 1.0 },
            self_weight_dir: if sw_len > 1e-15 {
                sw.map(|c| c / sw_len)
            } else {
                EditLoadCase::DEFAULT_SELF_WEIGHT_DIR
            },
        });
        let new = id.0;

        // Snapshot the source records first (the pushes below must
        // not feed back into the copy).
        let nodal: Vec<_> = self
            .nodal_loads
            .iter()
            .filter_map(|(n, l, c)| factor(c.0).map(|f| (*n, *l, f)))
            .collect();
        for (n, mut l, f) in nodal {
            l.fx *= f;
            l.fy *= f;
            l.fz *= f;
            l.mx *= f;
            l.my *= f;
            l.mz *= f;
            self.nodal_loads.push((n, l, id));
        }
        let uni: Vec<_> = self
            .member_uniform_loads
            .iter()
            .filter_map(|(m, l, c)| factor(c.0).map(|f| (*m, *l, f)))
            .collect();
        for (m, mut l, f) in uni {
            l.qx *= f;
            l.qy *= f;
            l.qz *= f;
            self.member_uniform_loads.push((m, l, id));
        }
        let pts: Vec<_> = self
            .member_point_loads
            .iter()
            .filter_map(|(m, l, c)| factor(c.0).map(|f| (*m, *l, f)))
            .collect();
        for (m, mut l, f) in pts {
            l.fx *= f;
            l.fy *= f;
            l.fz *= f;
            self.member_point_loads.push((m, l, id));
        }

        let l = &mut self.loads;
        let traps: Vec<_> = l
            .trapezoids
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in traps {
            t.case = new;
            t.q1 *= f;
            t.q2 *= f;
            l.trapezoids.push(t);
        }
        // System temperatures merge into one record (effect is
        // final − initial, linear in the factor).
        let sys_dt: f64 = l
            .system_temps
            .iter()
            .filter_map(|t| factor(t.case).map(|f| f * (t.final_t - t.initial)))
            .sum();
        if sys_dt != 0.0 {
            l.system_temps.push(crate::loads::SystemTemperature {
                case: new,
                initial: 0.0,
                final_t: sys_dt,
            });
        }
        let ets: Vec<_> = l
            .element_temps
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in ets {
            t.case = new;
            t.dt *= f;
            l.element_temps.push(t);
        }
        let grads: Vec<_> = l
            .gradients
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in grads {
            t.case = new;
            t.dt_y *= f;
            t.dt_z *= f;
            l.gradients.push(t);
        }
        let sects: Vec<_> = l
            .section_temps
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in sects {
            t.case = new;
            t.t_top *= f;
            t.t_bottom *= f;
            l.section_temps.push(t);
        }
        let pts_t: Vec<_> = l
            .plate_temps
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in pts_t {
            t.case = new;
            t.t_top *= f;
            t.t_bottom *= f;
            l.plate_temps.push(t);
        }
        // Nodal temperatures: one record per node (validation), so
        // merge the scaled contributions per node.
        let mut nodal_dt: BTreeMap<u32, f64> = BTreeMap::new();
        for t in &l.nodal_temps {
            if let Some(f) = factor(t.case) {
                *nodal_dt.entry(t.node).or_insert(0.0) += f * t.dt;
            }
        }
        for (node, dt) in nodal_dt {
            if dt != 0.0 {
                l.nodal_temps.push(crate::loads::NodalTemperature {
                    case: new,
                    node,
                    dt,
                });
            }
        }
        let bfs: Vec<_> = l
            .body_forces
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in bfs {
            t.case = new;
            t.accel = t.accel.map(|a| a * f);
            l.body_forces.push(t);
        }
        let moms: Vec<_> = l
            .moment_loads
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in moms {
            t.case = new;
            t.kind = match t.kind {
                BeamMomentKind::Point { xi, m } => BeamMomentKind::Point { xi, m: m * f },
                BeamMomentKind::Distributed { xi1, xi2, m1, m2 } => BeamMomentKind::Distributed {
                    xi1,
                    xi2,
                    m1: m1 * f,
                    m2: m2 * f,
                },
            };
            l.moment_loads.push(t);
        }
        let settles: Vec<_> = l
            .settlements
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in settles {
            t.case = new;
            t.disp = t.disp.map(|d| d.map(|v| v * f));
            l.settlements.push(t);
        }
        let pres: Vec<_> = l
            .cable
            .pretensions
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in pres {
            t.case = new;
            t.force *= f;
            l.cable.pretensions.push(t);
        }

        // Storey loads.
        let st = &mut l.storey;
        let planes: Vec<_> = st
            .plane_loads
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in planes {
            t.id = st.next_plane_load_id();
            t.name = format!("{} ({name})", t.name);
            t.case = new;
            match t.kind {
                PlaneKind::Uniform | PlaneKind::Trapezoidal => {
                    t.p0 *= f;
                    t.p1 *= f;
                }
                // Pressure is linear in ρ / Ka (surcharge sits inside
                // the Ka bracket), so scaling them scales the field.
                PlaneKind::Hydrostatic => t.rho *= f,
                PlaneKind::Earth => t.ka *= f,
            }
            st.plane_loads.push(t);
        }
        let tgs: Vec<_> = st
            .temp_groups
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in tgs {
            t.id = st.next_temp_group_id();
            t.name = format!("{} ({name})", t.name);
            t.case = new;
            t.dt *= f;
            t.dt_grad *= f;
            st.temp_groups.push(t);
        }
        let sgs: Vec<_> = st
            .settlement_groups
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in sgs {
            t.id = st.next_settlement_group_id();
            t.name = format!("{} ({name})", t.name);
            t.case = new;
            t.disp = t.disp.map(|d| d.map(|v| v * f));
            st.settlement_groups.push(t);
        }
        // Floor loads: dead and live parts may come from different
        // cases; one merged type per assignment keeps the
        // distribution identical (exact).
        let floors: Vec<_> = st
            .floor_loads
            .iter()
            .filter_map(|a| {
                let fd = factor(a.dead_case).unwrap_or(0.0);
                let fl = factor(a.live_case).unwrap_or(0.0);
                (fd != 0.0 || fl != 0.0).then(|| (a.clone(), fd, fl))
            })
            .collect();
        for (mut a, fd, fl) in floors {
            let Some(ty) = st.floor_types.iter().find(|t| t.id == a.type_id).cloned() else {
                continue;
            };
            let type_id = st.next_floor_type_id();
            st.floor_types.push(crate::storey::FloorLoadType {
                id: type_id,
                name: format!("{} ({name})", ty.name),
                use_category: ty.use_category,
                dead: fd * ty.dead + fl * ty.live,
                live: 0.0,
            });
            a.id = st.next_floor_load_id();
            a.type_id = type_id;
            a.dead_case = new;
            a.live_case = new;
            st.floor_loads.push(a);
        }

        // Plate / solid pressures.
        let pp: Vec<_> = self
            .plates
            .pressures
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (*t, f)))
            .collect();
        for (mut t, f) in pp {
            t.case = new;
            t.p *= f;
            self.plates.pressures.push(t);
        }
        let sp: Vec<_> = self
            .solids
            .pressures
            .iter()
            .filter_map(|t| factor(t.case).map(|f| (t.clone(), f)))
            .collect();
        for (mut t, f) in sp {
            t.case = new;
            t.p *= f;
            self.solids.pressures.push(t);
        }

        self.active_case = id;
        self.bump_revision();
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit_model::{
        ComboTerm, MemberPointLoad3D, MemberUniformLoad3D, NodalLoadSpec, SupportSpec,
    };
    use crate::loads::*;
    use crate::plate::PlatePressure;
    use crate::storey::{
        FloorDistribution, FloorLoadAssign, FloorLoadType, FloorPart, PlaneKind, PlaneLoad,
        SettlementGroup, TempGroup,
    };
    use structural_analysis::{Dof3D, FrameSolver3D};

    fn solve(m: &EditModel, case: LoadCaseId) -> structural_analysis::FrameAnalysisResult3D {
        FrameSolver3D::from_model(&m.to_frame_model_for_case(case).unwrap())
            .unwrap()
            .solve()
            .unwrap()
    }

    /// Frame + plate model with loads of (almost) every case-tagged
    /// class in DL (0) and LL (1).
    fn model() -> (EditModel, LoadCaseId, LoadCaseId) {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(4.0, 0.0, 0.0).unwrap();
        let c = m.add_node(4.0, 0.0, 3.0).unwrap();
        let d = m.add_node(0.0, 0.0, 3.0).unwrap();
        let e = m.add_node(0.0, 3.0, 0.0).unwrap();
        let f = m.add_node(4.0, 3.0, 0.0).unwrap();
        let g = m.add_node(4.0, 3.0, 3.0).unwrap();
        let h = m.add_node(0.0, 3.0, 3.0).unwrap();
        let col1 = m.add_member(a, d).unwrap();
        m.add_member(b, c).unwrap();
        let beam = m.add_member(d, c).unwrap();
        m.add_member(e, h).unwrap();
        m.add_member(f, g).unwrap();
        m.add_member(h, g).unwrap();
        m.add_member(d, h).unwrap();
        m.add_member(c, g).unwrap();
        let plate = m.add_plate(&[e, f, g, h]).unwrap();
        for n in [a, b, e, f] {
            m.set_support(n, SupportSpec::fixed()).unwrap();
        }
        let dl = LoadCaseId(0);
        let ll = m.add_load_case("LL").unwrap();
        m.set_case_self_weight(dl, true).unwrap();
        m.set_active_case(dl).unwrap();
        m.set_nodal_load(
            c,
            NodalLoadSpec {
                fx: 5_000.0,
                fy: 0.0,
                fz: -8_000.0,
                mx: 0.0,
                my: 1_000.0,
                mz: 0.0,
            },
        )
        .unwrap();
        m.set_member_uniform_load(beam, MemberUniformLoad3D::new(0.0, 0.0, -6_000.0))
            .unwrap();
        m.set_active_case(ll).unwrap();
        m.add_member_point_load(beam, MemberPointLoad3D::new(0.4, 0.0, 0.0, -12_000.0))
            .unwrap();
        m.edit_plates(|pd| {
            pd.pressures.push(PlatePressure {
                plate,
                case: dl.0,
                p: 2_000.0,
                dir: Default::default(),
            })
        })
        .unwrap();
        m.edit_loads(|l| {
            l.system_temps.push(SystemTemperature {
                case: dl.0,
                initial: 10.0,
                final_t: 25.0,
            });
            l.trapezoids.push(TrapezoidLoad {
                case: ll.0,
                member: beam.0,
                dir: LoadDir::GlobalZ,
                xi1: 0.1,
                xi2: 0.9,
                q1: -3_000.0,
                q2: -1_000.0,
                projected: false,
            });
            l.element_temps.push(ElementTemperature {
                case: ll.0,
                member: col1.0,
                dt: 12.0,
            });
            l.gradients.push(TemperatureGradient {
                case: dl.0,
                member: beam.0,
                dt_y: 0.0,
                h_y: 0.3,
                dt_z: 8.0,
                h_z: 0.4,
            });
            l.section_temps.push(BeamSectionTemperature {
                case: ll.0,
                member: beam.0,
                dir: 2,
                h: 0.4,
                t_top: 18.0,
                t_bottom: 6.0,
            });
            l.plate_temps.push(PlateTemperature {
                case: ll.0,
                plate,
                t_top: 22.0,
                t_bottom: 10.0,
            });
            l.nodal_temps.push(NodalTemperature {
                case: ll.0,
                node: c.0,
                dt: 15.0,
            });
            l.nodal_temps.push(NodalTemperature {
                case: dl.0,
                node: c.0,
                dt: 5.0,
            });
            l.masses.push(NodalMass {
                node: g.0,
                m: [2_000.0, 2_000.0, 2_000.0, 0.0, 0.0, 0.0],
            });
            l.body_forces.push(NodalBodyForce {
                case: ll.0,
                nodes: Vec::new(),
                accel: [0.5, 0.0, -2.0],
            });
            l.moment_loads.push(BeamMomentLoad {
                case: ll.0,
                member: beam.0,
                dir: LoadDir::LocalY,
                kind: BeamMomentKind::Point {
                    xi: 0.3,
                    m: 9_000.0,
                },
            });
            l.moment_loads.push(BeamMomentLoad {
                case: dl.0,
                member: beam.0,
                dir: LoadDir::GlobalY,
                kind: BeamMomentKind::Distributed {
                    xi1: 0.0,
                    xi2: 1.0,
                    m1: 800.0,
                    m2: -400.0,
                },
            });
            l.settlements.push(SpecifiedDisplacement {
                case: ll.0,
                node: a.0,
                disp: [None, None, Some(-0.01), None, None, None],
            });
            l.cable.pretensions.push(crate::cable::PretensionLoad {
                case: dl.0,
                member: beam.0,
                force: 50_000.0,
            });
            let st = &mut l.storey;
            st.floor_types = FloorLoadType::presets();
            st.floor_loads.push(FloorLoadAssign {
                id: 1,
                type_id: 1,
                storey: None,
                rect: [0.0, 0.0, 4.0, 3.0],
                z: 3.0,
                distribution: FloorDistribution::Tributary,
                dead_case: dl.0,
                live_case: ll.0,
                part: FloorPart::Both,
            });
            let mut pl = PlaneLoad::new(1, ll.0);
            pl.kind = PlaneKind::Hydrostatic;
            pl.plates = vec![plate];
            pl.surface_z = 3.0;
            st.plane_loads.push(pl);
            let mut pl2 = PlaneLoad::new(2, dl.0);
            pl2.kind = PlaneKind::Earth;
            pl2.plates = vec![plate];
            pl2.surface_z = 3.0;
            pl2.surcharge = 5_000.0;
            st.plane_loads.push(pl2);
            st.temp_groups.push(TempGroup {
                id: 1,
                name: "TG".into(),
                case: ll.0,
                members: vec![col1.0],
                dt: 6.0,
                dt_grad: 4.0,
                h: 0.4,
            });
            st.settlement_groups.push(SettlementGroup {
                id: 1,
                name: "SG".into(),
                case: dl.0,
                nodes: vec![b.0],
                disp: [None, None, Some(-0.005), None, None, None],
            });
        })
        .unwrap();
        (m, dl, ll)
    }

    #[test]
    fn solidified_case_reproduces_combination() {
        let (mut m, dl, ll) = model();
        let combo = m.add_load_combination("ULS").unwrap();
        m.set_combination_terms(
            combo,
            vec![
                ComboTerm {
                    case: dl,
                    factor: 1.4,
                },
                ComboTerm {
                    case: ll,
                    factor: -0.5,
                },
            ],
        )
        .unwrap();
        let r_dl = solve(&m, dl);
        let r_ll = solve(&m, ll);
        let new = m.solidify_combination(combo, "ULS-case").unwrap();
        assert_eq!(m.active_case(), new);
        let r = solve(&m, new);
        let scale = r
            .displacements
            .iter()
            .map(|u| u.abs())
            .fold(0.0f64, f64::max)
            .max(1e-12);
        for (i, u) in r.displacements.iter().enumerate() {
            let want = 1.4 * r_dl.displacements[i] - 0.5 * r_ll.displacements[i];
            assert!(
                (u - want).abs() < 1e-9 * scale + 1e-14,
                "u{i} {u} vs {want}"
            );
        }
        for n in 0..m.nodes().len() {
            for dof in Dof3D::ALL {
                let want =
                    1.4 * r_dl.reaction(n, dof).unwrap() - 0.5 * r_ll.reaction(n, dof).unwrap();
                let got = r.reaction(n, dof).unwrap();
                assert!(
                    (got - want).abs() < 1e-6 * want.abs().max(1.0),
                    "R{n} {dof:?} {got} vs {want}"
                );
            }
        }
        for mi in 0..m.members().len() {
            let f = r.member_end_forces(mi).unwrap();
            let fa = r_dl.member_end_forces(mi).unwrap();
            let fb = r_ll.member_end_forces(mi).unwrap();
            for k in 0..12 {
                let want = 1.4 * fa[k] - 0.5 * fb[k];
                assert!(
                    (f[k] - want).abs() < 1e-6 * want.abs().max(1.0),
                    "member {mi} f{k} {} vs {want}",
                    f[k]
                );
            }
        }
        let c = r.shell_results[0].at_centroid.resultants;
        let ca = r_dl.shell_results[0].at_centroid.resultants;
        let cb = r_ll.shell_results[0].at_centroid.resultants;
        for (got, want) in [
            (c.nx, 1.4 * ca.nx - 0.5 * cb.nx),
            (c.ny, 1.4 * ca.ny - 0.5 * cb.ny),
            (c.mx, 1.4 * ca.mx - 0.5 * cb.mx),
            (c.my, 1.4 * ca.my - 0.5 * cb.my),
        ] {
            assert!(
                (got - want).abs() < 1e-6 * want.abs().max(1.0),
                "{got} vs {want}"
            );
        }
        // Name clash / empty name rejected.
        assert!(m.solidify_combination(combo, "ULS-case").is_err());
        assert!(m.solidify_combination(combo, "  ").is_err());
    }

    #[test]
    fn solidify_rejects_non_add_and_dyn_terms() {
        let (mut m, dl, ll) = model();
        let combo = m.add_load_combination("ENV").unwrap();
        m.set_combination_terms(
            combo,
            vec![
                ComboTerm {
                    case: dl,
                    factor: 1.0,
                },
                ComboTerm {
                    case: ll,
                    factor: 1.0,
                },
            ],
        )
        .unwrap();
        m.edit_loads(|l| {
            l.combos.push(ComboExt {
                combo: combo.0,
                kind: ComboKind::EnvelopeMax,
                sub: Vec::new(),
                dyn_terms: Vec::new(),
            })
        })
        .unwrap();
        let err = m.solidify_combination(combo, "X").unwrap_err().message();
        assert!(err.contains("Envelope"), "{err}");
        // Sub-combination expansion: ULS2 = 2*ENV2 where ENV2 is Add.
        let inner = m.add_load_combination("IN").unwrap();
        m.set_combination_terms(
            inner,
            vec![ComboTerm {
                case: dl,
                factor: 1.2,
            }],
        )
        .unwrap();
        let outer = m.add_load_combination("OUT").unwrap();
        m.set_combination_terms(
            outer,
            vec![ComboTerm {
                case: ll,
                factor: 0.5,
            }],
        )
        .unwrap();
        m.edit_loads(|l| {
            l.combos.push(ComboExt {
                combo: outer.0,
                kind: ComboKind::Add,
                sub: vec![(inner.0, 2.0)],
                dyn_terms: Vec::new(),
            })
        })
        .unwrap();
        let terms = m.expand_combination(outer).unwrap();
        assert_eq!(terms.len(), 2);
        assert!((terms[0].1 - 2.4).abs() < 1e-12, "{terms:?}");
        assert!((terms[1].1 - 0.5).abs() < 1e-12, "{terms:?}");
        // Empty combination rejected.
        let empty = m.add_load_combination("EMPTY").unwrap();
        assert!(m.solidify_combination(empty, "Y").is_err());
    }
}
