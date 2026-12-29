//! ── WORKSPACE — the workspaces from the command line: make one current,
//! save what is on screen as one, rename or delete one, open the
//! Workspaces page, or list them.
//!
//! The prompt asks the option and the names, then runs
//! `WORKSPACE <option> "<name>" ["<new name>"]`.

use glam::DVec3;
use iced::Task;

use crate::app::OpenCADStudio;
use crate::command::{CadCommand, CmdResult, InputKind};
use crate::ui::message::Message;

/// What the prompt asks next.
#[derive(Clone)]
enum Stage {
    Option,
    Name(Op),
    NewName(String),
    Confirm(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Current,
    SaveAs,
    Rename,
    Delete,
}

impl Op {
    fn key(self) -> &'static str {
        match self {
            Op::Current => "C",
            Op::SaveAs => "SA",
            Op::Rename => "R",
            Op::Delete => "D",
        }
    }
}

/// An option as typed: its letters, any case, at least the capitals of
/// `setCurrent/SAveas/Rename/Delete/SEttings`.
fn option_of(text: &str) -> Option<&'static str> {
    let t = text.trim().to_ascii_uppercase();
    let starts = |full: &str, min: usize| t.len() >= min && full.starts_with(t.as_str());
    if t == "?" {
        Some("?")
    } else if starts("CURRENT", 1) || starts("SETCURRENT", 4) {
        Some("C")
    } else if starts("SAVEAS", 2) {
        Some("SA")
    } else if starts("RENAME", 1) {
        Some("R")
    } else if starts("DELETE", 1) {
        Some("D")
    } else if starts("SETTINGS", 2) {
        Some("SE")
    } else {
        None
    }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.trim().trim_matches('"'))
}

pub struct WorkspacePrompt {
    stage: Stage,
}

impl CadCommand for WorkspacePrompt {
    fn name(&self) -> &'static str {
        "WORKSPACE"
    }

    fn prompt(&self) -> String {
        match &self.stage {
            Stage::Option => {
                "WORKSPACE  Enter workspace option [setCurrent/SAveas/Rename/Delete/SEttings/?] <setCurrent>:"
                    .to_string()
            }
            Stage::Name(Op::Current) => "WORKSPACE  Enter name of workspace to make current:".into(),
            Stage::Name(Op::SaveAs) => "WORKSPACE  Enter name of workspace to save:".into(),
            Stage::Name(Op::Rename) => "WORKSPACE  Enter name of workspace to rename:".into(),
            Stage::Name(Op::Delete) => "WORKSPACE  Enter name of workspace to delete:".into(),
            Stage::NewName(_) => "WORKSPACE  Enter new name of workspace:".into(),
            Stage::Confirm(name) => format!("WORKSPACE  Delete workspace \"{name}\"? [Yes/No] <No>:"),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::FreeText
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        let next = match &self.stage {
            Stage::Option => match option_of(text) {
                Some("C") => Stage::Name(Op::Current),
                Some("SA") => Stage::Name(Op::SaveAs),
                Some("R") => Stage::Name(Op::Rename),
                Some("D") => Stage::Name(Op::Delete),
                Some(other) => return Some(CmdResult::Dispatch(format!("WORKSPACE {other}"))),
                // A workspace's name at once: make it current.
                None => return Some(CmdResult::Dispatch(format!("WORKSPACE C {}", quoted(text)))),
            },
            Stage::Name(Op::Rename) => Stage::NewName(text.to_string()),
            Stage::Name(Op::Delete) => Stage::Confirm(text.to_string()),
            Stage::Name(op) => {
                return Some(CmdResult::Dispatch(format!(
                    "WORKSPACE {} {}",
                    op.key(),
                    quoted(text)
                )));
            }
            Stage::NewName(old) => {
                return Some(CmdResult::Dispatch(format!(
                    "WORKSPACE R {} {}",
                    quoted(old),
                    quoted(text)
                )));
            }
            Stage::Confirm(name) => {
                let yes = text.to_ascii_uppercase().starts_with('Y');
                return Some(if yes {
                    CmdResult::Dispatch(format!("WORKSPACE D {}", quoted(name)))
                } else {
                    CmdResult::Cancel
                });
            }
        };
        self.stage = next;
        Some(CmdResult::NeedPoint)
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match &self.stage {
            Stage::Option => {
                self.stage = Stage::Name(Op::Current);
                CmdResult::NeedPoint
            }
            _ => CmdResult::Cancel,
        }
    }
}

