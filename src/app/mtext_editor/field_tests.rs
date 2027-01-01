//! Text around native FIELDs: the fields are atomic, the text around them
//! is edited and formatted, and the save matches what the codec would write.
use super::*;
use crate::app::{Message, OpenCADStudio};
use document::fields::NewField;
use document::objects::ObjectType;
use document::DxfVersion;
use crate::ui::messages::MTextMsg;

/// An MTEXT whose value is `template` with each `%<\_FldIdx n>%` shown as
/// `values[n]`, opened in the editor.
fn host(template: &str, values: &[&str]) -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    let doc = &mut app.tabs[1].scene.session.document;
    let h = doc
        .add_entity(EntityType::MText(Box::new(MText::with_value(
            "",
            document::types::Vector3::new(0., 0., 0.),
        ))))
        .unwrap();
    doc.set_text_field(h, template, children(values)).unwrap();
    let value = value(&app, h);
    app.open_mtext_editor(DVec3::ZERO, Some(h), &value, 2.5, None);
    (app, h)
}
fn children(values: &[&str]) -> Vec<NewField> {
    values
        .iter()
        .enumerate()
        .map(|(i, v)| NewField::new(format!(r"\AcVar CustomValue{i}"), *v))
        .collect()
}
fn value(app: &OpenCADStudio, h: Handle) -> String {
    match app.tabs[1].scene.session.document.get_entity(h) {
        Some(EntityType::MText(t)) => t.value.clone(),
        _ => panic!(),
    }
}
fn raw(app: &OpenCADStudio) -> String {
    ed(app).content.text()
}
fn ed(app: &OpenCADStudio) -> &MTextEditorState {
    app.mtext_editor.as_ref().unwrap()
}
fn caret(app: &mut OpenCADStudio, at: usize) {
    let ed = app.mtext_editor.as_mut().unwrap();
    ed.sel = Some((at, at));
    ed.sel_anchor = at;
    ed.caret = at;
}
fn select(app: &mut OpenCADStudio, a: usize, b: usize) {
    let ed = app.mtext_editor.as_mut().unwrap();
    ed.sel = Some((a, b));
    ed.sel_anchor = a;
    ed.caret = b;
}
/// Every FIELD-related object except the host's container.
fn other_field_objects(app: &OpenCADStudio, container: Handle) -> Vec<String> {
    let doc = &app.tabs[1].scene.session.document;
    let mut out: Vec<String> = doc
        .objects
        .iter()
        .filter(|(h, o)| {
            **h != container && matches!(o, ObjectType::Field(_) | ObjectType::FieldList(_))
        })
        .map(|(h, o)| format!("{h:?}{o:?}"))
        .collect();
    out.sort();
    out
}
fn container(app: &OpenCADStudio, h: Handle) -> (Handle, String, String) {
    let doc = &app.tabs[1].scene.session.document;
    let (handle, field) = doc
        .objects
        .iter()
        .find_map(|(handle, o)| match o {
            ObjectType::Field(f) if f.evaluator_id == "_text" && f.owner != Handle::NULL => {
                let _ = h;
                Some((*handle, f.clone()))
            }
            _ => None,
        })
        .unwrap();
    let checksum = field
        .child_values
        .iter()
        .find(|c| c.key == "ACFD_FIELDTEXT_CHECKSUM")
        .map(|c| format!("{:?}", c.value))
        .unwrap();
    (handle, field.code, checksum)
}

#[test]
fn text_around_a_field_is_edited_and_saved_as_the_codec_would() {
    let (mut app, h) = host(r"a %<\_FldIdx 0>% b", &["12"]);
    assert_eq!(raw(&app), "a 12 b");
    let (handle, _, _) = container(&app, h);
    let others = other_field_objects(&app, handle);
    // Before, after, and right next to the field.
    caret(&mut app, 0);
    app.mtext_type("x");
    caret(&mut app, 5);
    app.mtext_type("y");
    let end = doc_to_cells(&ed(&app).doc).len();
    caret(&mut app, end);
    app.mtext_type("!");
    assert_eq!(raw(&app), "xa 12y b!");
    assert!(app.mtext_commit());
    // A codec-only control: the same template set from scratch.
    let mut control = app.tabs[1].scene.session.document.clone();
    control
        .set_text_field(h, r"xa %<\_FldIdx 0>%y b!", children(&["12"]))
        .unwrap();
    let Some(EntityType::MText(t)) = control.get_entity(h) else {
        panic!()
    };
    assert_eq!(value(&app, h), t.value);
    let (_, code, checksum) = container(&app, h);
    assert_eq!(code, r"xa %<\_FldIdx 0>%y b!");
    let control_checksum = control
        .objects
        .values()
        .find_map(|o| match o {
            ObjectType::Field(f) if f.evaluator_id == "_text" => f
                .child_values
                .iter()
                .find(|c| c.key == "ACFD_FIELDTEXT_CHECKSUM")
                .map(|c| format!("{:?}", c.value)),
            _ => None,
        })
        .unwrap();
    assert_eq!(checksum, control_checksum);
    // The field objects themselves are untouched.
    assert_eq!(other_field_objects(&app, handle), others);
}

