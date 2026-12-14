//! DESIGN CENTER: browse the named content of an open or saved drawing
//! and add the picked items to the current drawing.

use crate::ui::message::Message;
use crate::ui::style::form::hdivider;
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Element, Fill, Length, Theme};

/// The kinds of named content, as the Rename service names them.
pub const KINDS: &[&str] = &[
    "BLOCK",
    "DIMSTYLE",
    "LAYER",
    "LAYOUT",
    "LINETYPE",
    "MLEADERSTYLE",
    "STYLE",
];

#[derive(Debug, Clone)]
pub enum DesignCenterMsg {
    Source(usize),
    Kind(usize),
    Toggle(String),
    SelectAll,
    Browse,
    Picked(Result<std::path::PathBuf, String>),
    Loaded(u64, std::path::PathBuf, Result<Box<document::Document>, String>),
    Add,
}

/// A drawing the content comes from.
pub enum Source {
    /// An open drawing, by its tab id.
    Tab(u64),
    /// A drawing read from disk.
    File(Box<document::Document>),
}

pub struct State {
    pub sources: Vec<(String, Source)>,
    pub source: usize,
    pub kind: usize,
    pub items: Vec<String>,
    pub picked: std::collections::BTreeSet<String>,
    pub pending_load: u64,
}

fn kind_label(kind: &str) -> String {
    match kind {
        "BLOCK" => crate::tr!("rename-dialog", "blocks"),
        "DIMSTYLE" => crate::tr!("rename-dialog", "dimension-styles"),
        "LAYER" => crate::tr!("rename-dialog", "layers"),
        "LAYOUT" => crate::tr!("layout", "layouts"),
        "LINETYPE" => crate::tr!("rename-dialog", "linetypes"),
        "MLEADERSTYLE" => crate::tr!("design-center", "multileader-styles"),
        _ => crate::tr!("rename-dialog", "text-styles"),
    }
}

fn list_item_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status| {
        if selected {
            button::primary(theme, status)
        } else {
            button::subtle(theme, status)
        }
    }
}

fn list<'a>(rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    container(scrollable(column(rows).spacing(2)).height(Fill))
        .style(container::bordered_box)
        .padding(2)
        .height(Fill)
        .into()
}

/// The Design Center pallet: drawings, named-object kinds and items stacked
/// top to bottom, with Browse / Select All / Add under them.
pub fn view(state: &State, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'_, Message> {
    let row_button =
        |label: String, selected: bool, msg: DesignCenterMsg| -> Element<'_, Message> {
            button(text(label).size(12))
                .on_press(Message::DesignCenter(msg))
                .style(list_item_style(selected))
                .padding([4, 8])
                .width(Fill)
                .into()
        };
    let sources = state
        .sources
        .iter()
        .enumerate()
        .map(|(index, (label, _))| {
            row_button(
                label.clone(),
                index == state.source,
                DesignCenterMsg::Source(index),
            )
        })
        .collect();
    let kinds = KINDS
        .iter()
        .enumerate()
        .map(|(index, kind)| {
            row_button(
                kind_label(kind),
                index == state.kind,
                DesignCenterMsg::Kind(index),
            )
        })
        .collect();
    let items = state
        .items
        .iter()
        .map(|name| {
            row_button(
                name.clone(),
                state.picked.contains(name),
                DesignCenterMsg::Toggle(name.clone()),
            )
        })
        .collect();
    let section = |label: String, rows, portion| {
        column![text(label).size(12), list(rows)]
            .spacing(4)
            .height(Length::FillPortion(portion))
    };
    let lists = column![
        section(crate::tr!("design-center", "drawings"), sources, 2),
        section(crate::tr!("rename-dialog", "named-objects"), kinds, 2),
        section(crate::tr!("rename-dialog", "items"), items, 3),
    ]
    .spacing(8)
    .height(Fill);

    let send = |msg| Message::DesignCenter(msg);
    let buttons = row![
        button(text(crate::tr!("design-center", "browse")).size(12))
            .padding([4, 8])
            .on_press(send(DesignCenterMsg::Browse)),
        button(text(crate::tr!("design-center", "select-all")).size(12))
            .padding([4, 8])
            .on_press_maybe((!state.items.is_empty()).then_some(send(DesignCenterMsg::SelectAll))),
        Space::new().width(Fill),
        button(text(crate::tr!("design-center", "add")).size(12))
            .padding([4, 8])
            .on_press_maybe((!state.picked.is_empty()).then_some(send(DesignCenterMsg::Add)))
            .style(button::primary),
    ]
    .spacing(6);

    let title_bar = crate::ui::dock::title_bar(
        crate::ui::dock::PanelId::DesignCenter,
        crate::tr!("design-center", "title"),
        chrome,
    );
    let body = container(column![lists, hdivider(Fill), buttons].spacing(8))
        .padding(8)
        .height(Fill);
    crate::ui::kit::palette(title_bar, body, width)
}
