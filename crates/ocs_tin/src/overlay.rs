// Ported from acadrust (MPL-2.0), classes/civil/create/merge.rs; this file stays under MPL-2.0.
//! Merging TIN surfaces: the lower (or higher) of two or more surfaces
//! everywhere, as one static TIN surface.
//!
//! The surfaces are cut on an integer grid ([`GRID`]) with exact
//! predicates, so edges that two surfaces share, or that lie on one line,
//! are handled exactly; a point of one surface within a micrometre of
//! another's edge is put on it ([`ON`]), and a surface ending inside
//! another meets it with a wall 1 mm wide ([`WALL`]). All triangle edges of all sources, and the lines
//! where two overlapping planes cross, are snap rounded (each segment is
//! routed through the grid cells of every end point and crossing point it
//! passes), which leaves segments that meet only at their ends. Those are
//! the constraints of a constrained triangulation; which source triangle
//! covers each of its triangles is found by walking across it, changing
//! sides at each source edge crossed, so no triangle is classified by
//! testing a point near an edge.

use crate::{invalid, Error, Tin, Vector3};
use std::collections::VecDeque;

// The cut's maps hash with foldhash at a fixed seed: fast, and the same
// order every run.
type HashMap<K, V> = std::collections::HashMap<K, V, foldhash::fast::FixedState>;
type HashSet<K> = std::collections::HashSet<K, foldhash::fast::FixedState>;

/// Which elevation a merge keeps where surfaces overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeKeep {
    /// The lowest surface.
    Minimum,
    /// The highest surface.
    Maximum,
    /// The later surface: each one wins wherever it is, over the ones
    /// before it (keep new; the reference application's Paste Surface, TBC's "finish
    /// replaces existing").
    Last,
}

/// What a boundary does to a volume overlay, in the order the boundaries
/// are applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryKind {
    /// Hides what is outside all its outlines.
    Outer,
    /// Hides what is inside any of its outlines.
    Hide,
    /// Shows again what is inside any of its outlines.
    Show,
    /// Limits the data, not the triangles: no effect on an overlay.
    DataClip,
}

/// The lowest (highest, or latest) of `sources`, each a surface's drawn
/// triangles in drawing units of `unit` metres, as one static surface:
/// a TIN surface that is the lowest (or highest) of `surfaces`:
/// wherever two or more of them cover a point, the merged surface is at the
/// lowest (highest) of their elevations there; wherever one covers it
/// alone, at that one; and nowhere else, so holes stay holes unless another
/// surface covers them. Inside one triangle of each surface both are
/// planes, so each triangle overlap is kept whole, or split along the line
/// where the two planes cross. Along the edge of a surface the lowest
/// (highest) elevation wins, so the overlap is exact; where a lower
/// surface ends inside a higher one, the step between them is a wall 1 mm
/// wide outside that edge (a TIN cannot hold a vertical step).
/// Surfaces that share an edge (adjacent design surfaces) join along it.
///
/// With [`MergeKeep::Last`] each surface wins wherever it is over the ones
/// before it, whatever the elevations: where a later surface ends inside
/// an earlier one, the step is the same 1 mm wall outside the later
/// surface's edge (its elevation on the edge, the earlier surface's 1 mm
/// outside), and in a later surface's hole the earlier one shows.
///
/// Points are placed on a grid of 2^-24 m (about 0.06 micrometres), so a
/// source point moves by at most 0.05 micrometres in plan. The grid, the
/// micrometre and the wall are in metres: the drawing's coordinates are
/// converted by its linear unit (INSUNITS; a unitless drawing is taken to
/// be in metres), so the wall is 1 mm in a millimetre or a feet drawing too.
///
/// The result is a static surface of its own triangles (as
/// a static surface); the sources are read, not kept as
/// a definition. Refused when fewer than two surfaces are given, one is
/// given twice, a handle is not a TIN or grid surface with triangles, or a
/// surface's drawn triangles overlap.
pub fn merge_surfaces(sources: &[Vec<[Vector3; 3]>], keep: MergeKeep, unit: f64) -> Result<Tin, Error> {
    if sources.len() < 2 {
        return Err(invalid("a merge needs two or more surfaces"));
    }
    let (vertices, triangles, hidden) = overlay(sources, keep, unit)?;
    Ok(Tin { vertices, triangles, drawn: hidden.iter().map(|h| !h).collect() })
}

/// The overlay of `sources` (each one's drawn triangles, in drawing units
/// of `unit` metres) under `keep`, as [`add_tin_surface_merged`] describes
/// it: its points, counter-clockwise triangles and hidden flags (hidden
/// where no source is), ready for a static surface.
pub fn overlay(sources: &[Vec<[Vector3; 3]>], keep: MergeKeep, unit: f64) -> Result<(Vec<Vector3>, Vec<[usize; 3]>, Vec<bool>), Error> {
    let (sources, origin) = on_grid(sources, &[], unit)?;
    let (points, z, triangles, hidden) = merge(&sources, keep)?;
    if hidden.iter().all(|h| *h) {
        return Err(invalid("the merged surface has no triangles"));
    }
    Ok((drawing_points(&points, &z, origin, unit), triangles, hidden))
}

/// The overlay of a volume surface's `base` and `comparison` (each one's
/// drawn triangles, in drawing units of `unit` metres): its points, at the
/// comparison's elevation minus the base's, its counter-clockwise
/// triangles, and their hidden flags (hidden where either surface is
/// missing). The surfaces are cut along all their edges as a merge cuts
/// them, and each triangle knows the triangle of each surface it lies in
/// from the walk across the cut, not from a point tested near an edge; so
/// on each triangle the depth is one plane, and a prism of its corners'
/// depths is its exact volume. Refused when the surfaces share no area
/// (only touching along an edge is no overlap).
///
/// `boundaries` limit it, applied in order as the reference application applies boundary
/// definitions: each a type and its closed outlines (points in drawing
/// units, without the closing point). An outer boundary hides what is
/// outside all its outlines, a hide boundary what is inside any of them,
/// and a show boundary shows again what is inside any of them (where both
/// surfaces are). Each outline is one more set of cut edges, crossed in
/// the same walk, so a triangle crossing it is split along it and the
/// limited volume stays exact. Refused when an outline crosses or touches
/// itself or has no area, or when the boundaries leave nothing.
pub fn volume_overlay(base: &[[Vector3; 3]], comparison: &[[Vector3; 3]], unit: f64, boundaries: &[(BoundaryKind, Vec<Vec<Vector3>>)]) -> Result<(Vec<Vector3>, Vec<[usize; 3]>, Vec<bool>), Error> {
    let outlines: Vec<&Vec<Vector3>> = boundaries.iter().flat_map(|(_, o)| o).collect();
    let extra: Vec<Vector3> = outlines.iter().flat_map(|o| o.iter().copied()).collect();
    let (sources, origin) = on_grid(&[base.to_vec(), comparison.to_vec()], &extra, unit)?;
    let mut segs = weld(source_segments(&sources), &sources);
    // Outline k is source 2 + k, its inside "triangle" 0.
    for (k, o) in outlines.iter().enumerate() {
        let ring = outline_on_grid(o, origin, unit)?;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            // Counter-clockwise: the inside is on the left of a -> b.
            let (p, q, left, right) = if a < b { (a, b, 0, NONE) } else { (b, a, NONE, 0) };
            segs.push(Seg { p, q, source: 2 + k as u32, left, right });
        }
    }
    let n = 2 + outlines.len();
    let cut = Arrangement::new(&segs, n)?;
    let cdt = &cut.cdt;
    let mut z = vec![f64::NAN; cdt.pts.len()];
    let (mut triangles, mut hidden) = (Vec::new(), Vec::new());
    let mut overlap = false;
    for (t, tri) in cdt.tri.iter().enumerate() {
        if tri.iter().any(|v| *v < 4) {
            continue;
        }
        let state = &cut.state[n * t..n * (t + 1)];
        let (b, c) = (state[0], state[1]);
        let both = b != NONE && c != NONE;
        overlap |= both;
        let mut shown = both;
        let mut k = 2;
        for (kind, o) in boundaries {
            let inside = state[k..k + o.len()].iter().any(|s| *s != NONE);
            k += o.len();
            shown = match kind {
                BoundaryKind::Outer => shown && inside,
                BoundaryKind::Hide => shown && !inside,
                BoundaryKind::Show => shown || (both && inside),
                BoundaryKind::DataClip => shown,
            };
        }
        triangles.push(tri.map(|v| v as usize));
        hidden.push(!shown);
        if !both {
            continue;
        }
        // Triangles a boundary hides keep their depths too.
        let (pb, pc) = (sources[0].planes[b as usize], sources[1].planes[c as usize]);
        for v in tri {
            let v = *v as usize;
            if z[v].is_nan() {
                let p = metres(cdt.pts[v]);
                z[v] = pc.at(p) - pb.at(p);
            }
        }
    }
    if !overlap {
        return Err(invalid("the surfaces do not overlap"));
    }
    if hidden.iter().all(|h| *h) {
        return Err(invalid("the boundaries leave nothing of the overlap"));
    }
    // A point only hidden triangles use has no depth.
    let z: Vec<f64> = z.into_iter().map(|e| if e.is_nan() { 0.0 } else { e }).collect();
    Ok((drawing_points(&cdt.pts, &z, origin, unit), triangles, hidden))
}

/// A part of a surface cut out by [`clip_surface`].
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// The part, its hidden triangles outside the outlines and the surface.
    pub tin: Tin,
    /// Its plan area, in square drawing units.
    pub area: f64,
    /// The plan area asked for: more than `area` where the surface does not
    /// reach.
    pub wanted: f64,
}

/// The part of a surface (its drawn triangles, in drawing units of `unit`
/// metres) inside any of the closed outlines `inside` and outside all of
/// `outside` (points without the closing point). Only the triangles the
/// outlines cross are split, along them; every other one is kept as it is,
/// so the part lies on the surface everywhere. Refused when an outline
/// crosses or touches itself or has no area, or when nothing is left.
pub fn clip_surface(surface: &[[Vector3; 3]], unit: f64, inside: &[Vec<Vector3>], outside: &[Vec<Vector3>]) -> Result<Clip, Error> {
    let nothing = || invalid("the surface has no triangles inside the boundary");
    let near = near_outlines(surface, inside, outside);
    if near.is_empty() {
        return Err(nothing());
    }
    let outlines: Vec<&Vec<Vector3>> = inside.iter().chain(outside).collect();
    let extra: Vec<Vector3> = outlines.iter().flat_map(|o| o.iter().copied()).collect();
    let (sources, origin) = on_grid(&[near], &extra, unit)?;
    let mut segs = weld(source_segments(&sources), &sources);
    // Outline k is source 1 + k, its inside "triangle" 0.
    for (k, o) in outlines.iter().enumerate() {
        let ring = outline_on_grid(o, origin, unit)?;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            // Counter-clockwise: the inside is on the left of a -> b.
            let (p, q, left, right) = if a < b { (a, b, 0, NONE) } else { (b, a, NONE, 0) };
            segs.push(Seg { p, q, source: 1 + k as u32, left, right });
        }
    }
    let n = 1 + outlines.len();
    let Arrangement { cdt, state } = Arrangement::new(&segs, n)?;
    let mut z = vec![f64::NAN; cdt.pts.len()];
    let mut hidden = vec![true; cdt.tri.len()];
    let (mut area, mut wanted) = (0.0, 0.0);
    let square = GRID * GRID / (unit * unit) / 2.0;
    for (t, tri) in cdt.tri.iter().enumerate() {
        if tri.iter().any(|v| *v < 4) {
            continue;
        }
        let state = &state[n * t..n * (t + 1)];
        let within = |s: &[u32]| s.iter().any(|s| *s != NONE);
        let [a, b, c] = tri.map(|v| cdt.pts[v as usize]);
        let size = orient(a, b, c) as f64 * square;
        let asked = within(&state[1..1 + inside.len()]) && !within(&state[1 + inside.len()..]);
        if asked {
            wanted += size;
        }
        if state[0] == NONE {
            continue;
        }
        if asked {
            area += size;
            hidden[t] = false;
        }
        let plane = sources[0].planes[state[0] as usize];
        for v in tri {
            let v = *v as usize;
            // The part's own triangles say where its points are.
            if z[v].is_nan() || asked {
                z[v] = plane.at(metres(cdt.pts[v]));
            }
        }
    }
    if area <= 0.0 {
        return Err(nothing());
    }
    let (points, z, triangles, hidden) = finish(cdt, z, hidden);
    let tin = Tin { vertices: drawing_points(&points, &z, origin, unit), triangles, drawn: hidden.iter().map(|h| !h).collect() };
    Ok(Clip { tin, area, wanted })
}

/// The triangles that may have a part inside the outlines `inside`: those
/// within one, and those an outline may cross.
fn near_outlines(surface: &[[Vector3; 3]], inside: &[Vec<Vector3>], outside: &[Vec<Vector3>]) -> Vec<[Vector3; 3]> {
    let bounds = |points: &[Vector3]| {
        points.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)])
    };
    let meet = |a: &[f64; 4], b: &[f64; 4]| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
    let whole: Vec<[f64; 4]> = inside.iter().map(|o| bounds(o)).collect();
    let sides = |o: &'_ Vec<Vector3>| (0..o.len()).map(|k| bounds(&[o[k], o[(k + 1) % o.len()]])).collect::<Vec<_>>();
    let edges: Vec<[f64; 4]> = inside.iter().chain(outside).flat_map(sides).collect();
    let holds = |o: &[Vector3], p: Vector3| {
        let mut within = false;
        for k in 0..o.len() {
            let (a, b) = (o[k], o[(k + 1) % o.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                within = !within;
            }
        }
        within
    };
    surface
        .iter()
        .filter(|t| {
            let b = bounds(&t[..]);
            whole.iter().any(|w| meet(w, &b)) && (edges.iter().any(|e| meet(e, &b)) || inside.iter().any(|o| holds(o, t[0])))
        })
        .copied()
        .collect()
}

