//! How far the points of a cloud are from faces ([`Faces`]): square to the
//! faces, along the cloud's own normals, or straight up.
//!
//! Along the normals it goes as M3C2 does (Lague, Brodu and Leroux 2013): the
//! cloud is thinned to places, a patch round each place gives its normal, and
//! the mean of a patch is measured along it. Here the other side is not a cloud
//! but the design, which has no noise.
//!
//! A cloud can have tens of millions of points, so nothing is kept for each of
//! them but its answer, four bytes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use rayon::prelude::*;

use crate::cloud::{patch, turned, KdTree};
use crate::faces::{Facing, Faces, Place};
use crate::math::Vec3;
use crate::watch::Watch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// To the nearest place on the faces.
    Square,
    /// From the mean of a patch of the cloud, along the normal of the patch.
    AlongNormal,
    /// Straight up or down.
    Height,
}

/// How the normals of the cloud are worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormalOptions {
    /// One place for every cell of this size: the mean of its points.
    pub spacing: f64,
    /// The radius of the patch that gives a normal.
    pub radius: f64,
    /// The radius of the patch whose mean is measured.
    pub mean_radius: f64,
    /// The fewest places in a patch.
    pub least_places: usize,
    /// The greatest thickness of a patch, as a share of its width.
    pub most_thickness: f64,
    /// The least width of a patch across, as a share of that along it.
    pub least_breadth: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompareOptions {
    pub way: Way,
    /// A point farther away than this is not measured.
    pub most: f64,
    /// Only faces whose normal is within this angle (radians) of the cloud's.
    /// Needs normals, and along the normals it is always wanted.
    pub facing: Option<f64>,
    pub normals: Option<NormalOptions>,
}

/// Why a point has no distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// The cloud does not show it: cropped, or its scan is turned off.
    NotShown,
    /// Farther away than the greatest distance.
    Far,
    /// Beside the faces: past their edge, or over a hole.
    Outside,
    /// Too few places in its patch for a normal.
    TooFew,
    /// Its patch is not flat: an edge, or plants.
    NotFlat,
    /// Its patch is a line.
    OnALine,
    /// Near a face, but only one that looks another way.
    LooksAway,
}

impl Why {
    pub const ALL: [Why; 7] = [Why::NotShown, Why::Far, Why::Outside, Why::TooFew, Why::NotFlat, Why::OnALine, Why::LooksAway];
}

/// The answer for one point: its distance, positive in front of the faces, or
/// why it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value(u32);

impl Value {
    /// The bits of a number that is none, with room for the reason.
    const NONE: u32 = 0x7fc0_0000;

    pub fn of(distance: f64) -> Value {
        Value((distance as f32).to_bits())
    }

    pub fn none(why: Why) -> Value {
        Value(Value::NONE + why as u32)
    }

    pub fn get(self) -> Result<f64, Why> {
        match self.0.checked_sub(Value::NONE).and_then(|k| Why::ALL.get(k as usize)) {
            Some(why) => Err(*why),
            None => Ok(f64::from(f32::from_bits(self.0))),
        }
    }
}

/// The normal of a place of the cloud, and how flat it is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flat {
    pub normal: Vec3,
    /// The thickness of the patch as a share of its width: 0 for a plane.
    pub thickness: f64,
}

/// The places a cloud was thinned to, and what was found for each.
pub struct Places {
    first: Vec3,
    spacing: f64,
    cells: HashMap<[i32; 3], u32>,
    normals: Vec<Result<Flat, Why>>,
}

impl Places {
    fn at(&self, p: Vec3) -> usize {
        self.cells[&cell(p - self.first, self.spacing)] as usize
    }

    /// The normal at a point of the cloud, or why it has none. The point is
    /// one that `compare` or `normals` was given.
    pub fn normal(&self, p: Vec3) -> Result<Flat, Why> {
        self.normals[self.at(p)]
    }

    pub fn len(&self) -> usize {
        self.normals.len()
    }

