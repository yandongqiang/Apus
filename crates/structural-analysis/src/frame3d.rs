//! 3D frame element foundation — Euler–Bernoulli formulation.
//!
//! This module provides the element-level foundation for 3D frame analysis:
//! section/material parameters, element geometry with orientation, the 12×12
//! local elastic stiffness matrix, and the local-to-global coordinate
//! transformation.
//!
//! **No global assembly, solver, boundary conditions, load cases, or result
//! recovery is implemented here.** Those belong to later phases (134+).
//!
//! # Mathematical model
//!
//! A conventional linear-elastic 3D Euler–Bernoulli frame element with 6 DOF
//! per node: `[u, v, w, rx, ry, rz]` (3 translations + 3 rotations). The
//! element has 12 DOF total.
//!
//! The local stiffness combines four independent actions:
//!
//! - **Axial** (`EA/L`): 2×2 block coupling `u_i`, `u_j`.
//! - **Torsion** (`GJ/L`): 2×2 block coupling `rx_i`, `rx_j`.
//! - **Bending about local z** (`EIz`): couples `v` and `rz` (bending in the
//!   local x-y plane).
//! - **Bending about local y** (`EIy`): couples `w` and `ry` (bending in the
//!   local x-z plane).
//!
//! Shear deformation (Timoshenko) is **not** included. The formulation is
//! pure Euler–Bernoulli (thin beam, plane sections remain plane and
//! perpendicular to the axis).
//!
//! # Local DOF ordering
//!
//! ```text
//! [u_i, v_i, w_i, rx_i, ry_i, rz_i, u_j, v_j, w_j, rx_j, ry_j, rz_j]
//!    0    1    2     3     4     5    6    7    8     9    10    11
//! ```
//!
//! - `u` — axial displacement (along local x).
//! - `v` — transverse displacement along local y.
//! - `w` — transverse displacement along local z.
//! - `rx` — rotation about local x (torsion).
//! - `ry` — rotation about local y (bending in x-z plane).
//! - `rz` — rotation about local z (bending in x-y plane).
//!
//! # Local-axis convention
//!
//! 1. **Local x** runs from `node_i` to `node_j`: `x̂ = (p_j − p_i) / L`.
//! 2. A caller-provided **reference vector** `ref` defines the roll
//!    orientation. It must not be parallel (or nearly parallel) to the
//!    member axis.
//! 3. **Local z** = `(x̂ × ref) / |x̂ × ref|`.
//! 4. **Local y** = `ẑ × x̂`.
//!
//! The resulting `(x̂, ŷ, ẑ)` triple is right-handed and orthonormal.
//! The reference vector is typically global Z (or global Y for vertical
//! members), but any non-parallel vector is accepted.
//!
//! # Transformation convention
//!
//! The 12×12 transformation matrix `T` maps **global** element DOFs to
//! **local** element DOFs:
//!
//! ```text
//! u_local = T · u_global
//! ```
//!
//! `T` is block-diagonal with four copies of the 3×3 direction cosine matrix
//! `R` (rows = local axes in global coordinates). The global stiffness is
//! obtained by congruence:
//!
//! ```text
//! K_global = Tᵀ · K_local · T
//! ```
//!
//! # Stiffness matrix reference
//!
//! The local stiffness matrix follows the standard 3D Euler–Bernoulli frame
//! element formulation as given in:
//!
//! - Bathe, K.-J. *Finite Element Procedures*, 2nd ed. (2014), §5.6.
//! - Cook, R.D., Malkus, D.S., Plesha, M.E. *Concepts and Applications of
//!   Finite Element Analysis*, 4th ed. (2002), §4.3.
//! - Logan, D.L. *A First Course in the Finite Element Method*, 4th ed.
//!   (2007), §5.6.
//!
//! The sign convention for bending about y (x-z plane) has **opposite**
//! coupling signs compared to bending about z (x-y plane), because the
//! right-hand rule gives `θy = −dw/dx` whereas `θz = +dv/dx`.
//!
//! # Torsion constant semantics
//!
//! `J` is the **Saint-Venant torsional constant**, *not* the polar second
//! moment of area (`I_p = I_y + I_z`). For circular cross-sections they
//! coincide; for non-circular sections (I-sections, rectangles, etc.) `J`
//! differs significantly and must be obtained from a torsion analysis (e.g.
//! `WarpingProperties.j` in `section-properties`). Do not silently substitute
//! `I_p` for `J`.
//!
//! # Units
//!
//! All quantities use a consistent unit system supplied by the caller. No
//! implicit unit conversion is performed. Typical SI: `E`, `G` in Pa;
//! `A` in m²; `Iy`, `Iz`, `J` in m⁴; coordinates in m.
//!
//! # API invariants and validation (Phase 136)
//!
//! All structural types (`FrameSection3D`, `FrameElement3D`, `FrameNode3D`,
//! `FrameModel3D`) encapsulate their fields as **private**. External code
//! reads values through getter methods (`E()`, `G()`, `area()`, …) and
//! modifies them through validated setters (`set_E()`, `set_G()`, …) that
//! enforce the same constraints as the constructor. This prevents
//! post-construction mutation to NaN, infinity, or non-positive values.
//!
//! ## Numerical robustness
//!
//! - `local_stiffness` validates coordinate finiteness **before** computing
//!   the element length, so NaN coordinates cannot bypass the `L > 0` check
//!   (because `NaN <= 0.0` is `false` in IEEE 754).
//! - Element length and axis norms use `f64::hypot` for improved numerical
//!   stability against intermediate overflow/underflow.
//! - Every entry of the local stiffness matrix is checked for finiteness
//!   before returning.
//!
//! ## Constraint semantics
//!
//! `fix_dof` detects duplicate constraints on the same DOF:
//! - Re-fixing the same DOF to the **same** value is a no-op (idempotent).
//! - Re-fixing to a **different** value returns [`FemError::InvalidInput`].
//!
//! ## Solver-boundary re-validation
//!
//! `FrameAnalysisResult3D::from_model` re-validates all model data at the
//! solver boundary: node coordinates, nodal-load indices and values, fixed-DOF
//! indices and values, section parameters, and member-load equivalent forces.
//! This provides defense-in-depth against any future code path that might
//! bypass the encapsulated validation.

#![allow(non_snake_case)]

use crate::beam_fem::FemError;
use section_properties::fea::{
    SparseMatrix,
    solver::{SolverRegistry, SolverSelection},
};

// ---------------------------------------------------------------------------
// Section / material parameters
// ---------------------------------------------------------------------------

/// Section and material parameters for a 3D Euler–Bernoulli frame element.
///
/// Combines Young's modulus `E`, shear modulus `G`, and the four geometric
/// section properties needed for the 12×12 local stiffness: area `A`,
/// second moments `Iy` and `Iz`, and the Saint-Venant torsional constant `J`.
///
/// # Validation
///
/// All six scalars must be finite and strictly positive. The constructor
/// rejects zero, negative, NaN, or infinite values. Fields are private;
/// use the getter methods (`E()`, `G()`, `area()`, `iy()`, `iz()`, `j()`)
/// to read and the validated setters (`set_E()`, …) to modify.
///
/// # Euler–Bernoulli assumptions
///
/// This type does **not** include shear areas (`Ay`, `Az`); transverse shear
/// deformation is excluded. The formulation is pure Euler–Bernoulli (thin
/// beam theory). Timoshenko shear deformation is a future enhancement.
///
/// # Torsion constant
///
/// `j` is the Saint-Venant torsional constant, *not* the polar second moment
/// of area. For non-circular sections, use the value from a torsion analysis
/// (e.g. `WarpingProperties.j`).
#[derive(Debug, Clone, Copy)]
pub struct FrameSection3D {
    E: f64,
    G: f64,
    area: f64,
    iy: f64,
    iz: f64,
    j: f64,
    /// Effective shear areas `(Asy, Asz)` for shear along local y / z
    /// (Civil NX *Effective Shear Area*).  `0` = shear-rigid in that
    /// direction (Euler–Bernoulli), the default.
    shear: [f64; 2],
}

impl FrameSection3D {
    /// Create a validated 3D frame section.
    ///
    /// # Errors
    ///
    /// Returns [`FemError::InvalidInput`] if any parameter is non-finite or
    /// non-positive.
    pub fn new(E: f64, G: f64, area: f64, iy: f64, iz: f64, j: f64) -> Result<Self, FemError> {
        Self::validate_params(E, G, area, iy, iz, j)?;
        Ok(Self {
            E,
            G,
            area,
            iy,
            iz,
            j,
            shear: [0.0; 2],
        })
    }

    /// The same section with effective shear areas `asy` (shear along local
    /// y, bending about z) and `asz` (shear along local z, bending about
    /// y): Timoshenko beam in those directions.  `0` keeps a direction
    /// shear-rigid (Euler–Bernoulli), as Civil NX does for omitted areas.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] for a negative or non-finite area.
    pub fn with_shear_areas(mut self, asy: f64, asz: f64) -> Result<Self, FemError> {
        for (label, v) in [("shear area Asy", asy), ("shear area Asz", asz)] {
            if !v.is_finite() || v < 0.0 {
                return Err(FemError::InvalidInput(format!(
                    "{label} must be finite and ≥ 0, got {v}"
                )));
            }
        }
        self.shear = [asy, asz];
        Ok(self)
    }

    /// Effective shear areas `(Asy, Asz)` (`0` = shear-rigid).
    pub fn shear_areas(&self) -> [f64; 2] {
        self.shear
    }

    /// Does the section carry shear flexibility in any direction?
    pub fn shear_flexible(&self) -> bool {
        self.shear.iter().any(|a| *a > 0.0)
    }

    fn validate_params(
        E: f64,
        G: f64,
        area: f64,
        iy: f64,
        iz: f64,
        j: f64,
    ) -> Result<(), FemError> {
        for (label, val) in [
            ("Young's modulus E", E),
            ("shear modulus G", G),
            ("cross-sectional area A", area),
            ("second moment Iy", iy),
            ("second moment Iz", iz),
            ("torsional constant J", j),
        ] {
            if !val.is_finite() {
                return Err(FemError::InvalidInput(format!(
                    "{label} must be finite, got {val}"
                )));
            }
            if val <= 0.0 {
                return Err(FemError::InvalidInput(format!(
                    "{label} must be positive, got {val}"
                )));
            }
        }
        Ok(())
    }

    /// Re-validate all parameters (solver-boundary defense).
    pub(crate) fn validate(&self) -> Result<(), FemError> {
        Self::validate_params(self.E, self.G, self.area, self.iy, self.iz, self.j)
    }

    /// Young's modulus `E`.
    pub fn E(&self) -> f64 {
        self.E
    }
    /// Shear modulus `G`.
    pub fn G(&self) -> f64 {
        self.G
    }
    /// Cross-sectional area `A`.
    pub fn area(&self) -> f64 {
        self.area
    }
    /// Second moment of area about local y `Iy`.
    pub fn iy(&self) -> f64 {
        self.iy
    }
    /// Second moment of area about local z `Iz`.
    pub fn iz(&self) -> f64 {
        self.iz
    }
    /// Saint-Venant torsional constant `J`.
    pub fn j(&self) -> f64 {
        self.j
    }

    /// Set Young's modulus with validation.
    pub fn set_E(&mut self, E: f64) -> Result<(), FemError> {
        Self::validate_params(E, self.G, self.area, self.iy, self.iz, self.j)?;
        self.E = E;
        Ok(())
    }
    /// Set shear modulus with validation.
    pub fn set_G(&mut self, G: f64) -> Result<(), FemError> {
        Self::validate_params(self.E, G, self.area, self.iy, self.iz, self.j)?;
        self.G = G;
        Ok(())
    }
    /// Set cross-sectional area with validation.
    pub fn set_area(&mut self, area: f64) -> Result<(), FemError> {
        Self::validate_params(self.E, self.G, area, self.iy, self.iz, self.j)?;
        self.area = area;
        Ok(())
    }
    /// Set `Iy` with validation.
    pub fn set_iy(&mut self, iy: f64) -> Result<(), FemError> {
        Self::validate_params(self.E, self.G, self.area, iy, self.iz, self.j)?;
        self.iy = iy;
        Ok(())
    }
    /// Set `Iz` with validation.
    pub fn set_iz(&mut self, iz: f64) -> Result<(), FemError> {
        Self::validate_params(self.E, self.G, self.area, self.iy, iz, self.j)?;
        self.iz = iz;
        Ok(())
    }
    /// Set `J` with validation.
    pub fn set_j(&mut self, j: f64) -> Result<(), FemError> {
        Self::validate_params(self.E, self.G, self.area, self.iy, self.iz, j)?;
        self.j = j;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Element
// ---------------------------------------------------------------------------

/// Tolerance for detecting near-parallel orientation vectors.
///
/// The check is on `sin(angle)` between the member axis and the reference
/// vector, which is dimensionless and therefore scale-aware. A value of
/// `1e-8` corresponds to an angle of approximately `5.7 × 10⁻⁷` radians
/// (~0.00003°), well below any practically meaningful orientation.
const PARALLEL_TOL: f64 = 1e-8;

/// A 3D Euler–Bernoulli frame element (12 DOF).
///
/// Stores node indices, section/material parameters, and a reference vector
/// for local-axis orientation. Coordinates are supplied to methods (not
/// stored), following the same pattern as [`crate::beam_fem::BeamElement`]
/// and [`crate::truss3d::TrussElement3D`].
///
/// # Local axes
///
/// See the [module-level documentation](crate::frame3d) for the full
/// convention. In brief:
///
/// 1. Local x = `(p_j − p_i) / L`.
/// 2. Local z = `(x̂ × ref) / |x̂ × ref|`.
/// 3. Local y = `ẑ × x̂`.
///
/// The reference vector must not be parallel (or nearly parallel) to the
/// member axis.
///
/// Fields are private; use getter methods (`node_i()`, `node_j()`,
/// `section()`, `ref_vec()`, `releases()`) to read.
#[derive(Debug, Clone)]
pub struct FrameElement3D {
    node_i: usize,
    node_j: usize,
    section: FrameSection3D,
    ref_vec: [f64; 3],
    releases: EndReleases3D,
    /// Non-prismatic (tapered) data; `section` is then the i-end section.
    taper: Option<Taper3D>,
    /// Rigid end offsets (global vectors from node i / node j to the ends
    /// of the flexible part).  `[[0; 3]; 2]` = no offsets.
    offsets: [[f64; 3]; 2],
}

/// Rotational end fixity for one rotational DOF of a 3-D frame element
/// (B3a semi-rigid end releases).
///
/// * `Rigid` — the member end rotation equals the node rotation.
/// * `Pin` — no moment is transmitted (full release).
/// * `Spring(k)` — a rotational spring of stiffness `k` (N·m/rad, SI)
///   between the member end and the node; the transmitted moment is
///   `k·(θ_member − θ_node)`.  `k` must be finite and `> 0` at the model
///   layer; the solver treats a non-positive / non-finite value as a pin
///   rather than producing non-finite stiffness entries.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum EndFixity {
    #[default]
    Rigid,
    Pin,
    Spring(f64),
}

impl EndFixity {
    pub const fn is_rigid(self) -> bool {
        matches!(self, EndFixity::Rigid)
    }
    pub const fn is_pin(self) -> bool {
        matches!(self, EndFixity::Pin)
    }
    pub const fn is_spring(self) -> bool {
        matches!(self, EndFixity::Spring(_))
    }
    /// Spring stiffness (N·m/rad); 0 for Rigid/Pin and for invalid values.
    pub fn spring_stiffness(self) -> f64 {
        match self {
            EndFixity::Spring(k) if k.is_finite() && k > 0.0 => k,
            _ => 0.0,
        }
    }
    /// Whether this DOF enters the internal (condensed) set: Pin and
    /// Spring both do; Rigid stays a node DOF.
    pub const fn is_internal(self) -> bool {
        !self.is_rigid()
    }
    pub const fn from_bool(released: bool) -> Self {
        if released {
            EndFixity::Pin
        } else {
            EndFixity::Rigid
        }
    }
}

/// Rotational end releases / semi-rigid fixity for a 3-D frame element.
///
/// Only the six *rotational* element DOFs carry fixity (`rx, ry, rz` at
/// each end); translations always transfer force.  Pin and Spring DOFs
/// are applied by **static condensation** of the element local stiffness
/// (see [`FrameElement3D::stiffness_with_releases`]) before the
/// transformation to global coordinates, so the global system keeps
/// every node DOF.  With internal set `r`, spring diagonal `Ks` (0 at
/// pins) and `A = K_rr + Ks`, the condensed matrix is
/// `K_cc − K_cr·A⁻¹·K_rc` / `K_cr·A⁻¹·Ks` / `Ks − Ks·A⁻¹·Ks`, which
/// degenerates to the pin condensation at `Ks = 0` and to the rigid
/// stiffness as `Ks → ∞`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EndReleases3D {
    /// Fixity of rotation about local x (torsion) at `node_i`.
    pub start_rx: EndFixity,
    /// Fixity of rotation about local y at `node_i`.
    pub start_ry: EndFixity,
    /// Fixity of rotation about local z at `node_i`.
    pub start_rz: EndFixity,
    /// Fixity of rotation about local x (torsion) at `node_j`.
    pub end_rx: EndFixity,
    /// Fixity of rotation about local y at `node_j`.
    pub end_ry: EndFixity,
    /// Fixity of rotation about local z at `node_j`.
    pub end_rz: EndFixity,
}

impl EndReleases3D {
    /// No release — fully rigid member-end connections (default).
    pub const fn none() -> Self {
        Self {
            start_rx: EndFixity::Rigid,
            start_ry: EndFixity::Rigid,
            start_rz: EndFixity::Rigid,
            end_rx: EndFixity::Rigid,
            end_ry: EndFixity::Rigid,
            end_rz: EndFixity::Rigid,
        }
    }

    /// Pin `node_i`: release all three rotations at the start end.
    pub const fn start_pin() -> Self {
        Self {
            start_rx: EndFixity::Pin,
            start_ry: EndFixity::Pin,
            start_rz: EndFixity::Pin,
            ..Self::none()
        }
    }

    /// Pin `node_j`: release all three rotations at the end end.
    pub const fn end_pin() -> Self {
        Self {
            end_rx: EndFixity::Pin,
            end_ry: EndFixity::Pin,
            end_rz: EndFixity::Pin,
            ..Self::none()
        }
    }

    /// Pinned–pinned: release all three rotations at both ends.
    pub const fn both_pins() -> Self {
        Self {
            start_rx: EndFixity::Pin,
            start_ry: EndFixity::Pin,
            start_rz: EndFixity::Pin,
            end_rx: EndFixity::Pin,
            end_ry: EndFixity::Pin,
            end_rz: EndFixity::Pin,
        }
    }

    /// Whether every DOF is rigid (the default).  This is the *only*
    /// "empty" semantics: a Spring is never empty (B3a pitfall 3 — the
    /// buckling geometric-stiffness shortcut must not treat a
    /// semi-rigid end as rigid).
    pub const fn is_empty(self) -> bool {
        self.is_rigid()
    }

    pub const fn is_rigid(self) -> bool {
        self.start_rx.is_rigid()
            && self.start_ry.is_rigid()
            && self.start_rz.is_rigid()
            && self.end_rx.is_rigid()
            && self.end_ry.is_rigid()
            && self.end_rz.is_rigid()
    }

    pub const fn has_pin(self) -> bool {
        self.start_rx.is_pin()
            || self.start_ry.is_pin()
            || self.start_rz.is_pin()
            || self.end_rx.is_pin()
            || self.end_ry.is_pin()
            || self.end_rz.is_pin()
    }

    pub const fn has_spring(self) -> bool {
        self.start_rx.is_spring()
            || self.start_ry.is_spring()
            || self.start_rz.is_spring()
            || self.end_rx.is_spring()
            || self.end_ry.is_spring()
            || self.end_rz.is_spring()
    }

    /// All six DOFs pinned (truss-like).  A tiny spring is *not* a pin.
    pub const fn all_pinned(self) -> bool {
        self.start_rx.is_pin()
            && self.start_ry.is_pin()
            && self.start_rz.is_pin()
            && self.end_rx.is_pin()
            && self.end_ry.is_pin()
            && self.end_rz.is_pin()
    }

    /// The six fixities as `[rx_i, ry_i, rz_i, rx_j, ry_j, rz_j]`.
    pub const fn array(self) -> [EndFixity; 6] {
        [
            self.start_rx,
            self.start_ry,
            self.start_rz,
            self.end_rx,
            self.end_ry,
            self.end_rz,
        ]
    }

    /// Pin mask `[rx_i, ry_i, rz_i, rx_j, ry_j, rz_j]` (true = Pin only;
    /// Spring is false — callers that used the old bool array to mean
    /// "released" must decide explicitly).
    pub const fn pin_array(self) -> [bool; 6] {
        [
            self.start_rx.is_pin(),
            self.start_ry.is_pin(),
            self.start_rz.is_pin(),
            self.end_rx.is_pin(),
            self.end_ry.is_pin(),
            self.end_rz.is_pin(),
        ]
    }

    /// Rebuild from the fixity array form.
    pub const fn from_fixity_array(a: [EndFixity; 6]) -> Self {
        Self {
            start_rx: a[0],
            start_ry: a[1],
            start_rz: a[2],
            end_rx: a[3],
            end_ry: a[4],
            end_rz: a[5],
        }
    }

    /// Rebuild from the legacy bool array (`true` = Pin).
    pub const fn from_array(a: [bool; 6]) -> Self {
        Self::from_fixity_array([
            EndFixity::from_bool(a[0]),
            EndFixity::from_bool(a[1]),
            EndFixity::from_bool(a[2]),
            EndFixity::from_bool(a[3]),
            EndFixity::from_bool(a[4]),
            EndFixity::from_bool(a[5]),
        ])
    }

    /// Local DOF indices (12-DOF ordering) in the internal set
    /// (Pin + Spring): subset of `3, 4, 5, 9, 10, 11`, with the spring
    /// stiffness at each (0 for pins).
    fn internal_dofs(self) -> Vec<(usize, f64)> {
        let mut r = Vec::new();
        for (k, f) in self.array().into_iter().enumerate() {
            if f.is_internal() {
                r.push((
                    if k < 3 { 3 + k } else { 9 + (k - 3) },
                    f.spring_stiffness(),
                ));
            }
        }
        r
    }

    /// Local DOF indices that are pins (moment exactly zero).
    fn pinned_dofs(self) -> Vec<usize> {
        let mut r = Vec::new();
        for (k, f) in self.array().into_iter().enumerate() {
            if f.is_pin() {
                r.push(if k < 3 { 3 + k } else { 9 + (k - 3) });
            }
        }
        r
    }
}

// ---------------------------------------------------------------------------

