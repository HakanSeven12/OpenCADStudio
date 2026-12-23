//! Change the class of the points inside a polygon.

use super::points::{Change, Class, Point};

/// A closed polygon in the ground plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Polygon {
    vertices: Vec<(f64, f64)>,
}

impl Polygon {
    /// # Panics
    /// Panics when fewer than three vertices are given.
    pub fn new(vertices: Vec<(f64, f64)>) -> Self {
        assert!(vertices.len() >= 3, "a polygon needs at least three corners");
        Self { vertices }
    }

    /// The corners of the polygon.
    pub fn vertices(&self) -> &[(f64, f64)] {
        &self.vertices
    }

    /// True when the position lies inside the polygon.
    ///
    /// A point on an edge counts as inside.
    pub fn contains(&self, e: f64, n: f64) -> bool {
        let mut inside = false;
        let count = self.vertices.len();
        for i in 0..count {
            let (x1, y1) = self.vertices[i];
            let (x2, y2) = self.vertices[(i + 1) % count];
            if on_edge(e, n, (x1, y1), (x2, y2)) {
                return true;
            }
            if (y1 > n) != (y2 > n) {
                let crossing = (x2 - x1) * (n - y1) / (y2 - y1) + x1;
                if e < crossing {
                    inside = !inside;
                }
            }
        }
        inside
    }
}

/// True when the position lies on the line between the two corners.
fn on_edge(e: f64, n: f64, a: (f64, f64), b: (f64, f64)) -> bool {
    let cross = (b.0 - a.0) * (n - a.1) - (b.1 - a.1) * (e - a.0);
    if cross.abs() > 1e-9 {
        return false;
    }
    e >= a.0.min(b.0) - 1e-9
        && e <= a.0.max(b.0) + 1e-9
        && n >= a.1.min(b.1) - 1e-9
        && n <= a.1.max(b.1) + 1e-9
}

/// What the reclassify call should do.
#[derive(Clone, Debug, PartialEq)]
pub struct ReclassOptions {
    /// The class the chosen points get.
    pub target: Class,
    /// Only the points with one of these classes are changed.
    pub only_classes: Option<Vec<Class>>,
    /// Only the points between these heights are changed.
    pub height_range: Option<(f64, f64)>,
}

impl ReclassOptions {
    /// A change of every point inside the polygon.
    pub fn new(target: Class) -> Self {
        Self {
            target,
            only_classes: None,
            height_range: None,
        }
    }

    /// The same options, but only for the given classes.
    pub fn only_classes(mut self, classes: Vec<Class>) -> Self {
        self.only_classes = Some(classes);
        self
    }

    /// The same options, but only between the given heights.
    pub fn height_range(mut self, from: f64, to: f64) -> Self {
        self.height_range = Some((from, to));
        self
    }
}

/// Give the points inside the polygon their new class.
///
/// The heights in the options are the heights of the points themselves, not
/// the heights above the ground. The changes are returned, so the work can be
/// taken back with `points::undo_changes`.
pub fn reclassify(
    points: &mut [Point],
    polygon: &Polygon,
    options: &ReclassOptions,
) -> Vec<Change> {
    let mut changes = Vec::new();
    for (index, point) in points.iter_mut().enumerate() {
        if !polygon.contains(point.e, point.n) {
            continue;
        }
        if let Some(classes) = &options.only_classes {
            if !classes.contains(&point.class) {
                continue;
            }
        }
        if let Some((from, to)) = options.height_range {
            if point.h < from || point.h > to {
                continue;
            }
        }
        if point.class == options.target {
            continue;
        }
        changes.push(Change {
            index,
            from: point.class,
            to: options.target,
        });
        point.class = options.target;
    }
    changes
}
