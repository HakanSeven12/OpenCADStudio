//! The keys of the Keyboard shortcuts page of Customize User Interface
//! (SHORTCUTS): what they run, and the page's working rows, which wait for
//! Apply. The page itself is drawn in `cui_editor::keys`.

use crate::t;
use crate::ui::message::Message;
use iced::Element;
use rustc_hash::{FxHashMap, FxHashSet};

/// What a key runs when its command types more than one command's name (a
/// macro with answers, pauses or LISP): this and the id of the command in
/// the customization file.
const CUI_ACTION: &str = "CUI:";

/// The action of command `id` of the customization file.
pub fn cui_action(id: &str) -> String {
    format!("{CUI_ACTION}{}", id.to_uppercase())
}

/// The id of the customization file's command that `action` runs, `None`
/// for any other action.
pub fn cui_action_id(action: &str) -> Option<&str> {
    action.trim().strip_prefix(CUI_ACTION)
}

/// The actions of OCS itself that are no command of the customization file:
/// they always have their row on the page, and only their key changes.
pub const BUILT_IN: [&str; 18] = [
    "TOGGLE3DOSNAP",
    "DYNINPUT",
    "QUADTOGGLE",
    "NEXTLAYOUT",
    "PREVLAYOUT",
    "NEXTDRAWING",
    "PREVDRAWING",
    "FINALIZE",
    "COMMANDSPACE",
    "CANCEL",
    "DELETESELECTED",
    "BACKSPACE",
    "DYNTAB",
    "DYNTABPREV",
    "HISTORYPREV",
    "HISTORYNEXT",
    "CARETLEFT",
    "CARETRIGHT",
];

pub fn is_built_in(action: &str) -> bool {
    BUILT_IN.contains(&action)
}

/// The name of a built-in `action`.
pub fn built_in_name(action: &str) -> Option<String> {
    Some(match action {
        "TOGGLE3DOSNAP" => crate::tr!("cui", "key-3dosnap"),
        "DYNINPUT" => crate::tr!("cui", "key-dyninput"),
        "QUADTOGGLE" => crate::tr!("cui", "key-quad"),
        "NEXTLAYOUT" => crate::tr!("cui", "key-next-layout"),
        "PREVLAYOUT" => crate::tr!("cui", "key-prev-layout"),
        "NEXTDRAWING" => crate::tr!("cui", "key-next-drawing"),
        "PREVDRAWING" => crate::tr!("cui", "key-prev-drawing"),
        "FINALIZE" => crate::tr!("cui", "key-finalize"),
        "COMMANDSPACE" => crate::tr!("cui", "key-space"),
        "CANCEL" => crate::tr!("cui", "key-cancel"),
        "DELETESELECTED" => crate::tr!("cui", "key-delete"),
        "BACKSPACE" => crate::tr!("cui", "key-backspace"),
        "DYNTAB" => crate::tr!("cui", "key-next-field"),
        "DYNTABPREV" => crate::tr!("cui", "key-prev-field"),
        "HISTORYPREV" => crate::tr!("cui", "key-history-prev"),
        "HISTORYNEXT" => crate::tr!("cui", "key-history-next"),
        "CARETLEFT" => crate::tr!("cui", "key-caret-left"),
        "CARETRIGHT" => crate::tr!("cui", "key-caret-right"),
        _ => return None,
    })
}

/// `key` as the page writes it: `Ctrl+Shift+PgDn`.
pub fn key_text(key: &str) -> String {
    let parts = key.split('+').map(crate::ui::style::panel_look::key_name);
    parts.collect::<Vec<_>>().join("+")
}

/// Where `key` stands in the list: F-keys by their number and the other
/// keys by themselves, then those with Shift, Ctrl, Ctrl+Shift and so on.
/// Rows without a key go last.
fn key_order(key: &str) -> (bool, u8, bool, u32, String) {
    let key = key.to_ascii_uppercase();
    let (held, last) = key.rsplit_once('+').unwrap_or(("", &key));
    let held = held.split('+').map(|part| match part {
        "SHIFT" => 1,
        "CTRL" | "CONTROL" => 2,
        "ALT" => 4,
        "" => 0,
        _ => 8,
    });
    let number = last.strip_prefix('F').and_then(|n| n.parse().ok());
    (
        key.is_empty(),
        held.sum(),
        number.is_none(),
        number.unwrap_or_default(),
        last.to_string(),
    )
}

