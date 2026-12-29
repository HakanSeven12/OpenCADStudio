//! Point clouds along a QUICKPROFILE line: every point of the attached
//! clouds within half the slice thickness of the line, at its chainage and
//! level, in the colour the drawing shows it in.
//!
//! The thickness is the whole width of the slice, measured level and square
//! to the line, half of it each side. A point belongs to the nearest part of
//! the line, so it is in the slice once, also at a bend. Round the outside
//! of a bend the slice is round, and the points there take the bend's
//! chainage. At the two ends of the line the slice stops square: a point
//! past either end is not in it.
//!
//! The points are read from the clouds' files ([`point_cloud::load`]), every
//! one of them, not the thinned set the screen shows. Placing, crops, hidden
//! scans and colours are the drawing's own ([`CloudView`]).

use crate::scene::model::point_cloud::{self, CloudView};
use rustc_hash::FxHashMap;
use std::sync::atomic::AtomicBool;

/// The most points the chart draws: beyond it every n-th, said in the pallet.
pub const MAX_SHOWN: usize = 200_000;

/// A point of a cloud in the section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudPoint {
    pub chainage: f64,
    pub elevation: f64,
    pub color: [u8; 3],
}

/// The points of the drawing's clouds in a slice along the line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CloudCut {
    /// The points drawn, in chainage order: all of them, or every n-th of a
    /// slice of more than [`MAX_SHOWN`].
    pub points: Vec<CloudPoint>,
    /// How many points the slice holds.
    pub found: usize,
    /// The clouds read.
    pub clouds: usize,
    /// The clouds whose file could not be read, by name.
    pub unread: Vec<String>,
    /// The clouds whose reader gave one point in every so many of the file
    /// (a LAS file over the reader's limit), by name.
    pub read_thinned: Vec<(String, u64)>,
    /// The lowest and highest level in the slice.
    pub z: Option<(f64, f64)>,
}

impl CloudCut {
    /// Fewer points are drawn than the slice holds.
    pub fn thinned(&self) -> bool {
        self.found > self.points.len()
    }
}

/// Finds where a plan point lies along a line, within half a thickness of it.
pub struct Slicer {
    path: Vec<[f64; 2]>,
    /// The chainage at each vertex.
    starts: Vec<f64>,
    half: f64,
    /// The line's plan box, widened by `half`.
    lo: [f64; 2],
    hi: [f64; 2],
    /// The parts of the line near each cell: a cell is at least the whole
    /// thickness wide, so a point in the slice is in a cell next to one its
    /// part passes through.
    cell: f64,
    grid: FxHashMap<(i64, i64), Vec<u32>>,
}

impl Slicer {
    /// A slice `thickness` wide along `path`.
    pub fn new(path: &[[f64; 2]], thickness: f64) -> Self {
        let half = thickness.max(0.0) / 2.0;
        let mut starts = vec![0.0];
        for w in path.windows(2) {
            let last = *starts.last().unwrap_or(&0.0);
            starts.push(last + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
        }
        let length = *starts.last().unwrap_or(&0.0);
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in path {
            lo = [lo[0].min(p[0] - half), lo[1].min(p[1] - half)];
            hi = [hi[0].max(p[0] + half), hi[1].max(p[1] + half)];
        }
        // At least the thickness; not so small that a long line fills
        // millions of cells.
        let cell = thickness.max(length / 20_000.0).max(1e-6);
        let mut grid: FxHashMap<(i64, i64), Vec<u32>> = FxHashMap::default();
        for (k, w) in path.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let long = (b[0] - a[0]).hypot(b[1] - a[1]);
            if long == 0.0 {
                continue;
            }
            // A sample every quarter cell, both ends included.
            let steps = (long / (cell / 4.0)).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let t = s as f64 / steps as f64;
                let (ci, cj) = cell_of([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])], cell);
                for di in -1..=1 {
                    for dj in -1..=1 {
                        let parts = grid.entry((ci + di, cj + dj)).or_default();
                        if parts.last() != Some(&(k as u32)) {
                            parts.push(k as u32);
                        }
                    }
                }
            }
        }
        Self { path: path.to_vec(), starts, half, lo, hi, cell, grid }
    }

    /// Whether a plan box from `lo` to `hi` can hold points of the slice.
    pub fn near(&self, lo: [f64; 2], hi: [f64; 2]) -> bool {
        lo[0] <= self.hi[0] && hi[0] >= self.lo[0] && lo[1] <= self.hi[1] && hi[1] >= self.lo[1]
    }

    /// The chainage of plan point `p` when it is in the slice: on the nearest
    /// part of the line, within half the thickness, and not past either end.
    pub fn station(&self, p: [f64; 2]) -> Option<f64> {
        let parts = self.grid.get(&cell_of(p, self.cell))?;
        let last = self.path.len().saturating_sub(2);
        let mut best: Option<(f64, f64)> = None;
        for &k in parts {
            let k = k as usize;
            let (a, b) = (self.path[k], self.path[k + 1]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let long2 = d[0] * d[0] + d[1] * d[1];
            let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / long2;
            // Past either end of the line: square, not in the slice.
            if (k == 0 && t < 0.0) || (k == last && t > 1.0) {
                continue;
            }
            let t = t.clamp(0.0, 1.0);
            let off = (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1]);
            if off <= self.half && best.is_none_or(|(o, _)| off < o) {
                best = Some((off, self.starts[k] + t * long2.sqrt()));
            }
        }
        best.map(|(_, chainage)| chainage)
    }
}

