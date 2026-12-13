//! The point report at survey coordinates (E 500,000 / N 6,000,000), with
//! answers worked by hand. Tolerances: 10 mm in plan, +10 / -10 mm in
//! level.

use super::*;
use crate::conform::{csv, text};

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

fn p(id: &str, x: f64, y: f64, level: Option<f64>) -> Point {
    Point { id: id.into(), code: None, east: E + x, north: N + y, level }
}

/// A shot: its own ID, and the description the crew typed.
fn s(id: &str, code: &str, x: f64, y: f64, level: Option<f64>) -> Point {
    Point { code: Some(code.into()), ..p(id, x, y, level) }
}

fn settings(pairing: Pairing, method: Method) -> Settings {
    Settings {
        pairing,
        method,
        search: 0.5,
        three_d: false,
        plan: 10.0,
        level: Some(Tolerance { above: 10.0, below: 10.0 }),
        mm_per_unit: 1000.0,
    }
}

/// Five pits along N + 10, 10 m apart; P4 has no level, P5 no shot.
fn pits() -> Vec<Point> {
    vec![
        p("P1", 10.0, 10.0, Some(100.0)),
        p("P2", 20.0, 10.0, Some(100.0)),
        p("P3", 30.0, 10.0, Some(100.0)),
        p("P4", 40.0, 10.0, None),
        p("P5", 50.0, 10.0, Some(100.0)),
    ]
}

/// | shot | description | dE  | dN  | dZ  | against 10 / +-10       |
/// |------|-------------|-----|-----|-----|-------------------------|
/// | 101  | P1          | +10 | -10 | +10 | all on the limit: OK    |
/// | 102  | P2          | +11 | -11 | -11 | dE dN LOW               |
/// | 103  | P3          | -11 | +11 | +11 | dE dN HIGH              |
/// | 104  | P4          | +5  | +10 |     | design has no level     |
/// | 105  | X9          |     |     |     | no design point "X9"    |
/// | 106  | p1 lid      | -10 | +4  | -10 | P1 again: on the limit  |
fn shots() -> Vec<Point> {
    vec![
        s("101", "P1", 10.010, 9.990, Some(100.010)),
        s("102", "P2", 20.011, 9.989, Some(99.989)),
        s("103", "P3", 29.989, 10.011, Some(100.011)),
        s("104", "P4", 40.005, 10.010, Some(100.0)),
        s("105", "X9", 70.0, 10.0, Some(100.0)),
        s("106", "p1 lid", 9.990, 10.004, Some(99.990)),
    ]
}

fn pairs(c: &Checked) -> Vec<(usize, usize)> {
    c.rows.iter().map(|r| (r.design, r.shot)).collect()
}

fn results(c: &Checked) -> Vec<String> {
    c.rows.iter().map(Row::result).collect()
}

#[test]
fn east_north_by_description_on_and_past_each_limit() {
    let c = check(&pits(), &shots(), None, &settings(Pairing::Description, Method::EastNorth));
    // Every shot is reported: P1 has two rows (its ID in any case, as the
    // description's first word).
    assert_eq!(pairs(&c), [(0, 0), (0, 5), (1, 1), (2, 2), (3, 3)]);
    assert_eq!(results(&c), ["OK", "OK", "dE dN LOW", "dE dN HIGH", "NO LEVEL"]);
    assert_eq!((c.no_shot.clone(), c.no_design.clone()), (vec![4], vec![4]));
    let r = &c.rows[2];
    assert!((r.de - 11.0).abs() < 1e-6 && (r.dn + 11.0).abs() < 1e-6, "{r:?}");
    assert!((r.distance - 242f64.sqrt()).abs() < 1e-6);
    assert!((r.dz.unwrap() + 11.0).abs() < 1e-6);
    assert!(c.rows.iter().all(|r| r.by == By::Description));
    assert_eq!(c.rows[4].dz, None);
}

#[test]
fn plan_only_drops_the_level() {
    let mut s = settings(Pairing::Description, Method::EastNorth);
    s.level = None;
    let c = check(&pits(), &shots(), None, &s);
    assert_eq!(results(&c), ["OK", "OK", "dE dN", "dE dN", "OK"]);
    assert!(c.rows.iter().all(|r| r.dz.is_none()));
}

