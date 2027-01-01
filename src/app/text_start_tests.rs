//! A justified text keeps the start of its baseline beside the point that
//! places it, and other programs draw it from that start. Whatever way it is
//! edited here, the start goes along (`entities::text_start`).

use super::{Message, OpenCADStudio};
use crate::entities::text::text_run_placement_at_scale;
use crate::ui::messages::TextInlineMsg;
use crate::ui::properties::PropMsg;
use crate::ui::window::find_replace::{FindAnswer, FindMsg};
use document::entities::{
    AttributeDefinition, HorizontalAlignment, Insert, Line, Text, TextHorizontalAlignment,
};
use document::types::Vector3;
use document::{EntityType, Handle};
use serde_json::{json, Value};

const AT: Vector3 = Vector3 {
    x: 100.0,
    y: 50.0,
    z: 0.0,
};

fn new_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn document(app: &mut OpenCADStudio) -> &mut document::Document {
    let i = app.active_tab;
    &mut app.tabs[i].scene.session.document
}

/// Where the letters of `text` start, `text` being centred on its point.
fn start_of(text: &Text, document: &document::Document) -> [f64; 2] {
    text_run_placement_at_scale(text, document, 1.0).origin
}

/// `AB` centred on `AT` and starting where its letters do, as a file has it.
fn drawing_with_a_text() -> (OpenCADStudio, Handle) {
    let mut app = new_drawing();
    let mut text = Text::with_value("AB", AT).with_height(10.0);
    text.horizontal_alignment = TextHorizontalAlignment::Center;
    text.alignment_point = Some(AT);
    let i = app.active_tab;
    let [x, y] = start_of(&text, document(&mut app));
    text.insertion_point = Vector3::new(x, y, 0.0);
    let handle = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(text)));
    app.finish_pending_history(i);
    (app, handle)
}

fn text(app: &mut OpenCADStudio, handle: Handle) -> Text {
    match document(app).get_entity(handle) {
        Some(EntityType::Text(t)) => t.as_ref().clone(),
        other => panic!("expected the text, got {other:?}"),
    }
}

/// The text shows `value` and its start stands where the letters of it do.
fn assert_starts_with_its_letters(app: &mut OpenCADStudio, handle: Handle, way: &str) {
    let text = text(app, handle);
    let [x, y] = start_of(&text, document(app));
    let start = text.insertion_point;
    assert!(
        (start.x - x).hypot(start.y - y) < 1e-3,
        "{way}: {:?} centred on {:?} starts at {start:?}, not at {x}, {y}",
        text.value,
        text.alignment_point,
    );
}

fn request(app: &mut OpenCADStudio, mut request: Value) -> Value {
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    request["protocol"] = json!(1);
    request["request_id"] = json!(format!("r{}", state["revision"]));
    request["document_id"] = state["document_id"].clone();
    let answer = app.automation_op(&request.to_string());
    assert_eq!(answer["ok"], true, "{request}: {answer}");
    answer
}

fn file(folder: &tempfile::TempDir, name: &str) -> String {
    let path = folder.path().join(name);
    path.to_string_lossy().replace('\\', "/")
}

/// Opens or saves the drawing.
fn with_file(app: &mut OpenCADStudio, op: &str, path: &str) {
    let answer = app.automation_op(&json!({"op":op,"path":path}).to_string());
    assert_eq!(answer["ok"], true, "{op}: {answer}");
}

fn select(app: &mut OpenCADStudio, handle: Handle) {
    let handle = format!("{:X}", handle.value());
    app.automation_op(&json!({"op":"select","handles":[handle]}).to_string());
    app.refresh_properties();
}

fn type_in_properties(app: &mut OpenCADStudio, field: &'static str, value: &str) {
    let value = value.to_string();
    let _ = app.update(Message::Prop(PropMsg::GeomInput { field, value }));
    let _ = app.update(Message::Prop(PropMsg::GeomCommit(field)));
}

#[test]
fn properties_takes_the_start_along() {
    let (mut app, handle) = drawing_with_a_text();
    select(&mut app, handle);
    for (field, value) in [
        ("content", "ABCDEFGHIJKL"),
        ("height", "4"),
        ("width_factor", "0.5"),
        ("rotation", "30"),
        ("ins_x", "250"),
    ] {
        let before = text(&mut app, handle);
        type_in_properties(&mut app, field, value);
        assert_ne!(text(&mut app, handle), before, "{field} was edited");
        assert_starts_with_its_letters(&mut app, handle, field);
    }
    let mut style = document::tables::TextStyle::new("Wide");
    style.font_file = "romans.shx".to_string();
    style.handle = document(&mut app).allocate_handle();
    document(&mut app).text_styles.add(style).unwrap();
    let _ = app.update(Message::Prop(PropMsg::GeomChoiceChanged {
        field: "style",
        value: "Wide".to_string(),
    }));
    assert_eq!(text(&mut app, handle).style, "Wide");
    assert_starts_with_its_letters(&mut app, handle, "style");
}

