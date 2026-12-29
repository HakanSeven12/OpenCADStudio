//! A toolbar's buttons: a tool, a flyout's face, and how a tool's command
//! is run.

use std::collections::BTreeMap;

use iced::widget::{button, container};
use iced::{Element, Length};

use crate::modules::ModuleEvent;
use crate::ui::cui::{
    tool_icon, tool_title, ButtonSize, CuiFile, Flyout, Image, Tool, ToolbarItem,
};
use crate::ui::kit::{flat_button_style, tooltip_after, TipPosition};
use crate::ui::message::Message;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::style::toolbar_metrics as tm;

/// The message that runs `command` (a command line or a macro).
///
/// A command the ribbon knows, alone, runs as the ribbon's button does;
/// anything else runs as a menu item does, the macro as it is
/// ([`crate::ui::cui::xml::macro_rows`]).
pub fn run_message(id: &str, command: &str) -> Message {
    let line = command.trim().to_string();
    let single = match crate::ui::cui::xml::macro_rows(&line) {
        Some(run) if run.rows.len() == 1 => run.rows.into_iter().next(),
        _ => None,
    };
    if let Some(word) = single.filter(|word| {
        crate::ui::command_table::ribbon_commands().contains_key(&word.to_ascii_uppercase())
    }) {
        return Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: id.to_string(),
            event: ModuleEvent::Command(word),
        });
    }
    Message::MenuCommand(line)
}

/// A shipped title translated; a user's title as typed.
pub fn title(text: &str) -> String {
    crate::t!(text).into_owned()
}

/// The tool a flyout shows on its face: the last one picked from it, else
/// the target toolbar's first.
pub fn flyout_face<'a>(
    cui: &'a CuiFile,
    flyout: &Flyout,
    last: &BTreeMap<String, String>,
) -> Option<&'a Tool> {
    let tools: Vec<&Tool> = cui
        .toolbar(&flyout.target)?
        .items
        .iter()
        .filter_map(|item| match item {
            ToolbarItem::Tool(tool) => Some(tool),
            _ => None,
        })
        .collect();
    last.get(&flyout.id)
        .and_then(|id| tools.iter().find(|tool| &tool.id == id).copied())
        .or_else(|| tools.first().copied())
}

/// The picture of a tool without art of its own: a generic tool.
pub fn placeholder_icon() -> &'static [u8] {
    crate::ui::icons::builtin_icon(PLACEHOLDER).unwrap_or(crate::icon_assets::CLOSE)
}

/// The built-in name of the placeholder picture.
pub const PLACEHOLDER: &str = "ui/tool_placeholder";

/// A tool's picture: its own (`own`, then the tool's image), its command's
/// ribbon icon, else the placeholder.
pub fn tool_picture(tool: &Tool, own: Option<&Image>) -> &'static [u8] {
    let bytes = match own {
        Some(image) => image
            .picture()
            .or_else(|| crate::ui::cui::command_icon(&tool.command)),
        None => tool_icon(tool),
    };
    bytes.unwrap_or_else(placeholder_icon)
}

/// What `tool`'s button says under its name `label`, as the ribbon's do: its
/// help and the command it runs.
fn tool_tip(label: &str, tool: &Tool) -> String {
    crate::ui::ribbon::tool_tip(label, &tool.command, &tool.help)
}

/// `button` with `tip`, after a toolbar's longer rest.
fn tip<'a>(
    button: impl Into<Element<'a, Message>>,
    text: String,
    at: TipPosition,
) -> Element<'a, Message> {
    tooltip_after(button, text, at, tm::TIP_DELAY_MS)
}

/// A tool's picture at `size`.
fn face(tool: &Tool, own: Option<&Image>, size: ButtonSize) -> Element<'static, Message> {
    crate::ui::icons::tool(tool_picture(tool, own), tm::icon(size))
}

/// A square tool button that runs `tool`, its title as the tip.
pub fn tool_button(
    tool: &Tool,
    own: Option<&Image>,
    size: ButtonSize,
    tip: TipPosition,
) -> Element<'static, Message> {
    square_button(tool, own, size, run_message(&tool.id, &tool.command), tip)
}

/// A square button with `tool`'s picture that sends `press`.
fn square_button(
    tool: &Tool,
    own: Option<&Image>,
    size: ButtonSize,
    press: Message,
    tip: TipPosition,
) -> Element<'static, Message> {
    let side = tm::button(size);
    let btn = button(
        container(face(tool, own, size))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .padding(0)
    .width(Length::Fixed(side))
    .height(Length::Fixed(side))
    .on_press(press)
    .style(flat_button_style(false));
    self::tip(btn, tool_tip(&title(&tool_title(tool)), tool), tip)
}

