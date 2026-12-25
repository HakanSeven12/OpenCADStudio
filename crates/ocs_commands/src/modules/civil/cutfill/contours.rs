//! The contour lines of a difference surface: the lines of equal difference
//! at a list of values.

use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

use ocs_tin::{Tin, Vector3};

use crate::modules::civil::cutfill::surface::Difference;

/// A contour line: the points of one line of equal difference.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    /// The difference the line is at.
    pub value: f64,
    /// The points of the line, in order; a closed line ends where it began.
    pub points: Vec<Vector3>,
}

/// A flat piece of the surface at a value: an area, not a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Flat {
    /// The difference the area is at.
    pub value: f64,
    /// The flat areas at this value: one for each piece of ground that sits
    /// at the value.
    pub areas: Vec<FlatArea>,
}

/// The outline of one flat area: the ring round the outside of it and the
/// rings round the holes in it.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatArea {
    /// The ring round the outside of the area, anticlockwise.
    pub outer: Vec<Vector3>,
    /// The rings round the holes in the area, clockwise.
    pub holes: Vec<Vec<Vector3>>,
}

/// The contours of a difference surface at a list of values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contours {
    /// The lines of equal difference.
    pub lines: Vec<Contour>,
    /// The flat pieces, which are areas and not lines.
    pub flats: Vec<Flat>,
}

/// A place a contour line ends: a vertex of the surface exactly on the level,
/// or the point where the level crosses an edge of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Key {
    Vertex(usize),
    Edge(usize, usize),
}

/// The contour lines of the difference surface at the given values.
///
/// The lines follow the triangles of the surface exactly, with no smoothing.
/// Where a whole triangle sits at the value there is an area and not a line:
/// those areas come back in `flats`, and the edges between two of them are
/// never drawn.
///
/// A milling shift is taken off the difference before the contours are worked
/// out, so the lines are where the shifted zero is.
pub fn contours(difference: &Difference, values: &[f64]) -> Contours {
    let mut out = Contours::default();
    for &value in values {
        if !value.is_finite() {
            continue;
        }
        let (lines, flats) = at_value(&difference.tin, value);
        out.lines.extend(lines);
        out.flats.extend(flats);
    }
    out
}

/// The lines and the flat pieces of the surface at one value.
fn at_value(tin: &Tin, value: f64) -> (Vec<Contour>, Vec<Flat>) {
    let mut segments: Vec<(Key, Key)> = Vec::new();
    let mut seen: HashSet<(Key, Key)> = HashSet::new();

    for (triangle, drawn) in tin.triangles.iter().zip(&tin.drawn) {
        if !*drawn {
            continue;
        }
        let corners = triangle.map(|i| tin.vertices[i]);
        let z = [corners[0].z, corners[1].z, corners[2].z];
        let on: Vec<bool> = z.iter().map(|z| on_level(*z, value)).collect();
        let on_count = on.iter().filter(|b| **b).count();
        if on_count == 3 {
            // The whole triangle is at the value: an area, not a line.
            continue;
        }
        let segment = match on_count {
            0 => crossed(triangle, &z, value),
            1 => {
                let at = on.iter().position(|b| *b).unwrap_or(0);
                let others: Vec<usize> = (0..3).filter(|k| *k != at).collect();
                let (u, w) = (others[0], others[1]);
                if (z[u] > value) == (z[w] > value) {
                    // The level only touches this corner.
                    None
                } else {
                    Some((Key::Vertex(triangle[at]), edge_key(triangle[u], triangle[w])))
                }
            }
            2 => {
                let at: Vec<usize> = (0..3).filter(|k| on[*k]).collect();
                Some((Key::Vertex(triangle[at[0]]), Key::Vertex(triangle[at[1]])))
            }
            _ => None,
        };
        if let Some(segment) = segment {
            let key = if segment.0 <= segment.1 { segment } else { (segment.1, segment.0) };
            // Two triangles that share an edge at the level give the same line.
            if seen.insert(key) {
                segments.push(segment);
            }
        }
    }

    let lines = chain(tin, value, &segments);
    let areas = flat_areas(tin, value);
    let flats = if areas.is_empty() { Vec::new() } else { vec![Flat { value, areas }] };
    (lines, flats)
}

