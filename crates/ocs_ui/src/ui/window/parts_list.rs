//! The Edit Parts List window (PARTSLISTEDIT): the order, numbers and names
//! of a viewport's parts, and which of them its table and balloons show.
//! `app::commands::parts_list` keeps what is set here with the viewport.

use document::Handle;
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input, Space};
use iced::{Element, Fill};

use crate::t;
use crate::ui::message::Message;
use crate::ui::modal::ModalSizing;
use crate::ui::style::form;
use crate::ui::style::panel_look as pl;

#[derive(Debug, Clone)]
pub enum PartsListMsg {
    Select(usize),
    Show(usize, bool),
    Item(usize, String),
    Name(usize, String),
    /// Moves the selected row up or down.
    MoveUp,
    MoveDown,
    /// Puts the rows in the order of their item numbers.
    SortByItem,
    SortByName,
    /// Numbers the rows shown 1, 2, 3… from the top.
    Renumber,
    ShowAll,
    /// Takes everything set here back.
    Reset,
    Apply,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The part: its block.
    pub block: Handle,
    /// The block's name, which an empty name stands for.
    pub block_name: String,
    pub item: String,
    pub name: String,
    pub quantity: usize,
    pub shown: bool,
}

pub struct State {
    pub rows: Vec<Row>,
    /// The parts as they were before anything was set.
    original: Vec<Row>,
    selected: Option<usize>,
}

/// Item numbers in counting order: 2 before 10, 10 before 10A.
fn item_key(item: &str) -> (u64, String) {
    let item = item.trim();
    let digits = item.len() - item.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    (item[..digits].parse().unwrap_or(u64::MAX), item[digits..].to_lowercase())
}

impl State {
    pub fn new(rows: Vec<Row>, original: Vec<Row>) -> Self {
        Self { rows, original, selected: None }
    }

    /// Carries out what only changes the rows.
    pub fn edit(&mut self, message: PartsListMsg) {
        match message {
            PartsListMsg::Select(k) => self.selected = Some(k),
            PartsListMsg::Show(k, shown) => {
                self.selected = Some(k);
                if let Some(row) = self.rows.get_mut(k) {
                    row.shown = shown;
                }
            }
            PartsListMsg::Item(k, item) => {
                self.selected = Some(k);
                if let Some(row) = self.rows.get_mut(k) {
                    row.item = item;
                }
            }
            PartsListMsg::Name(k, name) => {
                self.selected = Some(k);
                if let Some(row) = self.rows.get_mut(k) {
                    row.name = name;
                }
            }
            PartsListMsg::MoveUp => self.shift(|k| k.checked_sub(1)),
            PartsListMsg::MoveDown => self.shift(|k| k.checked_add(1)),
            PartsListMsg::SortByItem => self.sort(|row| item_key(&row.item)),
            PartsListMsg::SortByName => self.sort(|row| {
                let name = if row.name.trim().is_empty() { &row.block_name } else { &row.name };
                name.trim().to_lowercase()
            }),
            PartsListMsg::Renumber => {
                for (k, row) in self.rows.iter_mut().filter(|row| row.shown).enumerate() {
                    row.item = (k + 1).to_string();
                }
            }
            PartsListMsg::ShowAll => self.rows.iter_mut().for_each(|row| row.shown = true),
            PartsListMsg::Reset => {
                self.rows = self.original.clone();
                self.selected = None;
            }
            PartsListMsg::Apply => {}
        }
    }

    fn shift(&mut self, to: impl Fn(usize) -> Option<usize>) {
        let Some(k) = self.selected.filter(|k| *k < self.rows.len()) else {
            return;
        };
        if let Some(to) = to(k).filter(|to| *to < self.rows.len()) {
            self.rows.swap(k, to);
            self.selected = Some(to);
        }
    }

    fn sort<K: Ord>(&mut self, key: impl Fn(&Row) -> K) {
        let selected = self.selected.and_then(|k| self.rows.get(k)).map(|row| row.block);
        self.rows.sort_by_key(key);
        self.selected = selected.and_then(|block| self.rows.iter().position(|row| row.block == block));
    }
}

fn msg(message: PartsListMsg) -> Message {
    Message::PartsList(message)
}

const SHOW: f32 = 56.0;
const ITEM: f32 = 60.0;
const QUANTITY: f32 = 80.0;

