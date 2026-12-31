//! The wires, and the canvas that draws its cards through a zoom.

use super::*;

/// Translucent backdrop plus link curves.
pub(super) struct Wires {
    /// Each link's ends, and whether it shows faintly: a labelled link
    /// revealed by hover or selection.
    pub(super) wires: Vec<(Point, Point, bool)>,
    pub(super) pending: Option<(Point, Point)>,
    pub(super) width: f32,
}

fn wire_path(a: Point, b: Point) -> canvas::Path {
    let dx = ((b.x - a.x).abs() * 0.5).max(40.0);
    canvas::Path::new(|path| {
        path.move_to(a);
        path.bezier_curve_to(Point::new(a.x + dx, a.y), Point::new(b.x - dx, b.y), b);
    })
}

impl canvas::Program<Message> for Wires {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(
            Point::ORIGIN,
            bounds.size(),
            crate::ui::style::chrome::surface(theme).scale_alpha(0.6),
        );
        let stroke = canvas::Stroke::default()
            .with_color(crate::ui::style::chrome::accent(theme))
            .with_width(self.width);
        for (a, b, faint) in &self.wires {
            let stroke = if *faint {
                stroke.with_color(crate::ui::style::chrome::accent(theme).scale_alpha(0.5))
            } else {
                stroke
            };
            frame.stroke(&wire_path(*a, *b), stroke);
        }
        if let Some((a, b)) = self.pending {
            frame.stroke(
                &wire_path(a, b),
                stroke.with_color(crate::ui::style::chrome::lit(theme)),
            );
        }
        vec![frame.into_geometry()]
    }
}

/// Lays its content out in graph space and draws and hit-tests it through
/// `zoom`, so every widget inside scales as one picture.
///
/// It also sees every event before the cards do, which is what gives the text
/// fields Tab order and commit-on-leave: a text input has no focus-lost event.
pub(super) struct Zoomed<'a> {
    pub(super) content: Element<'a, Message>,
    pub(super) zoom: f32,
    /// The text fields in Tab order.
    pub(super) fields: Vec<Port>,
    /// Fields holding uncommitted text.
    pub(super) drafts: Vec<Port>,
    /// The canvas size the graph knows; a different layout reports its own.
    pub(super) area: Size,
}

#[derive(Default)]
struct ZoomedState {
    /// A field a press has just focused. Its text is selected when the button
    /// comes up, as a press and any drag during it place the cursor themselves.
    select_on_release: Option<Port>,
}

/// The tooltips of the cards, drawn through the same zoom as the cards. Its
/// content is laid out relative to the canvas's top-left corner, `origin`.
struct ZoomedOverlay<'a> {
    inner: overlay::Element<'a, Message, Theme, iced::Renderer>,
    pub(super) zoom: f32,
    pub(super) origin: Point,
}

impl ZoomedOverlay<'_> {
    /// Overlay content → screen.
    fn transformation(&self) -> Transformation {
        Transformation::translate(self.origin.x, self.origin.y) * Transformation::scale(self.zoom)
    }
}

impl overlay::Overlay<Message, Theme, iced::Renderer> for ZoomedOverlay<'_> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        let room = Size::new(
            (bounds.width - self.origin.x).max(0.0) / self.zoom,
            (bounds.height - self.origin.y).max(0.0) / self.zoom,
        );
        self.inner.as_overlay_mut().layout(renderer, room)
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        renderer.with_transformation(self.transformation(), |renderer| {
            self.inner
                .as_overlay()
                .draw(renderer, theme, style, layout, cursor);
        });
    }

    // The lists of the cards' dropdowns take the pointer through the zoom
    // the overlay is drawn with.
    fn update(
        &mut self,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        let cursor = cursor * self.transformation().inverse();
        self.inner
            .as_overlay_mut()
            .update(event, layout, cursor, renderer, shell);
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let cursor = cursor * self.transformation().inverse();
        self.inner
            .as_overlay()
            .mouse_interaction(layout, cursor, renderer)
    }

    fn operate(
        &mut self,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.inner
            .as_overlay_mut()
            .operate(layout, renderer, operation);
    }
}

/// Finds the focused field.
#[derive(Default)]
struct FindFocused(Option<widget::Id>);

impl Operation for FindFocused {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn Focusable,
    ) {
        if state.is_focused() {
            self.0 = id.cloned();
        }
    }
}

/// Moves focus to one field.
struct FocusField(widget::Id);

impl Operation for FocusField {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn Focusable,
    ) {
        if id == Some(&self.0) {
            state.focus();
        } else {
            state.unfocus();
        }
    }
}

/// Selects one field's text, so that typing replaces it.
struct SelectField(widget::Id);

impl Operation for SelectField {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text_input(
        &mut self,
        id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn TextInput,
    ) {
        if id == Some(&self.0) {
            state.select_all();
        }
    }
}

