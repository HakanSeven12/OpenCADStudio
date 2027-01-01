//! The display model of a HATCH: its boundary loops, pattern and fill.

use super::*;

/// Order sampled boundary edges into one tip-to-tail loop.
pub(in crate::scene) fn chain_path_edges(polys: Vec<Vec<[f64; 2]>>) -> Vec<[f64; 2]> {
    chain_path_edges_with_directions(polys).0
}

pub(in crate::scene) fn chain_path_edges_with_directions(
    polys: Vec<Vec<[f64; 2]>>,
) -> (Vec<[f64; 2]>, Vec<f64>) {
    let d2 = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
    let mut directions = vec![0.0; polys.len()];
    let mut polys: Vec<_> = polys
        .into_iter()
        .enumerate()
        .filter(|(_, points)| !points.is_empty())
        .collect();
    if polys.is_empty() {
        return (Vec::new(), directions);
    }
    let (first_index, first) = polys.swap_remove(0);
    directions[first_index] = 1.0;
    let mut chain: std::collections::VecDeque<[f64; 2]> = first.into();
    while let (false, Some(&head), Some(&tail)) = (polys.is_empty(), chain.front(), chain.back()) {
        // (distance, index, reverse-points, attach-at-front)
        let mut best = (f64::MAX, 0usize, false, false);
        for (i, (_, p)) in polys.iter().enumerate() {
            let (Some(&s), Some(&e)) = (p.first(), p.last()) else {
                continue;
            };
            let candidates = [
                (d2(tail, s), i, false, false),
                (d2(tail, e), i, true, false),
                (d2(head, e), i, false, true),
                (d2(head, s), i, true, true),
            ];
            // Most edges cannot improve the current match. Reject them
            // together before updating the index and orientation.
            if !candidates.iter().any(|c| c.0 < best.0) {
                continue;
            }
            for c in candidates {
                if c.0 < best.0 {
                    best = c;
                }
            }
            // No later edge can beat the first exact join. Strict comparison
            // above preserves the original choice when several ends coincide.
            if best.0 == 0.0 {
                break;
            }
        }
        let (_, idx, rev, at_front) = best;
        let (original_index, mut p) = polys.swap_remove(idx);
        directions[original_index] = if rev { -1.0 } else { 1.0 };
        if rev {
            p.reverse();
        }
        if at_front {
            if d2(p[p.len() - 1], head) < 1e-18 {
                p.pop();
            }
            for q in p.into_iter().rev() {
                chain.push_front(q);
            }
        } else {
            let mut it = p.into_iter();
            if let Some(first) = it.next() {
                if d2(first, tail) >= 1e-18 {
                    chain.push_back(first);
                }
            }
            chain.extend(it);
        }
    }
    (chain.into(), directions)
}

fn family_from_stored_line(
    ln: &document::entities::hatch::HatchPatternLine,
) -> crate::scene::model::hatch_model::PatFamily {
    let (ca, sa) = (ln.angle.cos(), ln.angle.sin());
    let dx = ln.offset.x * ca + ln.offset.y * sa;
    let dy = -ln.offset.x * sa + ln.offset.y * ca;
    crate::scene::model::hatch_model::PatFamily {
        angle_deg: ln.angle.to_degrees() as f32,
        x0: 0.0,
        y0: 0.0,
        dx: dx as f32,
        dy: dy as f32,
        dashes: ln.dash_lengths.iter().map(|&d| d as f32).collect(),
    }
}

/// Whether a hatch loop's edges, taken in their stored order, run end to end
/// and come back to where they began (each edge may be stored either way
/// round). A closed polyline edge closes its loop by itself.
fn loop_runs_round(
    path: &document::entities::BoundaryPath,
    edge_polys: &[Vec<[f64; 2]>],
) -> bool {
    if path.edges.iter().any(|edge| {
        matches!(edge, document::entities::BoundaryEdge::Polyline(poly) if poly.is_closed)
    }) {
        return true;
    }
    let ends: Vec<([f64; 2], [f64; 2])> = edge_polys
        .iter()
        .filter_map(|poly| Some((*poly.first()?, *poly.last()?)))
        .collect();
    let Some(&(a, b)) = ends.first() else {
        return false;
    };
    let size = ends
        .iter()
        .flat_map(|&(p, q)| [p, q])
        .fold(0.0_f64, |m, p| m.max((p[0] - a[0]).abs()).max((p[1] - a[1]).abs()));
    let tolerance = (size * 1e-6).max(1e-9);
    let same = |p: [f64; 2], q: [f64; 2]| {
        (p[0] - q[0]).abs() <= tolerance && (p[1] - q[1]).abs() <= tolerance
    };
    'start: for (start, mut at) in [(a, b), (b, a)] {
        for &(p, q) in &ends[1..] {
            if same(p, at) {
                at = q;
            } else if same(q, at) {
                at = p;
            } else {
                continue 'start;
            }
        }
        if same(at, start) {
            return true;
        }
    }
    false
}

