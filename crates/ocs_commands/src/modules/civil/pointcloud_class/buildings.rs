//! Points that lie on a plane are marked as building.

use super::params::{BuildingFlatness, BuildingMinHeight, BuildingMinPoints, BuildingMinSize, Radius};
use super::plane::fit_plane;
use super::points::{Change, Class, GridIndex, Point};
use super::surface::GroundSurface;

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
pub fn detect_buildings(
    points: &mut [Point],
    surface: &GroundSurface,
    index: &GridIndex,
    settings: &BuildingSettings,
) -> Vec<Change> {
    let mut accepted = vec![false; points.len()];
    let mut neighbours: Vec<u32> = Vec::new();
    let mut group: Vec<(usize, Point)> = Vec::new();
    let mut plane_points: Vec<[f64; 3]> = Vec::new();
    let mut grown: Vec<(usize, Point)> = Vec::new();
    let mut in_group = vec![false; points.len()];

    for i in 0..points.len() {
        if accepted[i] || !is_candidate(points, i, surface, settings) {
            continue;
        }
        index.within_radius_into(points, i, settings.neighbourhood, &mut neighbours);
        group.clear();
        for &j in &neighbours {
            let j = j as usize;
            if is_candidate(points, j, surface, settings) {
                group.push((j, points[j]));
            }
        }
        if group.len() < settings.min_points.get() {
            continue;
        }

        // Fit the plane, throw the points that do not lie on it away and fit
        // again, until the plane stays the same.
        let mut plane = match fit_plane(&plane_points_of(&group)) {
            Some(plane) => plane,
            None => continue,
        };
        // The points around a building lie on one plane. A group that does
        // not lie on a plane is scattered, such as the canopy of a tree, and
        // it is not a building. The fit is thrown away when the group is
        // scattered.
        if plane.rms > settings.flatness.get() {
            continue;
        }
        let mut keep: Vec<(usize, Point)> = Vec::new();
        for _ in 0..settings.min_points.get() {
            keep.clear();
            for (index_of_point, point) in &group {
                if plane.distance(&[point.e, point.n, point.h]) <= settings.flatness.get() {
                    keep.push((*index_of_point, *point));
                }
            }
            if keep.len() < settings.min_points.get() {
                break;
            }
            let next = match fit_plane(&plane_points_of(&keep)) {
                Some(next) => next,
                None => break,
            };
            let moved = (next.normal[0] - plane.normal[0]).abs()
                + (next.normal[1] - plane.normal[1]).abs()
                + (next.normal[2] - plane.normal[2]).abs()
                + (next.rms - plane.rms).abs();
            plane = next;
            if moved < 1e-6 {
                break;
            }
        }
        if keep.len() < settings.min_points.get() || plane.rms > settings.flatness.get() {
            continue;
        }

        // Grow the group over the plane, so that the whole roof is one piece
        // and the size of the fit is the size of the roof.
        for value in in_group.iter_mut() {
            *value = false;
        }
        grown.clear();
        for (index_of_point, point) in &keep {
            in_group[*index_of_point] = true;
            grown.push((*index_of_point, *point));
        }
        let mut changed = true;
        while changed {
            changed = false;
            for (index_of_point, _) in grown.clone() {
                index.within_radius_into(points, index_of_point, settings.neighbourhood, &mut neighbours);
                for &j in &neighbours {
                    let j = j as usize;
                    if in_group[j] || !is_candidate(points, j, surface, settings) {
                        continue;
                    }
                    let other = points[j];
                    if plane.distance(&[other.e, other.n, other.h]) <= settings.flatness.get() {
                        in_group[j] = true;
                        grown.push((j, other));
                        changed = true;
                    }
                }
            }
        }
        if grown.len() < settings.min_points.get() {
            continue;
        }

        // The size is measured over the whole group, so a roof that is larger
        // than the neighbourhood still counts.
        plane_points.clear();
        for (_, point) in &grown {
            plane_points.push([point.e, point.n, point.h]);
        }
        let whole = match fit_plane(&plane_points) {
            Some(whole) => whole,
            None => continue,
        };
        if whole.diameter < settings.min_size.get() || whole.rms > settings.flatness.get() {
            continue;
        }
        for (index_of_point, _) in &grown {
            accepted[*index_of_point] = true;
        }
    }

    let mut changes = Vec::new();
    for i in 0..points.len() {
        if accepted[i] && points[i].class != Class::Building {
            changes.push(Change {
                index: i,
                from: points[i].class,
                to: Class::Building,
            });
            points[i].class = Class::Building;
        }
    }
    changes
}

/// The points of a group in the form the plane fit wants.
fn plane_points_of(group: &[(usize, Point)]) -> Vec<[f64; 3]> {
    group.iter().map(|(_, point)| [point.e, point.n, point.h]).collect()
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
