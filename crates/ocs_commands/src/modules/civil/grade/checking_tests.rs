//! The review by the senior engineer: the gap between two chainages that
//! both work, and the end of the start line.
//!
//! The road runs from E 500000, N 6900000. Every answer is worked out by
//! hand and written down here.

use super::test_common as common;

use common::{check_cover, string, Curve, Straight};

use super::alignment::Alignment;
use super::*;
use ocs_survey::conform::string::Vertex;
use ocs_tin::{Tin, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// The work on one side of the road. The helper takes the whole job as
/// its arguments, so that every test says the same things the same way.
#[allow(clippy::too_many_arguments)]
fn job<'a>(
    road: &'a dyn Alignment,
    start: &'a String3d,
    strings: &'a [String3d],
    grade: Grade,
    target: Target,
    side: Side,
    surface: Option<&'a Tin>,
    spacing: f64,
    smallest_gap: f64,
    checking_step: Option<f64>,
) -> Job<'a> {
    Job {
        alignment: road,
        start,
        strings,
        grade,
        target,
        stations: StationSettings {
            from: 0.0,
            to: 1_000_000.0,
            spacing: Some(spacing),
            smallest_gap,
            max_stations: 10000,
            checking_step,
        },
        direction: Direction::Normal,
        surface,
        side,
        left_name: Some("left".into()),
        right_name: Some("right".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    }
}

/// The target of the first case: at offset 10.000, with its vertices at
/// chainage 0, 41, 59 and 100, all at level 99.60. Between 41 and 59 it
/// is an arc towards the road with a rise of 4.000.
///
/// The rise of the arc is half the bulge times the chord: a bulge of
/// 4.000 over a chord of 18.000 is a bulge of -0.444444, and the sign is
/// minus because the arc is towards the left of the way the string runs.
fn target_string(rise: f64) -> String3d {
    let chord = 18.0;
    let bulge = -2.0 * rise / chord;
    String3d::new(
        "target",
        vec![
            Vertex {
                east: E + 10.0,
                north: N,
                level: 99.60,
                bulge: 0.0,
            },
            Vertex {
                east: E + 10.0,
                north: N + 41.0,
                level: 99.60,
                bulge,
            },
            Vertex {
                east: E + 10.0,
                north: N + 59.0,
                level: 99.60,
                bulge: 0.0,
            },
            Vertex {
                east: E + 10.0,
                north: N + 100.0,
                level: 99.60,
                bulge: 0.0,
            },
        ],
    )
    .expect("the target is made")
}

/// The ground: flat at the level given, made of one-metre triangles, with
/// the triangles between the chainages given taken out.
fn ground_with_a_hole(level: f64, from: f64, to: f64) -> Tin {
    let columns = 16usize;
    let rows = 110usize;
    let mut vertices = Vec::new();
    for r in 0..=rows {
        for c in 0..=columns {
            vertices.push(Vector3::new(
                E + 4.0 + c as f64,
                N - 5.0 + r as f64,
                level,
            ));
        }
    }
    let at = |c: usize, r: usize| r * (columns + 1) + c;
    let mut triangles = Vec::new();
    let mut drawn = Vec::new();
    for r in 0..rows {
        // The rows of triangles between the chainages given are taken
        // out: the row of one metre that starts at the chainage.
        let chainage = N - 5.0 + r as f64 - N;
        let hole = chainage >= from && chainage < to;
        for c in 0..columns {
            if hole {
                continue;
            }
            triangles.push([at(c, r), at(c + 1, r), at(c + 1, r + 1)]);
            triangles.push([at(c, r), at(c + 1, r + 1), at(c, r + 1)]);
            drawn.push(true);
            drawn.push(true);
        }
    }
    Tin {
        vertices,
        triangles,
        drawn,
    }
}

