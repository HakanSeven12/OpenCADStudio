use document::entities::{AttributeEntity, EntityType, Insert};
use document::objects::{Dictionary, ObjectType};
use document::types::{Handle, Vector3};
use serde_json::{json, Value};

use super::OpenCADStudio;

/// Whole floats match their integer; integers past f64 precision never
/// match the neighbouring float they round onto.
#[test]
fn numbers_match_by_value_without_precision_loss() {
    let number = |value: Value| match value {
        Value::Number(number) => number,
        _ => unreachable!(),
    };
    assert!(super::numbers_match(
        &number(json!(10)),
        &number(json!(10.0))
    ));
    assert!(!super::numbers_match(
        &number(json!(10)),
        &number(json!(10.5))
    ));
    let past_precision = number(json!(9_007_199_254_740_993_u64));
    assert!(!super::numbers_match(
        &past_precision,
        &number(json!(9_007_199_254_740_992.0))
    ));
    assert!(super::numbers_match(
        &number(json!(-3)),
        &number(json!(-3.0))
    ));
}

fn execute(app: &mut OpenCADStudio, mut request: Value, id: &str) -> Value {
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let object = request.as_object_mut().unwrap();
    object.insert("protocol".into(), json!(1));
    object.insert("request_id".into(), json!(id));
    object.insert("document_id".into(), state["document_id"].clone());
    object.insert("revision".into(), state["revision"].clone());
    app.automation_op(&request.to_string())
}

#[test]
fn entities_records_expose_the_reference_only_designation() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;

    let handle =
        app.tabs[i]
            .scene
            .add_entity(EntityType::Line(document::entities::Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(10.0, 0.0, 0.0),
            )));
    // The designation is plugin-mutated scene state: mark through the
    // same host API a plugin uses, so the read surface reflects the
    // live set rather than any stored marker.
    fn mark(app: &mut OpenCADStudio, handle: Handle, on: bool) {
        let i = app.active_tab;
        crate::app::plugin_host::HostSession::new(app, i)
            .set_reference_only(handle, on)
            .expect("mark through the plugin host API");
    }

    // The read surface reports the designation alongside the record.
    mark(&mut app, handle, true);
    let records = app.record_query(&json!({"collection":"entities"}));
    assert_eq!(records["count"], 1);
    assert_eq!(
        records["records"][0]["handle"],
        json!(format!("{:X}", handle.value()))
    );
    assert_eq!(records["records"][0]["reference_only"], json!(true));

    // The MCP write path treats a reference-only entity like a locked
    // layer: the edit is refused, honestly.
    let refused = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"entities",
            "handle": format!("{:X}", handle.value()),
            "updates":[{"path":"/end/x","value":20.0}],
        }),
        "reference-only",
    );
    assert_eq!(refused["ok"], json!(false));
    assert_eq!(refused["code"], json!("reference_only"));

    // Clearing the designation is reported too.
    mark(&mut app, handle, false);
    let records = app.record_query(&json!({"collection":"entities"}));
    assert_eq!(records["records"][0]["reference_only"], json!(false));
}

#[test]
fn selectable_custom_record_updates_are_refused() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut entity = EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    ));
    let mut stamp = document::xdata::ExtendedDataRecord::new("CVIFC-CLASS:LINE");
    stamp.add_value(document::xdata::XDataValue::Integer32(1));
    stamp.add_value(document::xdata::XDataValue::String(String::new()));
    stamp.add_value(document::xdata::XDataValue::Integer32(1));
    entity.common_mut().extended_data.add_record(stamp);
    let handle = app.tabs[i].scene.add_entity(entity);

    let refused = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"entities",
            "handle": format!("{:X}", handle.value()),
            "updates":[{"path":"/end/x","value":20.0}],
        }),
        "selectable-custom",
    );
    assert_eq!(refused["ok"], json!(false));
    assert_eq!(refused["code"], json!("native_edit_disabled"));
    let Some(EntityType::Line(line)) = app.tabs[i].scene.session.document.get_entity(handle) else {
        panic!("the selectable custom line survives")
    };
    assert_eq!(line.end.x, 10.0);
}