/// How close in height, in metres, the two surfaces of a crossing must be
/// at a point to meet there: one micrometre (the rounding of elevations of
/// a few hundred metres is far below it).
const MEET: f64 = 1e-6;

/// A string of [`crossing_lines`]: its points (drawing units), whether it
/// is closed, and whether it is the edge of an area where the surfaces
/// coincide.
pub type CrossingString = (Vec<Vector3>, bool, bool);

/// Where surfaces `a` and `b` (each one's drawn triangles, in drawing units
/// of `unit` metres) cross: the strings, and the plan area where they
/// coincide (square drawing units). They are cut along all their edges as
/// a volume surface cuts them, so on each piece the height of `b` above `a`
/// is one plane, and the crossing is a straight line across it. Each piece
/// point gets that height once (the surfaces are continuous, so all pieces
/// around a point agree), and where the height changes sign along a piece
/// edge the crossing point is taken from that edge's two points, so the
/// pieces on both sides of it end their lines at one point and the strings
/// join without gaps. Points within [`MEET`] in height are on both
/// surfaces: a piece with all three is an area where they coincide, and an
/// edge with both ends on them is on a string where the pieces on its two
/// sides are on different sides (or outside the overlap); edges between a
/// coincident piece and any other are the coincident area's edge.
pub fn crossing_lines(a: &[[Vector3; 3]], b: &[[Vector3; 3]], unit: f64) -> Result<(Vec<CrossingString>, f64), Error> {
    let (sources, origin) = on_grid(&[a.to_vec(), b.to_vec()], &[], unit)?;
    let cut = Arrangement::new(&weld(source_segments(&sources), &sources), 2)?;
    let cdt = &cut.cdt;
    let covered = |t: usize| cdt.tri[t].iter().all(|v| *v >= 4) && cut.state[2 * t] != NONE && cut.state[2 * t + 1] != NONE;
    // Each point's height of b above a, and its elevation.
    let (mut depth, mut z) = (vec![f64::NAN; cdt.pts.len()], vec![f64::NAN; cdt.pts.len()]);
    for (t, tri) in cdt.tri.iter().enumerate() {
        if !covered(t) {
            continue;
        }
        let (pa, pb) = (sources[0].planes[cut.state[2 * t] as usize], sources[1].planes[cut.state[2 * t + 1] as usize]);
        for v in tri {
            let v = *v as usize;
            if depth[v].is_nan() {
                let p = metres(cdt.pts[v]);
                z[v] = pa.at(p);
                depth[v] = pb.at(p) - z[v];
            }
        }
    }
    let meet = MEET / unit;
    let sign = |v: u32| {
        let d = depth[v as usize];
        if d.abs() <= meet {
            0i8
        } else if d > 0.0 {
            1
        } else {
            -1
        }
    };
    // Each overlap piece's side: b above a (1), below (-1), coincident (0),
    // or crossing over inside it (2).
    let side: Vec<Option<i8>> = (0..cdt.tri.len())
        .map(|t| {
            covered(t).then(|| {
                let s = cdt.tri[t].map(sign);
                if s.contains(&1) && s.contains(&-1) { 2 } else { s.iter().sum::<i8>().signum() }
            })
        })
        .collect();
    // A string point: a piece point (both halves the same) or the crossing
    // on the edge between two piece points.
    let key = |u: u32, w: u32| ((u.min(w) as u64) << 32) | u.max(w) as u64;
    let pair = |p: u64, q: u64| (p.min(q), p.max(q));
    let mut lines: HashSet<(u64, u64)> = HashSet::default();
    let mut edges: HashSet<(u64, u64)> = HashSet::default();
    let mut area = 0.0;
    for (t, tri) in cdt.tri.iter().enumerate() {
        let Some(here) = side[t] else { continue };
        let s = tri.map(sign);
        if here == 0 {
            area += orient(cdt.pts[tri[0] as usize], cdt.pts[tri[1] as usize], cdt.pts[tri[2] as usize]) as f64 * GRID * GRID / 2.0;
        }
        if here == 2 {
            // One point above, one below: the line runs between the two
            // places where the height is zero.
            let mut ends = Vec::with_capacity(2);
            for k in 0..3 {
                let (u, w) = (tri[k], tri[(k + 1) % 3]);
                if s[k] == 0 {
                    ends.push(key(u, u));
                }
                if s[k] * s[(k + 1) % 3] == -1 {
                    ends.push(key(u, w));
                }
            }
            lines.insert(pair(ends[0], ends[1]));
        }
        for k in 0..3 {
            if s[k] != 0 || s[(k + 1) % 3] != 0 {
                continue;
            }
            let n = cdt.nbr[t][k];
            let there = if n == NONE { None } else { side[n as usize] };
            // An edge between two pieces of the overlap is taken once.
            if there.is_some() && (n as usize) < t {
                continue;
            }
            let (u, w) = (tri[k], tri[(k + 1) % 3]);
            match (here, there) {
                (h, Some(o)) if h == o => {}
                (0, _) | (_, Some(0)) => {
                    edges.insert(pair(key(u, u), key(w, w)));
                }
                _ => {
                    lines.insert(pair(key(u, u), key(w, w)));
                }
            }
        }
    }
    // A string point in local drawing units.
    let place = |k: u64| {
        let (u, w) = ((k >> 32) as usize, (k & 0xffff_ffff) as usize);
        let (pu, pw) = (metres(cdt.pts[u]), metres(cdt.pts[w]));
        let f = if u == w { 0.0 } else { depth[u] / (depth[u] - depth[w]) };
        [(pu.0 + (pw.0 - pu.0) * f) / unit, (pu.1 + (pw.1 - pu.1) * f) / unit, z[u] + (z[w] - z[u]) * f]
    };
    let mut out = Vec::new();
    for (set, coincident) in [(&lines, false), (&edges, true)] {
        for (string, closed) in chain(set) {
            let local = straighten(string.into_iter().map(place).collect(), closed, STRAIGHT / unit);
            let points = local.into_iter().map(|[x, y, z]| Vector3::new(x + origin.0 / unit, y + origin.1 / unit, z)).collect();
            out.push((points, closed, coincident));
        }
    }
    Ok((out, area / (unit * unit)))
}

/// Segments joined into strings, each with whether it is closed. A string
/// runs on through every point where exactly two segments meet and ends at
/// any other (an open end, or where three or more meet).
fn chain(segments: &HashSet<(u64, u64)>) -> Vec<(Vec<u64>, bool)> {
    let mut segs: Vec<(u64, u64)> = segments.iter().copied().collect();
    segs.sort_unstable();
    let mut at: HashMap<u64, Vec<usize>> = HashMap::default();
    for (i, (p, q)) in segs.iter().enumerate() {
        at.entry(*p).or_default().push(i);
        at.entry(*q).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let follow = |start: u64, first: usize, used: &mut Vec<bool>| {
        let (mut line, mut here, mut e) = (vec![start], start, first);
        loop {
            used[e] = true;
            here = if segs[e].0 == here { segs[e].1 } else { segs[e].0 };
            line.push(here);
            let around = &at[&here];
            match around.iter().find(|i| !used[**i]) {
                Some(i) if around.len() == 2 => e = *i,
                _ => break,
            }
        }
        line
    };
    let mut out = Vec::new();
    let mut ends: Vec<u64> = at.iter().filter(|(_, s)| s.len() != 2).map(|(p, _)| *p).collect();
    ends.sort_unstable();
    for p in ends {
        for e in at[&p].clone() {
            if !used[e] {
                out.push(follow(p, e, &mut used));
            }
        }
    }
    // What is left are rings.
    for e in 0..segs.len() {
        if !used[e] {
            out.push(follow(segs[e].0, e, &mut used));
        }
    }
    out.into_iter()
        .map(|mut line| {
            let closed = line.len() > 3 && line.first() == line.last();
            if closed {
                line.pop();
            }
            (line, closed)
        })
        .collect()
}

/// How far, in metres, a string point may be off the straight line past
/// it and still be left out: 0.1 micrometre.
const STRAIGHT: f64 = 1e-7;

/// A string without the points that lie on the straight line between the
/// points kept either side of them (within `tolerance`, in 3D). A closed
/// string keeps its first point.
fn straighten(points: Vec<[f64; 3]>, closed: bool, tolerance: f64) -> Vec<[f64; 3]> {
    let mut all = points;
    if closed {
        all.push(all[0]);
    }
    let off = |a: [f64; 3], b: [f64; 3], p: [f64; 3]| {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let f = if len2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + (p[2] - a[2]) * d[2]) / len2).clamp(0.0, 1.0) };
        let q = [a[0] + d[0] * f - p[0], a[1] + d[1] * f - p[1], a[2] + d[2] * f - p[2]];
        (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt()
    };
    let mut kept = vec![all[0]];
    let mut from = 0;
    for i in 1..all.len().saturating_sub(1) {
        // Point i can go if every point since the last kept one is on the
        // line from that one to point i + 1.
        if !(from + 1..=i).all(|j| off(all[from], all[i + 1], all[j]) <= tolerance) {
            kept.push(all[i]);
            from = i;
        }
    }
    if all.len() > 1 {
        kept.push(all[all.len() - 1]);
    }
    if closed {
        kept.pop();
    }
    kept
}

/// A boundary outline (drawing units, without its closing point) on the
/// grid, local to `origin`, counter-clockwise, repeated points dropped.
/// Refused when it has no area or crosses or touches itself.
fn outline_on_grid(points: &[Vector3], origin: (f64, f64), unit: f64) -> Result<Vec<P>, Error> {
    let mut ring: Vec<P> = Vec::with_capacity(points.len());
    for p in points {
        let g = (((p.x * unit - origin.0) / GRID).round() as i64, ((p.y * unit - origin.1) / GRID).round() as i64);
        if ring.last() != Some(&g) {
            ring.push(g);
        }
    }
    while ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    if ring.len() < 3 {
        return Err(invalid("a boundary outline has no area"));
    }
    let m = ring.len();
    let edge = |i: usize| (ring[i], ring[(i + 1) % m]);
    // Edges are sorted by their lowest x, so each is tested only against
    // those starting before it ends.
    let mut order: Vec<usize> = (0..m).collect();
    let low_x = |i: &usize| {
        let (a, b) = edge(*i);
        a.0.min(b.0)
    };
    order.sort_unstable_by_key(low_x);
    for (n, i) in order.iter().enumerate() {
        let (a, b) = edge(*i);
        let right = a.0.max(b.0);
        for j in &order[n + 1..] {
            let (c, d) = edge(*j);
            if c.0.min(d.0) > right {
                break;
            }
            let next = (i + 1) % m == *j || (j + 1) % m == *i;
            if next {
                // Neighbours share one end: they only may not fold back
                // over each other.
                let (shared, u, v) = if (i + 1) % m == *j { (b, a, d) } else { (a, b, c) };
                if orient(shared, u, v) == 0 && (u.0 - shared.0) as i128 * (v.0 - shared.0) as i128 + (u.1 - shared.1) as i128 * (v.1 - shared.1) as i128 > 0 {
                    return Err(invalid("a boundary outline crosses itself"));
                }
            } else if segments_meet((a, b), (c, d)) {
                return Err(invalid("a boundary outline crosses itself"));
            }
        }
    }
    let area: i128 = (0..m).map(|i| orient((0, 0), ring[i], ring[(i + 1) % m])).sum();
    if area == 0 {
        return Err(invalid("a boundary outline has no area"));
    }
    if area < 0 {
        ring.reverse();
    }
    Ok(ring)
}

/// Whether two segments share a point (crossing, touching or overlapping),
/// exactly.
fn segments_meet((a, b): (P, P), (c, d): (P, P)) -> bool {
    let within = |p: P, q: P, r: P| r.0 >= p.0.min(q.0) && r.0 <= p.0.max(q.0) && r.1 >= p.1.min(q.1) && r.1 <= p.1.max(q.1);
    let (d1, d2, d3, d4) = (orient(c, d, a), orient(c, d, b), orient(a, b, c), orient(a, b, d));
    if ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0)) {
        return true;
    }
    (d1 == 0 && within(c, d, a)) || (d2 == 0 && within(c, d, b)) || (d3 == 0 && within(a, b, c)) || (d4 == 0 && within(a, b, d))
}

