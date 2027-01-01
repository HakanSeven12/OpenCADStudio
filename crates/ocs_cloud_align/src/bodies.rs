//! The faces of closed bodies that can be scanned.
//!
//! Where two bodies touch or go through each other, the faces between them are
//! no surface: they are cut out before anything is measured, exactly along the
//! other body. What stays are the faces of all bodies taken together, and
//! which side of them a point is on is told by the bodies, not by one face.
//!
//! A body is only as good as its faces. One with a gap has no inside: its
//! faces are kept as they look, and it is named as open. Lengths are metres.

use std::collections::HashMap;

use rayon::prelude::*;

use crate::faces::{Faces, Owner};
use crate::math::Vec3;
use crate::solid::Solid;
use crate::watch::Watch;

type Triangle = [Vec3; 3];

/// Corners nearer to each other than this are one: the files keep the corners
/// of a face in single precision.
const SAME: f64 = 2e-5;

/// Two bodies this near each other touch. Building models are drawn to the
/// millimetre, and nobody scans into a gap that narrow.
pub const TOUCH: f64 = 1e-3;

/// How far off a face it is looked at whether another body lies on it: more
/// than the rounding of the file, less than any thickness.
const OFF: f64 = 1e-4;

/// No piece is cut narrower than this.
const NARROW: f64 = 5e-5;

/// Corners of pieces nearer than this to a cut are on it: rounding alone sets
/// them off it.
const ON_CUT: f64 = 1e-6;

/// Two faces that lie on each other look the same way, or the opposite one,
/// within this sine.
const ALIKE: f64 = 0.02;

/// The most pieces one face is cut into. A face with more keeps its whole, and
/// is said to be unsure.
const MOST_PIECES: usize = 20_000;

/// What was found of one object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Every one of its bodies is closed, so that it has an inside.
    pub closed: bool,
    /// Its faces, in square metres.
    pub area: f64,
    /// Those that lie on or in another body.
    pub buried: f64,
    /// Faces with so much on them that they were not cut.
    pub unsure: usize,
}

/// The faces of some objects that can be scanned.
pub struct Exposed {
    pub faces: Faces,
    /// One for each object.
    pub found: Vec<Found>,
}

/// One face with where it comes from.
#[derive(Clone, Copy)]
struct Piece {
    corners: Triangle,
    object: u32,
    closed: bool,
}

/// The faces that can be scanned of `objects`, each given as its parts and each
/// part as triangles. None when the user stopped it.
pub fn exposed(objects: &[Vec<Vec<Triangle>>], watch: &Watch<'_>) -> Option<Exposed> {
    let parts: Vec<(usize, &Vec<Triangle>)> = objects.iter().enumerate().flat_map(|(o, parts)| parts.iter().map(move |p| (o, p))).collect();
    if watch.stopped() {
        return None;
    }
    // Everything is worked near nought: survey coordinates leave too few digits.
    let finite = |t: &&Triangle| t.iter().all(|p| p.is_finite());
    let origin = parts.iter().flat_map(|(_, part)| part.iter()).find(finite).map_or(Vec3::ZERO, |t| t[0]);
    let of_part = |part: &[Triangle]| {
        let own: Vec<Triangle> = part.iter().filter(finite).map(|t| t.map(|p| p - origin)).collect();
        bodies_of(&own)
    };
    let bodies: Vec<(usize, Vec<Body>)> = parts.par_iter().map(|(o, part)| (*o, if watch.stopped() { Vec::new() } else { of_part(part) })).collect();
    if watch.stopped() {
        return None;
    }
    watch.at(0.3);
    let mut found = vec![Found { closed: true, ..Found::default() }; objects.len()];
    let mut some = vec![false; objects.len()];
    let mut pieces: Vec<Piece> = Vec::new();
    for (object, one) in bodies.into_iter().flat_map(|(o, all)| all.into_iter().map(move |b| (o, b))) {
        found[object].closed &= one.closed;
        some[object] = true;
        let of = |corners: Triangle| Piece { corners, object: object as u32, closed: one.closed };
        pieces.extend(one.triangles.iter().copied().map(of));
    }
    found.iter_mut().zip(some).for_each(|(f, some)| f.closed &= some);
    let solid = Solid::new(pieces.iter().filter(|p| p.closed).map(|p| p.corners).collect());
    watch.at(0.4);
    let share = (pieces.len() / 100).max(64);
    let mut kept: Vec<(Triangle, Owner)> = Vec::with_capacity(pieces.len());
    for (k, some) in pieces.chunks(share).enumerate() {
        let cut: Vec<Cut> = some.par_iter().map(|p| if watch.stopped() { Cut::default() } else { uncovered(p, &solid) }).collect();
        if watch.stopped() {
            return None;
        }
        for (piece, cut) in some.iter().zip(cut) {
            let f = &mut found[piece.object as usize];
            f.area += area(&piece.corners);
            f.buried += cut.buried;
            f.unsure += usize::from(cut.unsure);
            kept.extend(cut.left.into_iter().map(|t| (t, Owner { object: piece.object, closed: piece.closed })));
        }
        watch.at(0.4 + 0.5 * ((k + 1) * share).min(pieces.len()) as f64 / pieces.len() as f64);
    }
    let (triangles, owners): (Vec<Triangle>, Vec<Owner>) = kept.into_iter().unzip();
    let faces = Faces::of_bodies(&triangles, &owners, solid, origin);
    watch.at(1.0);
    Some(Exposed { faces, found })
}

