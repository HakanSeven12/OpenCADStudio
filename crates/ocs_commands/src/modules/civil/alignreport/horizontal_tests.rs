//! The horizontal geometry: straight, arc, spiral, and the two questions a
//! surveyor asks of a point.

use ocs_survey::alignment_in::{Alignment, Corner, StationEquation};
use super::horizontal::{self, ElementKind, Side};
use super::spiral;

/// An alignment made of vertices and corners.
fn alignment(vertices: Vec<[f64; 2]>, corners: Vec<Corner>) -> Alignment {
    Alignment {
        name: "test alignment".to_string(),
        start_chainage: 0.0,
        equations: Vec::new(),
        vertices,
        first_arc: None,
        corners,
        profiles: Vec::new(),
    }
}

/// True when two numbers are the same to within a tolerance.
fn close(first: f64, second: f64, tolerance: f64) -> bool {
    (first - second).abs() <= tolerance
}

#[test]
fn a_straight_has_the_length_and_the_bearing_worked_out_by_hand() {
    // 100 m due east, on real coordinates.
    let design = alignment(
        vec![[500000.0, 6900000.0], [500100.0, 6900000.0]],
        Vec::new(),
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    assert!(close(built.length, 100.0, 1e-9));
    assert_eq!(built.elements.len(), 1);
    assert!(close(built.start[0], 500000.0, 1e-9));
    assert!(close(built.start[1], 6900000.0, 1e-9));
    assert!(close(built.end[0], 500100.0, 1e-9));
    assert!(close(built.end[1], 6900000.0, 1e-9));
    // Due east is a bearing of 90 degrees.
    let bearing = built.elements[0].bearing_in.to_degrees();
    assert!(close(bearing, 90.0, 1e-9));
    assert_eq!(built.elements[0].side(), Side::None);
    assert_eq!(built.elements[0].radius(), None);
}

#[test]
fn a_point_on_a_straight_is_where_the_hand_work_says() {
    let design = alignment(
        vec![[500000.0, 6900000.0], [500100.0, 6900000.0]],
        Vec::new(),
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    // The middle of the straight.
    let point = built.point_at(50.0, 0.0).expect("a point on the line");
    assert!(close(point.easting, 500050.0, 1e-9));
    assert!(close(point.northing, 6900000.0, 1e-9));
    assert!(close(point.bearing.to_degrees(), 90.0, 1e-9));
    assert_eq!(point.radius, None);
    // Ten metres to the right of a line running east is ten metres south.
    let right = built.point_at(50.0, 10.0).expect("a point off the line");
    assert!(close(right.northing, 6899990.0, 1e-9));
    assert!(close(right.easting, 500050.0, 1e-9));
    // Ten metres to the left is ten metres north.
    let left = built.point_at(50.0, -10.0).expect("a point off the line");
    assert!(close(left.northing, 6900010.0, 1e-9));
}

#[test]
fn an_arc_has_the_tangent_lengths_and_the_arc_worked_out_by_hand() {
    // In at 500200 east 6900000, round a corner of 90 degrees to the left
    // on a radius of 50 m, and away north again.
    let design = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        vec![Corner::Arc(50.0)],
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    assert_eq!(built.elements.len(), 3);
    let corner = &built.corners[0];
    // The tangent length of a 90 degree corner on radius 50 is 50 m.
    assert!(close(corner.tangent_in.expect("a tangent"), 50.0, 1e-9));
    assert!(close(corner.tangent_out.expect("a tangent"), 50.0, 1e-9));
    assert!(close(corner.deflection.to_degrees(), 90.0, 1e-9));
    assert_eq!(corner.side, Side::Left);
    // The arc itself: radius 50, a quarter of a circle.
    let arc = match built.elements[1].kind {
        ElementKind::Arc(arc) => arc,
        _ => panic!("the middle element should be an arc"),
    };
    assert!(close(arc.radius, 50.0, 1e-9));
    assert!(close(built.elements[1].length, 50.0 * std::f64::consts::FRAC_PI_2, 1e-9));
    // The tangent points: 50 m before the corner and 50 m after it.
    assert!(close(built.elements[1].start[0], 500150.0, 1e-9));
    assert!(close(built.elements[1].start[1], 6900000.0, 1e-9));
    assert!(close(built.elements[1].end[0], 500200.0, 1e-9));
    assert!(close(built.elements[1].end[1], 6900050.0, 1e-9));
    // The whole run: 150 m, the arc, then 150 m.
    assert!(close(
        built.length,
        150.0 + 50.0 * std::f64::consts::FRAC_PI_2 + 150.0,
        1e-9
    ));
    // The centre of the arc is 50 m to the left of the tangent point.
    assert!(close(arc.centre[0], 500150.0, 1e-9));
    assert!(close(arc.centre[1], 6900050.0, 1e-9));
    // The end of the alignment is the last vertex.
    assert!(close(built.end[0], 500200.0, 1e-9));
    assert!(close(built.end[1], 6900200.0, 1e-9));
}

#[test]
fn the_bearings_of_an_arc_run_from_the_straight_into_the_straight() {
    let design = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        vec![Corner::Arc(50.0)],
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    assert!(close(built.elements[0].bearing_out.to_degrees(), 90.0, 1e-9));
    assert!(close(built.elements[1].bearing_in.to_degrees(), 90.0, 1e-9));
    // A quarter turn to the left takes the bearing from 90 to 0.
    assert!(close(built.elements[1].bearing_out.to_degrees(), 0.0, 1e-9));
    assert!(close(built.elements[2].bearing_out.to_degrees(), 0.0, 1e-9));
}

#[test]
fn a_point_on_the_arc_is_where_the_hand_work_says() {
    let design = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        vec![Corner::Arc(50.0)],
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    // Half way along the arc the bearing has turned through 45 degrees.
    let point = built.point_at_along(150.0 + 50.0 * std::f64::consts::FRAC_PI_4, 0.0)
        .expect("a point on the arc");
    let root = 2.0f64.sqrt();
    // The centre is at 500150, 6900050 and the radius is 50.
    assert!(close(
        point.easting,
        500150.0 + 50.0 * (root / 2.0),
        1e-9
    ));
    assert!(close(
        point.northing,
        6900050.0 - 50.0 * (root / 2.0),
        1e-9
    ));
    assert!(close(point.bearing.to_degrees(), 45.0, 1e-9));
    assert!(close(point.radius.expect("a radius"), 50.0, 1e-9));
    // Ten metres to the right of the arc is ten metres further out.
    let right = built
        .point_at_along(150.0 + 50.0 * std::f64::consts::FRAC_PI_4, 10.0)
        .expect("a point off the arc");
    assert!(close(
        right.easting,
        500150.0 + 60.0 * (root / 2.0),
        1e-9
    ));
    assert!(close(right.radius.expect("a radius"), 60.0, 1e-9));
}

#[test]
fn a_spiral_arc_spiral_joins_up_with_the_straights() {
    // A 90 degree corner with 30 m spirals either side of a 100 m radius arc.
    let design = alignment(
        vec![
            [500000.0, 6900000.0],
            [500300.0, 6900000.0],
            [500300.0, 6900300.0],
        ],
        vec![Corner::Spiral {
            spiral_in: 30.0,
            radius: 100.0,
            spiral_out: 30.0,
        }],
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    // Straight, spiral in, arc, spiral out, straight.
    assert_eq!(built.elements.len(), 5);
    let corner = &built.corners[0];
    assert!(close(corner.deflection.to_degrees(), 90.0, 1e-9));
    // The corner is symmetric, so the tangent lengths are the same.
    let tangent_in = corner.tangent_in.expect("a tangent");
    let tangent_out = corner.tangent_out.expect("a tangent");
    assert!(close(tangent_in, tangent_out, 1e-6));
    // The spiral starts on the incoming tangent and ends on the outgoing one.
    let spiral_in = &built.elements[1];
    let spiral_out = &built.elements[3];
    assert!(close(spiral_in.start[1], 6900000.0, 1e-9));
    assert!(close(spiral_out.end[0], 500300.0, 1e-9));
    // The headings run on without a break: straight, spiral, arc, spiral.
    for pair in built.elements.windows(2) {
        let difference = (pair[0].bearing_out - pair[1].bearing_in).abs();
        assert!(
            difference < 1e-9,
            "the elements should join: {} and {} differ by {}",
            pair[0].bearing_out.to_degrees(),
            pair[1].bearing_in.to_degrees(),
            difference.to_degrees()
        );
    }
    // The turn of each spiral is the length over twice the radius, and the
    // arc turns what is left of the 90 degrees.
    let spiral_data = match spiral_in.kind {
        ElementKind::Spiral(spiral) => spiral,
        _ => panic!("the second element should be a spiral"),
    };
    assert!(close(spiral_data.length, 30.0, 1e-9));
    assert!(close(spiral_data.turn, 0.15, 1e-9));
    assert!(close(spiral_data.parameter_a, (3000.0f64).sqrt(), 1e-9));
    let arc_length = match built.elements[2].kind {
        ElementKind::Arc(arc) => arc,
        _ => panic!("the third element should be an arc"),
    };
    assert!(close(
        arc_length.turn,
        std::f64::consts::FRAC_PI_2 - 0.3,
        1e-9
    ));
    assert!(close(built.elements[2].length, 100.0 * (std::f64::consts::FRAC_PI_2 - 0.3), 1e-9));
    // The shift of a spiral is about the length squared over twenty four
    // times the radius: 30 squared over 2400 is 0.375 m.
    let shift = corner.shift.expect("a shift");
    assert!(close(shift, 0.375, 0.01));
}

#[test]
fn a_spiral_with_a_small_a_and_a_spiral_with_a_large_a_both_build() {
    let small = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        vec![Corner::Spiral {
            spiral_in: 15.0,
            radius: 40.0,
            spiral_out: 15.0,
        }],
    );
    let built = horizontal::build(&small).expect("the small spiral should build");
    assert_eq!(built.elements.len(), 5);
    let data = match built.elements[1].kind {
        ElementKind::Spiral(spiral) => spiral,
        _ => panic!("the second element should be a spiral"),
    };
    assert!(close(data.parameter_a, (40.0 * 15.0f64).sqrt(), 1e-9));

    let large = alignment(
        vec![
            [500000.0, 6900000.0],
            [500900.0, 6900000.0],
            [500900.0, 6900900.0],
        ],
        vec![Corner::Spiral {
            spiral_in: 120.0,
            radius: 600.0,
            spiral_out: 120.0,
        }],
    );
    let built = horizontal::build(&large).expect("the large spiral should build");
    assert_eq!(built.elements.len(), 5);
    let data = match built.elements[1].kind {
        ElementKind::Spiral(spiral) => spiral,
        _ => panic!("the second element should be a spiral"),
    };
    assert!(close(data.parameter_a, (600.0 * 120.0f64).sqrt(), 1e-9));
    // The spirals of a large A curve run close to the tangent for longer.
    assert!(close(data.turn, 120.0 / (2.0 * 600.0), 1e-9));
}

#[test]
fn the_clothoid_agrees_with_the_fresnel_series_worked_out_by_hand() {
    // A clothoid 30 m long that reaches a radius of 100 m: A squared is
    // 3000. The Fresnel integrals at u = 0.30902 give C = 0.3083248 and
    // S = 0.0154262, so the curve moves 29.9326 along and 1.4976 across.
    let (dx, dy) = spiral::spiral_in_delta(0.0, 3000.0, 30.0, 1.0);
    assert!(close(dx, 29.9326, 1e-4), "along was {dx}");
    assert!(close(dy, 1.4976, 1e-4), "across was {dy}");
}

#[test]
fn the_clothoid_agrees_with_walking_its_curvature_in_small_steps() {
    // The same curve, worked out by turning a little at a time.
    let a_squared = 3000.0;
    let length = 30.0;
    let heading = 0.4;
    let steps = 6000;
    let step = length / steps as f64;
    let mut x = 0.0;
    let mut y = 0.0;
    let mut angle = heading;
    for count in 0..steps {
        let along = (count as f64 + 0.5) * step;
        let curvature = along / a_squared;
        let middle = angle + curvature * step / 2.0;
        x += step * middle.cos();
        y += step * middle.sin();
        angle += curvature * step;
    }
    let (dx, dy) = spiral::spiral_in_delta(heading, a_squared, length, 1.0);
    assert!(close(dx, x, 1e-6), "along was {dx} and {x}");
    assert!(close(dy, y, 1e-6), "across was {dy} and {y}");
    // And the same curve the other way round.
    let (dx, dy) = spiral::spiral_in_delta(heading, a_squared, length, -1.0);
    let mut x = 0.0;
    let mut y = 0.0;
    let mut angle = heading;
    for count in 0..steps {
        let along = (count as f64 + 0.5) * step;
        let curvature = along / a_squared;
        let middle = angle - curvature * step / 2.0;
        x += step * middle.cos();
        y += step * middle.sin();
        angle -= curvature * step;
    }
    assert!(close(dx, x, 1e-6), "along was {dx} and {x}");
    assert!(close(dy, y, 1e-6), "across was {dy} and {y}");
}

#[test]
fn a_chainage_equation_changes_the_chainage_the_surveyor_reads() {
    let mut design = alignment(
        vec![[500000.0, 6900000.0], [500500.0, 6900000.0]],
        Vec::new(),
    );
    design.equations.push(StationEquation {
        along: 200.0,
        ahead: 1000.0,
        increasing: true,
    });
    let built = horizontal::build(&design).expect("the alignment should build");
    assert!(close(built.chainages.chainage_at(0.0), 0.0, 1e-9));
    assert!(close(built.chainages.chainage_at(199.0), 199.0, 1e-9));
    assert!(close(built.chainages.chainage_at(200.0), 1000.0, 1e-9));
    assert!(close(built.chainages.chainage_at(300.0), 1100.0, 1e-9));
    assert!(close(built.chainages.chainage_at(500.0), 1300.0, 1e-9));
    // The equation is in the report with the chainage either side of it.
    assert_eq!(built.chainages.equations.len(), 1);
    let equation = built.chainages.equations[0];
    assert!(close(equation.before, 200.0, 1e-9));
    assert!(close(equation.after, 1000.0, 1e-9));
    assert!(equation.increasing);
}

#[test]
fn an_equation_that_runs_down_gives_the_same_chainage_in_two_places() {
    let mut design = alignment(
        vec![[500000.0, 6900000.0], [500800.0, 6900000.0]],
        Vec::new(),
    );
    design.equations.push(StationEquation {
        along: 500.0,
        ahead: 200.0,
        increasing: false,
    });
    let built = horizontal::build(&design).expect("the alignment should build");
    // The chainage runs on downwards from 200.
    assert!(close(built.chainages.chainage_at(500.0), 200.0, 1e-9));
    assert!(close(built.chainages.chainage_at(600.0), 100.0, 1e-9));
    // Chainage 200 is read in two places: 200 m along, and 500 m along.
    let places = built.chainages.along_of(200.0);
    assert_eq!(places.len(), 2, "chainage 200 should be in two places");
    assert!(close(places[0], 200.0, 1e-9));
    assert!(close(places[1], 500.0, 1e-9));
    // Chainage 100 is read on the way up and again on the way down, because
    // the chainage counts down from 200 past 100.
    let places = built.chainages.along_of(100.0);
    assert_eq!(places.len(), 2, "chainage 100 should be in two places");
    assert!(close(places[0], 100.0, 1e-9));
    assert!(close(places[1], 600.0, 1e-9));
    // Chainage 300 is above the point where the chainage turns, so it is in
    // one place only.
    let places = built.chainages.along_of(300.0);
    assert_eq!(places.len(), 1);
    assert!(close(places[0], 300.0, 1e-9));
    // A chainage that is nowhere on the alignment is not found.
    assert!(built.chainages.along_of(900.0).is_empty());
}

#[test]
fn the_first_and_the_last_chainage_are_answered() {
    let design = alignment(
        vec![[500000.0, 6900000.0], [500100.0, 6900000.0]],
        Vec::new(),
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    let first = built.point_at(0.0, 0.0).expect("the first chainage");
    assert!(close(first.easting, 500000.0, 1e-9));
    assert!(close(first.northing, 6900000.0, 1e-9));
    let last = built.point_at(100.0, 0.0).expect("the last chainage");
    assert!(close(last.easting, 500100.0, 1e-9));
    assert!(close(last.northing, 6900000.0, 1e-9));
    // Just past the end is not on the alignment.
    assert!(built.point_at(100.001, 0.0).is_err());
}

#[test]
fn a_point_beyond_the_end_of_the_alignment_says_so() {
    let design = alignment(
        vec![[500000.0, 6900000.0], [500100.0, 6900000.0]],
        Vec::new(),
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    // Twenty metres past the end, on the line.
    let answer = built
        .chainage_of(500120.0, 6900000.0)
        .expect("an answer should be found");
    assert!(close(answer.chainage, 100.0, 1e-9));
    assert_eq!(answer.beyond, Some(horizontal::Beyond::End));
    // And twenty metres before the start.
    let answer = built
        .chainage_of(499980.0, 6900000.0)
        .expect("an answer should be found");
    assert!(close(answer.chainage, 0.0, 1e-9));
    assert_eq!(answer.beyond, Some(horizontal::Beyond::Start));
}

#[test]
fn the_chainage_of_a_point_is_where_the_hand_work_says() {
    let design = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        vec![Corner::Arc(50.0)],
    );
    let built = horizontal::build(&design).expect("the alignment should build");
    // Half way along the arc.
    let root = 2.0f64.sqrt();
    let easting = 500150.0 + 50.0 * (root / 2.0);
    let northing = 6900050.0 - 50.0 * (root / 2.0);
    let answer = built.chainage_of(easting, northing).expect("an answer");
    assert!(close(
        answer.along,
        150.0 + 50.0 * std::f64::consts::FRAC_PI_4,
        1e-9
    ));
    assert!(close(answer.offset, 0.0, 1e-9));
    assert!(close(answer.distance, 0.0, 1e-9));
    // Twelve metres to the right of the centre line is twelve metres out.
    let answer = built
        .chainage_of(
            500150.0 + 62.0 * (root / 2.0),
            6900050.0 - 62.0 * (root / 2.0),
        )
        .expect("an answer");
    assert!(close(answer.offset, 12.0, 1e-9));
    assert!(close(
        answer.along,
        150.0 + 50.0 * std::f64::consts::FRAC_PI_4,
        1e-9
    ));
}

#[test]
fn an_alignment_that_starts_on_an_arc_builds() {
    let mut design = alignment(
        vec![
            [500000.0, 6900000.0],
            [500100.0, 6900100.0],
            [500200.0, 6900100.0],
        ],
        vec![Corner::Arc(50.0)],
    );
    // The first segment is an arc of radius 100 that turns a quarter turn
    // to the left; the point given is the middle of that arc.
    let middle = 100.0f64 / 2.0f64.sqrt();
    design.first_arc = Some([500000.0 + middle, 6900100.0 - middle]);
    let built = horizontal::build(&design).expect("the alignment should build");
    // The first element is that arc.
    match built.elements[0].kind {
        ElementKind::Arc(arc) => {
            assert!(arc.radius > 0.0);
            assert!(arc.turn.abs() > 0.0);
        }
        _ => panic!("the first element should be an arc"),
    }
    // The corner at the second vertex still joins up.
    for pair in built.elements.windows(2) {
        let difference = (pair[0].bearing_out - pair[1].bearing_in).abs();
        assert!(difference < 1e-9, "the elements should join");
    }
    // The corner at the second vertex is measured from the end of the arc,
    // so the tangent length is 50 m from where the arc ends.
    let corner = &built.corners[0];
    assert!(close(corner.tangent_in.expect("a tangent"), 50.0, 1e-6));
    // The first arc is a quarter turn of radius 100, but the corner at the
    // next vertex takes 50 m off it, which is a turn of 50/100 radians.
    match built.elements[0].kind {
        ElementKind::Arc(arc) => {
            assert!(close(arc.radius, 100.0, 1e-6));
            assert!(close(arc.turn.to_degrees(), 90.0 - 50.0f64.to_degrees() / 100.0, 1e-6));
        }
        _ => panic!("the first element should be an arc"),
    }
}

#[test]
fn corners_to_the_left_and_to_the_right_are_both_handled() {
    let left = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        vec![Corner::Arc(50.0)],
    );
    let built = horizontal::build(&left).expect("the left corner should build");
    assert_eq!(built.corners[0].side, Side::Left);
    assert!(close(built.corners[0].deflection.to_degrees(), 90.0, 1e-9));

    let right = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6899800.0],
        ],
        vec![Corner::Arc(50.0)],
    );
    let built = horizontal::build(&right).expect("the right corner should build");
    assert_eq!(built.corners[0].side, Side::Right);
    assert!(close(built.corners[0].deflection.to_degrees(), -90.0, 1e-9));
    // The tangent points are on the other side of the corner.
    assert!(close(built.elements[1].start[0], 500150.0, 1e-9));
    assert!(close(built.elements[1].end[1], 6899950.0, 1e-9));
    assert!(close(built.elements[1].length, 50.0 * std::f64::consts::FRAC_PI_2, 1e-9));
}

