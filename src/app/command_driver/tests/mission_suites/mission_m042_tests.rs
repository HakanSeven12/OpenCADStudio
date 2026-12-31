use super::super::super::*;
use super::all_output;
use document::entities::Text;
use document::types::Vector3;

fn add_text(app: &mut OpenCADStudio) -> document::Handle {
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_entity(document::EntityType::Text(Box::new(Text::with_value(
            "OLD",
            Vector3::ZERO,
        ))))
}

fn text_value(app: &OpenCADStudio, handle: document::Handle) -> String {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(document::EntityType::Text(text)) => text.value.clone(),
        Some(document::EntityType::MText(text)) => text.value.clone(),
        _ => panic!("text host disappeared"),
    }
}

#[test]
fn a_filename_field_is_inserted_and_follows_the_drawing_name() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.source_path = Some(r"C:\work\TITLEBLOCK.dwg".to_string());
    let text = add_text(&mut app);

    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", text.value()));

    let output = all_output(&app);
    assert!(output.contains(r"\AcVar Filename"), "{output}");
    assert_eq!(text_value(&app, text), "TITLEBLOCK.dwg", "{output}");
    let (code, _) = crate::entities::field::whole_text_field(&app.tabs[i].scene.session.document, text)
        .expect("the text must carry a field expression");
    assert!(code.contains("Filename"), "{code}");

    app.tabs[i].scene.session.document.source_path = Some(r"C:\work\PLAN.dwg".to_string());
    let (changed, _) = crate::entities::field::update_fields(
        &mut app.tabs[i].scene.session.document,
        32,
        Some(&[text]),
    );
    assert_eq!(changed, vec![text]);
    assert_eq!(text_value(&app, text), "PLAN.dwg");
}

#[test]
fn a_date_field_uses_the_requested_format() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let text = add_text(&mut app);

    let _ = app.run_command_line(&format!(r#"-FIELD {:X} DATE "yyyy/MM/dd""#, text.value()));

    let output = all_output(&app);
    assert!(output.contains("yyyy/MM/dd"), "{output}");
    let value = text_value(&app, text);
    let bytes = value.as_bytes();
    assert_eq!(bytes.len(), 10, "date value: {value}");
    assert_eq!(bytes[4], b'/');
    assert_eq!(bytes[7], b'/');
    assert!(
        value.chars().filter(char::is_ascii_digit).count() == 8,
        "{value}"
    );
}

/// #4913: an attribute of a block reference takes a field too.
#[test]
fn a_field_goes_onto_an_attribute() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.source_path = Some(r"C:\work\SHEET.dwg".to_string());
    let mut insert = document::entities::Insert::new("FRAME", document::types::Vector3::new(0.0, 0.0, 0.0));
    insert
        .attributes
        .push(document::entities::AttributeEntity::new("TITLE".into(), "old".into()));
    let insert = app.tabs[i].scene.add_entity(document::EntityType::Insert(Box::new(insert)));
    let attribute = |app: &OpenCADStudio| match app.tabs[i].scene.session.document.get_entity(insert) {
        Some(document::EntityType::Insert(ins)) => ins.attributes[0].clone(),
        _ => panic!("the insert is gone"),
    };
    let handle = attribute(&app).common.handle;

    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

    assert_eq!(attribute(&app).get_value(), "SHEET.dwg", "{}", all_output(&app));
    let (code, _) = crate::entities::field::whole_text_field(&app.tabs[i].scene.session.document, handle)
        .expect("the attribute carries the field");
    assert!(code.contains("Filename"), "{code}");
}

