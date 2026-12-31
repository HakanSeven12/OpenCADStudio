//! What the civil creation pallets (Create Points, Create Parcels and Create
//! Gradings) are built from: a bar at the top with buttons beside it, groups
//! of commands that fold open under it, rows of values, and a strip of tools
//! at the foot, each its icon over its name.

use iced::widget::{button, column, container, responsive, row, text, text_input, Space};
use iced::{Background, Color, Element, Length, Padding, Theme};

use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text, text_metrics};

/// One command of a pallet: its label, icon and the command (or the tool's
/// keyword) it runs.
pub struct Entry {
    pub label: &'static str,
    pub icon: &'static [u8],
    pub command: &'static str,
}

/// A rule between entries of a group.
pub const RULE: Option<Entry> = None;

pub const fn e(label: &'static str, icon: &'static [u8], command: &'static str) -> Option<Entry> {
    Some(Entry { label, icon, command })
}

pub fn label(s: &'static str) -> String {
    crate::t!(s).to_string()
}

/// A command row: its icon and label, lit on hover and while it runs (`on`).
pub fn entry_row<'a>(entry: &'static Entry, on: bool, press: Message) -> Element<'a, Message> {
    kit::tree_row(label(entry.label))
        .depth(1)
        .icon(crate::ui::icons::semantic(entry.icon, km::ROW_ICON))
        .selected(on)
        .on_press(press)
        .view()
}

/// The thin line between runs of a group's rows.
pub fn rule<'a>() -> Element<'a, Message> {
    container(
        container(Space::new()).width(Length::Fill).height(km::line()).style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::border(theme))),
            ..Default::default()
        }),
    )
    .padding(Padding::ZERO.top(km::TOOL_GAP).bottom(km::TOOL_GAP).left(km::INDENT))
    .into()
}

/// A group of commands under its bar: `toggle` folds it, `current` is the
/// command running and `run` the message of a row's command.
pub fn group<'a>(title: String, entries: &'static [Option<Entry>], open: bool, toggle: Message, current: Option<&str>, run: impl Fn(&'static str) -> Message) -> Element<'a, Message> {
    let mut rows = column![kit::category_bar(title, !open, toggle)];
    if open {
        for entry in entries {
            rows = rows.push(match entry {
                Some(entry) => entry_row(entry, current == Some(entry.command), run(entry.command)),
                None => rule(),
            });
        }
    }
    rows.into()
}

/// A framed button beside the pallet's top bar.
pub fn side_button<'a>(art: &'static [u8], color: fn(&Theme) -> Color, tip: String, press: Option<Message>) -> Element<'a, Message> {
    kit::tooltip(
        button(container(crate::ui::icons::tinted(art, km::BAR_ICON, color)).center(Length::Fill))
            .on_press_maybe(press)
            .width(Length::Fixed(km::CATEGORY_H))
            .height(Length::Fixed(km::CATEGORY_H))
            .padding(0)
            .style(framed_style),
        tip,
        kit::TipPosition::Bottom,
    )
}

/// The pallet's top bar with the buttons beside it, outside the bar.
pub fn top_bar<'a>(bar: Element<'a, Message>, buttons: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    row![bar].extend(buttons).spacing(km::TOOL_GAP).align_y(iced::alignment::Vertical::Bottom).into()
}

/// The look of the buttons beside the top bar: a flat button with a frame.
fn framed_style(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = kit::flat_button_style(false)(theme, status);
    if style.border.width == 0.0 {
        style.border = iced::Border { color: chrome::border(theme), width: km::line(), radius: style.border.radius };
    }
    style
}

/// A row of a value: its name, whole on hover where the column cuts it, and
/// the control that shows the value.
pub fn value_row<'a>(name: &'static str, value: Element<'a, Message>) -> Element<'a, Message> {
    let name = label(name);
    kit::shrinking_row_view(kit::tooltip(kit::name_text(name.clone()), name, kit::TipPosition::Bottom), value)
}

/// A value picked from a list.
pub fn choice<'a>(current: String, options: Vec<String>, on: impl Fn(String) -> Message + 'a) -> Element<'a, Message> {
    // The kit's own list: a long value ends in an ellipsis before the arrow.
    crate::ui::dropdown_list::pick_list(Some(current), options, |s: &String| s.clone())
        .on_select(on)
        .text_size(ui_text::UI)
        .padding(kit::BOX_PAD)
        .style(kit::pick_list_style)
        .menu_style(kit::pick_menu_style)
        .width(Length::Fill)
        .into()
}

