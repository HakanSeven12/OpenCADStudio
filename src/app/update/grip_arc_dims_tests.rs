//! The dimensions of an arc's hot end: length, length change, angle, angle
//! change and radius, read at the cursor and typed. The middle grip has the
//! radius.

use crate::app::{Message, OpenCADStudio};
use crate::command::{DynGuide, DynRole};
use crate::scene::pick::grip::GripEdit;
use crate::ui::command_line::CommandLineMsg;
use document::entities::Arc;
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;
use std::f64::consts::{FRAC_PI_2, TAU};

const CENTRE: usize = 0;
const START: usize = 1;
const END: usize = 2;
const MIDDLE: usize = 3;

/// The quarter circle of radius 100 round the origin, from (100,0) to
/// (0,100), with its grip `grip_id` hot and the cursor on it.
fn hot_arc(grip_id: usize) -> (OpenCADStudio, Handle) {
    hot_arc_facing(grip_id, Vector3::new(0.0, 0.0, 1.0))
}

fn hot_arc_facing(grip_id: usize, normal: Vector3) -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = true;
    let i = app.active_tab;
    let mut arc = Arc::from_coords(0.0, 0.0, 0.0, 100.0, 0.0, FRAC_PI_2);
    arc.normal = normal;
    let grip = {
        let curve = crate::entities::curve::arc_curve(&arc);
        DVec3::from_array(curve.point_at([0.0, 0.0, 1.0, 0.5][grip_id]))
    };
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .add_entity(EntityType::Arc(arc))
        .expect("an arc");
    app.tabs[i].active_grip = Some(GripEdit::single(handle, grip_id, false, grip));
    app.tabs[i].last_cursor_world = grip;
    // A session always has a pointer position; the commit reads it.
    app.tabs[i].scene.selection.borrow_mut().input.last_move_pos =
        Some(iced::Point::new(400.0, 300.0));
    app.sync_dyn_fields();
    (app, handle)
}

fn type_chars(app: &mut OpenCADStudio, text: &str) {
    for c in text.chars() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(
            c.to_string(),
        )));
    }
}

/// Type each text into its box, Tab between them.
fn type_boxes(app: &mut OpenCADStudio, texts: &[&str]) {
    for (n, text) in texts.iter().enumerate() {
        if n > 0 {
            let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
        }
        type_chars(app, text);
    }
}

