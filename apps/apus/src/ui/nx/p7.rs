//! Civil NX roadmap phase P7: moving load — Moving Load Code (China JTG
//! D60-2015), Traffic Line Lanes, Vehicles (JTG lane load / 550 kN vehicle
//! plus user lane loads / axle trains), Moving Load Cases, Moving Load
//! Analysis Control (impact factor μ, 1.2·Pk, longitudinal reduction),
//! Influence Lines (viewport + table), Moving Tracer (critical position
//! drawn in the viewport, concurrent result selectable), the lanes overlay
//! and the moving-load tables.
//!
//! Input lives in `LoadsData::moving`; every change goes through
//! [`ViewportApp::commit_prop`] (one undo step, saved with the project).

use crate::ui::dock::DockableWindow;
use egui;

use apus::app_state::{ActiveResult, AnalysisStatus, AppMessage};
use apus::edit_model::{EditModel, MemberId};
use apus::moving::{
    ChannelKind, ImpactMode, JtgClass, JtgD60Settings, LaneDirection, MovingLoadCase,
    MovingLoadData, SurfaceChannel, SurfaceLane, TracerLoad, TrafficLane, Vehicle, VehicleKind,
    lane_point,
};
use structural_analysis::moving::ResponseComponent;

use super::super::theme;
use super::p2::fmt_num;
use crate::ViewportApp;
use apus::i18n::tr;
use apus::i18n::trs;
use apus::trf;

/// P7 tools reachable from the ribbon / palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovingTool {
    Code,
    Lanes,
    SurfaceLanes,
    Vehicles,
    Cases,
    Control,
    InfluenceLines,
    InfluenceSurfaces,
    Tracer,
    VehicleClasses,
    LaneSupports,
    OptimizationLine,
    OptimizationSurface,
    ReactionByPosition,
    ReductionMoment,
}

impl MovingTool {
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ALL: [MovingTool; 15] = [
        MovingTool::Code,
        MovingTool::Lanes,
        MovingTool::SurfaceLanes,
        MovingTool::Vehicles,
        MovingTool::Cases,
        MovingTool::Control,
        MovingTool::InfluenceLines,
        MovingTool::InfluenceSurfaces,
        MovingTool::Tracer,
        MovingTool::VehicleClasses,
        MovingTool::LaneSupports,
        MovingTool::OptimizationLine,
        MovingTool::OptimizationSurface,
        MovingTool::ReactionByPosition,
        MovingTool::ReductionMoment,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            MovingTool::Code => "Moving Load Code",
            MovingTool::Lanes => "Traffic Line Lanes",
            MovingTool::SurfaceLanes => "Traffic Surface Lanes",
            MovingTool::Vehicles => "Vehicles",
            MovingTool::Cases => "Moving Load Cases",
            MovingTool::Control => "Moving Load Analysis Control",
            MovingTool::InfluenceLines => "Influence Lines",
            MovingTool::InfluenceSurfaces => "Influ. Surfaces",
            MovingTool::Tracer => "Moving Tracer",
            MovingTool::VehicleClasses => "Vehicle Classes",
            MovingTool::LaneSupports => "Lane Supports",
            MovingTool::OptimizationLine => "Moving Load Optimization (Line Lanes)",
            MovingTool::OptimizationSurface => "Moving Load Optimization (Surface Lanes)",
            MovingTool::ReactionByPosition => "Reaction by Position Data",
            MovingTool::ReductionMoment => "Reduction Moment at the Inner Pier",
        }
    }

    const fn is_result(self) -> bool {
        matches!(
            self,
            MovingTool::InfluenceLines
                | MovingTool::InfluenceSurfaces
                | MovingTool::Tracer
                | MovingTool::OptimizationLine
                | MovingTool::OptimizationSurface
                | MovingTool::ReductionMoment
        )
    }
}

/// A response component picked in the IL / tracer dialogs (model ids).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompSel {
    /// 0 = reaction, 1 = displacement, 2 = beam force,
    /// 3 = plate centroid resultant (MVa channels / tracer).
    pub kind: u8,
    /// Node id (reaction / displacement) or element id (beam force).
    pub id: u32,
    /// 0..6 (Fx Fy Fz Mx My Mz / Dx … Rz).
    pub dof: usize,
    /// Beam force at the j end.
    pub end_j: bool,
}

impl Default for CompSel {
    fn default() -> Self {
        Self {
            kind: 2,
            id: 1,
            dof: 5,
            end_j: false,
        }
    }
}

const KIND_LABELS: [&str; 4] = ["Reaction", "Displacement", "Beam force", "Plate centroid"];
pub(crate) const PLATE_LABELS: [&str; 8] = ["Nx", "Ny", "Nxy", "Mx", "My", "Mxy", "Qx", "Qy"];
const FORCE_LABELS: [&str; 6] = ["Fx", "Fy", "Fz", "Mx", "My", "Mz"];
const DISP_LABELS: [&str; 6] = ["Dx", "Dy", "Dz", "Rx", "Ry", "Rz"];
const BEAM_LABELS: [&str; 6] = [
    "Axial", "Shear-y", "Shear-z", "Torsion", "Moment-y", "Moment-z",
];

impl CompSel {
    pub fn resolve(&self, model: &EditModel) -> Option<ResponseComponent> {
        Some(match self.kind {
            0 => ResponseComponent::Reaction {
                node: model.nodes().iter().position(|n| n.id.0 == self.id)?,
                dof: self.dof,
            },
            1 => ResponseComponent::Displacement {
                node: model.nodes().iter().position(|n| n.id.0 == self.id)?,
                dof: self.dof,
            },
            2 => ResponseComponent::MemberForce {
                member: model.member_index(MemberId(self.id))?,
                index: self.dof + if self.end_j { 6 } else { 0 },
            },
            // Plate centroid has no line-lane ResponseComponent.
            _ => return None,
        })
    }

    pub fn label(&self) -> String {
        match self.kind {
            0 => trf!(
                "Reaction N{} {}",
                "反力 N{} {}",
                self.id,
                FORCE_LABELS[self.dof]
            ),
            1 => trf!(
                "Displacement N{} {}",
                "位移 N{} {}",
                self.id,
                DISP_LABELS[self.dof]
            ),
            2 => trf!(
                "Beam E{} {} ({})",
                "梁单元 E{} {}（{}）",
                self.id,
                BEAM_LABELS[self.dof],
                if self.end_j { "J" } else { "I" }
            ),
            _ => trf!(
                "Plate P{} {} (centroid)",
                "板单元 P{} {}（形心）",
                self.id,
                PLATE_LABELS[self.dof.min(7)]
            ),
        }
    }
}

/// Influence line shown in the viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IlView {
    pub lane: u32,
    pub comp: CompSel,
}

/// Influence surface shown in the viewport (MVa).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfView {
    pub lane: u32,
    /// Index into the selected channels.
    pub channel: usize,
}

/// Dialog draft.
#[derive(Debug, Clone)]
pub struct MvDraft {
    pub tool: MovingTool,
    pub data: MovingLoadData,
    pub sel: usize,
    pub members_text: String,
    pub plates_text: String,
    pub axles_text: String,
    /// Influence-surface dialog selection.
    pub surf_lane: u32,
    pub surf_channel: usize,
    /// New-channel editor (surface-lane dialog).
    pub new_channel: SurfaceChannel,
    pub error: Option<String>,
    pub il_lane: u32,
    pub comp: CompSel,
    pub tr_case: u32,
    pub tr_max: bool,
    /// MVb optimization scan rows (entry-level, partial).
    pub opt_rows: Vec<apus::moving::OptimizationRow>,
}

pub struct P7State {
    pub draft: Option<MvDraft>,
    /// Pin the dialog to the top-right corner (screenshot scenarios).
    pub pin_right: bool,
    pub il: Option<IlView>,
    pub surf: Option<SurfView>,
    pub show_lanes: bool,
}

impl Default for P7State {
    fn default() -> Self {
        Self {
            draft: None,
            pin_right: false,
            il: None,
            surf: None,
            show_lanes: true,
        }
    }
}

/// Parse an element list: `1to10, 12 15-18`.
pub(crate) fn parse_ids(t: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for tok in t
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
    {
        let tl = tok.to_ascii_lowercase();
        let range = tl.split_once("to").or_else(|| tl.split_once('-'));
        match range {
            Some((a, b)) => {
                let a: u32 = a
                    .trim()
                    .parse()
                    .map_err(|_| trf!("'{tok}' is not a range", "'{tok}' 不是范围"))?;
                let b: u32 = b
                    .trim()
                    .parse()
                    .map_err(|_| trf!("'{tok}' is not a range", "'{tok}' 不是范围"))?;
                if a <= b {
                    out.extend(a..=b);
                } else {
                    out.extend((b..=a).rev());
                }
            }
            None => out.push(
                tok.parse()
                    .map_err(|_| trf!("'{tok}' is not an element id", "'{tok}' 不是单元号"))?,
            ),
        }
    }
    Ok(out)
}

pub(crate) fn ids_to_text(v: &[u32]) -> String {
    let mut parts = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
            j += 1;
        }
        parts.push(if j > i + 1 {
            format!("{}to{}", v[i], v[j])
        } else if j == i + 1 {
            format!("{} {}", v[i], v[j])
        } else {
            v[i].to_string()
        });
        i = j + 1;
    }
    parts.join(" ")
}

fn axles_to_text(a: &[[f64; 2]]) -> String {
    a.iter()
        .map(|x| format!("{}, {}", fmt_num(x[0]), fmt_num(x[1] / 1e3)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `spacing (m), load (kN)` per line.
pub(crate) fn parse_axles(t: &str) -> Result<Vec<[f64; 2]>, String> {
    let p = super::p6::parse_points(t)?;
    Ok(p.into_iter().map(|q| [q[0], q[1] * 1e3]).collect())
}

impl ViewportApp {
    pub(crate) fn open_moving_tool(&mut self, tool: MovingTool) {
        let Some(model) = self.project.model.as_ref() else {
            self.messages.push(AppMessage::error(tr("No model loaded")));
            return;
        };
        let data = model.moving().clone();
        let members_text = data
            .lanes
            .first()
            .map(|l| ids_to_text(&l.members))
            .unwrap_or_default();
        let axles_text = data
            .vehicles
            .first()
            .and_then(|v| match &v.kind {
                VehicleKind::UserTruck { axles } => Some(axles_to_text(axles)),
                _ => None,
            })
            .unwrap_or_default();
        let il_lane = self
            .p7
            .il
            .map(|v| v.lane)
            .or(data.lanes.first().map(|l| l.id))
            .unwrap_or(0);
        let comp = self.p7.il.map(|v| v.comp).unwrap_or_else(|| CompSel {
            id: model
                .members()
                .get(model.members().len() / 2)
                .map_or(1, |m| m.id.0),
            ..Default::default()
        });
        let tr_case = data.cases.first().map_or(0, |c| c.id);
        let plates_text = data
            .surface_lanes
            .first()
            .map(|l| ids_to_text(&l.plates))
            .unwrap_or_default();
        let surf_lane = self
            .p7
            .surf
            .map(|v| v.lane)
            .or(data.surface_lanes.first().map(|l| l.id))
            .unwrap_or(0);
        let surf_channel = self.p7.surf.map(|v| v.channel).unwrap_or(0);
        if tool.is_result() && self.project.analysis_status() != AnalysisStatus::Current {
            self.messages.push(AppMessage::info(tr(
                "Run the analysis to see moving-load results.",
            )));
        }
        self.p7.draft = Some(MvDraft {
            tool,
            data,
            sel: 0,
            members_text,
            plates_text,
            axles_text,
            surf_lane,
            surf_channel,
            new_channel: SurfaceChannel {
                kind: ChannelKind::PlateCentroid,
                id: model.plates().plates.first().map_or(1, |p| p.id),
                component: 3,
            },
            error: None,
            il_lane,
            comp,
            tr_case,
            tr_max: false,
            opt_rows: Vec::new(),
        });
    }

    /// Run the moving tracer and show its concurrent result.
    pub(crate) fn run_tracer(&mut self, case: u32, comp: CompSel, maximize: bool) {
        let Some(model) = self.project.model.as_ref() else {
            return;
        };
        // MVa surface case: only selected channels can be traced;
        // the concurrent result is a true re-solve of the critical
        // placement (never envelope splicing).
        let surface_channel = self
            .project
            .analysis
            .as_ref()
            .and_then(|a| a.moving.as_ref())
            .and_then(|mv| mv.case(case))
            .filter(|c| c.surface)
            .map(|c| {
                let want = SurfaceChannel {
                    kind: match comp.kind {
                        0 => ChannelKind::Reaction,
                        1 => ChannelKind::Displacement,
                        3 => ChannelKind::PlateCentroid,
                        _ => ChannelKind::MemberForce,
                    },
                    id: comp.id,
                    component: if comp.kind == 2 {
                        (comp.dof + if comp.end_j { 6 } else { 0 }) as u8
                    } else {
                        comp.dof as u8
                    },
                };
                c.channels.iter().position(|ch| ch.channel == want)
            });
        if let Some(channel) = surface_channel {
            let Some(channel) = channel else {
                self.messages.push(AppMessage::error(tr(
                    "Moving tracer: this component is not a selected influence-surface channel — unavailable (not zero). Select it in Traffic Surface Lanes and re-run.",
                )));
                return;
            };
            let Some(mv) = self.project.analysis_mut().and_then(|a| a.moving.as_mut()) else {
                return;
            };
            match mv.trace_surface(case, channel, maximize) {
                Ok(t) => {
                    self.messages.push(AppMessage::info(trf!(
                        "Moving tracer: {} {} = {:.4e}",
                        "移动荷载追踪器：{} {} = {:.4e}",
                        apus::i18n::trs(comp.label()),
                        if maximize { "max" } else { "min" },
                        t.value
                    )));
                    mv.tracer = Some(t);
                    self.project.set_active_dynamic(ActiveResult::Tracer, case);
                }
                Err(e) => self.messages.push(AppMessage::error(trf!(
                    "Moving tracer: {e}",
                    "移动荷载追踪器：{e}"
                ))),
            }
            return;
        }
        let Some(rc) = comp.resolve(model) else {
            self.messages.push(AppMessage::error(tr(
                "Moving tracer: the node / element does not exist",
            )));
            return;
        };
        let Some(a) = self.project.analysis_mut() else {
            self.messages.push(AppMessage::error(tr(
                "Moving tracer: run the analysis first",
            )));
            return;
        };
        let Some(tpl) = a.cases.first().map(|c| c.result.clone()) else {
            return;
        };
        let Some(mv) = a.moving.as_mut() else {
            self.messages.push(AppMessage::error(tr(
                "Moving tracer: no moving load case was analysed",
            )));
            return;
        };
        match mv.trace(case, rc, maximize, &tpl) {
            Ok(t) => {
                self.messages.push(AppMessage::info(trf!(
                    "Moving tracer: {} {} = {:.4e}",
                    "移动荷载追踪器：{} {} = {:.4e}",
                    apus::i18n::trs(comp.label()),
                    if maximize { "max" } else { "min" },
                    t.value
                )));
                mv.tracer = Some(t);
                self.project.set_active_dynamic(ActiveResult::Tracer, case);
            }
            Err(e) => self.messages.push(AppMessage::error(trf!(
                "Moving tracer: {e}",
                "移动荷载追踪器：{e}"
            ))),
        }
    }
}

pub(crate) fn comp_editor(ui: &mut egui::Ui, salt: &str, c: &mut CompSel) {
    comp_editor_plate(ui, salt, c, false);
}

/// Component editor; `allow_plate` adds the plate-centroid kind
/// (MVa tracer).  Line-lane contexts keep the three classic kinds.
pub(crate) fn comp_editor_plate(ui: &mut egui::Ui, salt: &str, c: &mut CompSel, allow_plate: bool) {
    let kinds = if allow_plate { 4 } else { 3 };
    if c.kind as usize >= kinds {
        c.kind = 2;
    }
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt((salt, "kind"))
            .selected_text(trs(KIND_LABELS[c.kind as usize]))
            .show_ui(ui, |ui| {
                for (k, l) in KIND_LABELS.iter().take(kinds).enumerate() {
                    ui.selectable_value(&mut c.kind, k as u8, trs(*l));
                }
            });
        ui.label(trs(match c.kind {
            2 => "Element",
            3 => "Plate",
            _ => "Node",
        }));
        ui.add(egui::DragValue::new(&mut c.id).range(0..=u32::MAX));
        let labels: &[&str] = match c.kind {
            0 => &FORCE_LABELS,
            1 => &DISP_LABELS,
            3 => &PLATE_LABELS,
            _ => &BEAM_LABELS,
        };
        if c.dof >= labels.len() {
            c.dof = 0;
        }
        egui::ComboBox::from_id_salt((salt, "dof"))
            .selected_text(trs(labels[c.dof]))
            .show_ui(ui, |ui| {
                for (k, l) in labels.iter().enumerate() {
                    ui.selectable_value(&mut c.dof, k, trs(*l));
                }
            });
        if c.kind == 2 {
            ui.radio_value(&mut c.end_j, false, "I");
            ui.radio_value(&mut c.end_j, true, "J");
        }
    });
}

/// Small 2-D plot of an influence line.
fn status_label(ui: &mut egui::Ui, key: &str) {
    if let Some((_, _, st, src)) = JtgD60Settings::STATUS.iter().find(|r| r.0 == key) {
        let status = match st {
            apus::moving::CodeStatus::Verified => {
                design_codes::time_dependent::VerificationStatus::Verified
            }
            apus::moving::CodeStatus::VerifiedSecondary => {
                design_codes::time_dependent::VerificationStatus::VerifiedSecondary
            }
            apus::moving::CodeStatus::Partial => {
                design_codes::time_dependent::VerificationStatus::Partial
            }
        };
        theme::status_badge(ui, status, Some(src));
    } else {
        ui.label("");
    }
}

/// Item-column label wrapped to a fixed width (UI-leftovers sweep: the
/// one-line items pushed the Moving Load Code dialog past 1280 px).
fn item(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.scope(|ui| {
        ui.set_max_width(230.0);
        ui.add(egui::Label::new(text).wrap());
    });
}

/// Value-column note wrapped to the width of the editors.
fn note(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.scope(|ui| {
        ui.set_max_width(260.0);
        ui.add(egui::Label::new(text).wrap());
    });
}

fn num(ui: &mut egui::Ui, v: &mut f64, speed: f64) -> bool {
    ui.add(egui::DragValue::new(v).speed(speed).max_decimals(4))
        .changed()
}

/// Editable JTG D60 values with per-row code-default reset and status.
pub(crate) fn code_settings_editor(ui: &mut egui::Ui, s: &mut JtgD60Settings) {
    let def = JtgD60Settings::default();
    egui::Grid::new("p7_code_edit").num_columns(4).striped(true).show(ui, |ui| {
        ui.strong(tr("Item"));
        ui.strong(tr("Value (code default editable)"));
        ui.strong(tr("Status"));
        ui.strong("");
        ui.end_row();

        item(ui, tr("Lane load qk, Class I (kN/m)"));
        num(ui, &mut s.qk, 0.1);
        status_label(ui, "qk");
        if theme::reset_button_hover(ui, s.qk != def.qk, "Reset to the JTG D60-2015 value") {
            s.qk = def.qk;
        }
        ui.end_row();

        item(ui, tr("Pk (kN): L0 \u{2264} a \u{2192} P1, L0 \u{2265} b \u{2192} P2, linear between"));
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("a");
                num(ui, &mut s.pk_span_lo, 0.5);
                ui.label("m  P1");
                num(ui, &mut s.pk_lo, 1.0);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("b");
                num(ui, &mut s.pk_span_hi, 0.5);
                ui.label("m  P2");
                num(ui, &mut s.pk_hi, 1.0);
            });
        });
        status_label(ui, "pk");
        let pk_ch = (s.pk_lo, s.pk_hi, s.pk_span_lo, s.pk_span_hi) != (def.pk_lo, def.pk_hi, def.pk_span_lo, def.pk_span_hi);
        if theme::reset_button_hover(ui, pk_ch, "Reset to the JTG D60-2015 value") {
            (s.pk_lo, s.pk_hi, s.pk_span_lo, s.pk_span_hi) = (def.pk_lo, def.pk_hi, def.pk_span_lo, def.pk_span_hi);
        }
        ui.end_row();

        item(ui, tr("Class II / Class I ratio (qk and Pk)"));
        num(ui, &mut s.class_ii_ratio, 0.01);
        status_label(ui, "ii");
        if theme::reset_button_hover(ui, s.class_ii_ratio != def.class_ii_ratio, "Reset to the JTG D60-2015 value") {
            s.class_ii_ratio = def.class_ii_ratio;
        }
        ui.end_row();

        item(ui, tr("Pk factor for shear effects"));
        num(ui, &mut s.pk_shear_factor, 0.01);
        status_label(ui, "shear");
        if theme::reset_button_hover(ui, s.pk_shear_factor != def.pk_shear_factor, "Reset to the JTG D60-2015 value") {
            s.pk_shear_factor = def.pk_shear_factor;
        }
        ui.end_row();

        item(ui, tr("Multi-lane factors \u{3be}1 \u{2026} \u{3be}8"));
        // Two fixed rows of four: a wrapped row inside the grid cell
        // overlapped the next row once the (Chinese) label column grew.
        ui.vertical(|ui| {
            for (row, chunk) in s.lane_factors.chunks_mut(4).enumerate() {
                ui.horizontal_wrapped(|ui| {
                    for (k, v) in chunk.iter_mut().enumerate() {
                        ui.label(format!("{}:", row * 4 + k + 1));
                        num(ui, v, 0.01);
                    }
                });
            }
        });
        status_label(ui, "lanes");
        if theme::reset_button_hover(ui, s.lane_factors != def.lane_factors, "Reset to the JTG D60-2015 value") {
            s.lane_factors = def.lane_factors;
        }
        ui.end_row();

        item(ui, tr("Longitudinal reduction (L0 \u{2265} m \u{2192} factor)"));
        ui.vertical(|ui| {
            let mut del = None;
            for (i, r) in s.longitudinal.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    num(ui, &mut r[0], 1.0);
                    ui.label("\u{2192}");
                    num(ui, &mut r[1], 0.005);
                    if ui.small_button(tr("Del")).clicked() {
                        del = Some(i);
                    }
                });
            }
            if let Some(i) = del {
                s.longitudinal.remove(i);
            }
            if ui.small_button(tr("Add row")).clicked() {
                let last = s.longitudinal.last().copied().unwrap_or([150.0, 1.0]);
                s.longitudinal.push([last[0] + 200.0, last[1]]);
            }
        });
        status_label(ui, "long");
        if theme::reset_button_hover(ui, s.longitudinal != def.longitudinal, "Reset to the JTG D60-2015 value") {
            s.longitudinal = def.longitudinal.clone();
        }
        ui.end_row();

        item(ui, tr("Impact \u{3bc} = a\u{b7}ln f \u{2212} b (f1 \u{2264} f \u{2264} f2)"));
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("a");
                num(ui, &mut s.mu_a, 0.001);
                ui.label("b");
                num(ui, &mut s.mu_b, 0.001);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("f1 (Hz)"));
                num(ui, &mut s.mu_f_lo, 0.1);
                ui.label(tr("\u{3bc} below"));
                num(ui, &mut s.mu_lo, 0.01);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("f2 (Hz)"));
                num(ui, &mut s.mu_f_hi, 0.1);
                ui.label(tr("\u{3bc} above"));
                num(ui, &mut s.mu_hi, 0.01);
            });
        });
        status_label(ui, "mu");
        let mu_ch = [s.mu_a, s.mu_b, s.mu_f_lo, s.mu_f_hi, s.mu_lo, s.mu_hi] != [def.mu_a, def.mu_b, def.mu_f_lo, def.mu_f_hi, def.mu_lo, def.mu_hi];
        if theme::reset_button_hover(ui, mu_ch, "Reset to the JTG D60-2015 value") {
            (s.mu_a, s.mu_b, s.mu_f_lo, s.mu_f_hi, s.mu_lo, s.mu_hi) = (def.mu_a, def.mu_b, def.mu_f_lo, def.mu_f_hi, def.mu_lo, def.mu_hi);
        }
        ui.end_row();

        for key in ["place", "l0"] {
            if let Some((_, label, _, _)) = JtgD60Settings::STATUS.iter().find(|r| r.0 == key) {
                item(ui, trs(*label));
                note(ui, theme::small(if key == "l0" { "per moving load case (auto / manual)" } else { "rule (not a value)" }));
                status_label(ui, key);
                ui.label("");
                ui.end_row();
            }
        }
        item(ui, tr("Vehicle load 550 kN"));
        note(ui, theme::small(tr("30/120/120/140/140 kN, 3.0+1.4+7.0+1.4 m \u{2014} define a User vehicle to change")));
        theme::status_badge(ui, design_codes::time_dependent::VerificationStatus::VerifiedSecondary, None);
        ui.label("");
        ui.end_row();
        item(ui, tr("Manual \u{3bc}"));
        note(ui, theme::small(tr("Analysis \u{2192} Moving Load Analysis Control \u{2192} Fixed \u{3bc}")));
        ui.label("");
        ui.label("");
        ui.end_row();
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !s.is_default(),
                egui::Button::new(tr("Reset all to JTG D60-2015")),
            )
            .clicked()
        {
            *s = JtgD60Settings::default();
        }
        if !s.is_default() {
            ui.label(theme::small(tr(
                "Modified from the code defaults (saved with the project).",
            )));
        }
    });
    for e in s.validate() {
        ui.colored_label(egui::Color32::from_rgb(220, 90, 70), e);
    }
}

