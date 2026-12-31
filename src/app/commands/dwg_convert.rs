//! `DWGCONVERT`: many drawings saved in another DWG or DXF version in one
//! run (#6446). `-DWGCONVERT` asks the same on the command line, for scripts.
//!
//! The files are read and written one after another on a worker; each result
//! comes back as `_DWGCONVERTSTEP`, which starts the next one, so the window
//! stays usable and the run can be stopped between two files.

use super::*;
use crate::app::tool_form::{FormRead, FormValues, ToolForm};
use crate::command::{PromptAnswers, PromptFlow, PromptStep, ScriptPromptCommand};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogEvent, DialogRow, DialogValue, HorizontalAlign};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const VERSIONS: [&str; 7] = ["2018", "2013", "2010", "2007", "2004", "2000", "R14"];

/// Where a result goes.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) enum Target {
    /// In this folder, below it as the source lies below the folder picked.
    Folder(PathBuf),
    /// Beside the source, its name with this at the end.
    Suffix(String),
    /// Over the source, which is kept as `.bak`.
    Replace,
}

#[derive(Clone, Debug)]
struct Plan {
    version: document::DxfVersion,
    dxf: bool,
    target: Target,
    /// Write over results that are there already.
    overwrite: bool,
}

/// A drawing, and the folder it was found under.
#[derive(Clone, Debug, PartialEq)]
struct Source {
    file: PathBuf,
    root: PathBuf,
}

#[derive(Clone, Debug)]
enum Outcome {
    Converted { to: PathBuf, notes: Vec<String> },
    Skipped(String),
    Failed(String),
}

type Slot = Arc<Mutex<Option<Outcome>>>;

struct Run {
    plan: Plan,
    waiting: std::collections::VecDeque<Source>,
    /// The file the worker has, and where it puts the result.
    current: Option<(Source, Slot)>,
    total: usize,
    done: Vec<(Source, Outcome)>,
}

#[derive(Default)]
pub(in crate::app) struct ConvertState {
    listed: Vec<Source>,
    run: Option<Run>,
}

fn is_drawing(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ["dwg", "dxf", "dwt", "dws"].iter().any(|known| ext.eq_ignore_ascii_case(known)))
}

/// The drawings in `folder`, by name.
fn drawings_in(folder: &Path, subfolders: bool) -> Vec<Source> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(&next).into_iter().flatten().flatten() {
            let path = entry.path();
            // A link is not followed: it can lead back up.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && subfolders {
                folders.push(path);
            } else if !kind.is_dir() && is_drawing(&path) {
                found.push(Source { file: path, root: folder.to_path_buf() });
            }
        }
    }
    found.sort_by(|a, b| a.file.cmp(&b.file));
    found
}

fn result_path(source: &Source, plan: &Plan) -> PathBuf {
    let ext = if plan.dxf { "dxf" } else { "dwg" };
    // A template stays one.
    let kept = source.file.extension().filter(|own| !plan.dxf && !own.eq_ignore_ascii_case("dxf"));
    let ext = kept.map_or_else(|| ext.to_string(), |own| own.to_string_lossy().into_owned());
    let stem = source.file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    match &plan.target {
        Target::Folder(folder) => {
            let below = source.file.parent().and_then(|dir| dir.strip_prefix(&source.root).ok());
            folder.join(below.unwrap_or(Path::new(""))).join(format!("{stem}.{ext}"))
        }
        Target::Suffix(suffix) => source.file.with_file_name(format!("{stem}{suffix}.{ext}")),
        Target::Replace => source.file.with_extension(ext),
    }
}

