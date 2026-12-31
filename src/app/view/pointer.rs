//! The invisible surfaces over a viewport that take the pointer.

use super::*;

/// Invisible event surface for accurate point picking. MouseArea emits a
/// positionless press message; capturing the cursor in the actual button
/// event avoids using the previous hover location when clicking quickly.
#[derive(Debug, Clone, Copy)]
pub(super) struct ViewportPickSurface {
    /// Keep a selection box following the pointer past the canvas edge (#3365).
    pub(super) follow_selection: bool,
    pub(super) paper: bool,
}

#[derive(Default)]
pub(super) struct ViewportPointerState {
    middle_drag: bool,
    left_drag: bool,
    /// The left button is down from the click that activated the application.
    activating: bool,
    position: Option<iced::Point>,
}

impl ViewportPointerState {
    fn event_cursor(
        &mut self,
        event: &iced::mouse::Event,
        fallback: iced::mouse::Cursor,
    ) -> iced::mouse::Cursor {
        // iced passes the final window cursor to every event in a batch.
        // Preserve event order: a press must see the preceding CursorMoved,
        // never the cursor from a later move in that same batch.
        match event {
            iced::mouse::Event::CursorMoved { position } => self.position = Some(*position),
            iced::mouse::Event::CursorLeft => self.position = None,
            _ => {}
        }
        // An overlay can deliberately hide/levitate the base cursor. Retain
        // that ownership even though we know a historical pointer position.
        if !matches!(fallback, iced::mouse::Cursor::Available(_)) {
            return fallback;
        }
        self.position
            .map(iced::mouse::Cursor::Available)
            .unwrap_or(fallback)
    }

