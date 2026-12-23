//! The answers worked out by hand, one for each feature.

use super::test_common as common;

use common::{check_cover, flat, string, Curve, Straight, E, N};

use super::{
    extend, section, stations, strip, Direction, Grade, GradeSettings, Job, Side,
    StationSettings, String3d, Target,
};
use ocs_tin::Batter;

/// A straight road at 3 % crossfall.
///
/// The centreline is at 100.0 and the edge is eight metres to the right at
/// 99.76 (100.0 - 0.03 * 8). The grade carries on ten metres further out,
/// so the new line is at offset 18 and level 99.46 (99.76 - 0.03 * 10).
#[test]
fn a_straight_road_at_three_percent() {
    let road = Straight::new(0.0, 100.0);
    let centre = string("centre", &[(E, N, 100.0), (E, N + 100.0, 100.0)]);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)]);
    let strings = vec![centre, edge.clone()];

    let sec = section(&road, &strings, 0.0, None).unwrap();
    let at = sec.find("edge").unwrap();
    assert_eq!(at.crossings, 1);
    let crossing = at.crossing.expect("the edge is there");
    // The edge is eight metres to the right of the alignment.
    assert!((crossing.parameter - 8.0).abs() < 1e-9, "{crossing:?}");
    assert!((crossing.level - 99.76).abs() < 1e-9, "{crossing:?}");
    // The centreline is on the alignment: its offset is nothing.
    let centre_crossing = sec.find("centre").unwrap().crossing.unwrap();
    assert!(centre_crossing.parameter.abs() < 1e-9, "{centre_crossing:?}");

    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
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
    };
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    assert_eq!(line.name, "edge extended");
    assert_eq!(line.side, Side::Right);
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
    // The stations are 0, 20, 40, 60, 80 and 100.
    assert_eq!(line.pieces[0].points.len(), 6);
    let first = line.pieces[0].points[0];
    assert!((first.chainage - 0.0).abs() < 1e-9);
    assert!((first.start_offset - 8.0).abs() < 1e-9);
    assert!((first.start_level - 99.76).abs() < 1e-9);
    assert!((first.grade - (-3.0)).abs() < 1e-9);
    assert!((first.new_offset - 18.0).abs() < 1e-9);
    assert!((first.new_level - 99.46).abs() < 1e-9);
    assert!((first.east - (E + 18.0)).abs() < 1e-9);
    assert!((first.north - N).abs() < 1e-9);
    assert!(first.difference.is_none());
    // The last station is the end of the road.
    let last = line.pieces[0].points[5];
    assert!((last.chainage - 100.0).abs() < 1e-9);
    assert!((last.north - (N + 100.0)).abs() < 1e-9);
    assert!((last.new_offset - 18.0).abs() < 1e-9);
    assert!((last.new_level - 99.46).abs() < 1e-9);
}

/// The same road, with the grade worked out from the two strings: the
/// centreline at 100.0 and the edge at 99.76 give 3 % down.
#[test]
fn the_grade_from_two_strings() {
    let road = Straight::new(0.0, 100.0);
    let centre = string("centre", &[(E, N, 100.0), (E, N + 100.0, 100.0)]);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)]);
    let strings = vec![centre, edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Between {
            a: "centre".to_string(),
            b: "edge".to_string(),
        },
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
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
    for point in &line.pieces[0].points {
        // (99.76 - 100.0) over 8 m is 0.03 m down per metre: -3 %.
        assert!((point.grade - (-3.0)).abs() < 1e-9, "{point:?}");
        assert!((point.new_level - 99.46).abs() < 1e-9, "{point:?}");
    }
}

