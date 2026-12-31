use crate::app::OpenCADStudio;
use crate::command::StepInput;
use document::entities::Line;
use document::types::Vector3;

fn three_lines() -> (OpenCADStudio, Vec<document::Handle>) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let handles = (0..3)
        .map(|n| {
            app.tabs[i]
                .scene
                .add_entity(document::EntityType::Line(Line::from_points(
                    Vector3::new(n as f64 * 10.0, 0.0, 0.0),
                    Vector3::new(n as f64 * 10.0 + 5.0, 0.0, 0.0),
                )))
        })
        .collect();
    (app, handles)
}

fn selected(app: &OpenCADStudio) -> Vec<document::Handle> {
    app.tabs[app.active_tab]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect()
}

fn pick(app: &mut OpenCADStudio, handle: document::Handle) {
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(handle, false);
    let current = selected(app);
    let _ = app.feed_command(StepInput::SelectionComplete(current));
}

#[test]
fn select_command_commits_the_picked_set() {
    let (mut app, h) = three_lines();
    let _ = app.run_command_line("SELECT");
    let i = app.active_tab;
    assert!(
        app.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())),
        "SELECT must gather objects"
    );
    pick(&mut app, h[1]);
    let _ = app.feed_command(StepInput::Enter);

    assert_eq!(selected(&app), vec![h[1]]);
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
}

#[test]
fn select_previous_restores_the_set_before_select() {
    let (mut app, h) = three_lines();
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(h[0], false);

    // Objects already selected are taken at once.
    let _ = app.run_command_line("SELECT");
    assert!(app.tabs[i].active_cmd.is_none());
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(h[1], false);
    assert_eq!(selected(&app), vec![h[1]]);

    let _ = app.run_command_line("SELECTPREVIOUS");
    assert_eq!(selected(&app), vec![h[0]]);
}

#[test]
fn select_previous_without_a_previous_set_keeps_the_selection() {
    let (mut app, h) = three_lines();
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(h[2], false);
    let _ = app.run_command_line("SELECTPREVIOUS");
    assert_eq!(selected(&app), vec![h[2]]);
}
