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
        diameter: false,
    });
    app
}

/// D at the radius prompt of a circle's grip takes the diameter, as CIRCLE
/// does, with the letter typed at the command line or in the dynamic field
/// (#5994). R goes back, and a value it cannot read asks again.
#[test]
fn d_at_a_circles_grip_asks_for_the_diameter() {
    use crate::command::DynRole;
    let role = |app: &OpenCADStudio| {
        let tab = &app.tabs[app.active_tab];
        tab.dyn_fields.get(tab.dyn_active).map(|f| f.role)
    };
    let mut app = circle_waiting_for_radius();
    app.prefs.dyn_input = true;
    app.sync_dyn_fields();
    assert_eq!(role(&app), Some(DynRole::LengthChange));
    type_line(&mut app, "d");
    assert_eq!(role(&app), Some(DynRole::Diameter));
    let i = app.active_tab;
    assert!(app.tabs[i].active_grip.is_some(), "the grip stays hot");
    type_line(&mut app, "2q");
    assert_eq!(circle_radius(&app), 10.0);
    type_line(&mut app, "50");
    assert!((circle_radius(&app) - 25.0).abs() < 1e-9);
    assert!(app.tabs[i].active_grip.is_none(), "placed");

    let mut app = circle_waiting_for_radius();
    app.prefs.dyn_input = true;
    app.sync_dyn_fields();
    app.tabs[i].dyn_fields[0].buffer = Some("D".into());
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    assert_eq!(role(&app), Some(DynRole::Diameter));
    type_line(&mut app, "r");
    assert_eq!(role(&app), Some(DynRole::Radius));
    type_line(&mut app, "50");
    assert!((circle_radius(&app) - 50.0).abs() < 1e-9);
}

/// A circle's grip takes the change of its radius first, the radius after Tab;
/// after D both are of the diameter, and the diameter is in focus. The mouse
/// has not moved since the click.
#[test]
fn a_circles_grip_takes_the_change_or_the_size() {
    use crate::command::DynRole;
    let hot = || {
        let mut app = circle_waiting_for_radius();
        app.prefs.dyn_input = true;
        app.sync_dyn_fields();
        app
    };
    let mut app = hot();
    let i = app.active_tab;
    let roles: Vec<_> = app.tabs[i].dyn_fields.iter().map(|field| field.role).collect();
    assert_eq!(roles, [DynRole::LengthChange, DynRole::Radius]);
    let shown = app.grip_dimension_text(i, DynRole::LengthChange, DVec3::new(12.5, 0.0, 0.0));
    assert!(shown.is_some_and(|text| text.starts_with("2.5")));
    // More than the radius it has: asks again.
    type_line(&mut app, "-10");
    assert_eq!(circle_radius(&app), 10.0);
    assert!(app.tabs[i].active_grip.is_some());

    for (tabs, diameter, typed, radius) in [
        (0, false, "3", 13.0),
        (0, false, "-3", 7.0),
        (1, false, "3", 3.0),
        (2, false, "3", 13.0),
        (0, true, "30", 15.0),
        (1, true, "4", 12.0),
    ] {
        let mut app = hot();
        if diameter {
            type_line(&mut app, "d");
        }
        for _ in 0..tabs {
            let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
        }
        type_line(&mut app, typed);
        let got = circle_radius(&app);
        assert!((got - radius).abs() < 1e-9, "{tabs} Tab, {diameter}, {typed}: {got}");
    }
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

/// A 93-unit line along +X with the grip `grip_id` of it hot, the cursor at
/// `cursor`.
fn line_with_hot_grip(grip_id: usize, cursor: DVec3) -> (OpenCADStudio, document::Handle) {
    let mut app = millimetre_drawing();
    app.prefs.dyn_input = true;
    let i = app.active_tab;
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .add_entity(EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(93.0, 0.0, 0.0),
        )))
        .expect("a line");
    let grip = [DVec3::ZERO, DVec3::new(93.0, 0.0, 0.0), DVec3::new(46.5, 0.0, 0.0)][grip_id];
    app.tabs[i].active_grip = Some(GripEdit::single(handle, grip_id, false, grip));
    app.tabs[i].last_cursor_world = cursor;
    // A view at half a unit to the pixel: a cursor 3 units off is a drift.
    let scene = &app.tabs[i].scene;
    let height = scene.view_state.camera.borrow().ortho_size() * 4.0;
    scene.selection.borrow_mut().view.vp_size = (height, height);
    // A session always has a pointer position; the commit reads it.
    app.tabs[i].scene.selection.borrow_mut().input.last_move_pos =
        Some(iced::Point::new(400.0, 300.0));
    app.sync_dyn_fields();
    (app, handle)
}

