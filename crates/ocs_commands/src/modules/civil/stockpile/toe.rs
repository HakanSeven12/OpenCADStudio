//! The toe of a pile: the outline where the pile leaves the base.
//!
//! The toe is found from the points of the cloud: a part of the ground
//! that stands more than a given height above the base and is bigger than
//! a given area is a pile, and the toe of that pile is the outline where
//! the ground leaves the base by more than a given tolerance.
//!
//! The surveyor may also draw the toe by hand. The ring is then taken as
//! it is drawn; a ring that crosses itself is refused.

use super::base::Base;
use super::params::{PileMinArea, PileMinHeight, ToeTolerance};
use super::Error;
use super::super::pointcloud_class::params::{CellSize, Radius};
use super::super::pointcloud_class::points::{Bounds, GridIndex, Origin, Point};
use ocs_tin::definition::{TinDefinition, TinOperation};
use ocs_tin::{Tin, Vector3};
use std::collections::BTreeMap;

/// The outline of a pile: where it leaves the base.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    points: Vec<[f64; 2]>,
    area: f64,
}

impl Outline {
    /// The outline the surveyor draws: a ring of plan points. The ring is
    /// closed, and the way it is drawn does not matter: a ring the wrong
    /// way round is the same ring.
    pub fn drawn(points: &[[f64; 2]]) -> Result<Self, Error> {
        let mut ring: Vec<[f64; 2]> = Vec::with_capacity(points.len());
        for point in points {
            if ring.last() != Some(point) {
                ring.push(*point);
            }
        }
        while ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if ring.len() < 3 {
            return Err(Error("a toe needs three points at least".into()));
        }
        if crosses_itself(&ring) {
            return Err(Error("the toe crosses itself".into()));
        }
        let area = ring_area(&ring).abs();
        if !(area.is_finite() && area > 0.0) {
            return Err(Error("the toe has no area".into()));
        }
        Ok(Outline { points: ring, area })
    }

    /// The outline of a ring of the surface, as the contour of the surface
    /// gives it.
    fn of_ring(ring: &[Vector3]) -> Option<Self> {
        let mut points: Vec<[f64; 2]> = ring.iter().map(|v| [v.x, v.y]).collect();
        while points.len() > 1 && points[0] == points[points.len() - 1] {
            points.pop();
        }
        if points.len() < 3 {
            return None;
        }
        let area = ring_area(&points).abs();
        if !(area.is_finite() && area > 0.0) {
            return None;
        }
        Some(Outline { points, area })
    }

    /// The points of the ring, without the closing point.
    pub fn points(&self) -> &[[f64; 2]] {
        &self.points
    }

    /// The plan area of the ring.
    pub fn area(&self) -> f64 {
        self.area
    }

    /// The middle of the ring.
    pub fn centre(&self) -> [f64; 2] {
        let count = self.points.len().max(1) as f64;
        let mut e = 0.0;
        let mut n = 0.0;
        for point in &self.points {
            e += point[0];
            n += point[1];
        }
        [e / count, n / count]
    }

    /// The rectangle the ring covers.
    pub fn bounds(&self) -> Bounds {
        let mut bounds: Option<Bounds> = None;
        for point in &self.points {
            bounds = Some(match bounds {
                None => Bounds {
                    min_e: point[0],
                    min_n: point[1],
                    max_e: point[0],
                    max_n: point[1],
                },
                Some(b) => Bounds {
                    min_e: b.min_e.min(point[0]),
                    min_n: b.min_n.min(point[1]),
                    max_e: b.max_e.max(point[0]),
                    max_n: b.max_n.max(point[1]),
                },
            });
        }
        bounds.unwrap_or(Bounds {
            min_e: 0.0,
            min_n: 0.0,
            max_e: 0.0,
            max_n: 0.0,
        })
    }

    /// Whether a place is inside the ring.
    pub fn contains(&self, e: f64, n: f64) -> bool {
        let mut inside = false;
        let count = self.points.len();
        for k in 0..count {
            let (a, b) = (self.points[k], self.points[(k + 1) % count]);
            if (a[1] > n) != (b[1] > n) && e < a[0] + (n - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                inside = !inside;
            }
        }
        inside
    }
}

/// The settings of the search for the toe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToeSettings {
    /// The height above the base a part of the ground has to stand to be
    /// a pile.
    pub min_height: PileMinHeight,
    /// The smallest area a pile may have.
    pub min_area: PileMinArea,
    /// How far above the base the ground has to leave it before the toe is
    /// there.
    pub tolerance: ToeTolerance,
    /// How near two parts of a pile have to be to belong to one pile.
    pub link_radius: Radius,
    /// The width of a cell of the grid the points are grouped in.
    pub cell: CellSize,
    /// How far around a pile the surface is built.
    pub context_radius: Radius,
}

/// A pile of the yard.
#[derive(Clone, Debug)]
pub struct Pile {
    /// The toe of the pile: the outline where it leaves the base.
    pub toe: Outline,
    /// The points of the pile: those that stand more than the least height
    /// above the base.
    pub points: Vec<usize>,
}

