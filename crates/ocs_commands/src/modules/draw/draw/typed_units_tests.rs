//! Draw commands read typed values with the typed-entry reader: unit names,
//! mixed units and arithmetic, in the drawing's unit.

use super::arc::{ArcSCLCommand, ArcSERCommand};
use super::attdef::AttdefPickCommand;
use super::centerline::is_typed_point;
use super::circle::{CircleCDCommand, CircleCommand};
use super::donut::DonutCommand;
use super::ray::XLineCommand;
use super::shapes::PolyCommand;
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdResult};
use crate::entities::common::{set_unit_context, unit_context, UnitContext};
use document::EntityType;
use glam::DVec3;

/// Runs `f` in a drawing whose unit is `insunits` (4 millimetres, 6
/// metres), then puts the unit context back. The context is per thread.
pub(crate) fn in_units<T>(insunits: i16, f: impl FnOnce() -> T) -> T {
    let saved = unit_context();
    set_unit_context(UnitContext { insunits, ..saved });
    let out = f();
    set_unit_context(saved);
    out
}

fn in_millimetres<T>(f: impl FnOnce() -> T) -> T {
    in_units(4, f)
}

fn committed(result: Option<CmdResult>) -> EntityType {
    match result {
        Some(CmdResult::Edit(DocumentEdit::CommitAndExit(entity))) => entity,
        _ => panic!("the command did not commit an object"),
    }
}

fn circle_radius(result: Option<CmdResult>) -> f64 {
    match committed(result) {
        EntityType::Circle(c) => c.radius,
        _ => panic!("not a circle"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn circle_reads_a_radius_and_a_diameter_with_units() {
    in_millimetres(|| {
        let mut command = CircleCommand::new();
        command.on_point(DVec3::ZERO);
        assert!(close(
            circle_radius(command.on_text_input("2m+5cm")),
            2050.0
        ));

        let mut command = CircleCommand::new();
        command.on_point(DVec3::ZERO);
        let _ = command.on_text_input("D");
        assert!(close(circle_radius(command.on_text_input("1in")), 12.7));

        let mut command = CircleCDCommand::new();
        command.on_point(DVec3::ZERO);
        assert!(close(circle_radius(command.on_text_input("1in")), 12.7));
    });
}

#[test]
fn arc_reads_a_radius_and_a_chord_with_units() {
    in_millimetres(|| {
        let mut command = ArcSERCommand::new();
        command.on_point(DVec3::ZERO);
        command.on_point(DVec3::new(1000.0, 0.0, 0.0));
        match committed(command.on_text_input("1m")) {
            EntityType::Arc(a) => assert!(close(a.radius, 1000.0), "{}", a.radius),
            _ => panic!("not an arc"),
        }

        let mut command = ArcSCLCommand::new();
        command.on_point(DVec3::new(100.0, 0.0, 0.0));
        command.on_point(DVec3::ZERO);
        let arc = match committed(command.on_text_input("10cm")) {
            EntityType::Arc(a) => a,
            _ => panic!("not an arc"),
        };
        // A chord as long as the radius spans 60 degrees.
        let span = (arc.end_angle - arc.start_angle).rem_euclid(std::f64::consts::TAU);
        assert!(close(span, std::f64::consts::FRAC_PI_3), "{span}");
    });
}

#[test]
fn polygon_reads_its_sides_as_a_count_and_its_radius_as_a_length() {
    in_millimetres(|| {
        let mut command = PolyCommand::new();
        let _ = command.on_text_input("=2*4");
        command.on_point(DVec3::ZERO);
        let _ = command.on_text_input("I");
        let polyline = match committed(command.on_text_input("1in")) {
            EntityType::LwPolyline(p) => p,
            _ => panic!("not a polyline"),
        };
        assert_eq!(polyline.vertices.len(), 8);
        let v = &polyline.vertices[0];
        assert!(close(v.location.x.hypot(v.location.y), 25.4));

        // Not a whole number: the sides stay as they were.
        let mut command = PolyCommand::new();
        let sides = command.prompt();
        let _ = command.on_text_input("6.5");
        assert_eq!(command.prompt(), sides, "6.5 sides is refused");
    });
}

#[test]
fn donut_reads_its_diameters_with_units() {
    in_millimetres(|| {
        let mut command = DonutCommand::new();
        let _ = command.on_text_input("1cm");
        let outer = command.prompt();
        assert!(outer.contains("outside diameter"), "1cm was taken: {outer}");
    });
}

#[test]
fn xline_reads_its_offset_with_units() {
    in_millimetres(|| {
        let mut command = XLineCommand::new();
        let _ = command.on_text_input("O");
        let _ = command.on_text_input("1IN");
        assert_eq!(command.prompt(), "XLINE  Select a line object:");
    });
}

/// The ATTDEF dialog's pick buttons hand back a plain number: degrees for a
/// rotation, drawing units for a height.
#[test]
fn the_attdef_pick_hands_back_the_value_the_dialog_takes() {
    in_millimetres(|| {
        let mut height = AttdefPickCommand::new("H", "2.5".into());
        assert!(matches!(
            height.on_text_input("1cm"),
            Some(CmdResult::Dispatch(line)) if line == "_ATTDEF_PICKED H 10"
        ));
        let mut rotation = AttdefPickCommand::new("R", "0".into());
        assert!(matches!(
            rotation.on_text_input("100g"),
            Some(CmdResult::Dispatch(line)) if line == "_ATTDEF_PICKED R 90"
        ));
        assert!(matches!(
            rotation.on_text_input("2m"),
            Some(CmdResult::ReportError(_))
        ));
    });
}

#[test]
fn a_typed_point_with_units_selects_at_a_pick_prompt() {
    assert!(is_typed_point("2m,30cm"));
    assert!(is_typed_point("@10,20"));
    assert!(is_typed_point("1,2,3"));
    assert!(!is_typed_point("10"));
    // A polar entry names no point here, as before.
    assert!(!is_typed_point("10<45"));
    assert!(!is_typed_point("LAYER"));
}
