//! DIMBASELINE from an ordinate dimension drawn in a rotated UCS.

use super::*;

/// The UCS the source dimension was drawn in, in degrees. A quarter or half
/// turn would hide a sign error in the turn, which only shows at other angles.
const UCS: f64 = 30.0;

fn ucs_axes() -> (Vector3, Vector3) {
    let (sin, cos) = UCS.to_radians().sin_cos();
    (Vector3::new(cos, sin, 0.0), Vector3::new(-sin, cos, 0.0))
}

/// A point given in the UCS, in the world.
fn at(x: f64, y: f64) -> Vector3 {
    let (x_axis, y_axis) = ucs_axes();
    x_axis * x + y_axis * y
}

/// A point in the world, in the UCS.
fn in_ucs(value: Vector3) -> (f64, f64) {
    let (x_axis, y_axis) = ucs_axes();
    (value.dot(&x_axis), value.dot(&y_axis))
}

/// An ordinate at UCS (10, 5) from the origin, its leader 20 out along the
/// axis it reads across.
fn source(is_x: bool) -> EntityType {
    let leader = if is_x { at(10.0, 25.0) } else { at(30.0, 5.0) };
    let mut dimension = DimensionOrdinate::new(at(10.0, 5.0), leader, is_x);
    dimension.base.horizontal_direction = -UCS.to_radians();
    dimension.refresh_measurement();
    EntityType::Dimension(Box::new(Dimension::Ordinate(dimension)))
}

/// The next ordinate, for a feature at UCS (40, 15).
fn next(is_x: bool) -> DimensionOrdinate {
    let mut command = DimBaselineCommand::new(None, 3.75, false);
    assert!(command.install_base(&source(is_x), None));
    let feature = at(40.0, 15.0);
    match command.build_dimension(DVec3::new(feature.x, feature.y, feature.z)) {
        Some(Dimension::Ordinate(dimension)) => dimension,
        _ => panic!("DIMBASELINE built no ordinate"),
    }
}

fn assert_leader(dimension: &DimensionOrdinate, expected: (f64, f64), what: &str) {
    let (x, y) = in_ucs(dimension.leader_endpoint);
    assert!(
        (x - expected.0).abs() < 1.0e-9 && (y - expected.1).abs() < 1.0e-9,
        "{what} in UCS {UCS}: leader ends at UCS ({x:.3}, {y:.3}), expected ({}, {})",
        expected.0,
        expected.1
    );
}

#[test]
fn x_ordinate_leader_ends_on_the_source_line_in_its_ucs() {
    assert_leader(&next(true), (40.0, 25.0), "X ordinate");
}

#[test]
fn y_ordinate_leader_ends_on_the_source_line_in_its_ucs() {
    assert_leader(&next(false), (30.0, 15.0), "Y ordinate");
}