/// Superelevation turning from -3 % to +3 % over 60 m.
///
/// The centreline stays at 100.0 and the edge ten metres to the right rises
/// from 99.7 to 100.3, so the grade between them goes from -3 % to +3 %.
#[test]
fn superelevation_from_minus_three_to_plus_three() {
    let road = Straight::new(0.0, 60.0);
    let centre = string("centre", &[(E, N, 100.0), (E, N + 60.0, 100.0)]);
    let edge = string(
        "edge",
        &[(E + 10.0, N, 99.7), (E + 10.0, N + 60.0, 100.3)],
    );
    let strings = vec![centre, edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Between {
            a: "centre".to_string(),
            b: "edge".to_string(),
        },
        target: Target::Distance { distance: 5.0 },
        stations: StationSettings {
            from: 0.0,
            to: 60.0,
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
    let line = &result.lines[0];
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 60.0);
    assert_eq!(line.pieces[0].points.len(), 4);
    // The edge is at 99.7 + 0.01 * chainage, so the grade is
    // (edge - 100.0) / 10 in percent.
    for point in &line.pieces[0].points {
        let edge_level = 99.7 + 0.01 * point.chainage;
        let grade = (edge_level - 100.0) / 10.0 * 100.0;
        assert!((point.grade - grade).abs() < 1e-9, "{point:?}");
        assert!((point.start_level - edge_level).abs() < 1e-9, "{point:?}");
        // Five metres further out at that grade.
        let level = edge_level + grade / 100.0 * 5.0;
        assert!((point.new_level - level).abs() < 1e-9, "{point:?}");
        assert!((point.new_offset - 15.0).abs() < 1e-9, "{point:?}");
    }
    // By hand: -3 %, -1 %, +1 %, +3 % at 0, 20, 40 and 60.
    let grades: Vec<f64> = line.pieces[0].points.iter().map(|p| p.grade).collect();
    assert!((grades[0] - (-3.0)).abs() < 1e-9, "{grades:?}");
    assert!((grades[1] - (-1.0)).abs() < 1e-9, "{grades:?}");
    assert!((grades[2] - 1.0).abs() < 1e-9, "{grades:?}");
    assert!((grades[3] - 3.0).abs() < 1e-9, "{grades:?}");
    // And the levels: 99.55, 99.85, 100.15, 100.45.
    let levels: Vec<f64> = line.pieces[0].points.iter().map(|p| p.new_level).collect();
    assert!((levels[0] - 99.55).abs() < 1e-9, "{levels:?}");
    assert!((levels[1] - 99.85).abs() < 1e-9, "{levels:?}");
    assert!((levels[2] - 100.15).abs() < 1e-9, "{levels:?}");
    assert!((levels[3] - 100.45).abs() < 1e-9, "{levels:?}");
}

/// A circular curve.
///
/// The curve turns to the left with a radius of 200 m, so its centre is
/// 200 m to the left of the start: at (499800, 6900000). At chainage 50
/// the radius has turned 50 / 200 = 0.25 rad, so the alignment is at
/// (499800 + 200 cos 0.25, 6900000 + 200 sin 0.25) = (499993.782484,
/// 6900049.480792) and runs along (-sin 0.25, cos 0.25), so the right of
/// it is (cos 0.25, sin 0.25). The edge is the line at easting 500008, so
/// the offset there is (500008 - 499993.782484) / cos 0.25 = 14.673685 m.
#[test]
fn a_circular_curve() {
    let road = Curve {
        from: 0.0,
        to: 100.0,
        radius: 200.0,
        east: E,
        north: N,
        direction: [0.0, 1.0],
    };
    let edge = string(
        "edge",
        &[
            (E + 8.0, N, 99.76),
            (E + 8.0, N + 200.0, 99.76),
        ],
    );
    let strings = [edge.clone()];
    let sec = section(&road, &strings, 50.0, None).unwrap();
    let crossing = sec.find("edge").unwrap().crossing.unwrap();
    let expected = (E + 8.0 - (E - 200.0 + 200.0 * 0.25f64.cos())) / 0.25f64.cos();
    assert!(
        (crossing.parameter - expected).abs() < 1e-6,
        "{} vs {expected}",
        crossing.parameter
    );
    assert!((crossing.parameter - 14.673685).abs() < 1e-5, "{crossing:?}");
    assert!((crossing.level - 99.76).abs() < 1e-9, "{crossing:?}");
    // At the start of the curve the edge is eight metres to the right.
    let sec = section(&road, &strings, 0.0, None).unwrap();
    let crossing = sec.find("edge").unwrap().crossing.unwrap();
    assert!((crossing.parameter - 8.0).abs() < 1e-9, "{crossing:?}");

    // The grade goes on five metres further out, so the new offset is the
    // offset of the edge plus five.
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 5.0 },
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
    let line = &result.lines[0];
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
    let at_fifty = line
        .pieces[0]
        .points
        .iter()
        .find(|p| (p.chainage - 50.0).abs() < 1e-9)
        .expect("there is a point at chainage 50");
    assert!((at_fifty.new_offset - (expected + 5.0)).abs() < 1e-6, "{at_fifty:?}");
    assert!((at_fifty.new_level - (99.76 - 0.15)).abs() < 1e-9, "{at_fifty:?}");
}

