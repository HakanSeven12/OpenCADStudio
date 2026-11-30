//! The content of a window of its own, drawn for the screen that window is
//! on. One physical pixel ([`crate::ui::icons::hairline`],
//! [`crate::ui::style::kit_metrics::line`]) is a pixel of the main
//! window's screen unless a window says otherwise; a dialog or pallet window
//! on a monitor of another scale would draw its lines too thin (gone) or two
//! pixels wide. Its view is built under its scale
//! ([`crate::ui::icons::with_window_scale`]), and this wrapper sets it again
//! for the work iced does later: layout (where `responsive` builds its
//! content), events, operations, drawing (where styles read the line width)
//! and the overlays (menus, tooltips) the content opens.

use crate::ui::message::Message;
use crate::ui::icons::with_window_scale;
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Layout, Shell, Widget};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

/// `content`, laid out and drawn for a screen of `scale`.
pub fn on_screen<'a>(scale: f32, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(OnScreen {
        scale,
        content: content.into(),
    })
}

struct OnScreen<'a> {
    scale: f32,
    content: Element<'a, Message>,
}

impl Widget<Message, Theme, iced::Renderer> for OnScreen<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        with_window_scale(Some(self.scale), || {
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, limits)
        })
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        with_window_scale(Some(self.scale), || {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        with_window_scale(Some(self.scale), || {
            self.content.as_widget().mouse_interaction(
                &tree.children[0],
                layout,
                cursor,
                viewport,
                renderer,
            )
        })
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        with_window_scale(Some(self.scale), || {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        });
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        with_window_scale(Some(self.scale), || {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let scale = self.scale;
        let inner = with_window_scale(Some(scale), || {
            self.content.as_widget_mut().overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            )
        })?;
        Some(overlay::Element::new(Box::new(OverlayOnScreen {
            scale,
            inner,
        })))
    }
}

/// An overlay of [`OnScreen`]'s content: drawn after the content, outside
/// its `draw`, so it sets the scale again.
struct OverlayOnScreen<'a> {
    scale: f32,
    inner: overlay::Element<'a, Message, Theme, iced::Renderer>,
}

impl overlay::Overlay<Message, Theme, iced::Renderer> for OverlayOnScreen<'_> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        with_window_scale(Some(self.scale), || {
            self.inner.as_overlay_mut().layout(renderer, bounds)
        })
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        with_window_scale(Some(self.scale), || {
            self.inner
                .as_overlay()
                .draw(renderer, theme, style, layout, cursor);
        });
    }

    fn operate(
        &mut self,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        with_window_scale(Some(self.scale), || {
            self.inner
                .as_overlay_mut()
                .operate(layout, renderer, operation);
        });
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        with_window_scale(Some(self.scale), || {
            self.inner
                .as_overlay_mut()
                .update(event, layout, cursor, renderer, shell);
        });
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        with_window_scale(Some(self.scale), || {
            self.inner
                .as_overlay()
                .mouse_interaction(layout, cursor, renderer)
        })
    }

    fn overlay<'b>(
        &'b mut self,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let scale = self.scale;
        let inner = with_window_scale(Some(scale), || {
            self.inner.as_overlay_mut().overlay(layout, renderer)
        })?;
        Some(overlay::Element::new(Box::new(OverlayOnScreen {
            scale,
            inner,
        })))
    }

    fn index(&self) -> f32 {
        self.inner.as_overlay().index()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::icons::{hairline, hairline_at};

    /// Under a window's scale one physical pixel is one of its screen, and
    /// the scale before comes back afterwards, also when nested.
    #[test]
    fn a_window_scale_sets_the_hairline_and_comes_back() {
        let main = hairline();
        with_window_scale(Some(2.0), || {
            assert_eq!(hairline(), hairline_at(2.0));
            with_window_scale(Some(1.0), || assert_eq!(hairline(), hairline_at(1.0)));
            assert_eq!(hairline(), hairline_at(2.0));
            // `None` is the main window's, inside a window too.
            with_window_scale(None, || assert_eq!(hairline(), main));
        });
        assert_eq!(hairline(), main);
    }

    /// Styles read the line width when they are drawn, after the view was
    /// built: the wrapper sets its screen's scale for that too.
    #[test]
    fn styles_drawn_in_a_window_see_its_screen() {
        use iced::widget::{container, Space};
        thread_local! {
            static SEEN: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
        }
        let styled = container(Space::new().width(40).height(40)).style(|_: &Theme| {
            SEEN.with(|seen| seen.set(crate::ui::style::kit_metrics::line()));
            iced::widget::container::Style::default()
        });
        let mut ui = iced_test::simulator::Simulator::with_size(
            iced::Settings::default(),
            (80.0, 80.0),
            on_screen(3.0, styled),
        );
        let _ = ui.snapshot(&Theme::Dark).expect("drawn");
        assert_eq!(SEEN.with(std::cell::Cell::get), hairline_at(3.0));
        assert_ne!(hairline_at(3.0), hairline(), "not the main window's");
    }
}