fn convert(source: &Source, plan: &Plan) -> Outcome {
    let to = result_path(source, plan);
    let itself = to == source.file
        || std::fs::canonicalize(&to).is_ok_and(|to| std::fs::canonicalize(&source.file).is_ok_and(|from| from == to));
    if itself && plan.target != Target::Replace {
        return Outcome::Skipped(crate::t!("the result would replace the original").into_owned());
    }
    if to.exists() && !itself && !plan.overwrite {
        return Outcome::Skipped(crate::tf!("{} is there already", to.display()).into_owned());
    }
    crate::servers::allow_chosen(&source.file);
    let read = match crate::io::load_file_with_progress(&source.file, None) {
        Ok(read) => read,
        Err(error) => return Outcome::Failed(error),
    };
    let mut notes: Vec<String> = Vec::new();
    if read.stats.recovered() {
        notes.push(crate::t!("damaged, saved with what could be read").into_owned());
        if itself {
            return Outcome::Skipped(crate::t!("damaged; the original is not replaced").into_owned());
        }
    }
    let doc = read.document;
    for (loss, count) in crate::io::mtext_losses_on_save(&doc, plan.version, plan.dxf) {
        notes.push(crate::tf!("left out: {}", loss.message(count)).into_owned());
    }
    if plan.dxf {
        for loss in crate::io::dropped_on_dxf_save(&doc, plan.version) {
            notes.push(crate::tf!("left out: {}", loss).into_owned());
        }
    }
    let written = (|| {
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        if itself {
            std::fs::copy(&source.file, source.file.with_extension("bak")).map_err(|error| error.to_string())?;
        }
        crate::io::save_copy(&doc, &to, plan.version, true)
    })();
    match written {
        Ok(()) => Outcome::Converted { to, notes },
        Err(error) => Outcome::Failed(error),
    }
}

fn plan_of(format: &str, target: Target, overwrite: bool) -> Option<Plan> {
    let (version, dxf) = match format.trim().to_ascii_uppercase().strip_prefix("DXF") {
        Some(version) => (version.trim().to_string(), true),
        None => (format.trim().trim_start_matches("DWG").trim().to_string(), false),
    };
    let version = crate::io::parse_target_version(&version).ok()?;
    Some(Plan { version, dxf, target, overwrite })
}

impl OpenCADStudio {
    fn start_conversion(&mut self, sources: Vec<Source>, plan: Plan) -> Task<Message> {
        if self.lifecycle.read_only {
            self.command_line
                .push_error(crate::t!("Read-only session (--read-only): saving is disabled.").as_ref());
            return Task::none();
        }
        if self.dialogs.dwg_convert.run.is_some() {
            self.command_line.push_error(crate::t!("DWGCONVERT is still running.").as_ref());
            return Task::none();
        }
        if sources.is_empty() {
            self.command_line.push_error(crate::t!("DWGCONVERT: no drawings found.").as_ref());
            return Task::none();
        }
        let total = sources.len();
        self.command_line.push_output(crate::tf!("DWGCONVERT: {total} drawing(s)").as_ref());
        self.dialogs.dwg_convert.run =
            Some(Run { plan, waiting: sources.into(), current: None, total, done: Vec::new() });
        // The rows of a script that follow wait for the results.
        if self.lifecycle.headless || self.scripts.script_running {
            while self.convert_next(true).is_some() {}
            return Task::none();
        }
        self.convert_next(false).unwrap_or_else(Task::none)
    }

    /// Take the finished file and start the next; `None` when all are done.
    fn convert_next(&mut self, here: bool) -> Option<Task<Message>> {
        let run = self.dialogs.dwg_convert.run.as_mut()?;
        if let Some((source, slot)) = run.current.take() {
            let outcome = slot.lock().ok().and_then(|mut slot| slot.take());
            let outcome = outcome.unwrap_or_else(|| Outcome::Failed(crate::t!("the conversion broke off").into_owned()));
            let name = source.file.display();
            let place = format!("{}/{}", run.done.len() + 1, run.total);
            match &outcome {
                Outcome::Converted { to, notes } => {
                    self.command_line.push_output(&format!("{place}  {name} → {}", to.display()));
                    for note in notes {
                        self.command_line.push_warning(&format!("    {note}"));
                    }
                }
                Outcome::Skipped(why) => {
                    self.command_line.push_warning(crate::tf!("{place}  {name}: skipped, {why}").as_ref());
                }
                Outcome::Failed(why) => {
                    self.command_line.push_error(crate::tf!("{place}  {name}: failed, {why}").as_ref());
                }
            }
            run.done.push((source, outcome));
        }
        let Some(source) = run.waiting.pop_front() else {
            let run = self.dialogs.dwg_convert.run.take()?;
            self.report_conversion(run);
            return None;
        };
        let slot = Slot::default();
        run.current = Some((source.clone(), slot.clone()));
        let plan = run.plan.clone();
        let work = move || {
            let outcome = convert(&source, &plan);
            if let Ok(mut slot) = slot.lock() {
                *slot = Some(outcome);
            }
        };
        if here {
            work();
            return Some(Task::none());
        }
        Some(crate::app::update::background_task("DWGCONVERT", work, |_| {
            Message::Command("_DWGCONVERTSTEP".into())
        }))
    }

