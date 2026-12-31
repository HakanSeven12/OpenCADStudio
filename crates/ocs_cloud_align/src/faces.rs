//! Faces a cloud is measured against: triangles that each have a front side.
//!
//! Nothing here knows where the faces come from. The triangles of a surface
//! look up ([`Faces::upward`]); those of a body look out of it, by the order of
//! their corners ([`Faces::new`]).

use std::collections::HashMap;

use crate::math::Vec3;
use crate::solid::Solid;

/// A place on the faces, seen from a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// How far the point is, never negative.
    pub distance: f64,
    /// The point is on the front side.
    pub in_front: bool,
    /// The place is on the rim of the faces (their outer edge or that of a
    /// hole) and the point is not square over it: it lies past the rim, and
    /// its distance is not one to the faces.
    pub beside: bool,
    /// The object the place is on; 0 for the faces of a surface.
    pub object: u32,
}

/// What a face of a body belongs to.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Owner {
    pub object: u32,
    /// The body has an inside.
    pub closed: bool,
}

impl Place {
    /// The distance, positive on the front side.
    pub fn signed(&self) -> f64 {
        if self.in_front { self.distance } else { -self.distance }
    }
}

/// Which faces count: those that look the way a direction does.
#[derive(Clone, Copy, Debug)]
pub struct Facing {
    pub direction: Vec3,
    /// The cosine of the greatest angle between the direction and the normal
    /// of a face.
    pub least_cos: f64,
    /// The direction is only a line: a face that looks the opposite way counts
    /// too.
    pub either_side: bool,
}

impl Facing {
    fn takes(&self, normal: Vec3) -> bool {
        let cos = self.direction.dot(normal);
        (if self.either_side { cos.abs() } else { cos }) >= self.least_cos
    }
}

/// A point this far beside the edge of the faces, in the unit of the points,
/// still is square over it: a bound on rounding, not a tolerance of the work.
const ON_EDGE: f64 = 1e-7;

/// How far outside a triangle, as a share of it, a line still hits it, so that
/// none slips through between two triangles. A bound on rounding.
const SEAM: f64 = 1e-9;

/// The most faces of a leaf of the search tree.
const LEAF: usize = 4;

/// How far from an edge of a body it is looked at which side of it a point is
/// on.
const STEP: f64 = 1e-5;

struct Face {
    corners: [Vec3; 3],
    normal: Vec3,
    /// Its edges, each from a corner to the next one.
    edges: [u32; 3],
    /// Its corners among all corners.
    vertices: [u32; 3],
    owner: Owner,
}

/// The normals of the faces that meet at an edge or a corner, added up. Which
/// side of it a point is on is told by this sum: a single face would tell it
/// wrongly at a sharp edge.
#[derive(Clone, Copy, Default)]
struct Meeting {
    normal: Vec3,
    /// How many faces meet at an edge.
    faces: u32,
    /// The faces end here.
    open: bool,
}

#[derive(Clone, Copy)]
struct Node {
    low: Vec3,
    high: Vec3,
    /// The first face of a leaf; the right child else. The left child of a
    /// node follows it.
    at: u32,
    /// The faces of a leaf; 0 for a node with children.
    count: u32,
}

/// Which part of a triangle a place is on.
#[derive(Clone, Copy)]
enum Part {
    Inside,
    Edge(usize),
    Corner(usize),
}

/// Triangles with a front side, made ready to be measured against. The
/// coordinates are kept round an origin, so that the numbers stay small.
pub struct Faces {
    origin: Vec3,
    faces: Vec<Face>,
    edges: Vec<Meeting>,
    corners: Vec<Meeting>,
    nodes: Vec<Node>,
    /// The bodies the faces are of; none for a surface.
    solid: Option<Solid>,
    /// Where the bodies' own coordinates have their nought.
    solid_at: Vec3,
}

fn low(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z))
}

fn high(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z))
}

impl Faces {
    /// Triangles whose corners run anticlockwise as seen from the front.
    pub fn new(triangles: &[[Vec3; 3]]) -> Faces {
        Faces::build(triangles, None, false)
    }