/// A gap between two chainages that both work is missed.
///
/// The road is straight, the edge is at offset 8.000 and level 99.76, and
/// the grade is 3 % down. The target is the string at offset 10.000, and
/// between chainage 41 and 59 it comes towards the road: the arc has its
/// centre at offset 18.125 and its radius is 12.125, so it is at offset
/// 8.000 at chainage 50 - sqrt(12.125^2 - 10.125^2) = 43.329 and at
/// chainage 50 + the same = 56.671. Inside that the target is behind the
/// start of the grade, and the work cannot be done.
///
/// The chainages to work at are every 20 m and the vertices of the
/// strings: the work is done at all of them, and the gap is missed.
#[test]
fn a_gap_between_two_chainages_that_both_work_is_missed() {
    let road = Straight::new(0.0, 100.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)],
    );
    let target = target_string(4.0);
    let strings = vec![edge.clone(), target.clone()];
    // Without the checking, there is no gap.
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-3.0),
        Target::ToString {
            name: "target".into(),
        },
        Side::Right,
        None,
        20.0,
        1.0,
        None,
    ))
    .unwrap();
    let line = &result.lines[0];
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // With the checking, the gap is found, and its ends are found to a
    // millimetre.
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-3.0),
        Target::ToString {
            name: "target".into(),
        },
        Side::Right,
        None,
        20.0,
        1.0,
        Some(1.0),
    ))
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    assert!((gap.from - 43.329).abs() <= 0.002, "{gap:?}");
    assert!((gap.to - 56.671).abs() <= 0.002, "{gap:?}");
    // The line stops and starts again: the pieces do not cross the gap.
    assert_eq!(line.pieces.len(), 2, "{:?}", line.pieces);
    // The pieces and the gaps together cover the edge once.
    check_cover(line, 100.0);
}

/// A gap between two chainages that both work is missed when the ground
/// has a hole in it.
///
/// The road is the same and the edge is the same, but the grade is 50 %
/// down and the target is the ground: flat at level 99.000, made of
/// one-metre triangles, with the triangles between chainage 47 and 50
/// taken out. The work cannot be done where the ground is not there.
///
/// The chainages to work at are every 20 m: the work is done at all of
/// them, and the gap is missed.
#[test]
fn a_gap_between_two_chainages_that_both_work_is_missed_in_the_ground() {
    let road = Straight::new(0.0, 100.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)],
    );
    let strings = vec![edge.clone()];
    let ground = ground_with_a_hole(99.000, 47.0, 50.0);
    let target = Target::ToSurface {
        max_distance: 5.0,
    };
    // Without the checking, there is no gap.
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-50.0),
        target.clone(),
        Side::Right,
        Some(&ground),
        20.0,
        1.0,
        None,
    ))
    .unwrap();
    let line = &result.lines[0];
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // With the checking, the gap is found: the ground is not there
    // between chainage 47 and 50.
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-50.0),
        target,
        Side::Right,
        Some(&ground),
        20.0,
        1.0,
        Some(1.0),
    ))
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    assert!((gap.from - 47.0).abs() <= 0.002, "{gap:?}");
    assert!((gap.to - 50.0).abs() <= 0.002, "{gap:?}");
    // The pieces and the gaps together cover the edge once.
    check_cover(line, 100.0);
}

/// How far the straight line between two chainages is from the true place.
///
/// The road is straight, the edge is at offset 8.000 and level 99.76, and
/// the grade is 3 % down. The target is the string at offset 10.000 that
/// comes towards the road between chainage 41 and 59: the arc has a rise
/// of 1.000, so its middle is at offset 9.000, and the level of the
/// grade there is 99.760 - 0.030 = 99.730, where the straight line
/// between the chainages at 41 and 59 is at 99.760 - 0.060 = 99.700.
///
/// The straight line between two chainages is 1.000 m from the true place
/// in plan at chainage 50, and 0.030 m from it in level.
#[test]
fn how_far_the_straight_line_is_from_the_true_place() {
    let road = Straight::new(0.0, 100.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)],
    );
    let target = target_string(1.0);
    let strings = vec![edge.clone(), target.clone()];
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-3.0),
        Target::ToString {
            name: "target".into(),
        },
        Side::Right,
        None,
        20.0,
        1.0,
        Some(1.0),
    ))
    .unwrap();
    let line = &result.lines[0];
    let deviation = line.deviation;
    assert!((deviation.plan - 1.0).abs() <= 0.002, "{deviation:?}");
    assert!((deviation.plan_at - 50.0).abs() <= 0.001, "{deviation:?}");
    assert!((deviation.level - 0.03).abs() <= 0.001, "{deviation:?}");
    assert!((deviation.level_at - 50.0).abs() <= 0.001, "{deviation:?}");
    // The report says what the checking step is, and that a shorter gap
    // may be missed.
    let text = super::report(&result, 3);
    assert!(text.contains("Checking step : 1.000 m"), "{text}");
    assert!(
        text.contains("a gap shorter than the checking step of 1.000 m may be missed"),
        "{text}"
    );
    assert!(text.contains("in plan, at chainage 50.000"), "{text}");
    assert!(text.contains("in level, at chainage 50.000"), "{text}");
}

