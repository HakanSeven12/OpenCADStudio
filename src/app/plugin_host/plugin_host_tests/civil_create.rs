//! Civil objects created from a plugin's own geometry (#5095).

use super::*;
use document::Handle;
use ocs_plugin_api::host::{LayerConfig, TableOperation};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    host.add_layer(LayerConfig {
        name: "DESIGN".to_string(),
        ..Default::default()
    })
    .expect("the layer");
    app
}

fn square(name: &str, layer: &str, hidden: Vec<bool>) -> TableOperation {
    TableOperation::CivilTinSurfaceCreate {
        name: name.to_string(),
        layer: layer.to_string(),
        vertices: vec![
            [E, N, 10.0],
            [E + 100.0, N, 11.0],
            [E + 100.0, N + 100.0, 12.0],
            [E, N + 100.0, 11.0],
        ],
        triangles: vec![[0, 1, 3], [1, 2, 3]],
        hidden,
    }
}

fn layer_of(host: &HostSession, handle: Handle) -> String {
    host.document()
        .get_entity(handle)
        .expect("the entity")
        .common()
        .layer
        .clone()
}

#[test]
fn a_surface_is_created_on_its_layer_as_one_undo_step() {
    let mut app = app();
    let before = app.tabs[0].scene.session.document.entities().count();
    let mut host = HostSession::new(&mut app, 0);
    let handle = host.table_operation(square("Ground", "DESIGN", Vec::new())).unwrap();
    assert_ne!(handle, Handle::NULL);
    assert_eq!(layer_of(&host, handle), "DESIGN");
    assert!(crate::app::commands::surfaces::surfaces(host.document())
        .iter()
        .any(|(name, h)| name == "Ground" && *h == handle.value()));
    app.undo_steps(1);
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), before);
}

#[test]
fn hidden_triangles_are_accepted_one_flag_each() {
    let mut app = app();
    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(square("Ground", "DESIGN", vec![false, true])).unwrap();
}

#[test]
fn what_the_request_gets_wrong_is_refused_and_changes_nothing() {
    let mut app = app();
    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(square("Ground", "DESIGN", Vec::new())).unwrap();
    let before = host.document().entities().count();
    let out_of_range = TableOperation::CivilTinSurfaceCreate {
        name: "Far".to_string(),
        layer: "DESIGN".to_string(),
        vertices: vec![[E, N, 1.0], [E + 1.0, N, 1.0], [E, N + 1.0, 1.0]],
        triangles: vec![[0, 1, 3]],
        hidden: Vec::new(),
    };
    let not_finite = TableOperation::CivilTinSurfaceCreate {
        name: "Nan".to_string(),
        layer: "DESIGN".to_string(),
        vertices: vec![[E, N, f64::NAN], [E + 1.0, N, 1.0], [E, N + 1.0, 1.0]],
        triangles: vec![[0, 1, 2]],
        hidden: Vec::new(),
    };
    for (operation, why) in [
        (square("", "DESIGN", Vec::new()), "needs a name"),
        (square("ground", "DESIGN", Vec::new()), "already exists"),
        (square("Other", "NOWHERE", Vec::new()), "does not exist"),
        (square("Other", "DESIGN", vec![true]), "1 flag(s) for 2 triangle(s)"),
        (out_of_range, "triangle 0 names a vertex outside the 3 given"),
        (not_finite, "vertex 0 is not a finite point"),
    ] {
        let error = host.table_operation(operation).unwrap_err();
        assert!(error.contains(why), "{error}");
        assert_eq!(host.document().entities().count(), before, "{error}");
    }
}
