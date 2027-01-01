//! One panel of the ribbon: its tools, its title strip and its collapsed button.

use super::*;
use iced::widget::column;

/// How a panel shows its title strip.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Strip {
    /// The title strip, with the title.
    Titled,
    /// Panel titles are off: a thin strip without text.
    Thin,
    /// A collapsed or minimized panel's peek: the thin strip, whose click
    /// shows the extra tools inside the peek.
    Peek,
    /// No strip: a peek's panel while its extra tools show under it.
    Bare,
}

/// Add `group`'s tools to `items_row`: the large ones on their own, the small
/// and the medium ones in columns.
fn lay_out_tools<'a>(
    group: &RibbonGroup,
    ctx: &widgets::RenderCtx<'_>,
    items_row: &mut Vec<Element<'a, Message>>,
) {
    let mut small_buf: Vec<Element<Message>> = Vec::new();
    let mut medium_buf: Vec<Element<Message>> = Vec::new();

    let mut tools = group.tools.iter().peekable();
    while let Some(item) = tools.next() {
        // Medium buttons stand in columns of two; a compact panel draws them
        // small, as its large ones.
        let is_medium = !ctx.compact
            && matches!(
                item,
                RibbonItem::MediumTool { .. } | RibbonItem::MediumDropdown { .. }
            );
        if is_medium {
            flush_small_col(&mut small_buf, items_row);
            medium_buf.push(widgets::render_medium(
                item,
                ctx.active_tool,
                ctx.open_dd,
                ctx.last_cmd,
                ctx.state,
            ));
            if medium_buf.len() == 2 {
                flush_small_col(&mut medium_buf, items_row);
            }
            continue;
        }
        flush_small_col(&mut medium_buf, items_row);
        // Dimensions: the small tools after the style / layer lists are their
        // bottom row (Linear, Quick, Continue), not a column of their own.
        if !ctx.compact
            && matches!(
                item,
                RibbonItem::StyleComboGroup {
                    style_key: crate::modules::StyleKey::DimStyle,
                    ..
                }
            )
        {
            flush_small_col(&mut small_buf, items_row);
            let mut below = Vec::new();
            while let Some(next) = tools.next_if(|next| {
                matches!(
                    next,
                    RibbonItem::LabeledTool(_) | RibbonItem::LabeledDropdown { .. }
                )
            }) {
                below.push(widgets::render_row_item(
                    next,
                    ctx.active_tool,
                    ctx.open_dd,
                    ctx.last_cmd,
                    ctx.state,
                ));
            }
            items_row.push(widgets::render_large_with(item, ctx, below));
            continue;
        }
        let is_large = match item {
            RibbonItem::LargeTool(_) | RibbonItem::LargeDropdown { .. } => !ctx.compact,
            RibbonItem::ToolGrid { .. }
            | RibbonItem::LayerComboGroup { .. }
            | RibbonItem::PropertiesGroup { .. }
            | RibbonItem::StyleComboGroup { .. } => true,
            _ => false,
        };

        if is_large {
            flush_small_col(&mut small_buf, items_row);
            items_row.push(render_large(item, ctx));
        } else {
            // A compact panel drops the names before it folds into a button.
            let short = ctx.compact.then(|| widgets::without_name(item));
            small_buf.push(render_small(
                short.as_ref().unwrap_or(item),
                ctx.active_tool,
                ctx.open_dd,
                ctx.last_cmd,
                ctx.state,
            ));
            if small_buf.len() == 3 {
                flush_small_col(&mut small_buf, items_row);
            }
        }
    }
    flush_small_col(&mut medium_buf, items_row);
    flush_small_col(&mut small_buf, items_row);
}

