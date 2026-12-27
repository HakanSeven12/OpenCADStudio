//! All scans adjusted together, on made-up scenes whose answer is known, at
//! the coordinates of a map grid.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use ocs_cloud_align::adjust::{adjust, AdjustOptions, Adjusted, Mark, NoAdjustment, PairFit, PairUse, Station};
use ocs_cloud_align::cloud::{Cloud, CloudIndex, Pose};
use ocs_cloud_align::fine_fit::FitLevel;
use ocs_cloud_align::math::{Mat3, Vec3};
use ocs_cloud_align::watch::Watch;

use crate::common::{fit_options, index_options, other_positions};
use crate::scene::{scan, Prim, Rng, ScanSettings, Scene};

const GRID: Vec3 = Vec3 { x: 500_000.0, y: 6_900_000.0, z: 40.0 };

/// A house with things round it, all of them different: one can walk round.
pub fn block() -> Scene {
    let mut s = Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    let mut add = |x: f64, y: f64, w: f64, d: f64, h: f64| {
        s.add(Prim::Box { min: Vec3::new(x, y, 0.0), max: Vec3::new(x + w, y + d, h) });
    };
    // the house in the middle with a porch, and what stands round it
    add(-8.0, -6.0, 16.0, 12.0, 6.0);
    add(8.0, -2.0, 1.5, 3.0, 3.0);
    add(-10.0, 3.0, 2.0, 1.2, 2.5);
    add(-24.0, -20.0, 5.0, 11.0, 4.5);
    add(-26.0, 0.0, 6.0, 14.0, 6.5);
    add(-12.0, 18.0, 9.0, 5.0, 4.0);
    add(3.0, 19.0, 14.0, 6.0, 7.0);
    add(20.0, 4.0, 5.0, 9.0, 5.0);
    add(19.0, -16.0, 7.0, 12.0, 6.0);
    add(-9.0, -24.0, 6.0, 5.0, 3.5);
    add(4.0, -23.0, 10.0, 4.0, 5.5);
    for (x, y) in [(-15.0, -12.0), (14.0, 13.0), (13.5, -11.0), (-14.0, 13.5), (0.5, 12.5), (-1.0, -12.0)] {
        add(x, y, 0.35, 0.35, 6.0);
    }
    s
}

/// Six stations on the way round the house of `block`.
const ROUND: [Vec3; 6] = [
    Vec3 { x: -4.0, y: -11.0, z: 1.6 },
    Vec3 { x: 11.0, y: -9.0, z: 1.7 },
    Vec3 { x: 13.0, y: 6.0, z: 1.5 },
    Vec3 { x: 2.0, y: 13.5, z: 1.6 },
    Vec3 { x: -12.0, y: 9.0, z: 1.7 },
    Vec3 { x: -13.0, y: -5.0, z: 1.6 },
];

struct Site {
    clouds: Vec<Cloud>,
    index: Vec<CloudIndex>,
    truth: Vec<Pose>,
    bodies: Vec<Option<usize>>,
}

/// How far off a scan is put, and turned, in metres and radians.
type Off = (Vec3, Vec3);

fn off(e: f64, n: f64, h: f64, heading: f64) -> Off {
    (Vec3::new(e, n, h), Vec3::new(0.0, 0.0, heading))
}

