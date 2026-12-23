//! The gaps in the new line: the exact place where the work stops, the
//! place where it starts again, and the gap at the very end of the line.
//!
//! The places are worked out by hand: where two lines cross, and where a
//! line touches a circle, are known from the geometry. The road is at
//! E 500000, N 6900000.

use super::test_common as common;

use common::{check_cover, string, Curve, Straight};

use super::alignment::Alignment;
use super::*;
use ocs_survey::conform::string::Vertex;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// The work, with the chainages every twenty metres.
fn run(
    alignment: &dyn Alignment,
    start: &String3d,
    strings: &[String3d],
    target: Target,
    side: Side,
) -> Result<Extended, Error> {
    extend(&Job {
        alignment,
        start,
        strings,
        grade: Grade::Percent(-3.0),
        target,
        stations: StationSettings {
            from: 0.0,
            to: 1e6,
            spacing: Some(20.0),
            smallest_gap: 1.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: None,
        side,
        left_name: Some("left".into()),
        right_name: Some("right".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    })
}

/// The point at a chainage, a distance to the side of the alignment: to
/// the right when the offset is positive, to the left when it is
/// negative.
fn to_the_side(alignment: &dyn Alignment, chainage: f64, offset: f64) -> [f64; 2] {
    let p = alignment.at(chainage).expect("the alignment is there");
    [
        p.east + offset * p.direction[1],
        p.north - offset * p.direction[0],
    ]
}

/// A string that follows the alignment, a distance to the side of it,
/// with a vertex every `step` metres.
fn follow(alignment: &dyn Alignment, name: &str, offset: f64, to: f64, step: f64) -> String3d {
    let mut vertices = Vec::new();
    let mut chainage = 0.0;
    while chainage <= to + 1e-9 {
        let p = to_the_side(alignment, chainage, offset);
        vertices.push(Vertex {
            east: p[0],
            north: p[1],
            level: 99.76,
            bulge: 0.0,
        });
        chainage += step;
    }
    String3d::new(name, vertices).expect("the test string is made")
}

/// A string of two points, with a bulge on the first.
fn bowed(name: &str, first: [f64; 2], second: [f64; 2], bulge: f64, level: f64) -> String3d {
    let vertices = vec![
        Vertex {
            east: first[0],
            north: first[1],
            level,
            bulge,
        },
        Vertex {
            east: second[0],
            north: second[1],
            level,
            bulge: 0.0,
        },
    ];
    String3d::new(name, vertices).expect("the test string is made")
}

/// The design edge on a curve: one arc at a constant offset from the
/// alignment, from the first chainage to the last. The arc is the
/// program's own arc: the bulge of an arc that sweeps a given angle is a
/// quarter of that angle.
fn arc_edge(road: &Curve, name: &str, offset: f64, to: f64) -> String3d {
    let first = to_the_side(road, 0.0, offset);
    let last = to_the_side(road, to, offset);
    let bulge = (to / road.radius / 4.0).tan();
    bowed(name, first, last, bulge, 99.76)
}

/// Two lines that cross: the target runs across the road, and where it
/// crosses the design edge the work stops, because the target is then
/// behind the start of the grade.
#[test]
fn the_gap_starts_where_two_lines_cross() {
    let road = Straight::new(0.0, 100.0);
    // The design edge is eight metres to the right of the alignment.
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)]);
    // The target runs from ten metres to the right of the alignment at
    // the start to ten metres to the left of it at chainage fifty: it is
    // at easting ten less four tenths of the chainage, so it is at
    // easting eight - where the design edge is - at chainage five.
    let target = string(
        "target",
        &[(E + 10.0, N, 99.60), (E - 10.0, N + 50.0, 99.60)],
    );
    let strings = vec![edge.clone(), target.clone()];
    let result = run(
        &road,
        &edge,
        &strings,
        Target::ToString {
            name: "target".into(),
        },
        Side::Right,
    )
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    // The two lines cross at chainage five.
    assert!((gap.from - 5.0).abs() <= 0.001, "{gap:?}");
    // The target does not come back, so the gap runs to the end of the
    // design edge.
    assert!((gap.to - 100.0).abs() <= 0.001, "{gap:?}");
    // The line stops where the gap starts.
    let last = line
        .pieces
        .last()
        .expect("there is a piece")
        .points
        .last()
        .expect("there is a point");
    assert!((last.chainage - gap.from).abs() <= 0.001, "{last:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
    // And the table says so.
    let text = table(&result, 3);
    assert!(text.contains("# gap from 5.000 to 100.000"), "{text}");
}

