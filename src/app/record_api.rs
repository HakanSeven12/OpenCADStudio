use document::tables::{Table, TableEntry};
use iced::Task;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Map, Value};
use std::collections::VecDeque;
use std::sync::OnceLock;

use super::{Message, OpenCADStudio};

const COLLECTIONS: &[(&str, bool)] = &[
    ("entities", true),
    ("objects", true),
    ("layers", true),
    ("line_types", true),
    ("text_styles", true),
    ("block_records", true),
    ("dim_styles", true),
    ("app_ids", true),
    ("views", true),
    ("vports", true),
    ("ucss", true),
    ("vx_table", true),
    ("header", true),
    ("summary_info", true),
    ("classes", false),
    ("block_visibility", false),
    ("context_scales", false),
    ("block_representations", false),
    ("fields", false),
    ("dgn_line_style_definitions", false),
    ("dgn_line_style_components", false),
    ("vx_control_entries", false),
    ("section_view_style", false),
    ("view_rep_references", false),
    ("section_view_representations", false),
    ("notifications", false),
    ("preview", false),
    ("document", false),
];

fn collection_root_type(collection: &str) -> Option<&'static str> {
    Some(match collection {
        "entities" => "EntityType",
        "objects" => "ObjectType",
        "layers" => "Layer",
        "line_types" => "LineType",
        "text_styles" => "TextStyle",
        "block_records" => "BlockRecord",
        "dim_styles" => "DimStyle",
        "app_ids" => "AppId",
        "views" => "View",
        "vports" => "VPort",
        "ucss" => "Ucs",
        "vx_table" => "VxTableRecord",
        "header" => "HeaderVariables",
        "summary_info" => "SummaryInfo",
        "classes" => "DxfClass",
        "block_visibility" => "BlockVisibilityParameter",
        "context_scales"
        | "block_representations"
        | "vx_control_entries"
        | "section_view_representations"
        | "view_rep_references" => "Handle",
        "fields" => "FieldDef",
        "dgn_line_style_definitions" => "DgnLsDefinition",
        "dgn_line_style_components" => "DgnLsComponent",
        "notifications" => "NotificationCollection",
        "preview" => "Preview",
        "section_view_style" => "EntitySectionViewStyle",
        // This aggregate is assembled by OCS and has a live inferred schema.
        "document" => "Value",
        _ => return None,
    })
}

fn collection_is_mutable(collection: &str) -> bool {
    COLLECTIONS
        .iter()
        .find(|(name, _)| *name == collection)
        .is_some_and(|(_, mutable)| *mutable)
}

fn collection_record_name(collection: &str) -> Option<&'static str> {
    Some(match collection {
        "classes" => "Class",
        "fields" => "Field",
        "dgn_line_style_definitions" => "LineStyleDefinition",
        "dgn_line_style_components" => "LineStyleComponent",
        "section_view_style" => "SectionViewStyle",
        "view_rep_references" => "HandleReferences",
        "notifications" => "Notifications",
        "document" => "Document",
        _ => collection_root_type(collection)?,
    })
}

pub(crate) fn identity_paths(collection: &str) -> &'static [&'static str] {
    match collection {
        "entities" => &["/common/handle", "/common/owner_handle"],
        "objects" => &[
            "/handle",
            "/owner",
            "/common/handle",
            "/common/owner_handle",
        ],
        "header" => &["/handle_seed"],
        "summary_info" => &[],
        "layers" | "line_types" | "text_styles" | "block_records" | "dim_styles" | "app_ids"
        | "views" | "vports" | "ucss" | "vx_table" => &["/handle", "/name"],
        _ => &[],
    }
}

fn path_changes_identity(collection: &str, path: &str) -> bool {
    path_is_identity_field(collection, path)
        || identity_paths(collection).iter().any(|identity| {
            path == *identity
                || identity
                    .strip_prefix(path)
                    .is_some_and(|suffix| suffix.starts_with('/'))
        })
}

fn path_is_identity_field(collection: &str, path: &str) -> bool {
    match collection {
        "entities" => path.ends_with("/common/handle") || path.ends_with("/common/owner_handle"),
        "objects" => {
            matches!(path, "/handle" | "/owner")
                || path.ends_with("/common/handle")
                || path.ends_with("/common/owner_handle")
        }
        _ => identity_paths(collection).contains(&path),
    }
}

fn collect_identity_values(value: &Value, collection: &str, path: &str, output: &mut Vec<Value>) {
    if path_is_identity_field(collection, path) {
        output.push(json!({"path":path,"value":value}));
    }
    match value {
        Value::Object(object) => {
            for (name, value) in object {
                collect_identity_values(
                    value,
                    collection,
                    &format!("{path}/{}", json_pointer_name(name)),
                    output,
                );
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                collect_identity_values(value, collection, &format!("{path}/{index}"), output);
            }
        }
        _ => {}
    }
}

fn registry_types() -> &'static Map<String, Value> {
    static REGISTRY: OnceLock<Value> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        serde_json::from_str(ocs_plugin_api::get_embedded_type_registry_json())
            .expect("embedded type registry")
    })["types"]
        .as_object()
        .expect("type registry object")
}

fn failure(code: &str, message: impl Into<String>) -> Value {
    json!({"ok":false,"status":"failed","code":code,"error":message.into()})
}

fn json_value(value: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

fn enum_parts(value: &impl Serialize) -> Result<(String, Value), String> {
    let Value::Object(wrapper) = json_value(value)? else {
        return Err("record type is not represented by an object".into());
    };
    if wrapper.len() != 1 {
        return Err("record type has an invalid representation".into());
    }
    Ok(wrapper.into_iter().next().expect("one entry"))
}

fn decode_enum<T: DeserializeOwned>(kind: &str, properties: Value) -> Result<T, String> {
    let mut wrapper = Map::new();
    wrapper.insert(kind.to_string(), properties);
    serde_json::from_value(Value::Object(wrapper)).map_err(|error| error.to_string())
}

fn merge_json_object(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base_map), Value::Object(patch_map)) => {
            for (k, v) in patch_map {
                if let Some(existing) = base_map.get_mut(k) {
                    merge_json_object(existing, v);
                } else {
                    base_map.insert(k.clone(), v.clone());
                }
            }
        }
        (base_slot, patch_val) => {
            *base_slot = patch_val.clone();
        }
    }
}

/// Construct a default `EntityType` instance for partial-property creation.
/// Variants not listed here can still be created by supplying a full serde
/// payload matching `record_schema`.
fn default_entity_for_kind(kind: &str) -> Option<document::EntityType> {
    use document::entities as e;
    use document::EntityType as E;
    Some(match kind {
        "Point" => E::Point(e::Point::default()),
        "Line" => E::Line(e::Line::default()),
        "Circle" => E::Circle(e::Circle::default()),
        "Arc" => E::Arc(e::Arc::default()),
        "Ellipse" => E::Ellipse(Box::new(e::Ellipse::default())),
        "Spline" => E::Spline(Box::new(e::Spline::default())),
        "Helix" => E::Helix(Box::new(e::Helix::default())),
        "LwPolyline" => E::LwPolyline(e::LwPolyline::default()),
        "Polyline" => E::Polyline(e::Polyline::default()),
        "Polyline2D" => E::Polyline2D(Box::new(e::Polyline2D::default())),
        "Polyline3D" => E::Polyline3D(Box::new(e::Polyline3D::default())),
        "PolyfaceMesh" => E::PolyfaceMesh(Box::new(e::PolyfaceMesh::default())),
        "PolygonMesh" => E::PolygonMesh(e::polygon_mesh::PolygonMesh::default()),
        "Text" => E::Text(Box::new(e::Text::default())),
        "MText" => E::MText(Box::new(e::MText::default())),
        "Leader" => E::Leader(Box::new(e::Leader::default())),
        "MultiLeader" => E::MultiLeader(Box::new(e::MultiLeader::default())),
        "Tolerance" => E::Tolerance(Box::new(e::Tolerance::default())),
        "Insert" => E::Insert(Box::new(e::Insert::new(String::new(), document::types::Vector3::ZERO))),
        "Hatch" => E::Hatch(Box::new(e::Hatch::default())),
        "Solid" => E::Solid(Box::new(e::Solid::new(
            document::types::Vector3::ZERO,
            document::types::Vector3::ZERO,
            document::types::Vector3::ZERO,
            document::types::Vector3::ZERO,
        ))),
        "Face3D" => E::Face3D(Box::new(e::Face3D::new(
            document::types::Vector3::ZERO,
            document::types::Vector3::ZERO,
            document::types::Vector3::ZERO,
            document::types::Vector3::ZERO,
        ))),
        "Solid3D" => E::Solid3D(Box::new(e::Solid3D::default())),
        "Region" => E::Region(Box::new(e::Region::default())),
        "Body" => E::Body(Box::new(e::Body::default())),
        "Surface" => E::Surface(Box::new(e::Surface::default())),
        "Mesh" => E::Mesh(Box::new(e::Mesh::default())),
        "Ray" => E::Ray(e::Ray::default()),
        "XLine" => E::XLine(e::XLine::default()),
        "MLine" => E::MLine(Box::new(e::MLine::default())),
        "Viewport" => E::Viewport(Box::new(e::Viewport::default())),
        "RasterImage" => E::RasterImage(Box::new(e::RasterImage::default())),
        "Wipeout" => E::Wipeout(Box::new(e::Wipeout::default())),
        "Underlay" => E::Underlay(Box::new(e::Underlay::default())),
        "Shape" => E::Shape(Box::new(e::Shape::default())),
        "Table" => E::Table(Box::new(e::Table::default())),
        "AttributeDefinition" => E::AttributeDefinition(Box::new(e::AttributeDefinition::default())),
        "AttributeEntity" => E::AttributeEntity(Box::new(e::AttributeEntity::default())),
        "Light" => E::Light(Box::new(e::Light::default())),
        _ => return None,
    })
}