/// The flat areas of the surface at one value: the pieces of ground that sit
/// exactly at the value.
///
/// The triangles that share an edge make one area, and the outline of an
/// area is the ring round the outside of it with the rings of its holes.
fn flat_areas(tin: &Tin, value: f64) -> Vec<FlatArea> {
    let flats: Vec<[usize; 3]> = tin
        .triangles
        .iter()
        .zip(&tin.drawn)
        .filter(|(_, drawn)| **drawn)
        .map(|(t, _)| *t)
        .filter(|t| t.iter().all(|i| on_level(tin.vertices[*i].z, value)))
        .collect();
    if flats.is_empty() {
        return Vec::new();
    }
    // The areas the triangles make: two triangles that share an edge are in
    // the same area.
    let mut parent: Vec<usize> = (0..flats.len()).collect();
    let mut by_edge: HashMap<(usize, usize), usize> = HashMap::new();
    for (k, t) in flats.iter().enumerate() {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            let key = (a.min(b), a.max(b));
            match by_edge.get(&key) {
                Some(&other) => join(&mut parent, k, other),
                None => {
                    by_edge.insert(key, k);
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for k in 0..flats.len() {
        let root = find(&mut parent, k);
        groups.entry(root).or_default().push(k);
    }
    // The areas come out in the order of the ground they are on, so
    // that the same ground always gives the same answer.
    let mut out: Vec<(usize, FlatArea)> = groups
        .values()
        .map(|group| {
            let lowest = group
                .iter()
                .flat_map(|k| flats[*k].iter().copied())
                .min()
                .unwrap_or(usize::MAX);
            (lowest, outline_of_area(tin, &flats, group))
        })
        .collect();
    out.sort_by_key(|(lowest, _)| *lowest);
    out.into_iter().map(|(_, area)| area).collect()
}

/// The root of a group of triangles.
fn find(parent: &mut [usize], k: usize) -> usize {
    let mut root = k;
    while parent[root] != root {
        root = parent[root];
    }
    let mut k = k;
    while parent[k] != root {
        let next = parent[k];
        parent[k] = root;
        k = next;
    }
    root
}

/// Put two triangles in the same area.
fn join(parent: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (find(parent, a), find(parent, b));
    if ra != rb {
        parent[rb] = ra;
    }
}

/// The outline of one flat area: the ring round the outside and the rings of
/// the holes in it.
fn outline_of_area(tin: &Tin, flats: &[[usize; 3]], group: &[usize]) -> FlatArea {
    // How many triangles of the area each of its edges has on it: the ones
    // with only one are on the boundary.
    let mut counts: HashMap<(usize, usize), usize> = HashMap::new();
    for &k in group {
        let t = flats[k];
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            *counts.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    // The edges of the boundary, turned so that the area is on their left.
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for &k in group {
        let t = flats[k];
        let anticlockwise = triangle_area(tin, t) >= 0.0;
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            if counts[&(a.min(b), a.max(b))] == 1 {
                edges.push(if anticlockwise { (a, b) } else { (b, a) });
            }
        }
    }
    // The rings round the area: the biggest one is the outside and the ones
    // that go the other way are the holes.
    let mut rings: Vec<(f64, Vec<usize>)> = join_rings(tin, &edges)
        .into_iter()
        .map(|ring| (ring_area(tin, &ring), ring))
        .collect();
    rings.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut rings = rings.into_iter();
    let (_, outer) = rings.next().unwrap_or_default();
    let holes: Vec<Vec<Vector3>> = rings
        .filter(|(area, _)| *area < 0.0)
        .map(|(_, ring)| ring.into_iter().map(|i| tin.vertices[i]).collect())
        .collect();
    FlatArea { outer: outer.into_iter().map(|i| tin.vertices[i]).collect(), holes }
}

/// Join the edges of a boundary into rings, each one walking round with the
/// area on its left.
fn join_rings(tin: &Tin, edges: &[(usize, usize)]) -> Vec<Vec<usize>> {
    // The edges that leave each vertex, and the angle they leave at.
    let mut out_at: HashMap<usize, Vec<(usize, f64)>> = HashMap::new();
    for (i, (a, b)) in edges.iter().enumerate() {
        let p = tin.vertices[*a];
        let q = tin.vertices[*b];
        out_at.entry(*a).or_default().push((i, (q.y - p.y).atan2(q.x - p.x)));
    }
    let mut used = vec![false; edges.len()];
    let mut rings = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        let mut ring = Vec::new();
        let mut current = start;
        loop {
            used[current] = true;
            let (a, b) = edges[current];
            ring.push(a);
            // The edge that carries on: the one that leaves the vertex just
            // clockwise of the way back, so that the area stays on the left.
            let back = (tin.vertices[a].y - tin.vertices[b].y).atan2(tin.vertices[a].x - tin.vertices[b].x);
            match next_edge(&out_at, b, back) {
                Some(next) if !used[next] => current = next,
                _ => break,
            }
        }
        rings.push(ring);
    }
    rings
}

/// The edge that carries on at a vertex: the one that leaves just clockwise of
/// the way back.
fn next_edge(out_at: &HashMap<usize, Vec<(usize, f64)>>, vertex: usize, back: f64) -> Option<usize> {
    let list = out_at.get(&vertex)?;
    let mut best: Option<(usize, f64)> = None;
    for &(edge, angle) in list {
        // How far the edge is clockwise of the way back.
        let away = (back - angle).rem_euclid(TAU);
        if away < 1e-12 {
            // The way back itself.
            continue;
        }
        if best.is_none_or(|(_, best_away)| away < best_away) {
            best = Some((edge, away));
        }
    }
    best.map(|(edge, _)| edge)
}

/// The plan area of a triangle, positive when it goes anticlockwise.
fn triangle_area(tin: &Tin, t: [usize; 3]) -> f64 {
    let (a, b, c) = (tin.vertices[t[0]], tin.vertices[t[1]], tin.vertices[t[2]]);
    ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)) / 2.0
}

