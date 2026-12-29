//! A plugin's preview that tells where the user clicks and drags in it
//! (API v114). What is at a place, only the plugin knows.

use std::time::Duration;

use iced::advanced::layout::{self, Layout};
use iced::advanced::svg::Renderer as _;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Shell};
use iced::keyboard::{self, key::Named};
use iced::time::Instant;
use iced::{window, ContentFit, Event, Point, Rectangle, Renderer, Size};

use super::*;

/// How far the pointer may stray for a press to stay a click.
const CLICK: f32 = 4.0;
/// How often the plugin hears of a drag that goes on.
const TELL: Duration = Duration::from_millis(60);

/// What the points count in.
pub(crate) enum Units {
    /// The marks of a sketch this wide, which draws smaller in less room.
    Marks(f32),
    /// Parts of this image, which stands in the middle of its room.
    Parts(iced::widget::svg::Handle),
}

/// The preview `id`, shown as `picture`, that reports the pointer. `send`
/// makes the message of an event from its action and points.
fn preview_pointer<'a>(
    id: &'a str,
    picture: Element<'a, Message>,
    on: PointerUse,
    units: Units,
    send: impl Fn(&'static str, Vec<[f32; 2]>) -> Message + 'a,
) -> Element<'a, Message> {
    Element::new(Preview {
        id,
        picture,
        on,
        units,
        send: Box::new(send),
    })
}

/// The picture of the control `id` in a dialog or in the panel `panel`, which
/// reports the pointer when its plugin asked for that.
pub(crate) fn preview<'a>(
    panel: Option<&'a str>,
    id: &'a str,
    on: Option<PointerUse>,
    picture: Element<'a, Message>,
    units: Units,
) -> Element<'a, Message> {
    let Some(on) = on else { return picture };
    preview_pointer(id, picture, on, units, move |action, points| match panel {
        Some(panel) => Message::PluginPanel(PluginPanelMsg::Pointer(
            panel.to_owned(),
            id.to_owned(),
            action,
            points,
        )),
        None => {
            let points = Some(DialogValue::PreviewPoints(points));
            Message::PluginDialog(PluginDialogMsg::ControlEvent(
                id.to_owned(),
                action.to_owned(),
                points,
            ))
        }
    })
}

struct Preview<'a> {
    id: &'a str,
    picture: Element<'a, Message>,
    on: PointerUse,
    units: Units,
    send: Box<dyn Fn(&'static str, Vec<[f32; 2]>) -> Message + 'a>,
}

struct Press {
    from: Point,
    /// `from` as the plugin hears it: the picture can move during a drag.
    start: [f32; 2],
    now: Point,
    drag: bool,
    /// When the plugin last heard of the drag, and whether the pointer has
    /// moved since.
    told: Option<Instant>,
    moved: bool,
}

/// Where the pointer is at each event. iced gives all events that waited, for
/// example for the answer of the plugin, the last place of the pointer.
#[derive(Default)]
struct Track {
    /// A place in the window, and here, that belong together.
    known: Option<(Point, Point)>,
    /// The same of the newest event, right once all that waited are through.
    newest: Option<(Point, Point)>,
}

impl Track {
    /// The pointer went to `position` in the window; `last` is its last place.
    fn go(&mut self, position: Point, last: Option<Point>) -> Option<Point> {
        if let Some(last) = last {
            if self.newest.is_some_and(|(_, at)| at != last) {
                self.known = self.newest;
            }
            self.newest = Some((position, last));
        }
        let (window, at) = self.known.or(self.newest)?;
        Some(at + (position - window))
    }
}

#[derive(Default)]
struct State {
    id: String,
    press: Option<Press>,
    track: Track,
    /// Escape ended a drag and is still held.
    escape: bool,
}

/// Whether `image` holds a picture.
fn reads(image: &iced::widget::svg::Handle) -> bool {
    use iced::advanced::svg::Data;
    let options = resvg::usvg::Options::default();
    let read = |bytes: &[u8]| resvg::usvg::Tree::from_data(bytes, &options).is_ok();
    match image.data() {
        Data::Bytes(bytes) => read(bytes),
        Data::Path(path) => std::fs::read(path).is_ok_and(|bytes| read(&bytes)),
    }
}