impl Site {
    /// Scans of `scene` from `spots`, each put off its place by `offs`. The
    /// plan of the world is scaled by `scale`; the scans are at true size.
    fn new(scene: &Scene, spots: &[Vec3], offs: &[Off], scale: f64, change: impl Fn(usize, Vec3) -> Vec3) -> Site {
        let mut site = Site { clouds: Vec::new(), index: Vec::new(), truth: Vec::new(), bodies: Vec::new() };
        for (k, (spot, (shift, turn))) in spots.iter().zip(offs).enumerate() {
            let heading = 0.7 * k as f64;
            let settings = ScanSettings {
                position: *spot,
                heading,
                horizontal_fov: 360f64.to_radians(),
                vertical_fov: 100f64.to_radians(),
                step: 0.75f64.to_radians(),
                max_range: 32.0,
                noise: 0.002,
                seed: 40 + k as u64,
            };
            let points = scan(scene, &settings).into_iter().map(|p| change(k, p).to_array()).collect();
            let mut cloud = Cloud::from_f64(&format!("scan {k}"), points, Some(Vec3::ZERO));
            let truth = Pose { rotation: Mat3::rot_z(heading), shift: GRID + Vec3::new(spot.x * scale, spot.y * scale, spot.z) };
            cloud.set_scale_value(scale);
            cloud.set_pose(Pose { rotation: Mat3::from_rotation_vector(*turn).mul(&truth.rotation), shift: truth.shift + *shift });
            site.index.push(CloudIndex::build(&cloud, &index_options()).expect("index"));
            site.clouds.push(cloud);
            site.truth.push(truth);
            site.bodies.push(k.checked_sub(1));
        }
        site
    }

    fn stations(&self) -> Vec<Station<'_>> {
        let all = self.clouds.iter().zip(&self.index).zip(&self.bodies);
        all.map(|((cloud, index), body)| Station { cloud, index, body: *body }).collect()
    }

    fn run(&self, marks: &[Mark], out: &[(usize, usize)], options: &AdjustOptions, fits: &mut Vec<PairFit>) -> Adjusted {
        let out: BTreeSet<(usize, usize)> = out.iter().copied().collect();
        let done = adjust(&self.stations(), marks, &out, options, fits, &Watch::never()).expect("nobody stopped it").expect("adjusted");
        for (k, s) in done.stations.iter().enumerate() {
            let known = s.accuracy.map_or("fixed".to_string(), |a| format!("±{:.1} {:.1} {:.1} mm", a.shift[0] * 1e3, a.shift[1] * 1e3, a.shift[2] * 1e3));
            println!("scan {k}: moved {:.1} mm, true error {:.2} mm, {known}, checked {}", s.moved * 1e3, self.error(&done, k) * 1e3, s.checked);
        }
        for p in &done.pairs {
            let look = p.misfit.map_or((0.0, 0.0), |m| (m.rms * 1e3, m.overlap_share));
            println!(
                "pair {}-{} {:?}: near {:.2}, {:.1} mm, then {:.1} mm; misses {:.1} mm, overlap {:.2}, checked {:.2}, ratio {:.1}{}",
                p.a, p.b, p.role, fits[p.fit].near, p.before * 1e3, p.after * 1e3, look.0, look.1, p.checked, p.ratio, if p.disagrees { " DISAGREES" } else if p.should_have_fitted { " SHOULD FIT" } else { "" }
            );
        }
        println!("loops {:?}", done.loops.iter().map(|l| (l.pairs.len(), (l.shift.norm() * 1e4).round() / 10.0, (l.ratio * 10.0).round() / 10.0)).collect::<Vec<_>>());
        println!("spread {:?}, {:?}", done.spread, done.suspects);
        done
    }

    /// How far the middle of what scan `k` sees lies from its true place.
    fn error(&self, done: &Adjusted, k: usize) -> f64 {
        let cloud = &self.clouds[k];
        let mut truth = cloud.clone();
        truth.set_pose(self.truth[k]);
        let far = [Vec3::new(9.0, 0.0, 1.0), Vec3::new(-9.0, 0.0, 1.0), Vec3::new(0.0, 9.0, 3.0)];
        far.iter().map(|p| (done.moved(self.bodies[k], cloud.world_point(*p)) - truth.world_point(*p)).norm()).fold(0.0, f64::max)
    }
}

fn options() -> AdjustOptions {
    let mut fit = fit_options();
    fit.level = FitLevel::Held;
    fit.search_start = 0.5;
    fit.search_step = 0.1;
    fit.min_overlap_share = 0.1;
    AdjustOptions {
        fit,
        wide_start: 2.0,
        wide_step: 0.4,
        overlaps_well: 0.3,
        sample: 2000,
        link_accuracy: 0.001,
        clear_factor: 3.0,
        disagrees: 0.005,
        inside_disagrees: 0.010,
        rounds: 3,
    }
}

