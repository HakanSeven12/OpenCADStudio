//! The one tooltip of the app: the ribbon's (panel colour, 1 px border,
//! 11 px text), used by every palette.

use crate::ui::message::Message;
use crate::ui::style::{kit_metrics as km, text};
use iced::widget::{container, text as label, tooltip as iced_tooltip};
use iced::Element;

/// Where a tooltip opens.
pub use iced::widget::tooltip::Position as TipPosition;

/// How long the pointer rests before a tooltip shows, as on the ribbon.
pub const TIP_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// `content` with `tip` shown beside it at `position`.
pub fn tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    position: TipPosition,
) -> Element<'a, Message> {
    tooltip_gap(content, tip, position, km::TOOL_GAP)
}

/// [`tooltip`] shown only after the pointer rests `delay_ms` on `content`
/// (a toolbar's, so a press held to open a flyout is not covered).
pub fn tooltip_after<'a>(
    content: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    position: TipPosition,
    delay_ms: u64,
) -> Element<'a, Message> {
    build(
        content,
        tip,
        None,
        position,
        km::TOOL_GAP,
        std::time::Duration::from_millis(delay_ms),
    )
}

/// [`tooltip`] `gap` away from its content (the ribbon's tips sit
/// further from their buttons).
pub fn tooltip_gap<'a>(
    content: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    position: TipPosition,
    gap: f32,
) -> Element<'a, Message> {
    build(content, tip, None, position, gap, TIP_DELAY)
}

/// [`tooltip_gap`] with a `picture` under the text.
pub fn tooltip_with<'a>(
    content: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    picture: Option<Element<'a, Message>>,
    position: TipPosition,
    gap: f32,
) -> Element<'a, Message> {
    build(content, tip, picture, position, gap, TIP_DELAY)
}

fn build<'a>(
    content: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    picture: Option<Element<'a, Message>>,
    position: TipPosition,
    gap: f32,
    delay: std::time::Duration,
) -> Element<'a, Message> {
    let words = label(tip.into()).size(text::UI).line_height(text::line());
    let inside: Element<'a, Message> = match picture {
        Some(picture) => iced::widget::column![words, picture]
            .spacing(km::TIP_PAD[1])
            .into(),
        None => words.into(),
    };
    iced_tooltip(content, container(inside).padding(km::TIP_PAD), position)
        .gap(gap)
        .delay(delay)
        .style(tooltip_style)
        .into()
}

/// A tooltip's panel: the panel colour inside a 1 px border.
pub fn tooltip_style(theme: &iced::Theme) -> container::Style {
    use crate::ui::style::chrome;
    container::Style {
        background: Some(iced::Background::Color(chrome::panel(theme))),
        border: iced::Border {
            color: chrome::border(theme),
            width: km::line(),
            radius: super::toolbar::BUTTON_RADIUS.into(),
        },
        text_color: Some(chrome::text(theme)),
        ..Default::default()
    }
}
