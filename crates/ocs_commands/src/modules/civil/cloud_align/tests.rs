//! The logic behind the Align Point Cloud window, on made-up scans.

use std::f64::consts::FRAC_PI_2;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use glam::DVec3;

use super::run::{run, Answer, Job, Kept, Progress, Refusal, Taken};
use super::settings::{Choices, Setting, Settings, Unit, SETTINGS};
use super::test_scans::{away, bridge, cutting, file, seen, street, Scan, Scene, AT, BEAMS};
use super::*;
use crate::scene::model::point_cloud::CloudView;

/// The same spot on the fixed cloud and on the one to move, for spots of the
/// scene; the picks are some centimetres out.
fn pairs(spots: &[[f64; 3]], scale: f64) -> Vec<Pair> {
    let out = [DVec3::new(0.05, -0.04, 0.03), DVec3::new(-0.05, 0.04, -0.02), DVec3::new(0.01, 0.06, 0.03)];
    let whole = |(spot, out): (&[f64; 3], DVec3)| {
        let p = DVec3::from(*spot);
        Pair { fixed: Some(grid(p, scale) + out), moving: Some(away(p)) }
    };
    spots.iter().zip(out).map(whole).collect()
}

/// Where a spot of the scene lies in a drawing whose plan has this scale.
fn grid(p: DVec3, scale: f64) -> DVec3 {
    AT + DVec3::new(p.x * scale, p.y * scale, p.z)
}

const CORNERS: [[f64; 3]; 3] = [[-7.5, -5.0, 5.0], [7.5, 11.0, 6.0], [5.3, 8.0, 8.0]];

struct Site {
    scene: Scene,
    tag: &'static str,
    at: [DVec3; 2],
    scan: Scan,
    scale: f64,
    known: bool,
}

impl Site {
    fn new(tag: &'static str, scene: Scene) -> Self {
        let at = [DVec3::new(0.5, -6.0, 1.6), DVec3::new(-0.8, 3.0, 1.7)];
        let scan = Scan { at: at[0], step: 0.8, up: 70.0, range: 40.0, seed: 5 };
        Self { scene, tag, at, scan, scale: 1.0, known: true }
    }

    fn job(&self) -> Job {
        let look = |k: usize| seen(&self.scene, &Scan { at: self.at[k], seed: 5 + k as u64 * 8, ..self.scan });
        let place = |points: Vec<DVec3>, to: &dyn Fn(DVec3) -> DVec3| points.into_iter().map(to).collect::<Vec<_>>();
        let fixed = place(look(0), &|p| grid(p, self.scale));
        let moving = place(look(1), &away);
        let taken = |name: &str, points: &[DVec3], scanner: DVec3| {
            let path = file(&format!("{}-{name}", self.tag), points);
            Taken { view: CloudView::test_as_is(name, &path), scanner: self.known.then_some(scanner) }
        };
        let choices = Choices { scale: self.scale, level_held: true, nothing_moved: false };
        Job {
            onto: vec![taken("fixed", &fixed, grid(self.at[0], self.scale))],
            moving: taken("moving", &moving, away(self.at[1])),
            start: start(&pairs(&CORNERS, self.scale), self.scale, true, 1.0).expect("a start").place,
            settings: Settings::default(),
            choices,
            metres: 1.0,
        }
    }

    /// How far a place puts the corners from where they belong.
    fn off(&self, place: &Placement) -> f64 {
        CORNERS.iter().map(|c| (place.point(away(DVec3::from(*c))) - grid(DVec3::from(*c), self.scale)).length()).fold(0.0, f64::max)
    }
}

fn answer(job: &Job) -> Answer {
    run(job, &Progress::default(), &Kept::default()).expect("nobody stopped it")
}

#[test]
fn the_start_puts_the_picks_on_each_other_and_shows_each_miss() {
    let picks = pairs(&CORNERS, 0.9996);
    let got = start(&picks, 0.9996, true, 1.0).expect("a start");
    for (pair, miss) in picks.iter().zip(&got.misses) {
        let off = (got.place.point(pair.moving.unwrap()) - pair.fixed.unwrap()).length();
        assert!((off - miss.unwrap()).abs() < 1e-6 && off < 0.12, "{off} {miss:?}");
    }
    // the same in a drawing in millimetres
    let mm: Vec<Pair> = picks.iter().map(|p| Pair { fixed: p.fixed.map(|v| v * 1000.0), moving: p.moving.map(|v| v * 1000.0) }).collect();
    let in_mm = start(&mm, 0.9996, true, 0.001).expect("a start");
    assert!((in_mm.misses[1].unwrap() - got.misses[1].unwrap() * 1000.0).abs() < 1e-2);
    let p = away(DVec3::new(3.0, 4.0, 5.0));
    assert!((in_mm.place.drawing_point(p * 1000.0, 0.001) / 1000.0 - got.place.point(p)).length() < 1e-6);
}

