//! Running the commands the user made ([`crate::ui::user_commands`]): the
//! lines of one are typed through the script runner.

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::ScriptMsg;
use crate::ui::user_commands::find;

/// A running user command and the script rows that were waiting when it
/// started; its own rows are the ones before them.
pub(in crate::app) struct UserRun {
    name: String,
    waiting: usize,
}

/// What already answers to a name, so a user command cannot have it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(in crate::app) enum NameOwner {
    BuiltIn,
    /// A loaded plugin's command, with the plugin's name when it is known.
    Plugin(Option<String>),
    /// An alias, with the command it stands for.
    Alias(String),
}

impl OpenCADStudio {
    /// What runs when `name` is typed, other than a command of the user's.
    pub(in crate::app) fn command_name_owner(&self, name: &str) -> Option<NameOwner> {
        let name = name.trim().to_uppercase();
        if crate::app::commands::command_names().contains(&name.as_str()) {
            return Some(NameOwner::BuiltIn);
        }
        if crate::plugin::registry::advertises(self, &name)
            || self
                .command_line
                .dynamic_commands
                .iter()
                .any(|command| command.to_uppercase() == name)
        {
            return Some(NameOwner::Plugin(crate::plugin::registry::advertiser(
                self, &name,
            )));
        }
        self.resolve_alias(&name).map(NameOwner::Alias)
    }

    /// The rows the user's command `name` types, unless something else
    /// answers to that name.
    pub(in crate::app) fn user_command_rows(&self, name: &str) -> Option<Vec<String>> {
        let command = find(self.ribbon.user_commands(), name)?;
        if self.command_name_owner(name).is_some() {
            return None;
        }
        Some(macro_entries(&command.sequence))
    }

    /// Run a macro of a menu, toolbar, ribbon button or right-click menu:
    /// what runs is cancelled first when it starts with `^C`, then its
    /// entries are typed through the script runner, waiting at each `\`
    /// for the user's input.
    pub(in crate::app) fn run_macro(
        &mut self,
        macro_: &str,
        run: crate::ui::cui::xml::MacroRun,
    ) -> Task<Message> {
        let i = self.active_tab;
        if run.cancel && self.tabs[i].active_cmd.is_some() {
            let _ = self.update(Message::CommandLine(
                crate::ui::command_line::CommandLineMsg::Escape,
            ));
        }
        self.ribbon.close_dropdown();
        self.ribbon.close_app_menu();
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        self.run_user_command(macro_, run.rows)
    }

    /// Type `rows` for the user's command `name`: before the rest of a
    /// script or of another user command that called it.
    pub(in crate::app) fn run_user_command(
        &mut self,
        name: &str,
        rows: Vec<String>,
    ) -> Task<Message> {
        let i = self.active_tab;
        self.forget_finished_user_runs();
        if self
            .scripts
            .user_runs
            .iter()
            .any(|run| run.name.eq_ignore_ascii_case(name))
        {
            self.stop_user_commands();
            self.command_line.push_error(&crate::i18n::plain(crate::tr!(
                "user-commands",
                "calls-itself",
                name = name.to_uppercase()
            )));
            return Task::none();
        }
        // Text being typed in the drawing is kept; the rows are not for it.
        let text_task = if self.text_inline.is_some() {
            let committed = self.text_inline_commit();
            self.tabs[i].active_cmd = None;
            self.post_editor_closed(committed)
        } else {
            Task::none()
        };
        self.command_line.record_recent(&name.to_uppercase());
        self.scripts.user_runs.push(UserRun {
            name: name.to_string(),
            waiting: self.scripts.script_queue.len(),
        });
        for row in rows.into_iter().rev() {
            self.scripts.script_queue.push_front(row);
        }
        // A row that called this is followed by the next one already.
        if self.scripts.script_running {
            text_task
        } else {
            text_task.chain(Task::done(Message::Script(ScriptMsg::Pump)))
        }
    }

