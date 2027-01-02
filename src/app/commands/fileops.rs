use super::*;
use crate::ui::messages::SaveMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::WindowMsg;
use crate::ui::messages::DocumentFileMsg;
use crate::ui::messages::RenderMenuMsg;
use crate::ui::messages::ScriptMsg;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["SHADEMODE", "VSCURRENT"]));

impl OpenCADStudio {
    /// The files a new drawing can start from in the template folder
    /// ([`Self::template_dir`]): the default template's folder, else the
    /// templates folder Options › Files lists (#5066). Plain drawings count
    /// too, as in the picker of NEW (#6135).
    pub(in crate::app) fn template_folder_files(&self) -> Vec<std::path::PathBuf> {
        let Some(dir) = self.template_dir() else {
            return Vec::new();
        };
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension().is_some_and(|ext| {
                    ["dwt", "dwg", "dxf"].iter().any(|known| ext.eq_ignore_ascii_case(known))
                })
            })
            .collect();
        files.sort_by_key(|path| path.to_string_lossy().to_lowercase());
        files
    }

    /// Where template files are picked and saved: where the default
    /// template lives, so its neighbours in a template folder are one click
    /// away (#1836); else the templates folder Options › Files lists.
    pub(in crate::app) fn template_dir(&self) -> Option<std::path::PathBuf> {
        let dir = std::path::Path::new(self.prefs.qnew_template.trim())
            .parent()
            .filter(|dir| dir.is_dir())
            .map(std::path::Path::to_path_buf);
        #[cfg(not(target_arch = "wasm32"))]
        return dir.or_else(crate::config::templates_dir);
        #[cfg(target_arch = "wasm32")]
        dir
    }

    /// A script that names an internal step does not run, as a typed line
    /// that names one is refused: the step is for the command or button that
    /// sends it. The rows are checked before the first runs; one that answers
    /// a prompt with the name of a step is refused too.
    pub(in crate::app) fn refuse_internal_script_rows(&mut self, rows: &[String]) -> bool {
        rows.iter().any(|row| self.refuse_typed_internal_step(row))
    }

    /// Announce a script and feed its rows to the same runner the `--script`
    /// startup flag uses — shared by the native `SCRIPT <path>` read and the
    /// web picker's `ScriptFilePicked`.
    pub(in crate::app) fn run_script(&mut self, path: &str, text: &str) -> Task<Message> {
        let p = path;
        let lines = script_command_lines(text);
        if self.refuse_internal_script_rows(&lines) {
            return Task::none();
        }
        self.command_line.push_output(
            crate::tf!("SCRIPT: running {} command(s) from {p}.", lines.len()).as_ref(),
        );
        self.scripts.script_queue.extend(lines);
        Task::done(Message::Script(ScriptMsg::Pump))
    }

    /// Unattended run with no window (`--batch` / `--each`): the script's
    /// rows run once, or once per drawing in `files` (opened first, closed
    /// after without saving what the script did not save). The command line
    /// is printed as it runs. Returns 0, or 1 when a row reported an error.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn run_batch(&mut self, text: &str, files: &[std::path::PathBuf]) -> i32 {
        let lines = script_command_lines(text);
        if self.refuse_internal_script_rows(&lines) {
            return 1;
        }
        let errors = self.command_line.error_revision;
        if files.is_empty() {
            self.run_batch_rows(lines.clone());
        }
        for file in files {
            if self.lifecycle.exit_requested {
                break;
            }
            let before = self.command_line.error_revision;
            self.run_batch_rows(vec![format!("OPEN \"{}\"", file.display())]);
            if self.command_line.error_revision == before {
                self.run_batch_rows(lines.clone());
            }
            let open: Vec<u64> = self
                .tabs
                .iter()
                .filter(|tab| !tab.is_start)
                .map(|tab| tab.id)
                .collect();
            for id in open {
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    tab.dirty = false;
                }
                let task = self.update(Message::Tab(TabMsg::Close(id)));
                let _ = self.drive_headless_task(task);
            }
        }
        i32::from(self.command_line.error_revision != errors)
    }

    /// Feed batch rows one at a time, printing what each one wrote to the
    /// command line. Stops at EXIT / QUIT.
    #[cfg(not(target_arch = "wasm32"))]
    fn run_batch_rows(&mut self, rows: Vec<String>) {
        self.scripts.script_queue.extend(rows);
        while let Some(row) = self.scripts.script_queue.pop_front() {
            if self.lifecycle.exit_requested {
                break;
            }
            self.scripts.script_running = true;
            self.command_line.history.clear();
            let task = self.update(Message::Script(ScriptMsg::Line(row)));
            if let Err(error) = self.drive_headless_task(task) {
                if !self.lifecycle.exit_requested {
                    self.command_line.push_error(&error);
                }
            }
            self.pump_plugin_requests();
            for entry in &self.command_line.history {
                if matches!(
                    entry.kind,
                    crate::ui::command_line::EntryKind::Error
                        | crate::ui::command_line::EntryKind::Warning
                ) {
                    eprintln!("{}", entry.text);
                } else {
                    println!("{}", entry.text);
                }
            }
        }
        self.scripts.script_queue.clear();
        if self.scripts.note_rows {
            let task = self.end_script_note();
            let _ = self.drive_headless_task(task);
        }
    }

    /// Run the next script row once the previous one has finished,
    /// including the open or save it started; `update` resumes a paused
    /// script when that work ends.
    pub(in crate::app) fn pump_script(&mut self) -> Task<Message> {
        if self.script_busy() {
            self.scripts.script_paused = true;
            return Task::none();
        }
        // Rows run back to back; before one that starts a plugin command the
        // window draws once, and the row waits for it in the queue (#3650).
        if let Some(line) = self.scripts.script_queue.front().cloned() {
            if let Some(task) =
                self.defer_plugin_row(&line, || crate::app::plugin_frame::Resume::ScriptRow)
            {
                self.scripts.script_running = true;
                return task;
            }
        }
        // A macro's `\`: the rows wait for the user's input to the
        // command running (see `resume_after_pause`).
        if self.scripts.script_queue.front().is_some_and(|row| row.trim() == "\\") {
            self.scripts.script_queue.pop_front();
            if self.tabs[self.active_tab].active_cmd.is_some() {
                self.scripts.waits_for_user = true;
                return Task::none();
            }
            return Task::done(Message::Script(ScriptMsg::Pump));
        }
        let Some(line) = self.scripts.script_queue.pop_front() else {
            self.scripts.script_running = false;
            // A script that ends in a note has no blank row to end it.
            if self.scripts.note_rows {
                return self.end_script_note();
            }
            return Task::none();
        };
        self.scripts.script_running = true;
        self.feed_script_line(&line)
            .chain(Task::done(Message::Script(ScriptMsg::Pump)))
    }

    /// A drawing did not open: the rows that follow were written for it, and
    /// must not run in the drawing that is open instead (#6452). Not when the
    /// drawing is one of a sheet list: PUBLISH reports it and goes on.
    pub(in crate::app) fn stop_script_after_failed_open(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.opens_for_publish() {
            return;
        }
        let left = self.scripts.script_queue.len() + self.pending.pending_startup_script_lines.len();
        if left == 0 {
            return;
        }
        self.scripts.script_queue.clear();
        self.scripts.user_runs.clear();
        self.pending.pending_startup_script_lines.clear();
        self.command_line.push_error(
            crate::tf!("Script stopped, the drawing was not opened. Rows not run: {left}").as_ref(),
        );
    }

    /// An open, a save, a plugin command or a typed comparison of a point cloud
    /// running beside the window is not done yet.
    pub(in crate::app) fn script_busy(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let saving =
            !self.file_jobs.active_save_jobs.is_empty() || self.pending.pending_native_thumbnail_save.is_some();
        #[cfg(target_arch = "wasm32")]
        let saving = false;
        self.file_jobs.opening.is_some()
            || !self.pending.pending_opens.is_empty()
            || self.file_jobs.pending_image_reads > 0
            || saving
            || self.cloud_compare_busy()
            || self.plugin_running()
    }

    /// File commands ask on the command line, not in a dialog.
    pub(in crate::app) fn file_prompts_on_command_line(&self) -> bool {
        !crate::sys::file_dia() || self.script_answers()
    }

    /// OPEN, SAVEAS, CLOSE and the like ask on the command line. A session
    /// without a window always does: it has nobody to answer a dialog.
    fn file_name_on_command_line(&self) -> bool {
        self.lifecycle.headless || self.file_prompts_on_command_line()
    }

    /// The drawing's file name, or its tab title before its first save.
    pub(in crate::app) fn drawing_file_name(&self, i: usize) -> String {
        self.tabs[i]
            .current_path
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tabs[i].tab_title.clone())
    }

    /// Ask "Save changes? [Yes/No]" on the command line; the answer runs
    /// `<command> YES` or `<command> NO`.
    fn ask_save_changes(&mut self, command: &'static str, prompt: String) {
        let flow: crate::command::PromptFlow = Box::new(move |answers| {
            let mut q = crate::command::PromptAnswers::new(answers);
            match q.yes_no(prompt.clone(), true) {
                Ok(save) => crate::command::PromptStep::Run(format!(
                    "{command} {}",
                    if save { "YES" } else { "NO" }
                )),
                Err(step) => step,
            }
        });
        let c = crate::command::ScriptPromptCommand::new(command, flow);
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        let i = self.active_tab;
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// The first drawing EXIT still has to ask about.
    fn first_unsaved_drawing(&self) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.dirty && !tab.is_start && tab.block_test.is_none())
    }

    /// EXIT / QUIT on the command line: asks about each drawing with
    /// unsaved changes in turn, then exits.
    pub(in crate::app) fn exit_from_command_line(&mut self) -> Task<Message> {
        let Some(d) = self.first_unsaved_drawing() else {
            return self.request_quit_with_block_edits();
        };
        let name = self.drawing_file_name(d);
        let prompt = crate::t!(
            "EXIT  Save changes to %{name}? [Yes/No] <Yes>:",
            name = name
        );
        self.ask_save_changes("EXIT", prompt.into_owned());
        Task::none()
    }

    /// Asks for the drawing to open on the command line.
    pub(in crate::app) fn ask_drawing_to_open(&mut self) {
        let c = crate::command::FreeTextValuePromptCommand::new("OPEN", "OPEN  Enter name of drawing to open:");
        self.command_line.push_info(&c.prompt());
        self.tabs[self.active_tab].active_cmd = Some(Box::new(c));
    }

    /// OPEN with a typed path. Under SDI the current drawing is closed by
    /// the open itself (`OpenPathPicked`).
    fn open_from_command_line(&mut self, path: std::path::PathBuf) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !path.is_file() {
                self.command_line
                    .push_error(crate::tf!("OPEN: file not found: {}", path.display()).as_ref());
                self.stop_script_after_failed_open();
                return Task::none();
            }
            if let Some(idx) = self.tab_showing(&path) {
                return Task::done(Message::Tab(TabMsg::Switch(idx)));
            }
            if self.file_jobs.opening.is_some() {
                self.pending.pending_opens.push_back(path);
                return Task::none();
            }
            // As a message: under SDI the open closes this tab, which the
            // OPEN prompt's own command step may still be indexing.
            Task::done(Message::FileOpen(FileOpenMsg::OpenRecent(path)))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            Task::done(Message::FileOpen(FileOpenMsg::OpenFile))
        }
    }

    /// SAVEAS answered on the command line: `[format, path]` from the
    /// prompts, or `[format] path` typed on one line.
    fn save_as_from_command_line(&mut self, i: usize, rest: &str) -> Task<Message> {
        // A DXF save's options come third: `[format, path, {…}]`.
        let mut dxf_options = serde_json::Value::Null;
        let (format, path) = match serde_json::from_str::<Vec<serde_json::Value>>(rest) {
            Ok(answers) if (2..=3).contains(&answers.len()) && answers[..2].iter().all(|a| a.is_string()) => {
                dxf_options = answers.get(2).cloned().unwrap_or_default();
                (answers[0].as_str().unwrap_or_default().to_string(), answers[1].as_str().unwrap_or_default().to_string())
            }
            _ => match rest.split_once(char::is_whitespace) {
                Some((first, path))
                    if first.eq_ignore_ascii_case("DXF")
                        || crate::io::parse_target_version(first).is_ok() =>
                {
                    (first.to_string(), path.trim().to_string())
                }
                _ => (String::new(), rest.to_string()),
            },
        };
        if self.lifecycle.read_only {
            self.command_line.push_error(
                crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
            );
            return Task::none();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut path = std::path::PathBuf::from(path.trim().trim_matches('"'));
            let dxf = format.eq_ignore_ascii_case("DXF");
            let mut version = crate::io::parse_target_version(&format)
                .unwrap_or(self.tabs[i].scene.session.document.version);
            let options = crate::io::DxfSaveOptions::from_json(&dxf_options);
            if dxf {
                if let Some(chosen) = options.version {
                    version = chosen;
                }
            }
            let extension = path
                .extension()
                .map(|ext| ext.to_string_lossy().to_ascii_lowercase());
            if dxf || extension.is_none() {
                let dxf = dxf || crate::io::source_is_dxf(None, &self.tabs[i].scene.session.document);
                path.set_extension(if dxf { "dxf" } else { "dwg" });
            }
            if dxf && dxf_options["objects"] == true {
                // Only the objects selected next are written, as a drawing
                // of their own; the open drawing keeps its name and file.
                let apply = format!("_DXFOUTOBJECTS {}", serde_json::json!({ "path": path }));
                let command = crate::modules::draw::select::SelectObjectsCommand::routed("DXFOUT", &apply);
                self.command_line.push_info(&crate::command::CadCommand::prompt(&command));
                self.tabs[i].active_cmd = Some(Box::new(command));
                return Task::none();
            }
            if dxf {
                crate::io::set_dxf_save_options(&path, options);
            }
            if self.windows.main_window.is_none() {
                match self.save_tab_unattended(i, path.clone(), version, true) {
                    Ok(()) => {
                        let filename = path.display().to_string();
                        self.command_line
                            .push_output(crate::tf!("Saved: {filename}").as_ref());
                    }
                    Err(error) => self.command_line.push_error(&error.to_string()),
                }
                return Task::none();
            }
            self.prepare_native_save(i);
            self.queue_native_save(
                i,
                crate::app::NativeSave {
                    path,
                    version,
                    purpose: crate::app::SavePurpose::SaveAs,
                    continuation: crate::app::SaveContinuation::None,
                    set_current_path: true,
                    check_external_change: true,
                },
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (i, format, path);
            Task::done(Message::Save(SaveMsg::As))
        }
    }

    /// DXFOUT's Objects, once they are selected: the rest of the DXF
    /// prompts, then `_DXFOUTWRITE` with the objects.
    fn dxfout_objects(&mut self, i: usize, rest: &str) -> Task<Message> {
        let Ok(request) = serde_json::from_str::<serde_json::Value>(rest) else {
            return Task::none();
        };
        let path = request["path"].as_str().unwrap_or_default().to_string();
        let handles: Vec<u64> =
            self.tabs[i].scene.session.selection_set.selected.iter().map(|h| h.value()).collect();
        if handles.is_empty() || path.is_empty() {
            return Task::none();
        }
        let flow: crate::command::PromptFlow = Box::new(move |answers| {
            let mut q = crate::command::PromptAnswers::new(answers);
            match dxf_options(&mut q, false) {
                Ok(options) => crate::command::PromptStep::Run(format!(
                    "_DXFOUTWRITE {}",
                    serde_json::json!({ "path": path, "handles": handles, "options": options })
                )),
                Err(step) => step,
            }
        });
        let c = crate::command::ScriptPromptCommand::new("DXFOUT", flow);
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        self.tabs[i].active_cmd = Some(Box::new(c));
        Task::none()
    }

    /// The objects of DXFOUT's Objects written as a DXF of their own, with
    /// the save's options.
    #[cfg(not(target_arch = "wasm32"))]
    fn dxfout_write(&mut self, i: usize, rest: &str) -> Task<Message> {
        let Ok(request) = serde_json::from_str::<serde_json::Value>(rest) else {
            return Task::none();
        };
        let path = std::path::PathBuf::from(request["path"].as_str().unwrap_or_default());
        let handles: Vec<document::Handle> = request["handles"]
            .as_array()
            .map(|list| list.iter().filter_map(|h| h.as_u64()).map(document::Handle::new).collect())
            .unwrap_or_default();
        let options = crate::io::DxfSaveOptions::from_json(&request["options"]);
        let document = self.tabs[i].document_for_save();
        self.tabs[i].scene.session.deselect_all();
        // ponytail: written on this thread, as a selection is usually small;
        // a background job like WBLOCK's if large selections stall the UI.
        let written = crate::modules::insert::wblock::extract_entities_to_doc(&document, &handles)
            .map_err(|e| e.to_string())
            .and_then(|mut extracted| {
                extracted.header.insertion_units = document.header.insertion_units;
                let version = options.version.unwrap_or(document.version);
                crate::io::set_dxf_save_options(&path, options);
                crate::io::save_as_version(&extracted, &path, version)
            });
        let filename = path.display().to_string();
        match written {
            Ok(()) => self.command_line.push_output(crate::tf!("Saved: {filename}").as_ref()),
            Err(error) => self.command_line.push_error(&error),
        }
        Task::none()
    }

    /// CLOSE or EXIT answered Yes: save to the drawing's file, then close
    /// it, or go on with the exit (`quit`).
    fn save_then(&mut self, i: usize, quit: bool) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = self.tabs[i]
                .current_path
                .clone()
                .filter(|_| !self.tabs[i].recovery_save_as_required);
            let Some(path) = path else {
                let name = &self.tabs[i].tab_title;
                let error = if quit {
                    crate::tf!("EXIT: \"{}\" has no file path yet; use SAVEAS first.", name)
                } else {
                    crate::tf!(
                        "CLOSE: \"{}\" has no file path yet; use SAVEAS first.",
                        name
                    )
                };
                self.command_line.push_error(error.as_ref());
                return Task::none();
            };
            let version = self.tabs[i].scene.session.document.version;
            if self.windows.main_window.is_none() {
                if let Err(error) = self.save_tab_unattended(i, path, version, false) {
                    self.command_line.push_error(&error.to_string());
                    return Task::none();
                }
                self.tabs[i].dirty = false;
                return if quit {
                    self.exit_from_command_line()
                } else {
                    Task::done(Message::Tab(TabMsg::Close(self.tabs[i].id)))
                };
            }
            self.prepare_native_save(i);
            self.queue_native_save(
                i,
                crate::app::NativeSave {
                    path,
                    version,
                    purpose: crate::app::SavePurpose::Manual,
                    continuation: if quit {
                        crate::app::SaveContinuation::Quit
                    } else {
                        crate::app::SaveContinuation::CloseTab
                    },
                    set_current_path: false,
                    check_external_change: true,
                },
            )
        }
        #[cfg(target_arch = "wasm32")]
        if quit {
            self.request_quit_with_block_edits()
        } else {
            Task::done(Message::Tab(TabMsg::Close(self.tabs[i].id)))
        }
    }
}