#[test]
fn silly_input_is_refused() {
    // A radius of nothing.
    let zero_radius = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        vec![Corner::Arc(0.0)],
    );
    assert_eq!(
        horizontal::build(&zero_radius),
        Err(horizontal::Error::BadRadius(0.0))
    );
    // Two vertices at the same place.
    let no_length = alignment(
        vec![[500000.0, 6900000.0], [500000.0, 6900000.0]],
        Vec::new(),
    );
    assert_eq!(
        horizontal::build(&no_length),
        Err(horizontal::Error::ZeroLength)
    );
    // A number that is not a number.
    let not_a_number = alignment(
        vec![[f64::NAN, 6900000.0], [500100.0, 6900000.0]],
        Vec::new(),
    );
    assert_eq!(
        horizontal::build(&not_a_number),
        Err(horizontal::Error::NotFinite)
    );
    // The wrong number of corners.
    let wrong_corners = alignment(
        vec![
            [500000.0, 6900000.0],
            [500200.0, 6900000.0],
            [500200.0, 6900200.0],
        ],
        Vec::new(),
    );
    assert_eq!(
        horizontal::build(&wrong_corners),
        Err(horizontal::Error::CornerCount {
            corners: 0,
            vertices: 3
        })
    );
    // Not enough vertices to make an alignment.
    let one_vertex = alignment(vec![[500000.0, 6900000.0]], Vec::new());
    assert_eq!(
        horizontal::build(&one_vertex),
        Err(horizontal::Error::TooFewVertices)
    );
}