/// The editor shades each field's text gray, as the canvas does, also past
/// a line break and after an edit before it.
#[test]
fn the_editor_shades_each_fields_text() {
    let (mut app, _) = host(r"a %<\_FldIdx 0>%\P%<\_FldIdx 1>% b", &["12", "345"]);
    assert_eq!(ed(&app).field_shading(), vec![(2, 4), (5, 8)]);
    caret(&mut app, 0);
    app.mtext_type("x");
    assert_eq!(ed(&app).field_shading(), vec![(3, 5), (6, 9)]);
    let (app, _) = plain();
    assert!(ed(&app).field_shading().is_empty());
}

#[test]
fn a_fields_own_text_cannot_be_typed_into_or_split() {
    let (mut app, _) = host(r"a %<\_FldIdx 0>% b", &["12"]);
    let before = raw(&app);
    caret(&mut app, 3);
    app.mtext_type("x");
    assert_eq!(raw(&app), before);
    select(&mut app, 3, 6);
    app.mtext_backspace();
    assert_eq!(raw(&app), before, "a selection over half of the field");
    select(&mut app, 1, 5);
    app.mtext_type("x");
    assert_eq!(raw(&app), before, "typing over the field");
    // Right next to it both sides work.
    caret(&mut app, 2);
    app.mtext_backspace();
    assert_eq!(raw(&app), "a12 b");
}

#[test]
fn a_key_next_to_a_field_deletes_it_whole() {
    for (at, backspace) in [(4, true), (2, false)] {
        let (mut app, h) = host(r"a %<\_FldIdx 0>% b", &["12"]);
        caret(&mut app, at);
        if backspace {
            app.mtext_backspace();
        } else {
            app.mtext_delete();
        }
        assert_eq!(raw(&app), "a  b");
        assert!(app.mtext_commit());
        assert_eq!(container(&app, h).1, "a  b");
        let fields = app.tabs[1]
            .scene
            .session.document
            .objects
            .values()
            .filter(|o| matches!(o, ObjectType::Field(_)))
            .count();
        assert_eq!(fields, 1, "only the container is left");
    }
}

#[test]
fn a_selection_over_a_whole_field_deletes_it_and_undo_brings_it_back() {
    let (mut app, h) = host(r"a %<\_FldIdx 0>% b", &["12"]);
    select(&mut app, 2, 4);
    app.mtext_backspace();
    assert_eq!(raw(&app), "a  b");
    app.mtext_undo();
    assert_eq!(raw(&app), "a 12 b");
    assert!(app.mtext_commit());
    assert_eq!(container(&app, h).1, r"a %<\_FldIdx 0>% b");
}

#[test]
fn equal_characters_beside_a_field_follow_the_caret() {
    // "1" + field "1" + "1": typing "1" in front of the field must stay a
    // literal in front of it, not move the field.
    let (mut app, h) = host(r"1%<\_FldIdx 0>%1", &["1"]);
    caret(&mut app, 1);
    app.mtext_type("1");
    assert_eq!(raw(&app), "1111");
    let ed_spans = ed(&app).field_host.as_ref().unwrap().spans.clone();
    assert_eq!(ed_spans, vec![2..3]);
    assert!(app.mtext_commit());
    assert_eq!(container(&app, h).1, r"11%<\_FldIdx 0>%1");
}