#[test]
fn the_text_editor_takes_the_start_along() {
    let (mut app, handle) = drawing_with_a_text();
    let _ = app.begin_text_edit(handle);
    let typed = TextInlineMsg::Input("ABCDEFGHIJKL".into());
    let _ = app.update(Message::TextInline(typed));
    let _ = app.update(Message::TextInline(TextInlineMsg::Ok));
    assert_eq!(text(&mut app, handle).value, "ABCDEFGHIJKL");
    assert_starts_with_its_letters(&mut app, handle, "the editor");
}

/// The editor opens on the letters as drawn: at the displayed annotation scale.
#[test]
fn the_text_editor_opens_on_the_letters_of_the_displayed_scale() {
    use crate::entities::annotative::{create_annotation_context, ensure_scale_object};
    use document::objects::Scale;
    let (mut app, handle) = drawing_with_a_text();
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    for ratio in [1.0, 2.0] {
        let scale = Scale::new(&format!("1:{ratio}"), 1.0, ratio);
        let scale = ensure_scale_object(document(&mut app), &scale);
        assert!(create_annotation_context(document(&mut app), handle, scale));
    }
    let mut opened = |name: &str| {
        app.tabs[i].scene.set_annotation_scale_named(name).unwrap();
        let _ = app.begin_text_edit(handle);
        let editor = app.text_inline.take().unwrap();
        (editor.drawn_width_px, editor.screen_anchor.x + editor.drawn_width_px / 2.0)
    };
    let (at_1, middle_at_1) = opened("1:1");
    let (at_2, middle_at_2) = opened("1:2");
    assert!(at_1 > 0.0);
    assert!((at_2 / at_1 - 2.0).abs() < 0.01, "{at_1} {at_2}");
    // Centred text grows to both sides of its point.
    assert!((middle_at_1 - middle_at_2).abs() < 0.05 * at_1, "{middle_at_1} {middle_at_2}");
}

fn replace(app: &mut OpenCADStudio, search: &str, with: &str, how: FindMsg) {
    let _ = app.update(Message::Find(FindMsg::Search(search.into())));
    let _ = app.update(Message::Find(FindMsg::Replacement(with.into())));
    let _ = app.update(Message::Find(FindMsg::Find));
    let _ = app.update(Message::Find(how));
}

/// Every replacement of a Find and Replace window, one by one or all at once,
/// and the window is one step to undo.
#[test]
fn find_and_replace_takes_the_start_along() {
    let (mut app, handle) = drawing_with_a_text();
    let first = text(&mut app, handle);
    let _ = app.open_find_replace();
    for (search, with, how, result) in [
        ("AB", "ABCDEFGHIJKL", FindMsg::Replace, "ABCDEFGHIJKL"),
        ("GHIJKL", "", FindMsg::Replace, "ABCDEF"),
        ("CD", "WWWW", FindMsg::ReplaceAll, "ABWWWWEF"),
    ] {
        replace(&mut app, search, with, how);
        assert_eq!(text(&mut app, handle).value, result);
        assert_starts_with_its_letters(&mut app, handle, "find and replace");
    }
    app.undo_active_tab();
    assert_eq!(text(&mut app, handle), first);
}

/// What is done between two replacements is a step of its own.
#[test]
fn find_and_replace_joins_only_its_own_steps() {
    let (mut app, handle) = drawing_with_a_text();
    let first = text(&mut app, handle);
    let _ = app.open_find_replace();
    replace(&mut app, "AB", "ABCDEFGHIJKL", FindMsg::ReplaceAll);
    app.undo_active_tab();
    let i = app.active_tab;
    app.push_undo_snapshot(i, "LINE");
    let line = Line::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0);
    let line = app.tabs[i].scene.add_entity(EntityType::Line(line));
    app.finish_all_pending_history();
    replace(&mut app, "AB", "ABCD", FindMsg::ReplaceAll);
    assert_eq!(text(&mut app, handle).value, "ABCD");
    app.undo_active_tab();
    assert_eq!(text(&mut app, handle), first);
    assert!(document(&mut app).get_entity(line).is_some());
}