    pub fn is_empty(&self) -> bool {
        self.normals.is_empty()
    }
}

pub struct Compared {
    /// One for each point.
    pub values: Vec<Value>,
    pub places: Option<Places>,
    /// For faces of objects the object each point was measured to; for a
    /// point without a distance it says nothing.
    pub owners: Option<Vec<u32>>,
}

fn cell(p: Vec3, spacing: f64) -> [i32; 3] {
    [p.x, p.y, p.z].map(|v| (v / spacing).floor() as i32)
}

/// How many points are worked between two looks at the Cancel flag: a step of
/// the work, not a value of a cloud.
const BLOCK: usize = 1 << 20;

/// How many points or places one thread takes at a time.
const SHARE: usize = 1 << 13;

/// How many points a leaf of the search tree holds. It changes the time only.
const LEAF: usize = 16;

/// Works `count` answers out in blocks. None when the user stopped it.
fn in_blocks<T: Send + Copy, S>(count: usize, empty: T, watch: &Watch<'_>, start: impl Fn() -> S + Sync, one: impl Fn(&mut S, usize) -> T + Sync) -> Option<Vec<T>> {
    let mut out = vec![empty; count];
    for (b, block) in out.chunks_mut(BLOCK).enumerate() {
        if watch.stopped() {
            return None;
        }
        block.par_chunks_mut(SHARE).enumerate().for_each(|(s, share)| {
            let mut kept = start();
            for (k, value) in share.iter_mut().enumerate() {
                // one patch can take long
                if watch.stopped() {
                    return;
                }
                *value = one(&mut kept, b * BLOCK + s * SHARE + k);
            }
        });
        watch.at(((b + 1) * BLOCK).min(count) as f64 / count as f64);
    }
    (!watch.stopped()).then_some(out)
}

/// A cloud with one place for every cell.
struct Thinned {
    cells: HashMap<[i32; 3], u32>,
    /// The mean of the points of each cell.
    means: Vec<Vec3>,
    /// How many points that is.
    points: Vec<u32>,
}

fn thinned(count: usize, point: &(impl Fn(usize) -> Option<Vec3> + Sync), first: Vec3, spacing: f64, watch: &Watch<'_>) -> Option<Thinned> {
    let mut cells: HashMap<[i32; 3], u32> = HashMap::new();
    let mut sums: Vec<(Vec3, u32)> = Vec::new();
    for from in (0..count).step_by(BLOCK) {
        if watch.stopped() {
            return None;
        }
        let to = (from + BLOCK).min(count);
        // Points of a file that follow each other are near each other, so each
        // share has few cells.
        let shares: Vec<Vec<([i32; 3], Vec3, u32)>> = (from..to)
            .into_par_iter()
            .step_by(SHARE)
            .map(|from| {
                let mut own: HashMap<[i32; 3], usize> = HashMap::new();
                let mut sums: Vec<([i32; 3], Vec3, u32)> = Vec::new();
                for p in (from..(from + SHARE).min(to)).filter_map(point) {
                    let p = p - first;
                    let key = cell(p, spacing);
                    let k = *own.entry(key).or_insert_with(|| {
                        sums.push((key, Vec3::ZERO, 0));
                        sums.len() - 1
                    });
                    sums[k].1 += p;
                    sums[k].2 += 1;
                }
                sums
            })
            .collect();
        for (key, sum, n) in shares.into_iter().flatten() {
            let k = *cells.entry(key).or_insert_with(|| {
                sums.push((Vec3::ZERO, 0));
                sums.len() as u32 - 1
            });
            sums[k as usize].0 += sum;
            sums[k as usize].1 += n;
        }
        watch.at(to as f64 / count as f64);
    }
    let (means, points) = sums.into_iter().map(|(sum, n)| (sum / f64::from(n), n)).unzip();
    Some(Thinned { cells, means, points })
}

struct Measure<'a> {
    faces: &'a Faces,
    options: &'a CompareOptions,
    scanner_known: bool,
}

