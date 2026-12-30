//! Civil NX roadmap phase P4: the **Boundary** tab data — point / general
//! springs, elastic and rigid links, beam end offsets and node local axes.
//!
//! Supports with prescribed values (support settlement) and beam end
//! releases already live on [`crate::edit_model::SupportSpec`] /
//! [`crate::edit_model::EditMember`].  Everything here is plain data stored
//! in [`crate::edit_model::EditModel`], persisted additively in the project
//! file and handed to the `structural-analysis` solver by
//! `EditModel::to_frame_model_for_case`.
//!
//! Units are SI: N/m, N·m/rad, m.

use nx_i18n::trf;
use serde::{Deserialize, Serialize};

/// Direction restriction of a spring / link (Civil NX *Type*).  Since
/// B2a every one-sided kind is iterated for real in the linear static
/// load cases (see [`crate::one_way`] and [`crate::surface_spring`]):
/// manual point / general springs, elastic links and generated soil
/// springs per component, generated surface springs on `n·u`.  Sign
/// convention (pinned): the activity measure `q > 0` is tension /
/// separation — node displacement along the spring axis for point /
/// general / soil springs ("ground on the negative side"), link
/// elongation `δ` for elastic links; `CompressionOnly` is active iff
/// `q ≤ band`, `TensionOnly` iff `q ≥ −band`.  Dynamics / spectrum /
/// moving load / stages / nonlinear stay bidirectional (partial).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpringKind {
    #[default]
    Linear,
    CompressionOnly,
    TensionOnly,
}

impl SpringKind {
    pub const ALL: [SpringKind; 3] = [
        SpringKind::Linear,
        SpringKind::CompressionOnly,
        SpringKind::TensionOnly,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            SpringKind::Linear => "Linear",
            SpringKind::CompressionOnly => "Comp.-only",
            SpringKind::TensionOnly => "Tens.-only",
        }
    }

    pub fn to_solver(self) -> structural_analysis::SpringDirection {
        match self {
            SpringKind::Linear => structural_analysis::SpringDirection::Linear,
            SpringKind::CompressionOnly => structural_analysis::SpringDirection::CompressionOnly,
            SpringKind::TensionOnly => structural_analysis::SpringDirection::TensionOnly,
        }
    }
}

/// Civil NX *Point Spring Supports*: six diagonal stiffnesses at a node
/// (in the node local axes when the node has them, else global).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PointSpring {
    pub node: u32,
    /// `[SDx, SDy, SDz, SRx, SRy, SRz]`.
    pub k: [f64; 6],
    #[serde(default)]
    pub kind: SpringKind,
}

/// Civil NX *General Spring Supports*: a full symmetric 6×6 matrix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneralSpring {
    pub node: u32,
    pub k: [[f64; 6]; 6],
    /// One-sided type (older files default to Linear).  B2a: iterated
    /// per component with `D·K·D`, `D = diag(√f)` (`f = slack` for a
    /// released component, 1 otherwise), so couplings to a released
    /// DOF scale with `√(f_a·f_c)`.
    #[serde(default)]
    pub kind: SpringKind,
}

/// Civil NX *Elastic Link* (General type): six springs between two nodes
/// in the link's local axes (x from i to j), acting at mid-length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElasticLink {
    pub id: u32,
    pub node_i: u32,
    pub node_j: u32,
    /// `[SDx, SDy, SDz, SRx, SRy, SRz]`.
    pub k: [f64; 6],
    /// Reference vector for the link's local z (as for beams).
    #[serde(default = "default_ref")]
    pub ref_vec: [f64; 3],
    #[serde(default)]
    pub kind: SpringKind,
}

fn default_ref() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

/// Civil NX *General Link* type (B2b subset).  Only the four types
/// that truly take effect exist: Hook (tension-only with an initial
/// gap) and Cable are deliberately **not** in the enum — a gap needs
/// an affine term `F = k(δ − gap)` the linear active-set scaling
/// cannot express, and storing a flag that is analysed as linear is
/// the misleading pattern B1a removed (the nonlinear gap dialog can
/// express a hook by hand).  Comp.-only / Tens.-only ride the B2a
/// one-way iteration per component (`q = δ`, `δx > 0` = elongation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GeneralLinkKind {
    /// Six springs, bidirectional (Civil NX *General*).
    #[default]
    General,
    /// Exact master–slave constraint in the selected DOFs.
    Rigid,
    /// Springs active only in compression (`δ ≤ band`).
    CompressionOnly,
    /// Springs active only in tension (`δ ≥ −band`).
    TensionOnly,
}

impl GeneralLinkKind {
    pub const ALL: [GeneralLinkKind; 4] = [
        GeneralLinkKind::General,
        GeneralLinkKind::Rigid,
        GeneralLinkKind::CompressionOnly,
        GeneralLinkKind::TensionOnly,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            GeneralLinkKind::General => "General",
            GeneralLinkKind::Rigid => "Rigid",
            GeneralLinkKind::CompressionOnly => "Comp.-only",
            GeneralLinkKind::TensionOnly => "Tens.-only",
        }
    }

    /// Spring direction handed to the solver (`None` = Rigid, which
    /// expands to an exact constraint instead of springs).
    pub fn spring_kind(self) -> Option<SpringKind> {
        match self {
            GeneralLinkKind::General => Some(SpringKind::Linear),
            GeneralLinkKind::Rigid => None,
            GeneralLinkKind::CompressionOnly => Some(SpringKind::CompressionOnly),
            GeneralLinkKind::TensionOnly => Some(SpringKind::TensionOnly),
        }
    }
}

/// Default stiffnesses of a new general-link property
/// `[SDx, SDy, SDz, SRx, SRy, SRz]` (N/m, N·m/rad; GUI-editable).
pub const DEFAULT_GENERAL_LINK_K: [f64; 6] = [1.0e7, 1.0e7, 1.0e7, 1.0e6, 1.0e6, 1.0e6];

/// Civil NX *General Link Properties* (B2b): a named link property.
/// Editing the property changes every assignment at once — that is
/// the point of the named layer.  `k` is used by the spring types,
/// `dofs` only by Rigid.  Names are unique (hard-rejected on
/// duplicate); deleting a referenced property is hard-rejected with
/// the reference count.  Existing unnamed [`ElasticLink`] /
/// [`RigidLink`] data is not migrated — this is a parallel layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralLinkProperty {
    pub id: u32,
    pub name: String,
    pub kind: GeneralLinkKind,
    /// `[SDx, SDy, SDz, SRx, SRy, SRz]` in the link axes.
    pub k: [f64; 6],
    /// Coupled DOFs (Rigid only).
    pub dofs: [bool; 6],
}

impl Default for GeneralLinkProperty {
    fn default() -> Self {
        GeneralLinkProperty {
            id: 0,
            name: String::new(),
            kind: GeneralLinkKind::General,
            k: DEFAULT_GENERAL_LINK_K,
            dofs: [true; 6],
        }
    }
}

/// One *General Link* assignment: property `property_id` between
/// nodes i and j (link axes x from i to j, springs at mid-length,
/// as for [`ElasticLink`]; Rigid: i is the master, j the slave).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneralLink {
    pub id: u32,
    pub node_i: u32,
    pub node_j: u32,
    pub property_id: u32,
    /// Reference vector for the link's local z (as for beams).
    #[serde(default = "default_ref")]
    pub ref_vec: [f64; 3],
}

