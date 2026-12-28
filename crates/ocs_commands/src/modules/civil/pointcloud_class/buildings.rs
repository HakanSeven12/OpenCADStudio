//! Points that lie on a plane are marked as building.

use super::grow::Growth;
use super::params::{BuildingFlatness, BuildingMinHeight, BuildingMinPoints, BuildingMinSize, Radius};
use super::plane::{fit_plane, Plane};
use super::points::{Change, Class, Point};
use super::sums::{Slab, Sums};
use super::surface::GroundSurface;
use super::tree::Tree;
use super::watch::Watch;
use std::collections::HashMap;

/// The settings of the building search.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BuildingSettings {
    /// The height above ground where the search starts.
    pub min_height: BuildingMinHeight,
    /// The radius in which the neighbours are gathered for the plane fit.
    pub neighbourhood: Radius,
    /// The largest distance a point may keep from the fitted plane.
    pub flatness: BuildingFlatness,
    /// The smallest size the fitted plane may have.
    pub min_size: BuildingMinSize,
    /// The smallest number of points a fitted plane needs.
    pub min_points: BuildingMinPoints,
}

impl BuildingSettings {
    /// The settings as lines for a report.
    pub fn describe(&self) -> Vec<(String, String)> {
        vec![
            (
                "building min height".to_string(),
                format!("{:.3}", self.min_height.get()),
            ),
            (
                "building neighbourhood".to_string(),
                format!("{:.3}", self.neighbourhood.get()),
            ),
            (
                "building flatness".to_string(),
                format!("{:.3}", self.flatness.get()),
            ),
            (
                "building min size".to_string(),
                format!("{:.3}", self.min_size.get()),
            ),
            (
                "building min points".to_string(),
                self.min_points.get().to_string(),
            ),
        ]
    }
}

/// Mark the points that lie on a flat plane as building.
///
/// A point that stands high enough above the ground is a candidate. The
/// neighbours of a candidate inside the given radius are fitted with one plane
/// by least squares. The points that keep within the given flatness of that
/// plane stay in the fit and the plane is fitted again with them, until the
/// plane no longer moves. The fit has to stay flat, and the points that lie
/// on the plane are then grown outwards so that the whole roof is one piece.
///
/// The size of a fit is the width of the whole group, so a roof that is
/// larger than the neighbourhood is found as well.
///
/// This first version misses:
/// - buildings that stay below the height where the search starts,
/// - roofs that are not one plane, such as a hip roof or a roof with a ridge,
/// - roofs that carry vegetation, because the vegetation breaks the fit,
/// - walls, because a wall is not flat enough sideways or not high enough,
/// - small buildings, when they are smaller than the smallest size.
///
/// It also does not draw an outline of the building and it does not fill the
/// roof: only the points that were found are given the class.
///
/// The answer is that of one point after the other in the order of the cloud,
/// each one fitted and grown on its own, but for one thing: a large group
/// is not grown again for a point whose plane is the same as the one it was
/// grown on, but for a twentieth of the flatness.
pub fn detect_buildings(
    points: &mut [Point],
    tree: &Tree,
    surface: &GroundSurface,
    settings: &BuildingSettings,
    watch: &Watch,
) -> Option<Vec<Change>> {
    use rayon::prelude::*;
    let candidates = {
        let points: &[Point] = points;
        tree.each(&watch.part(0.0, 0.05), || (), |(), k| is_candidate(points, tree.spots[k].i as usize, surface, settings))?
    };
    let mut todo = tree.places(points.len());
    todo.retain(|&place| place != u32::MAX && candidates[place as usize]);
    let mut growth = Growth::new(tree, &candidates, settings.neighbourhood.get());
    let sums = Sums::new(tree, candidates.clone());

    // Both by the place in the tree.
    let mut accepted = vec![false; tree.spots.len()];
    let mut known = Known::new(settings);
    let mut xyz: Vec<[f64; 3]> = Vec::new();

    let watch = watch.part(0.05, 1.0);
    for start in (0..todo.len()).step_by(BLOCK) {
        let block = &todo[start..(start + BLOCK).min(todo.len())];
        // The plane of each point that is worth growing a group from, and the
        // nearest of the points the group starts with.
        let fits: Vec<Option<(Slab, Slab, usize)>> = block
            .par_iter()
            .map(|&place| {
                let at = &tree.spots[place as usize].at;
                let (first, over) = if accepted[place as usize] { None } else { flat_near(&sums, at, settings) }?;
                let near = tree.nearest_in_plan(at, settings.neighbourhood.get(), |id| growth.has_any(id), |k| candidates[k] && first.holds(&tree.spots[k].at))?;
                (!known.has(&tree.spots[near].at, &over.plane, 0)).then_some((first, over, near))
            })
            .collect();
        let before = known.groups.len() as u32;
        for (&place, fit) in block.iter().zip(&fits) {
            if watch.stopped() {
                return None;
            }
            let place = place as usize;
            let Some((first, over, near)) = fit else { continue };
            if accepted[place] || known.has(&tree.spots[*near].at, &over.plane, before) {
                continue;
            }
            growth.start(&tree.spots[place].at, first);
            let group = growth.over(over);
            // The size is measured over the whole group, so a roof that is
            // larger than the neighbourhood still counts.
            xyz.clear();
            xyz.extend(group.iter().map(|&k| tree.spots[k as usize].at));
            let whole = fit_plane(&xyz).filter(|whole| xyz.len() >= settings.min_points.get() && whole.rms <= settings.flatness.get());
            if let Some(whole) = whole {
                if whole.diameter >= settings.min_size.get() {
                    group.iter().for_each(|&k| accepted[k as usize] = true);
                }
                if xyz.len() >= LARGE {
                    known.add(over.plane, &xyz);
                }
            }
            growth.clear();
        }
        watch.at((start + block.len()) as f64 / todo.len() as f64);
    }

    let mut found = vec![false; points.len()];
    for (spot, accepted) in tree.spots.iter().zip(accepted) {
        found[spot.i as usize] = accepted;
    }
    let mut changes = Vec::new();
    for (i, point) in points.iter_mut().enumerate() {
        if found[i] && point.class != Class::Building {
            changes.push(Change {
                index: i,
                from: point.class,
                to: Class::Building,
            });
            point.class = Class::Building;
        }
    }
    Some(changes)
}

