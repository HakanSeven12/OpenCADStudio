use super::super::super::*;
use super::all_output;

#[test]
fn scale_list_reports_ratio_and_in_use_count() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("SCALELISTEDIT ADD 1:75");
    let _ = app.run_command_line("CANNOSCALE 1:75");
    let _ = app.run_command_line("SCALELISTEDIT LIST");
    let output = all_output(&app);
    assert!(output.contains("1:75"), "{output}");
    assert!(output.contains("in use: 0"), "{output}");
    assert!(output.contains("(current)"), "{output}");
}

/// `SCALELISTEDIT ADD <name> <ratio>` adds a scale under its own name;
/// the ratio alone still names the scale after itself.
#[test]
fn scale_list_add_takes_a_name_before_the_ratio() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("SCALELISTEDIT ADD Site_plan 1:500");
    let _ = app.run_command_line("SCALELISTEDIT ADD 1:75");
    let scales = app.tabs[app.active_tab].scene.scale_list();
    let names: Vec<&str> = scales.iter().map(|(name, ..)| name.as_str()).collect();
    assert!(names.contains(&"Site_plan"), "{names:?}");
    assert!(names.contains(&"1:75"), "{names:?}");
    let _ = app.run_command_line("CANNOSCALE Site_plan");
    let _ = app.run_command_line("SCALELISTEDIT LIST");
    let output = all_output(&app);
    assert!(
        output.contains("Site_plan  factor=0.002000  in use: 0  (current)"),
        "{output}"
    );
    let _ = app.run_command_line("SCALELISTEDIT ADD Site_plan 1:500");
    assert!(all_output(&app).contains("Scale Site_plan already exists."));
}

#[test]
fn deleting_the_current_scale_is_refused() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("SCALELISTEDIT ADD 1:75");
    let _ = app.run_command_line("CANNOSCALE 1:75");
    let _ = app.run_command_line("SCALELISTEDIT DELETE 1:75");
    let output = all_output(&app);
    assert!(output.contains("Cannot delete the current annotation scale"));
    assert_eq!(
        app.tabs[app.active_tab]
            .scene
            .session.document
            .header
            .current_annotation_scale,
        "1:75"
    );
}

/// Deleting every unused scale at the -SCALELISTEDIT prompt keeps the
/// scale a viewport keeps as its annotation scale.
#[test]
fn deleting_every_unused_scale_keeps_the_one_a_viewport_keeps() {
    use crate::command::StepInput;
    use crate::scene::annotative::ensure_scale_object;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    {
        let document = &mut app.tabs[i].scene.session.document;
        let mut viewport = Viewport::new();
        viewport.id = 2;
        viewport.width = 100.0;
        viewport.height = 100.0;
        viewport.view_height = 5000.0;
        let viewport = document
            .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Layout1")
            .unwrap();
        let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
        ensure_scale_object(document, &Scale::new("1:20", 1.0, 20.0));
        document.set_viewport_annotation_scale(viewport, at_50);
    }

    let _ = app.run_command_line("-SCALELISTEDIT");
    for answer in ["D", "*", "E"] {
        let _ = app.feed_command(StepInput::Text(answer.to_string()));
    }
    let session = &app.tabs[i].scene.session;
    assert!(session.scale_object_handle("1:20").is_none(), "the unused scale goes");
    assert!(
        session.scale_object_handle("1:50").is_some(),
        "the scale the viewport keeps stays"
    );
}

#[test]
fn an_unused_scale_can_be_deleted_and_disappears_from_the_list() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("SCALELISTEDIT ADD 1:75");
    let _ = app.run_command_line("SCALELISTEDIT DELETE 1:75");
    let _ = app.run_command_line("SCALELISTEDIT LIST");
    let output = all_output(&app);
    assert!(output.contains("Removed annotation scale 1:75"), "{output}");
    assert!(!output.contains("1:75  factor"), "{output}");
}

/// SCALELISTEDIT DELETE keeps a scale a viewport keeps as its annotation
/// scale, here the sheet's own, and says why; FORCE still removes it.
#[test]
fn deleting_a_scale_the_sheet_keeps_needs_force() {
    use crate::scene::annotative::ensure_scale_object;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    {
        let document = &mut app.tabs[i].scene.session.document;
        let mut sheet = Viewport::new();
        sheet.id = 1;
        sheet.width = 420.0;
        sheet.height = 297.0;
        sheet.view_height = 297.0;
        let sheet = document
            .add_entity_to_layout(EntityType::Viewport(Box::new(sheet)), "Layout1")
            .unwrap();
        let at_75 = ensure_scale_object(document, &Scale::new("1:75", 1.0, 75.0));
        document.set_viewport_annotation_scale(sheet, at_75);
    }

    let _ = app.run_command_line("SCALELISTEDIT DELETE 1:75");
    assert!(
        app.tabs[i].scene.session.scale_object_handle("1:75").is_some(),
        "the scale the sheet keeps stays in the list"
    );
    let output = all_output(&app);
    assert!(output.contains("1 viewport(s) keep it"), "{output}");

    let _ = app.run_command_line("SCALELISTEDIT DELETE FORCE 1:75");
    assert!(
        app.tabs[i].scene.session.scale_object_handle("1:75").is_none(),
        "FORCE still removes it"
    );
}
