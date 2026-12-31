// Tests for angular_uni.
use super::*;

use super::format_angular_value;

fn style(dimaunit: i16, dimadec: i16) -> DimStyle {
    let mut s = DimStyle::standard();
    s.dimaunit = dimaunit;
    s.dimadec = dimadec;
    s
}

// DIMAUNIT 4 is Surveyor's units. It used to fall through to the decimal
// branch, so an angular dimension in a drawing authored with surveyor
// units read as plain degrees while AUNITS=4 elsewhere wrote a bearing.
#[test]
fn surveyor_units_write_a_bearing() {
    assert_eq!(
        format_angular_value(45.0, Some(&style(4, 0))),
        "N 45\u{b0}0'0\" E"
    );
    assert_eq!(
        format_angular_value(135.0, Some(&style(4, 0))),
        "N 45\u{b0}0'0\" W"
    );
    assert_eq!(
        format_angular_value(200.0, Some(&style(4, 0))),
        "S 70\u{b0}0'0\" W"
    );
    assert_eq!(
        format_angular_value(300.0, Some(&style(4, 0))),
        "S 30\u{b0}0'0\" E"
    );
    // A hair under a cardinal must not quote a quarter-turn bearing.
    assert_eq!(format_angular_value(89.99999, Some(&style(4, 0))), "N");
    assert_eq!(format_angular_value(90.0, Some(&style(4, 0))), "N");
    assert_eq!(format_angular_value(0.0, Some(&style(4, 0))), "E");
}

// The other unit formats are untouched.
#[test]
fn other_angular_units_unchanged() {
    assert_eq!(
        format_angular_value(45.5, Some(&style(1, 0))),
        "45\u{b0}30'0\""
    );
    assert_eq!(format_angular_value(90.0, Some(&style(2, 1))), "100.0g");
}

// An angle halfway between two printed values rounds away from zero, as
// linear dimension values do; Rust's formatter rounds such a tie to even,
// so a 22.5° bend read 22° at DIMADEC 0 while a 2.5 length read 3.
#[test]
fn decimal_angle_ties_round_away_from_zero() {
    assert_eq!(format_angular_value(22.5, Some(&style(0, 0))), "23\u{b0}");
    assert_eq!(format_angular_value(112.5, Some(&style(0, 0))), "113\u{b0}");
    assert_eq!(
        format_angular_value(12.25, Some(&style(0, 1))),
        "12.3\u{b0}"
    );
    assert_eq!(format_angular_value(67.5, Some(&style(0, 0))), "68\u{b0}");
    assert_eq!(format_angular_value(22.4, Some(&style(0, 0))), "22\u{b0}");
    assert_eq!(format_angular_value(2.25, Some(&style(2, 0))), "3g");
}

// The tie reaches the dimension text of a drawn 22.5° angle.
#[test]
fn drawn_angle_on_a_tie_rounds_up() {
    use document::entities::DimensionAngular3Pt;
    let (sin, cos) = 22.5f64.to_radians().sin_cos();
    let dim = Dimension::Angular3Pt(DimensionAngular3Pt {
        angle_vertex: Vector3::new(0.0, 0.0, 0.0),
        first_point: Vector3::new(10.0, 0.0, 0.0),
        second_point: Vector3::new(10.0 * cos, 10.0 * sin, 0.0),
        definition_point: Vector3::new(8.0, 1.5, 0.0),
        ..Default::default()
    });
    let (value, _) = dimension_text_parts(&dim, Some(&style(0, 0))).unwrap();
    assert_eq!(value, "23\u{b0}");
}

// A DWG keeps the arc point of a two-line angle without a height. With the
// lines above zero the arc still has the radius seen from above (#6423).
#[test]
fn an_angle_above_zero_keeps_the_radius_of_its_arc() {
    use document::entities::DimensionAngular2Ln;
    let angle = DimensionAngular2Ln {
        first_point: Vector3::new(5.0, 0.0, 165.0),
        second_point: Vector3::new(10.0, 0.0, 165.0),
        angle_vertex: Vector3::new(0.0, 5.0, 165.0),
        definition_point: Vector3::new(0.0, 10.0, 165.0),
        dimension_arc: Vector3::new(6.0, 8.0, 0.0),
        ..Default::default()
    };
    let (_, _, _, radius) = angular_dimension_frame(&Dimension::Angular2Ln(angle)).unwrap();
    assert!((radius - 10.0).abs() < 1e-4, "{radius}");
}
