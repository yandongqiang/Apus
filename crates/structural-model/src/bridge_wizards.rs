//! Bridge wizards (roadmap round 2, 2026-12): parametric PSC box-girder
//! and steel–concrete composite girder generators plus the persisted
//! wizard inputs.
//!
//! The generators build a complete, immediately solvable [`EditModel`]:
//! geometry, materials/sections, bearings (or integral piers), self
//! weight / superimposed dead load, traffic lanes + moving-load cases,
//! construction stages (span-by-span, balanced cantilever or full-span
//! for PSC; steel erection → deck cast zones → superimposed → long term
//! for composite) and the design-panel data (PSC design members/rebar/
//! D60 combinations, composite section definitions/assignments/stage
//! roles).  Everything the wizard invents is an editable input with a
//! labelled default; the generated model is ordinary model data the user
//! can keep editing in the existing dialogs.
//!
//! Honest limits (partial): straight, non-skew bridges only; the PSC
//! girder is a single spine beam (no transverse grillage), diaphragms are
//! thickened-section segments, tendon templates are span/continuity/
//! straight/cantilever bundles (no per-web layout), cantilever erection
//! needs integral piers (temporary fixity at bearings is not modelled);
//! the composite deck is a longitudinal/transverse beam grillage offset
//! above the steel girders (the stage solver has no shell activation),
//! and composite design role forces come from the completed model.

use std::collections::HashMap;

use nx_i18n::trf;
use serde::{Deserialize, Serialize};

use crate::boundary::RigidLink;
use crate::composite_design::{CompositeAssign, CompositeData, CompositeSectionDef};
use crate::edit_model::{
    ComboTerm, EditModel, LoadCaseId, MemberId, MemberUniformLoad3D, NodeId, SupportSpec,
};
use crate::loads::{ComboExt, ComboKind};
use crate::moving::{
    DynSource, DynTerm, JtgClass, LaneDirection, MovingLoadCase, TrafficLane, Vehicle, VehicleKind,
};
use crate::prestress_data::{ProfileCurve, TdMaterial, TendonProfileDef, TendonProperty};
use crate::properties::{
    MaterialProp, PscKind, PscParams, SectionId, SectionShape, UserShape, material_db_lookup,
};
use crate::psc_design::{DesignMaterial, SectionRebar};
use crate::stage::{GroupActivation, LoadGroup, NamedGroup, StageDef};

fn err<T>(s: String) -> Result<T, String> {
    Err(s)
}

fn pos(name: &str, v: f64) -> Result<(), String> {
    if v.is_finite() && v > 0.0 {
        Ok(())
    } else {
        err(trf!("{name} must be positive", "{name} 必须为正值"))
    }
}

fn nonneg(name: &str, v: f64) -> Result<(), String> {
    if v.is_finite() && v >= 0.0 {
        Ok(())
    } else {
        err(trf!("{name} must be ≥ 0", "{name} 必须 ≥ 0"))
    }
}

fn frac(name: &str, v: f64, lo: f64, hi: f64) -> Result<(), String> {
    if v.is_finite() && v >= lo && v <= hi {
        Ok(())
    } else {
        err(trf!(
            "{name} must be within [{lo}, {hi}]",
            "{name} 必须在 [{lo}, {hi}] 内"
        ))
    }
}

fn check_spans(spans: &[f64]) -> Result<(), String> {
    if spans.is_empty() || spans.len() > 12 {
        return err(trf!(
            "span list must have 1–12 spans",
            "跨径列表须为 1–12 跨"
        ));
    }
    for (i, s) in spans.iter().enumerate() {
        if !(s.is_finite() && *s >= 3.0 && *s <= 300.0) {
            return err(trf!(
                "span {} must be within [3, 300] m",
                "第 {} 跨须在 [3, 300] m 内",
                i + 1
            ));
        }
    }
    Ok(())
}

/// Counts shown in the wizard preview before generating.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WizardSummary {
    pub nodes: usize,
    pub members: usize,
    pub sections: usize,
    pub materials: usize,
    pub supports: usize,
    pub tendons: usize,
    pub stages: usize,
    pub lanes: usize,
    pub load_cases: usize,
    pub combinations: usize,
    pub total_length: f64,
    pub warnings: Vec<String>,
}

impl WizardSummary {
    fn of(model: &EditModel, total_length: f64, warnings: Vec<String>) -> Self {
        Self {
            nodes: model.nodes().len(),
            members: model.members().len(),
            sections: model.sections().len(),
            materials: model.materials().len(),
            supports: model.supports().len(),
            tendons: model.construction().tendons.profiles.len(),
            stages: model.construction().stages.len(),
            lanes: model.loads().moving.lanes.len(),
            load_cases: model.load_cases().len(),
            combinations: model.combinations().len(),
            total_length,
            warnings,
        }
    }
}

/// A generated bridge model plus the metadata the GUI / precamber need.
pub struct GeneratedBridge {
    pub model: EditModel,
    pub summary: WizardSummary,
    /// Longitudinal girder lines (node ids in station order); PSC has one
    /// spine line, composite one per steel girder.
    pub girder_lines: Vec<Vec<u32>>,
    /// Support stations along the bridge (m from the start).
    pub support_stations: Vec<f64>,
}

/// Persisted wizard inputs + generated-line metadata (project file).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeWizardData {
    /// `"psc"` / `"composite"` / `""` (never generated by a wizard).
    pub kind: String,
    pub psc: PscBoxWizardInput,
    pub composite: CompositeWizardInput,
    #[serde(default)]
    pub rc_slab: RcSlabWizardInput,
    #[serde(default)]
    pub rc_frame_box: RcFrameBoxWizardInput,
    /// 0.18a wizard-foundation ownership records (one per wizard
    /// kind that generated into this model).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ownership: Vec<crate::wizard_foundation::WizardOwnership>,
    pub girder_lines: Vec<Vec<u32>>,
    pub support_stations: Vec<f64>,
}

impl BridgeWizardData {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

// ── Shared station layout ────────────────────────────────────────────────

struct Station {
    x: f64,
    span: usize,
    support: Option<usize>,
}

/// Stations along the bridge: regular segment division per span plus
/// extra stations (diaphragms, tendon ends, bracing lines).
fn stations(spans: &[f64], segment_length: f64, min_div: u32, extra: &[f64]) -> Vec<Station> {
    let mut xs: Vec<(f64, usize, Option<usize>)> = Vec::new();
    let mut x0 = 0.0;
    for (si, &l) in spans.iter().enumerate() {
        let n = ((l / segment_length).ceil() as u32).max(min_div.max(1)) as usize;
        for k in 0..=n {
            if si > 0 && k == 0 {
                continue;
            }
            let x = x0 + l * k as f64 / n as f64;
            let support = if k == 0 {
                Some(si)
            } else if k == n {
                Some(si + 1)
            } else {
                None
            };
            xs.push((x, si, support));
        }
        x0 += l;
    }
    let total = x0;
    for &x in extra {
        if x > 1e-9 && x < total - 1e-9 {
            // Span containing x.
            let mut acc = 0.0;
            let mut span = spans.len() - 1;
            for (si, &l) in spans.iter().enumerate() {
                if x <= acc + l + 1e-9 {
                    span = si;
                    break;
                }
                acc += l;
            }
            xs.push((x, span, None));
        }
    }
    xs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let mut out: Vec<Station> = Vec::new();
    for (x, span, support) in xs {
        if let Some(last) = out.last_mut() {
            if (last.x - x).abs() < 1e-6 {
                if support.is_some() {
                    last.support = support;
                    last.span = span;
                }
                continue;
            }
        }
        out.push(Station { x, span, support });
    }
    out
}

fn support_xs(spans: &[f64]) -> Vec<f64> {
    let mut v = vec![0.0];
    let mut x = 0.0;
    for &l in spans {
        x += l;
        v.push(x);
    }
    v
}

/// Bearing support: vertical + transverse + torsional restraint; the
/// fixed bearing also restrains longitudinal movement.
fn bearing(fixed_longitudinal: bool) -> SupportSpec {
    SupportSpec::custom([
        fixed_longitudinal.then_some(0.0),
        Some(0.0),
        Some(0.0),
        Some(0.0),
        None,
        None,
    ])
}

/// Traffic lanes on explicit member chains with eccentricities, plus the
/// JTG lane/truck vehicles and one moving case per vehicle.
fn add_moving(
    model: &mut EditModel,
    lanes: Vec<(Vec<u32>, f64)>,
    lane_width: f64,
    class_ii: bool,
) -> Result<(), String> {
    let class = if class_ii { JtgClass::II } else { JtgClass::I };
    model
        .edit_loads(|l| {
            let mv = &mut l.moving;
            for (i, (members, ecc)) in lanes.into_iter().enumerate() {
                mv.lanes.push(TrafficLane {
                    id: (i + 1) as u32,
                    name: format!("Lane {}", i + 1),
                    members,
                    eccentricity: ecc,
                    width: lane_width,
                    direction: LaneDirection::Both,
                    subdivisions: 4,
                });
            }
            mv.vehicles.push(Vehicle {
                id: 1,
                name: if class_ii {
                    "CH-CD (Class II)".into()
                } else {
                    "CH-CD (Class I)".into()
                },
                kind: VehicleKind::JtgLane { class },
                wheel_track: 1.8,
            });
            mv.vehicles.push(Vehicle {
                id: 2,
                name: "CH-CL (550 kN)".into(),
                kind: VehicleKind::JtgTruck,
                wheel_track: 1.8,
            });
            let lane_ids: Vec<u32> = mv.lanes.iter().map(|x| x.id).collect();
            for (id, name, vehicle) in [(1u32, "MV-Lane", 1u32), (2, "MV-Truck", 2)] {
                mv.cases.push(MovingLoadCase {
                    id,
                    name: name.into(),
                    vehicle,
                    lanes: lane_ids.clone(),
                    min_lanes: 1,
                    max_lanes: lane_ids.len() as u32,
                    scale: 1.0,
                    span: 0.0,
                    lane_factors: true,
                    surface_lanes: Vec::new(),
                    vehicle_class: None,
                });
            }
            l.analysis.eigen = Some(crate::dynamics::EigenControl {
                n_modes: 6,
                ..Default::default()
            });
        })
        .map_err(|e| e.message())
}

fn lane_eccentricities(count: u32, width: f64) -> Vec<f64> {
    // Centred lanes; eccentricity sign convention: positive = -Y side for
    // a lane along +X, so lane 1 (left, +Y) gets a negative value.  The
    // envelope is symmetric, the sign only matters for torsion display.
    (0..count)
        .map(|i| -((i as f64) - (count as f64 - 1.0) / 2.0) * width)
        .collect()
}

// ── PSC box girder wizard ────────────────────────────────────────────────

/// PSC construction method (stage auto-generation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PscConstruction {
    /// Cast/stressed span by span, then continuity tendons.
    #[default]
    SpanBySpan,
    /// Balanced cantilever from integral piers, then closures.
    Cantilever,
    /// Whole girder cast in one stage.
    FullSpan,
}

impl PscConstruction {
    pub const ALL: [PscConstruction; 3] = [
        PscConstruction::SpanBySpan,
        PscConstruction::Cantilever,
        PscConstruction::FullSpan,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            PscConstruction::SpanBySpan => "Span by span",
            PscConstruction::Cantilever => "Balanced cantilever",
            PscConstruction::FullSpan => "Full span (one cast)",
        }
    }
}

/// PSC box girder wizard inputs (SI: m, kN/m where noted).  Defaults are
/// a 30+40+30 m single-cell highway box — wizard defaults, not code
/// values; every field is editable in the dialog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PscBoxWizardInput {
    pub spans: Vec<f64>,
    pub segment_length: f64,
    pub min_divisions: u32,
    pub cells: u32,
    pub depth_mid: f64,
    pub depth_pier: f64,
    /// Haunch length as a fraction of the adjacent span (from piers).
    pub haunch_fraction: f64,
    pub haunch_exponent: f64,
    pub top_width: f64,
    pub bottom_width: f64,
    pub top_thickness: f64,
    pub bottom_thickness: f64,
    pub bottom_thickness_pier: f64,
    pub web_thickness: f64,
    pub web_thickness_pier: f64,
    pub cantilever_tip: f64,
    pub section_haunch: f64,
    pub diaphragm_at_supports: bool,
    /// Intermediate diaphragm spacing (m); 0 = none.
    pub diaphragm_spacing: f64,
    /// Web/bottom thickening factor on diaphragm segments.
    pub diaphragm_factor: f64,
    /// Concrete class fcu,k (MPa), JTG 3362 material database.
    pub concrete_grade: f64,
    pub integral_piers: bool,
    pub pier_height: f64,
    pub pier_width: f64,
    pub pier_thickness: f64,
    /// Fixed-bearing support index; -1 = middle support.
    pub fixed_support: i32,
    /// Superimposed dead load (kN/m).
    pub sidl_kn_m: f64,
    pub lane_count: u32,
    pub lane_width: f64,
    pub class_ii: bool,
    pub construction: PscConstruction,
    /// Tendon bundles per span (parabolic draped) / strands per bundle.
    pub span_bundles: u32,
    pub span_strands: u32,
    /// Straight bottom tendons per span (bundles; same strand count).
    pub straight_bundles: u32,
    /// Continuity tendon bundles over each interior pier.
    pub continuity_bundles: u32,
    pub continuity_strands: u32,
    /// Continuity tendon length each side, fraction of the shorter span.
    pub continuity_fraction: f64,
    /// Tendon centroid cover from the nearer face (m).
    pub tendon_cover: f64,
    /// Anchorage eccentricity at span ends (m, + up).
    pub anchor_eccentricity: f64,
    pub con_ratio: f64,
    pub stage_duration: f64,
    pub concrete_age: f64,
    pub long_term_days: f64,
    pub rh: f64,
    /// Default ordinary reinforcement for PSC design (mm², stirrup legs).
    pub top_as: f64,
    pub bottom_as: f64,
    pub asv: f64,
    pub sv: f64,
}

impl Default for PscBoxWizardInput {
    fn default() -> Self {
        Self {
            spans: vec![30.0, 40.0, 30.0],
            segment_length: 2.5,
            min_divisions: 8,
            cells: 1,
            depth_mid: 2.2,
            depth_pier: 3.2,
            haunch_fraction: 0.25,
            haunch_exponent: 2.0,
            top_width: 12.0,
            bottom_width: 6.5,
            top_thickness: 0.28,
            bottom_thickness: 0.25,
            bottom_thickness_pier: 0.45,
            web_thickness: 0.45,
            web_thickness_pier: 0.65,
            cantilever_tip: 0.20,
            section_haunch: 0.30,
            diaphragm_at_supports: true,
            diaphragm_spacing: 0.0,
            diaphragm_factor: 2.0,
            concrete_grade: 50.0,
            integral_piers: false,
            pier_height: 8.0,
            pier_width: 5.0,
            pier_thickness: 1.6,
            fixed_support: -1,
            sidl_kn_m: 45.0,
            lane_count: 2,
            lane_width: 3.5,
            class_ii: false,
            construction: PscConstruction::SpanBySpan,
            span_bundles: 4,
            span_strands: 19,
            straight_bundles: 0,
            continuity_bundles: 4,
            continuity_strands: 15,
            continuity_fraction: 0.30,
            tendon_cover: 0.25,
            anchor_eccentricity: 0.0,
            con_ratio: 0.72,
            stage_duration: 14.0,
            concrete_age: 7.0,
            long_term_days: 3650.0,
            rh: 80.0,
            top_as: 24_000.0,
            bottom_as: 14_000.0,
            asv: 4.0 * 201.1,
            sv: 150.0,
        }
    }
}

impl PscBoxWizardInput {
    pub fn validate(&self) -> Result<(), String> {
        check_spans(&self.spans)?;
        pos("segment length", self.segment_length)?;
        if self.min_divisions == 0 || self.min_divisions > 200 {
            return err(trf!(
                "minimum divisions per span must be within [1, 200]",
                "每跨最小划分须在 [1, 200] 内"
            ));
        }
        if self.cells == 0 || self.cells > 6 {
            return err(trf!("cells must be within [1, 6]", "箱室数须在 [1, 6] 内"));
        }
        for (n, v) in [
            ("midspan depth", self.depth_mid),
            ("pier depth", self.depth_pier),
            ("top width", self.top_width),
            ("bottom width", self.bottom_width),
            ("top slab thickness", self.top_thickness),
            ("bottom slab thickness", self.bottom_thickness),
            ("pier bottom slab thickness", self.bottom_thickness_pier),
            ("web thickness", self.web_thickness),
            ("pier web thickness", self.web_thickness_pier),
            ("pier height", self.pier_height),
            ("pier width", self.pier_width),
            ("pier thickness", self.pier_thickness),
            ("lane width", self.lane_width),
            ("stage duration", self.stage_duration),
            ("concrete age", self.concrete_age),
            ("long-term duration", self.long_term_days),
            ("stirrup spacing", self.sv),
        ] {
            pos(n, v)?;
        }
        for (n, v) in [
            ("cantilever tip thickness", self.cantilever_tip),
            ("section haunch", self.section_haunch),
            ("diaphragm spacing", self.diaphragm_spacing),
            ("superimposed dead load", self.sidl_kn_m),
            ("top reinforcement", self.top_as),
            ("bottom reinforcement", self.bottom_as),
            ("stirrup area", self.asv),
        ] {
            nonneg(n, v)?;
        }
        frac("haunch fraction", self.haunch_fraction, 0.0, 0.5)?;
        pos("haunch exponent", self.haunch_exponent)?;
        frac("diaphragm factor", self.diaphragm_factor, 1.0, 5.0)?;
        frac("continuity fraction", self.continuity_fraction, 0.05, 0.5)?;
        frac("tendon cover", self.tendon_cover, 0.05, 1.0)?;
        if !self.anchor_eccentricity.is_finite() {
            return err(trf!(
                "anchorage eccentricity must be finite",
                "锚固偏心距必须为有限值"
            ));
        }
        frac("jacking ratio", self.con_ratio, 0.3, 0.75)?;
        frac("relative humidity", self.rh, 30.0, 99.0)?;
        if self.lane_count == 0 || self.lane_count > 8 {
            return err(trf!(
                "lane count must be within [1, 8]",
                "车道数须在 [1, 8] 内"
            ));
        }
        if self.lane_count as f64 * self.lane_width > self.top_width {
            return err(trf!(
                "lanes ({} × {} m) exceed the deck width {} m",
                "车道（{} × {} m）超出桥面宽度 {} m",
                self.lane_count,
                self.lane_width,
                self.top_width
            ));
        }
        if self.bottom_width >= self.top_width {
            return err(trf!(
                "bottom width must be smaller than top width",
                "底板宽度必须小于顶板宽度"
            ));
        }
        if self.depth_mid <= self.top_thickness + self.bottom_thickness + 0.1 {
            return err(trf!(
                "midspan depth is too shallow for the slab thicknesses",
                "跨中梁高相对于顶底板厚度过小"
            ));
        }
        let grade = format!("C{}", self.concrete_grade.round() as i64);
        if material_db_lookup("JTG 3362-2018", &grade).is_none() {
            return err(trf!(
                "concrete grade {grade} is not in the JTG 3362 database",
                "混凝土等级 {grade} 不在 JTG 3362 材料库中"
            ));
        }
        if self.construction == PscConstruction::Cantilever {
            if self.spans.len() < 2 {
                return err(trf!(
                    "balanced cantilever needs at least two spans",
                    "平衡悬臂法至少需要两跨"
                ));
            }
            if !self.integral_piers {
                return err(trf!(
                    "balanced cantilever needs integral piers (temporary fixity at bearings is not modelled)",
                    "平衡悬臂法需要墩梁固结（支座临时固结未建模）"
                ));
            }
        }
        if self.fixed_support >= (self.spans.len() + 1) as i32 {
            return err(trf!(
                "fixed support index out of range",
                "固定支座序号超出范围"
            ));
        }
        Ok(())
    }

