//! What the Customize User Interface window reads of the application.

use crate::app::OpenCADStudio;

impl OpenCADStudio {
    /// What the Customize window reads.
    pub(crate) fn cui_ctx(&self) -> Option<crate::ui::window::cui_editor::Ctx<'_>> {
        let state = self.cui_editor.as_ref()?;
        // The window shows its working copy.
        let cui = state.draft.as_ref().map_or(&self.cui, |draft| &draft.cui);
        Some(crate::ui::window::cui_editor::Ctx {
            state,
            cui: cui.resolved(),
            boxes: cui.toolboxes(),
            main: cui.main(),
            user: cui.user(),
            toolboxes: crate::ui::window::cui_editor::tools::sources(cui),
            partials: cui
                .partials()
                .iter()
                .map(|partial| partial.group.clone())
                .collect(),
            loaded: cui,
            main_file: crate::ui::cui::store::user_file()
                .map(|file| file.display().to_string())
                .unwrap_or_default(),
            changes: if state.dialog == Some(crate::ui::window::cui_editor::Dialog::Manage) {
                crate::ui::cui::changes::changes(cui)
            } else {
                Vec::new()
            },
            mbutton_pan: self.prefs.mbutton_pan,
            current_workspace: self.workspace_name(),
            changed: self.cui_draft_changed(),
            active: self.tool_active(crate::app::ModalKind::Cui),
            ribbon: Some(&self.ribbon),
            base: cui.base_commands(),
            below_user: cui.below_user(),
            applied: self.cui.resolved(),
            keys: (state.node == crate::ui::window::cui_editor::Node::Keyboard)
                .then(|| self.keys_view(state.keys_selected)),
            aliases: (state.node == crate::ui::window::cui_editor::Node::Aliases)
                .then(|| self.aliases_view()),
            does: Some(Box::new(move |command: &str| self.command_does(command))),
            guides: Default::default(),
            toolbar_look: Some(crate::ui::window::cui_editor::ToolbarLook {
                size: self.toolbar_button_size(),
                flyout_last: &self.prefs.flyout_last,
                controls: Box::new(move |kind, width, alias: &str, vertical| {
                    self.toolbar_control(kind, width, alias, vertical)
                }),
            }),
        })
    }

    /// What the application finds out about the shortcut editor's rows:
    /// keys taken twice, commands it cannot run, the row offering
    /// suggestions and those suggestions.
    #[allow(clippy::type_complexity)]
    fn shortcut_findings(
        &self,
    ) -> (
        rustc_hash::FxHashSet<String>,
        Vec<(String, String)>,
        rustc_hash::FxHashSet<String>,
        Option<usize>,
        Vec<String>,
    ) {
        // Keys claimed by two rows — the cells turn red and a persistent
        // warning names the command already using each key.
        let (duplicate_set, duplicate_conflicts) = duplicate_rows(
            &self.shortcut_editor.shortcut_editor_rows,
            crate::app::shortcuts::normalize_key,
        );
        // Aliases and the user's own commands run from a key too.
        let own = self.command_aliases.keys().cloned().chain(
            self.ribbon
                .user_commands()
                .iter()
                .map(|command| command.name.to_uppercase()),
        );
        let unknown_set =
            self.unknown_commands(&self.shortcut_editor.shortcut_editor_rows, own);
        // The row being typed in offers the commands the command line would
        // complete its text to.
        let suggest_row = self.shortcut_editor.shortcut_suggest.as_ref().and_then(|(idx, typed)| {
            let (_, command) = self.shortcut_editor.shortcut_editor_rows.get(*idx)?;
            (command == typed).then_some(*idx)
        });
        let suggestions = suggest_row.map_or_else(Vec::new, |idx| {
            crate::ui::window::shortcuts::suggestions(
                &self.shortcut_editor.shortcut_editor_rows[idx].1,
                self.command_line.command_names,
                &self.command_line.dynamic_commands,
                &self.command_aliases,
            )
        });
        (
            duplicate_set,
            duplicate_conflicts,
            unknown_set,
            suggest_row,
            suggestions,
        )
    }

    /// The Keyboard shortcuts page of Customize User Interface.
    fn keys_view(&self, selected: Option<usize>) -> crate::ui::window::shortcuts::KeysView<'_> {
        let (duplicate_keys, duplicate_conflicts, unknown_commands, suggest_row, suggestions) =
            self.shortcut_findings();
        crate::ui::window::shortcuts::KeysView {
            rows: &self.shortcut_editor.shortcut_editor_rows,
            filter: &self.shortcut_editor.shortcut_filter,
            capture_row: self.shortcut_editor.shortcut_capture_row,
            suggest_row,
            suggestions,
            pending_add: self.shortcut_editor.shortcut_pending_add,
            reset_confirm: self.shortcut_editor.shortcut_reset_confirm,
            duplicate_keys,
            duplicate_conflicts,
            unknown_commands,
            selected,
        }
    }

    /// The Command aliases page of Customize User Interface: the alias
    /// editor's rows with the aliases used twice and the unknown commands.
    fn aliases_view(&self) -> crate::ui::window::alias_editor::AliasView<'_> {
        let rows = &self.alias_editor.alias_editor_rows;
        let (duplicate_aliases, duplicate_conflicts) = duplicate_rows(rows, |alias| alias.trim().to_uppercase());
        let unknown_commands = self.unknown_alias_commands();
        crate::ui::window::alias_editor::AliasView {
            rows,
            filter: &self.alias_editor.alias_filter,
            pending_add: self.alias_editor.alias_pending_add,
            reset_confirm: self.alias_editor.alias_reset_confirm,
            duplicate_aliases,
            duplicate_conflicts,
            unknown_commands,
            import_report: &self.alias_editor.alias_import_report,
            sort: self.alias_editor.alias_sort,
        }
    }

    /// Commands of the alias editor's rows the dispatcher can't run.
    fn unknown_alias_commands(&self) -> rustc_hash::FxHashSet<String> {
        self.unknown_commands(&self.alias_editor.alias_editor_rows, [])
    }

    /// Commands of `rows` that nothing runs: not a registered command, a
    /// plugin's, an input action or one of `more`.
    fn unknown_commands(
        &self,
        rows: &[(String, String)],
        more: impl IntoIterator<Item = String>,
    ) -> rustc_hash::FxHashSet<String> {
        let actions = crate::app::shortcuts::INPUT_ACTIONS.iter();
        let valid: rustc_hash::FxHashSet<String> = crate::app::commands::command_names()
            .iter()
            .map(|name| name.to_uppercase())
            .chain(
                self.command_line
                    .dynamic_commands
                    .iter()
                    .map(|command| command.to_uppercase()),
            )
            .chain(actions.map(|action| action.to_string()))
            .chain(more)
            .collect();
        rows.iter()
            .map(|(_, command)| command.trim())
            .filter(|command| !command.is_empty() && !valid.contains(*command))
            .map(str::to_string)
            .collect()
    }

    /// What `command` does, in a few words: a user's command's tooltip or
    /// label, a built-in one's ribbon name, or what an alias stands for.
    fn command_does(&self, command: &str) -> String {
        let command = command.trim();
        if command.is_empty() {
            return String::new();
        }
        if let Some(own) = crate::ui::user_commands::find(self.ribbon.user_commands(), command) {
            return [&own.tooltip, &own.label]
                .into_iter()
                .find(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| crate::tr!("ribbon-customize", "my-command"));
        }
        let upper = command.to_ascii_uppercase();
        if let Some(name) = crate::ui::command_table::command_name(&upper) {
            return crate::t!(&name).into_owned();
        }
        if let Some(target) = self.command_aliases.get(&upper) {
            return format!("= {target}");
        }
        String::new()
    }
}

fn duplicate_rows(
    rows: &[(String, String)],
    normalize: impl Fn(&str) -> String,
) -> (rustc_hash::FxHashSet<String>, Vec<(String, String)>) {
    let mut grouped: std::collections::BTreeMap<String, Vec<&(String, String)>> =
        std::collections::BTreeMap::new();
    for row in rows {
        let key = normalize(&row.0);
        if !key.is_empty() {
            grouped.entry(key).or_default().push(row);
        }
    }

    let duplicates: Vec<_> = grouped
        .into_iter()
        .filter(|(_, rows)| rows.len() > 1)
        .map(|(key, rows)| {
            // Report the established binding: the first duplicate row with a
            // non-empty command, matching both editors' previous behavior.
            let command = rows
                .iter()
                .find(|(_, command)| !command.is_empty())
                .map(|(_, command)| command.clone())
                .unwrap_or_default();
            (key, command)
        })
        .collect();
    let duplicate_set = duplicates.iter().map(|(key, _)| key.clone()).collect();
    (duplicate_set, duplicates)
}
