//! MVb moving-load data classes: Vehicle Classes, Lane Supports
//! (three scopes), Reaction by Position definitions and the
//! entry-level Moving Load Optimization scan rows.
//!
//! Civil NX native fields / semantics for these entries are
//! unverified (no sample, no help page), so everything here is
//! **partial** by construction: coefficients are GUI-editable with
//! code defaults + Reset, and no value is presented as a verified
//! code value.  The lane-support reduction factor
//!
//! `f = clamp(1 − coefficient · width / span_ref, min_factor, 1)`
//!
//! is an entry-level support-width reduction model (hand-checkable,
//! see the tests), not a verified clause formula — it stays
//! partial until standard pages verify it (MV scope decision 8).

use serde::{Deserialize, Serialize};

fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}
fn default_coefficient() -> f64 {
    0.5
}
fn default_min_factor() -> f64 {
    0.75
}
fn default_width() -> f64 {
    1.0
}

/// How a vehicle class combines its member vehicles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VehicleClassMode {
    /// Component-wise envelope over the member vehicles (each
    /// scaled by its entry factor): max = max of maxes,
    /// min = min of mins.  The governing vehicle is reported.
    #[default]
    Envelope,
    /// Proportional combination: max = Σ factor·max_i,
    /// min = Σ factor·min_i (vehicles act together in the given
    /// proportions; entry factors are the proportions).
    WeightedSum,
}

impl VehicleClassMode {
    pub const ALL: [VehicleClassMode; 2] =
        [VehicleClassMode::Envelope, VehicleClassMode::WeightedSum];
    pub const fn label(self) -> &'static str {
        match self {
            VehicleClassMode::Envelope => "Envelope (governing vehicle)",
            VehicleClassMode::WeightedSum => "Weighted sum (proportions)",
        }
    }
}

/// One member vehicle of a vehicle class.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VehicleClassEntry {
    /// Vehicle id (into `MovingLoadData::vehicles`).
    pub vehicle: u32,
    /// Entry factor (≥ 0, GUI-editable, default 1).
    #[serde(default = "one")]
    pub factor: f64,
}

/// Vehicle class (Civil NX *Vehicle Classes*, MVb, partial): a
/// named set of vehicles combined into a moving load case either
/// as an envelope or in fixed proportions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleClass {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub mode: VehicleClassMode,
    #[serde(default)]
    pub entries: Vec<VehicleClassEntry>,
}

/// Which envelope components a lane support reduces (the three
/// Civil NX *Lane Supports* entries, MVb, partial).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LaneSupportScope {
    /// All member end forces / moments at the support node ends of
    /// the lane members meeting there.
    AllForces,
    /// Only the negative (hogging) moment envelope at the interior
    /// pier: the min bound of the bending-moment components, when
    /// negative.
    #[default]
    NegativeMoment,
    /// Only the support reaction envelope at the node.
    Reaction,
}

impl LaneSupportScope {
    pub const ALL: [LaneSupportScope; 3] = [
        LaneSupportScope::AllForces,
        LaneSupportScope::NegativeMoment,
        LaneSupportScope::Reaction,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            LaneSupportScope::AllForces => "All forces / moments",
            LaneSupportScope::NegativeMoment => "Negative moments at interior piers",
            LaneSupportScope::Reaction => "Reactions at interior piers",
        }
    }
}

/// Lane support (MVb, partial): an interior-pier support location
/// on a traffic line lane whose envelope components are reduced
/// for the support width.  Coefficients are GUI-editable; the
/// reduction model is entry-level and labelled partial until
/// standard pages verify it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaneSupport {
    pub id: u32,
    pub name: String,
    /// Traffic line lane id the support sits on.
    pub lane: u32,
    /// Support node id (must lie on the lane chain).
    pub node: u32,
    #[serde(default)]
    pub scope: LaneSupportScope,
    /// Support width b (m), GUI-editable.
    #[serde(default = "default_width")]
    pub width: f64,
    /// Reference span L (m); `0` = automatic (mean length of the
    /// lane members meeting at the node).
    #[serde(default)]
    pub span_ref: f64,
    /// Reduction coefficient k in `1 − k·b/L` (partial default).
    #[serde(default = "default_coefficient")]
    pub coefficient: f64,
    /// Lower clamp of the reduction factor.
    #[serde(default = "default_min_factor")]
    pub min_factor: f64,
    /// Apply the factor to the case envelopes (off = report only,
    /// Reduction Moment table still shows the reduced values).
    #[serde(default = "yes")]
    pub apply: bool,
}

