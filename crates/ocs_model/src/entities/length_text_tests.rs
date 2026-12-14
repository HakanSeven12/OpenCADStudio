//! The one length formatter writes what the drawing's lengths and the
//! dimension text each wrote before it.

use crate::entities::common::UnitContext;
use crate::entities::length_text::{length_text, Fraction, LengthStyle};

fn drawing(lunits: i16, luprec: i16, dimzin: i16, value: f64) -> String {
    let ctx = UnitContext {
        lunits,
        luprec,
        dimzin,
        ..Default::default()
    };
    length_text(value, &LengthStyle::drawing(&ctx))
}

fn dimension(unit: i16, precision: usize, dimfrac: i16, zeros: i16, value: f64) -> String {
    length_text(
        value,
        &LengthStyle::dimension(unit, precision, dimfrac, zeros),
    )
}

#[test]
fn the_drawing_style_writes_each_unit() {
    assert_eq!(drawing(1, 4, 0, 17.5), "1.7500E+01");
    assert_eq!(drawing(2, 4, 0, 17.5), "17.5000");
    assert_eq!(drawing(3, 2, 0, 17.5), "1'-5.50\"");
    assert_eq!(drawing(4, 2, 0, 17.5), "1'-5 1/2\"");
    assert_eq!(drawing(5, 2, 0, 17.5), "17 1/2");
    // Any other unit is decimal.
    assert_eq!(drawing(6, 2, 0, 17.5), "17.50");
}

#[test]
fn the_drawing_style_drops_trailing_zeros_of_decimal_units_only() {
    assert_eq!(drawing(2, 4, 8, 1.25), "1.25");
    assert_eq!(drawing(2, 4, 8, 3.0), "3");
    assert_eq!(drawing(2, 4, 4, 0.5), "0.5000");
    assert_eq!(drawing(1, 4, 8, 12.5), "1.2500E+01");
    assert_eq!(drawing(3, 2, 8, 6.5), "6.50\"");
}

#[test]
fn the_dimension_style_drops_leading_and_trailing_zeros_of_every_decimal_unit() {
    assert_eq!(dimension(2, 4, 2, 8, 1.25), "1.25");
    assert_eq!(dimension(2, 4, 2, 4, 0.5), ".5000");
    assert_eq!(dimension(1, 4, 2, 8, 12.5), "1.25E+01");
    assert_eq!(dimension(3, 2, 2, 8, 6.5), "6.5\"");
}

#[test]
fn a_fractional_length_below_one_shows_its_zero_only_in_the_drawing_style() {
    assert_eq!(drawing(5, 2, 0, 0.5), "0 1/2");
    assert_eq!(dimension(5, 2, 2, 0, 0.5), "1/2");
    // Architectural inches keep the zero in both.
    assert_eq!(drawing(4, 2, 0, 0.5), "0 1/2\"");
    assert_eq!(dimension(4, 2, 2, 0, 0.5), "0 1/2\"");
}

#[test]
fn dimfrac_chooses_the_fraction_form() {
    assert_eq!(Fraction::from_dimfrac(0), Fraction::Stacked);
    assert_eq!(Fraction::from_dimfrac(1), Fraction::Diagonal);
    assert_eq!(Fraction::from_dimfrac(2), Fraction::Inline);
    assert_eq!(dimension(4, 2, 0, 0, 17.5), "1'-5 \\S1/2;\"");
    assert_eq!(dimension(4, 2, 1, 0, 17.5), "1'-5 \\S1#2;\"");
    assert_eq!(dimension(5, 2, 0, 0, 0.75), "\\S3/4;");
}

#[test]
fn feet_and_inches_carry_and_follow_dimzin() {
    assert_eq!(drawing(4, 6, 3, 11.999), "1'-0\"");
    assert_eq!(drawing(3, 2, 3, 11.999), "1'-0.00\"");
    assert_eq!(drawing(4, 2, 0, 12.0), "1'");
    assert_eq!(drawing(4, 2, 1, 6.5), "0'-6 1/2\"");
    assert_eq!(drawing(4, 2, 2, 0.0), "0'");
    assert_eq!(drawing(4, 2, 0, 0.0), "0\"");
}

#[test]
fn no_value_reads_as_negative_zero() {
    assert_eq!(drawing(2, 4, 0, -0.00001), "0.0000");
    assert_eq!(drawing(4, 2, 0, -0.01), "0\"");
    assert_eq!(dimension(2, 0, 2, 0, -0.0), "0");
    assert_eq!(drawing(4, 2, 0, -12.0), "-1'");
}

#[test]
fn a_value_past_the_range_of_an_integer_count_still_reads() {
    assert_eq!(drawing(5, 6, 0, 3.0e17), "300000000000000000");
}

#[test]
fn alternate_units_6_and_7_are_the_inline_fraction_forms() {
    let alternate = |unit, value| length_text(value, &LengthStyle::alternate(unit, 2, 0));
    assert_eq!(alternate(4, 17.5), "1'-5 \\S1/2;\"");
    assert_eq!(alternate(5, 17.5), "17 \\S1/2;");
    assert_eq!(alternate(6, 17.5), "1'-5 1/2\"");
    assert_eq!(alternate(7, 17.5), "17 1/2");
    assert_eq!(alternate(2, 17.5), "17.50");
}