impl Zoomed<'_> {
    /// Content coordinates → screen, for a layer whose top-left is `origin`.
    fn transformation(&self, origin: Point) -> Transformation {
        Transformation::translate(origin.x, origin.y)
            * Transformation::scale(self.zoom)
            * Transformation::translate(-origin.x, -origin.y)
    }

    fn run(
        &mut self,
        tree: &mut widget::Tree,
        content: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], content, renderer, operation);
    }

    fn focused(
        &mut self,
        tree: &mut widget::Tree,
        content: Layout<'_>,
        renderer: &iced::Renderer,
    ) -> Option<Port> {
        let mut find = FindFocused::default();
        self.run(tree, content, renderer, &mut find);
        let id = find.0?;
        self.fields
            .iter()
            .find(|port| field_id(port) == id)
            .cloned()
    }

    /// Focuses `port` and selects its text.
    fn enter_field(
        &mut self,
        tree: &mut widget::Tree,
        content: Layout<'_>,
        renderer: &iced::Renderer,
        port: &Port,
    ) {
        // Focusing puts the cursor at the end, so it has to come first.
        self.run(tree, content, renderer, &mut FocusField(field_id(port)));
        self.run(tree, content, renderer, &mut SelectField(field_id(port)));
    }

    /// The field Tab goes to from `from`: the next on the same card, wrapping
    /// at its ends.
    fn tab_target(&self, from: &Port, backward: bool) -> Option<Port> {
        let card: Vec<&Port> = self
            .fields
            .iter()
            .filter(|port| port.node == from.node)
            .collect();
        let at = card.iter().position(|port| *port == from)?;
        let count = card.len();
        let next = if backward { at + count - 1 } else { at + 1 } % count;
        card.get(next).map(|port| (*port).clone())
    }
}

impl Widget<Message, Theme, iced::Renderer> for Zoomed<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ZoomedState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ZoomedState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.max();
        let inner = layout::Limits::new(Size::ZERO, size * (1.0 / self.zoom));
        let content = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, &inner);
        layout::Node::with_children(size, vec![content])
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // The graph centres jumps in the canvas, which only layout knows.
        let size = layout.bounds().size();
        if size != self.area && size.width > 0.0 && size.height > 0.0 {
            shell.publish(msg(GraphMsg::Area(size)));
        }
        let inverse = self.transformation(layout.position()).inverse();
        let Some(content) = layout.children().next() else {
            return;
        };
        if let iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Tab),
            modifiers,
            ..
        }) = event
        {
            if let Some(from) = self.focused(tree, content, renderer) {
                if let Some(to) = self.tab_target(&from, modifiers.shift()) {
                    self.enter_field(tree, content, renderer, &to);
                }
                shell.publish(msg(GraphMsg::Commit(from)));
                shell.capture_event();
                shell.request_redraw();
                return;
            }
        }
        // Esc leaves the field (the text input's own handling) and abandons
        // the edit, which the next click would otherwise commit.
        if let iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        }) = event
        {
            if let Some(port) = self.focused(tree, content, renderer) {
                shell.publish(msg(GraphMsg::Discard(port)));
            }
            // In a title being renamed, Esc keeps the old name.
            let mut find = FindFocused::default();
            self.run(tree, content, renderer, &mut find);
            if find.0 == Some(rename_id()) {
                shell.publish(msg(GraphMsg::RenameCancel));
            }
        }
        let pressed = matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        );
        let before = pressed
            .then(|| self.focused(tree, content, renderer))
            .flatten();
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            content,
            cursor * inverse,
            renderer,
            shell,
            &(*viewport * inverse),
        );
        if pressed {
            let now = self.focused(tree, content, renderer);
            if self.drafts.iter().any(|port| Some(port) != now.as_ref()) {
                shell.publish(msg(GraphMsg::Leave(now.clone())));
            }
            tree.state.downcast_mut::<ZoomedState>().select_on_release =
                now.filter(|port| Some(port) != before.as_ref());
        } else if matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        ) {
            let entered = tree
                .state
                .downcast_mut::<ZoomedState>()
                .select_on_release
                .take();
            if let Some(port) = entered {
                self.run(tree, content, renderer, &mut SelectField(field_id(&port)));
                shell.request_redraw();
            }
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
        let origin = layout.position() + translation;
        let inverse = self.transformation(layout.position()).inverse();
        let shift = Point::ORIGIN - layout.position();
        let zoom = self.zoom;
        let inner = self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            &(*viewport * inverse),
            shift,
        )?;
        Some(overlay::Element::new(Box::new(ZoomedOverlay {
            inner,
            zoom,
            origin,
        })))
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let inverse = self.transformation(layout.position()).inverse();
        layout
            .children()
            .next()
            .map_or(mouse::Interaction::None, |content| {
                let interaction = self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    content,
                    cursor * inverse,
                    &(*viewport * inverse),
                    renderer,
                );
                // Card buttons, checkboxes and sliders show the plain arrow.
                match interaction {
                    mouse::Interaction::Pointer
                    | mouse::Interaction::Grab
                    | mouse::Interaction::Grabbing => mouse::Interaction::Idle,
                    other => other,
                }
            })
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                content,
                renderer,
                operation,
            );
        }
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let Some(content) = layout.children().next() else {
            return;
        };
        let bounds = layout.bounds();
        let transformation = self.transformation(bounds.position());
        let inverse = transformation.inverse();
        renderer.with_layer(bounds, |renderer| {
            renderer.with_transformation(transformation, |renderer| {
                self.content.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    content,
                    cursor * inverse,
                    &(bounds * inverse),
                );
            });
        });
    }
}

impl<'a> From<Zoomed<'a>> for Element<'a, Message> {
    fn from(zoomed: Zoomed<'a>) -> Self {
        Element::new(zoomed)
    }
}