/// The ground on a curve: flat at the level given, made of triangles in
/// the frame of the road, with the triangles between the chainages given
/// taken out.
///
/// The triangles are in bands of one metre of chainage and of one metre
/// of radius, so that the line of a section, which is square to the road,
/// runs along the edges of the triangles at a whole chainage.
fn curved_ground(road: &Curve, level: f64, from: f64, to: f64) -> Tin {
    let centre = [road.east - road.radius, road.north];
    let radii = 86..=92;
    let mut vertices = Vec::new();
    for chainage in 0..=120 {
        let angle = chainage as f64 / road.radius;
        for radius in radii.clone() {
            vertices.push(Vector3::new(
                centre[0] + radius as f64 * angle.cos(),
                centre[1] + radius as f64 * angle.sin(),
                level,
            ));
        }
    }
    let count = radii.clone().count();
    let at = |c: usize, r: usize| c * count + r;
    let mut triangles = Vec::new();
    let mut drawn = Vec::new();
    for c in 0..120 {
        // The bands of triangles between the chainages given are taken
        // out.
        let hole = (c as f64) >= from && (c as f64) < to;
        for r in 0..count - 1 {
            if hole {
                continue;
            }
            triangles.push([at(c, r), at(c + 1, r), at(c + 1, r + 1)]);
            triangles.push([at(c, r), at(c + 1, r + 1), at(c, r + 1)]);
            drawn.push(true);
            drawn.push(true);
        }
    }
    Tin {
        vertices,
        triangles,
        drawn,
    }
}

/// The edge on a curve: one true arc at a constant offset, so that it is
/// the same curve all the way and not a straight piece that sits a little
/// inside it.
fn edge_on_a_curve(road: &Curve, name: &str, offset: f64, level: f64) -> String3d {
    let first = road.at(0.0).expect("the alignment is there");
    let last = road.at(120.0).expect("the alignment is there");
    let at = |p: super::alignment::RoadPoint| {
        [
            p.east + offset * p.direction[1],
            p.north - offset * p.direction[0],
        ]
    };
    // The arc of the offset curve goes round the same centre as the road,
    // so it turns the same way: the bulge that gives it is the tangent of
    // a quarter of the angle it turns through.
    let bulge = (120.0 / road.radius / 4.0).tan();
    String3d::new(
        name,
        vec![
            Vertex {
                east: at(first)[0],
                north: at(first)[1],
                level,
                bulge,
            },
            Vertex {
                east: at(last)[0],
                north: at(last)[1],
                level,
                bulge: 0.0,
            },
        ],
    )
    .expect("the edge is made")
}

/// A gap between two chainages that both work, on the left of a straight
/// road.
///
/// The same as the first case, but on the left: the edge is at offset
/// -8.000, the target is at offset -10.000, and the arc between chainage
/// 41 and 59 comes towards the road with a rise of 4.000, so it is at
/// offset -6.000 in the middle. The gap is at the same chainages, for the
/// road is straight and the two sides are the same.
#[test]
fn a_gap_between_two_chainages_that_both_work_on_the_left() {
    let road = Straight::new(0.0, 100.0);
    let edge = string(
        "edge",
        &[(E - 8.0, N, 99.76), (E - 8.0, N + 100.0, 99.76)],
    );
    let mut vertices = Vec::new();
    let rise = 4.0;
    let chord = 18.0;
    let bulge = 2.0 * rise / chord;
    for (chainage, bulge) in [(0.0, 0.0), (41.0, bulge), (59.0, 0.0), (100.0, 0.0)] {
        vertices.push(Vertex {
            east: E - 10.0,
            north: N + chainage,
            level: 99.60,
            bulge,
        });
    }
    let target = String3d::new("target", vertices).expect("the target is made");
    let strings = vec![edge.clone(), target.clone()];
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-3.0),
        Target::ToString {
            name: "target".into(),
        },
        Side::Left,
        None,
        20.0,
        1.0,
        Some(1.0),
    ))
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    assert!((gap.from - 43.329).abs() <= 0.002, "{gap:?}");
    assert!((gap.to - 56.671).abs() <= 0.002, "{gap:?}");
    // The pieces and the gaps together cover the edge once.
    check_cover(line, 100.0);
}

