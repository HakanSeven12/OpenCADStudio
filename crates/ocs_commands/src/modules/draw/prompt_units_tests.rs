//! The defaults and readouts of the modify prompts follow the drawing's unit
//! settings (LUNITS/LUPREC, AUNITS/AUPREC), not a fixed four decimals.

use super::defaults;
use super::draw::polyline::Sub;
use super::modify::fillet::{ChamferCommand, FilletCommand};
use super::modify::offset::OffsetCommand;
use super::modify::rotate::RotateCommand;
use super::modify::scale::ScaleCommand;
use crate::command::CadCommand;
use crate::entities::common::{set_unit_context, unit_context, UnitContext};
use glam::{DVec3, Vec2};

/// Architectural lengths to 1/16", angles in degrees, minutes and seconds.
fn architectural() -> UnitContext {
    UnitContext {
        lunits: 4,
        luprec: 4,
        aunits: 1,
        auprec: 2,
        angbase: 0.0,
        angdir_cw: false,
        dimzin: 0,
        insunits: 0,
        measurement: 1,
        unitmode: 0,
    }
}

/// `f` run under `ctx`; the thread's own unit settings come back afterwards.
fn under<T>(ctx: UnitContext, f: impl FnOnce() -> T) -> T {
    let saved = unit_context();
    set_unit_context(ctx);
    let out = f();
    set_unit_context(saved);
    out
}

#[test]
fn offset_distance_default_follows_lunits() {
    defaults::set_offset_dist(18.0);
    let command = OffsetCommand::new(Vec::new());
    let (prompt, labels) = under(architectural(), || {
        let labels: Vec<String> = command.options().into_iter().map(|o| o.label).collect();
        (command.prompt(), labels)
    });
    assert_eq!(
        prompt,
        "OFFSET  Specify offset distance or [Through/Erase/Layer] <1'-6\">:"
    );
    assert!(labels.iter().any(|l| l == "1'-6\""), "{labels:?}");
}

#[test]
fn rotate_angle_default_and_reference_readout_follow_aunits() {
    defaults::set_rotate_angle(90.0);
    let mut command = RotateCommand::new(Vec::new(), Vec::new());
    command.on_point(DVec3::ZERO);
    assert_eq!(
        under(architectural(), || command.prompt()),
        "ROTATE  Specify rotation angle or [Copy/Reference]  <90d0'>:"
    );
    command.on_text_input("R");
    command.on_text_input("45");
    assert_eq!(
        under(architectural(), || command.prompt()),
        "ROTATE  Specify new absolute angle  [ref=45d0']:"
    );
}

#[test]
fn rotate_3d_angle_default_follows_aunits() {
    defaults::set_rotate_angle(90.0);
    let mut command = RotateCommand::new_3d(Vec::new(), Vec::new());
    command.on_point(DVec3::ZERO);
    command.on_text_input("Z");
    assert_eq!(
        under(architectural(), || command.prompt()),
        "3DROTATE  Specify rotation angle or [Copy/Reference]  <90d0'>:"
    );
}

#[test]
fn rotate_reference_readout_counts_from_angbase() {
    let north = UnitContext {
        aunits: 0,
        auprec: 0,
        angbase: std::f64::consts::FRAC_PI_2,
        ..architectural()
    };
    let mut command = RotateCommand::new(Vec::new(), Vec::new());
    command.on_point(DVec3::ZERO);
    command.on_text_input("R");
    // Typed and shown the same way: 30 from ANGBASE reads back as 30.
    under(north, || command.on_text_input("30"));
    assert_eq!(
        under(north, || command.prompt()),
        "ROTATE  Specify new absolute angle  [ref=30]:"
    );
}

#[test]
fn scale_factor_stays_decimal_and_reference_length_follows_lunits() {
    defaults::set_scale_factor(2.5);
    let mut command = ScaleCommand::new(Vec::new(), Vec::new());
    command.on_point(DVec3::ZERO);
    assert_eq!(
        under(architectural(), || command.prompt()),
        "SCALE  Specify scale factor or [Copy/Reference]  <2.5000>:"
    );
    command.on_text_input("R");
    command.on_text_input("30");
    assert_eq!(
        under(architectural(), || command.prompt()),
        "SCALE  Specify new length from base or type a length  [ref=2'-6\"]:"
    );
}

#[test]
fn fillet_radius_follows_lunits() {
    let mut command = FilletCommand::new(0.5, Vec::new());
    assert_eq!(
        under(architectural(), || command.prompt()),
        "FILLET  Select first object or [Polyline/Radius]  [R=0 1/2\"]:"
    );
    command.on_text_input("R");
    assert_eq!(
        under(architectural(), || command.prompt()),
        "FILLET  Specify fillet radius or first point <0 1/2\">:"
    );
}

#[test]
fn chamfer_distances_follow_lunits() {
    defaults::set_chamfer_dist2(12.0);
    let mut command = ChamferCommand::new(12.0, Vec::new());
    assert_eq!(
        under(architectural(), || command.prompt()),
        "CHAMFER  Select first line  [D1=1'-0\" D2=1'-0\"]:"
    );
    command.on_text_input("D");
    assert_eq!(
        under(architectural(), || command.prompt()),
        "CHAMFER  Enter first chamfer distance <1'-0\">:"
    );
}

#[test]
fn pline_chord_direction_default_follows_aunits() {
    let chord = Sub::ArcRadiusAngleDir { r: 1.0, angle: 1.0 };
    let tangent = Some(Vec2::new(0.0, 1.0));
    assert_eq!(
        under(architectural(), || chord.arc_prompt(tangent)).as_deref(),
        Some("Specify direction of chord for arc (hold Ctrl to switch direction) <90d0'>:")
    );
    // The typed chord is read from the X axis, not from ANGBASE, so the
    // default is too.
    let north = UnitContext {
        angbase: std::f64::consts::FRAC_PI_2,
        ..architectural()
    };
    assert_eq!(
        under(north, || chord.arc_prompt(tangent)).as_deref(),
        Some("Specify direction of chord for arc (hold Ctrl to switch direction) <90d0'>:")
    );
}
