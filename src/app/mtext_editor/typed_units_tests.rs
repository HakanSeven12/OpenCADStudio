//! Typed values in the text editor: sizes and distances read as lengths in
//! the drawing's unit, factors take arithmetic but no unit name, and the
//! angle boxes are in degrees whatever the drawing's angle unit.

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::MTextMsg;
use crate::ui::window::mtext_dialogs::{LineMode, MTextDialogMsg as D};
use document::entities::mtext_format::MTextLineSpacing;
use document::{EntityType, Handle, MText};
use glam::DVec3;

/// A text 2.5 high in a drawing in metres that shows angles in grads.
fn with_text() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    let header = &mut app.tabs[1].scene.session.document.header;
    header.insertion_units = 6;
    header.angular_unit_format = 2;
    let mut mt = MText::with_value("ab", document::types::Vector3::new(0., 0., 0.));
    mt.height = 2.5;
    let h = app.tabs[1]
        .scene
        .session
        .document
        .add_entity(EntityType::MText(Box::new(mt)))
        .unwrap();
    app.open_mtext_editor(DVec3::ZERO, Some(h), "ab", 2.5, None);
    (app, h)
}

fn send(app: &mut OpenCADStudio, message: MTextMsg) {
    let _ = app.update(Message::MText(message));
}

fn dialog(app: &mut OpenCADStudio, message: D) {
    let _ = app.update(Message::MTextDialog(message));
}

#[test]
fn the_height_and_the_box_sizes_read_as_lengths_in_the_drawing_unit() {
    let (mut app, _) = with_text();
    send(&mut app, MTextMsg::Height("25cm".into()));
    send(&mut app, MTextMsg::RectWidthField("=3/2".into()));
    let ed = app.mtext_editor.as_ref().unwrap();
    assert!(
        (ed.height_value() - 0.25).abs() < 1e-12,
        "{}",
        ed.height_value()
    );
    assert!((ed.rect_width - 1.5).abs() < 1e-12, "{}", ed.rect_width);
    assert_eq!(ed.draft_error(), None);
    send(&mut app, MTextMsg::RectWidthField("50cm".into()));
    assert!((app.mtext_editor.as_ref().unwrap().rect_width - 0.5).abs() < 1e-12);
    // An angle is not a size: the box keeps the last width.
    send(&mut app, MTextMsg::RectWidthField("45d".into()));
    assert!((app.mtext_editor.as_ref().unwrap().rect_width - 0.5).abs() < 1e-12);

    send(&mut app, MTextMsg::ColumnMode("Static".into()));
    send(&mut app, MTextMsg::ColumnCount("=1+2".into()));
    send(&mut app, MTextMsg::ColumnWidth("120cm".into()));
    send(&mut app, MTextMsg::ColumnGutter("=1/10".into()));
    send(&mut app, MTextMsg::ColumnHeight("3m+50cm".into()));
    let mt = app.mtext_editor.as_ref().unwrap().build_mtext();
    assert_eq!(mt.column_data.column_count, 3);
    assert!(
        (mt.column_data.width - 1.2).abs() < 1e-12,
        "{}",
        mt.column_data.width
    );
    assert!(
        (mt.column_data.gutter - 0.1).abs() < 1e-12,
        "{}",
        mt.column_data.gutter
    );
    assert!(mt.rectangle_height.is_some_and(|h| (h - 3.5).abs() < 1e-12));

    // The height of selected characters is a length too.
    let ed = app.mtext_editor.as_mut().unwrap();
    ed.sel = Some((0, 1));
    ed.sel_anchor = 0;
    ed.caret = 1;
    send(&mut app, MTextMsg::Height("30cm".into()));
    let raw = app.mtext_editor.as_ref().unwrap().content.text();
    assert!(raw.contains(r"\H0.3;"), "{raw}");
}

