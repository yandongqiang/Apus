//! GUI-free post-processing visualisation core (PP1, 2026-12):
//!
//! * **isosurface** (V2b) — marching tetrahedra over the solid
//!   elements at one level of the current solid contour component;
//! * **contour lines** — marching triangles over the drawn plate / solid
//!   surface triangles (`[0,1,2]`, `[0,2,3]` for quads, exactly the
//!   triangles the contour colours), linear interpolation of the
//!   nodal-averaged field, so a line is the level set of what is coloured;
//! * **extrema** — min / max node of a nodal field;
//! * **probe** — sampling along a beam axis (the hover section-force
//!   sampler, so probe numbers equal hover / diagram numbers) or along an
//!   arbitrary polyline over a surface field (barycentric, as hover);
//! * **section-cut resultant** — integration of the internal forces where
//!   a cut plane crosses members and plates: members contribute their
//!   section forces at the crossing station, plates contribute the
//!   membrane / bending / transverse-shear traction integrated along the
//!   intersection segment (2-point Gauss, nodal resultants interpolated).
//!
//! Approximations (labelled partial in the UI): the field is the
//! nodal-averaged contour field (not element Gauss-point values); plate
//! resultants are interpolated from nodal values; solids do not
//! contribute to the section resultant; a cut plane exactly through a
//! node / plate edge is not counted (strict sign change); moment-traction
//! sign follows the element local axes.  The isosurface is a single
//! level of the nodal-averaged field (scalar-then-average for von
//! Mises / principal stresses, the surface-cloud basis), Tet10 uses
//! its four corners only (linear, as the surface triangulation), and
//! the tetrahedron decomposition fans from the element's smallest
//! global node index over boundary triangles whose quad-face diagonal
//! joins the face's smallest global node index to the opposite
//! corner — a rule of the four shared node indices alone, so
//! neighbouring elements (Hex–Hex and Hex–Wedge alike) triangulate a
//! shared face identically and the surface is watertight.  The fan
//! assumes the element is star-shaped about that corner (warped /
//! non-convex solids are partial, as their surface cloud already
//! is).

use structural_analysis::FrameAnalysisResult3D;

use crate::scene::{SectionForces3D, ViewportScene};

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> Option<V3> {
    let l = norm(a);
    (l.is_finite() && l > 1e-300).then(|| scale(a, 1.0 / l))
}
fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, scale(sub(b, a), t))
}

// ── Contour lines ───────────────────────────────────────────────────────

/// One contour-line segment at `level` (model coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContourSegment {
    pub a: V3,
    pub b: V3,
    pub level: f64,
}

/// `n` interior contour levels, equally spaced over `[lo, hi]`
/// (`n = 8` → 8 lines at `lo + k·(hi−lo)/9`).  Empty for a degenerate
/// range.
pub fn contour_levels(lo: f64, hi: f64, n: u32) -> Vec<f64> {
    if !(lo.is_finite() && hi.is_finite()) || hi <= lo || n == 0 {
        return Vec::new();
    }
    (1..=n)
        .map(|k| lo + (hi - lo) * k as f64 / (n as f64 + 1.0))
        .collect()
}

/// Marching-triangles contour segments of the nodal field `values` over
/// `faces` (3- or 4-node faces, node indices into `positions`).  Faces
/// with a missing / non-finite corner value are skipped.
pub fn contour_segments(
    faces: &[Vec<usize>],
    positions: &[V3],
    values: &[f64],
    levels: &[f64],
) -> Vec<ContourSegment> {
    let mut out = Vec::new();
    for face in faces {
        let tris: &[[usize; 3]] = match face.len() {
            3 => &[[0, 1, 2]],
            4 => &[[0, 1, 2], [0, 2, 3]],
            _ => continue,
        };
        let Some(corners) = face
            .iter()
            .map(|&n| positions.get(n).copied())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let Some(vals) = face
            .iter()
            .map(|&n| values.get(n).copied().filter(|v| v.is_finite()))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        for t in tris {
            let (p, v) = (
                [corners[t[0]], corners[t[1]], corners[t[2]]],
                [vals[t[0]], vals[t[1]], vals[t[2]]],
            );
            for &level in levels {
                // Edge crossings of the level set (strict sign change, or
                // a corner exactly on the level counted once per edge).
                let mut pts: Vec<V3> = Vec::new();
                for e in 0..3 {
                    let (i, j) = (e, (e + 1) % 3);
                    let (di, dj) = (v[i] - level, v[j] - level);
                    if (di < 0.0 && dj > 0.0) || (di > 0.0 && dj < 0.0) {
                        pts.push(lerp(p[i], p[j], di / (di - dj)));
                    } else if di == 0.0 && dj != 0.0 {
                        pts.push(p[i]);
                    }
                }
                if pts.len() == 2 && norm(sub(pts[0], pts[1])) > 0.0 {
                    out.push(ContourSegment {
                        a: pts[0],
                        b: pts[1],
                        level,
                    });
                }
            }
        }
    }
    out
}

// ── Isosurface (V2b marching tetrahedra) ────────────────────────────────

/// One isosurface triangle (model coordinates); `normal` is the unit
/// gradient direction of the linear field in its tetrahedron (flat
/// shading), pointing toward increasing field values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IsoTriangle {
    pub pts: [V3; 3],
    pub normal: V3,
}

/// Result of [`isosurface`]: the emitted triangles (at most the cap)
/// plus the full generated count, so truncation is explicit, never
/// silent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Isosurface {
    pub triangles: Vec<IsoTriangle>,
    /// Triangles the full surface has (before the cap).
    pub total: usize,
}

impl Isosurface {
    /// Triangles dropped by the cap (`0` = complete surface).
    pub fn truncated(&self) -> usize {
        self.total.saturating_sub(self.triangles.len())
    }
}