fn enter(app: &mut OpenCADStudio) {
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn arc_of(app: &OpenCADStudio, handle: Handle) -> Arc {
    let document = &app.tabs[app.active_tab].scene.session.document;
    match document.get_entity(handle) {
        Some(EntityType::Arc(arc)) => arc.clone(),
        other => panic!("an arc, not {other:?}"),
    }
}

/// The arc after the texts are typed for its hot grip and entered.
fn typed_arc(grip_id: usize, texts: &[&str]) -> Arc {
    let (mut app, handle) = hot_arc(grip_id);
    type_boxes(&mut app, texts);
    enter(&mut app);
    assert!(app.tabs[app.active_tab].active_grip.is_none(), "placed");
    arc_of(&app, handle)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn sweep(arc: &Arc) -> f64 {
    (arc.end_angle - arc.start_angle).rem_euclid(TAU)
}

fn assert_own_circle(arc: &Arc) {
    assert!(near(arc.radius, 100.0), "{arc:?}");
    assert!(
        near(arc.center.x, 0.0) && near(arc.center.y, 0.0),
        "{arc:?}"
    );
}

fn roles(app: &OpenCADStudio) -> Vec<DynRole> {
    let fields = &app.tabs[app.active_tab].dyn_fields;
    fields.iter().map(|field| field.role).collect()
}

const FOUR: [DynRole; 4] = [
    DynRole::LengthChange,
    DynRole::Distance,
    DynRole::Angle,
    DynRole::Radius,
];

#[test]
fn an_arc_end_shows_its_dimensions_from_the_centre() {
    for grip_id in [START, END] {
        let (app, _) = hot_arc(grip_id);
        let tab = &app.tabs[app.active_tab];
        assert_eq!(roles(&app), FOUR);
        assert_eq!(tab.dyn_guide, DynGuide::ArcDim);
        assert!(tab.dyn_anchor.expect("an anchor").length() < 1e-9);
    }
}

/// The centre grip and an arc out of the UCS plane keep the distance and the
/// angle from where the grip was.
#[test]
fn other_arc_grips_keep_their_own_base() {
    let tilted = Vector3::new(1.0, 0.0, 0.0);
    for (app, _) in [
        hot_arc(CENTRE),
        hot_arc_facing(END, tilted),
        hot_arc_facing(MIDDLE, tilted),
    ] {
        assert_eq!(roles(&app), [DynRole::Distance, DynRole::Angle]);
        assert_eq!(app.tabs[app.active_tab].dyn_guide, DynGuide::Polar);
    }
}

/// A typed length keeps the circle, and it can end short of the middle.
#[test]
fn a_typed_length_keeps_the_circle() {
    for length in ["150", "50"] {
        let arc = typed_arc(END, &["", length]);
        assert_own_circle(&arc);
        assert!(near(arc.start_angle.sin(), 0.0), "{arc:?}");
        assert!(near(sweep(&arc) * 100.0, length.parse().unwrap()));
    }
    // From the start grip the end stays.
    let arc = typed_arc(START, &["-20"]);
    assert_own_circle(&arc);
    assert!(near(arc.end_angle.rem_euclid(TAU), FRAC_PI_2), "{arc:?}");
    assert!(near(sweep(&arc), FRAC_PI_2 - 0.2), "{arc:?}");
}

#[test]
fn a_typed_angle_places_the_end_round_the_centre() {
    let arc = typed_arc(END, &["", "", "120"]);
    assert_own_circle(&arc);
    assert!(near(sweep(&arc).to_degrees(), 120.0), "{arc:?}");
}

/// A typed radius keeps the other end and the middle the arc had, and goes
/// with a length.
#[test]
fn a_typed_radius_keeps_the_other_end_and_the_middle() {
    let on_circle =
        |arc: &Arc, x: f64, y: f64| near((arc.center.x - x).hypot(arc.center.y - y), arc.radius);
    let half = 100.0 * std::f64::consts::FRAC_1_SQRT_2;
    let arc = typed_arc(END, &["", "", "", "200"]);
    assert!(near(arc.radius, 200.0), "{arc:?}");
    assert!(on_circle(&arc, 100.0, 0.0) && on_circle(&arc, half, half));

    let arc = typed_arc(END, &["", "90", "", "200"]);
    assert!(near(arc.radius, 200.0), "{arc:?}");
    assert!(on_circle(&arc, 100.0, 0.0) && on_circle(&arc, half, half));
    assert!(near(sweep(&arc) * 200.0, 90.0), "{arc:?}");
}

/// The three that say where the end is free each other; the radius stays.
#[test]
fn only_the_radius_goes_with_another_value() {
    let (mut app, _) = hot_arc(END);
    type_boxes(&mut app, &["5", "", "45", "200", "7"]);
    let fields = &app.tabs[app.active_tab].dyn_fields;
    let typed: Vec<_> = fields.iter().map(|field| field.buffer.as_deref()).collect();
    assert_eq!(typed, [Some("7"), None, None, Some("200")]);
}

/// No arc of that radius reaches both points: the grip waits for another
/// value and the arc stays.
#[test]
fn a_radius_too_small_places_nothing() {
    let (mut app, handle) = hot_arc(END);
    type_boxes(&mut app, &["", "", "", "5"]);
    enter(&mut app);
    assert!(app.tabs[app.active_tab].active_grip.is_some(), "still hot");
    assert_own_circle(&arc_of(&app, handle));
}

/// The arc is rebuilt from the one that was picked up, not from the shape
/// the drag left, as one undo step.
#[test]
fn a_value_typed_after_a_drag_starts_from_the_picked_arc() {
    let (mut app, handle) = hot_arc(END);
    let i = app.active_tab;
    let original = EntityType::Arc(arc_of(&app, handle));
    app.grip_edit.grip_originals = vec![(handle, original)];
    let dragged = DVec3::new(-80.0, 160.0, 0.0);
    app.tabs[i].scene.apply_grip(
        handle,
        END,
        crate::scene::model::object::GripApply::Absolute(dragged),
    );
    app.tabs[i].last_cursor_world = dragged;
    app.sync_dyn_fields();
    assert!(arc_of(&app, handle).radius > 101.0, "the drag reshaped it");
    type_boxes(&mut app, &["", "150"]);
    enter(&mut app);
    let arc = arc_of(&app, handle);
    assert_own_circle(&arc);
    assert!(near(sweep(&arc), 1.5), "{arc:?}");
    assert_eq!(app.tabs[i].history.undo_stack.len(), 1, "one undo step");
}

#[test]
fn the_boxes_follow_the_cursor() {
    let (app, _) = hot_arc(END);
    let read = |role, x: f64, y: f64| {
        let text = app
            .grip_dimension_text(app.active_tab, role, DVec3::new(x, y, 0.0))
            .expect("a box");
        text.parse::<f64>().expect("a plain number")
    };
    let close = |a: f64, b: f64| (a - b).abs() < 1e-2;
    // At the end it had, then half the circle further on.
    assert!(close(read(DynRole::Distance, 0.0, 100.0), 157.08));
    assert_eq!(read(DynRole::LengthChange, 0.0, 100.0), 0.0);
    assert!(close(read(DynRole::Radius, 0.0, 100.0), 100.0));
    assert!(close(read(DynRole::Distance, -100.0, 0.0), 314.16));
    assert!(close(read(DynRole::LengthChange, -100.0, 0.0), 157.08));
    assert!(close(read(DynRole::Angle, -100.0, 0.0), 180.0));
}

/// The middle grip shows the radius alone, from the centre the arc gets.
#[test]
fn the_middle_grip_shows_the_radius() {
    let (mut app, _) = hot_arc(MIDDLE);
    let i = app.active_tab;
    assert_eq!(roles(&app), [DynRole::Radius]);
    assert_eq!(app.tabs[i].dyn_guide, DynGuide::ArcDim);
    let cursor = DVec3::new(60.0, 60.0, 0.0);
    app.tabs[i].last_cursor_world = cursor;
    app.sync_dyn_fields();
    let centre = app.tabs[i].dyn_anchor.expect("an anchor");
    for point in [DVec3::X * 100.0, DVec3::Y * 100.0] {
        assert!(near(centre.distance(point), centre.distance(cursor)));
    }
    let text = app.grip_dimension_text(i, DynRole::Radius, cursor);
    let shown: f64 = text.expect("a box").parse().expect("a plain number");
    assert!((shown - centre.distance(cursor)).abs() < 1e-2);

    app.prefs.dyn_grip_dimensions = 15;
    app.sync_dyn_fields();
    assert_eq!(roles(&app), [DynRole::Distance, DynRole::Angle]);
}

/// A radius typed for the middle grip keeps both ends. The cursor says on
/// which side the arc is and whether it is the long one.
#[test]
fn a_radius_typed_for_the_middle_keeps_both_ends() {
    let half = 100.0 * std::f64::consts::FRAC_1_SQRT_2;
    // The cursor on the arc, across the chord and far out; the sine of half
    // the sweep is half the chord over the radius.
    for (cursor, long) in [
        (DVec3::new(half, half, 0.0), false),
        (DVec3::new(20.0, 20.0, 0.0), false),
        (DVec3::new(200.0, 200.0, 0.0), true),
    ] {
        let (mut app, handle) = hot_arc(MIDDLE);
        let i = app.active_tab;
        app.tabs[i].last_cursor_world = cursor;
        app.sync_dyn_fields();
        type_boxes(&mut app, &["200"]);
        enter(&mut app);
        let arc = arc_of(&app, handle);
        assert!(near(arc.radius, 200.0), "{arc:?}");
        for (x, y) in [(100.0, 0.0), (0.0, 100.0)] {
            let away = (arc.center.x - x).hypot(arc.center.y - y);
            assert!(near(away, 200.0), "{arc:?}");
        }
        let short = 2.0 * (half / 200.0).asin();
        let expected = if long { TAU - short } else { short };
        assert!(near(sweep(&arc), expected), "{arc:?}");
        let middle = arc.start_angle + sweep(&arc) * 0.5;
        let bulge = arc.center.x + arc.center.y + 200.0 * (middle.cos() + middle.sin());
        assert_eq!(bulge > 100.0, cursor.x + cursor.y > 100.0, "{arc:?}");
        assert_eq!(app.tabs[i].history.undo_stack.len(), 1, "one undo step");
    }
    // Half the chord is 70.7: no arc of radius 50 has both ends.
    let (mut app, handle) = hot_arc(MIDDLE);
    type_boxes(&mut app, &["50"]);
    enter(&mut app);
    assert!(app.tabs[app.active_tab].active_grip.is_some(), "still hot");
    assert_own_circle(&arc_of(&app, handle));
}

/// Tab at the angle shows the angle alone, and so the radius.
#[test]
fn the_angle_and_the_radius_show_alone() {
    let (mut app, _) = hot_arc(END);
    let i = app.active_tab;
    for (active, wanted) in [(0, &FOUR[..2]), (1, &FOUR[..2]), (2, &FOUR[2..3]), (3, &FOUR[3..])] {
        app.tabs[i].dyn_active = active;
        let shown: Vec<_> = (0..FOUR.len())
            .filter(|index| app.dyn_box_visible(i, *index))
            .map(|index| FOUR[index])
            .collect();
        assert_eq!(shown, wanted);
    }
}

/// Bit 16 of DYNDIGRIP is the radius.
#[test]
fn dyndigrip_16_is_the_radius() {
    let (mut app, _) = hot_arc(END);
    app.prefs.dyn_grip_dimensions = 16;
    app.sync_dyn_fields();
    assert_eq!(roles(&app), [DynRole::Radius]);
    app.prefs.dyn_grip_dimensions = 15;
    app.sync_dyn_fields();
    assert_eq!(roles(&app), FOUR[..3]);
}
