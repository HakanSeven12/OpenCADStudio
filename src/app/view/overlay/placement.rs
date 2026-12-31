//! Panels placed at a point of the drawing and kept inside its safe area.

use super::*;

pub(in crate::app) fn position_canvas_overlay<'a>(
    anchor: iced::Point,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    iced::widget::pin(iced::widget::opaque(panel))
        .position(iced::Point::new(anchor.x.max(0.0), anchor.y.max(0.0)))
        .into()
}

/// Position a cursor-anchored panel inside the drawing's safe rectangle. The
/// panel is laid out first, so edge flipping uses its actual translated size
/// instead of estimates. `bottom_inset` reserves overlaid controls such as the
/// command line.
///
/// `offset` shifts the preferred placement from the anchor before the fit /
/// flip logic runs (e.g. to put a specific row of a menu under the pointer).
/// When the shifted panel does not fit it flips to the other side of the
/// *original* anchor, so the pointer never ends up over an unintended row.
pub(in crate::app) fn position_canvas_overlay_clamped<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    offset: Vector,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClampedPin {
        side: Side::default(),
        content: iced::widget::opaque(panel),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 0.0,
        offset,
        passive: false,
        placed: None,
        seen: None,
        flyout_back: None,
    })
}

/// As [`position_canvas_overlay_clamped`], fitted once: the spot is kept in
/// `placed` and later layouts reuse it, moving the panel only as far as it
/// must to stay inside the safe area. When the panel grows (a submenu
/// opened) it keeps its top and becomes as tall as the room below it allows,
/// its rows scrolling inside it, so nothing under the pointer moves.
pub(in crate::app) fn position_canvas_overlay_placed<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    offset: Vector,
    placed: MenuPlacement,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClampedPin {
        side: Side::default(),
        content: iced::widget::opaque(panel),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 0.0,
        offset,
        passive: false,
        placed: Some(placed),
        seen: None,
        flyout_back: None,
    })
}

/// A submenu's flyout: its top at `anchor` (the menu's right edge, at the
/// submenu's row), or left of the menu (`back` wide) when the right side
/// has no room; moved up only as far as it must to stay on screen.
pub(super) fn position_menu_flyout<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    back: f32,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClampedPin {
        side: Side::default(),
        content: iced::widget::opaque(panel),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 0.0,
        offset: Vector::ZERO,
        passive: false,
        placed: None,
        seen: None,
        flyout_back: Some(back),
    })
}

/// Keep a floating panel close to the cursor without letting it cover the
/// pointer or leave the drawing's safe rectangle.
pub(in crate::app) fn position_canvas_overlay_near_cursor<'a>(
    cursor: iced::Point,
    bottom_inset: f32,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    position_box_near_cursor(cursor, bottom_inset, 12.0, Side::default(), None, None, panel)
}

/// [`position_canvas_overlay_near_cursor`], `gap` away at `side`. With
/// `placed` it stays where it was first fitted; `seen` is told where it is.
pub(in crate::app) fn position_box_near_cursor<'a>(
    cursor: iced::Point,
    bottom_inset: f32,
    gap: f32,
    side: Side,
    placed: Option<MenuPlacement>,
    seen: Option<MenuPlacement>,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClampedPin {
        side,
        content: iced::widget::opaque(panel),
        anchor: cursor,
        bottom_inset: bottom_inset.max(0.0),
        gap,
        offset: Vector::ZERO,
        passive: false,
        placed,
        seen,
        flyout_back: None,
    })
}

/// The side of the cursor a box opens at when there is room; without, it goes
/// to the other side.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::app) struct Side {
    pub left: bool,
    pub above: bool,
}

