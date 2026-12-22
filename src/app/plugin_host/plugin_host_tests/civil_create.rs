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

fn road(name: &str, layer: &str, curves: Vec<ocs_plugin_api::host::CivilAlignmentCurve>) -> TableOperation {
    TableOperation::CivilAlignmentCreate {
        name: name.to_string(),
        layer: layer.to_string(),
        start_station: 1000.0,
        vertices: vec![[E, N], [E, N + 200.0], [E + 200.0, N + 200.0]],
        first_arc: None,
        curves,
    }
}

fn arc(radius: f64) -> Vec<ocs_plugin_api::host::CivilAlignmentCurve> {
    vec![ocs_plugin_api::host::CivilAlignmentCurve::Arc { radius }]
}

fn point_at(host: &HostSession, handle: Handle, station: f64) -> [f64; 2] {
    let answer = crate::app::civil_query::civil_station_offset(
        host.document(),
        &serde_json::json!({ "handle": format!("{:X}", handle.value()), "station": station }),
    );
    assert_eq!(answer["ok"], true, "{answer}");
    [answer["point"][0].as_f64().unwrap() - E, answer["point"][1].as_f64().unwrap() - N]
}

#[test]
fn an_alignment_is_created_at_its_start_station_as_one_undo_step() {
    let mut app = app();
    let before = app.tabs[0].scene.session.document.entities().count();
    let mut host = HostSession::new(&mut app, 0);
    let handle = host.table_operation(road("MC01", "DESIGN", arc(50.0))).unwrap();
    assert_eq!(layer_of(&host, handle), "DESIGN");
    // 100 along the first straight, which runs north.
    let p = point_at(&host, handle, 1100.0);
    assert!(p[0].abs() < 0.002 && (p[1] - 100.0).abs() < 0.002, "{p:?}");
    app.undo_steps(1);
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), before);
}

#[test]
fn an_alignment_can_start_on_an_arc() {
    let mut app = app();
    let mut host = HostSession::new(&mut app, 0);
    let r = 100.0_f64;
    let half = std::f64::consts::FRAC_PI_4;
    let handle = host
        .table_operation(TableOperation::CivilAlignmentCreate {
            name: "Ramp".to_string(),
            layer: "DESIGN".to_string(),
            start_station: 0.0,
            vertices: vec![[E, N], [E + r, N + r], [E + r + 50.0, N + r]],
            first_arc: Some([E + r - r * half.cos(), N + r * half.sin()]),
            curves: vec![ocs_plugin_api::host::CivilAlignmentCurve::None],
        })
        .unwrap();
    let p = point_at(&host, handle, r * half);
    assert!((p[0] - (r - r * half.cos())).abs() < 0.002 && (p[1] - r * half.sin()).abs() < 0.002, "{p:?}");
}

#[test]
fn an_alignment_request_that_is_wrong_is_refused_and_changes_nothing() {
    let mut app = app();
    let mut host = HostSession::new(&mut app, 0);
    let before = host.document().entities().count();
    for (operation, why) in [
        (road("", "DESIGN", arc(50.0)), "needs a name"),
        (road("MC01", "NOWHERE", arc(50.0)), "does not exist"),
        (road("MC01", "DESIGN", Vec::new()), "0 curve(s) for 3 vertices"),
        (road("MC01", "DESIGN", arc(0.0)), "must be greater than 0"),
        (road("MC01", "DESIGN", arc(f64::NAN)), "must be greater than 0"),
    ] {
        let error = host.table_operation(operation).unwrap_err();
        assert!(error.contains(why), "{error}");
        assert_eq!(host.document().entities().count(), before, "{error}");
    }
}

fn profile(alignment: Handle, name: &str, layer: &str, curves: Vec<ocs_plugin_api::host::CivilProfileCurve>) -> TableOperation {
    TableOperation::CivilProfileCreate {
        alignment,
        name: name.to_string(),
        layer: layer.to_string(),
        pvis: vec![[1000.0, 10.0], [1150.0, 12.0], [1300.0, 10.0]],
        curves,
    }
}

fn parabola(length: f64) -> Vec<ocs_plugin_api::host::CivilProfileCurve> {
    vec![ocs_plugin_api::host::CivilProfileCurve::Parabola { length }]
}

#[test]
fn a_profile_is_created_on_its_alignment_as_one_undo_step() {
    let mut app = app();
    let mut host = HostSession::new(&mut app, 0);
    let alignment = host.table_operation(road("MC01", "DESIGN", arc(50.0))).unwrap();
    let before = host.document().entities().count();
    let handle = host.table_operation(profile(alignment, "FSL", "DESIGN", parabola(80.0))).unwrap();
    assert_eq!(layer_of(&host, handle), "DESIGN");
    app.undo_steps(1);
    let doc = &app.tabs[0].scene.session.document;
    assert_eq!(doc.entities().count(), before);
    assert!(doc.get_entity(alignment).is_some(), "the alignment is its own step");
}

#[test]
fn a_profile_request_that_is_wrong_is_refused_and_changes_nothing() {
    let mut app = app();
    let mut host = HostSession::new(&mut app, 0);
    let alignment = host.table_operation(road("MC01", "DESIGN", arc(50.0))).unwrap();
    let surface = host.table_operation(square("Ground", "DESIGN", Vec::new())).unwrap();
    let before = host.document().entities().count();
    for (operation, why) in [
        (profile(alignment, "", "DESIGN", parabola(80.0)), "needs a name"),
        (profile(surface, "FSL", "DESIGN", parabola(80.0)), "is not an alignment"),
        (profile(alignment, "FSL", "NOWHERE", parabola(80.0)), "does not exist"),
        (profile(alignment, "FSL", "DESIGN", Vec::new()), "0 curve(s) for 3 PVIs"),
        (profile(alignment, "FSL", "DESIGN", parabola(-1.0)), "must be greater than 0"),
    ] {
        let error = host.table_operation(operation).unwrap_err();
        assert!(error.contains(why), "{error}");
        assert_eq!(host.document().entities().count(), before, "{error}");
    }
}

/// Station equations come with the alignment, and one that cannot be
/// placed refuses the whole request (#5341).
#[test]
fn an_alignment_is_created_with_its_station_equations() {
    use ocs_plugin_api::host::CivilStationEquation;
    let mut app = app();
    let before = app.tabs[0].scene.session.document.entities().count();
    let mut host = HostSession::new(&mut app, 0);
    let straight = |along: f64| TableOperation::CivilAlignmentCreateWithEquations {
        name: "MC02".to_string(),
        layer: "DESIGN".to_string(),
        start_station: 100.0,
        vertices: vec![[E, N], [E, N + 100.0]],
        first_arc: None,
        curves: Vec::new(),
        equations: vec![CivilStationEquation { along, ahead: 130.0, increasing: true }],
    };
    let error = host.table_operation(straight(150.0)).unwrap_err();
    assert!(!error.is_empty());
    assert_eq!(host.document().entities().count(), before, "nothing is left of a refused request");
    let handle = host.table_operation(straight(50.0)).unwrap();
    // 120 is 20 along; past the equation at 50, 160 is 30 more.
    assert!((point_at(&host, handle, 120.0)[1] - 20.0).abs() < 0.002);
    assert!((point_at(&host, handle, 160.0)[1] - 80.0).abs() < 0.002);
    app.undo_steps(1);
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), before);
}