fn cell_of(p: [f64; 2], cell: f64) -> (i64, i64) {
    ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64)
}

/// The points of `clouds` in a slice `thickness` wide along `path`, read
/// from their files. `None` once `stop` is set.
pub fn cut(clouds: &[CloudView], path: &[[f64; 2]], thickness: f64, stop: &AtomicBool) -> Option<CloudCut> {
    let slicer = Slicer::new(path, thickness);
    let mut found = CloudCut::default();
    let mut all = Vec::new();
    for view in clouds {
        let Some(cloud) = point_cloud::load(&view.source) else {
            found.unread.push(view.name.clone());
            continue;
        };
        found.clouds += 1;
        let near = |lo, hi| slicer.near(lo, hi);
        let pick = |w: [f64; 3]| Some((slicer.station([w[0], w[1]])?, w[2]));
        let mut points = view.points(&cloud, near, pick, stop)?;
        if cloud.step > 1 {
            // The points of a large file that are not in the cloud.
            match view.others(&cloud, near, pick, stop)? {
                Some(others) => points.extend(others),
                None => found.read_thinned.push((view.name.clone(), cloud.step)),
            }
        }
        all.extend(points.into_iter().map(|((chainage, elevation), color)| CloudPoint { chainage, elevation, color }));
    }
    all.sort_by(|a, b| a.chainage.total_cmp(&b.chainage));
    found.found = all.len();
    found.z = all.iter().fold(None, |r: Option<(f64, f64)>, p| Some(r.map_or((p.elevation, p.elevation), |(lo, hi)| (lo.min(p.elevation), hi.max(p.elevation)))));
    found.points = thin(all, MAX_SHOWN);
    Some(found)
}

