//! DESIGN CENTER: browse the named content of an open or saved drawing
//! and add the picked items to the current drawing.

use crate::ui::list_keys::{ListKeys, ListView};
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
    /// The list of drawings scrolled.
    SourceListScrolled(ListView),
    /// The list of kinds scrolled.
    KindListScrolled(ListView),
    Toggle(String),
    SelectAll,
    Browse,
    Picked(Result<std::path::PathBuf, String>),
    Loaded(u64, std::path::PathBuf, Result<Box<document::Document>, String>),
    /// Take a drawing read from disk off the list. The file stays.
    Remove(std::path::PathBuf),
    /// Take every drawing read from disk off the list.
    RemoveAll,
    /// Give a drawing read from disk another place among these.
    Move(std::path::PathBuf, Move),
    Add,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Top,
    Up,
    Down,
    Bottom,
}

/// A drawing the content comes from.
pub enum Source {
    /// An open drawing, by its tab id.
    Tab(u64),
    /// A drawing read from disk. The list has a file once.
    File(std::path::PathBuf, Box<document::Document>),
}

pub struct State {
    pub sources: Vec<(String, Source)>,
    pub source: usize,
    pub kind: usize,
    pub items: Vec<String>,
    pub picked: std::collections::BTreeSet<String>,
    pub pending_load: u64,
    /// Up and Down in the list of drawings. The keys belong to the list
    /// clicked last, so one of the two at most is active. The items have no
    /// keys: a click there picks or unpicks, and selects no single row.
    pub source_keys: ListKeys,
    /// Up and Down in the list of kinds.
    pub kind_keys: ListKeys,
}

impl State {
    /// Neither list has the arrow keys.
    pub fn release_keys(&mut self) {
        self.source_keys.active = false;
        self.kind_keys.active = false;
    }
}

/// The ids of the lists the arrow keys scroll to the row they reach.
pub fn source_list_id() -> iced::widget::Id {
    iced::widget::Id::new("design-center-drawings")
}

pub fn kind_list_id() -> iced::widget::Id {
    iced::widget::Id::new("design-center-kinds")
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

fn rows_area<'a>(
    rows: Vec<Element<'a, Message>>,
) -> iced::widget::scrollable::Scrollable<'a, Message> {
    scrollable(column(rows).spacing(2)).height(Fill)
}

/// [`rows_area`] for a list with arrow keys.
fn keyed_rows<'a>(
    rows: Vec<Element<'a, Message>>,
    id: iced::widget::Id,
    scrolled: fn(ListView) -> DesignCenterMsg,
) -> iced::widget::scrollable::Scrollable<'a, Message> {
    rows_area(rows).id(id).on_scroll(move |viewport| {
        Message::DesignCenter(scrolled(ListView::from_viewport(viewport)))
    })
}

fn list<'a>(rows: iced::widget::scrollable::Scrollable<'a, Message>) -> Element<'a, Message> {
    container(rows)
        .style(container::bordered_box)
        .padding(2)
        .height(Fill)
        .into()
}

