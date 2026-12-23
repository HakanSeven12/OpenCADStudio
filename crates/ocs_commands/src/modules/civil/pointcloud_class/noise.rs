//! Statistical outliers, isolated points and the noise classes.

use super::params::{
    MinNeighbours, NeighbourCount, NoiseDrop, NoiseHighMargin, NoiseLowMargin, NoiseRounds,
    Radius, SigmaMultiple,
};
use super::points::{Change, Class, GridIndex, Point};
use super::surface::GroundSurface;
use super::watch::{per_point, Watch};

/// The share of the mean distance below which the spread counts as nothing.
///
/// This is about floating point, not about the size of the cloud.
const DEGENERATE_SCALE: f64 = 1e-9;

/// The settings of the noise search.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct NoiseSettings {
    /// How many neighbours a point is compared with.
    pub neighbours: NeighbourCount,
    /// How many standard deviations away the mean distance may sit.
    pub sigma: SigmaMultiple,
    /// The radius in which the neighbours are looked for.
    pub radius: Radius,
    /// How many neighbours a point needs inside the radius.
    pub min_neighbours: MinNeighbours,
    /// How many times the outlier search throws away the worst points and
    /// starts again.
    pub rounds: NoiseRounds,
    /// How far below the ground a point must sit to count as low noise.
    pub low_margin: NoiseLowMargin,
    /// How far above the ground a point must sit to count as high noise.
    pub high_margin: NoiseHighMargin,
    /// How far below its neighbours a point must sit to count as a low
    /// outlier.
    pub drop: NoiseDrop,
}

impl NoiseSettings {
    /// The settings as lines for a report.
    pub fn describe(&self) -> Vec<(String, String)> {
        vec![
            ("noise neighbours".to_string(), self.neighbours.get().to_string()),
            ("noise sigma".to_string(), format!("{:.2}", self.sigma.get())),
            ("noise radius".to_string(), format!("{:.3}", self.radius.get())),
            (
                "noise min neighbours".to_string(),
                self.min_neighbours.get().to_string(),
            ),
            (
                "noise rounds".to_string(),
                self.rounds.get().to_string(),
            ),
            (
                "noise low margin".to_string(),
                format!("{:.3}", self.low_margin.get()),
            ),
            (
                "noise high margin".to_string(),
                format!("{:.3}", self.high_margin.get()),
            ),
            ("noise drop".to_string(), format!("{:.3}", self.drop.get())),
        ]
    }
}

/// The mean distance to the nearest neighbours of every point.
///
/// A point with fewer neighbours than asked for uses the ones it has. A point
/// without any neighbour gets no distance.
pub fn mean_neighbour_distance(
    points: &[Point],
    index: &GridIndex,
    neighbours: NeighbourCount,
    radius: Radius,
) -> Vec<Option<f64>> {
    mean_neighbour_distance_watched(points, index, neighbours, radius, &Watch::never())
        .unwrap_or_default()
}

/// [`mean_neighbour_distance`], with progress and Cancel (None when stopped).
pub fn mean_neighbour_distance_watched(
    points: &[Point],
    index: &GridIndex,
    neighbours: NeighbourCount,
    radius: Radius,
    watch: &Watch,
) -> Option<Vec<Option<f64>>> {
    per_point(points.len(), watch, Scratch::default, |scratch, i| {
        let found = scratch.nearest(points, index, i, radius, neighbours.get())?;
        let sum: f64 = found.iter().map(|(d, _, _)| *d).sum();
        Some(sum / found.len() as f64)
    })
}

/// The buffers one thread keeps between the points it looks at.
#[derive(Default)]
struct Scratch {
    buf: Vec<u32>,
    found: Vec<(f64, u32, u32)>,
}

impl Scratch {
    /// The nearest `k` neighbours of point `i` within the radius (fewer when
    /// it has fewer), nearest first: distance, place in the search, index.
    /// Equal distances keep the order of the search, as a stable sort of all
    /// of them would, so the answer does not depend on the threads.
    fn nearest(
        &mut self,
        points: &[Point],
        index: &GridIndex,
        i: usize,
        radius: Radius,
        k: usize,
    ) -> Option<&[(f64, u32, u32)]> {
        index.within_radius_into(points, i, radius, &mut self.buf);
        self.found.clear();
        let p = points[i];
        for (place, &j) in self.buf.iter().enumerate() {
            if j as usize == i {
                continue;
            }
            let q = points[j as usize];
            let de = q.e - p.e;
            let dn = q.n - p.n;
            let dh = q.h - p.h;
            self.found
                .push(((de * de + dn * dn + dh * dh).sqrt(), place as u32, j));
        }
        if self.found.is_empty() {
            return None;
        }
        let order = |a: &(f64, u32, u32), b: &(f64, u32, u32)| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
        };
        let take = k.min(self.found.len());
        if take < self.found.len() {
            self.found.select_nth_unstable_by(take - 1, order);
        }
        let nearest = &mut self.found[..take];
        nearest.sort_by(order);
        Some(nearest)
    }
}

/// The points that sit much further from their neighbours than the rest.
///
/// The mean distance to the nearest neighbours is worked out for every point
/// and the points whose mean distance is more than the given number of
/// standard deviations above the average of all those distances are outliers.
///
/// The search is repeated the given number of times. Each time the worst
/// points are left out of the average and the spread, so that a few points
/// that float far above the cloud do not hide the points that hang below it.
pub fn statistical_outliers(
    points: &[Point],
    index: &GridIndex,
    neighbours: NeighbourCount,
    sigma: SigmaMultiple,
    radius: Radius,
    rounds: NoiseRounds,
) -> Vec<bool> {
    let means = mean_neighbour_distance(points, index, neighbours, radius);
    outliers_of(&means, sigma, rounds)
}

