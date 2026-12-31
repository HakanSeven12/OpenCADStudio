//! Command input: the command line, menus, ribbon picks and keys.

use super::*;

impl OpenCADStudio {
    /// A menu-bar entry: its command line, run like a ribbon button's. A
    /// space separates the answers to the command's prompts, as in a menu
    /// macro, and no Enter follows the last one.
    pub(super) fn run_menu_command(&mut self, line: String) -> Task<Message> {
        // A ribbon list on a toolbar or in a menu: what its face runs.
        let line = match self.ribbon.list_command(&line) {
            Some(command) => command.to_string(),
            None => line,
        };
        if crate::ui::cui::mouse::opens_snap_menu(&line) {
            return self.run_action("SNAPMENU");
        }
        // A macro of a customization file types its entries one by
        // one (`^C^C_LINE;\;\;;`); one that types a single
        // command runs as that command line. A `$M=` macro is what
        // its expression works out to now.
        let line = if line.trim_start().starts_with("$M=") {
            self.worked_out_macro(&line)
        } else {
            line
        };
        let line = if crate::ui::cui::xml::is_macro(&line) {
            let Some(run) = crate::ui::cui::xml::macro_rows(&line) else {
                return Task::none();
            };
            // Pauses, Enters and LISP go through the runner, entry
            // by entry; answers alone follow their command on its
            // line.
            let one_line = run
                .rows
                .iter()
                .all(|row| !row.is_empty() && row != "\\" && !row.starts_with('('));
            if !one_line {
                return self.run_macro(&line, run);
            }
            if run.cancel && self.tabs[self.active_tab].active_cmd.is_some() {
                let _ = self.update(Message::CommandLine(
                    crate::ui::command_line::CommandLineMsg::Escape,
                ));
            }
            run.rows.join(" ")
        } else {
            line
        };
        let sweep = self.sync_active_field_if_any();
        self.ribbon.close_dropdown();
        // As a typed command does: the application menu, the
        // drawing's context menu and the Isolate menu close.
        self.ribbon.close_app_menu();
        let i = self.active_tab;
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        self.status_ui.isolate_popup_open = false;
        // A single word dispatches as a ribbon button does; a line
        // with answers runs its command and feeds them to its
        // prompts, leaving the command at its next one.
        let run = if line.split_whitespace().nth(1).is_some() {
            self.run_command_line_streaming(&line, false)
        } else {
            self.dispatch_ribbon_command(&line)
        };
        Task::batch([sweep, run])
    }

