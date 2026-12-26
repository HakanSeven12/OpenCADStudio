//! The arrow keys in the lists and grids of dialogs and panels. A step
//! stops at the first and the last entry and at the ends of a row: it never
//! wraps.

use crate::ui::messages::ArrowKey;

/// The entry an arrow key moves to from `at`, in `len` entries laid out
/// `columns` wide (1 for a plain list, where Left and Right do nothing).
/// `None` when the key would leave the list or the row. With nothing
/// selected yet, any arrow picks the first entry.
pub fn step(at: Option<usize>, len: usize, columns: usize, direction: ArrowKey) -> Option<usize> {
    let columns = columns.max(1);
    let Some(at) = at else {
        return (len > 0).then_some(0);
    };
    let next = match direction {
        ArrowKey::Left if at % columns > 0 => Some(at - 1),
        ArrowKey::Right if at % columns + 1 < columns => Some(at + 1),
        ArrowKey::Up => at.checked_sub(columns),
        ArrowKey::Down => Some(at + columns),
        ArrowKey::Left | ArrowKey::Right => None,
    };
    next.filter(|&next| next < len)
}

/// Where a list is scrolled, as the list last reported it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ListView {
    pub offset: f32,
    pub height: f32,
    pub content: f32,
}

/// The rows of each list that uses `ListView` sit one pixel apart.
const ROW_SPACING: f32 = 1.0;

impl ListView {
    /// What a scrollable reports in its `on_scroll`.
    pub fn from_viewport(viewport: iced::widget::scrollable::Viewport) -> Self {
        ListView {
            offset: viewport.absolute_offset().y,
            height: viewport.bounds().height,
            content: viewport.content_bounds().height,
        }
    }

    /// The offset that brings row `index` of `count` fully into view, moving
    /// as little as possible. `None` when it is already in view.
    pub fn offset_for_row(self, index: usize, count: usize) -> Option<f32> {
        if count == 0 {
            return None;
        }
        let pitch = (self.content + ROW_SPACING) / count as f32;
        let top = pitch * index as f32;
        let bottom = top + pitch - ROW_SPACING;
        if top < self.offset {
            Some(top)
        } else if bottom > self.offset + self.height {
            Some(bottom - self.height)
        } else {
            None
        }
    }
}

/// Up and Down in one list of a dialog or a panel, and where that list is
/// scrolled.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ListKeys {
    /// A click in the list turns the keys on; typing in a field turns them
    /// off, so an arrow there does not move the selection.
    pub active: bool,
    /// `None` until the list reports a scroll position; a list that fits
    /// never does.
    pub view: Option<ListView>,
}

impl ListKeys {
    /// Scrolls the list `id` as little as possible to show row `index` of
    /// `count`, the row a key reached. No task when the row is in view.
    pub fn show_row<T: Send + 'static>(
        &mut self,
        id: iced::widget::Id,
        index: usize,
        count: usize,
    ) -> iced::Task<T> {
        let Some(view) = self.view.as_mut() else {
            return iced::Task::none();
        };
        let Some(offset) = view.offset_for_row(index, count) else {
            return iced::Task::none();
        };
        // Known at once, for the next key before the list reports back.
        view.offset = offset;
        iced::widget::operation::scroll_to(
            id,
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: offset },
        )
    }
}

/// Scrolls the list `list_id` as little as possible to show the container
/// `item_id` in it. Nothing moves when the item is in view or not drawn.
pub fn show_item<T: Send + 'static>(
    list_id: iced::widget::Id,
    item_id: iced::widget::Id,
) -> iced::Task<T> {
    iced::advanced::widget::operate(ShowItem::new(list_id, item_id))
}

/// The items may differ in height, so the operation reads where the item is.
pub(crate) struct ShowItem {
    list_id: iced::widget::Id,
    item_id: iced::widget::Id,
    /// The frame of the list, and how far it is scrolled.
    pub(crate) list: Option<(iced::Rectangle, f32)>,
    pub(crate) item: Option<iced::Rectangle>,
}

impl ShowItem {
    pub(crate) fn new(list_id: iced::widget::Id, item_id: iced::widget::Id) -> Self {
        Self { list_id, item_id, list: None, item: None }
    }

    /// The offset that shows the item; none when it is in view.
    pub(crate) fn offset(&self) -> Option<f32> {
        let ((list, offset), item) = (self.list?, self.item?);
        // The bounds of an item do not move with the scroll offset.
        let top = item.y - list.y;
        let bottom = top + item.height;
        if top < offset || item.height > list.height {
            Some(top).filter(|top| *top != offset)
        } else if bottom > offset + list.height {
            Some(bottom - list.height)
        } else {
            None
        }
    }
}

