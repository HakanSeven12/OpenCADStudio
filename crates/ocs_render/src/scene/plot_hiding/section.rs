//! What a section or an elevation shows of bodies, as the lines of a picture:
//! where its plane cuts them, and the edges seen behind it.

use super::super::project::{mesh_set_edges, EdgelessMesh};
use super::{faces_of_mesh, filled, Face, Hiding, Sight};
use crate::scene::model::mesh_model::MeshLodSet;
use crate::scene::{view, Scene};
use document::Handle;
use glam::{DVec2, DVec3};
use ocs_geom::geom2d::{joined_areas, signed_area};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

/// Where a picture is taken from: the point that is its origin, and what
/// runs right and up in it. It looks away from `right` × `up`.
#[derive(Clone, Copy, Debug)]
pub struct PictureFrame {
    pub origin: DVec3,
    pub right: DVec3,
    pub up: DVec3,
}

impl PictureFrame {
    /// Right, up, and towards the eye.
    fn place(&self, p: DVec3) -> DVec3 {
        let from = p - self.origin;
        DVec3::new(from.dot(self.right), from.dot(self.up), from.dot(self.right.cross(self.up)))
    }

    pub fn point_at(&self, p: DVec3) -> DVec3 {
        self.origin + self.right * p.x + self.up * p.y + self.right.cross(self.up) * p.z
    }
}

/// What a straight piece of a section line shows: between the distances `x`
/// along the picture, from the depths `near` at these to the depth `far`, and
/// over the heights `up`. Depths grow away from the eye.
#[derive(Clone, Copy, Debug)]
pub struct Slab {
    pub x: [f64; 2],
    pub near: [f64; 2],
    pub far: f64,
    pub up: [f64; 2],
}

/// A side of a slab: the points with `inward · p >= from` are in it.
#[derive(Clone, Copy)]
struct Wall {
    inward: DVec3,
    from: f64,
}

impl Wall {
    fn depth(&self, p: DVec3) -> f64 {
        self.inward.dot(p) - self.from
    }
}

impl Slab {
    /// Its plane, then its other sides.
    fn walls(&self) -> [Wall; 6] {
        let [x0, x1] = self.x;
        let (a, b) = (DVec2::new(x0, -self.near[0]), DVec2::new(x1, -self.near[1]));
        // Away from the eye, which is at the positive end of the third axis.
        let n = (b - a).normalize_or(DVec2::X).perp() * -1.0;
        let wall = |inward: DVec3, at: f64| Wall { inward, from: at };
        [
            wall(DVec3::new(n.x, 0.0, n.y), n.dot(a)),
            wall(DVec3::X, x0),
            wall(DVec3::NEG_X, -x1),
            wall(DVec3::Y, self.up[0]),
            wall(DVec3::NEG_Y, -self.up[1]),
            wall(DVec3::Z, -self.far),
        ]
    }
}

/// A line of a picture, in the coordinates of its frame.
#[derive(Clone, Copy, Debug)]
pub struct PictureLine {
    pub ends: [DVec2; 2],
    /// Whether it bounds what the plane cuts.
    pub cut: bool,
    pub of: Handle,
}

/// The faces and edges of an object in the coordinates of a picture.
struct Seen {
    of: Handle,
    faces: Vec<Face>,
    edges: Vec<([DVec3; 2], Option<[DVec3; 3]>)>,
}

fn seen(set: &MeshLodSet, frame: &PictureFrame) -> Option<Seen> {
    let mut faces = Vec::new();
    faces_of_mesh(set, &mut faces);
    for face in &mut faces {
        face.corners = face.corners.map(|corner| frame.place(corner));
    }
    faces.retain(|face| face.corners.iter().all(|corner| corner.is_finite()));
    let mut edges = Vec::new();
    let eye = frame.right.cross(frame.up).to_array();
    mesh_set_edges(set, eye, EdgelessMesh::Features { eye: None }, false, |a, b, through| {
        let place = |p: [f64; 3]| frame.place(p.into());
        edges.push(([place(a), place(b)], through.map(|face| face.map(place))));
    });
    Some(Seen { of: set.entity_handle()?, faces, edges })
}

