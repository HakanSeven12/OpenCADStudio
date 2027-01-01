//! Progress and Cancel.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::Duration;

use ocs_cloud_align::cloud::CloudIndex;
use ocs_cloud_align::fine_fit::{fit, fit_watched, FineFitOutcome, PlacedScan};
use ocs_cloud_align::watch::Watch;

use crate::common::index_options;
use crate::places_answer::{bridge_pair, bridge_pair_every, few};

#[test]
fn a_watched_run_reports_its_progress_and_ends_like_the_plain_run() {
    let pair = bridge_pair_every(1.5, true);
    let placed = [PlacedScan { cloud: &pair.0, index: &pair.1 }];
    let plain = fit(&pair.2, &pair.3, &placed, pair.4, &few(None));
    let (stop, done, working) = (AtomicBool::new(false), AtomicU16::new(0), AtomicBool::new(true));
    let (watched, seen) = std::thread::scope(|scope| {
        let looking = scope.spawn(|| {
            let mut seen = Vec::new();
            while working.load(Ordering::Relaxed) {
                seen.push(done.load(Ordering::Relaxed));
                std::thread::sleep(Duration::from_millis(1));
            }
            seen
        });
        let watched = fit_watched(&pair.2, &pair.3, &placed, pair.4, &few(None), &Watch::new(&stop, &done));
        working.store(false, Ordering::Relaxed);
        (watched, looking.join().expect("the looking thread"))
    });
    assert_eq!(done.load(Ordering::Relaxed), 1000);
    assert!(seen.iter().any(|s| (100..900).contains(s)), "nothing between the start and the end");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "it went back: {seen:?}");
    assert_eq!(format!("{plain:?}"), format!("{watched:?}"));
}

/// Stopped before it starts, in the first fit, and at another place.
#[test]
fn a_stopped_run_ends_without_a_result() {
    let pair = bridge_pair(true);
    let placed = [PlacedScan { cloud: &pair.0, index: &pair.1 }];
    for stop_at in [0, 100, 500] {
        let (stop, done, working) = (AtomicBool::new(stop_at == 0), AtomicU16::new(0), AtomicBool::new(true));
        let out = std::thread::scope(|scope| {
            scope.spawn(|| {
                while working.load(Ordering::Relaxed) {
                    if done.load(Ordering::Relaxed) >= stop_at {
                        stop.store(true, Ordering::Relaxed);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            let out = fit_watched(&pair.2, &pair.3, &placed, pair.4, &few(None), &Watch::new(&stop, &done));
            working.store(false, Ordering::Relaxed);
            out
        });
        assert!(matches!(out, FineFitOutcome::Cancelled), "stopped at {stop_at}: {out:?}");
        assert!(done.load(Ordering::Relaxed) < 1000);
    }
}

#[test]
fn a_stopped_index_ends_without_a_result() {
    let pair = bridge_pair_every(1.5, true);
    let (stop, done) = (AtomicBool::new(true), AtomicU16::new(0));
    assert!(CloudIndex::build_watched(&pair.0, &index_options(), &Watch::new(&stop, &done)).is_none());
    stop.store(false, Ordering::Relaxed);
    assert!(CloudIndex::build_watched(&pair.0, &index_options(), &Watch::new(&stop, &done)).is_some());
    assert_eq!(done.load(Ordering::Relaxed), 1000);
}
