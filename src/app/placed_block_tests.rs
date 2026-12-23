//! What EXPLODE makes of the objects of a block: dimension texts stay by their
//! dimension, and hatches keep the shape the reference shows.
use super::OpenCADStudio;
use document::entities::hatch::BoundaryEdge;
use document::EntityType;

fn drawing(lines: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let request = serde_json::json!({ "op": "run", "cmd": line }).to_string();
        let reply = app.automation_op(&request);
        assert_eq!(reply["ok"], true, "{line}: {reply}");
    }
    app
}

fn objects(app: &OpenCADStudio) -> Vec<EntityType> {
    let scene = &app.tabs[app.active_tab].scene;
    let space = scene.model_space_block_handle();
    scene
        .session
        .document
        .entities()
        .filter(|e| e.common().owner_handle == space)
        .cloned()
        .collect()
}

#[test]
fn an_exploded_block_leaves_dimension_text_on_its_dimension() {
    let app = drawing(&[
        "DIMLINEAR 0,0 40,0 20,-10",
        "DIMALIGNED 0,20 40,40 10,45",
        "-BLOCK B 0,0 ALL \"\"",
        "-INSERT B 200,0 1 1 0",
        "EXPLODE L \"\"",
    ]);
    let mut seen = 0;
    for object in objects(&app) {
        let EntityType::Dimension(dim) = object else {
            continue;
        };
        if dim.definition_point().x < 150.0 {
            continue;
        }
        seen += 1;
        assert!(
            crate::entities::transform::dimension_text_is_automatic(&dim),
            "the text point is {:?}",
            dim.base().text_middle_point
        );
    }
    assert_eq!(seen, 2);
}

#[test]
fn an_unevenly_scaled_block_explodes_into_a_hatch_that_fits_its_ellipse() {
    let app = drawing(&[
        "CIRCLE 0,0 10",
        "-HATCH S L \"\" \"\"",
        "-BLOCK B 0,0 ALL \"\"",
        "-INSERT B 200,0 1 0.5 0",
        "EXPLODE L \"\"",
    ]);
    let hatch = objects(&app)
        .into_iter()
        .find_map(|object| match object {
            EntityType::Hatch(hatch) => Some(hatch),
            _ => None,
        })
        .expect("a hatch");
    let edges = &hatch.paths[0].edges;
    assert!(!edges.is_empty());
    for edge in edges {
        let BoundaryEdge::EllipticArc(arc) = edge else {
            panic!("a round edge stayed round: {edge:?}")
        };
        let major = arc.major_axis_endpoint.x.hypot(arc.major_axis_endpoint.y);
        assert!((major - 10.0).abs() < 1e-9 && (arc.minor_axis_ratio - 0.5).abs() < 1e-9);
        assert!((arc.center.x - 200.0).abs() < 1e-9 && arc.center.y.abs() < 1e-9);
    }
}
