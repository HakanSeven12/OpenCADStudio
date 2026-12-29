//! SLICE on several objects at once, of which the cutting plane misses some.

use super::*;
use crate::command::StepInput;
use document::entities::{Mesh, MeshFace, Solid3D};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_solid::model::{self, Brep};

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn add_body(app: &mut OpenCADStudio, body: Brep) -> Handle {
    let i = app.active_tab;
    app.push_undo_snapshot(i, "EDIT");
    let entity = model_ops::entity_with_boolean_body(EntityType::Solid3D(Box::new(Solid3D::new())), &body).unwrap();
    let scene = &mut app.tabs[i].scene;
    let handle = scene.add_entity(entity);
    scene.models.solid_models.insert(handle, body);
    app.finish_pending_history(i);
    handle
}

/// An open mesh of one 10 x 10 square standing on z = `bottom`.
fn add_open_mesh(app: &mut OpenCADStudio, bottom: f64) -> Handle {
    let i = app.active_tab;
    app.push_undo_snapshot(i, "EDIT");
    let mut mesh = Mesh::new();
    mesh.vertices = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
        .map(|(x, z)| Vector3::new(x, 500.0, bottom + z))
        .to_vec();
    mesh.add_face(MeshFace::new(vec![0, 1, 2, 3]));
    let handle = app.tabs[i].scene.add_entity(EntityType::Mesh(Box::new(mesh)));
    app.finish_pending_history(i);
    handle
}

fn cube(z: f64, x: f64) -> Brep {
    model::make_box([x, 0.0, z], [10.0; 3]).unwrap()
}

