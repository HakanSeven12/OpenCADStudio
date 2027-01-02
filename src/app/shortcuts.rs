//! Editable keyboard shortcut table shared by the CUI dialog and key events.

use super::{Message, OpenCADStudio};
use iced::Task;
use rustc_hash::{FxHashMap, FxHashSet};
#[cfg(test)]
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::command_line::CommandHistoryMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::SpaceMouseMsg;
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::ViewCubeMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ClipboardMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::SpaceMsg;
use crate::ui::messages::SelectionEditMsg;

/// True when the live `SPACE` binding resolves to something other than
/// `COMMANDSPACE`. The view's key-dispatch closure must stay a non-capturing fn
/// pointer, so instead of reading the binding map it reads this flag when a
/// text field reports a Captured space. When SPACE is default-bound to
/// COMMANDSPACE the flag is false and the text field keeps the space for
/// typing; when SPACE is rebound (e.g. to FINALIZE) the flag is true so the
/// Captured space still fires its shortcut. (#1710)
pub(crate) static SPACE_REBOUND_OFF_COMMANDSPACE: AtomicBool = AtomicBool::new(false);

/// Recompute the SPACE-dispatch flag from the current binding map. Call after
/// every change to `shortcut_bindings`. (#1710)
pub(super) fn sync_space_dispatch_flag(bindings: &FxHashMap<String, String>) {
    SPACE_REBOUND_OFF_COMMANDSPACE
        .store(space_rebound_off_commandspace(bindings), Ordering::Relaxed);
}

/// Whether `SPACE` is bound to something other than `COMMANDSPACE`. (#1710)
pub(crate) fn space_rebound_off_commandspace(bindings: &FxHashMap<String, String>) -> bool {
    matches!(bindings.get("SPACE"), Some(cmd) if cmd != "COMMANDSPACE")
}

pub(super) use ocs_prefs::shortcuts::ACCEL;

pub(super) use ocs_prefs::shortcuts::default_bindings;


/// Split one leading CSV field off `text`: either a quoted field (with `""`
/// as an escaped quote) or a bare one running to the next comma. Returns the
/// field and the text after the separating comma (empty when none).
fn csv_field(text: &str) -> Option<(String, &str)> {
    let text = text.trim_start();
    if let Some(body) = text.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = body.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c != '"' {
                out.push(c);
            } else if matches!(chars.peek(), Some((_, '"'))) {
                out.push('"');
                chars.next();
            } else {
                let rest = body[i + 1..].trim_start();
                return match rest.strip_prefix(',') {
                    Some(rest) => Some((out, rest)),
                    None if rest.is_empty() => Some((out, rest)),
                    None => None,
                };
            }
        }
        None
    } else {
        Some(match text.split_once(',') {
            Some((field, rest)) => (field.trim().to_string(), rest),
            None => (text.trim().to_string(), ""),
        })
    }
}

/// Split one import line into its raw key and command text. Accepts the
/// tab-separated text and the comma-separated file written by the editor's
/// Export, and the "KEY COMMAND" line of CUIEXPORT.
fn split_import_line(line: &str) -> Option<(String, String)> {
    if line.starts_with('"') {
        let (key, rest) = csv_field(line)?;
        let (command, _) = csv_field(rest)?;
        return Some((key, command));
    }
    if let Some((key, command)) = line.split_once('\t') {
        return Some((key.trim().to_string(), command.trim().to_string()));
    }
    // First separator: whitespace (CUIEXPORT) or comma (csv). A comma that
    // directly follows `+` (e.g. `CTRL+,`) or starts the line (the bare `,`
    // key of a CUIEXPORT line) belongs to the key.
    let mut prev = None;
    for (i, c) in line.char_indices() {
        if c.is_whitespace() || (c == ',' && !matches!(prev, None | Some('+'))) {
            let (key, rest) = (&line[..i], &line[i..]);
            let rest = if c == ',' {
                csv_field(&rest[1..])?.0
            } else {
                rest.trim().to_string()
            };
            return Some((key.trim().to_string(), rest));
        }
        prev = Some(c);
    }
    None
}

/// Parse shortcut text: tab-separated or comma-separated rows as written by
/// the shortcut editor's Export, or "KEY COMMAND" lines as written by
/// CUIEXPORT. Blank lines, `#` comments and the Key/Command header are
/// ignored; lines without a usable key and command are skipped and counted.
/// Keys come back normalized and commands uppercased.
pub(super) fn parse_shortcut_import(text: &str) -> (Vec<(String, String)>, usize) {
    let mut rows = Vec::new();
    let mut skipped = 0usize;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match split_import_line(line) {
            Some((key, command)) => push_import_row(&mut rows, &mut skipped, &key, &command),
            None => skipped += 1,
        }
    }
    (rows, skipped)
}

/// The one rule every import source shares for a raw key/command pair: the
/// Key/Command header is dropped, a pair with a control character or without
/// a usable key and command is counted as skipped.
fn push_import_row(
    rows: &mut Vec<(String, String)>,
    skipped: &mut usize,
    key: &str,
    command: &str,
) {
    let is = |value: &str, word: &str, translated: &str| {
        value.trim().eq_ignore_ascii_case(word) || value.trim().eq_ignore_ascii_case(translated)
    };
    if is(key, "Key", &crate::t!("Key")) && is(command, "Command", &crate::t!("Command")) {
        return;
    }
    if key.chars().chain(command.chars()).any(char::is_control) {
        *skipped += 1;
        return;
    }
    let key = normalize_key(key);
    let command = command.trim().to_uppercase();
    if key.is_empty() || command.is_empty() {
        *skipped += 1;
    } else {
        rows.push((key, command));
    }
}

pub(super) use crate::ui::window::shortcuts::normalize_key;
use crate::ui::window::shortcuts::{
    built_in_name, cui_action_id, is_built_in, KeyCommands, KeyRow, KeysView, PluginKey, PluginKeys,
};
/// Keys that used to bypass focused widgets. Clipboard and selection commands
/// intentionally stay out so text fields retain their native shortcuts.
pub(super) fn is_global_key(key: &str) -> bool {
    let base = key.rsplit('+').next().unwrap_or(key);
    is_function_key(base)
        || matches!(base, "ESCAPE")
        || (key.starts_with(ACCEL)
            && !matches!(key.rsplit('+').next(), Some("A" | "C" | "V" | "X")))
}

/// The chords a text field takes for its own text. The empty command line has
/// none, so there they are the drawing's (#6372). Ctrl+V is not one: the
/// field leaves it to the paste shortcut, which looks at the focus itself.
pub(super) fn is_text_chord(key: &str) -> bool {
    key.starts_with(ACCEL) && matches!(key.rsplit('+').next(), Some("A" | "C" | "X"))
}

/// Whether `key`, without its modifiers, is F1, F2 and so on.
pub(super) fn is_function_key(key: &str) -> bool {
    key.strip_prefix('F')
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit()))
}

/// The `[shortcuts]` of a plugin's `plugin.toml` from the `line`s of that
/// section: the key as the table writes it, and the command it runs. Function
/// keys only, with or without modifiers, so that no plugin takes a key used
/// for typing or for the usual Ctrl commands.
pub(super) fn plugin_shortcut(line: &str) -> Option<(String, String)> {
    let text = |part: &str| {
        let part = part.trim();
        match part.chars().next() {
            // A comment may follow the closing quote.
            Some(quote @ ('"' | '\'')) => part[1..].split(quote).next().unwrap_or("").to_string(),
            _ => part.split('#').next().unwrap_or("").to_string(),
        }
    };
    let (key, command) = line.split_once('=')?;
    let key = normalize_key(&text(key));
    let command = text(command).trim().to_string();
    (is_function_key(key.rsplit('+').next()?) && !command.is_empty()).then_some((key, command))
}

pub(super) fn is_named_key(key: &str) -> bool {
    matches!(
        key,
        "ENTER"
            | "SPACE"
            | "ESCAPE"
            | "DELETE"
            | "BACKSPACE"
            | "TAB"
            | "UP"
            | "DOWN"
            | "LEFT"
            | "RIGHT"
            | "HOME"
            | "END"
            | "PAGEUP"
            | "PAGEDOWN"
            | "INSERT"
    ) || is_function_key(key)
}

/// Input actions `run_shortcut` resolves directly instead of routing through
/// the command dispatcher — valid shortcut commands that never appear in the
/// command registry. Used to validate the shortcut editor's command column.
pub(in crate::app) const INPUT_ACTIONS: &[&str] = &[
    "SPACEMOUSEFIT",
    "SPACEMOUSETOP",
    "FINALIZE",
    "COMMANDSPACE",
    "CANCEL",
    "DELETESELECTED",
    "BACKSPACE",
    "CYCLECOORDS",
    "DYNTAB",
    "DYNTABPREV",
    "HISTORYPREV",
    "HISTORYNEXT",
    "CARETLEFT",
    "CARETRIGHT",
    "COMMANDHISTORY",
    "TOGGLEOSNAP",
    "TOGGLE3DOSNAP",
    "TOGGLEDUCS",
    "OTRACK",
    "DYNINPUT",
    "TOGGLESELECTIONCYCLING",
    "SELECTIONCYCLE",
    "QPTOGGLE",
    "TOGGLEGROUPS",
    "NEXTVIEWPORT",
    "SELECTALL",
    "PASTECLIP",
    // The quad cursor menu's master toggle (docs/quad-menu.md §3.6).
    "QUADTOGGLE",
    "SNAPMENU",
    "NEXTDRAWING",
    "PREVDRAWING",
    "NEXTLAYOUT",
    "PREVLAYOUT",
];

/// The key of the table as the customization file writes it
/// (`CTRL+SHIFT+K` → `Ctrl+Shift+K`); none for one it cannot hold (with
/// Cmd).
pub(crate) fn cui_key_text(key: &str) -> Option<String> {
    let parts: Vec<&str> = key.split('+').collect();
    let (last, modifiers) = parts.split_last()?;
    if last.is_empty() || modifiers.iter().any(|m| m.is_empty()) {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for modifier in modifiers {
        out.push(
            match *modifier {
                "CTRL" => "Ctrl",
                "ALT" => "Alt",
                "SHIFT" => "Shift",
                _ => return None,
            }
            .to_string(),
        );
    }
    let function_key = last.len() > 1
        && last.starts_with('F')
        && last[1..].chars().all(|c| c.is_ascii_digit());
    out.push(match *last {
        "DELETE" => "Del".to_string(),
        key if key.chars().count() == 1 || function_key => key.to_string(),
        key => {
            let mut chars = key.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_string() + &chars.as_str().to_lowercase()
            })
        }
    });
    Some(out.join("+"))
}

