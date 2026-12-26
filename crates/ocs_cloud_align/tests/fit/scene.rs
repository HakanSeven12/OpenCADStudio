//! Scenes to try the crate on, and a scanner that really sees what is in front
//! of it: rays from the tripod, nearer points denser, and noise along the ray
//! from a fixed seed so that the same scan comes out the same every time.

use ocs_cloud_align::math::{Mat3, Vec3};

/// A number generator that always gives the same numbers for the same seed.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng {
            state: seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407),
        }
    }

    /// The next number in the series.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    /// A number between zero and one.
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A number with a bell shape, centred on zero.
    pub fn normal(&mut self) -> f64 {
        let u1 = self.uniform().max(1e-12);
        let u2 = self.uniform();
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
}

/// A bit of the world.
#[derive(Clone, Debug)]
pub enum Prim {
    /// The ground: a flat plane at this height.
    Ground { z: f64 },
    /// A box with its corners at these two points.
    Box { min: Vec3, max: Vec3 },
    /// A round pier or pipe standing upright on `foot`.
    Pier { foot: Vec3, radius: f64, height: f64 },
    /// A ball of vegetation: a round thing with a lumpy surface.
    Blob { center: Vec3, radius: f64, seed: u64 },
}

/// A scene: the things that are there.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub prims: Vec<Prim>,
}

impl Scene {
    pub fn new() -> Scene {
        Scene { prims: Vec::new() }
    }

    pub fn add(&mut self, prim: Prim) {
        self.prims.push(prim);
    }

    /// Where a ray from `origin` in the direction `dir` meets the scene, and
    /// how far it is.
    pub fn hit(&self, origin: Vec3, dir: Vec3, max_range: f64) -> Option<(f64, &Prim)> {
        let mut best: Option<(f64, &Prim)> = None;
        for prim in &self.prims {
            if let Some(t) = hit_prim(prim, origin, dir, max_range) {
                let better = match &best {
                    Some((bt, _)) => t < *bt,
                    None => true,
                };
                if better {
                    best = Some((t, prim));
                }
            }
        }
        best
    }
}


/// A street with kerbs, houses on both sides and poles along the kerb. The
/// road runs north and south.
pub fn street() -> Scene {
    let mut s = Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    s.add(Prim::Box { min: Vec3::new(-7.0, -45.0, 0.0), max: Vec3::new(-6.0, 45.0, 0.15) });
    s.add(Prim::Box { min: Vec3::new(6.0, -45.0, 0.0), max: Vec3::new(7.0, 45.0, 0.15) });
    for i in 0..5 {
        let y = -36.0 + i as f64 * 18.0;
        let h = 5.0 + (i % 3) as f64 * 0.8;
        s.add(Prim::Box { min: Vec3::new(-17.0, y, 0.0), max: Vec3::new(-7.5, y + 13.0, h) });
        s.add(Prim::Box { min: Vec3::new(7.5, y + 1.0, 0.0), max: Vec3::new(16.0, y + 12.0, h + 1.0) });
    }
    for i in 0..6 {
        let y = -40.0 + i as f64 * 16.0;
        s.add(Prim::Box { min: Vec3::new(5.3, y, 0.0), max: Vec3::new(5.6, y + 0.3, 8.0) });
    }
    s
}

/// A car standing on the street, facing north.
pub fn car(at: Vec3) -> Prim {
    Prim::Box {
        min: Vec3::new(at.x - 0.9, at.y - 2.2, at.z),
        max: Vec3::new(at.x + 0.9, at.y + 2.2, at.z + 1.5),
    }
}

/// A building with rooms joined by doorways: four rooms around a middle, with
/// a gap in each wall.
pub fn building() -> Scene {
    let mut s = Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    // the outer walls, with a doorway in the south wall
    s.add(Prim::Box { min: Vec3::new(-10.0, -8.0, 0.0), max: Vec3::new(10.0, -7.5, 3.2) });
    s.add(Prim::Box { min: Vec3::new(-10.0, 7.5, 0.0), max: Vec3::new(10.0, 8.0, 3.2) });
    s.add(Prim::Box { min: Vec3::new(-10.0, -8.0, 0.0), max: Vec3::new(-9.5, 8.0, 3.2) });
    s.add(Prim::Box { min: Vec3::new(9.5, -8.0, 0.0), max: Vec3::new(10.0, 8.0, 3.2) });
    // the inside walls, each with a doorway
    s.add(Prim::Box { min: Vec3::new(-10.0, -0.6, 0.0), max: Vec3::new(-2.0, -0.1, 3.2) });
    s.add(Prim::Box { min: Vec3::new(0.6, -0.6, 0.0), max: Vec3::new(10.0, -0.1, 3.2) });
    s.add(Prim::Box { min: Vec3::new(-10.0, 0.1, 0.0), max: Vec3::new(-2.0, 0.6, 3.2) });
    s.add(Prim::Box { min: Vec3::new(0.6, 0.1, 0.0), max: Vec3::new(10.0, 0.6, 3.2) });
    // the roof
    s.add(Prim::Box { min: Vec3::new(-10.0, -8.0, 3.2), max: Vec3::new(10.0, 8.0, 3.5) });
    s
}

