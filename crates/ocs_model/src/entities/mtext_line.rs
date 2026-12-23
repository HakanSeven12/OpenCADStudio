//! The room a line of an MTEXT takes in its block, and where a stack's halves
//! sit in its line (measured, in stroke and TrueType fonts alike).

/// How far apart the lines of a paragraph are. `Exact` and `Least` hold
/// drawing units, the others a factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spacing {
    /// The entity's "at least" spacing: a line takes what it holds.
    AtLeast(f32),
    /// The entity's "exactly" spacing: every line takes the same room.
    Exactly(f32),
    /// `\psm#`: a multiple of what the line holds.
    Multiple(f32),
    /// `\pse#`: the same room for every line, whatever it holds.
    Exact(f32),
    /// `\psa#`: what the line holds, at least that of text this high.
    Least(f32),
}

/// What a line holds, measured from its baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Content {
    /// Its tallest part: a run's ink, or its letter height when that is more.
    pub ascent: f32,
    /// The greatest sum of a part and the leading that part asks for: a third
    /// of its letter height for text, none for a stack.
    pub depth: f32,
    /// How deep its ink reaches below the baseline.
    pub descent: f32,
}

/// The room of a line: its baseline is `top` below where it starts, the next
/// line starts `total` below that, and the block ends `bottom` below the
/// baseline of its last line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineBox {
    pub top: f32,
    pub total: f32,
    pub bottom: f32,
}

/// The [`LineBox`] of a line in a text of letter height `height`.
pub fn line_box(spacing: Spacing, line: Content, height: f32) -> LineBox {
    let Content {
        ascent,
        depth,
        descent,
    } = line;
    let leading = depth - ascent;
    let (top, total, bottom) = match spacing {
        Spacing::AtLeast(factor) => (ascent, factor * (depth + height / 3.0), descent),
        Spacing::Exactly(factor) => (height, factor * height * 5.0 / 3.0, height / 3.0),
        Spacing::Multiple(factor) => {
            let total = factor * depth * 1.25;
            (ascent, total, leading.min(total - ascent))
        }
        Spacing::Exact(room) => {
            let below = room * 2.0 / 3.0;
            (room, room + below, below.min(depth - below))
        }
        Spacing::Least(room) => {
            let depth = depth.max(room * 4.0 / 3.0);
            (depth - leading, depth * 1.25, leading)
        }
    };
    LineBox { top, total, bottom }
}

/// The halves of a stack by the height of their ink, whatever its place: each
/// one's baseline is the bottom of its box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StackRows {
    pub upper: f32,
    pub lower: f32,
    /// Between the boxes: a third of the letter height, none in a diagonal
    /// stack. A fraction's rule runs along its middle.
    pub gap: f32,
    /// The letter height.
    pub height: f32,
}

impl StackRows {
    pub fn ascent(&self) -> f32 {
        self.upper + self.gap + self.lower
    }