/// The texts of an external reference are edited in its file.
#[test]
fn a_replacement_in_a_reference_takes_the_start_along() {
    let folder = tempfile::tempdir().unwrap();
    let (detail, host) = (file(&folder, "detail.dwg"), file(&folder, "host.dwg"));
    let (mut app, handle) = drawing_with_a_text();
    with_file(&mut app, "save", &detail);
    let mut app = new_drawing();
    with_file(&mut app, "save", &host);
    let _ = app.run_command_line("-XREF");
    for input in ["ATTACH", &detail, "0,0", "1", "", ""] {
        let task = app.feed_active_cmd(input);
        app.drive_headless_task(task).unwrap();
    }
    let _ = app.open_find_replace();
    replace(&mut app, "AB", "ABCDEFGHIJKL", FindMsg::ReplaceAll);
    let _ = app.update(Message::Find(FindMsg::Answer(FindAnswer::AllXrefs)));

    let mut app = OpenCADStudio::new_for_test();
    with_file(&mut app, "open", &detail);
    assert_eq!(text(&mut app, handle).value, "ABCDEFGHIJKL");
    assert_starts_with_its_letters(&mut app, handle, "a reference");
}

#[test]
fn an_automation_request_takes_the_start_along() {
    let (mut app, handle) = drawing_with_a_text();
    request(
        &mut app,
        json!({"op":"text_replace","find":"AB","replace":"ABCDEFGHIJKL"}),
    );
    assert_eq!(text(&mut app, handle).value, "ABCDEFGHIJKL");
    assert_starts_with_its_letters(&mut app, handle, "text_replace");
    let hex = format!("{:X}", handle.value());
    request(
        &mut app,
        json!({"op":"set_properties","collection":"entities","handle":hex,
            "updates":[{"path":"/value","value":"ABCD"},{"path":"/height","value":4.0}]}),
    );
    assert_eq!(text(&mut app, handle).value, "ABCD");
    assert_starts_with_its_letters(&mut app, handle, "set_properties");
}

/// At once, for a plugin reads the drawing back before its undo step closes.
#[test]
fn a_plugin_takes_the_start_along() {
    let (mut app, handle) = drawing_with_a_text();
    let mut edited = text(&mut app, handle);
    edited.value = "ABCDEFGHIJKL".into();
    let i = app.active_tab;
    {
        let mut host = super::plugin_host::HostSession::new(&mut app, i);
        host.push_undo("EDIT");
        assert!(host.update_entity(EntityType::Text(Box::new(edited))));
    }
    assert_eq!(text(&mut app, handle).value, "ABCDEFGHIJKL");
    assert_starts_with_its_letters(&mut app, handle, "a plugin");
    let written = text(&mut app, handle);
    app.finish_all_pending_history();
    assert_eq!(text(&mut app, handle), written);
}

#[test]
fn a_text_dragged_by_its_grip_takes_the_start_along() {
    let (mut app, handle) = drawing_with_a_text();
    select(&mut app, handle);
    let hex = format!("{:X}", handle.value());
    request(
        &mut app,
        json!({"op":"grip_drag","handle":hex,"grip_id":1,"point":[300,80,0]}),
    );
    let moved = text(&mut app, handle).alignment_point.unwrap();
    assert!((moved.x - 300.0).abs() < 1e-3, "{moved:?}");
    assert_starts_with_its_letters(&mut app, handle, "a grip");
}

