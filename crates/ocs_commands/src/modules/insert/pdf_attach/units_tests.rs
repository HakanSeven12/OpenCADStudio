//! The Unit option of an underlay attach starts at the drawing's INSUNITS,
//! or at INSUNITSDEFTARGET when INSUNITS is 0.

use super::unit_for_insunits;
use crate::modules::draw::defaults;

const UNITLESS: usize = 8;
const MILLIMETERS: usize = 0;
const METERS: usize = 2;
const INCHES: usize = 4;

#[test]
fn a_unitless_drawing_starts_unitless_by_default() {
    assert_eq!(unit_for_insunits(0), UNITLESS);
}

#[test]
fn a_unitless_drawing_starts_at_insunitsdeftarget() {
    defaults::set_insunits_def_target(1);
    assert_eq!(unit_for_insunits(0), INCHES);
    defaults::set_insunits_def_target(4);
    assert_eq!(unit_for_insunits(0), MILLIMETERS);
}

#[test]
fn a_drawing_with_units_keeps_them() {
    defaults::set_insunits_def_target(1);
    assert_eq!(unit_for_insunits(6), METERS);
}
