//! MLEADERALIGN goes by the end of the landing, which is where a leader runs
//! on to when its landing is switched off.

use crate::app::OpenCADStudio;
use crate::entities::multileader::leader_end;
use crate::modules::annotate::mleader_edit::MLeaderAlignMode;
use document::entities::{EntityType, MultiLeader};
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

/// Which way the first leader of a label is drawn.
fn direction(ml: &MultiLeader) -> DVec2 {
    let root = &ml.context.leader_roots[0];
    let start = *root.lines[0].points.last().expect("a vertex");
    (DVec2::from(leader_end(ml, root, 1.0)) - DVec2::new(start.x, start.y)).normalize()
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
