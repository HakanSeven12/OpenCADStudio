//! A command that asks for one kind of object says why another one is refused.

use super::super::*;
use document::EntityType;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("POINT 5,0");
    let i = app.active_tab;
    if app.tabs[i].active_cmd.is_some() {
        let _ = app.feed_command(StepInput::Escape);
    }
    app
}

#[test]
fn an_unsuitable_object_is_refused_with_a_reason() {
    let mut silent = Vec::new();
    for words in [
        "PEDIT",
        "SPLINEDIT",
        "LENGTHEN",
        "LENGTHEN DE 5",
        "LENGTHEN DY",
        "DIVIDE",
        "MEASURE",
        "FILLET",
        "FILLET P",
        "BLEND",
        "EXTRIM",
        "DIMRADIUS",
        "DIMDIAMETER",
        "DIMJOGGED",
        "DIMARC",
        "DIMBASELINE",
        "DIMCONTINUE",
    ] {
        let mut app = app();
        let i = app.active_tab;
        let point = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|e| matches!(e, EntityType::Point(_)))
            .map(|e| e.common().handle)
            .expect("the point");
        let mut words = words.split(' ');
        let command = words.next().unwrap();
        let task = app.dispatch_command(command);
        app.drive_headless_task(task).unwrap();
        for word in words {
            let _ = app.feed_active_cmd(word);
        }
        let prompt = |app: &OpenCADStudio| {
            app.tabs[i].active_cmd.as_ref().map(|c| c.prompt()).unwrap_or_default()
        };
        let before = (prompt(&app), app.command_line.error_revision);
        assert!(!before.0.is_empty(), "{command} is not open");
        let _ = app.feed_command(StepInput::EntityPick(point, glam::DVec3::new(5.0, 0.0, 0.0)));
        assert_eq!(prompt(&app), before.0, "{command} asks again");
        if app.command_line.error_revision == before.1 {
            silent.push(before.0);
        }
    }
    assert!(silent.is_empty(), "nothing said by {silent:#?}");
}