impl<T: Send + 'static> iced::advanced::widget::Operation<T> for ShowItem {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<T>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        _content_bounds: iced::Rectangle,
        translation: iced::Vector,
        _state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(&self.list_id) {
            self.list = Some((bounds, translation.y));
        }
    }

    fn container(&mut self, id: Option<&iced::widget::Id>, bounds: iced::Rectangle) {
        if id == Some(&self.item_id) && self.item.is_none() {
            self.item = Some(bounds);
        }
    }

    fn finish(&self) -> iced::advanced::widget::operation::Outcome<T> {
        use iced::advanced::widget::operation::{Outcome, scrollable::scroll_to};
        match self.offset() {
            Some(y) => Outcome::Chain(Box::new(scroll_to(
                self.list_id.clone(),
                iced::widget::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(y),
                },
            ))),
            None => Outcome::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ArrowKey::{Down, Left, Right, Up};

    #[test]
    fn a_list_stops_at_the_first_and_the_last_entry() {
        assert_eq!(step(Some(0), 3, 1, Down), Some(1));
        assert_eq!(step(Some(1), 3, 1, Up), Some(0));
        assert_eq!(step(Some(0), 3, 1, Up), None);
        assert_eq!(step(Some(2), 3, 1, Down), None);
    }

    #[test]
    fn left_and_right_do_nothing_in_a_list() {
        assert_eq!(step(Some(1), 3, 1, Left), None);
        assert_eq!(step(Some(1), 3, 1, Right), None);
    }

    #[test]
    fn a_grid_stops_at_the_row_ends() {
        // Two rows of five: 0 1 2 3 4 / 5 6 7 8 9.
        assert_eq!(step(Some(4), 10, 5, Right), None, "end of the first row");
        assert_eq!(step(Some(5), 10, 5, Left), None, "start of the second row");
        assert_eq!(step(Some(3), 10, 5, Right), Some(4));
        assert_eq!(step(Some(6), 10, 5, Left), Some(5));
    }

    #[test]
    fn a_grid_stops_at_the_top_and_the_bottom() {
        assert_eq!(step(Some(2), 10, 5, Down), Some(7));
        assert_eq!(step(Some(7), 10, 5, Up), Some(2));
        assert_eq!(step(Some(2), 10, 5, Up), None);
        assert_eq!(step(Some(7), 10, 5, Down), None);
    }

    #[test]
    fn a_short_last_row_stops_a_step_down_past_its_end() {
        // 0 1 2 / 3: nothing under 1 and 2.
        assert_eq!(step(Some(0), 4, 3, Down), Some(3));
        assert_eq!(step(Some(1), 4, 3, Down), None);
        assert_eq!(step(Some(3), 4, 3, Right), None);
    }

    #[test]
    fn with_nothing_selected_any_arrow_picks_the_first_entry() {
        for direction in [Up, Down, Left, Right] {
            assert_eq!(step(None, 3, 1, direction), Some(0));
        }
        assert_eq!(
            step(None, 0, 1, Down),
            None,
            "an empty list has no first entry"
        );
    }

    #[test]
    fn zero_columns_count_as_one() {
        assert_eq!(step(Some(0), 3, 0, Down), Some(1));
    }

    #[test]
    fn a_row_below_the_view_scrolls_just_into_view() {
        // Ten rows 22 tall, 1 apart; the view shows 100.
        let view = ListView {
            offset: 0.0,
            height: 100.0,
            content: 10.0 * 23.0 - 1.0,
        };
        assert_eq!(view.offset_for_row(3, 10), None);
        assert_eq!(view.offset_for_row(4, 10), Some(14.0));
        let scrolled = ListView {
            offset: 50.0,
            ..view
        };
        assert_eq!(scrolled.offset_for_row(1, 10), Some(23.0));
        assert_eq!(view.offset_for_row(0, 0), None);
    }

    #[test]
    fn the_row_a_key_reaches_is_shown_and_the_next_key_knows_the_new_offset() {
        let id = || iced::widget::Id::new("list");
        let mut keys = ListKeys::default();
        let task: iced::Task<()> = keys.show_row(id(), 9, 10);
        assert_eq!(task.units(), 0, "a list that never scrolled fits");

        // Ten rows 22 tall, 1 apart; the view shows 100.
        keys.view = Some(ListView {
            offset: 0.0,
            height: 100.0,
            content: 10.0 * 23.0 - 1.0,
        });
        let task: iced::Task<()> = keys.show_row(id(), 3, 10);
        assert_eq!(task.units(), 0, "in view: the list stays");
        let task: iced::Task<()> = keys.show_row(id(), 4, 10);
        assert_eq!(task.units(), 1, "below the view: the list scrolls");
        assert_eq!(keys.view.unwrap().offset, 14.0);
        let task: iced::Task<()> = keys.show_row(id(), 4, 10);
        assert_eq!(task.units(), 0, "the first step already counted");
    }
}
