//! The dimensions of a hot grip: DYNDIGRIP picks them, DYNDIVIS says how many
//! show at once, Tab steps through them and a typed value places the grip.

use crate::app::{Message, OpenCADStudio};
use crate::command::{DynGuide, DynRole};
use crate::scene::pick::grip::GripEdit;
use crate::ui::command_line::CommandLineMsg;
use document::entities::{LwPolyline, LwVertex};
use document::types::Vector2;
use document::{EntityType, Handle};
use glam::DVec3;

const CORNERS: [(f64, f64); 4] = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (200.0, 50.0)];

/// The polyline through `CORNERS`, a bulge on the segment that starts at each
/// vertex of `arcs`, with the grip of vertex `at` hot and the cursor on it.
fn hot_vertex(at: usize, arcs: &[usize], closed: bool) -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = true;
    let i = app.active_tab;
    let mut pline =
        LwPolyline::from_points(CORNERS.iter().map(|(x, y)| Vector2::new(*x, *y)).collect());
    for &arc in arcs {
        pline.vertices[arc] = LwVertex::with_bulge(pline.vertices[arc].location, 0.5);
    }
    pline.is_closed = closed;
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .add_entity(EntityType::LwPolyline(pline))
        .expect("a polyline");
    let (x, y) = CORNERS[at];
    let grip = DVec3::new(x, y, 0.0);
    app.tabs[i].active_grip = Some(GripEdit::single(handle, at, false, grip));
    app.tabs[i].last_cursor_world = grip;
    // A session always has a pointer position; the commit reads it.
    app.tabs[i].scene.selection.borrow_mut().input.last_move_pos =
        Some(iced::Point::new(400.0, 300.0));
    app.sync_dyn_fields();
    (app, handle)
}

fn tab(app: &mut OpenCADStudio, times: usize) {
    for _ in 0..times {
        let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
    }
}

fn type_chars(app: &mut OpenCADStudio, text: &str) {
    for c in text.chars() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(
            c.to_string(),
        )));
    }
}