#[test]
fn a_half_picked_pair_does_not_count() {
    let mut picks = pairs(&CORNERS, 1.0);
    picks[1].moving = None;
    let got = start(&picks, 1.0, true, 1.0).expect("two are enough");
    assert!(got.misses[1].is_none() && got.misses[0].is_some());
    picks[2].fixed = None;
    assert_eq!(start(&picks, 1.0, true, 1.0).unwrap_err(), NoStart::TooFew);
    let same = vec![picks[0], picks[0]];
    assert_eq!(start(&same, 1.0, true, 1.0).unwrap_err(), NoStart::TooClose);
    assert_eq!(start(&pairs(&CORNERS, 1.0), 0.0, true, 1.0).unwrap_err(), NoStart::Wrong);
}

#[test]
fn a_place_scales_the_plan_and_never_the_heights() {
    let place = start(&pairs(&CORNERS, 0.9996), 0.9996, true, 1.0).unwrap().place;
    let (a, b) = (away(DVec3::new(0.0, 0.0, 0.0)), away(DVec3::new(30.0, 40.0, 7.0)));
    let d = place.point(b) - place.point(a);
    assert!((d.truncate().length() - 50.0 * 0.9996).abs() < 1e-8, "{d}");
    assert!((d.z - 7.0).abs() < 1e-8, "{d}");
    let moved = place.transform(1.0).apply(document::types::Vector3::new(b.x, b.y, b.z));
    assert!((DVec3::new(moved.x, moved.y, moved.z) - place.point(b)).length() < 1e-6);
}

#[test]
fn a_cloud_is_never_scaled_twice() {
    use {ScaleFrom::*, ScaleWhy::*};
    assert_eq!(propose_scale(true, true, true), (AsItIs, ScaledBefore));
    assert_eq!(propose_scale(false, true, true), (AsItIs, FixedAtTrueSize));
    assert_eq!(propose_scale(false, false, true), (Position, System));
    assert_eq!(propose_scale(false, false, false), (Typed, NoSystem));
}

#[test]
fn a_slice_keeps_what_is_within_its_thickness() {
    let kept = |slice: &Slice, p: DVec3| slice.planes().iter().all(|[x, y, z, d]| x * p.x + y * p.y + z * p.z + d >= 0.0);
    let mut slice = Slice { kind: SliceKind::Plan, at: 41.2, thick: 0.1, bearing: 0.0, through: AT };
    assert!(kept(&slice, AT + DVec3::Z * 1.24) && !kept(&slice, AT + DVec3::Z * 1.26));
    // along a line to the north, 2 m to the right of it
    slice = Slice { kind: SliceKind::Along, at: 2.0, ..slice };
    assert!(kept(&slice, AT + DVec3::new(2.04, 70.0, 9.0)) && !kept(&slice, AT + DVec3::new(2.06, 70.0, 9.0)));
    assert!((slice.eye() - DVec3::X).length() < 1e-12);
    // square to it
    slice = Slice { kind: SliceKind::Across, at: 0.0, ..slice };
    assert!(kept(&slice, AT + DVec3::new(50.0, 0.04, 9.0)) && !kept(&slice, AT + DVec3::new(50.0, 0.06, 9.0)));
    // to the east, the right is the south
    slice = Slice { kind: SliceKind::Along, bearing: FRAC_PI_2, ..slice };
    assert!((slice.eye() + DVec3::Y).length() < 1e-12);
}

#[test]
fn every_setting_takes_only_what_its_unit_can_be() {
    let mut settings = Settings::default();
    for (setting, unit, start) in SETTINGS {
        assert_eq!(settings.get(*setting), *start);
        assert!(!settings.set(*setting, 0.0) && !settings.set(*setting, f64::NAN), "{setting:?}");
        assert_eq!(settings.set(*setting, 1.5), *unit != Unit::Count, "{setting:?}");
    }
    assert!(!settings.set(Setting::LeastOverlap, 101.0));
    let options = settings.fit(&Choices { scale: 0.9996, level_held: true, nothing_moved: true });
    assert_eq!(options.other_positions.unwrap().leave_out, 0);
    assert_eq!(settings.get(Setting::Reach), 1.5);
    assert_eq!(Settings::default().get(Setting::Reach), 12.0);
}

