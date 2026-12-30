//! Civil NX roadmap phase P4: the **Boundary** tab — Point / General Spring
//! Supports, Elastic Link, Rigid Link, Beam End Offsets and Node Local Axis
//! dialogs plus their tables.  Supports (with prescribed values =
//! settlement) and Beam End Release already exist (P1/P2).
//!
//! Every change goes through [`ViewportApp::commit_prop`] (one undo step,
//! saved with the project); validation lives in `EditModel::set_boundary`.

use crate::ui::dock::DockableWindow;
use egui;

use apus::app_state::AppMessage;
use apus::boundary::{
    ElasticLink, EndOffset, GeneralLink, GeneralLinkKind, GeneralLinkProperty, GeneralSpring,
    LinearConstraint, LinearConstraintTerm, NodeAxes, OffsetCoord, OneWayControl, PointSpring,
    RigidLink, SoilSpringDef, SpringKind, SurfaceSpringDef, SurfaceSpringDirection,
};
use apus::edit_model::{EditModel, EndFixity};
use apus::panel_zone::{
    PanelZoneAssignment, PanelZoneAxis, PanelZoneCoefficientsData, PanelZoneEnd, PanelZoneModeData,
};
use apus::units::Quantity;

use super::super::theme;
use super::p2::fmt_num;
use crate::ViewportApp;
use apus::i18n::tr;
use apus::i18n::trs;
use apus::trf;

/// Boundary-tab tools reachable from the ribbon / palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryTool {
    PointSpring,
    GeneralSpring,
    ElasticLink,
    RigidLink,
    EndOffset,
    NodeAxes,
    /// Specified displacement (support settlement) of the selected nodes.
    Settlement,
    /// B1a surface (face) spring on the selected plates.
    SurfaceSpring,
    /// B1b soil spring (m-method) on the selected pile elements.
    SoilSpring,
    /// B2b general link (named property) on the selected node pairs.
    GeneralLink,
    /// B3a beam end release / semi-rigid fixity on selected elements.
    BeamEndRelease,
    /// B3b linear constraint `u_slave = Σ coeff·u_term` (node frames).
    LinearConstraint,
    /// B3c plate end (edge) release on the selected plates.
    PlateEndRelease,
    /// PZ panel-zone effects on the selected elements (partial).
    PanelZone,
}

impl BoundaryTool {
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ALL: [BoundaryTool; 14] = [
        BoundaryTool::PointSpring,
        BoundaryTool::GeneralSpring,
        BoundaryTool::ElasticLink,
        BoundaryTool::RigidLink,
        BoundaryTool::EndOffset,
        BoundaryTool::NodeAxes,
        BoundaryTool::Settlement,
        BoundaryTool::SurfaceSpring,
        BoundaryTool::SoilSpring,
        BoundaryTool::GeneralLink,
        BoundaryTool::BeamEndRelease,
        BoundaryTool::LinearConstraint,
        BoundaryTool::PlateEndRelease,
        BoundaryTool::PanelZone,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            BoundaryTool::PointSpring => "Point Spring Supports",
            BoundaryTool::GeneralSpring => "General Spring Supports",
            BoundaryTool::ElasticLink => "Elastic Link",
            BoundaryTool::RigidLink => "Rigid Link",
            BoundaryTool::EndOffset => "Beam End Offsets",
            BoundaryTool::NodeAxes => "Node Local Axis",
            BoundaryTool::Settlement => "Specified Displacements of Supports",
            BoundaryTool::SurfaceSpring => "Surface Spring Supports",
            BoundaryTool::SoilSpring => "Soil Spring",
            BoundaryTool::GeneralLink => "General Link",
            BoundaryTool::BeamEndRelease => "Beam End Release",
            BoundaryTool::LinearConstraint => "Linear Constraints",
            BoundaryTool::PlateEndRelease => "Plate End Release",
            BoundaryTool::PanelZone => "Panel Zone Effects",
        }
    }
}

/// Dialog draft (one window, the active tool decides which fields show).
#[derive(Debug, Clone)]
pub struct BoundaryDraft {
    pub tool: BoundaryTool,
    /// Spring / link stiffnesses `[SDx, SDy, SDz, SRx, SRy, SRz]` (SI).
    pub k: [f64; 6],
    pub kind: SpringKind,
    /// General spring matrix (SI); the upper triangle is edited.
    pub kk: [[f64; 6]; 6],
    pub ref_vec: [f64; 3],
    pub dofs: [bool; 6],
    pub coord: OffsetCoord,
    pub off_i: [f64; 3],
    pub off_j: [f64; 3],
    pub angles: [f64; 3],
    /// Settlement: prescribed displacement per DOF (SI), `None` = keep.
    pub disp: [Option<f64>; 6],
    /// B1a surface spring: definition name / ks (N/m³) / direction /
    /// flip; the one-sided type reuses `kind` (default comp.-only).
    pub ss_name: String,
    pub ss_ks: f64,
    pub ss_direction: SurfaceSpringDirection,
    pub ss_flip: bool,
    /// B2a generic one-way iteration control (project-wide; shown
    /// in the point / general / elastic-link / surface / soil
    /// dialogs, written on Apply).
    pub ow_control: OneWayControl,
    /// B1b soil spring: name / m (N/m⁴) / b0x / b0y (m) / b0
    /// factor / ground elevation; the type reuses `kind`
    /// (default Linear, bidirectional).
    pub so_name: String,
    pub so_m: f64,
    pub so_b0_x: f64,
    pub so_b0_y: f64,
    pub so_b0_factor: f64,
    pub so_ground_z: f64,
    /// B2b general link: selected property id (0 = new property),
    /// name / type; stiffness reuses `k`, Rigid DOFs reuse `dofs`,
    /// the reference vector is one `x, y, z` field (U2 rule).
    pub gl_property_id: u32,
    pub gl_name: String,
    pub gl_kind: GeneralLinkKind,
    pub gl_ref_text: String,
    /// B3a beam end fixity draft `[rx_i..rz_j]` + preset mode:
    /// `er_ratio_mode` computes spring k per element as
    /// `er_ratio × EI/L` (rx: GJ/L) on Apply; else absolute k.
    pub er_fixity: [EndFixity; 6],
    pub er_ratio_mode: bool,
    pub er_ratio: f64,
    /// B3b linear constraint draft: existing id (0 = new), slave
    /// node / DOF, and the variable-length term list
    /// `(node, dof, coefficient)` in node frames.
    pub lc_id: u32,
    pub lc_slave_node: u32,
    pub lc_slave_dof: usize,
    pub lc_terms: Vec<(u32, usize, f64)>,
    /// B3c plate edge releases `[edge 1→2, 2→3, 3→4, 4→1]`.
    pub pr_edges: [bool; 4],
    /// PZ panel zone draft: mode/end/axis, coefficients (partial,
    /// GUI-editable), geometry in mm, G/Fy in MPa (SI on Apply).
    pub pz_mode: PanelZoneModeData,
    pub pz_end: PanelZoneEnd,
    pub pz_axis: PanelZoneAxis,
    pub pz_coeff: PanelZoneCoefficientsData,
    pub pz_geom_mm: [f64; 6],
    pub pz_g_mpa: f64,
    pub pz_fy_mpa: f64,
}

impl BoundaryDraft {
    pub fn new(tool: BoundaryTool) -> Self {
        let mut kk = [[0.0; 6]; 6];
        for (a, row) in kk.iter_mut().enumerate() {
            row[a] = if a < 3 { 1.0e7 } else { 1.0e6 };
        }
        BoundaryDraft {
            tool,
            k: [0.0, 0.0, 1.0e7, 0.0, 0.0, 0.0],
            kind: SpringKind::Linear,
            kk,
            ref_vec: [0.0, 0.0, 1.0],
            dofs: [true; 6],
            coord: OffsetCoord::Element,
            off_i: [0.3, 0.0, 0.0],
            off_j: [0.3, 0.0, 0.0],
            angles: [0.0, 0.0, 0.0],
            disp: [None, Some(-0.01), None, None, None, None],
            ss_name: String::new(),
            ss_ks: apus::boundary::DEFAULT_KS,
            ss_direction: SurfaceSpringDirection::GlobalZ,
            ss_flip: false,
            ow_control: OneWayControl::default(),
            so_name: String::new(),
            so_m: apus::boundary::DEFAULT_M,
            so_b0_x: apus::boundary::DEFAULT_B0,
            so_b0_y: apus::boundary::DEFAULT_B0,
            so_b0_factor: 1.0,
            so_ground_z: 0.0,
            gl_property_id: 0,
            gl_name: String::new(),
            gl_kind: GeneralLinkKind::General,
            gl_ref_text: "0, 0, 1".to_string(),
            er_fixity: [EndFixity::Rigid; 6],
            er_ratio_mode: false,
            er_ratio: 2.0,
            lc_id: 0,
            lc_slave_node: 0,
            lc_slave_dof: 2,
            lc_terms: vec![(0, 2, 1.0)],
            pr_edges: [false; 4],
            pz_mode: PanelZoneModeData::ShearSpring,
            pz_end: PanelZoneEnd::Both,
            pz_axis: PanelZoneAxis::Ry,
            pz_coeff: PanelZoneCoefficientsData::default(),
            pz_geom_mm: [400.0, 12.0, 20.0, 0.0, 500.0, 16.0],
            pz_g_mpa: 206000.0 / 2.6,
            pz_fy_mpa: 355.0,
        }
    }
}

#[derive(Default)]
pub struct P4State {
    pub draft: Option<BoundaryDraft>,
}

impl ViewportApp {
    pub(crate) fn open_boundary_tool(&mut self, tool: BoundaryTool) {
        let Some(model) = self.project.model.as_ref() else {
            self.messages.push(AppMessage::error(tr("No model loaded")));
            return;
        };
        let mut d = BoundaryDraft::new(tool);
        if matches!(
            tool,
            BoundaryTool::PointSpring
                | BoundaryTool::GeneralSpring
                | BoundaryTool::ElasticLink
                | BoundaryTool::SurfaceSpring
                | BoundaryTool::SoilSpring
                | BoundaryTool::GeneralLink
        ) {
            d.ow_control = model.boundary().one_way_control;
        }
        if tool == BoundaryTool::SurfaceSpring {
            // Foundation contact cannot pull: comp.-only default,
            // control from the project, definition values from the
            // first selected plate that already carries a spring.
            d.kind = SpringKind::CompressionOnly;
            let sel: Vec<u32> = self.selected.plates().iter().map(|p| p.0).collect();
            if let Some(def) = model
                .surface_springs()
                .iter()
                .find(|def| def.plates.iter().any(|p| sel.contains(p)))
            {
                d.ss_name = def.name.clone();
                d.ss_ks = def.ks;
                d.ss_direction = def.direction;
                d.ss_flip = def.flip;
                d.kind = def.kind;
            }
        }
        if tool == BoundaryTool::SoilSpring {
            // Bidirectional default; ground from the chain top,
            // values from the first selected element that already
            // carries a soil spring.
            d.kind = SpringKind::Linear;
            let sel: Vec<u32> = self.selected.members().iter().map(|m| m.0).collect();
            if let Some(z) = model.soil_ground_default(&sel) {
                d.so_ground_z = z;
            }
            if let Some(def) = model
                .soil_springs()
                .iter()
                .find(|def| def.members.iter().any(|m| sel.contains(m)))
            {
                d.so_name = def.name.clone();
                d.so_m = def.m;
                d.so_b0_x = def.b0_x;
                d.so_b0_y = def.b0_y;
                d.so_b0_factor = def.b0_factor;
                d.so_ground_z = def.ground_z;
                d.kind = def.kind;
            }
        }
        if tool == BoundaryTool::GeneralLink {
            // Prefill from the first general link touching the
            // selection, else the first property, else defaults.
            let b = model.boundary();
            let sel: Vec<u32> = self.selected.nodes().iter().map(|n| n.0).collect();
            let prop = b
                .general_links
                .iter()
                .find(|l| sel.contains(&l.node_i) || sel.contains(&l.node_j))
                .and_then(|l| b.general_link_property(l.property_id))
                .or_else(|| b.general_link_properties.first());
            if let Some(p) = prop {
                d.gl_property_id = p.id;
                d.gl_name = p.name.clone();
                d.gl_kind = p.kind;
                d.k = p.k;
                d.dofs = p.dofs;
            } else {
                d.k = apus::boundary::DEFAULT_GENERAL_LINK_K;
            }
        }
        if tool == BoundaryTool::LinearConstraint {
            // Prefill from the first constraint whose slave is
            // selected, else slave = first selected node and one
            // term on the second selected node (same DOF, coeff 1).
            let b = model.boundary();
            let sel: Vec<u32> = self.selected.nodes().iter().map(|n| n.0).collect();
            if let Some(c) = b
                .linear_constraints
                .iter()
                .find(|c| sel.contains(&c.slave_node))
            {
                d.lc_id = c.id;
                d.lc_slave_node = c.slave_node;
                d.lc_slave_dof = c.slave_dof;
                d.lc_terms = c.terms.iter().map(|t| (t.node, t.dof, t.coeff)).collect();
            } else {
                if let Some(&first) = sel.first() {
                    d.lc_slave_node = first;
                }
                if let Some(&second) = sel.get(1) {
                    d.lc_terms = vec![(second, d.lc_slave_dof, 1.0)];
                }
            }
        }
        if tool == BoundaryTool::PlateEndRelease {
            if let Some(p) = self
                .selected
                .plates()
                .first()
                .and_then(|id| model.plates().plate(id.0))
            {
                d.pr_edges = p.edge_releases;
            }
        }
        if tool == BoundaryTool::PanelZone {
            let pz = &model.boundary().panel_zone;
            d.pz_mode = pz.mode;
            d.pz_coeff = pz.coefficients;
            let sel: Vec<u32> = self.selected.members().iter().map(|m| m.0).collect();
            if let Some(a) = pz.assignments.iter().find(|a| sel.contains(&a.member)) {
                d.pz_end = a.end;
                d.pz_axis = a.axis;
                d.pz_geom_mm = [
                    a.column_depth * 1000.0,
                    a.column_web_thickness * 1000.0,
                    a.column_flange_thickness * 1000.0,
                    a.doubler_thickness * 1000.0,
                    a.beam_depth * 1000.0,
                    a.beam_flange_thickness * 1000.0,
                ];
                d.pz_g_mpa = a.shear_modulus / 1.0e6;
                d.pz_fy_mpa = a.yield_strength / 1.0e6;
            }
        }
        if tool == BoundaryTool::BeamEndRelease {
            if let Some(m) = self
                .selected
                .members()
                .first()
                .and_then(|id| model.member(*id))
            {
                d.er_fixity = m.releases;
            }
        }
        self.p4.draft = Some(d);
    }
}