/// Influence-line plot.  PP2a: `markers` are `(s, load N)` axle
/// positions drawn on the line (animation linkage), and hovering
/// shows the ordinate readout at the cursor station.
pub(crate) fn il_plot(ui: &mut egui::Ui, s: &[f64], eta: &[f64], markers: &[(f64, f64)]) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(420.0), 140.0),
        egui::Sense::hover(),
    );
    let p = ui.painter_at(rect);
    let vis = ui.visuals();
    p.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0_f32, vis.weak_text_color()),
        egui::StrokeKind::Inside,
    );
    if s.len() < 2 {
        return;
    }
    let smax = s[s.len() - 1].max(1e-9);
    let emax = eta.iter().fold(0.0f64, |a, v| a.max(v.abs())).max(1e-30);
    let mid = rect.center().y;
    let to = |x: f64, e: f64| {
        egui::pos2(
            rect.left() + 8.0 + (rect.width() - 16.0) * (x / smax) as f32,
            mid - (rect.height() * 0.42) * (e / emax) as f32,
        )
    };
    p.line_segment(
        [to(0.0, 0.0), to(smax, 0.0)],
        egui::Stroke::new(1.0_f32, vis.weak_text_color()),
    );
    let pts: Vec<egui::Pos2> = s.iter().zip(eta).map(|(x, e)| to(*x, *e)).collect();
    p.add(egui::Shape::line(
        pts,
        egui::Stroke::new(2.0_f32, vis.hyperlink_color),
    ));
    // PP2a axle markers at their current stations.
    let axle_col = egui::Color32::from_rgb(220, 40, 200);
    for &(ms, load) in markers {
        if ms < 0.0 || ms > smax {
            continue;
        }
        let e = structural_analysis::moving::ordinate(s, eta, ms);
        let top = to(ms, e);
        let base = to(ms, 0.0);
        p.line_segment([base, top], egui::Stroke::new(1.5_f32, axle_col));
        p.circle_filled(top, 3.5, axle_col);
        if load != 0.0 {
            p.text(
                top + egui::vec2(0.0, -4.0),
                egui::Align2::CENTER_BOTTOM,
                format!("{:.0} kN", load / 1e3),
                egui::FontId::proportional(9.0),
                axle_col,
            );
        }
    }
    let font = egui::FontId::proportional(10.0);
    let (lo, hi) = eta
        .iter()
        .fold((0.0f64, 0.0f64), |(a, b), v| (a.min(*v), b.max(*v)));
    p.text(
        rect.left_top() + egui::vec2(3.0, 3.0),
        egui::Align2::LEFT_TOP,
        trf!("max {:.4e}  min {:.4e}", "最大 {:.4e}  最小 {:.4e}", hi, lo),
        font.clone(),
        vis.text_color(),
    );
    p.text(
        rect.right_bottom() - egui::vec2(3.0, 3.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("s (m) 0 – {}", fmt_num(smax)),
        font.clone(),
        vis.text_color(),
    );
    // PP2a hover readout: station + ordinate under the cursor.
    if let Some(pos) = response.hover_pos() {
        let frac = ((pos.x - rect.left() - 8.0) / (rect.width() - 16.0)).clamp(0.0, 1.0);
        let ms = frac as f64 * smax;
        let e = structural_analysis::moving::ordinate(s, eta, ms);
        let top = to(ms, e);
        p.line_segment(
            [to(ms, 0.0), top],
            egui::Stroke::new(1.0_f32, vis.warn_fg_color),
        );
        p.circle_stroke(top, 4.0, egui::Stroke::new(1.5_f32, vis.warn_fg_color));
        p.text(
            rect.left_bottom() + egui::vec2(3.0, -3.0),
            egui::Align2::LEFT_BOTTOM,
            trf!(
                "s = {:.2} m, \u{3b7} = {:.4e}",
                "s = {:.2} m，η = {:.4e}",
                ms,
                e
            ),
            font,
            vis.warn_fg_color,
        );
    }
}

