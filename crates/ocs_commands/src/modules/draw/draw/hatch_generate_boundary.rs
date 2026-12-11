//! HATCHGENERATEBOUNDARY: a polyline round every loop of the selected
//! hatches, not associated with them (#4711). The hatches stay as they are;
//! the boundaries are drawn the way HATCHEDIT's recreate Boundary draws one.

use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdResult, SelectionEntity, WorkingPlane};

#[derive(Default)]
pub struct HatchGenerateBoundaryCommand {
    boundaries: Vec<EntityType>,
}

impl CadCommand for HatchGenerateBoundaryCommand {
    fn name(&self) -> &'static str {
        "HATCHGENERATEBOUNDARY"
    }

    fn prompt(&self) -> String {
        crate::t!("Select objects:").into_owned()
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for HatchGenerateBoundaryCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        if self.boundaries.is_empty() {
            return CmdResult::Cancel;
        }
        CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(std::mem::take(&mut self.boundaries)))
    }
}

impl crate::command::SelectionEntities for HatchGenerateBoundaryCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }

    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        self.boundaries = entities
            .iter()
            .filter_map(|selected| match &selected.entity {
                EntityType::Hatch(hatch) => Some(hatch),
                _ => None,
            })
            .flat_map(|hatch| {
                let storage = crate::entities::curve::ocs_plane(hatch.normal, hatch.elevation);
                let plane = WorkingPlane::new(
                    DVec3::from_array(storage.origin),
                    DVec3::from_array(storage.x_axis),
                    DVec3::from_array(storage.y_axis),
                );
                crate::scene::boundary_entities(&crate::scene::hatch_boundary_rings(hatch), plane)
            })
            .collect();
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["HATCHGENERATEBOUNDARY"]
});

inventory::submit!(crate::command::CommandStart::new(&["HATCHGENERATEBOUNDARY"], || Box::new(
    HatchGenerateBoundaryCommand::default()
)));
