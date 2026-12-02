//! How the application handles `ClipboardMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::TableMsg;
use crate::ui::messages::ClipboardMsg;

impl OpenCADStudio {
    pub(super) fn update_clipboard(&mut self, msg: ClipboardMsg) -> Task<Message> {
        match msg {
            // Ctrl+V. The MText editor and (on the web) the TEXT editor read the
            // system clipboard asynchronously — the only paste path that works
            // in the browser, where the synchronous clipboard the iced
            // text_input expects is empty. With no editor open, drawing objects
            // take priority and system text is used when that clipboard is empty.
            ClipboardMsg::PasteShortcut => self.on_paste_shortcut(),

            // A focused text input pastes text natively: another field keeps
            // Ctrl+V to itself, and the command line must not get the text a
            // second time. Copied objects still paste over the command line.
            // The paste shortcut already places the drawing's own copy; only
            // markup from another program is read back to come in as a picture.
            ClipboardMsg::PasteShortcutResolved(focus) => {
                use super::super::PasteFocus;
                if focus == PasteFocus::Field {
                    Task::none()
                } else if self.mtext_editor.is_none()
                    && self.tabs[self.active_tab].scene.session.selection_set.table_cells.is_some()
                {
                    // Selected cells take the clipboard text; the command
                    // line's own paste of it is undone.
                    if focus == PasteFocus::CommandLine {
                        self.command_line.input.clear();
                    }
                    #[cfg(target_arch = "wasm32")]
                    return Task::perform(
                        crate::sys::read_clipboard_text(),
                        |v0| Message::Table(TableMsg::CellsPaste(v0)),
                    );
                    #[cfg(not(target_arch = "wasm32"))]
                    iced::clipboard::read_text().map(|result| {
                        Message::Table(TableMsg::CellsPaste(result.ok().map(|text| (*text).clone())))
                    })
                } else if !self.copied.clipboard.is_empty() {
                    self.update(Message::Command("PASTECLIP".to_string()))
                } else if focus == PasteFocus::CommandLine
                    && !(self.dyn_capturing()
                        && self.text_inline.is_none()
                        && !self.mtext_editor.as_ref().is_some_and(|e| e.show_preview))
                {
                    // The command line pasted it natively. While dynamic input
                    // holds the keystrokes the field is read-only, so the
                    // text is read here and typed in as rows. (#1883)
                    Task::none()
                } else {
                    self.read_system_clipboard_for_paste()
                }
            }
            ClipboardMsg::PasteAsHyperlink(text) => self.paste_as_hyperlink(text),
            ClipboardMsg::PasteSpecial(text, picture, link) => {
                let i = self.active_tab;
                let waiting = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|command| command.name() == "PASTESPEC");
                if !waiting {
                    return Task::none();
                }
                let text = text.filter(|text| !text.trim().is_empty());
                let nothing = text.is_none() && picture.is_none() && link.is_none();
                if nothing && self.copied.clipboard.is_empty() {
                    // Nothing to paste in any format.
                    self.tabs[i].active_cmd = None;
                    self.command_line
                        .push_error(crate::tr!("clipboard", "no-supported-content").as_ref());
                    return Task::none();
                }
                // Every format is known now: ask for one of them.
                let command = self.paste_special_command(i, text.as_deref(), link, picture);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(command);
                self.push_ucs_to_cmd(i);
                Task::none()
            }
            ClipboardMsg::SystemClipboardPaste(result) => {
                use super::super::SystemClipboardText as Text;

                match result {
                    // SVG markup (from another program, or another OCS)
                    // comes in as drawing, placed by the insertion prompts.
                    Text::Text(text)
                        if text.trim_start().starts_with('<') && text.contains("<svg") =>
                    {
                        self.paste_svg_text(self.active_tab, text)
                    }
                    Text::Text(text) => {
                        // As if typed: rows submit one after another.
                        let typed = format!("{}{text}", self.command_line.input);
                        Task::batch([
                            self.update(Message::CommandInput(typed)),
                            self.focus_cmd_input(),
                        ])
                    }
                    Text::EmptyOrUnsupported => {
                        // No text — the clipboard may still hold an IMAGE (a
                        // pasted screenshot). Read it and attach it the way the
                        // IMAGE command's pick does; only when that also finds
                        // nothing does the unsupported-content error surface.
                        self.read_system_clipboard_image()
                    }
                    Text::Unavailable => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "unavailable").as_ref());
                        Task::none()
                    }
                    Text::Occupied => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "occupied").as_ref());
                        Task::none()
                    }
                    Text::ConversionFailed => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "conversion-failed").as_ref());
                        Task::none()
                    }
                }
            }
            // The clipboard-image fallback of a text-less paste either
            // attaches the image or falls back to the same error the text
            // path reports when nothing readable was on the clipboard.
            ClipboardMsg::SystemClipboardPasteImage(image) => match image {
                Some((name, bytes)) => self.paste_clipboard_image(name, bytes),
                None => {
                    self.command_line
                        .push_error(crate::tr!("clipboard", "no-supported-content").as_ref());
                    Task::none()
                }
            },
        }
    }
}
