//! REVIEWNOTE: place a review note. The command asks for the point; the
//! note dialog then takes the first comment.

use glam::DVec3;

use crate::command::{CadCommand, CmdResult};
use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub const ICON: IconKind =
    IconKind::Svg(include_bytes!("../../../../../assets/icons/reviewnote.svg"));

/// What the host runs with the picked world point.
pub const POINT_PICKED: &str = "REVIEWNOTE_POINT_PICKED";

pub fn tool() -> ToolDef {
    ToolDef {
        id: "REVIEWNOTE",
        label: "Review Note",
        icon: ICON,
        event: ModuleEvent::Command("REVIEWNOTE".to_string()),
    }
}

/// Asks for the place of a new note.
pub struct ReviewNotePointCommand;

impl CadCommand for ReviewNotePointCommand {
    fn name(&self) -> &'static str {
        "REVIEWNOTE"
    }

    fn prompt(&self) -> String {
        crate::tr!("review-note-dialog", "prompt")
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("{POINT_PICKED} {} {} {}", pt.x, pt.y, pt.z))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["REVIEWNOTE"]
});