/// Each scan was put onto the one before with a small error, and the errors
/// add up: the last one is 75 mm off and does not meet the first.
fn drift() -> Vec<Off> {
    (0..6).map(|k| f64::from(k)).map(|k| off(0.012 * k, -0.008 * k, 0.004 * k, 0.0006 * k)).collect()
}

fn same(_: usize, p: Vec3) -> Vec3 {
    p
}

#[test]
fn a_loop_of_scans_closes_and_every_scan_comes_to_its_place() {
    let site = Site::new(&block(), &ROUND, &drift(), 1.0, same);
    let before: Vec<Pose> = site.clouds.iter().map(|c| c.pose()).collect();
    let done = site.run(&[], &[], &options(), &mut Vec::new());
    assert!(done.agrees() && !done.loops.is_empty());
    assert!(done.loops.iter().all(|l| l.shift.norm() < 0.004));
    for (k, s) in done.stations.iter().enumerate() {
        let error = site.error(&done, k);
        assert!(error < 0.002, "scan {k} is {error} m off");
        assert!(s.held && s.checked && s.loose.is_empty());
        let Some(known) = s.accuracy else { continue };
        let known = Vec3::from_array(known.shift).norm();
        assert!(error < 3.0 * known + 0.0005 && known < 0.003, "scan {k}: {error} against {known}");
    }
    // it was only worked out
    assert_eq!(before, site.clouds.iter().map(|c| c.pose()).collect::<Vec<_>>());
    assert!(done.stations[5].moved > 0.05 && done.stations[0].moved == 0.0);
}

/// The scans are at true size and the world is a grid: the factor stays, the
/// heights are never scaled.
#[test]
fn a_loop_closes_with_a_plan_scale() {
    let site = Site::new(&block(), &ROUND, &drift(), 0.9996, same);
    let done = site.run(&[], &[], &options(), &mut Vec::new());
    assert!(done.agrees());
    for k in 0..6 {
        assert!(site.error(&done, k) < 0.002);
        assert_eq!(site.clouds[k].scale_value(), 0.9996);
    }
}

/// With the level free, scans that lean come upright again.
#[test]
fn a_free_level_takes_the_lean_out() {
    let mut offs = drift();
    offs[2].1.x = 0.002;
    offs[4].1.y = -0.0015;
    let site = Site::new(&block(), &ROUND, &offs, 1.0, same);
    let mut free = options();
    free.fit.level = FitLevel::Free;
    let done = site.run(&[], &[], &free, &mut Vec::new());
    assert!(done.agrees());
    for k in 0..6 {
        assert!(site.error(&done, k) < 0.0025, "scan {k}");
    }
    let turn = done.stations[2].turn;
    assert!((turn.x + 0.002).abs() < 2e-4, "{turn:?}");
}

/// Scans 1 to 4 came linked from other software, and in there scan 3 is 45 mm
/// off. The link is shown and the station named; nobody takes it out but the
/// user.
#[test]
fn a_wrong_link_in_a_group_is_shown_and_the_station_can_be_taken_out() {
    let mut offs = vec![off(0.02, -0.015, 0.01, 0.001); 6];
    offs[0] = off(0.0, 0.0, 0.0, 0.0);
    // the group turned as one would shift each scan by its own amount
    for o in &mut offs {
        o.1.z = 0.0;
    }
    offs[3].0.x += 0.036;
    offs[3].0.y += 0.027;
    let mut site = Site::new(&block(), &ROUND, &offs, 1.0, same);
    site.bodies = vec![None, Some(0), Some(0), Some(0), Some(0), Some(1)];
    let mut fits = Vec::new();
    let done = site.run(&[], &[], &options(), &mut fits);
    assert!(!done.agrees());
    let bad: Vec<_> = done.pairs.iter().filter(|p| p.role == PairUse::Inside && p.disagrees).collect();
    assert!(!bad.is_empty() && bad.iter().all(|p| p.a == 3 || p.b == 3), "{bad:?}");
    assert!(bad.iter().all(|p| (p.before - 0.045).abs() < 0.004));
    assert_eq!(done.suspects.inside, [3]);
    // still in the group: it moved with it
    assert_eq!(done.stations[3].shift.z, done.stations[2].shift.z);
    // taken out by the user: it goes to its own place, without fitting anew
    site.bodies[3] = Some(2);
    let known = fits.len();
    let done = site.run(&[], &[], &options(), &mut fits);
    assert_eq!(fits.len(), known);
    assert!(done.agrees() && done.suspects.inside.is_empty());
    for k in 0..6 {
        assert!(site.error(&done, k) < 0.002, "scan {k}");
    }
}