#[test]
fn entities_records_display_type_stays_native_without_a_loaded_plugin() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;

    // An entity stamped with a perfect plugin class identity (registered
    // app, class-prefix key) still shows the native display while no
    // declaring plugin is loaded — the gating is live manager state.
    let mut entity = EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    ));
    let mut record = document::xdata::ExtendedDataRecord::new("CVIFC");
    record.add_value(document::xdata::XDataValue::String(
        "CVIFC-CLASS:LINE".to_string(),
    ));
    entity.common_mut().extended_data.add_record(record);
    app.tabs[i].scene.add_entity(entity);

    let records = app.record_query(&json!({"collection":"entities"}));
    assert_eq!(records["count"], 1);
    assert_eq!(records["records"][0]["type"], json!("Line"));
    assert_eq!(
        records["records"][0]["display_type"],
        json!("Line"),
        "display_type is byte-identical to the native ui_name when no plugin is loaded"
    );
}

#[test]
fn records_query_and_edit_every_mutable_record_family() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;

    let mut insert = Insert::new("A_CPT", Vector3::new(12.0, 34.0, 5.0));
    insert
        .attributes
        .push(AttributeEntity::simple("COMPANY", "BPH"));
    let entity = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));

    let object_handle = Handle::new(0x500);
    let mut dictionary = Dictionary::new();
    dictionary.handle = object_handle;
    app.tabs[i]
        .scene
        .session.document
        .objects
        .insert(object_handle, ObjectType::Dictionary(dictionary));

    let records = app.record_query(&json!({
        "collection":"entities",
        "type":"Insert",
        "where":[{"path":"/attributes/0/tag","value":"COMPANY"}]
    }));
    assert_eq!(records["count"], 1);
    assert_eq!(records["records"][0]["properties"]["block_name"], "A_CPT");
    assert_eq!(
        records["records"][0]["properties"]["attributes"][0]["value"],
        "BPH"
    );

    let edited = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"entities",
            "handle":format!("{:X}", entity.value()),
            "updates":[
                {"path":"/attributes/0/value","expected":"BPH","value":"Edited"},
                {"path":"/insert_point/x","value":20.0}
            ]
        }),
        "edit-entity",
    );
    assert_eq!(edited["status"], "completed", "{edited}");
    assert_eq!(edited["result"]["changed"], true);
    let EntityType::Insert(insert) = app.tabs[i].scene.session.document.get_entity(entity).unwrap()
    else {
        panic!("expected insert")
    };
    assert_eq!(insert.attributes[0].value, "Edited");
    assert_eq!(insert.insert_point.x, 20.0);

    let object_edit = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"objects",
            "handle":"500",
            "updates":[{"path":"/hard_owner","value":true}]
        }),
        "edit-object",
    );
    assert_eq!(object_edit["result"]["changed"], true, "{object_edit}");
    let Some(ObjectType::Dictionary(dictionary)) =
        app.tabs[i].scene.session.document.objects.get(&object_handle)
    else {
        panic!("expected dictionary")
    };
    assert!(dictionary.hard_owner);

    let layer_edit = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"layers",
            "name":"0",
            "updates":[{"path":"/is_plottable","value":false}]
        }),
        "edit-layer",
    );
    assert_eq!(layer_edit["result"]["changed"], true, "{layer_edit}");
    assert!(
        !app.tabs[i]
            .scene
            .session.document
            .layers
            .get("0")
            .unwrap()
            .is_plottable
    );

    let header_edit = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"header",
            "updates":[{"path":"/point_display_size","value":7.5}]
        }),
        "edit-header",
    );
    assert_eq!(header_edit["result"]["changed"], true, "{header_edit}");
    assert_eq!(app.tabs[i].scene.session.document.header.point_display_size, 7.5);

    let summary_edit = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"summary_info",
            "updates":[{"path":"/author","value":"MCP"}]
        }),
        "edit-summary",
    );
    assert_eq!(summary_edit["result"]["changed"], true, "{summary_edit}");
    assert_eq!(app.tabs[i].scene.session.document.summary_info.author, "MCP");

    let undo = execute(&mut app, json!({"op":"undo"}), "undo-summary");
    assert_eq!(undo["status"], "completed", "{undo}");
    assert!(app.tabs[i].scene.session.document.summary_info.author.is_empty());
}

