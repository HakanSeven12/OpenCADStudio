//! How the application handles `TextInlineMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::TextInlineMsg;

impl OpenCADStudio {
    pub(super) fn update_text_inline(&mut self, msg: TextInlineMsg) -> Task<Message> {
        match msg {
            TextInlineMsg::Input(s) => {
                if let Some(ed) = self.text_inline.as_mut() {
                    ed.value = s;
                }
                Task::none()
            }
            TextInlineMsg::PasteClip(text) => {
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    // Single-line field: collapse newlines, append at the end.
                    let flat = text.replace(['\r', '\n'], " ");
                    if let Some(ed) = self.text_inline.as_mut() {
                        ed.value.push_str(&flat);
                    }
                }
                Task::none()
            }
            TextInlineMsg::Ok => {
                let committed = self.text_inline_commit();
                self.post_editor_closed(committed)
            }
        }
    }
}