/// All but the fixed scan came linked, and scan 5, which overlaps with the
/// fixed one, is off in there. That bends the honest pairs to the fixed scan:
/// only the link inside is blamed, not one of them.
#[test]
fn a_wrong_link_in_a_group_does_not_blame_an_honest_pair() {
    let mut offs = vec![off(0.0, 0.0, 0.0, 0.0); 6];
    offs[5].0.x += 0.045;
    let mut site = Site::new(&block(), &ROUND, &offs, 1.0, same);
    site.bodies = vec![None, Some(0), Some(0), Some(0), Some(0), Some(0)];
    let done = site.run(&[], &[], &options(), &mut Vec::new());
    assert!(done.pairs.iter().any(|p| p.role == PairUse::Adjusted && p.disagrees), "{:?}", done.pairs);
    assert_eq!(done.suspects.inside, [5]);
    assert!(done.suspects.pairs.is_empty() && done.suspects.stations.is_empty(), "{:?}", done.suspects);
}

/// The tripod of scan 2 sank while it turned: one half of what it saw is
/// 40 mm out against the other. No link to it can be right.
#[test]
fn a_bad_station_does_not_pass_as_good() {
    let bent = |k: usize, p: Vec3| if k == 2 && p.x > 0.0 { p + Vec3::new(0.030, -0.020, 0.025) } else { p };
    let site = Site::new(&block(), &ROUND, &drift(), 1.0, bent);
    let done = site.run(&[], &[], &options(), &mut Vec::new());
    let of_two = |p: &&ocs_cloud_align::adjust::PairState| p.a == 2 || p.b == 2;
    let odd = |p: &ocs_cloud_align::adjust::PairState| p.disagrees || p.should_have_fitted;
    assert!(done.pairs.iter().filter(of_two).any(odd), "nothing shows");
    assert!(done.pairs.iter().filter(|p| !of_two(p)).all(|p| !odd(p)));
}

/// Along a plain wall nothing holds a scan: that is said, however good the
/// misses look, and the scan is not slid about.
#[test]
fn a_weakly_held_chain_says_so() {
    let spots = [0.0, 9.0, 18.0].map(|y| Vec3::new(0.0, y, 1.6));
    let offs = [off(0.0, 0.0, 0.0, 0.0), off(0.02, 0.03, 0.01, 0.0005), off(0.03, 0.05, 0.02, 0.001)];
    let site = Site::new(&crate::scene::wall(), &spots, &offs, 1.0, same);
    let mut o = options();
    // plain walls end where the range of the scanner does
    o.fit.see_through = None;
    let done = site.run(&[], &[], &o, &mut Vec::new());
    for k in [1, 2] {
        let s = &done.stations[k];
        let slide = s.loose.iter().find(|w| w.slide).expect("it can slide");
        assert!(slide.direction.y.abs() > 0.99, "{slide:?}");
        let known = s.accuracy.expect("held").shift;
        // across the wall it is right, along it the error is within what it says
        assert!(known[0] < 0.01 && known[1] > 0.1, "{known:?}");
        assert!((s.shift.x + offs[k].0.x).abs() < 0.004 + 3.0 * known[0], "{s:?}");
        assert!((s.shift.y + offs[k].0.y).abs() < known[1]);
    }
}

