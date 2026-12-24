//! Reusable right-edge vertical toolbar.
//!
//! A single centred column of icon buttons floated over the right edge of the
//! canvas — a lightweight, context-specific alternative to a contextual ribbon
//! tab. It is built from a flat list of [`ToolDef`]s and dispatches each tool's
//! command through the existing [`Message::Ribbon(RibbonMsg::ToolClick)`] path, so any
//! module's tools can drive it. First used for paper-space viewport / plot
//! actions; reusable for any future context action set.

use iced::widget::{button, column, container, text, tooltip};
use iced::{Background, Border, Element, Length, Theme};

use crate::ui::message::Message;
use crate::modules::{IconKind, ToolDef};
use crate::ui::ribbon::RibbonMsg;

const ICON_SIZE: f32 = 22.0;
const BTN_SIZE: f32 = 38.0;
/// Gap between the toolbar and the right edge of the canvas.
const EDGE_MARGIN: f32 = 8.0;
/// Room kept free at the top right for the view cube and the UCS list; the
/// toolbar is centred in the height below it.
const TOP_RESERVE: f32 = 200.0;

fn icon_el(icon: IconKind, size: f32) -> Element<'static, Message> {
    match icon {
        IconKind::Glyph(s) => text(s).size(size * 0.85).into(),
        IconKind::Svg(bytes) => crate::ui::icons::semantic(bytes, size),
    }
}

fn tip_panel(label: &'static str) -> Element<'static, Message> {
    // Ribbon labels break over two lines; a tooltip reads them on one.
    let label = crate::t!(label).replace('\n', " ");
    container(text(label).size(11))
        .padding([2, 6])
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.strong.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                text_color: Some(palette.background.strong.text),
                ..Default::default()
            }
        })
        .into()
}

/// The REFEDIT session toolbar's head: the definition being edited as an
/// accent pill (REFEDITNAME) and how many objects the working set holds.
pub fn refedit_header(name: &str, count: usize) -> Element<'static, Message> {
    // Long names are cut so the bar stays narrow; the full name is in the tip.
    let short: String = if name.chars().count() > 7 {
        format!("{}…", name.chars().take(6).collect::<String>())
    } else {
        name.to_string()
    };
    let pill = container(text(short).size(10))
        .padding([1, 6])
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.primary.base.color)),
                border: Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                text_color: Some(palette.primary.base.text),
                ..Default::default()
            }
        });
    let tip = container(text(name.to_string()).size(11))
        .padding([2, 6])
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.strong.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                text_color: Some(palette.background.strong.text),
                ..Default::default()
            }
        });
    column![
        tooltip(pill, tip, tooltip::Position::Left).gap(6),
        text(format!(
            "{} {}",
            count,
            crate::tr!("ref-edit", "toolbar-objects")
        ))
        .size(9)
        .style(crate::ui::style::common::muted_style),
    ]
    .spacing(2)
    .align_x(iced::Center)
    .into()
}

/// One tool's icon button with its label tip on the left.
fn tool_button(t: &ToolDef, on: bool) -> Element<'static, Message> {
    sized_button(t, on, BTN_SIZE, ICON_SIZE, tooltip::Position::Left)
}

/// A docked toolbar's smaller button, its tip on the drawing's side.
pub fn compact_button(t: &ToolDef, tip: tooltip::Position) -> Element<'static, Message> {
    sized_button(t, false, 28.0, 18.0, tip)
}

/// A docked toolbar's button when it shows small buttons.
pub fn small_button(t: &ToolDef, tip: tooltip::Position) -> Element<'static, Message> {
    sized_button(t, false, 22.0, 16.0, tip)
}

fn sized_button(
    t: &ToolDef,
    on: bool,
    btn_size: f32,
    icon_size: f32,
    tip: tooltip::Position,
) -> Element<'static, Message> {
    let btn = button(icon_el(t.icon, icon_size))
        .on_press(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: t.id.to_string(),
            event: t.event.clone(),
        }))
        .width(Length::Fixed(btn_size))
        .height(Length::Fixed(btn_size))
        .style(move |theme: &Theme, status| {
            let palette = theme.palette();
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if on {
                    Some(Background::Color(palette.primary.weak.color))
                } else {
                    hovered.then_some(Background::Color(palette.background.strong.color))
                },
                border: Border {
                    radius: 3.0.into(),
                    color: palette.primary.base.color,
                    width: if on { 1.0 } else { 0.0 },
                },
                text_color: palette.background.base.text,
                ..Default::default()
            }
        });
    // Label tooltip toward the drawing so it never runs off the window.
    tooltip(btn, tip_panel(t.label), tip).gap(6).into()
}

/// One tool of a [`view_panel`] section: its icon with the label beside it,
/// or the icon alone (label in the tip) where three or more share a row.
fn panel_button(t: &ToolDef, labelled: bool) -> Element<'static, Message> {
    let face: Element<'static, Message> = if labelled {
        let label = crate::t!(t.label).replace('\n', " ");
        iced::widget::row![icon_el(t.icon, ICON_SIZE), text(label).size(11)]
            .spacing(6)
            .align_y(iced::Center)
            .into()
    } else {
        container(icon_el(t.icon, ICON_SIZE))
            .width(Length::Fill)
            .align_x(iced::Center)
            .into()
    };
    let btn = button(face)
        .on_press(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: t.id.to_string(),
            event: t.event.clone(),
        }))
        .width(Length::Fill)
        .padding([3, 6])
        .style(|theme: &Theme, status| {
            let palette = theme.palette();
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: hovered.then_some(Background::Color(palette.background.strong.color)),
                border: Border {
                    radius: 3.0.into(),
                    ..Default::default()
                },
                text_color: palette.background.base.text,
                ..Default::default()
            }
        });
    if labelled {
        btn.into()
    } else {
        tooltip(btn, tip_panel(t.label), tooltip::Position::Left)
            .gap(6)
            .into()
    }
}

