//! The Keyboard shortcuts and Command aliases pages of Customize User
//! Interface: what is changed in their rows waits for Apply or OK, as the
//! rest of the window does.

use std::collections::BTreeMap;

use crate::app::OpenCADStudio;
use crate::ui::window::cui_editor::Dialog;
use crate::ui::window::shortcuts::normalize_key;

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
    /// change, or a new row with something typed in it.
    pub(in crate::app) fn cui_pages_changed(&self) -> bool {
        let Some(state) = self.cui_editor.as_ref() else {
            return false;
        };
        let started = |loaded: bool, pending: bool, rows: &[(String, String)]| {
            let typed = |(name, command): &(String, String)| {
                !name.trim().is_empty() || !command.trim().is_empty()
            };
            loaded && pending && rows.first().is_some_and(typed)
        };
        let (keys, aliases) = (&self.shortcut_editor, &self.alias_editor);
        if started(
            state.keys_loaded,
            keys.shortcut_pending_add,
            &keys.shortcut_editor_rows,
        ) || started(
            state.aliases_loaded,
            aliases.alias_pending_add,
            &aliases.alias_editor_rows,
        ) {
            return true;
        }
        let (keys, aliases) = self.cui_page_edits();
        !keys.is_empty() || !aliases.is_empty()
    }

    /// Whether a key or an alias is used twice: then its page shows, with a
    /// message naming it, and nothing may be applied.
    pub(in crate::app) fn refuse_used_twice(&mut self) -> bool {
        let Some(state) = self.cui_editor.as_ref() else {
            return false;
        };
        let (keys_loaded, aliases_loaded) = (state.keys_loaded, state.aliases_loaded);
        let twice = used_twice(&self.shortcut_editor.shortcut_editor_rows, normalize_key);
        if keys_loaded && !twice.is_empty() {
            let line = |(key, command): (&String, &String)| {
                crate::tf!("Shortcut already used for command: {} → {}", key, command).into_owned()
            };
            let lines: Vec<String> = twice.iter().map(line).collect();
            self.show_cui_keys();
            let heading = crate::tr!("ribbon-customize", "shortcuts");
            self.ask_in_customize(Dialog::Notice(heading, lines.join("\n")));
            return true;
        }
        let twice = used_twice(&self.alias_editor.alias_editor_rows, alias_name);
        if aliases_loaded && !twice.is_empty() {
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

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use crate::ui::window::cui_editor::{Dialog, Msg};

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

    /// Keys and aliases wait: closing without them asks and drops them, a
    /// key used twice stops Apply, and Apply puts them in effect.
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
        let again = (KEY.to_string(), "CIRCLE".to_string());
        app.shortcut_editor.shortcut_editor_rows.push(again);
        let _ = app.update_cui_editor(Msg::Ok);
        assert!(matches!(dialog(&app), Some(Dialog::Notice(..))));
        assert_eq!(bound(&app), [None, None]);
        app.shortcut_editor.shortcut_editor_rows.pop();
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
}
