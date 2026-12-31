//! Copies between open documents.

use super::*;

#[test]
fn entities_copy_to_another_open_document() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    // A second document with its own layer table.
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"cp1","document_id":{target},"handles":["{handle}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1);

    // Source keeps the original; the target holds the fresh copy.
    assert_eq!(count_type(&mut app, "Circle"), 1);
    app.active_tab = 1;
    assert_eq!(count_type(&mut app, "Circle"), 1);
    app.active_tab = 0;

    // A missing target is refused.
    let missing = missing_document_id(&app);
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"cp2","document_id":{missing},"handles":["01"]}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "document_closed");
}

/// The copy is recorded in the target before it lands there, so one undo in the
/// target takes the whole pasted set back and leaves the source drawing alone.
#[test]
fn a_copy_to_another_document_undoes_in_the_target_only() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"cu1","document_id":{target},"handles":["{handle}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);

    app.active_tab = 1;
    assert_eq!(count_type(&mut app, "Circle"), 1, "the copy landed");
    let _ = app.update(crate::app::Message::History(HistoryMsg::Undo));
    assert_eq!(
        count_type(&mut app, "Circle"),
        0,
        "one undo in the target takes the whole copy back"
    );
    app.active_tab = 0;
    assert_eq!(
        count_type(&mut app, "Circle"),
        1,
        "and the source keeps the entity it copied"
    );
}