/// What the customization files say about keys, looked up once per change to
/// them.
#[derive(Debug, Default)]
pub struct KeyCommands {
    /// The revision of the customization it is of.
    pub of: crate::ui::cui::merge::Revision,
    /// The keys the files in effect give: what each runs, and its command.
    pub given: FxHashMap<String, (String, String)>,
    /// The commands by what a key of theirs runs (the first of each).
    pub by_action: FxHashMap<String, String>,
    /// What each key runs as OCS and the loaded files come.
    pub defaults: FxHashMap<String, String>,
    /// The keys the loaded partial files give, with the file's group.
    pub files: FxHashMap<String, String>,
}

/// A row of the page as it shows.
#[derive(Debug, Clone, Default)]
pub struct KeyRow {
    /// Empty while it has none.
    pub key: String,
    pub name: String,
    pub picture: Option<&'static [u8]>,
    /// The command of the customization file it runs.
    pub command: Option<String>,
    /// It is one of [`BUILT_IN`].
    pub built_in: bool,
    /// The partial file it comes from, by its group.
    pub file: Option<String>,
    /// It is not as it comes.
    pub edited: bool,
    /// Nothing runs by its command.
    pub unknown: bool,
    /// It is a plugin's list as a whole, which runs nothing by itself.
    pub list: bool,
}

/// A key a plugin brings (`[shortcuts]` in its `plugin.toml`): it works while
/// a ribbon tab of the plugin is shown, and only shows on the page.
#[derive(Debug, Clone, Default)]
pub struct PluginKey {
    pub key: String,
    /// The command it runs, and how that is called.
    pub action: String,
    pub name: String,
    pub picture: Option<&'static [u8]>,
    /// The command on the page that has the key, by its name: the plugin
    /// does not get it then.
    pub taken_by: Option<String>,
}

/// The keys of a loaded plugin.
#[derive(Debug, Clone, Default)]
pub struct PluginKeys {
    pub id: String,
    pub name: String,
    pub keys: Vec<PluginKey>,
}

/// What the Keyboard shortcuts page shows.
pub struct KeysView<'a> {
    /// As the editor's working rows, at the same places.
    pub rows: Vec<KeyRow>,
    pub editor: &'a ShortcutEditor,
    /// Whether the picked row came with OCS or a loaded file, so that it can
    /// go back to how it was.
    pub came: bool,
    /// What the picked row does, when it has no command in the file.
    pub help: String,
    /// The plugins that bring keys.
    pub plugins: Vec<PluginKeys>,
}