/// SAVEAS on the command line: the file format, then the path.
fn saveas_flow(format: String, path: String) -> crate::command::PromptFlow {
    use crate::command::{PromptAnswers, PromptStep};
    const FORMATS: [(&str, &str); 8] = [
        ("R14", "R14"),
        ("2000", "2000"),
        ("2004", "2004"),
        ("2007", "2007"),
        ("2010", "2010"),
        ("2013", "2013"),
        ("2018", "2018"),
        ("DXF", "DXF"),
    ];
    Box::new(move |answers| {
        let mut q = PromptAnswers::new(answers);
        let run = |q: &mut PromptAnswers| -> Result<PromptStep, PromptStep> {
            let format = q.keyword(
                crate::t!(
                    "SAVEAS  Enter file format [R14/2000/2004/2007/2010/2013/2018/DXF] <%{name}>:",
                    name = format
                )
                .into_owned(),
                Some(format.as_str()),
                &FORMATS,
            )?;
            let path = q.text(
                crate::t!("SAVEAS  Save drawing as <%{name}>:", name = path).into_owned(),
                Some(path.clone()),
            )?;
            if format != "DXF" {
                return Ok(PromptStep::Run(format!(
                    "SAVEAS {}",
                    serde_json::json!([format, path])
                )));
            }
            let options = dxf_options(q, true)?;
            Ok(PromptStep::Run(format!(
                "SAVEAS {}",
                serde_json::json!([format, path, options])
            )))
        };
        run(&mut q).unwrap_or_else(|step| step)
    })
}

/// DXFOUT on the command line: the file name, then the DXF's own prompts
/// (no file format: it is DXF).
fn dxfout_flow(path: String) -> crate::command::PromptFlow {
    use crate::command::{PromptAnswers, PromptStep};
    Box::new(move |answers| {
        let mut q = PromptAnswers::new(answers);
        let run = |q: &mut PromptAnswers| -> Result<PromptStep, PromptStep> {
            let path = q.text(
                crate::t!("SAVEAS  Save drawing as <%{name}>:", name = path).into_owned(),
                Some(path.clone()),
            )?;
            let options = dxf_options(q, true)?;
            Ok(PromptStep::Run(format!(
                "SAVEAS {}",
                serde_json::json!(["DXF", path, options])
            )))
        };
        run(&mut q).unwrap_or_else(|step| step)
    })
}

