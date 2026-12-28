//! Weeding at survey coordinates, on made-up clouds: a kerb beside a wall, a
//! batter, a dense and a thin part, and rules by class.

use std::sync::atomic::{AtomicBool, AtomicU16};

use ocs_cloud_align::cloud::KdTree;
use ocs_cloud_align::math::Vec3;
use ocs_cloud_align::watch::Watch;
use ocs_cloud_align::weed::{weed, EdgeOptions, Rule, WeedOptions, Weeded};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// Even numbers from 0 to 1 that look like chance, the same every time.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64) / (1u64 << 31) as f64
    }

    /// About normal round zero.
    fn noise(&mut self, spread: f64) -> f64 {
        ((0..12).map(|_| self.next()).sum::<f64>() - 6.0) * spread
    }
}

/// `count` points on a rectangle from `at` along `u` and `v`, off it by noise
/// along `w`.
fn sheet(out: &mut Vec<Vec3>, chance: &mut Chance, count: usize, at: [f64; 3], [u, v, w]: [Vec3; 3], noise: f64) {
    let at = Vec3::new(E + at[0], N + at[1], at[2]);
    out.extend((0..count).map(|_| at + u * chance.next() + v * chance.next() + w * chance.noise(noise)));
}

const X: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
const Y: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
const Z: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };

/// A road, a kerb of 150 mm up to a path, and a wall behind the path: 4 m long,
/// with a noise of 1 mm. The edges are at y 1.0 and 2.0.
fn street() -> Vec<Vec3> {
    let mut chance = Chance(7);
    let mut p = Vec::new();
    sheet(&mut p, &mut chance, 160_000, [0.0, 0.0, 50.0], [X * 4.0, Y * 1.0, Z], 0.001);
    sheet(&mut p, &mut chance, 24_000, [0.0, 1.0, 50.0], [X * 4.0, Z * 0.15, Y], 0.001);
    sheet(&mut p, &mut chance, 160_000, [0.0, 1.0, 50.15], [X * 4.0, Y * 1.0, Z], 0.001);
    sheet(&mut p, &mut chance, 160_000, [0.0, 2.0, 50.15], [X * 4.0, Z * 1.0, Y], 0.001);
    p
}

fn run(points: &[Vec3], rule: impl Fn(usize) -> Rule + Sync, options: WeedOptions) -> Weeded {
    weed(points.len(), |i| Some(points[i]), rule, &options, &Watch::never()).expect("nobody stops it")
}

fn picked(points: &[Vec3], w: &Weeded) -> Vec<Vec3> {
    w.kept.iter().map(|i| points[*i as usize]).collect()
}

/// The smallest distance between two of the points, found another way.
fn smallest(points: &[Vec3]) -> f64 {
    let tree = KdTree::build(points.to_vec(), 8);
    (0..points.len() as u32).filter_map(|i| tree.nearest_other(i, 10.0)).map(|(_, d)| d).fold(f64::MAX, f64::min)
}

const EDGES: EdgeOptions = EdgeOptions { spacing: 0.010, radius: 0.080, flat: 0.10 };

#[test]
fn no_two_points_are_closer_than_the_spacing_and_no_hole_is_made() {
    let points = street();
    for spacing in [0.040, 0.013, 0.5] {
        let w = run(&points, |_| Rule::Edges, WeedOptions { spacing, edges: None });
        let stay = picked(&points, &w);
        let least = smallest(&stay);
        assert!(least >= spacing - 1e-8, "{spacing}: {least}");
        assert!((w.closest.expect("a pair") - least).abs() < 1e-6, "{:?} {least}", w.closest);
        let tree = KdTree::build(stay, 8);
        assert!(points.iter().all(|p| tree.nearest(*p, spacing + 1e-8).is_some()), "{spacing}: a hole");
        assert!(w.kept.windows(2).all(|k| k[0] < k[1]), "in the order of the cloud, none twice");
    }
}

#[test]
fn edges_keep_the_finer_spacing_and_the_flat_the_coarse_one() {
    let points = street();
    let w = run(&points, |_| Rule::Edges, WeedOptions { spacing: 0.040, edges: Some(EDGES) });
    let stay = picked(&points, &w);
    assert!(smallest(&stay) >= 0.010 - 1e-8);
    let tree = KdTree::build(stay.clone(), 8);
    // each point of the scan at an edge has one that stays beside it
    let to_edge = |p: &Vec3| [(1.0, 50.0), (1.0, 50.15), (2.0, 50.15)].map(|(y, z)| (p.y - N - y).hypot(p.z - z)).into_iter().fold(f64::MAX, f64::min);
    let inside = |p: &&Vec3| (0.1..3.9).contains(&(p.x - E));
    let worst = points.iter().filter(inside).filter(|p| to_edge(p) < 0.010).map(|p| tree.nearest(*p, 1.0).expect("one").1).fold(0.0, f64::max);
    assert!(worst < 0.0205, "a gap of {worst} at an edge");
    // far from the edges it is as coarse as asked
    let flat: Vec<Vec3> = stay.iter().filter(|p| to_edge(p) > 0.1).copied().collect();
    assert!(flat.len() > 2000);
    assert!(smallest(&flat) >= 0.040 - 1e-8, "{}", smallest(&flat));
    // and in between it is in between
    let mean = |from: f64, to: f64| {
        let some: Vec<f64> = (0..stay.len() as u32).filter(|i| (from..to).contains(&to_edge(&stay[*i as usize]))).filter_map(|i| tree.nearest_other(i, 1.0)).map(|(_, d)| d).collect();
        some.iter().sum::<f64>() / some.len() as f64
    };
    let steps = [mean(0.0, 0.02), mean(0.035, 0.045), mean(0.045, 0.055), mean(0.09, 0.2)];
    assert!(steps[0] < 0.015 && steps[3] > 0.04, "{steps:?}");
    assert!(steps.windows(2).all(|s| s[0] <= s[1] * 1.02), "{steps:?}");
    assert!(w.at_edges > 1000 && w.at_edges < w.kept.len() && w.not_flat > 0.0 && w.not_flat < 0.5, "{w:?}", w = (w.at_edges, w.not_flat, w.kept.len()));
}

