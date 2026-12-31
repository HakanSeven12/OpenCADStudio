//! CLIPBOUNDARY (#4373): clip objects to a closed boundary in plan, the
//! boundary's region extended without limit in Z. Lines, 3D polylines,
//! polylines (arc segments too), arcs, circles and meshes are cut where they cross it
//! (Z interpolated along each cut segment); points, blocks and text go by
//! their insertion point; solids, surfaces and regions are cut with the
//! kernel inside a convex boundary, solids inside any boundary; any other object is kept or erased
//! whole, and is reported when it crosses the boundary.

use document::entities::{
    Arc, LwVertex, Mesh, MeshFace, PolyfaceFace, PolyfaceMesh, Vertex3DPolyline,
};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::DVec3;
use rustc_hash::FxHashMap;

use super::Scene;
use crate::entities::transform::point_in_polygon_2d;

/// Which part of each object stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKeep {
    Inside,
    Outside,
    /// Both parts, as separate objects.
    Both,
}

/// What clipping does to one object.
#[derive(Debug)]
pub enum ClipOutcome {
    /// It stays as it is: wholly on a kept side, or skipped as invisible.
    Unchanged,
    /// It lies wholly on the side that goes.
    Erase,
    /// The pieces that replace it; the first keeps its handle.
    Cut(Vec<EntityType>),
    /// The bodies that replace a solid, surface or region; the first keeps
    /// its handle.
    CutBodies(Vec<ocs_solid::model::Brep>),
    /// It crosses the boundary and could not be cut; it stays whole.
    Failed(String),
}

/// One object's result.
#[derive(Debug)]
pub struct ClipResult {
    pub handle: Handle,
    pub kind: &'static str,
    pub outcome: ClipOutcome,
}

/// A closed boundary in world XY.
pub struct ClipBoundary {
    polygon: Vec<[f64; 2]>,
    tolerance: f64,
}

type Point3 = [f64; 3];
type Runs = (Vec<Vec<Point3>>, Vec<Vec<Point3>>);
/// Polyline vertices, each with the bulge to the next.
type BulgedRun = Vec<([f64; 2], f64)>;
/// Start and end angle of an arc, in radians.
type ArcSpan = (f64, f64);

fn lerp(a: Point3, b: Point3, t: f64) -> Point3 {
    std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t)
}