/// Render a single ribbon panel (tools + group label), fixed `TOOL_BAR_H` tall.
/// When `compact`, large tools/dropdowns are drawn as small icon columns and
/// the small ones without their names.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_group<'a>(
    compact: bool,
    group: &RibbonGroup,
    key: &str,
    strip: Strip,
    look: draw_panel::SlideLook,
    follow: bool,
    lead: Vec<Element<'a, Message>>,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    state: widgets::ToggleState<'_>,
    layer_infos: &'a [LayerInfo],
    active_layer: &'a str,
    active_color: Option<AcadColor>,
    active_linetype: &'a str,
    active_lineweight: Option<LineWeight>,
    style_ctx: &StyleContext<'_>,
) -> Element<'a, Message> {
    let ctx = widgets::RenderCtx {
        active_tool,
        open_dd,
        last_cmd,
        state,
        layer_infos,
        active_layer,
        active_color,
        active_linetype,
        active_lineweight,
        style_ctx,
        compact,
    };

    let mut items_row = lead;
    lay_out_tools(group, &ctx, &mut items_row);
    // The Text Editor's Style and Formatting panels, and the Hatch tab's,
    // end with lists and boxes drawn from the open editor or command.
    if let Some(trail) = text_editor::trail(key)
        .or_else(|| hatch_tab::trail(key))
        .or_else(|| image_tab::trail(key))
    {
        items_row.push(trail);
    }

    let tools_el = items_row.into_iter().fold(
        row![]
            .spacing(2)
            .height(Length::Fixed(LARGE_H))
            .align_y(iced::Top),
        |r, e| r.push(e),
    );

    // The tools sit as far from the tool area's top edge as from the title
    // strip's top line, within a pixel.
    let body = container(tools_el).padding(Padding {
        top: metrics::CONTENT_PAD_TOP,
        right: metrics::CONTENT_PAD_SIDE,
        bottom: metrics::CONTENT_PAD_BOTTOM,
        left: metrics::CONTENT_PAD_SIDE,
    });
    let body = body.height(metrics::CONTENT_H);
    let strip_h = match strip {
        Strip::Titled => PANEL_TITLE_H,
        Strip::Thin | Strip::Peek => metrics::THIN_STRIP_H,
        Strip::Bare => 0.0,
    };
    let (title, launcher, press) = if strip_h > 0.0 {
        let title = draw_panel::group_title(group.title, key, look, strip != Strip::Titled);
        (Some(title.row), title.launcher, title.press)
    } else {
        (None, None, None)
    };
    let panel = panel_frame::PanelFrame::new(body.into(), strip_h, launcher)
        .title(title)
        .lit(look == draw_panel::SlideLook::Open)
        .on_press(press);
    // A peek shows the extra tools inside itself.
    if matches!(strip, Strip::Peek | Strip::Bare) {
        return panel.into();
    }
    let Some(extras) = draw_panel::panel_for_group(key) else {
        return panel.into();
    };
    // A panel with a slide-out reports its body, which the slide-out opens
    // under, and where the pointer is, which closes it. While it is open
    // and not pinned, the panel is lit like the slide-out.
    let panel = container(panel).style(move |theme: &Theme| container::Style {
        background: (look == draw_panel::SlideLook::Open)
            .then(|| Background::Color(crate::ui::style::chrome::open_panel(theme))),
        ..Default::default()
    });
    let panel = draw_panel::told_of_pointer(panel, extras.key, follow);
    PosReport::owned(draw_panel::panel_box_id(key), panel).into()
}

/// The icon of a panel's first tool-like item, which its collapsed button and
/// minimized panel button show; digs into the composite groups so
/// Layers/Properties/Styles panels still get an icon.
pub(super) fn first_tool_icon(group: &RibbonGroup) -> Option<IconKind> {
    group.tools.iter().find_map(|it| match it {
        RibbonItem::Tool(t)
        | RibbonItem::LabeledTool(t)
        | RibbonItem::LargeTool(t)
        | RibbonItem::MediumTool { tool: t, .. } => Some(t.icon),
        RibbonItem::Dropdown { icon, .. }
        | RibbonItem::LabeledDropdown { icon, .. }
        | RibbonItem::LargeDropdown { icon, .. }
        | RibbonItem::MediumDropdown { icon, .. } => Some(*icon),
        RibbonItem::PropertiesGroup { match_prop } => Some(match_prop.icon),
        RibbonItem::LayerComboGroup { row2, .. } => row2.first().map(|t| t.icon),
        RibbonItem::StyleComboGroup { rows, .. } => {
            rows.first().and_then(|r| r.first()).map(|t| t.icon)
        }
        RibbonItem::ToolGrid { columns } => columns
            .first()
            .and_then(|column| column.first())
            .map(|tool| tool.icon),
    })
}

