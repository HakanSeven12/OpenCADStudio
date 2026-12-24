//! REVOLVE and SWEEP say so when a selection holds nothing they can use.

use super::*;
use crate::command::{SelectionEntities, SelectionEntity, SelectionGathering};

fn point() -> EntityType {
    EntityType::Point(document::entities::Point::default())
}

fn circle() -> EntityType {
    let mut circle = document::entities::Circle::new();
    circle.radius = 2.0;
    EntityType::Circle(circle)
}

fn select<C: SelectionEntities + SelectionGathering>(
    command: &mut C,
    entities: Vec<(u64, EntityType)>,
) -> CmdResult {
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
fn revolve_refuses_a_selection_without_a_profile() {
    let mut command = RevolveCommand::new([0.0; 4], 4);
    assert!(matches!(select(&mut command, vec![(1, point())]), CmdResult::ReportError(_)));
    assert!(command.step == RevolveStep::Pick && command.handles.is_empty());
    assert!(matches!(select(&mut command, vec![(2, circle())]), CmdResult::NeedPoint));
    assert_eq!(command.handles, [Handle::new(2)]);
}

#[test]
fn sweep_refuses_a_selection_without_a_profile() {
    let mut command = SweepCommand::new([0.0; 4], 4);
    assert!(matches!(select(&mut command, vec![(1, point())]), CmdResult::ReportError(_)));
    assert!(command.step == SweepStep::PickProfiles && command.profiles.is_empty());
    assert!(matches!(select(&mut command, vec![(2, circle())]), CmdResult::NeedPoint));
    assert!(command.contains_profile(Handle::new(2)));
}
