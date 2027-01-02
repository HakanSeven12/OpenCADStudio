//! The right-click menu and the quad menu at the cursor.

use super::*;

/// Horizontal inset so the pointer rests inside the default row, not on the
/// panel's border, when the menu opens.
const MENU_CURSOR_INSET_X: f32 = 24.0;

/// Width of the icon gutter every row reserves so labels line up whether or
/// not the row carries a glyph (object snaps, command icons).
const MENU_GUTTER_W: f32 = 18.0;

const MENU_ICON_SIZE: f32 = km::ROW_ICON;

/// Trailing check mark of checked rows; sits in the submenu caret column.
const MENU_CHECK_SIZE: f32 = km::BAR_ICON;

/// The gutter cell: the row's glyph, faded with a disabled row, or empty
/// space of the same width.
fn context_menu_gutter(icon: Option<MenuIcon>, enabled: bool) -> Element<'static, Message> {
    use crate::ui::icons;
    let chrome = |bytes| {
        if enabled {
            icons::themed::<Message>(bytes, MENU_ICON_SIZE)
        } else {
            icons::themed_disabled::<Message>(bytes, MENU_ICON_SIZE)
        }
    };
    let cell: Element<'static, Message> = match icon {
        Some(MenuIcon::Snap(t)) => chrome(icons::osnap(t)),
        Some(MenuIcon::Mtp) => chrome(icons::mtp_icon()),
        Some(MenuIcon::Chrome(bytes)) => chrome(bytes),
        Some(MenuIcon::Tool(bytes)) if enabled => icons::semantic(bytes, MENU_ICON_SIZE),
        Some(MenuIcon::Tool(bytes)) => icons::semantic_disabled(bytes, MENU_ICON_SIZE),
        None => iced::widget::Space::new()
            .width(MENU_ICON_SIZE)
            .height(MENU_ICON_SIZE)
            .into(),
    };
    container(cell)
        .width(Length::Fixed(MENU_GUTTER_W))
        .align_x(iced::Center)
        .align_y(iced::Center)
        .into()
}

