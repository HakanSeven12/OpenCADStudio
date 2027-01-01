//! The adjustment from clouds with files, as the window runs it. Every scan
//! is made up.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use document::Handle;
use glam::{DQuat, DVec3};
use ocs_cloud_align::adjust::{NoAdjustment, PairUse};

use super::group::{is_whole, Frame, Linked};
use super::report::{round, write, Header};
use super::run::{run, Answer, Job, Kept, Member, Outcome, Target};
use super::settings::{Own, Setting, Settings, NEAR};
use super::{propose_role, Care, Known, PairWord, Role};
use crate::modules::civil::cloud_align::run::{Progress, Taken};
use crate::modules::civil::cloud_align::test_scans::{file, seen, street, Scan, AT};
use crate::scene::model::point_cloud::CloudView;

/// Four scanners round a block of the street.
const SCANNERS: [DVec3; 4] =
    [DVec3::new(0.5, -14.0, 1.6), DVec3::new(-0.8, -4.0, 1.7), DVec3::new(0.9, 6.0, 1.6), DVec3::new(-0.4, 16.0, 1.5)];

/// How far off each scan starts, and its heading.
const OFF: [(DVec3, f64); 4] = [
    (DVec3::ZERO, 0.0),
    (DVec3::new(0.021, -0.013, 0.008), 0.0006),
    (DVec3::new(0.034, 0.020, -0.011), -0.0009),
    (DVec3::new(-0.027, 0.041, 0.017), 0.0012),
];

fn vector(v: DVec3) -> document::types::Vector3 {
    document::types::Vector3::new(v.x, v.y, v.z)
}

/// Scan `k`, whose file has the scanner at zero, at true size and turned; its
/// place is `off`. The plan of the drawing is `scale` times the world. It has
/// a point every `step` degrees.
fn member(tag: &str, step: f64, k: usize, off: (DVec3, f64), scale: f64, body: Option<usize>) -> Member {
    let scene = street();
    let turned = DQuat::from_rotation_z(0.6 * k as f64);
    let points: Vec<DVec3> = seen(&scene, &Scan { at: SCANNERS[k], step, up: 70.0, range: 30.0, seed: 3 + 8 * k as u64 })
        .into_iter()
        .map(|p| turned.inverse() * (p - SCANNERS[k]))
        .collect();
    let plan = DVec3::new(scale, scale, 1.0);
    let turn = DQuat::from_rotation_z(off.1) * turned;
    let frame = Frame { origin: AT + SCANNERS[k] * plan + off.0, axes: [DVec3::X, DVec3::Y, DVec3::Z].map(|a| turn * a * plan) };
    let file = file(&format!("{tag}-{k}"), &points);
    let view = CloudView::test_placed(&format!("scan {k}"), &file, vector(frame.origin), frame.axes.map(vector));
    Member { handle: Handle::new(100 + k as u64), taken: Taken { view, scanner: Some(frame.origin) }, frame, body }
}

fn job(tag: &str, step: f64, scale: f64) -> Job {
    let members = (0..4).map(|k| member(tag, step, k, OFF[k], scale, k.checked_sub(1))).collect();
    Job {
        members,
        targets: Vec::new(),
        left_out: BTreeSet::new(),
        settings: Settings::default(),
        level_held: true,
        look_elsewhere: false,
        metres: 1.0,
    }
}

fn adjusted(job: &Job, kept: &Kept) -> Outcome {
    match run(job, &Progress::default(), kept) {
        Some(Answer::Adjusted(outcome)) => *outcome,
        other => panic!("{other:?}"),
    }
}

/// How far cloud `k` lies from its true place, 10 m round its scanner.
fn off(o: &Outcome, k: usize, scale: f64) -> f64 {
    let frame = o.frame(k);
    let turned = DQuat::from_rotation_z(0.6 * k as f64);
    let plan = DVec3::new(scale, scale, 1.0);
    let miss = |p: DVec3| {
        let at = frame.origin + frame.axes[0] * p.x + frame.axes[1] * p.y + frame.axes[2] * p.z;
        (at - (AT + (SCANNERS[k] + turned * p) * plan)).length()
    };
    [DVec3::X * 10.0, DVec3::Y * 10.0, DVec3::new(-10.0, 0.0, 3.0)].into_iter().map(miss).fold(0.0, f64::max)
}

