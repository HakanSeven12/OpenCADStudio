//! The dialog Tab step stops on every control that a user can work, not only
//! on the text fields: check boxes, buttons, drop-downs, radio buttons and
//! togglers. A control that cannot be used is no stop.

use super::*;
use iced::advanced::layout::{self, Layout, Limits};
use iced::advanced::widget::operation::{self, Operation, Outcome};
use iced::advanced::widget::Tree;
use iced::advanced::Widget;
use iced::widget::{Button, Checkbox, Column, Radio, Space, TextInput, Toggler};
use iced::{Size, Theme};

use crate::ui::dropdown_list;

/// A dialog's controls in one column, laid out with the null renderer.
struct Controls {
    column: Column<'static, (), Theme, ()>,
    tree: Tree,
    node: layout::Node,
}

impl Controls {
    /// A text field, a check box, a button, a drop-down, a radio button and
    /// a toggler, all usable, with a button that has no action between them.
    fn new() -> Self {
        let mut column = Column::new()
            .push(TextInput::<(), Theme, ()>::new("", "").on_input(|_| ()))
            .push(Checkbox::<(), Theme, ()>::new(false).on_toggle(|_| ()))
            .push(Button::<(), Theme, ()>::new(Space::new()).on_press(()))
            .push(Button::<(), Theme, ()>::new(Space::new()))
            .push(
                dropdown_list::pick_list::<&str, _, &str, (), Theme, ()>(
                    Some("a"),
                    &["a", "b"][..],
                    |option| (*option).to_string(),
                )
                .on_select(|_| ()),
            )
            .push(Radio::<(), Theme, ()>::new("", 1_u8, Some(2), |_| ()))
            .push(Toggler::<(), Theme, ()>::new(false).on_toggle(|_| ()));
        let mut tree = Tree::new(&column as &dyn Widget<(), Theme, ()>);
        // A column makes its children's trees in `diff`, not in `Tree::new`.
        Widget::<(), Theme, ()>::diff(&mut column, &mut tree);
        let node = Widget::<(), Theme, ()>::layout(
            &mut column,
            &mut tree,
            &(),
            &Limits::new(Size::ZERO, Size::new(300.0, 600.0)),
        );
        Self { column, tree, node }
    }

    fn run<T: 'static>(&mut self, mut operation: Box<dyn Operation<T>>) -> Option<T> {
        loop {
            Widget::<(), Theme, ()>::operate(
                &mut self.column,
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

    fn step(&mut self, forward: bool) {
        let _ = self.run::<()>(Box::new(TabStep {
            forward,
            counting: true,
            current: 0,
            total: 0,
            focused: None,
            reached: None,
        }));
    }

    /// The number of stops, and the one that has the focus.
    fn stops(&mut self) -> (usize, Option<usize>) {
        let count = self
            .run(Box::new(operation::focusable::count()))
            .expect("count gives a result");
        (count.total, count.focused)
    }
}

#[test]
fn tab_stops_on_each_control_that_can_be_used_and_wraps() {
    let mut controls = Controls::new();
    // The text field, the check box, the button, the drop-down, the radio
    // button and the toggler; not the button with no action.
    assert_eq!(controls.stops(), (6, None));

    for stop in 0..6 {
        controls.step(true);
        assert_eq!(controls.stops(), (6, Some(stop)), "Tab number {}", stop + 1);
    }
    controls.step(true);
    assert_eq!(
        controls.stops(),
        (6, Some(0)),
        "after the last control, the first"
    );
}

#[test]
fn shift_tab_goes_back_through_the_controls() {
    let mut controls = Controls::new();
    controls.step(false);
    assert_eq!(
        controls.stops(),
        (6, Some(5)),
        "Shift+Tab first takes the last control"
    );
    controls.step(false);
    assert_eq!(controls.stops(), (6, Some(4)), "then the drop-down");
}