inventory::submit!(crate::command::CommandStart {
    names: &["WORKSPACE"],
    start: || Box::new(WorkspacePrompt {
        stage: Stage::Option
    }),
    internal: false,
});

/// `"a b" "c"` or `a`: the names, quotes taken off.
fn names_of(text: &str) -> Vec<String> {
    let text = text.trim();
    if !text.contains('"') {
        return if text.is_empty() {
            Vec::new()
        } else {
            vec![text.to_string()]
        };
    }
    text.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// Says which workspace is current, and `names`.
pub(super) fn list_workspaces(app: &mut OpenCADStudio, names: &[String]) {
    app.command_line.push_output(&crate::tr!(
        "toolbar",
        "workspace-list",
        current = crate::ui::cui::workspace_title(&app.workspace_name()),
        names = names.join(", ")
    ));
}

/// `WORKSPACE <option> <names>`, as the prompt sends it or as typed.
fn start_workspace_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let rest = command_text.trim()["WORKSPACE".len()..].trim();
    let (option, names) = rest.split_once(' ').unwrap_or((rest, ""));
    let names = names_of(names);
    let first = names.first().cloned().unwrap_or_default();
    match option_of(option) {
        Some("?") => {
            let names: Vec<String> = app
                .cui
                .resolved()
                .switch_items()
                .into_iter()
                .filter(|w| !w.is_separator())
                .map(|w| w.title)
                .collect();
            list_workspaces(app, &names);
            Some(Task::none())
        }
        Some("SE") => super::display::start_wssettings(app, "WSSETTINGS", i),
        Some("C") => super::display::start_wscurrent_args(app, &format!("WSCURRENT {first}"), i),
        Some("SA") => super::display::start_wssave_args(app, &format!("WSSAVE {first}"), i),
        Some("R") => {
            let Some(name) = app.find_workspace(&first) else {
                app.command_line.push_error(&crate::tr!(
                    "toolbar",
                    "workspace-unknown",
                    name = first
                ));
                return Some(Task::none());
            };
            let to = names.get(1).cloned().unwrap_or_default();
            if app.rename_workspace(&name, &to).is_none() {
                app.command_line
                    .push_error(&crate::tr!("toolbar", "workspace-bad-name"));
            }
            Some(Task::none())
        }
        Some("D") => {
            let Some(name) = app.find_workspace(&first) else {
                app.command_line.push_error(&crate::tr!(
                    "toolbar",
                    "workspace-unknown",
                    name = first
                ));
                return Some(Task::none());
            };
            if !app.delete_workspace(&name) {
                app.command_line.push_error(&crate::tr!("cui", "ws-last"));
            }
            Some(Task::none())
        }
        _ => {
            app.command_line
                .push_error(&crate::tr!("toolbar", "workspace-unknown", name = rest));
            Some(Task::none())
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WORKSPACE ",
    start: start_workspace_args,
});

#[cfg(test)]
mod tests {
    use super::option_of;
    use crate::app::OpenCADStudio;

    #[test]
    fn options_read_their_short_forms() {
        assert_eq!(option_of("c"), Some("C"));
        assert_eq!(option_of("setcurrent"), Some("C"));
        assert_eq!(option_of("SA"), Some("SA"));
        assert_eq!(option_of("se"), Some("SE"));
        assert_eq!(option_of("r"), Some("R"));
        assert_eq!(option_of("D"), Some("D"));
        assert_eq!(option_of("?"), Some("?"));
        assert_eq!(option_of("Drafting"), None);
    }

    #[test]
    fn rename_keeps_the_id_and_delete_falls_back_to_the_default() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let id = app.cui.resolved().workspace("Classic").unwrap().id.clone();
        let _ = app.dispatch_command("WSCURRENT classic");
        let _ = app.dispatch_command(r#"WORKSPACE R "classic" "Bars""#);
        let renamed = app.cui.resolved().workspace("Bars").expect("renamed");
        assert_eq!(renamed.id, id);
        assert_eq!(app.workspace_name(), "Bars");
        let _ = app.dispatch_command(r#"WORKSPACE D "Bars""#);
        assert!(app.cui.resolved().workspace("Bars").is_none());
        assert_ne!(app.workspace_name(), "Bars");
        let _ = app.dispatch_command("WORKSPACE C drafting-annotation");
        assert_eq!(app.workspace_name(), "Drafting & Annotation");
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }
}
