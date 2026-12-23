//! The edge cases: the last value of a range, the first and the last
//! chainage and row, silly numbers, missing data in the middle, and two
//! separate pieces. Nothing here may panic: every refusal is a clear
//! error in plain words.

use super::test_common as common;

use common::{check_cover, string, Straight, E, N};

use super::{
    extend, section, stations, Direction, Grade, GradePoint, GradeSettings, Job, LinePiece,
    Side, StationSettings, String3d, Target,
};
use ocs_survey::conform::string::Vertex;
use ocs_tin::{Tin, Vector3};

/// Level ground with a hole in it, as a surface.
fn ground_with_a_hole(level: f64) -> Tin {
    let size = 400.0;
    let step = 10.0;
    let n = (size / step) as usize;
    let half = size / 2.0;
    let mut vertices = Vec::new();
    for r in 0..=n {
        for c in 0..=n {
            vertices.push(Vector3::new(
                E - half + step * c as f64,
                N + 55.0 - half + step * r as f64,
                level,
            ));
        }
    }
    let at = |c: usize, r: usize| r * (n + 1) + c;
    let mut triangles = Vec::new();
    let mut drawn = Vec::new();
    for r in 0..n {
        for c in 0..n {
            triangles.push([at(c, r), at(c + 1, r), at(c + 1, r + 1)]);
            triangles.push([at(c, r), at(c + 1, r + 1), at(c, r + 1)]);
            // The hole: the ground is not there between northing 6900035
            // and 6900055.
            let north = N + 55.0 - half + step * r as f64;
            let hole = (N + 35.0..N + 55.0).contains(&north);
            drawn.extend([!hole; 2]);
        }
    }
    Tin {
        vertices,
        triangles,
        drawn,
    }
}

/// The last value of a range is easily lost to the rounding of the
/// machine: 0.6 / 0.2 is 2.9999, and the step of 0.6 is still a step.
#[test]
fn a_range_whose_last_value_is_lost_to_the_rounding() {
    let road = Straight::new(0.0, 10.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.0), (E + 8.0, N + 10.0, 99.0)],
    );
    let list = stations(
        &road,
        &edge,
        std::iter::empty(),
        &StationSettings {
            from: 0.0,
            to: 0.6,
            spacing: Some(0.2),
            smallest_gap: 0.0,
            max_stations: 10000,
            checking_step: None,
        },
    )
    .unwrap();
    let chainages: Vec<f64> = list.iter().map(|s| s.chainage).collect();
    assert_eq!(chainages, vec![0.0, 0.2, 0.4, 0.6]);
    // And with a tenth of a metre.
    let list = stations(
        &road,
        &edge,
        std::iter::empty(),
        &StationSettings {
            from: 0.0,
            to: 1.0,
            spacing: Some(0.1),
            smallest_gap: 0.0,
            max_stations: 10000,
            checking_step: None,
        },
    )
    .unwrap();
    let chainages: Vec<f64> = list.iter().map(|s| s.chainage).collect();
    assert_eq!(chainages.len(), 11);
    for (i, value) in chainages.iter().enumerate() {
        assert!((value - (i as f64 * 0.1)).abs() < 1e-9, "{value}");
    }
}

/// The first and the last chainage, and the first and the last row of the
/// table.
#[test]
fn the_first_and_the_last_chainage_and_row() {
    let road = Straight::new(0.0, 50.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.76), (E + 8.0, N + 50.0, 99.76)],
    );
    let strings = vec![edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 10.0 },
        stations: StationSettings {
            from: 0.0,
            to: 50.0,
            spacing: Some(25.0),
            smallest_gap: 1.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: None,
        side: Side::Right,
        left_name: None,
        right_name: Some("edge extended".to_string()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 50.0);
    assert_eq!(line.pieces[0].points.len(), 3);
    assert!((line.pieces[0].points[0].chainage - 0.0).abs() < 1e-9);
    assert!((line.pieces[0].points[2].chainage - 50.0).abs() < 1e-9);
    let text = super::table(&result, 3);
    let rows: Vec<&str> = text.split("\r\n").filter(|l| !l.is_empty()).collect();
    assert_eq!(rows.len(), 4);
    assert!(rows[1].starts_with("0.000,"), "{}", rows[1]);
    assert!(rows[3].starts_with("50.000,"), "{}", rows[3]);
}

