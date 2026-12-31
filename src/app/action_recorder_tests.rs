use super::*;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::{TextInlineMsg, ViewportMsg};
use iced::Point;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    // All that is clicked lies on the screen.
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(-10.0, -10.0, 0.0),
        glam::DVec3::new(120.0, 90.0, 0.0),
        800.0 / 600.0,
    );
    app.snapper.snap_enabled = false;
    app.snapper.snap3d_enabled = false;
    app.snapper.grid_snap_on = false;
    app.snapper.otrack_enabled = false;
    app.drafting_settings.ortho_mode = false;
    app.prefs.polar = false;
    app.prefs.dynamic_ucs = false;
    app
}

fn at(app: &OpenCADStudio, x: f64, y: f64) -> Point {
    let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let point = glam::DVec3::new(x, y, 0.0);
    let p = app.tabs[app.active_tab].scene.view_state.camera.borrow().project(point, bounds).unwrap();
    Point::new(p.x, p.y)
}

fn send(app: &mut OpenCADStudio, message: Message) {
    let task = app.update(message);
    app.drive_headless_task(task).expect("the task");
}

fn click(app: &mut OpenCADStudio, x: f64, y: f64) {
    let at = at(app, x, y);
    app.pointer_pulses.move_pass_due = None;
    send(app, Message::Viewport(ViewportMsg::Move(at)));
    send(app, Message::Viewport(ViewportMsg::LeftPressAt(at)));
    send(app, Message::Viewport(ViewportMsg::LeftRelease));
}

fn enter(app: &mut OpenCADStudio, text: &str) {
    app.command_line.input = text.into();
    send(app, Message::CommandLine(CommandLineMsg::Submit));
}

/// The boxes and texts of all objects, sorted.
fn drawn(app: &OpenCADStudio) -> Vec<String> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let mut all: Vec<String> = document
        .entities()
        .filter(|entity| !matches!(entity, document::EntityType::Viewport(_)))
        .map(|entity| {
            let b = entity.as_entity().bounding_box();
            let text = match entity {
                document::EntityType::Text(text) => text.value.clone(),
                document::EntityType::MText(text) => text.value.clone(),
                _ => String::new(),
            };
            format!("{:.4} {:.4} {:.4} {:.4} {text}", b.min.x, b.min.y, b.max.x, b.max.y)
        })
        .collect();
    all.sort();
    all
}

/// What was clicked and typed in one drawing gives the same objects when the
/// script runs in another.
#[test]
fn recorded_actions_draw_the_same_again() {
    let mut app = app();
    enter(&mut app, "ACTRECORD");
    // Clicked points, a distance along the cursor, Enter.
    enter(&mut app, "LINE");
    click(&mut app, 10.0, 10.0);
    click(&mut app, 60.0, 10.0);
    enter(&mut app, "@0,20");
    enter(&mut app, "");
    // A command given up leaves no row.
    enter(&mut app, "CIRCLE");
    click(&mut app, 5.0, 5.0);
    send(&mut app, Message::CommandLine(CommandLineMsg::Escape));
    // A pick and a crossing window at "Select objects".
    enter(&mut app, "COPY");
    click(&mut app, 30.0, 10.0);
    enter(&mut app, "C");
    click(&mut app, 65.0, 25.0);
    click(&mut app, 55.0, 15.0);
    enter(&mut app, "");
    click(&mut app, 0.0, 0.0);
    click(&mut app, 0.0, 40.0);
    enter(&mut app, "");
    // Picked first, then the command.
    click(&mut app, 30.0, 50.0);
    let i = app.active_tab;
    assert_eq!(app.tabs[i].scene.selected_handles_in_order().len(), 1);
    enter(&mut app, "ERASE");
    // One line, answered whole.
    enter(&mut app, "CIRCLE 80,80 5");
    enter(&mut app, "TEXT");
    click(&mut app, 100.0, 0.0);
    enter(&mut app, "2.5");
    enter(&mut app, "0");
    for text in ["first line", "second"] {
        let rows = app.scripts.recording.as_ref().map(|recording| recording.rows.clone());
        let prompt = app.tabs[app.active_tab].active_cmd.as_ref().map(|command| command.prompt());
        app.text_inline.as_mut().unwrap_or_else(|| panic!("no text editor: {prompt:?} {rows:?}")).value = text.into();
        send(&mut app, Message::TextInline(TextInlineMsg::Ok));
    }
    send(&mut app, Message::CommandLine(CommandLineMsg::Escape));
    let expected = drawn(&app);
    let file = std::env::temp_dir().join(format!("ocs-actrecord-{}.scr", std::process::id()));
    enter(&mut app, &format!("ACTSTOP {}", file.display()));
    assert!(app.scripts.recording.is_none());
    let rows = std::fs::read_to_string(&file).expect("the script");
    let _ = std::fs::remove_file(&file);
    eprintln!("{rows}");
    assert_eq!(expected.len(), 6, "{expected:?}");

    let mut again = self::app();
    assert_eq!(again.run_batch(&rows, &[]), 0, "{rows}");
    assert_eq!(drawn(&again), expected, "{rows}");
}

#[test]
fn a_marked_answer_is_asked_for() {
    let mut app = app();
    enter(&mut app, "ACTRECORD");
    enter(&mut app, "CIRCLE");
    enter(&mut app, "'ACTUSERINPUT");
    click(&mut app, 10.0, 10.0);
    enter(&mut app, "5");
    let rows = &app.scripts.recording.as_ref().expect("a recording").rows;
    assert_eq!(rows, &["CIRCLE", "\\", "5"]);
}
