//! MLEADERALIGN goes by the end of the landing, which is where a leader runs
//! on to when its landing is switched off.

use crate::app::OpenCADStudio;
use crate::entities::multileader::leader_end;
use crate::entities::transform::WorkingPlane;
use crate::modules::annotate::mleader_edit::{MLeaderAlignMode, MLeaderCollectLayout};
use document::entities::{EntityType, LeaderContentType, Line, MultiLeader};
use document::tables::BlockRecord;
use document::types::Vector3;
use document::Handle;
use glam::{DVec2, DVec3};

/// A label with a leader from `arrow` to `connection` and a landing of four,
/// drawn or not.
fn add(app: &mut OpenCADStudio, arrow: [f64; 2], connection: [f64; 2], lands: bool) -> Handle {
    let place = |[x, y]: [f64; 2]| Vector3::new(x, y, 0.0);
    let mut ml = MultiLeader::with_text("NOTE", place(connection), vec![place(arrow)]);
    ml.enable_dogleg = lands;
    let root = &mut ml.context.leader_roots[0];
    root.direction = Vector3::new(1.0, 0.0, 0.0);
    root.landing_distance = 4.0;
    app.tabs[app.active_tab]
        .scene
        .add_entity(EntityType::MultiLeader(Box::new(ml)))
}

fn label(app: &OpenCADStudio, handle: Handle) -> &MultiLeader {
    match app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(handle)
    {
        Some(EntityType::MultiLeader(ml)) => ml,
        other => panic!("no label: {other:?}"),
    }
}

/// The label stood up in the elevation, its X along that of the drawing.
fn stand(app: &mut OpenCADStudio, handle: Handle) {
    let plane = WorkingPlane::new(DVec3::ZERO, DVec3::X, DVec3::Z);
    let ml = EntityType::MultiLeader(Box::new(label(app, handle).clone()));
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    *document.get_entity_mut(handle).expect("the label") = plane.place_entity(ml);
}

/// Which way the first leader of a label is drawn.
fn direction(ml: &MultiLeader) -> DVec2 {
    let root = &ml.context.leader_roots[0];
    let start = *root.lines[0].points.last().expect("a vertex");
    let step = leader_end(ml, root, 1.0) - start;
    DVec2::new(step.x, step.y).normalize()
}

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

#[test]
fn labels_are_lined_up_by_the_end_of_their_landing_drawn_or_not() {
    let mut app = new_app();
    let first = add(&mut app, [0.0, 0.0], [10.0, 10.0], true);
    let second = add(&mut app, [0.0, 0.0], [13.0, 30.0], false);
    let down = DVec3::new(14.0, 0.0, 0.0);
    let mode = MLeaderAlignMode::UseCurrent;
    app.handle_align_mleaders(vec![first, second], Some(first), mode, 0.0, down, down);
    let end = |handle| {
        let connection = label(&app, handle).context.leader_roots[0].connection_point;
        connection + Vector3::new(4.0, 0.0, 0.0)
    };
    assert_eq!(end(first), Vector3::new(14.0, 10.0, 0.0));
    assert!(
        (end(second) - Vector3::new(14.0, 30.0, 0.0)).length() < 1e-9,
        "{:?}",
        end(second)
    );
}

/// Labels of an elevation are lined up in it.
#[test]
fn labels_of_an_elevation_are_lined_up_there() {
    let mut app = new_app();
    let first = add(&mut app, [0.0, 0.0], [10.0, 10.0], true);
    let second = add(&mut app, [0.0, 0.0], [13.0, 30.0], true);
    stand(&mut app, first);
    stand(&mut app, second);
    let down = DVec3::new(14.0, 0.0, 0.0);
    let mode = MLeaderAlignMode::UseCurrent;
    app.handle_align_mleaders(vec![first, second], Some(first), mode, 0.0, down, down);
    let connection = |handle| label(&app, handle).context.leader_roots[0].connection_point;
    assert_eq!(connection(first), Vector3::new(10.0, 0.0, 10.0));
    let off = connection(second) - Vector3::new(10.0, 0.0, 30.0);
    assert!(off.length() < 1e-9, "{:?}", connection(second));
}

/// Blocks of an elevation are gathered in it, from the picked point on.
#[test]
fn blocks_of_an_elevation_are_gathered_there() {
    let mut app = new_app();
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    let mut tag = BlockRecord::new("TAG");
    tag.handle = document.allocate_handle();
    let corners = [Vector3::new(-2.0, -1.0, 0.0), Vector3::new(2.0, 1.0, 0.0)];
    let line = EntityType::Line(Line::from_points(corners[0], corners[1]));
    tag.entity_handles.push(document.add_entity(line).unwrap());
    let block = tag.handle;
    document.block_records.add(tag).unwrap();
    let tags = [[10.0, 10.0], [13.0, 30.0]].map(|at| {
        let handle = add(&mut app, [0.0, 0.0], at, true);
        let document = &mut app.tabs[app.active_tab].scene.session.document;
        let Some(EntityType::MultiLeader(ml)) = document.get_entity_mut(handle) else {
            panic!("no label");
        };
        ml.content_type = LeaderContentType::Block;
        ml.block_content_handle = Some(block);
        ml.context.has_block_contents = true;
        ml.context.block_content_location = Vector3::new(at[0] + 4.0, at[1], 0.0);
        ml.context.content_base_point = ml.context.block_content_location;
        stand(&mut app, handle);
        handle
    });
    let to = DVec3::new(50.0, 0.0, 20.0);
    app.handle_collect_mleaders(tags.to_vec(), to, MLeaderCollectLayout::Horizontal);
    let [first, second] = tags.map(|handle| &label(&app, handle).context);
    let off = |at: Vector3, x: f64| (at - Vector3::new(x, 0.0, 20.0)).length();
    assert!(off(first.block_content_location, 50.0) < 1e-9, "{first:?}");
    assert!(
        off(second.block_content_location, 54.0) < 1e-9,
        "{second:?}"
    );
    assert!(off(first.leader_roots[0].connection_point, 46.0) < 1e-9);
    assert!(second.leader_roots.is_empty());
}

#[test]
fn leaders_are_made_parallel_as_they_are_drawn() {
    let mut app = new_app();
    let first = add(&mut app, [0.0, 0.0], [10.0, 10.0], true);
    let second = add(&mut app, [20.0, 0.0], [21.0, 12.0], false);
    let mode = MLeaderAlignMode::Parallel;
    let at = DVec3::ZERO;
    app.handle_align_mleaders(vec![first, second], Some(first), mode, 0.0, at, at);
    let [first, second] = [first, second].map(|handle| direction(label(&app, handle)));
    assert!((first - second).length() < 1e-9, "{first} and {second}");
}