/// The key of the table for a key as the customization file writes it.
pub(crate) fn table_key(text: &str) -> String {
    let key = normalize_key(text);
    // The file's `Del` is the table's Delete.
    match key.rsplit_once('+') {
        Some((modifiers, "DEL")) => format!("{modifiers}+DELETE"),
        None if key == "DEL" => "DELETE".to_string(),
        _ => key,
    }
}

fn same_key(a: &str, b: &str) -> bool {
    table_key(a) == table_key(b)
}

/// What a key of `command` runs in the key table: its command's name, when
/// its macro runs just that command, else the command by its id. `None` when
/// its macro types nothing.
pub(in crate::app) fn command_action(
    command: &crate::ui::cui::command::CommandDef,
) -> Option<String> {
    use crate::ui::cui::xml::macro_rows;
    macro_action(&command.macro_).or_else(|| {
        let macro_ = command.macro_.trim();
        (macro_.starts_with("$M=") || macro_rows(macro_).is_some())
            .then(|| crate::ui::window::shortcuts::cui_action(&command.id))
    })
}

/// The command `macro_` runs, by its plain name, when it runs just that.
pub(crate) fn macro_action(macro_: &str) -> Option<String> {
    let plain = |text: &str| {
        text.trim()
            .trim_start_matches(['\'', '_', '.'])
            .to_ascii_uppercase()
    };
    let verb = plain(&crate::ui::cui::xml::macro_command(macro_)?);
    let line = plain(&crate::ui::cui::xml::macro_as_line(macro_)?);
    (!verb.is_empty() && line == verb).then_some(verb)
}

/// The commands of `file` by what their keys run (the first of each).
pub(in crate::app) fn commands_by_action(
    file: &crate::ui::cui::CuiFile,
) -> FxHashMap<String, String> {
    let mut out = FxHashMap::default();
    for command in &file.commands {
        if let Some(action) = command_action(command) {
            out.entry(action).or_insert_with(|| command.id.clone());
        }
    }
    out
}

/// OCS's key actions that do what a command does, with more to it: they also
/// work in the text editor, a list or a running command.
const SAME_ACTIONS: [(&str, &str); 4] = [
    ("SAVE", "QSAVE"),
    ("UNDO", "U"),
    ("DELETESELECTED", "ERASE"),
    ("SELECTALL", "AI_SELALL"),
];

/// Whether OCS's key action `own` is what `command` does.
fn same_action(own: &str, command: &str) -> bool {
    own == command || SAME_ACTIONS.contains(&(own, command))
}

/// What the customization files `cui` say about keys.
fn key_commands_of(cui: &crate::ui::cui::merge::Cui) -> KeyCommands {
    let resolved = cui.resolved();
    let given = |file: &crate::ui::cui::CuiFile| {
        let mut out: FxHashMap<String, (String, String)> = FxHashMap::default();
        for key in file.accelerators.iter().filter(|a| !a.key.is_empty()) {
            // As the command is now, also for what the files below say.
            let command = resolved.command(&key.command);
            if let Some((command, action)) = command.and_then(|c| Some((c, command_action(c)?))) {
                let entry = out.entry(table_key(&key.key));
                entry.or_insert((action, command.id.clone()));
            }
        }
        out
    };
    let below = given(cui.below_user());
    let in_cui = defaults_in_cui();
    let mut defaults = FxHashMap::default();
    for (key, action) in default_bindings() {
        let now = below.get(&key).filter(|_| in_cui.contains_key(&key));
        defaults.insert(key, now.map_or(action, |(now, _)| now.clone()));
    }
    let mut files = FxHashMap::default();
    for (key, (action, id)) in &below {
        let of = |p: &&crate::ui::cui::CuiFile| {
            crate::ui::cui::merge::without_group(&p.group, id).is_some()
        };
        if !defaults.contains_key(key) {
            if let Some(partial) = cui.partials().iter().find(of) {
                files.insert(key.clone(), partial.group.clone());
            }
            defaults.insert(key.clone(), action.clone());
        }
    }
    KeyCommands {
        of: cui.revision(),
        given: given(resolved),
        by_action: commands_by_action(resolved),
        defaults,
        files,
    }
}

/// The command of the customization file that `key` runs with `action`, by
/// its id: none for OCS's built-in actions and a plugin's command.
fn command_of_key(keys: &KeyCommands, key: &str, action: &str) -> Option<String> {
    if let Some(id) = cui_action_id(action) {
        return Some(id.to_string());
    }
    if is_built_in(action) {
        return None;
    }
    if let Some((_, id)) = keys
        .given
        .get(key)
        .filter(|(its, _)| same_action(action, its))
    {
        return Some(id.clone());
    }
    let same = SAME_ACTIONS.iter().find(|(own, _)| *own == action);
    let same = same.and_then(|(_, command)| keys.by_action.get(*command));
    keys.by_action.get(action).or(same).cloned()
}

/// The keys `file` gives its commands, as the key table holds them.
fn cui_key_bindings(file: &crate::ui::cui::CuiFile) -> FxHashMap<String, String> {
    let mut out = FxHashMap::default();
    for accelerator in &file.accelerators {
        let action = file.command(&accelerator.command).and_then(command_action);
        if let (Some(action), false) = (action, accelerator.key.is_empty()) {
            out.entry(table_key(&accelerator.key)).or_insert(action);
        }
    }
    out
}

/// Default keys of the settings that the shipped customization file took over
/// after the others. Settings from before that keep them, or know them as
/// taken out.
const KEYS_MOVED_LATER: [&str; 2] = ["CTRL+H", "CTRL+SHIFT+P"];

/// The default keys the shipped customization file gives the same command:
/// the settings do not keep these.
pub(in crate::app) fn defaults_in_cui() -> FxHashMap<String, String> {
    let shipped = cui_key_bindings(crate::ui::cui::main_cui());
    default_bindings()
        .into_iter()
        .filter(|(key, action)| shipped.get(key) == Some(action))
        .collect()
}

/// The default keys the user took out of the `saved` settings, which the
/// customization file must not bring back.
pub(in crate::app) fn keys_taken_out(
    saved: &crate::app::config::ShortcutConfig,
) -> FxHashSet<String> {
    let missing = saved
        .known_defaults
        .iter()
        .filter(|key| !saved.bindings.contains_key(*key));
    let later = |key: &str| KEYS_MOVED_LATER.contains(&key);
    if saved.keys_in_cui {
        return missing.filter(|key| later(key)).cloned().collect();
    }
    // An earlier version saved settings whose keys were in the customization
    // file: it took them all for taken out. Nobody takes out every one.
    let mut in_cui = defaults_in_cui();
    in_cui.retain(|key, _| !later(key));
    let lost = !in_cui
        .iter()
        .any(|(key, action)| saved.bindings.get(key) == Some(action));
    missing
        .filter(|key| !lost || !in_cui.contains_key(*key))
        .cloned()
        .collect()
}

/// The keys as the Keyboard shortcuts page of Customize User Interface shows
/// them, in the window's working copy.
impl OpenCADStudio {
    /// The customization as the window has it.
    fn keys_cui(&self) -> &crate::ui::cui::merge::Cui {
        let draft = self.cui_editor.as_ref().and_then(|s| s.draft.as_ref());
        draft.map_or(&self.cui, |draft| &draft.cui)
    }

    /// What the customization files say about keys.
    pub(in crate::app) fn key_commands(&self) -> std::rc::Rc<KeyCommands> {
        let cui = self.keys_cui();
        let Some(state) = self.cui_editor.as_ref() else {
            return key_commands_of(cui).into();
        };
        let mut kept = state.key_commands.borrow_mut();
        if kept.of != cui.revision() {
            *kept = key_commands_of(cui).into();
        }
        kept.clone()
    }

    /// The command of the customization file that row `idx` of the page
    /// runs, by its id.
    pub(in crate::app) fn key_row_command(&self, idx: usize) -> Option<String> {
        let (key, action) = self.shortcut_editor.shortcut_editor_rows.get(idx)?;
        let id = command_of_key(&self.key_commands(), key, action)?;
        Some(self.keys_cui().resolved().command(&id)?.id.clone())
    }

    /// The keys of command `id`, those on the page not applied yet too.
    pub(in crate::app) fn keys_of_command(&self, id: &str) -> Vec<String> {
        let loaded = self.cui_editor.as_ref().is_some_and(|s| s.keys_loaded);
        let keys = self.key_commands();
        let runs = |key: &str, action: &str| {
            let its = (!key.is_empty()).then(|| command_of_key(&keys, key, action));
            its.flatten()
                .is_some_and(|its| its.eq_ignore_ascii_case(id))
        };
        let editor = &self.shortcut_editor;
        let mut out: Vec<String> = if loaded {
            let rows = editor.shortcut_editor_rows.iter();
            rows.filter(|(key, action)| runs(key, action))
                .map(|(key, _)| key.clone())
                .collect()
        } else {
            let rows = editor.shortcut_bindings.iter();
            rows.filter(|(key, action)| runs(key, action))
                .map(|(key, _)| key.clone())
                .collect()
        };
        out.sort();
        out
    }

    /// The name and the picture of what `key` runs with `action`, and its
    /// command's id.
    fn key_shown(
        &self,
        keys: &KeyCommands,
        key: &str,
        action: &str,
    ) -> (String, Option<&'static [u8]>, Option<String>) {
        let id = command_of_key(keys, key, action);
        if let Some(command) = id.and_then(|id| self.keys_cui().resolved().command(&id)) {
            let draft = crate::ui::window::cui_editor::tools::command_draft(command);
            let picture = crate::ui::window::cui_editor::tools::draft_picture(&draft);
            return (
                command.shown_name(),
                Some(picture),
                Some(command.id.clone()),
            );
        }
        // A plugin's command by the name of its button.
        let name = built_in_name(action)
            .or_else(|| {
                let name = crate::ui::command_table::command_name(action)?;
                Some(crate::t!(&name).into_owned())
            })
            .unwrap_or_else(|| action.to_string());
        let picture = match action {
            "TOGGLE3DOSNAP" => crate::ui::icons::builtin_icon("osnap"),
            "DYNINPUT" => crate::ui::icons::builtin_icon("dyn"),
            _ if is_built_in(action) => None,
            _ => crate::ui::command_table::command_icon(action),
        };
        (name, picture, None)
    }

