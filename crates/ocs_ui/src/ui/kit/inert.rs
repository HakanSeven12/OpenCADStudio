//! A view that is only looked at: the Customize window's previews of a
//! ribbon panel and a toolbar, drawn by the same code as the real ones but
//! never running what they show.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{mouse, overlay, renderer};
use iced::{Element, Length, Rectangle, Size, Theme, Vector};

use crate::ui::message::Message;

/// `content` as it looks, without the pointer: no hover, no press, no tip
/// and no list of its own opens.
pub fn inert<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Inert {
        content: content.into(),
    })
}

/// `content` drawn [`inert`] as one target to pick in a preview: a press
/// sends `on_press`, and while `picked` an accent outline lies over it.
pub fn pick_target<'a>(
    content: impl Into<Element<'a, Message>>,
    on_press: Message,
    picked: bool,
) -> Element<'a, Message> {
    pick_target_opening(content, on_press, None, picked)
}

/// The widget id of the picked [`pick_target`]'s outline.
const PICKED_TARGET: &str = "kit-pick-target";

/// Scrolls the sideways `strip` until its picked target is in view, clear of
/// the strip's fades of `edge` at its ends. Run after the pick changed, once
/// the preview is drawn anew.
pub fn show_picked_target(strip: &'static str, edge: f32) -> iced::Task<Message> {
    iced::advanced::widget::operate(crate::ui::show_in_strip::show_clear_of(
        strip.into(),
        PICKED_TARGET.into(),
        edge,
    ))
}

/// [`pick_target`] that a double click opens: it sends `on_open` too.
pub fn pick_target_opening<'a>(
    content: impl Into<Element<'a, Message>>,
    on_press: Message,
    on_open: Option<Message>,
    picked: bool,
) -> Element<'a, Message> {
    use crate::ui::style::kit_metrics as km;
    let outline = iced::widget::container(iced::widget::Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |theme: &Theme| iced::widget::container::Style {
            border: iced::Border {
                color: if picked {
                    crate::ui::style::chrome::accent(theme)
                } else {
                    iced::Color::TRANSPARENT
                },
                width: km::PICK_OUTLINE,
                radius: km::PICK_RADIUS.into(),
            },
            ..Default::default()
        });
    let outline = if picked {
        outline.id(PICKED_TARGET)
    } else {
        outline
    };
    let area = iced::widget::mouse_area(iced::widget::stack![inert(content), outline])
        .on_press(on_press)
        .interaction(iced::mouse::Interaction::Pointer);
    match on_open {
        Some(open) => area.on_double_click(open).into(),
        None => area.into(),
    }
}

/// Shows its content but passes no input on.
struct Inert<'a> {
    content: Element<'a, Message>,
}

impl Widget<Message, Theme, iced::Renderer> for Inert<'_> {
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
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            tree,
            renderer,
            theme,
            style,
            layout,
            mouse::Cursor::Unavailable,
            viewport,
        );
    }

    /// Only the window's redraw goes on, without the pointer: a button or
    /// list takes its look from it, and draws disabled before the first.
    /// Whatever the content asks for in return is dropped.
    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if !matches!(
            event,
            iced::Event::Window(iced::window::Event::RedrawRequested(_))
        ) {
            return;
        }
        let mut dropped = Vec::new();
        let mut local = shell.local(&mut dropped);
        self.content.as_widget_mut().update(
            tree,
            event,
            layout,
            mouse::Cursor::Unavailable,
            renderer,
            &mut local,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        _tree: &'b mut widget::Tree,
        _layout: Layout<'b>,
        _renderer: &iced::Renderer,
        _viewport: &Rectangle,
        _translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        None
    }
}
