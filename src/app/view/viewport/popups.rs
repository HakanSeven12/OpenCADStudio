//! The menus and lists that open over the viewport.

use super::super::*;
use iced::widget::column;

impl OpenCADStudio {
    /// The menu of a grip, the visibility states of a block and the values of
    /// a table cell.
    pub(super) fn push_grip_menus<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
    ) -> iced::widget::Stack<'a, Message> {
        if tab.is_start {
            return viewport_stack;
        }
        if let Some(popup) = self.grip_edit.grip_popup.as_ref() {
            // Offset the menu by 12 px so the cursor doesn't land on
            // the first item immediately, matching the right-click
            // context menu's "panel below the click point" feel.
            let anchor = iced::Point::new(popup.anchor.x + 12.0, popup.anchor.y + 12.0);
            viewport_stack = viewport_stack
                .push(position_canvas_overlay(anchor, grip_menu_panel(popup)));
        }
        if let Some(popup) = self.block_dialogs.visibility_popup.as_ref() {
            let anchor = iced::Point::new(popup.anchor.x + 12.0, popup.anchor.y + 12.0);
            viewport_stack = viewport_stack
                .push(position_canvas_overlay(anchor, visibility_panel(popup)));
        }
        if let Some(popup) = self.table_edit_ui.table_popup.as_ref() {
            let panel = value_list_panel(popup);
            let (cw, ch) = tab.scene.selection.borrow().view.vp_size;
            let bounds = tab.scene.active_model_tile_bounds(cw, ch);
            if let Some(anchor) = self.table_popup_anchor(i, bounds) {
                viewport_stack = viewport_stack.push(position_canvas_overlay_near_cursor(
                    anchor,
                    command_line_inset_for_tab(self, i),
                    panel,
                ));
            }
        }
        viewport_stack
    }

    /// The list box of overlapping objects, the performance panel and the
    /// right-click menus.
    pub(super) fn push_cursor_menus<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
    ) -> iced::widget::Stack<'a, Message> {
        if self.status_ui.perf_hud {
            viewport_stack = viewport_stack.push(position_canvas_overlay(
                iced::Point::new(12.0, 40.0),
                self.perf_panel(tab),
            ));
        }

        if self.selection_ui.selection_cycling > 0 && self.selection_ui.cycle_candidates.is_none() {
            if let Some(point) = self.selection_cycle_badge(i) {
                let icon = iced::widget::svg::<Theme>(iced::widget::svg::Handle::from_memory(
                    include_bytes!("../../../../assets/icons/status/selcycle.svg").as_slice(),
                ))
                .width(14)
                .height(14);
                let badge: Element<'_, Message> = iced::widget::pin(icon)
                    .position(iced::Point::new(point.x + 13.0, point.y + 13.0))
                    .into();
                viewport_stack = viewport_stack.push(badge);
            }
        }
        // Selection-cycling list box: pick among overlapping objects.
        if let Some(cycle) = &self.selection_ui.cycle_candidates {
            if !tab.is_start && cycle.tab_id == tab.id {
                let items: Vec<crate::ui::popup::cycle_popup::CycleCandidate> = cycle
                    .handles
                    .iter()
                    .filter_map(|&h| {
                        tab.scene.session.document.get_entity(h).map(|e| {
                            let style = crate::scene::view::render::render_style_for_viewport(
                                &tab.scene.session.document,
                                e,
                                None,
                            );
                            crate::ui::popup::cycle_popup::CycleCandidate {
                                handle: h,
                                type_name: crate::entities::traits::entity_type_name(e)
                                    .to_string(),
                                layer: e.common().layer.clone(),
                                color: style.0,
                            }
                        })
                    })
                    .collect();
                if !items.is_empty() {
                    viewport_stack = viewport_stack.push(
                        crate::ui::popup::cycle_popup::cycle_popup_overlay(cycle.point, items),
                    );
                }
            }
        }
        if !tab.is_start {
            viewport_stack = self.push_context_menus(viewport_stack, i, tab);
        }
        viewport_stack
    }

    /// The right-click menu and its quad sibling.
    fn push_context_menus<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
    ) -> iced::widget::Stack<'a, Message> {
        let command_line_inset = command_line_inset_for_tab(self, i);
        // Right-click context menu. Lives inside the viewport stack so
        // the cursor position (canvas-relative) anchors the menu under
        // the cursor instead of drifting into window-relative space.
        let (ctx_pos, highlighted, placed) = {
            let sel = tab.scene.selection.borrow();
            (
                sel.menu.open_at,
                sel.menu.ui.highlighted,
                sel.menu.placed.clone(),
            )
        };
        if let Some(p) = ctx_pos {
            let menu = self.current_context_menu();
            viewport_stack = viewport_stack.push(viewport_context_menu_overlay(
                p,
                command_line_inset,
                &menu,
                highlighted,
                placed,
                self.prefs.context_submenus_beside,
            ));
        }

        // Quad cursor menu — the selection-boundary popup state's quad
        // sibling of the context menu. Its card is pushed after the
        // context-menu panel so, while both would somehow be open, the
        // quad card covers the menu (docs/quad-menu.md §3.5); the push
        // above stays keyed to `open_at` and must not change.
        let quad = tab.scene.selection.borrow().menu.quad.clone();
        if let Some(quad) = quad {
            if self
                .quad_menu.quad_panels
                .first()
                .is_some_and(|panel| !panel.items.is_empty())
            {
                viewport_stack = viewport_stack.push(viewport_quad_overlay(
                    &quad,
                    &self.quad_menu.quad_panels,
                    self.prefs.quad_width as usize,
                    command_line_inset,
                ));
            }
        }
        viewport_stack
    }

    /// Shared performance panel: terminal PERF lines plus the current
    /// tessellation summary. Copy / Clear mirror the command-history panel.
    fn perf_panel(&self, tab: &DocumentTab) -> Element<'_, Message> {
        let s = &tab.scene;
        let render_bar_w = f32::from_bits(
            self.render_menu.render_bar_w.load(std::sync::atomic::Ordering::Relaxed),
        );
        let perf_w = if render_bar_w.is_finite() && render_bar_w > 1.0 {
            render_bar_w
        } else {
            320.0
        };
        let summary = format!(
            "tess {:.1} ms · {} wires · epoch {}",
            s.tessellation.last_tess_ms.get(),
            s.tessellation.last_tess_wires.get(),
            s.epochs.geometry_epoch,
        );
        let trace = crate::perf::snapshot_tail_text(80);
        let trace = if trace.is_empty() {
            t!("No samples yet").into_owned()
        } else {
            trace
        };
        let copy_btn = button(
            row![
                crate::ui::icons::themed_primary(crate::ui::icons::COPY, 11.0),
                text(t!("Copy")).size(11),
            ]
            .spacing(4)
            .align_y(iced::Center),
        )
        .on_press(Message::Perf(PerfMsg::Copy))
        .style(perf_button_style)
        .padding([2, 6]);
        let clear_btn = button(
            row![
                crate::ui::icons::themed_danger(crate::ui::icons::TRASH, 11.0),
                text(t!("Clear")).size(11),
            ]
            .spacing(4)
            .align_y(iced::Center),
        )
        .on_press(Message::Perf(PerfMsg::Clear))
        .style(perf_button_style)
        .padding([2, 6]);
        let header = row![
            text(t!("PERF"))
                .size(12)
                .style(|theme: &Theme| iced::widget::text::Style {
                    color: Some(theme.palette().success.base.color),
                }),
            Space::new().width(iced::Length::Fill),
            copy_btn,
            clear_btn,
        ]
        .spacing(6)
        .align_y(iced::Center);
        let log = scrollable(text(trace).size(11))
            .height(iced::Length::Fixed(220.0))
            .width(iced::Length::Fill);
        container(
            column![
                header,
                text(summary)
                    .size(11)
                    .style(|theme: &Theme| iced::widget::text::Style {
                        color: Some(theme.palette().success.base.color),
                    }),
                log,
            ]
            .spacing(5),
        )
        .width(iced::Length::Fixed(perf_w))
        .padding(6)
        .style(|_: &Theme| container::Style {
            background: None,
            border: Border::default(),
            ..Default::default()
        })
        .into()
    }
}