/// How many points are fitted in parallel before the groups are grown. A
/// step of the work, not a value of a job.
const BLOCK: usize = 1 << 12;

/// From how many points on a group is remembered. A smaller one is grown
/// again for each point that would grow it.
const LARGE: usize = 2000;

/// Two planes are the same for a group when they are no farther apart in it
/// than this share of the flatness.
const SAME: f64 = 0.05;

/// A group that was grown, on its plane and inside its box.
struct Group {
    plane: Plane,
    middle: [f64; 3],
    half: [f64; 3],
}

/// The large groups that were grown, by the cells of a grid their points are
/// in.
struct Known {
    groups: Vec<Group>,
    cells: HashMap<(i64, i64), Vec<u32>>,
    cell: f64,
    /// How far apart two planes that are the same may be.
    most: f64,
}

impl Known {
    fn new(settings: &BuildingSettings) -> Self {
        Self { groups: Vec::new(), cells: HashMap::new(), cell: settings.neighbourhood.get(), most: settings.flatness.get() * SAME }
    }

    fn cell_of(&self, at: &[f64; 3]) -> (i64, i64) {
        ((at[0] / self.cell).floor() as i64, (at[1] / self.cell).floor() as i64)
    }

    fn add(&mut self, plane: Plane, points: &[[f64; 3]]) {
        let id = self.groups.len() as u32;
        let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let mut last = None;
        for at in points {
            for k in 0..3 {
                min[k] = min[k].min(at[k]);
                max[k] = max[k].max(at[k]);
            }
            let cell = Some(self.cell_of(at));
            if std::mem::replace(&mut last, cell) == cell {
                continue;
            }
            let ids = self.cells.entry(self.cell_of(at)).or_default();
            if ids.last() != Some(&id) {
                ids.push(id);
            }
        }
        self.groups.push(Group {
            plane,
            middle: std::array::from_fn(|k| (min[k] + max[k]) / 2.0),
            half: std::array::from_fn(|k| (max[k] - min[k]) / 2.0),
        });
    }

    /// True when a group with points beside `at`, number `from` or a later
    /// one, lay on this plane.
    fn has(&self, at: &[f64; 3], plane: &Plane, from: u32) -> bool {
        self.cells
            .get(&self.cell_of(at))
            .is_some_and(|ids| ids.iter().rev().take_while(|id| **id >= from).any(|&id| self.same(&self.groups[id as usize], plane)))
    }

    /// Whether the two planes are the same all over the box of the group.
    fn same(&self, group: &Group, plane: &Plane) -> bool {
        let away = |p: &Plane| (0..3).map(|k| (group.middle[k] - p.origin[k]) * p.normal[k]).sum::<f64>();
        let along = (0..3).map(|k| plane.normal[k] * group.plane.normal[k]).sum::<f64>();
        let turned = if along < 0.0 { -1.0 } else { 1.0 };
        // They are the farthest apart in a corner of the box.
        let mut apart = (away(plane) - turned * away(&group.plane)).abs();
        for k in 0..3 {
            apart += (plane.normal[k] - turned * group.plane.normal[k]).abs() * group.half[k];
        }
        apart <= self.most
    }
}

/// The plane the candidates around a place lie on: the slab of the points
/// that made it, and its own. None when they lie on no plane.
fn flat_near(sums: &Sums, at: &[f64; 3], settings: &BuildingSettings) -> Option<(Slab, Slab)> {
    let (radius, most, least) = (settings.neighbourhood.get(), settings.flatness.get(), settings.min_points.get());
    let near = sums.near(at, radius, None);
    // The points around a building lie on one plane. A group that does not
    // lie on a plane is scattered, such as the canopy of a tree, and it is
    // not a building. The fit is thrown away when the group is scattered.
    let mut plane = near.plane().filter(|plane| near.count() >= least && plane.rms <= most)?;
    // Throw the points that do not lie on the plane away and fit again, until
    // the plane stays the same.
    let mut kept = (0, Slab { plane, most });
    for _ in 0..least {
        let slab = Slab { plane, most };
        let near = sums.near(at, radius, Some(&slab));
        kept = (near.count(), slab);
        let Some(next) = near.plane().filter(|_| near.count() >= least) else { break };
        let moved = (next.normal[0] - plane.normal[0]).abs()
            + (next.normal[1] - plane.normal[1]).abs()
            + (next.normal[2] - plane.normal[2]).abs()
            + (next.rms - plane.rms).abs();
        plane = next;
        if moved < 1e-6 {
            break;
        }
    }
    (kept.0 >= least && plane.rms <= most).then_some((kept.1, Slab { plane, most }))
}

/// True when the point stands high enough above the ground to be a building.
fn is_candidate(
    points: &[Point],
    index: usize,
    surface: &GroundSurface,
    settings: &BuildingSettings,
) -> bool {
    let point = points[index];
    if matches!(point.class, Class::LowNoise | Class::HighNoise) {
        return false;
    }
    match surface.height_at(point.e, point.n) {
        Some(ground) => point.h - ground > settings.min_height.get(),
        None => false,
    }
}
