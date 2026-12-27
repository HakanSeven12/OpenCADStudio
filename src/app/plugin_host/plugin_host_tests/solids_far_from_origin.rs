use super::*;
use crate::scene::convert::solid3d_tess::acis_record;
use crate::scene::model::solid_model;
use ocs_plugin_api::host::{SolidBoolean, SolidOperation, SolidPrimitive};

const AT: [f64; 3] = [500_000.0, 6_900_000.0, 40.0];

fn cylinder(app: &mut OpenCADStudio, dx: f64, radius: f64) -> Handle {
    let primitive = SolidPrimitive::Cylinder { center: [AT[0] + dx, AT[1], AT[2]], radius, height: 5.0 };
    HostSession::new(app, 0).solid_operation(SolidOperation::Create { primitive, layer: None }).unwrap()
}

/// The solid's material, faces and lowest and highest corner.
fn measured(document: &document::Document, handle: Handle) -> (f64, usize, [f64; 3], [f64; 3]) {
    let Some(EntityType::Solid3D(solid)) = document.get_entity(handle) else { panic!("no solid {handle:?}") };
    let body = acis_record(&solid.acis_data).unwrap();
    let (low, high) = ocs_solid::model::bounds(&body).unwrap();
    (solid_model::volume(&body), body.faces.len(), low, high)
}

fn assert_measures(what: &str, got: (f64, usize, [f64; 3], [f64; 3]), volume: f64, faces: usize, low: [f64; 3], high: [f64; 3]) {
    assert!((got.0 - volume).abs() < 1e-6, "{what}: {got:?}");
    assert_eq!(got.1, faces, "{what}");
    for k in 0..3 {
        assert!((got.2[k] - low[k]).abs() < 1e-5 && (got.3[k] - high[k]).abs() < 1e-5, "{what}: {got:?}");
    }
}

/// Solids at survey coordinates moved and cut through the plugin API land where they should, one
/// undo step each, and are the same in a file saved and opened again.
#[test]
fn a_plugin_moves_and_cuts_solids_at_survey_coordinates() {
    use std::f64::consts::PI;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let body = cylinder(&mut app, 0.0, 0.3);
    let tool = cylinder(&mut app, 0.1, 0.1);
    let whole = PI * 0.09 * 5.0;
    let low = [AT[0] - 0.3, AT[1] - 0.3, AT[2]];
    let high = [AT[0] + 0.3, AT[1] + 0.3, AT[2] + 5.0];
    let up = |p: [f64; 3], by: f64| [p[0], p[1], p[2] + by];

    let steps = app.tabs[0].history.undo_stack.len();
    let matrix = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 1., 1.];
    HostSession::new(&mut app, 0).solid_operation(SolidOperation::Transform { handle: body, matrix }).unwrap();
    assert_eq!(app.tabs[0].history.undo_stack.len(), steps + 1);
    assert_measures("moved", measured(&app.tabs[0].scene.session.document, body), whole, 3, up(low, 1.0), up(high, 1.0));
    app.undo_steps(1);
    assert_measures("undone", measured(&app.tabs[0].scene.session.document, body), whole, 3, low, high);
    HostSession::new(&mut app, 0).solid_operation(SolidOperation::Transform { handle: body, matrix }).unwrap();

    // The tool passes through the lower 4 of the body's 5, which stands 1 higher than it.
    let cut = HostSession::new(&mut app, 0)
        .solid_operation(SolidOperation::Boolean {
            first: body,
            second: tool,
            operation: SolidBoolean::Subtract,
            layer: None,
            keep_operands: false,
        })
        .unwrap();
    let left = whole - PI * 0.01 * 4.0;
    assert_measures("cut", measured(&app.tabs[0].scene.session.document, cut), left, 5, up(low, 1.0), up(high, 1.0));

    let document = &app.tabs[0].scene.session.document;
    let dwg = crate::io::load_bytes("s.dwg", document::DwgWriter::write_to_vec(document).unwrap()).unwrap();
    let dxf = crate::io::load_bytes("s.dxf", document::DxfWriter::new(document).write_to_vec().unwrap()).unwrap();
    for (what, reopened) in [("DWG", &dwg), ("DXF", &dxf)] {
        assert_measures(what, measured(reopened, cut), left, 5, up(low, 1.0), up(high, 1.0));
    }

    app.undo_steps(1);
    let document = &app.tabs[0].scene.session.document;
    assert!(document.get_entity(cut).is_none(), "undo takes the cut away");
    assert_measures("operand back", measured(document, body), whole, 3, up(low, 1.0), up(high, 1.0));
    assert!(document.get_entity(tool).is_some(), "undo brings the tool back");
}

/// UNION in the window, which refused these two partly overlapping cylinders here.
#[test]
fn the_window_unites_solids_at_survey_coordinates() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handles = [cylinder(&mut app, 0.0, 0.3), cylinder(&mut app, 0.3, 0.1)];
    for handle in handles {
        app.tabs[0].scene.select_entity(handle, false);
    }
    let _ = app.solid_boolean(crate::modules::model::boolean_cmd::BoolOp::Union);
    let solids: Vec<_> = app.tabs[0].scene.session.document.entities().filter(|e| matches!(e, EntityType::Solid3D(_))).collect();
    assert_eq!(solids.len(), 1, "one solid is left");
}