    /// Haunch factor 0 (midspan) … 1 (at an interior pier) at station x.
    fn haunch_factor(&self, x: f64) -> f64 {
        let sup = support_xs(&self.spans);
        let mut f = 0.0f64;
        for i in 1..sup.len() - 1 {
            let lh = self.haunch_fraction * self.spans[i - 1].min(self.spans[i]);
            if lh <= 0.0 {
                continue;
            }
            let d = (x - sup[i]).abs();
            if d < lh {
                f = f.max((1.0 - d / lh).powf(self.haunch_exponent));
            }
        }
        f
    }

    fn depth_at(&self, x: f64) -> f64 {
        self.depth_mid + (self.depth_pier - self.depth_mid) * self.haunch_factor(x)
    }
}

/// Generate the PSC box girder bridge model.
pub fn psc_box_wizard(input: &PscBoxWizardInput) -> Result<GeneratedBridge, String> {
    input.validate()?;
    let spans = &input.spans;
    let sup_x = support_xs(spans);
    let total = *sup_x.last().unwrap();
    let mut warnings = vec![trf!(
        "single spine beam model; diaphragms are thickened-section segments (partial)",
        "单脊梁模型；横隔板以加厚截面节段模拟（partial）"
    )];

    // Diaphragm stations.
    let mut diaphragm_x: Vec<f64> = Vec::new();
    if input.diaphragm_at_supports {
        diaphragm_x.extend(sup_x.iter().copied());
    }
    if input.diaphragm_spacing > 0.0 {
        let mut x = input.diaphragm_spacing;
        while x < total - 1e-9 {
            diaphragm_x.push(x);
            x += input.diaphragm_spacing;
        }
    }
    // Continuity tendon ends need stations.
    let mut extra = diaphragm_x.clone();
    let cont_len: Vec<f64> = (1..spans.len())
        .map(|i| input.continuity_fraction * spans[i - 1].min(spans[i]))
        .collect();
    for (k, &len) in cont_len.iter().enumerate() {
        extra.push(sup_x[k + 1] - len);
        extra.push(sup_x[k + 1] + len);
    }
    let sts = stations(spans, input.segment_length, input.min_divisions, &extra);

    let mut model = EditModel::new();
    let grade = format!("C{}", input.concrete_grade.round() as i64);
    let row = material_db_lookup("JTG 3362-2018", &grade).unwrap();
    let mat = model
        .add_material(MaterialProp::from_db(model.next_material_id(), row))
        .map_err(|e| e.message())?;

    let mut nodes: Vec<NodeId> = Vec::new();
    for st in &sts {
        nodes.push(model.add_node(st.x, 0.0, 0.0).map_err(|e| e.message())?);
    }
    // Section cache by (depth, web, bottom, diaphragm) quantised to cm.
    let mut sec_cache: HashMap<(i64, i64, i64, bool), SectionId> = HashMap::new();
    let mut girder: Vec<MemberId> = Vec::new();
    let mut girder_span: Vec<usize> = Vec::new();
    let mut diaphragm_members: Vec<u32> = Vec::new();
    for (i, w) in sts.windows(2).enumerate() {
        let mid_x = 0.5 * (w[0].x + w[1].x);
        let f = input.haunch_factor(mid_x);
        let depth = input.depth_at(mid_x);
        let web = input.web_thickness + (input.web_thickness_pier - input.web_thickness) * f;
        let bot =
            input.bottom_thickness + (input.bottom_thickness_pier - input.bottom_thickness) * f;
        let is_diaphragm = diaphragm_x
            .iter()
            .any(|&dx| dx >= w[0].x - 1e-6 && dx < w[1].x - 1e-6)
            || (i + 1 == sts.len() - 1 && diaphragm_x.iter().any(|&dx| (dx - total).abs() < 1e-6));
        let key = (
            (depth * 100.0).round() as i64,
            (web * 100.0).round() as i64,
            (bot * 100.0).round() as i64,
            is_diaphragm,
        );
        let sid = match sec_cache.get(&key) {
            Some(&s) => s,
            None => {
                let (web2, bot2, top2) = if is_diaphragm {
                    (
                        web * input.diaphragm_factor,
                        (bot * input.diaphragm_factor).min(depth / 3.0),
                        (input.top_thickness * 1.5).min(depth / 3.0),
                    )
                } else {
                    (web, bot, input.top_thickness)
                };
                let kind = match input.cells {
                    1 => PscKind::OneCell,
                    2 => PscKind::TwoCell,
                    _ => PscKind::NCell,
                };
                let name = format!(
                    "Box h={:.2}{}",
                    depth,
                    if is_diaphragm { " (diaphragm)" } else { "" }
                );
                let sid = model
                    .add_section(
                        &name,
                        SectionShape::Psc(PscParams {
                            kind,
                            cells: input.cells,
                            h: depth,
                            b_top: input.top_width,
                            b_bot: input.bottom_width,
                            t_top: top2,
                            t_bot: bot2,
                            t_web: web2,
                            t_cant: input.cantilever_tip.min(top2),
                            haunch: input.section_haunch,
                        }),
                    )
                    .map_err(|e| e.message())?;
                sec_cache.insert(key, sid);
                sid
            }
        };
        let id = model
            .add_member(nodes[i], nodes[i + 1])
            .map_err(|e| e.message())?;
        model
            .assign_properties(&[id], Some(mat), Some(sid))
            .map_err(|e| e.message())?;
        if is_diaphragm {
            diaphragm_members.push(id.0);
        }
        girder.push(id);
        // Span of the member by midpoint (the support station itself
        // carries the previous span's index).
        girder_span.push(
            sup_x
                .windows(2)
                .position(|w| mid_x >= w[0] - 1e-9 && mid_x <= w[1] + 1e-9)
                .unwrap_or(spans.len() - 1),
        );
    }

    // Supports / integral piers.
    let fixed_idx = if input.fixed_support < 0 {
        spans.len() / 2
    } else {
        input.fixed_support as usize
    };
    let mut pier_members: Vec<u32> = Vec::new();
    let mut support_nodes: Vec<u32> = Vec::new();
    for (i, st) in sts.iter().enumerate() {
        let Some(si) = st.support else { continue };
        let interior = si > 0 && si < spans.len();
        if input.integral_piers && interior {
            let base = model
                .add_node(st.x, 0.0, -input.pier_height)
                .map_err(|e| e.message())?;
            let pier = model.add_member(nodes[i], base).map_err(|e| e.message())?;
            let sid = model
                .add_section(
                    &format!("Pier {}", si),
                    SectionShape::User(UserShape::SolidRect {
                        b: input.pier_width,
                        h: input.pier_thickness,
                    }),
                )
                .map_err(|e| e.message())?;
            model
                .assign_properties(&[pier], Some(mat), Some(sid))
                .map_err(|e| e.message())?;
            model
                .set_support(base, SupportSpec::fixed())
                .map_err(|e| e.message())?;
            pier_members.push(pier.0);
            support_nodes.push(base.0);
        } else {
            model
                .set_support(nodes[i], bearing(si == fixed_idx))
                .map_err(|e| e.message())?;
            support_nodes.push(nodes[i].0);
        }
    }

    // Loads: DL self weight, SIDL uniform on the girder.
    model
        .set_case_self_weight(LoadCaseId(0), true)
        .map_err(|e| e.message())?;
    let sidl = model.add_load_case("SIDL").map_err(|e| e.message())?;
    model.set_active_case(sidl).map_err(|e| e.message())?;
    for &id in &girder {
        model
            .set_member_uniform_load(
                id,
                MemberUniformLoad3D {
                    qx: 0.0,
                    qy: 0.0,
                    qz: -input.sidl_kn_m * 1e3,
                },
            )
            .map_err(|e| e.message())?;
    }
    model
        .set_active_case(LoadCaseId(0))
        .map_err(|e| e.message())?;

    // Traffic lanes on the spine chain.
    let chain: Vec<u32> = girder.iter().map(|m| m.0).collect();
    let lanes: Vec<(Vec<u32>, f64)> = lane_eccentricities(input.lane_count, input.lane_width)
        .into_iter()
        .map(|e| (chain.clone(), e))
        .collect();
    add_moving(&mut model, lanes, input.lane_width, input.class_ii)?;

    // Tendons.
    let span_members: Vec<Vec<u32>> = (0..spans.len())
        .map(|s| {
            girder
                .iter()
                .zip(&girder_span)
                .filter(|(_, sp)| **sp == s)
                .map(|(m, _)| m.0)
                .collect()
        })
        .collect();
    let mut profiles: Vec<TendonProfileDef> = Vec::new();
    let mut span_tendon_names: Vec<Vec<String>> = vec![Vec::new(); spans.len()];
    let e_mid = -(input.depth_mid / 2.0 - input.tendon_cover);
    for (s, &l) in spans.iter().enumerate() {
        if input.span_bundles > 0 && input.span_strands > 0 {
            let name = format!("T{}", s + 1);
            profiles.push(TendonProfileDef {
                name: name.clone(),
                property: "Span tendon".into(),
                members: span_members[s].clone(),
                axis: 2,
                points: vec![
                    [0.0, input.anchor_eccentricity],
                    [l / 2.0, e_mid],
                    [l, input.anchor_eccentricity],
                ],
                curve: ProfileCurve::Parabolic,
                jacking: 2,
            });
            span_tendon_names[s].push(name);
        }
        if input.straight_bundles > 0 && input.span_strands > 0 {
            let name = format!("TS{}", s + 1);
            profiles.push(TendonProfileDef {
                name: name.clone(),
                property: "Straight tendon".into(),
                members: span_members[s].clone(),
                axis: 2,
                points: vec![[0.0, e_mid], [l, e_mid]],
                curve: ProfileCurve::Straight,
                jacking: 2,
            });
            span_tendon_names[s].push(name);
        }
    }
    let mut continuity_names: Vec<String> = Vec::new();
    let e_pier = input.depth_pier / 2.0 - input.tendon_cover;
    if input.continuity_bundles > 0 && input.continuity_strands > 0 {
        for (k, &len) in cont_len.iter().enumerate() {
            let (a, b) = (sup_x[k + 1] - len, sup_x[k + 1] + len);
            let members: Vec<u32> = girder
                .iter()
                .enumerate()
                .filter(|(i, _)| sts[*i].x >= a - 1e-6 && sts[i + 1].x <= b + 1e-6)
                .map(|(_, m)| m.0)
                .collect();
            if members.is_empty() {
                continue;
            }
            let name = format!("C{}", k + 1);
            profiles.push(TendonProfileDef {
                name: name.clone(),
                property: "Continuity tendon".into(),
                members,
                axis: 2,
                points: vec![[0.0, 0.0], [len, e_pier], [2.0 * len, 0.0]],
                curve: ProfileCurve::Parabolic,
                jacking: 2,
            });
            continuity_names.push(name);
        }
    }
    if profiles.is_empty() {
        warnings.push(trf!(
            "no tendons generated (bundle counts are zero)",
            "未生成钢束（束数为零）"
        ));
    }

    // Construction stages.
    let (structure_groups, stages) = psc_stages(
        input,
        &sts,
        &girder,
        &girder_span,
        &pier_members,
        &span_tendon_names,
        &continuity_names,
        sidl.0,
    );
    let girder_line: Vec<u32> = nodes.iter().map(|n| n.0).collect();
    let section_ids: Vec<u32> = {
        let mut v: Vec<u32> = sec_cache.values().map(|s| s.0).collect();
        v.sort_unstable();
        v
    };
    model
        .edit_loads(|l| {
            let c = &mut l.stage;
            c.structure_groups = structure_groups;
            c.boundary_groups = vec![NamedGroup {
                name: "Supports".into(),
                ids: support_nodes.clone(),
            }];
            c.load_groups = vec![
                LoadGroup {
                    name: "Self weight".into(),
                    cases: vec![0],
                },
                LoadGroup {
                    name: "Superimposed".into(),
                    cases: vec![sidl.0],
                },
            ];
            c.stages = stages;
            c.td_materials.push(TdMaterial {
                name: format!("{grade} (JTG)"),
                fcu_k: input.concrete_grade,
                rh: input.rh,
                h_mm: 400.0,
                ..Default::default()
            });
            c.td_links.push((mat.0, format!("{grade} (JTG)")));
            let prop = |name: &str, bundles: u32, strands: u32| TendonProperty {
                name: name.into(),
                area: bundles as f64 * strands as f64 * 140.0e-6,
                con_ratio: input.con_ratio,
                ..Default::default()
            };
            if input.span_bundles > 0 {
                c.tendons.properties.push(prop(
                    "Span tendon",
                    input.span_bundles,
                    input.span_strands,
                ));
            }
            if input.straight_bundles > 0 {
                c.tendons.properties.push(prop(
                    "Straight tendon",
                    input.straight_bundles,
                    input.span_strands,
                ));
            }
            if input.continuity_bundles > 0 {
                c.tendons.properties.push(prop(
                    "Continuity tendon",
                    input.continuity_bundles,
                    input.continuity_strands,
                ));
            }
            c.tendons.profiles = profiles;
            // PSC design data.
            let p = &mut l.psc;
            p.members = chain.clone();
            p.class = 1; // Type A
            p.materials.push(DesignMaterial::code(
                mat.0,
                input.concrete_grade,
                1,
                1,
                0,
                1860.0,
            ));
            for &sid in &section_ids {
                p.rebar.push(SectionRebar {
                    section: sid,
                    top_as: input.top_as,
                    top_a: 60.0,
                    top_d: 16.0,
                    top_c: 40.0,
                    bottom_as: input.bottom_as,
                    bottom_a: 60.0,
                    bottom_d: 16.0,
                    bottom_c: 40.0,
                    asv: input.asv,
                    sv: input.sv,
                    ..Default::default()
                });
            }
            l.bridge = BridgeWizardData {
                kind: "psc".into(),
                psc: input.clone(),
                composite: l.bridge.composite.clone(),
                rc_slab: l.bridge.rc_slab.clone(),
                rc_frame_box: l.bridge.rc_frame_box.clone(),
                ownership: l.bridge.ownership.clone(),
                girder_lines: vec![girder_line.clone()],
                support_stations: sup_x.clone(),
            };
        })
        .map_err(|e| e.message())?;
    crate::psc_design::generate_d60(&mut model)?;
    let _ = diaphragm_members;
    let summary = WizardSummary::of(&model, total, warnings);
    Ok(GeneratedBridge {
        model,
        summary,
        girder_lines: vec![girder_line],
        support_stations: sup_x,
    })
}