fn normal(t: &Triangle) -> Vec3 {
    (t[1] - t[0]).cross(t[2] - t[0])
}

fn area(t: &Triangle) -> f64 {
    normal(t).norm() / 2.0
}

fn volume(triangles: &[Triangle]) -> f64 {
    let first = triangles[0][0];
    triangles.iter().map(|t| (t[0] - first).dot((t[1] - first).cross(t[2] - first))).sum::<f64>() / 6.0
}

/// Triangles that hang together.
struct Body {
    triangles: Vec<Triangle>,
    /// No gap, and every face looks out of it.
    closed: bool,
}

/// Gives corners nearer than [`SAME`] one number and one place.
fn joined(triangles: &[Triangle]) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let first = triangles[0][0];
    let cell = |p: Vec3| [p.x, p.y, p.z].map(|v| (v / SAME).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    let mut exact: HashMap<[u64; 3], u32> = HashMap::new();
    let mut corners: Vec<Vec3> = Vec::new();
    let mut number = |p: Vec3| -> u32 {
        if let Some(k) = exact.get(&p.to_array().map(f64::to_bits)) {
            return *k;
        }
        let own = p - first;
        let c = cell(own);
        let mut near = None;
        'look: for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let all = grid.get(&[c[0] + x, c[1] + y, c[2] + z]).into_iter().flatten();
                    near = all.copied().find(|k| corners[*k as usize].distance(p) <= SAME);
                    if near.is_some() {
                        break 'look;
                    }
                }
            }
        }
        let k = near.unwrap_or_else(|| {
            corners.push(p);
            grid.entry(c).or_default().push(corners.len() as u32 - 1);
            corners.len() as u32 - 1
        });
        exact.insert(p.to_array().map(f64::to_bits), k);
        k
    };
    let numbers = triangles.iter().map(|t| t.map(&mut number)).collect();
    (corners, numbers)
}

