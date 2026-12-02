//! How the application handles `ScriptMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ScriptMsg;

impl OpenCADStudio {
    pub(super) fn update_script(&mut self, msg: ScriptMsg) -> Task<Message> {
        match msg {
            ScriptMsg::Line(line) => self.feed_script_line(&line),
            ScriptMsg::Pump => self.pump_script(),
            // Web SCRIPT: the picked .scr file arrived — run it through the
            // same runner the native path feeds.
            #[cfg(target_arch = "wasm32")]
            ScriptMsg::FilePicked(Some((name, text))) => self.run_script(&name, &text),
            #[cfg(target_arch = "wasm32")]
            ScriptMsg::FilePicked(None) => Task::none(),
        }
    }
}
