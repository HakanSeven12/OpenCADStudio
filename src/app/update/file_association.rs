//! How the application handles `FileAssociationMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::FileAssociationMsg;

impl OpenCADStudio {
    pub(super) fn update_file_association(&mut self, msg: FileAssociationMsg) -> Task<Message> {
        match msg {
            FileAssociationMsg::Yes => {
                self.prefs.file_assoc_enabled = true;
                self.mark_assoc_prompted();
                self.close_active_modal();
                // set_default_app registers the handler first, then makes us the
                // default — boot no longer does this automatically.
                Task::perform(
                    crate::io::file_association::set_default_app(),
                    |v0| Message::FileAssociation(FileAssociationMsg::AssocResult(v0)),
                )
            }
            FileAssociationMsg::No => {
                self.prefs.file_assoc_enabled = false;
                self.mark_assoc_prompted();
                self.close_active_modal();
                Task::none()
            }
            FileAssociationMsg::AssocResult(result) => {
                match result {
                    Ok(msg) => self.command_line.push_info(&msg),
                    Err(err) => self
                        .command_line
                        .push_error(crate::tf!("Could not set default app: {err}").as_ref()),
                }
                Task::none()
            }
        }
    }
}