/// The sources in metres on the grid, local to the lowest corner of them
/// and the `extra` points (itself on the grid, so a grid point plus the
/// origin is a float), and that origin.
fn on_grid(sources: &[Vec<[Vector3; 3]>], extra: &[Vector3], unit: f64) -> Result<(Vec<Source>, (f64, f64)), Error> {
    let sources: Vec<Vec<[Vector3; 3]>> = sources.iter().map(|s| s.iter().map(|t| t.map(|p| Vector3::new(p.x * unit, p.y * unit, p.z))).collect()).collect();
    let extra: Vec<Vector3> = extra.iter().map(|p| Vector3::new(p.x * unit, p.y * unit, p.z)).collect();
    let all = || sources.iter().flatten().flatten().chain(&extra);
    let (ox, oy) = all().fold((f64::INFINITY, f64::INFINITY), |(x, y), p| (x.min(p.x), y.min(p.y)));
    let origin = ((ox / GRID).floor() * GRID, (oy / GRID).floor() * GRID);
    if !all().all(|p| (p.x - origin.0) / GRID < EXTENT && (p.y - origin.1) / GRID < EXTENT) {
        return Err(invalid("the surfaces are spread over more than 65 km"));
    }
    Ok((sources.iter().map(|s| Source::new(s, origin)).collect(), origin))
}

/// Grid points with elevations, back in drawing units.
fn drawing_points(points: &[P], z: &[f64], origin: (f64, f64), unit: f64) -> Vec<Vector3> {
    points.iter().zip(z).map(|(p, z)| Vector3::new((p.0 as f64 * GRID + origin.0) / unit, (p.1 as f64 * GRID + origin.1) / unit, *z)).collect()
}

/// A surface's drawn triangles with a plan area, as the overlay takes
/// them: degenerate and clockwise ones are left out. Refused when none is
/// left.
pub fn surface_triangles(drawn: impl IntoIterator<Item = [Vector3; 3]>) -> Result<Vec<[Vector3; 3]>, Error> {
    let tris: Vec<[Vector3; 3]> = drawn.into_iter().filter(|[a, b, c]| proper((a.x, a.y), (b.x, b.y), (c.x, c.y))).collect();
    if tris.is_empty() {
        return Err(invalid("a merge source surface has no triangles"));
    }
    Ok(tris)
}

/// Counter-clockwise and not degenerate, by the test
/// `add_tin_surface_from_triangles` applies.
fn proper(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> bool {
    let longest = [(a, b), (b, c), (c, a)].iter().map(|(p, q)| (q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).fold(0.0, f64::max);
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) > 1e-12 * longest
}

/// The grid the merge cuts on, in metres: a power of two, so grid points
/// near map coordinates are exact floats.
const GRID: f64 = 1.0 / 16_777_216.0;

/// The largest extent the merge cuts, in grid points (about 65 km), so
/// the exact tests stay inside 128-bit integers.
const EXTENT: f64 = (1u64 << 40) as f64;

/// A grid point (local to the merge's origin).
type P = (i64, i64);

const NONE: u32 = u32::MAX;

/// Twice the signed area of `a, b, c`, exactly: positive counter-clockwise.
fn orient(a: P, b: P, c: P) -> i128 {
    (b.0 - a.0) as i128 * (c.1 - a.1) as i128 - (b.1 - a.1) as i128 * (c.0 - a.0) as i128
}

/// A grid point in metres (local).
fn metres(p: P) -> (f64, f64) {
    (p.0 as f64 * GRID, p.1 as f64 * GRID)
}

/// A plane `z = z0 + gx (x - x0) + gy (y - y0)`.
#[derive(Clone, Copy)]
struct Plane {
    x0: f64,
    y0: f64,
    z0: f64,
    gx: f64,
    gy: f64,
}

impl Plane {
    fn through(a: Vector3, b: Vector3, c: Vector3) -> Plane {
        let (bx, by, bz, cx, cy, cz) = (b.x - a.x, b.y - a.y, b.z - a.z, c.x - a.x, c.y - a.y, c.z - a.z);
        let d = bx * cy - by * cx;
        Plane { x0: a.x, y0: a.y, z0: a.z, gx: (bz * cy - by * cz) / d, gy: (bx * cz - bz * cx) / d }
    }

    fn at(&self, (x, y): (f64, f64)) -> f64 {
        self.z0 + self.gx * (x - self.x0) + self.gy * (y - self.y0)
    }
}

/// A source surface on the grid: its triangles that keep a plan area there,
/// and their planes (in local metres, from the unrounded points).
struct Source {
    triangles: Vec<[P; 3]>,
    planes: Vec<Plane>,
}

impl Source {
    fn new(tris: &[[Vector3; 3]], (ox, oy): (f64, f64)) -> Source {
        let mut s = Source { triangles: Vec::new(), planes: Vec::new() };
        for t in tris {
            let local = t.map(|p| Vector3::new(p.x - ox, p.y - oy, p.z));
            let g = local.map(|p| ((p.x / GRID).round() as i64, (p.y / GRID).round() as i64));
            // One no wider than rounding can make it is left out, and its
            // edges are welded onto one another (see `weld`).
            let longest = (0..3).map(|k| ((g[k].0 - g[(k + 1) % 3].0) as f64).hypot((g[k].1 - g[(k + 1) % 3].1) as f64)).fold(0.0, f64::max);
            if orient(g[0], g[1], g[2]) as f64 > FLAT as f64 * longest {
                s.triangles.push(g);
                s.planes.push(Plane::through(local[0], local[1], local[2]));
            }
        }
        s
    }
}

/// A segment to cut along: a source triangle edge, with the source's
/// triangle on each side (`NONE` outside it), or a line where two planes
/// cross (`source` `NONE`).
#[derive(Clone, Copy)]
struct Seg {
    p: P,
    q: P,
    source: u32,
    left: u32,
    right: u32,
}

/// Each source's triangle edges, once each.
fn source_segments(sources: &[Source]) -> Vec<Seg> {
    let mut segs = Vec::new();
    for (s, src) in sources.iter().enumerate() {
        let mut index: HashMap<(P, P), usize> = HashMap::default();
        for (t, tri) in src.triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                let (lo, hi) = if a < b { (a, b) } else { (b, a) };
                let i = *index.entry((lo, hi)).or_insert_with(|| {
                    segs.push(Seg { p: lo, q: hi, source: s as u32, left: NONE, right: NONE });
                    segs.len() - 1
                });
                // The triangle is on the left of its counter-clockwise edge.
                if a < b {
                    segs[i].left = t as u32;
                } else {
                    segs[i].right = t as u32;
                }
            }
        }
    }
    segs
}

/// Each source edge split at the points of other sources lying on it
/// (within [`ON`]), so it passes through them: both pieces keep the edge's
/// triangles on either side. It is split at its own source's points within
/// [`FLAT`] too: a triangle thinner than the grid (points along a straight
/// string make many) may be flat or turned over on it, and its long edge
/// must then follow its other two, or the triangles on both sides overlap. A point is left out where moving the edge onto
/// it would turn one of those triangles over (one thinner than [`ON`]).
fn weld(segs: Vec<Seg>, sources: &[Source]) -> Vec<Seg> {
    let size = cell_size(segs.iter().map(|s| (s.p, s.q)));
    let cell = |p: P| (p.0.div_euclid(size), p.1.div_euclid(size));
    let mut bins: HashMap<(i64, i64), Vec<(P, u32)>> = HashMap::default();
    let mut seen = HashSet::default();
    for s in &segs {
        for v in [s.p, s.q] {
            if seen.insert((v, s.source)) {
                bins.entry(cell(v)).or_default().push((v, s.source));
            }
        }
    }
    let mut out = Vec::with_capacity(segs.len());
    for s in segs {
        let mut on: Vec<(i128, P)> = Vec::new();
        cells_along((s.p, s.q), ON, size, |c| {
            for (v, src) in bins.get(&c).into_iter().flatten() {
                // A point within reach of the edge's end is at that
                // end already: splitting the edge there would split
                // every edge out of the end, with wedges thinner than
                // the grid between them, which snap rounding may swap.
                let near = |e: P| (v.0 - e.0).abs() <= ON && (v.1 - e.1).abs() <= ON;
                let own = *src == s.source;
                let on_it = if own { *v != s.p && *v != s.q && touches((s.p, s.q), *v, 2 * FLAT) } else { !near(s.p) && !near(s.q) && touches((s.p, s.q), *v, 2 * ON) };
                if on_it {
                    on.push(((v.0 - s.p.0) as i128 * (s.q.0 - s.p.0) as i128 + (v.1 - s.p.1) as i128 * (s.q.1 - s.p.1) as i128, *v));
                }
            }
        });
        if on.is_empty() {
            out.push(s);
            continue;
        }
        on.sort_unstable();
        on.dedup_by_key(|(_, v)| *v);
        // The third corner of the triangle on each side: each piece keeps
        // the left one on its left and the right one on its right.
        let apex = |t: u32| {
            (t != NONE).then(|| *sources[s.source as usize].triangles[t as usize].iter().find(|c| **c != s.p && **c != s.q).expect("a triangle on its edge"))
        };
        let (left, right) = (apex(s.left), apex(s.right));
        // A sliver may collapse onto the edge (its corner is the point),
        // not turn over.
        let keeps = |a: P, b: P| left.map_or(true, |l| orient(a, b, l) >= 0) && right.map_or(true, |r| orient(a, b, r) <= 0);
        let mut from = s.p;
        for v in on.into_iter().map(|(_, v)| v) {
            if keeps(from, v) && keeps(v, s.q) {
                out.push(Seg { p: from, q: v, ..s });
                from = v;
            }
        }
        out.push(Seg { p: from, q: s.q, ..s });
    }
    out
}

/// How far outside a surface's edge the foot of its wall is, in grid
/// points: 1 mm.
const WALL: f64 = 0.001 / GRID;

/// Where a surface ends inside another one, a TIN cannot hold the step
/// between them, so it is made a wall 1 mm wide: each source's outer edges
/// (with the source on one side only, holes included) are copied [`WALL`]
/// outward, and at each corner the two copies are joined. Points on the
/// edge then keep the lowest (highest) of the surfaces there, and points on
/// the copy only have the surfaces outside it. Where nothing is outside an
/// edge, its copy lies in hidden triangles and changes nothing.
fn walls(edges: &[Seg]) -> Vec<Seg> {
    let mut out: Vec<(P, P)> = Vec::new();
    // Per source, each corner's copied ends of the edges into it and out of
    // it, with the source on the left of each edge.
    let mut corners: HashMap<(u32, P), (Vec<P>, Vec<P>)> = HashMap::default();
    for s in edges {
        let (a, b) = match (s.left == NONE, s.right == NONE) {
            (false, true) => (s.p, s.q),
            (true, false) => (s.q, s.p),
            _ => continue,
        };
        let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
        let f = WALL / dx.hypot(dy);
        // Outward is to the right of a -> b.
        let (nx, ny) = ((dy * f).round() as i64, (-dx * f).round() as i64);
        let (oa, ob) = ((a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny));
        out.push((oa, ob));
        corners.entry((s.source, b)).or_default().0.push(ob);
        corners.entry((s.source, a)).or_default().1.push(oa);
    }
    let mut keys: Vec<(u32, P)> = corners.keys().copied().collect();
    keys.sort_unstable();
    for key in keys {
        let (ins, outs) = &corners[&key];
        for i in ins {
            for o in outs {
                out.push((*i, *o));
            }
        }
    }
    let mut out: Vec<(P, P)> = out.into_iter().filter(|(p, q)| p != q).map(|(p, q)| if p < q { (p, q) } else { (q, p) }).collect();
    out.sort_unstable();
    out.dedup();
    out.into_iter().map(|(p, q)| Seg { p, q, source: NONE, left: NONE, right: NONE }).collect()
}

/// A merge as grid points, their elevations, counter-clockwise triangles and
/// which of them are hidden (no source there).
type Merged = (Vec<P>, Vec<f64>, Vec<[usize; 3]>, Vec<bool>);

/// The lowest (highest, or latest) of the sources, as grid points, their
/// elevations and counter-clockwise triangles, each hidden where no source
/// is (the gaps and holes inside the merged surface's outline, so its
/// hidden fill is only needed around it). Cut first along all source edges,
/// to find where planes overlap and cross; then again only along the lines
/// where the kept surface changes plane ([`kept_lines`]), so the edges of a
/// surface that loses there do not cut the one that wins into slivers.
fn merge(sources: &[Source], keep: MergeKeep) -> Result<Merged, Error> {
    let edges = source_segments(sources);
    let walls = walls(&edges);
    let mut segs = weld(edges, sources);
    segs.extend(walls);
    let first = Arrangement::new(&segs, sources.len())?;
    // Keeping the later surface needs no crossing lines: each triangle is
    // on its latest source's plane.
    let crossings = if keep == MergeKeep::Last { Vec::new() } else { first.crossings(sources, keep) };
    let z = elevations(&first, sources, keep);
    if let Ok(merged) = merge_kept(&first, &z, &crossings, sources, keep) {
        return Ok(merged);
    }
    // Straightened lines met where they should not: cut along everything.
    let last = if keep == MergeKeep::Last {
        first
    } else {
        segs.extend(crossings.into_iter().map(|(s, _)| s));
        Arrangement::new(&segs, sources.len())?
    };
    let n = sources.len();
    let z = elevations(&last, sources, keep);
    let hidden = last.state.chunks(n).map(|c| c.iter().all(|c| *c == NONE)).collect();
    Ok(finish(last.cdt, z, hidden))
}

/// The elevation of `p` on the kept one of the planes `covering` gives
/// (each source's triangle there), if any.
fn kept_at(covering: &[u32], sources: &[Source], keep: MergeKeep, p: (f64, f64)) -> Option<f64> {
    let on = covering.iter().enumerate().filter(|(_, c)| **c != NONE).map(|(s, c)| sources[s].planes[*c as usize].at(p));
    on.reduce(|a, b| match keep {
        MergeKeep::Minimum => a.min(b),
        MergeKeep::Maximum => a.max(b),
        MergeKeep::Last => b,
    })
}

