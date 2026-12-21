//! Shared `iced_aw::MenuBar` plumbing for status-bar menus.

use iced::{Background, Border, Color, Element, Length, Shadow, Theme};
use iced_aw::menu::{DrawPath, Item, Menu, MenuBar};

use crate::ui::message::Message;

/// One row in a status-bar menu.
pub struct Entry<'a> {
    content: Element<'a, Message>,
    close_on_click: bool,
}

impl<'a> Entry<'a> {
    /// Keep the menu open after this row is clicked.
    pub fn stay(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
            close_on_click: false,
        }
    }

    /// Close the menu after this row is clicked.
    pub fn close(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
            close_on_click: true,
        }
    }

    /// A one-pixel line between groups of rows.
    pub fn divider() -> Self {
        Self::stay(
            iced::widget::container(iced::widget::Space::new().height(1))
                .style(|theme: &Theme| iced::widget::container::Style {
                    background: Some(Background::Color(theme.palette().background.weak.color)),
                    ..Default::default()
                })
                .width(Length::Fill)
                .padding([0, 4]),
        )
    }
}

/// Attach a menu to `root`. Each status-bar menu uses one root so the existing
/// wrapping layout can still move pills independently between rows.
pub fn menu_bar<'a>(
    root: impl Into<Element<'a, Message>>,
    entries: Vec<Entry<'a>>,
    width: f32,
) -> Element<'a, Message> {
    let items = entries
        .into_iter()
        .map(|entry| {
            // Every row answers for the cursor over it, even one that does
            // nothing. A disabled button reports no interaction at all, and the
            // menu is an overlay: when the overlay reports none, the cursor is
            // decided by what lies beneath, which over the drawing is the
            // canvas hiding it for the crosshair. Hovering a greyed-out option
            // therefore made the pointer vanish. `mouse_area` only fills in
            // where the content stays silent, so an enabled row keeps its own
            // pointer. (#684)
            let content =
                iced::widget::mouse_area(entry.content).interaction(iced::mouse::Interaction::Idle);
            Item::new(content).close_on_click(entry.close_on_click)
        })
        .collect();
    let menu = Menu::new(items)
        .width(Length::Fixed(width))
        // The rows stay inside the border, so it draws over a lit row.
        .padding(crate::ui::style::kit_metrics::line())
        .spacing(0)
        .offset(1.0)
        .close_on_background_click(true);

    MenuBar::new(vec![Item::with_menu(root, menu)])
        // The cursor may leave the menu by this much before it closes. At zero
        // the safe area was the menu's own rectangle, and these menus hang off
        // a pill barely wider than its icon: reaching for a row's text meant
        // moving up and across at once, and the diagonal left the rectangle
        // between the pill and the menu. One row of the bar the menu belongs to
        // is enough room for that diagonal, in every direction. (#682)
        .safe_bounds_margin(super::ROW_HEIGHT)
        .close_on_background_click_global(true)
        .draw_path(DrawPath::Backdrop)
        // The kit menu's frame, shadow and hover.
        .style(|theme: &Theme, _| {
            let frame = crate::ui::kit::menu::frame_style(theme);
            iced_aw::style::menu_bar::Style {
                bar_background: Background::Color(Color::TRANSPARENT),
                bar_border: Border::default(),
                bar_shadow: Shadow::default(),
                menu_background: frame
                    .background
                    .unwrap_or(Background::Color(crate::ui::style::chrome::surface(theme))),
                menu_border: frame.border,
                menu_shadow: frame.shadow,
                path: Background::Color(crate::ui::style::chrome::hover(theme)),
                path_border: Border::default(),
            }
        })
        .into()
}
