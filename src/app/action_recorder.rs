//! `ACTRECORD` / `ACTSTOP`: what the user does is written down as the rows of
//! a script, which `SCRIPT` runs again (#6451). `ACTUSERINPUT` makes the next
//! answer a question to whoever runs it.
//!
//! Every way into a command goes through [`OpenCADStudio::recorded`]: only the
//! outermost one writes its row, so a line that starts a command, feeds it and
//! ends it stays the one row it was typed as.

use super::*;
use crate::command::StepInput;
use document::Handle;

#[derive(Default)]
pub(in crate::app) struct ActionRecording {
    pub(in crate::app) rows: Vec<String>,
    /// Entries into the commands that have not returned yet.
    depth: usize,
    /// The point a step inside the running entry was given: what a bare
    /// distance or a dynamic input value came out as.
    point: Option<String>,
    /// The objects picked while no command was running.
    picks: Vec<String>,
    /// The selection as the last click left it. Changed since then in another
    /// way (Ctrl+A, a palette), it is no longer what `picks` says.
    picked: u64,
    /// The row of the running command, and the undo steps there were then.
    started: Option<(usize, usize)>,
    /// The next answer is asked of whoever runs the script.
    ask: bool,
    /// A row of text has ended the command, as it does when the script runs.
    text_ended: bool,
    /// Started by a script, whose own rows are then the actions.
    in_script: bool,
}

/// A coordinate as it is typed.
fn coordinate(point: glam::DVec3) -> String {
    // The noise of a cursor in the plane is no height.
    if point.z.abs() < 1.0e-9 {
        format!("{},{}", point.x, point.y)
    } else {
        format!("{},{},{}", point.x, point.y, point.z)
    }
}

fn verb(row: &str) -> String {
    let first = row.split_whitespace().next().unwrap_or("");
    first.trim_start_matches(['\'', '_', '.']).to_ascii_uppercase()
}