/// Each point's elevation: the lowest (highest, latest) plane of the
/// triangles around it. On a crossing line both planes agree, and along a
/// surface's edge the lowest (highest, latest) wins. `NAN` where only hidden
/// triangles are.
fn elevations(cut: &Arrangement, sources: &[Source], keep: MergeKeep) -> Vec<f64> {
    let n = sources.len();
    let cdt = &cut.cdt;
    let mut z = vec![f64::NAN; cdt.pts.len()];
    // The latest source a point's elevation comes from (keep new).
    let mut from = vec![0usize; cdt.pts.len()];
    for (t, tri) in cdt.tri.iter().enumerate() {
        if tri.iter().any(|v| *v < 4) {
            continue;
        }
        for v in tri {
            let v = *v as usize;
            let p = metres(cdt.pts[v]);
            for (s, c) in cut.state[t * n..(t + 1) * n].iter().enumerate() {
                if *c != NONE {
                    let e = sources[s].planes[*c as usize].at(p);
                    let old = z[v];
                    z[v] = match keep {
                        _ if old.is_nan() => e,
                        MergeKeep::Minimum => old.min(e),
                        MergeKeep::Maximum => old.max(e),
                        MergeKeep::Last if s >= from[v] => e,
                        MergeKeep::Last => old,
                    };
                    from[v] = from[v].max(s);
                }
            }
        }
    }
    z
}

/// The longest edge of triangle `t` when it is too thin to keep: its
/// height under 4e-12 of its length (a surface record refuses 1e-12).
fn thin(cdt: &Cdt, t: usize) -> Option<usize> {
    let tri = cdt.tri[t];
    if tri.iter().any(|v| *v < 4) {
        return None;
    }
    let (k, square) = longest(cdt, t);
    let [a, b, c] = tri.map(|v| cdt.pts[v as usize]);
    (orient(a, b, c) as f64 <= 4e-12 * square).then_some(k)
}

/// The longest edge of triangle `t` and its squared length on the grid.
fn longest(cdt: &Cdt, t: usize) -> (usize, f64) {
    let square = |k: usize| {
        let (p, q) = (cdt.at(t as u32, k), cdt.at(t as u32, (k + 1) % 3));
        ((q.0 - p.0) as f64).powi(2) + ((q.1 - p.1) as f64).powi(2)
    };
    (0..3).map(|k| (k, square(k))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
}

/// Turns the longest edge of each too thin triangle, so its middle point
/// joins the triangle across: the edge moves by less than the grid, and
/// both halves are as hidden as the triangle across was.
fn turn_thin(cdt: &mut Cdt, hidden: &mut [bool]) {
    for first in 0..cdt.tri.len() {
        let mut todo = vec![first];
        // Points a grid step apart may turn in circles.
        let mut left = 256;
        while let Some(t) = todo.pop() {
            let Some(mut k) = thin(cdt, t) else { continue };
            if left == 0 {
                break;
            }
            left -= 1;
            let mut turn = t;
            if !cdt.convex(t as u32, k) {
                // The triangle across is nearly in line too, beyond one end:
                // its own longest edge first.
                if cdt.nbr[t][k] == NONE {
                    continue;
                }
                turn = cdt.nbr[t][k] as usize;
                k = longest(cdt, turn).0;
                if !cdt.convex(turn as u32, k) {
                    continue;
                }
            }
            let u = cdt.flip(turn as u32, k) as usize;
            hidden[turn] = hidden[u];
            todo.extend([t, turn, u]);
        }
    }
}

/// The merge on the triangulation `cdt`, with its points' elevations `z`.
fn finish(mut cdt: Cdt, mut z: Vec<f64>, mut is_hidden: Vec<bool>) -> Merged {
    turn_thin(&mut cdt, &mut is_hidden);
    let (mut triangles, mut hidden) = (Vec::new(), Vec::new());
    for (t, tri) in cdt.tri.iter().enumerate() {
        if tri.iter().all(|v| *v >= 4) {
            triangles.push(tri.map(|v| v as usize));
            hidden.push(is_hidden[t]);
        }
    }
    // A point only hidden triangles use takes the elevation of a
    // neighbour, as the fill does not show it.
    let mut changed = true;
    while changed {
        changed = false;
        for t in &triangles {
            if let Some(e) = t.iter().map(|v| z[*v]).find(|e| !e.is_nan()) {
                for v in t {
                    if z[*v].is_nan() {
                        z[*v] = e;
                        changed = true;
                    }
                }
            }
        }
    }
    let z = z.into_iter().map(|e| if e.is_nan() { 0.0 } else { e }).collect();
    (cdt.pts, z, triangles, hidden)
}

/// How far, in metres, a point may be off a plane and still be on it when
/// [`kept_lines`] looks for an edge the kept surface does not need.
const SAME: f64 = 1e-9;

/// The lines where the kept surface changes plane or ends: the pieces of
/// the `first` cut with different kept planes on their two sides (or with a
/// wall beside them), and the `crossings`; each run straightened between
/// the points where lines meet. A line the surface ends along has the
/// surface on its left or right (source 0), the others have no source.
fn kept_lines(first: &Arrangement, z: &[f64], crossings: &[(Seg, u32)], sources: &[Source], keep: MergeKeep) -> Vec<Seg> {
    let n = sources.len();
    let cdt = &first.cdt;
    let covering = |t: usize| &first.state[t * n..(t + 1) * n];
    let covered = |t: usize| cdt.tri[t].iter().all(|v| *v >= 4) && covering(t).iter().any(|c| *c != NONE);
    // Whether the points of `t` are on its kept planes: not in a wall.
    let flat = |t: usize| {
        cdt.tri[t].iter().all(|v| {
            let v = *v as usize;
            kept_at(covering(t), sources, keep, metres(cdt.pts[v])).is_some_and(|e| (e - z[v]).abs() <= SAME)
        })
    };
    let flat: Vec<bool> = (0..cdt.tri.len()).map(|t| covered(t) && flat(t)).collect();
    // Whether one plane is kept on both sides of the piece `u`-`w`.
    let same = |t: usize, o: usize, u: u32, w: u32| {
        let ends = [u, w].map(|v| metres(cdt.pts[v as usize]));
        if keep == MergeKeep::Last {
            let last = |t: usize| covering(t).iter().enumerate().rfind(|(_, c)| **c != NONE).map(|(s, c)| (s, *c));
            return last(t) == last(o);
        }
        let best = |t: usize| ends.map(|p| kept_at(covering(t), sources, keep, p).unwrap_or(f64::NAN));
        let (here, there) = (best(t), best(o));
        (0..n).any(|s| {
            let c = covering(t)[s];
            c != NONE && c == covering(o)[s] && (0..2).all(|k| {
                let e = sources[s].planes[c as usize].at(ends[k]);
                (e - here[k]).abs() <= SAME && (e - there[k]).abs() <= SAME
            })
        })
    };
    // The points: the cut's own, then the crossing lines' ends on its edges.
    let mut ids: HashMap<P, u32> = cdt.pts.iter().enumerate().skip(4).map(|(i, p)| (*p, i as u32)).collect();
    let mut place: Vec<P> = cdt.pts.clone();
    let mut height: Vec<f64> = z.to_vec();
    // Each piece's ends and which side the surface is on where it ends.
    let mut pieces: Vec<(u32, u32, Option<bool>)> = Vec::new();
    for t in 0..cdt.tri.len() {
        for k in 0..3 {
            let o = cdt.nbr[t][k];
            let (u, w) = (cdt.tri[t][k], cdt.tri[t][(k + 1) % 3]);
            if o == NONE || (o as usize) < t || u < 4 || w < 4 {
                continue;
            }
            let o = o as usize;
            match (covered(t), covered(o)) {
                (false, false) => {}
                // `t` is on the left of u -> w.
                (true, false) => pieces.push((u, w, Some(true))),
                (false, true) => pieces.push((u, w, Some(false))),
                (true, true) if flat[t] && flat[o] && same(t, o, u, w) => {}
                (true, true) => pieces.push((u, w, None)),
            }
        }
    }
    for (s, t) in crossings {
        let ends = [s.p, s.q].map(|p| {
            *ids.entry(p).or_insert_with(|| {
                place.push(p);
                height.push(height_at(first, z, sources, keep, p, *t).0);
                place.len() as u32 - 1
            })
        });
        pieces.push((ends[0], ends[1], None));
    }
    let mut known: HashSet<(u32, u32)> = HashSet::default();
    pieces.retain(|(u, w, _)| u != w && known.insert((*u.min(w), *u.max(w))));
    // Runs through the points where two pieces alike meet.
    let mut at: Vec<[u32; 2]> = vec![[NONE; 2]; place.len()];
    let mut count = vec![0u32; place.len()];
    for (i, (u, w, _)) in pieces.iter().enumerate() {
        for v in [*u, *w] {
            if let Some(slot) = at[v as usize].get_mut(count[v as usize] as usize) {
                *slot = i as u32;
            }
            count[v as usize] += 1;
        }
    }
    let through = |v: u32| {
        let [a, b] = at[v as usize];
        count[v as usize] == 2 && {
            let ((au, _, a), (bu, _, b)) = (pieces[a as usize], pieces[b as usize]);
            match (a, b) {
                (None, None) => true,
                // The surface stays on one side: one piece runs into the
                // point and the other out of it, or their sides differ.
                (Some(a), Some(b)) => ((au == v) != (bu == v)) == (a == b),
                _ => false,
            }
        }
    };
    let mut used = vec![false; pieces.len()];
    let mut out = Vec::new();
    let mut run = |start: u32, first: usize, used: &mut Vec<bool>| {
        let (mut line, mut here, mut e) = (vec![start], start, first);
        let side = pieces[first].2.map(|left| left == (pieces[first].0 == start));
        loop {
            used[e] = true;
            here = if pieces[e].0 == here { pieces[e].1 } else { pieces[e].0 };
            line.push(here);
            let next = at[here as usize].into_iter().find(|i| *i != e as u32);
            match next {
                Some(i) if here != start && through(here) && !used[i as usize] => e = i as usize,
                _ => break,
            }
        }
        // A ring is straightened as two halves, so it keeps its shape.
        let halves = if here == start { vec![&line[..=line.len() / 2], &line[line.len() / 2..]] } else { vec![&line[..]] };
        let (left, right) = match side {
            Some(true) => (0, NONE),
            Some(false) => (NONE, 0),
            None => (NONE, NONE),
        };
        for half in halves {
            for w in straight(half, &place, &height).windows(2) {
                out.push(Seg { p: place[w[0] as usize], q: place[w[1] as usize], source: if side.is_some() { 0 } else { NONE }, left, right });
            }
        }
    };
    for e in 0..pieces.len() {
        for v in [pieces[e].0, pieces[e].1] {
            if !used[e] && !through(v) {
                run(v, e, &mut used);
            }
        }
    }
    for e in 0..pieces.len() {
        if !used[e] {
            run(pieces[e].0, e, &mut used);
        }
    }
    out
}

/// The points of a run that its straight stretches need, so no point left
/// out is more than [`STRAIGHT`] off them.
fn straight(run: &[u32], place: &[P], height: &[f64]) -> Vec<u32> {
    let local = |v: u32| {
        let (p, o) = (place[v as usize], place[run[0] as usize]);
        [(p.0 - o.0) as f64 * GRID, (p.1 - o.1) as f64 * GRID, height[v as usize]]
    };
    let mut keep = vec![false; run.len()];
    keep[0] = true;
    keep[run.len() - 1] = true;
    let mut todo = vec![(0, run.len() - 1)];
    while let Some((i, j)) = todo.pop() {
        let (a, b) = (local(run[i]), local(run[j]));
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let length2 = d[0] * d[0] + d[1] * d[1];
        let mut worst = (0.0, i);
        for k in i + 1..j {
            let p = local(run[k]);
            let f = if length2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / length2).clamp(0.0, 1.0) };
            let off = (a[0] + d[0] * f - p[0]).hypot(a[1] + d[1] * f - p[1]).max((a[2] + d[2] * f - p[2]).abs());
            // A height that is not a number is off too.
            if off > worst.0 || off.is_nan() {
                worst = (if off.is_nan() { f64::INFINITY } else { off }, k);
            }
        }
        if worst.0 > STRAIGHT {
            keep[worst.1] = true;
            todo.extend([(i, worst.1), (worst.1, j)]);
        }
    }
    run.iter().zip(keep).filter(|(_, k)| *k).map(|(v, _)| *v).collect()
}

/// The kept elevation at grid point `p` of the `first` cut, whose points'
/// are `z`, and the triangle it is in, looked for from `start`. Beside an
/// edge or a point (as rounding may have put it) it is as on it, so a point
/// on a surface's edge is never taken to be down the wall outside it.
fn height_at(first: &Arrangement, z: &[f64], sources: &[Source], keep: MergeKeep, p: P, start: u32) -> (f64, u32) {
    let n = sources.len();
    let cdt = &first.cdt;
    let (t, _) = cdt.locate(p, start);
    if let Some(v) = cdt.tri[t as usize].iter().find(|v| (cdt.pts[**v as usize].0 - p.0).abs() <= FLAT && (cdt.pts[**v as usize].1 - p.1).abs() <= FLAT) {
        return (z[*v as usize], t);
    }
    let mut covering = first.state[t as usize * n..(t as usize + 1) * n].to_vec();
    let mut best = kept_at(&covering, sources, keep, metres(p));
    for k in 0..3 {
        let o = cdt.nbr[t as usize][k];
        if o == NONE || !touches((cdt.at(t, k), cdt.at(t, k + 1)), p, 2 * FLAT) {
            continue;
        }
        let other = &first.state[o as usize * n..(o as usize + 1) * n];
        best = match (best, kept_at(other, sources, keep, metres(p))) {
            (Some(a), Some(b)) => Some(match keep {
                MergeKeep::Minimum => a.min(b),
                MergeKeep::Maximum => a.max(b),
                // The latest source on either side.
                MergeKeep::Last => {
                    for (c, d) in covering.iter_mut().zip(other) {
                        if *c == NONE {
                            *c = *d;
                        }
                    }
                    kept_at(&covering, sources, keep, metres(p)).unwrap_or(a)
                }
            }),
            (a, b) => a.or(b),
        };
    }
    (best.unwrap_or(f64::NAN), t)
}