impl Preview<'_> {
    /// Where the picture is; `None` when it shows nothing.
    fn place(&self, renderer: &Renderer, bounds: Rectangle) -> Option<Rectangle> {
        let place = match &self.units {
            Units::Marks(_) => bounds,
            Units::Parts(image) => {
                let size = renderer.measure_svg(image);
                // What the GPU renderer says of a picture it can't read.
                if size == Size::new(1, 1) && !reads(image) {
                    return None;
                }
                let size = Size::new(size.width as f32, size.height as f32);
                let size = ContentFit::Contain.fit(size, bounds.size());
                let corner = Point::new(
                    bounds.center_x() - size.width / 2.0,
                    bounds.center_y() - size.height / 2.0,
                );
                Rectangle::new(corner, size)
            }
        };
        // An image without a size gives no numbers.
        (place.width > 0.0 && place.height > 0.0).then_some(place)
    }

    fn tell(
        &self,
        shell: &mut Shell<'_, Message>,
        place: Rectangle,
        action: &'static str,
        start: [f32; 2],
        now: Option<Point>,
    ) {
        let now = now.map(|now| self.reported(place, now));
        let points = std::iter::once(start).chain(now).collect();
        shell.publish((self.send)(action, points));
    }

    fn reported(&self, place: Rectangle, point: Point) -> [f32; 2] {
        let at = point - place.position();
        match self.units {
            Units::Marks(width) => {
                let scale = super::sketch::fit(width, place.width);
                [at.x / scale, at.y / scale]
            }
            Units::Parts(_) => [at.x / place.width, at.y / place.height],
        }
    }

    /// The user breaks the drag off, if there is one.
    fn cancel(&self, state: &mut State, place: Rectangle, shell: &mut Shell<'_, Message>) -> bool {
        let Some(press) = state.press.take() else {
            return false;
        };
        if press.drag && self.on == PointerUse::Live {
            self.tell(shell, place, "drag_cancel", press.start, None);
        }
        shell.request_redraw();
        press.drag
    }
}

impl Widget<Message, Theme, Renderer> for Preview<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            id: self.id.to_owned(),
            ..State::default()
        })
    }

    fn diff(&mut self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        // Another preview in the same place does not take over a drag.
        if state.id != self.id {
            *state = State {
                id: self.id.to_owned(),
                ..State::default()
            };
        }
        tree.diff_children(std::slice::from_mut(&mut self.picture));
    }

    fn size(&self) -> Size<Length> {
        self.picture.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.picture
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        let picture = &mut tree.children[0];
        self.picture
            .as_widget_mut()
            .update(picture, event, layout, cursor, renderer, shell, viewport);
        let state = tree.state.downcast_mut::<State>();
        let Some(place) = self.place(renderer, layout.bounds()) else {
            state.press = None;
            return;
        };
        // Also from outside of the picture, or of the list it scrolls in.
        let pointer = cursor.land().position();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(from) = cursor.position_over(place) else {
                    return;
                };
                // Scrolled since, or this press waited with later moves.
                if state.track.newest.is_some_and(|(_, at)| at != from) {
                    state.track = Track::default();
                }
                state.press = Some(Press {
                    from,
                    start: self.reported(place, from),
                    now: from,
                    drag: false,
                    told: None,
                    moved: false,
                });
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::WheelScrolled { .. }) => state.track = Track::default(),
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let at = state.track.go(*position, pointer);
                let (Some(press), Some(at)) = (&mut state.press, at) else {
                    return;
                };
                press.now = at;
                press.moved = true;
                if !press.drag && self.on != PointerUse::Click && at.distance(press.from) > CLICK {
                    press.drag = true;
                }
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let Some(press) = state.press.take() else {
                    return;
                };
                if press.drag {
                    self.tell(shell, place, "drop", press.start, Some(press.now));
                } else if press.now.distance(press.from) <= CLICK {
                    self.tell(shell, place, "click", press.start, None);
                }
                shell.request_redraw();
                shell.capture_event();
                return;
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if self.cancel(state, place, shell) {
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(Named::Escape),
                repeat,
                ..
            }) => {
                state.escape = self.cancel(state, place, shell) || (state.escape && *repeat);
                if state.escape {
                    // The key ends the drag only, not the window too.
                    crate::ui::dropdown_list::mark_dropdown_escape_captured();
                    shell.capture_event();
                }
            }
            Event::Window(window::Event::Unfocused) => {
                self.cancel(state, place, shell);
            }
            _ => {}
        }
        let Some(press) = state.press.as_mut() else {
            return;
        };
        if self.on != PointerUse::Live || !press.drag || !press.moved {
            return;
        }
        match press
            .told
            .map(|told| told + TELL)
            .filter(|due| Instant::now() < *due)
        {
            // The last place of a pointer that then rests is told too.
            Some(due) => shell.request_redraw_at(due),
            None => {
                press.told = Some(Instant::now());
                press.moved = false;
                self.tell(shell, place, "drag", press.start, Some(press.now));
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        if state.press.as_ref().is_some_and(|press| press.drag) {
            return mouse::Interaction::Grabbing;
        }
        let place = self.place(renderer, layout.bounds());
        match place.and_then(|place| cursor.position_over(place)) {
            None => mouse::Interaction::None,
            Some(_) if self.on == PointerUse::Click => mouse::Interaction::Pointer,
            Some(_) => mouse::Interaction::Grab,
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.picture
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        self.picture.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "preview_pointer_tests.rs"]
mod tests;