    /// Whether `event` belongs to the click that brought the application to
    /// the front, which does nothing in the drawing. The release goes with its
    /// press: on its own it would still place a hot grip.
    fn takes_activating_click(
        &mut self,
        event: &iced::mouse::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> bool {
        use iced::mouse::{Button, Event as Mouse};
        match event {
            Mouse::ButtonPressed(Button::Left) => {
                self.activating =
                    cursor.is_over(bounds) && crate::input::activation::last_press_activated();
                self.activating
            }
            Mouse::ButtonReleased(Button::Left) => {
                std::mem::take(&mut self.activating) && cursor.is_over(bounds)
            }
            _ => false,
        }
    }
}

// Canvas events and the gesture subscription run on the same UI thread.
// Record the logical origin without capturing or republishing touch events.
#[cfg(target_os = "android")]
std::thread_local! {
    pub(in crate::app) static PINCH_ORIGIN: std::cell::Cell<Option<(iced::Point, Option<usize>)>> =
        const { std::cell::Cell::new(None) };
}

/// Pane-local point of a lone finger driving the cursor. Touch events stay
/// uncaptured: the gesture handler listens to them as well.
fn touch_cursor_move(event: &iced::Event, bounds: iced::Rectangle) -> Option<iced::Point> {
    use iced::touch::Event as Touch;
    match event {
        iced::Event::Touch(
            Touch::FingerPressed { position, .. } | Touch::FingerMoved { position, .. },
        ) if bounds.contains(*position) => Some(iced::Point::new(
            position.x - bounds.x,
            position.y - bounds.y,
        )),
        _ => None,
    }
}

impl iced::widget::canvas::Program<Message> for ViewportPickSurface {
    type State = ViewportPointerState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<Message>> {
        use iced::mouse::{Button, Event as Mouse};
        use iced::widget::canvas::Action;
        if let Some(local) = touch_cursor_move(event, bounds) {
            #[cfg(target_os = "android")]
            PINCH_ORIGIN.with(|origin| origin.set(Some((bounds.position(), None))));
            return Some(Action::publish(Message::Viewport(ViewportMsg::Move(local))));
        }
        let iced::Event::Mouse(event) = event else {
            return None;
        };
        let cursor = state.event_cursor(event, cursor);
        if state.takes_activating_click(event, bounds, cursor) {
            return Some(Action::capture());
        }
        match event {
            Mouse::ButtonPressed(Button::Left) => cursor.position_in(bounds).map(|position| {
                state.left_drag = true;
                let window_position = position + iced::Vector::new(bounds.x, bounds.y);
                #[cfg(target_os = "windows")]
                let time = crate::ui::title_bar::windows::take_left_press_time(window_position)
                    .unwrap_or_else(iced::time::Instant::now);
                #[cfg(not(target_os = "windows"))]
                let time = iced::time::Instant::now();
                let press = if self.paper {
                    ViewportMsg::LayoutPressAt {
                        position,
                        window_position,
                        time,
                    }
                } else {
                    ViewportMsg::LeftPressAt(position)
                };
                Action::publish(Message::Viewport(press)).and_capture()
            }),
            Mouse::ButtonPressed(Button::Middle) => {
                state.middle_drag = cursor.is_over(bounds);
                None
            }
            // Motion comes from the event, not the final batch cursor, so the
            // MouseArea around this canvas reports no moves of its own. Left
            // uncaptured so it still tracks hover for `on_exit`. A middle
            // drag keeps following the pointer past the viewport edge.
            Mouse::CursorMoved { position }
                if cursor.is_over(bounds) || state.middle_drag || state.left_drag || self.follow_selection =>
            {
                Some(Action::publish(Message::Viewport(ViewportMsg::Move(iced::Point::new(
                    position.x - bounds.x,
                    position.y - bounds.y,
                )))))
            }
            Mouse::ButtonReleased(Button::Middle) if state.middle_drag => {
                state.middle_drag = false;
                (!cursor.is_over(bounds)).then(|| Action::publish(Message::Viewport(ViewportMsg::MiddleRelease)))
            }
            Mouse::ButtonReleased(Button::Left) if state.left_drag => {
                state.left_drag = false;
                (!cursor.is_over(bounds)).then(|| Action::publish(Message::Viewport(ViewportMsg::LeftRelease)))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        _renderer: &iced::Renderer,
        _theme: &iced::Theme,
        _bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        Vec::new()
    }
}

/// Input layer of one Model pane: keeps a pan or orbit that began in the pane
/// following the pointer past its edge, and hears the release there.
pub(super) struct PaneDragSurface(pub(super) usize);

impl iced::widget::canvas::Program<Message> for PaneDragSurface {
    type State = ViewportPointerState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<Message>> {
        use iced::mouse::{Button, Event as Mouse};
        use iced::widget::canvas::Action;
        if let Some(local) = touch_cursor_move(event, bounds) {
            #[cfg(target_os = "android")]
            PINCH_ORIGIN.with(|origin| origin.set(Some((bounds.position(), Some(self.0)))));
            return Some(Action::publish(Message::Pane(PaneMsg::Move(self.0, local))));
        }
        let iced::Event::Mouse(event) = event else {
            return None;
        };
        let cursor = state.event_cursor(event, cursor);
        if state.takes_activating_click(event, bounds, cursor) {
            return Some(Action::capture());
        }
        match event {
            Mouse::ButtonPressed(Button::Left) => cursor.position_in(bounds).map(|position| {
                state.left_drag = true;
                Action::publish(Message::Pane(PaneMsg::PressAt(self.0, position))).and_capture()
            }),
            Mouse::ButtonPressed(Button::Middle) => {
                state.middle_drag = cursor.is_over(bounds);
                None
            }
            Mouse::CursorMoved { position }
                if cursor.is_over(bounds) || state.middle_drag || state.left_drag =>
            {
                let local = iced::Point::new(position.x - bounds.x, position.y - bounds.y);
                Some(Action::publish(Message::Pane(PaneMsg::Move(self.0, local))))
            }
            Mouse::ButtonReleased(Button::Middle) if state.middle_drag => {
                state.middle_drag = false;
                (!cursor.is_over(bounds))
                    .then(|| Action::publish(Message::Pane(PaneMsg::MiddleRelease(self.0))))
            }
            Mouse::ButtonReleased(Button::Left) if state.left_drag => {
                state.left_drag = false;
                (!cursor.is_over(bounds)).then(|| Action::publish(Message::Pane(PaneMsg::Release(self.0))))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        _renderer: &iced::Renderer,
        _theme: &iced::Theme,
        _bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        Vec::new()
    }
}