/// F3 seismic isolation / damping device between two nodes (Civil NX
/// *Seismic Device*, partial): lead-rubber bearing, friction pendulum,
/// viscous damper or metallic damper.  The linear solver sees the
/// equivalent stiffness at `design_disp` (see
/// `design_codes::isolation::device_response`); the bilinear backbone
/// itself is used by the isolation design check, not yet by the
/// nonlinear solver (partial, labelled in the UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeismicDevice {
    pub id: u32,
    pub node_i: u32,
    pub node_j: u32,
    /// Index into `design_codes::isolation::DeviceKind::ALL`.
    pub kind: usize,
    /// Initial (elastic) horizontal stiffness k1 (N/m).
    pub k1: f64,
    /// Post-yield stiffness k2 / Kd (N/m).
    pub k2: f64,
    /// Characteristic strength Qd (N).
    pub qd: f64,
    /// Yield displacement (m).
    pub dy: f64,
    /// Friction-pendulum radius (m).
    pub radius: f64,
    /// Friction coefficient (friction pendulum).
    pub mu: f64,
    /// Vertical load carried (N; friction pendulum / checks).
    pub weight: f64,
    /// Viscous coefficient C (N/(m/s)^alpha).
    pub c_damp: f64,
    /// Viscous velocity exponent alpha.
    pub alpha_exp: f64,
    /// Force cap (N; 0 = none).
    pub f_max: f64,
    /// Vertical stiffness (N/m) handed to the solver along i→j.
    pub k_vertical: f64,
    /// Rotational stiffness factor: solver rotational springs are
    /// `rot_factor * k_eff` (N·m/rad per N/m, GUI-editable partial).
    pub rot_factor: f64,
    /// Design displacement (m) for equivalent linearization.
    pub design_disp: f64,
    /// Design velocity (m/s) for viscous devices.
    pub design_vel: f64,
    /// 0.20b bilinear unloading-stiffness degradation exponent
    /// [0, 2] for nonlinear runs; 0 = elastic unloading
    /// (generic partial default, GUI-editable).
    pub unload_alpha: f64,
}

impl Default for SeismicDevice {
    fn default() -> Self {
        SeismicDevice {
            id: 1,
            node_i: 0,
            node_j: 0,
            kind: 0,
            k1: 11.0e6,
            k2: 1.0e6,
            qd: 100.0e3,
            dy: 0.01,
            radius: 2.0,
            mu: 0.05,
            weight: 5.0e6,
            c_damp: 200.0e3,
            alpha_exp: 0.3,
            f_max: 0.0,
            k_vertical: 2.0e9,
            rot_factor: 1.0,
            design_disp: 0.20,
            design_vel: 0.5,
            unload_alpha: 0.0,
        }
    }
}

impl SeismicDevice {
    pub fn params(&self) -> design_codes::isolation::DeviceParams {
        design_codes::isolation::DeviceParams {
            kind: design_codes::isolation::DeviceKind::from_index(self.kind),
            k1: self.k1,
            k2: self.k2,
            qd: self.qd,
            dy: self.dy,
            radius: self.radius,
            mu: self.mu,
            weight: self.weight,
            c_damp: self.c_damp,
            alpha_exp: self.alpha_exp,
            f_max: self.f_max,
        }
    }
    /// Equivalent horizontal stiffness at the design displacement.
    pub fn k_eff(&self) -> f64 {
        design_codes::isolation::device_response(&self.params(), self.design_disp, self.design_vel)
            .k_eff
    }
    /// Solver spring set `[SDx, SDy, SDz, SRx, SRy, SRz]` in link axes
    /// (x from i to j, normally vertical for a bearing).
    pub fn solver_k(&self) -> [f64; 6] {
        let kh = self.k_eff().max(0.0);
        let kr = kh * self.rot_factor.max(0.0);
        [self.k_vertical.max(0.0), kh, kh, kr, kr, kr]
    }
}

/// Civil NX *Rigid Link*: slaves follow the master's rigid-body motion in
/// the selected DOFs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigidLink {
    pub master: u32,
    pub slaves: Vec<u32>,
    /// `[DX, DY, DZ, RX, RY, RZ]` coupled.
    pub dofs: [bool; 6],
}

/// DOF names `[DX, DY, DZ, RX, RY, RZ]` (node frames).
pub const DOF_NAMES: [&str; 6] = ["DX", "DY", "DZ", "RX", "RY", "RZ"];

/// One term `coeff · u[node, dof]` of a [`LinearConstraint`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LinearConstraintTerm {
    pub node: u32,
    /// `0..6` = `[DX, DY, DZ, RX, RY, RZ]` in the node's own frame
    /// (node local axes when set, else global).
    pub dof: usize,
    pub coeff: f64,
}

/// Civil NX *Linear Constraints* (B3b subset): one slave DOF as a
/// linear combination of other DOFs, `u[slave] = Σ coeff·u[term]`,
/// **no constant term**, coefficients in node local axes (global
/// when the node has none) — the solver kernel's native convention,
/// shared with supports / springs.  Enforced exactly by
/// elimination together with rigid links (chains across both kinds
/// resolve; cycles and doubly constrained slaves are rejected).
/// Partial: construction stages / nonlinear / pushover ignore
/// linear constraints (warned); MGT carries them in
/// *APUS-LINEAR-CONSTRAINT extension sections (X1b); W1 *Define
/// Constraint Label Direction* stores a display label + direction
/// (annotation only, no solver effect; Civil semantics unverified).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearConstraint {
    pub id: u32,
    pub slave_node: u32,
    /// `0..6`, node frame (see [`LinearConstraintTerm::dof`]).
    pub slave_dof: usize,
    pub terms: Vec<LinearConstraintTerm>,
    /// W1 constraint label (display annotation only).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// W1 label direction (global, annotation only; zero = unset).
    #[serde(default, skip_serializing_if = "is_zero_vec3")]
    pub label_dir: [f64; 3],
}

fn is_zero_vec3(v: &[f64; 3]) -> bool {
    *v == [0.0; 3]
}

impl Default for LinearConstraint {
    fn default() -> Self {
        Self {
            id: 0,
            slave_node: 0,
            slave_dof: 0,
            terms: Vec::new(),
            label: String::new(),
            label_dir: [0.0; 3],
        }
    }
}

impl LinearConstraint {
    /// Human-readable equation, e.g. `u12.DZ = 2×u10.DZ − 0.5×u11.RY`
    /// (node frames).  Used by the table, dialog preview and AI.
    pub fn equation(&self) -> String {
        fn num(v: f64) -> String {
            if v == v.trunc() && v.abs() < 1.0e15 {
                format!("{}", v as i64)
            } else {
                format!("{v:.6}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            }
        }
        let mut out = format!(
            "u{}.{} =",
            self.slave_node,
            DOF_NAMES.get(self.slave_dof).copied().unwrap_or("?")
        );
        for (i, t) in self.terms.iter().enumerate() {
            let sign = if t.coeff < 0.0 { "−" } else { "+" };
            let mag = num(t.coeff.abs());
            let term = format!(
                "{}×u{}.{}",
                mag,
                t.node,
                DOF_NAMES.get(t.dof).copied().unwrap_or("?")
            );
            if i == 0 {
                if t.coeff < 0.0 {
                    out.push_str(&format!(" −{term}"));
                } else {
                    out.push_str(&format!(" {term}"));
                }
            } else {
                out.push_str(&format!(" {sign} {term}"));
            }
        }
        out
    }
}

/// Coordinate system of a beam end offset (Civil NX *Beam End Offsets*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OffsetCoord {
    /// Lengths `rᵢ`, `rⱼ` along the element axis (`i[0]`, `j[0]` used).
    #[default]
    Element,
    /// Global offset vectors from each node.
    Global,
}

/// Rigid end zones of a beam.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EndOffset {
    pub member: u32,
    #[serde(default)]
    pub coord: OffsetCoord,
    /// i-end offset: length (Element) or global vector (Global).
    pub i: [f64; 3],
    /// j-end offset.
    pub j: [f64; 3],
}

