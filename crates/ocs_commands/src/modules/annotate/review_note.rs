//! REVIEWNOTE: place a review note. The command asks for the point; the
//! note dialog then takes the first comment.

use glam::DVec3;

use crate::command::{CadCommand, CmdResult};
use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub const ICON: IconKind =
    IconKind::Svg(include_bytes!("../../../../../assets/icons/reviewnote.svg"));

/// What the host runs with the picked world point.
pub const POINT_PICKED: &str = "REVIEWNOTE_POINT_PICKED";
/// What the host runs for the Resolved keyword.
pub const RESOLVED: &str = "REVIEWNOTE_RESOLVED";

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

    fn options(&self) -> Vec<crate::command::CmdOption> {
        vec![crate::command::CmdOption::new(
            &crate::tr!("review-note-dialog", "resolved-option"),
            "RESOLVED",
        )]
    }

    /// The Resolved keyword shows or hides the resolved notes.
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().to_ascii_uppercase();
        (!word.is_empty() && "RESOLVED".starts_with(&word))
            .then(|| CmdResult::Dispatch(RESOLVED.to_string()))
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["REVIEWNOTE"]
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_point_goes_to_the_host() {
        let mut command = ReviewNotePointCommand;
        match command.on_point(DVec3::new(5.0, -2.5, 0.0)) {
            CmdResult::Dispatch(line) => assert_eq!(line, "REVIEWNOTE_POINT_PICKED 5 -2.5 0"),
            _ => panic!("the point is not dispatched"),
        }
    }

    #[test]
    fn the_resolved_keyword_goes_to_the_host() {
        for typed in ["R", "resolved"] {
            match ReviewNotePointCommand.on_text_input(typed) {
                Some(CmdResult::Dispatch(line)) => assert_eq!(line, "REVIEWNOTE_RESOLVED"),
                _ => panic!("{typed} is not dispatched"),
            }
        }
        assert!(ReviewNotePointCommand.on_text_input("x").is_none());
    }
}