/// Render the right-click context menu (rows from
/// `ui::popup::context_menu::build_context_menu`). The panel is placed so the
/// default row sits under the pointer: right-click then left-click in place
/// completes the step without moving the mouse (commercial solutions anchor their shortcut
/// menu the same way). `highlighted` is the keyboard highlight, if any.
pub(in crate::app) fn viewport_context_menu_overlay(
    pos: iced::Point,
    bottom_inset: f32,
    menu: &ContextMenu,
    highlighted: Option<usize>,
    placed: MenuPlacement,
    beside: bool,
) -> Element<'static, Message> {
    // The kit menu's separator: a hairline centred in the separator
    // height the model counts (`MENU_SEP_H`).
    let sep = || crate::ui::kit::menu::entry(crate::ui::kit::menu::Item::Separator);

    // Index into `menu.selectable()` of the row being rendered, so the
    // keyboard highlight lands on the same row the model counts.
    let mut sel_idx = 0usize;
    let mut items: Vec<Element<'static, Message>> = Vec::new();
    // With `beside`, the open submenu's entries: drawn in a flyout next to
    // the menu instead of inside it under their row.
    let mut flyout: Vec<Element<'static, Message>> = Vec::new();

    for row in &menu.rows {
        match row {
            MenuRow::Item(item) => {
                let is_hl = highlighted == Some(sel_idx);
                items.push(context_menu_row(item, 0.0, is_hl));
                sel_idx += 1;
            }
            MenuRow::Separator => items.push(sep()),
            MenuRow::Submenu {
                id,
                label,
                icon,
                items: children,
                open,
                mnemonic,
            } => {
                let enabled = !children.is_empty();
                // Beside the menu, an open submenu's row stays lit while
                // its flyout shows.
                let is_hl = highlighted == Some(sel_idx) || (beside && *open && enabled);
                let caret = if !enabled {
                    crate::ui::icons::themed_disabled_arrow_right(km::CARET)
                } else if *open && !beside {
                    crate::ui::icons::themed_arrow_down(km::CARET)
                } else {
                    crate::ui::icons::themed_arrow_right(km::CARET)
                };
                let content = row![
                    context_menu_gutter(*icon, enabled),
                    context_menu_label(
                        label,
                        crate::ui::popup::context_menu::header_letter(label, *mnemonic),
                        false,
                        enabled,
                    ),
                    iced::widget::Space::new().width(Fill),
                    caret,
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Center);
                let mut btn = button(content)
                    .padding(iced::Padding {
                        top: 0.0,
                        right: km::MENU_PAD_X,
                        bottom: 0.0,
                        left: km::TOOL_GAP,
                    })
                    .width(Fill)
                    .height(Length::Fixed(MENU_ROW_H))
                    .style(move |theme: &Theme, status| {
                        context_menu_row_style(theme, status, is_hl)
                    });
                if enabled {
                    btn = btn.on_press(Message::ContextMenu(ContextMenuMsg::SubmenuToggle(*id)));
                }
                items.push(btn.into());
                sel_idx += 1;
                if *open {
                    for child in children {
                        let is_hl = highlighted == Some(sel_idx);
                        if beside {
                            flyout.push(context_menu_row(child, 0.0, is_hl));
                        } else {
                            items.push(context_menu_row(child, km::INDENT, is_hl));
                        }
                        sel_idx += 1;
                    }
                }
            }
        }
    }

    let menu_col = column(items).spacing(0).width(Length::Fill);
    let menu_col = scrollable(menu_col)
        .height(Length::Shrink)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(km::SCROLL_THUMB_W)
                .scroller_width(km::SCROLL_THUMB_W),
        ))
        .style(crate::ui::kit::scroll_style);

    // The kit menu's frame.
    let panel = container(menu_col)
        .style(crate::ui::kit::menu::frame_style)
        .padding(crate::ui::kit::menu::inset(MENU_PAD_TOP))
        .width(Length::Fixed(menu.width));

    // Shift the panel so the default row's centre line is under the pointer.
    let offset = Vector::new(
        -MENU_CURSOR_INSET_X,
        -(menu.default_row_y() + MENU_ROW_H * 0.5),
    );
    let fitted = placed.get();
    let main = position_canvas_overlay_placed(
        pos,
        bottom_inset,
        offset,
        placed,
        crate::ui::kit::menu::keep_pointer(panel),
    );
    let Some(row_y) = menu.open_submenu_row_y().filter(|_| !flyout.is_empty()) else {
        return main;
    };
    // The flyout's first entry lines up with its submenu's row. It opens
    // from where the menu was fitted: a submenu opens after the menu is
    // shown, so that spot is known.
    let at = fitted.unwrap_or(pos + offset);
    let frame = crate::ui::kit::menu::inset(MENU_PAD_TOP);
    let flyout_panel = container(column(flyout).spacing(0).width(Length::Fill))
        .style(crate::ui::kit::menu::frame_style)
        .padding(frame)
        .width(Length::Fixed(menu.width));
    let overlap = km::line();
    let anchor = iced::Point::new(at.x + menu.width - overlap, at.y + row_y - frame.top);
    iced::widget::stack![
        main,
        position_menu_flyout(
            anchor,
            bottom_inset,
            menu.width - overlap,
            crate::ui::kit::menu::keep_pointer(flyout_panel),
        ),
    ]
    .into()
}