/// A search of a million steps a side would ask for more memory than there is.
#[test]
fn a_search_of_too_many_steps_is_not_started() {
    assert!(Settings::default().in_order());
    for (setting, value) in [(Setting::ReachStep, 1e-6), (Setting::Reach, 1e6), (Setting::SearchStep, 1e-20), (Setting::SearchEnd, 5.0)] {
        let mut settings = Settings::default();
        assert!(settings.set(setting, value));
        assert!(!settings.in_order(), "{setting:?}");
    }
}

#[test]
fn a_street_is_found_and_scaled_in_plan() {
    let mut site = Site { scale: 0.9996, ..Site::new("street", street()) };
    site.scan.step = 1.0;
    let job = site.job();
    assert!(site.off(&job.start) > 0.02, "the start gives it away");
    let kept = Kept::default();
    let progress = Progress::default();
    let Some(Answer::Fits { fit, .. }) = run(&job, &progress, &kept) else { panic!("not found") };
    assert!(site.off(&fit.place) < 0.005, "{} m off", site.off(&fit.place));
    assert!(fit.loose.is_empty(), "{:?}", fit.loose);
    assert_eq!(fit.place.scale, 0.9996);
    // the clouds made ready are used again
    let ready = || kept.0.lock().unwrap().iter().map(|(_, r)| Arc::as_ptr(r)).collect::<Vec<_>>();
    let first = ready();
    assert!(matches!(run(&job, &progress, &kept), Some(Answer::Fits { .. })));
    assert_eq!((first.len(), ready()), (2, first));
}

#[test]
fn a_cutting_can_slide_and_says_which_way() {
    let mut site = Site::new("cutting", cutting());
    site.scan.step = 1.0;
    let found = answer(&site.job());
    let Answer::Fits { fit, .. } = found else { panic!("{found:?}") };
    let slide = fit.loose.iter().find(|w| w.slide).expect("nothing holds it north and south");
    assert!(slide.direction.y.abs() > 0.99, "{slide:?}");
}

#[test]
fn a_bridge_that_repeats_gives_all_the_places() {
    let mut site = Site::new("bridge", bridge());
    site.scan = Scan { step: 0.5, range: 20.0, ..site.scan };
    let mut job = site.job();
    job.settings.set(Setting::ReachTries, 3.0);
    let found = answer(&job);
    let Answer::Places { places, scanners_known, .. } = found else { panic!("{found:?}") };
    assert!(scanners_known && places.len() >= 2, "{}", places.len());
    let away = (places[0].place.point(DVec3::ZERO) - places[1].place.point(DVec3::ZERO)).length();
    assert!(away > BEAMS - 0.2, "{away}");
    assert!(places.iter().all(|p| p.from_picks.is_some() && p.overlap > 0.0));
}

/// Picks one beam off, on scans so thin that the place they lead to just has
/// overlap enough and the others just have not: those still speak against it.
#[test]
fn a_thin_scan_one_beam_off_is_not_claimed() {
    let mut site = Site::new("thin-bridge", bridge());
    site.scan.range = 20.0;
    let mut job = site.job();
    job.start.to += DVec3::X * BEAMS;
    let found = answer(&job);
    assert!(!matches!(found, Answer::Fits { .. }), "{found:?}");
}

#[test]
fn without_a_scanner_no_place_is_claimed() {
    let site = Site { known: false, ..Site::new("no-scanner", street()) };
    match answer(&site.job()) {
        Answer::Places { scanners_known, places, .. } => assert!(!scanners_known && places.len() >= 2),
        // nothing else fits within the reach
        Answer::Fits { .. } => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_start_far_off_is_refused_with_its_reason() {
    let site = Site::new("far", street());
    let mut job = site.job();
    job.start.to += DVec3::new(300.0, 0.0, 0.0);
    let Answer::Refused(Refusal::Fit(_)) = answer(&job) else { panic!("it was placed") };
    job.moving.view.source.set_extension("gone");
    let Answer::Refused(Refusal::Unread(name)) = answer(&job) else { panic!("it was read") };
    assert_eq!(name, "moving");
}

#[test]
fn a_run_can_be_stopped() {
    let progress = Progress::default();
    progress.stop.store(true, Ordering::Relaxed);
    assert!(run(&Site::new("stopped", street()).job(), &progress, &Kept::default()).is_none());
}
