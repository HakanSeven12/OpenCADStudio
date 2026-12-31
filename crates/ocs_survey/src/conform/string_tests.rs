//! The string report at survey coordinates (E 500,000 / N 6,000,000),
//! with answers worked by hand.

use super::*;
use crate::conform::{csv, text};
use std::f64::consts::PI;

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

fn v(x: f64, y: f64, level: f64, bulge: f64) -> Vertex {
    Vertex { east: E + x, north: N + y, level, bulge }
}

/// The kerb: north from (10, 0) to (10, 50), level 100.000 to 100.500
/// (1 %); a quarter circle turning right (clockwise, radius 20 about
/// (30, 50)) to (30, 70), level 101.000; east to (60, 70), level
/// 101.300. Lengths 50, 10 pi = 31.41593 and 30: 111.41593 in all.
fn kerb() -> DesignString {
    let bulge = -(PI / 8.0).tan();
    DesignString::new(
        &[v(10.0, 0.0, 100.0, 0.0), v(10.0, 50.0, 100.5, bulge), v(30.0, 70.0, 101.0, 0.0), v(60.0, 70.0, 101.3, 0.0)],
        false,
    )
    .unwrap()
}

/// The point at `deg` degrees about the arc's centre (30, 50), `r` from it.
fn on_arc(deg: f64, r: f64) -> (f64, f64) {
    let a = deg.to_radians();
    (30.0 + r * a.cos(), 50.0 + r * a.sin())
}

fn shot(id: &str, (x, y): (f64, f64), level: Option<f64>) -> Shot {
    Shot { id: id.into(), east: E + x, north: N + y, level }
}

fn settings() -> Settings {
    Settings {
        depth: 0.0,
        level: Tolerance { above: 10.0, below: 10.0 },
        sideways: Sideways::default(),
        road: RoadSide::Left,
        start: None,
        end: None,
        gap: 15.0,
        search: None,
        mm_per_unit: 1000.0,
    }
}