/// A face leaning at a known angle.
///
/// The face runs from a toe at offset 12 and level 99.0 up to a top at
/// offset 12.5 and level 100.0: it rises 1.0 m over 0.5 m, so its line in
/// the section is 99.0 + 2.0 (o - 12). The grade falls 0.03 per metre
/// from 99.76 at offset 8, so it is 99.76 - 0.03 (o - 8). The two meet
/// where 99.76 - 0.03 (o - 8) = 99.0 + 2.0 (o - 12), which is
/// 25.0 = 2.03 o, so o = 25.0 / 2.03 = 12.315271 m: 4.315271 m from the
/// start of the grade. Two metres past that is 6.315271 m, so the new line
/// is at offset 14.315271 and level 99.570542.
#[test]
fn a_face_leaning_at_a_known_angle() {
    let road = Straight::new(0.0, 40.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 40.0, 99.76)]);
    let toe = string("toe", &[(E + 12.0, N, 99.0), (E + 12.0, N + 40.0, 99.0)]);
    let top = string("top", &[(E + 12.5, N, 100.0), (E + 12.5, N + 40.0, 100.0)]);
    let strings = vec![edge.clone(), toe, top];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::PastFace {
            first: "toe".to_string(),
            second: "top".to_string(),
            past: 2.0,
        },
        stations: StationSettings {
            from: 0.0,
            to: 40.0,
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
    let line = &result.lines[0];
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 40.0);
    let meeting = 25.0 / 2.03;
    let point = line.pieces[0].points[0];
    assert!((point.new_offset - (meeting + 2.0)).abs() < 1e-9, "{point:?}");
    assert!(
        (point.new_level - (99.76 - 0.03 * (meeting - 8.0 + 2.0))).abs() < 1e-9,
        "{point:?}"
    );
    assert!((point.new_offset - 14.315271).abs() < 1e-5, "{point:?}");
    assert!((point.new_level - 99.570542).abs() < 1e-5, "{point:?}");
}

/// A target string that ends halfway.
///
/// The wall is at offset 20 and level 99.2, and stops at chainage 50. Up
/// to chainage 50 the grade meets it twelve metres out, at level 99.40
/// (99.76 - 0.03 * 12), so the wall is 0.20 m below the grade. After
/// chainage 50 there is no wall to meet, so the line stops and the gap is
/// listed.
#[test]
fn a_target_string_that_ends_halfway() {
    let road = Straight::new(0.0, 100.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)]);
    let wall = string("wall", &[(E + 20.0, N, 99.2), (E + 20.0, N + 50.0, 99.2)]);
    let strings = vec![edge.clone(), wall];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::ToString {
            name: "wall".to_string(),
        },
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
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    // The stations are 0, 20, 40 and 50 (the end of the wall), then 60,
    // 80 and 100 where the wall is not there.
    let chainages: Vec<f64> = line.pieces[0].points.iter().map(|p| p.chainage).collect();
    assert_eq!(chainages, vec![0.0, 20.0, 40.0, 50.0]);
    let point = line.pieces[0].points[0];
    assert!((point.new_offset - 20.0).abs() < 1e-9, "{point:?}");
    assert!((point.new_level - 99.4).abs() < 1e-9, "{point:?}");
    // The wall is 0.2 m below the grade.
    let difference = point.difference.expect("the wall is a 3D string");
    assert!((difference - (-0.2)).abs() < 1e-9, "{point:?}");
    // One gap, from where the wall ends to the end of the design edge.
    assert_eq!(line.gaps.len(), 1);
    let gap = &line.gaps[0];
    assert!((gap.from - 50.0).abs() <= 0.001, "{gap:?}");
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 100.0);
    assert!((gap.to - 100.0).abs() <= 0.001, "{gap:?}");
    assert!(gap.reason.contains("wall"), "{gap:?}");
    assert!(gap.reason.contains("does not reach"), "{gap:?}");
}