#[test]
fn two_fields_and_undo_keep_the_spans_in_step() {
    let (mut app, h) = host(r"%<\_FldIdx 0>%-%<\_FldIdx 1>%", &["A", "B"]);
    assert_eq!(raw(&app), "A-B");
    caret(&mut app, 2);
    app.mtext_type("mid");
    assert_eq!(raw(&app), "A-midB");
    app.mtext_undo();
    assert_eq!(raw(&app), "A-B");
    caret(&mut app, 1);
    app.mtext_type(" ");
    assert!(app.mtext_commit());
    assert_eq!(container(&app, h).1, r"%<\_FldIdx 0>% -%<\_FldIdx 1>%");
}

#[test]
fn formatting_beside_a_field_is_saved_and_over_it_is_refused() {
    let (mut app, h) = host(r"a %<\_FldIdx 0>% b", &["12"]);
    // Over the field's own text: refused, nothing changes.
    select(&mut app, 1, 5);
    app.mtext_apply_fmt(MTextFmt::Underline);
    assert_eq!(raw(&app), "a 12 b");
    // Beside it, and the object font in front of everything: kept, and
    // the template follows with the same codes.
    select(&mut app, 0, 1);
    app.mtext_apply_fmt(MTextFmt::Underline);
    caret(&mut app, 0);
    let _ = app.update(Message::MText(MTextMsg::FontPicker(
        crate::ui::font_picker::FontPickerEvent::Pick(crate::ui::font_picker::FontChoice::Stroke(
            "Simplex".into(),
        )),
    )));
    assert_eq!(raw(&app), r"\fSimplex;{\La} 12 b");
    assert!(app.mtext_commit());
    assert_eq!(container(&app, h).1, r"\fSimplex;{\La} %<\_FldIdx 0>% b");
    let span = 16..18;
    assert_eq!(
        document::fields::field_spans(&app.tabs[1].scene.session.document, h, &value(&app, h)),
        Some(vec![span]),
        "the field is found again in the formatted text"
    );
}

#[test]
fn an_edited_field_host_reopens_editable_after_dwg_and_dxf() {
    let (mut app, h) = host(r"a %<\_FldIdx 0>% b", &["12"]);
    caret(&mut app, 0);
    app.mtext_type("x");
    assert!(app.mtext_commit());
    for (ext, version) in [("dwg", DxfVersion::AC1032), ("dxf", DxfVersion::AC1032)] {
        let bytes = crate::io::save_to_bytes(&app.tabs[1].scene.session.document, ext, version).unwrap();
        let doc = crate::io::load_bytes(&format!("field.{ext}"), bytes).unwrap();
        let Some(EntityType::MText(t)) = doc.get_entity(h) else {
            panic!()
        };
        assert_eq!(t.value, "xa 12 b", "{ext}");
        let span = 3..5;
        assert_eq!(
            document::fields::field_spans(&doc, h, &t.value),
            Some(vec![span]),
            "{ext}: the field is found again"
        );
        let mut reopened = OpenCADStudio::new_for_test();
        reopened
            .tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(1));
        reopened.active_tab = 1;
        reopened.tabs[1].scene.session.document = doc.clone();
        reopened.open_mtext_editor(DVec3::ZERO, Some(h), &t.value, 2.5, None);
        caret(&mut reopened, 0);
        reopened.mtext_type("y");
        assert_eq!(raw(&reopened), "yxa 12 b", "{ext}");
    }
}

/// A drawing whose document has the custom property "Job No" = "42-7".
fn with_job_no(app: &mut OpenCADStudio) {
    app.tabs[1].scene.session.document.summary_info.custom_properties =
        vec![("Job No".into(), "42-7".into())];
}

/// Ctrl+F in the editor, then the Document field "Job No", then OK.
fn insert_job_no(app: &mut OpenCADStudio) {
    use crate::ui::window::field_dialog::{FieldDialogMsg, CATEGORIES};
    let _ = app.run_action("FIND");
    let category = CATEGORIES
        .iter()
        .position(|(name, _)| *name == "Document")
        .unwrap();
    let _ = app.on_field_dialog(FieldDialogMsg::Category(category));
    let pick = app
        .field_dialogs.field_dialog
        .as_ref()
        .expect("the Field dialog is open")
        .entries()
        .into_iter()
        .find(|row| row.0 == "Job No")
        .unwrap();
    let _ = app.on_field_dialog(pick.2);
    let _ = app.on_field_dialog(FieldDialogMsg::Ok);
}

