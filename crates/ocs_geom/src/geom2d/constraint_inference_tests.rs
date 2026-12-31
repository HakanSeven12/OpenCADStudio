//! Relations found in drawn outlines.

use super::constraint_inference::{infer_constraints, infer_constraints_with_settings, Endpoint, InferenceKind, InferenceSettings, InferredConstraint, ParametricPrimitive};
use super::{Arc, Circle, Line, Tolerance};
use std::f64::consts::FRAC_PI_2;
use InferredConstraint::*;

fn line(start: [f64; 2], end: [f64; 2]) -> ParametricPrimitive {
    ParametricPrimitive::Line(Line { start, end })
}

fn circle(centre: [f64; 2], radius: f64) -> ParametricPrimitive {
    ParametricPrimitive::Circle(Circle { centre, radius })
}

fn arc(centre: [f64; 2], radius: f64, start_angle: f64, end_angle: f64) -> ParametricPrimitive {
    ParametricPrimitive::Arc(Arc { centre, radius, start_angle, end_angle })
}

fn only(kinds: &[InferenceKind]) -> InferenceSettings {
    InferenceSettings { priority: kinds.to_vec(), ..InferenceSettings::default() }
}

#[test]
fn a_slot_end_is_tangent_and_joined() {
    let slot = [line([0.0, 0.0], [10.0, 0.0]), arc([10.0, 5.0], 5.0, -FRAC_PI_2, FRAC_PI_2), line([10.0, 10.0], [0.0, 10.0])];
    let found = infer_constraints(&slot, Tolerance::new(1e-6), 1e-6);
    let joined = |first| Coincident { first, first_endpoint: Endpoint::End, second: first + 1, second_endpoint: Endpoint::Start };
    // The two sides are both level, so that they are parallel goes without saying.
    let want = [
        joined(0),
        joined(1),
        Tangent { first: 0, second: 1 },
        Tangent { first: 1, second: 2 },
        Horizontal { entity: 0 },
        Horizontal { entity: 2 },
        Equal { first: 0, second: 2 },
    ];
    assert_eq!(found, want);
    assert!(infer_constraints_with_settings(&slot, &InferenceSettings { distance_tolerance: -1.0, ..InferenceSettings::default() }).is_empty());
    assert!(infer_constraints_with_settings(&slot, &InferenceSettings { angle_tolerance_radians: f64::NAN, ..InferenceSettings::default() }).is_empty());
}

#[test]
fn sloping_lines_are_told_apart() {
    let lines = [line([0.0, 0.0], [3.0, 4.0]), line([0.0, 0.0], [-4.0, 3.0]), line([10.0, 0.0], [13.0, 4.0]), line([6.0, 8.0], [9.0, 12.0])];
    let kinds = only(&[InferenceKind::Perpendicular, InferenceKind::Collinear, InferenceKind::Parallel]);
    let rest = [Collinear { first: 0, second: 3 }, Parallel { first: 0, second: 2 }, Parallel { first: 2, second: 3 }];
    let square = |first, second| Perpendicular { first, second };
    assert_eq!(infer_constraints_with_settings(&lines, &kinds), [&[square(0, 1)], &rest[..]].concat());
    let apart = InferenceSettings { perpendicular_must_intersect: false, ..kinds };
    assert_eq!(infer_constraints_with_settings(&lines, &apart), [&[square(0, 1), square(1, 2), square(1, 3)], &rest[..]].concat());
}

#[test]
fn circles_touch_from_outside_and_inside() {
    let round = [circle([0.0, 0.0], 5.0), circle([8.0, 0.0], 3.0), circle([2.0, 0.0], 3.0), arc([0.0, 0.0], 2.0, 0.0, 1.0)];
    let kinds = only(&[InferenceKind::Tangent, InferenceKind::Concentric, InferenceKind::Equal]);
    let touch = |first, second| Tangent { first, second };
    let want = [touch(0, 1), touch(0, 2), touch(1, 2), Concentric { first: 0, second: 3 }, Equal { first: 1, second: 2 }];
    assert_eq!(infer_constraints_with_settings(&round, &kinds), want);

    // An arc whose circle touches where the arc is not drawn, and one that ends there.
    let away = [circle([0.0, 0.0], 5.0), arc([8.0, 0.0], 3.0, -FRAC_PI_2, FRAC_PI_2)];
    assert!(infer_constraints_with_settings(&away, &kinds).is_empty());
    let loose = InferenceSettings { tangent_must_share_point: false, ..kinds.clone() };
    assert_eq!(infer_constraints_with_settings(&away, &loose), [touch(0, 1)]);
    let ending = [arc([8.0, 0.0], 3.0, FRAC_PI_2, std::f64::consts::PI), circle([0.0, 0.0], 5.0)];
    assert_eq!(infer_constraints_with_settings(&ending, &kinds), [touch(0, 1)]);
}
