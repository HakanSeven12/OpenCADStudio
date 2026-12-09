use crate::app::{Message, OpenCADStudio};
use crate::entities::entry::{set_entry_conventions, EntryConventions};
use crate::ui::command_line::CommandLineMsg;
use document::EntityType;
use glam::DVec3;

/// The conventions with "a space types a space" on or off. The reader's
/// conventions are per thread in tests, so this cannot change another test.
fn space_types_a_space(on: bool) {
    set_entry_conventions(EntryConventions {
        space_types_a_space: on,
        ..EntryConventions::DEFAULT
    });
}

/// LINE in a drawing in millimetres, after its first point at the origin,
/// the cursor along +X, dynamic input off.
fn line_after_first_point(space_typed: bool) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    // After the app is made: making it applies the default settings.
    space_types_a_space(space_typed);
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    app.prefs.dyn_input = false;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    let _ = app.run_command_line("LINE");
    let _ = app.feed_command(crate::command::StepInput::Point(DVec3::ZERO));
    app.point_input.last_point = Some(DVec3::ZERO);
    app.tabs[i].last_cursor_world = DVec3::new(10.0, 0.0, 0.0);
    app
}

/// Type `text` into the focused command line one key at a time: the field
/// reports its whole text after each key.
fn type_keys(app: &mut OpenCADStudio, text: &str) {
    let mut typed = String::new();
    for c in text.chars() {
        typed.push(c);
        let _ = app.update(Message::CommandInput(typed.clone()));
    }
}

fn submit(app: &mut OpenCADStudio) {
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn line_ends(app: &OpenCADStudio) -> Vec<DVec3> {
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter_map(|e| match e {
            EntityType::Line(l) => Some(DVec3::new(l.end.x, l.end.y, l.end.z)),
            _ => None,
        })
        .collect()
}

fn close(a: DVec3, b: DVec3) -> bool {
    (a - b).length() < 1e-9
}

/// With the choice on, spaces typed at a point prompt stay in the entry, and
/// Enter reads it whole.
#[test]
fn a_typed_space_stays_in_the_entry_with_the_choice_on() {
    let mut app = line_after_first_point(true);
    type_keys(&mut app, "2m + 45cm");
    assert_eq!(app.command_line.input, "2M + 45CM");
    assert!(line_ends(&app).is_empty(), "nothing is drawn before Enter");
    submit(&mut app);
    let ends = line_ends(&app);
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert!(close(ends[0], DVec3::new(2450.0, 0.0, 0.0)), "{ends:?}");
    space_types_a_space(false);
}

/// The default: a space ends the entry, as before.
#[test]
fn a_typed_space_ends_the_entry_by_default() {
    assert!(
        !EntryConventions::default().space_types_a_space,
        "off by default"
    );
    let mut app = line_after_first_point(false);
    type_keys(&mut app, "2 ");
    assert!(app.command_line.input.is_empty());
    let ends = line_ends(&app);
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert!(close(ends[0], DVec3::new(2.0, 0.0, 0.0)), "{ends:?}");
}

/// A space on an empty entry still ends it, as Enter does: LINE ends.
#[test]
fn a_space_on_an_empty_entry_still_ends_it() {
    let mut app = line_after_first_point(true);
    type_keys(&mut app, " ");
    let i = app.active_tab;
    assert!(app.tabs[i].active_cmd.is_none(), "LINE ends");
    space_types_a_space(false);
}

/// A pasted line still splits at its spaces into one answer each.
#[test]
fn a_pasted_line_still_splits_at_its_spaces() {
    let mut app = line_after_first_point(true);
    let _ = app.update(Message::CommandInput("10,0 10,10 ".to_string()));
    let ends = line_ends(&app);
    assert_eq!(ends.len(), 2, "{ends:?}");
    assert!(close(ends[1], DVec3::new(10.0, 10.0, 0.0)), "{ends:?}");
    space_types_a_space(false);
}

/// A step that does not read a point or a number keeps its own rule: at
/// Select objects a space still ends the entry.
#[test]
fn a_space_still_ends_the_entry_at_select_objects() {
    let mut app = line_after_first_point(true);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.run_command_line("MOVE");
    type_keys(&mut app, "ALL ");
    assert!(app.command_line.input.is_empty(), "the space submitted");
    space_types_a_space(false);
}

/// The space key with the viewport focused puts the space into the entry:
/// the command line, or the focused dynamic input field.
#[test]
fn the_space_key_types_into_the_entry_with_the_choice_on() {
    let mut app = line_after_first_point(true);
    app.command_line.input = "2".to_string();
    let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
    assert_eq!(app.command_line.input, "2 ");
    assert!(app.command_line.typed_spaces);

    let mut app = line_after_first_point(true);
    app.prefs.dyn_input = true;
    app.sync_dyn_fields();
    let i = app.active_tab;
    assert!(
        !app.tabs[i].dyn_fields.is_empty(),
        "dynamic input fields show"
    );
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("9".into())));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
    for c in ["1", "/", "2"] {
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(c.into())));
    }
    assert_eq!(app.tabs[i].dyn_fields[0].buffer.as_deref(), Some("9 1/2"));
    submit(&mut app);
    let ends = line_ends(&app);
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert!(close(ends[0], DVec3::new(9.5, 0.0, 0.0)), "{ends:?}");
    space_types_a_space(false);
}