/// A DXF save's own prompts: the decimal places of its real values, or
/// first binary output, the DXF version and whether the preview image is
/// kept. A number or Binary ends them, and so does Objects (offered when
/// `objects`): the objects to write, only those and not the drawing, are
/// selected next, and these prompts follow without it.
pub(crate) fn dxf_options(
    q: &mut crate::command::PromptAnswers,
    objects: bool,
) -> Result<serde_json::Value, crate::command::PromptStep> {
    use crate::command::PromptStep;
    const OPTIONS: [(&str, &str); 4] =
        [("Objects", "O"), ("Binary", "B"), ("Version", "V"), ("Preview", "P")];
    let offered = if objects { &OPTIONS[..] } else { &OPTIONS[1..] };
    const VERSIONS: [(&str, &str); 7] = [
        ("R12", "R12"),
        ("2000", "2000"),
        ("2004", "2004"),
        ("2007", "2007"),
        ("2010", "2010"),
        ("2013", "2013"),
        ("2018", "2018"),
    ];
    let mut options = serde_json::json!({});
    loop {
        let prompt = if objects {
            crate::t!(
                "Enter decimal places of accuracy (0 to 16) or [Objects/Binary/Version/Preview] <%{name}>:",
                name = "16"
            )
        } else {
            crate::t!(
                "Enter decimal places of accuracy (0 to 16) or [Binary/Version/Preview] <%{name}>:",
                name = "16"
            )
        };
        let answer = q.answer(prompt.into_owned(), Some("16".to_string()), offered)?;
        if let Ok(places) = answer.trim().parse::<u8>() {
            if places > 16 {
                return Err(PromptStep::Retry("Requires an integer between 0 and 16."));
            }
            options["precision"] = places.into();
            return Ok(options);
        }
        let keyword = offered
            .iter()
            .find(|(label, keyword)| crate::command::keyword_matches(label, keyword, &answer))
            .map(|(_, keyword)| *keyword)
            .ok_or(PromptStep::Retry("Requires an integer between 0 and 16."))?;
        match keyword {
            "O" => {
                options["objects"] = true.into();
                return Ok(options);
            }
            "B" => {
                options["binary"] = true.into();
                return Ok(options);
            }
            "V" => {
                let version = q.keyword(
                    crate::t!(
                        "Enter DXF version [R12/2000/2004/2007/2010/2013/2018] <%{name}>:",
                        name = "2018"
                    )
                    .into_owned(),
                    Some("2018"),
                    &VERSIONS,
                )?;
                options["version"] = version.into();
            }
            _ => {
                let preview = q.yes_no(
                    crate::t!("Save thumbnail preview image? [Yes/No] <%{name}>:", name = "Yes")
                        .into_owned(),
                    true,
                )?;
                options["preview"] = preview.into();
            }
        }
    }
}

/// One runnable row of a `.scr` script: trimmed, comment rows (`#`, `;`)
/// dropped, blank rows kept so they submit Enter to the active command.
fn script_command_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#') && !line.starts_with(';'))
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod script_tests {
    use super::script_command_lines;

    /// Comments drop, every other row survives trimmed, and blank or
    /// whitespace-only rows stay as empty strings (Enter presses).
    #[test]
    fn comments_and_blanks_follow_the_scr_rules() {
        let lines =
            script_command_lines("# comment\n; also a comment\nLINE 0,0 10,0\n\n   \n  TRIM  \n");
        assert_eq!(
            lines,
            vec![
                "LINE 0,0 10,0".to_string(),
                String::new(),
                String::new(),
                "TRIM".to_string(),
            ]
        );
    }
}

/// Parse the argument list of the `BACKGROUND` command into an `[r,g,b,a]`
/// colour (channels 0.0–1.0, `a` always 1.0). Accepts:
/// * three whitespace-separated 0–255 values: `255 255 255`
/// * a named preset: WHITE / BLACK / GRAY|GREY / DARKGRAY|DARKGREY / LTGRAY
///
/// Returns `None` if the arguments don't match either form.
fn parse_background_color(args: &[&str]) -> Option<[f32; 4]> {
    let to_rgba = |[r, g, b]: [u8; 3]| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0];
    // Single token: a named preset or comma-separated "r,g,b".
    if args.len() == 1 {
        let text = args[0].trim();
        let parts: Vec<&str> = text.split(',').collect();
        if parts.len() == 3 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                parts[0].trim().parse::<u8>(),
                parts[1].trim().parse::<u8>(),
                parts[2].trim().parse::<u8>(),
            ) {
                return Some(to_rgba([r, g, b]));
            }
        }
        let preset = match text.to_ascii_uppercase().as_str() {
            "WHITE" => [255, 255, 255],
            "BLACK" => [0, 0, 0],
            "GRAY" | "GREY" => [128, 128, 128],
            "DARKGRAY" | "DARKGREY" | "DKGRAY" => [64, 64, 64],
            "LTGRAY" | "LIGHTGRAY" | "LIGHTGREY" => [192, 192, 192],
            _ => return None,
        };
        return Some(to_rgba(preset));
    }
    // Three separate tokens: `r g b`.
    if args.len() >= 3 {
        let r = args[0].parse::<u8>().ok()?;
        let g = args[1].parse::<u8>().ok()?;
        let b = args[2].parse::<u8>().ok()?;
        return Some(to_rgba([r, g, b]));
    }
    None
}

// ── Native ARCHIVE / ETRANSMIT ───────────────────────────────────────────────

