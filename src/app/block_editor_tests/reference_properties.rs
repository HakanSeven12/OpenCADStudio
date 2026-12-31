//! Property rows of block parameters and of the references that use them.

use super::*;

#[test]
fn block_parameter_metadata_properties_history_save_and_discard() {
    use crate::scene::block_authoring::metadata::{self, Field};
    use crate::scene::block_distance_parameter::{self as distance, Kind};
    use crate::scene::model::object::PropValue;
    for kind in [Kind::XY, Kind::Polar] {
        let (mut app, reference) = fixture();
        begin(&mut app, reference);
        let i = app.active_tab;
        let def = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let handle = distance::create(
            &mut app.tabs[i].scene.session.document,
            def,
            kind,
            Vector3::ZERO,
            Vector3::new(2., 3., 0.),
            Vector3::UNIT_Y,
        )
        .unwrap();
        app.tabs[i].selected_authoring = Some(handle);
        app.refresh_properties();
        let original = app.tabs[i].scene.session.document.clone();
        let fields = app.tabs[i]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .filter(|prop| metadata::Field::from_key(prop.field).is_some())
            .collect::<Vec<_>>();
        assert_eq!(fields.len(), 4);
        assert!(fields
            .iter()
            .all(|prop| matches!(prop.value, PropValue::PlainText(_))));
        let primary = metadata::read(&original, def, handle).unwrap().text[0]
            .value
            .to_owned();
        assert_eq!(fields[0].value, PropValue::PlainText(primary.clone()));
        let depth = app.tabs[i].history.undo_stack.len();
        for (field, value) in [
            ("authoring_name", primary.as_str()),
            ("authoring_name", " "),
            ("authoring_secondary_name", primary.as_str()),
        ] {
            let _ = app.update(Message::Prop(PropMsg::GeomInput {
                field,
                value: value.into(),
            }));
            let _ = app.update(Message::Prop(PropMsg::GeomCommit(field)));
            assert_eq!(app.tabs[i].scene.session.document, original);
            assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
        }
        for (field, value) in [
            ("authoring_name", "Travel"),
            ("authoring_secondary_name", "Secondary travel"),
            ("authoring_description", "  1 + 2 / literal text  "),
            ("authoring_secondary_description", "Second description"),
        ] {
            let _ = app.update(Message::Prop(PropMsg::GeomInput {
                field,
                value: value.into(),
            }));
            let _ = app.update(Message::Prop(PropMsg::GeomCommit(field)));
            assert_eq!(
                metadata::read(&app.tabs[i].scene.session.document, def, handle)
                    .unwrap()
                    .text
                    .into_iter()
                    .find(|text| text.field.key() == field)
                    .unwrap()
                    .value,
                value
            );
        }
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 4);
        let saved = app.tabs[i].scene.session.document.clone();
        app.undo_steps(4);
        assert_eq!(app.tabs[i].scene.session.document, original);
        app.redo_steps(4);
        assert_eq!(app.tabs[i].scene.session.document, saved);
        let _ = app.dispatch_command("BSAVE");
        app.tabs[i].selected_authoring = Some(handle);
        let _ = app.update(Message::Prop(PropMsg::GeomInput {
            field: "authoring_description",
            value: "".into(),
        }));
        let _ = app.update(Message::Prop(PropMsg::GeomCommit("authoring_description")));
        assert_eq!(
            metadata::read(&app.tabs[i].scene.session.document, def, handle)
                .unwrap()
                .text
                .into_iter()
                .find(|text| text.field == Field::Description)
                .unwrap()
                .value,
            ""
        );
        let _ = app.dispatch_command("BEDIT_DISCARD");
        begin(&mut app, reference);
        assert_eq!(
            metadata::read(&app.tabs[i].scene.session.document, def, handle)
                .unwrap()
                .text
                .into_iter()
                .find(|text| text.field == Field::Description)
                .unwrap()
                .value,
            "  1 + 2 / literal text  "
        );
    }
}