#[test]
fn a_thin_part_stays_as_it_is_and_a_dense_one_is_evened() {
    let mut chance = Chance(3);
    let mut points = Vec::new();
    sheet(&mut points, &mut chance, 200_000, [0.0, 0.0, 50.0], [X * 5.0, Y * 5.0, Z], 0.001);
    let dense = points.len();
    // one every 200 mm
    points.extend((0..2500).map(|i| Vec3::new(E + 20.0 + f64::from(i % 50) * 0.2, N + f64::from(i / 50) * 0.2, 50.0)));
    for edges in [None, Some(EDGES)] {
        let w = run(&points, |_| Rule::Edges, WeedOptions { spacing: 0.040, edges });
        let thin = w.kept.iter().filter(|i| **i as usize >= dense).count();
        assert_eq!(thin, 2500);
        let per_m2 = (w.kept.len() - thin) as f64 / 25.0;
        assert!((350.0..725.0).contains(&per_m2), "{per_m2}");
        let (before, after) = w.density.expect("counted");
        assert!((before / 8000.0 - 1.0).abs() < 0.1, "{before}");
        assert!((after / per_m2 - 1.0).abs() < 0.1, "{after} {per_m2}");
    }
}

#[test]
fn each_class_has_its_own_rule() {
    let mut chance = Chance(5);
    let mut points = Vec::new();
    for k in 0..4 {
        sheet(&mut points, &mut chance, 50_000, [f64::from(k) * 3.0, 0.0, 50.0], [X * 2.0, Y * 2.0, Z], 0.0);
    }
    // the last one is grass: 150 mm of anything
    points[150_000..].iter_mut().for_each(|p| p.z += chance.next() * 0.15);
    let part = |w: &Weeded, k: u32| w.kept.iter().filter(|i| **i / 50_000 == k).count();
    let rules = [Rule::Coarse, Rule::Fine, Rule::LeftOut, Rule::Edges];
    let options = WeedOptions { spacing: 0.040, edges: Some(EDGES) };
    let w = run(&points, |i| rules[i / 50_000], options);
    assert_eq!((part(&w, 2), w.left_out), (0, 50_000));
    let [coarse, fine, grass] = [0, 1, 3].map(|k| part(&w, k));
    assert!(fine > coarse * 9, "{coarse} {fine}");
    assert!(grass > 20_000, "grass is no edge, but it is not flat either: {grass}");
    let w = run(&points, |i| if i >= 150_000 { Rule::Coarse } else { Rule::Edges }, options);
    assert!(part(&w, 3) < 12_000, "{}", part(&w, 3));
}

#[test]
fn the_answer_is_the_same_every_time_and_on_one_thread() {
    let points = street();
    let options = WeedOptions { spacing: 0.040, edges: Some(EDGES) };
    let all = run(&points, |_| Rule::Edges, options);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().expect("a thread");
    assert_eq!(one.install(|| run(&points, |_| Rule::Edges, options)), all);
}

#[test]
fn odd_clouds_give_an_answer() {
    let options = WeedOptions { spacing: 0.040, edges: Some(EDGES) };
    let empty = run(&[], |_| Rule::Edges, options);
    assert!(empty.kept.is_empty() && empty.closest.is_none() && empty.density.is_none());
    let same = vec![Vec3::new(E, N, 50.0); 5000];
    let w = run(&same, |_| Rule::Edges, options);
    assert_eq!((w.kept, w.closest), (vec![0], None));
    let mut bad = street();
    bad[0].x = f64::NAN;
    let w = run(&bad, |_| Rule::Edges, options);
    assert!(!w.kept.contains(&0) && w.kept.len() > 1000);
    // spread as far as it gets, one a long way off
    let far = [Vec3::new(E, N, 0.0), Vec3::new(E + 0.01, N, 0.0), Vec3::new(E + 3e5, N + 3e5, 500.0)];
    assert_eq!(run(&far, |_| Rule::Edges, options).kept, [0, 2]);
    // the same along an axis, where the cloud has no width
    let line = [Vec3::new(E, N, 0.0), Vec3::new(E + 0.001, N, 0.0), Vec3::new(E + 4e6, N, 0.0)];
    let fine = WeedOptions { spacing: 0.002, edges: None };
    assert_eq!(run(&line, |_| Rule::Edges, fine).kept, [0, 2]);
}

#[test]
fn it_stops_when_asked() {
    let points = street();
    let (stop, done) = (AtomicBool::new(true), AtomicU16::new(0));
    let options = WeedOptions { spacing: 0.040, edges: Some(EDGES) };
    assert!(weed(points.len(), |i| Some(points[i]), |_| Rule::Edges, &options, &Watch::new(&stop, &done)).is_none());
}
