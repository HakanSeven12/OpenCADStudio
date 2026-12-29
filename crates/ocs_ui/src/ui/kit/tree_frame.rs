//! The frame of a tree row with indent guides: its background (picked,
//! hovered), the guides, the row's content and, at its end, the ⋯ button
//! that opens the row's menu. The button shows while the row is hovered,
//! picked or its menu is open; its room is kept either way.

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Layout, Shell, Widget};
use iced::{
    Background, Border, Element, Event, Length, Point, Rectangle, Renderer, Shadow, Size, Theme,
    Vector,
};

use super::guides::Guides;
use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km};

/// What a press on ⋯ sends, given how far the button's bottom right corner
/// is from the pointer.
pub(super) type OnMore<'a> = Box<dyn Fn(Vector) -> Message + 'a>;

pub(super) struct RowFrame<'a> {
    /// The row's content, then its ⋯ button when it has one.
    pub children: Vec<Element<'a, Message>>,
    pub on_more: Option<OnMore<'a>>,
    pub guides: Guides,
    /// The row's place among the guides' rows, and its depth.
    pub index: usize,
    pub depth: u16,
    pub selected: bool,
    pub active: bool,
    /// The row's menu is open.
    pub lit: bool,
    /// The row does something on a press: it lights up when hovered.
    pub interactive: bool,
}

/// What the pointer is over, to draw anew when it changes.
#[derive(Default, PartialEq, Clone, Copy)]
struct Over {
    row: bool,
    more: bool,
}

impl RowFrame<'_> {
    fn over(&self, layout: Layout<'_>, cursor: mouse::Cursor) -> Over {
        Over {
            row: cursor.is_over(layout.bounds()),
            more: more_bounds(layout).is_some_and(|b| cursor.is_over(b)),
        }
    }
}

/// Where the ⋯ button is.
fn more_bounds(layout: Layout<'_>) -> Option<Rectangle> {
    layout.children().nth(1).map(|more| more.bounds())
}

fn fill(renderer: &mut Renderer, bounds: Rectangle, radius: f32, color: iced::Color) {
    use iced::advanced::Renderer as _;
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            border: Border {
                radius: radius.into(),
                ..Default::default()
            },
            shadow: Shadow::default(),
            snap: true,
        },
        Background::Color(color),
    );
}

impl Widget<Message, Theme, Renderer> for RowFrame<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Over>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Over::default())
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(&mut self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(km::TREE_ROW_H))
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.resolve(Length::Fill, Length::Fixed(km::TREE_ROW_H), Size::ZERO);
        let button = Size::new(km::MORE_BUTTON, km::MORE_BUTTON);
        let nodes = self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .enumerate()
            .map(|(i, (child, tree))| {
                let (space, at) = if i == 0 {
                    (size, Point::ORIGIN)
                } else {
                    let x = size.width - km::CELL_PAD_X - button.width;
                    let y = ((size.height - button.height) / 2.0).floor();
                    (button, Point::new(x, y))
                };
                child
                    .as_widget_mut()
                    .layout(tree, renderer, &layout::Limits::new(Size::ZERO, space))
                    .move_to(at)
            })
            .collect();
        layout::Node::with_children(size, nodes)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let over = self.over(layout, cursor);
        let state = tree.state.downcast_mut::<Over>();
        if *state != over {
            *state = over;
            shell.request_redraw();
        }
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            let button = more_bounds(layout).filter(|_| over.more);
            if let (Some(b), Some(on_more), Some(at)) = (button, &self.on_more, cursor.position()) {
                // Taken here: the row neither picks, drags nor counts it
                // as the first press of a double-click.
                shell.publish(on_more(Point::new(b.x + b.width, b.y + b.height) - at));
                shell.capture_event();
                return;
            }
        }
        for ((child, tree), layout) in self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            child
                .as_widget_mut()
                .update(tree, event, layout, cursor, renderer, shell, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.over(layout, cursor).more {
            return mouse::Interaction::Pointer;
        }
        match layout.children().next() {
            Some(content) => self.children[0].as_widget().mouse_interaction(
                &tree.children[0],
                content,
                cursor,
                viewport,
                renderer,
            ),
            None => mouse::Interaction::None,
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for ((child, tree), layout) in self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            child
                .as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let over = self.over(layout, cursor);
        let background = if self.selected && self.active {
            Some(chrome::row_selected(theme))
        } else if self.selected {
            Some(chrome::row_selected_inactive(theme))
        } else if self.lit || (over.row && self.interactive) {
            Some(chrome::hover(theme))
        } else {
            None
        };
        if let Some(color) = background {
            fill(renderer, layout.bounds(), km::TREE_ROW_RADIUS, color);
        }
        self.guides
            .draw(renderer, theme, layout.bounds(), self.index, self.depth);
        for (i, ((child, tree), layout)) in self
            .children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
        {
            if i > 0 {
                if !(over.row || self.selected || self.lit) {
                    continue;
                }
                if over.more {
                    let color = chrome::hover_border(theme);
                    fill(renderer, layout.bounds(), km::MORE_RADIUS, color);
                }
            }
            child
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a> From<RowFrame<'a>> for Element<'a, Message> {
    fn from(frame: RowFrame<'a>) -> Self {
        Element::new(frame)
    }
}