fn build_record_entity(
    spec: &Value,
    idx: usize,
    document: &document::Document,
) -> Result<document::EntityType, Value> {
    let Some(obj) = spec.as_object() else {
        return Err(failure(
            "invalid_record",
            format!("records[{idx}] must be a JSON object"),
        ));
    };

    let (kind, props_patch, updates_opt): (String, Option<&Value>, Option<&Value>) =
        if let Some(kind_str) = obj.get("type").and_then(Value::as_str) {
            if kind_str.trim().is_empty() {
                return Err(failure(
                    "invalid_record",
                    format!("records[{idx}].type must be a non-empty string"),
                ));
            }
            (
                kind_str.to_string(),
                obj.get("properties"),
                obj.get("updates"),
            )
        } else if obj.len() == 1 {
            let (k, v) = obj.iter().next().expect("single key");
            (k.clone(), Some(v), None)
        } else {
            return Err(failure(
                "invalid_record",
                format!(
                    "records[{idx}] must specify {{\"type\":\"<EntityType>\",\"properties\":{{...}}}} or a single-key serde EntityType object"
                ),
            ));
        };

    let mut entity: document::EntityType = if let Some(default_ent) = default_entity_for_kind(&kind)
    {
        let (_, mut base_props) = enum_parts(&default_ent).map_err(|e| {
            failure(
                "serialization_failed",
                format!("records[{idx}] ({kind}): {e}"),
            )
        })?;
        if let Some(patch) = props_patch {
            if !patch.is_object() {
                return Err(failure(
                    "invalid_record",
                    format!("records[{idx}].properties must be a JSON object"),
                ));
            }
            merge_json_object(&mut base_props, patch);
        }
        if let Some(updates_val) = updates_opt {
            if !updates_val.is_null() {
                let synth_req = json!({ "updates": updates_val });
                apply_updates(
                    &mut base_props,
                    &synth_req,
                    "entities",
                    Some(&kind),
                    Some(document),
                )
                .map_err(|e| failure("invalid_update", format!("records[{idx}] ({kind}): {e}")))?;
            }
        }
        decode_enum(&kind, base_props)
            .map_err(|e| failure("invalid_value", format!("records[{idx}] ({kind}): {e}")))?
    } else {
        let mut raw_props = props_patch
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()));
        if let Some(updates_val) = updates_opt {
            if !updates_val.is_null() {
                let synth_req = json!({ "updates": updates_val });
                apply_updates(
                    &mut raw_props,
                    &synth_req,
                    "entities",
                    Some(&kind),
                    Some(document),
                )
                .map_err(|e| failure("invalid_update", format!("records[{idx}] ({kind}): {e}")))?;
            }
        }
        decode_enum(&kind, raw_props)
            .map_err(|e| failure("invalid_value", format!("records[{idx}] ({kind}): {e}")))?
    };

    // Never allow callers to forge handles or owner handles; scene.add_entity assigns them.
    entity.common_mut().handle = document::Handle::NULL;
    entity.common_mut().owner_handle = document::Handle::NULL;
    Ok(entity)
}

/// A TABLE draws its saved picture block while `block_record_handle` is set;
/// the picture is rebuilt from the cells only when the handle is cleared. A
/// property edit that changes the cells, columns, merges or the style must
/// therefore drop the stale picture, the same as every other cell-edit path.
/// An edit that set `block_record_handle` itself keeps what it asked for.
fn drop_stale_table_picture(source: &document::EntityType, edited: &mut document::EntityType) {
    let (document::EntityType::Table(old), document::EntityType::Table(new)) = (source, edited)
    else {
        return;
    };
    if new.block_record_handle != old.block_record_handle {
        return;
    }
    if new.rows != old.rows
        || new.columns != old.columns
        || new.table_style_handle != old.table_style_handle
        || new.base_style != old.base_style
        || new.merged_ranges != old.merged_ranges
    {
        new.block_record_handle = None;
    }
}

fn handle_text(handle: document::Handle) -> String {
    format!("{:X}", handle.value())
}

fn without_hex_prefix(value: &str) -> &str {
    value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value)
}

fn record(
    collection: &str,
    kind: &str,
    handle: Option<document::Handle>,
    name: Option<&str>,
    mutable: bool,
    properties: Value,
) -> Value {
    let mut value = json!({
        "collection":collection,
        "type":kind,
        "mutable":mutable,
        "properties":properties,
    });
    let object = value.as_object_mut().expect("record object");
    if let Some(handle) = handle {
        object.insert("handle".into(), json!(handle_text(handle)));
    }
    if let Some(name) = name {
        object.insert("name".into(), json!(name));
    }
    value
}

fn entity_record(
    entity: &document::EntityType,
    reference_only: bool,
    disabled_plugins: &rustc_hash::FxHashSet<String>,
) -> Result<Value, String> {
    let (kind, properties) = enum_parts(entity)?;
    let mut value = record(
        "entities",
        &kind,
        Some(entity.common().handle),
        None,
        true,
        properties,
    );
    let object = value.as_object_mut().expect("record object");
    // `display_type` carries the plugin-declared class label
    // ("<Label> (<Native>)") while a live declaring plugin claims the
    // entity's XDATA class identity; without one it is byte-identical to the
    // native ui_name. The raw `type` and `record_type` fields stay native so
    // existing scripts and filters keep working.
    let native = crate::entities::names::ui_name(entity);
    object.insert(
        "display_type".into(),
        json!(crate::plugin::entity_labels::display_type_title(
            crate::plugin::entity_labels::custom_entity_class_label(disabled_plugins, entity),
            native.to_string(),
        )),
    );
    object.insert(
        "record_type".into(),
        json!(crate::entities::names::dxf_name(entity)),
    );
    // Scene-scoped designation (API v9): the set membership of this entity's
    // handle, resolved by the caller from the live scene.
    object.insert("reference_only".into(), json!(reference_only));
    Ok(value)
}

fn object_record(
    handle: document::Handle,
    object: &document::objects::ObjectType,
) -> Result<Value, String> {
    let (kind, properties) = enum_parts(object)?;
    Ok(record(
        "objects",
        &kind,
        Some(handle),
        None,
        true,
        properties,
    ))
}

/// The properties of one entity as its record serializes them (S03b read
/// helper for the bounded reads): the JSON the record schema's field paths
/// point into, without the record wrapper around them. Pure read.
pub(crate) fn entity_properties(entity: &document::EntityType) -> Result<Value, String> {
    Ok(enum_parts(entity)?.1)
}

/// The properties of one dictionary object, the same way
/// ([`object_record`] wraps them).
pub(crate) fn object_properties(object: &document::objects::ObjectType) -> Result<Value, String> {
    Ok(enum_parts(object)?.1)
}

fn table_records<T: Serialize + TableEntry>(
    collection: &str,
    kind: &str,
    table: &Table<T>,
) -> Result<Vec<Value>, String> {
    table
        .iter()
        .map(|entry| {
            Ok(record(
                collection,
                kind,
                Some(entry.handle()),
                Some(entry.name()),
                true,
                json_value(entry)?,
            ))
        })
        .collect()
}

/// XDATA application an evaluated dynamic reference's anonymous block record
/// carries, naming the definition it was evaluated from.
const REPRESENTATION_TAG: &str = "AcDbBlockRepBTag";

fn representation_definition(
    document: &document::Document,
    record: &document::tables::BlockRecord,
) -> Option<document::Handle> {
    document
        .object_xdata(record.handle)?
        .get_record(REPRESENTATION_TAG)?
        .values
        .iter()
        .find_map(|value| match value {
            document::xdata::XDataValue::Handle(handle)
                if !handle.is_null() && *handle != record.handle =>
            {
                Some(*handle)
            }
            _ => None,
        })
}

/// Project the block table. An evaluated dynamic reference points its INSERT
/// at an anonymous `*U` record, so the named definition's own list is empty:
/// report the inserts under the definition they display, and keep the
/// generated record from advertising them a second time.
fn block_record_records(document: &document::Document) -> Result<Vec<Value>, String> {
    let mut folded: rustc_hash::FxHashMap<document::Handle, Vec<document::Handle>> =
        Default::default();
    let mut generated = rustc_hash::FxHashSet::default();
    for record in document.block_records.iter() {
        if record.insert_handles.is_empty() {
            continue;
        }
        let Some(definition) = representation_definition(document, record) else {
            continue;
        };
        if document
            .block_records
            .iter()
            .all(|entry| entry.handle != definition)
        {
            continue;
        }
        generated.insert(record.handle);
        folded
            .entry(definition)
            .or_default()
            .extend_from_slice(&record.insert_handles);
    }

    document
        .block_records
        .iter()
        .map(|entry| {
            let mut properties = json_value(entry)?;
            if generated.contains(&entry.handle) {
                properties["insert_handles"] = json!([]);
            } else if let Some(extra) = folded.get(&entry.handle) {
                let mut handles = entry.insert_handles.clone();
                handles.extend_from_slice(extra);
                handles.sort_by_key(|handle| handle.value());
                handles.dedup();
                properties["insert_handles"] = json_value(&handles)?;
            }
            Ok(record(
                "block_records",
                "BlockRecord",
                Some(entry.handle()),
                Some(entry.name()),
                true,
                properties,
            ))
        })
        .collect()
}