    /// The Keyboard shortcuts page of Customize User Interface.
    pub(in crate::app) fn keys_view(&self) -> KeysView<'_> {
        let editor = &self.shortcut_editor;
        let keys = self.key_commands();
        let row = |(idx, (key, action)): (usize, &(String, String))| {
            let (name, picture, command) = self.key_shown(&keys, key, action);
            let original = editor.original(idx, &keys.defaults);
            let its_own = original.is_some_and(|its| its == (key.clone(), action.clone()));
            KeyRow {
                key: key.clone(),
                name,
                picture,
                command,
                built_in: is_built_in(action),
                file: its_own.then(|| keys.files.get(key).cloned()).flatten(),
                edited: !its_own,
                unknown: false,
                list: crate::ui::command_table::is_loaded_list(action),
            }
        };
        let rows = editor.shortcut_editor_rows.iter().enumerate();
        let mut rows: Vec<KeyRow> = rows.map(row).collect();
        let odd: Vec<(String, String)> = rows
            .iter()
            .zip(&editor.shortcut_editor_rows)
            .filter(|(row, _)| row.command.is_none() && !row.built_in)
            .map(|(_, row)| row.clone())
            .collect();
        if !odd.is_empty() {
            let unknown = self.unknown_key_commands(&odd);
            for (row, (_, action)) in rows.iter_mut().zip(&editor.shortcut_editor_rows) {
                row.unknown = row.command.is_none() && !row.list && unknown.contains(action.trim());
            }
        }
        let plugins = self.plugin_keys(&keys, &rows);
        let picked = editor.shortcut_selected;
        let came = picked.is_some_and(|idx| editor.original(idx, &keys.defaults).is_some());
        let runs = picked.and_then(|idx| editor.shortcut_editor_rows.get(idx));
        KeysView {
            rows,
            editor,
            came,
            help: runs.map_or_else(String::new, |(_, action)| self.command_does(action)),
            plugins,
        }
    }

    /// The keys the plugins in use bring; `rows` is the page's own.
    fn plugin_keys(&self, keys: &KeyCommands, rows: &[KeyRow]) -> Vec<PluginKeys> {
        let used: FxHashSet<&String> = self.plugin_ui.tab_owners.values().collect();
        let plugins = self.plugin_ui.external_plugins.iter();
        let plugins = plugins.filter(|plugin| used.contains(&plugin.id) && !plugin.shortcuts.is_empty());
        let key = |(key, action): (&String, &String)| {
            let (name, picture, _) = self.key_shown(keys, key, action);
            let has = rows.iter().find(|row| normalize_key(&row.key) == *key);
            PluginKey {
                key: key.clone(),
                action: action.clone(),
                name,
                picture,
                taken_by: has.map(|row| row.name.clone()),
            }
        };
        let of = |plugin: &crate::plugin::external::ExternalPlugin| PluginKeys {
            id: plugin.id.clone(),
            name: if plugin.name.is_empty() { plugin.id.clone() } else { plugin.name.clone() },
            keys: plugin.shortcuts.iter().map(key).collect(),
        };
        plugins.map(of).collect()
    }
}

impl OpenCADStudio {
    /// The default keys the settings were offered, without those the
    /// customization file has now: an earlier version, which does not read
    /// that file, then offers these again instead of taking them for taken
    /// out.
    pub(in crate::app) fn known_default_keys(&self) -> std::collections::BTreeSet<String> {
        let editor = &self.shortcut_editor;
        // Only the keys loading leaves to that file (see `apply_config`):
        // one a loaded file gives another command is known as taken out.
        let shipped = defaults_in_cui();
        let in_cui = |key: &String| {
            let action = editor.cui_bindings.get(key);
            shipped.contains_key(key)
                && action.is_some()
                && action == editor.shortcut_bindings.get(key)
        };
        default_bindings()
            .into_keys()
            .filter(|key| editor.replaced_keys.contains_key(key) || !in_cui(key))
            .collect()
    }

    /// Objects overlap under the cursor, or a vertex is in its reach: Tab,
    /// Shift+Tab and Shift+Space have something to cycle.
    fn can_cycle_selection(&self) -> bool {
        let tab = &self.tabs[self.active_tab];
        // The steps outlive the hover that found them: a command, a grip or a
        // cursor elsewhere has nothing to do with those objects.
        let selecting = tab.active_grip.is_none()
            && tab.active_cmd.as_ref().is_none_or(|cmd| {
                cmd.selection_gathering()
                    .is_some_and(|cap| cap.is_selection_gathering())
            });
        let cursor = tab.scene.selection.borrow().input.last_move_pos;
        let reach = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let steps = self.selection_cycle_steps(self.active_tab);
        // A plain click takes an object that is alone, but not a vertex.
        let something = steps.len() >= 2 || steps.iter().any(|(_, vertex)| vertex.is_some());
        selecting
            && something
            && self.status_ui.cycle_point.is_some_and(|(id, point)| {
                id == tab.id && cursor.is_some_and(|cursor| cursor.distance(point) <= reach)
            })
    }

    /// Tab and Shift+Tab step through the objects and vertices only where they
    /// have no other job: nothing is typed, and no dynamic input field and no
    /// object snap shows.
    pub(in crate::app) fn tab_cycles_selection(&self) -> bool {
        self.command_line.input.is_empty()
            && self.tabs[self.active_tab].dyn_fields.is_empty()
            && self.snap_to_cycle().is_none()
            && self.can_cycle_selection()
    }

    /// Light the next of the objects overlapping under the cursor and of the
    /// vertices after them, or the one before; a click there then picks it
    /// instead of the object on top.
    pub(in crate::app) fn cycle_selection_highlight(&mut self, forward: bool) {
        let i = self.active_tab;
        let Some((id, point)) = self.status_ui.cycle_point.filter(|(id, _)| *id == self.tabs[i].id)
        else {
            return;
        };
        let steps = self.selection_cycle_steps(i);
        if steps.is_empty() {
            return;
        }
        let key = |vertex: Option<crate::app::CycleVertex>| vertex.map(|vertex| (vertex.grip_id, vertex.part.is_some()));
        let lit = self.selection_ui.lit_cycle.and_then(|lit| {
            steps.iter().position(|(handle, vertex)| {
                *handle == lit.handle && key(*vertex) == key(lit.vertex)
            })
        });
        // The top object is what a plain click takes, so the first press
        // moves on to the second step, or back to the last. With no object
        // under the cursor the first vertex is still to be lit.
        let last = steps.len() - 1;
        let vertex_first = self.status_ui.cycle_hits.is_empty() && steps[0].1.is_none_or(|step| step.part.is_none());
        let next = match (lit, forward) {
            (Some(at), true) => (at + 1) % steps.len(),
            (Some(at), false) => at.checked_sub(1).unwrap_or(last),
            (None, true) if vertex_first => 0,
            (None, true) => 1.min(last),
            (None, false) => last,
        };
        let (handle, vertex) = steps[next];
        let scene = &mut self.tabs[i].scene;
        self.selection_ui.lit_cycle = Some(crate::app::LitCycle {
            tab_id: id,
            point,
            handle,
            vertex,
            camera_generation: scene.epochs.camera_generation,
            geometry_epoch: scene.epochs.geometry_epoch,
        });
        let part = vertex.filter(|vertex| vertex.part.is_some());
        scene.set_part_hover(part.map(|vertex| (handle, vertex.grip_id as u32)));
        scene.set_hover_highlight(part.is_none().then_some(handle));
    }

    /// Reset the working rows to what OCS and the loaded files come with;
    /// Apply puts them in effect.
    pub(super) fn reset_shortcuts_to_defaults(&mut self) {
        let keys = self.key_commands();
        self.shortcut_editor.show_rows(&keys.defaults);
    }

    /// Put imported `keys` in effect: one with an empty command is taken
    /// out.
    pub(in crate::app) fn take_in_keys(
        &mut self,
        keys: &std::collections::BTreeMap<String, String>,
    ) {
        if keys.is_empty() {
            return;
        }
        // The mouse buttons are in the customization file.
        let is_button = |key: &str| crate::ui::cui::mouse::button_of_key(key).is_some();
        let buttons: Vec<(String, String)> = keys
            .iter()
            .filter(|(key, _)| is_button(key))
            .map(|(key, command)| (key.clone(), command.clone()))
            .collect();
        if !buttons.is_empty() {
            self.set_mouse_keys(&buttons);
        }
        let bindings = &mut self.shortcut_editor.shortcut_bindings;
        let before = bindings.clone();
        for (key, command) in keys.iter().filter(|(key, _)| !is_button(key)) {
            let (key, command) = (normalize_key(key), command.trim().to_uppercase());
            let gone = crate::ui::window::shortcuts::cui_action_id(&command)
                .is_some_and(|id| self.cui.resolved().command(id).is_none());
            if command.is_empty() || gone {
                bindings.remove(&key);
            } else if !key.is_empty() {
                bindings.insert(key, command);
            }
        }
        self.keys_into_cui(&before);
        self.refresh_cui_bindings();
        self.persist_settings_if_changed();
    }

    /// Take the keys the customization file gives its commands into the
    /// key table: in place of those it gave before, except where a key of
    /// the settings is bound to something else. A key in the user's own
    /// file wins over one of OCS's the user did not change.
    pub(in crate::app) fn refresh_cui_bindings(&mut self) {
        let given = |file: &crate::ui::cui::CuiFile| -> FxHashSet<String> {
            let keys = file.accelerators.iter().filter(|a| !a.key.is_empty());
            keys.map(|a| table_key(&a.key)).collect()
        };
        let own = given(self.cui.user());
        let shipped = given(crate::ui::cui::main_cui());
        let defaults = default_bindings();
        let mut new = cui_key_bindings(self.cui.resolved());
        let editor = &mut self.shortcut_editor;
        let bindings = &mut editor.shortcut_bindings;
        let old = std::mem::take(&mut editor.cui_bindings);
        for (key, action) in std::mem::take(&mut editor.replaced_keys) {
            if bindings.get(&key) == old.get(&key) {
                bindings.insert(key, action);
            }
        }
        // A key the settings had before a loaded file (or the user's, for
        // one of OCS's) gave it the same command stays theirs, so it is
        // still there when that file goes.
        new.retain(|key, action| {
            let action = &*action;
            let settings_have = !shipped.contains(key)
                && old.get(key) != Some(action)
                && bindings.get(key) == Some(action);
            !settings_have || (own.contains(key) && defaults.get(key) != Some(action))
        });
        for (key, action) in &old {
            if bindings.get(key) == Some(action) && new.get(key) != Some(action) {
                bindings.remove(key);
            }
        }
        for (key, action) in &new {
            if editor.removed_keys.contains(key) && !own.contains(key) {
                continue;
            }
            match bindings.get(key) {
                None => {
                    bindings.insert(key.clone(), action.clone());
                }
                Some(have)
                    if own.contains(key)
                        && defaults.get(key) == Some(have)
                        && !same_action(have, action) =>
                {
                    editor.replaced_keys.insert(key.clone(), have.clone());
                    bindings.insert(key.clone(), action.clone());
                }
                Some(_) => {}
            }
        }
        editor.cui_bindings = new;
        sync_space_dispatch_flag(&editor.shortcut_bindings);
    }