impl EndOffset {
    /// Global offset vectors for a member from `pi` to `pj`.
    pub fn global_vectors(&self, pi: [f64; 3], pj: [f64; 3]) -> [[f64; 3]; 2] {
        match self.coord {
            OffsetCoord::Global => [self.i, self.j],
            OffsetCoord::Element => {
                let d = [pj[0] - pi[0], pj[1] - pi[1], pj[2] - pi[2]];
                let l = d[0].hypot(d[1]).hypot(d[2]).max(1e-300);
                let x = [d[0] / l, d[1] / l, d[2] / l];
                [
                    [x[0] * self.i[0], x[1] * self.i[0], x[2] * self.i[0]],
                    [-x[0] * self.j[0], -x[1] * self.j[0], -x[2] * self.j[0]],
                ]
            }
        }
    }

    /// Total offset length along the member (for validation).
    pub fn lengths(&self, pi: [f64; 3], pj: [f64; 3]) -> (f64, f64) {
        let [a, b] = self.global_vectors(pi, pj);
        (a[0].hypot(a[1]).hypot(a[2]), b[0].hypot(b[1]).hypot(b[2]))
    }
}

/// Civil NX *Node Local Axis* (angle type): rotations about global X, Y, Z
/// (degrees, applied in that order).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeAxes {
    pub node: u32,
    /// `[αX, αY, αZ]` in degrees.
    pub angles_deg: [f64; 3],
}

impl NodeAxes {
    /// Rows = local x, y, z axes in global coordinates.
    pub fn matrix(&self) -> [[f64; 3]; 3] {
        let [a, b, c] = self.angles_deg.map(f64::to_radians);
        let rx = [
            [1.0, 0.0, 0.0],
            [0.0, a.cos(), -a.sin()],
            [0.0, a.sin(), a.cos()],
        ];
        let ry = [
            [b.cos(), 0.0, b.sin()],
            [0.0, 1.0, 0.0],
            [-b.sin(), 0.0, b.cos()],
        ];
        let rz = [
            [c.cos(), -c.sin(), 0.0],
            [c.sin(), c.cos(), 0.0],
            [0.0, 0.0, 1.0],
        ];
        let mul = |p: [[f64; 3]; 3], q: [[f64; 3]; 3]| {
            let mut o = [[0.0; 3]; 3];
            for i in 0..3 {
                for j in 0..3 {
                    o[i][j] = (0..3).map(|k| p[i][k] * q[k][j]).sum();
                }
            }
            o
        };
        // Rotation of the axes: columns of Rz·Ry·Rx are the local axes.
        let r = mul(rz, mul(ry, rx));
        [
            [r[0][0], r[1][0], r[2][0]],
            [r[0][1], r[1][1], r[2][1]],
            [r[0][2], r[1][2], r[2][2]],
        ]
    }
}

/// Direction of a surface (face) spring definition (B1a, Civil NX
/// *Surface Spring Supports*).  The unit vector `n` always points
/// **from the soil into the structure**: penetration is `δ = −n·u`,
/// a compression-only spring is active iff `n·u < 0`, and the soil
/// pressure (compression positive) is `p = −k_s·(n·u)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SurfaceSpringDirection {
    /// `n = +Z` (raft on soil below; `flip` gives `n = −Z`).
    #[default]
    GlobalZ,
    /// `n` = plate local +z from the node winding (`flip` reverses
    /// it).  The winding therefore pins the soil side: for a
    /// retaining wall wound with local +z towards the retained soil,
    /// set `flip` so `n` points from the soil into the wall.
    PlateNormal,
}

impl SurfaceSpringDirection {
    pub const ALL: [SurfaceSpringDirection; 2] = [
        SurfaceSpringDirection::GlobalZ,
        SurfaceSpringDirection::PlateNormal,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            SurfaceSpringDirection::GlobalZ => "Global Z",
            SurfaceSpringDirection::PlateNormal => "Plate normal (local +z)",
        }
    }
}

/// Default subgrade modulus `k_s` of a new surface-spring definition
/// (N/m³; the "general soil" preset tier — partial/secondary, see
/// [`crate::surface_spring::KS_PRESETS`]).
pub const DEFAULT_KS: f64 = 2.0e7;

/// Civil NX *Surface Spring Supports* (B1a): a Winkler face spring on
/// a set of plates.  Expansion (per definition / plate / node, at
/// assembly time) gives a rank-1 normal spring `k_i = k_s·A_i` with
/// `A_i = ∫N_i dA` the lumped nodal area — see
/// [`crate::surface_spring`].  Tangential (friction) springs are not
/// generated (partial, labelled in the UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceSpringDef {
    pub id: u32,
    pub name: String,
    /// Plate ids carrying the spring.  A plate may belong to at most
    /// one definition (overlap is hard-rejected in validation).
    pub plates: Vec<u32>,
    /// Subgrade modulus `k_s` (N/m³), GUI-editable.
    pub ks: f64,
    pub direction: SurfaceSpringDirection,
    /// Reverse `n` (soil on the other side).
    pub flip: bool,
    /// Default compression-only: foundation contact cannot pull.
    pub kind: SpringKind,
}

impl Default for SurfaceSpringDef {
    fn default() -> Self {
        SurfaceSpringDef {
            id: 0,
            name: String::new(),
            plates: Vec::new(),
            ks: DEFAULT_KS,
            direction: SurfaceSpringDirection::GlobalZ,
            flip: false,
            kind: SpringKind::CompressionOnly,
        }
    }
}

/// B2a generic **one-way iteration control** (generalised from the
/// B1a surface-spring control; GUI-editable, stored with the
/// project).  Default **on**: a spring / link marked compression- or
/// tension-only is the user's explicit intent, so the one-sided
/// behaviour is the default whenever such flags exist; models
/// without one-way flags are unaffected (bit-identical results).
/// One parameter set drives every one-way class — generated surface
/// springs (rank-1 normal, whole matrix), manual point / general
/// springs, generated soil springs and elastic links (per
/// component).  Old project files store it under the B1a key
/// `surface_spring_control`, read through a serde alias, so an old
/// file that switched it off keeps it off.  The cable tension-only
/// control (`LinearCableControl`) stays separate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OneWayControl {
    /// Iterate every one-way spring / link per linear static load case.
    pub enabled: bool,
    /// Iteration cap per load case.
    pub max_iterations: usize,
    /// Relative displacement-change tolerance (secondary acceptance
    /// when the active set oscillates within the band, see
    /// `app_state::compute_analysis`).
    pub tolerance: f64,
    /// Stiffness factor kept by a lifted spring.
    pub slack_factor: f64,
    /// Hysteresis band on the activity measure `q` (m; rotational
    /// components use the same value in rad): an active compression-
    /// only component releases only above `+band`, a released one
    /// re-engages only below `−band` (tension-only mirrors).
    pub disp_band: f64,
}

