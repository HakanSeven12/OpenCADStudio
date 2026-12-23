//! The second review by the senior engineer: more than one gap between
//! two chainages, and the first chainage near a dense vertex.
//!
//! The road runs from E 500000, N 6900000. Every answer is worked out by
//! hand and written down here.

use super::test_common as common;

use common::{check_cover, string, Curve, Rng, Straight};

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

/// The ground: flat at the level given, made of one-metre triangles, with
/// the bands of triangles between the chainages given taken out.
///
/// The ground is on the right of the road or on the left of it, so that
/// the work on either side finds ground of the same shape.
fn ground_with_holes(level: f64, side: Side, holes: &[(f64, f64)]) -> Tin {
    let columns = 16usize;
    let rows = 110usize;
    let first_east = match side {
        Side::Left => E - 20.0,
        _ => E + 4.0,
    };
    let mut vertices = Vec::new();
    for r in 0..=rows {
        for c in 0..=columns {
            vertices.push(Vector3::new(
                first_east + c as f64,
                N - 5.0 + r as f64,
                level,
            ));
        }
    }
    let at = |c: usize, r: usize| r * (columns + 1) + c;
    let mut triangles = Vec::new();
    let mut drawn = Vec::new();
    for r in 0..rows {
        // The band of triangles of the chainage is taken out: the row of
        // one metre that starts at the chainage.
        let chainage = N - 5.0 + r as f64 - N;
        let hole = holes.iter().any(|(from, to)| chainage >= *from && chainage < *to);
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

/// The edge of the design: at the offset given, at the level given.
fn edge_at(offset: f64, level: f64, from: f64, to: f64) -> String3d {
    string(
        "edge",
        &[
            (E + offset, N + from, level),
            (E + offset, N + to, level),
        ],
    )
}

/// The holes in the ground: a chainage from and a chainage to.
type Holes = Vec<(f64, f64)>;

/// A case of the table: the holes in the ground, and the gaps that are
/// right.
type Case = (Holes, Holes);

/// The cases of the table: the holes in the ground, and the gaps that are
/// right.
fn cases() -> Vec<Case> {
    vec![
        (
            vec![(43.0, 45.0), (50.0, 53.0)],
            vec![(43.0, 45.0), (50.0, 53.0)],
        ),
        (
            vec![(22.0, 24.0), (26.0, 28.0), (30.0, 32.0), (35.0, 38.0)],
            vec![(22.0, 24.0), (26.0, 28.0), (30.0, 32.0), (35.0, 38.0)],
        ),
        (
            vec![(38.0, 43.0), (45.0, 48.0)],
            vec![(38.0, 43.0), (45.0, 48.0)],
        ),
        (
            vec![(0.0, 3.0), (5.0, 7.0), (97.0, 100.0)],
            vec![(0.0, 3.0), (5.0, 7.0), (97.0, 100.0)],
        ),
    ]
}

/// More than one gap between two chainages is lost.
///
/// The road is straight, the edge is at offset 8.000 and level 99.76, and
/// the grade is 50 % down. The target is the ground: flat at level 99.000,
/// made of one-metre triangles, with the bands of triangles between the
/// chainages given taken out. The work cannot be done where the ground
/// is not there.
///
/// The chainages to work at are every 20 m and the checking step is 1 m,
/// so that the work is tried at every whole metre of the road.
#[test]
fn more_than_one_gap_between_two_chainages() {
    let road = Straight::new(0.0, 100.0);
    for (holes, right) in cases() {
        for side in [Side::Left, Side::Right] {
            let offset = if side == Side::Left { -8.0 } else { 8.0 };
            let edge = edge_at(offset, 99.76, 0.0, 100.0);
            let strings = vec![edge.clone()];
            let ground = ground_with_holes(99.000, side, &holes);
            let result = extend(&job(
                &road,
                &edge,
                &strings,
                Grade::Percent(-50.0),
                Target::ToSurface {
                    max_distance: 5.0,
                },
                side,
                Some(&ground),
                20.0,
                1.0,
                Some(1.0),
            ))
            .unwrap();
            let line = &result.lines[0];
            assert_eq!(
                line.gaps.len(),
                right.len(),
                "the holes {holes:?} on the {side:?}: {:?}",
                line.gaps
            );
            for (gap, (from, to)) in line.gaps.iter().zip(right.iter()) {
                assert!(
                    (gap.from - from).abs() <= 0.002,
                    "the hole {holes:?} on the {side:?}: {gap:?}"
                );
                assert!(
                    (gap.to - to).abs() <= 0.002,
                    "the hole {holes:?} on the {side:?}: {gap:?}"
                );
            }
            // The pieces and the gaps together cover the edge once.
            check_cover(line, 100.0);
        }
    }
}

/// More than one gap between two chainages is lost, with made-up holes.
///
/// The holes are at least two metres wide and at least two metres apart,
/// so that each of them is a gap of its own. The right gaps are known
/// before the work is done: each hole is one gap, and the ends of it are
/// the chainages of the hole.
#[test]
fn many_made_up_jobs_with_holes() {
    let road = Straight::new(0.0, 60.0);
    let mut rng = Rng::new(20_260_822);
    for k in 0..500 {
        let mut holes: Vec<(f64, f64)> = Vec::new();
        let mut from = 1.0 + rng.between(0.0, 3.0).floor();
        while from < 50.0 {
            let to = from + 2.0 + rng.between(0.0, 3.0).floor();
            if to > 60.0 {
                break;
            }
            holes.push((from, to));
            // The next hole is at least two metres away.
            from = to + 2.0 + rng.between(0.0, 3.0).floor();
        }
        if holes.is_empty() {
            continue;
        }
        let side = if k % 2 == 0 { Side::Left } else { Side::Right };
        let offset = if side == Side::Left { -8.0 } else { 8.0 };
        let edge = edge_at(offset, 99.76, 0.0, 60.0);
        let strings = vec![edge.clone()];
        let ground = ground_with_holes(99.000, side, &holes);
        let result = extend(&job(
            &road,
            &edge,
            &strings,
            Grade::Percent(-50.0),
            Target::ToSurface {
                max_distance: 5.0,
            },
            side,
            Some(&ground),
            20.0,
            1.0,
            Some(1.0),
        ))
        .unwrap();
        let line = &result.lines[0];
        assert_eq!(
            line.gaps.len(),
            holes.len(),
            "the job {k} with the holes {holes:?}: {:?}",
            line.gaps
        );
        for (gap, (from, to)) in line.gaps.iter().zip(holes.iter()) {
            assert!(
                (gap.from - from).abs() <= 0.002,
                "the job {k} with the holes {holes:?}: {gap:?}"
            );
            assert!(
                (gap.to - to).abs() <= 0.002,
                "the job {k} with the holes {holes:?}: {gap:?}"
            );
        }
        // The pieces and the gaps together cover the edge once.
        check_cover(line, 60.0);
    }
}

/// The edge on a curve, as true arcs: every piece is an arc of the offset
/// curve, so that the edge is the same curve all the way and not a
/// straight piece that sits a little inside it.
fn edge_as_true_arcs(road: &Curve, offset: f64, from: f64, to: f64, pieces: usize) -> String3d {
    let radius = road.radius + offset;
    let mut points = Vec::new();
    for k in 0..=pieces {
        let chainage = from + (to - from) * k as f64 / pieces as f64;
        let p = road.at(chainage).expect("the alignment is there");
        points.push([
            p.east + offset * p.direction[1],
            p.north - offset * p.direction[0],
        ]);
    }
    let mut vertices = Vec::new();
    for (k, point) in points.iter().enumerate() {
        let next = points.get(k + 1).copied().unwrap_or(*point);
        let chord = (next[0] - point[0]).hypot(next[1] - point[1]);
        // The bulge that makes the piece an arc of the offset curve.
        let bulge = if k + 1 == points.len() {
            0.0
        } else {
            let angle = 2.0 * (chord / (2.0 * radius.abs())).asin();
            (angle / 4.0).tan()
        };
        vertices.push(Vertex {
            east: point[0],
            north: point[1],
            level: 99.76,
            bulge,
        });
    }
    String3d::new("edge", vertices).expect("the edge is made")
}

/// The first chainage near a dense vertex.
///
/// The road turns to the left on a circle of radius 80 m, and the edge is
/// at offset 8.000, made as true arcs from chainage 3.137 to chainage
/// 111.713 in 1733 pieces. The chainages to work at are every 20 m and
/// the vertices of the edge, none of them closer together than 0.5 m.
///
/// The line has to start at the start of the edge and end at its end, and
/// no two of its points may be closer together than the smallest gap, the
/// ends of the gaps excepted.
#[test]
fn the_first_chainage_near_a_dense_vertex() {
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
        let edge = edge_as_true_arcs(&road, offset, 3.137, 111.713, 1733);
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
        // The line starts at the start of the edge and ends at its end.
        let first = line
            .pieces
            .first()
            .and_then(|piece| piece.points.first())
            .expect("there are points");
        let last = line
            .pieces
            .last()
            .and_then(|piece| piece.points.last())
            .expect("there are points");
        assert!(
            (first.chainage - 3.137).abs() <= 0.0001,
            "the line on the {side:?} starts at {}, not 3.137",
            first.chainage
        );
        assert!(
            (last.chainage - 111.713).abs() <= 0.0001,
            "the line on the {side:?} ends at {}, not 111.713",
            last.chainage
        );
        // No two of the points are on top of each other, and none of them
        // are closer together than the smallest gap, the ends of the gaps
        // excepted.
        let points: Vec<f64> = line
            .pieces
            .iter()
            .flat_map(|piece| piece.points.iter())
            .map(|point| point.chainage)
            .collect();
        for pair in points.windows(2) {
            let apart = pair[1] - pair[0];
            if apart >= 0.5 - 0.0001 {
                continue;
            }
            let ends: Vec<f64> = line
                .gaps
                .iter()
                .flat_map(|gap| [gap.from, gap.to])
                .collect();
            let a_gap_end = ends
                .iter()
                .any(|end| (end - pair[0]).abs() < 0.002 || (end - pair[1]).abs() < 0.002);
            assert!(
                a_gap_end,
                "the line on the {side:?} has two points {apart} m apart: {pair:?}"
            );
        }
        // The pieces and the gaps together cover the edge once.
        check_cover(line, 111.713 - 3.137);
    }
}

/// The start line is shorter than the smallest gap: both of its ends
/// are worked at.
///
/// The road is straight and the edge is only 0.2 m long, from chainage
/// 10.000 to chainage 10.200, and the smallest gap between the chainages
/// to work at is 0.5 m. The work is measured along the edge, so it has
/// to start and end with it: both of its ends are worked at, even though
/// they are closer together than the smallest gap.
#[test]
fn a_start_line_shorter_than_the_smallest_gap() {
    let road = Straight::new(0.0, 100.0);
    let edge = edge_at(8.0, 99.76, 10.0, 10.2);
    let strings = vec![edge.clone()];
    let result = extend(&job(
        &road,
        &edge,
        &strings,
        Grade::Percent(-3.0),
        Target::Distance { distance: 5.0 },
        Side::Right,
        None,
        20.0,
        0.5,
        None,
    ))
    .unwrap();
    let line = &result.lines[0];
    let first = line
        .pieces
        .first()
        .and_then(|piece| piece.points.first())
        .expect("there are points");
    let last = line
        .pieces
        .last()
        .and_then(|piece| piece.points.last())
        .expect("there are points");
    assert!(
        (first.chainage - 10.0).abs() <= 0.0001,
        "the line starts at {}, not 10.000",
        first.chainage
    );
    assert!(
        (last.chainage - 10.2).abs() <= 0.0001,
        "the line ends at {}, not 10.200",
        last.chainage
    );
    // The pieces and the gaps together cover the edge once.
    check_cover(line, 0.2);
}

/// The line starts at the start of the start string and ends at its end.
///
/// The start chainages and the end chainages are made up, on a straight
/// road and on a curve, on the left and on the right. The edge is made of
/// true arcs on the curve, so that it is the same curve all the way.
#[test]
fn many_made_up_start_and_end_chainages() {
    let mut rng = Rng::new(20_260_823);
    let straight = Straight::new(0.0, 120.0);
    for k in 0..500 {
        let curved = k % 2 == 0;
        let side = if k % 4 < 2 { Side::Left } else { Side::Right };
        let offset = if side == Side::Left { -8.0 } else { 8.0 };
        let road = Curve {
            from: 0.0,
            to: 120.0,
            radius: 80.0,
            east: E,
            north: N,
            direction: [0.0, 1.0],
        };
        let from = rng.between(0.0, 30.0);
        // Every fourth job has a start line shorter than the smallest
        // gap of half a metre: both of its ends are worked at then.
        let short = k % 4 == 3;
        let to = if short {
            from + 0.05 + rng.between(0.0, 0.4)
        } else {
            from + 1.0 + rng.between(0.0, 60.0)
        };
        let pieces = if short {
            1
        } else {
            1 + rng.between(0.0, 40.0).floor() as usize
        };
        let edge = if curved {
            edge_as_true_arcs(&road, offset, from, to, pieces)
        } else {
            let mut vertices = Vec::new();
            for piece in 0..=pieces {
                let chainage = from + (to - from) * piece as f64 / pieces as f64;
                let p = straight.at(chainage).expect("the alignment is there");
                vertices.push(Vertex {
                    east: p.east + offset * p.direction[1],
                    north: p.north - offset * p.direction[0],
                    level: 99.76,
                    bulge: 0.0,
                });
            }
            String3d::new("edge", vertices).expect("the edge is made")
        };
        let strings = vec![edge.clone()];
        let alignment: &dyn Alignment = if curved { &road } else { &straight };
        let result = extend(&job(
            alignment,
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
        let first = line
            .pieces
            .first()
            .and_then(|piece| piece.points.first())
            .expect("there are points");
        let last = line
            .pieces
            .last()
            .and_then(|piece| piece.points.last())
            .expect("there are points");
        assert!(
            (first.chainage - from).abs() <= 0.0001,
            "the job {k} on the {side:?} starts at {}, not {from}",
            first.chainage
        );
        assert!(
            (last.chainage - to).abs() <= 0.0001,
            "the job {k} on the {side:?} ends at {}, not {to}",
            last.chainage
        );
    }
}

/// The target of the case: at offset 10.000, with its vertices at
/// chainage 0, 41, 59 and 100, all at level 99.60. Between 41 and 59 it
/// is an arc towards the road with a rise of 4.000: the bulge of an arc
/// with a rise of 4.000 over a chord of 18.000 is 4.000 / 18.000.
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

/// How far the straight line between two chainages is from the true place,
/// next to a gap.
///
/// The road is straight, the edge is at offset 8.000 and level 99.76, and
/// the grade is 3 % down. The target is the string at offset 10.000 that
/// comes towards the road between chainage 41 and 59: the arc has its
/// centre at offset 18.125 and its radius at 12.125, so it is at offset
/// 8.000 at chainage 50 - sqrt(12.125^2 - 10.125^2) = 43.329 and at
/// 56.671. Inside that the target is behind the start of the grade and
/// the work cannot be done, so the gap is from 43.329 to 56.671.
///
/// The try at chainage 42 is next to that gap. The piece of the line it
/// is on runs from the point at chainage 41 to the end of the gap at
/// 43.329, and that is the straight line the distance is measured to.
/// The true place of the work at 42 is at offset 18.125 -
/// sqrt(12.125^2 - 8^2) = 9.013, and the straight line between the two
/// points is at 9.141 along the chainage: the distance from the point to
/// the straight piece is 0.097 m.
///
/// In level: the work at 42 is at 99.760 - 0.030 = 99.730, where the
/// straight line between the level at 41 (99.700) and the level at 43.329
/// (99.760) is at 99.726: the difference is 0.004 m.
///
/// Every other try is on the straight part of the road, where the work is
/// on a straight line, and the distance there is nothing.
#[test]
fn how_far_the_straight_line_is_from_the_true_place_next_to_a_gap() {
    let road = Straight::new(0.0, 100.0);
    let edge = edge_at(8.0, 99.76, 0.0, 100.0);
    let target = target_string(4.0);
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
    // The gap is found, and it is the one the case gives.
    assert_eq!(line.gaps.len(), 1, "{:?}", line.gaps);
    assert!((line.gaps[0].from - 43.329).abs() <= 0.002, "{:?}", line.gaps);
    assert!((line.gaps[0].to - 56.671).abs() <= 0.002, "{:?}", line.gaps);
    // The distance from the true place is measured next to the gap.
    let deviation = line.deviation;
    assert!((deviation.plan - 0.097).abs() <= 0.001, "{deviation:?}");
    assert!((deviation.plan_at - 42.0).abs() <= 0.001, "{deviation:?}");
    assert!((deviation.level - 0.0038).abs() <= 0.0005, "{deviation:?}");
    assert!((deviation.level_at - 42.0).abs() <= 0.001, "{deviation:?}");
    // The pieces and the gaps together cover the edge once.
    check_cover(line, 100.0);
}