/// A flyout button: its face (the last tool picked, or its own picture)
/// with the corner mark. A short press runs the face, a long one or a
/// press on the mark opens the list. While it is `busy` (held down, or its
/// list open) it has no tip, which would cover the list.
pub fn flyout_button<'a>(
    toolbar: &str,
    flyout: &Flyout,
    face_tool: &Tool,
    size: ButtonSize,
    tip: TipPosition,
    busy: bool,
) -> Element<'a, Message> {
    use iced::widget::{mouse_area, stack, Space};

    use super::{FlyoutFace, FlyoutKey, Msg};
    let side = tm::button(size);
    let key = FlyoutKey {
        toolbar: toolbar.to_string(),
        flyout: flyout.id.clone(),
    };
    let face_of = FlyoutFace {
        id: face_tool.id.clone(),
        command: face_tool.command.clone(),
    };
    let body = container(face(face_tool, flyout.own_icon.as_ref(), size))
        .center_x(Length::Fixed(side))
        .center_y(Length::Fixed(side));
    let body = mouse_area(body)
        .on_press(Message::Toolbars(Msg::FlyoutPress(key.clone(), face_of)))
        .on_release(Message::Toolbars(Msg::FlyoutRelease))
        .on_exit(Message::Toolbars(Msg::FlyoutLeave))
        .interaction(iced::mouse::Interaction::Pointer);
    // A press on the button's bottom-right corner opens the list at once;
    // the mark drawn there is small and the same at every size.
    let press_side = (side / 3.0).round();
    let press = mouse_area(Space::new().width(press_side).height(press_side))
        .on_press(Message::Toolbars(Msg::FlyoutOpen(key.clone())));
    let press = container(press)
        .align_right(Length::Fixed(side))
        .align_bottom(Length::Fixed(side));
    let mark = container(corner_mark())
        .padding(tm::FLYOUT_MARK_INSET)
        .align_right(Length::Fixed(side))
        .align_bottom(Length::Fixed(side));
    let button = stack![body, mark, press]
        .width(Length::Fixed(side))
        .height(Length::Fixed(side));
    let button = crate::ui::wrap_bar::PosReport::owned(key.bounds_id(), button);
    if busy {
        return button.into();
    }
    let name = format!(
        "{} ▸ {}",
        title(&flyout.title),
        title(&tool_title(face_tool))
    );
    self::tip(button, tool_tip(&name, face_tool), tip)
}

/// The flyout's corner mark: a small right-angled triangle filling the
/// bottom-right corner, drawn as 1 px lines that grow towards the bottom,
/// `tm::FLYOUT_MARK` px on a side at every button size.
pub fn corner_mark() -> Element<'static, Message> {
    use iced::widget::{column, Space};
    use iced::{Background, Theme};
    let steps = tm::FLYOUT_MARK as u16;
    let lines: Vec<Element<'static, Message>> = (1..=steps)
        .map(|k| {
            container(Space::new().width(f32::from(k)).height(1.0))
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(crate::ui::style::chrome::text(theme))),
                    ..Default::default()
                })
                .into()
        })
        .collect();
    column(lines)
        .align_x(iced::alignment::Horizontal::Right)
        .width(Length::Fixed(tm::FLYOUT_MARK))
        .into()
}

/// An open flyout: the target toolbar's tools as a strip, across
/// (`horizontal`) or down, each running its tool and becoming the face.
pub fn flyout_strip<'a>(
    cui: &'a CuiFile,
    key: &super::FlyoutKey,
    flyout: &Flyout,
    size: ButtonSize,
    horizontal: bool,
) -> Option<Element<'a, Message>> {
    use iced::widget::{column, row};
    use iced::{Background, Border, Theme};

    use super::{FlyoutFace, Msg};
    let tip = if horizontal {
        TipPosition::Bottom
    } else {
        TipPosition::Right
    };
    let tools: Vec<Element<'a, Message>> = cui
        .toolbar(&flyout.target)?
        .items
        .iter()
        .filter_map(|item| match item {
            ToolbarItem::Tool(tool) => Some(tool),
            _ => None,
        })
        .map(|tool| {
            let pick = Message::Toolbars(Msg::FlyoutPick(
                key.clone(),
                FlyoutFace {
                    id: tool.id.clone(),
                    command: tool.command.clone(),
                },
            ));
            square_button(tool, None, size, pick, tip)
        })
        .collect();
    let strip: Element<'a, Message> = if horizontal {
        row(tools).into()
    } else {
        column(tools).into()
    };
    Some(
        container(strip)
            .padding(tm::FLOAT_BORDER)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: tm::FLOAT_BORDER,
                    radius: 0.0.into(),
                },
                ..Default::default()
            })
            .into(),
    )
}