/// A plain text "ab" opened in the editor.
fn plain() -> (OpenCADStudio, Handle) {
    let (mut app, h) = host("ab", &[]);
    with_job_no(&mut app);
    (app, h)
}

#[test]
fn find_in_the_editor_opens_the_field_dialog_for_it() {
    use crate::ui::window::field_dialog::FieldTarget;
    let (mut app, _) = plain();
    let _ = app.run_action("FIND");
    assert_eq!(
        app.field_dialogs.field_dialog.as_ref().map(|s| s.target),
        Some(FieldTarget::EditorInsert)
    );
    assert!(app.mtext_editor.is_some(), "the editor stays open");
}

#[test]
fn find_outside_the_editor_does_not_open_the_field_dialog() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.run_action("FIND");
    assert!(app.field_dialogs.field_dialog.is_none());
}

#[test]
fn a_field_inserted_at_the_caret_is_saved_between_the_texts() {
    let (mut app, h) = plain();
    caret(&mut app, 1);
    insert_job_no(&mut app);
    assert_eq!(raw(&app), "a42-7b");
    assert!(app.mtext_commit());
    assert_eq!(value(&app, h), "a42-7b");
    assert_eq!(container(&app, h).1, r"a%<\_FldIdx 0>%b");
    let span = 1..5;
    assert_eq!(
        document::fields::field_spans(&app.tabs[1].scene.session.document, h, "a42-7b"),
        Some(vec![span])
    );
}

#[test]
fn an_inserted_field_keeps_the_existing_ones_and_leaves_no_orphan() {
    let (mut app, h) = host(r"a %<\_FldIdx 0>% b", &["12"]);
    with_job_no(&mut app);
    let end = doc_to_cells(&ed(&app).doc).len();
    caret(&mut app, end);
    insert_job_no(&mut app);
    assert_eq!(raw(&app), "a 12 b42-7");
    assert!(app.mtext_commit());
    let doc = &app.tabs[1].scene.session.document;
    assert_eq!(container(&app, h).1, r"a %<\_FldIdx 0>% b%<\_FldIdx 1>%");
    assert_eq!(
        document::fields::field_spans(doc, h, &value(&app, h)),
        Some(vec![2..4, 6..10])
    );
    let fields = doc
        .objects
        .values()
        .filter(|o| matches!(o, ObjectType::Field(_)))
        .count();
    assert_eq!(fields, 3, "the container and its two fields");
}

#[test]
fn a_cancelled_insert_changes_nothing() {
    let count = |app: &OpenCADStudio| {
        app.tabs[1]
            .scene
            .session.document
            .objects
            .values()
            .filter(|o| matches!(o, ObjectType::Field(_)))
            .count()
    };
    let (mut app, h) = plain();
    let before = count(&app);
    caret(&mut app, 1);
    insert_job_no(&mut app);
    app.mtext_cancel();
    assert_eq!(value(&app, h), "ab");
    assert_eq!(count(&app), before);
}

/// An MTEXT that is one field, the area of a 2×2 square shown as "4.0",
/// not yet open in the editor.
fn area_text() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    let doc = &mut app.tabs[1].scene.session.document;
    let mut square = document::entities::LwPolyline::new();
    for (x, y) in [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)] {
        square.add_point(document::types::Vector2::new(x, y));
    }
    square.is_closed = true;
    let square = doc.add_entity(EntityType::LwPolyline(square)).unwrap();
    let h = doc
        .add_entity(EntityType::MText(Box::new(MText::new())))
        .unwrap();
    crate::entities::field::set_text_field(
        doc,
        h,
        Some((
            "\\AcObjProp Object(%<\\_ObjIdx 0>%).Area \\f \"%lu2%pr1\"".to_string(),
            vec![square],
        )),
        "4.0",
    );
    (app, h)
}

#[test]
fn editing_a_text_that_is_one_field_opens_the_editor_on_it() {
    let (mut app, h) = area_text();
    let _ = app.begin_text_edit(h);
    assert!(app.field_dialogs.field_dialog.is_none(), "not the Field dialog");
    assert_eq!(raw(&app), "4.0");
    assert_eq!(ed(&app).field_host.as_ref().unwrap().spans, vec![0..3]);
    // Text typed after the field is kept with it.
    caret(&mut app, 3);
    app.mtext_type(" m²");
    assert!(app.mtext_commit());
    assert_eq!(value(&app, h), "4.0 m²");
    assert_eq!(container(&app, h).1, r"%<\_FldIdx 0>% m²");
}