#[cfg(not(target_arch = "wasm32"))]
impl OpenCADStudio {
    /// The drawing has unsaved changes: Yes saves them and packages the
    /// saved drawing, No packages the last saved copy without them, Cancel
    /// writes nothing. A script answers on the command line.
    fn ask_package_unsaved(&mut self, i: usize, cmd: &str) {
        let cmd = if cmd == "ARCHIVE" { "ARCHIVE" } else { "ETRANSMIT" };
        let name = cmd;
        let flow: crate::command::PromptFlow = Box::new(move |answers| {
            let mut q = crate::command::PromptAnswers::new(answers);
            let answer = q.keyword(
                crate::tf!(
                    "{cmd}  The drawing has unsaved changes. Save it before packaging? [Yes/No/Cancel] <Yes>:",
                    cmd = name
                )
                .into_owned(),
                Some("Y"),
                &[("Yes", "Y"), ("No", "N"), ("Cancel", "C")],
            );
            match answer {
                Ok("C") => crate::command::PromptStep::Finish,
                Ok(answer) => crate::command::PromptStep::Run(format!("_PACKAGE {name} {answer}")),
                Err(step) => step,
            }
        });
        let c = crate::command::ScriptPromptCommand::new(cmd, flow);
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// `_PACKAGE <cmd> Y|N`, the answer to [`Self::ask_package_unsaved`].
    fn package_answered(&mut self, i: usize, rest: &str) {
        let mut words = rest.split_whitespace();
        let (Some(cmd), Some(answer)) = (words.next(), words.next()) else {
            return;
        };
        let cmd = if cmd.eq_ignore_ascii_case("ARCHIVE") { "ARCHIVE" } else { "ETRANSMIT" };
        if !answer.eq_ignore_ascii_case("Y") {
            self.archive_native_from(i, cmd, true);
            return;
        }
        let Some(path) = self.tabs[i].current_path.clone() else {
            return;
        };
        // Saved here, before the package reads the file back.
        let version = self.tabs[i].scene.session.document.version;
        if let Err(error) = self.save_tab_unattended(i, path, version, false) {
            self.command_line.push_error(&error.to_string());
            return;
        }
        self.tabs[i].dirty = false;
        self.archive_native(i, cmd);
    }

    fn archive_native(&mut self, i: usize, cmd: &str) {
        self.archive_native_from(i, cmd, false);
    }

    /// Package the drawing's file; `unsaved_left_out` says the drawing had
    /// changes that were not saved into it, which the report then records.
    fn archive_native_from(&mut self, i: usize, cmd: &str, unsaved_left_out: bool) {
        let Some(src) = self.tabs[i].current_path.clone() else {
            self.command_line.push_error(
                crate::t!("ARCHIVE: save the drawing first (it has no file path yet).").as_ref(),
            );
            return;
        };
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "drawing".into());
        let parent = src.parent().unwrap_or_else(|| std::path::Path::new("."));
        let drawing_name = src
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{stem}.dwg"));
        let active_plot_style = self
            .plot_style_panel.active_plot_style
            .as_ref()
            .map(|table| table.name.clone());
        let package = match crate::io::transmit::collect_native(
            &self.tabs[i].scene.session.document,
            &src,
            &drawing_name,
            active_plot_style.as_deref(),
            self.prefs.transmittal_layout,
        ) {
            Ok(mut package) => {
                if unsaved_left_out {
                    let report = package
                        .entries
                        .iter_mut()
                        .find(|(name, _)| name == crate::io::transmit::REPORT_FILE);
                    if let Some((_, report)) = report {
                        report.extend_from_slice(
                            b"\nThe drawing had unsaved changes when it was packaged: this is\n\
                              its last saved copy, without those changes.\n",
                        );
                    }
                }
                package
            }
            Err(error) => {
                self.command_line.push_error(
                    crate::tf!("{cmd}: cannot package the drawing ({e}).", e = error).as_ref(),
                );
                return;
            }
        };

        let destination = if cmd == "ETRANSMIT" {
            parent.join(format!("{stem}_transmit.zip"))
        } else {
            parent.join(format!("{stem}_archive"))
        };
        let written = if cmd == "ETRANSMIT" {
            crate::io::transmit_zip::write_zip_atomic(&destination, &package.entries)
        } else {
            write_archive_folder(&destination, &package.entries)
        };
        if let Err(error) = written {
            let message = if cmd == "ETRANSMIT" {
                crate::tf!("{cmd}: cannot build the transmittal ZIP ({e}).", e = error)
            } else {
                crate::tf!("{cmd}: cannot create folder ({e}).", e = error)
            };
            self.command_line.push_error(message.as_ref());
            return;
        }
        // Missing references are reported first: the last line says where
        // the package went, so a warning never reads as a failed export.
        report_package_issues(self, cmd, &package);
        if unsaved_left_out {
            self.command_line.push_warning(
                crate::tf!(
                    "{cmd}: packaged the last saved copy; its unsaved changes are not included.",
                    cmd = cmd
                )
                .as_ref(),
            );
        }
        let copied = package.entries.len();
        self.command_line.push_output(
            crate::tf!(
                "{cmd}: packaged {copied} file(s) into {}",
                destination.display()
            )
            .as_ref(),
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write_archive_folder(
    folder: &std::path::Path,
    entries: &[(String, Vec<u8>)],
) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    for (name, bytes) in entries {
        let name = crate::io::transmit_zip::entry_name(name)?;
        let path = folder.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn report_package_issues(
    app: &mut OpenCADStudio,
    cmd: &str,
    package: &crate::io::transmit::TransmittalPackage,
) {
    if !package.issues.is_empty() {
        let n = package.issues.len();
        let names = package
            .issues
            .iter()
            .map(|issue| format!("{} (from {})", issue.reference, issue.owner))
            .collect::<Vec<_>>()
            .join(", ");
        app.command_line.push_warning(
            crate::tf!("{cmd}: {n} referenced file(s) missing or conflicting: {names}").as_ref(),
        );
    }
    for warning in &package.warnings {
        app.command_line.push_output(&format!("{cmd}: {warning}"));
    }
}

// ── Web ARCHIVE / ETRANSMIT ──────────────────────────────────────────────────
//
// The browser has no folder to copy into, so the transmittal is assembled in
// memory and downloaded as one ZIP — the same dependency set the native
// folder walk collects (drawing, xrefs, raster images) plus the web-only
// bytes-backed kinds (PDF underlays, session-picked plot tables). Anything
// whose bytes never entered the session is reported as skipped rather than
// silently dropped, the web counterpart of native's missing-file skip.
#[cfg(target_arch = "wasm32")]
impl OpenCADStudio {
    pub(in crate::app) fn archive_web(&mut self, i: usize, cmd: &str) -> Task<Message> {
        let Some(src) = self.tabs[i].current_path.clone() else {
            self.command_line.push_error(
                crate::t!("ARCHIVE: save the drawing first (it has no file path yet).").as_ref(),
            );
            return Task::none();
        };
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "drawing".into());
        let ext = src
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_else(|| "dwg".into());
        let filename = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{stem}.{ext}"));
        let version = self.tabs[i].scene.session.document.version;

        // The same save preparation a web Save performs — without it the
        // archived copy ships kernel solids without their ACIS data and a
        // staler view/sysvar header than a real save would produce.
        self.sync_view_state_for_save(i);
        crate::app::update::util::sync_annotation_scale_header(&mut self.tabs[i].scene);
        self.stamp_header_sysvars(i);
        self.sync_solid_models_for_save(i);
        self.tabs[i].scene.sync_native_parametric_graph();

        // Capture dependencies with the same document snapshot that is
        // serialized below. Nested xrefs are inspected from registered bytes;
        // unavailable original resources are reported, never substituted.
        let active_plot_style = self
            .plot_style_panel.active_plot_style
            .as_ref()
            .map(|table| table.name.clone());
        let save_document = self.tabs[i].document_for_save();
        let (package, drawing) = match crate::io::transmit::collect_web(
            &save_document,
            &filename,
            active_plot_style.as_deref(),
            self.prefs.transmittal_layout,
        ) {
            Ok(collected) => collected,
            Err(error) => {
                self.command_line.push_error(
                    crate::tf!("{cmd}: cannot package the drawing ({e}).", e = error).as_ref(),
                );
                return Task::none();
            }
        };
        let deps = package.entries;
        let skipped = package
            .issues
            .into_iter()
            .map(|issue| {
                format!(
                    "{} (from {}): {}",
                    issue.reference, issue.owner, issue.reason
                )
            })
            .collect::<Vec<_>>();
        let warnings = package.warnings;

        // The drawing itself: the same worker-routed serialization a web
        // Save performs (native copies the last-saved file; the web build
        // has none, so the current document is re-serialized). The ZIP
        // assembly and download are cheap and stay on the main thread —
        // they continue in the completion message.
        let zip_name = format!("{stem}_transmit.zip");
        let prepared = crate::io::prepare_document_for_save(drawing, version);
        let cmd = cmd.to_string();
        let ifccad_session = self.tabs[i].ifccad_session.clone();
        Task::perform(
            async move {
                crate::io::serialize_prepared_document(
                    &prepared,
                    &ext,
                    false,
                    ifccad_session.as_ref(),
                )
                .await
            },
            move |result| Message::Web(WebMsg::ArchiveSerialized {
                cmd,
                zip_name,
                filename,
                deps,
                skipped,
                warnings,
                result,
            }),
        )
    }

    /// Web ARCHIVE completion: the serializer worker (or the inline
    /// fallback) produced the drawing bytes. Assemble the transmittal ZIP —
    /// the drawing entry first, then the dependencies under the same
    /// name-collision rule the synchronous pass used — download it and
    /// report, including the skipped-dependency lines.
    pub(in crate::app) fn on_web_archive_serialized(
        &mut self,
        cmd: String,
        zip_name: String,
        filename: String,
        deps: Vec<(String, Vec<u8>)>,
        skipped: Vec<String>,
        warnings: Vec<String>,
        result: Result<Vec<u8>, String>,
    ) -> Task<Message> {
        let drawing = match result {
            Ok(bytes) => bytes,
            Err(e) => {
                self.command_line
                    .push_error(crate::tf!("{cmd}: cannot package the drawing ({e}).").as_ref());
                return Task::none();
            }
        };
        let mut entries: Vec<(String, Vec<u8>)> = vec![(filename, drawing)];
        entries.extend(deps);
        match crate::io::transmit_zip::build_zip(&entries) {
            Ok(zip) => {
                crate::sys::download_bytes(&zip_name, &zip);
                // The same report shape the native folder transmittal makes.
                let copied = entries.len();
                self.command_line.push_output(
                    crate::tf!("{cmd}: packaged {copied} file(s) into {}", zip_name).as_ref(),
                );
            }
            Err(e) => self
                .command_line
                .push_error(crate::tf!("{cmd}: cannot build the transmittal ZIP ({e}).").as_ref()),
        }
        if !skipped.is_empty() {
            let n = skipped.len();
            let names = skipped.join(", ");
            self.command_line.push_warning(
                crate::tf!("{cmd}: {n} referenced file(s) missing or conflicting: {names}")
                    .as_ref(),
            );
        }
        for warning in warnings {
            self.command_line.push_output(&format!("{cmd}: {warning}"));
        }
        Task::none()
    }
}

inventory::submit!(crate::command::CommandStart::new(
    &["VS", "VSCURRENT", "SHADEMODE"],
    || {
        use crate::command::KeywordCommand;
        use crate::modules::view::visual_style;
        Box::new(
            KeywordCommand::new(
                "VSCURRENT",
                visual_style::keyword_prompt(),
                visual_style::keyword_choices(),
            )
            .with_aliases(visual_style::SHORT_KEYS),
        )
    }
));

/// DXFOUT: Save As with the DXF format already chosen.
fn start_dxfout(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.lifecycle.read_only {
        app.command_line.push_error(
            crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
        );
        return Some(Task::none());
    }
    if app.file_name_on_command_line() {
        let path = app.tabs[i]
            .current_path
            .as_ref()
            .map(|path| path.with_extension("dxf").to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{}.dxf", app.tabs[i].tab_title));
        let c = crate::command::ScriptPromptCommand::new("SAVEAS", dxfout_flow(path));
        app.command_line.push_info(&c.prompt());
        app.command_line.set_step_options(c.options());
        app.tabs[i].active_cmd = Some(Box::new(c));
        return Some(Task::none());
    }
    let format = crate::io::format_for_version(app.tabs[i].scene.session.document.version, true);
    Some(
        Task::done(Message::Save(SaveMsg::As))
            .chain(Task::done(Message::Save(SaveMsg::DialogFormatChanged(format)))),
    )
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DXFOUT"],
    start_dxfout
));

/// OOPS — restore the objects removed by the most recent ERASE,
/// without undoing any work done since.
fn start_oops(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.copied.oops_cache.is_empty() {
        app.command_line
            .push_info(crate::t!("OOPS: nothing to restore.").as_ref());
    } else {
        let restored = std::mem::take(&mut app.copied.oops_cache);
        let pending = app.begin_undo(i, "OOPS", restored.len(), true);
        let restored = app.tabs[i].scene.restore_erased_entities(restored);
        let n = restored.len();
        app.tabs[i].dirty = true;
        app.refresh_properties();
        if let Some(pending) = pending {
            app.commit_undo_delta(i, pending);
        }
        app.command_line
            .push_output(crate::tf!("OOPS: restored {n} object(s).").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OOPS"],
    start_oops
));

/// Native ARCHIVE retains its sibling folder. ETRANSMIT writes a
/// ZIP on native and web; both use the same dependency inventory.
fn start_archive(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    #[cfg(not(target_arch = "wasm32"))]
    {
        // The package is made from the drawing's file: with unsaved changes,
        // ask whether to save them first (#5114).
        if app.tabs[i].dirty && app.tabs[i].current_path.is_some() {
            app.ask_package_unsaved(i, cmd);
        } else {
            app.archive_native(i, cmd);
        }
        Some(app.finish_dispatch(cmd))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let task = app.archive_web(i, cmd);
        Some(Task::batch([task, app.finish_dispatch(cmd)]))
    }
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARCHIVE", "ETRANSMIT"],
    start_archive
));

/// ── Frame-budget HUD (Phase 5.3) ───────────────────────────────
/// Toggle the per-rebuild wire-tessellation readout overlay.
fn start_perf(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.status_ui.perf_hud = !app.status_ui.perf_hud;
    crate::perf::set_ui_enabled(app.status_ui.perf_hud);
    app.command_line.push_info(
        crate::t!(if app.status_ui.perf_hud {
            "PERF panel on — tracing render and interaction costs"
        } else {
            "PERF panel off"
        })
        .as_ref(),
    );
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PERF"],
    start_perf
));

fn start_saveas_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(app.save_as_from_command_line(i, cmd["SAVEAS ".len()..].trim()))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SAVEAS ",
    start: start_saveas_args,
});

fn start_dxfout_objects(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    Some(app.dxfout_objects(i, command_text["_DXFOUTOBJECTS ".len()..].trim()))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_DXFOUTOBJECTS ",
    start: start_dxfout_objects,
});

fn start_package_answered(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    #[cfg(not(target_arch = "wasm32"))]
    app.package_answered(i, command_text["_PACKAGE ".len()..].trim());
    #[cfg(target_arch = "wasm32")]
    let _ = (app, command_text, i);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_PACKAGE ",
    start: start_package_answered,
});

fn start_dxfout_write(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(app.dxfout_write(i, command_text["_DXFOUTWRITE ".len()..].trim()))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (command_text, i);
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_DXFOUTWRITE ",
    start: start_dxfout_write,
});

/// Whether `word` is an option of UNDO, as typed after it.
pub(in crate::app) fn is_undo_option(word: &str) -> bool {
    matches!(
        word.trim_start_matches('_').to_ascii_uppercase().as_str(),
        "BE" | "BEGIN" | "E" | "END" | "M" | "MARK" | "B" | "BACK"
    )
}

/// UNDO <n> — step back n operations at once; bare UNDO / U is one step.
/// UNDO Begin / End make the commands between them one step; UNDO Mark
/// leaves a mark that UNDO Back returns to.
fn start_undo_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let arg = command_text["UNDO ".len()..].trim().trim_start_matches('_');
    if let Ok(steps) = arg.parse::<usize>() {
        return Some(match steps {
            0 => Task::none(),
            n => app.update(Message::History(HistoryMsg::UndoMany(n))),
        });
    }
    match arg.to_ascii_uppercase().as_str() {
        "BE" | "BEGIN" => app.begin_undo_group(i),
        "E" | "END" => {
            if !app.end_undo_group(i) {
                app.command_line
                    .push_info(crate::t!("UNDO End: no undo group is open.").as_ref());
            }
        }
        "M" | "MARK" => app.push_undo_mark(i, crate::app::history::UNDO_MARK_LABEL),
        "B" | "BACK" => {
            if !app.undo_to_mark() {
                app.command_line
                    .push_error(crate::t!("UNDO Back: there is no mark, nothing was undone.").as_ref());
            }
        }
        _ => app
            .command_line
            .push_error(crate::t!("Usage: UNDO [number of steps/BEgin/End/Mark/Back]").as_ref()),
    }
    Some(Task::none())
}

#[cfg(test)]
mod undo_option_tests {
    use super::*;

    fn circles(app: &OpenCADStudio) -> usize {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Circle(_)))
            .count()
    }

    fn run(app: &mut OpenCADStudio, lines: &[&str]) {
        if app.tabs[app.active_tab].is_start {
            app.automation_op(r#"{"op":"new"}"#);
        }
        for line in lines {
            let _ = app.run_command_line(line);
            app.finish_all_pending_history();
        }
    }

    #[test]
    fn what_undo_begin_and_end_enclose_is_one_step() {
        let mut app = OpenCADStudio::new_for_test();
        run(
            &mut app,
            &[
                "CIRCLE 0,0 5",
                "UNDO _BE",
                "CIRCLE 20,0 5",
                "CIRCLE 40,0 5",
                "UNDO End",
            ],
        );
        assert_eq!(circles(&app), 3);
        run(&mut app, &["U"]);
        assert_eq!(circles(&app), 1, "U takes back the whole group");
        app.redo_active_tab();
        assert_eq!(circles(&app), 3, "and REDO brings it back");
        run(&mut app, &["CIRCLE 60,0 5", "U"]);
        assert_eq!(circles(&app), 3, "a command after End is its own step");
    }

    #[test]
    fn undo_back_returns_to_the_mark() {
        let mut app = OpenCADStudio::new_for_test();
        run(
            &mut app,
            &["CIRCLE 0,0 5", "UNDO M", "CIRCLE 20,0 5", "CIRCLE 40,0 5", "UNDO B"],
        );
        assert_eq!(circles(&app), 1);
        let errors = app.command_line.error_revision;
        run(&mut app, &["UNDO Back"]);
        assert_eq!(circles(&app), 1, "with no mark left nothing is undone");
        assert_ne!(app.command_line.error_revision, errors, "and UNDO says so");
    }
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "UNDO ",
    start: start_undo_args,
});

