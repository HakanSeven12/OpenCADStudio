//! Read-only objects ops: `list_objects(class)` and `get_object(handle)`
//! over the Civil 3D dictionary families the codec decodes cleanly.
//!
//! Both ops answer from the already-decoded dictionary objects
//! (`ToolsetObject`) without touching the document, the way the civil query
//! ops answer from decoded civil records. The families are the
//! dictionary-resident AECC classes with clean typed decoders at the
//! current acadrust pin: point groups (name, membership, query, draw
//! order, overrides), grading criteria and their criteria sets, grading
//! groups, point styles and label styles. Classes the crate does not
//! decode (description keys, for one) are deliberately absent — adding a
//! family starts with a decoder, never with this surface. No op here
//! writes, selects, or rebuilds anything, and no synthetic scene entity
//! is created: this is a read surface over stored dictionary records,
//! nothing more.
//!
//! Skip semantics (the civil ops' conventions): an unknown or uncovered
//! class lists empty rather than erroring; a wrong handle misses with a
//! named `ok:false` error; a field the record does not store is `null`
//! or absent, never a guessed value.

use document::classes::aec::civil::{CriteriaValue, GradingCriteria, GradingGroupRecord, PointQuery};
use document::objects::ObjectType;
use document::{Document, Handle};
use serde_json::{json, Value};

/// A dictionary family: the classes it covers and the id a `class`
/// request names it by.
struct Family {
    id: &'static str,
    classes: &'static [&'static str],
}

/// The covered families, in listing order. A family appears here only
/// when its typed decoders are public at the acadrust pin; see the
/// module docs.
const FAMILIES: &[Family] = &[
    Family { id: "point_group", classes: &["AECC_POINT_PG"] },
    Family {
        id: "grading_criteria",
        classes: &["AECC_GRADING_CRITERIA"],
    },
    Family {
        id: "grading_criteria_set",
        classes: &["AECC_GRADING_CRITERIA_SET"],
    },
    Family { id: "grading_group", classes: &["AECC_GRADING_GROUP"] },
    Family { id: "point_style", classes: &["AECC_POINT_STYLE"] },
    Family {
        id: "label_style",
        classes: &[
            "AECC_LABEL_COLLECTOR_STYLE",
            "AECC_LABEL_TEXT_STYLE",
            "AECC_LABEL_TEXT_ITERATOR_STYLE",
            "AECC_LABEL_TEXT_ITERATOR_CURVE_OR_SPIRAL_STYLE",
            "AECC_LABEL_RADIAL_LINE_STYLE",
            "AECC_LABEL_TICK_STYLE",
            "AECC_LABEL_BLOCK_STYLE",
            "AECC_LABEL_VECTOR_ARROW_STYLE",
        ],
    },
];

fn family_of_class(dxf_name: &str) -> Option<&'static str> {
    FAMILIES
        .iter()
        .find(|f| f.classes.iter().any(|c| *c == dxf_name))
        .map(|f| f.id)
}

/// What a `class` request resolved to: a family's id, or an exact class
/// name a caller asked for by its DXF name.
enum Resolved {
    Family(&'static str),
    Class(String),
}

/// Resolves a `class` request: a family id (`point_group`, ...) or an
/// exact `AECC_*` class name, case-insensitive; `None` for anything else.
fn resolve_class(requested: &str) -> Option<Resolved> {
    let upper = requested.trim().to_ascii_uppercase();
    if upper.starts_with("AECC_") {
        return family_of_class(&upper).map_or_else(
            || Some(Resolved::Class(upper)),
            |id| Some(Resolved::Family(id)),
        );
    }
    FAMILIES
        .iter()
        .find(|f| f.id.eq_ignore_ascii_case(requested.trim()))
        .map(|f| Resolved::Family(f.id))
}

fn known_classes() -> Vec<String> {
    FAMILIES
        .iter()
        .flat_map(|f| f.classes.iter().map(|c| c.to_string()))
        .collect()
}

/// The document's objects of one class, by handle order.
fn arch_objects<'a>(
    document: &'a Document,
    class: &str,
) -> Vec<&'a document::classes::ToolsetObject> {
    let mut out: Vec<_> = document
        .objects
        .values()
        .filter_map(|o| o.toolset_record().map(|(_, a)| a))
        .filter(|a| a.dxf_name == class)
        .collect();
    out.sort_by_key(|a| a.handle.value());
    out
}