fn map_records<T: Serialize>(
    collection: &str,
    kind: &str,
    values: &std::collections::HashMap<document::Handle, T>,
) -> Result<Vec<Value>, String> {
    let mut entries: Vec<_> = values.iter().collect();
    entries.sort_by_key(|(handle, _)| handle.value());
    entries
        .into_iter()
        .map(|(handle, value)| {
            Ok(record(
                collection,
                kind,
                Some(*handle),
                None,
                false,
                json_value(value)?,
            ))
        })
        .collect()
}

fn collection_records(
    scene: &crate::scene::Scene,
    collection: &str,
    disabled_plugins: &rustc_hash::FxHashSet<String>,
) -> Result<Vec<Value>, String> {
    let document = &scene.session.document;
    match collection {
        "entities" => document
            .entities()
            .map(|entity| {
                let mut value = entity_record(
                    entity,
                    scene.session.is_reference_only(entity.common().handle),
                    disabled_plugins,
                )?;
                value.as_object_mut().expect("record object").insert(
                    "constraints".into(),
                    super::automation::constraint_records_json(scene, entity.common().handle),
                );
                Ok(value)
            })
            .collect(),
        "objects" => {
            let mut objects: Vec<_> = document.objects.iter().collect();
            objects.sort_by_key(|(handle, _)| handle.value());
            objects
                .into_iter()
                .map(|(handle, object)| object_record(*handle, object))
                .collect()
        }
        "layers" => table_records("layers", "Layer", &document.layers),
        "line_types" => table_records("line_types", "LineType", &document.line_types),
        "text_styles" => table_records("text_styles", "TextStyle", &document.text_styles),
        "block_records" => block_record_records(document),
        "dim_styles" => table_records("dim_styles", "DimStyle", &document.dim_styles),
        "app_ids" => table_records("app_ids", "AppId", &document.app_ids),
        "views" => table_records("views", "View", &document.views),
        "vports" => table_records("vports", "VPort", &document.vports),
        "ucss" => table_records("ucss", "Ucs", &document.ucss),
        "vx_table" => table_records("vx_table", "VxTableRecord", &document.vx_table),
        "header" => Ok(vec![record(
            "header",
            "HeaderVariables",
            None,
            Some("header"),
            true,
            json_value(&document.header)?,
        )]),
        "summary_info" => Ok(vec![record(
            "summary_info",
            "SummaryInfo",
            None,
            Some("summary_info"),
            true,
            json_value(&document.summary_info)?,
        )]),
        "classes" => document
            .classes
            .iter()
            .map(|value| {
                Ok(record(
                    "classes",
                    "Class",
                    None,
                    Some(&value.dxf_name),
                    false,
                    json_value(value)?,
                ))
            })
            .collect(),
        "block_visibility" => map_records(
            "block_visibility",
            "BlockVisibilityParameter",
            &document.block_visibility_params,
        ),
        "context_scales" => map_records("context_scales", "Handle", &document.context_scales),
        "block_representations" => map_records(
            "block_representations",
            "Handle",
            &document.block_representations,
        ),
        "fields" => map_records("fields", "Field", &document.fields),
        "dgn_line_style_definitions" => map_records(
            "dgn_line_style_definitions",
            "LineStyleDefinition",
            &document.dgn_ls_definitions,
        ),
        "dgn_line_style_components" => map_records(
            "dgn_line_style_components",
            "LineStyleComponent",
            &document.dgn_ls_components,
        ),
        "vx_control_entries" => Ok(document
            .vx_control_entries
            .iter()
            .map(|handle| {
                record(
                    "vx_control_entries",
                    "Handle",
                    Some(*handle),
                    None,
                    false,
                    json!({}),
                )
            })
            .collect()),
        "section_view_style" => Ok(document
            .section_view_style
            .as_ref()
            .map(|value| {
                record(
                    "section_view_style",
                    "SectionViewStyle",
                    None,
                    Some("section_view_style"),
                    false,
                    json_value(value).unwrap_or(Value::Null),
                )
            })
            .into_iter()
            .collect()),
        "view_rep_references" => map_records(
            "view_rep_references",
            "HandleReferences",
            &document.view_rep_refs,
        ),
        "section_view_representations" => Ok(document
            .section_view_reps
            .iter()
            .map(|handle| {
                record(
                    "section_view_representations",
                    "Handle",
                    Some(*handle),
                    None,
                    false,
                    json!({}),
                )
            })
            .collect()),
        "notifications" => Ok(vec![record(
            "notifications",
            "Notifications",
            None,
            Some("notifications"),
            false,
            json_value(&document.notifications)?,
        )]),
        "preview" => Ok(document
            .preview
            .as_ref()
            .map(|value| {
                record(
                    "preview",
                    "Preview",
                    None,
                    Some("preview"),
                    false,
                    json_value(value).unwrap_or(Value::Null),
                )
            })
            .into_iter()
            .collect()),
        "document" => Ok(vec![record(
            "document",
            "Document",
            None,
            Some("document"),
            false,
            json!({
                "version":document.version,
                "maintenance_version":document.maintenance_version,
                "source_path":document.source_path,
                "source_version":document.dwg_source_version,
            }),
        )]),
        _ => Err(format!("unknown record collection: {collection}")),
    }
}

fn collection_count(document: &document::Document, collection: &str) -> usize {
    match collection {
        "entities" => document.entities().count(),
        "objects" => document.objects.len(),
        "layers" => document.layers.len(),
        "line_types" => document.line_types.len(),
        "text_styles" => document.text_styles.len(),
        "block_records" => document.block_records.len(),
        "dim_styles" => document.dim_styles.len(),
        "app_ids" => document.app_ids.len(),
        "views" => document.views.len(),
        "vports" => document.vports.len(),
        "ucss" => document.ucss.len(),
        "vx_table" => document.vx_table.len(),
        "classes" => document.classes.len(),
        "block_visibility" => document.block_visibility_params.len(),
        "context_scales" => document.context_scales.len(),
        "block_representations" => document.block_representations.len(),
        "fields" => document.fields.len(),
        "dgn_line_style_definitions" => document.dgn_ls_definitions.len(),
        "dgn_line_style_components" => document.dgn_ls_components.len(),
        "vx_control_entries" => document.vx_control_entries.len(),
        "section_view_style" => usize::from(document.section_view_style.is_some()),
        "view_rep_references" => document.view_rep_refs.len(),
        "section_view_representations" => document.section_view_reps.len(),
        "preview" => usize::from(document.preview.is_some()),
        _ => 1,
    }
}

pub(crate) fn compare(
    actual: Option<&Value>,
    operator: &str,
    expected: Option<&Value>,
) -> Result<bool, String> {
    let exists = actual.is_some();
    if operator == "exists" {
        return Ok(exists);
    }
    if operator == "not_exists" {
        return Ok(!exists);
    }
    let Some(actual) = actual else {
        return Ok(false);
    };
    let expected = expected.ok_or_else(|| format!("filter operator {operator} requires value"))?;
    Ok(match operator {
        "eq" => actual == expected,
        "ne" => actual != expected,
        "lt" | "lte" | "gt" | "gte" => {
            let left = actual
                .as_f64()
                .ok_or_else(|| format!("filter operator {operator} requires numeric values"))?;
            let right = expected
                .as_f64()
                .ok_or_else(|| format!("filter operator {operator} requires numeric values"))?;
            match operator {
                "lt" => left < right,
                "lte" => left <= right,
                "gt" => left > right,
                _ => left >= right,
            }
        }
        "contains" => match (actual, expected) {
            (Value::String(left), Value::String(right)) => left.contains(right),
            (Value::Array(values), expected) => values.contains(expected),
            _ => return Err("contains requires a string/string or array/value pair".into()),
        },
        "starts_with" => actual
            .as_str()
            .zip(expected.as_str())
            .is_some_and(|(left, right)| left.starts_with(right)),
        "ends_with" => actual
            .as_str()
            .zip(expected.as_str())
            .is_some_and(|(left, right)| left.ends_with(right)),
        "in" => expected
            .as_array()
            .is_some_and(|values| values.contains(actual)),
        _ => return Err(format!("unknown filter operator: {operator}")),
    })
}