/// The outliers among the mean neighbour distances `means`: the second half
/// of [`statistical_outliers`].
pub fn outliers_of(means: &[Option<f64>], sigma: SigmaMultiple, rounds: NoiseRounds) -> Vec<bool> {
    let mut outliers = vec![false; means.len()];
    let mut keep = vec![true; means.len()];

    for _ in 0..rounds.get() {
        let values: Vec<f64> = means
            .iter()
            .zip(&keep)
            .filter(|(_, live)| **live)
            .filter_map(|(m, _)| *m)
            .collect();
        if values.len() < 2 {
            break;
        }
        let count = values.len() as f64;
        let mean = values.iter().sum::<f64>() / count;
        let spread = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / count;
        let scale = spread.sqrt();
        // A cloud whose neighbour distances are all the same has no scale to
        // compare against. The search stops there instead of throwing away
        // half of the cloud. The number is a floating point limit, not a
        // distance that depends on the job.
        if scale <= mean * DEGENERATE_SCALE {
            break;
        }
        let limit = mean + sigma.get() * scale;
        for i in 0..means.len() {
            if !keep[i] {
                continue;
            }
            if let Some(value) = means[i] {
                if value > limit {
                    outliers[i] = true;
                    keep[i] = false;
                }
            }
        }
    }
    outliers
}

/// The points with too few neighbours inside a radius.
///
/// The radius is measured in three dimensions, so a point that floats far
/// above the ground is alone even when the ground lies straight below it.
pub fn isolated_points(
    points: &[Point],
    index: &GridIndex,
    radius: Radius,
    min_neighbours: MinNeighbours,
) -> Vec<bool> {
    isolated_points_watched(points, index, radius, min_neighbours, &Watch::never())
        .unwrap_or_default()
}

/// [`isolated_points`], with progress and Cancel (None when stopped).
pub fn isolated_points_watched(
    points: &[Point],
    index: &GridIndex,
    radius: Radius,
    min_neighbours: MinNeighbours,
    watch: &Watch,
) -> Option<Vec<bool>> {
    let limit = radius.get() * radius.get();
    per_point(points.len(), watch, Vec::new, |buf, i| {
        index.within_radius_into(points, i, radius, buf);
        let count = buf
            .iter()
            .filter(|&&j| j as usize != i)
            .filter(|&&j| {
                let q = points[j as usize];
                let de = q.e - points[i].e;
                let dn = q.n - points[i].n;
                let dh = q.h - points[i].h;
                de * de + dn * dn + dh * dh <= limit
            })
            .count();
        count < min_neighbours.get()
    })
}

/// The points that hang below the cloud.
///
/// A point that sits more than the given distance below the middle of its
/// nearest neighbours is a low outlier. Such a point would otherwise hold the
/// cloth down, because the cloth takes the lowest point of its neighbourhood
/// as the ground.
pub fn low_outliers(
    points: &[Point],
    index: &GridIndex,
    neighbours: NeighbourCount,
    radius: Radius,
    drop: NoiseDrop,
) -> Vec<bool> {
    low_outliers_watched(points, index, neighbours, radius, drop, &Watch::never())
        .unwrap_or_default()
}

/// [`low_outliers`], with progress and Cancel (None when stopped).
pub fn low_outliers_watched(
    points: &[Point],
    index: &GridIndex,
    neighbours: NeighbourCount,
    radius: Radius,
    drop: NoiseDrop,
    watch: &Watch,
) -> Option<Vec<bool>> {
    per_point(points.len(), watch, Scratch::default, |scratch, i| {
        let Some(found) = scratch.nearest(points, index, i, radius, neighbours.get()) else {
            return false;
        };
        let mut heights: Vec<f64> = found
            .iter()
            .map(|(_, _, j)| points[*j as usize].h)
            .filter(|h| h.is_finite())
            .collect();
        if heights.is_empty() {
            return false;
        }
        heights.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let middle = heights[heights.len() / 2];
        points[i].h < middle - drop.get()
    })
}

/// Give the points below the ground and the points above the cloud their
/// noise classes.
///
/// Only the points in the suspect list are looked at, because a tree is high
/// above the ground as well. A suspect point that sits more than the low
/// margin below the ground surface becomes low noise, and a suspect point
/// that sits more than the high margin above the ground surface becomes high
/// noise.
///
/// A point that has many neighbours is no noise, whatever its height: a
/// tree has many neighbours and stands high above the ground, but it is a
/// tree. So a point has to be alone as well before it gets a noise class.
pub fn classify_noise(
    points: &mut [Point],
    surface: &GroundSurface,
    suspect: &[bool],
    alone: &[bool],
    settings: &NoiseSettings,
) -> Vec<Change> {
    let mut changes = Vec::new();
    for i in 0..points.len() {
        if i >= suspect.len() || !suspect[i] {
            continue;
        }
        if i >= alone.len() || !alone[i] {
            continue;
        }
        let point = points[i];
        if !point.e.is_finite() || !point.n.is_finite() || !point.h.is_finite() {
            continue;
        }
        let class = match surface.height_at(point.e, point.n) {
            Some(ground) => {
                if point.h < ground - settings.low_margin.get() {
                    Some(Class::LowNoise)
                } else if point.h > ground + settings.high_margin.get() {
                    Some(Class::HighNoise)
                } else {
                    None
                }
            }
            None => None,
        };
        let class = match class {
            Some(class) => class,
            None => continue,
        };
        if point.class == class {
            continue;
        }
        changes.push(Change {
            index: i,
            from: point.class,
            to: class,
        });
        points[i].class = class;
    }
    changes
}
