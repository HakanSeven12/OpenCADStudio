//! Status-bar customization and layout-list menu entries.

use crate::ui::message::Message;
use crate::t;
use crate::ui::statusbar::status_menu::Entry;
use crate::ui::statusbar::statusbar_config::{StatusBarConfig, StatusPill};
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::StatusBarMsg;

/// The pill show/hide rows and the menu's width. The width is measured from
/// the labels, so a long one (or a long translation) stays inside the frame
/// (#5526). When the rows are taller than `max_height` they scroll inside one
/// entry with a scrollbar, so a high UI scale on a small screen still reaches
/// every row (#5529).
pub fn customization_entries(
    config: &StatusBarConfig,
    max_height: f32,
) -> (Vec<Entry<'static>>, f32) {
    use crate::ui::kit::menu::{Item, Mark};
    let items: Vec<Item> = StatusPill::ALL
        .iter()
        .map(|&pill| {
            Item::new(
                t!(pill.label()),
                Message::StatusBar(StatusBarMsg::ToggleStatusPill(pill)),
            )
            .mark(Mark::Check(config.is_visible(pill)))
        })
        .collect();
    let width = crate::ui::kit::menu::width(&items);
    fit(items, width, max_height, Entry::stay)
}

/// The Workspace Switching gear's menu: the workspaces, the current one
/// marked; Save Current As…, Workspace Settings…, Customize…; and whether
/// the bar shows the workspace's name.
pub fn workspace_entries<'a>(
    workspaces: &[crate::ui::cui::SwitchItem],
    current: &str,
    label_shown: bool,
) -> Vec<Entry<'a>> {
    use crate::ui::kit::menu::{entry, Item, Mark};
    let mut out: Vec<Entry<'a>> = workspaces
        .iter()
        .map(|ws| {
            if ws.is_separator() {
                return Entry::stay(entry(Item::Separator));
            }
            let row = Item::new(
                ws.title.clone(),
                Message::MenuCommand(format!("WSCURRENT {}", ws.name)),
            )
            .mark(Mark::Radio(ws.name.eq_ignore_ascii_case(current)));
            let row = if ws.description.is_empty() {
                row
            } else {
                row.tip(ws.description.clone())
            };
            Entry::close(entry(row))
        })
        .collect();
    out.push(Entry::stay(entry(Item::Separator)));
    for (label, command) in crate::ui::ribbon::workspace_actions() {
        out.push(Entry::close(entry(Item::new(
            format!("{label}\u{2026}"),
            Message::MenuCommand(command.to_string()),
        ))));
    }
    out.push(Entry::stay(entry(Item::Separator)));
    out.push(Entry::stay(entry(
        Item::new(
            crate::tr!("toolbar", "workspace-show-label"),
            Message::StatusBar(StatusBarMsg::ToggleWorkspaceLabel),
        )
        .mark(Mark::Check(label_shown)),
    )));
    out
}

/// `items` as menu rows `width` wide, each made an entry by `entry`; past
/// `max_height` they scroll inside one entry with a scrollbar, which keeps
/// the menu open (a press on the scrollbar must not close it).
fn fit(
    items: Vec<crate::ui::kit::menu::Item>,
    width: f32,
    max_height: f32,
    entry: fn(iced::Element<'static, Message>) -> Entry<'static>,
) -> (Vec<Entry<'static>>, f32) {
    use crate::ui::style::kit_metrics as km;
    let max_height = max_height.max(6.0 * km::MENU_ITEM_H);
    if items.len() as f32 * km::MENU_ITEM_H <= max_height {
        let rows = items
            .into_iter()
            .map(|it| entry(crate::ui::kit::menu::entry(it)))
            .collect();
        return (rows, width);
    }
    let rows = iced::widget::column(items.into_iter().map(crate::ui::kit::menu::entry))
        .width(iced::Length::Fill);
    let list = iced::widget::scrollable(rows)
        .direction(iced::widget::scrollable::Direction::Vertical(
            iced::widget::scrollable::Scrollbar::new()
                .width(km::SCROLLBAR_W)
                .scroller_width(km::SCROLL_THUMB_W)
                .margin(0)
                .spacing(0),
        ))
        .width(iced::Length::Fill)
        .height(iced::Length::Fixed(max_height))
        .style(crate::ui::kit::scroll_style);
    (vec![Entry::stay(list)], width + km::SCROLLBAR_W)
}

pub fn layout_entries(
    layouts: &[String],
    current: &str,
    max_height: f32,
) -> (Vec<Entry<'static>>, f32) {
    let items: Vec<crate::ui::kit::menu::Item> = layouts
        .iter()
        .map(|name| layout_item(name.clone(), name == current))
        .collect();
    let width = crate::ui::kit::menu::width(&items).max(200.0);
    fit(items, width, max_height, Entry::close)
}

/// A layout, the current one marked: a kit menu item.
fn layout_item(name: String, is_current: bool) -> crate::ui::kit::menu::Item {
    crate::ui::kit::menu::Item::new(name.clone(), Message::Layout(LayoutMsg::Switch(name)))
        .mark(crate::ui::kit::menu::Mark::Radio(is_current))
}
