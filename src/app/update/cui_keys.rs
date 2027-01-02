//! The Keyboard shortcuts and Command aliases pages of Customize User
//! Interface: what is changed in their rows waits for Apply or OK, as the
//! rest of the window does.

use std::collections::BTreeMap;

use iced::Task;

use crate::app::shortcuts::{command_action, macro_action};
use crate::app::OpenCADStudio;
use crate::ui::cui::edit_workspace;
use crate::ui::message::Message;
use crate::ui::window::cui_editor::{keys, tools, tree, Dialog, Msg, ToolDraft};
use crate::ui::window::shortcuts::{normalize_key, ShortcutMsg};

/// Keys or aliases, each with its command.
type Table = BTreeMap<String, String>;

fn alias_name(alias: &str) -> String {
    alias.trim().to_uppercase()
}

/// The finished rows of `rows`: a name (as `name` writes it) and a command.
fn finished<'r>(
    rows: &'r [(String, String)],
    name: fn(&str) -> String,
) -> impl Iterator<Item = (String, String)> + 'r {
    rows.iter().filter_map(move |(first, command)| {
        let (first, command) = (name(first), command.trim().to_uppercase());
        (!first.is_empty() && !command.is_empty()).then_some((first, command))
    })
}

/// What changed from `base` to `rows`; one taken out has an empty command.
fn edits(base: &Table, rows: Table) -> Table {
    let gone = base.keys().filter(|name| !rows.contains_key(*name));
    let mut out: Table = gone.map(|name| (name.clone(), String::new())).collect();
    out.extend(
        rows.into_iter()
            .filter(|(name, command)| base.get(name) != Some(command)),
    );
    out
}

/// The names finished rows of `rows` have twice, with the command that has
/// each first.
fn used_twice(rows: &[(String, String)], name: fn(&str) -> String) -> Table {
    let mut first = Table::new();
    let mut twice = Table::new();
    for (name, command) in finished(rows, name) {
        if let Some(has) = first.get(&name) {
            twice.insert(name, has.clone());
        } else {
            first.insert(name, command);
        }
    }
    twice
}

/// Put `edits` in `rows`.
fn lay_over(rows: &mut Vec<(String, String)>, edits: &Table, name: fn(&str) -> String) {
    rows.retain(|(first, _)| !edits.contains_key(&name(first)));
    let kept = edits.iter().filter(|(_, command)| !command.is_empty());
    rows.extend(kept.map(|(name, command)| (name.clone(), command.clone())));
    rows.sort();
}

impl OpenCADStudio {
    /// The keys page was read from the keys in use: changes count from here.
    pub(in crate::app) fn cui_keys_read(&mut self) {
        let editor = &mut self.shortcut_editor;
        editor.shortcut_rows_base = finished(&editor.shortcut_editor_rows, normalize_key).collect();
    }

    /// As [`Self::cui_keys_read`], for the aliases page.
    pub(in crate::app) fn cui_aliases_read(&mut self) {
        let editor = &mut self.alias_editor;
        editor.alias_rows_base = finished(&editor.alias_editor_rows, alias_name).collect();
    }

    /// The keys and the aliases changed on their pages and not applied yet;
    /// one taken out has an empty command.
    pub(in crate::app) fn cui_page_edits(&self) -> (Table, Table) {
        let Some(state) = self.cui_editor.as_ref() else {
            return Default::default();
        };
        let mut out = (Table::new(), Table::new());
        if state.keys_loaded {
            let editor = &self.shortcut_editor;
            let rows = finished(&editor.shortcut_editor_rows, normalize_key).collect();
            out.0 = edits(&editor.shortcut_rows_base, rows);
        }
        if state.aliases_loaded {
            let editor = &self.alias_editor;
            let rows = finished(&editor.alias_editor_rows, alias_name).collect();
            out.1 = edits(&editor.alias_rows_base, rows);
        }
        out
    }

    /// The keys or the aliases page holds something Apply has to look at: a
    /// change, or a new alias with something typed in it.
    pub(in crate::app) fn cui_pages_changed(&self) -> bool {
        let Some(state) = self.cui_editor.as_ref() else {
            return false;
        };
        let aliases = &self.alias_editor;
        let typed = |(name, command): &(String, String)| {
            !name.trim().is_empty() || !command.trim().is_empty()
        };
        if state.aliases_loaded
            && aliases.alias_pending_add
            && aliases.alias_editor_rows.first().is_some_and(typed)
        {
            return true;
        }
        let (keys, aliases) = self.cui_page_edits();
        !keys.is_empty() || !aliases.is_empty()
    }