fn err(msg: impl std::fmt::Display) -> Value {
    json!({ "ok": false, "error": msg.to_string() })
}

/// The identity name a record carries: `_All Points` for the point group
/// that stores the application's all-points marker, the first non-empty
/// text for the criteria-set records (the wrapper stores its name past an
/// empty head text), the first text for the other styles and criteria —
/// the text the application writes the record's name as.
fn object_name(object: &document::classes::ToolsetObject) -> Option<String> {
    let strings = &object.decode().strings;
    match object.dxf_name.as_str() {
        "AECC_POINT_PG" => {
            if strings.iter().any(|s| s == "AeccImpAllPointsPG") {
                Some("_All Points".to_string())
            } else {
                strings.first().filter(|s| !s.is_empty()).cloned()
            }
        }
        "AECC_GRADING_CRITERIA_SET" => strings.iter().find(|s| !s.is_empty()).cloned(),
        _ => strings.first().filter(|s| !s.is_empty()).cloned(),
    }
}

fn handle_json(handle: u64) -> Value {
    json!(format!("{handle:X}"))
}

fn optional_handle(handle: u64) -> Value {
    if handle == 0 {
        Value::Null
    } else {
        handle_json(handle)
    }
}

/// The point group kind's decoded `/civil` values for one record (stage
/// S03b bounded read): the name, description, member point numbers and the
/// style handles, in the forms the object reads above serve — the name
/// derived the way `object_name` derives it, handles as hexadecimal text or
/// `null`. `None` names a path the kind's catalog does not list or a record
/// of another class. Gated out of the web build with the reads.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn point_group_civil_value(
    object: &document::classes::ToolsetObject,
    path: &str,
) -> Value {
    if object.dxf_name != "AECC_POINT_PG" {
        return Value::Null;
    }
    let decoded = object.decode();
    let all = decoded.strings.iter().any(|s| s == "AeccImpAllPointsPG");
    match path {
        "/civil/name" => object_name(object).map(Value::String).unwrap_or(Value::Null),
        // The automatic group carries no description (the point tools
        // serve an empty one); a named group's is its second text.
        "/civil/description" => {
            if all {
                Value::Null
            } else {
                decoded
                    .strings
                    .get(1)
                    .cloned()
                    .map(Value::String)
                    .unwrap_or(Value::Null)
            }
        }
        "/civil/point_numbers" => json!(object.point_group_numbers()),
        // The record stores the label style, then the point style.
        "/civil/point_style" => decoded
            .handles
            .get(1)
            .copied()
            .map(optional_handle)
            .unwrap_or(Value::Null),
        "/civil/label_style" => decoded
            .handles
            .first()
            .copied()
            .map(optional_handle)
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// `{"op":"list_objects","class":"…"}` — the handles and identity fields
/// of one dictionary family. An unknown class lists empty (with the
/// known classes named) rather than erroring; `offset`/`limit` page the
/// result, `total` counts the family whole. Pure read over the decoded
/// records.
pub(crate) fn list_objects(document: &Document, req: &Value) -> Value {
    let Some(requested) = req["class"].as_str() else {
        return err(format!(
            "list_objects: missing \"class\"; known classes: {}",
            known_classes().join(", ")
        ));
    };
    let Some(resolved) = resolve_class(requested) else {
        return json!({
            "ok": true,
            "class": requested,
            "count": 0,
            "total": 0,
            "offset": 0,
            "objects": [],
            "known_classes": known_classes(),
        });
    };
    let classes: Vec<&str> = match &resolved {
        Resolved::Family(id) => FAMILIES.iter().find(|f| f.id == *id).expect("family").classes.to_vec(),
        Resolved::Class(name) => vec![name.as_str()],
    };
    let objects: Vec<&document::classes::ToolsetObject> = classes
        .iter()
        .flat_map(|class| arch_objects(document, class))
        .collect();
    let total = objects.len();
    let offset = req["offset"].as_u64().unwrap_or(0) as usize;
    let limit = req["limit"].as_u64().map(|l| l as usize);
    let page = objects
        .into_iter()
        .skip(offset)
        .take(limit.unwrap_or(usize::MAX));
    let listed: Vec<Value> = page
        .map(|object| {
            let mut entry = json!({
                "handle": handle_json(object.handle.value()),
                "class": object.dxf_name,
                "family": family_of_class(&object.dxf_name),
                "name": object_name(object),
            });
            if let Some(fields) = identity_fields(document, object) {
                entry["identity"] = fields;
            }
            entry
        })
        .collect();
    let count = listed.len();
    json!({
        "ok": true,
        "class": requested,
        "family": match &resolved { Resolved::Family(id) => json!(id), Resolved::Class(_) => Value::Null },
        "count": count,
        "total": total,
        "offset": offset,
        "objects": listed,
    })
}

/// The family's identity fields a list entry carries: the fields that
/// name a record among its family without the full decode.
fn identity_fields(
    document: &Document,
    object: &document::classes::ToolsetObject,
) -> Option<Value> {
    match object.dxf_name.as_str() {
        "AECC_POINT_PG" => {
            let refs = object.decode().handles;
            Some(json!({
                // The group's own style references: label style, then point
                // style (the order the record stores them in).
                "label_style": refs.first().copied().map(optional_handle).unwrap_or(Value::Null),
                "point_style": refs.get(1).copied().map(optional_handle).unwrap_or(Value::Null),
                "draw_order": object.point_group_draw_order(),
                "member_count": object.point_group_numbers().len(),
                "overrides": object.point_group_overrides().is_some(),
            }))
        }
        "AECC_GRADING_CRITERIA" => {
            let criteria = object.grading_criteria()?;
            Some(json!({
                "target": criteria.target.value.map(criteria_target_name),
                "target_surface": criteria.target_surface.map(optional_handle).unwrap_or(Value::Null),
                "derived_count": criteria.derived.len(),
            }))
        }
        "AECC_GRADING_CRITERIA_SET" => {
            // The criteria the application's own files hard-pointer from
            // the set record.
            let criteria: Vec<Value> = object
                .decode()
                .handles
                .into_iter()
                .filter(|h| {
                    document
                        .objects
                        .get(&Handle::new(*h))
                        .is_some_and(|o| matches!(o, ObjectType::Civil(a) if a.dxf_name == "AECC_GRADING_CRITERIA"))
                })
                .map(handle_json)
                .collect();
            Some(json!({ "criteria": criteria }))
        }
        "AECC_GRADING_GROUP" => {
            let record = object.grading_group()?;
            Some(match &record {
                GradingGroupRecord::Tree(tree) => json!({
                    "form": "tree",
                    "member_count": tree.members.len(),
                }),
                GradingGroupRecord::Group(group) => json!({
                    "form": "group",
                    "parcel": group.parcel.map(optional_handle).unwrap_or(Value::Null),
                    "reference_count": group.references.len(),
                }),
            })
        }
        "AECC_POINT_STYLE" => {
            let marker = object.marker()?;
            Some(json!({
                "marker_kind": marker.kind,
                "marker_size": marker.size,
                "marker_absolute": marker.absolute,
            }))
        }
        "AECC_LABEL_COLLECTOR_STYLE" => {
            let refs = object.decode().handles;
            Some(json!({
                "components": object.label_style_components().len(),
                "text_style": object.label_style_settings().and_then(|s| s.text_style).map(optional_handle).unwrap_or(Value::Null),
                "layer": refs.first().copied().map(optional_handle).unwrap_or(Value::Null),
            }))
        }
        _ => None,
    }
}

/// `{"op":"get_object","handle":"…"}` — the full decoded view of one
/// dictionary object: the shared Arch envelope (class, schema, texts,
/// references) plus the family's typed fields where the class has them.
/// A wrong handle misses with a named error; an entity handle is
/// refused with a pointer to the entity query. Pure read.
pub(crate) fn get_object(document: &Document, req: &Value) -> Value {
    let Some(handle) = super::automation::request_handle(&req["handle"]) else {
        return err("get_object: missing or invalid \"handle\"");
    };
    let object = match document.objects.get(&handle).map(|object| object.toolset_record()) {
        Some(Some((_, object))) => object,
        Some(None) => {
            return err(format!(
                "get_object: handle {:X} is not a Civil dictionary object",
                handle.value()
            ));
        }
        None => {
            if document.get_entity(handle).is_some() {
                return err(format!(
                    "get_object: handle {:X} is an entity, not a dictionary object; use query",
                    handle.value()
                ));
            }
            return err(format!("get_object: no object at handle {:X}", handle.value()));
        }
    };
    let decoded = object.decode();
    let mut out = json!({
        "ok": true,
        "handle": handle_json(object.handle.value()),
        "class": object.dxf_name,
        "family": family_of_class(&object.dxf_name),
        "name": object_name(object),
        "cpp_class_name": decoded.cpp_class_name,
        "schema": decoded.schema,
        "texts": decoded.strings,
        "references": decoded.handles,
    });
    if let Some(fields) = typed_fields(document, object) {
        out["fields"] = fields;
    }
    out
}

/// The family's typed fields as the reader exposes them, `None` for a
/// class whose typed decoder is off this surface.
fn typed_fields(document: &Document, object: &document::classes::ToolsetObject) -> Option<Value> {
    match object.dxf_name.as_str() {
        "AECC_POINT_PG" => {
            let handle = object.handle.value();
            let refs = object.decode().handles;
            let overrides = object
                .point_group_overrides()
                .and_then(|o| serde_json::to_value(o).ok());
            Some(json!({
                "label_style": refs.first().copied().map(optional_handle).unwrap_or(Value::Null),
                "point_style": refs.get(1).copied().map(optional_handle).unwrap_or(Value::Null),
                "draw_order": object.point_group_draw_order(),
                "numbers": object.point_group_numbers(),
                "overrides": overrides,
                "query": document::classes::aec::civil::point_group_query(document, Handle::new(handle))
                    .map(|q| query_json(&q)),
            }))
        }
        "AECC_GRADING_CRITERIA" => Some(criteria_json(&object.grading_criteria()?)),
        "AECC_GRADING_CRITERIA_SET" => identity_fields(document, object),
        "AECC_GRADING_GROUP" => {
            let record = object.grading_group()?;
            serde_json::to_value(record).ok()
        }
        "AECC_POINT_STYLE" => {
            let marker = object.marker()?;
            let codes: Vec<Value> = object
                .code_set()
                .into_iter()
                .map(|(code, style)| json!({ "code": code, "style": optional_handle(style) }))
                .collect();
            Some(json!({ "marker": marker, "code_set": codes }))
        }
        "AECC_LABEL_COLLECTOR_STYLE" => {
            let settings = object
                .label_style_settings()
                .and_then(|s| serde_json::to_value(s).ok());
            let components: Vec<Value> = object
                .label_style_components()
                .into_iter()
                .map(|h| handle_json(h))
                .collect();
            Some(json!({ "settings": settings, "components": components }))
        }
        "AECC_LABEL_TEXT_STYLE" | "AECC_LABEL_TEXT_ITERATOR_STYLE"
        | "AECC_LABEL_TEXT_ITERATOR_CURVE_OR_SPIRAL_STYLE" => {
            let text = object.label_text()?;
            serde_json::to_value(text).ok()
        }
        _ => family_of_class(object.dxf_name.as_str()).map(|_| Value::Null),
    }
}

/// A criteria value: what the record stores (`null` when it takes the
/// default) and whether it is locked.
fn criteria_value<T: serde::Serialize + Copy>(value: &CriteriaValue<T>) -> Value {
    json!({ "value": value.value, "locked": value.locked })
}

/// What a grading criteria projects to, as stored (0 surface, 1
/// elevation, 2 relative elevation, 3 distance).
fn criteria_target_name(target: i32) -> &'static str {
    match target {
        0 => "surface",
        1 => "elevation",
        2 => "relative elevation",
        3 => "distance",
        _ => "unknown",
    }
}

/// How an elevation or surface projection cuts its slope, as stored.
fn projection_name(projection: i32) -> &'static str {
    match projection {
        0 => "cut/fill slope",
        1 => "cut slope",
        2 => "fill slope",
        _ => "unknown",
    }
}

