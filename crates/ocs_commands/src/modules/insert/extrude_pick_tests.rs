//! EXTRUDE refuses an object without a curve to extrude when it is picked,
//! not after the height.

use super::*;
use crate::command::{PickInjection, SelectionEntities, SelectionEntity, SelectionGathering};

fn point() -> EntityType {
    EntityType::Point(document::entities::Point::default())
}

fn circle() -> EntityType {
    let mut circle = document::entities::Circle::new();
    circle.radius = 2.0;
    EntityType::Circle(circle)
}

fn pick(command: &mut ExtrudeCommand, handle: u64, entity: EntityType) -> CmdResult {
    command.inject_picked_entity(entity);
    command.on_entity_pick(Handle::new(handle), DVec3::ZERO)
}

fn select(command: &mut ExtrudeCommand, entities: Vec<(u64, EntityType)>) -> CmdResult {
    let handles = entities.iter().map(|(handle, _)| Handle::new(*handle)).collect();
    command.inject_selection_entities(
        entities
            .into_iter()
            .map(|(handle, entity)| SelectionEntity {
                handle: Handle::new(handle),
                entity,
                surface_area: None,
            })
            .collect(),
    );
    command.on_selection_complete(handles)
}

#[test]
fn extrude_refuses_a_picked_point() {
    let mut command = ExtrudeCommand::new_named("EXTRUDE", [0.0; 4]);
    assert!(matches!(pick(&mut command, 1, point()), CmdResult::ReportError(_)));
    assert!(command.handles.is_empty());
    assert!(matches!(pick(&mut command, 2, circle()), CmdResult::NeedPoint));
    assert_eq!(command.handles, [Handle::new(2)]);
}

#[test]
fn extrude_refuses_a_selection_without_a_profile() {
    let mut command = ExtrudeCommand::new_named("EXTRUDE", [0.0; 4]);
    assert!(matches!(select(&mut command, vec![(1, point())]), CmdResult::ReportError(_)));
    assert!(command.step == ExtrudeStep::Pick && command.handles.is_empty());
    // A selection that holds a profile is taken whole: the end reports what
    // could not be extruded.
    let mixed = select(&mut command, vec![(1, point()), (2, circle())]);
    assert!(matches!(mixed, CmdResult::NeedPoint));
    assert_eq!(command.handles.len(), 2);
}

#[test]
fn extrude_asks_for_objects_when_the_preselection_holds_no_profile() {
    let mut command = ExtrudeCommand::new_named("EXTRUDE", [0.0; 4]);
    command.set_preselection(vec![(Handle::new(1), point())], DVec3::ZERO, None);
    assert!(command.step == ExtrudeStep::Pick && command.handles.is_empty());
    command.set_preselection(vec![(Handle::new(2), circle())], DVec3::ZERO, Some(DVec3::Z));
    assert!(command.step == ExtrudeStep::Height);
}
