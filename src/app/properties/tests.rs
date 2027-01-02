//! Tests of the Properties panel.

use super::*;

mod plot_style_name_tests {
    use super::plot_style_name;
    use document::objects::ObjectType;

    /// A drawing whose ACAD_PLOTSTYLENAME dictionary holds `name`. Drawings
    /// keep it as a dictionary with default (Normal), as new documents do.
    fn drawing_with_style(name: &str) -> (document::Document, document::Handle) {
        let mut doc = document::Document::new();
        let placeholder = doc.allocate_handle();
        let dict = doc.header.acad_plotstylename_dict_handle;
        match doc.objects.get_mut(&dict) {
            Some(ObjectType::DictionaryWithDefault(d)) => {
                d.entries.push((name.to_string(), placeholder))
            }
            _ => panic!("premise: ACAD_PLOTSTYLENAME is a dictionary with default"),
        }
        (doc, placeholder)
    }

    #[test]
    fn an_object_style_is_named_from_the_dictionary_with_default() {
        let (doc, placeholder) = drawing_with_style("Black");
        assert_eq!(plot_style_name(&doc, 3, Some(placeholder)), "Black");
    }

    /// A DXF read leaves the header pointer empty; the root dictionary's
    /// ACAD_PLOTSTYLENAME entry still names the style.
    #[test]
    fn without_the_header_pointer_the_root_dictionary_names_the_style() {
        let (mut doc, placeholder) = drawing_with_style("Black");
        doc.header.acad_plotstylename_dict_handle = document::Handle::NULL;
        assert_eq!(plot_style_name(&doc, 3, Some(placeholder)), "Black");
    }

    /// A header pointer left on another (empty) dictionary does not hide the
    /// root dictionary's ACAD_PLOTSTYLENAME.
    #[test]
    fn a_stale_header_pointer_does_not_hide_the_root_entry() {
        let (mut doc, placeholder) = drawing_with_style("Black");
        let stale = doc.allocate_handle();
        let mut empty = document::objects::DictionaryWithDefault::new();
        empty.handle = stale;
        doc.objects
            .insert(stale, ObjectType::DictionaryWithDefault(empty));
        doc.header.acad_plotstylename_dict_handle = stale;
        assert_eq!(plot_style_name(&doc, 3, Some(placeholder)), "Black");
    }
}

mod insert_unit_scale_tests {
    use super::{apply_insert_unit_scale, format_unit_factor, insert_unit_scale, insunits_to_mm};
    use document::entities::{AttributeEntity, Insert};
    use document::types::Vector3;

    const UNITLESS: i16 = 0;
    const INCHES: i16 = 1;
    const MILLIMETERS: i16 = 4;
    const CENTIMETERS: i16 = 5;
    const METERS: i16 = 6;

    #[test]
    fn unitless_block_is_inserted_as_authored() {
        // Reported case: a unitless block with a 1000-unit edge inserted into a
        // millimetre drawing must keep that edge, not gain a conversion factor.
        assert_eq!(insert_unit_scale(MILLIMETERS, UNITLESS), None);
        assert_eq!(insert_unit_scale(INCHES, UNITLESS), None);
    }

    #[test]
    fn unitless_drawing_does_not_scale_a_measured_block() {
        assert_eq!(insert_unit_scale(UNITLESS, METERS), None);
        assert_eq!(insert_unit_scale(UNITLESS, INCHES), None);
        assert_eq!(insert_unit_scale(UNITLESS, UNITLESS), None);
    }

    #[test]
    fn matching_units_do_not_scale() {
        assert_eq!(insert_unit_scale(METERS, METERS), None);
    }

    #[test]
    fn unknown_units_do_not_scale() {
        assert_eq!(insunits_to_mm(0), None);
        assert_eq!(insunits_to_mm(25), None);
        assert_eq!(insert_unit_scale(MILLIMETERS, 25), None);
    }

    #[test]
    fn differing_units_convert_through_millimetres() {
        let ratio = insert_unit_scale(MILLIMETERS, METERS).expect("metres into mm should scale");
        assert!((ratio - 1000.0).abs() < 1e-9, "got {ratio}");

        let ratio = insert_unit_scale(MILLIMETERS, INCHES).expect("inches into mm should scale");
        assert!((ratio - 25.4).abs() < 1e-9, "got {ratio}");

        let ratio = insert_unit_scale(METERS, CENTIMETERS).expect("cm into m should scale");
        assert!((ratio - 0.01).abs() < 1e-12, "got {ratio}");
    }

    #[test]
    fn survey_units_have_expected_ratios() {
        let survey_foot = insunits_to_mm(21).expect("survey feet");
        let survey_inch = insunits_to_mm(22).expect("survey inches");
        let survey_yard = insunits_to_mm(23).expect("survey yards");
        let survey_mile = insunits_to_mm(24).expect("survey miles");

        assert!((survey_foot / survey_inch - 12.0).abs() < 1e-12);
        assert!((survey_yard / survey_foot - 3.0).abs() < 1e-12);
        assert!((survey_mile / survey_foot - 5280.0).abs() < 1e-9);
    }

    #[test]
    fn astronomical_units_use_precise_si_values() {
        assert_eq!(insunits_to_mm(18), Some(1.495_978_707e14));
        assert_eq!(insunits_to_mm(19), Some(9.460_730_472_580_8e18));
        assert_eq!(insunits_to_mm(20), Some(3.085_677_581_491_367e19));
        assert_ne!(format_unit_factor(1.0e-7), "0.0000");
    }

    #[test]
    fn applying_unit_scale_composes_with_insert_transform() {
        let mut ins = Insert::new("Block", Vector3::new(12.0, -4.0, 3.0));
        ins.set_x_scale(-2.0);
        ins.set_y_scale(3.0);
        ins.set_z_scale(-4.0);
        ins.rotation = 0.37;
        let insertion = ins.get_transform().apply(Vector3::ZERO);
        let attribute_position = insertion + Vector3::new(2.0, -1.0, 0.5);
        let mut attribute = AttributeEntity::simple("TAG", "Value");
        attribute.insertion_point = attribute_position;
        ins.attributes.push(attribute);

        assert!(apply_insert_unit_scale(&mut ins, 25.4));

        let scaled_insertion = ins.get_transform().apply(Vector3::ZERO);
        let expected_attribute = insertion + (attribute_position - insertion) * 25.4;
        assert!((scaled_insertion - insertion).length() < 1e-9);
        assert!((ins.attributes[0].insertion_point - expected_attribute).length() < 1e-9);
        assert!((ins.x_scale() + 50.8).abs() < 1e-9);
        assert!((ins.y_scale() - 76.2).abs() < 1e-9);
        assert!((ins.z_scale() + 101.6).abs() < 1e-9);
    }

