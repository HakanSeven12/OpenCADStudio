//! A column whose chosen items share the height the others leave (API v91).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{mouse, overlay, renderer, Shell};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

use crate::ui::message::Message;

/// Items under one another in `height`. An item with a least height takes an
/// equal share of what the others leave, and never less than that; the column
/// is then taller than `height`, and scrolls in the area around it. iced's own
/// column can't: a filling item in a scroll area has nothing to fill.
pub(super) struct FillColumn<'a> {
    items: Vec<Element<'a, Message>>,
    /// The least height of each item that fills.
    least: Vec<Option<f32>>,
    height: f32,
    spacing: f32,
}

impl<'a> FillColumn<'a> {
    pub fn new(items: Vec<(Element<'a, Message>, Option<f32>)>, height: f32, spacing: f32) -> Self {
        let (items, least) = items.into_iter().unzip();
        Self { items, least, height, spacing }
    }
}

/// The height of each filling item, when `free` is left for all of them:
/// an item whose share is under its least keeps that, and the others share
/// the rest.
fn shares(least: &[f32], free: f32) -> Vec<f32> {
    let mut held = vec![false; least.len()];
    loop {
        let kept: f32 = least.iter().zip(&held).filter(|(_, held)| **held).map(|(h, _)| h).sum();
        let count = held.iter().filter(|held| !**held).count();
        let share = (free - kept) / count.max(1) as f32;
        let short = (0..least.len()).find(|&i| !held[i] && least[i] > share);
        match short {
            Some(i) => held[i] = true,
            None => return least.iter().zip(&held).map(|(h, held)| if *held { *h } else { share }).collect(),
        }
    }
}

impl Widget<Message, Theme, Renderer> for FillColumn<'_> {
    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(&mut self.items);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut widget::Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let width = limits.max().width;
        let states = tree.children.iter_mut();
        let mut nodes: Vec<Option<layout::Node>> = self
            .items
            .iter_mut()
            .zip(states)
            .zip(&self.least)
            .map(|((item, state), least)| {
                let natural = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
                least.is_none().then(|| item.as_widget_mut().layout(state, renderer, &natural))
            })
            .collect();
        let gaps = self.items.len().saturating_sub(1) as f32 * self.spacing;
        let taken: f32 = nodes.iter().flatten().map(|node| node.size().height).sum();
        let least: Vec<f32> = self.least.iter().flatten().copied().collect();
        let mut heights = shares(&least, self.height - gaps - taken).into_iter();
        for ((item, state), node) in self.items.iter_mut().zip(tree.children.iter_mut()).zip(&mut nodes) {
            if node.is_none() {
                let size = Size::new(width, heights.next().unwrap_or(0.0));
                *node = Some(item.as_widget_mut().layout(state, renderer, &layout::Limits::new(Size::ZERO, size)));
            }
        }
        let mut y = 0.0;
        let nodes: Vec<layout::Node> = nodes
            .into_iter()
            .flatten()
            .map(|node| {
                let at = Point::new(0.0, y);
                y += node.size().height + self.spacing;
                node.move_to(at)
            })
            .collect();
        layout::Node::with_children(Size::new(width, (y - self.spacing).max(0.0)), nodes)
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((item, state), layout) in self.items.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            item.as_widget_mut().update(state, event, layout, cursor, renderer, shell, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((item, state), layout)| item.as_widget().mouse_interaction(state, layout, cursor, viewport, renderer))
            .max()
            .unwrap_or_default()
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        for ((item, state), layout) in self.items.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            item.as_widget_mut().operate(state, layout, renderer, operation);
        }
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((item, state), layout) in self.items.iter().zip(&tree.children).zip(layout.children()) {
            item.as_widget().draw(state, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.items, tree, layout, renderer, viewport, translation)
    }
}

impl<'a> From<FillColumn<'a>> for Element<'a, Message> {
    fn from(column: FillColumn<'a>) -> Self {
        Element::new(column)
    }
}

#[cfg(test)]
mod tests {
    use super::shares;

    #[test]
    fn the_free_height_is_shared_above_the_least() {
        assert_eq!(shares(&[80.0], 500.0), [500.0]);
        assert_eq!(shares(&[80.0], 30.0), [80.0]);
        assert_eq!(shares(&[80.0, 300.0], 400.0), [100.0, 300.0]);
        assert_eq!(shares(&[80.0, 80.0], -20.0), [80.0, 80.0]);
        assert!(shares(&[], 100.0).is_empty());
    }
}