/// The look of the performance panel's buttons.
fn perf_button_style(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.palette();
    let pair = if matches!(status, button::Status::Hovered) {
        palette.background.strong
    } else {
        palette.background.weak
    };
    button::Style {
        background: Some(Background::Color(pair.color)),
        text_color: pair.text,
        border: Border {
            color: palette.background.neutral.color,
            width: 1.0,
            radius: 3.0.into(),
        },
        ..Default::default()
    }
}

/// The rows of a grip's menu.
fn grip_menu_panel(popup: &crate::app::GripPopup) -> Element<'_, Message> {
    let labels: Vec<String> = popup
        .items
        .iter()
        .map(|item| {
            let (mark, raw) = item
                .label
                .strip_prefix("✓ ")
                .map_or(("", item.label), |raw| ("✓ ", raw));
            format!("{mark}{}", crate::i18n::translate(raw))
        })
        .collect();
    let max_len = labels
        .iter()
        .map(|label| label.chars().count())
        .max()
        .unwrap_or(8) as f32;
    let row_w = max_len * 7.0 + 24.0;
    let mut col = column![].spacing(0).width(iced::Length::Fixed(row_w));
    for (idx, label) in labels.into_iter().enumerate() {
        let is_sel = idx == popup.selected;
        let btn = button(text(label).size(12))
            .on_press(Message::Grip(GripMsg::MenuPick(idx)))
            .padding([3, 10])
            .width(Fill)
            .style(move |theme: &Theme, status| {
                let palette = theme.palette();
                let pair = match (is_sel, status) {
                    (true, _) => Some(palette.primary.strong),
                    (_, iced::widget::button::Status::Hovered) => {
                        Some(palette.background.strong)
                    }
                    _ => None,
                };
                iced::widget::button::Style {
                    background: pair.map(|p| Background::Color(p.color)),
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: 0.0.into(),
                    },
                    text_color: pair
                        .map(|p| p.text)
                        .unwrap_or(palette.background.base.text),
                    ..Default::default()
                }
            });
        col = col.push(btn);
    }
    container(col).padding(2).style(|theme: &Theme| {
        let palette = theme.palette();
        container::Style {
            background: Some(Background::Color(palette.background.weak.color)),
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        }
    })
    .into()
}