/// `entities_create` and `property` take a colour as an index number or
/// `{"rgb":[r,g,b]}`, but `set_properties` only took the serialized enum:
/// `{"path":"/color","value":3}` on a layer failed with "invalid type:
/// integer". Every Color-typed path now takes all three forms.
#[test]
fn set_properties_takes_colour_numbers_and_rgb_like_the_other_ops() {
    use document::types::Color;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let layer = |app: &OpenCADStudio| app.tabs[i].scene.session.document.layers.get("0").unwrap().color;
    let set_layer = |app: &mut OpenCADStudio, id: &str, path: &str, value: Value| {
        execute(
            app,
            json!({
                "op":"set_properties",
                "collection":"layers",
                "name":"0",
                "updates":[{"path":path,"value":value}]
            }),
            id,
        )
    };

    let index = set_layer(&mut app, "layer-index", "/color", json!(3));
    assert_eq!(index["status"], "completed", "{index}");
    assert_eq!(layer(&app), Color::Index(3));
    let rgb = set_layer(
        &mut app,
        "layer-rgb",
        "/color",
        json!({"rgb":[255, 128, 0]}),
    );
    assert_eq!(rgb["status"], "completed", "{rgb}");
    assert_eq!(layer(&app), Color::from_rgb(255, 128, 0));
    let serialized = set_layer(&mut app, "layer-serde", "/color", json!({"Index":5}));
    assert_eq!(serialized["status"], "completed", "{serialized}");
    assert_eq!(layer(&app), Color::Index(5));

    let out_of_range = set_layer(&mut app, "layer-300", "/color", json!(300));
    assert_eq!(out_of_range["code"], "invalid_update", "{out_of_range}");
    assert_eq!(
        layer(&app),
        Color::Index(5),
        "a refused colour changes nothing"
    );
    // Only Color-typed paths convert: a number into a string field is
    // still a type error, not a colour.
    let not_colour = set_layer(&mut app, "layer-desc", "/description", json!(3));
    assert_ne!(not_colour["status"], "completed", "{not_colour}");

    let line =
        document::entities::Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    let entity = app.tabs[i].scene.add_entity(EntityType::Line(line));
    let red = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"entities",
            "handle":format!("{:X}", entity.value()),
            "updates":[{"path":"/common/color","value":1}]
        }),
        "entity-red",
    );
    assert_eq!(red["status"], "completed", "{red}");
    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(entity)
            .unwrap()
            .common()
            .color,
        Color::Index(1)
    );
}

/// A TABLE draws its saved picture block until `block_record_handle` is
/// cleared. A `set_properties` edit of a cell's text left the old picture
/// in place, so the drawing kept showing the previous text.
#[test]
fn set_properties_cell_text_redraws_the_table_picture() {
    use document::entities::Table;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut source = Table::new(Vector3::ZERO, 3, 2);
    source.set_cell_text(2, 0, "A");
    let entity = app.tabs[i]
        .scene
        .add_entity(EntityType::Table(Box::new(source)));
    let picture_texts = |app: &OpenCADStudio| -> Vec<String> {
        let document = &app.tabs[i].scene.session.document;
        let Some(EntityType::Table(table)) = document.get_entity(entity) else {
            panic!("expected TABLE");
        };
        let record = table
            .block_record_handle
            .and_then(|h| document.block_records.iter().find(|r| r.handle == h))
            .or_else(|| document.block_records.get(&table.block_name))
            .expect("table resolves to a picture block");
        record
            .entity_handles
            .iter()
            .filter_map(|h| match document.get_entity(*h) {
                Some(EntityType::MText(text)) => Some(text.value.clone()),
                _ => None,
            })
            .collect()
    };
    assert!(picture_texts(&app).iter().any(|text| text == "A"));

    let edit = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"entities",
            "handle":format!("{:X}", entity.value()),
            "updates":[
                {"path":"/rows/2/cells/0/contents/0/value/text","value":"B"},
                {"path":"/rows/2/cells/0/contents/0/value/formatted_value","value":"B"}
            ]
        }),
        "table-cell-text",
    );
    assert_eq!(edit["status"], "completed", "{edit}");
    let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity(entity)
    else {
        panic!("expected TABLE");
    };
    assert_eq!(table.cell_text(2, 0), Some("B"));
    let texts = picture_texts(&app);
    assert!(
        texts.iter().any(|text| text == "B"),
        "picture shows {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "A"),
        "stale picture {texts:?}"
    );
}