/// The tools as a titled panel in the hatch panel's style (frame, title,
/// section labels and rules), at the drawing's top left where the hatch panel
/// sits. Each section is `(label, tools, per_row)`.
pub fn view_panel(
    title: &str,
    sections: &[(&str, &[ToolDef], usize)],
) -> Option<Element<'static, Message>> {
    use crate::ui::style::form;
    if sections.iter().all(|(_, tools, _)| tools.is_empty()) {
        return None;
    }
    let width = crate::ui::window::hatch_panel::WIDTH;
    let mut body = column![text(crate::t!(title).into_owned()).size(13)].spacing(7);
    for (index, &(label, tools, per_row)) in sections
        .iter()
        .filter(|(_, tools, _)| !tools.is_empty())
        .enumerate()
    {
        if index > 0 {
            body = body.push(form::hdivider(Length::Fill));
        }
        body = body.push(form::section_label(crate::t!(label).into_owned().into()));
        let per_row = per_row.max(1);
        for chunk in tools.chunks(per_row) {
            let mut line = iced::widget::row![].spacing(4);
            for t in chunk {
                line = line.push(panel_button(t, per_row <= 2));
            }
            // Keep a short last row's buttons the width of the full rows.
            for _ in chunk.len()..per_row {
                line = line.push(iced::widget::Space::new().width(Length::Fill));
            }
            body = body.push(line);
        }
    }
    let panel = container(body.padding(10).width(Length::Fixed(width))).style(|theme: &Theme| {
        container::Style {
            background: Some(Background::Color(theme.palette().background.base.color)),
            border: Border {
                color: theme.palette().background.strong.color,
                width: 1.0,
                radius: 6.0.into(),
            },
            text_color: Some(theme.palette().background.base.text),
            ..Default::default()
        }
    });
    Some(pin_top_left(panel.into()))
}

/// `panel` at the canvas's top left, where the hatch panel floats; the drawing
/// under it never takes the pointer.
fn pin_top_left(panel: Element<'static, Message>) -> Element<'static, Message> {
    container(iced::widget::opaque(panel))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::Left)
        .align_y(iced::Top)
        .padding(iced::Padding {
            left: 12.0,
            top: 40.0,
            ..iced::Padding::ZERO
        })
        .into()
}

/// Build the floating right-edge vertical toolbar from `tools`, vertically
/// centred over the canvas. Returns `None` when `tools` is empty so the caller
/// can skip pushing an overlay.
pub fn view(tools: &[ToolDef]) -> Option<Element<'static, Message>> {
    view_with_active(tools, &|_| false)
}

/// As [`view`], with the tools `active` names drawn as switched on.
pub fn view_with_active(
    tools: &[ToolDef],
    active: &dyn Fn(&str) -> bool,
) -> Option<Element<'static, Message>> {
    view_sections(None, &[tools], active)
}

/// As [`view_with_active`], with `header` on top and a rule between the
/// groups of tools.
pub fn view_sections(
    header: Option<Element<'static, Message>>,
    groups: &[&[ToolDef]],
    active: &dyn Fn(&str) -> bool,
) -> Option<Element<'static, Message>> {
    if groups.iter().all(|g| g.is_empty()) {
        return None;
    }

    let mut col = column![].spacing(4).align_x(iced::Center);
    if let Some(header) = header {
        col = col.push(header);
    }
    let tools = groups
        .iter()
        .filter(|g| !g.is_empty())
        .enumerate()
        .flat_map(|(group, tools)| {
            tools
                .iter()
                .enumerate()
                .map(move |(k, t)| (group > 0 && k == 0, t))
        });
    for (starts_group, t) in tools {
        if starts_group {
            col = col.push(
                container(iced::widget::Space::new())
                    .width(Length::Fixed(BTN_SIZE - 4.0))
                    .height(Length::Fixed(1.0))
                    .style(|theme: &Theme| container::Style {
                        background: Some(Background::Color(
                            theme.palette().background.neutral.color,
                        )),
                        ..Default::default()
                    }),
            );
        }
        col = col.push(tool_button(t, active(t.id)));
    }

    Some(float_right(col))
}

/// The tool panel pinned to the canvas's right edge, centred below the view
/// cube's corner.
fn float_right(col: iced::widget::Column<'static, Message>) -> Element<'static, Message> {
    let panel = container(col).padding(4).style(|theme: &Theme| {
        let palette = theme.palette();
        container::Style {
            background: Some(Background::Color(palette.background.weak.color)),
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 5.0.into(),
            },
            ..Default::default()
        }
    });

    pin_right(panel.into())
}

/// `panel` pinned to the canvas's right edge, centred below the view cube's
/// corner; the drawing under it never takes the pointer.
fn pin_right(panel: Element<'static, Message>) -> Element<'static, Message> {
    // Fill the canvas, pin the panel to the right edge and centre it
    // vertically — no manual size/position math needed.
    container(iced::widget::opaque(panel))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::Right)
        .align_y(iced::Center)
        .padding(iced::Padding {
            right: EDGE_MARGIN,
            top: TOP_RESERVE,
            ..iced::Padding::ZERO
        })
        .into()
}