impl KeysView<'_> {
    pub fn searching(&self) -> bool {
        !self.editor.shortcut_filter.trim().is_empty()
    }

    /// Whether the search keeps a row with this key and name.
    fn finds(&self, key: &str, name: &str) -> bool {
        let query = self.editor.shortcut_filter.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        if self.editor.shortcut_filter_key {
            return normalize_key(key) == normalize_key(&query);
        }
        key.to_lowercase().contains(&query)
            || key_text(key).to_lowercase().contains(&query)
            || name.to_lowercase().contains(&query)
    }

    /// The keys of `plugin` the search keeps, by key.
    pub fn plugin_keys_shown<'k>(&self, plugin: &'k PluginKeys) -> Vec<&'k PluginKey> {
        let keys = plugin.keys.iter();
        let mut shown: Vec<&PluginKey> = keys
            .filter(|its| self.finds(&its.key, &its.name) || self.finds("", &its.action))
            .collect();
        shown.sort_by_cached_key(|its| key_order(&its.key));
        shown
    }

    /// Whether the search keeps a key of a plugin.
    pub fn finds_plugin_key(&self) -> bool {
        let mut plugins = self.plugins.iter();
        plugins.any(|plugin| !self.plugin_keys_shown(plugin).is_empty())
    }

    /// The picked key of a plugin, and the plugin.
    pub fn plugin_key_picked(&self) -> Option<(&PluginKeys, &PluginKey)> {
        let (id, key) = self.editor.plugin_key_selected.as_ref()?;
        let plugin = self.plugins.iter().find(|plugin| plugin.id == *id)?;
        Some((plugin, plugin.keys.iter().find(|its| its.key == *key)?))
    }

    /// The plugins that bring `key` too, by their names.
    pub fn plugins_with(&self, key: &str) -> Vec<&str> {
        let key = normalize_key(key);
        let plugins = self.plugins.iter();
        plugins
            .filter(|plugin| plugin.keys.iter().any(|its| its.key == key))
            .map(|plugin| plugin.name.as_str())
            .collect()
    }

    /// The places of the rows the search keeps, by key (see [`key_order`]).
    /// A new row still waiting for its key always shows, before the others.
    pub fn shown(&self) -> Vec<usize> {
        let editor = self.editor;
        let fits = |idx: usize, row: &KeyRow| {
            (editor.shortcut_pending_add && idx == 0) || self.finds(&row.key, &row.name)
        };
        let mut shown: Vec<usize> = (0..self.rows.len())
            .filter(|idx| fits(*idx, &self.rows[*idx]))
            .collect();
        shown.sort_by_cached_key(|idx| {
            let row = &self.rows[*idx];
            let new = editor.shortcut_pending_add && *idx == 0;
            (!new, key_order(&row.key), row.name.to_lowercase())
        });
        shown
    }
}

/// The "Reset to default" question of the page, while it is asked.
pub fn reset_popup<'a>(view: &KeysView<'a>) -> Option<Element<'a, Message>> {
    use crate::ui::style::panel_look as pl;
    view.editor.shortcut_reset_confirm.then(|| {
        pl::confirm(
            pl::art::ROTATE,
            t!("Reset to default").into_owned(),
            crate::tr!("ribbon-customize", "keys-reset-ask"),
            t!("Cancel").into_owned(),
            (
                t!("Cancel").into_owned(),
                Message::Shortcut(ShortcutMsg::EditorResetDeny),
            ),
            (
                t!("Reset").into_owned(),
                Message::Shortcut(ShortcutMsg::EditorResetConfirm),
            ),
        )
    })
}

/// What happens to the page's rows.
#[derive(Debug, Clone)]
pub enum ShortcutMsg {
    /// The search, as typed.
    EditorFilter(String),
    /// Take the row out; of a built-in action's last row only its key.
    EditorRemove(usize),
    /// Put the row back as it comes with OCS or the loaded file.
    EditorRevert(usize),
    /// Ask whether to put every key back.
    EditorResetAsk,
    /// Put every key back as OCS and the loaded files have them.
    EditorResetConfirm,
    EditorResetDeny,
    /// The next key pressed goes to that row; again, it no longer does.
    CaptureStart(usize),
    /// The next key pressed is searched for; again, it no longer is.
    CaptureSearch,
    /// The key pressed for it.
    CaptureKey(String),
    /// The key just pressed is another command's: it goes to the row it was
    /// pressed for.
    UseHere,
    /// Esc: no key after all, and a new row without one goes.
    CaptureCancel,
    /// Canonical key emitted by the global keyboard subscription.
    Pressed(String),
}

