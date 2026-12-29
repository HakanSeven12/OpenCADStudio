//! A plugin puts its entities in front of, behind, above or under others
//! (API v81): the order lands in the drawing's sort table, in one undo step,
//! and a refusal changes nothing.

use document::entities::{EntityType, Line};
use document::objects::ObjectType;
use document::Handle;
use ocs_plugin_api::host::{DrawOrderPlacement, HostApi};

use super::HostSession;
use crate::app::OpenCADStudio;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app
}

fn line(app: &mut OpenCADStudio) -> Handle {
    app.tabs[0]
        .scene
        .session
        .document
        .add_entity(EntityType::Line(Line::default()))
        .unwrap()
}

/// The entity's place in its space's draw order: its sort-table key, or its
/// own handle when the table does not list it.
fn key(app: &OpenCADStudio, handle: Handle) -> (u64, u64) {
    let space = app.tabs[0].scene.interaction_block_handle();
    let sort = app.tabs[0]
        .scene
        .session
        .document
        .objects
        .values()
        .find_map(|object| match object {
            ObjectType::SortEntitiesTable(table) if table.block_owner_handle == space => table
                .entries()
                .find(|entry| entry.entity_handle == handle)
                .map(|entry| entry.sort_handle.value()),
            _ => None,
        })
        .unwrap_or(handle.value());
    (sort, handle.value())
}

fn undo_len(app: &OpenCADStudio) -> usize {
    app.tabs[0].history.undo_stack.len()
}

/// A valve drawn before the pipe it sits on goes above the pipe in one undo
/// step, and undo puts it back under.
#[test]
fn a_valve_goes_above_its_pipe_in_one_undo_step() {
    let mut app = app();
    let valve = line(&mut app);
    let pipe = line(&mut app);
    assert!(
        key(&app, valve) < key(&app, pipe),
        "the later pipe draws on top"
    );
    let before = undo_len(&app);

    let mut host = HostSession::new(&mut app, 0);
    HostApi::set_draw_order(&mut host, &[valve], DrawOrderPlacement::Above(vec![pipe]))
        .expect("placed");
    drop(host);
    assert!(key(&app, valve) > key(&app, pipe), "the valve draws on top");
    assert_eq!(undo_len(&app), before + 1, "one undo step");

    app.undo_steps(1);
    assert!(
        key(&app, valve) < key(&app, pipe),
        "undo puts the valve back under"
    );
}

/// Front and back move past every entity of the space; inside the plugin's
/// own undo scope the change joins that one step.
#[test]
fn front_and_back_join_the_plugins_undo_step() {
    let mut app = app();
    let valve = line(&mut app);
    let other = line(&mut app);
    let before = undo_len(&app);

    let mut host = HostSession::new(&mut app, 0);
    host.push_undo("Pipe");
    let pipe = host.add_entity(EntityType::Line(Line::default()));
    HostApi::set_draw_order(&mut host, &[valve], DrawOrderPlacement::Front).expect("front");
    drop(host);
    app.finish_pending_history(0);
    assert!(key(&app, valve) > key(&app, pipe));
    assert!(key(&app, valve) > key(&app, other));
    assert_eq!(
        undo_len(&app),
        before + 1,
        "the pipe and the order are one step"
    );

    let mut host = HostSession::new(&mut app, 0);
    HostApi::set_draw_order(&mut host, &[pipe], DrawOrderPlacement::Back).expect("back");
    drop(host);
    assert!(key(&app, pipe) < key(&app, other));
    assert!(key(&app, pipe) < key(&app, valve));
}

/// An unknown handle, or no reference besides the moved entities, is refused
/// and changes nothing.
#[test]
fn a_refused_order_changes_nothing() {
    let mut app = app();
    let valve = line(&mut app);
    let pipe = line(&mut app);
    let before = undo_len(&app);
    let missing = Handle::new(0xDEAD_BEEF);

    let mut host = HostSession::new(&mut app, 0);
    assert!(HostApi::set_draw_order(&mut host, &[missing], DrawOrderPlacement::Front).is_err());
    assert!(
        HostApi::set_draw_order(&mut host, &[valve], DrawOrderPlacement::Above(vec![valve]))
            .is_err()
    );
    assert!(HostApi::set_draw_order(
        &mut host,
        &[valve],
        DrawOrderPlacement::Under(vec![missing])
    )
    .is_err());
    drop(host);
    assert!(key(&app, valve) < key(&app, pipe));
    assert_eq!(undo_len(&app), before, "no undo step");
}

/// On paper the edges of a mesh lie where the mesh lies in the order: over a
/// picture at the back, under a line at the front.
#[test]
fn a_plot_draws_the_edges_of_a_mesh_in_its_place_in_the_order() {
    let mut app = app();
    let mesh = app.tabs[0]
        .scene
        .session
        .document
        .add_entity(EntityType::Mesh(Box::new(document::entities::Mesh::default())))
        .unwrap();
    let picture = line(&mut app);
    let note = line(&mut app);
    let mut host = HostSession::new(&mut app, 0);
    HostApi::set_draw_order(&mut host, &[picture], DrawOrderPlacement::Back).expect("back");
    drop(host);

    let wires = [picture, mesh, note].map(|handle| {
        let points = vec![[0.0; 3], [1.0, 0.0, 0.0]];
        crate::scene::WireModel::solid_f64(handle.value().to_string(), points, [0.0, 0.0, 0.0, 1.0], false)
    });
    let depths = app.tabs[0].scene.plot_wire_depths(&wires);
    assert!(depths[0] < depths[1], "the edges over the picture: {depths:?}");
    assert!(depths[1] < depths[2], "the note over the edges: {depths:?}");
}