/// Thins a hatch boundary longer than `cap` vertices until it fits, keeping
/// every loop. Loops are separated by a NaN vertex; `local` runs parallel to
/// `boundary` and keeps the same vertices. Each loop is simplified with a
/// tolerance that starts at a millionth of the boundary's extent and doubles
/// until the whole boundary fits. Only when even the smallest loops cannot fit
/// are trailing loops dropped, whole.
fn thin_hatch_boundary(boundary: &mut Vec<[f64; 2]>, local: &mut Vec<[f32; 2]>, cap: usize) {
    let is_break = |p: &[f64; 2]| !(p[0].is_finite() && p[1].is_finite());
    let parallel = local.len() == boundary.len();
    let mut loops = Vec::new();
    let mut start = 0;
    for (index, point) in boundary.iter().enumerate() {
        if is_break(point) {
            loops.push(start..index);
            start = index + 1;
        }
    }
    loops.push(start..boundary.len());
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for point in boundary.iter().filter(|p| !is_break(p)) {
        for axis in 0..2 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let extent = (max[0] - min[0]).hypot(max[1] - min[1]);
    if parallel && extent.is_finite() && extent > 0.0 {
        let mut tolerance = extent * 1e-6;
        for _ in 0..48 {
            let mut keep: Vec<bool> = boundary.iter().map(is_break).collect();
            let mut total = loops.len() - 1;
            for range in &loops {
                total += keep_loop_vertices(boundary, range.clone(), tolerance, &mut keep);
            }
            if total <= cap {
                let kept = |index: &usize| keep[*index];
                *boundary = (0..boundary.len()).filter(kept).map(|i| boundary[i]).collect();
                *local = (0..local.len()).filter(kept).map(|i| local[i]).collect();
                return;
            }
            tolerance *= 2.0;
        }
    }
    let cut = boundary[..cap]
        .iter()
        .rposition(is_break)
        .unwrap_or(boundary.len());
    boundary.truncate(cut);
    if parallel {
        local.truncate(cut);
    }
}

/// Marks in `keep` the vertices of the loop `range` that a Douglas-Peucker
/// pass with `tolerance` retains, and returns how many that is. The loop is
/// split at the vertex farthest from its first, so a closed loop keeps at
/// least three vertices; loops of four or fewer are kept whole.
fn keep_loop_vertices(
    points: &[[f64; 2]],
    range: std::ops::Range<usize>,
    tolerance: f64,
    keep: &mut [bool],
) -> usize {
    if range.len() <= 4 {
        keep[range.clone()].iter_mut().for_each(|k| *k = true);
        return range.len();
    }
    let distance = |p: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
    };
    let (first, last) = (range.start, range.end - 1);
    let far = (first + 1..last)
        .max_by(|&i, &j| {
            let di = distance(points[i], points[first], points[first]);
            let dj = distance(points[j], points[first], points[first]);
            di.total_cmp(&dj)
        })
        .unwrap_or(last);
    keep[first] = true;
    keep[far] = true;
    keep[last] = true;
    let mut count = if far == last { 2 } else { 3 };
    let mut stack = vec![(first, far), (far, last)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let Some((index, worst)) = (a + 1..b)
            .map(|i| (i, distance(points[i], points[a], points[b])))
            .max_by(|x, y| x.1.total_cmp(&y.1))
        else {
            continue;
        };
        if worst > tolerance {
            keep[index] = true;
            count += 1;
            stack.push((a, index));
            stack.push((index, b));
        }
    }
    count
}

// The kernel triangulates each boundary on the CPU, so a hatch keeps
// at most this many boundary vertices. Every loop must survive the
// limit or even-odd island detection breaks: a dropped outline leaves
// only its islands filled. Past the limit the loops are thinned below,
// after spline refinement, not dropped.
const MAX_HATCH_MODEL_VERTS: usize = 16_384;

