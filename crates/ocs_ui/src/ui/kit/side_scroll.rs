//! A strip that scrolls sideways with the plain wheel, its left edge faded
//! once scrolled. The app hears nothing of it, so a tick of the wheel draws
//! the window again but does not build it again.

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Layout, Renderer as _, Shell, Widget};
use iced::{Background, Color, Element, Event, Length, Rectangle, Size, Theme, Vector};

/// What a [`Side`] adds to its content.
#[derive(Clone, Copy)]
enum Role {
    /// Round the scrolling strip: the wheel moves it sideways.
    Wheel,
    /// Inside it: fades its left edge into the colour, this wide, while it
    /// is scrolled away from its start.
    Fade(Color, f32),
}

struct Side<'a, M> {
    content: Element<'a, M>,
    role: Role,
}

/// `strip`, a sideways scrollable, moved by the plain wheel too.
pub fn wheel_sideways<'a, M: 'a>(strip: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Element::new(Side {
        content: strip.into(),
        role: Role::Wheel,
    })
}

/// The content of a sideways scrollable, faded into `background` over
/// `width` at the left of what shows, while it is scrolled.
pub fn fade_scrolled<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    background: Color,
    width: f32,
) -> Element<'a, M> {
    Element::new(Side {
        content: content.into(),
        role: Role::Fade(background, width),
    })
}

/// `delta` with its up-and-down part sideways. Both parts are the same:
/// with Shift the list swaps them.
fn sideways(delta: mouse::ScrollDelta) -> mouse::ScrollDelta {
    let one = |x: f32, y: f32| if y != 0.0 { y } else { x };
    match delta {
        mouse::ScrollDelta::Lines { x, y } => mouse::ScrollDelta::Lines {
            x: one(x, y),
            y: one(x, y),
        },
        mouse::ScrollDelta::Pixels { x, y } => mouse::ScrollDelta::Pixels {
            x: one(x, y),
            y: one(x, y),
        },
    }
}

impl<M> Widget<M, Theme, iced::Renderer> for Side<'_, M> {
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
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let turned = match (self.role, event) {
            (Role::Wheel, Event::Mouse(mouse::Event::WheelScrolled { delta })) => {
                Some(Event::Mouse(mouse::Event::WheelScrolled {
                    delta: sideways(*delta),
                }))
            }
            _ => None,
        };
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            turned.as_ref().unwrap_or(event),
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let Role::Fade(background, width) = self.role else {
            return;
        };
        if viewport.x - layout.bounds().x <= 0.5 {
            return;
        }
        let band = Rectangle { width, ..*viewport };
        // From `background` at the edge to clear.
        let gradient = iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
            .add_stop(0.0, background)
            .add_stop(1.0, background.scale_alpha(0.0));
        // Over the pictures and the words as well.
        renderer.with_layer(band, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: band,
                    ..Default::default()
                },
                Background::Gradient(gradient.into()),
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
    ) -> Option<overlay::Element<'b, M, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
