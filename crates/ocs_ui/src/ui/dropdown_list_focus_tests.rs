//! The keyboard focus of the drop-down ([`PickList`]): Tab can put the focus
//! on it, Space or Enter then opens it, and a press anywhere takes the focus
//! away.

use super::*;
use iced::advanced::layout::Limits;
use iced::advanced::widget::operation::{focusable, Outcome};
use iced::keyboard::{Location, Modifiers};

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Opened,
}

type DropDown =
    PickList<'static, &'static str, &'static [&'static str], &'static str, Msg, Theme, ()>;

fn drop_down(usable: bool) -> DropDown {
    let list = pick_list(Some("a"), &["a", "b"][..], |option: &&str| {
        (*option).to_string()
    })
    .on_open(Msg::Opened);
    if usable {
        list.on_select(|_| Msg::Opened)
    } else {
        list
    }
}

/// One drop-down, laid out with the null renderer.
struct Ui {
    drop_down: DropDown,
    tree: Tree,
    node: layout::Node,
}

impl Ui {
    fn new(usable: bool) -> Self {
        let mut drop_down = drop_down(usable);
        let mut tree = Tree::new(&drop_down as &dyn Widget<Msg, Theme, ()>);
        let node = Widget::<Msg, Theme, ()>::layout(
            &mut drop_down,
            &mut tree,
            &(),
            &Limits::new(Size::ZERO, Size::new(200.0, 40.0)),
        );
        Self {
            drop_down,
            tree,
            node,
        }
    }

    fn run<T: 'static>(&mut self, mut operation: Box<dyn Operation<T>>) -> Option<T> {
        loop {
            Widget::<Msg, Theme, ()>::operate(
                &mut self.drop_down,
                &mut self.tree,
                Layout::new(&self.node),
                &(),
                &mut iced::advanced::widget::operation::black_box(operation.as_mut()),
            );
            match operation.finish() {
                Outcome::Chain(next) => operation = next,
                Outcome::Some(output) => return Some(output),
                Outcome::None => return None,
            }
        }
    }

    fn stops(&mut self) -> usize {
        self.run(Box::new(focusable::count()))
            .map_or(0, |count| count.total)
    }

    fn is_focused(&mut self) -> bool {
        self.run(Box::new(focusable::count()))
            .is_some_and(|count| count.focused.is_some())
    }

    fn tab(&mut self) {
        let _ = self.run(Box::new(focusable::focus_next::<()>()));
    }

    fn is_open(&self) -> bool {
        self.tree.state.downcast_ref::<PickListState<()>>().is_open
    }

    /// Gives `event` to the drop-down with the cursor away from it, and
    /// returns the messages it published. With `taken`, another widget
    /// took the event first.
    fn send(&mut self, event: Event, taken: bool) -> Vec<Msg> {
        let mut messages = Vec::new();
        let mut shell = Shell::new(
            &iced_core::window::Headless,
            iced_core::shell::Waker::noop(),
            &mut messages,
        );
        if taken {
            shell.capture_event();
        }
        Widget::<Msg, Theme, ()>::update(
            &mut self.drop_down,
            &mut self.tree,
            &event,
            Layout::new(&self.node),
            mouse::Cursor::Available(Point::new(500.0, 500.0)),
            &(),
            &mut shell,
            &Rectangle::with_size(Size::new(200.0, 40.0)),
        );
        messages
    }
}

fn key(named: Named, modifiers: Modifiers, repeat: bool) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: keyboard::Key::Named(named),
        modified_key: keyboard::Key::Named(named),
        physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
        location: Location::Standard,
        modifiers,
        text: None,
        repeat,
    })
}

#[test]
fn a_drop_down_with_on_select_is_a_tab_stop_and_a_disabled_one_is_not() {
    assert_eq!(Ui::new(true).stops(), 1);
    assert_eq!(Ui::new(false).stops(), 0);
}

#[test]
fn space_or_enter_opens_a_focused_drop_down() {
    for named in [Named::Space, Named::Enter] {
        let mut ui = Ui::new(true);
        assert!(
            ui.send(key(named, Modifiers::empty(), false), false)
                .is_empty(),
            "{named:?} without the focus"
        );
        assert!(!ui.is_open());

        ui.tab();
        assert!(ui.is_focused());
        assert_eq!(
            ui.send(key(named, Modifiers::empty(), false), false),
            [Msg::Opened],
            "{named:?}"
        );
        assert!(ui.is_open());
        assert!(
            ui.is_focused(),
            "the drop-down keeps the focus while it is open"
        );
    }
}

