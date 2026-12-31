//! Attributed inserts, external formats and what a refused edit leaves.

use super::*;

/// A block whose attributes an automation client fills by tag: WIDTH asks
/// for a value, CONST carries a fixed one.
fn define_attributed_block(app: &mut OpenCADStudio) {
    use document::entities::AttributeDefinition;
    use document::types::Vector3;
    let definition = |tag: &str, value: &str, at: Vector3| {
        let mut definition =
            AttributeDefinition::new(tag.to_string(), format!("{tag}:"), value.to_string());
        definition.insertion_point = at;
        definition.height = 1.0;
        definition
    };
    let mut constant = definition("CONST", "fixed", Vector3::new(0.0, 5.0, 0.0));
    constant.flags.constant = true;
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "TAGGED",
        Vector3::ZERO,
        vec![
            document::EntityType::AttributeDefinition(Box::new(definition(
                "WIDTH",
                "100",
                Vector3::new(2.0, 3.0, 0.0),
            ))),
            document::EntityType::AttributeDefinition(Box::new(constant)),
        ],
    );
}

/// `entities_create` placed an Insert without a way to give its attribute
/// values: the client had to ATTSYNC or patch `/attributes/N/value` by index
/// afterwards. The values now come in by tag, like `-INSERT` asks for them.
#[test]
fn entities_create_insert_takes_attribute_values_by_tag() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    define_attributed_block(&mut app);
    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"attr-values","document_id":{doc},"entities":[
            {"type":"Insert","block":"TAGGED","position":[10,0],"attributes":{"width":"250"}}
        ]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");
    let i = app.active_tab;
    let insert = app.tabs[i]
        .scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Insert(insert) if insert.block_name == "TAGGED" => {
                Some(insert.clone())
            }
            _ => None,
        })
        .expect("the reference was created");
    let values: Vec<(&str, &str)> = insert
        .attributes
        .iter()
        .map(|attribute| (attribute.tag.as_str(), attribute.value.as_str()))
        .collect();
    assert_eq!(values, vec![("WIDTH", "250"), ("CONST", "fixed")]);
    assert_eq!(
        insert.attributes[0].insertion_point,
        document::types::Vector3::new(12.0, 3.0, 0.0),
        "the attribute is placed by the reference"
    );
    assert!(insert
        .attributes
        .iter()
        .all(|attribute| !attribute.common.handle.is_null()));
}

