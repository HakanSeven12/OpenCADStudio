//! Files, bytes and fonts a client opens or places.

use super::*;

#[test]
fn control_preserves_other_documents_and_waits_for_async_open() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 3"}));
    let id = app.control_state()["document_id"].as_u64().unwrap();
    let path = std::env::temp_dir().join(format!("ocs-control-{}.dxf", session_id()));
    assert_eq!(
        request(&mut app, json!({"op":"save","path":path}))["ok"],
        true
    );
    request(&mut app, json!({"op":"new"}));
    let opened = request(&mut app, json!({"op":"open","path":path}));
    assert_eq!(opened["status"], "completed", "{opened}");
    assert!(app.tabs.iter().any(|t| t.id == id));
    assert_eq!(
        app.tabs[app.active_tab].scene.session.document.entities().count(),
        1
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn open_with_missing_xrefs_succeeds_and_lists_every_reference() {
    let mut doc = document::Document::new();
    for name in ["Grid Plan", "Wall Base"] {
        let mut record = document::tables::BlockRecord::new(name);
        record.flags.is_xref = true;
        record.xref_path = format!("missing-dir/{name}.dwg");
        doc.block_records.add(record).unwrap();
    }
    let bytes = crate::io::save_to_bytes(&doc, "dwg", doc.version).unwrap();
    let path = std::env::temp_dir().join(format!("ocs-xref-open-{}.dwg", session_id()));
    std::fs::write(&path, bytes).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    let opened = request(&mut app, json!({"op":"open","path":path}));
    let _ = std::fs::remove_file(&path);
    assert_eq!(opened["ok"], true, "{opened}");
    let xrefs = opened["state"]["xrefs"].as_array().unwrap();
    assert_eq!(xrefs.len(), 2, "{opened}");
    assert!(xrefs.iter().all(|x| x["status"] == "not_found"), "{opened}");
}

/// A picture whose file is gone is named like a missing reference; one
/// that lies in its folder beside the drawing is not.
#[test]
fn open_with_a_missing_picture_names_it() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("Maps")).unwrap();
    std::fs::write(folder.path().join("Maps/here.png"), b"x").unwrap();
    let mut doc = document::Document::new();
    for name in ["here.png", "gone.png"] {
        let handle = doc.allocate_handle();
        let stored = format!("/no/such/place/Maps/{name}");
        let mut definition = document::objects::ImageDefinition::with_dimensions(&stored, 10, 10);
        definition.handle = handle;
        doc.objects.insert(handle, document::objects::ObjectType::ImageDefinition(definition));
        let mut image = document::entities::RasterImage::new(
            &stored,
            document::types::Vector3::new(0.0, 0.0, 0.0),
            10.0,
            10.0,
        );
        image.definition_handle = Some(handle);
        doc.add_entity(document::EntityType::RasterImage(Box::new(image))).unwrap();
    }
    let path = folder.path().join("site.dwg");
    crate::io::save(&doc, &path).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    let opened = request(&mut app, json!({"op":"open","path":path}));
    assert_eq!(opened["ok"], true, "{opened}");
    let missing: Vec<_> = opened["state"]["xrefs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["name"].as_str().unwrap(), entry["status"].as_str().unwrap()))
        .collect();
    assert_eq!(missing, [("gone.png", "not_found")], "{opened}");
    let said = app.command_line.history_plain_text();
    assert!(said.contains("/no/such/place/Maps/gone.png"), "{said}");
}

#[test]
fn open_from_bytes_validates_the_request() {
    let ok = open_bytes_request(&json!({"name":"C:\\plans\\plan.dwg","data_base64":"AAEC"}));
    assert_eq!(ok, Ok(("plan.dwg".to_string(), vec![0, 1, 2])));
    for (req, error) in [
        (json!({"data_base64":"AAEC"}), "Missing name"),
        (json!({"name":"dir/","data_base64":"AAEC"}), "Missing name"),
        (
            json!({"name":"a.dwg","data_base64":""}),
            "data_base64 is empty",
        ),
    ] {
        assert_eq!(
            open_bytes_request(&req).unwrap_err()["error"],
            error,
            "{req}"
        );
    }
    let bad = open_bytes_request(&json!({"name":"a.dwg","data_base64":"not base64!"}));
    assert_eq!(bad.unwrap_err()["code"], "invalid_request");
}
#[test]
fn font_register_validates_the_request() {
    let ok = font_register_request(
        &json!({"file_name":"C:\\Fonts\\Brand.ttf","data_base64":"AAEC"}),
    );
    assert_eq!(ok, Ok(("Brand.ttf".to_string(), vec![0, 1, 2])));
    for req in [
        json!({"data_base64":"AAEC"}),
        json!({"file_name":"fonts/","data_base64":"AAEC"}),
        json!({"file_name":"a.ttf","data_base64":""}),
        json!({"file_name":"a.ttf","data_base64":"not base64!"}),
    ] {
        assert_eq!(
            font_register_request(&req).unwrap_err()["code"],
            "invalid_request",
            "{req}"
        );
    }
}