/// What `walls` leave of a flat convex face.
fn cut_face(corners: &[DVec3], walls: &[Wall]) -> Vec<DVec3> {
    let mut face = corners.to_vec();
    for wall in walls {
        let mut left = Vec::with_capacity(face.len() + 1);
        for (i, at) in face.iter().enumerate() {
            let next = face[(i + 1) % face.len()];
            let (start, end) = (wall.depth(*at), wall.depth(next));
            if start >= 0.0 {
                left.push(*at);
            }
            if (start >= 0.0) != (end >= 0.0) {
                left.push(at.lerp(next, start / (start - end)));
            }
        }
        face = left;
    }
    face
}

/// What `walls` leave of a line.
fn cut_line([a, b]: [DVec3; 2], walls: &[Wall], slack: f64) -> Option<[DVec3; 2]> {
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for wall in walls {
        // What lies on a side is in.
        let (start, end) = (wall.depth(a) + slack, wall.depth(b) + slack);
        match (start >= 0.0, end >= 0.0) {
            (true, true) => {}
            (false, false) => return None,
            (true, false) => to = to.min(start / (start - end)),
            (false, true) => from = from.max(start / (start - end)),
        }
    }
    (to > from).then(|| [a.lerp(b, from), a.lerp(b, to)])
}

/// Where `plane` cuts `faces`: a line for each face, with what the face
/// bounds on its left as the eye sees it.
fn cut_by_plane<'a>(faces: impl Iterator<Item = &'a Face>, plane: &Wall) -> Vec<[DVec3; 2]> {
    let mut lines = Vec::new();
    for face in faces {
        let depths = face.corners.map(|corner| plane.depth(corner));
        let mut ends = Vec::with_capacity(2);
        for i in 0..3 {
            let next = (i + 1) % 3;
            // A corner on the plane counts as beyond it.
            if (depths[i] >= 0.0) != (depths[next] >= 0.0) {
                // From one end whichever way the face runs: two that share the
                // edge find the same point.
                let (i, next) = if depths[i] >= 0.0 { (i, next) } else { (next, i) };
                let share = depths[i] / (depths[i] - depths[next]);
                ends.push(face.corners[i].lerp(face.corners[next], share));
            }
        }
        let [a, b] = ends[..] else { continue };
        let [p, q, r] = face.corners;
        let along = plane.inward.cross((q - p).cross(r - p));
        lines.push(if (b - a).dot(along) >= 0.0 { [a, b] } else { [b, a] });
    }
    lines
}

/// The rings `lines` close, each wound as most of its lines run, and the
/// lines that close none. Ends nearer than `near` are one.
fn rings(lines: &[[DVec2; 2]], near: f64) -> (Vec<Vec<[f64; 2]>>, Vec<[DVec2; 2]>) {
    let mut points: Vec<DVec2> = Vec::new();
    let mut cells: FxHashMap<[i64; 2], Vec<usize>> = FxHashMap::default();
    let mut index = |p: DVec2| -> usize {
        let cell = (p / near).floor().as_i64vec2();
        for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
            let known = cells.get(&[cell.x + dx, cell.y + dy]).into_iter().flatten();
            if let Some(known) = known.copied().find(|known| points[*known].distance(p) <= near) {
                return known;
            }
        }
        points.push(p);
        cells.entry([cell.x, cell.y]).or_default().push(points.len() - 1);
        points.len() - 1
    };
    let sides: Vec<[usize; 2]> = lines.iter().map(|ends| ends.map(&mut index)).filter(|[a, b]| a != b).collect();
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    for (side, ends) in sides.iter().enumerate() {
        ends.iter().for_each(|end| at[*end].push(side));
    }
    let mut used = vec![false; sides.len()];
    let (mut closed, mut open) = (Vec::new(), Vec::new());
    for first in 0..sides.len() {
        if used[first] {
            continue;
        }
        used[first] = true;
        let [start, mut end] = sides[first];
        let (mut ring, mut votes) = (vec![start, end], 1_i64);
        while end != start {
            // On along a line that runs on from here, before one that runs here.
            let free = |side: &&usize| !used[**side];
            let onward = at[end].iter().filter(free).find(|side| sides[**side][0] == end);
            let Some(&side) = onward.or_else(|| at[end].iter().find(free)) else { break };
            used[side] = true;
            let ahead = sides[side][0] == end;
            votes += if ahead { 1 } else { -1 };
            end = sides[side][usize::from(ahead)];
            ring.push(end);
        }
        let place = |i: &usize| points[*i];
        if end == start && ring.len() > 3 {
            ring.pop();
            if votes < 0 {
                ring.reverse();
            }
            closed.push(ring.iter().map(|i| place(i).to_array()).collect());
        } else {
            open.extend(ring.windows(2).map(|ends| [place(&ends[0]), place(&ends[1])]));
        }
    }
    (closed, open)
}