/// Boundary triangles of one solid element (global node indices),
/// quad faces split on the diagonal from the face's smallest global
/// node index to the opposite corner — a function of the four shared
/// node indices only, so both elements sharing a face (Hex–Hex,
/// Hex–Wedge) choose the same diagonal.  Tet10 faces list corners
/// only.  Empty for an unknown node count.
pub fn solid_boundary_triangles(nodes: &[usize]) -> Vec<[usize; 3]> {
    let Some(kind) = structural_model::solid::SolidKind::from_node_count(nodes.len()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for face in kind.faces() {
        let g: Vec<usize> = face.iter().map(|&i| nodes[i]).collect();
        match g.len() {
            3 => out.push([g[0], g[1], g[2]]),
            4 => {
                // Diagonal: smallest global index ↔ opposite corner.
                let m = (0..4).min_by_key(|&i| g[i]).unwrap_or(0);
                let at = |k: usize| g[(m + k) % 4];
                out.push([at(0), at(1), at(2)]);
                out.push([at(0), at(2), at(3)]);
            }
            _ => {}
        }
    }
    out
}

/// Tetrahedron decomposition of one solid element (global node
/// indices): fan from the corner with the smallest global index over
/// the boundary triangles not containing it (Hex8 → 6, Wedge6 → 3,
/// Tet4 / Tet10-corner → 1).  The boundary triangulation is
/// [`solid_boundary_triangles`], so shared faces match the neighbour
/// exactly and the isosurface is watertight.  Empty for an unknown
/// node count or repeated corners.
pub fn solid_tetrahedra(nodes: &[usize]) -> Vec<[usize; 4]> {
    let Some(kind) = structural_model::solid::SolidKind::from_node_count(nodes.len()) else {
        return Vec::new();
    };
    let corners = &nodes[..kind.node_count().min(8).min(nodes.len())];
    let corners = if nodes.len() == 10 {
        &nodes[..4]
    } else {
        corners
    };
    let mut sorted = corners.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() != corners.len() {
        return Vec::new();
    }
    let apex = *corners.iter().min().unwrap_or(&0);
    solid_boundary_triangles(nodes)
        .into_iter()
        .filter(|t| !t.contains(&apex))
        .map(|t| [apex, t[0], t[1], t[2]])
        .collect()
}

/// Gradient of the linear field through tet corners `p` / values `v`
/// (`None` for a degenerate tet).
fn tet_gradient(p: &[V3; 4], v: &[f64; 4]) -> Option<V3> {
    let (e1, e2, e3) = (sub(p[1], p[0]), sub(p[2], p[0]), sub(p[3], p[0]));
    let det = dot(e1, cross(e2, e3));
    if !det.is_finite() || det == 0.0 {
        return None;
    }
    let g = add(
        add(
            scale(cross(e2, e3), v[1] - v[0]),
            scale(cross(e3, e1), v[2] - v[0]),
        ),
        scale(cross(e1, e2), v[3] - v[0]),
    );
    Some(scale(g, 1.0 / det))
}

/// Single-level isosurface of the nodal field `values` over the given
/// solid elements (node-index lists into `positions` / `values`),
/// marching tetrahedra with the decomposition of
/// [`solid_tetrahedra`].  Edge crossings are interpolated from the
/// smaller global node index, so a crossing shared by neighbouring
/// tetrahedra is bit-identical (watertight).  Elements with a
/// missing / non-finite corner value are skipped.  At most `cap`
/// triangles are emitted; [`Isosurface::total`] always counts the
/// full surface so the caller can hint the truncation explicitly.
pub fn isosurface<'a>(
    solids: impl Iterator<Item = &'a [usize]>,
    positions: &[V3],
    values: &[f64],
    level: f64,
    cap: usize,
) -> Isosurface {
    let mut out = Isosurface::default();
    if !level.is_finite() {
        return out;
    }
    for nodes in solids {
        for tet in solid_tetrahedra(nodes) {
            let (mut p, mut v) = ([[0.0; 3]; 4], [0.0; 4]);
            let mut ok = true;
            for k in 0..4 {
                match (positions.get(tet[k]), values.get(tet[k])) {
                    (Some(&pos), Some(&val))
                        if pos.iter().all(|c| c.is_finite()) && val.is_finite() =>
                    {
                        p[k] = pos;
                        v[k] = val;
                    }
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            let above: Vec<usize> = (0..4).filter(|&k| v[k] > level).collect();
            if above.is_empty() || above.len() == 4 {
                continue;
            }
            // Crossing of the level set with tet edge (i, j),
            // interpolated from the smaller global node index so
            // neighbours sharing the edge agree bit-for-bit.
            let cross_pt = |i: usize, j: usize| -> V3 {
                let (a, b) = if tet[i] <= tet[j] { (i, j) } else { (j, i) };
                let t = (v[a] - level) / (v[a] - v[b]);
                lerp(p[a], p[b], t)
            };
            let grad = tet_gradient(&p, &v);
            let emit = |pts: [V3; 3], out: &mut Isosurface| {
                let n = cross(sub(pts[1], pts[0]), sub(pts[2], pts[0]));
                if norm(n) == 0.0 {
                    return; // level exactly through a corner: no area
                }
                out.total += 1;
                if out.triangles.len() >= cap {
                    return;
                }
                let normal = grad
                    .and_then(unit)
                    .unwrap_or_else(|| unit(n).unwrap_or([0.0, 0.0, 1.0]));
                // Wind toward increasing field (normal = gradient).
                let pts = if dot(n, normal) < 0.0 {
                    [pts[0], pts[2], pts[1]]
                } else {
                    pts
                };
                out.triangles.push(IsoTriangle { pts, normal });
            };
            if above.len() == 1 || above.len() == 3 {
                let lone = if above.len() == 1 {
                    above[0]
                } else {
                    (0..4).find(|k| !above.contains(k)).unwrap_or(0)
                };
                let others: Vec<usize> = (0..4).filter(|&k| k != lone).collect();
                let pts = [
                    cross_pt(lone, others[0]),
                    cross_pt(lone, others[1]),
                    cross_pt(lone, others[2]),
                ];
                emit(pts, &mut out);
            } else {
                // 2 / 2: quad through the four mixed edges.
                let below: Vec<usize> = (0..4).filter(|k| !above.contains(k)).collect();
                let (a, b, c, d) = (above[0], above[1], below[0], below[1]);
                let (ac, ad, bc, bd) = (
                    cross_pt(a, c),
                    cross_pt(a, d),
                    cross_pt(b, c),
                    cross_pt(b, d),
                );
                emit([ac, bc, bd], &mut out);
                emit([ac, bd, ad], &mut out);
            }
        }
    }
    out
}

// ── Extrema ─────────────────────────────────────────────────────────────

/// A field extremum at a node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extremum {
    pub node: usize,
    pub pos: V3,
    pub value: f64,
}

/// `(min, max)` of the finite nodal values (`None` when there are none).
/// Ties keep the first node.
pub fn field_extrema(positions: &[V3], values: &[f64]) -> Option<(Extremum, Extremum)> {
    let mut lo: Option<Extremum> = None;
    let mut hi: Option<Extremum> = None;
    for (i, (&pos, &value)) in positions.iter().zip(values).enumerate() {
        if !value.is_finite() {
            continue;
        }
        let e = Extremum {
            node: i,
            pos,
            value,
        };
        if lo.is_none_or(|l| value < l.value) {
            lo = Some(e);
        }
        if hi.is_none_or(|h| value > h.value) {
            hi = Some(e);
        }
    }
    Some((lo?, hi?))
}

// ── Surface field + probe ───────────────────────────────────────────────

/// Barycentric weights of `p` over a 3- / 4-corner face (drawn triangles),
/// with the outside measure of the best triangle.  `None` for degenerate
/// faces.
fn bary_weights(corners: &[V3], p: V3) -> Option<(Vec<f64>, f64)> {
    let tris: &[[usize; 3]] = match corners.len() {
        3 => &[[0, 1, 2]],
        4 => &[[0, 1, 2], [0, 2, 3]],
        _ => return None,
    };
    let mut best: Option<(Vec<f64>, f64)> = None;
    for t in tris {
        let (a, b, c) = (corners[t[0]], corners[t[1]], corners[t[2]]);
        let n = cross(sub(b, a), sub(c, a));
        let nn = dot(n, n);
        if nn < 1e-30 {
            continue;
        }
        let l1 = dot(cross(sub(c, b), sub(p, b)), n) / nn;
        let l2 = dot(cross(sub(a, c), sub(p, c)), n) / nn;
        let l3 = 1.0 - l1 - l2;
        let mut w = vec![0.0; corners.len()];
        w[t[0]] = l1;
        w[t[1]] = l2;
        w[t[2]] = l3;
        let outside = (-l1).max(-l2).max(-l3).max(0.0);
        if best.as_ref().is_none_or(|(_, o)| outside < *o) {
            best = Some((w, outside));
        }
    }
    best
}

/// Surface-field value at `p`: barycentric over the containing face
/// (small tolerance for points on a shared edge), `None` when `p` is not
/// on any face.  Linear scan — probe sample counts are small.
pub fn surface_value(faces: &[Vec<usize>], positions: &[V3], values: &[f64], p: V3) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None; // (outside, value)
    for face in faces {
        let Some(corners) = face
            .iter()
            .map(|&n| positions.get(n).copied())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let Some(vals) = face
            .iter()
            .map(|&n| values.get(n).copied().filter(|v| v.is_finite()))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let Some((w, outside)) = bary_weights(&corners, p) else {
            continue;
        };
        if outside <= 1e-9 {
            let v: f64 = w.iter().zip(&vals).map(|(a, b)| a * b).sum();
            if best.is_none_or(|(o, _)| outside < o) {
                best = Some((outside, v));
            }
            if outside == 0.0 {
                break;
            }
        }
    }
    best.map(|(_, v)| v)
}