/// The block FRAME with one attribute definition, TITLE, in a drawing
/// named SHEET.dwg. Returns the definition.
fn tagged_block(app: &mut OpenCADStudio) -> document::Handle {
    use document::entities::AttributeDefinition;
    use document::EntityType;
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.session.document.source_path = Some(r"C:\work\SHEET.dwg".to_string());
    scene.define_block_raw(
        "FRAME",
        Vector3::ZERO,
        vec![EntityType::AttributeDefinition(Box::new(AttributeDefinition {
            insertion_point: Vector3::new(2.0, 2.0, 0.0),
            height: 1.0,
            ..AttributeDefinition::new("TITLE".into(), "Title".into(), "old".into())
        }))],
    );
    let document = &scene.session.document;
    document
        .block_records
        .get("FRAME")
        .expect("the block")
        .entity_handles
        .iter()
        .copied()
        .find(|h| {
            matches!(
                document.get_entity(*h),
                Some(EntityType::AttributeDefinition(_))
            )
        })
        .expect("the definition")
}

fn definition(
    app: &OpenCADStudio,
    handle: document::Handle,
) -> &document::entities::AttributeDefinition {
    let document = &app.tabs[app.active_tab].scene.session.document;
    match document.get_entity(handle) {
        Some(document::EntityType::AttributeDefinition(definition)) => definition,
        _ => panic!("the definition is gone"),
    }
}

fn field_code(app: &OpenCADStudio, handle: document::Handle) -> Option<String> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    crate::entities::field::whole_text_field(document, handle).map(|(code, _)| code)
}

/// The TITLE attribute of the one placed reference of FRAME.
fn placed_title(app: &OpenCADStudio) -> document::entities::AttributeEntity {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Insert(insert) if insert.block_name == "FRAME" => {
                insert.attributes.iter().find(|a| a.tag == "TITLE").cloned()
            }
            _ => None,
        })
        .expect("a placed TITLE")
}

fn place_frame(app: &mut OpenCADStudio) {
    let i = app.active_tab;
    let _ = app.run_command_line("-INSERT FRAME 0,0 1 1 0");
    for _ in 0..4 {
        if app.tabs[i].active_cmd.is_some() {
            let _ = app.feed_active_cmd("");
        }
    }
    app.finish_pending_history(i);
}

#[test]
fn a_field_goes_onto_an_attribute_definition() {
    let mut app = OpenCADStudio::new_for_test();
    let handle = tagged_block(&mut app);
    let i = app.active_tab;
    app.tabs[i].dirty = false;

    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

    assert_eq!(
        definition(&app, handle).default_value,
        "SHEET.dwg",
        "{}",
        all_output(&app)
    );
    let code = field_code(&app, handle).expect("the definition carries the field");
    assert!(code.contains("Filename"), "{code}");
    assert!(app.tabs[i].dirty);
}

#[test]
fn a_block_inserted_after_the_field_shows_its_value() {
    let mut app = OpenCADStudio::new_for_test();
    let handle = tagged_block(&mut app);
    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

    place_frame(&mut app);

    let title = placed_title(&app);
    assert_eq!(title.get_value(), "SHEET.dwg", "{}", all_output(&app));
    let document = &app.tabs[app.active_tab].scene.session.document;
    assert!(crate::entities::field::common_hosts_field(
        document,
        &title.common
    ));
}

#[test]
fn placed_references_follow_the_new_field_after_attsync() {
    let mut app = OpenCADStudio::new_for_test();
    let handle = tagged_block(&mut app);
    place_frame(&mut app);

    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));
    assert_eq!(
        placed_title(&app).get_value(),
        "old",
        "only ATTSYNC reaches it"
    );
    let _ = app.run_command_line("ATTSYNC FRAME");

    assert_eq!(
        placed_title(&app).get_value(),
        "SHEET.dwg",
        "{}",
        all_output(&app)
    );
}

#[test]
fn a_field_on_a_definition_is_undone_in_one_step() {
    let mut app = OpenCADStudio::new_for_test();
    let handle = tagged_block(&mut app);
    let i = app.active_tab;
    app.finish_pending_history(i);
    let before = app.tabs[i].history.undo_stack.len();

    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));
    app.finish_pending_history(i);
    assert_eq!(app.tabs[i].history.undo_stack.len(), before + 1);
    app.undo_steps(1);

    assert_eq!(definition(&app, handle).default_value, "old");
    assert_eq!(field_code(&app, handle), None);
}

