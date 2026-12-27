//! Points that stand where the other scanner looked through.
//!
//! A scanner that measured a wall ten metres away has looked through the air
//! in front of it. A point of the other scan that ends up in that air cannot
//! be there: either the thing has moved between the scans, or the scan is in
//! the wrong place. Matching surfaces to surfaces never sees this, because a
//! point in the air has no partner and simply does not take part.

use std::collections::{BTreeMap, HashMap};

use rayon::prelude::*;

use crate::cloud::{thin_indices, Cloud};
use crate::math::Vec3;

/// The settings of the check.
#[derive(Clone, Copy, Debug)]
pub struct SeeThroughOptions {
    /// The size of the cells the view of a scanner is divided in, in radians.
    /// A little more than the angle between two neighbouring points.
    pub angle: f64,
    /// How far in front of the measured surface a point must stand before it
    /// counts as in the air, in metres.
    pub margin: f64,
    /// The spacing of the thinned copy that is judged, in metres. Without it
    /// a thing close to the scanner would count for more than a whole house
    /// further away.
    pub spacing: f64,
    /// The biggest share of the points that may stand in the air. Things that
    /// moved between the scans make a small share.
    pub max_share: f64,
}

/// What the check came to, for one pair of scans or for all together.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeeThrough {
    /// The points that stand in air the other scanner looked through.
    pub in_the_air: usize,
    /// The points that could be judged: in the air, or about where the other
    /// scanner measured something. Points behind a surface, or where the
    /// other scanner measured nothing, say nothing.
    pub judged: usize,
}

impl SeeThrough {
    /// The share of the judged points that stand in the air.
    pub fn share(&self) -> f64 {
        self.in_the_air as f64 / self.judged.max(1) as f64
    }

    fn add(&mut self, looks: &[Option<bool>]) {
        self.judged += looks.iter().filter(|l| l.is_some()).count();
        self.in_the_air += looks.iter().filter(|l| **l == Some(true)).count();
    }
}

/// How far a scanner saw, for every direction it measured in.
pub(crate) struct View {
    angle: f64,
    /// The nearest and the farthest range in each cell.
    ranges: HashMap<(i32, i32), (f32, f32)>,
}

impl View {
    /// `points` are the points as seen from the scanner.
    pub(crate) fn new(points: impl Iterator<Item = Vec3>, angle: f64) -> View {
        let mut ranges: HashMap<(i32, i32), (f32, f32)> = HashMap::new();
        for p in points {
            let range = p.norm();
            if range > 0.0 {
                let cell = ranges.entry(cell_of(p / range, angle)).or_insert((f32::INFINITY, 0.0));
                *cell = (cell.0.min(range as f32), cell.1.max(range as f32));
            }
        }
        View { angle, ranges }
    }

    /// Does this point stand in the air (true), on a surface (false), or can
    /// that not be said (None)?
    ///
    /// The nearest surface in the cell of the point and in all the cells
    /// round it counts, so that a point near the edge of a thing, or on
    /// ground seen at a flat angle, is never called in the air by mistake.
    fn in_the_air(&self, p: Vec3, margin: f64) -> Option<bool> {
        let range = p.norm();
        if range <= 0.0 {
            return None;
        }
        let d = p / range;
        let side = if d.z.abs() < 0.9 { d.cross(Vec3::Z) } else { d.cross(Vec3::X) }.normalize();
        let up = side.cross(d);
        let mut nearest = f64::INFINITY;
        let mut farthest = 0.0f64;
        for i in -1..=1 {
            for j in -1..=1 {
                let look = d + side * (i as f64 * self.angle) + up * (j as f64 * self.angle);
                let (near, far) = *self.ranges.get(&cell_of(look.normalize(), self.angle))?;
                nearest = nearest.min(near as f64);
                farthest = farthest.max(far as f64);
            }
        }
        if nearest > range + margin {
            Some(true)
        } else if farthest < range - margin {
            None
        } else {
            Some(false)
        }
    }

    /// Judge all the points, given as seen from this scanner.
    pub(crate) fn judge(&self, points: &[Vec3], margin: f64) -> Vec<Option<bool>> {
        points.par_iter().map(|p| self.in_the_air(*p, margin)).collect()
    }
}

/// The cell of a direction: a ring by height, and a place on the ring. The
/// rings near the top have fewer cells, so that all cells are about as big.
fn cell_of(d: Vec3, angle: f64) -> (i32, i32) {
    let up = d.z.clamp(-1.0, 1.0).asin();
    let ring = (up / angle).floor();
    let around = ((ring + 0.5) * angle).cos().max(0.0);
    let cells = (std::f64::consts::TAU * around / angle).ceil().max(1.0);
    let place = (d.y.atan2(d.x) / std::f64::consts::TAU + 0.5) * cells;
    (ring as i32, place.floor().min(cells - 1.0) as i32)
}

/// A point of the world as seen from the scanner of a scan.
pub(crate) fn from_scanner(cloud: &Cloud, world: Vec3) -> Vec3 {
    cloud.local_point(world) - cloud.origin()
}

/// The thinned points of two or more scans and what each scanner saw, made
/// once and then judged at any place the scan is put.
pub(crate) struct Air {
    options: SeeThroughOptions,
    /// The points of the scan to place, in its own frame, and its view.
    points: Vec<Vec3>,
    view: View,
    /// For every placed scan whose scanner is known: which one it is, its
    /// points in the world and its view.
    placed: Vec<(usize, Vec<Vec3>, View)>,
}

