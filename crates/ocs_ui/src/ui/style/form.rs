//! Form building blocks shared by the in-canvas dialogs.
//!
//! The Plot dialog grew its own `label : control` rows, field and button
//! styles, and section dividers; every dialog that followed copied them. They
//! live here once so a new dialog reads like the existing ones and a theme
//! tweak lands everywhere.

use crate::ui::message::Message;
use crate::ui::dropdown_list::pick_list;
use crate::ui::style::common::muted_style;
use iced::widget::{button, container, radio, row, text, text_input, Space};
use iced::{Background, Border, Element, Length, Theme};
use std::borrow::Cow;
use std::cell::RefCell;

/// What Enter and Escape do in a dialog, as its buttons say while it is
/// built.
#[derive(Default)]
struct EnterAnswer {
    message: Option<Message>,
    /// A question open in the dialog has the key: no other button takes it.
    asked: bool,
    /// The cancel of a question or short form open in the dialog: Escape
    /// sends it and the dialog stays. `None` closes the dialog.
    escape: Option<Message>,
}

thread_local! {
    /// The answer [`enter_answer`] collects; `None` while a dialog is built
    /// only to be drawn.
    static ENTER_ANSWER: RefCell<Option<EnterAnswer>> = const { RefCell::new(None) };
}

/// The message Enter sends in the dialog that `build` builds: that of its
/// default button. `None` when it has none, or when the button is disabled.
pub fn enter_answer<T>(build: impl FnOnce() -> T) -> Option<Message> {
    ENTER_ANSWER.set(Some(EnterAnswer::default()));
    let _ = build();
    ENTER_ANSWER.take().and_then(|answer| answer.message)
}

/// The message Escape sends in the dialog that `build` builds: the cancel
/// of the question or short form open in it. `None` when there is none, and
/// Escape closes the dialog.
pub fn escape_answer<T>(build: impl FnOnce() -> T) -> Option<Message> {
    ENTER_ANSWER.set(Some(EnterAnswer::default()));
    let _ = build();
    ENTER_ANSWER.take().and_then(|answer| answer.escape)
}

/// Marks the cancel of a question or a short form open inside a dialog:
/// Escape sends it, and closes only the question. The one built last wins,
/// because a card is built after the dialog it covers.
pub fn on_escape_first(cancel: Message) -> Message {
    ENTER_ANSWER.with_borrow_mut(|answer| {
        if let Some(answer) = answer {
            answer.escape = Some(cancel.clone());
        }
    });
    cancel
}

/// Marks the action of a dialog's default button: Enter does the same. A
/// disabled button (`None`) counts too, so that Enter does not reach a button
/// under a question card. The button built last wins, because a card is built
/// after the dialog it covers.
pub fn on_enter_maybe(on_press: Option<Message>) -> Option<Message> {
    ENTER_ANSWER.with_borrow_mut(|answer| {
        if let Some(answer) = answer.as_mut().filter(|answer| !answer.asked) {
            answer.message = on_press.clone();
        }
    });
    on_press
}

/// [`on_enter_maybe`] for a button that is never disabled.
pub fn on_enter(on_press: Message) -> Message {
    on_enter_maybe(Some(on_press.clone()));
    on_press
}

/// [`on_enter`] for a question or a short form open inside a dialog: Enter
/// answers it and not the dialog, whose own buttons can be built after it.
pub fn on_enter_first(on_press: Message) -> Message {
    ENTER_ANSWER.with_borrow_mut(|answer| {
        if let Some(answer) = answer {
            answer.message = Some(on_press.clone());
            answer.asked = true;
        }
    });
    on_press
}

/// Standard dialog footer action button (OK, Cancel, Apply, Close, Help, etc.),
/// matching the Drafting Settings / Options appearance: 12px text, [6, 18] padding,
/// themed primary or secondary style. The primary one is the dialog's default
/// button: Enter presses it (see [`on_enter`]). Use [`dialog_button_styled`]
/// for a highlighted button that Enter must not press.
pub fn dialog_button<'a>(
    label: impl text::IntoFragment<'a>,
    on_press: Message,
    primary: bool,
) -> button::Button<'a, Message> {
    dialog_button_styled(
        label,
        if primary {
            on_enter(on_press)
        } else {
            on_press
        },
        if primary {
            button::primary
        } else {
            button::secondary
        },
    )
}

/// Standard dialog action button with an explicit button style and optional on_press action.
pub fn dialog_button_styled_opt<'a>(
    label: impl text::IntoFragment<'a>,
    on_press: Option<Message>,
    style: fn(&Theme, button::Status) -> button::Style,
) -> button::Button<'a, Message> {
    button(text(label).size(12).wrapping(text::Wrapping::None))
        .on_press_maybe(on_press)
        .padding([6, 18])
        .style(style)
}

