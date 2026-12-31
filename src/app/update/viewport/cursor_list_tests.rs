//! The list of matches at the cursor takes the mouse: a click picks a row,
//! and a click in the drawing closes the list.

use super::*;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::{PaneMsg, ViewportMsg};

const WINDOW: iced::Size = iced::Size::new(1280.0, 900.0);

/// A drawing with `typed` at the cursor and its list open.
fn typing(typed: &str) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = true;
    app.prefs.dyn_prompt = true;
    type_text(&mut app, typed);
    assert!(app.cursor_list_open());
    app
}

/// Types `text` and lets the pause before the list opens pass.
fn type_text(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    app.command_line.typed_at = None;
}

fn press_and_release(app: &mut OpenCADStudio, at: Point) {
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
}

/// Whether a click so far left a press or a selection box behind.
fn gesture(app: &OpenCADStudio) -> bool {
    let sel = app.tabs[app.active_tab].scene.selection.borrow();
    sel.input.left_down || sel.gesture.box_anchor.is_some()
}

/// What the window sends for the pointer going through `points` and then,
/// with `click`, a left click there.
fn window_messages(app: &OpenCADStudio, points: &[Point], click: bool) -> Vec<Message> {
    use iced::mouse::{Button, Event as Mouse};
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), WINDOW, app.view_main());
    for &position in points {
        ui.point_at(position);
        let _ = ui.simulate([iced::Event::Mouse(Mouse::CursorMoved { position })]);
    }
    if click {
        let _ = ui.simulate([
            iced::Event::Mouse(Mouse::ButtonPressed(Button::Left)),
            iced::Event::Mouse(Mouse::ButtonReleased(Button::Left)),
        ]);
    }
    ui.into_messages().collect()
}

#[test]
fn a_click_on_a_row_runs_it_and_the_drawing_hears_nothing() {
    crate::ui::with_headless_ui(|| {
        let mut app = typing("LIN");
        // The crosshairs stand where the drawing heard the pointer last.
        let at = Point::new(WINDOW.width * 0.5, WINDOW.height * 0.5);
        for message in window_messages(&app, &[at], false) {
            let _ = app.update(message);
        }
        let crosshairs = app.tabs[app.active_tab].last_cursor_screen;
        assert_ne!(
            crosshairs,
            Point::ORIGIN,
            "the drawing hears a move beside the list"
        );

        // The second row, which Enter would not take: 14 pixels off the
        // crosshairs, under the prompt and the first row (19 pixels each).
        let (rows, highlighted) = app.command_line.dynamic_prompt_rows();
        assert_eq!(highlighted, 0);
        let expected = rows[1].label.clone();
        let row = Point::new(at.x + 14.0 + 10.0, at.y + 14.0 + 19.0 * 2.5);
        let messages = window_messages(&app, &[row], true);
        assert!(
            !messages.iter().any(|m| matches!(
                m,
                Message::Viewport(
                    ViewportMsg::Move(_) | ViewportMsg::LeftPressAt(_) | ViewportMsg::LeftPress
                ) | Message::Pane(PaneMsg::Move(..) | PaneMsg::PressAt(..) | PaneMsg::Press(_))
            )),
            "{messages:?}"
        );
        let picks: Vec<_> = messages
            .iter()
            .filter_map(|m| match m {
                Message::CommandLine(CommandLineMsg::SuggestionPick(name)) => Some(name.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(picks, [expected]);
        for message in messages {
            let _ = app.update(message);
        }
        assert!(app.command_line.input.is_empty() && !app.cursor_list_open());
        assert_eq!(app.tabs[app.active_tab].last_cursor_screen, crosshairs);
    });
}

#[test]
fn a_click_in_the_drawing_closes_the_list_and_picks_nothing() {
    let mut app = typing("LIN");
    let at = Point::new(300.0, 200.0);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    assert!(!app.cursor_list_open());
    assert_eq!(app.command_line.input, "LIN", "what is typed stays");
    assert!(!gesture(&app));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    assert!(!gesture(&app));
    // The next click is an ordinary one: it starts a selection box.
    press_and_release(&mut app, at);
    assert!(gesture(&app));
}

#[test]
fn the_next_letter_opens_a_closed_list_again() {
    let mut app = typing("LIN");
    press_and_release(&mut app, Point::new(300.0, 200.0));
    type_text(&mut app, "LINE");
    assert!(app.cursor_list_open());
    // The same text typed anew is a new list too.
    press_and_release(&mut app, Point::new(300.0, 200.0));
    type_text(&mut app, "");
    type_text(&mut app, "LINE");
    assert!(app.cursor_list_open());
}

/// With the choice in Options, a shown command line lists them itself; hidden
/// (Ctrl+9), the list is at the cursor again.
#[test]
fn a_shown_command_line_lists_the_matches_without_a_click_on_it() {
    crate::ui::with_headless_ui(|| {
        let mut app = typing("LIN");
        app.prefs.suggestions_at_command_line = true;
        app.prefs.command_line_hidden = true;
        assert!(app.cursor_list_open());
        app.prefs.command_line_hidden = false;
        assert!(!app.command_line.claimed);
        assert!(!app.cursor_list_open(), "one list, not two");
        let (rows, _) = app.command_line.dynamic_prompt_rows();
        let second = rows[1].label.clone();
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), WINDOW, app.view_main());
        assert!(ui.find(second.as_str()).is_ok(), "{second} is not listed");
    });
}
