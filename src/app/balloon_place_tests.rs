//! A balloon is stored where the end of its leader touches it, when it is made and
//! after each edit that changes its size or how it is attached: what opens the
//! drawing next draws it where it is stored.

use document::entities::attribute_definition::{HorizontalAlignment, VerticalAlignment};
use document::entities::{
    AttributeDefinition, Circle, EntityType, LwPolyline, LwVertex, MultiLeader,
};
use document::objects::{LeaderContentType, MultiLeaderStyle, ObjectContextKind, ObjectType};
use document::tables::BlockRecord;
use document::types::Vector3;
use document::Handle;
use glam::{DVec3, Mat4};

use super::{Message, OpenCADStudio};
use crate::command::{EntityTransform, StepInput};
use crate::entities::annotative::{create_annotation_context, scale_handle_by_name};
use crate::entities::block_ref::insert_transform;
use crate::entities::multileader::{
    block_content_insert, grips, landing_end, set_block_attribute_value,
};
use crate::entities::multileader_text::settle;
use crate::modules::annotate::mleader_cmd::build_mleader;
use crate::scene::model::object::GripApply;
use crate::ui::properties::PropMsg;

fn at(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn polygon(corners: &[[f64; 2]]) -> EntityType {
    let mut outline = LwPolyline::new();
    outline.is_closed = true;
    outline.vertices = corners
        .iter()
        .map(|&[x, y]| LwVertex::from_coords(x, y))
        .collect();
    EntityType::LwPolyline(outline)
}

/// Half as high as the triangle, which stands on its insertion point and is six wide.
const HALF: f64 = 2.598_076_211_353_316;

/// A drawing with a circle, a triangle, a box by its corner and a wide box.
fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    for (name, piece) in [
        (
            "ROUND",
            EntityType::Circle(Circle::from_center_radius(at(0.0, 0.0), 3.0)),
        ),
        (
            "TRIANGLE",
            polygon(&[[-3.0, 0.0], [3.0, 0.0], [0.0, 2.0 * HALF]]),
        ),
        (
            "CORNER",
            polygon(&[[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [0.0, 4.0]]),
        ),
        (
            "WIDE",
            polygon(&[[-5.0, -2.0], [5.0, -2.0], [5.0, 2.0], [-5.0, 2.0]]),
        ),
    ] {
        let mut record = BlockRecord::new(name);
        record.handle = document.allocate_handle();
        let mut piece = piece;
        piece.common_mut().owner_handle = record.handle;
        document.block_records.add(record).expect("a new block");
        document.add_entity(piece).expect("its piece");
    }
    app
}

fn balloons(app: &OpenCADStudio) -> Vec<MultiLeader> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let balloons = document.entities().filter_map(|entity| match entity {
        EntityType::MultiLeader(ml) => Some((**ml).clone()),
        _ => None,
    });
    balloons.collect()
}

fn balloon(app: &OpenCADStudio, handle: Handle) -> MultiLeader {
    let mut all = balloons(app).into_iter();
    all.find(|ml| ml.common.handle == handle)
        .expect("the balloon")
}

/// Run MLEADER for a balloon with `block` and a landing four long. `picks` are its
/// arrowhead and its elbow or, with the content first, the block and the arrowhead.
fn make(app: &mut OpenCADStudio, block: &str, content_first: bool, picks: [[f64; 2]; 2]) -> Handle {
    let _ = app.run_command_line("MLEADER");
    for answer in ["O", "C", "B", block, "A", "Y", "4", "X"] {
        let _ = app.feed_command(StepInput::Text(answer.into()));
    }
    if content_first {
        let _ = app.feed_command(StepInput::Text("C".into()));
    }
    for [x, y] in picks {
        let _ = app.feed_command(StepInput::Point(DVec3::new(x, y, 0.0)));
    }
    balloons(app).last().expect("a new balloon").common.handle
}

/// A balloon whose landing ends 16 to the right of its arrowhead, or to the left.
fn beside(app: &mut OpenCADStudio, block: &str, side: f64) -> Handle {
    make(app, block, false, [[0.0, -1.0], [12.0 * side, 9.0]])
}