/// The plan area of a ring of vertices, positive when it goes
/// anticlockwise.
fn ring_area(tin: &Tin, ring: &[usize]) -> f64 {
    let mut twice = 0.0;
    for k in 0..ring.len() {
        let a = tin.vertices[ring[k]];
        let b = tin.vertices[ring[(k + 1) % ring.len()]];
        twice += a.x * b.y - b.x * a.y;
    }
    twice / 2.0
}

/// How near a difference has to be to a level to count as on it: a
/// billionth of a metre, or a billionth of the level itself, whichever is
/// more. The levels are typed and the differences are worked out, so the two
/// rarely agree to the last bit.
fn on_level(z: f64, level: f64) -> bool {
    (z - level).abs() <= 1e-9 * level.abs().max(1.0)
}

/// The key of an edge of the surface, the two ends in order.
fn edge_key(a: usize, b: usize) -> Key {
    if a < b {
        Key::Edge(a, b)
    } else {
        Key::Edge(b, a)
    }
}

/// The part of a triangle where the level runs: the two edges it crosses.
fn crossed(triangle: &[usize; 3], z: &[f64; 3], value: f64) -> Option<(Key, Key)> {
    let mut edges = Vec::new();
    for e in 0..3 {
        let (a, b) = (e, (e + 1) % 3);
        if (z[a] > value) != (z[b] > value) {
            edges.push(edge_key(triangle[a], triangle[b]));
        }
    }
    if edges.len() == 2 {
        Some((edges[0], edges[1]))
    } else {
        None
    }
}

/// The point a key stands for.
fn point_of(tin: &Tin, key: Key, value: f64) -> Vector3 {
    match key {
        Key::Vertex(i) => tin.vertices[i],
        Key::Edge(u, v) => {
            let (p, q) = (tin.vertices[u], tin.vertices[v]);
            let t = (value - p.z) / (q.z - p.z);
            Vector3::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t, value)
        }
    }
}