#[test]
fn font_register_makes_a_style_file_resolve() {
    use base64::Engine as _;
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/web/fonts/greek.ttf"))
        .expect("bundled web font");
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let reply = request(
        &mut app,
        json!({
            "op":"font_register",
            "file_name":"Control-Registered.ttf",
            "data_base64": base64::engine::general_purpose::STANDARD.encode(&bytes),
        }),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let family = reply["result"]["family"]
        .as_str()
        .expect("family")
        .to_string();
    assert!(reply["result"]["faces"].as_u64().unwrap() >= 1, "{reply}");
    assert_eq!(
        crate::scene::text::sysfont::family_for_reference("control-registered.ttf"),
        Some(family)
    );

    let refused = request(
        &mut app,
        json!({"op":"font_register","file_name":"x.ttf","data_base64":"AAEC"}),
    );
    assert_eq!(refused["code"], "font_invalid", "{refused}");
}

#[test]
fn open_from_bytes_is_refused_natively_without_touching_documents() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let tabs = app.tabs.len();
    let reply = request(
        &mut app,
        json!({"op":"open","name":"a.dxf","data_base64":"AAEC"}),
    );
    assert_eq!(reply["code"], "invalid_request", "{reply}");
    assert_eq!(app.tabs.len(), tabs);
    assert!(app.file_jobs.opening.is_none());
}

#[test]
fn point_steps_that_take_keywords_accept_points() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 3"}));
    request(&mut app, json!({"op":"select","type":"CIRCLE"}));
    let started = request(&mut app, json!({"op":"start","cmd":"MOVE"}));
    assert_eq!(started["status"], "waiting_input", "{started}");
    let command = &started["state"]["command"];
    let accepts = command["accepts"].as_array().unwrap();
    assert!(accepts.contains(&json!("point")), "{command}");
    assert!(accepts.contains(&json!("token")), "{command}");
    assert_eq!(command["input_example"]["kind"], "point");
    let base = request(
        &mut app,
        json!({"op":"input","kind":"point","point":[0.,0.,0.]}),
    );
    assert_eq!(base["status"], "waiting_input", "{base}");
    let moved = request(
        &mut app,
        json!({"op":"input","kind":"point","point":[0.,-10.,0.]}),
    );
    assert_eq!(moved["status"], "completed", "{moved}");
    let circle = app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .find_map(|e| match e {
            document::EntityType::Circle(c) => Some(c.center.y),
            _ => None,
        });
    assert_eq!(circle, Some(-10.0));
}

#[test]
fn embed_image_op_places_an_ole2frame_and_undoes_it() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let img = image::RgbaImage::from_pixel(40, 30, image::Rgba([9, 9, 9, 255]));
    let path = std::env::temp_dir().join(format!("ocs-embed-{}.png", session_id()));
    img.save(&path).unwrap();

    let response = request(
        &mut app,
        json!({"op":"embed_image","path":path.to_string_lossy(),"at":[0,0,0],"width":20}),
    );
    assert_eq!(response["status"], "completed", "{response}");
    let handle = response["result"]["handle"].as_str().unwrap().to_string();
    assert_eq!(response["result"]["kind"], "Ole2Frame");
    let ole_count = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter(|e| matches!(e, document::EntityType::Ole2Frame(_)))
            .count()
    };
    assert_eq!(ole_count(&app), 1);

    // The entity must be queryable like any other and undoable as one step.
    let queried = app.automation_op(
        json!({"op":"entities","type":"OLE2FRAME"})
            .to_string()
            .as_str(),
    );
    assert_eq!(queried["total"], 1, "{queried}");
    request(&mut app, json!({"op":"undo"}));
    assert_eq!(ole_count(&app), 0);
    let _ = std::fs::remove_file(path);
    let _ = handle;
}

#[test]
fn embed_image_calibrates_from_source_and_target_points() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let img = image::RgbaImage::from_pixel(100, 100, image::Rgba([12, 12, 12, 255]));
    let path = std::env::temp_dir().join(format!("ocs-embed-calib-{}.png", session_id()));
    img.save(&path).unwrap();

    // 2 points on image: bottom-left (0, 100) and bottom-right (100, 100)
    // Target CAD points: (10.0, 20.0) and (210.0, 20.0) -> scale = 200/100 = 2.0
    let response = request(
        &mut app,
        json!({
            "op": "embed_image",
            "path": path.to_string_lossy(),
            "linked": true,
            "source_points": [[0, 100], [100, 100]],
            "target_points": [[10.0, 20.0], [210.0, 20.0]]
        }),
    );
    assert_eq!(response["status"], "completed", "{response}");
    assert_eq!(response["result"]["kind"], "RasterImage");
    assert_eq!(response["result"]["width"], 200.0);
    assert_eq!(response["result"]["height"], 200.0);
    let at = response["result"]["at"].as_array().unwrap();
    assert_eq!(at[0], 10.0);
    assert_eq!(at[1], 20.0);
    let _ = std::fs::remove_file(path);
}
