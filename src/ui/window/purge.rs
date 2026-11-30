//! Purge dialog: what PURGE can remove, by kind, to pick from.

use crate::ui::message::Message;
use crate::ui::style::form::hdivider;
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text};
use iced::{Element, Fill};


#[derive(Debug, Clone)]
pub enum PurgeMsg {
    /// Tick or untick one item: kind, index.
    Item(usize, usize),
    /// Tick or untick every item of a kind.
    Kind(usize),
    Nested(bool),
    PurgeChecked,
    PurgeAll,
}

pub(crate) struct State {
    /// Per kind, in `purge_pass` order: name, ticked.
    pub items: [Vec<(String, bool)>; KINDS],
    pub nested: bool,
}

/// A kind's name, in the dialog and in PURGE's report.
pub(crate) fn kind_label(index: usize) -> String {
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
pub(crate) const ORDER: [usize; KINDS] = [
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

pub(crate) fn view(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let mut list = column![].spacing(4);
    let mut any = false;
    for kind in ORDER {
        let items = &state.items[kind];
        if items.is_empty() {
            continue;
        }
        any = true;
        let all = items.iter().all(|(_, ticked)| *ticked);
        list = list.push(
            checkbox(all)
                .label(format!("{} ({})", kind_label(kind), items.len()))
                .text_size(12)
                .on_toggle(move |_| Message::Purge(PurgeMsg::Kind(kind))),
        );
        for (index, (name, ticked)) in items.iter().enumerate() {
            list = list.push(
                row![
                    Space::new().width(22),
                    checkbox(*ticked)
                        .label(name.clone())
                        .text_size(11)
                        .on_toggle(move |_| Message::Purge(PurgeMsg::Item(kind, index))),
                ]
                .align_y(iced::Center),
            );
        }
    }
    let body: Element<'_, Message> = if any {
        container(scrollable(list).height(Fill))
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
    let checked = state.items.iter().flatten().any(|(_, ticked)| *ticked);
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
pub(crate) const KINDS: usize = 13;

pub(crate) const LAYERS: usize = 0;

pub(crate) const TEXT_STYLES: usize = 1;

pub(crate) const LINETYPES: usize = 2;

pub(crate) const BLOCKS: usize = 3;

pub(crate) const DIM_STYLES: usize = 4;

pub(crate) const MLEADER_STYLES: usize = 5;

pub(crate) const TABLE_STYLES: usize = 6;

pub(crate) const MLINE_STYLES: usize = 7;

pub(crate) const GROUPS: usize = 8;

pub(crate) const MATERIALS: usize = 9;

/// Registered applications (APPID records) no extended data names.
pub(crate) const REGAPPS: usize = 10;

/// Entities, not definitions: named `TYPE HANDLE` (`LINE 2A`).
pub(crate) const ZERO_LENGTH: usize = 11;

pub(crate) const EMPTY_TEXT: usize = 12;