const DOF: [&str; 6] = ["Dx", "Dy", "Dz", "Rx", "Ry", "Rz"];
const SK: [&str; 6] = ["SDx", "SDy", "SDz", "SRx", "SRy", "SRz"];

fn k_unit(a: usize) -> &'static str {
    if a < 3 { "N/m" } else { "N·m/rad" }
}

fn drag(ui: &mut egui::Ui, v: &mut f64) {
    let sp = (v.abs() * 0.01).max(1.0);
    ui.add(egui::DragValue::new(v).speed(sp).range(0.0..=f64::MAX));
}

/// B3a semi-rigid preset ratios Ks = ratio × EI/L (rx: GJ/L).
/// Partial/secondary tiers pending standard-page verification
/// (e.g. EC3 connection classification); selecting a tier only
/// sets the ratio, every value stays GUI-editable.
pub(crate) const ER_PRESET_RATIOS: [f64; 3] = [0.5, 2.0, 10.0];
/// Default spring stiffness when switching a DOF to Spring (N·m/rad).
pub(crate) const ER_DEFAULT_K: f64 = 1.0e6;

pub(crate) fn fixity_label(f: EndFixity) -> &'static str {
    match f {
        EndFixity::Rigid => "Rigid",
        EndFixity::Pin => "Pin",
        EndFixity::Spring(_) => "Spring",
    }
}

const ER_DOF: [&str; 6] = ["Rx-i", "Ry-i", "Rz-i", "Rx-j", "Ry-j", "Rz-j"];

/// Three-state end-fixity editor (6 rows: label, Rigid/Pin/Spring
/// combo, stiffness drag when Spring).  Returns true when a commit
/// is due (combo change, or drag finished) so callers that commit
/// immediately do not spam the undo stack while dragging.
pub(crate) fn fixity_editor(ui: &mut egui::Ui, fixity: &mut [EndFixity; 6], salt: &str) -> bool {
    let mut commit = false;
    egui::Grid::new((salt, "fixity"))
        .num_columns(3)
        .spacing([8.0, 3.0])
        .show(ui, |ui| {
            for a in 0..6 {
                ui.label(trs(ER_DOF[a]));
                let cur = fixity[a];
                egui::ComboBox::from_id_salt((salt, a))
                    .selected_text(trs(fixity_label(cur)))
                    .width(92.0)
                    .show_ui(ui, |ui| {
                        for cand in [
                            EndFixity::Rigid,
                            EndFixity::Pin,
                            EndFixity::Spring(match cur {
                                EndFixity::Spring(k) => k,
                                _ => ER_DEFAULT_K,
                            }),
                        ] {
                            if ui
                                .selectable_label(
                                    fixity_label(cur) == fixity_label(cand),
                                    trs(fixity_label(cand)),
                                )
                                .clicked()
                                && fixity_label(cur) != fixity_label(cand)
                            {
                                fixity[a] = cand;
                                commit = true;
                            }
                        }
                    });
                if let EndFixity::Spring(k) = &mut fixity[a] {
                    let sp = (k.abs() * 0.01).max(1.0);
                    let resp = ui.add(
                        egui::DragValue::new(k)
                            .speed(sp)
                            .range(1.0..=f64::MAX)
                            .suffix(" N·m/rad"),
                    );
                    if resp.drag_stopped() || resp.lost_focus() {
                        commit = true;
                    }
                } else {
                    ui.label(theme::small(match fixity[a] {
                        EndFixity::Pin => tr("no moment"),
                        _ => tr("full moment"),
                    }));
                }
                ui.end_row();
            }
        });
    commit
}

/// Per-element fixity on Apply: in ratio mode each Spring DOF gets
/// `ratio × base` from that element's own section/length
/// (rx: GJ/L, ry: EIy/L, rz: EIz/L), stored as absolute k.
pub(crate) fn er_apply_fixity(
    model: &EditModel,
    member: apus::edit_model::MemberId,
    draft: [EndFixity; 6],
    ratio_mode: bool,
    ratio: f64,
) -> [EndFixity; 6] {
    if !ratio_mode {
        return draft;
    }
    let Some(m) = model.member(member) else {
        return draft;
    };
    let len = model.member_length(member).unwrap_or(0.0);
    if len <= 0.0 {
        return draft;
    }
    let base = [
        m.section.G() * m.section.j() / len,
        m.section.E() * m.section.iy() / len,
        m.section.E() * m.section.iz() / len,
    ];
    std::array::from_fn(|a| match draft[a] {
        EndFixity::Spring(_) => EndFixity::Spring((ratio * base[a % 3]).max(1.0)),
        other => other,
    })
}

/// B2a shared one-way iteration control section (point / general /
/// elastic-link / surface / soil dialogs): the project-wide control,
/// the sign convention for this dialog (`note`) and the partial
/// boundaries.  Written on Apply for all five tools.
fn one_way_section(ui: &mut egui::Ui, ctl: &mut OneWayControl, note: &str) {
    ui.separator();
    ui.strong(tr("One-way iteration (per load case, default on)"));
    ui.label(theme::small(tr(note)));
    ui.checkbox(
        &mut ctl.enabled,
        tr("Iterate one-sided springs/links (off = analysed as linear, warned)"),
    );
    egui::Grid::new("p4_ow_ctl")
        .num_columns(3)
        .spacing([8.0, 3.0])
        .show(ui, |ui| {
            ui.label(tr("Max. iterations"));
            ui.add(egui::DragValue::new(&mut ctl.max_iterations).range(1..=1000));
            ui.label(theme::small(tr("per load case")));
            ui.end_row();
            ui.label(tr("Tolerance"));
            ui.add(egui::DragValue::new(&mut ctl.tolerance).speed(1e-7));
            ui.label(theme::small(tr("relative displacement change")));
            ui.end_row();
            ui.label(tr("Slack stiffness factor"));
            ui.add(egui::DragValue::new(&mut ctl.slack_factor).speed(1e-7));
            ui.label(theme::small(tr("kept by a released component")));
            ui.end_row();
            ui.label(tr("Displacement band"));
            ui.add(egui::DragValue::new(&mut ctl.disp_band).speed(1e-10));
            ui.label(theme::small(tr("m (rad for rotation components)")));
            ui.end_row();
        });
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Reset to defaults")).clicked() {
            *ctl = OneWayControl::default();
        }
        ui.label(theme::small(tr(
            "Defaults: 20 / 1e-6 / 1e-6 / 1e-9. Shared by point / general / soil / surface springs and elastic links; cable tension-only stays separate.",
        )));
    });
    ui.label(theme::small(tr(
        "Released components, iterations and convergence are reported per load case after the analysis. Partial: dynamics / response spectrum / moving load / stages / nonlinear use bidirectional springs/links; combinations superpose the per-case states (not exact); support uplift is modelled with a compression-only SDz point spring.",
    )));
}

