//! The columns of an MTEXT, and how its lines flow through them (measured).

use document::entities::MTextColumnData;

use crate::entities::mtext_line::LineBox;

pub const MAX_MTEXT_COLUMNS: i32 = 256;

pub fn clamp_mtext_column_count(count: i32) -> i32 {
    count.clamp(1, MAX_MTEXT_COLUMNS)
}

/// Scale the columns of a text along with it.
pub fn scale_columns(columns: &mut MTextColumnData, factor: f64) {
    columns.width *= factor;
    columns.gutter *= factor;
    for height in &mut columns.heights {
        *height *= factor;
    }
}

/// An MTEXT's column layout, flattened from its `column_data`. The lines move
/// to the next column at a `\N` break, or where the one they stand in is full.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MTextColumns {
    /// Dynamic columns: the text takes as many as it needs. Static ones all
    /// have their place, used or not, and the last takes what is left.
    pub dynamic: bool,
    /// Column count. 0 or 1 without `dynamic` means "no column layout".
    pub count: usize,
    /// Width of one column, world units.
    pub width: f32,
    /// Gap between two adjacent columns, world units.
    pub gutter: f32,
    /// Whether logical column flow starts at the opposite side.
    pub flow_reversed: bool,
    /// Whether dynamic columns are all as high as the text's box.
    pub auto_height: bool,
    /// The height of each dynamic column when they are not. One without a
    /// height takes what is left, and so does the one past them.
    pub heights: Vec<f32>,
}

/// A line of the text on its way into a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowLine {
    /// Whether a `\N` break stands before it.
    pub opens_column: bool,
    pub room: LineBox,
    /// The space its paragraph asks for above and below it.
    pub before: f32,
    pub after: f32,
}

/// Where a line stands: its column, and its baseline below the block's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowPlace {
    pub column: usize,
    pub baseline: f32,
}

impl MTextColumns {
    /// Whether the text is set in columns at all.
    pub fn active(&self) -> bool {
        self.width > 1e-6 && (self.dynamic || self.count > 1)
    }

    /// Left edge of column `i`, relative to the text block's own left edge.
    pub fn offset_of(&self, i: usize) -> f32 {
        let physical = if self.flow_reversed {
            self.count.saturating_sub(1).saturating_sub(i)
        } else {
            i
        };
        physical as f32 * (self.width + self.gutter)
    }

    pub fn total_width(&self) -> f32 {
        self.width * self.count as f32 + self.gutter * self.count.saturating_sub(1) as f32
    }

    /// The height column `i` is defined with, if any. `rectangle` is the height
    /// of the text's box, 0 without one.
    pub fn height_of(&self, i: usize, rectangle: f32) -> Option<f32> {
        let height = if self.active() && self.dynamic && !self.auto_height {
            self.heights.get(i).copied()
        } else {
            Some(rectangle)
        };
        height.filter(|height| *height > 0.0)
    }

