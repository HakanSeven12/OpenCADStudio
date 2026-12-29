//! The toolbars' right-click menu: the palettes, the
//! toolbars (a submenu per customization group, a tick at each shown),
//! the toolbar size, the workspaces, the menu bar and status bar, Clean
//! Screen and Customize…; and the widget that opens it.

use iced::{Element, Length, Point, Size};

use super::{Msg, ToolbarLayout};
use crate::ui::cui::{ButtonSize, CuiFile};
use crate::ui::kit::menu::{Item, Mark};
use crate::ui::message::Message;

/// A customization group's name and its toolbars: alias and title.
pub type Group = (String, Vec<(String, String)>);

/// The toolbar groups of this menu and of the menu bar's Toolbars submenu:
/// the shipped and user toolbars first, then one per loaded partial file;
/// each with its listable toolbars (alias, title as in the file), in file
/// order.
pub fn groups(cui: &CuiFile, partials: &[String]) -> Vec<Group> {
    let mut out: Vec<Group> = vec![(cui.group.clone(), Vec::new())];
    for group in partials {
        out.push((group.clone(), Vec::new()));
    }
    for toolbar in &cui.toolbars {
        let index = toolbar
            .alias
            .split_once(':')
            .and_then(|(group, _)| {
                partials
                    .iter()
                    .position(|p| p.eq_ignore_ascii_case(group))
                    .map(|k| k + 1)
            })
            .unwrap_or(0);
        out[index]
            .1
            .push((toolbar.alias.clone(), toolbar.title.clone()));
    }
    out.retain(|(_, toolbars)| !toolbars.is_empty());
    out
}

/// What the menu shows besides the toolbars, read from the app.
#[derive(Clone, Debug, Default)]
pub struct MenuState {
    /// The palettes: title, id and whether it is open.
    pub panels: Vec<(String, crate::ui::dock::PanelId, bool)>,
    /// The workspaces: name and shown title, and the current one's name.
    pub workspaces: Vec<crate::ui::cui::SwitchItem>,
    pub workspace: String,
    pub menu_bar: bool,
    pub status_bar: bool,
    pub size: ButtonSize,
    pub lockui: i16,
}

/// The first word of a toolbar's title: toolbars that share it are
/// bundled under it.
fn first_word(title: &str) -> String {
    title
        .split(|c: char| c.is_whitespace() || c == '(')
        .find(|w| !w.is_empty())
        .unwrap_or(title)
        .to_string()
}

/// Toolbars (alias, title), A to Z by their shown titles; those whose
/// titles start with the same word in a bundle of that word, also A to Z.
/// `leaf` makes a toolbar's row, `bundle` a word's submenu of rows.
pub fn bundle<T>(
    list: Vec<(String, String)>,
    leaf: &dyn Fn(String, String) -> T,
    bundle: &dyn Fn(String, Vec<T>) -> T,
) -> Vec<T> {
    let mut list: Vec<(String, String)> = list
        .into_iter()
        .map(|(alias, title)| (alias, super::button::title(&title)))
        .collect();
    list.sort_by_key(|(_, title)| title.to_lowercase());
    let mut bundles: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for (alias, title) in list {
        let word = first_word(&title);
        match bundles
            .iter_mut()
            .find(|(w, _)| w.eq_ignore_ascii_case(&word))
        {
            Some((_, tools)) => tools.push((alias, title)),
            None => bundles.push((word, vec![(alias, title)])),
        }
    }
    let mut out: Vec<(String, T)> = bundles
        .into_iter()
        .map(|(word, mut tools)| {
            if tools.len() == 1 {
                let (alias, title) = tools.remove(0);
                (title.to_lowercase(), leaf(alias, title))
            } else {
                let rows = tools.into_iter().map(|(a, t)| leaf(a, t)).collect();
                (word.to_lowercase(), bundle(word, rows))
            }
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, row)| row).collect()
}

