//! Commands the user made: a name, a label, a tooltip and the lines it types.
//!
//! They are kept in the ribbon's layout ([`super::ribbon::RibbonLayout`]);
//! [`publish`] makes them known to everything that shows a command by its
//! name (the ribbon, the toolbars, the command line).

use iced::widget::{container, text};
use iced::{Border, Element, Theme};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

use crate::ui::style::chrome;
use crate::ui::user_icons::{self, Picture};

/// A command of the user's.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub struct UserCommand {
    /// What is typed to run it and what a panel or toolbar holds, uppercase.
    pub name: String,
    /// The text on its buttons; empty for the name.
    pub label: String,
    pub tooltip: String,
    /// What it types, one entry per line (see [`sequence_rows`]).
    pub sequence: String,
    /// Its picture's file in the user icon folder; it is drawn at every
    /// size a button has.
    pub icon: Option<String>,
}

/// A command as the settings have it. Settings from before kept a small and
/// a large picture; the large one is taken, or the small one alone.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Stored {
    name: String,
    label: String,
    tooltip: String,
    sequence: String,
    icon: Option<String>,
    icon_small: Option<String>,
    icon_large: Option<String>,
}

impl From<Stored> for UserCommand {
    fn from(stored: Stored) -> Self {
        UserCommand {
            name: stored.name,
            label: stored.label,
            tooltip: stored.tooltip,
            sequence: stored.sequence,
            icon: stored.icon.or(stored.icon_large).or(stored.icon_small),
        }
    }
}

impl UserCommand {
    /// The text on its buttons.
    pub fn title(&self) -> &str {
        match self.label.trim() {
            "" => &self.name,
            label => label,
        }
    }
}

/// The command `name` (ignoring case) among `commands`.
pub fn find<'a>(commands: &'a [UserCommand], name: &str) -> Option<&'a UserCommand> {
    let name = name.trim();
    commands.iter().find(|c| c.name.eq_ignore_ascii_case(name))
}

/// Whether `name` can be typed as a command: letters, digits, `_` and `-`,
/// starting with a letter or digit and with at least one letter, so it is
/// neither a number nor a name with a prefix (`_LINE`, `-LAYER`).
pub fn valid_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().any(|c| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

/// The entries a sequence types, one by one. A line is an entry, and an
/// empty line is Enter alone. A `;` ends an entry too, so `LINE;0,0;9,0;;`
/// draws a line and ends the command; inside a `"quoted text"` it is a
/// character like any other.
pub fn sequence_rows(sequence: &str) -> Vec<String> {
    let mut rows = Vec::new();
    for line in sequence.lines() {
        let quotes = line.matches('"').count() % 2 == 0;
        let mut quoted = false;
        let mut entry = String::new();
        let mut ended = false;
        for c in line.chars() {
            if c == '"' {
                quoted = quotes && !quoted;
            }
            if c == ';' && !quoted {
                rows.push(std::mem::take(&mut entry).trim().to_string());
                ended = true;
            } else {
                entry.push(c);
            }
        }
        if !ended || !entry.trim().is_empty() {
            rows.push(entry.trim().to_string());
        }
    }
    rows
}

/// The letters shown for a command without a picture: the first letters of
/// the label's first two words, or the first two letters of its only one.
fn letters(label: &str) -> String {
    let mut words = label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let Some(first) = words.next() else {
        return "?".to_string();
    };
    match words.next() {
        Some(second) => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .flat_map(char::to_uppercase)
            .collect(),
        None => first.chars().take(2).collect(),
    }
}

/// A command as it is shown.
struct Shown {
    command: UserCommand,
    /// What stands for its picture where an icon's bytes are asked for; the
    /// address is the key ([`element`]).
    art: &'static [u8],
    letters: String,
    /// Its picture at the sides it is kept at ([`user_icons::Sizes`]).
    picture: Option<user_icons::Sizes>,
}

impl Shown {
    fn new(command: &UserCommand) -> Self {
        Shown {
            // ponytail: leaked, as the ribbon's icons are 'static; under a
            // hundred bytes per new name or picture of a command.
            art: Box::leak(
                format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" id=\"{}\"/>",
                    command.name
                )
                .into_bytes()
                .into_boxed_slice(),
            ),
            letters: String::new(),
            picture: command.icon.as_deref().and_then(user_icons::load_sizes),
            command: command.clone(),
        }
    }

    /// Whether `command` has this one's name and pictures.
    fn looks_like(&self, command: &UserCommand) -> bool {
        self.command.name == command.name
            && self.command.icon == command.icon
    }

    /// The picture for `size`.
    fn picture(&self, size: f32) -> Option<&Picture> {
        Some(self.picture.as_ref()?.for_size(size))
    }
}

thread_local! {
    // The window is drawn and the settings change on one thread.
    static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
    static BY_ART: RefCell<FxHashMap<usize, usize>> = RefCell::new(FxHashMap::default());
}

/// Make `commands` the user's commands.
pub fn publish(commands: &[UserCommand]) {
    SHOWN.with_borrow_mut(|shown| {
        let mut before = std::mem::take(shown);
        for command in commands {
            // Typing in a command's other fields does not read its pictures
            // again.
            let mut entry = match before.iter().position(|s| s.looks_like(command)) {
                Some(index) => before.swap_remove(index),
                None => Shown::new(command),
            };
            entry.letters = letters(command.title());
            entry.command = command.clone();
            shown.push(entry);
        }
        BY_ART.with_borrow_mut(|by_art| {
            by_art.clear();
            by_art.extend(
                shown
                    .iter()
                    .enumerate()
                    .map(|(index, s)| (s.art.as_ptr() as usize, index)),
            );
        });
    });
}

