//! The set-out table and the reports.

use ocs_survey::alignment_in::{Alignment, Corner, Crest, Profile};
use super::chainage::format_station;
use super::report::{self, ReportOptions};
use super::round::{format_number, round_to};
use super::setout::{Offset, SetoutSpec};

/// An alignment of a straight, a corner and a straight, with a profile.
fn design() -> Alignment {
    Alignment {
        name: "test alignment".to_string(),
        start_chainage: 0.0,
        equations: Vec::new(),
        vertices: vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        first_arc: None,
        corners: vec![Corner::Arc(50.0)],
        profiles: vec![Profile {
            name: "test profile".to_string(),
            pvis: vec![[0.0, 100.0], [200.0, 105.0], [400.0, 95.0]],
            curves: vec![Crest::Length(100.0)],
        }],
    }
}

/// The set-out the surveyor asks for.
fn spec() -> SetoutSpec {
    SetoutSpec {
        interval: 50.0,
        left: vec![
            Offset {
                distance: 5.0,
                crossfall_percent: Some(2.5),
            },
            Offset {
                distance: 10.0,
                crossfall_percent: Some(2.5),
            },
        ],
        right: vec![Offset {
            distance: 5.0,
            crossfall_percent: Some(2.5),
        }],
        profile: Some("test profile".to_string()),
    }
}

/// True when two numbers are the same to within a tolerance.
fn close(first: f64, second: f64, tolerance: f64) -> bool {
    (first - second).abs() <= tolerance
}

#[test]
fn the_stations_are_the_interval_and_the_key_points() {
    let alignment = design();
    let options = ReportOptions {
        decimals: 3,
        bearing_decimals: 2,
        setout: Some(spec()),
    };
    let table = report::build_setout(&alignment, &options).expect("a set-out table");
    let stations: Vec<f64> = table.stations.iter().map(|s| s.along).collect();
    let expected = vec![
        0.0,
        50.0,
        100.0,
        150.0,
        150.0 + 100.0 / 3.0,
        150.0 + 50.0 * std::f64::consts::FRAC_PI_4,
        200.0,
        150.0 + 50.0 * std::f64::consts::FRAC_PI_2,
        250.0,
        300.0,
        350.0,
        150.0 + 50.0 * std::f64::consts::FRAC_PI_2 + 150.0,
    ];
    assert_eq!(stations.len(), expected.len(), "{stations:?}");
    for (got, want) in stations.iter().zip(expected.iter()) {
        assert!(close(*got, *want, 1e-6), "got {got} wanted {want}");
    }
    // The key points are named, and the ones that fall on the same place as
    // an interval station are counted once.
    let names: Vec<&str> = table
        .stations
        .iter()
        .flat_map(|s| s.key_points.iter().map(|n| n.as_str()))
        .collect();
    assert!(names.contains(&"BOA"));
    assert!(names.contains(&"TP"));
    assert!(names.contains(&"APEX"));
    assert!(names.contains(&"EOA"));
    assert!(names.contains(&"PVC"));
    assert!(names.contains(&"PVT"));
    assert!(names.contains(&"HIGH"));
}

#[test]
fn the_offsets_are_the_right_way_out_and_the_right_level() {
    let alignment = design();
    let options = ReportOptions {
        decimals: 3,
        bearing_decimals: 2,
        setout: Some(spec()),
    };
    let table = report::build_setout(&alignment, &options).expect("a set-out table");
    let first = &table.stations[0];
    // The centre line at the start of the alignment.
    let centre = &first.points[0];
    assert!(close(centre.easting, 500000.0, 1e-9));
    assert!(close(centre.northing, 6900000.0, 1e-9));
    assert!(close(centre.level.expect("a level"), 100.0, 1e-9));
    // Five metres to the left of a line running east is five metres north,
    // and the level falls by 2.5 per cent of five metres.
    let left = &first.points[1];
    assert!(close(left.offset, -5.0, 1e-9));
    assert!(close(left.easting, 500000.0, 1e-9));
    assert!(close(left.northing, 6900005.0, 1e-9));
    assert!(close(left.level.expect("a level"), 99.875, 1e-9));
    // Ten metres to the left.
    let left = &first.points[2];
    assert!(close(left.offset, -10.0, 1e-9));
    assert!(close(left.northing, 6900010.0, 1e-9));
    assert!(close(left.level.expect("a level"), 99.75, 1e-9));
    // Five metres to the right is five metres south.
    let right = &first.points[3];
    assert!(close(right.offset, 5.0, 1e-9));
    assert!(close(right.northing, 6899995.0, 1e-9));
    assert!(close(right.level.expect("a level"), 99.875, 1e-9));
    // Every station has the centre line and the three offsets.
    for station in &table.stations {
        assert_eq!(station.points.len(), 4);
    }
}

