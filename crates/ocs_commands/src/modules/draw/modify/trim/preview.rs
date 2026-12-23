use super::*;

pub fn trimmed_line_removed_preview(
    orig: &LineEnt,
    survivors: &[EntityType],
    t_click: f64,
) -> Option<Vec<[f64; 3]>> {
    let dx = orig.end.x - orig.start.x;
    let dy = orig.end.y - orig.start.y;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-12 {
        return None;
    }
    let parameter = |x: f64, y: f64| {
        (((x - orig.start.x) * dx + (y - orig.start.y) * dy) / len2).clamp(0.0, 1.0)
    };
    let mut spans: Vec<_> = survivors
        .iter()
        .filter_map(|entity| match entity {
            EntityType::Line(line) => {
                let a = parameter(line.start.x, line.start.y);
                let b = parameter(line.end.x, line.end.y);
                Some((a.min(b), a.max(b)))
            }
            _ => None,
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut gaps = Vec::new();
    let mut cursor = 0.0;
    for (start, end) in spans {
        if start > cursor + 1e-8 {
            gaps.push((cursor, start));
        }
        cursor = cursor.max(end);
    }
    if cursor < 1.0 - 1e-8 {
        gaps.push((cursor, 1.0));
    }
    let t_click = t_click.clamp(0.0, 1.0);
    let (from, to) = gaps
        .into_iter()
        .find(|(from, to)| t_click >= from - 1e-8 && t_click <= to + 1e-8)?;
    let point = |t: f64| {
        [
            orig.start.x + dx * t,
            orig.start.y + dy * t,
            orig.start.z + (orig.end.z - orig.start.z) * t,
        ]
    };
    Some(vec![point(from), point(to)])
}

pub const TRIM_REMOVE_GRAY: [f32; 4] = [0.40, 0.40, 0.40, 0.88];

/// A TRIM preview marks only what the pick removes (#3504): the parts of
/// the removed object (`trim_rm`) that no kept piece (`trim_keep_*`) covers,
/// each ringed by the red removal halo; the kept pieces keep their own look.
/// Any other wire marking a removal (`TRIM_REMOVE_GRAY`) becomes that halo
/// too; the rest pass through unchanged.
pub fn trim_removed_only(wires: Vec<WireModel>) -> Vec<WireModel> {
    let removal_halo = |w: WireModel| {
        if w.color == TRIM_REMOVE_GRAY {
            w.into_halo(WireModel::remove())
        } else {
            w
        }
    };
    let is_keep = |w: &WireModel| w.name.starts_with("trim_keep_");
    let Some(removed) = wires.iter().find(|w| w.name == "trim_rm") else {
        return wires.into_iter().map(removal_halo).collect();
    };
    let points = |w: &WireModel| {
        (0..w.points.len())
            .map(|i| w.point_world(i, 1.0).to_array())
            .collect::<Vec<_>>()
    };
    let keeps: Vec<_> = wires.iter().filter(|w| is_keep(w)).map(points).collect();
    let mut out: Vec<WireModel> = wires
        .iter()
        .filter(|w| w.name != "trim_rm" && !is_keep(w))
        .cloned()
        .map(removal_halo)
        .collect();
    out.extend(removal_halos(&points(removed), &keeps));
    out
}

/// Positions along a sampled curve, in segment indices: several where the
/// curve crosses itself at `point`. Only the ordering comes from the samples.
/// The actual endpoints come from the edit result.
fn path_positions(path: &[[f64; 3]], point: [f64; 3]) -> Vec<f64> {
    let q = DVec3::from_array(point);
    let mut near: Vec<(f64, f64)> = Vec::new();
    for (i, pair) in path.windows(2).enumerate() {
        let a = DVec3::from_array(pair[0]);
        let d = DVec3::from_array(pair[1]) - a;
        let len2 = d.length_squared();
        if len2 > 0.0 {
            let t = ((q - a).dot(d) / len2).clamp(0.0, 1.0);
            near.push((q.distance(a + t * d), i as f64 + t));
        }
    }
    let best = near.iter().map(|(dist, _)| *dist).fold(f64::INFINITY, f64::min);
    let mut found: Vec<f64> = near
        .into_iter()
        .filter(|(dist, _)| *dist <= best + 1e-6)
        .map(|(_, at)| at)
        .collect();
    // Two segments meet at the vertex they share.
    found.dedup_by(|b, a| *b - *a < 1e-9);
    found
}

fn path_length(path: &[[f64; 3]]) -> f64 {
    path.windows(2)
        .map(|pair| DVec3::from_array(pair[0]).distance(DVec3::from_array(pair[1])))
        .sum()
}

/// Length of the curve from its start to the position `at`.
fn length_to(path: &[[f64; 3]], at: f64) -> f64 {
    let whole = (at.floor() as usize).min(path.len() - 1);
    let rest = path.get(whole..whole + 2).map_or(0.0, path_length);
    path_length(&path[..=whole]) + rest * at.fract()
}

/// Where `cover` starts and ends on `path`. At a self-crossing several
/// positions share one point: the pair as far apart as `cover` is long counts.
fn cover_ends(path: &[[f64; 3]], cover: &[[f64; 3]], closed: bool) -> Option<(f64, f64)> {
    let on_path = |point, vertex: usize| {
        if coincident(point, path[vertex]) {
            vec![vertex as f64]
        } else {
            path_positions(path, point)
        }
    };
    let starts = on_path(cover[0], 0);
    let ends = on_path(cover[cover.len() - 1], path.len() - 1);
    if starts.len() < 2 && ends.len() < 2 {
        return Some((*starts.first()?, *ends.first()?));
    }
    let length = path_length(cover);
    let misses = |&(a, b): &(f64, f64)| {
        let along = length_to(path, b) - length_to(path, a);
        let along = if along < 0.0 && closed { along + path_length(path) } else { along.abs() };
        (along - length).abs()
    };
    starts
        .iter()
        .flat_map(|&a| ends.iter().map(move |&b| (a, b)))
        .min_by(|x, y| misses(x).total_cmp(&misses(y)))
}

fn coincident(a: [f64; 3], b: [f64; 3]) -> bool {
    DVec3::from_array(a).distance_squared(DVec3::from_array(b)) < 1e-14
}

/// The removed portions are the gaps between kept intervals. Testing the
/// original vertices for proximity to a survivor misses a cut entirely when
/// both cuts lie on one segment (especially a RAY or XLINE).
pub fn uncovered_runs(points: &[[f64; 3]], covers: &[&[[f64; 3]]]) -> Vec<Vec<[f64; 3]>> {
    if points.len() < 2 {
        return Vec::new();
    }
    let start = (0.0, points[0]);
    let end = ((points.len() - 1) as f64, points[points.len() - 1]);
    let closed = coincident(start.1, end.1);
    let mut spans = Vec::new();
    for cover in covers.iter().filter(|c| c.len() >= 2) {
        let Some((from, to)) = cover_ends(points, cover, closed) else {
            continue;
        };
        let a = (from, cover[0]);
        let b = (to, cover[cover.len() - 1]);
        if a.0 <= b.0 {
            spans.push((a, b));
        } else if closed {
            // A survivor can run through the seam of a circle or ellipse.
            spans.push((a, end));
            spans.push((start, b));
        } else {
            // The negative half of an XLINE survives as a reversed RAY.
            spans.push((b, a));
        }
    }
    if spans.is_empty() {
        return vec![points.to_vec()];
    }
    spans.sort_by(|((a, _), _), ((b, _), _)| a.total_cmp(b));
    let mut runs = Vec::new();
    let mut cursor = start;
    for (lo, hi) in spans.into_iter().chain(std::iter::once((end, end))) {
        if lo.0 > cursor.0 && !coincident(cursor.1, lo.1) {
            let mut run = vec![cursor.1];
            let first = cursor.0.floor() as usize + 1;
            let last = lo.0.ceil() as usize;
            if first < last {
                run.extend_from_slice(&points[first..last]);
            }
            run.push(lo.1);
            runs.push(run);
        }
        if hi.0 > cursor.0 {
            cursor = hi;
        }
    }
    runs
}

pub fn entity_pts(e: &EntityType) -> Vec<[f64; 3]> {
    // Use the model's world-space traversal. In particular a clockwise
    // polyline bulge must follow the preceding segment in vertex order.
    if let Some(curve) = crate::entities::curve::entity_curve(e) {
        return match curve.curve.extent() {
            KernelExtent::Forward => vec![curve.point_at(0.0), curve.point_at(TRIM_EXTENT)],
            KernelExtent::Infinite => {
                vec![curve.point_at(-TRIM_EXTENT), curve.point_at(TRIM_EXTENT)]
            }
            KernelExtent::Bounded => curve.tessellate(SAMPLE_SEGMENTS_PER_RADIAN),
        };
    }
    preview_sample_xy(e)
        .into_iter()
        .map(|[x, y]| [x, y, 0.0])
        .collect()
}

/// Only split the coordinates for GPU upload after locating the cuts in f64.
pub(super) fn trim_result_preview(orig: &EntityType, pieces: &[EntityType]) -> Vec<WireModel> {
    let endless = matches!(orig, EntityType::Ray(_) | EntityType::XLine(_));
    // One segment of the whole display extent can vanish at close zoom.
    let original = if endless {
        super::super::geom::entity_wire_pts(orig)
    } else {
        entity_pts(orig)
    };
    let mut kept: Vec<_> = pieces.iter().map(entity_pts).collect();
    if let (true, [near, .., far]) = (endless, original.as_slice()) {
        // A surviving ray has a new base, but its infinite end is still
        // the same. Don't leave a phantom gap at the display extent.
        let direction = DVec3::from_array(*far) - DVec3::from_array(*near);
        for (piece, path) in pieces.iter().zip(&mut kept) {
            if matches!(piece, EntityType::Ray(_)) && path.len() == 2 {
                let d = DVec3::from_array(path[1]) - DVec3::from_array(path[0]);
                path[1] = if d.dot(direction) > 0.0 { *far } else { *near };
            }
        }
    }
    removal_halos(&original, &kept)
}

fn removal_halos(original: &[[f64; 3]], kept: &[Vec<[f64; 3]>]) -> Vec<WireModel> {
    let covers: Vec<_> = kept.iter().map(Vec::as_slice).collect();
    uncovered_runs(original, &covers)
        .into_iter()
        .enumerate()
        .map(|(i, run)| {
            let color = WireModel::remove();
            WireModel::solid_f64(format!("trim_rm_{i}"), run, color, false).into_halo(color)
        })
        .collect()
}

/// The halo of a cutting / boundary edge: the selection halo on a picked
/// one, the hover halo on the candidate under the cursor.
pub fn trim_edge_glow(entity: &EntityType, candidate: bool) -> Vec<WireModel> {
    let points = entity_pts(entity);
    if points.len() < 2 {
        return Vec::new();
    }
    let color = if candidate {
        WireModel::hover()
    } else {
        WireModel::SELECTED
    };
    vec![WireModel::solid_f64("trim_edge".into(), points, color, false).into_halo(color)]
}

/// Trim/extend one entity at EVERY fence crossing: the pick is re-applied to
/// the surviving pieces until no crossing bites (a fence across both
/// overhanging ends of one line clears both). Returns `None` when nothing
/// changed. Pieces carry NULL handles for the ReplaceMany placeholder flow.

pub fn fence_result_preview(
    all: &[EntityType],
    index: &ModifyEntityIndex,
    geos: &[Geo],
    fence: &[[f64; 2]],
    window: Option<CrossingWindow>,
    extend: bool,
    implied_edges: bool,
) -> Vec<WireModel> {
    let candidates = trim_fence_candidates(index, fence, window);
    // Heavy overlapping geometry must not be re-trimmed on every mouse
    // movement.  Display the fence alone in crowded areas; the final
    // operation below remains exact and processes every matching object.
    const MAX_LIVE_FENCE_TARGETS: usize = 64;
    if candidates
        .as_ref()
        .is_some_and(|hits| hits.len() > MAX_LIVE_FENCE_TARGETS)
    {
        return Vec::new();
    }
    let fence_geos = build_fence_geos(fence);
    let mut out = Vec::new();
    for e in all {
        let handle = e.common().handle;
        if handle.is_null()
            || candidates
                .as_ref()
                .is_some_and(|hits| !hits.contains(&handle))
        {
            continue;
        }
        let cutters = cutters_near(e, geos, !extend && !implied_edges);
        if let Some(pieces) = fence_pieces(e, &cutters, &fence_geos, window, extend) {
            if extend {
                for piece in &pieces {
                    out.extend(extend_hover_wires(e, piece, all, handle, false));
                }
            } else {
                out.extend(trim_result_preview(e, &pieces));
            }
            if implied_edges {
                let cuts = piece_cut_points(e, &pieces);
                out.extend(implied_cut_guides(all, e.common().handle, &cuts));
            }
        }
    }
    out
}

/// The ADDED tail of an extend result, dashed — the slice of the extended
/// curve beyond the original endpoint, so the preview shows the extension
/// itself rather than only a recolored whole (#336). Generic over entity
/// type via the sampled points.
pub fn extend_tail_preview(orig: &EntityType, ext: &EntityType, name: &str) -> Option<WireModel> {
    let ep = entity_pts(ext);
    tail_from_points(&entity_pts(orig), &ep, name)
}

fn tail_from_points(op: &[[f64; 3]], ep: &[[f64; 3]], name: &str) -> Option<WireModel> {
    if op.len() < 2 || ep.len() < 2 {
        return None;
    }
    let from = op[0];
    let to = op[op.len() - 1];
    let mut tail = Vec::new();
    if !coincident(to, ep[ep.len() - 1]) {
        let i = path_positions(&ep, to).last().map_or(0.0, |at| at.floor()) as usize;
        tail.push(to);
        tail.extend_from_slice(&ep[i + 1..]);
    } else if !coincident(from, ep[0]) {
        let i = path_positions(&ep, from).first().map_or(0.0, |at| at.ceil()) as usize;
        tail.extend_from_slice(&ep[..i]);
        tail.push(from);
    }
    if tail.len() < 2 {
        return None;
    }
    let mut w = WireModel::solid_f64(name.into(), tail, [0.3, 1.0, 1.0, 1.0], false);
    w.set_dash_pattern(0.8, [0.5, -0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    w.line_weight_px = 1.6;
    Some(w)
}

/// Distance from `q` to the drawn (sampled) body of `e`.

pub fn dist_to_drawn(e: &EntityType, q: [f64; 2]) -> f64 {
    let pts = fence_sample_xy(e);
    let mut best = f64::MAX;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 1e-12 {
            (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let px = a[0] + dx * t;
        let py = a[1] + dy * t;
        best = best.min((q[0] - px).hypot(q[1] - py));
    }
    best
}

/// Endpoints of the surviving pieces that are NOT endpoints of the original —
/// i.e. the actual cut points of a trim result.

pub fn piece_cut_points(orig: &EntityType, pieces: &[EntityType]) -> Vec<[f64; 2]> {
    let op = entity_pts(orig);
    if op.len() < 2 {
        return vec![];
    }
    let f = op.first().unwrap();
    let l = op.last().unwrap();
    let closed = (f[0] - l[0]).abs() < 1e-6 && (f[1] - l[1]).abs() < 1e-6;
    let ends: Vec<[f64; 3]> = if closed { vec![] } else { vec![*f, *l] };
    let mut out = Vec::new();
    for pe in pieces {
        let pp = entity_pts(pe);
        if pp.len() < 2 {
            continue;
        }
        for q in [pp.first().unwrap(), pp.last().unwrap()] {
            let is_orig_end = ends.iter().any(|e| {
                let dx = e[0] - q[0];
                let dy = e[1] - q[1];
                dx * dx + dy * dy < 1e-6
            });
            if !is_orig_end {
                out.push([q[0], q[1]]);
            }
        }
    }
    out
}

/// Edge: Extend guides (#336): for every cut point that does NOT lie on a
/// boundary's drawn body, draw a dashed guide along the boundary's implied
/// extension — from its drawn end to the cut — so the user sees WHICH edge
/// causes the cut there. Lines get a straight guide, arcs follow the circle.

pub fn implied_cut_guides(all: &[EntityType], target: Handle, cuts: &[[f64; 2]]) -> Vec<WireModel> {
    let mut out = Vec::new();
    'cuts: for (ci, cp) in cuts.iter().enumerate() {
        let tol = 1e-6 + 8.0 * f64::EPSILON * (cp[0].abs() + cp[1].abs());
        // Attributed to a drawn body → nothing implied to explain.
        for e in all {
            let h = e.common().handle;
            if h.is_null() || h == target {
                continue;
            }
            if dist_to_drawn(e, *cp) < tol {
                continue 'cuts;
            }
        }
        // Find the boundary whose extrapolation passes through the cut.
        for e in all {
            let h = e.common().handle;
            if h.is_null() || h == target {
                continue;
            }
            match e {
                EntityType::Line(l) => {
                    let (ax, ay) = (l.start.x, l.start.y);
                    let (dx, dy) = (l.end.x - ax, l.end.y - ay);
                    let len = dx.hypot(dy);
                    if len < 1e-9 {
                        continue;
                    }
                    // Perpendicular distance to the infinite line.
                    let d = ((cp[0] - ax) * dy - (cp[1] - ay) * dx).abs() / len;
                    if d < tol {
                        let d_start = (cp[0] - ax).hypot(cp[1] - ay);
                        let d_end = (cp[0] - l.end.x).hypot(cp[1] - l.end.y);
                        let from = if d_start < d_end {
                            [ax, ay, 0.0]
                        } else {
                            [l.end.x, l.end.y, 0.0]
                        };
                        let mut w = WireModel::solid_f64(
                            format!("edge_guide_{ci}"),
                            vec![from, [cp[0], cp[1], 0.0]],
                            OPT_YELLOW,
                            false,
                        );
                        w.set_dash_pattern(0.8, [0.5, -0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                        out.push(w);
                        continue 'cuts;
                    }
                }
                EntityType::Arc(a) => {
                    let r = (cp[0] - a.center.x).hypot(cp[1] - a.center.y);
                    if (r - a.radius).abs() < tol {
                        // Follow the circle from the nearer drawn end to the
                        // cut, going the short way outside the drawn span.
                        let theta = (cp[1] - a.center.y).atan2(cp[0] - a.center.x);
                        let a0 = norm(a.start_angle);
                        let a1 = norm(a.end_angle);
                        let ccw_from_end = (theta - a1).rem_euclid(TAU);
                        let cw_from_start = (a0 - theta).rem_euclid(TAU);
                        let (base, sweep) = if ccw_from_end <= cw_from_start {
                            (a1, ccw_from_end)
                        } else {
                            (a0, -cw_from_start)
                        };
                        let steps = ((sweep.abs() * 16.0).ceil() as usize).max(2);
                        let pts: Vec<[f64; 3]> = (0..=steps)
                            .map(|i| {
                                let ang = base + sweep * (i as f64 / steps as f64);
                                [
                                    a.center.x + a.radius * ang.cos(),
                                    a.center.y + a.radius * ang.sin(),
                                    0.0,
                                ]
                            })
                            .collect();
                        let mut w = WireModel::solid_f64(
                            format!("edge_guide_{ci}"),
                            pts,
                            OPT_YELLOW,
                            false,
                        );
                        w.set_dash_pattern(0.8, [0.5, -0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                        out.push(w);
                        continue 'cuts;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Extend hover preview: the whole result in cyan, the added tail dashed and
/// — with Edge: Extend on — a guide along the implied boundary that the new
/// endpoint lands on.

pub fn extend_hover_wires(
    orig: &EntityType,
    ext: &EntityType,
    all: &[EntityType],
    target: Handle,
    implied_edges: bool,
) -> Vec<WireModel> {
    let extended = entity_pts(ext);
    let tail = tail_from_points(&entity_pts(orig), &extended, "extend_tail");
    let mut out = vec![WireModel::solid_f64(
        "extend_prev".into(),
        extended,
        WireModel::CYAN,
        false,
    )];
    out.extend(tail);
    if implied_edges {
        // The moved endpoint is the cut against the (implied) boundary.
        let cuts = piece_cut_points(orig, std::slice::from_ref(ext));
        out.extend(implied_cut_guides(all, target, &cuts));
    }
    out
}
