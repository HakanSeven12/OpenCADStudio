//! The list of matches at the cursor: what it takes from the drawing under
//! it, and what it leaves alone.

use super::*;
use crate::command::DynGuide;
use crate::ui::command_line::{CommandLineMsg, CursorRow};
use canvas::Program;
use iced::event::Status;
use mouse::{Button, Event as Mouse};

const BOUNDS: iced::Rectangle = iced::Rectangle {
    x: 100.0,
    y: 50.0,
    width: 800.0,
    height: 600.0,
};

/// The list for "LI" with the crosshairs at `cursor` (drawing pixels).
struct List {
    canvas: DynInputCanvas,
    state: CursorListState,
}

impl List {
    fn at(cursor: Point) -> Self {
        let suggestions = ["LINE", "LIST", "LIMITS"]
            .map(|name| CursorRow {
                icon: None,
                label: name.into(),
                pick: CommandLineMsg::SuggestionPick(name.into()),
                summary: None,
            })
            .to_vec();
        Self {
            canvas: DynInputCanvas {
                outline_text: false,
                cursor_screen: cursor,
                guide_end: None,
                base_screen: None,
                ref_screen: None,
                label_screen: None,
                guide: DynGuide::None,
                boxes: Vec::new(),
                prompt: "LI".into(),
                tracking_hint: None,
                inline_completion: None,
                suggestions,
                highlighted: 0,
                bottom_inset: 0.0,
            },
            state: CursorListState::default(),
        }
    }

    fn block(&self) -> iced::Rectangle {
        self.canvas
            .open_list(&self.state, BOUNDS.size())
            .expect("the list is open")
    }

    /// The middle of row `row`; the prompt is row 0.
    fn row(&self, row: usize) -> Point {
        let block = self.block();
        Point::new(block.center_x(), block.y + DYN_BOX_H * (row as f32 + 0.5))
    }

    /// Sends one event: what it published, and whether the drawing is kept
    /// from it.
    fn send(&mut self, event: Mouse) -> (Option<Message>, bool) {
        let action = self.canvas.update(
            &mut self.state,
            &iced::Event::Mouse(event),
            BOUNDS,
            mouse::Cursor::Unavailable,
        );
        action.map_or((None, false), |action| {
            let (message, _, status) = action.into_inner();
            (message, status == Status::Captured)
        })
    }

    /// Moves the pointer to `at`. The crosshairs follow when the drawing
    /// hears the move.
    fn move_to(&mut self, at: Point) -> bool {
        let position = Point::new(at.x + BOUNDS.x, at.y + BOUNDS.y);
        let (_, captured) = self.send(Mouse::CursorMoved { position });
        if !captured {
            self.canvas.cursor_screen = at;
        }
        captured
    }

    fn interaction(&self, at: Point) -> mouse::Interaction {
        let at = Point::new(at.x + BOUNDS.x, at.y + BOUNDS.y);
        self.canvas
            .mouse_interaction(&self.state, BOUNDS, mouse::Cursor::Available(at))
    }
}

