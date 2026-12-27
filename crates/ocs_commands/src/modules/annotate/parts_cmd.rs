// PARTSLIST, AUTOBALLOON and PARTSLISTEDIT: the numbered parts of the
// assemblies a layout viewport shows, as a table and as balloons.
//
// Workflow:
//   1. Select the viewport (skipped when one is selected, or the layout
//      has only one)
//   2. PARTSLIST: specify the table's insertion point
//
// The host does the rest (`app::commands::parts_list`), handed
// `_PARTSLISTPLACE x,y,z viewport` and `_PARTSLISTFOR command viewport`.

use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdResult};
use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub fn list_tool() -> ToolDef {
    ToolDef {
        id: "PARTSLIST",
        label: "Parts List",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/parts_list.svg")),
        event: ModuleEvent::Command("PARTSLIST".to_string()),
    }
}

pub fn balloon_tool() -> ToolDef {
    ToolDef {
        id: "AUTOBALLOON",
        label: "Auto Balloon",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/auto_balloon.svg")),
        event: ModuleEvent::Command("AUTOBALLOON".to_string()),
    }
}

pub fn edit_tool() -> ToolDef {
    ToolDef {
        id: "PARTSLISTEDIT",
        label: "Edit Parts List",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/parts_list_edit.svg")),
        event: ModuleEvent::Command("PARTSLISTEDIT".to_string()),
    }
}

pub struct PartsCommand {
    name: &'static str,
    viewport: Option<Handle>,
    picked: Option<EntityType>,
}

impl PartsCommand {
    /// Asks for the viewport of the command `name`.
    pub fn pick(name: &'static str) -> Self {
        Self { name, viewport: None, picked: None }
    }

    /// Asks where the table of `viewport` goes.
    pub fn place(viewport: Handle) -> Self {
        Self { name: "PARTSLIST", viewport: Some(viewport), picked: None }
    }
}

impl CadCommand for PartsCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        let step = if self.viewport.is_none() {
            crate::t!("Select a viewport:")
        } else {
            crate::t!("Specify insertion point:")
        };
        format!("{}  {step}", self.name)
    }

    fn needs_entity_pick(&self) -> bool {
        self.viewport.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        // Which viewport a table or a balloon belongs to, the host knows.
        if !matches!(
            self.picked.take(),
            Some(EntityType::Viewport(_) | EntityType::Table(_) | EntityType::MultiLeader(_))
        ) {
            return CmdResult::ReportError(crate::t!("Object selected was not a viewport.").into_owned());
        }
        CmdResult::Dispatch(format!("_PARTSLISTFOR {} {:X}", self.name, handle.value()))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.viewport {
            Some(viewport) if pt.is_finite() => CmdResult::Dispatch(format!(
                "_PARTSLISTPLACE {:?},{:?},{:?} {:X}",
                pt.x,
                pt.y,
                pt.z,
                viewport.value()
            )),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for PartsCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["PARTSLIST", "AUTOBALLOON", "PARTSLISTEDIT"] }); // PartsCommand
