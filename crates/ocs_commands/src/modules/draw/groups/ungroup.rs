// Ungroup tool — ribbon definition + CadCommand implementation.

use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub fn tool() -> ToolDef {
    ToolDef {
        id: "UNGROUP",
        label: "Ungroup",
        icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/ungroup.svg")),
        event: ModuleEvent::Command("UNGROUP".to_string()),
    }
}

// ── CadCommand implementation ─────────────────────────────────────────────

use crate::t;
use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

pub struct UngroupCommand;

impl Default for UngroupCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl UngroupCommand {
    pub fn new() -> Self {
        Self
    }
}

impl CadCommand for UngroupCommand {
    fn name(&self) -> &'static str {
        "UNGROUP"
    }

    fn prompt(&self) -> String {
        t!("UNGROUP  Select grouped objects:").into_owned()
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn hover_entity(&self) -> Option<&dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn hover_entity_mut(&mut self) -> Option<&mut dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for UngroupCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if handles.is_empty() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Edit(DocumentEdit::DeleteGroups { handles })
    }
}

impl crate::command::HoverEntity for UngroupCommand {
    fn on_hover_entity(&mut self, _handle: Handle, _pt: DVec3) -> Vec<WireModel> {
        vec![]
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["UNGROUP"]
}); // UngroupCommand
