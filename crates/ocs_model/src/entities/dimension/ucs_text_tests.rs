// A dimension drawn in a rotated UCS records that UCS in its horizontal
// direction (group 51): the negative of the UCS X axis angle. Its text reads
// upright in that UCS, not in the world, and DIMTIH/DIMTOH text lies along the
// UCS X axis. Angles below were read from dimensions drawn in UCSs turned by
// 90, 180 and 274.2 degrees. In the world too, the text reads upright
// whatever turn its angle is stored in.
use super::*;

use std::f64::consts::PI;

fn deg(angle: f64) -> f64 {
    angle.to_degrees().rem_euclid(360.0)
}

fn assert_angle(actual: f64, expected_deg: f64, what: &str) {
    let diff = (deg(actual) - expected_deg).rem_euclid(360.0);
    assert!(
        diff < 0.05 || diff > 359.95,
        "{what}: text at {:.2} degrees, expected {expected_deg}",
        deg(actual)
    );
}

/// An aligned dimension from the origin along `angle_deg`, drawn in a UCS
/// whose X axis is at `ucs_deg`.
fn aligned(angle_deg: f64, ucs_deg: f64) -> Dimension {
    let (s, c) = angle_deg.to_radians().sin_cos();
    let mut d = DimensionAligned::new(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(20.0 * c, 20.0 * s, 0.0),
    );
    d.definition_point = Vector3::new(20.0 * c - 10.0 * s, 20.0 * s + 10.0 * c, 0.0);
    d.base.horizontal_direction = -ucs_deg.to_radians();
    Dimension::Aligned(d)
}

#[test]
fn aligned_text_reads_upright_in_the_ucs_it_was_drawn_in() {
    // Along world +X in a UCS turned half a turn: upright there is 180.
    assert_angle(
        dimension_text_rotation(&aligned(0.0, 180.0), None, None),
        180.0,
        "UCS 180",
    );
    // Along -4.4 degrees in a UCS at 85.8 degrees: 175.6.
    assert_angle(
        dimension_text_rotation(&aligned(-4.4, 85.8), None, None),
        175.6,
        "UCS 85.8",
    );
    // Along 170 degrees in a UCS at 90 (80 degrees in it): 170.
    assert_angle(
        dimension_text_rotation(&aligned(170.0, 90.0), None, None),
        170.0,
        "UCS 90",
    );
    // Drawn in the world, text keeps reading left to right.
    assert_angle(
        dimension_text_rotation(&aligned(180.0, 0.0), None, None),
        0.0,
        "world",
    );
}

#[test]
fn rotated_linear_text_reads_upright_in_its_ucs() {
    let mut d =
        DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(20.0, 0.0, 0.0));
    d.rotation = PI / 2.0;
    d.definition_point = Vector3::new(-10.0, 0.0, 0.0);
    d.base.horizontal_direction = -(274.2f64).to_radians();
    // Vertical in a UCS at 274.2: 90 degrees in the world is 175.8 in that
    // UCS, which reads upright turned to -4.2, so 270 in the world.
    assert_angle(
        dimension_text_rotation(&Dimension::Linear(d), None, None),
        270.0,
        "UCS 274.2",
    );
}

#[test]
fn text_square_to_the_ucs_axis_reads_bottom_to_top() {
    // A linear dimension at 4.2 degrees in a UCS at 274.2 runs at 90 degrees
    // in that UCS; read from the file, the two angles add up a hair past it.
    let mut d =
        DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(20.0, 0.0, 0.0));
    d.rotation = 4.200000000000017f64.to_radians();
    d.definition_point = Vector3::new(0.0, 10.0, 0.0);
    d.base.horizontal_direction = 85.80000000000001f64.to_radians();
    assert_angle(
        dimension_text_rotation(&Dimension::Linear(d), None, None),
        4.2,
        "UCS 274.2",
    );
}

#[test]
fn linear_text_reads_upright_whatever_turn_its_angle_is_stored_in() {
    // A linear dimension stores its angle as 0-360 degrees.
    let mut d =
        DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(20.0, 0.0, 0.0));
    d.rotation = 341.2f64.to_radians();
    d.definition_point = Vector3::new(0.0, 10.0, 0.0);
    assert_angle(
        dimension_text_rotation(&Dimension::Linear(d), None, None),
        341.2,
        "341.2",
    );
}

#[test]
fn radius_pointing_up_reads_bottom_to_top() {
    // A hair past 90 degrees, as a file rounds it.
    let mut r = DimensionRadius::new(
        Vector3::new(563.7287497717969, 444.2716116078532, 0.0),
        Vector3::new(563.7287497473478, 464.2716108580403, 0.0),
    );
    r.base.text_middle_point = Vector3::new(563.7, 454.3, 0.0);
    assert_angle(
        dimension_text_rotation(&Dimension::Radius(r), None, None),
        90.0,
        "radius up",
    );
}

#[test]
fn horizontal_text_lies_along_the_ucs_x_axis() {
    let mut style = DimStyle::standard();
    style.dimtih = true;
    style.dimtoh = true;
    for (ucs, expected) in [(90.0, 90.0), (180.0, 180.0), (274.2, 274.2)] {
        assert_angle(
            dimension_text_rotation(&aligned(60.0, ucs), Some(&style), None),
            expected,
            &format!("DIMTIH in UCS {ucs}"),
        );
    }
}

#[test]
fn text_above_the_line_sits_on_the_side_its_letters_stand_on() {
    let mut style = DimStyle::standard();
    style.dimtad = 1;
    style.dimgap = 0.625;
    style.dimtxt = 2.5;
    // Along world +X with the line at y = 10, in a UCS turned half a turn:
    // the text reads upside down in the world and stands below the line.
    let dim = aligned(0.0, 180.0);
    let text = dimension_text_pos_f64(&dim, Some(&style), 2.5, 1.0, None);
    assert!(
        text.y < 10.0,
        "text above its line in the UCS is below it in the world: y {}",
        text.y
    );
    let world = aligned(0.0, 0.0);
    let text = dimension_text_pos_f64(&world, Some(&style), 2.5, 1.0, None);
    assert!(
        text.y > 10.0,
        "drawn in the world the text stays above: y {}",
        text.y
    );
}