/// [`bundle`] as menu items.
fn bundled(list: Vec<(String, String)>, toggle: &dyn Fn(String, String) -> Item) -> Vec<Item> {
    bundle(list, toggle, &|word, rows| {
        Item::submenu(word, Message::Noop, rows)
    })
}

/// The menu's items, on `toolbar` (`None`: an empty band); `open` holds the
/// open submenus level by level (from the menu's own rows), and
/// no list is longer than fits below its top (the rest goes under More)
/// when the menu opens at `at` in a window `area` big.
pub fn items(
    groups: Vec<Group>,
    layout: &ToolbarLayout,
    state: &MenuState,
    toolbar: Option<String>,
    open: &[usize],
    at: Point,
    area: Size,
) -> Vec<Item> {
    let msg = |m: Msg| Message::Toolbars(m);
    // Opened and shown by `wire` below.
    let submenu = |label: String, rows: Vec<Item>| Item::submenu(label, Message::Noop, rows);
    let panels = state
        .panels
        .iter()
        .map(|(title, id, open)| {
            Item::new(title.clone(), msg(Msg::TogglePanel(*id))).mark(Mark::Check(*open))
        })
        .collect();
    // The toolbars: a submenu of each customization group's.
    let toggle = |alias: String, title: String| {
        let shown = layout.is_shown(&alias);
        Item::new(title, msg(Msg::ToggleShown(alias))).mark(Mark::Check(shown))
    };
    let mut toolbars: Vec<Item> = groups
        .into_iter()
        .map(|(name, list)| Item::submenu(name, Message::Noop, bundled(list, &toggle)))
        .collect();
    toolbars.push(Item::Separator);
    // Lock toolbars: a submenu like the others (a heading drew grey, as
    // if it could not be used), its entries ticked when locked.
    let on = |bit: i16| state.lockui > 0 && state.lockui & bit != 0;
    toolbars.push(Item::submenu(
        crate::tr!("toolbar", "menu-lock"),
        Message::Noop,
        vec![
            Item::new(
                crate::tr!("toolbar", "lock-docked"),
                msg(Msg::ToggleLock(1)),
            )
            .mark(Mark::Check(on(1))),
            Item::new(
                crate::tr!("toolbar", "lock-floating"),
                msg(Msg::ToggleLock(4)),
            )
            .mark(Mark::Check(on(4))),
        ],
    ));
    toolbars.push(Item::new(
        crate::tr!("toolbar", "menu-reset"),
        msg(Msg::Reset),
    ));
    let sizes = [
        (ButtonSize::Small, crate::tr!("toolbar", "size-small")),
        (ButtonSize::Large, crate::tr!("toolbar", "size-large")),
        (
            ButtonSize::ExtraLarge,
            crate::tr!("toolbar", "size-extra-large"),
        ),
    ]
    .into_iter()
    .map(|(choice, label)| {
        Item::new(label, msg(Msg::SetButtonSize(choice))).mark(Mark::Radio(choice == state.size))
    })
    .collect();
    let workspaces = state
        .workspaces
        .iter()
        .map(|item| {
            if item.is_separator() {
                return Item::Separator;
            }
            let row = Item::new(item.title.clone(), msg(Msg::Workspace(item.name.clone()))).mark(
                Mark::Radio(item.name.eq_ignore_ascii_case(&state.workspace)),
            );
            if item.description.is_empty() {
                row
            } else {
                row.tip(item.description.clone())
            }
        })
        .collect();
    // The lock shows as ticks in Lock toolbars, not as an icon here.
    let toolbars_row = submenu(crate::tr!("toolbar", "menu-toolbars"), toolbars);
    let items = vec![
        submenu(crate::tr!("toolbar", "menu-panels"), panels),
        toolbars_row,
        submenu(crate::tr!("toolbar", "menu-size"), sizes),
        submenu(crate::tr!("toolbar", "menu-workspaces"), workspaces),
        Item::Separator,
        Item::new(
            crate::tr!("toolbar", "menu-menu-bar"),
            msg(Msg::ToggleMenuBar),
        )
        .mark(Mark::Check(state.menu_bar)),
        Item::new(
            crate::tr!("toolbar", "menu-status-bar"),
            msg(Msg::ToggleStatusBar),
        )
        .mark(Mark::Check(state.status_bar)),
        Item::Separator,
        Item::new(
            crate::tr!("toolbar", "menu-clean-screen"),
            msg(Msg::Run("CLEANSCREEN".into())),
        ),
        Item::new(
            crate::tr!("toolbar", "menu-customize"),
            msg(Msg::Customize(toolbar)),
        ),
    ];
    use crate::ui::kit::menu as kit;
    let more = crate::tr!("toolbar", "menu-more");
    let mut items = kit::with_more(items, kit::rows_within(area.height), &more);
    let room = area.height - top_in(&items, at, area);
    kit::fit_submenus(&mut items, room, &more);
    crate::ui::kit::menu::wire(&mut items, open, &|level, row| {
        msg(Msg::MenuAt(level, Some(row)))
    });
    items
}