/// A simple random number maker, so the test is the same every time.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }
}

/// Walks an alignment made up at random and gives back the largest
/// difference in the station and the offset, and the number of places where
/// the alignment crosses itself.
fn walk(seed: u64) -> Option<(f64, f64, usize)> {
    let mut rng = Rng(seed);
    let mut vertices: Vec<[f64; 2]> = vec![[500000.0, 6900000.0]];
    let mut corners: Vec<Corner> = Vec::new();
    let mut east = 500000.0;
    let mut north = 6900000.0;
    // The turns of the segments, and then the corners between them.
    let mut turns: Vec<f64> = Vec::new();
    for _ in 0..5 {
        let turn = rng.between(-0.6, 0.6);
        let length = rng.between(150.0, 400.0);
        turns.push(turn);
        east += length * turn.cos();
        north += length * turn.sin();
        vertices.push([east, north]);
    }
    // There is a corner at every vertex but the first and the last.
    for count in 0..4 {
        // The deflection at the vertex is the difference between the turn
        // into it and the turn out of it.
        let deflection = (turns[count + 1] - turns[count]).abs();
        let choice = rng.next();
        if choice < 0.4 {
            corners.push(Corner::Arc(rng.between(60.0, 300.0)));
        } else {
            let radius = rng.between(150.0, 500.0);
            // The spirals must not turn more than the corner does, so their
            // length follows the deflection.
            let spiral = (deflection * radius * 0.4).min(60.0);
            corners.push(Corner::Spiral {
                spiral_in: spiral,
                radius,
                spiral_out: spiral,
            });
        }
    }
    let design = alignment(vertices, corners);
    let built = match horizontal::build(&design) {
        Ok(built) => built,
        Err(error) => {
            // A spiral longer than the corner allows cannot be built, and a
            // random alignment sometimes asks for one.
            println!("seed {seed}: the alignment was refused: {error}");
            return None;
        }
    };

    // Walk the centre line and walk it back. Where the alignment crosses
    // itself the same point is in two places, so those are counted apart.
    let mut along = 0.0;
    let mut biggest_station = 0.0f64;
    let mut biggest_offset = 0.0f64;
    let mut crossings = 0;
    while along <= built.length {
        let point = built
            .point_at_along(along, 0.0)
            .expect("a point on the alignment");
        let answer = built
            .chainage_of(point.easting, point.northing)
            .expect("an answer");
        if answer.ambiguous {
            crossings += 1;
            // The other place must be one of the alternatives.
            assert!(!answer.alternatives.is_empty(), "the other place should be listed");
        } else {
            biggest_station = biggest_station.max((answer.along - along).abs());
        }
        assert!(answer.distance < 1e-6, "the point should be on the alignment");
        biggest_offset = biggest_offset.max(answer.offset.abs());
        along += 7.3;
    }
    println!(
        "seed {seed}: the largest difference walking forward and back was {} m in the station and {} m in the offset, with {} places where the alignment crosses itself",
        biggest_station, biggest_offset, crossings
    );
    assert!(biggest_station < 1e-6, "the station was out by {biggest_station}");
    assert!(biggest_offset < 1e-6, "the offset was out by {biggest_offset}");

    // Walk the offsets too, on the straights and the arcs where the answer
    // is exact.
    let mut along = 0.0;
    let mut biggest_offset_station = 0.0f64;
    let mut biggest_offset_value = 0.0f64;
    while along <= built.length {
        let index = built.element_index_at(along).expect("an element");
        if !matches!(built.elements[index].kind, ElementKind::Spiral(_)) {
            let point = built
                .point_at_along(along, 6.0)
                .expect("a point off the alignment");
            let answer = built
                .chainage_of(point.easting, point.northing)
                .expect("an answer");
            biggest_offset_station = biggest_offset_station.max((answer.along - along).abs());
            biggest_offset_value = biggest_offset_value.max((answer.offset - 6.0).abs());
        }
        along += 11.7;
    }
    println!(
        "the largest difference walking the offsets was {} m in the station and {} m in the offset",
        biggest_offset_station, biggest_offset_value
    );
    assert!(
        biggest_offset_station < 1e-6,
        "the station was out by {biggest_offset_station}"
    );
    assert!(
        biggest_offset_value < 1e-6,
        "the offset was out by {biggest_offset_value}"
    );
    Some((biggest_station, biggest_offset, crossings))
}

#[test]
fn walking_forward_and_back_gives_the_same_station() {
    let mut biggest_station = 0.0f64;
    let mut biggest_offset = 0.0f64;
    let mut crossings = 0;
    let mut walked = 0;
    for seed in [20240607u64, 7, 991, 123456789, 555] {
        if let Some((station, offset, crossed)) = walk(seed) {
            biggest_station = biggest_station.max(station);
            biggest_offset = biggest_offset.max(offset);
            crossings += crossed;
            walked += 1;
        }
    }
    println!("{walked} of the 5 alignments were walked; the others were refused");
    println!(
        "over five alignments the largest difference walking forward and back was {} m in the station and {} m in the offset, with {} places where an alignment crosses itself",
        biggest_station, biggest_offset, crossings
    );
    assert!(biggest_station < 1e-6, "the station was out by {biggest_station}");
    assert!(biggest_offset < 1e-6, "the offset was out by {biggest_offset}");
}