impl FrameElement3D {
    /// Create a 3D frame element with rigid end connections (no releases).
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidModel`] if `node_i == node_j`.
    /// [`FemError::InvalidInput`] if `ref_vec` contains non-finite values or
    /// is a zero vector.
    pub fn new(
        node_i: usize,
        node_j: usize,
        section: FrameSection3D,
        ref_vec: [f64; 3],
    ) -> Result<Self, FemError> {
        Self::with_releases(node_i, node_j, section, ref_vec, EndReleases3D::none())
    }

    /// Create a 3D frame element with the given rotational end releases.
    ///
    /// See [`EndReleases3D`] for the release semantics; the releases are
    /// applied by static condensation inside every stiffness / load routine.
    pub fn with_releases(
        node_i: usize,
        node_j: usize,
        section: FrameSection3D,
        ref_vec: [f64; 3],
        releases: EndReleases3D,
    ) -> Result<Self, FemError> {
        if node_i == node_j {
            return Err(FemError::InvalidModel(
                "frame element cannot have same start and end node".to_string(),
            ));
        }
        if !ref_vec[0].is_finite() || !ref_vec[1].is_finite() || !ref_vec[2].is_finite() {
            return Err(FemError::InvalidInput(format!(
                "ref_vec must be finite, got [{}, {}, {}]",
                ref_vec[0], ref_vec[1], ref_vec[2]
            )));
        }
        let ref_norm = ref_vec[0].hypot(ref_vec[1]).hypot(ref_vec[2]);
        if ref_norm == 0.0 {
            return Err(FemError::InvalidInput(
                "ref_vec must be nonzero".to_string(),
            ));
        }
        Ok(Self {
            node_i,
            node_j,
            section,
            ref_vec,
            releases,
            taper: None,
            offsets: [[0.0; 3]; 2],
        })
    }

    /// Start node index.
    pub fn node_i(&self) -> usize {
        self.node_i
    }
    /// End node index.
    pub fn node_j(&self) -> usize {
        self.node_j
    }
    /// Section parameters.
    pub fn section(&self) -> &FrameSection3D {
        &self.section
    }
    /// Reference vector (orientation).
    pub fn ref_vec(&self) -> [f64; 3] {
        self.ref_vec
    }
    /// Rotational end releases (default: none — rigid connection).
    pub fn releases(&self) -> EndReleases3D {
        self.releases
    }
    /// Replace the rotational end releases.
    pub fn set_releases(&mut self, releases: EndReleases3D) {
        self.releases = releases;
    }

    /// Element length from node coordinates.
    pub fn length(&self, pi: (f64, f64, f64), pj: (f64, f64, f64)) -> f64 {
        let dx = pj.0 - pi.0;
        let dy = pj.1 - pi.1;
        let dz = pj.2 - pi.2;
        dx.hypot(dy).hypot(dz)
    }

    /// Compute the orthonormal local-axis triple `(x_hat, y_hat, z_hat)`.
    ///
    /// Each axis is a unit vector in global coordinates. The triple is
    /// right-handed: `x̂ × ŷ = ẑ`.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] if any coordinate is non-finite.
    /// [`FemError::ZeroLengthMember`] if the element has zero length.
    /// [`FemError::InvalidInput`] if the reference vector is parallel (or
    /// nearly parallel) to the member axis.
    #[allow(clippy::type_complexity)]
    pub fn local_axes(
        &self,
        pi: (f64, f64, f64),
        pj: (f64, f64, f64),
    ) -> Result<([f64; 3], [f64; 3], [f64; 3]), FemError> {
        if !pi.0.is_finite() || !pi.1.is_finite() || !pi.2.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "node i coordinates must be finite, got ({}, {}, {})",
                pi.0, pi.1, pi.2
            )));
        }
        if !pj.0.is_finite() || !pj.1.is_finite() || !pj.2.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "node j coordinates must be finite, got ({}, {}, {})",
                pj.0, pj.1, pj.2
            )));
        }

        let L = self.length(pi, pj);
        if L <= 0.0 {
            return Err(FemError::ZeroLengthMember(format!(
                "element from ({}, {}, {}) to ({}, {}, {}) has zero length",
                pi.0, pi.1, pi.2, pj.0, pj.1, pj.2
            )));
        }

        // Local x-axis
        let x_hat = [(pj.0 - pi.0) / L, (pj.1 - pi.1) / L, (pj.2 - pi.2) / L];

        // Cross product x_hat × ref
        let cross = [
            x_hat[1] * self.ref_vec[2] - x_hat[2] * self.ref_vec[1],
            x_hat[2] * self.ref_vec[0] - x_hat[0] * self.ref_vec[2],
            x_hat[0] * self.ref_vec[1] - x_hat[1] * self.ref_vec[0],
        ];
        let cross_norm = cross[0].hypot(cross[1]).hypot(cross[2]);

        let ref_norm = self.ref_vec[0]
            .hypot(self.ref_vec[1])
            .hypot(self.ref_vec[2]);

        // sin(angle) between x_hat and ref
        let sin_angle = cross_norm / ref_norm;
        if sin_angle < PARALLEL_TOL {
            return Err(FemError::InvalidInput(format!(
                "ref_vec is parallel (or nearly parallel) to member axis; \
                 sin(angle) = {sin_angle:.3e} < tolerance {PARALLEL_TOL:.3e}"
            )));
        }

        // Local z-axis
        let z_hat = [
            cross[0] / cross_norm,
            cross[1] / cross_norm,
            cross[2] / cross_norm,
        ];

        // Local y-axis = z_hat × x_hat
        let y_hat = [
            z_hat[1] * x_hat[2] - z_hat[2] * x_hat[1],
            z_hat[2] * x_hat[0] - z_hat[0] * x_hat[2],
            z_hat[0] * x_hat[1] - z_hat[1] * x_hat[0],
        ];

        Ok((x_hat, y_hat, z_hat))
    }

    /// Compute the 12×12 local stiffness matrix in local coordinates.
    ///
    /// Local DOF ordering: `[u_i, v_i, w_i, rx_i, ry_i, rz_i,
    /// u_j, v_j, w_j, rx_j, ry_j, rz_j]`.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] if any coordinate is non-finite.
    /// [`FemError::ZeroLengthMember`] if the element has zero length.
    /// [`FemError::InvalidInput`] if the reference vector is parallel to the
    /// member axis.
    pub fn local_stiffness(
        &self,
        pi: (f64, f64, f64),
        pj: (f64, f64, f64),
    ) -> Result<[[f64; 12]; 12], FemError> {
        if !pi.0.is_finite() || !pi.1.is_finite() || !pi.2.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "node i coordinates must be finite, got ({}, {}, {})",
                pi.0, pi.1, pi.2
            )));
        }
        if !pj.0.is_finite() || !pj.1.is_finite() || !pj.2.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "node j coordinates must be finite, got ({}, {}, {})",
                pj.0, pj.1, pj.2
            )));
        }

        let L = self.length(pi, pj);
        if L <= 0.0 {
            return Err(FemError::ZeroLengthMember(format!(
                "element from ({}, {}, {}) to ({}, {}, {}) has zero length",
                pi.0, pi.1, pi.2, pj.0, pj.1, pj.2
            )));
        }

        if let Some(taper) = self.taper {
            return tapered_local_stiffness(&self.section, &taper, L);
        }
        if self.section.shear_flexible() {
            // Timoshenko: exact stiffness from the integrated cantilever
            // flexibility (bending + shear), as for tapered members.
            return tapered_local_stiffness(&self.section, &Taper3D::prismatic(self.section), L);
        }

        let E = self.section.E;
        let G = self.section.G;
        let A = self.section.area;
        let Iy = self.section.iy;
        let Iz = self.section.iz;
        let J = self.section.j;

        let EA_L = E * A / L;
        let GJ_L = G * J / L;

        let EIy_L3 = E * Iy / L.powi(3);
        let EIy_L2 = E * Iy / L.powi(2);
        let EIy_L = E * Iy / L;

        let EIz_L3 = E * Iz / L.powi(3);
        let EIz_L2 = E * Iz / L.powi(2);
        let EIz_L = E * Iz / L;

        let mut k = [[0.0f64; 12]; 12];

        // --- Axial (EA/L): DOFs 0, 6 ---
        k[0][0] = EA_L;
        k[0][6] = -EA_L;
        k[6][0] = -EA_L;
        k[6][6] = EA_L;

        // --- Torsion (GJ/L): DOFs 3, 9 ---
        k[3][3] = GJ_L;
        k[3][9] = -GJ_L;
        k[9][3] = -GJ_L;
        k[9][9] = GJ_L;

        // --- Bending about local z (Iz, x-y plane): DOFs 1, 5, 7, 11 ---
        // Same signs as 2D beam (theta_z = +dv/dx)
        k[1][1] = 12.0 * EIz_L3;
        k[1][5] = 6.0 * EIz_L2;
        k[1][7] = -12.0 * EIz_L3;
        k[1][11] = 6.0 * EIz_L2;

        k[5][1] = 6.0 * EIz_L2;
        k[5][5] = 4.0 * EIz_L;
        k[5][7] = -6.0 * EIz_L2;
        k[5][11] = 2.0 * EIz_L;

        k[7][1] = -12.0 * EIz_L3;
        k[7][5] = -6.0 * EIz_L2;
        k[7][7] = 12.0 * EIz_L3;
        k[7][11] = -6.0 * EIz_L2;

        k[11][1] = 6.0 * EIz_L2;
        k[11][5] = 2.0 * EIz_L;
        k[11][7] = -6.0 * EIz_L2;
        k[11][11] = 4.0 * EIz_L;

        // --- Bending about local y (Iy, x-z plane): DOFs 2, 4, 8, 10 ---
        // Opposite coupling signs (theta_y = -dw/dx by right-hand rule)
        k[2][2] = 12.0 * EIy_L3;
        k[2][4] = -6.0 * EIy_L2;
        k[2][8] = -12.0 * EIy_L3;
        k[2][10] = -6.0 * EIy_L2;

        k[4][2] = -6.0 * EIy_L2;
        k[4][4] = 4.0 * EIy_L;
        k[4][8] = 6.0 * EIy_L2;
        k[4][10] = 2.0 * EIy_L;

        k[8][2] = -12.0 * EIy_L3;
        k[8][4] = 6.0 * EIy_L2;
        k[8][8] = 12.0 * EIy_L3;
        k[8][10] = 6.0 * EIy_L2;

        k[10][2] = -6.0 * EIy_L2;
        k[10][4] = 2.0 * EIy_L;
        k[10][8] = 6.0 * EIy_L2;
        k[10][10] = 4.0 * EIy_L;

        for i in 0..12 {
            for j in 0..12 {
                if !k[i][j].is_finite() {
                    return Err(FemError::InvalidInput(format!(
                        "stiffness matrix entry [{i}][{j}] is non-finite: {} \
                         (E={E}, G={G}, A={A}, Iy={Iy}, Iz={Iz}, J={J}, L={L})",
                        k[i][j]
                    )));
                }
            }
        }

        Ok(k)
    }

    // ── End releases / semi-rigid fixity (static condensation) ──────

    /// Inverse of `A = K_rr + diag(Ks)` over the internal DOFs, or
    /// `None` when every DOF is rigid.
    fn internal_inverse(&self, k: &[[f64; 12]; 12]) -> Option<(Vec<(usize, f64)>, Vec<Vec<f64>>)> {
        let internal = self.releases.internal_dofs();
        if internal.is_empty() {
            return None;
        }
        let n = internal.len();
        let mut a = vec![vec![0.0; n]; n];
        for (i, &(di, ks)) in internal.iter().enumerate() {
            for (j, &(dj, _)) in internal.iter().enumerate() {
                a[i][j] = k[di][dj];
            }
            a[i][i] += ks;
        }
        // A released-rotation block of a 3-D frame element is positive
        // definite for any physically valid section (EI > 0, GJ > 0)
        // and Ks >= 0 only helps, so failure means a degenerate
        // section; zeros surface as non-finite / singular downstream.
        let inv = invert_dense(&a).unwrap_or_else(|| vec![vec![0.0; n]; n]);
        Some((internal, inv))
    }

    /// Static-condense the internal (Pin/Spring) local DOFs out of a
    /// 12×12 matrix, keeping the node rotations as external DOFs.
    ///
    /// With retained `c`, internal `r`, spring diagonal `Ks` (0 at
    /// pins) and `A = K_rr + Ks`:
    /// `K_cc' = K_cc − K_cr·A⁻¹·K_rc`, `K_cr' = K_cr·A⁻¹·Ks`,
    /// `K_rr' = Ks − Ks·A⁻¹·Ks`.  At `Ks = 0` this is the classic pin
    /// condensation (released rows/columns zero); as `Ks → ∞` it tends
    /// to the rigid matrix.  Returns `k` unchanged when all rigid.
    /// The same formula condenses `K + K_G` jointly (springs carry no
    /// geometric stiffness), which the buckling difference
    /// `cond(K+K_G) − cond(K)` relies on.
    pub(crate) fn condense_matrix(&self, k: [[f64; 12]; 12]) -> [[f64; 12]; 12] {
        let Some((internal, a_inv)) = self.internal_inverse(&k) else {
            return k;
        };
        let n = internal.len();
        let mut is_internal = [false; 12];
        for &(d, _) in &internal {
            is_internal[d] = true;
        }
        // B = A⁻¹·K_rc  (n × 12) and C = A⁻¹·Ks (n × n, column-scaled).
        let mut b = vec![[0.0f64; 12]; n];
        for i in 0..n {
            for col in 0..12 {
                let mut sum = 0.0;
                for j in 0..n {
                    sum += a_inv[i][j] * k[internal[j].0][col];
                }
                b[i][col] = sum;
            }
        }
        let mut result = [[0.0f64; 12]; 12];
        for row in 0..12 {
            for col in 0..12 {
                if !is_internal[row] && !is_internal[col] {
                    // K_cc − K_cr·B_c
                    let mut sum = 0.0;
                    for j in 0..n {
                        sum += k[row][internal[j].0] * b[j][col];
                    }
                    result[row][col] = k[row][col] - sum;
                } else if !is_internal[row] {
                    // K_cr·A⁻¹·Ks : only the spring column survives.
                    let (dcol, ks) = internal
                        .iter()
                        .find(|&&(d, _)| d == col)
                        .copied()
                        .unwrap_or((col, 0.0));
                    let _ = dcol;
                    let mut sum = 0.0;
                    for i in 0..n {
                        for j in 0..n {
                            if internal[j].0 == col {
                                sum += k[row][internal[i].0] * a_inv[i][j] * ks;
                            }
                        }
                    }
                    result[row][col] = sum;
                } else if !is_internal[col] {
                    // Symmetric of K_cr'.
                    let ks = internal
                        .iter()
                        .find(|&&(d, _)| d == row)
                        .map(|&(_, ks)| ks)
                        .unwrap_or(0.0);
                    let mut sum = 0.0;
                    for i in 0..n {
                        for j in 0..n {
                            if internal[i].0 == row {
                                sum += ks * a_inv[i][j] * k[internal[j].0][col];
                            }
                        }
                    }
                    result[row][col] = sum;
                } else {
                    // Ks − Ks·A⁻¹·Ks
                    let ks_row = internal
                        .iter()
                        .find(|&&(d, _)| d == row)
                        .map(|&(_, ks)| ks)
                        .unwrap_or(0.0);
                    let ks_col = internal
                        .iter()
                        .find(|&&(d, _)| d == col)
                        .map(|&(_, ks)| ks)
                        .unwrap_or(0.0);
                    let mut sum = 0.0;
                    for i in 0..n {
                        for j in 0..n {
                            if internal[i].0 == row && internal[j].0 == col {
                                sum += ks_row * a_inv[i][j] * ks_col;
                            }
                        }
                    }
                    result[row][col] = (if row == col { ks_row } else { 0.0 }) - sum;
                }
            }
        }
        result
    }

    /// Static-condense a 12-element local equivalent-load vector.
    ///
    /// `f_c' = f_c − K_cr·A⁻¹·f_r`, `f_r' = Ks·A⁻¹·f_r` with
    /// `A = K_rr + Ks`.  At `Ks = 0` the released entries vanish (pin);
    /// a spring end keeps its share `Ks·A⁻¹·f_r` so end-force recovery
    /// `K_eff·u − f'` yields the spring moment.  `k_local` is the
    /// **un-condensed** local stiffness.
    pub fn condense_equivalent_loads(&self, f: [f64; 12], k_local: &[[f64; 12]; 12]) -> [f64; 12] {
        let Some((internal, a_inv)) = self.internal_inverse(k_local) else {
            return f;
        };
        let n = internal.len();
        // x = A⁻¹ · f_r
        let mut x = vec![0.0; n];
        for i in 0..n {
            let mut sum = 0.0;
            for j in 0..n {
                sum += a_inv[i][j] * f[internal[j].0];
            }
            x[i] = sum;
        }
        let mut is_internal = [false; 12];
        for &(d, _) in &internal {
            is_internal[d] = true;
        }
        let mut out = [0.0f64; 12];
        for a in 0..12 {
            if is_internal[a] {
                let (idx, ks) = internal
                    .iter()
                    .enumerate()
                    .find(|&(_, &(d, _))| d == a)
                    .map(|(i, &(_, ks))| (i, ks))
                    .unwrap_or((0, 0.0));
                out[a] = ks * x[idx];
            } else {
                let mut correction = 0.0;
                for (j, &(d, _)) in internal.iter().enumerate() {
                    correction += k_local[a][d] * x[j];
                }
                out[a] = f[a] - correction;
            }
        }
        out
    }

    /// Zero the **pin** entries of a local end-force vector.
    ///
    /// A hinge transmits no moment, so its end force is exactly zero.
    /// A spring end transmits the spring moment, which the condensed
    /// recovery already produces — it must **not** be masked (B3a
    /// pitfall 1: masking non-rigid ends would silently zero every
    /// semi-rigid design moment).
    pub fn mask_released_end_forces(&self, mut f: [f64; 12]) -> [f64; 12] {
        for dof in self.releases.pinned_dofs() {
            f[dof] = 0.0;
        }
        f
    }

    /// Local stiffness **with the element's end releases applied**.
    ///
    /// Identical to [`local_stiffness`](Self::local_stiffness) when nothing
    /// is released.
    pub fn stiffness_with_releases(
        &self,
        pi: (f64, f64, f64),
        pj: (f64, f64, f64),
    ) -> Result<[[f64; 12]; 12], FemError> {
        let k = self.local_stiffness(pi, pj)?;
        Ok(self.condense_matrix(k))
    }

    /// Compute the 12×12 coordinate transformation matrix `T`.
    ///
    /// Maps **global** element DOFs to **local** element DOFs:
    /// `u_local = T · u_global`.
    ///
    /// `T` is block-diagonal with four copies of the 3×3 direction cosine
    /// matrix `R` (rows = local axes in global coordinates). Translations
    /// and rotations transform identically (both are 3D vectors).
    ///
    /// # Errors
    ///
    /// Same as [`local_axes`](Self::local_axes).
    pub fn transformation_matrix(
        &self,
        pi: (f64, f64, f64),
        pj: (f64, f64, f64),
    ) -> Result<[[f64; 12]; 12], FemError> {
        let (x_hat, y_hat, z_hat) = self.local_axes(pi, pj)?;

        // Direction cosine matrix R: rows = local axes in global coordinates
        // R = [ x_hat ]
        //     [ y_hat ]
        //     [ z_hat ]
        let R = [
            [x_hat[0], x_hat[1], x_hat[2]],
            [y_hat[0], y_hat[1], y_hat[2]],
            [z_hat[0], z_hat[1], z_hat[2]],
        ];

        let mut T = [[0.0f64; 12]; 12];

        // Block-diagonal: four copies of R for (trans_i, rot_i, trans_j, rot_j)
        for block in 0..4 {
            let off = block * 3;
            for i in 0..3 {
                for j in 0..3 {
                    T[off + i][off + j] = R[i][j];
                }
            }
        }

        Ok(T)
    }

    /// Compute the 12×12 element stiffness matrix in **global** coordinates,
    /// with the element's end releases applied.
    ///
    /// `K_global = Tᵀ · K_condensed · T`, with the DOF order
    /// `[ux_i, uy_i, uz_i, rx_i, ry_i, rz_i, ux_j, uy_j, uz_j, rx_j, ry_j, rz_j]`
    /// (global axes).  Identical to the un-released `Tᵀ·K_local·T` when the
    /// element has no releases.
    ///
    /// # Errors
    ///
    /// Same as [`local_stiffness`](Self::local_stiffness).
    pub fn global_stiffness(
        &self,
        pi: (f64, f64, f64),
        pj: (f64, f64, f64),
    ) -> Result<[[f64; 12]; 12], FemError> {
        let k_local = self.stiffness_with_releases(pi, pj)?;
        let T = self.transformation_matrix(pi, pj)?;

        // K_global = T^T * K_local * T
        let mut k_global = [[0.0f64; 12]; 12];
        for i in 0..12 {
            for j in 0..12 {
                let mut sum = 0.0;
                for k in 0..12 {
                    for l in 0..12 {
                        sum += T[k][i] * k_local[k][l] * T[l][j];
                    }
                }
                k_global[i][j] = sum;
            }
        }

        Ok(k_global)
    }
}

// ---------------------------------------------------------------------------
// DOF enum
// ---------------------------------------------------------------------------

/// A degree of freedom of a 3D frame node.
///
/// 3D frame nodes have 6 DOF: `Ux`, `Uy`, `Uz` (translations) and `Rx`,
/// `Ry`, `Rz` (rotations).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dof3D {
    /// Translation along global X.
    Ux,
    /// Translation along global Y.
    Uy,
    /// Translation along global Z.
    Uz,
    /// Rotation about global X.
    Rx,
    /// Rotation about global Y.
    Ry,
    /// Rotation about global Z.
    Rz,
}

impl Dof3D {
    /// All DOFs in canonical order `[Ux, Uy, Uz, Rx, Ry, Rz]`.
    pub const ALL: [Dof3D; 6] = [
        Dof3D::Ux,
        Dof3D::Uy,
        Dof3D::Uz,
        Dof3D::Rx,
        Dof3D::Ry,
        Dof3D::Rz,
    ];

    /// Raw index: `Ux → 0`, `Uy → 1`, …, `Rz → 5`.
    pub const fn index(self) -> usize {
        match self {
            Dof3D::Ux => 0,
            Dof3D::Uy => 1,
            Dof3D::Uz => 2,
            Dof3D::Rx => 3,
            Dof3D::Ry => 4,
            Dof3D::Rz => 5,
        }
    }

    /// Human-readable name (`"ux"`, …, `"rz"`).
    pub const fn name(self) -> &'static str {
        match self {
            Dof3D::Ux => "ux",
            Dof3D::Uy => "uy",
            Dof3D::Uz => "uz",
            Dof3D::Rx => "rx",
            Dof3D::Ry => "ry",
            Dof3D::Rz => "rz",
        }
    }
}

// ---------------------------------------------------------------------------
// Member loads
// ---------------------------------------------------------------------------