pub fn cross(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

impl ClipBoundary {
    /// A boundary from its corners (a closing repeat of the first is
    /// dropped); `None` for fewer than three corners or no area.
    pub fn new(mut polygon: Vec<[f64; 2]>) -> Option<Self> {
        polygon.retain(|p| p[0].is_finite() && p[1].is_finite());
        polygon.dedup();
        if polygon.len() > 1 && polygon.first() == polygon.last() {
            polygon.pop();
        }
        if polygon.len() < 3 {
            return None;
        }
        let area: f64 = (0..polygon.len())
            .map(|i| cross([0.0, 0.0], polygon[i], polygon[(i + 1) % polygon.len()]))
            .sum();
        let extent = polygon
            .iter()
            .flat_map(|p| [p[0].abs(), p[1].abs()])
            .fold(1.0, f64::max);
        (area.abs() > 1e-12 * extent * extent).then_some(Self {
            polygon,
            tolerance: 1e-9 * extent,
        })
    }

    /// An axis-aligned rectangle from two corners.
    pub fn rectangle(a: [f64; 2], b: [f64; 2]) -> Option<Self> {
        Self::new(vec![a, [b[0], a[1]], b, [a[0], b[1]]])
    }

    /// The vertical planes along the edges of a convex boundary, each
    /// facing inward; `None` when the boundary is not convex.
    fn inward_planes(&self) -> Option<Vec<ocs_geom::space::Plane>> {
        let n = self.polygon.len();
        let turn = |i: usize| cross(self.polygon[i], self.polygon[(i + 1) % n], self.polygon[(i + 2) % n]);
        let area: f64 = (0..n).map(|i| cross([0.0, 0.0], self.polygon[i], self.polygon[(i + 1) % n])).sum();
        let sign = area.signum();
        if (0..n).any(|i| turn(i) * sign < -self.tolerance * self.tolerance) {
            return None;
        }
        (0..n)
            .map(|i| {
                let (a, b) = (self.polygon[i], self.polygon[(i + 1) % n]);
                let along = [b[0] - a[0], b[1] - a[1], 0.0];
                let inward = [-along[1] * sign, along[0] * sign, 0.0];
                ocs_geom::space::Plane::orthonormal([a[0], a[1], 0.0], along, inward)
            })
            .collect()
    }

    pub fn corners(&self) -> &[[f64; 2]] {
        &self.polygon
    }

    /// Boundary-inclusive, as crossing and window selection are.
    pub fn contains(&self, p: [f64; 2]) -> bool {
        point_in_polygon_2d(p[0], p[1], &self.polygon, self.tolerance)
    }

    fn edges(&self) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
        let n = self.polygon.len();
        (0..n).map(move |i| (self.polygon[i], self.polygon[(i + 1) % n]))
    }

    /// Where segment a–b crosses the boundary's edges, as parameters in (0, 1).
    fn crossings(&self, a: Point3, b: Point3) -> Vec<f64> {
        let d = [b[0] - a[0], b[1] - a[1]];
        let mut ts = Vec::new();
        for (p, q) in self.edges() {
            let e = [q[0] - p[0], q[1] - p[1]];
            let denom = d[0] * e[1] - d[1] * e[0];
            if denom.abs() <= 1e-15 * (d[0].hypot(d[1]) * e[0].hypot(e[1])).max(1e-300) {
                continue;
            }
            let w = [p[0] - a[0], p[1] - a[1]];
            let t = (w[0] * e[1] - w[1] * e[0]) / denom;
            let u = (w[0] * d[1] - w[1] * d[0]) / denom;
            if t > 0.0 && t < 1.0 && (-1e-12..=1.0 + 1e-12).contains(&u) {
                ts.push(t);
            }
        }
        ts
    }

    /// A chain of points split into the runs inside and outside. A closed
    /// chain that never crosses comes back as one run on its side.
    fn split_chain(&self, points: &[Point3], closed: bool) -> Runs {
        let mut segments: Vec<(Point3, Point3)> =
            points.windows(2).map(|w| (w[0], w[1])).collect();
        if closed && points.len() > 2 {
            segments.push((points[points.len() - 1], points[0]));
        }
        let mut runs: Vec<(bool, Vec<Point3>)> = Vec::new();
        for (a, b) in segments {
            let mut ts = self.crossings(a, b);
            ts.extend([0.0, 1.0]);
            ts.sort_by(f64::total_cmp);
            ts.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
            for w in ts.windows(2) {
                let mid = lerp(a, b, (w[0] + w[1]) * 0.5);
                let side = self.contains([mid[0], mid[1]]);
                let end = lerp(a, b, w[1]);
                match runs.last_mut() {
                    Some((s, run)) if *s == side => run.push(end),
                    _ => runs.push((side, vec![lerp(a, b, w[0]), end])),
                }
            }
        }
        if closed && runs.len() > 1 && runs[0].0 == runs[runs.len() - 1].0 {
            let (_, first) = runs.remove(0);
            if let Some((_, last)) = runs.last_mut() {
                last.extend_from_slice(&first[1..]);
            }
        }
        split_runs(runs)
    }

    /// The angles where the circle about `center` meets the boundary's edges.
    fn circle_crossings(&self, center: [f64; 2], radius: f64) -> Vec<f64> {
        let mut angles = Vec::new();
        for (p, q) in self.edges() {
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let (fx, fy) = (p[0] - center[0], p[1] - center[1]);
            let a = dx * dx + dy * dy;
            let b = 2.0 * (fx * dx + fy * dy);
            let c = fx * fx + fy * fy - radius * radius;
            let disc = b * b - 4.0 * a * c;
            if a <= 0.0 || disc < 0.0 {
                continue;
            }
            for s in [(-b - disc.sqrt()) / (2.0 * a), (-b + disc.sqrt()) / (2.0 * a)] {
                if (-1e-12..=1.0 + 1e-12).contains(&s) {
                    angles.push((fy + s * dy).atan2(fx + s * dx));
                }
            }
        }
        angles
    }

    /// One polyline segment from `a` to `b` (an arc for a non-zero `bulge`)
    /// cut where it crosses the boundary: each piece's start, bulge, end and
    /// whether it lies inside.
    fn bulged_pieces(&self, a: [f64; 2], b: [f64; 2], bulge: f64) -> Vec<([f64; 2], f64, [f64; 2], bool)> {
        let chord = [b[0] - a[0], b[1] - a[1]];
        if bulge == 0.0 || chord == [0.0, 0.0] {
            let mut ts = self.crossings([a[0], a[1], 0.0], [b[0], b[1], 0.0]);
            ts.extend([0.0, 1.0]);
            ts.sort_by(f64::total_cmp);
            ts.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
            let at = |t: f64| [a[0] + chord[0] * t, a[1] + chord[1] * t];
            return ts.windows(2).map(|w| (at(w[0]), 0.0, at(w[1]), self.contains(at((w[0] + w[1]) * 0.5)))).collect();
        }
        // The centre lies off the chord's midpoint by (1 - b²) / 4b of the
        // chord turned left.
        let k = (1.0 - bulge * bulge) / (4.0 * bulge);
        let center = [(a[0] + b[0]) * 0.5 - chord[1] * k, (a[1] + b[1]) * 0.5 + chord[0] * k];
        let radius = (a[0] - center[0]).hypot(a[1] - center[1]);
        let turn = bulge.signum();
        let total = 4.0 * bulge.abs().atan();
        let a0 = (a[1] - center[1]).atan2(a[0] - center[0]);
        let mut offsets = vec![0.0, total];
        for angle in self.circle_crossings(center, radius) {
            let offset = (turn * (angle - a0)).rem_euclid(std::f64::consts::TAU);
            if offset > 1e-12 && offset < total - 1e-12 {
                offsets.push(offset);
            }
        }
        offsets.sort_by(f64::total_cmp);
        offsets.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
        let at = |offset: f64| {
            if offset == 0.0 {
                return a;
            }
            if offset == total {
                return b;
            }
            let angle = a0 + turn * offset;
            [center[0] + radius * angle.cos(), center[1] + radius * angle.sin()]
        };
        offsets
            .windows(2)
            .map(|w| (at(w[0]), turn * ((w[1] - w[0]) / 4.0).tan(), at(w[1]), self.contains(at((w[0] + w[1]) * 0.5))))
            .collect()
    }

    /// A polyline with arc segments split into the runs inside and outside,
    /// each a list of vertices with the bulge to the next.
    fn split_bulged(&self, vertices: &[([f64; 2], f64)], closed: bool) -> (Vec<BulgedRun>, Vec<BulgedRun>) {
        let n = vertices.len();
        let count = if closed { n } else { n.saturating_sub(1) };
        let mut runs: Vec<(bool, BulgedRun)> = Vec::new();
        for i in 0..count {
            let ((a, bulge), b) = (vertices[i], vertices[(i + 1) % n].0);
            for (start, sub, end, side) in self.bulged_pieces(a, b, bulge) {
                match runs.last_mut() {
                    Some((s, run)) if *s == side => {
                        if let Some(last) = run.last_mut() {
                            last.1 = sub;
                        }
                        run.push((end, 0.0));
                    }
                    _ => runs.push((side, vec![(start, sub), (end, 0.0)])),
                }
            }
        }
        if closed && runs.len() > 1 && runs[0].0 == runs[runs.len() - 1].0 {
            let (_, first) = runs.remove(0);
            if let Some((_, last)) = runs.last_mut() {
                last.pop();
                last.extend(first);
            }
        }
        let mut inside = Vec::new();
        let mut outside = Vec::new();
        for (side, run) in runs {
            if side { inside.push(run) } else { outside.push(run) }
        }
        (inside, outside)
    }

    /// A solid cut by the boundary's prism, taller than the solid: the part
    /// inside and, unless only that is kept, the part outside. The kernel's
    /// booleans take a boundary of any shape, convex or not.
    fn prism_parts(&self, body: &ocs_solid::model::Brep, keep: ClipKeep) -> Option<(Option<ocs_solid::model::Brep>, Option<ocs_solid::model::Brep>)> {
        use ocs_solid::model::{boolean, bounds, extrude, BooleanOp};
        let (low, high) = bounds(body).ok()?;
        let margin = (high[2] - low[2]).abs().max(1.0);
        let mut corners: Vec<[f64; 3]> = self.polygon.iter().map(|p| [p[0], p[1], low[2] - margin]).collect();
        let area: f64 = self.edges().map(|(p, q)| cross([0.0, 0.0], p, q)).sum();
        if area < 0.0 {
            corners.reverse();
        }
        let n = corners.len();
        let profile: Vec<solidcore_ops::sweep::Curve> = (0..n)
            .map(|i| solidcore_ops::sweep::Curve::Line { start: corners[i], end: corners[(i + 1) % n] })
            .collect();
        let prism = extrude(&profile, [0.0, 0.0, 1.0], high[2] - low[2] + 2.0 * margin, 0.0, true).ok()?;
        let inside = boolean(body, &prism, BooleanOp::Intersect).ok()?;
        let outside = if keep == ClipKeep::Inside { None } else { boolean(body, &prism, BooleanOp::Subtract).ok()? };
        Some((inside, outside))
    }

    /// An arc about `center` (start angle `a0`, sweep `sweep` counter-clockwise,
    /// radians) split into the arcs inside and outside, as (start, end) angles.
    fn split_arc(&self, center: Point3, radius: f64, a0: f64, sweep: f64, closed: bool) -> (Vec<ArcSpan>, Vec<ArcSpan>) {
        let mut offsets = vec![0.0, sweep];
        for angle in self.circle_crossings([center[0], center[1]], radius) {
            let offset = (angle - a0).rem_euclid(std::f64::consts::TAU);
            if offset > 1e-12 && offset < sweep - 1e-12 {
                offsets.push(offset);
            }
        }
        offsets.sort_by(f64::total_cmp);
        offsets.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
        let mut runs: Vec<(bool, (f64, f64))> = Vec::new();
        for w in offsets.windows(2) {
            let mid = a0 + (w[0] + w[1]) * 0.5;
            let side = self.contains([center[0] + radius * mid.cos(), center[1] + radius * mid.sin()]);
            match runs.last_mut() {
                Some((s, run)) if *s == side => run.1 = a0 + w[1],
                _ => runs.push((side, (a0 + w[0], a0 + w[1]))),
            }
        }
        if closed && runs.len() > 1 && runs[0].0 == runs[runs.len() - 1].0 {
            let (_, first) = runs.remove(0);
            if let Some((_, last)) = runs.last_mut() {
                last.1 = first.1 + std::f64::consts::TAU;
            }
        }
        let mut inside = Vec::new();
        let mut outside = Vec::new();
        for (side, run) in runs {
            if side { inside.push(run) } else { outside.push(run) }
        }
        (inside, outside)
    }

    /// Mesh faces split along the boundary's edges into the faces inside and
    /// outside. A face the boundary does not cross stays whole.
    fn split_faces(&self, vertices: &[Point3], faces: &[Vec<usize>]) -> Runs {
        let mut inside = Vec::new();
        let mut outside = Vec::new();
        for face in faces {
            let Some(face) = face.iter().map(|&i| vertices.get(i).copied()).collect::<Option<Vec<_>>>() else {
                continue;
            };
            if face.len() < 3 {
                continue;
            }
            let (lo, hi) = bounds(&face);
            let mut pieces = vec![face.clone()];
            for (p, q) in self.edges() {
                let overlaps = p[0].min(q[0]) <= hi[0] + self.tolerance
                    && p[0].max(q[0]) >= lo[0] - self.tolerance
                    && p[1].min(q[1]) <= hi[1] + self.tolerance
                    && p[1].max(q[1]) >= lo[1] - self.tolerance;
                if !overlaps {
                    continue;
                }
                let side = |x: Point3| cross(p, q, [x[0], x[1]]);
                pieces = pieces
                    .into_iter()
                    .flat_map(|piece| [half(&piece, &side, 1.0), half(&piece, &side, -1.0)])
                    .filter(|piece| piece.len() >= 3)
                    .collect();
            }
            let sides: Vec<bool> = pieces
                .iter()
                .map(|piece| {
                    let n = piece.len() as f64;
                    let c = piece.iter().fold([0.0; 2], |c, p| [c[0] + p[0] / n, c[1] + p[1] / n]);
                    self.contains(c)
                })
                .collect();
            if sides.iter().all(|&s| s) {
                inside.push(face);
            } else if sides.iter().all(|&s| !s) {
                outside.push(face);
            } else {
                for (piece, side) in pieces.into_iter().zip(sides) {
                    if side { inside.push(piece) } else { outside.push(piece) }
                }
            }
        }
        (inside, outside)
    }
}

