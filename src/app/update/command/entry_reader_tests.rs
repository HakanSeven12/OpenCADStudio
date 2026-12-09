use crate::app::tab_document::{DynComponent, DynFieldEntry};
use crate::app::{GripPendingValue, Message, OpenCADStudio};
use crate::entities::entry::{set_entry_conventions, EntryConventions};
use crate::scene::model::object::GripMenuAction;
use crate::scene::pick::grip::GripEdit;
use crate::ui::command_line::CommandLineMsg;
use document::EntityType;
use glam::DVec3;

/// A new drawing in millimetres (INSUNITS 4), with this thread's unit
/// context read from it.
fn millimetre_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    app
}

fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn close(a: DVec3, b: DVec3) -> bool {
    (a - b).length() < 1e-9
}

/// The radius of the only circle in the drawing.
fn circle_radius(app: &OpenCADStudio) -> f64 {
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|e| match e {
            EntityType::Circle(c) => Some(c.radius),
            _ => None,
        })
        .expect("a circle")
}

/// A circle of radius 10 at the origin, its radius grip waiting for a value.
fn circle_waiting_for_radius() -> OpenCADStudio {
    let mut app = millimetre_drawing();
    type_line(&mut app, "CIRCLE");
    type_line(&mut app, "0,0");
    type_line(&mut app, "10");
    let i = app.active_tab;
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|e| matches!(e, EntityType::Circle(_)).then(|| e.common().handle))
        .expect("a circle");
    // A radius prompt answers the hot radius grip it came from.
    app.tabs[i].active_grip = Some(GripEdit::radius(handle, 1, DVec3::new(10.0, 0.0, 0.0)));
    app.grip_edit.grip_pending = Some(GripPendingValue {
        handle,
        grip_id: 1,
        action: GripMenuAction::Radius,
        label: "New radius",
    });
    app
}

/// The grip menu's value prompt reads units and arithmetic, in the drawing's
/// unit.
#[test]
fn the_grip_value_prompt_reads_units() {
    let mut app = circle_waiting_for_radius();
    type_line(&mut app, "2m+45cm");
    assert!((circle_radius(&app) - 2450.0).abs() < 1e-9);
}

/// A value the prompt cannot read says why, keeps the object as it was and
/// asks again.
#[test]
fn a_bad_grip_value_says_why() {
    let mut app = circle_waiting_for_radius();
    type_line(&mut app, "2q");
    assert_eq!(circle_radius(&app), 10.0);
    assert!(
        app.grip_edit.grip_pending.is_some(),
        "the prompt asks again"
    );
    let error = app.command_line.last_error.clone().unwrap_or_default();
    assert!(error.contains("unknown unit"), "{error:?}");
}

/// The dynamic input boxes of a point read units: a distance, an angle, and
/// X and Y.
#[test]
fn dynamic_input_boxes_read_units() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    app.point_input.last_point = Some(DVec3::ZERO);
    app.tabs[i].last_cursor_world = DVec3::new(10.0, 10.0, 0.0);

    app.tabs[i].dyn_fields = vec![DynFieldEntry::new(DynComponent::Distance)];
    app.tabs[i].dyn_fields[0].buffer = Some("2m".into());
    let point = app.dyn_resolve_point().expect("a point");
    assert!((point.length() - 2000.0).abs() < 1e-9, "{point}");

    app.tabs[i].dyn_fields = vec![
        DynFieldEntry::new(DynComponent::Distance),
        DynFieldEntry::new(DynComponent::Angle),
    ];
    app.tabs[i].dyn_fields[0].buffer = Some("1cm".into());
    app.tabs[i].dyn_fields[1].buffer = Some("100g".into());
    let point = app.dyn_resolve_point().expect("a point");
    assert!(close(point, DVec3::new(0.0, 10.0, 0.0)), "{point}");

    app.tabs[i].dyn_fields = vec![
        DynFieldEntry::new(DynComponent::X),
        DynFieldEntry::new(DynComponent::Y),
    ];
    app.tabs[i].dyn_fields[0].buffer = Some("1in".into());
    app.tabs[i].dyn_fields[1].buffer = Some("2cm + 5".into());
    let point = app.dyn_resolve_point().expect("a point");
    assert!(close(point, DVec3::new(25.4, 25.0, 0.0)), "{point}");
}