impl Measure<'_> {
    fn facing(&self, normal: Option<Vec3>) -> Option<Facing> {
        let angle = self.options.facing?;
        Some(Facing { direction: normal?, least_cos: angle.cos(), either_side: !self.scanner_known })
    }

    /// The distance of a place, or why it is none, with its object.
    fn within(&self, place: Place) -> (Value, u32) {
        (self.value(place), place.object)
    }

    fn value(&self, place: Place) -> Value {
        if place.beside {
            Value::none(Why::Outside)
        } else if place.distance > self.options.most {
            Value::none(Why::Far)
        } else {
            Value::of(place.signed())
        }
    }

    fn square(&self, p: Vec3, normal: Option<Vec3>) -> (Value, u32) {
        let facing = self.facing(normal);
        // Beside the faces or too far away: the place found says which, so the
        // search goes on without a limit when nothing is near.
        if let Some(place) = self.faces.nearest(p, self.options.most, facing.as_ref()) {
            return self.within(place);
        }
        match self.faces.nearest(p, f64::INFINITY, None) {
            Some(place) if !place.beside && place.distance <= self.options.most => (Value::none(Why::LooksAway), place.object),
            Some(place) => self.within(place),
            None => (Value::none(Why::Outside), 0),
        }
    }

    fn along(&self, p: Vec3, direction: Vec3, normal: Option<Vec3>) -> (Value, u32) {
        let facing = self.facing(normal);
        if let Some(place) = self.faces.along(p, direction, facing.as_ref()) {
            return self.within(place);
        }
        let any = facing.and_then(|_| self.faces.along(p, direction, None));
        match any {
            Some(place) if place.distance <= self.options.most => (Value::none(Why::LooksAway), place.object),
            Some(place) => self.within(place),
            None => (Value::none(Why::Outside), 0),
        }
    }
}

/// A cloud made ready to be measured along its normals.
struct Worked {
    /// The places round the first point.
    tree: KdTree,
    /// How many points each place stands for.
    points: Vec<u32>,
    places: Places,
}

fn worked(count: usize, point: &(impl Fn(usize) -> Option<Vec3> + Sync), n: &NormalOptions, first: Vec3, scanner: Option<Vec3>, watch: &Watch<'_>) -> Option<Worked> {
    let Thinned { cells, means, points } = thinned(count, point, first, n.spacing, &watch.part(0.0, 0.25))?;
    let tree = KdTree::build(means, LEAF);
    let scanner = scanner.map(|s| s - first);
    let means = tree.points();
    let normals = in_blocks(means.len(), Err(Why::TooFew), &watch.part(0.35, 1.0), Vec::new, |near, k| {
        let at = means[k];
        tree.within_radius_into(at, n.radius, near);
        if near.len() < n.least_places.max(3) {
            return Err(Why::TooFew);
        }
        let patch = patch(means, near);
        // the patch gives variances: their roots are lengths
        if patch.breadth.sqrt() < n.least_breadth {
            return Err(Why::OnALine);
        }
        let thickness = patch.flatness.sqrt();
        if thickness > n.most_thickness {
            return Err(Why::NotFlat);
        }
        Ok(Flat { normal: turned(patch.normal, at, scanner), thickness })
    })?;
    Some(Worked { tree, points, places: Places { first, spacing: n.spacing, cells, normals } })
}

/// Works out the normals of a cloud alone; the points and the scanner are as
/// for [`compare`]. No places at all for a cloud that shows no points.
pub fn normals(count: usize, point: impl Fn(usize) -> Option<Vec3> + Sync, options: &NormalOptions, scanner: Option<Vec3>, watch: &Watch<'_>) -> Option<Places> {
    let point = |i: usize| point(i).filter(|p| p.is_finite());
    match (0..count).find_map(&point) {
        Some(first) => worked(count, &point, options, first, scanner, watch).map(|w| w.places),
        None => Some(Places { first: Vec3::ZERO, spacing: options.spacing, cells: HashMap::new(), normals: Vec::new() }),
    }
}