    /// Set each line in its column. A line stays in one while its lowest point
    /// does not pass the height of the column, and every column takes at least
    /// a line. `rectangle` is the height of the text's box, 0 without one.
    pub fn flow(&self, lines: &[FlowLine], rectangle: f32) -> Vec<FlowPlace> {
        // Automatic columns of a box without a height share the text out
        // evenly, unless its breaks say where each one starts.
        let share = (self.dynamic
            && self.auto_height
            && rectangle <= 0.0
            && !lines.iter().any(|line| line.opens_column))
        .then(|| {
            let whole: f32 = lines
                .iter()
                .map(|line| line.before + line.room.total + line.after)
                .sum();
            whole / self.count.max(1) as f32
        });
        let limit = |column: usize| {
            let last = column + 1 >= self.count;
            match share {
                Some(share) => (!last).then_some(share).filter(|share| *share > 0.0),
                None if !self.dynamic && last => None,
                None => self.height_of(column, rectangle),
            }
        };
        let mut place = FlowPlace {
            column: 0,
            baseline: 0.0,
        };
        // Where the next line of the column starts; `None` at its top.
        let mut below: Option<f32> = None;
        lines
            .iter()
            .map(|line| {
                let further =
                    |column: usize| self.active() && (self.dynamic || column + 1 < self.count);
                if line.opens_column && further(place.column) {
                    place.column += 1;
                    below = None;
                }
                let top = line.before + line.room.top;
                place.baseline = below.unwrap_or(0.0) + top;
                let depth = place.baseline + line.room.bottom;
                if below.is_some()
                    && further(place.column)
                    && limit(place.column).is_some_and(|limit| depth > limit * (1.0 + 1e-5))
                {
                    place.column += 1;
                    place.baseline = top;
                }
                below = Some(place.baseline - line.room.top + line.room.total + line.after);
                place
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::entities::text_support::{layout_mtext, MTextRenderOpts, MTextVAnchor};
    use crate::text::test_font::bear_shx_style;

    /// A line of letters one unit high, 5/3 from the next.
    const LINE: FlowLine = FlowLine {
        opens_column: false,
        room: LineBox {
            top: 1.0,
            total: 5.0 / 3.0,
            bottom: 0.0,
        },
        before: 0.0,
        after: 0.0,
    };

    fn fixed(count: usize) -> MTextColumns {
        MTextColumns {
            count,
            width: 8.0,
            gutter: 1.0,
            ..Default::default()
        }
    }

    fn dynamic(heights: &[f32]) -> MTextColumns {
        MTextColumns {
            dynamic: true,
            heights: heights.to_vec(),
            ..fixed(heights.len())
        }
    }

    fn automatic(count: usize) -> MTextColumns {
        MTextColumns {
            dynamic: true,
            auto_height: true,
            ..fixed(count)
        }
    }

    /// The column of each line, `breaks` telling which ones a `\N` opens.
    fn columns(columns: &MTextColumns, breaks: &[bool], rectangle: f32) -> Vec<usize> {
        let lines: Vec<FlowLine> = breaks
            .iter()
            .map(|&opens_column| FlowLine {
                opens_column,
                ..LINE
            })
            .collect();
        let places = columns.flow(&lines, rectangle);
        places.iter().map(|place| place.column).collect()
    }

    #[rstest]
    // Two lines are 8/3 deep, three 13/3.
    #[case::static_ones_are_as_high_as_the_box(fixed(3), 3.0, &[0, 0, 1, 1, 2])]
    #[case::the_last_static_one_takes_the_rest(fixed(2), 3.0, &[0, 0, 1, 1, 1])]
    #[case::automatic_ones_are_as_many_as_it_takes(automatic(1), 3.0, &[0, 0, 1, 1, 2])]
    #[case::automatic_ones_share_a_box_without_a_height(automatic(2), 0.0, &[0, 0, 1, 1, 1])]
    #[case::manual_ones_have_their_own_height(dynamic(&[3.0, 5.0]), 0.0, &[0, 0, 1, 1, 1])]
    #[case::one_past_the_heights_takes_the_rest(dynamic(&[3.0]), 0.0, &[0, 0, 1, 1, 1])]
    #[case::one_without_a_height_takes_the_rest(dynamic(&[3.0, 0.0]), 0.0, &[0, 0, 1, 1, 1])]
    #[case::a_negative_height_is_none(dynamic(&[-3.0]), 0.0, &[0, 0, 0, 0, 0])]
    #[case::every_one_takes_a_line(dynamic(&[0.5, 0.5]), 0.0, &[0, 1, 2, 2, 2])]
    #[case::a_line_fits_to_the_last(dynamic(&[2.66667]), 0.0, &[0, 0, 1, 1, 1])]
    #[case::and_no_further(dynamic(&[2.6666]), 0.0, &[0, 1, 1, 1, 1])]
    fn a_full_column_spills_into_the_next(
        #[case] layout: MTextColumns,
        #[case] rectangle: f32,
        #[case] want: &[usize],
    ) {
        assert_eq!(columns(&layout, &[false; 5], rectangle), want);
    }

    #[rstest]
    #[case::static_ones(fixed(2), &[0, 1, 1, 1])]
    #[case::manual_ones(dynamic(&[]), &[0, 1, 1, 2])]
    #[case::automatic_ones(automatic(2), &[0, 1, 1, 2])]
    #[case::no_columns(MTextColumns::default(), &[0, 0, 0, 0])]
    fn a_break_opens_the_next_column(#[case] layout: MTextColumns, #[case] want: &[usize]) {
        assert_eq!(columns(&layout, &[false, true, false, true], 0.0), want);
    }

    #[test]
    fn a_line_fits_down_to_its_lowest_point() {
        let deep = FlowLine {
            room: LineBox {
                bottom: 1.0 / 3.0,
                ..LINE.room
            },
            ..LINE
        };
        let spaced = FlowLine {
            before: 0.5,
            ..LINE
        };
        let last = |line: FlowLine, height: f32| {
            let places = dynamic(&[height]).flow(&[LINE, line], 0.0);
            (places[1].column, places[1].baseline)
        };
        assert_eq!(last(deep, 2.9), (1, 1.0));
        assert_eq!(last(deep, 3.0).0, 0);
        // The space above a paragraph stays above it at the top of a column.
        assert_eq!(last(spaced, 3.1), (1, 1.5));
        assert_eq!(last(spaced, 3.2).0, 0);
    }

    #[test]
    fn columns_stand_side_by_side() {
        let mut columns = fixed(3);
        assert_eq!(columns.total_width(), 26.0);
        assert_eq!([0, 1, 2].map(|i| columns.offset_of(i)), [0.0, 9.0, 18.0]);
        columns.flow_reversed = true;
        assert_eq!([0, 1, 2].map(|i| columns.offset_of(i)), [18.0, 9.0, 0.0]);
    }

    /// Letters eight units high, a unit of the font each, whose lines are 40/3
    /// apart: two in the first column, one in the second.
    #[rstest]
    #[case::top(MTextVAnchor::Top, 0.0, &[[0.0, -8.0], [0.0, -64.0 / 3.0], [24.0, -8.0]])]
    #[case::middle(MTextVAnchor::Middle, 0.5, &[[-22.0, 8.0 / 3.0], [-22.0, -32.0 / 3.0], [2.0, -4.0]])]
    #[case::bottom(MTextVAnchor::Bottom, 1.0, &[[-44.0, 40.0 / 3.0], [-44.0, 0.0], [-20.0, 0.0]])]
    fn each_column_hangs_from_the_attachment(
        #[case] v_anchor: MTextVAnchor,
        #[case] attach_h_anchor: f32,
        #[case] want: &[[f32; 2]],
    ) {
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: MTextColumns {
                width: 20.0,
                gutter: 4.0,
                ..dynamic(&[24.0])
            },
            value: "\\pql;B\\PB\\PB",
            insertion: [0.0, 0.0, 0.0],
            height: 8.0,
            rect_w: 20.0,
            rotation: 0.0,
            style: &bear_shx_style(),
            attach_h_anchor,
            v_anchor,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        });
        assert_eq!(layout.columns, 2);
        let got: Vec<_> = layout
            .strokes
            .iter()
            .map(|stroke| stroke.origin.map(|at| at as f32))
            .collect();
        let close = |got: &[f32; 2], want: &[f32; 2]| {
            (got[0] - want[0]).abs() < 1e-3 && (got[1] - want[1]).abs() < 1e-3
        };
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(got, want)| close(got, want)),
            "{got:?} != {want:?}"
        );
    }
}