/// Boundary dialog window.
pub fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(mut d) = app.p4.draft.take() else {
        return;
    };
    let u = app.display_units();
    let mut soil_cloud = app.results_view.soil_cloud;
    let (nodes, members, plates) = (
        app.selected.nodes().to_vec(),
        app.selected.members().to_vec(),
        app.selected.plates().to_vec(),
    );
    // B1b generation preview (pure expansion of the draft on the
    // selected pile elements; recomputed every frame).
    let (soil_preview, soil_section_b0) = if d.tool == BoundaryTool::SoilSpring {
        match app.project.model.as_ref() {
            Some(model) => {
                let def = SoilSpringDef {
                    id: 0,
                    name: d.so_name.clone(),
                    members: members.iter().map(|m| m.0).collect(),
                    m: d.so_m,
                    b0_x: d.so_b0_x,
                    b0_y: d.so_b0_y,
                    b0_factor: d.so_b0_factor,
                    ground_z: d.so_ground_z,
                    kind: d.kind,
                };
                let b0 = members.iter().find_map(|m| model.member_section_b0(m.0));
                (Some(model.soil_spring_preview(&def)), b0)
            }
            None => (None, None),
        }
    } else {
        (None, None)
    };
    let lc_existing: Vec<LinearConstraint> = app
        .project
        .model
        .as_ref()
        .map(|m| m.boundary().linear_constraints.clone())
        .unwrap_or_default();
    let gl_properties: Vec<GeneralLinkProperty> = app
        .project
        .model
        .as_ref()
        .map(|m| m.boundary().general_link_properties.clone())
        .unwrap_or_default();
    let mut open = true;
    let (mut apply, mut remove, mut close, mut delete_property) = (false, false, false, false);
    egui::Window::new(trs(d.tool.label()))
        .id(egui::Id::unique("nx_p4_boundary"))
        .collapsible(true)
        .resizable(false)
        .default_pos(egui::pos2(320.0, 140.0))
        .dockable(ctx, egui::Id::unique("nx_p4_boundary"), trs(d.tool.label()))
        .open(&mut open)
        .show_scrolled(ctx, |ui| {
            let target = match d.tool {
                BoundaryTool::EndOffset | BoundaryTool::BeamEndRelease | BoundaryTool::PanelZone => trf!("{} selected element(s)", "已选 {} 个单元", members.len()),
                BoundaryTool::ElasticLink => trf!("{} selected node(s) — first = i, second = j", "已选 {} 个节点 — 第一个 = i，第二个 = j", nodes.len()),
                BoundaryTool::RigidLink => trf!("{} selected node(s) — first = master, rest = slaves", "已选 {} 个节点 — 第一个 = 主节点，其余 = 从属节点", nodes.len()),
                BoundaryTool::SurfaceSpring => trf!("{} selected plate(s) — Apply assigns them to one definition (no plate selected: iteration control only)", "已选 {} 个板单元——应用将它们归入一个定义（未选板时仅改迭代控制）", plates.len()),
                BoundaryTool::SoilSpring => trf!("{} selected pile element(s) — Apply assigns them to one m-method definition (chains may be several piles)", "已选 {} 个桩单元——应用将它们归入一个 m 法定义（可含多根桩链）", members.len()),
                BoundaryTool::GeneralLink => trf!("{} selected node(s) — Apply pairs them in order (1–2, 3–4, …) with the property below", "已选 {} 个节点——应用按顺序两两配对（1–2、3–4……）赋予下方属性", nodes.len()),
                BoundaryTool::LinearConstraint => trf!("{} linear constraint(s) defined — edit one or create a new equation below", "已定义 {} 个线性约束——在下方编辑或新建方程", lc_existing.len()),
                BoundaryTool::PlateEndRelease => trf!("{} selected plate(s)", "已选 {} 个板单元", plates.len()),
                _ => trf!("{} selected node(s)", "已选 {} 个节点", nodes.len()),
            };
            ui.label(theme::small(target).color(ui.visuals().weak_text_color()));
            ui.separator();
            match d.tool {
                BoundaryTool::PointSpring | BoundaryTool::ElasticLink => {
                    egui::Grid::new("p4_k").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                        for a in 0..6 {
                            ui.label(trs(SK[a]));
                            drag(ui, &mut d.k[a]);
                            ui.label(theme::small(k_unit(a)));
                            ui.end_row();
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Type"));
                        for k in SpringKind::ALL {
                            ui.radio_value(&mut d.kind, k, trs(k.label()));
                        }
                    });
                    if d.tool == BoundaryTool::ElasticLink {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Ref. vector (local z)"));
                            for v in &mut d.ref_vec {
                                ui.add(egui::DragValue::new(v).speed(0.1));
                            }
                        });
                        ui.label(theme::small(tr("Shear springs act at mid-length (rigid arms to both nodes).")));
                        one_way_section(
                            ui,
                            &mut d.ow_control,
                            "Sign: q = local relative deformation δ (δx > 0 = elongation / tension); compression-only is active while δ ≤ band. To flip the sign, swap i and j. Components with k = 0 never release.",
                        );
                    } else {
                        ui.label(theme::small(tr("Axes: node local axes when the node has them, else global.")));
                        one_way_section(
                            ui,
                            &mut d.ow_control,
                            "Sign: q = node displacement along the spring axis (node axes when set); q > 0 = separation. Compression-only = ground on the negative side (SDz: ground below); ground on the positive side → choose tension-only. Components with k = 0 never release.",
                        );
                    }
                }
                BoundaryTool::GeneralSpring => {
                    egui::Grid::new("p4_kk").num_columns(7).spacing([4.0, 2.0]).show(ui, |ui| {
                        ui.label("");
                        for h in DOF {
                            ui.strong(trs(h));
                        }
                        ui.end_row();
                        for a in 0..6 {
                            ui.strong(trs(DOF[a]));
                            for c in 0..6 {
                                if c >= a {
                                    let mut v = d.kk[a][c];
                                    let sp = (v.abs() * 0.01).max(1.0);
                                    ui.add(egui::DragValue::new(&mut v).speed(sp));
                                    d.kk[a][c] = v;
                                    d.kk[c][a] = v;
                                } else {
                                    ui.label(theme::small(tr("sym.")));
                                }
                            }
                            ui.end_row();
                        }
                    });
                    ui.label(theme::small(tr("Symmetric 6×6 stiffness (N/m, N, N·m/rad).")));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Type"));
                        for k in SpringKind::ALL {
                            ui.radio_value(&mut d.kind, k, trs(k.label()));
                        }
                    });
                    one_way_section(
                        ui,
                        &mut d.ow_control,
                        "Sign: q = node displacement along each axis (node axes when set); q > 0 = separation. A released component scales the matrix as D·K·D (D = diag(√f)), so couplings to a released DOF vanish. Ground on the positive side → choose tension-only.",
                    );
                }
                BoundaryTool::SurfaceSpring => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Name"));
                        ui.add(
                            egui::TextEdit::singleline(&mut d.ss_name)
                                .desired_width(180.0)
                                .hint_text(tr("Surface spring")),
                        );
                    });
                    egui::Grid::new("p4_ss").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                        ui.label(tr("Subgrade modulus ks"));
                        drag(ui, &mut d.ss_ks);
                        ui.label(theme::small("N/m³"));
                        ui.end_row();
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("ks preset (partial)"));
                        egui::ComboBox::from_id_salt("p4_ss_preset")
                            .selected_text(tr("Select tier to fill ks"))
                            .show_ui(ui, |ui| {
                                for preset in apus::surface_spring::KS_PRESETS {
                                    if ui
                                        .selectable_label(
                                            false,
                                            trf!(
                                                "{} — {} N/m³",
                                                "{} — {} N/m³",
                                                trs(preset.label),
                                                fmt_num(preset.ks)
                                            ),
                                        )
                                        .clicked()
                                    {
                                        d.ss_ks = preset.ks;
                                    }
                                }
                            });
                    });
                    ui.label(theme::small(tr("Preset tiers are partial/secondary order-of-magnitude values — re-check against the printed standard / site investigation. Selecting fills ks; the definition stores only the number.")));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Direction"));
                        for dir in SurfaceSpringDirection::ALL {
                            ui.radio_value(&mut d.ss_direction, dir, trs(dir.label()));
                        }
                        ui.checkbox(&mut d.ss_flip, tr("Flip (soil on the other side)"));
                    });
                    ui.label(theme::small(tr("n points from the soil into the structure (Global Z: n = +Z; plate normal: local +z from the winding). Penetration δ = −n·u, soil pressure p = −ks·(n·u), compression positive.")));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Type"));
                        for k in SpringKind::ALL {
                            ui.radio_value(&mut d.kind, k, trs(k.label()));
                        }
                    });
                    if d.kind == SpringKind::Linear {
                        ui.label(
                            theme::small(tr("Linear face springs pull in tension: negative soil pressure is then only a lift-off indicator, with no redistribution."))
                                .color(ui.visuals().warn_fg_color),
                        );
                    }
                    one_way_section(
                        ui,
                        &mut d.ow_control,
                        "Sign: q = n·u (n from the soil into the structure); q > 0 = lift-off. Partial: no tangential friction springs; a plate carries one face-spring definition.",
                    );
                    ui.checkbox(
                        &mut soil_cloud,
                        tr("Show soil-pressure cloud (vertical legend; lifted zone = 0)"),
                    );
                }
                BoundaryTool::SoilSpring => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Name"));
                        ui.add(
                            egui::TextEdit::singleline(&mut d.so_name)
                                .desired_width(180.0)
                                .hint_text(tr("Soil spring")),
                        );
                    });
                    egui::Grid::new("p4_so").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                        ui.label(tr("m coefficient"));
                        drag(ui, &mut d.so_m);
                        ui.label(theme::small("N/m⁴"));
                        ui.end_row();
                        ui.label(tr("Calculated width b0x"));
                        drag(ui, &mut d.so_b0_x);
                        ui.label(theme::small(tr("m (global X springs)")));
                        ui.end_row();
                        ui.label(tr("Calculated width b0y"));
                        drag(ui, &mut d.so_b0_y);
                        ui.label(theme::small(tr("m (global Y springs)")));
                        ui.end_row();
                        ui.label(tr("b0 factor (partial)"));
                        drag(ui, &mut d.so_b0_factor);
                        ui.label(theme::small(tr("width conversion, default 1")));
                        ui.end_row();
                        ui.label(tr("Ground elevation"));
                        ui.add(egui::DragValue::new(&mut d.so_ground_z).speed(0.1));
                        ui.label(theme::small(tr("m (global Z; default chain top)")));
                        ui.end_row();
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("m preset (partial)"));
                        egui::ComboBox::from_id_salt("p4_so_preset")
                            .selected_text(tr("Select tier to fill m"))
                            .show_ui(ui, |ui| {
                                for preset in apus::soil_spring::M_PRESETS {
                                    if ui
                                        .selectable_label(
                                            false,
                                            trf!(
                                                "{} — {} N/m⁴",
                                                "{} — {} N/m⁴",
                                                trs(preset.label),
                                                fmt_num(preset.m)
                                            ),
                                        )
                                        .clicked()
                                    {
                                        d.so_m = preset.m;
                                    }
                                }
                            });
                        let fill = ui.add_enabled(
                            soil_section_b0.is_some(),
                            egui::Button::new(tr("Fill b0 from section")),
                        );
                        if fill.clicked()
                            && let Some((w, dep)) = soil_section_b0
                        {
                            d.so_b0_x = w;
                            d.so_b0_y = dep;
                        }
                    });
                    ui.label(theme::small(tr("Preset tiers are partial/secondary order-of-magnitude values — re-check against the printed standard / site investigation. Selecting fills m; the definition stores only the number. Section fill uses the bounding-box width/depth as b0x/b0y — check the pile orientation against global X/Y.")));
                    ui.label(theme::small(trf!("kh = m·z (z = depth below ground), Kx = kh·b0x·L, Ky = kh·b0y·L with L the tributary length along the pile chain, clipped at the ground surface. Nodes at/above ground get no spring. Springs act in global X/Y, bidirectional; vertical pile-tip/shaft springs stay manual point springs (partial).", "kh = m·z（z = 地面以下深度），Kx = kh·b0x·L，Ky = kh·b0y·L，L 为沿桩链的 tributary 长度并在地面标高处截断。地面及以上节点无弹簧。弹簧沿全局 X/Y 双向作用；桩端/桩侧竖向弹簧仍为手工节点弹簧（partial）。")));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Type"));
                        for k in SpringKind::ALL {
                            ui.radio_value(&mut d.kind, k, trs(k.label()));
                        }
                    });
                    one_way_section(
                        ui,
                        &mut d.ow_control,
                        "Sign: q = global ux / uy per component (Kx / Ky release separately; released force and soil pressure report 0); q > 0 = separation. Compression-only = soil on the negative side; soil on the positive side → choose tension-only. Pile-side soil is bidirectional (Linear) by default.",
                    );
                    ui.separator();
                    ui.strong(tr("Generation preview (not yet applied)"));
                    match &soil_preview {
                        Some(Ok(rows)) if rows.is_empty() => {
                            ui.label(
                                theme::small(tr("No spring generated: no selected pile node is below the ground elevation."))
                                    .color(ui.visuals().warn_fg_color),
                            );
                        }
                        Some(Ok(rows)) => {
                            egui::Grid::new("p4_so_preview")
                                .num_columns(6)
                                .spacing([8.0, 2.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for h in ["Node", "z (m)", "kh (N/m³)", "L (m)", "Kx (N/m)", "Ky (N/m)"] {
                                        ui.strong(trs(h));
                                    }
                                    ui.end_row();
                                    for g in rows.iter().take(12) {
                                        ui.label(g.node.to_string());
                                        ui.label(fmt_num(g.depth));
                                        ui.label(fmt_num(g.kh));
                                        ui.label(fmt_num(g.trib));
                                        ui.label(fmt_num(g.k.0));
                                        ui.label(fmt_num(g.k.1));
                                        ui.end_row();
                                    }
                                });
                            if rows.len() > 12 {
                                ui.label(theme::small(trf!(
                                    "… {} spring(s) in total",
                                    "……共 {} 个弹簧",
                                    rows.len()
                                )));
                            }
                            if rows.iter().any(|g| g.inclined) {
                                ui.label(
                                    theme::small(tr("Inclined pile segment(s): springs act in global X/Y, not perpendicular to the pile axis (partial)."))
                                        .color(ui.visuals().warn_fg_color),
                                );
                            }
                        }
                        Some(Err(e)) => {
                            ui.label(
                                theme::small(e.message())
                                    .color(ui.visuals().warn_fg_color),
                            );
                        }
                        None => {}
                    }
                    ui.label(theme::small(tr("Apply is one undo step; editing parameters and re-applying regenerates the springs (definition-based, geometry edits follow automatically). Delete removes the selected elements from their definitions.")));
                    ui.checkbox(
                        &mut soil_cloud,
                        tr("Show soil-pressure cloud (vertical legend; pile resultant when no face springs)"),
                    );
                }
                BoundaryTool::GeneralLink => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Property"));
                        let current = if d.gl_property_id == 0 {
                            tr("New property").to_string()
                        } else {
                            gl_properties
                                .iter()
                                .find(|p| p.id == d.gl_property_id)
                                .map(|p| format!("{}: {}", p.id, p.name))
                                .unwrap_or_else(|| tr("New property").to_string())
                        };
                        egui::ComboBox::from_id_salt("p4_gl_property")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(d.gl_property_id == 0, tr("New property"))
                                    .clicked()
                                {
                                    d.gl_property_id = 0;
                                    d.gl_name.clear();
                                    d.gl_kind = GeneralLinkKind::General;
                                    d.k = apus::boundary::DEFAULT_GENERAL_LINK_K;
                                    d.dofs = [true; 6];
                                }
                                for p in &gl_properties {
                                    if ui
                                        .selectable_label(
                                            d.gl_property_id == p.id,
                                            format!("{}: {} ({})", p.id, p.name, trs(p.kind.label())),
                                        )
                                        .clicked()
                                    {
                                        d.gl_property_id = p.id;
                                        d.gl_name = p.name.clone();
                                        d.gl_kind = p.kind;
                                        d.k = p.k;
                                        d.dofs = p.dofs;
                                    }
                                }
                            });
                        ui.label(tr("Name"));
                        ui.add(
                            egui::TextEdit::singleline(&mut d.gl_name)
                                .desired_width(150.0)
                                .hint_text(tr("General link")),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Type"));
                        for k in GeneralLinkKind::ALL {
                            ui.radio_value(&mut d.gl_kind, k, trs(k.label()));
                        }
                    });
                    if d.gl_kind == GeneralLinkKind::Rigid {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("DOF"));
                            for (a, n) in DOF.iter().enumerate() {
                                ui.checkbox(&mut d.dofs[a], trs(*n));
                            }
                        });
                        ui.label(theme::small(tr("Exact master–slave constraint (i = master, j = slave); stiffnesses are unused.")));
                    } else {
                        egui::Grid::new("p4_gl_k").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                            for a in 0..6 {
                                ui.label(trs(SK[a]));
                                drag(ui, &mut d.k[a]);
                                ui.label(theme::small(k_unit(a)));
                                ui.end_row();
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Ref. vector (local z)"));
                            ui.add(
                                egui::TextEdit::singleline(&mut d.gl_ref_text)
                                    .desired_width(110.0)
                                    .hint_text("0, 0, 1"),
                            );
                        });
                        match structural_model::modeling::parse_vec3_input(&d.gl_ref_text) {
                            Ok(v) if v.iter().any(|x| *x != 0.0) => {}
                            Ok(_) => {
                                ui.label(theme::small(tr("Reference vector must be non-zero.")).color(ui.visuals().error_fg_color));
                            }
                            Err(e) => {
                                ui.label(theme::small(format!("{}: {e}", tr("Invalid coordinate"))).color(ui.visuals().error_fg_color));
                            }
                        }
                        ui.label(theme::small(tr("Springs act at mid-length in the link axes (x from i to j). Editing the property changes every link that uses it.")));
                    }
                    ui.label(theme::small(tr("Hook / Cable types are not offered: a gap cannot be expressed by the linear one-way iteration (use Analysis > Nonlinear gap by hand). Existing elastic / rigid links are not migrated.")));
                    one_way_section(
                        ui,
                        &mut d.ow_control,
                        "Sign: q = local relative deformation δ (δx > 0 = elongation / tension); compression-only is active while δ ≤ band. To flip the sign, swap i and j. Components with k = 0 never release. General / Rigid types are bidirectional / exact.",
                    );
                    if d.gl_property_id != 0 {
                        delete_property = ui
                            .button(tr("Delete property"))
                            .on_hover_text(tr("Rejected while links still use the property"))
                            .clicked();
                    }
                }
                BoundaryTool::RigidLink => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("DOF"));
                        for (a, n) in DOF.iter().enumerate() {
                            ui.checkbox(&mut d.dofs[a], trs(*n));
                        }
                    });
                    ui.label(theme::small(tr("Exact master–slave rigid-body constraint: slave DOFs are eliminated (no penalty stiffness).")));
                }
                BoundaryTool::EndOffset => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Coordinate"));
                        ui.radio_value(&mut d.coord, OffsetCoord::Element, tr("Element (along axis)"));
                        ui.radio_value(&mut d.coord, OffsetCoord::Global, tr("Global vector"));
                    });
                    let n = if d.coord == OffsetCoord::Element { 1 } else { 3 };
                    egui::Grid::new("p4_off").num_columns(4).show(ui, |ui| {
                        for (label, v) in [("RGDXi", &mut d.off_i), ("RGDXj", &mut d.off_j)] {
                            ui.label(trs(u.header(label, Quantity::Length)));
                            for x in v.iter_mut().take(n) {
                                let mut disp = u.to_display(Quantity::Length, *x);
                                if ui.add(egui::DragValue::new(&mut disp).speed(1.0)).changed() {
                                    *x = u.from_display(Quantity::Length, disp);
                                }
                            }
                            ui.end_row();
                        }
                    });
                    ui.label(theme::small(tr("Rigid end zones: the flexible part runs between the offset points.")));
                }
                BoundaryTool::BeamEndRelease => {
                    ui.label(theme::small(tr("Rotational end fixity per DOF: Rigid / Pin (no moment) / Spring (semi-rigid, k in N·m/rad). Apply writes the same fixity to every selected element; Delete resets them to rigid.")));
                    fixity_editor(ui, &mut d.er_fixity, "p4_er");
                    ui.checkbox(
                        &mut d.er_ratio_mode,
                        tr("Preset ratio mode: spring k = ratio × EI/L per element (rx: GJ/L)"),
                    );
                    if d.er_ratio_mode {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Ratio (partial)"));
                            for r in ER_PRESET_RATIOS {
                                if ui
                                    .selectable_label(d.er_ratio == r, format!("{r} × EI/L"))
                                    .clicked()
                                {
                                    d.er_ratio = r;
                                }
                            }
                            ui.add(
                                egui::DragValue::new(&mut d.er_ratio)
                                    .speed(0.1)
                                    .range(0.001..=1.0e6),
                            );
                            if ui.button(tr("Reset to defaults")).clicked() {
                                d.er_ratio = 2.0;
                            }
                        });
                        ui.label(theme::small(tr("Preset tiers 0.5 / 2 / 10 are partial/secondary — re-check against the printed standard (e.g. EC3 connection classification). The ratio is converted per element from its own section and length and stored as absolute k; the stiffness fields above are then ignored.")));
                    }
                    ui.label(theme::small(tr("Partial: translational / warping releases are not supported; the spring rotation itself is not displayed in results; MGT export writes spring DOFs as FRAME-RLS spring values with an uncalibrated-semantics warning (partial).")));
                }
                BoundaryTool::PanelZone => {
                    ui.label(theme::small(tr("Panel zone (partial): shear spring adds joint flexibility (structure softens, default); rigid offset stiffens; Combined may double-count. Coefficients are partial/unverified and GUI-editable.")));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Mode"));
                        for m in PanelZoneModeData::ALL {
                            ui.radio_value(&mut d.pz_mode, m, trs(m.label()));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("End"));
                        for e in PanelZoneEnd::ALL {
                            ui.radio_value(&mut d.pz_end, e, trs(e.label()));
                        }
                        ui.label(tr("Axis"));
                        for a in PanelZoneAxis::ALL {
                            ui.radio_value(&mut d.pz_axis, a, trs(a.label()));
                        }
                    });
                    egui::Grid::new("p4_pz_geom").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                        for (i, label) in [
                            "Column depth dc",
                            "Column web tw",
                            "Column flange tcf",
                            "Doubler td",
                            "Beam depth db",
                            "Beam flange tfb",
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            ui.label(trs(label));
                            ui.add(
                                egui::DragValue::new(&mut d.pz_geom_mm[i])
                                    .speed(1.0)
                                    .range(0.0..=1.0e5),
                            );
                            ui.label(theme::small("mm"));
                            ui.end_row();
                        }
                        for (label, v) in [("Shear modulus G", &mut d.pz_g_mpa), ("Yield strength Fy", &mut d.pz_fy_mpa)] {
                            ui.label(trs(label));
                            ui.add(egui::DragValue::new(v).speed(10.0).range(0.0..=1.0e7));
                            ui.label(theme::small("MPa"));
                            ui.end_row();
                        }
                    });
                    egui::Grid::new("p4_pz_coeff").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                        for (label, v) in [
                            ("ca shear area factor (partial)", &mut d.pz_coeff.shear_area_factor),
                            ("cr rotation factor (partial)", &mut d.pz_coeff.rotation_factor),
                            ("cy shear yield factor (partial)", &mut d.pz_coeff.shear_yield_factor),
                            ("alpha post-yield ratio (partial)", &mut d.pz_coeff.post_yield_ratio),
                        ] {
                            ui.label(trs(label));
                            ui.add(egui::DragValue::new(v).speed(0.01).range(0.0..=100.0));
                            ui.label(theme::small(tr("partial")));
                            ui.end_row();
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr("Reset to defaults")).clicked() {
                            d.pz_coeff = PanelZoneCoefficientsData::default();
                        }
                        let probe = PanelZoneAssignment {
                            member: 0, end: d.pz_end, axis: d.pz_axis,
                            column_depth: d.pz_geom_mm[0] / 1000.0,
                            column_web_thickness: d.pz_geom_mm[1] / 1000.0,
                            column_flange_thickness: d.pz_geom_mm[2] / 1000.0,
                            doubler_thickness: d.pz_geom_mm[3] / 1000.0,
                            beam_depth: d.pz_geom_mm[4] / 1000.0,
                            beam_flange_thickness: d.pz_geom_mm[5] / 1000.0,
                            shear_modulus: d.pz_g_mpa * 1.0e6,
                            yield_strength: d.pz_fy_mpa * 1.0e6,
                        };
                        let mut probe_data = apus::panel_zone::PanelZoneData::default();
                        probe_data.coefficients = d.pz_coeff;
                        match probe_data.spring_of(&probe) {
                            Ok(s) => ui.label(theme::small(trf!(
                                "Kθ = {:.4e} N·m/rad, My = {:.4e} N·m, θy = {:.6} rad (partial)",
                                "Kθ = {:.4e} N·m/rad，My = {:.4e} N·m，θy = {:.6} rad（partial）",
                                s.k_theta, s.m_yield, s.theta_yield
                            ))),
                            Err(e) => ui.label(theme::small(e)),
                        };
                    });
                }
                BoundaryTool::PlateEndRelease => {
                    ui.label(theme::small(tr("Hinge the selected edges about their tangents (edge i runs from node i to node i+1 in element node order; triangles have edges 1–3). Apply writes the same edges to every selected plate; Delete resets them to rigid.")));
                    egui::Grid::new("p4_pr").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                        for e in 0..4 {
                            ui.checkbox(&mut d.pr_edges[e], trf!("Edge {}", "边 {}", e + 1));
                            ui.label(theme::small(trf!("nodes {} → {}", "节点 {} → {}", e + 1, (e + 1) % 4 + 1)));
                            ui.end_row();
                        }
                    });
                    ui.label(theme::small(tr("Partial (weak-form hinge): only the corner moments about the edge tangent vanish; the mid-edge normal moment is generally non-zero on coarse meshes and shrinks under refinement, adjacent edges are partly softened at shared corners, and the Thick (MITC) formulation also softens along-edge shear. No edge springs; mass is not condensed; MGT carries releases + plate kind in *APUS-PLATE-RELEASE extension sections (X1b, not Civil dialect).")));
                    ui.label(theme::small(tr("If nothing else (beam, wall, rotational support) holds the rotation about a released edge, that rotation is a mechanism and the solve is singular — the Model Checker flags such nodes.")));
                }
                BoundaryTool::LinearConstraint => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Constraint"));
                        let current = if d.lc_id == 0 {
                            tr("New constraint").to_string()
                        } else {
                            lc_existing
                                .iter()
                                .find(|c| c.id == d.lc_id)
                                .map(|c| format!("#{} {}", c.id, c.equation()))
                                .unwrap_or_else(|| tr("New constraint").to_string())
                        };
                        egui::ComboBox::from_id_salt("p4_lc_existing")
                            .selected_text(current)
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(d.lc_id == 0, tr("New constraint"))
                                    .clicked()
                                {
                                    d.lc_id = 0;
                                }
                                for c in &lc_existing {
                                    if ui
                                        .selectable_label(
                                            d.lc_id == c.id,
                                            format!("#{} {}", c.id, c.equation()),
                                        )
                                        .clicked()
                                    {
                                        d.lc_id = c.id;
                                        d.lc_slave_node = c.slave_node;
                                        d.lc_slave_dof = c.slave_dof;
                                        d.lc_terms = c
                                            .terms
                                            .iter()
                                            .map(|t| (t.node, t.dof, t.coeff))
                                            .collect();
                                    }
                                }
                            });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Slave node"));
                        ui.add(egui::DragValue::new(&mut d.lc_slave_node).range(0..=u32::MAX));
                        ui.label(tr("DOF"));
                        egui::ComboBox::from_id_salt("p4_lc_slave_dof")
                            .selected_text(trs(DOF[d.lc_slave_dof.min(5)]))
                            .width(64.0)
                            .show_ui(ui, |ui| {
                                for (a, n) in DOF.iter().enumerate() {
                                    ui.selectable_value(&mut d.lc_slave_dof, a, trs(*n));
                                }
                            });
                        ui.label("=");
                    });
                    let mut drop_term: Option<usize> = None;
                    egui::Grid::new("p4_lc_terms")
                        .num_columns(5)
                        .spacing([6.0, 3.0])
                        .show(ui, |ui| {
                            ui.label(tr("Coeff."));
                            ui.label("×");
                            ui.label(tr("Node"));
                            ui.label(tr("DOF"));
                            ui.label("");
                            ui.end_row();
                            for (i, (node, dof, coeff)) in d.lc_terms.iter_mut().enumerate() {
                                ui.add(
                                    egui::DragValue::new(coeff)
                                        .speed(0.05)
                                        .range(-1.0e6..=1.0e6),
                                );
                                ui.label("×");
                                ui.add(egui::DragValue::new(node).range(0..=u32::MAX));
                                egui::ComboBox::from_id_salt(("p4_lc_term_dof", i))
                                    .selected_text(trs(DOF[(*dof).min(5)]))
                                    .width(64.0)
                                    .show_ui(ui, |ui| {
                                        for (a, n) in DOF.iter().enumerate() {
                                            ui.selectable_value(dof, a, trs(*n));
                                        }
                                    });
                                if ui.small_button(tr("Remove term")).clicked() {
                                    drop_term = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                    if let Some(i) = drop_term {
                        d.lc_terms.remove(i);
                    }
                    if ui.button(tr("Add term")).clicked() {
                        let node = d.lc_terms.last().map(|t| t.0).unwrap_or(0);
                        d.lc_terms.push((node, d.lc_slave_dof, 1.0));
                    }
                    let preview = LinearConstraint {
                        id: d.lc_id,
                        slave_node: d.lc_slave_node,
                        slave_dof: d.lc_slave_dof,
                        terms: d
                            .lc_terms
                            .iter()
                            .map(|&(node, dof, coeff)| LinearConstraintTerm {
                                node,
                                dof,
                                coeff,
                            })
                            .collect(),
                        ..Default::default()
                    };
                    ui.strong(preview.equation());
                    ui.label(theme::small(tr("Exact elimination (no penalty stiffness), merged with rigid links: chains across both kinds resolve, cycles and doubly constrained slave DOFs are rejected. Coefficients are in node local axes (global when the node has none); no constant term. Apply replaces the selected constraint, or creates a new one; Delete removes it (new: constraints whose slave is selected).")));
                    ui.label(theme::small(tr("Partial: construction stages / nonlinear / pushover ignore linear constraints (warned); MGT carries them in *APUS-LINEAR-CONSTRAINT extension sections (X1b, not Civil dialect); Define Constraint Label Direction is the separate W1 annotation entry (label/direction only, no solver effect). Deleting the slave or a term node deletes the whole constraint.")));
                }
                BoundaryTool::Settlement => {
                    egui::Grid::new("p4_disp").num_columns(3).show(ui, |ui| {
                        for a in 0..6 {
                            let mut on = d.disp[a].is_some();
                            ui.checkbox(&mut on, trs(DOF[a]));
                            let q = if a < 3 { Quantity::Length } else { Quantity::Rotation };
                            let mut v = d.disp[a].unwrap_or(0.0);
                            let mut shown = u.to_display(q, v);
                            ui.add_enabled_ui(on, |ui| {
                                if ui.add(egui::DragValue::new(&mut shown).speed(0.1)).changed() {
                                    v = u.from_display(q, shown);
                                }
                            });
                            ui.label(theme::small(u.label(q)));
                            d.disp[a] = on.then_some(v);
                            ui.end_row();
                        }
                    });
                    ui.label(theme::small(tr("Support value in every load case (legacy). Per-case settlement: Load › Specified Displacements.")));
                }
        BoundaryTool::NodeAxes => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Angle (deg) about X / Y / Z"));
                        for v in &mut d.angles {
                            ui.add(egui::DragValue::new(v).speed(1.0).range(-360.0..=360.0));
                        }
                    });
                    ui.label(theme::small(tr("Supports, springs and nodal loads of these nodes act in the node axes.")));
                }
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let ok = match d.tool {
                    BoundaryTool::EndOffset | BoundaryTool::SoilSpring | BoundaryTool::BeamEndRelease | BoundaryTool::PanelZone => !members.is_empty(),
                    BoundaryTool::ElasticLink | BoundaryTool::RigidLink | BoundaryTool::GeneralLink => nodes.len() >= 2,
                    // No plate selected still allows control-only Apply.
                    BoundaryTool::SurfaceSpring => true,
                    BoundaryTool::PlateEndRelease => !plates.is_empty(),
                    BoundaryTool::LinearConstraint => {
                        d.lc_slave_node != 0 && !d.lc_terms.is_empty()
                    }
                    _ => !nodes.is_empty(),
                };
                apply = ui.add_enabled(ok, egui::Button::new(tr("Apply"))).clicked();
                remove = ui
                    .add_enabled(
                        !nodes.is_empty()
                            || !members.is_empty()
                            || !plates.is_empty()
                            || d.lc_id != 0,
                        egui::Button::new(tr("Delete")),
                    )
                    .on_hover_text(tr("Remove this boundary type from the selection"))
                    .clicked();
                close = ui.button(tr("Close")).clicked();
            });
        });
    app.results_view.soil_cloud = soil_cloud;
    if (apply || remove) && d.tool == BoundaryTool::PlateEndRelease {
        let edges = d.pr_edges;
        let label = trf!(
            "{} plate end release",
            "{} 板端释放",
            if apply { "Assign" } else { "Delete" }
        );
        app.commit_prop(label, move |m| {
            for id in &plates {
                let mut rel = if apply { edges } else { [false; 4] };
                // Triangles have no edge 4: mask instead of erroring
                // the whole bulk apply.
                if m.plates().plate(id.0).is_some_and(|p| p.nodes.len() == 3) {
                    rel[3] = false;
                }
                m.set_plate_edge_releases(id.0, rel)?;
            }
            Ok(())
        });
        app.p4.draft = (open && !close).then_some(d);
        return;
    }
    if (apply || remove) && d.tool == BoundaryTool::BeamEndRelease {
        if apply && d.er_ratio_mode && !(d.er_ratio.is_finite() && d.er_ratio > 0.0) {
            app.messages
                .push(AppMessage::error(tr("Preset ratio must be finite and > 0")));
            app.p4.draft = (open && !close).then_some(d);
            return;
        }
        let (draft_fixity, ratio_mode, ratio) = (d.er_fixity, d.er_ratio_mode, d.er_ratio);
        let label = trf!(
            "{} beam end release",
            "{} 梁端释放",
            if apply { "Assign" } else { "Delete" }
        );
        app.commit_prop(label, move |m| {
            for id in &members {
                let f = if apply {
                    er_apply_fixity(m, *id, draft_fixity, ratio_mode, ratio)
                } else {
                    [EndFixity::Rigid; 6]
                };
                m.set_member_releases(*id, f)?;
            }
            Ok(())
        });
        app.p4.draft = (open && !close).then_some(d);
        return;
    }
    if (apply || remove) && d.tool == BoundaryTool::Settlement {
        let dd = d.disp;
        let label = trf!(
            "{} support settlement",
            "{} 支座强制位移",
            if apply { "Assign" } else { "Delete" }
        );
        app.commit_prop(label, move |m| {
            for n in &nodes {
                let mut spec = m
                    .supports()
                    .iter()
                    .find(|(id, _)| id == n)
                    .map(|(_, s)| *s)
                    .unwrap_or_default();
                for (a, dof) in structural_analysis::Dof3D::ALL.into_iter().enumerate() {
                    if let Some(v) = dd[a] {
                        spec.set_dof(dof, if apply { Some(v) } else { None });
                    }
                }
                m.set_support(*n, spec)?;
            }
            Ok(())
        });
        app.p4.draft = (open && !close).then_some(d);
        return;
    }
    if delete_property && d.gl_property_id != 0 {
        let pid = d.gl_property_id;
        let done = app.commit_prop(tr("Delete general link property").to_string(), move |m| {
            let mut b = m.boundary().clone();
            b.remove_general_link_property(pid)
                .map_err(apus::EditError::InvalidOperation)?;
            m.set_boundary(b)
        });
        if done {
            d.gl_property_id = 0;
            d.gl_name.clear();
        }
        app.p4.draft = (open && !close).then_some(d);
        return;
    }
    if apply && d.tool == BoundaryTool::GeneralLink && nodes.len() % 2 == 1 {
        app.messages.push(AppMessage::error(trf!(
            "General Link pairs the selected nodes in order — {} node(s) selected, an even number is needed",
            "一般连接按顺序两两配对已选节点——已选 {} 个节点，需要偶数个",
            nodes.len()
        )));
        app.p4.draft = (open && !close).then_some(d);
        return;
    }
    if apply || remove {
        let label = if apply {
            trf!("Assign {}", "分配{}", apus::i18n::trs(d.tool.label()))
        } else {
            trf!("Delete {}", "删除{}", apus::i18n::trs(d.tool.label()))
        };
        let dd = d.clone();
        let ns: Vec<u32> = nodes.iter().map(|n| n.0).collect();
        let ms: Vec<u32> = members.iter().map(|m| m.0).collect();
        let ps: Vec<u32> = plates.iter().map(|p| p.0).collect();
        app.commit_prop(label, move |m| {
            m.edit_boundary(|b| apply_draft(b, &dd, &ns, &ms, &ps, apply))
        });
    }
    app.p4.draft = (open && !close).then_some(d);
}