/// Canonical form used by the editor, command interface, config and key event
/// resolver. Modifier order is stable so equivalent user input shares one row.
pub fn normalize_key(value: &str) -> String {
    let mut ctrl = false;
    let mut cmd = false;
    let mut alt = false;
    let mut shift = false;
    let mut key = String::new();

    for part in value
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        match part.to_uppercase().as_str() {
            "CTRL" | "CONTROL" => ctrl = true,
            "CMD" | "COMMAND" | "META" | "SUPER" => cmd = true,
            "ALT" | "OPTION" => alt = true,
            "SHIFT" => shift = true,
            "ESC" => key = "ESCAPE".to_string(),
            "RETURN" => key = "ENTER".to_string(),
            "ARROWUP" => key = "UP".to_string(),
            "ARROWDOWN" => key = "DOWN".to_string(),
            "ARROWLEFT" => key = "LEFT".to_string(),
            "ARROWRIGHT" => key = "RIGHT".to_string(),
            other => key = other.to_string(),
        }
    }

    let mut parts = Vec::with_capacity(5);
    if ctrl {
        parts.push("CTRL");
    }
    if cmd {
        parts.push("CMD");
    }
    if alt {
        parts.push("ALT");
    }
    if shift {
        parts.push("SHIFT");
    }
    if !key.is_empty() {
        parts.push(&key);
    }
    parts.join("+")
}

/// A key pressed for row `row` that row `by` has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub row: usize,
    pub key: String,
    pub by: usize,
}

/// The keys in use and the working rows of the Keyboard shortcuts page.
#[derive(Debug, Clone, Default)]
pub struct ShortcutEditor {
    /// Complete editable key → command/action table: the settings' keys
    /// and those of the customization file's commands.
    pub shortcut_bindings: FxHashMap<String, String>,
    /// The keys the customization file gives its commands, as last taken
    /// into `shortcut_bindings`. The settings do not keep these.
    pub cui_bindings: FxHashMap<String, String>,
    /// OCS's own keys the user's customization file gives to another
    /// command, with what they ran: they come back when it no longer does.
    pub replaced_keys: FxHashMap<String, String>,
    /// The settings' keys of commands were moved into the user's
    /// customization file (once).
    pub keys_in_cui: bool,
    /// Until then: the shipped keys the settings took away, which the
    /// customization file does not bring back.
    pub removed_keys: FxHashSet<String>,
    /// Working rows of the Keyboard shortcuts page: a key (empty while the
    /// row has none, as a built-in action's may) and what it runs.
    pub shortcut_editor_rows: Vec<(String, String)>,
    /// The keys as the page read them: what the rows changed waits for
    /// Apply.
    pub shortcut_rows_base: std::collections::BTreeMap<String, String>,
    /// The picked row.
    pub shortcut_selected: Option<usize>,
    /// Or the picked key of a plugin: the plugin's id, and the key. It is no
    /// working row, which Apply would save as the user's own.
    pub plugin_key_selected: Option<(String, String)>,
    /// Search text of the page; filters the displayed rows only.
    pub shortcut_filter: String,
    /// The search is a key that was pressed: only that one shows.
    pub shortcut_filter_key: bool,
    /// The row the next key combination pressed goes to. While this or
    /// `shortcut_capture_search` is set, the keyboard subscription swallows
    /// every key so captured shortcuts do not run in the drawing.
    pub shortcut_capture_row: Option<usize>,
    /// The next key combination pressed is searched for.
    pub shortcut_capture_search: bool,
    /// The key pressed is in use: which of the two gets it is asked.
    pub shortcut_taken: Option<Taken>,
    /// The first row is a new one that has no key yet: it goes when another
    /// row is picked or Esc is pressed.
    pub shortcut_pending_add: bool,
    /// True while the "Reset to default" confirmation is showing.
    pub shortcut_reset_confirm: bool,
}

/// What a shortcut editor message asks of the application around it.
#[derive(Debug, Clone)]
pub enum ShortcutEffect {
    None,
    /// Put this row back as it comes.
    Revert(usize),
    /// Put the default bindings back.
    ResetToDefaults,
    /// A key combination pressed outside the editor: run its binding.
    Pressed(String),
}

impl ShortcutEditor {
    /// A key pressed now is the page's.
    pub fn capturing(&self) -> bool {
        self.shortcut_capture_row.is_some() || self.shortcut_capture_search
    }

    fn disarm(&mut self) {
        self.shortcut_capture_row = None;
        self.shortcut_capture_search = false;
        self.shortcut_taken = None;
    }