/// A distributed member load for a 3D frame element.
///
/// All intensities are in **local** member coordinates. Positive intensity
/// follows the positive local axis direction.
///
/// # Sign conventions
///
/// - **Axial** (`q_x`): positive in local +x.
/// - **Transverse y** (`q_y`): positive in local +y. Bending about local z
///   with `θ_z = +dv/dx`. Consistent moments: `+qL²/12` at i, `−qL²/12` at j.
/// - **Transverse z** (`q_z`): positive in local +z. Bending about local y
///   with `θ_y = −dw/dx`. Consistent moments: `−qL²/12` at i, `+qL²/12` at j
///   (signs flipped relative to `q_y` due to the right-hand rule).
///
/// For linearly varying loads, `q_i` is the intensity at node i (x=0) and
/// `q_j` at node j (x=L).
#[derive(Debug, Clone, Copy)]
pub enum FrameMemberLoad {
    /// Uniform distributed force along local x (axial). `q_x` in N/m.
    UniformAxial {
        /// Member index.
        member_idx: usize,
        /// Force per unit length (N/m), positive in local +x.
        q_x: f64,
    },
    /// Uniform distributed force along local y. `q_y` in N/m.
    UniformY {
        /// Member index.
        member_idx: usize,
        /// Force per unit length (N/m), positive in local +y.
        q_y: f64,
    },
    /// Uniform distributed force along local z. `q_z` in N/m.
    UniformZ {
        /// Member index.
        member_idx: usize,
        /// Force per unit length (N/m), positive in local +z.
        q_z: f64,
    },
    /// Linearly varying distributed force along local y.
    /// `q_i` at node i (x=0), `q_j` at node j (x=L). N/m.
    LinearY {
        /// Member index.
        member_idx: usize,
        /// Intensity at node i (N/m).
        q_i: f64,
        /// Intensity at node j (N/m).
        q_j: f64,
    },
    /// Linearly varying distributed force along local z.
    /// `q_i` at node i (x=0), `q_j` at node j (x=L). N/m.
    LinearZ {
        /// Member index.
        member_idx: usize,
        /// Intensity at node i (N/m).
        q_i: f64,
        /// Intensity at node j (N/m).
        q_j: f64,
    },
    /// Concentrated force at an arbitrary position along a member.
    ///
    /// `xi` is the nondimensional position ∈ [0, 1]: `xi = 0` at node i,
    /// `xi = 1` at node j.  `f_x`, `f_y`, `f_z` are force components in
    /// **local** coordinates (N).  Positive values act in the positive
    /// local axis direction.
    PointLoad {
        /// Member index.
        member_idx: usize,
        /// Nondimensional position along the member (0 = node i, 1 = node j).
        xi: f64,
        /// Local axial force component (N), positive in local +x.
        f_x: f64,
        /// Local transverse force component (N), positive in local +y.
        f_y: f64,
        /// Local transverse force component (N), positive in local +z.
        f_z: f64,
    },
    /// Partial-span trapezoidal distributed force (Civil NX *Beam Loads*,
    /// trapezoidal / partial).  Acts along local axis `dir` (0 = x, 1 = y,
    /// 2 = z) between `xi1 < xi2` (nondimensional), varying linearly from
    /// `q1` at `xi1` to `q2` at `xi2` (N/m).
    Trapezoid {
        /// Member index.
        member_idx: usize,
        /// Local direction: 0 = x, 1 = y, 2 = z.
        dir: usize,
        /// Start position (0..1).
        xi1: f64,
        /// End position (0..1), `> xi1`.
        xi2: f64,
        /// Intensity at `xi1` (N/m).
        q1: f64,
        /// Intensity at `xi2` (N/m).
        q2: f64,
    },
    /// Concentrated moment at an arbitrary position along a member
    /// (L2 *Element Beam Loads*, moment type).  `m_x`, `m_y`, `m_z` are
    /// moment components in **local** coordinates (N·m), positive about
    /// the positive local axes.
    PointMoment {
        /// Member index.
        member_idx: usize,
        /// Nondimensional position along the member (0 = node i, 1 = node j).
        xi: f64,
        /// Local torsional moment component (N·m).
        m_x: f64,
        /// Local bending moment component about y (N·m).
        m_y: f64,
        /// Local bending moment component about z (N·m).
        m_z: f64,
    },
    /// Partial-span trapezoidal distributed moment (L2): intensity
    /// (N·m/m) about local axis `dir` (0 = x, 1 = y, 2 = z) between
    /// `xi1 < xi2`, varying linearly from `m1` at `xi1` to `m2` at `xi2`.
    MomentTrapezoid {
        /// Member index.
        member_idx: usize,
        /// Local axis the moment acts about: 0 = x, 1 = y, 2 = z.
        dir: usize,
        /// Start position (0..1).
        xi1: f64,
        /// End position (0..1), `> xi1`.
        xi2: f64,
        /// Intensity at `xi1` (N·m/m).
        m1: f64,
        /// Intensity at `xi2` (N·m/m).
        m2: f64,
    },
    /// Imposed (thermal) initial strain, uniform along the member:
    /// axial strain `strain` (e.g. `α·ΔT`) and curvatures `curv_z = dθz/dx`
    /// (bending in the x–y plane, `θz = +dv/dx`) and `curv_y = dθy/dx`
    /// (x–z plane, `θy = −dw/dx`) a free member would take.
    ///
    /// For a linear temperature difference `ΔT_y = T(+y face) − T(−y face)`
    /// over the depth `h_y`, `curv_z = −α·ΔT_y/h_y`; for `ΔT_z` over `h_z`,
    /// `curv_y = +α·ΔT_z/h_z`.
    Thermal {
        /// Member index.
        member_idx: usize,
        /// Free axial strain (positive = elongation).
        strain: f64,
        /// Free curvature about local z (`dθz/dx`, 1/m).
        curv_z: f64,
        /// Free curvature about local y (`dθy/dx`, 1/m).
        curv_y: f64,
    },
}

impl FrameMemberLoad {
    /// Return the member index referenced by this load.
    pub fn member_idx(&self) -> usize {
        match *self {
            FrameMemberLoad::UniformAxial { member_idx, .. }
            | FrameMemberLoad::UniformY { member_idx, .. }
            | FrameMemberLoad::UniformZ { member_idx, .. }
            | FrameMemberLoad::LinearY { member_idx, .. }
            | FrameMemberLoad::LinearZ { member_idx, .. }
            | FrameMemberLoad::PointLoad { member_idx, .. }
            | FrameMemberLoad::Trapezoid { member_idx, .. }
            | FrameMemberLoad::PointMoment { member_idx, .. }
            | FrameMemberLoad::MomentTrapezoid { member_idx, .. }
            | FrameMemberLoad::Thermal { member_idx, .. } => member_idx,
        }
    }

    /// Compute the 12-component equivalent nodal load vector in **local**
    /// coordinates.
    ///
    /// Derived from the Euler–Bernoulli consistent load formulation
    /// (shape-function integration). For uniform loads the familiar
    /// `qL/2` force and `qL²/12` moment coefficients appear. For linearly
    /// varying loads the exact consistent vector is used (no averaging).
    ///
    /// # Bending sign conventions
    ///
    /// - **Bending about z** (local y load): `θ_z = +dv/dx`, moments
    ///   `+qL²/12` at i, `−qL²/12` at j.
    /// - **Bending about y** (local z load): `θ_y = −dw/dx`, moments
    ///   `−qL²/12` at i, `+qL²/12` at j.
    pub fn equivalent_nodal_loads_local(&self, L: f64) -> [f64; 12] {
        let mut f = [0.0f64; 12];
        match *self {
            FrameMemberLoad::UniformAxial { q_x, .. } => {
                f[0] = q_x * L / 2.0;
                f[6] = q_x * L / 2.0;
            }
            FrameMemberLoad::UniformY { q_y, .. } => {
                f[1] = q_y * L / 2.0;
                f[5] = q_y * L * L / 12.0;
                f[7] = q_y * L / 2.0;
                f[11] = -q_y * L * L / 12.0;
            }
            FrameMemberLoad::UniformZ { q_z, .. } => {
                f[2] = q_z * L / 2.0;
                f[4] = -q_z * L * L / 12.0;
                f[8] = q_z * L / 2.0;
                f[10] = q_z * L * L / 12.0;
            }
            FrameMemberLoad::LinearY { q_i, q_j, .. } => {
                f[1] = L * (7.0 * q_i + 3.0 * q_j) / 20.0;
                f[5] = L * L * (3.0 * q_i + 2.0 * q_j) / 60.0;
                f[7] = L * (3.0 * q_i + 7.0 * q_j) / 20.0;
                f[11] = -L * L * (2.0 * q_i + 3.0 * q_j) / 60.0;
            }
            FrameMemberLoad::LinearZ { q_i, q_j, .. } => {
                f[2] = L * (7.0 * q_i + 3.0 * q_j) / 20.0;
                f[4] = -L * L * (3.0 * q_i + 2.0 * q_j) / 60.0;
                f[8] = L * (3.0 * q_i + 7.0 * q_j) / 20.0;
                f[10] = L * L * (2.0 * q_i + 3.0 * q_j) / 60.0;
            }
            FrameMemberLoad::PointLoad {
                xi, f_x, f_y, f_z, ..
            } => {
                let xi2 = xi * xi;
                let xi3 = xi2 * xi;
                let one_minus_xi = 1.0 - xi;

                let n1 = 1.0 - 3.0 * xi2 + 2.0 * xi3;
                let n2 = L * xi * one_minus_xi * one_minus_xi;
                let n3 = xi2 * (3.0 - 2.0 * xi);
                let n4 = -L * xi2 * one_minus_xi;

                if f_x != 0.0 {
                    f[0] = f_x * one_minus_xi;
                    f[6] = f_x * xi;
                }
                if f_y != 0.0 {
                    f[1] = f_y * n1;
                    f[5] = f_y * n2;
                    f[7] = f_y * n3;
                    f[11] = f_y * n4;
                }
                if f_z != 0.0 {
                    f[2] = f_z * n1;
                    f[4] = -f_z * n2;
                    f[8] = f_z * n3;
                    f[10] = -f_z * n4;
                }
            }
            FrameMemberLoad::Trapezoid {
                dir,
                xi1,
                xi2,
                q1,
                q2,
                ..
            } => {
                // Exact consistent loads: ∫ q(x)·N(x) dx over [x1, x2] with
                // 3-point Gauss (integrand ≤ degree 4).
                let (a, b) = (xi1 * L, xi2 * L);
                if b <= a || b.is_nan() || a.is_nan() || dir > 2 {
                    return f;
                }
                let h = (b - a) / 2.0;
                let mid = (a + b) / 2.0;
                let g = [
                    (-(0.6f64).sqrt(), 5.0 / 9.0),
                    (0.0, 8.0 / 9.0),
                    ((0.6f64).sqrt(), 5.0 / 9.0),
                ];
                for (t, w) in g {
                    let x = mid + h * t;
                    let q = q1 + (q2 - q1) * (x - a) / (b - a);
                    let s = x / L;
                    let wq = w * h * q;
                    let (n1, n2, n3, n4) = (
                        1.0 - 3.0 * s * s + 2.0 * s * s * s,
                        L * s * (1.0 - s) * (1.0 - s),
                        s * s * (3.0 - 2.0 * s),
                        -L * s * s * (1.0 - s),
                    );
                    match dir {
                        0 => {
                            f[0] += wq * (1.0 - s);
                            f[6] += wq * s;
                        }
                        1 => {
                            f[1] += wq * n1;
                            f[5] += wq * n2;
                            f[7] += wq * n3;
                            f[11] += wq * n4;
                        }
                        _ => {
                            f[2] += wq * n1;
                            f[4] -= wq * n2;
                            f[8] += wq * n3;
                            f[10] -= wq * n4;
                        }
                    }
                }
            }
            FrameMemberLoad::PointMoment {
                xi, m_x, m_y, m_z, ..
            } => {
                // Virtual work M·δθ with θz = +dv/dx, θy = −dw/dx and
                // w = N1·w_i − N2·θy_i + N3·w_j − N4·θy_j.
                let s = xi;
                let dn = [
                    (-6.0 * s + 6.0 * s * s) / L,
                    1.0 - 4.0 * s + 3.0 * s * s,
                    (6.0 * s - 6.0 * s * s) / L,
                    -2.0 * s + 3.0 * s * s,
                ];
                if m_x != 0.0 {
                    f[3] = m_x * (1.0 - s);
                    f[9] = m_x * s;
                }
                if m_z != 0.0 {
                    f[1] = m_z * dn[0];
                    f[5] = m_z * dn[1];
                    f[7] = m_z * dn[2];
                    f[11] = m_z * dn[3];
                }
                if m_y != 0.0 {
                    f[2] = -m_y * dn[0];
                    f[4] = m_y * dn[1];
                    f[8] = -m_y * dn[2];
                    f[10] = m_y * dn[3];
                }
            }
            FrameMemberLoad::MomentTrapezoid {
                dir,
                xi1,
                xi2,
                m1,
                m2,
                ..
            } => {
                // ∫ m(x)·N'(x) dx over [x1, x2], 3-point Gauss.
                let (a, b) = (xi1 * L, xi2 * L);
                if b <= a || b.is_nan() || a.is_nan() || dir > 2 {
                    return f;
                }
                let h = (b - a) / 2.0;
                let mid = (a + b) / 2.0;
                let g = [
                    (-(0.6f64).sqrt(), 5.0 / 9.0),
                    (0.0, 8.0 / 9.0),
                    ((0.6f64).sqrt(), 5.0 / 9.0),
                ];
                for (t, w) in g {
                    let x = mid + h * t;
                    let m = m1 + (m2 - m1) * (x - a) / (b - a);
                    let s = x / L;
                    let wm = w * h * m;
                    let dn = [
                        (-6.0 * s + 6.0 * s * s) / L,
                        1.0 - 4.0 * s + 3.0 * s * s,
                        (6.0 * s - 6.0 * s * s) / L,
                        -2.0 * s + 3.0 * s * s,
                    ];
                    match dir {
                        0 => {
                            f[3] += wm * (1.0 - s);
                            f[9] += wm * s;
                        }
                        1 => {
                            f[2] -= wm * dn[0];
                            f[4] += wm * dn[1];
                            f[8] -= wm * dn[2];
                            f[10] += wm * dn[3];
                        }
                        _ => {
                            f[1] += wm * dn[0];
                            f[5] += wm * dn[1];
                            f[7] += wm * dn[2];
                            f[11] += wm * dn[3];
                        }
                    }
                }
            }
            // Thermal loads need the section rigidities: see
            // [`FrameMemberLoad::thermal_equivalent_loads_local`].
            FrameMemberLoad::Thermal { .. } => {}
        }
        f
    }

    /// Equivalent nodal loads (local) of an imposed strain / curvature on a
    /// **prismatic** member with rigidities `EA`, `EIz`, `EIy`: the
    /// fixed-end forces that suppress the free thermal deformation, with
    /// the opposite sign.  Zero for every other load type.
    pub fn thermal_equivalent_loads_local(&self, ea: f64, eiz: f64, eiy: f64) -> [f64; 12] {
        let mut f = [0.0; 12];
        if let FrameMemberLoad::Thermal {
            strain,
            curv_z,
            curv_y,
            ..
        } = *self
        {
            f[0] = -ea * strain;
            f[6] = ea * strain;
            f[5] = -eiz * curv_z;
            f[11] = eiz * curv_z;
            f[4] = -eiy * curv_y;
            f[10] = eiy * curv_y;
        }
        f
    }
}

// ---------------------------------------------------------------------------
// Node
// ---------------------------------------------------------------------------

/// 3D frame node with 6 DOF: `[ux, uy, uz, rx, ry, rz]`.
///
/// Fields are private; use getter methods (`id()`, `x()`, `y()`, `z()`)
/// to read.
#[derive(Debug, Clone, Copy)]
pub struct FrameNode3D {
    id: usize,
    x: f64,
    y: f64,
    z: f64,
}

impl FrameNode3D {
    /// Create a node at `(x, y, z)` with the given `id`.
    pub fn new(id: usize, x: f64, y: f64, z: f64) -> Self {
        Self { id, x, y, z }
    }

    /// Node index.
    pub fn id(&self) -> usize {
        self.id
    }
    /// X coordinate.
    pub fn x(&self) -> f64 {
        self.x
    }
    /// Y coordinate.
    pub fn y(&self) -> f64 {
        self.y
    }
    /// Z coordinate.
    pub fn z(&self) -> f64 {
        self.z
    }
    /// Return coordinates as `(x, y, z)`.
    pub fn coords(&self) -> (f64, f64, f64) {
        (self.x, self.y, self.z)
    }
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

/// 3D frame model: nodes, members, nodal loads, and support conditions.
///
/// # Global DOF mapping
///
/// Each node has 6 **global** DOFs `[ux, uy, uz, rx, ry, rz]`.
/// DOF index: `dof(node, d) = 6·node + d`.
///
/// # Conventions
///
/// - Nodal loads are in **global** coordinates.
/// - Prescribed DOFs are enforced by static condensation (no penalty).
/// - Multiple loads at the same node/DOF **accumulate**.
/// - `fix_dof` is **idempotent** for the same value; re-fixing the same DOF
///   to a different value returns [`FemError::InvalidInput`].
///
/// Fields are private; use accessor methods (`n_nodes()`, `n_members()`,
/// `node()`, `member()`, …) to read.
///
/// # Snapshot semantics
///
/// [`FrameSolver3D::from_model`] clones the model. Mutating a `FrameModel3D`
/// after building a solver does not affect that solver.
#[derive(Debug, Clone)]
pub struct FrameModel3D {
    nodes: Vec<FrameNode3D>,
    members: Vec<FrameElement3D>,
    nodal_forces: Vec<(usize, usize, f64)>,
    fixed_dofs: Vec<(usize, usize, f64)>,
    member_loads: Vec<FrameMemberLoad>,
    /// Node local axes `(node, R)` — rows of `R` are the node's local axes
    /// in global coordinates.  Supports, springs and nodal loads of such a
    /// node act in its local axes.
    node_axes: Vec<(usize, [[f64; 3]; 3])>,
    /// Point / general springs at nodes.
    springs: Vec<NodeSpring3D>,
    /// Elastic and rigid links.
    links: Vec<Link3D>,
    /// B3b linear constraints `u_slave = Σ c·u_term` (node frames,
    /// no constant term), eliminated exactly like rigid links.
    linear_constraints: Vec<LinearConstraint3D>,
    /// Flat shell elements (see [`crate::shell`]).
    shells: Vec<crate::shell::ShellElement3D>,
    /// Shell surface loads.
    shell_loads: Vec<crate::shell::ShellLoad>,
    /// Solid elements (see [`crate::solid`]).
    solids: Vec<crate::solid::SolidElement3D>,
    /// Solid face-pressure / self-weight loads.
    solid_loads: Vec<crate::solid::SolidLoad>,
    /// IFb equilibrium (eigenstress) initial element forces:
    /// `(member index, local end-force vector f0)`.  The solver
    /// applies RHS `-A^T f0` and recovery `f = k*u + f0` as a
    /// pair; see [`FrameModel3D::set_initial_element_forces`].
    initial_forces: Vec<(usize, [f64; 12])>,
}

impl Default for FrameModel3D {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameModel3D {
    /// Create an empty 3D frame model.
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            members: Vec::new(),
            nodal_forces: Vec::new(),
            fixed_dofs: Vec::new(),
            member_loads: Vec::new(),
            node_axes: Vec::new(),
            springs: Vec::new(),
            links: Vec::new(),
            linear_constraints: Vec::new(),
            shells: Vec::new(),
            shell_loads: Vec::new(),
            solids: Vec::new(),
            solid_loads: Vec::new(),
            initial_forces: Vec::new(),
        }
    }

    /// Number of nodes.
    pub fn n_nodes(&self) -> usize {
        self.nodes.len()
    }
    /// Number of members.
    pub fn n_members(&self) -> usize {
        self.members.len()
    }

    /// IFb: set the equilibrium (eigenstress) initial element
    /// forces `(member index, f0)` with `f0` the 12-component
    /// local end-force vector (tension member: `f = [-N, .., +N]`).
    /// The solver adds `-A^T f0` to the right-hand side and
    /// `+f0` to end-force recovery — always as a pair, so an
    /// unrestrained self-equilibrated `f0` releases through
    /// deformation instead of posing as a permanent load.
    /// Entries on pin-released rotational DOFs are rejected by
    /// the caller (data layer); the solver masks them exactly
    /// like recovered end forces.
    pub fn set_initial_element_forces(&mut self, forces: Vec<(usize, [f64; 12])>) {
        self.initial_forces = forces;
    }

    /// IFb initial element forces currently set (see
    /// [`Self::set_initial_element_forces`]).
    pub fn initial_element_forces(&self) -> &[(usize, [f64; 12])] {
        &self.initial_forces
    }

    /// Drop every applied load (nodal / member / shell / solid),
    /// keeping structure, supports and IFb initial forces.  Used
    /// to solve the initial-force baseline state alone.
    pub fn clear_loads(&mut self) {
        self.nodal_forces.clear();
        self.member_loads.clear();
        self.shell_loads.clear();
        self.solid_loads.clear();
    }

    /// Drop the IFb initial element forces (increment-only
    /// paths: moving load, time history, material nonlinearity).
    pub fn clear_initial_element_forces(&mut self) {
        self.initial_forces.clear();
    }

    /// IFb Equilibrium Element Nodal Forces: the equivalent
    /// nodal force `-A^T f0` of every initial element force, as
    /// `(member index, node index, [Fx, Fy, Fz, Mx, My, Mz])`
    /// rows in global axes (rigid-arm `H^T` included, node local
    /// axes not applied).  Read-only export of the eigenstress
    /// right-hand side — applying these as nodal loads instead
    /// would change the semantics to a maintained preload.
    pub fn equilibrium_nodal_forces(&self) -> Result<Vec<(usize, usize, [f64; 6])>, FemError> {
        let mut out = Vec::new();
        for &(mid, f0) in &self.initial_forces {
            let m = self.members.get(mid).ok_or_else(|| {
                FemError::InvalidMember(format!("initial element force member {mid} out of bounds"))
            })?;
            let (pi, pj) =
                m.flexible_ends(self.nodes[m.node_i].coords(), self.nodes[m.node_j].coords());
            let t = m.transformation_matrix(pi, pj)?;
            let mut f_g = [0.0f64; 12];
            for (a, fa) in f_g.iter_mut().enumerate() {
                for b in 0..12 {
                    *fa += t[b][a] * f0[b];
                }
            }
            // Rigid-arm carry H^T, without node-frame rotation.
            let f_g = if m.has_offsets() {
                let h = rigid_arm_h(m.offsets[0], m.offsets[1]);
                let mut o = [0.0f64; 12];
                for a in 0..12 {
                    for c in 0..12 {
                        o[a] += h[c][a] * f_g[c];
                    }
                }
                o
            } else {
                f_g
            };
            for (end, node) in [(0usize, m.node_i), (6usize, m.node_j)] {
                let mut row = [0.0f64; 6];
                for k in 0..6 {
                    row[k] = -f_g[end + k];
                }
                out.push((mid, node, row));
            }
        }
        Ok(out)
    }
    /// Borrow node at `idx`, or `None` if out of bounds.
    pub fn node(&self, idx: usize) -> Option<&FrameNode3D> {
        self.nodes.get(idx)
    }
    /// Borrow member at `idx`, or `None` if out of bounds.
    pub fn member(&self, idx: usize) -> Option<&FrameElement3D> {
        self.members.get(idx)
    }