fn ordered(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// The bodies of a part, each closed one with its faces looking out.
fn bodies_of(part: &[Triangle]) -> Vec<Body> {
    if part.is_empty() {
        return Vec::new();
    }
    let (corners, numbers) = joined(part);
    // two corners in one leave nothing of a triangle
    let faces: Vec<[u32; 3]> = numbers.into_iter().filter(|[a, b, c]| a != b && b != c && c != a).collect();
    // How often each edge is run one way less the other: none when closed.
    let mut net: HashMap<(u32, u32), (i32, u32)> = HashMap::new();
    let run = |net: &mut HashMap<(u32, u32), (i32, u32)>, a: u32, b: u32| {
        let edge = net.entry(ordered(a, b)).or_default();
        edge.0 += if a < b { 1 } else { -1 };
        edge.1 += 1;
    };
    for f in &faces {
        (0..3).for_each(|k| run(&mut net, f[k], f[(k + 1) % 3]));
    }
    // A corner of one face on the edge of its neighbour splits that edge.
    let loose = splits(&corners, &net);
    let edges = |f: &[u32; 3], all: &mut Vec<(u32, u32)>| {
        all.clear();
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            let Some(on) = loose.get(&ordered(a, b)) else {
                all.push((a, b));
                continue;
            };
            let mut from = a;
            let mut go = |to: u32| {
                all.push((from, to));
                from = to;
            };
            if a < b { on.iter().for_each(|m| go(*m)) } else { on.iter().rev().for_each(|m| go(*m)) }
            go(b);
        }
    };
    // For each edge its faces, and whether each runs it from the lower number.
    let mut around: HashMap<(u32, u32), Vec<(u32, bool)>> = HashMap::with_capacity(net.len());
    let mut some = Vec::new();
    for (k, f) in faces.iter().enumerate() {
        edges(f, &mut some);
        some.iter().for_each(|(a, b)| around.entry(ordered(*a, *b)).or_default().push((k as u32, a < b)));
    }
    // The faces that hang together over an edge.
    let mut group = vec![u32::MAX; faces.len()];
    let mut groups: Vec<Vec<u32>> = Vec::new();
    for start in 0..faces.len() {
        if group[start] != u32::MAX {
            continue;
        }
        let own = groups.len() as u32;
        let mut all = vec![start as u32];
        group[start] = own;
        let mut next = 0;
        while next < all.len() {
            edges(&faces[all[next] as usize], &mut some);
            for (a, b) in &some {
                for (k, _) in &around[&ordered(*a, *b)] {
                    if group[*k as usize] == u32::MAX {
                        group[*k as usize] = own;
                        all.push(*k);
                    }
                }
            }
            next += 1;
        }
        groups.push(all);
    }
    let triangles = |all: &[u32], turn: &dyn Fn(u32) -> bool| -> Vec<Triangle> {
        let one = |k: &u32| {
            let [a, b, c] = faces[*k as usize].map(|n| corners[n as usize]);
            if turn(*k) { [a, c, b] } else { [a, b, c] }
        };
        all.iter().map(one).collect()
    };
    let mut bodies: Vec<Body> = Vec::with_capacity(groups.len());
    // whether the file says itself which way the faces of a body look
    let mut told = Vec::with_capacity(groups.len());
    for all in &groups {
        let mut balanced = true;
        let mut pairs = true;
        for k in all {
            edges(&faces[*k as usize], &mut some);
            for (a, b) in &some {
                let of = &around[&ordered(*a, *b)];
                balanced &= 2 * of.iter().filter(|f| f.1).count() == of.len();
                pairs &= of.len() == 2;
            }
        }
        let turned = if balanced { None } else { pairs.then(|| turns(all, &faces, &around, &edges)).flatten() };
        let closed = balanced || turned.is_some();
        let made = triangles(all, &|k| turned.as_ref().is_some_and(|t| t[&k]));
        // a sheet with two sides has no volume
        let closed = closed && volume(&made).abs() > 1e-12;
        told.push(balanced);
        bodies.push(Body { triangles: made, closed });
    }
    face_out(&mut bodies, &told);
    bodies
}

/// Adds a face's edges to the list.
type EdgesOf<'a> = dyn Fn(&[u32; 3], &mut Vec<(u32, u32)>) + 'a;