/// The areas `plane` cuts out of an object, flat on it seen from the eye, and
/// the lines where it cuts faces that enclose nothing.
fn cut_areas(of: &Seen, plane: &Wall) -> (Vec<Vec<[f64; 2]>>, Vec<[DVec2; 2]>) {
    let lines = cut_by_plane(of.faces.iter(), plane);
    let flat: Vec<[DVec2; 2]> = lines.iter().map(|ends| ends.map(|end| end.truncate())).collect();
    let size = flat.iter().flatten().fold(0.0, |far: f64, p| far.max(p.abs().max_element()));
    let (closed, open) = rings(&flat, 1e-7 * size.max(1e-6));
    (joined_areas(&closed), open)
}

/// The sides of a ring, those that run on straight as one.
fn sides(ring: &[[f64; 2]]) -> Vec<[DVec2; 2]> {
    let ring = straightened(ring);
    (0..ring.len()).map(|i| [ring[i], ring[(i + 1) % ring.len()]]).collect()
}

/// A ring without the corners where it runs straight on.
fn straightened(ring: &[[f64; 2]]) -> Vec<DVec2> {
    let n = ring.len();
    let at = |i: usize| DVec2::from(ring[i % n]);
    let turns = |i: &usize| {
        let (before, after) = (at(*i) - at(i + n - 1), at(i + 1) - at(*i));
        before.perp_dot(after).abs() > 1e-7 * before.length() * after.length() || before.dot(after) < 0.0
    };
    (0..n).filter(turns).map(at).collect()
}

fn slab_lines(all: &[Seen], slab: &Slab, lines: &mut Vec<PictureLine>) {
    let walls = slab.walls();
    let (plane, others) = (walls[0], &walls[1..]);
    let bounded: Vec<Wall> = walls.iter().copied().filter(|wall| wall.from.is_finite()).collect();
    let mut faces: Vec<Face> = Vec::new();
    for object in all {
        for face in &object.faces {
            let left = cut_face(&face.corners, &bounded);
            for i in 2..left.len() {
                faces.push(Face { corners: [left[0], left[i - 1], left[i]], ..*face });
            }
        }
        if !plane.from.is_finite() {
            continue;
        }
        let (areas, open) = cut_areas(object, &plane);
        // What the plane cuts is closed there: nothing in it shows.
        let depth = |p: DVec2| (plane.from - plane.inward.truncate().dot(p)) / plane.inward.z;
        let on_plane = |p: DVec2| p.extend(depth(p));
        for triangle in filled(&areas).as_chunks::<3>().0 {
            let corners = triangle.map(|p| on_plane(p.into()));
            let left = cut_face(&corners, others);
            for i in 2..left.len() {
                faces.push(Face { corners: [left[0], left[i - 1], left[i]], stray: 0.0, loose: false });
            }
        }
        let outline = areas.iter().flat_map(|ring| sides(ring)).chain(open);
        let within: Vec<Wall> = others.iter().copied().filter(|wall| wall.from.is_finite()).collect();
        lines.extend(outline.filter_map(|ends| {
            let ends = cut_line(ends.map(on_plane), &within, 0.0)?.map(|end| end.truncate());
            Some(PictureLine { ends, cut: true, of: object.of })
        }));
    }
    let Some(hiding) = Hiding::of(Sight::along([0.0, 0.0, 1.0]), &faces) else {
        return;
    };
    for object in all {
        for (edge, through) in &object.edges {
            let size = edge.iter().fold(0.0, |far: f64, p| far.max(p.abs().max_element()));
            let Some([a, b]) = cut_line(*edge, &bounded, 1e-9 * size) else { continue };
            let mut parts = Vec::new();
            hiding.edge_parts(a.to_array(), b.to_array(), through.map(|face| face.map(|p| p.to_array())), &mut parts);
            lines.extend(parts.as_chunks::<3>().0.iter().map(|[a, b, _]| PictureLine {
                ends: [a, b].map(|p| DVec3::from(*p).truncate()),
                cut: false,
                of: object.of,
            }));
        }
    }
}