#[test]
fn a_copied_block_reference_arrives_with_its_definition() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,6"}"#);
    let q = app.automation_op(r#"{"op":"query","detail":"summary"}"#);
    let joined = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
        .collect::<Vec<_>>()
        .join(",");
    let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
        .as_u64()
        .unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"xd1","document_id":{doc},"name":"COPYME","base":[0,0,0],"handles":[{joined}]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let source = app.automation_op(r#"{"op":"query","type":"Insert","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"xd2","document_id":{target},"handles":["{source}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1);

    app.active_tab = 1;
    let record = app.tabs[1]
        .scene
        .session.document
        .block_records
        .iter()
        .find(|record| record.name == "COPYME");
    assert!(
        record.is_some(),
        "a copied reference must bring its definition: the target holds only {:?}",
        app.tabs[1]
            .scene
            .session.document
            .block_records
            .iter()
            .map(|record| record.name.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        record
            .expect("the definition travelled")
            .entity_handles
            .len(),
        2,
        "and the definition arrives with the geometry it owns"
    );

    let copied = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#);
    assert_eq!(
        copied["entities"][0]["block"], "COPYME",
        "the moved reference keeps the authored name, not the source's anonymous representation"
    );

    let audit = app.automation_op(r#"{"op":"audit"}"#);
    let dangling: Vec<&Value> = audit["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|issue| issue["code"] == "missing_block")
        .collect();
    assert!(
        dangling.is_empty(),
        "the target must not be left with a reference to a record it does not have: {audit}"
    );
}

/// A copied reference whose definition holds another reference brings both
/// definitions, so the pasted block does not render with an empty member.
#[test]
fn a_copied_nested_reference_brings_both_definitions() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let line = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        [0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
        .as_u64()
        .unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"n1","document_id":{doc},"name":"INNER","base":[0,0,0],"handles":["{line}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let inner = app.automation_op(r#"{"op":"query","type":"Insert","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"n2","document_id":{doc},"name":"OUTER","base":[0,0,0],"handles":["{inner}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let outer = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#)["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["block"] == "OUTER")
        .and_then(|entity| entity["handle"].as_str())
        .expect("the OUTER reference")
        .to_owned();

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"n3","document_id":{target},"handles":["{outer}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);

    app.active_tab = 1;
    let names: Vec<String> = app.tabs[1]
        .scene
        .session.document
        .block_records
        .iter()
        .map(|record| record.name.clone())
        .collect();
    assert!(
        names.iter().any(|name| name == "OUTER") && names.iter().any(|name| name == "INNER"),
        "the target needs the outer definition and the one its member names: {names:?}"
    );
    let outer_record = app.tabs[1]
        .scene
        .session.document
        .block_records
        .iter()
        .find(|record| record.name == "OUTER")
        .expect("the outer record travelled");
    assert_eq!(outer_record.entity_handles.len(), 1);
    let member = app.tabs[1]
        .scene
        .session.document
        .get_entity(outer_record.entity_handles[0])
        .expect("the outer definition holds its member");
    let document::EntityType::Insert(member) = member else {
        panic!("the outer definition's member is not a reference: {member:?}");
    };
    assert_eq!(
        member.block_name, "INNER",
        "and that member names the definition the copy brought with it"
    );
    let audit = app.automation_op(r#"{"op":"audit"}"#);
    assert!(
        !audit["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "missing_block"),
        "the target holds every record the pasted reference names: {audit}"
    );
}

/// A document that holds a reference to a definition it does not have keeps
/// that reference when it is written and read back, so the missing record is
/// still visible to the server's own audit after a round trip rather than
/// being silently repaired or dropped on write.
#[test]
fn a_dangling_reference_survives_a_dxf_round_trip() {
    use document::entities::Insert;
    use document::types::Vector3;

    let mut doc = document::Document::new();
    doc.add_entity(document::EntityType::Insert(Box::new(Insert::new(
        "MISSING",
        Vector3::ZERO,
    ))))
    .expect("the seeded reference");
    let bytes = document::DxfWriter::new(&doc)
        .write_to_vec()
        .expect("the drawing writes");
    let reopened = document::DxfReader::from_reader(std::io::Cursor::new(bytes))
        .expect("the drawing reads")
        .read()
        .expect("the drawing opens");
    let reference = reopened
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Insert(insert) if insert.block_name == "MISSING" => {
                Some(insert.common.handle)
            }
            _ => None,
        })
        .expect("the reference is preserved on write");
    assert!(
        reopened.block_records.get("MISSING").is_none(),
        "and the record it names is still absent, so the defect is not hidden"
    );
    assert!(
        reopened.block_records.get("*Model_Space").is_some(),
        "while the records the drawing does have still travel, so the absence is not vacuous"
    );
    assert!(matches!(
        reopened.get_entity(reference),
        Some(document::EntityType::Insert(_))
    ));
}

/// A copied reference's attribute values point at a definition, and in the
/// target that is the definition the copy brought, not the handle the source
/// drawing gave it.
#[test]
fn a_copied_attribute_reference_points_at_the_targets_definition() {
    use document::entities::{AttributeDefinition, AttributeEntity, EntityType, Insert, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut definition = AttributeDefinition::new("TAG1".into(), "Tag one".into(), "first".into());
    definition.insertion_point = Vector3::new(2.0, 1.0, 0.0);
    app.tabs[0].scene.define_block_raw(
        "ATTR_BLOCK",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )),
            EntityType::AttributeDefinition(Box::new(definition)),
        ],
    );
    let source_definition = app.tabs[0]
        .scene
        .session.document
        .block_records
        .get("ATTR_BLOCK")
        .expect("the definition was created")
        .entity_handles
        .iter()
        .copied()
        .find(|handle| {
            matches!(
                app.tabs[0].scene.session.document.get_entity(*handle),
                Some(EntityType::AttributeDefinition(_))
            )
        })
        .expect("the definition holds its attribute definition");

    let mut insert = Insert::new("ATTR_BLOCK", Vector3::ZERO);
    let mut attribute = AttributeEntity::new("TAG1".into(), "first".into());
    attribute.attdef_handle = source_definition;
    insert.attributes.push(attribute);
    let source = app.tabs[0]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(insert)))
        .expect("the seeded reference");

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    // Give the target a handle history of its own, so a source handle that
    // leaks into the copy cannot pass for a target handle by coincidence.
    for _ in 0..6 {
        app.tabs[1].scene.session.document.allocate_handle();
    }
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"at1","document_id":{target},"handles":["{:X}"]}}"#,
        source.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1);

    let doc = &app.tabs[1].scene.session.document;
    let record = doc
        .block_records
        .get("ATTR_BLOCK")
        .expect("the definition travelled");
    let target_definition = record
        .entity_handles
        .iter()
        .copied()
        .find(|handle| {
            matches!(doc.get_entity(*handle),
                Some(EntityType::AttributeDefinition(definition)) if definition.tag == "TAG1")
        })
        .expect("the copied definition holds a TAG1 definition");
    assert_ne!(
        target_definition, source_definition,
        "the target gives the definition its own handle"
    );
    let pasted = doc
        .entities()
        .find_map(|entity| match entity {
            EntityType::Insert(insert) if insert.block_name == "ATTR_BLOCK" => Some(insert),
            _ => None,
        })
        .expect("the reference arrived");
    assert_eq!(pasted.attributes.len(), 1, "the attribute value travelled");
    assert_eq!(pasted.attributes[0].tag, "TAG1");
    assert_eq!(
        pasted.attributes[0].attdef_handle, target_definition,
        "the value points at the definition in this drawing, not the handle the source gave it"
    );
}

