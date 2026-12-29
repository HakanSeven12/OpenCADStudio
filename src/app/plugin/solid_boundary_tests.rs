//! Tests of the solid boundary read (`solid.boundary@1`).

use super::*;
use crate::app::plugin_host::HostSession;
use crate::app::OpenCADStudio;
use document::{EntityType, Handle};
use ocs_plugin_api::ops::{OP_READ_GRANT, OP_SOLID_BOUNDARY};
use ocs_solid::model::{boolean, fillet, make_box, make_cylinder, BooleanOp};

fn faces(body: &Brep) -> Vec<Value> {
    let sides = face_sides(body);
    (0..body.faces.len())
        .map(|k| face_row(body, k, &sides))
        .collect()
}

fn edges(body: &Brep) -> Vec<Value> {
    let sides = face_sides(body);
    (0..body.edges.len())
        .map(|k| edge_row(body, k, &sides))
        .collect()
}

fn vec3(value: &Value) -> DVec3 {
    let at = |k: usize| value[k].as_f64().unwrap();
    DVec3::new(at(0), at(1), at(2))
}

fn surfaces<'a>(faces: &'a [Value], kind: &str) -> Vec<&'a Value> {
    faces
        .iter()
        .map(|f| &f["surface"])
        .filter(|s| s["kind"] == kind)
        .collect()
}

/// The corners of loop `ring` of face `face`, in order, put together from the edge rows.
fn corners(edges: &[Value], face: usize, ring: usize) -> Vec<DVec3> {
    let mut found: Vec<(u64, DVec3)> = Vec::new();
    for edge in edges {
        for at in edge["uses"].as_array().unwrap() {
            if at["face"] == face && at["loop"] == ring {
                let from = if at["forward"] == true {
                    "start"
                } else {
                    "end"
                };
                found.push((at["position"].as_u64().unwrap(), vec3(&edge[from])));
            }
        }
    }
    found.sort_by_key(|(position, _)| *position);
    found.into_iter().map(|(_, corner)| corner).collect()
}

/// Twice the area a closed ring of corners goes round, as a vector.
fn turned(ring: &[DVec3]) -> DVec3 {
    (0..ring.len())
        .map(|k| ring[k].cross(ring[(k + 1) % ring.len()]))
        .sum()
}

#[test]
fn a_box_has_six_outward_planes_joined_by_twelve_lines() {
    let body = make_box([10.0, 20.0, 30.0], [4.0, 6.0, 8.0]).unwrap();
    let centre = {
        let (lo, hi) = ocs_solid::model::bounds(&body).unwrap();
        (DVec3::from_array(lo) + DVec3::from_array(hi)) * 0.5
    };
    let (faces, edges) = (faces(&body), edges(&body));
    assert_eq!((faces.len(), edges.len()), (6, 12));
    let mut area = 0.0;
    for (k, face) in faces.iter().enumerate() {
        let surface = &face["surface"];
        assert_eq!(surface["kind"], "plane");
        assert_eq!(face["loops"], json!([4]));
        let normal = vec3(&surface["normal"]);
        assert!(
            (vec3(&surface["origin"]) - centre).dot(normal) > 0.0,
            "{face}"
        );
        // Round each face the corners turn left seen from outside.
        let turn = turned(&corners(&edges, k, 0)).dot(normal);
        assert!(turn > 0.0, "{face}");
        area += 0.5 * turn;
    }
    assert!(
        (area - 2.0 * (4.0 * 6.0 + 6.0 * 8.0 + 8.0 * 4.0)).abs() < 1e-9,
        "{area}"
    );
    for edge in &edges {
        assert_eq!(edge["curve"]["kind"], "line");
        let uses = edge["uses"].as_array().unwrap();
        assert_eq!(uses.len(), 2);
        assert_ne!(uses[0]["face"], uses[1]["face"]);
        // Neighbours run along their edge opposite ways.
        assert_ne!(uses[0]["forward"], uses[1]["forward"]);
    }
}

#[test]
fn a_hole_is_concave_and_its_loop_turns_the_other_way() {
    let plate = make_box([0.0; 3], [100.0, 80.0, 10.0]).unwrap();
    let drill = make_cylinder([50.0, 40.0, -5.0], 12.0, 20.0).unwrap();
    let body = boolean(&plate, &drill, BooleanOp::Subtract)
        .unwrap()
        .unwrap();
    let (faces, edges) = (faces(&body), edges(&body));
    let holes = surfaces(&faces, "cylinder");
    assert!(!holes.is_empty());
    for hole in holes {
        assert_eq!(hole["convex"], false);
        assert!((hole["radius"].as_f64().unwrap() - 12.0).abs() < 1e-9);
        assert!((vec3(&hole["axis"]).z.abs() - 1.0).abs() < 1e-9);
    }
    // The two faces the hole goes through have a loop round it.
    let pierced = faces
        .iter()
        .filter(|f| f["loops"].as_array().unwrap().len() == 2);
    assert_eq!(pierced.count(), 2);
    let rims: Vec<_> = edges
        .iter()
        .filter(|e| e["curve"]["kind"] == "circle")
        .collect();
    assert!(!rims.is_empty());
    for rim in rims {
        let (centre, mid) = (vec3(&rim["curve"]["center"]), vec3(&rim["curve"]["mid"]));
        assert!((centre.distance(mid) - 12.0).abs() < 1e-9);
        assert_eq!(rim["uses"].as_array().unwrap().len(), 2);
    }
    let shaft = faces_of_shaft();
    assert!(surfaces(&shaft, "cylinder")
        .iter()
        .all(|s| s["convex"] == true));
    assert_eq!(surfaces(&shaft, "plane").len(), 2);
}