    /// Triangles of a surface: the front is the upper side, whichever way the
    /// corners run.
    pub fn upward(triangles: &[[Vec3; 3]]) -> Faces {
        Faces::build(triangles, None, true)
    }

    /// Faces of bodies, one owner for each; they and the bodies are round
    /// `origin`. Their rim is an edge like any other: past it the distance is
    /// to the edge.
    pub(crate) fn of_bodies(triangles: &[[Vec3; 3]], owners: &[Owner], solid: Solid, origin: Vec3) -> Faces {
        let made = Faces::build(triangles, Some(owners), false);
        Faces { solid: Some(solid), solid_at: made.origin, origin: made.origin + origin, ..made }
    }

    /// The faces are of objects, and a place says of which.
    pub fn has_objects(&self) -> bool {
        self.solid.is_some()
    }

    fn build(triangles: &[[Vec3; 3]], owners: Option<&[Owner]>, upward: bool) -> Faces {
        let finite = |t: &&[Vec3; 3]| t.iter().all(|p| p.is_finite());
        let origin = triangles.iter().find(finite).map_or(Vec3::ZERO, |t| t[0]);
        let mut numbers: HashMap<[u64; 3], u32> = HashMap::new();
        let mut pairs: HashMap<(u32, u32), u32> = HashMap::new();
        let (mut edges, mut corners): (Vec<Meeting>, Vec<Meeting>) = (Vec::new(), Vec::new());
        let mut faces = Vec::with_capacity(triangles.len());
        for (k, t) in triangles.iter().enumerate().filter(|(_, t)| finite(t)) {
            let owner = owners.map_or(Owner::default(), |all| all[k]);
            let mut c = t.map(|p| p - origin);
            let mut normal = (c[1] - c[0]).cross(c[2] - c[0]);
            if upward && normal.z < 0.0 {
                c.swap(1, 2);
                normal = -normal;
            }
            let size = normal.norm();
            let widest = (0..3).map(|k| (c[(k + 1) % 3] - c[k]).norm2()).fold(0.0, f64::max);
            // three corners on one line have no front: they only join their
            // neighbours
            let flat = size <= widest * 1e-14;
            let normal = if flat { Vec3::ZERO } else { normal / size };
            let vertices = c.map(|p| {
                // 0 and -0 are one place
                let key = [p.x + 0.0, p.y + 0.0, p.z + 0.0].map(f64::to_bits);
                *numbers.entry(key).or_insert_with(|| {
                    corners.push(Meeting::default());
                    corners.len() as u32 - 1
                })
            });
            let mut around = [0; 3];
            for k in 0..3 {
                let (a, b) = (vertices[k], vertices[(k + 1) % 3]);
                around[k] = *pairs.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    edges.push(Meeting::default());
                    edges.len() as u32 - 1
                });
                let edge = &mut edges[around[k] as usize];
                edge.normal += normal;
                edge.faces += 1;
                if !flat {
                    let (to, back) = (c[(k + 1) % 3] - c[k], c[(k + 2) % 3] - c[k]);
                    let angle = to.cross(back).norm().atan2(to.dot(back));
                    corners[a as usize].normal += normal * angle;
                }
            }
            if !flat {
                faces.push(Face { corners: c, normal, edges: around, vertices, owner });
            }
        }
        for ((a, b), k) in &pairs {
            if edges[*k as usize].faces == 1 {
                edges[*k as usize].open = true;
                corners[*a as usize].open = true;
                corners[*b as usize].open = true;
            }
        }
        let mut nodes = Vec::new();
        if !faces.is_empty() {
            split(&mut faces, 0, &mut nodes);
        }
        Faces { origin, faces, edges, corners, nodes, solid: None, solid_at: Vec3::ZERO }
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// The nearest place no farther than `most`, among the faces that count.
    pub fn nearest(&self, point: Vec3, most: f64, facing: Option<&Facing>) -> Option<Place> {
        let p = point - self.origin;
        let mut best = most * most;
        let mut found: Option<(usize, Part, Vec3)> = None;
        let gap = |n: &Node| {
            let near = high(n.low, low(p, n.high));
            (p - near).norm2()
        };
        self.walk(gap, |k, best| {
            let face = &self.faces[k];
            if facing.is_some_and(|f| !f.takes(face.normal)) {
                return;
            }
            let (part, at) = closest(p, &face.corners);
            let d2 = (p - at).norm2();
            // the inside of a face wins over the edge of its neighbour
            let better = d2 < *best
                || (d2 == *best
                    && match found {
                        None => true,
                        // the same face of two objects is that of the first
                        Some((other, ..)) if self.faces[other].owner.object != face.owner.object => face.owner.object < self.faces[other].owner.object,
                        Some(_) => matches!(part, Part::Inside),
                    });
            if better {
                *best = d2;
                found = Some((k, part, at));
            }
        }, &mut best);
        let (k, part, at) = found?;
        let face = &self.faces[k];
        let away = p - at;
        let meeting = match part {
            Part::Inside => None,
            Part::Edge(e) => Some(&self.edges[face.edges[e] as usize]),
            Part::Corner(c) => Some(&self.corners[face.vertices[c] as usize]),
        };
        let square = away.dot(face.normal);
        let (distance, side) = match meeting {
            None => (square.abs(), square),
            Some(m) => (away.norm(), away.dot(m.normal)),
        };
        let Some(solid) = &self.solid else {
            let beside = meeting.is_some_and(|m| m.open) && (away - face.normal * square).norm() > ON_EDGE;
            return Some(Place { distance, in_front: side >= 0.0, beside, object: 0 });
        };
        // At an edge the faces that meet there may be of several bodies: the
        // material itself says whether the way to the point starts in it.
        let in_front = if meeting.is_some() && face.owner.closed && distance > 0.0 {
            solid.around(self.solid_at + at + away * (STEP / distance).min(0.5)) <= 0
        } else {
            side >= 0.0
        };
        Some(Place { distance, in_front, beside: false, object: face.owner.object })
    }

    /// The nearest place on the line through `point` along `direction` (of
    /// length 1), either way.
    pub fn along(&self, point: Vec3, direction: Vec3, facing: Option<&Facing>) -> Option<Place> {
        let p = point - self.origin;
        let inverse = [direction.x, direction.y, direction.z].map(|d| 1.0 / d);
        let mut best = f64::INFINITY;
        let mut found: Option<(usize, f64)> = None;
        let from = [p.x, p.y, p.z];
        let gap = |n: &Node| {
            let (lows, highs) = ([n.low.x, n.low.y, n.low.z], [n.high.x, n.high.y, n.high.z]);
            let (mut enter, mut leave) = (f64::NEG_INFINITY, f64::INFINITY);
            for k in 0..3 {
                if inverse[k].is_infinite() {
                    if from[k] < lows[k] - ON_EDGE || from[k] > highs[k] + ON_EDGE {
                        return f64::INFINITY;
                    }
                    continue;
                }
                let (a, b) = ((lows[k] - from[k]) * inverse[k], (highs[k] - from[k]) * inverse[k]);
                enter = enter.max(a.min(b));
                leave = leave.min(a.max(b));
            }
            // a box as thin as a level face must not be lost to rounding
            if enter > leave + ON_EDGE {
                return f64::INFINITY;
            }
            let nearest = if enter > 0.0 { enter } else if leave < 0.0 { -leave } else { 0.0 };
            nearest * nearest
        };
        self.walk(gap, |k, best| {
            let face = &self.faces[k];
            if facing.is_some_and(|f| !f.takes(face.normal)) {
                return;
            }
            let Some(t) = crossing(p, direction, &face.corners) else { return };
            if t * t < *best {
                *best = t * t;
                found = Some((k, t));
            }
        }, &mut best);
        let (k, t) = found?;
        let in_front = -t * direction.dot(self.faces[k].normal) >= 0.0;
        Some(Place { distance: t.abs(), in_front, beside: false, object: self.faces[k].owner.object })
    }

    /// Looks at the faces of every box whose `gap` (a squared distance) is no
    /// more than `best`, the nearer box first.
    fn walk(&self, gap: impl Fn(&Node) -> f64, mut look: impl FnMut(usize, &mut f64), best: &mut f64) {
        if self.nodes.is_empty() {
            return;
        }
        // Halving 2^32 faces takes 32 steps, and each leaves one box waiting.
        let mut waiting = [(0u32, 0.0f64); 64];
        let mut count = 1;
        waiting[0] = (0, gap(&self.nodes[0]));
        while count > 0 {
            count -= 1;
            let (at, away) = waiting[count];
            if away > *best || away == f64::INFINITY {
                continue;
            }
            let node = &self.nodes[at as usize];
            if node.count > 0 {
                (node.at..node.at + node.count).for_each(|k| look(k as usize, best));
                continue;
            }
            let (left, right) = (at + 1, node.at);
            let mut two = [(left, gap(&self.nodes[left as usize])), (right, gap(&self.nodes[right as usize]))];
            if two[0].1 < two[1].1 {
                two.swap(0, 1);
            }
            for child in two {
                if child.1 <= *best {
                    waiting[count] = child;
                    count += 1;
                }
            }
        }
    }
}

