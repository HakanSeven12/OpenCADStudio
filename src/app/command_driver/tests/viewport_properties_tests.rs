// A layout viewport's standard scale and display lock are driven from its
// Properties rows; the annotation scale is reported there too.
mod viewport_properties_tests {
    use super::super::*;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;


    /// The Custom scale and Named View rows leave the layout's own sheet
    /// viewport alone too: no undo step is kept, the drawing stays unchanged
    /// and the command line says why.
    #[test]
    fn the_custom_scale_and_named_view_rows_leave_the_sheet_viewport_alone() {
        let mut app = OpenCADStudio::new_for_test();
        let sheet = sheet_viewport_picked_alone(&mut app);
        let i = app.active_tab;
        let before = scale_and_view(&app, sheet);
        let undo_before = app.tabs[i].history.undo_stack.len();

        let _ = app
            .set_property_value(row(&app, "vscale"), &serde_json::json!("0.5"))
            .unwrap();
        app.finish_pending_history(i);
        assert_eq!(scale_and_view(&app, sheet), before, "the sheet viewport keeps its scale");
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("Select a viewport"),
            "{:?}",
            app.command_line.last_error
        );

        app.command_line.last_error = None;
        let _ = app
            .set_property_value(row(&app, "vp_named_view"), &serde_json::json!("Plan"))
            .unwrap();
        app.finish_pending_history(i);
        assert_eq!(scale_and_view(&app, sheet), before, "the sheet viewport keeps its view");
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("No editable objects selected."),
            "{:?}",
            app.command_line.last_error
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before, "no undo step is kept");
        assert!(!app.tabs[i].dirty, "the drawing stays unchanged");
    }


    /// The layout's own sheet viewport, picked alone, with its Properties
    /// shown; nothing waits in the undo history and the drawing counts as
    /// saved.
    fn sheet_viewport_picked_alone(app: &mut OpenCADStudio) -> document::Handle {
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let sheet = {
            let scene = &mut app.tabs[i].scene;
            scene.session.document.add_layout("Sheet").unwrap();
            scene.set_current_layout("Sheet".into());
            crate::scene::annotative::ensure_scale_object(
                &mut scene.session.document,
                &Scale::new("1:50", 1.0, 50.0),
            );
            let mut plan = document::tables::View::new("Plan");
            plan.target = document::types::Vector3::new(500.0, 300.0, 0.0);
            plan.height = 40.0;
            scene.session.document.views.add_or_replace(plan);
            scene.bump_geometry();
            scene.current_layout_sheet_viewport_handle()
        };
        assert!(sheet.is_valid(), "a new layout has its own sheet viewport");
        app.tabs[i].scene.select_entity(sheet, true);
        app.tabs[i].selected_handle = Some(sheet);
        app.refresh_properties();
        app.finish_pending_history(i);
        app.tabs[i].dirty = false;
        sheet
    }

    /// A viewport's custom scale, view height and view target.
    fn scale_and_view(app: &OpenCADStudio, handle: document::Handle) -> (f64, f64, f64, f64) {
        match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
            Some(EntityType::Viewport(viewport)) => (
                viewport.custom_scale,
                viewport.view_height,
                viewport.view_target.x,
                viewport.view_target.y,
            ),
            _ => panic!("the sheet viewport stays a Viewport"),
        }
    }

    /// The Standard scale row leaves the layout's own sheet viewport alone: it
    /// keeps the scale it stores, no undo step is kept, the drawing stays
    /// unchanged and the command line says why.
    #[test]
    fn the_standard_scale_row_leaves_the_sheet_viewport_alone() {
        let mut app = OpenCADStudio::new_for_test();
        let sheet = sheet_viewport_picked_alone(&mut app);
        let i = app.active_tab;
        let before = scale_and_view(&app, sheet);
        let undo_before = app.tabs[i].history.undo_stack.len();

        let _ = app
            .set_property_value(row(&app, "vscale_std"), &serde_json::json!("1:50"))
            .unwrap();
        app.finish_pending_history(i);

        assert_eq!(scale_and_view(&app, sheet), before, "the sheet viewport keeps its scale");
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before, "no undo step is kept");
        assert!(!app.tabs[i].dirty, "the drawing stays unchanged");
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("Select a viewport"),
            "{:?}",
            app.command_line.last_error
        );
    }

    fn row(app: &OpenCADStudio, field: &str) -> crate::scene::model::object::Property {
        app.tabs[app.active_tab]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find(|property| property.field == field)
            .unwrap_or_else(|| panic!("the {field} row is in Properties"))
            .clone()
    }

    #[test]
    fn a_viewport_scale_and_lock_follow_its_properties_rows() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        {
            let scene = &mut app.tabs[i].scene;
            scene.session.document.add_layout("Sheet").unwrap();
            scene.set_current_layout("Sheet".into());
            let mut viewport = Viewport::new();
            viewport.id = 2;
            viewport.width = 100.0;
            viewport.height = 50.0;
            viewport.view_height = 1000.0;
            viewport.turn_on();
            scene.add_entity(EntityType::Viewport(Box::new(viewport)));
            for name in ["1:100", "1:50", "1:200"] {
                crate::scene::annotative::ensure_scale_object(
                    &mut scene.session.document,
                    &Scale::new(name.into(), 1.0, 100.0),
                );
            }
        }
        let handle = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                EntityType::Viewport(viewport) if viewport.id == 2 => Some(viewport.common.handle),
                _ => None,
            })
            .unwrap();
        app.tabs[i].scene.select_entity(handle, true);
        app.tabs[i].selected_handle = Some(handle);
        app.refresh_properties();

        assert!(matches!(
            row(&app, "vscale_std").value,
            crate::scene::model::object::PropValue::Choice { .. }
        ));
        assert!(matches!(
            row(&app, "vp_anno_scale").value,
            crate::scene::model::object::PropValue::ReadOnly(_)
        ));
        assert!(matches!(
            row(&app, "vp_locked").value,
            crate::scene::model::object::PropValue::BoolToggle { .. }
        ));

        let _ = app
            .set_property_value(row(&app, "vscale_std"), &serde_json::json!("1:100"))
            .unwrap();
        app.finish_pending_history(i);
        let document::EntityType::Viewport(before) =
            app.tabs[i].scene.session.document.get_entity(handle).unwrap()
        else {
            panic!("the viewport stays a Viewport")
        };
        let before_scale = before.custom_scale;
        let _ = app
            .set_property_value(row(&app, "vscale_std"), &serde_json::json!("1:50"))
            .unwrap();
        app.finish_pending_history(i);

        let document::EntityType::Viewport(viewport) =
            app.tabs[i].scene.session.document.get_entity(handle).unwrap()
        else {
            panic!("the viewport stays a Viewport")
        };
        assert!(
            (viewport.custom_scale - before_scale).abs() > 1e-6,
            "the typed standard scale reached the viewport: {before_scale} -> {}",
            viewport.custom_scale
        );
        let chosen_scale = viewport.custom_scale;

        let _ = app
            .set_property_value(row(&app, "vp_locked"), &serde_json::json!(true))
            .unwrap();
        app.finish_pending_history(i);
        let document::EntityType::Viewport(locked) =
            app.tabs[i].scene.session.document.get_entity(handle).unwrap()
        else {
            panic!("the viewport stays a Viewport")
        };
        assert!(locked.status.locked, "the Display locked row locked the viewport");

        let _ = app
            .set_property_value(row(&app, "vscale_std"), &serde_json::json!("1:200"))
            .unwrap();
        app.finish_pending_history(i);
        let document::EntityType::Viewport(after) =
            app.tabs[i].scene.session.document.get_entity(handle).unwrap()
        else {
            panic!("the viewport stays a Viewport")
        };
        assert!(
            (after.custom_scale - chosen_scale).abs() < 1e-6,
            "a locked viewport refuses a new scale"
        );
    }

    /// The Standard scale row lists the drawing's own scales and names the
    /// chosen one in the drawing's units: 1:500 in a drawing in metres read
    /// "2:1", the bare factor to a sheet in millimetres.
    #[test]
    fn the_standard_scale_row_names_the_scale_in_the_drawings_units() {
        use crate::scene::model::object::PropValue;

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle = {
            let scene = &mut app.tabs[i].scene;
            scene.session.document.header.insertion_units = 6;
            scene.session.document.add_layout("Sheet").unwrap();
            scene.set_current_layout("Sheet".into());
            for (name, drawing) in [("1:500", 500.0), ("Site plan", 0.8)] {
                crate::scene::annotative::ensure_scale_object(
                    &mut scene.session.document,
                    &Scale::new(name, 1.0, drawing),
                );
            }
            let mut viewport = Viewport::new();
            viewport.id = 2;
            viewport.width = 100.0;
            viewport.height = 50.0;
            viewport.view_height = 70.0;
            viewport.turn_on();
            scene.add_entity(EntityType::Viewport(Box::new(viewport)))
        };
        app.tabs[i].scene.select_entity(handle, true);
        app.tabs[i].selected_handle = Some(handle);
        app.refresh_properties();

        let section = |field: &str| {
            app.tabs[i]
                .properties
                .sections
                .iter()
                .position(|section| section.props.iter().any(|property| property.field == field))
        };
        assert!(section("frozen_layers").is_some());
        assert_eq!(section("frozen_layers"), section("vp_layer_overrides"));

        for name in ["1:500", "Site plan"] {
            let _ = app
                .set_property_value(row(&app, "vscale_std"), &serde_json::json!(name))
                .unwrap();
            app.finish_pending_history(i);
            app.refresh_properties();
            let PropValue::Choice { selected, options } = row(&app, "vscale_std").value else {
                panic!("the row is a list")
            };
            assert_eq!(selected, name);
            assert!(options.iter().any(|option| option == "Site plan"), "{options:?}");
        }
    }
}