/// The context menu of a drawing read from disk. The open drawings have none:
/// they leave the list when they are closed.
fn file_menu(path: &std::path::Path) -> Element<'static, Message> {
    use crate::ui::kit::menu::Item;
    let item = |label: String, msg| Item::new(label, Message::DesignCenter(msg));
    let to = |label: String, to| item(label, DesignCenterMsg::Move(path.to_path_buf(), to));
    let open = crate::ui::messages::FileOpenMsg::OpenRecent(path.to_path_buf());
    crate::ui::kit::menu::view(vec![
        item(
            crate::tr!("design-center", "reload"),
            DesignCenterMsg::Picked(Ok(path.to_path_buf())),
        ),
        Item::Separator,
        to(crate::tr!("design-center", "move-top"), Move::Top),
        to(crate::t!("Move Up").into_owned(), Move::Up),
        to(crate::t!("Move Down").into_owned(), Move::Down),
        to(crate::tr!("design-center", "move-bottom"), Move::Bottom),
        Item::Separator,
        item(
            crate::tr!("design-center", "remove"),
            DesignCenterMsg::Remove(path.to_path_buf()),
        ),
        item(
            crate::tr!("design-center", "remove-all"),
            DesignCenterMsg::RemoveAll,
        ),
        Item::Separator,
        Item::new(crate::t!("Open File"), Message::FileOpen(open)),
    ])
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
        .map(|(index, (label, source))| {
            let row = row_button(
                label.clone(),
                index == state.source,
                DesignCenterMsg::Source(index),
            );
            match source {
                Source::Tab(_) => row,
                Source::File(path, _) => {
                    iced_aw::ContextMenu::new(row, move || file_menu(path)).into()
                }
            }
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
        section(
            crate::tr!("design-center", "drawings"),
            keyed_rows(
                sources,
                source_list_id(),
                DesignCenterMsg::SourceListScrolled
            ),
            2,
        ),
        section(
            crate::tr!("rename-dialog", "named-objects"),
            keyed_rows(kinds, kind_list_id(), DesignCenterMsg::KindListScrolled),
            2,
        ),
        section(crate::tr!("rename-dialog", "items"), rows_area(items), 3),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// What a right click on the drawing `row` and a click on `entry` of its
    /// menu send. `None` when no menu with this entry opens.
    fn menu_click(row: &str, entry: &str) -> Option<Vec<Message>> {
        let doc = || Box::new(document::Document::default());
        let state = State {
            sources: vec![
                ("open.dwg".into(), Source::Tab(7)),
                ("a.dwg".into(), Source::File("/x/a.dwg".into(), doc())),
                ("b.dwg".into(), Source::File("/x/b.dwg".into(), doc())),
            ],
            source: 0,
            kind: 0,
            items: Vec::new(),
            picked: Default::default(),
            pending_load: 0,
            source_keys: Default::default(),
            kind_keys: Default::default(),
        };
        let chrome = crate::ui::dock::Chrome {
            auto_collapse: false,
            floating: false,
            title_hovered: false,
        };
        let mut ui = iced_test::simulator(view(&state, 300.0, chrome));
        let place = ui.find(row).expect("the row").visible_bounds().expect("in view");
        ui.point_at(place.center());
        ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Right,
        ))]);
        ui.click(entry).ok()?;
        Some(ui.into_messages().collect())
    }

    #[test]
    fn a_drawing_read_from_disk_has_a_menu_and_an_open_one_has_none() {
        let sent = |label: &str| {
            let messages = menu_click("b.dwg", label).expect("the menu");
            messages.into_iter().find_map(|message| match message {
                Message::DesignCenter(msg) => Some(msg),
                _ => None,
            })
        };
        let b = std::path::Path::new("/x/b.dwg");
        let (reload, remove, all) = (
            crate::tr!("design-center", "reload"),
            crate::tr!("design-center", "remove"),
            crate::tr!("design-center", "remove-all"),
        );
        assert!(matches!(sent(&reload), Some(DesignCenterMsg::Picked(Ok(path))) if path == b));
        assert!(matches!(sent(&remove), Some(DesignCenterMsg::Remove(path)) if path == b));
        assert!(matches!(sent(&all), Some(DesignCenterMsg::RemoveAll)));
        for (label, to) in [
            (crate::tr!("design-center", "move-top"), Move::Top),
            (crate::t!("Move Up").into_owned(), Move::Up),
            (crate::t!("Move Down").into_owned(), Move::Down),
            (crate::tr!("design-center", "move-bottom"), Move::Bottom),
        ] {
            let moved = sent(&label);
            assert!(
                matches!(&moved, Some(DesignCenterMsg::Move(path, at)) if path == b && *at == to),
                "{label}"
            );
        }
        let open = menu_click("b.dwg", &crate::t!("Open File")).expect("the menu");
        assert!(open.iter().any(|message| matches!(
            message,
            Message::FileOpen(crate::ui::messages::FileOpenMsg::OpenRecent(path)) if path == b
        )));
        assert!(menu_click("open.dwg", &remove).is_none());
    }
}
