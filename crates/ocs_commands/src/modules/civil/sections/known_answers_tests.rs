//! Checks against answers worked out by hand, and against the surface
//! engine's own volume between two surfaces inside the corridor.

use std::sync::atomic::{AtomicBool, AtomicUsize};

use ocs_tin::Vector3;

use super::job::{Job, Pair, Results};
use super::section::{cut, Surface};
use super::stations::{stations, Source, Station, StationSpec};
use super::table::table;
use super::test_support::*;
use crate::modules::civil::cutfill::alignment::{left_of, right_of, Alignment};

fn spec(interval: Option<f64>) -> StationSpec {
    StationSpec { interval, range: None, key_points: Vec::new(), extra: Vec::new(), gap: 0.0 }
}

fn run(line: &dyn Alignment, interval: f64, left: f64, right: f64, surfaces: Vec<Surface>, curve: bool) -> (Job, Results) {
    let job = Job { stations: stations(line, &spec(Some(interval))).unwrap(), left, right, surfaces, pairs: vec![Pair { base: "Ground".into(), design: "Design".into() }], curve };
    let results = job.run(line, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
    (job, results)
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

fn totals(r: &Results) -> (f64, f64) {
    r.steps[0].iter().fold((0.0, 0.0), |(c, f), s| (c + s.cut_total(), f + s.fill_total()))
}

/// Flat ground at 100 under a straight 300 m road heading east.
fn straight_ground() -> ocs_tin::Tin {
    grid(E0 - 10.0, E0 + 310.0, 10.0, N0 - 30.0, N0 + 30.0, 1.0, |_, _| 100.0)
}

#[test]
fn a_trapezoid_on_flat_ground_is_60_square_metres_and_18000_cubic_metres_over_300_m() {
    // By hand: (20 + 10) / 2 * 4 = 60 m2 of fill, centroid on the centre line.
    let design = grid(E0 - 10.0, E0 + 310.0, 10.0, N0 - 30.0, N0 + 30.0, 1.0, |_, n| 100.0 + trapezoid_bank(N0 - n));
    let (_, r) = run(&Straight(300.0), 20.0, 20.0, 20.0, vec![surface("Ground", &straight_ground()), surface("Design", &design)], true);
    assert_eq!(r.sections.len(), 16);
    for a in &r.areas[0] {
        assert!(close(a.fill, 60.0, 1e-9) && a.cut == 0.0, "{a:?}");
        assert!(close(a.fill_width, 20.0, 1e-9) && close(a.fill_centroid.unwrap(), 0.0, 1e-9));
        assert!(a.gaps.is_empty());
    }
    // A constant section on a straight: area times length, no correction.
    let (cut, fill) = totals(&r);
    assert!(cut == 0.0 && close(fill, 18_000.0, 1e-6), "{fill}");
    assert!(r.steps[0].iter().all(|s| s.fill_correction == 0.0));
}

#[test]
fn surfaces_that_cross_give_cut_on_one_side_and_fill_on_the_other() {
    // The design rises 1 in 10 to the right through the ground on the centre
    // line: a triangle 20 m by 2 m each side, 20 m2, centroid 13.333 m out.
    let design = grid(E0 - 10.0, E0 + 310.0, 10.0, N0 - 30.0, N0 + 30.0, 1.0, |_, n| 100.0 + 0.1 * (N0 - n));
    let (_, r) = run(&Straight(100.0), 50.0, 20.0, 20.0, vec![surface("Ground", &straight_ground()), surface("Design", &design)], false);
    let a = &r.areas[0][1];
    assert!(close(a.cut, 20.0, 1e-9) && close(a.fill, 20.0, 1e-9), "{a:?}");
    assert!(close(a.cut_centroid.unwrap(), -40.0 / 3.0, 1e-9) && close(a.fill_centroid.unwrap(), 40.0 / 3.0, 1e-9));
    assert!(close(a.cut_width, 20.0, 1e-9) && close(a.fill_width, 20.0, 1e-9));
    let (cut, fill) = totals(&r);
    assert!(close(cut, 2_000.0, 1e-6) && close(fill, 2_000.0, 1e-6));
    // Surfaces that are the same: nothing between them and nothing missing.
    let (_, same) = run(&Straight(100.0), 50.0, 20.0, 20.0, vec![surface("Ground", &straight_ground()), surface("Design", &straight_ground())], false);
    assert!(same.areas[0].iter().all(|a| a.cut == 0.0 && a.fill == 0.0 && a.gaps.is_empty()));
}

/// The 48 m2 triangle with its centroid 16 m right of a 300 m arc, two
/// sections 0.2 rad apart.
fn pappus(left: bool) -> f64 {
    let line = Circle { radius: 300.0, length: 60.0, left };
    let radii: Vec<f64> = (0..=60).map(|k| 270.0 + k as f64).collect();
    // The right of a curve to the left is its outside.
    let offset = move |r: f64| if left { r - 300.0 } else { 300.0 - r };
    let (a0, a1) = if left { (-0.01, 0.21) } else { (std::f64::consts::PI - 0.21, std::f64::consts::PI + 0.01) };
    let ground = rings(line.centre(), &radii, a0, a1, 0.002, |_| 100.0);
    let design = rings(line.centre(), &radii, a0, a1, 0.002, |r| 100.0 + triangle_bank(offset(r)));
    let (_, r) = run(&line, 60.0, 30.0, 30.0, vec![surface("Ground", &ground), surface("Design", &design)], true);
    assert_eq!(r.sections.len(), 2);
    for a in &r.areas[0] {
        assert!(close(a.fill, 48.0, 1e-6) && close(a.fill_centroid.unwrap(), 16.0, 1e-6), "{a:?}");
    }
    let s = r.steps[0][0];
    // End areas: 48 m2 over 60 m.
    assert!(close(s.fill, 2_880.0, 1e-4), "{}", s.fill);
    s.fill_total()
}

#[test]
fn on_a_curve_the_correction_is_pappus() {
    // By hand: area times the path of the centroid, 48 * (300 + 16) * 0.2 to
    // the left, 48 * (300 - 16) * 0.2 to the right.
    let left = pappus(true);
    eprintln!("pappus left {left:.6}");
    assert!(close(left, 3_033.6, 1e-3), "{left}");
    let right = pappus(false);
    eprintln!("pappus right {right:.6}");
    assert!(close(right, 2_726.4, 1e-3), "{right}");
}

#[test]
fn a_spiral_agrees_with_the_volume_between_the_surfaces() {
    // 50 m straight, an 80 m spiral into a 200 m radius, 60 m of arc.
    let kappa = |s: f64| if s < 50.0 { 0.0 } else if s < 130.0 { (s - 50.0) / 80.0 / 200.0 } else { 1.0 / 200.0 };
    let line = Path::new(190.0, kappa);
    let ground = grid(E0 - 30.0, E0 + 220.0, 5.0, N0 - 40.0, N0 + 100.0, 5.0, |_, _| 100.0);
    let design = grid(E0 - 30.0, E0 + 220.0, 5.0, N0 - 40.0, N0 + 100.0, 5.0, |e, n| 102.0 + 0.01 * (e - E0) + 0.02 * (n - N0));
    let (left, right) = (2.0, 18.0);
    let (_, r) = run(&line, 1.0, left, right, vec![surface("Ground", &ground), surface("Design", &design)], true);
    let (_, fill) = totals(&r);
    let plain: f64 = r.steps[0].iter().map(|s| s.fill).sum();
    // The corridor's outline: the left edge out, the right edge back.
    let edge = |c: f64, side: f64| {
        let p = line.at(c).unwrap();
        let d = if side < 0.0 { left_of(p.direction) } else { right_of(p.direction) };
        let w = if side < 0.0 { left } else { right };
        Vector3::new(p.east + d[0] * w, p.north + d[1] * w, 0.0)
    };
    let steps: Vec<f64> = (0..=380).map(|k| k as f64 * 0.5).collect();
    let mut outline: Vec<Vector3> = steps.iter().map(|c| edge(*c, -1.0)).collect();
    outline.extend(steps.iter().rev().map(|c| edge(*c, 1.0)));
    let engine = ocs_tin::volume::bounded_volume(&ground.drawn_triangles(), &design.drawn_triangles(), 1.0, &outline).unwrap();
    eprintln!("spiral: end areas {plain:.4}, with the curve correction {fill:.4}, surface engine {:.4}", engine.fill);
    // Without the correction the curve's outside is short; with it the two
    // ways agree to a hundredth of a per cent.
    assert!((plain - engine.fill).abs() / engine.fill > 0.01, "plain {plain} engine {}", engine.fill);
    assert!((fill - engine.fill).abs() / engine.fill < 1e-4, "sections {fill} engine {}", engine.fill);
}

#[test]
fn a_missing_part_of_a_surface_is_left_out_and_named() {
    // The design stops 10 m left of the centre line and at chainage 200.
    let full = grid(E0 - 10.0, E0 + 310.0, 10.0, N0 - 30.0, N0 + 30.0, 1.0, |_, n| 100.0 + trapezoid_bank(N0 - n));
    let design = holed(full, |e, n| n > N0 + 10.0 || e > E0 + 200.0);
    let (job, r) = run(&Straight(300.0), 20.0, 20.0, 20.0, vec![surface("Ground", &straight_ground()), surface("Design", &design)], false);
    let at100 = &r.areas[0][5];
    assert!(close(at100.fill, 60.0, 1e-9));
    assert_eq!(at100.gaps.len(), 1);
    let g = &at100.gaps[0];
    assert!(close(g.from, -20.0, 1e-9) && close(g.to, -10.0, 1e-9) && g.missing == ["Design"], "{g:?}");
    // A section past the design's end: nothing to compare, the whole width named.
    let at240 = &r.areas[0][12];
    assert!(at240.fill == 0.0 && at240.cut == 0.0);
    assert!(close(at240.gaps[0].from, -20.0, 1e-9) && close(at240.gaps[0].to, 20.0, 1e-9));
    // 200 to 220 runs from 60 m2 down to none: 600 m3.
    assert!(close(r.steps[0][10].fill, 600.0, 1e-6), "{}", r.steps[0][10].fill);
    let report = table(&job, &r, 0, &|c| c, 3, Vec::new());
    assert!(report.rows[12].last().unwrap().contains("no Design from -20.000 to 20.000"), "{:?}", report.rows[12]);
}

#[test]
fn stations_are_round_reach_the_ends_and_keep_their_gap() {
    let line = Straight(95.0);
    let at = |s: &[Station]| s.iter().map(|s| s.chainage).collect::<Vec<_>>();
    assert_eq!(at(&stations(&line, &spec(Some(20.0))).unwrap()), [0.0, 20.0, 40.0, 60.0, 80.0, 95.0]);
    // An interval longer than the road: its two ends.
    assert_eq!(at(&stations(&line, &spec(Some(500.0))).unwrap()), [0.0, 95.0]);
    // A range of one chainage is one section, and no volumes.
    let one = StationSpec { range: Some((30.0, 30.0)), ..spec(Some(20.0)) };
    assert_eq!(at(&stations(&line, &one).unwrap()), [30.0]);
    // A key point 0.3 m from a regular station stays, the station goes.
    let keyed = StationSpec { key_points: vec![40.3], extra: vec![71.0], gap: 0.5, ..spec(Some(20.0)) };
    let s = stations(&line, &keyed).unwrap();
    assert_eq!(at(&s), [0.0, 20.0, 40.3, 60.0, 71.0, 80.0, 95.0]);
    assert_eq!(s[2].source, Source::KeyPoint);
    assert_eq!(s[4].source, Source::Extra);
    // Refused, and said.
    assert!(stations(&line, &spec(Some(0.0))).is_err());
    assert!(stations(&line, &StationSpec { extra: vec![120.0], ..spec(Some(20.0)) }).is_err());
    assert!(stations(&line, &StationSpec { range: Some((50.0, 10.0)), ..spec(Some(20.0)) }).is_err());
}

#[test]
fn silly_input_is_refused_or_said() {
    let line = Straight(100.0);
    let ground = surface("Ground", &straight_ground());
    assert!(cut(&line, 10.0, 0.0, 0.0, std::slice::from_ref(&ground)).is_err(), "no width");
    assert!(cut(&line, 10.0, f64::NAN, 5.0, std::slice::from_ref(&ground)).is_err());
    // One side may be nought.
    assert!(cut(&line, 10.0, 0.0, 5.0, std::slice::from_ref(&ground)).is_ok());
    let job = |pairs: Vec<Pair>, stations: Vec<Station>| Job { stations, left: 5.0, right: 5.0, surfaces: vec![surface("Ground", &straight_ground())], pairs, curve: false };
    let none = AtomicUsize::new(0);
    let pair = Pair { base: "Ground".into(), design: "Missing".into() };
    let one = vec![Station { chainage: 10.0, source: Source::End }];
    assert!(job(vec![pair], one.clone()).run(&line, &none, &AtomicBool::new(false)).is_err(), "no such surface");
    assert!(job(Vec::new(), Vec::new()).run(&line, &none, &AtomicBool::new(false)).is_err(), "no stations");
    assert!(job(Vec::new(), one.clone()).run(&line, &none, &AtomicBool::new(true)).is_err(), "cancelled");
    let single = job(vec![Pair { base: "Ground".into(), design: "Ground".into() }], one).run(&line, &none, &AtomicBool::new(false)).unwrap();
    assert!(single.steps[0].is_empty());
}

#[test]
fn the_table_reads_chainages_as_shown_and_runs_the_totals() {
    let design = grid(E0 - 10.0, E0 + 310.0, 10.0, N0 - 30.0, N0 + 30.0, 1.0, |_, n| 100.0 + trapezoid_bank(N0 - n));
    let (job, r) = run(&Straight(40.0), 20.0, 20.0, 20.0, vec![surface("Ground", &straight_ground()), surface("Design", &design)], false);
    // A station equation puts chainage 1000 at the start.
    let report = table(&job, &r, 0, &|c| c + 1000.0, 2, Vec::new());
    let heads: Vec<&str> = report.columns.iter().map(|c| c.heading.as_str()).collect();
    assert_eq!(heads, ["Chainage", "Cut area", "Fill area", "Cut volume", "Fill volume", "Total cut", "Total fill", "Mass", "Note"]);
    assert_eq!(report.rows[0][..5], ["1000.00", "0.00", "60.00", "", ""]);
    assert_eq!(report.rows[2][..], ["1040.00", "0.00", "60.00", "0.00", "1200.00", "0.00", "2400.00", "-2400.00", ""]);
    assert!(report.notes[1].contains("total fill 2400.00 m3"), "{:?}", report.notes);
}

#[test]
fn a_sliver_at_a_surface_edge_is_not_named_but_a_real_gap_is() {
    use super::areas::between;
    use super::section::{Line, Point};
    let line = |name: &str, from: f64, to: f64, level: f64| Line { name: name.into(), pieces: vec![vec![Point { offset: from, level }, Point { offset: to, level }]] };
    // The design stops a hundredth of a millimetre short of the left edge.
    let a = between(&line("Ground", -10.0, 10.0, 100.0), &line("Design", -9.99999, 10.0, 101.0), 10.0, 10.0);
    assert!(a.gaps.is_empty() && close(a.fill, 19.99999, 1e-9), "{a:?}");
    let b = between(&line("Ground", -10.0, 10.0, 100.0), &line("Design", -9.99, 10.0, 101.0), 10.0, 10.0);
    assert_eq!(b.gaps.len(), 1, "a centimetre is named");
}