/// The shots, with their answers (the road is left of the kerb, so right
/// is OUT):
///
/// | id | where                     | chainage  | offset | level diff | result   |
/// |----|---------------------------|-----------|--------|------------|----------|
/// | S  | (10.005, 0), the start    | 0         | +5     | 0          | OK       |
/// | 1  | (10.015, 10)  100.105     | 10        | +15    | +5         | OK       |
/// | 2  | (10.020, 20)  100.190     | 20        | +20    | -10        | OK (limits) |
/// | 3  | (10.025, 25)  100.261     | 25        | +25    | +11        | OUT HIGH |
/// | 4  | (9.975, 30)   100.288     | 30        | -25    | -12        | IN LOW   |
/// | 5  | (9.990, 40)   100.400     | 40        | -10    | 0          | OK       |
/// | 6  | 135 deg, r 20.018 100.750 | 50 + 5 pi = 65.70796 | -18 (outside a right turn is left) | 0 | OK |
/// | 7  | 112.5 deg, r 19.970 100.875 | 50 + 7.5 pi = 73.56194 | +30 | 0  | OUT      |
/// | 8  | (45, 69.985)  101.150     | 81.41593 + 15 = 96.41593 | +15 | 0 | OK      |
/// | B  | (10, -0.5)                | -0.5      |        |            | PAST START |
/// | A  | (60.3, 70)                | 111.71593 |        |            | PAST END |
///
/// The arc's level at 135 degrees is 100.5 + 0.5 * 1/2; at 112.5 degrees
/// 100.5 + 0.5 * 3/4. Gaps over 15 m: 40 to 65.708 (25.708), 73.562 to
/// 96.416 (22.854) and 96.416 to 111.716 (15.300).
fn shots() -> Vec<Shot> {
    vec![
        shot("A", (60.3, 70.0), Some(101.3)),
        shot("8", (45.0, 69.985), Some(101.15)),
        shot("7", on_arc(112.5, 19.970), Some(100.875)),
        shot("6", on_arc(135.0, 20.018), Some(100.75)),
        shot("5", (9.990, 40.0), Some(100.4)),
        shot("4", (9.975, 30.0), Some(100.288)),
        shot("3", (10.025, 25.0), Some(100.261)),
        shot("2", (10.020, 20.0), Some(100.190)),
        shot("1", (10.015, 10.0), Some(100.105)),
        shot("S", (10.005, 0.0), Some(100.0)),
        shot("B", (10.0, -0.5), Some(100.0)),
    ]
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn the_string_is_measured_through_its_arc() {
    let k = kerb();
    assert!(close(k.length(), 80.0 + 10.0 * PI));
    let (p, t) = k.at(50.0 + 5.0 * PI);
    let (x, y) = on_arc(135.0, 20.0);
    assert!(close(p[0], E + x) && close(p[1], N + y), "{p:?}");
    // Turning right at 135 degrees: heading north-east.
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(close(t[0], h) && close(t[1], h), "{t:?}");
}

#[test]
fn each_shot_against_the_kerb() {
    let checked = check(&shots(), &kerb(), None, &settings());
    assert_eq!(checked.road, Side::Left);
    let ids: Vec<&str> = checked.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["B", "S", "1", "2", "3", "4", "5", "6", "7", "8", "A"], "in order along the string");
    type Row = (&'static str, f64, Option<f64>, Option<f64>, &'static str);
    let want: [Row; 11] = [
        ("B", -0.5, None, None, "PAST START"),
        ("S", 0.0, Some(5.0), Some(0.0), "OK"),
        ("1", 10.0, Some(15.0), Some(5.0), "OK"),
        ("2", 20.0, Some(20.0), Some(-10.0), "OK"),
        ("3", 25.0, Some(25.0), Some(11.0), "OUT HIGH"),
        ("4", 30.0, Some(-25.0), Some(-12.0), "IN LOW"),
        ("5", 40.0, Some(-10.0), Some(0.0), "OK"),
        ("6", 50.0 + 5.0 * PI, Some(-18.0), Some(0.0), "OK"),
        ("7", 50.0 + 7.5 * PI, Some(30.0), Some(0.0), "OUT"),
        ("8", 80.0 + 10.0 * PI + 15.0 - 30.0, Some(15.0), Some(0.0), "OK"),
        ("A", 80.0 + 10.0 * PI + 0.3, None, None, "PAST END"),
    ];
    for (row, (id, along, offset, diff, result)) in checked.rows.iter().zip(want) {
        assert_eq!(row.id, id);
        assert!(close(row.along, along), "{id}: chainage {} not {along}", row.along);
        assert_eq!(row.chainage, Some(row.along), "{id}: without an alignment, the string's chainage");
        match (row.offset_mm, offset) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-3, "{id}: offset {a} not {b}"),
            (a, b) => assert_eq!(a, b, "{id}"),
        }
        match (row.diff_mm, diff) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-3, "{id}: diff {a} not {b}"),
            (a, b) => assert_eq!(a, b, "{id}"),
        }
        assert_eq!(row.result(), result, "{id}");
    }
    // Past an end: no offset to the end vertex, no level.
    assert_eq!(checked.rows[0].design, None);
    assert_eq!(checked.rows[10].sideways, None);
}

#[test]
fn the_road_on_the_right_turns_in_and_out_round() {
    let s = Settings { road: RoadSide::Right, ..settings() };
    let checked = check(&shots(), &kerb(), None, &s);
    let result = |id: &str| checked.rows.iter().find(|r| r.id == id).unwrap().result();
    assert_eq!(result("3"), "IN HIGH");
    assert_eq!(result("4"), "OUT LOW");
    assert_eq!(result("7"), "IN");
}

#[test]
fn in_and_out_tolerances_are_separate() {
    // 30 mm out allowed, 5 mm in: shot 3 (+25, out) is fine; shot 5 (-10, in) is not.
    let s = Settings { sideways: Sideways { inward: 5.0, outward: 30.0 }, ..settings() };
    let checked = check(&shots(), &kerb(), None, &s);
    let result = |id: &str| checked.rows.iter().find(|r| r.id == id).unwrap().result();
    assert_eq!(result("3"), "HIGH");
    assert_eq!(result("5"), "IN");
    assert_eq!(result("7"), "OK");
}

#[test]
fn start_and_end_chainages_limit_the_check() {
    let s = Settings { start: Some(20.0), end: Some(74.0), ..settings() };
    let checked = check(&shots(), &kerb(), None, &s);
    let ids: Vec<&str> = checked.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["2", "3", "4", "5", "6", "7"], "20 and 73.562 are inside, 10 and 96.416 not");
    assert_eq!(checked.outside_limits, 5);
}

#[test]
fn a_depth_moves_the_design_level() {
    // A top 150 mm above the string: depth -0.150. Shot 1 at 100.105 is
    // then 145 mm low against 100.250.
    let s = Settings { depth: -0.150, ..settings() };
    let checked = check(&shots(), &kerb(), None, &s);
    let one = checked.rows.iter().find(|r| r.id == "1").unwrap();
    assert!(close(one.design.unwrap(), 100.25));
    assert!((one.diff_mm.unwrap() - -145.0).abs() < 1e-3);
    assert_eq!(one.result(), "LOW");
}