#[test]
fn the_levels_of_the_stations_come_from_the_profile() {
    let alignment = design();
    let options = ReportOptions {
        decimals: 3,
        bearing_decimals: 2,
        setout: Some(spec()),
    };
    let table = report::build_setout(&alignment, &options).expect("a set-out table");
    // The station at 50 m is on the first grade at 2.5 per cent.
    let station = &table.stations[1];
    assert!(close(station.chainage, 50.0, 1e-9));
    assert!(close(station.points[0].level.expect("a level"), 101.25, 1e-9));
    // The station at 100 m is still on the first grade, so the level is 100
    // plus 2.5 per cent of 100 m.
    let station = &table.stations[2];
    assert!(close(station.points[0].level.expect("a level"), 102.5, 1e-9));
    // The station at 150 m is the start of the vertical curve.
    let station = &table.stations[3];
    assert!(close(station.points[0].level.expect("a level"), 103.75, 1e-9));
}

#[test]
fn a_set_out_without_a_profile_has_no_levels() {
    let alignment = design();
    let mut wanted = spec();
    wanted.profile = None;
    let options = ReportOptions {
        decimals: 3,
        bearing_decimals: 2,
        setout: Some(wanted),
    };
    let table = report::build_setout(&alignment, &options).expect("a set-out table");
    for station in &table.stations {
        for point in &station.points {
            assert_eq!(point.level, None);
        }
    }
}

#[test]
fn a_set_out_for_a_profile_that_is_not_there_is_refused() {
    let alignment = design();
    let mut wanted = spec();
    wanted.profile = Some("no such profile".to_string());
    let options = ReportOptions {
        decimals: 3,
        bearing_decimals: 2,
        setout: Some(wanted),
    };
    assert!(report::build_setout(&alignment, &options).is_err());
}

#[test]
fn a_chainage_is_never_written_out_wrong() {
    // The value that should read 20.000 must not read 19.999999.
    assert_eq!(format_number(19.9999996, 3), "20.000");
    assert_eq!(format_number(19.9999996, 2), "20.00");
    assert!(close(round_to(19.9999996, 3), 20.0, 0.0));
    assert_eq!(format_number(-19.9999996, 3), "-20.000");
    assert_eq!(format_number(0.005, 2), "0.01");
    assert_eq!(format_number(0.0049999, 2), "0.00");
    assert_eq!(format_number(0.0005, 2), "0.00");
    // And a station reads the way a surveyor writes it.
    assert_eq!(format_station(1200.0, 3), "1+200.000");
    assert_eq!(format_station(3000.0, 3), "3+000.000");
    assert_eq!(format_station(2050.5, 1), "2+050.5");
    assert_eq!(format_station(2007.0, 0), "2+007");
    assert_eq!(format_station(999.5, 3), "999.500");
}

#[test]
fn the_geometry_report_has_the_headings_and_the_numbers() {
    let alignment = design();
    let options = ReportOptions {
        decimals: 3,
        bearing_decimals: 2,
        setout: None,
    };
    let text = report::geometry_text(&alignment, &options).expect("a report");
    assert!(text.contains("ALIGNMENT"));
    assert!(text.contains("Name: test alignment"));
    assert!(text.contains("HORIZONTAL ELEMENTS"));
    assert!(text.contains("CORNERS"));
    assert!(text.contains("KEY POINTS"));
    assert!(text.contains("PROFILE test profile"));
    // The bearings are in degrees, minutes and seconds.
    assert!(text.contains("090°00'00.00\""), "{text}");
    // The coordinates are there with three decimals.
    assert!(text.contains("500000.000"));
    assert!(text.contains("6900000.000"));
    // The tangent length of the corner is 50 m.
    assert!(text.contains("50.000"));
}

#[test]
fn the_set_out_report_has_the_stations() {
    let alignment = design();
    let options = ReportOptions {
        decimals: 3,
        bearing_decimals: 2,
        setout: Some(spec()),
    };
    let text = report::setout_text(&alignment, &options).expect("a report");
    assert!(text.contains("SET OUT"));
    assert!(text.contains("Chainage"));
    // The first station is at chainage zero and the offsets are on the row.
    assert!(text.contains("0.000"));
    assert!(text.contains("99.875"));
}