/// SLICE on `objects` through the XY plane at the origin, keeping the side of z = `keep`, or
/// both sides.
fn slice_at_floor(app: &mut OpenCADStudio, objects: &[Handle], keep: Option<f64>) {
    select(app, objects);
    let _ = app.dispatch_command("SLICE");
    let _ = app.feed_command(StepInput::Text("XY".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
    let _ = match keep {
        Some(z) => app.feed_command(StepInput::Point(DVec3::new(0.0, 0.0, z))),
        None => app.feed_command(StepInput::Text("B".into())),
    };
}

fn select(app: &mut OpenCADStudio, objects: &[Handle]) {
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.session.deselect_all();
    for handle in objects {
        scene.select_entity(*handle, false);
    }
}

fn drawn(app: &OpenCADStudio) -> Vec<Handle> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document
        .entities()
        .filter(|e| matches!(e, EntityType::Solid3D(_) | EntityType::Mesh(_)))
        .map(|e| e.common().handle)
        .collect()
}

fn body(app: &OpenCADStudio, handle: Handle) -> &Brep {
    &app.tabs[app.active_tab].scene.models.solid_models[&handle]
}

fn heights(app: &OpenCADStudio, handle: Handle) -> (f64, f64) {
    let bounds = model::aabb(body(app, handle)).unwrap();
    (bounds.min[2], bounds.max[2])
}

/// A strip 100 wide and 4 thick, in flat facets, wound 1.1 turns round a 600 column that is
/// 2600 high for a turn. The extra tenth is below z = 0.
fn helix_strip(start: f64) -> Brep {
    let steps = 53;
    let ring = |k: usize| {
        let turn = -0.1 + 1.1 * k as f64 / steps as f64;
        let (sin, cos) = (turn * std::f64::consts::TAU + start).sin_cos();
        [(300.0, -50.0), (300.0, 50.0), (296.0, 50.0), (296.0, -50.0)]
            .map(|(r, w)| [r * cos, r * sin, 2600.0 * turn + w])
    };
    let vertices: Vec<[f64; 3]> = (0..=steps).flat_map(ring).collect();
    let mut faces = vec![vec![3, 2, 1, 0], (0..4).map(|j| steps * 4 + j).collect()];
    for k in 0..steps {
        for j in 0..4 {
            let (a, b) = (k * 4 + j, k * 4 + (j + 1) % 4);
            faces.extend([vec![a, b, b + 4], vec![a, b + 4, a + 4]]);
        }
    }
    model::faceted_solid(&vertices, &faces).unwrap()
}

#[test]
fn a_helix_with_its_bars_is_cut_flat_at_the_floor() {
    let mut app = new_app();
    let strips = [0.0, std::f64::consts::PI].map(|start| add_body(&mut app, helix_strip(start)));
    let bars: Vec<Handle> = (0..17)
        .map(|k| {
            let z = -130.0 + 160.0 * k as f64;
            add_body(&mut app, model::make_box([-290.0, -12.0, z], [580.0, 24.0, 24.0]).unwrap())
        })
        .collect();
    let all: Vec<Handle> = strips.iter().chain(&bars).copied().collect();
    let before: Vec<Brep> = all.iter().map(|h| body(&app, *h).clone()).collect();

    slice_at_floor(&mut app, &all, Some(1000.0));

    // Both strips stand on the floor; the bar below it is gone, the 16 above are as they were.
    for strip in strips {
        let (low, high) = heights(&app, strip);
        assert!(low.abs() < 1e-6 && (high - 2650.0).abs() < 1e-6, "{low} {high}");
        assert!(model::check(body(&app, strip)).is_empty());
    }
    let mut left = drawn(&app);
    left.sort_unstable_by_key(|h| h.value());
    let expected: Vec<Handle> = strips.iter().chain(&bars[1..]).copied().collect();
    assert_eq!(left, expected);
    for (handle, was) in all.iter().zip(&before).skip(3) {
        assert_eq!(body(&app, *handle), was);
    }
    let said = app.command_line.history_plain_text();
    assert!(said.contains("SLICE: created 2 result object(s)."), "{said}");
    assert!(said.contains("missed 17 object(s): kept 16, erased 1."), "{said}");

    // One undo brings all of it back.
    app.undo_active_tab();
    assert_eq!(drawn(&app).len(), 19);
    let i = app.active_tab;
    app.tabs[i].scene.restore_solid_models(&all);
    for strip in strips {
        assert!(heights(&app, strip).0 < -250.0);
    }
}

#[test]
fn each_side_can_be_the_one_that_is_kept() {
    for (keep, gone) in [(1.0, 1), (-1.0, 0)] {
        let mut app = new_app();
        let above = add_body(&mut app, cube(20.0, 0.0));
        let below = add_body(&mut app, cube(-30.0, 0.0));
        let across = add_body(&mut app, cube(-5.0, 20.0));
        slice_at_floor(&mut app, &[above, below, across], Some(keep));
        let left = drawn(&app);
        assert!(!left.contains(&[above, below][gone]), "{keep}");
        assert!(left.contains(&[above, below][1 - gone]) && left.contains(&across), "{keep}");
        assert_eq!(left.len(), 2);
        assert!((model::volume(body(&app, across)).unwrap() - 500.0).abs() < 1e-6);
    }
}

#[test]
fn keeping_both_sides_leaves_missed_objects_alone() {
    let mut app = new_app();
    let above = add_body(&mut app, cube(20.0, 0.0));
    let below = add_body(&mut app, cube(-30.0, 0.0));
    let across = add_body(&mut app, cube(-5.0, 20.0));
    slice_at_floor(&mut app, &[above, below, across], None);
    let left = drawn(&app);
    // The crossed cube in two pieces, and no second copy of the others.
    assert_eq!(left.len(), 4);
    assert!([above, below, across].iter().all(|h| left.contains(h)));
}

#[test]
fn a_plane_that_crosses_nothing_changes_nothing() {
    for keep in [Some(1.0), Some(-1.0), None] {
        let mut app = new_app();
        let above = add_body(&mut app, cube(20.0, 0.0));
        let below = add_body(&mut app, cube(-30.0, 0.0));
        let mesh = add_open_mesh(&mut app, -30.0);
        slice_at_floor(&mut app, &[above, below, mesh], keep);
        assert_eq!(drawn(&app).len(), 3);
        let said = app.command_line.history_plain_text();
        assert!(said.contains("does not cross any selected object"), "{said}");
    }
}

#[test]
fn objects_that_touch_the_plane_lie_on_the_side_they_stand_on() {
    let mut app = new_app();
    let across = add_body(&mut app, cube(-5.0, 100.0));
    let on_floor = add_body(&mut app, cube(0.0, 0.0));
    let under_floor = add_body(&mut app, cube(-10.0, 20.0));
    let ball_on = add_body(&mut app, model::make_sphere([40.0, 0.0, 6.0], 5.0).unwrap());
    let ball_under = add_body(&mut app, model::make_sphere([60.0, 0.0, -6.0], 5.0).unwrap());
    slice_at_floor(&mut app, &[across, on_floor, under_floor, ball_on, ball_under], Some(1.0));
    let left = drawn(&app);
    assert_eq!(left.len(), 3, "{}", app.command_line.history_plain_text());
    assert!([across, on_floor, ball_on].iter().all(|h| left.contains(h)));
}

#[test]
fn a_slanting_plane_reads_the_side_from_the_body_not_its_box() {
    let mut app = new_app();
    // A corner tetrahedron: the middle of its box, (5, 5, 5), is beyond the plane
    // x + y + z = 12, which misses it.
    let vertices = [[0.0; 3], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]];
    let faces = [vec![0, 2, 1], vec![0, 1, 3], vec![0, 3, 2], vec![1, 2, 3]];
    let corner = add_body(&mut app, model::faceted_solid(&vertices, &faces).unwrap());
    let across = add_body(&mut app, cube(0.0, 0.0));
    select(&mut app, &[corner, across]);
    let _ = app.dispatch_command("SLICE");
    let _ = app.feed_command(StepInput::Text("3".into()));
    for p in [[12.0, 0.0, 0.0], [0.0, 12.0, 0.0], [0.0, 0.0, 12.0], [0.0, 0.0, 0.0]] {
        let _ = app.feed_command(StepInput::Point(DVec3::from_array(p)));
    }
    let left = drawn(&app);
    assert!(left.contains(&corner) && left.contains(&across), "{}", app.command_line.history_plain_text());
    // What is left of the cube: the corner under the plane, less its three tips outside the cube.
    let cut = model::volume(body(&app, across)).unwrap();
    assert!((cut - (12f64.powi(3) - 3.0 * 2f64.powi(3)) / 6.0).abs() < 1e-6, "{cut}");
}