/// What every point came to at one place: in the air, on a surface, or
/// neither can be said.
pub(crate) struct Looks {
    /// The points of the scan to place, against each placed scan.
    scan: Vec<Vec<Option<bool>>>,
    /// The points of each placed scan, against the scan to place.
    placed: Vec<Vec<Option<bool>>>,
}

impl Air {
    /// None when nobody knows where the scanners stood.
    pub(crate) fn new(
        scan: (&Cloud, &[Vec3]),
        placed: &[(&Cloud, &[Vec3])],
        options: SeeThroughOptions,
    ) -> Option<Air> {
        if !scan.0.scanner_known() {
            return None;
        }
        let thinned = |points: &[Vec3]| -> Vec<Vec3> {
            thin_indices(points, options.spacing).into_iter().map(|i| points[i as usize]).collect()
        };
        let view = |(cloud, points): (&Cloud, &[Vec3])| {
            View::new(points.iter().map(|p| *p - cloud.origin()), options.angle)
        };
        let placed: Vec<(usize, Vec<Vec3>, View)> = placed
            .iter()
            .enumerate()
            .filter(|(_, (cloud, _))| cloud.scanner_known())
            .map(|(k, (cloud, points))| {
                let world = thinned(points).into_iter().map(|p| cloud.world_point(p)).collect();
                (k, world, view((cloud, points)))
            })
            .collect();
        (!placed.is_empty()).then(|| Air { options, points: thinned(scan.1), view: view(scan), placed })
    }

    /// Judge every point with the scan put where `scan` has it.
    pub(crate) fn look(&self, scan: &Cloud, placed: &[&Cloud]) -> Looks {
        let world: Vec<Vec3> = self.points.iter().map(|p| scan.world_point(*p)).collect();
        let seen = |points: &[Vec3], by: &Cloud| -> Vec<Vec3> {
            points.iter().map(|w| from_scanner(by, *w)).collect()
        };
        let margin = self.options.margin;
        Looks {
            scan: self
                .placed
                .iter()
                .map(|(k, _, view)| view.judge(&seen(&world, placed[*k]), margin))
                .collect(),
            placed: self
                .placed
                .iter()
                .map(|(_, points, _)| self.view.judge(&seen(points, scan), margin))
                .collect(),
        }
    }
}

impl Looks {
    pub(crate) fn total(&self) -> SeeThrough {
        let mut out = SeeThrough::default();
        for looks in self.scan.iter().chain(&self.placed) {
            out.add(looks);
        }
        out
    }
}

impl Air {
    /// What speaks against the place of `here` when that of `there` is right:
    /// the share of the points that stand in the air here and not there.
    ///
    /// A thing that moved between the scans stands in the air at the right
    /// place too: once where it stood for the one scan, and once for the
    /// other. A wrong place puts many things in the air. So the `leave_out`
    /// biggest things do not count. Points closer together than `gap` belong
    /// to one thing.
    pub(crate) fn against(&self, here: &Looks, there: &Looks, leave_out: usize, gap: f64) -> f64 {
        // a point is in the air when any of the other scans says so
        let any = |looks: &[Vec<Option<bool>>], i: usize| looks.iter().any(|l| l[i] == Some(true));
        let own: Vec<Vec3> = (0..self.points.len())
            .filter(|&i| any(&here.scan, i) && !any(&there.scan, i))
            .map(|i| self.points[i])
            .collect();
        let mut things = sizes_of_things(&own, gap);
        for ((_, points, _), (a, b)) in self.placed.iter().zip(here.placed.iter().zip(&there.placed)) {
            let own: Vec<Vec3> = points
                .iter()
                .zip(a.iter().zip(b))
                .filter(|(_, (a, b))| **a == Some(true) && **b != Some(true))
                .map(|(p, _)| *p)
                .collect();
            things.extend(sizes_of_things(&own, gap));
        }
        things.sort_unstable_by(|a, b| b.cmp(a));
        things.iter().skip(leave_out).sum::<usize>() as f64 / here.total().judged.max(1) as f64
    }
}

/// Put points together that lie in the same or in neighbouring cells of this
/// size, and count the points of each group.
fn sizes_of_things(points: &[Vec3], gap: f64) -> Vec<usize> {
    let cell = |v: f64| (v / gap).floor() as i64;
    let mut cells: BTreeMap<(i64, i64, i64), usize> = BTreeMap::new();
    for p in points {
        *cells.entry((cell(p.x), cell(p.y), cell(p.z))).or_insert(0) += 1;
    }
    let mut out = Vec::new();
    while let Some((first, count)) = cells.pop_first() {
        let (mut open, mut sum) = (vec![first], count);
        while let Some((x, y, z)) = open.pop() {
            for k in 0..27 {
                let next = (x + k % 3 - 1, y + (k / 3) % 3 - 1, z + k / 9 - 1);
                if let Some(count) = cells.remove(&next) {
                    sum += count;
                    open.push(next);
                }
            }
        }
        out.push(sum);
    }
    out
}

/// How many points of two placed scans stand in air the other scanner looked
/// through, both ways. None when the place of one of the scanners is not
/// known: then nobody can say through what air it looked.
pub fn see_through(a: &Cloud, b: &Cloud, options: &SeeThroughOptions) -> Option<SeeThrough> {
    if !a.scanner_known() || !b.scanner_known() {
        return None;
    }
    let (pa, pb) = (a.points(), b.points());
    Air::new((a, &pa), &[(b, &pb)], *options).map(|air| air.look(a, &[b]).total())
}