/// Apply (or delete) the draft on the selection.  Pure, unit-tested.
pub(crate) fn apply_draft(
    b: &mut apus::boundary::BoundaryData,
    d: &BoundaryDraft,
    nodes: &[u32],
    members: &[u32],
    plates: &[u32],
    add: bool,
) {
    match d.tool {
        // Beam end fixity lives on members, not BoundaryData; the
        // dialog applies it separately (see show_windows).
        BoundaryTool::BeamEndRelease => {}
        // Plate edge releases live on plates, not BoundaryData; the
        // dialog applies them separately (see show_windows).
        BoundaryTool::PlateEndRelease => {}
        BoundaryTool::PanelZone => {
            b.panel_zone.mode = d.pz_mode;
            b.panel_zone.coefficients = d.pz_coeff;
            b.panel_zone
                .assignments
                .retain(|a| !members.contains(&a.member));
            if add {
                b.panel_zone
                    .assignments
                    .extend(members.iter().map(|&m| PanelZoneAssignment {
                        member: m,
                        end: d.pz_end,
                        axis: d.pz_axis,
                        column_depth: d.pz_geom_mm[0] / 1000.0,
                        column_web_thickness: d.pz_geom_mm[1] / 1000.0,
                        column_flange_thickness: d.pz_geom_mm[2] / 1000.0,
                        doubler_thickness: d.pz_geom_mm[3] / 1000.0,
                        beam_depth: d.pz_geom_mm[4] / 1000.0,
                        beam_flange_thickness: d.pz_geom_mm[5] / 1000.0,
                        shear_modulus: d.pz_g_mpa * 1.0e6,
                        yield_strength: d.pz_fy_mpa * 1.0e6,
                    }));
            }
        }
        BoundaryTool::PointSpring => {
            b.point_springs.retain(|s| !nodes.contains(&s.node));
            if add {
                b.one_way_control = d.ow_control;
                b.point_springs.extend(nodes.iter().map(|&n| PointSpring {
                    node: n,
                    k: d.k,
                    kind: d.kind,
                }));
            }
        }
        BoundaryTool::GeneralSpring => {
            b.general_springs.retain(|s| !nodes.contains(&s.node));
            if add {
                b.one_way_control = d.ow_control;
                b.general_springs
                    .extend(nodes.iter().map(|&n| GeneralSpring {
                        node: n,
                        k: d.kk,
                        kind: d.kind,
                    }));
            }
        }
        BoundaryTool::ElasticLink => {
            if add {
                b.one_way_control = d.ow_control;
                if let [i, j, ..] = nodes {
                    let id = b.next_link_id();
                    b.elastic_links.push(ElasticLink {
                        id,
                        node_i: *i,
                        node_j: *j,
                        k: d.k,
                        ref_vec: d.ref_vec,
                        kind: d.kind,
                    });
                }
            } else {
                b.elastic_links
                    .retain(|l| !(nodes.contains(&l.node_i) && nodes.contains(&l.node_j)));
            }
        }
        BoundaryTool::RigidLink => {
            if add {
                if let [master, slaves @ ..] = nodes {
                    b.rigid_links.retain(|r| r.master != *master);
                    b.rigid_links.push(RigidLink {
                        master: *master,
                        slaves: slaves.to_vec(),
                        dofs: d.dofs,
                    });
                }
            } else {
                b.rigid_links.retain(|r| !nodes.contains(&r.master));
            }
        }
        BoundaryTool::EndOffset => {
            b.end_offsets.retain(|o| !members.contains(&o.member));
            if add {
                b.end_offsets.extend(members.iter().map(|&m| EndOffset {
                    member: m,
                    coord: d.coord,
                    i: d.off_i,
                    j: d.off_j,
                }));
            }
        }
        BoundaryTool::Settlement => {}
        BoundaryTool::SurfaceSpring => {
            if add {
                b.one_way_control = d.ow_control;
                if !plates.is_empty() {
                    // Reassign: selected plates leave any old
                    // definition, then form one new definition.
                    b.remove_plates(plates);
                    let id = b.alloc_surface_spring_id();
                    b.surface_springs.push(SurfaceSpringDef {
                        id,
                        name: if d.ss_name.trim().is_empty() {
                            format!("Surface spring {id}")
                        } else {
                            d.ss_name.trim().to_string()
                        },
                        plates: plates.to_vec(),
                        ks: d.ss_ks,
                        direction: d.ss_direction,
                        flip: d.ss_flip,
                        kind: d.kind,
                    });
                }
            } else {
                // Delete: selected plates leave their definitions
                // (empty definitions are dropped).
                b.remove_plates(plates);
            }
        }
        BoundaryTool::SoilSpring => {
            if add {
                b.one_way_control = d.ow_control;
                if !members.is_empty() {
                    // Reassign: selected elements leave any old
                    // definition, then form one new definition
                    // (one undo step via commit_prop).
                    b.remove_soil_members(members);
                    let id = b.alloc_soil_spring_id();
                    b.soil_springs.push(SoilSpringDef {
                        id,
                        name: if d.so_name.trim().is_empty() {
                            format!("Soil spring {id}")
                        } else {
                            d.so_name.trim().to_string()
                        },
                        members: members.to_vec(),
                        m: d.so_m,
                        b0_x: d.so_b0_x,
                        b0_y: d.so_b0_y,
                        b0_factor: d.so_b0_factor,
                        ground_z: d.so_ground_z,
                        kind: d.kind,
                    });
                }
            } else {
                // Delete: selected elements leave their definitions
                // (empty definitions are dropped).
                b.remove_soil_members(members);
            }
        }
        BoundaryTool::GeneralLink => {
            if add {
                b.one_way_control = d.ow_control;
                // Resolve or create the property, then write the
                // edited fields back (Change General Link Property:
                // every assignment follows at once).  Duplicate
                // names are rejected by validation on commit.
                let pid = if d.gl_property_id != 0
                    && b.general_link_property(d.gl_property_id).is_some()
                {
                    d.gl_property_id
                } else {
                    b.alloc_general_link_property_id()
                };
                let name = if d.gl_name.trim().is_empty() {
                    format!("General link {pid}")
                } else {
                    d.gl_name.trim().to_string()
                };
                match b.general_link_properties.iter_mut().find(|p| p.id == pid) {
                    Some(p) => {
                        p.name = name;
                        p.kind = d.gl_kind;
                        p.k = d.k;
                        p.dofs = d.dofs;
                    }
                    None => b.general_link_properties.push(GeneralLinkProperty {
                        id: pid,
                        name,
                        kind: d.gl_kind,
                        k: d.k,
                        dofs: d.dofs,
                    }),
                }
                let ref_vec = structural_model::modeling::parse_vec3_input(&d.gl_ref_text)
                    .unwrap_or([0.0, 0.0, 1.0]);
                // Pair the selected nodes in order (odd counts are
                // rejected in the dialog before commit).  Re-applying
                // an ordered pair reassigns it to this property.
                for pair in nodes.chunks_exact(2) {
                    let (i, j) = (pair[0], pair[1]);
                    // Reassignment keeps the link id so TH2a
                    // general-link force channels keep pointing
                    // at the same link.
                    let existing = b
                        .general_links
                        .iter()
                        .find(|l| l.node_i == i && l.node_j == j)
                        .map(|l| l.id);
                    b.general_links
                        .retain(|l| !(l.node_i == i && l.node_j == j));
                    let id = existing.unwrap_or_else(|| b.alloc_general_link_id());
                    b.general_links.push(GeneralLink {
                        id,
                        node_i: i,
                        node_j: j,
                        property_id: pid,
                        ref_vec,
                    });
                }
            } else {
                b.general_links
                    .retain(|l| !(nodes.contains(&l.node_i) && nodes.contains(&l.node_j)));
            }
        }
        BoundaryTool::LinearConstraint => {
            if add {
                let terms: Vec<LinearConstraintTerm> = d
                    .lc_terms
                    .iter()
                    .map(|&(node, dof, coeff)| LinearConstraintTerm { node, dof, coeff })
                    .collect();
                match b
                    .linear_constraints
                    .iter_mut()
                    .find(|c| d.lc_id != 0 && c.id == d.lc_id)
                {
                    Some(c) => {
                        c.slave_node = d.lc_slave_node;
                        c.slave_dof = d.lc_slave_dof;
                        c.terms = terms;
                    }
                    None => {
                        let id = b.alloc_linear_constraint_id();
                        b.linear_constraints.push(LinearConstraint {
                            id,
                            slave_node: d.lc_slave_node,
                            slave_dof: d.lc_slave_dof,
                            terms,
                            ..Default::default()
                        });
                    }
                }
            } else if d.lc_id != 0 {
                b.linear_constraints.retain(|c| c.id != d.lc_id);
            } else {
                b.linear_constraints
                    .retain(|c| !nodes.contains(&c.slave_node));
            }
        }
        BoundaryTool::NodeAxes => {
            b.node_axes.retain(|a| !nodes.contains(&a.node));
            if add {
                b.node_axes.extend(nodes.iter().map(|&n| NodeAxes {
                    node: n,
                    angles_deg: d.angles,
                }));
            }
        }
    }
}

