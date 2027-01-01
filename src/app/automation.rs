//! Headless automation server (`OpenCADStudio --serve`).
//!
//! Drives the app without a GUI over a line-based JSON protocol: one request
//! object per line on stdin, one response object per line on stdout. State (the
//! active document) persists across requests, so an external process — a script
//! or an AI agent — can act, observe, and act again.
//!
//! Operations:
//! - `{"op":"new"}`                          — start an empty document
//! - `{"op":"open","path":"file.dwg"}`       — load a drawing
//! - `{"op":"run","cmd":"LAYER SET Walls"}`      — run a command (the same dispatcher
//!   the GUI command line uses)
//! - `{"op":"entities"}`                     — summary count by entity type
//! - `{"op":"save","path":"out.dwg"}`        — write the document (path optional
//!   once opened/saved)
//! - `{"op":"plugin_wait"}`                  — serve the plugins until they
//!   have asked nothing for `quiet_ms`, or until each of `plugins` said it
//!   is done; send it before `plot`.
//! - `{"op":"civil_station_offset",...}`     — the point at an alignment's
//!   station, offset_distance across
//!   it (read)
//! - `{"op":"civil_surface_stats",...}`      — a TIN surface's elevation
//!   bounds and counts (read)
//! - `{"op":"civil_surface_mesh",...}`       — a TIN surface's visible mesh,
//!   vertices and triangle indices
//!   (read)
//! - `{"op":"list_objects","class":...}`     — the dictionary family's objects:
//!   point groups, grading criteria
//!   (sets), grading groups, point
//!   styles, label styles (read)
//! - `{"op":"get_object","handle":"…"}`      — one dictionary object's full
//!   decoded view (read)

#[cfg(not(target_arch = "wasm32"))]
use crate::io::line_read::{MAX_LINE_BYTES, DeadlineStream, lines_capped, read_line_capped};
use std::collections::{BTreeMap, HashSet};
#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;
use std::path::PathBuf;

use serde_json::{Value, json};
#[cfg(not(target_arch = "wasm32"))]
use iced::Task;
#[cfg(not(target_arch = "wasm32"))]
use sha2::{Digest, Sha256};

use super::Message;
use super::OpenCADStudio;
use super::control::{layout_listing, page_setup_read};
use crate::ui::messages::HistoryMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::PlatformMsg;

mod plugins;
mod query;
#[cfg(not(target_arch = "wasm32"))]
mod server;
mod verify;
#[cfg(not(target_arch = "wasm32"))]
pub use server::{export_headless, run_batch, serve};

/// The entities inside block definitions: owned by (or listed in) a block
/// record that is not a layout's model or paper space.
pub(in crate::app) fn definition_members(
    document: &document::Document,
) -> std::collections::HashSet<document::Handle> {
    let mut layouts: std::collections::HashSet<document::Handle> = document
        .objects
        .values()
        .filter_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if !layout.block_record.is_null() => {
                Some(layout.block_record)
            }
            _ => None,
        })
        .collect();
    layouts.extend(document.block_records.iter().filter_map(|record| {
        let name = record.name.to_ascii_uppercase();
        (name.starts_with("*MODEL_SPACE") || name.starts_with("*PAPER_SPACE"))
            .then_some(record.handle)
    }));
    let definitions: std::collections::HashSet<document::Handle> = document
        .block_records
        .iter()
        .filter(|record| !layouts.contains(&record.handle))
        .map(|record| record.handle)
        .collect();
    let mut members: std::collections::HashSet<document::Handle> = document
        .block_records
        .iter()
        .filter(|record| definitions.contains(&record.handle))
        .flat_map(|record| record.entity_handles.iter().copied())
        .collect();
    members.extend(
        document
            .entities()
            .filter(|e| definitions.contains(&e.common().owner_handle))
            .map(|e| e.common().handle),
    );
    members
}

fn err(msg: impl std::fmt::Display) -> Value {
    json!({ "ok": false, "error": msg.to_string() })
}

/// The constraints that reference `entity`, as the entity read exposes them:
/// the kind, every distinct participating handle, and whether the solver is
/// still honouring it. Built from the live constraint sets — the structure a
/// document's `ASSOC2DCONSTRAINTGROUP` members decode to on load — so the read
/// names the same constraints the solver enforces.
pub(crate) fn constraint_records_json(
    scene: &crate::scene::Scene,
    entity: document::Handle,
) -> Value {
    let mut records = Vec::new();
    for set in &scene.session.parametric_constraints {
        for constraint in set.constraints_referencing(entity) {
            let mut participants: Vec<String> = Vec::new();
            for reference in &constraint.refs {
                let handle = format!("{:X}", reference.entity.value());
                if !participants.contains(&handle) {
                    participants.push(handle);
                }
            }
            let conflict = set
                .conflicts
                .iter()
                .find(|(id, _)| *id == constraint.id)
                .map(|(_, kind)| match kind {
                    ocs_constraints::diagnosis::RedundancyKind::Redundant => "Redundant",
                    ocs_constraints::diagnosis::RedundancyKind::Conflicting => "Conflicting",
                });
            // A dimensional constraint's form lives on the dimension it
            // draws; a geometric constraint has none.
            let form = set
                .dimensions
                .get(&constraint.id)
                .and_then(|dimension| scene.dimension_form(*dimension));
            records.push(json!({
                "kind": constraint.kind.label(),
                "participants": participants,
                "enabled": constraint.enabled,
                "conflict": conflict,
                "form": form,
            }));
        }
    }
    Value::Array(records)
}

fn v3(v: document::types::Vector3) -> Value {
    json!([v.x, v.y, v.z])
}

pub(crate) fn entity_type_matches(entity: &document::EntityType, requested: &str) -> bool {
    if crate::entities::names::ui_name(entity).eq_ignore_ascii_case(requested) {
        return true;
    }
    // Every civil object still answers to the generic name too.
    if matches!(entity, document::EntityType::Extended(_))
        && requested.eq_ignore_ascii_case("Extended Entity")
    {
        return true;
    }
    let record_name = crate::entities::names::dxf_name(entity);
    if record_name != "ENTITY" && record_name.eq_ignore_ascii_case(requested) {
        return true;
    }
    // A civil / AEC Extended entity's identity is its class record's dxf_name
    // ("AECC_ALIGNMENT", "AECC_COGO_POINT"), which `dxf_name()` hides behind
    // the "ENTITY" blacklisted above. Compare the class name too, so scripts
    // can query these by class instead of only via `where /data/<Toolset>/...`.
    if let document::EntityType::Extended(extended) = entity {
        if extended.class_name().eq_ignore_ascii_case(requested) {
            return true;
        }
    }
    // The node library's object names ("Construction Line", "2D Solid").
    use crate::ui::node_graph::{OBJECTS, ObjectKind};
    OBJECTS.iter().any(|kind| {
        *kind != ObjectKind::Object
            && kind.name().eq_ignore_ascii_case(requested)
            && kind.matches(entity)
    })
}