fn bounds(points: &[Point3]) -> ([f64; 2], [f64; 2]) {
    points.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
        ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
    })
}

/// The part of a face loop where `sign * side` is not negative.
fn half(face: &[Point3], side: &impl Fn(Point3) -> f64, sign: f64) -> Vec<Point3> {
    let mut out = Vec::with_capacity(face.len() + 2);
    for (k, &a) in face.iter().enumerate() {
        let b = face[(k + 1) % face.len()];
        let (da, db) = (sign * side(a), sign * side(b));
        if da >= 0.0 {
            out.push(a);
        }
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            out.push(lerp(a, b, da / (da - db)));
        }
    }
    out
}

fn split_runs(runs: Vec<(bool, Vec<Point3>)>) -> Runs {
    let mut inside = Vec::new();
    let mut outside = Vec::new();
    for (side, run) in runs {
        if side { inside.push(run) } else { outside.push(run) }
    }
    (inside, outside)
}

/// What keeping `keep` makes of an object whose parts inside and outside are
/// `inside` and `outside`; `make` builds a piece.
/// What a body's cut comes to, given its part inside the boundary and
/// the pieces outside it.
fn body_outcome(
    body: &ocs_solid::model::Brep,
    keep: ClipKeep,
    inside: Option<ocs_solid::model::Brep>,
    outside: Vec<ocs_solid::model::Brep>,
) -> ClipOutcome {
    // A part as big as the body is all of it. A cut part can span the same
    // box (an L-shaped boundary's notch out of a box's corner), so a solid
    // is told by its volume; a sheet, which has none, by its box.
    let whole = |kept: &ocs_solid::model::Brep| match (ocs_solid::model::volume(body), ocs_solid::model::volume(kept)) {
        (Ok(all), Ok(part)) if all > 0.0 => (all - part).abs() <= all * 1e-7,
        _ => super::section_cull::same_extent(body, kept),
    };
    let whole_inside = inside.as_ref().is_some_and(whole);
    let whole_outside = inside.is_none();
    match keep {
        ClipKeep::Inside if whole_inside => ClipOutcome::Unchanged,
        ClipKeep::Outside if whole_outside => ClipOutcome::Unchanged,
        ClipKeep::Both if whole_inside || whole_outside => ClipOutcome::Unchanged,
        ClipKeep::Inside => inside.map_or(ClipOutcome::Erase, |kept| ClipOutcome::CutBodies(vec![kept])),
        ClipKeep::Outside if whole_inside => ClipOutcome::Erase,
        ClipKeep::Outside => ClipOutcome::CutBodies(outside),
        ClipKeep::Both => ClipOutcome::CutBodies(inside.into_iter().chain(outside).collect()),
    }
}