/// Structure groups + stages for the three PSC construction methods.
#[allow(clippy::too_many_arguments)]
fn psc_stages(
    input: &PscBoxWizardInput,
    sts: &[Station],
    girder: &[MemberId],
    girder_span: &[usize],
    pier_members: &[u32],
    span_tendons: &[Vec<String>],
    continuity: &[String],
    _sidl: u32,
) -> (Vec<NamedGroup>, Vec<StageDef>) {
    let act = |group: &str| GroupActivation {
        group: group.into(),
        age: input.concrete_age,
    };
    let mut groups: Vec<NamedGroup> = Vec::new();
    let mut stages: Vec<StageDef> = Vec::new();
    if !pier_members.is_empty() {
        groups.push(NamedGroup {
            name: "Piers".into(),
            ids: pier_members.to_vec(),
        });
    }
    let pier_stage = |stages: &mut Vec<StageDef>| {
        if !pier_members.is_empty() {
            stages.push(StageDef {
                name: "CS0 piers".into(),
                duration: input.stage_duration,
                elements_on: vec![act("Piers")],
                boundaries_on: vec!["Supports".into()],
                loads_on: vec!["Self weight".into()],
                ..Default::default()
            });
        }
    };
    match input.construction {
        PscConstruction::FullSpan => {
            groups.push(NamedGroup {
                name: "Girder".into(),
                ids: girder.iter().map(|m| m.0).collect(),
            });
            pier_stage(&mut stages);
            let mut tendons: Vec<String> = span_tendons.iter().flatten().cloned().collect();
            tendons.extend(continuity.iter().cloned());
            stages.push(StageDef {
                name: "CS1 girder".into(),
                duration: input.stage_duration,
                elements_on: vec![act("Girder")],
                boundaries_on: if pier_members.is_empty() {
                    vec!["Supports".into()]
                } else {
                    Vec::new()
                },
                loads_on: if pier_members.is_empty() {
                    vec!["Self weight".into()]
                } else {
                    Vec::new()
                },
                tendons_on: tendons,
                ..Default::default()
            });
        }
        PscConstruction::SpanBySpan => {
            for s in 0..input.spans.len() {
                groups.push(NamedGroup {
                    name: format!("Span {}", s + 1),
                    ids: girder
                        .iter()
                        .zip(girder_span)
                        .filter(|(_, sp)| **sp == s)
                        .map(|(m, _)| m.0)
                        .collect(),
                });
            }
            pier_stage(&mut stages);
            for (s, tendons) in span_tendons.iter().enumerate() {
                stages.push(StageDef {
                    name: format!("CS{} span {}", stages.len() + 1, s + 1),
                    duration: input.stage_duration,
                    elements_on: vec![act(&format!("Span {}", s + 1))],
                    boundaries_on: if s == 0 && pier_members.is_empty() {
                        vec!["Supports".into()]
                    } else {
                        Vec::new()
                    },
                    loads_on: if s == 0 && pier_members.is_empty() {
                        vec!["Self weight".into()]
                    } else {
                        Vec::new()
                    },
                    tendons_on: tendons.clone(),
                    ..Default::default()
                });
            }
            if !continuity.is_empty() {
                stages.push(StageDef {
                    name: format!("CS{} continuity", stages.len() + 1),
                    duration: input.stage_duration,
                    tendons_on: continuity.to_vec(),
                    ..Default::default()
                });
            }
        }
        PscConstruction::Cantilever => {
            // Groups: pier table + symmetric arm segments per pier, then
            // closure segments (the rest).  Arm reach = 45 % of the
            // shorter adjacent span from each interior pier.
            let sup = support_xs(&input.spans);
            let mut assigned = vec![false; girder.len()];
            let mut arm_groups: Vec<Vec<String>> = Vec::new();
            for i in 1..input.spans.len() {
                let reach = 0.45 * input.spans[i - 1].min(input.spans[i]);
                let mut mine = Vec::new();
                // Segment bands by distance from the pier.
                let mut bands: Vec<(f64, Vec<u32>)> = Vec::new();
                for (k, m) in girder.iter().enumerate() {
                    let mid = 0.5 * (sts[k].x + sts[k + 1].x);
                    let d = (mid - sup[i]).abs();
                    if d <= reach && !assigned[k] {
                        assigned[k] = true;
                        let band = (d / input.segment_length.max(0.5)).floor();
                        match bands.iter_mut().find(|(b, _)| *b == band) {
                            Some((_, ids)) => ids.push(m.0),
                            None => bands.push((band, vec![m.0])),
                        }
                    }
                }
                bands.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                for (j, (_, ids)) in bands.into_iter().enumerate() {
                    let name = format!("Pier {} arm {}", i, j + 1);
                    groups.push(NamedGroup {
                        name: name.clone(),
                        ids,
                    });
                    mine.push(name);
                }
                arm_groups.push(mine);
            }
            let closure: Vec<u32> = girder
                .iter()
                .enumerate()
                .filter(|(k, _)| !assigned[*k])
                .map(|(_, m)| m.0)
                .collect();
            if !closure.is_empty() {
                groups.push(NamedGroup {
                    name: "Closure".into(),
                    ids: closure,
                });
            }
            pier_stage(&mut stages);
            let rounds = arm_groups.iter().map(|g| g.len()).max().unwrap_or(0);
            for r in 0..rounds {
                let on: Vec<GroupActivation> = arm_groups
                    .iter()
                    .filter_map(|g| g.get(r))
                    .map(|g| act(g))
                    .collect();
                if on.is_empty() {
                    continue;
                }
                stages.push(StageDef {
                    name: format!("CS{} cantilever {}", stages.len() + 1, r + 1),
                    duration: input.stage_duration,
                    elements_on: on,
                    ..Default::default()
                });
            }
            // Closure + span/continuity tendons (cantilever top tendons
            // are the continuity bundles, stressed at closure — partial:
            // no per-segment cantilever tendon stressing).
            let mut tendons: Vec<String> = span_tendons.iter().flatten().cloned().collect();
            tendons.extend(continuity.iter().cloned());
            stages.push(StageDef {
                name: format!("CS{} closure", stages.len() + 1),
                duration: input.stage_duration,
                elements_on: if groups.iter().any(|g| g.name == "Closure") {
                    vec![act("Closure")]
                } else {
                    Vec::new()
                },
                tendons_on: tendons,
                ..Default::default()
            });
        }
    }
    stages.push(StageDef {
        name: format!("CS{} superimposed + long term", stages.len() + 1),
        duration: input.long_term_days,
        loads_on: vec!["Superimposed".into()],
        ..Default::default()
    });
    (groups, stages)
}

// ── Composite girder wizard ──────────────────────────────────────────────

/// Deck cast sequence for the composite wizard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DeckCastSequence {
    /// Cast zones in station order.
    #[default]
    Sequential,
    /// Midspan (positive-moment) zones first, pier zones last.
    PositiveThenPier,
    /// Whole deck in one cast.
    FullDeck,
}

impl DeckCastSequence {
    pub const ALL: [DeckCastSequence; 3] = [
        DeckCastSequence::Sequential,
        DeckCastSequence::PositiveThenPier,
        DeckCastSequence::FullDeck,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            DeckCastSequence::Sequential => "Sequential zones",
            DeckCastSequence::PositiveThenPier => "Positive moment first",
            DeckCastSequence::FullDeck => "Full deck at once",
        }
    }
}

/// Composite girder wizard inputs (SI m; plate/stud sizes in mm where
/// noted).  Defaults: 30+30 m, four I girders at 3 m — wizard defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompositeWizardInput {
    pub spans: Vec<f64>,
    pub segment_length: f64,
    pub min_divisions: u32,
    pub girder_count: u32,
    pub girder_spacing: f64,
    /// Deck overhang beyond the outer girders (each side).
    pub overhang: f64,
    pub deck_thickness: f64,
    /// 1 = I girder, 2 = box girder (two webs).
    pub web_count: u32,
    pub top_flange_width_mm: f64,
    pub top_flange_thickness_mm: f64,
    pub web_height_mm: f64,
    pub web_thickness_mm: f64,
    pub bottom_flange_width_mm: f64,
    pub bottom_flange_thickness_mm: f64,
    pub steel_fy: f64,
    pub concrete_grade: f64,
    /// Cross bracing / diaphragm spacing (m); 0 = supports only.
    pub cross_spacing: f64,
    pub cross_height_mm: f64,
    pub cross_thickness_mm: f64,
    /// Deck grillage subdivisions between girders (1 or 2).
    pub deck_subdivisions: u32,
    /// Superimposed dead load over the whole deck (kN/m).
    pub sidl_kn_m: f64,
    pub lane_count: u32,
    pub lane_width: f64,
    pub class_ii: bool,
    pub cast_sequence: DeckCastSequence,
    /// Longitudinal deck cast zone length (m).
    pub cast_zone_length: f64,
    pub stage_duration: f64,
    pub long_term_days: f64,
    pub rh: f64,
    pub stud_diameter_mm: f64,
    pub stud_fu: f64,
    pub studs_per_row: u32,
    pub stud_spacing_mm: f64,
    pub deck_rebar_area: f64,
    pub fixed_support: i32,
}

impl Default for CompositeWizardInput {
    fn default() -> Self {
        Self {
            spans: vec![30.0, 30.0],
            segment_length: 2.5,
            min_divisions: 10,
            girder_count: 4,
            girder_spacing: 3.0,
            overhang: 1.5,
            deck_thickness: 0.25,
            web_count: 1,
            top_flange_width_mm: 400.0,
            top_flange_thickness_mm: 20.0,
            web_height_mm: 1400.0,
            web_thickness_mm: 14.0,
            bottom_flange_width_mm: 600.0,
            bottom_flange_thickness_mm: 28.0,
            steel_fy: 345.0,
            concrete_grade: 40.0,
            cross_spacing: 5.0,
            cross_height_mm: 900.0,
            cross_thickness_mm: 12.0,
            deck_subdivisions: 1,
            sidl_kn_m: 24.0,
            lane_count: 3,
            lane_width: 3.5,
            class_ii: false,
            cast_sequence: DeckCastSequence::PositiveThenPier,
            cast_zone_length: 10.0,
            stage_duration: 7.0,
            long_term_days: 3650.0,
            rh: 80.0,
            stud_diameter_mm: 22.0,
            stud_fu: 400.0,
            studs_per_row: 3,
            stud_spacing_mm: 150.0,
            deck_rebar_area: 2500.0,
            fixed_support: -1,
        }
    }
}

impl CompositeWizardInput {
    pub fn deck_width(&self) -> f64 {
        (self.girder_count.max(1) - 1) as f64 * self.girder_spacing + 2.0 * self.overhang
    }
    pub fn steel_depth(&self) -> f64 {
        (self.top_flange_thickness_mm + self.web_height_mm + self.bottom_flange_thickness_mm)
            / 1000.0
    }
    pub fn validate(&self) -> Result<(), String> {
        check_spans(&self.spans)?;
        for (n, v) in [
            ("segment length", self.segment_length),
            ("girder spacing", self.girder_spacing),
            ("deck thickness", self.deck_thickness),
            ("top flange width", self.top_flange_width_mm),
            ("top flange thickness", self.top_flange_thickness_mm),
            ("web height", self.web_height_mm),
            ("web thickness", self.web_thickness_mm),
            ("bottom flange width", self.bottom_flange_width_mm),
            ("bottom flange thickness", self.bottom_flange_thickness_mm),
            ("steel fy", self.steel_fy),
            ("cross beam height", self.cross_height_mm),
            ("cross beam thickness", self.cross_thickness_mm),
            ("lane width", self.lane_width),
            ("cast zone length", self.cast_zone_length),
            ("stage duration", self.stage_duration),
            ("long-term duration", self.long_term_days),
            ("stud diameter", self.stud_diameter_mm),
            ("stud fu", self.stud_fu),
            ("stud spacing", self.stud_spacing_mm),
        ] {
            pos(n, v)?;
        }
        for (n, v) in [
            ("deck overhang", self.overhang),
            ("cross bracing spacing", self.cross_spacing),
            ("superimposed dead load", self.sidl_kn_m),
            ("deck reinforcement", self.deck_rebar_area),
        ] {
            nonneg(n, v)?;
        }
        if self.min_divisions == 0 || self.min_divisions > 200 {
            return err(trf!(
                "minimum divisions per span must be within [1, 200]",
                "每跨最小划分须在 [1, 200] 内"
            ));
        }
        if self.girder_count == 0 || self.girder_count > 12 {
            return err(trf!(
                "girder count must be within [1, 12]",
                "主梁数量须在 [1, 12] 内"
            ));
        }
        if !(1..=2).contains(&self.web_count) {
            return err(trf!(
                "web count must be 1 (I) or 2 (box)",
                "腹板数须为 1（工字梁）或 2（箱梁）"
            ));
        }
        if !(1..=2).contains(&self.deck_subdivisions) {
            return err(trf!(
                "deck subdivisions must be 1 or 2",
                "桥面划分须为 1 或 2"
            ));
        }
        if self.lane_count == 0 || self.lane_count > 8 {
            return err(trf!(
                "lane count must be within [1, 8]",
                "车道数须在 [1, 8] 内"
            ));
        }
        if self.lane_count as f64 * self.lane_width > self.deck_width() {
            return err(trf!(
                "lanes exceed the deck width {} m",
                "车道超出桥面宽度 {} m",
                self.deck_width()
            ));
        }
        if self.studs_per_row == 0 || self.studs_per_row > 12 {
            return err(trf!(
                "studs per row must be within [1, 12]",
                "每排栓钉数须在 [1, 12] 内"
            ));
        }
        frac("relative humidity", self.rh, 30.0, 99.0)?;
        let grade = format!("C{}", self.concrete_grade.round() as i64);
        if material_db_lookup("JTG 3362-2018", &grade).is_none() {
            return err(trf!(
                "concrete grade {grade} is not in the JTG 3362 database",
                "混凝土等级 {grade} 不在 JTG 3362 材料库中"
            ));
        }
        if self.fixed_support >= (self.spans.len() + 1) as i32 {
            return err(trf!(
                "fixed support index out of range",
                "固定支座序号超出范围"
            ));
        }
        Ok(())
    }
}