    /// The user's customization file changed from `before`: a key that runs
    /// a command of theirs by the name typed for it takes the new name, and
    /// goes when nothing runs by the old one any more. So do `edits`, the
    /// keys about to be applied.
    pub(in crate::app) fn keys_follow_names(
        &mut self,
        before: &crate::ui::cui::CuiFile,
        edits: &mut std::collections::BTreeMap<String, String>,
    ) {
        for command in &before.commands {
            let Some(old) = command.typed_name() else {
                continue;
            };
            // Another command, or a plugin's, has the name.
            if crate::ui::runnable::runs(&old) {
                continue;
            }
            let new = self
                .cui
                .resolved()
                .command(&command.id)
                .and_then(|command| command.typed_name());
            let bindings = &mut self.shortcut_editor.shortcut_bindings;
            match new {
                Some(new) => bindings
                    .values_mut()
                    .chain(edits.values_mut())
                    .filter(|action| action.eq_ignore_ascii_case(&old))
                    .for_each(|action| *action = new.clone()),
                None => {
                    bindings.retain(|_, action| !action.eq_ignore_ascii_case(&old));
                    edits.retain(|_, action| !action.eq_ignore_ascii_case(&old));
                }
            }
        }
        sync_space_dispatch_flag(&self.shortcut_editor.shortcut_bindings);
    }

    /// The keys the settings keep (not the customization file) that are not
    /// OCS's own: added or changed ones, and OCS's the user took out, with
    /// an empty command.
    pub(in crate::app) fn own_setting_keys(&self) -> std::collections::BTreeMap<String, String> {
        let editor = &self.shortcut_editor;
        let shipped = default_bindings()
            .into_iter()
            .filter(|(key, _)| editor.shortcut_bindings.get(key) != editor.cui_bindings.get(key)
                || !editor.shortcut_bindings.contains_key(key))
            .collect();
        let have = editor
            .shortcut_bindings
            .iter()
            .filter(|(key, action)| editor.cui_bindings.get(*key) != Some(*action));
        crate::ui::cui::share::own_entries(have, &shipped)
    }

    /// After the key table changed from `before`: the commands of the
    /// customization file whose keys changed get them in the user's file
    /// (the keys of their rows; none takes the keys below away).
    fn keys_into_cui(&mut self, before: &FxHashMap<String, String>) {
        let resolved = self.cui.resolved();
        let by_action = commands_by_action(resolved);
        let bindings = &self.shortcut_editor.shortcut_bindings;
        let mut changed: Vec<String> = Vec::new();
        let mut note = |id: &String| {
            if !changed.iter().any(|c| c.eq_ignore_ascii_case(id)) {
                changed.push(id.clone());
            }
        };
        // A key bound anew to a command.
        for (key, action) in bindings {
            if before.get(key) == Some(action) || cui_key_text(key).is_none() {
                continue;
            }
            if let Some(id) = by_action.get(action) {
                note(id);
            }
        }
        // A key of the file, in effect, taken away or bound to another.
        for (key, action) in &cui_key_bindings(resolved) {
            if before.get(key) == Some(action) && bindings.get(key) != Some(action) {
                if let Some(id) = by_action.get(action) {
                    note(id);
                }
            }
        }
        if changed.is_empty() {
            return;
        }
        let below = self.cui.below_user();
        let mut accelerators = self.cui.user().accelerators.clone();
        for id in changed {
            let Some(action) = resolved.command(&id).and_then(command_action) else {
                continue;
            };
            let mut keys: Vec<String> = bindings
                .iter()
                .filter(|(_, a)| **a == action)
                .filter_map(|(key, _)| cui_key_text(key))
                .collect();
            keys.sort();
            accelerators.retain(|a| !a.command.eq_ignore_ascii_case(&id));
            let mut shipped: Vec<String> = below.keys_of(&id).iter().map(|k| k.to_string()).collect();
            shipped.sort();
            // As the files below have them: nothing of the user's own.
            if keys == shipped {
                continue;
            }
            if keys.is_empty() {
                accelerators.push(crate::ui::cui::Accelerator {
                    key: String::new(),
                    command: id.clone(),
                });
            }
            accelerators.extend(keys.into_iter().map(|key| crate::ui::cui::Accelerator {
                key,
                command: id.clone(),
            }));
        }
        self.set_user_keys(accelerators);
    }

    /// The user's customization file with `accelerators` as its keys: in
    /// effect, in the Customize window's working copy, and written.
    fn set_user_keys(&mut self, accelerators: Vec<crate::ui::cui::Accelerator>) {
        if self.cui.user().accelerators == accelerators {
            return;
        }
        if let Some(draft) = self
            .cui_editor
            .as_mut()
            .and_then(|state| state.draft.as_mut())
        {
            // Only the commands whose keys changed: the working copy may
            // have keys of its own, not yet applied.
            let old = &self.cui.user().accelerators;
            let keys = |list: &[crate::ui::cui::Accelerator], id: &str| -> Vec<_> {
                let of = |a: &&crate::ui::cui::Accelerator| a.command.eq_ignore_ascii_case(id);
                list.iter().filter(of).cloned().collect()
            };
            let mut changed: Vec<String> = old
                .iter()
                .chain(&accelerators)
                .map(|a| a.command.to_ascii_lowercase())
                .filter(|id| keys(old, id) != keys(&accelerators, id))
                .collect();
            changed.sort();
            changed.dedup();
            let mut user = draft.cui.user().clone();
            for id in &changed {
                user.accelerators
                    .retain(|a| !a.command.eq_ignore_ascii_case(id));
                user.accelerators.extend(keys(&accelerators, id));
            }
            draft.cui.set_user(user);
        }
        let mut user = self.cui.user().clone();
        user.accelerators = accelerators;
        let saved = crate::ui::cui::store::save_user(&user);
        self.note_cui_save(saved);
        self.cui.set_user(user);
        self.cui_changed();
    }

    /// Settings from before the keys of commands were kept in the
    /// customization file: the keys the user gave its commands (not the
    /// shipped ones) move into the user's file, once. A shipped key taken
    /// out in the settings is taken out there too.
    pub(in crate::app) fn migrate_shortcut_keys(&mut self) {
        let moved = std::mem::replace(&mut self.shortcut_editor.keys_in_cui, true);
        if moved && self.shortcut_editor.removed_keys.is_empty() {
            return;
        }
        let defaults = default_bindings();
        let resolved = self.cui.resolved();
        let by_action = commands_by_action(resolved);
        let mut own: Vec<(&String, &String)> = self
            .shortcut_editor
            .shortcut_bindings
            .iter()
            .filter(|(key, action)| !moved && defaults.get(*key) != Some(*action))
            .collect();
        own.sort();
        let mut accelerators = self.cui.user().accelerators.clone();
        let below = self.cui.below_user();
        // A shipped key the settings took away: the file's goes too.
        let file_keys = cui_key_bindings(resolved);
        let mut removed: Vec<&String> = self.shortcut_editor.removed_keys.iter().collect();
        removed.sort();
        for key in removed {
            let (Some(action), Some(text)) = (file_keys.get(key), cui_key_text(key)) else {
                continue;
            };
            // One the user's own file gives stays.
            if self.cui.user().accelerators.iter().any(|a| same_key(&a.key, &text)) {
                continue;
            }
            let Some(id) = by_action.get(action) else {
                continue;
            };
            keep_keys_below(&mut accelerators, below, id);
            accelerators.retain(|a| {
                !(a.command.eq_ignore_ascii_case(id) && same_key(&a.key, &text))
            });
            if !accelerators.iter().any(|a| a.command.eq_ignore_ascii_case(id)) {
                accelerators.push(crate::ui::cui::Accelerator {
                    key: String::new(),
                    command: id.clone(),
                });
            }
        }
        for (key, action) in own {
            let (Some(id), Some(text)) = (by_action.get(action), cui_key_text(key)) else {
                continue;
            };
            if resolved.keys_of(id).iter().any(|k| same_key(k, &text)) {
                continue;
            }
            // The first own key of a command keeps the ones it had.
            keep_keys_below(&mut accelerators, below, id);
            accelerators.push(crate::ui::cui::Accelerator {
                key: text,
                command: id.clone(),
            });
        }
        if accelerators != self.cui.user().accelerators {
            let mut user = self.cui.user().clone();
            user.accelerators = accelerators;
            if crate::ui::cui::store::save_user(&user).is_ok() {
                self.cui.set_user(user);
            }
        }
        self.shortcut_editor.removed_keys.clear();
    }

    /// Ctrl+R: make the next viewport of the layout current, from paper
    /// space the first one, keeping a running command going.
    fn next_viewport(&mut self) -> Task<Message> {
        let scene = &self.tabs[self.active_tab].scene;
        if scene.session.current_layout == "Model" {
            return Task::none();
        }
        let viewports: Vec<document::Handle> = scene
            .viewport_list()
            .into_iter()
            .map(|vp| vp.handle)
            .collect();
        let next = match scene
            .session.active_viewport
            .and_then(|h| viewports.iter().position(|v| *v == h))
        {
            Some(index) => viewports.get((index + 1) % viewports.len()),
            None => viewports.first(),
        };
        let Some(&next) = next else {
            return Task::none();
        };
        self.viewport_switch_keeps_command = true;
        Task::done(Message::Space(SpaceMsg::EnterViewport(next)))
    }

    /// The layout tab after (`forward`) or before the current one, in tab
    /// order with Model first; it wraps around at the ends. None on the
    /// Start tab and in the block editor, where a layout switch closes the
    /// editor.
    fn neighbour_layout(&self, forward: bool) -> Option<String> {
        let tab = &self.tabs[self.active_tab];
        if tab.is_start || tab.active_block_edit.is_some() {
            return None;
        }
        let names = tab.scene.cached_layout_names();
        let count = names.len();
        let index = names
            .iter()
            .position(|name| *name == tab.scene.session.current_layout)?;
        let step = if forward { 1 } else { count - 1 };
        Some(names[(index + step) % count].clone())
    }