/// Type each text into its box, Tab between them, then Enter: the line.
fn type_into_line_boxes(grip_id: usize, cursor: DVec3, texts: &[&str]) -> (DVec3, DVec3) {
    let (mut app, handle) = line_with_hot_grip(grip_id, cursor);
    for (n, text) in texts.iter().enumerate() {
        if n > 0 {
            let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
        }
        type_chars(&mut app, text);
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    let i = app.active_tab;
    let Some(EntityType::Line(line)) = app.tabs[i].scene.session.document.get_entity(handle)
    else {
        panic!("line")
    };
    (
        DVec3::new(line.start.x, line.start.y, line.start.z),
        DVec3::new(line.end.x, line.end.y, line.end.z),
    )
}

const ON_LINE: DVec3 = DVec3::new(100.0, 0.0, 0.0);
/// The cursor drifted off the line after the click.
const OFF_LINE: DVec3 = DVec3::new(100.0, 3.0, 0.0);

/// A line's end grip asks for the length to add, the whole length, the angle
/// and the angle to turn, in that order, measured from the line's other end.
#[test]
fn a_line_end_grip_asks_for_lengths_and_angles() {
    use crate::command::{DynGuide, DynRole};
    for (grip_id, fixed) in [(1, DVec3::ZERO), (0, DVec3::new(93.0, 0.0, 0.0))] {
        let (app, _) = line_with_hot_grip(grip_id, ON_LINE);
        let tab = &app.tabs[app.active_tab];
        assert_eq!(
            tab.dyn_fields.iter().map(|f| f.role).collect::<Vec<_>>(),
            [
                DynRole::LengthChange,
                DynRole::Distance,
                DynRole::Angle,
                DynRole::AngleChange
            ]
        );
        assert_eq!(tab.dyn_active, 0);
        assert_eq!(tab.dyn_anchor, Some(fixed));
        assert_eq!(tab.dyn_guide, DynGuide::PolarDim);
    }
}

/// The middle grip moves the line: it still measures from where it was.
#[test]
fn a_line_middle_grip_keeps_its_own_base() {
    let (app, _) = line_with_hot_grip(2, ON_LINE);
    let tab = &app.tabs[app.active_tab];
    assert_eq!(tab.dyn_anchor, Some(DVec3::new(46.5, 0.0, 0.0)));
    assert_eq!(tab.dyn_fields.len(), 2);
}

/// Typed at once, the value is added to the line; a negative one is taken off.
#[test]
fn a_value_typed_on_a_line_end_grip_lengthens_the_line() {
    for (text, x) in [("5", 98.0), ("-3", 90.0)] {
        let (start, end) = type_into_line_boxes(1, OFF_LINE, &[text]);
        assert!(close(start, DVec3::ZERO), "{start:?}");
        assert!(close(end, DVec3::new(x, 0.0, 0.0)), "{text}: {end:?}");
    }
    let (start, end) = type_into_line_boxes(0, DVec3::new(-4.0, 1.0, 0.0), &["5"]);
    assert!(close(start, DVec3::new(-5.0, 0.0, 0.0)), "{start:?}");
    assert!(close(end, DVec3::new(93.0, 0.0, 0.0)), "{end:?}");
}

/// After one Tab the value is the line's whole length, and it keeps the
/// line's angle.
#[test]
fn the_second_box_of_a_line_end_grip_sets_the_length() {
    let (start, end) = type_into_line_boxes(1, OFF_LINE, &["", "135"]);
    assert!(close(start, DVec3::ZERO), "{start:?}");
    assert!(close(end, DVec3::new(135.0, 0.0, 0.0)), "{end:?}");
}

/// Typing the length frees the change typed before it.
#[test]
fn a_typed_length_replaces_a_typed_change() {
    let (_, end) = type_into_line_boxes(1, OFF_LINE, &["5", "135"]);
    assert!(close(end, DVec3::new(135.0, 0.0, 0.0)), "{end:?}");
}

/// The third box is the line's angle, with the length or the change typed
/// before it.
#[test]
fn the_third_box_of_a_line_end_grip_sets_the_angle() {
    let (_, end) = type_into_line_boxes(1, OFF_LINE, &["", "50", "90"]);
    assert!(close(end, DVec3::new(0.0, 50.0, 0.0)), "{end:?}");
    let (_, end) = type_into_line_boxes(1, OFF_LINE, &["7", "", "90"]);
    assert!(close(end, DVec3::new(0.0, 100.0, 0.0)), "{end:?}");
}

/// A width typed for a BOX shows and clicks square to its length, on the
/// cursor's side, not along X where the box would have no width.
#[test]
fn a_typed_box_width_runs_square_to_its_length() {
    let mut app = millimetre_drawing();
    app.prefs.dyn_input = true;
    for text in ["BOX", "0,0,0", "L", "10"] {
        type_line(&mut app, text);
    }
    let i = app.active_tab;
    let prompt = app.tabs[i].active_cmd.as_ref().expect("BOX runs").prompt();
    assert!(prompt.contains("width"), "{prompt}");
    app.tabs[i].last_cursor_world = DVec3::new(3.0, -4.0, 0.0);
    app.sync_dyn_fields();
    type_chars(&mut app, "30");
    let point = app.dyn_resolve_point().expect("a point");
    assert!(close(point, DVec3::new(0.0, -30.0, 0.0)), "{point}");
}

/// The angle boxes of an elliptical arc on a tilted axis count from that axis:
/// what is previewed and what is drawn is the ray typed, whichever side the
/// cursor is on (#6527).
#[test]
fn the_angle_boxes_of_an_elliptical_arc_count_from_its_axis() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    app.prefs.dyn_input = true;
    for text in ["ELLIPSE_ARC", "180,160", "#100,100", "20"] {
        type_line(&mut app, text);
    }
    let center = DVec3::new(140.0, 130.0, 0.0);
    let axis = DVec3::new(0.8, 0.6, 0.0);
    app.tabs[i].last_cursor_world = center - DVec3::Y * 30.0;
    for (typed, ray) in [("0", axis), ("90", DVec3::Z.cross(axis))] {
        app.sync_dyn_fields();
        assert_eq!(app.tabs[i].dyn_ref.map(|to| (to - center).normalize()), Some(axis));
        app.tabs[i].dyn_fields[0].buffer = Some(typed.into());
        let shown = app.dyn_resolve_point().expect("a point") - center;
        assert!(close(shown.normalize(), ray), "{typed}: {shown}");
        assert!(app.try_dyn_commit().is_some());
    }
    let arc = app.tabs[i].scene.session.document.entities().find_map(|entity| match entity {
        EntityType::Ellipse(arc) => Some(arc.clone()),
        _ => None,
    });
    let arc = arc.expect("an arc");
    let sweep = (arc.end_parameter - arc.start_parameter).rem_euclid(std::f64::consts::TAU);
    assert!((sweep - std::f64::consts::FRAC_PI_2).abs() < 1e-9 && arc.start_parameter.abs() < 1e-9, "{arc:?}");
    assert!((arc.major_axis.x - 40.0).abs() < 1e-9 && (arc.center.x - 140.0).abs() < 1e-9, "{arc:?}");
}