    /// Drop the rows the running user commands have not typed yet; a script
    /// that called them goes on.
    pub(in crate::app) fn stop_user_commands(&mut self) {
        self.scripts.waits_for_user = false;
        self.forget_finished_user_runs();
        if let Some(outer) = self.scripts.user_runs.first() {
            let rest = self.scripts.script_queue.len() - outer.waiting;
            self.scripts.script_queue.drain(..rest);
        }
        self.scripts.user_runs.clear();
    }

    /// Whether the rows that follow answer what a command asks, so it asks
    /// on the command line. Not after the last row of a user command: then
    /// the user answers, in the window the command has for it.
    pub(in crate::app) fn script_answers(&self) -> bool {
        self.scripts.script_running
            && (self.scripts.user_runs.is_empty() || !self.scripts.script_queue.is_empty())
    }

    fn forget_finished_user_runs(&mut self) {
        let scripts = &mut self.scripts;
        if !scripts.script_running && scripts.script_queue.is_empty() {
            scripts.user_runs.clear();
        }
        let left = scripts.script_queue.len();
        scripts.user_runs.retain(|run| run.waiting <= left);
    }
}

/// The entries a user's command types: its macro's ([`crate::ui::cui::xml::macro_rows`]).
fn macro_entries(sequence: &str) -> Vec<String> {
    crate::ui::cui::xml::macro_rows(sequence).map_or_else(Vec::new, |run| run.rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::ribbon::RibbonLayout;
    use crate::ui::user_commands::UserCommand;

    fn command(name: &str, sequence: &str) -> UserCommand {
        UserCommand {
            name: name.into(),
            sequence: sequence.into(),
            ..Default::default()
        }
    }

    fn app_with(commands: &[(&str, &str)]) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.ribbon
            .set_user_commands(commands.iter().map(|(n, s)| command(n, s)).collect());
        app
    }

    fn run(app: &mut OpenCADStudio, task: Task<Message>) {
        app.drive_headless_task(task).expect("the rows run");
    }

    fn type_line(app: &mut OpenCADStudio, line: &str) {
        let task = app.run_command_line(line);
        run(app, task);
    }

    /// Circles and lines in the drawing.
    fn drawn(app: &OpenCADStudio) -> (usize, usize) {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let count = |wanted: fn(&document::EntityType) -> bool| {
            document.entities().filter(|entity| wanted(entity)).count()
        };
        (
            count(|e| matches!(e, document::EntityType::Circle(_))),
            count(|e| matches!(e, document::EntityType::Line(_))),
        )
    }

    fn last_error(app: &OpenCADStudio) -> Option<String> {
        app.command_line
            .history
            .iter()
            .rev()
            .find(|entry| matches!(entry.kind, crate::ui::command_line::EntryKind::Error))
            .map(|entry| entry.text.to_string())
    }

    /// A click on a My Tools button runs both commands of its sequence, and
    /// ends the command that was running first.
    #[test]
    fn a_panel_button_runs_its_sequence() {
        let mut app = app_with(&[("MARK", "CIRCLE\n5,5\n2\nLINE;0,0;10,0;;")]);
        type_line(&mut app, "PLINE");
        let task = app.update(Message::Ribbon(crate::ui::ribbon::RibbonMsg::ToolClick {
            tool_id: "MARK".into(),
            event: crate::modules::ModuleEvent::Command("MARK".into()),
        }));
        run(&mut app, task);
        assert_eq!(drawn(&app), (1, 1));
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        assert!(!app.scripts.script_running);
    }

    #[test]
    fn the_name_runs_it_from_the_command_line() {
        let mut app = app_with(&[("MARK", "CIRCLE;5,5;2")]);
        type_line(&mut app, "mark");
        assert_eq!(drawn(&app), (1, 0));
        type_line(&mut app, "_MARK");
        assert_eq!(drawn(&app), (2, 0));
    }

    /// A command left asking when the rows run out asks the user.
    #[test]
    fn the_user_answers_after_the_last_row() {
        let mut app = app_with(&[("MARK", "CIRCLE;5,5")]);
        type_line(&mut app, "MARK");
        assert!(app.tabs[app.active_tab].active_cmd.is_some());
        let task = app.feed_active_cmd("2");
        run(&mut app, task);
        assert_eq!(drawn(&app), (1, 0));
    }

    /// One user command calls another: its rows come before the caller's
    /// rest. One that comes back to itself stops, whichever row does it.
    #[test]
    fn a_user_command_calls_another_but_not_itself() {
        let mut app = app_with(&[("INNER", "CIRCLE;5,5"), ("OUTER", "INNER;2;LINE;0,0;9,0;;")]);
        type_line(&mut app, "OUTER");
        assert_eq!(drawn(&app), (1, 1), "INNER's circle takes OUTER's radius");

        let mut app = app_with(&[("LOOP", "CIRCLE;5,5;2;LOOP")]);
        type_line(&mut app, "LOOP");
        assert_eq!(drawn(&app), (1, 0));
        assert!(last_error(&app).is_some_and(|error| error.contains("LOOP")));

        let mut app = app_with(&[("PING", "PONG;CIRCLE;5,5;2"), ("PONG", "PING")]);
        type_line(&mut app, "PING");
        assert_eq!(drawn(&app), (0, 0));
        // The next start is not mistaken for the one that was stopped.
        app.ribbon
            .set_user_commands(vec![command("PING", "CIRCLE;5,5;2;CIRCLE;6,6;2")]);
        type_line(&mut app, "PING");
        type_line(&mut app, "PING");
        assert_eq!(drawn(&app), (4, 0));
    }

    /// Escape stops the rest of a user command, not the script it was in.
    #[test]
    fn escape_stops_the_rest() {
        let mut app = app_with(&[("MARK", "CIRCLE;5,5;2")]);
        app.scripts.script_queue.push_back("REGEN".into());
        app.scripts.script_running = true;
        let _ = app.run_command_line("MARK");
        assert_eq!(app.scripts.script_queue.len(), 4);
        let _ = app.update(Message::CommandLine(
            crate::ui::command_line::CommandLineMsg::Escape,
        ));
        assert_eq!(app.scripts.script_queue, ["REGEN"]);
    }

    /// A command name in lowercase runs from a script line and from a row,
    /// as it does when typed; its arguments keep their case.
    #[test]
    fn lowercase_command_names_run() {
        let mut app = app_with(&[("MARK", "circle
5,5
2
line 0,0 10,0
")]);
        for line in ["circle", "1,1", "1"] {
            let task = app.feed_script_line(line);
            run(&mut app, task);
        }
        assert_eq!(drawn(&app), (1, 0));
        type_line(&mut app, "MARK");
        assert_eq!(drawn(&app), (2, 1));
        assert!(last_error(&app).is_none(), "{:?}", last_error(&app));
    }

    /// After an unknown command the rest of the rows stop: they were its
    /// answers, and as commands they would do something else.
    #[test]
    fn rows_stop_after_an_unknown_command() {
        let mut app = app_with(&[("MARK", "NOSUCHCMD
CIRCLE
5,5
2")]);
        type_line(&mut app, "MARK");
        assert_eq!(drawn(&app), (0, 0));
        assert!(last_error(&app).is_some_and(|error| error.contains("NOSUCHCMD")));
        assert!(app.scripts.script_queue.is_empty());
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
    }

    /// A row of text ends TEXT as Escape does, and the rows after it run.
    #[test]
    fn rows_after_a_text_run() {
        let mut app = app_with(&[("NOTE", "TEXT\n0,0\n2.5\n0\nHello there\nCIRCLE\n5,5\n2")]);
        type_line(&mut app, "NOTE");
        assert_eq!(drawn(&app), (1, 0));
    }

    /// OCS's own command, a plugin's and an alias keep their names.
    #[test]
    fn a_name_that_is_taken_is_not_the_users() {
        let mut app = app_with(&[
            ("LINE", "CIRCLE;5,5;2"),
            ("ZZPLUG", "CIRCLE;5,5;2"),
            ("QQ", "CIRCLE;5,5;2"),
        ]);
        assert_eq!(app.command_name_owner("line"), Some(NameOwner::BuiltIn));
        type_line(&mut app, "LINE");
        assert_eq!(drawn(&app), (0, 0));
        let _ = app.on_command_escape();

        assert_eq!(app.command_name_owner("ZZPLUG"), None);
        app.command_line.dynamic_commands.push("ZzPlug".into());
        assert_eq!(
            app.command_name_owner("zzplug"),
            Some(NameOwner::Plugin(None))
        );
        assert!(app.user_command_rows("ZZPLUG").is_none());

        assert!(app.user_command_rows("QQ").is_some());
        app.command_aliases.insert("QQ".into(), "LINE".into());
        assert_eq!(
            app.command_name_owner("QQ"),
            Some(NameOwner::Alias("LINE".into()))
        );
        assert!(app.user_command_rows("QQ").is_none());
    }

    /// A script cannot reach a command it may not run through the user's.
    #[test]
    fn a_denied_command_stays_denied_inside_a_user_command() {
        let app = app_with(&[
            ("BYE", "REGEN;QUIT"),
            ("OUTER", "BYE"),
            ("MARK", "CIRCLE;5,5;2"),
        ]);
        assert!(app.check_script_command_allowed("MARK").is_ok());
        assert!(app.check_script_command_allowed("BYE").is_err());
        assert!(app.check_script_command_allowed("OUTER").is_err());
    }

    /// A menu's macro types its entries: `^C^C` ends what runs, `;` and
    /// a space are Enter, and at `\` the rest waits for the user's input.
    #[test]
    fn a_menu_macro_runs_through_its_pauses() {
        let mut app = app_with(&[]);
        let task = app.update(Message::MenuCommand("^C^C_line;0,0;10,0;;".into()));
        run(&mut app, task);
        assert_eq!(drawn(&app), (0, 1));
        assert!(app.tabs[app.active_tab].active_cmd.is_none());

        // The centre is the user's; the radius comes from the macro.
        type_line(&mut app, "PLINE");
        let task = app.update(Message::MenuCommand("^C^C_circle \\ 3".into()));
        run(&mut app, task);
        assert_eq!(drawn(&app), (0, 1), "nothing before the centre");
        assert!(app.tabs[app.active_tab].active_cmd.is_some());
        let task = app.feed_active_cmd("5,5");
        run(&mut app, task);
        assert_eq!(drawn(&app), (1, 1));
        assert!(!app.scripts.waits_for_user);

        // Escape at a pause drops the rest.
        let task = app.update(Message::MenuCommand("^C^C_circle;\\;3".into()));
        run(&mut app, task);
        let _ = app.update(Message::CommandLine(
            crate::ui::command_line::CommandLineMsg::Escape,
        ));
        assert!(app.scripts.script_queue.is_empty());
        assert!(!app.scripts.waits_for_user);
        assert_eq!(drawn(&app), (1, 1));
    }

    /// A settings file from before user commands loads as it was; one with
    /// them is read, and the settings are written without them.
    #[test]
    fn settings_load_with_and_without_user_commands() {
        let old = r#"{"custom_panels":[{"title":"Mine","commands":["LINE"]}]}"#;
        let layout: RibbonLayout = serde_json::from_str(old).expect("old settings");
        assert_eq!(layout.custom_panels[0].commands, ["LINE"]);
        assert!(layout.user_commands.is_empty());

        // Older settings with commands are read (to move them into the
        // customization file); the settings do not keep them any more.
        let older = r#"{"user_commands":[{"name":"MARK","sequence":"CIRCLE;5,5;2"}]}"#;
        let layout: RibbonLayout = serde_json::from_str(older).expect("older settings");
        assert_eq!(layout.user_commands[0].name, "MARK");
        let app = app_with(&[("MARK", "CIRCLE;5,5;2")]);
        let saved = serde_json::to_string(app.ribbon.layout()).unwrap();
        assert!(!saved.contains("MARK"), "{saved}");
    }
}