/// `lines` without those that are points, and each once; a cut covers an edge.
fn each_once(mut lines: Vec<PictureLine>) -> Vec<PictureLine> {
    let size = lines.iter().flat_map(|line| line.ends).fold(0.0, |far: f64, p| far.max(p.abs().max_element()));
    let grid = 1e-6 * size.max(1e-6);
    lines.sort_by_key(|line| !line.cut);
    let mut known = FxHashSet::default();
    lines.retain(|line| {
        let [a, b] = line.ends.map(|end| (end / grid).round().as_i64vec2().to_array());
        a != b && known.insert((a.min(b), a.max(b)))
    });
    lines
}

impl Scene {
    /// The bodies of `objects` that are in sight.
    fn bodies_of(&self, objects: &[Handle]) -> Vec<Arc<MeshLodSet>> {
        let wanted: FxHashSet<Handle> = objects.iter().copied().collect();
        // Any camera that does not look at the plan gives walls their bodies.
        let camera = view::camera::Camera { projection: view::camera::Projection::Perspective, ..Default::default() };
        let all = self.with_arch_bodies(self.meshes_arc(), &camera, Handle::NULL, &Default::default());
        all.iter().filter(|set| set.entity_handle().is_some_and(|of| wanted.contains(&of))).cloned().collect()
    }

    fn seen_of(&self, objects: &[Handle], frame: &PictureFrame) -> Vec<Seen> {
        self.bodies_of(objects).iter().filter_map(|set| seen(set, frame)).collect()
    }

    /// The lines of the picture `frame` takes of `objects`, without what their
    /// faces hide: what `slabs` show, or all of them when there are none.
    pub fn picture_lines(&self, objects: &[Handle], frame: &PictureFrame, slabs: &[Slab]) -> Vec<PictureLine> {
        let all = self.seen_of(objects, frame);
        let mut lines = Vec::new();
        let (none, every) = ([f64::NEG_INFINITY; 2], [f64::NEG_INFINITY, f64::INFINITY]);
        let whole = [Slab { x: every, near: none, far: f64::INFINITY, up: every }];
        for slab in if slabs.is_empty() { &whole } else { slabs } {
            slab_lines(&all, slab, &mut lines);
        }
        each_once(lines)
    }

    /// The outlines of what the plane of `frame` cuts out of each of `objects`.
    pub fn slice_outlines(&self, objects: &[Handle], frame: &PictureFrame) -> Vec<(Handle, Vec<DVec2>)> {
        let plane = Wall { inward: DVec3::NEG_Z, from: 0.0 };
        let mut outlines = Vec::new();
        for object in self.seen_of(objects, frame) {
            let (areas, _) = cut_areas(&object, &plane);
            let rings = areas.iter().filter(|ring| signed_area(ring).abs() > 0.0).map(|ring| straightened(ring));
            outlines.extend(rings.filter(|ring| ring.len() > 2).map(|ring| (object.of, ring)));
        }
        outlines
    }
}
