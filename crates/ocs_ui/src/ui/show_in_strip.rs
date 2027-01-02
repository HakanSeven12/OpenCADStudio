//! Scrolls a one-line strip sideways until one of its items is wholly in view.

use iced::advanced::widget::operation::{Operation, Outcome, Scrollable};
use iced::advanced::widget::Id;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Rectangle, Vector};

/// Shows the container `item` in the scrollable `strip`; nothing happens when
/// either is not on screen or the item already is in view.
pub fn show_in_strip<T: 'static>(strip: Id, item: Id) -> impl Operation<T> {
    show_clear_of(strip, item, 0.0)
}

/// [`show_in_strip`] for a strip that fades over `edge` at both ends: the
/// item comes clear of the fades.
pub fn show_clear_of<T: 'static>(strip: Id, item: Id, edge: f32) -> impl Operation<T> {
    Find { strip, item, edge, at: None }
}

/// Reads where the item is laid out: a strip is visited before its items.
struct Find {
    strip: Id,
    item: Id,
    edge: f32,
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
            Some(at) => Outcome::Chain(Box::new(Show { strip: self.strip.clone(), edge: self.edge, at })),
            None => Outcome::None,
        }
    }
}

struct Show {
    strip: Id,
    edge: f32,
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
        let room = (bounds.width, content_bounds.width);
        if let Some(x) = offset_for(start, self.at.width, translation.x, room, self.edge) {
            state.scroll_to(AbsoluteOffset { x: Some(x), y: None });
        }
    }
}

/// The offset that shows an item `width` wide at `start` in a strip scrolled
/// to `now`, as wide as `view` with `content` in it, `edge` from its ends;
/// `None` when it is in view.
fn offset_for(start: f32, width: f32, now: f32, (view, content): (f32, f32), edge: f32) -> Option<f32> {
    let last = (content - view).max(0.0);
    let (first, end) = ((start - edge).clamp(0.0, last), (start + width + edge - view).clamp(0.0, last));
    let x = if now > first || end > first {
        first
    } else if now < end {
        end
    } else {
        return None;
    };
    (x != now).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::offset_for;

    #[test]
    fn an_item_comes_clear_of_the_ends_and_one_in_view_stays() {
        let strip = (100.0, 300.0);
        assert_eq!(offset_for(30.0, 20.0, 0.0, strip, 10.0), None);
        // Under the fade at the right, past it, and back at the left.
        assert_eq!(offset_for(75.0, 20.0, 0.0, strip, 10.0), Some(5.0));
        assert_eq!(offset_for(200.0, 20.0, 0.0, strip, 10.0), Some(130.0));
        assert_eq!(offset_for(40.0, 20.0, 130.0, strip, 10.0), Some(30.0));
        // The first and the last stop at the ends; a wide one shows its start.
        assert_eq!(offset_for(0.0, 20.0, 50.0, strip, 10.0), Some(0.0));
        assert_eq!(offset_for(280.0, 20.0, 0.0, strip, 10.0), Some(200.0));
        assert_eq!(offset_for(280.0, 20.0, 200.0, strip, 10.0), None);
        assert_eq!(offset_for(60.0, 150.0, 0.0, strip, 0.0), Some(60.0));
    }
}
