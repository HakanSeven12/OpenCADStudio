//! The text angle and the dimension line angle are read in the drawing's
//! angle unit (AUNITS), so their prompts name no unit: "(degrees)" is wrong
//! in a drawing in gradians or radians.

use document::entities::Arc;
use document::{Document, EntityType, Handle};
use glam::DVec3;

use super::aligned_dim::AlignedDimensionCommand;
use super::arc_length_dim::ArcLengthDimensionCommand;
use super::diameter_dim::DiameterDimensionCommand;
use super::jogged_radius_dim::JoggedRadiusDimensionCommand;
use super::linear_dim::LinearDimensionCommand;
use super::ordinate_dim::OrdinateDimCommand;
use super::radius_dim::RadiusDimensionCommand;
use crate::command::CadCommand;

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

#[test]
fn the_text_angle_prompts_name_no_unit() {
    let defaults = crate::scene::creation_style::current_dimension_defaults(&Document::new());
    let mut jogged = with_arc(JoggedRadiusDimensionCommand::new(defaults, 1.0));
    jogged.on_point(DVec3::ZERO);
    let line = [DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0)];
    let commands = [
        with_points(LinearDimensionCommand::new(), &line),
        with_points(AlignedDimensionCommand::new(), &line),
        with_points(OrdinateDimCommand::new(), &line[..1]),
        with_arc(RadiusDimensionCommand::new()),
        with_arc(DiameterDimensionCommand::new()),
        with_arc(ArcLengthDimensionCommand::new()),
        jogged,
    ];
    for mut command in commands {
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
