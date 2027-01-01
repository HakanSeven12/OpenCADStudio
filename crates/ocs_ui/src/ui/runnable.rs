//! Whether a command line or macro starts something: the one check the menu
//! bar, its search, the Quick Access Toolbar and the right-click menus grey
//! their entries by.
//!
//! Besides OCS's own commands and the user's, it knows what only the
//! application does: the application hands over its own check once
//! ([`publish_app`]) and the names plugins and LISP files register as they
//! come and go ([`publish_registered`], [`register`], [`unregister`]).

use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::{Cell, RefCell};
use std::sync::{OnceLock, PoisonError, RwLock};

use super::cui::xml;

/// The application's check of a line: its commands, a ribbon command, a
/// point modifier.
static APP: OnceLock<fn(&str) -> bool> = OnceLock::new();

thread_local! {
    /// The names plugins and LISP files registered, in capitals.
    static REGISTERED: RefCell<FxHashSet<String>> = RefCell::new(FxHashSet::default());
    /// Grows when the registered names change.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

/// Make `runs` the application's check of a line.
pub fn publish_app(runs: fn(&str) -> bool) {
    let _ = APP.set(runs);
}

/// Make `names` the names plugins and LISP files registered.
pub fn publish_registered(names: &[String]) {
    let names: FxHashSet<String> = names.iter().map(|n| n.to_uppercase()).collect();
    if REGISTERED.with_borrow(|now| *now != names) {
        REGISTERED.set(names);
        changed();
    }
}

/// One more registered name.
pub fn register(name: &str) {
    if REGISTERED.with_borrow_mut(|now| now.insert(name.to_uppercase())) {
        changed();
    }
}

/// A registered name less.
pub fn unregister(name: &str) {
    if REGISTERED.with_borrow_mut(|now| now.remove(&name.to_uppercase())) {
        changed();
    }
}

fn changed() {
    GENERATION.set(GENERATION.get() + 1);
}

/// A number that changes with the registered names, for what keeps the
/// answers of [`runs`].
pub fn generation() -> u64 {
    GENERATION.get()
}

/// Whether the command line or macro `line` starts something: a LISP
/// expression, a command of OCS or one of its aliases, a command of the
/// user's, or one a plugin or LISP file registered.
pub fn runs(line: &str) -> bool {
    runs_within(line, 4) || super::command_table::is_loaded(line)
}

/// Whether `line` starts something by itself: [`runs`] without what is only
/// known from a ribbon tab, which may be the id of a list there.
pub fn is_command(line: &str) -> bool {
    runs_within(line, 4)
}

/// [`runs`], looking through at most `depth` commands of the user's or a
/// loaded file that run one another.
fn runs_within(line: &str, depth: u8) -> bool {
    runs_always(line)
        || xml::macro_command(line).is_some_and(|row| {
            let row = row.trim_start_matches(['\'', '_', '.']);
            // The command alone: its answers can follow it.
            let verb = row.split(' ').next().unwrap_or_default();
            user_command_runs(verb, depth)
                || REGISTERED.with_borrow(|names| {
                    !names.is_empty() && (names.contains(verb) || names.contains(row))
                })
        })
}

/// The part of [`runs`] that no plugin, LISP file or user command changes: a
/// LISP expression or a command of OCS. Each line is worked out once, since
/// every button of the ribbon and the menus asks whenever they are built.
fn runs_always(line: &str) -> bool {
    static KNOWN: RwLock<Option<FxHashMap<Box<str>, bool>>> = RwLock::new(None);
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    if let Some(&runs) = known.as_ref().and_then(|known| known.get(line)) {
        return runs;
    }
    drop(known);
    let app = APP.get();
    let runs =
        is_lisp(line) || super::menu_bar::built_in(line) || app.is_some_and(|runs| runs(line));
    // Without the application's check the answer is not the last word.
    if app.is_some() {
        let mut known = KNOWN.write().unwrap_or_else(PoisonError::into_inner);
        let known = known.get_or_insert_default();
        // Typed lines can come here too: stay bounded.
        if known.len() >= 16_384 {
            known.clear();
        }
        known.insert(line.into(), runs);
    }
    runs
}

/// Whether `name` is a command of the user's or a loaded file that starts
/// something: a file of another program names commands OCS lacks.
fn user_command_runs(name: &str, depth: u8) -> bool {
    let Some(sequence) = super::user_commands::sequence(name) else {
        return false;
    };
    let first = super::user_commands::sequence_rows(&sequence)
        .into_iter()
        .find(|row| !row.is_empty())
        .unwrap_or_default();
    // Anything but a command name (a point, DIESEL) is left to run.
    let word = xml::without_cancels(&first).trim_start_matches(['\'', '_', '.', '-']);
    !word.starts_with(|c: char| c.is_ascii_alphabetic())
        || depth > 0 && runs_within(&first, depth - 1)
}

/// Whether the first entry of `line` is a LISP expression.
fn is_lisp(line: &str) -> bool {
    let line = xml::wrapped_macro(line).unwrap_or(line);
    let text = xml::without_cancels(line).trim_start();
    let text = text.strip_prefix('*').unwrap_or(text);
    xml::without_cancels(text)
        .trim_start_matches([';', ' '])
        .starts_with('(')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lisp_and_registered_names_run() {
        for line in [
            "(alert \"hi\")",
            "^C^C(load \"C:/a.lsp\");MYCMD",
            " (princ)",
        ] {
            assert!(runs(line), "{line}");
        }
        assert!(runs("^C^C_LINE"));
        assert!(!runs("^C^CMYLISP") && !runs("NOSUCHCOMMAND") && !runs(""));
        let before = generation();
        register("MyLisp");
        assert!(runs("^C^CMYLISP") && runs("mylisp 3") && runs("_mylisp"));
        assert_ne!(generation(), before);
        unregister("MYLISP");
        assert!(!runs("MYLISP"));
        publish_registered(&["OTHER".into()]);
        assert!(runs("OTHER"));
        publish_registered(&[]);
        assert!(!runs("OTHER"));
    }

    /// A name a loaded file gives a command runs only when the command does.
    #[test]
    fn a_named_command_runs_when_its_macro_does() {
        use crate::ui::user_commands::{publish, UserCommand};
        let named = |name: &str, sequence: &str| UserCommand {
            name: name.into(),
            sequence: sequence.into(),
            ..UserCommand::default()
        };
        publish(&[
            named("MYWHEEL", "NOSUCHWHEEL 5"),
            named("MYLINE", "LINE\n0,0"),
            named("MYLOOP", "MYLOOP"),
        ]);
        assert!(!runs("'_mywheel") && !runs("MYLOOP"));
        assert!(runs("^C^C_MYLINE"));
        publish(&[]);
    }
}
