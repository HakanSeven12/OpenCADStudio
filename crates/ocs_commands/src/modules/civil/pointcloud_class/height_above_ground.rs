//! The height of every point above the ground, and the vegetation bands.

use super::points::{Change, Class, Point};
use super::surface::GroundSurface;

/// A band of heights above ground that share one class.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct HeightBand {
    /// The lowest height above ground in the band.
    pub from: f64,
    /// The highest height above ground in the band.
    pub to: f64,
    /// The class given to points inside the band.
    pub class: Class,
}

impl HeightBand {
    /// # Panics
    /// Panics when the band starts above its end.
    pub fn new(from: f64, to: f64, class: Class) -> Self {
        assert!(from <= to, "a band starts below its end");
        Self { from, to, class }
    }
}

/// The bands that sort the vegetation by height above ground.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightBands {
    bands: Vec<HeightBand>,
}

impl HeightBands {
    /// The bands, sorted from the lowest to the highest.
    pub fn new(mut bands: Vec<HeightBand>) -> Self {
        bands.sort_by(|a, b| a.from.partial_cmp(&b.from).unwrap_or(std::cmp::Ordering::Equal));
        Self { bands }
    }

    /// The bands.
    pub fn bands(&self) -> &[HeightBand] {
        &self.bands
    }

    /// The class for a height above ground, if a band holds it.
    pub fn class_for(&self, height: f64) -> Option<Class> {
        let last = self.bands.len().saturating_sub(1);
        for (i, band) in self.bands.iter().enumerate() {
            let inside =
                height >= band.from && (height < band.to || (i == last && height <= band.to));
            if inside {
                return Some(band.class);
            }
        }
        None
    }
}

/// The height of every point above the ground surface.
///
/// A point that lies outside the surface gets no height.
pub fn height_above_ground(points: &[Point], surface: &GroundSurface) -> Vec<Option<f64>> {
    points
        .iter()
        .map(|p| surface.height_at(p.e, p.n).map(|ground| p.h - ground))
        .collect()
}

/// The class of every point by the bands above ground.
pub fn classes_by_bands(
    points: &[Point],
    surface: &GroundSurface,
    bands: &HeightBands,
) -> Vec<Option<Class>> {
    height_above_ground(points, surface)
        .iter()
        .map(|height| height.and_then(|value| bands.class_for(value)))
        .collect()
}

/// Give the points that have no class yet the class of their band.
///
/// The points that already carry a class, such as ground or noise, keep it.
pub fn apply_bands(
    points: &mut [Point],
    surface: &GroundSurface,
    bands: &HeightBands,
) -> Vec<Change> {
    let wanted = classes_by_bands(points, surface, bands);
    let mut changes = Vec::new();
    for (i, class) in wanted.iter().enumerate() {
        let class = match class {
            Some(class) => *class,
            None => continue,
        };
        if points[i].class != Class::Unclassified {
            continue;
        }
        changes.push(Change {
            index: i,
            from: points[i].class,
            to: class,
        });
        points[i].class = class;
    }
    changes
}