#[test]
fn snap_words_prefer_the_option_of_the_current_point_prompt() {
    for (before, token, keyword) in [
        (&["ELLIPSE_ARC"][..], "_Center", "C"),
        (&["ARC", "0,0"][..], "END", "E"),
        (&["PLINE", "0,0", "A"][..], "CEN", "CE"),
        (&["BREAKLINE"][..], "EXTENSION", "E"),
        (&["NCOPY", "S"][..], "INSERT", "I"),
    ] {
        let mut app = millimetre_drawing();
        for word in before {
            type_line(&mut app, word);
        }
        let i = app.active_tab;
        let old = app.tabs[i].active_cmd.as_ref().unwrap().prompt();
        assert_eq!(app.resolve_snap_word(i, token).unwrap().as_deref(), Some(keyword));
        type_line(&mut app, token);
        assert!(app.snapper.pending_override().is_none(), "{before:?} {token}");
        assert_ne!(app.tabs[i].active_cmd.as_ref().unwrap().prompt(), old, "{before:?} {token}");
    }
}

#[test]
fn snap_words_still_override_the_next_pick_without_a_matching_option() {
    use crate::snap::SnapType;
    for (start, token, kind) in [
        ("LINE", "_CENTER", SnapType::Center),
        ("ARC", "END", SnapType::Endpoint),
        ("LINE", "EXTENSION", SnapType::Extension),
        ("LINE", "INSERT", SnapType::Insertion),
    ] {
        let mut app = millimetre_drawing();
        type_line(&mut app, start);
        type_line(&mut app, token);
        assert_eq!(app.snapper.pending_override(), Some(Some(kind)), "{start} {token}");
    }
}
