//! DIMZIN's low two bits choose which zero feet and zero inches a length in
//! feet and inches shows, in the drawing's lengths as in its dimensions. The
//! Reference Application's help: 0 suppresses zero feet and precisely zero
//! inches, 1 includes both, 2 includes zero feet and suppresses zero inches,
//! 3 includes zero inches and suppresses zero feet; DIMZIN also affects
//! `rtos`, whose `(rtos 17.5 4 2)` is `"1'-5 1/2\""`.

use crate::entities::common::{format_length, set_unit_context, unit_context, UnitContext};
use crate::entities::prompt_values;

/// `format_length(value)` under LUNITS, LUPREC and DIMZIN, with the thread's
/// own settings put back.
fn length(lunits: i16, luprec: i16, dimzin: i16, value: f64) -> String {
    let saved = unit_context();
    set_unit_context(UnitContext {
        lunits,
        luprec,
        dimzin,
        ..Default::default()
    });
    let text = format_length(value);
    set_unit_context(saved);
    text
}

#[test]
fn the_rtos_examples_read_the_same() {
    assert_eq!(length(4, 2, 0, 17.5), "1'-5 1/2\"");
    assert_eq!(length(3, 2, 0, 17.5), "1'-5.50\"");
}

#[test]
fn architectural_lengths_follow_each_feet_and_inch_setting() {
    let arch = |dimzin, value| length(4, 2, dimzin, value);
    assert_eq!(
        [arch(0, 12.0), arch(0, 6.5), arch(0, 0.0)],
        ["1'", "6 1/2\"", "0\""]
    );
    assert_eq!(
        [arch(1, 12.0), arch(1, 6.5), arch(1, 0.0)],
        ["1'-0\"", "0'-6 1/2\"", "0'-0\""]
    );
    assert_eq!(
        [arch(2, 12.0), arch(2, 6.5), arch(2, 0.0)],
        ["1'", "0'-6 1/2\"", "0'"]
    );
    assert_eq!(
        [arch(3, 12.0), arch(3, 6.5), arch(3, 0.0)],
        ["1'-0\"", "6 1/2\"", "0\""]
    );
    assert_eq!(arch(0, -12.0), "-1'");
    // Inches are zero only with no whole inches and no fraction.
    assert_eq!([arch(0, 13.0), arch(0, 12.5)], ["1'-1\"", "1'-0 1/2\""]);
}

#[test]
fn engineering_lengths_follow_each_feet_and_inch_setting() {
    let eng = |dimzin, value| length(3, 2, dimzin, value);
    assert_eq!([eng(0, 12.0), eng(0, 6.5)], ["1'", "6.50\""]);
    assert_eq!([eng(1, 12.0), eng(1, 6.5)], ["1'-0.00\"", "0'-6.50\""]);
    assert_eq!([eng(2, 12.0), eng(2, 6.5)], ["1'", "0'-6.50\""]);
    assert_eq!([eng(3, 12.0), eng(3, 6.5)], ["1'-0.00\"", "6.50\""]);
}

#[test]
fn the_decimal_zero_bits_leave_feet_and_inches_alone() {
    // 8 drops trailing decimal zeros: its low two bits are 0, as in DIMZIN 0.
    assert_eq!(length(4, 2, 8, 12.0), "1'");
    assert_eq!(length(4, 2, 11, 12.0), "1'-0\"");
}

#[test]
fn prompt_defaults_keep_the_zero_inches_whatever_dimzin_says() {
    let saved = unit_context();
    set_unit_context(UnitContext {
        lunits: 4,
        luprec: 2,
        dimzin: 0,
        ..Default::default()
    });
    let default = prompt_values::length(12.0);
    let readout = format_length(12.0);
    set_unit_context(saved);
    assert_eq!(default, "1'-0\"");
    assert_eq!(readout, "1'");
}
