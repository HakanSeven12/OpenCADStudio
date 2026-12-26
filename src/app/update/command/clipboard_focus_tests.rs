//! What the paste shortcut finds in the focus: a text field, the command line
//! or neither. A disabled text field reports itself but not its focus, so the
//! next widget's focus is not its own.

use super::PasteFocusProbe;
use crate::app::PasteFocus;
use iced::advanced::widget::operation::{Focusable, Operation, Outcome};
use iced::advanced::widget::Id;
use iced::widget::text_input;
use iced::{Point, Rectangle, Size};

type Field = text_input::State<<iced::Renderer as iced::advanced::text::Renderer>::Paragraph>;

fn row(at: f32) -> Rectangle {
    Rectangle::new(Point::new(0.0, at * 30.0), Size::new(200.0, 24.0))
}

fn focused() -> Field {
    let mut state = Field::new();
    state.focus();
    state
}

fn found(probe: &PasteFocusProbe) -> PasteFocus {
    match probe.finish() {
        Outcome::Some(focus) => focus,
        _ => panic!("the probe gives a focus"),
    }
}

#[test]
fn a_focused_text_field_or_command_line_is_found() {
    for (id, expected) in [
        (None, PasteFocus::Field),
        (
            Some(Id::new(crate::ui::command_line::CMD_INPUT_ID)),
            PasteFocus::CommandLine,
        ),
    ] {
        let mut probe = PasteFocusProbe::default();
        let mut field = focused();
        probe.text_input(id.as_ref(), row(0.0), &mut field);
        probe.focusable(id.as_ref(), row(0.0), &mut field);
        assert!(found(&probe) == expected, "{id:?}");
    }
}

#[test]
fn the_focus_of_the_widget_after_a_disabled_field_is_not_the_fields() {
    let mut probe = PasteFocusProbe::default();
    let mut disabled = Field::new();
    probe.text_input(None, row(0.0), &mut disabled);
    // A focused text editor: it reports no `text_input`.
    probe.focusable(None, row(1.0), &mut focused());
    assert!(found(&probe) == PasteFocus::None);
}
