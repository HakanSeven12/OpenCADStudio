//! Made-up surfaces and alignments the tests are worked out on.

#![allow(dead_code)]

use ocs_tin::{Tin, Vector2, Vector3};

use crate::modules::civil::cutfill::alignment::{Alignment, RoadPoint};

/// A regular grid of triangles: `columns` by `rows` cells of `de` by
/// `dn`, starting at (`east0`, `north0`), the height at each point from
/// `height`.
pub(crate) fn grid_tin(
    east0: f64,
    north0: f64,
    columns: usize,
    rows: usize,
    de: f64,
    dn: f64,
    height: impl Fn(f64, f64) -> f64,
) -> Tin {
    let mut vertices = Vec::with_capacity((columns + 1) * (rows + 1));
    for j in 0..=rows {
        for i in 0..=columns {
            let e = east0 + i as f64 * de;
            let n = north0 + j as f64 * dn;
            vertices.push(Vector3::new(e, n, height(e, n)));
        }
    }
    let at = |i: usize, j: usize| j * (columns + 1) + i;
    let mut triangles = Vec::with_capacity(columns * rows * 2);
    for j in 0..rows {
        for i in 0..columns {
            triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    let count = triangles.len();
    Tin { vertices, triangles, drawn: vec![true; count] }
}

/// A flat surface at `level` over a grid.
pub(crate) fn flat_tin(east0: f64, north0: f64, columns: usize, rows: usize, de: f64, dn: f64, level: f64) -> Tin {
    grid_tin(east0, north0, columns, rows, de, dn, |_, _| level)
}

/// The corners of a square, anticlockwise, as plan points.
pub(crate) fn square_ring(east: f64, north: f64, size: f64) -> Vec<Vector2> {
    vec![
        Vector2::new(east, north),
        Vector2::new(east + size, north),
        Vector2::new(east + size, north + size),
        Vector2::new(east, north + size),
    ]
}

/// A made-up alignment: a straight, then an arc turning left, then a straight.
pub(crate) struct StraightAndArc {
    origin: [f64; 2],
    straight: f64,
    radius: f64,
    sweep: f64,
    last: f64,
}

impl StraightAndArc {
    /// The alignment starts at (`east`, `north`) heading east, runs
    /// `straight` metres, then turns left through `sweep` degrees on a
    /// circle of `radius`, then runs on for `last` metres.
    pub(crate) fn new(east: f64, north: f64, straight: f64, radius: f64, sweep_deg: f64, last: f64) -> StraightAndArc {
        StraightAndArc { origin: [east, north], straight, radius, sweep: sweep_deg.to_radians(), last }
    }

    fn arc_start(&self) -> f64 {
        self.straight
    }

    fn arc_length(&self) -> f64 {
        self.radius * self.sweep
    }
}

impl Alignment for StraightAndArc {
    fn start(&self) -> f64 {
        0.0
    }

    fn end(&self) -> f64 {
        self.straight + self.arc_length() + self.last
    }

    fn at(&self, chainage: f64) -> Option<RoadPoint> {
        if chainage < 0.0 || chainage > self.end() {
            return None;
        }
        let arc_start = self.arc_start();
        if chainage <= arc_start {
            let p = [self.origin[0] + chainage, self.origin[1]];
            return Some(RoadPoint { east: p[0], north: p[1], direction: [1.0, 0.0] });
        }
        if chainage <= arc_start + self.arc_length() {
            let s = chainage - arc_start;
            let phi = -std::f64::consts::FRAC_PI_2 + s / self.radius;
            let centre = [self.origin[0] + arc_start, self.origin[1] + self.radius];
            let p = [centre[0] + self.radius * phi.cos(), centre[1] + self.radius * phi.sin()];
            let direction = [-phi.sin(), phi.cos()];
            return Some(RoadPoint { east: p[0], north: p[1], direction });
        }
        let s = chainage - arc_start - self.arc_length();
        let phi = -std::f64::consts::FRAC_PI_2 + self.sweep;
        let centre = [self.origin[0] + arc_start, self.origin[1] + self.radius];
        let end = [centre[0] + self.radius * phi.cos(), centre[1] + self.radius * phi.sin()];
        let direction = [-phi.sin(), phi.cos()];
        Some(RoadPoint { east: end[0] + s * direction[0], north: end[1] + s * direction[1], direction })
    }

    fn curvature(&self, chainage: f64) -> f64 {
        let arc_start = self.arc_start();
        if chainage > arc_start && chainage < arc_start + self.arc_length() {
            1.0 / self.radius
        } else {
            0.0
        }
    }
}

/// A circle: the line turns left from the very first chainage, so the
/// curvature at its ends comes from the default of the alignment door.
pub(crate) struct Arc {
    origin: [f64; 2],
    radius: f64,
    length: f64,
}

impl Arc {
    /// The circle starts at (`east`, `north`) running north, turns left on
    /// a circle of `radius` metres and runs for `length` metres.
    pub(crate) fn new(east: f64, north: f64, radius: f64, length: f64) -> Arc {
        Arc { origin: [east, north], radius, length }
    }
}

impl Alignment for Arc {
    fn start(&self) -> f64 {
        0.0
    }

    fn end(&self) -> f64 {
        self.length
    }

    fn at(&self, chainage: f64) -> Option<RoadPoint> {
        if chainage < 0.0 || chainage > self.length {
            return None;
        }
        // The centre of the circle is to the left of the line.
        let angle = chainage / self.radius;
        let centre = [self.origin[0] - self.radius, self.origin[1]];
        let point = [
            centre[0] + self.radius * angle.cos(),
            centre[1] + self.radius * angle.sin(),
        ];
        let direction = [-angle.sin(), angle.cos()];
        Some(RoadPoint { east: point[0], north: point[1], direction })
    }
}

/// A square pyramid: four triangles from the corners to an apex in the middle.
pub(crate) fn pyramid_tin(east: f64, north: f64, size: f64, base: f64, height: f64) -> Tin {
    let half = size / 2.0;
    let vertices = vec![
        Vector3::new(east, north, base),
        Vector3::new(east + size, north, base),
        Vector3::new(east + size, north + size, base),
        Vector3::new(east, north + size, base),
        Vector3::new(east + half, north + half, base + height),
    ];
    let triangles = vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]];
    let count = triangles.len();
    Tin { vertices, triangles, drawn: vec![true; count] }
}