/// The place on the object nearest to a pick beside it: a script picks with a
/// smaller aperture than the cursor when it runs in another view.
fn on_object(entity: &document::EntityType, point: glam::DVec3) -> Option<glam::DVec3> {
    let points = crate::entities::curve::entity_curve(entity)?.tessellate(64.0);
    let points: Vec<glam::DVec3> = points.iter().map(|p| glam::DVec3::new(p[0], p[1], p[2])).collect();
    points
        .windows(2)
        .map(|pair| {
            let along = pair[1] - pair[0];
            let t = if along.length_squared() > 0.0 {
                ((point - pair[0]).dot(along) / along.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            pair[0] + along * t
        })
        .min_by(|a, b| a.distance_squared(point).total_cmp(&b.distance_squared(point)))
}

impl OpenCADStudio {
    fn recording(&mut self) -> Option<&mut ActionRecording> {
        let running = self.scripts.script_running;
        self.scripts.recording.as_deref_mut().filter(|recording| recording.in_script || !running)
    }

    /// Run `run`, one entry into the commands, and write `row` for it unless
    /// it is part of another entry.
    pub(in crate::app) fn recorded<R>(
        &mut self,
        row: impl FnOnce(&Self) -> Option<String>,
        run: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let Some(outer) = self.recording().map(|recording| recording.depth == 0) else {
            return run(self);
        };
        let row = if outer { row(self) } else { None };
        let i = self.active_tab;
        let answers = self.tabs[i].active_cmd.is_some() || self.text_inline.is_some();
        if let Some(row) = row.as_ref().filter(|_| outer && !answers) {
            self.record_start(row.clone());
        }
        if let Some(recording) = self.recording() {
            recording.depth += 1;
            if outer {
                recording.point = None;
            }
        }
        let out = run(self);
        if let Some(recording) = self.scripts.recording.as_deref_mut() {
            recording.depth = recording.depth.saturating_sub(1);
        }
        if let Some(row) = row.filter(|_| outer && answers) {
            let point = self.recording().and_then(|recording| recording.point.take());
            let typed_point = crate::app::helpers::parse_coord(&row).is_some();
            self.record_answer(match point {
                Some(point) if !typed_point && !row.contains(' ') => point,
                _ => row,
            });
        }
        out
    }

    /// The row that starts a command, after a `SELECT` of what was picked
    /// before it.
    fn record_start(&mut self, row: String) {
        let name = verb(&row);
        if name.is_empty()
            || matches!(name.as_str(), "ACTRECORD" | "ACTSTOP" | "ACTUSERINPUT")
            || self.typed_internal_step(&row).is_some()
        {
            return;
        }
        let i = self.active_tab;
        let undo = self.tabs[i].history.undo_stack.len();
        let selected = self.tabs[i].scene.selected_handles_in_order();
        let generation = self.tabs[i].scene.session.selection_set.membership_generation;
        let Some(recording) = self.recording() else { return };
        if recording.picked != generation {
            recording.picks.clear();
        }
        // A window or a file dialog comes back with the whole line.
        if recording.rows.last().is_some_and(|last| *last == name && row.contains(' ')) {
            recording.rows.pop();
        } else if !selected.is_empty() {
            let mut picks = std::mem::take(&mut recording.picks);
            if picks.is_empty() {
                picks = selected.iter().map(|handle| format!("0x{:X}", handle.value())).collect();
            }
            recording.rows.push("SELECT".into());
            recording.rows.append(&mut picks);
            recording.rows.push(String::new());
        }
        recording.picks.clear();
        recording.ask = false;
        recording.text_ended = false;
        recording.started = Some((recording.rows.len(), undo));
        recording.rows.push(row);
    }

    fn record_answer(&mut self, row: String) {
        if matches!(verb(&row).as_str(), "ACTSTOP" | "ACTUSERINPUT") {
            return;
        }
        if let Some(recording) = self.recording().filter(|recording| !recording.text_ended) {
            let row = if std::mem::take(&mut recording.ask) { "\\".to_string() } else { row };
            recording.rows.push(row);
        }
    }

    /// The point in the current UCS, as a script types it.
    fn recorded_point(&self, point: glam::DVec3) -> String {
        let tab = &self.tabs[self.active_tab];
        let plane = tab.active_ucs.is_some().then(|| tab.ucs_xform());
        coordinate(plane.map_or(point, |ucs| ucs.to_ucs(point)))
    }

    fn recorded_pick(&self, handle: Handle, point: glam::DVec3) -> String {
        let entity = self.tabs[self.active_tab].scene.session.document.get_entity(handle);
        self.recorded_point(entity.and_then(|entity| on_object(entity, point)).unwrap_or(point))
    }

    /// One step of a command that did not come as a typed line.
    pub(in crate::app) fn step_row(&self, input: &StepInput) -> Option<String> {
        self.scripts.recording.as_ref()?;
        match input {
            StepInput::Point(point) | StepInput::Tangent(_, point) => Some(self.recorded_point(*point)),
            StepInput::Text(text) => Some(text.clone()),
            StepInput::EntityPick(handle, point) | StepInput::StructurePick(handle, point) => {
                Some(self.recorded_pick(*handle, *point))
            }
            StepInput::Enter => Some(String::new()),
            // The picks write their own rows, and the editor its text.
            StepInput::SelectionComplete(_) | StepInput::EditorClosed(_) | StepInput::Escape => None,
        }
    }

    /// The point a running entry handed to the command.
    pub(in crate::app) fn note_recorded_point(&mut self, point: glam::DVec3) {
        if self.scripts.recording.is_some() {
            let point = self.recorded_point(point);
            if let Some(recording) = self.recording() {
                recording.point = Some(point);
            }
        }
    }

    /// A click in the drawing that the running command took.
    pub(in crate::app) fn record_click(&mut self, picked: Option<Handle>, point: glam::DVec3) {
        if self.scripts.recording.is_some() {
            let row = match picked {
                Some(handle) => self.recorded_pick(handle, point),
                None => self.recorded_point(point),
            };
            self.record_answer(row);
        }
    }

    /// An object picked at "Select objects", or with no command running.
    pub(in crate::app) fn record_object(&mut self, handle: Handle, point: glam::DVec3, remove: bool) {
        // While the list of overlapping objects is open, the picks are previews.
        let preview = self.selection_ui.cycle_candidates.as_ref().is_some_and(|cycle| cycle.live.is_some());
        if self.scripts.recording.is_some() && !preview {
            let row = self.recorded_pick(handle, point);
            self.record_picks(vec![row], remove);
        }
    }

    /// The object chosen in the list of overlapping ones. A point would find
    /// another of them, so it goes by its handle.
    pub(in crate::app) fn record_cycled(&mut self, handle: Handle, remove: bool) {
        if self.scripts.recording.is_some() && self.tabs[self.active_tab].active_cmd.is_some() {
            self.record_picks(vec![format!("0x{:X}", handle.value())], remove);
        }
    }

    /// A click in the drawing is over.
    pub(in crate::app) fn note_recorded_selection(&mut self) {
        let generation = self.tabs[self.active_tab].scene.session.selection_set.membership_generation;
        if let Some(recording) = self.recording() {
            recording.picked = generation;
        }
    }

    /// A window, a crossing window, or a lasso with its option (`WP`, `CP`,
    /// `F`) and its corners.
    pub(in crate::app) fn record_area(&mut self, option: &str, corners: &[glam::DVec3], remove: bool) {
        if self.scripts.recording.is_none() {
            return;
        }
        let mut rows = vec![option.to_string()];
        rows.extend(corners.iter().map(|corner| self.recorded_point(*corner)));
        if !matches!(option, "W" | "C") {
            rows.push(String::new());
        }
        self.record_picks(rows, remove);
    }

    fn record_picks(&mut self, mut rows: Vec<String>, remove: bool) {
        let i = self.active_tab;
        let gathering = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        let running = self.tabs[i].active_cmd.is_some();
        let by_key = remove && !self.selection_ui.select_remove_mode;
        let fresh = self.tabs[i].scene.selected_handles_in_order().is_empty();
        let Some(recording) = self.recording() else { return };
        if by_key {
            rows.insert(0, "R".into());
            rows.push("A".into());
        }
        if gathering {
            if std::mem::take(&mut recording.ask) {
                rows = vec!["\\".into()];
            }
            // The option was typed, and its corners were clicked.
            let option = recording.rows.last().map(|row| row.trim_start_matches('_').to_ascii_uppercase());
            const OPTIONS: [&str; 12] = [
                "W", "WINDOW", "C", "CROSSING", "WP", "WPOLYGON", "CP", "CPOLYGON", "F", "FENCE", "BOX", "B",
            ];
            if rows.len() > 1 && option.is_some_and(|option| OPTIONS.contains(&option.as_str())) {
                recording.rows.pop();
            }
            recording.rows.append(&mut rows);
        } else if !running {
            // Nothing was selected any more: this pick starts a new set.
            if fresh {
                recording.picks.clear();
            }
            recording.picks.append(&mut rows);
        }
    }

    /// Text written in the drawing for the running command, or a note of the
    /// text editor, whose rows a blank one ends.
    pub(in crate::app) fn record_text(&mut self, text: &str, note: bool) {
        let mut row = text.replace(['\r', '\n'], "\\P");
        let Some(recording) = self.recording() else { return };
        // The next line of TEXT: a script starts below the last one.
        if std::mem::replace(&mut recording.text_ended, true) {
            recording.rows.extend(["TEXT".to_string(), String::new()]);
        }
        if std::mem::take(&mut recording.ask) {
            row = "\\".into();
        }
        recording.rows.push(row);
        if note {
            recording.rows.push(String::new());
        }
    }

    /// What a script has no words for.
    pub(in crate::app) fn record_gap(&mut self, what: &str) {
        let note = format!("; {what}");
        if let Some(recording) = self.recording().filter(|recording| recording.depth == 0) {
            recording.rows.push(note);
        }
    }

    /// Escape: a command that changed nothing is forgotten; otherwise Enter
    /// ends it where Escape did.
    pub(in crate::app) fn record_escape(&mut self) {
        let undo = self.tabs[self.active_tab].history.undo_stack.len();
        let Some(recording) = self.recording() else { return };
        match recording.started.take() {
            Some((row, before)) if before == undo => recording.rows.truncate(row),
            _ if recording.text_ended => {}
            _ => recording.rows.push(String::new()),
        }
        recording.ask = false;
    }

    fn start_recording(&mut self) {
        if self.scripts.recording.is_some() {
            self.command_line
                .push_error(crate::t!("Actions are being recorded already. ACTSTOP ends the recording.").as_ref());
            return;
        }
        self.scripts.recording = Some(Box::new(ActionRecording {
            in_script: self.scripts.script_running,
            ..Default::default()
        }));
        self.command_line.push_output(
            crate::t!("ACTRECORD: recording. ACTSTOP ends it and writes the script; 'ACTUSERINPUT asks for the next answer when the script runs.").as_ref(),
        );
    }

    /// ACTSTOP: the rows go into `file`, or into the one picked in a dialog.
    fn stop_recording(&mut self, file: &str) -> Task<Message> {
        let Some(recording) = self.scripts.recording.as_ref() else {
            self.command_line.push_error(crate::t!("No actions are being recorded.").as_ref());
            return Task::none();
        };
        if recording.rows.is_empty() {
            self.scripts.recording = None;
            self.command_line.push_info(crate::t!("ACTSTOP: nothing was recorded.").as_ref());
            return Task::none();
        }
        let file = file.trim().trim_matches('"');
        if !file.is_empty() {
            return self.write_recording(file);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.file_prompts_on_command_line() && !self.lifecycle.headless {
            return Task::perform(
                async {
                    crate::sys::file_dialog()
                        .add_filter("Script files (*.scr)", &["scr"])
                        .set_file_name("actions.scr")
                        .save_file()
                        .await
                        .map(|picked| crate::sys::handle_path(&picked))
                },
                |picked| match picked {
                    Some(path) => Message::Command(format!("ACTSTOP \"{}\"", path.display())),
                    None => Message::Noop,
                },
            );
        }
        let command = crate::command::FreeTextValuePromptCommand::new(
            "ACTSTOP",
            "ACTSTOP  Enter name for the script, or Discard to drop the actions:",
        );
        self.command_line.push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[self.active_tab].active_cmd = Some(Box::new(command));
        Task::none()
    }

    fn write_recording(&mut self, file: &str) -> Task<Message> {
        if file.eq_ignore_ascii_case("DISCARD") {
            self.scripts.recording = None;
            self.command_line.push_info(crate::t!("ACTSTOP: the actions were dropped.").as_ref());
            return Task::none();
        }
        let Some(rows) = self.scripts.recording.as_ref().map(|recording| recording.rows.clone()) else {
            return Task::none();
        };
        let count = rows.len();
        let text = format!("; {}\n{}\n", crate::t!("Recorded with ACTRECORD"), rows.join("\n"));
        let mut path = std::path::PathBuf::from(file);
        if path.extension().is_none() {
            path.set_extension("scr");
        }
        #[cfg(target_arch = "wasm32")]
        let written: Result<(), String> = {
            crate::sys::download_bytes(&path.to_string_lossy(), text.as_bytes());
            Ok(())
        };
        #[cfg(not(target_arch = "wasm32"))]
        let written = std::fs::write(&path, text).map_err(|error| error.to_string());
        let name = path.display();
        match written {
            Ok(()) => {
                self.scripts.recording = None;
                self.command_line.push_output(crate::tf!("ACTSTOP: {count} row(s) written to {name}").as_ref());
            }
            // The actions stay, for another name.
            Err(error) => self.command_line.push_error(crate::tf!("ACTSTOP: cannot write {name}: {error}").as_ref()),
        }
        Task::none()
    }

    /// Whether the picks being made leave the set.
    pub(in crate::app) fn picks_remove(&self) -> bool {
        self.selection_ui.select_remove_mode || (self.keys.shift_down && self.prefs.pick_add)
    }
}

fn answer(app: &mut OpenCADStudio, line: &str, _i: usize) -> Option<Task<Message>> {
    let (name, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
    match name.trim_start_matches(['_', '.']).to_ascii_uppercase().as_str() {
        "ACTRECORD" => app.start_recording(),
        "ACTSTOP" => return Some(app.stop_recording(rest)),
        "ACTUSERINPUT" => match app.scripts.recording.as_deref_mut() {
            Some(recording) => {
                recording.ask = true;
                app.command_line
                    .push_info(crate::t!("The next answer will be asked for when the script runs.").as_ref());
            }
            None => app.command_line.push_error(crate::t!("No actions are being recorded.").as_ref()),
        },
        _ => return None,
    }
    Some(Task::none())
}

// Answered while a command runs, which goes on: the recording starts, ends
// or marks a question between two of its steps.
inventory::submit!(crate::app::commands::AppTransparentFamily { dispatch: answer });
inventory::submit!(crate::command::CommandRegistration { names: &["ACTRECORD", "ACTSTOP", "ACTUSERINPUT"] });