/// Radial: R1 off by (+6, +8) = 10.0 (on), R2 by (-6, -8.1) = 10.08,
/// printed 10.1 (out), R3 by (-8, -6) = 10.0 (on).
#[test]
fn radial_distance_against_the_circle() {
    let design = [p("R1", 0.0, 0.0, Some(50.0)), p("R2", 10.0, 0.0, Some(50.0)), p("R3", 20.0, 0.0, Some(50.0))];
    let shots = [
        s("1", "R1", 0.006, 0.008, Some(50.0)),
        s("2", "R2", 9.994, -0.0081, Some(50.0)),
        s("3", "R3", 19.992, -0.006, Some(50.0)),
    ];
    let c = check(&design, &shots, None, &settings(Pairing::Description, Method::Radial));
    assert_eq!(results(&c), ["OK", "2D", "OK"]);
    assert!((c.rows[1].distance - 101.61f64.sqrt()).abs() < 1e-6);
    // The same shots judged as dE / dN: each part is inside 10.
    let c = check(&design, &shots, None, &settings(Pairing::Description, Method::EastNorth));
    assert_eq!(results(&c), ["OK", "OK", "OK"]);
}

/// Nearest within 0.5 m: 1001 is 0.2 from P1; 1002 is 0.6 from P2 (too
/// far); 1003 is 4.9 from P2 and 5.1 from P3; 1004 is 0.5 from P3 (on the
/// limit). With no limit, 1002 and 1003 both go to P2.
#[test]
fn nearest_within_the_search_distance() {
    let design = &pits()[..3];
    let shots = [
        p("1001", 10.2, 10.0, Some(100.0)),
        p("1002", 20.0, 10.6, Some(100.0)),
        p("1003", 24.9, 10.0, Some(100.0)),
        p("1004", 30.5, 10.0, Some(100.0)),
    ];
    let mut s = settings(Pairing::Nearest, Method::Radial);
    let c = check(design, &shots, None, &s);
    assert_eq!(pairs(&c), [(0, 0), (2, 3)]);
    assert!(c.rows.iter().all(|r| r.by == By::Nearest));
    assert_eq!((c.no_shot.clone(), c.no_design.clone()), (vec![1], vec![1, 2]));
    assert_eq!(results(&c), ["2D", "2D"]);
    s.search = 0.0;
    let c = check(design, &shots, None, &s);
    assert_eq!(pairs(&c), [(0, 0), (1, 1), (1, 2), (2, 3)]);
    assert!(c.no_shot.is_empty() && c.no_design.is_empty());
}

/// Description then nearest: 201 "P1" is shot where P3 is, but pairs by
/// its description; 202 has none and is 3 mm from P2; 204 "p3" pairs by
/// description; 203 "Q8" names no design point and is 40 m from anything.
#[test]
fn description_first_then_nearest() {
    let design = &pits()[..3];
    let shots = [
        s("201", "P1", 30.0, 10.0, Some(100.0)),
        p("202", 20.003, 10.0, Some(100.0)),
        s("203", "Q8", 70.0, 10.0, Some(100.0)),
        s("204", "p3", 30.001, 10.0, Some(100.0)),
    ];
    let c = check(design, &shots, None, &settings(Pairing::DescriptionThenNearest, Method::EastNorth));
    assert_eq!(pairs(&c), [(0, 0), (1, 1), (2, 3)]);
    assert_eq!(c.rows.iter().map(|r| r.by).collect::<Vec<_>>(), [By::Description, By::Nearest, By::Description]);
    assert_eq!(results(&c), ["dE", "OK", "OK"]);
    assert!((c.rows[0].de - 20_000.0).abs() < 1e-6);
    assert_eq!(c.no_design, [2]);
    // By description only, 202 has no design point and P2 no shot.
    let c = check(design, &shots, None, &settings(Pairing::Description, Method::EastNorth));
    assert_eq!((pairs(&c), c.no_shot.clone(), c.no_design.clone()), (vec![(0, 0), (2, 3)], vec![1], vec![1, 2]));
}

/// An alignment east along N + 0 from chainage 0 to 100: chainage =
/// easting - E, offset = + right = south of it.
fn alignment(e: f64, n: f64) -> Option<(f64, f64)> {
    let ch = e - E;
    (0.0..=100.0).contains(&ch).then_some((ch, -(n - N)))
}