fn decide<T>(keep: ClipKeep, inside: Vec<T>, outside: Vec<T>, make: impl Fn(T) -> EntityType) -> ClipOutcome {
    match (inside.is_empty(), outside.is_empty()) {
        (true, true) => ClipOutcome::Unchanged,
        (false, true) => if keep == ClipKeep::Outside { ClipOutcome::Erase } else { ClipOutcome::Unchanged },
        (true, false) => if keep == ClipKeep::Inside { ClipOutcome::Erase } else { ClipOutcome::Unchanged },
        (false, false) => {
            let pieces: Vec<T> = match keep {
                ClipKeep::Inside => inside,
                ClipKeep::Outside => outside,
                ClipKeep::Both => inside.into_iter().chain(outside).collect(),
            };
            ClipOutcome::Cut(pieces.into_iter().map(make).collect())
        }
    }
}

fn by_point(boundary: &ClipBoundary, keep: ClipKeep, p: (f64, f64, f64)) -> ClipOutcome {
    let inside = boundary.contains([p.0, p.1]);
    match keep {
        ClipKeep::Both => ClipOutcome::Unchanged,
        ClipKeep::Inside if !inside => ClipOutcome::Erase,
        ClipKeep::Outside if inside => ClipOutcome::Erase,
        _ => ClipOutcome::Unchanged,
    }
}

