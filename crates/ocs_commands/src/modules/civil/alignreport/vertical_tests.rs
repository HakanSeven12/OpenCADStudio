//! The vertical geometry: grades, crests, sags, asymmetric curves and
//! circles, and the level at any chainage.

use ocs_survey::alignment_in::{Crest, Profile};
use super::vertical::{self, CurveKind};

/// True when two numbers are the same to within a tolerance.
fn close(first: f64, second: f64, tolerance: f64) -> bool {
    (first - second).abs() <= tolerance
}

/// A profile with the points given and a curve at the inner ones.
fn profile(name: &str, pvis: Vec<[f64; 2]>, curves: Vec<Crest>) -> Profile {
    Profile {
        name: name.to_string(),
        pvis,
        curves,
    }
}

#[test]
fn a_crest_has_the_grades_and_the_curve_worked_out_by_hand() {
    // Up at 2.5 per cent, then down at 5 per cent, with a 200 m curve.
    let design = profile(
        "crest",
        vec![[0.0, 100.0], [400.0, 110.0], [800.0, 90.0]],
        vec![Crest::Length(200.0)],
    );
    let built = vertical::build(&design).expect("the profile should build");
    // The grades.
    assert_eq!(built.grades.len(), 2);
    assert!(close(built.grades[0].percent, 2.5, 1e-12));
    assert!(close(built.grades[1].percent, -5.0, 1e-12));
    // The curve: 100 m either side of the point of inflection.
    let curve = &built.curves[0];
    assert_eq!(curve.kind, CurveKind::Parabolic);
    assert!(close(curve.start_chainage, 300.0, 1e-12));
    assert!(close(curve.end_chainage, 500.0, 1e-12));
    assert!(close(curve.length, 200.0, 1e-12));
    assert!(close(curve.level_start, 107.5, 1e-12));
    assert!(close(curve.level_end, 105.0, 1e-12));
    // The K value is the length over the change of grade.
    assert!(close(curve.k_value.expect("a K value"), 200.0 / 7.5, 1e-12));
    // The high point: the grade runs out 66.667 m after the start of the
    // curve, and the level there is 108.333 m.
    let extreme = curve.extreme.expect("a high point");
    assert!(extreme.high);
    assert!(close(extreme.chainage, 300.0 + 200.0 / 3.0, 1e-9));
    assert!(close(extreme.level, 108.3333333333333, 1e-9));
}

#[test]
fn the_level_of_a_crest_is_worked_out_by_hand() {
    let design = profile(
        "crest",
        vec![[0.0, 100.0], [400.0, 110.0], [800.0, 90.0]],
        vec![Crest::Length(200.0)],
    );
    let built = vertical::build(&design).expect("the profile should build");
    // On the first grade.
    assert!(close(built.level_at(0.0).expect("a level"), 100.0, 1e-9));
    assert!(close(built.level_at(250.0).expect("a level"), 106.25, 1e-9));
    // At the start of the curve.
    assert!(close(built.level_at(300.0).expect("a level"), 107.5, 1e-9));
    // At the point of inflection the curve is 1.875 m below the tangent.
    assert!(close(built.level_at(400.0).expect("a level"), 108.125, 1e-9));
    // At the high point.
    assert!(close(
        built.level_at(300.0 + 200.0 / 3.0).expect("a level"),
        108.3333333333333,
        1e-9
    ));
    // At the end of the curve.
    assert!(close(built.level_at(500.0).expect("a level"), 105.0, 1e-9));
    // On the second grade.
    assert!(close(built.level_at(800.0).expect("a level"), 90.0, 1e-9));
    // Past the end of the profile there is no answer.
    assert!(built.level_at(900.0).is_err());
}

#[test]
fn a_sag_has_a_low_point_where_the_hand_work_says() {
    // Down at 2.5 per cent, then up at 2.5 per cent.
    let design = profile(
        "sag",
        vec![[0.0, 100.0], [400.0, 90.0], [800.0, 100.0]],
        vec![Crest::Length(200.0)],
    );
    let built = vertical::build(&design).expect("the profile should build");
    let curve = &built.curves[0];
    assert!(close(curve.start_chainage, 300.0, 1e-12));
    assert!(close(curve.end_chainage, 500.0, 1e-12));
    assert!(close(curve.level_start, 92.5, 1e-12));
    assert!(close(curve.level_end, 92.5, 1e-12));
    assert!(close(curve.k_value.expect("a K value"), 40.0, 1e-12));
    // The low point is at the point of inflection, where the grade is
    // nothing, and the level there is 91.25 m.
    let extreme = curve.extreme.expect("a low point");
    assert!(!extreme.high);
    assert!(close(extreme.chainage, 400.0, 1e-9));
    assert!(close(extreme.level, 91.25, 1e-9));
    assert!(close(built.level_at(400.0).expect("a level"), 91.25, 1e-9));
}

