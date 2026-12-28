//! REVIEWNOTE: place a review note. The command asks for the point; the
//! note dialog then takes the first comment.

use glam::DVec3;

use crate::command::{CadCommand, CmdResult, InputKind};
use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub const ICON: IconKind =
    IconKind::Svg(include_bytes!("../../../../../assets/icons/reviewnote.svg"));

/// What the host runs with the picked world point.
pub const POINT_PICKED: &str = "REVIEWNOTE_POINT_PICKED";
/// What the host runs for the Resolved keyword.
pub const RESOLVED: &str = "REVIEWNOTE_RESOLVED";
/// What the host runs, with the size, to give every note in the space the
/// marker size typed at the Size keyword.
pub const SIZE: &str = "REVIEWNOTE_SIZE";

pub fn tool() -> ToolDef {
    ToolDef {
        id: "REVIEWNOTE",
        label: "Review Note",
        icon: ICON,
        event: ModuleEvent::Command("REVIEWNOTE".to_string()),
    }
}

/// Asks for the place of a new note. With the Size keyword it asks for the
/// marker size of the notes in this space instead.
#[derive(Default)]
pub struct ReviewNotePointCommand {
    /// The marker size the notes in this space share; `None` when the space
    /// has no note, and then there is no Size keyword.
    size: Option<f64>,
    /// The Size keyword was typed: the next answer is the size.
    size_pending: bool,
}

impl ReviewNotePointCommand {
    pub fn new(size: Option<f64>) -> Self {
        Self {
            size,
            size_pending: false,
        }
    }
}

impl CadCommand for ReviewNotePointCommand {
    fn name(&self) -> &'static str {
        "REVIEWNOTE"
    }

    fn prompt(&self) -> String {
        match self.size {
            Some(size) if self.size_pending => crate::tr!(
                "review-note-dialog",
                "size-prompt",
                size = crate::entities::prompt_values::length(size)
            ),
            Some(_) => crate::tr!("review-note-dialog", "prompt-with-size"),
            None => crate::tr!("review-note-dialog", "prompt"),
        }
    }

    fn input_kind(&self) -> InputKind {
        if self.size_pending {
            InputKind::SingleToken
        } else {
            InputKind::Point
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.size_pending {
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!("{POINT_PICKED} {} {} {}", pt.x, pt.y, pt.z))
    }

    /// At the size prompt, Enter gives every note the size shown, so it
    /// makes a drawing whose notes differ in size even.
    fn on_enter(&mut self) -> CmdResult {
        match self.size {
            Some(size) if self.size_pending => CmdResult::Dispatch(format!("{SIZE} {size}")),
            _ => CmdResult::Cancel,
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        if self.size_pending {
            return Vec::new();
        }
        let mut options = vec![crate::command::CmdOption::new(
            &crate::tr!("review-note-dialog", "resolved-option"),
            "RESOLVED",
        )];
        if self.size.is_some() {
            options.push(crate::command::CmdOption::new(
                &crate::tr!("review-note-dialog", "size-option"),
                "SIZE",
            ));
        }
        options
    }

    /// The Resolved keyword shows or hides the resolved notes; the Size
    /// keyword asks for the marker size.
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.size_pending {
            let size = crate::entities::common::parse_typed_length(text.trim())
                .filter(|size| crate::entities::common::typed_value_in_range(*size));
            return Some(match size {
                Some(size) if size > 0.0 => CmdResult::Dispatch(format!("{SIZE} {size}")),
                Some(_) => {
                    CmdResult::ReportError(crate::t!("Value must be positive.").into_owned())
                }
                None => CmdResult::ReportError(
                    crate::t!("Requires numeric distance or two points.").into_owned(),
                ),
            });
        }
        let word = text.trim().to_ascii_uppercase();
        if word.is_empty() {
            return None;
        }
        if "RESOLVED".starts_with(&word) {
            return Some(CmdResult::Dispatch(RESOLVED.to_string()));
        }
        if self.size.is_some() && "SIZE".starts_with(&word) {
            self.size_pending = true;
            return Some(CmdResult::NeedPoint);
        }
        None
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
        let mut command = ReviewNotePointCommand::default();
        match command.on_point(DVec3::new(5.0, -2.5, 0.0)) {
            CmdResult::Dispatch(line) => assert_eq!(line, "REVIEWNOTE_POINT_PICKED 5 -2.5 0"),
            _ => panic!("the point is not dispatched"),
        }
    }

    #[test]
    fn the_resolved_keyword_goes_to_the_host() {
        for typed in ["R", "resolved"] {
            match ReviewNotePointCommand::default().on_text_input(typed) {
                Some(CmdResult::Dispatch(line)) => assert_eq!(line, "REVIEWNOTE_RESOLVED"),
                _ => panic!("{typed} is not dispatched"),
            }
        }
        assert!(ReviewNotePointCommand::default()
            .on_text_input("x")
            .is_none());
    }

    fn dispatched(result: Option<CmdResult>) -> Option<String> {
        match result {
            Some(CmdResult::Dispatch(line)) => Some(line),
            _ => None,
        }
    }

    fn keywords(command: &ReviewNotePointCommand) -> Vec<String> {
        command.options().into_iter().map(|o| o.keyword).collect()
    }

    #[test]
    fn a_space_without_notes_has_no_size_keyword() {
        let mut command = ReviewNotePointCommand::new(None);
        assert_eq!(keywords(&command), ["RESOLVED"]);
        assert!(!command.prompt().contains("Size"));
        assert!(command.on_text_input("S").is_none());
        assert!(command.on_text_input(" ").is_none());
        assert!(matches!(command.on_enter(), CmdResult::Cancel));
        assert!(matches!(command.input_kind(), InputKind::Point));
    }

    #[test]
    fn the_size_keyword_asks_for_the_size() {
        for typed in ["S", "size"] {
            let mut command = ReviewNotePointCommand::new(Some(2.5));
            assert_eq!(keywords(&command), ["RESOLVED", "SIZE"]);
            assert!(command.prompt().contains("[Resolved/Size]"));
            assert!(matches!(command.on_enter(), CmdResult::Cancel));
            assert!(matches!(
                command.on_text_input(typed),
                Some(CmdResult::NeedPoint)
            ));
            assert!(command.prompt().contains("marker size"));
            assert!(matches!(command.input_kind(), InputKind::SingleToken));
            assert!(keywords(&command).is_empty());
            // A click places no note while the size is asked for.
            assert!(matches!(
                command.on_point(DVec3::ZERO),
                CmdResult::NeedPoint
            ));
            assert_eq!(
                dispatched(Some(command.on_enter())).as_deref(),
                Some("REVIEWNOTE_SIZE 2.5")
            );
        }
    }

    #[test]
    fn only_a_positive_size_goes_to_the_host() {
        let mut command = ReviewNotePointCommand::new(Some(2.5));
        command.on_text_input("S");
        let typed = command.on_text_input(" 7.5 ");
        assert_eq!(dispatched(typed).as_deref(), Some("REVIEWNOTE_SIZE 7.5"));
        for bad in ["0", "-2", "abc", "1e300"] {
            assert!(
                matches!(command.on_text_input(bad), Some(CmdResult::ReportError(_))),
                "{bad}"
            );
        }
    }
}
