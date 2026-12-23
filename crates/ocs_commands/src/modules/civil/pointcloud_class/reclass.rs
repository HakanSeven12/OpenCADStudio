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

/// What a change of the stored class numbers does: the class the points get,
/// and which points.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueEdit {
    /// The LAS class number the chosen points get.
    pub target: u8,
    /// Only the points with one of these class numbers are changed.
    pub only: Option<Vec<u8>>,
    /// Only the points between these heights are changed.
    pub heights: Option<(f64, f64)>,
}

/// Give the points inside any of the polygons the new class number, in the
/// stored class numbers `values` (one per point of `positions`, which are
/// east, north and height). Numbers this module does not know are kept as
/// they are unless chosen. The changes come back as (place, number before),
/// so the edit can be taken back.
pub fn edit_values(positions: &[[f64; 3]], values: &mut [u8], polygons: &[Polygon], edit: &ValueEdit) -> Vec<(usize, u8)> {
    let mut changes = Vec::new();
    let boxes: Vec<(f64, f64, f64, f64)> = polygons
        .iter()
        .map(|p| {
            p.vertices().iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, v| (b.0.min(v.0), b.1.min(v.1), b.2.max(v.0), b.3.max(v.1)))
        })
        .collect();
    for (index, (p, value)) in positions.iter().zip(values.iter_mut()).enumerate() {
        if *value == edit.target {
            continue;
        }
        if edit.only.as_ref().is_some_and(|only| !only.contains(value)) {
            continue;
        }
        if edit.heights.is_some_and(|(low, high)| p[2] < low || p[2] > high) {
            continue;
        }
        let inside = polygons.iter().zip(&boxes).any(|(polygon, b)| p[0] >= b.0 && p[0] <= b.2 && p[1] >= b.1 && p[1] <= b.3 && polygon.contains(p[0], p[1]));
        if inside {
            changes.push((index, *value));
            *value = edit.target;
        }
    }
    changes
}

#[cfg(test)]
mod value_tests {
    use super::*;

    #[test]
    fn only_the_chosen_points_inside_change_and_the_edit_can_be_taken_back() {
        let (e, n) = (500_000.0, 6_900_000.0);
        let positions = [[e + 1.0, n + 1.0, 10.0], [e + 1.0, n + 1.0, 20.0], [e + 5.0, n + 5.0, 10.0], [e + 1.5, n + 1.5, 10.0], [e + 0.5, n + 0.5, 10.0]];
        let mut values = vec![5u8, 5, 5, 9, 2];
        let square = Polygon::new(vec![(e, n), (e + 2.0, n), (e + 2.0, n + 2.0), (e, n + 2.0)]);
        let edit = ValueEdit { target: 2, only: Some(vec![5, 9]), heights: Some((0.0, 15.0)) };
        let changes = edit_values(&positions, &mut values, &[square], &edit);
        // Inside and low: changed; high, outside or already ground: kept.
        assert_eq!(values, [2, 5, 5, 2, 2]);
        assert_eq!(changes, [(0, 5), (3, 9)]);
        for (index, before) in changes {
            values[index] = before;
        }
        assert_eq!(values, [5, 5, 5, 9, 2]);
    }
}