    /// Row `idx` out of the list; the picked row stays the picked one.
    fn drop_row(&mut self, idx: usize) {
        self.shortcut_editor_rows.remove(idx);
        if idx == 0 {
            self.shortcut_pending_add = false;
        }
        self.shortcut_selected = match self.shortcut_selected {
            Some(picked) if picked == idx => None,
            Some(picked) if picked > idx => Some(picked - 1),
            picked => picked,
        };
    }

    /// Nothing waits for a key any more, and a new row without one goes.
    fn drop_draft(&mut self) {
        self.disarm();
        if self.shortcut_pending_add {
            self.drop_row(0);
        }
    }

    /// Pick row `idx`; returns its place, which a new row that goes may
    /// have changed.
    pub fn select(&mut self, idx: usize) -> usize {
        let mut idx = idx;
        if self.shortcut_selected != Some(idx) {
            idx -= usize::from(self.shortcut_pending_add && idx > 0);
            self.drop_draft();
        }
        self.shortcut_selected = Some(idx);
        self.plugin_key_selected = None;
        idx
    }

    /// Pick `key` of plugin `id`.
    pub fn select_plugin_key(&mut self, id: String, key: String) {
        self.drop_draft();
        self.shortcut_selected = None;
        self.plugin_key_selected = Some((id, key));
    }

    /// A new row that runs `action`, picked and waiting for its key.
    fn add_row(&mut self, action: String) {
        self.drop_draft();
        self.shortcut_editor_rows.insert(0, (String::new(), action));
        self.shortcut_pending_add = true;
        self.shortcut_selected = Some(0);
        self.plugin_key_selected = None;
        self.shortcut_capture_row = Some(0);
        // It shows, whatever was searched for.
        self.shortcut_filter.clear();
    }

    /// `action` of a command: on row `at`, which keeps its key, unless that
    /// is a built-in one; else on a new row, which waits for its key.
    pub fn take_action(&mut self, at: Option<usize>, action: String) {
        let at = at.filter(|idx| {
            let row = self.shortcut_editor_rows.get(*idx);
            row.is_some_and(|(_, runs)| !is_built_in(runs))
        });
        match at {
            Some(idx) => {
                let idx = self.select(idx);
                self.shortcut_editor_rows[idx].1 = action;
            }
            None => self.add_row(action),
        }
    }

    /// `key` for row `idx`; when another row has it, the page asks first.
    fn give_key(&mut self, idx: usize, key: String) {
        self.disarm();
        let has = |(other, _): &(String, String)| normalize_key(other) == key;
        if key.is_empty() || self.shortcut_editor_rows.get(idx).is_none_or(has) {
            return;
        }
        if let Some(by) = self.shortcut_editor_rows.iter().position(has) {
            self.shortcut_taken = Some(Taken { row: idx, key, by });
            return;
        }
        self.shortcut_editor_rows[idx].0 = key;
        if idx == 0 {
            self.shortcut_pending_add = false;
        }
    }

    /// The key of row `idx` goes, and the row with it: of a built-in action
    /// one stays, to give it a key again.
    fn take_out(&mut self, idx: usize) {
        self.disarm();
        let Some((_, action)) = self.shortcut_editor_rows.get(idx) else {
            return;
        };
        let rows = self.shortcut_editor_rows.iter();
        let last = is_built_in(action) && rows.filter(|(_, other)| other == action).count() == 1;
        if last {
            self.shortcut_editor_rows[idx].0.clear();
        } else {
            self.drop_row(idx);
        }
    }

    /// The key and action row `idx` has as OCS and the loaded files come
    /// (`defaults`): what its key runs there, else the key its own action
    /// lost. `None` for a row of the user's own.
    pub fn original(
        &self,
        idx: usize,
        defaults: &FxHashMap<String, String>,
    ) -> Option<(String, String)> {
        let (key, action) = self.shortcut_editor_rows.get(idx)?;
        if !is_built_in(action) {
            if let Some(runs) = defaults.get(key) {
                return Some((key.clone(), runs.clone()));
            }
        }
        let own = defaults.iter().filter(|(_, runs)| *runs == action);
        let mut own: Vec<&String> = own.map(|(key, _)| key).collect();
        own.sort();
        let free = |own: &&String| {
            let mut rows = self.shortcut_editor_rows.iter();
            !rows.any(|(key, runs)| key == *own && runs == action)
        };
        let back = match own.contains(&key) {
            true => key.clone(),
            false => own.into_iter().find(free)?.clone(),
        };
        Some((back, action.clone()))
    }

