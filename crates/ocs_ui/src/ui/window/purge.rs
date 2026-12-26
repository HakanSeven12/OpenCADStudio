//! Purge dialog: what PURGE can remove, by kind, to pick from.

use crate::ui::message::Message;
use crate::ui::style::form::hdivider;
use iced::widget::{
    button, checkbox, column, container, keyed_column, responsive, row, scrollable, text, Space,
};
use iced::{Element, Fill};

const ROW_HEIGHT: f32 = 24.0;

/// Clamp a scroll position left over from a longer list after a purge.
/// Include a few extra rows at each edge while the user scrolls.
fn visible_range(count: usize, offset: f32, height: f32) -> std::ops::Range<usize> {
    const OVERSCAN: usize = 3;
    if height <= 0.0 {
        return 0..0;
    }
    let offset = offset.clamp(0.0, (count as f32 * ROW_HEIGHT - height).max(0.0));
    let first = (offset / ROW_HEIGHT).floor() as usize;
    let end = ((offset + height) / ROW_HEIGHT).ceil() as usize;
    first.saturating_sub(OVERSCAN)..count.min(end.saturating_add(OVERSCAN))
}

#[derive(Debug, Clone)]
pub enum PurgeMsg {
    /// Tick or untick one item: kind, index.
    Item(usize, usize),
    /// Tick or untick every item of a kind.
    Kind(usize),
    Scrolled(f32),
    Nested(bool),
    PurgeChecked,
    PurgeAll,
}

pub struct State {
    /// Per kind, in `purge_pass` order: name, ticked.
    pub items: [Vec<(String, bool)>; KINDS],
    pub nested: bool,
    pub offset: f32,
    checked: [usize; KINDS],
}

impl State {
    pub fn new(names: [Vec<String>; KINDS], nested: bool, offset: f32) -> Self {
        Self {
            items: names.map(|list| list.into_iter().map(|name| (name, false)).collect()),
            nested,
            offset,
            checked: [0; KINDS],
        }
    }

    pub fn toggle_item(&mut self, kind: usize, index: usize) {
        if let Some((_, ticked)) = self.items[kind].get_mut(index) {
            *ticked = !*ticked;
            if *ticked {
                self.checked[kind] += 1;
            } else {
                self.checked[kind] -= 1;
            }
        }
    }

    pub fn check_matching(&mut self, kind: usize, matches: impl Fn(&str) -> bool) {
        self.checked[kind] = 0;
        for (name, ticked) in &mut self.items[kind] {
            *ticked = matches(name);
            self.checked[kind] += usize::from(*ticked);
        }
    }

    pub fn toggle_kind(&mut self, kind: usize) {
        let tick = self.checked[kind] != self.items[kind].len();
        self.check_matching(kind, |_| tick);
    }

    fn row_count(&self) -> usize {
        self.items
            .iter()
            .filter(|items| !items.is_empty())
            .map(|items| 1 + items.len())
            .sum()
    }

    /// One heading for each nonempty kind, then its items in display order.
    fn row_at(&self, mut row: usize) -> (usize, Option<usize>) {
        for kind in ORDER {
            let len = self.items[kind].len();
            if len > 0 {
                if row <= len {
                    return (kind, row.checked_sub(1));
                }
                row -= len + 1;
            }
        }
        unreachable!("row outside the purge list")
    }
}

/// A kind's name, in the dialog and in PURGE's report.
pub fn kind_label(index: usize) -> String {
    match index {
        LAYERS => crate::tr!("purge-dialog", "layers"),
        TEXT_STYLES => crate::tr!("purge-dialog", "text-styles"),
        LINETYPES => crate::tr!("purge-dialog", "linetypes"),
        DIM_STYLES => crate::tr!("purge-dialog", "dim-styles"),
        MLEADER_STYLES => crate::tr!("purge-dialog", "mleader-styles"),
        TABLE_STYLES => crate::tr!("purge-dialog", "table-styles"),
        MLINE_STYLES => crate::tr!("purge-dialog", "mline-styles"),
        GROUPS => crate::tr!("purge-dialog", "groups"),
        MATERIALS => crate::tr!("purge-dialog", "materials"),
        REGAPPS => crate::tr!("purge-dialog", "regapps"),
        ZERO_LENGTH => crate::tr!("purge-dialog", "zero-length"),
        EMPTY_TEXT => crate::tr!("purge-dialog", "empty-text"),
        _ => crate::tr!("purge-dialog", "blocks"),
    }
}