/// A row's label with the letter that picks it underlined, by a line of its
/// own: the label stays one text, which is found by its words.
fn context_menu_label(
    label: &str,
    letter: Option<char>,
    bold: bool,
    enabled: bool,
) -> Element<'static, Message> {
    use crate::ui::style::text_metrics::width;
    // Rows have a fixed height: a long label must not wrap onto the next
    // row (#2170).
    let words = text(label.to_string())
        .size(ui_text::UI)
        .line_height(ui_text::line())
        .wrapping(iced::widget::text::Wrapping::None)
        .font(iced::Font {
            weight: if bold {
                iced::font::Weight::Bold
            } else {
                iced::font::Weight::Normal
            },
            ..iced::Font::DEFAULT
        });
    let Some(at) = crate::ui::popup::context_menu::letter_at(label, letter) else {
        return words.into();
    };
    let end = at + label[at..].chars().next().map_or(0, char::len_utf8);
    let before = width(&label[..at], ui_text::UI, bold);
    let wide = width(&label[..end], ui_text::UI, bold) - before;
    let line = container(iced::widget::Space::new())
        .width(Length::Fixed(wide))
        .height(Length::Fixed(km::line()))
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(if enabled {
                chrome::text(theme)
            } else {
                chrome::muted(theme)
            })),
            ..Default::default()
        });
    let line = container(line).padding(iced::Padding {
        top: ui_text::snap_px(ui_text::UI_LINE / 2.0 + ui_text::UI * km::UNDERLINE_BELOW),
        left: before,
        ..iced::Padding::ZERO
    });
    crate::ui::kit::marked(words, line)
}

/// One menu row: label (bold for the default row), the keyword hint
/// right-aligned and dimmed, and a check mark in the trailing column (where
/// submenu headers draw their caret) when checked, so checked labels stay
/// aligned with the others. Disabled rows render without a press handler and
/// with faded text and icons.
fn context_menu_row(item: &MenuItem, indent: f32, highlighted: bool) -> Element<'static, Message> {
    let enabled = item.enabled;
    let label_text = context_menu_label(&item.label, item.mnemonic, item.default, enabled);
    let mut content = row![context_menu_gutter(item.icon, enabled), label_text]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
    if let Some(hint) = item.hint.as_ref() {
        // Muted, as a kit menu item's shortcut.
        content = content.push(iced::widget::Space::new().width(Fill)).push(
            text(hint.clone())
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .style(move |theme: &Theme| iced::widget::text::Style {
                    color: Some(if enabled {
                        chrome::muted(theme)
                    } else {
                        chrome::muted(theme).scale_alpha(0.6)
                    }),
                }),
        );
    }
    if item.checked {
        if item.hint.is_none() {
            content = content.push(iced::widget::Space::new().width(Fill));
        }
        content = content.push(if enabled {
            crate::ui::icons::themed(crate::ui::icons::CHECK, MENU_CHECK_SIZE)
        } else {
            crate::ui::icons::themed_disabled(crate::ui::icons::CHECK, MENU_CHECK_SIZE)
        });
    }
    let mut btn = button(content)
        .padding(iced::Padding {
            top: 0.0,
            right: km::MENU_PAD_X,
            bottom: 0.0,
            left: km::TOOL_GAP + indent,
        })
        .width(Fill)
        .height(Length::Fixed(MENU_ROW_H))
        .style(move |theme: &Theme, status| context_menu_row_style(theme, status, highlighted));
    if enabled {
        btn = btn.on_press(Message::ContextMenu(ContextMenuMsg::Pick(item.action.clone())));
    }
    btn.into()
}