#[test]
fn undo_and_redo_bring_the_start_back() {
    let (mut app, handle) = drawing_with_a_text();
    let first = text(&mut app, handle);
    select(&mut app, handle);
    type_in_properties(&mut app, "content", "ABCDEFGHIJKL");
    let second = text(&mut app, handle);
    app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!(text(&mut app, handle), first);
    app.automation_op(r#"{"op":"redo"}"#);
    assert_eq!(text(&mut app, handle), second);
    assert_starts_with_its_letters(&mut app, handle, "redo");
}

/// Changing what the letters do not depend on leaves the start another program
/// gave the text, though the letters measure a little otherwise here.
#[test]
fn a_change_of_colour_keeps_the_start_of_the_file() {
    let (mut app, handle) = drawing_with_a_text();
    let Some(EntityType::Text(t)) = document(&mut app).get_entity_mut(handle) else {
        unreachable!();
    };
    t.insertion_point.x -= 0.7;
    let stored = t.insertion_point;
    select(&mut app, handle);
    let red = document::types::Color::Index(1);
    let _ = app.update(Message::Prop(PropMsg::ColorChanged(red)));
    let after = text(&mut app, handle);
    assert_eq!(after.common.color, red);
    assert_eq!(after.insertion_point, stored);
}

/// A block whose attribute `NUMBER` is centred at (5, 5).
fn drawing_with_a_block() -> OpenCADStudio {
    let mut number = AttributeDefinition::new("NUMBER".into(), "Number".into(), "1".into());
    number.horizontal_alignment = HorizontalAlignment::Center;
    number.height = 2.0;
    number.alignment_point = Vector3::new(5.0, 5.0, 0.0);
    number.insertion_point = start_of_the_tag(&number, document(&mut new_drawing()));
    drawing_with_a_block_of(number)
}

/// Where the tag of `definition` starts, centred on its point in the fonts of
/// `document`.
fn start_of_the_tag(definition: &AttributeDefinition, document: &document::Document) -> Vector3 {
    let at = definition.alignment_point;
    let mut tag = Text::with_value(definition.tag.clone(), at).with_height(definition.height);
    tag.horizontal_alignment = TextHorizontalAlignment::Center;
    tag.alignment_point = Some(at);
    tag.style = definition.text_style.clone();
    let [x, y] = start_of(&tag, document);
    Vector3::new(x, y, at.z)
}

fn drawing_with_a_block_of(number: AttributeDefinition) -> OpenCADStudio {
    let mut app = new_drawing();
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "BUBBLE",
        Vector3::ZERO,
        vec![EntityType::AttributeDefinition(Box::new(number))],
    );
    app
}

fn reference(app: &mut OpenCADStudio) -> Insert {
    let reference = document(app).entities().find_map(|entity| match entity {
        EntityType::Insert(insert) => Some(insert.clone()),
        _ => None,
    });
    *reference.expect("the reference")
}

fn assert_attributes_start_with_their_letters(app: &mut OpenCADStudio, values: &[&str], way: &str) {
    let document = &*document(app);
    let references: Vec<&Insert> = document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Insert(insert) => Some(insert.as_ref()),
            _ => None,
        })
        .collect();
    let shown: Vec<&str> = references
        .iter()
        .flat_map(|r| &r.attributes)
        .map(|a| a.value.as_str())
        .collect();
    assert_eq!(shown, values, "{way}");
    for a in references.iter().flat_map(|r| &r.attributes) {
        let mut line = Text::with_value(a.value.clone(), a.alignment_point).with_height(a.height);
        line.alignment_point = Some(a.alignment_point);
        line.horizontal_alignment = TextHorizontalAlignment::Center;
        line.style = a.text_style.clone();
        line.rotation = a.rotation;
        let [x, y] = start_of(&line, document);
        let start = a.insertion_point;
        assert!(
            (start.x - x).hypot(start.y - y) < 1e-3,
            "{way}: {:?} centred on {:?} starts at {start:?}, not at {x}, {y}",
            a.value,
            a.alignment_point,
        );
    }
}

