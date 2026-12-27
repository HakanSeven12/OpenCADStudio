//! How a paragraph breaks its words, aligns its lines and covers what lies
//! behind it, in a font whose letters are easy to add up: `A` advances 8 and
//! inks 2 to 6, `B` advances 8 and inks 0 to 6, `0` advances 8 and inks 1 to 5
//! and a space advances 6. The text is 8 high and its lines are 40/3 apart.

use rstest::rstest;

use crate::entities::mtext_columns::MTextColumns;
use crate::entities::text_support::{
    layout_mtext, layout_mtext_as_stored, mtext_visible_text, MTextLayout, MTextRenderOpts,
    MTextVAnchor, ResolvedTextStyle,
};
use crate::text::test_font::{bar_font, bear_shx_style, bear_standard_style};

fn text<'a>(value: &'a str, width: f32, style: &'a ResolvedTextStyle) -> MTextRenderOpts<'a> {
    MTextRenderOpts {
        layer_color: None,
        columns: MTextColumns::default(),
        value,
        insertion: [0.0; 3],
        height: 8.0,
        rect_w: width,
        rotation: 0.0,
        style,
        attach_h_anchor: 0.0,
        v_anchor: MTextVAnchor::Top,
        line_spacing_factor: 1.0,
        exact_line_spacing: false,
        rectangle_height: 0.0,
        vertical_text: false,
        want_glyph_boxes: false,
        break_long_words: false,
    }
}

#[track_caller]
fn assert_near(got: &[f32], want: &[f32]) {
    let near = got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3);
    assert!(near, "{got:?} is not {want:?}");
}

/// Where the ink of each word starts.
fn words(layout: &MTextLayout) -> Vec<f32> {
    let left = |points: &[[f32; 2]]| points.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
    let words = layout.strokes.iter().filter(|stroke| stroke.run().is_some());
    words
        .map(|word| word.origin[0] as f32 + left(&word.outlines().0.concat()))
        .collect()
}

/// A table cell and a multileader that asks for it break a word too long for
/// its line between letters: once on a line of its own it leaves on each line
/// the letters whose ink fits, whatever format they are in (measured).
#[rstest]
#[case::as_far_as_its_ink_fits("AAAA", 20.0, &[20.0, 4.0])]
#[case::and_no_further("AAAA", 19.9, &[12.0, 12.0])]
#[case::the_text_goes_on_behind_it("AAAA B", 20.0, &[20.0, 18.0])]
#[case::what_stands_before_it_stays("A AAAA", 20.0, &[4.0, 20.0, 4.0])]
#[case::blanks_before_it_too(" AAAA", 20.0, &[0.0, 20.0, 4.0])]
#[case::each_run_goes_by_its_own_ink("BB\\C1;AA", 20.0, &[22.0, 4.0])]
#[case::a_line_takes_one_letter_at_least("AAA", 3.0, &[4.0, 4.0, 4.0])]
#[case::a_blank_after_a_letter_that_fits("A A", 5.0, &[4.0, 4.0])]
#[case::a_blank_after_one_that_does_not("A A", 3.0, &[4.0, 0.0, 4.0])]
fn a_word_too_long_for_its_line(#[case] value: &str, #[case] width: f32, #[case] want: &[f32]) {
    let style = bear_shx_style();
    let whole = text(value, width, &style);
    let broken = MTextRenderOpts {
        break_long_words: true,
        ..text(value, width, &style)
    };
    assert_near(&layout_mtext(&broken).line_widths, want);
    // An MTEXT lets it run past its box instead, and breaks at its blanks alone.
    assert_eq!(layout_mtext(&whole).line_count, value.split(' ').count());
}

/// Whether an index still fits its line goes by the length it counts with, not
/// by its own ink (measured).
#[test]
fn an_index_fits_by_the_length_it_counts() {
    let style = ResolvedTextStyle {
        font_name: bar_font("Fitting"),
        width_factor: 1.0,
        files: bear_standard_style().files,
        ..Default::default()
    };
    let of = |value, width| layout_mtext(&text(value, width, &style));
    // A box much narrower than this does not wrap at all.
    let least = |value| {
        let mut widths = (30..400).map(|tenths| tenths as f32 * 0.1);
        widths
            .find(|width| of(value, *width).line_count == 1)
            .expect("a line it fits")
    };
    let (index, power) = ("A \\S^A;", "A \\SA^;");
    let longer = of(index, 0.0).line_widths[0] - of(power, 0.0).line_widths[0];
    assert!(longer.abs() > 0.2, "{longer}");
    let later = least(index) - least(power);
    assert!((later - longer).abs() < 0.11, "{later} is not {longer}");
}

