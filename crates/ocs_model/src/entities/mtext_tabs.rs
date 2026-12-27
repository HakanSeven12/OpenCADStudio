//! Where the tabs of an MTEXT line go (measured).

use super::mtext_run::{measure, AtomKind, Formats, LayoutAtom};
use super::text_support::{TabKind, TabStop};

/// The stops of a line. Like everything along a line they are measured from
/// the left edge of its column: neither the indent nor the alignment of the
/// line moves them.
pub struct Tabs<'a> {
    pub stops: &'a [TabStop],
    /// The left indent, a stop for what starts before it: the number of a
    /// hanging list.
    pub indent: f32,
    /// The right edge of the lines; 0 when they do not wrap.
    pub edge: f32,
    /// Letter height of the text: past the last stop set there is one every
    /// four, whatever the height of the letters next to the tab.
    pub height: f32,
}

impl Tabs<'_> {
    /// The stop of a tab at `pen`. One set on the right edge or past it does
    /// not count.
    pub fn after(&self, pen: f32) -> TabStop {
        let near = self.height * 1e-4;
        let indent = TabStop {
            position: self.indent,
            kind: TabKind::Left,
        };
        self.stops
            .iter()
            .filter(|stop| stop.position < self.edge - near)
            .chain([&indent])
            .filter(|stop| stop.position > pen + near)
            .min_by(|a, b| a.position.total_cmp(&b.position))
            .copied()
            .unwrap_or_else(|| {
                let step = 4.0 * self.height;
                TabStop {
                    position: (((pen + near) / step).floor() + 1.0) * step,
                    kind: TabKind::Left,
                }
            })
    }

    /// Whether `stop`, one that [`Tabs::after`] gave, lies within the line.
    pub fn hold(&self, stop: &TabStop) -> bool {
        stop.position <= self.edge.max(self.indent) + self.height * 1e-4
    }
}

/// The first `point` of a decimal field: its atom, and where the pen stands
/// within that one.
pub fn find_point(atoms: &[LayoutAtom], formats: &Formats, point: char) -> Option<(usize, f32)> {
    atoms.iter().enumerate().find_map(|(index, atom)| {
        let AtomKind::Word(text) = &atom.kind else {
            return None;
        };
        let at = text.find(point)?;
        Some((index, measure(&formats[atom.format], &text[..at]).advance))
    })
}

/// The pen of a line that is being filled. The letters take their full
/// advance, also the first one after a tab, whose bearing the drawn line does
/// without.
pub struct FillingPen<'a> {
    tabs: &'a Tabs<'a>,
    formats: &'a Formats<'a>,
    start: f32,
    pub x: f32,
    /// The centre, right or decimal stop that the text since the last tab is
    /// set against, where the pen stood at that tab, and the first atom after
    /// it. That text has all the room from the tab on.
    field: Option<(TabStop, f32, usize)>,
}

impl<'a> FillingPen<'a> {
    pub fn new(tabs: &'a Tabs<'a>, formats: &'a Formats<'a>, start: f32) -> Self {
        FillingPen {
            tabs,
            formats,
            start,
            x: start,
            field: None,
        }
    }

    /// Goes on past a tab that follows `line`. False when the line has no room
    /// for it; at the start of a line such a tab takes none.
    pub fn tab(&mut self, line: &[LayoutAtom], width: impl Fn(&LayoutAtom) -> f32) -> bool {
        if let Some((stop, from, first)) = self.field.take() {
            let whole = self.x - from;
            let before = match stop.kind {
                TabKind::Center => whole * 0.5,
                TabKind::Decimal(point) => find_point(&line[first..], self.formats, point)
                    .map_or(whole, |(index, x)| {
                        line[first..first + index].iter().map(width).sum::<f32>() + x
                    }),
                TabKind::Left | TabKind::Right => whole,
            };
            self.x = self.x.max(stop.position + whole - before);
        }
        let stop = self.tabs.after(self.x);
        if !self.tabs.hold(&stop) {
            return self.x <= self.start;
        }
        if stop.kind == TabKind::Left {
            self.x = stop.position;
        } else {
            self.field = Some((stop, self.x, line.len() + 1));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::entities::mtext_columns::MTextColumns;
    use crate::entities::text_support::{
        layout_mtext, MTextLayout, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
    };
    use crate::text::test_font::bear_shx_style;

    /// `value` eight units high, a unit of the font each: the default stops are
    /// 32 apart.
    fn lay_out(style: &ResolvedTextStyle, value: &str, width: f32, anchor: f32) -> MTextLayout {
        lay_out_in(MTextColumns::default(), style, value, width, anchor)
    }

    fn lay_out_in(
        columns: MTextColumns,
        style: &ResolvedTextStyle,
        value: &str,
        width: f32,
        anchor: f32,
    ) -> MTextLayout {
        layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns,
            value,
            insertion: [0.0, 0.0, 0.0],
            height: 8.0,
            rect_w: width,
            rotation: 0.0,
            style,
            attach_h_anchor: anchor,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        })
    }