/// B1a name of [`OneWayControl`] (kept for source compatibility).
pub type SurfaceSpringControl = OneWayControl;

impl Default for OneWayControl {
    fn default() -> Self {
        OneWayControl {
            enabled: true,
            max_iterations: 20,
            tolerance: 1e-6,
            slack_factor: 1e-6,
            disp_band: 1e-9,
        }
    }
}

impl OneWayControl {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(1..=1000).contains(&self.max_iterations) {
            return Err(trf!(
                "one-way iteration control: 1–1000 iterations per load case",
                "单向迭代控制：每工况迭代次数须为 1–1000"
            ));
        }
        if !(self.tolerance.is_finite() && self.tolerance > 0.0) {
            return Err(trf!(
                "one-way iteration control: tolerance must be > 0",
                "单向迭代控制：容差必须 > 0"
            ));
        }
        if !(self.slack_factor.is_finite() && self.slack_factor > 0.0 && self.slack_factor < 1.0) {
            return Err(trf!(
                "one-way iteration control: slack stiffness factor must be in (0, 1)",
                "单向迭代控制：脱开刚度系数必须在 (0, 1) 内"
            ));
        }
        if !(self.disp_band.is_finite() && self.disp_band >= 0.0) {
            return Err(trf!(
                "one-way iteration control: displacement band must be ≥ 0",
                "单向迭代控制：位移容差带必须 ≥ 0"
            ));
        }
        Ok(())
    }
}

/// Default m coefficient of a new soil-spring definition (N/m⁴;
/// the "general soil" preset tier — partial/secondary, see
/// [`crate::soil_spring::M_PRESETS`]).
pub const DEFAULT_M: f64 = 1.0e7;

/// Default calculated pile width `b0` of a new soil-spring
/// definition (m, both horizontal directions).
pub const DEFAULT_B0: f64 = 1.0;

/// Civil NX *Soil Spring* (B1b): pile soil springs by the m-method.
/// A definition names a set of pile members (one or more connected
/// chains — a pile group may share one definition); at assembly
/// every pile node below `ground_z` gets horizontal springs
/// `Kx = kh·b0x·L`, `Ky = kh·b0y·L` with `kh = m·z`
/// (`z = ground_z − node_z` the depth, `L` the tributary length
/// along the chain) — see [`crate::soil_spring`].  The springs act
/// in the **global** X/Y directions (pile-side soil on both sides,
/// hence `Linear` by default); vertical pile-tip / shaft springs
/// stay manual point springs (partial, labelled in the UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoilSpringDef {
    pub id: u32,
    pub name: String,
    /// Pile member ids.  A member may belong to at most one
    /// definition (overlap is hard-rejected in validation).
    pub members: Vec<u32>,
    /// m coefficient (N/m⁴), GUI-editable: `kh = m·z`.
    pub m: f64,
    /// Calculated pile width for the global-X springs (m).
    pub b0_x: f64,
    /// Calculated pile width for the global-Y springs (m).
    pub b0_y: f64,
    /// Width conversion factor applied to both `b0` values
    /// (GUI-editable partial coefficient, default 1.0: no
    /// code conversion is baked in).
    pub b0_factor: f64,
    /// Ground-surface elevation (m, global Z); nodes at or above
    /// it get no spring (free length of a high pile cap).
    pub ground_z: f64,
    /// Default Linear (soil on both sides of the pile).  A
    /// one-sided kind is iterated per component (Kx / Ky on the
    /// global ux / uy sign) since B2a.
    pub kind: SpringKind,
}

impl Default for SoilSpringDef {
    fn default() -> Self {
        SoilSpringDef {
            id: 0,
            name: String::new(),
            members: Vec::new(),
            m: DEFAULT_M,
            b0_x: DEFAULT_B0,
            b0_y: DEFAULT_B0,
            b0_factor: 1.0,
            ground_z: 0.0,
            kind: SpringKind::Linear,
        }
    }
}

impl SoilSpringDef {
    /// Effective calculated widths `(b0x, b0y)` after the factor.
    pub fn b0_eff(&self) -> (f64, f64) {
        (self.b0_x * self.b0_factor, self.b0_y * self.b0_factor)
    }
}