    #[test]
    fn applying_large_unit_scale_keeps_distant_insert_fixed() {
        let mut ins = Insert::new("Block", Vector3::new(1.0e12, -2.0e12, 3.0e12));
        let insertion = ins.get_transform().apply(Vector3::ZERO);

        assert!(apply_insert_unit_scale(&mut ins, 1.0e20));

        let scaled_insertion = ins.get_transform().apply(Vector3::ZERO);
        assert_eq!(scaled_insertion, insertion);
        assert_eq!(ins.x_scale(), 1.0e20);
    }

    #[test]
    fn unsupported_tiny_unit_scale_is_not_applied() {
        let mut ins = Insert::new("Block", Vector3::new(1.0, 2.0, 3.0));
        let before = ins.clone();

        assert!(!apply_insert_unit_scale(&mut ins, 1.0e-13));
        assert_eq!(ins, before);
    }
}

mod apply_property_op_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::{Color, Vector3};

    #[test]
    fn geometry_rows_are_told_apart_from_display_rows() {
        for field in [
            "start_x",
            "end_z",
            "center_y",
            "radius",
            "area",
            "major_r",
            "start_angle",
            "ctrl_pt_x",
            "fit_pt_y",
            "weight",
            "pl2_vertex_x",
            "pl2_closed",
            "pl3_vertex_z",
            "pl3_smooth",
            "spline_method",
            "knot_param",
        ] {
            assert!(
                crate::app::properties::field_moves_geometry(field),
                "{field} moves geometry"
            );
        }
        for field in [
            "pl2_ltype_gen",
            "pl2_current_vertex",
            "fit_pt_count",
            "cv_frame",
            "layer",
        ] {
            assert!(
                !crate::app::properties::field_moves_geometry(field),
                "{field} only changes how the row is shown or drawn"
            );
        }
    }

    fn line_handle(app: &mut OpenCADStudio) -> document::Handle {
        let mut line = Line::new();
        line.start = Vector3::ZERO;
        line.end = Vector3::new(1.0, 0.0, 0.0);
        app.commit_entity_handle(document::EntityType::Line(line))
            .expect("line should commit")
    }

    #[test]
    fn empty_handles_does_not_invoke_or_dirty() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let before = app.tabs[i].dirty;
        let called = std::rc::Rc::new(std::cell::Cell::new(false));
        let called2 = called.clone();
        app.apply_property_op(i, "TEST", &[], |_app, _h| {
            called2.set(true);
        });
        assert!(!called.get(), "closure must not run for empty handles");
        assert_eq!(
            app.tabs[i].dirty, before,
            "dirty must be unchanged for empty handles"
        );
    }

    #[test]
    fn applies_to_each_handle_sets_dirty_and_mutates() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let h1 = line_handle(&mut app);
        let h2 = line_handle(&mut app);
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let count2 = count.clone();
        app.tabs[i].dirty = false;
        app.apply_property_op(i, "CHPROP", &[h1, h2], |app2, h| {
            count2.set(count2.get() + 1);
            if let Some(e) = app2.tabs[app2.active_tab].scene.session.document.get_entity_mut(h) {
                e.common_mut().color = Color::Index(7);
            }
        });
        assert_eq!(count.get(), 2, "closure runs once per handle");
        assert!(app.tabs[i].dirty, "tab marked dirty");
        let e = app.tabs[i]
            .scene
            .session.document
            .get_entity(h1)
            .expect("entity present");
        assert_eq!(
            e.common().color,
            Color::Index(7),
            "entity mutation persisted"
        );
    }

    #[test]
    fn missing_entity_does_not_abort_loop() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let h1 = line_handle(&mut app);
        // A freshly allocated handle has no entity yet.
        let missing = app.tabs[i].scene.session.document.allocate_handle();
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let count2 = count.clone();
        app.tabs[i].dirty = false;
        app.apply_property_op(i, "CHPROP", &[h1, missing], |app2, h| {
            count2.set(count2.get() + 1);
            if let Some(e) = app2.tabs[app2.active_tab].scene.session.document.get_entity_mut(h) {
                e.common_mut().color = Color::Index(7);
            }
        });
        // The loop continues past the missing handle: the closure is invoked
        // for both, the present one is mutated, the missing one is a no-op
        // (no panic), and the tab is still marked dirty.
        assert_eq!(
            count.get(),
            2,
            "closure still called for the missing handle"
        );
        assert!(
            app.tabs[i].dirty,
            "tab marked dirty even with a missing handle"
        );
        let e = app.tabs[i]
            .scene
            .session.document
            .get_entity(h1)
            .expect("entity present");
        assert_eq!(
            e.common().color,
            Color::Index(7),
            "the present handle was mutated; the missing one was skipped"
        );
    }
}

mod chprop_integration_tests {
    use crate::ui::properties::PropMsg;
    use crate::ui::ribbon::RibbonMsg;
    use crate::app::{Message, OpenCADStudio};
    use document::entities::Line;
    use document::types::{Color, LineWeight, Vector3};

    fn line_handle(app: &mut OpenCADStudio) -> document::Handle {
        let mut line = Line::new();
        line.start = Vector3::ZERO;
        line.end = Vector3::new(1.0, 0.0, 0.0);
        app.commit_entity_handle(document::EntityType::Line(line))
            .expect("line should commit")
    }

    /// Full-handler integration: a colour change on a multi-entity
    /// selection flows through `|v0| Message::Prop(PropMsg::ColorChanged(v0))` -> the
    /// property-op handler -> `apply_property_op`, and is reversible
    /// via undo / redo. Asserts the entity mutation, the dirty bit
    /// set by the helper, and the document-state round-trip.
    ///
    /// Note: undo / redo do not currently clear the `dirty` flag (the
    /// history layer restores document data but leaves the tab-level
    /// "modified since last save" flag alone), so the post-undo / redo
    /// assertions deliberately check entity state only.
    #[test]
    fn prop_color_change_multiple_entities_undo_redo() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let h1 = line_handle(&mut app);
        let h2 = line_handle(&mut app);
        let original = app.tabs[i]
            .scene
            .session.document
            .get_entity(h1)
            .unwrap()
            .common()
            .color;