impl LaneSupport {
    /// Reduction factor for reference span `span` (m).  Hand
    /// benchmark: b = 2 m, L = 40 m, k = 0.5 → 1 − 0.025 = 0.975;
    /// a very wide support clamps at `min_factor`, never below,
    /// and never above 1 (no amplification).
    pub fn factor(&self, span: f64) -> f64 {
        if !(span.is_finite() && span > 0.0) {
            return 1.0;
        }
        (1.0 - self.coefficient * self.width / span).clamp(self.min_factor.min(1.0), 1.0)
    }
    /// Defaults for Reset in the dialog.
    pub fn defaults() -> (f64, f64, f64) {
        (default_width(), default_coefficient(), default_min_factor())
    }
}

/// Reaction-by-position definition (MVb, partial): the reaction
/// influence ordinates at `node` as the unit load travels `lane`,
/// tabulated per station in global and in local (lane-heading or
/// user angle) components.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReactionPosition {
    pub id: u32,
    pub name: String,
    /// Traffic line lane id the unit load travels.
    pub lane: u32,
    /// Reaction node id.
    pub node: u32,
    /// Local-frame plan angle (degrees from +X); used when
    /// `use_lane_heading` is off.  Local x = longitudinal,
    /// local y = transverse, local z = global z.
    #[serde(default)]
    pub angle_deg: f64,
    /// Local frame follows the lane heading (first → last station).
    #[serde(default = "yes")]
    pub use_lane_heading: bool,
}

/// One station row of a reaction-by-position table.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReactionPositionRow {
    pub def_id: u32,
    pub def_name: String,
    pub lane_id: u32,
    pub lane_name: String,
    pub node_id: u32,
    /// Station distance along the lane (m).
    pub s: f64,
    pub point: [f64; 3],
    /// Reaction ordinates per unit downward load, global
    /// Fx Fy Fz Mx My Mz.
    pub global: [f64; 6],
    /// Same ordinates in the local frame (plan rotation).
    pub local: [f64; 6],
    /// Local-frame angle actually used (degrees).
    pub angle_deg: f64,
}

/// Rotate global force/moment components into a plan local frame
/// whose x axis is `angle_deg` from global +X (z unchanged).
/// Hand benchmark: angle 90°, global (1, 0, 0) → local (0, −1, 0)
/// (the vector points along −local-y when local x is global +Y).
pub fn to_local(global: [f64; 6], angle_deg: f64) -> [f64; 6] {
    let a = angle_deg.to_radians();
    let (c, s) = (a.cos(), a.sin());
    let rot = |x: f64, y: f64| (c * x + s * y, -s * x + c * y);
    let (fx, fy) = rot(global[0], global[1]);
    let (mx, my) = rot(global[3], global[4]);
    [fx, fy, global[2], mx, my, global[5]]
}

/// One Reduction Moment row: an interior-pier lane support, one
/// moving case, the bending-moment envelope at the support member
/// ends before / after the support-width reduction.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReductionMomentRow {
    pub support_id: u32,
    pub support_name: String,
    pub case_id: u32,
    pub case_name: String,
    pub lane_id: u32,
    pub node_id: u32,
    pub scope: LaneSupportScope,
    pub width: f64,
    /// Reference span actually used (m).
    pub span_ref: f64,
    pub coefficient: f64,
    pub factor: f64,
    /// Whether the factor was applied to the case envelope
    /// (`false` = report only, or the component was unavailable).
    pub applied: bool,
    /// Governing (most negative) support-end moment min / max
    /// before reduction (N·m); `None` when unavailable (surface
    /// case without the selected channel — never zero-filled).
    pub moment_min_before: Option<f64>,
    pub moment_max_before: Option<f64>,
    pub moment_min_after: Option<f64>,
    pub moment_max_after: Option<f64>,
    /// Support reaction Fz envelope before / after (N).
    pub reaction_min_before: Option<f64>,
    pub reaction_max_before: Option<f64>,
    pub reaction_min_after: Option<f64>,
    pub reaction_max_after: Option<f64>,
    pub note: String,
}