/// From the plane a HATCH is stored in to the drawing's X and Y.
fn hatch_plane_xy(dxf: &DxfHatch) -> impl Fn(f64, f64) -> [f64; 2] + '_ {
    let normal = (dxf.normal.x, dxf.normal.y, dxf.normal.z);
    move |x, y| {
        let (wx, wy, _) =
            crate::entities::transform::ocs_point_to_wcs((x, y, dxf.elevation), normal);
        [wx, wy]
    }
}

/// A closed loop in the plane of its hatch, and the path it comes from.
type LocalLoop<'a> = (Vec<[f64; 2]>, &'a BoundaryPath);

struct HatchLoops<'a> {
    /// The loops in the drawing's X and Y.
    rings: Vec<Vec<[f64; 2]>>,
    /// The same loops, one for one, in the plane of the hatch.
    local_rings: Vec<LocalLoop<'a>>,
    /// The boxes around texts, both ways.
    text_boxes: Vec<(Vec<[f64; 2]>, LocalLoop<'a>)>,
}

/// The loops of a HATCH that can bound its fill, and the boxes around the
/// texts it leaves clear.
fn hatch_loops(dxf: &DxfHatch) -> HatchLoops<'_> {
    let to_xy = hatch_plane_xy(dxf);
    let mut rings = Vec::new();
    let mut local_rings = Vec::new();
    let mut text_boxes = Vec::new();

    for path in &dxf.paths {
        // TEXTBOX boundary paths (flag bit 3) are the boxes around the
        // texts the hatch leaves clear. They never fill on their own (one
        // taken as a fill boundary paints its rectangle solid: a phantom
        // bar), so they are set apart here and cut a hole further down
        // only where they lie inside the filled area.
        let text_box = path.flags.bits() & 8 != 0;
        // Skip loops flagged not closed (flag bit 5) in a solid or gradient
        // fill: such a loop is left out even when its edges meet, so it
        // neither fills nor cuts an island. A pattern hatch keeps it like
        // any other loop.
        let fills_area = dxf.is_solid || dxf.gradient_color.enabled;
        if fills_area && path.flags.is_not_closed() {
            continue;
        }
        let mut edge_polys: Vec<Vec<[f64; 2]>> = Vec::new();
        for edge in &path.edges {
            if let Some(curve) = crate::entities::hatch::edge_curve(edge) {
                edge_polys.push(curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE));
            }
        }
        // A pattern hatch keeps a loop flagged not closed (#2549) only
        // when its edges really run end to end back to where they began.
        // A remnant whose edges do not meet (a jump back, zero-length
        // edges) is left out, as a fill leaves it out: closing it by force
        // made a sliver that cut a stray hole.
        if path.flags.is_not_closed() && !loop_runs_round(path, &edge_polys) {
            continue;
        }
        let mut local_ring = chain_path_edges(edge_polys);
        if local_ring.is_empty() {
            continue;
        }
        if let [first, _, .., last] = local_ring[..] {
            if (first[0] - last[0]).abs() > 1e-5 || (first[1] - last[1]).abs() > 1e-5 {
                local_ring.push(first);
            }
        }
        let ring: Vec<[f64; 2]> = local_ring
            .iter()
            .map(|point| to_xy(point[0], point[1]))
            .collect();
        if text_box {
            if local_ring.len() >= 4 {
                text_boxes.push((ring, (local_ring, path)));
            }
            continue;
        }
        rings.push(ring);
        local_rings.push((local_ring, path));
    }
    HatchLoops { rings, local_rings, text_boxes }
}

/// The outline a HATCH fills: its kept loops, a NaN vertex between them.
#[derive(Default)]
struct HatchOutline<'a> {
    boundary: Vec<[f64; 2]>,
    /// The same vertices in the plane of the hatch.
    local: Vec<[f32; 2]>,
    exterior: Vec<bool>,
    sources: Vec<Vec<Handle>>,
    /// The loops with spline edges, and where they stand in `boundary`.
    spline_paths: Vec<SplineLoop<'a>>,
}

type SplineLoop<'a> = (&'a BoundaryPath, Vec<[f64; 2]>, std::ops::Range<usize>);