/// Row colours, the kit menu's: the keyboard highlight and the hovered
/// row lit with `hover`, disabled rows muted.
fn context_menu_row_style(
    theme: &Theme,
    status: button::Status,
    highlighted: bool,
) -> button::Style {
    let lit = highlighted || matches!(status, button::Status::Hovered | button::Status::Pressed);
    let (background, text_color) = match status {
        button::Status::Disabled => (None, chrome::muted(theme)),
        _ if lit => (
            Some(Background::Color(chrome::hover(theme))),
            chrome::text(theme),
        ),
        _ => (None, chrome::text(theme)),
    };
    button::Style {
        background,
        text_color,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

/// Render the quad cursor menu (panels from
/// `ui::popup::quad_menu::quad_panels_for_target`) on its anchor and a
/// full-viewport click catcher: collapsed the single default-command tile,
/// expanded the panel card with its tab strip, the default icon always under
/// the pointer, so a follow-up click in place launches the command with the
/// same cursor discipline as the context menu. The catcher sits *below* the
/// card: an outside press closes the quad (docs/quad-menu.md §3.5).
pub(in crate::app) fn viewport_quad_overlay<'a>(
    quad: &QuadUi,
    panels: &[QuadPanel],
    quad_width: usize,
    bottom_inset: f32,
) -> Element<'a, Message> {
    use crate::ui::popup::quad_overlay;

    // Collapsed the quad is one tile; expanded the pinned panel card. An
    // empty primary panel (nothing applicable) has nothing to show.
    let quad_element = if quad.expanded {
        Some(quad_overlay::quad_expanded_card(quad, panels, quad_width))
    } else {
        panels.first().and_then(|panel| {
            panel
                .items
                .first()
                .map(|item| quad_overlay::quad_collapsed_tile(item, &panel.id))
        })
    };

    // The hover quad opens on its own beside the cursor: it catches no clicks
    // and sits up and right of the pointer, so the hovered object can still
    // be clicked, and it closes when the cursor leaves for elsewhere.
    if quad.mode == crate::ui::popup::quad_menu::QuadMode::Hover {
        let Some(content) = quad_element else {
            return iced::widget::Space::new().into();
        };
        let gap = quad_overlay::QUAD_HOVER_GAP;
        let offset = if quad.expanded {
            Vector::new(
                gap - quad_overlay::QUAD_PANEL_PAD,
                -(gap + quad_overlay::QUAD_TILE + quad_overlay::QUAD_PANEL_PAD),
            )
        } else {
            Vector::new(gap, -(gap + quad_overlay::QUAD_TILE))
        };
        return position_canvas_overlay_clamped(quad.anchor, bottom_inset, offset, content);
    }

    let catcher = mouse_area(
        container(iced::widget::Space::new().width(Fill).height(Fill))
            .width(Fill)
            .height(Fill),
    )
    .on_press(Message::Quad(QuadMsg::Close))
    .on_right_press(Message::Quad(QuadMsg::Close));

    let Some(content) = quad_element else {
        // No commands at all: the catcher alone lets the next click close it.
        return catcher.into();
    };

    // Keep the default icon's centre under the pointer: the grid pad plus
    // the half tile (collapsed just the half tile).
    let half_tile = quad_overlay::QUAD_TILE * 0.5;
    let offset = if quad.expanded {
        Vector::new(
            -(quad_overlay::QUAD_PANEL_PAD + half_tile),
            -(quad_overlay::QUAD_PANEL_PAD + half_tile),
        )
    } else {
        Vector::new(-half_tile, -half_tile)
    };
    stack![
        catcher,
        position_canvas_overlay_clamped(quad.anchor, bottom_inset, offset, content)
    ]
    .into()
}

#[cfg(test)]
mod quad_view_tests {
    use crate::ui::messages::ViewportMsg;
    use super::*;
    use crate::ui::popup::quad_menu::{QuadIcon, QuadItem, QuadMode};

    fn quad_item(label: &str, command: &str) -> QuadItem {
        QuadItem {
            label: label.to_string(),
            command: command.to_string(),
            // Distinct two-letter glyph per item so the sim can find each
            // tile by its own text: the label itself only renders inside
            // the bottom tooltip.
            icon: QuadIcon::Glyph(label.chars().take(2).collect::<String>().to_uppercase()),
        }
    }

    fn quad_panels() -> Vec<QuadPanel> {
        vec![QuadPanel {
            id: "quad.primary".to_string(),
            label: String::new(),
            items: vec![quad_item("Move", "MOVE"), quad_item("Copy", "COPY")],
            applies_to: Vec::new(),
        }]
    }