fn start_multiple_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let name = cmd["MULTIPLE ".len()..].trim().to_string();
    if name.is_empty() || name.eq_ignore_ascii_case("MULTIPLE") {
        return Some(Task::none());
    }
    app.tabs[i].multiple_cmd = Some(name.clone());
    Some(app.dispatch_command(&name))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "MULTIPLE ",
    start: start_multiple_args,
});

fn start_background_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let args = cmd.split_whitespace().skip(1).collect::<Vec<_>>();
    let is_paper = app.tabs[i].scene.session.current_layout != "Model";
    let first_arg = args.first().map(|s| s.to_uppercase()).unwrap_or_default();
    if first_arg == "THEME" || first_arg == "AUTO" {
        app.theme.model_space.mode = crate::app::config::ModelSpaceMode::MatchTheme;
        app.sync_model_space_theme(true);
        app.persist_settings_if_changed();
        app.command_line.push_output(
            crate::t!("Model space background set to Match Theme.").as_ref(),
        );
    } else if first_arg == "CLASSIC" {
        app.theme.model_space.mode = crate::app::config::ModelSpaceMode::ClassicDark;
        app.sync_model_space_theme(true);
        app.persist_settings_if_changed();
        app.command_line.push_output(
            crate::t!("Model space background set to Classic CAD Dark.").as_ref(),
        );
    } else if first_arg == "DEFAULT" || first_arg == "RESET" {
        if is_paper {
            app.theme.model_space.custom_paper_bg = None;
            app.theme.paper_bg_input.clear();
        } else {
            app.theme.model_space.mode = crate::app::config::ModelSpaceMode::MatchTheme;
            app.theme.model_space.custom_bg = None;
            app.theme.model_bg_input.clear();
        }
        app.sync_model_space_theme(true);
        app.persist_settings_if_changed();
        app.command_line
            .push_output(crate::t!("Background reset to default.").as_ref());
    } else if first_arg == "DESK" {
        let sub_args = &args[1..];
        let sub_first = sub_args
            .first()
            .map(|s| s.to_uppercase())
            .unwrap_or_default();
        if sub_first == "DEFAULT" || sub_first == "RESET" {
            app.theme.model_space.custom_desk_bg = None;
            app.sync_model_space_theme(false);
            app.persist_settings_if_changed();
            app.command_line.push_output(
                crate::t!("Paper desk surround background reset to default.").as_ref(),
            );
        } else if let Some(rgba) = parse_background_color(sub_args) {
            let [r, g, b, _] = rgba;
            let rgb = [
                (r * 255.0).round() as u8,
                (g * 255.0).round() as u8,
                (b * 255.0).round() as u8,
            ];
            app.theme.model_space.custom_desk_bg = Some(rgb);
            app.sync_model_space_theme(false);
            app.persist_settings_if_changed();
            app.command_line.push_output(
                crate::tf!(
                    "Desk surround background: rgb({}, {}, {})",
                    rgb[0],
                    rgb[1],
                    rgb[2]
                )
                .as_ref(),
            );
        } else {
            app.command_line.push_error(
                crate::t!("Usage: BACKGROUND DESK <r> <g> <b> | DEFAULT").as_ref(),
            );
        }
    } else if let Some(rgba) = parse_background_color(&args) {
        let [r, g, b, _] = rgba;
        let rgb = [
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8,
        ];
        if is_paper {
            app.theme.model_space.custom_paper_bg = Some(rgb);
            app.theme.paper_bg_input = crate::app::config::rgb_to_hex(rgb);
        } else {
            app.theme.model_space.mode = crate::app::config::ModelSpaceMode::Custom;
            app.theme.model_space.custom_bg = Some(rgb);
            app.theme.model_bg_input = crate::app::config::rgb_to_hex(rgb);
        }
        app.sync_model_space_theme(true);
        app.persist_settings_if_changed();
        app.command_line.push_output(
            crate::tf!("Background: rgb({}, {}, {})", rgb[0], rgb[1], rgb[2]).as_ref(),
        );
    } else {
        app.command_line.push_error(
            crate::t!("Usage: BACKGROUND <r> <g> <b> (0–255) | THEME|CLASSIC|DEFAULT|DESK|BLACK|DARKGRAY|GRAY|LIGHTGRAY|WHITE").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BACKGROUND ",
    start: start_background_args,
});

fn start_open_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = cmd["OPEN ".len()..].trim().trim_matches('"');
    if path.is_empty() {
        return Some(Task::none());
    }
    Some(app.open_from_command_line(std::path::PathBuf::from(path)))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "OPEN ",
    start: start_open_args,
});

fn start_script_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = cmd.split_once(' ').map(|(_, r)| r.trim().to_string());
    match path {
        Some(p) if !p.is_empty() => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let clean_path = p.trim().trim_matches(|c| c == '"' || c == '\'');
                match std::fs::read(clean_path) {
                    Ok(bytes) => {
                        let text = crate::app::mtext_editor::import_text::decode_utf8_or_ansi(&bytes);
                        return Some(app.run_script(clean_path, &text));
                    }
                    Err(e) => {
                        app.command_line.push_error(
                            crate::tf!("SCRIPT: cannot read {clean_path}: {e}")
                                .as_ref(),
                        );
                    }
                }
            }
            // Web: nothing is behind a typed path — pick the
            // script through the browser and read its bytes at
            // pick time (the `pick_and_load_web` pattern); the
            // picked text is fed to the same runner.
            #[cfg(target_arch = "wasm32")]
            {
                let _ = &p;
                return Some(Task::perform(
                    crate::io::pick_script_web(),
                    |v0| Message::Script(ScriptMsg::FilePicked(v0)),
                ));
            }
        }
        _ => {
            app.command_line
                .push_error(crate::t!("Usage: SCRIPT <path to .scr file>").as_ref());
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SCRIPT ",
    start: start_script_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SCR ",
    start: start_script_args,
});

/// With FILEDIA 0, or while a script runs, OPEN and SAVEAS ask on
/// the command line instead of showing a file dialog.
fn start_open(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    if app.file_name_on_command_line() {
        app.ask_drawing_to_open();
    } else {
        return Some(Task::done(Message::FileOpen(FileOpenMsg::OpenFile)));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OPEN"],
    start_open
));

/// SAVEALL — write every open drawing that already has a file path.
/// Tabs without a path (never saved) are skipped with a note.
fn start_saveall(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    if app.lifecycle.read_only {
        app.command_line.push_error(
            crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
        );
        return Some(Task::none());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut saved = 0usize;
        let mut skipped = 0usize;
        for t in 0..app.tabs.len() {
            if app.tabs[t].is_start || app.tabs[t].block_test.is_some() {
                continue;
            }
            if let Some(path) = app.tabs[t].current_path.clone() {
                if app.file_jobs.active_save_jobs.contains_key(&app.tabs[t].id) {
                    app.command_line.push_info(
                        crate::tf!(
                            "SAVEALL: {} already has a save running",
                            path.display()
                        )
                        .as_ref(),
                    );
                    skipped += 1;
                    continue;
                }
                match app.save_tab_synchronously_protected(t, path.clone(), false) {
                    Ok(()) => {
                        saved += 1;
                    }
                    Err(e) => app.command_line.push_error(
                        crate::tf!("SAVEALL: {} failed: {e}", path.display()).as_ref(),
                    ),
                }
            } else {
                skipped += 1;
            }
        }
        app.command_line.push_output(
            crate::tf!(
                "SAVEALL: saved {saved} drawing(s){}.",
                if skipped > 0 {
                    crate::tf!("; {skipped} need SAVEAS (no file path yet)")
                        .into_owned()
                } else {
                    String::new()
                }
            )
            .as_ref(),
        );
    }
    #[cfg(target_arch = "wasm32")]
    {
        // Web: every dirty saved tab is serialized and downloaded
        // in one pass — see `saveall_web` for the flow.
        return Some(app.saveall_web());
    }
    #[cfg(not(target_arch = "wasm32"))]
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SAVEALL"],
    start_saveall
));

fn start_saveas(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.file_name_on_command_line() {
        if app.lifecycle.read_only {
            app.command_line.push_error(
                crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
            );
            return Some(Task::none());
        }
        let doc = &app.tabs[i].scene.session.document;
        let is_dxf = crate::io::source_is_dxf(app.tabs[i].current_path.as_deref(), doc);
        let format = if is_dxf {
            "DXF".to_string()
        } else {
            let name = crate::io::format_for_version(doc.version, false);
            name.trim_start_matches("DWG ").to_string()
        };
        let path = app.tabs[i]
            .current_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{}.dwg", app.tabs[i].tab_title));
        let flow = saveas_flow(format, path);
        let c = crate::command::ScriptPromptCommand::new("SAVEAS", flow);
        app.command_line.push_info(&c.prompt());
        app.command_line.set_step_options(c.options());
        app.tabs[i].active_cmd = Some(Box::new(c));
    } else {
        return Some(Task::done(Message::Save(SaveMsg::As)));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SAVEAS"],
    start_saveas
));

/// MULTIPLE — repeat the next command until it is cancelled.
fn start_multiple(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    let c = crate::command::ValuePromptCommand::new(
        "MULTIPLE",
        "Enter command name to repeat:",
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MULTIPLE"],
    start_multiple
));

/// Visual-style commands. OCS renders either a wireframe or a shaded
/// view; the named styles map onto the closest of the two and the
/// chosen style is reported so the mapping is explicit. (`SOLID` is
/// intentionally NOT a visual-style verb — it is the 2D filled-polygon
/// draw command; the shaded ribbon button drives `SetWireframe`.)
/// One interactive picker behind every verb that asks for a style,
/// offering exactly what the render-mode widget offers. (#621)
/// VISUALSTYLES opens the manager; VS, VSCURRENT and SHADEMODE ask
/// for a style at the command line.
fn start_visualstyles(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.dialogs.visual_styles_crease = Some(app.theme.model_space.edge_smooth.to_string());
    app.active_modal = Some(crate::app::ModalKind::VisualStyles);
    app.modal_frame.modal_resize = iced::Vector::ZERO;
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VISUALSTYLES"],
    start_visualstyles
));

/// The close runs as its own message: this arm may be reached from
/// inside the prompt's own command step, which still indexes the tab.
fn start_close_no(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].dirty = false;
    Some(Task::done(Message::Tab(TabMsg::Close(app.tabs[i].id))))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CLOSE NO"],
    start_close_no
));

fn start_exit_no(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    if let Some(d) = app.first_unsaved_drawing() {
        app.tabs[d].dirty = false;
    }
    Some(app.exit_from_command_line())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXIT NO"],
    start_exit_no
));

fn start_exit_yes(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(match app.first_unsaved_drawing() {
        Some(d) => app.save_then(d, true),
        None => app.exit_from_command_line(),
    })
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXIT YES"],
    start_exit_yes
));