    pub(super) fn run_shortcut(&mut self, key: &str) -> Task<Message> {
        // Configurations saved before these keys were bound still switch
        // drawings with them, rather than falling back to plain Tab.
        let builtin = match key {
            "CTRL+TAB" => Some("NEXTDRAWING".to_string()),
            "CTRL+SHIFT+TAB" => Some("PREVDRAWING".to_string()),
            // Shift+Space lights the next of the objects overlapping under
            // the cursor; with nothing to cycle it stays a Space.
            "SHIFT+SPACE" if self.can_cycle_selection() => Some("SELECTIONCYCLE".to_string()),
            _ => None,
        };
        let builtin = builtin.filter(|_| !self.shortcut_editor.shortcut_bindings.contains_key(key));
        // Alt+letter opens that menu of the menu bar, unless it is bound.
        if let Some(letter) = key
            .strip_prefix("ALT+")
            .filter(|rest| rest.chars().count() == 1)
        {
            if !self.shortcut_editor.shortcut_bindings.contains_key(key) {
                if let Some(task) = letter
                    .chars()
                    .next()
                    .and_then(|ch| self.open_menu_bar_menu(ch))
                {
                    return task;
                }
            }
        }
        let action = builtin
            .as_ref()
            .or_else(|| self.shortcut_editor.shortcut_bindings.get(key))
            .or_else(|| self.plugin_tab_shortcut(key))
            .or_else(|| {
                let base = key.rsplit('+').next()?;
                is_named_key(base)
                    .then(|| self.shortcut_editor.shortcut_bindings.get(base))
                    .flatten()
            });
        let Some(action) = action.cloned() else {
            return Task::none();
        };
        self.run_action(&action)
    }

    /// What `key` runs for the plugin whose ribbon tab is shown. The key table
    /// is asked first, so a plugin gets only the keys that are free there.
    fn plugin_tab_shortcut(&self, key: &str) -> Option<&String> {
        let owner = self.plugin_ui.tab_owners.get(self.ribbon.shown_tab()?)?;
        let plugin = self.plugin_ui.external_plugins.iter().find(|p| p.id == *owner)?;
        plugin.shortcuts.get(key)
    }

    /// Shared by keyboard bindings and exported device actions. In particular,
    /// Undo retains its command-local behavior during PLINE and SPLINE.
    pub(in crate::app) fn run_action(&mut self, action: &str) -> Task<Message> {
        // A command of the customization file: its macro, as from a menu.
        if let Some(id) = crate::ui::window::shortcuts::cui_action_id(action) {
            let macro_ = self.cui.resolved().command(id).map(|c| c.macro_.clone());
            return macro_.map_or_else(Task::none, |macro_| {
                self.update(Message::MenuCommand(macro_))
            });
        }
        let message = match action {
            "SPACEMOUSEFIT" => {
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                self.tabs[i].scene.fit_all();
                self.arm_hover_after_navigation(i);
                return Task::none();
            }
            "SPACEMOUSETOP" => Message::ViewCube(ViewCubeMsg::Home),
            "SPACEMOUSE" => Message::SpaceMouse(SpaceMouseMsg::Preferences),
            "SPACEMOUSEPAUSE" => Message::SpaceMouse(SpaceMouseMsg::Pause),
            "SPACEMOUSEPAN" | "SPACEMOUSEPANZOOM" => {
                self.prefs.spacemouse.zoom = action == "SPACEMOUSEPANZOOM";
                Message::SpaceMouse(SpaceMouseMsg::Mode(
                    crate::input::spacemouse::NavigationMode::TwoD,
                ))
            }
            "SPACEMOUSEAUTO" | "SPACEMOUSE3D" => Message::SpaceMouse(SpaceMouseMsg::Mode(
                crate::input::spacemouse::NavigationMode::ThreeD,
            )),
            "FINALIZE" => Message::CommandLine(CommandLineMsg::Finalize),
            "COMMANDSPACE" => Message::CommandLine(CommandLineMsg::Space),
            "CANCEL" => Message::CommandLine(CommandLineMsg::Escape),
            "DELETESELECTED" => Message::SelectionEdit(SelectionEditMsg::DeleteSelected),
            "BACKSPACE" => Message::CommandLine(CommandLineMsg::Backspace),
            "DYNTAB" => Message::CommandLine(CommandLineMsg::DynTabNext),
            "DYNTABPREV" => Message::CommandLine(CommandLineMsg::DynTabPrev),
            "HISTORYPREV" => Message::CommandHistory(CommandHistoryMsg::Prev),
            "HISTORYNEXT" => Message::CommandHistory(CommandHistoryMsg::Next),
            "CARETLEFT" => Message::MText(MTextMsg::CaretMove(-1)),
            "CARETRIGHT" => Message::MText(MTextMsg::CaretMove(1)),
            "COMMANDHISTORY" => Message::CommandHistory(CommandHistoryMsg::Toggle),
            "TOGGLEOSNAP" => Message::StatusBar(StatusBarMsg::ToggleSnapEnabled),
            "TOGGLE3DOSNAP" => Message::StatusBar(StatusBarMsg::ToggleSnap3dEnabled),
            "TOGGLEDUCS" => Message::StatusBar(StatusBarMsg::ToggleDynamicUcs),
            "OTRACK" => Message::StatusBar(StatusBarMsg::ToggleOTrack),
            "CYCLECOORDS" => Message::StatusBar(StatusBarMsg::CycleCoordsMode),
            "DYNINPUT" => Message::StatusBar(StatusBarMsg::ToggleDynInput),
            "TOGGLESELECTIONCYCLING" => Message::StatusBar(StatusBarMsg::ToggleSelectionCycling),
            "SELECTIONCYCLE" => {
                self.cycle_selection_highlight(true);
                return Task::none();
            }
            // Not by way of the command: that would end the one running.
            "QPTOGGLE" | "QUICKPROPERTIES" => Message::StatusBar(StatusBarMsg::ToggleQuickProperties),
            "TOGGLEGROUPS" => {
                let header = &mut self.tabs[self.active_tab].scene.session.document.header;
                header.pick_style ^= 1;
                let on = header.pick_style & 1 != 0;
                self.ribbon.group_selection = on;
                let state = if on { "on" } else { "off" };
                self.command_line.push_info(&format!("<Groups {state}>"));
                return Task::none();
            }
            // Quad cursor menu master toggle (Shift+F12, Options window,
            // status-bar field): the pure on/off flip, quad panel updates
            // included, lives in the quad router (docs/quad-menu.md §3.6).
            "QUADTOGGLE" => Message::Quad(crate::ui::popup::quad_menu::QuadMsg::Toggle),
            // The one-shot snap override menu at the cursor (#337).
            "SNAPMENU" => {
                let i = self.active_tab;
                let pos = self.tabs[i].scene.selection.borrow().input.last_move_pos;
                if let Some(p) = pos {
                    let mut sel = self.tabs[i].scene.selection.borrow_mut();
                    sel.menu.open(p);
                    sel.menu.snap = true;
                    drop(sel);
                    return self.unfocus_widgets();
                }
                return Task::none();
            }
            // Ctrl+R opens the text editor's Find and Replace.
            "NEXTVIEWPORT" if self.mtext_editor.is_some() => Message::Command("_MTED FIND".into()),
            "NEXTVIEWPORT" => return self.next_viewport(),
            // Ctrl+Tab / Ctrl+Shift+Tab: the next / previous open drawing.
            "NEXTDRAWING" | "PREVDRAWING" => {
                let count = self.tabs.len();
                if count < 2 {
                    return Task::none();
                }
                let step = if action == "NEXTDRAWING" {
                    1
                } else {
                    count - 1
                };
                Message::Tab(TabMsg::Switch((self.active_tab + step) % count))
            }
            // Ctrl+PgDn / Ctrl+PgUp (Cmd on macOS): the next / previous layout tab.
            "NEXTLAYOUT" | "PREVLAYOUT" => match self.neighbour_layout(action == "NEXTLAYOUT") {
                Some(name) => Message::Layout(LayoutMsg::Switch(name)),
                None => return Task::none(),
            },
            "SELECTALL" => Message::SelectionEdit(SelectionEditMsg::SelectAllShortcut),
            "PASTECLIP" => Message::Clipboard(ClipboardMsg::PasteShortcut),

            // The multiline text editor keeps its own history.
            "UNDO" if self.mtext_editor.is_some() => Message::MText(MTextMsg::Undo),
            "REDO" if self.mtext_editor.is_some() => Message::MText(MTextMsg::Redo),
            // The selection does not change while text is edited.
            "SELECTPREVIOUS" if self.mtext_editor.is_some() => return Task::none(),
            // In the text editor Ctrl+F inserts a field instead of finding.
            "FIND" if self.mtext_editor.is_some() => Message::MText(MTextMsg::InsertField),
            // Ctrl+X cuts the editor's selected text, not drawing objects.
            "CUTCLIP" if self.mtext_editor.is_some() => Message::Command("_MTED CUT".into()),

            "UNDO" => {
                let i = self.active_tab;

                // Multi-step drawing commands may consume Ctrl+Z themselves.
                // For example PLINE/SPLINE should remove only the last entered
                // point instead of cancelling the whole in-progress command.
                let command_result = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|cmd| cmd.on_undo_step());

                if let Some(result) = command_result {
                    return self.apply_cmd_result(result);
                }

                Message::History(HistoryMsg::Undo)
            }

            "REDO" => Message::History(HistoryMsg::Redo),

            other => Message::Command(other.to_string()),
        };

        self.update(message)
    }
}

/// Command `id`'s keys in the files below the user's into `accelerators`,
/// unless these already say its keys: the user's keys replace them all.
fn keep_keys_below(
    accelerators: &mut Vec<crate::ui::cui::Accelerator>,
    below: &crate::ui::cui::CuiFile,
    id: &str,
) {
    if accelerators
        .iter()
        .any(|a| a.command.eq_ignore_ascii_case(id))
    {
        return;
    }
    accelerators.extend(
        below
            .keys_of(id)
            .iter()
            .map(|key| crate::ui::cui::Accelerator {
                key: key.to_string(),
                command: id.to_string(),
            }),
    );
}

#[cfg(test)]
mod cui_key_tests {
    use crate::app::OpenCADStudio;

    /// The table's keys and the customization file's go both ways.
    #[test]
    fn keys_read_as_the_file_writes_them() {
        use super::{cui_key_text, table_key};
        assert_eq!(cui_key_text("CTRL+SHIFT+K").as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(cui_key_text("F11").as_deref(), Some("F11"));
        assert_eq!(cui_key_text("CTRL+DELETE").as_deref(), Some("Ctrl+Del"));
        assert_eq!(cui_key_text("CMD+K"), None);
        assert_eq!(table_key("Ctrl+Shift+K"), "CTRL+SHIFT+K");
        assert_eq!(table_key("Del"), "DELETE");
    }

    /// Ctrl+Y brings back what Ctrl+Z took, and the menus show it at Redo.
    #[test]
    fn redos_key_redoes() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.cui_changed();
        let i = app.active_tab;
        let count = |app: &OpenCADStudio| app.tabs[i].scene.session.document.entities().count();
        let _ = app.run_command_line("CIRCLE 0,0 5");
        let drawn = count(&app);
        let _ = app.run_shortcut("CTRL+Z");
        assert_eq!(count(&app), drawn - 1);
        let _ = app.run_shortcut("CTRL+Y");
        assert_eq!(count(&app), drawn);
        assert_eq!(app.ribbon.menu_set.key_of("mredo"), Some("Ctrl+Y"));
    }

