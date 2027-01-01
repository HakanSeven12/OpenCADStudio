// Ported from acadrust (MPL-2.0), classes/civil/create/tin.rs; this file stays under MPL-2.0.
//! Any set of triangles in the stored form of a TIN: the four bounding
//! corners, the points the triangles use, the triangles, and a hidden fill
//! that tiles the rest of the corners' rectangle.

use crate::triangulate::{Triangulation, CORNER_MARGIN};
use crate::{invalid, Error, Vector3};

/// The stored triangulation of a static surface of given triangles: the
/// corners, the used points, the given triangles and the hidden fill.
pub fn triangulation_from(vertices: &[Vector3], triangles: &[[usize; 3]], hidden: &[bool]) -> Result<(Triangulation, Vec<bool>), Error> {
    triangulation_within(vertices, triangles, hidden, &[])
}

/// [`triangulation_from`] with the corners also outside `extent`.
pub fn triangulation_within(vertices: &[Vector3], triangles: &[[usize; 3]], hidden: &[bool], extent: &[Vector3]) -> Result<(Triangulation, Vec<bool>), Error> {
    use std::collections::HashSet;
    if triangles.is_empty() {
        return Err(invalid("a surface needs one or more triangles"));
    }
    if hidden.len() != triangles.len() {
        return Err(invalid("one hidden flag per triangle"));
    }
    if triangles.iter().flatten().any(|i| *i >= vertices.len()) {
        return Err(invalid("a triangle's vertex index is out of range"));
    }
    // The used points, in order, after the four corners.
    let mut index = vec![usize::MAX; vertices.len()];
    let mut points: Vec<Vector3> = Vec::new();
    for i in triangles.iter().flatten() {
        if index[*i] == usize::MAX {
            index[*i] = 4 + points.len();
            points.push(vertices[*i]);
        }
    }
    if !points.iter().all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
        return Err(invalid("a surface's points must be finite"));
    }
    let mut seen = HashSet::new();
    if !points.iter().all(|p| seen.insert((p.x.to_bits(), p.y.to_bits()))) {
        return Err(invalid("two of a surface's points share a plan position"));
    }
    let given: Vec<[usize; 3]> = triangles.iter().map(|t| t.map(|i| index[i])).collect();
    let at = |i: usize| points[i - 4];
    for [a, b, c] in &given {
        let (a, b, c) = (at(*a), at(*b), at(*c));
        let longest = [(a, b), (b, c), (c, a)].iter().map(|(p, q)| (q.x - p.x).powi(2) + (q.y - p.y).powi(2)).fold(0.0, f64::max);
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area.is_nan() || area <= 1e-12 * longest {
            return Err(invalid("a triangle is clockwise or degenerate in plan"));
        }
    }
    // Each directed edge once; the boundary is the edges with no twin.
    let mut edges = HashSet::new();
    for t in &given {
        for k in 0..3 {
            if !edges.insert((t[k], t[(k + 1) % 3])) {
                return Err(invalid("the triangles overlap: two use one edge in the same direction"));
            }
        }
    }
    let boundary: Vec<(usize, usize)> = edges.iter().copied().filter(|(a, b)| !edges.contains(&(*b, *a))).collect();
    // The corners CORNER_MARGIN outside the points' extents, counter-
    // clockwise from the lower left; the lower two at the lowest
    // elevation, the upper two at the highest (as `tin_build`).
    let (mut lo, mut hi) = (points[0], points[0]);
    for p in points.iter().chain(extent) {
        lo = Vector3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = Vector3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    let m = CORNER_MARGIN;
    let mut corners_and_points = vec![Vector3::new(lo.x - m, lo.y - m, lo.z), Vector3::new(hi.x + m, lo.y - m, lo.z), Vector3::new(hi.x + m, hi.y + m, hi.z), Vector3::new(lo.x - m, hi.y + m, hi.z)];
    corners_and_points.extend(points);
    // The fill is cut in coordinates local to the lower left corner, so
    // map coordinates (an easting and northing of millions) keep their
    // precision in the orientation tests.
    let origin = corners_and_points[0];
    let local: Vec<Vector3> = corners_and_points.iter().map(|p| Vector3::new(p.x - origin.x, p.y - origin.y, 0.0)).collect();
    let fill = crate::fill::fill(&local, &boundary).ok_or_else(|| invalid("the triangles overlap: their boundary cannot be filled"))?;
    let mut all = given;
    let mut flags = hidden.to_vec();
    all.extend(fill);
    flags.resize(all.len(), true);
    // The given triangles and the fill tile the rectangle: every edge has
    // its twin but the rectangle's four.
    let mut directed = HashSet::new();
    for t in &all {
        for k in 0..3 {
            if !directed.insert((t[k], t[(k + 1) % 3])) {
                return Err(invalid("the triangles overlap: the fill crosses a triangle"));
            }
        }
    }
    if directed.iter().any(|(a, b)| !directed.contains(&(*b, *a)) && !(*a < 4 && *b < 4)) {
        return Err(invalid("the triangles overlap: the fill leaves a gap"));
    }
    Ok((Triangulation { vertices: corners_and_points, triangles: all }, flags))
}

