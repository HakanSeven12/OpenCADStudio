//! Floating toolbars: a compact frame over the drawing, a dark grip strip
//! with dots on the left (drag it to move the toolbar, its name as the
//! tip), a strip on the right with a small ×, and the buttons in lines
//! between. Dragging the right or bottom edge reflows the lines.

use iced::widget::{column, container, mouse_area, pin, row, stack, Space};
use iced::{Background, Element, Length, Padding, Point, Rectangle, Size, Theme};

use super::band::{bounds_id, dots, item_len, thin_line, Ctx};
use super::button::{flyout_button, flyout_face, title, tool_button};
use super::layout::{clamp_floating, lines_size, reflow, Cell, Placement};
use super::{Edge, Msg};
use crate::ui::cui::{ButtonSize, Toolbar, ToolbarItem};
use crate::ui::kit::{tooltip, TipPosition};
use crate::ui::message::Message;
use crate::ui::style::{chrome, toolbar_metrics as tm};

/// The drawn items of a toolbar as cells, with their index in `items`.
pub fn cells(toolbar: &Toolbar, size: ButtonSize) -> (Vec<Cell>, Vec<usize>) {
    let mut cells = Vec::new();
    let mut index = Vec::new();
    for (i, item) in toolbar.items.iter().enumerate() {
        // An item OCS does not know takes no cell.
        if matches!(item, ToolbarItem::Kept(_)) {
            continue;
        }
        cells.push(Cell {
            len: item_len(item, size, false),
            separator: matches!(item, ToolbarItem::Separator),
        });
        index.push(i);
    }
    (cells, index)
}

/// The width of the frame's parts around the buttons.
pub fn frame_extra() -> Size {
    Size::new(
        tm::FLOAT_GRIP_W + tm::FLOAT_CLOSE_W + 2.0 * tm::FLOAT_LINE + 2.0 * tm::FLOAT_BORDER,
        2.0 * tm::FLOAT_BORDER,
    )
}

/// The size of a floating toolbar with `cols` buttons per line.
pub fn frame_size(toolbar: &Toolbar, size: ButtonSize, cols: u16) -> Size {
    let (cells, _) = cells(toolbar, size);
    let cols = if toolbar.has_control() { 0 } else { cols };
    let lines = reflow(&cells, cols);
    let inner = lines_size(&cells, &lines, tm::button(size));
    let extra = frame_extra();
    Size::new(inner.width + extra.width, inner.height + extra.height)
}

/// The buttons per line a drag of `edge` to `pointer` gives a floating
/// toolbar whose frame is at `bounds`.
pub fn resized_cols(
    toolbar: &Toolbar,
    size: ButtonSize,
    edge: Edge,
    bounds: Rectangle,
    pointer: Point,
) -> u16 {
    let (cells, _) = cells(toolbar, size);
    match edge {
        Edge::Right => {
            let width = pointer.x - bounds.x - frame_extra().width;
            super::layout::cols_for_width(&cells, width)
        }
        Edge::Bottom => {
            let height = (pointer.y - bounds.y - frame_extra().height).max(0.0);
            let rows = (height / tm::button(size)).round().max(1.0);
            super::layout::cols_for_rows(&cells, rows as u16)
        }
    }
}

/// The grip and close strips: a floating palette's title-bar colour.
fn strip_style(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(chrome::title_bar(theme))),
        text_color: Some(chrome::title_text(theme)),
        ..Default::default()
    }
}

/// The dark line between a strip and the buttons, as between a floating
/// palette's title bar and its content.
fn strip_line<'a>() -> Element<'a, Message> {
    line(Length::Fixed(tm::FLOAT_LINE), Length::Fill)
}

/// A dark line `width` by `height`: the strip lines and the contour, each
/// drawn as a plain 1 px fill so it stays one crisp pixel (a border's
/// soft inner edge drew a second, lighter one).
fn line<'a>(width: Length, height: Length) -> Element<'a, Message> {
    container(Space::new().width(width).height(height))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::page(theme))),
            ..Default::default()
        })
        .into()
}