    /// Whether an alias is used twice: then its page shows, with a message
    /// naming it, and nothing may be applied. (The keys page asks at once.)
    pub(in crate::app) fn refuse_used_twice(&mut self) -> bool {
        if !self.cui_editor.as_ref().is_some_and(|s| s.aliases_loaded) {
            return false;
        }
        let twice = used_twice(&self.alias_editor.alias_editor_rows, alias_name);
        if !twice.is_empty() {
            let line = |(alias, command): (&String, &String)| {
                crate::tf!("Alias already used for command: {} → {}", alias, command).into_owned()
            };
            let lines: Vec<String> = twice.iter().map(line).collect();
            self.show_cui_aliases();
            let heading = crate::tr!("ribbon-customize", "aliases");
            self.ask_in_customize(Dialog::Notice(heading, lines.join("\n")));
            return true;
        }
        false
    }

    /// Apply, for the two pages: `keys` and `aliases` in effect, and kept.
    pub(in crate::app) fn take_in_page_edits(&mut self, keys: &Table, aliases: &Table) {
        if !keys.is_empty() {
            self.take_in_keys(keys);
            self.command_line
                .push_info(crate::tf!("{} shortcut(s) applied.", keys.len()).as_ref());
        }
        if !aliases.is_empty() {
            let mut map = self.command_aliases.clone();
            for (alias, command) in aliases {
                if command.is_empty() {
                    map.remove(alias);
                } else {
                    map.insert(alias.clone(), command.clone());
                }
            }
            self.set_command_aliases(map);
            self.command_line
                .push_info(crate::tf!("{} alias(es) applied.", aliases.len()).as_ref());
        }
    }

    /// Put changes not applied back in the rows, after these were read
    /// again.
    pub(in crate::app) fn show_page_edits(&mut self, keys: &Table, aliases: &Table) {
        if !keys.is_empty() {
            lay_over(
                &mut self.shortcut_editor.shortcut_editor_rows,
                keys,
                normalize_key,
            );
            // A built-in action whose key went keeps its row.
            let editor = &mut self.shortcut_editor;
            let rows = &mut editor.shortcut_editor_rows;
            let with_key: Vec<String> = rows
                .iter()
                .filter(|(key, _)| !key.is_empty())
                .map(|(_, action)| action.clone())
                .collect();
            rows.retain(|(key, action)| !key.is_empty() || !with_key.contains(action));
            editor.fill_built_in();
            editor.shortcut_selected = None;
        }
        if !aliases.is_empty() {
            lay_over(
                &mut self.alias_editor.alias_editor_rows,
                aliases,
                alias_name,
            );
            self.alias_editor.sort_rows();
        }
    }
}

impl OpenCADStudio {
    /// `draft`, a tool of the Command List, gets a key: on row `at` of the
    /// Keyboard shortcuts page, else on a new row, which waits for the key.
    pub(super) fn give_key_command(
        &mut self,
        draft: &ToolDraft,
        at: Option<usize>,
    ) -> Task<Message> {
        if draft.command.trim().is_empty() {
            return Task::none();
        }
        let action = match macro_action(&draft.command) {
            Some(action) => action,
            None => {
                let tool = draft.tool();
                let made = self.edit_toolboxes(|files, resolved| {
                    let known = resolved
                        .commands
                        .iter()
                        .find(|c| tools::command_draft(c) == *draft);
                    Ok(match known {
                        Some(command) => command.id.clone(),
                        None => edit_workspace::command_for(files.user, resolved, &tool),
                    })
                });
                let Some(id) = made else {
                    return Task::none();
                };
                let Some(action) = self.cui.resolved().command(&id).and_then(command_action) else {
                    return Task::none();
                };
                action
            }
        };
        self.shortcut_editor.take_action(at, action);
        if let Some(state) = self.cui_editor.as_mut() {
            state.command_pick = None;
            state.tools_pick = None;
        }
        self.show_picked_row()
    }

    /// A message of the Keyboard shortcuts page; the picked row stays in
    /// view.
    pub(super) fn update_cui_key(&mut self, msg: ShortcutMsg) -> Task<Message> {
        if let Some(state) = self.cui_editor.as_mut() {
            // A press on the page is no press on its lists.
            state.tree_menu = None;
        }
        let runs = |app: &Self| {
            let editor = &app.shortcut_editor;
            let at = editor.shortcut_selected?;
            let row = editor.shortcut_editor_rows.get(at)?;
            Some(row.1.clone())
        };
        let before = runs(self);
        let task = self.update_shortcut_effect(msg);
        if runs(self) == before {
            return task;
        }
        if let Some(state) = self.cui_editor.as_mut() {
            state.command_pick = None;
            state.tools_pick = None;
        }
        Task::batch([task, self.show_picked_row()])
    }

