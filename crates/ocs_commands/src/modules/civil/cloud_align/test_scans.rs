//! Made-up scans for the tests: a scanner that looks round in a scene of
//! boxes on level ground, at the coordinates of a survey.

use std::path::PathBuf;

use glam::DVec3;

use crate::scene::model::point_cloud::las::{TestFile, TestPoint};

/// Where the scenes lie in the drawing.
pub const AT: DVec3 = DVec3::new(500_000.0, 6_900_000.0, 40.0);

/// Boxes on the ground, by their lowest and highest corner.
#[derive(Clone, Debug, Default)]
pub struct Scene(pub Vec<[DVec3; 2]>);

fn block(low: [f64; 3], high: [f64; 3]) -> [DVec3; 2] {
    [DVec3::from(low), DVec3::from(high)]
}

/// A street with kerbs, houses of different sizes and poles.
pub fn street() -> Scene {
    let mut s = vec![block([-7.0, -45.0, 0.0], [-6.0, 45.0, 0.15]), block([6.0, -45.0, 0.0], [7.0, 45.0, 0.15])];
    for i in 0..5 {
        let y = -36.0 + f64::from(i) * 18.0;
        let h = 5.0 + f64::from(i % 3) * 0.8;
        s.push(block([-17.0, y, 0.0], [-7.5, y + 13.0, h]));
        s.push(block([7.5, y + 1.0, 0.0], [16.0, y + 12.0, h + 1.0]));
    }
    for i in 0..6 {
        let y = -40.0 + f64::from(i) * 16.0;
        s.push(block([5.3, y, 0.0], [5.6, y + 0.3, 8.0]));
    }
    Scene(s)
}

/// A cutting that runs north for ever: nothing in it tells how far along. Its
/// two sides differ, so that it does not fit turned half round.
pub fn cutting() -> Scene {
    let run = |west: f64, east: f64, high: f64| block([west, -500.0, 0.0], [east, 500.0, high]);
    Scene(vec![run(-6.0, -5.0, 2.5), run(-9.0, -6.0, 4.0), run(4.0, 5.0, 0.8), run(5.0, 6.5, 5.0), run(6.5, 7.0, 7.0)])
}

/// The distance between the beams of [`bridge`].
pub const BEAMS: f64 = 2.4;

/// Under a bridge: a deck on beams and piers that repeat both ways.
pub fn bridge() -> Scene {
    let mut s = vec![block([-72.0, -90.0, 6.0], [72.0, 90.0, 6.3])];
    for i in -29..=29 {
        let x = f64::from(i) * BEAMS;
        s.push(block([x - 0.3, -90.0, 5.0], [x + 0.3, 90.0, 6.0]));
    }
    for j in -9..=9 {
        let y = f64::from(j) * 9.0;
        s.push(block([-72.0, y - 0.5, 4.2], [72.0, y + 0.5, 5.0]));
        for i in -29..=29 {
            let x = f64::from(i) * BEAMS;
            s.push(block([x - 0.3, y - 0.3, 0.0], [x + 0.3, y + 0.3, 4.2]));
        }
    }
    Scene(s)
}

/// How a scan is made. The scanner stands at `at` in the scene.
#[derive(Clone, Copy, Debug)]
pub struct Scan {
    pub at: DVec3,
    /// Degrees between two rays.
    pub step: f64,
    /// Degrees above the horizon it still looks.
    pub up: f64,
    pub range: f64,
    pub seed: u64,
}

fn hit(block: &[DVec3; 2], from: DVec3, ray: DVec3) -> Option<f64> {
    let (mut near, mut far) = (0.0f64, f64::MAX);
    for k in 0..3 {
        if ray[k].abs() < 1e-12 {
            if from[k] < block[0][k] || from[k] > block[1][k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((block[0][k] - from[k]) / ray[k], (block[1][k] - from[k]) / ray[k]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near > 0.0 && near <= far).then_some(near)
}

/// What the scanner sees, in the coordinates of the scene, each point up to
/// 2 mm out along its ray.
pub fn seen(scene: &Scene, scan: &Scan) -> Vec<DVec3> {
    let mut random = scan.seed | 1;
    let mut noise = || {
        // xorshift: the same scan every time
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % 4001) as f64 / 1e6 - 0.002
    };
    let near = |b: &&[DVec3; 2]| (scan.at.clamp(b[0], b[1]) - scan.at).length() <= scan.range;
    let blocks: Vec<_> = scene.0.iter().filter(near).collect();
    let mut points = Vec::new();
    let rows = ((60.0 + scan.up) / scan.step) as i32;
    for row in 0..rows {
        let (rise, level) = (-60.0 + (f64::from(row) + 0.5) * scan.step).to_radians().sin_cos();
        for k in 0..(360.0 / scan.step) as i32 {
            let (e, n) = (f64::from(k) * scan.step + scan.seed as f64 * 0.037).to_radians().sin_cos();
            let ray = DVec3::new(e * level, n * level, rise);
            let ground = (rise < 0.0).then(|| -scan.at.z / rise);
            let first = blocks.iter().filter_map(|b| hit(b, scan.at, ray)).chain(ground).fold(f64::MAX, f64::min);
            if first <= scan.range {
                points.push(scan.at + ray * (first + noise()));
            }
        }
    }
    points
}

/// Writes points as a scan file of its own, to the tenth of a millimetre.
/// The tests that ask for the same `tag` write the same file.
pub fn file(tag: &str, points: &[DVec3]) -> PathBuf {
    let low = points.iter().copied().fold(DVec3::MAX, DVec3::min).floor();
    let made = points
        .iter()
        .map(|p| {
            let at = ((*p - low) * 10_000.0).round().to_array().map(|v| v as i32);
            TestPoint { at, class: 1, rgb: [150, 150, 150], ..TestPoint::default() }
        })
        .collect();
    let mut scan = TestFile::new(2, 3, made);
    scan.scale = [0.0001; 3];
    scan.offset = low.to_array();
    let folder = std::env::temp_dir().join(format!("ocs-cloud-align-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the scans");
    let path = folder.join(format!("{tag}.las"));
    std::fs::write(&path, scan.bytes()).expect("the scan file");
    path
}

/// Where a cloud that is still to be placed lies: turned by 37°, near 0,0.
pub fn away(p: DVec3) -> DVec3 {
    glam::DQuat::from_rotation_z(37f64.to_radians()).mul_vec3(p) + DVec3::new(12.4, -5.1, 2.75)
}