/// The target ends at a chainage: the work stops there, because the
/// target is not there any more.
#[test]
fn the_gap_starts_where_the_string_ends() {
    let road = Straight::new(0.0, 100.0);
    // The design edge is eight metres to the left of the alignment.
    let edge = string("edge", &[(E - 8.0, N, 99.76), (E - 8.0, N + 100.0, 99.76)]);
    // The target is ten metres to the left, and it ends at chainage
    // sixty-two and a half.
    let target = string(
        "target",
        &[(E - 10.0, N, 99.60), (E - 10.0, N + 62.5, 99.60)],
    );
    let strings = vec![edge.clone(), target.clone()];
    let result = run(
        &road,
        &edge,
        &strings,
        Target::ToString {
            name: "target".into(),
        },
        Side::Left,
    )
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    // The target ends at chainage sixty-two and a half: the work stops
    // there.
    assert!((gap.from - 62.5).abs() <= 0.001, "{gap:?}");
    // And it never starts again.
    assert!((gap.to - 100.0).abs() <= 0.001, "{gap:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
}

/// On a curve: the target crosses the design edge at its vertex at
/// chainage sixty, and the work stops there.
#[test]
fn the_gap_ends_where_two_lines_cross_on_a_curve() {
    for offset in [8.0, -8.0] {
        let road = Curve {
            from: 0.0,
            to: 120.0,
            radius: 250.0,
            east: E,
            north: N,
            direction: [0.0, 1.0],
        };
        // The design edge is eight metres to the side of the alignment,
        // and it follows the road.
        let edge = follow(&road, "edge", offset, 120.0, 20.0);
        // The target crosses the design edge at the point sixty metres
        // along the road, and it runs away from the alignment at forty-
        // five degrees: it is behind the start of the grade before that
        // point and beyond it after.
        let crossing = to_the_side(&road, 60.0, offset);
        let p = road.at(60.0).expect("the alignment is there");
        // The way to the side of the road, as a unit vector.
        let side = [p.direction[1], -p.direction[0]];
        let sign = if offset > 0.0 { 1.0 } else { -1.0 };
        // The target runs away from the alignment at forty-five degrees.
        let step = [
            (sign * side[0] + p.direction[0]) / 2f64.sqrt(),
            (sign * side[1] + p.direction[1]) / 2f64.sqrt(),
        ];
        let target = string(
            "target",
            &[
                (
                    crossing[0] - 400.0 * step[0],
                    crossing[1] - 400.0 * step[1],
                    99.60,
                ),
                (
                    crossing[0] + 400.0 * step[0],
                    crossing[1] + 400.0 * step[1],
                    99.60,
                ),
            ],
        );
        let strings = vec![edge.clone(), target.clone()];
        let side_work = if offset > 0.0 { Side::Right } else { Side::Left };
        let result = run(
            &road,
            &edge,
            &strings,
            Target::ToString {
                name: "target".into(),
            },
            side_work,
        )
        .unwrap();
        let line = &result.lines[0];
        assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
        let gap = &line.gaps[0];
        // The two lines cross at chainage sixty: before that the target
        // is behind the start of the grade, and after it the work is
        // done.
        assert!((gap.to - 60.0).abs() <= 0.001, "{gap:?}");
        assert!((gap.from - 0.0).abs() <= 0.001, "{gap:?}");
        // The pieces and the gaps together cover the design edge once.
        check_cover(line, 120.0);
    }
}

/// A line and a circle: the target is half a circle, seventeen metres
/// across, and the work stops where the road is tangent to it.
#[test]
fn the_gap_ends_where_a_line_touches_a_circle() {
    let road = Straight::new(0.0, 100.0);
    // The design edge is eight metres to the right of the alignment.
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)]);
    // The target is half a circle of radius seventeen, with its centre
    // sixty metres along the road on the alignment. Eight from the
    // centre of the circle is fifteen along the road, so the circle
    // reaches the design edge at chainage sixty less fifteen.
    let target = bowed(
        "target",
        [E - 17.0, N + 60.0],
        [E + 17.0, N + 60.0],
        1.0,
        99.60,
    );
    let strings = vec![edge.clone(), target.clone()];
    let result = run(
        &road,
        &edge,
        &strings,
        Target::ToString {
            name: "target".into(),
        },
        Side::Right,
    )
    .unwrap();
    let line = &result.lines[0];
    // Two gaps: the circle is only near the road between chainage
    // forty-five and chainage sixty.
    assert_eq!(line.gaps.len(), 2, "{:?}", line.gaps);
    let first = &line.gaps[0];
    // Sixty less fifteen: where the circle reaches the design edge.
    assert!((first.to - 45.0).abs() <= 0.001, "{first:?}");
    assert!((first.from - 0.0).abs() <= 0.001, "{first:?}");
    let second = &line.gaps[1];
    // And the circle ends at chainage sixty.
    assert!((second.from - 60.0).abs() <= 0.001, "{second:?}");
    assert!((second.to - 100.0).abs() <= 0.001, "{second:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
}