/// Generate the composite girder bridge model.
pub fn composite_wizard(input: &CompositeWizardInput) -> Result<GeneratedBridge, String> {
    input.validate()?;
    let spans = &input.spans;
    let sup_x = support_xs(spans);
    let total = *sup_x.last().unwrap();
    let warnings = vec![trf!(
        "deck is a beam grillage offset above the girders (stage solver has no shell activation); design role forces come from the completed model (partial)",
        "桥面板以偏置于钢梁上方的梁格模拟（施工阶段求解器不支持板单元激活）；设计阶段内力取自成桥模型（partial）"
    )];
    let mut extra: Vec<f64> = Vec::new();
    if input.cross_spacing > 0.0 {
        let mut x = input.cross_spacing;
        while x < total - 1e-9 {
            extra.push(x);
            x += input.cross_spacing;
        }
    }
    let sts = stations(spans, input.segment_length, input.min_divisions, &extra);
    let n_st = sts.len();
    let ng = input.girder_count as usize;
    let girder_y: Vec<f64> = (0..ng)
        .map(|i| (i as f64 - (ng as f64 - 1.0) / 2.0) * input.girder_spacing)
        .collect();
    // Deck transverse lines: edges, girder lines, optional midpoints.
    let mut deck_y: Vec<f64> = vec![-input.deck_width() / 2.0];
    for (i, &y) in girder_y.iter().enumerate() {
        if i > 0 && input.deck_subdivisions == 2 {
            deck_y.push(0.5 * (girder_y[i - 1] + y));
        }
        deck_y.push(y);
    }
    deck_y.push(input.deck_width() / 2.0);
    deck_y.sort_by(|a, b| a.partial_cmp(b).unwrap());
    deck_y.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let deck_z = input.steel_depth() / 2.0 + input.deck_thickness / 2.0;

    let mut model = EditModel::new();
    // Materials: Q345-class steel (fy editable in design data) + concrete.
    let steel_row = material_db_lookup("GB 50017-2017", "Q345")
        .or_else(|| material_db_lookup("GB 50017-2017", "Q355"))
        .ok_or("steel material row missing")?;
    let steel = model
        .add_material(MaterialProp::from_db(model.next_material_id(), steel_row))
        .map_err(|e| e.message())?;
    let grade = format!("C{}", input.concrete_grade.round() as i64);
    let conc_row = material_db_lookup("JTG 3362-2018", &grade).unwrap();
    let conc = model
        .add_material(MaterialProp::from_db(model.next_material_id(), conc_row))
        .map_err(|e| e.message())?;

    // Sections.
    let steel_shape = if input.web_count == 2 {
        SectionShape::User(UserShape::Box {
            b: input.bottom_flange_width_mm / 1000.0,
            h: input.steel_depth(),
            tw: input.web_thickness_mm / 1000.0,
            tf: input.bottom_flange_thickness_mm / 1000.0,
        })
    } else {
        // I shape with the bottom flange (User I is doubly symmetric;
        // the design section keeps the true plate sizes — partial).
        SectionShape::User(UserShape::I {
            h: input.steel_depth(),
            b: input.bottom_flange_width_mm / 1000.0,
            tw: input.web_thickness_mm / 1000.0,
            tf: input.bottom_flange_thickness_mm / 1000.0,
        })
    };
    let girder_sec = model
        .add_section("Steel girder", steel_shape)
        .map_err(|e| e.message())?;
    let cross_sec = model
        .add_section(
            "Cross beam",
            SectionShape::User(UserShape::I {
                h: input.cross_height_mm / 1000.0,
                b: 0.30,
                tw: input.cross_thickness_mm / 1000.0,
                tf: input.cross_thickness_mm / 1000.0,
            }),
        )
        .map_err(|e| e.message())?;

    // Nodes: steel girder lines at z=0, deck lines at deck_z.
    let mut steel_nodes: Vec<Vec<NodeId>> = Vec::new();
    for &y in &girder_y {
        let mut line = Vec::new();
        for st in &sts {
            line.push(model.add_node(st.x, y, 0.0).map_err(|e| e.message())?);
        }
        steel_nodes.push(line);
    }
    let mut deck_nodes: Vec<Vec<NodeId>> = Vec::new();
    for &y in &deck_y {
        let mut line = Vec::new();
        for st in &sts {
            line.push(model.add_node(st.x, y, deck_z).map_err(|e| e.message())?);
        }
        deck_nodes.push(line);
    }
    let deck_line_of_girder: Vec<usize> = girder_y
        .iter()
        .map(|y| {
            deck_y
                .iter()
                .position(|d| (d - y).abs() < 1e-9)
                .expect("girder deck line")
        })
        .collect();

    // Steel longitudinal members.
    let mut girder_members: Vec<Vec<MemberId>> = Vec::new();
    for line in &steel_nodes {
        let mut ms = Vec::new();
        for w in line.windows(2) {
            let id = model.add_member(w[0], w[1]).map_err(|e| e.message())?;
            model
                .assign_properties(&[id], Some(steel), Some(girder_sec))
                .map_err(|e| e.message())?;
            ms.push(id);
        }
        girder_members.push(ms);
    }
    // Cross beams at support / bracing stations.
    let cross_stations: Vec<usize> = sts
        .iter()
        .enumerate()
        .filter(|(_, st)| {
            st.support.is_some()
                || (input.cross_spacing > 0.0 && (st.x / input.cross_spacing).fract().abs() < 1e-6)
        })
        .map(|(i, _)| i)
        .collect();
    let mut cross_members: Vec<u32> = Vec::new();
    for &si in &cross_stations {
        for g in 0..ng.saturating_sub(1) {
            let id = model
                .add_member(steel_nodes[g][si], steel_nodes[g + 1][si])
                .map_err(|e| e.message())?;
            model
                .assign_properties(&[id], Some(steel), Some(cross_sec))
                .map_err(|e| e.message())?;
            cross_members.push(id.0);
        }
    }
    // Deck grillage: longitudinal strips + transverse members per station
    // segment; strip section width = tributary width.
    let strip_width = |j: usize| -> f64 {
        let left = if j == 0 {
            deck_y[0]
        } else {
            0.5 * (deck_y[j - 1] + deck_y[j])
        };
        let right = if j + 1 == deck_y.len() {
            deck_y[j]
        } else {
            0.5 * (deck_y[j] + deck_y[j + 1])
        };
        (right - left).max(0.05)
    };
    let mut deck_long: Vec<Vec<MemberId>> = Vec::new(); // [line][segment]
    for (j, line) in deck_nodes.iter().enumerate() {
        let sid = model
            .add_section(
                &format!("Deck strip {}", j + 1),
                SectionShape::User(UserShape::SolidRect {
                    b: strip_width(j),
                    h: input.deck_thickness,
                }),
            )
            .map_err(|e| e.message())?;
        let mut ms = Vec::new();
        for w in line.windows(2) {
            let id = model.add_member(w[0], w[1]).map_err(|e| e.message())?;
            model
                .assign_properties(&[id], Some(conc), Some(sid))
                .map_err(|e| e.message())?;
            ms.push(id);
        }
        deck_long.push(ms);
    }
    let trans_sec = model
        .add_section(
            "Deck transverse",
            SectionShape::User(UserShape::SolidRect {
                b: input.segment_length.min(2.5),
                h: input.deck_thickness,
            }),
        )
        .map_err(|e| e.message())?;
    // Transverse deck members grouped by the segment they close.
    let mut deck_trans: Vec<Vec<u32>> = vec![Vec::new(); n_st - 1];
    for si in 0..n_st {
        let seg = si.min(n_st - 2);
        for j in 0..deck_y.len() - 1 {
            let id = model
                .add_member(deck_nodes[j][si], deck_nodes[j + 1][si])
                .map_err(|e| e.message())?;
            model
                .assign_properties(&[id], Some(conc), Some(trans_sec))
                .map_err(|e| e.message())?;
            deck_trans[seg].push(id.0);
        }
    }
    // Rigid links deck node above each girder node (composite action).
    let mut links: Vec<RigidLink> = Vec::new();
    for (g, &dl) in deck_line_of_girder.iter().enumerate() {
        for si in 0..n_st {
            links.push(RigidLink {
                master: steel_nodes[g][si].0,
                slaves: vec![deck_nodes[dl][si].0],
                dofs: [true; 6],
            });
        }
    }
    model
        .edit_boundary(|b| b.rigid_links = links)
        .map_err(|e| e.message())?;

    // Bearings under every girder at support stations.
    let fixed_idx = if input.fixed_support < 0 {
        spans.len() / 2
    } else {
        input.fixed_support as usize
    };
    let mut support_nodes: Vec<u32> = Vec::new();
    for (si, st) in sts.iter().enumerate() {
        let Some(sup) = st.support else { continue };
        for (g, line) in steel_nodes.iter().enumerate() {
            // One guided bearing per support line restrains transverse
            // movement; the others are free transversely (expansion).
            let spec = if g == 0 {
                bearing(sup == fixed_idx)
            } else {
                SupportSpec::custom([
                    (sup == fixed_idx).then_some(0.0),
                    None,
                    Some(0.0),
                    None,
                    None,
                    None,
                ])
            };
            model.set_support(line[si], spec).map_err(|e| e.message())?;
            support_nodes.push(line[si].0);
        }
    }

    // Load cases: steel self weight (explicit, so erection role excludes
    // the deck), wet deck per cast zone, superimposed.
    let steel_area = model.section_prop(girder_sec).unwrap().values.area;
    let cross_area = model.section_prop(cross_sec).unwrap().values.area;
    let rho_steel = model.material(steel).unwrap().density;
    let rho_conc = model.material(conc).unwrap().density;
    let g_acc = 9.80665;
    // DL (case 0) = steel erection weight.
    model
        .rename_load_case(LoadCaseId(0), "SteelSW")
        .map_err(|e| e.message())?;
    model
        .set_active_case(LoadCaseId(0))
        .map_err(|e| e.message())?;
    let w_steel = -rho_steel * g_acc * steel_area;
    for line in &girder_members {
        for &id in line {
            model
                .set_member_uniform_load(
                    id,
                    MemberUniformLoad3D {
                        qx: 0.0,
                        qy: 0.0,
                        qz: w_steel,
                    },
                )
                .map_err(|e| e.message())?;
        }
    }
    let w_cross = -rho_steel * g_acc * cross_area;
    for &id in &cross_members {
        model
            .set_member_uniform_load(
                MemberId(id),
                MemberUniformLoad3D {
                    qx: 0.0,
                    qy: 0.0,
                    qz: w_cross,
                },
            )
            .map_err(|e| e.message())?;
    }

    // Cast zones over segments.
    let zones = cast_zones(input, &sts, &sup_x);
    let deck_w_per_m = rho_conc * g_acc * input.deck_thickness * input.deck_width();
    let mut wet_cases: Vec<LoadCaseId> = Vec::new();
    for (zi, zone) in zones.iter().enumerate() {
        let case = model
            .add_load_case(&format!("WetDeck{}", zi + 1))
            .map_err(|e| e.message())?;
        model.set_active_case(case).map_err(|e| e.message())?;
        // Wet weight on the steel girders, tributary share per girder.
        for (g, members) in girder_members.iter().enumerate() {
            let trib = if ng == 1 {
                input.deck_width()
            } else if g == 0 || g == ng - 1 {
                input.girder_spacing / 2.0 + input.overhang
            } else {
                input.girder_spacing
            };
            let w = -deck_w_per_m * trib / input.deck_width();
            for &seg in zone {
                model
                    .set_member_uniform_load(
                        members[seg],
                        MemberUniformLoad3D {
                            qx: 0.0,
                            qy: 0.0,
                            qz: w,
                        },
                    )
                    .map_err(|e| e.message())?;
            }
        }
        wet_cases.push(case);
    }
    let sidl = model.add_load_case("SIDL").map_err(|e| e.message())?;
    model.set_active_case(sidl).map_err(|e| e.message())?;
    // SIDL distributed on the deck longitudinal strips by strip width.
    for (j, line) in deck_long.iter().enumerate() {
        let w = -input.sidl_kn_m * 1e3 * strip_width(j) / input.deck_width();
        for &id in line {
            model
                .set_member_uniform_load(
                    id,
                    MemberUniformLoad3D {
                        qx: 0.0,
                        qy: 0.0,
                        qz: w,
                    },
                )
                .map_err(|e| e.message())?;
        }
    }
    model
        .set_active_case(LoadCaseId(0))
        .map_err(|e| e.message())?;

    // Lanes on the deck strip chain nearest each lane centre.
    let lane_ys: Vec<f64> = (0..input.lane_count)
        .map(|i| (i as f64 - (input.lane_count as f64 - 1.0) / 2.0) * input.lane_width)
        .collect();
    let lanes: Vec<(Vec<u32>, f64)> = lane_ys
        .iter()
        .map(|&y| {
            let j = deck_y
                .iter()
                .enumerate()
                .min_by(|a, b| (a.1 - y).abs().partial_cmp(&(b.1 - y).abs()).unwrap())
                .map(|(j, _)| j)
                .unwrap();
            // Eccentricity positive = -Y side.
            (deck_long[j].iter().map(|m| m.0).collect(), -(y - deck_y[j]))
        })
        .collect();
    add_moving(&mut model, lanes, input.lane_width, input.class_ii)?;

    // Stage-role combinations for composite design.
    let mk_combo = |model: &mut EditModel,
                    name: &str,
                    terms: &[(LoadCaseId, f64)],
                    dyn_terms: Vec<DynTerm>|
     -> Result<u32, String> {
        let id = model.add_load_combination(name).map_err(|e| e.message())?;
        model
            .set_combination_terms(
                id,
                terms
                    .iter()
                    .map(|&(case, factor)| ComboTerm { case, factor })
                    .collect(),
            )
            .map_err(|e| e.message())?;
        if !dyn_terms.is_empty() {
            model
                .edit_loads(|l| {
                    l.combos.push(ComboExt {
                        combo: id.0,
                        kind: ComboKind::Add,
                        sub: Vec::new(),
                        dyn_terms,
                    })
                })
                .map_err(|e| e.message())?;
        }
        Ok(id.0)
    };
    let mv = |factor: f64| {
        vec![DynTerm {
            source: DynSource::Moving,
            id: 1,
            factor,
        }]
    };
    let c_er = mk_combo(&mut model, "Erection", &[(LoadCaseId(0), 1.0)], Vec::new())?;
    let wet_terms: Vec<(LoadCaseId, f64)> = wet_cases.iter().map(|&c| (c, 1.0)).collect();
    let c_wet = mk_combo(&mut model, "WetDeckStage", &wet_terms, Vec::new())?;
    let c_sup = mk_combo(&mut model, "SuperimposedStage", &[(sidl, 1.0)], Vec::new())?;
    let c_live = mk_combo(&mut model, "LiveStage", &[], mv(1.0))?;
    let mut uls_terms: Vec<(LoadCaseId, f64)> = vec![(LoadCaseId(0), 1.2), (sidl, 1.2)];
    uls_terms.extend(wet_cases.iter().map(|&c| (c, 1.2)));
    let c_uls = mk_combo(&mut model, "ULS", &uls_terms, mv(1.4))?;

    // Construction stages: steel, then per zone wet load → deck
    // activation, superimposed, long term.
    let steel_group: Vec<u32> = girder_members
        .iter()
        .flatten()
        .map(|m| m.0)
        .chain(cross_members.iter().copied())
        .collect();
    let mut structure_groups = vec![NamedGroup {
        name: "Steel".into(),
        ids: steel_group,
    }];
    let mut load_groups = vec![LoadGroup {
        name: "Steel erection".into(),
        cases: vec![0],
    }];
    let mut stages = vec![StageDef {
        name: "CS1 steel erection".into(),
        duration: input.stage_duration,
        elements_on: vec![GroupActivation {
            group: "Steel".into(),
            age: 28.0,
        }],
        boundaries_on: vec!["Supports".into()],
        loads_on: vec!["Steel erection".into()],
        ..Default::default()
    }];
    for (zi, zone) in zones.iter().enumerate() {
        let deck_ids: Vec<u32> = zone
            .iter()
            .flat_map(|&seg| {
                deck_long
                    .iter()
                    .map(move |line| line[seg].0)
                    .chain(deck_trans[seg].iter().copied())
            })
            .collect();
        structure_groups.push(NamedGroup {
            name: format!("Deck {}", zi + 1),
            ids: deck_ids,
        });
        load_groups.push(LoadGroup {
            name: format!("Wet deck {}", zi + 1),
            cases: vec![wet_cases[zi].0],
        });
        stages.push(StageDef {
            name: format!("CS{} cast deck {}", stages.len() + 1, zi + 1),
            duration: input.stage_duration,
            loads_on: vec![format!("Wet deck {}", zi + 1)],
            ..Default::default()
        });
        stages.push(StageDef {
            name: format!("CS{} deck {} hardened", stages.len() + 1, zi + 1),
            duration: input.stage_duration,
            elements_on: vec![GroupActivation {
                group: format!("Deck {}", zi + 1),
                age: 7.0,
            }],
            ..Default::default()
        });
    }
    load_groups.push(LoadGroup {
        name: "Superimposed".into(),
        cases: vec![sidl.0],
    });
    stages.push(StageDef {
        name: format!("CS{} superimposed + long term", stages.len() + 1),
        duration: input.long_term_days,
        loads_on: vec!["Superimposed".into()],
        ..Default::default()
    });

    let girder_lines: Vec<Vec<u32>> = steel_nodes
        .iter()
        .map(|line| line.iter().map(|n| n.0).collect())
        .collect();
    let conc_design = DesignMaterial::code(conc.0, input.concrete_grade, 1, 1, 0, 1860.0);
    model
        .edit_loads(|l| {
            let c = &mut l.stage;
            c.structure_groups = structure_groups;
            c.boundary_groups = vec![NamedGroup {
                name: "Supports".into(),
                ids: support_nodes.clone(),
            }];
            c.load_groups = load_groups;
            c.stages = stages;
            c.td_materials.push(TdMaterial {
                name: format!("{grade} (JTG)"),
                fcu_k: input.concrete_grade,
                rh: input.rh,
                h_mm: 300.0,
                ..Default::default()
            });
            c.td_links.push((conc.0, format!("{grade} (JTG)")));
            // Composite design data: one section definition per girder
            // position class (edge / interior tributary widths).
            let mut data = CompositeData::default();
            let max_span = spans.iter().copied().fold(0.0, f64::max);
            for (g, members) in girder_members.iter().enumerate() {
                let trib = if ng == 1 {
                    input.deck_width()
                } else if g == 0 || g == ng - 1 {
                    input.girder_spacing / 2.0 + input.overhang
                } else {
                    input.girder_spacing
                };
                data.sections.push(CompositeSectionDef {
                    name: format!("CG{}", g + 1),
                    top_flange_width: input.top_flange_width_mm,
                    top_flange_thickness: input.top_flange_thickness_mm,
                    web_height: input.web_height_mm,
                    web_thickness: input.web_thickness_mm,
                    web_count: input.web_count,
                    bottom_flange_width: input.bottom_flange_width_mm,
                    bottom_flange_thickness: input.bottom_flange_thickness_mm,
                    deck_thickness: input.deck_thickness * 1000.0,
                    fy: input.steel_fy,
                    ec: conc_design.ec,
                    fck: conc_design.fck,
                    fcd: conc_design.fcd,
                    fcu_k: input.concrete_grade,
                    ftd: conc_design.ftd,
                    span: max_span * 1000.0,
                    girder_spacing: input.girder_spacing * 1000.0,
                    deck_width: trib * 1000.0,
                    unbraced_length: if input.cross_spacing > 0.0 {
                        input.cross_spacing * 1000.0
                    } else {
                        max_span * 1000.0
                    },
                    stud_diameter: input.stud_diameter_mm,
                    stud_fu: input.stud_fu,
                    studs_per_row: input.studs_per_row,
                    stud_spacing: input.stud_spacing_mm,
                    rebar_area: input.deck_rebar_area,
                    // Temperature gradient stays at the design-panel
                    // default (0 = off) unless the user sets it there.
                    ..Default::default()
                });
                for &m in members {
                    data.members.push(CompositeAssign {
                        member: m.0,
                        section: g,
                        ..Default::default()
                    });
                }
            }
            data.combos_erection = vec![c_er];
            data.combos_wet_deck = vec![c_wet];
            data.combos_superimposed = vec![c_sup];
            data.combos_live = vec![c_live];
            data.combos_uls = vec![c_uls];
            l.composite = data;
            l.bridge = BridgeWizardData {
                kind: "composite".into(),
                psc: l.bridge.psc.clone(),
                composite: input.clone(),
                rc_slab: l.bridge.rc_slab.clone(),
                rc_frame_box: l.bridge.rc_frame_box.clone(),
                ownership: l.bridge.ownership.clone(),
                girder_lines: girder_lines.clone(),
                support_stations: sup_x.clone(),
            };
        })
        .map_err(|e| e.message())?;
    let summary = WizardSummary::of(&model, total, warnings);
    Ok(GeneratedBridge {
        model,
        summary,
        girder_lines,
        support_stations: sup_x,
    })
}

/// Deck cast zones: lists of segment indices in cast order.
fn cast_zones(input: &CompositeWizardInput, sts: &[Station], sup_x: &[f64]) -> Vec<Vec<usize>> {
    let n_seg = sts.len() - 1;
    if input.cast_sequence == DeckCastSequence::FullDeck {
        return vec![(0..n_seg).collect()];
    }
    // Zone boundaries every cast_zone_length, snapped to stations.
    let mut zones: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut start_x = 0.0;
    for seg in 0..n_seg {
        cur.push(seg);
        if sts[seg + 1].x - start_x >= input.cast_zone_length && seg + 1 < n_seg {
            zones.push(std::mem::take(&mut cur));
            start_x = sts[seg + 1].x;
        }
    }
    if !cur.is_empty() {
        zones.push(cur);
    }
    if input.cast_sequence == DeckCastSequence::PositiveThenPier {
        // Distance of the zone centre to the nearest interior support;
        // far (positive-moment) zones first.
        let interior: Vec<f64> = sup_x[1..sup_x.len() - 1].to_vec();
        if !interior.is_empty() {
            zones.sort_by(|a, b| {
                let dist = |z: &[usize]| {
                    let c = 0.5 * (sts[z[0]].x + sts[z[z.len() - 1] + 1].x);
                    interior
                        .iter()
                        .map(|s| (c - s).abs())
                        .fold(f64::INFINITY, f64::min)
                };
                dist(b).partial_cmp(&dist(a)).unwrap()
            });
        }
    }
    zones
}