#[test]
fn off_a_sharp_bend_the_vertex_is_nearest() {
    // East from (0, 0) to (20, 0), then north to (20, 20): a left turn.
    let corner = DesignString::new(&[v(0.0, 0.0, 100.0, 0.0), v(20.0, 0.0, 100.0, 0.0), v(20.0, 20.0, 100.0, 0.0)], false).unwrap();
    // Outside the bend, south-east of it: sqrt 2 from the vertex, right.
    let out = corner.locate(E + 21.0, N - 1.0);
    assert_eq!(out.place, Place::On);
    assert!(close(out.along, 20.0));
    assert!(close(out.offset.unwrap(), 2f64.sqrt()));
    // Inside the bend: square to the first leg, 1 left of it.
    let inside = corner.locate(E + 19.0, N + 1.0);
    assert!(close(inside.along, 19.0));
    assert!(close(inside.offset.unwrap(), -1.0));
    // Past both ends.
    assert_eq!(corner.locate(E - 0.001, N).place, Place::PastStart);
    let end = corner.locate(E + 20.0, N + 20.5);
    assert_eq!(end.place, Place::PastEnd);
    assert!(close(end.along, 40.5));
    // Exactly on the end vertex: on it.
    let on = corner.locate(E + 20.0, N + 20.0);
    assert_eq!((on.place, on.offset), (Place::On, Some(0.0)));
}

#[test]
fn a_closed_string_has_no_ends() {
    let square = DesignString::new(
        &[v(0.0, 0.0, 100.0, 0.0), v(10.0, 0.0, 100.0, 0.0), v(10.0, 10.0, 100.0, 0.0), v(0.0, 10.0, 100.0, 0.0)],
        true,
    )
    .unwrap();
    assert!(close(square.length(), 40.0));
    // South-west of the first corner: off the bend, not past the start.
    let p = square.locate(E - 1.0, N - 1.0);
    assert_eq!(p.place, Place::On);
    assert!(close(p.offset.unwrap(), 2f64.sqrt()), "anticlockwise, outside is right");
}

#[test]
fn a_search_distance_leaves_other_shots_out() {
    let mut all = shots();
    all.push(shot("far", (15.0, 10.0), Some(100.0)));
    let s = Settings { search: Some(1.0), ..settings() };
    let checked = check(&all, &kerb(), None, &s);
    assert_eq!(checked.beyond_search, 1);
    assert!(checked.rows.iter().all(|r| r.id != "far"));
    assert_eq!(checked.rows.len(), 11, "past-end shots within 1 m stay listed");
}

/// An alignment north along E 500,000 from N 6,000,000, chainage 1000 at
/// its start, offset + right: square to it from N 6,000,000 to
/// N 6,000,200.
fn alignment(e: f64, n: f64) -> Option<(f64, f64)> {
    let y = n - N;
    (0.0..=200.0).contains(&y).then_some((1000.0 + y, e - E))
}

#[test]
fn with_an_alignment_the_road_side_and_chainage_come_from_it() {
    let s = Settings { road: RoadSide::FromAlignment, ..settings() };
    let checked = check(&shots(), &kerb(), Some(&alignment), &s);
    assert_eq!(checked.road, Side::Left, "the alignment is left of the kerb");
    assert_eq!(checked.against, Some(false));
    let three = checked.rows.iter().find(|r| r.id == "3").unwrap();
    assert!(close(three.chainage.unwrap(), 1025.0));
    assert_eq!(three.result(), "OUT HIGH");
    // B is before the alignment's start: no chainage, still listed.
    assert_eq!(checked.rows.iter().find(|r| r.id == "B").unwrap().chainage, None);

    // The kerb drawn the other way round (south): the road is now on its
    // right, the same shots give the same answers, and the rows still run
    // up the alignment's chainage.
    let bulge = (PI / 8.0).tan();
    let reversed = DesignString::new(
        &[v(60.0, 70.0, 101.3, 0.0), v(30.0, 70.0, 101.0, bulge), v(10.0, 50.0, 100.5, 0.0), v(10.0, 0.0, 100.0, 0.0)],
        false,
    )
    .unwrap();
    let back = check(&shots(), &reversed, Some(&alignment), &s);
    assert_eq!(back.road, Side::Right);
    assert_eq!(back.against, Some(true));
    let header = Header { alignment: Some("MC01".into()), string: "KB01".into(), ..Header::default() };
    let t = text(&report(&back, reversed.length(), &header, &s, 3));
    assert!(t.contains("String direction   : against the alignment (chainage falling along the string); rows in chainage order"), "{t}");
    assert!(t.contains("Road side          : right of the string, from the alignment (IN is toward the road)"), "{t}");
    assert_eq!(check(&shots(), &kerb(), None, &settings()).against, None);
    let ids: Vec<&str> = back.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["B", "S", "1", "2", "3", "4", "5", "6", "7", "8", "A"]);
    assert_eq!((back.rows[0].result().as_str(), back.rows[10].result().as_str()), ("PAST END", "PAST START"));
    for (a, b) in checked.rows.iter().zip(&back.rows).filter(|(a, _)| a.place == Place::On) {
        assert_eq!(a.result(), b.result(), "{}", a.id);
        if let (Some(x), Some(y)) = (a.offset_mm, b.offset_mm) {
            assert!((x + y).abs() < 1e-3, "{}: the offset's sign turns round", a.id);
        }
    }
    // Limits on the alignment's chainage.
    let limited = Settings { start: Some(1020.0), end: Some(1030.0), ..s };
    let ids: Vec<String> = check(&shots(), &kerb(), Some(&alignment), &limited).rows.into_iter().map(|r| r.id).collect();
    assert_eq!(ids, ["2", "3", "4"]);
}

