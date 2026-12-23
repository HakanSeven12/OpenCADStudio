//! The review by the senior engineer: every fault found, with the answer
//! worked out by hand.
//!
//! The made-up road runs from E 500000, N 6900000, on a circle of radius
//! 100 m. The plane of levels across it is 100.0 plus 0.02 of the easting
//! and 0.01 of the northing, and the strings are at constant offsets from
//! the alignment, with their levels taken from that plane.

use super::test_common as common;

use common::{check_cover, string, Straight};

use super::alignment::{Alignment, RoadPoint};
use super::*;
use ocs_survey::conform::string::Vertex;
use ocs_tin::{Tin, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// A circular curve of radius `r`, turning left or right, `l` metres long.
struct Arc {
    r: f64,
    left: bool,
    l: f64,
}

impl Alignment for Arc {
    fn start(&self) -> f64 {
        0.0
    }
    fn end(&self) -> f64 {
        self.l
    }
    fn at(&self, c: f64) -> Option<RoadPoint> {
        if !(0.0..=self.l).contains(&c) {
            return None;
        }
        let a = c / self.r;
        let s = if self.left { -1.0 } else { 1.0 };
        Some(RoadPoint {
            east: E + s * self.r * (1.0 - a.cos()),
            north: N + self.r * a.sin(),
            direction: [s * a.sin(), a.cos()],
        })
    }
}

/// The plane of levels the strings lie in.
fn plane(e: f64, n: f64) -> f64 {
    100.0 + 0.02 * (e - E) + 0.01 * (n - N)
}

/// A string at a constant offset from the alignment, with its levels from
/// the plane.
fn off(a: &Arc, name: &str, o: f64, from: f64, to: f64, z: impl Fn(f64, f64) -> f64) -> String3d {
    let mut v = vec![];
    let mut c = from;
    while c <= to + 1e-9 {
        let p = a.at(c.min(a.l)).unwrap();
        let (e, n) = (p.east + o * p.direction[1], p.north - o * p.direction[0]);
        v.push(Vertex {
            east: e,
            north: n,
            level: z(e, n),
            bulge: 0.0,
        });
        c += 5.0;
    }
    String3d::new(name, v).unwrap()
}

/// The work, with the chainages every five metres.
fn run(
    a: &Arc,
    start: &String3d,
    s: &[String3d],
    g: Grade,
    t: Target,
    side: Side,
    sf: Option<&Tin>,
) -> Result<Extended, Error> {
    extend(&Job {
        alignment: a,
        start,
        strings: s,
        grade: g,
        target: t,
        stations: StationSettings {
            from: 0.0,
            to: 1e6,
            spacing: Some(5.0),
            smallest_gap: 0.01,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: sf,
        side,
        left_name: Some("L".into()),
        right_name: Some("R".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    })
}

/// The grade between two strings.
fn bw(a: &str, b: &str) -> Grade {
    Grade::Between {
        a: a.into(),
        b: b.into(),
    }
}

/// How far the new line is from the plane of levels.
fn off_plane(line: &ExtendedLine) -> f64 {
    line.pieces
        .iter()
        .flat_map(|piece| piece.points.iter())
        .map(|p| (p.new_level - plane(p.east, p.north)).abs())
        .fold(0.0, f64::max)
}

/// The chainages of the points of a line.
fn chainages(line: &ExtendedLine) -> Vec<f64> {
    line.pieces
        .iter()
        .flat_map(|piece| piece.points.iter())
        .map(|p| p.chainage)
        .collect()
}

/// Ground with holes in it: the ground is everywhere except between
/// the pairs given.
fn ground_with_holes(level: f64, holes: &[(f64, f64)]) -> Tin {
    let mut tin = Tin {
        vertices: Vec::new(),
        triangles: Vec::new(),
        drawn: Vec::new(),
    };
    let mut start = -300.0;
    let mut pieces: Vec<(f64, f64)> = Vec::new();
    for (from, to) in holes {
        pieces.push((start, *from));
        start = *to;
    }
    pieces.push((start, 300.0));
    for (y0, y1) in pieces {
        let k = tin.vertices.len();
        for p in [(-300.0, y0), (300.0, y0), (300.0, y1), (-300.0, y1)] {
            tin.vertices.push(Vector3::new(E + p.0, N + p.1, level));
        }
        tin.triangles.push([k, k + 1, k + 2]);
        tin.triangles.push([k, k + 2, k + 3]);
        tin.drawn.push(true);
        tin.drawn.push(true);
    }
    tin
}

/// Ground with one hole in it.
fn ground_with_a_hole(level: f64, gap_from: f64, gap_to: f64) -> Tin {
    ground_with_holes(level, &[(gap_from, gap_to)])
}

/// The strip and the batter are made piece by piece: no triangle and no
/// line of the batter crosses a gap in the new line.
#[test]
fn nothing_drawn_crosses_a_gap() {
    let a = Arc {
        r: 1e6,
        left: true,
        l: 60.0,
    };
    // The ground is missing between northing 6900018 and 6900042.
    let hole = ground_with_a_hole(99.0, 18.0, 42.0);
    // The same on the left of the alignment as on the right.
    for (offset, side) in [(7.0, Side::Right), (-7.0, Side::Left)] {
    let edge = off(&a, "edge", offset, 0.0, 60.0, plane);
    let inner = off(&a, "in", 3.5, 0.0, 60.0, plane);
    let strings = vec![edge.clone(), inner];
    let result = run(
        &a,
        &edge,
        &strings,
        Grade::Percent(-10.0),
        Target::ToSurface {
            max_distance: 20.0,
        },
        side,
        Some(&hole),
    )
    .unwrap();
    let line = &result.lines[0];
    // The line comes in two pieces, with one gap between them.
    assert_eq!(line.pieces.len(), 2, "{:?}", chainages(line));
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    // The ground is missing between northing 6900018 and 6900042. The
    // section line leans on a curve, so the place is a millimetre or
    // two off the edge of the hole.
    assert!((gap.from - 18.0).abs() <= 0.002, "{gap:?}");
    assert!((gap.to - 42.0).abs() <= 0.002, "{gap:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 60.0);
    // No triangle of the strip crosses the gap.
    let band = strip(&line.pieces);
    for triangle in &band.triangles {
        let ys: Vec<f64> = triangle.corners.iter().map(|c| c.y - N).collect();
        let lowest = ys.iter().cloned().fold(f64::MAX, f64::min);
        let highest = ys.iter().cloned().fold(f64::MIN, f64::max);
        assert!(
            !(lowest < 18.5 && highest > 41.5),
            "the triangle crosses the gap: {triangle:?}"
        );
    }
    // And the line of the batter comes in two pieces as well.
    let battered = super::batter(
        &line.pieces,
        &hole,
        &ocs_tin::Batter {
            cut_grade: 0.5,
            fill_grade: 0.25,
            max_distance: 50.0,
        },
    )
    .unwrap();
    assert_eq!(battered.pieces.len(), 2, "{:?}", battered.gaps);
    let broken = battered
        .gaps
        .iter()
        .find(|g| g.reason.contains("gap"))
        .expect("there is a gap where the line has one");
    assert!((broken.from - 18.0).abs() <= 0.002, "{broken:?}");
    assert!((broken.to - 42.0).abs() <= 0.002, "{broken:?}");
    }
}

/// Going past the centre of a tight curve is found: the sections of the
/// road all cross at the centre of the curve, and when the new line has
/// crossed it the line runs backwards. The line stops there as a gap, and
/// no triangle is drawn.
#[test]
fn going_past_the_centre_of_a_tight_curve() {
    for left in [true, false] {
        // A curve of radius ten metres: its centre is ten metres to the
        // side the road turns to.
        let a = Arc {
            r: 10.0,
            left,
            l: 15.0,
        };
        // The start line is four metres out, and the grade goes on nine
        // metres further: thirteen, which is past the centre at ten.
        let offset = if left { -4.0 } else { 4.0 };
        let start = off(&a, "e", offset, 0.0, 15.0, plane);
        let strings = vec![start.clone()];
        let side = if left { Side::Left } else { Side::Right };
        let result = run(
            &a,
            &start,
            &strings,
            Grade::Percent(-3.0),
            Target::Distance { distance: 9.0 },
            side,
            None,
        )
        .unwrap();
        let line = &result.lines[0];
        // One gap, with the reason in plain words.
        assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
        assert!(
            line.gaps[0].reason.contains("centre"),
            "{:?}",
            line.gaps
        );
        // No points: the new line is past the centre at every chainage.
        assert!(chainages(line).is_empty(), "{:?}", chainages(line));
        // The one gap covers the whole of the start line.
        check_cover(line, 15.0);
        // And no triangles.
        let band = strip(&line.pieces);
        assert!(band.triangles.is_empty(), "{:?}", band.triangles);
    }
}

/// The chainages are clean: the rounding of the machine does not show
/// in the messages or in the table.
#[test]
fn the_chainages_are_clean() {
    let a = Arc {
        r: 1e6,
        left: true,
        l: 60.0,
    };
    // The strings have a vertex every five metres, and the chainage of a
    // vertex is only held by the machine to about 20.000000000867672.
    let edge = off(&a, "edge", 7.0, 0.0, 60.0, plane);
    let inner = off(&a, "in", 3.5, 0.0, 60.0, plane);
    let strings = vec![edge.clone(), inner];
    let hole = ground_with_a_hole(99.9, 18.0, 42.0);
    let result = run(
        &a,
        &edge,
        &strings,
        Grade::Percent(-10.0),
        Target::ToSurface {
            max_distance: 20.0,
        },
        Side::Right,
        Some(&hole),
    )
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    // The place where the ground stops. The section line is square to
    // the alignment, and on a curve it leans, so the place is a
    // millimetre or two off the edge of the hole.
    assert!((gap.from - 18.0).abs() <= 0.002, "{gap:?}");
    assert!((gap.to - 42.0).abs() <= 0.002, "{gap:?}");
    // The message says the same.
    assert!(!gap.reason.contains("18.000000000"), "{gap:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 60.0);
    // And the table, with the rounding of the machine left out.
    let text = super::table(&result, 3);
    let from = format!("{:.3}", gap.from);
    let to = format!("{:.3}", gap.to);
    assert!(
        text.contains(&format!("# gap from {from} to {to}")),
        "{text}"
    );
    assert!(!text.contains("17.9992"), "{text}");
    assert!(!text.contains("41.9995"), "{text}");
}

/// The table gives the reason of a gap, and the text is quoted when it
/// holds a comma.
#[test]
fn the_table_gives_the_reason_of_a_gap() {
    let a = Arc {
        r: 1e6,
        left: true,
        l: 20.0,
    };
    // The two edges of the face are level with each other at chainage 0
    // and lean after it, so the work cannot start there.
    let low = off(&a, "low", 10.0, 0.0, 20.0, |_, n| 100.0 - 0.01 * (n - N));
    let high = off(&a, "high", 12.0, 0.0, 20.0, |_, n| 100.0 + 0.01 * (n - N));
    let edge = off(&a, "edge", 4.0, 0.0, 20.0, plane);
    let strings = vec![edge.clone(), low.clone(), high.clone()];
    let result = run(
        &a,
        &edge,
        &strings,
        Grade::Percent(0.0),
        Target::PastFace {
            first: "low".into(),
            second: "high".into(),
            past: 0.5,
        },
        Side::Right,
        None,
    )
    .unwrap();
    let line = &result.lines[0];
    // One gap, at the very start of the work.
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    assert!((gap.from - 0.0).abs() < 1e-9, "{gap:?}");
    // The face is square to the way out only at chainage zero, so the
    // work starts again at once: the gap is a millimetre or two long.
    assert!((gap.to - 0.0).abs() <= 0.002, "{gap:?}");
    assert!(gap.reason.contains("the face"), "{gap:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 20.0);
    // The table gives the reason, and the text holds a comma, so it is
    // quoted.
    let text = super::table(&result, 3);
    let to = format!("{:.3}", gap.to);
    assert!(text.contains(&format!("# gap from 0.000 to {to}")), "{text}");
    assert!(text.contains(&format!("\"# gap from 0.000 to {to}")), "{text}");
    assert!(
        text.contains("the face is square to the way out at chainage 0, so the grade never meets it"),
        "{text}"
    );
}

/// Two gaps make three pieces, and the table gives both reasons.
#[test]
fn two_gaps_make_three_pieces() {
    let road = Straight::new(0.0, 60.0);
    let edge = string("e", &[(E + 8.0, N, 99.76), (E + 8.0, N + 60.0, 99.76)]);
    let strings = vec![edge.clone()];
    // The ground is missing twice.
    let ground = ground_with_holes(90.0, &[(10.0, 20.0), (30.0, 40.0)]);
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-10.0),
        target: Target::ToSurface {
            max_distance: 150.0,
        },
        stations: StationSettings {
            from: 0.0,
            to: 60.0,
            spacing: Some(5.0),
            smallest_gap: 1.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: Some(&ground),
        side: Side::Right,
        left_name: Some("L".into()),
        right_name: Some("R".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 2, "{:?}", line.gaps);
    assert_eq!(line.pieces.len(), 3, "{:?}", chainages(line));
    // The ground is missing between northing 6900010 and 6900020, and
    // again between 6900030 and 6900040: the places where the ground
    // stops and comes back are found to a millimetre.
    assert!((line.gaps[0].from - 10.0).abs() <= 0.001, "{:?}", line.gaps);
    assert!((line.gaps[0].to - 20.0).abs() <= 0.001, "{:?}", line.gaps);
    assert!((line.gaps[1].from - 30.0).abs() <= 0.001, "{:?}", line.gaps);
    assert!((line.gaps[1].to - 40.0).abs() <= 0.001, "{:?}", line.gaps);
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 60.0);
    // The table gives both reasons.
    let text = super::table(&result, 3);
    let first = format!("{:.3}", line.gaps[0].from);
    let first_to = format!("{:.3}", line.gaps[0].to);
    let second = format!("{:.3}", line.gaps[1].from);
    let second_to = format!("{:.3}", line.gaps[1].to);
    assert!(
        text.contains(&format!("# gap from {first} to {first_to}")),
        "{text}"
    );
    assert!(
        text.contains(&format!("# gap from {second} to {second_to}")),
        "{text}"
    );
}

/// A line of one single point: the strip has no triangles, the table has
/// one row.
#[test]
fn a_start_line_shorter_than_the_smallest_gap() {
    let road = Straight::new(0.0, 3.0);
    let edge = string("e", &[(E + 4.0, N, 99.0), (E + 4.0, N + 3.0, 99.0)]);
    let strings = vec![edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 1.0 },
        stations: StationSettings {
            from: 0.0,
            to: 3.0,
            spacing: Some(5.0),
            smallest_gap: 10.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: None,
        side: Side::Right,
        left_name: Some("L".into()),
        right_name: Some("R".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    // The edge is three metres long and the smallest gap is ten metres:
    // the work is measured along the edge, so it has to start and end
    // with it, and both of its ends are worked at.
    assert_eq!(line.pieces.len(), 1, "{:?}", line.pieces);
    assert_eq!(line.pieces[0].points.len(), 2, "{:?}", line.pieces);
    let first = &line.pieces[0].points[0];
    let last = &line.pieces[0].points[1];
    assert!((first.chainage - 0.0).abs() <= 0.0001, "{first:?}");
    assert!((last.chainage - 3.0).abs() <= 0.0001, "{last:?}");
    // The pieces and the gaps together cover the edge once.
    check_cover(line, 3.0);
    // The strip of the two points has two triangles.
    let band = strip(&line.pieces);
    assert_eq!(band.triangles.len(), 2, "{:?}", band.triangles);
    // And the table has two rows.
    let text = super::table(&result, 3);
    assert_eq!(rows_of_work(&text), 2, "{text}");
}

/// A line of one single point: the strip has no triangles, the table has
/// one row.
///
/// The edge is three metres long and the target reaches the grade only
/// from chainage two, so the work cannot be done at the start of the
/// edge: the line stops there and has one point only.
#[test]
fn a_line_of_one_single_point() {
    let road = Straight::new(0.0, 3.0);
    let edge = string("e", &[(E + 4.0, N, 99.0), (E + 4.0, N + 3.0, 99.0)]);
    // The target is six metres to the right of the edge, and it is only
    // there at the end of it: the grade reaches it at chainage three and
    // nowhere else.
    let target = string("t", &[(E + 10.0, N + 3.0, 99.0), (E + 10.0, N + 3.01, 99.0)]);
    let strings = vec![edge.clone(), target.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::ToString {
            name: "t".into(),
        },
        stations: StationSettings {
            from: 0.0,
            to: 3.0,
            spacing: Some(5.0),
            smallest_gap: 10.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: None,
        side: Side::Right,
        left_name: Some("L".into()),
        right_name: Some("R".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    assert_eq!(line.pieces.len(), 1, "{:?}", line.pieces);
    assert_eq!(line.pieces[0].points.len(), 1, "{:?}", line.pieces);
    // The gap runs from the start of the edge to the point.
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    assert!((line.gaps[0].from - 0.0).abs() <= 0.0001, "{:?}", line.gaps);
    assert!((line.gaps[0].to - 3.0).abs() <= 0.0001, "{:?}", line.gaps);
    // The pieces and the gaps together cover the edge once.
    check_cover(line, 3.0);
    // The strip of one point has no triangles.
    let band = strip(&line.pieces);
    assert!(band.triangles.is_empty(), "{:?}", band.triangles);
    // And the table has one row.
    let text = super::table(&result, 3);
    assert_eq!(rows_of_work(&text), 1, "{text}");
}

/// The rows of the work in a table: the lines that begin with a number.
/// The head of the table and the notes of the gaps begin with letters.
fn rows_of_work(text: &str) -> usize {
    text.split("\r\n")
        .filter(|line| line.starts_with(|c: char| c.is_ascii_digit()))
        .count()
}

/// The grade between two strings is the slope of the straight line through
/// them in the section, and it is carried on to whichever side the work
/// is on: the same plane, not a mirror of it.
///
/// The strings here are all on the plane, so the new line must be on it
/// too, to within the rounding of the machine.
#[test]
fn the_grade_between_two_strings_is_carried_on() {
    for left in [true, false] {
        let a = Arc {
            r: 100.0,
            left,
            l: 60.0,
        };
        let strings: Vec<String3d> = [("m7", -7.0), ("m3", -3.5), ("c", 0.0), ("p3", 3.5), ("p7", 7.0)]
            .iter()
            .map(|(n, o)| off(&a, n, *o, 0.0, 60.0, plane))
            .collect();
        // The edge on the left, the grade from the centreline and the
        // right-hand edge: the strings are on opposite sides, which is
        // normal, and the plane is carried on.
        let result = run(
            &a,
            &strings[0],
            &strings,
            bw("c", "p7"),
            Target::Distance { distance: 3.0 },
            Side::Left,
            None,
        )
        .unwrap();
        let line = &result.lines[0];
        assert!(line.gaps.is_empty(), "{:?}", line.gaps);
        assert!(!line.pieces[0].points.is_empty(), "{:?}", line.pieces[0].points);
        // The pieces and the gaps together cover the design edge once.
        check_cover(line, 60.0);
        assert!(off_plane(line) < 1e-9, "{:?}", line.pieces[0].points);
        // The names the other way round give the same answer.
        let other = run(
            &a,
            &strings[0],
            &strings,
            bw("p7", "c"),
            Target::Distance { distance: 3.0 },
            Side::Left,
            None,
        )
        .unwrap();
        assert!(off_plane(&other.lines[0]) < 1e-9, "{:?}", other.lines[0].pieces[0].points);
        for (one, two) in line.pieces[0].points.iter().zip(other.lines[0].pieces[0].points.iter()) {
            assert!((one.new_level - two.new_level).abs() < 1e-9, "{one:?} {two:?}");
        }
        // The edge on the right, with the same two strings.
        let result = run(
            &a,
            &strings[4],
            &strings,
            bw("c", "p7"),
            Target::Distance { distance: 3.0 },
            Side::Right,
            None,
        )
        .unwrap();
        assert!(off_plane(&result.lines[0]) < 1e-9, "{:?}", result.lines[0].pieces[0].points);
        // The edge on the left, with the grade from the left-hand
        // strings: the same plane again.
        let result = run(
            &a,
            &strings[0],
            &strings,
            bw("m3", "m7"),
            Target::Distance { distance: 3.0 },
            Side::Left,
            None,
        )
        .unwrap();
        assert!(off_plane(&result.lines[0]) < 1e-9, "{:?}", result.lines[0].pieces[0].points);
        // And the edge on the right, with the grade from the right-hand
        // strings.
        let result = run(
            &a,
            &strings[4],
            &strings,
            bw("p3", "p7"),
            Target::Distance { distance: 3.0 },
            Side::Right,
            None,
        )
        .unwrap();
        assert!(off_plane(&result.lines[0]) < 1e-9, "{:?}", result.lines[0].pieces[0].points);
    }
}

/// A string that ends square to the end of the alignment is found at the
/// last chainage, and the same at the first chainage: the rounding of
/// the machine puts it a hair beyond, and that is not a reason to say it
/// is not there.
#[test]
fn a_string_at_the_ends_of_the_alignment_is_found() {
    for left in [true, false] {
        let a = Arc {
            r: 100.0,
            left,
            l: 60.0,
        };
        // The string ends exactly at the end of the alignment, square to
        // it, and starts at its start.
        let edge = off(&a, "edge", 4.0, 0.0, 60.0, plane);
        let strings = vec![edge.clone()];
        let first = section(&a, &strings, 0.0, None).unwrap();
        let at_first = first.find("edge").unwrap();
        assert_eq!(at_first.missing, None, "{:?}", at_first);
        let crossing = at_first.crossing.expect("the string is there");
        assert!((crossing.parameter - 4.0).abs() < 1e-9, "{crossing:?}");
        let last = section(&a, &strings, 60.0, Some(&first)).unwrap();
        let at_last = last.find("edge").unwrap();
        assert_eq!(at_last.missing, None, "{:?}", at_last);
        let crossing = at_last.crossing.expect("the string is there");
        assert!((crossing.parameter - 4.0).abs() < 1e-9, "{crossing:?}");
        // And the work goes to the last chainage with no gap.
        let result = run(
            &a,
            &edge,
            &strings,
            Grade::Percent(-3.0),
            Target::Distance { distance: 3.0 },
            Side::Right,
            None,
        )
        .unwrap();
        let line = &result.lines[0];
        assert!(line.gaps.is_empty(), "{:?}", line.gaps);
        // The pieces and the gaps together cover the design edge once.
        check_cover(line, 60.0);
        let last_point = line.pieces[0].points.last().expect("there are points");
        assert!((last_point.chainage - 60.0).abs() < 1e-9, "{last_point:?}");
    }
}