    /// The counts on the command line; with a window, a list of what was not
    /// simply converted.
    fn report_conversion(&mut self, run: Run) {
        let count = |wanted: fn(&Outcome) -> bool| run.done.iter().filter(|(_, outcome)| wanted(outcome)).count();
        let converted = count(|outcome| matches!(outcome, Outcome::Converted { .. }));
        let skipped = count(|outcome| matches!(outcome, Outcome::Skipped(_)));
        let failed = count(|outcome| matches!(outcome, Outcome::Failed(_)));
        let summary = crate::tf!("Converted: {converted}. Skipped: {skipped}. Failed: {failed}.").into_owned();
        self.command_line.push_output(&summary);
        if self.lifecycle.headless || self.scripts.script_running || self.active_modal.is_some() {
            return;
        }
        let rows: Vec<Vec<String>> = run
            .done
            .iter()
            .map(|(source, outcome)| {
                let (state, detail) = match outcome {
                    Outcome::Converted { to, notes } if notes.is_empty() => (crate::t!("Converted"), to.display().to_string()),
                    Outcome::Converted { notes, .. } => (crate::t!("Converted"), notes.join("; ")),
                    Outcome::Skipped(why) => (crate::t!("Skipped"), why.clone()),
                    Outcome::Failed(why) => (crate::t!("Failed"), why.clone()),
                };
                vec![state.into_owned(), source.file.display().to_string(), detail]
            })
            .collect();
        let mut def = DialogDef::new(crate::t!("Convert Drawings"))
            .with_control(DialogControl::InfoText { text: summary, align_h: None })
            .with_control(DialogControl::Table {
                id: "results".into(),
                label: None,
                headers: ["Result", "Drawing", "Details"].map(|head| crate::i18n::translate(head).into_owned()).to_vec(),
                rows,
                allow_add: false,
                allow_delete: false,
            });
        def.column_widths.insert("results".into(), vec![1, 4, 4]);
        def.sortable_tables = vec!["results".into()];
        def.submit_label = crate::t!("Close").into_owned();
        def.width = Some(760.0);
        self.open_tool_form(def, ToolForm { event: |_, _| Task::none(), accept: |_, _| Task::none() });
    }

    /// The names in the window's list, each below the folder it was found in.
    fn convert_list(&self) -> Vec<String> {
        let name = |source: &Source| {
            let below = source.file.strip_prefix(&source.root).unwrap_or(&source.file);
            format!("{}   ({})", below.display(), source.root.display())
        };
        self.dialogs.dwg_convert.listed.iter().map(name).collect()
    }

    fn refresh_convert_list(&mut self) {
        let options = self.convert_list();
        let count = options.len();
        self.set_form_values([
            ("files".to_string(), DialogValue::ChoiceOptions { options, selected_index: 0 }),
            ("count".to_string(), DialogValue::Text(crate::tf!("{count} drawing(s)").into_owned())),
        ]);
        self.set_form_values([(
            "files".to_string(),
            DialogValue::MultiChoice { indices: Vec::new(), texts: Vec::new() },
        )]);
    }

