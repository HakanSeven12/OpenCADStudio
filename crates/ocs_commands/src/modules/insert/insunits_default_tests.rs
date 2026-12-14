//! INSUNITSDEFSOURCE and INSUNITSDEFTARGET: the units that a side with
//! INSUNITS 0 takes for the scale of an inserted block or drawing.

use super::insert_block::{insert_unit_scale, target_units};
use crate::modules::draw::defaults;

const UNITLESS: i16 = 0;
const INCHES: i16 = 1;
const MILLIMETERS: i16 = 4;
const METERS: i16 = 6;

fn close(actual: Option<f64>, expected: f64) -> bool {
    actual.is_some_and(|ratio| (ratio - expected).abs() < 1e-9 * expected.max(1.0))
}

#[test]
fn with_both_defaults_0_a_unitless_side_does_not_scale() {
    assert_eq!(defaults::get_insunits_def_source(), 0);
    assert_eq!(defaults::get_insunits_def_target(), 0);
    assert_eq!(insert_unit_scale(MILLIMETERS, UNITLESS), None);
    assert_eq!(insert_unit_scale(UNITLESS, METERS), None);
}

#[test]
fn unitless_content_takes_the_source_default() {
    defaults::set_insunits_def_source(INCHES);
    assert!(close(insert_unit_scale(MILLIMETERS, UNITLESS), 25.4));
}

#[test]
fn a_unitless_drawing_takes_the_target_default() {
    defaults::set_insunits_def_target(MILLIMETERS);
    assert!(close(insert_unit_scale(UNITLESS, METERS), 1000.0));
}

#[test]
fn a_side_with_units_keeps_its_own() {
    defaults::set_insunits_def_source(INCHES);
    defaults::set_insunits_def_target(INCHES);
    assert!(close(insert_unit_scale(MILLIMETERS, METERS), 1000.0));
}

#[test]
fn both_sides_unitless_take_both_defaults() {
    defaults::set_insunits_def_source(METERS);
    defaults::set_insunits_def_target(MILLIMETERS);
    assert!(close(insert_unit_scale(UNITLESS, UNITLESS), 1000.0));
}

#[test]
fn a_default_of_0_on_one_side_stops_the_scale() {
    defaults::set_insunits_def_source(INCHES);
    assert_eq!(
        insert_unit_scale(UNITLESS, METERS),
        None,
        "the target default is 0"
    );
    defaults::set_insunits_def_source(UNITLESS);
    defaults::set_insunits_def_target(MILLIMETERS);
    assert_eq!(
        insert_unit_scale(UNITLESS, UNITLESS),
        None,
        "the source default is 0"
    );
}

#[test]
fn a_default_outside_the_codes_is_held_to_them() {
    defaults::set_insunits_def_source(99);
    assert_eq!(
        defaults::get_insunits_def_source(),
        defaults::INSUNITS_DEF_MAX
    );
    defaults::set_insunits_def_target(-3);
    assert_eq!(defaults::get_insunits_def_target(), 0);
}

#[test]
fn the_target_units_are_insunits_or_insunitsdeftarget() {
    assert_eq!(target_units(UNITLESS), UNITLESS, "both 0 by default");
    assert_eq!(target_units(METERS), METERS);
    defaults::set_insunits_def_target(INCHES);
    assert_eq!(target_units(UNITLESS), INCHES);
    assert_eq!(
        target_units(METERS),
        METERS,
        "a drawing with units keeps them"
    );
}