/// The loops the island style of `dxf` keeps, of all its `rings`.
fn styled_outline<'a>(
    dxf: &DxfHatch,
    rings: Vec<Vec<[f64; 2]>>,
    local_rings: Vec<LocalLoop<'a>>,
) -> HatchOutline<'a> {
    let (keeps, depths) = kept_loops(dxf, &rings, &local_rings);
    let mut outline = HatchOutline::default();
    for (((ring, (local, path)), depth), keep) in
        rings.into_iter().zip(local_rings).zip(depths).zip(keeps)
    {
        if !keep {
            continue;
        }
        if !outline.boundary.is_empty() {
            outline.boundary.push([f64::NAN, f64::NAN]);
            outline.local.push([f32::NAN, f32::NAN]);
        }
        let range = outline.boundary.len()..outline.boundary.len() + ring.len();
        outline.boundary.extend(ring);
        outline.local.extend(local.iter().map(|&[x, y]| [x as f32, y as f32]));
        if path
            .edges
            .iter()
            .any(|edge| matches!(edge, document::entities::BoundaryEdge::Spline(_)))
        {
            outline.spline_paths.push((path, local, range));
        }
        outline.exterior.push(depth == 0);
        outline.sources.push(path.boundary_handles.clone());
    }
    outline
}

/// The loops of `dxf` that bound its fill under its island style, by even-odd,
/// as the hatch is drawn.
pub fn filled_hatch_paths(dxf: &DxfHatch) -> Vec<BoundaryPath> {
    let loops = hatch_loops(dxf);
    let (keeps, _) = kept_loops(dxf, &loops.rings, &loops.local_rings);
    let kept = loops.local_rings.iter().zip(keeps).filter(|(_, keep)| *keep);
    kept.map(|((_, path), _)| (*path).clone()).collect()
}

/// Which loops the island style of `dxf` keeps, and how deep each one lies.
fn kept_loops(
    dxf: &DxfHatch,
    rings: &[Vec<[f64; 2]>],
    local_rings: &[LocalLoop<'_>],
) -> (Vec<bool>, Vec<usize>) {
    // A single loop cannot nest inside anything, and nothing nests inside
    // it: its depth is definitionally zero, `Outer` and `Ignore` keep it
    // and `Normal` keeps it. Asking the kernel still runs the full
    // simplify pass, which turned a cadastral parcel boundary carrying
    // hundreds of thousands of folded-back segments into minutes per
    // hatch while opening.
    let depths = if rings.len() > 1 {
        ocs_geom::geom2d::ring_nesting_depths(rings)
    } else {
        vec![0]
    };
    // The island style picks loops by their path flags: Normal keeps the
    // loops flagged external (bit 0), derived (bit 2) or outermost
    // (bit 4), and any loop one level in — a selected island of island
    // the reference flags 0 is not filled, while a first island flagged
    // 0 by another writer still cuts its hole — Outer those flagged
    // external or outermost, and a first island flagged 0 too (the
    // hole a band such as a bent bar's outline leaves, #3503), Ignore only
    // those flagged external. A counter stored as an external loop is a
    // hole even with Ignore. When no loop carries the flag the style
    // needs, nesting depth picks them instead.
    let style_keeps = |path: &document::entities::BoundaryPath| {
        use document::entities::hatch::BoundaryPathFlags;
        let external = BoundaryPathFlags::EXTERNAL.bits();
        let derived = BoundaryPathFlags::DERIVED.bits();
        let outermost = BoundaryPathFlags::OUTERMOST.bits();
        let bits = path.flags.bits();
        match dxf.style {
            document::entities::HatchStyleType::Normal => {
                bits & (external | derived | outermost) != 0
            }
            document::entities::HatchStyleType::Outer => bits & (external | outermost) != 0,
            document::entities::HatchStyleType::Ignore => bits & external != 0,
        }
    };
    let by_flags = local_rings.iter().any(|(_, path)| style_keeps(path));
    let keep = |(_, path): &LocalLoop<'_>, depth: usize| {
        if by_flags {
            style_keeps(path)
                || (matches!(
                    dxf.style,
                    document::entities::HatchStyleType::Normal
                        | document::entities::HatchStyleType::Outer
                ) && depth <= 1)
        } else {
            match dxf.style {
                document::entities::HatchStyleType::Normal => true,
                document::entities::HatchStyleType::Outer => depth <= 1,
                document::entities::HatchStyleType::Ignore => depth == 0,
            }
        }
    };
    let keeps = local_rings.iter().zip(&depths).map(|(ring, depth)| keep(ring, *depth)).collect();
    (keeps, depths)
}

