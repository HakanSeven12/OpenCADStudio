//! An MLEADER whose label sizes its parts with inline `\H`.
use super::*;
use crate::app::OpenCADStudio;
use document::entities::multileader::TextAttachmentPointType;

const RAW: &str = r"{\H0.2;Stalp cu }\P{\H0.2;separator\P}";
const OBJECT_HEIGHT: f64 = 0.8097;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    app
}

/// A label with Justify Right whose two lines are sized by inline `\H`, open
/// in the in-place editor.
fn open_mleader(app: &mut OpenCADStudio) {
    let mut ml = document::entities::MultiLeader::default();
    ml.context.text_string = RAW.into();
    ml.context.text_height = OBJECT_HEIGHT;
    ml.context.text_location = Vector3::new(10.0, 5.0, 0.0);
    ml.context.text_attachment_point = TextAttachmentPointType::TopRight;
    let h = app.tabs[1]
        .scene
        .session
        .document
        .add_entity(EntityType::MultiLeader(Box::new(ml)))
        .unwrap();
    app.open_mtext_editor(DVec3::new(10.0, 5.0, 0.0), Some(h), RAW, OBJECT_HEIGHT, None);
}

fn ed(app: &OpenCADStudio) -> &MTextEditorState {
    app.mtext_editor.as_ref().unwrap()
}

fn caret_at(app: &mut OpenCADStudio, at: usize) {
    let ed = app.mtext_editor.as_mut().unwrap();
    ed.caret = at;
    ed.sel = Some((at, at));
    ed.sel_anchor = at;
}

fn ribbon_height(app: &OpenCADStudio) -> String {
    app.text_editor_ribbon_state().unwrap().height
}

// ── C: the box opens on the side the label is drawn on ───────────────────

#[test]
fn a_right_attached_multileader_label_opens_to_the_left_of_its_location() {
    let mut app = new_app();
    open_mleader(&mut app);
    let ed = ed(&app);
    // The label is drawn to the left of its text location (the landing).
    assert_eq!(ed.box_growth(), -1.0, "the box grows leftwards");
    // The last letters of both lines (`u` of "cu", `r` of "separator") end at
    // the location; they began 1.1 to its right when the box opened rightwards.
    for vis in [7, 18] {
        let right = ed.glyph_boxes.iter().find(|b| b.vis == vis).unwrap().xmax;
        // Glyph bounds can extend a fraction past the 0.02-unit MText inset.
        assert!(right <= 0.021, "the text ends at the location, not past it: {vis} {right}");
    }
}

// ── B: the Height field shows the height of the text at the caret ────────

#[test]
fn the_height_field_shows_the_inline_height_at_the_caret_not_the_objects() {
    let mut app = new_app();
    open_mleader(&mut app);
    // Reopened: the caret is at the end, on the empty last line the `\H0.2`
    // group of the line above still holds, so a character typed there is 0.2.
    assert_eq!(ribbon_height(&app), "0.2000", "caret at the end");
    // Inside the first line.
    caret_at(&mut app, 3);
    assert_eq!(ribbon_height(&app), "0.2000", "caret inside Stalp");
}

#[test]
fn the_height_field_follows_the_selection_and_keeps_a_height_typed_for_the_text() {
    let mut app = new_app();
    app.open_mtext_editor(DVec3::ZERO, None, r"{\H0.2;ab}cd", OBJECT_HEIGHT, None);
    // Selected 'ab': one height.
    {
        let ed = app.mtext_editor.as_mut().unwrap();
        ed.sel = Some((0, 2));
        ed.sel_anchor = 0;
        ed.caret = 2;
    }
    assert_eq!(ribbon_height(&app), "0.2000");
    // 'bc' mixes 0.2 and the object's height: the object's is shown.
    {
        let ed = app.mtext_editor.as_mut().unwrap();
        ed.sel = Some((1, 3));
        ed.sel_anchor = 1;
        ed.caret = 3;
    }
    assert_eq!(ribbon_height(&app), "0.8097");
    // At the end of 'cd' (no override there): the object's height.
    caret_at(&mut app, 4);
    assert_eq!(ribbon_height(&app), "0.8097");
}

#[test]
fn a_plain_mtext_shows_the_inline_height_at_its_caret_too() {
    let mut app = new_app();
    app.open_mtext_editor(DVec3::ZERO, None, RAW, OBJECT_HEIGHT, None);
    assert_eq!(ribbon_height(&app), "0.2000");
}

// ── A: the editor frame is sized by the text laid out, not the object ────

#[test]
fn the_editor_frame_hugs_text_sized_by_inline_height() {
    let mut app = new_app();
    open_mleader(&mut app);
    let ed = ed(&app);
    let (top, bottom) = ed.frame_extent();
    let highest = ed
        .glyph_boxes
        .iter()
        .map(|b| b.ymax)
        .fold(0.0_f32, f32::max);
    let lowest = ed
        .glyph_boxes
        .iter()
        .map(|b| b.ymin)
        .fold(0.0_f32, f32::min);
    // The text is 0.2 high: a margin of a text height at most, never the
    // object's 0.8097 (which put the frame 1.9 below the location).
    assert!(
        top - highest <= 0.2 + 1e-3,
        "top {top} over text top {highest}"
    );
    assert!(
        lowest - bottom <= 0.2 + 1e-3,
        "bottom {bottom} under text bottom {lowest}"
    );
}