fn kind_cell(k: SpringKind) -> String {
    k.label().to_string()
}

/// Table rows for the P4 tables.
pub(crate) fn boundary_rows(
    model: &EditModel,
    kind: super::panes::TableKind,
) -> (Vec<String>, Vec<Vec<String>>) {
    use super::panes::TableKind as T;
    let b = model.boundary();
    let u = model.settings().units;
    let s = |t: &str| t.to_string();
    let len = |v: f64| fmt_num(u.to_display(Quantity::Length, v));
    match kind {
        T::PointSpring => (
            [
                "Node",
                "SDx (N/m)",
                "SDy",
                "SDz",
                "SRx (N·m/rad)",
                "SRy",
                "SRz",
                "Type",
            ]
            .map(s)
            .to_vec(),
            b.point_springs
                .iter()
                .map(|p| {
                    let mut r = vec![p.node.to_string()];
                    r.extend(p.k.iter().map(|v| fmt_num(*v)));
                    r.push(kind_cell(p.kind));
                    r
                })
                .collect(),
        ),
        T::GeneralSpring => (
            [
                "Node",
                "K11",
                "K22",
                "K33",
                "K44",
                "K55",
                "K66",
                "Off-diagonal",
                "Type",
            ]
            .map(s)
            .to_vec(),
            b.general_springs
                .iter()
                .map(|g| {
                    let mut r = vec![g.node.to_string()];
                    r.extend((0..6).map(|a| fmt_num(g.k[a][a])));
                    let off = (0..6)
                        .flat_map(|a| ((a + 1)..6).map(move |c| (a, c)))
                        .filter(|&(a, c)| g.k[a][c] != 0.0)
                        .count();
                    r.push(trf!("{off} term(s)", "{off} 项"));
                    r.push(kind_cell(g.kind));
                    r
                })
                .collect(),
        ),
        T::ElasticLink => (
            [
                "Link", "Node i", "Node j", "SDx", "SDy", "SDz", "SRx", "SRy", "SRz", "Type",
            ]
            .map(s)
            .to_vec(),
            b.elastic_links
                .iter()
                .map(|l| {
                    let mut r = vec![l.id.to_string(), l.node_i.to_string(), l.node_j.to_string()];
                    r.extend(l.k.iter().map(|v| fmt_num(*v)));
                    r.push(kind_cell(l.kind));
                    r
                })
                .collect(),
        ),
        T::RigidLink => (
            ["Master", "Slaves", "DOF"].map(s).to_vec(),
            b.rigid_links
                .iter()
                .map(|r| {
                    let dof: String = DOF
                        .iter()
                        .zip(r.dofs)
                        .filter(|(_, on)| *on)
                        .map(|(n, _)| *n)
                        .collect::<Vec<_>>()
                        .join(" ");
                    vec![
                        r.master.to_string(),
                        r.slaves
                            .iter()
                            .map(|s| s.to_string())
                            .collect::<Vec<_>>()
                            .join(", "),
                        dof,
                    ]
                })
                .collect(),
        ),
        T::EndOffset => (
            vec![
                s("Element"),
                s("Coord"),
                u.header("i", Quantity::Length),
                u.header("j", Quantity::Length),
            ],
            b.end_offsets
                .iter()
                .map(|o| match o.coord {
                    OffsetCoord::Element => {
                        vec![o.member.to_string(), s("Element"), len(o.i[0]), len(o.j[0])]
                    }
                    OffsetCoord::Global => vec![
                        o.member.to_string(),
                        s("Global"),
                        o.i.iter().map(|v| len(*v)).collect::<Vec<_>>().join(", "),
                        o.j.iter().map(|v| len(*v)).collect::<Vec<_>>().join(", "),
                    ],
                })
                .collect(),
        ),
        T::NodeAxes => (
            ["Node", "αX (deg)", "αY (deg)", "αZ (deg)"].map(s).to_vec(),
            b.node_axes
                .iter()
                .map(|a| {
                    let mut r = vec![a.node.to_string()];
                    r.extend(a.angles_deg.iter().map(|v| fmt_num(*v)));
                    r
                })
                .collect(),
        ),
        T::SurfaceSpring => (
            [
                "Def",
                "Name",
                "Plates",
                "ks (N/m³)",
                "Direction",
                "Flip",
                "Type",
            ]
            .map(s)
            .to_vec(),
            b.surface_springs
                .iter()
                .map(|d| {
                    vec![
                        d.id.to_string(),
                        d.name.clone(),
                        d.plates
                            .iter()
                            .map(|p| p.to_string())
                            .collect::<Vec<_>>()
                            .join(", "),
                        fmt_num(d.ks),
                        d.direction.label().to_string(),
                        if d.flip { s("yes") } else { s("no") },
                        kind_cell(d.kind),
                    ]
                })
                .collect(),
        ),
        T::SoilSpring => (
            [
                "Def",
                "Name",
                "Elements",
                "m (N/m⁴)",
                "b0x (m)",
                "b0y (m)",
                "b0 factor",
                "Ground z (m)",
                "Type",
            ]
            .map(s)
            .to_vec(),
            b.soil_springs
                .iter()
                .map(|d| {
                    vec![
                        d.id.to_string(),
                        d.name.clone(),
                        d.members
                            .iter()
                            .map(|m| m.to_string())
                            .collect::<Vec<_>>()
                            .join(", "),
                        fmt_num(d.m),
                        fmt_num(d.b0_x),
                        fmt_num(d.b0_y),
                        fmt_num(d.b0_factor),
                        fmt_num(d.ground_z),
                        kind_cell(d.kind),
                    ]
                })
                .collect(),
        ),
        T::GeneralLinkProperty => (
            [
                "Property", "Name", "Type", "SDx", "SDy", "SDz", "SRx", "SRy", "SRz", "DOF",
                "Links",
            ]
            .map(s)
            .to_vec(),
            b.general_link_properties
                .iter()
                .map(|p| {
                    let mut r = vec![p.id.to_string(), p.name.clone(), p.kind.label().to_string()];
                    r.extend(p.k.iter().map(|v| fmt_num(*v)));
                    r.push(
                        DOF.iter()
                            .zip(p.dofs)
                            .filter(|(_, on)| *on)
                            .map(|(n, _)| *n)
                            .collect::<Vec<_>>()
                            .join(" "),
                    );
                    r.push(b.general_link_refs(p.id).to_string());
                    r
                })
                .collect(),
        ),
        T::GeneralLink => (
            ["Link", "Node i", "Node j", "Property", "Name", "Type"]
                .map(s)
                .to_vec(),
            b.general_links
                .iter()
                .map(|l| {
                    let p = b.general_link_property(l.property_id);
                    vec![
                        l.id.to_string(),
                        l.node_i.to_string(),
                        l.node_j.to_string(),
                        l.property_id.to_string(),
                        p.map(|p| p.name.clone()).unwrap_or_default(),
                        p.map(|p| p.kind.label().to_string()).unwrap_or_default(),
                    ]
                })
                .collect(),
        ),
        T::LinearConstraint => (
            [
                "Constraint",
                "Slave node",
                "Slave DOF",
                "Equation (node frames)",
                "Terms",
            ]
            .map(s)
            .to_vec(),
            b.linear_constraints
                .iter()
                .map(|c| {
                    vec![
                        c.id.to_string(),
                        c.slave_node.to_string(),
                        DOF[c.slave_dof.min(5)].to_string(),
                        c.equation(),
                        c.terms.len().to_string(),
                    ]
                })
                .collect(),
        ),
        T::BeamRelease => (
            ["Element", "Rx-i", "Ry-i", "Rz-i", "Rx-j", "Ry-j", "Rz-j"]
                .map(s)
                .to_vec(),
            model
                .members()
                .iter()
                .filter(|m| m.releases.iter().any(|r| !r.is_rigid()))
                .map(|m| {
                    let mut r = vec![m.id.0.to_string()];
                    r.extend(m.releases.iter().map(|x| match x {
                        EndFixity::Rigid => s("-"),
                        EndFixity::Pin => s("Pin"),
                        EndFixity::Spring(k) => fmt_num(*k),
                    }));
                    r
                })
                .collect(),
        ),
        T::PlateRelease => (
            ["Plate", "Nodes", "Edge 1", "Edge 2", "Edge 3", "Edge 4"]
                .map(s)
                .to_vec(),
            model
                .plates()
                .plates
                .iter()
                .filter(|p| p.has_edge_releases())
                .map(|p| {
                    let mut r = vec![
                        p.id.to_string(),
                        p.nodes
                            .iter()
                            .map(|n| n.to_string())
                            .collect::<Vec<_>>()
                            .join("-"),
                    ];
                    r.extend(
                        p.edge_releases
                            .iter()
                            .map(|&on| s(if on { "Pin" } else { "-" })),
                    );
                    r
                })
                .collect(),
        ),
        _ => (Vec::new(), Vec::new()),
    }
}