/// How a floating toolbar looks, `cols` buttons per line: its grip, its
/// buttons and close strip in the dark contour with its shadow.
fn look<'a>(ctx: &Ctx<'a, '_>, toolbar: &'a Toolbar, cols: u16) -> Element<'a, Message> {
    let alias = toolbar.alias.clone();
    let body = buttons(ctx, toolbar, cols, None);

    let grip = container(dots(false))
        .center_x(Length::Fixed(tm::FLOAT_GRIP_W))
        .center_y(Length::Fill)
        .style(strip_style);
    let grip = mouse_area(grip)
        .on_press(Message::Toolbars(Msg::DragStart(alias.clone())))
        .interaction(iced::mouse::Interaction::Move);
    let grip = tooltip(grip, title(&toolbar.title), TipPosition::Left);

    let close = iced::widget::button(crate::ui::icons::chrome(
        crate::icon_assets::CLOSE,
        tm::FLOAT_CLOSE_ICON,
    ))
    .padding(0)
    .on_press(Message::Toolbars(Msg::Close(alias)))
    .style(crate::ui::kit::flat_button_style(false));
    let close = container(close)
        .center_x(Length::Fixed(tm::FLOAT_CLOSE_W))
        .align_y(iced::alignment::Vertical::Top)
        .padding([2, 0])
        .height(Length::Fill)
        .style(strip_style);

    let inner = row![grip, strip_line(), body, strip_line(), close].height(Length::Shrink);
    contour(inner)
}

/// A floating toolbar's buttons, `cols` per line; with a `pick` (a
/// preview), each a target to pick.
fn buttons<'a>(
    ctx: &Ctx<'a, '_>,
    toolbar: &Toolbar,
    cols: u16,
    pick: Option<&ItemPick<'_>>,
) -> Element<'a, Message> {
    let (cells, index) = cells(toolbar, ctx.size);
    let cols = if toolbar.has_control() { 0 } else { cols };
    let tip = TipPosition::Bottom;
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    for line in reflow(&cells, cols) {
        let mut parts: Vec<Element<'a, Message>> = Vec::new();
        for i in line {
            let element = match &toolbar.items[index[i]] {
                ToolbarItem::Tool(tool) => {
                    let button = tool_button(tool, None, ctx.size, tip);
                    let list = pick.is_some_and(|pick| (pick.is_list)(tool));
                    Some(if list {
                        let arrow = container(crate::ui::icons::dropdown_arrow())
                            .center_x(Length::Fixed(
                                crate::ui::style::ribbon_metrics::QAT_SPLIT_ARROW_W,
                            ))
                            .center_y(Length::Fixed(tm::button(ctx.size)));
                        row![button, arrow].into()
                    } else {
                        button
                    })
                }
                ToolbarItem::Flyout(flyout) => {
                    flyout_face(ctx.cui, flyout, ctx.flyout_last).map(|face| {
                        flyout_button(
                            &toolbar.alias,
                            flyout,
                            face,
                            ctx.size,
                            tip,
                            ctx.is_busy(&toolbar.alias, &flyout.id),
                        )
                    })
                }
                ToolbarItem::Separator => Some(vertical_rule(ctx.size)),
                ToolbarItem::Control(kind, width) => {
                    let alias = super::controls::copy_alias(toolbar, index[i]);
                    Some((ctx.controls)(*kind, *width, &alias, false))
                }
                ToolbarItem::Kept(_) => None,
            };
            let Some(element) = element else {
                continue;
            };
            parts.push(match pick {
                Some(pick) => crate::ui::kit::pick_target(
                    element,
                    (pick.on_pick)(index[i]),
                    pick.picked == Some(index[i]),
                ),
                None => element,
            });
        }
        lines.push(row(parts).height(tm::button(ctx.size)).into());
    }
    column(lines).into()
}

/// `inner` in a floating toolbar's dark 1 px contour, on its background,
/// with its shadow: the live frame, and the Customize window's previews
/// of a toolbar and of the Quick Access Toolbar.
pub(crate) fn contour<'a>(inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let inner = inner.into();
    // As a floating palette: its background, and the dark 1 px contour
    // with its shadow. The sides frame the row; the top and bottom lie
    // over it in a layer the row's size, so they run its full width.
    let border = Length::Fixed(tm::FLOAT_BORDER);
    let sides = container(
        row![
            line(border, Length::Fill),
            inner,
            line(border, Length::Fill)
        ]
        .height(Length::Shrink),
    )
    .padding(Padding::ZERO.top(tm::FLOAT_BORDER).bottom(tm::FLOAT_BORDER));
    let ends = column![
        line(Length::Fill, border),
        Space::new().height(Length::Fill),
        line(Length::Fill, border),
    ];
    let contoured = stack![sides, ends];
    container(contoured)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::panel(theme))),
            shadow: iced::Shadow {
                color: iced::Color::BLACK.scale_alpha(tm::FLOAT_SHADOW_ALPHA),
                offset: iced::Vector::new(0.0, tm::FLOAT_SHADOW_Y),
                blur_radius: tm::FLOAT_SHADOW_BLUR,
            },
            ..Default::default()
        })
        .into()
}