/// A kerb return: the start line runs across the road, so the grade goes
/// on square to it, not square to the alignment.
///
/// The return runs from (500008, 6900000) to (499990, 6900040): over the
/// forty metres it runs it goes eighteen metres to the left, so its
/// direction is (-18, 40) / 43.863 = (-0.410365, 0.911922) and the right
/// of it is (0.911922, 0.410365). At chainage 0 the return is at offset
/// +8, and the grade goes on five metres along that right, so the new
/// point is at 500008 + 5 * 0.911922 = 500012.559612 and 6900000 + 5 *
/// 0.410365 = 6900002.051825, at level 99.85 (100.0 - 0.03 * 5). The
/// offset square to the alignment is 8 + 5 * 0.911922 = 12.559612.
#[test]
fn square_to_the_start_line() {
    let road = Straight::new(0.0, 100.0);
    let kerb = string(
        "kerb",
        &[(E + 8.0, N, 100.0), (E - 10.0, N + 40.0, 100.0)],
    );
    let strings = vec![kerb.clone()];
    let job = Job {
        alignment: &road,
        start: &kerb,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 5.0 },
        stations: StationSettings {
            from: 0.0,
            to: 100.0,
            spacing: Some(20.0),
            smallest_gap: 1.0,
            max_stations: 10000,
            checking_step: None,
        },
        direction: Direction::ToStartString,
        surface: None,
        side: Side::Right,
        left_name: None,
        right_name: Some("kerb extended".to_string()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let result = extend(&job).unwrap();
    let line = &result.lines[0];
    // The return is there from chainage 0 to 40, and nowhere else.
    assert_eq!(line.pieces[0].points.len(), 3);
    let point = line.pieces[0].points[0];
    assert!((point.chainage - 0.0).abs() < 1e-9, "{point:?}");
    assert!((point.start_offset - 8.0).abs() < 1e-9, "{point:?}");
    assert!((point.start_level - 100.0).abs() < 1e-9, "{point:?}");
    assert!((point.new_level - 99.85).abs() < 1e-9, "{point:?}");
    assert!((point.new_offset - 12.559612).abs() < 1e-5, "{point:?}");
    assert!((point.east - (E + 12.559612)).abs() < 1e-5, "{point:?}");
    assert!((point.north - (N + 2.051825)).abs() < 1e-5, "{point:?}");
    // At chainage 40 the return is at offset -10.
    let last = line.pieces[0].points[2];
    assert!((last.chainage - 40.0).abs() < 1e-9, "{last:?}");
    assert!((last.start_offset - (-10.0)).abs() < 1e-9, "{last:?}");
    // The return ends at chainage forty, and the line ends with it:
    // there is no gap, because the work stops where the start line
    // stops.
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // The pieces and the gaps together cover the return once, and the
    // return is forty metres long.
    check_cover(line, 40.0);
}

/// The strip between the start line and the new line: five bays of ten
/// metres by twenty metres, so ten triangles of 100 square metres each.
#[test]
fn the_strip_between_the_lines() {
    let road = Straight::new(0.0, 100.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)]);
    let strings = [edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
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
    };
    let result = extend(&job).unwrap();
    // The pieces and the gaps together cover the design edge once.
    check_cover(&result.lines[0], 100.0);
    let band = strip(&result.lines[0].pieces);
    assert!(band.folds.is_empty(), "{:?}", band.folds);
    assert_eq!(band.triangles.len(), 10);
    let mut area = 0.0;
    for triangle in &band.triangles {
        let [a, b, c] = triangle.corners;
        // Every triangle faces up.
        let up = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        assert!(up > 0.0, "{triangle:?}");
        area += up.abs() / 2.0;
    }
    // 5 bays of 10 m by 20 m = 1000 square metres.
    assert!((area - 1000.0).abs() < 1e-6, "{area}");
}

/// The batter from the new line down to the ground.
///
/// The new line is at level 99.46 and the ground is at 90.0, so there are
/// 9.46 m of fill. At 1 in 4 the batter runs out 9.46 / 0.25 = 37.84 m.
#[test]
fn the_batter_to_the_ground() {
    let road = Straight::new(0.0, 40.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 40.0, 99.76)]);
    let strings = [edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 10.0 },
        stations: StationSettings {
            from: 0.0,
            to: 40.0,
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
    check_cover(&result.lines[0], 40.0);
    let ground = flat(E, N + 20.0, 400.0, 20.0, 90.0);
    let battered = super::batter(
        &result.lines[0].pieces,
        &ground,
        &Batter {
            cut_grade: 0.5,
            fill_grade: 0.25,
            max_distance: 200.0,
        },
    )
    .unwrap();
    assert!(battered.gaps.is_empty(), "{:?}", battered.gaps);
    assert_eq!(battered.pieces[0].points.len(), 3);
    let point = battered.pieces[0].points[0];
    assert!((point.distance - 37.84).abs() < 1e-6, "{point:?}");
    assert!((point.level - 90.0).abs() < 1e-6, "{point:?}");
    assert!((point.east - (E + 18.0 + 37.84)).abs() < 1e-6, "{point:?}");
}