    /// Put row `idx` back as [`Self::original`] has it.
    pub fn revert(&mut self, idx: usize, defaults: &FxHashMap<String, String>) {
        let Some((key, action)) = self.original(idx, defaults) else {
            return;
        };
        if self.shortcut_editor_rows[idx].0 != key {
            return self.give_key(idx, key);
        }
        self.disarm();
        self.shortcut_editor_rows[idx].1 = action.clone();
        // A built-in action's row that waited for a key has this one now.
        let spare = |(at, (key, runs)): (usize, &(String, String))| {
            (at != idx && key.is_empty() && *runs == action).then_some(at)
        };
        if let Some(at) = self.shortcut_editor_rows.iter().enumerate().find_map(spare) {
            self.drop_row(at);
        }
    }

    /// Apply `msg` to the page's rows, capture and question; returns what
    /// the application has to do around them.
    pub fn update(&mut self, msg: ShortcutMsg) -> ShortcutEffect {
        match msg {
            ShortcutMsg::EditorFilter(value) => {
                self.shortcut_filter = value;
                self.shortcut_filter_key = false;
                self.shortcut_capture_search = false;
            }
            ShortcutMsg::EditorRemove(idx) => self.take_out(idx),
            ShortcutMsg::EditorRevert(idx) => return ShortcutEffect::Revert(idx),
            ShortcutMsg::CaptureStart(idx) => {
                let armed = self.shortcut_capture_row == Some(idx);
                self.disarm();
                self.shortcut_capture_row = (!armed).then_some(idx);
            }
            ShortcutMsg::CaptureSearch => {
                let armed = self.shortcut_capture_search;
                self.disarm();
                self.shortcut_capture_search = !armed;
            }
            ShortcutMsg::CaptureKey(raw) => {
                let key = normalize_key(&raw);
                if self.shortcut_capture_search && !key.is_empty() {
                    self.shortcut_filter = key_text(&key);
                    self.shortcut_filter_key = true;
                    self.shortcut_capture_search = false;
                } else if let Some(idx) = self.shortcut_capture_row {
                    self.give_key(idx, key);
                }
            }
            ShortcutMsg::UseHere => {
                if let Some(Taken { row, key, by }) = self.shortcut_taken.take() {
                    self.shortcut_editor_rows[row].0 = key;
                    if row == 0 {
                        self.shortcut_pending_add = false;
                    }
                    self.take_out(by);
                }
            }
            ShortcutMsg::CaptureCancel => self.drop_draft(),
            ShortcutMsg::EditorResetAsk => self.shortcut_reset_confirm = true,
            ShortcutMsg::EditorResetDeny => self.shortcut_reset_confirm = false,
            ShortcutMsg::EditorResetConfirm => return ShortcutEffect::ResetToDefaults,
            ShortcutMsg::Pressed(key) => return ShortcutEffect::Pressed(key),
        }
        ShortcutEffect::None
    }

    /// Every row as `defaults` has it, and a row without a key for each
    /// built-in action that has none there.
    pub fn show_rows(&mut self, keys: &FxHashMap<String, String>) {
        let mut rows: Vec<(String, String)> = keys
            .iter()
            .map(|(key, action)| (key.clone(), action.clone()))
            .collect();
        rows.sort();
        self.shortcut_editor_rows = rows;
        self.fill_built_in();
        self.shortcut_pending_add = false;
        self.disarm();
        self.shortcut_selected = None;
        self.plugin_key_selected = None;
        self.shortcut_reset_confirm = false;
    }

