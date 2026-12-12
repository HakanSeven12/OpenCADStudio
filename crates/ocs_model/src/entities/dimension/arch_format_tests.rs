// Tests for arch_forma.

use super::{apply_linear_zero_suppression, format_with_unit};

// The unit formatters these tests were written for, now one call each to the
// shared length formatter through `format_with_unit`.
fn format_architectural(inches: f64, precision: usize, dimfrac: i16, zin: i16) -> String {
    format_with_unit(inches, 4, precision, dimfrac, zin, false)
}

fn format_engineering(inches: f64, precision: usize, zin: i16) -> String {
    format_with_unit(inches, 3, precision, 0, zin, false)
}

fn format_fractional(value: f64, precision: usize, dimfrac: i16) -> String {
    format_with_unit(value, 5, precision, dimfrac, 0, false)
}

// A 3ft object that measures 35.99" (float noise) must carry the rounded
// fraction up through inches into feet — not print "2'-11 1"". (Regression
// for the fraction that reduced to 1/1 and leaked out as a bare "1".)
#[test]
fn arch_carries_fraction_up_to_feet() {
    assert_eq!(format_architectural(35.99, 4, 2, 1), "3'-0\"");
    assert_eq!(format_architectural(36.0, 4, 2, 1), "3'-0\"");
    // An exact 15/16 must still render as a fraction, no spurious carry.
    assert_eq!(format_architectural(35.9375, 4, 2, 1), "2'-11 15/16\"");
}

// Carry that stops at inches (11.999" → 12" → 1'-0", not "0'-11 1"").
#[test]
fn arch_carries_fraction_up_to_inches() {
    assert_eq!(format_architectural(11.999, 4, 2, 1), "1'-0\"");
}

#[test]
fn arch_normal_values_unchanged() {
    assert_eq!(format_architectural(30.5, 4, 2, 1), "2'-6 1/2\"");
    assert_eq!(format_architectural(0.0, 4, 2, 1), "0'-0\"");
    assert_eq!(format_architectural(-30.25, 4, 2, 1), "-2'-6 1/4\"");
}

// DIMZIN's low two bits pick the zero feet and inches; 4 and 8 are the
// decimal flags on top. ISO-25's DIMZIN 8 suppresses both as 0 does.
#[test]
fn arch_zero_feet_and_inches_follow_the_low_dimzin_bits() {
    for zin in [0, 4, 8, 12] {
        assert_eq!(format_architectural(6.0, 4, 2, zin), "6\"", "DIMZIN {zin}");
        assert_eq!(format_architectural(36.0, 4, 2, zin), "3'", "DIMZIN {zin}");
    }
    // 1 + 8 shows both, 2 + 8 drops zero inches, 3 + 8 drops zero feet.
    assert_eq!(format_architectural(6.0, 4, 2, 9), "0'-6\"");
    assert_eq!(format_architectural(36.0, 4, 2, 9), "3'-0\"");
    assert_eq!(format_architectural(6.0, 4, 2, 10), "0'-6\"");
    assert_eq!(format_architectural(36.0, 4, 2, 10), "3'");
    assert_eq!(format_architectural(6.0, 4, 2, 11), "6\"");
    assert_eq!(format_architectural(36.0, 4, 2, 11), "3'-0\"");
}

// Same carry bug lived in the plain fractional formatter.
#[test]
fn fractional_carries_up() {
    assert_eq!(format_fractional(35.9999, 4, 2), "36");
    assert_eq!(format_fractional(11.999, 4, 2), "12");
    assert_eq!(format_fractional(6.5, 4, 2), "6 1/2");
}

// Engineering units round to DIMDEC before the feet/inches split, so a
// remainder that rounds up to 12" carries instead of printing "2'-12.00"".
#[test]
fn engineering_carries_inches_up_to_feet() {
    assert_eq!(format_engineering(35.999, 2, 1), "3'-0.00\"");
    assert_eq!(format_engineering(11.999, 2, 1), "1'-0.00\"");
    assert_eq!(format_engineering(11.9, 0, 1), "1'-0\"");
}

#[test]
fn engineering_normal_values_unchanged() {
    assert_eq!(format_engineering(30.5, 2, 1), "2'-6.50\"");
    assert_eq!(format_engineering(36.0, 2, 1), "3'-0.00\"");
    assert_eq!(format_engineering(0.0, 2, 1), "0'-0.00\"");
    assert_eq!(format_engineering(-30.25, 2, 1), "-2'-6.25\"");
}

// Engineering units are feet and inches too: DIMZIN's low two bits pick the
// zero feet and zero inches as they do for architectural units (the style
// dialog and Properties offer both switches for engineering).
#[test]
fn engineering_zero_feet_and_inches_follow_dimzin() {
    let eng = |v: f64, zin: i16| format_with_unit(v, 3, 2, 0, zin, false);
    // 0: suppress zero feet and zero inches.
    assert_eq!(eng(6.5, 0), "6.50\"");
    assert_eq!(eng(36.0, 0), "3'");
    assert_eq!(eng(30.5, 0), "2'-6.50\"");
    assert_eq!(eng(-6.5, 0), "-6.50\"");
    // 1: include both.
    assert_eq!(eng(6.5, 1), "0'-6.50\"");
    assert_eq!(eng(36.0, 1), "3'-0.00\"");
    // 2: include zero feet, suppress zero inches.
    assert_eq!(eng(6.5, 2), "0'-6.50\"");
    assert_eq!(eng(36.0, 2), "3'");
    // 3: suppress zero feet, include zero inches.
    assert_eq!(eng(6.5, 3), "6.50\"");
    assert_eq!(eng(36.0, 3), "3'-0.00\"");
    // The decimal flags 4 and 8 sit above the feet and inch bits.
    assert_eq!(eng(6.5, 9), "0'-6.50\"");
    assert_eq!(eng(36.0, 12), "3'");
    assert_eq!(
        apply_linear_zero_suppression(&eng(36.0, 8), 8),
        "3'",
        "DIMZIN 8 suppresses the zero inches"
    );
}

// DIMZIN 8 drops the zeros of a scientific value's mantissa, not of its
// exponent: 5 reads "5E+00", not "5.0000E+", and 1e10 keeps its magnitude.
#[test]
fn scientific_keeps_its_exponent_when_zeros_are_dropped() {
    let sci = |v: f64| apply_linear_zero_suppression(&format_with_unit(v, 1, 4, 0, 8, false), 8);
    assert_eq!(sci(5.0), "5E+00");
    assert_eq!(sci(12.5), "1.25E+01");
    assert_eq!(sci(1.0e10), "1E+10");
    assert_eq!(sci(0.05), "5E-02");
    assert_eq!(format_with_unit(5.0, 1, 4, 0, 0, false), "5.0000E+00");
}

// A magnitude that rounds away to zero must not keep a lone minus sign.
#[test]
fn engineering_negative_zero_has_no_sign() {
    assert_eq!(format_engineering(-0.001, 2, 1), "0'-0.00\"");
}
