//! Which window, list or menu takes a key before the message reaches the
//! drawing or the command line.

use super::*;

impl OpenCADStudio {
    /// Gives a keystroke to what owns the keyboard now. `None` lets the
    /// message go on.
    pub(super) fn intercept_key(&mut self, msg: &Message) -> Option<Task<Message>> {
        if let Some(task) = self.color_panel_key(msg) {
            return Some(task);
        }
        // A modal dialog must capture the keyboard the same way it already
        // captures the mouse. Otherwise keystrokes from the global key
        // subscription leak past the modal into the command line and fire as
        // commands once the dialog closes. While a modal is open, Escape
        // closes it and every other keystroke-derived message is swallowed;
        // the modal's own text fields keep working because they emit their own
        // (non-blocked) messages. (#126)
        self.note_style_list_keys(msg);
        if let Some(task) = self.modal_list_arrow(msg) {
            return Some(task);
        }
        // F3 and Shift+F3 do nothing while the Customize window is open.
        if self.active_modal == Some(crate::app::ModalKind::Cui)
            && matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key))
                if matches!(key.as_str(), "F3" | "SHIFT+F3"))
        {
            return Some(Task::none());
        }
        // Esc while a toolbar is dragged puts it back where it was, and
        // closes an open flyout.
        if self.toolbars_ui.open_flyout.is_some()
            && (matches!(msg, Message::CommandLine(CommandLineMsg::Escape))
                || matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key.rsplit('+').next() == Some("ESCAPE")))
        {
            return Some(self.update_toolbars(crate::ui::toolbars::Msg::FlyoutClose));
        }
        if self.toolbars_ui.gesture.is_some()
            && (matches!(msg, Message::CommandLine(CommandLineMsg::Escape))
                || matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key.rsplit('+').next() == Some("ESCAPE")))
        {
            return Some(self.update_toolbars(crate::ui::toolbars::Msg::Cancel));
        }
        if let Some(kind) = self.active_modal {
            if let Some(task) = self.modal_key(kind, msg) {
                return Some(task);
            }
        }
        self.panel_key(msg)
    }

    fn color_panel_key(&mut self, msg: &Message) -> Option<Task<Message>> {
        // The Select Color panel can open on top of another dialog, so it
        // takes the keyboard first: Esc cancels, Enter confirms, the arrows
        // walk the index palette, and every other keystroke is swallowed.
        self.colors.color_picker.as_ref()?;
        use crate::ui::color_select::ColorPickerMsg;
        match msg {
            Message::CommandLine(CommandLineMsg::Escape) => {
                return Some(self.update(Message::ColorPicker(ColorPickerMsg::Cancel)));
            }
            Message::CommandLine(CommandLineMsg::Finalize) => {
                return Some(self.update(Message::ColorPicker(ColorPickerMsg::Ok)));
            }
            Message::Shortcut(ShortcutMsg::Pressed(key)) => match key.rsplit('+').next() {
                Some("ESCAPE") => {
                    return Some(self.update(Message::ColorPicker(ColorPickerMsg::Cancel)));
                }
                Some("ENTER" | "RETURN") => {
                    return Some(self.update(Message::ColorPicker(ColorPickerMsg::Ok)));
                }
                Some("TAB") => {
                    return Some(crate::ui::color_select::picker::focus_step(
                        !key.contains("SHIFT+"),
                    ));
                }
                _ => {}
            },
            Message::ArrowKeyPressed { direction, .. } => {
                return Some(self.update(Message::ColorPicker(ColorPickerMsg::Arrow(*direction))));
            }
            _ => {}
        }
        if is_modal_blocked_key_msg(msg) {
            return Some(Task::none());
        }
        None
    }

    /// A key while the dialog `kind` is open.
    fn modal_key(&mut self, kind: crate::app::ModalKind, msg: &Message) -> Option<Task<Message>> {
        // Tab and Shift+Tab move between the dialog's text fields; the
        // key is not swallowed with the other shortcuts below.
        if let Message::Shortcut(ShortcutMsg::Pressed(key)) = msg {
            if matches!(key.as_str(), "TAB" | "SHIFT+TAB") {
                return Some(crate::ui::modal::dialog_focus_step(kind, key == "TAB"));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.active_modal == Some(crate::app::ModalKind::DocxDrop)
            && (matches!(
                msg,
                Message::CommandLine(CommandLineMsg::Submit | CommandLineMsg::Finalize)
            ) || matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key))
                if matches!(key.as_str(), "ENTER" | "RETURN")))
        {
            return Some(self.choose_docx_drop(true));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.active_modal == Some(crate::app::ModalKind::SpreadsheetDrop)
            && (matches!(
                msg,
                Message::CommandLine(CommandLineMsg::Submit | CommandLineMsg::Finalize)
            ) || matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key))
                if matches!(key.as_str(), "ENTER" | "RETURN")))
        {
            return Some(self.choose_spreadsheet_drop(false));
        }
        // Customize: Enter imports what is ticked. Its other dialogs have
        // a field that takes Enter itself.
        if kind == crate::app::ModalKind::Cui
            && (matches!(msg, Message::CommandLine(CommandLineMsg::Submit))
                || matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key == "ENTER"))
            && self.cui_editor.as_ref().is_some_and(|state| {
                use crate::ui::window::cui_editor::Dialog;
                matches!(state.dialog, Some(Dialog::Import(_)))
            })
        {
            return Some(self.update_cui_editor(crate::ui::window::cui_editor::Msg::DialogOk));
        }
        if self.active_modal == Some(crate::app::ModalKind::Unsaved) {
            if let Some(answer) = self.unsaved_dialog_answer(msg) {
                return Some(self.update(answer));
            }
        }
        if matches!(msg, Message::CommandLine(CommandLineMsg::Escape))
            || matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key.rsplit('+').next() == Some("ESCAPE"))
        {
            return Some(self.modal_escape(kind));
        }
        // Enter presses the dialog's default button.
        if matches!(msg, Message::CommandLine(CommandLineMsg::Finalize))
            || matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if matches!(key.rsplit('+').next(), Some("ENTER" | "RETURN")))
        {
            return Some(match self.dialog_enter_answer(kind) {
                Some(answer) => self.update(answer),
                None => Task::none(),
            });
        }
        // The help key opens the page of the dialog that is up.
        if let Message::Shortcut(ShortcutMsg::Pressed(key)) = msg {
            if self
                .shortcut_editor
                .shortcut_bindings
                .get(key)
                .is_some_and(|action| action.eq_ignore_ascii_case("HELP"))
            {
                let topic = self.help_context();
                return Some(self.open_help(topic.as_deref()));
            }
        }
        if is_modal_blocked_key_msg(msg) {
            return Some(Task::none());
        }
        None
    }

    /// The answer a key gives to the Save changes question.
    fn unsaved_dialog_answer(&self, msg: &Message) -> Option<Message> {
        let letter = match msg {
            Message::CommandLine(CommandLineMsg::AppendChar(s))
                if s.chars().count() == 1 =>
            {
                s.chars().next().map(|c| c.to_ascii_uppercase())
            }
            Message::Shortcut(ShortcutMsg::Pressed(key)) if key.len() == 1 => {
                key.chars().next()
            }
            // Enter takes the default answer, Save.
            Message::CommandLine(CommandLineMsg::Submit) => Some('S'),
            Message::Shortcut(ShortcutMsg::Pressed(key)) if key == "ENTER" => Some('S'),
            _ => None,
        };
        // In the quit list Enter applies the ticks as they are.
        let enter = matches!(msg, Message::CommandLine(CommandLineMsg::Submit))
            || matches!(msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key == "ENTER");
        match letter {
            Some('S') if enter && self.quit_list_shown() => {
                Some(Message::UnsavedDialog(UnsavedDialogMsg::Apply))
            }
            Some('S') => Some(Message::UnsavedDialog(UnsavedDialogMsg::Save)),
            Some('N') => Some(Message::UnsavedDialog(UnsavedDialogMsg::Discard)),
            Some('C') => Some(Message::UnsavedDialog(UnsavedDialogMsg::Cancel)),
            _ => None,
        }
    }

    /// Escape while the dialog `kind` is open.
    fn modal_escape(&mut self, kind: crate::app::ModalKind) -> Task<Message> {
        // A question or short form open in the dialog takes Escape
        // first: it closes, and the next Escape closes the dialog.
        if let Some(cancel) = self.dialog_escape_answer(kind) {
            return self.update(cancel);
        }
        // Customize: Esc closes its open dialog or menu first; the
        // next Esc closes the window.
        if self.active_modal == Some(crate::app::ModalKind::Cui) {
            if let Some(state) = self.cui_editor.as_ref() {
                let close = if state.dialog.is_some() {
                    Some(crate::ui::window::cui_editor::Msg::Dialog(None))
                } else if state.tree_menu.is_some() || state.add_menu {
                    Some(crate::ui::window::cui_editor::Msg::MenuClose)
                } else if state.list.is_some() {
                    Some(crate::ui::window::cui_editor::Msg::List(None))
                } else {
                    None
                };
                if let Some(close) = close {
                    return self.update_cui_editor(close);
                }
                // On the keys and aliases pages it first takes out a
                // new row that is not finished.
                use crate::ui::window::cui_editor::Node;
                match state.node {
                    Node::Aliases if self.alias_editor.alias_pending_add => {
                        return self.update(Message::Alias(AliasMsg::EditorDraftCancel));
                    }
                    Node::Keyboard
                        if self.shortcut_editor.shortcut_pending_add
                            || self.shortcut_editor.shortcut_taken.is_some() =>
                    {
                        return self.update(Message::Shortcut(ShortcutMsg::CaptureCancel));
                    }
                    // A search is emptied first, too.
                    Node::Aliases if !self.alias_editor.alias_filter.is_empty() => {
                        return self.update(Message::Alias(AliasMsg::EditorFilter(String::new())));
                    }
                    Node::Keyboard if !self.shortcut_editor.shortcut_filter.is_empty() => {
                        return self
                            .update(Message::Shortcut(ShortcutMsg::EditorFilter(String::new())));
                    }
                    _ if state.tree_searching() => {
                        return self.update_cui_editor(
                            crate::ui::window::cui_editor::Msg::TreeSearch(String::new()),
                        );
                    }
                    _ => {}
                }
            }
        }
        if self.active_modal == Some(crate::app::ModalKind::BlockDefinition) {
            if let Some(ref mut state) = self.block_dialogs.block_definition {
                if state.confirm_redefine.is_some() {
                    state.confirm_redefine = None;
                    return Task::none();
                }
                if state.error_message.is_some() {
                    state.error_message = None;
                    return Task::none();
                }
            }
        }
        if self.active_modal == Some(crate::app::ModalKind::WriteBlock) {
            if let Some(ref mut state) = self.dialogs.wblock {
                if state.error_message.is_some() {
                    state.error_message = None;
                    return Task::none();
                }
            }
        }
        // Esc closes an open date field's calendar first; the next
        // Esc closes the dialog (and drops what was typed).
        if self.active_modal == Some(crate::app::ModalKind::PluginDialog)
            && (self
                .plugins
                .plugin_dialog_state
                .as_mut()
                .is_some_and(|state| state.open_calendar.take().is_some())
                || self.escape_closed_a_calendar())
        {
            return Task::none();
        }
        // Likewise a field that reports Enter, such as a search field:
        // Esc empties it first, and the plugin hears of it.
        if self.active_modal == Some(crate::app::ModalKind::PluginDialog) {
            let state = self.plugins.plugin_dialog_state.as_ref();
            if let Some(id) = state.and_then(|state| state.field_to_empty()) {
                return self.update(Message::PluginDialog(PluginDialogMsg::TextChange(id, String::new())));
            }
        }
        self.update(Message::CloseModal)
    }

    /// A key for a panel, a list or a menu over the drawing.
    fn panel_key(&mut self, msg: &Message) -> Option<Task<Message>> {
        // Tab in a Properties field applies it and moves to the next field
        // (Shift+Tab: the previous one) instead of cycling Dynamic Input.
        if let Message::Shortcut(ShortcutMsg::Pressed(key)) = msg {
            if matches!(key.as_str(), "TAB" | "SHIFT+TAB") {
                if let Some(task) = self.prop_tab(key == "TAB") {
                    return Some(task);
                }
            }
        }
        // After a click in the Surface Explorer's list, ↑/↓ move through
        // its rows and Ctrl+↑/↓ move a composite's source (#4772).
        if let Message::ArrowKeyPressed {
            direction: direction @ (crate::app::ArrowKey::Up | crate::app::ArrowKey::Down),
            shortcut,
            ..
        } = msg
        {
            let ctrl = shortcut.to_ascii_uppercase().contains("CTRL+");
            if let Some(task) = self.surface_explorer_arrow(*direction, ctrl) {
                return Some(task);
            }
        }
        // After a click in the Layer manager's table, ↑/↓ move through its
        // rows (#2610).
        if let Message::ArrowKeyPressed {
            direction: direction @ (crate::app::ArrowKey::Up | crate::app::ArrowKey::Down),
            extend_selection,
            ..
        } = msg
        {
            let down = matches!(direction, crate::app::ArrowKey::Down);
            if let Some(task) = self.layer_manager_arrow(down, *extend_selection) {
                return Some(task);
            }
            // After a click in the Files palette's or the External
            // References list.
            if let Some(task) = self.files_palette_arrow(*direction) {
                return Some(task);
            }
            if let Some(task) = self.xref_manager_arrow(*direction) {
                return Some(task);
            }
            if let Some(task) = self.panel_lists_arrow(*direction) {
                return Some(task);
            }
        }
        // After a click in the Quick Profile pallet across an alignment, the
        // arrows step along it.
        if let Message::ArrowKeyPressed { direction, .. } = msg {
            if let Some(task) = self.quick_profile_arrow(*direction) {
                return Some(task);
            }
        }
        // With Dynamic Input on, Down opens the running command's options at
        // the cursor, the first one highlighted; arrows and Enter then drive
        // that menu.
        if let Message::ArrowKeyPressed {
            direction: crate::app::ArrowKey::Down,
            ..
        }
        | Message::CommandLine(CommandLineMsg::ArrowProbe {
            direction: crate::app::ArrowKey::Down,
            ..
        }) = msg
        {
            if !self.context_menu_open() {
                if let Some(task) = self.open_dynamic_options() {
                    return Some(task);
                }
            }
        }
        // Enter (or Space) closes the overlapping-objects list keeping its
        // pick instead of reaching the command line.
        if self.selection_ui.cycle_candidates.is_some() && matches!(msg, Message::CommandLine(CommandLineMsg::Finalize)) {
            return Some(self.update_selection_cycle(crate::ui::popup::cycle_popup::SelectionCycleMsg::Accept));
        }
        // The open right-click context menu owns the keyboard the same way:
        // arrows / Enter / mnemonic letters drive it, any other key closes it
        // and falls through to the command line (the behaviour of commercial solutions).
        if self.context_menu_open() {
            if let Some(task) = self.intercept_context_menu_key(msg) {
                return Some(task);
            }
        }
        // The open quad cursor menu owns the keyboard the same way: Escape
        // closes it, Enter picks the primary item, Tab cycles its panels and
        // the digits 1–9 pick them; any other key closes it and falls
        // through to the command line.
        if self.quad_open() {
            if let Some(task) = self.intercept_quad_key(msg) {
                return Some(task);
            }
        }
        if let Some(task) = self.rollover_key(msg) {
            return Some(task);
        }
        // After a press in a panel, Tab steps through its fields.
        if let Some(task) = self.panel_tab(msg) {
            return Some(task);
        }
        // An open property list owns Escape, Enter and the arrows: without
        // this they reach the command line or the viewport and dismiss the
        // selection the list was opened for. A list whose panel is hidden or
        // tucked away — collapsed on an auto-hiding edge, behind another
        // group's tab, collapsed while floating — is not on screen, so it
        // must not keep the guard on.
        let panel = &self.tabs[self.active_tab].properties;
        let shown = |quick: bool| {
            if quick {
                self.quick_properties_shown(self.active_tab)
            } else {
                let id = crate::ui::dock::PanelId::Properties;
                self.dock_panel_visible(id) && self.dock_panel_on_screen(id)
            }
        };
        let picker_shown = panel
            .open_block_picker
            .is_some_and(|(_, quick)| shown(quick))
            || panel.open_choice.is_some_and(|(_, quick)| shown(quick));
        if picker_shown || self.block_dialogs.block_picker_dismissed {
            if let Some(task) = self.intercept_property_list_key(msg) {
                return Some(task);
            }
        }
        None
    }
}