/// One entity as JSON. Summary mode carries identity only, geometry adds the
/// entity's defining values, and full also includes its world bounds, measured
/// through a block definition so a reference reports what it draws rather than
/// where it was placed.
///
/// `custom_label` is the plugin-declared class façade for the entity's XDATA
/// identity, if a live declaring plugin provides one; it surfaces as
/// `display_type`, while `type` stays the raw native name so existing scripts
/// and filters keep working.
pub(crate) fn entity_json(
    document: &document::Document,
    e: &document::EntityType,
    detail: &str,
    custom_label: Option<crate::plugin::entity_labels::CustomEntityClassLabel>,
) -> Value {
    let c = e.common();
    let mut obj = json!({
        "handle": format!("{:X}", c.handle.value()),
        "type": crate::entities::names::ui_name(e),
        "display_type": crate::plugin::entity_labels::display_type_title(
            custom_label,
            crate::entities::names::ui_name(e).to_string(),
        ),
        "layer": c.layer,
        // The record that draws the entity: a layout's block record for
        // drawing geometry, a definition's for its children.
        "owner": format!("{:X}", c.owner_handle.value()),
    });
    if detail == "summary" {
        return obj;
    }
    let Some(map) = obj.as_object_mut() else {
        return obj;
    };
    insert_geometry(map, document, e);
    if detail == "full" {
        insert_bounds_and_properties(map, document, e);
    }
    obj
}

/// The defining values of `e`, by kind.
fn insert_geometry(
    map: &mut serde_json::Map<String, Value>,
    document: &document::Document,
    e: &document::EntityType,
) {
    use document::EntityType as E;
    match e {
        E::Line(l) => {
            map.insert("start".into(), v3(l.start));
            map.insert("end".into(), v3(l.end));
        }
        E::Circle(cc) => {
            map.insert("center".into(), v3(cc.center));
            map.insert("radius".into(), json!(cc.radius));
        }
        E::Arc(a) => {
            map.insert("center".into(), v3(a.center));
            map.insert("radius".into(), json!(a.radius));
            map.insert("start_angle".into(), json!(a.start_angle));
            map.insert("end_angle".into(), json!(a.end_angle));
        }
        E::Spline(spline) => {
            map.insert("degree".into(), json!(spline.degree));
            map.insert("knots".into(), json!(spline.knots));
            map.insert(
                "control_points".into(),
                json!(
                    spline
                        .control_points
                        .iter()
                        .map(|point| v3(*point))
                        .collect::<Vec<_>>()
                ),
            );
            map.insert(
                "fit_points".into(),
                json!(
                    spline
                        .fit_points
                        .iter()
                        .map(|point| v3(*point))
                        .collect::<Vec<_>>()
                ),
            );
            map.insert("weights".into(), json!(spline.weights));
        }
        E::Point(p) => {
            map.insert("location".into(), v3(p.location));
        }
        E::Ellipse(el) => {
            map.insert("center".into(), v3(el.center));
            map.insert("major_axis".into(), v3(el.major_axis));
        }
        E::Text(t) => {
            map.insert("value".into(), json!(t.value));
            map.insert(
                "text".into(),
                json!(crate::entities::text_support::resolve_dxf_special_chars(
                    &t.value
                )),
            );
            map.insert("position".into(), v3(t.insertion_point));
            map.insert("height".into(), json!(t.height));
        }
        E::MText(t) => {
            map.insert("value".into(), json!(t.value));
            map.insert(
                "text".into(),
                json!(
                    document::entities::mtext_format::parse_mtext(&t.value, true).to_plain_text()
                ),
            );
            map.insert("position".into(), v3(t.insertion_point));
            map.insert("height".into(), json!(t.height));
        }
        E::LwPolyline(pl) => {
            let pts: Vec<Value> = pl
                .vertices
                .iter()
                .map(|v| json!([v.location.x, v.location.y]))
                .collect();
            map.insert("vertices".into(), json!(pts));
        }
        E::Insert(ins) => insert_reference(map, ins),
        E::MultiLeader(multileader) => insert_leaders(map, multileader),
        E::Dimension(dimension) => {
            map.insert("measurement".into(), json!(dimension.measurement()));
            map.insert("style".into(), json!(dimension.base().style_name));
            // A text override replaces the measured value in the display;
            // reporting it lets a caller tell an edited dimension from a
            // plain one without reading the entity record.
            let text = &dimension.base().text;
            if !text.is_empty() {
                map.insert(
                    "text".into(),
                    json!(crate::entities::text_support::resolve_dxf_special_chars(
                        text
                    )),
                );
            }
        }
        E::Hatch(hatch) => insert_boundary(map, hatch),
        // A civil object names its class; a COGO point gives its number,
        // name, description and location (it has no geometry record of its
        // own to read them from).
        E::Extended(x) => insert_civil_object(map, document, x),
        _ => {}
    }
}

/// The world bounds of `e` and its whole record.
fn insert_bounds_and_properties(
    map: &mut serde_json::Map<String, Value>,
    document: &document::Document,
    e: &document::EntityType,
) {
    use document::EntityType as E;
    let (mut min, mut max) = crate::scene::convert::tess::entity_bounds_in(document, e);
    // Text bounds come from the shaped glyphs, and some paths leave the
    // width degenerate (a vertical segment at the insertion point).
    // Widen with the same heuristic the clients fall back to, so
    // region filters on `bounds` stay usable; the raw tess bounds
    // elsewhere (quadtree, hit-testing) are untouched.
    let text = match e {
        E::Text(t) => Some((t.value.as_str(), t.height, t.insertion_point.x)),
        E::MText(t) => Some((t.value.as_str(), t.height, t.insertion_point.x)),
        _ => None,
    };
    if let Some((content, height, x)) = text.filter(|_| max[0] <= min[0]) {
        let width = (height.abs() * 0.8 * content.chars().count() as f64).max(1.0);
        min[0] = x;
        max[0] = x + width;
    }
    map.insert("bounds".into(), json!({ "min": min, "max": max }));
    if let Ok(Value::Object(wrapper)) = serde_json::to_value(e) {
        if let Some((_, properties)) = wrapper.into_iter().next() {
            map.insert("properties".into(), properties);
        }
    }
}

/// A block reference: its block, its place and its attributes.
fn insert_reference(map: &mut serde_json::Map<String, Value>, ins: &document::entities::Insert) {
    map.insert("block".into(), json!(ins.block_name));
    map.insert("position".into(), v3(ins.insert_point));
    map.insert("scale".into(), json!([ins.x_scale(), ins.y_scale(), ins.z_scale()]));
    map.insert("rotation_deg".into(), json!(ins.rotation.to_degrees()));
    let attributes: serde_json::Map<String, Value> = ins
        .attributes
        .iter()
        .map(|attribute| (attribute.tag.clone(), json!(attribute.value)))
        .collect();
    map.insert("attributes".into(), Value::Object(attributes));
    // An attribute reference carries its own baked position, its own
    // rotation with the insert's already composed in, and a height the
    // insert's scale has reached, so the read reports each child as it
    // stands rather than collapsing the list to a tag and a value.
    // `children` is taken: it names a definition's member entities.
    let children: Vec<Value> = ins
        .attributes
        .iter()
        .map(|attribute| {
            json!({
                "tag": attribute.tag,
                "value": attribute.value,
                "position": v3(attribute.insertion_point),
                "rotation": attribute.rotation,
                "height": attribute.height,
                "normal": v3(attribute.normal),
            })
        })
        .collect();
    map.insert("attribute_children".into(), Value::Array(children));
}

