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