/// A gap between two chainages that both work, on a curve.
///
/// The road turns to the left on a circle of radius 80 m, and the edge is
/// at offset 8.000 to the right of it, made as one true arc. The grade is
/// 50 % down and the target is the ground: flat at level 99.000, made of
/// triangles in the frame of the road, with the triangles between chainage
/// 47 and 50 taken out.
///
/// The chainages to work at are every 20 m, and the work is done at all
/// of them: the gap is missed without the checking.
#[test]
fn a_gap_between_two_chainages_that_both_work_on_a_curve() {
    let road = Curve {
        from: 0.0,
        to: 120.0,
        radius: 80.0,
        east: E,
        north: N,
        direction: [0.0, 1.0],
    };
    let edge = edge_on_a_curve(&road, "edge", 8.0, 99.76);
    let strings = vec![edge.clone()];
    let ground = curved_ground(&road, 99.000, 47.0, 50.0);
    let target = Target::ToSurface {
        max_distance: 5.0,
    };
    // Without the checking, there is no gap.
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-50.0),
        target.clone(),
        Side::Right,
        Some(&ground),
        20.0,
        1.0,
        None,
    ))
    .unwrap();
    let line = &result.lines[0];
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // With the checking, the gap is found.
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-50.0),
        target,
        Side::Right,
        Some(&ground),
        20.0,
        1.0,
        Some(1.0),
    ))
    .unwrap();
    let line = &result.lines[0];
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    let gap = &line.gaps[0];
    assert!((gap.from - 47.0).abs() <= 0.002, "{gap:?}");
    assert!((gap.to - 50.0).abs() <= 0.002, "{gap:?}");
    // The pieces and the gaps together cover the edge once: the edge runs
    // from chainage 0 to chainage 120.
    check_cover(line, 120.0);
}

/// The line stops short of the end of the start line.
///
/// The road turns to the left on a circle of radius 80 m, and the edge is
/// at offset 8.000, drawn with a point every 0.06 m: two thousand and one
/// points over the 120 m of the road. The chainages to work at are every
/// 20 m and the vertices of the edge, none of them closer together than
/// 0.5 m.
///
/// The last chainage of the start line is at 120.000, and it must be
/// worked at: the line has to end with the edge.
#[test]
fn the_line_stops_short_of_the_end_of_the_start_line() {
    let road = Curve {
        from: 0.0,
        to: 120.0,
        radius: 80.0,
        east: E,
        north: N,
        direction: [0.0, 1.0],
    };
    for offset in [8.0, -8.0] {
        let side = if offset > 0.0 { Side::Right } else { Side::Left };
        let mut vertices = Vec::new();
        for k in 0..=2000 {
            let chainage = k as f64 * 0.06;
            let p = road.at(chainage).expect("the alignment is there");
            vertices.push(Vertex {
                east: p.east + offset * p.direction[1],
                north: p.north - offset * p.direction[0],
                level: 99.76,
                bulge: 0.0,
            });
        }
        let edge = String3d::new("edge", vertices).expect("the edge is made");
        let strings = vec![edge.clone()];
        let result = extend(&job(
            &road,
            &edge,
            &strings,
            Grade::Percent(-3.0),
            Target::Distance { distance: 5.0 },
            side,
            None,
            20.0,
            0.5,
            None,
        ))
        .unwrap();
        let line = &result.lines[0];
        assert!(line.gaps.is_empty(), "{:?}", line.gaps);
        // The last chainage worked is the end of the start line.
        let last = line
            .pieces
            .last()
            .and_then(|piece| piece.points.last())
            .map(|point| point.chainage)
            .expect("there are points");
        assert!(
            (last - 120.0).abs() <= 0.001,
            "the last chainage worked is {last}, not 120.000"
        );
        // The pieces and the gaps together cover the start line once: the
        // length of the start line is the length of the road, 120 m.
        check_cover(line, 120.0);
    }
}
