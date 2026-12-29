//! A docked side: its rows of toolbars, each led by a dotted grip.

use std::collections::BTreeMap;

use iced::widget::{column, container, mouse_area, row, Space};
use iced::{Background, Element, Length, Theme};

use super::button::{flyout_button, flyout_face, title, tool_button};
use super::layout::{Side, ToolbarLayout};
use crate::ui::cui::{ButtonSize, CuiFile, Toolbar, ToolbarItem};
use crate::ui::kit::{tooltip, TipPosition};
use crate::ui::message::Message;
use crate::ui::style::{chrome, toolbar_metrics as tm};

/// What the toolbar views read.
pub struct Ctx<'a, 'l> {
    /// The customization in effect.
    pub cui: &'a CuiFile,
    pub layout: &'l ToolbarLayout,
    pub size: ButtonSize,
    /// The tool on each flyout's face, by flyout id.
    pub flyout_last: &'a BTreeMap<String, String>,
    /// The side a dragged toolbar will dock at, tinted like a palette drop.
    pub tint: Option<Side>,
    /// Draws a toolbar's controls.
    pub controls: &'l super::controls::ControlView<'a>,
    /// The rows each side keeps while a toolbar is dragged (by
    /// `Side::index`): empty rows fill a band up to that.
    pub held_rows: [usize; 4],
    /// The flyout button held down or with its list open: no tip.
    pub busy_flyout: Option<&'l super::FlyoutKey>,
}

impl Ctx<'_, '_> {
    /// Whether flyout `flyout` of `toolbar` is the busy one.
    pub fn is_busy(&self, toolbar: &str, flyout: &str) -> bool {
        self.busy_flyout
            .is_some_and(|key| key.toolbar == toolbar && key.flyout == flyout)
    }
}

/// The id a toolbar reports its bounds under.
pub fn bounds_id(alias: &str) -> String {
    format!("toolbar:{alias}")
}

/// An item's length along its toolbar's run; `vertical` for a toolbar
/// docked at the left or right, where a control is a button.
pub fn item_len(item: &ToolbarItem, size: ButtonSize, vertical: bool) -> f32 {
    match item {
        ToolbarItem::Tool(_) | ToolbarItem::Flyout(_) => tm::button(size),
        ToolbarItem::Separator => tm::SEPARATOR,
        ToolbarItem::Control(kind, width) => {
            super::controls::control_len(*kind, *width, size, vertical)
        }
        ToolbarItem::Kept(_) => 0.0,
    }
}

/// A docked toolbar's length along its row: grip, room and items.
pub fn docked_len(toolbar: &Toolbar, size: ButtonSize, vertical: bool) -> f32 {
    tm::GRIP
        + 2.0 * tm::DOCK_PAD
        + toolbar
            .items
            .iter()
            .map(|item| item_len(item, size, vertical))
            .sum::<f32>()
}

/// Each toolbar's docked length at a side, as the bands draw it: down a
/// left or right band a control is one button long.
pub fn lengths(cui: &CuiFile, size: ButtonSize) -> impl Fn(&str, Side) -> f32 + '_ {
    move |alias, side| {
        cui.toolbar(alias)
            .map_or(0.0, |toolbar| docked_len(toolbar, size, !side.horizontal()))
    }
}

fn tip_toward_drawing(side: Side) -> TipPosition {
    match side {
        Side::Top => TipPosition::Bottom,
        Side::Bottom => TipPosition::Top,
        Side::Left => TipPosition::Right,
        Side::Right => TipPosition::Left,
    }
}

/// Three dots in a line, across (`horizontal`) or down.
pub fn dots(horizontal: bool) -> Element<'static, Message> {
    let dot = || {
        container(Space::new().width(2.0).height(2.0))
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::muted(theme))),
                ..Default::default()
            })
            .into()
    };
    let parts: Vec<Element<'static, Message>> = vec![dot(), dot(), dot()];
    if horizontal {
        row(parts).spacing(2).into()
    } else {
        column(parts).spacing(2).into()
    }
}

/// The dotted grip at a docked toolbar's start: the move cursor over it,
/// the toolbar's name as its tip.
fn grip(alias: String, name: String, side: Side, size: ButtonSize) -> Element<'static, Message> {
    let thickness = tm::button(size);
    let (width, height) = if side.horizontal() {
        (tm::GRIP, thickness)
    } else {
        (thickness, tm::GRIP)
    };
    let body = container(dots(!side.horizontal()))
        .center_x(Length::Fixed(width))
        .center_y(Length::Fixed(height));
    let body = mouse_area(body)
        .on_press(Message::Toolbars(super::Msg::DragStart(alias)))
        .interaction(iced::mouse::Interaction::Move);
    tooltip(body, name, tip_toward_drawing(side))
}