/// In a tracking that draws the letters of an SHX font together, the last blank
/// between two words counts whole to tell what a line holds, though it is drawn
/// as tight as they are (measured). At three quarters `AAAA` takes 24 and a
/// blank 4.5 or, whole, 6; the ink of a last `AAAA` needs 22.
#[rstest]
#[case::one("\\T0.75;AAAA AAAA", 24.0 + 6.0 + 22.0)]
#[case::the_last_of_two("\\T0.75;AAAA  AAAA", 24.0 + 4.5 + 6.0 + 22.0)]
#[case::those_before_the_first_word_as_drawn("\\T0.75; AAAA AAAA", 6.0 + 24.0 + 6.0 + 22.0)]
#[case::as_drawn_in_a_wide_tracking("\\T2;AA AA", 32.0 + 12.0 + 20.0)]
fn a_blank_counts_whole_in_a_tight_line(#[case] value: &str, #[case] needs: f32) {
    let style = bear_shx_style();
    let lines = |width| layout_mtext(&text(value, width, &style)).line_count;
    assert_eq!([needs - 0.1, needs + 0.1].map(lines), [2, 1]);
}

/// A box often is as wide as its text, to the last digit, and then it holds it
/// (measured), whatever its letters add up to in single precision.
#[test]
fn a_box_as_wide_as_its_text_holds_it() {
    let style = bear_shx_style();
    for (height, words) in [0.35, 1.3, 18.7, 240.0]
        .into_iter()
        .flat_map(|height| (2..60).map(move |words| (height, words)))
    {
        // `A` and a blank take 14, and the ink of the last one 4.
        let width = f64::from(14 * (words - 1) + 4) * height / 8.0;
        let value = vec!["A"; words as usize].join(" ");
        let options = MTextRenderOpts {
            height: height as f32,
            ..text(&value, width as f32, &style)
        };
        let lines = layout_mtext(&options).line_count;
        assert_eq!(lines, 1, "{words} words {height} high");
    }
}

/// A line of an exact height aligns its runs by that height, however far the
/// larger ones reach over it (measured).
#[rstest]
#[case::by_its_middle("\\A1;A{\\H2x;A}", [-8.0, -12.0])]
#[case::by_its_top("\\A2;A{\\H2x;A}", [-8.0, -16.0])]
fn an_exact_line_aligns_its_runs_by_its_height(#[case] value: &str, #[case] want: [f32; 2]) {
    let style = bear_shx_style();
    let options = MTextRenderOpts {
        exact_line_spacing: true,
        ..text(value, 0.0, &style)
    };
    let layout = layout_mtext(&options);
    let runs = layout.strokes.iter().filter(|stroke| stroke.run().is_some());
    assert_near(
        &runs.map(|run| run.origin[1] as f32).collect::<Vec<_>>(),
        &want,
    );
}

/// A word of thousands of letters is cut where each line ends, none of them
/// lost.
#[test]
fn a_word_of_many_lines() {
    let style = bear_shx_style();
    let word = "A".repeat(4000);
    let options = MTextRenderOpts {
        break_long_words: true,
        ..text(&word, 20.0, &style)
    };
    let layout = layout_mtext(&options);
    assert_eq!(layout.line_count, 1334);
    let mut from = 0;
    for chars in &layout.line_chars {
        assert_eq!(chars.start, from);
        from = chars.end;
    }
    assert_eq!(from, 4000);
}

/// A text without a height, or whose height is no number, is too small to be
/// seen; a letter with a height of its own still has it.
#[rstest]
#[case(0.0)]
#[case(-8.0)]
#[case(f32::NAN)]
#[case(f32::INFINITY)]
fn a_text_without_a_height(#[case] height: f32) {
    let style = bear_shx_style();
    let layout = layout_mtext(&MTextRenderOpts {
        height,
        ..text("A\\H8;A", 0.0, &style)
    });
    let last = layout.strokes.last().and_then(|letter| letter.run());
    assert_near(&[last.expect("the last letter").height], &[8.0]);
}