#[test]
fn the_clouds_of_a_street_come_to_their_places_at_the_scale_of_the_grid() {
    let scale = 0.9996;
    let job = job("adjust-street", 0.8, scale);
    let kept = Kept::default();
    let o = adjusted(&job, &kept);
    for k in 0..4 {
        assert!(off(&o, k, scale) < 0.003, "scan {k} is {} m off", off(&o, k, scale));
        let axes = o.frame(k).axes;
        assert!((axes[0].length() - scale).abs() < 1e-12 && (axes[2] - DVec3::Z).length() < 1e-12, "{axes:?}");
        // the view shows it where Accept puts it
        let shown = o.placement(k).drawing_point(job.members[k].frame.origin, 1.0);
        assert!((shown - o.frame(k).origin).length() < 1e-9);
    }
    assert_eq!(o.frame(0), job.members[0].frame);
    assert!(o.adjusted.agrees(), "{:?}", o.adjusted.pairs);
    assert!(o.adjusted.loops.iter().any(|l| round(&o, &l.pairs).len() >= 3));

    // leaving a pair out does not fit the others again, and says so
    let pairs = kept.pairs();
    let mut fewer = job.clone();
    fewer.left_out.insert((job.members[1].handle, job.members[2].handle));
    let progress = Progress::default();
    let Some(Answer::Adjusted(again)) = run(&fewer, &progress, &kept) else { panic!("nothing") };
    assert_eq!((kept.pairs(), progress.percent.load(Ordering::Relaxed) <= 100), (pairs, true));
    let out = again.adjusted.pairs.iter().find(|p| p.role == PairUse::LeftOut).expect("the pair left out");
    assert_eq!((again.pair_word(out), again.pair_care(out)), (PairWord::LeftOut, Care::Quiet));
    // nor does another order of the clouds, or one that is gone
    let without = |gone: usize| {
        let mut other = job.clone();
        other.members.remove(gone);
        other.members.swap(1, 2);
        for (k, m) in other.members.iter_mut().enumerate() {
            m.body = k.checked_sub(1);
        }
        other
    };
    let fewer = adjusted(&without(3), &kept);
    assert_eq!([1, 2].map(|s| fewer.name(s)), ["scan 2", "scan 1"]);
    assert!(kept.pairs() < pairs);
    let place = |station: usize, scan: usize| (fewer.frame(station).origin - (AT + SCANNERS[scan] * DVec3::new(scale, scale, 1.0))).length();
    assert!(place(1, 2) < 0.003 && place(2, 1) < 0.003, "{} {}", place(1, 2), place(2, 1));
    // without scan 1 nothing holds the others along the street, and it says so
    let slides = adjusted(&without(1), &Kept::default());
    assert!(slides.care() >= Care::Look);
    assert!(slides.adjusted.stations[1..].iter().all(|s| !s.held || !s.loose.is_empty()), "{:?}", slides.adjusted.stations);
}

#[test]
fn the_report_says_what_the_window_says() {
    let mut job = job("adjust-report", 0.8, 1.0);
    let spot = |k: usize, name: &str, used, wrong: DVec3| {
        // the scanner itself serves as a target
        Target { cloud: job.members[k].handle, name: name.into(), at: job.members[k].frame.origin, known: AT + SCANNERS[k] + wrong, used }
    };
    job.targets = vec![spot(3, "T1", true, DVec3::ZERO), spot(1, "T2", false, DVec3::X * 0.08)];
    let o = adjusted(&job, &Kept::default());
    assert!(!o.adjusted.marks[0].disagrees && o.adjusted.marks[1].disagrees);
    assert_eq!(o.care(), Care::Bad);
    let header = Header { date: "2026-01-02".into(), drawing: "street, north.dwg".into(), accepted: false };
    let (text, csv) = write(&o, &header);
    for part in ["NOT accepted", "Clouds\n", "Pairs\n", "Loops\n", "Targets\n", "Settings\n", "scan 0", "T2", "DISAGREES", "Disagrees", "0.005", "were not looked for"] {
        assert!(text.contains(part), "{part} is not in\n{text}");
    }
    assert!(csv.contains("Drawing,\"street, north.dwg\"\r\n") && csv.contains("# Pairs\r\nCloud A,Cloud B,"));
    // the same tables
    let rows = |part: &str| csv.split(&format!("# {part}\r\n")).nth(1).map(|t| t.split("\r\n\r\n").next().unwrap().trim().lines().count() - 1);
    assert_eq!(rows("Clouds"), Some(4));
    assert_eq!(rows("Pairs"), Some(o.adjusted.pairs.len()));
    assert_eq!(rows("Targets"), Some(2));
    println!("{text}");
}