/// P7 dialog window.
pub fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    let Some(mut d) = app.p7.draft.take() else {
        return;
    };
    let Some(model) = app.project.model.as_ref() else {
        return;
    };
    let mut open = true;
    let (mut apply, mut close) = (false, false);
    let mut show_il: Option<IlView> = None;
    let mut show_surf: Option<SurfView> = None;
    let mut trace: Option<(u32, CompSel, bool)> = None;
    let mut select: Option<(ActiveResult, u32)> = None;
    let selected_members: Vec<u32> = app.selected.members().iter().map(|m| m.0).collect();
    let selected_plates: Vec<u32> = app.selected.plates().iter().map(|p| p.0).collect();
    let current = app.project.analysis_status() == AnalysisStatus::Current;
    let moving_res = app
        .project
        .analysis
        .as_ref()
        .filter(|_| current)
        .and_then(|a| a.moving.as_ref());
    let mut show_lanes = app.p7.show_lanes;
    let mut win = egui::Window::new(trs(d.tool.label()))
        .id(egui::Id::unique(("nx_p7_moving_r", d.tool.label())))
        .collapsible(true)
        .resizable(false)
        .default_pos(egui::pos2(960.0, 140.0));
    if app.p7.pin_right {
        win = win.anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 140.0));
    }
    let read_only = matches!(
        d.tool,
        MovingTool::InfluenceLines
            | MovingTool::InfluenceSurfaces
            | MovingTool::Tracer
            | MovingTool::OptimizationLine
            | MovingTool::OptimizationSurface
            | MovingTool::ReductionMoment
    );
    let is_result = d.tool.is_result();
    win.dockable(ctx, egui::Id::unique(("nx_p7_moving_r", d.tool.label())), trs(d.tool.label())).open(&mut open)
        .show_scrolled_footer(ctx, read_only, |ui| {
            let data = &mut d.data;
            match d.tool {
                MovingTool::Code => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Moving load code"));
                        egui::ComboBox::from_id_salt("p7_code")
                            .selected_text(trs(data.code.label()))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut data.code, apus::moving::MovingCode::JtgD60_2015, tr("China JTG D60-2015"));
                            });
                    });
                    code_settings_editor(ui, &mut data.settings);
                    let errs = data.settings.validate();
                    d.error = errs.first().cloned();
                    ui.label(theme::small(tr("Units are SI internally (N, m). Other codes (AASHTO, Eurocode, …) are not implemented.")));
                }
                MovingTool::Lanes => {
                    let mut new_sel = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, l) in data.lanes.iter().enumerate() {
                            if ui.selectable_label(d.sel == i, trs(&l.name)).clicked() {
                                new_sel = Some(i);
                            }
                        }
                    });
                    if let Some(i) = new_sel {
                        d.sel = i;
                        d.members_text = ids_to_text(&data.lanes[i].members);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr("Add lane")).clicked() {
                            let id = MovingLoadData::next_id(data.lanes.iter().map(|l| l.id));
                            let members = if selected_members.is_empty() {
                                model.members().iter().map(|m| m.id.0).collect()
                            } else {
                                selected_members.clone()
                            };
                            d.members_text = ids_to_text(&members);
                            data.lanes.push(TrafficLane {
                                id,
                                name: trf!("Lane {id}", "车道 {id}"),
                                members,
                                eccentricity: 0.0,
                                width: 3.5,
                                direction: LaneDirection::Both,
                                subdivisions: 4,
                            });
                            d.sel = data.lanes.len() - 1;
                        }
                        if ui.add_enabled(d.sel < data.lanes.len(), egui::Button::new(tr("Delete lane"))).clicked() {
                            let id = data.lanes[d.sel].id;
                            data.lanes.remove(d.sel);
                            for c in &mut data.cases {
                                c.lanes.retain(|l| *l != id);
                            }
                            // MVb: lane supports / reaction positions
                            // on the deleted lane drop with it.
                            data.lane_supports.retain(|x| x.lane != id);
                            data.reaction_positions.retain(|x| x.lane != id);
                            d.sel = 0;
                            d.members_text = data.lanes.first().map(|l| ids_to_text(&l.members)).unwrap_or_default();
                        }
                    });
                    if let Some(l) = data.lanes.get_mut(d.sel) {
                        // Polish round (item 2): form rows — in a Grid the
                        // wrapped "From selection" button overlapped the
                        // eccentricity row; the element field now leaves room
                        // for the button on the same line.
                        let lw = theme::form_label_width(ui);
                        theme::form_row(ui, lw, tr("Name"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(f32::INFINITY));
                        });
                        theme::form_row(ui, lw, tr("Elements (travel order)"), |ui| {
                            let btn = egui::Button::new(tr("From selection"));
                            let btn_w = ui
                                .painter()
                                .layout_no_wrap(tr("From selection").to_string(), egui::TextStyle::Button.resolve(ui.style()), egui::Color32::WHITE)
                                .size()
                                .x
                                + 2.0 * ui.spacing().button_padding.x;
                            let field_w = (ui.available_width() - btn_w - ui.spacing().item_spacing.x - 4.0).max(80.0);
                            if ui.add(egui::TextEdit::singleline(&mut d.members_text).desired_width(field_w)).changed() {
                                match parse_ids(&d.members_text) {
                                    Ok(v) => {
                                        l.members = v;
                                        d.error = None;
                                    }
                                    Err(e) => d.error = Some(e),
                                }
                            }
                            if ui.add_enabled(!selected_members.is_empty(), btn).clicked() {
                                l.members = selected_members.clone();
                                d.members_text = ids_to_text(&l.members);
                            }
                        });
                        theme::form_row(ui, lw, tr("Eccentricity (m)"), |ui| {
                            ui.add(egui::DragValue::new(&mut l.eccentricity).speed(0.05));
                        });
                        theme::form_row(ui, lw, tr("Lane width (m)"), |ui| {
                            ui.add(egui::DragValue::new(&mut l.width).speed(0.05).range(0.1..=20.0));
                        });
                        theme::form_row(ui, lw, tr("Direction"), |ui| {
                            egui::ComboBox::from_id_salt("p7_dir").selected_text(trs(l.direction.label())).show_ui(ui, |ui| {
                                for k in LaneDirection::ALL {
                                    ui.selectable_value(&mut l.direction, k, trs(k.label()));
                                }
                            });
                        });
                        theme::form_row(ui, lw, tr("Stations per element"), |ui| {
                            ui.add(egui::DragValue::new(&mut l.subdivisions).range(1..=50));
                        });
                    }
                    ui.checkbox(&mut show_lanes, tr("Show lanes in the viewport"));
                    ui.label(theme::small(
                        tr("Eccentricity is horizontal, positive to the left of the first element's direction (+Z for a lane along +X). The lane adds the torque e·P about the element axis. For plate decks use Traffic Surface Lanes (influence surfaces, partial)."),
                    ));
                }
                MovingTool::SurfaceLanes => {
                    let mut new_sel = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, l) in data.surface_lanes.iter().enumerate() {
                            if ui.selectable_label(d.sel == i, trs(&l.name)).clicked() {
                                new_sel = Some(i);
                            }
                        }
                    });
                    if let Some(i) = new_sel {
                        d.sel = i;
                        d.plates_text = ids_to_text(&data.surface_lanes[i].plates);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr("Add surface lane")).clicked() {
                            let id = MovingLoadData::next_id(data.surface_lanes.iter().map(|l| l.id));
                            let plates = if selected_plates.is_empty() {
                                model.plates().plates.iter().map(|p| p.id).collect()
                            } else {
                                selected_plates.clone()
                            };
                            d.plates_text = ids_to_text(&plates);
                            data.surface_lanes.push(SurfaceLane {
                                id,
                                name: trf!("Surface lane {id}", "面车道 {id}"),
                                plates,
                                heading_deg: 0.0,
                                offset: 0.0,
                                width: 3.5,
                                direction: LaneDirection::Both,
                                distribution_width: 0.0,
                            });
                            d.sel = data.surface_lanes.len() - 1;
                        }
                        if ui
                            .add_enabled(d.sel < data.surface_lanes.len(), egui::Button::new(tr("Delete surface lane")))
                            .clicked()
                        {
                            let id = data.surface_lanes[d.sel].id;
                            data.surface_lanes.remove(d.sel);
                            for c in &mut data.cases {
                                c.surface_lanes.retain(|l| *l != id);
                            }
                            d.sel = 0;
                            d.plates_text = data
                                .surface_lanes
                                .first()
                                .map(|l| ids_to_text(&l.plates))
                                .unwrap_or_default();
                        }
                    });
                    if let Some(l) = data.surface_lanes.get_mut(d.sel) {
                        let lw = theme::form_label_width(ui);
                        theme::form_row(ui, lw, tr("Name"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(f32::INFINITY));
                        });
                        theme::form_row(ui, lw, tr("Plates"), |ui| {
                            let btn = egui::Button::new(tr("From selection"));
                            let btn_w = ui
                                .painter()
                                .layout_no_wrap(tr("From selection").to_string(), egui::TextStyle::Button.resolve(ui.style()), egui::Color32::WHITE)
                                .size()
                                .x
                                + 2.0 * ui.spacing().button_padding.x;
                            let field_w = (ui.available_width() - btn_w - ui.spacing().item_spacing.x - 4.0).max(80.0);
                            if ui.add(egui::TextEdit::singleline(&mut d.plates_text).desired_width(field_w)).changed() {
                                match parse_ids(&d.plates_text) {
                                    Ok(v) => {
                                        l.plates = v;
                                        d.error = None;
                                    }
                                    Err(e) => d.error = Some(e),
                                }
                            }
                            if ui.add_enabled(!selected_plates.is_empty(), btn).clicked() {
                                l.plates = selected_plates.clone();
                                d.plates_text = ids_to_text(&l.plates);
                            }
                        });
                        theme::form_row(ui, lw, tr("Heading (deg, plan)"), |ui| {
                            ui.add(egui::DragValue::new(&mut l.heading_deg).speed(1.0).range(-180.0..=180.0));
                            if theme::reset_button_hover(ui, l.heading_deg != 0.0, "Reset to the default (0 deg, +X)") {
                                l.heading_deg = 0.0;
                            }
                        });
                        theme::form_row(ui, lw, tr("Offset (m, left +)"), |ui| {
                            ui.add(egui::DragValue::new(&mut l.offset).speed(0.05));
                            if theme::reset_button_hover(ui, l.offset != 0.0, "Reset to the default (0)") {
                                l.offset = 0.0;
                            }
                        });
                        theme::form_row(ui, lw, tr("Lane width (m)"), |ui| {
                            ui.add(egui::DragValue::new(&mut l.width).speed(0.05).range(0.1..=30.0));
                            if theme::reset_button_hover(ui, l.width != 3.5, "Reset to the default (3.5 m)") {
                                l.width = 3.5;
                            }
                        });
                        theme::form_row(ui, lw, tr("Direction"), |ui| {
                            egui::ComboBox::from_id_salt("p7_sdir").selected_text(trs(l.direction.label())).show_ui(ui, |ui| {
                                for k in LaneDirection::ALL {
                                    ui.selectable_value(&mut l.direction, k, trs(k.label()));
                                }
                            });
                        });
                        theme::form_row(ui, lw, tr("Wheel distribution width (m)"), |ui| {
                            ui.add(egui::DragValue::new(&mut l.distribution_width).speed(0.05).range(0.0..=5.0));
                            if theme::reset_button_hover(ui, l.distribution_width != 0.0, "Reset to the default (0 = point wheel)") {
                                l.distribution_width = 0.0;
                            }
                        });
                    }
                    ui.separator();
                    ui.strong(trf!(
                        "Selected response channels ({}/{})",
                        "已选响应通道（{}/{}）",
                        data.surface_channels.len(),
                        data.control.max_channels
                    ));
                    let mut del_ch = None;
                    for (i, ch) in data.surface_channels.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(trs(ch.label()));
                            if ui.small_button(tr("Del")).clicked() {
                                del_ch = Some(i);
                            }
                        });
                    }
                    if let Some(i) = del_ch {
                        data.surface_channels.remove(i);
                    }
                    ui.horizontal_wrapped(|ui| {
                        let nc = &mut d.new_channel;
                        egui::ComboBox::from_id_salt("p7_ch_kind")
                            .selected_text(trs(nc.kind.label()))
                            .show_ui(ui, |ui| {
                                for k in [
                                    ChannelKind::Displacement,
                                    ChannelKind::Reaction,
                                    ChannelKind::MemberForce,
                                    ChannelKind::PlateCentroid,
                                ] {
                                    ui.selectable_value(&mut nc.kind, k, trs(k.label()));
                                }
                            });
                        ui.label(trs(match nc.kind {
                            ChannelKind::MemberForce => "Element",
                            ChannelKind::PlateCentroid => "Plate",
                            _ => "Node",
                        }));
                        ui.add(egui::DragValue::new(&mut nc.id).range(0..=u32::MAX));
                        let labels: &[&str] = match nc.kind {
                            ChannelKind::Displacement => &DISP_LABELS,
                            ChannelKind::Reaction => &FORCE_LABELS,
                            ChannelKind::PlateCentroid => &PLATE_LABELS,
                            ChannelKind::MemberForce => &[
                                "Axial I", "Shear-y I", "Shear-z I", "Torsion I", "Moment-y I", "Moment-z I",
                                "Axial J", "Shear-y J", "Shear-z J", "Torsion J", "Moment-y J", "Moment-z J",
                            ],
                        };
                        if nc.component as usize >= labels.len() {
                            nc.component = 0;
                        }
                        egui::ComboBox::from_id_salt("p7_ch_comp")
                            .selected_text(trs(labels[nc.component as usize]))
                            .show_ui(ui, |ui| {
                                for (k, l) in labels.iter().enumerate() {
                                    ui.selectable_value(&mut nc.component, k as u8, trs(*l));
                                }
                            });
                        if ui.button(tr("Add channel")).clicked() {
                            if data.surface_channels.contains(&d.new_channel) {
                                d.error = Some(tr("That channel is already selected.").to_string());
                            } else {
                                data.surface_channels.push(d.new_channel);
                                d.error = None;
                            }
                        }
                    });
                    ui.checkbox(&mut show_lanes, tr("Show lanes in the viewport"));
                    ui.label(theme::small(tr(
                        "Partial: influence surfaces by the adjoint method for the selected channels only — unselected components are unavailable (never zero) in envelopes, combinations, tables and AI queries. Plate values are centroid resultants Nx Ny Nxy Mx My Mxy Qx Qy (Mx > 0 = top face in tension, so sagging is negative). Load points are the lane plate nodes: peak ordinates are mesh-dependent; distribution width 0 = point wheel (singular peak), > 0 spreads by a (1-(d/r)^2) convention (partial, not a pavement model). Civil NX native surface-lane fields are unverified.",
                    )));
                }
                MovingTool::Vehicles => {
                    let mut new_sel = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, v) in data.vehicles.iter().enumerate() {
                            if ui.selectable_label(d.sel == i, trs(&v.name)).clicked() {
                                new_sel = Some(i);
                            }
                        }
                    });
                    if let Some(i) = new_sel {
                        d.sel = i;
                        if let VehicleKind::UserTruck { axles } = &data.vehicles[i].kind {
                            d.axles_text = axles_to_text(axles);
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Add:"));
                        let add = |name: &str, kind: VehicleKind, data: &mut MovingLoadData| {
                            let id = MovingLoadData::next_id(data.vehicles.iter().map(|v| v.id));
                            data.vehicles.push(Vehicle { id, name: name.into(), kind, wheel_track: 1.8 });
                            data.vehicles.len() - 1
                        };
                        if ui.button(tr("JTG lane I")).clicked() {
                            d.sel = add("CH-CD (Class I)", VehicleKind::JtgLane { class: JtgClass::I }, data);
                        }
                        if ui.button(tr("JTG lane II")).clicked() {
                            d.sel = add("CH-CD (Class II)", VehicleKind::JtgLane { class: JtgClass::II }, data);
                        }
                        if ui.button(tr("JTG 550 kN vehicle")).clicked() {
                            d.sel = add("CH-CL (550 kN)", VehicleKind::JtgTruck, data);
                        }
                        if ui.button(tr("User lane")).clicked() {
                            d.sel = add("User lane", VehicleKind::UserLane { q: 10.0e3, p: 300.0e3, p_shear: 360.0e3 }, data);
                        }
                        if ui.button(tr("User surface load")).clicked() {
                            d.sel = add("User surface load", VehicleKind::UserSurface { q: 5.0e3, p: 200.0e3 }, data);
                        }
                        if ui.button(tr("User vehicle")).clicked() {
                            let axles = vec![[0.0, 100.0e3], [4.0, 200.0e3]];
                            d.axles_text = axles_to_text(&axles);
                            d.sel = add("User vehicle", VehicleKind::UserTruck { axles }, data);
                        }
                    });
                    if ui.add_enabled(d.sel < data.vehicles.len(), egui::Button::new(tr("Delete vehicle"))).clicked() {
                        let gone = data.vehicles.remove(d.sel).id;
                        // MVb: drop the vehicle from vehicle classes.
                        for c in &mut data.vehicle_classes {
                            c.entries.retain(|e| e.vehicle != gone);
                        }
                        d.sel = 0;
                    }
                    if let Some(v) = data.vehicles.get_mut(d.sel) {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Name"));
                            ui.text_edit_singleline(&mut v.name);
                        });
                        ui.label(theme::small(v.kind.label()));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Wheel track (m, surface lanes)"));
                            ui.add(egui::DragValue::new(&mut v.wheel_track).speed(0.05).range(0.1..=5.0));
                            if theme::reset_button_hover(ui, v.wheel_track != 1.8, "Reset to the default (1.8 m)") {
                                v.wheel_track = 1.8;
                            }
                        });
                        match &mut v.kind {
                            VehicleKind::JtgLane { class } => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.radio_value(class, JtgClass::I, trs(JtgClass::I.label()));
                                    ui.radio_value(class, JtgClass::II, trs(JtgClass::II.label()));
                                });
                                let mut l0: f64 = ctx.data(|m| m.get_temp(egui::Id::unique("p7_l0"))).unwrap_or(30.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(tr("Preview for L0 (m)"));
                                    ui.add(egui::DragValue::new(&mut l0).speed(0.5).range(0.0..=2000.0));
                                });
                                ctx.data_mut(|m| m.insert_temp(egui::Id::unique("p7_l0"), l0));
                                let c = match class {
                                    JtgClass::I => design_codes::jtg_d60::HighwayClass::I,
                                    JtgClass::II => design_codes::jtg_d60::HighwayClass::II,
                                };
                                let prm = data.settings.to_params();
                                let (q, p) = prm.lane_load(c, l0);
                                ui.label(theme::mono(trf!(
                                    "qk = {} kN/m   Pk = {} kN   (shear: {}·Pk = {} kN)", "qk = {} kN/m   Pk = {} kN   （剪力：{}·Pk = {} kN）",
                                    fmt_num(q),
                                    fmt_num(p),
                                    fmt_num(prm.pk_shear_factor),
                                    fmt_num(prm.pk_shear_factor * p)
                                )));
                                ui.label(theme::small(tr("Values from Load \u{2192} Moving Load Code (editable).")));
                            }
                            VehicleKind::JtgTruck => {
                                egui::Grid::new("p7_truck").num_columns(3).striped(true).show(ui, |ui| {
                                    ui.strong(tr("Axle"));
                                    ui.strong(tr("Offset from front (m)"));
                                    ui.strong(tr("Load (kN)"));
                                    ui.end_row();
                                    for (i, (o, p)) in design_codes::jtg_d60::STANDARD_TRUCK.iter().enumerate() {
                                        ui.label((i + 1).to_string());
                                        ui.label(trs(fmt_num(*o)));
                                        ui.label(trs(fmt_num(*p)));
                                        ui.end_row();
                                    }
                                });
                                ui.label(theme::small(tr("Total 550 kN, length 15 m. On surface lanes each axle is two wheels at the wheel track above (partial: discrete placement scan).")));
                            }
                            VehicleKind::UserLane { q, p, p_shear } => {
                                egui::Grid::new("p7_ul").num_columns(2).show(ui, |ui| {
                                    for (lbl, v, k) in [("Uniform q (kN/m)", q, 1e3), ("Concentrated P (kN)", p, 1e3), ("P for shear (kN)", p_shear, 1e3)] {
                                        ui.label(trs(lbl));
                                        let mut kv = *v / k;
                                        if ui.add(egui::DragValue::new(&mut kv).speed(1.0).range(0.0..=1e6)).changed() {
                                            *v = kv * k;
                                        }
                                        ui.end_row();
                                    }
                                });
                            }
                            VehicleKind::UserSurface { q, p } => {
                                egui::Grid::new("p7_us").num_columns(2).show(ui, |ui| {
                                    for (lbl, v) in [("Uniform q (kN/m²)", q), ("Concentrated P (kN)", p)] {
                                        ui.label(trs(lbl));
                                        let mut kv = *v / 1e3;
                                        if ui.add(egui::DragValue::new(&mut kv).speed(0.5).range(0.0..=1e6)).changed() {
                                            *v = kv * 1e3;
                                        }
                                        ui.end_row();
                                    }
                                });
                                ui.label(theme::small(tr(
                                    "User surface load for surface lanes only: q on the adverse ordinate region (tributary areas), P at the peak load point. This is not a JTG lane load divided by width — JTG lane loads stay on line lanes.",
                                )));
                            }
                            VehicleKind::UserTruck { axles } => {
                                ui.label(tr("Axles: spacing from previous axle (m), load (kN) — one per line"));
                                if ui.add(egui::TextEdit::multiline(&mut d.axles_text).desired_rows(5).code_editor()).changed() {
                                    match parse_axles(&d.axles_text) {
                                        Ok(a) if !a.is_empty() => {
                                            *axles = a;
                                            d.error = None;
                                        }
                                        Ok(_) => d.error = Some("at least one axle".into()),
                                        Err(e) => d.error = Some(e),
                                    }
                                }
                                let total: f64 = axles.iter().map(|a| a[1]).sum::<f64>() / 1e3;
                                ui.label(theme::small(trf!("{} axles, total {} kN", "{} 个车轴，总重 {} kN", axles.len(), fmt_num(total))));
                            }
                        }
                    }
                }
                MovingTool::Cases => {
                    let mut new_sel = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, c) in data.cases.iter().enumerate() {
                            if ui.selectable_label(d.sel == i, trs(&c.name)).clicked() {
                                new_sel = Some(i);
                            }
                        }
                    });
                    if let Some(i) = new_sel {
                        d.sel = i;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !data.vehicles.is_empty() && (!data.lanes.is_empty() || !data.surface_lanes.is_empty()),
                                egui::Button::new(tr("Add case")),
                            )
                            .clicked()
                        {
                            let id = MovingLoadData::next_id(data.cases.iter().map(|c| c.id));
                            let n = (data.lanes.len() + data.surface_lanes.len()) as u32;
                            data.cases.push(MovingLoadCase {
                                id,
                                name: format!("MV{id}"),
                                vehicle: data.vehicles[0].id,
                                lanes: if data.lanes.is_empty() {
                                    Vec::new()
                                } else {
                                    data.lanes.iter().map(|l| l.id).collect()
                                },
                                surface_lanes: if data.lanes.is_empty() {
                                    data.surface_lanes.iter().map(|l| l.id).collect()
                                } else {
                                    Vec::new()
                                },
                                min_lanes: 1,
                                max_lanes: n.max(1),
                                scale: 1.0,
                                span: 0.0,
                                lane_factors: true,
                                vehicle_class: None,
                            });
                            d.sel = data.cases.len() - 1;
                        }
                        if ui.add_enabled(d.sel < data.cases.len(), egui::Button::new(tr("Delete case"))).clicked() {
                            data.cases.remove(d.sel);
                            d.sel = 0;
                        }
                    });
                    let vehicles: Vec<(u32, String)> = data.vehicles.iter().map(|v| (v.id, v.name.clone())).collect();
                    let lanes: Vec<(u32, String)> = data.lanes.iter().map(|l| (l.id, l.name.clone())).collect();
                    let surface_lanes: Vec<(u32, String)> =
                        data.surface_lanes.iter().map(|l| (l.id, l.name.clone())).collect();
                    let classes: Vec<(u32, String)> = data
                        .vehicle_classes
                        .iter()
                        .map(|c| (c.id, c.name.clone()))
                        .collect();
                    if let Some(c) = data.cases.get_mut(d.sel) {
                        egui::Grid::new("p7_case").num_columns(2).show(ui, |ui| {
                            ui.label(tr("Name"));
                            ui.text_edit_singleline(&mut c.name);
                            ui.end_row();
                            ui.label(tr("Vehicle"));
                            let vn = vehicles.iter().find(|v| v.0 == c.vehicle).map(|v| v.1.clone()).unwrap_or_default();
                            egui::ComboBox::from_id_salt("p7_cv").selected_text(trs(vn)).show_ui(ui, |ui| {
                                for (id, n) in &vehicles {
                                    ui.selectable_value(&mut c.vehicle, *id, trs(n));
                                }
                            });
                            ui.end_row();
                            ui.label(tr("Vehicle class"));
                            let cln = c
                                .vehicle_class
                                .and_then(|id| classes.iter().find(|x| x.0 == id))
                                .map(|x| x.1.clone())
                                .unwrap_or_else(|| tr("(single vehicle)").to_string());
                            egui::ComboBox::from_id_salt("p7_cclass")
                                .selected_text(trs(cln))
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(c.vehicle_class.is_none(), tr("(single vehicle)"))
                                        .clicked()
                                    {
                                        c.vehicle_class = None;
                                    }
                                    for (id, n) in &classes {
                                        if ui
                                            .selectable_label(c.vehicle_class == Some(*id), trs(n))
                                            .clicked()
                                        {
                                            c.vehicle_class = Some(*id);
                                        }
                                    }
                                });
                            ui.end_row();
                            ui.label(tr("Lanes"));
                            ui.horizontal_wrapped(|ui| {
                                for (id, n) in &lanes {
                                    let mut on = c.lanes.contains(id);
                                    if ui.checkbox(&mut on, trs(n)).changed() {
                                        if on {
                                            c.lanes.push(*id);
                                        } else {
                                            c.lanes.retain(|x| x != id);
                                        }
                                    }
                                }
                            });
                            ui.end_row();
                            ui.label(tr("Surface lanes"));
                            ui.horizontal_wrapped(|ui| {
                                if surface_lanes.is_empty() {
                                    ui.label(theme::small(tr("(none defined)")));
                                }
                                for (id, n) in &surface_lanes {
                                    let mut on = c.surface_lanes.contains(id);
                                    if ui.checkbox(&mut on, trs(n)).changed() {
                                        if on {
                                            c.surface_lanes.push(*id);
                                        } else {
                                            c.surface_lanes.retain(|x| x != id);
                                        }
                                    }
                                }
                            });
                            ui.end_row();
                            ui.label(tr("Loaded lanes min / max"));
                            ui.horizontal_wrapped(|ui| {
                                ui.add(egui::DragValue::new(&mut c.min_lanes).range(1..=8));
                                ui.add(egui::DragValue::new(&mut c.max_lanes).range(1..=8));
                            });
                            ui.end_row();
                            ui.label(tr("Scale factor"));
                            ui.add(egui::DragValue::new(&mut c.scale).speed(0.05));
                            ui.end_row();
                            ui.label(tr("Computed span L0"));
                            ui.vertical(|ui| {
                                let mut auto = c.span <= 0.0;
                                ui.horizontal_wrapped(|ui| {
                                    if ui.radio_value(&mut auto, true, tr("Auto (longest span on the lanes)")).changed() {
                                        c.span = 0.0;
                                    }
                                    if ui.radio_value(&mut auto, false, tr("Manual")).changed() && c.span <= 0.0 {
                                        c.span = 30.0;
                                    }
                                });
                                if !auto {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("L0 (m)");
                                        ui.add(egui::DragValue::new(&mut c.span).speed(0.5).range(0.01..=5000.0));
                                    });
                                }
                                if let Some(r) = moving_res.and_then(|m| m.case(c.id)) {
                                    ui.label(theme::small(trf!("Last analysis used L0 = {} m", "上次分析采用 L0 = {} m", fmt_num(r.l0))));
                                }
                                ui.label(theme::small(tr("Auto rule: JTG B01-2014 \u{a7}7.0.7 (max computed span) \u{2014} verified (secondary)")));
                            });
                            ui.end_row();
                            ui.label(tr("Multi-lane factors"));
                            ui.checkbox(&mut c.lane_factors, tr("Apply \u{3be}k (values in Moving Load Code)"));
                            ui.end_row();
                        });
                    }
                    ui.label(theme::small(
                        tr("Lane loads use only adverse influence areas + Pk at the peak; vehicles are moved exactly over every station (both directions per lane setting). Envelopes are component-wise; the tracer gives concurrent forces. Line and surface lanes cannot mix in one case; surface cases take user surface loads / vehicles only and cover the selected channels (partial)."),
                    ));
                }
                MovingTool::Control => {
                    let ctl = &mut data.control;
                    ui.strong(tr("Impact factor (JTG D60-2015 §4.3.2)"));
                    let mut mode = match ctl.impact {
                        ImpactMode::None => 0,
                        ImpactMode::JtgMode => 1,
                        ImpactMode::JtgFrequency { .. } => 2,
                        ImpactMode::Fixed { .. } => 3,
                    };
                    let prev = mode;
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut mode, 0, tr("None"));
                        ui.radio_value(&mut mode, 1, tr("From eigen mode"));
                        ui.radio_value(&mut mode, 2, tr("From frequency"));
                        ui.radio_value(&mut mode, 3, tr("Fixed \u{3bc}"));
                    });
                    if mode != prev {
                        ctl.impact = match mode {
                            0 => ImpactMode::None,
                            1 => ImpactMode::JtgMode,
                            2 => ImpactMode::JtgFrequency { f: 3.0 },
                            _ => ImpactMode::Fixed { mu: 0.3 },
                        };
                    }
                    match &mut ctl.impact {
                        ImpactMode::JtgMode => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tr("Mode number"));
                                ui.add(egui::DragValue::new(&mut ctl.impact_mode).range(1..=100));
                            });
                            ui.label(theme::small(tr("Needs Analysis \u{2192} Eigenvalue Analysis Control. Pick the vertical bending mode.")));
                        }
                        ImpactMode::JtgFrequency { f } => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tr("f (Hz)"));
                                ui.add(egui::DragValue::new(f).speed(0.05).range(0.01..=100.0));
                                ui.label(theme::mono(format!(
                                    "\u{3bc} = {:.4}",
                                    data.settings.to_params().impact_factor(*f)
                                )));
                            });
                        }
                        ImpactMode::Fixed { mu } => {
                            ui.add(egui::DragValue::new(mu).speed(0.01).range(0.0..=2.0));
                        }
                        ImpactMode::None => {}
                    }
                    ui.separator();
                    ui.checkbox(&mut ctl.pk_shear_reactions, trf!("Apply {}\u{b7}Pk to support reactions (always applied to member shear)", "支座反力采用 {}·Pk（构件剪力始终采用）", fmt_num(data.settings.pk_shear_factor)));
                    ui.checkbox(&mut ctl.longitudinal, tr("Longitudinal reduction (table in Moving Load Code)"));
                    ui.separator();
                    ui.strong(tr("Influence surfaces / memory (partial)"));
                    egui::Grid::new("p7_ctl_mv").num_columns(3).show(ui, |ui| {
                        ui.label(tr("Max selected channels"));
                        ui.add(egui::DragValue::new(&mut ctl.max_channels).range(1..=10000));
                        if theme::reset_button_hover(ui, ctl.max_channels != 200, "Reset to the default (200)") {
                            ctl.max_channels = 200;
                        }
                        ui.end_row();
                        ui.label(tr("Line-lane table memory warning (MiB)"));
                        ui.add(egui::DragValue::new(&mut ctl.line_table_warn_mib).speed(1.0).range(0.1..=100000.0));
                        if theme::reset_button_hover(ui, ctl.line_table_warn_mib != 64.0, "Reset to the default (64 MiB)") {
                            ctl.line_table_warn_mib = 64.0;
                        }
                        ui.end_row();
                        ui.label(tr("Surface load-point spacing warning (m)"));
                        ui.add(egui::DragValue::new(&mut ctl.surface_spacing_warn).speed(0.1).range(0.01..=100.0));
                        if theme::reset_button_hover(ui, ctl.surface_spacing_warn != 2.0, "Reset to the default (2 m)") {
                            ctl.surface_spacing_warn = 2.0;
                        }
                        ui.end_row();
                    });
                    ui.label(theme::small(tr(
                        "Exceeding the channel cap refuses the run before solving (one adjoint solve per channel). The memory threshold only warns. Coarse load-point spacing underestimates peak ordinates (mesh-dependent, partial).",
                    )));
                    ui.label(theme::small(tr("Results: max / min of reactions, displacements and beam end forces, selectable in the result list; RS and moving cases can be added to load combinations (Load \u{2192} Combination type).")));
                }
                MovingTool::InfluenceSurfaces => {
                    let lanes: Vec<(u32, String)> =
                        model.moving().surface_lanes.iter().map(|l| (l.id, l.name.clone())).collect();
                    let channels: Vec<String> =
                        model.moving().surface_channels.iter().map(|c| c.label()).collect();
                    ui.horizontal_wrapped(|ui| {
                        let ln = lanes
                            .iter()
                            .find(|l| l.0 == d.surf_lane)
                            .map(|l| l.1.clone())
                            .unwrap_or_else(|| "(none)".into());
                        egui::ComboBox::from_label(tr("Surface lane"))
                            .selected_text(trs(ln))
                            .show_ui(ui, |ui| {
                                for (id, n) in &lanes {
                                    ui.selectable_value(&mut d.surf_lane, *id, trs(n));
                                }
                            });
                    });
                    ui.horizontal_wrapped(|ui| {
                        if d.surf_channel >= channels.len() {
                            d.surf_channel = 0;
                        }
                        let cn = channels.get(d.surf_channel).cloned().unwrap_or_else(|| "(none)".into());
                        egui::ComboBox::from_label(tr("Channel"))
                            .selected_text(trs(cn))
                            .show_ui(ui, |ui| {
                                for (i, n) in channels.iter().enumerate() {
                                    ui.selectable_value(&mut d.surf_channel, i, trs(n));
                                }
                            });
                    });
                    match moving_res {
                        Some(mv) => {
                            if let Some(l) = mv.surface_lanes.iter().find(|l| l.id == d.surf_lane) {
                                for w in &l.warnings {
                                    ui.label(theme::small(w.as_str()).color(ui.visuals().warn_fg_color));
                                }
                                if let Some(eta) = l.ordinates.get(d.surf_channel) {
                                    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                                    for e in eta {
                                        lo = lo.min(*e);
                                        hi = hi.max(*e);
                                    }
                                    let in_strip = l.points.iter().filter(|p| p.in_strip).count();
                                    ui.label(theme::mono(trf!(
                                        "Ordinates: {} load points ({} in strip), min {:.4e}, max {:.4e}",
                                        "纵标：{} 个荷载点（条带内 {}），最小 {:.4e}，最大 {:.4e}",
                                        l.points.len(),
                                        in_strip,
                                        lo,
                                        hi
                                    )));
                                    ui.label(theme::mono(trf!(
                                        "Load-point spacing max {:.2} m, fingerprint {:016x}",
                                        "荷载点最大间距 {:.2} m，指纹 {:016x}",
                                        l.spacing_max,
                                        l.fingerprint
                                    )));
                                    if ui.button(tr("Show in viewport")).clicked() {
                                        show_surf = Some(SurfView {
                                            lane: d.surf_lane,
                                            channel: d.surf_channel,
                                        });
                                    }
                                } else {
                                    ui.label(theme::small(tr("No selected channel — define channels in Traffic Surface Lanes.")));
                                }
                            } else {
                                ui.label(theme::small(tr(
                                    "This surface lane is not used by any moving load case (no influence surface computed).",
                                )));
                            }
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                for c in &mv.cases {
                                    if ui.small_button(trf!("{} max", "{} 最大", c.name)).clicked() {
                                        select = Some((ActiveResult::MovingMax, c.id));
                                    }
                                    if ui.small_button(trf!("{} min", "{} 最小", c.name)).clicked() {
                                        select = Some((ActiveResult::MovingMin, c.id));
                                    }
                                }
                            });
                            for c in &mv.cases {
                                for w in &c.warnings {
                                    ui.label(theme::small(w.as_str()).color(ui.visuals().warn_fg_color));
                                }
                            }
                        }
                        None => {
                            ui.label(theme::small(tr("No current moving-load result: define moving load cases and run the analysis.")));
                        }
                    }
                    ui.label(theme::small(tr(
                        "Partial: ordinates per unit downward load at the lane plate nodes (adjoint method), selected channels only; unselected components are unavailable, not zero. Plate centroid Mx > 0 = top face in tension (sagging negative). Peak ordinates are mesh-dependent. Tables: Influence Surface / Surface Envelope (CSV export there).",
                    )));
                }
                MovingTool::VehicleClasses => {
                    let mut new_sel = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, c) in data.vehicle_classes.iter().enumerate() {
                            if ui.selectable_label(d.sel == i, trs(&c.name)).clicked() {
                                new_sel = Some(i);
                            }
                        }
                    });
                    if let Some(i) = new_sel {
                        d.sel = i;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!data.vehicles.is_empty(), egui::Button::new(tr("Add vehicle class")))
                            .clicked()
                        {
                            let id = MovingLoadData::next_id(data.vehicle_classes.iter().map(|c| c.id));
                            data.vehicle_classes.push(apus::moving::VehicleClass {
                                id,
                                name: format!("Class {id}"),
                                mode: Default::default(),
                                entries: data
                                    .vehicles
                                    .iter()
                                    .map(|v| apus::moving::VehicleClassEntry {
                                        vehicle: v.id,
                                        factor: 1.0,
                                    })
                                    .collect(),
                            });
                            d.sel = data.vehicle_classes.len() - 1;
                        }
                        if ui
                            .add_enabled(d.sel < data.vehicle_classes.len(), egui::Button::new(tr("Delete vehicle class")))
                            .clicked()
                        {
                            let gone = data.vehicle_classes.remove(d.sel).id;
                            for c in &mut data.cases {
                                if c.vehicle_class == Some(gone) {
                                    c.vehicle_class = None;
                                }
                            }
                            d.sel = 0;
                        }
                    });
                    let vehicles: Vec<(u32, String)> =
                        data.vehicles.iter().map(|v| (v.id, v.name.clone())).collect();
                    if let Some(c) = data.vehicle_classes.get_mut(d.sel) {
                        egui::Grid::new("p7_vclass").num_columns(2).show(ui, |ui| {
                            ui.label(tr("Name"));
                            ui.text_edit_singleline(&mut c.name);
                            ui.end_row();
                            ui.label(tr("Combination"));
                            egui::ComboBox::from_id_salt("p7_vclass_mode")
                                .selected_text(trs(c.mode.label()))
                                .show_ui(ui, |ui| {
                                    for mode in apus::moving::VehicleClassMode::ALL {
                                        ui.selectable_value(&mut c.mode, mode, trs(mode.label()));
                                    }
                                });
                            ui.end_row();
                        });
                        ui.strong(tr("Vehicles (factor editable, Reset = 1)"));
                        for (vid, vname) in &vehicles {
                            ui.horizontal_wrapped(|ui| {
                                let pos = c.entries.iter().position(|e| e.vehicle == *vid);
                                let mut on = pos.is_some();
                                if ui.checkbox(&mut on, trs(vname)).changed() {
                                    if on {
                                        c.entries.push(apus::moving::VehicleClassEntry {
                                            vehicle: *vid,
                                            factor: 1.0,
                                        });
                                    } else {
                                        c.entries.retain(|e| e.vehicle != *vid);
                                    }
                                }
                                if let Some(e) = c.entries.iter_mut().find(|e| e.vehicle == *vid) {
                                    ui.label(tr("factor"));
                                    ui.add(egui::DragValue::new(&mut e.factor).speed(0.05).range(0.0..=100.0));
                                    if theme::reset_button_hover(ui, e.factor != 1.0, "Reset to the default (1)") {
                                        e.factor = 1.0;
                                    }
                                }
                            });
                        }
                        if c.entries.is_empty() {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                tr("A vehicle class needs at least one vehicle."),
                            );
                        }
                    }
                    ui.label(theme::small(tr(
                        "Partial: envelope = component-wise governing vehicle (reported); weighted sum = vehicles act together in the entry proportions. Assign the class in Moving Load Cases. Civil native vehicle-class semantics unverified.",
                    )));
                }
                MovingTool::LaneSupports => {
                    let mut new_sel = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, x) in data.lane_supports.iter().enumerate() {
                            if ui.selectable_label(d.sel == i, trs(&x.name)).clicked() {
                                new_sel = Some(i);
                            }
                        }
                    });
                    if let Some(i) = new_sel {
                        d.sel = i;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!data.lanes.is_empty(), egui::Button::new(tr("Add lane support")))
                            .clicked()
                        {
                            let id = MovingLoadData::next_id(data.lane_supports.iter().map(|x| x.id));
                            let lane = data.lanes[0].clone();
                            let node = lane
                                .members
                                .first()
                                .and_then(|m| model.members().iter().find(|x| x.id.0 == *m))
                                .map_or(1, |m| m.node_j.0);
                            data.lane_supports.push(apus::moving::LaneSupport {
                                id,
                                name: format!("Pier {id}"),
                                lane: lane.id,
                                node,
                                scope: Default::default(),
                                width: 1.0,
                                span_ref: 0.0,
                                coefficient: 0.5,
                                min_factor: 0.75,
                                apply: true,
                            });
                            d.sel = data.lane_supports.len() - 1;
                        }
                        if ui
                            .add_enabled(d.sel < data.lane_supports.len(), egui::Button::new(tr("Delete lane support")))
                            .clicked()
                        {
                            data.lane_supports.remove(d.sel);
                            d.sel = 0;
                        }
                    });
                    let lanes: Vec<(u32, String)> =
                        data.lanes.iter().map(|l| (l.id, l.name.clone())).collect();
                    if let Some(x) = data.lane_supports.get_mut(d.sel) {
                        let (dw, dk, df) = apus::moving::LaneSupport::defaults();
                        egui::Grid::new("p7_lsup").num_columns(3).show(ui, |ui| {
                            ui.label(tr("Name"));
                            ui.text_edit_singleline(&mut x.name);
                            ui.label("");
                            ui.end_row();
                            ui.label(tr("Lane"));
                            let ln = lanes.iter().find(|l| l.0 == x.lane).map(|l| l.1.clone()).unwrap_or_default();
                            egui::ComboBox::from_id_salt("p7_lsup_lane")
                                .selected_text(trs(ln))
                                .show_ui(ui, |ui| {
                                    for (id, n) in &lanes {
                                        ui.selectable_value(&mut x.lane, *id, trs(n));
                                    }
                                });
                            ui.label("");
                            ui.end_row();
                            ui.label(tr("Support node"));
                            ui.add(egui::DragValue::new(&mut x.node).range(1..=u32::MAX));
                            ui.label(theme::small(tr("must lie on the lane")));
                            ui.end_row();
                            ui.label(tr("Scope"));
                            egui::ComboBox::from_id_salt("p7_lsup_scope")
                                .selected_text(trs(x.scope.label()))
                                .show_ui(ui, |ui| {
                                    for scope in apus::moving::LaneSupportScope::ALL {
                                        ui.selectable_value(&mut x.scope, scope, trs(scope.label()));
                                    }
                                });
                            ui.label("");
                            ui.end_row();
                            ui.label(tr("Support width b (m)"));
                            ui.add(egui::DragValue::new(&mut x.width).speed(0.1).range(0.0..=100.0));
                            if theme::reset_button_hover(ui, x.width != dw, "Reset to the default (1 m)") {
                                x.width = dw;
                            }
                            ui.end_row();
                            ui.label(tr("Reference span L (m, 0 = auto)"));
                            ui.add(egui::DragValue::new(&mut x.span_ref).speed(0.5).range(0.0..=5000.0));
                            if theme::reset_button_hover(ui, x.span_ref != 0.0, "Reset to auto") {
                                x.span_ref = 0.0;
                            }
                            ui.end_row();
                            ui.label(tr("Coefficient k (partial)"));
                            ui.add(egui::DragValue::new(&mut x.coefficient).speed(0.05).range(-10.0..=10.0));
                            if theme::reset_button_hover(ui, x.coefficient != dk, "Reset to the default (0.5, partial)") {
                                x.coefficient = dk;
                            }
                            ui.end_row();
                            ui.label(tr("Minimum factor"));
                            ui.add(egui::DragValue::new(&mut x.min_factor).speed(0.01).range(0.0..=1.0));
                            if theme::reset_button_hover(ui, x.min_factor != df, "Reset to the default (0.75)") {
                                x.min_factor = df;
                            }
                            ui.end_row();
                            ui.label(tr("Apply to envelopes"));
                            ui.checkbox(&mut x.apply, tr("off = Reduction Moment report only"));
                            ui.label("");
                            ui.end_row();
                        });
                        if x.span_ref > 0.0 {
                            ui.label(theme::mono(trf!(
                                "Reduction factor f = clamp(1 − k·b/L, min, 1) = {:.4}",
                                "折减系数 f = clamp(1 − k·b/L, min, 1) = {:.4}",
                                x.factor(x.span_ref)
                            )));
                        }
                    }
                    ui.label(theme::small(tr(
                        "Partial: entry-level support-width reduction f = clamp(1 − k·b/L, min factor, 1); coefficients GUI-editable, not verified code values. Unselected surface components are skipped and counted, never zero-filled. See Reduction Moment at the Inner Pier.",
                    )));
                }
                MovingTool::ReactionByPosition => {
                    let mut new_sel = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, x) in data.reaction_positions.iter().enumerate() {
                            if ui.selectable_label(d.sel == i, trs(&x.name)).clicked() {
                                new_sel = Some(i);
                            }
                        }
                    });
                    if let Some(i) = new_sel {
                        d.sel = i;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!data.lanes.is_empty(), egui::Button::new(tr("Add reaction position")))
                            .clicked()
                        {
                            let id = MovingLoadData::next_id(data.reaction_positions.iter().map(|x| x.id));
                            data.reaction_positions.push(apus::moving::ReactionPosition {
                                id,
                                name: format!("Reaction {id}"),
                                lane: data.lanes[0].id,
                                node: model.nodes().first().map_or(1, |n| n.id.0),
                                angle_deg: 0.0,
                                use_lane_heading: true,
                            });
                            d.sel = data.reaction_positions.len() - 1;
                        }
                        if ui
                            .add_enabled(d.sel < data.reaction_positions.len(), egui::Button::new(tr("Delete reaction position")))
                            .clicked()
                        {
                            data.reaction_positions.remove(d.sel);
                            d.sel = 0;
                        }
                    });
                    let lanes: Vec<(u32, String)> =
                        data.lanes.iter().map(|l| (l.id, l.name.clone())).collect();
                    if let Some(x) = data.reaction_positions.get_mut(d.sel) {
                        egui::Grid::new("p7_rpos").num_columns(2).show(ui, |ui| {
                            ui.label(tr("Name"));
                            ui.text_edit_singleline(&mut x.name);
                            ui.end_row();
                            ui.label(tr("Lane (unit load travels)"));
                            let ln = lanes.iter().find(|l| l.0 == x.lane).map(|l| l.1.clone()).unwrap_or_default();
                            egui::ComboBox::from_id_salt("p7_rpos_lane")
                                .selected_text(trs(ln))
                                .show_ui(ui, |ui| {
                                    for (id, n) in &lanes {
                                        ui.selectable_value(&mut x.lane, *id, trs(n));
                                    }
                                });
                            ui.end_row();
                            ui.label(tr("Reaction node"));
                            ui.add(egui::DragValue::new(&mut x.node).range(1..=u32::MAX));
                            ui.end_row();
                            ui.label(tr("Local frame"));
                            ui.vertical(|ui| {
                                ui.checkbox(&mut x.use_lane_heading, tr("Follow the lane heading"));
                                if !x.use_lane_heading {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(tr("angle (deg from +X)"));
                                        ui.add(egui::DragValue::new(&mut x.angle_deg).speed(1.0).range(-360.0..=360.0));
                                        if theme::reset_button_hover(ui, x.angle_deg != 0.0, "Reset to the default (0)") {
                                            x.angle_deg = 0.0;
                                        }
                                    });
                                }
                            });
                            ui.end_row();
                        });
                    }
                    if let Some(mv) = moving_res {
                        ui.label(theme::mono(trf!(
                            "{} station row(s) computed — tables: Reaction by Position (Local / Global), CSV export there",
                            "已计算 {} 个计算点行——表格：按位置反力（局部 / 全局），在表格中导出 CSV",
                            mv.reaction_rows.len()
                        )));
                    }
                    ui.label(theme::small(tr(
                        "Partial: reaction influence ordinates per unit downward load at every lane station; local x = longitudinal, y = transverse, z = global z. Civil native layout unverified.",
                    )));
                }
                MovingTool::OptimizationLine | MovingTool::OptimizationSurface => {
                    let surface = d.tool == MovingTool::OptimizationSurface;
                    let cases: Vec<(u32, String, bool)> = model
                        .moving()
                        .cases
                        .iter()
                        .map(|c| (c.id, c.name.clone(), !c.surface_lanes.is_empty()))
                        .collect();
                    ui.horizontal_wrapped(|ui| {
                        let cn = cases
                            .iter()
                            .find(|c| c.0 == d.tr_case)
                            .map(|c| c.1.clone())
                            .unwrap_or_else(|| "(none)".into());
                        egui::ComboBox::from_label(tr("Moving load case"))
                            .selected_text(trs(cn))
                            .show_ui(ui, |ui| {
                                for (id, n, surf) in cases.iter().filter(|c| c.2 == surface) {
                                    ui.selectable_value(&mut d.tr_case, *id, trs(n));
                                }
                            });
                        ui.radio_value(&mut d.tr_max, true, "max");
                        ui.radio_value(&mut d.tr_max, false, "min");
                    });
                    if surface {
                        let channels: Vec<String> =
                            model.moving().surface_channels.iter().map(|c| c.label()).collect();
                        if d.surf_channel >= channels.len() {
                            d.surf_channel = 0;
                        }
                        let cn = channels.get(d.surf_channel).cloned().unwrap_or_else(|| "(none)".into());
                        egui::ComboBox::from_label(tr("Selected channel"))
                            .selected_text(trs(cn))
                            .show_ui(ui, |ui| {
                                for (i, n) in channels.iter().enumerate() {
                                    ui.selectable_value(&mut d.surf_channel, i, trs(n));
                                }
                            });
                    } else {
                        comp_editor(ui, "p7_opt", &mut d.comp);
                    }
                    match moving_res {
                        Some(mv) => {
                            if ui.button(tr("Scan loaded-lane counts")).clicked() {
                                let label = if surface {
                                    model
                                        .moving()
                                        .surface_channels
                                        .get(d.surf_channel)
                                        .map(|c| c.label())
                                        .unwrap_or_default()
                                } else {
                                    d.comp.label()
                                };
                                let comp = if surface { None } else { d.comp.resolve(model) };
                                match mv.optimization_scan(
                                    d.tr_case,
                                    comp,
                                    surface.then_some(d.surf_channel),
                                    &label,
                                    d.tr_max,
                                ) {
                                    Ok(rows) => {
                                        d.opt_rows = rows;
                                        d.error = None;
                                    }
                                    Err(e) => d.error = Some(e),
                                }
                            }
                            if !d.opt_rows.is_empty() {
                                egui::Grid::new("p7_opt_rows").num_columns(5).striped(true).show(ui, |ui| {
                                    ui.strong(tr("Loaded lanes"));
                                    ui.strong(tr("Critical value"));
                                    ui.strong(tr("Lane factor"));
                                    ui.strong(tr("Governing"));
                                    ui.strong(tr("Arrangement"));
                                    ui.end_row();
                                    for r in &d.opt_rows {
                                        ui.label(r.loaded_lanes.to_string());
                                        ui.label(theme::mono(format!("{:.5e}", r.value)));
                                        ui.label(format!("{:.3}", r.lane_factor));
                                        ui.label(theme::small(r.governing_vehicle.clone().unwrap_or_default()));
                                        ui.label(theme::small(r.description.clone()));
                                        ui.end_row();
                                    }
                                });
                            }
                        }
                        None => {
                            ui.label(theme::small(tr("No current moving-load result: define moving load cases and run the analysis.")));
                        }
                    }
                    ui.label(theme::small(tr(
                        "Partial, entry-level: scans the existing critical-arrangement search over the loaded-lane count (min..max of the case); no new optimization algorithm, Civil native optimization semantics unverified. Surface scans cover selected channels only — unselected components are unavailable, not zero.",
                    )));
                }
                MovingTool::ReductionMoment => {
                    match moving_res {
                        Some(mv) => {
                            if mv.reduction_rows.is_empty() {
                                ui.label(theme::small(tr(
                                    "No lane support defined — define one in Lane Supports and re-run.",
                                )));
                            }
                            egui::Grid::new("p7_reduction").num_columns(6).striped(true).show(ui, |ui| {
                                ui.strong(tr("Pier / case"));
                                ui.strong(tr("Factor"));
                                ui.strong(tr("Moment min before → after"));
                                ui.strong(tr("Moment max before → after"));
                                ui.strong(tr("Reaction Fz before → after"));
                                ui.strong(tr("Note"));
                                ui.end_row();
                                for r in &mv.reduction_rows {
                                    let fmt_pair = |a: Option<f64>, b: Option<f64>| match (a, b) {
                                        (Some(a), Some(b)) => format!("{a:.4e} → {b:.4e}"),
                                        _ => tr("unavailable (not zero)").to_string(),
                                    };
                                    ui.label(theme::small(format!("{} N{} / {}", r.support_name, r.node_id, r.case_name)));
                                    ui.label(theme::mono(format!("{:.4}", r.factor)));
                                    ui.label(theme::mono(fmt_pair(r.moment_min_before, r.moment_min_after)));
                                    ui.label(theme::mono(fmt_pair(r.moment_max_before, r.moment_max_after)));
                                    ui.label(theme::mono(fmt_pair(r.reaction_min_before, r.reaction_min_after)));
                                    ui.label(theme::small(r.note.clone()));
                                    ui.end_row();
                                }
                            });
                        }
                        None => {
                            ui.label(theme::small(tr("No current moving-load result: define lane supports + moving load cases and run the analysis.")));
                        }
                    }
                    ui.label(theme::small(tr(
                        "Partial: support-width reduction with GUI-editable coefficients (Lane Supports); table Reduction Moment at the Inner Pier has CSV export.",
                    )));
                }
                MovingTool::InfluenceLines | MovingTool::Tracer => {
                    let lanes: Vec<(u32, String)> = model.moving().lanes.iter().map(|l| (l.id, l.name.clone())).collect();
                    if d.tool == MovingTool::InfluenceLines {
                        let ln = lanes.iter().find(|l| l.0 == d.il_lane).map(|l| l.1.clone()).unwrap_or_else(|| "(none)".into());
                        egui::ComboBox::from_label(tr("Lane")).selected_text(trs(ln)).show_ui(ui, |ui| {
                            for (id, n) in &lanes {
                                ui.selectable_value(&mut d.il_lane, *id, trs(n));
                            }
                        });
                    } else {
                        let cases: Vec<(u32, String)> = model.moving().cases.iter().map(|c| (c.id, c.name.clone())).collect();
                        let cn = cases.iter().find(|c| c.0 == d.tr_case).map(|c| c.1.clone()).unwrap_or_else(|| "(none)".into());
                        egui::ComboBox::from_label(tr("Moving load case")).selected_text(trs(cn)).show_ui(ui, |ui| {
                            for (id, n) in &cases {
                                ui.selectable_value(&mut d.tr_case, *id, trs(n));
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.radio_value(&mut d.tr_max, true, tr("Max"));
                            ui.radio_value(&mut d.tr_max, false, tr("Min"));
                        });
                    }
                    let tracer_surface = d.tool == MovingTool::Tracer
                        && moving_res
                            .and_then(|mv| mv.case(d.tr_case))
                            .is_some_and(|c| c.surface);
                    comp_editor_plate(ui, "p7_comp", &mut d.comp, tracer_surface);
                    let rc = d.comp.resolve(model);
                    if rc.is_none() && !tracer_surface {
                        ui.label(theme::small(tr("The node / element does not exist.")).color(ui.visuals().warn_fg_color));
                    }
                    if tracer_surface {
                        ui.label(theme::small(tr(
                            "Surface case: only selected channels can be traced; the concurrent result is a true re-solve of the critical placement (partial: discrete placement scan).",
                        )));
                    }
                    match (moving_res, rc) {
                        (Some(mv), _) if tracer_surface => {
                            if let Some(c) = mv.case(d.tr_case) {
                                let want = SurfaceChannel {
                                    kind: match d.comp.kind {
                                        0 => ChannelKind::Reaction,
                                        1 => ChannelKind::Displacement,
                                        3 => ChannelKind::PlateCentroid,
                                        _ => ChannelKind::MemberForce,
                                    },
                                    id: d.comp.id,
                                    component: if d.comp.kind == 2 {
                                        (d.comp.dof + if d.comp.end_j { 6 } else { 0 }) as u8
                                    } else {
                                        d.comp.dof as u8
                                    },
                                };
                                match c.channels.iter().find(|ch| ch.channel == want) {
                                    Some(ch) => {
                                        ui.label(theme::mono(trf!(
                                            "Envelope {}: {:.4e}",
                                            "包络 {}：{:.4e}",
                                            if d.tr_max { "max" } else { "min" },
                                            if d.tr_max { ch.max } else { ch.min }
                                        )));
                                    }
                                    None => {
                                        ui.label(
                                            theme::small(tr("Not a selected channel — unavailable (not zero)."))
                                                .color(ui.visuals().warn_fg_color),
                                        );
                                    }
                                }
                            }
                            if ui.button(tr("Trace")).clicked() {
                                trace = Some((d.tr_case, d.comp, d.tr_max));
                            }
                            if let Some(t) = &mv.tracer {
                                if let Some(sa) = &t.surface_arrangement {
                                    ui.label(theme::small(trf!(
                                        "Last trace: value {:.4e}, {}",
                                        "上次追踪：数值 {:.4e}，{}",
                                        t.value,
                                        sa.description
                                    )));
                                }
                                if ui.button(tr("Show concurrent result")).clicked() {
                                    select = Some((ActiveResult::Tracer, t.case));
                                }
                            }
                        }
                        (Some(mv), Some(rc)) => {
                            if d.tool == MovingTool::InfluenceLines {
                                if let Some(l) = mv.lanes.iter().find(|l| l.id == d.il_lane) {
                                    let ci = rc.index(l.table.n_nodes);
                                    // PP2a: axle markers from the
                                    // moving-load animation frame.
                                    let markers: Vec<(f64, f64)> = app
                                        .capture
                                        .moving_frame()
                                        .map(|f| {
                                            f.axles
                                                .iter()
                                                .map(|a| (a.s, a.load))
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    il_plot(ui, &l.table.s(), &l.table.line(ci), &markers);
                                    if let Some(f) = app.capture.moving_frame()
                                        && let Some(li) =
                                            mv.lanes.iter().position(|x| x.id == d.il_lane)
                                        && let Some(v) = mv.frame_response(&f, li, rc)
                                    {
                                        ui.label(theme::small(trf!(
                                            "Animation frame: front s = {:.2} m, current value = {:.4e} (this lane)",
                                            "动画帧：车头 s = {:.2} m，当前量值 = {:.4e}（本车道）",
                                            f.front_s,
                                            v
                                        )));
                                    }
                                    if ui.button(tr("Show in viewport")).clicked() {
                                        show_il = Some(IlView { lane: d.il_lane, comp: d.comp });
                                    }
                                } else {
                                    ui.label(theme::small(tr("This lane is not used by any moving load case (no influence line computed).")));
                                }
                            } else {
                                if let Some(c) = mv.case(d.tr_case) {
                                    let v = if d.tr_max { &c.max } else { &c.min };
                                    let ci = rc.index(l_nodes(v));
                                    let val = flat(v, ci);
                                    ui.label(theme::mono(trf!("Envelope {}: {:.4e}", "包络 {}：{:.4e}", if d.tr_max { "max" } else { "min" }, val)));
                                }
                                if ui.button(tr("Trace")).clicked() {
                                    trace = Some((d.tr_case, d.comp, d.tr_max));
                                }
                                if let Some(t) = &mv.tracer {
                                    ui.label(theme::small(trf!(
                                        "Last trace: value {:.4e}, lanes loaded {}, lane factor {:.2}", "上次追踪：数值 {:.4e}，加载车道 {}，车道系数 {:.2}",
                                        t.value,
                                        t.arrangement.lanes.len(),
                                        t.arrangement.lane_factor
                                    )));
                                    if ui.button(tr("Show concurrent result")).clicked() {
                                        select = Some((ActiveResult::Tracer, t.case));
                                    }
                                }
                            }
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                for c in &mv.cases {
                                    if ui.small_button(trf!("{} max", "{} 最大", c.name)).clicked() {
                                        select = Some((ActiveResult::MovingMax, c.id));
                                    }
                                    if ui.small_button(trf!("{} min", "{} 最小", c.name)).clicked() {
                                        select = Some((ActiveResult::MovingMin, c.id));
                                    }
                                }
                            });
                        }
                        (None, _) => {
                            ui.label(theme::small(tr("No current moving-load result: define moving load cases and run the analysis.")));
                        }
                        _ => {}
                    }
                    ui.label(theme::small(tr("Plate decks: Traffic Surface Lanes + Influ. Surfaces (partial, selected channels only).")));
                }
            }
            if let Some(e) = &d.error {
                ui.label(theme::small(e.as_str()).color(ui.visuals().warn_fg_color));
            }
        }, Some(|ui: &mut egui::Ui| {
            let out = theme::ok_apply_cancel_footer(ui, !is_result);
            apply = out.ok || out.apply;
            close = out.ok || out.cancel;
        }));
    app.p7.show_lanes = show_lanes;
    if let Some(v) = show_il {
        app.p7.il = Some(v);
    }
    if let Some(v) = show_surf {
        app.p7.surf = Some(v);
    }
    if let Some((c, comp, mx)) = trace {
        app.run_tracer(c, comp, mx);
    }
    if let Some((k, id)) = select {
        app.project.set_active_dynamic(k, id);
    }
    if apply && d.error.is_none() {
        let data = d.data.clone();
        let ok = app.commit_prop(
            trf!("{} edited", "{} 已编辑", apus::i18n::trs(d.tool.label())),
            |m| m.edit_loads(|l| l.moving = data),
        );
        if !ok {
            close = false;
        }
    }
    if open && !close {
        app.p7.draft = Some(d);
    }
}