/// | shot | dCh | dOff | result          |
/// |------|-----|------|-----------------|
/// | C1   | +10 | +10  | OK (on)         |
/// | C2   | -10 | -11  | dOff            |
/// | C3   | +11 | +11  | dCh dOff        |
/// | C4   |     |      | past the end    |
#[test]
fn chainage_and_offset_from_an_alignment() {
    let design = [
        p("C1", 10.0, 10.0, Some(100.0)),
        p("C2", 20.0, 10.0, Some(100.0)),
        p("C3", 30.0, 10.0, Some(100.0)),
        p("C4", 120.0, 10.0, Some(100.0)),
    ];
    let shots = [
        s("C1", "C1", 10.010, 9.990, Some(100.0)),
        s("C2", "C2", 19.990, 10.011, Some(100.0)),
        s("C3", "C3", 30.011, 9.989, Some(100.0)),
        s("C4", "C4", 120.0, 10.0, Some(100.0)),
    ];
    let s = settings(Pairing::Description, Method::ChainageOffset);
    let c = check(&design, &shots, Some(&alignment), &s);
    assert_eq!(results(&c), ["OK", "dOff", "dCh dOff", "NO CHAINAGE"]);
    let r = &c.rows[1];
    assert!((r.dch.unwrap() + 10.0).abs() < 1e-6 && (r.doff.unwrap() + 11.0).abs() < 1e-6, "{r:?}");
    assert_eq!(r.chainage, Some((20.0, -10.0)));
    // No alignment: nothing can be judged in plan.
    let c = check(&design, &shots, None, &s);
    assert!(results(&c).iter().all(|r| r == "NO CHAINAGE"));
}

#[test]
fn the_report_lists_pairs_then_what_is_unpaired() {
    let (design, shots) = (pits(), shots());
    let s = settings(Pairing::Description, Method::EastNorth);
    let c = check(&design, &shots, None, &s);
    let header = Header {
        date: "2026-12-13".into(),
        drawing: "pits.dwg".into(),
        design: "Design pits".into(),
        shots: "All other points".into(),
        alignment: None,
        unit: "m".into(),
        reported_by: Some("A. Surveyor".into()),
    };
    let r = report(&design, &shots, &c, &header, &s, 3);
    assert_eq!(r.breaks, [(5, "design points with no shot".to_string()), (6, "shots with no design point".to_string())]);
    let t = text(&r);
    for expected in [
        "Point conformance report",
        "Design points   : Design pits (5 points)",
        "As-built points : All other points (6 shots)",
        "Pairing         : the shot's description is the design point's ID",
        "Plan tolerance  : dE and dN, each +/-10.0 mm",
        "Level tolerance : +10.0 mm above, -10.0 mm below",
        "Reported by     : A. Surveyor",
        "Design  As-built     Easting     Northing  dE (mm)  dN (mm)  2D (mm)  Design Z  As-built Z  dZ (mm)  Result",
        "P1      101       500010.000  6000010.000    +10.0    -10.0     14.1   100.000     100.010    +10.0  OK",
        "P2      102       500020.000  6000010.000    +11.0    -11.0     15.6   100.000      99.989    -11.0  dE dN LOW",
        "P4      104       500040.000  6000010.000     +5.0    +10.0     11.2               100.000           NO LEVEL",
        ".. design points with no shot ..",
        "P5                500050.000  6000010.000                              100.000                       NO SHOT",
        "        105       500070.000  6000010.000                                          100.000           NO DESIGN",
        "1 design point(s) shot more than once: each shot has its own row.",
        "1 design point(s) with no shot; 1 shot(s) with no design point.",
        "1 pair(s) with no level on the design point or the shot: plan only.",
    ] {
        assert!(t.contains(expected), "missing {expected:?} in\n{t}");
    }
    // dE: +10, -10, +11, -11, +5: mean +1.0, one each way past 10.
    let de = r.statistics[0].1.as_ref().unwrap();
    assert_eq!((de.count, de.above, de.within, de.below), (5, 1, 3, 1));
    assert!((de.mean - 1.0).abs() < 1e-6);
    assert!(t.contains("  Too far east            1\n"), "{t}");
    // dN: -10, +4, -11, +11, +10: mean +0.8.
    let dn = r.statistics[1].1.as_ref().unwrap();
    assert_eq!((dn.count, dn.above, dn.within, dn.below), (5, 1, 3, 1));
    assert!((dn.mean - 0.8).abs() < 1e-6);
    // dZ: +10, -10, -11, +11 (P4 has none).
    let dz = r.statistics[2].1.as_ref().unwrap();
    assert_eq!((dz.count, dz.above, dz.within, dz.below), (4, 1, 2, 1));

    let c = csv(&r);
    assert!(c.starts_with("Design,As-built,Easting,Northing,dE (mm),dN (mm),2D (mm),Design Z,As-built Z,dZ (mm),Result\r\n"), "{c}");
    assert!(c.contains("\r\n# design points with no shot\r\nP5,,500050.000,6000010.000,,,,100.000,,,NO SHOT\r\n"), "{c}");
    assert_eq!(c.lines().count(), 1 + 7 + 2);
}

