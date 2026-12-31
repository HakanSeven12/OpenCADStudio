//! SPELL: the Check Spelling window.
//!
//! The objects in the chosen place are read in drawing order, each word
//! checked with the system spell checker of the main dictionary. A word not
//! in it stops the check: it can be changed (here or everywhere), ignored
//! (here or everywhere) or added to the user's dictionary, and each change
//! can be taken back with Undo while the window is open.

use ocs_commands::modules::annotate::text_edit::parse_handles;
use ocs_commands::modules::annotate::text_edit::hex;
use std::cell::RefCell;
use std::collections::HashMap;

use crate::app::control::spellcheck::SystemSpeller;
use crate::app::control::text_ops::{decode_dxf_escapes, replace_mtext_safe, TextMatcher};
use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand, CmdResult};
use crate::ui::window::spell_dialog::{SpellFind, SpellMsg, SpellScope, SpellState};
use document::{EntityType, Handle};
use glam::DVec3;
use iced::Task;

/// The main dictionaries offered, those the system can check shown.
const LANGUAGES: &[(&str, &str)] = &[
    ("en-US", "American English"),
    ("en-GB", "British English"),
    ("en-CA", "Canadian English"),
    ("ca-ES", "Catalan"),
    ("cs-CZ", "Czech"),
    ("da-DK", "Danish"),
    ("nl-NL", "Dutch"),
    ("fi-FI", "Finnish"),
    ("fr-FR", "French"),
    ("de-DE", "German"),
    ("it-IT", "Italian"),
    ("nb-NO", "Norwegian (Bokmal)"),
    ("pt-BR", "Portuguese (Brazilian)"),
    ("pt-PT", "Portuguese (Iberian)"),
    ("ru-RU", "Russian"),
    ("es-ES", "Spanish"),
    ("sv-SE", "Swedish"),
    ("tr-TR", "Turkish"),
];

/// The system speller in use, and what it said of the words asked so far.
struct Speller {
    /// The language it was made for. The speller's own name for it can differ:
    /// `nl_NL` for `nl-NL`, and the system's language for an empty one.
    asked_for: String,
    system: SystemSpeller,
    known: HashMap<String, bool>,
}

