//! How long two scans of five million points take, and how soon Cancel works.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::{Duration, Instant};

use ocs_cloud_align::cloud::{Cloud, CloudIndex, IndexOptions, Pose};
use ocs_cloud_align::fine_fit::{fit as fine_fit, fit_watched, FineFitOutcome, PlacedScan};
use ocs_cloud_align::math::{Mat3, Vec3};
use ocs_cloud_align::watch::Watch;

/// The settings of the index: the normals are wanted, so the index has to
/// look at the neighbours of every point.
fn index_options() -> IndexOptions {
    IndexOptions {
        leaf_size: 16,
        normal_radius: Some(0.8),
        min_neighbours: 4,
    }
}

/// The settings of the fine fit.
fn fit_options() -> ocs_cloud_align::fine_fit::FineFitOptions {
    ocs_cloud_align::fine_fit::FineFitOptions {
        search_start: 2.0,
        search_step: 0.4,
        search_end: 0.1,
        max_iterations: 30,
        level: ocs_cloud_align::fine_fit::FitLevel::Free,
        scale: ocs_cloud_align::points_fit::ScaleMode::Held(1.0),
        robust: ocs_cloud_align::fine_fit::RobustOptions {
            kind: ocs_cloud_align::fine_fit::RobustKind::Tukey,
            factor: 2.5,
            min_spread: 0.01,
        },
        min_overlap_share: 0.2,
        max_miss: 0.05,
        thin_ratio: 0.25,
        method: ocs_cloud_align::fine_fit::MethodChoice::Auto,
        max_flatness: None,
        weak_slide_accuracy: 0.05,
        weak_turn_accuracy: 0.001,
        min_move: 1e-6,
        min_turn: 1e-7,
        max_move: 5.0,
        max_turn: 0.2,
        grow_slope: 0.0002,
        max_normal_angle: 0.05,
        max_lean: 0.001,
        clear_factor: 3.0,
        min_hold: 30.0,
        max_unsettled_move: 0.001,
        see_through: Some(ocs_cloud_align::see_through::SeeThroughOptions {
            angle: 1.0_f64.to_radians(),
            margin: 0.05,
            spacing: 0.1,
            max_share: 0.05,
        }),
        other_positions: Some(ocs_cloud_align::positions::OtherPositionsOptions {
            reach: 12.0,
            step: 0.25,
            sample: 1500,
            same_place: 0.5,
            same_turn: 0.05,
            max_tries: 12,
            clear_share: 0.005,
            clear_times: 3.0,
            leave_out: 2,
            thing_gap: 0.3,
            rival_share: 0.5,
            pick_accuracy: None,
        }),
    }
}

/// A scan of five million points: a grid over a curved roof.
fn big_scan(name: &str, step: f64, offset: (f64, f64)) -> Cloud {
    let n = 2236;
    let mut points: Vec<[f64; 3]> = Vec::with_capacity(n * n);
    for i in 0..n {
        for j in 0..n {
            // the point in the frame of the scanner, and the place it is at
            // in the world: both scans must see the same surface
            let x = (i as f64) * step;
            let y = (j as f64) * step;
            let z = ((x + offset.0) * 0.3).sin()
                + ((y + offset.1) * 0.3).cos()
                + ((x + offset.0) * 0.11).sin();
            points.push([x, y, z]);
        }
    }
    Cloud::from_f64(name, points, Some(Vec3::ZERO))
}

#[test]
#[ignore = "long: two scans of five million points"]
fn one_fit_of_two_scans_of_five_million_points() {
    // The memory before taking it: a point is 24 bytes, and a scan of five
    // million points holds the points, a copy of them in the search tree, the
    // normals and a thinned copy: about 400 MB a scan, 800 MB for the two.
    let start = Instant::now();
    let a = big_scan("first", 0.05, (0.0, 0.0));
    let b = big_scan("second", 0.05, (60.0, 60.0));
    println!("the two scans were made in {:.1} s", start.elapsed().as_secs_f64());
    let start = Instant::now();
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    println!("the two indexes were built in {:.1} s", start.elapsed().as_secs_f64());
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    let start = Instant::now();
    let outcome = fine_fit(
        &b,
        &index_b,
        &targets,
        // the start of the surveyor: a little out in place and in heading
        Pose {
            rotation: Mat3::rot_z(0.5_f64.to_radians()),
            shift: Vec3::new(60.4, 59.8, 0.0),
        },
        &fit_options(),
    );
    let seconds = start.elapsed().as_secs_f64();
    println!("the fit of two scans of five million points took {seconds:.1} s");
    println!("{}", format!("{outcome:?}").chars().take(200).collect::<String>());
    assert!(seconds < 10.0, "the fit should be under ten seconds, it took {seconds} s");
}

/// Cancel has to work within a second or so, wherever the run is.
#[test]
#[ignore = "long: two scans of five million points"]
fn cancel_works_soon_in_big_scans() {
    let a = big_scan("first", 0.05, (0.0, 0.0));
    let b = big_scan("second", 0.05, (60.0, 60.0));
    // runs `work`, presses Cancel after `wait`, and gives the time it then took
    let cancelled = |wait: f64, work: &(dyn Fn(&Watch<'_>) -> bool + Sync)| {
        let (stop, done) = (AtomicBool::new(false), AtomicU16::new(0));
        std::thread::scope(|scope| {
            let run = scope.spawn(|| (work(&Watch::new(&stop, &done)), Instant::now()));
            std::thread::sleep(Duration::from_secs_f64(wait));
            let pressed = Instant::now();
            stop.store(true, Ordering::Relaxed);
            let (stopped, end) = run.join().expect("the run");
            stopped.then(|| end.saturating_duration_since(pressed).as_secs_f64())
        })
    };
    let mut worst = 0.0f64;
    for wait in [0.05, 0.5, 2.0, 5.0] {
        let late = cancelled(wait, &|watch| CloudIndex::build_watched(&b, &index_options(), watch).is_none());
        println!("the index, stopped after {wait} s: {late:?} s");
        worst = worst.max(late.unwrap_or(0.0));
    }
    let ia = CloudIndex::build(&a, &index_options()).expect("index");
    let ib = CloudIndex::build(&b, &index_options()).expect("index");
    let start = Pose { rotation: Mat3::rot_z(0.5_f64.to_radians()), shift: Vec3::new(60.4, 59.8, 0.0) };
    for wait in [0.05, 0.5, 2.0, 5.0] {
        let late = cancelled(wait, &|watch| {
            let placed = [PlacedScan { cloud: &a, index: &ia }];
            matches!(fit_watched(&b, &ib, &placed, start, &fit_options(), watch), FineFitOutcome::Cancelled)
        });
        println!("the fit, stopped after {wait} s: {late:?} s");
        worst = worst.max(late.unwrap_or(0.0));
    }
    assert!(worst < 2.0, "Cancel took {worst:.1} s");
}