    fn open_convert_window(&mut self) {
        if self.dialogs.dwg_convert.run.is_some() {
            self.command_line.push_error(crate::t!("DWGCONVERT is still running.").as_ref());
            return;
        }
        let button = |id: &str, label: &str| DialogControl::Button {
            id: id.into(),
            label: crate::i18n::translate(label).into_owned(),
            action: None,
            align_h: None,
            width: None,
        };
        let formats: Vec<String> =
            ["DWG", "DXF"].iter().flat_map(|kind| VERSIONS.map(|version| format!("{kind} {version}"))).collect();
        let options = self.convert_list();
        let count = options.len();
        let mut def = DialogDef::new(crate::t!("Convert Drawings"))
            .with_row(DialogRow::new(vec![
                button("add_files", "Add Files..."),
                button("add_folder", "Add Folder..."),
                DialogControl::Checkbox {
                    id: "subfolders".into(),
                    label: crate::t!("With subfolders").into_owned(),
                    default: true,
                },
                button("remove", "Remove"),
            ]))
            .with_control(DialogControl::ListBox {
                id: "files".into(),
                label: String::new(),
                options,
                default_selected: Vec::new(),
                multi_select: true,
                height: Some(220.0),
            })
            .with_control(DialogControl::Label {
                id: "count".into(),
                text: crate::tf!("{count} drawing(s)").into_owned(),
                align_h: Some(HorizontalAlign::Left),
            })
            .with_control(DialogControl::Choice {
                id: "format".into(),
                label: crate::t!("Convert to").into_owned(),
                options: formats,
                default_index: 1,
            })
            .with_control(DialogControl::RadioGroup {
                id: "target".into(),
                label: crate::t!("Results").into_owned(),
                options: ["In a folder", "Beside the original, with a suffix", "Replace the originals (each is kept as .bak)"]
                    .map(|label| crate::i18n::translate(label).into_owned())
                    .to_vec(),
                default_index: 0,
                horizontal: false,
            })
            .with_control(DialogControl::FolderPicker {
                id: "folder".into(),
                label: crate::t!("Folder").into_owned(),
                default_path: String::new(),
            })
            .with_control(DialogControl::Text {
                id: "suffix".into(),
                label: crate::t!("Suffix").into_owned(),
                default: "_2013".into(),
            })
            .with_control(DialogControl::Checkbox {
                id: "overwrite".into(),
                label: crate::t!("Replace results that are there already").into_owned(),
                default: false,
            });
        def.submit_label = crate::t!("Convert").into_owned();
        def.validate_on_submit = true;
        def.hidden = vec!["suffix".into()];
        def.width = Some(640.0);
        self.open_tool_form(def, ToolForm { event: convert_event, accept: |_, _| Task::none() });
    }
}

fn convert_event(app: &mut OpenCADStudio, event: &DialogEvent) -> Task<Message> {
    let values: &FormValues = &event.current_values;
    match event.control_id.as_str() {
        "add_files" => Task::perform(
            async {
                let picked = crate::sys::file_dialog()
                    .add_filter(crate::t!("CAD Files").as_ref(), &["dwg", "dxf", "dwt", "dws", "DWG", "DXF", "DWT", "DWS"])
                    .pick_files()
                    .await?;
                Some(picked.iter().map(crate::sys::handle_path).collect::<Vec<_>>())
            },
            |picked| add_message(picked.unwrap_or_default(), false),
        ),
        "add_folder" => {
            let subfolders = values.on("subfolders");
            Task::perform(
                async { Some(crate::sys::handle_path(&crate::sys::file_dialog().pick_folder().await?)) },
                move |picked| add_message(picked.into_iter().collect(), subfolders),
            )
        }
        "remove" => {
            let rows = values.rows("files");
            let mut at = 0;
            app.dialogs.dwg_convert.listed.retain(|_| {
                at += 1;
                !rows.contains(&(at - 1))
            });
            app.refresh_convert_list();
            Task::none()
        }
        "target" | "format" => {
            let target = values.index("target");
            let suffix = values.text("format").replace(' ', "_").replace("DWG", "");
            app.set_form_values([
                ("folder".to_string(), DialogValue::Visible(target == 0)),
                ("suffix".to_string(), DialogValue::Visible(target == 1)),
                ("overwrite".to_string(), DialogValue::Visible(target != 2)),
            ]);
            if event.control_id == "format" {
                app.set_form_values([("suffix".to_string(), DialogValue::Text(suffix))]);
            }
            Task::none()
        }
        // OK: stay open while something is missing.
        "accept" => {
            let folder = values.text("folder");
            let suffix = values.text("suffix");
            let target = match values.index("target") {
                0 => Target::Folder(PathBuf::from(folder.trim())),
                1 => Target::Suffix(suffix.trim().to_string()),
                _ => Target::Replace,
            };
            let missing = match &target {
                Target::Folder(folder) if folder.as_os_str().is_empty() => Some("folder"),
                Target::Suffix(suffix) if suffix.is_empty() || suffix.contains(['/', '\\']) => Some("suffix"),
                _ => None,
            };
            if let Some(id) = missing {
                app.set_form_values([(id.to_string(), DialogValue::Invalid(true))]);
                return Task::none();
            }
            let Some(plan) = plan_of(&values.text("format"), target, values.on("overwrite")) else {
                return Task::none();
            };
            if app.dialogs.dwg_convert.listed.is_empty() {
                app.set_form_values([(
                    "count".to_string(),
                    DialogValue::Text(crate::t!("Add the drawings to convert first.").into_owned()),
                )]);
                return Task::none();
            }
            let sources = std::mem::take(&mut app.dialogs.dwg_convert.listed);
            app.close_active_modal();
            app.start_conversion(sources, plan)
        }
        _ => Task::none(),
    }
}

