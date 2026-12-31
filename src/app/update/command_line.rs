//! How the application handles `CommandLineMsg`, the messages of `crate::ui::command_line`.

use super::*;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::command_line::CommandHistoryMsg;

impl OpenCADStudio {
    pub(super) fn update_command_line(&mut self, msg: CommandLineMsg) -> Task<Message> {
        match msg {
            CommandLineMsg::SpaceProbe => Self::on_command_line_space_probe(),
            CommandLineMsg::SpaceResolved => {
                if self.command_line.input.ends_with(' ') {
                    self.command_line.input.pop();
                }
                self.update(Message::Shortcut(ShortcutMsg::Pressed("SPACE".to_string())))
            }
            CommandLineMsg::ChordProbe(chord) => Self::on_command_line_chord_probe(chord),
            CommandLineMsg::ChordResolved(chord) => self.on_command_line_chord_resolved(chord),
            CommandLineMsg::ArrowProbe {
                direction,
                extend_selection,
            } => Self::on_command_line_arrow_probe(direction, extend_selection),
            CommandLineMsg::ArrowResolved {
                direction,
                focused,
                extend_selection,
            } => self.on_command_line_arrow_resolved(direction, focused, extend_selection),
            CommandLineMsg::MoveGrab => {
                self.command_line_ui.command_line_moving = true;
                self.command_line_ui.command_history_drag_last = None;
                Task::none()
            }
            CommandLineMsg::MoveMove(point) => self.on_command_line_move_move(point),
            CommandLineMsg::MoveRelease => {
                self.command_line_ui.command_line_moving = false;
                self.command_line_ui.command_history_drag_last = None;
                Task::none()
            }
            CommandLineMsg::WidthGrab => {
                self.command_line_ui.command_line_width_resizing = true;
                self.command_line_ui.command_history_drag_last = None;
                Task::none()
            }
            CommandLineMsg::WidthMove(point) => self.on_command_line_width_move(point),
            CommandLineMsg::WidthRelease => self.on_command_line_width_release(),
            CommandLineMsg::WidthReset => {
                self.command_line.width = crate::ui::command_line::WIDTH_DEFAULT;
                self.save_config();
                Task::none()
            }
            CommandLineMsg::Dock => {
                self.command_line_ui.command_line_moving = false;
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
            CommandLineMsg::FadeChanged(ms) => self.on_command_line_fade_changed(ms),
            CommandLineMsg::AppendChar(s) => self.on_command_append_char(s),
            CommandLineMsg::HeldOverrideRelease => {
                self.release_held_override();
                Task::none()
            }
            CommandLineMsg::Backspace => self.on_command_backspace(),
            CommandLineMsg::DynTabNext if self.grip_edit.grip_popup.is_some() => {
                if let Some(popup) = self.grip_edit.grip_popup.as_mut() {
                    if !popup.items.is_empty() {
                        popup.selected = (popup.selected + 1) % popup.items.len();
                    }
                }
                Task::none()
            }
            CommandLineMsg::DynTabNext => self.on_command_line_dyn_tab_next(),
            CommandLineMsg::DynTabPrev => self.on_command_line_dyn_tab_prev(),
            CommandLineMsg::Claim => self.on_command_line_claim(),
            CommandLineMsg::ToolsToggle => {
                self.command_line.tools_hidden = !self.command_line.tools_hidden;
                self.save_config();
                self.focus_cmd_input()
            }
            CommandLineMsg::LiteralToggle => {
                self.command_line.literal_spaces = !self.command_line.literal_spaces;
                self.save_config();
                self.focus_cmd_input()
            }
            CommandLineMsg::SuggestionPick(value) => self.on_command_line_suggestion_pick(value),
            CommandLineMsg::ContentSuggestionPick(item) => {
                self.command_line.close_history();
                self.run_content_suggestion(item)
            }
            CommandLineMsg::ToggleSuggestionGroup(group) => {
                self.command_line.toggle_suggestion_group(group, false);
                self.focus_cmd_input()
            }
            CommandLineMsg::OptionPick(kw) => self.on_command_line_option_pick(kw),
            CommandLineMsg::Submit => self.on_command_submit(),
            CommandLineMsg::Space => self.on_command_line_space(),
            CommandLineMsg::Finalize => self.on_command_finalize(),
            CommandLineMsg::Escape => self.on_command_line_escape(),
            CommandLineMsg::PasteMarkup => self.on_command_line_paste_markup(),
        }
    }

    /// A text field captured SPACE while it is rebound away from
    /// COMMANDSPACE; run the binding only if the command input has focus.
    fn on_command_line_space_probe() -> Task<Message> {
        iced::widget::operation::is_focused(
            iced::widget::Id::new(crate::ui::command_line::CMD_INPUT_ID),
        )
        .map(|focused| {
            if focused {
                Message::CommandLine(CommandLineMsg::SpaceResolved)
            } else {
                Message::Noop
            }
        })
    }

    /// A text field took this chord (Ctrl+A, Ctrl+C, Ctrl+X) for its text:
    /// ask whether it was the command line.
    fn on_command_line_chord_probe(chord: String) -> Task<Message> {
        iced::widget::operation::is_focused(
            iced::widget::Id::new(crate::ui::command_line::CMD_INPUT_ID),
        )
        .map(move |focused| {
            if focused {
                Message::CommandLine(CommandLineMsg::ChordResolved(chord.clone()))
            } else {
                Message::Noop
            }
        })
    }

    /// It was the command line: with nothing typed there, the chord is the
    /// drawing's.
    fn on_command_line_chord_resolved(&mut self, chord: String) -> Task<Message> {
        if self.command_line.input.is_empty() {
            self.update(Message::Shortcut(ShortcutMsg::Pressed(chord)))
        } else {
            Task::none()
        }
    }

    /// A widget captured Up/Down; resolve it only if the command input owns
    /// keyboard focus.
    fn on_command_line_arrow_probe(direction: ArrowKey, extend_selection: bool) -> Task<Message> {
        iced::widget::operation::is_focused(iced::widget::Id::new(
            crate::ui::command_line::CMD_INPUT_ID,
        ))
        .map(move |focused| Message::CommandLine(CommandLineMsg::ArrowResolved {
            direction,
            focused,
            extend_selection,
        }))
    }

    fn on_command_line_move_move(&mut self, point: iced::Point) -> Task<Message> {
        if self.command_line_ui.command_line_moving {
            if let Some(last) = self.command_line_ui.command_history_drag_last {
                self.command_line.float_offset += point - last;
            }
            self.command_line_ui.command_history_drag_last = Some(point);
        }
        Task::none()
    }

    fn on_command_line_width_move(&mut self, point: iced::Point) -> Task<Message> {
        if self.command_line_ui.command_line_width_resizing {
            if let Some(last) = self.command_line_ui.command_history_drag_last {
                // The box is centred on its spot, so each edge moves
                // half the width change: twice the drag keeps the
                // right edge under the pointer.
                self.command_line.width = (self.command_line.width + 2.0 * (point.x - last.x))
                    .clamp(crate::ui::command_line::WIDTH_MIN, crate::ui::command_line::WIDTH_MAX);
            }
            self.command_line_ui.command_history_drag_last = Some(point);
        }
        Task::none()
    }

    fn on_command_line_width_release(&mut self) -> Task<Message> {
        let changed = self.command_line_ui.command_line_width_resizing;
        self.command_line_ui.command_line_width_resizing = false;
        self.command_line_ui.command_history_drag_last = None;
        if changed {
            self.save_config();
        }
        Task::none()
    }

    /// Change how long command-line history lines stay visible (COMMANDLINEFADETIME).
    fn on_command_line_fade_changed(&mut self, ms: i32) -> Task<Message> {
        let ms = crate::app::settings::clamp_commandline_fade_ms(ms);
        self.prefs.commandline_fade_ms = ms;
        self.command_line.set_commandline_fade_ms(ms.max(0) as u32);
        self.persist_settings_if_changed();
        Task::none()
    }

    /// The read-only field was clicked while dynamic input held the
    /// keystrokes: the command line takes them until the command ends.
    fn on_command_line_claim(&mut self) -> Task<Message> {
        self.command_line.claimed = true;
        self.command_line.claim_used = false;
        // Between commands the field takes the click itself, and the
        // caret goes where it was clicked.
        if self.tabs[self.active_tab].active_cmd.is_none() {
            return Task::none();
        }
        self.focus_cmd_input()
    }

    /// Escape pressed globally — cancels the active command.
    fn on_command_line_escape(&mut self) -> Task<Message> {
        let panel = &mut self.tabs[self.active_tab].properties;
        if panel.hatch_pattern_picker_open {
            panel.hatch_pattern_picker_open = false;
            panel.hatch_pattern_search.clear();
            panel.hatch_pattern_focus = 0;
            Task::none()
        } else {
            self.on_command_escape()
        }
    }

    /// SVG markup pasted into the command line: the drawing's own copy or a
    /// picture, never typed text (#2623).
    fn on_command_line_paste_markup(&mut self) -> Task<Message> {
        if self.copied.clipboard.is_empty() {
            self.read_system_clipboard_for_paste()
        } else {
            Task::none()
        }
    }

    /// Result of the command-input focus query for a captured Up/Down key.
    fn on_command_line_arrow_resolved(
        &mut self,
        direction: ArrowKey,
        focused: bool,
        extend_selection: bool,
    ) -> Task<Message> {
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
            if !self.palettes.quick_calc.show || !matches!(direction, ArrowKey::Up | ArrowKey::Down)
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

    /// TAB pressed: move focus to the next dynamic-input field or
    /// autocomplete suggestion.
    fn on_command_line_dyn_tab_next(&mut self) -> Task<Message> {
        if self.table_edit_ui.table_cell_editor.is_some() {
            return self.table_editor_step(0, 1, true);
        }
        if let Some(task) = self.table_cell_tab(true) {
            return task;
        }
        if self.command_line.has_contextual_suggestions()
            && self.command_line.autocomplete_next()
        {
            return Task::none();
        }
        if self.tab_cycles_selection() {
            self.cycle_selection_highlight(true);
            return self.focus_cmd_input();
        }
        let (cycled, moved) = self.cycle_object_snap();
        if cycled {
            return Task::batch([moved, self.focus_cmd_input()]);
        }

        let i = self.active_tab;
        let n = self.tabs[i].dyn_fields.len();
        if n > 0 {
            self.tabs[i].dyn_active = (self.tabs[i].dyn_active + 1) % n;
            self.follow_grip_dimension_focus(i);
            // TAB locks the value just typed — reshape the rubber-band
            // to the constrained point now (#356).
            self.refresh_active_cmd_preview(i);
        }
        Task::batch([moved, self.focus_cmd_input()])
    }

    /// Shift+TAB: move to the previous contextual autocomplete suggestion.
    fn on_command_line_dyn_tab_prev(&mut self) -> Task<Message> {
        if self.table_edit_ui.table_cell_editor.is_some() {
            return self.table_editor_step(0, -1, true);
        }
        if let Some(task) = self.table_cell_tab(false) {
            return task;
        }
        if self.command_line.has_contextual_suggestions() {
            self.command_line.autocomplete_prev();
            return self.focus_cmd_input();
        }
        if self.tab_cycles_selection() {
            self.cycle_selection_highlight(false);
            return self.focus_cmd_input();
        }
        let moved = self.cycle_object_snap_back();
        Task::batch([moved, self.focus_cmd_input()])
    }

    /// User clicked an autocomplete suggestion — fill the input with
    /// the chosen command name and dispatch it.
    fn on_command_line_suggestion_pick(&mut self, value: String) -> Task<Message> {
        self.command_line.close_history();

        if self.tabs[self.active_tab].active_cmd.is_some()
            && self.command_line.has_contextual_suggestions()
        {
            self.command_line.input = value;
            self.command_line.reset_autocomplete();
            return self.on_command_submit();
        }

        self.command_line.input.clear();
        self.command_line.reset_autocomplete();
        self.dispatch_user_command(&value)
    }

    /// User clicked a command-line option button — feed its keyword to the
    /// active command as if typed (empty keyword = Enter). (#304)
    fn on_command_line_option_pick(&mut self, kw: String) -> Task<Message> {
        // Clicking an option button feeds its keyword to the active
        // command through the same path as typed text; an empty keyword
        // finishes the step like Enter. (#304)
        self.command_line.input.clear();
        self.command_line.close_history();
        if self.awaiting_fill_close_answer() {
            return self.on_graphic_fill_close_input(&kw);
        }
        if kw.is_empty() {
            return self.feed_command(crate::command::StepInput::Enter);
        }
        // A path picked at a clicked box starts from the clicked
        // point, as the typed word does.
        if self.box_corner_prompt_pending() {
            self.command_line.input = kw.clone();
            if let Some(task) = self.try_box_path_keyword() {
                return task;
            }
            self.command_line.input.clear();
        }
        self.feed_active_cmd(&kw)
    }

    /// Space pressed globally — a literal space in the MText preview, otherwise
    /// finalises like Enter.
    fn on_command_line_space(&mut self) -> Task<Message> {
        // What Space means is decided in one place: the MText preview
        // and free-form text prompts take it as a literal character,
        // everything else finalises the active command like Enter.
        match self.text_entry_mode() {
            TextEntryMode::MTextPreview => {
                self.mtext_type(" ");
                Task::none()
            }
            // A free-form text prompt (table cell content, TEXT /
            // MTEXT bodies) keeps Space in the buffer as a literal
            // character.
            TextEntryMode::FreeText => {
                self.command_line.input.push(' ');
                Task::none()
            }
            TextEntryMode::Command => {
                if self.type_space_into_entry() {
                    return Task::none();
                }
                // A leading `>` (or the persistent `>` toggle), or a
                // leading `(` for a LISP expression, puts the command
                // line in "literal space" mode so the user can type
                // arguments/forms containing spaces. Only `>` is
                // stripped on submit; `(` stays part of the form.
                if self.command_line.allows_literal_spaces() {
                    self.command_line.input.push(' ');
                    let i = self.active_tab;
                    if self.prefs.dyn_input
                        && !self.tabs[i].dyn_fields.is_empty()
                        && self.tabs[i]
                            .active_grip
                            .as_ref()
                            .is_some_and(|grip| grip.mode.uses_scalar_dynamic_input())
                    {
                        let a = self.tabs[i]
                            .dyn_active
                            .min(self.tabs[i].dyn_fields.len() - 1);
                        if let Some(buf) = self.tabs[i].dyn_fields[a].buffer.as_mut() {
                            buf.push(' ');
                        }
                    }
                    return Task::none();
                }
                // While dynamic input is active, numeric/math/LISP
                // glyphs starting with `(` accumulate in the focused
                // dyn field until a letter promotes them to the command
                // line or closing `)` finishes them. Keep Space literal
                // while parens remain open instead of prematurely
                // submitting an incomplete form like `(+` or `(10`.
                let i = self.active_tab;
                if self.command_line.input.is_empty()
                    && self.prefs.dyn_input
                    && !self.tabs[i].dyn_fields.is_empty()
                {
                    let a = self.tabs[i]
                        .dyn_active
                        .min(self.tabs[i].dyn_fields.len() - 1);
                    if let Some(buf) = self.tabs[i].dyn_fields[a].buffer.as_mut() {
                        if buf.trim_start().starts_with('(') && has_unclosed_paren(buf) {
                            buf.push(' ');
                            return Task::none();
                        }
                    }
                }
                // Space at a hot grip steps to its next mode.
                if let Some(task) = self.grip_mode_space() {
                    return task;
                }
                self.update(Message::CommandLine(CommandLineMsg::Finalize))
            }
        }
    }
}

/// Whether `s` has more opening `(` than closing `)` outside string literals.
fn has_unclosed_paren(s: &str) -> bool {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for ch in s.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_string {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth > 0
}
