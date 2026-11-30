//! How the application handles `CommandLineMsg`, the messages of `crate::ui::command_line`.

use super::*;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::command_line::CommandHistoryMsg;

impl OpenCADStudio {
    pub(super) fn update_command_line(&mut self, msg: CommandLineMsg) -> Task<Message> {
        match msg {
            CommandLineMsg::SpaceProbe => iced::widget::operation::is_focused(
                iced::widget::Id::new(crate::ui::command_line::CMD_INPUT_ID),
            )
            .map(|focused| {
                if focused {
                    Message::CommandLine(CommandLineMsg::SpaceResolved)
                } else {
                    Message::Noop
                }
            }),
            CommandLineMsg::SpaceResolved => {
                if self.command_line.input.ends_with(' ') {
                    self.command_line.input.pop();
                }
                self.update(Message::Shortcut(ShortcutMsg::Pressed("SPACE".to_string())))
            }
            CommandLineMsg::ArrowProbe {
                direction,
                extend_selection,
            } => iced::widget::operation::is_focused(iced::widget::Id::new(
                crate::ui::command_line::CMD_INPUT_ID,
            ))
            .map(move |focused| Message::CommandLine(CommandLineMsg::ArrowResolved {
                direction,
                focused,
                extend_selection,
            })),
            CommandLineMsg::ArrowResolved {
                direction,
                focused,
                extend_selection,
            } => {
                if !focused {
                    // Not the command line: the walk list keeps the arrows while
                    // a row has the selection, so ↑/↓ step through layers.
                    if self.layer_walk_owns_arrows() {
                        match direction {
                            ArrowKey::Up => {
                                return self.on_layer_walk(
                                    crate::ui::window::layer_walk::LayerWalkMsg::KeyNav {
                                        up: true,
                                    },
                                )
                            }
                            ArrowKey::Down => {
                                return self.on_layer_walk(
                                    crate::ui::window::layer_walk::LayerWalkMsg::KeyNav {
                                        up: false,
                                    },
                                )
                            }
                            ArrowKey::Left | ArrowKey::Right => {}
                        }
                    }
                    // …or maybe the QuickCalc input, whose ↑/↓ step through
                    // its history.
                    let up = matches!(direction, ArrowKey::Up);
                    if !self.quick_calc.show || !matches!(direction, ArrowKey::Up | ArrowKey::Down)
                    {
                        return Task::none();
                    }
                    return iced::widget::operation::is_focused(iced::widget::Id::new(
                        crate::ui::window::quick_calc::INPUT_ID,
                    ))
                    .then(move |focused| {
                        if focused {
                            Task::done(Message::QuickCalc(
                                crate::ui::window::quick_calc::QuickCalcMsg::HistoryStep(up),
                            ))
                        } else {
                            Task::none()
                        }
                    });
                }
                // The editor inherits arrows captured by the focused command line.
                if self.mtext_editor.is_some() {
                    match direction {
                        ArrowKey::Up => self.mtext_caret_move_vertical(1, extend_selection),
                        ArrowKey::Down => self.mtext_caret_move_vertical(-1, extend_selection),
                        ArrowKey::Left | ArrowKey::Right => {}
                    }
                    return Task::none();
                }
                match direction {
                    ArrowKey::Up => self.update(Message::CommandHistory(CommandHistoryMsg::Prev)),
                    ArrowKey::Down => self.update(Message::CommandHistory(CommandHistoryMsg::Next)),
                    ArrowKey::Left | ArrowKey::Right => Task::none(),
                }
            }
            CommandLineMsg::MoveGrab => {
                self.command_line_moving = true;
                self.command_history_drag_last = None;
                Task::none()
            }
            CommandLineMsg::MoveMove(point) => {
                if self.command_line_moving {
                    if let Some(last) = self.command_history_drag_last {
                        self.command_line.float_offset =
                            self.command_line.float_offset + (point - last);
                    }
                    self.command_history_drag_last = Some(point);
                }
                Task::none()
            }
            CommandLineMsg::MoveRelease => {
                self.command_line_moving = false;
                self.command_history_drag_last = None;
                Task::none()
            }
            CommandLineMsg::Dock => {
                self.command_line_moving = false;
                self.command_line.float_offset = iced::Vector::ZERO;
                Task::none()
            }
            CommandLineMsg::OpacityChanged(percent) => {
                self.command_line.set_opacity_percent(percent);
                self.persist_settings_if_changed();
                Task::none()
            }
            CommandLineMsg::FontChanged(family) => {
                let size = self.command_line.font_size();
                self.command_line.set_font(&family, size);
                self.persist_settings_if_changed();
                Task::none()
            }
            CommandLineMsg::FontSizeChanged(size) => {
                let family = self.command_line.font_family().to_owned();
                self.command_line.set_font(&family, size);
                self.persist_settings_if_changed();
                Task::none()
            }
            CommandLineMsg::FadeChanged(ms) => {
                let ms = crate::app::settings::clamp_commandline_fade_ms(ms);
                self.commandline_fade_ms = ms;
                self.command_line.set_commandline_fade_ms(ms.max(0) as u32);
                self.persist_settings_if_changed();
                Task::none()
            }
        }
    }
}