fn matches_filters(record: &Value, request: &Value) -> Result<bool, String> {
    if request["handle"].as_str().is_some_and(|requested| {
        !record["handle"]
            .as_str()
            .is_some_and(|actual| actual.eq_ignore_ascii_case(without_hex_prefix(requested)))
    }) {
        return Ok(false);
    }
    if let Some(handles) = request["handles"].as_array() {
        let Some(actual) = record["handle"].as_str() else {
            return Ok(false);
        };
        if !handles
            .iter()
            .filter_map(Value::as_str)
            .any(|requested| actual.eq_ignore_ascii_case(without_hex_prefix(requested)))
        {
            return Ok(false);
        }
    }
    if request["type"].as_str().is_some_and(|requested| {
        !["type", "display_type", "record_type"].iter().any(|key| {
            record[*key]
                .as_str()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(requested))
        })
    }) {
        return Ok(false);
    }
    if request["name"].as_str().is_some_and(|requested| {
        !record["name"]
            .as_str()
            .is_some_and(|actual| actual.eq_ignore_ascii_case(requested))
    }) {
        return Ok(false);
    }
    if let Some(filters) = request["where"].as_array() {
        for filter in filters {
            let path = filter["path"]
                .as_str()
                .ok_or_else(|| "each filter requires a JSON Pointer path".to_string())?;
            if !path.is_empty() && !path.starts_with('/') {
                return Err(format!("invalid JSON Pointer: {path}"));
            }
            let actual = if path.is_empty() {
                Some(&record["properties"])
            } else {
                record["properties"].pointer(path)
            };
            let operator = filter["op"].as_str().unwrap_or("eq");
            if !compare(actual, operator, filter.get("value"))? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// `absent` gets the paths this record does not have.
fn project_paths(
    mut record: Value,
    paths: Option<&Vec<Value>>,
    absent: &mut Vec<String>,
) -> Result<Value, String> {
    let Some(paths) = paths else {
        return Ok(record);
    };
    let mut projected = Map::new();
    for path in paths {
        let path = path
            .as_str()
            .ok_or_else(|| "paths must contain JSON Pointer strings".to_string())?;
        if !path.is_empty() && !path.starts_with('/') {
            return Err(format!("invalid JSON Pointer: {path}"));
        }
        let value = if path.is_empty() {
            Some(&record["properties"])
        } else {
            record["properties"].pointer(path)
        };
        if value.is_none() {
            absent.push(path.to_string());
        }
        projected.insert(path.to_string(), value.cloned().unwrap_or(Value::Null));
    }
    let object = record.as_object_mut().expect("record object");
    object.remove("properties");
    object.insert("values".into(), Value::Object(projected));
    Ok(record)
}

fn resolved_type_name(requested: &str) -> Option<String> {
    let types = registry_types();
    types
        .get_key_value(requested)
        .or_else(|| {
            types
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(requested))
        })
        .map(|(name, _)| name.clone())
}

fn collect_type_references(value: &Value, pending: &mut VecDeque<String>) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                if key == "type_id" {
                    if let Some(type_id) = value.as_str() {
                        for token in type_id.split(|character: char| {
                            !character.is_ascii_alphanumeric() && character != '_'
                        }) {
                            if registry_types().contains_key(token) {
                                pending.push_back(token.to_string());
                            }
                        }
                    }
                }
                collect_type_references(value, pending);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_type_references(value, pending);
            }
        }
        _ => {}
    }
}

fn referenced_definitions(root: &str) -> Map<String, Value> {
    let mut definitions = Map::new();
    let mut pending = VecDeque::from([root.to_string()]);
    while let Some(name) = pending.pop_front() {
        if definitions.contains_key(&name) {
            continue;
        }
        let Some(info) = registry_types().get(&name) else {
            continue;
        };
        collect_type_references(info, &mut pending);
        definitions.insert(name, info.clone());
    }
    definitions
}

fn json_pointer_name(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

fn field_unit(name: &str, type_id: &str) -> Option<&'static str> {
    let numeric = matches!(
        type_id,
        "f32"
            | "f64"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "Vector2"
            | "Vector3"
    );
    if !numeric {
        return None;
    }
    let name = name.to_ascii_lowercase();
    if name.contains("angle") || name == "rotation" || name.contains("twist") {
        return Some("radians");
    }
    if name.contains("scale") || name.contains("ratio") || name.contains("factor") {
        return Some("unitless");
    }
    if [
        "point",
        "position",
        "origin",
        "center",
        "location",
        "elevation",
        "height",
        "width",
        "length",
        "radius",
        "diameter",
        "offset",
        "thickness",
        "distance",
        "size",
        "spacing",
    ]
    .iter()
    .any(|part| name.contains(part))
    {
        return Some("drawing_units");
    }
    None
}

fn type_constraints(type_id: &str) -> Option<Value> {
    let integer_bounds = match type_id {
        "i8" => Some(json!({"minimum":i8::MIN,"maximum":i8::MAX})),
        "i16" => Some(json!({"minimum":i16::MIN,"maximum":i16::MAX})),
        "i32" => Some(json!({"minimum":i32::MIN,"maximum":i32::MAX})),
        "i64" => Some(json!({"minimum":i64::MIN,"maximum":i64::MAX})),
        "u8" => Some(json!({"minimum":0,"maximum":u8::MAX})),
        "u16" => Some(json!({"minimum":0,"maximum":u16::MAX})),
        "u32" => Some(json!({"minimum":0,"maximum":u32::MAX})),
        "u64" | "Handle" => Some(json!({"minimum":0,"maximum":u64::MAX})),
        _ => None,
    };
    if integer_bounds.is_some() {
        return integer_bounds;
    }
    let info = registry_types().get(type_id)?;
    if info["kind"] != "Enum" {
        return None;
    }
    Some(json!({
        "allowed_variants":info["variants"].as_array().into_iter().flatten()
            .filter_map(|variant|variant["name"].as_str()).collect::<Vec<_>>()
    }))
}

fn append_schema_fields(
    owner_type: &str,
    type_fields: &[Value],
    prefix: &str,
    collection: Option<&str>,
    depth: usize,
    stack: &mut Vec<String>,
    fields: &mut Vec<Value>,
) {
    for field in type_fields {
        let Some(name) = field["name"].as_str() else {
            continue;
        };
        let type_id = field["type_id"].as_str().unwrap_or("Value");
        let path = format!("{prefix}/{}", json_pointer_name(name));
        let sequence = field["is_sequence"].as_bool().unwrap_or(false);
        let writable = collection.is_some_and(collection_is_mutable)
            && collection.is_none_or(|collection| !path_changes_identity(collection, &path));
        let mut description = json!({
            "path":path,
            "name":name,
            "description":format!("{} property on {owner_type}", name.replace('_', " ")),
            "type":type_id,
            "optional":field["optional"].as_bool().unwrap_or(false),
            "sequence":sequence,
            "writable":writable,
        });
        let object = description.as_object_mut().expect("field description");
        if sequence {
            object.insert(
                "item_path_template".into(),
                json!(format!("{path}/{{index}}")),
            );
        }
        if let Some(unit) = field_unit(name, type_id) {
            object.insert("unit".into(), json!(unit));
        }
        if let Some(constraints) = type_constraints(type_id) {
            object.insert("constraints".into(), constraints);
        }
        if type_id == "Color" {
            object.insert(
                "value_examples".into(),
                json!([3, {"rgb":[255, 128, 0]}, {"Index":3}, "ByLayer", "ByBlock"]),
            );
        }
        fields.push(description);

        let nested_prefix = if sequence {
            format!("{path}/{{index}}")
        } else {
            path
        };
        if registry_types().contains_key(type_id) {
            append_field_descriptions(
                type_id,
                &nested_prefix,
                collection,
                depth + 1,
                stack,
                fields,
            );
        }
    }
}

/// The field walk the record schema serves: every field of `type_name` at
/// `prefix`, with unit, constraints and the writable marking of `collection`
/// (a mutable collection marks a field writable unless its path changes an
/// identity path; with no collection, every field is reported as not
/// writable). `pub(crate)` for the kind registry (`plugin::kinds`), which
/// builds a kind's generic record catalog from the same walk; the behaviour
/// is the record schema's own.
pub(crate) fn append_field_descriptions(
    type_name: &str,
    prefix: &str,
    collection: Option<&str>,
    depth: usize,
    stack: &mut Vec<String>,
    fields: &mut Vec<Value>,
) {
    if depth > 12 || stack.iter().any(|name| name == type_name) {
        return;
    }
    let Some(info) = registry_types().get(type_name) else {
        return;
    };
    stack.push(type_name.to_string());
    match info["kind"].as_str() {
        Some("Struct") => append_schema_fields(
            type_name,
            info["fields"].as_array().map(Vec::as_slice).unwrap_or(&[]),
            prefix,
            collection,
            depth,
            stack,
            fields,
        ),
        Some("Enum") => append_enum_descriptions(
            type_name,
            info["variants"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]),
            prefix,
            collection,
            depth,
            stack,
            fields,
        ),
        _ => {}
    }
    stack.pop();
}