/// One docked toolbar: its grip and its buttons along `side`'s run.
pub fn docked_toolbar<'a>(
    ctx: &Ctx<'a, '_>,
    toolbar: &'a Toolbar,
    side: Side,
) -> Element<'a, Message> {
    let tip = tip_toward_drawing(side);
    let mut parts: Vec<Element<'a, Message>> = vec![grip(
        toolbar.alias.clone(),
        title(&toolbar.title),
        side,
        ctx.size,
    )];
    for (at, item) in toolbar.items.iter().enumerate() {
        match item {
            ToolbarItem::Tool(tool) => parts.push(tool_button(tool, None, ctx.size, tip)),
            ToolbarItem::Flyout(flyout) => {
                if let Some(face) = flyout_face(ctx.cui, flyout, ctx.flyout_last) {
                    parts.push(flyout_button(
                        &toolbar.alias,
                        flyout,
                        face,
                        ctx.size,
                        tip,
                        ctx.is_busy(&toolbar.alias, &flyout.id),
                    ));
                }
            }
            ToolbarItem::Separator => parts.push(separator(side)),
            ToolbarItem::Control(kind, width) => {
                let alias = super::controls::copy_alias(toolbar, at);
                parts.push((ctx.controls)(*kind, *width, &alias, !side.horizontal()))
            }
            ToolbarItem::Kept(_) => {}
        }
    }
    let body: Element<'a, Message> = if side.horizontal() {
        row(parts).align_y(iced::Center).into()
    } else {
        column(parts).align_x(iced::Center).into()
    };
    let body = container(body).padding(tm::DOCK_PAD);
    let body = crate::ui::wrap_bar::PosReport::owned(bounds_id(&toolbar.alias), body);
    super::menu::menu_on_right_press(Some(toolbar.alias.clone()), body)
}

/// A dot of the line between buttons, to stretch across or down.
pub(super) fn thin_line() -> iced::widget::Container<'static, Message> {
    container(Space::new().width(1.0).height(1.0)).style(|theme: &Theme| container::Style {
        background: Some(Background::Color(chrome::border(theme))),
        ..Default::default()
    })
}

/// A thin line between two groups of buttons.
fn separator(side: Side) -> Element<'static, Message> {
    let line = thin_line();
    if side.horizontal() {
        container(line.height(Length::Fill))
            .center_x(Length::Fixed(tm::SEPARATOR))
            .padding([3, 0])
            .into()
    } else {
        container(line.width(Length::Fill))
            .center_y(Length::Fixed(tm::SEPARATOR))
            .padding([0, 3])
            .into()
    }
}

/// The band at `side`, `band_len` px long: its rows of toolbars, row 0 at
/// the window edge. `None` when no toolbar is docked there.
pub fn band<'a>(ctx: &Ctx<'a, '_>, side: Side, band_len: f32) -> Option<Element<'a, Message>> {
    let rows = ctx.layout.rows(side, band_len, &lengths(ctx.cui, ctx.size));
    let held = ctx.held_rows[side.index()];
    if rows.is_empty() && held == 0 {
        return None;
    }
    let thickness = tm::row_thickness(ctx.size);
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    for slots in rows {
        let mut parts: Vec<Element<'a, Message>> = Vec::new();
        let mut end = 0.0;
        for slot in slots {
            let Some(toolbar) = ctx.cui.toolbar(&slot.alias) else {
                continue;
            };
            let gap = (slot.start - end).max(0.0);
            if gap > 0.0 {
                parts.push(if side.horizontal() {
                    Space::new().width(gap).into()
                } else {
                    Space::new().height(gap).into()
                });
            }
            parts.push(docked_toolbar(ctx, toolbar, side));
            end = slot.start + slot.len;
        }
        lines.push(if side.horizontal() {
            row(parts).height(thickness).align_y(iced::Center).into()
        } else {
            column(parts).width(thickness).align_x(iced::Center).into()
        });
    }
    // While a toolbar is dragged away, its band keeps its depth.
    for _ in lines.len()..held {
        lines.push(if side.horizontal() {
            Space::new().width(Length::Fill).height(thickness).into()
        } else {
            Space::new().width(thickness).height(Length::Fill).into()
        });
    }
    // Row 0 sits at the window edge.
    if matches!(side, Side::Bottom | Side::Right) {
        lines.reverse();
    }
    let stacked: Element<'a, Message> = if side.horizontal() {
        column(lines).width(Length::Fill).into()
    } else {
        row(lines).height(Length::Fill).into()
    };
    // The ribbon's background, as the toolbars stand in for it.
    let band = container(super::menu::menu_on_right_press(None, stacked))
        .clip(true)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::panel(theme))),
            ..Default::default()
        });
    if ctx.tint != Some(side) {
        return Some(band.into());
    }
    // A toolbar is being dropped here: the palette dock's tint over it.
    let tint = container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::dock::drop_tint(theme))),
            ..Default::default()
        });
    let (w, h) = if side.horizontal() {
        (Length::Fill, Length::Shrink)
    } else {
        (Length::Shrink, Length::Fill)
    };
    Some(iced::widget::stack![band, tint].width(w).height(h).into())
}