pub fn view(state: &State, sizing: ModalSizing) -> Element<'_, Message> {
    let head = row![
        text(t!("Show")).size(11).width(SHOW),
        text(t!("Item")).size(11).width(ITEM),
        text(t!("Part")).size(11).width(Fill),
        text(t!("Quantity")).size(11).width(QUANTITY),
    ]
    .spacing(8)
    .padding([2, 6]);
    let rows = state.rows.iter().enumerate().map(|(k, part)| {
        let cells = row![
            container(
                checkbox(part.shown)
                    .on_toggle(move |shown| msg(PartsListMsg::Show(k, shown)))
                    .size(14)
                    .style(pl::checkbox_style)
            )
            .width(SHOW),
            text_input("", &part.item)
                .on_input(move |item| msg(PartsListMsg::Item(k, item)))
                .size(12)
                .padding([3, 6])
                .style(pl::input_style)
                .width(ITEM),
            text_input(&part.block_name, &part.name)
                .on_input(move |name| msg(PartsListMsg::Name(k, name)))
                .size(12)
                .padding([3, 6])
                .style(pl::input_style)
                .width(Fill),
            text(part.quantity.to_string()).size(12).width(QUANTITY),
        ]
        .spacing(8)
        .align_y(iced::Center);
        let selected = state.selected == Some(k);
        button(cells)
            .on_press(msg(PartsListMsg::Select(k)))
            .padding([2, 6])
            .width(Fill)
            .style(move |_, status| pl::row_style(selected, status))
            .into()
    });
    let list = scrollable(column(rows).spacing(1)).spacing(6).height(sizing.height);

    let up = state.selected.is_some_and(|k| k > 0);
    let down = state.selected.is_some_and(|k| k + 1 < state.rows.len());
    let tools = column![
        pl::secondary_button(t!("Move Up"), up.then(|| msg(PartsListMsg::MoveUp))),
        pl::secondary_button(t!("Move Down"), down.then(|| msg(PartsListMsg::MoveDown))),
        pl::secondary_button(t!("Sort by Item"), Some(msg(PartsListMsg::SortByItem))),
        pl::secondary_button(t!("Sort by Name"), Some(msg(PartsListMsg::SortByName))),
        pl::secondary_button(t!("Renumber"), Some(msg(PartsListMsg::Renumber))),
        pl::secondary_button(t!("Show All"), Some(msg(PartsListMsg::ShowAll))),
        pl::secondary_button(t!("Reset"), Some(msg(PartsListMsg::Reset))),
    ]
    .spacing(6);
    let actions = row![
        Space::new().width(Fill),
        pl::primary_button(t!("OK"), form::on_enter_maybe(Some(msg(PartsListMsg::Apply)))),
        pl::secondary_button(t!("Cancel"), Some(Message::CloseModal)),
    ]
    .spacing(8);
    container(
        column![row![column![head, list].spacing(4).width(Fill), tools].spacing(12), actions]
            .spacing(12)
            .padding([16, 20]),
    )
    .width(sizing.width)
    .height(sizing.height)
    .style(pl::window)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        [("1", "Base"), ("2", "Nut"), ("10", "Arm")]
            .iter()
            .enumerate()
            .map(|(k, (item, name))| Row {
                block: Handle::new(k as u64 + 1),
                block_name: (*name).to_string(),
                item: (*item).to_string(),
                name: String::new(),
                quantity: 1,
                shown: true,
            })
            .collect()
    }

    fn items(state: &State) -> Vec<(&str, &str)> {
        state.rows.iter().map(|row| (row.item.as_str(), row.block_name.as_str())).collect()
    }

    #[test]
    fn rows_move_sort_and_renumber() {
        let mut state = State::new(rows(), rows());
        state.edit(PartsListMsg::Select(2));
        state.edit(PartsListMsg::MoveUp);
        state.edit(PartsListMsg::MoveUp);
        state.edit(PartsListMsg::MoveUp);
        assert_eq!(items(&state), [("10", "Arm"), ("1", "Base"), ("2", "Nut")]);
        state.edit(PartsListMsg::Show(1, false));
        state.edit(PartsListMsg::Renumber);
        // A part not shown keeps its number.
        assert_eq!(items(&state), [("1", "Arm"), ("1", "Base"), ("2", "Nut")]);
        state.edit(PartsListMsg::Item(0, "10a".into()));
        state.edit(PartsListMsg::Item(1, "10".into()));
        state.edit(PartsListMsg::SortByItem);
        assert_eq!(items(&state), [("2", "Nut"), ("10", "Base"), ("10a", "Arm")]);
        state.edit(PartsListMsg::Name(0, "zinc nut".into()));
        state.edit(PartsListMsg::SortByName);
        assert_eq!(items(&state), [("10a", "Arm"), ("10", "Base"), ("2", "Nut")]);
        state.edit(PartsListMsg::Reset);
        assert_eq!(state.rows, rows());
    }
}