        // Seed the Properties panel's `source_handles` so
        // `property_target_handles` returns the two lines. The
        // panel's `selected_handles()` is empty in this test setup;
        // `property_target_handles` falls back to `source_handles`,
        // which is what makes the converted non-empty branch run.
        app.tabs[i].properties.source_handles = vec![h1, h2];
        let _ = app.update(Message::Prop(PropMsg::ColorChanged(Color::Index(5))));

        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h1)
                .unwrap()
                .common()
                .color,
            Color::Index(5)
        );
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h2)
                .unwrap()
                .common()
                .color,
            Color::Index(5)
        );
        assert!(app.tabs[i].dirty, "helper must set the dirty bit");

        app.undo_active_tab();
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h1)
                .unwrap()
                .common()
                .color,
            original
        );
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h2)
                .unwrap()
                .common()
                .color,
            original
        );

        app.redo_active_tab();
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h1)
                .unwrap()
                .common()
                .color,
            Color::Index(5)
        );
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h2)
                .unwrap()
                .common()
                .color,
            Color::Index(5)
        );
    }

    #[test]
    fn property_target_resolvers_discard_stale_handles() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let existing = line_handle(&mut app);
        let stale = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].properties.source_handles = vec![existing, stale];

        assert_eq!(app.property_target_handles(i), vec![existing]);
        assert_eq!(app.point_cloud_lock_targets(i), vec![existing]);

        app.tabs[i].properties.source_handles = vec![stale];
        assert!(app.property_target_handles(i).is_empty());
        assert!(app.point_cloud_lock_targets(i).is_empty());

        app.finish_pending_history(i);
        let undo_before = app.tabs[i].history.undo_stack.len();
        let color_before = app.tabs[i].scene.session.document.header.current_entity_color;
        app.tabs[i].dirty = false;
        let _ = app.update(crate::app::Message::Prop(PropMsg::ColorChanged(
            document::types::Color::Index(9),
        )));
        app.finish_pending_history(i);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(
            app.tabs[i].scene.session.document.header.current_entity_color,
            color_before
        );
        assert!(!app.tabs[i].dirty);
    }

    /// Regression test for the CLI `CHPROP` command. Before Mission #15
    /// the command recorded the undo snapshot *after* mutating the
    /// entities, so undo restored the post-edit state (a no-op undo).
    /// Converting the site to `apply_property_op` moved the snapshot
    /// to *before* the mutation. This test exercises the command end
    /// to end and asserts that undo actually restores the prior colour.
    #[test]
    fn cli_chprop_undo_restores_previous_state() {
        let mut app = OpenCADStudio::new_for_test();
        // The command line refuses a command while no drawing is open.
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let h = line_handle(&mut app);
        let original = app.tabs[i]
            .scene
            .session.document
            .get_entity(h)
            .unwrap()
            .common()
            .color;

        let _ = app.automation_op(r#"{"op":"select","type":"Line"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"CHPROP COLOR 3"}"#);
        assert_ne!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h)
                .unwrap()
                .common()
                .color,
            original,
            "CHPROP COLOR 3 must have changed the line's colour"
        );

        app.undo_active_tab();
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h)
                .unwrap()
                .common()
                .color,
            original,
            "undo must restore the pre-CHPROP colour"
        );
    }

    /// When a selected entity's layer is locked, `property_target_handles`
    /// filters it out, the handler's `if handles.is_empty()` branch runs,
    /// and the entity itself is *not* mutated. The empty branch does
    /// update the creation default (`CECOLOR`) in the document header,
    /// which is a separate, pre-existing behaviour; this test asserts
    /// only the entity-level invariant.
    #[test]
    fn prop_change_on_locked_layer_is_ignored() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let h = line_handle(&mut app);

        let layer_name = app.tabs[i]
            .scene
            .session.document
            .get_entity(h)
            .unwrap()
            .common()
            .layer
            .clone();
        {
            let layer = app.tabs[i]
                .scene
                .session.document
                .layers
                .get_mut(&layer_name)
                .expect("entity's layer must exist");
            layer.flags.locked = true;
        }
        assert!(
            app.tabs[i].scene.is_layer_locked(h),
            "test setup: layer must report locked"
        );

        let _ = app.automation_op(r#"{"op":"select","type":"Line"}"#);
        let _ = app.update(Message::Prop(PropMsg::ColorChanged(Color::Index(9))));

        assert_ne!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(h)
                .unwrap()
                .common()
                .color,
            Color::Index(9),
            "a locked-layer entity must not be mutated by PropColorChanged"
        );
    }

    /// Every way to change an object on a locked layer names that layer on the
    /// command line; an object that takes the change says nothing.
    #[test]
    fn a_change_a_locked_layer_refuses_says_so() {
        let changes = || {
            [
                Message::Prop(PropMsg::LayerChanged("0".into())),
                Message::Prop(PropMsg::ColorChanged(Color::Index(9))),
                Message::Prop(PropMsg::LwChanged(LineWeight::from_value(50))),
                Message::Prop(PropMsg::LinetypeChanged("Continuous".into())),
                Message::Ribbon(RibbonMsg::LineweightChanged(LineWeight::from_value(50))),
            ]
        };
        for locked in [true, false] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            let _ = line_handle(&mut app);
            let _ = app.automation_op(r#"{"op":"select","type":"Line"}"#);
            app.tabs[i].scene.session.document.layers.get_mut("0").unwrap().flags.locked = locked;
            app.refresh_properties();
            for (at, change) in changes().into_iter().enumerate() {
                let before = app.command_line.history_plain_text().len();
                let _ = app.update(change);
                let said = app.command_line.history_plain_text()[before..].contains("locked layer \"0\"");
                assert_eq!(said, locked, "change {at}");
            }
        }
    }

    /// The Home-ribbon Lineweight chip is updated by the converted
    /// `RibbonLineweightChanged` handler. Verifies the ribbon-side
    /// post-state is set whether the selection is empty (the empty
    /// branch updates the chip directly) or non-empty (the converted
    /// branch sets it after `apply_property_op`).
    #[test]
    fn ribbon_lineweight_updates_after_change() {
        let mut app = OpenCADStudio::new_for_test();
        let _h = line_handle(&mut app);
        let _ = app.automation_op(r#"{"op":"select","type":"Line"}"#);

        let new_lw = LineWeight::from_value(50);
        let _ = app.update(Message::Ribbon(RibbonMsg::LineweightChanged(new_lw)));
        assert_eq!(app.ribbon.active_lineweight, Some(new_lw));
    }
}

