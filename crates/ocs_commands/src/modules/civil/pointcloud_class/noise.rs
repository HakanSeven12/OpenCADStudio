//! Statistical outliers, isolated points and the noise classes.

use super::params::{
    MinNeighbours, NeighbourCount, NoiseDrop, NoiseHighMargin, NoiseLowMargin, NoiseRounds,
    Radius, SigmaMultiple,
};
use super::points::{Change, Class, Point};
use super::surface::GroundSurface;
use super::tree::{space, Tree};
use super::watch::Watch;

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

/// What the search for the neighbours found for every point of the cloud.
#[derive(Clone, Debug, Default)]
pub struct Neighbourhood {
    /// The mean distance to the nearest neighbours. A point with fewer
    /// neighbours than asked for uses the ones it has, and a point without
    /// any gets no distance.
    pub means: Vec<Option<f64>>,
    /// True for a point with too few neighbours inside the radius. The radius
    /// is measured in three dimensions, so a point that floats far above the
    /// ground is alone even when the ground lies straight below it.
    pub alone: Vec<bool>,
    /// True for a point that sits more than the given distance below the
    /// middle of its nearest neighbours. Such a point would otherwise hold
    /// the cloth down.
    pub low: Vec<bool>,
}

/// Look at the neighbours of every point, with progress and Cancel (None when
/// stopped).
///
/// The nearest neighbours are the nearest ones in space among the points
/// within the radius in plan. They are found once, and answer all three
/// questions.
pub fn look_around(tree: &Tree, points: usize, settings: &NoiseSettings, watch: &Watch) -> Option<Neighbourhood> {
    let (radius, most) = (settings.radius.get(), settings.neighbours.get());
    let (enough, reach) = (settings.min_neighbours.get(), radius * radius);
    type Buffers = (Vec<(f64, u32)>, Vec<f64>);
    let found = tree.each(watch, Buffers::default, |(near, heights), me| {
        tree.nearest(me, radius, most, near);
        let at = tree.spots[me].at;
        let close = near.iter().filter(|(_, k)| space(&tree.spots[*k as usize].at, &at) <= reach).count();
        // Only when all of the nearest are close there may be more of them.
        let alone = close < enough && (close < most || !tree.has_near(me, radius, enough));
        if near.is_empty() {
            return (None, alone, false);
        }
        let mean = near.iter().map(|(away, _)| *away).sum::<f64>() / near.len() as f64;
        heights.clear();
        heights.extend(near.iter().map(|(_, k)| tree.spots[*k as usize].at[2]));
        heights.sort_by(f64::total_cmp);
        let low = at[2] < heights[heights.len() / 2] - settings.drop.get();
        (Some(mean), alone, low)
    })?;
    // A point without a number for a coordinate has no neighbours.
    let mut out = Neighbourhood { means: vec![None; points], alone: vec![enough > 0; points], low: vec![false; points] };
    for (spot, (mean, alone, low)) in tree.spots.iter().zip(found) {
        let i = spot.i as usize;
        (out.means[i], out.alone[i], out.low[i]) = (mean, alone, low);
    }
    Some(out)
}

/// The points that sit much further from their neighbours than the rest.
///
/// `means` are the mean distances to the nearest neighbours, and the points whose mean distance is more than the given number of
/// standard deviations above the average of all those distances are outliers.
///
/// The search is repeated the given number of times. Each time the worst
/// points are left out of the average and the spread, so that a few points
/// that float far above the cloud do not hide the points that hang below it.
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