#[test]
fn shots_with_no_level_get_an_offset_only() {
    let checked = check(&[shot("x", (10.030, 5.0), None)], &kerb(), None, &settings());
    let r = &checked.rows[0];
    assert!((r.offset_mm.unwrap() - 30.0).abs() < 1e-3);
    assert_eq!((r.diff_mm, r.result().as_str()), (None, "OUT NO LEVEL"));
}

#[test]
fn the_report_separates_runs_and_counts_in_and_out() {
    let checked = check(&shots(), &kerb(), None, &settings());
    let header = Header {
        date: "2026-12-13".into(),
        drawing: "kerbs.dwg".into(),
        string: "KB01".into(),
        alignment: None,
        points: "All points".into(),
        unit: "m".into(),
        reported_by: Some("  ".into()),
    };
    let r = report(&checked, kerb().length(), &header, &settings(), 3);
    assert_eq!(r.breaks.iter().map(|b| b.0).collect::<Vec<_>>(), [7, 9, 10]);
    assert_eq!(r.breaks[0].1, "gap of 25.708 m along the string");
    let t = text(&r);
    for expected in [
        "String conformance report",
        "Design string      : KB01 (111.416 m long)",
        "Chainage           : along the string, from its start",
        "Road side          : left of the string (IN is toward the road)",
        "Points             : All points (11 shots listed)",
        "Tolerance in / out : -20.0 mm in, +20.0 mm out",
        "Tolerance level    : +10.0 mm above, -10.0 mm below",
        "Gap between runs   : 15.000 m",
        "3        25.000  500010.025  6000025.000        +25.0   100.261  100.250      +11.0  OUT HIGH",
        "B        -0.500  500010.000  5999999.500                100.000                      PAST START",
        ".. gap of 25.708 m along the string ...",
        "1 shot(s) past the start and 1 past the end of the string: listed, not compared.",
    ] {
        assert!(t.contains(expected), "missing {expected:?} in\n{t}");
    }
    assert!(!t.contains("Reported by"), "a blank name is left out");
    // Offsets: S +5, 1 +15, 2 +20, 3 +25, 4 -25, 5 -10, 6 -18, 7 +30, 8 +15:
    // out past +20: 3 and 7; in past -20: 4.
    let offsets = r.statistics[0].1.as_ref().unwrap();
    assert_eq!((offsets.count, offsets.above, offsets.within, offsets.below), (9, 2, 6, 1));
    assert_eq!(offsets.words, ["Out past tolerance", "In past tolerance"]);
    assert!((offsets.mean - 57.0 / 9.0).abs() < 1e-3);
    // Levels: 0, +5, -10, +11, -12, 0, 0, 0, 0: one high, one low.
    let levels = r.statistics[1].1.as_ref().unwrap();
    assert_eq!((levels.count, levels.above, levels.within, levels.below), (9, 1, 7, 1));
    assert!(t.contains("  Out past tolerance      2\n"), "{t}");

    let c = csv(&r);
    assert!(c.starts_with("Point,Chainage,Easting,Northing,Offset (mm),Measured,Design,Diff (mm),Result\r\n"));
    assert!(c.contains("\r\n# gap of 25.708 m along the string\r\n6,65.708,"), "{c}");
    assert_eq!(c.lines().count(), 1 + 11 + 3);
}