/// A room that is nearly the same turned half round: four plain walls, a
/// floor, and two things in it that are not in the same place when it is
/// turned half round.
pub fn nearly_symmetric_room() -> Scene {
    let mut s = Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    // the walls around a room 8 by 5 metres
    s.add(Prim::Box { min: Vec3::new(-0.2, -0.2, 0.0), max: Vec3::new(8.2, 0.0, 3.0) });
    s.add(Prim::Box { min: Vec3::new(-0.2, 5.0, 0.0), max: Vec3::new(8.2, 5.2, 3.0) });
    s.add(Prim::Box { min: Vec3::new(-0.2, 0.0, 0.0), max: Vec3::new(0.0, 5.0, 3.0) });
    s.add(Prim::Box { min: Vec3::new(8.0, 0.0, 0.0), max: Vec3::new(8.2, 5.0, 3.0) });
    // two things in the room, so that it is not the same turned half round
    s.add(Prim::Box { min: Vec3::new(0.0, 0.0, 0.0), max: Vec3::new(1.2, 0.6, 2.0) });
    s.add(Prim::Box { min: Vec3::new(5.0, 2.0, 0.0), max: Vec3::new(6.4, 2.8, 0.75) });
    s
}

/// A long flat road with nothing beside it.
pub fn road() -> Scene {
    let mut s = Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    s.add(Prim::Box { min: Vec3::new(-5.0, -60.0, 0.0), max: Vec3::new(5.0, 60.0, 0.02) });
    s
}

/// A long straight wall beside flat ground.
pub fn wall() -> Scene {
    let mut s = Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    s.add(Prim::Box { min: Vec3::new(6.0, -50.0, 0.0), max: Vec3::new(6.6, 50.0, 4.0) });
    s
}

/// A tunnel: a corridor with a floor, walls and a roof.
pub fn tunnel() -> Scene {
    let mut s = Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    s.add(Prim::Box { min: Vec3::new(-3.0, -40.0, 0.0), max: Vec3::new(-2.6, 40.0, 3.5) });
    s.add(Prim::Box { min: Vec3::new(2.6, -40.0, 0.0), max: Vec3::new(3.0, 40.0, 3.5) });
    s.add(Prim::Box { min: Vec3::new(-3.0, -40.0, 3.5), max: Vec3::new(3.0, 40.0, 3.8) });
    s
}

/// The spacing of the beams of `bridge`, across it, in metres.
pub const BEAM_SPACING: f64 = 2.4;
/// The length of a bay of `bridge`, along it, in metres.
pub const BAY_LENGTH: f64 = 9.0;

/// The underside of a bridge that runs north and south: flat ground, a deck,
/// equal beams along it, a headstock across it at every bay and a round pier
/// under every beam. It goes on further than a scanner sees, so it is the
/// same everywhere: one beam or one bay along nothing is different.
pub fn bridge() -> Scene {
    let mut s = Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    s.add(Prim::Box { min: Vec3::new(-72.0, -90.0, 6.0), max: Vec3::new(72.0, 90.0, 6.3) });
    for i in -29..=29 {
        let x = i as f64 * BEAM_SPACING;
        s.add(Prim::Box { min: Vec3::new(x - 0.3, -90.0, 5.0), max: Vec3::new(x + 0.3, 90.0, 6.0) });
    }
    for j in -9..=9 {
        let y = j as f64 * BAY_LENGTH;
        s.add(Prim::Box { min: Vec3::new(-72.0, y - 0.5, 4.2), max: Vec3::new(72.0, y + 0.5, 5.0) });
        for i in -29..=29 {
            let foot = Vec3::new(i as f64 * BEAM_SPACING, y, 0.0);
            s.add(Prim::Pier { foot, radius: 0.35, height: 4.2 });
        }
    }
    s
}

/// The same bridge with a few things that are only there once: a thicker
/// pier, a drain pipe down one pier, and an abutment where the bridge ends.
pub fn bridge_with_marks() -> Scene {
    let mut s = bridge();
    let foot = Vec3::new(BEAM_SPACING, BAY_LENGTH, 0.0);
    s.add(Prim::Pier { foot, radius: 0.55, height: 4.2 });
    s.add(Prim::Pier { foot: Vec3::new(-BEAM_SPACING + 0.45, 0.0, 0.0), radius: 0.08, height: 4.2 });
    s.add(Prim::Box { min: Vec3::new(-72.0, 16.0, 0.0), max: Vec3::new(72.0, 17.0, 5.0) });
    s
}

