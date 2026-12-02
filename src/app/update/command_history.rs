//! How the application handles `CommandHistoryMsg`, the messages of `crate::ui::command_line`.

use super::*;
use crate::ui::properties::PropMsg;
use crate::ui::command_line::CommandHistoryMsg;

impl OpenCADStudio {
    pub(super) fn update_command_history(&mut self, msg: CommandHistoryMsg) -> Task<Message> {
        match msg {
            CommandHistoryMsg::Prev => {
                if self.tabs[self.active_tab]
                    .properties
                    .hatch_pattern_picker_open
                    || self.palettes.graphic_attributes.hatch_editor.is_some()
                {
                    return self.update(Message::Prop(PropMsg::HatchPatternNavigate(-2)));
                }
                // Grip popup wins first — arrow keys walk its items.
                if let Some(popup) = self.grip_edit.grip_popup.as_mut() {
                    if !popup.items.is_empty() {
                        popup.selected = if popup.selected == 0 {
                            popup.items.len() - 1
                        } else {
                            popup.selected - 1
                        };
                    }
                    return Task::none();
                }
                let i = self.active_tab;
                if !self.command_line.history_navigation_active()
                    && !self.box_corner_prompt_pending()
                    && (self.tabs[i].active_cmd.is_none()
                        || self.command_line.has_contextual_suggestions())
                    && self.command_line.autocomplete_prev()
                {
                    return Task::none();
                }
                self.command_line.history_prev();
                iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
                    crate::ui::command_line::CMD_INPUT_ID,
                ))
            }
            CommandHistoryMsg::Next => {
                if self.tabs[self.active_tab]
                    .properties
                    .hatch_pattern_picker_open
                    || self.palettes.graphic_attributes.hatch_editor.is_some()
                {
                    return self.update(Message::Prop(PropMsg::HatchPatternNavigate(2)));
                }
                if let Some(popup) = self.grip_edit.grip_popup.as_mut() {
                    if !popup.items.is_empty() {
                        popup.selected = (popup.selected + 1) % popup.items.len();
                    }
                    return Task::none();
                }
                let i = self.active_tab;
                if !self.command_line.history_navigation_active()
                    && !self.box_corner_prompt_pending()
                    && (self.tabs[i].active_cmd.is_none()
                        || self.command_line.has_contextual_suggestions())
                    && self.command_line.autocomplete_next()
                {
                    return Task::none();
                }
                self.command_line.history_next();
                iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
                    crate::ui::command_line::CMD_INPUT_ID,
                ))
            }
            CommandHistoryMsg::Hover(hovered) => {
                self.command_line.set_history_hover(hovered);
                Task::none()
            }
            CommandHistoryMsg::Toggle => {
                self.command_line.toggle_history();
                if !self.command_line.history_open {
                    self.command_line_ui.command_history_resizing = false;
                    self.command_line_ui.command_history_drag_last = None;
                }
                self.sync_open_command_history();
                Task::none()
            }
            CommandHistoryMsg::ResizeGrab => {
                if self.command_line.history_open {
                    self.command_line_ui.command_history_resizing = true;
                    self.command_line_ui.command_history_drag_last = None;
                }
                Task::none()
            }
            CommandHistoryMsg::ResizeMove(point) => {
                if self.command_line_ui.command_history_resizing {
                    if let Some(last) = self.command_line_ui.command_history_drag_last {
                        let dy = point.y - last.y;
                        let max_height =
                            crate::ui::command_line::history_max_height(self.win_size.1);
                        self.command_line.history_height = (self.command_line.history_height - dy)
                            .clamp(crate::ui::command_line::HISTORY_HEIGHT_MIN, max_height);
                    }
                    self.command_line_ui.command_history_drag_last = Some(point);
                }
                Task::none()
            }
            CommandHistoryMsg::ResizeRelease => {
                let changed = self.command_line_ui.command_history_resizing;
                self.command_line_ui.command_history_resizing = false;
                self.command_line_ui.command_history_drag_last = None;
                if changed {
                    self.save_config();
                }
                Task::none()
            }
            CommandHistoryMsg::HeightReset => {
                self.command_line.history_height = crate::ui::command_line::HISTORY_HEIGHT_DEFAULT;
                self.save_config();
                Task::none()
            }
            CommandHistoryMsg::Copy => {
                let text = self.command_line.history_plain_text();
                if text.is_empty() {
                    return Task::none();
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let promise = crate::sys::copy_history_text(
                        &text,
                        crate::t!("Clipboard access is unavailable. Press Ctrl+C or Command+C to copy the selected history.").as_ref(),
                        crate::t!("Close").as_ref(),
                    );
                    Task::perform(
                        async move {
                            wasm_bindgen_futures::JsFuture::from(promise)
                                .await
                                .ok()
                                .and_then(|value| value.as_bool())
                                .unwrap_or(false)
                        },
                        |v0| Message::CommandHistory(CommandHistoryMsg::Copied(v0)),
                    )
                }
                #[cfg(not(target_arch = "wasm32"))]
                iced::clipboard::write(text).discard()
            }
            #[cfg(target_arch = "wasm32")]
            CommandHistoryMsg::Copied(copied) => {
                if copied {
                    self.command_line.push_info(crate::t!("Copied").as_ref());
                } else {
                    self.command_line.push_error(crate::t!("Clipboard access is unavailable. Press Ctrl+C or Command+C to copy the selected history.").as_ref());
                }
                Task::none()
            }
            CommandHistoryMsg::Clear => {
                self.command_line.clear_history();
                self.command_line_ui.history_content = iced::widget::text_editor::Content::new();
                Task::none()
            }
            CommandHistoryMsg::Edit(action) => {
                // Read-only: drop edits, keep selection/cursor actions, and
                // route wheel input to the outer scrollbar. The text editor
                // remains one selectable buffer while the scrollbar stays
                // visible and draggable.
                if let iced::widget::text_editor::Action::Scroll { lines } = action {
                    iced::widget::operation::scroll_by(
                        iced::widget::Id::new(crate::ui::command_line::HISTORY_SCROLL_ID),
                        iced::widget::scrollable::AbsoluteOffset {
                            x: 0.0,
                            y: lines as f32 * 14.0,
                        },
                    )
                } else {
                    if !action.is_edit() {
                        self.command_line_ui.history_content.perform(action);
                    }
                    Task::none()
                }
            }
        }
    }
}