// Even-odd: whether `p` lies in the area the closed rings fill.
fn filled(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    let mut inside = false;
    for ring in rings {
        for s in ring.windows(2) {
            let (a, b) = (s[0], s[1]);
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
            {
                inside = !inside;
            }
        }
    }
    inside
}
fn cross(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]) > 0.0
    };
    let lo = |v: &[[f64; 2]], i: usize| v.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min);
    let hi = |v: &[[f64; 2]], i: usize| v.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max);
    let (min, max) = ([lo(a, 0), lo(a, 1)], [hi(a, 0), hi(a, 1)]);
    b.windows(2).any(|t| {
        let (t0, t1) = (t[0], t[1]);
        if t0[0].max(t1[0]) < min[0]
            || t0[0].min(t1[0]) > max[0]
            || t0[1].max(t1[1]) < min[1]
            || t0[1].min(t1[1]) > max[1]
        {
            return false;
        }
        a.windows(2).any(|s| {
            side(t0, t1, s[0]) != side(t0, t1, s[1])
                && side(s[0], s[1], t0) != side(s[0], s[1], t1)
        })
    })
}

impl HatchOutline<'_> {
    /// A text box cuts a hole only where it lies wholly inside the filled
    /// area: every corner filled, no edge crossing a kept loop or an
    /// earlier box, and no kept loop or earlier box inside it (holes that
    /// overlap garble the even-odd fill). Any other box is left out, as
    /// before.
    fn leave_texts_clear(&mut self, text_boxes: Vec<(Vec<[f64; 2]>, LocalLoop<'_>)>) {
        if text_boxes.is_empty() {
            return;
        }
        let kept: Vec<Vec<[f64; 2]>> = self
            .boundary
            .split(|p| p[0].is_nan())
            .map(<[[f64; 2]]>::to_vec)
            .collect();
        let mut cut: Vec<Vec<[f64; 2]>> = Vec::new();
        for (ring, (local, path)) in text_boxes {
            let own = std::slice::from_ref(&ring);
            let clear = ring.iter().all(|&p| filled(&kept, p))
                && !kept.iter().chain(&cut).any(|other| cross(&ring, other))
                && !kept.iter().chain(&cut).any(|other| other.iter().any(|&p| filled(own, p)))
                && !cut.iter().any(|other| ring.iter().any(|&p| filled(std::slice::from_ref(other), p)));
            if !clear {
                continue;
            }
            self.boundary.push([f64::NAN, f64::NAN]);
            self.local.push([f32::NAN, f32::NAN]);
            self.boundary.extend(ring.iter().copied());
            self.local.extend(local.iter().map(|&[x, y]| [x as f32, y as f32]));
            self.exterior.push(false);
            self.sources.push(path.boundary_handles.clone());
            cut.push(ring);
        }
    }

    /// Sample the loops with spline edges as finely as their fill needs, at
    /// the precision it is drawn with around `world_origin`.
    fn refine_splines(&mut self, dxf: &DxfHatch, world_origin: [f64; 2]) {
        let to_xy = hatch_plane_xy(dxf);
        let project = |point: [f64; 2]| {
            let [x, y] = to_xy(point[0], point[1]);
            [
                (x - world_origin[0]) as f32 as f64,
                (y - world_origin[1]) as f32 as f64,
            ]
        };
        for (path, ring, range) in std::mem::take(&mut self.spline_paths).into_iter().rev() {
            if range.end > self.boundary.len() {
                continue;
            }
            let curves = || {
                path.edges
                    .iter()
                    .filter_map(crate::entities::hatch::edge_curve)
                    .collect()
            };
            if let Some(refined) = ocs_geom::geom2d::refine_spline_boundary(&ring, curves, project) {
                if self.boundary.len() - range.len() + refined.len() > MAX_HATCH_MODEL_VERTS {
                    continue;
                }
                self.boundary.splice(range.clone(), refined.iter().map(|p| to_xy(p[0], p[1])));
                self.local.splice(
                    range,
                    refined.into_iter().map(|[x, y]| [x as f32, y as f32]),
                );
            }
        }
    }
}