/// All P4 boundary data of a model.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BoundaryData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub point_springs: Vec<PointSpring>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub general_springs: Vec<GeneralSpring>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elastic_links: Vec<ElasticLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rigid_links: Vec<RigidLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub end_offsets: Vec<EndOffset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub node_axes: Vec<NodeAxes>,
    /// F3 seismic isolation / damping devices (partial).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seismic_devices: Vec<SeismicDevice>,
    /// B1a surface (face) spring definitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_springs: Vec<SurfaceSpringDef>,
    /// Next surface-spring definition number (never reused).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_surface_spring_id: u32,
    /// B2a generic one-way iteration control (default on; B1a
    /// files store it as `surface_spring_control`).
    #[serde(
        default,
        alias = "surface_spring_control",
        skip_serializing_if = "OneWayControl::is_default"
    )]
    pub one_way_control: OneWayControl,
    /// B1b soil-spring (m-method) definitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soil_springs: Vec<SoilSpringDef>,
    /// Next soil-spring definition number (never reused).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_soil_spring_id: u32,
    /// B2b general-link properties (named layer).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub general_link_properties: Vec<GeneralLinkProperty>,
    /// Next general-link property number (never reused).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_general_link_property_id: u32,
    /// B2b general-link assignments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub general_links: Vec<GeneralLink>,
    /// Next general-link assignment number (never reused).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_general_link_id: u32,
    /// B3b linear constraints.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linear_constraints: Vec<LinearConstraint>,
    /// Next linear-constraint number (never reused).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub next_linear_constraint_id: u32,
    /// PZ panel-zone effects (0.17.0, partial; additive).
    #[serde(
        default,
        skip_serializing_if = "crate::panel_zone::PanelZoneData::is_default"
    )]
    pub panel_zone: crate::panel_zone::PanelZoneData,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl BoundaryData {
    pub fn is_empty(&self) -> bool {
        self == &BoundaryData::default()
    }

    /// Next free elastic-link number (Civil NX numbers from 1).
    pub fn next_link_id(&self) -> u32 {
        self.elastic_links.iter().map(|l| l.id).max().unwrap_or(0) + 1
    }

    /// Allocate a surface-spring definition number (never reused,
    /// even after the highest-numbered definition is deleted).
    pub fn alloc_surface_spring_id(&mut self) -> u32 {
        let id = self
            .next_surface_spring_id
            .max(self.surface_springs.iter().map(|d| d.id).max().unwrap_or(0) + 1)
            .max(1);
        self.next_surface_spring_id = id + 1;
        id
    }

    /// Drop plates `ids` from every surface-spring definition;
    /// definitions left empty are removed (B1a reference upkeep).
    pub fn remove_plates(&mut self, ids: &[u32]) {
        if ids.is_empty() || self.surface_springs.is_empty() {
            return;
        }
        for d in &mut self.surface_springs {
            d.plates.retain(|p| !ids.contains(p));
        }
        self.surface_springs.retain(|d| !d.plates.is_empty());
    }

    /// Drop everything that references node `n`.
    pub fn remove_node(&mut self, n: u32) {
        self.point_springs.retain(|s| s.node != n);
        self.general_springs.retain(|s| s.node != n);
        self.elastic_links
            .retain(|l| l.node_i != n && l.node_j != n);
        for r in &mut self.rigid_links {
            r.slaves.retain(|s| *s != n);
        }
        self.rigid_links
            .retain(|r| r.master != n && !r.slaves.is_empty());
        self.node_axes.retain(|a| a.node != n);
        self.seismic_devices
            .retain(|d| d.node_i != n && d.node_j != n);
        self.general_links
            .retain(|l| l.node_i != n && l.node_j != n);
        // B3b: deleting the slave or any term node deletes the
        // whole constraint — dropping a term would silently change
        // the equation.
        self.linear_constraints
            .retain(|c| c.slave_node != n && c.terms.iter().all(|t| t.node != n));
    }

    /// Allocate a linear-constraint number (never reused).
    pub fn alloc_linear_constraint_id(&mut self) -> u32 {
        let id = self
            .next_linear_constraint_id
            .max(
                self.linear_constraints
                    .iter()
                    .map(|c| c.id)
                    .max()
                    .unwrap_or(0)
                    + 1,
            )
            .max(1);
        self.next_linear_constraint_id = id + 1;
        id
    }

    /// Allocate a general-link property number (never reused).
    pub fn alloc_general_link_property_id(&mut self) -> u32 {
        let id = self
            .next_general_link_property_id
            .max(
                self.general_link_properties
                    .iter()
                    .map(|p| p.id)
                    .max()
                    .unwrap_or(0)
                    + 1,
            )
            .max(1);
        self.next_general_link_property_id = id + 1;
        id
    }

    /// Allocate a general-link assignment number (never reused).
    pub fn alloc_general_link_id(&mut self) -> u32 {
        let id = self
            .next_general_link_id
            .max(self.general_links.iter().map(|l| l.id).max().unwrap_or(0) + 1)
            .max(1);
        self.next_general_link_id = id + 1;
        id
    }

    /// The general-link property with this id, if any.
    pub fn general_link_property(&self, id: u32) -> Option<&GeneralLinkProperty> {
        self.general_link_properties.iter().find(|p| p.id == id)
    }

    /// The general-link property with this (trimmed) name, if any.
    pub fn general_link_property_named(&self, name: &str) -> Option<&GeneralLinkProperty> {
        let name = name.trim();
        self.general_link_properties
            .iter()
            .find(|p| p.name.trim() == name)
    }

    /// Assignments referencing property `id`.
    pub fn general_link_refs(&self, id: u32) -> usize {
        self.general_links
            .iter()
            .filter(|l| l.property_id == id)
            .count()
    }

    /// Delete a general-link property.  Hard-rejected while
    /// assignments still reference it (the count is reported), so a
    /// property edit can never silently orphan links.
    pub fn remove_general_link_property(&mut self, id: u32) -> Result<(), String> {
        let refs = self.general_link_refs(id);
        if refs > 0 {
            let name = self
                .general_link_property(id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            return Err(trf!(
                "general link property {} '{}' is used by {} link(s) — delete those links first",
                "一般连接属性 {}“{}”正被 {} 个连接使用——请先删除这些连接",
                id,
                name,
                refs
            ));
        }
        self.general_link_properties.retain(|p| p.id != id);
        Ok(())
    }

    /// Allocate a soil-spring definition number (never reused).
    pub fn alloc_soil_spring_id(&mut self) -> u32 {
        let id = self
            .next_soil_spring_id
            .max(self.soil_springs.iter().map(|d| d.id).max().unwrap_or(0) + 1)
            .max(1);
        self.next_soil_spring_id = id + 1;
        id
    }

    /// Drop members `ids` from every soil-spring definition;
    /// definitions left empty are removed (B1b reference upkeep).
    pub fn remove_soil_members(&mut self, ids: &[u32]) {
        if ids.is_empty() || self.soil_springs.is_empty() {
            return;
        }
        for d in &mut self.soil_springs {
            d.members.retain(|m| !ids.contains(m));
        }
        self.soil_springs.retain(|d| !d.members.is_empty());
    }

    /// Drop everything that references member `m`.
    pub fn remove_member(&mut self, m: u32) {
        self.end_offsets.retain(|o| o.member != m);
        self.panel_zone.remove_member(m);
        self.remove_soil_members(&[m]);
    }

    /// Validate values and references (`nodes` / `members` / `plates`
    /// are the ids that exist).
    pub fn validate(&self, nodes: &[u32], members: &[u32], plates: &[u32]) -> Result<(), String> {
        let node = |n: u32| {
            if nodes.contains(&n) {
                Ok(())
            } else {
                Err(trf!("node {n} does not exist", "节点 {n} 不存在"))
            }
        };
        let fin = |v: &[f64], what: &str| {
            if v.iter().all(|x| x.is_finite() && *x >= 0.0) {
                Ok(())
            } else {
                Err(trf!(
                    "{what}: stiffnesses must be finite and ≥ 0",
                    "{what}：刚度必须为有限值且 ≥ 0"
                ))
            }
        };
        for s in &self.point_springs {
            node(s.node)?;
            fin(&s.k, "point spring")?;
        }
        for s in &self.general_springs {
            node(s.node)?;
            for a in 0..6 {
                if s.k[a][a] < 0.0 {
                    return Err("general spring: diagonal must be ≥ 0".into());
                }
                for b in 0..6 {
                    if !s.k[a][b].is_finite()
                        || (s.k[a][b] - s.k[b][a]).abs() > 1e-9 * (s.k[a][b].abs() + 1.0)
                    {
                        return Err("general spring matrix must be finite and symmetric".into());
                    }
                }
            }
        }
        let mut ids = std::collections::HashSet::new();
        for l in &self.elastic_links {
            node(l.node_i)?;
            node(l.node_j)?;
            if l.node_i == l.node_j {
                return Err(trf!(
                    "elastic link {}: i and j must differ",
                    "弹性连接 {}：i 端和 j 端节点必须不同",
                    l.id
                ));
            }
            if !ids.insert(l.id) {
                return Err(trf!(
                    "duplicate elastic link number {}",
                    "弹性连接编号 {} 重复",
                    l.id
                ));
            }
            fin(&l.k, "elastic link")?;
        }
        for r in &self.rigid_links {
            node(r.master)?;
            if r.slaves.is_empty() {
                return Err(trf!(
                    "rigid link at master {} has no slave",
                    "主节点 {} 处的刚性连接没有从属节点",
                    r.master
                ));
            }
            for &s in &r.slaves {
                node(s)?;
                if s == r.master {
                    return Err("rigid link slave equals master".into());
                }
            }
        }
        for o in &self.end_offsets {
            if !members.contains(&o.member) {
                return Err(trf!(
                    "element {} does not exist",
                    "单元 {} 不存在",
                    o.member
                ));
            }
            if o.i.iter().chain(&o.j).any(|v| !v.is_finite()) {
                return Err("end offsets must be finite".into());
            }
            if o.coord == OffsetCoord::Element && (o.i[0] < 0.0 || o.j[0] < 0.0) {
                return Err("element-axis end offsets must be ≥ 0".into());
            }
        }
        self.panel_zone.validate(members)?;
        let mut dev_ids = std::collections::HashSet::new();
        for d in &self.seismic_devices {
            node(d.node_i)?;
            node(d.node_j)?;
            if d.node_i == d.node_j {
                return Err(trf!(
                    "seismic device {}: i and j must differ",
                    "减隔震装置 {}：i 端和 j 端节点必须不同",
                    d.id
                ));
            }
            if !dev_ids.insert(d.id) {
                return Err(trf!(
                    "duplicate seismic device number {}",
                    "减隔震装置编号 {} 重复",
                    d.id
                ));
            }
            fin(
                &[
                    d.k1,
                    d.k2,
                    d.qd,
                    d.dy,
                    d.radius,
                    d.mu,
                    d.weight,
                    d.c_damp,
                    d.alpha_exp,
                    d.f_max,
                    d.k_vertical,
                    d.rot_factor,
                    d.design_disp,
                    d.design_vel,
                ],
                "seismic device",
            )?;
        }
        for a in &self.node_axes {
            node(a.node)?;
            if a.angles_deg.iter().any(|v| !v.is_finite()) {
                return Err("node axis angles must be finite".into());
            }
        }
        // B1a surface springs: references exist, ks > 0, and a plate
        // belongs to at most one definition (double subgrade stiffness
        // on one plate is almost certainly a mistake — hard reject).
        self.one_way_control.validate()?;
        let mut def_ids = std::collections::HashSet::new();
        let mut claimed: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for d in &self.surface_springs {
            if d.id == 0 || !def_ids.insert(d.id) {
                return Err(trf!(
                    "duplicate or zero surface spring number {}",
                    "面弹簧编号 {} 重复或为零",
                    d.id
                ));
            }
            if self.next_surface_spring_id != 0 && d.id >= self.next_surface_spring_id {
                return Err(trf!(
                    "surface spring {}: number not below the next free number",
                    "面弹簧 {}：编号不小于下一个可用编号",
                    d.id
                ));
            }
            if !(d.ks.is_finite() && d.ks > 0.0) {
                return Err(trf!(
                    "surface spring {}: subgrade modulus ks must be > 0",
                    "面弹簧 {}：基床系数 ks 必须 > 0",
                    d.id
                ));
            }
            if d.plates.is_empty() {
                return Err(trf!(
                    "surface spring {} has no plates",
                    "面弹簧 {} 没有板单元",
                    d.id
                ));
            }
            for &p in &d.plates {
                if !plates.contains(&p) {
                    return Err(trf!(
                        "surface spring {}: plate {} does not exist",
                        "面弹簧 {}：板单元 {} 不存在",
                        d.id,
                        p
                    ));
                }
                if let Some(&other) = claimed.get(&p) {
                    return Err(trf!(
                        "plate {} is in both surface spring {} and {} — a plate carries one face spring (delete it from one definition)",
                        "板单元 {} 同时属于面弹簧 {} 和 {}——一块板只能属于一个面弹簧定义（请从其中一个定义中移除）",
                        p,
                        other,
                        d.id
                    ));
                }
                claimed.insert(p, d.id);
            }
        }
        // B1b soil springs (m-method): references exist, m / b0 /
        // factor > 0, ground_z finite, and a member belongs to at
        // most one definition (double soil stiffness on one pile
        // segment is almost certainly a mistake — hard reject).
        let mut soil_ids = std::collections::HashSet::new();
        let mut claimed_m: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for d in &self.soil_springs {
            if d.id == 0 || !soil_ids.insert(d.id) {
                return Err(trf!(
                    "duplicate or zero soil spring number {}",
                    "土弹簧编号 {} 重复或为零",
                    d.id
                ));
            }
            if self.next_soil_spring_id != 0 && d.id >= self.next_soil_spring_id {
                return Err(trf!(
                    "soil spring {}: number not below the next free number",
                    "土弹簧 {}：编号不小于下一个可用编号",
                    d.id
                ));
            }
            if !(d.m.is_finite() && d.m > 0.0) {
                return Err(trf!(
                    "soil spring {}: m coefficient must be > 0",
                    "土弹簧 {}：m 系数必须 > 0",
                    d.id
                ));
            }
            if !(d.b0_x.is_finite() && d.b0_x > 0.0 && d.b0_y.is_finite() && d.b0_y > 0.0) {
                return Err(trf!(
                    "soil spring {}: calculated width b0 must be > 0",
                    "土弹簧 {}：计算宽度 b0 必须 > 0",
                    d.id
                ));
            }
            if !(d.b0_factor.is_finite() && d.b0_factor > 0.0) {
                return Err(trf!(
                    "soil spring {}: b0 factor must be > 0",
                    "土弹簧 {}：b0 系数必须 > 0",
                    d.id
                ));
            }
            if !d.ground_z.is_finite() {
                return Err(trf!(
                    "soil spring {}: ground elevation must be finite",
                    "土弹簧 {}：地面标高必须为有限值",
                    d.id
                ));
            }
            if d.members.is_empty() {
                return Err(trf!(
                    "soil spring {} has no elements",
                    "土弹簧 {} 没有单元",
                    d.id
                ));
            }
            for &mm in &d.members {
                if !members.contains(&mm) {
                    return Err(trf!(
                        "soil spring {}: element {} does not exist",
                        "土弹簧 {}：单元 {} 不存在",
                        d.id,
                        mm
                    ));
                }
                if let Some(&other) = claimed_m.get(&mm) {
                    return Err(trf!(
                        "element {} is in both soil spring {} and {} — an element carries one soil-spring definition (delete it from one definition)",
                        "单元 {} 同时属于土弹簧 {} 和 {}——一个单元只能属于一个土弹簧定义（请从其中一个定义中移除）",
                        mm,
                        other,
                        d.id
                    ));
                }
                claimed_m.insert(mm, d.id);
            }
        }
        // B2b general links: property ids / names unique, stiffness
        // finite ≥ 0, Rigid couples at least one DOF; assignments
        // reference existing nodes and properties.
        let mut prop_ids = std::collections::HashSet::new();
        let mut prop_names = std::collections::HashSet::new();
        for p in &self.general_link_properties {
            if p.id == 0 || !prop_ids.insert(p.id) {
                return Err(trf!(
                    "duplicate or zero general link property number {}",
                    "一般连接属性编号 {} 重复或为零",
                    p.id
                ));
            }
            if self.next_general_link_property_id != 0 && p.id >= self.next_general_link_property_id
            {
                return Err(trf!(
                    "general link property {}: number not below the next free number",
                    "一般连接属性 {}：编号不小于下一个可用编号",
                    p.id
                ));
            }
            let name = p.name.trim();
            if name.is_empty() {
                return Err(trf!(
                    "general link property {} has no name",
                    "一般连接属性 {} 没有名称",
                    p.id
                ));
            }
            if !prop_names.insert(name.to_string()) {
                return Err(trf!(
                    "duplicate general link property name '{}'",
                    "一般连接属性名称“{}”重复",
                    name
                ));
            }
            fin(&p.k, "general link property")?;
            if p.kind == GeneralLinkKind::Rigid && !p.dofs.iter().any(|d| *d) {
                return Err(trf!(
                    "general link property {} '{}': Rigid type couples no DOF",
                    "一般连接属性 {}“{}”:Rigid 类型未耦合任何自由度",
                    p.id,
                    name
                ));
            }
        }
        let mut gl_ids = std::collections::HashSet::new();
        for l in &self.general_links {
            if l.id == 0 || !gl_ids.insert(l.id) {
                return Err(trf!(
                    "duplicate or zero general link number {}",
                    "一般连接编号 {} 重复或为零",
                    l.id
                ));
            }
            if self.next_general_link_id != 0 && l.id >= self.next_general_link_id {
                return Err(trf!(
                    "general link {}: number not below the next free number",
                    "一般连接 {}：编号不小于下一个可用编号",
                    l.id
                ));
            }
            node(l.node_i)?;
            node(l.node_j)?;
            if l.node_i == l.node_j {
                return Err(trf!(
                    "general link {}: i and j must differ",
                    "一般连接 {}：i 端和 j 端节点必须不同",
                    l.id
                ));
            }
            if self.general_link_property(l.property_id).is_none() {
                return Err(trf!(
                    "general link {}: property {} does not exist",
                    "一般连接 {}：属性 {} 不存在",
                    l.id,
                    l.property_id
                ));
            }
            if l.ref_vec.iter().any(|v| !v.is_finite()) || l.ref_vec.iter().all(|v| *v == 0.0) {
                return Err(trf!(
                    "general link {}: reference vector must be finite and non-zero",
                    "一般连接 {}：参考向量必须为有限非零值",
                    l.id
                ));
            }
        }
        // B3b linear constraints: ids unique, slave/term references
        // exist, DOFs in range, coefficients finite non-zero, no
        // repeated term, slave not its own term, slave DOF not
        // already constrained (another linear constraint, a rigid
        // link or a Rigid general link), and no dependency cycle
        // through any mix of the three.
        {
            // Slave DOFs taken by rigid rows (block sparsity:
            // translation slave ← master translations + rotations,
            // rotation slave ← master rotations).
            let mut rigid_slaves: std::collections::HashSet<(u32, usize)> =
                std::collections::HashSet::new();
            let mut graph: std::collections::HashMap<(u32, usize), Vec<(u32, usize)>> =
                std::collections::HashMap::new();
            let mut rigid_row = |master: u32, slave: u32, dofs: [bool; 6]| {
                for d in 0..6 {
                    if dofs[d] {
                        rigid_slaves.insert((slave, d));
                        let deps: Vec<(u32, usize)> = if d < 3 {
                            (0..6).map(|c| (master, c)).collect()
                        } else {
                            (3..6).map(|c| (master, c)).collect()
                        };
                        graph.entry((slave, d)).or_default().extend(deps);
                    }
                }
            };
            for r in &self.rigid_links {
                for &slave in &r.slaves {
                    rigid_row(r.master, slave, r.dofs);
                }
            }
            for l in &self.general_links {
                if let Some(p) = self.general_link_property(l.property_id)
                    && p.kind == GeneralLinkKind::Rigid
                {
                    rigid_row(l.node_i, l.node_j, p.dofs);
                }
            }
            let mut lc_ids = std::collections::HashSet::new();
            let mut lc_slaves: std::collections::HashSet<(u32, usize)> =
                std::collections::HashSet::new();
            for c in &self.linear_constraints {
                if c.id == 0 || !lc_ids.insert(c.id) {
                    return Err(trf!(
                        "duplicate or zero linear constraint number {}",
                        "线性约束编号 {} 重复或为零",
                        c.id
                    ));
                }
                if self.next_linear_constraint_id != 0 && c.id >= self.next_linear_constraint_id {
                    return Err(trf!(
                        "linear constraint {}: number not below the next free number",
                        "线性约束 {}：编号不小于下一个可用编号",
                        c.id
                    ));
                }
                node(c.slave_node)?;
                if c.slave_dof >= 6 {
                    return Err(trf!(
                        "linear constraint {}: slave DOF {} out of range (0..6)",
                        "线性约束 {}：从属自由度 {} 超出范围（0..6）",
                        c.id,
                        c.slave_dof
                    ));
                }
                if c.terms.is_empty() {
                    return Err(trf!(
                        "linear constraint {} has no terms",
                        "线性约束 {} 没有项",
                        c.id
                    ));
                }
                if !lc_slaves.insert((c.slave_node, c.slave_dof))
                    || rigid_slaves.contains(&(c.slave_node, c.slave_dof))
                {
                    return Err(trf!(
                        "linear constraint {}: node {} {} is already constrained (rigid link / linear constraint)",
                        "线性约束 {}：节点 {} {} 已被约束（刚性连接/线性约束）",
                        c.id,
                        c.slave_node,
                        DOF_NAMES[c.slave_dof]
                    ));
                }
                let mut seen: std::collections::HashSet<(u32, usize)> =
                    std::collections::HashSet::new();
                for t in &c.terms {
                    node(t.node)?;
                    if t.dof >= 6 {
                        return Err(trf!(
                            "linear constraint {}: term DOF {} out of range (0..6)",
                            "线性约束 {}：项自由度 {} 超出范围（0..6）",
                            c.id,
                            t.dof
                        ));
                    }
                    if !t.coeff.is_finite() || t.coeff == 0.0 {
                        return Err(trf!(
                            "linear constraint {}: coefficients must be finite and non-zero",
                            "线性约束 {}：系数必须为有限非零值",
                            c.id
                        ));
                    }
                    if t.node == c.slave_node && t.dof == c.slave_dof {
                        return Err(trf!(
                            "linear constraint {}: slave DOF cannot be its own term",
                            "线性约束 {}：从属自由度不能是自身的项",
                            c.id
                        ));
                    }
                    if !seen.insert((t.node, t.dof)) {
                        return Err(trf!(
                            "linear constraint {}: repeated term node {} {}",
                            "线性约束 {}：重复的项 节点 {} {}",
                            c.id,
                            t.node,
                            DOF_NAMES[t.dof]
                        ));
                    }
                }
                graph.insert(
                    (c.slave_node, c.slave_dof),
                    c.terms.iter().map(|t| (t.node, t.dof)).collect(),
                );
            }
            // Cycle check over the merged dependency graph.
            fn visit(
                g: (u32, usize),
                graph: &std::collections::HashMap<(u32, usize), Vec<(u32, usize)>>,
                state: &mut std::collections::HashMap<(u32, usize), u8>,
            ) -> Result<(), (u32, usize)> {
                match state.get(&g).copied().unwrap_or(0) {
                    2 => return Ok(()),
                    1 => return Err(g),
                    _ => {}
                }
                state.insert(g, 1);
                if let Some(deps) = graph.get(&g) {
                    for &d in deps {
                        if graph.contains_key(&d) {
                            visit(d, graph, state)?;
                        }
                    }
                }
                state.insert(g, 2);
                Ok(())
            }
            let mut state: std::collections::HashMap<(u32, usize), u8> =
                std::collections::HashMap::new();
            for &g in graph.keys() {
                if let Err((n, d)) = visit(g, &graph, &mut state) {
                    return Err(trf!(
                        "constraints form a cycle through node {} {} (rigid link / linear constraint)",
                        "约束形成环（经节点 {} {}，刚性连接/线性约束）",
                        n,
                        DOF_NAMES[d]
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_axes_matrix_is_orthonormal_and_rotates_about_z() {
        let a = NodeAxes {
            node: 1,
            angles_deg: [0.0, 0.0, 90.0],
        };
        let r = a.matrix();
        let close = |x: f64, y: f64| (x - y).abs() < 1e-12;
        assert!(close(r[0][1], 1.0) && close(r[1][0], -1.0) && close(r[2][2], 1.0));
        let b = NodeAxes {
            node: 1,
            angles_deg: [30.0, -20.0, 45.0],
        }
        .matrix();
        for i in 0..3 {
            for j in 0..3 {
                let d: f64 = (0..3).map(|k| b[i][k] * b[j][k]).sum();
                assert!(close(d, if i == j { 1.0 } else { 0.0 }));
            }
        }
    }

    #[test]
    fn element_offsets_follow_the_axis() {
        let o = EndOffset {
            member: 1,
            coord: OffsetCoord::Element,
            i: [0.5, 0.0, 0.0],
            j: [0.25, 0.0, 0.0],
        };
        let [a, b] = o.global_vectors([0.0, 0.0, 0.0], [0.0, 4.0, 0.0]);
        assert_eq!(a, [0.0, 0.5, 0.0]);
        assert_eq!(b, [0.0, -0.25, 0.0]);
    }

    #[test]
    fn remove_node_cleans_references() {
        let mut d = BoundaryData {
            point_springs: vec![PointSpring {
                node: 1,
                k: [1.0; 6],
                kind: SpringKind::Linear,
            }],
            rigid_links: vec![RigidLink {
                master: 2,
                slaves: vec![1, 3],
                dofs: [true; 6],
            }],
            elastic_links: vec![ElasticLink {
                id: 1,
                node_i: 1,
                node_j: 4,
                k: [1.0; 6],
                ref_vec: default_ref(),
                kind: SpringKind::Linear,
            }],
            ..Default::default()
        };
        d.remove_node(1);
        assert!(d.point_springs.is_empty() && d.elastic_links.is_empty());
        assert_eq!(d.rigid_links[0].slaves, vec![3]);
        assert!(d.validate(&[2, 3], &[], &[]).is_ok());
        assert!(BoundaryData::default().is_empty());
    }

    fn lc(id: u32, slave: u32, dof: usize, terms: Vec<(u32, usize, f64)>) -> LinearConstraint {
        LinearConstraint {
            id,
            slave_node: slave,
            slave_dof: dof,
            terms: terms
                .into_iter()
                .map(|(node, dof, coeff)| LinearConstraintTerm { node, dof, coeff })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn linear_constraint_validation_guards() {
        let nodes = [1, 2, 3];
        let ok = BoundaryData {
            linear_constraints: vec![lc(1, 2, 2, vec![(1, 2, 2.0), (3, 4, -0.5)])],
            next_linear_constraint_id: 2,
            ..Default::default()
        };
        assert!(ok.validate(&nodes, &[], &[]).is_ok());
        assert_eq!(
            ok.linear_constraints[0].equation(),
            "u2.DZ = 2×u1.DZ − 0.5×u3.RY"
        );
        let bad: Vec<BoundaryData> = vec![
            // zero coefficient
            BoundaryData {
                linear_constraints: vec![lc(1, 2, 2, vec![(1, 2, 0.0)])],
                next_linear_constraint_id: 2,
                ..Default::default()
            },
            // no terms
            BoundaryData {
                linear_constraints: vec![lc(1, 2, 2, vec![])],
                next_linear_constraint_id: 2,
                ..Default::default()
            },
            // slave is its own term
            BoundaryData {
                linear_constraints: vec![lc(1, 2, 2, vec![(2, 2, 1.0)])],
                next_linear_constraint_id: 2,
                ..Default::default()
            },
            // repeated term
            BoundaryData {
                linear_constraints: vec![lc(1, 2, 2, vec![(1, 2, 1.0), (1, 2, 3.0)])],
                next_linear_constraint_id: 2,
                ..Default::default()
            },
            // missing term node
            BoundaryData {
                linear_constraints: vec![lc(1, 2, 2, vec![(9, 2, 1.0)])],
                next_linear_constraint_id: 2,
                ..Default::default()
            },
            // duplicate slave across two constraints
            BoundaryData {
                linear_constraints: vec![
                    lc(1, 2, 2, vec![(1, 2, 1.0)]),
                    lc(2, 2, 2, vec![(3, 2, 1.0)]),
                ],
                next_linear_constraint_id: 3,
                ..Default::default()
            },
            // slave already rigid-link slave in that DOF
            BoundaryData {
                rigid_links: vec![RigidLink {
                    master: 1,
                    slaves: vec![2],
                    dofs: [false, false, true, false, false, false],
                }],
                linear_constraints: vec![lc(1, 2, 2, vec![(3, 2, 1.0)])],
                next_linear_constraint_id: 2,
                ..Default::default()
            },
            // cycle through two constraints
            BoundaryData {
                linear_constraints: vec![
                    lc(1, 1, 2, vec![(2, 2, 1.0)]),
                    lc(2, 2, 2, vec![(1, 2, 1.0)]),
                ],
                next_linear_constraint_id: 3,
                ..Default::default()
            },
            // duplicate id
            BoundaryData {
                linear_constraints: vec![
                    lc(1, 2, 2, vec![(1, 2, 1.0)]),
                    lc(1, 3, 2, vec![(1, 2, 1.0)]),
                ],
                next_linear_constraint_id: 2,
                ..Default::default()
            },
        ];
        for (i, d) in bad.iter().enumerate() {
            assert!(
                d.validate(&nodes, &[], &[]).is_err(),
                "bad case {i} accepted"
            );
        }
        // Chain through a rigid slave is fine (term is rigid slave).
        let chain = BoundaryData {
            rigid_links: vec![RigidLink {
                master: 1,
                slaves: vec![2],
                dofs: [true; 6],
            }],
            linear_constraints: vec![lc(1, 3, 2, vec![(2, 2, 3.0)])],
            next_linear_constraint_id: 2,
            ..Default::default()
        };
        assert!(chain.validate(&nodes, &[], &[]).is_ok());
    }

    #[test]
    fn linear_constraint_remove_node_and_old_json() {
        let mut d = BoundaryData {
            linear_constraints: vec![
                lc(1, 2, 2, vec![(1, 2, 2.0)]),
                lc(2, 3, 2, vec![(1, 2, 1.0)]),
            ],
            next_linear_constraint_id: 3,
            ..Default::default()
        };
        // Deleting a term node deletes the whole constraint (the
        // equation must not silently lose a term).
        d.remove_node(1);
        assert!(d.linear_constraints.is_empty());
        // Old project JSON without the fields loads empty.
        let mut old: BoundaryData = serde_json::from_str("{}").unwrap();
        assert!(old.linear_constraints.is_empty());
        assert_eq!(old.alloc_linear_constraint_id(), 1);
        // Round-trip keeps ids and the allocator.
        let mut d2 = BoundaryData::default();
        let id = d2.alloc_linear_constraint_id();
        d2.linear_constraints.push(lc(id, 2, 0, vec![(1, 0, -1.5)]));
        let back: BoundaryData =
            serde_json::from_str(&serde_json::to_string(&d2).unwrap()).unwrap();
        assert_eq!(back, d2);
    }
}
