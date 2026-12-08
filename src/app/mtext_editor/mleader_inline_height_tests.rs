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
    assert_eq!(ribbon_height(&app), "0.2", "caret at the end");
    // Inside the first line.
    caret_at(&mut app, 3);
    assert_eq!(ribbon_height(&app), "0.2", "caret inside Stalp");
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
    assert_eq!(ribbon_height(&app), "0.2");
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
    assert_eq!(ribbon_height(&app), "0.2");
}