#[test]
fn a_double_click_on_a_field_in_the_editor_opens_its_field_dialog() {
    use crate::ui::window::field_dialog::{FieldDialogMsg, FieldTarget};
    let (mut app, h) = area_text();
    let _ = app.begin_text_edit(h);
    caret(&mut app, 3);
    app.mtext_type(" m²");
    app.mtext_select_word(1);
    assert_eq!(ed(&app).sel, Some((0, 3)), "the whole field is selected");
    let state = app.field_dialogs.field_dialog.as_ref().expect("the Field dialog opens");
    assert_eq!(state.target, FieldTarget::EditorInsert);
    assert_eq!((state.name, state.object_prop), ("Object", Some("Area")));
    assert_eq!((state.formula_format, state.formula_precision), (2, 2));
    // OK puts the changed field in place of the old one.
    let _ = app.on_field_dialog(FieldDialogMsg::FormulaPrecision(4));
    let _ = app.on_field_dialog(FieldDialogMsg::Ok);
    assert!(app.field_dialogs.field_dialog.is_none());
    assert_eq!(raw(&app), "4.000 m²");
    assert!(app.mtext_commit());
    assert_eq!(value(&app, h), "4.000 m²");
    assert_eq!(container(&app, h).1, r"%<\_FldIdx 0>% m²");
    let doc = &app.tabs[1].scene.session.document;
    let codes: Vec<_> = doc
        .fields
        .values()
        .filter(|f| f.evaluator != "_text")
        .map(|f| f.code.clone())
        .collect();
    assert_eq!(codes.len(), 1, "one field, no orphan: {codes:?}");
    assert!(codes[0].ends_with("\\f \"%lu2%pr3\""), "{codes:?}");
}

#[test]
fn a_cancelled_field_dialog_from_the_editor_keeps_the_field() {
    let (mut app, h) = area_text();
    let _ = app.begin_text_edit(h);
    app.mtext_select_word(1);
    assert!(app.field_dialogs.field_dialog.is_some());
    let _ = app.update(Message::CloseModal);
    assert!(app.field_dialogs.field_dialog.is_none());
    assert_eq!(raw(&app), "4.0");
    assert_eq!(ed(&app).field_host.as_ref().unwrap().spans, vec![0..3]);
}

#[test]
fn a_double_click_beside_a_field_selects_a_word() {
    let (mut app, _) = host(r"abc %<\_FldIdx 0>%", &["12"]);
    app.mtext_select_word(1);
    assert!(app.field_dialogs.field_dialog.is_none());
    assert_eq!(ed(&app).sel, Some((0, 3)));
}

#[test]
fn a_field_just_inserted_can_be_deleted_whole() {
    let (mut app, h) = plain();
    caret(&mut app, 1);
    insert_job_no(&mut app);
    app.mtext_backspace();
    assert_eq!(raw(&app), "ab");
    assert!(app.mtext_commit());
    assert_eq!(value(&app, h), "ab");
    let fields = app.tabs[1]
        .scene
        .session.document
        .objects
        .values()
        .filter(|o| matches!(o, ObjectType::Field(_)))
        .count();
    assert_eq!(fields, 1, "only the container is left");
}

/// A selected MTEXT opened in the in-place editor shows the editor's frame
/// and ruler only: its own grips (the corner square, the width arrow) go
/// while it is edited and come back when the editor closes.
#[test]
fn an_mtext_open_in_the_editor_hides_its_own_grips() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    let mut text = MText::new();
    text.value = "asdas".into();
    text.height = 2.5;
    text.rectangle_width = 10.0;
    let h = app.tabs[1]
        .scene
        .session.document
        .add_entity(EntityType::MText(Box::new(text)))
        .unwrap();
    app.tabs[1].scene.select_entity(h, true);
    app.refresh_selected_grips();
    assert!(
        app.tabs[1].selected_grip_handles.contains(&h),
        "a picked MTEXT shows its grips"
    );
    let _ = app.begin_text_edit(h);
    assert!(app.mtext_editor.is_some());
    assert!(
        !app.tabs[1].selected_grip_handles.contains(&h),
        "no MTEXT grips under the editor"
    );
    app.mtext_cancel();
    assert!(
        app.tabs[1].selected_grip_handles.contains(&h),
        "the grips come back after the editor closes"
    );
}
