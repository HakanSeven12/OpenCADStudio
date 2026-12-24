//! A focused, empty command field requests a blink before iced draws the
//! viewport. On a large Model rebuild that deadline can already have passed
//! by presentation, putting another surface acquisition ahead of user input.

use super::{CommandLine, Message};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, tree, Widget};
use iced::advanced::{mouse, renderer, Shell};
use iced::time::{Duration, Instant};
use iced::widget::TextInput;
use iced::window::{Event as WindowEvent, RedrawRequest};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme};
use std::cell::Cell;

impl CommandLine {
    /// Skip one cycle of the empty field's blink on a layer change. Any
    /// intervening redraw still shows the current phase and resumes its clock.
    pub fn defer_idle_caret(&self) {
        if self.input.is_empty() && self.step_prompt.is_none() {
            self.idle_caret_until
                .set(Some(Instant::now() + Duration::from_secs(1)));
        }
    }

    pub(super) fn idle_caret_input<'a>(
        &'a self,
        input: TextInput<'a, Message>,
        dyn_capturing: bool,
    ) -> Element<'a, Message> {
        if self.idle_caret_until.get().is_none() {
            return input.into();
        }
        if dyn_capturing || !self.input.is_empty() || self.step_prompt.is_some() {
            self.idle_caret_until.set(None);
            return input.into();
        }
        Element::new(IdleCaret {
            input,
            until: &self.idle_caret_until,
        })
    }
}

// Use the text input's own tag and tree so switching to and from this
// wrapper preserves keyboard focus, selection, clipboard and IME state.
struct IdleCaret<'a> {
    input: TextInput<'a, Message>,
    until: &'a Cell<Option<Instant>>,
}

fn redraw(previous: RedrawRequest, requested: RedrawRequest, until: Instant) -> RedrawRequest {
    // Only the input's timed request is a blink. Keep every other widget's
    // earlier deadline as well as any request for an immediate redraw.
    match requested {
        // Keep the text input's phase. A deadline exactly one second from
        // dispatch can fall inside a slow frame and even show the same phase.
        RedrawRequest::At(at) if at < until => {
            previous.min(RedrawRequest::At(at + Duration::from_secs(1)))
        }
        RedrawRequest::At(_) => previous.min(requested),
        other => other,
    }
}

impl Widget<Message, Theme, Renderer> for IdleCaret<'_> {
    fn tag(&self) -> tree::Tag {
        self.input.tag()
    }

    fn state(&self) -> tree::State {
        self.input.state()
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        self.input.diff(tree);
    }

    fn size(&self) -> Size<Length> {
        Widget::size(&self.input)
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        Widget::layout(&mut self.input, tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.input.operate(tree, layout, renderer, operation);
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
        let previous = shell.redraw_request();
        self.input
            .update(tree, event, layout, cursor, renderer, shell, viewport);
        match event {
            Event::Window(WindowEvent::RedrawRequested(_)) => {
                if let Some(until) = self.until.take() {
                    let request = redraw(previous, shell.redraw_request(), until);
                    Shell::replace_redraw_request(shell, request);
                }
            }
            Event::Keyboard(_)
            | Event::InputMethod(_)
            | Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                self.until.set(None);
            }
            _ => {}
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
        Widget::draw(
            &self.input,
            tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.input
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RedrawRequest::{At, NextFrame, Wait};

    #[test]
    fn idle_blink_cannot_delay_other_redraws() {
        let now = Instant::now();
        let other = At(now + Duration::from_millis(400));
        let blink = At(now + Duration::from_millis(120));
        let until = now + Duration::from_secs(1);
        assert_eq!(
            redraw(Wait, blink, until),
            At(until + Duration::from_millis(120))
        );
        assert_eq!(redraw(other, blink, until), other);
        assert_eq!(redraw(NextFrame, NextFrame, until), NextFrame);
        assert_eq!(redraw(Wait, NextFrame, until), NextFrame);
        assert_eq!(redraw(Wait, Wait, until), Wait);
        assert_eq!(redraw(Wait, blink, now), blink);
    }

    #[test]
    fn focused_input_defers_one_blink_and_still_accepts_typing() {
        use iced::futures::executor::block_on;
        use iced::keyboard;
        use iced_test::core::{renderer::Headless, shell, window};
        use iced_test::runtime::user_interface::{Cache, State, UserInterface};

        let _guard = crate::ui::headless_ui_lock();
        let mut renderer = block_on(Renderer::new(Default::default(), Some("tiny-skia")))
            .expect("headless renderer");
        let line = CommandLine::new();
        let field = || {
            iced::widget::text_input("", "")
                .id(super::super::cmd_input_id())
                .on_input(Message::CommandInput)
        };
        let size = Size::new(340.0, 36.0);
        let mut ui = UserInterface::build(field(), size, Cache::default(), &mut renderer);
        let mut focus = widget::operation::focusable::focus(super::super::cmd_input_id());
        ui.operate(&renderer, &mut focus);
        line.defer_idle_caret();
        let until = line.idle_caret_until.get().unwrap();
        let mut ui = UserInterface::build(
            line.idle_caret_input(field(), false),
            size,
            ui.into_cache(),
            &mut renderer,
        );
        let mut messages = Vec::new();
        let mut send = |event| {
            ui.update(
                &window::Headless,
                &shell::Waker::noop(),
                &[event],
                mouse::Cursor::Unavailable,
                &mut renderer,
                &mut messages,
            )
            .0
        };
        let now = Instant::now();
        let frame = || Event::Window(WindowEvent::RedrawRequested(now));
        assert!(
            matches!(send(frame()), State::Updated { redraw_request: At(t), .. } if t >= until && t <= now + Duration::from_millis(1500))
        );
        assert!(matches!(send(frame()), State::Updated { redraw_request: At(t), .. } if t < until));
        let key = keyboard::Key::Character("l".into());
        send(Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::KeyL),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: Some("l".into()),
            repeat: false,
        }));
        assert!(matches!(&messages[..], [Message::CommandInput(s)] if s == "l"));
    }

    #[test]
    fn typing_or_starting_a_command_restores_the_normal_caret() {
        let mut line = CommandLine::new();
        line.defer_idle_caret();
        assert!(line.idle_caret_until.get().is_some());
        line.input.push('L');
        let _ = line.idle_caret_input(iced::widget::text_input("", &line.input), false);
        assert!(line.idle_caret_until.get().is_none());
        line.defer_idle_caret();
        assert!(line.idle_caret_until.get().is_none());
        line.input.clear();
        line.set_step_prompt(Some("Point".into()));
        line.defer_idle_caret();
        assert!(line.idle_caret_until.get().is_none());
    }
}
