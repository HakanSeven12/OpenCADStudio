//! Entity-level automation operations — create, erase, transform, XData and
//! block-definition operations on the drawing database. All operations are atomic (one undo step), validate
//! every input before touching the document, and address entities by the
//! hexadecimal handles that `query`/`records` return.

use super::*;
use crate::command::EntityTransform;
use crate::entity_creation::{build_entity, deg_field, point_field};

type Parsed<T> = Result<T, Value>;

pub(super) fn hex_handles(req: &Value, key: &str) -> Parsed<Vec<document::Handle>> {
    let list = req[key]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            failure(
                "handles_required",
                format!("Supply a non-empty {key}:[…] list"),
            )
        })?;
    list.iter()
        .map(|v| {
            u64::from_str_radix(
                v.as_str()
                    .unwrap_or("")
                    .trim_start_matches("0x")
                    .trim_start_matches("0X"),
                16,
            )
            .map(document::Handle::new)
            .map_err(|_| {
                failure(
                    "invalid_handle",
                    format!("Expected a hexadecimal handle, got {v}"),
                )
            })
        })
        .collect()
}

/// Every handle must exist in the document; otherwise `entity_absent` naming
/// the missing ones so the caller can refresh instead of guessing.
pub(super) fn require_existing(
    document: &document::Document,
    handles: &[document::Handle],
) -> Parsed<()> {
    let missing: Vec<String> = handles
        .iter()
        .filter(|h| document.get_entity(**h).is_none())
        .map(|h| format!("{:X}", h.value()))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(failure(
            "entity_absent",
            format!("Handles not found: {}", missing.join(", ")),
        ))
    }
}

fn resolve_layer(
    document: &document::Document,
    value: &Value,
) -> Parsed<(String, Option<document::Handle>)> {
    let name = value
        .as_str()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| failure("invalid_layer", "layer must be a non-empty string"))?;
    let layer = document
        .layers
        .iter()
        .find(|layer| layer.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| failure("layer_missing", format!("Layer '{name}' does not exist")))?;
    Ok((
        layer.name.clone(),
        (!layer.handle.is_null()).then_some(layer.handle),
    ))
}

fn resolve_linetype(
    document: &document::Document,
    value: &Value,
) -> Parsed<(String, Option<document::Handle>)> {
    let name = value
        .as_str()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| failure("invalid_linetype", "linetype must be a non-empty string"))?;
    if name.eq_ignore_ascii_case("ByLayer") {
        return Ok(("ByLayer".to_string(), None));
    }
    if name.eq_ignore_ascii_case("ByBlock") {
        return Ok(("ByBlock".to_string(), None));
    }
    let linetype = document
        .line_types
        .iter()
        .find(|linetype| linetype.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            failure(
                "linetype_missing",
                format!("Linetype '{name}' does not exist"),
            )
        })?;
    Ok((
        linetype.name.clone(),
        (!linetype.handle.is_null()).then_some(linetype.handle),
    ))
}

fn parse_entities_set_color(value: &Value) -> Parsed<document::types::Color> {
    use document::types::Color;

    let invalid = || {
        failure(
            "invalid_color",
            "color must be ByLayer, ByBlock, an ACI integer 0..=256, {Index:N}, {Rgb:{r,g,b}} or {rgb:[r,g,b]}",
        )
    };
    if let Some(name) = value.as_str() {
        if name.eq_ignore_ascii_case("ByLayer") {
            return Ok(Color::ByLayer);
        }
        if name.eq_ignore_ascii_case("ByBlock") {
            return Ok(Color::ByBlock);
        }
        return Err(invalid());
    }
    if let Some(index) = value.as_i64() {
        return match index {
            0 => Ok(Color::ByBlock),
            1..=255 => Ok(Color::Index(index as u8)),
            256 => Ok(Color::ByLayer),
            _ => Err(invalid()),
        };
    }
    let Some(object) = value.as_object().filter(|object| object.len() == 1) else {
        return Err(invalid());
    };
    if let Some(index) = object.get("Index") {
        let Some(index) = index.as_u64() else {
            return Err(invalid());
        };
        return match index {
            0 => Ok(Color::ByBlock),
            1..=255 => Ok(Color::Index(index as u8)),
            256 => Ok(Color::ByLayer),
            _ => Err(invalid()),
        };
    }
    if let Some(rgb) = object.get("Rgb") {
        let Some(rgb) = rgb.as_object().filter(|rgb| rgb.len() == 3) else {
            return Err(invalid());
        };
        let component = |key: &str| {
            rgb.get(key)
                .and_then(Value::as_u64)
                .and_then(|component| u8::try_from(component).ok())
                .ok_or_else(invalid)
        };
        return Ok(Color::Rgb {
            r: component("r")?,
            g: component("g")?,
            b: component("b")?,
        });
    }
    if let Some(rgb) = object.get("rgb") {
        let Some(rgb) = rgb.as_array().filter(|rgb| rgb.len() == 3) else {
            return Err(invalid());
        };
        let mut components = [0u8; 3];
        for (slot, component) in components.iter_mut().zip(rgb) {
            *slot = component
                .as_u64()
                .and_then(|component| u8::try_from(component).ok())
                .ok_or_else(invalid)?;
        }
        return Ok(Color::Rgb {
            r: components[0],
            g: components[1],
            b: components[2],
        });
    }
    Err(invalid())
}

/// The entity definitions of `entities_file`, when the request names one.
fn entities_from_file(req: &Value) -> Parsed<Option<Vec<Value>>> {
    Ok(if let Some(path_val) = req.get("entities_file").filter(|v| !v.is_null()) {
        if req.get("entities").is_some_and(|v| !v.is_null()) {
            return Err(failure(
                "invalid_request",
                "Supply either entities or entities_file, not both",
            ));
        }
        let path = path_val
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                failure("invalid_request", "entities_file must be a non-empty string")
            })?;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            return Err(failure(
                "unsupported",
                "entities_file is not supported on wasm32",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let raw = std::fs::read_to_string(path).map_err(|e| {
                failure("read_failed", format!("Could not read entities_file '{path}': {e}"))
            })?;
            let parsed: Value = serde_json::from_str(&raw).map_err(|e| {
                failure("invalid_json", format!("Invalid JSON in entities_file '{path}': {e}"))
            })?;
            let arr = match parsed {
                Value::Array(arr) => arr,
                Value::Object(mut map) => map
                    .remove("entities")
                    .and_then(|v| match v {
                        Value::Array(arr) => Some(arr),
                        _ => None,
                    })
                    .ok_or_else(|| {
                        failure(
                            "invalid_json",
                            format!("entities_file '{path}' must be a JSON array or an object with an 'entities' array"),
                        )
                    })?,
                _ => {
                    return Err(failure(
                        "invalid_json",
                        format!("entities_file '{path}' must be a JSON array or an object with an 'entities' array"),
                    ));
                }
            };
            if arr.is_empty() {
                return Err(failure(
                    "entities_required",
                    "entities_file must contain at least one entity definition",
                ));
            }
            Some(arr)
        }
    } else {
        None
    })
}

