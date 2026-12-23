//! The second check: the same answers worked out in a different way, with
//! made-up data. Each test says the largest difference it found.

use super::test_common as common;

use common::{check_cover, flat, string, Rng, Straight, E, N};

use super::{
    batter, extend, grade_at, section, stations, strip, Direction, Grade, GradeSettings, Job,
    Side, StationSettings, String3d, Target,
};
use ocs_survey::conform::string::{DesignString, Vertex};
use ocs_tin::Batter;

/// The section of made-up strings, worked out by finding where the string
/// reaches the northing of the section, instead of by meeting the two
/// lines.
#[test]
fn the_section_of_made_up_data() {
    let road = Straight::new(-100.0, 1000.0);
    let mut rng = Rng::new(20241221);
    let mut largest: f64 = 0.0;
    let mut counted = 0;
    for _ in 0..400 {
        let east = E + rng.between(-50.0, 50.0);
        let north = N + rng.between(-50.0, 250.0);
        let angle = rng.between(-1.2, 1.2);
        let length = rng.between(20.0, 200.0);
        let level = rng.between(90.0, 110.0);
        let end_east = east + angle.sin() * length;
        let end_north = north + angle.cos() * length;
        let made_up = string(
            "made up",
            &[(east, north, level), (end_east, end_north, level)],
        );
        let chainage = rng.between(-50.0, 250.0);
        let sec = section(&road, &[made_up], chainage, None).unwrap();
        let Some(crossing) = sec.find("made up").unwrap().crossing else {
            continue;
        };
        // The section line is the line of northing N + chainage, so the
        // meeting is where the string reaches that northing.
        let t = (N + chainage - north) / (end_north - north);
        let expected = (east + t * (end_east - east)) - E;
        largest = largest.max((crossing.parameter - expected).abs());
        largest = largest.max((crossing.level - level).abs());
        counted += 1;
    }
    assert!(counted > 50, "only {counted} sections were checked");
    assert!(largest < 1e-9, "the largest difference was {largest}");
}

/// The grade between two strings, with the grade built into the strings.
#[test]
fn the_grade_of_made_up_data() {
    let road = Straight::new(0.0, 100.0);
    let mut rng = Rng::new(7);
    let mut largest: f64 = 0.0;
    for _ in 0..200 {
        let inner = rng.between(1.0, 20.0);
        let outer = inner + rng.between(1.0, 20.0);
        let grade = rng.between(-8.0, 8.0);
        let base = rng.between(90.0, 110.0);
        let outer_level = base + grade / 100.0 * (outer - inner);
        let one = string(
            "one",
            &[
                (E + inner, N, base),
                (E + inner, N + 100.0, base),
            ],
        );
        let two = string(
            "two",
            &[
                (E + outer, N, outer_level),
                (E + outer, N + 100.0, outer_level),
            ],
        );
        let sec = section(&road, &[one, two], rng.between(0.0, 100.0), None).unwrap();
        let got = grade_at(
            &sec,
            &Grade::Between {
                a: "one".to_string(),
                b: "two".to_string(),
            },
            &GradeSettings {
                min_offset_gap: 0.01,
            },
            Side::Right,
        )
        .unwrap();
        largest = largest.max((got - grade).abs());
    }
    assert!(largest < 1e-9, "the largest difference was {largest}");
}

