use document::entities::{Dimension, DimensionDiameter};
use document::EntityType;
use glam::DVec3;

use super::radius_dim::{dvec, v3, RadialDimensionCommand};
use crate::command::WorkingPlane;
use crate::modules::{IconKind, ModuleEvent, ToolDef};
pub use crate::entities::dimension::build::radial::diameter_constraint_entity;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/dim_diameter.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "DIMDIAMETER",
        label: "Diameter",
        icon: ICON,
        event: ModuleEvent::Command("DIMDIAMETER".to_string()),
    }
}

/// A diameter dimension of `source` with its text at `world`.
pub fn diameter_dimension_entity(
    source: crate::scene::dimension_assoc::RadialSourceGeometry,
    world: DVec3,
    text_override: Option<String>,
    text_angle: Option<f64>,
) -> EntityType {
    let plane = WorkingPlane::new(
        DVec3::from_array(source.plane.origin),
        DVec3::from_array(source.plane.x_axis),
        DVec3::from_array(source.plane.y_axis),
    );
    let chord = plane.to_local(dvec(source.chord_at(world.to_array())));
    let far_chord = plane.to_local(dvec(source.opposite_chord_at(world.to_array())));
    // The text belongs to the curve's plane, whatever height the pick had.
    let point = plane.to_local(world).with_z(chord.z);
    let mut dim = DimensionDiameter::new(v3(chord), v3(far_chord));
    dim.base.text_middle_point = v3(point);
    dim.base.insertion_point = v3(point);
    dim.base.text_user_positioned = true;
    dim.leader_length = chord.distance(point);
    dim.base.actual_measurement = dim.measurement();
    crate::entities::dimension::set_dimension_text_override(&mut dim.base, text_override);
    if let Some(angle) = text_angle {
        dim.base.text_rotation = angle;
    }
    plane.place_entity(EntityType::Dimension(Box::new(Dimension::Diameter(dim))))
}

inventory::submit!(crate::command::CommandStart::new(&["DIMDIAMETER"], || {
    Box::new(RadialDimensionCommand::diameter())
}));

inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMDIAMETER"]
});