#[test]
fn open_meshes_and_solids_are_sliced_in_one_undo_step() {
    let mut app = new_app();
    let solid = add_body(&mut app, cube(-5.0, 20.0));
    let bar = add_body(&mut app, cube(20.0, 0.0));
    let across = add_open_mesh(&mut app, -5.0);
    let above = add_open_mesh(&mut app, 20.0);
    let below = add_open_mesh(&mut app, -30.0);
    slice_at_floor(&mut app, &[solid, bar, across, above, below], Some(1.0));
    let left = drawn(&app);
    assert_eq!(left.len(), 4, "{}", app.command_line.history_plain_text());
    assert!(!left.contains(&below));
    app.undo_active_tab();
    let left = drawn(&app);
    assert_eq!(left.len(), 5);
    let document = &app.tabs[app.active_tab].scene.session.document;
    let Some(EntityType::Mesh(mesh)) = document.get_entity(across) else {
        panic!("the mesh is back")
    };
    assert!(mesh.vertices.iter().any(|v| v.z < -4.0));
}

#[test]
fn the_typed_form_slices_the_selection_the_same_way() {
    let mut app = new_app();
    let above = add_body(&mut app, cube(20.0, 0.0));
    let below = add_body(&mut app, cube(-30.0, 0.0));
    let across = add_body(&mut app, cube(-5.0, 20.0));
    select(&mut app, &[above, below, across]);
    let _ = app.dispatch_command("SLICE Z 0 TOP");
    let left = drawn(&app);
    assert_eq!(left.len(), 2);
    assert!(left.contains(&above) && left.contains(&across));
}