#[test]
fn block_visibility_metadata_flag_hides_property_preserving_native_grips_and_states() {
    use crate::scene::{block_authoring::metadata, block_grips, block_visibility};
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    let i = app.active_tab;
    let def = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let handle =
        block_visibility::create(&mut app.tabs[i].scene.session.document, def, Vector3::ZERO).unwrap();
    metadata::set_text(
        &mut app.tabs[i].scene.session.document,
        def,
        handle,
        metadata::Field::Name,
        "Display choice",
    )
    .unwrap();
    app.tabs[i].selected_authoring = Some(handle);
    app.refresh_properties();
    assert!(app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .any(|prop| prop.field == "authoring_show_properties"));
    assert_eq!(
        OpenCADStudio::visibility_property(&app.tabs[i].scene.session.document, reference)
            .unwrap()
            .label,
        "Display choice"
    );
    let before = app.tabs[i].scene.session.document.clone();
    let grips = block_grips::config::locations(&before, def, handle)
        .unwrap()
        .into_iter()
        .map(|g| (g.role, g.handle, g.point, g.key_point, g.direction))
        .collect::<Vec<_>>();
    let states = block_visibility::parameter(&before, def)
        .unwrap()
        .states
        .clone();
    let depth = app.tabs[i].history.undo_stack.len();
    let _ = app.update(Message::Prop(PropMsg::BoolToggle("authoring_show_properties")));
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
    assert!(OpenCADStudio::visibility_property(&app.tabs[i].scene.session.document, reference).is_none());
    assert_eq!(
        block_grips::config::locations(&app.tabs[i].scene.session.document, def, handle)
            .unwrap()
            .into_iter()
            .map(|g| (g.role, g.handle, g.point, g.key_point, g.direction))
            .collect::<Vec<_>>(),
        grips
    );
    assert_eq!(
        block_visibility::parameter(&app.tabs[i].scene.session.document, def)
            .unwrap()
            .states,
        states
    );
    app.undo_steps(1);
    assert_eq!(app.tabs[i].scene.session.document, before);
    assert!(OpenCADStudio::visibility_property(&app.tabs[i].scene.session.document, reference).is_some());
    app.redo_steps(1);
    assert!(OpenCADStudio::visibility_property(&app.tabs[i].scene.session.document, reference).is_none());
}