fn v3(p: &Vector3) -> Point3 {
    [p.x, p.y, p.z]
}

fn in_plan(normal: &Vector3) -> bool {
    normal.z > 1.0 - 1e-9
}

/// Mesh faces as a MESH, or as a polyface mesh for a polyface source when
/// `keep_type` (faces of more than four corners as fans of triangles).
fn mesh_piece(source: &EntityType, faces: Vec<Vec<Point3>>, keep_type: bool) -> EntityType {
    let mut welded: FxHashMap<[u64; 3], usize> = FxHashMap::default();
    let mut points: Vec<Point3> = Vec::new();
    let faces: Vec<Vec<usize>> = faces
        .into_iter()
        .map(|face| {
            face.into_iter()
                .map(|p| {
                    *welded.entry(p.map(f64::to_bits)).or_insert_with(|| {
                        points.push(p);
                        points.len() - 1
                    })
                })
                .collect()
        })
        .collect();
    let common = source.common().clone();
    if keep_type && matches!(source, EntityType::PolyfaceMesh(_)) && points.len() < i16::MAX as usize {
        let mut mesh = PolyfaceMesh::new();
        if let EntityType::PolyfaceMesh(src) = source {
            mesh.elevation = src.elevation;
            mesh.normal = src.normal;
        }
        mesh.common = common;
        for p in &points {
            mesh.add_vertex_xyz(p[0], p[1], p[2]);
        }
        let index = |i: usize| (i + 1) as i16;
        for face in faces {
            if face.len() == 4 {
                mesh.add_face(PolyfaceFace::quad(index(face[0]), index(face[1]), index(face[2]), index(face[3])));
            } else {
                for k in 1..face.len() - 1 {
                    mesh.add_face(PolyfaceFace::triangle(index(face[0]), index(face[k]), index(face[k + 1])));
                }
            }
        }
        return EntityType::PolyfaceMesh(Box::new(mesh));
    }
    let mut mesh = Mesh::new();
    mesh.common = common;
    for p in &points {
        mesh.add_vertex(Vector3::new(p[0], p[1], p[2]));
    }
    for face in faces {
        mesh.add_face(MeshFace::new(face));
    }
    EntityType::Mesh(Box::new(mesh))
}