#[test]
fn a_repeated_key_a_modifier_or_a_taken_key_does_not_open_it() {
    let mut ui = Ui::new(true);
    ui.tab();
    assert!(ui.is_focused());
    assert!(
        ui.send(key(Named::Space, Modifiers::empty(), true), false)
            .is_empty(),
        "a repeated key"
    );
    for modifiers in [Modifiers::CTRL, Modifiers::ALT, Modifiers::LOGO] {
        assert!(
            ui.send(key(Named::Space, modifiers, false), false)
                .is_empty(),
            "{modifiers:?}"
        );
    }
    assert!(
        ui.send(key(Named::Space, Modifiers::empty(), false), true)
            .is_empty(),
        "a key another widget took"
    );
    assert!(
        ui.send(key(Named::Tab, Modifiers::empty(), false), false)
            .is_empty(),
        "another key"
    );
    assert!(!ui.is_open());
}

#[test]
fn a_press_anywhere_takes_the_focus_away() {
    for button in [mouse::Button::Left, mouse::Button::Right] {
        let mut ui = Ui::new(true);
        ui.tab();
        assert!(ui.is_focused());
        let _ = ui.send(Event::Mouse(mouse::Event::ButtonPressed(button)), false);
        assert!(!ui.is_focused(), "{button:?}");
        assert!(
            !ui.is_open(),
            "a press away from the drop-down does not open it"
        );
    }

    let mut ui = Ui::new(true);
    ui.tab();
    assert!(ui.is_focused());
    let _ = ui.send(
        Event::Touch(touch::Event::FingerPressed {
            id: touch::Finger(0),
            position: Point::new(500.0, 500.0),
        }),
        false,
    );
    assert!(!ui.is_focused(), "a touch");
}

#[test]
fn a_focused_drop_down_draws_a_ring_in_its_text_colour() {
    let style = Style {
        text_color: iced::Color::from_rgb(0.0, 0.5, 0.0),
        ..default(&Theme::Light, Status::Active)
    };
    let bounds = Rectangle::new(Point::new(10.0, 20.0), Size::new(120.0, 24.0));

    assert!(
        focus_ring(false, bounds, &style).is_none(),
        "no ring without the focus"
    );

    let ring = focus_ring(true, bounds, &style).expect("a ring while focused");
    assert_eq!(
        ring.bounds, bounds,
        "the ring is inside the drop-down's bounds"
    );
    assert_eq!(ring.border.color, style.text_color);
    assert_eq!(ring.border.width, FOCUS_RING_WIDTH);
    assert_eq!(ring.border.radius, style.border.radius);
}

#[test]
fn a_drop_down_over_a_text_field_opens_from_its_arrow_as_wide_as_the_field() {
    let mut ui = Ui::new(true);
    ui.drop_down = drop_down(true).width(Length::Fill).arrow_only(32.0);
    let limits = Limits::new(Size::ZERO, Size::new(200.0, 40.0));
    ui.node =
        Widget::<Msg, Theme, ()>::layout(&mut ui.drop_down, &mut ui.tree, &(), &limits);
    let press = |ui: &mut Ui, x: f32| {
        let mut messages = Vec::new();
        let mut shell = Shell::new(
            &iced_core::window::Headless,
            iced_core::shell::Waker::noop(),
            &mut messages,
        );
        Widget::<Msg, Theme, ()>::update(
            &mut ui.drop_down,
            &mut ui.tree,
            &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Layout::new(&ui.node),
            mouse::Cursor::Available(Point::new(x, 10.0)),
            &(),
            &mut shell,
            &Rectangle::with_size(Size::new(200.0, 40.0)),
        );
        shell.is_event_captured()
    };

    assert!(!press(&mut ui, 100.0), "the text field gets the press");
    assert!(!ui.is_open());
    assert!(press(&mut ui, 190.0));
    assert!(ui.is_open());

    let screen = Rectangle::with_size(Size::new(400.0, 400.0));
    let mut menu = Widget::<Msg, Theme, ()>::overlay(
        &mut ui.drop_down,
        &mut ui.tree,
        Layout::new(&ui.node),
        &(),
        &screen,
        Vector::ZERO,
    )
    .expect("the open list");
    let node = menu.as_overlay_mut().layout(&(), screen.size());
    assert_eq!(node.size().width, 200.0);
}