    pub(super) fn command_input_changed(&mut self, s: String) -> Task<Message> {
        self.command_line.typed_at = Some(iced::time::Instant::now());
        // Keys typed faster than a redraw (a keyboard macro) reach the
        // field computed on the text it last drew: keep the text the
        // other keys already added and append only the new part.
        let (s, merged) = self.command_line.merge_stale_input(s);
        let cursor_to_end = if merged {
            iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
                crate::ui::command_line::CMD_INPUT_ID,
            ))
        } else {
            Task::none()
        };
        // Space submits (acts like Enter) so a command advances
        // token-by-token, matching CAD convention. A leading `>` switches
        // to literal-space mode so an argument containing spaces (a text
        // string, a path, `UCS Z 90` as one line) can be typed; the `>`
        // is stripped on submit. (Unfocused Space repeats the last
        // command via CommandSpace.)
        // Preserve command-entry input exactly. Active single-token
        // prompt keywords keep their established uppercase behavior;
        // `CommandLine::submit` uppercases only the command verb.
        let text_with_spaces = self.is_free_text_active();
        let starts_with_lisp = s.trim_start().starts_with('(');
        // Pasted rows (a column of points copied from a spreadsheet)
        // are entries one after another, and a tab separates X from
        // Y: the same as spaces and commas typed here. LISP code keeps
        // indentation tabs as spaces instead of commas.
        let s = if text_with_spaces || !s.contains(['\r', '\n', '\t']) {
            s
        } else if starts_with_lisp {
            s.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ")
        } else {
            s.replace("\r\n", " ")
                .replace(['\r', '\n'], " ")
                .replace('\t', ",")
        };
        let active_prompt = self.tabs[self.active_tab].active_cmd.is_some();
        let literal = self.command_line.literal_spaces
            || s.starts_with('>')
            || starts_with_lisp;
        let s = if active_prompt && !text_with_spaces && !literal {
            s.to_uppercase()
        } else {
            s
        };
        // A space submits (acts like Enter). The whole value is handed to
        // the submit path, which tokenises multi-token lines — so a typed
        // token, a pasted `LINE 0,0 10,10`, or API-fed text all run their
        // spaces as step separators. A leading `>` or `(` keeps spaces
        // literal, as does an active free-form text prompt.
        // The "Typed numbers" choice: at a point, distance or angle
        // step a typed space is part of the entry (`2 m`, `9 1/2"`).
        // A paste (more than one character at once) and a space on an
        // empty entry still submit as above.
        let typed_by_key = s.chars().count() <= self.command_line.input.chars().count() + 1;
        let keep_spaces =
            typed_by_key && !s.trim().is_empty() && self.space_types_into_entry();
        if keep_spaces && s.contains(' ') {
            self.command_line.typed_spaces = true;
        }
        let sweep = self.sync_active_field_if_any();
        // With SPACE bound to something other than COMMANDSPACE (e.g.
        // FINALIZE), a typed space also reaches the command line as a
        // SpaceProbe that pops it and runs the binding: submitting here
        // too would run it twice (`L` + space started LINE and then
        // took a second Enter at its first point). (#4762)
        let space_runs_binding = typed_by_key
            && s.ends_with(' ')
            && crate::app::shortcuts::SPACE_REBOUND_OFF_COMMANDSPACE
                .load(std::sync::atomic::Ordering::Relaxed);
        if !text_with_spaces
            && !literal
            && !keep_spaces
            && !space_runs_binding
            && s.contains(' ')
        {
            // A space alone steps a hot grip to its next mode here
            // too, as it does while the field has no focus (#5060).
            if s == " " && self.command_line.input.is_empty() {
                if let Some(task) = self.grip_mode_space() {
                    return Task::batch(vec![sweep, task]);
                }
            }
            self.command_line.input = s;
            return Task::batch(vec![sweep, self.on_command_submit()]);
        }
        let sweep = Task::batch(vec![sweep, cursor_to_end]);
        let live_input = s.clone();
        self.command_line.input = live_input.clone();
        let i = self.active_tab;
        if self.prefs.dyn_input
            && self.tabs[i]
                .active_grip
                .as_ref()
                .is_some_and(|grip| grip.mode.uses_scalar_dynamic_input())
            && !self.tabs[i].dyn_fields.is_empty()
        {
            let a = self.tabs[i]
                .dyn_active
                .min(self.tabs[i].dyn_fields.len() - 1);
            self.tabs[i].dyn_fields[a].buffer =
                (!live_input.is_empty()).then_some(live_input.clone());
        }
        self.command_line.reset_autocomplete();
        self.command_line.cancel_history_navigation();
        // Live incremental search for INSERT/MINSERT: update picker on each keystroke
        // without requiring Enter. Performance-first: uses upper/lower caches
        // and partial sort (O(k)) so per-keystroke is <0.2ms even for 10k blocks.
        // Suggestion count is in direct relation to CLIPROMPTLINES (picker limit).
        {
            let i = self.active_tab;
            // Capture prompt/options while holding cmd borrow, then release before
            // borrowing command_line to satisfy borrow checker.
            let (should_update, opts, prompt, suggestions) =
                if let Some(cmd) = self.tabs[i].active_cmd.as_mut() {
                    let changed = cmd.command_line_assist_mut().is_some_and(|c| c.on_live_input(&live_input));
                    let suggestions = cmd.command_line_assist().map_or(Vec::new(), |c| c.text_suggestions(&live_input));
                    if changed {
                        (true, cmd.options(), cmd.prompt(), suggestions)
                    } else {
                        (false, Vec::new(), String::new(), suggestions)
                    }
                } else {
                    (false, Vec::new(), String::new(), Vec::new())
                };

            self.command_line.set_contextual_suggestions(suggestions);
            self.refresh_content_suggestions();

            if should_update {
                self.command_line.set_step_options(opts);
                // Update pinned prompt text live without pushing new history entry
                // (avoids flooding history with one entry per keystroke).
                if let Some(last) = self.command_line.history.last_mut() {
                    if last.pinned {
                        last.text = prompt;
                    }
                }
            }
        }
        Task::batch(vec![sweep, Task::none()])
    }

    /// An unconsumed arrow key; the active editor gets first choice, otherwise
    /// the configurable shortcut table handles it.
    pub(super) fn arrow_key_pressed(
        &mut self,
        direction: ArrowKey,
        shortcut: String,
        extend_selection: bool,
    ) -> Task<Message> {
        // ↑/↓ step through the command search's results.
        if self.ribbon.search_results_open()
            && matches!(direction, ArrowKey::Up | ArrowKey::Down)
        {
            let down = matches!(direction, ArrowKey::Down);
            let step = crate::ui::ribbon::SearchMsg::Move(down);
            return self.update(Message::RibbonSearch(step));
        }
        let in_table_cell = self.table_edit_ui.table_cell_editor.is_some() && !extend_selection;
        if let Some(ed) = self.mtext_editor.as_ref().filter(|_| in_table_cell) {
            match direction {
                ArrowKey::Up => return self.table_editor_step(-1, 0, false),
                ArrowKey::Down => return self.table_editor_step(1, 0, false),
                ArrowKey::Left if ed.caret == 0 => {
                    return self.table_editor_step(0, -1, false)
                }
                ArrowKey::Right if ed.caret == self.mtext_vis_count() => {
                    return self.table_editor_step(0, 1, false)
                }
                _ => {}
            }
        }
        if self.mtext_editor.is_some() {
            match direction {
                ArrowKey::Left => self.mtext_caret_move(-1, extend_selection),
                ArrowKey::Right => self.mtext_caret_move(1, extend_selection),
                ArrowKey::Up => self.mtext_caret_move_vertical(1, extend_selection),
                ArrowKey::Down => self.mtext_caret_move_vertical(-1, extend_selection),
            }
            Task::none()
        } else {
            match direction {
                ArrowKey::Up => self.update(Message::CommandHistory(CommandHistoryMsg::Prev)),
                ArrowKey::Down => self.update(Message::CommandHistory(CommandHistoryMsg::Next)),
                ArrowKey::Left | ArrowKey::Right => self.run_shortcut(&shortcut),
            }
        }
    }

    pub(super) fn run_picked_command(&mut self, cmd: String) -> Task<Message> {
        // A command picked from the application menu closes it.
        self.ribbon.close_app_menu();
        // Close viewport context menu if open.
        let i = self.active_tab;
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        // Any command also dismisses the Isolate action menu.
        self.status_ui.isolate_popup_open = false;
        // "Pick window" (PLOTWINDOW) from Page Setup needs the backdrop
        // gone so the viewport pick lands; every other command leaves an
        // open modal (and its staged edits) untouched.
        if cmd.trim().eq_ignore_ascii_case("PLOTWINDOW")
            || cmd.trim().eq_ignore_ascii_case("PW")
        {
            self.close_active_modal();
        }
        self.dispatch_command(&cmd)
    }

    /// User selected a specific item from a ribbon dropdown.
    pub(super) fn pick_dropdown_item(
        &mut self,
        dropdown_id: &'static str,
        cmd: &'static str,
    ) -> Task<Message> {
        // A tool picked from a minimized ribbon's popup closes it.
        self.ribbon.close_popup();
        if self.tabs[self.active_tab].is_start {
            self.ribbon.close_dropdown();
            return Task::none();
        }
        // Save As is a secondary operation; the save face keeps BSAVE.
        let face = if dropdown_id == "BLOCK_SAVE" {
            "BSAVE"
        } else {
            cmd
        };
        self.ribbon.select_dropdown_item(dropdown_id, face);
        // These show the settings of the hatch or the text instead.
        if !crate::app::commands::is_context_tool(cmd) {
            self.ribbon.activate_tool(cmd);
        }
        if crate::ui::cui::xml::runs_as_macro(cmd) {
            return self.update(Message::MenuCommand(cmd.to_string()));
        }
        self.dispatch_ribbon_command(cmd)
    }

    /// Keyboard modifier state changed — tracks whether Shift is held so the
    /// pick path can do subtractive (Shift+click) selection.
    pub(super) fn set_modifier_keys(
        &mut self,
        shift: bool,
        ctrl: bool,
        alt: bool,
    ) -> Task<Message> {
        self.keys.alt_down = alt;
        let ctrl_changed = self.keys.ctrl_down != ctrl;
        self.keys.shift_down = shift;
        self.keys.ctrl_down = ctrl;
        // Releasing Shift drops the hard axis lock immediately (#312)
        // — without this a lock could linger until the next move.
        if !shift {
            self.keys.axis_lock_dir = None;
            self.release_held_override();
        }
        // A live command may key its preview off Ctrl (arc-direction
        // flip). Rebuild it at the current cursor so the flip shows
        // without waiting for the next mouse move.
        let i = self.active_tab;
        if ctrl_changed
            && ctrl
            && self.tabs[i].active_cmd.is_none()
            && self.tabs[i].active_grip.is_some()
        {
            return self.cycle_grip_ctrl_mode();
        }
        if ctrl_changed && self.tabs[i].active_cmd.is_some() {
            if ctrl
                && self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .is_some_and(|command| command.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()))
            {
                if let Some(command) = self.tabs[i].active_cmd.as_ref() {
                    self.command_line.push_info(&command.prompt());
                }
                self.refresh_active_cmd_preview(i);
            }
            let p = self.tabs[i].last_cursor_screen;
            return Task::done(Message::Viewport(ViewportMsg::Move(p)));
        }
        Task::none()
    }
}
