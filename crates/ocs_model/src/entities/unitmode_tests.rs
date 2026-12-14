//! UNITMODE 1 writes feet, inches and fractions in the form they are typed.
//! The Reference Application's `rtos` help: with UNITMODE 1, 17.5 is
//! `1'5.50"` in engineering, `1'5-1/2"` in architectural and `17-1/2` in
//! fractional units (precision 2); with UNITMODE 0, `1'-5.50"`, `1'-5 1/2"`
//! and `17 1/2`.

use crate::entities::common::{
    format_angle, format_length, parse_typed_angle, parse_typed_length, set_unit_context,
    unit_context, UnitContext,
};
use crate::entities::length_text::{length_text, LengthStyle};
use crate::entities::prompt_values;

/// `f` under LUNITS, LUPREC 2, DIMZIN 0 and UNITMODE, with the thread's own
/// settings put back.
fn under<T>(lunits: i16, unitmode: i16, f: impl FnOnce() -> T) -> T {
    let saved = unit_context();
    set_unit_context(UnitContext {
        lunits,
        luprec: 2,
        unitmode,
        ..Default::default()
    });
    let out = f();
    set_unit_context(saved);
    out
}

#[test]
fn the_rtos_examples_read_the_same() {
    assert_eq!(under(3, 1, || format_length(17.5)), "1'5.50\"");
    assert_eq!(under(4, 1, || format_length(17.5)), "1'5-1/2\"");
    assert_eq!(under(5, 1, || format_length(17.5)), "17-1/2");
    assert_eq!(under(3, 0, || format_length(17.5)), "1'-5.50\"");
    assert_eq!(under(4, 0, || format_length(17.5)), "1'-5 1/2\"");
    assert_eq!(under(5, 0, || format_length(17.5)), "17 1/2");
}

#[test]
fn decimal_and_scientific_lengths_are_the_same_in_both_forms() {
    for lunits in [1, 2] {
        assert_eq!(
            under(lunits, 1, || format_length(17.5)),
            under(lunits, 0, || format_length(17.5))
        );
    }
}

#[test]
fn the_input_form_keeps_the_dimzin_feet_and_inch_rule() {
    // DIMZIN 0: no zero feet, no zero inches.
    assert_eq!(under(4, 1, || format_length(12.0)), "1'");
    assert_eq!(under(4, 1, || format_length(6.5)), "6-1/2\"");
    assert_eq!(under(4, 1, || format_length(13.0)), "1'1\"");
}

#[test]
fn prompt_defaults_follow_unitmode() {
    assert_eq!(under(4, 1, || prompt_values::length(17.5)), "1'5-1/2\"");
}

#[test]
fn a_length_in_the_input_form_reads_back() {
    for lunits in [3, 4, 5] {
        let (text, read) = under(lunits, 1, || {
            let text = format_length(17.5);
            let read = parse_typed_length(&text);
            (text, read)
        });
        assert_eq!(read, Some(17.5), "{text}");
    }
}

#[test]
fn dimension_text_keeps_the_display_form() {
    let style = LengthStyle::dimension(4, 2, 2, 0);
    assert!(!style.input_form);
    assert_eq!(length_text(17.5, &style), "1'-5 1/2\"");
}

#[test]
fn unitmode_comes_from_the_drawing_header() {
    let header = document::document::HeaderVariables {
        unit_mode: 1,
        ..Default::default()
    };
    assert_eq!(UnitContext::from_header(&header).unitmode, 1);
    assert!(LengthStyle::drawing(&UnitContext::from_header(&header)).input_form);
}

/// `f` under AUNITS 4 (surveyor), AUPREC 0 and UNITMODE.
fn surveyor_under<T>(unitmode: i16, f: impl FnOnce() -> T) -> T {
    let saved = unit_context();
    set_unit_context(UnitContext {
        aunits: 4,
        auprec: 0,
        unitmode,
        ..Default::default()
    });
    let out = f();
    set_unit_context(saved);
    out
}

/// The `angtos` help: with UNITMODE 0 a surveyor angle has spaces
/// (`N 45d E`), with UNITMODE 1 it has none (`N45dE`).
#[test]
fn the_angtos_surveyor_examples_read_the_same() {
    let quarter = std::f64::consts::FRAC_PI_4;
    assert_eq!(surveyor_under(0, || format_angle(quarter)), "N 45d E");
    assert_eq!(surveyor_under(1, || format_angle(quarter)), "N45dE");
    assert_eq!(surveyor_under(0, || format_angle(-quarter)), "S 45d E");
    assert_eq!(surveyor_under(1, || format_angle(-quarter)), "S45dE");
}

#[test]
fn a_due_bearing_is_one_letter_in_both_forms() {
    let north = std::f64::consts::FRAC_PI_2;
    assert_eq!(surveyor_under(1, || format_angle(north)), "N");
    assert_eq!(surveyor_under(0, || format_angle(north)), "N");
}

#[test]
fn a_surveyor_angle_in_the_input_form_reads_back() {
    let angle = 2.0_f64.to_radians() + std::f64::consts::FRAC_PI_2;
    let text = surveyor_under(1, || format_angle(angle));
    assert_eq!(text, "N2dW");
    let read = surveyor_under(1, || parse_typed_angle(&text)).expect("the bearing reads");
    assert!((read - angle).abs() < 1e-9, "{text} read as {read}");
}