/// The leader lines of a multileader.
fn insert_leaders(
    map: &mut serde_json::Map<String, Value>,
    multileader: &document::entities::MultiLeader,
) {
    let leaders: Vec<Value> = multileader
        .context
        .leader_roots
        .iter()
        .flat_map(|root| {
            root.lines.iter().map(move |line| {
                json!({
                    "index": line.index,
                    "root": root.leader_index,
                    "points": line.points.iter().map(|point| v3(*point)).collect::<Vec<_>>(),
                })
            })
        })
        .collect();
    map.insert("leader_count".into(), json!(leaders.len()));
    map.insert("leaders".into(), json!(leaders));
}

/// Flattened first-loop boundary (world XY) so clients do not have to
/// dig through the serialized path/edge structures.
fn insert_boundary(map: &mut serde_json::Map<String, Value>, hatch: &document::entities::Hatch) {
    if let Some(path) = hatch.paths.first() {
        let loops: Vec<Value> = path
            .edges
            .iter()
            .filter_map(|edge| match edge {
                document::entities::BoundaryEdge::Polyline(polyline) => Some(json!(
                    polyline
                        .vertices
                        .iter()
                        .map(|v| [v.x, v.y])
                        .collect::<Vec<_>>()
                )),
                _ => None,
            })
            .collect();
        if !loops.is_empty() {
            map.insert("boundary".into(), json!(loops));
        }
    }
}

/// The class of a civil object, and what a COGO point says of itself.
fn insert_civil_object(
    map: &mut serde_json::Map<String, Value>,
    document: &document::Document,
    x: &document::entities::ExtendedEntity,
) {
    if let Some((_, a)) = x.data.toolset_record() {
        map.insert("class".into(), json!(a.dxf_name));
        let number = (a.dxf_name == "AECC_COGO_POINT")
            .then(|| a.cogo_point_number())
            .flatten();
        if let Some(n) = number {
            map.insert("number".into(), json!(n));
            let points = document::classes::aec::civil::cogo_points(document);
            if let Some(p) = points.into_iter().find(|p| p.number == n) {
                map.insert("name".into(), json!(p.name));
                map.insert("description".into(), json!(p.description));
                // A point without an elevation reports none.
                let z = (p.position.z > document::classes::aec::civil::NO_ELEVATION * 0.5).then_some(p.position.z);
                map.insert("position".into(), json!([p.position.x, p.position.y, z]));
            }
        }
    }
}

pub(super) fn request_handle(value: &Value) -> Option<document::Handle> {
    value
        .as_str()
        .and_then(|value| {
            let value = value
                .strip_prefix("0x")
                .or_else(|| value.strip_prefix("0X"))
                .unwrap_or(value);
            u64::from_str_radix(value, 16).ok()
        })
        .map(document::Handle::new)
}

/// What a save to one target would lose: unsupported passthrough records and
/// MTEXT data the DWG/DXF writer cannot store there. Either needs `allow_lossy`.
pub(super) struct SaveLosses {
    pub dropped: usize,
    pub records: Vec<crate::io::DroppedRecord>,
    pub mtext: Vec<(crate::io::MTextTargetLoss, usize)>,
}

impl SaveLosses {
    pub fn of(doc: &document::Document, version: document::DxfVersion, is_dxf: bool) -> Self {
        let records = crate::io::dropped_on_save(doc, version, is_dxf);
        Self {
            dropped: records.len(),
            records,
            mtext: crate::io::mtext_losses_on_save(doc, version, is_dxf),
        }
    }

    pub fn lossless(&self) -> bool {
        self.dropped == 0 && self.mtext.is_empty()
    }

    /// `[{"feature":"columns","objects":1}, …]` for the reply.
    pub fn mtext_json(&self) -> Value {
        self.mtext
            .iter()
            .map(|(loss, objects)| json!({"feature": loss.key(), "objects": objects}))
            .collect()
    }

    /// `[{"type":"SAMPLE_CONFIG","handle":"2A"}, …]` for the reply.
    pub fn records_json(&self) -> Value {
        self.records
            .iter()
            .map(|record| {
                json!({"type": record.kind, "handle": format!("{:X}", record.handle.value())})
            })
            .collect()
    }

    /// The records by type and handle, the first ten of them.
    fn records_text(&self) -> String {
        let mut names: Vec<String> = self.records.iter().take(10).map(ToString::to_string).collect();
        if self.records.len() > names.len() {
            names.push("...".to_owned());
        }
        names.join(", ")
    }

    /// The refusal text without `allow_lossy`, starting lowercase; the
    /// record-only wording is unchanged for drawings without MTEXT losses.
    pub fn refusal(&self) -> String {
        let mut parts = Vec::new();
        if self.dropped > 0 {
            parts.push(format!("{} unsupported record(s) ({})", self.dropped, self.records_text()));
        }
        if !self.mtext.is_empty() {
            let features: Vec<_> = self
                .mtext
                .iter()
                .map(|(loss, objects)| format!("{} on {objects} MTEXT object(s)", loss.key()))
                .collect();
            parts.push(format!("MTEXT data ({})", features.join(", ")));
        }
        format!(
            "conversion would drop {}; set allow_lossy=true to acknowledge",
            parts.join(" and ")
        )
    }
}

pub(super) fn requested_save_target(
    req: &Value,
    default_version: document::DxfVersion,
    default_is_dxf: bool,
    path: Option<&std::path::Path>,
) -> Result<(document::DxfVersion, bool), String> {
    let version = match req["target_version"].as_str() {
        Some(value) => crate::io::parse_target_version(value)?,
        None => default_version,
    };
    let extension = path
        .and_then(std::path::Path::extension)
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    let path_format = match extension.as_deref() {
        Some("dxf") => Some("dxf"),
        // A template and a standards file are written as DWG data.
        Some("dwg" | "dwt" | "dws") => Some("dwg"),
        _ => None,
    };
    let requested_format = match req["target_format"].as_str() {
        Some(value) if value.eq_ignore_ascii_case("dxf") => Some("dxf"),
        Some(value) if value.eq_ignore_ascii_case("dwg") => Some("dwg"),
        Some(value) => {
            return Err(format!(
                "unsupported target format {value:?}; use dwg or dxf"
            ));
        }
        None => None,
    };
    if let (Some(requested), Some(held)) = (requested_format, path_format) {
        if requested != held {
            return Err(format!(
                "target_format {requested:?} conflicts with output extension .{}",
                extension.as_deref().unwrap_or_default()
            ));
        }
    }
    let is_dxf = requested_format
        .or(path_format)
        .map_or(default_is_dxf, |value| value == "dxf");
    Ok((version, is_dxf))
}

impl OpenCADStudio {
    /// A headless session. `read_only` is the `--read-only` launch flag,
    /// which the GUI takes from its startup config instead. (#1928)
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn new_headless(read_only: bool) -> Self {
        let mut app = Self::new();
        app.lifecycle.read_only = read_only;
        app.lifecycle.headless = true;
        crate::sys::disable_file_dialogs();
        app.control.enabled = true;
        app
    }

    /// The refusal every automation write of the drawing gives in a
    /// `--read-only` session, matching the GUI's SAVE / SAVEAS / SAVEALL.
    pub(super) fn read_only_save_refusal(&self) -> Option<Value> {
        self.lifecycle.read_only.then(|| {
            json!({
                "ok": false,
                "status": "failed",
                "code": "read_only",
                "error": "Read-only session (--read-only): saving is disabled.",
            })
        })
    }