pub(super) struct ClampedPin<'a> {
    pub(super) side: Side,
    pub(super) content: Element<'a, Message>,
    pub(super) anchor: iced::Point,
    pub(super) bottom_inset: f32,
    pub(super) gap: f32,
    /// Preferred placement shift from the anchor (applied before fitting).
    pub(super) offset: Vector,
    /// Readouts prefer above the cursor and never participate in input.
    pub(super) passive: bool,
    /// Where the popup was first fitted: once set, it stays there.
    pub(super) placed: Option<MenuPlacement>,
    /// Where the box is, told to whoever asks; it does not hold it there.
    pub(super) seen: Option<MenuPlacement>,
    /// A submenu flyout: the width of the menu it opens from, to open on
    /// its left when the right side has no room.
    pub(super) flyout_back: Option<f32>,
}

impl Widget<Message, Theme, iced::Renderer> for ClampedPin<'_> {
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        self.content.as_widget_mut().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        const MARGIN: f32 = 4.0;

        let max = limits.max();
        let safe = Size::new(
            (max.width - MARGIN * 2.0).max(0.0),
            (max.height - self.bottom_inset - MARGIN * 2.0).max(0.0),
        );
        let mut node = self.content.as_widget_mut().layout(
            tree,
            renderer,
            &layout::Limits::new(Size::ZERO, safe),
        );
        let content = node.size();
        let bottom_inset = self.bottom_inset;

        let max_x = (max.width - MARGIN - content.width).max(MARGIN);
        let right = self.anchor.x + self.gap + self.offset.x;
        let left = self.anchor.x - self.gap - content.width;
        let x = if right <= max_x && !(self.side.left && left >= MARGIN) {
            right.max(MARGIN)
        } else if left >= MARGIN {
            left
        } else {
            max_x
        };

        let max_y = (max.height - bottom_inset - MARGIN - content.height).max(MARGIN);
        let below = self.anchor.y + self.gap + self.offset.y;
        let above = self.anchor.y - self.gap - content.height;
        let y = if (self.passive || self.side.above) && above >= MARGIN && above <= max_y {
            above
        } else if below <= max_y {
            below.max(MARGIN)
        } else if above >= MARGIN {
            above
        } else {
            max_y
        };

        // A cursor over the command-line inset can put even the "above"
        // candidate below the safe area. Keep this passive readout inside it.
        let y = if self.passive { y.min(max_y) } else { y };
        // A placed popup keeps its first spot (#194: it jumped when the
        // notifications above the command line faded). Grown taller than
        // the room below it (a submenu opened near the bottom), it keeps its
        // top and is cut to that room, its rows scrolling inside it: moving
        // it up put another row under the pointer, so the next click picked
        // the wrong one (#334). Only with less than a few rows of room left
        // does it move up.
        const MIN_ROOM: f32 = 96.0;
        let (x, y) = match self.placed.as_ref() {
            Some(placed) => match placed.get() {
                Some(at) => {
                    let x = at.x.min(max_x).max(MARGIN);
                    let room = max.height - bottom_inset - MARGIN - at.y;
                    if content.height <= room || room < MIN_ROOM {
                        (x, at.y.min(max_y).max(MARGIN))
                    } else {
                        node = self.content.as_widget_mut().layout(
                            tree,
                            renderer,
                            &layout::Limits::new(Size::ZERO, Size::new(safe.width, room)),
                        );
                        (x, at.y.max(MARGIN))
                    }
                }
                None => {
                    placed.set(Some(iced::Point::new(x, y)));
                    (x, y)
                }
            },
            None => (x, y),
        };
        if let Some(seen) = &self.seen {
            seen.set(Some(iced::Point::new(x, y)));
        }
        // A flyout opens right of its menu, or left of it when there is no
        // room; it keeps its row's height and moves up only as far as it
        // must, so the menu it opens from never moves (#334).
        let (x, y) = match self.flyout_back {
            Some(back) => {
                let right = self.anchor.x;
                let left = self.anchor.x - back - content.width;
                let x = if right <= max_x {
                    right
                } else if left >= MARGIN {
                    left
                } else {
                    max_x
                };
                (x, self.anchor.y.min(max_y).max(MARGIN))
            }
            None => (x, y),
        };
        node = node.move_to(iced::Point::new(x, y));
        let size = limits.resolve(Length::Fill, Length::Fill, node.size());
        layout::Node::with_children(size, vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        if let Some(content) = layout.children().next() {
            self.content
                .as_widget_mut()
                .operate(tree, content, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if self.passive {
            return;
        }
        let Some(content) = layout.children().next() else {
            return;
        };
        self.content.as_widget_mut().update(
            tree,
            event,
            content,
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.passive {
            return mouse::Interaction::None;
        }
        let Some(content) = layout.children().next() else {
            return mouse::Interaction::None;
        };
        self.content.as_widget().mouse_interaction(
            tree,
            content,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if let (Some(clipped_viewport), Some(content)) =
            (bounds.intersection(viewport), layout.children().next())
        {
            self.content.as_widget().draw(
                tree,
                renderer,
                theme,
                style,
                content,
                cursor,
                &clipped_viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            tree,
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod placed_tests {
    use super::*;
    use crate::scene::pick::selection_state::SelectionMenu;

    /// Top edge of a 100-wide `height`-tall popup anchored at (200, 420) in an
    /// 800x600 drawing whose command line takes `inset` at the bottom.
    fn popup_top(placed: &MenuPlacement, inset: f32, height: f32) -> f32 {
        popup_bounds(placed, inset, height).y
    }

    /// The popup's bounds: a `height`-tall scrolling list of rows in a
    /// 100-wide panel, as the right-click menu is built.
    fn popup_bounds(placed: &MenuPlacement, inset: f32, height: f32) -> Rectangle {
        use iced::futures::executor::block_on;
        use iced_test::core::renderer::Headless;
        let _guard = crate::headless_ui_lock();
        let renderer = block_on(iced::Renderer::new(
            iced_test::core::renderer::Settings::default(),
            Some("tiny-skia"),
        ))
        .expect("headless renderer");
        let mut popup = position_canvas_overlay_placed(
            iced::Point::new(200.0, 420.0),
            inset,
            Vector::new(0.0, -20.0),
            placed.clone(),
            iced::widget::scrollable(Space::new().width(100.0).height(height))
                .height(Length::Shrink)
                .into(),
        );
        let mut tree = widget::Tree::new(&popup);
        popup.as_widget_mut().diff(&mut tree);
        let node = popup.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(800.0, 600.0)),
        );
        node.children()[0].bounds()
    }

    /// The right-click menu stays where it opened: when the notifications
    /// above the command line fade (the inset shrinks) it does not drop, and
    /// when a submenu opens (the menu grows) it does not flip above the
    /// pointer; it moves only as far as it must to stay on screen.
    #[test]
    fn an_open_menu_keeps_its_place_when_the_inset_or_its_height_changes() {
        let placed = MenuPlacement::default();
        let first = popup_top(&placed, 88.0, 150.0);
        assert_eq!(
            first, 270.0,
            "first fit: above the pointer, clear of the notifications"
        );
        assert_eq!(
            popup_top(&placed, 34.0, 150.0),
            first,
            "notifications faded"
        );
        assert_eq!(popup_top(&placed, 34.0, 250.0), first, "submenu opened");
        // Grown past the room below it: it keeps its top (the rows under
        // the pointer stay) and is cut to the room, scrolling.
        let grown = popup_bounds(&placed, 34.0, 400.0);
        assert_eq!(grown.y, first, "too tall: the menu did not move");
        assert_eq!(grown.height, 600.0 - 34.0 - 4.0 - first, "cut to the room below");

        let mut menu = SelectionMenu::default();
        menu.placed.set(Some(iced::Point::new(1.0, 2.0)));
        menu.open(iced::Point::new(5.0, 5.0));
        assert_eq!(menu.placed.get(), None, "a new menu is fitted afresh");
        menu.placed.set(Some(iced::Point::new(1.0, 2.0)));
        menu.close();
        assert_eq!(menu.placed.get(), None);
    }
}