thread_local! {
    static SPELLER: RefCell<Option<Speller>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    static DICTIONARIES_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn with_loaded<T>(language: &str, f: impl FnOnce(&mut Speller) -> T) -> T {
    SPELLER.with(|cell| {
        let mut cell = cell.borrow_mut();
        let speller = cell
            .take()
            .filter(|speller| speller.asked_for == language)
            .unwrap_or_else(|| {
                #[cfg(test)]
                DICTIONARIES_READ.with(|count| count.set(count.get() + 1));
                Speller {
                    asked_for: language.to_string(),
                    system: SystemSpeller::new((!language.is_empty()).then_some(language)),
                    known: HashMap::new(),
                }
            });
        f(cell.insert(speller))
    })
}

/// Lets go of the system speller before the program ends. Left to the end of
/// the thread, Windows releases it while the process is already shutting down,
/// and that call waits for ever (#6182).
pub(crate) fn release_speller() {
    let speller = SPELLER.with(|cell| cell.borrow_mut().take());
    drop(speller);
}

/// Run `f` with the speller of `language` (made once per language).
fn with_speller<T>(language: &str, f: impl FnOnce(&SystemSpeller) -> T) -> T {
    with_loaded(language, |speller| f(&speller.system))
}

/// Whether the main dictionary has `word`. Each word is asked once: the text
/// editor checks its whole text on every key, and for a word it does not list
/// the Linux speller starts hunspell.
fn in_dictionary(language: &str, word: &str) -> bool {
    with_loaded(language, |speller| {
        if let Some(&known) = speller.known.get(word) {
            return known;
        }
        let known = speller.system.check_word(word, false).0;
        speller.known.insert(word.to_string(), known);
        known
    })
}

/// The main dictionary's suggestions for `word`, best first.
pub(crate) fn spelling_suggestions(language: &str, word: &str) -> Vec<String> {
    with_speller(language, |sp| sp.check_word(word, true).1)
}

/// The words of a custom dictionary file: one per line, UTF-16 or UTF-8
/// with a byte order mark, else the system's code page.
pub(crate) fn read_word_file(path: &str) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let text = if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        encoding_rs::UTF_16BE.decode_without_bom_handling(rest).0.into_owned()
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        encoding_rs::UTF_16LE.decode_without_bom_handling(rest).0.into_owned()
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| encoding_rs::WINDOWS_1252.decode(&bytes).0.into_owned())
    };
    text.lines()
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Write a custom dictionary file: UTF-16 (big-endian, with its byte order
/// mark), one word per line.
pub(crate) fn write_word_file(path: &str, words: &[String]) -> std::io::Result<()> {
    let mut bytes = vec![0xFE, 0xFF];
    for unit in words.join("\r\n").encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    std::fs::write(path, bytes)
}

/// The words the spell checker lets pass besides the main dictionary: the
/// profile's word list and the custom dictionary in use.
pub(crate) fn custom_words(prefs: &crate::app::settings::SpellPrefs) -> Vec<String> {
    let mut words = prefs.custom.clone();
    if let Some(path) = prefs.current_custom.and_then(|n| prefs.custom_files.get(n)) {
        words.extend(read_word_file(path));
    }
    words
}

/// The misspelled words of `text` (one char per editor slot) as char
/// ranges, by the main dictionary, the custom words and the options.
pub(crate) fn misspelled(
    text: &str,
    prefs: &crate::app::settings::SpellPrefs,
    custom: &[String],
) -> Vec<(usize, usize)> {
    words(text, 0)
        .into_iter()
        .filter(|&(s, e)| {
            let word = &text[s..e];
            !skipped(word, &prefs.options)
                && !custom.iter().any(|w| w.eq_ignore_ascii_case(word))
                && !in_dictionary(&prefs.language, word)
        })
        .map(|(s, e)| (text[..s].chars().count(), text[..e].chars().count()))
        .collect()
}

/// The words of the custom dictionary file in use (none for the profile's
/// own list, which SPELL keeps itself).
fn custom_words_extra(prefs: &crate::app::settings::SpellPrefs) -> Vec<String> {
    prefs
        .current_custom
        .and_then(|n| prefs.custom_files.get(n))
        .map(|path| read_word_file(path))
        .unwrap_or_default()
}

/// The main dictionaries offered (tag, name).
pub(crate) fn dictionary_languages() -> Vec<(String, String)> {
    available_languages()
}

fn available_languages() -> Vec<(String, String)> {
    LANGUAGES
        .iter()
        .filter(|(tag, _)| {
            let s = SystemSpeller::new(Some(tag));
            s.is_available() && s.language().eq_ignore_ascii_case(tag)
        })
        .map(|(tag, name)| (tag.to_string(), name.to_string()))
        .collect()
}

/// The text the check reads in an object, `None` when it holds none.
fn checked_text(
    entity: &EntityType,
    options: &crate::ui::window::spell_dialog::SpellOptions,
) -> Option<String> {
    match entity {
        EntityType::Text(t) => Some(decode_dxf_escapes(&t.value)),
        EntityType::MText(m) => Some(decode_dxf_escapes(
            &document::entities::mtext_format::parse_mtext(&m.value, true).to_plain_text(),
        )),
        EntityType::AttributeEntity(a) if options.attributes => {
            Some(decode_dxf_escapes(a.get_value()))
        }
        EntityType::AttributeDefinition(a) if options.attributes => {
            Some(decode_dxf_escapes(&a.default_value))
        }
        EntityType::Dimension(d) if options.dimensions => {
            let text = d.base().text.clone();
            (!text.is_empty() && text != "<>").then(|| decode_dxf_escapes(&text.replace("<>", " ")))
        }
        _ => None,
    }
}

/// The words of `text` from byte `from`: (start, end) of each.
fn words(text: &str, from: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '’' || c == '-';
    for (i, c) in text.char_indices().skip_while(|(i, _)| *i < from) {
        match (is_word(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    // Leading and trailing apostrophes and hyphens are punctuation.
    out.into_iter()
        .filter_map(|(s, e)| {
            let word = &text[s..e];
            let trimmed_start = word.len() - word.trim_start_matches(['\'', '’', '-']).len();
            let trimmed = word.trim_matches(['\'', '’', '-']);
            (!trimmed.is_empty()).then(|| (s + trimmed_start, s + trimmed_start + trimmed.len()))
        })
        .collect()
}

/// Whether the options let `word` pass without a check.
fn skipped(word: &str, options: &crate::ui::window::spell_dialog::SpellOptions) -> bool {
    let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return true;
    }
    let has_digit = word.chars().any(|c| c.is_numeric());
    let has_punct = word.chars().any(|c| !c.is_alphanumeric());
    let upper = letters.iter().all(|c| c.is_uppercase());
    let first_upper = letters.first().is_some_and(|c| c.is_uppercase());
    let rest_lower = letters.iter().skip(1).all(|c| c.is_lowercase());
    let mixed = !upper && letters.iter().skip(1).any(|c| c.is_uppercase());
    (options.ignore_numbers && has_digit)
        || (options.ignore_punctuation && has_punct)
        || (options.ignore_upper && upper && letters.len() > 1)
        || (options.ignore_capitalized && first_upper && rest_lower)
        || (options.ignore_mixed && mixed)
}

/// Selection for SPELL's Selected objects: `Select objects:`, then the
/// window comes back with them.
pub struct SpellSelectCommand;

impl CadCommand for SpellSelectCommand {
    fn name(&self) -> &'static str {
        "SPELL"
    }

    fn prompt(&self) -> String {
        crate::t!("Select objects:").into_owned()
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch("_SPELLSELECTED".to_string())
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch("_SPELLSELECTED".to_string())
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for SpellSelectCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn gathers_until_enter(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if handles.is_empty() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!("_SPELLSELECTED {}", hex(&handles)))
    }
}

impl OpenCADStudio {
    pub(super) fn dispatch_spell(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
        match verb
            .trim_start_matches(['_', '.'])
            .to_ascii_uppercase()
            .as_str()
        {
            // A pickfirst selection is not used: the window opens on the
            // place chosen last (Entire drawing at first), as measured.
            "SPELL" if rest.trim().is_empty() => {
                self.open_spell(i, None);
                Some(Task::none())
            }
            "SPELLSELECTED" if verb.starts_with('_') => {
                let handles = parse_handles(rest.trim());
                let kept = self.spell.take();
                self.spell = kept;
                self.open_spell(i, (!handles.is_empty()).then_some(handles));
                Some(Task::none())
            }
            _ => None,
        }
    }

    fn open_spell(&mut self, i: usize, selection: Option<Vec<Handle>>) {
        let mut state = self.spell.take().unwrap_or_else(|| {
            let languages = available_languages();
            // American English first, as the reference offers; else the
            // system's own language.
            let language = if !self.prefs.spell.language.is_empty() {
                self.prefs.spell.language.clone()
            } else if languages.iter().any(|(tag, _)| tag == "en-US") {
                "en-US".to_string()
            } else {
                with_speller("", |s| s.language().to_string())
            };
            SpellState {
                language,
                languages,
                options: self.prefs.spell.options,
                custom: self.prefs.spell.custom.clone(),
                ..Default::default()
            }
        });
        if let Some(selection) = selection {
            state.scope = SpellScope::Selection;
            state.selection = selection;
        }
        state.running = false;
        state.current = None;
        state.status.clear();
        state.list_keys.active = false;
        self.tabs[i].scene.session.deselect_all();
        self.spell = Some(state);
        self.active_modal = Some(crate::app::ModalKind::Spell);
        self.modal_frame.modal_offset = iced::Vector::ZERO;
        self.modal_frame.modal_resize = iced::Vector::ZERO;
    }

    /// The objects the check reads, in drawing order.
    fn spell_targets(&self, i: usize, state: &SpellState) -> Vec<Handle> {
        let scene = &self.tabs[i].scene;
        let wanted: Option<std::collections::HashSet<Handle>> = match state.scope {
            SpellScope::Selection => Some(state.selection.iter().copied().collect()),
            _ => None,
        };
        scene
            .session.document
            .entities()
            .filter(|e| checked_text(e, &state.options).is_some())
            .map(|e| e.common().handle)
            .filter(|h| match (&wanted, state.scope) {
                (Some(set), _) => set.contains(h),
                (None, SpellScope::Space) => scene.entity_belongs_to_active_space(*h),
                _ => true,
            })
            .collect()
    }

    /// Go on from the cursor to the next word not in the dictionary; at the
    /// end the check is complete.
    fn spell_advance(&mut self, i: usize) {
        let Some(mut state) = self.spell.take() else {
            return;
        };
        state.current = None;
        state.suggestions.clear();
        state.replacement.clear();
        let language = state.language.clone();
        let extra = custom_words_extra(&self.prefs.spell);
        while state.cursor.0 < state.targets.len() {
            let handle = state.targets[state.cursor.0];
            let text = self.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .and_then(|e| checked_text(e, &state.options))
                .unwrap_or_default();
            let found = words(&text, state.cursor.1).into_iter().find(|&(s, e)| {
                let word = &text[s..e];
                if skipped(word, &state.options)
                    || state.ignored.iter().any(|w| w == word)
                    || state.custom.iter().any(|w| w.eq_ignore_ascii_case(word))
                    || extra.iter().any(|w| w.eq_ignore_ascii_case(word))
                {
                    return false;
                }
                !with_speller(&language, |sp| sp.check_word(word, false).0)
            });
            match found {
                Some((s, e)) => {
                    let word = text[s..e].to_string();
                    let suggestions = with_speller(&language, |sp| sp.check_word(&word, true).1);
                    state.replacement =
                        suggestions.first().cloned().unwrap_or_else(|| word.clone());
                    state.suggestions = suggestions;
                    state.cursor.1 = e;
                    state.current = Some(SpellFind {
                        handle,
                        word,
                        start: s,
                        end: e,
                        text,
                    });
                    // The object with the word shows selected.
                    self.tabs[i].scene.session.deselect_all();
                    self.tabs[i].scene.select_entity(handle, true);
                    self.spell = Some(state);
                    return;
                }
                None => state.cursor = (state.cursor.0 + 1, 0),
            }
        }
        state.running = false;
        state.status = crate::tr!("spell", "complete");
        self.tabs[i].scene.session.deselect_all();
        self.spell = Some(state);
    }

    /// `word` → `replacement` in `handle`: the occurrence the check stopped
    /// at (`nth`, counted in its text), or all of them.
    fn spell_replace_in(
        &mut self,
        i: usize,
        handle: Handle,
        word: &str,
        replacement: &str,
        nth: Option<usize>,
    ) -> Option<(Handle, EntityType)> {
        let before = self.tabs[i].scene.session.document.get_entity(handle)?.clone();
        let matcher = TextMatcher::new(word.to_string(), true, true, false);
        let replace_plain = |value: &str| -> Option<String> {
            let hits = matcher.find_all_in(value);
            if hits.is_empty() {
                return None;
            }
            let mut out = value.to_string();
            let picked: Vec<(usize, usize)> = match nth {
                Some(n) => hits
                    .get(n)
                    .or_else(|| hits.first())
                    .copied()
                    .into_iter()
                    .collect(),
                None => hits,
            };
            for (s, e) in picked.into_iter().rev() {
                out.replace_range(s..e, replacement);
            }
            Some(out)
        };
        let mut after = before.clone();
        let changed = match &mut after {
            EntityType::Text(t) => replace_plain(&t.value).map(|v| t.value = v).is_some(),
            EntityType::MText(m) => {
                // ponytail: the first (or every) MTEXT occurrence; an earlier
                // copy ignored once is changed instead of the one shown.
                let (value, n) = replace_mtext_safe(&m.value, &matcher, replacement, nth.is_none());
                m.value = value;
                n > 0
            }
            EntityType::AttributeEntity(a) => match replace_plain(a.get_value()) {
                Some(v) => {
                    a.set_value(&v);
                    true
                }
                None => false,
            },
            EntityType::AttributeDefinition(a) => replace_plain(&a.default_value)
                .map(|v| a.default_value = v)
                .is_some(),
            EntityType::Dimension(d) => {
                let text = d.base().text.clone();
                replace_plain(&text)
                    .map(|v| d.base_mut().text = v)
                    .is_some()
            }
            _ => false,
        };
        if !changed {
            return None;
        }
        let entity = after;
        self.apply_property_op(i, "SPELL", &[handle], |app, h| {
            if let Some(e) = app.tabs[i]
                .scene
                .session.document
                .entities_mut()
                .find(|e| e.common().handle == h)
            {
                *e = entity.clone();
            }
        });
        Some((handle, before))
    }

    pub(in crate::app) fn update_spell(&mut self, message: SpellMsg) -> Task<Message> {
        let i = self.active_tab;
        let Some(state) = self.spell.as_mut() else {
            return Task::none();
        };
        match message {
            SpellMsg::Scope(scope) => {
                state.scope = scope;
                state.running = false;
                state.current = None;
                state.status.clear();
            }
            SpellMsg::SelectObjects => {
                self.active_modal = None;
                return self.start_count_command(i, Box::new(SpellSelectCommand));
            }
            SpellMsg::Start => {
                let Some(state) = self.spell.as_ref() else {
                    return Task::none();
                };
                let targets = self.spell_targets(i, state);
                let Some(state) = self.spell.as_mut() else {
                    return Task::none();
                };
                state.targets = targets;
                state.cursor = (0, 0);
                state.ignored.clear();
                state.undo.clear();
                state.running = true;
                state.status.clear();
                self.spell_advance(i);
            }
            SpellMsg::Replacement(v) => {
                state.list_keys.active = false;
                state.replacement = v;
            }
            SpellMsg::Suggestion(v) => {
                state.list_keys.active = true;
                state.replacement = v;
            }
            SpellMsg::ListScrolled(view) => state.list_keys.view = Some(view),
            SpellMsg::Change | SpellMsg::ChangeAll => self.replace_found_word(matches!(message, SpellMsg::ChangeAll)),
            SpellMsg::Ignore => self.spell_advance(i),
            SpellMsg::IgnoreAll => {
                if let Some(found) = &state.current {
                    state.ignored.push(found.word.clone());
                }
                self.spell_advance(i);
            }
            SpellMsg::AddWord => {
                if let Some(found) = &state.current {
                    if !state
                        .custom
                        .iter()
                        .any(|w| w.eq_ignore_ascii_case(&found.word))
                    {
                        state.custom.push(found.word.clone());
                    }
                    self.prefs.spell.custom = state.custom.clone();
                    self.save_config();
                }
                self.spell_advance(i);
            }
            SpellMsg::Undo => {
                let Some((entries, cursor)) = state.undo.pop() else {
                    return Task::none();
                };
                let handles: Vec<Handle> = entries.iter().map(|(h, _)| *h).collect();
                let mut entries = entries.into_iter();
                self.apply_property_op(i, "SPELL", &handles, |app, h| {
                    let Some((_, old)) = entries.next() else {
                        return;
                    };
                    if let Some(e) = app.tabs[i]
                        .scene
                        .session.document
                        .entities_mut()
                        .find(|e| e.common().handle == h)
                    {
                        *e = old;
                    }
                });
                let Some(state) = self.spell.as_mut() else {
                    return Task::none();
                };
                state.cursor = cursor;
                state.running = true;
                state.status.clear();
                self.spell_advance(i);
            }
            SpellMsg::Language(name) => {
                if let Some((tag, _)) = state.languages.iter().find(|(_, n)| *n == name) {
                    state.language = tag.clone();
                    self.prefs.spell.language = tag.clone();
                    self.save_config();
                }
            }
            SpellMsg::ToggleSettings => state.show_settings = !state.show_settings,
            SpellMsg::Setting(setting, on) => {
                state.options.set(setting, on);
                self.prefs.spell.options = state.options;
                self.save_config();
            }
            SpellMsg::RemoveWord(word) => {
                state.custom.retain(|w| *w != word);
                self.prefs.spell.custom = state.custom.clone();
                self.save_config();
            }
            SpellMsg::Help => {
                self.command_line.push_info(&crate::tr!("spell", "help"));
            }
        }
        Task::none()
    }

    /// Changes the word found, or every occurrence of it with `all`.
    fn replace_found_word(&mut self, all: bool) {
        let i = self.active_tab;
        let Some(state) = self.spell.as_ref() else {
            return;
        };
        let Some(found) = state.current.clone() else {
            return;
        };
        let replacement = state.replacement.clone();
        let cursor = (state.cursor.0, found.start);
        let targets = if all {
            state.targets.clone()
        } else {
            vec![found.handle]
        };
        // Which occurrence of the word in its text this one is.
        let nth = TextMatcher::new(found.word.clone(), true, true, false)
            .find_all_in(&found.text)
            .iter()
            .position(|&(s, _)| s == found.start);
        let mut undo = Vec::new();
        for h in targets {
            let nth = if all { None } else { nth };
            if let Some(entry) = self.spell_replace_in(i, h, &found.word, &replacement, nth)
            {
                undo.push(entry);
            }
        }
        let Some(state) = self.spell.as_mut() else {
            return;
        };
        if !undo.is_empty() {
            state.undo.push((undo, cursor));
        }
        // Go on after the replaced word.
        state.cursor = (cursor.0, cursor.1 + replacement.len());
        if all {
            state.ignored.push(replacement);
        }
        self.spell_advance(i);
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["SPELL"] });

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 340,
    dispatch: |app, cmd, i| app.dispatch_spell(cmd, i),
});

// Not on Windows: its spell checker must not be made in a test's own thread
// (see `OpenCADStudio::new_for_test`).
#[cfg(all(test, not(target_os = "windows")))]
mod tests {
    use super::DICTIONARIES_READ;
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::command_line::CommandLineMsg;

    /// Every key checks the whole text. Each word read the dictionary again,
    /// so a few lines of text took seconds per letter.
    #[test]
    fn typing_in_the_text_editor_reads_the_dictionary_once() {
        for language in ["", "nl-NL", "en-US"] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            crate::app::mtext_editor::prefs::update_prefs(|prefs| prefs.spell_check = true);
            app.prefs.spell.language = language.into();
            app.open_mtext_editor(glam::DVec3::ZERO, None, "The street is protected ", 2.5, None);
            let before = DICTIONARIES_READ.with(std::cell::Cell::get);
            for letter in "since 2010".chars() {
                let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(letter.into())));
            }
            let read = DICTIONARIES_READ.with(std::cell::Cell::get) - before;
            assert!(read <= 1, "{language:?}: read {read} times");
        }
    }
}