    /// Serve what plugins posted from their worker threads since the last
    /// request; the window's timer does this in the GUI.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pump_plugin_requests(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = self.update(super::Message::Platform(PlatformMsg::DrainPluginRequests));
        }
    }

    /// Handle one JSON request line and return the JSON response.
    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub(crate) fn automation_op(&mut self, line: &str) -> Value {
        // A test build checks that a change of the drawing has an undo step.
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let undo_guard = super::update::undo_record_guard::begin_request(
            self,
            "automation",
            &serde_json::from_str::<Value>(line).unwrap_or(Value::Null),
        );
        let response = self.automation_op_unguarded(line);
        #[cfg(all(test, not(target_arch = "wasm32")))]
        super::update::undo_record_guard::end(self, undo_guard);
        response
    }

    #[cfg(any(test, not(target_arch = "wasm32")))]
    fn automation_op_unguarded(&mut self, line: &str) -> Value {
        // The plugin pump exists only on native targets (the plugins are
        // native processes); on wasm this is a no-op.
        #[cfg(not(target_arch = "wasm32"))]
        self.pump_plugin_requests();
        if let Ok(req) = serde_json::from_str::<Value>(line) {
            if req["protocol"].is_number() {
                let id = req["request_id"].clone();
                let (response, task) = self.control_request(req);
                if let Err(error) = self.drive_headless_task(task) {
                    return err(error);
                }
                if matches!(response["status"].as_str(), Some("accepted" | "running")) {
                    return self
                        .control_request(json!({"op":"operation","request_id":id}))
                        .0;
                }
                return response;
            }
        }
        let res = self.automation_op_inner(line);
        // Most automation ops mutate `Scene::selected` directly rather than
        // going through `update()` (`select` calls `deselect_all` /
        // `select_entity`, and `run` can erase the selected entities), so the
        // selection check has to run on this path too.
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_selection_changed();
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_document_changed();
        #[cfg(not(target_arch = "wasm32"))]
        self.publish_command_state();
        // The `new` / `open` / template ops replace a tab's whole document;
        // announce it on the same post-op boundary (API v9).
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_document_opened();
        res
    }

    pub(super) fn automation_op_inner(&mut self, line: &str) -> Value {
        let req: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return err(format!("invalid JSON: {e}")),
        };
        let op = req["op"].as_str().unwrap_or("");
        let is_query = matches!(
            op,
            "state"
                | "hello"
                | "operation"
                | "events"
                | "commands"
                | "properties"
                | "measure"
                | "snap"
                | "grips"
                | "query"
                | "civil_station_offset"
                | "civil_surface_stats"
                | "list_objects"
                | "get_object"
                | "records"
                | "record_schema"
                | "capabilities"
                | "tools"
                | "entities"
                | "audit"
                | "layers"
                | "layouts"
                | "xrefs"
                | "ifc_elements"
                | "ifc_semantics"
                | "page_setup_get"
                | "header"
                | "history"
                | "xdata_get"
                | "get_selection"
                | "text_search"
                | "text_audit"
                | "blocks"
                | "block_instances"
                | "cad_get_blocks"
                | "cad_extract_block_instances"
                | "keytips"
                | "plugins"
                | "cui"
                | "plugin_panels"
                | "plugin_ops"
                | "plugin_commands"
                | "plugin_wait"
        );
        if !is_query && !self.control.enabled {
            return json!({
                "ok": false,
                "status": "failed",
                "code": "disabled",
                "error": "Automation is stopped. Enable it in OCS.",
            });
        }
        match op {
            "new" => self.op_new(&req),
            #[cfg(not(target_arch = "wasm32"))]
            "open" => self.op_open(&req),
            #[cfg(target_arch = "wasm32")]
            "open" => err("open: use the browser file action"),
            "run" => self.op_run(&req),
            "entities" => self.entity_summary(),
            "audit" => self.document_audit(&req),
            "query" => self.entity_query(self.active_tab, &req),
            "civil_station_offset" => crate::app::civil_query::civil_station_offset(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "civil_surface_stats" => crate::app::civil_query::civil_surface_stats(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "civil_surface_mesh" => crate::app::civil_query::civil_surface_mesh(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "list_objects" => crate::app::objects_query::list_objects(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "get_object" => crate::app::objects_query::get_object(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "text_search" => self.automation_text_search(&req),
            "text_audit" => self.automation_text_audit(&req),
            "text_replace" => self.automation_text_replace(&req),
            "blocks" | "block_instances" | "cad_get_blocks" | "cad_extract_block_instances" => {
                self.automation_blocks(&req)
            }
            "records" => self.record_query(&req),
            "record_schema" => self.record_schema(&req),
            "capabilities" => self.record_capabilities(),
            "layouts" => layout_listing(&self.tabs[self.active_tab].scene),
            "xrefs" => self.control_xrefs(&req),
            "ifc_elements" => self.control_ifc_elements(&req),
            "ifc_semantics" => self.control_ifc_semantics(&req),
            "page_setup_get" => page_setup_read(
                &self.tabs[self.active_tab].scene,
                req["layout"].as_str().unwrap_or(""),
            )
            .unwrap_or_else(|error| error),
            "layers" => self.op_layers(&req),
            "header" => {
                let h = &self.tabs[self.active_tab].scene.session.document.header;
                json!({
                    "ok": true,
                    "current_layer": h.current_layer_name,
                    "current_text_style": h.current_text_style_name,
                    "insertion_units": h.insertion_units,
                    "pdmode": h.point_display_mode,
                    "pdsize": h.point_display_size,
                    "ltscale": h.linetype_scale,
                    "annotation_scale_value": h.annotation_scale_value,
                })
            }
            "undo" => {
                let _ = self.update(super::Message::History(HistoryMsg::Undo));
                self.entity_summary()
            }
            "redo" => {
                let _ = self.update(super::Message::History(HistoryMsg::Redo));
                self.entity_summary()
            }
            "select" => self.op_select(&req),
            "save" => self.op_save(&req),
            "plugin_panels" => self.plugin_panels_read(&req),
            "plugin_ops" => self.plugin_ops_read(),
            // The declared-command reads and run (S07) need the plugin
            // process surface, which the web build has none of.
            #[cfg(not(target_arch = "wasm32"))]
            "plugin_commands" => self.plugin_commands_read(),
            #[cfg(not(target_arch = "wasm32"))]
            "plugin_wait" => self.plugin_wait(&req),
            #[cfg(not(target_arch = "wasm32"))]
            "plugin_command" => self.plugin_command_run(&req),
            "plugin_panel_action" => self.plugin_panel_action(&req),
            "" => err("missing \"op\""),
            other => err(format!("unknown op: {other}")),
        }
    }

    /// Starts an empty document, or one from a template.
    fn op_new(&mut self, req: &Value) -> Value {
        if self.tabs[self.active_tab].block_test.is_some() {
            return err("Close Test Block before replacing the drawing.");
        }
        if self.tabs[self.active_tab].block_edit_history.is_some() {
            return err("Close the block editor before replacing the drawing.");
        }
        if let Some(template) = req["template"].as_str() {
            match self.apply_template(template) {
                Ok(purged) => purged,
                Err(error) => return error,
            };
            let mut summary = self.entity_summary();
            if let Some(obj) = summary.as_object_mut() {
                obj.insert("template".into(), json!(template));
                obj.insert("purged".into(), json!(()));
            }
            return summary;
        }
        let i = self.active_tab;
        self.tabs[i].scene.reset_to_new_drawing();
        self.tabs[i].reset_automated_drawing_references();
        self.tabs[i].scene.models.material_base_dir = None;
        self.tabs[i].current_path = None;
        // The headless session starts on the welcome (Start) tab, which
        // blocks drawing commands; turn it into a real drawing.
        self.tabs[i].is_start = false;
        // A fresh document became resident (API v9): the post-op
        // boundary announces `DocumentOpened`.
        self.tabs[i].note_document_loaded(None);
        self.entity_summary()
    }

    /// Loads a drawing.
    #[cfg(not(target_arch = "wasm32"))]
    fn op_open(&mut self, req: &Value) -> Value {
        if self.tabs[self.active_tab].block_test.is_some() {
            return err("Close Test Block before replacing the drawing.");
        }
        if self.tabs[self.active_tab].block_edit_history.is_some() {
            return err("Close the block editor before replacing the drawing.");
        }
        let Some(path) = req["path"].as_str() else {
            return err("open: missing \"path\"");
        };
        let path_buf = PathBuf::from(path);
        crate::servers::allow_chosen(&path_buf);
        let bytes = match self.read_drawing(&path_buf) {
            Ok(b) => b,
            Err(e) => return err(format!("open: {e}")),
        };
        match crate::io::load_bytes_finalized(&path_buf, bytes) {
            Ok(doc) => {
                let i = self.active_tab;
                self.tabs[i].scene.clear();
                self.tabs[i].scene.session.document = doc;
                self.tabs[i].reset_automated_drawing_references();
                self.tabs[i].scene.sync_annotation_scale_from_header();
                self.tabs[i].scene.bump_layout_epoch();
                self.tabs[i].scene.bump_scale_epoch();
                self.tabs[i].scene.bump_ucs_epoch();
                self.tabs[i].scene.load_named_parameters_from_document();
                self.tabs[i]
                    .scene
                    .load_parametric_constraints_from_document();
                self.tabs[i].scene.models.material_base_dir = path_buf.parent().map(PathBuf::from);
                crate::app::style_ops::ensure_standard_styles(
                    &mut self.tabs[i].scene.session.document,
                );
                self.tabs[i].adopt_saved_ucs_on_open();
                self.tabs[i].current_path = Some(path_buf);
                self.tabs[i].is_start = false;
                // As the GUI open does: save stamps ORTHOMODE / OSMODE
                // back from the app state.
                self.adopt_header_sysvars(i);
                self.tabs[i].scene.rebuild_derived_caches();
                // Show it as it was saved, as the GUI open does. A save
                // writes the layout, its view and the entered viewport.
                self.open_saved_layout(i);
                self.tabs[i].scene.restore_saved_camera();
                self.adopt_view_display(i);
                if let Some(viewport) = self.tabs[i].scene.saved_entered_viewport() {
                    let _ = self.update(Message::Space(crate::ui::messages::SpaceMsg::EnterViewport(viewport)));
                }
                // The opened document settled (API v9): the post-op
                // boundary announces `DocumentOpened` once for this load.
                self.tabs[i].note_document_loaded(None);
                // DXEVAL: an open through automation compares the
                // extraction tables as an open from the GUI does.
                let _ = self.evaluate_extraction_tables(
                    i,
                    crate::app::commands::extraction_eval::EVENT_OPEN,
                    None,
                );
                self.report_refused_servers(i);
                // What the reader could not read: a drawing that opened
                // damaged must not pass for a whole one (#5814).
                let damage: Vec<String> = self.tabs[i]
                    .scene
                    .session
                    .document
                    .notifications
                    .iter()
                    .filter(|n| n.notification_type == document::notification::NotificationType::Error)
                    .map(|n| n.message.clone())
                    .collect();
                for message in &damage {
                    self.command_line.push_error(message);
                }
                let mut summary = self.entity_summary();
                if !damage.is_empty() {
                    summary["recovered"] = json!(true);
                    summary["read_errors"] = json!(damage);
                }
                summary
            }
            Err(e) => err(format!("open: {e}")),
        }
    }

    /// Runs a command line.
    fn op_run(&mut self, req: &Value) -> Value {
        let cmd = req["cmd"].as_str().unwrap_or("").to_string();
        if cmd.is_empty() {
            return err("run: missing \"cmd\"");
        }
        let i = self.active_tab;
        let before = self.tabs[i].scene.session.document.entities().count();
        let error_revision = self.command_line.error_revision;
        // Surfaces that are already open belong to an earlier line (or
        // another tab, or startup). Only what *this* line left open is
        // reported as a blocker, otherwise a finished command would keep
        // answering `waiting_input` because of someone else's editor and
        // a caller polling for `completed` would never get there.
        let editor_before = self.text_inline.is_some();
        let mtext_before = self.mtext_editor.is_some();
        let modal_before = self.active_modal.is_some();
        if let Err(error) = self.run_headless(&cmd) {
            return err(error);
        }
        if self.command_line.error_revision != error_revision {
            return err(self.command_line.last_error.clone().unwrap_or_default());
        }
        let i = self.active_tab;
        let after = self.tabs[i].scene.session.document.entities().count();
        // A command can finish with an interactive surface still open:
        // the in-place text editor (the `TEXT` content step), the MTEXT
        // editor, or a modal. Reporting `completed` there hides the fact
        // that nothing was committed, so reuse the `waiting_input`
        // vocabulary and name the blocker.
        let blocked_by: Option<String> = if self.tabs[i].active_cmd.is_some() {
            Some("command".to_string())
        } else if let (false, Some(modal)) = (modal_before, self.active_modal.as_ref()) {
            Some(format!("modal:{modal:?}"))
        } else if !editor_before && self.text_inline.is_some() {
            Some("text_editor".to_string())
        } else if !mtext_before && self.mtext_editor.is_some() {
            Some("mtext_editor".to_string())
        } else {
            None
        };
        json!({
            "ok": true,
            "cmd": cmd,
            "status": if blocked_by.is_some() { "waiting_input" } else { "completed" },
            "blocked_by": blocked_by,
            "entities": after,
            "added": after as i64 - before as i64,
            // Tokens no prompt ever asked for: leftover input is
            // reported rather than dropped on the floor.
            "unconsumed": self.command_line.unconsumed.clone(),
        })
    }

    /// The layer table.
    fn op_layers(&self, req: &Value) -> Value {
        let i = self.active_tab;
        let offset = req["offset"].as_u64().unwrap_or(0) as usize;
        let limit = req["limit"].as_u64().unwrap_or(1000).min(10_000) as usize;
        let count = self.tabs[i].scene.session.document.layers.iter().count();
        let layers: Vec<Value> = self.tabs[i]
            .scene
            .session.document
            .layers
            .iter()
            .skip(offset)
            .take(limit)
            .map(|l| {
                let mut o = json!({
                    "name": l.name,
                    "off": l.is_off(),
                    "frozen": l.is_frozen(),
                    "locked": l.is_locked(),
                    "plottable": l.is_plottable,
                    "transparency": (l.transparency.as_percent() * 100.0).round() as u64,
                    "description": l.description,
                    "linetype": l.line_type,
                    "plot_style": l.plot_style,
                });
                if let Some(aci) = l.color.index() {
                    o["color"] = json!(aci);
                }
                if let Some((r, g, b)) = l.color.rgb() {
                    o["rgb"] = json!([r, g, b]);
                }
                o
            })
            .collect();
        json!({
            "ok": true,
            "current": self.tabs[i].scene.session.document.header.current_layer_name,
            "count": count,
            "next_offset": (offset + layers.len() < count).then_some(offset + layers.len()),
            "layers": layers,
        })
    }

    /// Sets, adds to or clears the selection.
    fn op_select(&mut self, req: &Value) -> Value {
        let i = self.active_tab;
        // By explicit handles (hex, as returned by `query`). An entity
        // inside a block definition is not selectable on its own,
        // except in the definition the editor has open.
        let explicit: Vec<document::Handle> = req["handles"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|h| h.as_str())
                    .filter_map(|h| {
                        let h = h
                            .strip_prefix("0x")
                            .or_else(|| h.strip_prefix("0X"))
                            .unwrap_or(h);
                        u64::from_str_radix(h, 16).ok().map(document::Handle::new)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let scene = &self.tabs[i].scene;
        let inside = definition_members(&scene.session.document);
        // The definition open in the editor is the space being
        // authored: its children are selectable there, like a pick in
        // the viewport. Membership is the record's own list, so a
        // child whose stored owner is null is still recognised, and
        // every other definition's children stay out of reach.
        let editing: std::collections::HashSet<document::Handle> = scene
            .block_edit.block_edit_block
            .map_or_else(Default::default, |definition| {
                scene
                    .session.document
                    .block_records
                    .iter()
                    .find(|record| record.handle == definition)
                    .map(|record| record.entity_handles.iter().copied().collect())
                    .unwrap_or_default()
            });
        let refused: Vec<String> = explicit
            .iter()
            .filter(|h| inside.contains(h) && !editing.contains(h))
            .map(|h| format!("{:X}", h.value()))
            .collect();
        if !refused.is_empty() {
            return err(format!(
                "select: inside a block definition, not selectable: {}",
                refused.join(", ")
            ));
        }
        self.tabs[i].scene.session.deselect_all();
        for h in explicit {
            self.tabs[i].scene.select_entity(h, false);
        }
        // Or by a window / crossing box in world XY, through the
        // viewport's own box test.
        if let Some(window) = req["window"].as_array() {
            let corner = |index: usize| window.get(index).and_then(Value::as_f64);
            let (Some(x1), Some(y1), Some(x2), Some(y2)) =
                (corner(0), corner(1), corner(2), corner(3))
            else {
                return err("select: window needs [x1, y1, x2, y2]");
            };
            let crossing = req["crossing"].as_bool().unwrap_or(false);
            let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
            // Like a pointer selection, project and pick in the same
            // pane. In MSPACE the sheet camera sees paper coordinates.
            let scene = &self.tabs[i].scene;
            let (edit_cam, tile) = match scene.viewport_edit_frame((vw, vh)) {
                Some((camera, rect)) => (Some(camera), rect),
                None => (None, scene.active_model_tile_bounds(vw, vh)),
            };
            let bounds = iced::Rectangle {
                width: tile.width,
                height: tile.height,
                ..iced::Rectangle::default()
            };
            let screen = |x: f64, y: f64| {
                let point = glam::DVec3::new(x, y, 0.0);
                match &edit_cam {
                    Some(camera) => camera.project(point, bounds),
                    None => scene.view_state.camera.borrow().project(point, bounds),
                }
            };
            let (Some(a), Some(p)) = (screen(x1, y1), screen(x2, y2)) else {
                return err("select: the window is not in view");
            };
            let (mut handles, _) = self.box_selection_handles(
                i,
                &edit_cam,
                bounds,
                iced::Point::new(a.x, a.y),
                iced::Point::new(p.x, p.y),
                crossing,
            );
            handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
            self.tabs[i].scene.select_entities(&handles);
            self.tabs[i].scene.expand_selection_for_groups(&handles);
        }
        // Or by type / layer.
        let type_filter = req["type"].as_str();
        let layer_filter = req["layer"].as_str();
        if type_filter.is_some() || layer_filter.is_some() {
            // Only what the current space draws: an entity inside a
            // block definition is not selectable on its own.
            let scene = &self.tabs[i].scene;
            let space = scene.current_layout_block_handle_pub();
            let listed: std::collections::HashSet<document::Handle> = scene
                .session.document
                .block_records
                .iter()
                .find(|record| record.handle == space)
                .map(|record| record.entity_handles.iter().copied().collect())
                .unwrap_or_default();
            let handles: Vec<document::Handle> = scene
                .session.document
                .entities()
                .filter(|e| {
                    e.common().owner_handle == space || listed.contains(&e.common().handle)
                })
                .filter(|e| type_filter.is_none_or(|t| entity_type_matches(e, t)))
                .filter(|e| layer_filter.is_none_or(|l| e.common().layer == l))
                .map(|e| e.common().handle)
                .collect();
            for h in handles {
                self.tabs[i].scene.select_entity(h, false);
            }
        }
        json!({ "ok": true, "selected": self.tabs[i].scene.selected_entities().len() })
    }

    /// Writes the document.
    fn op_save(&mut self, req: &Value) -> Value {
        if let Some(refusal) = self.read_only_save_refusal() {
            return refusal;
        }
        if self.tabs[self.active_tab].block_test.is_some() {
            return err("Test Block is temporary and cannot be saved.");
        }
        let i = self.active_tab;
        let path = req["path"]
            .as_str()
            .map(PathBuf::from)
            .or_else(|| self.tabs[i].current_path.clone());
        let Some(path) = path else {
            return err("save: no \"path\" and the document has none");
        };
        if let Some(session) = &self.tabs[i].ifccad_session {
            if let Err(error) = session.check_destination(
                &self.tabs[i].scene.session.document,
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or_default(),
            ) {
                return err(format!("save: {error}"));
            }
        }
        // A .dwt target is written as DWG bytes through a hidden
        // scratch file and renamed afterwards — DWT is a DWG-family
        // file, and the plain io path keeps no locks on the scratch.
        let is_dwt = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dwt"));
        if let Some(file_name) = path.file_name().filter(|_| is_dwt) {
            let scratch =
                path.with_file_name(format!(".{}.tmp.dwg", file_name.to_string_lossy()));
            self.tabs[i].scene.update_fields(2, None);
            let document = self.tabs[i].document_for_save();
            if let Err(e) = crate::io::save(&document, &scratch) {
                return err(format!("save: {e}"));
            }
            if let Err(e) = std::fs::rename(&scratch, &path) {
                return err(format!("save: rename to .dwt failed: {e}"));
            }
            return json!({ "ok": true, "saved": path.to_string_lossy() });
        }
        let default_is_dxf = crate::io::source_is_dxf(
            self.tabs[i].current_path.as_deref(),
            &self.tabs[i].scene.session.document,
        );
        let (version, is_dxf) = match requested_save_target(
            req,
            self.tabs[i].scene.session.document.version,
            default_is_dxf,
            Some(&path),
        ) {
            Ok(target) => target,
            Err(error) => return err(format!("save: {error}")),
        };
        let losses = SaveLosses::of(&self.tabs[i].scene.session.document, version, is_dxf);
        let dropped = losses.dropped;
        if !losses.lossless() && req["allow_lossy"].as_bool() != Some(true) {
            return err(format!("save: {}", losses.refusal()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let result =
            self.save_tab_synchronously_protected_as(i, path.clone(), version, true, false);
        #[cfg(target_arch = "wasm32")]
        let result = crate::io::save(&self.tabs[i].scene.session.document, &path)
            .map_err(crate::io::SaveFailure::other);
        match result {
            Ok(()) => {
                json!({
                    "ok": true,
                    "saved": path.to_string_lossy(),
                    "target_format": if is_dxf { "dxf" } else { "dwg" },
                    "target_version": format!("{version:?}"),
                    "dropped_on_save": dropped,
                    "dropped_records": losses.records_json(),
                    "mtext_losses": losses.mtext_json(),
                })
            }
            Err(e) => err(format!("save: {e}")),
        }
    }

    /// Run a command line headlessly. Thin wrapper over the shared
    /// [`OpenCADStudio::run_one_command_line`] (see `cmd_result.rs`), which the
    /// GUI command line shares so both process `UCS Z 90` / `LINE 0,0 10,10` /
    /// `PDMODE 3` identically. A caller sends one command per call, so words
    /// the command did not ask for stay unconsumed rather than starting the
    /// next command.
    fn run_headless(&mut self, cmd: &str) -> Result<(), String> {
        let task = self.run_one_command_line(cmd);
        self.drive_headless_task(task)
    }

    pub(super) fn drive_headless_task(
        &mut self,
        task: iced::Task<super::Message>,
    ) -> Result<(), String> {
        // Driven here to the end, a plugin command cannot wait for the
        // window to draw: nothing in it defers, and one the line that made
        // `task` already deferred goes on at once (#3650).
        let pass = std::mem::replace(&mut self.plugins.plugin_frame_pass, true);
        self.on_plugin_frame_drawn();
        #[cfg(not(target_arch = "wasm32"))]
        let task = iced::Task::batch([task, self.take_plugin_embed_picture_tasks()]);
        let driven = self.drive_headless_task_to_end(task);
        self.plugins.plugin_frame_pass = pass;
        driven
    }

    fn drive_headless_task_to_end(
        &mut self,
        task: iced::Task<super::Message>,
    ) -> Result<(), String> {
        use iced::futures::StreamExt;
        let mut streams = Vec::new();
        let mut refused = None;
        if let Some(stream) = iced_runtime::task::into_stream(task) {
            streams.push(stream);
        }
        while let Some(stream) = streams.last_mut() {
            match iced::futures::executor::block_on(stream.next()) {
                Some(iced_runtime::Action::Output(message)) => {
                    let next = self.update(message);
                    if let Some(stream) = iced_runtime::task::into_stream(next) {
                        streams.push(stream);
                    }
                }
                Some(iced_runtime::Action::Widget(_))
                | Some(iced_runtime::Action::Tick)
                | Some(iced_runtime::Action::Reload)
                // Raising a window is for the person at the screen.
                | Some(iced_runtime::Action::Window(
                    iced_runtime::window::Action::GainFocus(_)
                    | iced_runtime::window::Action::RequestUserAttention(..),
                )) => {}
                // The rest still runs: a request settles in its last message,
                // and one that never settled kept the session busy.
                Some(action) => {
                    refused
                        .get_or_insert_with(|| format!("GUI runtime required for {action:?}"));
                }
                None => {
                    streams.pop();
                }
            }
        }
        self.finish_all_pending_history();
        // The command that asked for a file ended as if it was cancelled.
        if crate::sys::take_file_dialog_refused() {
            self.command_line.push_error(
                "This session has no window to pick a file in: give the command a file path.",
            );
        }
        refused.map_or(Ok(()), Err)
    }

    /// Count of entities in the active document, total and by type.
    fn entity_summary(&self) -> Value {
        let i = self.active_tab;
        let mut by_type: std::collections::BTreeMap<String, u64> = Default::default();
        let mut total = 0u64;
        for e in self.tabs[i].scene.session.document.entities() {
            *by_type
                .entry(crate::entities::names::ui_name(e).to_string())
                .or_default() += 1;
            total += 1;
        }
        json!({ "ok": true, "total": total, "by_type": by_type })
    }
}

#[cfg(test)]
mod tests;

/// A file's format: "dxf", "dwg", or a converter's lowercase name.
pub(super) fn source_format(path: Option<&std::path::Path>, source_is_dxf: bool) -> String {
    let converter = path
        .and_then(std::path::Path::extension)
        .and_then(|ext| ocs_save::external_format(&ext.to_string_lossy()));
    match converter {
        Some(format) => format.name().to_ascii_lowercase(),
        None if source_is_dxf => "dxf".to_string(),
        None => "dwg".to_string(),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod mtext_loss_tests {
    use crate::app::OpenCADStudio;
    use document::{DxfVersion, EntityType};
    use serde_json::json;

    const OLD_DWG_LOSSES: &str =
        "MTEXT data (columns on 1 MTEXT object(s), box_height on 1 MTEXT object(s))";

    /// A tab holding one MTEXT with columns and a defined box height.
    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(1));
        app.active_tab = 1;
        let mut text = document::entities::MText::with_value(
            "rich",
            document::types::Vector3::new(0., 0., 0.),
        );
        text.column_data.column_type = 1;
        text.column_data.column_count = 2;
        text.rectangle_height = Some(30.);
        app.tabs[1]
            .scene
            .session.document
            .add_entity(EntityType::MText(Box::new(text)))
            .unwrap();
        app
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ocs_mtext_loss_{name}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_headless_save_needs_allow_lossy_for_mtext_losses() {
        let mut app = app();
        let dir = scratch("save");
        let old = dir.join("old.dwg");
        let req = |allow: bool| {
            json!({"op": "save", "path": old, "target_version": "2004", "allow_lossy": allow})
                .to_string()
        };
        let refused = app.automation_op(&req(false));
        assert_eq!(refused["ok"], false, "{refused}");
        let error = refused["error"].as_str().unwrap();
        assert!(error.starts_with("save: conversion would drop "), "{error}");
        assert!(error.contains(OLD_DWG_LOSSES), "{error}");
        assert!(!old.exists());
        let saved = app.automation_op(&req(true));
        assert_eq!(saved["ok"], true, "{saved}");
        assert_eq!(
            saved["mtext_losses"],
            json!([
                {"feature": "columns", "objects": 1},
                {"feature": "box_height", "objects": 1},
            ])
        );
        assert!(old.is_file());
        // DXF 2018 keeps everything: no acknowledgement needed.
        let dxf = app.automation_op(
            &json!({"op": "save", "path": dir.join("new.dxf"), "target_version": "2018"})
                .to_string(),
        );
        assert_eq!(dxf["ok"], true, "{dxf}");
        assert_eq!(dxf["mtext_losses"], json!([]));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_verified_save_and_the_audit_report_mtext_losses() {
        let mut app = app();
        let dir = scratch("verified");
        let path = dir.join("old.dwg");
        let req = |allow: bool| {
            json!({
                "path": path,
                "target_format": "dwg",
                "target_version": "2004",
                "allow_lossy": allow,
            })
        };
        let refused = app.save_verified_request(&req(false)).unwrap_err();
        assert_eq!(refused["code"], "lossy_conversion_not_acknowledged");
        assert!(refused["error"].as_str().unwrap().contains(OLD_DWG_LOSSES));
        assert_eq!(refused["mtext_losses"].as_array().map(Vec::len), Some(2));
        assert!(!path.exists());
        let mut audit_req = req(false);
        audit_req["op"] = "audit".into();
        let audit = app.automation_op(&audit_req.to_string());
        assert_eq!(audit["target"]["lossless"], false, "{audit}");
        assert_eq!(audit["target"]["dropped_on_save"], 0);
        assert_eq!(
            audit["target"]["mtext_losses"].as_array().map(Vec::len),
            Some(2)
        );
        let saved = app.save_verified_request(&req(true)).unwrap();
        assert_eq!(saved["verified"], true, "{saved}");
        assert_eq!(saved["mtext_losses"].as_array().map(Vec::len), Some(2));
        let modern = app
            .automation_op(r#"{"op": "audit", "target_format": "dwg", "target_version": "2018"}"#);
        assert_eq!(modern["target"]["lossless"], true, "{modern}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_control_save_refuses_without_allow_lossy() {
        let mut app = app();
        let dir = scratch("control");
        let path = dir.join("old.dwg");
        let mut call = |allow: bool| {
            let state = app.control_state();
            let req = json!({
                "op": "save",
                "path": path,
                "target_version": "2004",
                "allow_lossy": allow,
                "protocol": 1,
                "document_id": state["document_id"],
                "revision": state["revision"],
                "client_id": "test",
                "request_id": format!("mtext-loss-{allow}"),
            });
            let (reply, task) = app.control_request(req);
            app.drive_headless_task(task).unwrap();
            reply
        };
        let refused = call(false);
        assert_eq!(
            refused["code"], "lossy_conversion_not_acknowledged",
            "{refused}"
        );
        let error = refused["error"].as_str().unwrap();
        assert!(error.starts_with("Conversion would drop "), "{error}");
        assert!(error.contains(OLD_DWG_LOSSES), "{error}");
        assert_eq!(refused["mtext_losses"].as_array().map(Vec::len), Some(2));
        assert!(!path.exists());
        let saved = call(true);
        assert_ne!(
            saved["code"], "lossy_conversion_not_acknowledged",
            "{saved}"
        );
        assert!(path.is_file(), "{saved}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_cli_export_to_an_older_target_needs_allow_lossy() {
        let app = app();
        let dir = scratch("cli");
        let input = dir.join("source.dwg");
        crate::io::save_as_version(&app.tabs[1].scene.session.document, &input, DxfVersion::AC1032)
            .unwrap();
        for name in ["old.dwg", "old.dxf"] {
            let old = dir.join(name);
            assert_eq!(
                super::export_headless(&input, &old, Some("2004"), false),
                3,
                "{name}"
            );
            assert!(!old.exists(), "{name}");
            assert_eq!(
                super::export_headless(&input, &old, Some("2004"), true),
                0,
                "{name}"
            );
            assert!(old.is_file(), "{name}");
        }
        let new = dir.join("new.dwg");
        assert_eq!(super::export_headless(&input, &new, Some("2018"), false), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_cli_export_leaves_out_what_a_converter_cannot_hold_with_allow_lossy() {
        let dir = scratch("cli-converter");
        let input = dir.join("source.dwg");
        let mut doc = document::Document::new();
        let line = document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(4.0, 3.0, 0.0),
        );
        doc.add_entity(document::EntityType::Line(line)).unwrap();
        let picture = document::entities::RasterImage::new(
            "photo.png",
            document::types::Vector3::ZERO,
            4.0,
            4.0,
        );
        doc.add_entity(document::EntityType::RasterImage(Box::new(picture))).unwrap();
        crate::io::save_as_version(&doc, &input, DxfVersion::AC1032).unwrap();

        let output = dir.join("drawing.ifcx");
        assert_eq!(super::export_headless(&input, &output, None, false), 3);
        assert!(!output.exists());
        assert_eq!(super::export_headless(&input, &output, None, true), 0);
        let written = crate::io::load_file(&output).unwrap();
        let kinds = |wanted: fn(&document::EntityType) -> bool| {
            written.entities().filter(|entity| wanted(entity)).count()
        };
        assert_eq!(kinds(|entity| matches!(entity, document::EntityType::Line(_))), 1);
        assert_eq!(kinds(|entity| matches!(entity, document::EntityType::RasterImage(_))), 0);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod type_name_tests {
    /// #2592: Objects By Type takes the names the node library shows.
    #[test]
    fn the_node_library_names_find_their_objects() {
        let xline = document::EntityType::XLine(Default::default());
        assert!(super::entity_type_matches(&xline, "Construction Line"));
        assert!(super::entity_type_matches(&xline, "XLine"));
        assert!(!super::entity_type_matches(&xline, "Line"));
        assert!(!super::entity_type_matches(&xline, "Object"));
    }

    fn civil_entity(dxf_name: &str) -> document::EntityType {
        document::EntityType::Extended(Box::new(document::entities::ExtendedEntity {
            common: document::entities::EntityCommon::new(),
            data: document::entities::ExtendedEntityData::Civil(
                document::classes::ToolsetEntity::from_parts(dxf_name, "", None),
            ),
        }))
    }

    /// R3.2: a civil entity is findable by its class name, not only as
    /// "Extended Entity" or through `where /data/Civil/dxf_name`.
    #[test]
    fn civil_class_names_find_extended_entities() {
        let alignment = civil_entity("AECC_ALIGNMENT");
        assert!(super::entity_type_matches(&alignment, "AECC_ALIGNMENT"));
        // Case-insensitive, like every other name comparison here.
        assert!(super::entity_type_matches(&alignment, "aecc_alignment"));
        // The registered-class arm reports its dxf_name through `class_name`
        // too; a class the query did not ask for still does not match.
        let point = civil_entity("AECC_COGO_POINT");
        assert!(super::entity_type_matches(&point, "AECC_COGO_POINT"));
        assert!(!super::entity_type_matches(&point, "AECC_ALIGNMENT"));
        assert!(!super::entity_type_matches(&alignment, "AECC_COGO_POINT"));
    }

    /// Existing behavior is untouched: the UI name still matches, and the
    /// "ENTITY" placeholder stays blacklisted.
    #[test]
    fn extended_entities_keep_their_ui_name_and_entity_blacklist() {
        let point = civil_entity("AECC_COGO_POINT");
        assert!(super::entity_type_matches(&point, "Extended Entity"));
        assert_eq!(crate::entities::names::ui_name(&point), "COGO Point");
        assert!(super::entity_type_matches(&point, "COGO Point"));
        assert!(!super::entity_type_matches(&point, "ENTITY"));
        // A native entity does not start matching civil class names.
        let line = document::EntityType::Line(Default::default());
        assert!(super::entity_type_matches(&line, "Line"));
        assert!(!super::entity_type_matches(&line, "AECC_ALIGNMENT"));
    }
}