/// LAYERS opens the Layer Manager pallet (its close button or
/// the toggle message close it).
fn start_layers(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.open_layers_pallet();
    // Already in a window of its own, perhaps behind the main one.
    if let Some(raise) = app.raise_pallet_window(crate::ui::dock::PanelId::Layers) {
        return Some(Task::batch([raise, app.finish_dispatch(cmd)]));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYERS"],
    start_layers
));

/// SCRIPT <path> — run a command script: each non-comment
/// line is fed through the same command path the `--script` startup
/// flag uses. Blank rows submit Enter to the active command.
fn start_script(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    #[cfg(not(target_arch = "wasm32"))]
    if !app.lifecycle.headless {
        return Some(Task::perform(
            async move {
                crate::sys::file_dialog()
                    .add_filter("Script files (*.scr)", &["scr"])
                    .pick_file()
                    .await
                    .map(|h| crate::sys::handle_path(&h))
            },
            |path| match path {
                Some(p) => Message::Command(format!("SCRIPT \"{}\"", p.display())),
                None => Message::Noop,
            },
        ));
    }
    use crate::command::FreeTextValuePromptCommand;
    let c = FreeTextValuePromptCommand::new("SCRIPT", "SCRIPT  path to the .scr file:");
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SCRIPT", "SCR"],
    start_script
));

fn start_new(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.start_page.start_templates = None;
    // No template anywhere (a fresh profile): start a blank drawing, as
    // QNEW does, instead of a picker over an empty folder (#5066).
    #[cfg(not(target_arch = "wasm32"))]
    if app.template_folder_files().is_empty() {
        return Some(app.update(Message::Tab(TabMsg::New)));
    }
    let template_dir = app.template_dir();
    Some(Task::perform(
        async move {
            let dialog = crate::sys::file_dialog();
            let dialog = match template_dir {
                Some(dir) => dialog.set_directory(dir),
                None => dialog,
            };
            dialog
                .set_title(crate::t!("Select Template").as_ref())
                .add_filter(
                    crate::t!("Drawing Template (*.dwt)").as_ref(),
                    &["dwt", "DWT", "dwg", "DWG", "dxf", "DXF"],
                )
                .pick_file()
                .await
                .map(|handle| crate::sys::handle_path(&handle))
        },
        |v0| Message::DocumentFile(DocumentFileMsg::NewFromTemplate(v0)),
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["NEW"],
    start_new
));

/// ── Background color ───────────────────────────────────────────
/// Usage:  BACKGROUND <r> <g> <b>      (0–255 each)
/// BACKGROUND DEFAULT|BLACK|DARKGRAY|GRAY|LIGHTGRAY|WHITE  (preset)
/// BACKGROUND DEFAULT          (restore the app default, rgb 33,40,48)
/// The chosen colour is also stored as the persisted default
/// (`default_bg_color` / `default_paper_bg_color`) so it survives
/// restarts and applies to new drawings (#188).
/// Bare BACKGROUND enters an interactive prompt for the colour, so
/// the command works both as a one-shot (`BACKGROUND BLACK`) and as a
/// type-then-choose flow (`BACKGROUND` ⏎, then `BLACK`). The prompt
/// delegates back to the inline handler below via `Dispatch`.
fn start_background(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new(
        "BACKGROUND",
        "BACKGROUND  colour [Theme/Classic/Default/Black/DarkGray/Gray/LightGray/White] or R G B (0–255):",
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BACKGROUND"],
    start_background
));

fn start_close(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.tabs[i].dirty
        && !app.tabs[i].is_start
        && app.file_name_on_command_line()
    {
        let name = app.drawing_file_name(i);
        let prompt = crate::t!(
            "CLOSE  Save changes to %{name}? [Yes/No] <Yes>:",
            name = name
        );
        app.ask_save_changes("CLOSE", prompt.into_owned());
        return Some(app.finish_dispatch(cmd));
    }
    Some(match app.tabs.get(app.active_tab) {
        Some(tab) => Task::done(Message::Tab(TabMsg::Close(tab.id))),
        None => Task::none(),
    })
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CLOSE"],
    start_close
));

/// CLOSEALL closes every open drawing, asking about each unsaved one
/// as the tab bar's Close All does (#4970).
fn start_closeall(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::DocTab(crate::ui::messages::DocTabMsg::CloseAll)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CLOSEALL"],
    start_closeall
));

/// With FILEDIA 0 or in a script, each unsaved drawing is asked
/// about on the command line, so a script can end the program.
fn start_exit(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    if cfg!(not(target_arch = "wasm32")) && app.file_prompts_on_command_line() {
        return Some(app.exit_from_command_line());
    }
    // Funnel through the OS close path so the unsaved-changes
    // dialog runs before `iced::exit()`. Falls back to a hard
    // exit if there's no main window registered yet.
    if let Some(id) = app.windows.main_window {
        return Some(Task::done(Message::Window(WindowMsg::CloseRequested(id))));
    }
    Some(app.exit_app())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXIT", "QUIT"],
    start_exit
));

/// QNEW starts from the default template (Options > Files); NEW
/// asks which template to start from (#1635).
fn start_qnew(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.update(Message::Tab(TabMsg::New)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QNEW"],
    start_qnew
));

/// RECOVER opens a drawing in recovery mode at once, also one that would open
/// normally. Its references are read that way whenever they are damaged, so
/// RECOVERALL is the same with its own prompt (#6440).
fn start_recover(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let all = command_text.trim().eq_ignore_ascii_case("RECOVERALL");
    // The browser's picker hands over the bytes: a damaged file is offered
    // for recovery there.
    if cfg!(target_arch = "wasm32") {
        return Some(Task::done(Message::FileOpen(FileOpenMsg::OpenFile)));
    }
    #[cfg(not(target_arch = "wasm32"))]
    if !app.file_name_on_command_line() {
        let command = if all { "RECOVERALL" } else { "RECOVER" };
        return Some(Task::perform(crate::io::pick_open_path(), move |picked| match picked {
            Some((path, _)) => Message::Command(format!("{command} \"{}\"", path.display())),
            None => Message::Noop,
        }));
    }
    use crate::command::FreeTextValuePromptCommand;
    let c = if all {
        FreeTextValuePromptCommand::new("RECOVERALL", "RECOVERALL  Enter name of drawing to recover with its references:")
    } else {
        FreeTextValuePromptCommand::new("RECOVER", "RECOVER  Enter name of drawing to recover:")
    };
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RECOVER", "RECOVERALL"],
    start_recover
));
inventory::submit!(crate::command::CommandRegistration { names: &["RECOVER", "RECOVERALL"] });

fn start_recover_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let path = command_text.split_once(' ').map_or("", |(_, path)| path.trim().trim_matches('"'));
    if path.is_empty() {
        return Some(Task::none());
    }
    let path = std::path::PathBuf::from(path);
    #[cfg(not(target_arch = "wasm32"))]
    {
        if app.tab_showing(&path).is_some() {
            app.command_line.push_error(
                crate::tf!("RECOVER: close the drawing first: {}", path.display()).as_ref(),
            );
            app.stop_script_after_failed_open();
            return Some(Task::none());
        }
        app.file_jobs.recover = Some(path.clone());
    }
    Some(app.open_from_command_line(path))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "RECOVER ",
    start: start_recover_args,
});
inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "RECOVERALL ",
    start: start_recover_args,
});

/// WHOHAS: who has a drawing open, from the `.dwl` file beside it (#6439).
fn start_whohas(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    #[cfg(not(target_arch = "wasm32"))]
    if !app.file_name_on_command_line() {
        return Some(Task::perform(crate::io::pick_open_path(), |picked| match picked {
            Some((path, _)) => Message::Command(format!("WHOHAS \"{}\"", path.display())),
            None => Message::Noop,
        }));
    }
    let c = crate::command::FreeTextValuePromptCommand::new("WHOHAS", "WHOHAS  Enter name of drawing to look up:");
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["WHOHAS"], start_whohas));
inventory::submit!(crate::command::CommandRegistration { names: &["WHOHAS"] });

fn start_whohas_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = std::path::PathBuf::from(command_text["WHOHAS ".len()..].trim().trim_matches('"'));
        let name = path.display();
        if path.as_os_str().is_empty() {
            return Some(Task::none());
        }
        if !path.is_file() {
            app.command_line.push_error(crate::tf!("WHOHAS: file not found: {name}").as_ref());
        } else if let Some(owner) = crate::io::edit_lock::DrawingOwner::of(&path) {
            app.command_line.push_output(
                crate::tf!(
                    "{name}: user {}, computer {}, opened {}",
                    owner.user,
                    owner.machine,
                    owner.since
                )
                .as_ref(),
            );
        } else {
            app.command_line.push_output(crate::tf!("Nobody has {name} open.").as_ref());
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = app;
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WHOHAS ",
    start: start_whohas_args,
});

/// DRAWINGRECOVERY: the recovery copies sessions that ended left behind,
/// to open or delete each (#5064).
fn start_drawing_recovery(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_drawing_recovery();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DRAWINGRECOVERY"],
    start_drawing_recovery
));
inventory::submit!(crate::command::CommandRegistration { names: &["DRAWINGRECOVERY"] });

fn start_save(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    // A drawing without a file is a Save As, which asks for the name.
    if app.lifecycle.headless && app.tabs[i].current_path.is_none() {
        return start_saveas(app, "SAVEAS", i);
    }
    Some(Task::done(Message::Save(SaveMsg::File)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SAVE", "QSAVE"],
    start_save
));

/// UNDO, REDO and CLEAR act at once instead of posting a message for later:
/// the next command of the same line or script works on their result, and the
/// answer to an automation request describes it.
fn start_undo(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.update(Message::History(HistoryMsg::Undo)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UNDO"],
    start_undo
));

fn start_redo(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.update(Message::History(HistoryMsg::Redo)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REDO"],
    start_redo
));

fn start_clear(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.update(Message::DocumentFile(DocumentFileMsg::ClearScene)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CLEAR", "CLR"],
    start_clear
));

/// CLOSE — close the active drawing tab (with the unsaved-changes
/// prompt the tab-close handler already runs).
/// Unsaved changes are asked about on the command line where a
/// script can answer (FILEDIA 0 or a running script).
fn start_close_yes(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    Some(app.save_then(i, false))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CLOSE YES"],
    start_close_yes
));

/// ORTHO toggles the orthogonal cursor constraint — the standard
/// drafting aid, the same state the status-bar pill drives. Camera
/// projection is a separate concern: PARALLEL / PERSP, driven by the
/// Projection ribbon group.
fn start_ortho(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleOrtho)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ORTHO"],
    start_ortho
));

fn start_parallel(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::RenderMenu(RenderMenuMsg::SetProjection(true))))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PARALLEL"],
    start_parallel
));

fn start_persp(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::RenderMenu(RenderMenuMsg::SetProjection(false))))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PERSP"],
    start_persp
));

/// A style by name: `VSCURRENT FLAT`, and what the picker dispatches.
fn start_vscurrent_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::view::visual_style;
    let style = cmd.split_whitespace().nth(1).unwrap_or("");
    let Some(mode) = visual_style::mode_for_keyword(style) else {
        app.command_line
            .push_error(crate::t!(visual_style::keyword_prompt()).as_ref());
        return Some(Task::none());
    };
    let label = crate::t!(visual_style::label_for(mode));
    app.command_line
        .push_output(crate::tf!("Visual style: {label}.").as_ref());
    Some(Task::done(Message::RenderMenu(RenderMenuMsg::SetRenderMode(mode))))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VSCURRENT ",
    start: start_vscurrent_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SHADEMODE ",
    start: start_vscurrent_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VS ",
    start: start_vscurrent_args,
});