/// A copied reference that shows its own evaluated copy brings both records —
/// the anonymous copy it displays and the dynamic definition it was evaluated
/// from — and keeps pointing at the definition in the target.
#[test]
fn a_copied_dynamic_reference_stays_dynamic_in_the_target() {
    use crate::scene::block_visibility;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "DYN",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_X,
        ))],
    );
    let reference = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new("DYN", Vector3::ZERO))))
        .expect("the seeded reference");
    let definition = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("DYN")
        .unwrap()
        .handle;
    let member = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("DYN")
        .unwrap()
        .entity_handles[0];
    {
        let doc = &mut app.tabs[i].scene.session.document;
        let parameter = block_visibility::create(doc, definition, Vector3::ZERO).unwrap();
        block_visibility::add_state(doc, parameter, "Hidden", 0).unwrap();
        block_visibility::set_visible(doc, parameter, 1, &[member], false);
        block_visibility::finish_editing(doc, definition);
    }

    let name = app.tabs[i]
        .scene
        .visibility_representation(reference)
        .expect("the reference gets its own evaluated copy");
    assert!(name.starts_with("*U"), "and names it: {name}");

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    // Give the target a handle history of its own, so the source's record
    // handle cannot pass for the target's by coincidence.
    for _ in 0..6 {
        app.tabs[1].scene.session.document.allocate_handle();
    }
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"dy1","document_id":{target},"handles":["{:X}"]}}"#,
        reference.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1, "{r}");

    let doc = &app.tabs[1].scene.session.document;
    let pasted = doc
        .entities()
        .find_map(|entity| match entity {
            EntityType::Insert(insert) if insert.block_name == name => Some(insert.common.handle),
            _ => None,
        })
        .expect("the evaluated reference arrived");
    let names: Vec<&str> = doc
        .block_records
        .iter()
        .map(|record| record.name.as_str())
        .collect();
    assert!(
        names.contains(&"DYN"),
        "the dynamic definition travelled: {names:?}"
    );
    assert!(
        names.contains(&name.as_str()),
        "and so does the evaluated copy it displays: {names:?}"
    );
    let travelled = doc
        .block_records
        .get("DYN")
        .expect("the definition travelled")
        .handle;
    assert_ne!(
        travelled, definition,
        "the target defines it under its own handle"
    );
    assert_eq!(
        doc.dynamic_definition_for_insert(pasted),
        Some(travelled),
        "the reference still names the definition its copy was evaluated from, here in the target"
    );
    assert!(
        doc.block_representations
            .values()
            .any(|&block| block == travelled),
        "and the representation link is registered with this drawing"
    );
}