    fn collapsed_quad() -> Element<'static, Message> {
        let quad = QuadUi::open(iced::Point::new(300.0, 225.0), QuadMode::Selection);
        viewport_quad_overlay(&quad, &quad_panels(), 6, 60.0)
    }

    fn expanded_quad() -> Element<'static, Message> {
        let mut quad = QuadUi::open(iced::Point::new(300.0, 225.0), QuadMode::Selection);
        quad.expanded = true;
        viewport_quad_overlay(&quad, &quad_panels(), 6, 60.0)
    }

    /// Press (down + up) at canvas point `at` over the given quad overlay on
    /// a viewport with a passive click surface underneath.
    fn press_at(overlay: Element<'static, Message>, at: iced::Point) -> Vec<Message> {
        let underlay =
            mouse_area(Space::new().width(Fill).height(Fill)).on_press(Message::Viewport(ViewportMsg::LeftPress));
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(600.0, 450.0),
            stack![underlay, overlay],
        );
        ui.point_at(at);
        ui.simulate([Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Left,
        ))]);
        ui.simulate([Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        ))]);
        ui.into_messages().collect()
    }

    /// The glyph text of a quad tile, with its visible bounds, for
    /// geometry asserts.
    fn find_tile(
        ui: &mut iced_test::simulator::Simulator<'static, Message>,
        glyph: &str,
    ) -> iced::Rectangle {
        ui.find(glyph)
            .expect("tile glyph is in the tree")
            .visible_bounds()
            .expect("tile glyph is visible")
    }

    #[test]
    fn collapsed_quad_default_tile_picks_in_place_and_expands_on_hover() {
        // The collapsed tile is centred on the anchor: its glyph text sits
        // there, and clicking through (the sim's own click; the tile's
        // bottom tooltip never intercepts) launches the default command in
        // place, expanding the card. Nothing leaks into the viewport.
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(600.0, 450.0),
            collapsed_quad(),
        );
        let bounds = find_tile(&mut ui, "MO");
        assert_eq!(
            (
                bounds.x + bounds.width / 2.0,
                bounds.y + bounds.height / 2.0
            ),
            (300.0, 225.0),
            "the collapsed tile's glyph is centred on the anchor"
        );
        // A real cursor move at the resting anchor enters the tile first
        // (the sim's cursor starts unavailable; point_at arms it), then the
        // click picks the default command in place.
        ui.point_at(iced::Point::new(300.0, 225.0));
        ui.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: iced::Point::new(300.0, 225.0),
        })]);
        ui.click("MO").expect("MO button should be clickable");
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(messages
            .iter()
            .any(|m| matches!(m, Message::Quad(QuadMsg::Expand(true)))));
        assert!(messages.iter().any(|m| matches!(
            m,
            Message::Quad(QuadMsg::Pick { panel_id, item_index: 0 }) if panel_id == "quad.primary"
        )));
        assert!(!messages
            .iter()
            .any(|m| matches!(m, Message::Viewport(ViewportMsg::LeftPress))));
    }

    #[test]
    fn expanded_quad_grid_tiles_pick_with_panel_id_and_index() {
        // Grid order left-to-right: the second tile sits a tile plus the
        // gap to the right of the anchor-centred first tile. The sim clicks
        // the second tile's own glyph text.
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(600.0, 450.0),
            expanded_quad(),
        );
        let second = find_tile(&mut ui, "CO");
        assert_eq!(
            second.x + second.width / 2.0,
            300.0
                + crate::ui::popup::quad_overlay::QUAD_TILE
                + crate::ui::popup::quad_overlay::QUAD_TILE_GAP,
            "the second tile's glyph centres a tile plus a gap right of the anchor"
        );
        ui.click("CO").expect("CO button should be clickable");
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(messages.iter().any(|m| matches!(
            m,
            Message::Quad(QuadMsg::Pick { panel_id, item_index: 1 }) if panel_id == "quad.primary"
        )));
    }

    #[test]
    fn hover_quad_sits_beside_the_cursor_and_catches_no_click() {
        // The hover quad opens unasked: its tile goes up and right of the
        // cursor, so a click on the hovered object reaches the drawing.
        use crate::ui::popup::quad_overlay::{QUAD_HOVER_GAP, QUAD_TILE};
        let hover = || {
            let quad = QuadUi::open(iced::Point::new(300.0, 225.0), QuadMode::Hover);
            viewport_quad_overlay(&quad, &quad_panels(), 6, 60.0)
        };
        let at_cursor = press_at(hover(), iced::Point::new(300.0, 225.0));
        assert!(
            !at_cursor.iter().any(|m| matches!(m, Message::Quad(_))),
            "{at_cursor:?}"
        );
        let middle = QUAD_HOVER_GAP + QUAD_TILE * 0.5;
        let on_tile = press_at(hover(), iced::Point::new(300.0 + middle, 225.0 - middle));
        assert!(
            on_tile
                .iter()
                .any(|m| matches!(m, Message::Quad(QuadMsg::Pick { .. }))),
            "{on_tile:?}"
        );
    }

    #[test]
    fn quad_outside_press_closes() {
        let messages = press_at(collapsed_quad(), iced::Point::new(40.0, 40.0));
        assert!(messages
            .iter()
            .any(|m| matches!(m, Message::Quad(QuadMsg::Close))));
        assert!(!messages
            .iter()
            .any(|m| matches!(m, Message::Quad(QuadMsg::Pick { .. }))));
    }

    #[test]
    fn expanded_quad_card_hugs_the_grid() {
        // The overlay is a full-viewport layer (click catcher + card); the
        // card itself must be sized to its content — the grid's columns
        // (tile + gap) plus the two panel pads — not stretch its panel
        // background across the whole screen.
        let items = quad_panels().first().expect("primary panel").items.len();
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(600.0, 450.0),
            expanded_quad(),
        );
        let bounds = ui
            .find(iced::widget::Id::new("quad-expanded-card"))
            .expect("the expanded card is in the tree")
            .visible_bounds()
            .expect("the expanded card is visible");
        use crate::ui::popup::quad_overlay::{QUAD_PANEL_PAD, QUAD_TILE, QUAD_TILE_GAP};
        // One row of `min(cols, items)` tiles: widths (tile + gap) minus the
        // trailing gap, then the two pads around the grid.
        let expected = items.min(6) as f32 * (QUAD_TILE + QUAD_TILE_GAP) - QUAD_TILE_GAP
            + 2.0 * QUAD_PANEL_PAD;
        assert_eq!(
            bounds.width, expected,
            "the card hugs the icon grid plus padding (quad_width=6)"
        );
        assert!(
            bounds.width < 300.0,
            "the card must not stretch across the viewport"
        );
    }
}