/// The same on the left of the alignment: the target runs across the
/// road from ten metres to the left of it to ten metres to the right, and
/// it crosses the design edge at chainage five.
#[test]
fn the_gap_starts_where_two_lines_cross_on_the_left() {
    let road = Straight::new(0.0, 100.0);
    // The design edge is eight metres to the left of the alignment.
    let edge = string("edge", &[(E - 8.0, N, 99.76), (E - 8.0, N + 100.0, 99.76)]);
    // The target is at easting ten less four tenths of the chainage, so
    // it is at easting minus eight - where the design edge is - at
    // chainage five.
    let target = string(
        "target",
        &[(E - 10.0, N, 99.60), (E + 10.0, N + 50.0, 99.60)],
    );
    let strings = vec![edge.clone(), target.clone()];
    let result = run(
        &road,
        &edge,
        &strings,
        Target::ToString {
            name: "target".into(),
        },
        Side::Left,
    )
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    // The two lines cross at chainage five.
    assert!((gap.from - 5.0).abs() <= 0.001, "{gap:?}");
    // The target does not come back, so the gap runs to the end of the
    // design edge.
    assert!((gap.to - 100.0).abs() <= 0.001, "{gap:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
}

/// The same circle on the left of the alignment: it reaches the design
/// edge at chainage forty-five, and it ends at chainage sixty.
#[test]
fn the_gap_ends_where_a_line_touches_a_circle_on_the_left() {
    let road = Straight::new(0.0, 100.0);
    // The design edge is eight metres to the left of the alignment.
    let edge = string("edge", &[(E - 8.0, N, 99.76), (E - 8.0, N + 100.0, 99.76)]);
    // The target is the same half circle as on the right: seventeen
    // metres across, with its centre sixty metres along the road on the
    // alignment. Eight from the centre of the circle is fifteen along
    // the road, so the circle reaches the design edge at chainage
    // sixty less fifteen.
    let target = bowed(
        "target",
        [E - 17.0, N + 60.0],
        [E + 17.0, N + 60.0],
        1.0,
        99.60,
    );
    let strings = vec![edge.clone(), target.clone()];
    let result = run(
        &road,
        &edge,
        &strings,
        Target::ToString {
            name: "target".into(),
        },
        Side::Left,
    )
    .unwrap();
    let line = &result.lines[0];
    // Two gaps: the circle is only near the road between chainage
    // forty-five and chainage sixty.
    assert_eq!(line.gaps.len(), 2, "{:?}", line.gaps);
    let first = &line.gaps[0];
    // Sixty less fifteen: where the circle reaches the design edge.
    assert!((first.to - 45.0).abs() <= 0.001, "{first:?}");
    assert!((first.from - 0.0).abs() <= 0.001, "{first:?}");
    let second = &line.gaps[1];
    // And the circle ends at chainage sixty.
    assert!((second.from - 60.0).abs() <= 0.001, "{second:?}");
    assert!((second.to - 100.0).abs() <= 0.001, "{second:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
}

/// A circle on a curve: the work stops where the circle touches the
/// design edge, and it starts again where the circle ends.
///
/// The design edge follows the road at a constant offset, so on a curve
/// of radius 250 it is an arc of radius 258 on the right of the road and
/// of radius 242 on the left. The circle is half a circle with its
/// diameter along the road at chainage sixty-five, starting at the design
/// edge: the normal to the road at chainage sixty-five is the tangent of
/// the circle at that point, so the circle touches the design edge there
/// and the work starts again exactly at chainage sixty-five.
///
/// How far the work goes on depends on which side of the design edge the
/// circle is on:
///
/// - on the right of the road the circle is on the outside of the design
///   edge, and the work stops where the circle ends. The far end of the
///   diameter is at the chainage eighty-five: the angle at the centre of
///   the curve over the twenty metres from sixty-five to eighty-five is
///   20 / 250 = 0.08 rad, so the diameter is 258 tan(0.08) long.
///
/// - on the left of the road the circle is on the inside, and the work
///   stops where the normal to the road is tangent to the circle. The
///   same angle of 0.08 rad at the centre of the curve is half of the
///   angle the radius of the circle makes with the line to the centre of
///   the curve, so the radius is 242 tan(0.04) and the work stops at
///   65 + 500 arctan(tan(0.04)) = 85.000.
///
/// Both places are known from the geometry.
#[test]
fn the_gap_ends_where_a_line_touches_a_circle_on_a_curve() {
    for offset in [8.0, -8.0] {
        let road = Curve {
            from: 0.0,
            to: 120.0,
            radius: 250.0,
            east: E,
            north: N,
            direction: [0.0, 1.0],
        };
        // The design edge follows the road at a constant offset, as one
        // arc, so that the place where the circle touches it is exact.
        let edge = arc_edge(&road, "edge", offset, 120.0);
        // The radius of the arc the design edge is: 250 plus or minus
        // the offset.
        let radius = 250.0 + offset;
        // The half of the diameter of the circle, as the geometry above
        // says.
        let r = if offset > 0.0 {
            radius * (20.0f64 / 250.0).tan() / 2.0
        } else {
            radius * (20.0f64 / 500.0).tan()
        };
        // The circle: half a circle with its diameter along the road at
        // chainage sixty-five, starting at the design edge.
        let at_sixty_five = to_the_side(&road, 65.0, offset);
        let p = road.at(65.0).expect("the alignment is there");
        let far = [
            at_sixty_five[0] + 2.0 * r * p.direction[0],
            at_sixty_five[1] + 2.0 * r * p.direction[1],
        ];
        let target = if offset > 0.0 {
            // On the right of the road: the circle is on the outside of
            // the design edge.
            bowed("target", at_sixty_five, far, 1.0, 99.60)
        } else {
            // On the left of the road: the circle is on the inside, and
            // the diameter is the other way round so that the circle is
            // on that side of it.
            bowed("target", far, at_sixty_five, 1.0, 99.60)
        };
        let strings = vec![edge.clone(), target.clone()];
        let side_work = if offset > 0.0 { Side::Right } else { Side::Left };
        let result = run(
            &road,
            &edge,
            &strings,
            Target::ToString {
                name: "target".into(),
            },
            side_work,
        )
        .unwrap();
        let line = &result.lines[0];
        // Two gaps: the circle is only near the road between chainage
        // sixty-five and the chainage where the work stops.
        assert_eq!(line.gaps.len(), 2, "{:?}", line.gaps);
        let first = &line.gaps[0];
        // The circle touches the design edge at chainage sixty-five.
        assert!((first.to - 65.0).abs() <= 0.002, "{first:?}");
        assert!((first.from - 0.0).abs() <= 0.001, "{first:?}");
        let second = &line.gaps[1];
        // And the work stops where the circle ends, or where the normal
        // to the road is tangent to it: either way at chainage
        // eighty-five.
        assert!((second.from - 85.0).abs() <= 0.002, "{second:?}");
        assert!((second.to - 120.0).abs() <= 0.001, "{second:?}");
        // The pieces and the gaps together cover the design edge once.
        check_cover(line, 120.0);
    }
}

/// The gap at the very end of the line is in the table and in the text
/// report, with its reason.
#[test]
fn the_gap_at_the_very_end_is_in_the_table() {
    let road = Straight::new(0.0, 100.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)]);
    // The target ends at chainage forty: the work stops there and never
    // starts again, so the gap runs to the end of the design edge.
    let target = string(
        "target",
        &[(E + 10.0, N, 99.60), (E + 10.0, N + 40.0, 99.60)],
    );
    let strings = vec![edge.clone(), target.clone()];
    let result = run(
        &road,
        &edge,
        &strings,
        Target::ToString {
            name: "target".into(),
        },
        Side::Right,
    )
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    assert!((gap.from - 40.0).abs() <= 0.001, "{gap:?}");
    assert!((gap.to - 100.0).abs() <= 0.001, "{gap:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
    // The table gives the gap at the end, with the reason.
    let csv = table(&result, 3);
    assert!(
        csv.contains("# gap from 40.000 to 100.000: the string target does not reach the grade"),
        "{csv}"
    );
    // And the text report gives it too.
    let text = report(&result, 3);
    assert!(
        text.contains("gap from 40.000 to 100.000: the string target does not reach the grade"),
        "{text}"
    );
}