#[test]
fn block_reference_numeric_properties_history_scratch_expression_and_stale_guards() {
    use crate::scene::model::object::{BlockParameterComponent as Component, PropValue};
    use crate::scene::{
        block_actions as actions, block_distance_parameter as distance, block_grips,
    };
    use crate::ui::properties::FieldKey;
    for testing in [false, true] {
        let (mut app, reference) = fixture();
        begin(&mut app, reference);
        let source = app.active_tab;
        let def = app.tabs[source]
            .active_block_edit_session()
            .unwrap()
            .br_handle;
        let parameter = distance::create(
            &mut app.tabs[source].scene.session.document,
            def,
            distance::Kind::Linear,
            Vector3::ZERO,
            Vector3::new(10., 0., 0.),
            Vector3::UNIT_Y,
        )
        .unwrap();
        let target = members(&app)[0];
        actions::create(
            &mut app.tabs[source].scene.session.document,
            def,
            actions::Kind::Move,
            parameter,
            &[target],
            glam::DVec3::ZERO,
        )
        .unwrap();
        block_grips::config::set(
            &mut app.tabs[source].scene.session.document,
            def,
            parameter,
            Some(0),
        )
        .unwrap();
        if testing {
            let _ = app.open_block_test(source);
        } else {
            let _ = app.dispatch_command("BSAVE");
            let _ = app.dispatch_command("BCLOSE");
        }
        let source_before = app.tabs[source].scene.session.document.clone();
        let i = app.active_tab;
        let insert = app.tabs[i]
            .block_test
            .as_ref()
            .map_or(reference, |test| test.insert);
        app.tabs[i].scene.select_entity(insert, true);
        app.tabs[i].selected_handle = Some(insert);
        app.refresh_properties();
        let field = app.tabs[i]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find_map(|property| match property.value {
                PropValue::BlockNumber { key, .. } if key.component == Component::Distance => {
                    Some(key)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(field.document, app.tabs[i].id);
        assert!(app.tabs[i]
            .properties
            .prop_field_key_for_id(&FieldKey::BlockParameter(field).widget_id())
            .is_some());
        let before = app.tabs[i].scene.session.document.clone();
        let depth = app.tabs[i].history.undo_stack.len();
        for (key, raw) in [
            (field, "10"),
            (field, "invalid"),
            (field, "1/0"),
            (field, "-4"),
            (
                crate::scene::model::object::BlockParameterKey {
                    document: field.document + 1,
                    ..field
                },
                "20",
            ),
        ] {
            let _ = app.update(Message::Prop(PropMsg::BlockInput {
                key,
                value: raw.into(),
            }));
            let _ = app.update(Message::Prop(PropMsg::BlockCommit(key)));
            assert_eq!(app.tabs[i].scene.session.document, before);
            assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
        }
        let _ = app.update(Message::Prop(PropMsg::BlockInput {
            key: field,
            value: "10+5".into(),
        }));
        let _ = app.update(Message::Prop(PropMsg::BlockCommit(field)));
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
        assert!(!app.tabs[i]
            .properties
            .edit_buf
            .contains_key(&FieldKey::BlockParameter(field)));
        let changed = app.tabs[i].scene.session.document.clone();
        let p = actions::all_parameters(&before, def)
            .into_iter()
            .find(|p| p.handle == parameter)
            .unwrap();
        assert_eq!(
            actions::instance::frame(&changed, insert, &p).unwrap().end,
            glam::DVec3::new(15., 0., 0.)
        );
        let EntityType::Insert(reference) = changed.get_entity(insert).unwrap() else {
            panic!()
        };
        let line = changed
            .block_records
            .get(&reference.block_name)
            .unwrap()
            .entity_handles
            .iter()
            .find_map(|h| match changed.get_entity(*h) {
                Some(EntityType::Line(line)) => Some(line),
                _ => None,
            })
            .unwrap();
        assert_eq!(line.start, Vector3::new(5., 0., 0.));
        assert_eq!(line.end, Vector3::new(6., 0., 0.));
        app.undo_steps(1);
        let mut expected_undo = before.clone();
        // Entity undo preserves the monotonic handle allocator.
        while expected_undo.next_handle() < app.tabs[i].scene.session.document.next_handle() {
            expected_undo.allocate_handle();
        }
        assert_eq!(app.tabs[i].scene.session.document, expected_undo);
        app.redo_steps(1);
        assert_eq!(app.tabs[i].scene.session.document, changed);
        let _ = app.update(Message::Prop(PropMsg::BlockInput {
            key: field,
            value: "15".into(),
        }));
        let _ = app.update(Message::Prop(PropMsg::BlockCommit(field)));
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
        app.tabs[i]
            .scene
            .session.document
            .layers
            .get_mut("0")
            .unwrap()
            .lock();
        let locked = app.tabs[i].scene.session.document.clone();
        let _ = app.update(Message::Prop(PropMsg::BlockInput {
            key: field,
            value: "30".into(),
        }));
        let _ = app.update(Message::Prop(PropMsg::BlockCommit(field)));
        assert_eq!(app.tabs[i].scene.session.document, locked);
        if testing {
            assert_eq!(app.tabs[source].scene.session.document, source_before);
        }
    }
}

#[test]
fn escape_reverts_a_pending_block_parameter_edit_and_keeps_the_selection() {
    use crate::scene::model::object::{BlockParameterComponent as Component, PropValue};
    use crate::scene::{block_actions as actions, block_distance_parameter as distance};
    use crate::ui::properties::FieldKey;
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    let source = app.active_tab;
    let def = app.tabs[source]
        .active_block_edit_session()
        .unwrap()
        .br_handle;
    let parameter = distance::create(
        &mut app.tabs[source].scene.session.document,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::UNIT_Y,
    )
    .unwrap();
    let target = members(&app)[0];
    actions::create(
        &mut app.tabs[source].scene.session.document,
        def,
        actions::Kind::Move,
        parameter,
        &[target],
        glam::DVec3::ZERO,
    )
    .unwrap();
    let _ = app.dispatch_command("BSAVE");
    let _ = app.dispatch_command("BCLOSE");
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(reference, true);
    app.tabs[i].selected_handle = Some(reference);
    app.refresh_properties();
    let field = app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find_map(|property| match property.value {
            PropValue::BlockNumber { key, .. } if key.component == Component::Distance => Some(key),
            _ => None,
        })
        .unwrap();
    let key = FieldKey::BlockParameter(field);
    app.tabs[i].properties.active_field = Some(key.clone());
    let _ = app.update(Message::Prop(PropMsg::BlockInput {
        key: field,
        value: "40".into(),
    }));
    assert_eq!(
        app.tabs[i].properties.edit_buf.get(&key),
        Some(&"40".to_string())
    );
    let before = app.tabs[i].scene.session.document.clone();
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert_eq!(
        app.tabs[i].properties.edit_buf.get(&key),
        None,
        "the typed text is discarded"
    );
    assert_eq!(app.tabs[i].scene.session.document, before, "nothing is committed");
    assert_eq!(
        app.tabs[i].selected_handle,
        Some(reference),
        "the row keeps its reference selected"
    );
    assert_eq!(app.tabs[i].properties.active_field, Some(key));
}

#[test]
fn a_written_parameter_value_moves_the_reference_geometry() {
    use crate::scene::model::object::{BlockParameterComponent as Component, PropValue};
    use crate::scene::{block_actions as actions, block_distance_parameter as distance};
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    let i = app.active_tab;
    let def = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let parameter = distance::create(
        &mut app.tabs[i].scene.session.document,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::UNIT_Y,
    )
    .unwrap();
    let target = members(&app)[0];
    actions::create(
        &mut app.tabs[i].scene.session.document,
        def,
        actions::Kind::Move,
        parameter,
        &[target],
        glam::DVec3::ZERO,
    )
    .unwrap();
    let _ = app.dispatch_command("BSAVE");
    let _ = app.dispatch_command("BCLOSE");
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(reference, true);
    app.tabs[i].selected_handle = Some(reference);
    app.refresh_properties();
    let field = app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find_map(|property| match property.value {
            PropValue::BlockNumber { key, .. } if key.component == Component::Distance => Some(key),
            _ => None,
        })
        .unwrap();
    let starts = |doc: &document::Document| {
        doc.entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => Some(line.start),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let before = starts(&app.tabs[i].scene.session.document);
    let _ = app.update(Message::Prop(PropMsg::BlockInput {
        key: field,
        value: "40".into(),
    }));
    let _ = app.update(Message::Prop(PropMsg::BlockCommit(field)));
    let after = starts(&app.tabs[i].scene.session.document);
    let moved = |points: &[Vector3]| {
        points
            .iter()
            .any(|p| (p.x - 30.).abs() < 1e-9 && p.y.abs() < 1e-9)
    };
    assert!(
        !moved(&before),
        "nothing starts 30 along the parameter before the value is written"
    );
    assert!(
        moved(&after),
        "the written value moved a copy of the member 30 along the parameter"
    );
    let definition_member = match app.tabs[i].scene.session.document.get_entity(target) {
        Some(document::EntityType::Line(line)) => line.start,
        other => panic!("the definition member is not a plain line: {other:?}"),
    };
    assert_eq!(
        definition_member,
        Vector3::ZERO,
        "editing one reference leaves the definition's own member where it was authored"
    );
}

#[test]
fn block_reference_properties_keys_do_not_retarget_other_selections() {
    use crate::scene::model::object::PropValue;
    use crate::scene::{block_actions as actions, block_distance_parameter as distance};
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    let i = app.active_tab;
    let def = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let _ = distance::create(
        &mut app.tabs[i].scene.session.document,
        def,
        distance::Kind::XY,
        Vector3::ZERO,
        Vector3::new(10., 10., 0.),
        Vector3::UNIT_Y,
    )
    .unwrap();
    let _ = app.dispatch_command("BSAVE");
    let _ = app.dispatch_command("BCLOSE");
    let other = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new(
            "EDIT_ME",
            Vector3::new(20., 0., 0.),
        ))))
        .unwrap();
    app.tabs[i].scene.select_entity(reference, true);
    app.tabs[i].selected_handle = Some(reference);
    app.refresh_properties();
    let keys = app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|s| &s.props)
        .filter_map(|p| match p.value {
            PropValue::BlockNumber { key, .. } => Some(key),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 2);
    assert_ne!(
        crate::ui::properties::FieldKey::BlockParameter(keys[0]).widget_id(),
        crate::ui::properties::FieldKey::BlockParameter(keys[1]).widget_id()
    );
    let _ = app.update(Message::Prop(PropMsg::BlockInput {
        key: keys[0],
        value: "20".into(),
    }));
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(other, true);
    app.tabs[i].selected_handle = Some(other);
    app.refresh_properties();
    let before = app.tabs[i].scene.session.document.clone();
    let _ = app.update(Message::Prop(PropMsg::BlockCommit(keys[0])));
    assert_eq!(app.tabs[i].scene.session.document, before);
    assert_eq!(actions::all_parameters(&before, def).len(), 1);
}

#[test]
fn block_parameter_without_actions_hides_runtime_grips_and_rejects_stale_activation() {
    use crate::scene::block_grips::{config, runtime};
    use crate::scene::model::object::PropValue;
    use crate::scene::{
        block_actions as actions, block_distance_parameter as distance,
        block_orientation_parameter as orientation, block_point_parameter as point,
    };
    use document::objects::{DynamicBlockData, ObjectType};
    for testing in [false, true] {
        for kind in 0..6 {
            let (mut app, reference) = fixture();
            begin(&mut app, reference);
            let source = app.active_tab;
            let def = app.tabs[source]
                .active_block_edit_session()
                .unwrap()
                .br_handle;
            let doc = &mut app.tabs[source].scene.session.document;
            let base = Vector3::new(2., 3., 0.);
            let end = Vector3::new(12., 13., 0.);
            let parameter = match kind {
                0 => point::create(doc, def, base, end),
                1..=3 => distance::create(
                    doc,
                    def,
                    match kind {
                        1 => distance::Kind::Linear,
                        2 => distance::Kind::Polar,
                        _ => distance::Kind::XY,
                    },
                    base,
                    end,
                    Vector3::new(4., 5., 0.),
                ),
                _ => orientation::create(
                    doc,
                    def,
                    if kind == 4 {
                        orientation::Kind::Rotation
                    } else {
                        orientation::Kind::Flip
                    },
                    base,
                    end,
                    end,
                ),
            }
            .unwrap();
            if testing {
                let _ = app.open_block_test(source);
            } else {
                let _ = app.dispatch_command("BSAVE");
                let _ = app.dispatch_command("BCLOSE");
            }
            let source_before = app.tabs[source].scene.session.document.clone();
            let i = app.active_tab;
            let insert = app.tabs[i]
                .block_test
                .as_ref()
                .map_or(reference, |test| test.insert);
            app.tabs[i].scene.select_entity(insert, true);
            app.tabs[i].selected_handle = Some(insert);
            app.refresh_properties();
            app.tabs[i].selected_grips.clear();
            app.tabs[i].selected_grip_handles.clear();
            app.refresh_test_action_grips([0.; 3]);
            assert!(!app.tabs[i]
                .selected_grips
                .iter()
                .any(|grip| runtime::decode(grip.id).is_some()));
            assert!(app.tabs[i]
                .properties
                .sections
                .iter()
                .flat_map(|section| &section.props)
                .any(|prop| matches!(
                    prop.value,
                    PropValue::BlockNumber { .. } | PropValue::BlockChoice { .. }
                )));
            let p = actions::all_parameters(&app.tabs[i].scene.session.document, def)
                .into_iter()
                .find(|p| p.handle == parameter)
                .unwrap();
            let before = app.tabs[i].scene.session.document.clone();
            let depth = app.tabs[i].history.undo_stack.len();
            let locations = config::locations(&before, def, parameter).unwrap();
            assert!(!locations.is_empty());
            for grip in locations {
                assert!(!app.start_test_action_grip(insert, runtime::id(p.id, grip.role).unwrap()));
                assert!(app.tabs[i].active_cmd.is_none());
            }
            let document = app.tabs[i].id;
            let _ =
                app.handle_block_action_result(crate::command::CmdResult::Edit(DocumentEdit::EvaluateBlockParameter {
                    grip: None,
                    document,
                    definition: def,
                    parameter,
                    insert: (!testing).then_some(insert),
                    value: if kind == 5 {
                        actions::Value::Flip(true)
                    } else {
                        actions::Value::Point(glam::DVec3::new(20., 20., 0.))
                    },
                }));
            assert_eq!(app.tabs[i].scene.session.document, before);
            assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
            if testing {
                assert_eq!(app.tabs[source].scene.session.document, source_before);
            }
            // Adding a valid native association restores the same configured grip.
            let member = app.tabs[i]
                .scene
                .session.document
                .block_records
                .get("EDIT_ME")
                .unwrap()
                .entity_handles[0];
            let action = actions::create(
                &mut app.tabs[i].scene.session.document,
                def,
                match kind {
                    4 => actions::Kind::Rotate,
                    5 => actions::Kind::Flip,
                    _ => actions::Kind::Move,
                },
                parameter,
                &[member],
                glam::DVec3::ZERO,
            )
            .unwrap();
            let baseline = app.tabs[i].scene.session.document.clone();
            if let Some(test) = &mut app.tabs[i].block_test {
                test.baseline = std::sync::Arc::new(baseline);
            }
            app.tabs[i].selected_grips.clear();
            app.tabs[i].selected_grip_handles.clear();
            app.refresh_test_action_grips([0.; 3]);
            let grip = app.tabs[i]
                .selected_grips
                .iter()
                .find(|grip| runtime::decode(grip.id).is_some_and(|(node, _)| node == p.id))
                .unwrap()
                .id;
            assert!(actions::has_action(
                &app.tabs[i].scene.session.document,
                def,
                parameter
            ));
            if kind != 5 {
                assert!(app.start_test_action_grip(insert, grip));
                assert!(app.tabs[i].active_cmd.is_some());
                let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
            }
            // A retained command result cannot mutate values after disassociation.
            let ObjectType::DynamicBlock(object) =
                app.tabs[i].scene.session.document.objects.get_mut(&action).unwrap()
            else {
                panic!()
            };
            let action = match &mut object.data {
                DynamicBlockData::MoveAction(a) => &mut a.connections[0],
                DynamicBlockData::RotateAction(a) => &mut a.connections[0],
                DynamicBlockData::FlipAction(a) => &mut a.connections[0],
                _ => unreachable!(),
            };
            action.code = -1;
            let baseline = app.tabs[i].scene.session.document.clone();
            if let Some(test) = &mut app.tabs[i].block_test {
                test.baseline = std::sync::Arc::new(baseline);
            }
            let before = app.tabs[i].scene.session.document.clone();
            let _ =
                app.handle_block_action_result(crate::command::CmdResult::Edit(DocumentEdit::EvaluateBlockParameter {
                    grip: None,
                    document,
                    definition: def,
                    parameter,
                    insert: (!testing).then_some(insert),
                    value: if kind == 5 {
                        actions::Value::Flip(true)
                    } else {
                        actions::Value::Point(glam::DVec3::new(20., 20., 0.))
                    },
                }));
            assert_eq!(app.tabs[i].scene.session.document, before);
        }
    }
}

#[test]
fn block_key_point_grip_eligibility_and_pending_result_follow_reassociation() {
    use crate::scene::{
        block_actions as actions, block_distance_parameter as distance,
        block_grips::{config, runtime},
    };
    use document::objects::{DynamicBlockData, ObjectType};
    use glam::DVec3;
    for testing in [false, true] {
        let (mut app, reference) = fixture();
        begin(&mut app, reference);
        let source = app.active_tab;
        let def = app.tabs[source]
            .active_block_edit_session()
            .unwrap()
            .br_handle;
        let parameter = distance::create(
            &mut app.tabs[source].scene.session.document,
            def,
            distance::Kind::XY,
            Vector3::ZERO,
            Vector3::new(10., 10., 0.),
            Vector3::UNIT_Y,
        )
        .unwrap();
        let target = members(&app)[0];
        let action = actions::create(
            &mut app.tabs[source].scene.session.document,
            def,
            actions::Kind::Move,
            parameter,
            &[target],
            DVec3::ZERO,
        )
        .unwrap();
        config::set(
            &mut app.tabs[source].scene.session.document,
            def,
            parameter,
            Some(4),
        )
        .unwrap();
        crate::scene::block_authoring::metadata::set_visible(
            &mut app.tabs[source].scene.session.document,
            def,
            parameter,
            false,
        )
        .unwrap();
        if testing {
            let _ = app.open_block_test(source);
        } else {
            let _ = app.dispatch_command("BSAVE");
            let _ = app.dispatch_command("BCLOSE");
        }
        let source_before = app.tabs[source].scene.session.document.clone();
        let i = app.active_tab;
        let insert = app.tabs[i]
            .block_test
            .as_ref()
            .map_or(reference, |test| test.insert);
        app.tabs[i].scene.select_entity(insert, true);
        app.tabs[i].selected_handle = Some(insert);
        app.tabs[i].selected_grips.clear();
        app.tabs[i].selected_grip_handles.clear();
        app.refresh_test_action_grips([0.; 3]);
        let p = actions::all_parameters(&app.tabs[i].scene.session.document, def)
            .into_iter()
            .find(|p| p.handle == parameter)
            .unwrap();
        let end_id = runtime::id(p.id, 1).unwrap();
        assert_eq!(
            app.tabs[i]
                .selected_grips
                .iter()
                .filter_map(|grip| runtime::decode(grip.id))
                .collect::<Vec<_>>(),
            vec![(p.id, 1), (p.id, 2), (p.id, 3)]
        );
        assert_eq!(
            config::locations(&app.tabs[i].scene.session.document, def, parameter)
                .unwrap()
                .len(),
            4
        );
        assert!(!app.start_test_action_grip(insert, runtime::id(p.id, 0).unwrap()));
        assert!(app.start_test_action_grip(insert, end_id));
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .unwrap()
                .block_parameter_test().and_then(|c| c.block_parameter_grip_id()),
            Some(end_id)
        );
        let ObjectType::DynamicBlock(object) =
            app.tabs[i].scene.session.document.objects.get_mut(&action).unwrap()
        else {
            panic!()
        };
        let DynamicBlockData::MoveAction(movement) = &mut object.data else {
            panic!()
        };
        movement.connections[0].name = "BaseXDelta".into();
        movement.connections[1].name = "BaseYDelta".into();
        let baseline = app.tabs[i].scene.session.document.clone();
        if let Some(test) = &mut app.tabs[i].block_test {
            test.baseline = std::sync::Arc::new(baseline);
        }
        let before = app.tabs[i].scene.session.document.clone();
        let depth = app.tabs[i].history.undo_stack.len();
        let _ = app.feed_command(crate::command::StepInput::Point(DVec3::new(20., 20., 0.)));
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
        assert!(!app.start_test_action_grip(insert, end_id));
        app.tabs[i].selected_grips.clear();
        app.tabs[i].selected_grip_handles.clear();
        app.refresh_test_action_grips([0.; 3]);
        assert_eq!(
            app.tabs[i]
                .selected_grips
                .iter()
                .filter_map(|grip| runtime::decode(grip.id))
                .collect::<Vec<_>>(),
            vec![(p.id, 0), (p.id, 2), (p.id, 3)]
        );
        let base_id = runtime::id(p.id, 0).unwrap();
        assert!(app.start_test_action_grip(insert, base_id));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert!(runtime::action_grip_available(
            &app.tabs[i].scene.session.document,
            def,
            parameter,
            base_id
        ));
        assert!(!runtime::action_grip_available(
            &app.tabs[i].scene.session.document,
            def,
            parameter,
            end_id
        ));
        if testing {
            assert_eq!(app.tabs[source].scene.session.document, source_before);
        }
    }
}
