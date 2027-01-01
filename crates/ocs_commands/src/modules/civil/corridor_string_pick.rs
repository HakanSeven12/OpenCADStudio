//! The line Corridor Properties steps aside for: one 3D line a strip takes
//! its crossfall from, or one to take the place of a line that is gone,
//! picked in the drawing and ended by Enter.

use crate::command::{CadCommand, CmdResult, InputKind, SelectionEntity};
use document::Handle;

/// Hands the picked string back to the panel: `_CORRIDOR_STRING_PICKED
/// <handle hex>`; alone, nothing was picked. The panel says whether the
/// object has levels a strip can take.
pub const STRING_PICKED: &str = "_CORRIDOR_STRING_PICKED";

#[derive(Default)]
pub struct StringPickCommand {
    picked: Option<Handle>,
    /// For a line that is gone, not a crossfall string.
    gone: bool,
}

impl StringPickCommand {
    /// The pick of a line to take the place of one that is gone.
    pub fn for_gone() -> Self {
        Self { picked: None, gone: true }
    }
}

impl CadCommand for StringPickCommand {
    fn name(&self) -> &'static str {
        "EDITCORRIDORPROPERTIES"
    }

    fn prompt(&self) -> String {
        if self.gone {
            return crate::t!("Select the line to put in the place of the one gone, then press Enter:").into_owned();
        }
        crate::t!("Select the string the crossfall is taken from, then press Enter:").into_owned()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        let handle = self.picked.map(|h| format!(" {:X}", h.value())).unwrap_or_default();
        CmdResult::Dispatch(format!("{STRING_PICKED}{handle}"))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(STRING_PICKED.into())
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for StringPickCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        CmdResult::NeedPoint
    }
}

impl crate::command::SelectionEntities for StringPickCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        self.picked = entities.last().map(|e| e.handle);
    }
}
