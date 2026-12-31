//! Command discovery, curve queries and solid measures.

use super::*;

#[test]
fn command_discovery_explains_batch_and_interactive_use() {
    let mut app = OpenCADStudio::new_for_test();
    let detail = app
        .control_request(json!({"op":"commands","name":"pline"}))
        .0;
    assert_eq!(detail["command"]["name"], "PLINE");
    assert_eq!(
        detail["command"]["batch"]["examples"][0],
        "PLINE 0,0 10,0 10,10 C"
    );
    assert_eq!(detail["command"]["interactive"]["op"], "start");
    assert_eq!(detail["command"]["category"], "create");
    assert_eq!(detail["command"]["preconditions"]["document"], true);
    assert_eq!(
        app.control_request(json!({"op":"commands","name":"NOT_A_COMMAND"}))
            .0["code"],
        "unknown_command"
    );
}
#[test]
fn control_queries_exact_curve_relationships_and_metrics() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE -5,0 5,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,-5 0,5"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 20,0 2"}));

    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    let first = lines["entities"][0]["handle"].as_str().unwrap();
    let second = lines["entities"][1]["handle"].as_str().unwrap();
    let intersections = app
        .control_request(json!({"op":"query","intersections":[first,second]}))
        .0;
    assert_eq!(intersections["count"], 1, "{intersections}");
    assert_eq!(
        intersections["intersections"][0]["point"],
        json!([0.0, 0.0])
    );

    // A sloping line crosses in plan, at a height of its own (#6402).
    request(&mut app, json!({"op":"run","cmd":"LINE -4,-4,0 4,4,16"}));
    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    let sloping = lines["entities"][2]["handle"].as_str().unwrap();
    let above = app
        .control_request(json!({"op":"query","intersections":[first,sloping]}))
        .0;
    assert_eq!(above["count"], 1, "{above}");
    assert_eq!(above["intersections"][0]["z_first"], 0.0, "{above}");
    assert_eq!(above["intersections"][0]["z_second"], 8.0, "{above}");

    // A 3D polyline on no plane has a length and no area.
    let i = app.active_tab;
    let corners = [[0.0, 0.0, 0.0], [3.0, 0.0, 4.0], [3.0, 12.0, 9.0]]
        .map(|[x, y, z]| document::types::Vector3::new(x, y, z));
    let handle = app.tabs[i].scene.add_entity(document::EntityType::Polyline3D(Box::new(
        document::entities::Polyline3D::from_points(corners.to_vec()),
    )));
    let measured = app
        .control_request(json!({"op":"measure","handles":[format!("{:X}", handle.value())]}))
        .0;
    let curve = &measured["measurements"][0]["curve"];
    assert_eq!(curve["length"], 18.0, "{measured}");
    assert_eq!(curve["area"], Value::Null, "{measured}");

    let nearest = app
        .control_request(json!({"op":"query","near":[20.0,0.0],"limit":1}))
        .0;
    assert_eq!(nearest["entities"][0]["type"], "Circle");
    assert_eq!(nearest["entities"][0]["distance"], 2.0);
    let circle = nearest["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();

    let contains = app
        .control_request(json!({"op":"query","contains_point":[20.0,0.0]}))
        .0;
    assert_eq!(contains["count"], 1, "{contains}");
    assert_eq!(contains["entities"][0]["handle"], circle);

    let projected = app
        .control_request(
            json!({"op":"query","handle":circle,"detail":"full","fields":["type"]}),
        )
        .0;
    assert_eq!(projected["entities"][0].as_object().unwrap().len(), 2);

    let measured = app
        .control_request(json!({"op":"measure","handles":[circle]}))
        .0;
    let curve = &measured["measurements"][0]["curve"];
    assert!((curve["length"].as_f64().unwrap() - std::f64::consts::TAU * 2.0).abs() < 1e-9);
    assert!((curve["area"].as_f64().unwrap() - std::f64::consts::PI * 4.0).abs() < 1e-9);
}