/// One probe sample: arc length `s` from the polyline start, position and
/// sampled value (`None` off the surface / without a result).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeSample {
    pub s: f64,
    pub pos: V3,
    pub value: Option<f64>,
}

/// `n` evenly spaced (by arc length) samples along a polyline.
pub fn sample_polyline(points: &[V3], n: usize, f: impl Fn(V3) -> Option<f64>) -> Vec<ProbeSample> {
    if points.len() < 2 || n < 2 {
        return Vec::new();
    }
    let mut cum = vec![0.0];
    for w in points.windows(2) {
        cum.push(cum.last().unwrap() + norm(sub(w[1], w[0])));
    }
    let total = *cum.last().unwrap();
    if !(total > 0.0) {
        return Vec::new();
    }
    (0..n)
        .map(|k| {
            let s = total * k as f64 / (n - 1) as f64;
            let seg = cum
                .windows(2)
                .position(|w| s <= w[1])
                .unwrap_or(cum.len() - 2);
            let (s0, s1) = (cum[seg], cum[seg + 1]);
            let t = if s1 > s0 { (s - s0) / (s1 - s0) } else { 0.0 };
            let pos = lerp(points[seg], points[seg + 1], t.clamp(0.0, 1.0));
            ProbeSample {
                s,
                pos,
                value: f(pos),
            }
        })
        .collect()
}

/// Beam section-force component a probe can plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeamComponent {
    N,
    Vy,
    Vz,
    T,
    My,
    Mz,
}

impl BeamComponent {
    pub const ALL: [BeamComponent; 6] = [
        BeamComponent::N,
        BeamComponent::Vy,
        BeamComponent::Vz,
        BeamComponent::T,
        BeamComponent::My,
        BeamComponent::Mz,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BeamComponent::N => "N",
            BeamComponent::Vy => "Vy",
            BeamComponent::Vz => "Vz",
            BeamComponent::T => "T",
            BeamComponent::My => "My",
            BeamComponent::Mz => "Mz",
        }
    }
    pub fn value(self, f: &SectionForces3D) -> f64 {
        match self {
            BeamComponent::N => f.n,
            BeamComponent::Vy => f.vy,
            BeamComponent::Vz => f.vz,
            BeamComponent::T => f.t,
            BeamComponent::My => f.my,
            BeamComponent::Mz => f.mz,
        }
    }
    /// Moment / torque components are moments, the rest forces.
    pub fn is_moment(self) -> bool {
        matches!(
            self,
            BeamComponent::T | BeamComponent::My | BeamComponent::Mz
        )
    }
}

/// `n` section-force samples along member `mi` at stations `x`
/// (the hover sampler: numbers equal hover / diagram values).
pub fn sample_beam(
    scene: &ViewportScene,
    result: &FrameAnalysisResult3D,
    mi: usize,
    n: usize,
) -> Option<Vec<(f64, SectionForces3D)>> {
    if n < 2 {
        return None;
    }
    let l = scene.member_length(mi)?;
    (0..n)
        .map(|k| {
            let xi = k as f64 / (n - 1) as f64;
            scene
                .member_section_forces_closed(mi, xi, result)
                .map(|f| (xi * l, f))
        })
        .collect()
}

/// Probe CSV: `s,x,y,z,value` (SI; empty value off the surface).
pub fn probe_csv(samples: &[ProbeSample]) -> String {
    let mut out = String::from("s,x,y,z,value\n");
    for p in samples {
        let v = p.value.map(|v| format!("{v:.10e}")).unwrap_or_default();
        out.push_str(&format!(
            "{:.10e},{:.10e},{:.10e},{:.10e},{v}\n",
            p.s, p.pos[0], p.pos[1], p.pos[2]
        ));
    }
    out
}