/// At most `most` of `points`, evenly taken.
fn thin<T: Copy>(points: Vec<T>, most: usize) -> Vec<T> {
    if points.len() <= most {
        return points;
    }
    let step = points.len() as f64 / most as f64;
    (0..most).map(|k| points[(k as f64 * step) as usize]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: f64 = 500_000.0;
    const N: f64 = 6_900_000.0;

    /// `got` is `want`, to a tenth of a millimetre.
    fn at(got: Option<f64>, want: Option<f64>) {
        match (got, want) {
            (Some(g), Some(w)) => assert!((g - w).abs() < 1e-4, "{g} not {w}"),
            (g, w) => assert_eq!(g, w),
        }
    }

    /// East 20 m, then north 20 m: a right-angled bend at E+20, N.
    fn bend() -> Vec<[f64; 2]> {
        vec![[E, N], [E + 20.0, N], [E + 20.0, N + 20.0]]
    }

    #[test]
    fn a_point_is_in_the_slice_within_half_the_thickness() {
        let s = Slicer::new(&[[E, N], [E + 50.0, N]], 0.2);
        at(s.station([E + 10.0, N + 0.099]), Some(10.0));
        at(s.station([E + 10.0, N - 0.0999]), Some(10.0));
        at(s.station([E + 10.0, N + 0.101]), None);
        at(s.station([E + 33.333, N]), Some(33.333));
        // Far away: no cell of the line.
        at(s.station([E + 10.0, N + 50.0]), None);
    }

    #[test]
    fn past_the_ends_the_slice_stops_square() {
        let s = Slicer::new(&[[E, N], [E + 50.0, N]], 0.2);
        at(s.station([E - 0.001, N]), None);
        at(s.station([E, N + 0.05]), Some(0.0));
        at(s.station([E + 50.0, N]), Some(50.0));
        at(s.station([E + 50.001, N]), None);
    }

    #[test]
    fn at_a_bend_a_point_belongs_to_the_nearest_part_once() {
        let s = Slicer::new(&bend(), 1.0);
        // Inside the bend, nearer the first part, then nearer the second.
        at(s.station([E + 19.8, N + 0.1]), Some(19.8));
        at(s.station([E + 19.9, N + 0.2]), Some(20.2));
        // Round the outside: the bend's chainage, within half the thickness
        // of the corner only.
        at(s.station([E + 20.3, N - 0.3]), Some(20.0));
        at(s.station([E + 20.4, N - 0.4]), None);
        // On the second part, chainage from the start.
        let c = s.station([E + 20.2, N + 7.5]).unwrap();
        assert!((c - 27.5).abs() < 1e-9, "{c}");
    }

    #[test]
    fn a_long_line_of_many_parts_finds_every_point_near_it() {
        // A zigzag of 200 parts, each 25 m.
        let path: Vec<[f64; 2]> = (0..=200).map(|k| [E + 20.0 * k as f64, N + if k % 2 == 0 { 0.0 } else { 15.0 }]).collect();
        let s = Slicer::new(&path, 0.3);
        for k in 0..200 {
            let (a, b) = (path[k], path[k + 1]);
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let c = s.station(mid).expect("the middle of each part");
            assert!((c - (25.0 * k as f64 + 12.5)).abs() < 1e-6, "{k} {c}");
        }
        assert!(s.near([E - 1.0, N - 1.0], [E + 1.0, N + 1.0]));
        assert!(!s.near([E - 10.0, N - 10.0], [E - 1.0, N - 1.0]));
    }

    #[test]
    fn many_points_are_thinned_evenly() {
        let points: Vec<usize> = (0..1000).collect();
        let kept = thin(points, 100);
        assert_eq!(kept.len(), 100);
        assert_eq!(kept[1] - kept[0], 10);
        assert_eq!(thin(vec![1, 2, 3], 100), vec![1, 2, 3]);
    }

    /// The time to read and cut a made-up cloud of 10 million points, a
    /// grid 8 cm apart over 253 m, along a line of three parts across it.
    /// Run in a release build with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn ten_million_points() {
        use std::time::Instant;
        let side = 3163usize;
        let points: Vec<[f64; 3]> = (0..side * side).map(|k| {
            let (x, y) = ((k % side) as f64 * 0.08, (k / side) as f64 * 0.08);
            [E + x, N + y, 30.0 + 0.02 * x + (y * 0.3).sin()]
        }).collect();
        let started = Instant::now();
        let path = point_cloud::test_scan_file_of("qp-ten-million", &points);
        drop(points);
        println!("made the file: {:.1} s", started.elapsed().as_secs_f64());
        // The drawing reads it once and holds it, as it does a cloud it shows.
        let started = Instant::now();
        if point_cloud::cached(&path).is_none() {
            point_cloud::test_wait_for_read(&path);
        }
        let cloud = point_cloud::cached(&path).expect("read");
        println!("read {} points: {:.2} s", cloud.positions.len(), started.elapsed().as_secs_f64());
        let view = CloudView::test_as_is("made-up", &path);
        let line = [[E + 10.0, N + 20.0], [E + 120.0, N + 140.0], [E + 200.0, N + 90.0], [E + 240.0, N + 230.0]];
        for thickness in [0.2, 1.0, 5.0] {
            let started = Instant::now();
            let cut = cut(std::slice::from_ref(&view), &line, thickness, &AtomicBool::new(false)).expect("not stopped");
            println!("cut {thickness} m: {} points in the slice, {} drawn: {:.3} s", cut.found, cut.points.len(), started.elapsed().as_secs_f64());
            assert!(cut.found > 0);
        }
        // One step of a cross section: 20 m across, 0.2 m thick.
        let across = [[E + 120.0, N + 130.0], [E + 120.0, N + 150.0]];
        let started = Instant::now();
        let cut = cut(std::slice::from_ref(&view), &across, 0.2, &AtomicBool::new(false)).expect("not stopped");
        println!("a step 20 m across: {} points in the slice: {:.3} s", cut.found, started.elapsed().as_secs_f64());
        drop(cloud);
        let _ = std::fs::remove_file(path);
    }
}