#[test]
fn set_properties_expected_matches_whole_number_floats_by_value() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let insert = Insert::new("A_CPT", Vector3::new(12.0, 34.0, 5.0));
    let entity = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));
    let handle = format!("{:X}", entity.value());

    // `12` is how every JSON client sends the stored `12.0`.
    let scalar = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"entities",
            "handle":handle,
            "updates":[{"path":"/insert_point/x","expected":12,"value":20.0}]
        }),
        "whole-number-scalar",
    );
    assert_eq!(scalar["status"], "completed", "{scalar}");

    let nested = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"entities",
            "handle":handle,
            "updates":[{
                "path":"/insert_point",
                "expected":{"x":20,"y":34,"z":5},
                "value":{"x":1.5,"y":2.0,"z":3.0}
            }]
        }),
        "whole-number-nested",
    );
    assert_eq!(nested["status"], "completed", "{nested}");
    let EntityType::Insert(insert) = app.tabs[i].scene.session.document.get_entity(entity).unwrap()
    else {
        panic!("expected insert")
    };
    assert_eq!(insert.insert_point.x, 1.5);

    let stale = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"entities",
            "handle":handle,
            "updates":[{"path":"/insert_point/x","expected":2,"value":9.0}]
        }),
        "stale-number",
    );
    assert_ne!(stale["status"], "completed", "{stale}");
    let EntityType::Insert(insert) = app.tabs[i].scene.session.document.get_entity(entity).unwrap()
    else {
        panic!("expected insert")
    };
    assert_eq!(insert.insert_point.x, 1.5);
}

#[test]
fn record_schema_describes_absent_types_fields_enums_units_and_write_rules() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let catalog = app.record_schema(&json!({"collection":"entities"}));
    assert_eq!(catalog["ok"], true, "{catalog}");
    assert_eq!(catalog["root_type"], "EntityType");
    assert_eq!(catalog["count"], 48);
    assert!(catalog["record_types"]
        .as_array()
        .unwrap()
        .iter()
        .any(|record| record["type"] == "Insert" && record["schema_type"] == "Insert"));

    let schema = app.record_schema(&json!({
        "collection":"entities",
        "type":"Insert"
    }));
    assert_eq!(schema["ok"], true, "{schema}");
    assert!(schema["definitions"].get("Insert").is_some());
    assert!(schema["definitions"].get("AttributeEntity").is_some());
    assert!(schema["runtime_schema"].is_null());
    let fields = schema["fields"].as_array().unwrap();
    let field = |path: &str| {
        fields
            .iter()
            .find(|field| field["path"] == path)
            .unwrap_or_else(|| panic!("missing schema field {path}"))
    };
    assert_eq!(field("/common/handle")["writable"], false);
    assert_eq!(field("/insert_point")["unit"], "drawing_units");
    assert_eq!(field("/rotation")["unit"], "radians");
    assert_eq!(
        field("/attributes")["item_path_template"],
        "/attributes/{index}"
    );
    assert_eq!(field("/attributes/{index}/value")["writable"], true);

    let text = app.record_schema(&json!({"collection":"entities","type":"Text"}));
    let alignment = text["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["path"] == "/horizontal_alignment")
        .expect("horizontal alignment schema");
    assert!(alignment["constraints"]["allowed_variants"]
        .as_array()
        .is_some_and(|variants| variants.len() >= 3));

    let unknown = app.record_schema(&json!({"collection":"objects","type":"Unknown"}));
    assert_eq!(unknown["schema_type"], "ObjectType");
    let fields = unknown["fields"].as_array().unwrap();
    let field = |path: &str| {
        fields
            .iter()
            .find(|field| field["path"] == path)
            .unwrap_or_else(|| panic!("missing enum variant field {path}"))
    };
    assert_eq!(field("/type_name")["writable"], true);
    assert_eq!(field("/handle")["writable"], false);
    assert_eq!(field("/owner")["writable"], false);
    assert_eq!(field("/raw_dwg_handle_bits")["writable"], true);

    let dimension = app.record_schema(&json!({"collection":"entities","type":"Dimension"}));
    let fields = dimension["fields"].as_array().unwrap();
    assert!(fields.iter().any(|field| field["path"] == "/Linear"));
    assert!(fields.iter().any(
        |field| field["path"] == "/Linear/base/common/handle" && field["writable"] == false
    ));
    assert!(fields.iter().any(|field| field["path"] == "/Radius"));

    let section_style = app
        .record_schema(&json!({"collection":"section_view_style","type":"SectionViewStyle"}));
    assert_eq!(section_style["schema_type"], "EntitySectionViewStyle");
    assert!(section_style["fields"]
        .as_array()
        .is_some_and(|fields| fields
            .iter()
            .any(|field| field["path"] == "/arrow_size" && field["unit"] == "drawing_units")));

    let class = app.record_schema(&json!({"collection":"classes","type":"Class"}));
    assert_eq!(class["schema_type"], "DxfClass");
    assert!(class["fields"]
        .as_array()
        .is_some_and(|fields| fields.iter().any(|field| field["path"] == "/dxf_name")));

    for (collection, root) in [("entities", "EntityType"), ("objects", "ObjectType")] {
        let complete = app.record_schema(&json!({"collection":collection,"type":root}));
        assert_eq!(complete["ok"], true, "{root}: {complete}");
        assert!(complete["fields"]
            .as_array()
            .is_some_and(|fields| !fields.is_empty()));
        let bytes = serde_json::to_vec(&complete).unwrap().len();
        assert!(bytes < 8 * 1024 * 1024, "{root} schema is {bytes} bytes");
    }
}