// ── Debug-only screenshot scenarios ─────────────────────────────────────

/// `NX_P4_DEMO=<scenario>` (debug builds only) stages a screenshot.
#[cfg(debug_assertions)]
pub(crate) fn apply_demo(app: &mut ViewportApp) {
    use crate::ui::nx::panes::TableKind;
    use crate::ui::status::BottomTab;
    let Ok(scenario) = std::env::var("NX_P4_DEMO") else {
        return;
    };
    if scenario == "plate_end_release" {
        // B3c screenshot: two plates sharing an edge, released on
        // the right plate only + dialog + plate-release table.
        use apus::edit_model::{EditModel, SupportSpec};
        let mut m = EditModel::new();
        let mut id = [[None; 3]; 2];
        for j in 0..2 {
            for i in 0..3 {
                id[j][i] = Some(m.add_node(3.0 * i as f64, 3.0 * j as f64, 0.0).unwrap());
            }
        }
        let n = |j: usize, i: usize| id[j][i].unwrap();
        let _left = m.add_plate(&[n(0, 0), n(0, 1), n(1, 1), n(1, 0)]).unwrap();
        let right = m.add_plate(&[n(0, 1), n(0, 2), n(1, 2), n(1, 1)]).unwrap();
        m.set_plate_edge_releases(right, [false, false, false, true])
            .unwrap();
        for j in 0..2 {
            for i in 0..3 {
                let mut spec = SupportSpec::free();
                spec.set_dof(structural_analysis::Dof3D::Uz, Some(0.0));
                spec.set_dof(structural_analysis::Dof3D::Ux, Some(0.0));
                spec.set_dof(structural_analysis::Dof3D::Uy, Some(0.0));
                m.set_support(n(j, i), spec).unwrap();
            }
        }
        app.project
            .load_model("B3c plate end release demo".into(), m);
        app.history.clear();
        app.rebuild_scene();
        app.run_solve();
        app.bottom_dock_collapsed = false;
        app.bottom_tab = BottomTab::Table;
        app.table_kind = TableKind::PlateRelease;
        app.selected.clear();
        app.selected.add_plate(apus::selection::PlateId(right));
        app.open_boundary_tool(BoundaryTool::PlateEndRelease);
        app.camera.set_view(apus::camera::StandardView::Iso);
        app.fit_view_tight(1.6);
        return;
    }
    if scenario == "linear_constraint" {
        // B3b screenshot: two columns whose top DZ are tied by a
        // linear constraint (u_right.DZ = u_left.DZ) + dialog open
        // on the constraint + linear-constraint table.
        use apus::edit_model::{EditModel, NodalLoadSpec, SupportSpec};
        let mut m = EditModel::new();
        let mut tops = Vec::new();
        for x in [0.0, 6.0] {
            let a = m.add_node(x, 0.0, 0.0).unwrap();
            let b = m.add_node(x, 0.0, 3.5).unwrap();
            m.add_member(a, b).unwrap();
            m.set_support(a, SupportSpec::fixed()).unwrap();
            tops.push(b);
        }
        m.add_member(tops[0], tops[1]).unwrap();
        m.edit_boundary(|b| {
            let id = b.alloc_linear_constraint_id();
            b.linear_constraints.push(LinearConstraint {
                id,
                slave_node: tops[1].0,
                slave_dof: 2,
                terms: vec![LinearConstraintTerm {
                    node: tops[0].0,
                    dof: 2,
                    coeff: 1.0,
                }],
                ..Default::default()
            });
        })
        .unwrap();
        m.set_nodal_load(
            tops[0],
            NodalLoadSpec {
                fz: -50_000.0,
                ..Default::default()
            },
        )
        .unwrap();
        app.project
            .load_model("B3b linear constraint demo".into(), m);
        app.history.clear();
        app.rebuild_scene();
        app.run_solve();
        app.bottom_dock_collapsed = false;
        app.bottom_tab = BottomTab::Table;
        app.table_kind = TableKind::LinearConstraint;
        app.selected.clear();
        app.selected.add_node(tops[1]);
        app.selected.add_node(tops[0]);
        app.open_boundary_tool(BoundaryTool::LinearConstraint);
        app.camera.set_view(apus::camera::StandardView::Iso);
        app.fit_view_tight(1.6);
        return;
    }
    if scenario == "beam_end_release" {
        // B3a screenshot: frame with semi-rigid beam ends + dialog.
        use apus::edit_model::{EditModel, NodalLoadSpec, SupportSpec};
        let mut m = EditModel::new();
        let mut cols = Vec::new();
        for x in [0.0, 6.0] {
            let a = m.add_node(x, 0.0, 0.0).unwrap();
            let b = m.add_node(x, 0.0, 3.5).unwrap();
            m.add_member(a, b).unwrap();
            m.set_support(a, SupportSpec::fixed()).unwrap();
            cols.push(b);
        }
        let beam = m.add_member(cols[0], cols[1]).unwrap();
        m.set_member_releases(
            beam,
            [
                EndFixity::Rigid,
                EndFixity::Spring(2.0e7),
                EndFixity::Pin,
                EndFixity::Rigid,
                EndFixity::Spring(2.0e7),
                EndFixity::Rigid,
            ],
        )
        .unwrap();
        m.set_nodal_load(
            cols[0],
            NodalLoadSpec {
                fx: 20_000.0,
                ..Default::default()
            },
        )
        .unwrap();
        app.project.load_model("B3a semi-rigid demo".into(), m);
        app.history.clear();
        app.rebuild_scene();
        app.run_solve();
        app.bottom_dock_collapsed = false;
        app.bottom_tab = BottomTab::Table;
        app.table_kind = TableKind::BeamRelease;
        app.selected.clear();
        app.selected.add_member(beam);
        app.open_boundary_tool(BoundaryTool::BeamEndRelease);
        app.camera.set_view(apus::camera::StandardView::Iso);
        app.fit_view_tight(1.6);
        return;
    }
    if scenario == "general_link" {
        // B2b screenshot: two columns tied by comp.-only general
        // links (named property) + dialog open on the selection.
        use apus::edit_model::{EditModel, NodalLoadSpec, SupportSpec};
        let mut m = EditModel::new();
        let mut left = Vec::new();
        let mut right = Vec::new();
        for z in [0.0, 3.0, 6.0] {
            left.push(m.add_node(0.0, 0.0, z).unwrap());
            right.push(m.add_node(4.0, 0.0, z).unwrap());
        }
        for w in left.windows(2).chain(right.windows(2)) {
            m.add_member(w[0], w[1]).unwrap();
        }
        m.add_member(left[2], right[2]).unwrap();
        m.set_support(left[0], SupportSpec::fixed()).unwrap();
        m.set_support(right[0], SupportSpec::fixed()).unwrap();
        m.edit_boundary(|b| {
            let pid = b.alloc_general_link_property_id();
            b.general_link_properties.push(GeneralLinkProperty {
                id: pid,
                name: "Tie".into(),
                kind: GeneralLinkKind::CompressionOnly,
                k: [5.0e7, 5.0e7, 5.0e7, 0.0, 0.0, 0.0],
                dofs: [true; 6],
            });
            for (i, j) in [(left[1], right[1]), (left[2], right[2])] {
                let id = b.alloc_general_link_id();
                b.general_links.push(GeneralLink {
                    id,
                    node_i: i.0,
                    node_j: j.0,
                    property_id: pid,
                    ref_vec: [0.0, 0.0, 1.0],
                });
            }
        })
        .unwrap();
        m.set_nodal_load(
            left[2],
            NodalLoadSpec {
                fx: 200e3,
                ..Default::default()
            },
        )
        .unwrap();
        app.project.load_model("B2b general link demo".into(), m);
        app.history.clear();
        app.rebuild_scene();
        app.run_solve();
        app.bottom_dock_collapsed = false;
        app.bottom_tab = BottomTab::Table;
        app.table_kind = TableKind::GeneralLink;
        if let Some(t) =
            crate::ui::nx::registry::tab_for_module(crate::ui::module::WorkModule::Model)
        {
            app.nx_tab = t;
        }
        app.selected.clear();
        for &n in &[left[1], right[1], left[2], right[2]] {
            app.selected.add_node(n);
        }
        app.open_boundary_tool(BoundaryTool::GeneralLink);
        app.camera.set_view(apus::camera::StandardView::Iso);
        app.fit_view_tight(1.6);
        return;
    }
    if scenario == "soil" || scenario == "soil_cloud" {
        // B1b screenshot: two piles (free length above ground)
        // with a cap beam, m-method soil springs, lateral load —
        // dialog with generation preview / soil-pressure cloud
        // (vertical legend) + spring result table.
        use apus::edit_model::{EditModel, NodalLoadSpec, SupportSpec};
        let mut m = EditModel::new();
        let mut pile_members = Vec::new();
        let mut heads = Vec::new();
        let mut all_nodes = Vec::new();
        for x in [0.0, 3.0] {
            let nodes: Vec<_> = [2.0, 0.0, -2.0, -4.0, -6.0, -8.0]
                .iter()
                .map(|&z| m.add_node(x, 0.0, z).unwrap())
                .collect();
            heads.push(nodes[0]);
            all_nodes.extend(&nodes);
            for w in nodes.windows(2) {
                pile_members.push(m.add_member(w[0], w[1]).unwrap());
            }
        }
        let cap = m.add_member(heads[0], heads[1]).unwrap();
        let sid = m
            .add_section(
                "Pile D1.2",
                apus::properties::SectionShape::User(apus::properties::UserShape::SolidCircle {
                    d: 1.2,
                }),
            )
            .unwrap();
        m.assign_properties(&pile_members, None, Some(sid)).unwrap();
        let hold = SupportSpec::custom([None, Some(0.0), Some(0.0), Some(0.0), None, Some(0.0)]);
        for &n in &all_nodes {
            m.set_support(n, hold).unwrap();
        }
        m.edit_boundary(|b| {
            let id = b.alloc_soil_spring_id();
            b.soil_springs.push(SoilSpringDef {
                id,
                name: "Piles".into(),
                members: pile_members.iter().map(|x| x.0).collect(),
                m: 1.0e7,
                b0_x: 1.2,
                b0_y: 1.2,
                ground_z: 0.0,
                ..Default::default()
            });
        })
        .unwrap();
        m.set_nodal_load(
            heads[0],
            NodalLoadSpec {
                fx: 300e3,
                fz: -800e3,
                ..Default::default()
            },
        )
        .unwrap();
        let _ = cap;
        app.project.load_model("B1b soil spring demo".into(), m);
        app.history.clear();
        app.rebuild_scene();
        app.run_solve();
        app.results_view.soil_cloud = true;
        app.refresh_soil();
        app.bottom_dock_collapsed = false;
        app.bottom_tab = BottomTab::Table;
        app.table_kind = TableKind::ResultSoilSpring;
        if let Some(t) =
            crate::ui::nx::registry::tab_for_module(crate::ui::module::WorkModule::Model)
        {
            app.nx_tab = t;
        }
        if scenario == "soil_cloud" {
            app.left_panel_collapsed = true;
            app.inspector_collapsed = true;
            app.selected.clear();
        } else {
            app.selected.clear();
            for &mid in &pile_members {
                app.selected.add_member(mid);
            }
            app.open_boundary_tool(BoundaryTool::SoilSpring);
        }
        app.camera.set_view(apus::camera::StandardView::Iso);
        app.fit_view_tight(1.6);
        return;
    }
    if scenario == "surface" || scenario == "surface_cloud" {
        // B1a screenshot: eccentric raft (4×2 plates) on
        // compression-only face springs — the x=0 edge lifts, soil
        // pressure cloud (vertical legend) + dialog + result table.
        use apus::edit_model::{EditModel, NodalLoadSpec, SupportSpec};
        let mut m = EditModel::new();
        let mut n = Vec::new();
        for i in 0..=4 {
            for j in 0..=2 {
                n.push(m.add_node(i as f64, j as f64, 0.0).unwrap());
            }
        }
        let at = |i: usize, j: usize| n[i * 3 + j];
        let mut plates = Vec::new();
        for i in 0..4 {
            for j in 0..2 {
                plates.push(
                    m.add_plate(&[at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)])
                        .unwrap(),
                );
            }
        }
        m.edit_plates(|d| {
            for p in &mut d.plates {
                p.thickness = 0.5;
            }
        })
        .unwrap();
        let in_plane = SupportSpec::custom([Some(0.0), Some(0.0), None, None, None, Some(0.0)]);
        for &id in &n {
            m.set_support(id, in_plane).unwrap();
        }
        m.edit_boundary(|b| {
            let id = b.alloc_surface_spring_id();
            b.surface_springs.push(SurfaceSpringDef {
                id,
                name: "Raft".into(),
                plates: plates.clone(),
                ks: 2.0e7,
                ..Default::default()
            });
        })
        .unwrap();
        // Eccentric vertical load: heavy at x=4, light at x=3.
        for j in 0..=2 {
            m.set_nodal_load(
                at(4, j),
                NodalLoadSpec {
                    fz: -400e3,
                    ..Default::default()
                },
            )
            .unwrap();
            m.set_nodal_load(
                at(3, j),
                NodalLoadSpec {
                    fz: -100e3,
                    ..Default::default()
                },
            )
            .unwrap();
        }
        app.project.load_model("B1a surface spring demo".into(), m);
        app.history.clear();
        app.rebuild_scene();
        app.run_solve();
        app.results_view.soil_cloud = true;
        app.refresh_soil();
        app.bottom_dock_collapsed = false;
        app.bottom_tab = BottomTab::Table;
        app.table_kind = TableKind::ResultSoilPressure;
        if let Some(t) =
            crate::ui::nx::registry::tab_for_module(crate::ui::module::WorkModule::Model)
        {
            app.nx_tab = t;
        }
        if scenario == "surface_cloud" {
            app.left_panel_collapsed = true;
            app.inspector_collapsed = true;
            app.selected.clear();
        } else {
            app.selected.clear();
            for &pid in &plates {
                app.selected.add_plate(apus::selection::PlateId(pid));
            }
            app.open_boundary_tool(BoundaryTool::SurfaceSpring);
        }
        app.camera.set_view(apus::camera::StandardView::Iso);
        app.fit_view_tight(1.6);
        return;
    }
    app.load_preset(crate::model::PresetModel::Portal);
    app.bottom_dock_collapsed = false;
    app.bottom_tab = BottomTab::Table;
    let model = app.project.model.as_ref().unwrap();
    let nodes: Vec<u32> = model.nodes().iter().map(|n| n.id.0).collect();
    let members: Vec<u32> = model.members().iter().map(|m| m.id.0).collect();
    if let Some(t) = crate::ui::nx::registry::tab_for_module(crate::ui::module::WorkModule::Model) {
        app.nx_tab = t;
    }
    match scenario.as_str() {
        "springs" | "links" | "offsets" => {
            let (n2, n3) = (nodes[2], nodes[3]);
            app.commit_prop("Demo boundary".into(), |m| {
                m.edit_boundary(|b| {
                    b.point_springs.push(PointSpring {
                        node: n3,
                        k: [0.0, 5.0e6, 0.0, 0.0, 0.0, 0.0],
                        kind: SpringKind::CompressionOnly,
                    });
                    b.node_axes.push(NodeAxes {
                        node: n3,
                        angles_deg: [0.0, 0.0, 30.0],
                    });
                    b.elastic_links.push(ElasticLink {
                        id: 1,
                        node_i: n2,
                        node_j: n3,
                        k: [1.0e8, 1.0e7, 1.0e7, 1.0e6, 1.0e6, 1.0e6],
                        ref_vec: [0.0, 0.0, 1.0],
                        kind: SpringKind::Linear,
                    });
                    b.end_offsets.push(EndOffset {
                        member: members[1],
                        coord: OffsetCoord::Element,
                        i: [0.3, 0.0, 0.0],
                        j: [0.3, 0.0, 0.0],
                    });
                })
            });
            app.table_kind = match scenario.as_str() {
                "springs" => TableKind::PointSpring,
                "links" => TableKind::ElasticLink,
                _ => TableKind::EndOffset,
            };
            app.selected.clear();
            let tool = match scenario.as_str() {
                "springs" => BoundaryTool::PointSpring,
                "links" => BoundaryTool::ElasticLink,
                _ => BoundaryTool::EndOffset,
            };
            if tool == BoundaryTool::EndOffset {
                app.selected
                    .add_member(apus::edit_model::MemberId(members[1]));
            } else {
                app.selected.add_node(apus::edit_model::NodeId(n2));
                app.selected.add_node(apus::edit_model::NodeId(n3));
            }
            app.open_boundary_tool(tool);
        }
        "gbsection" | "gbmaterial" | "tapered" => {
            use super::p3::PropDrag;
            use apus::properties::{
                self as props, DbFamily, MaterialId, MaterialProp, SectionShape, UserShape,
                Variation,
            };
            app.commit_prop("Add material".into(), |m| {
                m.add_material(MaterialProp::from_db(
                    MaterialId(0),
                    props::material_db_lookup("GB 50010-2010", "C30").unwrap(),
                ))
                .map(|_| ())
            });
            app.commit_prop("Add material".into(), |m| {
                m.add_material(MaterialProp::from_db(
                    MaterialId(0),
                    props::material_db_lookup("JTG D64-2015", "Q345").unwrap(),
                ))
                .map(|_| ())
            });
            app.commit_prop("Add section I20a".into(), |m| {
                m.add_section(
                    "I20a",
                    SectionShape::Db {
                        family: DbFamily::GbI,
                        designation: "I20a".into(),
                    },
                )
                .map(|_| ())
            });
            match scenario.as_str() {
                "gbsection" => {
                    app.table_kind = TableKind::SectionLib;
                    let id = app.project.model.as_ref().unwrap().sections()[0].id;
                    app.edit_prop(PropDrag::Section(id));
                }
                "gbmaterial" => {
                    app.table_kind = TableKind::MaterialLib;
                    let id = app.project.model.as_ref().unwrap().materials()[1].id;
                    app.edit_prop(PropDrag::Material(id));
                }
                _ => {
                    let beam = apus::edit_model::MemberId(members[1]);
                    let i = SectionShape::User(UserShape::I {
                        h: 0.6,
                        b: 0.25,
                        tw: 0.012,
                        tf: 0.02,
                    });
                    let j = SectionShape::User(UserShape::I {
                        h: 0.3,
                        b: 0.25,
                        tw: 0.012,
                        tf: 0.02,
                    });
                    app.commit_prop("Tapered beam".into(), |m| {
                        let sid = m.add_section(
                            "Haunch 600→300",
                            SectionShape::Tapered {
                                i: Box::new(i),
                                j: Box::new(j),
                                y_var: Variation::Cubic,
                                z_var: Variation::Linear,
                            },
                        )?;
                        let mid = m.materials()[1].id;
                        m.assign_properties(&[beam], Some(mid), Some(sid))
                    });
                    app.commit_prop("Beam load".into(), |m| {
                        m.set_member_uniform_load(
                            beam,
                            apus::edit_model::MemberUniformLoad3D {
                                qx: 0.0,
                                qy: 0.0,
                                qz: -20.0e3,
                            },
                        )
                    });
                    app.run_solve();
                    app.display.show_diagrams = true;
                    app.display.diagram_moment = true;
                    app.display.diagram_axial = false;
                    app.display.diagram_shear = false;
                    app.display.diagram_all_members = true;
                    app.module = crate::ui::module::WorkModule::Results;
                    if let Some(t) = crate::ui::nx::registry::tab_for_module(
                        crate::ui::module::WorkModule::Results,
                    ) {
                        app.nx_tab = t;
                    }
                    app.table_kind = TableKind::SectionLib;
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apus::boundary::BoundaryData;

    #[test]
    fn apply_and_delete_drafts() {
        let mut b = BoundaryData::default();
        let mut d = BoundaryDraft::new(BoundaryTool::PointSpring);
        apply_draft(&mut b, &d, &[1, 2], &[], &[], true);
        apply_draft(&mut b, &d, &[2], &[], &[], true);
        assert_eq!(b.point_springs.len(), 2, "re-assign replaces");
        apply_draft(&mut b, &d, &[1], &[], &[], false);
        assert_eq!(b.point_springs.len(), 1);
        d.tool = BoundaryTool::RigidLink;
        apply_draft(&mut b, &d, &[5, 6, 7], &[], &[], true);
        assert_eq!(b.rigid_links[0].slaves, vec![6, 7]);
        d.tool = BoundaryTool::ElasticLink;
        apply_draft(&mut b, &d, &[1, 2], &[], &[], true);
        apply_draft(&mut b, &d, &[3, 4], &[], &[], true);
        assert_eq!(
            b.elastic_links.iter().map(|l| l.id).collect::<Vec<_>>(),
            vec![1, 2]
        );
        d.tool = BoundaryTool::EndOffset;
        apply_draft(&mut b, &d, &[], &[9], &[], true);
        assert_eq!(b.end_offsets.len(), 1);
        for t in BoundaryTool::ALL {
            assert!(!t.label().is_empty());
        }
    }

    #[test]
    fn linear_constraint_draft_create_edit_delete() {
        let mut b = BoundaryData::default();
        let mut d = BoundaryDraft::new(BoundaryTool::LinearConstraint);
        d.lc_slave_node = 2;
        d.lc_slave_dof = 2;
        d.lc_terms = vec![(1, 2, 2.0), (3, 4, -0.5)];
        apply_draft(&mut b, &d, &[], &[], &[], true);
        assert_eq!(b.linear_constraints.len(), 1);
        assert_eq!(b.linear_constraints[0].id, 1);
        assert_eq!(
            b.linear_constraints[0].equation(),
            "u2.DZ = 2\u{d7}u1.DZ \u{2212} 0.5\u{d7}u3.RY"
        );
        // Edit in place by id: same constraint, new coefficient.
        d.lc_id = 1;
        d.lc_terms = vec![(1, 2, 3.0)];
        apply_draft(&mut b, &d, &[], &[], &[], true);
        assert_eq!(b.linear_constraints.len(), 1);
        assert_eq!(b.linear_constraints[0].terms[0].coeff, 3.0);
        // Delete by id.
        apply_draft(&mut b, &d, &[], &[], &[], false);
        assert!(b.linear_constraints.is_empty());
        // New + Delete removes constraints whose slave is selected.
        d.lc_id = 0;
        apply_draft(&mut b, &d, &[], &[], &[], true);
        assert_eq!(b.linear_constraints.len(), 1);
        apply_draft(&mut b, &d, &[2], &[], &[], false);
        assert!(b.linear_constraints.is_empty());
    }

    #[test]
    fn surface_spring_draft() {
        // B1a: apply assigns plates to one definition (+ control),
        // re-apply reassigns, delete removes, no-plate apply is
        // control-only.
        let mut b = BoundaryData::default();
        let mut d = BoundaryDraft::new(BoundaryTool::SurfaceSpring);
        d.kind = SpringKind::CompressionOnly;
        d.ss_ks = 3.0e7;
        d.ow_control.max_iterations = 7;
        apply_draft(&mut b, &d, &[], &[], &[10, 11], true);
        assert_eq!(b.surface_springs.len(), 1);
        assert_eq!(b.surface_springs[0].plates, vec![10, 11]);
        assert_eq!(b.surface_springs[0].ks, 3.0e7);
        assert_eq!(b.one_way_control.max_iterations, 7);
        // Reassign plate 11 to a new definition.
        apply_draft(&mut b, &d, &[], &[], &[11], true);
        assert_eq!(b.surface_springs.len(), 2);
        assert_eq!(b.surface_springs[0].plates, vec![10]);
        // Control-only apply keeps definitions.
        d.ow_control.enabled = false;
        apply_draft(&mut b, &d, &[], &[], &[], true);
        assert_eq!(b.surface_springs.len(), 2);
        assert!(!b.one_way_control.enabled);
        // Delete removes plates and empty definitions.
        apply_draft(&mut b, &d, &[], &[], &[10, 11], false);
        assert!(b.surface_springs.is_empty());
    }

    #[test]
    fn general_link_draft_pairs_in_order() {
        // B2b: apply pairs selected nodes in order under one named
        // property; re-apply with the property selected edits it in
        // place (assignments follow); delete removes the pairs.
        let mut b = BoundaryData::default();
        let mut d = BoundaryDraft::new(BoundaryTool::GeneralLink);
        d.gl_name = "GL1".into();
        d.gl_kind = GeneralLinkKind::CompressionOnly;
        d.k = [1.0e7, 0.0, 0.0, 0.0, 0.0, 0.0];
        d.gl_ref_text = "0，0，1".into(); // Chinese commas tolerated
        apply_draft(&mut b, &d, &[1, 2, 3, 4], &[], &[], true);
        assert_eq!(b.general_link_properties.len(), 1);
        assert_eq!(b.general_links.len(), 2);
        assert_eq!(
            (b.general_links[0].node_i, b.general_links[0].node_j),
            (1, 2)
        );
        assert_eq!(
            (b.general_links[1].node_i, b.general_links[1].node_j),
            (3, 4)
        );
        // Edit the property: same id, stiffness doubles, no new links.
        d.gl_property_id = b.general_link_properties[0].id;
        d.k[0] = 2.0e7;
        apply_draft(&mut b, &d, &[1, 2], &[], &[], true);
        assert_eq!(b.general_link_properties.len(), 1);
        assert_eq!(b.general_link_properties[0].k[0], 2.0e7);
        assert_eq!(b.general_links.len(), 2, "pair reassigned, not duplicated");
        // Delete removes assignments touching the selection only.
        apply_draft(&mut b, &d, &[3, 4], &[], &[], false);
        assert_eq!(b.general_links.len(), 1);
        assert_eq!(b.general_link_properties.len(), 1, "property stays");
    }

    #[test]
    fn soil_spring_draft() {
        // B1b: apply assigns pile elements to one definition,
        // re-apply reassigns, delete removes.
        let mut b = BoundaryData::default();
        let mut d = BoundaryDraft::new(BoundaryTool::SoilSpring);
        d.ow_control.max_iterations = 9; // B2a shared control section
        d.so_m = 2.0e7;
        d.so_b0_x = 1.2;
        d.so_b0_y = 0.8;
        d.so_ground_z = -0.5;
        apply_draft(&mut b, &d, &[], &[10, 11], &[], true);
        assert_eq!(b.soil_springs.len(), 1);
        assert_eq!(b.soil_springs[0].members, vec![10, 11]);
        assert_eq!(b.soil_springs[0].m, 2.0e7);
        assert_eq!(b.soil_springs[0].ground_z, -0.5);
        assert_eq!(b.soil_springs[0].kind, SpringKind::Linear);
        assert_eq!(b.one_way_control.max_iterations, 9);
        apply_draft(&mut b, &d, &[], &[11], &[], true);
        assert_eq!(b.soil_springs.len(), 2);
        assert_eq!(b.soil_springs[0].members, vec![10]);
        apply_draft(&mut b, &d, &[], &[10, 11], &[], false);
        assert!(b.soil_springs.is_empty());
    }
}
