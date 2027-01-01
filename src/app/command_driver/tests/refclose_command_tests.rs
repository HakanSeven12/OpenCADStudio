use super::super::*;
use crate::command::StepInput;
use document::entities::{Insert, Line};
use document::types::Vector3;
use document::EntityType;

#[test]
fn refclose_prompt_saves_an_in_place_reference_edit() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "PANEL",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        ))],
    );
    let reference = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new("PANEL", Vector3::ZERO))))
        .unwrap();
    app.tabs[i].dirty = false;
    app.tabs[i].scene.select_entity(reference, true);

    let _ = app.run_command_line("-REFEDIT");
    let command = app.tabs[i]
        .active_cmd
        .as_ref()
        .expect("-REFEDIT asks about the nesting level");
    assert!(command.prompt().contains("Select nesting level"), "{}", command.prompt());
    let _ = app.feed_command(StepInput::Text("O".into()));
    let _ = app.feed_command(StepInput::Enter);
    let _ = app.feed_command(StepInput::Enter);
    assert!(
        app.tabs[i].refedit_session.is_some(),
        "REFEDIT checked out the preselected reference"
    );
    let before = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PANEL")
        .unwrap()
        .entity_handles
        .len();

    let result = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 3,0 2"}"#);
    assert_eq!(result["ok"], true, "{result}");
    app.finish_pending_history(i);

    let _ = app.run_command_line("REFCLOSE");
    assert_eq!(
        app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("REFCLOSE asks what to do with the changes")
            .prompt(),
        "Enter option [Save/Discard reference changes] <Save>:"
    );
    let _ = app.feed_command(StepInput::Enter);

    assert!(app.tabs[i].refedit_session.is_none(), "the session closed");
    let after = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PANEL")
        .unwrap()
        .entity_handles
        .len();
    assert_eq!(after, before + 1, "the drawn circle was saved to the definition");
}

/// #5389: a COPY of a working-set object goes into the definition on
/// save and leaves no standalone copy behind in the host space.
#[test]
fn refclose_moves_a_copied_working_object_into_the_definition() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "PANEL",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        ))],
    );
    let reference = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new("PANEL", Vector3::ZERO))))
        .unwrap();
    app.tabs[i].scene.select_entity(reference, true);
    let _ = app.run_command_line("-REFEDIT");
    let _ = app.feed_command(StepInput::Text("O".into()));
    let _ = app.feed_command(StepInput::Enter);
    let _ = app.feed_command(StepInput::Enter);
    let working = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles.clone();
    assert_eq!(working.len(), 1);

    app.tabs[i].scene.select_entity(working[0], true);
    let result = app.automation_op(r#"{"op":"run","cmd":"COPY 0,0 20,0"}"#);
    assert_eq!(result["ok"], true, "{result}");
    app.finish_pending_history(i);
    let copy = app.tabs[i]
        .scene
        .session.document
        .entities()
        .map(|e| e.common().handle)
        .max_by_key(|h| h.value())
        .unwrap();
    assert_ne!(copy, working[0]);
    assert!(
        !app.tabs[i].scene.is_layer_locked(copy),
        "the copy is in the working set, so it can be edited"
    );
    let _ = app.run_command_line("REFCLOSE");
    let _ = app.feed_command(StepInput::Enter);

    assert!(app.tabs[i].refedit_session.is_none(), "the session closed");
    let document = &app.tabs[i].scene.session.document;
    let in_block = document.block_records.get("PANEL").unwrap().entity_handles.len();
    assert_eq!(in_block, 2, "the copy was saved to the definition");
    let model: Vec<_> = document
        .model_space_entities()
        .map(|e| crate::entities::traits::entity_type_name(e).to_string())
        .collect();
    assert_eq!(model, ["Insert"], "nothing but the reference stays in model space");
}

#[test]
fn refclose_brings_a_new_annotative_objects_scales_into_the_definition() {
    // An annotative object drawn during REFEDIT keeps each scale's copy
    // in world space; REFCLOSE must bring them into the definition with
    // the object, or that scale draws it far from the block (#5414).
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "PANEL",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        ))],
    );
    let reference = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new(
            "PANEL",
            Vector3::new(1000.0, 500.0, 0.0),
        ))))
        .unwrap();
    app.tabs[i].scene.select_entity(reference, true);
    let _ = app.run_command_line("-REFEDIT");
    let _ = app.feed_command(StepInput::Text("O".into()));
    let _ = app.feed_command(StepInput::Enter);
    let _ = app.feed_command(StepInput::Enter);
    assert!(app.tabs[i].refedit_session.is_some());

    let scales: Vec<_> = ["1:1", "1:2"]
        .iter()
        .map(|name| app.tabs[i].scene.scale_handle_ensuring(name).unwrap())
        .collect();
    let document = &mut app.tabs[i].scene.session.document;
    let text = document
        .add_entity(EntityType::Text(Box::new(document::entities::Text::with_value(
            "A",
            Vector3::new(1005.0, 500.0, 0.0),
        ))))
        .unwrap();
    for scale in &scales {
        assert!(crate::scene::annotative::create_annotation_context(document, text, *scale));
    }
    crate::scene::annotative::set_entity_annotative(document, text, true);

    let _ = app.run_command_line("REFCLOSE");
    let _ = app.feed_command(StepInput::Enter);
    assert!(app.tabs[i].refedit_session.is_none(), "the session closed");

    let document = &app.tabs[i].scene.session.document;
    let saved = document
        .block_records
        .get("PANEL")
        .unwrap()
        .entity_handles
        .iter()
        .filter_map(|h| document.get_entity(*h))
        .find(|e| matches!(e, EntityType::Text(_)))
        .expect("the text was saved to the definition");
    for scale in scales {
        let shown =
            crate::scene::annotative::entity_for_annotation_context(document, saved, Some(scale));
        let EntityType::Text(shown) = shown.as_ref() else {
            panic!("a text stays a text");
        };
        let at = shown.insertion_point;
        assert!(
            (at.x - 5.0).abs() < 1e-6 && at.y.abs() < 1e-6,
            "scale {scale:?} draws the text at {at:?}, not at the block's 5,0"
        );
    }
}