/// How a distance projection reaches its target, as stored.
fn distance_projection_name(projection: i32) -> &'static str {
    match projection {
        3 => "slope",
        5 => "relative elevation",
        _ => "unknown",
    }
}

/// How a relative elevation projection reaches its target, as stored.
fn relative_projection_name(projection: i32) -> &'static str {
    match projection {
        3 => "slope",
        6 => "distance",
        _ => "unknown",
    }
}

/// A grading criteria's target and projection settings, the record's
/// keys named. A criteria that takes a default stores no value for it.
fn criteria_json(criteria: &GradingCriteria) -> Value {
    json!({
        "target": criteria_value(&criteria.target),
        "target_name": criteria.target.value.map(criteria_target_name),
        "elevation": criteria_value(&criteria.elevation),
        "relative_elevation": criteria_value(&criteria.relative_elevation),
        "distance": criteria_value(&criteria.distance),
        "projection_distance": criteria_value(&criteria.projection_distance),
        "projection_relative_elevation": criteria_value(&criteria.projection_relative_elevation),
        "elevation_projection": criteria_value(&criteria.elevation_projection),
        "elevation_projection_name": criteria.elevation_projection.value.map(projection_name),
        "relative_elevation_projection": criteria_value(&criteria.relative_elevation_projection),
        "relative_elevation_projection_name": criteria.relative_elevation_projection.value.map(relative_projection_name),
        "distance_projection": criteria_value(&criteria.distance_projection),
        "distance_projection_name": criteria.distance_projection.value.map(distance_projection_name),
        "surface_projection": criteria_value(&criteria.surface_projection),
        "surface_projection_name": criteria.surface_projection.value.map(projection_name),
        "slope": criteria_value(&criteria.slope),
        "slope_format": criteria_value(&criteria.slope_format),
        "cut_slope": criteria_value(&criteria.cut_slope),
        "cut_slope_format": criteria_value(&criteria.cut_slope_format),
        "fill_slope": criteria_value(&criteria.fill_slope),
        "fill_slope_format": criteria_value(&criteria.fill_slope_format),
        "interior_corner_overlap": criteria_value(&criteria.interior_corner_overlap),
        "search_order": criteria_value(&criteria.search_order),
        "target_surface": criteria.target_surface.map(optional_handle).unwrap_or(Value::Null),
        "derived_criteria": criteria.derived_criteria.iter().copied().map(handle_json).collect::<Vec<_>>(),
    })
}