/// A value typed in.
pub fn field<'a>(value: &str, on: impl Fn(String) -> Message + 'a) -> Element<'a, Message> {
    text_input("", value)
        .on_input(on)
        .size(ui_text::UI)
        .line_height(ui_text::line())
        .padding(kit::FIELD_PAD)
        .style(kit::field_style)
        .width(Length::Fill)
        .into()
}

/// A value a window sets: a press on it opens the window.
pub fn window_value<'a>(value: String, tip: String, press: Message) -> Element<'a, Message> {
    let head = row![kit::value_cell(value, false), crate::ui::icons::themed_arrow_right(km::CARET)].align_y(iced::Center);
    kit::tooltip(
        button(head)
            .on_press(press)
            .width(Length::Fill)
            .height(Length::Fixed(km::ROW_H))
            .padding(Padding::ZERO.right(km::CELL_PAD_X))
            .style(kit::cell_button_style),
        tip,
        kit::TipPosition::Bottom,
    )
}

/// A tool of the strip at a pallet's foot, off without a message: the name
/// under its icon and,
/// when the pallet's title already says what the tools work on, the full
/// name it stands for (`tip`), shown on hover.
#[derive(Clone)]
pub struct Tool {
    pub label: &'static str,
    pub tip: Option<&'static str>,
    pub icon: &'static [u8],
    pub on: bool,
    pub press: Option<Message>,
}

/// The size of a tool's name in the strip.
const NAME_SIZE: f32 = 9.5;

/// The foot of the pallet: `tools`, each its icon over its name, the strip
/// `height` high. A name wraps between its words only; when its longest
/// word is wider than a tool, every tool shows its icon alone.
pub fn tools_bar<'a>(tools: Vec<Tool>, height: f32) -> Element<'a, Message> {
    let n = tools.len().max(1) as f32;
    let longest = tools.iter().flat_map(|t| label(t.label).split_whitespace().map(|w| text_metrics::width(w, NAME_SIZE, false)).collect::<Vec<_>>()).fold(0.0, f32::max);
    let tool = move |t: Tool, named: bool| {
        let enabled = t.press.is_some();
        let icon = if enabled { crate::ui::icons::semantic(t.icon, km::ROW_ICON) } else { crate::ui::icons::semantic_disabled(t.icon, km::ROW_ICON) };
        let face: Element<'a, Message> = if named {
            let name = text(label(t.label))
                .size(NAME_SIZE)
                .align_x(iced::Center)
                .wrapping(iced::widget::text::Wrapping::Word)
                .width(Length::Fill)
                .style(move |theme: &Theme| text::Style { color: (!enabled).then(|| chrome::muted(theme)) });
            column![icon, name].spacing(3).align_x(iced::Center).into()
        } else {
            icon.into()
        };
        let b = button(container(face).center_x(Length::Fill).height(Length::Fill).align_y(if named { iced::alignment::Vertical::Top } else { iced::alignment::Vertical::Center }))
            .clip(true)
            .on_press_maybe(t.press)
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .padding([4, 1])
            .style(kit::flat_button_style(t.on));
        kit::tooltip(b, label(t.tip.unwrap_or(t.label)), kit::TipPosition::Top)
    };
    let strip = responsive(move |size| {
        // A tool's room for its name: its share of the strip less its
        // padding.
        let room = (size.width - km::TOOL_GAP * (n - 1.0)) / n - 2.0;
        let named = longest <= room;
        row(tools.iter().cloned().map(|t| tool(t, named))).spacing(km::TOOL_GAP).height(Length::Fill).into()
    });
    container(strip)
        .width(Length::Fill)
        .height(Length::Fixed(height + 2.0 * km::TOOL_GAP))
        .padding(Padding::ZERO.top(km::TOOL_GAP).bottom(km::TOOL_GAP).left(km::GRID_INSET_L).right(km::GRID_INSET_R))
        .style(|theme: &Theme| container::Style {
            border: iced::Border { color: chrome::border(theme), width: 0.0, radius: 0.0.into() },
            background: Some(Background::Color(chrome::surface_raised(theme))),
            ..Default::default()
        })
        .into()
}