    /// Scale the elastic moduli (E and G) of member `idx` by `factor`
    /// (P10 tension-only cable iteration: a slack cable keeps a negligible
    /// stiffness so that its nodes stay connected).
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] for an unknown member or a factor that is
    /// not finite and positive.
    pub fn scale_member_moduli(&mut self, idx: usize, factor: f64) -> Result<(), FemError> {
        if !(factor.is_finite() && factor > 0.0) {
            return Err(FemError::InvalidInput(format!(
                "modulus factor must be finite and > 0, got {factor}"
            )));
        }
        let m = self
            .members
            .get_mut(idx)
            .ok_or_else(|| FemError::InvalidInput(format!("member {idx} does not exist")))?;
        m.section.E *= factor;
        m.section.G *= factor;
        Ok(())
    }

    /// Add a node at `(x, y, z)` and return its index.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] if any coordinate is non-finite.
    pub fn add_node(&mut self, x: f64, y: f64, z: f64) -> Result<usize, FemError> {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "node coordinates must be finite, got ({x}, {y}, {z})"
            )));
        }
        let id = self.nodes.len();
        self.nodes.push(FrameNode3D::new(id, x, y, z));
        Ok(id)
    }

    /// Add a member between `node_i` and `node_j` with the given section and
    /// orientation reference vector. Returns the member index.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidNode`] if `node_i` or `node_j` is out of bounds.
    /// [`FemError::InvalidModel`] if `node_i == node_j`.
    /// [`FemError::InvalidInput`] if `ref_vec` is non-finite or zero.
    pub fn add_member(
        &mut self,
        node_i: usize,
        node_j: usize,
        section: FrameSection3D,
        ref_vec: [f64; 3],
    ) -> Result<usize, FemError> {
        let n = self.nodes.len();
        if node_i >= n {
            return Err(FemError::InvalidNode(format!(
                "node_i {node_i} out of bounds (max {})",
                n.saturating_sub(1)
            )));
        }
        if node_j >= n {
            return Err(FemError::InvalidNode(format!(
                "node_j {node_j} out of bounds (max {})",
                n.saturating_sub(1)
            )));
        }
        let element = FrameElement3D::new(node_i, node_j, section, ref_vec)?;
        let idx = self.members.len();
        self.members.push(element);
        Ok(idx)
    }

    /// Set the rotational end releases of member `member_idx`.
    ///
    /// See [`EndReleases3D`]: a released rotation transmits no moment at that
    /// end (a pin), applied by static condensation of the element stiffness.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    pub fn set_member_releases(
        &mut self,
        member_idx: usize,
        releases: EndReleases3D,
    ) -> Result<(), FemError> {
        let max = self.members.len().saturating_sub(1);
        if member_idx > max {
            return Err(FemError::InvalidMember(format!(
                "member {member_idx} out of bounds (max {max})"
            )));
        }
        self.members[member_idx].set_releases(releases);
        Ok(())
    }

    /// Rotational end releases of member `member_idx`, or `None` if out of
    /// bounds.
    pub fn member_releases(&self, member_idx: usize) -> Option<EndReleases3D> {
        self.members.get(member_idx).map(|m| m.releases())
    }

    /// Apply a nodal force `(fx, fy, fz)` and moments `(mx, my, mz)` at
    /// `node_idx` in **global** coordinates.
    ///
    /// Multiple calls accumulate.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidNode`] if `node_idx` is out of bounds.
    /// [`FemError::InvalidInput`] if any component is non-finite.
    #[allow(clippy::too_many_arguments)]
    pub fn add_nodal_load(
        &mut self,
        node_idx: usize,
        fx: f64,
        fy: f64,
        fz: f64,
        mx: f64,
        my: f64,
        mz: f64,
    ) -> Result<(), FemError> {
        if node_idx >= self.nodes.len() {
            return Err(FemError::InvalidNode(format!(
                "node index {node_idx} out of bounds (max {})",
                self.nodes.len().saturating_sub(1)
            )));
        }
        for (label, val) in [
            ("fx", fx),
            ("fy", fy),
            ("fz", fz),
            ("mx", mx),
            ("my", my),
            ("mz", mz),
        ] {
            if !val.is_finite() {
                return Err(FemError::InvalidInput(format!(
                    "nodal load {label} must be finite, got {val}"
                )));
            }
        }
        self.nodal_forces.push((node_idx, 0, fx));
        self.nodal_forces.push((node_idx, 1, fy));
        self.nodal_forces.push((node_idx, 2, fz));
        self.nodal_forces.push((node_idx, 3, mx));
        self.nodal_forces.push((node_idx, 4, my));
        self.nodal_forces.push((node_idx, 5, mz));
        Ok(())
    }

    /// Restrain a single DOF of a node to a prescribed `value` (usually 0.0).
    ///
    /// # Duplicate constraints
    ///
    /// If the same `(node_idx, dof)` is constrained again with the **same**
    /// value, the call is a no-op (idempotent). If the value **differs**, an
    /// [`FemError::InvalidInput`] is returned to prevent contradictory
    /// constraints.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidNode`] if `node_idx` is out of bounds.
    /// [`FemError::InvalidInput`] if `value` is non-finite or conflicts with
    /// an existing constraint on the same DOF.
    pub fn fix_dof(&mut self, node_idx: usize, dof: Dof3D, value: f64) -> Result<(), FemError> {
        if node_idx >= self.nodes.len() {
            return Err(FemError::InvalidNode(format!(
                "node index {node_idx} out of bounds (max {})",
                self.nodes.len().saturating_sub(1)
            )));
        }
        if !value.is_finite() {
            return Err(FemError::InvalidInput(format!(
                "prescribed value must be finite, got {value}"
            )));
        }
        let dof_idx = dof.index();
        for &(n, d, v) in &self.fixed_dofs {
            if n == node_idx && d == dof_idx {
                if v == value {
                    return Ok(());
                }
                return Err(FemError::InvalidInput(format!(
                    "conflicting constraint at node {node_idx}, dof {}: \
                     existing value {v}, new value {value}",
                    dof.name()
                )));
            }
        }
        self.fixed_dofs.push((node_idx, dof_idx, value));
        Ok(())
    }

    /// Fix all 6 DOFs of a node to zero (fully built-in support).
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidNode`] if `node_idx` is out of bounds.
    pub fn fix_node(&mut self, node_idx: usize) -> Result<(), FemError> {
        for dof in Dof3D::ALL {
            self.fix_dof(node_idx, dof, 0.0)?;
        }
        Ok(())
    }

    /// Pin a node: restrain all 3 translations to zero, rotations free.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidNode`] if `node_idx` is out of bounds.
    pub fn pin_node(&mut self, node_idx: usize) -> Result<(), FemError> {
        self.fix_dof(node_idx, Dof3D::Ux, 0.0)?;
        self.fix_dof(node_idx, Dof3D::Uy, 0.0)?;
        self.fix_dof(node_idx, Dof3D::Uz, 0.0)
    }

    // --- Member loads -------------------------------------------------------

    /// Add a uniform distributed axial force (local x) to a member.
    ///
    /// `q_x` is in N/m, positive in local +x. Multiple calls accumulate.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    /// [`FemError::InvalidInput`] if `q_x` is non-finite.
    pub fn add_uniform_axial(&mut self, member_idx: usize, q_x: f64) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[q_x])?;
        self.member_loads
            .push(FrameMemberLoad::UniformAxial { member_idx, q_x });
        Ok(())
    }

    /// Add a uniform distributed transverse force (local y) to a member.
    ///
    /// `q_y` is in N/m, positive in local +y. Multiple calls accumulate.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    /// [`FemError::InvalidInput`] if `q_y` is non-finite.
    pub fn add_uniform_y(&mut self, member_idx: usize, q_y: f64) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[q_y])?;
        self.member_loads
            .push(FrameMemberLoad::UniformY { member_idx, q_y });
        Ok(())
    }

    /// Add a uniform distributed transverse force (local z) to a member.
    ///
    /// `q_z` is in N/m, positive in local +z. Multiple calls accumulate.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    /// [`FemError::InvalidInput`] if `q_z` is non-finite.
    pub fn add_uniform_z(&mut self, member_idx: usize, q_z: f64) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[q_z])?;
        self.member_loads
            .push(FrameMemberLoad::UniformZ { member_idx, q_z });
        Ok(())
    }

    /// Add a linearly varying distributed transverse force (local y).
    ///
    /// `q_i` at node i (x=0), `q_j` at node j (x=L), in N/m. Multiple calls
    /// accumulate.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    /// [`FemError::InvalidInput`] if any intensity is non-finite.
    pub fn add_linear_y(&mut self, member_idx: usize, q_i: f64, q_j: f64) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[q_i, q_j])?;
        self.member_loads.push(FrameMemberLoad::LinearY {
            member_idx,
            q_i,
            q_j,
        });
        Ok(())
    }

    /// Add a linearly varying distributed transverse force (local z).
    ///
    /// `q_i` at node i (x=0), `q_j` at node j (x=L), in N/m. Multiple calls
    /// accumulate.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    /// [`FemError::InvalidInput`] if any intensity is non-finite.
    pub fn add_linear_z(&mut self, member_idx: usize, q_i: f64, q_j: f64) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[q_i, q_j])?;
        self.member_loads.push(FrameMemberLoad::LinearZ {
            member_idx,
            q_i,
            q_j,
        });
        Ok(())
    }

    /// Add a concentrated force at an arbitrary position along a member.
    ///
    /// `xi` is the nondimensional position ∈ [0, 1] (0 = node i, 1 = node j).
    /// `f_x`, `f_y`, `f_z` are force components in **local** coordinates (N).
    /// Multiple calls accumulate.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    /// [`FemError::InvalidInput`] if `xi` is outside [0, 1] or any force
    /// component is non-finite.
    pub fn add_point_load(
        &mut self,
        member_idx: usize,
        xi: f64,
        f_x: f64,
        f_y: f64,
        f_z: f64,
    ) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[xi, f_x, f_y, f_z])?;
        if !(0.0..=1.0).contains(&xi) {
            return Err(FemError::InvalidInput(format!(
                "point load position xi must be in [0, 1], got {xi}"
            )));
        }
        self.member_loads.push(FrameMemberLoad::PointLoad {
            member_idx,
            xi,
            f_x,
            f_y,
            f_z,
        });
        Ok(())
    }

    /// Add a partial-span trapezoidal load along local axis `dir`
    /// (0 = x, 1 = y, 2 = z) from `xi1` (`q1`) to `xi2` (`q2`).
    ///
    /// # Errors
    ///
    /// Out-of-range member / direction, `xi` outside `0 ≤ xi1 < xi2 ≤ 1`,
    /// or non-finite values.
    pub fn add_trapezoid_load(
        &mut self,
        member_idx: usize,
        dir: usize,
        xi1: f64,
        xi2: f64,
        q1: f64,
        q2: f64,
    ) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[xi1, xi2, q1, q2])?;
        if dir > 2 {
            return Err(FemError::InvalidInput(format!(
                "trapezoid load direction must be 0..=2, got {dir}"
            )));
        }
        if !(0.0..=1.0).contains(&xi1) || !(0.0..=1.0).contains(&xi2) || xi2 <= xi1 {
            return Err(FemError::InvalidInput(format!(
                "trapezoid load needs 0 ≤ xi1 < xi2 ≤ 1, got {xi1}, {xi2}"
            )));
        }
        self.member_loads.push(FrameMemberLoad::Trapezoid {
            member_idx,
            dir,
            xi1,
            xi2,
            q1,
            q2,
        });
        Ok(())
    }

    /// Add a concentrated moment at position `xi` along a member (L2),
    /// components in **local** coordinates (N·m).  Multiple calls
    /// accumulate.
    ///
    /// # Errors
    ///
    /// Out-of-range member, `xi` outside [0, 1], or non-finite values.
    pub fn add_point_moment(
        &mut self,
        member_idx: usize,
        xi: f64,
        m_x: f64,
        m_y: f64,
        m_z: f64,
    ) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[xi, m_x, m_y, m_z])?;
        if !(0.0..=1.0).contains(&xi) {
            return Err(FemError::InvalidInput(format!(
                "point moment position xi must be in [0, 1], got {xi}"
            )));
        }
        self.member_loads.push(FrameMemberLoad::PointMoment {
            member_idx,
            xi,
            m_x,
            m_y,
            m_z,
        });
        Ok(())
    }

    /// Add a partial-span trapezoidal distributed moment (L2) about
    /// local axis `dir` (0 = x, 1 = y, 2 = z) from `xi1` (`m1`) to
    /// `xi2` (`m2`), intensities in N·m/m.
    ///
    /// # Errors
    ///
    /// Out-of-range member / direction, `xi` outside `0 ≤ xi1 < xi2 ≤ 1`,
    /// or non-finite values.
    pub fn add_moment_trapezoid(
        &mut self,
        member_idx: usize,
        dir: usize,
        xi1: f64,
        xi2: f64,
        m1: f64,
        m2: f64,
    ) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[xi1, xi2, m1, m2])?;
        if dir > 2 {
            return Err(FemError::InvalidInput(format!(
                "moment load direction must be 0..=2, got {dir}"
            )));
        }
        if !(0.0..=1.0).contains(&xi1) || !(0.0..=1.0).contains(&xi2) || xi2 <= xi1 {
            return Err(FemError::InvalidInput(format!(
                "moment load needs 0 ≤ xi1 < xi2 ≤ 1, got {xi1}, {xi2}"
            )));
        }
        self.member_loads.push(FrameMemberLoad::MomentTrapezoid {
            member_idx,
            dir,
            xi1,
            xi2,
            m1,
            m2,
        });
        Ok(())
    }

    /// Add an imposed (thermal) strain / curvature to a member — see
    /// [`FrameMemberLoad::Thermal`].  Multiple calls accumulate.
    ///
    /// # Errors
    ///
    /// Out-of-range member or non-finite values.
    pub fn add_thermal_load(
        &mut self,
        member_idx: usize,
        strain: f64,
        curv_z: f64,
        curv_y: f64,
    ) -> Result<(), FemError> {
        self.validate_member_load(member_idx, &[strain, curv_z, curv_y])?;
        self.member_loads.push(FrameMemberLoad::Thermal {
            member_idx,
            strain,
            curv_z,
            curv_y,
        });
        Ok(())
    }

    fn validate_member_load(&self, member_idx: usize, intensities: &[f64]) -> Result<(), FemError> {
        if member_idx >= self.members.len() {
            return Err(FemError::InvalidMember(format!(
                "member index {member_idx} out of bounds (max {})",
                self.members.len().saturating_sub(1)
            )));
        }
        for &q in intensities {
            if !q.is_finite() {
                return Err(FemError::InvalidInput(format!(
                    "load intensity must be finite, got {q}"
                )));
            }
        }
        Ok(())
    }

    /// Total number of DOFs.
    pub fn n_dof(&self) -> usize {
        self.nodes.len() * 6
    }

    /// Global DOF index: `6·node + dof`.
    pub(crate) fn dof_index(&self, node_idx: usize, dof: usize) -> usize {
        node_idx * 6 + dof
    }

    /// Solve the 3D frame model and return an owned analysis result.
    ///
    /// This is a convenience method equivalent to:
    /// ```text
    /// FrameSolver3D::from_model(&model)?.solve()
    /// ```
    ///
    /// # Errors
    ///
    /// See [`FrameSolver3D::from_model`] and [`FrameSolver3D::solve`].
    pub fn solve(&self) -> Result<FrameAnalysisResult3D, FemError> {
        FrameSolver3D::from_model(self)?.solve()
    }
}

// ---------------------------------------------------------------------------
// Solver
// ---------------------------------------------------------------------------

/// 3D frame solver: assembles the global system, applies boundary conditions,
/// and delegates the linear solve to a `LinearSolver` backend.
///
/// The solver is immutable after construction. [`solve`](Self::solve) returns
/// an owned [`FrameAnalysisResult3D`] snapshot.
pub struct FrameSolver3D {
    k_global: SparseMatrix,
    f_global: Vec<f64>,
    fixed_dofs: Vec<bool>,
    prescribed_values: Vec<Option<f64>>,
    k_original: SparseMatrix,
    n_dof: usize,
    model: FrameModel3D,
    solver_selection: SolverSelection,
    member_equiv_loads: Vec<[f64; 12]>,
    /// Unreduced load vector (node frames) for reaction recovery.
    f_full: Vec<f64>,
    /// Master–slave constraints (rigid links + B3b linear
    /// constraints): `dependent[g]` expresses the slave DOF `g` in
    /// independent DOFs (`u_g = Σ c·u_a`); `None` for independent
    /// DOFs.  Empty when the model has neither.
    dependent: DependentDofs,
    /// Member axial forces (tension +) whose geometric stiffness is added
    /// to `K` (P-Δ); `None` for a plain linear analysis.
    axial: Option<Vec<f64>>,
}

impl FrameSolver3D {
    /// Create a solver from a [`FrameModel3D`].
    ///
    /// Clones the model, assembles the global stiffness matrix, and applies
    /// boundary conditions.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidModel`] if the model has no nodes, or if any member
    /// references an out-of-bounds node or has zero length / invalid
    /// orientation.
    pub fn from_model(model: &FrameModel3D) -> Result<Self, FemError> {
        Self::from_model_with_axial(model, None)
    }

    /// Like [`from_model`](Self::from_model), with the geometric stiffness
    /// of the given member axial forces (`axial[m]`, tension positive) added
    /// to the elastic stiffness: `K + K_G(N)`.  This is the linearised
    /// P-Δ operator; end forces then include the `K_G` contribution.
    ///
    /// # Errors
    ///
    /// As [`from_model`](Self::from_model), plus
    /// [`FemError::InvalidInput`] when `axial` has the wrong length or a
    /// non-finite entry.
    pub fn from_model_with_axial(
        model: &FrameModel3D,
        axial: Option<&[f64]>,
    ) -> Result<Self, FemError> {
        if let Some(a) = axial {
            if a.len() != model.members.len() {
                return Err(FemError::InvalidInput(format!(
                    "axial force vector has {} entries for {} members",
                    a.len(),
                    model.members.len()
                )));
            }
            if a.iter().any(|v| !v.is_finite()) {
                return Err(FemError::InvalidInput(
                    "axial force vector contains a non-finite value".into(),
                ));
            }
        }
        let n_dof = model.n_dof();
        if n_dof == 0 {
            return Err(FemError::InvalidModel("model has no nodes".to_string()));
        }

        // Solver-boundary re-validation: node coordinates
        for (idx, n) in model.nodes.iter().enumerate() {
            if !n.x.is_finite() || !n.y.is_finite() || !n.z.is_finite() {
                return Err(FemError::InvalidInput(format!(
                    "node {idx} has non-finite coordinates ({}, {}, {})",
                    n.x, n.y, n.z
                )));
            }
        }

        // Solver-boundary re-validation: nodal loads
        for &(node_idx, dof, value) in &model.nodal_forces {
            if node_idx >= model.nodes.len() {
                return Err(FemError::InvalidNode(format!(
                    "nodal load references node {node_idx} out of bounds (max {})",
                    model.nodes.len().saturating_sub(1)
                )));
            }
            if !value.is_finite() {
                return Err(FemError::InvalidInput(format!(
                    "nodal load at node {node_idx}, dof {dof} is non-finite: {value}"
                )));
            }
        }

        // Solver-boundary re-validation: fixed DOFs
        for &(node_idx, dof, value) in &model.fixed_dofs {
            if node_idx >= model.nodes.len() {
                return Err(FemError::InvalidNode(format!(
                    "fixed dof references node {node_idx} out of bounds (max {})",
                    model.nodes.len().saturating_sub(1)
                )));
            }
            if !value.is_finite() {
                return Err(FemError::InvalidInput(format!(
                    "fixed dof at node {node_idx}, dof {dof} is non-finite: {value}"
                )));
            }
        }

        // Validate members (including solver-boundary section re-validation)
        for (idx, m) in model.members.iter().enumerate() {
            if m.node_i >= model.nodes.len() {
                return Err(FemError::InvalidModel(format!(
                    "member {idx}: node_i {} out of bounds (max {})",
                    m.node_i,
                    model.nodes.len().saturating_sub(1)
                )));
            }
            if m.node_j >= model.nodes.len() {
                return Err(FemError::InvalidModel(format!(
                    "member {idx}: node_j {} out of bounds (max {})",
                    m.node_j,
                    model.nodes.len().saturating_sub(1)
                )));
            }
            m.section.validate()?;
            if let Some(t) = &m.taper {
                t.section_j.validate()?;
            }
            let (pi, pj) = m.flexible_ends(
                model.nodes[m.node_i].coords(),
                model.nodes[m.node_j].coords(),
            );
            m.local_axes(pi, pj)?;
        }
        model.validate_boundary()?;
        model.validate_shells()?;
        model.validate_solids()?;

        // Assemble global stiffness
        let mut k_global = SparseMatrix::new(n_dof);
        let mut max_diag = 0.0f64;
        for (mi, m) in model.members.iter().enumerate() {
            let n_ax = axial.map_or(0.0, |a| a[mi]);
            let k_e = model.member_assembly_matrix_n(m, n_ax)?;
            for (a, row) in k_e.iter().enumerate() {
                max_diag = max_diag.max(row[a].abs());
            }
            let dof_map = [
                model.dof_index(m.node_i, 0),
                model.dof_index(m.node_i, 1),
                model.dof_index(m.node_i, 2),
                model.dof_index(m.node_i, 3),
                model.dof_index(m.node_i, 4),
                model.dof_index(m.node_i, 5),
                model.dof_index(m.node_j, 0),
                model.dof_index(m.node_j, 1),
                model.dof_index(m.node_j, 2),
                model.dof_index(m.node_j, 3),
                model.dof_index(m.node_j, 4),
                model.dof_index(m.node_j, 5),
            ];
            for a in 0..12 {
                for b in 0..12 {
                    if k_e[a][b] != 0.0 {
                        k_global.add(dof_map[a], dof_map[b], k_e[a][b]);
                    }
                }
            }
        }
        model.assemble_shells(&mut k_global, &mut max_diag)?;
        model.assemble_solids(&mut k_global, &mut max_diag)?;
        model.assemble_boundary(&mut k_global, max_diag)?;
        k_global.compress();
        let dependent = model.constraints()?;

        // Assemble global load vector
        let mut f_global = vec![0.0; n_dof];
        for &(node_idx, dof, value) in &model.nodal_forces {
            let idx = model.dof_index(node_idx, dof);
            f_global[idx] += value;
        }

        // Compute equivalent nodal loads for member loads and add to global RHS.
        // Also store per-member local equivalent loads for end-force recovery.
        let mut member_equiv_loads = vec![[0.0f64; 12]; model.members.len()];
        for load in &model.member_loads {
            let mid = load.member_idx();
            if mid >= model.members.len() {
                return Err(FemError::InvalidMember(format!(
                    "member load references member {mid} out of bounds (max {})",
                    model.members.len().saturating_sub(1)
                )));
            }
            let m = &model.members[mid];
            let (pi, pj) = m.flexible_ends(
                model.nodes[m.node_i].coords(),
                model.nodes[m.node_j].coords(),
            );
            let L = m.length(pi, pj);
            let mut f_eq_local = m.equivalent_loads_local(load, L);
            for i in 0..12 {
                if !f_eq_local[i].is_finite() {
                    return Err(FemError::InvalidInput(format!(
                        "member load on member {mid} produced non-finite \
                         equivalent load at DOF {i}: {}",
                        f_eq_local[i]
                    )));
                }
            }

            // End releases condense the consistent load vector too: the
            // released rotations pick up their share of fixed-end moments.
            if !m.releases().is_empty() {
                let k_local = m.local_stiffness(pi, pj)?;
                f_eq_local = m.condense_equivalent_loads(f_eq_local, &k_local);
            }

            // Accumulate local equivalent loads for end-force recovery
            for i in 0..12 {
                member_equiv_loads[mid][i] += f_eq_local[i];
            }

            // Transform to global: f_eq_global = Tᵀ · f_eq_local, then scatter
            let T = m.transformation_matrix(pi, pj)?;
            let dof_map = [
                model.dof_index(m.node_i, 0),
                model.dof_index(m.node_i, 1),
                model.dof_index(m.node_i, 2),
                model.dof_index(m.node_i, 3),
                model.dof_index(m.node_i, 4),
                model.dof_index(m.node_i, 5),
                model.dof_index(m.node_j, 0),
                model.dof_index(m.node_j, 1),
                model.dof_index(m.node_j, 2),
                model.dof_index(m.node_j, 3),
                model.dof_index(m.node_j, 4),
                model.dof_index(m.node_j, 5),
            ];
            let mut f_g = [0.0f64; 12];
            for (a, fa) in f_g.iter_mut().enumerate() {
                for b in 0..12 {
                    *fa += T[b][a] * f_eq_local[b];
                }
            }
            let f_g = model.to_node_frame_vec(m, f_g);
            for a in 0..12 {
                f_global[dof_map[a]] += f_g[a];
            }
        }

        // Shell surface loads / self-weight.
        model.add_shell_loads(&mut f_global)?;

        // Solid face pressures / self-weight.
        model.add_solid_loads(&mut f_global)?;

        // IFb eigenstress initial forces: RHS `-A^T f0` (the
        // recovery offset `+f0` is in `member_end_force`; the two
        // must always appear as a pair).  `A^T` is the same
        // local->global->node-frame map (incl. rigid-arm H^T) the
        // member equivalent loads use.
        for &(mid, f0) in &model.initial_forces {
            if mid >= model.members.len() {
                return Err(FemError::InvalidMember(format!(
                    "initial element force references member {mid} out of bounds (max {})",
                    model.members.len().saturating_sub(1)
                )));
            }
            if f0.iter().any(|v| !v.is_finite()) {
                return Err(FemError::InvalidInput(format!(
                    "initial element force on member {mid} is non-finite"
                )));
            }
            let m = &model.members[mid];
            let (pi, pj) = m.flexible_ends(
                model.nodes[m.node_i].coords(),
                model.nodes[m.node_j].coords(),
            );
            let t = m.transformation_matrix(pi, pj)?;
            let mut f_g = [0.0f64; 12];
            for (a, fa) in f_g.iter_mut().enumerate() {
                for b in 0..12 {
                    *fa += t[b][a] * f0[b];
                }
            }
            let f_g = model.to_node_frame_vec(m, f_g);
            for a in 0..12 {
                let node = if a < 6 { m.node_i } else { m.node_j };
                f_global[model.dof_index(node, a % 6)] -= f_g[a];
            }
        }

        // Apply boundary conditions
        let mut fixed_dofs = vec![false; n_dof];
        let mut prescribed_values = vec![None; n_dof];
        for &(node_idx, dof, value) in &model.fixed_dofs {
            let idx = model.dof_index(node_idx, dof);
            if dependent.get(idx).is_some_and(|d| d.is_some()) {
                return Err(FemError::InvalidModel(format!(
                    "node {node_idx} {} is restrained but is also a constrained slave DOF \
                     (rigid link / linear constraint); restrain an independent DOF instead",
                    DOF_NAMES[dof]
                )));
            }
            fixed_dofs[idx] = true;
            prescribed_values[idx] = Some(value);
        }

        let k_original = k_global.clone();
        let f_full = f_global.clone();
        // Exact master–slave elimination: K_r = Cᵀ K C, f_r = Cᵀ f with
        // u = C·u_independent.  Dependent rows / columns end up empty and
        // are excluded from the free set in `solve`.
        let (k_global, f_global) = if dependent.is_empty() {
            (k_global, f_global)
        } else {
            reduce_by_constraints(&k_global, &f_global, &dependent)
        };

        Ok(Self {
            k_global,
            f_global,
            fixed_dofs,
            prescribed_values,
            k_original,
            n_dof,
            model: model.clone(),
            solver_selection: SolverSelection::Auto,
            member_equiv_loads,
            f_full,
            dependent,
            axial: axial.map(<[f64]>::to_vec),
        })
    }