fn faces_of_shaft() -> Vec<Value> {
    faces(&make_cylinder([1.0, 2.0, 3.0], 5.0, 40.0).unwrap())
}

#[test]
fn a_rounded_edge_is_a_cylinder_between_its_two_planes() {
    let block = make_box([0.0; 3], [60.0, 40.0, 20.0]).unwrap();
    let body = fillet(&block, &[0], 6.0).unwrap();
    let (faces, edges) = (faces(&body), edges(&body));
    let round = faces
        .iter()
        .position(|f| f["surface"]["kind"] == "cylinder")
        .unwrap();
    let surface = &faces[round]["surface"];
    assert_eq!(surface["convex"], true);
    assert!((surface["radius"].as_f64().unwrap() - 6.0).abs() < 1e-9);
    let axis = vec3(&surface["axis"]);
    // The straight edges of the round lie along its axis and lead to the planes it blends.
    let mut blended = Vec::new();
    for edge in edges.iter().filter(|e| e["curve"]["kind"] == "line") {
        let uses = edge["uses"].as_array().unwrap();
        if let Some(k) = uses.iter().position(|u| u["face"] == round) {
            let along = (vec3(&edge["end"]) - vec3(&edge["start"])).normalize();
            assert!(along.dot(axis).abs() > 1.0 - 1e-9);
            blended.push(uses[1 - k]["face"].as_u64().unwrap() as usize);
        }
    }
    assert_eq!(blended.len(), 2);
    let normal = |k: usize| vec3(&faces[k]["surface"]["normal"]);
    assert!(normal(blended[0]).dot(normal(blended[1])).abs() < 1e-9);
}