/// Clip one object that carries its own geometry; `None` for one that has
/// none here (judged by its drawn points instead).
pub fn clip_entity(boundary: &ClipBoundary, keep: ClipKeep, keep_type: bool, entity: &EntityType) -> Option<ClipOutcome> {
    use crate::entities::transform::ocs_point_to_wcs;
    let normal = |n: &Vector3| (n.x, n.y, n.z);
    Some(match entity {
        EntityType::Line(line) => {
            let (inside, outside) = boundary.split_chain(&[v3(&line.start), v3(&line.end)], false);
            decide(keep, inside, outside, |run| {
                let mut piece = line.clone();
                piece.start = Vector3::new(run[0][0], run[0][1], run[0][2]);
                let end = run[run.len() - 1];
                piece.end = Vector3::new(end[0], end[1], end[2]);
                EntityType::Line(piece)
            })
        }
        EntityType::Polyline3D(polyline) => {
            if polyline.flags.spline_fit || polyline.flags.is_3d_mesh || polyline.flags.is_polyface_mesh {
                return None;
            }
            let points: Vec<Point3> = polyline.vertices.iter().map(|v| v3(&v.position)).collect();
            let (inside, outside) = boundary.split_chain(&points, polyline.flags.closed);
            decide(keep, inside, outside, |run| {
                let mut piece = polyline.clone();
                piece.flags.closed = false;
                piece.vertices = run
                    .into_iter()
                    .map(|p| Vertex3DPolyline::new(Vector3::new(p[0], p[1], p[2])))
                    .collect();
                EntityType::Polyline3D(piece)
            })
        }
        EntityType::LwPolyline(polyline) if in_plan(&polyline.normal) => {
            let points: Vec<Point3> = polyline
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y, polyline.elevation])
                .collect();
            if polyline.vertices.iter().any(|v| v.bulge != 0.0) {
                let vertices: Vec<([f64; 2], f64)> =
                    polyline.vertices.iter().map(|v| ([v.location.x, v.location.y], v.bulge)).collect();
                let (inside, outside) = boundary.split_bulged(&vertices, polyline.is_closed);
                return Some(decide(keep, inside, outside, |run| {
                    let mut piece = polyline.clone();
                    piece.is_closed = false;
                    piece.vertices = run
                        .into_iter()
                        .map(|(p, bulge)| {
                            let mut vertex = LwVertex::new(Vector2::new(p[0], p[1]));
                            vertex.bulge = bulge;
                            vertex
                        })
                        .collect();
                    EntityType::LwPolyline(piece)
                }));
            }
            let (inside, outside) = boundary.split_chain(&points, polyline.is_closed);
            decide(keep, inside, outside, |run| {
                let mut piece = polyline.clone();
                piece.is_closed = false;
                piece.vertices = run
                    .into_iter()
                    .map(|p| LwVertex::new(Vector2::new(p[0], p[1])))
                    .collect();
                EntityType::LwPolyline(piece)
            })
        }
        EntityType::Arc(arc) if in_plan(&arc.normal) => {
            let sweep = (arc.end_angle - arc.start_angle).rem_euclid(std::f64::consts::TAU);
            let sweep = if sweep <= 1e-12 { std::f64::consts::TAU } else { sweep };
            let (inside, outside) = boundary.split_arc(v3(&arc.center), arc.radius, arc.start_angle, sweep, false);
            decide(keep, inside, outside, |(a0, a1)| {
                let mut piece = arc.clone();
                piece.start_angle = a0.rem_euclid(std::f64::consts::TAU);
                piece.end_angle = a1.rem_euclid(std::f64::consts::TAU);
                EntityType::Arc(piece)
            })
        }
        EntityType::Circle(circle) if in_plan(&circle.normal) => {
            let (inside, outside) = boundary.split_arc(v3(&circle.center), circle.radius, 0.0, std::f64::consts::TAU, true);
            decide(keep, inside, outside, |(a0, a1)| {
                let mut piece = Arc::new();
                piece.common = circle.common.clone();
                piece.center = circle.center;
                piece.radius = circle.radius;
                piece.thickness = circle.thickness;
                piece.normal = circle.normal;
                piece.start_angle = a0.rem_euclid(std::f64::consts::TAU);
                piece.end_angle = a1.rem_euclid(std::f64::consts::TAU);
                EntityType::Arc(piece)
            })
        }
        EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_) => {
            let (vertices, faces) = crate::entities::mesh::mesh_polygons(entity)?;
            let (inside, outside) = boundary.split_faces(&vertices, &faces);
            // Each side's faces make one mesh.
            let one = |faces: Vec<Vec<Point3>>| if faces.is_empty() { Vec::new() } else { vec![faces] };
            decide(keep, one(inside), one(outside), |faces| mesh_piece(entity, faces, keep_type))
        }
        EntityType::Point(point) => by_point(boundary, keep, (point.location.x, point.location.y, point.location.z)),
        EntityType::Insert(insert) => by_point(boundary, keep, ocs_point_to_wcs(v3t(&insert.insert_point), normal(&insert.normal))),
        EntityType::Text(text) => by_point(boundary, keep, ocs_point_to_wcs(v3t(&text.insertion_point), normal(&text.normal))),
        EntityType::MText(text) => by_point(boundary, keep, v3t(&text.insertion_point)),
        _ => return None,
    })
}

fn v3t(p: &Vector3) -> (f64, f64, f64) {
    (p.x, p.y, p.z)
}

impl Scene {
    /// Plan clipping `handles` (every object of the current space when
    /// `None`) to `boundary`. The object `skip` (the boundary's own) and, unless
    /// `include_invisible`, invisible objects are left alone; so are objects
    /// on locked layers, which are reported.
    pub fn clip_to_boundary(
        &self,
        boundary: &ClipBoundary,
        keep: ClipKeep,
        handles: Option<&[Handle]>,
        skip: Option<Handle>,
        keep_type: bool,
        include_invisible: bool,
    ) -> Vec<ClipResult> {
        let block = self.current_layout_block_handle();
        let document = &self.session.document;
        let handles: Vec<Handle> = match handles {
            Some(handles) => handles.to_vec(),
            None => document
                .entities()
                .filter(|entity| entity.common().owner_handle == block)
                .map(|entity| entity.common().handle)
                .collect(),
        };
        // Drawn points, for objects judged whole.
        let mut drawn: Option<FxHashMap<Handle, Vec<Point3>>> = None;
        let mut results = Vec::new();
        for handle in handles {
            if Some(handle) == skip {
                continue;
            }
            let Some(entity) = document.get_entity(handle) else {
                continue;
            };
            if matches!(entity, EntityType::Viewport(_) | EntityType::Block(_) | EntityType::BlockEnd(_)) {
                continue;
            }
            if entity.common().invisible && !include_invisible {
                continue;
            }
            let kind = crate::entities::names::dxf_name(entity);
            if self.is_layer_locked(handle) {
                results.push(ClipResult { handle, kind, outcome: ClipOutcome::Failed("on a locked layer".into()) });
                continue;
            }
            let outcome = clip_entity(boundary, keep, keep_type, entity)
                .or_else(|| self.clip_body(boundary, keep, handle, entity))
                .unwrap_or_else(|| {
                let drawn = drawn.get_or_insert_with(|| self.drawn_points(block));
                let points = drawn.get(&handle).map(Vec::as_slice).unwrap_or(&[]);
                let inside = points.iter().filter(|p| boundary.contains([p[0], p[1]])).count();
                if points.is_empty() {
                    ClipOutcome::Unchanged
                } else if inside == points.len() || inside == 0 {
                    by_point(boundary, keep, (points[0][0], points[0][1], points[0][2]))
                } else {
                    ClipOutcome::Failed(format!("crosses the boundary; a {kind} is not cut"))
                }
            });
            results.push(ClipResult { handle, kind, outcome });
        }
        results
    }