/// The pattern a HATCH is filled with. For a gradient also its first stop,
/// the fill's start colour (not the entity colour), so the model draws
/// stop-0 → stop-1. `prebaked`: the hatch carries its own pattern lines.
fn fill_pattern(
    dxf: &DxfHatch,
    color: [f32; 4],
    prebaked: bool,
) -> (model::hatch_model::HatchPattern, Option<[f32; 4]>) {
    let mut gradient_color1: Option<[f32; 4]> = None;
    let pattern = if dxf.gradient_color.is_enabled() {
        let stop = |i: usize| {
            dxf.gradient_color
                .colors
                .get(i)
                .and_then(|e| e.color.rgb())
                .map(|(r, g, b)| {
                    [
                        r as f32 / 255.0,
                        g as f32 / 255.0,
                        b as f32 / 255.0,
                        color[3],
                    ]
                })
        };
        gradient_color1 = stop(0);
        let color1 = gradient_color1.unwrap_or(color);
        // The stored colour counts; the tint stands in only where a
        // one-colour gradient has no second one.
        let color2 = stop(1).unwrap_or_else(|| {
            if dxf.gradient_color.is_single_color {
                let tint = dxf.gradient_color.color_tint as f32;
                model::hatch_model::gradient_tint_color(color1, tint)
            } else {
                color
            }
        });
        let angle_deg = dxf.gradient_color.angle.to_degrees() as f32;
        let (kind, invert) =
            model::hatch_model::GradientKind::from_name(&dxf.gradient_color.name);
        model::hatch_model::HatchPattern::Gradient {
            angle_deg,
            color2,
            kind,
            invert,
            shift: dxf.gradient_color.shift as f32,
            frame: None,
        }
    } else if dxf.is_solid {
        model::hatch_model::HatchPattern::Solid
    } else if prebaked {
        model::hatch_model::HatchPattern::Pattern(
            dxf.pattern
                .lines
                .iter()
                .map(family_from_stored_line)
                .collect(),
        )
    } else {
        let pat_name = &dxf.pattern.name;
        if let Some(entry) = crate::scene::model::hatch_patterns::find(pat_name) {
            // A hatch with no stored lines is drawn from the catalog at
            // its size in the current drawing, imperial or metric.
            crate::scene::model::hatch_patterns::drawing_pattern(entry)
        } else if matches!(
            dxf.pattern_type,
            document::entities::hatch::HatchPatternType::UserDefined
        ) {
            // User-defined hatch: parallel lines at `pattern_angle`, spaced
            // `pattern_scale` apart, plus a perpendicular set when
            // `is_double`. Its name ("_U") is not a catalog pattern.
            // Build BASE families (angle 0, and 90 for the cross set) with
            // unit perpendicular spacing; the HatchModel's angle_offset
            // (= pattern_angle) and scale (= pattern_scale) below rotate and
            // space them — exactly as a predefined .PAT pattern is applied —
            // so the angle/scale is applied once, not doubled. Replaces the
            // old fallback that forced every user-defined hatch to flat
            // horizontal lines at the wrong spacing (#278).
            let fam = |angle_deg: f32| model::hatch_model::PatFamily {
                angle_deg,
                x0: 0.0,
                y0: 0.0,
                dx: 0.0,
                dy: 1.0,
                dashes: vec![],
            };
            let mut fams = vec![fam(0.0)];
            if dxf.is_double {
                fams.push(fam(90.0));
            }
            model::hatch_model::HatchPattern::Pattern(fams)
        } else {
            model::hatch_model::HatchPattern::Pattern(vec![model::hatch_model::PatFamily {
                angle_deg: 0.0,
                x0: 0.0,
                y0: 0.0,
                dx: 0.0,
                dy: 5.0 * dxf.pattern_scale as f32,
                dashes: vec![],
            }])
        }
    };
    (pattern, gradient_color1)
}

