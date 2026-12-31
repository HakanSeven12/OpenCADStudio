//! Metafile text on a canvas: where a run stands, how far it goes and what
//! its bytes say.

use super::*;

const WHITE: [u8; 4] = [255; 4];
const RED: Rgba = Rgba([255, 0, 0, 255]);

/// A page of 400 by 400 whose text is 40 to the em, one canvas pixel to a
/// logical unit.
fn page(text_align: u32) -> (Canvas, Dc) {
    let mut dc = Dc::new();
    dc.ss = 1.0;
    dc.font.height = -40.0;
    dc.text_align = text_align;
    (Canvas::new(400, 400, 1), dc)
}

const TOP: u32 = 0;
const UPDATE_CP: u32 = 1;
const RIGHT: u32 = 2;
const CENTER: u32 = 6;
const BOTTOM: u32 = 8;
const BASELINE: u32 = 24;

/// The box `[left, top, right, bottom]` of the pixels that are not white.
fn ink(canvas: &Canvas) -> Option<[usize; 4]> {
    let mut found: Option<[usize; 4]> = None;
    for (i, px) in canvas.px.as_chunks::<4>().0.iter().enumerate() {
        if *px != WHITE {
            let (x, y) = (i % canvas.w, i / canvas.w);
            let b = found.get_or_insert([x, y, x + 1, y + 1]);
            *b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
        }
    }
    found
}

/// What `text` with the advances `dx` marks at (200, 200).
fn drawn(text_align: u32, text: &str, dx: &[f32], change: impl Fn(&mut Dc)) -> [usize; 4] {
    let (mut canvas, mut dc) = page(text_align);
    change(&mut dc);
    draw_text(&mut canvas, &mut dc, 200.0, 200.0, text, Some(dx), None);
    ink(&canvas).expect("the text is drawn")
}

#[test]
fn text_stands_on_under_or_over_its_reference_point() {
    let base = drawn(BASELINE, "H", &[30.0], |_| {});
    assert!(base[3].abs_diff(200) <= 1, "{base:?}");
    // A capital is about seven tenths of the em.
    assert!((22..=34).contains(&(base[3] - base[1])), "{base:?}");
    assert!(drawn(TOP, "H", &[30.0], |_| {})[1] >= 200);
    assert!(drawn(BOTTOM, "H", &[30.0], |_| {})[3] <= 200);
}

#[test]
fn text_is_left_centred_or_right_of_its_reference_point() {
    let at = |h: u32| drawn(BASELINE | h, "H", &[40.0], |_| {});
    let (left, centre, right) = (at(0), at(CENTER), at(RIGHT));
    assert!(left[0] >= 200 && right[2] <= 200, "{left:?} {right:?}");
    // The run is 40 wide: half of it, and all of it, to the left.
    assert!((left[0] - centre[0]).abs_diff(20) <= 1 && (left[0] - right[0]).abs_diff(40) <= 1);
}

#[test]
fn recorded_advances_place_each_letter() {
    let one = drawn(BASELINE, "I", &[10.0], |_| {});
    let two = drawn(BASELINE, "II", &[120.0, 10.0], |_| {});
    assert_eq!(two[0], one[0]);
    assert!((two[2] - one[2]).abs_diff(120) <= 1, "{one:?} {two:?}");
}

#[test]
fn turned_text_runs_up_the_page() {
    // A quarter turn counterclockwise: up the page, its top to the left.
    let up = drawn(BASELINE, "HH", &[40.0, 40.0], |dc| dc.font.escapement = 900.0);
    assert!(up[2] <= 201 && up[3] <= 201, "{up:?}");
    assert!(up[3] - up[1] > 50 && up[2] - up[0] < 40, "{up:?}");
}

#[test]
fn lines_under_and_through_run_the_whole_advance() {
    let under = drawn(BASELINE, " ", &[100.0], |dc| dc.font.underline = true);
    assert_eq!((under[0], under[2]), (200, 300));
    assert!(under[1] >= 200 && under[3] <= 212, "{under:?}");
    let through = drawn(BASELINE, " ", &[100.0], |dc| dc.font.strikeout = true);
    assert_eq!((through[0], through[2]), (200, 300));
    assert!(through[1] > 172 && through[3] < 200, "{through:?}");
}

#[test]
fn text_from_the_current_position_moves_it_along_the_run() {
    let moved = |escapement: f32| {
        let (mut canvas, mut dc) = page(BASELINE | UPDATE_CP);
        dc.font.escapement = escapement;
        dc.pos = (150.0, 160.0);
        // The point given with the text does not count here.
        draw_text(&mut canvas, &mut dc, 0.0, 0.0, "HI", Some(&[30.0, 40.0]), None);
        (dc.pos.0.round(), dc.pos.1.round(), ink(&canvas).expect("the text is drawn"))
    };
    let (x, y, marked) = moved(0.0);
    assert_eq!((x, y), (220.0, 160.0));
    assert!(marked[0] >= 150 && marked[3].abs_diff(160) <= 1, "{marked:?}");
    let (x, y, _) = moved(900.0);
    assert_eq!((x, y), (150.0, 90.0));
}

#[test]
fn an_opaque_run_fills_its_rectangle_first() {
    let (mut canvas, mut dc) = page(BASELINE);
    dc.bk_color = RED;
    draw_text(&mut canvas, &mut dc, 50.0, 50.0, " ", Some(&[10.0]), Some([60.0, 40.0, 40.0, 30.0]));
    assert_eq!(ink(&canvas), Some([40, 30, 60, 40]));
    assert_eq!(canvas.px.as_chunks::<4>().0.iter().filter(|p| **p == RED.0).count(), 200);
}

#[test]
fn text_is_in_its_colour_and_too_small_text_is_left_out() {
    let (mut canvas, mut dc) = page(BASELINE);
    dc.text_color = RED;
    dc.font.height = -0.4;
    draw_text(&mut canvas, &mut dc, 200.0, 200.0, "H", None, None);
    draw_text(&mut canvas, &mut dc, 200.0, 200.0, "", None, None);
    assert_eq!(ink(&canvas), None);
    dc.font.height = -40.0;
    draw_text(&mut canvas, &mut dc, 200.0, 200.0, "H", None, None);
    assert!(canvas.px.as_chunks::<4>().0.contains(&RED.0));
    assert!(canvas.px.as_chunks::<4>().0.iter().all(|p| *p == RED.0 || *p == WHITE), "no other colour");
}

#[test]
fn bytes_read_in_the_font_s_code_page() {
    let western = Font::default();
    let turkish = Font { charset: 162, ..Font::default() };
    // Windows-1252: punctuation in 0x80 to 0x9F, Latin-1 above.
    assert_eq!(decode_ansi(b"\x8010 \x96 \x93a\x94\x85", &western), "€10 – “a”…");
    assert_eq!(decode_ansi(b"\xD0\xDD\xDE\xF0\xFD\xFE", &western), "ÐÝÞðýþ");
    // Windows-1254 has the Turkish letters in their place.
    assert_eq!(decode_ansi(b"\xD0\xDD\xDE\xF0\xFD\xFE\xE7", &turkish), "ĞİŞğış\u{e7}");
}

#[test]
fn every_windows_1252_punctuation_byte_reads() {
    assert_eq!(decode_ansi(b"\x8A\x99\x9C", &Font::default()), "Š™œ");
}