fn with<T>(name: &str, read: impl FnOnce(&Shown) -> T) -> Option<T> {
    let name = name.trim();
    SHOWN.with_borrow(|shown| {
        shown
            .iter()
            .find(|s| s.command.name.eq_ignore_ascii_case(name))
            .map(read)
    })
}

/// The names of the user's commands.
pub fn names() -> Vec<String> {
    SHOWN.with_borrow(|shown| shown.iter().map(|s| s.command.name.clone()).collect())
}

/// Whether `name` is a command of the user's.
pub fn exists(name: &str) -> bool {
    with(name, |_| ()).is_some()
}

/// The text on the buttons of the user's command `name`, and its icon.
pub fn face(name: &str) -> Option<(String, &'static [u8])> {
    with(name, |s| (s.command.title().to_string(), s.art))
}

/// The picture of the user's command `name`, `size` × `size`; `None` when
/// it is not a command of the user's or has no picture.
pub fn picture_of<'a, M: 'a>(name: &str, size: f32) -> Option<Element<'a, M>> {
    with(name, |s| {
        s.picture(size).map(|picture| picture.view(size, 1.0))
    })
    .flatten()
}

/// The tooltip of the user's command `name`, when it has one.
pub fn tooltip(name: &str) -> Option<String> {
    with(name, |s| s.command.tooltip.trim().to_string()).filter(|tip| !tip.is_empty())
}

/// What to draw, `size` × `size`, for an icon's `bytes` that stand for a
/// user's command ([`face`]); `None` for any other icon.
pub fn element<'a, M: 'a>(bytes: &'static [u8], size: f32, opacity: f32) -> Option<Element<'a, M>> {
    let index = BY_ART.with_borrow(|by_art| by_art.get(&(bytes.as_ptr() as usize)).copied())?;
    SHOWN.with_borrow(|shown| {
        let shown = shown.get(index)?;
        Some(match shown.picture(size) {
            Some(picture) => picture.view(size, opacity),
            None => letter_face(shown.letters.clone(), size, opacity),
        })
    })
}

/// `letters` in a frame.
fn letter_face<'a, M: 'a>(letters: String, size: f32, opacity: f32) -> Element<'a, M> {
    container(
        text(letters)
            .size(size * 0.55)
            .wrapping(text::Wrapping::None)
            .style(move |theme: &Theme| text::Style {
                color: Some(chrome::text(theme).scale_alpha(opacity)),
            }),
    )
    .center(size)
    .clip(true)
    .style(move |theme: &Theme| container::Style {
        border: Border {
            color: chrome::text(theme).scale_alpha(0.5 * opacity),
            width: 1.0,
            radius: (size * 0.15).into(),
        },
        ..Default::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sequence_is_read_line_by_line_and_at_semicolons() {
        assert_eq!(
            sequence_rows("LINE\n0,0\n10,0\n\n"),
            ["LINE", "0,0", "10,0", ""]
        );
        assert_eq!(
            sequence_rows("LINE;0,0;10,0;;"),
            ["LINE", "0,0", "10,0", ""]
        );
        assert_eq!(sequence_rows("CIRCLE;\n0,0;5"), ["CIRCLE", "0,0", "5"]);
        assert_eq!(sequence_rows("(lisp \"a;b\")"), ["(lisp \"a;b\")"]);
        // An inch mark is not a quotation.
        assert_eq!(sequence_rows("OFFSET;5\";"), ["OFFSET", "5\""]);
        assert!(sequence_rows("").is_empty());
    }

    #[test]
    fn a_name_is_letters_digits_underscore_and_hyphen() {
        for name in ["WALL", "WALL-2", "2WALL", "MY_TOOL", "ZID"] {
            assert!(valid_name(name), "{name}");
        }
        for name in ["", "12", "_LINE", "-LAYER", "MY TOOL", "A;B", "A:B", "(A)"] {
            assert!(!valid_name(name), "{name}");
        }
    }

    /// Without a file that can be read the letters stand in.
    #[test]
    fn a_missing_picture_falls_back() {
        let png = crate::ui::user_icons::tests::pixels(33, [33, 1, 2, 255], ::image::ImageFormat::Png);
        let kept = user_icons::store(&png).expect("kept");
        let shown = |icon: Option<String>| {
            Shown::new(&UserCommand {
                name: "MARK".into(),
                icon,
                ..Default::default()
            })
            .picture(16.0)
            .is_some()
        };
        assert!(shown(Some(kept)));
        assert!(!shown(Some(format!("{}.png", "0".repeat(32)))));
        assert!(!shown(None));
    }

    /// Settings from when a command had a small and a large picture keep
    /// the large one, or the small one alone; they are written with one.
    #[test]
    fn settings_with_two_pictures_keep_one() {
        let read = |text: &str| serde_json::from_str::<UserCommand>(text).unwrap().icon;
        assert_eq!(read(r#"{"name":"A","icon_small":"s.png","icon_large":"l.png"}"#).as_deref(), Some("l.png"));
        assert_eq!(read(r#"{"name":"A","icon_small":"s.png"}"#).as_deref(), Some("s.png"));
        assert_eq!(read(r#"{"name":"A"}"#), None);
        let command = UserCommand { name: "A".into(), icon: Some("p.svg".into()), ..Default::default() };
        let text = serde_json::to_string(&command).unwrap();
        assert!(!text.contains("icon_small") && !text.contains("icon_large"), "{text}");
        assert_eq!(serde_json::from_str::<UserCommand>(&text).unwrap(), command);
    }

    #[test]
    fn letters_come_from_the_label() {
        assert_eq!(letters("Wall thin"), "WT");
        assert_eq!(letters("Wall"), "Wa");
        assert_eq!(letters("x"), "x");
        assert_eq!(letters("--"), "?");
    }
}
