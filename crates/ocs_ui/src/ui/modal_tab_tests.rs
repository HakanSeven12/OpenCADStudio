//! The dialog Tab step: it wraps at both ends and passes over the fields in
//! a skip container (disabled fields).

use super::*;
use iced::advanced::widget::operation::{Operation, Outcome};
use iced::widget::Id;
use iced::Rectangle;

type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
type Field = iced::widget::text_input::State<Paragraph>;

/// Four fields: `a`, then `disabled` in a skip container, then `b` and `c`.
#[derive(Default)]
struct Fields {
    a: Field,
    disabled: Field,
    b: Field,
    c: Field,
}

impl Fields {
    fn walk(&mut self, operation: &mut dyn Operation<()>) {
        let bounds = Rectangle::default();
        operation.container(None, bounds);
        operation.traverse(&mut |operation| {
            operation.focusable(None, bounds, &mut self.a);
            operation.container(Some(&Id::new(TAB_SKIP_ID)), bounds);
            operation.traverse(&mut |operation| {
                operation.focusable(None, bounds, &mut self.disabled);
            });
            operation.focusable(None, bounds, &mut self.b);
            operation.focusable(None, bounds, &mut self.c);
        });
    }

    fn step(&mut self, forward: bool) {
        let mut operation: Box<dyn Operation<()>> = Box::new(TabStep {
            forward,
            counting: true,
            skip_next: false,
            skip_depth: 0,
            current: 0,
            total: 0,
            focused: None,
        });
        loop {
            self.walk(operation.as_mut());
            match operation.finish() {
                Outcome::Chain(next) => operation = next,
                _ => break,
            }
        }
    }

    fn focused(&self) -> Vec<&'static str> {
        [
            ("a", &self.a),
            ("disabled", &self.disabled),
            ("b", &self.b),
            ("c", &self.c),
        ]
        .into_iter()
        .filter(|(_, field)| field.is_focused())
        .map(|(name, _)| name)
        .collect()
    }
}

#[test]
fn tab_passes_over_a_disabled_field_and_wraps() {
    let mut fields = Fields::default();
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
fn shift_tab_goes_back_and_wraps() {
    let mut fields = Fields::default();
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
fn a_focused_disabled_field_gives_up_the_focus() {
    let mut fields = Fields::default();
    fields.disabled.focus();
    fields.step(true);
    assert_eq!(fields.focused(), ["a"]);
}

#[test]
fn a_dialog_of_disabled_fields_keeps_none_focused() {
    let mut fields = Fields::default();
    let mut operation: Box<dyn Operation<()>> = Box::new(TabStep {
        forward: true,
        counting: true,
        skip_next: false,
        skip_depth: 0,
        current: 0,
        total: 0,
        focused: None,
    });
    fields.disabled.focus();
    // Only the disabled field is walked: no field to count.
    let bounds = Rectangle::default();
    loop {
        operation.container(Some(&Id::new(TAB_SKIP_ID)), bounds);
        operation.traverse(&mut |operation| {
            operation.focusable(None, bounds, &mut fields.disabled);
        });
        match operation.finish() {
            Outcome::Chain(next) => operation = next,
            _ => break,
        }
    }
    assert!(fields.focused().is_empty());
}