#[test]
fn an_asymmetric_curve_has_its_own_lengths_either_side() {
    let design = profile(
        "asymmetric",
        vec![[0.0, 100.0], [400.0, 110.0], [800.0, 90.0]],
        vec![Crest::Asymmetric {
            before: 60.0,
            after: 140.0,
        }],
    );
    let built = vertical::build(&design).expect("the profile should build");
    let curve = &built.curves[0];
    assert_eq!(curve.kind, CurveKind::Asymmetric);
    assert!(close(curve.start_chainage, 340.0, 1e-12));
    assert!(close(curve.end_chainage, 540.0, 1e-12));
    assert!(close(curve.level_start, 108.5, 1e-12));
    assert!(close(curve.level_end, 103.0, 1e-12));
    // The grade at the point of inflection keeps the level the same on both
    // sides: (2.5 times 60 minus 5 times 140) over 200 is -2.75.
    assert!(close(curve.mid_grade, -2.75, 1e-12));
    // The K value either side.
    assert!(close(curve.k_before.expect("a K value"), 60.0 / 5.25, 1e-12));
    assert!(close(curve.k_after.expect("a K value"), 140.0 / 2.25, 1e-12));
    assert!(close(curve.k_value.expect("a K value"), 200.0 / 7.5, 1e-12));
    // The high point is 28.571 m after the start of the curve.
    let extreme = curve.extreme.expect("a high point");
    assert!(extreme.high);
    assert!(close(extreme.chainage, 340.0 + 200.0 / 7.0, 1e-9));
    assert!(close(extreme.level, 108.8571428571429, 1e-9));
    // The level is the same from both sides of the point of inflection:
    // the curve is 5.25 per cent down over the 60 m, so it is 1.575 m below
    // the tangent at the point of inflection.
    let level = built.level_at(400.0).expect("a level");
    assert!(close(level, 110.0 - 5.25 * 60.0 / 200.0, 1e-9));
}

#[test]
fn a_circular_curve_joins_its_tangents_and_turns_at_its_own_rate() {
    let design = profile(
        "circular",
        vec![[0.0, 100.0], [400.0, 110.0], [800.0, 100.0]],
        // The number of a circular curve is its radius, as the design file
        // and the drawing give it: the radius that makes it 200 m long along
        // the chainage, the slope turning from 2.5 to minus 2.5 per cent.
        vec![Crest::Circular(200.0 / (2.0 * 0.025 / (1.0f64 + 0.025 * 0.025).sqrt()))],
    );
    let built = vertical::build(&design).expect("the profile should build");
    let curve = &built.curves[0];
    assert_eq!(curve.kind, CurveKind::Circular);
    // The curve is 200 m long along the chainage and takes half of it either
    // side of the point of inflection, because the tangents are the same
    // shape either way.
    assert!(close(curve.start_chainage, 300.0, 1e-6));
    assert!(close(curve.end_chainage, 500.0, 1e-6));
    // The radius is the one asked for: 4001.250 m.
    let sine = 0.025f64 / (1.0 + 0.025f64 * 0.025f64).sqrt();
    let expected_radius = 200.0 / (2.0 * sine);
    assert!(close(expected_radius, 4001.2500, 1e-3));
    assert!(close(curve.radius.expect("a radius"), expected_radius, 1e-6));
    // The level at the ends follows the tangents.
    assert!(close(curve.level_start, 107.5, 1e-6));
    assert!(close(curve.level_end, 107.5, 1e-6));
    // The high point is at the point of inflection, because the tangents
    // are the same shape either way.
    let extreme = curve.extreme.expect("a high point");
    assert!(extreme.high);
    assert!(close(extreme.chainage, 400.0, 1e-9));
    assert!(close(extreme.level, 108.7498, 1e-4));
    // The level at the point of inflection is the same as the high point,
    // because the slope there is almost nothing.
    assert!(close(built.level_at(400.0).expect("a level"), 108.7498, 1e-4));
    // The level is the same either side of the high point.
    assert!(close(
        built.level_at(350.0).expect("a level"),
        built.level_at(450.0).expect("a level"),
        1e-9
    ));
    // The curve is a circle, so every point of it is the same distance from
    // the centre, which is straight below the high point.
    let radius = curve.radius.expect("a radius");
    let extreme = curve.extreme.expect("a high point");
    for step in 0..20 {
        let chainage = 300.0 + step as f64 * 10.0;
        let level = built.level_at(chainage).expect("a level");
        let along = chainage - extreme.chainage;
        let across = level - (extreme.level - radius);
        let from_centre = (across * across + along * along).sqrt();
        assert!(
            close(from_centre, radius, 1e-3),
            "the point should be on the circle"
        );
    }
}