    /// Configure the solver backend.
    pub fn set_solver(&mut self, selection: SolverSelection) {
        self.solver_selection = selection;
    }

    /// Solve the 3D frame and return an owned analysis result.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidModel`] if all DOFs are constrained.
    /// [`FemError::SolverError`] if the reduced stiffness matrix is singular
    /// or the linear solve fails.
    pub fn solve(&self) -> Result<FrameAnalysisResult3D, FemError> {
        let n_dof = self.n_dof;

        // Partition free / constrained DOFs
        let mut free_to_global = Vec::new();
        let mut global_to_free = vec![None; n_dof];
        for (i, &fixed) in self.fixed_dofs.iter().enumerate().take(n_dof) {
            let is_dependent = self.dependent.get(i).is_some_and(|d| d.is_some());
            if !fixed && !is_dependent {
                global_to_free[i] = Some(free_to_global.len());
                free_to_global.push(i);
            }
        }
        let n_free = free_to_global.len();

        // Assemble global load vector (already stored)
        let f_global = self.f_global.clone();

        // Build full displacement vector
        let mut u_global = vec![0.0; n_dof];

        if n_free == 0 {
            // All constrained — just use prescribed values
            for (i, u_slot) in u_global.iter_mut().enumerate().take(n_dof) {
                if self.fixed_dofs[i] {
                    *u_slot = self.prescribed_values[i].unwrap_or(0.0);
                }
            }
        } else {
            // Build reduced system: K_ff * u_f = F_f - K_fc * u_c
            let mut k_orig_csr = self.k_global.clone();
            k_orig_csr.compress();
            let row_ptr = k_orig_csr.row_ptr();
            let csr_cols = k_orig_csr.csr_cols();
            let csr_vals = k_orig_csr.csr_vals();

            let mut k_ff = SparseMatrix::new(n_free);
            let mut f_reduced = vec![0.0; n_free];

            for (free_idx, &global_i) in free_to_global.iter().enumerate() {
                f_reduced[free_idx] = f_global[global_i];
                for idx in row_ptr[global_i]..row_ptr[global_i + 1] {
                    let global_j = csr_cols[idx];
                    let val = csr_vals[idx];
                    if let Some(free_j) = global_to_free[global_j] {
                        k_ff.add(free_idx, free_j, val);
                    } else {
                        let u_c = self.prescribed_values[global_j].unwrap_or(0.0);
                        f_reduced[free_idx] -= val * u_c;
                    }
                }
            }
            k_ff.compress();

            // Solve
            let registry = SolverRegistry::default();
            let mut solver = registry
                .create_selected(&k_ff, &self.solver_selection)
                .map_err(FemError::from)?;
            let solver_name = solver.name().to_string();

            solver.factor(&k_ff)?;
            let u_free = solver.solve(&f_reduced)?;

            // Check for non-finite solution
            for &v in &u_free {
                if !v.is_finite() {
                    return Err(FemError::SolverError {
                        source: section_properties::fea::solver::SolverError::SingularMatrix(
                            "solution contains non-finite values".to_string(),
                        ),
                        message: "linear solve produced NaN or infinity".to_string(),
                    });
                }
            }

            // Reconstruct full displacement vector
            for (free_idx, &global_idx) in free_to_global.iter().enumerate() {
                u_global[global_idx] = u_free[free_idx];
            }
            for (i, u_slot) in u_global.iter_mut().enumerate().take(n_dof) {
                if self.fixed_dofs[i] {
                    *u_slot = self.prescribed_values[i].unwrap_or(0.0);
                }
            }

            let _ = solver_name; // used in result below
        }

        // Constrained slaves follow their independent DOFs exactly.
        for (g, dep) in self.dependent.iter().enumerate() {
            if let Some(terms) = dep {
                u_global[g] = terms.iter().map(|&(a, c)| c * u_global[a]).sum();
            }
        }
        self.recover(u_global, true)
    }

    /// Reactions and member end forces of a node-frame displacement field
    /// `u` (slaves already filled).  `with_loads = false` ignores the
    /// applied loads (pure stiffness recovery, used for mode shapes).
    pub(crate) fn recover(
        &self,
        u_global: Vec<f64>,
        with_loads: bool,
    ) -> Result<FrameAnalysisResult3D, FemError> {
        if with_loads {
            self.recover_inner(u_global, Some(&self.f_full), EquivSource::Stored, None)
        } else {
            self.recover_inner(u_global, None, EquivSource::None, None)
        }
    }

    /// [`recover`](Self::recover) with a custom load: nodal load vector
    /// `f_full` (node frames) and the local equivalent loads `f_eq` of one
    /// loaded member.
    pub(crate) fn recover_custom(
        &self,
        u_global: Vec<f64>,
        f_full: &[f64],
        member: usize,
        f_eq: &[f64; 12],
    ) -> Result<FrameAnalysisResult3D, FemError> {
        self.recover_inner(u_global, Some(f_full), EquivSource::One(member, f_eq), None)
    }

    /// TH2a runtime channel recovery: member end forces (local) and
    /// support reactions (global) at one time-history sample.
    /// `u` / `f_ext` are node-frame vectors; `equiv` is the
    /// per-member local equivalent-load decomposition of `f_ext`
    /// at this sample (time-varying-static beam loads: without it
    /// the fixed-end terms would be lost and midspan moments
    /// systematically low); `dyn_vec` is `M·a_abs + C·v` (node
    /// frame) so the reaction is the dynamic-equilibrium value
    /// `R = K·u + C·v + M·a_abs − f_ext`, reconcilable with base
    /// shear — the static `K·u − f` alone is incomplete under
    /// dynamics.  Only the `wanted` members are recovered.
    pub(crate) fn recover_th_channels(
        &self,
        u: &[f64],
        f_ext: &[f64],
        equiv: &[[f64; 12]],
        dyn_vec: &[f64],
        wanted: &[usize],
    ) -> Result<(Vec<f64>, Vec<(usize, [f64; 12])>), FemError> {
        let n_dof = self.n_dof;
        let ku = self.k_original.matvec(u);
        let mut reactions: Vec<f64> = (0..n_dof)
            .map(|i| {
                ku[i] + dyn_vec.get(i).copied().unwrap_or(0.0)
                    - f_ext.get(i).copied().unwrap_or(0.0)
            })
            .collect();
        if !self.dependent.is_empty() {
            let full = reactions.clone();
            for (g, dep) in self.dependent.iter().enumerate() {
                if let Some(terms) = dep {
                    for &(a, c) in terms {
                        reactions[a] += c * full[g];
                    }
                    reactions[g] = 0.0;
                }
            }
        }
        self.model.node_frame_to_global(&mut reactions);
        let mut u_global = u.to_vec();
        self.model.node_frame_to_global(&mut u_global);
        let mut out = Vec::with_capacity(wanted.len());
        for &mi in wanted {
            if mi >= self.model.members.len() {
                return Err(FemError::InvalidMember(format!(
                    "force channel member {mi} out of bounds (max {})",
                    self.model.members.len().saturating_sub(1)
                )));
            }
            let f_eq = equiv.get(mi).copied().unwrap_or([0.0; 12]);
            out.push((mi, self.member_end_force(mi, &u_global, &f_eq)?));
        }
        Ok((reactions, out))
    }

    /// Per-member local equivalent loads of the assembled load
    /// vector (TH2a: carried beside a time-varying-static pattern
    /// so member-force channels recover the fixed-end terms).
    pub fn member_equiv_loads(&self) -> &[[f64; 12]] {
        &self.member_equiv_loads
    }

    /// One member's local end forces at a global displacement
    /// field, `k_local·u_local − f_eq` with releases / offsets /
    /// hinge masking exactly as static recovery.
    fn member_end_force(
        &self,
        member_idx: usize,
        u_global: &[f64],
        f_eq: &[f64; 12],
    ) -> Result<[f64; 12], FemError> {
        let m = &self.model.members[member_idx];
        let (pi, pj) = m.flexible_ends(
            self.model.nodes[m.node_i].coords(),
            self.model.nodes[m.node_j].coords(),
        );
        let k_local = match &self.axial {
            Some(ax) if ax[member_idx] != 0.0 => {
                let mut k = m.local_stiffness(pi, pj)?;
                let kg = m.geometric_stiffness_local(ax[member_idx], m.length(pi, pj));
                for (r, kr) in k.iter_mut().zip(kg.iter()) {
                    for (x, y) in r.iter_mut().zip(kr.iter()) {
                        *x += y;
                    }
                }
                m.condense_matrix(k)
            }
            _ => m.stiffness_with_releases(pi, pj)?,
        };
        let t = m.transformation_matrix(pi, pj)?;
        let mut u_global_e = [0.0f64; 12];
        for end in 0..2 {
            let node = if end == 0 { m.node_i } else { m.node_j };
            for comp in 0..6 {
                u_global_e[end * 6 + comp] = u_global[self.model.dof_index(node, comp)];
            }
        }
        let u_global_e = m.offset_point_displacements(u_global_e);
        let mut u_local = [0.0f64; 12];
        for i in 0..12 {
            for j in 0..12 {
                u_local[i] += t[i][j] * u_global_e[j];
            }
        }
        let mut f_local = [0.0f64; 12];
        for i in 0..12 {
            for j in 0..12 {
                f_local[i] += k_local[i][j] * u_local[j];
            }
            f_local[i] -= f_eq[i];
        }
        // IFb recovery offset `+f0`, paired with the RHS `-A^T f0`.
        for &(mid, f0) in &self.model.initial_forces {
            if mid == member_idx {
                for i in 0..12 {
                    f_local[i] += f0[i];
                }
            }
        }
        Ok(m.mask_released_end_forces(f_local))
    }

    fn recover_inner(
        &self,
        mut u_global: Vec<f64>,
        f_load: Option<&[f64]>,
        equiv: EquivSource<'_>,
        _dyn_vec: Option<&[f64]>,
    ) -> Result<FrameAnalysisResult3D, FemError> {
        let n_dof = self.n_dof;

        // Recover reactions: R = K·u - f (node-axis frame), then rotate
        // nodes with local axes back to global.  With constraints the
        // residual at slave DOFs is the constraint force; it is carried
        // to the independent DOFs (R_r = Cᵀ R) so supports report the
        // full reaction.
        let ku = self.k_original.matvec(&u_global);
        let mut reactions: Vec<f64> = (0..n_dof)
            .map(|i| ku[i] - f_load.map_or(0.0, |f| f[i]))
            .collect();
        if !self.dependent.is_empty() {
            let full = reactions.clone();
            for (g, dep) in self.dependent.iter().enumerate() {
                if let Some(terms) = dep {
                    for &(a, c) in terms {
                        reactions[a] += c * full[g];
                    }
                    reactions[g] = 0.0;
                }
            }
        }
        // PP4b: applied-load resultant (global): force sum and moment
        // about the origin `Σ (r × F + M)` of the assembled load vector
        // (nodal loads + member/shell/solid equivalent loads, incl.
        // self-equilibrating temperature/prestress equivalents), rotated
        // from node frames to global.  `None` for pure stiffness
        // recovery (`with_loads = false`, e.g. mode shapes).  Prescribed
        // displacements and ground springs/devices live in `K`, not in
        // `f_load`, so they have no applied counterpart here — the
        // balance check labels that residual instead of hiding it.
        let applied_resultant = f_load.map(|f| {
            let mut g = f.to_vec();
            self.model.node_frame_to_global(&mut g);
            let mut r = [0.0f64; 6];
            for (n, node) in self.model.nodes.iter().enumerate() {
                let (x, y, z) = node.coords();
                let v = |a: usize| g.get(6 * n + a).copied().unwrap_or(0.0);
                let (fx, fy, fz) = (v(0), v(1), v(2));
                r[0] += fx;
                r[1] += fy;
                r[2] += fz;
                r[3] += y * fz - z * fy + v(3);
                r[4] += z * fx - x * fz + v(4);
                r[5] += x * fy - y * fx + v(5);
            }
            r
        });
        self.model.node_frame_to_global(&mut u_global);
        self.model.node_frame_to_global(&mut reactions);

        // Recover member end forces (local coordinates)
        let mut member_end_forces = Vec::with_capacity(self.model.members.len());
        for member_idx in 0..self.model.members.len() {
            let mut f_eq = [0.0f64; 12];
            match equiv {
                EquivSource::None => {}
                EquivSource::Stored => f_eq = self.member_equiv_loads[member_idx],
                EquivSource::One(mi, f) if mi == member_idx => f_eq = *f,
                EquivSource::One(..) => {}
            }
            member_end_forces.push(self.member_end_force(member_idx, &u_global, &f_eq)?);
        }

        // Constrained DOFs as (node_idx, dof)
        let constrained_dofs: Vec<(usize, usize)> = self
            .fixed_dofs
            .iter()
            .enumerate()
            .filter(|&(_, &fixed)| fixed)
            .map(|(i, _)| (i / 6, i % 6))
            .collect();

        let node_coords: Vec<(f64, f64, f64)> =
            self.model.nodes.iter().map(|n| n.coords()).collect();
        let member_nodes: Vec<(usize, usize)> = self
            .model
            .members
            .iter()
            .map(|m| (m.node_i, m.node_j))
            .collect();
        let member_ref_vecs: Vec<[f64; 3]> = self.model.members.iter().map(|m| m.ref_vec).collect();
        let member_offsets: Vec<[[f64; 3]; 2]> =
            self.model.members.iter().map(|m| m.offsets()).collect();
        let member_offsets = if member_offsets
            .iter()
            .all(|o| o.iter().flatten().all(|v| *v == 0.0))
        {
            Vec::new()
        } else {
            member_offsets
        };
        let shell_results = self.model.shell_results(&u_global)?;
        let solid_results = self.model.solid_results(&u_global)?;

        Ok(FrameAnalysisResult3D {
            displacements: u_global,
            reactions,
            member_end_forces,
            node_coords,
            member_nodes,
            member_ref_vecs,
            member_offsets,
            constrained_dofs,
            n_nodes: self.model.nodes.len(),
            n_members: self.model.members.len(),
            shell_results,
            solid_results,
            applied_resultant,
        })
    }

    /// Unreduced stiffness (node frames), for TH2a damping-force
    /// recovery `β·K·v` at support DOFs.
    pub(crate) fn k_original(&self) -> &SparseMatrix {
        &self.k_original
    }

    /// Rotate a node-frame vector to global axes (TH2a link-force
    /// recovery reads global displacements).
    pub(crate) fn rotate_to_global(&self, v: &mut [f64]) {
        self.model.node_frame_to_global(v);
    }

    /// V2b constraint forces of a solved displacement field
    /// (global axes, as in [`FrameAnalysisResult3D::displacements`]):
    /// one [`ConstraintForce3D`] per direct constraint row, in
    /// [`FrameModel3D::constraint_direct_rows`] order.  The residual
    /// `r = K·u − f` uses this solver's actually-assembled stiffness
    /// (one-way slack scaling / P-Δ geometric stiffness included)
    /// and load vector; chain back-substitution
    /// ([`constraint_multipliers`]) attributes it per owner.  The
    /// master support reaction already includes these forces (the
    /// `Cᵀ` merge in recovery) — do not add them again.
    pub fn constraint_forces(
        &self,
        displacements_global: &[f64],
    ) -> Result<Vec<ConstraintForce3D>, FemError> {
        let rows = self.model.constraint_direct_rows()?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        if displacements_global.len() != self.n_dof {
            return Err(FemError::InvalidInput(format!(
                "constraint-force recovery needs {} displacements, got {}",
                self.n_dof,
                displacements_global.len()
            )));
        }
        // Global -> node frames (inverse of node_frame_to_global).
        let mut u = displacements_global.to_vec();
        for (n, r) in &self.model.node_axes {
            for blk in 0..2 {
                let b = n * 6 + blk * 3;
                let x = [u[b], u[b + 1], u[b + 2]];
                for a in 0..3 {
                    u[b + a] = r[a][0] * x[0] + r[a][1] * x[1] + r[a][2] * x[2];
                }
            }
        }
        let ku = self.k_original.matvec(&u);
        let residual: Vec<f64> = (0..self.n_dof).map(|i| ku[i] - self.f_full[i]).collect();
        let mu = constraint_multipliers(&rows, &residual)?;
        Ok(rows
            .iter()
            .zip(mu)
            .map(|(row, force)| ConstraintForce3D {
                slave_node: row.slave_node,
                slave_dof: row.slave_dof,
                owner: row.owner,
                force,
            })
            .collect())
    }

    /// Borrow the underlying model.
    pub fn model(&self) -> &FrameModel3D {
        &self.model
    }
}

/// Source of the member equivalent loads subtracted in end-force recovery.
#[derive(Clone, Copy)]
enum EquivSource<'a> {
    None,
    Stored,
    One(usize, &'a [f64; 12]),
}

/// Invert a small dense square matrix (Gauss–Jordan, partial pivoting).
///
/// Used only by the end-release static condensation, where the matrix is the
/// ≤6×6 released-rotation block of a 3-D frame element's local stiffness —
/// positive definite for any physically valid section.  `None` means the
/// block was singular (degenerate section); the callers then fall back to a
/// zero matrix and the resulting non-finite response is surfaced by the
/// solver's finiteness checks.
fn invert_dense(a: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = a.len();
    if n == 0 || a.iter().any(|row| row.len() != n) {
        return None;
    }
    let mut m: Vec<Vec<f64>> = a
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut r = row.clone();
            r.extend((0..n).map(|j| if i == j { 1.0 } else { 0.0 }));
            r
        })
        .collect();
    for col in 0..n {
        let mut pivot = col;
        for r in col + 1..n {
            if m[r][col].abs() > m[pivot][col].abs() {
                pivot = r;
            }
        }
        if m[pivot][col].abs() < 1e-300 {
            return None;
        }
        m.swap(col, pivot);
        let d = m[col][col];
        for v in m[col].iter_mut() {
            *v /= d;
        }
        for r in 0..n {
            if r != col && m[r][col] != 0.0 {
                let f = m[r][col];
                for c in 0..2 * n {
                    m[r][c] -= f * m[col][c];
                }
            }
        }
    }
    Some(m.iter().map(|row| row[n..].to_vec()).collect())
}

// ---------------------------------------------------------------------------
// Analysis result
// ---------------------------------------------------------------------------

/// Result of a 3D frame analysis: displacements, reactions, and member end
/// forces.
///
/// This is an **owned snapshot** — it does not borrow the solver or model.
///
/// # Displacements
///
/// Full vector `[ux, uy, uz, rx, ry, rz]` per node, in global coordinates.
/// Access via [`displacement`](Self::displacement) with a [`Dof3D`].
///
/// # Reactions
///
/// `R = K·u − F` (global), laid out `[Rx, Ry, Rz, Mx, My, Mz]` per node.
/// Reactions at **free** DOFs are zero by construction (equilibrium).
///
/// # Member end forces
///
/// 12 values per member in **local** coordinates:
/// `[fx_i, fy_i, fz_i, mx_i, my_i, mz_i, fx_j, fy_j, fz_j, mx_j, my_j, mz_j]`.
///
/// These are the forces that the nodes exert **on the member** (element end
/// actions). At a constrained node, they match the support reactions
/// (transformed to local axes). At a loaded node, they match the applied
/// loads (transformed to local axes).
///
/// Computed as `f_local = K_local · T · u_global − f_eq_local`, where
/// `f_eq_local` is the local equivalent nodal load vector from distributed
/// member loads (zero if no member loads are applied).
///
/// Global end forces are available via
/// [`member_end_forces_global`](Self::member_end_forces_global), which
/// transforms local forces using the member's orientation data stored in
/// [`member_ref_vecs`](Self::member_ref_vecs).
///
/// # Member orientation
///
/// Each member's reference orientation vector is retained in
/// `member_ref_vecs`, enabling deterministic reconstruction of the local
/// coordinate system via [`member_local_axes`](Self::member_local_axes).
/// Combined with `node_coords` and `member_nodes`, this provides complete
/// post-processing capability without requiring the original model.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct FrameAnalysisResult3D {
    /// Full displacement vector `[ux, uy, uz, rx, ry, rz]` per node.
    pub displacements: Vec<f64>,
    /// Global reactions `[Rx, Ry, Rz, Mx, My, Mz]` per node.
    pub reactions: Vec<f64>,
    /// Member end forces (12 per member, local coordinates).
    pub member_end_forces: Vec<[f64; 12]>,
    /// Node coordinates snapshot `(x, y, z)`.
    pub node_coords: Vec<(f64, f64, f64)>,
    /// Member node connectivity `(node_i, node_j)`.
    pub member_nodes: Vec<(usize, usize)>,
    /// Member reference orientation vectors (one per member).
    pub member_ref_vecs: Vec<[f64; 3]>,
    /// Rigid end offsets per member (global `[e_i, e_j]`; X4b:
    /// end forces are in the flexible part's local axes, so the
    /// result axes must be rebuilt from the flexible ends, not the
    /// node chord).  Empty in results stored before X4b (= no
    /// offsets assumed, the pre-X4b behaviour).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub member_offsets: Vec<[[f64; 3]; 2]>,
    /// Constrained DOFs as `(node_idx, dof)`.
    pub constrained_dofs: Vec<(usize, usize)>,
    /// Number of nodes.
    pub n_nodes: usize,
    /// Number of members.
    pub n_members: usize,
    /// Shell element results (one per shell, model order; empty without
    /// shells).  See [`crate::shell::ShellResult`].
    pub shell_results: Vec<crate::shell::ShellResult>,
    /// Solid element results (one per solid, model order; empty without
    /// solids).  See [`crate::solid::SolidResult`].
    pub solid_results: Vec<crate::solid::SolidResult>,
    /// PP4b: resultant of the applied loads, global
    /// `[Fx, Fy, Fz, Mx, My, Mz]` with the moment about the origin
    /// (`Σ r × F + M`), taken from the solver's assembled load vector
    /// so member/shell/solid distributed loads enter through their
    /// equivalent nodal loads (exact resultant).  Temperature /
    /// prestress equivalents are self-equilibrating and contribute
    /// ~zero.  `None` when the result carries no well-defined applied
    /// load: mode shapes / response spectrum / moving-load envelopes /
    /// construction stages / cable nonlinear (cable weight is not in
    /// the beam load vector), and non-Add combination folds
    /// (envelope/Abs/SRSS destroy balance by construction).  Add
    /// combinations carry the factor-weighted sum.  Prescribed
    /// displacements and ground springs/devices have no applied
    /// counterpart, so a balance residual against constrained
    /// reactions is expected (and labelled) in those models.
    pub applied_resultant: Option<[f64; 6]>,
}