/// An open chain cannot be checked by itself; a target at its end holds it,
/// and one that only checks shows what is left.
#[test]
fn targets_hold_and_check_an_open_chain() {
    let site = Site::new(&block(), &ROUND[..3], &drift()[..3], 1.0, same);
    let mut o = options();
    o.rounds = 1;
    // only the links from one scan to the next
    let chain = [(0, 2)];
    let mut fits = Vec::new();
    let done = site.run(&[], &chain, &o, &mut fits);
    assert!(done.spread.is_none() && done.stations[1..].iter().all(|s| s.held && !s.checked));
    // three spots of the last scan with coordinates known to 2 mm
    let mut rng = Rng::new(4);
    let mark = |p: Vec3, used: bool, rng: &mut Rng| {
        let mut truth = site.clouds[2].clone();
        truth.set_pose(site.truth[2]);
        let known = truth.world_point(p) + Vec3::new(rng.normal(), rng.normal(), rng.normal()) * 0.001;
        Mark { station: 2, at: site.clouds[2].world_point(p), known, accuracy: 0.002, used }
    };
    let spots = [Vec3::new(8.0, 2.0, 0.5), Vec3::new(-7.0, 3.0, 1.0), Vec3::new(1.0, -9.0, 0.0)];
    let mut marks: Vec<Mark> = spots.iter().map(|p| mark(*p, true, &mut rng)).collect();
    marks[2].used = false;
    let done = site.run(&marks, &chain, &o, &mut fits);
    assert!(done.stations.iter().all(|s| s.checked) && done.spread.is_some());
    assert!(done.agrees());
    assert!(done.marks[2].before.norm() > 0.02 && done.marks[2].after.norm() < 0.005, "{:?}", done.marks);
    // a target typed 50 mm wrong does not go unseen
    marks[0].known.x += 0.05;
    let done = site.run(&marks, &chain, &o, &mut fits);
    assert!(!done.agrees() && done.marks.iter().any(|m| m.disagrees));
}

/// Targets alone hold a network with no fixed scan.
#[test]
fn targets_alone_are_enough() {
    let mut site = Site::new(&block(), &ROUND, &drift(), 1.0, same);
    site.bodies = (0..6).map(Some).collect();
    let mark = |k: usize, p: Vec3| {
        let mut truth = site.clouds[k].clone();
        truth.set_pose(site.truth[k]);
        Mark { station: k, at: site.clouds[k].world_point(p), known: truth.world_point(p), accuracy: 0.002, used: true }
    };
    let marks = [mark(0, Vec3::new(5.0, 1.0, 0.5)), mark(2, Vec3::new(-6.0, 4.0, 1.0)), mark(4, Vec3::new(3.0, -7.0, 0.0))];
    let done = site.run(&marks, &[], &options(), &mut Vec::new());
    for k in 0..6 {
        assert!(site.error(&done, k) < 0.003, "scan {k}");
    }
}

#[test]
fn what_cannot_be_adjusted_is_refused_with_its_reason() {
    let mut site = Site::new(&block(), &ROUND[..2], &drift()[..2], 1.0, same);
    let go = |site: &Site| adjust(&site.stations(), &[], &BTreeSet::new(), &options(), &mut Vec::new(), &Watch::never()).expect("not stopped");
    site.bodies = vec![None, None];
    assert_eq!(go(&site).unwrap_err(), NoAdjustment::NothingMoves);
    site.bodies = vec![Some(0), Some(1)];
    assert_eq!(go(&site).unwrap_err(), NoAdjustment::NothingFixed);
    // far away from each other
    site.bodies = vec![None, Some(0)];
    let pose = site.clouds[1].pose();
    site.clouds[1].set_pose(Pose { shift: pose.shift + Vec3::new(400.0, 0.0, 0.0), ..pose });
    assert_eq!(go(&site).unwrap_err(), NoAdjustment::NoLinks);
}