#[test]
fn entities_create_insert_refuses_unknown_constant_and_non_text_attributes() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    define_attributed_block(&mut app);
    for (id, attributes, code) in [
        ("attr-unknown", r#"{"HEIGHT":"1"}"#, "unknown_attribute_tag"),
        (
            "attr-constant",
            r#"{"CONST":"other"}"#,
            "constant_attribute",
        ),
        (
            "attr-twice",
            r#"{"WIDTH":"1","width":"2"}"#,
            "invalid_attributes",
        ),
    ] {
        let refused = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_create","request_id":"{id}","document_id":{{doc}},"entities":[
                    {{"type":"Insert","block":"TAGGED","position":[0,0],"attributes":{attributes}}}
                ]}}"#
            ),
        );
        assert_eq!(refused["ok"], false, "{refused}");
        assert_eq!(refused["code"], code, "{refused}");
    }
    let spec =
        json!({"type":"Insert","block":"TAGGED","position":[0,0],"attributes":{"WIDTH":250}});
    assert!(crate::entity_creation::validate_entity(&spec, "").is_err());
    assert_eq!(count_type(&mut app, "Insert"), 0, "nothing was created");
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_undo_does_not_reissue_a_saved_linetype_handle() {
    use super::super::tests::request;
    use document::ifccad::{encode_ifccad_document, load_ifccad_bytes};
    use serde_json::json;

    let drawing = document::Ifccad
        .export_ifccad(&document::Document::new())
        .unwrap()
        .drawing;
    let encoded = encode_ifccad_document(&drawing).unwrap();
    let (loaded, session) = ocs_save::read_ifccad_for_edit(encoded.bytes()).unwrap();
    let session = session.expect("IFCCAD identity session");
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let tab = app.active_tab;
    app.tabs[tab].scene.session.document = loaded.document;
    app.tabs[tab].ifccad_session = Some(session.clone());

    let cmd = |app: &mut OpenCADStudio, command| {
        let reply = request(app, json!({"op":"run","cmd":command}));
        assert_eq!(reply["ok"], true, "{reply}");
    };
    let saved_pattern_id = |app: &OpenCADStudio, name| {
        let format = ocs_save::external_format("ifccad").unwrap();
        let bytes = ocs_save::write_external_for_edit(
            &app.tabs[tab].scene.session.document,
            format,
            true,
            Some(&session),
        )
        .unwrap();
        load_ifccad_bytes(&bytes, Default::default())
            .unwrap()
            .document()
            .line_patterns
            .iter()
            .find(|pattern| pattern.name.eq_ignore_ascii_case(name))
            .unwrap()
            .id
    };
    cmd(&mut app, "-LINETYPE CREATE FIRST 1,-1");
    let first_id = saved_pattern_id(&app, "FIRST");
    assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
    assert!(app.tabs[tab]
        .scene
        .session.document
        .line_types
        .get("FIRST")
        .is_none());
    cmd(&mut app, "-LINETYPE CREATE SECOND 2,-2");
    assert_ne!(saved_pattern_id(&app, "SECOND"), first_id);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn native_xref_host_source_edit_grip_undo_and_offline_save() {
    use base64::Engine;
    use document::{EntityType, Vector3};
    let input = include_bytes!("../../../../crates/ocs_save/tests/fixtures/xref.ifcx");
    let original = document::ifccad::load_ifccad_bytes(input, Default::default())
        .unwrap()
        .into_document();
    let (loaded, session) = ocs_save::read_ifccad_for_edit(input).unwrap();
    let session = session.unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document = loaded.document;
    crate::io::normalize_block_origins(&mut app.tabs[i].scene.session.document);
    app.tabs[i].ifccad_session = Some(session.clone());
    let handle = app.tabs[i]
        .scene
        .session.document
        .model_space_entities()
        .find_map(|e| matches!(e, EntityType::Insert(_)).then_some(e.common().handle))
        .unwrap();
    for endpoint in [12., 13.] {
        let mut source = document::Document::new();
        source.header.insertion_units = 6;
        source.header.model_space_insertion_base = Vector3::new(10., 20., 0.);
        source.header.fingerprint_guid = "{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}".into();
        source
            .add_entity(EntityType::Line(document::entities::Line::from_coords(
                10., 20., 0., endpoint, 20., 0.,
            )))
            .unwrap();
        let data = base64::engine::general_purpose::STANDARD
            .encode(document::DwgWriter::write_to_vec(&source).unwrap());
        let reply = control(
            &mut app,
            json!({"op":"xref_source_register","source_id":original.external_sources[0].id.0.to_string(),"file_name":"grondplan.dwg","data_base64":data}),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let doc = &app.tabs[i].scene.session.document;
        let owner = doc.block_records.get("grondplan").unwrap().handle;
        let line = doc
            .entities()
            .find_map(|e| match e {
                EntityType::Line(l) if l.common.owner_handle == owner => Some(l),
                _ => None,
            })
            .unwrap();
        assert_eq!(line.start, Vector3::ZERO);
        assert_eq!(line.end, Vector3::new(endpoint - 10., 0., 0.));
    }
    let reply = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle.to_string(),"grip_id":0,"point":[11000,5000,0]}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    for op in ["undo", "redo"] {
        let reply = control(&mut app, json!({"op":op}));
        assert_eq!(reply["ok"], true, "{reply}");
    }
    let prepared = app.tabs[i].scene.document_for_save_with(crate::io::xref::strip_resolved_xref_content);
    let bytes = ocs_save::write_external_for_edit(
        &prepared,
        ocs_save::external_format("ifccad").unwrap(),
        false,
        Some(&session),
    )
    .unwrap();
    let saved = document::ifccad::load_ifccad_bytes(&bytes, Default::default())
        .unwrap()
        .into_document();
    assert_eq!(saved.external_sources, original.external_sources);
    assert_eq!(saved.model.entities.len(), original.model.entities.len());
    let native = saved
        .model
        .entities
        .iter()
        .filter_map(|e| e.as_native())
        .find_map(|e| match &e.kind {
            document::ifccad::IfccadEntityKind::Xref(x) => Some(x),
            _ => None,
        })
        .unwrap();
    for (actual, expected) in native
        .transform
        .placement
        .origin
        .iter()
        .zip([11000., 5000., 0.])
    {
        assert!(
            (actual - expected).abs() <= 0.001,
            "grip placement {actual} vs {expected}"
        );
    }
    assert_eq!(native.transform.scale, [500.; 3]);
    assert!(saved.blocks.is_empty());
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_blocked_mline_survives_studio_edit_save_and_reopen() {
    use super::super::tests::request;
    use crate::app::{SaveContinuation, SavePurpose};
    use document::entities::{Line, MLine};
    use document::ifccad::{
        encode_ifccad_document, load_ifccad_bytes, IfccadLinePatternId, IfccadPreservationBinding,
        IfccadPreservationTarget,
    };
    use document::objects::{MLineStyle, MLineStyleElement, ObjectType, Scale};
    use document::tables::{Layer, LineType, LineTypeElement};
    use document::{Color, Document, EntityType, Vector3};
    use serde_json::json;

    fn live_mline(app: &OpenCADStudio) -> &MLine {
        let mut mlines = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::MLine(mline) => Some(mline),
                _ => None,
            });
        let mline = mlines.next().expect("live MLINE A");
        assert!(mlines.next().is_none(), "B must have no CAD geometry");
        mline
    }

    fn check_live_style(app: &OpenCADStudio) {
        let mline = live_mline(app);
        let document = &app.tabs[app.active_tab].scene.session.document;
        let Some(ObjectType::MLineStyle(style)) =
            document.objects.get(&mline.style_handle.unwrap())
        else {
            panic!("missing restored MLINESTYLE");
        };
        assert_eq!(style.name, "Wall edges");
        assert_eq!(style.elements.len(), 2);
        assert_eq!(style.elements[0].offset, -0.3);
        assert_eq!(style.elements[1].offset, 0.4);
        assert!(style
            .elements
            .iter()
            .all(|element| element.linetype == "Wall dash"));
        let pattern = document.line_types.get("Wall dash").unwrap();
        assert_eq!(pattern.pattern_length, 1.25);
        assert_eq!(
            pattern
                .elements
                .iter()
                .map(|entry| entry.length)
                .collect::<Vec<_>>(),
            [0.75, -0.5]
        );
    }

    let dir = std::env::temp_dir().join(format!("ocs-blocked-mline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("blocked-input.ifccad");
    let output = dir.join("blocked-output.ifccad");
    let mut source = Document::new();
    source.header.insertion_units = 4;
    let scale_dict = source.ensure_subdictionary("ACAD_SCALELIST");
    let mut scale = Scale::new("1:1", 1.0, 1.0);
    scale.handle = source.allocate_handle();
    scale.owner_handle = scale_dict;
    scale.is_unit_scale = true;
    let Some(ObjectType::Dictionary(dictionary)) = source.objects.get_mut(&scale_dict) else {
        panic!("missing fixture scale dictionary");
    };
    dictionary.insert("*A1".to_owned(), scale.handle);
    source
        .objects
        .insert(scale.handle, ObjectType::Scale(scale));
    source.header.current_annotation_scale = "1:1".into();
    crate::io::set_drawing_variable(&mut source, "CANNOSCALE", "1:1");
    let mut edited_layer = Layer::new("Edited MLINE");
    edited_layer.handle = source.allocate_handle();
    source.layers.add(edited_layer).unwrap();
    let mut pattern = LineType::new("Wall dash");
    pattern.handle = source.allocate_handle();
    pattern.elements = vec![LineTypeElement::dash(0.75), LineTypeElement::space(0.5)];
    pattern.pattern_length = 1.25;
    source.line_types.add(pattern).unwrap();
    let mut style = MLineStyle::new("Wall edges");
    style.handle = source.allocate_handle();
    style.owner = source.header.acad_mlinestyle_dict_handle;
    style.elements = vec![
        MLineStyleElement::full(-0.3, Color::ByLayer, "Wall dash"),
        MLineStyleElement::full(0.4, Color::ByLayer, "Wall dash"),
    ];
    let Some(ObjectType::Dictionary(dictionary)) = source.objects.get_mut(&style.owner) else {
        panic!("missing source MLINESTYLE dictionary");
    };
    dictionary.add_entry(&style.name, style.handle);
    let mut a = MLine::from_points(&[Vector3::new(2.0, 3.0, 0.0), Vector3::new(5.0, 3.0, 0.0)]);
    a.style_name.clone_from(&style.name);
    a.style_handle = Some(style.handle);
    source
        .objects
        .insert(style.handle, ObjectType::MLineStyle(style));
    let mut b_root = a.clone();
    b_root.translate(Vector3::new(10.0, 0.0, 0.0));
    source.add_entity(EntityType::MLine(Box::new(a))).unwrap();
    source.add_entity(EntityType::MLine(Box::new(b_root))).unwrap();
    source
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(1.0, 1.0, 0.0),
        )))
        .unwrap();
    let mut drawing = document::Ifccad.export_ifccad(&source).unwrap().drawing;
    drawing
        .line_patterns
        .retain(|pattern| pattern.name != "Wall dash");
    let b = drawing.model.entities[1].as_opaque().unwrap().clone();
    let missing = IfccadLinePatternId(250);
    drawing.id_counters.next_line_pattern_id = 251;
    let record = drawing
        .preservation
        .as_mut()
        .unwrap()
        .records
        .iter_mut()
        .find(|record| record.id == b.preservation_record_id)
        .unwrap();
    record.bindings.push(IfccadPreservationBinding {
        slot: "root-linetype".into(),
        source_key: "original-root-linetype".into(),
        target: IfccadPreservationTarget::LinePattern(missing),
    });
    let original_b = record.clone();
    let original_backing = drawing
        .preservation
        .as_ref()
        .unwrap()
        .records
        .iter()
        .find(|r| Some(r.id) == original_b.storage_backing)
        .unwrap()
        .clone();
    assert_eq!(drawing.preservation.as_ref().unwrap().records.len(), 3);
    std::fs::write(&input, encode_ifccad_document(&drawing).unwrap().bytes()).unwrap();

    let mut app = OpenCADStudio::new_for_test();
    let req = |app: &mut OpenCADStudio, request_json| {
        let result = request(app, request_json);
        assert_eq!(result["ok"], true, "{result}");
    };
    req(&mut app, json!({"op":"open","path":input}));
    check_live_style(&app);
    let original = live_mline(&app).vertices[0].position;
    let handle = live_mline(&app).common.handle;
    let tab = app.tabs[app.active_tab].id;
    let blocked = app.tabs[app.active_tab]
        .ifccad_session
        .as_ref()
        .unwrap()
        .blocked_entities();
    assert_eq!(blocked.len(), 1);
    assert_eq!(blocked[0].0, b.id);
    assert_eq!(original_backing.payload.as_ref().unwrap().version, 1);
    let i = app.active_tab;
    let wblock_dwg = dir.join("blocked-wblock.dwg");
    let wblock_ifccad = dir.join("blocked-wblock.ifccad");
    let history_before_wblock = app.command_line.history.len();
    let task = app.wblock_write(
        i,
        crate::modules::insert::block_cmdline::WblockSource::Drawing,
        wblock_dwg.clone(),
        4,
    );
    app.drive_headless_task(task).unwrap();
    assert!(!wblock_dwg.exists());
    assert!(app.command_line.history[history_before_wblock..]
        .iter()
        .any(|entry| { entry.text.contains("retained IFCCAD content") }));
    let task = app.wblock_write(
        i,
        crate::modules::insert::block_cmdline::WblockSource::Drawing,
        wblock_ifccad.clone(),
        4,
    );
    app.drive_headless_task(task).unwrap();
    let bytes = std::fs::read(&wblock_ifccad).unwrap();
    let file = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    assert!(file
        .document()
        .preservation
        .as_ref()
        .unwrap()
        .records
        .contains(&original_b));
    std::fs::remove_file(wblock_ifccad).unwrap();
    req(
        &mut app,
        json!({"op":"select","handles":[format!("{handle:X}")]}),
    );
    req(
        &mut app,
        json!({"op":"property","field":"layer","value":"Edited MLINE"}),
    );
    assert_eq!(live_mline(&app).common.layer, "Edited MLINE");
    req(&mut app, json!({"op":"run","cmd":"MOVE 0,0,0 10,4,0"}));
    let moved = original + Vector3::new(10.0, 4.0, 0.0);
    assert_eq!(live_mline(&app).vertices[0].position, moved);
    req(&mut app, json!({"op":"undo"}));
    assert_eq!(live_mline(&app).vertices[0].position, original);
    req(&mut app, json!({"op":"redo"}));
    assert_eq!(live_mline(&app).vertices[0].position, moved);

    req(&mut app, json!({"op":"new"}));
    assert_ne!(app.tabs[app.active_tab].id, tab);
    assert!(app.tabs[app.active_tab].ifccad_session.is_none());
    let i = app
        .tabs
        .iter()
        .position(|drawing| drawing.id == tab)
        .unwrap();
    let task = app.queue_native_save(
        i,
        crate::app::NativeSave {
            path: output.clone(),
            version: document::DxfVersion::AC1032,
            purpose: SavePurpose::SaveAs,
            continuation: SaveContinuation::None,
            set_current_path: true,
            check_external_change: true,
        },
    );
    app.drive_headless_task(task).unwrap();
    let saved = std::fs::read(&output).expect("queued Studio save");
    let file = load_ifccad_bytes(&saved, Default::default()).unwrap();
    let saved = file.document();
    assert_eq!(saved.model.entities.len(), 3);
    assert!(saved.model.entities[0].as_opaque().is_some());
    assert_eq!(saved.model.entities[1].id(), b.id);
    assert!(saved.model.entities[2].as_native().is_some());
    assert!(saved
        .line_patterns
        .iter()
        .all(|pattern| pattern.id != missing));
    assert!(saved
        .preservation
        .as_ref()
        .unwrap()
        .records
        .contains(&original_b));
    drop(app);

    let mut reopened = OpenCADStudio::new_for_test();
    req(&mut reopened, json!({"op":"open","path":output}));
    check_live_style(&reopened);
    assert_eq!(live_mline(&reopened).vertices[0].position, moved);
    assert_eq!(live_mline(&reopened).common.layer, "Edited MLINE");
    req(&mut reopened, json!({"op":"save"}));
    let bytes = std::fs::read(&output).unwrap();
    let file = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    assert!(file
        .document()
        .preservation
        .as_ref()
        .unwrap()
        .records
        .contains(&original_b));
    let no_live_mline = |app: &OpenCADStudio| {
        let tab = &app.tabs[app.active_tab];
        assert!(tab
            .scene
            .session.document
            .entities()
            .all(|entity| !matches!(entity, EntityType::MLine(_))));
        let blocked = tab.ifccad_session.as_ref().unwrap().blocked_entities();
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].0, b.id);
    };
    let handle = live_mline(&reopened).common.handle;
    req(
        &mut reopened,
        json!({"op":"select","handles":[format!("{handle:X}")]}),
    );
    req(&mut reopened, json!({"op":"run","cmd":"ERASE"}));
    no_live_mline(&reopened);
    req(&mut reopened, json!({"op":"undo"}));
    check_live_style(&reopened);
    assert_eq!(live_mline(&reopened).vertices[0].position, moved);
    assert_eq!(live_mline(&reopened).common.layer, "Edited MLINE");
    req(&mut reopened, json!({"op":"redo"}));
    no_live_mline(&reopened);
    let native = reopened.tabs[reopened.active_tab]
        .scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Line(line) => Some(line.common.handle),
            _ => None,
        })
        .unwrap();
    req(
        &mut reopened,
        json!({"op":"select","handles":[format!("{native:X}")]}),
    );
    req(&mut reopened, json!({"op":"run","cmd":"MOVE 0,0,0 8,0,0"}));
    req(
        &mut reopened,
        json!({"op":"run","cmd":"-LINETYPE CREATE FENCE Fence 1.5,-0.25,0,-0.75"}),
    );
    req(&mut reopened, json!({"op":"save"}));
    drop(reopened);
    let bytes = std::fs::read(&output).unwrap();
    let file = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    let saved = file.document();
    assert_eq!(saved.model.entities.len(), 2);
    assert_eq!(saved.model.entities[0].as_opaque().unwrap().id, b.id);
    assert!(saved.model.entities[1].as_native().is_some());
    assert!(saved
        .line_patterns
        .iter()
        .any(|pattern| pattern.name.eq_ignore_ascii_case("FENCE") && pattern.id.0 > missing.0));
    assert_eq!(
        saved.preservation.as_ref().unwrap().records,
        [original_backing, original_b]
    );
    let mut reopened = OpenCADStudio::new_for_test();
    req(&mut reopened, json!({"op":"open","path":output}));
    no_live_mline(&reopened);
    assert!(reopened.tabs[reopened.active_tab]
        .scene
        .session.document
        .entities()
        .any(|entity| {
            matches!(entity, EntityType::Line(line) if line.start == Vector3::new(8.0, 0.0, 0.0))
        }));
    drop(reopened);
    for path in [&input, &output] {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_file(output.with_extension("bak"));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn xref_placement_all_owners_refresh_graphics_grips_history_and_offline_save() {
    use crate::scene::render_graph::{BlockRoot, BlockRootRole, RenderSceneGraph, SceneRoot};
    use base64::Engine;
    use document::{ifccad::*, EntityType, Vector3};
    fn drawn(doc: &document::Document, owner: document::Handle) -> Vec<(Vector3, Vector3)> {
        let depths = Default::default();
        let graph = RenderSceneGraph::new(doc, None, None, true, &depths);
        let mut points = vec![];
        graph.walk_root(
            SceneRoot::Block(BlockRoot {
                record: owner,
                role: if owner == doc.header.model_space_block_handle {
                    BlockRootRole::ModelSpace
                } else {
                    BlockRootRole::PaperSpace
                },
            }),
            |_, _| true,
            |entity, context| {
                if context
                    .insert_path
                    .iter()
                    .any(|i| i.block_name.starts_with("grondplan"))
                {
                    if let EntityType::Line(l) = entity {
                        points.push((
                            context.transform.apply(l.start),
                            context.transform.apply(l.end),
                        ));
                    }
                }
            },
        );
        points
    }
    let input = include_bytes!("../../../../crates/ocs_save/tests/fixtures/xref-placement.ifcx");
    let original = load_ifccad_bytes(input, Default::default())
        .unwrap()
        .into_document();
    let (loaded, session) = ocs_save::read_ifccad_for_edit(input).unwrap();
    let session = session.unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document = loaded.document;
    crate::io::normalize_block_origins(&mut app.tabs[i].scene.session.document);
    app.tabs[i].ifccad_session = Some(session.clone());
    let model = app.tabs[i].scene.session.document.header.model_space_block_handle;
    let papers: Vec<_> = app.tabs[i]
        .scene
        .session.document
        .block_records
        .iter()
        .filter(|b| b.is_paper_space())
        .map(|b| b.handle)
        .collect();
    assert_eq!(papers.len(), 2);
    let mut previous = None;
    let mut last_source = String::new();
    for endpoint in [12., 13.] {
        let mut source = document::Document::new();
        source.header.insertion_units = 6;
        source.header.model_space_insertion_base = Vector3::new(10., 20., 0.);
        source.header.fingerprint_guid = "{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}".into();
        source
            .add_entity(EntityType::Line(document::entities::Line::from_coords(
                10., 20., 0., endpoint, 20., 0.,
            )))
            .unwrap();
        let paper = source
            .block_records
            .iter()
            .find(|b| b.is_paper_space())
            .unwrap()
            .handle;
        let mut hidden = document::entities::Line::from_coords(9999., 9999., 0., 10000., 9999., 0.);
        hidden.common.owner_handle = paper;
        source.add_entity(EntityType::Line(hidden)).unwrap();
        let data = base64::engine::general_purpose::STANDARD
            .encode(document::DwgWriter::write_to_vec(&source).unwrap());
        last_source = data.clone();
        let reply = control(
            &mut app,
            json!({"op":"xref_source_register","source_id":"1","file_name":"Detail.dwg","data_base64":data}),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let doc = &app.tabs[i].scene.session.document;
        let now = drawn(doc, model);
        assert_eq!(now.len(), 3, "two local occurrences plus direct Model");
        for p in &papers {
            assert_eq!(drawn(doc, *p).len(), 1, "source Paper must not propagate");
        }
        let direct = now.iter().find(|(p, _)| (p.x - 10.).abs() < 1e-8).unwrap();
        assert!(
            (direct.0 - Vector3::new(10., 20., 30.)).length() < 1e-8,
            "source base subtracted once: {direct:?}"
        );
        let want = Vector3::new(
            10. + 2. * (endpoint - 10.) * 0.5f64.cos(),
            20.,
            30. - 2. * (endpoint - 10.) * 0.5f64.sin(),
        );
        assert!((direct.1 - want).length() < 1e-8, "{direct:?} != {want:?}");
        if let Some(old) = previous {
            assert_ne!(
                now, old,
                "refresh must change dependent occurrence graphics"
            );
        }
        previous = Some(now);
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|e| match e {
            EntityType::Insert(x)
                if (x.common.owner_handle == model
                    && (x.block_name == "grondplan" || x.block_name == "LOCAL"))
                    || papers.contains(&x.common.owner_handle) =>
            {
                Some(x.common.handle)
            }
            _ => None,
        })
        .collect();
    assert_eq!(handles.len(), 5);
    for handle in handles {
        let owner = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .owner_handle;
        let layout = if owner == model {
            "Model".into()
        } else {
            app.tabs[i]
                .scene
                .session.document
                .block_records
                .iter()
                .find(|b| b.handle == owner)
                .and_then(|b| app.tabs[i].scene.session.document.objects.get(&b.layout))
                .and_then(|o| {
                    if let document::objects::ObjectType::Layout(l) = o {
                        Some(l.name.clone())
                    } else {
                        None
                    }
                })
                .unwrap()
        };
        let reply = control(&mut app, json!({"op":"layout_activate","name":layout}));
        assert_eq!(reply["ok"], true, "{reply}");
        // Headless tests have no real window to initialize the viewport dimensions.
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600., 800.);
        let before = drawn(&app.tabs[i].scene.session.document, owner);
        let bounds = |doc: &document::Document| {
            crate::scene::convert::tess::entity_bounds_in(doc, doc.get_entity(handle).unwrap())
        };
        let before_bounds = bounds(&app.tabs[i].scene.session.document);
        let reply = control(
            &mut app,
            json!({"op":"grip_drag","handle":handle.to_string(),"grip_id":0,"point":[15,20,30]}),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let moved = drawn(&app.tabs[i].scene.session.document, owner);
        assert_ne!(before, moved);
        let moved_bounds = bounds(&app.tabs[i].scene.session.document);
        assert_ne!(
            before_bounds, moved_bounds,
            "occurrence bounds must move with grips"
        );
        let reply = control(&mut app, json!({"op":"undo"}));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(drawn(&app.tabs[i].scene.session.document, owner), before);
        assert_eq!(bounds(&app.tabs[i].scene.session.document), before_bounds);
        let reply = control(&mut app, json!({"op":"redo"}));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(drawn(&app.tabs[i].scene.session.document, owner), moved);
        assert_eq!(bounds(&app.tabs[i].scene.session.document), moved_bounds);
    }
    let prepared = app.tabs[i].scene.document_for_save_with(crate::io::xref::strip_resolved_xref_content);
    let bytes = ocs_save::write_external_for_edit(
        &prepared,
        ocs_save::external_format("ifccad").unwrap(),
        false,
        Some(&session),
    )
    .unwrap();
    let saved = load_ifccad_bytes(&bytes, Default::default())
        .unwrap()
        .into_document();
    assert_eq!(saved.external_sources, original.external_sources);
    assert_eq!(saved.blocks.len(), original.blocks.len());
    assert_eq!(saved.model.entities.len(), original.model.entities.len());
    assert_eq!(saved.paper_layouts.len(), 2);
    let expected_model = drawn(&app.tabs[i].scene.session.document, model);
    let name = |doc: &document::Document, handle| {
        let record = doc
            .block_records
            .iter()
            .find(|b| b.handle == handle)
            .unwrap();
        let document::objects::ObjectType::Layout(layout) =
            doc.objects.get(&record.layout).unwrap()
        else {
            panic!()
        };
        layout.name.clone()
    };
    let expected_paper: Vec<_> = papers
        .iter()
        .map(|p| {
            (
                name(&app.tabs[i].scene.session.document, *p),
                drawn(&app.tabs[i].scene.session.document, *p),
            )
        })
        .collect();
    let (offline, next) = ocs_save::read_ifccad_for_edit(&bytes).unwrap();
    let again = ocs_save::write_external_for_edit(
        &offline.document,
        ocs_save::external_format("ifccad").unwrap(),
        false,
        next.as_ref(),
    )
    .unwrap();
    let read = load_ifccad_bytes(&again, Default::default()).unwrap();
    assert_eq!(read.document().external_sources, saved.external_sources);

    // Sources are absent on reopen. Binding again must reproduce edited graphics,
    // including normalized local-block origins, rather than just source metadata.
    let mut reopened = OpenCADStudio::new_for_test();
    reopened.automation_op(r#"{"op":"new"}"#);
    let j = reopened.active_tab;
    reopened.tabs[j].scene.session.document = offline.document;
    crate::io::normalize_block_origins(&mut reopened.tabs[j].scene.session.document);
    reopened.tabs[j].ifccad_session = next;
    let reply = control(
        &mut reopened,
        json!({"op":"xref_source_register","source_id":"1","file_name":"Detail.dwg","data_base64":last_source}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let doc = &reopened.tabs[j].scene.session.document;
    let compare = |actual: Vec<(Vector3, Vector3)>, expected: &Vec<(Vector3, Vector3)>| {
        assert_eq!(actual.len(), expected.len());
        for ((a, b), (c, d)) in actual.iter().zip(expected) {
            assert!(
                (*a - *c).length() < 1e-9 && (*b - *d).length() < 1e-9,
                "offline/rebound graphics differ: {actual:?} != {expected:?}"
            );
        }
    };
    compare(
        drawn(doc, doc.header.model_space_block_handle),
        &expected_model,
    );
    for owner in doc.block_records.iter().filter(|b| b.is_paper_space()) {
        let key = name(doc, owner.handle);
        let expected = &expected_paper.iter().find(|(n, _)| *n == key).unwrap().1;
        compare(drawn(doc, owner.handle), expected);
    }
}

#[test]
fn read_only_blocks_wblock_node_graph_save_and_allows_plot() {
    let mut app = OpenCADStudio::new_headless(true);
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();

    let wblock_out = std::env::temp_dir().join(format!("ocs_ro_wb_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&wblock_out);
    let wb_escaped = wblock_out.to_string_lossy().replace('\\', "\\\\");
    let wb_resp = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"ro-wb","document_id":{{doc}},"path":"{wb_escaped}","handles":["{handle}"]}}"#
        ),
    );
    assert_eq!(wb_resp["ok"], false, "{wb_resp}");
    assert_eq!(wb_resp["code"], "read_only", "{wb_resp}");
    assert!(!wblock_out.exists(), "wblock must not create files in read-only mode");

    let ocg_out = std::env::temp_dir().join(format!("ocs_ro_ng_{}.ocg", std::process::id()));
    let _ = std::fs::remove_file(&ocg_out);
    let ocg_escaped = ocg_out.to_string_lossy().replace('\\', "\\\\");
    let ng_resp = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"node_graph","request_id":"ro-ng","document_id":{{doc}},"action":"save","path":"{ocg_escaped}"}}"#
        ),
    );
    assert_eq!(ng_resp["ok"], false, "{ng_resp}");
    assert_eq!(ng_resp["code"], "read_only", "{ng_resp}");
    assert!(!ocg_out.exists(), "node_graph save must not create .ocg in read-only mode");

    // GUI and command-line write entry points are also blocked under --read-only.
    let err_before = app.command_line.error_revision;
    let _ = app.update(crate::app::Message::Wblock(WblockMsg::Save("*".to_string())));
    assert_ne!(app.command_line.error_revision, err_before);

    let err_before = app.command_line.error_revision;
    let _ = app.on_wblock_save_result_some("*".to_string(), wblock_out.clone());
    assert_ne!(app.command_line.error_revision, err_before);
    assert!(!wblock_out.exists());

    let err_before = app.command_line.error_revision;
    let _ = app.dispatch_command("WBLOCK");
    assert_ne!(app.command_line.error_revision, err_before);
    assert!(app.dialogs.wblock.is_none());

    let err_before = app.command_line.error_revision;
    let _ = app.on_graph(crate::ui::node_graph::GraphMsg::Save);
    assert_ne!(app.command_line.error_revision, err_before);

    // Maintainer Decision #3: PDF/SVG plot exports remain allowed in --read-only.
    let pdf_out = std::env::temp_dir().join(format!("ocs_ro_plot_{}.pdf", std::process::id()));
    let _ = std::fs::remove_file(&pdf_out);
    let pdf_escaped = pdf_out.to_string_lossy().replace('\\', "\\\\");
    let plot_resp = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"plot","request_id":"ro-plot","document_id":{{doc}},"path":"{pdf_escaped}"}}"#
        ),
    );
    assert_eq!(plot_resp["ok"], true, "{plot_resp}");
    assert!(pdf_out.is_file());
    let _ = std::fs::remove_file(&pdf_out);
}