#[test]
fn radial_plan_only_report() {
    let (design, shots) = (pits(), shots());
    let mut s = settings(Pairing::DescriptionThenNearest, Method::Radial);
    s.level = None;
    let c = check(&design, &shots, None, &s);
    let r = report(&design, &shots, &c, &Header { unit: "m".into(), ..Header::default() }, &s, 3);
    let t = text(&r);
    for expected in [
        "Pairing         : the shot's description is the design point's ID, else the nearest design point in plan within 0.500 m",
        "Plan tolerance  : radial (2D) distance, 10.0 mm",
        "Level tolerance : not checked (plan only)",
        "5 shot(s) paired by description, 0 by the nearest design point.",
    ] {
        assert!(t.contains(expected), "missing {expected:?} in\n{t}");
    }
    assert!(!t.contains("dZ") && !t.contains("Design Z"), "{t}");
    // 2D: 14.1, 10.8, 15.6, 15.6, 11.2: all past 10; the line below the
    // tolerance is left out.
    let d = r.statistics[0].1.as_ref().unwrap();
    assert_eq!((d.count, d.above, d.within), (5, 5, 0));
    assert!(t.contains("  Too far                 5\n  Within tolerance        0\n\n"), "{t}");
    assert_eq!(r.statistics.len(), 1);
}

#[test]
fn chainage_report_columns() {
    let design = [p("C1", 10.0, 10.0, Some(100.0))];
    let shots = [s("C1", "C1", 10.010, 9.990, Some(100.0))];
    let s = settings(Pairing::Description, Method::ChainageOffset);
    let c = check(&design, &shots, Some(&alignment), &s);
    let header = Header { alignment: Some("MC01".into()), unit: "m".into(), ..Header::default() };
    let r = report(&design, &shots, &c, &header, &s, 3);
    let t = text(&r);
    assert!(t.contains("Alignment       : MC01"), "{t}");
    assert!(t.contains("Plan tolerance  : chainage and offset differences, each +/-10.0 mm"), "{t}");
    assert!(csv(&r).contains("\r\nC1,C1,500010.000,6000010.000,10.000,-10.000,+10.0,+10.0,14.1,100.000,100.000,0.0,OK\r\n"), "{}", csv(&r));
    assert_eq!(r.statistics.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["dCh (mm, + ahead)", "dOff (mm, + right)", "dZ (mm, + high)"]);
}

/// Nearest in 3D: a bolt's top A at (0, 0) level 100 and base B at (0,
/// 0.1) level 101; a shot at (0, 0.05) level 100.98 is 0.05 from both in
/// plan (the first, A, wins) but next to B in 3D. Shot 2 is 0.3 off P in
/// plan and 0.4 high: 0.5 in 3D (on the search limit); shot 3 is 0.3 off
/// and 0.5 high: 0.583 in 3D, too far, but 0.3 in plan.
#[test]
fn nearest_in_plan_or_in_3d() {
    let design = [p("A", 0.0, 0.0, Some(100.0)), p("B", 0.0, 0.1, Some(101.0)), p("P", 20.0, 0.0, Some(50.0))];
    let shots = [p("1", 0.0, 0.05, Some(100.98)), p("2", 20.3, 0.0, Some(50.4)), p("3", 20.0, 0.3, Some(50.5))];
    let mut s = settings(Pairing::Nearest, Method::Radial);
    let c = check(&design, &shots, None, &s);
    assert_eq!(pairs(&c), [(0, 0), (2, 1), (2, 2)]);
    s.three_d = true;
    let c = check(&design, &shots, None, &s);
    assert_eq!(pairs(&c), [(1, 0), (2, 1)]);
    assert_eq!(c.no_design, [2]);
    let header = Header { unit: "m".into(), ..Header::default() };
    assert!(text(&report(&design, &shots, &c, &header, &s, 3)).contains("Pairing         : the nearest design point in 3D within 0.500 m"));
}