#[test]
fn round_primitives_name_their_surfaces() {
    use crate::scene::model::solid_model as model;
    let cone = faces(&model::cone_frustum_solid([0.0; 3], 10.0, 10.0, 4.0, 12.0).unwrap());
    for side in surfaces(&cone, "cone") {
        assert_eq!(side["convex"], true);
        assert!((side["half_angle"].as_f64().unwrap().abs().tan() - 0.5).abs() < 1e-9);
    }
    assert!(!surfaces(&cone, "cone").is_empty());
    let ball = faces(&model::sphere_solid([1.0, 2.0, 3.0], 7.0).unwrap());
    for side in surfaces(&ball, "sphere") {
        assert_eq!(side["convex"], true);
        assert!(vec3(&side["center"]).distance(DVec3::new(1.0, 2.0, 3.0)) < 1e-9);
    }
    assert!(!surfaces(&ball, "sphere").is_empty());
    let ring = faces(&model::torus_solid([0.0; 3], 20.0, 3.0).unwrap());
    for side in surfaces(&ring, "torus") {
        assert_eq!(side["convex"], true);
        assert!((side["major_radius"].as_f64().unwrap() - 20.0).abs() < 1e-9);
        assert!((side["minor_radius"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    }
    assert!(!surfaces(&ring, "torus").is_empty());
}

// ---- through the host ------------------------------------------------------------------------

fn app_with(body: &Brep) -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let entity = crate::app::model_ops::entity_with_boolean_body(
        EntityType::Solid3D(Box::new(document::entities::Solid3D::new())),
        body,
    )
    .unwrap();
    let handle = app.tabs[i].scene.add_entity(entity);
    (app, handle)
}

fn ask(app: &mut OpenCADStudio, op: &str, args: Value) -> Result<Value, String> {
    let tab = app.active_tab;
    let mut host = HostSession::new(app, tab);
    let mut context = OpContext {
        plugin_id: "test.solid.plugin",
        session: &mut host,
    };
    let request = OpRequest::new(1, op, 1, args.to_string());
    let response = crate::plugin::ops::invoke(&mut context, &request).unwrap();
    assert_eq!(response.undo_step, None);
    match &response.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => Ok(serde_json::from_str(summary_json).unwrap()),
        OpItemOutcome::Rejected { code, .. } => Err(code.clone()),
    }
}

fn grant(app: &mut OpenCADStudio) -> Value {
    let asked =
        json!({ "requested_rows": 10_000, "requested_bytes": 1_048_576, "window_ms": 60_000 });
    ask(app, OP_READ_GRANT, asked).unwrap()["grant_id"].clone()
}

#[test]
fn the_host_pages_the_boundary_under_a_read_grant() {
    let body = make_box([0.0; 3], [4.0, 6.0, 8.0]).unwrap();
    let (mut app, handle) = app_with(&body);
    let handle = format!("{:X}", handle.value());
    let bare = json!({ "handle": handle, "collection": "faces" });
    assert_eq!(
        ask(&mut app, OP_SOLID_BOUNDARY, bare).unwrap_err(),
        "NoReadGrant"
    );
    let grant = grant(&mut app);
    let whole = json!({ "handle": handle, "collection": "faces", "grant_id": grant });
    let answer = ask(&mut app, OP_SOLID_BOUNDARY, whole).unwrap();
    assert_eq!(
        (&answer["faces"], &answer["edges"]),
        (&json!(6), &json!(12))
    );
    assert_eq!(answer["rows"].as_array().unwrap().len(), 6);
    assert_eq!(answer["next"], Value::Null);

    // The edges five at a time.
    let (mut first, mut seen) = (json!(0), Vec::new());
    while !first.is_null() {
        let page = json!({
            "handle": handle, "collection": "edges", "grant_id": grant,
            "range": { "first": first, "limit": 5 }, "expected_rev": answer["rev"],
        });
        let page = ask(&mut app, OP_SOLID_BOUNDARY, page).unwrap();
        assert!(page["rows"].as_array().unwrap().len() <= 5);
        seen.extend(
            page["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["index"].as_u64().unwrap()),
        );
        first = page["next"].clone();
    }
    assert_eq!(seen, (0..12).collect::<Vec<u64>>());
}

#[test]
fn a_page_ends_before_the_answer_grows_too_large() {
    // A plate with more edges than one answer can carry.
    let plate = make_box([0.0; 3], [130.0, 130.0, 2.0]).unwrap();
    let drills: Vec<Brep> = (0..144)
        .map(|k| {
            let at = [
                10.0 + 10.0 * f64::from(k % 12),
                10.0 + 10.0 * f64::from(k / 12),
                -1.0,
            ];
            make_cylinder(at, 3.0, 4.0).unwrap()
        })
        .collect();
    let body = ocs_solid::model::subtract_all(&plate, &drills)
        .unwrap()
        .unwrap();
    let (mut app, handle) = app_with(&body);
    let grant = grant(&mut app);
    let (mut first, mut rows, mut pages) = (json!(0), 0, 0);
    while !first.is_null() {
        let page = json!({
            "handle": format!("{:X}", handle.value()), "collection": "edges",
            "grant_id": grant, "range": { "first": first },
        });
        let page = ask(&mut app, OP_SOLID_BOUNDARY, page).unwrap();
        rows += page["rows"].as_array().unwrap().len();
        pages += 1;
        first = page["next"].clone();
    }
    assert!(pages > 1, "{pages}");
    assert_eq!(rows, body.edges.len());
}

#[test]
fn ill_formed_items_are_refused_with_their_reason() {
    let body = make_box([0.0; 3], [4.0, 6.0, 8.0]).unwrap();
    let (mut app, handle) = app_with(&body);
    let i = app.active_tab;
    let line = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(document::entities::Line::new()));
    let grant = grant(&mut app);
    let solid = format!("{:X}", handle.value());
    let line = format!("{:X}", line.value());
    for (args, code) in [
        (
            json!({ "handle": line, "collection": "faces" }),
            "NotASolid",
        ),
        (
            json!({ "handle": "FFFFFF", "collection": "faces" }),
            "UnknownHandle",
        ),
        (json!({ "collection": "faces" }), "InvalidRequest"),
        (json!({ "handle": solid }), "InvalidRequest"),
        (
            json!({ "handle": solid, "collection": "vertices" }),
            "InvalidRequest",
        ),
        (
            json!({ "handle": solid, "collection": "faces", "range": { "limit": 0 } }),
            "InvalidRequest",
        ),
        (
            json!({ "handle": solid, "collection": "faces", "range": { "limit": 1001 } }),
            "InvalidRequest",
        ),
        (
            json!({ "handle": solid, "collection": "faces", "depth": 1 }),
            "InvalidRequest",
        ),
        (
            json!({ "handle": solid, "collection": "faces", "expected_rev": 999_999 }),
            "Conflict",
        ),
    ] {
        let mut args = args;
        args["grant_id"] = grant.clone();
        assert_eq!(
            ask(&mut app, OP_SOLID_BOUNDARY, args.clone()).unwrap_err(),
            code,
            "{args}"
        );
    }
}
