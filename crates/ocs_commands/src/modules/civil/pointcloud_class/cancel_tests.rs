// The run in the background: progress, Cancel, and the same answer as the
// plain run whatever the threads do.

use super::pipeline;
use super::test_support::{ground_grid, settings, slope_height, tree, Fixture, EASTING, NORTHING};
use super::watch::Watch;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

fn small_site() -> Fixture {
    let mut fixture = Fixture::empty();
    ground_grid(&mut fixture, slope_height(EASTING), EASTING, NORTHING, EASTING + 40.0, NORTHING + 40.0, 0.5);
    tree(&mut fixture, EASTING + 20.0, NORTHING + 20.0, 0.0, 6.0, 2.0);
    fixture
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