/// Silly numbers are refused in plain words, and nothing panics.
#[test]
fn silly_numbers_are_refused_in_plain_words() {
    let road = Straight::new(0.0, 100.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)],
    );
    // A string with no vertices, and with one.
    for vertices in [
        vec![],
        vec![Vertex {
            east: E,
            north: N,
            level: 99.0,
            bulge: 0.0,
        }],
    ] {
        let error = String3d::new("odd", vertices).unwrap_err();
        assert!(error.message().contains("vertices"), "{error}");
    }
    // A vertex that is not a number.
    for odd in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let error = String3d::new(
            "odd",
            vec![
                Vertex {
                    east: odd,
                    north: N,
                    level: 99.0,
                    bulge: 0.0,
                },
                Vertex {
                    east: E,
                    north: N + 1.0,
                    level: 99.0,
                    bulge: 0.0,
                },
            ],
        )
        .unwrap_err();
        assert!(error.message().contains("numbers"), "{error}");
    }
    // A range that runs backwards, and one that is not a number.
    for (from, to) in [(100.0, 0.0), (f64::NAN, 10.0), (0.0, f64::INFINITY)] {
        let error = stations(
            &road,
            &edge,
            std::iter::empty(),
            &StationSettings {
                from,
                to,
                spacing: Some(20.0),
                smallest_gap: 1.0,
                max_stations: 10000,
                checking_step: None,
            },
        )
        .unwrap_err();
        assert!(!error.message().is_empty(), "{error}");
    }
    // A spacing of zero, and one so small that the count of the chainages
    // is checked before any of them is made.
    for spacing in [0.0, -1.0, 1e-15] {
        let error = stations(
            &road,
            &edge,
            std::iter::empty(),
            &StationSettings {
                from: 0.0,
                to: 100.0,
                spacing: Some(spacing),
                smallest_gap: 0.0,
                max_stations: 10000,
                checking_step: None,
            },
        )
        .unwrap_err();
        assert!(!error.message().is_empty(), "{error}");
    }
    // A grade that is not a number.
    let strings = vec![edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(f64::NAN),
        target: Target::Distance { distance: 10.0 },
        stations: StationSettings {
            from: 0.0,
            to: 100.0,
            spacing: Some(20.0),
            smallest_gap: 1.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: None,
        side: Side::Right,
        left_name: None,
        right_name: Some("edge extended".to_string()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let result = extend(&job);
    assert!(result.is_err(), "{result:?}");
    // A distance that is not a number, and one that is backwards.
    for distance in [f64::NAN, -1.0, f64::INFINITY] {
        let job = Job {
            grade: Grade::Percent(-3.0),
            target: Target::Distance { distance },
            ..job_of(&road, &edge, &strings)
        };
        let result = extend(&job);
        assert!(result.is_err(), "{distance} gave {result:?}");
    }
    // Two strings with the same name would make the section ambiguous.
    let twin = string(
        "edge",
        &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)],
    );
    let job = Job {
        strings: &[edge.clone(), twin],
        ..job_of(&road, &edge, &strings)
    };
    let error = extend(&job).unwrap_err();
    assert!(error.message().contains("two strings"), "{error}");
    // A chainage outside the alignment.
    let error = section(&road, &strings, 200.0, None).unwrap_err();
    assert!(error.message().contains("no alignment"), "{error}");
}

/// The job used by the tests above.
fn job_of<'a>(
    road: &'a Straight,
    edge: &'a String3d,
    strings: &'a [String3d],
) -> Job<'a> {
    Job {
        alignment: road,
        start: edge,
        strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 10.0 },
        stations: StationSettings {
            from: 0.0,
            to: 100.0,
            spacing: Some(20.0),
            smallest_gap: 1.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: None,
        side: Side::Right,
        left_name: None,
        right_name: Some("edge extended".to_string()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    }
}

/// The most chainages the setting may give is typed by the user: a
/// silly spacing is refused in plain words, and the setting says how many
/// are allowed.
#[test]
fn too_many_chainages_are_refused_in_plain_words() {
    let road = Straight::new(0.0, 100.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)],
    );
    // Every ten metres over a hundred metres: eleven chainages, and the
    // setting allows ten.
    let error = stations(
        &road,
        &edge,
        std::iter::empty(),
        &StationSettings {
            from: 0.0,
            to: 100.0,
            spacing: Some(10.0),
            smallest_gap: 1.0,
            max_stations: 10,
            checking_step: None,
        },
    )
    .unwrap_err();
    assert!(error.message().contains("too many chainages"), "{error}");
    assert!(error.message().contains("10"), "{error}");
    // And with the limit raised the same setting works.
    let list = stations(
        &road,
        &edge,
        std::iter::empty(),
        &StationSettings {
            from: 0.0,
            to: 100.0,
            spacing: Some(10.0),
            smallest_gap: 1.0,
            max_stations: 100,
            checking_step: None,
        },
    )
    .unwrap();
    assert_eq!(list.len(), 11);
}