/// Standard dialog action button with an explicit button style (primary, secondary, danger, warning, etc.).
pub fn dialog_button_styled<'a>(
    label: impl text::IntoFragment<'a>,
    on_press: Message,
    style: fn(&Theme, button::Status) -> button::Style,
) -> button::Button<'a, Message> {
    dialog_button_styled_opt(label, Some(on_press), style)
}

/// Unified radio button helper ensuring consistent 16px size for exact pixel-grid concentric alignment.
pub fn form_radio<'a, T>(
    label: impl Into<String>,
    value: T,
    selected: Option<T>,
    on_click: impl Fn(T) -> Message + 'a,
) -> radio::Radio<'a, Message>
where
    T: Copy + Eq + 'a,
{
    radio(label, value, selected, on_click)
        .size(16)
        .spacing(6)
        .text_size(11)
}

/// Width of the label column in a `label : control` row.
pub const LABEL_WIDTH: f32 = 92.0;
/// Height of a row in a dialog form (colour picker, gradient editor). The
/// palettes use `kit_metrics::ROW_H`.
pub const ROW_H: f32 = 26.0;

/// [`button_style`] as a plain function, for the main action.
pub fn accent_button(theme: &Theme, status: button::Status) -> button::Style {
    button_style(true)(theme, status)
}

/// [`button_style`] as a plain function, for every other action.
pub fn neutral_button(theme: &Theme, status: button::Status) -> button::Style {
    button_style(false)(theme, status)
}

/// Dialog button: accent (primary action) or neutral.
pub fn button_style(accent: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status| {
        let palette = theme.palette();
        let pair = match (accent, status) {
            (true, button::Status::Hovered | button::Status::Pressed) => palette.primary.strong,
            (false, button::Status::Hovered | button::Status::Pressed) => palette.background.strong,
            (true, _) => palette.primary.base,
            _ => palette.background.weak,
        };
        button::Style {
            background: Some(Background::Color(pair.color)),
            text_color: pair.text,
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 4.0.into(),
            },
            shadow: iced::Shadow::default(),
            snap: false,
            focus_ring: None,
        }
    }
}

/// Text field: base background, neutral border that turns primary on focus.
pub fn field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    field_style_with_radius(theme, status, 3.0)
}

/// [`field_style`] that greys the field out while it takes no input.
pub fn dimmable_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = field_style(theme, status);
    if matches!(status, text_input::Status::Disabled) {
        style.value = style.value.scale_alpha(0.7);
        style.background = Background::Color(theme.palette().background.weak.color);
    }
    style
}

/// A multi-line text editor drawn as the dialog text fields are.
pub fn editor_field_style(
    theme: &Theme,
    status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
    use iced::widget::text_editor::Status;
    let field = field_style(
        theme,
        match status {
            Status::Active => text_input::Status::Active,
            Status::Hovered => text_input::Status::Hovered,
            Status::Focused { is_hovered } => text_input::Status::Focused { is_hovered },
            Status::Disabled => text_input::Status::Disabled,
        },
    );
    iced::widget::text_editor::Style {
        background: field.background,
        border: field.border,
        placeholder: field.placeholder,
        value: field.value,
        selection: field.selection,
    }
}

/// Shared text-field styling with a caller-selected corner radius.
///
/// The default dialog radius is 3px. A small number of compact dialogs use
/// 4px; they can preserve that visual choice without duplicating the palette
/// and focus-border logic.
pub fn field_style_with_radius(
    theme: &Theme,
    status: text_input::Status,
    radius: f32,
) -> text_input::Style {
    let palette = theme.palette();
    let border = match status {
        text_input::Status::Focused { .. } => palette.primary.base.color,
        _ => palette.background.neutral.color,
    };
    text_input::Style {
        background: Background::Color(palette.background.base.color),
        border: Border {
            color: border,
            width: 1.0,
            radius: radius.into(),
        },
        icon: palette.background.base.text,
        placeholder: crate::ui::style::readable::hint_text(theme),
        value: palette.background.base.text,
        selection: palette.primary.base.color.scale_alpha(0.5),
    }
}

/// One-pixel horizontal rule.
pub fn hdivider<'a>(width: Length) -> Element<'a, Message> {
    container(Space::new().width(width).height(1))
        .width(width)
        .height(1)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.neutral.color)),
            ..Default::default()
        })
        .into()
}

/// One-pixel vertical rule.
pub fn vseparator<'a>(height: Length) -> Element<'a, Message> {
    container(Space::new().width(1).height(height))
        .width(1)
        .height(height)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.neutral.color)),
            ..Default::default()
        })
        .into()
}

/// Alias kept for call sites that historically used `vsep`.
/// Same implementation as [`vseparator`].
pub fn vsep<'a>(height: Length) -> Element<'a, Message> {
    vseparator(height)
}