#[test]
fn record_updates_reject_type_identity_and_compare_failures() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let entity = app.tabs[i]
        .scene
        .add_entity(EntityType::Insert(Box::new(Insert::new("A", Vector3::ZERO))));
    let handle = format!("{:X}", entity.value());

    let wrong_type = execute(
        &mut app,
        json!({"op":"set_properties","collection":"entities","handle":handle,
            "updates":[{"path":"/rotation","value":"invalid"}]}),
        "wrong-type",
    );
    assert_eq!(wrong_type["code"], "invalid_value", "{wrong_type}");

    let identity = execute(
        &mut app,
        json!({"op":"set_properties","collection":"entities","handle":handle,
            "updates":[{"path":"/common/handle","value":99}]}),
        "identity",
    );
    assert_eq!(identity["code"], "invalid_update", "{identity}");

    let identity_parent = execute(
        &mut app,
        json!({"op":"set_properties","collection":"entities","handle":handle,
            "updates":[{"path":"/common","value":{}}]}),
        "identity-parent",
    );
    assert_eq!(
        identity_parent["code"], "invalid_update",
        "{identity_parent}"
    );

    let compare = execute(
        &mut app,
        json!({"op":"set_properties","collection":"entities","handle":handle,
            "updates":[{"path":"/rotation","expected":1.0,"value":2.0}]}),
        "compare",
    );
    assert_eq!(compare["code"], "invalid_update", "{compare}");
}

#[test]
fn block_records_report_a_dynamic_definitions_evaluated_references() {
    use document::entities::Line;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "DOOR_DYN",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 90.0, 0.0, 0.0)),
            EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 0.0, 45.0, 0.0)),
        ],
    );
    let definition = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("DOOR_DYN")
        .unwrap()
        .handle;
    let parameter = crate::scene::block_visibility::create(
        &mut app.tabs[i].scene.session.document,
        definition,
        Vector3::ZERO,
    )
    .unwrap();
    let closed = crate::scene::block_visibility::add_state(
        &mut app.tabs[i].scene.session.document,
        parameter,
        "Closed",
        0,
    )
    .unwrap();
    let members = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("DOOR_DYN")
        .unwrap()
        .entity_handles
        .clone();
    crate::scene::block_visibility::set_visible(
        &mut app.tabs[i].scene.session.document,
        parameter,
        closed,
        &[members[1]],
        false,
    );
    crate::scene::block_visibility::finish_editing(&mut app.tabs[i].scene.session.document, definition);

    let insert = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "DOOR_DYN",
        Vector3::new(10.0, 20.0, 0.0),
    ))));
    let anonymous = app.tabs[i]
        .scene
        .visibility_representation(insert)
        .expect("the evaluated representation");

    let records = app.record_query(&json!({"collection":"block_records"}));
    let by_name = |name: &str| -> Value {
        records["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["name"] == json!(name))
            .cloned()
            .unwrap_or_else(|| panic!("record {name} in {records}"))
    };
    // The definition the operator inserted reports the reference…
    assert_eq!(
        by_name("DOOR_DYN")["properties"]["insert_handles"],
        json!([insert.value()]),
        "{records}"
    );
    // …and the generated record does not advertise it a second time.
    assert_eq!(
        by_name(&anonymous)["properties"]["insert_handles"],
        json!([]),
        "{records}"
    );
    let total: usize = records["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| {
            record["properties"]["insert_handles"]
                .as_array()
                .map_or(0, Vec::len)
        })
        .sum();
    assert_eq!(total, 1, "{records}");
}