impl FrameAnalysisResult3D {
    /// Displacement of a single DOF at `node_idx`.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidNode`] if `node_idx` is out of bounds.
    pub fn displacement(&self, node_idx: usize, dof: Dof3D) -> Result<f64, FemError> {
        if node_idx >= self.n_nodes {
            return Err(FemError::InvalidNode(format!(
                "node index {node_idx} out of bounds (max {})",
                self.n_nodes.saturating_sub(1)
            )));
        }
        Ok(self.displacements[node_idx * 6 + dof.index()])
    }

    /// Reaction at a single DOF at `node_idx`.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidNode`] if `node_idx` is out of bounds.
    pub fn reaction(&self, node_idx: usize, dof: Dof3D) -> Result<f64, FemError> {
        if node_idx >= self.n_nodes {
            return Err(FemError::InvalidNode(format!(
                "node index {node_idx} out of bounds (max {})",
                self.n_nodes.saturating_sub(1)
            )));
        }
        Ok(self.reactions[node_idx * 6 + dof.index()])
    }

    /// Member end forces (12 local values) for `member_idx`.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    pub fn member_end_forces(&self, member_idx: usize) -> Result<&[f64; 12], FemError> {
        if member_idx >= self.n_members {
            return Err(FemError::InvalidMember(format!(
                "member index {member_idx} out of bounds (max {})",
                self.n_members.saturating_sub(1)
            )));
        }
        Ok(&self.member_end_forces[member_idx])
    }

    /// Compute the orthonormal local-axis triple `(x_hat, y_hat, z_hat)` for
    /// `member_idx` from the stored node coordinates and reference vector.
    ///
    /// Uses the same convention as
    /// [`FrameElement3D::local_axes`](crate::frame3d::FrameElement3D::local_axes):
    ///
    /// 1. `x_hat = (p_j − p_i) / L`
    /// 2. `z_hat = (x_hat × ref) / |x_hat × ref|`
    /// 3. `y_hat = z_hat × x_hat`
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    /// [`FemError::ZeroLengthMember`] if the member has zero length.
    /// [`FemError::InvalidInput`] if the reference vector is parallel to the
    /// member axis.
    #[allow(clippy::type_complexity)]
    pub fn member_local_axes(
        &self,
        member_idx: usize,
    ) -> Result<([f64; 3], [f64; 3], [f64; 3]), FemError> {
        if member_idx >= self.n_members {
            return Err(FemError::InvalidMember(format!(
                "member index {member_idx} out of bounds (max {})",
                self.n_members.saturating_sub(1)
            )));
        }
        let (ni, nj) = self.member_nodes[member_idx];
        let pi = self.node_coords[ni];
        let pj = self.node_coords[nj];
        // X4b: flexible ends (rigid end offsets) define the axis
        // the end forces were recovered in.
        let (pi, pj) = match self.member_offsets.get(member_idx) {
            Some([ei, ej]) => (
                (pi.0 + ei[0], pi.1 + ei[1], pi.2 + ei[2]),
                (pj.0 + ej[0], pj.1 + ej[1], pj.2 + ej[2]),
            ),
            None => (pi, pj),
        };
        let ref_vec = self.member_ref_vecs[member_idx];

        let dx = pj.0 - pi.0;
        let dy = pj.1 - pi.1;
        let dz = pj.2 - pi.2;
        let l = dx.hypot(dy).hypot(dz);
        if l <= 0.0 {
            return Err(FemError::ZeroLengthMember(format!(
                "member {member_idx} has zero length"
            )));
        }

        let x_hat = [dx / l, dy / l, dz / l];

        let cross = [
            x_hat[1] * ref_vec[2] - x_hat[2] * ref_vec[1],
            x_hat[2] * ref_vec[0] - x_hat[0] * ref_vec[2],
            x_hat[0] * ref_vec[1] - x_hat[1] * ref_vec[0],
        ];
        let cross_norm = cross[0].hypot(cross[1]).hypot(cross[2]);
        let ref_norm = ref_vec[0].hypot(ref_vec[1]).hypot(ref_vec[2]);
        let sin_angle = cross_norm / ref_norm;
        if sin_angle < PARALLEL_TOL {
            return Err(FemError::InvalidInput(format!(
                "ref_vec is parallel to member axis; sin(angle) = {sin_angle:.3e}"
            )));
        }

        let z_hat = [
            cross[0] / cross_norm,
            cross[1] / cross_norm,
            cross[2] / cross_norm,
        ];
        let y_hat = [
            z_hat[1] * x_hat[2] - z_hat[2] * x_hat[1],
            z_hat[2] * x_hat[0] - z_hat[0] * x_hat[2],
            z_hat[0] * x_hat[1] - z_hat[1] * x_hat[0],
        ];

        Ok((x_hat, y_hat, z_hat))
    }

    /// Member end forces in **global** coordinates for `member_idx`.
    ///
    /// Returns 12 values:
    /// `[Fx_i, Fy_i, Fz_i, Mx_i, My_i, Mz_i, Fx_j, Fy_j, Fz_j, Mx_j, My_j, Mz_j]`
    /// in global axes.
    ///
    /// The transformation is `f_global = Rᵀ · f_local` applied independently
    /// to each 3-component group (force and moment at each end), where `R` is
    /// the 3×3 direction cosine matrix whose rows are the local axes in global
    /// coordinates. Equivalently, each global 3-vector is the linear
    /// combination `f[0]·x_hat + f[1]·y_hat + f[2]·z_hat`.
    ///
    /// # Local vs global
    ///
    /// - **Local** ([`member_end_forces`](Self::member_end_forces)):
    ///   `fx` = axial, `fy`/`fz` = transverse shear, `mx` = torsion,
    ///   `my`/`mz` = bending moments. Directly meaningful for engineering
    ///   interpretation.
    /// - **Global** (this method): forces and moments resolved along global
    ///   X/Y/Z axes. Needed for nodal equilibrium checks and visualization.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidMember`] if `member_idx` is out of bounds.
    /// [`FemError::ZeroLengthMember`] or [`FemError::InvalidInput`] if the
    /// stored geometry is degenerate (should not occur for a result from a
    /// successful solve).
    pub fn member_end_forces_global(&self, member_idx: usize) -> Result<[f64; 12], FemError> {
        let f_local = self.member_end_forces(member_idx)?;
        let (x_hat, y_hat, z_hat) = self.member_local_axes(member_idx)?;

        let mut f_global = [0.0f64; 12];
        for block in 0..4 {
            let off = block * 3;
            for i in 0..3 {
                f_global[off + i] = f_local[off] * x_hat[i]
                    + f_local[off + 1] * y_hat[i]
                    + f_local[off + 2] * z_hat[i];
            }
        }
        Ok(f_global)
    }
}

// ===========================================================================
// Civil NX P4: tapered (non-prismatic) element, rigid end offsets, node local
// axes, springs, elastic / rigid links.
// ===========================================================================

/// How a second moment of area varies along a tapered member (Civil NX
/// *Tapered Section* "Iyy / Izz variation"):
/// `I(ξ) = (Iᵢ^(1/n) + (Iⱼ^(1/n) − Iᵢ^(1/n))·ξ)^n` with `n = 1, 2, 3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaperVariation {
    /// `n = 1`.
    #[default]
    Linear,
    /// `n = 2`.
    Parabolic,
    /// `n = 3` (e.g. a rectangle whose depth varies linearly).
    Cubic,
}

impl TaperVariation {
    /// Exponent `n`.
    pub fn order(self) -> f64 {
        match self {
            TaperVariation::Linear => 1.0,
            TaperVariation::Parabolic => 2.0,
            TaperVariation::Cubic => 3.0,
        }
    }

    /// Interpolate between `vi` (ξ = 0) and `vj` (ξ = 1).
    pub fn interpolate(self, vi: f64, vj: f64, xi: f64) -> f64 {
        let n = self.order();
        if n == 1.0 {
            return vi + (vj - vi) * xi;
        }
        let (a, b) = (vi.powf(1.0 / n), vj.powf(1.0 / n));
        (a + (b - a) * xi).powf(n)
    }
}

/// j-end data of a non-prismatic member.  The member's own
/// [`FrameSection3D`] is the i-end section; `E` and `G` are taken from it.
/// `A` and `J` vary linearly, `Iy` / `Iz` per [`TaperVariation`].
#[derive(Debug, Clone, Copy)]
pub struct Taper3D {
    /// Section at node j (only `A`, `Iy`, `Iz`, `J` are used).
    pub section_j: FrameSection3D,
    /// Variation of `Iy` (bending in the local x–z plane).
    pub var_y: TaperVariation,
    /// Variation of `Iz` (bending in the local x–y plane).
    pub var_z: TaperVariation,
}

impl Taper3D {
    /// A "taper" with identical end sections (used to route shear-flexible
    /// prismatic members through the exact flexibility formulation).
    pub fn prismatic(section: FrameSection3D) -> Self {
        Self {
            section_j: section,
            var_y: TaperVariation::Linear,
            var_z: TaperVariation::Linear,
        }
    }
}

/// Shear rigidities `(G·Asy, G·Asz)` at `ξ` (areas linear between the
/// ends); `None` for a direction that is shear-rigid at either end.
fn taper_shear_rigidities(si: &FrameSection3D, t: &Taper3D, xi: f64) -> [Option<f64>; 2] {
    let sj = &t.section_j;
    let mut out = [None; 2];
    for (k, o) in out.iter_mut().enumerate() {
        let (a, b) = (si.shear[k], sj.shear[k]);
        if a > 0.0 && b > 0.0 {
            *o = Some(si.G * (a + (b - a) * xi));
        }
    }
    out
}

/// Section rigidities `(EA, GJ, EIz, EIy)` at `ξ ∈ [0, 1]`.
fn taper_rigidities(si: &FrameSection3D, t: &Taper3D, xi: f64) -> [f64; 4] {
    let sj = &t.section_j;
    let lin = |a: f64, b: f64| a + (b - a) * xi;
    [
        si.E * lin(si.area, sj.area),
        si.G * lin(si.j, sj.j),
        si.E * t.var_z.interpolate(si.iz, sj.iz, xi),
        si.E * t.var_y.interpolate(si.iy, sj.iy, xi),
    ]
}

/// Map from the six j-end forces `(Fx, Fy, Fz, Mx, My, Mz)` of a cantilever
/// clamped at i to the section resultants `(N, T, Mz, My)` at `x`.
fn cantilever_b(L: f64, x: f64) -> [[f64; 6]; 4] {
    let a = L - x;
    [
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        [0.0, a, 0.0, 0.0, 0.0, 1.0],
        [0.0, 0.0, -a, 0.0, 1.0, 0.0],
    ]
}

/// Gauss–Legendre 8-point nodes / weights on [-1, 1].
const GL8: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_47),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_47),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
];

/// Segments per member for the composite quadrature.  The integrands are
/// smooth rational functions (polynomial over polynomial), so 16 × 8-point
/// Gauss is exact to round-off for realistic taper ratios.
const TAPER_SEGMENTS: usize = 16;

/// Composite Gauss quadrature of `f` over `[0, L]` with extra breakpoints.
fn integrate_member<const N: usize>(
    L: f64,
    breaks: &[f64],
    f: impl Fn(f64) -> [f64; N],
) -> [f64; N] {
    let mut pts: Vec<f64> = (0..=TAPER_SEGMENTS)
        .map(|k| L * k as f64 / TAPER_SEGMENTS as f64)
        .collect();
    for &b in breaks {
        if b > 0.0 && b < L {
            pts.push(b);
        }
    }
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    pts.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * L);
    let mut out = [0.0; N];
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (h, c) = ((b - a) / 2.0, (a + b) / 2.0);
        for &(xg, wg) in &GL8 {
            let v = f(c + h * xg);
            for k in 0..N {
                out[k] += wg * h * v[k];
            }
        }
    }
    out
}

/// 6×6 flexibility of the cantilever (clamped at i) at its free end j.
fn tapered_flexibility(si: &FrameSection3D, t: &Taper3D, L: f64) -> [[f64; 6]; 6] {
    let flat = integrate_member::<36>(L, &[], |x| {
        let d = taper_rigidities(si, t, x / L);
        let b = cantilever_b(L, x);
        let mut v = [0.0; 36];
        for r in 0..4 {
            for a in 0..6 {
                if b[r][a] == 0.0 {
                    continue;
                }
                for c in 0..6 {
                    v[a * 6 + c] += b[r][a] * b[r][c] / d[r];
                }
            }
        }
        // Timoshenko shear flexibility: Vy = Fy, Vz = Fz along the
        // cantilever.
        for (k, gas) in taper_shear_rigidities(si, t, x / L).into_iter().enumerate() {
            if let Some(gas) = gas {
                v[(k + 1) * 6 + k + 1] += 1.0 / gas;
            }
        }
        v
    });
    let mut f = [[0.0; 6]; 6];
    for a in 0..6 {
        for c in 0..6 {
            f[a][c] = flat[a * 6 + c];
        }
    }
    f
}

/// Equilibrium map Γ: j-end forces carried to node i (`P_i = −Γ·P_j` for an
/// unloaded member).
fn gamma(L: f64) -> [[f64; 6]; 6] {
    let mut g = [[0.0; 6]; 6];
    for (k, row) in g.iter_mut().enumerate() {
        row[k] = 1.0;
    }
    g[4][2] = -L; // My_i picks up −Fz_j·L
    g[5][1] = L; // Mz_i picks up +Fy_j·L
    g
}

fn invert6(m: &[[f64; 6]; 6]) -> Result<[[f64; 6]; 6], FemError> {
    let v: Vec<Vec<f64>> = m.iter().map(|r| r.to_vec()).collect();
    let inv = invert_dense(&v)
        .ok_or_else(|| FemError::InvalidInput("tapered element flexibility is singular".into()))?;
    let mut out = [[0.0; 6]; 6];
    for a in 0..6 {
        for c in 0..6 {
            out[a][c] = inv[a][c];
        }
    }
    Ok(out)
}

/// Exact Euler–Bernoulli stiffness of a non-prismatic member by inversion
/// of the numerically integrated cantilever flexibility:
/// `Kjj = F⁻¹`, `Kij = −Γ·Kjj`, `Kji = −Kjj·Γᵀ`, `Kii = Γ·Kjj·Γᵀ`.
fn tapered_local_stiffness(
    si: &FrameSection3D,
    t: &Taper3D,
    L: f64,
) -> Result<[[f64; 12]; 12], FemError> {
    let kjj = invert6(&tapered_flexibility(si, t, L))?;
    let g = gamma(L);
    let mut k = [[0.0; 12]; 12];
    for a in 0..6 {
        for c in 0..6 {
            k[6 + a][6 + c] = kjj[a][c];
            let mut gk = 0.0; // (Γ·Kjj)[a][c]
            let mut kg = 0.0; // (Kjj·Γᵀ)[a][c]
            for m in 0..6 {
                gk += g[a][m] * kjj[m][c];
                kg += kjj[a][m] * g[c][m];
            }
            k[a][6 + c] = -gk;
            k[6 + a][c] = -kg;
        }
    }
    for a in 0..6 {
        for c in 0..6 {
            let mut v = 0.0;
            for m in 0..6 {
                for n in 0..6 {
                    v += g[a][m] * kjj[m][n] * g[c][n];
                }
            }
            k[a][c] = v;
        }
    }
    for row in &k {
        for v in row {
            if !v.is_finite() {
                return Err(FemError::InvalidInput(
                    "tapered stiffness is non-finite".into(),
                ));
            }
        }
    }
    Ok(k)
}

/// Load description in local axes: distributed `(qx, qy, qz)(x)` as linear
/// functions and point loads `(a, fx, fy, fz)`.
struct LocalLoad {
    q_i: [f64; 3],
    q_j: [f64; 3],
    points: Vec<(f64, [f64; 3])>,
    /// Partial-span linear segments `(component, a, b, q_a, q_b)`.
    segs: Vec<(usize, f64, f64, f64, f64)>,
    /// Concentrated moments `(a, [mx, my, mz])` (L2).
    m_points: Vec<(f64, [f64; 3])>,
    /// Distributed-moment segments `(axis, a, b, m_a, m_b)` (L2).
    m_segs: Vec<(usize, f64, f64, f64, f64)>,
}

impl LocalLoad {
    fn from_member_load(load: &FrameMemberLoad, L: f64) -> Self {
        let mut l = LocalLoad {
            q_i: [0.0; 3],
            q_j: [0.0; 3],
            points: Vec::new(),
            segs: Vec::new(),
            m_points: Vec::new(),
            m_segs: Vec::new(),
        };
        match *load {
            FrameMemberLoad::UniformAxial { q_x, .. } => (l.q_i[0], l.q_j[0]) = (q_x, q_x),
            FrameMemberLoad::UniformY { q_y, .. } => (l.q_i[1], l.q_j[1]) = (q_y, q_y),
            FrameMemberLoad::UniformZ { q_z, .. } => (l.q_i[2], l.q_j[2]) = (q_z, q_z),
            FrameMemberLoad::LinearY { q_i, q_j, .. } => (l.q_i[1], l.q_j[1]) = (q_i, q_j),
            FrameMemberLoad::LinearZ { q_i, q_j, .. } => (l.q_i[2], l.q_j[2]) = (q_i, q_j),
            FrameMemberLoad::PointLoad {
                xi, f_x, f_y, f_z, ..
            } => l.points.push((xi * L, [f_x, f_y, f_z])),
            FrameMemberLoad::Trapezoid {
                dir,
                xi1,
                xi2,
                q1,
                q2,
                ..
            } => {
                if dir < 3 && xi2 > xi1 {
                    l.segs.push((dir, xi1 * L, xi2 * L, q1, q2));
                }
            }
            FrameMemberLoad::PointMoment {
                xi, m_x, m_y, m_z, ..
            } => l.m_points.push((xi * L, [m_x, m_y, m_z])),
            FrameMemberLoad::MomentTrapezoid {
                dir,
                xi1,
                xi2,
                m1,
                m2,
                ..
            } => {
                if dir < 3 && xi2 > xi1 {
                    l.m_segs.push((dir, xi1 * L, xi2 * L, m1, m2));
                }
            }
            FrameMemberLoad::Thermal { .. } => {}
        }
        l
    }

    /// Breakpoints of the load (point positions and segment ends).
    fn breaks(&self) -> Vec<f64> {
        let mut b: Vec<f64> = self.points.iter().map(|p| p.0).collect();
        b.extend(self.m_points.iter().map(|p| p.0));
        for s in &self.segs {
            b.push(s.1);
            b.push(s.2);
        }
        for s in &self.m_segs {
            b.push(s.1);
            b.push(s.2);
        }
        b
    }

    /// `(∫ₓᴸ q ds, ∫ₓᴸ q·(s − x) ds)` for one component.
    fn tail(&self, k: usize, L: f64, x: f64) -> (f64, f64) {
        let qi = self.q_i[k];
        let c = (self.q_j[k] - qi) / L;
        let force = qi * (L - x) + c * (L * L - x * x) / 2.0;
        let moment = qi * (L - x).powi(2) / 2.0
            + c * ((L.powi(3) - x.powi(3)) / 3.0 - x * (L * L - x * x) / 2.0);
        let (mut f, mut m) = (force, moment);
        for &(a, p) in &self.points {
            if a > x {
                f += p[k];
                m += p[k] * (a - x);
            }
        }
        for &(c, a, b, qa, qb) in &self.segs {
            if c != k || b <= x {
                continue;
            }
            // Portion of the segment right of x: [lo, b], linear q.
            let lo = a.max(x);
            let slope = (qb - qa) / (b - a);
            let q_lo = qa + slope * (lo - a);
            let len = b - lo;
            // ∫ q ds and ∫ q·(s − x) ds over [lo, b].
            let force = q_lo * len + slope * len * len / 2.0;
            let d0 = lo - x;
            let moment = q_lo * (len * len / 2.0 + d0 * len)
                + slope * (len.powi(3) / 3.0 + d0 * len * len / 2.0);
            f += force;
            m += moment;
        }
        (f, m)
    }

    /// Total applied moment about local axis `k` right of `x` (L2:
    /// concentrated + distributed moments).
    fn moment_tail(&self, k: usize, x: f64) -> f64 {
        let mut m = 0.0;
        for &(a, p) in &self.m_points {
            if a > x {
                m += p[k];
            }
        }
        for &(c, a, b, ma, mb) in &self.m_segs {
            if c != k || b <= x {
                continue;
            }
            let lo = a.max(x);
            let slope = (mb - ma) / (b - a);
            let m_lo = ma + slope * (lo - a);
            let len = b - lo;
            m += m_lo * len + slope * len * len / 2.0;
        }
        m
    }

    /// Cantilever (clamped at i) section resultants `(N, T, Mz, My)` at x.
    fn resultants(&self, L: f64, x: f64) -> [f64; 4] {
        let (n, _) = self.tail(0, L, x);
        let (_, mz) = self.tail(1, L, x);
        let (_, mzz) = self.tail(2, L, x);
        [
            n,
            self.moment_tail(0, x),
            mz + self.moment_tail(2, x),
            -mzz + self.moment_tail(1, x),
        ]
    }
}

/// Consistent (exact) equivalent nodal loads of a non-prismatic member.
fn tapered_equivalent_loads(
    si: &FrameSection3D,
    t: &Taper3D,
    load: &FrameMemberLoad,
    L: f64,
) -> [f64; 12] {
    if let FrameMemberLoad::Thermal {
        strain,
        curv_z,
        curv_y,
        ..
    } = *load
    {
        return tapered_thermal_loads(si, t, L, strain, curv_z, curv_y);
    }
    let ll = LocalLoad::from_member_load(load, L);
    let breaks = ll.breaks();
    // Tip displacement of the clamped-free member under the load.
    let d0 = integrate_member::<6>(L, &breaks, |x| {
        let d = taper_rigidities(si, t, x / L);
        let b = cantilever_b(L, x);
        let s0 = ll.resultants(L, x);
        let mut v = [0.0; 6];
        for r in 0..4 {
            for a in 0..6 {
                v[a] += b[r][a] * s0[r] / d[r];
            }
        }
        for (k, gas) in taper_shear_rigidities(si, t, x / L).into_iter().enumerate() {
            if let Some(gas) = gas {
                v[k + 1] += ll.tail(k + 1, L, x).0 / gas;
            }
        }
        v
    });
    let Ok(kjj) = invert6(&tapered_flexibility(si, t, L)) else {
        return [0.0; 12];
    };
    // Forces exerted on the member by the j support: P_j = −Kjj·d0.
    let mut pj = [0.0; 6];
    for a in 0..6 {
        for c in 0..6 {
            pj[a] -= kjj[a][c] * d0[c];
        }
    }
    // Load totals and moments about node i.
    let mut q = [0.0; 3];
    let (mut mz, mut my) = (ll.moment_tail(2, 0.0), ll.moment_tail(1, 0.0));
    let tx = ll.moment_tail(0, 0.0);
    for (k, qk) in q.iter_mut().enumerate() {
        let (f, m_about_0) = ll.tail(k, L, 0.0);
        *qk = f;
        match k {
            1 => mz += m_about_0,
            2 => my -= m_about_0,
            _ => {}
        }
    }
    // Equilibrium: P_i = −P_j − Q (forces); moments about i.
    let pi = [
        -pj[0] - q[0],
        -pj[1] - q[1],
        -pj[2] - q[2],
        -pj[3] - tx,
        -pj[4] + L * pj[2] - my,
        -pj[5] - L * pj[1] - mz,
    ];
    let mut f = [0.0; 12];
    for k in 0..6 {
        f[k] = -pi[k];
        f[6 + k] = -pj[k];
    }
    f
}