/// How a point group query compares: the query's own words.
fn comparison_name(comparison: document::classes::aec::civil::Comparison) -> &'static str {
    use document::classes::aec::civil::Comparison as C;
    match comparison {
        C::Equal => "eq",
        C::Greater => "gt",
        C::Less => "lt",
        C::GreaterOrEqual => "gte",
        C::LessOrEqual => "lte",
    }
}

/// A point group's query, the variants the crate reads, named. A custom
/// expression renders as its stored comparisons (`Debug` form); the
/// crate reads only the forms it writes, so this is lossless for the
/// records that reach here.
fn query_json(query: &PointQuery) -> Value {
    match query {
        PointQuery::Numbers(numbers) => json!({ "kind": "numbers", "numbers": numbers }),
        PointQuery::Elevation(comparison, value) => json!({
            "kind": "elevation",
            "comparison": comparison_name(*comparison),
            "value": value,
        }),
        PointQuery::RawDescription(patterns) => json!({ "kind": "raw_description", "patterns": patterns }),
        PointQuery::FullDescription(patterns) => json!({ "kind": "full_description", "patterns": patterns }),
        PointQuery::Names(patterns) => json!({ "kind": "names", "patterns": patterns }),
        PointQuery::ElevationRange(low, high) => json!({ "kind": "elevation_range", "low": low, "high": high }),
        PointQuery::Excluding(include, exclude) => json!({
            "kind": "excluding",
            "include": include.as_deref().map(query_json),
            "exclude": query_json(exclude),
        }),
        PointQuery::Custom(expression) => json!({ "kind": "custom", "expression": format!("{expression:?}") }),
        PointQuery::CaseSensitive(inner) => json!({ "kind": "case_sensitive", "query": query_json(inner) }),
        PointQuery::WithGroups(rule, groups) => json!({
            "kind": "with_groups",
            "rule": rule.as_deref().map(query_json),
            "groups": groups,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::classes::ToolsetObject;

    fn document_with(object: ToolsetObject) -> Document {
        let mut document = Document::new();
        document
            .objects
            .insert(object.handle, ObjectType::Civil(object));
        document
    }

    fn point_group(handle: u64) -> ToolsetObject {
        ToolsetObject::new("AECC_POINT_PG", Handle::new(handle), Handle::new(0))
    }

    #[test]
    fn an_unknown_class_lists_empty() {
        let document = document_with(point_group(0x50));
        let out = list_objects(&document, &json!({ "class": "catchments" }));
        assert_eq!(out["ok"], true);
        assert_eq!(out["count"], 0);
        assert_eq!(out["total"], 0);
        assert!(out["objects"].as_array().expect("objects").is_empty());
        assert!(!out["known_classes"].as_array().expect("classes").is_empty());
    }

    #[test]
    fn a_missing_class_names_the_known_classes() {
        let out = list_objects(&Document::new(), &json!({}));
        assert_eq!(out["ok"], false);
        assert!(out["error"]
            .as_str()
            .expect("error")
            .contains("AECC_POINT_PG"));
    }

    #[test]
    fn a_class_resolves_by_family_id_or_dxf_name() {
        let document = document_with(point_group(0x50));
        for class in ["point_group", "POINT_GROUP", "AECC_POINT_PG", "aecc_point_pg"] {
            let out = list_objects(&document, &json!({ "class": class }));
            assert_eq!(out["ok"], true, "{class}");
            assert_eq!(out["total"], 1, "{class}");
        }
    }

    #[test]
    fn an_empty_record_lists_its_identity_without_typed_fields() {
        // A record with no stored body: the surface answers with what is
        // known (class, handle) and graceful defaults, never a guess.
        let document = document_with(point_group(0x50));
        let out = list_objects(&document, &json!({ "class": "point_group" }));
        let entry = &out["objects"][0];
        assert_eq!(entry["handle"], "50");
        assert_eq!(entry["class"], "AECC_POINT_PG");
        assert_eq!(entry["family"], "point_group");
        assert_eq!(entry["identity"]["member_count"], 0);
        let out = get_object(&document, &json!({ "handle": "50" }));
        assert_eq!(out["ok"], true);
        assert_eq!(out["family"], "point_group");
        assert_eq!(out["texts"].as_array().expect("texts").len(), 0);
    }

    #[test]
    fn a_wrong_handle_misses_by_name() {
        let document = document_with(point_group(0x50));
        let out = get_object(&document, &json!({ "handle": "DEAD" }));
        assert_eq!(out["ok"], false);
        assert!(out["error"].as_str().expect("error").contains("DEAD"));
        // A handle that is not a hex handle at all: the same graceful miss.
        let out = get_object(&document, &json!({ "handle": "alignment" }));
        assert_eq!(out["ok"], false);
    }

    /// The point group kind's `/civil` values (S03b bounded read) answer
    /// every listed path from a record without a stored body as `null` or
    /// empty — never a guess — and an unlisted path names itself `null`.
    #[test]
    fn point_group_civil_values_answer_without_a_body() {
        let group = point_group(0x50);
        for (path, expect) in [
            ("/civil/name", Value::Null),
            ("/civil/description", Value::Null),
            ("/civil/point_numbers", json!([])),
            ("/civil/point_style", Value::Null),
            ("/civil/label_style", Value::Null),
            ("/civil/nope", Value::Null),
        ] {
            assert_eq!(point_group_civil_value(&group, path), expect, "{path}");
        }
        // A record of another class answers null on every path.
        let other = ToolsetObject::new("AECC_POINT_STYLE", Handle::new(0x51), Handle::new(0));
        assert_eq!(point_group_civil_value(&other, "/civil/name"), Value::Null);
    }

    #[test]
    fn an_entity_handle_points_at_the_entity_query() {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;
        let mut document = Document::new();
        let line = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
        let handle = document.add_entity(EntityType::Line(line)).unwrap();
        let out = get_object(&document, &json!({ "handle": format!("{handle:X}") }));
        assert_eq!(out["ok"], false);
        assert!(out["error"].as_str().expect("error").contains("entity"));
    }

    #[test]
    fn an_uncovered_class_answers_with_the_envelope_only() {
        // A dictionary object whose family is off the surface still gets
        // its decoded envelope — class, texts, references — with no
        // family and no typed fields invented for it.
        let object = ToolsetObject::new("ACDBDICTIONARY", Handle::new(0x11), Handle::new(0));
        let document = document_with(object);
        let out = get_object(&document, &json!({ "handle": "11" }));
        assert_eq!(out["ok"], true);
        assert_eq!(out["class"], "ACDBDICTIONARY");
        assert_eq!(out["family"], Value::Null);
        assert!(out.get("fields").is_none());
    }

    #[test]
    fn list_pages_and_counts_the_family_whole() {
        let mut document = Document::new();
        for handle in [0x10u64, 0x20, 0x30] {
            document
                .objects
                .insert(Handle::new(handle), ObjectType::Civil(point_group(handle)));
        }
        let out = list_objects(&document, &json!({ "class": "point_group", "offset": 1, "limit": 1 }));
        assert_eq!(out["total"], 3);
        assert_eq!(out["count"], 1);
        assert_eq!(out["offset"], 1);
        assert_eq!(out["objects"][0]["handle"], "20");
    }

    #[test]
    fn an_exact_class_request_lists_that_class_only() {
        let mut document = Document::new();
        document
            .objects
            .insert(Handle::new(0x50), ObjectType::Civil(point_group(0x50)));
        document.objects.insert(
            Handle::new(0x60),
            ObjectType::Civil(ToolsetObject::new(
                "AECC_POINT_STYLE",
                Handle::new(0x60),
                Handle::new(0),
            )),
        );
        let out = list_objects(&document, &json!({ "class": "AECC_POINT_STYLE" }));
        assert_eq!(out["total"], 1);
        assert_eq!(out["objects"][0]["class"], "AECC_POINT_STYLE");
        // Covered by a family: the entry names it; an uncovered exact
        // class would list with a null family.
        assert_eq!(out["objects"][0]["family"], "point_style");
    }

    // The corpus tests run only against a directory of decoded Civil 3D
    // tutorial drawings, `OCS_TEST_CIVIL_CORPUS`; without the variable
    // they skip, so the suite stays green on a bare checkout.

    fn corpus() -> Option<std::path::PathBuf> {
        std::env::var_os("OCS_TEST_CIVIL_CORPUS").map(std::path::PathBuf::from)
    }

    fn corpus_document(dir: &std::path::Path, name: &str) -> Option<Document> {
        let mut reader = document::DwgReader::from_file(dir.join(name)).ok()?;
        reader.read().ok()
    }

    /// Every listed object round-trips through `get_object`: same class,
    /// same family, and `ok`. This is the surface's own contract, checked
    /// against whatever the drawing stores.
    fn round_trip(document: &Document, class: &str) {
        let out = list_objects(document, &json!({ "class": class }));
        assert_eq!(out["ok"], true, "{class}");
        for entry in out["objects"].as_array().expect("objects") {
            let handle = entry["handle"].as_str().expect("handle");
            let got = get_object(document, &json!({ "handle": handle }));
            assert_eq!(got["ok"], true, "{class} {handle}: {}", got["error"]);
            assert_eq!(got["class"], entry["class"], "{class} {handle}");
            assert_eq!(got["family"], entry["family"], "{class} {handle}");
        }
    }

    #[test]
    fn corpus_objects_round_trip() {
        let Some(dir) = corpus() else { return };
        for name in ["Points-4e.dwg", "Grading-3.dwg", "Labels-1a.dwg", "Survey-2B.dwg"] {
            let Some(document) = corpus_document(&dir, name) else { continue };
            for family in FAMILIES {
                round_trip(&document, family.id);
            }
        }
    }

    #[test]
    fn corpus_point_groups() {
        let Some(dir) = corpus() else { return };
        let Some(document) = corpus_document(&dir, "Survey-2B.dwg") else { return };
        let out = list_objects(&document, &json!({ "class": "point_group" }));
        assert_eq!(out["total"].as_u64().expect("total") >= 1, true);
        let entry = &out["objects"][0];
        // The group names itself; the single group of the survey drawing
        // is its all-points group.
        assert_eq!(entry["name"], "_All Points");
        let got = get_object(&document, &json!({ "handle": entry["handle"] }));
        assert_eq!(got["ok"], true);
        assert_eq!(got["fields"]["numbers"].as_array().expect("numbers").is_empty(), false);
    }

    #[test]
    fn corpus_grading_criteria() {
        let Some(dir) = corpus() else { return };
        let Some(document) = corpus_document(&dir, "Grading-3.dwg") else { return };
        let out = list_objects(&document, &json!({ "class": "grading_criteria" }));
        assert_eq!(out["total"].as_u64().expect("total") >= 1, true);
        let first = &out["objects"][0];
        let got = get_object(&document, &json!({ "handle": first["handle"] }));
        assert_eq!(got["ok"], true);
        // Every criteria names what it projects to and stores its cut and
        // fill slope settings, locked or defaulted.
        assert!(got["fields"]["target_name"].is_string());
        assert!(got["fields"]["cut_slope"].is_object());
        assert!(got["fields"]["fill_slope"].is_object());
        // The set records list too, and each names itself.
        let sets = list_objects(&document, &json!({ "class": "grading_criteria_set" }));
        assert_eq!(sets["total"].as_u64().expect("total") >= 1, true);
        for entry in sets["objects"].as_array().expect("objects") {
            assert!(entry["name"].as_str().is_some_and(|n| !n.is_empty()));
        }
    }

    #[test]
    fn corpus_point_styles() {
        let Some(dir) = corpus() else { return };
        let Some(document) = corpus_document(&dir, "Labels-1a.dwg") else { return };
        let out = list_objects(&document, &json!({ "class": "point_style" }));
        assert_eq!(out["total"].as_u64().expect("total") >= 1, true);
        let entry = &out["objects"][0];
        assert!(entry["identity"]["marker_kind"].is_number());
        let got = get_object(&document, &json!({ "handle": entry["handle"] }));
        assert_eq!(got["ok"], true);
        assert!(got["fields"]["marker"].is_object());
    }

    #[test]
    fn corpus_label_styles() {
        let Some(dir) = corpus() else { return };
        let Some(document) = corpus_document(&dir, "Labels-1a.dwg") else { return };
        let out = list_objects(&document, &json!({ "class": "label_style" }));
        // The label drawings carry hundreds of collector and text styles.
        assert_eq!(out["total"].as_u64().expect("total") >= 100, true);
        // A collector style reads its settings and its text components.
        let collectors: Vec<_> = out["objects"]
            .as_array()
            .expect("objects")
            .iter()
            .filter(|e| e["class"] == "AECC_LABEL_COLLECTOR_STYLE")
            .collect();
        let got = get_object(&document, &json!({ "handle": collectors[0]["handle"] }));
        assert_eq!(got["ok"], true);
        assert!(got["fields"]["components"].as_array().is_some());
    }

    #[test]
    fn corpus_skip_semantics() {
        let Some(dir) = corpus() else { return };
        let Some(document) = corpus_document(&dir, "Survey-2B.dwg") else { return };
        // An unknown class lists empty, with the known classes named.
        let out = list_objects(&document, &json!({ "class": "descriptions_keys" }));
        assert_eq!(out["ok"], true);
        assert_eq!(out["count"], 0);
        // A wrong handle misses by name; an entity handle points at the
        // entity query.
        let out = get_object(&document, &json!({ "handle": "F00D" }));
        assert_eq!(out["ok"], false);
        let entity = document
            .entities()
            .next()
            .expect("the survey drawing stores entities");
        let handle = entity.common().handle;
        let out = get_object(&document, &json!({ "handle": format!("{:X}", handle.value()) }));
        assert_eq!(out["ok"], false);
        assert!(out["error"].as_str().expect("error").contains("entity"));
    }
}
