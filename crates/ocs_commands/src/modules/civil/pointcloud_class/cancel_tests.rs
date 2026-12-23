// The run in the background: progress, Cancel, and the same answer as the
// plain run whatever the threads do.

use super::noise;
use super::params::{CellSize, NeighbourCount, NoiseDrop, Radius};
use super::pipeline;
use super::points::{GridIndex, Point};
use super::test_support::{ground_grid, settings, slope_height, tree, Fixture, EASTING, NORTHING};
use super::watch::Watch;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

fn small_site() -> Fixture {
    let mut fixture = Fixture::empty();
    ground_grid(&mut fixture, slope_height(EASTING), EASTING, NORTHING, EASTING + 40.0, NORTHING + 40.0, 0.5);
    tree(&mut fixture, EASTING + 20.0, NORTHING + 20.0, 0.0, 6.0, 2.0);
    fixture
}

/// The nearest k the plain way: every neighbour, a stable sort of all.
fn plain_nearest(points: &[Point], index: &GridIndex, i: usize, radius: Radius, k: usize) -> Vec<(f64, u32)> {
    let mut found: Vec<(f64, u32)> = index
        .within_radius(points, i, radius)
        .into_iter()
        .filter(|&j| j as usize != i)
        .map(|j| {
            let (p, q) = (points[i], points[j as usize]);
            (((q.e - p.e).powi(2) + (q.n - p.n).powi(2) + (q.h - p.h).powi(2)).sqrt(), j)
        })
        .collect();
    found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    found.truncate(k);
    found
}

#[test]
fn the_parallel_search_gives_the_plain_answer_on_a_grid_full_of_equal_distances() {
    let fixture = small_site();
    let points = &fixture.points;
    let cloud = super::PointCloud::new(points.clone());
    let index = GridIndex::build(&cloud.points, CellSize::new(1.0), cloud.origin);
    let (k, radius) = (8, Radius::new(2.0));
    let means = noise::mean_neighbour_distance(&cloud.points, &index, NeighbourCount::new(k), radius);
    for (i, mean) in means.iter().enumerate() {
        let plain = plain_nearest(&cloud.points, &index, i, radius, k);
        let expected = (!plain.is_empty()).then(|| plain.iter().map(|f| f.0).sum::<f64>() / plain.len() as f64);
        assert_eq!(*mean, expected, "point {i}");
    }
    let low = noise::low_outliers(&cloud.points, &index, NeighbourCount::new(k), radius, NoiseDrop::new(1.0));
    for (i, is_low) in low.iter().enumerate() {
        let plain = plain_nearest(&cloud.points, &index, i, radius, k);
        let mut heights: Vec<f64> = plain.iter().map(|f| cloud.points[f.1 as usize].h).collect();
        heights.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let expected = !heights.is_empty() && cloud.points[i].h < heights[heights.len() / 2] - 1.0;
        assert_eq!(*is_low, expected, "point {i}");
    }
}

#[test]
fn a_watched_run_reports_its_progress_and_ends_like_the_plain_run() {
    let fixture = small_site();
    let plain = pipeline::run(fixture.points.clone(), &settings());
    let stop = AtomicBool::new(false);
    let done = AtomicU16::new(0);
    let watched = pipeline::run_watched(fixture.points, &settings(), &Watch::new(&stop, &done)).expect("not stopped");
    assert_eq!(done.load(Ordering::Relaxed), 1000);
    assert_eq!(plain.ground, watched.ground);
    let classes = |r: &pipeline::PipelineResult| r.cloud.points.iter().map(|p| p.class).collect::<Vec<_>>();
    assert_eq!(classes(&plain), classes(&watched));
}

#[test]
fn a_stopped_run_ends_without_a_result() {
    let fixture = small_site();
    let stop = AtomicBool::new(true);
    let done = AtomicU16::new(0);
    assert!(pipeline::run_watched(fixture.points, &settings(), &Watch::new(&stop, &done)).is_none());
}