    /// Command `id`'s macro was changed: the keys that run it on the page
    /// run what it does now. That is no change to the keys.
    pub(super) fn refresh_key_rows(&mut self, rows: &[usize], id: &str) {
        let action = self.cui.resolved().command(id).and_then(command_action);
        let Some(action) = action else {
            return;
        };
        let editor = &mut self.shortcut_editor;
        for at in rows {
            let Some(row) = editor.shortcut_editor_rows.get_mut(*at) else {
                continue;
            };
            if let Some(base) = editor.shortcut_rows_base.get_mut(&row.0) {
                if *base == row.1 {
                    *base = action.clone();
                }
            }
            row.1 = action.clone();
        }
    }

    /// The group of the picked key opens, and its file.
    pub(super) fn unfold_key_row(&mut self) {
        let editor = &self.shortcut_editor;
        let Some(at) = editor.shortcut_selected else {
            return;
        };
        let view = self.keys_view();
        let Some((built_in, file)) = view.rows.get(at).map(|r| (r.built_in, r.file.clone())) else {
            return;
        };
        drop(view);
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        state
            .folded
            .remove(&tree::group_fold(file.as_deref().unwrap_or_default()));
        if built_in {
            state.folded.insert(keys::BUILT_IN_FOLD.to_string());
        }
    }

    /// The Keyboard shortcuts page with the row of `key` picked and in view
    /// (from a command's "Used in").
    pub(super) fn reveal_key(&mut self, key: &str) -> Task<Message> {
        self.show_cui_keys();
        let editor = &mut self.shortcut_editor;
        editor.shortcut_filter.clear();
        let mut rows = editor.shortcut_editor_rows.iter();
        let Some(at) = rows.position(|(its, _)| its == key) else {
            return Task::none();
        };
        self.update_cui_editor_msg(Msg::SelectKey(at))
            .chain(self.show_picked_row())
    }