/// Refuses a field `entities_set` does not know.
fn refuse_unknown_fields(object: &serde_json::Map<String, Value>) -> Parsed<()> {
    for key in object.keys() {
        if !matches!(
            key.as_str(),
            "handles"
                | "layer"
                | "color"
                | "linetype"
                | "linetype_scale"
                | "invisible"
                | "label"
                | "layout"
                | "op"
                | "request_id"
                | "document_id"
                | "revision"
                | "geometry_revision"
                | "camera_revision"
                | "selection"
                | "client_id"
                | "steps"
                | "protocol"
                | "session_id"
                | "token"
                | "active_only"
                // Batch binding resolution normally removes this key. The
                // core remains tolerant if a transport leaves it in place.
                | "bindings"
        ) {
            return Err(failure(
                "unknown_entity_field",
                format!("Unknown entities_set field '{key}'"),
            ));
        }
    }
    Ok(())
}

/// The properties `entities_set` writes. A field left out stays as it is.
struct CommonProperties {
    layer: Option<(String, Option<document::Handle>)>,
    color: Option<document::types::Color>,
    linetype: Option<(String, Option<document::Handle>)>,
    linetype_scale: Option<f64>,
    invisible: Option<bool>,
}

impl CommonProperties {
    fn parse(document: &document::Document, req: &Value) -> Parsed<Self> {
        let layer = req
            .get("layer")
            .map(|value| resolve_layer(document, value))
            .transpose()?;
        let color = req.get("color").map(parse_entities_set_color).transpose()?;
        let linetype = req
            .get("linetype")
            .map(|value| resolve_linetype(document, value))
            .transpose()?;
        let linetype_scale = req
            .get("linetype_scale")
            .map(|value| {
                value
                    .as_f64()
                    .filter(|scale| scale.is_finite() && *scale > 0.0)
                    .ok_or_else(|| {
                        failure(
                            "invalid_linetype_scale",
                            "linetype_scale must be a finite number greater than zero",
                        )
                    })
            })
            .transpose()?;
        let invisible = req
            .get("invisible")
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| failure("invalid_invisible", "invisible must be a Boolean"))
            })
            .transpose()?;
        Ok(Self {
            layer,
            color,
            linetype,
            linetype_scale,
            invisible,
        })
    }

    fn apply(&self, edited: &mut document::EntityType) {
        if let Some((name, handle)) = &self.layer {
            let construction =
                crate::scene::block_construction::is_construction(edited.common());
            crate::scene::view::dispatch::apply_common_prop(edited, "layer", name);
            if !construction && edited.common().layer == *name {
                edited.common_mut().layer_handle = *handle;
            }
        }
        if let Some(color) = self.color {
            crate::scene::view::dispatch::apply_color(edited, color);
        }
        if let Some((name, handle)) = &self.linetype {
            let construction =
                crate::scene::block_construction::is_construction(edited.common());
            crate::scene::view::dispatch::apply_common_prop(edited, "linetype", name);
            if !construction {
                edited.common_mut().linetype_handle = *handle;
            }
        }
        if let Some(scale) = self.linetype_scale {
            crate::scene::view::dispatch::apply_common_prop(
                edited,
                "linetype_scale",
                &scale.to_string(),
            );
        }
        if let Some(invisible) = self.invisible {
            let current = edited.as_entity_mut().is_invisible();
            if current != invisible {
                crate::scene::view::dispatch::toggle_invisible(edited);
            }
        }
    }
}

