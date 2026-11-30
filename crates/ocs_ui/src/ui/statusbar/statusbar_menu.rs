//! Status-bar customization and layout-list menu entries.

use iced::Element;

use crate::ui::message::Message;
use crate::t;
use crate::ui::statusbar::status_menu::Entry;
use crate::ui::statusbar::statusbar_config::{StatusBarConfig, StatusPill};
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::StatusBarMsg;

pub fn customization_entries(config: &StatusBarConfig) -> Vec<Entry<'static>> {
    StatusPill::ALL
        .iter()
        .map(|&pill| {
            Entry::stay(menu_row(
                t!(pill.label()),
                config.is_visible(pill),
                Message::StatusBar(StatusBarMsg::ToggleStatusPill(pill)),
            ))
        })
        .collect()
}

pub fn layout_entries<'a>(layouts: &[String], current: &str) -> Vec<Entry<'a>> {
    layouts
        .iter()
        .map(|name| Entry::close(layout_row(name.clone(), name == current)))
        .collect()
}

/// A layout, the current one marked: a kit menu item.
fn layout_row<'a>(name: String, is_current: bool) -> Element<'a, Message> {
    crate::ui::kit::menu::entry(
        crate::ui::kit::menu::Item::new(name.clone(), Message::Layout(LayoutMsg::Switch(name)))
            .mark(crate::ui::kit::menu::Mark::Radio(is_current)),
    )
}

/// A status pill shown or hidden: a kit menu item with its check.
fn menu_row(
    label: std::borrow::Cow<'static, str>,
    checked: bool,
    msg: Message,
) -> Element<'static, Message> {
    crate::ui::kit::menu::entry(
        crate::ui::kit::menu::Item::new(label, msg)
            .mark(crate::ui::kit::menu::Mark::Check(checked)),
    )
}