/// The merge cut only along its [`kept_lines`]. Refused when straightening
/// them left lines that do not bound the surface.
fn merge_kept(first: &Arrangement, z: &[f64], crossings: &[(Seg, u32)], sources: &[Source], keep: MergeKeep) -> Result<Merged, Error> {
    let last = Arrangement::new(&kept_lines(first, z, crossings, sources, keep), 1)?;
    let known: HashMap<P, f64> = first.cdt.pts.iter().zip(z).skip(4).map(|(p, z)| (*p, *z)).collect();
    let mut near = first.cdt.vt.get(4).copied().unwrap_or(0);
    let mut heights = vec![f64::NAN; last.cdt.pts.len()];
    for (p, height) in last.cdt.pts.iter().zip(&mut heights).skip(4) {
        *height = match known.get(p) {
            Some(z) => *z,
            None => {
                let (e, t) = height_at(first, z, sources, keep, *p, near);
                near = t;
                e
            }
        };
    }
    let hidden = last.state.iter().map(|c| *c == NONE).collect();
    Ok(finish(last.cdt, heights, hidden))
}

/// How far `mine` is below (above) `other`: zero or more where it is kept.
fn wins(keep: MergeKeep, mine: f64, other: f64) -> f64 {
    if keep == MergeKeep::Minimum { other - mine } else { mine - other }
}

/// The segments snap rounded, constrained-triangulated, and each triangle's
/// covering triangle of each source (`state`, `sources` entries per
/// triangle).
struct Arrangement {
    cdt: Cdt,
    state: Vec<u32>,
}

impl Arrangement {
    fn new(segs: &[Seg], sources: usize) -> Result<Arrangement, Error> {
        let chains = snap_round(&segs.iter().map(|s| (s.p, s.q)).collect::<Vec<_>>());
        let mut ids: HashMap<P, u32> = HashMap::default();
        let mut nodes: Vec<P> = Vec::new();
        // Each piece once, with the segments along it and whether each
        // runs from its lower to its higher point.
        let mut pieces: HashMap<(u32, u32), Vec<(u32, bool)>> = HashMap::default();
        for (i, chain) in chains.iter().enumerate() {
            let chain: Vec<u32> = chain
                .iter()
                .map(|p| {
                    *ids.entry(*p).or_insert_with(|| {
                        nodes.push(*p);
                        nodes.len() as u32 + 3
                    })
                })
                .collect();
            for w in chain.windows(2) {
                pieces.entry((w[0].min(w[1]), w[0].max(w[1]))).or_default().push((i as u32, w[0] < w[1]));
            }
        }
        let mut cdt = Cdt::new(&nodes);
        let mut keys: Vec<(u32, u32)> = pieces.keys().copied().collect();
        keys.sort_unstable();
        let mut sides: HashMap<(u32, u32), Vec<(u32, bool)>> = HashMap::default();
        for key in keys {
            for (x, y) in cdt.constrain(key.0, key.1)? {
                let k = (x.min(y), x.max(y));
                for (seg, up) in &pieces[&key] {
                    sides.entry(k).or_default().push((*seg, *up == (x < y)));
                }
            }
        }
        cdt.legalize_all();
        // Walk across the triangulation from a corner (outside every
        // source), changing sides at each source edge crossed.
        let mut state = vec![NONE; cdt.tri.len() * sources];
        let mut seen = vec![false; cdt.tri.len()];
        let start = cdt.vt[0] as usize;
        seen[start] = true;
        let mut todo = vec![start];
        let (mut s, mut steps): (Vec<u32>, Vec<(usize, u32, u32)>) = (Vec::with_capacity(sources), Vec::new());
        while let Some(t) = todo.pop() {
            for k in 0..3 {
                let n = cdt.nbr[t][k];
                if n == NONE {
                    continue;
                }
                let n = n as usize;
                let check = seen[n];
                let (u, w) = (cdt.tri[t][k], cdt.tri[t][(k + 1) % 3]);
                s.clear();
                s.extend_from_slice(&state[t * sources..(t + 1) * sources]);
                // `t` is left of u -> w: each source edge on it is crossed
                // from one side to the other. Where several edges of one
                // source were rounded onto it (a thin triangle between
                // them), they are crossed in turn, each from the triangle
                // the last one led into.
                steps.clear();
                steps.extend(
                    sides
                        .get(&(u.min(w), u.max(w)))
                        .into_iter()
                        .flatten()
                        .map(|(seg, up)| (segs[*seg as usize], *up == (u < w)))
                        .filter(|(seg, _)| seg.source != NONE)
                        .map(|(seg, along)| if along { (seg.source as usize, seg.left, seg.right) } else { (seg.source as usize, seg.right, seg.left) }),
                );
                while let Some(i) = steps.iter().position(|(src, from, _)| s[*src] == *from) {
                    let (src, _, to) = steps.swap_remove(i);
                    s[src] = to;
                }
                if check {
                    // Reached again another way: it must agree, which it
                    // does unless a source's triangles overlap.
                    if state[n * sources..(n + 1) * sources] != s[..] {
                        return Err(invalid("a merge source's drawn triangles overlap"));
                    }
                    continue;
                }
                state[n * sources..(n + 1) * sources].copy_from_slice(&s);
                seen[n] = true;
                todo.push(n);
            }
        }
        Ok(Arrangement { cdt, state })
    }

    /// The lines where two planes overlapping in a triangle cross, cut to
    /// the triangle, where one of the two is the lowest (highest) there. The
    /// end on an edge is found from that edge's points in a fixed order, so
    /// the triangles on both sides of it end their lines at one point. Each
    /// comes with its triangle.
    fn crossings(&self, sources: &[Source], keep: MergeKeep) -> Vec<(Seg, u32)> {
        let n = sources.len();
        let cdt = &self.cdt;
        let mut out: HashMap<(P, P), u32> = HashMap::default();
        for (t, tri) in cdt.tri.iter().enumerate() {
            let planes: Vec<Plane> = self.state[t * n..(t + 1) * n].iter().enumerate().filter(|(_, c)| **c != NONE).map(|(s, c)| sources[s].planes[*c as usize]).collect();
            if planes.len() < 2 || tri.iter().any(|v| *v < 4) {
                continue;
            }
            let at = tri.map(|v| metres(cdt.pts[v as usize]));
            for i in 0..planes.len() {
                for j in i + 1..planes.len() {
                    let d = at.map(|p| {
                        let d = planes[i].at(p) - planes[j].at(p);
                        if d.abs() < 1e-12 { 0.0 } else { d }
                    });
                    let mut ends: Vec<P> = Vec::new();
                    for k in 0..3 {
                        if d[k] == 0.0 {
                            ends.push(cdt.pts[tri[k] as usize]);
                        }
                        let (a, b) = if tri[k] < tri[(k + 1) % 3] { (k, (k + 1) % 3) } else { ((k + 1) % 3, k) };
                        if d[a] * d[b] < 0.0 {
                            let f = d[a] / (d[a] - d[b]);
                            let (pa, pb) = (cdt.pts[tri[a] as usize], cdt.pts[tri[b] as usize]);
                            ends.push((pa.0 + ((pb.0 - pa.0) as f64 * f).round() as i64, pa.1 + ((pb.1 - pa.1) as f64 * f).round() as i64));
                        }
                    }
                    ends.sort_unstable();
                    ends.dedup();
                    if ends.len() != 2 {
                        continue;
                    }
                    // Where on the line plane i (= j) is not above (below)
                    // any other plane here.
                    let (p, q) = (metres(ends[0]), metres(ends[1]));
                    let (mut lo, mut hi) = (0.0f64, 1.0f64);
                    for (k, other) in planes.iter().enumerate() {
                        if k == i || k == j {
                            continue;
                        }
                        let (f0, f1) = (wins(keep, planes[i].at(p), other.at(p)), wins(keep, planes[i].at(q), other.at(q)));
                        if f0 < 0.0 && f1 < 0.0 {
                            hi = -1.0;
                        } else if f0 < 0.0 {
                            lo = lo.max(f0 / (f0 - f1));
                        } else if f1 < 0.0 {
                            hi = hi.min(f0 / (f0 - f1));
                        }
                    }
                    if hi > lo {
                        out.entry((ends[0], ends[1])).or_insert(t as u32);
                    }
                }
            }
        }
        let mut out: Vec<((P, P), u32)> = out.into_iter().collect();
        out.sort_unstable();
        out.into_iter().map(|((p, q), t)| (Seg { p, q, source: NONE, left: NONE, right: NONE }, t)).collect()
    }
}

/// Rounded `n / d` (half away from zero), exactly.
fn div_round(n: i128, d: i128) -> i64 {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    (2 * n + d).div_euclid(2 * d) as i64
}