mod new_object_appearance_tests {
    use super::*;
    use crate::app::{Message, StyleKind};
    use crate::ui::ribbon::RibbonMsg;
    use document::types::{Color, LineWeight};

    /// The colour, linetype and lineweight of the newest object.
    fn newest(app: &OpenCADStudio) -> (Color, String, LineWeight) {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let entity = document
            .entities()
            .max_by_key(|entity| entity.common().handle)
            .unwrap();
        let common = entity.common();
        let linetype = if common.linetype.is_empty() {
            "ByLayer".to_string()
        } else {
            common.linetype.clone()
        };
        (common.color, linetype, common.line_weight)
    }

    /// With objects selected the ribbon shows their colour, linetype and
    /// lineweight. A new object still gets the drawing's current ones.
    #[test]
    fn a_new_object_does_not_look_like_the_selected_one() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("CIRCLE 0,0 5");
        let i = app.active_tab;
        let circle = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .next()
            .unwrap()
            .common()
            .handle;
        let common = app.tabs[i]
            .scene
            .session
            .document
            .get_entity_mut(circle)
            .unwrap()
            .common_mut();
        common.color = Color::Index(1);
        common.linetype = "Continuous".into();
        common.line_weight = LineWeight::from_value(50);

        for command in ["LINE 20,0 30,0", "REGION"] {
            let everything: Vec<_> = app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .map(|entity| entity.common().handle)
                .collect();
            app.tabs[i].scene.deselect_entities(&everything);
            app.tabs[i].scene.select_entity(circle, false);
            app.sync_ribbon_from_selection();
            assert_eq!(app.ribbon.active_color, Some(Color::Index(1)), "{command}");

            let _ = app.run_command_line(command);

            assert_eq!(
                newest(&app),
                (Color::ByLayer, "ByLayer".to_string(), LineWeight::ByLayer),
                "{command}"
            );
        }
    }

    /// The style lists of the Properties group: with nothing selected a pick
    /// is the drawing's current style, with texts selected it is theirs.
    #[test]
    fn a_picked_style_goes_to_the_selection_or_to_new_objects() {
        use crate::modules::StyleKey;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for (name, handle) in [("Notes", 0x9001), ("Titles", 0x9002)] {
            app.insert_default_style(StyleKind::Text, name, Handle::new(handle));
        }
        let mut handles = Vec::new();
        for style in ["Notes", "Titles"] {
            let mut text = document::entities::Text::new();
            text.value = style.to_string();
            text.style = style.to_string();
            handles.push(app.tabs[i].scene.add_entity(EntityType::Text(Box::new(text))));
        }
        let pick = |app: &mut OpenCADStudio, key, name: &str| {
            let name = name.to_string();
            let _ = app.update(Message::Ribbon(RibbonMsg::StyleChanged { key, name }));
        };
        let current = |app: &OpenCADStudio| {
            app.tabs[i].scene.session.document.header.current_text_style_name.clone()
        };
        let styles = |app: &OpenCADStudio| {
            let document = &app.tabs[i].scene.session.document;
            handles
                .iter()
                .map(|handle| match document.get_entity(*handle) {
                    Some(EntityType::Text(text)) => text.style.clone(),
                    _ => panic!("a text"),
                })
                .collect::<Vec<_>>()
        };

        app.refresh_properties();
        pick(&mut app, StyleKey::TextStyle, "Titles");
        assert_eq!(current(&app), "Titles");
        assert_eq!(styles(&app), ["Notes", "Titles"]);

        for handle in &handles {
            app.tabs[i].scene.select_entity(*handle, false);
        }
        app.refresh_properties();
        let shown = |app: &OpenCADStudio| app.ribbon.property_style_selection.clone();
        assert_eq!(shown(&app), Some((StyleKey::TextStyle, VARIES_LABEL.to_string())));
        // A list for another kind of object leaves the selected ones alone.
        pick(&mut app, StyleKey::DimStyle, "Standard");
        pick(&mut app, StyleKey::TextStyle, "Notes");
        assert_eq!(styles(&app), ["Notes", "Notes"]);
        assert_eq!(current(&app), "Titles");
        assert_eq!(shown(&app), Some((StyleKey::TextStyle, "Notes".to_string())));
    }
}

mod grip_limit_tests {
    use super::*;
    use crate::scene::model::object::GripShape;

    fn test_grip(id: usize, is_midpoint: bool) -> GripDef {
        GripDef {
            id,
            world: glam::DVec3::ZERO,
            is_midpoint,
            shape: GripShape::Square,
            dir: None,
            axis: None,
        }
    }

    #[test]
    fn refresh_selected_grips_caps_total_grip_count() {
        let cap = crate::app::settings::MAX_SELECTED_GRIPS;
        let n = cap + 500;
        let grips: Vec<GripDef> = (0..n).map(|id| test_grip(id, false)).collect();
        let handles: Vec<Handle> = (0..n as u64).map(|k| Handle::new(k + 1)).collect();
        let (grips, handles) = super::apply_grip_budget(grips, handles);
        assert_eq!(
            grips.len(),
            cap,
            "grips past the budget must be dropped, kept {}/{}",
            grips.len(),
            n,
        );
        assert_eq!(
            handles.len(),
            grips.len(),
            "handles must stay in lockstep with grips",
        );
        for (grip, handle) in grips.iter().zip(handles.iter()) {
            assert_eq!(
                *handle,
                Handle::new(grip.id as u64 + 1),
                "handle at each index must still belong to its grip",
            );
        }
    }

