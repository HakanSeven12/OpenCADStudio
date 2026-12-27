//! The windows of the title blocks: the wizard that designs one (TITLEBLOCK),
//! the one that puts it on a sheet (TITLEBLOCKPLACE) and the one that keeps
//! the sheets up to date (TITLEBLOCKMANAGE).
//!
//! They hold what was typed and say what to do as a request;
//! `app::commands::title_block` writes it to the drawing.

use std::path::PathBuf;

use glam::DVec2;
use iced::widget::{checkbox, row, text, text_input};
use iced::{Element, Fill, Length, Theme};
use ocs_model::title_block::block::{same, same_block, Logo};
use ocs_model::title_block::change::{Change, Join, Values};
use ocs_model::title_block::layout::{layout, Layout};
use ocs_model::title_block::Design;

use crate::scene::title_block::TitleSheet;
use crate::ui::message::Message;
use crate::ui::style::panel_look as pl;
use crate::{t, tf};

pub mod place;
pub mod preview;
pub mod sheets;
pub mod wizard;
pub mod wizard_view;

/// A title block of the drawing or of the library.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub name: String,
    pub design: Design,
    pub logo: Option<Logo>,
    /// Someone changed the block without the wizard.
    pub by_hand: bool,
}

/// What the windows need to know of the drawing and of the library.
#[derive(Clone, Debug, Default)]
pub struct Drawing {
    pub blocks: Vec<Block>,
    pub sheets: Vec<TitleSheet>,
    /// The title blocks in the model or in other blocks.
    pub loose: Vec<TitleSheet>,
    /// All names a new block cannot have.
    pub block_names: Vec<String>,
    /// The layouts with their pages in millimetres.
    pub layouts: Vec<(String, Option<DVec2>)>,
    pub properties: Vec<(String, String)>,
    pub text_styles: Vec<String>,
    pub inches: bool,
    pub library: Option<PathBuf>,
    /// The names of the drawings in the library folder.
    pub files: Vec<String>,
}

impl Drawing {
    pub fn block(&self, name: &str) -> Option<&Block> {
        self.blocks
            .iter()
            .find(|block| same_block(&block.name, name))
    }

    /// Whether a new block cannot have the name `name`.
    pub fn is_taken(&self, name: &str) -> bool {
        self.block_names.iter().any(|own| same_block(own, name))
    }

    /// Where block `name` is used, and the values there.
    pub fn uses(&self, name: &str) -> Vec<(String, Values)> {
        let all = self.sheets.iter().chain(&self.loose);
        all.filter(|sheet| same_block(&sheet.block, name))
            .map(|sheet| (sheet.layout.clone(), sheet.values.clone()))
            .collect()
    }

    pub fn property(&self, name: &str) -> &str {
        self.properties
            .iter()
            .find(|(own, _)| same(own, name))
            .map_or("", |(_, value)| value)
    }

    /// The parts of the design of block `name`.
    pub fn parts(&self, name: &str) -> Option<Layout> {
        layout(&self.block(name)?.design).ok()
    }

    pub fn has_file(&self, name: &str) -> bool {
        self.files.iter().any(|file| same(file, name))
    }

    /// `base`, or `base 2` and so on when `taken` has it.
    pub fn free_name(base: &str, taken: &[String]) -> String {
        std::iter::once(base.to_string())
            .chain((2..).map(|n| format!("{base} {n}")))
            .find(|name| {
                !taken
                    .iter()
                    .any(|own| same(own, name) || same_block(own, name))
            })
            .unwrap_or_default()
    }
}

impl Drawing {
    /// The values to choose from when sheets had their own, with the one
    /// chosen in `typed`.
    fn chosen(
        &self,
        change: &Change,
        sheets: &[(String, Values)],
        typed: &[(String, String)],
    ) -> Vec<(Join, Option<String>)> {
        let joins = change.joins(sheets, |name| self.property(name));
        joins
            .into_iter()
            .map(|join| {
                let chosen = match &join.values[..] {
                    [] => Some(String::new()),
                    [only] => Some(only.clone()),
                    values => typed
                        .iter()
                        .find(|(own, value)| *own == join.property && values.contains(value))
                        .map(|(_, value)| value.clone()),
                };
                (join, chosen)
            })
            .collect()
    }
}

/// The values that go with `change`, as "Sheet: name: value".
fn lost_lines(change: &Change, sheets: &[(String, Values)]) -> Vec<String> {
    change
        .loses(sheets)
        .into_iter()
        .map(|(sheet, prompt, value)| format!("{sheet}: {prompt}: {value}"))
        .collect()
}