/// A tab in a column of vertical text is a cell of its own, like a blank.
#[test]
fn a_tab_in_a_vertical_text() {
    let style = bear_shx_style();
    let rows = |value| {
        let layout = layout_mtext(&MTextRenderOpts {
            vertical_text: true,
            ..text(value, 0.0, &style)
        });
        layout
            .strokes
            .iter()
            .map(|letter| letter.origin[1] as f32)
            .collect::<Vec<_>>()
    };
    assert_near(&rows("AAAAAAAA^IA"), &rows("AAAAAAAA A"));
}

/// Justify spreads the words of the lines that a wrap or a column ends, up to
/// both sides. Any other, the last of the paragraph or one of a single word,
/// goes by the attachment. Distribute spreads the letters of every line; one
/// without room for it is centred between the indents (measured).
#[rstest]
#[case::left("\\pqj;AA AA AA", 0.0, &[0.0, 28.0, 0.0])]
#[case::centre("\\pqj;AA AA AA", 0.5, &[-20.0, 8.0, -6.0])]
#[case::right("\\pqj;AA AA AA", 1.0, &[-40.0, -12.0, -12.0])]
#[case::one_word_to_a_line("\\pqj;AAAA AAAA", 1.0, &[-28.0, -28.0])]
#[case::past_an_indent("\\pi8,qj;AAAA", 0.5, &[-10.0])]
#[case::letters_apart("\\pqd;AAAA", 1.0, &[-40.0, -28.0, -16.0, -4.0])]
#[case::a_letter_alone("\\pqd;A", 0.0, &[18.0])]
#[case::a_letter_past_an_indent("\\pi8,qd;A", 0.0, &[22.0])]
#[case::letters_too_wide("\\pqd;AAAAAA", 0.0, &[-2.0])]
fn a_line_that_nothing_spreads(#[case] value: &str, #[case] side: f32, #[case] want: &[f32]) {
    let style = bear_shx_style();
    let layout = layout_mtext(&MTextRenderOpts {
        attach_h_anchor: side,
        ..text(value, 40.0, &style)
    });
    assert_near(&words(&layout), want);
}

/// The last line of a column spreads when its paragraph goes on in the next.
#[test]
fn a_justified_paragraph_fills_its_column_to_the_end() {
    let style = bear_shx_style();
    let layout = layout_mtext(&MTextRenderOpts {
        columns: MTextColumns {
            count: 2,
            width: 40.0,
            gutter: 4.0,
            ..Default::default()
        },
        rectangle_height: 8.0,
        ..text("\\pqj;AA AA AA AA AA AA", 40.0, &style)
    });
    assert_near(&words(&layout), &[0.0, 28.0, 44.0, 72.0, 44.0, 66.0]);
}

/// The blanks behind a right-to-left run turn round with it when they were
/// written with it. Past a code they stay before what follows, also past one
/// that changes nothing (measured).
#[rstest]
#[case::written_with_it("אב גד AB", [1, 0])]
#[case::past_a_colour("{\\C1;אב גד} AB", [0, 1])]
#[case::one_of_each("{\\C1;אב גד } AB", [1, 1])]
#[case::two_written_with_it("{\\C1;אב גד  }AB", [2, 0])]
#[case::past_a_code_that_changes_nothing("{\\H1x;אב גד} AB", [0, 1])]
#[case::past_a_code_inside_the_run("{\\C1;אב} גד AB", [1, 0])]
fn blanks_behind_a_right_to_left_run(#[case] value: &str, #[case] want: [usize; 2]) {
    let style = bear_shx_style();
    let layout = layout_mtext(&MTextRenderOpts {
        want_glyph_boxes: true,
        ..text(value, 0.0, &style)
    });
    let written: Vec<char> = mtext_visible_text(value).chars().collect();
    let mut boxes = layout.glyph_boxes;
    boxes.sort_by(|a, b| a.local[0].total_cmp(&b.local[0]));
    let shown: String = boxes.iter().map(|cell| written[cell.vis]).collect();
    let (run, _) = shown.split_once("AB").expect("what follows the run");
    let blanks = [run.trim_start(), run.trim_end()].map(|rest| run.len() - rest.len());
    assert_eq!(blanks, want, "{shown:?}");
}