    /// Where the pen of each word starts, line by line.
    fn pens(style: &ResolvedTextStyle, value: &str, width: f32, anchor: f32) -> Vec<Vec<f32>> {
        let layout = lay_out(style, value, width, anchor);
        let on = |baseline: &f32| {
            let words = layout.strokes.iter().filter(|stroke| {
                stroke.run().is_some() && (stroke.origin[1] as f32 - baseline).abs() < 1e-3
            });
            words.map(|stroke| stroke.origin[0] as f32).collect()
        };
        layout.line_baselines.iter().map(on).collect()
    }

    fn check(anchor: f32, cases: &[(&str, f32, &[&[f32]])]) {
        let style = bear_shx_style();
        for (value, width, want) in cases {
            let got = pens(&style, value, *width, anchor);
            let same = got.len() == want.len()
                && got.iter().zip(*want).all(|(got, want)| {
                    got.len() == want.len()
                        && got.iter().zip(*want).all(|(a, b)| (a - b).abs() < 1e-2)
                });
            assert!(same, "{value:?} in {width}: {got:?}, not {want:?}");
        }
    }

    /// The ink of what follows a tab starts on the stop, as at the start of a
    /// line; a blank goes by its pen. Stops count from the edge of the column.
    #[test]
    fn a_tab_takes_the_ink_of_its_text_to_the_stop() {
        check(
            0.0,
            &[
                ("A\tA", 120.0, &[&[-2.0, 30.0]]),
                ("A\t A", 120.0, &[&[-2.0, 38.0]]),
                ("A\t\tA", 120.0, &[&[-2.0, 62.0]]),
                (" \tA", 120.0, &[&[30.0]]),
                ("{\\H2x;A}\tA", 120.0, &[&[-4.0, 30.0]]),
                ("\\pxt3;A\tA\tA", 120.0, &[&[-2.0, 22.0, 30.0]]),
                ("\\pxt9;A\tA\tA", 120.0, &[&[-2.0, 70.0, 94.0]]),
                // A stop on the right edge is none.
                ("\\pxt15;A\tA", 120.0, &[&[-2.0, 30.0]]),
                ("\\pxr2,t13;A\tA", 120.0, &[&[-2.0, 30.0]]),
                ("\\pxl5;A\tA", 120.0, &[&[38.0, 62.0]]),
                ("\\pxl5,t7;A\tA", 120.0, &[&[38.0, 54.0]]),
                // The indent is a stop for what hangs before it.
                ("\\pxi-3,l3;A\tA", 120.0, &[&[-2.0, 22.0]]),
                ("\\pxi-3,l3,t5;A\tA\tA", 120.0, &[&[-2.0, 22.0, 38.0]]),
                ("\\pxi-6,l6,t2;A\tA\tA", 120.0, &[&[-2.0, 14.0, 46.0]]),
                // Nothing hangs before the edge of the column.
                ("\\pxi-1;A\tA", 120.0, &[&[-2.0, 30.0]]),
                // The pen is past the first stop where the letter leans over it.
                ("\\pxt0.75;I\tA", 120.0, &[&[-4.0, 4.0]]),
                ("\\pxt0.75;{\\Q45;I}\tA", 120.0, &[&[-4.0, 30.0]]),
            ],
        );
    }

    /// The stops of a second column count from its own edge.
    #[test]
    fn each_column_has_its_own_stops() {
        let style = bear_shx_style();
        let columns = MTextColumns {
            count: 2,
            width: 60.0,
            gutter: 10.0,
            ..Default::default()
        };
        let layout = lay_out_in(columns, &style, "A\tA\\NA\tA", 130.0, 0.0);
        let words = layout.strokes.iter().filter(|stroke| stroke.run().is_some());
        let pens: Vec<f64> = words.map(|stroke| stroke.origin[0]).collect();
        assert_eq!(pens, [-2.0, 30.0, 68.0, 100.0]);
    }

    /// A word that does not fit after the blanks a line opens with leaves them
    /// a line of their own; a no-break space holds on to it.
    #[test]
    fn a_line_breaks_after_the_blanks_it_opens_with() {
        check(
            0.0,
            &[
                ("\\pql; AA", 20.0, &[&[6.0]]),
                ("\\pql; AA", 15.0, &[&[], &[-2.0]]),
                ("\\pql;B\\P AA", 15.0, &[&[0.0], &[], &[-2.0]]),
            ],
        );
        let style = bear_shx_style();
        assert_eq!(lay_out(&style, "\\~AA", 15.0, 0.0).line_count, 1);
    }