/// Which faces to turn so that all of a closed body run alike; none when that
/// cannot be done.
fn turns(all: &[u32], faces: &[[u32; 3]], around: &HashMap<(u32, u32), Vec<(u32, bool)>>, edges: &EdgesOf) -> Option<HashMap<u32, bool>> {
    let mut turned: HashMap<u32, bool> = HashMap::from([(all[0], false)]);
    let mut waiting = vec![all[0]];
    let mut some = Vec::new();
    while let Some(k) = waiting.pop() {
        let own = turned[&k];
        edges(&faces[k as usize], &mut some);
        for (a, b) in &some {
            let of = &around[&ordered(*a, *b)];
            let (other, runs) = if of[0].0 == k { of[1] } else { of[0] };
            // neighbours run their edge opposite ways
            let wanted = own ^ (runs == (a < b));
            match turned.get(&other) {
                Some(was) if *was != wanted => return None,
                Some(_) => {}
                None => {
                    turned.insert(other, wanted);
                    waiting.push(other);
                }
            }
        }
    }
    Some(turned)
}

/// Turns the closed bodies of a part so that their faces look out of the
/// material: those of a hollow look into it.
fn face_out(bodies: &mut [Body], told: &[bool]) {
    let closed: Vec<usize> = (0..bodies.len()).filter(|k| bodies[*k].closed).collect();
    let volumes: Vec<f64> = bodies.iter().map(|b| if b.closed { volume(&b.triangles) } else { 0.0 }).collect();
    let whole: f64 = volumes.iter().sum();
    // what the file says holds, as a whole one way or the other
    let sign = |k: usize| if whole < 0.0 { -volumes[k] } else { volumes[k] };
    let boxes: Vec<(Vec3, Vec3)> = bodies.iter().map(|b| bounds(&b.triangles)).collect();
    let holds = |outer: usize, inner: usize| {
        let ((low, high), (l, h)) = (boxes[outer], boxes[inner]);
        let within = low.x <= l.x && low.y <= l.y && low.z <= l.z && high.x >= h.x && high.y >= h.y && high.z >= h.z;
        within && outer != inner && volumes[outer].abs() > volumes[inner].abs() && {
            let solid = Solid::new(bodies[outer].triangles.clone());
            solid.around(bodies[inner].triangles[0][0]) != 0
        }
    };
    let turn: Vec<usize> = closed
        .iter()
        .copied()
        .filter(|&k| {
            let hollow = if told[k] {
                // a body that looks in, in one that looks out, is a hollow
                sign(k) < 0.0 && closed.iter().any(|&o| sign(o) > 0.0 && holds(o, k))
            } else {
                closed.iter().filter(|&&o| holds(o, k)).count() % 2 == 1
            };
            (volumes[k] < 0.0) != hollow
        })
        .collect();
    for k in turn {
        bodies[k].triangles.iter_mut().for_each(|t| t.swap(1, 2));
    }
}

/// For each edge that is not closed the corners that lie on it, in order from
/// its lower number.
fn splits(corners: &[Vec3], net: &HashMap<(u32, u32), (i32, u32)>) -> HashMap<(u32, u32), Vec<u32>> {
    let mut open: Vec<(u32, u32)> = net.iter().filter(|(_, (net, _))| *net != 0).map(|(e, _)| *e).collect();
    open.sort_unstable();
    let mut ends: Vec<u32> = open.iter().flat_map(|e| [e.0, e.1]).collect();
    ends.sort_unstable();
    ends.dedup();
    ends.sort_by(|a, b| corners[*a as usize].x.total_cmp(&corners[*b as usize].x));
    let mut out = HashMap::new();
    for (a, b) in open {
        let (p, q) = (corners[a as usize], corners[b as usize]);
        let (along, length) = ((q - p).normalize(), p.distance(q));
        let (low, high) = (p.x.min(q.x) - SAME, p.x.max(q.x) + SAME);
        let from = ends.partition_point(|k| corners[*k as usize].x < low);
        let some = ends[from..].iter().take_while(|k| corners[**k as usize].x <= high);
        let mut on: Vec<(f64, u32)> = some
            .filter(|k| **k != a && **k != b)
            .filter_map(|k| {
                let own = corners[*k as usize] - p;
                let t = own.dot(along);
                (t > 0.0 && t < length && (own - along * t).norm() <= SAME).then_some((t, *k))
            })
            .collect();
        if !on.is_empty() {
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            out.insert((a, b), on.into_iter().map(|(_, k)| k).collect());
        }
    }
    out
}