fn drawn(app: &OpenCADStudio, ml: &MultiLeader) -> Vector3 {
    let document = &app.tabs[app.active_tab].scene.session.document;
    block_content_insert(document, ml)
        .expect("a block")
        .insert_point
}

fn end_of_the_landing(ml: &MultiLeader) -> Vector3 {
    landing_end(ml, &ml.context.leader_roots[0], 1.0)
}

#[track_caller]
fn assert_at(got: Vector3, want: Vector3, what: &str) {
    assert!(
        (got - want).length() < 1e-6,
        "{what}: {got:?} is not {want:?}"
    );
}

/// The balloon is drawn where it is stored, and stored where its landing asks, with
/// the matrix it is drawn with.
#[track_caller]
fn assert_stands(app: &OpenCADStudio, ml: &MultiLeader, what: &str) {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let stored = &ml.context;
    let mut asked = ml.clone();
    settle(&mut asked, document);
    let place = asked.context.block_content_location;
    let what_is = |part: &str| format!("{what}, {part}");
    assert_at(stored.block_content_location, place, &what_is("stored"));
    assert_at(drawn(app, ml), place, &what_is("drawn"));
    let drawn = block_content_insert(document, ml).expect("a block");
    let drawn = insert_transform(document, &drawn).matrix.m.concat();
    let same = |(a, b): (&f64, &f64)| (a - b).abs() < 1e-9;
    let matrix = stored.transform_matrix;
    assert!(
        matrix.iter().zip(&drawn).all(same),
        "{what}: {matrix:?} is not {drawn:?}"
    );
}

fn select(app: &mut OpenCADStudio, handle: Handle) {
    app.tabs[app.active_tab].scene.select_entity(handle, true);
    app.refresh_properties();
}

fn type_property(app: &mut OpenCADStudio, handle: Handle, field: &'static str, value: &str) {
    select(app, handle);
    let value = value.into();
    let _ = app.update(Message::Prop(PropMsg::GeomInput { field, value }));
    let _ = app.update(Message::Prop(PropMsg::GeomCommit(field)));
}

fn choose_property(app: &mut OpenCADStudio, handle: Handle, field: &'static str, value: &str) {
    select(app, handle);
    let value = value.into();
    let _ = app.update(Message::Prop(PropMsg::GeomChoiceChanged { field, value }));
}

fn hide_the_landing(app: &mut OpenCADStudio, handle: Handle) {
    select(app, handle);
    let _ = app.update(Message::Prop(PropMsg::BoolToggle("enable_dogleg")));
}

fn transform(app: &mut OpenCADStudio, handle: Handle, by: EntityTransform) {
    app.tabs[app.active_tab]
        .scene
        .transform_entities(&[handle], &by);
}

/// A style that asks for another block, twice as large, at the end of a longer
/// landing.
fn take_a_style(app: &mut OpenCADStudio, handle: Handle) {
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    let mut style = MultiLeaderStyle::new("TAGS");
    style.handle = document.allocate_handle();
    style.content_type = LeaderContentType::Block;
    style.block_content_handle = document.block_records.get("WIDE").map(|block| block.handle);
    style.landing_distance = 9.0;
    style.scale_factor = 2.0;
    document
        .objects
        .insert(style.handle, ObjectType::MultiLeaderStyle(Box::new(style)));
    choose_property(app, handle, "mleader_style", "TAGS");
}

fn match_a_larger_one(app: &mut OpenCADStudio, handle: Handle) {
    let other = beside(app, "WIDE", 1.0);
    type_property(app, other, "block_scale", "3");
    let _ = app.run_command_line("MATCHPROP");
    let _ = app.feed_command(StepInput::EntityPick(other, DVec3::ZERO));
    let _ = app.feed_command(StepInput::SelectionComplete(vec![handle]));
}

type Edit = fn(&mut OpenCADStudio, Handle);

