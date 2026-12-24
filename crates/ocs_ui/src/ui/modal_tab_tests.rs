//! The dialog Tab step: it wraps at both ends and passes over the disabled
//! fields (text fields with no `on_input`).

use super::*;
use iced::advanced::layout::{self, Layout, Limits};
use iced::advanced::widget::operation::{Operation, Outcome};
use iced::advanced::widget::Tree;
use iced::advanced::Widget;
use iced::widget::{text_input, Column, TextInput};
use iced::{Size, Theme};

/// A dialog's fields, laid out with the null renderer.
struct Fields {
    column: Column<'static, (), Theme, ()>,
    tree: Tree,
    node: layout::Node,
    names: Vec<&'static str>,
}

impl Fields {
    /// One text field for each name; `disabled` has no `on_input`.
    fn new(names: &[&'static str]) -> Self {
        let mut column = Column::with_children(names.iter().map(|name| {
            let field = TextInput::<(), Theme, ()>::new("", "");
            if *name == "disabled" {
                field.into()
            } else {
                field.on_input(|_| ()).into()
            }
        }));
        let mut tree = Tree::new(&column as &dyn Widget<(), Theme, ()>);
        // A column makes its children's trees in `diff`, not in `Tree::new`.
        Widget::<(), Theme, ()>::diff(&mut column, &mut tree);
        let node = Widget::<(), Theme, ()>::layout(
            &mut column,
            &mut tree,
            &(),
            &Limits::new(Size::ZERO, Size::new(300.0, 300.0)),
        );
        Self {
            column,
            tree,
            node,
            names: names.to_vec(),
        }
    }

    fn state(&mut self, at: usize) -> &mut text_input::State<()> {
        self.tree.children[at]
            .state
            .downcast_mut::<text_input::State<()>>()
    }

    fn operate(&mut self, operation: &mut dyn Operation<()>) {
        Widget::<(), Theme, ()>::operate(
            &mut self.column,
            &mut self.tree,
            Layout::new(&self.node),
            &(),
            operation,
        );
    }

    fn step(&mut self, forward: bool) {
        let mut operation: Box<dyn Operation<()>> = Box::new(TabStep {
            forward,
            counting: true,
            current: 0,
            total: 0,
            focused: None,
            reached: None,
        });
        loop {
            self.operate(operation.as_mut());
            match operation.finish() {
                Outcome::Chain(next) => operation = next,
                _ => break,
            }
        }
    }

    fn focused(&mut self) -> Vec<&'static str> {
        let names = self.names.clone();
        (0..names.len())
            .filter(|&at| self.state(at).is_focused())
            .map(|at| names[at])
            .collect()
    }
}

#[test]
fn tab_passes_over_a_disabled_field_and_wraps() {
    let mut fields = Fields::new(&["a", "disabled", "b", "c"]);
    fields.step(true);
    assert_eq!(fields.focused(), ["a"]);
    fields.step(true);
    assert_eq!(fields.focused(), ["b"], "the disabled field is passed over");
    fields.step(true);
    assert_eq!(fields.focused(), ["c"]);
    fields.step(true);
    assert_eq!(fields.focused(), ["a"], "after the last field, the first");
}

#[test]
fn tab_selects_all_of_the_field_it_reaches() {
    let held = text_input::Value::new("217");
    let mut fields = Fields::new(&["a", "b"]);
    fields.step(true);
    fields.step(true);
    assert_eq!(fields.focused(), ["b"]);
    assert_eq!(
        fields.state(1).cursor().selection(&held),
        Some((0, 3)),
        "typing replaces what the field holds"
    );
}

#[test]
fn shift_tab_goes_back_and_wraps() {
    let mut fields = Fields::new(&["a", "disabled", "b", "c"]);
    fields.step(false);
    assert_eq!(fields.focused(), ["c"], "with no focus, the last field");
    fields.step(false);
    assert_eq!(fields.focused(), ["b"]);
    fields.step(false);
    assert_eq!(fields.focused(), ["a"], "the disabled field is passed over");
    fields.step(false);
    assert_eq!(fields.focused(), ["c"], "before the first field, the last");
}

#[test]
fn after_a_click_in_a_disabled_field_tab_goes_on_from_it() {
    let mut fields = Fields::new(&["a", "disabled", "b", "c"]);
    fields.state(1).focus();
    fields.step(true);
    assert_eq!(fields.focused(), ["b"], "the next field, and only it");

    fields.state(2).unfocus();
    fields.state(1).focus();
    fields.step(false);
    assert_eq!(fields.focused(), ["a"], "the previous field, and only it");
}

#[test]
fn a_dialog_of_disabled_fields_gets_no_focus() {
    let mut fields = Fields::new(&["disabled"]);
    fields.step(true);
    assert!(fields.focused().is_empty());
}

/// The `focused` value of each text field that `dialog_inspect` reports.
fn inspected_focus(inspect: &Inspect) -> Vec<bool> {
    let Outcome::Some(items) = inspect.finish() else {
        panic!("the walk gives the items");
    };
    items
        .as_array()
        .expect("an array")
        .iter()
        .map(|item| item["focused"].as_bool().expect("a `focused` value"))
        .collect()
}

#[test]
fn dialog_inspect_gives_the_focus_of_disabled_fields_too() {
    let mut fields = Fields::new(&["disabled", "a", "disabled", "b"]);
    fields.state(3).focus();
    let mut inspect = Inspect::default();
    fields.operate(&mut iced::advanced::widget::operation::black_box(
        &mut inspect,
    ));
    assert_eq!(inspected_focus(&inspect), [false, false, false, true]);
}

#[test]
fn dialog_inspect_keeps_the_focus_of_the_next_widget_off_a_disabled_field() {
    let mut fields = Fields::new(&["disabled"]);
    let mut inspect = Inspect::default();
    fields.operate(&mut iced::advanced::widget::operation::black_box(
        &mut inspect,
    ));
    // A focused widget that is no text field (a text editor), below the field.
    let mut editor = text_input::State::<()>::new();
    editor.focus();
    let below = iced::Rectangle::new(iced::Point::new(0.0, 100.0), Size::new(300.0, 80.0));
    inspect.focusable(None, below, &mut editor);
    assert_eq!(inspected_focus(&inspect), [false]);
}