/// The batter on sloping ground, once in cut and once in fill.
///
/// The new line is at E + 18, level 99.46, running north.
///
/// - Cut: the ground is 100.00 under the new line and rises 1 in 5 (0.2)
///   outwards. Up at 1 in 2 (0.5): 99.46 + 0.5 s = 100.00 + 0.2 s, so
///   s = 0.54 / 0.3 = 1.8 m out, at 100.36.
/// - Fill: the ground is 91.80 under the new line and rises 1 in 10 (0.1)
///   outwards. Down at 1 in 4 (0.25): 99.46 - 0.25 s = 91.80 + 0.1 s, so
///   s = 7.66 / 0.35 = 21.885714 m out, at 93.988571.
#[test]
fn the_batter_in_cut_and_in_fill_on_sloping_ground() {
    let road = Straight::new(0.0, 40.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 40.0, 99.76)]);
    let strings = [edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 10.0 },
        stations: StationSettings { from: 0.0, to: 40.0, spacing: Some(20.0), smallest_gap: 1.0, max_stations: 10000, checking_step: None },
        direction: Direction::Normal,
        surface: None,
        side: Side::Right,
        left_name: None,
        right_name: Some("edge extended".to_string()),
        grade_settings: GradeSettings { min_offset_gap: 0.01 },
    };
    let result = extend(&job).unwrap();
    let slopes = Batter { cut_grade: 0.5, fill_grade: 0.25, max_distance: 200.0 };
    for (under, rise, out, level, cut) in [(100.0, 0.2, 1.8, 100.36, true), (91.8, 0.1, 7.66 / 0.35, 91.8 + 0.1 * 7.66 / 0.35, false)] {
        let mut ground = flat(E, N + 20.0, 400.0, 20.0, 0.0);
        for v in &mut ground.vertices {
            v.z = under + rise * (v.x - (E + 18.0));
        }
        let battered = super::batter(&result.lines[0].pieces, &ground, &slopes).unwrap();
        assert!(battered.gaps.is_empty(), "{:?}", battered.gaps);
        assert_eq!(battered.pieces[0].points.len(), 3);
        for point in &battered.pieces[0].points {
            assert!((point.distance - out).abs() < 1e-6, "{point:?}");
            assert!((point.level - level).abs() < 1e-6, "{point:?}");
            assert!((point.east - (E + 18.0 + out)).abs() < 1e-6, "{point:?}");
            assert_eq!(matches!(point.ground_side, ocs_tin::BatterSide::Cut), cut, "{point:?}");
        }
    }
}

/// The table of the work, as CSV.
#[test]
fn the_table_of_the_work() {
    let road = Straight::new(0.0, 20.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 20.0, 99.76)]);
    let strings = [edge.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 10.0 },
        stations: StationSettings {
            from: 0.0,
            to: 20.0,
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
    check_cover(&result.lines[0], 20.0);
    let text = super::table(&result, 3);
    let lines: Vec<&str> = text.split("\r\n").filter(|l| !l.is_empty()).collect();
    assert_eq!(
        lines[0],
        "Chainage,Side,Start offset,Start level,Grade %,New offset,New level,Difference"
    );
    assert_eq!(lines[1], "0.000,right,8.000,99.760,-3.000,18.000,99.460,-");
    assert_eq!(lines[2], "20.000,right,8.000,99.760,-3.000,18.000,99.460,-");
    assert_eq!(lines.len(), 3);
}