#[test]
fn caret_and_underline_boxes_follow_the_inline_heights() {
    // The boxes the caret, the selection and the spelling underline are placed
    // by come from the same layout as the glyphs: 0.2 high, a line pitch of
    // 0.2 + (0.2 + 0.8097) / 3, not the object's height.
    let mut app = new_app();
    open_mleader(&mut app);
    let ed = ed(&app);
    let pitch = 0.2 + (0.2 + OBJECT_HEIGHT as f32) / 3.0;
    for b in ed.glyph_boxes.iter().filter(|b| b.vis < 20) {
        assert!((b.ymax - b.ymin - 0.2).abs() < 1e-3, "{b:?}");
    }
    let top = |vis: usize| ed.glyph_boxes.iter().find(|b| b.vis == vis).unwrap().ymax;
    assert!(
        (top(0) - top(10) - pitch).abs() < 1e-3,
        "{} {}",
        top(0),
        top(10)
    );
    assert!(
        (top(10) - top(20) - pitch).abs() < 1e-3,
        "{} {}",
        top(10),
        top(20)
    );
    assert!(
        (ed.text_height() - 0.2).abs() < 1e-3,
        "{}",
        ed.text_height()
    );
}

#[test]
fn text_without_an_inline_height_sizes_the_frame_by_the_object_height() {
    let mut app = new_app();
    // A capital A is as tall as the text in any font.
    app.open_mtext_editor(DVec3::ZERO, None, "AA", 2.5, None);
    let ed = ed(&app);
    assert!(
        (ed.text_height() - 2.5).abs() < 1e-3,
        "{}",
        ed.text_height()
    );
    let (top, bottom) = ed.frame_extent();
    assert!((top - 1.25).abs() < 1e-3, "{top}");
    assert!((bottom - (-2.5 * 1.8 - 1.25)).abs() < 1e-3, "{bottom}");
}

// ── A: an empty last line or a space does not size the frame ─────────────

/// A left-attached label with no width whose 1-high text is followed by an
/// empty line kept at height 20 (`\P` inside the `\H20` group).
fn open_label_with_a_tall_empty_line(app: &mut OpenCADStudio, raw: &str) {
    let mut ml = document::entities::MultiLeader::default();
    ml.context.text_string = raw.into();
    ml.context.text_height = 4.0;
    ml.context.text_location = Vector3::new(10.0, 5.0, 0.0);
    ml.context.text_attachment_point = TextAttachmentPointType::TopLeft;
    let h = app.tabs[1]
        .scene
        .session
        .document
        .add_entity(EntityType::MultiLeader(Box::new(ml)))
        .unwrap();
    app.open_mtext_editor(DVec3::new(10.0, 5.0, 0.0), Some(h), raw, 4.0, None);
}

#[test]
fn an_empty_line_or_a_space_at_a_larger_height_does_not_size_the_frame() {
    for raw in [r"{\H20;{\H1;asdasd}\P}", r"{\H20;{\H1;asdasd} }"] {
        let mut app = new_app();
        open_label_with_a_tall_empty_line(&mut app, raw);
        let ed = ed(&app);
        assert!(
            (ed.text_height() - 1.0).abs() < 1e-3,
            "{raw}: {}",
            ed.text_height()
        );
        let (top, bottom) = ed.frame_extent();
        // The text is 1 high: the frame stays a few units deep, not the 72 an
        // invisible 20-high line made it.
        assert!(top - bottom < 6.0, "{raw}: frame {top}..{bottom}");
        // "asdasd" at height 1 is 4.7 wide: the frame hugs it (plus room for
        // the caret), neither the empty line's 8.1 nor a default 80.
        let width = ed.frame_width();
        assert!(width > 4.6 && width < 6.0, "{raw}: width {width}");
    }
}

#[test]
fn a_multileader_without_a_width_is_edited_unwrapped_and_its_frame_hugs_the_text() {
    let mut app = new_app();
    let raw = "a long label that runs well past twenty characters";
    open_label_with_a_tall_empty_line(&mut app, raw);
    let ed = ed(&app);
    // No width: one line, as the drawing shows it.
    let line_tops: std::collections::BTreeSet<i32> = ed
        .glyph_boxes
        .iter()
        .map(|b| (b.ymax * 100.0).round() as i32)
        .collect();
    assert_eq!(line_tops.len(), 1, "wrapped into {} lines", line_tops.len());
    let (lo, hi) = ed
        .glyph_boxes
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), b| {
            (lo.min(b.local[0]), hi.max(b.local[2]))
        });
    let text = f64::from(hi - lo);
    let width = ed.frame_width();
    assert!(
        width >= text - 1e-3 && width <= text + 4.0 + 1e-3,
        "text {text}, frame {width}"
    );
    assert_eq!(ed.build_mtext().rectangle_width, 0.0);
}