/// An auto-collapsed panel: one large button with the icon of the panel's
/// first tool, its title and a ▾, as high as the tool area. A click, or the
/// pointer resting on it, opens the panel's peek under it (`minimized_popup`).
/// In the `tight` step the title wraps onto two lines, so the button is
/// narrower. With panel `titles` the title sits in the strip under the
/// button instead, as on the other panels, and the button keeps its icon
/// and ▾. It lights while one of the panel's tools runs (`holds`) and
/// shows hovered while its peek is `open`.
pub(super) fn collapsed_button<'a>(
    title: &'static str,
    icon: Option<IconKind>,
    titles: bool,
    tight: bool,
    open: bool,
    holds: bool,
) -> Element<'a, Message> {
    let localized_title = t!(title).into_owned();
    let icon: Element<'_, Message> = match icon {
        Some(icon) => make_icon(icon, LARGE_ICON),
        None => Space::new().width(LARGE_ICON).height(LARGE_ICON).into(),
    };
    let label = keytips::label_anchor(
        || keytips::label_id(&keytips::collapsed_anchor(title)),
        text(localized_title.clone())
            .size(PANEL_TITLE_SIZE)
            .align_x(iced::Center)
            .wrapping(if tight {
                iced::advanced::text::Wrapping::Word
            } else {
                iced::advanced::text::Wrapping::None
            }),
    );
    let opener = minimize::Opener::Panel(title);
    let (content, height, strip) = if titles {
        let content = column![icon, crate::ui::icons::dropdown_arrow()];
        // The title opens the peek too, as it did inside the button.
        let strip = mouse_area(container(label).center_y(PANEL_TITLE_H)).on_press(
            Message::RibbonMinimize(minimize::MinimizeMsg::Click(opener)),
        );
        (content, LARGE_H, Some(strip))
    } else {
        let content = column![icon, label, crate::ui::icons::dropdown_arrow()];
        (content, metrics::COLLAPSED_UNTITLED_H, None)
    };
    let content = content.align_x(iced::Center).spacing(metrics::GAP);
    let face = button(content)
        .on_press(Message::RibbonMinimize(minimize::MinimizeMsg::Click(
            opener,
        )))
        .style(move |theme: &Theme, status| {
            let status = if open && !holds {
                button::Status::Hovered
            } else {
                status
            };
            tool_btn_style(theme, holds, status)
        })
        .height(height)
        .padding(Padding {
            top: metrics::LARGE_PAD_TOP,
            ..Padding::from([0.0, metrics::CONTENT_PAD_SIDE])
        });
    let face = if tight && !titles {
        // Narrow: as wide as the title's longest word.
        face.into()
    } else {
        // The title is drawn on one line, so the button is as wide as that
        // line; measured as a wrapping label it overlapped its neighbour.
        automatic_one_line_button(localized_title, face.into())
    };
    let face = mouse_area(face)
        .on_enter(Message::RibbonMinimize(minimize::MinimizeMsg::EnterOpener(
            opener,
        )))
        .on_exit(Message::RibbonMinimize(minimize::MinimizeMsg::LeaveOpener(
            opener,
        )));
    let face: Element<'a, Message> = match strip {
        Some(strip) => {
            let body = container(face).padding(Padding {
                top: metrics::CONTENT_PAD_TOP,
                right: metrics::CONTENT_PAD_SIDE,
                bottom: metrics::CONTENT_PAD_BOTTOM,
                left: metrics::CONTENT_PAD_SIDE,
            });
            let body = body.height(metrics::CONTENT_H).into();
            panel_frame::PanelFrame::new(body, PANEL_TITLE_H, None)
                .title(Some(strip.into()))
                .into()
        }
        None => face.into(),
    };
    keytips::anchor_with(
        || keytips::collapsed_anchor(title),
        PosReport::owned(minimize::opener_id(title), face),
    )
}