fn append_enum_descriptions(
    enum_type: &str,
    variants: &[Value],
    prefix: &str,
    collection: Option<&str>,
    depth: usize,
    stack: &mut Vec<String>,
    fields: &mut Vec<Value>,
) {
    for variant in variants {
        let Some(variant_name) = variant["name"].as_str() else {
            continue;
        };
        let Some(variant_fields) = variant["fields"]
            .as_array()
            .filter(|fields| !fields.is_empty())
        else {
            continue;
        };
        let path = format!("{prefix}/{}", json_pointer_name(variant_name));
        let newtype = (variant_fields.len() == 1 && variant_fields[0]["name"] == "0")
            .then(|| &variant_fields[0]);
        let type_id = newtype
            .and_then(|field| field["type_id"].as_str())
            .unwrap_or("struct_variant");
        let sequence = newtype
            .and_then(|field| field["is_sequence"].as_bool())
            .unwrap_or(false);
        let writable = collection.is_some_and(collection_is_mutable)
            && collection.is_none_or(|collection| !path_changes_identity(collection, &path));
        let mut description = json!({
            "path":path,
            "name":variant_name,
            "description":format!("{variant_name} variant on {enum_type}"),
            "type":type_id,
            "enum":enum_type,
            "variant":variant_name,
            "optional":false,
            "sequence":sequence,
            "writable":writable,
        });
        if sequence {
            description
                .as_object_mut()
                .expect("variant description")
                .insert(
                    "item_path_template".into(),
                    json!(format!("{path}/{{index}}")),
                );
        }
        if let Some(unit) = field_unit(variant_name, type_id) {
            description
                .as_object_mut()
                .expect("variant description")
                .insert("unit".into(), json!(unit));
        }
        if let Some(constraints) = type_constraints(type_id) {
            description
                .as_object_mut()
                .expect("variant description")
                .insert("constraints".into(), constraints);
        }
        fields.push(description);

        if newtype.is_some() {
            if registry_types().contains_key(type_id) {
                let nested_prefix = if sequence {
                    format!("{path}/{{index}}")
                } else {
                    path
                };
                append_field_descriptions(
                    type_id,
                    &nested_prefix,
                    collection,
                    depth + 1,
                    stack,
                    fields,
                );
            }
        } else {
            append_schema_fields(
                variant_name,
                variant_fields,
                &path,
                collection,
                depth + 1,
                stack,
                fields,
            );
        }
    }
}

fn append_variant_field_descriptions(
    enum_type: &str,
    variant_name: &str,
    collection: Option<&str>,
    fields: &mut Vec<Value>,
) {
    let Some(variant_fields) = registry_types()
        .get(enum_type)
        .and_then(|info| info["variants"].as_array())
        .and_then(|variants| {
            variants.iter().find(|variant| {
                variant["name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(variant_name))
            })
        })
        .and_then(|variant| variant["fields"].as_array())
    else {
        return;
    };
    let mut stack = vec![enum_type.to_string()];
    append_schema_fields(
        variant_name,
        variant_fields,
        "",
        collection,
        0,
        &mut stack,
        fields,
    );
}

fn runtime_value_schema(value: &Value, collection: &str, path: &str) -> Value {
    let mut schema = match value {
        Value::Null => json!({"type":"null"}),
        Value::Bool(value) => json!({"type":"boolean","example":value}),
        Value::Number(value) if value.is_i64() || value.is_u64() => {
            json!({"type":"integer","example":value})
        }
        Value::Number(value) => json!({"type":"number","example":value}),
        Value::String(value) => {
            let example: String = value.chars().take(160).collect();
            json!({"type":"string","example":example})
        }
        Value::Array(values) => {
            let item = values
                .first()
                .map(|value| runtime_value_schema(value, collection, &format!("{path}/0")))
                .unwrap_or_else(|| json!({}));
            json!({"type":"array","items":item})
        }
        Value::Object(values) => {
            let properties = values
                .iter()
                .map(|(name, value)| {
                    let child_path = format!("{path}/{}", json_pointer_name(name));
                    (
                        name.clone(),
                        runtime_value_schema(value, collection, &child_path),
                    )
                })
                .collect::<Map<_, _>>();
            json!({
                "type":"object",
                "properties":properties,
                "required":values.keys().collect::<Vec<_>>(),
                "additionalProperties":false,
            })
        }
    };
    if !path.is_empty() {
        let object = schema.as_object_mut().expect("runtime schema");
        object.insert(
            "readOnly".into(),
            json!(!collection_is_mutable(collection) || path_changes_identity(collection, path)),
        );
        let name = path.rsplit('/').next().unwrap_or("");
        let scalar_type = if value.is_number() { "f64" } else { "Value" };
        if let Some(unit) = field_unit(name, scalar_type) {
            object.insert("x-unit".into(), json!(unit));
        }
    }
    schema
}

fn editing_description(collection: Option<&str>) -> Value {
    let mutable = collection.is_some_and(collection_is_mutable);
    json!({
        "read_operation":"records",
        "write_operation":mutable.then_some("set_properties"),
        "selector":match collection {
            Some("entities" | "objects") => "handle",
            Some("header" | "summary_info") => "singleton",
            Some(_) if mutable => "handle or name",
            Some(_) => "read-only derived record",
            None => "collection plus handle or name",
        },
        "path":"RFC 6901 JSON Pointer relative to record.properties",
        "sequence_path":"Replace {index} in item_path_template with a current zero-based array index",
        "identity_paths":collection.map(identity_paths).unwrap_or(&[]),
        "atomic":true,
        "compare_and_set":"Add expected to an update to reject stale field values",
        "validation":["document revision","request id","JSON type","enum variant","integer bounds","record identity","layer lock"],
    })
}

fn collection_record_types(collection: &str) -> Vec<Value> {
    let root = collection_root_type(collection).unwrap_or("Value");
    if matches!(collection, "entities" | "objects") {
        return registry_types()[root]["variants"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|variant| {
                let fields = variant["fields"].as_array();
                let schema_type = fields
                    .filter(|fields| fields.len() == 1 && fields[0]["name"] == "0")
                    .and_then(|fields| fields[0]["type_id"].as_str())
                    .unwrap_or(root);
                json!({"type":variant["name"],"schema_type":schema_type})
            })
            .collect();
    }
    vec![json!({
        "type":collection_record_name(collection).unwrap_or(root),
        "schema_type":root,
    })]
}

fn requested_handle(request: &Value) -> Result<document::Handle, String> {
    request["handle"]
        .as_str()
        .and_then(|value| u64::from_str_radix(without_hex_prefix(value), 16).ok())
        .map(document::Handle::new)
        .ok_or_else(|| "set_properties requires a hexadecimal handle".to_string())
}

/// The registry type at `path` inside a record of `collection`; `kind` is the
/// variant an entity or object record serializes as. Follows struct fields,
/// sequence indices and newtype variants; `None` once the path leaves what
/// the registry describes.
fn type_at_path(collection: &str, kind: Option<&str>, path: &str) -> Option<String> {
    let step = |type_name: &str, segment: &str| -> Option<(String, bool)> {
        let info = registry_types().get(type_name)?;
        let field = match info["kind"].as_str()? {
            "Struct" => info["fields"]
                .as_array()?
                .iter()
                .find(|field| field["name"] == segment)?,
            "Enum" => {
                let variant = info["variants"]
                    .as_array()?
                    .iter()
                    .find(|variant| variant["name"] == segment)?;
                let fields = variant["fields"].as_array()?;
                (fields.len() == 1 && fields[0]["name"] == "0").then(|| &fields[0])?
            }
            _ => return None,
        };
        Some((
            field["type_id"].as_str()?.to_string(),
            field["is_sequence"].as_bool().unwrap_or(false),
        ))
    };
    let mut current = collection_root_type(collection)?.to_string();
    if let Some(kind) = kind {
        current = step(&current, kind)?.0;
    }
    let mut segments = path
        .split('/')
        .skip(1)
        .map(|segment| segment.replace("~1", "/").replace("~0", "~"));
    while let Some(segment) = segments.next() {
        let (next, sequence) = step(&current, &segment)?;
        current = next;
        if sequence {
            if let Some(index) = segments.next() {
                index.parse::<usize>().ok()?;
            }
        }
    }
    Some(current)
}

/// A colour written the way `entities_create` and `property` take it, an
/// index number (0 ByBlock, 1-255, 256 ByLayer, 257 None) or
/// `{"rgb":[r,g,b]}`, in its serialized form. The serialized forms
/// (`{"Index":3}`, `"ByLayer"`) pass through unchanged.
fn color_update_value(path: &str, value: Value) -> Result<Value, String> {
    let color = if let Some(index) = value.as_i64() {
        if !(0..=257).contains(&index) {
            return Err(format!(
                "{path}: a colour index is 0 (ByBlock) through 256 (ByLayer), or 257 (None)"
            ));
        }
        document::types::Color::from_index(index as i16)
    } else if let Some(rgb) = value.as_object().and_then(|object| object.get("rgb")) {
        let components = rgb
            .as_array()
            .filter(|components| components.len() == 3)
            .and_then(|components| {
                components
                    .iter()
                    .map(|component| component.as_u64().and_then(|c| u8::try_from(c).ok()))
                    .collect::<Option<Vec<u8>>>()
            })
            .ok_or_else(|| format!("{path}: rgb takes three components 0 through 255"))?;
        document::types::Color::from_rgb(components[0], components[1], components[2])
    } else {
        return Ok(value);
    };
    json_value(&color)
}

fn frozen_layers_update_value(
    path: &str,
    value: Value,
    document: Option<&document::Document>,
) -> Result<Value, String> {
    let arr = value
        .as_array()
        .ok_or_else(|| format!("{path}: frozen_layers must be an array"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(n) = item.as_u64() {
            out.push(Value::from(n));
        } else if let Some(s) = item.as_str() {
            let trimmed = s.trim();
            if let Some(layer) = document.and_then(|doc| {
                doc.layers.get(trimmed).or_else(|| {
                    doc.layers
                        .iter()
                        .find(|l| l.name.eq_ignore_ascii_case(trimmed))
                })
            }) {
                out.push(Value::from(layer.handle.value()));
            } else if let Ok(hex) = u64::from_str_radix(trimmed.trim_start_matches("0x"), 16) {
                out.push(Value::from(hex));
            } else {
                return Err(format!(
                    "{path}: unknown layer name or hex handle '{trimmed}'"
                ));
            }
        } else {
            return Err(format!(
                "{path}: frozen_layers items must be layer names, hex handle strings, or integer handles"
            ));
        }
    }
    Ok(Value::Array(out))
}

fn apply_updates(
    properties: &mut Value,
    request: &Value,
    collection: &str,
    kind: Option<&str>,
    document: Option<&document::Document>,
) -> Result<Vec<String>, String> {
    let updates = request["updates"]
        .as_array()
        .ok_or_else(|| "set_properties requires a non-empty updates array".to_string())?;
    if updates.is_empty() {
        return Err("set_properties requires a non-empty updates array".into());
    }
    let mut original_identity = Vec::new();
    collect_identity_values(properties, collection, "", &mut original_identity);
    let mut paths = Vec::with_capacity(updates.len());
    for update in updates {
        let raw_path = update["path"]
            .as_str()
            .ok_or_else(|| "each update requires a JSON Pointer path".to_string())?;
        if raw_path.is_empty() || !raw_path.starts_with('/') {
            return Err("updates require a non-empty JSON Pointer path".into());
        }
        // Alias `/position` -> `/insertion_point` on MText/Text/Insert when
        // `/position` does not exist on the serde struct.
        let resolved_path: std::borrow::Cow<'_, str> = if collection == "entities"
            && matches!(kind, Some("MText" | "Text" | "Insert"))
            && (raw_path == "/position" || raw_path.starts_with("/position/"))
            && properties.pointer(raw_path).is_none()
        {
            std::borrow::Cow::Owned(raw_path.replacen("/position", "/insertion_point", 1))
        } else {
            std::borrow::Cow::Borrowed(raw_path)
        };
        let path = resolved_path.as_ref();
        if path_changes_identity(collection, path) {
            return Err(format!("{path} is read-only identity data"));
        }
        let mut value = update
            .get("value")
            .ok_or_else(|| format!("update {path} requires value"))?
            .clone();
        if type_at_path(collection, kind, path).as_deref() == Some("Color") {
            value = color_update_value(path, value)?;
        } else if collection == "entities" && kind == Some("Viewport") && path == "/frozen_layers" {
            value = frozen_layers_update_value(path, value, document)?;
        }
        let target = properties
            .pointer_mut(path)
            .ok_or_else(|| format!("property does not exist: {path}"))?;
        if let Some(expected) = update.get("expected") {
            if !json_values_match(target, expected) {
                return Err(format!("property changed before update: {path}"));
            }
        }
        *target = value;
        paths.push(path.to_string());
    }
    let mut edited_identity = Vec::new();
    collect_identity_values(properties, collection, "", &mut edited_identity);
    if edited_identity != original_identity {
        return Err("record identity is read-only".into());
    }
    Ok(paths)
}

/// Structural equality in which numbers compare by value. serde_json keeps
/// `10` and `10.0` as different `Number`s, and a JavaScript client cannot send
/// `10.0` at all (`JSON.stringify(10.0) === "10"`), so a stored whole-number
/// float would otherwise never match its `expected` value.
fn json_values_match(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) if a.is_f64() || b.is_f64() => numbers_match(a, b),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| json_values_match(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| json_values_match(a, b)))
        }
        _ => actual == expected,
    }
}