    #[test]
    fn refresh_selected_grips_prefers_vertex_grips_over_midpoints() {
        let cap = crate::app::settings::MAX_SELECTED_GRIPS;
        let n = cap + 500;
        // Interleaved: even ids are midpoints, odd ids are vertices.
        let grips: Vec<GripDef> = (0..n).map(|id| test_grip(id, id % 2 == 0)).collect();
        let handles: Vec<Handle> = (0..n as u64).map(|k| Handle::new(k + 1)).collect();
        let (grips, handles) = super::apply_grip_budget(grips, handles);
        assert_eq!(grips.len(), cap);
        assert_eq!(handles.len(), grips.len());
        // Fewer vertices than the cap: every vertex grip survives, midpoints
        // fill the remainder — no vertex is sacrificed for a midpoint.
        let kept_vertices: Vec<usize> = grips
            .iter()
            .filter(|grip| !grip.is_midpoint)
            .map(|grip| grip.id)
            .collect();
        let all_vertices: Vec<usize> = (0..n).filter(|id| id % 2 == 1).collect();
        assert_eq!(
            kept_vertices, all_vertices,
            "no vertex grip may be sacrificed for a midpoint",
        );
        let ids: Vec<usize> = grips.iter().map(|grip| grip.id).collect();
        assert!(ids.is_sorted(), "retained grips must keep entity order");
        for (grip, handle) in grips.iter().zip(handles.iter()) {
            assert_eq!(*handle, Handle::new(grip.id as u64 + 1));
        }

        // Vertices alone past the cap: the tail is truncated deterministically.
        let over = cap + 100;
        let grips: Vec<GripDef> = (0..over).map(|id| test_grip(id, false)).collect();
        let handles: Vec<Handle> = (0..over as u64).map(|k| Handle::new(k + 1)).collect();
        let (grips, handles) = super::apply_grip_budget(grips, handles);
        assert_eq!(grips.len(), cap);
        assert_eq!(handles.len(), grips.len());
        assert!(
            grips.iter().zip(0..cap).all(|(grip, id)| grip.id == id),
            "vertex overflow must keep the first `cap` grips in entity order",
        );
        for (grip, handle) in grips.iter().zip(handles.iter()) {
            assert_eq!(*handle, Handle::new(grip.id as u64 + 1));
        }
    }

    #[test]
    fn grip_budget_boundary_lengths() {
        let cap = crate::app::settings::MAX_SELECTED_GRIPS;

        // Empty vec passthrough.
        let (grips, handles) = super::apply_grip_budget(Vec::new(), Vec::new());
        assert!(grips.is_empty());
        assert!(handles.is_empty());

        // len == cap passthrough: content untouched.
        let grips: Vec<GripDef> = (0..cap).map(|id| test_grip(id, id % 2 == 0)).collect();
        let handles: Vec<Handle> = (0..cap as u64).map(|k| Handle::new(k + 1)).collect();
        let (kept_grips, kept_handles) = super::apply_grip_budget(grips, handles);
        assert_eq!(kept_grips.len(), cap);
        assert_eq!(kept_handles.len(), cap);
        assert!(
            kept_grips
                .iter()
                .zip(0..cap)
                .all(|(grip, id)| grip.id == id),
            "at exactly the cap every grip must survive in order",
        );
        for (grip, handle) in kept_grips.iter().zip(kept_handles.iter()) {
            assert_eq!(*handle, Handle::new(grip.id as u64 + 1));
        }

        // len == cap + 1 truncates to cap.
        let over = cap + 1;
        let grips: Vec<GripDef> = (0..over).map(|id| test_grip(id, false)).collect();
        let handles: Vec<Handle> = (0..over as u64).map(|k| Handle::new(k + 1)).collect();
        let (kept_grips, kept_handles) = super::apply_grip_budget(grips, handles);
        assert_eq!(kept_grips.len(), cap);
        assert_eq!(kept_handles.len(), cap);
        assert!(
            kept_grips
                .iter()
                .zip(0..cap)
                .all(|(grip, id)| grip.id == id),
            "one over the cap must drop exactly the tail grip",
        );
    }

    #[test]
    fn a_selection_past_the_limit_gets_no_grips() {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;

        let select_n = |n: usize, limit: Option<i32>| -> usize {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            if let Some(limit) = limit {
                app.prefs.grip_object_limit = limit;
            }
            let i = app.active_tab;
            let handles: Vec<_> = (0..n)
                .map(|k| {
                    let x = k as f64;
                    app.tabs[i]
                        .scene
                        .add_entity(EntityType::Line(Line::from_points(
                            Vector3::new(x, 0.0, 0.0),
                            Vector3::new(x + 1.0, 1.0, 0.0),
                        )))
                })
                .collect();
            for handle in handles {
                app.tabs[i].scene.select_entity(handle, false);
            }
            app.refresh_selected_grips();
            app.tabs[i].selected_grips.len()
        };

        assert!(
            select_n(
                crate::app::settings::DEFAULT_GRIP_OBJECT_LIMIT as usize,
                None
            ) > 0,
            "a selection at the limit must still show its grips",
        );
        assert_eq!(
            select_n(
                crate::app::settings::DEFAULT_GRIP_OBJECT_LIMIT as usize + 1,
                None
            ),
            0,
            "one past the limit must show none at all",
        );
    }

    /// The ViewCube, the UCS icon and selection cycling all have commands and
    /// status-bar pills, but their values lived only on the app struct: turn
    /// the ViewCube off, restart, and it came straight back. Nothing failed —
    /// the setting simply evaporated — which is exactly the kind of thing a
    /// round-trip test catches and a person does not.
    #[test]
    fn the_view_toggles_survive_a_save_and_load() {
        let mut app = OpenCADStudio::new_for_test();
        app.prefs.show_viewcube = false;
        app.prefs.show_ucs_icon = false;
        app.prefs.ucs_icon_at_origin = false;
        app.selection_ui.selection_cycling = 2;

        let saved = app.current_settings();
        let mut restored = OpenCADStudio::new_for_test();
        restored.apply_settings(&saved);

        assert!(!restored.prefs.show_viewcube, "the ViewCube must stay off");
        assert!(!restored.prefs.show_ucs_icon);
        assert!(!restored.prefs.ucs_icon_at_origin);
        assert_eq!(restored.selection_ui.selection_cycling, 2);
    }