/// Two scans that hang on nothing fixed stay where they are, and that is
/// said.
#[test]
fn a_part_that_hangs_on_nothing_stays_where_it_is() {
    let away = Vec3::new(400.0, 0.0, 0.0);
    let mut site = Site::new(&block(), &ROUND[..4], &drift()[..4], 1.0, same);
    for k in [2, 3] {
        let pose = site.clouds[k].pose();
        site.clouds[k].set_pose(Pose { shift: pose.shift + away, ..pose });
    }
    let done = site.run(&[], &[], &options(), &mut Vec::new());
    assert!(done.stations[1].held && done.stations[1].moved > 0.0);
    for k in [2, 3] {
        assert!(!done.stations[k].held && done.stations[k].moved == 0.0 && done.stations[k].accuracy.is_none());
    }
    assert!(done.pairs.iter().any(|p| p.role == PairUse::HangsLoose));
}

/// Under a bridge that repeats, a pair fits at many places. The nearest is
/// taken, and it is said that there are others.
#[test]
fn a_pair_that_fits_at_several_places_says_so() {
    let spots = [Vec3::new(0.3, -1.0, 1.6), Vec3::new(1.9, 3.0, 1.7)];
    let offs = [off(0.0, 0.0, 0.0, 0.0), off(0.02, 0.03, 0.01, 0.0005)];
    let site = Site::new(&crate::scene::bridge(), &spots, &offs, 1.0, same);
    let mut o = options();
    let mut others = other_positions();
    others.max_tries = 4;
    o.fit.other_positions = Some(others);
    let mut fits = Vec::new();
    let done = site.run(&[], &[], &o, &mut fits);
    let link = fits[0].outcome.as_ref().expect("a link");
    assert!(link.places > 1 && link.better_elsewhere.is_none(), "{link:?}");
    assert!(site.error(&done, 1) < 0.003);
}

#[test]
fn a_stopped_adjustment_ends_without_an_answer() {
    let site = Site::new(&block(), &ROUND[..3], &drift()[..3], 1.0, same);
    for stop_at in [0u16, 200, 960] {
        let (stop, done, working) = (AtomicBool::new(stop_at == 0), AtomicU16::new(0), AtomicBool::new(true));
        let out = std::thread::scope(|scope| {
            scope.spawn(|| {
                while working.load(Ordering::Relaxed) {
                    if done.load(Ordering::Relaxed) >= stop_at {
                        stop.store(true, Ordering::Relaxed);
                    }
                    std::hint::spin_loop();
                }
            });
            let out = adjust(&site.stations(), &[], &BTreeSet::new(), &options(), &mut Vec::new(), &Watch::new(&stop, &done));
            working.store(false, Ordering::Relaxed);
            out
        });
        // At the very end it may have been too late.
        assert!(out.is_none() || (stop_at > 900 && done.load(Ordering::Relaxed) == 1000), "stopped at {stop_at}");
    }
}

/// What a loop of six scans costs, with and without the look for other
/// places. Run it alone.
#[test]
#[ignore = "timing"]
fn timing_of_a_loop() {
    let site = Site::new(&block(), &ROUND, &drift(), 1.0, same);
    println!("{} points in scan 0, {} kept", site.clouds[0].len(), site.index[0].points.len());
    for others in [None, Some(other_positions())] {
        let mut o = options();
        o.fit.other_positions = others;
        let (mut fits, from) = (Vec::new(), std::time::Instant::now());
        let done = adjust(&site.stations(), &[], &BTreeSet::new(), &o, &mut fits, &Watch::never()).expect("not stopped").expect("adjusted");
        let first = from.elapsed();
        let from = std::time::Instant::now();
        adjust(&site.stations(), &[], &BTreeSet::from([(0, 1)]), &o, &mut fits, &Watch::never()).expect("not stopped").expect("adjusted");
        println!("{} pairs {first:?}, again {:?}, places {:?}", fits.len(), from.elapsed(), fits.iter().map(|f| f.outcome.as_ref().map_or(0, |l| l.places)).collect::<Vec<_>>());
        assert!(done.agrees());
    }
}