/// A copied definition whose member reference carries attribute values points
/// those values at the attribute definition inside the copied definition, not
/// at the handle the source drawing gave it.
#[test]
fn a_copied_definition_points_its_nested_attribute_at_its_definition() {
    use document::entities::{AttributeDefinition, AttributeEntity, EntityType, Insert, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.tabs[0].scene.define_block_raw(
        "CHILD",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::UNIT_X)),
            EntityType::AttributeDefinition(Box::new(AttributeDefinition::new(
                "PART".into(),
                "Part".into(),
                "A1".into(),
            ))),
        ],
    );
    let child_definition = app.tabs[0]
        .scene
        .session.document
        .block_records
        .get("CHILD")
        .expect("the child definition was created")
        .entity_handles
        .iter()
        .copied()
        .find(|handle| {
            matches!(
                app.tabs[0].scene.session.document.get_entity(*handle),
                Some(EntityType::AttributeDefinition(_))
            )
        })
        .expect("the child holds its attribute definition");
    let mut child = Insert::new("CHILD", Vector3::ZERO);
    let mut attribute = AttributeEntity::new("PART".into(), "A1".into());
    attribute.attdef_handle = child_definition;
    child.attributes.push(attribute);
    let member = app.tabs[0]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(child)))
        .expect("the seeded child reference");
    let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
        .as_u64()
        .unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"na1","document_id":{doc},"name":"OUTER","base":[0,0,0],"handles":["{:X}"]}}"#,
        member.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let outer = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#)["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["block"] == "OUTER")
        .and_then(|entity| entity["handle"].as_str())
        .expect("the OUTER reference")
        .to_owned();

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    // Give the target a handle history of its own, so a source handle that
    // leaks into the copy cannot pass for a target handle by coincidence.
    for _ in 0..6 {
        app.tabs[1].scene.session.document.allocate_handle();
    }
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"na2","document_id":{target},"handles":["{outer}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1, "{r}");

    let doc = &app.tabs[1].scene.session.document;
    let target_child = doc
        .block_records
        .get("CHILD")
        .expect("the child definition travelled")
        .entity_handles
        .iter()
        .copied()
        .find(|handle| {
            matches!(doc.get_entity(*handle),
                Some(EntityType::AttributeDefinition(definition)) if definition.tag == "PART")
        })
        .expect("the copied child holds its attribute definition");
    assert_ne!(
        target_child, child_definition,
        "the target gives the definition its own handle"
    );
    let outer_record = doc
        .block_records
        .get("OUTER")
        .expect("the outer definition travelled");
    let nested = outer_record
        .entity_handles
        .iter()
        .filter_map(|handle| match doc.get_entity(*handle) {
            Some(EntityType::Insert(insert)) if insert.block_name == "CHILD" => Some(insert),
            _ => None,
        })
        .next()
        .expect("the outer definition holds the child reference");
    assert_eq!(nested.attributes.len(), 1, "the attribute value travelled");
    assert_eq!(
        nested.attributes[0].attdef_handle, target_child,
        "the value points at the definition in this drawing, not the handle the source gave it"
    );
}

/// A copied raster has to arrive registered in the target the way an
/// interactive paste registers it: the target's own definition of its file,
/// plus the reactor that links image and definition both ways. A copy that
/// lands only the entity leaves the target holding an image no object graph
/// points at.
#[test]
fn a_copied_image_arrives_registered_in_the_target() {
    use document::objects::{ImageDefinition, ObjectType};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let definition = app.tabs[0].scene.session.document.allocate_handle();
    let mut image_definition = ImageDefinition::with_dimensions("fx.bmp", 8, 8);
    image_definition.handle = definition;
    app.tabs[0]
        .scene
        .session.document
        .objects
        .insert(definition, ObjectType::ImageDefinition(image_definition));
    let mut image =
        document::entities::RasterImage::new("fx.bmp", document::types::Vector3::ZERO, 8.0, 8.0);
    image.definition_handle = Some(definition);
    let source = app.tabs[0]
        .scene
        .session.document
        .add_entity(document::EntityType::RasterImage(Box::new(image)))
        .expect("the seeded image");

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"xi1","document_id":{target},"handles":["{:X}"]}}"#,
        source.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1);

    let doc = &app.tabs[1].scene.session.document;
    let pasted = doc
        .entities()
        .find(|entity| matches!(entity, document::EntityType::RasterImage(_)))
        .map(|entity| entity.common().handle)
        .expect("the copied image is missing from the target");
    let Some(document::EntityType::RasterImage(image)) = doc.get_entity(pasted) else {
        unreachable!();
    };
    let Some(definition) = image
        .definition_handle
        .and_then(|handle| doc.objects.get(&handle))
    else {
        panic!("the copied image points at no definition of its file");
    };
    assert!(
        matches!(definition, ObjectType::ImageDefinition(found) if found.file_name == "fx.bmp"),
        "the target must hold a definition of the copied file"
    );
    let Some(reactor) = image.definition_reactor_handle else {
        panic!("the copied image is not registered with its definition");
    };
    let Some(ObjectType::ImageDefinitionReactor(object)) = doc.objects.get(&reactor) else {
        panic!("the reactor object is missing from the target");
    };
    assert_eq!(object.owner, pasted);
    assert_eq!(object.image_handle, pasted);
    let Some(ObjectType::ImageDefinition(found)) =
        doc.objects.get(&image.definition_handle.unwrap())
    else {
        unreachable!();
    };
    assert!(
        found.reactors.contains(&reactor),
        "the definition lists the reactor of the image that was copied in"
    );
}