#[test]
fn a_new_reference_starts_its_attributes_with_their_letters() {
    let mut app = drawing_with_a_block();
    let r = app.automation_op(r#"{"op":"run","cmd":"-INSERT BUBBLE 10,10 1 1 0 ABCDEFGHIJKL"}"#);
    assert_eq!(r["ok"], true, "{r}");
    assert_attributes_start_with_their_letters(&mut app, &["ABCDEFGHIJKL"], "INSERT");
    request(
        &mut app,
        json!({"op":"entities_create","entities":[{"type":"Insert","block":"BUBBLE",
            "position":[50,0,0],"scale":2.0,"rotation_deg":30.0,
            "attributes":{"NUMBER":"Z"}}]}),
    );
    assert_attributes_start_with_their_letters(&mut app, &["ABCDEFGHIJKL", "Z"], "entities_create");
}

#[test]
fn an_edited_attribute_takes_its_start_along() {
    let mut app = drawing_with_a_block();
    let r = app.automation_op(r#"{"op":"run","cmd":"-INSERT BUBBLE 10,10 1 1 0 1"}"#);
    assert_eq!(r["ok"], true, "{r}");
    let handle = reference(&mut app).common.handle;

    // Before the window closes its undo step too: the drawing can be saved.
    app.open_attribute_editor(handle);
    app.attribute_editor.attr_editor_rows[0].value = "ABCDEFGHIJKL".into();
    assert!(app.attr_editor_apply());
    assert_attributes_start_with_their_letters(&mut app, &["ABCDEFGHIJKL"], "Apply");
    app.attr_editor_end(true);
    app.finish_all_pending_history();
    assert_attributes_start_with_their_letters(&mut app, &["ABCDEFGHIJKL"], "the attribute editor");

    select(&mut app, handle);
    let i = app.active_tab;
    let key = crate::ui::properties::attr_edit_key("NUMBER", 0);
    app.tabs[i].properties.edit_buf.insert(key, "ABC".into());
    let _ = app.on_prop_attr_commit("NUMBER".into(), 0);
    app.finish_all_pending_history();
    assert_attributes_start_with_their_letters(&mut app, &["ABC"], "Properties");

    request(
        &mut app,
        json!({"op":"text_replace","find":"ABC","replace":"ABCDEFGH"}),
    );
    assert_attributes_start_with_their_letters(&mut app, &["ABCDEFGH"], "text_replace");
}

/// Left goes by the start and has no alignment point. Justified in its editor,
/// the attribute is placed by the point it started at, not by the origin.
#[test]
fn an_attribute_justified_in_its_editor_stays_at_its_point() {
    let mut number = AttributeDefinition::new("NUMBER".into(), "Number".into(), "1".into());
    number.height = 2.0;
    number.insertion_point = Vector3::new(5.0, 5.0, 0.0);
    let mut app = drawing_with_a_block_of(number);
    let r = app.automation_op(r#"{"op":"run","cmd":"-INSERT BUBBLE 10,10 1 1 0 ABCD"}"#);
    assert_eq!(r["ok"], true, "{r}");
    let handle = reference(&mut app).common.handle;
    app.open_attribute_editor(handle);
    app.attribute_editor.attr_editor_rows[0].h_align = HorizontalAlignment::Center;
    assert!(app.attr_editor_apply());
    app.attr_editor_end(true);
    app.finish_all_pending_history();
    let point = reference(&mut app).attributes[0].alignment_point;
    assert_eq!(point, Vector3::new(15.0, 15.0, 0.0));
    assert_attributes_start_with_their_letters(&mut app, &["ABCD"], "justified in the editor");
}

/// The definition gets a longer tag, a larger text and another place; ATTSYNC
/// gives every reference what follows from that.
#[test]
fn attsync_starts_the_attributes_with_their_letters() {
    let mut app = drawing_with_a_block();
    let r = app.automation_op(r#"{"op":"run","cmd":"-INSERT BUBBLE 10,10 1 1 0 ABCDEFGHIJKL"}"#);
    assert_eq!(r["ok"], true, "{r}");
    let document = document(&mut app);
    let mut definition = document
        .entities_in_block("BUBBLE")
        .find_map(|entity| match entity {
            EntityType::AttributeDefinition(definition) => Some(definition.clone()),
            _ => None,
        })
        .expect("the definition");
    definition.height = 3.0;
    definition.alignment_point = Vector3::new(8.0, 9.0, 0.0);
    definition.insertion_point = start_of_the_tag(&definition, document);
    let handle = definition.common.handle;
    *document.get_entity_mut(handle).unwrap() = EntityType::AttributeDefinition(definition);
    let i = app.active_tab;
    let changed = app.attsync_block_collect(i, "BUBBLE", true);
    assert_eq!(changed.len(), 1);
    app.finish_all_pending_history();
    assert_attributes_start_with_their_letters(&mut app, &["ABCDEFGHIJKL"], "ATTSYNC");
}

/// The whole way: a drawing of another program opened, its text edited, saved
/// and read again.
#[test]
fn an_edited_text_is_saved_with_its_start() {
    let folder = tempfile::tempdir().unwrap();
    let (mut app, _) = drawing_with_a_text();
    let (first, second) = (file(&folder, "first.dwg"), file(&folder, "second.dwg"));
    with_file(&mut app, "save", &first);
    drop(app);

    let mut app = OpenCADStudio::new_for_test();
    with_file(&mut app, "open", &first);
    let handle = document(&mut app)
        .entities()
        .find(|entity| matches!(entity, EntityType::Text(_)))
        .map(|entity| entity.common().handle)
        .expect("the text of the file");
    select(&mut app, handle);
    type_in_properties(&mut app, "content", "ABCDEFGHIJKL");
    with_file(&mut app, "save", &second);
    drop(app);

    let mut app = OpenCADStudio::new_for_test();
    with_file(&mut app, "open", &second);
    assert_eq!(text(&mut app, handle).value, "ABCDEFGHIJKL");
    assert_starts_with_its_letters(&mut app, handle, "saved and opened");
}