/// The work on made-up data: the distance from the start line and the
/// level of the new line, measured from the points themselves.
#[test]
fn the_work_of_made_up_data() {
    let road = Straight::new(0.0, 200.0);
    let mut rng = Rng::new(99);
    let mut largest: f64 = 0.0;
    for _ in 0..100 {
        let offset = rng.between(1.0, 20.0);
        let level = rng.between(90.0, 110.0);
        let grade = rng.between(-10.0, 10.0);
        let distance = rng.between(0.5, 30.0);
        let edge = string(
            "edge",
            &[
                (E + offset, N, level),
                (E + offset, N + 200.0, level),
            ],
        );
        let strings = vec![edge.clone()];
        let job = Job {
            alignment: &road,
            start: &edge,
            strings: &strings,
            grade: Grade::Percent(grade),
            target: Target::Distance { distance },
            stations: StationSettings {
                from: 0.0,
                to: 200.0,
                spacing: Some(50.0),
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
        // The pieces and the gaps together cover the design edge once.
        check_cover(&result.lines[0], 200.0);
        for point in &result.lines[0].pieces[0].points {
            let away = ((point.east - point.start_east).powi(2)
                + (point.north - point.start_north).powi(2))
            .sqrt();
            largest = largest.max((away - distance).abs());
            let expected = point.start_level + grade / 100.0 * distance;
            largest = largest.max((point.new_level - expected).abs());
        }
    }
    assert!(largest < 1e-9, "the largest difference was {largest}");
}

/// The chainages to work at, worked out by counting the steps.
#[test]
fn the_chainages_of_made_up_data() {
    let road = Straight::new(0.0, 1000.0);
    let edge = string(
        "edge",
        &[(E + 8.0, N, 99.0), (E + 8.0, N + 1000.0, 99.0)],
    );
    let mut rng = Rng::new(1234);
    let mut largest: f64 = 0.0;
    for _ in 0..200 {
        let from = rng.between(0.0, 500.0);
        let to = from + rng.between(1.0, 500.0);
        let spacing = rng.between(0.5, 50.0);
        let list = stations(
            &road,
            &edge,
            std::iter::empty(),
            &StationSettings {
                from,
                to,
                spacing: Some(spacing),
                smallest_gap: 0.0,
                max_stations: 10000,
                checking_step: None,
            },
        )
        .unwrap();
        let first = (from / spacing).ceil() as i64;
        let last = (to / spacing).floor() as i64;
        let mut expected: Vec<f64> = (first..=last).map(|k| k as f64 * spacing).collect();
        expected.push(from);
        expected.push(to);
        expected.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        // The same chainage is only worked at once.
        let mut single: Vec<f64> = Vec::new();
        for value in expected {
            match single.last() {
                Some(last) if (last - value).abs() < 1e-9 => {}
                _ => single.push(value),
            }
        }
        assert_eq!(list.len(), single.len(), "{from} to {to} every {spacing}");
        for (got, want) in list.iter().zip(single) {
            largest = largest.max((got.chainage - want).abs());
        }
    }
    assert!(largest < 1e-9, "the largest difference was {largest}");
}

/// The strip of made-up data: the area of the triangles against the area
/// of the band, worked out with the shoelace formula on its boundary.
#[test]
fn the_strip_of_made_up_data() {
    let road = Straight::new(0.0, 200.0);
    let mut rng = Rng::new(555);
    let mut largest: f64 = 0.0;
    for _ in 0..50 {
        let offset = rng.between(1.0, 20.0);
        let level = rng.between(90.0, 110.0);
        let grade = rng.between(-10.0, 10.0);
        let distance = rng.between(0.5, 30.0);
        let edge = string(
            "edge",
            &[
                (E + offset, N, level),
                (E + offset, N + 200.0, level),
            ],
        );
        let strings = vec![edge.clone()];
        let job = Job {
            alignment: &road,
            start: &edge,
            strings: &strings,
            grade: Grade::Percent(grade),
            target: Target::Distance { distance },
            stations: StationSettings {
                from: 0.0,
                to: 200.0,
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
        let result = extend(&job).unwrap();
        // The pieces and the gaps together cover the design edge once.
        check_cover(&result.lines[0], 200.0);
        let points = &result.lines[0].pieces[0].points;
        let band = strip(&result.lines[0].pieces);
        let mut area = 0.0;
        for triangle in &band.triangles {
            let [a, b, c] = triangle.corners;
            let up = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            assert!(up > 0.0, "{triangle:?}");
            area += up / 2.0;
        }
        // The boundary of the band: the start line and back along the new
        // line.
        let mut boundary: Vec<[f64; 2]> = points
            .iter()
            .map(|p| [p.start_east, p.start_north])
            .collect();
        boundary.extend(
            points
                .iter()
                .rev()
                .map(|p| [p.east, p.north]),
        );
        // The shoelace formula, with the first corner of the boundary
        // as the origin: the drawing is a long way from the origin and
        // the rounding of the machine would otherwise show.
        let origin = boundary[0];
        let mut twice = 0.0;
        for (i, a) in boundary.iter().enumerate() {
            let b = boundary[(i + 1) % boundary.len()];
            twice += (a[0] - origin[0]) * (b[1] - origin[1])
                - (b[0] - origin[0]) * (a[1] - origin[1]);
        }
        largest = largest.max((area - twice.abs() / 2.0).abs());
    }
    assert!(largest < 1e-6, "the largest difference was {largest}");
}

/// The batter of made-up data: the daylight on flat ground, worked out
/// from the level of the line and the level of the ground.
#[test]
fn the_batter_of_made_up_data() {
    let road = Straight::new(0.0, 100.0);
    let mut rng = Rng::new(31337);
    let mut largest: f64 = 0.0;
    for _ in 0..50 {
        let offset = rng.between(1.0, 20.0);
        let level = rng.between(95.0, 110.0);
        let ground = rng.between(85.0, 92.0);
        let grade = rng.between(-10.0, 10.0);
        let distance = rng.between(0.5, 30.0);
        let edge = string(
            "edge",
            &[(E + offset, N, level), (E + offset, N + 100.0, level)],
        );
        let strings = vec![edge.clone()];
        let job = Job {
            alignment: &road,
            start: &edge,
            strings: &strings,
            grade: Grade::Percent(grade),
            target: Target::Distance { distance },
            stations: StationSettings {
                from: 0.0,
                to: 100.0,
                spacing: Some(50.0),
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
        // The pieces and the gaps together cover the design edge once.
        check_cover(&result.lines[0], 100.0);
        let surface = flat(E, N + 50.0, 400.0, 20.0, ground);
        let battered = batter(
            &result.lines[0].pieces,
            &surface,
            &Batter {
                cut_grade: 0.5,
                fill_grade: 0.25,
                max_distance: 300.0,
            },
        )
        .unwrap();
        assert!(battered.gaps.is_empty(), "{:?}", battered.gaps);
        for (point, line) in battered
            .pieces[0]
            .points
            .iter()
            .zip(&result.lines[0].pieces[0].points)
        {
            // The line is above the ground, so the batter is in fill and
            // runs out (the line - the ground) / the slope.
            let expected = (line.new_level - ground) / 0.25;
            largest = largest.max((point.distance - expected).abs());
            largest = largest.max((point.level - ground).abs());
        }
    }
    assert!(largest < 1e-6, "the largest difference was {largest}");
}

/// The arcs of a string are the program's own arcs: the plan of a string
/// with a bulge is checked against the plan of the same string made by the
/// program's own code.
#[test]
fn the_arcs_are_the_programs_own() {
    let vertices = vec![
        Vertex {
            east: E,
            north: N,
            level: 100.0,
            bulge: 0.0,
        },
        Vertex {
            east: E + 100.0,
            north: N,
            level: 101.0,
            bulge: 0.25,
        },
    ];
    let theirs = DesignString::new(&vertices, false).expect("the string is made");
    let mine = String3d::new("arc", vertices).expect("the string is made");
    assert!((mine.length() - theirs.length()).abs() < 1e-9);
    let mut largest: f64 = 0.0;
    for step in 0..=200 {
        let along = mine.length() * step as f64 / 200.0;
        let ours = mine.at(along).expect("there is a point there");
        let (point, direction) = theirs.at(along);
        largest = largest.max((ours.east - point[0]).abs());
        largest = largest.max((ours.north - point[1]).abs());
        largest = largest.max((ours.direction[0] - direction[0]).abs());
        largest = largest.max((ours.direction[1] - direction[1]).abs());
    }
    // The level is graded evenly along the piece: 100 at the start and 101
    // at the end.
    assert!((mine.at(0.0).unwrap().level - 100.0).abs() < 1e-9);
    assert!((mine.at(mine.length()).unwrap().level - 101.0).abs() < 1e-9);
    assert!(largest < 1e-9, "the largest difference was {largest}");
}
