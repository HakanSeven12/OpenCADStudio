//! The Edit Parts List window (PARTSLISTEDIT): the order, numbers and names
//! of a viewport's parts, which of them its table and balloons show, and how
//! far the assembly is taken apart.
//! `app::commands::parts_list` keeps what is set here with the viewport.

use document::Handle;
use iced::widget::{button, checkbox, column, container, row, pick_list, scrollable, text, text_input, Space};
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
    /// Lists subassemblies this deep as one item; `None` lists the parts. The
    /// host counts anew for this and the next two.
    Level(Option<usize>),
    /// Takes the selected subassembly apart.
    OpenAssembly,
    /// Puts the subassembly the selected part came from back together.
    CloseAssembly,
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
    /// A subassembly listed as one item.
    pub assembly: bool,
    /// The subassembly taken apart to list it, if any.
    pub inside: Option<Handle>,
    /// Other blocks that are the same part.
    pub same: Vec<Handle>,
}

pub struct State {
    pub rows: Vec<Row>,
    /// Subassemblies this deep are one item.
    pub level: Option<usize>,
    /// How many levels there are.
    pub levels: usize,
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
    pub fn new(rows: Vec<Row>, original: Vec<Row>, level: Option<usize>, levels: usize) -> Self {
        Self { rows, level, levels, original, selected: None }
    }

    pub fn selected(&self) -> Option<&Row> {
        self.rows.get(self.selected?)
    }

    /// Takes the list counted at another level, with the row of `selected`
    /// selected. A part keeps its name and whether it is shown; the numbers
    /// start again, as most of them were of other items.
    pub fn relist(&mut self, original: Vec<Row>, known: &[Row], selected: Option<Handle>) {
        self.rows = original
            .iter()
            .map(|row| match self.rows.iter().chain(known).find(|old| old.block == row.block) {
                Some(old) => Row { name: old.name.clone(), shown: old.shown, ..row.clone() },
                None => row.clone(),
            })
            .collect();
        self.selected = selected.and_then(|block| self.rows.iter().position(|row| row.block == block));
        self.original = original;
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
            PartsListMsg::Apply
            | PartsListMsg::Level(_)
            | PartsListMsg::OpenAssembly
            | PartsListMsg::CloseAssembly => {}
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

/// A choice of the level list.
#[derive(Clone, PartialEq)]
struct Level(Option<usize>);

impl std::fmt::Display for Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(level) => write!(f, "{level}"),
            None => f.write_str(&t!("All")),
        }
    }
}

const SHOW: f32 = 56.0;
const ITEM: f32 = 60.0;
const KIND: f32 = 90.0;
const QUANTITY: f32 = 80.0;

pub fn view(state: &State, sizing: ModalSizing) -> Element<'_, Message> {
    let several = state.levels > 1 || state.rows.iter().any(|row| row.assembly);
    let kind = if several { KIND } else { 0.0 };
    let head = row![
        text(t!("Show")).size(11).width(SHOW),
        text(t!("Item")).size(11).width(ITEM),
        text(t!("Part")).size(11).width(Fill),
        Space::new().width(kind),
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
            text(if part.assembly { t!("Part assembly") } else { "".into() }).size(11).width(kind),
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
    let levels: Vec<Level> = (1..state.levels).map(|level| Level(Some(level))).chain([Level(None)]).collect();
    let level = Level(state.level.filter(|level| *level < state.levels));
    let row_picked = state.selected();
    let open = row_picked.is_some_and(|row| row.assembly);
    let close = row_picked.is_some_and(|row| row.inside.is_some());
    let detail = several.then(|| {
        row![
            text(t!("Detail level:")).size(12),
            pick_list(Some(level), levels, |level: &Level| level.to_string())
                .on_select(|level: Level| msg(PartsListMsg::Level(level.0)))
                .text_size(12)
                .width(90),
            pl::secondary_button(t!("Take Assembly Apart"), open.then(|| msg(PartsListMsg::OpenAssembly))),
            pl::secondary_button(t!("List Assembly as One"), close.then(|| msg(PartsListMsg::CloseAssembly))),
        ]
        .spacing(8)
        .align_y(iced::Center)
    });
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
        column![row![column![detail, head, list].spacing(4).width(Fill), tools].spacing(12), actions]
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
                assembly: false,
                inside: None,
                same: Vec::new(),
            })
            .collect()
    }

    fn items(state: &State) -> Vec<(&str, &str)> {
        state.rows.iter().map(|row| (row.item.as_str(), row.block_name.as_str())).collect()
    }

    #[test]
    fn rows_move_sort_and_renumber() {
        let mut state = State::new(rows(), rows(), None, 1);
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

    /// Another level keeps the names and what is left out, and counts anew.
    #[test]
    fn another_level_keeps_the_names() {
        let mut state = State::new(rows(), rows(), None, 2);
        state.edit(PartsListMsg::Name(1, "Hex nut".into()));
        state.edit(PartsListMsg::Show(2, false));
        state.edit(PartsListMsg::Item(1, "77".into()));
        let mut fewer = rows();
        fewer.remove(0);
        fewer[0].item = "1".into();
        fewer[1].item = "2".into();
        state.relist(fewer, &[], Some(Handle::new(3)));
        assert_eq!(items(&state), [("1", "Nut"), ("2", "Arm")]);
        assert_eq!((state.rows[0].name.as_str(), state.rows[1].shown), ("Hex nut", false));
        assert_eq!(state.selected().map(|row| row.block), Some(Handle::new(3)));
    }
}