#[test]
fn wblock_requires_overwrite_when_destination_exists() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 2"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();

    let out = std::env::temp_dir().join(format!("ocs_wb_overwrite_{}.dxf", std::process::id()));
    std::fs::write(&out, b"keep").unwrap();
    let escaped = out.to_string_lossy().replace('\\', "\\\\");

    let refused = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-ow-1","document_id":{{doc}},"path":"{escaped}","handles":["{handle}"]}}"#
        ),
    );
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["code"], "destination_exists", "{refused}");
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");

    let allowed = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-ow-2","document_id":{{doc}},"path":"{escaped}","overwrite":true,"handles":["{handle}"]}}"#
        ),
    );
    assert_eq!(allowed["ok"], true, "{allowed}");
    assert_ne!(std::fs::read(&out).unwrap(), b"keep");
    let _ = std::fs::remove_file(&out);
}

#[test]
fn legacy_automation_op_blocks_mutations_when_disabled() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.control.enabled = false;

    for req_line in [
        r#"{"op":"run","cmd":"CIRCLE 0,0 1"}"#,
        r#"{"op":"new"}"#,
        r#"{"op":"undo"}"#,
        r#"{"op":"select","clear":true}"#,
        r#"{"op":"text_replace","find":"a","replace":"b"}"#,
    ] {
        let resp = app.automation_op(req_line);
        assert_eq!(resp["ok"], false, "{req_line}: {resp}");
        assert_eq!(resp["code"], "disabled", "{req_line}: {resp}");
    }

    let read_resp = app.automation_op(r#"{"op":"layers"}"#);
    assert_eq!(read_resp["ok"], true, "{read_resp}");
}