fn l_nodes(r: &structural_analysis::FrameAnalysisResult3D) -> usize {
    r.n_nodes
}

fn flat(r: &structural_analysis::FrameAnalysisResult3D, i: usize) -> f64 {
    let n6 = 6 * r.n_nodes;
    if i < n6 {
        r.displacements[i]
    } else if i < 2 * n6 {
        r.reactions[i - n6]
    } else {
        let k = i - 2 * n6;
        r.member_end_forces.get(k / 12).map_or(0.0, |f| f[k % 12])
    }
}

// ── Viewport overlays ──────────────────────────────────────────────────

/// Node sequence of a lane's element chain (model coordinates).
fn lane_nodes(model: &EditModel, lane: &TrafficLane) -> Vec<[f64; 3]> {
    let ends: Vec<(u32, u32)> = lane
        .members
        .iter()
        .filter_map(|&m| {
            model
                .members()
                .iter()
                .find(|x| x.id.0 == m)
                .map(|x| (x.node_i.0, x.node_j.0))
        })
        .collect();
    if ends.is_empty() {
        return Vec::new();
    }
    let mut cur = ends[0].0;
    if ends.len() > 1 && (ends[0].0 == ends[1].0 || ends[0].0 == ends[1].1) {
        cur = ends[0].1;
    }
    let mut seq = vec![cur];
    for &(a, b) in &ends {
        let next = if a == cur { b } else { a };
        seq.push(next);
        cur = next;
    }
    seq.iter()
        .filter_map(|id| {
            model
                .nodes()
                .iter()
                .find(|n| n.id.0 == *id)
                .map(|n| [n.x, n.y, n.z])
        })
        .collect()
}