/// Measures the `count` points of a cloud; `point` gives each one where it is
/// placed, and none for one the cloud does not show. With the `scanner` known
/// the normals look towards it; without it they are only lines, and a face
/// counts whichever way it looks. None when the user stopped it.
pub fn compare(
    count: usize,
    point: impl Fn(usize) -> Option<Vec3> + Sync,
    faces: &Faces,
    options: &CompareOptions,
    scanner: Option<Vec3>,
    watch: &Watch<'_>,
) -> Option<Compared> {
    // a point that is not a number is nowhere
    let point = |i: usize| point(i).filter(|p| p.is_finite());
    let measure = Measure { faces, options, scanner_known: scanner.is_some() };
    let hidden = Value::none(Why::NotShown);
    // A surface has no objects: its points are spared the memory for them.
    let kept: Option<Vec<AtomicU32>> = faces.has_objects().then(|| (0..count).map(|_| AtomicU32::new(0)).collect());
    let keep = |i: usize, (value, object): (Value, u32)| {
        if let Some(kept) = &kept {
            kept[i].store(object, Ordering::Relaxed);
        }
        value
    };
    let owners = |kept: Option<Vec<AtomicU32>>| kept.map(|all| all.into_iter().map(AtomicU32::into_inner).collect());
    let wants_normals = options.way == Way::AlongNormal || options.facing.is_some();
    let normals = options.normals.filter(|_| wants_normals);
    let first = normals.and_then(|_| (0..count).find_map(&point));
    let (Some(n), Some(first)) = (normals, first) else {
        let values = in_blocks(count, hidden, watch, || (), |(), i| match point(i) {
            None => hidden,
            Some(p) if options.way == Way::Height => keep(i, measure.along(p, Vec3::new(0.0, 0.0, 1.0), None)),
            Some(p) => keep(i, measure.square(p, None)),
        })?;
        return Some(Compared { values, places: None, owners: owners(kept) });
    };

    let Worked { tree, points, places } = worked(count, &point, &n, first, scanner, &watch.part(0.0, 0.75))?;
    let (means, cells, found) = (tree.points(), &places.cells, &places.normals);

    let values = if options.way == Way::AlongNormal {
        let of_places = in_blocks(means.len(), (hidden, 0), &watch.part(0.75, 0.95), Vec::new, |near, k| {
            let normal = match found[k] {
                Ok(flat) => flat.normal,
                Err(why) => return (Value::none(why), 0),
            };
            let at = means[k];
            tree.within_radius_into(at, n.mean_radius, near);
            // The mean of all points of the patch: a cell with few points
            // counts as few, or it would pull the mean to its side.
            let (off, weight) = near.iter().fold((0.0, 0.0), |(off, weight), (j, _)| {
                let n = f64::from(points[*j as usize]);
                (off + n * (means[*j as usize] - at).dot(normal), weight + n)
            });
            let off = off / weight.max(1.0);
            measure.along(first + at + normal * off, normal, Some(normal))
        })?;
        in_blocks(count, hidden, &watch.part(0.95, 1.0), || (), |(), i| match point(i) {
            None => hidden,
            Some(p) => keep(i, of_places[cells[&cell(p - first, n.spacing)] as usize]),
        })?
    } else {
        in_blocks(count, hidden, &watch.part(0.75, 1.0), || (), |(), i| {
            let Some(p) = point(i) else { return hidden };
            match (options.way, found[cells[&cell(p - first, n.spacing)] as usize]) {
                (_, Err(why)) => Value::none(why),
                (Way::Height, Ok(flat)) => keep(i, measure.along(p, Vec3::new(0.0, 0.0, 1.0), Some(flat.normal))),
                (_, Ok(flat)) => keep(i, measure.square(p, Some(flat.normal))),
            }
        })?
    };
    Some(Compared { values, places: Some(places), owners: owners(kept) })
}