    /// The baselines of the upper and the lower half above that of the line,
    /// which reaches `line_ascent` high, at a run's alignment (`\A`: 0 for the
    /// baseline, 1 for the middle of the line, 2 for its top).
    pub fn baselines(&self, valign: u8, line_ascent: f32) -> [f32; 2] {
        match valign {
            1 => {
                let middle = line_ascent * 0.5;
                [
                    middle + self.gap * 0.5,
                    middle - self.gap * 0.5 - self.lower,
                ]
            }
            2 => {
                let upper = line_ascent - self.height;
                [upper, upper - self.gap - self.lower]
            }
            _ => [self.lower + self.gap, 0.0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run of plain letters `height` high.
    fn letters(height: f32) -> Content {
        Content {
            ascent: height,
            depth: height * 4.0 / 3.0,
            descent: 0.0,
        }
    }

    /// Baselines of lines one below the other, then the height of the block.
    fn block(lines: &[(Spacing, Content)]) -> Vec<f32> {
        let mut start = 0.0;
        let mut out = Vec::new();
        let mut bottom = 0.0;
        for (spacing, line) in lines {
            let room = line_box(*spacing, *line, 1.0);
            out.push(start - room.top);
            bottom = room.bottom;
            start -= room.total;
        }
        out.push(bottom - out.last().unwrap());
        out
    }

    fn assert_block(lines: &[(Spacing, Content)], expected: &[f32]) {
        let got = block(lines);
        assert_eq!(got.len(), expected.len());
        for (got_value, value) in got.iter().zip(expected) {
            assert!((got_value - value).abs() < 1e-3, "{got:?} for {expected:?}");
        }
    }

    #[test]
    fn a_line_at_least_takes_what_it_holds() {
        use Spacing::AtLeast;
        let (one, two, half) = (letters(1.0), letters(2.0), letters(0.5));
        assert_block(&[(AtLeast(1.0), one); 2], &[-1.0, -2.6667, 2.6667]);
        assert_block(&[(AtLeast(1.5), one); 2], &[-1.0, -3.5, 3.5]);
        assert_block(
            &[
                (AtLeast(1.0), one),
                (AtLeast(1.0), two),
                (AtLeast(1.0), one),
            ],
            &[-1.0, -3.6667, -5.6667, 5.6667],
        );
        // A stack asks for no leading of its own.
        let stack = Content {
            ascent: 7.0 / 3.0,
            depth: 7.0 / 3.0,
            descent: 0.0,
        };
        assert_block(
            &[(AtLeast(1.0), stack), (AtLeast(1.0), one)],
            &[-2.3333, -3.6667, 3.6667],
        );
        assert_block(
            &[(AtLeast(1.5), stack), (AtLeast(1.5), one)],
            &[-2.3333, -5.0, 5.0],
        );
        assert_block(
            &[(AtLeast(1.0), half), (AtLeast(1.0), one)],
            &[-0.5, -2.0, 2.0],
        );
    }

    #[test]
    fn a_line_of_exact_room_takes_it_whatever_it_holds() {
        use Spacing::{Exact, Exactly};
        assert_block(&[(Exactly(1.0), letters(0.5)); 2], &[-1.0, -2.6667, 3.0]);
        assert_block(&[(Exactly(0.8), letters(2.0)); 2], &[-1.0, -2.3333, 2.6667]);
        assert_block(&[(Exact(1.0), letters(1.0)); 2], &[-1.0, -2.6667, 3.3333]);
        assert_block(&[(Exact(2.0), letters(1.0)); 2], &[-2.0, -5.3333, 5.3333]);
        assert_block(&[(Exact(3.0), letters(1.0)); 2], &[-3.0, -8.0, 7.3333]);
        assert_block(&[(Exact(2.0), letters(2.0))], &[-2.0, 3.3333]);
    }

    #[test]
    fn a_multiple_scales_what_the_line_holds_and_its_leading() {
        use Spacing::Multiple;
        let (one, two, half) = (letters(1.0), letters(2.0), letters(0.5));
        assert_block(
            &[(Multiple(1.5), two), (Multiple(1.5), one)],
            &[-2.0, -6.0, 6.3333],
        );
        assert_block(
            &[(Multiple(1.5), half), (Multiple(1.5), one)],
            &[-0.5, -2.25, 2.5833],
        );
        // A room smaller than the line ends the block above its baseline.
        assert_block(&[(Multiple(0.5), one); 2], &[-1.0, -1.8333, 1.6667]);
    }

    #[test]
    fn a_least_room_seats_the_line_at_its_bottom() {
        use Spacing::Least;
        let (one, half) = (letters(1.0), letters(0.5));
        assert_block(&[(Least(2.0), one); 2], &[-2.3333, -5.6667, 6.0]);
        assert_block(
            &[(Least(2.0), half), (Least(2.0), one)],
            &[-2.5, -5.6667, 6.0],
        );
        assert_block(&[(Least(1.0), one); 2], &[-1.0, -2.6667, 3.0]);
    }

    #[test]
    fn stack_halves_sit_on_the_bottom_of_their_ink() {
        let near = |got: [f32; 2], expected: [f32; 2]| {
            for (got_value, value) in got.iter().zip(expected) {
                assert!((got_value - value).abs() < 1e-3, "{got:?} for {expected:?}");
            }
        };
        let rows = |upper, lower, height: f32| StackRows {
            upper,
            lower,
            gap: height / 3.0,
            height,
        };
        let half = rows(1.0, 1.0, 1.0);
        assert!((half.ascent() - 7.0 / 3.0).abs() < 1e-6);
        near(half.baselines(0, half.ascent()), [1.3333, 0.0]);
        near(half.baselines(1, half.ascent()), [1.3333, 0.0]);
        // Raised to the middle of a line of whole letters, a small one alone
        // reads as a superscript, or as a subscript.
        near(rows(0.7, 0.0, 0.7).baselines(1, 1.0), [0.6167, 0.3833]);
        near(rows(0.0, 0.7, 0.7).baselines(1, 1.0), [0.6167, -0.3167]);
        near(rows(0.7, 0.0, 0.7).baselines(0, 1.0), [0.2333, 0.0]);
        near(rows(0.0, 0.7, 0.7).baselines(0, 1.0), [0.9333, 0.0]);
        near(rows(0.6667, 0.6667, 1.0).baselines(2, 3.0), [2.0, 1.0]);
    }
}