    /// A solid, surface or region cut with the kernel: inside, by each
    /// edge's inward plane in turn; outside, as the pieces beyond one edge
    /// and inside the edges before it. `None` for other objects.
    fn clip_body(&self, boundary: &ClipBoundary, keep: ClipKeep, handle: Handle, entity: &EntityType) -> Option<ClipOutcome> {
        if !matches!(entity, EntityType::Solid3D(_) | EntityType::Body(_) | EntityType::Surface(_) | EntityType::Region(_)) {
            return None;
        }
        let body = self.section_source_body(handle)?;
        let failed = || ClipOutcome::Failed("the kernel could not cut it".into());
        let Some(planes) = boundary.inward_planes() else {
            if !matches!(entity, EntityType::Solid3D(_) | EntityType::Body(_)) {
                return Some(ClipOutcome::Failed("a surface or region is cut only by a convex boundary".into()));
            }
            let Some((inside, outside)) = boundary.prism_parts(&body, keep) else {
                return Some(failed());
            };
            return Some(body_outcome(&body, keep, inside, outside.into_iter().collect()));
        };
        let flip = |plane: &ocs_geom::space::Plane| {
            let normal = plane.normal()?;
            ocs_geom::space::Plane::orthonormal(plane.origin, plane.x_axis, normal.map(|v| -v))
        };
        // What lies on the inner side of every plane in `inner`, then the
        // outer side of `outer`.
        let keep_part = |inner: &[ocs_geom::space::Plane], outer: Option<&ocs_geom::space::Plane>| {
            let mut current = body.as_ref().clone();
            for plane in inner.iter().cloned().map(Some).chain(outer.map(flip)) {
                match super::keep_section_positive(&current, plane.ok_or(())?)? {
                    Some(next) => current = next,
                    None => return Ok(None),
                }
            }
            Ok::<_, ()>(Some(current))
        };
        let Ok(inside) = keep_part(&planes, None) else {
            return Some(failed());
        };
        let mut outside = Vec::new();
        if keep != ClipKeep::Inside {
            for edge in 0..planes.len() {
                match keep_part(&planes[..edge], Some(&planes[edge])) {
                    Ok(Some(piece)) => outside.push(piece),
                    Ok(None) => {}
                    Err(()) => return Some(failed()),
                }
            }
        }
        Some(body_outcome(&body, keep, inside, outside))
    }

    /// Every drawn point of every object in the space, from its wires and
    /// the corners of its shaded mesh's box.
    pub fn drawn_points(&self, block: Handle) -> FxHashMap<Handle, Vec<Point3>> {
        let mut points: FxHashMap<Handle, Vec<Point3>> = FxHashMap::default();
        let wires = self.wires_for_block_culled(block, None, None, None, None, None, true, None, None);
        for wire in &wires {
            let Some(handle) = Self::handle_from_wire_name(&wire.name) else {
                continue;
            };
            let entry = points.entry(handle).or_default();
            for (index, &[x, y, z]) in wire.points.iter().enumerate() {
                let [lx, ly, lz] = wire.points_low.get(index).unwrap_or([0.0; 3]);
                let point = DVec3::new(
                    f64::from(x) + f64::from(lx),
                    f64::from(y) + f64::from(ly),
                    f64::from(z) + f64::from(lz),
                );
                if point.is_finite() {
                    entry.push(point.to_array());
                }
            }
        }
        for set in self.interaction_meshes_arc().iter() {
            let (Some(handle), Some(aabb)) = (set.entity_handle(), super::mesh_interaction_aabb(set)) else {
                continue;
            };
            let entry = points.entry(handle).or_default();
            for corner in 0..8 {
                entry.push([
                    aabb[if corner & 1 == 0 { 0 } else { 3 }],
                    aabb[if corner & 2 == 0 { 1 } else { 4 }],
                    aabb[if corner & 4 == 0 { 2 } else { 5 }],
                ]);
            }
        }
        points
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> ClipBoundary {
        ClipBoundary::rectangle([0.0, 0.0], [10.0, 10.0]).unwrap()
    }

    #[test]
    fn a_line_across_is_cut_with_z_interpolated() {
        let mut line = document::entities::Line::new();
        line.start = Vector3::new(-10.0, 5.0, 0.0);
        line.end = Vector3::new(10.0, 5.0, 20.0);
        let Some(ClipOutcome::Cut(pieces)) =
            clip_entity(&square(), ClipKeep::Inside, false, &EntityType::Line(line))
        else {
            panic!("not cut");
        };
        let EntityType::Line(piece) = &pieces[0] else { panic!() };
        assert_eq!(v3(&piece.start), [0.0, 5.0, 10.0]);
        assert_eq!(v3(&piece.end), [10.0, 5.0, 20.0]);
    }

    /// An L-shaped boundary is not convex: a box across its notch is cut
    /// by the prism over it, 3/4 of the box inside and 1/4 outside.
    #[test]
    fn a_solid_in_a_non_convex_boundary_is_cut_by_its_prism() {
        let boundary =
            ClipBoundary::new(vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [10.0, 10.0], [10.0, 20.0], [0.0, 20.0]]).unwrap();
        assert!(boundary.inward_planes().is_none());
        let body = ocs_solid::model::make_box([5.0, 5.0, 0.0], [10.0, 10.0, 3.0]).unwrap();
        let (Some(inside), Some(outside)) = boundary.prism_parts(&body, ClipKeep::Both).unwrap() else {
            panic!("both parts")
        };
        let volume = |b: &ocs_solid::model::Brep| ocs_solid::model::volume(b).unwrap();
        assert!((volume(&inside) - 225.0).abs() < 1e-3, "{}", volume(&inside));
        assert!((volume(&outside) - 75.0).abs() < 1e-3, "{}", volume(&outside));
    }