    /// The Options card writes these four straight onto the app and relies on
    /// the snapshot/restore pair to carry them across a restart. Three of them
    /// had no UI until now and so no reason for anyone to notice if the pair
    /// missed one.
    #[test]
    fn the_selection_settings_survive_a_save_and_load() {
        let mut app = OpenCADStudio::new_for_test();
        app.prefs.pick_add = false;
        app.pick_drag_mode = 1;
        app.prefs.pick_auto = 1;
        app.prefs.pick_box = 11;
        app.prefs.grip_object_limit = 0;

        let saved = app.current_settings();
        let mut restored = OpenCADStudio::new_for_test();
        restored.apply_settings(&saved);

        assert!(!restored.prefs.pick_add);
        assert_eq!(restored.pick_drag_mode, 1);
        assert_eq!(restored.prefs.pick_auto, 1);
        assert_eq!(restored.prefs.pick_box, 11);
        assert_eq!(
            restored.prefs.grip_object_limit, 0,
            "zero is a real value here, not an unset field",
        );
    }

    /// `GRIPOBJLIMIT 0` means no limit, and the old comparison — a bare `>`
    /// against the stored number — could not express that: zero would have
    /// suppressed every grip instead of allowing all of them.
    #[test]
    fn a_limit_of_zero_means_no_limit() {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.prefs.grip_object_limit = 0;
        let i = app.active_tab;
        let over = crate::app::settings::DEFAULT_GRIP_OBJECT_LIMIT as usize * 3;
        let handles: Vec<_> = (0..over)
            .map(|k| {
                let x = k as f64;
                app.tabs[i]
                    .scene
                    .add_entity(EntityType::Line(Line::from_points(
                        Vector3::new(x, 0.0, 0.0),
                        Vector3::new(x + 1.0, 1.0, 0.0),
                    )))
            })
            .collect();
        for handle in handles {
            app.tabs[i].scene.select_entity(handle, false);
        }
        app.refresh_selected_grips();
        assert!(
            !app.tabs[i].selected_grips.is_empty(),
            "zero must read as unlimited, not as a limit of none",
        );
    }
}

mod aggregation_tests {
    use super::*;
    use document::EntityType;

    fn line(layer: &str, color: i16) -> EntityType {
        let mut line = document::entities::line::Line::default();
        line.common.layer = layer.to_string();
        line.common.color = document::types::Color::from_index(color);
        EntityType::Line(line)
    }

    fn row<'a>(
        sections: &'a [crate::scene::model::object::PropSection],
        field: &str,
    ) -> Option<&'a crate::scene::model::object::Property> {
        sections
            .iter()
            .flat_map(|section| section.props.iter())
            .find(|property| property.field == field)
    }

    #[test]
    fn shared_values_survive_the_fold_and_differing_ones_do_not() {
        let entities = [line("WALLS", 1), line("WALLS", 3), line("WALLS", 1)];
        let selected: Vec<(Handle, &EntityType)> = entities
            .iter()
            .enumerate()
            .map(|(i, entity)| (Handle::new(i as u64 + 1), entity))
            .collect();

        let sections = aggregate_sections(&selected, &[]);
        assert!(!sections.is_empty(), "three lines share their layer rows");

        // A colour the entities disagree on has its own variant rather than
        // the text label, so the two rows are checked on their own terms.
        let layer = row(&sections, "layer").expect("a layer row");
        assert!(
            format!("{:?}", layer.value).contains("WALLS"),
            "one layer across all three: {:?}",
            layer.value,
        );
        let color = row(&sections, "color").expect("a color row");
        assert!(
            format!("{:?}", color.value).contains("Varies"),
            "two colours across three lines: {:?}",
            color.value,
        );
    }

    // One entity folds to its own properties, and the fold must not depend on
    // there being a second one to merge against.
    #[test]
    fn a_single_entity_aggregates_to_its_own_rows() {
        let entity = line("WALLS", 1);
        let selected = [(Handle::new(1), &entity)];
        let sections = aggregate_sections(&selected, &[]);
        let layer = row(&sections, "layer").expect("a layer row");
        assert!(format!("{:?}", layer.value).contains("WALLS"));
    }

    // The colour, linetype and lineweight lists beside it do the same (#6167):
    // they kept the value of whatever was selected before.
    #[test]
    fn a_selection_that_differs_shows_varies_in_the_toolbar_property_lists() {
        use document::types::{Color, LineWeight};
        let mut app = crate::app::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut add = |color: i16, linetype: &str, weight: i16| {
            let mut entity = line("0", color);
            entity.common_mut().linetype = linetype.into();
            entity.common_mut().line_weight = LineWeight::Value(weight);
            app.tabs[i].scene.add_entity(entity)
        };
        let (a, b) = (add(1, "ByLayer", 25), add(2, "Continuous", 50));
        app.tabs[i].scene.select_entity(a, true);
        app.sync_ribbon_from_selection();
        assert_eq!(app.ribbon.active_color, Some(Color::Index(1)));
        assert_eq!(app.ribbon.active_lineweight, Some(LineWeight::Value(25)));
        app.tabs[i].scene.select_entity(b, false);
        app.sync_ribbon_from_selection();
        assert_eq!(app.ribbon.active_color, None);
        assert_eq!(app.ribbon.active_linetype, "*VARIES*");
        assert_eq!(app.ribbon.active_lineweight, None);
        // One value for all of them, and they show it. A pick goes to the
        // objects of the Properties panel, which follows the selection.
        app.refresh_properties();
        assert_eq!(app.ribbon.active_color, None);
        let _ = app.on_ribbon_color_changed(Color::Index(3));
        app.sync_ribbon_from_selection();
        assert_eq!(app.ribbon.active_color, Some(Color::Index(3)));
        assert_eq!(app.ribbon.active_lineweight, None);
        // Nothing selected: what new objects get.
        app.tabs[i].scene.session.deselect_all();
        app.sync_ribbon_from_selection();
        assert_eq!(app.ribbon.active_color, Some(Color::ByLayer));
        assert_eq!(app.ribbon.active_linetype, "ByLayer");
    }

    // The lists under the panel's title: a transparency picked there goes to
    // the selected objects, or to new ones (#6168).
    #[test]
    fn the_ribbon_shows_and_sets_the_transparency_and_the_plot_style() {
        use crate::ui::message::Message;
        use crate::ui::properties::PropMsg;
        let mut app = crate::app::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let a = app.tabs[i].scene.add_entity(line("0", 1));
        let b = app.tabs[i].scene.add_entity(line("0", 1));
        let pick = |app: &mut crate::app::OpenCADStudio, field, value: &str| {
            let _ = app.update(Message::Prop(PropMsg::GeomChoiceChanged {
                field,
                value: value.into(),
            }));
            app.sync_ribbon_from_selection();
        };
        app.refresh_properties();
        pick(&mut app, "transparency", "30");
        assert_eq!(app.ribbon.transparency, "30");
        app.tabs[i].scene.select_entity(a, true);
        app.refresh_properties();
        assert_eq!(app.ribbon.transparency, "ByLayer");
        pick(&mut app, "transparency", "50");
        assert_eq!(app.ribbon.transparency, "50");
        app.tabs[i].scene.select_entity(b, false);
        app.refresh_properties();
        assert_eq!(app.ribbon.transparency, "*VARIES*");
        // A drawing that plots by colour has no style to choose.
        app.tabs[i].scene.session.document.header.plotstyle_mode = true;
        app.refresh_properties();
        assert_eq!(app.ribbon.plot_style, ("ByColor".to_string(), Vec::new()));
        app.tabs[i].scene.session.document.header.plotstyle_mode = false;
        app.refresh_properties();
        assert_eq!(app.ribbon.plot_style.0, "ByLayer");
        pick(&mut app, "plot_style", "ByBlock");
        assert_eq!(app.ribbon.plot_style.0, "ByBlock");
    }

    // Objects on two layers: the toolbar layer combo shows *VARIES* instead of
    // showing the current layer (0) as if both were on it.
    #[test]
    fn a_selection_on_two_layers_shows_varies_in_the_toolbar_layer_combo() {
        let mut app = crate::app::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        assert!(!app.tabs[i].is_start);
        let a = app.tabs[i].scene.add_entity(line("WALLS", 1));
        let b = app.tabs[i].scene.add_entity(line("DOORS", 1));
        app.tabs[i].scene.select_entity(a, true);
        app.sync_ribbon_from_selection();
        assert_eq!(app.ribbon.active_layer, "WALLS");
        app.tabs[i].scene.select_entity(b, false);
        app.sync_ribbon_from_selection();
        assert_eq!(app.ribbon.active_layer, "*VARIES*");
        // Back to one layer, and to nothing selected: the current layer.
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(b, true);
        app.sync_ribbon_from_selection();
        assert_eq!(app.ribbon.active_layer, "DOORS");
        app.tabs[i].scene.session.deselect_all();
        app.sync_ribbon_from_selection();
        assert_eq!(app.ribbon.active_layer, "0");
    }
}