fn enter(app: &mut OpenCADStudio) {
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn vertex(app: &OpenCADStudio, handle: Handle, at: usize) -> DVec3 {
    match app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(handle)
    {
        Some(EntityType::LwPolyline(pline)) => {
            let point = &pline.vertices[at].location;
            DVec3::new(point.x, point.y, 0.0)
        }
        other => panic!("a polyline, not {other:?}"),
    }
}

fn roles(app: &OpenCADStudio) -> Vec<DynRole> {
    let fields = &app.tabs[app.active_tab].dyn_fields;
    fields.iter().map(|field| field.role).collect()
}

/// The roles of the boxes that show.
fn shown(app: &OpenCADStudio) -> Vec<DynRole> {
    let i = app.active_tab;
    roles(app)
        .into_iter()
        .enumerate()
        .filter(|(index, _)| app.dyn_box_visible(i, *index))
        .map(|(_, role)| role)
        .collect()
}

fn anchor(app: &OpenCADStudio) -> DVec3 {
    app.tabs[app.active_tab].dyn_anchor.expect("an anchor")
}

fn assert_at(point: DVec3, x: f64, y: f64) {
    assert!(point.distance(DVec3::new(x, y, 0.0)) < 1e-9, "{point:?}");
}

const FOUR: [DynRole; 4] = [
    DynRole::LengthChange,
    DynRole::Distance,
    DynRole::Angle,
    DynRole::AngleChange,
];

/// A vertex between two segments measures both: the one before it first, and
/// after its four boxes Tab goes on to the one after it.
#[test]
fn a_polyline_vertex_measures_the_segments_on_both_sides() {
    let (mut app, _) = hot_vertex(1, &[], false);
    assert_eq!(roles(&app), [FOUR, FOUR].concat());
    assert_eq!(app.tabs[app.active_tab].dyn_guide, DynGuide::PolarDim);
    assert_at(anchor(&app), 0.0, 0.0);
    tab(&mut app, 3);
    assert_at(anchor(&app), 0.0, 0.0);
    tab(&mut app, 1);
    assert_at(anchor(&app), 100.0, 50.0);
    tab(&mut app, 4);
    assert_at(anchor(&app), 0.0, 0.0);
}

/// The ends of an open polyline have one segment, those of a closed one two.
#[test]
fn an_end_vertex_measures_its_only_segment() {
    let (app, _) = hot_vertex(0, &[], false);
    assert_eq!(roles(&app), FOUR);
    assert_at(anchor(&app), 100.0, 0.0);
    let (mut app, _) = hot_vertex(0, &[], true);
    assert_eq!(roles(&app).len(), 8);
    assert_at(anchor(&app), 200.0, 50.0);
    tab(&mut app, 4);
    assert_at(anchor(&app), 100.0, 0.0);
}

/// An arc segment is not measured; between two of them the grip keeps the
/// distance and the angle from where it was.
#[test]
fn arc_segments_are_left_out() {
    let (app, _) = hot_vertex(1, &[0], false);
    assert_eq!(roles(&app), FOUR);
    assert_at(anchor(&app), 100.0, 50.0);
    let (app, _) = hot_vertex(1, &[0, 1], false);
    assert_eq!(roles(&app), [DynRole::Distance, DynRole::Angle]);
    assert_eq!(app.tabs[app.active_tab].dyn_guide, DynGuide::Polar);
    assert_at(anchor(&app), 100.0, 0.0);
}

/// A typed length moves the vertex along its segment, as one undo step.
#[test]
fn a_typed_length_moves_the_vertex_along_its_segment() {
    let (mut app, handle) = hot_vertex(1, &[], false);
    tab(&mut app, 1);
    type_chars(&mut app, "80");
    enter(&mut app);
    assert_at(vertex(&app, handle, 1), 80.0, 0.0);
    assert_at(vertex(&app, handle, 2), 100.0, 50.0);
    let tab = &app.tabs[app.active_tab];
    assert!(tab.active_grip.is_none(), "the grip was placed");
    assert_eq!(tab.history.undo_stack.len(), 1, "one undo step");
}

/// A length change without a sign goes the way the cursor changes the length,
/// one with a sign as typed (#6128).
#[test]
fn a_length_change_follows_the_cursor() {
    for (cursor, text, x) in [
        (70.0, "10", 90.0),
        (130.0, "10", 110.0),
        (70.0, "+10", 110.0),
        (130.0, "-10", 90.0),
        (100.0, "10", 110.0),
    ] {
        let (mut app, handle) = hot_vertex(1, &[], false);
        let i = app.active_tab;
        app.tabs[i].last_cursor_world = DVec3::new(cursor, 0.0, 0.0);
        type_chars(&mut app, text);
        enter(&mut app);
        assert_at(vertex(&app, handle, 1), x, 0.0);
    }
}

/// A length typed with the cursor off the segment keeps the angle the cursor
/// gives it (#6128).
#[test]
fn a_typed_length_keeps_the_angle_of_the_cursor() {
    for (tabs, text, length) in [(0, "10", 90.0), (1, "80", 80.0)] {
        let (mut app, handle) = hot_vertex(1, &[], false);
        let i = app.active_tab;
        app.tabs[i].last_cursor_world = DVec3::new(30.0, 40.0, 0.0);
        tab(&mut app, tabs);
        type_chars(&mut app, text);
        enter(&mut app);
        assert_at(vertex(&app, handle, 1), 0.6 * length, 0.8 * length);
    }
}

/// Tab all the way round is back at the length change: a typed value makes the
/// segment longer and leaves its direction.
#[test]
fn a_full_round_of_tab_is_back_at_the_length_change() {
    let (mut app, handle) = hot_vertex(0, &[], false);
    tab(&mut app, 4);
    type_chars(&mut app, "3");
    enter(&mut app);
    assert_at(vertex(&app, handle, 0), -3.0, 0.0);
}

/// Typing in the second segment frees what was typed for the first one.
#[test]
fn a_value_typed_for_one_segment_frees_the_other() {
    let (mut app, handle) = hot_vertex(1, &[], false);
    type_chars(&mut app, "7");
    tab(&mut app, 4);
    type_chars(&mut app, "10");
    enter(&mut app);
    assert_at(vertex(&app, handle, 1), 100.0, -10.0);
}

/// The angle change turns the segment from where it was, counterclockwise
/// for a positive value, whatever side the cursor is on.
#[test]
fn a_typed_angle_change_turns_the_segment() {
    for (text, x, y) in [("90", 0.0, 100.0), ("-90", 0.0, -100.0)] {
        let (mut app, handle) = hot_vertex(1, &[], false);
        tab(&mut app, 3);
        type_chars(&mut app, text);
        enter(&mut app);
        assert_at(vertex(&app, handle, 1), x, y);
    }
    // The second segment runs at -90° from its other end.
    let (mut app, handle) = hot_vertex(1, &[], false);
    tab(&mut app, 5);
    type_chars(&mut app, "20");
    tab(&mut app, 2);
    type_chars(&mut app, "90");
    enter(&mut app);
    assert_at(vertex(&app, handle, 1), 120.0, 50.0);
}

/// An angle and the angle change are one value: the last typed holds.
#[test]
fn a_typed_angle_replaces_a_typed_angle_change() {
    let (mut app, _) = hot_vertex(0, &[], false);
    tab(&mut app, 2);
    type_chars(&mut app, "30");
    tab(&mut app, 1);
    type_chars(&mut app, "45");
    let fields = &app.tabs[app.active_tab].dyn_fields;
    assert_eq!(fields[2].buffer, None);
    assert_eq!(fields[3].buffer.as_deref(), Some("45"));
}

/// The two change boxes follow the cursor from the segment's own length and
/// angle, with a sign.
#[test]
fn the_change_boxes_follow_the_cursor() {
    let (app, _) = hot_vertex(1, &[], false);
    let i = app.active_tab;
    let read = |role, x, y| {
        let text = app
            .grip_dimension_text(i, role, DVec3::new(x, y, 0.0))
            .expect("a change box");
        text.parse::<f64>().expect("a plain number")
    };
    assert_eq!(read(DynRole::LengthChange, 100.0, 0.0), 0.0);
    assert_eq!(read(DynRole::LengthChange, 70.0, 0.0), -30.0);
    assert_eq!(read(DynRole::AngleChange, 100.0, 0.0), 0.0);
    assert_eq!(read(DynRole::AngleChange, 0.0, 30.0), 90.0);
    assert_eq!(read(DynRole::AngleChange, 30.0, -30.0), -45.0);
    assert_eq!(
        app.grip_dimension_text(i, DynRole::Distance, DVec3::ZERO),
        None
    );
}

/// DYNDIGRIP: one bit for each dimension; without any the grip keeps the
/// distance and the angle from where it was. So it does without DYNMODE's
/// dimension input.
#[test]
fn dyndigrip_picks_the_dimensions() {
    let (mut app, _) = hot_vertex(0, &[], false);
    for (value, wanted) in [
        (1, vec![DynRole::Distance]),
        (6, vec![DynRole::LengthChange, DynRole::Angle]),
        (8, vec![DynRole::AngleChange]),
        (31, FOUR.to_vec()),
    ] {
        app.prefs.dyn_grip_dimensions = value;
        app.sync_dyn_fields();
        assert_eq!(roles(&app), wanted, "DYNDIGRIP {value}");
        assert_at(anchor(&app), 100.0, 0.0);
    }
    for (dimensions, mode) in [(0, 3), (16, 3), (31, 1)] {
        app.prefs.dyn_grip_dimensions = dimensions;
        app.prefs.dyn_mode = mode;
        app.sync_dyn_fields();
        assert_eq!(roles(&app), [DynRole::Distance, DynRole::Angle]);
        assert_at(anchor(&app), 0.0, 0.0);
        assert_eq!(shown(&app).len(), 2);
    }
}

/// DYNDIVIS: the box in focus, its pair or all four of the segment. A typed
/// value stays in sight.
#[test]
fn dyndivis_says_how_many_show_at_once() {
    let (mut app, _) = hot_vertex(1, &[], false);
    assert_eq!(app.prefs.dyn_grip_visible, 1, "two at a time by default");
    assert_eq!(shown(&app), FOUR[..2]);
    tab(&mut app, 2);
    assert_eq!(shown(&app), FOUR[2..]);
    app.prefs.dyn_grip_visible = 0;
    assert_eq!(shown(&app), [DynRole::Angle]);
    app.prefs.dyn_grip_visible = 2;
    assert_eq!(shown(&app), FOUR);

    let (mut app, _) = hot_vertex(1, &[], false);
    tab(&mut app, 1);
    type_chars(&mut app, "80");
    tab(&mut app, 1);
    assert_eq!(
        shown(&app),
        [DynRole::Distance, DynRole::Angle, DynRole::AngleChange]
    );
}

/// A comma makes the typed value the X of an offset from the grip.
#[test]
fn a_comma_measures_an_offset_from_the_grip() {
    let (mut app, _) = hot_vertex(1, &[], false);
    type_chars(&mut app, "5,");
    assert_eq!(roles(&app), [DynRole::X, DynRole::Y]);
    assert_at(anchor(&app), 100.0, 0.0);
    assert_eq!(shown(&app).len(), 2);
}

/// SETVAR reads and writes both, within their ranges, without marking the
/// drawing modified.
#[test]
fn setvar_answers_for_dyndigrip_and_dyndivis() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    assert_eq!(
        (app.prefs.dyn_grip_dimensions, app.prefs.dyn_grip_visible),
        (31, 1)
    );
    app.tabs[i].dirty = false;
    let _ = app.dispatch_command("SETVAR DYNDIGRIP 5");
    let _ = app.dispatch_command("SETVAR DYNDIVIS 2");
    assert_eq!(
        (app.prefs.dyn_grip_dimensions, app.prefs.dyn_grip_visible),
        (5, 2)
    );
    let _ = app.dispatch_command("SETVAR DYNDIGRIP 32");
    let _ = app.dispatch_command("SETVAR DYNDIVIS 3");
    assert_eq!(
        (app.prefs.dyn_grip_dimensions, app.prefs.dyn_grip_visible),
        (5, 2)
    );
    assert!(!app.tabs[i].dirty, "a program setting");
}