    /// A row without a key for each built-in action that has no row.
    pub fn fill_built_in(&mut self) {
        for action in BUILT_IN {
            let mut rows = self.shortcut_editor_rows.iter();
            if !rows.any(|(_, runs)| runs == action) {
                self.shortcut_editor_rows
                    .push((String::new(), action.to_string()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(rows: &[(&str, &str)]) -> ShortcutEditor {
        ShortcutEditor {
            shortcut_editor_rows: pairs(rows),
            ..Default::default()
        }
    }

    fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        let own = |(key, action): &(&str, &str)| (key.to_string(), action.to_string());
        rows.iter().map(own).collect()
    }

    /// A key another command has is asked about: used here, the other loses
    /// it, a built-in action keeps its row, and Esc leaves all as it was.
    #[test]
    fn a_key_in_use_goes_to_one_of_the_two() {
        let rows = [("F7", "GRID"), ("F12", "DYNINPUT"), ("CTRL+L", "LINE")];
        let mut keys = editor(&rows);
        for (key, by) in [("F7", 0), ("F12", 1)] {
            keys.select(2);
            keys.update(ShortcutMsg::CaptureStart(2));
            keys.update(ShortcutMsg::CaptureKey(key.into()));
            assert_eq!(keys.shortcut_taken.as_ref().map(|t| t.by), Some(by));
            keys.update(ShortcutMsg::CaptureCancel);
            assert_eq!(keys.shortcut_editor_rows, pairs(&rows));
        }
        keys.update(ShortcutMsg::CaptureStart(2));
        keys.update(ShortcutMsg::CaptureKey("F12".into()));
        keys.update(ShortcutMsg::UseHere);
        let now = [("F7", "GRID"), ("", "DYNINPUT"), ("F12", "LINE")];
        assert_eq!(keys.shortcut_editor_rows, pairs(&now));
        keys.update(ShortcutMsg::CaptureStart(2));
        keys.update(ShortcutMsg::CaptureKey("F7".into()));
        keys.update(ShortcutMsg::UseHere);
        assert_eq!(
            keys.shortcut_editor_rows,
            pairs(&[("", "DYNINPUT"), ("F7", "LINE")])
        );
        assert_eq!(keys.shortcut_selected, Some(1));
    }

    /// A new row goes when another is picked before it has a key, and the
    /// one picked is the one pressed.
    #[test]
    fn a_new_row_without_a_key_goes() {
        let rows = [("F7", "GRID"), ("F8", "ORTHO")];
        let mut keys = editor(&rows);
        keys.take_action(None, "LINE".into());
        assert_eq!(keys.select(2), 1);
        assert_eq!(keys.shortcut_editor_rows, pairs(&rows));
        assert!(!keys.capturing());
        keys.take_action(None, "ORTHO".into());
        keys.update(ShortcutMsg::CaptureKey("F9".into()));
        assert_eq!(keys.shortcut_editor_rows[0], ("F9".into(), "ORTHO".into()));
        assert_eq!(keys.select(2), 2);
        assert_eq!(keys.shortcut_editor_rows.len(), 3);
    }

    /// Revert: a shipped key runs its own command again, and a command moved
    /// to another key gets its own back.
    #[test]
    fn a_row_goes_back_to_what_it_came_with() {
        let defaults: FxHashMap<String, String> = pairs(&[("F7", "GRID"), ("F12", "DYNINPUT")])
            .into_iter()
            .collect();
        let mut keys = editor(&[("F7", "LINE"), ("F12", "ORTHO"), ("", "DYNINPUT")]);
        keys.revert(0, &defaults);
        keys.revert(1, &defaults);
        assert_eq!(
            keys.shortcut_editor_rows,
            pairs(&[("F7", "GRID"), ("F12", "DYNINPUT")])
        );
        let mut keys = editor(&[("F9", "GRID"), ("F4", "DYNINPUT"), ("CTRL+L", "LINE")]);
        keys.revert(0, &defaults);
        keys.revert(1, &defaults);
        keys.revert(2, &defaults);
        let now = [("F7", "GRID"), ("F12", "DYNINPUT"), ("CTRL+L", "LINE")];
        assert_eq!(keys.shortcut_editor_rows, pairs(&now));
    }
}