    /// A half circle from (0,5) down through (10,-5) to (20,5) is cut at
    /// its bottom: the part inside x <= 10 keeps a quarter's bulge.
    #[test]
    fn a_polyline_arc_across_is_cut_into_a_shorter_arc() {
        let boundary = ClipBoundary::rectangle([-5.0, -20.0], [10.0, 20.0]).unwrap();
        let mut polyline = document::entities::LwPolyline::new();
        let mut first = LwVertex::new(Vector2::new(0.0, 5.0));
        first.bulge = 1.0;
        polyline.vertices = vec![first, LwVertex::new(Vector2::new(20.0, 5.0))];
        let entity = EntityType::LwPolyline(polyline);
        let Some(ClipOutcome::Cut(pieces)) = clip_entity(&boundary, ClipKeep::Inside, false, &entity) else {
            panic!("not cut");
        };
        let [EntityType::LwPolyline(piece)] = &pieces[..] else { panic!("one piece: {pieces:?}") };
        let v = &piece.vertices;
        assert_eq!(v.len(), 2);
        assert!((v[0].location.x, v[0].location.y) == (0.0, 5.0));
        assert!((v[0].bulge - (std::f64::consts::PI / 8.0).tan()).abs() < 1e-9, "{}", v[0].bulge);
        assert!((v[1].location.x - 10.0).abs() < 1e-9 && (v[1].location.y + 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_polyline_leaving_and_reentering_gives_two_pieces() {
        let mut polyline = document::entities::Polyline3D::new();
        for p in [[2.0, 2.0], [20.0, 2.0], [20.0, 8.0], [2.0, 8.0]] {
            polyline.add_vertex(Vector3::new(p[0], p[1], 0.0));
        }
        let entity = EntityType::Polyline3D(Box::new(polyline));
        let Some(ClipOutcome::Cut(pieces)) = clip_entity(&square(), ClipKeep::Inside, false, &entity) else {
            panic!("not cut");
        };
        assert_eq!(pieces.len(), 2);
        let Some(ClipOutcome::Cut(both)) = clip_entity(&square(), ClipKeep::Both, false, &entity) else {
            panic!("not cut");
        };
        assert_eq!(both.len(), 3);
    }

    #[test]
    fn a_circle_across_a_corner_keeps_its_inner_arc() {
        let mut circle = document::entities::Circle::new();
        circle.center = Vector3::new(0.0, 0.0, 0.0);
        circle.radius = 5.0;
        let Some(ClipOutcome::Cut(pieces)) =
            clip_entity(&square(), ClipKeep::Inside, false, &EntityType::Circle(circle))
        else {
            panic!("not cut");
        };
        let [EntityType::Arc(arc)] = pieces.as_slice() else { panic!("{pieces:?}") };
        assert!(arc.start_angle.abs() < 1e-9);
        assert!((arc.end_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }

    #[test]
    fn a_mesh_face_across_is_split_and_points_go_by_position() {
        let mut mesh = Mesh::new();
        for p in [[5.0, 5.0], [15.0, 5.0], [15.0, 8.0], [5.0, 8.0]] {
            mesh.add_vertex(Vector3::new(p[0], p[1], 1.0));
        }
        mesh.add_face(MeshFace::new(vec![0, 1, 2, 3]));
        let Some(ClipOutcome::Cut(pieces)) =
            clip_entity(&square(), ClipKeep::Inside, false, &EntityType::Mesh(Box::new(mesh)))
        else {
            panic!("not cut");
        };
        let EntityType::Mesh(piece) = &pieces[0] else { panic!() };
        assert!(piece.vertices.iter().all(|v| v.x <= 10.0 + 1e-9));
        let mut point = document::entities::Point::new();
        point.location = Vector3::new(20.0, 0.0, 0.0);
        assert!(matches!(
            clip_entity(&square(), ClipKeep::Inside, false, &EntityType::Point(point)),
            Some(ClipOutcome::Erase)
        ));
    }
}