fn bounds(triangles: &[Triangle]) -> (Vec3, Vec3) {
    let start = (Vec3::splat(f64::INFINITY), Vec3::splat(f64::NEG_INFINITY));
    triangles.iter().flatten().fold(start, |(l, h), p| (Vec3::new(l.x.min(p.x), l.y.min(p.y), l.z.min(p.z)), Vec3::new(h.x.max(p.x), h.y.max(p.y), h.z.max(p.z))))
}

/// What is left of a face.
#[derive(Default)]
struct Cut {
    left: Vec<Triangle>,
    /// The area that is gone.
    buried: f64,
    unsure: bool,
}

/// A flat piece with corners in order, every one of them bulging.
type Flat = Vec<Vec3>;

/// Whether the place `at` of a face that looks along `normal` cannot be seen:
/// a body lies on it, or it lies in one.
fn covered(at: Vec3, normal: Vec3, closed: bool, solid: &Solid) -> bool {
    let side = |n: Vec3| [OFF, TOUCH].iter().any(|off| solid.around(at + n * *off) > 0);
    // an open face has material on neither side of its own
    side(normal) && (closed || side(-normal))
}

/// The parts of a face that no other body covers.
fn uncovered(piece: &Piece, solid: &Solid) -> Cut {
    let t = piece.corners;
    let n = normal(&t);
    let size = n.norm();
    if size <= 0.0 {
        return Cut::default();
    }
    let n = n / size;
    let near = solid.near(&t, TOUCH);
    let middle = |flat: &[Vec3]| flat.iter().fold(Vec3::ZERO, |s, p| s + (*p - flat[0])) / flat.len() as f64 + flat[0];
    let mut left: Vec<(Flat, bool)> = Vec::new();
    let mut waiting: Vec<(Flat, Vec<u32>)> = vec![(t.to_vec(), near)];
    while let Some((flat, near)) = waiting.pop() {
        if left.len() + waiting.len() > MOST_PIECES {
            return Cut { left: vec![t], buried: 0.0, unsure: true };
        }
        let mut near = near;
        let mut halves = None;
        while let Some(k) = near.last() {
            halves = cut_by(&flat, n, solid.triangle(*k));
            if halves.is_some() {
                break;
            }
            near.pop();
        }
        match halves {
            Some((a, b)) => {
                let touches = |half: &Flat| {
                    let (low, high) = bounds(&[[half[0], half[1], half[2]]]);
                    let (low, high) = half[3..].iter().fold((low, high), |(l, h), p| {
                        let (l2, h2) = bounds(&[[l, h, *p]]);
                        (l2, h2)
                    });
                    near.iter().copied().filter(|k| solid.reaches(*k, low, high, TOUCH)).collect::<Vec<u32>>()
                };
                let (of_a, of_b) = (touches(&a), touches(&b));
                waiting.push((a, of_a));
                waiting.push((b, of_b));
            }
            None => {
                let gone = covered(middle(&flat), n, piece.closed, solid);
                left.push((flat, gone));
            }
        }
    }
    let of = |flat: &Flat| (1..flat.len() - 1).map(|k| [flat[0], flat[k], flat[k + 1]]).collect::<Vec<Triangle>>();
    let gone = left.iter().filter(|(_, gone)| *gone).count();
    if gone == 0 {
        return Cut { left: vec![t], ..Cut::default() };
    }
    if gone == left.len() {
        return Cut { buried: size / 2.0, ..Cut::default() };
    }
    let buried = left.iter().filter(|(_, gone)| *gone).flat_map(|(flat, _)| of(flat)).map(|t| area(&t)).sum();
    Cut { left: left.iter().filter(|(_, gone)| !*gone).flat_map(|(flat, _)| of(flat)).collect(), buried, unsure: false }
}