/// The chainages to work at.
///
/// The round chainages are the whole multiples of the spacing inside the
/// range, the ends of the range, and the chainage of every vertex of the
/// strings in use. A vertex of the start line wins over a round value, and
/// none of them are closer together than the smallest gap.
#[test]
fn the_chainages_to_work_at() {
    let road = Straight::new(0.0, 100.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 100.0, 99.76)]);
    let strings = [edge.clone()];

    // Every 20 m over 100 m, with the ends.
    let list = stations(
        &road,
        &edge,
        strings.iter(),
        &StationSettings {
            from: 0.0,
            to: 100.0,
            spacing: Some(20.0),
            smallest_gap: 1.0,
            max_stations: 10000,
            checking_step: None,
        },
    )
    .unwrap();
    let chainages: Vec<f64> = list.iter().map(|s| s.chainage).collect();
    assert_eq!(chainages, vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);

    // The last value of a range: 0.6 / 0.2 is 2.9999 in the machine, but
    // 0.6 is a whole number of steps and is worked at.
    let list = stations(
        &road,
        &edge,
        strings.iter(),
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

    // A vertex of the start line wins over a round value: the vertex is at
    // chainage 30, and the round values at 20 and 40 are both within the
    // smallest gap of it, so they are left out.
    let with_vertex = string(
        "edge",
        &[
            (E + 8.0, N, 99.76),
            (E + 8.0, N + 30.0, 99.76),
            (E + 8.0, N + 100.0, 99.76),
        ],
    );
    let list = stations(
        &road,
        &with_vertex,
        std::iter::empty(),
        &StationSettings {
            from: 0.0,
            to: 100.0,
            spacing: Some(20.0),
            smallest_gap: 15.0,
            max_stations: 10000,
            checking_step: None,
        },
    )
    .unwrap();
    let chainages: Vec<f64> = list.iter().map(|s| s.chainage).collect();
    // The chainage of a vertex is worked out at survey coordinates, where
    // the machine can only hold it to about a nanometre.
    let expected = [0.0, 30.0, 60.0, 80.0, 100.0];
    assert_eq!(chainages.len(), expected.len());
    for (got, want) in chainages.iter().zip(expected) {
        assert!((got - want).abs() < 1e-6, "{got} vs {want}");
    }
    assert!(list[1].start_vertex, "{:?}", list);
}

/// Past a string, and a string without levels.
///
/// The wall is at offset 20 and level 99.2. The grade meets it twelve
/// metres out, at level 99.40 (99.76 - 0.03 * 12), so the wall is 0.20 m
/// below the grade. Two metres past the wall the new line is at offset 22
/// and level 99.34 (99.76 - 0.03 * 14). A wall without levels is used the
/// same way: only its position counts, and there is no difference.
#[test]
fn past_a_string() {
    let road = Straight::new(0.0, 40.0);
    let edge = string("edge", &[(E + 8.0, N, 99.76), (E + 8.0, N + 40.0, 99.76)]);
    let wall = string("wall", &[(E + 20.0, N, 99.2), (E + 20.0, N + 40.0, 99.2)]);
    let strings = vec![edge.clone(), wall.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::PastString {
            name: "wall".to_string(),
            past: 2.0,
        },
        stations: StationSettings {
            from: 0.0,
            to: 40.0,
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
    let line = &result.lines[0];
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    // The pieces and the gaps together cover the design edge once.
    check_cover(line, 40.0);
    let point = line.pieces[0].points[0];
    assert!((point.new_offset - 22.0).abs() < 1e-9, "{point:?}");
    assert!((point.new_level - 99.34).abs() < 1e-9, "{point:?}");
    let difference = point.difference.expect("the wall has levels");
    assert!((difference - (-0.2)).abs() < 1e-9, "{point:?}");

    // The same wall, without levels: the same place, and no difference.
    let flat_wall = wall.clone().without_levels();
    let strings = vec![edge.clone(), flat_wall];
    let job = Job {
        strings: &strings,
        ..job_of(&road, &edge)
    };
    let result = extend(&job).unwrap();
    // The pieces and the gaps together cover the design edge once.
    check_cover(&result.lines[0], 40.0);
    let point = result.lines[0].pieces[0].points[0];
    assert!((point.new_offset - 22.0).abs() < 1e-9, "{point:?}");
    assert!((point.new_level - 99.34).abs() < 1e-9, "{point:?}");
    assert!(point.difference.is_none(), "{point:?}");
}

/// The job used by the test above.
fn job_of<'a>(road: &'a Straight, edge: &'a String3d) -> Job<'a> {
    Job {
        alignment: road,
        start: edge,
        strings: &[],
        grade: Grade::Percent(-3.0),
        target: Target::PastString {
            name: "wall".to_string(),
            past: 2.0,
        },
        stations: StationSettings {
            from: 0.0,
            to: 40.0,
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