fn offset(p: [f64; 3], dir: [f64; 3], e: f64) -> [f64; 3] {
    // Horizontal perpendicular `dir x up` side, matching
    // `moving::lane_point` (PP2a: was a vertical offset, a Z-up
    // migration leftover).
    let n = [dir[1], -dir[0], 0.0];
    let nn = (n[0] * n[0] + n[1] * n[1]).sqrt();
    if nn < 1e-12 {
        return p;
    }
    [p[0] + e * n[0] / nn, p[1] + e * n[1] / nn, p[2]]
}

fn model_extent(model: &EditModel) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for n in model.nodes() {
        for (d, v) in [n.x, n.y, n.z].into_iter().enumerate() {
            lo[d] = lo[d].min(v);
            hi[d] = hi[d].max(v);
        }
    }
    let d: f64 = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt();
    if d.is_finite() && d > 0.0 { d } else { 1.0 }
}

/// Lanes, the shown influence line and the tracer loads (painter).
/// Envelope diagram segment: element end points and (max, min) at i / j.
type EnvSeg = ([f64; 3], [f64; 3], [f64; 2], [f64; 2]);

pub fn draw_overlays(app: &ViewportApp, rect: egui::Rect, painter: &egui::Painter, w: f64, h: f64) {
    let Some(model) = app.project.model.as_ref() else {
        return;
    };
    let proj = |p: [f64; 3]| {
        app.camera
            .project(p, w, h)
            .map(|s| egui::pos2(rect.min.x + s.x as f32, rect.min.y + s.y as f32))
    };
    let lane_col = egui::Color32::from_rgba_unmultiplied(240, 170, 40, 200);
    let lane_fill = egui::Color32::from_rgba_unmultiplied(240, 170, 40, 40);
    let font = egui::FontId::proportional(11.0);
    if app.p7.show_lanes {
        // Lanes usually start at the same station: stagger the name labels
        // (one text row per lane) so parallel lanes don't print on top of
        // each other.
        let mut placed_labels: Vec<egui::Rect> = Vec::new();
        for lane in &model.moving().lanes {
            let pts = lane_nodes(model, lane);
            if pts.len() < 2 {
                continue;
            }
            let mut centre = Vec::new();
            for k in 0..pts.len() {
                let a = pts[k.saturating_sub(1)];
                let b = pts[(k + 1).min(pts.len() - 1)];
                let dir = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let c = offset(pts[k], dir, lane.eccentricity);
                let l = offset(pts[k], dir, lane.eccentricity + lane.width / 2.0);
                let r = offset(pts[k], dir, lane.eccentricity - lane.width / 2.0);
                centre.push((proj(c), proj(l), proj(r)));
            }
            for w2 in centre.windows(2) {
                if let ((Some(c0), Some(l0), Some(r0)), (Some(c1), Some(l1), Some(r1))) =
                    (w2[0], w2[1])
                {
                    painter.add(egui::Shape::convex_polygon(
                        vec![l0, l1, r1, r0],
                        lane_fill,
                        egui::Stroke::NONE,
                    ));
                    painter.line_segment([l0, l1], egui::Stroke::new(1.0_f32, lane_col));
                    painter.line_segment([r0, r1], egui::Stroke::new(1.0_f32, lane_col));
                    painter.add(egui::Shape::dashed_line(
                        &[c0, c1],
                        egui::Stroke::new(1.5_f32, lane_col),
                        6.0,
                        4.0,
                    ));
                }
            }
            if let (Some(c), _, _) = centre[0] {
                if apus::display::quality().label_plates {
                    crate::ui::labels::text(
                        painter,
                        c + egui::vec2(-6.0, -6.0),
                        egui::Align2::RIGHT_BOTTOM,
                        lane.name.clone(),
                        font.clone(),
                        lane_col,
                        crate::ui::labels::PRIO_LANE,
                    );
                } else {
                    let galley = painter.layout_no_wrap(lane.name.clone(), font.clone(), lane_col);
                    let size = galley.size();
                    let mut r = egui::Rect::from_min_size(
                        c + egui::vec2(-6.0 - size.x, -6.0 - size.y),
                        size,
                    );
                    while placed_labels.iter().any(|q| q.expand(1.0).intersects(r)) {
                        r = r.translate(egui::vec2(0.0, -(size.y + 2.0)));
                    }
                    placed_labels.push(r);
                    painter.galley(r.min, galley, lane_col);
                }
            }
            // Travel direction arrow at the start.
            if let ((Some(a), _, _), (Some(b), _, _)) = (centre[0], centre[1]) {
                let d = (b - a).normalized() * 14.0;
                let tip = a + d * 1.6;
                let col = egui::Stroke::new(2.0_f32, lane_col);
                painter.arrow(a, tip - a, col);
                if lane.direction == LaneDirection::Both {
                    painter.arrow(tip, a - tip, col);
                }
            }
        }
        // MVa surface lanes: plate set + strip rectangle + heading.
        for lane in &model.moving().surface_lanes {
            let mut nodes: Vec<[f64; 3]> = Vec::new();
            for pid in &lane.plates {
                if let Some(pl) = model.plates().plates.iter().find(|x| x.id == *pid) {
                    let pts: Vec<[f64; 3]> = pl
                        .nodes
                        .iter()
                        .filter_map(|nid| {
                            model
                                .node(apus::edit_model::NodeId(*nid))
                                .map(|n| [n.x, n.y, n.z])
                        })
                        .collect();
                    let screen: Vec<egui::Pos2> = pts.iter().filter_map(|q| proj(*q)).collect();
                    if screen.len() == pts.len() && screen.len() >= 3 {
                        painter.add(egui::Shape::convex_polygon(
                            screen,
                            lane_fill,
                            egui::Stroke::new(0.5_f32, lane_col.gamma_multiply(0.5)),
                        ));
                    }
                    for q in pts {
                        if !nodes.iter().any(|x| x == &q) {
                            nodes.push(q);
                        }
                    }
                }
            }
            if nodes.len() < 2 {
                continue;
            }
            let cen = [
                nodes.iter().map(|q| q[0]).sum::<f64>() / nodes.len() as f64,
                nodes.iter().map(|q| q[1]).sum::<f64>() / nodes.len() as f64,
                nodes.iter().map(|q| q[2]).sum::<f64>() / nodes.len() as f64,
            ];
            let th = lane.heading_deg.to_radians();
            let (hd, td) = ([th.cos(), th.sin()], [-th.sin(), th.cos()]);
            let (mut s0, mut s1) = (f64::INFINITY, f64::NEG_INFINITY);
            for q in &nodes {
                let sv = (q[0] - cen[0]) * hd[0] + (q[1] - cen[1]) * hd[1];
                s0 = s0.min(sv);
                s1 = s1.max(sv);
            }
            let corner = |sv: f64, tv: f64| {
                [
                    cen[0] + sv * hd[0] + tv * td[0],
                    cen[1] + sv * hd[1] + tv * td[1],
                    cen[2],
                ]
            };
            let (t0, t1) = (
                lane.offset - lane.width / 2.0,
                lane.offset + lane.width / 2.0,
            );
            let quad = [
                corner(s0, t0),
                corner(s1, t0),
                corner(s1, t1),
                corner(s0, t1),
            ];
            let screen: Vec<egui::Pos2> = quad.iter().filter_map(|q| proj(*q)).collect();
            if screen.len() == 4 {
                for k in 0..4 {
                    painter.line_segment(
                        [screen[k], screen[(k + 1) % 4]],
                        egui::Stroke::new(1.5_f32, lane_col),
                    );
                }
                let mid = corner(s0, lane.offset);
                if let Some(m) = proj(mid) {
                    crate::ui::labels::text(
                        painter,
                        m + egui::vec2(-6.0, -6.0),
                        egui::Align2::RIGHT_BOTTOM,
                        lane.name.clone(),
                        font.clone(),
                        lane_col,
                        crate::ui::labels::PRIO_LANE,
                    );
                }
            }
        }
    }
    let current = app.project.analysis_status() == AnalysisStatus::Current;
    let Some(mv) = app
        .project
        .analysis
        .as_ref()
        .filter(|_| current)
        .and_then(|a| a.moving.as_ref())
    else {
        return;
    };
    let ext = model_extent(model);
    // MVa influence surface: plate fill by mean nodal ordinate +
    // vertical colour legend (standing rule).
    if let Some(v) = app.p7.surf
        && let Some(l) = mv.surface_lanes.iter().find(|l| l.id == v.lane)
        && let Some(eta) = l.ordinates.get(v.channel)
    {
        let emax = eta.iter().fold(0.0f64, |a, x| a.max(x.abs()));
        if emax > 0.0 {
            let colour = |e: f64| {
                let t = (e / emax).clamp(-1.0, 1.0);
                let (r, g, b) = if t >= 0.0 {
                    (235.0, 235.0 - 165.0 * t, 235.0 - 165.0 * t)
                } else {
                    (235.0 + 175.0 * t, 235.0 + 95.0 * t, 255.0)
                };
                egui::Color32::from_rgba_unmultiplied(r as u8, g as u8, b as u8, 170)
            };
            for poly in &l.plate_polys {
                let vals: Vec<f64> = poly
                    .iter()
                    .filter_map(|(node, _)| l.ordinate_at_node(v.channel, *node))
                    .collect();
                if vals.is_empty() {
                    continue;
                }
                let mean = vals.iter().sum::<f64>() / vals.len() as f64;
                let screen: Vec<egui::Pos2> = poly.iter().filter_map(|(_, q)| proj(*q)).collect();
                if screen.len() == poly.len() && screen.len() >= 3 {
                    painter.add(egui::Shape::convex_polygon(
                        screen,
                        colour(mean),
                        egui::Stroke::NONE,
                    ));
                }
            }
            // Load points in the strip.
            for pt in l.points.iter().filter(|q| q.in_strip) {
                if let Some(sp) = proj(pt.point) {
                    painter.circle_filled(sp, 2.0, egui::Color32::from_rgb(30, 30, 30));
                }
            }
            // Vertical legend at the right edge.
            let (lx, ly0, ly1, lw) = (
                rect.max.x - 86.0,
                rect.min.y + 64.0,
                rect.min.y + 264.0,
                14.0,
            );
            let segs = 24;
            for k in 0..segs {
                let t = 1.0 - 2.0 * (k as f64 + 0.5) / segs as f64;
                let y0 = ly0 + (ly1 - ly0) * k as f32 / segs as f32;
                let y1 = ly0 + (ly1 - ly0) * (k + 1) as f32 / segs as f32;
                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(lx, y0), egui::pos2(lx + lw, y1)),
                    0.0,
                    colour(t * emax),
                );
            }
            painter.rect_stroke(
                egui::Rect::from_min_max(egui::pos2(lx, ly0), egui::pos2(lx + lw, ly1)),
                0.0,
                egui::Stroke::new(1.0_f32, egui::Color32::from_gray(120)),
                egui::StrokeKind::Outside,
            );
            for (y, val) in [(ly0, emax), ((ly0 + ly1) / 2.0, 0.0), (ly1, -emax)] {
                painter.text(
                    egui::pos2(lx + lw + 4.0, y),
                    egui::Align2::LEFT_CENTER,
                    format!("{val:.3e}"),
                    font.clone(),
                    egui::Color32::from_gray(200),
                );
            }
            let ch_label = l
                .channels
                .get(v.channel)
                .map(|c| c.label())
                .unwrap_or_default();
            painter.text(
                rect.min + egui::vec2(10.0, 30.0),
                egui::Align2::LEFT_TOP,
                trf!(
                    "Influence surface (partial): {} on {}",
                    "影响面（partial）：{}，位于 {}",
                    apus::i18n::trs(ch_label),
                    l.name
                ),
                egui::FontId::proportional(13.0),
                egui::Color32::from_rgb(235, 70, 70),
            );
        }
    }
    // Influence line: ordinates drawn along +Z (up) over the lane centre.
    if let Some(v) = app.p7.il
        && let (Some(l), Some(rc)) = (
            mv.lanes.iter().find(|l| l.id == v.lane),
            v.comp.resolve(model),
        )
    {
        let ci = rc.index(l.table.n_nodes);
        let eta = l.table.line(ci);
        let emax = eta.iter().fold(0.0f64, |a, x| a.max(x.abs()));
        if emax > 0.0 {
            let scale = 0.12 * ext / emax;
            let pos_c = egui::Color32::from_rgb(60, 140, 255);
            let neg_c = egui::Color32::from_rgb(235, 70, 70);
            let mut prev: Option<egui::Pos2> = None;
            for (st, e) in l.table.stations.iter().zip(&eta) {
                let Some(base) = lane_point(l, st.s) else {
                    continue;
                };
                let top = [base[0], base[1], base[2] + scale * e];
                let (Some(b), Some(t)) = (proj(base), proj(top)) else {
                    continue;
                };
                let col = if *e >= 0.0 { pos_c } else { neg_c };
                painter.line_segment([b, t], egui::Stroke::new(1.0_f32, col.gamma_multiply(0.6)));
                if let Some(p) = prev {
                    painter.line_segment([p, t], egui::Stroke::new(2.0_f32, col));
                }
                prev = Some(t);
            }
            let (kmax, kmin) = (0..eta.len()).fold((0usize, 0usize), |(a, b), k| {
                (
                    if eta[k] > eta[a] { k } else { a },
                    if eta[k] < eta[b] { k } else { b },
                )
            });
            for (k, col) in [(kmax, pos_c), (kmin, neg_c)] {
                if let Some(base) = lane_point(l, l.table.stations[k].s)
                    && let Some(t) = proj([base[0], base[1], base[2] + scale * eta[k]])
                {
                    crate::ui::labels::text(
                        painter,
                        t + egui::vec2(4.0, -4.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{:.4e}", eta[k]),
                        font.clone(),
                        col,
                        crate::ui::labels::PRIO_VALUE,
                    );
                }
            }
            painter.text(
                rect.min + egui::vec2(10.0, 30.0),
                egui::Align2::LEFT_TOP,
                trf!(
                    "Influence line: {} on {}",
                    "影响线：{}，位于 {}",
                    apus::i18n::trs(v.comp.label()),
                    l.name
                ),
                egui::FontId::proportional(13.0),
                pos_c,
            );
        }
    }
    // Moving-load envelope diagram (max / min of the vertical bending
    // moment along every lane element) for a selected MV result.
    let kind = app.project.active_result_kind();
    if matches!(kind, ActiveResult::MovingMax | ActiveResult::MovingMin)
        && let (Some(c), Some(r0)) = (
            mv.case(app.project.active_result_id().0),
            app.project.analysis_result(),
        )
    {
        let mut emax = 0.0f64;
        let mut segs: Vec<EnvSeg> = Vec::new();
        for (mi, m) in model.members().iter().enumerate() {
            let (Some(a), Some(b)) = (model.node(m.node_i), model.node(m.node_j)) else {
                continue;
            };
            // Vertical bending: Mz when local y is vertical, else My.
            let k = match r0.member_local_axes(mi) {
                Ok((_, y, _)) if y[1].abs() < 0.5 => 4,
                _ => 5,
            };
            // MVa: unselected member components are unavailable —
            // never draw the placeholder zeros as an envelope.
            if let Some(av) = &c.availability
                && !(av.member_forces[mi][k] && av.member_forces[mi][k + 6])
            {
                continue;
            }
            let (fmx, fmn) = (&c.max.member_end_forces[mi], &c.min.member_end_forces[mi]);
            // Internal moment: −M at i, +M at j.
            let hi = [-fmn[k], fmx[k + 6]];
            let lo = [-fmx[k], fmn[k + 6]];
            emax = emax
                .max(hi[0].abs())
                .max(hi[1].abs())
                .max(lo[0].abs())
                .max(lo[1].abs());
            segs.push(([a.x, a.y, a.z], [b.x, b.y, b.z], hi, lo));
        }
        if emax > 0.0 {
            let scale = 0.12 * ext / emax;
            for (pa, pb, hi, lo) in &segs {
                for (v, col) in [
                    (hi, egui::Color32::from_rgb(235, 70, 70)),
                    (lo, egui::Color32::from_rgb(60, 140, 255)),
                ] {
                    // Sagging (positive) drawn downwards, as Civil NX.
                    let ta = [pa[0], pa[1], pa[2] - scale * v[0]];
                    let tb = [pb[0], pb[1], pb[2] - scale * v[1]];
                    if let (Some(a0), Some(a1), Some(b0), Some(b1)) =
                        (proj(*pa), proj(ta), proj(*pb), proj(tb))
                    {
                        painter.line_segment([a1, b1], egui::Stroke::new(2.0_f32, col));
                        painter.line_segment(
                            [a0, a1],
                            egui::Stroke::new(1.0_f32, col.gamma_multiply(0.5)),
                        );
                        painter.line_segment(
                            [b0, b1],
                            egui::Stroke::new(1.0_f32, col.gamma_multiply(0.5)),
                        );
                    }
                }
            }
            let (mut gmax, mut gmin) = (f64::NEG_INFINITY, f64::INFINITY);
            for (_, _, hi, lo) in &segs {
                gmax = gmax.max(hi[0]).max(hi[1]);
                gmin = gmin.min(lo[0]).min(lo[1]);
            }
            painter.text(
                    rect.min + egui::vec2(10.0, 30.0),
                    egui::Align2::LEFT_TOP,
                    trf!(
                        "Moving-load envelope {} (\u{3bc} = {:.4}): M max {:.1} kN\u{b7}m (red), M min {:.1} kN\u{b7}m (blue)", "移动荷载包络 {}（μ = {:.4}）：M 最大 {:.1} kN·m（红），M 最小 {:.1} kN·m（蓝）",
                        c.name,
                        c.mu,
                        gmax / 1e3,
                        gmin / 1e3
                    ),
                    egui::FontId::proportional(13.0),
                    egui::Color32::from_rgb(235, 70, 70),
                );
        }
    }
    // Moving tracer: critical vehicle / lane-load position.
    if app.project.active_result_kind() == ActiveResult::Tracer
        && let Some(t) = &mv.tracer
    {
        let col = egui::Color32::from_rgb(220, 40, 200);
        let pmax = t
            .loads
            .iter()
            .flat_map(|(_, v)| v.iter())
            .map(|x| match x {
                TracerLoad::Point { p, .. } => p.abs(),
                TracerLoad::Uniform { q, .. } => q.abs() * 5.0,
            })
            .fold(0.0f64, f64::max)
            .max(1e-9);
        let len = 0.08 * ext;
        // MVa critical placement: nodal loads from the re-solve.
        let spmax = t
            .surface_loads
            .iter()
            .flat_map(|(_, v)| v.iter().map(|(_, p)| p.abs()))
            .fold(0.0f64, f64::max)
            .max(1e-9);
        for (_, loads) in &t.surface_loads {
            for (pt, p) in loads {
                let top = [pt[0], pt[1], pt[2] + len * (p.abs() / spmax).max(0.2)];
                if let (Some(pb), Some(pt2)) = (proj(*pt), proj(top)) {
                    painter.arrow(pt2, pb - pt2, egui::Stroke::new(2.0_f32, col));
                }
            }
        }
        for (li, loads) in &t.loads {
            let l = &mv.lanes[*li];
            for x in loads {
                match *x {
                    TracerLoad::Point { s, p } => {
                        if let Some(b) = lane_point(l, s) {
                            let top = [b[0], b[1], b[2] + len * (p.abs() / pmax).max(0.25)];
                            if let (Some(pb), Some(pt)) = (proj(b), proj(top)) {
                                painter.arrow(pt, pb - pt, egui::Stroke::new(2.5_f32, col));
                                crate::ui::labels::text(
                                    painter,
                                    pt,
                                    egui::Align2::CENTER_BOTTOM,
                                    format!("{:.0} kN", p / 1e3),
                                    font.clone(),
                                    col,
                                    crate::ui::labels::PRIO_VALUE,
                                );
                            }
                        }
                    }
                    TracerLoad::Uniform { a, b, q } => {
                        let n = (((b - a) / (ext / 60.0)).ceil() as usize).max(2);
                        let hq = len * 0.45;
                        let mut tops = Vec::new();
                        for k in 0..=n {
                            let s = a + (b - a) * k as f64 / n as f64;
                            if let Some(pb) = lane_point(l, s) {
                                let top = [pb[0], pb[1], pb[2] + hq];
                                if let (Some(p0), Some(p1)) = (proj(pb), proj(top)) {
                                    painter.arrow(
                                        p1,
                                        p0 - p1,
                                        egui::Stroke::new(1.0_f32, col.gamma_multiply(0.7)),
                                    );
                                    tops.push(p1);
                                }
                            }
                        }
                        if tops.len() > 1 {
                            painter.add(egui::Shape::line(
                                tops.clone(),
                                egui::Stroke::new(1.5_f32, col),
                            ));
                            crate::ui::labels::text(
                                painter,
                                tops[tops.len() / 2],
                                egui::Align2::CENTER_BOTTOM,
                                format!("{:.2} kN/m", q / 1e3),
                                font.clone(),
                                col,
                                crate::ui::labels::PRIO_VALUE,
                            );
                        }
                    }
                }
            }
        }
        let cname = mv.case(t.case).map(|c| c.name.clone()).unwrap_or_default();
        painter.text(
            rect.min + egui::vec2(10.0, 48.0),
            egui::Align2::LEFT_TOP,
            trf!(
                "Moving tracer: {} {} = {:.4e}  ({} lane(s), factor {:.2})",
                "移动荷载追踪器：{} {} = {:.4e}（{} 个车道，系数 {:.2}）",
                cname,
                if t.maximize { "max" } else { "min" },
                t.value,
                t.surface_arrangement
                    .as_ref()
                    .map_or(t.arrangement.lanes.len(), |a| a.lanes.len()),
                t.surface_arrangement
                    .as_ref()
                    .map_or(t.arrangement.lane_factor, |a| a.lane_factor)
            ),
            egui::FontId::proportional(13.0),
            col,
        );
    }
    // PP2a influence-line linkage: axle markers of the moving-load
    // animation frame on every loaded lane + the current value of
    // the linked component (capture dialog selection, falling back
    // to the viewport influence line).
    if let Some(frame) = app.capture.moving_frame() {
        let col = egui::Color32::from_rgb(220, 40, 200);
        let len = 0.08 * ext;
        let pmax = frame
            .axles
            .iter()
            .map(|a| a.load.abs())
            .fold(0.0f64, f64::max)
            .max(1e-9);
        for &li in &frame.lanes {
            let Some(l) = mv.lanes.get(li) else { continue };
            for a in &frame.axles {
                if let Some(b) = lane_point(l, a.s) {
                    let top = [b[0], b[1], b[2] + len * (a.load.abs() / pmax).max(0.25)];
                    if let (Some(pb), Some(pt)) = (proj(b), proj(top)) {
                        painter.arrow(pt, pb - pt, egui::Stroke::new(2.5_f32, col));
                        crate::ui::labels::text(
                            painter,
                            pt,
                            egui::Align2::CENTER_BOTTOM,
                            format!("{:.0} kN", a.load / 1e3),
                            font.clone(),
                            col,
                            crate::ui::labels::PRIO_VALUE,
                        );
                    }
                }
            }
        }
        // Current linked value on the selected lane.
        let (lane_id, comp) = match (app.capture.link_lane, app.p7.il) {
            (Some(id), _) => (Some(id), app.capture.link_comp),
            (None, Some(v)) => (Some(v.lane), v.comp),
            (None, None) => (None, app.capture.link_comp),
        };
        if let (Some(lane_id), Some(rc)) = (lane_id, comp.resolve(model))
            && let Some(li) = mv.lanes.iter().position(|l| l.id == lane_id)
            && let Some(v) = mv.frame_response(&frame, li, rc)
        {
            painter.text(
                rect.min + egui::vec2(10.0, 48.0),
                egui::Align2::LEFT_TOP,
                trf!(
                    "Influence linkage: front s = {:.2} m, {} = {:.4e} on {}",
                    "影响线联动：车头 s = {:.2} m，{} = {:.4e}（{}）",
                    frame.front_s,
                    apus::i18n::trs(comp.label()),
                    v,
                    mv.lanes[li].name
                ),
                egui::FontId::proportional(13.0),
                col,
            );
        }
    }
}

