use crate::ui::message::Message;
use crate::ui::style::kit_metrics::ROW_H;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::widget::Column;
use iced::{Element, Event, Fill, Length, Rectangle, Renderer, Size, Theme, Vector};
use crate::ui::virtual_rows::{RowKeys, visible_range};

/// Keep the full scrollbar extent and retain widget state by layer name.
pub(super) fn virtual_rows<'a>(
    count: usize,
    offset: f32,
    height: f32,
    row: impl FnMut(usize) -> (&'a str, Element<'a, Message>),
) -> Element<'a, Message> {
    let range = visible_range(count, offset, height, ROW_H);
    iced::widget::column![
        iced::widget::Space::new().height(range.start as f32 * ROW_H),
        keyed_rows(range.clone().map(row)),
        iced::widget::Space::new().height((count - range.end) as f32 * ROW_H),
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::text;
    use iced::widget::text_input;

    #[test]
    fn focused_editor_follows_its_layer_when_the_window_moves() {
        type InputState = text_input::State<<Renderer as text::Renderer>::Paragraph>;
        let inputs = |keys: [&'static str; 2]| {
            keyed_rows(
                keys.into_iter()
                    .map(|name| (name, text_input("", name).into())),
            )
        };
        let mut first = inputs(["A", "B"]);
        let mut tree = Tree::new(first.as_widget());
        tree.diff(first.as_widget_mut());
        tree.children[1].state.downcast_mut::<InputState>().focus();
        let mut next = inputs(["B", "C"]);
        tree.diff(next.as_widget_mut());
        assert!(
            tree.children[0]
                .state
                .downcast_ref::<InputState>()
                .is_focused()
        );
        assert!(
            !tree.children[1]
                .state
                .downcast_ref::<InputState>()
                .is_focused()
        );
        let mut last = inputs(["C", "D"]);
        tree.diff(last.as_widget_mut());
        assert!(
            tree.children
                .iter()
                .all(|c| !c.state.downcast_ref::<InputState>().is_focused())
        );
    }
}

/// Keep focused fields, open menus and mouse presses with the layer that owns
/// them, even when scrolling swaps two equal-sized windows of rows.
pub(super) fn keyed_rows<'a>(
    rows: impl Iterator<Item = (&'a str, Element<'a, Message>)>,
) -> Element<'a, Message> {
    let (keys, children) = rows.unzip();
    Element::new(LayerRows {
        keys,
        column: Column::from_vec(children).width(Fill),
    })
}

struct LayerRows<'a> {
    keys: Vec<&'a str>,
    column: Column<'a, Message>,
}

impl Widget<Message, Theme, Renderer> for LayerRows<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RowKeys>()
    }

    fn state(&self) -> tree::State {
        RowKeys::state(self.keys.iter().copied())
    }

    fn diff(&mut self, tree: &mut Tree) {
        RowKeys::reconcile(tree, self.keys.iter().copied());
        self.column.diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.column.size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.column.layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.column.operate(tree, layout, renderer, operation);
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
        self.column
            .update(tree, event, layout, cursor, renderer, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.column
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        self.column
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.column
            .overlay(tree, layout, renderer, viewport, translation)
    }
}