/// The visibility states of a dynamic block, the current one checked.
fn visibility_panel(popup: &crate::app::visibility::VisibilityPopup) -> Element<'_, Message> {
    let max_len = popup
        .items
        .iter()
        .map(|s| s.chars().count())
        .max()
        .unwrap_or(4) as f32;
    // +2 chars for the leading "✓ " / "  " marker column.
    let row_w = (max_len + 2.0) * 7.0 + 24.0;
    let mut col = column![].spacing(0).width(iced::Length::Fixed(row_w));
    for (idx, name) in popup.items.iter().enumerate() {
        let is_cur = popup.current == Some(idx);
        let mark: Element<'_, Message> = if is_cur {
            crate::ui::icons::themed_check_cell(true)
        } else {
            Space::new().width(11).into()
        };
        let btn = button(
            row![container(mark).width(16), text(name).size(12),]
                .spacing(2)
                .align_y(iced::Center),
        )
        .on_press(Message::BlockStatePick(BlockStatePickMsg::VisibilityPick(idx)))
        .padding([3, 10])
        .width(Fill)
        .style(move |theme: &Theme, status| {
            let palette = theme.palette();
            iced::widget::button::Style {
                background: matches!(status, iced::widget::button::Status::Hovered)
                    .then_some(Background::Color(palette.primary.weak.color)),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 0.0.into(),
                },
                text_color: palette.background.base.text,
                ..Default::default()
            }
        });
        col = col.push(btn);
    }
    container(iced::widget::scrollable(col).height(iced::Length::Shrink))
        .height(iced::Length::Fit.max(360.0))
        .padding(2)
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }
        })
    .into()
}