    /// Each shipped key is given once, to the command the Keyboard shortcuts
    /// page changes (another one would bring back a key taken away), and
    /// that command runs.
    #[test]
    fn shipped_keys_can_be_changed_and_run() {
        let file = crate::ui::cui::main_cui();
        let by_action = super::commands_by_action(file);
        let names = crate::app::commands::command_names();
        let mut seen = std::collections::HashSet::new();
        let mut wrong = Vec::new();
        for accelerator in file.accelerators.iter().filter(|a| !a.key.is_empty()) {
            let action = file
                .command(&accelerator.command)
                .and_then(super::command_action);
            let runs = action.as_ref().is_some_and(|action| {
                super::INPUT_ACTIONS.contains(&action.as_str())
                    || crate::ui::window::shortcuts::cui_action_id(action).is_some()
                    || names.iter().any(|name| name.eq_ignore_ascii_case(action))
            });
            let changed = action.and_then(|action| by_action.get(&action));
            if !seen.insert(super::table_key(&accelerator.key))
                || !runs
                || !changed.is_some_and(|id| id.eq_ignore_ascii_case(&accelerator.command))
            {
                wrong.push((&accelerator.key, &accelerator.command, runs, changed));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// A key bound to a command on the Keyboard shortcuts page lands in
    /// the user's customization file, not the settings, and the menu row
    /// of that command shows it.
    #[test]
    fn a_key_bound_to_a_command_is_kept_in_the_customization_file() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        let circle = super::commands_by_action(app.cui.resolved())
            .get("CIRCLE")
            .cloned()
            .expect("a Circle command");
        app.take_in_keys(&std::collections::BTreeMap::from([(
            "Ctrl+Shift+K".into(),
            "CIRCLE".into(),
        )]));
        assert_eq!(
            app.shortcut_editor
                .shortcut_bindings
                .get("CTRL+SHIFT+K")
                .map(String::as_str),
            Some("CIRCLE")
        );
        assert!(app.cui.user().keys_of(&circle).contains(&"Ctrl+Shift+K"));
        assert_eq!(app.ribbon.menu_set.key_of(&circle), Some("Ctrl+Shift+K"));
        let saved = app.current_config();
        assert!(!saved.shortcuts.bindings.contains_key("CTRL+SHIFT+K"));
        // Written, and read back.
        let stored = crate::ui::cui::store::load();
        assert!(stored.cui.user().keys_of(&circle).contains(&"Ctrl+Shift+K"));
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// A key in the user's customization file runs its command, also one of
    /// OCS's own keys (Ctrl+S, Del, F3), and those come back when the file
    /// no longer has them. A key changed in the settings stays, and so does
    /// Ctrl+Z given to its usual command.
    #[test]
    fn a_key_in_the_users_file_wins_over_ocs_own() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let by_action = super::commands_by_action(app.cui.resolved());
        let give = |key: &str, action: &str| crate::ui::cui::Accelerator {
            key: key.into(),
            command: by_action[action].clone(),
        };
        let user = crate::ui::cui::CuiFile {
            accelerators: vec![
                give("Ctrl+S", "CIRCLE"),
                give("Del", "CIRCLE"),
                give("F3", "CIRCLE"),
                give("F8", "CIRCLE"),
                give("Ctrl+Z", "U"),
            ],
            ..Default::default()
        };
        let bound = |app: &OpenCADStudio| {
            ["CTRL+S", "DELETE", "F3", "F8", "CTRL+Z"]
                .map(|key| app.shortcut_editor.shortcut_bindings[key].clone())
        };
        app.shortcut_editor.shortcut_bindings.insert("F8".into(), "GRID".into());
        let before = bound(&app);
        // OCS's own Save and Undo have Cmd on macOS: the Ctrl keys run the
        // customization file's there.
        let (save, undo) = if super::ACCEL == "CTRL" { ("SAVE", "UNDO") } else { ("QSAVE", "U") };
        assert_eq!(before, [save, "DELETESELECTED", "TOGGLEOSNAP", "GRID", undo]);
        app.cui.set_user(user);
        app.cui_changed();
        let given = ["CIRCLE", "CIRCLE", "CIRCLE", "GRID", undo];
        assert_eq!(bound(&app), given);
        // As after a restart.
        app.apply_config(app.current_config());
        assert_eq!(bound(&app), given);
        app.cui.set_user(Default::default());
        app.cui_changed();
        assert_eq!(bound(&app), before);
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// Keys missing from the settings and taken out in the user's file, as
    /// some builds left them, are back and run after Restore Defaults, also
    /// after a restart (#6372, #6360).
    #[test]
    fn restore_defaults_brings_every_key_back() {
        use crate::ui::window::cui_editor::Msg;
        use crate::ui::window::shortcuts::ShortcutMsg;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let all = format!("{}+A", super::ACCEL);
        for taken_out in [false, true] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let _ = app.run_command_line("LINE 0,0 10,0 ");
            app.cui_changed();
            let picked = |app: &mut OpenCADStudio| {
                let i = app.active_tab;
                app.tabs[i].scene.session.deselect_all();
                let _ = app.update(crate::app::Message::Shortcut(ShortcutMsg::Pressed(all.clone())));
                app.tabs[i].scene.session.selection_set.selected.len()
            };
            assert_eq!(picked(&mut app), 1);
            let out: std::collections::BTreeMap<String, String> = app
                .shortcut_editor
                .shortcut_bindings
                .keys()
                .map(|key| (key.clone(), String::new()))
                .collect();
            if taken_out {
                app.take_in_keys(&out);
            } else {
                app.shortcut_editor.shortcut_bindings.clear();
            }
            assert_eq!(picked(&mut app), 0);
            app.open_cui_keys_page();
            let _ = app.update(crate::app::Message::Shortcut(ShortcutMsg::EditorResetConfirm));
            let _ = app.update_cui_editor(Msg::Ok);
            assert_eq!(picked(&mut app), 1, "taken out: {taken_out}");
            app.apply_config(app.current_config());
            app.migrate_shortcut_keys();
            app.cui_changed();
            assert_eq!(picked(&mut app), 1, "restarted, taken out: {taken_out}");
            for key in super::default_bindings().keys() {
                assert!(app.shortcut_editor.shortcut_bindings.contains_key(key), "{key}");
            }
        }
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// The settings of this version opened in an earlier one, which does not
    /// read the customization file, and then here again: no key is lost, and
    /// one the user took out stays out. So with settings saved before this
    /// version kept its list of known keys right.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn keys_survive_an_earlier_version_and_back() {
        use crate::app::config::ShortcutConfig;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.cui_changed();
        app.take_in_keys(&std::collections::BTreeMap::from([
            ("CTRL+K".into(), String::new()),
            ("CTRL+H".into(), String::new()),
            ("CTRL+J".into(), "CIRCLE".into()),
        ]));
        let keys = |app: &OpenCADStudio| {
            let bound = |key: &str| app.shortcut_editor.shortcut_bindings.get(key).cloned();
            ["CTRL+C", "CTRL+V", "F1", "CTRL+SHIFT+P", "CTRL+L", "CTRL+J", "CTRL+K", "CTRL+H"].map(bound)
        };
        let all = keys(&app);
        assert!(all[..6].iter().all(Option::is_some), "{all:?}");
        assert_eq!(all[6..], [None, None]);
        // What an earlier version makes of the settings: it offers the
        // defaults it does not find in the list, and lists them all.
        let earlier = |saved: ShortcutConfig| {
            let mut out = saved.clone();
            for (key, action) in super::default_bindings() {
                if !saved.known_defaults.contains(&key) {
                    out.bindings.entry(key).or_insert(action);
                }
            }
            out.known_defaults = super::default_bindings().into_keys().collect();
            out.keys_in_cui = false;
            out
        };
        let start = |app: &mut OpenCADStudio, shortcuts: ShortcutConfig| {
            let mut config = app.current_config();
            config.shortcuts = shortcuts;
            app.shortcut_editor.keys_in_cui = false;
            app.apply_config(config);
            app.migrate_shortcut_keys();
            app.cui_changed();
        };
        let saved = app.current_config().shortcuts;
        let there = earlier(saved.clone());
        assert!(there.bindings.contains_key("CTRL+C"));
        assert!(!there.bindings.contains_key("CTRL+K"));
        start(&mut app, there);
        assert_eq!(keys(&app), all);

        // The list as it was saved before: with every default in it, and the
        // two keys that were still in the settings.
        let mut before = saved;
        before.known_defaults = super::default_bindings().into_keys().collect();
        before.bindings.insert("CTRL+SHIFT+P".into(), "QPTOGGLE".into());
        start(&mut app, earlier(before.clone()));
        assert_eq!(keys(&app), all);

        // Ctrl+H taken out while the settings had it stays out, now that the
        // customization file has it.
        app.cui.set_user(Default::default());
        start(&mut app, before);
        assert_eq!(keys(&app)[7], None);

        // A default only the settings have, taken out, whose key a loaded
        // file gives another command: gone with that file, it stays out.
        app.shortcut_editor.shortcut_bindings.remove("F3");
        app.cui.set_user(crate::ui::cui::CuiFile {
            commands: vec![crate::ui::cui::command::CommandDef {
                id: "f3".into(),
                name: "F3".into(),
                macro_: "^C^C_CIRCLE".into(),
                ..Default::default()
            }],
            accelerators: vec![crate::ui::cui::Accelerator {
                key: "F3".into(),
                command: "f3".into(),
            }],
            ..Default::default()
        });
        app.cui_changed();
        let f3 = |app: &OpenCADStudio| app.shortcut_editor.shortcut_bindings.get("F3").cloned();
        assert_eq!(f3(&app).as_deref(), Some("CIRCLE"));
        let saved = app.current_config().shortcuts;
        app.cui.set_user(Default::default());
        start(&mut app, saved);
        assert_eq!(f3(&app), None);
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// A key given to the user's own command by its typed name follows a
    /// new name, and goes with the command.
    #[test]
    fn a_key_follows_the_new_name_of_an_own_command() {
        use crate::ui::cui::{command::CommandDef, CuiFile};
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let with = |cli: &str| CuiFile {
            commands: vec![CommandDef {
                id: "keyed".into(),
                name: "Keyed".into(),
                macro_: "^C^C_LINE 0,0 9,0".into(),
                cli: cli.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        app.cui.set_user(with("KEYEDONE"));
        app.cui_changed();
        let bindings = &mut app.shortcut_editor.shortcut_bindings;
        bindings.insert("CTRL+ALT+9".into(), "KEYEDONE".into());
        bindings.insert("CTRL+ALT+8".into(), "CIRCLE".into());
        let _ = app.open_customize(None);
        let mut apply = |user: CuiFile| {
            app.with_cui_draft(|app| app.cui.set_user(user));
            app.apply_open_customize();
            ["CTRL+ALT+9", "CTRL+ALT+8"]
                .map(|key| app.shortcut_editor.shortcut_bindings.get(key).cloned())
        };
        let circle = Some("CIRCLE".to_string());
        assert_eq!(apply(with("KEYEDTWO")), [Some("KEYEDTWO".into()), circle.clone()]);
        assert_eq!(apply(CuiFile::default()), [None, circle]);
        let _ = crate::ui::cui::store::save_user(&CuiFile::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;

    fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|(k, c)| (k.to_string(), c.to_string()))
            .collect()
    }

    /// Ctrl+A in the command line is the drawing's while nothing is typed
    /// there (#6372).
    #[test]
    fn a_chord_the_empty_command_line_took_runs_in_the_drawing() {
        let all = format!("{ACCEL}+A");
        assert!(is_text_chord(&all) && !is_global_key(&all));
        assert!(!is_text_chord(&format!("{ACCEL}+V")) && !is_text_chord("A"));
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("LINE 0,0 10,0 ");
        let mut selected = |typed: &str| {
            let i = app.active_tab;
            app.tabs[i].scene.session.deselect_all();
            app.command_line.input = typed.into();
            let _ = app.update(Message::CommandLine(CommandLineMsg::ChordResolved(all.clone())));
            app.tabs[i].scene.session.selection_set.selected.len()
        };
        assert_eq!(selected(""), 1);
        assert_eq!(selected("LINE"), 0, "the text typed is selected instead");
    }

    #[test]
    fn import_reads_the_cuiexport_key_command_form() {
        let text =
            "# comment\nCTRL+1 PROPERTIES\n\nF2   text\nCTRL+, OPTIONS\nF3 LINE 0,0\n, ZOOM E\n";
        let (parsed, skipped) = parse_shortcut_import(text);
        assert_eq!(skipped, 0);
        assert_eq!(
            parsed,
            pairs(&[
                ("CTRL+1", "PROPERTIES"),
                ("F2", "TEXT"),
                ("CTRL+,", "OPTIONS"),
                ("F3", "LINE 0,0"),
                (",", "ZOOM E")
            ])
        );
    }

    #[test]
    fn import_skips_and_counts_bad_lines() {
        let text = "F1 HELP\nJUSTAKEY\n\"unterminated,CMD\nF2,\n,CMD\nF3\tLINE\n";
        let (parsed, skipped) = parse_shortcut_import(text);
        assert_eq!(parsed, pairs(&[("F1", "HELP"), ("F3", "LINE")]));
        assert_eq!(skipped, 4);
    }

    #[test]
    fn import_of_an_empty_file_is_empty() {
        assert_eq!(parse_shortcut_import(""), (vec![], 0));
        assert_eq!(
            parse_shortcut_import("\n  \n# only a comment\n"),
            (vec![], 0)
        );
    }

    /// Bare F12 toggles dynamic input and SHIFT+F12 toggles the quad, also
    /// through the config-upgrade path: a settings file saved before the
    /// quad carries no SHIFT+F12 row, and the bare-base-key fallback of
    /// `run_shortcut` must not shadow it into F12 (DYNINPUT) — `apply_config`
    /// backfills the row (docs/quad-menu.md §3.6).
    #[test]
    fn f12_is_dyn_input_and_shift_f12_is_quad_toggle() {
        let mut app = OpenCADStudio::new_for_test();

        // Stale table: exact shape of a config saved before the quad existed.
        let mut cfg = crate::app::config::AppConfig::default();
        cfg.shortcuts.bindings = [(normalize_key("F12"), "DYNINPUT".to_string())]
            .into_iter()
            .collect();
        cfg.shortcuts.known_defaults.clear();
        app.apply_config(cfg);

        let dyn_before = app.prefs.dyn_input;
        let _ = app.run_shortcut("F12");
        assert_eq!(app.prefs.dyn_input, !dyn_before, "bare F12 toggles dynamic input");
        assert!(!app.prefs.quad, "bare F12 must not touch the quad");

        let _ = app.run_shortcut("SHIFT+F12");
        assert!(app.prefs.quad, "SHIFT+F12 toggles the quad via QUADTOGGLE");
    }

    /// #3154: a settings file saved before `known_defaults` existed has no
    /// such field. It gets every default it lacks, and keeps its own rows.
    #[test]
    fn a_settings_file_without_known_defaults_gets_the_new_defaults() {
        let saved = r#"{"shortcuts":{"bindings":{"F1":"LINE","F2":"COMMANDHISTORY"}}}"#;
        let cfg: crate::app::config::AppConfig = serde_json::from_str(saved).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        app.apply_config(cfg);
        assert_eq!(
            app.shortcut_editor.shortcut_bindings["F1"], "LINE",
            "the user's own row stays"
        );
        for (key, action) in default_bindings()
            .into_iter()
            .filter(|(key, _)| key != "F1")
        {
            assert_eq!(app.shortcut_editor.shortcut_bindings.get(&key), Some(&action), "{key}");
        }
    }

    /// A settings file with `known_defaults` keeps a default the user
    /// removed removed.
    #[test]
    fn a_removed_default_stays_removed() {
        let key = format!("{ACCEL}+9");
        let saved = serde_json::json!({
            "shortcuts": {
                "bindings": {"F1": "HELP"},
                "known_defaults": default_bindings().into_keys().collect::<Vec<_>>(),
            }
        });
        let cfg: crate::app::config::AppConfig = serde_json::from_value(saved).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        app.apply_config(cfg);
        assert!(!app.shortcut_editor.shortcut_bindings.contains_key(&key));
    }

    #[test]
    fn ctrl_tab_switches_drawings_also_without_a_binding() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"new"}"#);
        let count = app.tabs.len();
        let start = app.active_tab;
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("CTRL+TAB".into())));
        assert_eq!(app.active_tab, (start + 1) % count);
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("CTRL+SHIFT+TAB".into())));
        assert_eq!(app.active_tab, start);
        // A configuration saved before the binding existed.
        app.shortcut_editor.shortcut_bindings.remove("CTRL+TAB");
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("CTRL+TAB".into())));
        assert_eq!(app.active_tab, (start + 1) % count);
    }

    /// A new drawing with three paper layouts whose tab order is not their
    /// creation order: the last one made is moved to the front.
    fn drawing_with_reordered_layouts() -> (OpenCADStudio, Vec<String>) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        while app.tabs[i].scene.layout_names().len() < 4 {
            let _ = app.update(Message::Layout(LayoutMsg::Create));
        }
        let paper = app.tabs[i].scene.layout_names()[1..].to_vec();
        let _ = app.update(Message::Layout(LayoutMsg::Reorder {
            from: paper[2].clone(),
            to: paper[0].clone(),
            after: false,
        }));
        let names = app.tabs[i].scene.layout_names();
        assert_eq!(names[1], paper[2], "the reorder must change the tab order");
        let _ = app.update(Message::Layout(LayoutMsg::Switch("Model".into())));
        (app, names)
    }

    fn current_layout(app: &OpenCADStudio) -> &str {
        &app.tabs[app.active_tab].scene.session.current_layout
    }

    fn press(app: &mut OpenCADStudio, key: &str) {
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(format!("{ACCEL}+{key}"))));
    }

    /// Ctrl+PgDn and Ctrl+PgUp (Cmd on macOS) move to the next and the
    /// previous layout tab, in the order of the tabs, not the order the
    /// layouts were made in.
    #[test]
    fn page_keys_step_through_the_layout_tabs_in_tab_order() {
        let (mut app, names) = drawing_with_reordered_layouts();
        for name in &names[1..] {
            press(&mut app, "PAGEDOWN");
            assert_eq!(current_layout(&app), name);
        }
        for name in names[..names.len() - 1].iter().rev() {
            press(&mut app, "PAGEUP");
            assert_eq!(current_layout(&app), name);
        }
    }

    /// As Ctrl+Tab does with drawings, the keys wrap around: from the last
    /// tab to Model, and from Model to the last tab.
    #[test]
    fn page_keys_wrap_around_at_the_first_and_the_last_tab() {
        let (mut app, names) = drawing_with_reordered_layouts();
        let last = names.last().unwrap();
        press(&mut app, "PAGEUP");
        assert_eq!(current_layout(&app), last);
        press(&mut app, "PAGEDOWN");
        assert_eq!(current_layout(&app), "Model");
    }

    /// A settings file saved before the keys were bound gets them: its
    /// bindings and its `known_defaults` are the other defaults.
    #[test]
    fn page_keys_reach_a_configuration_saved_before_them() {
        let (mut app, names) = drawing_with_reordered_layouts();
        let new_keys = [format!("{ACCEL}+PAGEDOWN"), format!("{ACCEL}+PAGEUP")];
        let older: BTreeMap<String, String> = default_bindings()
            .into_iter()
            .filter(|(key, _)| !new_keys.contains(key))
            .collect();
        let saved = serde_json::json!({
            "shortcuts": {
                "known_defaults": older.keys().collect::<Vec<_>>(),
                "bindings": older,
            }
        });
        app.apply_config(serde_json::from_value(saved).unwrap());
        press(&mut app, "PAGEDOWN");
        assert_eq!(current_layout(&app), names[1]);
        press(&mut app, "PAGEUP");
        assert_eq!(current_layout(&app), "Model");
    }

    /// In the block editor the keys do nothing: a layout switch there closes
    /// the editor, and a key must not do that.
    #[test]
    fn page_keys_do_not_leave_the_block_editor() {
        let (mut app, _) = drawing_with_reordered_layouts();
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "KEYS",
            document::types::Vector3::ZERO,
            vec![document::EntityType::Line(
                document::entities::Line::from_points(
                    document::types::Vector3::ZERO,
                    document::types::Vector3::UNIT_X,
                ),
            )],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(document::EntityType::Insert(
                Box::new(document::entities::Insert::new("KEYS", document::types::Vector3::ZERO)),
            ))
            .unwrap();
        let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
        assert!(app.tabs[i].active_block_edit.is_some());
        press(&mut app, "PAGEDOWN");
        press(&mut app, "PAGEUP");
        assert!(
            app.tabs[i].active_block_edit.is_some(),
            "the editor stays open"
        );
    }

    /// #2805: Ctrl+Shift+A turns group selection on and off.
    #[test]
    fn ctrl_shift_a_toggles_group_selection() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let style = |app: &OpenCADStudio| app.tabs[i].scene.session.document.header.pick_style;
        let before = style(&app);
        // Also from a configuration saved before the binding existed.
        let mut cfg = crate::app::config::AppConfig::default();
        cfg.shortcuts.bindings.remove(&format!("{ACCEL}+SHIFT+A"));
        cfg.shortcuts.known_defaults.clear();
        app.apply_config(cfg);
        let key = format!("{ACCEL}+SHIFT+A");
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(key.clone())));
        assert_eq!(style(&app), before ^ 1);
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(key)));
        assert_eq!(style(&app), before);
        // The Groups panel's Group Selection button, and its light.
        let _ = app.dispatch_command("TOGGLEGROUPS");
        assert_eq!(style(&app), before ^ 1);
        assert_eq!(app.ribbon.group_selection, before & 1 == 0);
    }

    /// #3428: in a new configuration Ctrl+H turns group selection on and
    /// off; it does not open Find and Replace. Ctrl+F still does.
    #[test]
    fn ctrl_h_toggles_group_selection_in_a_new_configuration() {
        let defaults = default_bindings();
        assert_eq!(defaults[&format!("{ACCEL}+H")], "TOGGLEGROUPS");
        assert_eq!(defaults[&format!("{ACCEL}+F")], "FIND");

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.apply_config(crate::app::config::AppConfig::default());
        let i = app.active_tab;
        let style = |app: &OpenCADStudio| app.tabs[i].scene.session.document.header.pick_style;
        let before = style(&app);
        let key = format!("{ACCEL}+H");
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(key.clone())));
        assert_eq!(style(&app), before ^ 1);
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(key)));
        assert_eq!(style(&app), before);
    }

    /// A configuration saved with Ctrl+H on Find and Replace keeps it: the
    /// saved table is the user's, and a changed default does not replace it.
    #[test]
    fn a_saved_ctrl_h_binding_is_kept() {
        let mut app = OpenCADStudio::new_for_test();
        let key = format!("{ACCEL}+H");
        let mut cfg = crate::app::config::AppConfig::default();
        cfg.shortcuts
            .bindings
            .insert(key.clone(), "FIND".to_string());
        app.apply_config(cfg);
        assert_eq!(app.shortcut_editor.shortcut_bindings[&key], "FIND");
    }

    /// Ctrl+R opens the editor's Find and Replace while the multiline text
    /// editor is open, instead of cycling the drawing's viewports.
    #[test]
    fn ctrl_r_opens_find_and_replace_in_the_text_editor() {
        use crate::ui::window::mtext_dialogs::MTextDialog;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.open_mtext_editor(glam::DVec3::ZERO, None, "hello", 2.5, None);
        let _ = app.run_action("NEXTVIEWPORT");
        assert!(
            matches!(app.mtext_ui.mtext_dialog, Some(MTextDialog::Find(_))),
            "the Find and Replace dialog opens"
        );
        assert!(app.mtext_editor.is_some(), "the editor stays open");
    }

    /// Without the editor, Ctrl+R keeps its viewport meaning: no Find and
    /// Replace opens.
    #[test]
    fn ctrl_r_outside_the_editor_opens_no_find_and_replace() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_action("NEXTVIEWPORT");
        assert!(app.mtext_ui.mtext_dialog.is_none());
    }
}