/// The piles of the yard, found in the points.
///
/// The points are the ones the search looks at: the ground points of the
/// cloud, or every point of it. A part of the ground that stands more than
/// the least height above the base is a pile, and the points of one pile
/// that lie near each other belong to the same pile. The toe of a pile is
/// the outline where the ground leaves the base by more than the
/// tolerance.
pub fn find_piles(points: &[Point], base: &Base, settings: &ToeSettings) -> Vec<Pile> {
    let Some(origin) = origin_of(points) else {
        return Vec::new();
    };
    let index = GridIndex::build(points, settings.cell, origin);
    let high = material_above_base(points, base, settings.min_height);
    let groups = groups_of(points, &high, &index, settings.link_radius);
    let mut piles: Vec<Pile> = groups
        .into_iter()
        .filter_map(|group| {
            let toe = toe_of_group(points, base, &index, settings, &group)?;
            if toe.area() <= settings.min_area.get() {
                return None;
            }
            Some(Pile { toe, points: group })
        })
        .collect();
    // The piles in the order they lie in the yard.
    piles.sort_by(|a, b| {
        let (a, b) = (a.toe.centre(), b.toe.centre());
        a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1]))
    });
    piles
}

/// The points that stand more than the least height above the base: they
/// are the material of a pile.
///
/// The height of the base is the height of the ground the pile stands on,
/// so the height of a point above the base is the height of the material
/// on it. The height of the base itself says nothing about the material:
/// on a yard fifty metres above the datum every point of the yard would
/// be a pile, and the yard would be one pile of the whole yard.
fn material_above_base(
    points: &[Point],
    base: &Base,
    min_height: PileMinHeight,
) -> Vec<bool> {
    let heights = base.heights_at(points);
    points
        .iter()
        .zip(&heights)
        .map(|(point, height)| match height {
            Some(base_height) => point.h - base_height > min_height.get(),
            None => false,
        })
        .collect()
}

/// The points inside the outline.
pub fn points_inside(index: &GridIndex, points: &[Point], outline: &Outline) -> Vec<u32> {
    let bounds = outline.bounds();
    let (min_i, min_j) = index.cell_of(bounds.min_e, bounds.min_n);
    let (max_i, max_j) = index.cell_of(bounds.max_e, bounds.max_n);
    let mut out = Vec::new();
    for i in min_i..=max_i {
        for j in min_j..=max_j {
            for &point in index.cell_points(i, j) {
                let place = points[point as usize];
                if outline.contains(place.e, place.n) {
                    out.push(point);
                }
            }
        }
    }
    out
}

/// The points near the outline, within the given radius of its ring.
pub fn points_near(
    index: &GridIndex,
    points: &[Point],
    outline: &Outline,
    radius: Radius,
) -> Vec<u32> {
    let mut taken = vec![false; points.len()];
    let mut out: Vec<u32> = Vec::new();
    for ring_point in outline.points() {
        for point in index.within_radius_at(points, ring_point[0], ring_point[1], radius) {
            if !taken[point as usize] {
                taken[point as usize] = true;
                out.push(point);
            }
        }
    }
    out.sort_unstable();
    out
}

/// The toe of a group of points that belong to one pile.
fn toe_of_group(
    points: &[Point],
    base: &Base,
    index: &GridIndex,
    settings: &ToeSettings,
    group: &[usize],
) -> Option<Outline> {
    let context = context_of(points, index, settings.context_radius, group);
    let surface = surface_of(&context)?;
    // The height of the surface above the base is the height of the surface
    // with the base taken off, so the contour of that is the toe.
    let shifted = base.shifted(&surface);
    let level = settings.tolerance.get();
    let centre = centre_of(points, group);
    let mut rings: Vec<Outline> = shifted
        .contours(level)
        .into_iter()
        .filter(|(height, _)| (height - level).abs() <= 1e-9 * level.max(1.0))
        .filter_map(|(_, ring)| Outline::of_ring(&ring))
        .filter(|outline| outline.contains(centre[0], centre[1]))
        .collect();
    // The smallest ring that holds the pile is its toe.
    rings.sort_by(|a, b| a.area().total_cmp(&b.area()));
    rings.into_iter().next()
}