/// Join the segments into the longest possible lines.
fn chain(tin: &Tin, value: f64, segments: &[(Key, Key)]) -> Vec<Contour> {
    // The ends that meet at each place.
    let mut at: HashMap<Key, Vec<(usize, usize)>> = HashMap::new();
    for (i, (a, b)) in segments.iter().enumerate() {
        at.entry(*a).or_default().push((i, 0));
        at.entry(*b).or_default().push((i, 1));
    }
    // Which segment carries on into which at each end.
    let mut next_at: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    for (key, ends) in &at {
        let pairs = match ends.len() {
            2 => vec![(ends[0], ends[1])],
            n if n > 2 => pair_at_vertex(tin, value, segments, key, ends),
            _ => Vec::new(),
        };
        for ((i, e), (j, f)) in pairs {
            next_at.insert((i, e), (j, f));
            next_at.insert((j, f), (i, e));
        }
    }

    let mut used = vec![false; segments.len()];
    let mut lines = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        // The line is walked from this end, first back to where it begins
        // and then on to where it ends.
        let head = (start, 0);
        let mut before: Vec<Vector3> = Vec::new();
        let mut behind: Vec<usize> = Vec::new();
        let mut back = head;
        let mut closed = false;
        for _ in 0..segments.len() {
            let Some(partner) = next_at.get(&back) else { break };
            let previous = (partner.0, 1 - partner.1);
            if previous == head {
                // The line is a loop: the walk on covers all of it.
                closed = true;
                break;
            }
            before.push(point_of(tin, end_key(segments[previous.0], previous.1), value));
            behind.push(previous.0);
            back = previous;
        }
        if closed {
            before.clear();
        } else {
            before.reverse();
            for segment in behind {
                used[segment] = true;
            }
        }
        let mut points = before;
        let mut current = head;
        used[current.0] = true;
        points.push(point_of(tin, end_key(segments[current.0], current.1), value));
        loop {
            // The line runs to the far end of this segment.
            let far = 1 - current.1;
            let far_key = end_key(segments[current.0], far);
            points.push(point_of(tin, far_key, value));
            let Some(next) = next_at.get(&(current.0, far)) else { break };
            if used[next.0] {
                // The line closes on itself.
                break;
            }
            used[next.0] = true;
            // The next segment carries on from the same place.
            let side = if end_key(segments[next.0], 0) == far_key { 0 } else { 1 };
            current = (next.0, side);
        }
        lines.push(Contour { value, points });
    }
    lines
}

/// The key at one end of a segment.
fn end_key(segment: (Key, Key), side: usize) -> Key {
    if side == 0 {
        segment.0
    } else {
        segment.1
    }
}

/// Pair the ends that meet at a vertex, so the lines run as long as they can.
///
/// Where more than two branches meet at a vertex the level passes exactly
/// through it, and the branches have to be paired up. Each branch is paired
/// with the one that follows it round the vertex, so that each piece of
/// ground below the level is bounded by one line.
fn pair_at_vertex(
    tin: &Tin,
    value: f64,
    segments: &[(Key, Key)],
    key: &Key,
    ends: &[(usize, usize)],
) -> Vec<((usize, usize), (usize, usize))> {
    let Key::Vertex(v) = key else {
        // Only a vertex can have more than two branches.
        return Vec::new();
    };
    let centre = tin.vertices[*v];
    // Each branch round the vertex: where it leaves, and which ground it
    // enters: Some(true) for the ground above the level, Some(false) for the
    // ground below it, and none when the level runs along an edge.
    let mut branches: Vec<(f64, Option<bool>, (usize, usize))> = Vec::new();
    for end in ends {
        let (segment, side) = *end;
        let other = end_key(segments[segment], 1 - side);
        let (angle, enters) = match other {
            Key::Vertex(a) => {
                let p = tin.vertices[a];
                ((p.y - centre.y).atan2(p.x - centre.x), None)
            }
            Key::Edge(u, w) => {
                let (pu, pw) = (tin.vertices[u], tin.vertices[w]);
                let au = (pu.y - centre.y).atan2(pu.x - centre.x);
                let aw = (pw.y - centre.y).atan2(pw.x - centre.x);
                let bisector = angle_between(au, aw);
                // The neighbour that comes first going round the vertex is
                // the ground the branch comes from.
                let du = (au - bisector).rem_euclid(TAU);
                let dw = (aw - bisector).rem_euclid(TAU);
                let from = if du < dw { w } else { u };
                (bisector, Some(tin.vertices[from].z > value))
            }
        };
        branches.push((angle, enters, *end));
    }
    branches.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    if branches.iter().any(|b| b.1.is_none()) {
        // The level runs along an edge here, so the branches are paired in the
        // order they go round the vertex.
        let mut pairs = Vec::new();
        let mut it = branches.iter();
        while let (Some(a), Some(b)) = (it.next(), it.next()) {
            pairs.push((a.2, b.2));
        }
        return pairs;
    }
    // Start at a branch that comes from the ground above the level, so that
    // each pair bounds one piece of ground below it.
    let start = branches.iter().position(|b| b.1 == Some(true)).unwrap_or(0);
    let count = branches.len();
    let mut pairs = Vec::new();
    let mut k = 0;
    while k + 1 < count {
        pairs.push((branches[(start + k) % count].2, branches[(start + k + 1) % count].2));
        k += 2;
    }
    pairs
}

