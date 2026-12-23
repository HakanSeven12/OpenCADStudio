//! The made up yards the tests measure.
//!
#![allow(dead_code)]

//! Every cloud is made in the code, so the truth of every point is known:
//! a cone of material has the volume of a cone, a windrow the volume of a
//! prism, and the ground under them is flat or sloping.

use super::super::pointcloud_class::points::{Class, Point};

/// The middle of the yard the tests use: easting 500000, northing 6900000.
pub const CENTRE: (f64, f64) = (500000.0, 6900000.0);
/// The level of the ground of the yard.
pub const LEVEL: f64 = 50.0;

/// A small random generator, so a run of the tests is the same every time.
pub struct Rng(u64);

impl Rng {
    /// A generator with a seed.
    pub fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }

    /// A number between zero and one.
    pub fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A number between the two given.
    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }
}

/// How many points a ring of the given radius holds, so that the points
/// are about the given distance apart.
fn ring_count(radius: f64, spacing: f64) -> usize {
    ((2.0 * std::f64::consts::PI * radius / spacing).ceil() as usize).max(6)
}

/// Flat ground with a square of points on it. The points within the given
/// radius of the middle are left out, so that the ground under a pile is
/// not there.
pub fn flat_yard(centre: (f64, f64), half: f64, level: f64, spacing: f64, clear: f64) -> Vec<Point> {
    let mut points = Vec::new();
    let count = (2.0 * half / spacing).round() as usize;
    for i in 0..=count {
        for j in 0..=count {
            let e = centre.0 - half + i as f64 * spacing;
            let n = centre.1 - half + j as f64 * spacing;
            if ((e - centre.0).powi(2) + (n - centre.1).powi(2)).sqrt() < clear {
                continue;
            }
            points.push(Point::new(e, n, level).classed(Class::Ground));
        }
    }
    points
}

/// Ground that falls to the east and to the north, as a rise over a run.
pub fn slope_at(centre: (f64, f64), slope_east: f64, slope_north: f64) -> impl Fn(f64, f64) -> f64 {
    move |e, n| LEVEL + slope_east * (e - centre.0) + slope_north * (n - centre.1)
}

/// A cone of material standing on the ground.
pub fn cone<F: Fn(f64, f64) -> f64>(
    centre: (f64, f64),
    radius: f64,
    height: f64,
    ground: F,
    spacing: f64,
) -> Vec<Point> {
    let mut points = Vec::new();
    let mut r = spacing;
    while r <= radius + 1e-9 {
        let count = ring_count(r, spacing);
        for k in 0..count {
            let angle = 2.0 * std::f64::consts::PI * (k as f64) / (count as f64);
            let e = centre.0 + r * angle.cos();
            let n = centre.1 + r * angle.sin();
            let h = ground(e, n) + height * (1.0 - r / radius);
            points.push(Point::new(e, n, h).classed(Class::Ground));
        }
        r += spacing;
    }
    points.push(Point::new(centre.0, centre.1, ground(centre.0, centre.1) + height).classed(Class::Ground));
    points
}

/// A cone with the top cut off: a frustum with a flat top.
pub fn frustum<F: Fn(f64, f64) -> f64>(
    centre: (f64, f64),
    bottom: f64,
    top: f64,
    height: f64,
    ground: F,
    spacing: f64,
) -> Vec<Point> {
    let mut points = Vec::new();
    // The slope, from the top of the pile down to the ground.
    let mut r = top;
    while r <= bottom + 1e-9 {
        let count = ring_count(r, spacing);
        for k in 0..count {
            let angle = 2.0 * std::f64::consts::PI * (k as f64) / (count as f64);
            let e = centre.0 + r * angle.cos();
            let n = centre.1 + r * angle.sin();
            let h = ground(e, n) + height * (bottom - r) / (bottom - top);
            points.push(Point::new(e, n, h).classed(Class::Ground));
        }
        r += spacing;
    }
    // The flat top of the pile.
    let mut r = spacing;
    while r < top - 1e-9 {
        let count = ring_count(r, spacing);
        for k in 0..count {
            let angle = 2.0 * std::f64::consts::PI * (k as f64) / (count as f64);
            let e = centre.0 + r * angle.cos();
            let n = centre.1 + r * angle.sin();
            points.push(Point::new(e, n, ground(e, n) + height).classed(Class::Ground));
        }
        r += spacing;
    }
    points.push(Point::new(centre.0, centre.1, ground(centre.0, centre.1) + height).classed(Class::Ground));
    points
}

/// A long pile with a triangular section: a prism of the given length.
pub fn windrow<F: Fn(f64, f64) -> f64>(
    from: (f64, f64),
    to: (f64, f64),
    width: f64,
    height: f64,
    ramp: f64,
    ground: F,
    spacing: f64,
) -> Vec<Point> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx.hypot(dy);
    let (ux, uy) = (dx / length, dy / length);
    let (px, py) = (-uy, ux);
    let half = width / 2.0;
    let steps = (half.hypot(height) / spacing).ceil().max(1.0) as usize;
    let stations = (length / spacing).ceil().max(1.0) as usize;
    let mut points = Vec::new();
    for s in 0..=stations {
        let t = s as f64 * length / stations as f64;
        let (cx, cy) = (from.0 + ux * t, from.1 + uy * t);
        for k in 0..=steps {
            let f = k as f64 / steps as f64;
            // The ends of the windrow fall away, as the end of a real pile does.
            let fall = if t < ramp {
                t / ramp
            } else if t > length - ramp {
                (length - t) / ramp
            } else {
                1.0
            };
            let h = ground(cx, cy) + height * f * fall;
            let off = half * (1.0 - f);
            points.push(Point::new(cx + px * off, cy + py * off, h).classed(Class::Ground));
            if off > 0.0 {
                points.push(Point::new(cx - px * off, cy - py * off, h).classed(Class::Ground));
            }
        }
    }
    points
}