/// The centre of the box around `boundary`, or zero when it has no point.
fn centre_of(boundary: &[[f64; 2]]) -> [f64; 2] {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &[x, y] in boundary {
        if x.is_finite() && y.is_finite() {
            if x < min_x {
                min_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if x > max_x {
                max_x = x;
            }
            if y > max_y {
                max_y = y;
            }
        }
    }
    if min_x.is_finite() && min_y.is_finite() {
        [(min_x + max_x) * 0.5, (min_y + max_y) * 0.5]
    } else {
        [0.0, 0.0]
    }
}

/// Move the pattern `lines` a HATCH stores, as the families `fams`, next to
/// `anchor` (see the caller), all by one shift.
fn anchor_stored_lines(
    fams: &mut [model::hatch_model::PatFamily],
    lines: &[document::entities::HatchPatternLine],
    anchor: [f64; 2],
) {
    let Some(reference) = lines.first() else {
        return;
    };
    let rb = reference.base_point;
    let spacing = lines
        .iter()
        .map(|l| l.offset.length())
        .fold(0.0_f64, f64::max)
        .max(1e-6);
    let cell = spacing * 64.0;
    // The fold must be a shift the reference family maps onto
    // itself, or its lines move: a grid of `cell` in X and Y
    // is one only for level and plumb lines. At 45° a fold
    // of (cell, 0) moved ANSI31 by a quarter of its spacing
    // on a UTM drawing. So fold across the lines by 64 of the
    // family's offsets, and along them by whole dash periods.
    let dir = [reference.angle.cos(), reference.angle.sin()];
    let normal = [-dir[1], dir[0]];
    let offset = [reference.offset.x, reference.offset.y];
    let across = offset[0] * normal[0] + offset[1] * normal[1];
    let mut d = [rb.x - anchor[0], rb.y - anchor[1]];
    if across.abs() > 1e-9 {
        let lines = (d[0] * normal[0] + d[1] * normal[1]) / across;
        let k = (lines / 64.0).round() * 64.0;
        d = [d[0] - k * offset[0], d[1] - k * offset[1]];
    }
    let period: f64 = reference.dash_lengths.iter().map(|l| l.abs()).sum();
    let along = if period > 1e-9 {
        period * (cell / period).round().max(1.0)
    } else {
        cell
    };
    let m = ((d[0] * dir[0] + d[1] * dir[1]) / along).round();
    let (ox, oy) = (d[0] - m * along * dir[0], d[1] - m * along * dir[1]);
    for (fam, ln) in fams.iter_mut().zip(lines) {
        fam.x0 = (ln.base_point.x - rb.x + ox) as f32;
        fam.y0 = (ln.base_point.y - rb.y + oy) as f32;
    }
}

impl Scene {
    pub fn hatch_model_from_dxf(dxf: &DxfHatch, color: [f32; 4]) -> Option<HatchModel> {
        // Build the boundary in f64 first so the precision-preserving
        // origin computation below sees full WCS precision. We only cast
        // to f32 once at the end, after subtracting the AABB centre, so
        // the stored offsets are small-magnitude with high f32 precision
        // even on large UTM-scale drawings.
        let HatchLoops { rings, local_rings, text_boxes } = hatch_loops(dxf);
        if rings.is_empty() {
            return None;
        }

        let mut outline = styled_outline(dxf, rings, local_rings);
        // The Ignore style hatches over islands and text alike.
        if !matches!(dxf.style, document::entities::HatchStyleType::Ignore) {
            outline.leave_texts_clear(text_boxes);
        }
        // When the HATCH carries its own resolved pattern-line geometry
        // (angle + world-unit offset, exactly as the DWG stores it), use THAT
        // instead of re-deriving spacing from the name-matched catalog entry
        // × pattern_scale. The catalog's base spacing (e.g. metric acadiso
        // ANSI31 = 3.175) rarely matches what the drawing was authored against
        // (imperial 0.125), so the catalog path rendered lines up to ~25×
        // (= inch→mm) too coarse — a dense fill collapsed to a few stray
        // lines. The stored offset is the authoritative world-unit spacing, so
        // the resulting families are already final: no pattern_scale / angle
        // is re-applied (see `prebaked` below and the HatchModel fields).
        let prebaked =
            !dxf.is_solid && !dxf.gradient_color.is_enabled() && !dxf.pattern.lines.is_empty();

        let (pattern, gradient_color1) = fill_pattern(dxf, color, prebaked);

        let name = if dxf.gradient_color.is_enabled() {
            dxf.gradient_color.name.clone()
        } else if dxf.is_solid {
            "SOLID".into()
        } else {
            dxf.pattern.name.clone()
        };

        // Precision-preserving cast f64 → f32: pick an `world_origin`
        // anchor (boundary AABB centre in f64) and store every vertex
        // as a small f32 offset from it. NaN separators are preserved
        // so the in_polygon ray-cast still sees the path breaks.
        let world_origin = centre_of(&outline.boundary);

        outline.refine_splines(dxf, world_origin);
        if outline.boundary.len() > MAX_HATCH_MODEL_VERTS {
            thin_hatch_boundary(&mut outline.boundary, &mut outline.local, MAX_HATCH_MODEL_VERTS);
        }
        let HatchOutline {
            boundary,
            local: local_boundary,
            exterior: boundary_exterior,
            sources: boundary_sources,
            ..
        } = outline;

        let boundary_f32: Vec<[f32; 2]> = boundary
            .iter()
            .map(|&[x, y]| {
                if x.is_finite() && y.is_finite() {
                    [(x - world_origin[0]) as f32, (y - world_origin[1]) as f32]
                } else {
                    [f32::NAN, f32::NAN]
                }
            })
            .collect();

        let storage = crate::entities::curve::ocs_plane(dxf.normal, dxf.elevation);
        let mut model = HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: Some([dxf.pattern_origin().x, dxf.pattern_origin().y]),
            render_instance: None,
            boundary: std::sync::Arc::new(boundary_f32),
            boundary_wcs: None,
            fill_plane: Some(model::hatch_model::FillPlane {
                origin: storage.origin,
                x_axis: storage.x_axis,
                y_axis: storage.y_axis,
            }),
            fill_plane_boundary: Some(std::sync::Arc::new(local_boundary)),
            boundary_exterior: Some(std::sync::Arc::new(boundary_exterior)),
            boundary_sources: Some(std::sync::Arc::new(boundary_sources)),
            boundary_paths: Some(std::sync::Arc::new(dxf.paths.clone())),
            style: dxf.style,
            pattern,
            name,
            // A gradient starts from its first stop; other fills use the
            // entity colour.
            color: gradient_color1.unwrap_or(color),
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: if prebaked {
                0.0
            } else {
                dxf.pattern_angle as f32
            },
            scale: if prebaked {
                1.0
            } else {
                dxf.pattern_scale as f32
            },
            world_origin,
            draw_depth: 0.0,
        };
        // Anchor the prebaked families near the geometry, tracking the pattern
        // origin. The DWG base points sit at the pattern's *authored* origin,
        // which on a UTM drawing can be ~1e6 units from the hatch. Handing the
        // shader `base - world_origin` (~1e6) is wrong two ways: it consumes
        // `x0/y0` as f32 (so ~0.5 m quantization shreds the phase — boundaries
        // are unaffected, they ride the double-single relative-to-eye path), AND
        // it evaluates the pattern that far from its origin. Multi-family
        // aggregate patterns (AR-CONC, AR-SAND, GRAVEL, …) are effectively
        // quasi-periodic: their families only cohere into the intended
        // stones/grains near their shared origin and dissolve into scattered
        // dashes at large offsets.
        //
        // So fold the origin's offset from `world_origin` down to a small,
        // coherence-safe remainder on a grid of `spacing * 64` (many multiples
        // of the pattern spacing — well inside the coherence range yet far
        // larger than any realistic grip drag). Applying ONE common fold (from
        // the reference line) preserves each family's relative phase, which is
        // what forms the stones. Because the origin grip / Origin X/Y edit
        // shifts every base point by the same delta, the sub-grid remainder
        // tracks that delta 1:1, so the grip still moves the fill; a grid
        // crossing (a whole `spacing * 64` drag) is never hit in practice.
        // A fill that does not lie level is patterned in its own plane, from
        // its anchor there rather than from `world_origin` (#4896).
        let anchor = model.pattern_anchor();
        if prebaked {
            if let model::hatch_model::HatchPattern::Pattern(fams) = &mut model.pattern {
                anchor_stored_lines(fams, &dxf.pattern.lines, anchor);
            }
        }
        Some(model)
    }

    /// Build a solid-fill HatchModel for a DXF Solid entity.
    /// SOLID corners use Z-order. Preserve it in the projected hatch as well so
    /// intentionally crossing geometry is not silently rewritten.
    pub(in crate::scene) fn solid_hatch_model(solid: &DxfSolid, color: [f32; 4]) -> HatchModel {
        // Keep the corners in f64 until the AABB centre is known, then store
        // each as a small f32 offset from it — same precision-preserving anchor
        // `hatch_model_from_dxf` uses. Casting the absolute WCS corner straight
        // to f32 costs ~0.06 units of resolution at UTM magnitudes (~1e6), so
        // the quad snapped to a grid and the fill drifted off its outline.
        let wcs = crate::entities::solid::wcs_corners(solid);
        let order = [0, 1, 3, 2];
        let corners: [[f64; 2]; 4] = order.map(|index| [wcs[index][0], wcs[index][1]]);
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for c in &corners {
            for i in 0..2 {
                if c[i] < min[i] {
                    min[i] = c[i];
                }
                if c[i] > max[i] {
                    max[i] = c[i];
                }
            }
        }
        let world_origin = if min[0].is_finite() && min[1].is_finite() {
            [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5]
        } else {
            [0.0, 0.0]
        };
        let boundary = corners
            .iter()
            .map(|c| {
                [
                    (c[0] - world_origin[0]) as f32,
                    (c[1] - world_origin[1]) as f32,
                ]
            })
            .collect();
        HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            boundary: std::sync::Arc::new(boundary),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: model::hatch_model::HatchPattern::Solid,
            name: "SOLID".into(),
            color,
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            world_origin,
            draw_depth: 0.0,
        }
    }
}