// ── Tables ─────────────────────────────────────────────────────────────

pub(crate) fn model_rows(
    model: &EditModel,
    kind: super::panes::TableKind,
) -> (Vec<String>, Vec<Vec<String>>) {
    use super::panes::TableKind as T;
    let d = model.moving();
    let s = |t: &str| t.to_string();
    match kind {
        T::TrafficLane => (
            vec![
                s("ID"),
                s("Lane"),
                s("Elements"),
                s("Eccentricity (m)"),
                s("Width (m)"),
                s("Direction"),
                s("Stations/elem"),
            ],
            d.lanes
                .iter()
                .map(|l| {
                    vec![
                        l.id.to_string(),
                        l.name.clone(),
                        ids_to_text(&l.members),
                        fmt_num(l.eccentricity),
                        fmt_num(l.width),
                        s(l.direction.label()),
                        l.subdivisions.to_string(),
                    ]
                })
                .collect(),
        ),
        T::SurfaceLane => (
            vec![
                s("ID"),
                s("Surface lane"),
                s("Plates"),
                s("Heading (deg)"),
                s("Offset (m)"),
                s("Width (m)"),
                s("Direction"),
                s("Distribution width (m)"),
                s("Selected channels"),
            ],
            d.surface_lanes
                .iter()
                .map(|l| {
                    vec![
                        l.id.to_string(),
                        l.name.clone(),
                        ids_to_text(&l.plates),
                        fmt_num(l.heading_deg),
                        fmt_num(l.offset),
                        fmt_num(l.width),
                        s(l.direction.label()),
                        fmt_num(l.distribution_width),
                        d.surface_channels
                            .iter()
                            .map(|c| c.label())
                            .collect::<Vec<_>>()
                            .join("; "),
                    ]
                })
                .collect(),
        ),
        T::Vehicle => (
            vec![
                s("ID"),
                s("Vehicle"),
                s("Type"),
                s("Definition"),
                s("Wheel track (m)"),
            ],
            d.vehicles
                .iter()
                .map(|v| {
                    let def = match &v.kind {
                        VehicleKind::JtgLane { class } => trf!(
                            "qk = {} kN/m, Pk(L0) {}",
                            "qk = {} kN/m，Pk(L0) {}",
                            if *class == JtgClass::I {
                                "10.5"
                            } else {
                                "7.875"
                            },
                            if *class == JtgClass::I {
                                "270–360 kN"
                            } else {
                                "202.5–270 kN"
                            }
                        ),
                        VehicleKind::JtgTruck => s("30/120/120/140/140 kN @ 3.0/1.4/7.0/1.4 m"),
                        VehicleKind::UserLane { q, p, p_shear } => trf!(
                            "q = {} kN/m, P = {} kN, P(shear) = {} kN",
                            "q = {} kN/m，P = {} kN，P(剪力) = {} kN",
                            fmt_num(q / 1e3),
                            fmt_num(p / 1e3),
                            fmt_num(p_shear / 1e3)
                        ),
                        VehicleKind::UserSurface { q, p } => trf!(
                            "q = {} kN/m², P = {} kN (surface lanes only, partial)",
                            "q = {} kN/m²，P = {} kN（仅面车道，partial）",
                            fmt_num(q / 1e3),
                            fmt_num(p / 1e3)
                        ),
                        VehicleKind::UserTruck { axles } => axles
                            .iter()
                            .map(|a| format!("{}@{}", fmt_num(a[1] / 1e3), fmt_num(a[0])))
                            .collect::<Vec<_>>()
                            .join(" "),
                    };
                    vec![
                        v.id.to_string(),
                        v.name.clone(),
                        v.kind.label(),
                        def,
                        fmt_num(v.wheel_track),
                    ]
                })
                .collect(),
        ),
        T::MovingCase => (
            vec![
                s("ID"),
                s("Case"),
                s("Vehicle"),
                s("Lanes"),
                s("Surface lanes"),
                s("Loaded min/max"),
                s("Scale"),
                s("L0 (m)"),
                s("Lane factors"),
            ],
            d.cases
                .iter()
                .map(|c| {
                    vec![
                        c.id.to_string(),
                        c.name.clone(),
                        c.vehicle_class
                            .and_then(|id| d.vehicle_class(id))
                            .map(|cl| format!("{} (class, partial)", cl.name))
                            .unwrap_or_else(|| {
                                d.vehicle(c.vehicle)
                                    .map(|v| v.name.clone())
                                    .unwrap_or_default()
                            }),
                        c.lanes
                            .iter()
                            .map(|l| {
                                d.lane(*l)
                                    .map(|x| x.name.clone())
                                    .unwrap_or(format!("#{l}"))
                            })
                            .collect::<Vec<_>>()
                            .join(", "),
                        c.surface_lanes
                            .iter()
                            .map(|l| {
                                d.surface_lanes
                                    .iter()
                                    .find(|x| x.id == *l)
                                    .map(|x| x.name.clone())
                                    .unwrap_or(format!("#{l}"))
                            })
                            .collect::<Vec<_>>()
                            .join(", "),
                        format!("{} / {}", c.min_lanes, c.max_lanes),
                        fmt_num(c.scale),
                        if c.span > 0.0 {
                            fmt_num(c.span)
                        } else {
                            s("auto")
                        },
                        s(if c.lane_factors { "JTG" } else { "1.0" }),
                    ]
                })
                .collect(),
        ),
        T::VehicleClass => (
            vec![
                s("ID"),
                s("Vehicle class"),
                s("Combination"),
                s("Vehicles × factor"),
                s("Note"),
            ],
            d.vehicle_classes
                .iter()
                .map(|c| {
                    vec![
                        c.id.to_string(),
                        c.name.clone(),
                        s(c.mode.label()),
                        c.entries
                            .iter()
                            .map(|e| {
                                format!(
                                    "{} ×{}",
                                    d.vehicle(e.vehicle)
                                        .map(|v| v.name.clone())
                                        .unwrap_or_else(|| format!("#{}", e.vehicle)),
                                    fmt_num(e.factor)
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(", "),
                        s("partial (Civil native semantics unverified)"),
                    ]
                })
                .collect(),
        ),
        T::LaneSupport => (
            vec![
                s("ID"),
                s("Lane support"),
                s("Lane"),
                s("Node"),
                s("Scope"),
                s("Width b (m)"),
                s("Span L (m, 0 = auto)"),
                s("Coefficient k (partial)"),
                s("Min factor"),
                s("Apply"),
            ],
            d.lane_supports
                .iter()
                .map(|x| {
                    vec![
                        x.id.to_string(),
                        x.name.clone(),
                        d.lane(x.lane)
                            .map(|l| l.name.clone())
                            .unwrap_or_else(|| format!("#{}", x.lane)),
                        x.node.to_string(),
                        s(x.scope.label()),
                        fmt_num(x.width),
                        fmt_num(x.span_ref),
                        fmt_num(x.coefficient),
                        fmt_num(x.min_factor),
                        s(if x.apply { "yes" } else { "report only" }),
                    ]
                })
                .collect(),
        ),
        _ => (Vec::new(), Vec::new()),
    }
}

pub(crate) fn result_rows(
    app: &ViewportApp,
    kind: super::panes::TableKind,
) -> (Vec<String>, Vec<Vec<String>>) {
    use super::panes::TableKind as T;
    let s = |t: &str| t.to_string();
    let (Some(model), Some(an)) = (app.project.model.as_ref(), app.project.analysis.as_ref())
    else {
        return (
            vec![s("(no analysis result — run the analysis)")],
            Vec::new(),
        );
    };
    let Some(mv) = &an.moving else {
        return (
            vec![s(
                "(no moving-load result — Load \u{2192} Moving Load Cases)",
            )],
            Vec::new(),
        );
    };
    match kind {
        T::InfluenceLine => {
            let Some(v) = app.p7.il else {
                return (
                    vec![s(
                        "(no influence line selected — Results \u{2192} Influ. Lines)",
                    )],
                    Vec::new(),
                );
            };
            let (Some(l), Some(rc)) = (
                mv.lanes.iter().find(|l| l.id == v.lane),
                v.comp.resolve(model),
            ) else {
                return (vec![s("(lane / component not available)")], Vec::new());
            };
            let ci = rc.index(l.table.n_nodes);
            let h = vec![
                s("Station"),
                s("Lane"),
                s("Element"),
                s("x/L"),
                s("s (m)"),
                trf!(
                    "{} (per unit load)",
                    "{}（单位荷载）",
                    apus::i18n::trs(v.comp.label())
                ),
            ];
            let rows = l
                .table
                .stations
                .iter()
                .enumerate()
                .map(|(k, st)| {
                    vec![
                        (k + 1).to_string(),
                        l.name.clone(),
                        model
                            .members()
                            .get(st.member)
                            .map_or(String::new(), |m| m.id.0.to_string()),
                        format!("{:.3}", st.xi),
                        format!("{:.3}", st.s),
                        format!("{:.5e}", l.table.values[k][ci]),
                    ]
                })
                .collect();
            (h, rows)
        }
        T::InfluenceSurface => {
            let h = vec![
                s("Surface lane"),
                s("Channel"),
                s("Node"),
                s("s (m)"),
                s("t (m)"),
                s("In strip"),
                s("Tributary area (m²)"),
                s("Ordinate (per unit downward load)"),
            ];
            let mut rows = Vec::new();
            for l in &mv.surface_lanes {
                for (ci, ch) in l.channels.iter().enumerate() {
                    for (pi, pt) in l.points.iter().enumerate() {
                        rows.push(vec![
                            l.name.clone(),
                            ch.label(),
                            pt.node_id.to_string(),
                            format!("{:.3}", pt.s),
                            format!("{:.3}", pt.t),
                            s(if pt.in_strip { "yes" } else { "no" }),
                            format!("{:.3}", pt.trib_area),
                            format!("{:.5e}", l.ordinates[ci][pi]),
                        ]);
                    }
                }
            }
            if rows.is_empty() {
                rows.push(vec![
                    s("(no influence surface — define surface lanes + channels, run the analysis)"),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ]);
            }
            (h, rows)
        }
        T::SurfaceEnvelope => {
            let h = vec![
                s("Case"),
                s("Channel"),
                s("Min"),
                s("Max"),
                s("Available / total components"),
                s("Note"),
            ];
            let mut rows = Vec::new();
            for w in &mv.warnings {
                rows.push(vec![
                    s("Warning"),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    w.clone(),
                ]);
            }
            for c in &mv.cases {
                if !c.surface {
                    continue;
                }
                let counts = c
                    .availability
                    .as_ref()
                    .map(|a| format!("{} / {}", a.available_count(), a.total_count()))
                    .unwrap_or_default();
                for ch in &c.channels {
                    rows.push(vec![
                        c.name.clone(),
                        ch.channel.label(),
                        format!("{:.5e}", ch.min),
                        format!("{:.5e}", ch.max),
                        counts.clone(),
                        s("selected channel only; unselected components unavailable (not zero)"),
                    ]);
                }
                for w in &c.warnings {
                    rows.push(vec![
                        c.name.clone(),
                        s("Warning"),
                        String::new(),
                        String::new(),
                        counts.clone(),
                        w.clone(),
                    ]);
                }
            }
            if rows.is_empty() {
                rows.push(vec![
                    s("(no surface case — Load → Moving Load Cases)"),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ]);
            }
            (h, rows)
        }
        T::MovingTracer => {
            let Some(t) = &mv.tracer else {
                return (
                    vec![s("(no tracer — Results \u{2192} Moving Tracer)")],
                    Vec::new(),
                );
            };
            let h = vec![
                s("Lane"),
                s("Load"),
                s("Position s (m)"),
                s("Value"),
                s("Note"),
            ];
            let mut rows = Vec::new();
            for (li, loads) in &t.surface_loads {
                let ln = mv
                    .surface_lanes
                    .get(*li)
                    .map(|l| l.name.clone())
                    .unwrap_or_default();
                for (pt, p) in loads {
                    rows.push(vec![
                        ln.clone(),
                        s("Nodal load"),
                        format!("{:.3}, {:.3}, {:.3}", pt[0], pt[1], pt[2]),
                        format!("{:.3} kN", p / 1e3),
                        s("critical placement re-solve (partial)"),
                    ]);
                }
            }
            for (li, loads) in &t.loads {
                let ln = mv.lanes[*li].name.clone();
                for x in loads {
                    rows.push(match *x {
                        TracerLoad::Point { s: p, p: f } => vec![
                            ln.clone(),
                            s("Concentrated"),
                            format!("{p:.3}"),
                            format!("{:.3} kN", f / 1e3),
                            String::new(),
                        ],
                        TracerLoad::Uniform { a, b, q } => vec![
                            ln.clone(),
                            s("Uniform"),
                            format!("{a:.3} – {b:.3}"),
                            format!("{:.3} kN/m", q / 1e3),
                            String::new(),
                        ],
                    });
                }
            }
            rows.push(vec![
                s("Result"),
                s(if t.maximize { "max" } else { "min" }),
                String::new(),
                format!("{:.5e}", t.value),
                t.surface_arrangement
                    .as_ref()
                    .map(|a| a.description.clone())
                    .unwrap_or_else(|| {
                        trf!(
                            "lane factor {:.2} (incl. scale × (1+\u{3bc}) × long.)",
                            "车道系数 {:.2}（含 比例 × (1+μ) × 纵向折减）",
                            t.arrangement.lane_factor
                        )
                    }),
            ]);
            (h, rows)
        }
        T::ReactionPositionLocal | T::ReactionPositionGlobal => {
            let local = kind == T::ReactionPositionLocal;
            let h = vec![
                s("Definition"),
                s("Lane"),
                s("Reaction node"),
                s("s (m)"),
                s("x (m)"),
                s("y (m)"),
                s(if local { "Fx local" } else { "Fx global" }),
                s(if local { "Fy local" } else { "Fy global" }),
                s("Fz"),
                s(if local { "Mx local" } else { "Mx global" }),
                s(if local { "My local" } else { "My global" }),
                s("Mz"),
                s("Local angle (deg)"),
                s("Note"),
            ];
            let mut rows: Vec<Vec<String>> = mv
                .reaction_rows
                .iter()
                .map(|r| {
                    let v = if local { r.local } else { r.global };
                    vec![
                        r.def_name.clone(),
                        r.lane_name.clone(),
                        r.node_id.to_string(),
                        format!("{:.3}", r.s),
                        format!("{:.3}", r.point[0]),
                        format!("{:.3}", r.point[1]),
                        format!("{:.5e}", v[0]),
                        format!("{:.5e}", v[1]),
                        format!("{:.5e}", v[2]),
                        format!("{:.5e}", v[3]),
                        format!("{:.5e}", v[4]),
                        format!("{:.5e}", v[5]),
                        format!("{:.2}", r.angle_deg),
                        s("per unit downward load (partial)"),
                    ]
                })
                .collect();
            if rows.is_empty() {
                rows.push(vec![
                    s("(no reaction-by-position definition — Load → Reaction by Position Data)"),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ]);
            }
            (h, rows)
        }
        T::ReductionMoment => {
            let h = vec![
                s("Lane support"),
                s("Node"),
                s("Case"),
                s("Scope"),
                s("Width b (m)"),
                s("Span L (m)"),
                s("Coefficient k (partial)"),
                s("Factor"),
                s("Applied"),
                s("Moment min before"),
                s("Moment min after"),
                s("Moment max before"),
                s("Moment max after"),
                s("Reaction Fz min before"),
                s("Reaction Fz min after"),
                s("Reaction Fz max before"),
                s("Reaction Fz max after"),
                s("Note"),
            ];
            let fmt_opt = |v: Option<f64>| match v {
                Some(v) => format!("{v:.5e}"),
                None => s("unavailable (not zero)"),
            };
            let mut rows: Vec<Vec<String>> = mv
                .reduction_rows
                .iter()
                .map(|r| {
                    vec![
                        r.support_name.clone(),
                        r.node_id.to_string(),
                        r.case_name.clone(),
                        s(r.scope.label()),
                        fmt_num(r.width),
                        format!("{:.3}", r.span_ref),
                        fmt_num(r.coefficient),
                        format!("{:.4}", r.factor),
                        s(if r.applied { "yes" } else { "report only" }),
                        fmt_opt(r.moment_min_before),
                        fmt_opt(r.moment_min_after),
                        fmt_opt(r.moment_max_before),
                        fmt_opt(r.moment_max_after),
                        fmt_opt(r.reaction_min_before),
                        fmt_opt(r.reaction_min_after),
                        fmt_opt(r.reaction_max_before),
                        fmt_opt(r.reaction_max_after),
                        r.note.clone(),
                    ]
                })
                .collect();
            if rows.is_empty() {
                rows.push(vec![
                    s("(no lane support — Load → Lane Supports)"),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ]);
            }
            (h, rows)
        }
        _ => (Vec::new(), Vec::new()),
    }
}

// ── Debug-only screenshot scenarios ─────────────────────────────────────

/// `NX_P7_DEMO=<scenario>` (debug builds only): `lanes`, `vehicles`,
/// `influence`, `envelope`, `tracer`, `surface`, `surface_lanes`.
#[cfg(debug_assertions)]
pub(crate) fn apply_demo(app: &mut ViewportApp) {
    use crate::ui::nx::panes::TableKind;
    use crate::ui::status::BottomTab;
    let Ok(scenario) = std::env::var("NX_P7_DEMO") else {
        return;
    };
    if scenario.starts_with("surface") {
        app.project
            .load_model("MV demo deck".into(), apus::moving::mv_demo_deck());
    } else {
        app.project
            .load_model("P7 demo bridge".into(), apus::moving::p7_demo_bridge());
    }
    app.history.clear();
    app.rebuild_scene();
    app.bottom_dock_collapsed = false;
    app.bottom_tab = BottomTab::Table;
    app.display.show_node_labels = false;
    app.left_panel_collapsed = true;
    app.inspector_collapsed = true;
    app.p7.pin_right = true;
    let mid = app
        .project
        .model
        .as_ref()
        .and_then(|m| m.members().get(9).map(|x| x.id.0))
        .unwrap_or(1);
    let comp = CompSel {
        kind: 2,
        id: mid,
        dof: 5,
        end_j: false,
    };
    // Pick the vertical-bending component (local My or Mz).
    let comp = {
        let m = app.project.model.as_ref().unwrap();
        let mi = m.member_index(MemberId(mid)).unwrap_or(0);
        let axes = m
            .to_frame_model_for_case(apus::edit_model::LoadCaseId(0))
            .ok()
            .and_then(|fm| {
                let mm = fm.member(mi)?;
                let n = fm.node(mm.node_i())?.coords();
                let nj = fm.node(mm.node_j())?.coords();
                mm.local_axes(n, nj).ok()
            });
        match axes {
            Some((_, y, _)) if y[1].abs() < 0.5 => CompSel { dof: 4, ..comp },
            _ => comp,
        }
    };
    if scenario.starts_with("mvb") {
        // MVb demo: vehicle class + lane support + reaction
        // position on the P7 bridge, class case assigned.
        if let Some(m) = app.project.model.as_mut() {
            let _ = m.edit_loads(|l| {
                let mv = &mut l.moving;
                mv.vehicle_classes.push(apus::moving::VehicleClass {
                    id: 1,
                    name: "Class A".into(),
                    mode: Default::default(),
                    entries: vec![
                        apus::moving::VehicleClassEntry {
                            vehicle: 1,
                            factor: 1.0,
                        },
                        apus::moving::VehicleClassEntry {
                            vehicle: 2,
                            factor: 1.0,
                        },
                    ],
                });
                if let Some(c) = mv.cases.first_mut() {
                    c.vehicle_class = Some(1);
                }
                mv.lane_supports.push(apus::moving::LaneSupport {
                    id: 1,
                    name: "Pier 1".into(),
                    lane: 1,
                    node: 7,
                    scope: Default::default(),
                    width: 2.0,
                    span_ref: 40.0,
                    coefficient: 0.5,
                    min_factor: 0.75,
                    apply: true,
                });
                mv.reaction_positions.push(apus::moving::ReactionPosition {
                    id: 1,
                    name: "Pier 1 reaction".into(),
                    lane: 1,
                    node: 7,
                    angle_deg: 0.0,
                    use_lane_heading: true,
                });
            });
        }
        app.rebuild_scene();
        app.run_solve();
        app.module = crate::ui::module::WorkModule::Load;
        if let Some(t) =
            crate::ui::nx::registry::tab_for_module(crate::ui::module::WorkModule::Load)
        {
            app.nx_tab = t;
        }
        app.camera.zoom(0.55);
        match scenario.as_str() {
            "mvb_supports" => {
                app.table_kind = TableKind::ReductionMoment;
                app.open_moving_tool(MovingTool::LaneSupports);
            }
            "mvb_optimization" => {
                app.table_kind = TableKind::ReactionPositionGlobal;
                app.open_moving_tool(MovingTool::OptimizationLine);
                if let Some(d) = app.p7.draft.as_mut() {
                    d.comp = CompSel {
                        kind: 0,
                        id: 7,
                        dof: 2,
                        end_j: false,
                    };
                    d.tr_max = true;
                }
            }
            _ => {
                app.table_kind = TableKind::VehicleClass;
                app.open_moving_tool(MovingTool::VehicleClasses);
            }
        }
        return;
    }
    if scenario == "surface_lanes" {
        app.module = crate::ui::module::WorkModule::Load;
        if let Some(t) =
            crate::ui::nx::registry::tab_for_module(crate::ui::module::WorkModule::Load)
        {
            app.nx_tab = t;
        }
        app.table_kind = TableKind::SurfaceLane;
        app.camera.set_view(apus::camera::StandardView::Iso);
        app.camera.zoom(0.55);
        app.open_moving_tool(MovingTool::SurfaceLanes);
        return;
    }
    if scenario == "lanes" || scenario == "vehicles" {
        app.module = crate::ui::module::WorkModule::Load;
        if let Some(t) =
            crate::ui::nx::registry::tab_for_module(crate::ui::module::WorkModule::Load)
        {
            app.nx_tab = t;
        }
        app.table_kind = if scenario == "lanes" {
            TableKind::TrafficLane
        } else {
            TableKind::Vehicle
        };
        app.camera.zoom(0.55);
        app.open_moving_tool(if scenario == "lanes" {
            MovingTool::Lanes
        } else {
            MovingTool::Vehicles
        });
        if scenario == "vehicles"
            && let Some(d) = app.p7.draft.as_mut()
        {
            d.sel = 1;
        }
        return;
    }
    app.run_solve();
    app.module = crate::ui::module::WorkModule::Results;
    if let Some(t) = crate::ui::nx::registry::tab_for_module(crate::ui::module::WorkModule::Results)
    {
        app.nx_tab = t;
    }
    app.camera.set_view(apus::camera::StandardView::Front);
    app.camera.zoom(0.45);
    match scenario.as_str() {
        "influence" => {
            app.p7.il = Some(IlView { lane: 1, comp });
            app.table_kind = TableKind::InfluenceLine;
            app.open_moving_tool(MovingTool::InfluenceLines);
            if let Some(d) = app.p7.draft.as_mut() {
                d.comp = comp;
            }
            app.display.mode = apus::display::ResultViewMode::Deformed;
            app.display.deformation_scale = 0.0;
        }
        "envelope" => {
            app.project.set_active_dynamic(ActiveResult::MovingMax, 1);
            app.table_kind = TableKind::ResultBeamForce;
            app.display.mode = apus::display::ResultViewMode::Model;
        }
        "tracer" => {
            app.camera.set_view(apus::camera::StandardView::Iso);
            app.run_tracer(2, comp, false);
            app.table_kind = TableKind::MovingTracer;
            app.open_moving_tool(MovingTool::Tracer);
            if let Some(d) = app.p7.draft.as_mut() {
                d.comp = comp;
                d.tr_case = 2;
                d.tr_max = false;
            }
            app.display.mode = apus::display::ResultViewMode::Model;
        }
        "surface" => {
            app.dock = crate::ui::dock::DockUi::default();
            app.bottom_dock_collapsed = true;
            app.bottom_tab = BottomTab::Problems;
            app.camera.set_view(apus::camera::StandardView::Iso);
            app.camera.zoom(0.55);
            app.p7.surf = Some(SurfView {
                lane: 1,
                channel: 0,
            });
            app.table_kind = TableKind::SurfaceEnvelope;
            app.open_moving_tool(MovingTool::InfluenceSurfaces);
            app.display.mode = apus::display::ResultViewMode::Model;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_and_axle_parsing() {
        assert_eq!(
            parse_ids("1to4, 7 9-10").unwrap(),
            vec![1, 2, 3, 4, 7, 9, 10]
        );
        assert_eq!(parse_ids("5to3").unwrap(), vec![5, 4, 3]);
        assert!(parse_ids("1 x").is_err());
        assert_eq!(ids_to_text(&[1, 2, 3, 4, 7, 9, 10]), "1to4 7 9 10");
        assert_eq!(
            parse_axles("0, 30\n3, 120").unwrap(),
            vec![[0.0, 30.0e3], [3.0, 120.0e3]]
        );
        for t in MovingTool::ALL {
            assert!(!t.label().is_empty());
        }
    }
}