#[test]
fn control_measure_solid_bounds_torus() {
    let mut app = OpenCADStudio::new_for_test();
    for center in [
        [0.0, 0.0, 0.0],
        [1000000000.25, -1000000000.5, 1000000000.75],
    ] {
        request(&mut app, json!({"op":"new"}));
        let created = request(
            &mut app,
            json!({"op":"run","cmd":format!("TORUS {},{},{} 10 3", center[0], center[1], center[2])}),
        );
        assert_eq!(created["status"], "completed", "{created}");
        let queried = request(&mut app, json!({"op":"query","type":"3DSOLID"}));
        let handle = queried["entities"][0]["handle"].clone();
        if center[0] != 0.0 {
            let key = document::Handle::new(
                u64::from_str_radix(handle.as_str().unwrap(), 16).unwrap(),
            );
            let scene = &mut app.tabs[app.active_tab].scene;
            assert!(scene.models.meshes.contains_key(&key));
            // Keep the real mesh but force bounds to use its double-single vertices.
            let Some(document::EntityType::Solid3D(solid)) = scene.session.document.get_entity_mut(key)
            else {
                panic!("expected a torus solid");
            };
            solid.acis_data = document::entities::AcisData::from_sat("");
        }
        let measured = request(&mut app, json!({"op":"measure","handles":[handle]}));
        let bounds = &measured["measurements"][0]["bounds"];
        for axis in 0..3 {
            let radius = if axis == 2 { 3.0 } else { 13.0 };
            let min = bounds["min"][axis].as_f64().unwrap();
            let max = bounds["max"][axis].as_f64().unwrap();
            assert!((min - (center[axis] - radius)).abs() < 0.1, "{measured}");
            assert!((max - (center[axis] + radius)).abs() < 0.1, "{measured}");
            assert!((max - min - 2.0 * radius).abs() < 0.2, "{measured}");
        }
    }
}

#[test]
fn control_measure_solid_bounds_roundtrip() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let created = request(
        &mut app,
        json!({"op":"run","cmd":"BOX 20,30,40 26,35,40 4"}),
    );
    assert_eq!(created["status"], "completed", "{created}");
    let queried = request(&mut app, json!({"op":"query","type":"3DSOLID"}));
    let handle = queried["entities"][0]["handle"].clone();
    let path = std::env::temp_dir().join(format!("ocs-measure-bounds-{}.dwg", session_id()));
    for stage in 0..3 {
        let measured = request(&mut app, json!({"op":"measure","handles":[handle]}));
        let bounds = &measured["measurements"][0]["bounds"];
        for (field, expected) in [("min", [20.0, 30.0, 40.0]), ("max", [26.0, 35.0, 44.0])] {
            for axis in 0..3 {
                assert!(
                    (bounds[field][axis].as_f64().unwrap() - expected[axis]).abs() < 1e-6,
                    "{measured}"
                );
            }
        }
        if stage == 0 {
            assert_eq!(
                request(&mut app, json!({"op":"save","path":path}))["ok"],
                true
            );
            request(&mut app, json!({"op":"new"}));
            assert_eq!(
                request(&mut app, json!({"op":"open","path":path}))["status"],
                "completed"
            );
        } else if stage == 1 {
            app.tabs[app.active_tab].scene.models.meshes.clear();
            app.tabs[app.active_tab].scene.models.block_meshes.clear();
        }
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn control_measure_solid_bounds_preserves_curve_bounds() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    for (cmd, kind, min, max, length) in [
        (
            "LINE -5,0 5,0",
            "Line",
            [-5.0, 0.0, 0.0],
            [5.0, 0.0, 0.0],
            10.0,
        ),
        (
            "CIRCLE 20,0 2",
            "Circle",
            [18.0, -2.0, 0.0],
            [22.0, 2.0, 0.0],
            std::f64::consts::TAU * 2.0,
        ),
    ] {
        assert_eq!(
            request(&mut app, json!({"op":"run","cmd":cmd}))["status"],
            "completed"
        );
        let queried = request(&mut app, json!({"op":"query","type":kind}));
        let measured = request(
            &mut app,
            json!({"op":"measure","handles":[queried["entities"][0]["handle"]]}),
        );
        let measurement = &measured["measurements"][0];
        assert_eq!(measurement["bounds"], json!({"min":min,"max":max}));
        assert!((measurement["curve"]["length"].as_f64().unwrap() - length).abs() < 1e-9);
        assert_eq!(measurement["curve"]["bounded"], true);
        assert_eq!(measurement["curve"]["closed"], kind == "Circle");
        if kind == "Circle" {
            assert!(
                (measurement["curve"]["area"].as_f64().unwrap() - std::f64::consts::PI * 4.0)
                    .abs()
                    < 1e-9
            );
        } else {
            assert!(measurement["curve"]["area"].is_null());
        }
    }
    for handles in [json!([]), json!(["FFFFFFFFFFFFFFFF"])] {
        let measured = request(&mut app, json!({"op":"measure","handles":handles}));
        assert_eq!(measured["ok"], true);
        assert_eq!(measured["measurements"], json!([]));
    }
}