/// The groups of points that belong to one pile.
fn groups_of(
    points: &[Point],
    high: &[bool],
    index: &GridIndex,
    radius: Radius,
) -> Vec<Vec<usize>> {
    let mut links = Links::new(points.len());
    for i in 0..points.len() {
        if !high[i] {
            continue;
        }
        for other in index.within_radius(points, i, radius) {
            let other = other as usize;
            if high[other] && other != i {
                links.join(i, other);
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, is_high) in high.iter().enumerate() {
        if *is_high {
            let root = links.root(i);
            groups.entry(root).or_default().push(i);
        }
    }
    groups.into_values().collect()
}

/// The points around a group: the surface of the pile is built of them.
///
/// The ground is taken within the radius beyond the pile itself, not
/// within the radius of the points that stand high: the points of the
/// foot of a pile are lower than the ones of its top, and the ground
/// around the foot has to be in the surface, or the surface falls from the
/// pile to the ground over a long way and the toe lands in the wrong
/// place.
fn context_of(
    points: &[Point],
    index: &GridIndex,
    radius: Radius,
    group: &[usize],
) -> Vec<Point> {
    let mut bounds: Option<Bounds> = None;
    for &i in group {
        let point = points[i];
        bounds = Some(match bounds {
            None => Bounds {
                min_e: point.e,
                min_n: point.n,
                max_e: point.e,
                max_n: point.n,
            },
            Some(bounds) => Bounds {
                min_e: bounds.min_e.min(point.e),
                min_n: bounds.min_n.min(point.n),
                max_e: bounds.max_e.max(point.e),
                max_n: bounds.max_n.max(point.n),
            },
        });
    }
    let Some(mut bounds) = bounds else {
        return Vec::new();
    };
    let reach = radius.get();
    bounds.min_e -= reach;
    bounds.min_n -= reach;
    bounds.max_e += reach;
    bounds.max_n += reach;
    let (min_i, min_j) = index.cell_of(bounds.min_e, bounds.min_n);
    let (max_i, max_j) = index.cell_of(bounds.max_e, bounds.max_n);
    let mut out: Vec<usize> = Vec::new();
    for i in min_i..=max_i {
        for j in min_j..=max_j {
            for &point in index.cell_points(i, j) {
                out.push(point as usize);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out.into_iter().map(|i| points[i]).collect()
}

/// The surface of the points, as a triangulation of their own.
pub fn surface_of(points: &[Point]) -> Option<Tin> {
    let given: Vec<Vector3> = points
        .iter()
        .map(|point| Vector3::new(point.e, point.n, point.h))
        .collect();
    let definitions = [TinDefinition {
        operation: TinOperation::AddPoints(given),
    }];
    let (triangulation, hidden) = ocs_tin::build::build(&definitions)?;
    Some(Tin {
        vertices: triangulation.vertices,
        triangles: triangulation.triangles,
        drawn: hidden.iter().map(|h| !h).collect(),
    })
}

/// The middle of a group of points.
fn centre_of(points: &[Point], group: &[usize]) -> [f64; 2] {
    let count = group.len().max(1) as f64;
    let mut e = 0.0;
    let mut n = 0.0;
    for &i in group {
        e += points[i].e;
        n += points[i].n;
    }
    [e / count, n / count]
}

/// The origin the work of the cloud is counted from.
fn origin_of(points: &[Point]) -> Option<Origin> {
    Bounds::of_points(points).map(|bounds| bounds.centre())
}

/// The grid that finds the points of a cloud quickly.
pub fn index_of(points: &[Point], cell: CellSize) -> Option<GridIndex> {
    Some(GridIndex::build(points, cell, origin_of(points)?))
}

/// The plan area of a ring, positive whatever way the ring is drawn.
///
/// The places are taken from the first place of the ring before they are
/// summed, because the yard lies at real size coordinates: the products of
/// two eastings and two northings are of the order of a million million,
/// and the area is the small difference between them.
fn ring_area(ring: &[[f64; 2]]) -> f64 {
    let (e0, n0) = (ring[0][0], ring[0][1]);
    let mut sum = 0.0;
    for k in 0..ring.len() {
        let a = (ring[k][0] - e0, ring[k][1] - n0);
        let b = ring[(k + 1) % ring.len()];
        let b = (b[0] - e0, b[1] - n0);
        sum += a.0 * b.1 - b.0 * a.1;
    }
    sum / 2.0
}

/// Whether the ring crosses itself.
fn crosses_itself(ring: &[[f64; 2]]) -> bool {
    let count = ring.len();
    for i in 0..count {
        for j in (i + 1)..count {
            // The neighbours of an edge share an end with it, so they are
            // not a crossing.
            if j == i + 1 || (i == 0 && j == count - 1) {
                continue;
            }
            if segments_meet(ring[i], ring[(i + 1) % count], ring[j], ring[(j + 1) % count]) {
                return true;
            }
        }
    }
    false
}

/// Whether two segments cross, touch or lie on each other.
fn segments_meet(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let orient = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let (d1, d2) = (orient(a, b, c), orient(a, b, d));
    let (d3, d4) = (orient(c, d, a), orient(c, d, b));
    if (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0) && d1 != 0.0 && d2 != 0.0 && d3 != 0.0 && d4 != 0.0 {
        return true;
    }
    let within = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        r[0] >= p[0].min(q[0])
            && r[0] <= p[0].max(q[0])
            && r[1] >= p[1].min(q[1])
            && r[1] <= p[1].max(q[1])
    };
    (d1 == 0.0 && within(a, b, c))
        || (d2 == 0.0 && within(a, b, d))
        || (d3 == 0.0 && within(c, d, a))
        || (d4 == 0.0 && within(c, d, b))
}

/// The groups of points that belong together.
struct Links {
    parent: Vec<usize>,
}

impl Links {
    fn new(count: usize) -> Self {
        Links {
            parent: (0..count).collect(),
        }
    }

    fn root(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        if a != b {
            self.parent[b] = a;
        }
    }
}