#[test]
fn the_factors_and_the_degree_boxes_read_as_numbers() {
    let (mut app, _) = with_text();
    send(&mut app, MTextMsg::Width("=3/2".into()));
    // The drawing shows grads; the oblique and rotation boxes are degrees,
    // and a unit name converts.
    send(&mut app, MTextMsg::Oblique("50g".into()));
    send(&mut app, MTextMsg::Rotation("=90/2".into()));
    send(&mut app, MTextMsg::LineSpacingInput("=3/2".into()));
    let ed = app.mtext_editor.as_ref().unwrap();
    let raw = ed.content.text();
    assert!(raw.contains(r"\W1.5;"), "{raw}");
    assert!(raw.contains(r"\Q45;"), "{raw}");
    assert!((ed.rotation_input_value().unwrap().to_degrees() - 45.0).abs() < 1e-9);
    assert!((ed.line_spacing - 1.5).abs() < 1e-12);
    assert_eq!(ed.draft_error(), None);
    send(&mut app, MTextMsg::Rotation("50g".into()));
    let ed = app.mtext_editor.as_ref().unwrap();
    assert!((ed.rotation_input_value().unwrap().to_degrees() - 45.0).abs() < 1e-9);
    // A factor has no unit.
    send(&mut app, MTextMsg::LineSpacingInput("2m".into()));
    assert!((app.mtext_editor.as_ref().unwrap().line_spacing - 1.5).abs() < 1e-12);
}

#[test]
fn the_paragraph_window_reads_distances_in_the_drawing_unit() {
    let (mut app, _) = with_text();
    app.open_mtext_dialog("PARAGRAPH");
    // The text is 2.5 high: 250 cm is one text height.
    dialog(&mut app, D::Hanging("250cm".into()));
    dialog(&mut app, D::FirstLine("=5/2+250cm".into()));
    dialog(&mut app, D::LineOn(true));
    dialog(&mut app, D::LineMode(LineMode::Exactly));
    dialog(&mut app, D::LineAt("500cm".into()));
    dialog(&mut app, D::Ok);
    let props = app.mtext_editor.as_ref().unwrap().caret_paragraph_props();
    assert_eq!(props.left_margin, Some(1.0));
    assert_eq!(props.first_line_indent, Some(1.0));
    assert_eq!(props.line_spacing, Some(MTextLineSpacing::Exact(2.0)));

    app.open_mtext_dialog("PARAGRAPH");
    dialog(&mut app, D::LineMode(LineMode::Multiple));
    dialog(&mut app, D::LineAt("=3/2x".into()));
    dialog(&mut app, D::Ok);
    let props = app.mtext_editor.as_ref().unwrap().caret_paragraph_props();
    assert_eq!(props.line_spacing, Some(MTextLineSpacing::Multiple(1.5)));
    // A multiple is a factor: a length is not one.
    app.open_mtext_dialog("PARAGRAPH");
    dialog(&mut app, D::LineAt("2m".into()));
    dialog(&mut app, D::Ok);
    let props = app.mtext_editor.as_ref().unwrap().caret_paragraph_props();
    assert_ne!(props.line_spacing, Some(MTextLineSpacing::Multiple(2.0)));
}

#[test]
fn the_height_shows_in_the_drawing_units_and_stays_exact() {
    let (mut app, h) = with_text();
    let exact = 1.0 / 18.0;
    let document = &mut app.tabs[1].scene.session.document;
    document.header.linear_unit_format = 4;
    document.header.linear_unit_precision = 4;
    if let Some(EntityType::MText(mt)) = document.get_entity_mut(h) {
        mt.height = exact;
    }
    let ribbon_height = |app: &OpenCADStudio| app.text_editor_ribbon_state().unwrap().height;
    // The first letter 18 high, the second as high as the text.
    app.open_mtext_editor(DVec3::ZERO, Some(h), r"{\H18;a}b", exact, None);
    send(&mut app, MTextMsg::Width("1".into()));
    let select = |app: &mut OpenCADStudio, from: usize, to: usize| {
        let ed = app.mtext_editor.as_mut().unwrap();
        ed.sel = Some((from, to));
        ed.sel_anchor = from;
        ed.caret = to;
    };
    select(&mut app, 0, 1);
    assert_eq!(ribbon_height(&app), "1'-6\"");
    select(&mut app, 1, 2);
    assert_eq!(ribbon_height(&app), "0 1/16\"");
    // Different heights: the height of the text as a whole.
    select(&mut app, 0, 2);
    assert_eq!(ribbon_height(&app), "0 1/16\"");
    // The box only shows the rounded height.
    assert_eq!(app.mtext_editor.as_ref().unwrap().height_value(), exact);
}