    /// The rows of the page that run command `id`.
    pub(super) fn key_rows_of(&self, id: &str) -> Vec<usize> {
        if !self.cui_editor.as_ref().is_some_and(|s| s.keys_loaded) {
            return Vec::new();
        }
        let rows = 0..self.shortcut_editor.shortcut_editor_rows.len();
        rows.filter(|at| {
            let its = self.key_row_command(*at);
            its.is_some_and(|its| its.eq_ignore_ascii_case(id))
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use crate::ui::message::Message;
    use crate::ui::window::cui_editor::{Dialog, Msg};
    use crate::ui::window::shortcuts::ShortcutMsg;

    const KEY: &str = "CTRL+ALT+SHIFT+F10";

    /// What the test key and alias run.
    fn bound(app: &OpenCADStudio) -> [Option<&str>; 2] {
        [
            app.shortcut_editor
                .shortcut_bindings
                .get(KEY)
                .map(String::as_str),
            app.command_aliases.get("QQK").map(String::as_str),
        ]
    }

    /// The window with a key and an alias added on their pages.
    fn edited(app: &mut OpenCADStudio) {
        app.open_cui_keys_page();
        app.show_cui_aliases();
        assert!(!app.cui_draft_changed());
        let row = |name: &str| (name.to_string(), "PLINE".to_string());
        app.shortcut_editor.shortcut_editor_rows.push(row(KEY));
        app.alias_editor.alias_editor_rows.push(row("QQK"));
    }

    /// Keys and aliases wait: closing without them asks and drops them, an
    /// alias used twice stops Apply, and Apply puts them in effect.
    #[test]
    fn keys_and_aliases_wait_for_apply() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        edited(&mut app);
        let dialog = |app: &OpenCADStudio| app.cui_editor.as_ref().unwrap().dialog.clone();
        let _ = app.update_cui_editor(Msg::Cancel);
        assert_eq!(dialog(&app), Some(Dialog::ConfirmClose));
        let _ = app.update_cui_editor(Msg::CloseAnswer(Some(false)));
        assert!(app.cui_editor.is_none());
        assert_eq!(bound(&app), [None, None]);

        edited(&mut app);
        let again = ("QQK".to_string(), "CIRCLE".to_string());
        app.alias_editor.alias_editor_rows.push(again);
        let _ = app.update_cui_editor(Msg::Ok);
        assert!(matches!(dialog(&app), Some(Dialog::Notice(..))));
        assert_eq!(bound(&app), [None, None]);
        app.alias_editor.alias_editor_rows.pop();
        let _ = app.update_cui_editor(Msg::Apply);
        assert_eq!(bound(&app), [Some("PLINE"); 2]);
        assert!(!app.cui_draft_changed());

        // A key set elsewhere meanwhile is not undone by the rows.
        let other = "CTRL+ALT+SHIFT+F9";
        app.take_in_keys(&[(other.to_string(), "CIRCLE".to_string())].into());
        app.shortcut_editor
            .shortcut_editor_rows
            .retain(|(key, _)| key != KEY);
        let _ = app.update_cui_editor(Msg::Ok);
        assert_eq!(bound(&app), [None, Some("PLINE")]);
        assert!(app.shortcut_editor.shortcut_bindings.contains_key(other));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// The window opens on the page shown last: the keys and the aliases
    /// are on it then, and Restore Defaults there is applied (#6510, #6512).
    #[test]
    fn the_page_shown_last_opens_with_its_rows() {
        use crate::ui::window::shortcuts::ShortcutMsg;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let all = format!("{}+A", ocs_prefs::shortcuts::ACCEL);
        app.shortcut_editor.shortcut_bindings.remove(&all);
        app.prefs.cui_page = "keyboard".into();
        let _ = app.open_customize(None);
        assert_eq!(
            app.shortcut_editor.shortcut_editor_rows.len(),
            app.shortcut_editor.shortcut_bindings.len()
        );
        let _ = app.update(crate::app::Message::Shortcut(ShortcutMsg::EditorResetConfirm));
        let _ = app.update_cui_editor(Msg::Ok);
        assert_eq!(
            app.shortcut_editor.shortcut_bindings.get(&all).map(String::as_str),
            Some("SELECTALL")
        );
        app.prefs.cui_page = "aliases".into();
        let _ = app.open_customize(None);
        assert_eq!(app.alias_editor.alias_editor_rows.len(), app.command_aliases.len());
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// A command of the user's with a macro gets a key as it is picked for a
    /// new shortcut; the key runs the whole macro, is kept in the customization
    /// file, and goes with a row taken out. A command the file does not have
    /// yet is made in it.
    #[test]
    fn a_macro_picked_for_a_shortcut_gets_a_key() {
        use crate::ui::cui::{command::CommandDef, CuiFile};
        use crate::ui::window::cui_editor::{tools::command_draft, ToolDraft};
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.cui.set_user(CuiFile {
            commands: vec![CommandDef {
                id: "my_dot".into(),
                name: "My dot".into(),
                macro_: "^C^C_CIRCLE;5,5;2".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        app.cui_changed();
        let _ = app.open_customize(None);
        let _ = app.update_cui_editor(Msg::Tab(crate::ui::window::cui_editor::Tab::Keyboard));
        let press = |app: &mut OpenCADStudio, key: &str| {
            let _ = app.update(Message::Shortcut(ShortcutMsg::CaptureKey(key.into())));
        };
        let dot = app.cui.resolved().command("my_dot").map(command_draft);
        let dot = dot.expect("the command");
        let _ = app.with_cui_draft(|app| app.give_key_command(&dot, None));
        press(&mut app, "CTRL+SHIFT+F6");
        let view = app.keys_view();
        assert_eq!(view.rows[0].name, "My dot");
        assert_eq!(view.rows[0].command.as_deref(), Some("my_dot"));
        drop(view);
        assert_eq!(app.keys_of_command("my_dot"), ["CTRL+SHIFT+F6"]);
        let plugin = ToolDraft {
            title: "Dot there".into(),
            command: "^C^C_CIRCLE;\\;3".into(),
            ..Default::default()
        };
        let _ = app.with_cui_draft(|app| app.give_key_command(&plugin, None));
        press(&mut app, "CTRL+SHIFT+F7");
        let _ = app.update_cui_editor(Msg::Apply);
        let keys = |app: &OpenCADStudio| app.cui.user().accelerators.clone();
        assert_eq!(keys(&app).len(), 2, "{:?}", keys(&app));
        let kept = app.cui.user().keys_of("my_dot").join(" ");
        assert_eq!(kept, "Ctrl+Shift+F6");
        assert!(!app
            .current_config()
            .shortcuts
            .bindings
            .values()
            .any(|action| action.starts_with("CUI:")));

        let circles = |app: &OpenCADStudio| {
            let document = &app.tabs[app.active_tab].scene.session.document;
            let circle = |e: &&document::EntityType| matches!(e, document::EntityType::Circle(_));
            document.entities().filter(circle).count()
        };
        // Another page: nothing waits for a key any more.
        let _ = app.update(Message::Shortcut(ShortcutMsg::CaptureStart(0)));
        assert!(app.shortcut_editor.capturing());
        let _ = app.update_cui_editor(Msg::Tab(crate::ui::window::cui_editor::Tab::Toolbars));
        assert!(!app.shortcut_editor.capturing());
        let _ = app.update_cui_editor(Msg::Tab(crate::ui::window::cui_editor::Tab::Keyboard));

        let run = |app: &mut OpenCADStudio, key: &str| {
            let task = app.run_shortcut(key);
            app.drive_headless_task(task).expect("the key runs");
        };
        run(&mut app, "CTRL+SHIFT+F6");
        assert_eq!(circles(&app), 1);

        let rows = &app.shortcut_editor.shortcut_editor_rows;
        let row = rows.iter().position(|(key, _)| key == "CTRL+SHIFT+F6");
        let row = row.expect("its row");
        let _ = app.update(Message::Shortcut(ShortcutMsg::EditorRemove(row)));
        let _ = app.update_cui_editor(Msg::Apply);
        run(&mut app, "CTRL+SHIFT+F6");
        assert_eq!(circles(&app), 1);
        let _ = crate::ui::cui::store::save_user(&CuiFile::default());
    }

    /// Every key OCS comes with shows as it came, by the command it runs or
    /// by its built-in name; picked, its command is the one the properties
    /// show, also once its macro is changed.
    #[test]
    fn every_shipped_key_shows_its_command() {
        use crate::ui::window::cui_editor::TreeTarget;
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.open_cui_keys_page();
        let view = app.keys_view();
        for row in &view.rows {
            assert!(!row.edited && !row.unknown, "{row:?}");
            assert!(row.built_in || row.command.is_some(), "{row:?}");
        }
        drop(view);
        let _ = app.update_cui_editor(Msg::Reveal(TreeTarget::KeyNamed("F3".into())));
        assert_eq!(app.picked_command_id().as_deref(), Some("osnaptoggle"));
        assert_eq!(app.keys_of_command("osnaptoggle"), ["F3"]);
        let _ = app.update_cui_editor(Msg::Command("^C^C_CIRCLE;\\;3".into()));
        assert_eq!(app.picked_command_id().as_deref(), Some("osnaptoggle"));
        assert!(app.cui_page_edits().0.is_empty());
    }

    /// A key that starts a macro in a loaded file runs it too.
    #[test]
    fn a_macro_of_a_loaded_file_runs_by_its_key() {
        use crate::ui::cui::{command::CommandDef, Accelerator, CuiFile};
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.cui.load_partial(CuiFile {
            group: "OFFICE".into(),
            commands: vec![CommandDef {
                id: "dot".into(),
                name: "Dot".into(),
                macro_: "^C^C_CIRCLE;5,5;2".into(),
                ..Default::default()
            }],
            accelerators: vec![Accelerator {
                key: "Ctrl+Shift+F8".into(),
                command: "dot".into(),
            }],
            ..Default::default()
        });
        app.cui_changed();
        let task = app.run_shortcut("CTRL+SHIFT+F8");
        app.drive_headless_task(task).expect("the key runs");
        let document = &app.tabs[app.active_tab].scene.session.document;
        let circle = |e: &&document::EntityType| matches!(e, document::EntityType::Circle(_));
        assert_eq!(document.entities().filter(circle).count(), 1);
    }

    /// Ctrl+I steps COORDS through 0, 1 and 2, also while a command runs.
    #[test]
    fn ctrl_i_steps_the_coordinates() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let task = app.run_command_line("LINE");
        app.drive_headless_task(task).expect("LINE starts");
        let now = |app: &OpenCADStudio| app.diesel("$(getvar,COORDS)");
        let mut seen = vec![now(&app)];
        for _ in 0..3 {
            // The customization file's Ctrl is that key on a Mac too.
            let task = app.run_shortcut("CTRL+I");
            app.drive_headless_task(task).expect("the key runs");
            seen.push(now(&app));
        }
        assert_eq!(seen, ["2", "0", "1", "2"]);
        assert!(app.tabs[app.active_tab].active_cmd.is_some());
    }
}