/// The files or the folder picked, on their way back to the window.
fn add_message(paths: Vec<PathBuf>, subfolders: bool) -> Message {
    if paths.is_empty() {
        return Message::Noop;
    }
    Message::Command(format!("_DWGCONVERTADD {}", serde_json::json!([subfolders, paths])))
}

fn sources_of(path: PathBuf, subfolders: bool) -> Vec<Source> {
    if path.is_dir() {
        return drawings_in(&path, subfolders);
    }
    let root = path.parent().map(Path::to_path_buf).unwrap_or_default();
    vec![Source { file: path, root }]
}

fn start_convert_add(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest);
    let (subfolders, paths) = serde_json::from_str::<(bool, Vec<PathBuf>)>(rest).ok()?;
    for source in paths.into_iter().flat_map(|path| sources_of(path, subfolders)) {
        let listed = &mut app.dialogs.dwg_convert.listed;
        if !listed.iter().any(|known| known.file == source.file) {
            listed.push(source);
        }
    }
    app.refresh_convert_list();
    Some(Task::none())
}

fn start_convert_step(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.dialogs.dwg_convert.run.as_ref()?;
    Some(app.convert_next(false).unwrap_or_else(Task::none))
}

fn convert_flow() -> PromptFlow {
    Box::new(|answers| {
        let q = &mut PromptAnswers::new(answers);
        let step = (|| {
            let from = q.text(crate::t!("-DWGCONVERT  Enter a drawing or a folder:").into_owned(), None)?;
            let path = PathBuf::from(from.trim());
            if !path.exists() {
                return Err(PromptStep::Retry("No such file or folder."));
            }
            let subfolders = path.is_dir()
                && q.yes_no(crate::t!("-DWGCONVERT  Include subfolders? [Yes/No] <No>:").into_owned(), false)?;
            let format = q.text(
                crate::t!("-DWGCONVERT  Enter version (R14, 2000, 2004, 2007, 2010, 2013 or 2018, for DXF as DXF2013) <2013>:")
                    .into_owned(),
                Some("2013".into()),
            )?;
            if plan_of(&format, Target::Replace, false).is_none() {
                return Err(PromptStep::Retry("Invalid input."));
            }
            let kind = q.keyword(
                crate::t!("-DWGCONVERT  Where do the results go? [Folder/Suffix/Replace] <Folder>:").into_owned(),
                Some("FOLDER"),
                &[("Folder", "FOLDER"), ("Suffix", "SUFFIX"), ("Replace", "REPLACE")],
            )?;
            let place = match kind {
                "FOLDER" => q.text(crate::t!("-DWGCONVERT  Enter folder for the results:").into_owned(), None)?,
                "SUFFIX" => {
                    let suffix = q.text(
                        crate::t!("-DWGCONVERT  Enter suffix for the names <_converted>:").into_owned(),
                        Some("_converted".into()),
                    )?;
                    if suffix.contains(['/', '\\']) {
                        return Err(PromptStep::Retry("Invalid input."));
                    }
                    suffix
                }
                _ => String::new(),
            };
            let overwrite = kind != "REPLACE"
                && q.yes_no(crate::t!("-DWGCONVERT  Replace results that are there already? [Yes/No] <No>:").into_owned(), false)?;
            let args = serde_json::json!([from.trim(), subfolders, format, kind, place, overwrite]);
            Ok(PromptStep::Run(format!("-DWGCONVERT {args}")))
        })();
        step.unwrap_or_else(|step| step)
    })
}

fn start_dash_convert(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some((_, rest)) = command_text.split_once(' ') else {
        // Paths have spaces: every answer is a row of its own.
        let command = ScriptPromptCommand::new("-DWGCONVERT", convert_flow()).raw_from(0);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(app.finish_dispatch(command_text));
    };
    type Answers = (PathBuf, bool, String, String, String, bool);
    let Ok((from, subfolders, format, kind, place, overwrite)) = serde_json::from_str::<Answers>(rest) else {
        app.command_line.push_error(crate::t!("Invalid input.").as_ref());
        return Some(app.finish_dispatch(command_text));
    };
    let target = match kind.as_str() {
        "FOLDER" => Target::Folder(PathBuf::from(place.trim())),
        "SUFFIX" => Target::Suffix(place),
        _ => Target::Replace,
    };
    let plan = plan_of(&format, target, overwrite)?;
    let task = app.start_conversion(sources_of(from, subfolders), plan);
    Some(Task::batch([task, app.finish_dispatch(command_text)]))
}