/// The background of a text covers the box it was defined with and what its
/// lines take past it, hung from the attachment; without a width it goes from
/// where the first line starts to where the last one ends (measured).
#[rstest]
#[case::its_box("BBBB", 40.0, 0.0, 0.0, [0.0, -8.0, 40.0, 0.0])]
#[case::a_line_wider_than_it("BBBB", 20.0, 0.0, 0.0, [0.0, -8.0, 30.0, 0.0])]
#[case::about_the_centre("BBBB", 20.0, 0.0, 0.5, [-15.0, -4.0, 15.0, 4.0])]
#[case::from_the_right("BBBB", 20.0, 0.0, 1.0, [-30.0, 0.0, 0.0, 8.0])]
#[case::its_height("BBBB", 40.0, 30.0, 0.0, [0.0, -30.0, 40.0, 0.0])]
#[case::its_height_from_the_middle("BBBB", 40.0, 30.0, 0.5, [-20.0, -15.0, 20.0, 15.0])]
#[case::its_height_from_the_bottom("BBBB", 40.0, 30.0, 1.0, [-40.0, 0.0, 0.0, 30.0])]
#[case::lines_deeper_than_it("B\\PB\\PB", 40.0, 30.0, 0.0, [0.0, -104.0 / 3.0, 40.0, 0.0])]
#[case::lines_on_both_sides("\\pqr;BB\\P\\pql;BBBB", 0.0, 0.0, 0.0, [-14.0, -64.0 / 3.0, 30.0, 0.0])]
fn a_background_covers_the_defined_box(
    #[case] value: &str,
    #[case] width: f32,
    #[case] height: f32,
    #[case] side: f32,
    #[case] want: [f32; 4],
) {
    let style = bear_shx_style();
    let layout = layout_mtext(&MTextRenderOpts {
        rectangle_height: height,
        attach_h_anchor: side,
        v_anchor: match side {
            0.0 => MTextVAnchor::Top,
            0.5 => MTextVAnchor::Middle,
            _ => MTextVAnchor::Bottom,
        },
        ..text(value, width, &style)
    });
    assert_near(&layout.background.concat(), &want);
}

/// Every column has a background of its own, as deep as it was made or as its
/// lines are; the gutter stays open (measured).
#[rstest]
#[case::fixed_ones_without_lines_too(3, false, &[], MTextVAnchor::Top, &[
    [0.0, -24.0, 20.0, 0.0],
    [24.0, -24.0, 44.0, 0.0],
    [48.0, -24.0, 68.0, 0.0],
])]
#[case::automatic_ones(3, true, &[], MTextVAnchor::Top, &[
    [0.0, -24.0, 20.0, 0.0],
    [24.0, -24.0, 44.0, 0.0],
])]
#[case::one_height_each(2, true, &[24.0, 40.0], MTextVAnchor::Top, &[
    [0.0, -24.0, 20.0, 0.0],
    [24.0, -40.0, 44.0, 0.0],
])]
#[case::each_about_the_middle(2, true, &[24.0, 40.0], MTextVAnchor::Middle, &[
    [0.0, -12.0, 20.0, 12.0],
    [24.0, -20.0, 44.0, 20.0],
])]
#[case::one_without_a_height(2, true, &[24.0, 0.0], MTextVAnchor::Top, &[
    [0.0, -24.0, 20.0, 0.0],
    [24.0, -8.0, 44.0, 0.0],
])]
#[case::none_without_lines_or_a_height(3, false, &[0.0], MTextVAnchor::Top, &[
    [0.0, -104.0 / 3.0, 20.0, 0.0],
])]
fn a_background_covers_each_column(
    #[case] count: usize,
    #[case] dynamic: bool,
    #[case] heights: &[f32],
    #[case] v_anchor: MTextVAnchor,
    #[case] want: &[[f32; 4]],
) {
    let style = bear_shx_style();
    let layout = layout_mtext(&MTextRenderOpts {
        columns: MTextColumns {
            dynamic,
            count,
            width: 20.0,
            gutter: 4.0,
            auto_height: heights.is_empty(),
            heights: heights.to_vec(),
            ..Default::default()
        },
        rectangle_height: if heights == [0.0] { 0.0 } else { 24.0 },
        v_anchor,
        ..text("B\\PB\\PB", 20.0, &style)
    });
    assert_near(&layout.background.concat(), &want.concat());
}