fn edits() -> [(&'static str, Edit); 15] {
    [
        ("landing distance", |app, ml| {
            type_property(app, ml, "landing_distance", "10")
        }),
        ("overall scale", |app, ml| {
            type_property(app, ml, "scale_factor", "2")
        }),
        ("scale", |app, ml| {
            type_property(app, ml, "block_scale", "2")
        }),
        ("source block", |app, ml| {
            choose_property(app, ml, "block_content_handle", "WIDE")
        }),
        ("attachment", |app, ml| {
            choose_property(app, ml, "block_connection_type", "Insertion point")
        }),
        ("attachment, then landing distance", |app, ml| {
            choose_property(app, ml, "block_connection_type", "Insertion point");
            type_property(app, ml, "landing_distance", "10");
        }),
        ("attachment, landing distance and back", |app, ml| {
            choose_property(app, ml, "block_connection_type", "Insertion point");
            type_property(app, ml, "landing_distance", "10");
            choose_property(app, ml, "block_connection_type", "Extents");
        }),
        ("no landing", hide_the_landing),
        ("attachment, then no landing", |app, ml| {
            choose_property(app, ml, "block_connection_type", "Insertion point");
            hide_the_landing(app, ml);
        }),
        ("style", take_a_style),
        ("MATCHPROP", match_a_larger_one),
        ("moved", |app, ml| {
            transform(
                app,
                ml,
                EntityTransform::Translate(DVec3::new(5.0, 7.0, 0.0)),
            )
        }),
        ("scaled", |app, ml| {
            transform(
                app,
                ml,
                EntityTransform::Scale {
                    center: DVec3::ONE,
                    factor: 2.0,
                },
            )
        }),
        ("turned", |app, ml| {
            let (center, axis) = (DVec3::ONE, DVec3::Z);
            transform(
                app,
                ml,
                EntityTransform::Rotate {
                    center,
                    axis,
                    angle_rad: 0.5,
                },
            )
        }),
        ("mirrored", |app, ml| {
            let (p1, p2) = (DVec3::new(-3.0, 2.0, 0.0), DVec3::new(5.0, 9.0, 0.0));
            transform(
                app,
                ml,
                EntityTransform::Mirror {
                    p1,
                    p2,
                    working_normal: DVec3::Z,
                },
            )
        }),
    ]
}

#[test]
fn an_edited_balloon_is_stored_where_its_leader_touches_it() {
    for (name, edit) in edits() {
        for block in ["ROUND", "TRIANGLE", "CORNER"] {
            for side in [1.0, -1.0] {
                let what = format!("{name}, {block}, {side}");
                let mut app = new_app();
                let handle = beside(&mut app, block, side);
                assert_stands(&app, &balloon(&app, handle), &format!("{what}, made"));
                edit(&mut app, handle);
                assert_stands(&app, &balloon(&app, handle), &what);
            }
        }
    }
}

/// The gap of a multileader is that of a text: the leader reaches the balloon,
/// however it is attached.
#[test]
fn a_longer_landing_reaches_a_balloon_held_by_its_insertion_point() {
    let mut app = new_app();
    let handle = beside(&mut app, "ROUND", 1.0);
    choose_property(&mut app, handle, "block_connection_type", "Insertion point");
    assert_at(
        drawn(&app, &balloon(&app, handle)),
        at(19.0, 9.0),
        "held by its middle",
    );
    type_property(&mut app, handle, "landing_distance", "10");
    let ml = balloon(&app, handle);
    assert_at(
        end_of_the_landing(&ml),
        at(22.0, 9.0),
        "the end of the landing",
    );
    assert_at(drawn(&app, &ml), at(25.0, 9.0), "three further, its radius");
}

/// A leader that has no landing to show runs on to the insertion point it is
/// attached by.
#[test]
fn a_balloon_held_by_its_insertion_point_is_reached_without_a_landing() {
    let mut app = new_app();
    let handle = beside(&mut app, "ROUND", 1.0);
    choose_property(&mut app, handle, "block_connection_type", "Insertion point");
    hide_the_landing(&mut app, handle);
    let ml = balloon(&app, handle);
    assert_at(drawn(&app, &ml), at(16.0, 9.0), "the end of the landing");
}

/// Where the block of a new balloon stands, on each side of its arrowhead.
#[test]
fn a_new_balloon_is_touched_by_its_leader() {
    for (block, side, place) in [
        ("ROUND", 1.0, at(19.0, 9.0)),
        ("ROUND", -1.0, at(-19.0, 9.0)),
        ("TRIANGLE", 1.0, at(17.5, 9.0 - HALF)),
        ("TRIANGLE", -1.0, at(-17.5, 9.0 - HALF)),
        ("CORNER", 1.0, at(16.0, 7.0)),
        ("CORNER", -1.0, at(-24.0, 7.0)),
    ] {
        let mut app = new_app();
        let handle = beside(&mut app, block, side);
        let ml = balloon(&app, handle);
        let what = format!("{block}, {side}");
        assert_at(end_of_the_landing(&ml), at(16.0 * side, 9.0), &what);
        assert_at(ml.context.block_content_location, place, &what);
        assert_stands(&app, &ml, &what);
    }
}

/// With the content first the picked point is the insertion point of the block, and
/// its leader comes to the side the arrowhead is on (measured).
#[test]
fn a_balloon_placed_first_stays_where_it_was_picked() {
    let picked = at(2.0, 5.0);
    for (block, arrow, end) in [
        ("ROUND", -20.0, at(-3.0, 0.0)),
        ("ROUND", 20.0, at(3.0, 0.0)),
        ("TRIANGLE", -20.0, at(-1.5, HALF)),
        ("TRIANGLE", 20.0, at(1.5, HALF)),
        ("CORNER", -20.0, at(0.0, 2.0)),
        ("CORNER", 30.0, at(8.0, 2.0)),
    ] {
        let mut app = new_app();
        let handle = make(
            &mut app,
            block,
            true,
            [[picked.x, picked.y], [arrow, -10.0]],
        );
        let ml = balloon(&app, handle);
        let what = format!("{block}, arrowhead at {arrow}");
        assert_at(ml.context.block_content_location, picked, &what);
        assert_at(end_of_the_landing(&ml), picked + end, &what);
        assert_stands(&app, &ml, &what);
    }
}

/// Dragged over its arrowhead a balloon is met from its other side, and stays where
/// it was left.
#[test]
fn a_balloon_dragged_over_its_arrowhead_is_touched_on_its_other_side() {
    for (block, end) in [
        ("ROUND", at(-37.0, 5.0)),
        ("TRIANGLE", at(-38.5, 5.0 + HALF)),
        ("CORNER", at(-32.0, 7.0)),
    ] {
        let mut app = new_app();
        let handle = beside(&mut app, block, 1.0);
        let grip = grips(&balloon(&app, handle))
            .last()
            .expect("the grip of the block")
            .id;
        let to = GripApply::Absolute(DVec3::new(-40.0, 5.0, 0.0));
        app.tabs[app.active_tab].scene.apply_grip(handle, grip, to);
        let ml = balloon(&app, handle);
        assert_at(ml.context.block_content_location, at(-40.0, 5.0), block);
        assert_eq!(ml.context.leader_roots[0].direction.x, -1.0, "{block}");
        assert_at(end_of_the_landing(&ml), end, block);
        assert_stands(&app, &ml, block);
    }
}

/// Balloons are gathered from the picked point on: a row goes to the right, a column
/// down and wrapped rows one below the other. The leader of the last one comes from the
/// side its arrowhead is on, to that end of the first row or to the foot of a column
/// (measured).
#[test]
fn gathered_balloons_stand_where_they_are_gathered() {
    let row: [[f64; 2]; 3] = [[0.0, 0.0], [6.0, 0.0], [12.0, 0.0]];
    let column = [[0.0, 0.0], [0.0, -6.0], [0.0, -12.0]];
    let wrapped = [[0.0, 0.0], [6.0, 0.0], [0.0, -6.0]];
    for (layout, steps, from_the_left, from_the_right) in [
        (vec!["H"], row, 0, 2),
        (vec!["V"], column, 2, 2),
        (vec!["W", "N", "2"], wrapped, 0, 1),
    ] {
        for (x, joined, along) in [(50.0, from_the_left, 1.0), (-50.0, from_the_right, -1.0)] {
            for side in [1.0, -1.0] {
                let what = format!("{layout:?} at {x}, {side}");
                let mut app = new_app();
                let handles = [1.0, -1.0, side].map(|side| beside(&mut app, "ROUND", side));
                let up = EntityTransform::Translate(DVec3::new(0.0, 30.0, 0.0));
                transform(&mut app, handles[2], up);
                let _ = app.run_command_line("MLEADERCOLLECT");
                let _ = app.feed_command(StepInput::SelectionComplete(handles.to_vec()));
                let _ = app.feed_command(StepInput::Enter);
                for option in &layout {
                    let _ = app.feed_command(StepInput::Text((*option).into()));
                }
                let _ = app.feed_command(StepInput::Point(DVec3::new(x, 20.0, 0.0)));
                for (i, (handle, [dx, dy])) in handles.into_iter().zip(steps).enumerate() {
                    let ml = balloon(&app, handle);
                    let place = at(x + dx, 20.0 + dy);
                    assert_at(drawn(&app, &ml), place, &what);
                    assert_stands(&app, &ml, &what);
                    let roots = &ml.context.leader_roots;
                    assert_eq!(roots.len(), usize::from(i == joined), "{what}, {i}");
                    let Some(root) = roots.first() else { continue };
                    assert_eq!(root.lines[0].points, [at(0.0, 29.0)], "{what}");
                    assert_at(root.direction, at(along, 0.0), &what);
                    assert_at(end_of_the_landing(&ml), place - at(3.0 * along, 0.0), &what);
                }
            }
        }
    }
}

/// Run a command that takes or gives a leader of a multileader at one point.
fn edit_leaders(app: &mut OpenCADStudio, command: &str, handle: Handle, at: [f64; 2]) {
    let _ = app.run_command_line(command);
    let _ = app.feed_command(StepInput::EntityPick(handle, DVec3::ZERO));
    let _ = app.feed_command(StepInput::Point(DVec3::new(at[0], at[1], 0.0)));
    let _ = app.feed_command(StepInput::Enter);
}

/// A balloon that loses its leader stays where it was, and the next one it is given
/// comes to it from the side of its arrowhead.
#[test]
fn a_balloon_stays_as_its_leaders_come_and_go() {
    for (block, from_the_left, from_the_right) in [
        ("ROUND", at(16.0, 9.0), at(22.0, 9.0)),
        ("TRIANGLE", at(16.0, 9.0), at(19.0, 9.0)),
        ("CORNER", at(16.0, 9.0), at(24.0, 9.0)),
    ] {
        let mut app = new_app();
        let handle = beside(&mut app, block, 1.0);
        let place = drawn(&app, &balloon(&app, handle));
        let mut arrow = [0.0, -1.0];
        for (next, end) in [
            ([60.0, 20.0], from_the_right),
            ([-20.0, 2.0], from_the_left),
        ] {
            edit_leaders(&mut app, "AIMLEADEREDITREMOVE", handle, arrow);
            let ml = balloon(&app, handle);
            assert!(ml.context.leader_roots.is_empty(), "{block}");
            assert_at(drawn(&app, &ml), place, block);
            assert_stands(&app, &ml, block);
            edit_leaders(&mut app, "AIMLEADEREDITADD", handle, next);
            let ml = balloon(&app, handle);
            assert_at(drawn(&app, &ml), place, block);
            assert_at(end_of_the_landing(&ml), end, block);
            assert_stands(&app, &ml, block);
            arrow = next;
        }
    }
}

/// The first leader given to a text comes to it as the one it had did, however wide the
/// text is.
#[test]
fn a_text_is_given_its_leader_back() {
    let wide = "A NOTE THAT IS MANY TIMES WIDER THAN IT IS HIGH, OVER OR UNDER ITS LEADER";
    for text in ["NOTE", wide] {
        for (elbow, direction) in [
            ([12.0, 9.0], "Horizontal"),
            ([-12.0, 9.0], "Horizontal"),
            ([12.0, 9.0], "Vertical"),
            ([12.0, -9.0], "Vertical"),
        ] {
            let mut app = new_app();
            let points = [DVec3::ZERO, DVec3::new(elbow[0], elbow[1], 0.0)];
            let label = build_mleader(text, &points, None, Mat4::IDENTITY, None, 1.0);
            let label = EntityType::MultiLeader(Box::new(label));
            let handle = app.tabs[app.active_tab].scene.add_entity(label);
            choose_property(&mut app, handle, "text_attachment_direction", direction);
            let was = balloon(&app, handle).context;
            edit_leaders(&mut app, "AIMLEADEREDITREMOVE", handle, [0.0, 0.0]);
            assert!(balloon(&app, handle).context.leader_roots.is_empty());
            edit_leaders(&mut app, "AIMLEADEREDITADD", handle, [0.0, 0.0]);
            let is = balloon(&app, handle).context;
            let what = format!("{text}, {direction}, {elbow:?}");
            assert_at(is.text_location, was.text_location, &what);
            let [was, is] = [&was, &is].map(|context| &context.leader_roots[0]);
            assert_at(is.connection_point, was.connection_point, &what);
            assert_at(is.direction, was.direction, &what);
            assert_eq!(is.landing_distance, was.landing_distance, "{what}");
        }
    }
}

/// Give a balloon a second annotation scale, where its landing is eight long and `edit`
/// changes it.
fn at_a_second_scale(app: &mut OpenCADStudio, handle: Handle, edit: fn(&mut MultiLeader)) {
    choose_property(app, handle, "annotative", "Yes");
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    let scale = scale_handle_by_name(document, SCALE).expect("a scale of every drawing");
    assert!(create_annotation_context(document, handle, scale));
    let mut ml = seen_at_the_scale(app, handle);
    ml.context.leader_roots[0].landing_distance = 8.0;
    edit(&mut ml);
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    for object in document.objects.values_mut() {
        if let ObjectType::ObjectContextData(leaf) = object {
            if leaf.scale == scale {
                leaf.kind = ObjectContextKind::MLeader(ml.context.clone());
            }
        }
    }
}

const SCALE: &str = "1:2";

/// A balloon as it is at the second scale.
fn seen_at_the_scale(app: &OpenCADStudio, handle: Handle) -> MultiLeader {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let scale = scale_handle_by_name(document, SCALE).expect("a scale of every drawing");
    let contexts = document.objects.values().filter_map(|object| match object {
        ObjectType::ObjectContextData(leaf) if leaf.scale == scale => match &leaf.kind {
            ObjectContextKind::MLeader(context) => Some(context.clone()),
            _ => None,
        },
        _ => None,
    });
    let [context] = &contexts.collect::<Vec<_>>()[..] else {
        panic!("one context for the scale");
    };
    let mut ml = balloon(app, handle);
    ml.context = context.clone();
    ml
}

/// What a balloon holds and how it is attached are the same at each of its annotation
/// scales, and there its landing asks for another place.
#[test]
fn another_block_goes_to_its_landing_at_each_annotation_scale() {
    let edits: [(&str, Edit); 4] = [
        ("source block", |app, ml| {
            choose_property(app, ml, "block_content_handle", "WIDE")
        }),
        ("attachment", |app, ml| {
            choose_property(app, ml, "block_connection_type", "Insertion point")
        }),
        ("no landing", hide_the_landing),
        ("MATCHPROP", |app, ml| {
            let other = beside(app, "ROUND", 1.0);
            choose_property(app, other, "block_connection_type", "Insertion point");
            let _ = app.run_command_line("MATCHPROP");
            let _ = app.feed_command(StepInput::EntityPick(other, DVec3::ZERO));
            let _ = app.feed_command(StepInput::SelectionComplete(vec![ml]));
        }),
    ];
    for (name, edit) in edits {
        let mut app = new_app();
        let handle = beside(&mut app, "TRIANGLE", 1.0);
        at_a_second_scale(&mut app, handle, |_| {});
        edit(&mut app, handle);
        assert_stands(&app, &balloon(&app, handle), name);
        let ml = seen_at_the_scale(&app, handle);
        assert_at(end_of_the_landing(&ml), at(20.0, 9.0), name);
        assert_stands(&app, &ml, &format!("{name}, at the second scale"));
    }
}

/// Older versions of this program left the block at the end of its landing, with no
/// matrix. It is stored where it is drawn as the drawing is saved, at each scale.
#[test]
fn a_saved_balloon_is_stored_where_it_is_drawn() {
    fn leave_behind(ml: &mut MultiLeader) {
        ml.context.content_base_point = end_of_the_landing(ml);
        ml.context.block_content_location = ml.context.content_base_point;
        ml.context.transform_matrix = MultiLeader::new().context.transform_matrix;
    }
    let mut app = new_app();
    let handle = beside(&mut app, "TRIANGLE", 1.0);
    at_a_second_scale(&mut app, handle, leave_behind);
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    if let Some(EntityType::MultiLeader(ml)) = document.get_entity_mut(handle) {
        leave_behind(ml);
    }
    let name = format!("ocs-balloon-{}.dwg", std::process::id());
    let path = std::env::temp_dir().join(name);
    let op = |op: &str| serde_json::json!({ "op": op, "path": path }).to_string();
    let saved = app.automation_op(&op("save"));
    assert_eq!(saved["ok"], true, "{saved}");
    let mut reopened = OpenCADStudio::new_for_test();
    let _ = reopened.automation_op(&op("open"));
    let _ = std::fs::remove_file(&path);
    for (ml, x, what) in [
        (balloon(&reopened, handle), 17.5, "saved"),
        (
            seen_at_the_scale(&reopened, handle),
            21.5,
            "at the second scale",
        ),
    ] {
        assert_at(ml.context.block_content_location, at(x, 9.0 - HALF), what);
        assert_stands(&reopened, &ml, what);
    }
}

/// Put a number in the middle of the circle, and a seven there in this balloon.
fn write_a_seven(app: &mut OpenCADStudio, handle: Handle) {
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    let mut number = AttributeDefinition::new("NUMBER".into(), "Number".into(), "1".into());
    let block = document.block_records.get("ROUND").expect("a block");
    number.common.owner_handle = block.handle;
    number.horizontal_alignment = HorizontalAlignment::Center;
    number.vertical_alignment = VerticalAlignment::Middle;
    number.height = 2.0;
    let number = document
        .add_entity(EntityType::AttributeDefinition(Box::new(number)))
        .expect("a new definition");
    match document.get_entity_mut(handle) {
        Some(EntityType::MultiLeader(ml)) => set_block_attribute_value(ml, number, 0, "7"),
        _ => panic!("no balloon"),
    };
}

/// MIRROR leaves the number of a balloon one to read, in the middle of its circle, and
/// EXPLODE leaves it there, in the attribute it belongs to.
#[test]
fn a_mirrored_balloon_keeps_its_number() {
    for line in [DVec3::X, DVec3::Y] {
        let mut app = new_app();
        let handle = beside(&mut app, "ROUND", 1.0);
        write_a_seven(&mut app, handle);
        let by = EntityTransform::Mirror {
            p1: DVec3::ONE,
            p2: DVec3::ONE + line,
            working_normal: DVec3::Z,
        };
        transform(&mut app, handle, by);
        let middle = drawn(&app, &balloon(&app, handle));
        select(&mut app, handle);
        let _ = app.dispatch_command("EXPLODE");
        let document = &app.tabs[app.active_tab].scene.session.document;
        let reference = document.entities().find_map(|entity| match entity {
            EntityType::Insert(insert) if insert.block_name == "ROUND" => Some(insert),
            _ => None,
        });
        let number = &reference.expect("the block").attributes[0];
        assert_eq!([number.tag.as_str(), &number.value], ["NUMBER", "7"]);
        assert_at(number.alignment_point, middle, "its middle");
        assert!(number.rotation.sin().abs() < 1e-9 && number.rotation.cos() > 0.0);
    }
}