mod arrow_tip_grips_tests {
    use crate::app::OpenCADStudio;
    use document::{
        entities::{Dimension, DimensionLinear},
        types::Vector3,
        EntityType,
    };
    use glam::DVec3;

    #[test]
    fn automatic_text_correction_preserves_arrow_tips() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let mut d = DimensionLinear::horizontal(
            Vector3::new(10.0, 10.0, 0.0),
            Vector3::new(30.0, 10.0, 0.0),
        );
        d.definition_point = Vector3::new(10.0, 20.0, 0.0);
        let dim = Dimension::Linear(d);
        let text = crate::entities::dimension::dimension_text_grip_position(
            &dim,
            &app.tabs[i].scene.session.document,
            app.tabs[i].scene.display_settings.annotation_scale as f64,
        )
        .expect("automatic text placement");
        let handle = app.tabs[i]
            .scene
            .add_entity(EntityType::Dimension(Box::new(dim)));
        app.tabs[i].scene.session.selection_set.selected.insert(handle);
        app.refresh_selected_grips();
        let grips = &app.tabs[i].selected_grips;
        assert_eq!(
            grips.len(),
            5,
            "selected dimension must retain both arrow-tip grips (one middle grip: the text)"
        );
        let text_grip = grips.iter().find(|g| g.id == 3).unwrap();
        assert!(text_grip.world.distance(DVec3::new(text.x, text.y, text.z)) < 1e-9);
        assert!(!text_grip.is_midpoint);
        for (id, x) in [(4, 10.0), (5, 30.0)] {
            let grip = grips.iter().find(|g| g.id == id).unwrap();
            assert!(grip.world.distance(DVec3::new(x, 20.0, 0.0)) < 1e-9);
            assert!(grip.is_midpoint);
        }
    }
}

mod custom_class_title_tests {
    // Plugin-declared class labels (API v10) qualify the single-entity panel
    // title as "<Label> (<Native>)" only while a declaring plugin is loaded.
    // The test harness never loads plugins, so the observable behavior here is
    // the gating: an entity stamped with a perfect identity record (registered
    // app, class-prefix key) still shows today's exact native title. The
    // "<Label> (<Native>)" form itself is covered by
    // plugin::entity_labels::display_type_title, and the live-manager
    // filtering by plugin::process::manager tests.
    use crate::app::OpenCADStudio;

    #[test]
    fn single_entity_title_stays_native_without_a_loaded_plugin() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let mut entity = document::EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(1.0, 0.0, 0.0),
        ));
        let mut record = document::xdata::ExtendedDataRecord::new("CVIFC");
        record.add_value(document::xdata::XDataValue::String(
            "CVIFC-CLASS:LINE".to_string(),
        ));
        entity.common_mut().extended_data.add_record(record);
        let handle = app.tabs[i].scene.add_entity(entity);

        let source = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .expect("committed line");
        let (_, title) = app.entity_property_sections(i, handle, source, &Vec::new(), None, 0);
        assert_eq!(title, "Line");
    }
}

mod polyline_total_tests {
    use super::aggregate_sections;
    use document::entities::LwPolyline;
    use document::types::Vector2;
    use document::{EntityType, Handle};

    fn square(x: f64, side: f64) -> EntityType {
        let mut pline = LwPolyline::from_points(vec![
            Vector2::new(x, 0.0),
            Vector2::new(x + side, 0.0),
            Vector2::new(x + side, side),
            Vector2::new(x, side),
        ]);
        pline.close();
        EntityType::LwPolyline(pline)
    }

