//! MVa surface-lane geometry and placement: load points from the
//! plate strip, wheel distribution by plate shape functions (or a
//! user distribution width), adverse-region area load, vehicle
//! position scan and multi-lane combination.  Placement is discrete
//! over the mesh load points (partial, mesh-dependent — the spacing
//! warning and the refinement benchmark label it); the critical
//! placement is always re-solved truly for concurrent results, so
//! envelope and concurrent values agree by construction.

use std::collections::BTreeMap;

use structural_analysis::moving::SurfaceComponent;

use crate::edit_model::{EditModel, MemberId, NodeId};
use crate::moving::{
    ChannelKind, LaneDirection, SurfaceArrangement, SurfaceChannel, SurfaceLane, SurfaceLaneResult,
    SurfaceLoadModel, SurfaceLoadPoint,
};
use nx_i18n::trf;

/// Solver component of a selected channel (`None` when the entity is
/// gone — validation normally catches this first).
pub(crate) fn channel_solver(model: &EditModel, ch: &SurfaceChannel) -> Option<SurfaceComponent> {
    Some(match ch.kind {
        ChannelKind::Displacement => SurfaceComponent::Displacement {
            node: model.nodes().iter().position(|n| n.id.0 == ch.id)?,
            dof: ch.component as usize,
        },
        ChannelKind::Reaction => SurfaceComponent::Reaction {
            node: model.nodes().iter().position(|n| n.id.0 == ch.id)?,
            dof: ch.component as usize,
        },
        ChannelKind::MemberForce => SurfaceComponent::MemberForce {
            member: model.member_index(MemberId(ch.id))?,
            index: ch.component as usize,
        },
        ChannelKind::PlateCentroid => SurfaceComponent::PlateCentroid {
            shell: model.plates().plates.iter().position(|p| p.id == ch.id)?,
            component: ch.component as usize,
        },
    })
}

/// Geometry of one surface lane before ordinates are computed.
pub(crate) struct LaneGeom {
    pub points: Vec<SurfaceLoadPoint>,
    pub plate_polys: Vec<Vec<(usize, [f64; 3])>>,
    pub centroid: [f64; 3],
    pub heading: [f64; 2],
    pub transverse: [f64; 2],
    pub strip_t: [f64; 2],
    pub strip_s: [f64; 2],
    pub spacing_max: f64,
    pub warnings: Vec<String>,
}

fn plate_area(pts: &[[f64; 3]]) -> f64 {
    // Newell polygon area.
    let mut n = [0.0; 3];
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
}