/// Where a ray meets one piece of the world.
fn hit_prim(prim: &Prim, o: Vec3, d: Vec3, max_range: f64) -> Option<f64> {
    match prim {
        Prim::Ground { z } => {
            if d.z >= -1e-12 {
                return None;
            }
            let t = (z - o.z) / d.z;
            if t > 0.0 && t <= max_range {
                Some(t)
            } else {
                None
            }
        }
        Prim::Box { min, max } => hit_box(*min, *max, o, d, max_range),
        Prim::Pier { foot, radius, height } => hit_pier(*foot, *radius, *height, o, d, max_range),
        Prim::Blob { center, radius, seed } => {
            let r = radius * (0.75 + 0.5 * lump(*seed, d));
            hit_sphere(*center, r, o, d, max_range)
        }
    }
}

/// Where a ray meets a box.
fn hit_box(min: Vec3, max: Vec3, o: Vec3, d: Vec3, max_range: f64) -> Option<f64> {
    let mut t_enter = 0.0f64;
    let mut t_leave = f64::INFINITY;
    for axis in 0..3 {
        let (o_a, d_a) = (o.component(axis), d.component(axis));
        let (lo, hi) = (min.component(axis), max.component(axis));
        if d_a.abs() < 1e-12 {
            if o_a < lo || o_a > hi {
                return None;
            }
            continue;
        }
        let t1 = (lo - o_a) / d_a;
        let t2 = (hi - o_a) / d_a;
        let (near, far) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
        t_enter = t_enter.max(near);
        t_leave = t_leave.min(far);
        if t_enter > t_leave {
            return None;
        }
    }
    let t = if t_enter > 0.0 { t_enter } else { t_leave };
    if t > 0.0 && t <= max_range {
        Some(t)
    } else {
        None
    }
}

/// Where a ray meets the side of an upright pier. The ends are not there: a
/// pier runs from the ground to what it carries.
fn hit_pier(foot: Vec3, radius: f64, height: f64, o: Vec3, d: Vec3, max_range: f64) -> Option<f64> {
    let (mx, my) = (o.x - foot.x, o.y - foot.y);
    let a = d.x * d.x + d.y * d.y;
    let b = mx * d.x + my * d.y;
    let c = mx * mx + my * my - radius * radius;
    let disc = b * b - a * c;
    if a < 1e-12 || disc < 0.0 {
        return None;
    }
    let t = (-b - disc.sqrt()) / a;
    let z = o.z + t * d.z;
    (t > 0.0 && t <= max_range && z >= foot.z && z <= foot.z + height).then_some(t)
}

/// Where a ray meets a round thing.
fn hit_sphere(center: Vec3, radius: f64, o: Vec3, d: Vec3, max_range: f64) -> Option<f64> {
    let m = o - center;
    let b = m.dot(d);
    let c = m.dot(m) - radius * radius;
    if c > 0.0 && b > 0.0 {
        return None;
    }
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    let mut t = -b - root;
    if t <= 0.0 {
        t = -b + root;
    }
    if t > 0.0 && t <= max_range {
        Some(t)
    } else {
        None
    }
}

/// The lumps of a ball of vegetation: the same shape every time.
fn lump(seed: u64, dir: Vec3) -> f64 {
    let mut rng = Rng::new(seed ^ dir.x.to_bits() ^ (dir.y.to_bits() << 1) ^ (dir.z.to_bits() << 2));
    rng.uniform()
}

/// How the scanner stands and what it can see.
#[derive(Clone, Debug)]
pub struct ScanSettings {
    /// Where the scanner stands.
    pub position: Vec3,
    /// The way it faces, in radians from north, about the up axis.
    pub heading: f64,
    /// The width of the view, in radians.
    pub horizontal_fov: f64,
    /// The height of the view, in radians.
    pub vertical_fov: f64,
    /// The angle between two rays, in radians.
    pub step: f64,
    /// How far it can see.
    pub max_range: f64,
    /// The noise along the ray.
    pub noise: f64,
    /// The seed of the noise, so the same scan comes out the same every time.
    pub seed: u64,
}

/// A scan as it comes off the scanner: the points in the scanner's own frame,
/// with the zero at the scanner.
pub fn scan(scene: &Scene, settings: &ScanSettings) -> Vec<Vec3> {
    let mut rng = Rng::new(settings.seed);
    let mut points = Vec::new();
    let half_h = settings.horizontal_fov * 0.5;
    let half_v = settings.vertical_fov * 0.5;
    let mut phi = -half_h;
    while phi <= half_h {
        let mut theta = -half_v;
        while theta <= half_v {
            let (sin_p, cos_p) = phi.sin_cos();
            let (sin_t, cos_t) = theta.sin_cos();
            // in the scanner's own frame: zero faces north
            let dir = Vec3::new(sin_p * cos_t, cos_p * cos_t, sin_t);
            let world_dir = Mat3::rot_z(settings.heading).mul_vec(dir);
            if let Some((t, _)) = scene.hit(settings.position, world_dir, settings.max_range) {
                let noisy = t + settings.noise * rng.normal();
                if noisy > 0.0 {
                    points.push(dir * noisy);
                }
            }
            theta += settings.step;
        }
        phi += settings.step;
    }
    points
}