    /// All the text up to the next tab is set against a centre, right or
    /// decimal stop.
    #[test]
    fn a_field_is_set_against_its_stop() {
        check(
            0.0,
            &[
                ("\\pxtr5;A\tB A", 120.0, &[&[-2.0, 20.0, 34.0]]),
                ("\\pxtr5;A\tB \tA", 120.0, &[&[-2.0, 34.0, 62.0]]),
                ("\\pxtc5;A\tB A", 120.0, &[&[-2.0, 30.0, 44.0]]),
                // It does not go back over the text before the tab, nor past
                // the right edge.
                ("\\pxtr1;A\tB A", 120.0, &[&[-2.0, 6.0, 20.0]]),
                ("\\pxtc14;A\tB A", 120.0, &[&[-2.0, 100.0, 114.0]]),
                ("\\pxtD.5;A\tA.A.A", 120.0, &[&[-2.0, 32.0]]),
                ("\\pxtD.5;A\tB A.A", 120.0, &[&[-2.0, 18.0, 32.0]]),
                ("\\pxtD,5;A\tA.A", 120.0, &[&[-2.0, 20.0]]),
            ],
        );
    }

    /// An aligned line keeps the stops it has from its own start.
    #[test]
    fn an_aligned_line_moves_with_its_tabs() {
        check(
            0.5,
            &[
                ("A\tA", 120.0, &[&[-20.0, 12.0]]),
                ("A\tA", 0.0, &[&[-20.0, 12.0]]),
                ("A\t", 120.0, &[&[-18.0]]),
                ("\tA", 120.0, &[&[12.0]]),
                ("\\pxl2;A\tA", 120.0, &[&[-4.0, 12.0]]),
            ],
        );
    }

    /// Without a width there are no lines to wrap: the stops set and the first
    /// line's indent do not count, and a line does not open with a tab.
    #[test]
    fn a_text_without_a_width_has_no_stops_set() {
        check(
            0.0,
            &[
                ("\\pxt3;A\tA", 0.0, &[&[-2.0, 30.0]]),
                ("\\pxi2;A\tA", 0.0, &[&[-2.0, 30.0]]),
                ("\\pxl2;A\tA", 0.0, &[&[-2.0, 14.0]]),
                ("\\pxl2;\tA\tA", 0.0, &[&[14.0, 30.0]]),
                ("\t\tA\tA", 0.0, &[&[-2.0, 30.0]]),
            ],
        );
    }

    /// The last tab before a word goes to the next line with it, unless a blank
    /// lets the line break there.
    #[test]
    fn a_word_wraps_with_its_tab() {
        check(
            0.0,
            &[
                ("A\tA", 36.0, &[&[-2.0, 30.0]]),
                ("A\tA", 35.0, &[&[-2.0], &[30.0]]),
                ("A\t\tA", 60.0, &[&[-2.0], &[30.0]]),
                ("A \tA", 35.0, &[&[-2.0], &[-2.0]]),
                ("A\t A", 35.0, &[&[-2.0], &[-2.0]]),
                // Past the edge the tab itself wraps, and there it takes no
                // room when its stop is out of reach as well.
                ("AAAA\tA", 40.0, &[&[-2.0], &[30.0]]),
                ("A\tA", 30.0, &[&[-2.0], &[-2.0]]),
                // A field may use the room from its tab on.
                (
                    "\\pxtr10;A\tA A A A A A",
                    120.0,
                    &[&[-2.0, 4.0, 18.0, 32.0, 46.0, 60.0, 74.0]],
                ),
                ("\\pxtr14;A\tA\tA", 120.0, &[&[-2.0, 106.0], &[106.0]]),
            ],
        );
    }

    /// Only the text after the last tab is spread out, and a distributed line
    /// that has nothing to spread is centred.
    #[test]
    fn a_line_is_spread_after_its_last_tab() {
        check(
            0.0,
            &[
                ("\\pxqd;A A\tA A", 80.0, &[&[-2.0, 12.0, 30.0, 74.0]]),
                (
                    "\\pxqj;A A\tA A A A A",
                    76.0,
                    &[&[-2.0, 12.0, 30.0, 50.0, 70.0], &[-2.0, 12.0]],
                ),
                ("\\pxqd;A", 80.0, &[&[36.0]]),
                ("\\pxqd;A\tA", 80.0, &[&[20.0, 52.0]]),
            ],
        );
    }

    /// An underline goes on along the tab.
    #[test]
    fn a_line_along_a_text_goes_through_its_tabs() {
        let style = bear_shx_style();
        for (value, want) in [
            ("\\LA\tA", vec![[-2.0, 38.0]]),
            ("\\LA\t", vec![[-2.0, 32.0]]),
            ("A{\\L\t}A", vec![[6.0, 32.0]]),
            ("{\\LA}\tA", vec![[-2.0, 6.0]]),
        ] {
            let layout = lay_out(&style, value, 120.0, 0.0);
            let lines = layout.strokes.iter().filter(|stroke| stroke.run().is_none());
            let ends = |stroke: &crate::display::render_entity::TextStroke| {
                let x = |i: usize| stroke.origin[0] as f32 + stroke.outlines().0[0][i][0];
                [x(0), x(1)]
            };
            let got: Vec<[f32; 2]> = lines.map(ends).collect();
            let near = |(a, b): (&[f32; 2], &[f32; 2])| {
                (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
            };
            assert!(
                got.len() == want.len() && got.iter().zip(&want).all(near),
                "{value:?}: {got:?}"
            );
        }
    }
}