// ── R.C. slab bridge wizard (0.18a) ──────────────────────────────────────
//
// Validates the wizard foundation (`wizard_foundation`): generation
// records ownership of every created object, regeneration replaces
// exactly those objects (manual edits refuse until confirmed), and
// the generation report lists every invented default with provenance
// plus a per-load-item accounting (self weight vs SIDL vs vehicle,
// so double counting is visible).
//
// Overlap verdict (checked against current main): the Plate wizard
// (rectangular mesh + edge supports), Meshed Design (Wood–Armer RC
// plate design), surface lanes / JTG vehicle and the PSC/composite
// SIDL+lane+combination pattern already exist; what was missing is
// the bridge semantics — span arrangement, bearing lines aligned to
// the mesh, haunch/edge thickening, SIDL pressure, surface lanes and
// design combinations in one generation.  This wizard reuses those
// paths; it does not add a second plate/lane/design engine.
//
// Partial: straight non-skew only; point bearings (no bearing
// stiffness / rotation / uplift); JTG lane load (qk+Pk) is NOT
// converted onto surface lanes — the moving case carries the JTG
// 550 kN vehicle only, named in the report; combination factors are
// GUI-editable wizard defaults (same values as the PSC D60
// defaults), not verified against a standard page in this round;
// no construction stages (cast-in-place slab on falsework assumed,
// named in the report).

/// R.C. slab wizard inputs (SI: m, kPa where noted).  Defaults are a
/// 13+16+13 m, 12 m wide cast-in-place slab — wizard defaults, not
/// code values; every field is editable in the dialog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RcSlabWizardInput {
    pub spans: Vec<f64>,
    pub width: f64,
    pub thickness: f64,
    /// Slab thickness at interior supports (haunch); = thickness for
    /// a prismatic slab.
    pub pier_thickness: f64,
    /// Haunch length each side of an interior support (m).
    pub haunch_length: f64,
    /// Edge strip width (m); 0 = no edge thickening.
    pub edge_width: f64,
    pub edge_thickness: f64,
    pub mesh_long: f64,
    pub mesh_trans: f64,
    pub concrete_grade: f64,
    pub bearing_spacing: f64,
    pub bearing_edge_offset: f64,
    /// Fixed-bearing support index; -1 = middle support.
    pub fixed_support: i32,
    /// Superimposed dead load pressure (kPa): surfacing + barriers
    /// spread over the deck; excludes slab self weight.
    pub sidl_kpa: f64,
    pub lane_count: u32,
    pub lane_width: f64,
    pub gamma_g: f64,
    pub gamma_q: f64,
    pub psi_f: f64,
}

impl Default for RcSlabWizardInput {
    fn default() -> Self {
        Self {
            spans: vec![13.0, 16.0, 13.0],
            width: 12.0,
            thickness: 0.70,
            pier_thickness: 0.95,
            haunch_length: 3.0,
            edge_width: 0.75,
            edge_thickness: 0.85,
            mesh_long: 1.0,
            mesh_trans: 1.0,
            concrete_grade: 40.0,
            bearing_spacing: 2.5,
            bearing_edge_offset: 1.0,
            fixed_support: -1,
            sidl_kpa: 3.5,
            lane_count: 2,
            lane_width: 3.5,
            gamma_g: 1.2,
            gamma_q: 1.4,
            psi_f: 0.7,
        }
    }
}

impl RcSlabWizardInput {
    pub fn validate(&self) -> Result<(), String> {
        check_spans(&self.spans)?;
        for (n, v) in [
            ("deck width", self.width),
            ("slab thickness", self.thickness),
            ("pier thickness", self.pier_thickness),
            ("mesh length (longitudinal)", self.mesh_long),
            ("mesh length (transverse)", self.mesh_trans),
            ("bearing spacing", self.bearing_spacing),
            ("lane width", self.lane_width),
        ] {
            pos(n, v)?;
        }
        for (n, v) in [
            ("haunch length", self.haunch_length),
            ("edge strip width", self.edge_width),
            ("edge thickness", self.edge_thickness),
            ("bearing edge offset", self.bearing_edge_offset),
            ("superimposed dead load", self.sidl_kpa),
        ] {
            nonneg(n, v)?;
        }
        if self.pier_thickness < self.thickness {
            return err(trf!(
                "pier thickness must be at least the slab thickness",
                "支点板厚不得小于跨中板厚"
            ));
        }
        if self.edge_width > 0.0 && self.edge_thickness < self.thickness {
            return err(trf!(
                "edge thickness must be at least the slab thickness",
                "边部板厚不得小于跨中板厚"
            ));
        }
        if 2.0 * self.edge_width >= self.width {
            return err(trf!(
                "edge strips meet or overlap across the deck width",
                "两侧边部加厚带相接或重叠"
            ));
        }
        if 2.0 * self.bearing_edge_offset >= self.width {
            return err(trf!(
                "bearing edge offset leaves no bearing line across the width",
                "支座边距过大，横向无支座线"
            ));
        }
        if self.lane_count == 0 || self.lane_count > 8 {
            return err(trf!(
                "lane count must be within [1, 8]",
                "车道数须在 [1, 8] 内"
            ));
        }
        if self.lane_count as f64 * self.lane_width > self.width {
            return err(trf!(
                "lanes ({} × {} m) exceed the deck width {} m",
                "车道（{} × {} m）超出桥面宽度 {} m",
                self.lane_count,
                self.lane_width,
                self.width
            ));
        }
        for (n, v, lo, hi) in [
            ("gamma_G", self.gamma_g, 0.5, 2.0),
            ("gamma_Q", self.gamma_q, 0.5, 2.5),
            ("psi_f", self.psi_f, 0.0, 1.0),
        ] {
            frac(n, v, lo, hi)?;
        }
        let grade = format!("C{}", self.concrete_grade.round() as i64);
        if material_db_lookup("JTG 3362-2018", &grade).is_none() {
            return err(trf!(
                "concrete grade {grade} is not in the JTG 3362 database",
                "混凝土等级 {grade} 不在 JTG 3362 材料库中"
            ));
        }
        if self.fixed_support >= (self.spans.len() + 1) as i32 {
            return err(trf!(
                "fixed support index out of range",
                "固定支座序号超出范围"
            ));
        }
        // Mesh size guard: refuse runaway grids by name.
        let total: f64 = self.spans.iter().sum();
        let nx = (total / self.mesh_long).ceil();
        let ny = (self.width / self.mesh_trans).ceil();
        if nx * ny > 60_000.0 {
            return err(trf!(
                "mesh would exceed 60000 plates; increase the mesh lengths",
                "网格将超过 60000 个板单元；请增大网格尺寸"
            ));
        }
        Ok(())
    }

    /// Bearing transverse positions (m from deck centre).
    pub fn bearing_ys(&self) -> Vec<f64> {
        let mut ys = Vec::new();
        let mut y = -self.width / 2.0 + self.bearing_edge_offset;
        while y <= self.width / 2.0 - self.bearing_edge_offset + 1e-9 {
            ys.push(y);
            y += self.bearing_spacing;
        }
        ys
    }

    fn thickness_at(&self, x: f64, y: f64) -> f64 {
        let mut t = self.thickness;
        if self.haunch_length > 0.0 && self.pier_thickness > self.thickness {
            let sup = support_xs(&self.spans);
            for &sx in &sup[1..sup.len() - 1] {
                let d = (x - sx).abs();
                if d < self.haunch_length {
                    let f = 1.0 - d / self.haunch_length;
                    t = t.max(self.thickness + (self.pier_thickness - self.thickness) * f);
                }
            }
        }
        if self.edge_width > 0.0 && y.abs() > self.width / 2.0 - self.edge_width {
            t = t.max(self.edge_thickness);
        }
        t
    }
}

fn unique_name(existing: &[String], base: &str) -> String {
    if !existing.iter().any(|n| n == base) {
        return base.into();
    }
    for i in 2.. {
        let cand = format!("{base} {i}");
        if !existing.iter().any(|n| n == &cand) {
            return cand;
        }
    }
    unreachable!()
}

/// Generate (or regenerate) the R.C. slab bridge into `model`,
/// replacing exactly the objects the previous slab generation owned.
/// `confirm_discard_edits` must be true to discard manual edits to
/// owned objects; otherwise regeneration refuses by name.
pub fn rc_slab_wizard(
    model: &EditModel,
    input: &RcSlabWizardInput,
    confirm_discard_edits: bool,
) -> Result<GeneratedBridge, String> {
    use crate::moving::{ChannelKind, SurfaceChannel, SurfaceLane, Vehicle, VehicleKind};
    use crate::plate::{PlateKind, PlatePressure, PressureDir};
    use crate::wizard_foundation::{
        DefaultProvenance, GenerationReport, WizardOwnership, prepare_regeneration,
    };

    input.validate()?;
    let (mut model, discarded) = prepare_regeneration(model, "rc_slab", confirm_discard_edits)?;
    let mut warnings: Vec<String> = Vec::new();
    if !discarded.is_empty() {
        warnings.push(trf!(
            "manual edits to wizard-owned objects were discarded on regeneration: {}",
            "重新生成时已丢弃对向导所有对象的手工修改：{}",
            discarded.join("; ")
        ));
    }
    warnings.push(trf!(
        "point bearings only (no bearing stiffness, rotation or uplift); straight non-skew slab (partial)",
        "仅点支座（无支座刚度、转动与脱空）；直桥无斜交（partial）"
    ));
    warnings.push(trf!(
        "moving case carries the JTG 550 kN vehicle on surface lanes; JTG lane load (qk+Pk) is not converted onto surface lanes (partial)",
        "移动工况为面车道上的 JTG 550 kN 车辆；JTG 车道荷载（qk+Pk）未换算到面车道（partial）"
    ));
    warnings.push(trf!(
        "no construction stages: cast-in-place slab on falsework assumed (partial)",
        "无施工阶段：按满堂支架现浇假定（partial）"
    ));
    let non_owned_elements = model.members().len() + model.plates().plates.len();
    if non_owned_elements > 0 {
        warnings.push(trf!(
            "the owned DL case self weight also includes {} pre-existing non-owned element(s)",
            "向导 DL 工况自重同时包含 {} 个既有非向导单元",
            non_owned_elements
        ));
    }

    let sup_x = support_xs(&input.spans);
    let total = *sup_x.last().unwrap();

    // Longitudinal stations: per-span division, support lines exact.
    let mut xs: Vec<f64> = Vec::new();
    let mut x0 = 0.0;
    for &l in &input.spans {
        let n = ((l / input.mesh_long).ceil() as usize).max(4);
        for k in 0..=n {
            if !xs.is_empty() && k == 0 {
                continue;
            }
            xs.push(x0 + l * k as f64 / n as f64);
        }
        x0 += l;
    }
    // Transverse lines: regular mesh + bearing lines + edge-strip
    // boundaries + lane boundaries, so bearings land on mesh nodes
    // and lane strips align with plate rows.
    let bearing_ys = input.bearing_ys();
    if bearing_ys.len() < 2 {
        return err(trf!(
            "bearing layout gives fewer than two bearings per support line",
            "支座布置使每条支承线少于两个支座"
        ));
    }
    let mut ys: Vec<f64> = Vec::new();
    let ny = ((input.width / input.mesh_trans).ceil() as usize).max(2);
    for j in 0..=ny {
        ys.push(-input.width / 2.0 + input.width * j as f64 / ny as f64);
    }
    ys.extend(bearing_ys.iter().copied());
    if input.edge_width > 0.0 {
        ys.push(-(input.width / 2.0 - input.edge_width));
        ys.push(input.width / 2.0 - input.edge_width);
    }
    let lane_centres: Vec<f64> = (0..input.lane_count)
        .map(|i| (i as f64 - (input.lane_count as f64 - 1.0) / 2.0) * input.lane_width)
        .collect();
    for &c in &lane_centres {
        ys.push(c - input.lane_width / 2.0);
        ys.push(c + input.lane_width / 2.0);
    }
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let min_dy = ys
        .windows(2)
        .map(|w| w[1] - w[0])
        .fold(f64::INFINITY, f64::min);
    if min_dy < 0.05 {
        warnings.push(trf!(
            "transverse mesh has a {:.3} m sliver row (bearing/lane/edge lines nearly coincide)",
            "横向网格存在 {:.3} m 窄条行（支座/车道/边部线接近重合）",
            min_dy
        ));
    }

    // Material (JTG database values, provenance in the report).
    let grade = format!("C{}", input.concrete_grade.round() as i64);
    let row = material_db_lookup("JTG 3362-2018", &grade).unwrap();
    let mat_names: Vec<String> = model.materials().iter().map(|m| m.name.clone()).collect();
    let mut mat_prop = MaterialProp::from_db(model.next_material_id(), row);
    mat_prop.name = unique_name(&mat_names, &format!("{grade} (RC slab)"));
    let density = mat_prop.density;
    let mat = model.add_material(mat_prop).map_err(|e| e.message())?;

    // Nodes + plates.
    let mut node_ids: Vec<Vec<NodeId>> = Vec::new();
    let mut owned_nodes: Vec<u32> = Vec::new();
    for &x in &xs {
        let mut row_ids = Vec::new();
        for &y in &ys {
            let id = model.add_node(x, y, 0.0).map_err(|e| e.message())?;
            owned_nodes.push(id.0);
            row_ids.push(id);
        }
        node_ids.push(row_ids);
    }
    let mut owned_plates: Vec<u32> = Vec::new();
    let mut plate_centroid: Vec<(u32, f64, f64)> = Vec::new();
    let mut volume = 0.0f64;
    let mut new_plates: Vec<crate::plate::EditPlate> = Vec::new();
    for i in 0..xs.len() - 1 {
        for j in 0..ys.len() - 1 {
            let quad = [
                node_ids[i][j],
                node_ids[i + 1][j],
                node_ids[i + 1][j + 1],
                node_ids[i][j + 1],
            ];
            let cx = 0.5 * (xs[i] + xs[i + 1]);
            let cy = 0.5 * (ys[j] + ys[j + 1]);
            let t = input.thickness_at(cx, cy);
            volume += t * (xs[i + 1] - xs[i]) * (ys[j + 1] - ys[j]);
            new_plates.push(crate::plate::EditPlate {
                id: 0, // allocated in the bulk edit below
                nodes: quad.iter().map(|n| n.0).collect(),
                thickness: t,
                material: Some(mat.0),
                kind: PlateKind::Thick,
                edge_releases: [false; 4],
            });
            plate_centroid.push((0, cx, cy));
        }
    }
    model
        .edit_plates(|d| {
            for (p, c) in new_plates.iter_mut().zip(plate_centroid.iter_mut()) {
                p.id = d.alloc_id();
                c.0 = p.id;
                owned_plates.push(p.id);
            }
            d.plates.extend(new_plates);
        })
        .map_err(|e| e.message())?;

    // Bearings on the support lines (mesh nodes by construction).
    let fixed_idx = if input.fixed_support < 0 {
        input.spans.len() / 2
    } else {
        input.fixed_support as usize
    };
    let mut n_supports = 0usize;
    for (si, &sx) in sup_x.iter().enumerate() {
        let i = xs
            .iter()
            .position(|&x| (x - sx).abs() < 1e-9)
            .expect("support station in mesh");
        for &by in &bearing_ys {
            let j = ys
                .iter()
                .position(|&y| (y - by).abs() < 1e-9)
                .expect("bearing line in mesh");
            model
                .set_support(node_ids[i][j], bearing(si == fixed_idx))
                .map_err(|e| e.message())?;
            n_supports += 1;
        }
    }

    // Load cases: DL (self weight) + SIDL (pressure, excludes slab
    // self weight — listed separately in the report).
    let case_names: Vec<String> = model.load_cases().iter().map(|c| c.name.clone()).collect();
    let dl = model
        .add_load_case(&unique_name(&case_names, "DL (RC slab)"))
        .map_err(|e| e.message())?;
    model
        .set_case_self_weight(dl, true)
        .map_err(|e| e.message())?;
    let case_names: Vec<String> = model.load_cases().iter().map(|c| c.name.clone()).collect();
    let sidl = model
        .add_load_case(&unique_name(&case_names, "SIDL (RC slab)"))
        .map_err(|e| e.message())?;
    if input.sidl_kpa > 0.0 {
        let plates = owned_plates.clone();
        model
            .edit_plates(|d| {
                for pid in plates {
                    d.pressures.push(PlatePressure {
                        plate: pid,
                        case: sidl.0,
                        p: -input.sidl_kpa * 1e3,
                        dir: PressureDir::GlobalZ,
                    });
                }
            })
            .map_err(|e| e.message())?;
    }

    // Surface lanes + JTG vehicle + moving case.
    let (lane_ids, vehicle_id, moving_id, channel_keys) = {
        let mv = &model.loads().moving;
        let next_lane = mv.surface_lanes.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        let next_vehicle = mv.vehicles.iter().map(|v| v.id).max().unwrap_or(0) + 1;
        let next_case = mv.cases.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        let lane_names: Vec<String> = mv.surface_lanes.iter().map(|l| l.name.clone()).collect();
        let mut lanes: Vec<SurfaceLane> = Vec::new();
        for (k, &c) in lane_centres.iter().enumerate() {
            let plates: Vec<u32> = plate_centroid
                .iter()
                .filter(|(_, _, cy)| (cy - c).abs() <= input.lane_width / 2.0 + 1e-9)
                .map(|(pid, _, _)| *pid)
                .collect();
            if plates.is_empty() {
                return err(trf!(
                    "lane {} contains no plates; refine the transverse mesh",
                    "第 {} 车道不含板单元；请加密横向网格",
                    k + 1
                ));
            }
            let centroid_y = plate_centroid
                .iter()
                .filter(|(pid, _, _)| plates.contains(pid))
                .map(|(_, _, cy)| cy)
                .sum::<f64>()
                / plates.len() as f64;
            lanes.push(SurfaceLane {
                id: next_lane + k as u32,
                name: unique_name(&lane_names, &format!("Slab lane {}", k + 1)),
                plates,
                heading_deg: 0.0,
                offset: c - centroid_y,
                width: input.lane_width,
                direction: LaneDirection::Both,
                distribution_width: 0.0,
            });
        }
        let lane_ids: Vec<u32> = lanes.iter().map(|l| l.id).collect();
        // Influence-surface channels (a surface-lane case refuses to
        // solve without selected channels): plate-centroid Mx/My at
        // each span midspan centre and Mx over interior supports.
        let mut channels: Vec<SurfaceChannel> = Vec::new();
        let nearest_plate = |tx: f64| -> u32 {
            plate_centroid
                .iter()
                .min_by(|a, b| {
                    let da = (a.1 - tx).powi(2) + a.2.powi(2);
                    let db = (b.1 - tx).powi(2) + b.2.powi(2);
                    da.partial_cmp(&db).unwrap()
                })
                .map(|(pid, _, _)| *pid)
                .unwrap_or(0)
        };
        for w in sup_x.windows(2) {
            let pid = nearest_plate(0.5 * (w[0] + w[1]));
            for component in [3u8, 4] {
                channels.push(SurfaceChannel {
                    kind: ChannelKind::PlateCentroid,
                    id: pid,
                    component,
                });
            }
        }
        for &sx in &sup_x[1..sup_x.len() - 1] {
            channels.push(SurfaceChannel {
                kind: ChannelKind::PlateCentroid,
                id: nearest_plate(sx),
                component: 3,
            });
        }
        channels.sort_by_key(|c| (c.id, c.component));
        channels.dedup();
        let channel_keys: Vec<String> = channels
            .iter()
            .map(|c| format!("plate:{}:{}", c.id, c.component))
            .collect();
        model
            .edit_loads(|l| {
                let mv = &mut l.moving;
                mv.surface_lanes.extend(lanes);
                for ch in channels {
                    if !mv.surface_channels.contains(&ch) {
                        mv.surface_channels.push(ch);
                    }
                }
                mv.vehicles.push(Vehicle {
                    id: next_vehicle,
                    name: "CH-CL (550 kN)".into(),
                    kind: VehicleKind::JtgTruck,
                    wheel_track: 1.8,
                });
                mv.cases.push(MovingLoadCase {
                    id: next_case,
                    name: "MV-SlabTruck".into(),
                    vehicle: next_vehicle,
                    lanes: Vec::new(),
                    min_lanes: 1,
                    max_lanes: lane_ids.len() as u32,
                    scale: 1.0,
                    span: 0.0,
                    lane_factors: true,
                    surface_lanes: lane_ids.clone(),
                    vehicle_class: None,
                });
                l.analysis.eigen = Some(crate::dynamics::EigenControl {
                    n_modes: 6,
                    ..Default::default()
                });
            })
            .map_err(|e| e.message())?;
        (lane_ids, next_vehicle, next_case, channel_keys)
    };

    // Combinations (factors GUI-editable, provenance below).
    let combo_names: Vec<String> = model
        .combinations()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    let mut owned_combos: Vec<u32> = Vec::new();
    for (base, g, q) in [
        ("ULS (RC slab)", input.gamma_g, Some(input.gamma_q)),
        ("FRQ (RC slab)", 1.0, Some(input.psi_f)),
        ("QP (RC slab)", 1.0, None),
    ] {
        let id = model
            .add_load_combination(&unique_name(&combo_names, base))
            .map_err(|e| e.message())?;
        model
            .set_combination_terms(
                id,
                vec![
                    ComboTerm {
                        case: dl,
                        factor: g,
                    },
                    ComboTerm {
                        case: sidl,
                        factor: g,
                    },
                ],
            )
            .map_err(|e| e.message())?;
        if let Some(q) = q {
            model
                .edit_loads(|l| {
                    l.combos.push(ComboExt {
                        combo: id.0,
                        kind: ComboKind::Add,
                        sub: Vec::new(),
                        dyn_terms: vec![DynTerm {
                            source: DynSource::Moving,
                            id: moving_id,
                            factor: q,
                        }],
                    })
                })
                .map_err(|e| e.message())?;
        }
        owned_combos.push(id.0);
    }

    // Generation report: full-list accounting + provenance.
    let g = model.gravity();
    let report = GenerationReport {
        kind: "rc_slab".into(),
        nodes: owned_nodes.len(),
        members: 0,
        plates: owned_plates.len(),
        materials: 1,
        sections: 0,
        supports: n_supports,
        load_cases: 2,
        combinations: owned_combos.len(),
        surface_lanes: lane_ids.len(),
        lanes: 0,
        vehicles: 1,
        moving_cases: 1,
        surface_channels: channel_keys.len(),
        load_items: vec![
            format!(
                "DL self weight: slab volume {:.2} m3 x density {:.0} kg/m3 x g {:.3} = {:.1} kN (plate self weight only; SIDL excludes it)",
                volume,
                density,
                g,
                volume * density * g / 1e3
            ),
            format!(
                "SIDL pressure {:.2} kPa on {} plates = {:.1} kN (surfacing + barriers spread; slab self weight not included)",
                input.sidl_kpa,
                owned_plates.len(),
                input.sidl_kpa * total * input.width
            ),
            "Vehicle: JTG 550 kN truck on surface lanes; JTG lane load (qk+Pk) not applied (partial)".into(),
        ],
        defaults: vec![
            DefaultProvenance {
                field: "concrete material".into(),
                value: grade.clone(),
                source: "JTG 3362-2018 material database".into(),
            },
            DefaultProvenance {
                field: "plate formulation".into(),
                value: "Thick (MITC4)".into(),
                source: "wizard default".into(),
            },
            DefaultProvenance {
                field: "SIDL pressure".into(),
                value: format!("{:.2} kPa", input.sidl_kpa),
                source: "wizard default (partial, editable)".into(),
            },
            DefaultProvenance {
                field: "combination factors".into(),
                value: format!(
                    "gamma_G {:.2}, gamma_Q {:.2}, psi_f {:.2}",
                    input.gamma_g, input.gamma_q, input.psi_f
                ),
                source: "wizard default, same values as PSC D60 defaults (partial, editable)".into(),
            },
            DefaultProvenance {
                field: "vehicle".into(),
                value: "JTG 550 kN truck, wheel track 1.8 m".into(),
                source: "existing vehicle library".into(),
            },
            DefaultProvenance {
                field: "eigen modes for impact factor".into(),
                value: "6".into(),
                source: "wizard default".into(),
            },
        ],
        warnings: warnings.clone(),
    };
    let mut ownership = WizardOwnership {
        kind: "rc_slab".into(),
        nodes: owned_nodes,
        members: Vec::new(),
        plates: owned_plates,
        materials: vec![mat.0],
        sections: Vec::new(),
        load_cases: vec![dl.0, sidl.0],
        combinations: owned_combos,
        surface_lanes: lane_ids,
        lanes: Vec::new(),
        vehicles: vec![vehicle_id],
        moving_cases: vec![moving_id],
        surface_channels: channel_keys,
        fingerprint: String::new(),
        report: report.clone(),
    };
    // Persist input + ownership first, then seal against the final
    // model (the fingerprint covers owned objects only).
    model
        .edit_loads(|l| {
            l.bridge.kind = "rc_slab".into();
            l.bridge.rc_slab = input.clone();
            l.bridge.support_stations = sup_x.clone();
            l.bridge.ownership.retain(|o| o.kind != "rc_slab");
            l.bridge.ownership.push(ownership.clone());
        })
        .map_err(|e| e.message())?;
    ownership.seal(&model)?;
    let fp = ownership.fingerprint.clone();
    model
        .edit_loads(|l| {
            if let Some(o) = l.bridge.ownership.iter_mut().find(|o| o.kind == "rc_slab") {
                o.fingerprint = fp;
            }
        })
        .map_err(|e| e.message())?;

    let summary = WizardSummary {
        nodes: report.nodes,
        members: report.members,
        sections: report.sections,
        materials: report.materials,
        supports: report.supports,
        tendons: 0,
        stages: 0,
        lanes: report.surface_lanes,
        load_cases: report.load_cases,
        combinations: report.combinations,
        total_length: total,
        warnings,
    };
    Ok(GeneratedBridge {
        model,
        summary,
        girder_lines: Vec::new(),
        support_stations: sup_x,
    })
}