/// Beam-probe CSV: `x,N,Vy,Vz,T,My,Mz` (SI).
pub fn beam_probe_csv(samples: &[(f64, SectionForces3D)]) -> String {
    let mut out = String::from("x,N,Vy,Vz,T,My,Mz\n");
    for (x, f) in samples {
        out.push_str(&format!(
            "{x:.10e},{:.10e},{:.10e},{:.10e},{:.10e},{:.10e},{:.10e}\n",
            f.n, f.vy, f.vz, f.t, f.my, f.mz
        ));
    }
    out
}

// ── Section-cut resultant ───────────────────────────────────────────────

/// Force / moment contributed by one crossed member or plate.  `moment`
/// is about the global origin; [`combine_cut`] moves it to the plane
/// point.  `seg` is the plate intersection segment, `point` the member
/// crossing (or segment midpoint).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutContribution {
    pub force: V3,
    pub moment: V3,
    pub seg: Option<(V3, V3)>,
    pub point: V3,
}

/// Member contribution: section forces `f` at the plane crossing,
/// transformed by the member local axes.  `None` when the member does not
/// strictly cross the plane `dot(n, p) = offset`.
pub fn member_cut(
    pa: V3,
    pb: V3,
    axes: (V3, V3, V3),
    f: &SectionForces3D,
    n: V3,
    offset: f64,
) -> Option<CutContribution> {
    let (da, db) = (dot(n, pa) - offset, dot(n, pb) - offset);
    // Strict crossing, or the I end exactly on the plane with the member
    // on the +n side (counts a node-on-plane once, not twice).
    if !((da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) || (da == 0.0 && db > 0.0)) {
        return None;
    }
    let t = da / (da - db);
    let point = lerp(pa, pb, t);
    let (x, y, z) = axes;
    let force = add(add(scale(x, f.n), scale(y, f.vy)), scale(z, f.vz));
    let mvec = add(add(scale(x, f.t), scale(y, f.my)), scale(z, f.mz));
    Some(CutContribution {
        force,
        moment: add(mvec, cross(point, force)),
        seg: None,
        point,
    })
}

/// Plate intersection segment with the plane (polygon edge crossings,
/// on-plane nodes included).  `None` unless exactly two distinct
/// crossings (partial: a non-convex intersection is not counted; a
/// shared on-plane edge is de-duplicated by the caller).
pub fn plate_cut_segment(corners: &[V3], n: V3, offset: f64) -> Option<(V3, V3)> {
    if corners.len() < 3 {
        return None;
    }
    let mut pts: Vec<V3> = Vec::new();
    for i in 0..corners.len() {
        let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
        let (da, db) = (dot(n, a) - offset, dot(n, b) - offset);
        let p = if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            Some(lerp(a, b, da / (da - db)))
        } else if da == 0.0 && db != 0.0 {
            Some(a)
        } else if db == 0.0 && da != 0.0 {
            Some(b)
        } else {
            None
        };
        if let Some(p) = p
            && pts.iter().all(|q| norm(sub(*q, p)) > 1e-12)
        {
            pts.push(p);
        }
    }
    (pts.len() == 2).then(|| (pts[0], pts[1]))
}

/// Plate contribution: traction of the membrane / bending / transverse
/// shear resultants integrated along the intersection segment.
/// `nodal` = per-corner `[Nx, Ny, Nxy, Mx, My, Mxy, Qx, Qy]` (element
/// local axes `local_axes`, rows x / y / z), interpolated barycentrically
/// and integrated with 2-point Gauss.  The in-plane cut normal points to
/// the `+n` side, so the force is the traction exerted on that face
/// (partial sign convention, see module docs).
pub fn plate_cut(
    corners: &[V3],
    local_axes: [V3; 3],
    nodal: &[[f64; 8]],
    n: V3,
    offset: f64,
) -> Option<CutContribution> {
    if nodal.len() != corners.len() {
        return None;
    }
    let (a, b) = plate_cut_segment(corners, n, offset)?;
    let len = norm(sub(b, a));
    let that = unit(sub(b, a))?;
    let (ax, ay, az) = (local_axes[0], local_axes[1], local_axes[2]);
    let mut mhat = unit(cross(az, that))?;
    if dot(mhat, n) < 0.0 {
        mhat = scale(mhat, -1.0);
    }
    let (mx, my) = (dot(mhat, ax), dot(mhat, ay));
    let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
    for g in [0.5 - 0.5 / 3.0f64.sqrt(), 0.5 + 0.5 / 3.0f64.sqrt()] {
        let p = lerp(a, b, g);
        let (w, _) = bary_weights(corners, p)?;
        let r: [f64; 8] =
            std::array::from_fn(|k| w.iter().zip(nodal).map(|(wi, ri)| wi * ri[k]).sum());
        let (nx, ny, nxy, bmx, bmy, mxy, qx, qy) = (r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7]);
        let t_local = [nx * mx + nxy * my, nxy * mx + ny * my, qx * mx + qy * my];
        let m_local = [bmx * mx + mxy * my, mxy * mx + bmy * my, 0.0];
        let to_global = |v: V3| add(add(scale(ax, v[0]), scale(ay, v[1])), scale(az, v[2]));
        let fg = scale(to_global(t_local), len * 0.5);
        let mg = scale(to_global(m_local), len * 0.5);
        force = add(force, fg);
        moment = add(moment, add(mg, cross(p, fg)));
    }
    Some(CutContribution {
        force,
        moment,
        seg: Some((a, b)),
        point: lerp(a, b, 0.5),
    })
}

/// Combined section resultant about the plane point, decomposed into
/// normal force `N`, shear components `V_u / V_v`, torque `T` and
/// bending components `M_u / M_v` in the plane basis `(u, v, n)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionResultant {
    pub force: V3,
    /// Moment about `plane_point`.
    pub moment: V3,
    pub plane_point: V3,
    pub basis_u: V3,
    pub basis_v: V3,
    pub normal: V3,
    pub n_force: f64,
    pub v_u: f64,
    pub v_v: f64,
    pub t_moment: f64,
    pub m_u: f64,
    pub m_v: f64,
    pub members: usize,
    pub plates: usize,
    /// Registry 209: solids crossed by the cut plane but excluded
    /// from the resultant (partial) — named in the CSV so the sum
    /// is never read as complete.
    pub solids_excluded: usize,
}