/// Muted section heading.
pub fn section_label<'a>(label: Cow<'static, str>) -> Element<'a, Message> {
    text(label).size(11).style(muted_style).into()
}

fn row_label<'a>(label: Cow<'static, str>) -> Element<'a, Message> {
    text(label)
        .size(11)
        .style(muted_style)
        .width(LABEL_WIDTH)
        .into()
}

/// A `label : dropdown` row.
pub fn labeled_pick_list<'a, T>(
    label: Cow<'static, str>,
    options: Vec<T>,
    selected: Option<T>,
    on_select: impl Fn(T) -> Message + 'a,
    width: Length,
) -> Element<'a, Message>
where
    T: ToString + Clone + PartialEq + 'a,
{
    let list = pick_list(selected, options, |value| value.to_string())
        .on_select(on_select)
        .text_size(12)
        .padding([3, 6])
        .width(width);
    row![row_label(label), list]
        .spacing(8)
        .align_y(iced::Center)
        .into()
}

/// A `label : dropdown` row that renders read-only when `enabled` is false.
pub fn labeled_pick_list_enabled<'a, T>(
    label: Cow<'static, str>,
    options: Vec<T>,
    selected: Option<T>,
    on_select: impl Fn(T) -> Message + 'a,
    width: Length,
    enabled: bool,
) -> Element<'a, Message>
where
    T: ToString + Clone + PartialEq + 'a,
{
    if enabled {
        return labeled_pick_list(label, options, selected, on_select, width);
    }
    row![
        row_label(label),
        crate::ui::read_only::field(
            selected
                .map(|choice| choice.to_string())
                .unwrap_or_default()
                .as_str(),
            12.0,
            width,
        ),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

/// A `label : text field` row.
pub fn labeled_field<'a>(
    label: Cow<'static, str>,
    value: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
    width: impl Into<Length>,
) -> Element<'a, Message> {
    row![
        row_label(label),
        text_input("", value)
            .on_input(on_input)
            .style(field_style)
            .size(12)
            .width(width),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

/// A `label : text field` row whose empty field shows `hint`.
pub fn labeled_field_hint<'a>(
    label: Cow<'static, str>,
    value: &'a str,
    hint: &str,
    on_input: impl Fn(String) -> Message + 'a,
    width: impl Into<Length>,
) -> Element<'a, Message> {
    row![
        row_label(label),
        text_input(hint, value)
            .on_input(on_input)
            .style(field_style)
            .size(12)
            .width(width),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

/// A `label : text field` row that renders read-only when `enabled` is false.
pub fn labeled_field_enabled<'a>(
    label: Cow<'static, str>,
    value: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
    width: f32,
    enabled: bool,
) -> Element<'a, Message> {
    if enabled {
        return labeled_field(label, value, on_input, width);
    }
    row![
        row_label(label),
        crate::ui::read_only::field(value, 12.0, Length::Fixed(width)),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

/// [`labeled_field_enabled`] for a number: the field reads its text as
/// `kind` and, while enabled, shows the check of
/// [`number_checked`](crate::ui::style::panel_look::number_checked).
pub fn labeled_number_field_enabled<'a>(
    label: Cow<'static, str>,
    value: &'a str,
    kind: crate::entities::entry::EntryKind,
    on_input: impl Fn(String) -> Message + 'a,
    width: f32,
    enabled: bool,
) -> Element<'a, Message> {
    if !enabled {
        return labeled_field_enabled(label, value, on_input, width, false);
    }
    let field = text_input("", value)
        .on_input(on_input)
        .size(12)
        .width(width);
    row![
        row_label(label),
        crate::ui::style::panel_look::number_checked(field, value, kind, field_style),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

/// [`labeled_field_compact`] for a number: the field reads its text as
/// `kind` and shows the check of
/// [`number_checked`](crate::ui::style::panel_look::number_checked).
pub fn labeled_number_compact<'a>(
    label: Cow<'static, str>,
    value: &'a str,
    kind: crate::entities::entry::EntryKind,
    on_input: impl Fn(String) -> Message + 'a,
    label_width: f32,
    field_width: f32,
) -> Element<'a, Message> {
    let field = text_input("", value)
        .on_input(on_input)
        .size(12)
        .padding([3, 6])
        .width(field_width);
    row![
        text(label).size(11).style(muted_style).width(label_width),
        crate::ui::style::panel_look::number_checked(field, value, kind, field_style),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// A `label : text field` pair with its own label width, for rows that put
/// several small values side by side.
pub fn labeled_field_compact<'a>(
    label: Cow<'static, str>,
    value: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
    label_width: f32,
    field_width: f32,
) -> Element<'a, Message> {
    row![
        text(label).size(11).style(muted_style).width(label_width),
        text_input("", value)
            .on_input(on_input)
            .style(field_style)
            .size(12)
            .padding([3, 6])
            .width(field_width),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}