/// What a toolbar preview's buttons do when picked: the item picked now,
/// and the message a press on an item (its place on the toolbar) sends.
pub struct ItemPick<'p> {
    pub picked: Option<usize>,
    pub on_pick: &'p dyn Fn(usize) -> Message,
    /// The tools shown with an arrow beside them: the lists on the Quick
    /// Access Toolbar.
    pub is_list: &'p dyn Fn(&crate::ui::cui::Tool) -> bool,
}

/// The Customize window's preview of `toolbar`: its buttons in the
/// floating frame's contour and shadow with its default rows, without the
/// grip and the ✕, drawn as on screen but never running what it shows;
/// with a `pick` its buttons are targets to pick, the picked one outlined.
pub fn preview<'a>(
    ctx: &Ctx<'a, '_>,
    toolbar: &Toolbar,
    pick: Option<ItemPick<'_>>,
) -> Element<'a, Message> {
    let (cells, _) = cells(toolbar, ctx.size);
    let cols = super::layout::cols_for_rows(&cells, u16::from(toolbar.rows.max(1)));
    match pick {
        Some(pick) => contour(buttons(ctx, toolbar, cols, Some(&pick))),
        None => crate::ui::kit::inert(contour(buttons(ctx, toolbar, cols, None))),
    }
}

/// One floating toolbar's frame.
fn frame<'a>(ctx: &Ctx<'a, '_>, toolbar: &'a Toolbar, cols: u16) -> Element<'a, Message> {
    let alias = toolbar.alias.clone();
    let framed =
        crate::ui::wrap_bar::PosReport::owned(bounds_id(&toolbar.alias), look(ctx, toolbar, cols));

    // The right and bottom edges reshape the toolbar; a press anywhere
    // else on it brings it to the top and stays off the drawing.
    let edge = |edge: Edge, w: Length, h: Length, cursor| {
        mouse_area(Space::new().width(w).height(h))
            .on_press(Message::Toolbars(Msg::ResizeStart(alias.clone(), edge)))
            .interaction(cursor)
    };
    let reshape: Element<'a, Message> = if toolbar.has_control() {
        Space::new().into()
    } else {
        stack![
            container(edge(
                Edge::Right,
                Length::Fixed(tm::FLOAT_RESIZE),
                Length::Fill,
                iced::mouse::Interaction::ResizingHorizontally,
            ))
            .align_right(Length::Fill),
            container(edge(
                Edge::Bottom,
                Length::Fill,
                Length::Fixed(tm::FLOAT_RESIZE),
                iced::mouse::Interaction::ResizingVertically,
            ))
            .align_bottom(Length::Fill),
        ]
        .into()
    };
    let body = mouse_area(stack![framed, reshape])
        .on_press(Message::Toolbars(Msg::Raise(alias.clone())))
        .interaction(iced::mouse::Interaction::Idle);
    super::menu::menu_on_right_press(Some(alias), body)
}

fn vertical_rule(size: ButtonSize) -> Element<'static, Message> {
    container(thin_line().height(Length::Fill))
        .center_x(Length::Fixed(tm::SEPARATOR))
        .height(tm::button(size))
        .padding([3, 0])
        .into()
}

/// The floating toolbars over `window`, bottom first, each kept on screen.
/// `None` when none floats.
pub fn layer<'a>(ctx: &Ctx<'a, '_>, window: Rectangle) -> Option<Element<'a, Message>> {
    let mut frames: Vec<Element<'a, Message>> = Vec::new();
    for alias in &ctx.layout.z {
        let Some(Placement::Floating { x, y, cols }) = ctx.layout.placement(alias) else {
            continue;
        };
        let Some(toolbar) = ctx.cui.toolbar(alias) else {
            continue;
        };
        let size = frame_size(toolbar, ctx.size, cols);
        let at = clamp_floating(Point::new(x, y), size, window);
        frames.push(
            pin(frame(ctx, toolbar, cols))
                .x(at.x)
                .y(at.y)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        );
    }
    if frames.is_empty() {
        None
    } else {
        Some(
            stack(frames)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        )
    }
}

/// While a toolbar is dragged or reshaped: a layer over everything that
/// follows the pointer and ends the gesture where it is let go.
pub fn gesture_layer(cursor: iced::mouse::Interaction) -> Element<'static, Message> {
    mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_move(|at| Message::Toolbars(Msg::PointerMove(at)))
        .on_release(Message::Toolbars(Msg::PointerUp))
        .interaction(cursor)
        .into()
}
