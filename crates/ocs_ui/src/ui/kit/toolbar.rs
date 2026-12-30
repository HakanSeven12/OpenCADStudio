//! A palette's toolbar: a row of square icon buttons, and the small
//! buttons a category bar carries.

use super::tooltip::{tooltip, TipPosition};
use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km};
use iced::widget::{button, container, row};
use iced::{Background, Border, Color, Element, Length, Theme};

/// A row of toolbar buttons, 4 px apart, in a palette [`super::band`]. A
/// palette too narrow for them all (long translated captions) wraps the rest
/// onto another row instead of squeezing them (#5314).
pub fn toolbar<'a>(buttons: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    super::band(
        row(buttons)
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center)
            .wrap()
            .vertical_spacing(km::TOOL_GAP),
    )
}

/// The look of a flat square button: nothing until hovered, then
/// `chrome::hover` with a `hover_border`; `active` (a switch that is on)
/// lit like a ribbon button.
pub fn flat_button_style(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status: button::Status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (background, border) = match (active, hovered) {
            (true, _) => (
                Some(chrome::lit(theme)),
                if hovered {
                    chrome::hover_border(theme)
                } else {
                    chrome::lit_border(theme)
                },
            ),
            (false, true) => (Some(chrome::hover(theme)), chrome::hover_border(theme)),
            (false, false) => (None, Color::TRANSPARENT),
        };
        button::Style {
            background: background.map(Background::Color),
            border: Border {
                color: border,
                width: if background.is_some() {
                    km::line()
                } else {
                    0.0
                },
                radius: BUTTON_RADIUS.into(),
            },
            // Lit or hovered, the glyph takes the strong text: the plain
            // text colour is too faint on the hover surface in some light
            // themes (WCAG AA).
            text_color: if matches!(status, button::Status::Disabled) {
                chrome::muted(theme)
            } else if active || hovered {
                chrome::strong(theme)
            } else {
                chrome::text(theme)
            },
            ..Default::default()
        }
    }
}

/// Corner radius of a lit or hovered button.
pub(super) const BUTTON_RADIUS: f32 = 2.0;

/// A toolbar button: `icon` centred in a 22 px square, its tooltip below.
/// `None` for `message` shows it disabled.
pub fn tool_button<'a>(
    icon: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    message: Option<Message>,
    active: bool,
) -> Element<'a, Message> {
    tooltip(tool_square(icon, message, active), tip, TipPosition::Bottom)
}

/// [`tool_button`] beside a field in a table row. Tab passes over it, so it
/// goes from field to field.
pub fn row_tool_button<'a>(
    icon: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    message: Option<Message>,
) -> Element<'a, Message> {
    tooltip(
        tool_square(icon, message, false).focusable(false),
        tip,
        TipPosition::Bottom,
    )
}

fn tool_square<'a>(
    icon: impl Into<Element<'a, Message>>,
    message: Option<Message>,
    active: bool,
) -> button::Button<'a, Message> {
    button(container(icon).center(Length::Fill))
        .on_press_maybe(message)
        .width(Length::Fixed(km::TOOL_H))
        .height(Length::Fixed(km::TOOL_H))
        .padding(0)
        .style(flat_button_style(active))
}

/// A toolbar icon: `art` at the row icon size in the text colour (the
/// button's lit state brightens it to `strong`).
pub fn tool_icon<'a>(art: &'static [u8]) -> Element<'a, Message> {
    crate::ui::icons::tinted(art, km::ROW_ICON, chrome::text)
}

/// A small square button for a category bar (collapse all, expand all, add).
pub fn bar_button<'a>(
    art: &'static [u8],
    tip: impl Into<String>,
    message: Message,
) -> Element<'a, Message> {
    bar_button_maybe(art, tip, Some(message))
}

/// [`bar_button`] that shows disabled, its glyph muted, when `message` is
/// `None`: there is nothing for it to do.
pub fn bar_button_maybe<'a>(
    art: &'static [u8],
    tip: impl Into<String>,
    message: Option<Message>,
) -> Element<'a, Message> {
    let tint = if message.is_some() {
        chrome::text
    } else {
        chrome::muted
    };
    let b =
        button(container(crate::ui::icons::tinted(art, km::BAR_ICON, tint)).center(Length::Fill))
            .on_press_maybe(message)
            .width(Length::Fixed(km::BAR_BUTTON))
            .height(Length::Fixed(km::BAR_BUTTON))
            .padding(0)
            .style(flat_button_style(false));
    tooltip(b, tip, TipPosition::Bottom)
}

/// A text button of a palette (Create Table, Insert, Cancel): 22 px high on
/// `surface_raised`, lit by `hover`; `primary` fills it with the accent.
pub fn text_button<'a>(
    caption: impl Into<String>,
    message: Option<Message>,
    primary: bool,
) -> Element<'a, Message> {
    text_button_of_height(caption.into(), message, primary, km::TOOL_H).into()
}

/// A [`text_button`] at the end of a list row: as high as the row's text
/// line, so the buttons of rows under one another do not touch.
pub fn row_button<'a>(
    caption: impl Into<String>,
    message: Option<Message>,
) -> button::Button<'a, Message> {
    text_button_of_height(caption.into(), message, false, km::ROW_H)
}

/// The flat button at the end of a list row: `icon` in a square easy to hit,
/// nothing around it until the pointer is on it, its tooltip below. Every
/// row has one, so Tab passes over them.
pub fn row_action<'a>(
    icon: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    message: Option<Message>,
) -> Element<'a, Message> {
    let square = button(container(icon).center(Length::Fill))
        .on_press_maybe(message)
        .focusable(false)
        .width(Length::Fixed(km::ROW_ACTION))
        .height(Length::Fixed(km::ROW_ACTION))
        .padding(0)
        .style(flat_button_style(false));
    tooltip(square, tip, TipPosition::Bottom)
}

fn text_button_of_height<'a>(
    caption: String,
    message: Option<Message>,
    primary: bool,
    height: f32,
) -> button::Button<'a, Message> {
    button(
        container(
            iced::widget::text(caption)
                .size(crate::ui::style::text::UI)
                .line_height(crate::ui::style::text::line())
                // One line: the button is one toolbar row tall (#5314).
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_y(Length::Fill),
    )
    .on_press_maybe(message)
    .height(Length::Fixed(height))
    .padding([0.0, km::MENU_PAD_X])
    .style(text_button_style(primary))
}

/// The style of a [`text_button`], for a text button laid out by hand
/// (a plugin panel's button with its own width).
pub fn text_button_style(primary: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let disabled = matches!(status, button::Status::Disabled);
        // A main button takes the accent colour once it works.
        let background = match (primary && !disabled, hovered) {
            (true, false) => chrome::accent(theme),
            (true, true) => chrome::mix(chrome::accent(theme), chrome::strong(theme), 0.15),
            (false, false) => chrome::surface_raised(theme),
            (false, true) => chrome::hover(theme),
        };
        button::Style {
            background: Some(Background::Color(background)),
            text_color: if disabled {
                chrome::muted(theme)
            } else if primary {
                chrome::on_accent(theme)
            } else {
                chrome::text(theme)
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: BUTTON_RADIUS.into(),
            },
            ..Default::default()
        }
    }
}