/// The properties to write for `joins`, or which one is not chosen.
fn shared_values(joins: Vec<(Join, Option<String>)>) -> Result<Vec<(String, String)>, String> {
    let mut shared = Vec::new();
    for (join, chosen) in joins {
        let Some(value) = chosen else {
            return Err(
                tf!("Choose the value of \"{}\" for all sheets.", join.prompt).into_owned(),
            );
        };
        if !value.is_empty() {
            shared.push((join.property, value));
        }
    }
    Ok(shared)
}

/// The controls that ask what happens to the values on the sheets.
fn value_questions<'a>(
    joins: Vec<(Join, Option<String>)>,
    losses: Vec<String>,
    accepted: bool,
    join: fn(String, String) -> Message,
    accept: fn(bool) -> Message,
) -> Vec<Element<'a, Message>> {
    let mut parts = Vec::new();
    for (own, chosen) in joins.into_iter().filter(|(own, _)| own.values.len() > 1) {
        let property = own.property.clone();
        let options = own.values.iter().map(|own| (own.clone(), own.clone()));
        parts.push(field(
            tf!("{} for all sheets", own.prompt),
            list(options.collect(), chosen, move |value| {
                join(property.clone(), value)
            }),
        ));
    }
    if !losses.is_empty() {
        let title = text(t!("These values have no cell any more:"));
        parts.push(title.size(12).style(danger).into());
        parts.extend(
            losses
                .into_iter()
                .map(|loss| text(loss).size(11).style(muted).into()),
        );
        parts.push(check(t!("Remove them"), accepted, Some(accept)));
    }
    parts
}

/// Why `name` cannot be the name of a block and of a file.
pub fn name_problem(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return Some(t!("Enter a name.").into_owned());
    }
    // Windows has devices of these names, with any extension.
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(stem.strip_prefix("COM").or(stem.strip_prefix("LPT")),
            Some(n) if n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    let bad = !ocs_model::entities::names::valid_block_name(name)
        || name.chars().count() > 120
        || name.starts_with('.')
        || name.ends_with('.')
        || device;
    bad.then(|| t!("This name cannot be used. Use letters, digits, spaces, - and _.").into_owned())
}

pub(super) fn muted(_: &Theme) -> text::Style {
    text::Style {
        color: Some(pl::MUTED()),
    }
}

pub(super) fn danger(_: &Theme) -> text::Style {
    text::Style {
        color: Some(pl::DANGER()),
    }
}

pub(super) fn field<'a>(
    label: impl Into<String>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        text(label.into()).size(11).style(muted).width(120),
        control.into()
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

pub(super) fn input<'a>(
    value: &str,
    on: impl Fn(String) -> Message + 'a,
) -> text_input::TextInput<'a, Message> {
    text_input("", value)
        .on_input(on)
        .size(12)
        .padding([3, 6])
        .style(pl::input_style)
}

pub(super) fn list<'a, T: Clone + PartialEq + 'a>(
    options: Vec<(T, String)>,
    picked: Option<T>,
    send: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    let picked = picked.and_then(|picked| options.iter().find(|(own, _)| *own == picked).cloned());
    crate::ui::dropdown_list::pick_list(picked, options, |(_, name): &(T, String)| name.clone())
        .on_select(move |(own, _)| send(own))
        .text_size(12)
        .padding([5, 8])
        .width(Fill)
        .style(pl::choice_style)
        .menu_style(pl::choice_menu)
        .into()
}

pub(super) fn check<'a>(
    label: impl Into<String>,
    on: bool,
    send: Option<impl Fn(bool) -> Message + 'a>,
) -> Element<'a, Message> {
    checkbox(on)
        .label(label.into())
        .on_toggle_maybe(send)
        .size(15)
        .text_size(12)
        .style(pl::checkbox_style)
        .width(Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_works_for_a_block_and_for_a_file_on_every_system() {
        for name in ["Title A1", "Büro-Rahmen_2", "COMPANY", "v1.2"] {
            assert_eq!(name_problem(name), None, "{name}");
        }
        for name in [
            "", "  ", "a/b", "a:b", "con", "LPT1.x", ".hidden", "end.", "a*",
        ] {
            assert!(name_problem(name).is_some(), "{name}");
        }
    }

    #[test]
    fn a_free_name_counts_up() {
        let taken = ["title".to_string(), "Title 2".to_string()];
        assert_eq!(Drawing::free_name("Title", &taken), "Title 3");
        assert_eq!(Drawing::free_name("Other", &taken), "Other");
    }
}
