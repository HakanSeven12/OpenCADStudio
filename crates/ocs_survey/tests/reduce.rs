//! Raw observations and their reduction, on a synthetic job
//! (`data/synthetic_raw.jxl`) whose controller coordinates were computed
//! with an independent Python reduction of the same raw values.

use ocs_survey::jobxml::{read, read_observations};
use ocs_survey::observations::{Attitude, Measurement, Orientation};
use ocs_survey::reduce::check;

const TEXT: &str = include_str!("data/synthetic_raw.jxl");

#[test]
fn raw_records_are_read() {
    let obs = read_observations(TEXT).unwrap();
    let cs = &obs.coordinate_system;
    assert_eq!(cs.zone.as_deref(), Some("Zone 56"));
    assert_eq!(cs.geoid.as_deref(), Some("AUSGeoid2020"));
    assert!(cs.is_plain_grid());
    let p = cs.projection.unwrap();
    assert_eq!(
        (p.central_meridian, p.scale, p.false_northing),
        (153.0, 0.9996, 10_000_000.0)
    );

    let station = &obs.stations["00000024"];
    assert_eq!(
        (
            station.name.as_str(),
            station.instrument_height,
            station.scale_factor
        ),
        ("STN1", 1.55, 1.0)
    );
    let target = &obs.targets["00000025"];
    assert_eq!((target.height, target.prism_constant), (1.6, -0.035));
    let atm = &obs.atmospheres["00000023"];
    assert_eq!(
        (
            atm.ppm,
            atm.refraction_coefficient,
            atm.curvature_correction
        ),
        (5.0, 0.142, true)
    );
    assert_eq!(obs.instruments["00000022"].edm_precision, Some(0.002));
    assert_eq!(obs.geodetic_points.len(), 1, "the keyed-in base");

    assert_eq!(obs.observations.len(), 8);
    let Measurement::Gnss(v) = &obs.observations[0].measurement else {
        panic!("a GNSS vector first")
    };
    assert_eq!(v.base, "BASE1");
    assert_eq!(
        (
            v.base_antenna_height,
            v.antenna_height,
            v.measured_antenna_height
        ),
        (0.0, 2.0, Some(1.8))
    );
    assert_eq!(
        v.tilt,
        Some(Attitude {
            pitch: 10.0,
            roll: 5.0,
            yaw: 30.0
        })
    );
    assert_eq!(
        v.covariance,
        Some([0.00004, -0.00001, 0.00002, 0.00003, -0.00001, 0.00005])
    );
    assert_eq!(
        (v.quality.satellites, v.quality.pdop),
        (Some(28), Some(1.4))
    );
    let Measurement::TotalStation(m) = &obs.observations[5].measurement else {
        panic!("the controller's mean")
    };
    assert_eq!(m.mean_of, Some([1, 1, 2]));
    assert_eq!((m.horizontal_circle, m.vertical_circle), (0.0, 89.5));
    let Measurement::TotalStation(s) = &obs.observations[3].measurement else {
        panic!("a shot last")
    };
    assert_eq!(
        (s.horizontal_circle, s.vertical_circle, s.slope_distance),
        (225.0, 272.0, Some(80.0))
    );
    assert_eq!(s.face.as_deref(), Some("Face2"));
}

#[test]
fn every_observation_reduces_to_the_controller_coordinates() {
    let job = read(TEXT).unwrap();
    let obs = read_observations(TEXT).unwrap();
    let c = check(&job, &obs);
    assert!(c.not_checked.is_empty(), "{:?}", c.not_checked);
    assert_eq!(c.residuals.len(), 8);
    for r in &c.residuals {
        // The reference uses a shorter projection series (about 0.04 mm).
        assert!(r.horizontal() < 2e-4, "{r:?}");
        assert!(r.d_up.is_some_and(|d| d.abs() < 1e-6), "{r:?}");
    }
    let (h, v) = c.worst();
    assert!(h < 2e-4 && v < 1e-6);
}

#[test]
fn a_shot_turns_from_the_backsight_reading_on_its_own_face() {
    // Face 2 read the backsight 3.6" past face 1 + 180°: the mean is half
    // way, and each face's shots turn from that face's own reading.
    let o = Orientation {
        station_record: None,
        station: "S".into(),
        backsight: None,
        correction: 10.0,
        face1_reading: Some(20.0),
        face2_reading: Some(200.001),
    };
    let half = 0.0005;
    assert!(
        (o.azimuth(20.0, false) - (30.0 + half)).abs() < 1e-12,
        "face 1 on the backsight"
    );
    assert!(
        (o.azimuth(200.001, true) - (30.0 + half)).abs() < 1e-12,
        "face 2 on the backsight: the same azimuth"
    );
    assert!((o.azimuth(110.0, false) - (120.0 + half)).abs() < 1e-12);
    let one_face = Orientation {
        face2_reading: None,
        ..o
    };
    assert!((one_face.azimuth(20.0, false) - 30.0).abs() < 1e-12);
}

#[test]
fn site_calibrations_are_reported_not_reduced() {
    let text = TEXT.replace(
        "<HorizontalAdjustment><Type>NoAdjustment</Type>",
        "<HorizontalAdjustment><Type>PlaneAdjustment</Type>",
    );
    let c = check(&read(&text).unwrap(), &read_observations(&text).unwrap());
    assert!(c.residuals.is_empty());
    assert_eq!(c.not_checked.len(), 8);
}

#[test]
fn a_new_target_height_moves_the_shot_down_by_the_change() {
    use ocs_survey::reduce::with_target_height;
    let job = read(TEXT).unwrap();
    let obs = read_observations(TEXT).unwrap();
    // T1 was shot with a 1.600 target: 1.800 puts it 0.200 lower, and
    // moves it across by a few micrometres (the line is 0.1 m lower on
    // average, so its sea-level distance is a little longer).
    let g = with_target_height(&job, &obs, "00000028", 1.8).unwrap();
    assert!((g.elevation.unwrap() - (14.155165684604496 - 0.2)).abs() < 1e-6);
    assert!((g.east - 501303.39075964986).abs() < 1e-5);
    assert!((g.north - 6969561.585699232).abs() < 1e-5);
    // The same height again gives the controller's own coordinates.
    let same = with_target_height(&job, &obs, "00000028", 1.6).unwrap();
    assert_eq!(same.elevation, Some(14.155165684604496));
    // A GNSS record has no target.
    assert!(with_target_height(&job, &obs, "00000015", 1.8).is_none());

    // With a site calibration only the elevation moves.
    let text = TEXT.replace(
        "<HorizontalAdjustment><Type>NoAdjustment</Type>",
        "<HorizontalAdjustment><Type>PlaneAdjustment</Type>",
    );
    let (job, obs) = (read(&text).unwrap(), read_observations(&text).unwrap());
    let g = with_target_height(&job, &obs, "00000028", 1.8).unwrap();
    assert!((g.elevation.unwrap() - (14.155165684604496 - 0.2)).abs() < 1e-9);
    assert_eq!((g.east, g.north), (501303.39075964986, 6969561.585699232));
}