/// Puts the faces of a box in two halves, and so on; `first` is where they
/// start among all faces.
fn split(faces: &mut [Face], first: usize, nodes: &mut Vec<Node>) {
    let mut bounds = (Vec3::splat(f64::INFINITY), Vec3::splat(f64::NEG_INFINITY));
    for p in faces.iter().flat_map(|f| f.corners) {
        bounds = (low(bounds.0, p), high(bounds.1, p));
    }
    let own = nodes.len();
    nodes.push(Node { low: bounds.0, high: bounds.1, at: first as u32, count: faces.len() as u32 });
    if faces.len() <= LEAF {
        return;
    }
    let size = bounds.1 - bounds.0;
    let axis = if size.x >= size.y && size.x >= size.z { 0 } else if size.y >= size.z { 1 } else { 2 };
    let middle = |f: &Face| f.corners.iter().map(|c| c.component(axis)).sum::<f64>();
    let half = faces.len() / 2;
    faces.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
    let (left, right) = faces.split_at_mut(half);
    split(left, first, nodes);
    nodes[own].at = nodes.len() as u32;
    nodes[own].count = 0;
    split(right, first + half, nodes);
}

/// The nearest place of a triangle to a point, and the part of it that is on.
fn closest(p: Vec3, [a, b, c]: &[Vec3; 3]) -> (Part, Vec3) {
    let (ab, ac, ap) = (*b - *a, *c - *a, p - *a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (Part::Corner(0), *a);
    }
    let bp = p - *b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (Part::Corner(1), *b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (Part::Edge(0), *a + ab * (d1 / (d1 - d3)));
    }
    let cp = p - *c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (Part::Corner(2), *c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (Part::Edge(2), *a + ac * (d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return (Part::Edge(1), *b + (*c - *b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let whole = va + vb + vc;
    (Part::Inside, *a + ab * (vb / whole) + ac * (vc / whole))
}

/// How far along the direction a line crosses a triangle.
fn crossing(p: Vec3, direction: Vec3, [a, b, c]: &[Vec3; 3]) -> Option<f64> {
    let (ab, ac) = (*b - *a, *c - *a);
    let across = direction.cross(ac);
    let det = ab.dot(across);
    // the line runs in the plane of the triangle
    if det.abs() <= 1e-14 * ab.norm() * ac.norm() {
        return None;
    }
    let from = p - *a;
    let u = from.dot(across) / det;
    let over = from.cross(ab);
    let v = direction.dot(over) / det;
    (u >= -SEAM && v >= -SEAM && u + v <= 1.0 + SEAM).then(|| ac.dot(over) / det)
}
