//! The look of the Customize window's small dialogs (Add tool, Tool Image,
//! New shortcut menu, the questions): the window's own, as the Options
//! window's popups have it. Rounded, raised over the window, a title row
//! that moves the dialog, the buttons at the bottom right with the main one
//! last and lit.

use iced::widget::{
    column, container, mouse_area, row, scrollable, text, text_input, Space, TextInput,
};
use iced::{Element, Length};

use crate::ui::message::Message;
use crate::ui::style::panel_look as pl;
use crate::ui::style::text as ui_text;

/// A footer button: its label, and what it sends (greyed without).
pub(super) struct Btn {
    label: String,
    on_press: Option<Message>,
}

/// A footer button.
pub(super) fn btn(label: impl Into<String>, on_press: Message) -> Btn {
    Btn {
        label: label.into(),
        on_press: Some(on_press),
    }
}

/// A footer button, greyed unless `enabled`.
pub(super) fn btn_if(label: impl Into<String>, on_press: Message, enabled: bool) -> Btn {
    Btn {
        label: label.into(),
        on_press: enabled.then_some(on_press),
    }
}

/// The buttons at the bottom right: the first one given is the main one,
/// drawn last and lit; the others before it (Cancel left of OK).
pub(super) fn footer<'a>(buttons: Vec<Btn>) -> Element<'a, Message> {
    footer_split(Vec::new(), buttons)
}

/// [`footer`] with `left` elements at the bottom left.
pub(super) fn footer_split<'a>(
    left: Vec<Element<'a, Message>>,
    buttons: Vec<Btn>,
) -> Element<'a, Message> {
    let mut line = row![].spacing(10).align_y(iced::Center);
    for element in left {
        line = line.push(element);
    }
    line = line.push(Space::new().width(Length::Fill));
    let mut buttons = buttons.into_iter();
    let main = buttons.next();
    let rest: Vec<Btn> = buttons.collect();
    for button in rest.into_iter().rev() {
        line = line.push(pl::secondary_button(button.label, button.on_press));
    }
    if let Some(main) = main {
        line = line.push(pl::primary_button(main.label, main.on_press));
    }
    line.into()
}

/// A secondary button in a dialog's body or at its bottom left.
pub(super) fn button<'a>(label: impl Into<String>, on_press: Message) -> Element<'a, Message> {
    pl::secondary_button(label.into(), Some(on_press))
}

/// [`button`], greyed unless `enabled`.
pub(super) fn button_if<'a>(
    label: impl Into<String>,
    on_press: Message,
    enabled: bool,
) -> Element<'a, Message> {
    pl::secondary_button(label.into(), enabled.then_some(on_press))
}

/// A dialog `width` wide: its title with a close button (a press on the
/// title moves it), its body, then the footer.
pub(super) fn popover<'a>(
    title: impl Into<String>,
    on_close: Message,
    body: impl Into<Element<'a, Message>>,
    footer: Option<Element<'a, Message>>,
    width: f32,
) -> Element<'a, Message> {
    let title = text(title.into()).size(16).width(Length::Fill);
    let title = mouse_area(container(title).width(Length::Fill))
        .on_press(super::msg(super::Msg::DialogGrab))
        .interaction(iced::mouse::Interaction::Grab);
    let head = row![
        title,
        pl::icon_button(pl::art::CLOSE, crate::tr!("cui", "cancel"), Some(on_close)),
    ]
    .spacing(10)
    .align_y(iced::Center);
    let mut content = column![head, container(body).width(Length::Fill)].spacing(14);
    if let Some(footer) = footer {
        content = content.push(footer);
    }
    let framed = container(content)
        // Room for the wider padding round the body.
        .width(Length::Fixed(width + 24.0))
        .padding([18, 22])
        .style(pl::popup_style);
    mouse_area(framed).on_press(Message::Noop).into()
}

/// Width of the field column of a [`form_surface`].
const FORM_FIELD_W: f32 = 290.0;