fn plate_normal(pts: &[[f64; 3]]) -> [f64; 3] {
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
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l > 0.0 {
        [n[0] / l, n[1] / l, n[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Load points and strip geometry of `lane` on `model`.
pub(crate) fn lane_geometry(model: &EditModel, lane: &SurfaceLane) -> Result<LaneGeom, String> {
    let mut plate_polys: Vec<Vec<(usize, [f64; 3])>> = Vec::new();
    let mut trib: BTreeMap<u32, f64> = BTreeMap::new();
    let mut normals: Vec<[f64; 3]> = Vec::new();
    for &pid in &lane.plates {
        let plate = model.plates().plate(pid).ok_or_else(|| {
            trf!(
                "surface lane '{}': plate {pid} missing",
                "面车道“{}”：缺少板单元 {pid}",
                lane.name
            )
        })?;
        let mut poly = Vec::new();
        for &nid in &plate.nodes {
            let node = model.node(NodeId(nid)).ok_or_else(|| {
                trf!(
                    "surface lane '{}': node {nid} missing",
                    "面车道“{}”：缺少节点 {nid}",
                    lane.name
                )
            })?;
            let idx = model
                .nodes()
                .iter()
                .position(|n| n.id.0 == nid)
                .unwrap_or(0);
            poly.push((idx, [node.x, node.y, node.z]));
        }
        let pts: Vec<[f64; 3]> = poly.iter().map(|x| x.1).collect();
        let share = plate_area(&pts) / pts.len() as f64;
        for &nid in &plate.nodes {
            *trib.entry(nid).or_default() += share;
        }
        normals.push(plate_normal(&pts));
        plate_polys.push(poly);
    }
    // Unique plate nodes, centroid.
    let mut uniq: BTreeMap<u32, (usize, [f64; 3])> = BTreeMap::new();
    for (poly, &pid) in plate_polys.iter().zip(&lane.plates) {
        let plate = model.plates().plate(pid).unwrap();
        for ((idx, pt), &nid) in poly.iter().zip(&plate.nodes) {
            uniq.insert(nid, (*idx, *pt));
        }
    }
    let mut centroid = [0.0; 3];
    for (_, pt) in uniq.values() {
        for d in 0..3 {
            centroid[d] += pt[d] / uniq.len() as f64;
        }
    }
    let ang = lane.heading_deg.to_radians();
    let heading = [ang.cos(), ang.sin()];
    let transverse = [-ang.sin(), ang.cos()];
    let mut points: Vec<SurfaceLoadPoint> = uniq
        .iter()
        .map(|(&node_id, &(node, point))| {
            let dx = point[0] - centroid[0];
            let dy = point[1] - centroid[1];
            let s = heading[0] * dx + heading[1] * dy;
            let t = transverse[0] * dx + transverse[1] * dy;
            SurfaceLoadPoint {
                node_id,
                node,
                point,
                s,
                t,
                trib_area: trib.get(&node_id).copied().unwrap_or(0.0),
                in_strip: (t - lane.offset).abs() <= lane.width / 2.0 + 1e-9,
            }
        })
        .collect();
    points.sort_by(|a, b| {
        a.s.partial_cmp(&b.s)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal))
    });
    if !points.iter().any(|p| p.in_strip) {
        return Err(trf!(
            "surface lane '{}': no plate node inside the lane strip (check heading / offset / width)",
            "面车道“{}”：车道条带内没有板节点（检查走向 / 横向偏移 / 宽度）",
            lane.name
        ));
    }
    // Largest nearest-neighbour spacing among strip points.
    let strip: Vec<&SurfaceLoadPoint> = points.iter().filter(|p| p.in_strip).collect();
    let mut spacing_max = 0.0f64;
    for a in &strip {
        let mut best = f64::INFINITY;
        for b in &strip {
            if a.node_id == b.node_id {
                continue;
            }
            let d = ((a.point[0] - b.point[0]).powi(2)
                + (a.point[1] - b.point[1]).powi(2)
                + (a.point[2] - b.point[2]).powi(2))
            .sqrt();
            best = best.min(d);
        }
        if best.is_finite() {
            spacing_max = spacing_max.max(best);
        }
    }
    let mut warnings = Vec::new();
    // Flipped plate normals inside the lane: centroid resultant
    // signs follow each plate's local axes, so a flipped plate
    // would silently invert its channel signs.
    if let Some(first) = normals.first() {
        let flipped = normals
            .iter()
            .filter(|n| n[0] * first[0] + n[1] * first[1] + n[2] * first[2] < 0.0)
            .count();
        if flipped > 0 {
            warnings.push(trf!(
                "surface lane '{}': {flipped} plate(s) have a flipped normal — plate centroid signs follow each plate's local axes",
                "面车道“{}”：{flipped} 个板单元法向翻转——板形心内力符号随各板局部轴",
                lane.name
            ));
        }
    }
    let t_centre = transverse[0] * centroid[0] + transverse[1] * centroid[1] + lane.offset;
    let s_vals: Vec<f64> = strip
        .iter()
        .map(|p| heading[0] * p.point[0] + heading[1] * p.point[1])
        .collect();
    let strip_s = [
        s_vals.iter().copied().fold(f64::INFINITY, f64::min),
        s_vals.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ];
    Ok(LaneGeom {
        points,
        plate_polys,
        centroid,
        heading,
        transverse,
        strip_t: [t_centre - lane.width / 2.0, t_centre + lane.width / 2.0],
        strip_s,
        spacing_max,
        warnings,
    })
}

/// Definition fingerprint (FNV-1a over lane, plate geometry and
/// channels) recorded with the result.
pub(crate) fn fingerprint(lane: &SurfaceLane, geom: &LaneGeom, channels: &[SurfaceChannel]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    mix(format!(
        "{}|{:?}|{}|{}|{}|{}",
        lane.id, lane.plates, lane.heading_deg, lane.offset, lane.width, lane.distribution_width
    )
    .as_bytes());
    for p in &geom.points {
        mix(format!(
            "{}:{:.9},{:.9},{:.9};",
            p.node_id, p.point[0], p.point[1], p.point[2]
        )
        .as_bytes());
    }
    for c in channels {
        mix(format!("{:?}{}.{};", c.kind, c.id, c.component).as_bytes());
    }
    h
}

/// Shape-function weights of a wheel at plan point `w` on the lane
/// plates (bilinear quad / barycentric tri); empty when the wheel is
/// off every lane plate.  With a distribution width the load spreads
/// over load points inside the width (partial convention).
fn wheel_weights(lane: &SurfaceLaneResult, w: [f64; 2]) -> Vec<(usize, f64)> {
    if lane.distribution_width > 0.0 {
        let r = lane.distribution_width / 2.0;
        let mut out: Vec<(usize, f64)> = Vec::new();
        let mut sum = 0.0;
        for p in &lane.points {
            let d = ((p.point[0] - w[0]).powi(2) + (p.point[1] - w[1]).powi(2)).sqrt();
            if d <= r {
                let wt = 1.0 - (d / r).powi(2);
                out.push((p.node, wt));
                sum += wt;
            }
        }
        if sum > 0.0 {
            for x in &mut out {
                x.1 /= sum;
            }
            return out;
        }
        // No load point inside the width: nearest point takes it.
        if let Some(p) = lane.points.iter().min_by(|a, b| {
            let da = (a.point[0] - w[0]).powi(2) + (a.point[1] - w[1]).powi(2);
            let db = (b.point[0] - w[0]).powi(2) + (b.point[1] - w[1]).powi(2);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        }) {
            return vec![(p.node, 1.0)];
        }
        return Vec::new();
    }
    for poly in &lane.plate_polys {
        let pts: Vec<[f64; 2]> = poly.iter().map(|x| [x.1[0], x.1[1]]).collect();
        if pts.len() == 3 {
            let (a, b, c) = (pts[0], pts[1], pts[2]);
            let den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
            if den.abs() < 1e-14 {
                continue;
            }
            let l0 = ((b[1] - c[1]) * (w[0] - c[0]) + (c[0] - b[0]) * (w[1] - c[1])) / den;
            let l1 = ((c[1] - a[1]) * (w[0] - c[0]) + (a[0] - c[0]) * (w[1] - c[1])) / den;
            let l2 = 1.0 - l0 - l1;
            if l0 >= -1e-9 && l1 >= -1e-9 && l2 >= -1e-9 {
                return poly
                    .iter()
                    .zip([l0, l1, l2])
                    .map(|(x, wt)| (x.0, wt.clamp(0.0, 1.0)))
                    .collect();
            }
        } else if pts.len() == 4 {
            // Bilinear inverse by Newton iteration in plan.
            let shape = |xi: f64, eta: f64| -> [f64; 4] {
                [
                    0.25 * (1.0 - xi) * (1.0 - eta),
                    0.25 * (1.0 + xi) * (1.0 - eta),
                    0.25 * (1.0 + xi) * (1.0 + eta),
                    0.25 * (1.0 - xi) * (1.0 + eta),
                ]
            };
            let (mut xi, mut eta) = (0.0f64, 0.0f64);
            let mut ok = false;
            for _ in 0..24 {
                let n = shape(xi, eta);
                let dn_dxi = [
                    -0.25 * (1.0 - eta),
                    0.25 * (1.0 - eta),
                    0.25 * (1.0 + eta),
                    -0.25 * (1.0 + eta),
                ];
                let dn_deta = [
                    -0.25 * (1.0 - xi),
                    -0.25 * (1.0 + xi),
                    0.25 * (1.0 + xi),
                    0.25 * (1.0 - xi),
                ];
                let mut f = [-w[0], -w[1]];
                let mut j = [[0.0; 2]; 2];
                for k in 0..4 {
                    f[0] += n[k] * pts[k][0];
                    f[1] += n[k] * pts[k][1];
                    j[0][0] += dn_dxi[k] * pts[k][0];
                    j[0][1] += dn_deta[k] * pts[k][0];
                    j[1][0] += dn_dxi[k] * pts[k][1];
                    j[1][1] += dn_deta[k] * pts[k][1];
                }
                let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
                if det.abs() < 1e-14 {
                    break;
                }
                let dxi = (f[0] * j[1][1] - f[1] * j[0][1]) / det;
                let deta = (j[0][0] * f[1] - j[1][0] * f[0]) / det;
                xi -= dxi;
                eta -= deta;
                if dxi.abs() < 1e-12 && deta.abs() < 1e-12 {
                    ok = true;
                    break;
                }
            }
            if ok && xi.abs() <= 1.0 + 1e-9 && eta.abs() <= 1.0 + 1e-9 {
                let n = shape(xi.clamp(-1.0, 1.0), eta.clamp(-1.0, 1.0));
                return poly
                    .iter()
                    .zip(n)
                    .map(|(x, wt)| (x.0, wt.clamp(0.0, 1.0)))
                    .collect();
            }
        }
    }
    Vec::new()
}

/// Extreme of one channel on one surface lane: `(value, nodal loads
/// (solver node, downward N), description)`.  Value 0 with no loads
/// when nothing is adverse (vehicle off the lane / no adverse area),
/// matching the line-lane convention.
pub(crate) fn lane_extreme(
    lane: &SurfaceLaneResult,
    ci: usize,
    load: &SurfaceLoadModel,
    maximize: bool,
) -> (f64, Vec<(usize, f64)>, String) {
    let sg = if maximize { 1.0 } else { -1.0 };
    let eta = |node: usize| lane.ordinate_at_node(ci, node).unwrap_or(0.0);
    match load {
        SurfaceLoadModel::Area { q, p } => {
            let mut loads: BTreeMap<usize, f64> = BTreeMap::new();
            let mut value = 0.0;
            let mut peak: Option<(usize, f64)> = None;
            for (pi, pt) in lane.points.iter().enumerate() {
                if !pt.in_strip {
                    continue;
                }
                let e = lane.ordinates[ci][pi];
                if sg * e > 0.0 {
                    let f = q * pt.trib_area;
                    *loads.entry(pt.node).or_default() += f;
                    value += f * e;
                }
                if peak.is_none_or(|(_, pe)| sg * e > sg * pe) {
                    peak = Some((pt.node, e));
                }
            }
            let mut desc = trf!(
                "q on adverse region ({} load points)",
                "q 布不利区（{} 个荷载点）",
                loads.len()
            );
            if let Some((node, e)) = peak
                && sg * e > 0.0
            {
                *loads.entry(node).or_default() += p;
                value += p * e;
                desc = trf!(
                    "q on adverse region + P at peak ordinate",
                    "q 布不利区 + P 置极值纵标"
                );
            }
            if sg * value <= 0.0 {
                (0.0, Vec::new(), desc)
            } else {
                (value, loads.into_iter().collect(), desc)
            }
        }
        SurfaceLoadModel::Vehicle { train, wheel_track } => {
            // Candidate front positions: an axle over a strip load
            // point row (discrete scan, partial).
            let mut rows: Vec<f64> = lane
                .points
                .iter()
                .filter(|p| p.in_strip)
                .map(|p| (p.s * 1e9).round() / 1e9)
                .collect();
            rows.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            rows.dedup();
            let dirs: &[bool] = match lane.direction {
                LaneDirection::Forward => &[false],
                LaneDirection::Backward => &[true],
                LaneDirection::Both => &[false, true],
            };
            let mut best = 0.0f64;
            let mut best_loads: Vec<(usize, f64)> = Vec::new();
            let mut best_desc = trf!("vehicle off the lane", "车辆不在车道上");
            for &backward in dirs {
                for &row in &rows {
                    for &(d, _) in &train.axles {
                        let front = if backward { row - d } else { row + d };
                        let mut loads: BTreeMap<usize, f64> = BTreeMap::new();
                        for &(ad, ap) in &train.axles {
                            let axle_s = if backward { front + ad } else { front - ad };
                            for side in [-0.5, 0.5] {
                                let t = lane.offset + side * wheel_track;
                                let w = [
                                    lane.centroid[0]
                                        + lane.heading[0] * axle_s
                                        + lane.transverse[0] * t,
                                    lane.centroid[1]
                                        + lane.heading[1] * axle_s
                                        + lane.transverse[1] * t,
                                ];
                                for (node, wt) in wheel_weights(lane, w) {
                                    *loads.entry(node).or_default() += 0.5 * ap * wt;
                                }
                            }
                        }
                        let value: f64 = loads.iter().map(|(node, f)| f * eta(*node)).sum();
                        if sg * value > sg * best {
                            best = value;
                            best_loads = loads.into_iter().collect();
                            best_desc = trf!(
                                "vehicle front s = {:.2} m{}",
                                "车辆车头 s = {:.2} m{}",
                                front,
                                if backward { " (backward)" } else { "" }
                            );
                        }
                    }
                }
            }
            (best, best_loads, best_desc)
        }
    }
}

/// Multi-lane combination of per-lane extremes (same rule as line
/// lanes: k most adverse lanes × multi-lane factor, k in range).
pub(crate) fn combine_extremes(
    per_lane: Vec<(usize, f64, Vec<(usize, f64)>, String)>,
    min_lanes: usize,
    max_lanes: usize,
    factors: &[f64],
    multiplier: f64,
    maximize: bool,
) -> SurfaceArrangement {
    // X4b: per-lane values are raw extremes searched for
    // `maximize != (multiplier < 0)` (a negative case scale swaps
    // max/min); sort / select / clamp in that raw sign, scale last.
    let sg = if maximize != (multiplier < 0.0) {
        1.0
    } else {
        -1.0
    };
    let mut per_lane = per_lane;
    per_lane.sort_by(|a, b| {
        (sg * b.1)
            .partial_cmp(&(sg * a.1))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let n = per_lane.len();
    let kmin = min_lanes.max(1).min(n.max(1));
    let kmax = max_lanes.max(kmin).min(n);
    let factor = |k: usize| {
        if factors.is_empty() {
            1.0
        } else {
            factors[(k - 1).min(factors.len() - 1)]
        }
    };
    let mut best: Option<(f64, usize, f64)> = None;
    let mut sum = 0.0;
    for k in 1..=kmax {
        sum += per_lane[k - 1].1;
        if k < kmin {
            continue;
        }
        let f = factor(k);
        let v = sum * f;
        if best.is_none_or(|(bv, _, _)| sg * v > sg * bv) {
            best = Some((v, k, f));
        }
    }
    let (raw, k, f) = best.unwrap_or((0.0, 0, 1.0));
    let value = raw * multiplier;
    if sg * raw <= 0.0 {
        return SurfaceArrangement {
            lanes: Vec::new(),
            lane_factor: f,
            value: 0.0,
            description: trf!("no adverse placement", "无不利布置"),
        };
    }
    let scale = f * multiplier;
    let mut lanes = Vec::new();
    let mut descs = Vec::new();
    for (idx, _, loads, desc) in per_lane.iter().take(k) {
        if loads.is_empty() {
            continue;
        }
        lanes.push((
            *idx,
            loads.iter().map(|(node, v)| (*node, v * scale)).collect(),
        ));
        descs.push(desc.clone());
    }
    SurfaceArrangement {
        lanes,
        lane_factor: f,
        value,
        description: descs.join("; "),
    }
}
