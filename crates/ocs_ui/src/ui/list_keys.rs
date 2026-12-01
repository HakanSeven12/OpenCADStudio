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
}