/// Orthonormal plane basis `(u, v)` with `u × v = n`.
pub fn plane_basis(n: V3) -> (V3, V3) {
    let a = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(cross(a, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross(n, u);
    (u, v)
}

/// Sum contributions into the section resultant about the plane point
/// `n · offset`.
pub fn combine_cut(
    contribs: &[CutContribution],
    n: V3,
    offset: f64,
    members: usize,
    plates: usize,
    solids_excluded: usize,
) -> SectionResultant {
    let plane_point = scale(n, offset);
    let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
    for c in contribs {
        force = add(force, c.force);
        moment = add(moment, sub(c.moment, cross(plane_point, c.force)));
    }
    let (u, v) = plane_basis(n);
    SectionResultant {
        force,
        moment,
        plane_point,
        basis_u: u,
        basis_v: v,
        normal: n,
        n_force: dot(force, n),
        v_u: dot(force, u),
        v_v: dot(force, v),
        t_moment: dot(moment, n),
        m_u: dot(moment, u),
        m_v: dot(moment, v),
        members,
        plates,
        solids_excluded,
    }
}

/// Section-resultant CSV (SI) plus the along-cut distribution samples
/// `dist` as `(coordinate along u, value)`.
pub fn section_csv(r: &SectionResultant, dist: &[(f64, f64)], component: &str) -> String {
    // Registry 209: solids are excluded from the resultant; the
    // header names that and the crossed-solid count follows.
    let mut out = format!(
        "# Local Direction Force Sum (section-cut resultant, SI): members + plates only — solids are EXCLUDED (partial); {} solid(s) crossed by the cut plane contribute nothing to this sum\nquantity,value\n",
        r.solids_excluded
    );
    for (k, v) in [
        ("N", r.n_force),
        ("V_u", r.v_u),
        ("V_v", r.v_v),
        ("T", r.t_moment),
        ("M_u", r.m_u),
        ("M_v", r.m_v),
        ("Fx", r.force[0]),
        ("Fy", r.force[1]),
        ("Fz", r.force[2]),
        ("Mx", r.moment[0]),
        ("My", r.moment[1]),
        ("Mz", r.moment[2]),
    ] {
        out.push_str(&format!("{k},{v:.10e}\n"));
    }
    out.push_str(&format!("members_crossed,{}\n", r.members));
    out.push_str(&format!("plates_crossed,{}\n", r.plates));
    out.push_str(&format!("solids_crossed_excluded,{}\n", r.solids_excluded));
    out.push_str(&format!("\ncoordinate_u,{component}\n"));
    for (s, v) in dist {
        out.push_str(&format!("{s:.10e},{v:.10e}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> (Vec<V3>, Vec<Vec<usize>>, Vec<f64>) {
        // 2×1 quads over x ∈ [0, 2], y ∈ [0, 1]; field v = x.
        let pos = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [2.0, 1.0, 0.0],
        ];
        let faces = vec![vec![0, 1, 4, 3], vec![1, 2, 5, 4]];
        let vals: Vec<f64> = pos.iter().map(|p| p[0]).collect();
        (pos, faces, vals)
    }

    /// Known field v = x: level 0.5 cuts only the left quad (2 triangle
    /// segments, all at x = 0.5, spanning y ∈ [0, 1]); level 1.5 the
    /// right one; a level outside the range gives nothing.
    #[test]
    fn contour_lines_of_known_field() {
        let (pos, faces, vals) = grid();
        assert_eq!(contour_levels(0.0, 2.0, 3), vec![0.5, 1.0, 1.5]);
        assert!(contour_levels(1.0, 1.0, 8).is_empty());
        let segs = contour_segments(&faces, &pos, &vals, &[0.5]);
        assert_eq!(segs.len(), 2, "{segs:?}");
        let mut ys: Vec<f64> = segs.iter().flat_map(|s| [s.a[1], s.b[1]]).collect();
        ys.sort_by(|a, b| a.total_cmp(b));
        assert!((ys[0] - 0.0).abs() < 1e-12 && (ys[3] - 1.0).abs() < 1e-12);
        for s in &segs {
            assert_eq!(s.level, 0.5);
            assert!((s.a[0] - 0.5).abs() < 1e-12 && (s.b[0] - 0.5).abs() < 1e-12);
        }
        let segs = contour_segments(&faces, &pos, &vals, &[1.5, 3.0]);
        assert_eq!(segs.len(), 2);
        assert!(segs.iter().all(|s| (s.a[0] - 1.5).abs() < 1e-12));
        // NaN corner value: face skipped, no panic.
        let mut bad = vals.clone();
        bad[0] = f64::NAN;
        assert_eq!(contour_segments(&faces, &pos, &bad, &[0.5]).len(), 0);
    }

    /// V2b decomposition: Hex8 → 6 tets, Wedge6 → 3, Tet4 / Tet10
    /// (corners only) → 1; the quad-face diagonal joins the face's
    /// smallest global node to the opposite corner, so two hexes
    /// sharing a face — and a hex / wedge pair sharing a quad face —
    /// triangulate it identically (the watertightness rule).
    #[test]
    fn isosurface_decomposition_and_shared_face_diagonal() {
        assert_eq!(solid_tetrahedra(&[0, 1, 2, 3, 4, 5, 6, 7]).len(), 6);
        assert_eq!(solid_tetrahedra(&[0, 1, 2, 3, 4, 5]).len(), 3);
        assert_eq!(solid_tetrahedra(&[0, 1, 2, 3]).len(), 1);
        // Tet10: mid-edge nodes 4..10 never enter the decomposition.
        let t10 = solid_tetrahedra(&[10, 20, 30, 40, 1, 2, 3, 4, 5, 6]);
        assert_eq!(t10, vec![[10, 20, 30, 40]]);
        assert!(solid_tetrahedra(&[0, 1, 2]).is_empty());
        assert!(solid_tetrahedra(&[0, 1, 2, 2]).is_empty());

        // Diagonal of a quad face = smallest global index to the
        // opposite corner, independent of the cycle start / direction.
        let diag = |nodes: &[usize], face: [usize; 4]| -> (usize, usize) {
            let tris: Vec<[usize; 3]> = solid_boundary_triangles(nodes)
                .into_iter()
                .filter(|t| t.iter().all(|n| face.contains(n)))
                .collect();
            assert_eq!(tris.len(), 2, "{tris:?}");
            let shared: Vec<usize> = tris[0]
                .iter()
                .copied()
                .filter(|n| tris[1].contains(n))
                .collect();
            assert_eq!(shared.len(), 2);
            (shared[0].min(shared[1]), shared[0].max(shared[1]))
        };
        // Two unit cubes side by side sharing the face [1, 2, 6, 5].
        let a = [0, 1, 2, 3, 4, 5, 6, 7];
        let b = [1, 8, 9, 2, 5, 12, 13, 6];
        assert_eq!(diag(&a, [1, 2, 6, 5]), (1, 6));
        assert_eq!(diag(&b, [1, 2, 6, 5]), (1, 6));
        // Hex–wedge interface: shared quad cycle [5, 2, 9, 7]
        // (hex side face [0,1,5,4], wedge quad [0,1,4,3]); the
        // smallest node 2 joins the opposite corner 7 on both sides.
        let hex = [5, 2, 20, 21, 7, 9, 22, 23];
        let wedge = [5, 2, 30, 7, 9, 31];
        assert_eq!(diag(&hex, [5, 2, 9, 7]), (2, 7));
        assert_eq!(diag(&wedge, [5, 2, 9, 7]), (2, 7));
    }

    /// V2b benchmark: a linear field's isosurface is the exact plane
    /// (every vertex on it, normals parallel to the gradient), over
    /// a 2×2×2 hex block it is watertight (every interior edge shared
    /// by exactly two triangles with opposite winding, boundary
    /// edges on the block surface), and the cap counts the full
    /// surface while truncating explicitly.
    #[test]
    fn isosurface_linear_field_plane_watertight_and_cap() {
        // 3×3×3 nodes, 2×2×2 hexes over [0,2]³.
        let idx = |i: usize, j: usize, k: usize| i + 3 * j + 9 * k;
        let mut pos = vec![[0.0; 3]; 27];
        for k in 0..3 {
            for j in 0..3 {
                for i in 0..3 {
                    pos[idx(i, j, k)] = [i as f64, j as f64, k as f64];
                }
            }
        }
        let mut solids: Vec<Vec<usize>> = Vec::new();
        for k in 0..2 {
            for j in 0..2 {
                for i in 0..2 {
                    solids.push(vec![
                        idx(i, j, k),
                        idx(i + 1, j, k),
                        idx(i + 1, j + 1, k),
                        idx(i, j + 1, k),
                        idx(i, j, k + 1),
                        idx(i + 1, j, k + 1),
                        idx(i + 1, j + 1, k + 1),
                        idx(i, j + 1, k + 1),
                    ]);
                }
            }
        }
        // v = x + 0.3y + 0.7z, level 1.9 (inside, off the nodes).
        let vals: Vec<f64> = pos.iter().map(|p| p[0] + 0.3 * p[1] + 0.7 * p[2]).collect();
        let iso = isosurface(solids.iter().map(Vec::as_slice), &pos, &vals, 1.9, 100_000);
        assert!(iso.total > 8 && iso.truncated() == 0, "{iso:?}");
        let grad = unit([1.0, 0.3, 0.7]).unwrap();
        for t in &iso.triangles {
            for p in t.pts {
                assert!(
                    (p[0] + 0.3 * p[1] + 0.7 * p[2] - 1.9).abs() < 1e-12,
                    "vertex off the plane: {p:?}"
                );
            }
            assert!(
                (dot(t.normal, grad) - 1.0).abs() < 1e-12,
                "normal not the gradient: {:?}",
                t.normal
            );
        }
        // Watertight: undirected edge counts are 1 (boundary, on the
        // block surface) or 2 (interior, opposite winding).
        let key = |p: V3| {
            (
                (p[0] * 1e9).round() as i64,
                (p[1] * 1e9).round() as i64,
                (p[2] * 1e9).round() as i64,
            )
        };
        let mut edges: std::collections::HashMap<((i64, i64, i64), (i64, i64, i64)), Vec<i32>> =
            Default::default();
        for t in &iso.triangles {
            for e in 0..3 {
                let (a, b) = (key(t.pts[e]), key(t.pts[(e + 1) % 3]));
                let (lo, hi, dir) = if a <= b { (a, b, 1) } else { (b, a, -1) };
                edges.entry((lo, hi)).or_default().push(dir);
            }
        }
        let mut boundary = 0;
        for ((lo, hi), dirs) in &edges {
            match dirs.len() {
                1 => {
                    boundary += 1;
                    // Boundary edge lies in one block face plane.
                    let on_face = (0..3).any(|c| {
                        let (a, b) = ([lo.0, lo.1, lo.2][c], [hi.0, hi.1, hi.2][c]);
                        a == b && (a == 0 || a == 2_000_000_000)
                    });
                    assert!(on_face, "boundary edge off the surface: {lo:?}-{hi:?}");
                }
                2 => assert_eq!(dirs[0] + dirs[1], 0, "same winding on shared edge"),
                n => panic!("edge shared by {n} triangles"),
            }
        }
        assert!(boundary > 0);
        // Cap: full count kept, truncation explicit.
        let capped = isosurface(solids.iter().map(Vec::as_slice), &pos, &vals, 1.9, 3);
        assert_eq!(capped.triangles.len(), 3);
        assert_eq!(capped.total, iso.total);
        assert_eq!(capped.truncated(), iso.total - 3);
        // Level outside the field / NaN corner: nothing, no panic.
        assert_eq!(
            isosurface(solids.iter().map(Vec::as_slice), &pos, &vals, 99.0, 10).total,
            0
        );
        let mut bad = vals.clone();
        bad[13] = f64::NAN;
        let partial = isosurface(solids.iter().map(Vec::as_slice), &pos, &bad, 1.9, 100_000);
        assert!(partial.total < iso.total);
    }

    /// V2b benchmark: box cantilever (4×1×1 hex mesh, fixed at
    /// x = 0, tip load −Z) — the von Mises isosurface at the legend
    /// midpoint exists, stays inside the box, and reaches the outer
    /// surface (boundary edges on the box faces, where the surface
    /// cloud contour runs), on the same nodal-averaged field.
    #[test]
    fn isosurface_box_cantilever_von_mises_meets_surface() {
        use structural_model::edit_model::{EditModel, NodalLoadSpec, SupportSpec};
        let mut m = EditModel::new();
        m.generate_box_mesh(
            [0.0, 0.0, 0.0],
            [[4.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            [4, 2, 2],
            [1.0, 1.0, 1.0],
            None,
            structural_model::solid::SolidIntegration::Full,
        )
        .unwrap();
        let nodes: Vec<_> = m.nodes().iter().map(|n| (n.id, n.x)).collect();
        for (id, x) in &nodes {
            if *x == 0.0 {
                m.set_support(*id, SupportSpec::fixed()).unwrap();
            } else if *x == 4.0 {
                m.set_nodal_load(*id, NodalLoadSpec::new(0.0, 0.0, -10_000.0, 0.0, 0.0, 0.0))
                    .unwrap();
            }
        }
        let scene = ViewportScene::from_edit_model(&m);
        let solids = crate::scene::SolidScene::from_edit_model(&m);
        let r = m.to_frame_model().unwrap().solve().unwrap();
        assert_eq!(r.solid_results.len(), solids.ids.len());
        let values = crate::hover::nodal_averaged_solid_values(
            &r,
            structural_analysis::SolidComponent::VonMises,
            scene.node_positions.len(),
        );
        let (lo, hi) = values
            .iter()
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
                (a.min(v), b.max(v))
            });
        assert!(hi > lo && lo >= 0.0, "von Mises range {lo}..{hi}");
        let level = 0.5 * (lo + hi);
        let iso = isosurface(
            solids.nodes.iter().map(Vec::as_slice),
            &scene.node_positions,
            &values,
            level,
            100_000,
        );
        assert!(iso.total > 0 && iso.truncated() == 0);
        for t in &iso.triangles {
            for p in t.pts {
                assert!(
                    (-1e-9..=4.0 + 1e-9).contains(&p[0])
                        && (-1e-9..=1.0 + 1e-9).contains(&p[1])
                        && (-1e-9..=1.0 + 1e-9).contains(&p[2]),
                    "vertex outside the box: {p:?}"
                );
            }
        }
        // Boundary edges (used once) lie on the box surface: the
        // isosurface meets the surface cloud contour there.
        let key = |p: V3| {
            (
                (p[0] * 1e9).round() as i64,
                (p[1] * 1e9).round() as i64,
                (p[2] * 1e9).round() as i64,
            )
        };
        let mut count: std::collections::HashMap<_, usize> = Default::default();
        for t in &iso.triangles {
            for e in 0..3 {
                let (a, b) = (key(t.pts[e]), key(t.pts[(e + 1) % 3]));
                *count
                    .entry(if a <= b { (a, b) } else { (b, a) })
                    .or_default() += 1;
            }
        }
        let boundary: Vec<_> = count.iter().filter(|&(_, &n)| n == 1).collect();
        assert!(!boundary.is_empty(), "isosurface never reaches the surface");
        for ((lo_e, hi_e), _) in &boundary {
            let on_face = [0, 1, 2].iter().any(|&c| {
                let (a, b) = ([lo_e.0, lo_e.1, lo_e.2][c], [hi_e.0, hi_e.1, hi_e.2][c]);
                a == b && (a == 0 || a == 1_000_000_000 || a == 4_000_000_000)
            });
            assert!(on_face, "boundary edge off the box surface");
        }
        // The surface cloud contour at the same level exists on the
        // same field (the line the isosurface boundary follows).
        let segs = contour_segments(&solids.faces, &scene.node_positions, &values, &[level]);
        assert!(!segs.is_empty());
    }

    #[test]
    fn extrema_skip_nan_and_keep_first_tie() {
        let pos = vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]];
        let (lo, hi) = field_extrema(&pos, &[f64::NAN, -2.0, 5.0, 5.0]).unwrap();
        assert_eq!((lo.node, lo.value), (1, -2.0));
        assert_eq!((hi.node, hi.value), (2, 5.0));
        assert!(field_extrema(&pos, &[f64::NAN; 4]).is_none());
    }

    /// Analytic field v = x + 2y sampled along a polyline: exact values,
    /// arc lengths, and `None` off the surface.
    #[test]
    fn probe_polyline_matches_analytic_field() {
        let (pos, faces, _) = grid();
        let vals: Vec<f64> = pos.iter().map(|p| p[0] + 2.0 * p[1]).collect();
        let line = [[0.0, 0.0, 0.0], [2.0, 1.0, 0.0], [3.0, 1.0, 0.0]];
        let samples = sample_polyline(&line, 9, |p| surface_value(&faces, &pos, &vals, p));
        assert_eq!(samples.len(), 9);
        let total = 5.0f64.sqrt() + 1.0;
        assert!((samples[8].s - total).abs() < 1e-12);
        for sm in &samples[..6] {
            let expect = sm.pos[0] + 2.0 * sm.pos[1];
            assert!(
                (sm.value.unwrap() - expect).abs() < 1e-9,
                "s={} {:?} vs {expect}",
                sm.s,
                sm.value
            );
        }
        // Last sample is past the plate edge (x = 3 > 2).
        assert_eq!(samples[8].value, None);
        let csv = probe_csv(&samples);
        assert!(csv.starts_with("s,x,y,z,value\n"));
        assert_eq!(csv.lines().count(), 10);
    }

    /// Beam probe: simply supported L = 10, central P = 10 kN down.
    /// Moment at midspan = PL/4 = 25 kN·m, zero at the support, linear
    /// in between; samples equal the hover values at the same stations.
    #[test]
    fn beam_probe_matches_statics_and_hover() {
        use structural_model::edit_model::{EditModel, NodalLoadSpec, SupportSpec};
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let mid = m.add_node(5.0, 0.0, 0.0).unwrap();
        let b = m.add_node(10.0, 0.0, 0.0).unwrap();
        m.add_member(a, mid).unwrap();
        m.add_member(mid, b).unwrap();
        m.set_support(a, SupportSpec::pinned()).unwrap();
        let mut roller = SupportSpec::free();
        for d in [
            structural_analysis::Dof3D::Uy,
            structural_analysis::Dof3D::Uz,
            structural_analysis::Dof3D::Rx,
        ] {
            roller.set_dof(d, Some(0.0));
        }
        m.set_support(b, roller).unwrap();
        m.set_nodal_load(mid, NodalLoadSpec::new(0.0, 0.0, -10_000.0, 0.0, 0.0, 0.0))
            .unwrap();
        let scene = ViewportScene::from_edit_model(&m);
        let r = m.to_frame_model().unwrap().solve().unwrap();
        let samples = sample_beam(&scene, &r, 0, 6).unwrap();
        assert_eq!(samples.len(), 6);
        let m_at = |k: usize| samples[k].1.my.abs().max(samples[k].1.mz.abs());
        assert!(m_at(0) < 1e-6, "support moment {}", m_at(0));
        assert!((m_at(5) - 25_000.0).abs() < 1e-6 * 25_000.0, "{}", m_at(5));
        assert!((m_at(2) - 10_000.0).abs() < 1e-6 * 25_000.0, "{}", m_at(2));
        // Shear is constant P/2 on this half.
        for (_, f) in &samples {
            assert!((f.vy.abs().max(f.vz.abs()) - 5_000.0).abs() < 1e-6 * 5_000.0);
        }
        for (k, (x, f)) in samples.iter().enumerate() {
            let xi = k as f64 / 5.0;
            let crate::hover::HoverValue::Member { f: hf, x: hx, .. } =
                crate::hover::member_value(&scene, &r, 0, xi).unwrap()
            else {
                panic!()
            };
            assert_eq!(*x, hx);
            assert_eq!(
                (f.n, f.vy, f.vz, f.t, f.my, f.mz),
                (hf.n, hf.vy, hf.vz, hf.t, hf.my, hf.mz)
            );
        }
        let csv = beam_probe_csv(&samples);
        assert!(csv.starts_with("x,N,Vy,Vz,T,My,Mz\n") && csv.lines().count() == 7);
    }

    /// Hand calc: plate x ∈ [0,2], y ∈ [0,1] (local = global axes),
    /// constant Nx = 1000, Mx = 500; cut plane x = 1 (n = +x).
    /// Segment length 1 along y, traction (1000, 0, 0) → F = (1000,0,0);
    /// moment about the plane point (1,0,0): bending traction (500,0,0)
    /// plus r×F with r = (0, ½, 0) → (500, 0, −500).
    #[test]
    fn plate_cut_resultant_hand_calc() {
        let corners = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let nodal = [[1000.0, 0.0, 0.0, 500.0, 0.0, 0.0, 0.0, 0.0]; 4];
        let c = plate_cut(&corners, axes, &nodal, [1.0, 0.0, 0.0], 1.0).unwrap();
        let (a, b) = c.seg.unwrap();
        assert!((norm(sub(b, a)) - 1.0).abs() < 1e-12);
        let r = combine_cut(&[c], [1.0, 0.0, 0.0], 1.0, 0, 1, 2);
        assert!((r.force[0] - 1000.0).abs() < 1e-9, "{:?}", r.force);
        assert!(r.force[1].abs() < 1e-9 && r.force[2].abs() < 1e-9);
        assert!((r.moment[0] - 500.0).abs() < 1e-9, "{:?}", r.moment);
        assert!(r.moment[1].abs() < 1e-9);
        assert!((r.moment[2] + 500.0).abs() < 1e-9, "{:?}", r.moment);
        // Decomposition: N = 1000 along +x, no shear, torque = Mx part.
        assert!((r.n_force - 1000.0).abs() < 1e-9);
        assert!(r.v_u.abs() < 1e-9 && r.v_v.abs() < 1e-9);
        assert!((r.t_moment - 500.0).abs() < 1e-9);
        // Plane outside the plate: no contribution.  Through its edge
        // (x = 0): the edge segment counts (caller de-duplicates).
        assert!(plate_cut(&corners, axes, &nodal, [1.0, 0.0, 0.0], 3.0).is_none());
        let edge = plate_cut(&corners, axes, &nodal, [1.0, 0.0, 0.0], 0.0).unwrap();
        assert!((edge.force[0] - 1000.0).abs() < 1e-9, "{:?}", edge.force);
        // Linear Nx = 500·x (nodal 0 / 1000): at x = 1, Nx = 500.
        let nodal_lin = [
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [1000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [1000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ];
        let c = plate_cut(&corners, axes, &nodal_lin, [1.0, 0.0, 0.0], 1.0).unwrap();
        assert!((c.force[0] - 500.0).abs() < 1e-9, "{:?}", c.force);
    }

    /// Hand calc: member along X cut at x = 2, N = −3000, Vy = 100,
    /// Mz = 4000 (identity axes) → F = (−3000, 100, 0), moment about the
    /// plane point (2,0,0) = (0, 0, 4000); N (normal) = −3000.
    #[test]
    fn member_cut_resultant_hand_calc() {
        let f = SectionForces3D {
            n: -3000.0,
            vy: 100.0,
            vz: 0.0,
            t: 0.0,
            my: 0.0,
            mz: 4000.0,
        };
        let axes = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let c = member_cut(
            [0.0, 0.0, 0.0],
            [5.0, 0.0, 0.0],
            axes,
            &f,
            [1.0, 0.0, 0.0],
            2.0,
        )
        .unwrap();
        assert_eq!(c.point, [2.0, 0.0, 0.0]);
        let r = combine_cut(&[c], [1.0, 0.0, 0.0], 2.0, 1, 0, 3);
        assert_eq!(r.force, [-3000.0, 100.0, 0.0]);
        assert_eq!(r.moment, [0.0, 0.0, 4000.0]);
        assert_eq!(r.n_force, -3000.0);
        assert!((r.v_u.hypot(r.v_v) - 100.0).abs() < 1e-12);
        // Not crossed: no contribution.  Plane through the I node counts
        // (member on the +n side); through the J node it does not, so a
        // collinear pair sharing the node is counted once.
        assert!(member_cut([0.0; 3], [5.0, 0.0, 0.0], axes, &f, [1.0, 0.0, 0.0], 6.0).is_none());
        assert!(member_cut([0.0; 3], [5.0, 0.0, 0.0], axes, &f, [1.0, 0.0, 0.0], 0.0).is_some());
        assert!(member_cut([0.0; 3], [5.0, 0.0, 0.0], axes, &f, [1.0, 0.0, 0.0], 5.0).is_none());
        let csv = section_csv(&r, &[(0.0, 1.5), (1.0, -2.5)], "Mx");
        assert!(csv.contains("N,-3.0000000000e3"));
        assert!(csv.contains("coordinate_u,Mx"));
        // Registry 209: solids-excluded note + crossed count.
        assert!(csv.contains("solids are EXCLUDED"), "{csv}");
        assert!(csv.contains("solids_crossed_excluded,3"), "{csv}");
    }
}