    fn row(sections: &[crate::scene::model::object::PropSection], field: &str) -> Option<String> {
        sections.iter().flat_map(|s| &s.props).find(|p| p.field == field).map(|p| match &p.value {
            crate::scene::model::object::PropValue::ReadOnly(v) => v.clone(),
            other => panic!("{field}: {other:?}"),
        })
    }

    /// #3528: several polylines show their summed area and length.
    #[test]
    fn several_polylines_show_their_total_area_and_length() {
        let (a, b) = (square(0.0, 2.0), square(10.0, 3.0));
        let selected = [(Handle::new(1), &a), (Handle::new(2), &b)];
        let sections = aggregate_sections(&selected, &[]);
        assert_eq!(row(&sections, "total_area"), Some(crate::entities::common::format_area(13.0)));
        assert_eq!(row(&sections, "total_length"), Some(crate::entities::common::format_length(20.0)));
        // One polyline has no totals.
        assert_eq!(row(&aggregate_sections(&selected[..1], &[]), "total_area"), None);
    }

    /// #5004: several 2D polylines (spline-fit ones are 2D polylines) show
    /// their summed area and length too.
    #[test]
    fn several_2d_polylines_show_their_total_area_and_length() {
        use document::entities::{Polyline2D, Vertex2D};
        use document::types::Vector3;
        let square2d = |x: f64, side: f64| {
            let mut pline = Polyline2D::new();
            for (vx, vy) in [(x, 0.0), (x + side, 0.0), (x + side, side), (x, side)] {
                pline.add_vertex(Vertex2D::new(Vector3::new(vx, vy, 0.0)));
            }
            pline.close();
            EntityType::Polyline2D(Box::new(pline))
        };
        let (a, b) = (square2d(0.0, 2.0), square2d(10.0, 3.0));
        let selected = [(Handle::new(1), &a), (Handle::new(2), &b)];
        let sections = aggregate_sections(&selected, &[]);
        assert_eq!(row(&sections, "total_area"), Some(crate::entities::common::format_area(13.0)));
        assert_eq!(row(&sections, "total_length"), Some(crate::entities::common::format_length(20.0)));
    }
}

mod layer_order_tests {
    use super::property_layer_names_ordered;

    fn doc_with(names: &[&str]) -> document::Document {
        let mut doc = document::Document::new();
        for name in names {
            doc.layers.add(document::tables::Layer::new(*name)).unwrap();
        }
        doc
    }

    #[test]
    fn stale_and_repeated_manager_rows_do_not_change_the_layer_list() {
        let doc = doc_with(&["Road|Z", "Road|a", "Walls", "*SYSTEM"]);
        let names = property_layer_names_ordered(
            &doc,
            ["gone", "walls", "Road|Z", "Road|Z", "*SYSTEM", "Walls"],
        );
        assert_eq!(&names[..2], ["Road|Z", "Walls"]);
        let mut expected = property_layer_names_ordered(&doc, []);
        expected.retain(|name| name != "Road|Z" && name != "Walls");
        assert_eq!(&names[2..], expected);
    }

    #[test]
    fn sidebar_layers_follow_the_layer_manager_then_name() {
        let doc = doc_with(&["walls", "Doors", "*ADSK_SYSTEM", "1-Grid", "dims"]);
        // Without the manager's rows: by name, case-insensitive, no `*` layers.
        let by_name = property_layer_names_ordered(&doc, std::iter::empty());
        let mut expected: Vec<String> = doc
            .layers
            .iter()
            .map(|l| l.name.clone())
            .filter(|n| !n.starts_with('*'))
            .collect();
        expected.sort_by_key(|n| n.to_lowercase());
        assert_eq!(by_name, expected);
        assert!(by_name.iter().position(|n| n == "1-Grid") < by_name.iter().position(|n| n == "Doors"));
        assert!(by_name.iter().position(|n| n == "dims") < by_name.iter().position(|n| n == "Doors"));

        // The manager's order wins; layers it has not listed follow by name.
        let ordered = property_layer_names_ordered(&doc, ["walls", "gone", "1-Grid"]);
        assert_eq!(&ordered[..2], ["walls", "1-Grid"]);
        let tail = &ordered[2..];
        let mut tail_sorted = tail.to_vec();
        tail_sorted.sort_by_key(|n| n.to_lowercase());
        assert_eq!(tail, tail_sorted.as_slice());
        assert!(!ordered.iter().any(|n| n.starts_with('*') || n == "gone"));
    }
}

mod selection_group_tests {
    use super::build_selection_groups;
    use document::entities::{Circle, Line, LwPolyline};
    use document::{EntityType, Handle};

    fn labels(entities: &[EntityType]) -> Vec<String> {
        let selected: Vec<_> = entities.iter().zip(1..).map(|(e, n)| (Handle::new(n), e)).collect();
        build_selection_groups(&selected).into_iter().map(|group| group.label).collect()
    }

    /// Objects of one type show that type, not "All" (#6550).
    #[test]
    fn all_stands_before_the_types_only_when_there_are_several() {
        let line = || EntityType::Line(Line::new());
        let polyline = EntityType::LwPolyline(LwPolyline::new());
        assert_eq!(labels(&[line(), line()]), ["Line (2)"]);
        assert_eq!(
            labels(&[line(), EntityType::Circle(Circle::new()), polyline, line()]),
            ["All (4)", "Circle (1)", "Line (2)", "Polyline (1)"]
        );
    }

    /// The type of the first two lines does not stay picked when other
    /// objects join them.
    #[test]
    fn a_type_nobody_picked_does_not_narrow_the_next_selection() {
        let mut app = crate::app::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let a = scene.add_entity(EntityType::Line(Line::new()));
        let b = scene.add_entity(EntityType::Line(Line::new()));
        let c = scene.add_entity(EntityType::Circle(Circle::new()));
        let mut shown = |handles: &[Handle]| {
            app.tabs[i].scene.replace_selection(handles.iter().copied().collect());
            app.refresh_properties();
            app.tabs[i].properties.selected_group.as_ref().map(|group| group.label.clone())
        };
        assert_eq!(shown(&[a, b]).as_deref(), Some("Line (2)"));
        assert_eq!(shown(&[a, b, c]).as_deref(), Some("All (3)"));
    }
}