/// A typed angle with a unit takes the cursor's side, as a plain number does.
#[test]
fn a_typed_angle_with_a_unit_takes_the_cursor_side() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    app.tabs[i].dyn_fields = vec![DynFieldEntry::new(DynComponent::Angle)];
    app.tabs[i].dyn_anchor = Some(DVec3::ZERO);
    app.tabs[i].last_cursor_world = DVec3::new(10.0, -10.0, 0.0);
    assert_eq!(app.dyn_sign_angle_text(i, "45".into()), "-45");
    assert_eq!(app.dyn_sign_angle_text(i, "45d30'".into()), "-45d30'");
    // A sum is signed as a whole; a bearing carries its own direction.
    assert_eq!(app.dyn_sign_angle_text(i, "30d+15d".into()), "-(30d+15d)");
    assert_eq!(app.dyn_sign_angle_text(i, "N45dE".into()), "N45dE");
    // Not an angle: left for the step's reader to refuse.
    assert_eq!(app.dyn_sign_angle_text(i, "2m".into()), "2m");
}

/// Direct distance entry obeys the reader's range check: a number past the
/// largest typed value moves nothing.
#[test]
fn direct_distance_entry_refuses_a_value_out_of_range() {
    let mut app = millimetre_drawing();
    type_line(&mut app, "LINE");
    type_line(&mut app, "0,0");
    let i = app.active_tab;
    app.tabs[i].last_cursor_world = DVec3::new(10.0, 0.0, 0.0);
    type_line(&mut app, "10000000000000000");
    let lines = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter(|e| matches!(e, EntityType::Line(_)))
        .count();
    assert_eq!(lines, 0, "no line from a distance past 1e15");
    let error = app.command_line.last_error.clone().unwrap_or_default();
    assert!(error.contains("out of range"), "{error:?}");
}

/// A point prompt that refuses typed text says why when the text tried to
/// be a number, and stays silent about a mistyped keyword.
#[test]
fn a_refused_entry_at_a_point_prompt_says_why() {
    let mut app = millimetre_drawing();
    type_line(&mut app, "LINE");
    type_line(&mut app, "0,0");
    type_line(&mut app, "2q");
    assert_eq!(
        app.command_line.last_error.as_deref(),
        Some("Point or option keyword required. (unknown unit 'Q')")
    );

    type_line(&mut app, "QQ");
    let error = app.command_line.last_error.clone().unwrap_or_default();
    assert!(!error.contains('('), "no reason after a keyword: {error:?}");
}

/// The "arithmetic needs =" choice holds in a dynamic input box.
#[test]
fn a_dynamic_input_box_obeys_arithmetic_needs_equals() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    app.point_input.last_point = Some(DVec3::ZERO);
    app.tabs[i].last_cursor_world = DVec3::new(10.0, 0.0, 0.0);
    app.tabs[i].dyn_fields = vec![DynFieldEntry::new(DynComponent::Distance)];
    set_entry_conventions(EntryConventions {
        arithmetic_needs_equals: true,
        ..EntryConventions::DEFAULT
    });
    app.tabs[i].dyn_fields[0].buffer = Some("2*3".into());
    // Not read: the box follows the cursor.
    assert_eq!(app.dyn_resolve_point(), Some(DVec3::new(10.0, 0.0, 0.0)));
    app.tabs[i].dyn_fields[0].buffer = Some("=2*3".into());
    assert_eq!(app.dyn_resolve_point(), Some(DVec3::new(6.0, 0.0, 0.0)));
    set_entry_conventions(EntryConventions::DEFAULT);
}

fn type_chars(app: &mut OpenCADStudio, text: &str) {
    for c in text.chars() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(
            c.to_string(),
        )));
    }
}

/// LINE with dynamic input on, after its first point at the origin, the
/// cursor along +X.
fn line_with_dynamic_input() -> OpenCADStudio {
    let mut app = millimetre_drawing();
    app.prefs.dyn_input = true;
    let i = app.active_tab;
    let _ = app.run_command_line("LINE");
    let _ = app.feed_command(crate::command::StepInput::Point(DVec3::ZERO));
    app.point_input.last_point = Some(DVec3::ZERO);
    app.tabs[i].last_cursor_world = DVec3::new(10.0, 0.0, 0.0);
    app.sync_dyn_fields();
    app
}