/// One row of the entry-level Moving Load Optimization scan
/// (MVb, partial): the critical-placement value of one response
/// component for a fixed number of loaded lanes.  This is an
/// entry surface over the existing critical-arrangement search —
/// no new optimization algorithm is invented, and the Civil NX
/// native semantics stay unverified.
#[derive(Debug, Clone, PartialEq)]
pub struct OptimizationRow {
    pub case_id: u32,
    pub case_name: String,
    /// Surface-lane case (selected channels only).
    pub surface: bool,
    pub component: String,
    pub maximize: bool,
    pub loaded_lanes: usize,
    pub value: f64,
    pub lane_factor: f64,
    /// Governing vehicle of a vehicle-class case, when known.
    pub governing_vehicle: Option<String>,
    pub description: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn support(width: f64, coefficient: f64, min_factor: f64) -> LaneSupport {
        LaneSupport {
            id: 1,
            name: "Pier".into(),
            lane: 1,
            node: 2,
            scope: LaneSupportScope::NegativeMoment,
            width,
            span_ref: 0.0,
            coefficient,
            min_factor,
            apply: true,
        }
    }

    #[test]
    fn lane_support_factor_hand_benchmark() {
        // b = 2 m, L = 40 m, k = 0.5: 1 − 0.5·2/40 = 0.975.
        assert!((support(2.0, 0.5, 0.75).factor(40.0) - 0.975).abs() < 1e-12);
        // Defaults: b = 1, k = 0.5, L = 30 → 1 − 1/60.
        let d = LaneSupport::defaults();
        assert!((support(d.0, d.1, d.2).factor(30.0) - (1.0 - 1.0 / 60.0)).abs() < 1e-12);
        // Very wide support clamps at min_factor, never below.
        assert_eq!(support(20.0, 0.5, 0.75).factor(10.0), 0.75);
        // Zero width / zero coefficient: no reduction.
        assert_eq!(support(0.0, 0.5, 0.75).factor(40.0), 1.0);
        assert_eq!(support(2.0, 0.0, 0.75).factor(40.0), 1.0);
        // Degenerate span: no reduction (never NaN / amplification).
        assert_eq!(support(2.0, 0.5, 0.75).factor(0.0), 1.0);
        assert_eq!(support(2.0, 0.5, 0.75).factor(f64::NAN), 1.0);
        // Negative coefficient would amplify: clamped at 1.
        assert_eq!(support(2.0, -1.0, 0.75).factor(40.0), 1.0);
    }

    #[test]
    fn reaction_local_frame_hand_benchmark() {
        // Angle 0: identity.
        assert_eq!(
            to_local([1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 0.0),
            [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        );
        // Angle 90°: global +X is −local-y; global +Y is +local-x.
        let l = to_local([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], 90.0);
        assert!(l[0].abs() < 1e-12 && (l[1] + 1.0).abs() < 1e-12, "{l:?}");
        assert!((l[3] - 1.0).abs() < 1e-12 && l[4].abs() < 1e-12, "{l:?}");
        // Magnitude preserved for any angle.
        let g = [3.0, 4.0, -2.0, 1.0, -1.0, 5.0];
        let l = to_local(g, 37.0);
        let mag = |v: &[f64; 6]| v.iter().map(|x| x * x).sum::<f64>();
        assert!((mag(&g) - mag(&l)).abs() < 1e-9);
        assert_eq!((l[2], l[5]), (g[2], g[5]));
    }

    #[test]
    fn mvb_serde_defaults_and_roundtrip() {
        // Minimal records get the GUI defaults.
        let c: VehicleClass =
            serde_json::from_str(r#"{"id":1,"name":"C","entries":[{"vehicle":2}]}"#).unwrap();
        assert_eq!(c.mode, VehicleClassMode::Envelope);
        assert_eq!(c.entries[0].factor, 1.0);
        let s: LaneSupport =
            serde_json::from_str(r#"{"id":1,"name":"P","lane":1,"node":2}"#).unwrap();
        assert_eq!(
            (s.width, s.coefficient, s.min_factor, s.apply, s.scope),
            (1.0, 0.5, 0.75, true, LaneSupportScope::NegativeMoment)
        );
        let r: ReactionPosition =
            serde_json::from_str(r#"{"id":1,"name":"R","lane":1,"node":2}"#).unwrap();
        assert!(r.use_lane_heading && r.angle_deg == 0.0);
        let js = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<VehicleClass>(&js).unwrap(), c);
    }
}
