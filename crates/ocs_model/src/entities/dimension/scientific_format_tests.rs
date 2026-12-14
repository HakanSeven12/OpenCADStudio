//! Scientific units (LUNITS 1, DIMLUNIT 1) write the form of the Reference
//! Application's `rtos` mode 1: `(rtos 17.5 1 4)` is `"1.7500E+01"`.

use super::{format_with_unit, scientific_text};
use crate::entities::common::{
    format_area, format_length, parse_typed_length, set_unit_context, unit_context, UnitContext,
};

#[test]
fn scientific_text_writes_e_the_exponent_sign_and_two_digits() {
    assert_eq!(scientific_text(17.5, 4), "1.7500E+01");
    assert_eq!(scientific_text(0.0015, 4), "1.5000E-03");
    assert_eq!(scientific_text(-17.5, 2), "-1.75E+01");
    assert_eq!(scientific_text(1.0e100, 4), "1.0000E+100");
    assert_eq!(scientific_text(0.0, 4), "0.0000E+00");
    assert_eq!(scientific_text(-0.0, 4), "0.0000E+00");
    assert_eq!(scientific_text(17.5, 0), "2E+01");
}

#[test]
fn scientific_text_rounds_half_away_from_zero_and_carries_into_the_exponent() {
    // Rust's `{:.1e}` rounds the tie 1.25 to even, `1.2e0`.
    assert_eq!(scientific_text(1.25, 1), "1.3E+00");
    assert_eq!(scientific_text(-1.25, 1), "-1.3E+00");
    assert_eq!(scientific_text(9.99995, 4), "1.0000E+01");
    assert_eq!(scientific_text(0.0999995, 4), "1.0000E-01");
}

#[test]
fn a_scientific_dimension_and_a_scientific_drawing_write_the_same_text() {
    let saved = unit_context();
    set_unit_context(UnitContext {
        lunits: 1,
        luprec: 4,
        ..Default::default()
    });
    let length = format_length(17.5);
    let area = format_area(1750.0);
    let typed_back = parse_typed_length(&length);
    set_unit_context(saved);

    assert_eq!(length, "1.7500E+01");
    assert_eq!(area, "1.7500E+03");
    assert_eq!(format_with_unit(17.5, 1, 4, 0, 0, false), length);
    // `(distof "1.7500E+01" 1)` is 17.5: the text reads back.
    assert_eq!(typed_back, Some(17.5));
}