#[test]
fn a_definition_on_a_locked_layer_takes_no_field() {
    let mut app = OpenCADStudio::new_for_test();
    let handle = tagged_block(&mut app);
    let i = app.active_tab;
    app.finish_pending_history(i);
    let layer = definition(&app, handle).common.layer.clone();
    app.tabs[i]
        .scene
        .session
        .document
        .layers
        .get_mut(&layer)
        .expect("the layer of the definition")
        .flags
        .locked = true;
    let before = app.tabs[i].history.undo_stack.len();

    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));
    app.finish_pending_history(i);

    assert_eq!(definition(&app, handle).default_value, "old");
    assert_eq!(field_code(&app, handle), None);
    assert_eq!(app.tabs[i].history.undo_stack.len(), before);
    let output = all_output(&app);
    assert!(output.contains("locked layer"), "{output}");
}

#[test]
fn a_multiline_definition_shows_the_field_in_both_texts() {
    let mut app = OpenCADStudio::new_for_test();
    let handle = tagged_block(&mut app);
    let i = app.active_tab;
    if let Some(document::EntityType::AttributeDefinition(definition)) =
        app.tabs[i].scene.session.document.get_entity_mut(handle)
    {
        let mut text = document::entities::MText::new();
        text.value = "old".into();
        definition.is_multiline = true;
        definition.embedded_mtext = Some(Box::new(text));
    }

    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

    let definition = definition(&app, handle);
    assert_eq!(
        definition.default_value,
        "SHEET.dwg",
        "{}",
        all_output(&app)
    );
    let text = definition.embedded_mtext.as_ref().expect("still multiline");
    assert_eq!(text.value, "SHEET.dwg");
}

#[test]
fn the_field_of_a_definition_can_be_read_back() {
    let mut app = OpenCADStudio::new_for_test();
    let handle = tagged_block(&mut app);
    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

    let _ = app.run_command_line(&format!("-FIELD {:X}", handle.value()));

    let output = all_output(&app);
    let shown = output.matches(r"Field: %<\AcVar Filename").count();
    assert_eq!(shown, 2, "once set, once read: {output}");
}

#[test]
fn a_field_code_with_its_brackets_still_updates() {
    let mut app = OpenCADStudio::new_for_test();
    let handle = tagged_block(&mut app);
    let i = app.active_tab;

    let _ = app.run_command_line(&format!(
        r#"-FIELD {:X} CODE "%<\AcVar Filename>%""#,
        handle.value()
    ));

    assert_eq!(
        field_code(&app, handle).as_deref(),
        Some(r"\AcVar Filename")
    );
    let document = &mut app.tabs[i].scene.session.document;
    document.source_path = Some(r"C:\work\RENAMED.dwg".to_string());
    crate::entities::field::update_fields(document, 2, None);
    let value = &definition(&app, handle).default_value;
    assert!(value.contains("RENAMED"), "{value}");
}

#[test]
fn a_line_still_takes_no_field() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line =
        document::entities::Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    let line = document::EntityType::Line(line);
    let line = app.tabs[i].scene.add_entity(line);

    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", line.value()));

    let output = all_output(&app);
    assert!(
        output.contains("must name a Text, MText or attribute object"),
        "{output}"
    );
}

#[test]
fn the_expression_can_be_read_back_without_changing_it() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let text = add_text(&mut app);
    let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", text.value()));
    let before = text_value(&app, text);

    let _ = app.run_command_line(&format!("-FIELD {:X}", text.value()));

    let output = all_output(&app);
    assert!(output.contains("Field: %<"), "{output}");
    assert!(output.contains(r"\AcVar Filename"), "{output}");
    assert_eq!(text_value(&app, text), before);
}