/// Cuts a flat piece that looks along `n` in two along the triangle `other`,
/// if that touches it or goes through it.
fn cut_by(flat: &[Vec3], n: Vec3, other: &Triangle) -> Option<(Flat, Flat)> {
    let height = other.map(|p| (p - flat[0]).dot(n));
    let (low, high) = height.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), d| (l.min(*d), h.max(*d)));
    if low > TOUCH || high < -TOUCH {
        return None;
    }
    let on = |p: Vec3| p - n * (p - flat[0]).dot(n);
    let m = normal(other);
    let size = m.norm();
    if size <= 0.0 {
        return None;
    }
    if n.cross(m / size).norm() > ALIKE {
        // through the piece, or with an edge on it: one line, taken a little
        // off the end of the triangle, whose corners are rounded
        let little = NARROW.min((high - low) / 4.0);
        let level = 0f64.clamp(low + little, high - little);
        let mut ends: Vec<Vec3> = Vec::with_capacity(4);
        for k in 0..3 {
            let (a, b) = (k, (k + 1) % 3);
            let (da, db) = (height[a] - level, height[b] - level);
            if da == 0.0 {
                ends.push(on(other[a]));
            }
            if da * db < 0.0 {
                ends.push(on(other[a] + (other[b] - other[a]) * (da / (da - db))));
            }
        }
        let first = *ends.first()?;
        let far = ends.iter().copied().max_by(|a, b| a.distance(first).total_cmp(&b.distance(first)))?;
        return cut_along(flat, n, first, far);
    }
    // lying on it: along each of its edges that is near
    (0..3).find_map(|k| {
        let (a, b) = (other[k], other[(k + 1) % 3]);
        let (da, db) = (height[k], height[(k + 1) % 3]);
        // the part of the edge that touches
        let at = |level: f64| a + (b - a) * ((level - da) / (db - da));
        let end = |p: Vec3, d: f64| if d > TOUCH { at(TOUCH) } else if d < -TOUCH { at(-TOUCH) } else { p };
        if (da > TOUCH && db > TOUCH) || (da < -TOUCH && db < -TOUCH) {
            return None;
        }
        cut_along(flat, n, on(end(a, da)), on(end(b, db)))
    })
}

/// Cuts a flat piece by the line through `a` and `b` when what lies between
/// them goes through its inside.
fn cut_along(flat: &[Vec3], n: Vec3, a: Vec3, b: Vec3) -> Option<(Flat, Flat)> {
    let length = a.distance(b);
    if length <= NARROW {
        return None;
    }
    let along = (b - a) / length;
    let (mut from, mut to) = (0.0f64, length);
    for k in 0..flat.len() {
        let (p, q) = (flat[k], flat[(k + 1) % flat.len()]);
        let edge = q - p;
        let size = edge.norm();
        if size <= ON_CUT {
            continue;
        }
        // the inside is left of every edge
        let inward = n.cross(edge / size);
        let (start, slope) = ((a - p).dot(inward) - NARROW, along.dot(inward));
        if slope.abs() < 1e-12 {
            if start < 0.0 {
                return None;
            }
        } else if slope > 0.0 {
            from = from.max(-start / slope);
        } else {
            to = to.min(-start / slope);
        }
    }
    if to - from <= NARROW {
        return None;
    }
    let across = n.cross(along);
    let off = |p: &Vec3| Some((*p - a).dot(across)).filter(|d| d.abs() > ON_CUT).unwrap_or(0.0);
    let side: Vec<f64> = flat.iter().map(off).collect();
    let (mut left, mut right) = (Vec::with_capacity(flat.len() + 1), Vec::with_capacity(flat.len() + 1));
    for k in 0..flat.len() {
        let next = (k + 1) % flat.len();
        let (d, e) = (side[k], side[next]);
        if d >= 0.0 {
            left.push(flat[k]);
        }
        if d <= 0.0 {
            right.push(flat[k]);
        }
        if d * e < 0.0 {
            let p = flat[k] + (flat[next] - flat[k]) * (d / (d - e));
            left.push(p);
            right.push(p);
        }
    }
    (left.len() > 2 && right.len() > 2).then_some((left, right))
}