/// A line that shows nothing is placed like one that does, with the height of
/// its spaces. Only the last break of a text, with nothing behind it, opens no
/// line (measured).
#[test]
fn a_blank_line_at_an_edge_takes_its_place() {
    let style = bear_shx_style();
    for v_anchor in [MTextVAnchor::Top, MTextVAnchor::Middle, MTextVAnchor::Bottom] {
        let baselines = |value| {
            let text = text(value, 0.0, &style);
            layout_mtext(&MTextRenderOpts { v_anchor, ..text }).line_baselines
        };
        for (blank, shown) in [
            ("AA\\P ", "AA\\PAA"),
            ("AA\\P\\H0.5x; ", "AA\\P\\H0.5x;AA"),
            ("\\PAA", "AA\\PAA"),
            (" \\PAA", "AA\\PAA"),
            ("AA\\P", "AA"),
            ("AA\\P\\P", "AA\\PAA"),
            ("AA\\P\\P\\P", "AA\\PAA\\PAA"),
            ("{\\H2x;{\\H0.5x;AA}\\P}", "AA"),
        ] {
            assert_near(&baselines(blank), &baselines(shown));
        }
    }
}

/// A tab whose stop lies past the edge goes to the next line and moves the words
/// after it to that line's first stop. It opens that line also where the
/// paragraph ends with it (measured).
#[test]
fn a_tab_past_the_edge_leads_the_next_line() {
    let style = bear_shx_style();
    // A stop every 32, the last one before the edge at 96. The words end at 48.
    let of = |value| layout_mtext(&text(value, 100.0, &style));
    let led = of("\tBB\t\t\tBB");
    assert_near(&words(&led), &[32.0, 32.0]);
    assert_eq!(led.line_count, 2);
    for (value, lines) in [
        ("\tBB\\PBB", 2),
        ("\tBB\t\t\\PBB", 2),
        ("\tBB\t\t\t\\PBB", 3),
        ("\tBB\t\t\t\t\t\t\\PBB", 4),
        ("\tBB\t\t\t", 2),
    ] {
        assert_eq!(of(value).line_count, lines, "{value:?}");
    }
}

/// A line that ends at the very edge of the box breaks where the stored width
/// says, whichever side of the edge the font at hand puts it.
#[test]
fn a_line_at_the_edge_breaks_as_the_stored_width_says() {
    let style = bear_shx_style();
    // 58 wide in one line, and 36 at most in two.
    let boxed = |width: f32, stored: &[f64], columns: MTextColumns| {
        let text = text("BB AA BB", width, &style);
        layout_mtext_as_stored(&MTextRenderOpts { columns, ..text }, stored).line_count
    };
    let lines = |width, stored: &[f64]| boxed(width, stored, MTextColumns::default());
    let (under, over) = (57.8, 58.2);
    assert_eq!((lines(under, &[]), lines(over, &[])), (2, 1));
    // It fitted, by the stored width; so it does here.
    assert_eq!(lines(under, &[57.7]), 1);
    // The height first, as an attribute from a DWG has them.
    assert_eq!(lines(under, &[8.0, 57.7]), 1);
    // It broke, and the first line was the widest.
    assert_eq!(lines(over, &[36.0]), 2);
    // The width of another text says nothing.
    assert_eq!((lines(under, &[23.0]), lines(over, &[23.0])), (2, 1));
    // Nor does a width when no line comes near the edge.
    assert_eq!((lines(70.0, &[36.0]), lines(52.0, &[52.0])), (1, 2));
    // The one column of an ordinary text is its box.
    let column = MTextColumns { dynamic: true, count: 1, width: under, ..Default::default() };
    assert_eq!(boxed(under, &[57.7], column), 1);
}
