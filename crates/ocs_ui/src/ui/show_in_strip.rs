//! Scrolls a one-line strip sideways until one of its items is wholly in view.

use iced::advanced::widget::operation::{Operation, Outcome, Scrollable};
use iced::advanced::widget::Id;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Rectangle, Vector};

/// Shows the container `item` in the scrollable `strip`; nothing happens when
/// either is not on screen or the item already is in view.
pub fn show_in_strip<T: 'static>(strip: Id, item: Id) -> impl Operation<T> {
    Find { strip, item, at: None }
}

/// Reads where the item is laid out: a strip is visited before its items.
struct Find {
    strip: Id,
    item: Id,
    at: Option<Rectangle>,
}

impl<T: 'static> Operation<T> for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        if self.at.is_none() {
            operate(self);
        }
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&self.item) {
            self.at = Some(bounds);
        }
    }

    fn finish(&self) -> Outcome<T> {
        match self.at {
            Some(at) => Outcome::Chain(Box::new(Show { strip: self.strip.clone(), at })),
            None => Outcome::None,
        }
    }
}

struct Show {
    strip: Id,
    at: Rectangle,
}

impl<T> Operation<T> for Show {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn scrollable(&mut self, id: Option<&Id>, bounds: Rectangle, content_bounds: Rectangle, translation: Vector, state: &mut dyn Scrollable) {
        if id != Some(&self.strip) {
            return;
        }
        let start = self.at.x - content_bounds.x;
        let end = start + self.at.width;
        let x = if start < translation.x || self.at.width > bounds.width {
            start
        } else if end > translation.x + bounds.width {
            end - bounds.width
        } else {
            return;
        };
        state.scroll_to(AbsoluteOffset { x: Some(x), y: None });
    }
}
