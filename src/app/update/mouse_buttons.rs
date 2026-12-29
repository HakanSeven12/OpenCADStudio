//! The right and middle mouse buttons run what the customization file gives
//! them (`crate::ui::cui::mouse`), and what the settings kept of them
//! before moves there.

use iced::Task;

use crate::app::shortcuts::{commands_by_action, macro_action, INPUT_ACTIONS};
use crate::app::OpenCADStudio;
use crate::ui::cui::edit_workspace::command_for;
use crate::ui::cui::merge::Cui;
use crate::ui::cui::{mouse, CuiFile, Tool};
use crate::ui::message::Message;

/// The user's file of `cui` with the buttons `keys` name (`CTRL+RIGHTCLICK`)
/// running those commands; an empty one clears the button.
fn with_buttons(cui: &Cui, keys: &[(String, String)]) -> CuiFile {
    let resolved = cui.resolved();
    let mut by_action = commands_by_action(resolved);
    let mut user = cui.user().clone();
    for (key, action) in keys {
        let Some((group, button)) = mouse::button_of_key(key) else {
            continue;
        };
        let action = action.trim().to_uppercase();
        let id = if action.is_empty() {
            String::new()
        } else {
            // One made for a button is there for the next.
            let made = by_action.entry(action).or_insert_with_key(|action| {
                let tool = Tool {
                    title: action.clone(),
                    command: format!("^C^C_{action}"),
                    ..Tool::default()
                };
                command_for(&mut user, resolved, &tool)
            });
            made.clone()
        };
        let now = resolved.mouse_button(group, button);
        let now = now.map(|slot| slot.command.as_str()).unwrap_or_default();
        if !now.eq_ignore_ascii_case(&id) {
            mouse::put_button(&mut user, group, button, &id);
        }
    }
    user
}

impl OpenCADStudio {
    /// The macro mouse button `button` has with the keys held now.
    fn mouse_button_macro(&self, button: usize) -> Option<&str> {
        let group = mouse::group_for(self.keys.shift_down, self.keys.ctrl_down);
        let cui = self.cui.resolved();
        let slot = cui.mouse_button(group, button)?;
        Some(cui.command(&slot.command)?.macro_.as_str())
    }

    /// Whether mouse button `button` has a command with the keys held now.
    pub(super) fn mouse_button_runs(&self, button: usize) -> bool {
        self.mouse_button_macro(button).is_some()
    }

    /// Run what mouse button `button` has with the keys held now; `None`
    /// when it has nothing and does what it does by itself.
    pub(super) fn run_mouse_button(&mut self, button: usize) -> Option<Task<Message>> {
        let macro_ = self.mouse_button_macro(button)?.to_owned();
        // An action of the key table that is no command.
        if let Some(action) = macro_action(&macro_) {
            if INPUT_ACTIONS.contains(&action.as_str()) {
                return Some(self.run_action(&action));
            }
        }
        Some(self.update(Message::MenuCommand(macro_)))
    }

    /// Give mouse buttons their command by key name, as SHORTCUTS SET and a
    /// file of keys do: in the user's customization file, and in the
    /// Customize window's working copy. Whether the file could be written.
    pub(in crate::app) fn set_mouse_keys(&mut self, keys: &[(String, String)]) -> bool {
        let draft = self
            .cui_editor
            .as_mut()
            .and_then(|state| state.draft.as_mut());
        if let Some(draft) = draft {
            let user = with_buttons(&draft.cui, keys);
            draft.cui.set_user(user);
        }
        let user = with_buttons(&self.cui, keys);
        if user == *self.cui.user() {
            return true;
        }
        self.store_user_cui(user)
    }

    /// `user` in effect and written; whether that worked.
    fn store_user_cui(&mut self, user: CuiFile) -> bool {
        let saved = crate::ui::cui::store::save_user(&user);
        let written = saved.is_ok();
        self.note_cui_save(saved);
        self.cui.set_user(user);
        self.cui_changed();
        written
    }

    /// Settings from before the customization file had the mouse buttons and
    /// the double-click actions: what the user had changed there moves into
    /// their file, once. Not written, it stays for the next start.
    pub(in crate::app) fn migrate_mouse(&mut self) {
        let keys: Vec<(String, String)> = self
            .shortcut_editor
            .shortcut_bindings
            .iter()
            .filter(|(key, _)| mouse::button_of_key(key).is_some())
            .map(|(key, action)| (key.clone(), action.clone()))
            .collect();
        let refedit = self.prefs.double_click_block_refedit;
        let attedit = self.prefs.double_click_block_attedit;
        if keys.is_empty() && refedit.is_none() && attedit.is_none() {
            return;
        }
        let mut user = with_buttons(&self.cui, &keys);
        let resolved = self.cui.resolved();
        let of_block = if refedit == Some(true) {
            commands_by_action(resolved).get("REFEDIT").cloned()
        } else {
            resolved.double_click("BLOCKREF").map(|d| d.command.clone())
        };
        let kinds = [
            ("BLOCKREF", refedit == Some(true)),
            ("DYNBLOCKREF", refedit == Some(true)),
            ("ATTBLOCKREF", attedit == Some(false)),
            ("ATTDYNBLOCKREF", attedit == Some(false)),
        ];
        for (kind, changed) in kinds {
            // The file already says: that was set later.
            if !changed || user.double_click(kind).is_some() {
                continue;
            }
            if let Some(command) = &of_block {
                user.double_clicks.push(mouse::DoubleClick {
                    kind: kind.to_string(),
                    command: command.clone(),
                    ..mouse::DoubleClick::default()
                });
            }
        }
        if user != *self.cui.user() && !self.store_user_cui(user) {
            return;
        }
        self.prefs.double_click_block_refedit = None;
        self.prefs.double_click_block_attedit = None;
        for (key, _) in &keys {
            self.shortcut_editor.shortcut_bindings.remove(key);
        }
        self.save_config();
    }
}

#[cfg(test)]
#[path = "mouse_buttons_tests.rs"]
mod tests;