/// `10.0` matches `10`, but an integer past f64 precision never matches a
/// float it merely rounds onto: a mixed pair is equal only when the float is
/// whole and converts back to exactly that integer.
fn numbers_match(a: &serde_json::Number, b: &serde_json::Number) -> bool {
    let (int, float) = match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) if a.is_f64() && b.is_f64() => return x == y,
        (_, Some(y)) if b.is_f64() => (a, y),
        (Some(x), _) => (b, x),
        _ => return false,
    };
    if !float.is_finite() || float.fract() != 0.0 {
        return false;
    }
    if let Some(i) = int.as_i64() {
        i as f64 == float && float as i64 == i
    } else if let Some(u) = int.as_u64() {
        u as f64 == float && float as u64 == u
    } else {
        false
    }
}

fn patched_table_entry<T>(
    table: &Table<T>,
    request: &Value,
    collection: &str,
) -> Result<(T, T, Vec<String>), String>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + TableEntry,
{
    let requested = request["handle"].as_str().and_then(|value| {
        u64::from_str_radix(without_hex_prefix(value), 16)
            .ok()
            .map(document::Handle::new)
    });
    let name = request["name"].as_str();
    let source = table
        .iter()
        .find(|entry| {
            requested.is_some_and(|handle| entry.handle() == handle)
                || name.is_some_and(|name| entry.name().eq_ignore_ascii_case(name))
        })
        .cloned()
        .ok_or_else(|| format!("record does not exist in {collection}"))?;
    let mut properties = json_value(&source)?;
    let paths = apply_updates(&mut properties, request, collection, None, None)?;
    let edited: T = serde_json::from_value(properties).map_err(|error| error.to_string())?;
    if edited.handle() != source.handle() || edited.name() != source.name() {
        return Err("record identity is read-only".into());
    }
    Ok((source, edited, paths))
}

fn replace_table_entry<T: TableEntry>(table: &mut Table<T>, handle: document::Handle, edited: T) {
    let target = table
        .iter_mut()
        .find(|entry| entry.handle() == handle)
        .expect("validated table entry");
    *target = edited;
}

impl OpenCADStudio {
    pub(super) fn record_capabilities(&self) -> Value {
        let document = &self.tabs[self.active_tab].scene.session.document;
        json!({
            "ok":true,
            "api":"ocs-cad-automation",
            "version":1,
            "concurrency":{"document_id":true,"revision":true,"request_id":true},
            "transactions":{"undo":true,"redo":true,"atomic_property_updates":true,"batch":true,"atomic_batches":true,"held_transactions":true,"checkpoints":true},
            "geometry":{"query":true,"kernel_measurements":true,"spatial_filters":true,"interactive_commands":true},
            "operations":{
                "batch":true,
                "block_define":true,
                "block_delete":true,
                "command":true,
                "embed_image":true,
                "dgn_import":true,
                "clip":true,
                "close":true,
                "entities_copy_to":true,
                "entities_create":true,
                "entities_set":true,
                "records_create":true,
                "script_run":true,
                "xrefs":true,
                "xref_reload":true,
                "xref_unload":true,
                "xref_detach":true,
                "xref_bind":true,
                "xref_set_path":true,
                "xref_set_type":true,
                "entities_delete":true,
                "entities_transform":true,
                "file_identity":true,
                "group_create":true,
                "node_graph":true,
                "layout_create":true,
                "layout_rename":true,
                "layout_activate":true,
                "layout_delete":true,
                "layouts":true,
                "page_setup_get":true,
                "page_setup_set":true,
                "selection_set_load":true,
                "selection_set_save":true,
                "sysvar":true,
                "plot":true,
                "plugins":true,
                "plugin_call":!cfg!(target_arch = "wasm32"),
                "view_focus":true,
                "wblock":true,
                "xdata_get":true,
                "xdata_set":true,
            },
            "records":{
                "read":"records",
                "create":"records_create",
                "write":"set_properties",
                "describe":"record_schema",
                "path":"RFC 6901 JSON Pointer relative to properties",
                "filters":["eq","ne","lt","lte","gt","gte","contains","starts_with","ends_with","in","exists","not_exists"],
                "collections":COLLECTIONS.iter().map(|(name, mutable)|json!({
                    "name":name,
                    "mutable":mutable,
                    "root_type":collection_root_type(name),
                    "count":collection_count(document, name),
                })).collect::<Vec<_>>()
            },
            "editor":{"selection":true,"properties":true,"commands":true,"files":true,"capture":true,"events":true}
        })
    }