#[test]
fn control_measure_solid_bounds_without_geometry() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let scene = &mut app.tabs[app.active_tab].scene;
    let handle = scene
        .session.document
        .add_entity(document::EntityType::Solid3D(
            Box::new(document::entities::Solid3D::new()),
        ))
        .unwrap();
    let entity = scene.session.document.get_entity(handle).unwrap();
    let (min, max) = crate::scene::convert::tess::entity_bounds_in(&scene.session.document, entity);
    let measured = request(
        &mut app,
        json!({"op":"measure","handles":[format!("{:X}", handle.value())]}),
    );
    let measurement = &measured["measurements"][0];
    assert_eq!(measurement["bounds"], json!({"min":min,"max":max}));
    for field in ["min", "max"] {
        for axis in 0..3 {
            assert!(measurement["bounds"][field][axis]
                .as_f64()
                .unwrap()
                .is_finite());
        }
    }
    assert!(measurement["mesh"].is_null());
}

#[test]
fn control_shell_roundtrips_with_kernel_mass_properties() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"start","cmd":"BOX"}));
    request(
        &mut app,
        json!({"op":"input","kind":"point","point":[0.0,0.0,0.0]}),
    );
    request(
        &mut app,
        json!({"op":"input","kind":"point","point":[6.0,5.0,0.0]}),
    );
    assert_eq!(
        request(&mut app, json!({"op":"input","kind":"token","text":"4"}))["status"],
        "completed"
    );
    let handle = app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .find_map(|entity| {
            matches!(entity, document::EntityType::Solid3D(_)).then(|| entity.common().handle)
        })
        .unwrap();
    let handle_text = format!("{:X}", handle.value());

    request(&mut app, json!({"op":"select","handles":[handle_text]}));
    request(&mut app, json!({"op":"start","cmd":"SHELL"}));
    request(
        &mut app,
        json!({"op":"input","kind":"entity","handle":handle_text,"point":[3.0,2.5,4.0]}),
    );
    request(&mut app, json!({"op":"input","kind":"enter"}));
    assert_eq!(
        request(&mut app, json!({"op":"input","kind":"token","text":"0.5"}))["status"],
        "completed"
    );

    let measured = app.control_measure(&json!({"handles":[handle_text]}));
    let mesh = &measured["measurements"][0]["mesh"];
    assert!(
        (mesh["volume"].as_f64().unwrap() - 50.0).abs() < 1e-9,
        "{}",
        mesh["volume"]
    );
    assert_eq!(mesh["principal_moments"].as_array().unwrap().len(), 3);
    assert!(matches!(
        app.tabs[app.active_tab]
            .scene
            .session.document
            .solid_history_operation(handle),
        Some(document::objects::SolidHistoryOperation::Brep(_))
    ));

    assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
    let restored = app.control_measure(&json!({"handles":[handle_text]}));
    assert!(
        (restored["measurements"][0]["mesh"]["volume"]
            .as_f64()
            .unwrap()
            - 120.0)
            .abs()
            < 1e-9
    );
    assert_eq!(request(&mut app, json!({"op":"redo"}))["ok"], true);

    let path = std::env::temp_dir().join(format!("ocs-shell-{}.dwg", session_id()));
    assert_eq!(
        request(&mut app, json!({"op":"save","path":path}))["ok"],
        true
    );
    request(&mut app, json!({"op":"new"}));
    assert_eq!(
        request(&mut app, json!({"op":"open","path":path}))["status"],
        "completed"
    );
    let reopened = app.control_measure(&json!({"handles":[handle_text]}));
    assert!(
        (reopened["measurements"][0]["mesh"]["volume"]
            .as_f64()
            .unwrap()
            - 50.0)
            .abs()
            < 1e-9
    );
    let _ = std::fs::remove_file(path);
}
