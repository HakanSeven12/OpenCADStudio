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
            lisp: &self.cui_lisp.view,
            lisp_commands: &self.command_line.registered_commands,
            lisp_plugin: state.node != crate::ui::window::cui_editor::Node::Lisp
                || self.lisp_plugin_on(),
            keys: (state.node == crate::ui::window::cui_editor::Node::Keyboard)
                .then(|| self.keys_view()),
            aliases: (state.node == crate::ui::window::cui_editor::Node::Aliases)
                .then(|| self.aliases_view()),
            keys_of: Some(Box::new(move |id: &str| self.keys_of_command(id))),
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

    /// Commands of `rows` of the Keyboard shortcuts page that nothing runs:
    /// aliases and the user's own commands run from a key too.
    pub(in crate::app) fn unknown_key_commands(
        &self,
        rows: &[(String, String)],
    ) -> rustc_hash::FxHashSet<String> {
        let own = self.ribbon.user_commands().iter();
        let own = own.map(|command| command.name.to_uppercase());
        self.unknown_commands(rows, self.command_aliases.keys().cloned().chain(own))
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
            // One a plugin knows by the prefix of its commands.
            .filter(|command| !crate::plugin::registry::advertises(self, command))
            .map(str::to_string)
            .collect()
    }

    /// What `command` does, in a few words: a user's command's tooltip or
    /// label, a built-in one's ribbon name, or what an alias stands for.
    pub(in crate::app) fn command_does(&self, command: &str) -> String {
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