/// The grid point nearest where two segments cross, if they cross at a
/// point inside both.
fn crossing((p, q): (P, P), (r, s): (P, P)) -> Option<P> {
    let (d1, d2) = (orient(r, s, p), orient(r, s, q));
    if !((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) {
        return None;
    }
    let (d3, d4) = (orient(p, q, r), orient(p, q, s));
    if !((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0)) {
        return None;
    }
    let den = d1 - d2;
    Some((p.0 + div_round((q.0 - p.0) as i128 * d1, den), p.1 + div_round((q.1 - p.1) as i128 * d1, den)))
}

/// How close, in grid points, another surface's point must be to an edge
/// to lie on it: 16 (about 1 micrometre). A point that a surface's file
/// gives on another surface's edge (to the 0.1 micrometre its coordinates
/// are written to) then is on it, and the step between the two surfaces is
/// not left in a sliver beside it.
const ON: i64 = 16;

/// How close, in grid points, a surface's own point must be to one of its
/// edges for rounding to the grid to have put it on the edge or past it:
/// each of the three points moves by at most 0.71.
const FLAT: i64 = 2;

/// Whether the segment passes grid point `h`: touches the square of half
/// size `reach` (in half grid points) around it, and, for a reach wider
/// than the grid cell, not beyond the segment's ends.
fn touches((p, q): (P, P), h: P, reach: i64) -> bool {
    let (p2, q2, h2) = ((2 * p.0, 2 * p.1), (2 * q.0, 2 * q.1), (2 * h.0, 2 * h.1));
    if p2.0.min(q2.0) > h2.0 + reach || p2.0.max(q2.0) < h2.0 - reach || p2.1.min(q2.1) > h2.1 + reach || p2.1.max(q2.1) < h2.1 - reach {
        return false;
    }
    if reach > 1 {
        let along = (h.0 - p.0) as i128 * (q.0 - p.0) as i128 + (h.1 - p.1) as i128 * (q.1 - p.1) as i128;
        let length = (q.0 - p.0) as i128 * (q.0 - p.0) as i128 + (q.1 - p.1) as i128 * (q.1 - p.1) as i128;
        if along < 0 || along > length {
            return false;
        }
    }
    let s = [(-reach, -reach), (reach, -reach), (reach, reach), (-reach, reach)].map(|(dx, dy)| orient(p2, q2, (h2.0 + dx, h2.1 + dy)).signum());
    !(s.iter().all(|v| *v > 0) || s.iter().all(|v| *v < 0))
}

/// The side of the square plan cells the segments are looked up in: about
/// a usual segment's length, but no less than an eighth of the mean, so a few
/// long ones (the slivers along the outside of a surface made from strings)
/// neither fill the cells nor are listed in too many.
fn cell_size(segs: impl Iterator<Item = (P, P)>) -> i64 {
    let mut lengths: Vec<f64> = segs.map(|(p, q)| ((q.0 - p.0) as f64).hypot((q.1 - p.1) as f64)).collect();
    if lengths.is_empty() {
        return 16;
    }
    let mean = lengths.iter().sum::<f64>() / lengths.len() as f64;
    let middle = lengths.len() / 2;
    let median = *lengths.select_nth_unstable_by(middle, f64::total_cmp).1;
    (median.max(mean / 8.0) as i64).max(16)
}

/// Calls `visit` once for each cell of side `size` that the segment passes
/// within `pad` of: the cells along it, not those of the whole rectangle
/// around it, which for a long diagonal one are very many.
fn cells_along((p, q): (P, P), pad: i64, size: i64, mut visit: impl FnMut((i64, i64))) {
    let (p, q) = if p.0 <= q.0 { (p, q) } else { (q, p) };
    let (dx, dy) = ((q.0 - p.0) as i128, (q.1 - p.1) as i128);
    let (low, high) = (p.1.min(q.1), p.1.max(q.1));
    for x in (p.0 - pad).div_euclid(size)..=(q.0 + pad).div_euclid(size) {
        // The segment's heights over this column, padded, rounded outward.
        let (mut lo, mut hi) = (low, high);
        if dx > 0 {
            let left = (x * size - pad).clamp(p.0, q.0);
            let right = ((x + 1) * size + pad).clamp(p.0, q.0);
            let at = |x: i64| p.1 + ((x - p.0) as i128 * dy).div_euclid(dx) as i64;
            let (a, b) = (at(left), at(right));
            lo = lo.max(a.min(b));
            hi = hi.min(a.max(b) + 1);
        }
        for y in (lo - pad).div_euclid(size)..=(hi + pad).div_euclid(size) {
            visit((x, y));
        }
    }
}

/// Snap rounding: each segment as the chain of the grid points (in order
/// along it) whose grid cells it touches, among the end points and the
/// segments' crossing points. The chains meet only at their points.
fn snap_round(segs: &[(P, P)]) -> Vec<Vec<P>> {
    if segs.is_empty() {
        return Vec::new();
    }
    let size = cell_size(segs.iter().copied());
    let cell = |p: P| (p.0.div_euclid(size), p.1.div_euclid(size));
    let mut bins: HashMap<(i64, i64), Vec<u32>> = HashMap::default();
    for (i, s) in segs.iter().enumerate() {
        cells_along(*s, 0, size, |c| bins.entry(c).or_default().push(i as u32));
    }
    let mut hot: HashSet<P> = segs.iter().flat_map(|(p, q)| [*p, *q]).collect();
    let apart = |(a, b): (P, P), (c, d): (P, P)| a.0.max(b.0) < c.0.min(d.0) || c.0.max(d.0) < a.0.min(b.0) || a.1.max(b.1) < c.1.min(d.1) || c.1.max(d.1) < a.1.min(b.1);
    // Two segments that cross are both listed in the cell they cross in.
    #[expect(clippy::iter_over_hash_type, reason = "fills a set")]
    for list in bins.values() {
        for (ii, i) in list.iter().enumerate() {
            let s = segs[*i as usize];
            for j in &list[ii + 1..] {
                let o = segs[*j as usize];
                if !apart(s, o) {
                    hot.extend(crossing(s, o));
                }
            }
        }
    }
    drop(bins);
    let mut hot_bins: HashMap<(i64, i64), Vec<P>> = HashMap::default();
    #[expect(clippy::iter_over_hash_type, reason = "the points of a segment are sorted below")]
    for h in hot {
        hot_bins.entry(cell(h)).or_default().push(h);
    }
    segs.iter()
        .map(|s| {
            let (p, q) = *s;
            if p == q {
                return vec![p];
            }
            let mut on: Vec<(i128, P)> = Vec::new();
            cells_along(*s, 1, size, |c| {
                for h in hot_bins.get(&c).into_iter().flatten() {
                    if touches(*s, *h, 1) {
                        on.push(((h.0 - p.0) as i128 * (q.0 - p.0) as i128 + (h.1 - p.1) as i128 * (q.1 - p.1) as i128, *h));
                    }
                }
            });
            on.sort_unstable();
            let mut chain: Vec<P> = on.into_iter().map(|(_, h)| h).collect();
            chain.dedup();
            chain
        })
        .collect()
}

/// Whether `d` is inside the circle through the counter-clockwise `a, b,
/// c` (in floats: it only chooses between valid diagonals).
fn in_circle(a: P, b: P, c: P, d: P) -> bool {
    let f = |p: P| ((p.0 - d.0) as f64, (p.1 - d.1) as f64);
    let ((ax, ay), (bx, by), (cx, cy)) = (f(a), f(b), f(c));
    (ax * ax + ay * ay) * (bx * cy - cx * by) - (bx * bx + by * by) * (ax * cy - cx * ay) + (cx * cx + cy * cy) * (ax * by - bx * ay) > 0.0
}

/// A constrained Delaunay triangulation of grid points inside four corner
/// points (`pts[0..4]`), with exact orientation tests.
struct Cdt {
    pts: Vec<P>,
    /// Counter-clockwise triangles.
    tri: Vec<[u32; 3]>,
    /// The triangle across the edge from vertex `k` to `k + 1`.
    nbr: Vec<[u32; 3]>,
    /// A triangle at each point.
    vt: Vec<u32>,
    /// The constrained edges (lower point first).
    fixed: HashSet<(u32, u32)>,
}

impl Cdt {
    /// The Delaunay triangulation of `nodes` (point `i` is `4 + i`).
    fn new(nodes: &[P]) -> Cdt {
        let (mut lo, mut hi) = ((0, 0), (0, 0));
        if let Some(first) = nodes.first() {
            (lo, hi) = (*first, *first);
        }
        for p in nodes {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        let m = (hi.0 - lo.0).max(hi.1 - lo.1) + 16;
        let mut pts = vec![(lo.0 - m, lo.1 - m), (hi.0 + m, lo.1 - m), (hi.0 + m, hi.1 + m), (lo.0 - m, hi.1 + m)];
        pts.extend_from_slice(nodes);
        let mut cdt = Cdt { vt: vec![0; pts.len()], pts, tri: vec![[0, 1, 2], [0, 2, 3]], nbr: vec![[NONE, NONE, 1], [0, NONE, NONE]], fixed: HashSet::default() };
        cdt.vt[3] = 1;
        // Inserted along rows of cells, back and forth, so each walk is short.
        let rows = ((nodes.len() as f64).sqrt() / 2.0).ceil().max(1.0) as i64;
        let h = ((hi.1 - lo.1) / rows).max(1);
        let mut order: Vec<usize> = (0..nodes.len()).collect();
        order.sort_by_key(|i| {
            let p = nodes[*i];
            let row = (p.1 - lo.1) / h;
            (row, if row % 2 == 0 { p.0 } else { -p.0 })
        });
        let mut last = 0;
        for i in order {
            last = cdt.insert(4 + i as u32, last);
        }
        cdt
    }

    fn at(&self, t: u32, k: usize) -> P {
        self.pts[self.tri[t as usize][k % 3] as usize]
    }

    /// Where `v` is in triangle `t`.
    fn index(&self, t: u32, v: u32) -> usize {
        self.tri[t as usize].iter().position(|w| *w == v).unwrap()
    }

    fn is_fixed(&self, a: u32, b: u32) -> bool {
        self.fixed.contains(&(a.min(b), a.max(b)))
    }

    /// The triangle holding `p`, walking from `start`, and the edge `p` is
    /// on, if any.
    fn locate(&self, p: P, start: u32) -> (u32, Option<usize>) {
        let mut t = start;
        let mut seed = 0x9E3779B97F4A7C15_u64 ^ (p.0 as u64).wrapping_mul(31) ^ p.1 as u64;
        let classify = |t: u32| (0..3).find(|k| orient(self.at(t, *k), self.at(t, k + 1), p) == 0);
        for _ in 0..self.tri.len() + 64 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let r = (seed >> 33) as usize % 3;
            let next = (0..3).map(|j| (r + j) % 3).find(|k| self.nbr[t as usize][*k] != NONE && orient(self.at(t, *k), self.at(t, k + 1), p) < 0);
            match next {
                Some(k) => t = self.nbr[t as usize][k],
                None => return (t, classify(t)),
            }
        }
        let t = (0..self.tri.len() as u32).find(|t| (0..3).all(|k| orient(self.at(*t, k), self.at(*t, k + 1), p) >= 0)).unwrap_or(start);
        (t, classify(t))
    }

    /// Changes the neighbour `old` of triangle `n` to `new`.
    fn repoint(&mut self, n: u32, old: u32, new: u32) {
        if n != NONE {
            for k in 0..3 {
                if self.nbr[n as usize][k] == old {
                    self.nbr[n as usize][k] = new;
                }
            }
        }
    }

    fn set(&mut self, t: u32, tri: [u32; 3], nbr: [u32; 3]) {
        if t as usize == self.tri.len() {
            self.tri.push(tri);
            self.nbr.push(nbr);
        } else {
            self.tri[t as usize] = tri;
            self.nbr[t as usize] = nbr;
        }
        for v in tri {
            self.vt[v as usize] = t;
        }
    }

    /// Inserts point `v`, keeping the triangulation Delaunay; returns a
    /// triangle at it.
    fn insert(&mut self, v: u32, start: u32) -> u32 {
        let (t, on) = self.locate(self.pts[v as usize], start);
        let n = self.tri.len() as u32;
        let edges = match on {
            None => {
                let [a, b, c] = self.tri[t as usize];
                let [nab, nbc, nca] = self.nbr[t as usize];
                self.set(t, [a, b, v], [nab, n, n + 1]);
                self.set(n, [b, c, v], [nbc, n + 1, t]);
                self.set(n + 1, [c, a, v], [nca, t, n]);
                self.repoint(nbc, t, n);
                self.repoint(nca, t, n + 1);
                vec![(t, 0), (n, 0), (n + 1, 0)]
            }
            Some(k) => {
                let [a, b, c] = [0, 1, 2].map(|i| self.tri[t as usize][(k + i) % 3]);
                let u = self.nbr[t as usize][k];
                let j = self.index(u, b);
                let d = self.tri[u as usize][(j + 2) % 3];
                let (nbc, nca) = (self.nbr[t as usize][(k + 1) % 3], self.nbr[t as usize][(k + 2) % 3]);
                let (nad, ndb) = (self.nbr[u as usize][(j + 1) % 3], self.nbr[u as usize][(j + 2) % 3]);
                let (t2, t4) = (n, n + 1);
                self.set(t, [a, v, c], [t4, t2, nca]);
                self.set(t2, [v, b, c], [u, nbc, t]);
                self.set(u, [b, v, d], [t2, t4, ndb]);
                self.set(t4, [v, a, d], [t, nad, u]);
                self.repoint(nbc, t, t2);
                self.repoint(nad, u, t4);
                if self.fixed.remove(&(a.min(b), a.max(b))) {
                    self.fixed.insert((a.min(v), a.max(v)));
                    self.fixed.insert((v.min(b), v.max(b)));
                }
                vec![(t, 2), (t2, 1), (u, 2), (t4, 1)]
            }
        };
        let mut stack = edges;
        while let Some((t, k)) = stack.pop() {
            if self.should_flip(t, k) {
                let u = self.flip(t, k);
                stack.push((t, 1));
                stack.push((u, 0));
            }
        }
        self.vt[v as usize]
    }

    /// The edge `k` of `t` with its far triangle `u`: `(a, b, c, u, d)`,
    /// `t` = a b c and `u` = b a d.
    fn quad(&self, t: u32, k: usize) -> Option<(u32, u32, u32, u32, u32)> {
        let u = self.nbr[t as usize][k];
        if u == NONE {
            return None;
        }
        let [a, b, c] = [0, 1, 2].map(|i| self.tri[t as usize][(k + i) % 3]);
        let d = self.tri[u as usize][(self.index(u, b) + 2) % 3];
        Some((a, b, c, u, d))
    }

    /// Whether flipping edge `k` of `t` gives two counter-clockwise
    /// triangles.
    fn convex(&self, t: u32, k: usize) -> bool {
        let Some((a, b, c, _, d)) = self.quad(t, k) else { return false };
        let p = |v: u32| self.pts[v as usize];
        orient(p(c), p(a), p(d)) > 0 && orient(p(d), p(b), p(c)) > 0
    }

    fn should_flip(&self, t: u32, k: usize) -> bool {
        let Some((a, b, c, _, d)) = self.quad(t, k) else { return false };
        let p = |v: u32| self.pts[v as usize];
        !self.is_fixed(a, b) && in_circle(p(a), p(b), p(c), p(d)) && self.convex(t, k)
    }

    /// Flips edge `k` of `t` (a b c, with u = b a d) to `t` = c a d and
    /// `u` = d b c; returns `u`.
    fn flip(&mut self, t: u32, k: usize) -> u32 {
        let (a, b, c, u, d) = self.quad(t, k).unwrap();
        let (nbc, nca) = (self.nbr[t as usize][(k + 1) % 3], self.nbr[t as usize][(k + 2) % 3]);
        let j = self.index(u, b);
        let (nad, ndb) = (self.nbr[u as usize][(j + 1) % 3], self.nbr[u as usize][(j + 2) % 3]);
        self.set(u, [d, b, c], [ndb, nbc, t]);
        self.set(t, [c, a, d], [nca, nad, u]);
        self.repoint(nad, u, t);
        self.repoint(nbc, t, u);
        u
    }

    /// The triangles around `v`, with where `v` is in each.
    fn star(&self, v: u32) -> Vec<(u32, usize)> {
        let t0 = self.vt[v as usize];
        let i0 = self.index(t0, v);
        let mut out = vec![(t0, i0)];
        let (mut t, mut i) = (t0, i0);
        loop {
            let n = self.nbr[t as usize][(i + 2) % 3];
            if n == NONE {
                break;
            }
            if n == t0 {
                return out;
            }
            (t, i) = (n, self.index(n, v));
            out.push((t, i));
        }
        (t, i) = (t0, i0);
        loop {
            let n = self.nbr[t as usize][i];
            if n == NONE {
                return out;
            }
            (t, i) = (n, self.index(n, v));
            out.push((t, i));
        }
    }

    /// The triangle and edge index of the edge from `a` to `b`.
    fn edge(&self, a: u32, b: u32) -> Option<(u32, usize)> {
        self.star(a).into_iter().find(|(t, i)| self.tri[*t as usize][(i + 1) % 3] == b)
    }

    /// Makes `a`-`b` a chain of constrained edges; returns them in order
    /// from `a`. Refused if it crosses another constrained edge.
    fn constrain(&mut self, mut a: u32, b: u32) -> Result<Vec<(u32, u32)>, Error> {
        let mut pieces = Vec::new();
        while a != b {
            let w = self.constrain_to(a, b)?;
            self.fixed.insert((a.min(w), a.max(w)));
            pieces.push((a, w));
            a = w;
        }
        Ok(pieces)
    }

    /// Makes an edge from `a` towards `b`, ending at `b` or at the first
    /// point exactly on the way; returns that end.
    fn constrain_to(&mut self, a: u32, b: u32) -> Result<u32, Error> {
        let p = |v: u32| self.pts[v as usize];
        let (pa, pb) = (p(a), p(b));
        let ahead = |v: P| orient(pa, pb, v) == 0 && (v.0 - pa.0) as i128 * (pb.0 - pa.0) as i128 + (v.1 - pa.1) as i128 * (pb.1 - pa.1) as i128 > 0;
        let mut start = None;
        for (t, i) in self.star(a) {
            let (v1, v2) = (self.tri[t as usize][(i + 1) % 3], self.tri[t as usize][(i + 2) % 3]);
            for v in [v1, v2] {
                if v == b || ahead(p(v)) {
                    return Ok(v);
                }
            }
            if orient(pa, p(v1), pb) > 0 && orient(pa, p(v2), pb) < 0 {
                start = Some((t, (i + 1) % 3));
                break;
            }
        }
        let (mut t, mut k) = start.ok_or_else(|| invalid("the merge could not follow a surface edge"))?;
        // The edges crossed, each from its point right of a -> b to its
        // point left of it.
        let mut crossed: VecDeque<(u32, u32)> = VecDeque::new();
        let end = loop {
            let (x, y) = (self.tri[t as usize][k], self.tri[t as usize][(k + 1) % 3]);
            if self.is_fixed(x, y) {
                return Err(invalid("the merge's cut lines cross"));
            }
            crossed.push_back((x, y));
            let u = self.nbr[t as usize][k];
            if u == NONE {
                return Err(invalid("the merge could not follow a surface edge"));
            }
            let j = self.index(u, y);
            let w = self.tri[u as usize][(j + 2) % 3];
            let o = orient(pa, pb, p(w));
            if w == b || o == 0 {
                break w;
            }
            (t, k) = if o < 0 { (u, (j + 2) % 3) } else { (u, (j + 1) % 3) };
        };
        let (pe, limit) = (p(end), 64 * crossed.len() * crossed.len() + 64);
        let mut steps = 0;
        while let Some((x, y)) = crossed.pop_front() {
            steps += 1;
            if steps > limit {
                return Err(invalid("the merge could not follow a surface edge"));
            }
            let Some((t, k)) = self.edge(x, y) else { continue };
            if !self.convex(t, k) {
                crossed.push_back((x, y));
                continue;
            }
            let (_, _, c, _, d) = self.quad(t, k).unwrap();
            let (pc, pd) = (self.pts[c as usize], self.pts[d as usize]);
            self.flip(t, k);
            let (oc, od) = (orient(pa, pe, pc), orient(pa, pe, pd));
            if (oc > 0 && od < 0) || (oc < 0 && od > 0) {
                crossed.push_back((c, d));
            }
        }
        Ok(end)
    }

    /// Makes every unconstrained edge Delaunay.
    fn legalize_all(&mut self) {
        let mut stack: Vec<(u32, usize)> = (0..self.tri.len() as u32).flat_map(|t| [(t, 0), (t, 1), (t, 2)]).collect();
        let mut flips = 0;
        let limit = 32 * self.tri.len() + 64;
        while let Some((t, k)) = stack.pop() {
            if flips < limit && self.should_flip(t, k) {
                flips += 1;
                let u = self.flip(t, k);
                stack.extend([(t, 0), (t, 1), (u, 0), (u, 1)]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The drawing side of these tests, kept as small as the tests need:
    // a surface is its drawn triangles, its handle its index.
    type Handle = usize;
    #[derive(Default)]
    struct CadDocument(Vec<Vec<[Vector3; 3]>>);
    impl CadDocument {
        fn new() -> Self {
            Self::default()
        }
        fn allocate_handle(&mut self) -> Handle {
            usize::MAX
        }
    }
    fn add_tin_surface_from_triangles(doc: &mut CadDocument, _: &str, v: &[Vector3], t: &[[usize; 3]], hidden: &[bool], _: Option<&str>) -> Result<Handle, Error> {
        doc.0.push(t.iter().zip(hidden).filter(|(_, h)| !**h).map(|(t, _)| t.map(|i| v[i])).collect());
        Ok(doc.0.len() - 1)
    }
    fn add_tin_surface_merged(doc: &mut CadDocument, name: &str, surfaces: &[Handle], keep: MergeKeep, layer: Option<&str>) -> Result<Handle, Error> {
        let mut seen = HashSet::default();
        if !surfaces.iter().all(|h| seen.insert(*h)) {
            return Err(invalid("a merge source is given twice"));
        }
        let sources = surfaces
            .iter()
            .map(|h| doc.0.get(*h).cloned().ok_or_else(|| invalid("a merge source is not a surface")).and_then(surface_triangles))
            .collect::<Result<Vec<_>, _>>()?;
        let m = merge_surfaces(&sources, keep, 1.0)?;
        let hidden: Vec<bool> = m.drawn.iter().map(|d| !d).collect();
        add_tin_surface_from_triangles(doc, name, &m.vertices, &m.triangles, &hidden, layer)
    }

    /// A surface from points and counter-clockwise triangles, all drawn.
    fn surface(doc: &mut CadDocument, name: &str, v: &[Vector3], t: &[[usize; 3]]) -> Handle {
        add_tin_surface_from_triangles(doc, name, v, t, &vec![false; t.len()], None).unwrap()
    }

    /// A square from `(x0, y0)` to `(x1, y1)` (two triangles), at `z(x, y)`.
    fn square(doc: &mut CadDocument, name: &str, (x0, y0): (f64, f64), (x1, y1): (f64, f64), z: impl Fn(f64, f64) -> f64) -> Handle {
        let v = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| Vector3::new(x, y, z(x, y)));
        surface(doc, name, &v, &[[0, 1, 2], [0, 2, 3]])
    }

    /// The drawn triangles of a surface in the drawing.
    fn drawn(doc: &CadDocument, h: Handle) -> Vec<[Vector3; 3]> {
        doc.0[h].clone()
    }

    /// Elevation of drawn triangles at a plan point; `None` off them.
    fn elevation(tris: &[[Vector3; 3]], x: f64, y: f64) -> Option<f64> {
        tris.iter().find_map(|[a, b, c]| {
            let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
            let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
            let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
            let l3 = 1.0 - l1 - l2;
            (l1 >= -1e-9 && l2 >= -1e-9 && l3 >= -1e-9).then(|| l1 * a.z + l2 * b.z + l3 * c.z)
        })
    }

    fn plan_area(tris: &[[Vector3; 3]]) -> f64 {
        tris.iter().map(|[a, b, c]| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)) / 2.0).sum()
    }

    /// Every drawn triangle is counter-clockwise, and the merged surface
    /// matches `expected` (None = no surface) on a fine grid of points
    /// over `(x0, y0)`-`(x1, y1)`, edges and corners included.
    fn assert_matches(tris: &[[Vector3; 3]], (x0, y0): (f64, f64), (x1, y1): (f64, f64), expected: impl Fn(f64, f64) -> Option<f64>) {
        for [a, b, c] in tris {
            assert!((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) > 0.0, "a clockwise or flat triangle");
        }
        let n = 40;
        for i in 0..=n {
            for j in 0..=n {
                let (x, y) = (x0 + (x1 - x0) * i as f64 / n as f64, y0 + (y1 - y0) * j as f64 / n as f64);
                match (elevation(tris, x, y), expected(x, y)) {
                    (Some(z), Some(e)) => assert!((z - e).abs() < 1e-7, "at ({x}, {y}): {z}, expected {e}"),
                    (None, None) => {}
                    (got, e) => panic!("at ({x}, {y}): {got:?}, expected {e:?}"),
                }
            }
        }
    }

    /// Two planes that cross along x = 5: the lower of them is a ridge
    /// (min(x, 10 - x)), the higher a valley, each exact, with the crease
    /// on the crossing line. At map coordinates, so the cutting keeps its
    /// precision far from the origin.
    #[test]
    fn crossing_planes_make_a_ridge_and_a_valley() {
        let (e, n) = (502_000.0, 6_950_000.0);
        let mut doc = CadDocument::new();
        let a = square(&mut doc, "A", (e, n), (e + 10.0, n + 10.0), |x, _| x - e);
        let b = square(&mut doc, "B", (e, n), (e + 10.0, n + 10.0), |x, _| 10.0 - (x - e));
        let low = add_tin_surface_merged(&mut doc, "LOW", &[a, b], MergeKeep::Minimum, None).unwrap();
        let high = add_tin_surface_merged(&mut doc, "HIGH", &[a, b], MergeKeep::Maximum, None).unwrap();
        let (low, high) = (drawn(&doc, low), drawn(&doc, high));
        assert_matches(&low, (e, n), (e + 10.0, n + 10.0), |x, _| Some((x - e).min(10.0 - (x - e))));
        assert_matches(&high, (e, n), (e + 10.0, n + 10.0), |x, _| Some((x - e).max(10.0 - (x - e))));
        assert!((plan_area(&low) - 100.0).abs() < 1e-6);
        assert!((plan_area(&high) - 100.0).abs() < 1e-6);
    }

    /// Surfaces that only partly overlap: each is kept where it is alone,
    /// the higher where both are, and the merged surface covers both. The
    /// two meet without a step along each one's edge inside the other.
    #[test]
    fn partly_overlapping_surfaces_keep_each_alone() {
        let mut doc = CadDocument::new();
        let a = square(&mut doc, "A", (0.0, 0.0), (10.0, 10.0), |x, _| x);
        let b = square(&mut doc, "B", (5.0, 0.0), (15.0, 10.0), |x, _| 2.0 * x - 5.0);
        let h = add_tin_surface_merged(&mut doc, "M", &[a, b], MergeKeep::Maximum, None).unwrap();
        let tris = drawn(&doc, h);
        assert_matches(&tris, (0.0, 0.0), (15.0, 10.0), |x, _| Some(if x < 5.0 { x } else { 2.0 * x - 5.0 }));
        assert!((plan_area(&tris) - 150.0).abs() < 1e-6);
    }

    /// Where a lower surface ends inside a higher one a TIN cannot hold
    /// the step, so it is a wall 1 mm wide: the lower wins on its edge, so
    /// the overlap is exact, and 1 mm outside it the higher is exact again.
    #[test]
    fn the_lower_surface_ends_in_a_wall_at_its_edge() {
        let mut doc = CadDocument::new();
        let a = square(&mut doc, "A", (0.0, 0.0), (10.0, 10.0), |_, _| 2.0);
        let b = square(&mut doc, "B", (4.0, 4.0), (6.0, 6.0), |_, _| 0.0);
        let h = add_tin_surface_merged(&mut doc, "M", &[a, b], MergeKeep::Minimum, None).unwrap();
        let tris = drawn(&doc, h);
        // Away from the inner square by 2 mm or more (corners included), 2.
        let away = |x: f64, y: f64| (x - x.clamp(4.0, 6.0)).hypot(y - y.clamp(4.0, 6.0));
        assert_matches(&tris, (4.0, 4.0), (6.0, 6.0), |_, _| Some(0.0));
        for (x0, x1) in [(3.9, 4.1), (5.9, 6.1)] {
            for (lo, hi) in [((x0, 3.9), (x1, 6.1)), ((3.9, x0), (6.1, x1))] {
                let n = 200;
                for i in 0..=n {
                    for j in 0..=n {
                        let (x, y) = (lo.0 + (hi.0 - lo.0) * i as f64 / n as f64, lo.1 + (hi.1 - lo.1) * j as f64 / n as f64);
                        let z = elevation(&tris, x, y).unwrap();
                        if away(x, y) == 0.0 {
                            assert!(z.abs() < 1e-9, "at ({x}, {y}): {z}");
                        } else if away(x, y) >= 0.002 {
                            assert!((z - 2.0).abs() < 1e-9, "at ({x}, {y}): {z}");
                        }
                    }
                }
            }
        }
        assert_matches(&tris, (0.0, 0.0), (10.0, 10.0), |x, y| Some(if away(x, y) == 0.0 { 0.0 } else if away(x, y) >= 0.002 { 2.0 } else { elevation(&tris, x, y).unwrap() }));
        assert!(tris.iter().flatten().all(|p| (0.0..=2.0).contains(&p.z)));
        assert!((plan_area(&tris) - 100.0).abs() < 1e-6);
    }

    /// Two design surfaces side by side, sharing the edge x = 10 at map
    /// coordinates: the right one has extra points on it, so the shared
    /// edge is split differently on each side. The merge is the two joined,
    /// with nothing missing or doubled along the edge, lowest and highest.
    #[test]
    fn adjacent_surfaces_join_along_their_shared_edge() {
        let (e, n) = (502_000.125, 6_950_000.4375);
        let z = |x: f64, y: f64| 10.0 + 0.1 * (x - e) - 0.05 * (y - n);
        let mut doc = CadDocument::new();
        let a = square(&mut doc, "A", (e, n), (e + 10.0, n + 10.0), z);
        let v: Vec<Vector3> = [(10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 3.3), (10.0, 7.1)].iter().map(|(x, y)| Vector3::new(e + x, n + y, z(e + x, n + y))).collect();
        let b = surface(&mut doc, "B", &v, &[[0, 1, 4], [4, 1, 2], [4, 2, 5], [5, 2, 3]]);
        for keep in [MergeKeep::Minimum, MergeKeep::Maximum] {
            let h = add_tin_surface_merged(&mut doc, "M", &[a, b], keep, None).unwrap();
            let tris = drawn(&doc, h);
            assert_matches(&tris, (e, n), (e + 20.0, n + 10.0), |x, y| Some(z(x, y)));
            assert!((plan_area(&tris) - 200.0).abs() < 1e-6);
        }
    }

    /// The same, with the right surface reaching a micrometre over the
    /// left one: the sliver where both are is kept once.
    #[test]
    fn slightly_overlapping_surfaces_join() {
        let z = |x: f64, y: f64| 10.0 + 0.1 * x - 0.05 * y;
        let mut doc = CadDocument::new();
        let a = square(&mut doc, "A", (0.0, 0.0), (10.0, 10.0), z);
        let b = square(&mut doc, "B", (10.0 - 1e-6, 0.0), (20.0, 10.0), z);
        for keep in [MergeKeep::Minimum, MergeKeep::Maximum] {
            let h = add_tin_surface_merged(&mut doc, "M", &[a, b], keep, None).unwrap();
            let tris = drawn(&doc, h);
            assert_matches(&tris, (0.0, 0.0), (20.0, 10.0), |x, y| Some(z(x, y)));
            assert!((plan_area(&tris) - 200.0).abs() < 1e-6);
        }
    }

    /// A point of one surface that its file gives on the other's edge, but
    /// 0.05 micrometres outside it (as coordinates written to 0.1
    /// micrometre are): it is on the edge, so the highest wins there, and
    /// the step is not left in a sliver beside the point.
    #[test]
    fn a_point_on_another_surfaces_edge_is_on_it() {
        let (e, n) = (501_000.0, 6_983_000.0);
        let mut doc = CadDocument::new();
        let high = square(&mut doc, "H", (e, n), (e + 10.0, n + 10.0), |_, _| 5.0);
        let v = [(10.0 + 5e-8, 5.0), (5.0, 0.0), (15.0, 0.0), (15.0, 10.0), (5.0, 10.0)].map(|(x, y)| Vector3::new(e + x, n + y, 1.0));
        let low = surface(&mut doc, "L", &v, &[[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 1]]);
        let h = add_tin_surface_merged(&mut doc, "M", &[high, low], MergeKeep::Maximum, None).unwrap();
        let tris = drawn(&doc, h);
        for (x, y) in [(10.0 + 5e-8, 5.0), (10.0, 5.0), (10.0, 4.0), (9.9, 5.0)] {
            let z = elevation(&tris, e + x, n + y).unwrap();
            assert!((z - 5.0).abs() < 1e-6, "at ({x}, {y}): {z}");
        }
    }

    /// A 10 x 10 square at elevation 5 with a hole from 4 to 6: eight
    /// triangles around the hole.
    fn holed(doc: &mut CadDocument) -> Handle {
        let mut v: Vec<Vector3> = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)].iter().map(|(x, y)| Vector3::new(*x, *y, 5.0)).collect();
        v.extend([(4.0, 4.0), (6.0, 4.0), (6.0, 6.0), (4.0, 6.0)].iter().map(|(x, y)| Vector3::new(*x, *y, 5.0)));
        let t = [[0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
        surface(doc, "HOLED", &v, &t)
    }

    /// A hole in one surface is filled by the other where the other
    /// covers it, and stays a hole where it does not.
    #[test]
    fn a_hole_is_filled_only_where_the_other_surface_is() {
        let mut doc = CadDocument::new();
        let a = holed(&mut doc);
        // At the holed surface's elevation, so there is no step at the
        // hole's edge (see the_lower_surface_wins_along_its_edge).
        let b = square(&mut doc, "B", (2.0, 2.0), (8.0, 5.0), |_, _| 5.0);
        let h = add_tin_surface_merged(&mut doc, "M", &[a, b], MergeKeep::Maximum, None).unwrap();
        let tris = drawn(&doc, h);
        let in_hole = |x: f64, y: f64| x > 4.0 && x < 6.0 && y > 4.0 && y < 6.0;
        let in_b = |x: f64, y: f64| (2.0..=8.0).contains(&x) && (2.0..=5.0).contains(&y);
        assert_matches(&tris, (0.0, 0.0), (10.0, 10.0), |x, y| match (in_hole(x, y), in_b(x, y)) {
            (true, false) => None,
            _ => Some(5.0),
        });
        // The hole's lower fifth (y 4 to 5) is filled.
        assert!((plan_area(&tris) - 98.0).abs() < 1e-6);
    }

    /// The lowest of three surfaces in one step.
    #[test]
    fn the_lowest_of_three_surfaces() {
        let mut doc = CadDocument::new();
        let a = square(&mut doc, "A", (0.0, 0.0), (10.0, 10.0), |x, _| x);
        let b = square(&mut doc, "B", (0.0, 0.0), (10.0, 10.0), |x, _| 10.0 - x);
        let c = square(&mut doc, "C", (0.0, 0.0), (10.0, 10.0), |_, y| 1.0 + y / 4.0);
        let h = add_tin_surface_merged(&mut doc, "M", &[a, b, c], MergeKeep::Minimum, None).unwrap();
        assert_matches(&drawn(&doc, h), (0.0, 0.0), (10.0, 10.0), |x, y| Some(x.min(10.0 - x).min(1.0 + y / 4.0)));
    }

    /// A pyramid (apex 10 at the middle of a 10 x 10 square) against a
    /// plane at 4: the lower is the pyramid cut flat at 4, the higher the
    /// plane with the pyramid's top standing out of it.
    #[test]
    fn a_pyramid_against_a_plane() {
        let mut doc = CadDocument::new();
        let v = [Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0), Vector3::new(10.0, 10.0, 0.0), Vector3::new(0.0, 10.0, 0.0), Vector3::new(5.0, 5.0, 10.0)];
        let pyramid = surface(&mut doc, "P", &v, &[[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]);
        let plane = square(&mut doc, "F", (0.0, 0.0), (10.0, 10.0), |_, _| 4.0);
        let p = |x: f64, y: f64| 10.0 * (1.0 - (x - 5.0).abs().max((y - 5.0).abs()) / 5.0);
        for (keep, f) in [(MergeKeep::Minimum, f64::min as fn(f64, f64) -> f64), (MergeKeep::Maximum, f64::max)] {
            let h = add_tin_surface_merged(&mut doc, "M", &[pyramid, plane], keep, None).unwrap();
            assert_matches(&drawn(&doc, h), (0.0, 0.0), (10.0, 10.0), |x, y| Some(f(p(x, y), 4.0)));
        }
    }

    /// Keep new: the later surface wins wherever it is, whatever the
    /// elevations, so the order matters. A higher square given last
    /// replaces the plane inside it (with the 1 mm wall outside its edge);
    /// given first, the plane covers it and wins everywhere.
    #[test]
    fn the_later_surface_wins_where_it_is() {
        let mut doc = CadDocument::new();
        let a = square(&mut doc, "A", (0.0, 0.0), (10.0, 10.0), |_, _| 2.0);
        let b = square(&mut doc, "B", (4.0, 4.0), (6.0, 6.0), |_, _| 3.0);
        let new = add_tin_surface_merged(&mut doc, "NEW", &[a, b], MergeKeep::Last, None).unwrap();
        let old = add_tin_surface_merged(&mut doc, "OLD", &[b, a], MergeKeep::Last, None).unwrap();
        let (new, old) = (drawn(&doc, new), drawn(&doc, old));
        let away = |x: f64, y: f64| (x - x.clamp(4.0, 6.0)).hypot(y - y.clamp(4.0, 6.0));
        assert_matches(&new, (0.0, 0.0), (10.0, 10.0), |x, y| Some(if away(x, y) == 0.0 { 3.0 } else if away(x, y) >= 0.002 { 2.0 } else { elevation(&new, x, y).unwrap() }));
        assert!(new.iter().flatten().all(|p| (2.0..=3.0).contains(&p.z)));
        assert_matches(&old, (0.0, 0.0), (10.0, 10.0), |_, _| Some(2.0));
        assert!((plan_area(&new) - 100.0).abs() < 1e-6 && (plan_area(&old) - 100.0).abs() < 1e-6);
    }

    /// A triangle thinner than the welding reach (4 grid points high) with
    /// another surface's point 10 grid points from its long edge, beyond its
    /// corner: moving the edge onto the point would turn the triangle over,
    /// so the edge is not split there; nor is the short edge whose end the
    /// point is next to. Both surfaces then merge.
    #[test]
    fn welding_never_turns_a_thin_triangle_over() {
        let at = |x: i64, y: i64| Vector3::new(x as f64 * GRID, y as f64 * GRID, 0.0);
        let thin = Source::new(&[[at(0, 0), at(1000, 0), at(500, 4)]], (0.0, 0.0));
        let other = Source::new(&[[at(500, 10), at(400, 3000), at(-200, 3000)]], (0.0, 0.0));
        let sources = [thin, other];
        let welded = weld(source_segments(&sources), &sources);
        assert!(welded.iter().filter(|s| s.source == 0).all(|s| s.p != (500, 10) && s.q != (500, 10)));
        assert_eq!(welded.iter().filter(|s| s.source == 0).count(), 3);
        merge(&sources, MergeKeep::Minimum).unwrap();
        merge(&sources, MergeKeep::Last).unwrap();
    }

    /// Points off a 600 m line by a grid step or two: the triangles along
    /// it are turned away, the area stays covered once and the halves take
    /// the hidden flag of the triangle across.
    #[test]
    fn thin_triangles_are_turned_away() {
        let l = 10_000_000_001;
        let nodes = [(0, 0), (l, 2), (5_000_000_000, 1), (7_000_000_000, 2), (l / 2, 4_000_000_000), (l / 2, -4_000_000_000)];
        let mut cdt = Cdt::new(&nodes);
        cdt.constrain(4, 5).unwrap();
        let real = |cdt: &Cdt| (0..cdt.tri.len()).filter(|t| cdt.tri[*t].iter().all(|v| *v >= 4)).collect::<Vec<_>>();
        let area = |cdt: &Cdt, t: usize| orient(cdt.at(t as u32, 0), cdt.at(t as u32, 1), cdt.at(t as u32, 2));
        let before: i128 = real(&cdt).iter().map(|t| area(&cdt, *t)).sum();
        assert!(real(&cdt).iter().any(|t| thin(&cdt, *t).is_some()));
        let mut hidden: Vec<bool> = (0..cdt.tri.len()).map(|t| cdt.tri[t].contains(&9)).collect();
        turn_thin(&mut cdt, &mut hidden);
        let after = real(&cdt);
        assert!(after.iter().all(|t| thin(&cdt, *t).is_none() && area(&cdt, *t) > 0));
        assert_eq!(after.iter().map(|t| area(&cdt, *t)).sum::<i128>(), before);
        assert!(after.iter().all(|t| hidden[*t] == cdt.tri[*t].contains(&9)));
    }

    /// The cells along a segment hold every grid point within the padding
    /// of it, each cell once, and far fewer than its rectangle's.
    #[test]
    fn cells_follow_the_segment() {
        let (size, pad) = (7, 3);
        for (p, q) in [((0, 0), (100, 63)), ((-50, 40), (33, -90)), ((5, 5), (5, 80)), ((90, -4), (-20, -4)), ((3, 3), (3, 3)), ((0, 0), (2, 100))] {
            let mut cells = Vec::new();
            cells_along((p, q), pad, size, |c| cells.push(c));
            let set: HashSet<(i64, i64)> = cells.iter().copied().collect();
            assert_eq!(set.len(), cells.len(), "each cell once");
            for x in -70i64..=120 {
                for y in -100i64..=110 {
                    if touches((p, q), (x, y), 2 * pad) {
                        assert!(set.contains(&(x.div_euclid(size), y.div_euclid(size))), "{p:?} {q:?} passes ({x}, {y})");
                    }
                }
            }
        }
        let mut count = 0;
        cells_along(((0, 0), (1_000_000, 1_000_000)), 1, 1_000, |_| count += 1);
        assert!(count < 5_000, "{count} cells");
    }

    /// Fewer than two surfaces, a surface given twice, or a handle that is
    /// not a surface: refused.
    #[test]
    fn bad_sources_are_refused() {
        let mut doc = CadDocument::new();
        let a = square(&mut doc, "A", (0.0, 0.0), (10.0, 10.0), |_, _| 1.0);
        let b = square(&mut doc, "B", (0.0, 0.0), (10.0, 10.0), |_, _| 2.0);
        let nothing = doc.allocate_handle();
        add_tin_surface_merged(&mut doc, "M", &[a], MergeKeep::Minimum, None).unwrap_err();
        add_tin_surface_merged(&mut doc, "M", &[a, a], MergeKeep::Minimum, None).unwrap_err();
        add_tin_surface_merged(&mut doc, "M", &[a, nothing], MergeKeep::Minimum, None).unwrap_err();
        add_tin_surface_merged(&mut doc, "M", &[a, b], MergeKeep::Minimum, None).unwrap();
    }
}