// ── R.C. frame/box wizard + deck overhang loads (0.18b) ─────────────────
//
// Second consumer of the wizard foundation.  Draft by 齐德龙
// (frame_box_overhang.rs, 242 lines, SHA-256 b846a05f…) audited
// against the 0.18a foundation: its parameter set, validation,
// pier-stiffness and overhang hand formulas and all-partial
// provenance are adopted; its standalone ownership enum is dropped
// (the foundation record supersedes it), its unnamed DraftError is
// replaced by named bilingual refusals, and single-span/no-lane/
// no-combination scope is widened to the slab wizard's pattern
// (spans, SIDL, lanes, ULS/FRQ/QP).  His file:line evidence was
// from the 74ef1ac package; integration was checked against
// current main + 0.18a (foundation interface, moving-id allocation,
// member-load fingerprint coverage added in this round).
//
// Deck Overhang Loads caliber (locked): formwork + construction
// live load + eccentric torsion increment only.  The wet deck
// weight is NOT included (`wet_deck_included` is always false in
// the report): it belongs to DL self weight / SIDL, and counting
// it here would double-count.  The overhang load is its own load
// case, excluded from combinations by default; including it is an
// explicit GUI switch, named in the generation report either way.
//
// Partial: single spine beam (no transverse grillage / box cells),
// piers/walls at every support line, soil spring is one diagonal
// stiffness (kx = kz) at pier bases, no construction stages,
// combination factors and overhang defaults are unverified wizard
// defaults (provenance in the report).

/// Deck-overhang hand quantities (SI in, N/m and N·m/m out).
/// Adopted from the audited draft; `wet_deck_included` is always
/// false — wet deck weight stays in DL/SIDL, never double-counted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeckOverhangLoads {
    pub line_load_n_m: f64,
    pub torque_n_m_per_m: f64,
    pub wet_deck_included: bool,
}

pub fn deck_overhang_loads(
    formwork_kn_m: f64,
    construction_live_kn_m: f64,
    eccentricity_m: f64,
) -> DeckOverhangLoads {
    let line = (formwork_kn_m + construction_live_kn_m) * 1e3;
    DeckOverhangLoads {
        line_load_n_m: line,
        torque_n_m_per_m: line * eccentricity_m,
        wet_deck_included: false,
    }
}

/// Pier lateral stiffness hand-check quantity, k = 12EI/h³
/// (both ends fixed).  Report对照 only; the solver computes the
/// real frame stiffness.
pub fn pier_lateral_stiffness_n_m(e_pa: f64, width: f64, thickness: f64, height: f64) -> f64 {
    let inertia = width * thickness.powi(3) / 12.0;
    12.0 * e_pa * inertia / height.powi(3)
}

/// R.C. frame/box wizard inputs (SI: m, kN/m where noted).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RcFrameBoxWizardInput {
    pub spans: Vec<f64>,
    pub width: f64,
    pub beam_depth: f64,
    pub pier_height: f64,
    pub pier_thickness: f64,
    pub segment_length: f64,
    pub concrete_grade: f64,
    /// Pier–girder rigid joint; false pins pier-top ry
    /// (frame-plane hinge; transverse rz stays rigid).
    pub rigid_joint: bool,
    /// Soil spring at pier bases (kN/m, kx = kz); 0 = fixed bases.
    pub soil_spring_kn_m: f64,
    pub sidl_kn_m: f64,
    pub lane_count: u32,
    pub lane_width: f64,
    pub class_ii: bool,
    /// Deck overhang (cantilever) length each side (m).
    pub overhang_length: f64,
    pub formwork_kn_m: f64,
    pub construction_live_kn_m: f64,
    /// Resultant eccentricity from the spine centreline (m).
    pub overhang_eccentricity: f64,
    /// Both sides loaded: vertical load doubles, torsion cancels.
    pub overhang_both_sides: bool,
    /// Explicit switch: include the overhang case in combinations.
    /// Default false (independent construction load group).
    pub include_overhang_in_combos: bool,
    pub gamma_g: f64,
    pub gamma_q: f64,
    pub psi_f: f64,
}

impl Default for RcFrameBoxWizardInput {
    fn default() -> Self {
        Self {
            spans: vec![16.0, 20.0, 16.0],
            width: 12.0,
            beam_depth: 1.2,
            pier_height: 6.0,
            pier_thickness: 0.8,
            segment_length: 2.0,
            concrete_grade: 40.0,
            rigid_joint: true,
            soil_spring_kn_m: 0.0,
            sidl_kn_m: 40.0,
            lane_count: 2,
            lane_width: 3.5,
            class_ii: false,
            overhang_length: 2.0,
            formwork_kn_m: 1.5,
            construction_live_kn_m: 2.5,
            overhang_eccentricity: 1.0,
            overhang_both_sides: false,
            include_overhang_in_combos: false,
            gamma_g: 1.2,
            gamma_q: 1.4,
            psi_f: 0.7,
        }
    }
}

impl RcFrameBoxWizardInput {
    pub fn validate(&self) -> Result<(), String> {
        check_spans(&self.spans)?;
        for (n, v) in [
            ("deck width", self.width),
            ("beam depth", self.beam_depth),
            ("pier height", self.pier_height),
            ("pier thickness", self.pier_thickness),
            ("segment length", self.segment_length),
            ("lane width", self.lane_width),
            ("overhang length", self.overhang_length),
        ] {
            pos(n, v)?;
        }
        for (n, v) in [
            ("soil spring stiffness", self.soil_spring_kn_m),
            ("superimposed dead load", self.sidl_kn_m),
            ("formwork load", self.formwork_kn_m),
            ("construction live load", self.construction_live_kn_m),
            ("overhang eccentricity", self.overhang_eccentricity),
        ] {
            nonneg(n, v)?;
        }
        let min_span = self.spans.iter().cloned().fold(f64::INFINITY, f64::min);
        if self.beam_depth >= min_span {
            return err(trf!(
                "beam depth must be less than the shortest span",
                "梁高必须小于最小跨径"
            ));
        }
        if self.pier_thickness >= min_span {
            return err(trf!(
                "pier thickness must be less than the shortest span",
                "墩厚必须小于最小跨径"
            ));
        }
        if self.overhang_eccentricity > self.overhang_length + self.width / 2.0 {
            return err(trf!(
                "overhang eccentricity exceeds overhang length plus half deck width",
                "悬臂荷载偏心距超过悬臂长加半幅桥宽"
            ));
        }
        if self.lane_count == 0 || self.lane_count > 8 {
            return err(trf!(
                "lane count must be within [1, 8]",
                "车道数须在 [1, 8] 内"
            ));
        }
        if self.lane_count as f64 * self.lane_width > self.width {
            return err(trf!(
                "lanes ({} × {} m) exceed the deck width {} m",
                "车道（{} × {} m）超出桥面宽度 {} m",
                self.lane_count,
                self.lane_width,
                self.width
            ));
        }
        for (n, v, lo, hi) in [
            ("gamma_G", self.gamma_g, 0.5, 2.0),
            ("gamma_Q", self.gamma_q, 0.5, 2.5),
            ("psi_f", self.psi_f, 0.0, 1.0),
        ] {
            frac(n, v, lo, hi)?;
        }
        let grade = format!("C{}", self.concrete_grade.round() as i64);
        if material_db_lookup("JTG 3362-2018", &grade).is_none() {
            return err(trf!(
                "concrete grade {grade} is not in the JTG 3362 database",
                "混凝土等级 {grade} 不在 JTG 3362 材料库中"
            ));
        }
        Ok(())
    }
}