#[test]
fn block_record_reference_lists_are_derived_and_read_only() {
    use document::entities::Line;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "PART",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_coords(
            0.0, 0.0, 0.0, 10.0, 0.0, 0.0,
        ))],
    );
    app.tabs[i].scene.define_block_raw(
        "*U7",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_coords(
            0.0, 0.0, 0.0, 10.0, 0.0, 0.0,
        ))],
    );
    let definition = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PART")
        .unwrap()
        .handle;
    let generated = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("*U7")
        .unwrap()
        .handle;
    let mut tag = document::xdata::ExtendedDataRecord::new("AcDbBlockRepBTag");
    tag.add_value(document::xdata::XDataValue::Integer16(1));
    tag.add_value(document::xdata::XDataValue::Handle(definition));
    app.tabs[i]
        .scene
        .session.document
        .set_object_xdata_record(generated, tag);
    let insert = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "*U7",
        Vector3::new(5.0, 5.0, 0.0),
    ))));
    app.tabs[i]
        .scene
        .session.document
        .block_records
        .get_mut("*U7")
        .unwrap()
        .insert_handles
        .push(insert);

    let refused = execute(
        &mut app,
        json!({
            "op":"set_properties",
            "collection":"block_records",
            "name":"*U7",
            "updates":[{"path":"/insert_handles","value":[]}],
        }),
        "derived-reference-list",
    );
    assert_eq!(refused["ok"], json!(false), "{refused}");
    assert_eq!(refused["code"], json!("invalid_update"), "{refused}");
    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("*U7")
            .unwrap()
            .insert_handles,
        vec![insert]
    );
}

#[test]
fn records_create_builds_arbitrary_entity_types_with_defaults_updates_and_layout() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let reply = execute(
        &mut app,
        json!({
            "op": "records_create",
            "records": [
                {
                    "type": "Ray",
                    "properties": {
                        "base_point": {"x": 1.0, "y": 2.0, "z": 0.0},
                        "direction": {"x": 0.0, "y": 1.0, "z": 0.0},
                        "common": {"layer": "GUIDES"}
                    }
                },
                {
                    "type": "XLine",
                    "properties": {
                        "base_point": {"x": 5.0, "y": 0.0, "z": 0.0},
                        "direction": {"x": 1.0, "y": 0.0, "z": 0.0}
                    },
                    "updates": [
                        {"path": "/common/color", "value": 3}
                    ]
                }
            ]
        }),
        "rc-1",
    );
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["result"]["created"], json!(2), "{reply}");
    assert_eq!(reply["result"]["layers_created"], json!(["GUIDES"]), "{reply}");
    let handles = reply["result"]["handles"].as_array().unwrap();
    assert_eq!(handles.len(), 2);

    let ray_handle = Handle::new(u64::from_str_radix(handles[0].as_str().unwrap(), 16).unwrap());
    let xline_handle = Handle::new(u64::from_str_radix(handles[1].as_str().unwrap(), 16).unwrap());
    let doc = &app.tabs[app.active_tab].scene.session.document;
    match doc.get_entity(ray_handle).expect("ray created") {
        EntityType::Ray(ray) => {
            assert_eq!(ray.base_point, Vector3::new(1.0, 2.0, 0.0));
            assert_eq!(ray.direction, Vector3::new(0.0, 1.0, 0.0));
            assert_eq!(ray.common.layer, "GUIDES");
        }
        other => panic!("expected Ray, got {other:?}"),
    }
    match doc.get_entity(xline_handle).expect("xline created") {
        EntityType::XLine(xline) => {
            assert_eq!(xline.base_point, Vector3::new(5.0, 0.0, 0.0));
            assert_eq!(xline.common.color, document::types::Color::from_index(3));
        }
        other => panic!("expected XLine, got {other:?}"),
    }
}