/// Refuses entities that are not on the layout the request names.
fn require_in_layout(
    document: &document::Document,
    handles: &[document::Handle],
    target_layout: &Option<(String, document::Handle)>,
) -> Parsed<()> {
    if let Some((layout_name, block_handle)) = target_layout {
        for &handle in handles {
            if document
                .get_entity(handle)
                .is_some_and(|e| e.common().owner_handle != *block_handle)
            {
                return Err(failure(
                    "wrong_layout",
                    format!(
                        "Entity {:X} does not belong to layout '{layout_name}'",
                        handle.value()
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// The transform an action of `entities_transform` asks for.
fn requested_transform(action: &str, req: &Value) -> Parsed<EntityTransform> {
    Ok(match action {
        "move" | "copy" => EntityTransform::Translate(glam::DVec3::new(
            req["vector"][0].as_f64().unwrap_or(0.0),
            req["vector"][1].as_f64().unwrap_or(0.0),
            req["vector"][2].as_f64().unwrap_or(0.0),
        )),
        "rotate" => EntityTransform::Rotate {
            center: glam::DVec3::new(
                req["center"][0].as_f64().unwrap_or(0.0),
                req["center"][1].as_f64().unwrap_or(0.0),
                req["center"][2].as_f64().unwrap_or(0.0),
            ),
            axis: glam::DVec3::Z,
            angle_rad: deg_field(req, "angle_deg"),
        },
        "scale" => {
            let factor = req["factor"]
                .as_f64()
                .filter(|f| f.is_finite() && *f != 0.0)
                .ok_or_else(|| {
                    failure("invalid_factor", "scale needs a nonzero finite factor")
                })?;
            EntityTransform::Scale {
                center: glam::DVec3::new(
                    req["center"][0].as_f64().unwrap_or(0.0),
                    req["center"][1].as_f64().unwrap_or(0.0),
                    req["center"][2].as_f64().unwrap_or(0.0),
                ),
                factor,
            }
        }
        "mirror" => {
            let axis = req["axis"]
                .as_array()
                .filter(|v| v.len() == 2)
                .ok_or_else(|| {
                    failure("invalid_axis", "mirror needs axis:[[x1,y1],[x2,y2]]")
                })?;
            let end = |k: usize| {
                axis[k]
                    .as_array()
                    .filter(|v| v.len() >= 2)
                    .ok_or_else(|| {
                        failure("invalid_axis", "mirror needs axis:[[x1,y1],[x2,y2]]")
                    })
            };
            let (a, b) = (end(0)?, end(1)?);
            let coord = |v: &[Value], k: usize| {
                v[k].as_f64()
                    .filter(|f| f.is_finite())
                    .ok_or_else(|| failure("invalid_axis", "mirror axis points must be finite"))
            };
            let p1 = glam::DVec3::new(coord(a, 0)?, coord(a, 1)?, 0.0);
            let p2 = glam::DVec3::new(coord(b, 0)?, coord(b, 1)?, 0.0);
            if p1 == p2 {
                return Err(failure(
                    "invalid_axis",
                    "mirror axis points must differ",
                ));
            }
            EntityTransform::Mirror {
                p1,
                p2,
                working_normal: glam::DVec3::Z,
            }
        }
        other => {
            return Err(failure(
                "invalid_action",
                format!(
                    "Unknown transform action '{other}'. Use move, copy, rotate, scale, mirror or array"
                ),
            ))
        }
    })
}

impl OpenCADStudio {
    /// `entities_create` — build a batch of typed entities, auto-create the
    /// layers they name, and commit everything as one undoable step. All definitions are validated before the first
    /// entity is added, so the batch is all-or-nothing.
    pub(super) fn control_entities_create(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let loaded_from_file = entities_from_file(req)?;
        let list: &[Value] = match &loaded_from_file {
            Some(arr) => arr.as_slice(),
            None => req["entities"]
                .as_array()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| {
                    failure(
                        "entities_required",
                        "Supply entities:[{type:…},…] or entities_file",
                    )
                })?
                .as_slice(),
        };
        let mut warnings: Vec<String> = Vec::new();
        for (idx, spec) in list.iter().enumerate() {
            if let Some(w) = spec["lineweight"].as_f64() {
                if w.fract() == 0.0 && w >= i16::MIN as f64 && w <= i16::MAX as f64 {
                    let raw = w as i16;
                    if let Some((snapped, true)) = crate::entity_creation::snap_dxf_lineweight(raw) {
                        warnings.push(format!(
                            "entities[{idx}].lineweight: snapped non-standard DXF lineweight {raw} to nearest valid value {snapped}"
                        ));
                    }
                }
            }
        }
        let built: Vec<document::EntityType> = {
            let document = &self.tabs[self.active_tab].scene.session.document;
            list.iter()
                .map(|spec| build_entity(spec, Some(document)))
                .collect::<Parsed<_>>()?
        };
        // New geometry lands in the definition the editor has open, so an
        // INSERT naming that definition would nest it inside itself. The
        // interactive insert path refuses the same cycle.
        {
            let scene = &self.tabs[self.active_tab].scene;
            if let Some(container) = scene.block_edit.block_edit_block.and_then(|definition| {
                scene
                    .session.document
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

        let i = self.active_tab;
        let target_layout = super::sheets::optional_layout_target(&self.tabs[i].scene, req)?;
        self.push_undo_snapshot(i, "ENTITIESCREATE");
        // Auto-create missing layers (Catalog §1.4: "create layer if missing")
        // after the undo snapshot, so undo removes them together with the
        // entities.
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
                    .map_err(|e| failure("layer_failed", e))?;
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
        let mut res = json!({
            "handles": handles,
            "created": created,
            "layers_created": layers_created,
        });
        if !warnings.is_empty() {
            res["warnings"] = json!(warnings);
        }
        self.set_control_result(res);
        Ok(Task::none())
    }

    /// `entities_set` — apply one flat common-property patch to a batch of
    /// existing entities. Parsing, lookup and edit-policy checks all finish
    /// before the first write; only typed clones that actually differ enter
    /// the single scene update.
    pub(super) fn control_entities_set(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let result = self.entities_set(req)?;
        self.set_control_result(result);
        Ok(Task::none())
    }

    fn entities_set(&mut self, req: &Value) -> Result<Value, Value> {
        let object = req
            .as_object()
            .ok_or_else(|| failure("invalid_request", "entities_set expects an object"))?;
        refuse_unknown_fields(object)?;

        let handles = hex_handles(req, "handles")?;
        let mut seen = std::collections::HashSet::with_capacity(handles.len());
        if let Some(duplicate) = handles.iter().find(|handle| !seen.insert(**handle)) {
            return Err(failure(
                "duplicate_handle",
                format!("Duplicate handle {:X}", duplicate.value()),
            ));
        }
        if !["layer", "color", "linetype", "linetype_scale", "invisible"]
            .iter()
            .any(|key| object.contains_key(*key))
        {
            return Err(failure(
                "properties_required",
                "Supply at least one of layer, color, linetype, linetype_scale or invisible",
            ));
        }

        let i = self.active_tab;
        let target_layout = super::sheets::optional_layout_target(&self.tabs[i].scene, req)?;
        let document = &self.tabs[i].scene.session.document;
        let properties = CommonProperties::parse(document, req)?;
        let label = req
            .get("label")
            .map(|value| {
                value
                    .as_str()
                    .filter(|label| !label.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| failure("invalid_label", "label must be a non-empty string"))
            })
            .transpose()?
            .unwrap_or_else(|| "ENTITIESSET".to_string());

        require_existing(document, &handles)?;
        require_in_layout(document, &handles, &target_layout)?;
        for &handle in &handles {
            let scene = &self.tabs[i].scene;
            if scene.is_layer_locked(handle) {
                return Err(failure("layer_locked", "entity is on a locked layer"));
            }
            if scene.session.is_reference_only(handle) {
                return Err(failure(
                    "reference_only",
                    "entity is reference-only (plugin-owned display data)",
                ));
            }
            if scene.native_edit_disabled(handle) {
                return Err(failure(
                    "native_edit_disabled",
                    "entity is selectable custom geometry; use its plugin write path",
                ));
            }
        }

        let mut updates = Vec::with_capacity(handles.len());
        for &handle in &handles {
            let source = document.get_entity(handle).ok_or_else(|| {
                failure(
                    "entity_absent",
                    format!("Handles not found: {:X}", handle.value()),
                )
            })?;
            let mut edited = source.clone();
            properties.apply(&mut edited);
            if &edited != source {
                updates.push(edited);
            }
        }

        let requested = handles.len();
        let unchanged = requested - updates.len();
        if updates.is_empty() {
            return Ok(json!({
                "requested": requested,
                "written": 0,
                "unchanged": unchanged,
            }));
        }

        // Ordinary block members need a full assembled-block invalidation;
        // update_entities already does that itself for BLOCK/BLOCKEND sentinels.
        let changed_handles: Vec<document::Handle> = updates
            .iter()
            .map(|entity| entity.common().handle)
            .collect();
        let sentinel_update = updates.iter().any(|entity| {
            matches!(
                entity,
                document::EntityType::Block(_) | document::EntityType::BlockEnd(_)
            )
        });
        let dimension_handles: Vec<document::Handle> = updates
            .iter()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension)
                    if !dimension.base().block_name.is_empty() =>
                {
                    Some(entity.common().handle)
                }
                _ => None,
            })
            .collect();
        let touches_block = !sentinel_update && {
            let changes: Vec<_> = changed_handles
                .iter()
                .copied()
                .map(|handle| (handle, crate::scene::ChangeKind::Modified))
                .collect();
            self.tabs[i].scene.changes_touch_block_definition(&changes)
        };

        self.push_undo_snapshot(i, label);
        let written = self.tabs[i].scene.update_entities(updates);
        if touches_block {
            self.invalidate_property_targets_or_blocks(i, &changed_handles);
        }
        if !dimension_handles.is_empty() {
            // update_entities handles slots, but a Dimension renders from its
            // baked block. Use the normal property path to detach that picture
            // inside the same undo group and publish the resulting redraw.
            self.invalidate_property_targets(i, &dimension_handles);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        Ok(json!({
            "requested": requested,
            "written": written,
            "unchanged": unchanged,
        }))
    }

    #[cfg(test)]
    pub(in crate::app) fn entities_set_for_test(&mut self, req: &Value) -> Result<Value, Value> {
        let result = self.entities_set(req);
        self.finish_all_pending_history();
        result
    }

    /// `entities_delete` — erase by handles. Every handle is
    /// checked up front; nothing is erased when one is missing.
    pub(super) fn control_entities_delete(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        let target_layout = super::sheets::optional_layout_target(&self.tabs[i].scene, req)?;
        let has_handles = req.get("handles").is_some_and(|v| !v.is_null());
        let layer_filter = req
            .get("layer")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let layer_prefix = req
            .get("layer_prefix")
            .and_then(Value::as_str)
            .map(str::trim)
            .map(|s| s.trim_end_matches('*'))
            .filter(|s| !s.is_empty());

        let mut handles: Vec<document::Handle> = if has_handles {
            if layer_filter.is_some() || layer_prefix.is_some() {
                return Err(failure(
                    "invalid_request",
                    "Supply either handles or layer/layer_prefix filters, not both",
                ));
            }
            let mut parsed = hex_handles(req, "handles")?;
            let mut seen = std::collections::HashSet::new();
            parsed.retain(|h| seen.insert(*h));
            require_existing(&self.tabs[i].scene.session.document, &parsed)?;
            if let Some((ref layout_name, block_handle)) = target_layout {
                let document = &self.tabs[i].scene.session.document;
                for &handle in &parsed {
                    if document
                        .get_entity(handle)
                        .is_some_and(|e| e.common().owner_handle != block_handle)
                    {
                        return Err(failure(
                            "wrong_layout",
                            format!(
                                "Entity {:X} does not belong to layout '{layout_name}'",
                                handle.value()
                            ),
                        ));
                    }
                }
            }
            parsed
        } else if layer_filter.is_some() || layer_prefix.is_some() {
            let space_owner = target_layout
                .as_ref()
                .map(|(_, h)| *h)
                .unwrap_or_else(|| self.tabs[i].scene.current_layout_block_handle());
            let prefix_lower = layer_prefix.map(str::to_ascii_lowercase);
            self.tabs[i]
                .scene
                .session
                .document
                .entities()
                .filter(|e| {
                    if e.common().owner_handle != space_owner {
                        return false;
                    }
                    if let Some(exact) = layer_filter {
                        if !e.common().layer.eq_ignore_ascii_case(exact) {
                            return false;
                        }
                    }
                    if let Some(ref pfx) = prefix_lower {
                        if !e.common().layer.to_ascii_lowercase().starts_with(pfx) {
                            return false;
                        }
                    }
                    true
                })
                .map(|e| e.common().handle)
                .collect()
        } else {
            return Err(failure(
                "handles_required",
                "Supply handles, layer, or layer_prefix for entities_delete",
            ));
        };

        if handles.is_empty() {
            self.set_control_result(json!({
                "requested": 0,
                "erased": 0,
                "skipped": [],
            }));
            return Ok(Task::none());
        }
        handles.sort_by_key(|h| h.value());
        self.push_undo_snapshot(i, "ENTITIESDELETE");
        self.tabs[i].scene.erase_entities(&handles);
        // What the erase left in the drawing, and why.
        let scene = &self.tabs[i].scene;
        let skipped: Vec<Value> = handles
            .iter()
            .filter_map(|&h| {
                let entity = scene.session.document.get_entity(h)?;
                let reason = if scene.is_layer_locked(h) {
                    "locked"
                } else if scene.session.is_reference_only(h) || scene.native_edit_disabled(h) {
                    "not_editable"
                } else if matches!(entity, document::EntityType::Viewport(_)) {
                    "sheet_viewport"
                } else {
                    "not_erased"
                };
                Some(json!({ "handle": format!("{:X}", h.value()), "reason": reason }))
            })
            .collect();
        let erased = handles.len() - skipped.len();
        if erased > 0 {
            self.post_ref_op(i);
        }
        self.set_control_result(json!({ "erased": erased, "skipped": skipped }));
        Ok(Task::none())
    }

    /// `entities_transform` — move/copy/rotate/scale/mirror/array by handles
    /// Angles are degrees. `copy`, mirror with
    /// `"copy":true` and `array` return the newly created handles.
    pub(super) fn control_entities_transform(
        &mut self,
        req: &Value,
    ) -> Result<Task<Message>, Value> {
        let handles = hex_handles(req, "handles")?;
        let action = req["action"]
            .as_str()
            .unwrap_or("move")
            .trim()
            .to_ascii_lowercase();
        let i = self.active_tab;
        let target_layout = super::sheets::optional_layout_target(&self.tabs[i].scene, req)?;
        require_existing(&self.tabs[i].scene.session.document, &handles)?;
        require_in_layout(&self.tabs[i].scene.session.document, &handles, &target_layout)?;
        if !matches!(
            action.as_str(),
            "move" | "copy" | "rotate" | "scale" | "mirror" | "array"
        ) {
            return Err(failure(
                "invalid_action",
                format!(
                    "Unknown transform action '{action}'. Use move, copy, rotate, scale, mirror or array"
                ),
            ));
        }

        let probe = match action.as_str() {
            // Its copies stand where each is put.
            "array" => EntityTransform::Translate(glam::DVec3::ZERO),
            _ => requested_transform(&action, req)?,
        };
        // Report what the transform paths leave alone instead of counting
        // it as affected.
        let scene = &self.tabs[i].scene;
        let skipped: Vec<Value> = handles
            .iter()
            .filter_map(|&h| {
                let reason = if scene.is_layer_locked(h) {
                    "locked"
                } else if scene.session.stays_put(h, &probe) {
                    "civil_object_not_transformable"
                } else {
                    return None;
                };
                Some(json!({ "handle": format!("{:X}", h.value()), "reason": reason }))
            })
            .collect();
        let movable = handles.len() - skipped.len();
        self.push_undo_snapshot(i, "ENTITIESTRANSFORM");
        let scene = &mut self.tabs[i].scene;
        let mut created: Vec<String> = Vec::new();
        let affected;
        let copy_in_target = |scene: &mut crate::scene::Scene, t: &EntityTransform| -> Vec<String> {
            let new_handles = if let Some((ref layout_name, _)) = target_layout {
                scene.with_transient_layout(layout_name, |scene| scene.copy_entities(&handles, t))
            } else {
                scene.copy_entities(&handles, t)
            };
            new_handles
                .into_iter()
                .map(|h| format!("{:X}", h.value()))
                .collect()
        };
        match action.as_str() {
            "move" | "rotate" | "scale" => {
                let t = requested_transform(&action, req)?;
                scene.transform_entities(&handles, &t);
                affected = movable;
            }
            "mirror" => {
                let t = requested_transform(&action, req)?;
                if req["copy"].as_bool().unwrap_or(false) {
                    created = copy_in_target(scene, &t);
                } else {
                    scene.transform_entities(&handles, &t);
                }
                affected = movable;
            }
            "copy" => {
                let t = requested_transform(&action, req)?;
                created = copy_in_target(scene, &t);
                affected = movable;
            }
            "array" => {
                let rows = req["rows"].as_u64().unwrap_or(1).clamp(1, 100) as i32;
                let columns = req["columns"].as_u64().unwrap_or(1).clamp(1, 100) as i32;
                let row_spacing = req["row_spacing"].as_f64().unwrap_or(0.0);
                let column_spacing = req["column_spacing"].as_f64().unwrap_or(0.0);
                for row in 0..rows {
                    for column in 0..columns {
                        if row == 0 && column == 0 {
                            continue;
                        }
                        let t = EntityTransform::Translate(glam::DVec3::new(
                            column as f64 * column_spacing,
                            row as f64 * row_spacing,
                            0.0,
                        ));
                        created.extend(copy_in_target(scene, &t));
                    }
                }
                affected = movable;
            }
            other => {
                return Err(failure(
                    "invalid_action",
                    format!(
                        "Unknown transform action '{other}'. Use move, copy, rotate, scale, mirror or array"
                    ),
                ))
            }
        }
        self.post_ref_op(i);
        self.set_control_result(json!({
            "affected": affected,
            "created": created,
            "skipped": skipped,
        }));
        Ok(Task::none())
    }

    /// `draworder` — reorder entity draw order (front, back, above, below) with
    /// optional layout targeting.
    pub(super) fn control_draworder(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let handles = hex_handles(req, "handles")?;
        if handles.is_empty() {
            return Err(failure("handles_required", "Supply at least one entity handle"));
        }
        let position = string(req, "position")?.to_ascii_lowercase();
        let (to_front_opt, above_opt) = match position.as_str() {
            "front" => (Some(true), None),
            "back" => (Some(false), None),
            "above" => (None, Some(true)),
            "below" => (None, Some(false)),
            other => {
                return Err(failure(
                    "invalid_position",
                    format!("Unknown draworder position '{other}'; use front, back, above, or below"),
                ));
            }
        };
        let mut ref_handles: Vec<document::Handle> = Vec::new();
        if let Some(above) = above_opt {
            if let Some(single) = req["reference"].as_str().filter(|s| !s.trim().is_empty()) {
                let h = u64::from_str_radix(single.trim(), 16)
                    .ok()
                    .filter(|&v| v > 0)
                    .map(document::Handle::new)
                    .ok_or_else(|| failure("invalid_handle", format!("Invalid reference handle '{single}'")))?;
                ref_handles.push(h);
            }
            if req.get("references").is_some() {
                ref_handles.extend(hex_handles(req, "references")?);
            }
            if ref_handles.is_empty() {
                let label = if above { "above" } else { "below" };
                return Err(failure(
                    "reference_required",
                    format!("draworder position '{label}' requires 'reference' or 'references'"),
                ));
            }
        }

        let i = self.active_tab;
        let target_layout = super::sheets::optional_layout_target(&self.tabs[i].scene, req)?;
        require_existing(&self.tabs[i].scene.session.document, &handles)?;
        if !ref_handles.is_empty() {
            require_existing(&self.tabs[i].scene.session.document, &ref_handles)?;
        }

        self.push_undo_snapshot(i, "DRAWORDER");
        let saved_layout = if let Some((ref layout_name, _)) = target_layout {
            let prev = self.tabs[i].scene.session.current_layout.clone();
            if !prev.eq_ignore_ascii_case(layout_name) {
                self.tabs[i].scene.session.current_layout = layout_name.clone();
                Some(prev)
            } else {
                None
            }
        } else {
            None
        };
        let relative = above_opt.map(|above| (above, ref_handles.as_slice()));
        let outcome = self.apply_draw_order(i, &handles, to_front_opt, relative);
        if let Some(prev) = saved_layout {
            self.tabs[i].scene.session.current_layout = prev;
        }
        let changed = outcome.is_some();
        let affected: Vec<String> = handles.iter().map(|h| format!("{:X}", h.value())).collect();
        self.set_control_result(json!({
            "position": position,
            "affected": affected,
            "changed": changed,
        }));
        Ok(Task::none())
    }

    /// `xdata_set` — replace one application's extended-data record on every
    /// listed handle. The APPID table entry is
    /// registered implicitly; an empty (or absent) `data` list removes the
    /// application's record.
    pub(super) fn control_xdata_set(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let handles = hex_handles(req, "handles")?;
        let app = string(req, "app")?.to_owned();
        if app.is_empty() {
            return Err(failure("app_required", "Supply an application name"));
        }
        let values = parse_xdata_values(req)?;
        let i = self.active_tab;
        require_existing(&self.tabs[i].scene.session.document, &handles)?;
        self.push_undo_snapshot(i, "XDATASET");
        {
            let document = &mut self.tabs[i].scene.session.document;
            for handle in &handles {
                crate::scene::view::dispatch::set_entity_xdata(
                    document,
                    *handle,
                    &app,
                    values.clone(),
                );
            }
        }
        let updated = handles.len();
        self.set_control_result(json!({ "updated": updated, "app": app }));
        Ok(Task::none())
    }

    /// `xdata_get` — read extended data back, optionally for one application.
    /// A read: dispatched through the query path, no request_id needed.
    pub(super) fn xdata_read(&self, req: &Value) -> Value {
        let handles = match hex_handles(req, "handles") {
            Ok(handles) => handles,
            Err(error) => return error,
        };
        let app = req["app"].as_str().unwrap_or("");
        let i = self.active_tab;
        if let Err(error) = require_existing(&self.tabs[i].scene.session.document, &handles) {
            return error;
        }
        let document = &self.tabs[i].scene.session.document;
        let items: Vec<Value> = handles
            .iter()
            .filter_map(|handle| {
                let entity = document.get_entity(*handle)?;
                let extended = &entity.common().extended_data;
                let records: serde_json::Map<String, Value> = extended
                    .records()
                    .iter()
                    .filter(|record| app.is_empty() || record.application_name == app)
                    .map(|record| {
                        (
                            record.application_name.clone(),
                            json!(record
                                .values
                                .iter()
                                .map(xdata_value_json)
                                .collect::<Vec<_>>()),
                        )
                    })
                    .collect();
                Some(json!({
                    "handle": format!("{:X}", handle.value()),
                    "xdata": records,
                }))
            })
            .collect();
        json!({ "ok": true, "items": items })
    }

    /// `block_define` — turn the listed entities into a new block definition
    /// (block-definition semantics, as the BLOCK command: the sources become
    /// the definition's content and an Insert is placed at `insert_at`,
    /// defaulting to `base`, so the drawing looks unchanged).
    pub(super) fn control_block_define(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let name = string(req, "name")?.to_owned();
        if name.is_empty() {
            return Err(failure("name_required", "Supply a block name"));
        }
        let handles = hex_handles(req, "handles")?;
        let base = point_field(req, "base")?;
        let insert_at = if req.get("insert_at").is_some() {
            point_field(req, "insert_at")?
        } else {
            base
        };
        let i = self.active_tab;
        require_existing(&self.tabs[i].scene.session.document, &handles)?;

        // World → block space translates `base` onto the block origin; the
        // inverse places the Insert so entities keep their world position.
        let world_to_block = document::types::Transform::from_translation(
            document::types::Vector3::new(-base.x, -base.y, -base.z),
        );
        let block_to_world = document::types::Transform::from_translation(insert_at);
        self.push_undo_snapshot(i, "BLOCKDEFINE");
        // CF-01.3 (barcode re-import): `replace:true` drops the previous
        // definition — its children, markers and inserts — inside the same
        // undo step, so the new definition can take the name.
        if req["replace"].as_bool().unwrap_or(false) {
            erase_block_definition(&mut self.tabs[i].scene, &name);
        }
        let insert = self.tabs[i]
            .scene
            .create_block_from_entities(&handles, &name, &world_to_block, &block_to_world)
            .map_err(|e| failure("block_failed", e))?;
        self.post_ref_op(i);
        self.set_control_result(json!({
            "block": name,
            "insert": format!("{:X}", insert.value()),
        }));
        Ok(Task::none())
    }

    /// `block_import` — import a named block definition (and its transitive
    /// nested blocks, layers, linetypes, and styles) from an external DWG/DXF
    /// file into the active document without leaving an Insert behind.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn control_block_import(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let source_path = string(req, "source_path")?.trim().to_string();
        let source_block = string(req, "source_block")?.trim().to_string();
        if source_path.is_empty() || source_block.is_empty() {
            return Err(failure(
                "invalid_request",
                "block_import requires non-empty source_path and source_block",
            ));
        }
        let target_block_opt = req["target_block"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let overwrite = req["overwrite"].as_bool().unwrap_or(false);

        let mut source_doc = crate::io::load_file(std::path::Path::new(&source_path))
            .map_err(|e| failure("load_failed", format!("Could not load '{source_path}': {e}")))?;

        let found = source_doc
            .block_records
            .iter()
            .find(|br| br.name.eq_ignore_ascii_case(&source_block))
            .map(|br| (br.name.clone(), br.entity_handles.len()));
        let Some((canonical_source, source_entity_count)) = found else {
            return Err(failure(
                "block_missing",
                format!("Block '{source_block}' does not exist in '{source_path}'"),
            ));
        };
        if canonical_source.eq_ignore_ascii_case("*Model_Space")
            || canonical_source
                .to_ascii_lowercase()
                .starts_with("*paper_space")
        {
            return Err(failure(
                "invalid_block",
                format!("Cannot import layout space block '{canonical_source}'"),
            ));
        }

        let target_name = target_block_opt.unwrap_or_else(|| canonical_source.clone());
        let target_lower = target_name.to_ascii_lowercase();
        if target_lower == "*model_space" || target_lower.starts_with("*paper_space") {
            return Err(failure(
                "invalid_block",
                format!("Cannot import over layout space block '{target_name}'"),
            ));
        }
        let i = self.active_tab;
        let existing_name = self.tabs[i]
            .scene
            .session
            .document
            .block_records
            .iter()
            .find(|br| br.name.eq_ignore_ascii_case(&target_name))
            .map(|br| br.name.clone());
        if existing_name.is_some() && !overwrite {
            return Err(failure(
                "block_exists",
                format!("Block '{target_name}' already exists; pass overwrite:true to replace it"),
            ));
        }

        // Rename inside the temporary source_doc if target_name differs.
        if canonical_source != target_name {
            if let Some(mut record) = source_doc.block_records.remove(&canonical_source) {
                record.name = target_name.clone();
                let block_ent_handle = record.block_entity_handle;
                let _ = source_doc.block_records.add(record);
                if let Some(document::EntityType::Block(blk)) =
                    source_doc.get_entity_mut(block_ent_handle)
                {
                    blk.name = target_name.clone();
                }
            }
        }

        // The block keeps its record, so what is placed shows the new version.
        if let Some(existing) = existing_name {
            self.refuse_block_overwrite(&source_doc, &existing)?;
            self.import_block_definition_as("BLOCKIMPORT", &source_doc, &target_name, true)
                .map_err(|e| failure("import_failed", e))?;
            self.post_ref_op(i);
            self.refresh_layer_panel();
            self.set_control_result(json!({
                "source_path": source_path,
                "source_block": canonical_source,
                "target_block": target_name,
                "entity_count": source_entity_count,
            }));
            return Ok(Task::none());
        }

        let temp_insert = document::entities::Insert::new(
            &target_name,
            document::types::Vector3::ZERO,
        );
        let temp_handle = source_doc
            .add_entity(document::EntityType::Insert(Box::new(temp_insert)))
            .map_err(|e| failure("import_failed", e.to_string()))?;

        use crate::app::command_driver::clipboard::{
            copy_to_clipboard_kernel, finish_paste_in_scene, paste_entities_kernel, PasteSpace,
        };
        let (cloned, deps) = copy_to_clipboard_kernel(&source_doc, &[temp_handle]);

        self.push_undo_snapshot(i, "BLOCKIMPORT");
        {
            let scene = &mut self.tabs[i].scene;
            let first_new_handle = scene.session.document.next_handle();
            let records_before = scene.session.document.block_records.len();
            let (by_index, handle_map) = paste_entities_kernel(
                &mut scene.session.document,
                &cloned,
                &deps,
                None,
                PasteSpace::Model,
            );
            finish_paste_in_scene(
                scene,
                &deps,
                &by_index,
                &handle_map,
                records_before,
                first_new_handle,
            );
            let temp_pasted: Vec<document::Handle> = by_index
                .into_iter()
                .filter(|h| !h.is_null())
                .collect();
            if !temp_pasted.is_empty() {
                scene.erase_entities(&temp_pasted);
            }
        }
        self.tabs[i].dirty = true;
        self.post_ref_op(i);
        self.refresh_layer_panel();
        self.set_control_result(json!({
            "source_path": source_path,
            "source_block": canonical_source,
            "target_block": target_name,
            "entity_count": source_entity_count,
        }));
        Ok(Task::none())
    }

    /// Why block `name` cannot take its version in `source`, asked before
    /// anything changes: it is open in the Block Editor, or the version holds a
    /// block that is made of `name` here.
    #[cfg(not(target_arch = "wasm32"))]
    fn refuse_block_overwrite(&self, source: &document::Document, name: &str) -> Result<(), Value> {
        use crate::scene::block_service::{circular_dependency_error, would_create_cycle};
        let scene = &self.tabs[self.active_tab].scene;
        let document = &scene.session.document;
        let record = document.block_records.get(name).map(|record| record.handle);
        // An editor opened from another one leaves that one's block open too.
        let edits = self.tabs[self.active_tab].block_edits.iter().map(|edit| edit.br_handle);
        if record.is_some() && edits.chain(scene.block_edit.block_edit_block).any(|open| Some(open) == record) {
            return Err(failure(
                "block_in_edit",
                format!("Block '{name}' is open in the Block Editor; close it first"),
            ));
        }
        let probe = document::EntityType::Insert(Box::new(document::entities::Insert::new(
            name,
            document::types::Vector3::ZERO,
        )));
        let needed = crate::app::ClipboardDeps::capture(source, &[probe]);
        for def in needed
            .blocks
            .iter()
            .filter(|def| !def.name.eq_ignore_ascii_case(name))
        {
            if would_create_cycle(document, name, &def.name) {
                return Err(failure(
                    "block_cycle",
                    circular_dependency_error(name, &def.name),
                ));
            }
        }
        Ok(())
    }

    /// `block_delete` — remove a block definition. A definition something
    /// still points at is refused unless the request carries `"force": true`,
    /// which erases the referencing INSERTs in the same undo step.
    pub(super) fn control_block_delete(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let name = string(req, "name")?.to_owned();
        let force = req["force"].as_bool().unwrap_or(false);
        let i = self.active_tab;
        let open_edits: Vec<document::Handle> = self.tabs[i]
            .block_edits
            .iter()
            .map(|session| session.br_handle)
            .collect();
        self.push_undo_snapshot(
            i,
            crate::app::tab_document::HistoryLabel::formatted(
                format!("Delete block {name}"),
                "delete-block",
                name.to_owned().into(),
            ),
        );
        let options = crate::scene::block_service::DeleteOptions {
            force,
            open_edits: &open_edits,
        };
        let outcome =
            match crate::scene::block_service::delete(&mut self.tabs[i].scene, &name, options) {
                Ok(outcome) => outcome,
                Err(error) => {
                    self.discard_last_undo_entry(i);
                    return Err(failure(block_error_code(&error), error.to_string()));
                }
            };
        self.post_ref_op(i);
        self.set_control_result(json!({
            "block": outcome.name,
            "erased": outcome.erased,
            "references": outcome.references.len(),
        }));
        Ok(Task::none())
    }

    /// `view_focus` — fit the listed entities into the view and highlight
    /// them (Catalog §1.3). GUI sessions only; headless servers answer
    /// `gui_required`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn control_view_focus(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        if self.windows.main_window.is_none() {
            return Err(failure(
                "gui_required",
                "view_focus needs the editor window",
            ));
        }
        let handles = hex_handles(req, "handles")?;
        let i = self.active_tab;
        require_existing(&self.tabs[i].scene.session.document, &handles)?;
        if req["highlight"].as_bool().unwrap_or(true) {
            let scene = &mut self.tabs[i].scene;
            scene.session.deselect_all();
            for handle in &handles {
                scene.select_entity(*handle, false);
            }
        }
        let zoomed = self.tabs[i].scene.zoom_to_entities(&handles);
        let selected = self.tabs[i].scene.selected_entities().len();
        self.set_control_result(json!({ "zoomed": zoomed, "selected": selected }));
        Ok(Task::none())
    }
}

/// Remove one block definition from the scene: every entity owned by the
/// block record, every Insert referencing the name, the Block/BlockEnd
/// markers (which the entity iterator skips) and the table record itself.
/// Silent no-op for an unknown name (callers validate first);
/// `*`-prefixed layout records are rejected by the callers. Returns the
/// number of entities erased.
pub(crate) fn erase_block_definition(scene: &mut crate::scene::Scene, name: &str) -> usize {
    let Some(record) = scene.session.document.block_records.get(name) else {
        return 0;
    };
    let owner = record.handle;
    let block_markers = [record.block_entity_handle, record.block_end_handle];
    let mut victims: Vec<document::Handle> = scene
        .session.document
        .entities()
        .filter(|entity| {
            entity.common().owner_handle == owner
                || matches!(
                    entity,
                    document::EntityType::Insert(insert)
                        if insert.block_name.eq_ignore_ascii_case(name)
                )
        })
        .map(|entity| entity.common().handle)
        .collect();
    victims.extend_from_slice(&block_markers);
    scene.erase_entities(&victims);
    scene.session.document.block_records.remove(name);
    victims.len()
}

/// The automation error code for each [`BlockServiceError`], so a headless
/// client branches on a stable machine-readable code while the text stays the
/// one the shared formatter produced.
fn block_error_code(error: &crate::scene::block_service::BlockServiceError) -> &'static str {
    use crate::scene::block_service::BlockServiceError as E;
    match error {
        E::NotFound(_) => "block_missing",
        E::InvalidName(_) => "block_invalid_name",
        E::NameExists(_) => "block_exists",
        E::Referenced { .. } => "block_referenced",
        E::InEditSession(_) => "block_in_edit",
        E::Protected(_) => "block_protected",
    }
}

/// `data:[{code,value},…]` → typed XData values; an absent or empty list
/// means "remove this application's record".
fn parse_xdata_values(req: &Value) -> Parsed<Option<Vec<document::xdata::XDataValue>>> {
    use document::xdata::XDataValue;
    let Some(list) = req["data"].as_array() else {
        return Ok(None);
    };
    if list.is_empty() {
        return Ok(None);
    }
    let mut values = Vec::with_capacity(list.len());
    for item in list {
        let code = item["code"]
            .as_i64()
            .ok_or_else(|| failure("invalid_xdata", "data entries need an integer code"))?;
        let value = &item["value"];
        let parsed = match code {
            1000 => XDataValue::String(
                value.as_str().ok_or_else(|| {
                    failure("invalid_xdata", "code 1000 needs a string value")
                })?
                    .to_string(),
            ),
            1003 => XDataValue::LayerName(
                value.as_str().ok_or_else(|| {
                    failure("invalid_xdata", "code 1003 needs a layer name")
                })?
                    .to_string(),
            ),
            1004 => {
                let hex = value.as_str().ok_or_else(|| {
                    failure("invalid_xdata", "code 1004 needs a hex byte string")
                })?;
                ((0..hex.len()).step_by(2))
                    .map(|k| {
                        u8::from_str_radix(&hex[k..(k + 2).min(hex.len())], 16).map_err(|_| {
                            failure("invalid_xdata", "code 1004 needs a valid hex byte string")
                        })
                    })
                    .collect::<Result<Vec<u8>, Value>>()
                    .map(XDataValue::BinaryData)?
            }
            1005 => {
                let raw = value.as_str().ok_or_else(|| {
                    failure("invalid_xdata", "code 1005 needs a hex handle")
                })?;
                let raw = raw.trim_start_matches("0x").trim_start_matches("0X");
                let handle = u64::from_str_radix(raw, 16)
                    .map_err(|_| failure("invalid_xdata", "code 1005 needs a valid hex handle"))?;
                XDataValue::Handle(document::Handle::new(handle))
            }
            1010..=1013 => {
                let point = value.as_array().filter(|v| !v.is_empty()).ok_or_else(|| {
                    failure("invalid_xdata", "codes 1010-1013 need [x,y,z]")
                })?;
                let coord = |k: usize| point.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                let point = document::types::Vector3::new(coord(0), coord(1), coord(2));
                match code {
                    1010 => XDataValue::Point3D(point),
                    1011 => XDataValue::Position3D(point),
                    1012 => XDataValue::Displacement3D(point),
                    _ => XDataValue::Direction3D(point),
                }
            }
            1040 => XDataValue::Real(value.as_f64().unwrap_or(0.0)),
            1041 => XDataValue::Distance(value.as_f64().unwrap_or(0.0)),
            1042 => XDataValue::ScaleFactor(value.as_f64().unwrap_or(0.0)),
            1070 => XDataValue::Integer16(
                value
                    .as_i64()
                    .and_then(|v| i16::try_from(v).ok())
                    .ok_or_else(|| failure("invalid_xdata", "code 1070 needs a 16-bit integer"))?,
            ),
            1071 => XDataValue::Integer32(
                value
                    .as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .ok_or_else(|| failure("invalid_xdata", "code 1071 needs a 32-bit integer"))?,
            ),
            other => {
                return Err(failure(
                    "invalid_xdata",
                    format!(
                        "Unsupported xdata code {other}. Use 1000, 1003, 1004, 1005, 1010-1013, 1040, 1041, 1042, 1070 or 1071"
                    ),
                ))
            }
        };
        values.push(parsed);
    }
    Ok(Some(values))
}

/// JSON shape for one stored XData value.
fn xdata_value_json(value: &document::xdata::XDataValue) -> Value {
    use document::xdata::XDataValue;
    match value {
        XDataValue::String(text)
        | XDataValue::ControlString(text)
        | XDataValue::LayerName(text) => json!(text),
        XDataValue::BinaryData(bytes) => json!({
            "binary": bytes.iter().map(|b| format!("{b:02X}")).collect::<String>()
        }),
        XDataValue::Handle(handle) => json!(format!("{:X}", handle.value())),
        XDataValue::Point3D(point)
        | XDataValue::Position3D(point)
        | XDataValue::Displacement3D(point)
        | XDataValue::Direction3D(point) => json!([point.x, point.y, point.z]),
        XDataValue::Real(number)
        | XDataValue::Distance(number)
        | XDataValue::ScaleFactor(number) => json!(number),
        XDataValue::Integer16(number) => json!(number),
        XDataValue::Integer32(number) => json!(number),
    }
}
