//! The text angle and the dimension line angle are read in the drawing's
//! angle unit (AUNITS), so their prompts name no unit: "(degrees)" is wrong
//! in a drawing in gradians or radians.

use document::entities::Arc;
use document::{Document, EntityType, Handle};
use glam::DVec3;

use super::aligned_dim::AlignedDimensionCommand;
use super::arc_length_dim::ArcLengthDimensionCommand;
use super::jogged_radius_dim::JoggedRadiusDimensionCommand;
use super::linear_dim::LinearDimensionCommand;
use super::ordinate_dim::OrdinateDimCommand;
use super::radius_dim::RadialDimensionCommand;
use crate::command::{CadCommand, CmdResult};

const ON_ARC: DVec3 = DVec3::new(5.0, 0.0, 0.0);

/// `command` after it took a quarter arc of radius 5 about the origin.
fn with_arc(mut command: impl CadCommand + 'static) -> Box<dyn CadCommand> {
    let mut arc = Arc::new();
    arc.radius = 5.0;
    arc.start_angle = -std::f64::consts::FRAC_PI_4;
    arc.end_angle = std::f64::consts::FRAC_PI_4;
    command
        .pick_injection_mut()
        .expect("takes the picked object")
        .inject_picked_entity(EntityType::Arc(arc));
    command.on_entity_pick(Handle::new(1), ON_ARC);
    Box::new(command)
}

fn with_points(mut command: impl CadCommand + 'static, points: &[DVec3]) -> Box<dyn CadCommand> {
    for point in points {
        command.on_point(*point);
    }
    Box::new(command)
}

/// Every dimension command with a text angle option, at the step that offers
/// it.
fn placing() -> [Box<dyn CadCommand>; 7] {
    let defaults = crate::scene::creation_style::current_dimension_defaults(&Document::new());
    let mut jogged = with_arc(JoggedRadiusDimensionCommand::new(defaults));
    jogged.on_point(DVec3::ZERO);
    let line = [DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0)];
    [
        with_points(LinearDimensionCommand::new(), &line),
        with_points(AlignedDimensionCommand::new(), &line),
        with_points(OrdinateDimCommand::new(), &line[..1]),
        with_arc(RadialDimensionCommand::radius()),
        with_arc(RadialDimensionCommand::diameter()),
        with_arc(ArcLengthDimensionCommand::new()),
        jogged,
    ]
}

#[test]
fn the_text_angle_prompts_name_no_unit() {
    for mut command in placing() {
        command.on_text_input("ANGLE");
        assert_eq!(
            command.prompt(),
            format!("{}  Specify text angle:", command.name())
        );
    }
}

#[test]
fn the_dimension_line_angle_prompt_names_no_unit() {
    let line = [DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0)];
    let mut command = with_points(LinearDimensionCommand::new(), &line);
    command.on_text_input("ROTATED");
    assert_eq!(command.prompt(), "DIMLINEAR  Specify dimension line angle:");
}

/// A typed angle that cannot be read is refused and asked for again; all but
/// DIMLINEAR dropped it, and the angle set before, without a word.
#[test]
fn an_unreadable_text_angle_is_refused_and_asked_again() {
    for mut command in placing() {
        let name = command.name();
        command.on_text_input("ANGLE");
        let answer = command.on_text_input("abc");
        assert!(matches!(answer, Some(CmdResult::ReportError(_))), "{name}");
        assert_eq!(command.prompt(), format!("{name}  Specify text angle:"));
        let answer = command.on_text_input("30");
        assert!(matches!(answer, Some(CmdResult::NeedPoint)), "{name}");
        assert_ne!(command.prompt(), format!("{name}  Specify text angle:"));
    }
}

/// DIMANGULAR of an arc or of three points measures the side the cursor is
/// on: the angle, or the rest of the turn (#6242).
mod reflex_angles {
    use document::entities::{Arc, Dimension};
    use document::types::Vector3;
    use document::{EntityType, Handle};
    use glam::DVec3;

    use crate::command::result::DocumentEdit;
    use crate::command::{CadCommand, CmdResult};
    use crate::modules::annotate::angular_dim::AngularDimensionCommand;

    fn at(degrees: f64, radius: f64) -> DVec3 {
        let (sin, cos) = degrees.to_radians().sin_cos();
        DVec3::new(3.0 + radius * cos, 1.0 + radius * sin, 0.0)
    }

    fn placed(mut command: AngularDimensionCommand, cursor: f64) -> f64 {
        assert!(command.on_mouse_move(at(cursor, 12.0)).is_some());
        let CmdResult::Edit(DocumentEdit::CommitDimension { entity, .. }) = command.on_point(at(cursor, 12.0)) else {
            panic!("placed at {cursor}: no dimension");
        };
        let EntityType::Dimension(dimension) = entity else { panic!("not a dimension") };
        let Dimension::Angular3Pt(value) = &*dimension else { panic!("not a three-point one") };
        let stored = value.base.actual_measurement.to_degrees();
        assert!((stored - dimension.measurement()).abs() < 1e-9);
        stored
    }

    #[test]
    fn an_arc_over_half_a_turn_is_measured_whole() {
        for (span, cursor, wanted) in [
            (248.257, 120.0, 248.257),
            (248.257, 310.0, 111.743),
            (180.0, 90.0, 180.0),
            (180.0, 270.0, 180.0),
            (60.0, 30.0, 60.0),
            (60.0, 200.0, 300.0),
        ] {
            let arc = Arc::from_center_radius_angles(Vector3::new(3.0, 1.0, 0.0), 5.0, 0.0, f64::to_radians(span));
            let mut command = AngularDimensionCommand::new();
            command.pick_injection_mut().unwrap().inject_picked_entity(EntityType::Arc(arc));
            command.on_entity_pick(Handle::new(1), at(10.0, 5.0));
            let value = placed(command, cursor);
            assert!((value - wanted).abs() < 1e-6, "arc of {span} at {cursor}: {value}, not {wanted}");
        }
    }

    #[test]
    fn three_points_measure_the_side_of_the_cursor() {
        for (second, cursor, wanted) in [(111.743, 50.0, 111.743), (111.743, 240.0, 248.257), (180.0, 270.0, 180.0)] {
            let mut command = AngularDimensionCommand::new();
            for point in [at(0.0, 0.0), at(0.0, 5.0), at(second, 7.0)] {
                command.on_point(point);
            }
            let value = placed(command, cursor);
            assert!((value - wanted).abs() < 1e-6, "{second} at {cursor}: {value}, not {wanted}");
        }
    }
}