/// Labelled rows on one surface with thin lines between them: the label
/// left, its field right.
pub(super) fn form_surface<'a>(rows: Vec<(String, Element<'a, Message>)>) -> Element<'a, Message> {
    let count = rows.len();
    let mut surface = column![];
    for (index, (label, field)) in rows.into_iter().enumerate() {
        surface = surface.push(
            row![
                text(label).size(13).width(Length::Fill),
                container(field).width(Length::Fixed(FORM_FIELD_W)),
            ]
            .spacing(12)
            .align_y(iced::Center)
            .padding([8, 16]),
        );
        if index + 1 < count {
            surface = surface.push(pl::card_divider());
        }
    }
    container(surface)
        .width(Length::Fill)
        .style(pl::card_style)
        .into()
}

/// The picked tool under the pick list: its picture, name, macro and help.
pub(super) fn tool_summary<'a>(tool: &super::ToolDraft) -> Element<'a, Message> {
    let picture = crate::ui::icons::tool(super::tools::draft_picture(tool), 32.0);
    let mut lines = column![text(tool.shown_title()).size(14)]
        .spacing(3)
        .width(Length::Fill);
    if !tool.command.trim().is_empty() {
        lines = lines.push(
            text(tool.command.clone())
                .size(12)
                .font(iced::Font::MONOSPACE)
                .color(pl::MUTED()),
        );
    }
    // Without a help of its own, the text its tooltip shows.
    let help = if tool.help.trim().is_empty() {
        crate::ui::ribbon::command_help(&tool.command)
    } else {
        Some(tool.help.clone())
    };
    if let Some(help) = help {
        lines = lines.push(text(help).size(12).color(pl::FAINT()));
    }
    container(row![picture, lines].spacing(12))
        .padding([10, 12])
        .width(Length::Fill)
        .style(pl::card_style)
        .into()
}

/// `content` scrolling up and down along `bar`.
pub(super) fn scroll<'a>(
    content: impl Into<Element<'a, Message>>,
    bar: scrollable::Scrollbar,
) -> scrollable::Scrollable<'a, Message> {
    scrollable(content)
        .direction(scrollable::Direction::Vertical(bar))
        .style(pl::scroll_style)
}

/// The room inside a text field.
pub(super) const FIELD_PAD: [u16; 2] = [5, 8];

/// A text field showing `value`, or `hint` greyed while that is empty; only
/// to be read until it has an `on_input`.
pub(super) fn input<'a>(hint: &str, value: &str) -> TextInput<'a, Message> {
    text_input(hint, value)
        .size(13)
        .padding(FIELD_PAD)
        .style(pl::input_style)
}

/// [`input`] in a small dialog, its text as the labels there.
pub(super) fn dialog_input<'a>(hint: &str, value: &str) -> TextInput<'a, Message> {
    input(hint, value).size(ui_text::UI)
}

/// [`input`] for the field `which`, of which what is typed waits in `draft`
/// until Enter sends `commit`.
pub(super) fn draft_input<'a, F: PartialEq>(
    draft: &Option<(F, String)>,
    which: &F,
    value: &str,
    hint: &str,
    on_draft: impl Fn(String) -> Message + 'a,
    commit: Message,
) -> Element<'a, Message> {
    let shown = match draft {
        Some((field, typed)) if field == which => typed.as_str(),
        _ => value,
    };
    input(hint, shown)
        .on_input(on_draft)
        .on_submit(commit)
        .into()
}

/// Muted words, red for what is wrong.
pub(super) fn note<'a>(words: String, wrong: bool) -> Element<'a, Message> {
    text(words)
        .size(12)
        .color(if wrong { pl::DANGER() } else { pl::MUTED() })
        .into()
}

/// A box with the search as its top row, as the Command List has, over
/// `list`, which scrolls.
pub(super) fn search_list<'a>(
    value: &str,
    on: impl Fn(String) -> Message + 'a,
    list: iced::widget::Scrollable<'a, Message>,
) -> iced::widget::Container<'a, Message> {
    container(column![
        pl::search_row(&crate::tr!("cui", "search"), value, on, None),
        list.direction(iced::widget::scrollable::Direction::Vertical(pl::side_bar()))
            .style(pl::scroll_style)
            .height(Length::Fill),
    ])
    .height(Length::Fill)
    .width(Length::Fill)
    .padding(4)
    .style(pl::well_style)
}