fn start_dwgconvert(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.file_prompts_on_command_line() || app.lifecycle.headless {
        return start_dash_convert(app, "-DWGCONVERT", i);
    }
    app.open_convert_window();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["DWGCONVERT"], start_dwgconvert));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["-DWGCONVERT"], start_dash_convert));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["_DWGCONVERTSTEP"], start_convert_step));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "_DWGCONVERTADD ", start: start_convert_add });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "-DWGCONVERT ", start: start_dash_convert });
inventory::submit!(crate::command::CommandRegistration { names: &["DWGCONVERT", "-DWGCONVERT"] });

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.lifecycle.headless = true;
        app
    }

    /// Two folders deep, one damaged file, one result that is there already.
    #[test]
    fn a_folder_is_converted_with_its_subfolders() {
        let dir = std::env::temp_dir().join(format!("ocs dwgconvert {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (from, to) = (dir.join("in"), dir.join("out"));
        std::fs::create_dir_all(from.join("deep")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        let mut doc = document::Document::new();
        let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 5.0, 9.0, 0.0);
        doc.add_entity(document::EntityType::Line(line)).unwrap();
        let bytes = crate::io::save_to_bytes(&doc, "dwg", document::DxfVersion::AC1032).unwrap();
        for name in ["a.dwg", "deep/b.dwg", "c.dwg"] {
            std::fs::write(from.join(name), &bytes).unwrap();
        }
        std::fs::write(from.join("bad.dwg"), b"no drawing").unwrap();
        std::fs::write(to.join("c.dwg"), b"kept").unwrap();
        let script = format!("-DWGCONVERT\n{}\nY\n2013\nF\n{}\n\nLINE 0,0 1,1\n\n", from.display(), to.display());
        let mut app = app();
        assert_eq!(app.run_batch(&script, &[]), 1, "one file failed");
        for name in ["a.dwg", "deep/b.dwg"] {
            let read = crate::io::load_file(&to.join(name)).unwrap();
            assert_eq!(read.version, document::DxfVersion::AC1027, "{name}");
            assert_eq!(read.entities().count(), 1);
        }
        assert_eq!(std::fs::read(to.join("c.dwg")).unwrap(), b"kept");
        assert_eq!(std::fs::read(from.join("a.dwg")).unwrap(), bytes, "the original is as it was");
        assert!(!to.join("bad.dwg").exists());
        assert!(app.dialogs.dwg_convert.run.is_none());

        let script = format!("-DWGCONVERT\n{}\nDXF2010\nS\n_x\n\n", from.join("a.dwg").display());
        assert_eq!(self::app().run_batch(&script, &[]), 0);
        assert_eq!(crate::io::load_file(&from.join("a_x.dxf")).unwrap().version, document::DxfVersion::AC1024);
        let script = format!("-DWGCONVERT\n{}\n2004\nR\n", from.join("a.dwg").display());
        assert_eq!(self::app().run_batch(&script, &[]), 0);
        assert_eq!(crate::io::load_file(&from.join("a.dwg")).unwrap().version, document::DxfVersion::AC1018);
        assert_eq!(std::fs::read(from.join("a.bak")).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The window: OK waits for a folder, then converts and lists the result.
    #[test]
    fn the_window_converts_what_it_lists() {
        use crate::ui::window::plugin_dialog::PluginDialogMsg as D;
        let dir = std::env::temp_dir().join(format!("ocs-dwgconvert-window-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("one.dxf");
        let doc = document::Document::new();
        std::fs::write(&file, crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap()).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        app.open_convert_window();
        assert!(app.tool_form().is_some());
        let _ = app.update(add_message(vec![file.clone()], false));
        assert_eq!(app.dialogs.dwg_convert.listed.len(), 1);
        let _ = app.update(Message::PluginDialog(D::Submit));
        assert!(app.tool_form().is_some(), "no folder yet");
        app.set_form_values([("folder".to_string(), DialogValue::FilePath(dir.join("out").display().to_string()))]);
        let task = app.update(Message::PluginDialog(D::Submit));
        app.drive_headless_task(task).unwrap();
        assert!(dir.join("out/one.dwg").is_file());
        assert!(app.tool_form().is_some(), "the list of results");
        let _ = app.update(Message::PluginDialog(D::Submit));
        assert!(app.tool_form().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