#[test]
fn the_csv_reports_have_the_same_columns_in_every_row() {
    let alignment = design();
    let options = ReportOptions {
        decimals: 3,
        bearing_decimals: 2,
        setout: Some(spec()),
    };
    let geometry = report::geometry_csv(&alignment, &options).expect("a report");
    check_csv(&geometry);
    let setout = report::setout_csv(&alignment, &options).expect("a report");
    check_csv(&setout);
}

/// The number of columns in a line of comma separated values, allowing
/// for cells that are in quotes.
fn count_columns(line: &str) -> usize {
    let mut columns = 1;
    let mut quoted = false;
    for letter in line.chars() {
        match letter {
            '"' => quoted = !quoted,
            ',' if !quoted => columns += 1,
            _ => {}
        }
    }
    columns
}

/// Every block of comma separated values has a heading and rows of the same
/// number of columns.
fn check_csv(text: &str) {
    let mut columns = 0;
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            columns = 0;
            continue;
        }
        let count = count_columns(line);
        if columns == 0 {
            columns = count;
        } else {
            assert_eq!(count, columns, "the rows do not match: {line}");
        }
    }
}

/// A profile's chainages are counted as the drawing counts them: from the
/// start chainage along the alignment, before the chainage equations. Past
/// an equation the level still comes from the right place.
#[test]
fn the_level_past_a_chainage_equation_comes_from_the_place_on_the_ground() {
    let mut alignment = design();
    alignment.start_chainage = 1000.0;
    alignment.equations.push(ocs_survey::alignment_in::StationEquation { along: 100.0, ahead: 2000.0, increasing: true });
    // The profile from 1000 (the start) by 1200 (200 m along) to 1400:
    // tangents of 2.5% up and 5% down meeting at 105.0, a 100 m curve.
    alignment.profiles[0].pvis = vec![[1000.0, 100.0], [1200.0, 105.0], [1400.0, 95.0]];
    let options = ReportOptions { decimals: 3, bearing_decimals: 2, setout: Some(spec()) };
    let table = report::build_setout(&alignment, &options).expect("a set-out table");
    // 50 m along: chainage 1050, on the 2.5% grade, 101.250.
    let at_50 = table.stations.iter().find(|s| close(s.along, 50.0, 1e-6)).expect("a station 50 m along");
    assert!(close(at_50.chainage, 1050.0, 1e-9));
    assert!(close(at_50.points[0].level.expect("a level"), 101.25, 1e-9));
    // 300 m along: chainage 2200 after the equation, on the 5% fall from
    // 105.0 at 200 m: 100.000, and 2.5% lower 5 m left: 99.875.
    let at_300 = table.stations.iter().find(|s| close(s.along, 300.0, 1e-6)).expect("a station 300 m along");
    assert!(close(at_300.chainage, 2200.0, 1e-9));
    assert!(close(at_300.points[0].level.expect("a level"), 100.0, 1e-9));
    assert!(close(at_300.points[1].level.expect("a level"), 99.875, 1e-9));
    // The profile's key points land where they are along: the start of the
    // curve 150 m along, chainage 2050.
    let pvc = table.stations.iter().find(|s| s.key_points.iter().any(|n| n == "PVC")).expect("the start of the curve");
    assert!(close(pvc.along, 150.0, 1e-6), "{}", pvc.along);
    assert!(close(pvc.chainage, 2050.0, 1e-6));
    // The vertical report gives the chainages the surveyor reads.
    let text = report::geometry_text(&alignment, &options).expect("a report");
    assert!(text.contains("2050.000"), "{text}");
}

/// Where the profile does not reach, the level is left blank, never 0.
#[test]
fn a_station_the_profile_does_not_reach_has_no_level() {
    let mut alignment = design();
    alignment.profiles[0].pvis = vec![[100.0, 100.0], [200.0, 105.0], [300.0, 95.0]];
    alignment.profiles[0].curves = vec![ocs_survey::alignment_in::Crest::None];
    let options = ReportOptions { decimals: 3, bearing_decimals: 2, setout: Some(spec()) };
    let table = report::build_setout(&alignment, &options).expect("a set-out table");
    assert_eq!(table.stations[0].points[0].level, None);
    assert!(table.stations[0].points.iter().all(|p| p.level.is_none()));
    let text = report::setout_csv(&alignment, &options).expect("a csv");
    // chainage, along, point, offset, east, north, level: the level is empty.
    let first_row = text.lines().find(|l| l.starts_with("0.000,0.000,")).expect("the first station");
    assert_eq!(first_row.split(',').nth(6), Some(""), "{first_row}");
}
