//! A dimension stands at the height of what it measures, also when the point
//! that places its line or text was picked on the ground (#5493).

use document::entities::{Circle, Dimension};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;

use super::angular_dim::AngularDimensionCommand;
use super::diameter_dim::DiameterDimensionCommand;
use super::ordinate_dim::OrdinateDimCommand;
use super::radius_dim::RadiusDimensionCommand;
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdResult};

const HEIGHT: f64 = 10.0;

fn committed(result: CmdResult) -> Dimension {
    let CmdResult::Edit(DocumentEdit::CommitDimension { entity, .. }) = result else {
        panic!("the last pick commits a dimension");
    };
    let EntityType::Dimension(dimension) = entity else {
        panic!("not a dimension");
    };
    *dimension
}

/// `command` on a circle of radius 5 at `HEIGHT`, placed from the ground.
fn on_circle(mut command: impl CadCommand) -> Dimension {
    let mut circle = Circle::new();
    circle.center = Vector3::new(0.0, 0.0, HEIGHT);
    circle.radius = 5.0;
    command
        .pick_injection_mut()
        .expect("takes the picked object")
        .inject_picked_entity(EntityType::Circle(circle));
    command.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, HEIGHT));
    committed(command.on_point(DVec3::new(8.0, 6.0, 0.0)))
}

#[test]
fn radius_and_diameter_text_stands_at_the_circle() {
    for dimension in [
        on_circle(RadiusDimensionCommand::new()),
        on_circle(DiameterDimensionCommand::new()),
    ] {
        let text = dimension.base().text_middle_point;
        assert!(
            (text - Vector3::new(8.0, 6.0, HEIGHT)).length() < 1.0e-9,
            "{text:?}"
        );
    }
}

#[test]
fn an_ordinate_leader_stays_level_with_its_feature() {
    let mut command = OrdinateDimCommand::new();
    command.on_point(DVec3::new(3.0, 4.0, HEIGHT));
    let Dimension::Ordinate(dimension) = committed(command.on_point(DVec3::new(3.0, 12.0, 0.0)))
    else {
        panic!("not an ordinate dimension");
    };
    assert!((dimension.leader_endpoint.z - HEIGHT).abs() < 1.0e-9);
}

#[test]
fn a_three_point_angle_stands_at_its_vertex() {
    let mut command = AngularDimensionCommand::new();
    for point in [
        DVec3::new(0.0, 0.0, HEIGHT),
        DVec3::new(10.0, 0.0, HEIGHT),
        DVec3::new(0.0, 10.0, HEIGHT),
    ] {
        command.on_point(point);
    }
    let Dimension::Angular3Pt(dimension) = committed(command.on_point(DVec3::new(5.0, 5.0, 0.0)))
    else {
        panic!("not a three point angular dimension");
    };
    assert!((dimension.definition_point.z - HEIGHT).abs() < 1.0e-9);
    assert!((dimension.base.text_middle_point.z - HEIGHT).abs() < 1.0e-9);
}