/// Missing data in the middle: the ground has a hole in it, so the grade
/// does not meet the ground there. The line comes in two pieces, and the
/// gap between them is listed.
#[test]
fn missing_data_in_the_middle() {
    let road = Straight::new(0.0, 100.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)],
    );
    let strings = vec![edge.clone()];
    let ground = ground_with_a_hole(90.0);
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
            to: 100.0,
            spacing: Some(10.0),
            smallest_gap: 1.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: Some(&ground),
        side: Side::Right,
        left_name: None,
        right_name: Some("edge extended".to_string()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    // The chainages over the hole are missing: the hole is between
    // northing 6900035 and 6900055.
    let chainages: Vec<f64> = line
        .pieces
        .iter()
        .flat_map(|piece| piece.points.iter())
        .map(|p| p.chainage)
        .collect();
    assert!(!chainages.contains(&40.0), "{chainages:?}");
    assert!(!chainages.contains(&50.0), "{chainages:?}");
    assert!(chainages.contains(&30.0), "{chainages:?}");
    assert!(chainages.contains(&60.0), "{chainages:?}");

    // One gap, in the middle, and the line comes in two pieces. The
    // place where the ground is missing is found: the hole is between
    // northing 6900035 and 6900055.
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
    assert_eq!(line.gaps.len(), 1, "gaps {:?} chainages {chainages:?}", line.gaps);
    let gap = &line.gaps[0];
    assert!((gap.from - 35.0).abs() <= 0.001, "{gap:?}");
    assert!((gap.to - 55.0).abs() <= 0.001, "{gap:?}");
    assert!(gap.reason.contains("ground"), "{gap:?}");
    // The line stops where the ground stops and starts again where the
    // ground comes back.
    assert!(chainages.contains(&35.0), "{chainages:?}");
    assert!(chainages.contains(&55.0), "{chainages:?}");
    let before = chainages.iter().filter(|c| **c < gap.from).count();
    let after = chainages.iter().filter(|c| **c > gap.to).count();
    assert!(before > 0 && after > 0, "{chainages:?}");
}

/// A string that crosses the section line more than once: the crossing
/// nearest the one used at the chainage before is used, and the crossings
/// are counted.
#[test]
fn a_string_that_crosses_more_than_once() {
    let road = Straight::new(0.0, 100.0);
    // The start line runs north to chainage 100 and then back south to 40,
    // so from chainage 40 on the section meets it twice.
    let edge = string(
        "edge",
        &[
            (E + 8.0, N, 99.76),
            (E + 8.0, N + 100.0, 99.76),
            (E + 8.0, N + 40.0, 99.76),
        ],
    );
    let strings = vec![edge.clone()];
    let first = section(&road, &strings, 30.0, None).unwrap();
    let at_thirty = first.find("edge").unwrap();
    assert_eq!(at_thirty.crossings, 1);
    let second = section(&road, &strings, 60.0, Some(&first)).unwrap();
    let at_sixty = second.find("edge").unwrap();
    assert_eq!(at_sixty.crossings, 2);
    // The crossing used is the one on the same part of the string as the
    // one used at chainage 30: the first piece, the way out.
    assert!((at_sixty.crossing.unwrap().along - 60.0).abs() < 1e-9, "{at_sixty:?}");
    assert_eq!(at_sixty.missing, None);
}

/// The new line crossing itself is found and reported with the chainage,
/// and the folded triangles are left out.
///
/// The points below make the new line cross itself: the first piece runs
/// from (0, 0) to (10, 10) and the third from (0, 10) to (10, 0), and
/// they cross at (5, 5), half way along the first piece, which is at
/// chainage 0.5.
#[test]
fn a_new_line_that_crosses_itself() {
    let point = |chainage: f64, east: f64, north: f64| GradePoint {
        chainage,
        side: Side::Right,
        start_east: east,
        start_north: north - 20.0,
        start_offset: 0.0,
        start_level: 0.0,
        grade: 0.0,
        east,
        north,
        new_offset: 0.0,
        new_level: 0.0,
        difference: None,
        direction: [1.0, 0.0],
    };
    let points = vec![
        point(0.0, 0.0, 0.0),
        point(1.0, 10.0, 10.0),
        point(2.0, 0.0, 10.0),
        point(3.0, 10.0, 0.0),
    ];
    let band = super::strip(&[LinePiece { points }]);
    assert_eq!(band.folds.len(), 1, "{:?}", band.folds);
    let fold = band.folds[0];
    assert!((fold.chainage - 0.5).abs() < 1e-9, "{fold:?}");
    assert!((fold.east - 5.0).abs() < 1e-9, "{fold:?}");
    assert!((fold.north - 5.0).abs() < 1e-9, "{fold:?}");
    // The folded triangles are left out.
    assert!(band.triangles.is_empty(), "{:?}", band.triangles);
}