fn picked(message: Option<Message>) -> Option<String> {
    match message {
        Some(Message::CommandLine(CommandLineMsg::SuggestionPick(name))) => Some(name),
        None => None,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn the_pointer_reaches_a_row_and_a_click_picks_it() {
    let mut list = List::at(Point::new(200.0, 200.0));
    let (block, target) = (list.block(), list.row(2));
    // Step by step from the crosshairs to the row: the list holds its place.
    for step in 1..=20 {
        let t = step as f32 / 20.0;
        list.move_to(Point::new(
            200.0 + (target.x - 200.0) * t,
            200.0 + (target.y - 200.0) * t,
        ));
        assert_eq!(list.block(), block, "step {step}");
    }
    assert!(
        list.canvas.cursor_screen.x < block.x,
        "the crosshairs stay outside the list"
    );
    assert_eq!(list.interaction(target), mouse::Interaction::Pointer);
    assert!(list.send(Mouse::ButtonPressed(Button::Left)).1);
    let (message, captured) = list.send(Mouse::ButtonReleased(Button::Left));
    assert_eq!(picked(message).as_deref(), Some("LIST"));
    assert!(captured);
}

#[test]
fn the_list_stays_where_it_opened_while_the_pointer_moves() {
    let mut list = List::at(Point::new(200.0, 200.0));
    let opened = list.block();
    for away in [(150.0, 180.0), (200.0, 60.0), (190.0, 420.0), (20.0, 200.0)] {
        assert!(!list.move_to(Point::new(away.0, away.1)));
        assert_eq!(list.block(), opened, "pointer at {away:?}");
    }
    let on_row = list.row(1);
    assert!(list.move_to(on_row));
    let outside = Point::new(500.0, 400.0);
    assert!(
        !list.move_to(outside),
        "the drawing hears the pointer again"
    );
    assert_eq!(list.block(), opened);
    assert_eq!(list.interaction(outside), mouse::Interaction::None);
}

#[test]
fn a_press_slid_off_its_row_and_a_click_on_the_prompt_pick_nothing() {
    let mut list = List::at(Point::new(200.0, 200.0));
    list.move_to(list.row(1));
    assert!(list.send(Mouse::ButtonPressed(Button::Left)).1);
    list.move_to(list.row(3));
    let (message, captured) = list.send(Mouse::ButtonReleased(Button::Left));
    assert_eq!((picked(message), captured), (None, true));

    list.move_to(list.row(0));
    assert_eq!(list.interaction(list.row(0)), mouse::Interaction::Idle);
    assert!(list.send(Mouse::ButtonPressed(Button::Left)).1);
    let (message, captured) = list.send(Mouse::ButtonReleased(Button::Left));
    assert_eq!((picked(message), captured), (None, true));
}

#[test]
fn a_press_in_the_drawing_and_its_drag_pass_the_list_by() {
    let mut list = List::at(Point::new(200.0, 200.0));
    let on_row = list.row(1);
    assert!(!list.send(Mouse::ButtonPressed(Button::Middle)).1);
    assert!(!list.move_to(on_row), "a pan goes on under the list");
    assert_eq!(list.interaction(list.row(1)), mouse::Interaction::None);
    assert!(!list.send(Mouse::ButtonReleased(Button::Middle)).1);
    // The button is up: the list takes the pointer again.
    assert!(list.move_to(list.row(1)));
}

#[test]
fn a_panel_above_the_list_keeps_the_pointer() {
    let mut list = List::at(Point::new(200.0, 200.0));
    let at = list.row(1);
    let position = Point::new(at.x + BOUNDS.x, at.y + BOUNDS.y);
    let above = mouse::Cursor::Available(position).levitate();
    for event in [
        Mouse::CursorMoved { position },
        Mouse::ButtonPressed(Button::Left),
    ] {
        let taken = list
            .canvas
            .update(&mut list.state, &iced::Event::Mouse(event), BOUNDS, above);
        assert!(taken.is_none(), "{event:?}");
    }
    assert!(list.state.pressed.is_none());
}

#[test]
fn every_row_is_in_reach_at_the_bottom_and_the_right_edge() {
    // Four rows fit under the crosshairs, but not above the command line.
    let cursor = Point::new(790.0, 500.0);
    let mut list = List::at(cursor);
    assert!(list.block().y > cursor.y);
    list.canvas.bottom_inset = 50.0;
    let block = list.block();
    assert!(
        block.x + block.width <= cursor.x && block.x >= 0.0,
        "{block:?}"
    );
    assert!(block.y + block.height <= BOUNDS.height - 50.0, "{block:?}");
    assert!(
        !block.contains(cursor),
        "the list does not open under the pointer"
    );
    assert!(list.move_to(list.row(3)));
    assert_eq!(list.block(), block, "it holds its place there too");
}

#[test]
fn without_a_list_the_prompt_takes_nothing_and_follows_the_pointer() {
    let mut list = List::at(Point::new(200.0, 200.0));
    list.move_to(list.row(1));
    list.canvas.suggestions.clear();
    let _ = list.canvas.update(
        &mut list.state,
        &iced::Event::Window(iced::window::Event::RedrawRequested(
            std::time::Instant::now(),
        )),
        BOUNDS,
        mouse::Cursor::Unavailable,
    );
    assert!(
        list.state.held.is_none(),
        "a list opened later starts at the crosshairs"
    );
    let at = Point::new(220.0, 224.0);
    assert!(!list.move_to(at));
    assert_eq!(list.interaction(at), mouse::Interaction::None);
    assert!(!list.send(Mouse::ButtonPressed(Button::Left)).1);
}