/// Equivalent nodal loads of a uniform imposed strain / curvature on a
/// non-prismatic member: the clamped-free tip deformation is purely
/// kinematic (`u = εL`, `θz = κz·L`, `v = κz·L²/2`, `θy = κy·L`,
/// `w = −κy·L²/2`); the j support force `P_j = −Kjj·d0` suppresses it and
/// `P_i = −P_j` (no applied load, moments transferred over L).
fn tapered_thermal_loads(
    si: &FrameSection3D,
    t: &Taper3D,
    L: f64,
    strain: f64,
    curv_z: f64,
    curv_y: f64,
) -> [f64; 12] {
    let d0 = [
        strain * L,
        curv_z * L * L / 2.0,
        -curv_y * L * L / 2.0,
        0.0,
        curv_y * L,
        curv_z * L,
    ];
    let Ok(kjj) = invert6(&tapered_flexibility(si, t, L)) else {
        return [0.0; 12];
    };
    let mut pj = [0.0; 6];
    for a in 0..6 {
        for c in 0..6 {
            pj[a] -= kjj[a][c] * d0[c];
        }
    }
    let pi = [
        -pj[0],
        -pj[1],
        -pj[2],
        -pj[3],
        -pj[4] + L * pj[2],
        -pj[5] - L * pj[1],
    ];
    let mut f = [0.0; 12];
    for k in 0..6 {
        f[k] = -pi[k];
        f[6 + k] = -pj[k];
    }
    f
}

/// Skew matrix `S(e)` with `S(e)·θ = e × θ`.
fn skew(e: [f64; 3]) -> [[f64; 3]; 3] {
    [[0.0, -e[2], e[1]], [e[2], 0.0, -e[0]], [-e[1], e[0], 0.0]]
}

/// 12×12 rigid-arm map `u_points = H·u_nodes` (global axes): the
/// translation of a point at `node + e` is `u − e × θ`.
fn rigid_arm_h(e_i: [f64; 3], e_j: [f64; 3]) -> [[f64; 12]; 12] {
    let mut h = [[0.0; 12]; 12];
    for (k, row) in h.iter_mut().enumerate() {
        row[k] = 1.0;
    }
    for (off, e) in [(0usize, e_i), (6usize, e_j)] {
        let s = skew(e);
        for r in 0..3 {
            for c in 0..3 {
                h[off + r][off + 3 + c] = -s[r][c];
            }
        }
    }
    h
}

fn congruence(h: &[[f64; 12]; 12], k: &[[f64; 12]; 12]) -> [[f64; 12]; 12] {
    // Hᵀ K H
    let mut kh = [[0.0; 12]; 12];
    for a in 0..12 {
        for c in 0..12 {
            let mut v = 0.0;
            for m in 0..12 {
                v += k[a][m] * h[m][c];
            }
            kh[a][c] = v;
        }
    }
    let mut out = [[0.0; 12]; 12];
    for a in 0..12 {
        for c in 0..12 {
            let mut v = 0.0;
            for m in 0..12 {
                v += h[m][a] * kh[m][c];
            }
            out[a][c] = v;
        }
    }
    out
}

fn is_zero3(v: [f64; 3]) -> bool {
    v == [0.0; 3]
}

impl FrameElement3D {
    /// Non-prismatic data, if this is a tapered member.
    pub fn taper(&self) -> Option<&Taper3D> {
        self.taper.as_ref()
    }

    /// Make this member non-prismatic (`None` = prismatic).
    pub fn set_taper(&mut self, taper: Option<Taper3D>) {
        self.taper = taper;
    }

    /// Rigid end offsets `[e_i, e_j]` (global).
    pub fn offsets(&self) -> [[f64; 3]; 2] {
        self.offsets
    }

    /// Set rigid end offsets (global vectors from each node to the end of
    /// the flexible part).
    pub fn set_offsets(&mut self, offsets: [[f64; 3]; 2]) {
        self.offsets = offsets;
    }

    /// End points of the flexible part from the node coordinates.
    pub fn flexible_ends(
        &self,
        pi: (f64, f64, f64),
        pj: (f64, f64, f64),
    ) -> ((f64, f64, f64), (f64, f64, f64)) {
        let [ei, ej] = self.offsets;
        (
            (pi.0 + ei[0], pi.1 + ei[1], pi.2 + ei[2]),
            (pj.0 + ej[0], pj.1 + ej[1], pj.2 + ej[2]),
        )
    }

    fn has_offsets(&self) -> bool {
        !is_zero3(self.offsets[0]) || !is_zero3(self.offsets[1])
    }

    /// Displacements of the flexible ends from the node displacements
    /// (global axes); identity without offsets.
    pub fn offset_point_displacements(&self, u: [f64; 12]) -> [f64; 12] {
        if !self.has_offsets() {
            return u;
        }
        let h = rigid_arm_h(self.offsets[0], self.offsets[1]);
        let mut out = [0.0; 12];
        for a in 0..12 {
            for c in 0..12 {
                out[a] += h[a][c] * u[c];
            }
        }
        out
    }

    /// Consistent equivalent nodal loads (local axes) of a member load on
    /// this element — exact for tapered members too.
    pub fn equivalent_loads_local(&self, load: &FrameMemberLoad, L: f64) -> [f64; 12] {
        match &self.taper {
            Some(t) => tapered_equivalent_loads(&self.section, t, load, L),
            None if self.section.shear_flexible() => {
                tapered_equivalent_loads(&self.section, &Taper3D::prismatic(self.section), load, L)
            }
            None => {
                let s = &self.section;
                let mut f = load.equivalent_nodal_loads_local(L);
                let t = load.thermal_equivalent_loads_local(s.E * s.area, s.E * s.iz, s.E * s.iy);
                for k in 0..12 {
                    f[k] += t[k];
                }
                f
            }
        }
    }

    /// Section rigidities `(EA, GJ, EIz, EIy)` at `ξ` (prismatic or tapered).
    pub fn rigidities_at(&self, xi: f64) -> [f64; 4] {
        match &self.taper {
            Some(t) => taper_rigidities(&self.section, t, xi),
            None => {
                let s = &self.section;
                [s.E * s.area, s.G * s.j, s.E * s.iz, s.E * s.iy]
            }
        }
    }
}

/// A point (diagonal) or general (full 6×6) spring at a node, in the
/// node's DOF axes (global, or the node local axes when set).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeSpring3D {
    /// Node index.
    pub node: usize,
    /// Stiffness matrix `[ux, uy, uz, rx, ry, rz]` (N/m, N·m/rad).
    pub k: [[f64; 6]; 6],
    /// Compression-only / tension-only flag carried for the nonlinear
    /// phase; the linear solver treats the spring as linear.
    pub only: SpringDirection,
}

/// Direction restriction of a spring / link (Civil NX *Point Spring* type).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpringDirection {
    /// Linear in both directions.
    #[default]
    Linear,
    /// Compression only (needs a nonlinear solve; treated as linear here).
    CompressionOnly,
    /// Tension only (needs a nonlinear solve; treated as linear here).
    TensionOnly,
}

/// Elastic or rigid link between two nodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Link3D {
    /// Six springs in the link's local axes (x from i to j; global axes for
    /// coincident nodes), acting at the link midpoint through rigid arms.
    Elastic {
        node_i: usize,
        node_j: usize,
        /// `[SDx, SDy, SDz, SRx, SRy, SRz]`.
        k: [f64; 6],
        ref_vec: [f64; 3],
        only: SpringDirection,
    },
    /// Rigid link (master–slave): the slave follows the master's rigid-body
    /// motion in the selected DOFs, `u_s = u_m + θ_m × (x_s − x_m)` and
    /// `θ_s = θ_m`.  Enforced **exactly** by eliminating the slave DOFs
    /// (`K_r = Cᵀ K C`); chains (a master that is itself a slave) are
    /// resolved, cycles, doubly-constrained or restrained slave DOFs are
    /// rejected.
    Rigid {
        master: usize,
        slave: usize,
        /// `[ux, uy, uz, rx, ry, rz]` coupled.
        dofs: [bool; 6],
    },
}

/// B3b linear constraint (Civil NX *Linear Constraints* subset):
/// one slave DOF expressed as a linear combination of other DOFs,
/// `u[slave] = Σ coeff · u[term]`, with **no constant term**.
/// Node indices are solver indices; DOFs are `0..6`
/// (`[ux, uy, uz, rx, ry, rz]`) in each node's own frame (node
/// local axes when set, else global) — the same convention as
/// supports and springs.  Enforced exactly by elimination
/// (`K_r = Cᵀ K C`), merged with the rigid-link rows into one
/// direct table so chains (a term that is itself a slave, of a
/// rigid link or another linear constraint), cycles and doubly
/// constrained slave DOFs are resolved / rejected uniformly.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearConstraint3D {
    pub slave_node: usize,
    pub slave_dof: usize,
    /// `(node, dof, coefficient)` terms; coefficients finite, ≠ 0.
    pub terms: Vec<(usize, usize, f64)>,
}

pub(crate) fn link_axes(
    pi: (f64, f64, f64),
    pj: (f64, f64, f64),
    ref_vec: [f64; 3],
) -> [[f64; 3]; 3] {
    let d = [pj.0 - pi.0, pj.1 - pi.1, pj.2 - pi.2];
    let l = d[0].hypot(d[1]).hypot(d[2]);
    if l < 1e-12 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let x = [d[0] / l, d[1] / l, d[2] / l];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let mut z = cross(x, ref_vec);
    let mut n = z[0].hypot(z[1]).hypot(z[2]);
    if n < 1e-9 {
        let alt = if x[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        z = cross(x, alt);
        n = z[0].hypot(z[1]).hypot(z[2]);
    }
    let z = [z[0] / n, z[1] / n, z[2] / n];
    let y = cross(z, x);
    [x, y, z]
}

/// 12×12 global stiffness of six springs `k` (local axes `r`) acting on the
/// relative motion of two points: `[[S, −S], [−S, S]]`, `S = Rᵀ k R`.
fn spring_pair_matrix(r: &[[f64; 3]; 3], k: [f64; 6]) -> [[f64; 12]; 12] {
    let mut s = [[0.0; 6]; 6];
    for blk in 0..2 {
        for a in 0..3 {
            for c in 0..3 {
                let mut v = 0.0;
                for m in 0..3 {
                    v += r[m][a] * k[blk * 3 + m] * r[m][c];
                }
                s[blk * 3 + a][blk * 3 + c] = v;
            }
        }
    }
    let mut out = [[0.0; 12]; 12];
    for a in 0..6 {
        for c in 0..6 {
            out[a][c] = s[a][c];
            out[6 + a][6 + c] = s[a][c];
            out[a][6 + c] = -s[a][c];
            out[6 + a][c] = -s[a][c];
        }
    }
    out
}

impl FrameModel3D {
    fn check_node(&self, n: usize) -> Result<(), FemError> {
        if n >= self.nodes.len() {
            return Err(FemError::InvalidNode(format!(
                "node {n} out of bounds (max {})",
                self.nodes.len().saturating_sub(1)
            )));
        }
        Ok(())
    }

    fn check_member(&self, m: usize) -> Result<(), FemError> {
        if m >= self.members.len() {
            return Err(FemError::InvalidMember(format!(
                "member {m} out of bounds (max {})",
                self.members.len().saturating_sub(1)
            )));
        }
        Ok(())
    }

    /// Make member `member_idx` non-prismatic (see [`Taper3D`]).
    pub fn set_member_taper(
        &mut self,
        member_idx: usize,
        taper: Option<Taper3D>,
    ) -> Result<(), FemError> {
        self.check_member(member_idx)?;
        if let Some(t) = &taper {
            t.section_j.validate()?;
        }
        self.members[member_idx].set_taper(taper);
        Ok(())
    }

    /// Rigid end offsets of member `member_idx` (global vectors).
    pub fn set_member_offsets(
        &mut self,
        member_idx: usize,
        offsets: [[f64; 3]; 2],
    ) -> Result<(), FemError> {
        self.check_member(member_idx)?;
        if offsets.iter().flatten().any(|v| !v.is_finite()) {
            return Err(FemError::InvalidInput("end offsets must be finite".into()));
        }
        self.members[member_idx].set_offsets(offsets);
        Ok(())
    }

    /// Node local axes: rows of `r` are the local x, y, z axes in global
    /// coordinates (orthonormalised).  Supports, springs and nodal loads of
    /// the node then act in these axes; results are reported in global axes.
    pub fn set_node_axes(&mut self, node_idx: usize, r: [[f64; 3]; 3]) -> Result<(), FemError> {
        self.check_node(node_idx)?;
        let n0 = r[0][0].hypot(r[0][1]).hypot(r[0][2]);
        if !(n0.is_finite() && n0 > 0.0) {
            return Err(FemError::InvalidInput(
                "node axis x must be a nonzero vector".into(),
            ));
        }
        let ax = link_axes((0.0, 0.0, 0.0), (r[0][0], r[0][1], r[0][2]), r[1]);
        // link_axes builds z = x × ref; we want y close to r[1], so use
        // ref = y and take (x, y, z) with y = z × x.
        self.node_axes.retain(|(n, _)| *n != node_idx);
        self.node_axes.push((node_idx, ax));
        Ok(())
    }

    /// Node local axes, if set.
    pub fn node_axes(&self, node_idx: usize) -> Option<[[f64; 3]; 3]> {
        self.node_axes
            .iter()
            .find(|(n, _)| *n == node_idx)
            .map(|(_, r)| *r)
    }

    /// Add a point spring (diagonal stiffnesses) at a node.
    pub fn add_point_spring(
        &mut self,
        node_idx: usize,
        k: [f64; 6],
        only: SpringDirection,
    ) -> Result<(), FemError> {
        let mut m = [[0.0; 6]; 6];
        for a in 0..6 {
            m[a][a] = k[a];
        }
        self.add_general_spring(node_idx, m, only)
    }

    /// Add a general (full symmetric 6×6) spring at a node.
    pub fn add_general_spring(
        &mut self,
        node_idx: usize,
        k: [[f64; 6]; 6],
        only: SpringDirection,
    ) -> Result<(), FemError> {
        self.check_node(node_idx)?;
        for a in 0..6 {
            if k[a][a] < 0.0 {
                return Err(FemError::InvalidInput(
                    "spring stiffness must be non-negative".into(),
                ));
            }
            for c in 0..6 {
                if !k[a][c].is_finite()
                    || (k[a][c] - k[c][a]).abs() > 1e-9 * (k[a][c].abs() + k[c][a].abs())
                {
                    return Err(FemError::InvalidInput(
                        "spring matrix must be finite and symmetric".into(),
                    ));
                }
            }
        }
        self.springs.push(NodeSpring3D {
            node: node_idx,
            k,
            only,
        });
        Ok(())
    }

    /// Add an elastic or rigid link.
    pub fn add_link(&mut self, link: Link3D) -> Result<(), FemError> {
        match link {
            Link3D::Elastic {
                node_i, node_j, k, ..
            } => {
                self.check_node(node_i)?;
                self.check_node(node_j)?;
                if node_i == node_j || k.iter().any(|v| !v.is_finite() || *v < 0.0) {
                    return Err(FemError::InvalidInput(
                        "elastic link needs two nodes and k ≥ 0".into(),
                    ));
                }
            }
            Link3D::Rigid { master, slave, .. } => {
                self.check_node(master)?;
                self.check_node(slave)?;
                if master == slave {
                    return Err(FemError::InvalidInput(
                        "rigid link master and slave must differ".into(),
                    ));
                }
            }
        }
        self.links.push(link);
        Ok(())
    }

    /// Add a B3b linear constraint (see [`LinearConstraint3D`]).
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] for an out-of-range DOF, no terms,
    /// a zero / non-finite coefficient, a repeated term DOF, or the
    /// slave DOF appearing among its own terms.  A slave DOF that
    /// is already constrained (rigid link or another linear
    /// constraint) and constraint cycles are rejected when the
    /// constraint table is built ([`FrameModel3D::constraints`],
    /// i.e. at solver construction), where all rows are visible.
    pub fn add_linear_constraint(
        &mut self,
        constraint: LinearConstraint3D,
    ) -> Result<(), FemError> {
        self.check_node(constraint.slave_node)?;
        if constraint.slave_dof >= 6 {
            return Err(FemError::InvalidInput(format!(
                "linear constraint slave DOF {} out of range (0..6)",
                constraint.slave_dof
            )));
        }
        if constraint.terms.is_empty() {
            return Err(FemError::InvalidInput(
                "linear constraint needs at least one term".into(),
            ));
        }
        let mut seen: Vec<(usize, usize)> = Vec::new();
        for &(node, dof, coeff) in &constraint.terms {
            self.check_node(node)?;
            if dof >= 6 {
                return Err(FemError::InvalidInput(format!(
                    "linear constraint term DOF {dof} out of range (0..6)"
                )));
            }
            if !coeff.is_finite() || coeff == 0.0 {
                return Err(FemError::InvalidInput(
                    "linear constraint coefficients must be finite and non-zero".into(),
                ));
            }
            if node == constraint.slave_node && dof == constraint.slave_dof {
                return Err(FemError::InvalidInput(
                    "linear constraint slave DOF cannot be its own term".into(),
                ));
            }
            if seen.contains(&(node, dof)) {
                return Err(FemError::InvalidInput(format!(
                    "linear constraint repeats term node {node} {}",
                    DOF_NAMES[dof]
                )));
            }
            seen.push((node, dof));
        }
        self.linear_constraints.push(constraint);
        Ok(())
    }

    /// B3b linear constraints.
    pub fn linear_constraints(&self) -> &[LinearConstraint3D] {
        &self.linear_constraints
    }

    /// Member loads.
    pub fn member_loads(&self) -> &[FrameMemberLoad] {
        &self.member_loads
    }

    /// Nodal loads `(node, dof, value)` in node frames.
    pub fn nodal_forces(&self) -> &[(usize, usize, f64)] {
        &self.nodal_forces
    }

    /// Springs at nodes.
    pub fn springs(&self) -> &[NodeSpring3D] {
        &self.springs
    }

    /// Scale the whole 6×6 stiffness matrix of spring `idx` by
    /// `factor` (B1a compression-only surface-spring iteration: a
    /// lifted face spring keeps only `slack_factor` of its rank-1
    /// normal stiffness so its node stays connected; the generated
    /// springs are pure normal, so whole-matrix scaling is exact).
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] for an unknown spring or a factor
    /// that is not finite and positive.
    pub fn scale_spring(&mut self, idx: usize, factor: f64) -> Result<(), FemError> {
        if !(factor.is_finite() && factor > 0.0) {
            return Err(FemError::InvalidInput(format!(
                "spring factor must be finite and > 0, got {factor}"
            )));
        }
        let s = self
            .springs
            .get_mut(idx)
            .ok_or_else(|| FemError::InvalidInput(format!("spring {idx} does not exist")))?;
        for row in &mut s.k {
            for v in row.iter_mut() {
                *v *= factor;
            }
        }
        Ok(())
    }

    /// Replace the 6×6 stiffness matrix of spring `idx` (node DOF
    /// axes).  B2a generic one-way iteration: a released component
    /// is rebuilt per component (point springs: diagonal entry ×
    /// slack; general springs: `D·K·D`, `D = diag(√f)`), so the
    /// remaining directions keep their stiffness.  Same validation
    /// as [`FrameModel3D::add_general_spring`] (finite, symmetric,
    /// diagonal ≥ 0); the direction flag is kept.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] for an unknown spring or an
    /// invalid matrix.
    pub fn set_spring_stiffness(&mut self, idx: usize, k: [[f64; 6]; 6]) -> Result<(), FemError> {
        for a in 0..6 {
            if k[a][a] < 0.0 {
                return Err(FemError::InvalidInput(
                    "spring stiffness must be non-negative".into(),
                ));
            }
            for c in 0..6 {
                if !k[a][c].is_finite()
                    || (k[a][c] - k[c][a]).abs() > 1e-9 * (k[a][c].abs() + k[c][a].abs())
                {
                    return Err(FemError::InvalidInput(
                        "spring matrix must be finite and symmetric".into(),
                    ));
                }
            }
        }
        let s = self
            .springs
            .get_mut(idx)
            .ok_or_else(|| FemError::InvalidInput(format!("spring {idx} does not exist")))?;
        s.k = k;
        Ok(())
    }

    /// Replace the six local stiffnesses of **elastic** link `idx`
    /// (B2a generic one-way iteration: released components keep
    /// `k_a × slack`).  A rigid link has no stiffness to replace.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] for an unknown link, a rigid link
    /// or a negative / non-finite stiffness.
    pub fn set_link_stiffness(&mut self, idx: usize, k_new: [f64; 6]) -> Result<(), FemError> {
        if k_new.iter().any(|v| !(v.is_finite() && *v >= 0.0)) {
            return Err(FemError::InvalidInput(
                "elastic link stiffness must be finite and ≥ 0".into(),
            ));
        }
        match self.links.get_mut(idx) {
            Some(Link3D::Elastic { k, .. }) => {
                *k = k_new;
                Ok(())
            }
            Some(Link3D::Rigid { .. }) => Err(FemError::InvalidInput(format!(
                "link {idx} is rigid: no stiffness to set"
            ))),
            None => Err(FemError::InvalidInput(format!("link {idx} does not exist"))),
        }
    }

    /// Relative deformation of elastic link `idx` in its local axes
    /// `[δx, δy, δz, θx, θy, θz]` from a **global** displacement
    /// vector (6 DOF per node in storage order, as in
    /// [`FrameAnalysisResult3D::displacements`]).  Single source of
    /// truth for the link kinematics used in assembly: each node's
    /// motion is carried to the link midpoint through the rigid arm
    /// (`u_mid = u + θ × e`, `e = ±(x_j − x_i)/2`), then
    /// `δ = R·(u_mid,j − u_mid,i)`, `θ = R·(θ_j − θ_i)` with `R` the
    /// link axes (x from i to j, z = x × ref; global axes for
    /// coincident nodes).  `δx > 0` is elongation (tension), the B2a
    /// one-way sign convention (`q > 0` = tension / separation).
    /// Node local axes need no handling here because result
    /// displacements are already global.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidInput`] for an unknown or rigid link or a
    /// displacement vector that is too short.
    pub fn elastic_link_deformation(
        &self,
        idx: usize,
        displacements: &[f64],
    ) -> Result<[f64; 6], FemError> {
        let (node_i, node_j, ref_vec) = match self.links.get(idx) {
            Some(Link3D::Elastic {
                node_i,
                node_j,
                ref_vec,
                ..
            }) => (*node_i, *node_j, *ref_vec),
            Some(Link3D::Rigid { .. }) => {
                return Err(FemError::InvalidInput(format!(
                    "link {idx} is rigid: no deformation"
                )));
            }
            None => return Err(FemError::InvalidInput(format!("link {idx} does not exist"))),
        };
        let need = 6 * (node_i.max(node_j) + 1);
        if displacements.len() < need {
            return Err(FemError::InvalidInput(
                "displacement vector too short for link".into(),
            ));
        }
        let pi = self.nodes[node_i].coords();
        let pj = self.nodes[node_j].coords();
        let r = link_axes(pi, pj, ref_vec);
        let half = [
            (pj.0 - pi.0) / 2.0,
            (pj.1 - pi.1) / 2.0,
            (pj.2 - pi.2) / 2.0,
        ];
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let get = |n: usize| -> ([f64; 3], [f64; 3]) {
            let b = n * 6;
            (
                [displacements[b], displacements[b + 1], displacements[b + 2]],
                [
                    displacements[b + 3],
                    displacements[b + 4],
                    displacements[b + 5],
                ],
            )
        };
        let (ui, ti) = get(node_i);
        let (uj, tj) = get(node_j);
        let ai = cross(ti, half);
        let aj = cross(tj, [-half[0], -half[1], -half[2]]);
        let du = [
            uj[0] + aj[0] - ui[0] - ai[0],
            uj[1] + aj[1] - ui[1] - ai[1],
            uj[2] + aj[2] - ui[2] - ai[2],
        ];
        let dt = [tj[0] - ti[0], tj[1] - ti[1], tj[2] - ti[2]];
        let mut out = [0.0; 6];
        for a in 0..3 {
            out[a] = r[a][0] * du[0] + r[a][1] * du[1] + r[a][2] * du[2];
            out[3 + a] = r[a][0] * dt[0] + r[a][1] * dt[1] + r[a][2] * dt[2];
        }
        Ok(out)
    }

    /// Links.
    pub fn links(&self) -> &[Link3D] {
        &self.links
    }

    fn validate_boundary(&self) -> Result<(), FemError> {
        for s in &self.springs {
            self.check_node(s.node)?;
        }
        for (n, _) in &self.node_axes {
            self.check_node(*n)?;
        }
        Ok(())
    }

    /// Rotate a 12-vector (global, element DOF order) into the node frames.
    fn to_node_frame_vec(&self, m: &FrameElement3D, f: [f64; 12]) -> [f64; 12] {
        // Loads act on the flexible ends: carry them to the nodes (Hᵀ·f).
        let f = if m.has_offsets() {
            let h = rigid_arm_h(m.offsets[0], m.offsets[1]);
            let mut out = [0.0; 12];
            for a in 0..12 {
                for c in 0..12 {
                    out[a] += h[c][a] * f[c];
                }
            }
            out
        } else {
            f
        };
        self.rotate_pair_vec(m.node_i, m.node_j, f)
    }

    fn rotate_pair_vec(&self, ni: usize, nj: usize, mut f: [f64; 12]) -> [f64; 12] {
        for (off, n) in [(0usize, ni), (6usize, nj)] {
            if let Some(r) = self.node_axes(n) {
                for blk in 0..2 {
                    let b = off + blk * 3;
                    let v = [f[b], f[b + 1], f[b + 2]];
                    for a in 0..3 {
                        f[b + a] = r[a][0] * v[0] + r[a][1] * v[1] + r[a][2] * v[2];
                    }
                }
            }
        }
        f
    }

    /// `Q K Qᵀ` with `Q` the node rotations of the two element nodes.
    fn rotate_pair_matrix(&self, ni: usize, nj: usize, k: [[f64; 12]; 12]) -> [[f64; 12]; 12] {
        if self.node_axes(ni).is_none() && self.node_axes(nj).is_none() {
            return k;
        }
        let mut q = [[0.0; 12]; 12];
        for (off, n) in [(0usize, ni), (6usize, nj)] {
            let r =
                self.node_axes(n)
                    .unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
            for blk in 0..2 {
                let b = off + blk * 3;
                for a in 0..3 {
                    for c in 0..3 {
                        q[b + a][b + c] = r[a][c];
                    }
                }
            }
        }
        // Q K Qᵀ = (Qᵀ)ᵀ K (Qᵀ)
        let mut qt = [[0.0; 12]; 12];
        for a in 0..12 {
            for c in 0..12 {
                qt[a][c] = q[c][a];
            }
        }
        congruence(&qt, &k)
    }

    /// Rotate node-frame DOF values of nodes with local axes back to global.
    fn node_frame_to_global(&self, v: &mut [f64]) {
        for (n, r) in &self.node_axes {
            for blk in 0..2 {
                let b = n * 6 + blk * 3;
                let x = [v[b], v[b + 1], v[b + 2]];
                for a in 0..3 {
                    v[b + a] = r[0][a] * x[0] + r[1][a] * x[1] + r[2][a] * x[2];
                }
            }
        }
    }

    /// Member stiffness as assembled: releases, rigid offsets, node axes.
    #[allow(dead_code)]
    fn member_assembly_matrix(&self, m: &FrameElement3D) -> Result<[[f64; 12]; 12], FemError> {
        self.member_assembly_matrix_n(m, 0.0)
    }

    /// Member stiffness as assembled, plus the geometric stiffness of the
    /// axial force `n` (tension +).  Releases condense `k + k_G` jointly.
    pub(crate) fn member_assembly_matrix_n(
        &self,
        m: &FrameElement3D,
        n: f64,
    ) -> Result<[[f64; 12]; 12], FemError> {
        let pn_i = self.nodes[m.node_i].coords();
        let pn_j = self.nodes[m.node_j].coords();
        let (pi, pj) = m.flexible_ends(pn_i, pn_j);
        if n == 0.0 {
            let mut k = m.global_stiffness(pi, pj)?;
            if m.has_offsets() {
                k = congruence(&rigid_arm_h(m.offsets[0], m.offsets[1]), &k);
            }
            return Ok(self.rotate_pair_matrix(m.node_i, m.node_j, k));
        }
        let mut k = m.local_stiffness(pi, pj)?;
        let kg = m.geometric_stiffness_local(n, m.length(pi, pj));
        for (r, kr) in k.iter_mut().zip(kg.iter()) {
            for (x, y) in r.iter_mut().zip(kr.iter()) {
                *x += y;
            }
        }
        let k = m.condense_matrix(k);
        self.local_to_assembly(m, &k, pi, pj)
    }

    /// Carry a 12×12 **local** element matrix to the assembled frame:
    /// `Tᵀ·A·T`, rigid end offsets (`Hᵀ·…·H`), node local axes.
    pub(crate) fn local_to_assembly(
        &self,
        m: &FrameElement3D,
        a: &[[f64; 12]; 12],
        pi: (f64, f64, f64),
        pj: (f64, f64, f64),
    ) -> Result<[[f64; 12]; 12], FemError> {
        let t = m.transformation_matrix(pi, pj)?;
        let mut k = congruence(&t, a);
        if m.has_offsets() {
            k = congruence(&rigid_arm_h(m.offsets[0], m.offsets[1]), &k);
        }
        Ok(self.rotate_pair_matrix(m.node_i, m.node_j, k))
    }

    fn scatter(&self, k_global: &mut SparseMatrix, ni: usize, nj: usize, k: &[[f64; 12]; 12]) {
        let map: Vec<usize> = (0..6)
            .map(|d| self.dof_index(ni, d))
            .chain((0..6).map(|d| self.dof_index(nj, d)))
            .collect();
        for a in 0..12 {
            for c in 0..12 {
                if k[a][c] != 0.0 {
                    k_global.add(map[a], map[c], k[a][c]);
                }
            }
        }
    }

    /// Add springs and links to the global stiffness.
    fn assemble_boundary(
        &self,
        k_global: &mut SparseMatrix,
        max_diag: f64,
    ) -> Result<(), FemError> {
        for s in &self.springs {
            for a in 0..6 {
                for c in 0..6 {
                    if s.k[a][c] != 0.0 {
                        k_global.add(
                            self.dof_index(s.node, a),
                            self.dof_index(s.node, c),
                            s.k[a][c],
                        );
                    }
                }
            }
        }
        let _ = max_diag;
        for link in &self.links {
            let (ni, nj, k12) = match *link {
                Link3D::Elastic {
                    node_i,
                    node_j,
                    k,
                    ref_vec,
                    ..
                } => {
                    let pi = self.nodes[node_i].coords();
                    let pj = self.nodes[node_j].coords();
                    let r = link_axes(pi, pj, ref_vec);
                    let half = [
                        (pj.0 - pi.0) / 2.0,
                        (pj.1 - pi.1) / 2.0,
                        (pj.2 - pi.2) / 2.0,
                    ];
                    let h = rigid_arm_h(half, [-half[0], -half[1], -half[2]]);
                    (node_i, node_j, congruence(&h, &spring_pair_matrix(&r, k)))
                }
                // Rigid links are exact constraints, see `rigid_constraints`.
                Link3D::Rigid { .. } => continue,
            };
            let k12 = self.rotate_pair_matrix(ni, nj, k12);
            self.scatter(k_global, ni, nj, &k12);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Civil NX P5: exact rigid-link (master–slave) constraints.
// ---------------------------------------------------------------------------

const DOF_NAMES: [&str; 6] = ["DX", "DY", "DZ", "RX", "RY", "RZ"];

/// `K_r = Cᵀ K C`, `f_r = Cᵀ f` for `u = C·u_independent` (independent DOFs
/// keep their own index; dependent rows / columns become empty).
fn reduce_by_constraints(
    k: &SparseMatrix,
    f: &[f64],
    dependent: &[Option<Vec<(usize, f64)>>],
) -> (SparseMatrix, Vec<f64>) {
    let n = k.n;
    let ident: Vec<Vec<(usize, f64)>> = (0..n).map(|i| vec![(i, 1.0)]).collect();
    let terms = |i: usize| -> &[(usize, f64)] {
        match &dependent[i] {
            Some(t) => t,
            None => &ident[i],
        }
    };
    let mut kr = SparseMatrix::new(n);
    let (row_ptr, cols, vals) = k.csr_data();
    for i in 0..n {
        for idx in row_ptr[i]..row_ptr[i + 1] {
            let (j, v) = (cols[idx], vals[idx]);
            if v == 0.0 {
                continue;
            }
            for &(a, ca) in terms(i) {
                for &(b, cb) in terms(j) {
                    kr.add(a, b, ca * cb * v);
                }
            }
        }
    }
    kr.compress();
    let mut fr = vec![0.0; n];
    for (i, &fi) in f.iter().enumerate() {
        if fi != 0.0 {
            for &(a, c) in terms(i) {
                fr[a] += c * fi;
            }
        }
    }
    (kr, fr)
}

/// Per-DOF master–slave rows: `Some(terms)` expresses a dependent DOF as
/// `Σ c·u_a` over independent DOFs; `None` for an independent DOF.
pub type DependentDofs = Vec<Option<Vec<(usize, f64)>>>;

/// Owner of a direct constraint row (V2b constraint-force recovery):
/// the rigid link (index into [`FrameModel3D::links`]) or linear
/// constraint (index into [`FrameModel3D::linear_constraints`])
/// that constrains the slave DOF.  Every slave DOF has at most one
/// owner (doubly-constrained slaves are rejected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConstraintOwner {
    RigidLink(usize),
    LinearConstraint(usize),
}

/// One direct (unresolved) constraint row `u[slave] = Σ coeff ·
/// u[term]`, DOFs in node frames (node local axes when set, else
/// global).  Terms may themselves be slave DOFs (chains).
#[derive(Debug, Clone, PartialEq)]
pub struct DirectConstraintRow {
    pub slave_node: usize,
    pub slave_dof: usize,
    /// `(node, dof, coefficient)` terms.
    pub terms: Vec<(usize, usize, f64)>,
    pub owner: ConstraintOwner,
}

/// Recovered constraint force of one slave DOF (V2b): the force /
/// moment the constraint exerts **on the slave node**, in the slave
/// node's frame (global axes when it has no local axes).  The
/// master support reaction already includes this force through the
/// `Cᵀ` residual merge — adding the two double-counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstraintForce3D {
    pub slave_node: usize,
    pub slave_dof: usize,
    pub owner: ConstraintOwner,
    pub force: f64,
}