fn line_end(app: &OpenCADStudio) -> DVec3 {
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|e| match e {
            EntityType::Line(l) => Some(DVec3::new(l.end.x, l.end.y, l.end.z)),
            _ => None,
        })
        .expect("a line")
}

/// A unit name typed after a number stays in the dynamic input field, in the
/// distance box and in the angle box.
#[test]
fn a_unit_name_typed_into_a_dynamic_input_field_stays_there() {
    let mut app = line_with_dynamic_input();
    let i = app.active_tab;
    type_chars(&mut app, "2m");
    assert_eq!(app.tabs[i].dyn_fields[0].buffer.as_deref(), Some("2m"));
    assert!(app.command_line.input.is_empty());
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    assert!(
        close(line_end(&app), DVec3::new(2000.0, 0.0, 0.0)),
        "{}",
        line_end(&app)
    );

    let mut app = line_with_dynamic_input();
    type_chars(&mut app, "1cm");
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
    type_chars(&mut app, "100g");
    let i = app.active_tab;
    assert_eq!(app.tabs[i].dyn_fields[1].buffer.as_deref(), Some("100g"));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    assert!(
        close(line_end(&app), DVec3::new(0.0, 10.0, 0.0)),
        "{}",
        line_end(&app)
    );
}

/// Keywords come first: a letter that starts no unit name, or one that
/// starts an option keyword of the step, takes the text to the command line.
#[test]
fn a_keyword_typed_after_a_number_still_goes_to_the_command_line() {
    let mut app = line_with_dynamic_input();
    let i = app.active_tab;
    type_chars(&mut app, "2p");
    assert_eq!(app.command_line.input, "2P");
    assert_eq!(app.tabs[i].dyn_fields[0].buffer, None);

    // CIRCLE offers 2P at its first prompt: `2` then `p` is that keyword.
    let mut app = millimetre_drawing();
    app.prefs.dyn_input = true;
    let _ = app.run_command_line("CIRCLE");
    app.sync_dyn_fields();
    type_chars(&mut app, "2p");
    assert_eq!(app.command_line.input, "2P");
}

/// An option keyword that a unit name could also start wins.
#[test]
fn a_keyword_wins_over_a_unit_name() {
    use crate::command::CmdOption;
    use crate::entities::entry::EntryKind;
    let two_d = [CmdOption::new("2D Polylines", "2D")];
    assert!(super::letter_continues_unit("2d", EntryKind::Angle, &[]));
    assert!(!super::letter_continues_unit(
        "2d",
        EntryKind::Angle,
        &two_d
    ));
    // The keyword holds only while the text still starts it.
    assert!(super::letter_continues_unit(
        "2.5d",
        EntryKind::Angle,
        &two_d
    ));
}

/// A scale factor takes no unit name: a letter there goes to the command
/// line as before.
#[test]
fn a_scale_factor_field_keeps_no_unit_letter() {
    let mut app = millimetre_drawing();
    app.prefs.dyn_input = true;
    type_line(&mut app, "LINE");
    type_line(&mut app, "0,0");
    type_line(&mut app, "10,0");
    type_line(&mut app, "");
    type_line(&mut app, "SCALE");
    type_line(&mut app, "ALL");
    type_line(&mut app, "");
    type_line(&mut app, "0,0");
    app.sync_dyn_fields();
    let i = app.active_tab;
    assert_eq!(
        app.tabs[i].dyn_fields.first().map(|f| f.role),
        Some(crate::command::DynRole::Factor),
        "SCALE asks for its factor"
    );
    type_chars(&mut app, "2m");
    assert_eq!(app.command_line.input, "2M");
    assert_eq!(app.tabs[i].dyn_fields[0].buffer, None);
}

/// Text typed on the command line keeps a letter there, even when a field
/// still holds a number.
#[test]
fn a_letter_after_command_line_text_stays_on_the_command_line() {
    let mut app = line_with_dynamic_input();
    let i = app.active_tab;
    app.tabs[i].dyn_fields[0].buffer = Some("2".into());
    app.command_line.input = "X".into();
    type_chars(&mut app, "m");
    assert_eq!(app.command_line.input, "XM");
    assert_eq!(app.tabs[i].dyn_fields[0].buffer.as_deref(), Some("2"));
}