/// Blocks first, as removing them frees what only they used.
pub const ORDER: [usize; KINDS] = [
    BLOCKS,
    LAYERS,
    LINETYPES,
    TEXT_STYLES,
    DIM_STYLES,
    MLEADER_STYLES,
    TABLE_STYLES,
    MLINE_STYLES,
    GROUPS,
    MATERIALS,
    REGAPPS,
    ZERO_LENGTH,
    EMPTY_TEXT,
];

pub fn view(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let rows = state.row_count();
    let any = rows > 0;
    let body: Element<'_, Message> = if any {
        let list = responsive(move |size| {
            let shown = visible_range(rows, state.offset, size.height);
            let visible = keyed_column(shown.clone().map(|position| {
                let (kind, index) = state.row_at(position);
                let items = &state.items[kind];
                let line = if let Some(index) = index {
                    let (name, ticked) = &items[index];
                    // A long name must not wrap into the next row.
                    let item = checkbox(*ticked)
                        .label(name.as_str())
                        .text_size(11)
                        .wrapping(text::Wrapping::None)
                        .on_toggle(move |_| Message::Purge(PurgeMsg::Item(kind, index)));
                    row![
                        Space::new().width(22),
                        crate::ui::kit::tooltip(item, name, crate::ui::kit::TipPosition::Bottom)
                    ]
                } else {
                    row![checkbox(state.checked[kind] == items.len())
                        .label(format!("{} ({})", kind_label(kind), items.len()))
                        .text_size(12)
                        .on_toggle(move |_| Message::Purge(PurgeMsg::Kind(kind)))]
                };
                (
                    (kind, index),
                    line.height(ROW_HEIGHT).align_y(iced::Center).into(),
                )
            }));
            // The spacers keep the scrollbar proportional to the whole list.
            scrollable(column![
                Space::new().height(shown.start as f32 * ROW_HEIGHT),
                visible,
                Space::new().height((rows - shown.end) as f32 * ROW_HEIGHT),
            ])
            .on_scroll(|vp| Message::Purge(PurgeMsg::Scrolled(vp.absolute_offset().y)))
            .height(Fill)
            .width(Fill)
        });
        container(list)
            .style(container::bordered_box)
            .padding(8)
            .height(Fill)
            .width(Fill)
            .into()
    } else {
        container(text(crate::tr!("purge-dialog", "nothing")).size(12))
            .padding(8)
            .height(Fill)
            .into()
    };
    let checked = state.checked.iter().any(|&count| count > 0);
    let buttons = row![
        checkbox(state.nested)
            .label(crate::tr!("purge-dialog", "nested"))
            .text_size(12)
            .on_toggle(|nested| Message::Purge(PurgeMsg::Nested(nested))),
        Space::new().width(Fill),
        button(text(crate::tr!("purge-dialog", "purge-checked")).size(12))
            .on_press_maybe(checked.then_some(Message::Purge(PurgeMsg::PurgeChecked))),
        button(text(crate::tr!("purge-dialog", "purge-all")).size(12))
            .on_press_maybe(any.then_some(Message::Purge(PurgeMsg::PurgeAll)))
            .style(button::primary),
        button(text(crate::t!("Close").into_owned()).size(12)).on_press(Message::CloseModal),
    ]
    .spacing(8)
    .align_y(iced::Center);
    container(column![body, hdivider(sizing.width), buttons].spacing(10))
        .padding(16)
        .width(sizing.width)
        .height(sizing.height)
        .into()
}

/// The kinds PURGE removes, in the order `purge_pass` reports them.
pub const KINDS: usize = 13;

pub const LAYERS: usize = 0;

pub const TEXT_STYLES: usize = 1;

pub const LINETYPES: usize = 2;

pub const BLOCKS: usize = 3;

pub const DIM_STYLES: usize = 4;

pub const MLEADER_STYLES: usize = 5;

pub const TABLE_STYLES: usize = 6;

pub const MLINE_STYLES: usize = 7;

pub const GROUPS: usize = 8;

pub const MATERIALS: usize = 9;

/// Registered applications (APPID records) no extended data names.
pub const REGAPPS: usize = 10;

/// Entities, not definitions: named `TYPE HANDLE` (`LINE 2A`).
pub const ZERO_LENGTH: usize = 11;

pub const EMPTY_TEXT: usize = 12;