    pub(super) fn record_schema(&self, request: &Value) -> Value {
        let collection = request["collection"].as_str();
        if collection.is_some_and(|name| collection_root_type(name).is_none()) {
            return failure(
                "unknown_collection",
                format!("unknown record collection: {}", collection.unwrap()),
            );
        }
        let collections = COLLECTIONS
            .iter()
            .map(|(name, mutable)| {
                json!({
                    "name":name,
                    "mutable":mutable,
                    "root_type":collection_root_type(name),
                    "identity_paths":identity_paths(name),
                })
            })
            .collect::<Vec<_>>();

        let Some(requested_type) = request["type"].as_str() else {
            let mut record_types = if let Some(collection) = collection {
                collection_record_types(collection)
            } else {
                registry_types()
                    .iter()
                    .map(|(name, info)| json!({"type":name,"schema_type":name,"kind":info["kind"]}))
                    .collect()
            };
            if let Some(search) = request["search"].as_str().filter(|value| !value.is_empty()) {
                let search = search.to_ascii_lowercase();
                record_types.retain(|entry| {
                    entry["type"]
                        .as_str()
                        .is_some_and(|name| name.to_ascii_lowercase().contains(&search))
                });
            }
            let count = record_types.len();
            let offset = request["offset"].as_u64().unwrap_or(0) as usize;
            let limit = request["limit"].as_u64().unwrap_or(1000).min(10_000) as usize;
            let record_types = record_types
                .into_iter()
                .skip(offset)
                .take(limit)
                .collect::<Vec<_>>();
            return json!({
                "ok":true,
                "schema_version":1,
                "collection":collection,
                "root_type":collection.and_then(collection_root_type),
                "collections":collections,
                "count":count,
                "returned":record_types.len(),
                "next_offset":(offset + record_types.len() < count).then_some(offset + record_types.len()),
                "record_types":record_types,
                "editing":editing_description(collection),
                "next":"Call record_schema again with type set to a record type or schema_type returned here."
            });
        };

        let root_type = collection
            .and_then(|collection| {
                collection_record_types(collection)
                    .into_iter()
                    .find(|entry| {
                        ["type", "schema_type"].iter().any(|key| {
                            entry[*key]
                                .as_str()
                                .is_some_and(|name| name.eq_ignore_ascii_case(requested_type))
                        })
                    })
                    .and_then(|entry| entry["schema_type"].as_str().map(str::to_string))
            })
            .or_else(|| resolved_type_name(requested_type))
            .or_else(|| {
                (requested_type == "Value"
                    || collection.and_then(collection_root_type) == Some("Value"))
                .then(|| "Value".to_string())
            });
        let Some(root_type) = root_type else {
            return failure(
                "unknown_record_type",
                format!("unknown record type: {requested_type}"),
            );
        };
        let mut fields = Vec::new();
        let direct_collection_variant =
            collection
                .and_then(collection_root_type)
                .is_some_and(|collection_root| {
                    collection_root == root_type && !requested_type.eq_ignore_ascii_case(&root_type)
                })
                && registry_types()
                    .get(&root_type)
                    .is_some_and(|info| info["kind"] == "Enum");
        if direct_collection_variant {
            append_variant_field_descriptions(&root_type, requested_type, collection, &mut fields);
        } else {
            append_field_descriptions(&root_type, "", collection, 0, &mut Vec::new(), &mut fields);
        }
        let definitions = referenced_definitions(&root_type);
        let runtime_schema = collection.and_then(|collection| {
            collection_records(
                &self.tabs[self.active_tab].scene,
                collection,
                &self.plugin_ui.disabled_plugins,
            )
            .ok()?
            .into_iter()
            .find(|record| {
                let type_matches = record["type"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(requested_type))
                    || collection_root_type(collection)
                        .is_some_and(|name| name.eq_ignore_ascii_case(requested_type));
                type_matches
                    && request["handle"].as_str().is_none_or(|handle| {
                        record["handle"].as_str().is_some_and(|actual| {
                            actual.eq_ignore_ascii_case(without_hex_prefix(handle))
                        })
                    })
                    && request["name"].as_str().is_none_or(|name| {
                        record["name"]
                            .as_str()
                            .is_some_and(|actual| actual.eq_ignore_ascii_case(name))
                    })
            })
            .map(|record| runtime_value_schema(&record["properties"], collection, ""))
        });
        json!({
            "ok":true,
            "schema_version":1,
            "collection":collection,
            "record_type":requested_type,
            "schema_type":root_type,
            "schema":registry_types().get(&root_type),
            "definitions":definitions,
            "fields":fields,
            "runtime_schema":runtime_schema,
            "editing":editing_description(collection),
            "notes":[
                "Enum constraints list every accepted serialized variant.",
                "Integer constraints reflect the complete serialized range.",
                "Unit annotations are supplied only where the serialized field name and type are unambiguous.",
                "runtime_schema describes an existing matching record when one is available."
            ]
        })
    }

    pub(super) fn record_query(&self, request: &Value) -> Value {
        let scene = &self.tabs[self.active_tab].scene;
        let Some(collection) = request["collection"].as_str() else {
            return self.record_capabilities();
        };
        let mut records = Vec::new();
        if collection == "all" {
            for (name, _) in COLLECTIONS {
                match collection_records(scene, name, &self.plugin_ui.disabled_plugins) {
                    Ok(mut values) => records.append(&mut values),
                    Err(error) => return failure("serialization_failed", error),
                }
            }
        } else {
            match collection_records(scene, collection, &self.plugin_ui.disabled_plugins) {
                Ok(values) => records = values,
                Err(error) => return failure("unknown_collection", error),
            }
        }
        let mut matched = Vec::new();
        for record in records {
            match matches_filters(&record, request) {
                Ok(true) => matched.push(record),
                Ok(false) => {}
                Err(error) => return failure("invalid_filter", error),
            }
        }
        let count = matched.len();
        let offset = request["offset"].as_u64().unwrap_or(0) as usize;
        let limit = request["limit"].as_u64().unwrap_or(1000).min(10_000) as usize;
        let mut returned = Vec::new();
        // A path no returned record has is likely a misspelt field: its
        // null would read as an empty value (#5334).
        let paths: Vec<&str> = request["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let mut found = vec![false; paths.len()];
        for record in matched.into_iter().skip(offset).take(limit) {
            let mut missing = Vec::new();
            match project_paths(record, request["paths"].as_array(), &mut missing) {
                Ok(record) => returned.push(record),
                Err(error) => return failure("invalid_projection", error),
            }
            for (path, found) in paths.iter().zip(&mut found) {
                *found |= !missing.iter().any(|m| m == path);
            }
        }
        let warnings: Vec<String> = paths
            .iter()
            .zip(&found)
            .filter(|(_, found)| !returned.is_empty() && !**found)
            .map(|(path, _)| format!("path '{path}' is not a field of any returned record"))
            .collect();
        let mut response = json!({
            "ok":true,
            "document_id":self.tabs[self.active_tab].id,
            "revision":self.tabs[self.active_tab].edit_revision,
            "geometry_revision":self.tabs[self.active_tab].scene.epochs.geometry_epoch,
            "collection":collection,
            "count":count,
            "returned":returned.len(),
            "next_offset":(offset + returned.len() < count).then_some(offset + returned.len()),
            "records":returned,
        });
        if !warnings.is_empty() {
            response["warnings"] = json!(warnings);
        }
        response
    }

    pub(super) fn control_set_record_properties(
        &mut self,
        request: &Value,
    ) -> Result<Task<Message>, Value> {
        let collection = request["collection"]
            .as_str()
            .ok_or_else(|| failure("collection_required", "set_properties requires collection"))?;
        if !COLLECTIONS
            .iter()
            .any(|(name, mutable)| *name == collection && *mutable)
        {
            return Err(failure(
                "read_only_collection",
                format!("collection is absent or read-only: {collection}"),
            ));
        }
        let i = self.active_tab;
        let changed;
        let mut result_handle = None;
        let mut result_name = None;
        let paths;
        match collection {
            "entities" => {
                let handle =
                    requested_handle(request).map_err(|error| failure("invalid_handle", error))?;
                if self.tabs[i].scene.is_layer_locked(handle) {
                    return Err(failure("layer_locked", "entity is on a locked layer"));
                }
                if self.tabs[i].scene.session.is_reference_only(handle) {
                    return Err(failure(
                        "reference_only",
                        "entity is reference-only (plugin-owned display data)",
                    ));
                }
                if self.tabs[i].scene.native_edit_disabled(handle) {
                    return Err(failure(
                        "native_edit_disabled",
                        "entity is selectable custom geometry; use its plugin write path",
                    ));
                }
                let target_layout = crate::app::control::sheets::optional_layout_target(
                    &self.tabs[i].scene,
                    request,
                )?;
                let source = self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handle)
                    .cloned()
                    .ok_or_else(|| failure("record_absent", "entity does not exist"))?;
                if let Some((ref layout_name, block_handle)) = target_layout {
                    if source.common().owner_handle != block_handle {
                        return Err(failure(
                            "wrong_layout",
                            format!(
                                "Entity {:X} does not belong to layout '{layout_name}'",
                                handle.value()
                            ),
                        ));
                    }
                }
                let (kind, mut properties) =
                    enum_parts(&source).map_err(|error| failure("serialization_failed", error))?;
                paths = apply_updates(
                    &mut properties,
                    request,
                    collection,
                    Some(&kind),
                    Some(&self.tabs[i].scene.session.document),
                )
                    .map_err(|error| failure("invalid_update", error))?;
                let mut edited: document::EntityType = decode_enum(&kind, properties)
                    .map_err(|error| failure("invalid_value", error))?;
                if edited.common().handle != handle {
                    return Err(failure("identity_changed", "entity identity is read-only"));
                }
                edited.preserve_storage_data_from(&source);
                drop_stale_table_picture(&source, &mut edited);
                changed = edited != source;
                if changed {
                    self.push_undo_snapshot(i, "MCP SET_PROPERTIES");
                    if !self.tabs[i].scene.update_entity(edited) {
                        self.discard_last_undo_entry(i);
                        return Err(failure("update_failed", "entity could not be updated"));
                    }
                    self.tabs[i].dirty = true;
                }
                result_handle = Some(handle_text(handle));
            }
            "objects" => {
                let handle =
                    requested_handle(request).map_err(|error| failure("invalid_handle", error))?;
                let source = self.tabs[i]
                    .scene
                    .session.document
                    .objects
                    .get(&handle)
                    .cloned()
                    .ok_or_else(|| failure("record_absent", "object does not exist"))?;
                let (kind, mut properties) =
                    enum_parts(&source).map_err(|error| failure("serialization_failed", error))?;
                paths = apply_updates(
                    &mut properties,
                    request,
                    collection,
                    Some(&kind),
                    Some(&self.tabs[i].scene.session.document),
                )
                    .map_err(|error| failure("invalid_update", error))?;
                let mut edited: document::objects::ObjectType = decode_enum(&kind, properties)
                    .map_err(|error| failure("invalid_value", error))?;
                edited.preserve_storage_data_from(&source);
                changed = edited != source;
                if changed {
                    self.push_undo_snapshot(i, "MCP SET_PROPERTIES");
                    self.tabs[i].scene.session.document.objects.insert(handle, edited);
                    self.tabs[i].scene.bump_geometry();
                    self.tabs[i].dirty = true;
                }
                result_handle = Some(handle_text(handle));
            }
            "header" => {
                let source = self.tabs[i].scene.session.document.header.clone();
                let mut properties =
                    json_value(&source).map_err(|error| failure("serialization_failed", error))?;
                paths = apply_updates(&mut properties, request, collection, None, None)
                    .map_err(|error| failure("invalid_update", error))?;
                let edited =
                    serde_json::from_value(properties).map_err(|error: serde_json::Error| {
                        failure("invalid_value", error.to_string())
                    })?;
                changed = edited != source;
                if changed {
                    self.push_undo_snapshot(i, "MCP SET_PROPERTIES");
                    self.tabs[i].scene.session.document.header = edited;
                    self.tabs[i].adopt_active_ucs_from_header();
                    self.tabs[i].scene.bump_geometry();
                    self.tabs[i].dirty = true;
                }
                result_name = Some("header".to_string());
            }
            "summary_info" => {
                let source = self.tabs[i].scene.session.document.summary_info.clone();
                let mut properties =
                    json_value(&source).map_err(|error| failure("serialization_failed", error))?;
                paths = apply_updates(&mut properties, request, collection, None, None)
                    .map_err(|error| failure("invalid_update", error))?;
                let edited =
                    serde_json::from_value(properties).map_err(|error: serde_json::Error| {
                        failure("invalid_value", error.to_string())
                    })?;
                changed = edited != source;
                if changed {
                    self.push_undo_snapshot(i, "MCP SET_PROPERTIES");
                    self.tabs[i].scene.session.document.summary_info = edited;
                    self.tabs[i].scene.update_summary_field_hosts();
                    self.tabs[i].dirty = true;
                }
                result_name = Some("summary_info".to_string());
            }
            _ => {
                macro_rules! patch_table {
                    ($field:ident) => {{
                        let (source, edited, changed_paths) = patched_table_entry(
                            &self.tabs[i].scene.session.document.$field,
                            request,
                            collection,
                        )
                        .map_err(|error| failure("invalid_update", error))?;
                        paths = changed_paths;
                        changed = edited != source;
                        let handle = source.handle();
                        result_handle = Some(handle_text(handle));
                        result_name = Some(source.name().to_string());
                        if changed {
                            self.push_undo_snapshot(i, "MCP SET_PROPERTIES");
                            replace_table_entry(
                                &mut self.tabs[i].scene.session.document.$field,
                                handle,
                                edited,
                            );
                            self.tabs[i].scene.bump_geometry();
                            self.tabs[i].dirty = true;
                        }
                    }};
                }
                match collection {
                    "layers" => patch_table!(layers),
                    "line_types" => patch_table!(line_types),
                    "text_styles" => patch_table!(text_styles),
                    "block_records" => {
                        // The list is a derived reverse index: reads fold in
                        // the evaluated representations, so writing it back
                        // from a read would erase the generated record's
                        // entries.
                        if let Some(path) = request["updates"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|update| update["path"].as_str())
                            .find(|path| {
                                *path == "/insert_handles" || path.starts_with("/insert_handles/")
                            })
                        {
                            return Err(failure(
                                "invalid_update",
                                format!("{path} is derived from the inserts and is read-only"),
                            ));
                        }
                        patch_table!(block_records);
                    }
                    "dim_styles" => patch_table!(dim_styles),
                    "app_ids" => patch_table!(app_ids),
                    "views" => patch_table!(views),
                    "vports" => patch_table!(vports),
                    "ucss" => {
                        patch_table!(ucss);
                        if changed {
                            self.tabs[i].scene.bump_ucs_epoch();
                        }
                    }
                    "vx_table" => patch_table!(vx_table),
                    _ => unreachable!(),
                }
            }
        }
        if changed {
            self.refresh_properties();
        }
        self.set_control_result(json!({
            "collection":collection,
            "handle":result_handle,
            "name":result_name,
            "paths":paths,
            "changed":changed,
        }));
        Ok(Task::none())
    }

