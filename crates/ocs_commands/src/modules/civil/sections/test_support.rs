//! Made-up alignments and surfaces near E 500000, N 6900000.

#![allow(dead_code)]

use ocs_tin::{Tin, Vector3};

use super::section::Surface;
use crate::modules::civil::cutfill::alignment::{Alignment, RoadPoint};

pub(crate) const E0: f64 = 500_000.0;
pub(crate) const N0: f64 = 6_900_000.0;

/// A straight heading east from (E0, N0), `length` long.
pub(crate) struct Straight(pub f64);

impl Alignment for Straight {
    fn start(&self) -> f64 {
        0.0
    }
    fn end(&self) -> f64 {
        self.0
    }
    fn at(&self, c: f64) -> Option<RoadPoint> {
        (0.0..=self.0).contains(&c).then_some(RoadPoint { east: E0 + c, north: N0, direction: [1.0, 0.0] })
    }
}

/// An arc of `radius` from (E0, N0) heading north, `length` long, turning
/// left (`left`) or right: its centre is at (E0 -+ radius, N0).
pub(crate) struct Circle {
    pub radius: f64,
    pub length: f64,
    pub left: bool,
}

impl Circle {
    pub(crate) fn centre(&self) -> [f64; 2] {
        [if self.left { E0 - self.radius } else { E0 + self.radius }, N0]
    }
}

impl Alignment for Circle {
    fn start(&self) -> f64 {
        0.0
    }
    fn end(&self) -> f64 {
        self.length
    }
    fn at(&self, c: f64) -> Option<RoadPoint> {
        if !(0.0..=self.length).contains(&c) {
            return None;
        }
        let [ce, cn] = self.centre();
        let a = c / self.radius;
        Some(match self.left {
            true => RoadPoint { east: ce + self.radius * a.cos(), north: cn + self.radius * a.sin(), direction: [-a.sin(), a.cos()] },
            false => RoadPoint { east: ce - self.radius * a.cos(), north: cn + self.radius * a.sin(), direction: [a.sin(), a.cos()] },
        })
    }
}

/// A line from its curvature, worked out in small steps (positive turns
/// left): starts at (E0, N0) heading east.
pub(crate) struct Path {
    step: f64,
    /// East, north, heading at every step.
    points: Vec<[f64; 3]>,
}

impl Path {
    pub(crate) fn new(length: f64, curvature: impl Fn(f64) -> f64) -> Path {
        let step = 0.001;
        let n = (length / step).round() as usize;
        let mut points = vec![[E0, N0, 0.0]];
        for k in 0..n {
            let [e, nn, h] = points[k];
            let s = k as f64 * step;
            // The heading at the middle of the step: second-order accurate.
            let mid = h + curvature(s) * step / 2.0;
            let next = h + (curvature(s) + curvature(s + step)) / 2.0 * step;
            points.push([e + step * mid.cos(), nn + step * mid.sin(), next]);
        }
        Path { step, points }
    }
}

impl Alignment for Path {
    fn start(&self) -> f64 {
        0.0
    }
    fn end(&self) -> f64 {
        (self.points.len() - 1) as f64 * self.step
    }
    fn at(&self, c: f64) -> Option<RoadPoint> {
        if c < 0.0 || c > self.end() + 1e-12 {
            return None;
        }
        let k = ((c / self.step).floor() as usize).min(self.points.len() - 2);
        let t = c / self.step - k as f64;
        let (a, b) = (self.points[k], self.points[k + 1]);
        let h = a[2] + (b[2] - a[2]) * t;
        Some(RoadPoint { east: a[0] + (b[0] - a[0]) * t, north: a[1] + (b[1] - a[1]) * t, direction: [h.cos(), h.sin()] })
    }
}

/// A grid of triangles over `e0..e1` by `n0..n1` in steps of `de` and `dn`.
pub(crate) fn grid(e0: f64, e1: f64, de: f64, n0: f64, n1: f64, dn: f64, z: impl Fn(f64, f64) -> f64) -> Tin {
    let (ce, cn) = (((e1 - e0) / de).round() as usize, ((n1 - n0) / dn).round() as usize);
    let mut vertices = Vec::new();
    for j in 0..=cn {
        for i in 0..=ce {
            let (e, n) = (e0 + i as f64 * de, n0 + j as f64 * dn);
            vertices.push(Vector3::new(e, n, z(e, n)));
        }
    }
    triangulate(vertices, ce, cn)
}

/// Rings round `centre` at radii `radii`, from angle `a0` to `a1` in steps
/// of `da`, the level from the radius.
pub(crate) fn rings(centre: [f64; 2], radii: &[f64], a0: f64, a1: f64, da: f64, z: impl Fn(f64) -> f64) -> Tin {
    let n = ((a1 - a0) / da).round() as usize;
    let mut vertices = Vec::new();
    for j in 0..=n {
        let a = a0 + j as f64 * da;
        for r in radii {
            vertices.push(Vector3::new(centre[0] + r * a.cos(), centre[1] + r * a.sin(), z(*r)));
        }
    }
    triangulate(vertices, radii.len() - 1, n)
}

fn triangulate(vertices: Vec<Vector3>, columns: usize, rows: usize) -> Tin {
    let at = |i: usize, j: usize| j * (columns + 1) + i;
    let mut triangles = Vec::new();
    for j in 0..rows {
        for i in 0..columns {
            triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    let count = triangles.len();
    Tin { vertices, triangles, drawn: vec![true; count] }
}

/// `tin` with the triangles whose middle `hide` picks left out.
pub(crate) fn holed(mut tin: Tin, hide: impl Fn(f64, f64) -> bool) -> Tin {
    for (t, drawn) in tin.triangles.iter().zip(tin.drawn.iter_mut()) {
        let (e, n) = t.iter().fold((0.0, 0.0), |(e, n), i| (e + tin.vertices[*i].x / 3.0, n + tin.vertices[*i].y / 3.0));
        if hide(e, n) {
            *drawn = false;
        }
    }
    tin
}

pub(crate) fn surface(name: &str, tin: &Tin) -> Surface {
    Surface { name: name.to_string(), cutter: tin.cutter().expect("a surface") }
}

/// A triangle 8 m wide and 12 m high on the ground, from offset 12 to 20:
/// 48 m2 with its centroid at offset 16.
pub(crate) fn triangle_bank(offset: f64) -> f64 {
    match offset {
        o if (12.0..=16.0).contains(&o) => 3.0 * (o - 12.0),
        o if (16.0..=20.0).contains(&o) => 3.0 * (20.0 - o),
        _ => 0.0,
    }
}

/// A trapezoid 20 m wide at the foot and 10 m at the top, 4 m high, on the
/// centre line: 60 m2.
pub(crate) fn trapezoid_bank(offset: f64) -> f64 {
    let o = offset.abs();
    if o <= 5.0 { 4.0 } else if o <= 10.0 { 4.0 * (10.0 - o) / 5.0 } else { 0.0 }
}