/// Where a menu of `items` opened at `at` starts, moved up to end within
/// `area`.
fn top_in(items: &[Item], at: Point, area: Size) -> f32 {
    at.y.min((area.height - crate::ui::kit::menu::height(items)).max(0.0))
}

/// The menu at `at` in a window `area` big, over a layer that closes it.
pub fn popup<'a>(items: Vec<Item>, at: Point, area: Size) -> Element<'a, Message> {
    use iced::widget::{container, mouse_area, stack, Space};
    let close = Message::Toolbars(Msg::MenuClose);
    let width = crate::ui::kit::menu::width(&items);
    let flyout = crate::ui::kit::menu::flyout_width(&items);
    // The submenus open to the right; near the right edge the whole menu
    // moves in.
    let x = at.x.min((area.width - width - flyout).max(0.0));
    let y = top_in(&items, at, area);
    let catcher = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(close.clone())
        .on_right_press(close);
    let room = area.height - y;
    // Coming onto another row closes the submenu open from its level,
    // not the menu.
    let closes = (0..=crate::ui::kit::menu::depth(&items))
        .map(|level| Message::Toolbars(Msg::MenuAt(level, None)))
        .collect();
    let menu = container(crate::ui::kit::menu::with_submenus_nested(
        items, closes, room,
    ))
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(iced::Padding::ZERO.top(y).left(x));
    stack![catcher, menu].into()
}

/// `child`, which opens the toolbars' menu where it is right-clicked, on
/// `toolbar` (`None`: an empty band).
pub fn menu_on_right_press<'a>(
    toolbar: Option<String>,
    child: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    crate::ui::kit::right_press(child, move |at| {
        Message::Toolbars(Msg::MenuOpen(toolbar.clone(), at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::style::kit_metrics as km;

    /// Coming onto a row of the menu closes an open submenu, never the
    /// menu itself (it did, once the pointer left the toolbars).
    #[test]
    fn hovering_a_row_keeps_the_menu_open() {
        let items = vec![
            Item::new("Lock", Message::Noop),
            Item::new("Customize", Message::Noop),
        ];
        let mut ui = iced_test::simulator::Simulator::with_size(
            iced::Settings::default(),
            (400.0, 300.0),
            popup(items, Point::new(20.0, 20.0), Size::new(400.0, 300.0)),
        );
        let row = Point::new(
            60.0,
            20.0 + km::MENU_PAD_Y + km::LINE + 1.5 * km::MENU_ITEM_H,
        );
        ui.point_at(row);
        ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
            position: row,
        })]);
        let sent: Vec<Message> = ui.into_messages().collect();
        assert!(sent
            .iter()
            .any(|m| matches!(m, Message::Toolbars(Msg::MenuAt(0, None)))));
        assert!(!sent
            .iter()
            .any(|m| matches!(m, Message::Toolbars(Msg::MenuClose))));
    }
}