/// Generate (or regenerate) the R.C. frame/box bridge into `model`,
/// replacing exactly the objects the previous frame/box generation
/// owned.  See [`rc_slab_wizard`] for the regeneration contract.
pub fn rc_frame_box_wizard(
    model: &EditModel,
    input: &RcFrameBoxWizardInput,
    confirm_discard_edits: bool,
) -> Result<GeneratedBridge, String> {
    use crate::edit_model::{EndFixity, NodalLoadSpec};
    use crate::wizard_foundation::{
        DefaultProvenance, GenerationReport, WizardOwnership, prepare_regeneration,
    };

    input.validate()?;
    let (mut model, discarded) =
        prepare_regeneration(model, "rc_frame_box", confirm_discard_edits)?;
    let mut warnings: Vec<String> = Vec::new();
    if !discarded.is_empty() {
        warnings.push(trf!(
            "manual edits to wizard-owned objects were discarded on regeneration: {}",
            "重新生成时已丢弃对向导所有对象的手工修改：{}",
            discarded.join("; ")
        ));
    }
    warnings.push(trf!(
        "single spine beam with piers/walls at every support line; no transverse grillage or box cells (partial)",
        "单脊梁模型，墩/墙位于每条支承线；无横向格栅与箱室（partial）"
    ));
    warnings.push(trf!(
        "deck overhang load counts formwork + construction live load + eccentric torsion only; wet deck weight is in DL/SIDL and is not double-counted",
        "悬臂板荷载只计模板+施工活载+偏心扭矩增量；桥面板湿重在 DL/SIDL 中，不重复计"
    ));
    if input.overhang_both_sides {
        warnings.push(trf!(
            "overhang loaded on both sides: vertical load doubles and eccentric torsion cancels",
            "悬臂两侧同时加载：竖向荷载加倍，偏心扭矩抵消"
        ));
    }
    if input.soil_spring_kn_m > 0.0 {
        warnings.push(trf!(
            "soil spring is one diagonal stiffness (kx = kz) at pier bases; no embedment or group effect (partial)",
            "土弹簧为墩底单刚度（kx = kz）；无埋深与群桩效应（partial）"
        ));
    }
    let non_owned_elements = model.members().len() + model.plates().plates.len();
    if non_owned_elements > 0 {
        warnings.push(trf!(
            "the owned DL case self weight also includes {} pre-existing non-owned element(s)",
            "向导 DL 工况自重同时包含 {} 个既有非向导单元",
            non_owned_elements
        ));
    }

    let sup_x = support_xs(&input.spans);
    let total = *sup_x.last().unwrap();
    let sts = stations(&input.spans, input.segment_length, 4, &[]);

    let grade = format!("C{}", input.concrete_grade.round() as i64);
    let row = material_db_lookup("JTG 3362-2018", &grade).unwrap();
    let mat_names: Vec<String> = model.materials().iter().map(|m| m.name.clone()).collect();
    let mut mat_prop = MaterialProp::from_db(model.next_material_id(), row);
    mat_prop.name = unique_name(&mat_names, &format!("{grade} (RC frame/box)"));
    let (e_pa, density) = (mat_prop.e, mat_prop.density);
    let mat = model.add_material(mat_prop).map_err(|e| e.message())?;

    let sec_names: Vec<String> = model.sections().iter().map(|s| s.name.clone()).collect();
    let beam_sec = model
        .add_section(
            &unique_name(&sec_names, "Frame beam"),
            SectionShape::User(UserShape::SolidRect {
                b: input.width,
                h: input.beam_depth,
            }),
        )
        .map_err(|e| e.message())?;
    let sec_names: Vec<String> = model.sections().iter().map(|s| s.name.clone()).collect();
    let pier_sec = model
        .add_section(
            &unique_name(&sec_names, "Frame pier"),
            SectionShape::User(UserShape::SolidRect {
                b: input.width,
                h: input.pier_thickness,
            }),
        )
        .map_err(|e| e.message())?;

    let mut owned_nodes: Vec<u32> = Vec::new();
    let mut beam_nodes: Vec<NodeId> = Vec::new();
    for st in &sts {
        let id = model.add_node(st.x, 0.0, 0.0).map_err(|e| e.message())?;
        owned_nodes.push(id.0);
        beam_nodes.push(id);
    }
    let mut owned_members: Vec<u32> = Vec::new();
    let mut girder: Vec<MemberId> = Vec::new();
    for w in beam_nodes.windows(2) {
        let id = model.add_member(w[0], w[1]).map_err(|e| e.message())?;
        model
            .assign_properties(&[id], Some(mat), Some(beam_sec))
            .map_err(|e| e.message())?;
        owned_members.push(id.0);
        girder.push(id);
    }
    // Piers/walls at every support line.
    let mut n_supports = 0usize;
    for (i, st) in sts.iter().enumerate() {
        if st.support.is_none() {
            continue;
        }
        let base = model
            .add_node(st.x, 0.0, -input.pier_height)
            .map_err(|e| e.message())?;
        owned_nodes.push(base.0);
        let pier = model
            .add_member(beam_nodes[i], base)
            .map_err(|e| e.message())?;
        model
            .assign_properties(&[pier], Some(mat), Some(pier_sec))
            .map_err(|e| e.message())?;
        if !input.rigid_joint {
            model
                .set_member_releases(
                    pier,
                    [
                        EndFixity::Rigid,
                        EndFixity::Pin,
                        EndFixity::Rigid,
                        EndFixity::Rigid,
                        EndFixity::Rigid,
                        EndFixity::Rigid,
                    ],
                )
                .map_err(|e| e.message())?;
        }
        owned_members.push(pier.0);
        if input.soil_spring_kn_m > 0.0 {
            // Transverse + torsional restraint rigid; longitudinal
            // and vertical on the soil spring.
            model
                .set_support(
                    base,
                    SupportSpec::custom([None, Some(0.0), None, Some(0.0), Some(0.0), Some(0.0)]),
                )
                .map_err(|e| e.message())?;
            let k = input.soil_spring_kn_m * 1e3;
            model
                .edit_boundary(|d| {
                    d.point_springs.push(crate::boundary::PointSpring {
                        node: base.0,
                        k: [k, 0.0, k, 0.0, 0.0, 0.0],
                        kind: crate::boundary::SpringKind::Linear,
                    })
                })
                .map_err(|e| e.message())?;
        } else {
            model
                .set_support(base, SupportSpec::fixed())
                .map_err(|e| e.message())?;
        }
        n_supports += 1;
    }

    // Load cases: DL / SIDL / Deck overhang (independent group).
    let case_names: Vec<String> = model.load_cases().iter().map(|c| c.name.clone()).collect();
    let dl = model
        .add_load_case(&unique_name(&case_names, "DL (RC frame/box)"))
        .map_err(|e| e.message())?;
    model
        .set_case_self_weight(dl, true)
        .map_err(|e| e.message())?;
    let case_names: Vec<String> = model.load_cases().iter().map(|c| c.name.clone()).collect();
    let sidl = model
        .add_load_case(&unique_name(&case_names, "SIDL (RC frame/box)"))
        .map_err(|e| e.message())?;
    model.set_active_case(sidl).map_err(|e| e.message())?;
    for &id in &girder {
        model
            .set_member_uniform_load(
                id,
                MemberUniformLoad3D {
                    qx: 0.0,
                    qy: 0.0,
                    qz: -input.sidl_kn_m * 1e3,
                },
            )
            .map_err(|e| e.message())?;
    }
    let case_names: Vec<String> = model.load_cases().iter().map(|c| c.name.clone()).collect();
    let overhang_case = model
        .add_load_case(&unique_name(&case_names, "Deck overhang"))
        .map_err(|e| e.message())?;
    let oh = deck_overhang_loads(
        input.formwork_kn_m,
        input.construction_live_kn_m,
        input.overhang_eccentricity,
    );
    let sides = if input.overhang_both_sides { 2.0 } else { 1.0 };
    model
        .set_active_case(overhang_case)
        .map_err(|e| e.message())?;
    for &id in &girder {
        model
            .set_member_uniform_load(
                id,
                MemberUniformLoad3D {
                    qx: 0.0,
                    qy: 0.0,
                    qz: -oh.line_load_n_m * sides,
                },
            )
            .map_err(|e| e.message())?;
    }
    if !input.overhang_both_sides && oh.torque_n_m_per_m != 0.0 {
        // Eccentric torsion as lumped nodal mx by tributary length.
        for (i, st) in sts.iter().enumerate() {
            let left = if i == 0 { 0.0 } else { st.x - sts[i - 1].x };
            let right = if i + 1 == sts.len() {
                0.0
            } else {
                sts[i + 1].x - st.x
            };
            let trib = 0.5 * (left + right);
            model
                .set_nodal_load(
                    beam_nodes[i],
                    NodalLoadSpec::new(0.0, 0.0, 0.0, -oh.torque_n_m_per_m * trib, 0.0, 0.0),
                )
                .map_err(|e| e.message())?;
        }
    }
    model
        .set_active_case(LoadCaseId(0))
        .map_err(|e| e.message())?;

    // Traffic lanes on the spine chain (ids allocated after any
    // existing moving data — generation into a non-empty model).
    let (lane_ids, vehicle_ids, moving_ids) = {
        let mv = &model.loads().moving;
        let next_lane = mv.lanes.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        let next_vehicle = mv.vehicles.iter().map(|v| v.id).max().unwrap_or(0) + 1;
        let next_case = mv.cases.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        let chain: Vec<u32> = girder.iter().map(|m| m.0).collect();
        let class = if input.class_ii {
            JtgClass::II
        } else {
            JtgClass::I
        };
        let mut lanes: Vec<TrafficLane> = Vec::new();
        for (k, ecc) in lane_eccentricities(input.lane_count, input.lane_width)
            .into_iter()
            .enumerate()
        {
            lanes.push(TrafficLane {
                id: next_lane + k as u32,
                name: format!("Frame lane {}", k + 1),
                members: chain.clone(),
                eccentricity: ecc,
                width: input.lane_width,
                direction: LaneDirection::Both,
                subdivisions: 4,
            });
        }
        let lane_ids: Vec<u32> = lanes.iter().map(|l| l.id).collect();
        let vehicle_ids = vec![next_vehicle, next_vehicle + 1];
        let moving_ids = vec![next_case, next_case + 1];
        model
            .edit_loads(|l| {
                let mv = &mut l.moving;
                mv.lanes.extend(lanes);
                mv.vehicles.push(Vehicle {
                    id: vehicle_ids[0],
                    name: if input.class_ii {
                        "CH-CD (Class II)".into()
                    } else {
                        "CH-CD (Class I)".into()
                    },
                    kind: VehicleKind::JtgLane { class },
                    wheel_track: 1.8,
                });
                mv.vehicles.push(Vehicle {
                    id: vehicle_ids[1],
                    name: "CH-CL (550 kN)".into(),
                    kind: VehicleKind::JtgTruck,
                    wheel_track: 1.8,
                });
                for (id, name, vehicle) in [
                    (moving_ids[0], "MV-FrameLane", vehicle_ids[0]),
                    (moving_ids[1], "MV-FrameTruck", vehicle_ids[1]),
                ] {
                    mv.cases.push(MovingLoadCase {
                        id,
                        name: name.into(),
                        vehicle,
                        lanes: lane_ids.clone(),
                        min_lanes: 1,
                        max_lanes: lane_ids.len() as u32,
                        scale: 1.0,
                        span: 0.0,
                        lane_factors: true,
                        surface_lanes: Vec::new(),
                        vehicle_class: None,
                    });
                }
                l.analysis.eigen = Some(crate::dynamics::EigenControl {
                    n_modes: 6,
                    ..Default::default()
                });
            })
            .map_err(|e| e.message())?;
        (lane_ids, vehicle_ids, moving_ids)
    };

    // Combinations; overhang excluded unless explicitly switched in.
    let combo_names: Vec<String> = model
        .combinations()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    let mut owned_combos: Vec<u32> = Vec::new();
    for (base, g, q) in [
        ("ULS (RC frame/box)", input.gamma_g, Some(input.gamma_q)),
        ("FRQ (RC frame/box)", 1.0, Some(input.psi_f)),
        ("QP (RC frame/box)", 1.0, None),
    ] {
        let id = model
            .add_load_combination(&unique_name(&combo_names, base))
            .map_err(|e| e.message())?;
        let mut terms = vec![
            ComboTerm {
                case: dl,
                factor: g,
            },
            ComboTerm {
                case: sidl,
                factor: g,
            },
        ];
        if input.include_overhang_in_combos {
            terms.push(ComboTerm {
                case: overhang_case,
                factor: g,
            });
        }
        model
            .set_combination_terms(id, terms)
            .map_err(|e| e.message())?;
        if let Some(q) = q {
            model
                .edit_loads(|l| {
                    l.combos.push(ComboExt {
                        combo: id.0,
                        kind: ComboKind::Add,
                        sub: Vec::new(),
                        dyn_terms: moving_ids
                            .iter()
                            .map(|&mid| DynTerm {
                                source: DynSource::Moving,
                                id: mid,
                                factor: q,
                            })
                            .collect(),
                    })
                })
                .map_err(|e| e.message())?;
        }
        owned_combos.push(id.0);
    }

    let g = model.gravity();
    let beam_weight = input.width * input.beam_depth * total * density * g;
    let pier_weight = input.width
        * input.pier_thickness
        * input.pier_height
        * (input.spans.len() + 1) as f64
        * density
        * g;
    let k_pier =
        pier_lateral_stiffness_n_m(e_pa, input.width, input.pier_thickness, input.pier_height);
    let report = GenerationReport {
        kind: "rc_frame_box".into(),
        nodes: owned_nodes.len(),
        members: owned_members.len(),
        plates: 0,
        materials: 1,
        sections: 2,
        supports: n_supports,
        load_cases: 3,
        combinations: owned_combos.len(),
        surface_lanes: 0,
        lanes: lane_ids.len(),
        vehicles: vehicle_ids.len(),
        moving_cases: moving_ids.len(),
        surface_channels: 0,
        load_items: vec![
            format!(
                "DL self weight: beam {:.1} kN + piers {:.1} kN (SIDL and overhang exclude it)",
                beam_weight / 1e3,
                pier_weight / 1e3
            ),
            format!(
                "SIDL {:.1} kN/m x {:.1} m = {:.1} kN (surfacing + barriers; beam self weight not included)",
                input.sidl_kn_m,
                total,
                input.sidl_kn_m * total
            ),
            format!(
                "Deck overhang: (formwork {:.2} + construction live {:.2}) kN/m x {} side(s) = {:.2} kN/m, eccentric torsion {:.2} kN·m/m; wet deck weight NOT included (in DL/SIDL, wet_deck_included=false); {} combinations",
                input.formwork_kn_m,
                input.construction_live_kn_m,
                sides as u32,
                oh.line_load_n_m * sides / 1e3,
                if input.overhang_both_sides {
                    0.0
                } else {
                    oh.torque_n_m_per_m / 1e3
                },
                if input.include_overhang_in_combos {
                    "included in"
                } else {
                    "excluded from (independent load group)"
                }
            ),
            format!(
                "Pier lateral stiffness hand check 12EI/h^3 = {:.3} MN/m per pier (report only)",
                k_pier / 1e6
            ),
        ],
        defaults: vec![
            DefaultProvenance {
                field: "concrete material".into(),
                value: grade.clone(),
                source: "JTG 3362-2018 material database".into(),
            },
            DefaultProvenance {
                field: "beam depth / span".into(),
                value: format!("{:.2} m", input.beam_depth),
                source: "wizard default, experience ratio (partial, editable)".into(),
            },
            DefaultProvenance {
                field: "soil spring".into(),
                value: if input.soil_spring_kn_m > 0.0 {
                    format!("{:.0} kN/m (kx = kz)", input.soil_spring_kn_m)
                } else {
                    "none (fixed bases)".into()
                },
                source: "user input; wizard assumes no ground stiffness (partial)".into(),
            },
            DefaultProvenance {
                field: "formwork load".into(),
                value: format!("{:.2} kN/m", input.formwork_kn_m),
                source: "wizard default (partial, editable)".into(),
            },
            DefaultProvenance {
                field: "construction live load".into(),
                value: format!("{:.2} kN/m", input.construction_live_kn_m),
                source: "wizard default (partial, editable)".into(),
            },
            DefaultProvenance {
                field: "overhang eccentricity".into(),
                value: format!("{:.2} m", input.overhang_eccentricity),
                source: "wizard default, resultant simplification (partial, editable)".into(),
            },
            DefaultProvenance {
                field: "combination factors".into(),
                value: format!(
                    "gamma_G {:.2}, gamma_Q {:.2}, psi_f {:.2}",
                    input.gamma_g, input.gamma_q, input.psi_f
                ),
                source: "wizard default, same values as PSC D60 defaults (partial, editable)"
                    .into(),
            },
        ],
        warnings: warnings.clone(),
    };
    let mut ownership = WizardOwnership {
        kind: "rc_frame_box".into(),
        nodes: owned_nodes,
        members: owned_members,
        plates: Vec::new(),
        materials: vec![mat.0],
        sections: vec![beam_sec.0, pier_sec.0],
        load_cases: vec![dl.0, sidl.0, overhang_case.0],
        combinations: owned_combos,
        surface_lanes: Vec::new(),
        lanes: lane_ids.clone(),
        vehicles: vehicle_ids,
        moving_cases: moving_ids,
        surface_channels: Vec::new(),
        fingerprint: String::new(),
        report: report.clone(),
    };
    model
        .edit_loads(|l| {
            l.bridge.kind = "rc_frame_box".into();
            l.bridge.rc_frame_box = input.clone();
            l.bridge.support_stations = sup_x.clone();
            l.bridge.girder_lines = vec![girder.iter().map(|m| m.0).collect()];
            l.bridge.ownership.retain(|o| o.kind != "rc_frame_box");
            l.bridge.ownership.push(ownership.clone());
        })
        .map_err(|e| e.message())?;
    ownership.seal(&model)?;
    let fp = ownership.fingerprint.clone();
    model
        .edit_loads(|l| {
            if let Some(o) = l
                .bridge
                .ownership
                .iter_mut()
                .find(|o| o.kind == "rc_frame_box")
            {
                o.fingerprint = fp;
            }
        })
        .map_err(|e| e.message())?;

    let summary = WizardSummary {
        nodes: report.nodes,
        members: report.members,
        sections: report.sections,
        materials: report.materials,
        supports: report.supports,
        tendons: 0,
        stages: 0,
        lanes: lane_ids.len(),
        load_cases: report.load_cases,
        combinations: report.combinations,
        total_length: total,
        warnings,
    };
    Ok(GeneratedBridge {
        model,
        summary,
        girder_lines: vec![girder.iter().map(|m| m.0).collect()],
        support_stations: sup_x,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_state::Project;

    fn solve(model: EditModel) -> Project {
        let mut p = Project::empty();
        p.load_model("wizard".into(), model);
        p.solve().expect("wizard model solves");
        p
    }

    #[test]
    fn psc_default_solves_reactions_balance_and_design_runs() {
        let input = PscBoxWizardInput::default();
        let built = psc_box_wizard(&input).unwrap();
        assert_eq!(built.summary.total_length, 100.0);
        assert!(built.summary.tendons >= 5, "{:?}", built.summary);
        assert!(built.summary.stages >= 5);
        assert_eq!(built.summary.lanes, 2);
        // Hand sanity: total vertical reaction under DL+SIDL equals the
        // girder self weight + SIDL (no piers in the default).
        let weight: f64 = built
            .model
            .members()
            .iter()
            .map(|m| built.model.member_self_weight(m.id).unwrap())
            .sum::<f64>()
            + input.sidl_kn_m * 1e3 * 100.0;
        let p = solve(built.model);
        let an = p.analysis.as_ref().unwrap();
        let mut rz = 0.0;
        for case in &an.cases {
            for i in 0..case.result.n_nodes {
                rz += case.result.reactions[i * 6 + 2];
            }
        }
        assert!(
            (rz - weight).abs() / weight < 0.01,
            "reactions {rz} vs weight {weight}"
        );
        // Midspan moment order: DL case, member near x=50, |My| in the
        // 10–60 MN·m band for a 40 m span box (w ≈ 200 kN/m).
        let dl = &an.cases[0].result;
        let model = p.model.as_ref().unwrap();
        let mid = model
            .members()
            .iter()
            .position(|m| {
                let x = model.node(m.node_i).unwrap().x;
                (47.0..50.0).contains(&x)
            })
            .unwrap();
        let my = dl.member_end_forces[mid][4].abs();
        assert!((5.0e6..80.0e6).contains(&my), "midspan |My| = {my}");
        assert!(an.stages.is_some());
        assert!(an.moving.is_some());
        // PSC design runs on the generated data.
        let res = crate::psc_design::run(model, an).expect("PSC design runs");
        assert!(!res.rows.is_empty());
        // Wizard inputs persist.
        let s = serde_json::to_string(&model.loads().bridge).unwrap();
        let back: BridgeWizardData = serde_json::from_str(&s).unwrap();
        assert_eq!(back.kind, "psc");
        assert_eq!(back.psc.spans, vec![30.0, 40.0, 30.0]);
    }

    #[test]
    fn psc_single_span_and_cantilever_solve() {
        let single = PscBoxWizardInput {
            spans: vec![35.0],
            depth_pier: 2.2,
            ..Default::default()
        };
        let built = psc_box_wizard(&single).unwrap();
        let p = solve(built.model);
        assert!(p.analysis.as_ref().unwrap().stages.is_some());

        let cant = PscBoxWizardInput {
            construction: PscConstruction::Cantilever,
            integral_piers: true,
            spans: vec![40.0, 70.0, 40.0],
            depth_mid: 2.8,
            depth_pier: 4.2,
            segment_length: 3.5,
            ..Default::default()
        };
        let built = psc_box_wizard(&cant).unwrap();
        assert!(built.summary.stages >= 6, "{:?}", built.summary);
        let p = solve(built.model);
        let an = p.analysis.as_ref().unwrap();
        assert!(an.stages.is_some());
        let res = crate::psc_design::run(p.model.as_ref().unwrap(), an).unwrap();
        assert!(!res.rows.is_empty());
        // Cantilever without integral piers is rejected with a reason.
        let bad = PscBoxWizardInput {
            construction: PscConstruction::Cantilever,
            integral_piers: false,
            ..Default::default()
        };
        assert!(psc_box_wizard(&bad).is_err());
    }

    #[test]
    fn composite_default_solves_and_design_ratios() {
        let input = CompositeWizardInput::default();
        let built = composite_wizard(&input).unwrap();
        assert_eq!(built.girder_lines.len(), 4);
        assert!(built.summary.stages >= 5, "{:?}", built.summary);
        assert_eq!(built.summary.lanes, 3);
        let model = built.model;
        assert_eq!(model.loads().composite.sections.len(), 4);
        assert!(!model.loads().composite.members.is_empty());
        let p = solve(model);
        let an = p.analysis.as_ref().unwrap();
        assert!(an.stages.is_some(), "stage analysis runs");
        assert!(an.moving.is_some());
        let res = crate::composite_design::run(p.model.as_ref().unwrap(), an)
            .expect("composite design runs");
        assert!(!res.members.is_empty());
        assert!(
            res.members
                .iter()
                .all(|m| m.ratio.is_finite() && m.ratio > 0.0),
            "ratios: {:?}",
            res.members.iter().map(|m| m.ratio).collect::<Vec<_>>()
        );
        let worst = res
            .members
            .iter()
            .max_by(|a, b| a.ratio.partial_cmp(&b.ratio).unwrap())
            .unwrap();
        eprintln!(
            "composite wizard: {} members, max ratio {:.3} ({} {}), NG {}",
            res.members.len(),
            worst.ratio,
            worst.governing,
            worst.governing_end,
            res.n_ng()
        );
        for r in res.rows.iter().filter(|r| r.ratio > 1.0).take(4) {
            eprintln!(
                "  NG member {} {} {} ratio {:.3} demand {:.4} capacity {:.4} combo {}",
                r.member, r.end, r.label, r.ratio, r.demand, r.capacity, r.combo
            );
        }
    }

    #[test]
    fn composite_box_single_span_solves() {
        let input = CompositeWizardInput {
            spans: vec![30.0],
            web_count: 2,
            girder_count: 2,
            girder_spacing: 4.5,
            lane_count: 2,
            cast_sequence: DeckCastSequence::FullDeck,
            ..Default::default()
        };
        let built = composite_wizard(&input).unwrap();
        let p = solve(built.model);
        assert!(p.analysis.as_ref().unwrap().stages.is_some());
    }

    #[test]
    fn rc_slab_generates_reconciles_and_balances() {
        let input = RcSlabWizardInput::default();
        let built = rc_slab_wizard(&EditModel::new(), &input, false).unwrap();
        let m = &built.model;
        let o = &m.loads().bridge.ownership[0];
        assert_eq!(o.kind, "rc_slab");
        assert!(
            o.report.reconcile(o).is_empty(),
            "{:?}",
            o.report.reconcile(o)
        );
        assert_eq!(o.report.surface_lanes, 2);
        assert_eq!(o.report.combinations, 3);
        assert!(!o.report.defaults.is_empty());
        assert!(o.report.load_items.iter().any(|s| s.contains("SIDL")));
        // Hand volume from the generated plates (thickness x plan area).
        let mut volume = 0.0;
        for p in &m.plates().plates {
            let xs: Vec<f64> = p
                .nodes
                .iter()
                .map(|n| m.node(NodeId(*n)).unwrap().x)
                .collect();
            let ys: Vec<f64> = p
                .nodes
                .iter()
                .map(|n| m.node(NodeId(*n)).unwrap().y)
                .collect();
            let dx = xs.iter().cloned().fold(f64::MIN, f64::max)
                - xs.iter().cloned().fold(f64::MAX, f64::min);
            let dy = ys.iter().cloned().fold(f64::MIN, f64::max)
                - ys.iter().cloned().fold(f64::MAX, f64::min);
            volume += p.thickness * dx * dy;
        }
        let density = m.materials()[0].density;
        let dl_weight = volume * density * m.gravity();
        let sidl_weight = input.sidl_kpa * 1e3 * 42.0 * input.width;
        // Solve: owned DL case (index 1) and SIDL case (index 2)
        // vertical reactions balance the hand weights.
        let proj = solve(built.model);
        let an = proj.analysis.as_ref().unwrap();
        let rz = |case: usize| -> f64 {
            let r = &an.cases[case].result;
            (0..r.n_nodes).map(|i| r.reactions[i * 6 + 2]).sum()
        };
        assert!(
            (rz(1) - dl_weight).abs() / dl_weight < 0.01,
            "DL reactions {} vs hand weight {dl_weight}",
            rz(1)
        );
        assert!(
            (rz(2) - sidl_weight).abs() / sidl_weight < 0.01,
            "SIDL reactions {} vs hand weight {sidl_weight}",
            rz(2)
        );
    }

    #[test]
    fn rc_slab_regeneration_zero_residue_and_manual_edit_gate() {
        let input = RcSlabWizardInput::default();
        let built = rc_slab_wizard(&EditModel::new(), &input, false).unwrap();
        let mut m = built.model;
        // A non-owned node far away must survive regeneration.
        let keep = m.add_node(500.0, 500.0, 0.0).unwrap();
        let old_nodes = m.loads().bridge.ownership[0].nodes.clone();
        let old_plates = m.loads().bridge.ownership[0].plates.clone();
        let smaller = RcSlabWizardInput {
            spans: vec![10.0],
            ..input.clone()
        };
        let rebuilt = rc_slab_wizard(&m, &smaller, false).unwrap();
        let m2 = &rebuilt.model;
        assert!(m2.node(keep).is_some(), "non-owned node preserved");
        for id in &old_nodes {
            assert!(
                !m2.loads().bridge.ownership[0].nodes.contains(id)
                    || m2.node(NodeId(*id)).is_none()
                    || *id == keep.0,
                "old owned node {id} residue"
            );
        }
        // Exactly one slab: plate count equals the new report, no
        // leftover lanes/cases/combos from the first generation.
        let o = &m2.loads().bridge.ownership[0];
        assert_eq!(m2.plates().plates.len(), o.plates.len());
        assert_eq!(m2.loads().moving.surface_lanes.len(), 2);
        assert_eq!(m2.loads().moving.cases.len(), 1);
        assert_eq!(m2.combinations().len(), 3);
        assert_eq!(m2.load_cases().len(), 3); // default DL + owned DL/SIDL
        assert!(old_plates.len() > o.plates.len());
        // Manual edit: move an owned node, regeneration must refuse
        // by name, then succeed with explicit confirmation.
        let mut m3 = m2.clone();
        let victim = NodeId(o.nodes[5]);
        let n = m3.node(victim).unwrap().clone();
        m3.update_node(victim, n.x, n.y, n.z + 0.5).unwrap();
        let err = match rc_slab_wizard(&m3, &smaller, false) {
            Ok(_) => panic!("manual edits must refuse regeneration"),
            Err(e) => e,
        };
        assert!(err.contains("manual edits"), "{err}");
        assert!(rc_slab_wizard(&m3, &smaller, true).is_ok());
        // Renumbering is not a manual edit (id-invariant fingerprint).
        let mut m4 = m2.clone();
        m4.renumber_nodes(crate::edit_model::NumberingOrder::Yxz, 100);
        assert!(
            rc_slab_wizard(&m4, &smaller, false).is_ok(),
            "renumber must not masquerade as a manual edit"
        );
    }

    #[test]
    fn rc_slab_validation_rejects_bad_inputs() {
        let bad = RcSlabWizardInput {
            lane_count: 8,
            ..Default::default()
        };
        assert!(rc_slab_wizard(&EditModel::new(), &bad, false).is_err());
        let bad = RcSlabWizardInput {
            pier_thickness: 0.5,
            ..Default::default()
        };
        assert!(rc_slab_wizard(&EditModel::new(), &bad, false).is_err());
    }

    #[test]
    fn rc_frame_box_generates_reconciles_and_balances() {
        // Draft hand benchmarks adopted: overhang 1.5+2.5=4.0 kN/m,
        // torque 4.0x1.0=4.0 kN·m/m, wet deck excluded; pier
        // k=12EI/h^3 with E=34.5GPa,b=8,t=0.8,h=6 -> 6.542e8 N/m.
        let oh = deck_overhang_loads(1.5, 2.5, 1.0);
        assert_eq!(oh.line_load_n_m, 4000.0);
        assert_eq!(oh.torque_n_m_per_m, 4000.0);
        assert!(!oh.wet_deck_included);
        let k = pier_lateral_stiffness_n_m(34.5e9, 8.0, 0.8, 6.0);
        assert!((k - 6.542e8).abs() / 6.542e8 < 1e-3, "k={k}");

        let input = RcFrameBoxWizardInput::default();
        let built = rc_frame_box_wizard(&EditModel::new(), &input, false).unwrap();
        let m = &built.model;
        let o = &m.loads().bridge.ownership[0];
        assert_eq!(o.kind, "rc_frame_box");
        assert!(
            o.report.reconcile(o).is_empty(),
            "{:?}",
            o.report.reconcile(o)
        );
        assert_eq!(o.report.load_cases, 3);
        assert_eq!(o.report.lanes, 2);
        assert!(
            o.report
                .load_items
                .iter()
                .any(|s| s.contains("wet_deck_included=false"))
        );
        assert!(
            o.report
                .load_items
                .iter()
                .any(|s| s.contains("excluded from"))
        );
        // Overhang case excluded from every combination by default.
        let oh_case = o.load_cases[2];
        for c in m.combinations() {
            assert!(
                c.terms.iter().all(|t| t.case.0 != oh_case),
                "overhang must default out of combinations"
            );
        }
        // Hand weights: total 52 m.
        let density = m.materials()[0].density;
        let dl_weight = (input.width * input.beam_depth * 52.0
            + input.width * input.pier_thickness * input.pier_height * 4.0)
            * density
            * m.gravity();
        let sidl_weight = input.sidl_kn_m * 1e3 * 52.0;
        let oh_weight = 4000.0 * 52.0;
        let proj = solve(built.model);
        let an = proj.analysis.as_ref().unwrap();
        let rz = |case: usize| -> f64 {
            let r = &an.cases[case].result;
            (0..r.n_nodes).map(|i| r.reactions[i * 6 + 2]).sum()
        };
        // Cases: 0 default DL, 1 owned DL, 2 SIDL, 3 overhang.
        assert!(
            (rz(1) - dl_weight).abs() / dl_weight < 0.01,
            "DL {} vs {dl_weight}",
            rz(1)
        );
        assert!(
            (rz(2) - sidl_weight).abs() / sidl_weight < 0.01,
            "SIDL {} vs {sidl_weight}",
            rz(2)
        );
        assert!(
            (rz(3) - oh_weight).abs() / oh_weight < 0.01,
            "OH {} vs {oh_weight}",
            rz(3)
        );
        // Eccentric torsion equilibrium: sum of Mx reactions
        // balances torque/m x length.
        let r = &an.cases[3].result;
        let mx: f64 = (0..r.n_nodes).map(|i| r.reactions[i * 6 + 3]).sum();
        assert!(
            (mx.abs() - 4000.0 * 52.0).abs() / (4000.0 * 52.0) < 0.02,
            "Mx reactions {mx} vs hand {}",
            4000.0 * 52.0
        );
    }

    #[test]
    fn rc_frame_box_overhang_combo_switch_and_soil_spring() {
        let input = RcFrameBoxWizardInput {
            include_overhang_in_combos: true,
            soil_spring_kn_m: 500_000.0,
            rigid_joint: false,
            ..Default::default()
        };
        let built = rc_frame_box_wizard(&EditModel::new(), &input, false).unwrap();
        let m = &built.model;
        let o = &m.loads().bridge.ownership[0];
        let oh_case = o.load_cases[2];
        assert_eq!(m.boundary().point_springs.len(), 4);
        for c in m.combinations() {
            assert!(
                c.terms.iter().any(|t| t.case.0 == oh_case),
                "switch on: overhang in every combination"
            );
        }
        // On/off difference is exactly the overhang term (hand):
        // ULS factor gamma_G on (1.5+2.5) kN/m x 52 m.
        let uls = &m.combinations()[0];
        let term = uls.terms.iter().find(|t| t.case.0 == oh_case).unwrap();
        assert!((term.factor * 4000.0 * 52.0 - 1.2 * 208_000.0).abs() < 1.0);
        let proj = solve(built.model);
        assert!(proj.analysis.is_some());
    }

    #[test]
    fn rc_frame_box_regeneration_zero_residue_and_manual_load_gate() {
        let input = RcFrameBoxWizardInput {
            soil_spring_kn_m: 500_000.0,
            ..Default::default()
        };
        let built = rc_frame_box_wizard(&EditModel::new(), &input, false).unwrap();
        let mut m = built.model;
        let keep = m.add_node(500.0, 500.0, 0.0).unwrap();
        let smaller = RcFrameBoxWizardInput {
            spans: vec![10.0],
            ..input.clone()
        };
        let rebuilt = rc_frame_box_wizard(&m, &smaller, false).unwrap();
        let m2 = &rebuilt.model;
        assert!(m2.node(keep).is_some());
        let o = &m2.loads().bridge.ownership[0];
        assert_eq!(m2.members().len(), o.members.len());
        assert_eq!(m2.loads().moving.lanes.len(), 2, "no lane residue");
        assert_eq!(m2.loads().moving.cases.len(), 2);
        assert_eq!(m2.combinations().len(), 3);
        assert_eq!(m2.load_cases().len(), 4);
        assert_eq!(m2.boundary().point_springs.len(), 2, "no spring residue");
        // Manual edit to an owned member load refuses regeneration.
        let mut m3 = m2.clone();
        let sidl = LoadCaseId(o.load_cases[1]);
        m3.set_active_case(sidl).unwrap();
        m3.set_member_uniform_load(
            MemberId(o.members[0]),
            MemberUniformLoad3D {
                qx: 0.0,
                qy: 0.0,
                qz: -999.0,
            },
        )
        .unwrap();
        let err = match rc_frame_box_wizard(&m3, &smaller, false) {
            Ok(_) => panic!("manual load edit must refuse regeneration"),
            Err(e) => e,
        };
        assert!(err.contains("manual edits"), "{err}");
        assert!(rc_frame_box_wizard(&m3, &smaller, true).is_ok());
        // Renumbering is not a manual edit.
        let mut m4 = m2.clone();
        m4.renumber_nodes(crate::edit_model::NumberingOrder::Yxz, 100);
        assert!(rc_frame_box_wizard(&m4, &smaller, false).is_ok());
    }

    #[test]
    fn rc_frame_box_validation_rejects_bad_inputs() {
        for bad in [
            RcFrameBoxWizardInput {
                beam_depth: 25.0,
                ..Default::default()
            },
            RcFrameBoxWizardInput {
                overhang_eccentricity: 99.0,
                ..Default::default()
            },
            RcFrameBoxWizardInput {
                soil_spring_kn_m: -1.0,
                ..Default::default()
            },
            RcFrameBoxWizardInput {
                formwork_kn_m: -1.0,
                ..Default::default()
            },
        ] {
            assert!(rc_frame_box_wizard(&EditModel::new(), &bad, false).is_err());
        }
    }

    #[test]
    fn validation_rejects_bad_inputs() {
        assert!(
            psc_box_wizard(&PscBoxWizardInput {
                spans: vec![],
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            psc_box_wizard(&PscBoxWizardInput {
                lane_count: 8,
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            composite_wizard(&CompositeWizardInput {
                girder_count: 0,
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            composite_wizard(&CompositeWizardInput {
                web_count: 3,
                ..Default::default()
            })
            .is_err()
        );
    }
}
