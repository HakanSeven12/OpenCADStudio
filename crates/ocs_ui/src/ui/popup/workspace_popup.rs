//! Workspace status menu: the workspaces WSCURRENT switches between, and
//! the ways to save and set them up (#4930).

use iced::widget::{button, container, row, text, Space};
use iced::{Background, Element, Fill, Theme};

use crate::t;
use crate::ui::message::Message;
use crate::ui::messages::{ChromeMsg, StatusBarMsg};
use crate::ui::statusbar::status_menu::Entry;

/// What the menu shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceMenu {
    /// The current workspace's name; empty before one is chosen.
    pub current: String,
    /// The built-in workspaces, then the saved ones.
    pub names: Vec<String>,
    /// The button names the current workspace.
    pub show_label: bool,
}

/// The gear button, with the current workspace's name when asked.
pub fn pill(menu: &WorkspaceMenu) -> Element<'static, Message> {
    let mut content = row![crate::ui::icons::themed_secondary(crate::ui::icons::GEAR, 16.0)]
        .spacing(4)
        .align_y(iced::Center);
    if menu.show_label && !menu.current.is_empty() {
        content = content.push(text(t!(menu.current.as_str()).into_owned()).size(12));
    }
    button(content)
        .on_press(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
        .style(button::subtle)
        .padding([4, 8])
        .into()
}

pub fn menu_entries(menu: &WorkspaceMenu) -> Vec<Entry<'static>> {
    let mut entries: Vec<Entry<'static>> = menu
        .names
        .iter()
        .map(|name| {
            Entry::close(check_row(
                t!(name.as_str()).into_owned(),
                *name == menu.current,
                Message::Command(format!("WSCURRENT {name}")),
            ))
        })
        .collect();
    entries.push(Entry::stay(divider()));
    entries.push(Entry::close(link(t!("Save Current As\u{2026}").into_owned(), "WSSAVE")));
    entries.push(Entry::close(link(
        t!("Workspace Settings\u{2026}").into_owned(),
        "INTERFACESETTINGS",
    )));
    entries.push(Entry::close(link(t!("Customize...").into_owned(), "CUI")));
    entries.push(Entry::stay(divider()));
    entries.push(Entry::close(check_row(
        t!("Display Workspace Label").into_owned(),
        menu.show_label,
        Message::StatusBar(StatusBarMsg::ToggleWorkspaceLabel),
    )));
    entries
}

fn check_row(label: String, active: bool, msg: Message) -> Element<'static, Message> {
    let content = row![crate::ui::icons::themed_check_cell(active), text(label).size(11)]
        .spacing(6)
        .align_y(iced::Center);
    button(content)
        .on_press(msg)
        .style(button::subtle)
        .width(Fill)
        .padding([4, 10])
        .into()
}

fn link(label: String, command: &'static str) -> Element<'static, Message> {
    button(text(label).size(11))
        .on_press(Message::Command(command.into()))
        .style(button::subtle)
        .width(Fill)
        .padding([4, 10])
        .into()
}

fn divider() -> Element<'static, Message> {
    container(Space::new().height(1))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            ..Default::default()
        })
        .width(Fill)
        .padding([0, 4])
        .into()
}