#[test]
fn a_profile_may_begin_before_the_alignment_and_end_after_it() {
    let design = profile(
        "long",
        vec![[-100.0, 98.0], [400.0, 110.0], [900.0, 96.0]],
        vec![Crest::Length(200.0)],
    );
    let built = vertical::build(&design).expect("the profile should build");
    assert!(close(built.start_chainage, -100.0, 1e-12));
    assert!(close(built.end_chainage, 900.0, 1e-12));
    // The levels are there before the alignment starts and after it ends.
    assert!(close(built.level_at(-100.0).expect("a level"), 98.0, 1e-9));
    assert!(close(built.level_at(900.0).expect("a level"), 96.0, 1e-9));
    // The grade before the alignment: (110 - 98) over 500 is 2.4 per cent.
    assert!(close(built.grades[0].percent, 2.4, 1e-12));
}

#[test]
fn a_profile_with_no_curve_has_a_break_in_the_grade() {
    let design = profile(
        "broken",
        vec![[0.0, 100.0], [400.0, 110.0], [800.0, 90.0]],
        vec![Crest::None],
    );
    let built = vertical::build(&design).expect("the profile should build");
    assert!(built.curves.is_empty());
    // The level is the level of the tangents all the way.
    assert!(close(built.level_at(400.0).expect("a level"), 110.0, 1e-9));
    assert!(close(built.level_at(300.0).expect("a level"), 107.5, 1e-9));
}

#[test]
fn the_key_points_of_a_profile_are_the_ends_of_the_curves_and_the_high_point() {
    let design = profile(
        "crest",
        vec![[0.0, 100.0], [400.0, 110.0], [800.0, 90.0]],
        vec![Crest::Length(200.0)],
    );
    let built = vertical::build(&design).expect("the profile should build");
    let points = built.key_points();
    assert_eq!(points.len(), 3);
    assert_eq!(points[0].name, "PVC");
    assert!(close(points[0].chainage, 300.0, 1e-9));
    assert!(close(points[0].level, 107.5, 1e-9));
    assert_eq!(points[1].name, "PVT");
    assert!(close(points[1].chainage, 500.0, 1e-9));
    assert_eq!(points[2].name, "HIGH");
    assert!(close(points[2].chainage, 300.0 + 200.0 / 3.0, 1e-9));
}

#[test]
fn silly_profiles_are_refused() {
    // Not enough points of inflection.
    let one = profile("short", vec![[0.0, 100.0]], Vec::new());
    assert_eq!(vertical::build(&one), Err(vertical::Error::TooFewPoints));
    // The wrong number of curves.
    let wrong = profile(
        "wrong",
        vec![[0.0, 100.0], [400.0, 110.0], [800.0, 90.0]],
        Vec::new(),
    );
    assert_eq!(
        vertical::build(&wrong),
        Err(vertical::Error::CurveCount {
            curves: 0,
            points: 3
        })
    );
    // The points do not run in order.
    let backwards = profile(
        "backwards",
        vec![[400.0, 110.0], [0.0, 100.0], [800.0, 90.0]],
        vec![Crest::None],
    );
    assert_eq!(vertical::build(&backwards), Err(vertical::Error::OutOfOrder));
    // A curve of no length.
    let no_length = profile(
        "no length",
        vec![[0.0, 100.0], [400.0, 110.0], [800.0, 90.0]],
        vec![Crest::Length(0.0)],
    );
    assert_eq!(
        vertical::build(&no_length),
        Err(vertical::Error::BadLength(0.0))
    );
    // No change of grade at the point of inflection.
    let no_change = profile(
        "no change",
        vec![[0.0, 100.0], [400.0, 105.0], [800.0, 110.0]],
        vec![Crest::Circular(200.0)],
    );
    assert_eq!(
        vertical::build(&no_change),
        Err(vertical::Error::NoDeflection)
    );
}