#[test]
fn what_stops_a_run_is_said() {
    let mut job = job("adjust-stops", 1.2, 1.0);
    let progress = Progress::default();
    progress.stop.store(true, Ordering::Relaxed);
    assert!(run(&job, &progress, &Kept::default()).is_none());
    for m in &mut job.members {
        m.body = None;
    }
    job.members.truncate(2);
    assert!(matches!(run(&job, &Progress::default(), &Kept::default()), Some(Answer::Nothing(NoAdjustment::NothingMoves))));
    job.members[1].taken.view.source = "nowhere.las".into();
    assert!(matches!(run(&job, &Progress::default(), &Kept::default()), Some(Answer::Refused(_))));
}

#[test]
fn a_group_goes_along_with_the_cloud_that_was_placed() {
    // linked near zero, at true size
    let turned = |z: f64| DQuat::from_rotation_z(z);
    let frame = |origin: DVec3, z: f64| Frame { origin, axes: [DVec3::X, DVec3::Y, DVec3::Z].map(|a| turned(z) * a) };
    let linked = [frame(DVec3::new(3.0, 1.0, 0.2), 0.3), frame(DVec3::new(20.0, -4.0, 0.5), -1.1)];
    // then the first one was placed, scaled in plan
    let plan = DVec3::new(0.9996, 0.9996, 1.0);
    let place = |f: &Frame| Frame { origin: AT + turned(0.8) * f.origin * plan, axes: f.axes.map(|a| turned(0.8) * a * plan) };
    let now = place(&linked[0]);
    let along = linked[1].along(&linked[0], &now).expect("it goes along");
    assert!(along.is_same(&place(&linked[1])), "{along:?}");
    assert!((along.plan_scale() - 0.9996).abs() < 1e-12 && (along.axes[2] - DVec3::Z).length() < 1e-12);
    let state = |now: [Frame; 2]| [Linked { linked: linked[0], now: now[0] }, Linked { linked: linked[1], now: now[1] }];
    assert!(is_whole(&state(linked)) && is_whole(&state([now, along])));
    assert!(!is_whole(&state([now, linked[1]])));
    assert_eq!(Frame::from_numbers(&along.numbers()), along);
    assert_eq!(linked[0].plan_scale(), 1.0);
}

#[test]
fn the_roles_come_from_what_the_drawing_knows() {
    let role = |georeferenced, placed_by_fit| propose_role(Known { georeferenced, placed_by_fit });
    assert_eq!([role(true, false), role(true, true), role(false, false), role(false, true)], [Role::Fixed, Role::Moves, Role::LeftOut, Role::LeftOut]);
}

#[test]
fn a_setting_takes_only_what_it_can_be() {
    let mut settings = Settings::default();
    for (setting, value) in NEAR {
        assert_eq!(settings.fit.get(*setting), *value);
    }
    let own = Setting::Own(Own::WeakOverlap);
    assert!(settings.set(own, 35.0) && !settings.set(own, 101.0) && !settings.set(own, f64::NAN));
    assert_eq!(settings.get(own), 35.0);
    assert!(!settings.set(Setting::Own(Own::Rounds), 1.5) && !settings.set(Setting::Own(Own::Rounds), 0.0));
    // a search of too many steps, and one that ends before it starts
    for (setting, value) in [(Own::WideStep, 1e-6), (Own::WideStart, 0.01)] {
        let mut settings = Settings::default();
        assert!(settings.in_order() && settings.set(Setting::Own(setting), value) && !settings.in_order());
    }
    assert!(settings.options(true, false).fit.other_positions.is_none());
    assert!(settings.options(true, true).fit.other_positions.is_some_and(|o| o.pick_accuracy.is_none()));
}