    /// `records_create` — generically create any `document::EntityType` record(s)
    /// via serde deserialization (partial properties merged onto defaults, optional
    /// JSON Pointer `updates`, or full serde payloads). Supports `records_file` and
    /// optional `layout` targeting inside one atomic undo step.
    pub(super) fn control_records_create(
        &mut self,
        request: &Value,
    ) -> Result<Task<Message>, Value> {
        let collection = request
            .get("collection")
            .and_then(Value::as_str)
            .unwrap_or("entities");
        if collection != "entities" {
            return Err(failure(
                "unsupported_collection",
                format!("records_create currently supports collection 'entities', got '{collection}'"),
            ));
        }

        let loaded_from_file: Option<Vec<Value>> =
            if let Some(path_val) = request.get("records_file").filter(|v| !v.is_null()) {
                if request.get("records").is_some_and(|v| !v.is_null()) {
                    return Err(failure(
                        "invalid_request",
                        "Supply either records or records_file, not both",
                    ));
                }
                let path = path_val
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| {
                        failure("invalid_request", "records_file must be a non-empty string")
                    })?;
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = path;
                    return Err(failure(
                        "unsupported",
                        "records_file is not supported on wasm32",
                    ));
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let raw = std::fs::read_to_string(path).map_err(|e| {
                        failure("read_failed", format!("Could not read records_file '{path}': {e}"))
                    })?;
                    let parsed: Value = serde_json::from_str(&raw).map_err(|e| {
                        failure("invalid_json", format!("Invalid JSON in records_file '{path}': {e}"))
                    })?;
                    let arr = match parsed {
                        Value::Array(arr) => arr,
                        Value::Object(mut map) => map
                            .remove("records")
                            .and_then(|v| match v {
                                Value::Array(arr) => Some(arr),
                                _ => None,
                            })
                            .ok_or_else(|| {
                                failure(
                                    "invalid_json",
                                    format!("records_file '{path}' must be a JSON array or an object with a 'records' array"),
                                )
                            })?,
                        _ => {
                            return Err(failure(
                                "invalid_json",
                                format!("records_file '{path}' must be a JSON array or an object with a 'records' array"),
                            ));
                        }
                    };
                    if arr.is_empty() {
                        return Err(failure(
                            "records_required",
                            "records_file must contain at least one record definition",
                        ));
                    }
                    Some(arr)
                }
            } else {
                None
            };

        let list: &[Value] = match &loaded_from_file {
            Some(arr) => arr.as_slice(),
            None => request["records"]
                .as_array()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| {
                    failure(
                        "records_required",
                        "Supply records:[{type:…,properties:{…}},…] or records_file",
                    )
                })?
                .as_slice(),
        };

        let i = self.active_tab;
        let built: Vec<document::EntityType> = {
            let document = &self.tabs[i].scene.session.document;
            list.iter()
                .enumerate()
                .map(|(idx, spec)| build_record_entity(spec, idx, document))
                .collect::<Result<Vec<_>, _>>()?
        };

        {
            let scene = &self.tabs[i].scene;
            if let Some(container) = scene.block_edit.block_edit_block.and_then(|definition| {
                scene
                    .session
                    .document
                    .block_records
                    .iter()
                    .find(|record| record.handle == definition)
                    .map(|record| record.name.clone())
            }) {
                for entity in &built {
                    if let document::EntityType::Insert(insert) = entity {
                        if crate::scene::block_service::would_create_cycle(
                            &scene.session.document,
                            &container,
                            &insert.block_name,
                        ) {
                            return Err(failure(
                                "block_cycle",
                                crate::scene::block_service::circular_dependency_error(
                                    &container,
                                    &insert.block_name,
                                ),
                            ));
                        }
                    }
                }
            }
        }

        let target_layout =
            crate::app::control::sheets::optional_layout_target(&self.tabs[i].scene, request)?;
        self.push_undo_snapshot(i, "MCP RECORDS_CREATE");

        let mut layers_created = Vec::new();
        {
            let document = &mut self.tabs[i].scene.session.document;
            for entity in &built {
                let layer = entity.common().layer.clone();
                if layer.is_empty() || document.layers.contains(&layer) {
                    continue;
                }
                let mut layer_record = document::tables::Layer::new(layer.clone());
                layer_record.handle = document.allocate_handle();
                document
                    .layers
                    .add(layer_record)
                    .map_err(|e| failure("layer_failed", e.to_string()))?;
                layers_created.push(layer);
            }
        }

        let handles: Vec<String> = {
            let scene = &mut self.tabs[i].scene;
            if let Some((ref layout_name, _)) = target_layout {
                scene.with_transient_layout(layout_name, |scene| {
                    built
                        .into_iter()
                        .map(|entity| format!("{:X}", scene.add_entity(entity).value()))
                        .collect()
                })
            } else {
                built
                    .into_iter()
                    .map(|entity| format!("{:X}", scene.add_entity(entity).value()))
                    .collect()
            }
        };

        self.post_ref_op(i);
        let created = handles.len();
        self.set_control_result(json!({
            "collection": collection,
            "handles": handles,
            "created": created,
            "layers_created": layers_created,
        }));
        Ok(Task::none())
    }
}

#[cfg(test)]
mod tests {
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
}