#[cfg(test)]
mod plugin_tab_key_tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::plugin::external::{parse_plugin_toml, ExternalPlugin};
    use crate::ui::window::shortcuts::ShortcutMsg;

    const TOML: &str = r##"
[plugin]
id = "owner.pipes"
name = "Pipes"
[shortcuts]
"Shift+F1" = "TESTPIPE" # a comment
'F2+shift' = 'TESTPIPE 20'
Alt+F3 = TESTVALVE # another
# "Shift+F4" = "TESTVALVE"
"F8" = "TESTVALVE"
"Shift+F5" = ""
"Ctrl+S" = "TESTVALVE"
"name" = "TESTVALVE"
[opencad]
ribbon_order = 7
"##;

    fn plugin(id: &str, keys: &[(&str, &str)]) -> ExternalPlugin {
        let rows: String = keys.iter().map(|(k, c)| format!("\"{k}\" = \"{c}\"\n")).collect();
        parse_plugin_toml(&format!("[plugin]\nid = \"{id}\"\n[shortcuts]\n{rows}")).unwrap()
    }

    /// The app with the tabs `annotate` and `insert` standing for those of two
    /// plugins, and a key table as OCS comes with.
    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.shortcut_editor.shortcut_bindings = super::default_bindings().into_iter().collect();
        app.plugin_ui.external_plugins = vec![
            plugin("owner.pipes", &[("Shift+F1", "TESTPIPE"), ("F8", "TESTPIPE"), ("Shift+F3", "TESTPIPE")]),
            plugin("owner.wires", &[("Shift+F1", "TESTWIRE")]),
        ];
        app.plugin_ui.tab_owners =
            [("annotate", "owner.pipes".to_string()), ("insert", "owner.wires".to_string())].into_iter().collect();
        app
    }

    /// What `key` runs: the plugin's command, else what the table has.
    fn press(app: &mut OpenCADStudio, key: &str) -> Option<String> {
        let before = app.command_line.history.len();
        let task = app.update(Message::Shortcut(ShortcutMsg::Pressed(key.into())));
        app.drive_headless_task(task).unwrap();
        app.command_line.history[before..]
            .iter()
            .find_map(|line| ["TESTPIPE", "TESTWIRE"].into_iter().find(|name| line.text.contains(name)))
            .map(str::to_string)
    }

    #[test]
    fn the_file_gives_function_keys_as_the_table_writes_them() {
        let plugin = parse_plugin_toml(TOML).unwrap();
        let keys: Vec<(&str, &str)> =
            plugin.shortcuts.iter().map(|(k, c)| (k.as_str(), c.as_str())).collect();
        assert_eq!(
            keys,
            [("ALT+F3", "TESTVALVE"), ("F8", "TESTVALVE"), ("SHIFT+F1", "TESTPIPE"), ("SHIFT+F2", "TESTPIPE 20")]
        );
        assert_eq!((plugin.name.as_str(), plugin.ribbon_order), ("Pipes", 7));
    }

    #[test]
    fn the_tab_that_is_shown_decides_which_plugin_gets_the_key() {
        let mut app = app();
        for (tab, runs) in [("annotate", Some("TESTPIPE")), ("insert", Some("TESTWIRE")), ("layout", None)] {
            assert!(app.ribbon.select_by_id(tab), "{tab}");
            assert_eq!(press(&mut app, "SHIFT+F1").as_deref(), runs, "{tab}");
        }
        app.ribbon.select_by_id("annotate");
        app.ribbon.closed = true;
        assert_eq!(press(&mut app, "SHIFT+F1"), None, "no tab is shown");
    }

    #[test]
    fn a_key_of_the_table_comes_before_the_plugins() {
        let mut app = app();
        app.ribbon.select_by_id("annotate");
        let ortho = app.drafting_settings.ortho_mode;
        assert_eq!(press(&mut app, "F8"), None);
        assert_ne!(app.drafting_settings.ortho_mode, ortho, "F8 still switches Ortho");
        // Shift+F3 is not in the table: on another tab it is F3.
        assert_eq!(press(&mut app, "SHIFT+F3").as_deref(), Some("TESTPIPE"));
        app.shortcut_editor.shortcut_bindings.insert("SHIFT+F1".into(), "TESTWIRE".into());
        assert_eq!(press(&mut app, "SHIFT+F1").as_deref(), Some("TESTWIRE"), "the user's own key");
    }

    /// The page shows the plugins' keys, by plugin and not among its own rows,
    /// which Apply would save as the user's. A key that a command has is
    /// marked on both sides, before Apply too.
    #[test]
    fn the_page_shows_the_keys_of_the_plugins_to_read_only() {
        use crate::ui::window::cui_editor::Msg;
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        app.plugin_ui.external_plugins.push(plugin("owner.off", &[("Shift+F2", "TESTOFF")]));
        app.open_cui_keys_page();
        let view = app.keys_view();
        let taken = |view: &super::KeysView<'_>| -> Vec<(String, String, bool)> {
            let keys = view.plugins.iter().flat_map(|plugin| {
                let of = move |key: &super::PluginKey| (plugin.id.clone(), key.key.clone(), key.taken_by.is_some());
                plugin.keys.iter().map(of)
            });
            keys.collect()
        };
        let row = |id: &str, key: &str, taken| (id.to_string(), key.to_string(), taken);
        let mut expected = vec![
            row("owner.pipes", "F8", true),
            row("owner.pipes", "SHIFT+F1", false),
            row("owner.pipes", "SHIFT+F3", false),
            row("owner.wires", "SHIFT+F1", false),
        ];
        assert_eq!(taken(&view), expected, "a plugin without a tab is turned off");
        assert!(!view.rows.iter().any(|row| row.key == "SHIFT+F1"));
        assert_eq!(view.plugins_with("shift+f1"), ["owner.pipes", "owner.wires"]);
        drop(view);

        let _ = app.update_cui_editor(Msg::SelectPluginKey("owner.pipes".into(), "F8".into()));
        let view = app.keys_view();
        assert_eq!(view.plugin_key_picked().map(|(_, its)| its.action.as_str()), Some("TESTPIPE"));
        drop(view);
        assert!(!app.cui_pages_changed(), "nothing to apply");
        let _ = app.update_cui_editor(Msg::SelectKey(0));
        assert!(app.keys_view().plugin_key_picked().is_none());

        // The search by text, and by a key pressed.
        let shown = |app: &OpenCADStudio| {
            let view = app.keys_view();
            let plugins = view.plugins.iter();
            plugins.map(|plugin| view.plugin_keys_shown(plugin).len()).collect::<Vec<_>>()
        };
        let _ = app.update(Message::Shortcut(ShortcutMsg::EditorFilter("testw".into())));
        assert_eq!(shown(&app), [0, 1]);
        let _ = app.update(Message::Shortcut(ShortcutMsg::CaptureSearch));
        let _ = app.update(Message::Shortcut(ShortcutMsg::CaptureKey("SHIFT+F1".into())));
        assert_eq!(shown(&app), [1, 1]);
        assert!(app.keys_view().shown().is_empty() && app.keys_view().finds_plugin_key());

        app.shortcut_editor.shortcut_editor_rows.push(("SHIFT+F1".into(), "LINE".into()));
        (expected[1].2, expected[3].2) = (true, true);
        assert_eq!(taken(&app.keys_view()), expected);
    }
}