#[cfg(test)]
mod tests {
    use crate::app::{Message, OpenCADStudio};

    fn fresh_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A batch script walks a drawing: OPEN by path (the next rows wait for
    /// the load), SAVEAS a version, CLOSE answering its save question.
    #[test]
    fn batch_script_opens_saves_and_closes() {
        let dir = std::env::temp_dir().join(format!("ocs-batch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a 1.dxf");
        let doc = document::Document::new();
        std::fs::write(
            &a,
            crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap(),
        )
        .unwrap();
        let out = dir.join("out file.dwg");
        let _ = std::fs::remove_file(&out);
        let mut app = OpenCADStudio::new_for_test();
        app.scripts.script_queue.extend([
            format!("OPEN \"{}\"", a.display()),
            "CIRCLE 0,0 5".to_string(),
            format!("SAVEAS 2013 \"{}\"", out.display()),
            "CIRCLE 1,1 2".to_string(),
            "CLOSE".to_string(),
            "Y".to_string(),
        ]);
        let t = app.update(Message::Script(crate::ui::messages::ScriptMsg::Pump));
        app.drive_headless_task(t).unwrap();
        assert!(out.is_file());
        assert!(app
            .tabs
            .iter()
            .all(|t| t.current_path.as_deref() != Some(out.as_path())));
        let back = crate::io::load_file(&out).unwrap();
        assert_eq!(back.entities().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The rows after an OPEN that failed must not run in the drawing that is
    /// open instead (#6452): a missing file, and a damaged one.
    #[test]
    fn a_script_stops_at_an_open_that_fails() {
        let dir = std::env::temp_dir().join(format!("ocs-batch-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.dwg");
        let bad = dir.join("bad.dwg");
        let mut doc = document::Document::new();
        for n in 0..20 {
            let line = document::entities::Line::from_coords(f64::from(n), 0.0, 0.0, 5.0, 9.0, 0.0);
            doc.add_entity(document::EntityType::Line(line)).unwrap();
        }
        let bytes = crate::io::save_to_bytes(&doc, "dwg", doc.version).unwrap();
        std::fs::write(&good, &bytes).unwrap();
        // Cut off in the middle.
        std::fs::write(&bad, &bytes[..bytes.len() / 2]).unwrap();
        for failing in [dir.join("missing.dwg"), bad] {
            let out = dir.join("result.dxf");
            let script = format!(
                "OPEN \"{}\"\nOPEN \"{}\"\nERASE ALL\n\nQSAVE\nSAVEAS \"{}\"\n",
                good.display(),
                failing.display(),
                out.display()
            );
            let mut app = OpenCADStudio::new_for_test();
            app.lifecycle.headless = true;
            assert_eq!(app.run_batch(&script, &[]), 1, "{}", failing.display());
            assert!(!out.exists(), "{}", failing.display());
            assert_eq!(std::fs::read(&good).unwrap(), bytes);
            assert!(app.file_jobs.opening.is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// RECOVER opens a sound drawing too, without calling it repaired.
    #[test]
    fn recover_opens_a_sound_drawing_as_it_is() {
        let dir = std::env::temp_dir().join(format!("ocs-recover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Sound one.dwg");
        let mut doc = document::Document::new();
        let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 5.0, 9.0, 0.0);
        doc.add_entity(document::EntityType::Line(line)).unwrap();
        std::fs::write(&path, crate::io::save_to_bytes(&doc, "dwg", doc.version).unwrap()).unwrap();
        for command in ["RECOVER", "RECOVERALL"] {
            let mut app = OpenCADStudio::new_for_test();
            app.lifecycle.headless = true;
            assert_eq!(app.run_batch(&format!("{command}\n{}\n", path.display()), &[]), 0);
            assert_eq!(kinds(&app), ["line"], "{command}");
            assert!(!app.tabs[app.active_tab].recovery_save_as_required);
            assert!(app.file_jobs.recover.is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The entity types of the drawing, in order.
    fn kinds(app: &OpenCADStudio) -> Vec<&'static str> {
        let document = &app.tabs[app.active_tab].scene.session.document;
        document
            .entities()
            .map(|entity| match entity {
                document::EntityType::Line(_) => "line",
                document::EntityType::Circle(_) => "circle",
                _ => "other",
            })
            .collect()
    }

    /// The rows one after another, with their tasks run only at the end, as
    /// the lines of one pasted or automated command text are.
    fn run_rows(app: &mut OpenCADStudio, rows: &[&str]) {
        let tasks: Vec<_> = rows.iter().map(|row| app.run_command_line(row)).collect();
        for task in tasks {
            app.drive_headless_task(task).unwrap();
        }
    }

    /// UNDO takes back the command before it, not the one after it.
    #[test]
    fn undo_and_redo_act_before_the_next_command() {
        for undo in ["UNDO", "U", "UNDO 1"] {
            let mut app = fresh_app();
            run_rows(&mut app, &["LINE 0,0 9,9 ", undo, "CIRCLE 5,5 1"]);
            assert_eq!(kinds(&app), ["circle"], "{undo}");
        }
        let mut app = fresh_app();
        run_rows(&mut app, &["LINE 0,0 9,9 ", "UNDO", "REDO", "CIRCLE 5,5 1"]);
        assert_eq!(kinds(&app), ["line", "circle"]);
    }

    /// UNDO with a number takes back that many steps, no more: the bare verb
    /// is not run first.
    #[test]
    fn undo_takes_back_as_many_steps_as_asked() {
        let mut app = fresh_app();
        let line = "LINE 0,0 9,9 ";
        run_rows(&mut app, &[line, line, line, line, "UNDO 2"]);
        assert_eq!(kinds(&app), ["line", "line"]);
        run_rows(&mut app, &["UNDO 1"]);
        assert_eq!(kinds(&app), ["line"]);
    }

    /// MSPACE and PSPACE switch before the next command draws.
    #[test]
    fn a_space_command_acts_before_the_next_command() {
        let mut app = fresh_app();
        run_rows(&mut app, &["LAYOUT S Layout1", "MVIEW 1,1 100,100"]);
        let circle_in_model = |app: &OpenCADStudio| {
            let scene = &app.tabs[app.active_tab].scene;
            let circle = scene
                .session
                .document
                .entities()
                .filter(|entity| matches!(entity, document::EntityType::Circle(_)))
                .last()
                .expect("a circle");
            circle.common().owner_handle == scene.model_space_block_handle()
        };
        run_rows(&mut app, &["MSPACE CIRCLE 0,0 5"]);
        assert!(circle_in_model(&app), "through the viewport");
        run_rows(&mut app, &["PSPACE CIRCLE 0,0 5"]);
        assert!(!circle_in_model(&app), "on the sheet");
    }

    /// NEW and QNEW: the next command draws in the new drawing, and the
    /// answer to the request names it.
    #[test]
    fn what_follows_a_new_drawing_is_drawn_in_it() {
        for new in ["NEW", "QNEW"] {
            let mut app = fresh_app();
            run_rows(&mut app, &["LINE 0,0 9,9 "]);
            let first = app.active_tab;
            run_rows(&mut app, &[&format!("{new} CIRCLE 5,5 1")]);
            assert_ne!(app.active_tab, first, "{new}");
            assert_eq!(kinds(&app), ["circle"], "{new}");
        }
        let mut app = fresh_app();
        let state = app.control_state();
        let (reply, task) = app.control_request(serde_json::json!({
            "protocol": 1,
            "op": "run",
            "cmd": "QNEW",
            "client_id": "test",
            "request_id": "qnew",
            "document_id": state["document_id"],
            "revision": state["revision"],
        }));
        app.drive_headless_task(task).unwrap();
        assert_ne!(reply["state"]["document_id"], state["document_id"]);
        assert_eq!(
            reply["state"]["document_id"],
            app.control_state()["document_id"]
        );
    }

    /// CLEAR empties the drawing before the next command draws in it.
    #[test]
    fn clear_acts_before_the_next_command() {
        let mut app = fresh_app();
        run_rows(&mut app, &["LINE 0,0 9,9 ", "CLEAR", "CIRCLE 5,5 1"]);
        assert_eq!(kinds(&app), ["circle"]);
    }

    /// The answer to an automation request that runs UNDO carries the
    /// revision after it: the next request built from it is not stale.
    #[test]
    fn the_answer_to_an_undo_request_describes_its_result() {
        let mut app = fresh_app();
        run_rows(&mut app, &["LINE 0,0 9,9 "]);
        for (n, cmd) in ["UNDO", "REDO", "UNDO 1", "CLEAR"].iter().enumerate() {
            let state = app.control_state();
            let (reply, task) = app.control_request(serde_json::json!({
                "protocol": 1,
                "op": "run",
                "cmd": cmd,
                "client_id": "test",
                "request_id": format!("undo-{n}"),
                "document_id": state["document_id"],
                "revision": state["revision"],
            }));
            app.drive_headless_task(task).unwrap();
            assert_eq!(reply["ok"], true, "{cmd}: {reply}");
            let now = app.control_state();
            assert_ne!(now["revision"], state["revision"], "{cmd}");
            assert_eq!(reply["state"]["revision"], now["revision"], "{cmd}");
        }
    }

    /// A headless batch run ends at EXIT: the Yes answer saves the changed
    /// drawing, and the rows after EXIT never run.
    #[test]
    fn batch_exit_saves_and_stops() {
        let dir = std::env::temp_dir().join(format!("ocs-batch-exit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.dxf");
        let doc = document::Document::new();
        std::fs::write(
            &a,
            crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap(),
        )
        .unwrap();
        let mut app = OpenCADStudio::new_for_test();
        let text = format!(
            "OPEN \"{}\"\nCIRCLE 0,0 5\nEXIT\nY\nCIRCLE 1,1 2\n",
            a.display()
        );
        assert_eq!(app.run_batch(&text, &[]), 0);
        assert!(app.lifecycle.exit_requested);
        assert_eq!(crate::io::load_file(&a).unwrap().entities().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multiline_script_draws_line() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let before_count = app.tabs[i].scene.session.document.entities().count();

        // Feed standard multi-line CAD script sequence
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("LINE".into())));
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "LINE command should be active"
        );

        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("0,0".into())));
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "LINE command should stay active after first point"
        );

        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("10,10".into())));
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("".into()))); // Enter to finish

        let after_count = app.tabs[i].scene.session.document.entities().count();
        assert_eq!(
            after_count,
            before_count + 1,
            "Line entity should have been created"
        );
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "LINE command should be finished"
        );
    }

    #[test]
    fn single_line_script_still_works() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let before_count = app.tabs[i].scene.session.document.entities().count();

        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("CIRCLE 5,5 2".into())));

        let after_count = app.tabs[i].scene.session.document.entities().count();
        assert_eq!(
            after_count,
            before_count + 1,
            "Circle entity should have been created"
        );
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "CIRCLE command should be finished"
        );
    }

    #[test]
    fn command_name_prefixes_are_stripped() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let before_count = app.tabs[i].scene.session.document.entities().count();

        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("_CIRCLE 10,10 3".into())));

        let after_count = app.tabs[i].scene.session.document.entities().count();
        assert_eq!(
            after_count,
            before_count + 1,
            "_CIRCLE should resolve to CIRCLE and create entity"
        );
    }

    #[test]
    fn script_scr_draws_all_entities() {
        let mut app = fresh_app();
        let i = app.active_tab;
        const SCRIPT: &str = r#"
_LINE
0,0
100,0
100,100
0,100
C

_LINE
0,0
100,100

_LINE
0,100
100,0

CIRCLE
50,50
35

CIRCLE 50,50 15

ZOOM EXTENTS
"#;
        for line in SCRIPT
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#') && !l.starts_with(';'))
        {
            let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line(line.to_string())));
        }
        // 4 square edges + 2 diagonal lines + 2 circles = 8 entities
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 8);
    }

    #[test]
    fn blank_line_repeats_last_command_when_idle() {
        let mut app = fresh_app();
        let i = app.active_tab;

        // Blank line before any command does nothing and does not panic
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("".into())));
        assert!(app.tabs[i].active_cmd.is_none());

        // 1. Draw a line
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("LINE".into())));
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("0,0".into())));
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("10,10".into())));
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("".into()))); // finishes LINE
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 1);
        assert!(app.tabs[i].active_cmd.is_none());

        // 2. Blank line when idle repeats LINE
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("".into())));
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "Blank line should repeat LINE"
        );
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("20,20".into())));
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("30,30".into())));
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("".into()))); // finishes second LINE
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 2);
        assert!(app.tabs[i].active_cmd.is_none());

        // 3. Single-line command repeat
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("CIRCLE 5,5 2".into())));
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 3);
        assert!(app.tabs[i].active_cmd.is_none());

        // Blank line repeats CIRCLE
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("".into())));
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "Blank line should repeat CIRCLE"
        );
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("15,15".into())));
        let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line("3".into())));
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 4);
        assert!(app.tabs[i].active_cmd.is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn transmittal_command_fixture(tag: &str) -> (std::path::PathBuf, OpenCADStudio) {
        let dir = std::env::temp_dir().join(format!(
            "ocs-transmit-command-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("root.dxf");
        let doc = document::Document::new();
        let bytes = crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap();
        std::fs::write(&source, bytes).unwrap();
        let mut app = fresh_app();
        app.tabs[app.active_tab].current_path = Some(source);
        (dir, app)
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_etransmit_writes_zip_with_saved_drawing_and_report() {
        let (dir, mut app) = transmittal_command_fixture("zip");
        let i = app.active_tab;
        let expected = std::fs::read(app.tabs[i].current_path.as_ref().unwrap()).unwrap();
        app.archive_native(i, "ETRANSMIT");

        let output = dir.join("root_transmit.zip");
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(output).unwrap())).unwrap();
        assert!(archive.len() >= 2);
        assert_eq!(archive.by_index(0).unwrap().name().unwrap(), "root.dxf");
        let mut drawing = Vec::new();
        std::io::Read::read_to_end(&mut archive.by_index(0).unwrap(), &mut drawing).unwrap();
        assert_eq!(drawing, expected);
        assert_eq!(
            archive
                .by_name(crate::io::transmit::REPORT_FILE)
                .unwrap()
                .name()
                .unwrap(),
            crate::io::transmit::REPORT_FILE
        );
        assert!(!dir.join("root_archive").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_etransmit_missing_dependencies_warn_without_failing_export() {
        let (dir, mut app) = transmittal_command_fixture("warnings");
        let i = app.active_tab;
        let source = app.tabs[i].current_path.clone().unwrap();
        let mut doc = document::Document::new();
        let mut style = document::tables::TextStyle::new("MissingFont");
        style.font_file = "missing-ocs-etransmit-font.shx".into();
        doc.text_styles.add(style).unwrap();
        std::fs::write(
            &source,
            crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap(),
        )
        .unwrap();
        let error_revision = app.command_line.error_revision;
        let last_error = app.command_line.last_error.clone();

        app.archive_native(i, "ETRANSMIT");

        let output = dir.join("root_transmit.zip");
        assert!(output.is_file(), "missing dependencies must not block the ZIP");
        assert_eq!(app.command_line.error_revision, error_revision);
        assert_eq!(app.command_line.last_error, last_error);
        let history = &app.command_line.history;
        assert!(history.iter().any(|notice| {
            notice.kind == crate::ui::command_line::EntryKind::Warning
                && notice.text.contains("missing-ocs-etransmit-font.shx")
        }));
        assert!(history.last().unwrap().text.contains("root_transmit.zip"));
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(output).unwrap())).unwrap();
        let mut report = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name(crate::io::transmit::REPORT_FILE).unwrap(),
            &mut report,
        )
        .unwrap();
        assert!(report.contains("missing-ocs-etransmit-font.shx"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A drawing with unsaved changes asks first: No packages the last
    /// saved copy and says so in the report, Yes saves the changes into the
    /// package (#5114).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_etransmit_asks_about_unsaved_changes() {
        use crate::ui::command_line::CommandLineMsg;
        let type_line = |app: &mut OpenCADStudio, text: &str| {
            let _ = app.update(Message::CommandInput(text.to_string()));
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        };
        let read = |path: &std::path::Path, name: &str| {
            let mut archive =
                zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(path).unwrap())).unwrap();
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut archive.by_name(name).unwrap(), &mut bytes).unwrap();
            bytes
        };
        let (dir, mut app) = transmittal_command_fixture("unsaved");
        let i = app.active_tab;
        let source = app.tabs[i].current_path.clone().unwrap();
        let saved = std::fs::read(&source).unwrap();
        let output = dir.join("root_transmit.zip");
        app.tabs[i].scene.add_entity(document::EntityType::Line(document::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 0.0, 0.0),
        )));
        app.tabs[i].dirty = true;

        let _ = app.dispatch_command("ETRANSMIT");
        assert!(!output.exists(), "nothing is written before the answer");
        type_line(&mut app, "N");
        assert_eq!(read(&output, "root.dxf"), saved, "the last saved copy");
        let report = read(&output, crate::io::transmit::REPORT_FILE);
        assert!(String::from_utf8_lossy(&report).contains("unsaved changes"));
        assert!(app.tabs[i].dirty, "the drawing keeps its unsaved changes");

        let _ = app.dispatch_command("ETRANSMIT");
        type_line(&mut app, "C");
        assert_eq!(read(&output, "root.dxf"), saved, "Cancel leaves the package");

        let _ = app.dispatch_command("ETRANSMIT");
        type_line(&mut app, "");
        assert!(!app.tabs[i].dirty, "Yes saved the drawing");
        // The package may rewrite a reference (a font found on this machine)
        // and so re-encode the drawing: compare what it holds, not its bytes.
        let lines = |bytes: &[u8]| {
            let text = String::from_utf8_lossy(bytes);
            let rows: Vec<&str> = text.lines().map(str::trim).collect();
            rows.windows(2).filter(|w| w[0] == "0" && w[1] == "LINE").count()
        };
        assert_eq!(lines(&saved), 0);
        assert_eq!(lines(&read(&output, "root.dxf")), 1, "the saved line is in the package");
        assert_eq!(lines(&std::fs::read(&source).unwrap()), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_archive_retains_folder_output() {
        let (dir, mut app) = transmittal_command_fixture("folder");
        let i = app.active_tab;
        app.archive_native(i, "ARCHIVE");

        let folder = dir.join("root_archive");
        assert!(folder.join("root.dxf").is_file());
        assert!(folder.join(crate::io::transmit::REPORT_FILE).is_file());
        assert!(!dir.join("root_transmit.zip").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_archive_folder_creates_nested_subfolders() {
        let folder = std::env::temp_dir().join(format!(
            "ocs-transmit-folder-layout-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let entries = vec![
            ("root.dwg".to_owned(), b"root".to_vec()),
            ("xref/nested.dwg".to_owned(), b"nested".to_vec()),
            ("Fonts/custom.shx".to_owned(), b"font".to_vec()),
        ];
        super::write_archive_folder(&folder, &entries).unwrap();
        assert_eq!(std::fs::read(folder.join("root.dwg")).unwrap(), b"root");
        assert_eq!(
            std::fs::read(folder.join("xref/nested.dwg")).unwrap(),
            b"nested"
        );
        assert_eq!(
            std::fs::read(folder.join("Fonts/custom.shx")).unwrap(),
            b"font"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}

/// A session without a window has nobody to answer a dialog: each command that
/// would open one asks on the command line, or says what it needs.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod no_window_tests {
    use super::*;

    fn session() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.lifecycle.headless = true;
        crate::sys::disable_file_dialogs();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// Runs `line` as an automation request and returns the reply.
    fn request(app: &mut OpenCADStudio, line: &str) -> serde_json::Value {
        let state = app.control_state();
        let id = format!("{line} {}", state["revision"]);
        // A line runs a command, or answers the one that waits.
        let op = if waiting_for(app).is_some() { "input" } else { "run" };
        app.automation_op(
            &serde_json::json!({
                "protocol": 1,
                "op": op,
                "cmd": line,
                "kind": "token",
                "text": line,
                "client_id": "test",
                "request_id": id,
                "document_id": state["document_id"],
                "revision": state["revision"],
            })
            .to_string(),
        )
    }

    fn waiting_for(app: &OpenCADStudio) -> Option<&'static str> {
        app.tabs[app.active_tab].active_cmd.as_ref().map(|cmd| cmd.name())
    }

    #[test]
    fn file_commands_ask_for_the_name_on_the_command_line() {
        for (line, name) in [
            ("OPEN", "OPEN"),
            ("SAVEAS", "SAVEAS"),
            ("QSAVE", "SAVEAS"),
            ("DXFOUT", "SAVEAS"),
            ("SCRIPT", "SCRIPT"),
        ] {
            let mut app = session();
            request(&mut app, line);
            assert_eq!(waiting_for(&app), Some(name), "{line}");
            assert!(app.active_modal.is_none(), "{line}");
        }
    }

    /// A command that only knows the picker ends at once and says why.
    #[test]
    fn a_command_with_only_a_picker_says_it_needs_a_path() {
        let mut app = session();
        let errors = app.command_line.error_revision;
        request(&mut app, "IMAGEATTACH");
        assert_eq!(app.command_line.error_revision, errors + 1);
    }

    #[test]
    fn closing_an_unsaved_drawing_asks_on_the_command_line() {
        let mut app = session();
        request(&mut app, "CIRCLE 0,0 5");
        let tabs = app.tabs.len();
        request(&mut app, "CLOSE");
        assert_eq!(app.tabs.len(), tabs);
        assert!(waiting_for(&app).is_some());
        assert!(app.active_modal.is_none());
        let drawing = app.tabs[app.active_tab].id;
        let reply = request(&mut app, "N");
        assert!(app.tabs.iter().all(|tab| tab.id != drawing), "{reply}");
    }

    #[test]
    fn closing_all_keeps_the_unsaved_drawings_and_says_so() {
        let mut app = session();
        request(&mut app, "CIRCLE 0,0 5");
        let errors = app.command_line.error_revision;
        request(&mut app, "CLOSEALL");
        assert_eq!(app.command_line.error_revision, errors + 1);
        assert!(app.active_modal.is_none());
        assert!(app.tabs.iter().any(|tab| tab.dirty));
    }

    /// EXIT is refused without a window, and the next request still runs.
    #[test]
    fn a_refused_command_does_not_leave_the_session_busy() {
        let mut app = session();
        let refused = request(&mut app, "EXIT");
        assert_eq!(refused["ok"], false, "{refused}");
        let next = request(&mut app, "CIRCLE 0,0 5");
        assert_eq!(next["ok"], true, "{next}");
    }
}