#[cfg(test)]
mod submenu_beside_tests {
    use super::*;
    use crate::ui::popup::context_menu::{build_context_menu, MenuContext, SubmenuId};
    use iced_test::simulator::Simulator;

    /// Bounds of the "From" row (a Snap Overrides entry) and of the menu's
    /// first row, with Snap Overrides open, its entries inside the menu or
    /// beside it.
    fn rows(beside: bool) -> (Rectangle, Rectangle) {
        let _guard = crate::headless_ui_lock();
        let ctx = MenuContext::Command {
            options: Vec::new(),
            has_point_step: true,
            recent_inputs: Vec::new(),
        };
        let main = crate::ui::cui::main_cui();
        let closed = build_context_menu(main, &ctx, &|_| true, &str::to_string, None, None);
        let open = build_context_menu(main, &ctx, &|_| true, &str::to_string, Some(SubmenuId::SnapOverrides), None);
        let first = match &closed.rows[0] {
            MenuRow::Item(item) => item.label.clone(),
            MenuRow::Submenu { label, .. } => label.clone(),
            MenuRow::Separator => unreachable!(),
        };
        let placed = MenuPlacement::default();
        placed.set(Some(iced::Point::new(200.0, 100.0)));
        let size = Size::new(1200.0, 900.0);
        let view = viewport_context_menu_overlay(
            iced::Point::new(200.0, 100.0),
            34.0,
            &open,
            None,
            placed,
            beside,
        );
        let mut ui = Simulator::with_size(Default::default(), size, view);
        let from = ui.find("From").expect("the From row").bounds();
        let first = ui.find(first).expect("the first row").bounds();
        (from, first)
    }

    /// Beside the menu, a submenu's entries open right of it and the menu
    /// keeps its place; inside it, they are under their row.
    #[test]
    fn submenus_open_beside_the_menu_or_inside_it() {
        let (from, first) = rows(true);
        assert!(from.x > first.x + 100.0, "beside: From at {from:?}, menu at {first:?}");
        let (from, first) = rows(false);
        assert!(
            (from.x - first.x).abs() < 40.0 && from.y > first.y,
            "inside: From at {from:?}, menu at {first:?}"
        );
    }
}
