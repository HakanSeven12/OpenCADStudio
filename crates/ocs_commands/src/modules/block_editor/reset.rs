use crate::command::{CadCommand, CmdResult};
use document::Handle;

inventory::submit!(crate::command::CommandRegistration {
    names: &["RESETBLOCK"]
});

#[derive(Default)]
pub struct ResetCommand {
    handles: Vec<Handle>,
}

impl ResetCommand {
    pub fn new() -> Self {
        Self { handles: vec![] }
    }
}

impl CadCommand for ResetCommand {
    fn name(&self) -> &'static str {
        "RESETBLOCK"
    }
    fn prompt(&self) -> String {
        crate::t!("RESETBLOCK  Select dynamic block references, then press Enter:").into_owned()
    }
    fn on_point(&mut self, _: glam::DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        if self.handles.is_empty() {
            CmdResult::Cancel
        } else {
            CmdResult::Relaunch("RESETBLOCK APPLY".into(), std::mem::take(&mut self.handles))
        }
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for ResetCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.handles = handles;
        CmdResult::NeedPoint
    }
}