/// Constraint multipliers `μ` from the full residual `r = K·u − f`
/// (node frames) and the direct constraint rows, by chain
/// back-substitution.  With constraint rows `b_g = e_g − Σ C·e_a`,
/// equilibrium is `K·u = f + Bᵀμ`, so at a slave DOF
/// `r_g = μ_g − Σ_{h ∋ g} C_hg·μ_h` (the downstream constraints
/// whose terms include `g` also exert force on it), hence
/// `μ_g = r_g + Σ C_hg·μ_h`, evaluated downstream-first.  `μ_g` is
/// the force the constraint exerts on the slave DOF.  Returns one
/// multiplier per row, in row order.
pub fn constraint_multipliers(
    rows: &[DirectConstraintRow],
    residual: &[f64],
) -> Result<Vec<f64>, FemError> {
    // Downstream rows per slave DOF: (row index, coefficient).
    let mut downstream: std::collections::HashMap<usize, Vec<(usize, f64)>> = Default::default();
    for (h, row) in rows.iter().enumerate() {
        for &(node, dof, coeff) in &row.terms {
            downstream
                .entry(node * 6 + dof)
                .or_default()
                .push((h, coeff));
        }
    }
    fn solve(
        g: usize,
        rows: &[DirectConstraintRow],
        residual: &[f64],
        downstream: &std::collections::HashMap<usize, Vec<(usize, f64)>>,
        memo: &mut [Option<f64>],
        visiting: &mut [bool],
    ) -> Result<f64, FemError> {
        if let Some(mu) = memo[g] {
            return Ok(mu);
        }
        if visiting[g] {
            return Err(FemError::InvalidModel(
                "constraints form a cycle (constraint-force recovery)".into(),
            ));
        }
        visiting[g] = true;
        let row = &rows[g];
        let slave = row.slave_node * 6 + row.slave_dof;
        let mut mu = residual.get(slave).copied().unwrap_or(0.0);
        if let Some(down) = downstream.get(&slave) {
            for &(h, coeff) in down {
                mu += coeff * solve(h, rows, residual, downstream, memo, visiting)?;
            }
        }
        visiting[g] = false;
        memo[g] = Some(mu);
        Ok(mu)
    }
    let mut memo = vec![None; rows.len()];
    let mut visiting = vec![false; rows.len()];
    (0..rows.len())
        .map(|g| solve(g, rows, residual, &downstream, &mut memo, &mut visiting))
        .collect()
}

impl FrameModel3D {
    /// Master–slave constraint rows of all rigid links **and** B3b
    /// linear constraints, merged into one direct table and chains
    /// resolved to independent DOFs (a linear-constraint term may be
    /// a rigid-link slave and vice versa).  DOFs are in node frames
    /// (global, or the node local axes when set).  Returns an empty
    /// vector when the model has neither.
    ///
    /// # Errors
    ///
    /// [`FemError::InvalidModel`] for a slave DOF constrained twice
    /// (two rigid links, two linear constraints, or one of each), a
    /// cyclic chain, or a partial translation / rotation mask on a
    /// rigid-link slave that has node local axes (its node-frame
    /// DOFs mix global directions).
    pub fn constraints(&self) -> Result<DependentDofs, FemError> {
        if self.linear_constraints.is_empty()
            && !self.links.iter().any(|l| matches!(l, Link3D::Rigid { .. }))
        {
            return Ok(Vec::new());
        }
        let n = self.n_dof();
        let (direct, _owners) = self.direct_constraint_table()?;

        // Resolve chains: substitute dependent masters until only
        // independent DOFs remain.  0 = unvisited, 1 = in progress, 2 = done.
        let mut state = vec![0u8; n];
        let mut resolved: Vec<Option<Vec<(usize, f64)>>> = vec![None; n];
        fn expand(
            g: usize,
            direct: &[Option<Vec<(usize, f64)>>],
            state: &mut [u8],
            resolved: &mut [Option<Vec<(usize, f64)>>],
        ) -> Result<(), FemError> {
            if state[g] == 2 || direct[g].is_none() {
                return Ok(());
            }
            if state[g] == 1 {
                return Err(FemError::InvalidModel(format!(
                    "constraints form a cycle through node {} {} \
                     (rigid link / linear constraint)",
                    g / 6,
                    DOF_NAMES[g % 6]
                )));
            }
            state[g] = 1;
            let mut acc: std::collections::BTreeMap<usize, f64> = std::collections::BTreeMap::new();
            for &(a, c) in direct[g].as_ref().into_iter().flatten() {
                if direct[a].is_some() {
                    expand(a, direct, state, resolved)?;
                    for &(b, cb) in resolved[a].as_ref().into_iter().flatten() {
                        *acc.entry(b).or_insert(0.0) += c * cb;
                    }
                } else {
                    *acc.entry(a).or_insert(0.0) += c;
                }
            }
            resolved[g] = Some(acc.into_iter().filter(|&(_, v)| v != 0.0).collect());
            state[g] = 2;
            Ok(())
        }
        for g in 0..n {
            expand(g, &direct, &mut state, &mut resolved)?;
        }
        Ok(resolved)
    }

    /// Direct (unresolved) constraint table plus the owner of each
    /// slave DOF (V2b: constraint-force recovery needs the direct
    /// rows and their owners; [`Self::constraints`] resolves chains
    /// away).  Same validation as `constraints`.
    fn direct_constraint_table(
        &self,
    ) -> Result<(DependentDofs, Vec<Option<ConstraintOwner>>), FemError> {
        let n = self.n_dof();
        let id3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mut direct: DependentDofs = vec![None; n];
        let mut owners: Vec<Option<ConstraintOwner>> = vec![None; n];
        for (link_index, link) in self.links.iter().enumerate() {
            let Link3D::Rigid {
                master,
                slave,
                dofs,
            } = *link
            else {
                continue;
            };
            self.check_node(master)?;
            self.check_node(slave)?;
            if master == slave {
                return Err(FemError::InvalidModel(
                    "rigid link master and slave must differ".into(),
                ));
            }
            let pm = self.nodes[master].coords();
            let ps = self.nodes[slave].coords();
            let e = [ps.0 - pm.0, ps.1 - pm.1, ps.2 - pm.2];
            let slave_axes = self.node_axes(slave);
            if slave_axes.is_some() {
                for blk in 0..2 {
                    let cnt = dofs[blk * 3..blk * 3 + 3].iter().filter(|b| **b).count();
                    if cnt != 0 && cnt != 3 {
                        return Err(FemError::InvalidModel(format!(
                            "rigid link slave node {slave} has node local axes: couple all three \
                             {} or none",
                            if blk == 0 {
                                "translations"
                            } else {
                                "rotations"
                            }
                        )));
                    }
                }
            }
            // Global map u_s = G·u_m, G = [[I, −[e]×], [0, I]].
            let sk = skew(e);
            let mut g = [[0.0; 6]; 6];
            for (k, row) in g.iter_mut().enumerate() {
                row[k] = 1.0;
            }
            for r in 0..3 {
                for c in 0..3 {
                    g[r][3 + c] = -sk[r][c];
                }
            }
            // Node frames: u^n = Q·u^g (Q = diag(R, R), rows of R = axes).
            let rm = self.node_axes(master).unwrap_or(id3);
            let rs = slave_axes.unwrap_or(id3);
            let q = |r: &[[f64; 3]; 3], a: usize, c: usize| -> f64 {
                if a / 3 == c / 3 { r[a % 3][c % 3] } else { 0.0 }
            };
            // M = Q_s · G · Q_mᵀ
            #[allow(clippy::needless_range_loop)]
            let m6 = {
                let mut m6 = [[0.0; 6]; 6];
                for a in 0..6 {
                    for c in 0..6 {
                        let mut v = 0.0;
                        for p in 0..6 {
                            let qs = q(&rs, a, p);
                            if qs == 0.0 {
                                continue;
                            }
                            for t in 0..6 {
                                v += qs * g[p][t] * q(&rm, c, t);
                            }
                        }
                        m6[a][c] = v;
                    }
                }
                m6
            };
            for d in 0..6 {
                if !dofs[d] {
                    continue;
                }
                let gd = self.dof_index(slave, d);
                if direct[gd].is_some() {
                    return Err(FemError::InvalidModel(format!(
                        "node {slave} {} is constrained more than once \
                         (rigid link / linear constraint)",
                        DOF_NAMES[d]
                    )));
                }
                let row: Vec<(usize, f64)> = (0..6)
                    .filter(|&c| m6[d][c] != 0.0)
                    .map(|c| (self.dof_index(master, c), m6[d][c]))
                    .collect();
                direct[gd] = Some(row);
                owners[gd] = Some(ConstraintOwner::RigidLink(link_index));
            }
        }

        // B3b linear constraints join the same direct table, so the
        // chain resolution / cycle detection below covers mixed
        // rigid + linear chains and duplicate slaves uniformly.
        for (constraint_index, c) in self.linear_constraints.iter().enumerate() {
            self.check_node(c.slave_node)?;
            if c.slave_dof >= 6 || c.terms.is_empty() {
                return Err(FemError::InvalidModel(
                    "linear constraint needs a slave DOF in 0..6 and at least one term".into(),
                ));
            }
            let gd = self.dof_index(c.slave_node, c.slave_dof);
            if direct[gd].is_some() {
                return Err(FemError::InvalidModel(format!(
                    "node {} {} is constrained more than once \
                     (rigid link / linear constraint)",
                    c.slave_node, DOF_NAMES[c.slave_dof]
                )));
            }
            let mut row: Vec<(usize, f64)> = Vec::with_capacity(c.terms.len());
            for &(node, dof, coeff) in &c.terms {
                self.check_node(node)?;
                if dof >= 6 || !coeff.is_finite() || coeff == 0.0 {
                    return Err(FemError::InvalidModel(
                        "linear constraint terms need a DOF in 0..6 and a finite \
                         non-zero coefficient"
                            .into(),
                    ));
                }
                row.push((self.dof_index(node, dof), coeff));
            }
            direct[gd] = Some(row);
            owners[gd] = Some(ConstraintOwner::LinearConstraint(constraint_index));
        }

        Ok((direct, owners))
    }

    /// Direct constraint rows with owners (V2b), ordered rigid
    /// links first (link order, then slave DOF), then linear
    /// constraints (list order).  Empty when the model has neither.
    pub fn constraint_direct_rows(&self) -> Result<Vec<DirectConstraintRow>, FemError> {
        if self.linear_constraints.is_empty()
            && !self.links.iter().any(|l| matches!(l, Link3D::Rigid { .. }))
        {
            return Ok(Vec::new());
        }
        let (direct, owners) = self.direct_constraint_table()?;
        let mut rows: Vec<DirectConstraintRow> = direct
            .iter()
            .enumerate()
            .filter_map(|(gd, terms)| {
                let terms = terms.as_ref()?;
                let owner = owners[gd]?;
                Some(DirectConstraintRow {
                    slave_node: gd / 6,
                    slave_dof: gd % 6,
                    terms: terms.iter().map(|&(a, c)| (a / 6, a % 6, c)).collect(),
                    owner,
                })
            })
            .collect();
        let rank = |o: ConstraintOwner| match o {
            ConstraintOwner::RigidLink(i) => (0, i),
            ConstraintOwner::LinearConstraint(i) => (1, i),
        };
        rows.sort_by_key(|r| (rank(r.owner), r.slave_node, r.slave_dof));
        Ok(rows)
    }

    /// Compatibility alias of [`FrameModel3D::constraints`] (the
    /// table covers rigid links and linear constraints alike).
    pub fn rigid_constraints(&self) -> Result<DependentDofs, FemError> {
        self.constraints()
    }
}

// ---------------------------------------------------------------------------
// Civil NX P6: dynamics, buckling, P-Δ (child module: shares private state).
// ---------------------------------------------------------------------------

#[path = "frame3d_dynamics.rs"]
mod dynamics;
pub use dynamics::*;

// Analysis round: time history, harmonic response, pushover.
#[path = "frame3d_analysis_round.rs"]
mod analysis_round;
pub use analysis_round::*;

// B3b linear-constraint benchmarks (hand-checkable, scope §6).
#[cfg(test)]
#[path = "frame3d_linear_constraint_tests.rs"]
mod linear_constraint_tests;

// Core nonlinear solver: concentrated hinges, gap links, arc-length.
#[path = "nonlinear.rs"]
pub mod nonlinear;

// F2 nonlinear deepening: fibre sections + hysteresis laws.
#[path = "fibre.rs"]
pub mod fibre;

// P8: shift-invert block Lanczos eigen solver used by `dynamics`.
#[path = "frame3d_lanczos.rs"]
mod lanczos;

// Civil NX P7: moving load (influence lines, lane / vehicle envelopes).
#[path = "frame3d_moving.rs"]
pub mod moving;

// Civil NX P8: construction-stage analysis (time-dependent, tendons).
#[path = "frame3d_stage.rs"]
pub mod stage;

// Civil NX P10: cable elements (Ernst, elastic catenary), geometric
// nonlinear cable analysis, Unknown Load Factor, suspension form finding.
#[path = "frame3d_cable.rs"]
pub mod cable;

// Flat shell elements: model storage, loads, assembly, recovery.
#[path = "frame3d_shell.rs"]
mod shell_integration;

// Solid elements: model storage, loads, assembly, recovery.
#[path = "frame3d_solid.rs"]
mod solid_integration;