/// The angle half way between two, the short way round.
fn angle_between(a: f64, b: f64) -> f64 {
    let mut middle = (a + b) / 2.0;
    if (b - a).abs() > std::f64::consts::PI {
        middle += std::f64::consts::PI;
    }
    middle
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::cutfill::surface::Difference;
    use crate::modules::civil::cutfill::test_support::{flat_tin, grid_tin, pyramid_tin};

    /// The plan area of a ring of points.
    fn area_of(points: &[Vector3]) -> f64 {
        let mut twice = 0.0;
        for k in 0..points.len() {
            let a = points[k];
            let b = points[(k + 1) % points.len()];
            twice += a.x * b.y - b.x * a.y;
        }
        twice.abs() / 2.0
    }


    const EAST: f64 = 500_000.0;
    const NORTH: f64 = 6_900_000.0;

    /// A tilted final surface over a flat initial one: the difference runs
    /// from -0.1 to +0.1, and the zero is on the middle column of the grid.
    fn tilted() -> Difference {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = grid_tin(EAST, NORTH, 2, 2, 10.0, 10.0, |e, _| 100.0 + 0.01 * (e - EAST - 10.0));
        Difference::new(&initial, &final_surface, 1.0).unwrap()
    }

    #[test]
    fn the_zero_line_of_a_tilted_plane_is_a_known_straight_line() {
        let difference = tilted();
        let c = contours(&difference, &[0.0]);
        assert_eq!(c.lines.len(), 1, "{:?}", c.lines);
        let line = &c.lines[0];
        assert_eq!(line.value, 0.0);
        // It runs down the middle of the grid, from one edge to the other.
        assert!(line.points.len() >= 2, "{:?}", line.points);
        for p in &line.points {
            assert!((p.x - (EAST + 10.0)).abs() < 1e-9, "{p:?}");
            assert!(p.z.abs() < 1e-9, "{p:?}");
        }
        let first = line.points.first().unwrap();
        let last = line.points.last().unwrap();
        assert!((first.y - NORTH).abs() < 1e-9);
        assert!((last.y - (NORTH + 20.0)).abs() < 1e-9);
    }

    #[test]
    fn a_pyramid_gives_a_known_square() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = pyramid_tin(EAST, NORTH, 20.0, 100.0, 3.0);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let c = contours(&difference, &[1.0]);
        assert_eq!(c.lines.len(), 1, "{:?}", c.lines);
        let line = &c.lines[0];
        // The square a metre up the pyramid: two thirds of the way from the
        // middle to the corners, so thirteen and a third metres across.
        let mut xs: Vec<f64> = line.points.iter().map(|p| p.x).collect();
        let mut ys: Vec<f64> = line.points.iter().map(|p| p.y).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let half = 20.0 / 3.0;
        assert!((xs[0] - (EAST + 10.0 - half)).abs() < 1e-9, "{:?}", xs);
        assert!((xs[xs.len() - 1] - (EAST + 10.0 + half)).abs() < 1e-9, "{:?}", xs);
        assert!((ys[0] - (NORTH + 10.0 - half)).abs() < 1e-9, "{:?}", ys);
        assert!((ys[ys.len() - 1] - (NORTH + 10.0 + half)).abs() < 1e-9, "{:?}", ys);
        // And the line closes on itself.
        let first = line.points.first().unwrap();
        let last = line.points.last().unwrap();
        assert!((first.x - last.x).abs() < 1e-9 && (first.y - last.y).abs() < 1e-9, "{:?}", line.points);
    }

    #[test]
    fn a_whole_triangle_at_the_value_is_an_area_and_not_a_line() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.02);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let c = contours(&difference, &[0.02]);
        assert!(c.lines.is_empty(), "{:?}", c.lines);
        assert_eq!(c.flats.len(), 1);
        assert_eq!(c.flats[0].value, 0.02);
        // One area, and one ring round it.
        assert_eq!(c.flats[0].areas.len(), 1);
        assert!(c.flats[0].areas[0].holes.is_empty());
        assert!((area_of(&c.flats[0].areas[0].outer) - 400.0).abs() < 1e-9);
    }

    #[test]
    fn the_edges_between_two_flat_areas_are_not_drawn() {
        // Two flat triangles at the level, side by side.
        let mut tin = crate::modules::civil::cutfill::test_support::grid_tin(EAST, NORTH, 1, 1, 10.0, 10.0, |_, _| 0.0);
        // The second triangle of the cell is at the same level, so the edge
        // between them is not a line.
        let c = contours(&Difference { tin: tin.clone(), unit: 1.0 }, &[0.0]);
        assert!(c.lines.is_empty(), "{:?}", c.lines);
        assert_eq!(c.flats.len(), 1);
        // The two triangles are one area, and its ring is the square round
        // them.
        assert_eq!(c.flats[0].areas.len(), 1);
        assert_eq!(c.flats[0].areas[0].outer.len(), 4);
        assert!((area_of(&c.flats[0].areas[0].outer) - 100.0).abs() < 1e-9);
        tin.drawn[1] = false;
        let c = contours(&Difference { tin, unit: 1.0 }, &[0.0]);
        // With the second triangle gone the area is one triangle.
        assert_eq!(c.flats[0].areas.len(), 1);
        assert_eq!(c.flats[0].areas[0].outer.len(), 3);
    }

    #[test]
    fn a_contour_at_several_values_gives_a_line_for_each() {
        let difference = tilted();
        let c = contours(&difference, &[-0.05, 0.0, 0.05]);
        assert_eq!(c.lines.len(), 3);
        for line in &c.lines {
            assert!(line.points.len() >= 2);
            // Every point of the line is at the level.
            for p in &line.points {
                assert!((p.z - line.value).abs() < 1e-9, "{p:?} at {}", line.value);
            }
        }
        // The zero line is in the middle of the ground.
        let zero = &c.lines[1];
        assert!((zero.points[0].x - (EAST + 10.0)).abs() < 1e-9);
        let cut = &c.lines[0];
        assert!((cut.points[0].x - (EAST + 5.0)).abs() < 1e-9, "{:?}", cut.points);
        let fill = &c.lines[2];
        assert!((fill.points[0].x - (EAST + 15.0)).abs() < 1e-9, "{:?}", fill.points);
    }

    #[test]
    fn a_milling_shift_moves_the_lines() {
        let difference = tilted();
        // Milling a fifth of a metre takes the zero to where the difference
        // is 0.2, which is outside the ground, so nothing is left of it.
        let c = contours(&difference.shifted(0.2), &[0.0]);
        assert!(c.lines.is_empty(), "{:?}", c.lines);
        // And the line that was at -0.05 is now at -0.25.
        let c = contours(&difference.shifted(0.2), &[-0.25]);
        assert_eq!(c.lines.len(), 1);
    }

    #[test]
    fn odd_input_does_not_panic() {
        // No triangles at all.
        let empty = Difference { tin: ocs_tin::Tin::default(), unit: 1.0 };
        let c = contours(&empty, &[0.0]);
        assert!(c.lines.is_empty());
        // A value that is not a number.
        let difference = tilted();
        let c = contours(&difference, &[f64::NAN, f64::INFINITY]);
        assert!(c.lines.is_empty());
        // One triangle.
        let one = ocs_tin::Tin {
            vertices: vec![
                ocs_tin::Vector3::new(EAST, NORTH, 0.0),
                ocs_tin::Vector3::new(EAST + 10.0, NORTH, 1.0),
                ocs_tin::Vector3::new(EAST + 10.0, NORTH + 10.0, 2.0),
            ],
            triangles: vec![[0, 1, 2]],
            drawn: vec![true],
        };
        let c = contours(&Difference { tin: one, unit: 1.0 }, &[0.5]);
        assert_eq!(c.lines.len(), 1, "{:?}", c.lines);
        assert_eq!(c.lines[0].points.len(), 2);
    }

    #[test]
    fn two_islands_give_two_separate_lines() {
        // A ring of ground with a column missing: two separate pieces.
        let mut initial = grid_tin(EAST, NORTH, 4, 4, 10.0, 10.0, |_, _| 100.0);
        let final_surface = grid_tin(EAST, NORTH, 4, 4, 10.0, 10.0, |_, n| 100.0 + 0.01 * (n - NORTH - 10.0));
        // The second column of cells is missing: two separate pieces.
        for j in 0..4 {
            let first = 2 * (j * 4 + 1);
            for drawn in &mut initial.drawn[first..first + 2] {
                *drawn = false;
            }
        }
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let c = contours(&difference, &[0.0]);
        assert_eq!(c.lines.len(), 2, "{:?}", c.lines);
        for line in &c.lines {
            for p in &line.points {
                assert!((p.y - (NORTH + 10.0)).abs() < 1e-9, "{p:?}");
            }
        }
    }


    #[test]
    fn the_outline_of_a_flat_area_is_the_outline_of_the_whole_area() {
        // A square of thirty-two triangles, all of them at the value.
        let initial = flat_tin(EAST, NORTH, 4, 4, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 4, 4, 10.0, 10.0, 100.02);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let c = contours(&difference, &[0.02]);
        assert!(c.lines.is_empty(), "{:?}", c.lines);
        assert_eq!(c.flats.len(), 1);
        // One area with one ring round it, and not a ring for every
        // triangle.
        assert_eq!(c.flats[0].areas.len(), 1);
        let area = &c.flats[0].areas[0];
        assert!(area.holes.is_empty(), "{:?}", area.holes);
        assert!((area_of(&area.outer) - 1600.0).abs() < 1e-9);
    }

    #[test]
    fn two_separate_flat_areas_give_two_outlines() {
        let mut initial = grid_tin(EAST, NORTH, 4, 4, 10.0, 10.0, |_, _| 100.0);
        let final_surface = grid_tin(EAST, NORTH, 4, 4, 10.0, 10.0, |_, _| 100.02);
        // The second column of cells is missing: two separate pieces of
        // ground.
        for j in 0..4 {
            let first = 2 * (j * 4 + 1);
            for drawn in &mut initial.drawn[first..first + 2] {
                *drawn = false;
            }
        }
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let c = contours(&difference, &[0.02]);
        assert!(c.lines.is_empty(), "{:?}", c.lines);
        assert_eq!(c.flats[0].areas.len(), 2);
        let mut areas: Vec<f64> = c.flats[0].areas.iter().map(|a| area_of(&a.outer)).collect();
        areas.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // A strip ten metres wide and one twenty metres wide.
        assert!((areas[0] - 400.0).abs() < 1e-9, "{areas:?}");
        assert!((areas[1] - 800.0).abs() < 1e-9, "{areas:?}");
    }

    #[test]
    fn the_outline_of_a_flat_area_has_its_holes_in_it() {
        let mut initial = grid_tin(EAST, NORTH, 4, 4, 10.0, 10.0, |_, _| 100.0);
        let final_surface = grid_tin(EAST, NORTH, 4, 4, 10.0, 10.0, |_, _| 100.02);
        // The four cells in the middle are missing: a hole in the ground.
        for drawn in &mut initial.drawn[10..14] {
            *drawn = false;
        }
        for drawn in &mut initial.drawn[18..22] {
            *drawn = false;
        }
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let c = contours(&difference, &[0.02]);
        assert_eq!(c.flats[0].areas.len(), 1);
        let area = &c.flats[0].areas[0];
        // The ring round the outside and the ring round the hole.
        assert!((area_of(&area.outer) - 1600.0).abs() < 1e-9, "{:?}", area.outer);
        assert_eq!(area.holes.len(), 1, "{:?}", area.holes);
        assert!((area_of(&area.holes[0]) - 400.0).abs() < 1e-9, "{:?}", area.holes);
    }

    #[test]
    fn the_lines_agree_with_the_surface_engines_own_contours() {
        // A difference that never lands on a vertex, so the two ways of
        // drawing the lines can be compared.
        let initial = flat_tin(EAST, NORTH, 4, 4, 5.0, 5.0, 100.0);
        let final_surface = grid_tin(EAST, NORTH, 4, 4, 5.0, 5.0, |e, _| 100.0 + 0.0137 * (e - EAST));
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let mine = contours(&difference, &[0.1, 0.2, 0.3]);
        // The engine also draws the border the surface rises from, at 0.
        let theirs: Vec<_> = difference.tin.contours(0.1).into_iter().filter(|(value, _)| *value > 0.0).collect();
        assert_eq!(mine.lines.len(), theirs.len(), "{:?} {:?}", mine.lines.len(), theirs.len());
        for (line, (value, points)) in mine.lines.iter().zip(&theirs) {
            assert!((line.value - value).abs() < 1e-9);
            let mine_length: f64 = line.points.windows(2).map(|w| {
                (w[1].x - w[0].x).hypot(w[1].y - w[0].y)
            }).sum();
            let their_length: f64 = points.windows(2).map(|w| {
                (w[1].x - w[0].x).hypot(w[1].y - w[0].y)
            }).sum();
            assert!((mine_length - their_length).abs() < 1e-6, "{mine_length} {their_length}");
        }
    }

}