/// Ground that falls to the east and to the north.
pub fn sloping_yard(
    centre: (f64, f64),
    half: f64,
    slope_east: f64,
    slope_north: f64,
    spacing: f64,
    clear: f64,
) -> Vec<Point> {
    let mut points = Vec::new();
    let count = (2.0 * half / spacing).round() as usize;
    for i in 0..=count {
        for j in 0..=count {
            let e = centre.0 - half + i as f64 * spacing;
            let n = centre.1 - half + j as f64 * spacing;
            if ((e - centre.0).powi(2) + (n - centre.1).powi(2)).sqrt() < clear {
                continue;
            }
            let h = LEVEL + slope_east * (e - centre.0) + slope_north * (n - centre.1);
            points.push(Point::new(e, n, h).classed(Class::Ground));
        }
    }
    points
}

/// A bowl dug in the ground.
pub fn pit(centre: (f64, f64), radius: f64, depth: f64, spacing: f64) -> Vec<Point> {
    let mut points = Vec::new();
    let mut r = spacing;
    while r <= radius + 1e-9 {
        let count = ring_count(r, spacing);
        for k in 0..count {
            let angle = 2.0 * std::f64::consts::PI * (k as f64) / (count as f64);
            let e = centre.0 + r * angle.cos();
            let n = centre.1 + r * angle.sin();
            points.push(Point::new(e, n, LEVEL - depth * (1.0 - r / radius)).classed(Class::Ground));
        }
        r += spacing;
    }
    points.push(Point::new(centre.0, centre.1, LEVEL - depth).classed(Class::Ground));
    points
}

/// The points of a drone flight over the ground: a random place in every
/// cell of a grid and a few centimetres off the truth.
pub fn drone_ground(
    centre: (f64, f64),
    half: f64,
    spacing: f64,
    noise: f64,
    clear: f64,
    seed: u64,
) -> Vec<Point> {
    let mut rng = Rng::new(seed);
    let mut points = Vec::new();
    let cells = (2.0 * half / spacing).ceil() as usize;
    for i in 0..cells {
        for j in 0..cells {
            let e = centre.0 - half + (i as f64 + rng.next()) * spacing;
            let n = centre.1 - half + (j as f64 + rng.next()) * spacing;
            // The ground under a pile of material is not seen by the drone.
            if ((e - centre.0).powi(2) + (n - centre.1).powi(2)).sqrt() < clear {
                continue;
            }
            let h = LEVEL + rng.between(-noise, noise);
            points.push(Point::new(e, n, h).classed(Class::Ground));
        }
    }
    points
}

/// A cone of material as a drone sees it: random places on the surface
/// and a few centimetres off the truth.
pub fn drone_cone(
    centre: (f64, f64),
    radius: f64,
    height: f64,
    spacing: f64,
    noise: f64,
    seed: u64,
) -> Vec<Point> {
    let mut rng = Rng::new(seed);
    let mut points = Vec::new();
    let cells = (2.0 * radius / spacing).ceil() as usize;
    for i in 0..cells {
        for j in 0..cells {
            let e = centre.0 - radius + (i as f64 + rng.next()) * spacing;
            let n = centre.1 - radius + (j as f64 + rng.next()) * spacing;
            let r = ((e - centre.0).powi(2) + (n - centre.1).powi(2)).sqrt();
            if r > radius {
                continue;
            }
            let h = LEVEL + height * (1.0 - r / radius) + rng.between(-noise, noise);
            points.push(Point::new(e, n, h).classed(Class::Ground));
        }
    }
    points
}

/// A tree: a trunk and a canopy of points.
pub fn tree(centre: (f64, f64), canopy: f64, height: f64, seed: u64) -> Vec<Point> {
    let mut rng = Rng::new(seed);
    let mut points = Vec::new();
    // The trunk.
    for _ in 0..12 {
        let e = centre.0 + rng.between(-0.2, 0.2);
        let n = centre.1 + rng.between(-0.2, 0.2);
        points.push(Point::new(e, n, LEVEL + rng.between(0.0, height * 0.4)).classed(Class::Medium));
    }
    // The canopy.
    let cells = (2.0 * canopy / 0.3).ceil() as usize;
    for i in 0..cells {
        for j in 0..cells {
            let e = centre.0 - canopy + (i as f64 + rng.next()) * 0.3;
            let n = centre.1 - canopy + (j as f64 + rng.next()) * 0.3;
            let r = ((e - centre.0).powi(2) + (n - centre.1).powi(2)).sqrt();
            if r > canopy {
                continue;
            }
            let h = LEVEL + height * 0.4 + (height * 0.6) * (1.0 - r / canopy) + rng.between(-0.1, 0.1);
            points.push(Point::new(e, n, h).classed(Class::High));
        }
    }
    points
}

/// A vehicle standing in the yard: a box of points.
pub fn vehicle(centre: (f64, f64), length: f64, width: f64, height: f64, seed: u64) -> Vec<Point> {
    let mut rng = Rng::new(seed);
    let mut points = Vec::new();
    let along = (length / 0.25).ceil() as usize;
    let across = (width / 0.25).ceil() as usize;
    for i in 0..along {
        for j in 0..across {
            let e = centre.0 - length / 2.0 + i as f64 * 0.25;
            let n = centre.1 - width / 2.0 + j as f64 * 0.25;
            let h = LEVEL + height + rng.between(-0.05, 0.05);
            points.push(Point::new(e, n, h).classed(Class::Unclassified));
        }
    }
    points
}
