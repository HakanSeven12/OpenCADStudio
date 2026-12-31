//! Entity queries.

use super::*;

/// The entity's curve in plan. A sloping LINE counts by its plan view (#6402);
/// an upright one has none.
fn plan_curve(entity: &document::EntityType) -> Option<ocs_geom::geom2d::Curve> {
    crate::entities::curve::entity_curve_xy(entity).or_else(|| {
        let document::EntityType::Line(line) = entity else {
            return None;
        };
        let mut plan = line.clone();
        plan.start.z = 0.0;
        plan.end.z = 0.0;
        crate::entities::curve::entity_curve_xy(&document::EntityType::Line(plan))
    })
}

/// The height of a LINE where its plan view passes `point`: two lines that
/// cross in plan may lie one above the other.
fn line_height_at(entity: &document::EntityType, point: [f64; 2]) -> Option<f64> {
    let document::EntityType::Line(line) = entity else {
        return None;
    };
    let along = line.end - line.start;
    let length_squared = along.x * along.x + along.y * along.y;
    let share = ((point[0] - line.start.x) * along.x + (point[1] - line.start.y) * along.y) / length_squared;
    share.is_finite().then_some(line.start.z + share * along.z)
}

fn request_point(req: &Value, key: &str) -> Option<[f64; 2]> {
    let values = req[key].as_array()?;
    if !(2..=3).contains(&values.len()) {
        return None;
    }
    let x = values[0].as_f64()?;
    let y = values[1].as_f64()?;
    (x.is_finite() && y.is_finite()).then_some([x, y])
}

fn projected_fields(mut entity: Value, fields: Option<&Vec<Value>>) -> Value {
    let Some(fields) = fields else { return entity };
    let Some(source) = entity.as_object_mut() else {
        return entity;
    };
    let keep: std::collections::HashSet<&str> = fields.iter().filter_map(Value::as_str).collect();
    source.retain(|key, _| key == "handle" || keep.contains(key.as_str()));
    entity
}

/// An entity a query matched. Its record is built for the page only.
struct Matched<'a> {
    entity: &'a document::EntityType,
    /// Built already when a `where` filter had to read it.
    record: Option<Value>,
    nearest: Option<ocs_geom::geom2d::Closest>,
}

/// The comparisons a `where` filter may ask for.
const WHERE_OPS: &[&str] = &[
    "eq",
    "ne",
    "lt",
    "lte",
    "gt",
    "gte",
    "contains",
    "starts_with",
    "ends_with",
    "in",
    "exists",
    "not_exists",
];

/// What a query keeps of the drawing, as its request names it.
struct QueryFilters<'a> {
    kind: Option<&'a str>,
    layer: Option<&'a str>,
    layer_prefix: Option<String>,
    layers: Option<Vec<&'a str>>,
    xdata_app: Option<&'a str>,
    handles: Option<std::collections::HashSet<u64>>,
    near: Option<[f64; 2]>,
    contains: Option<[f64; 2]>,
    bounds: Option<[f64; 4]>,
}

impl<'a> QueryFilters<'a> {
    /// The filters of `req`; a malformed one is an error, not a filter less.
    fn read(req: &'a Value) -> Result<Self, Value> {
        let layer_prefix: Option<String> = req
            .get("layer_prefix")
            .and_then(Value::as_str)
            .map(str::trim)
            .map(|s| s.trim_end_matches('*'))
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let layers: Option<Vec<&str>> = req
            .get("layers")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty());
        let handles: Option<std::collections::HashSet<u64>> = req["handles"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(request_handle)
                    .map(|h| h.value())
                    .collect()
            })
            .or_else(|| {
                request_handle(&req["handle"])
                    .map(|handle| std::iter::once(handle.value()).collect())
            });
        let near = request_point(req, "near");
        let contains = request_point(req, "contains_point");
        let bounds = req["bounds"].as_array().and_then(|values| {
            (values.len() == 4)
                .then(|| {
                    Some([
                        values[0].as_f64()?,
                        values[1].as_f64()?,
                        values[2].as_f64()?,
                        values[3].as_f64()?,
                    ])
                })
                .flatten()
        });
        if req.get("handles").is_some()
            && handles
                .as_ref()
                .is_some_and(|parsed| parsed.len() != req["handles"].as_array().map_or(0, Vec::len))
        {
            return Err(err("query handles contains an invalid hexadecimal handle"));
        }
        if req.get("handle").is_some() && request_handle(&req["handle"]).is_none() {
            return Err(err("query handle must be hexadecimal"));
        }
        if req.get("near").is_some() && near.is_none() {
            return Err(err("query near expects two or three finite coordinates"));
        }
        if req.get("contains_point").is_some() && contains.is_none() {
            return Err(err("query contains_point expects two or three finite coordinates"));
        }
        if req.get("bounds").is_some()
            && bounds.is_none_or(|bounds| {
                !bounds.iter().all(|value| value.is_finite())
                    || bounds[0] > bounds[2]
                    || bounds[1] > bounds[3]
            })
        {
            return Err(err("query bounds expects finite [min_x,min_y,max_x,max_y]"));
        }
        Ok(Self {
            kind: req["type"].as_str(),
            layer: req["layer"].as_str(),
            layer_prefix,
            layers,
            xdata_app: req["xdata_app"].as_str(),
            handles,
            near,
            contains,
            bounds,
        })
    }

    /// Whether `e` passes the filters on its handle, type, layer and
    /// extended data.
    fn accept_identity(&self, e: &document::EntityType) -> bool {
        if self
            .handles
            .as_ref()
            .is_some_and(|handles| !handles.contains(&e.common().handle.value()))
        {
            return false;
        }
        let refused = self.kind.is_some_and(|value| !entity_type_matches(e, value))
            || self.layer.is_some_and(|pattern| {
                !crate::io::xref_model::wildcard_match(&e.common().layer, pattern)
            })
            || self
                .layer_prefix
                .as_deref()
                .is_some_and(|pfx| !e.common().layer.to_ascii_lowercase().starts_with(pfx))
            || self.layers.as_ref().is_some_and(|patterns| {
                !patterns
                    .iter()
                    .any(|pat| crate::io::xref_model::wildcard_match(&e.common().layer, pat))
            })
            || self
                .xdata_app
                .is_some_and(|app| e.common().extended_data.get_record(app).is_none());
        !refused
    }

    /// Whether `e` passes the filters on where it lies: `None` when it does
    /// not, otherwise its closest point when the query asks for one.
    fn accept_place(
        &self,
        document: &document::Document,
        e: &document::EntityType,
    ) -> Option<Option<ocs_geom::geom2d::Closest>> {
        if let Some(bounds) = self.bounds {
            let (min, max) = crate::scene::convert::tess::entity_bounds_in(document, e);
            if max[0] < bounds[0]
                || max[1] < bounds[1]
                || min[0] > bounds[2]
                || min[1] > bounds[3]
            {
                return None;
            }
        }
        let curve = (self.near.is_some() || self.contains.is_some())
            .then(|| crate::entities::curve::entity_curve_xy(e))
            .flatten();
        if let Some(point) = self.contains {
            let curve = curve.as_ref().filter(|curve| curve.is_closed())?;
            if !ocs_geom::geom2d::contains(
                std::slice::from_ref(curve),
                point,
                ocs_geom::geom2d::Tolerance::default(),
            ) {
                return None;
            }
        }
        let nearest = self.near.and_then(|point| {
            curve
                .as_ref()
                .map(|curve| ocs_geom::geom2d::closest_point(curve, point))
        });
        if self.near.is_some() && nearest.is_none() {
            return None;
        }
        Some(nearest)
    }
}

/// Refuses a `where` filter without a path or with an unknown comparison.
fn check_conditions(req: &Value) -> Result<(), Value> {
    if let Some(filters) = req["where"].as_array() {
        for filter in filters {
            let path_ok = filter["path"]
                .as_str()
                .is_some_and(|path| path.is_empty() || path.starts_with('/'));
            let op_ok = filter["op"].as_str().unwrap_or("eq");
            if !path_ok || !WHERE_OPS.contains(&op_ok) {
                return Err(err(format!(
                    "where filters need a JSON Pointer path and one op: {}",
                    WHERE_OPS.join(", ")
                )));
            }
        }
    }
    Ok(())
}

/// Whether `e` passes every `where` filter. `record` is `e` at the requested
/// detail.
fn conditions_hold(
    filters: &[Value],
    e: &document::EntityType,
    record: &Value,
) -> Result<bool, Value> {
    // Resolve against the record at the requested detail first,
    // then raw properties for legacy paths such as /common/layer.
    let properties = serde_json::to_value(e).ok().and_then(|wrapper| {
        wrapper
            .as_object()
            .and_then(|object| object.values().next().cloned())
    });
    for filter in filters {
        let path = filter["path"].as_str().unwrap_or("");
        let actual = if path.is_empty() {
            properties.as_ref()
        } else {
            record.pointer(path).or_else(|| {
                properties
                    .as_ref()
                    .and_then(|properties| properties.pointer(path))
            })
        };
        match crate::app::record_api::compare(
            actual,
            filter["op"].as_str().unwrap_or("eq"),
            filter.get("value"),
        ) {
            Ok(true) => {}
            Ok(false) => return Ok(false),
            Err(error) => return Err(err(format!("where filter: {error}"))),
        }
    }
    Ok(true)
}

/// Builds the records that a query answers with.
struct RecordBuilder<'a> {
    scene: &'a crate::scene::Scene,
    disabled_plugins: &'a rustc_hash::FxHashSet<String>,
    detail: &'a str,
    /// The name of each block record, by handle: the space of an entity.
    space_names: rustc_hash::FxHashMap<document::Handle, String>,
}

impl<'a> RecordBuilder<'a> {
    fn new(
        scene: &'a crate::scene::Scene,
        disabled_plugins: &'a rustc_hash::FxHashSet<String>,
        detail: &'a str,
    ) -> Self {
        let space_names = scene
            .session.document
            .block_records
            .iter()
            .map(|record| (record.handle, record.name.clone()))
            .collect();
        Self {
            scene,
            disabled_plugins,
            detail,
            space_names,
        }
    }

    /// `e` at the requested detail, with the space it is in.
    fn record(&self, e: &document::EntityType) -> Value {
        let mut record = entity_json(
            &self.scene.session.document,
            e,
            self.detail,
            crate::plugin::entity_labels::custom_entity_class_label(self.disabled_plugins, e),
        );
        if let Some(obj) = record.as_object_mut() {
            obj.insert(
                "space".into(),
                self.space_names
                    .get(&e.common().owner_handle)
                    .map_or(Value::Null, |name| json!(name.clone())),
            );
        }
        record
    }

    /// The answer's record of a match: its constraints, and its closest point.
    fn finish(&self, matched: Matched<'_>) -> Value {
        let Matched {
            entity: e,
            record,
            nearest,
        } = matched;
        let mut entity = record.unwrap_or_else(|| self.record(e));
        if self.detail != "summary" {
            entity["constraints"] = constraint_records_json(self.scene, e.common().handle);
        }
        if let Some(nearest) = nearest {
            entity["distance"] = json!(nearest.distance);
            entity["closest_point"] = json!([nearest.point[0], nearest.point[1]]);
            entity["parameter"] = json!(nearest.t);
        }
        entity
    }
}

impl OpenCADStudio {
    /// Where the two entities of `pair` cross in plan.
    fn query_intersections(&self, i: usize, pair: &[Value]) -> Value {
        let tab = &self.tabs[i];
        if pair.len() != 2 {
            return err("query intersections expects exactly two handles");
        }
        let Some(first) = request_handle(&pair[0]) else {
            return err("query intersections contains an invalid first handle");
        };
        let Some(second) = request_handle(&pair[1]) else {
            return err("query intersections contains an invalid second handle");
        };
        let Some(first_entity) = tab.scene.session.document.get_entity(first) else {
            return err("query intersections first entity does not exist");
        };
        let Some(second_entity) = tab.scene.session.document.get_entity(second) else {
            return err("query intersections second entity does not exist");
        };
        let Some(first_curve) = plan_curve(first_entity) else {
            return err("query intersections first entity is not a planar curve");
        };
        let Some(second_curve) = plan_curve(second_entity) else {
            return err("query intersections second entity is not a planar curve");
        };
        let crossings = ocs_geom::geom2d::intersect(
            &first_curve,
            &second_curve,
            ocs_geom::geom2d::Tolerance::default(),
        );
        json!({
            "ok":true,
            "document_id":tab.id,
            "geometry_revision":tab.scene.epochs.geometry_epoch,
            "handles":[format!("{:X}",first.value()),format!("{:X}",second.value())],
            "count":crossings.len(),
            "intersections":crossings.into_iter().map(|crossing|json!({
                "point":[crossing.point[0],crossing.point[1]],
                "parameter_first":crossing.t_a,
                "parameter_second":crossing.t_b,
                "z_first":line_height_at(first_entity, crossing.point),
                "z_second":line_height_at(second_entity, crossing.point)
            })).collect::<Vec<_>>()
        })
    }

    /// Query entities by identity, metadata and exact plane-curve relationships.
    pub(in crate::app) fn entity_query(&self, i: usize, req: &Value) -> Value {
        if let Some(pair) = req["intersections"].as_array() {
            return self.query_intersections(i, pair);
        }
        self.matching_entities(i, req).unwrap_or_else(|error| error)
    }

    fn matching_entities(&self, i: usize, req: &Value) -> Result<Value, Value> {
        let tab = &self.tabs[i];
        let document = &tab.scene.session.document;
        let filters = QueryFilters::read(req)?;
        let detail = req["detail"].as_str().unwrap_or("geometry");
        if !matches!(detail, "summary" | "geometry" | "full") {
            return Err(err("query detail must be summary, geometry or full"));
        }
        let limit = req["limit"].as_u64().unwrap_or(1000).min(10000) as usize;
        let offset = req["offset"].as_u64().unwrap_or(0) as usize;
        check_conditions(req)?;

        let layout_target = crate::app::control::sheets::optional_layout_target(&tab.scene, req)
            .map_err(|error| {
                let msg = error["error"].as_str().unwrap_or("invalid layout");
                err(msg.to_string())
            })?;

        let records = RecordBuilder::new(&tab.scene, &self.plugin_ui.disabled_plugins, detail);
        let mut matched = Vec::new();
        for e in document.entities() {
            if let Some((_, block_handle)) = &layout_target {
                if e.common().owner_handle != *block_handle {
                    continue;
                }
            }
            if !filters.accept_identity(e) {
                continue;
            }
            let mut record = None;
            if let Some(conditions) = req["where"].as_array() {
                let built = records.record(e);
                if !conditions_hold(conditions, e, &built)? {
                    continue;
                }
                record = Some(built);
            }
            let Some(nearest) = filters.accept_place(document, e) else {
                continue;
            };
            matched.push(Matched {
                entity: e,
                record,
                nearest,
            });
        }
        if filters.near.is_some() {
            matched.sort_by(|left, right| match (&left.nearest, &right.nearest) {
                (Some(left), Some(right)) => left.distance.total_cmp(&right.distance),
                (left, right) => left.is_some().cmp(&right.is_some()),
            });
        }
        // Every match counts, but only the page is built.
        let count = matched.len();
        let after_page = matched.split_off(offset.saturating_add(limit).min(count));
        let page = matched.split_off(offset.min(matched.len()));
        let page: Vec<Value> = page
            .into_iter()
            .map(|matched| records.finish(matched))
            .collect();
        let fields = req["fields"].as_array();
        // A field the matched entities do not carry used to be dropped without a
        // word: the record came back as its handle alone, which reads as "this
        // entity has no such value" rather than "the parameter was not applied".
        if let Some(requested) = fields {
            let mut unknown: Vec<&str> = requested
                .iter()
                .filter_map(Value::as_str)
                .filter(|name| *name != "handle")
                .collect();
            for entity in &page {
                unknown.retain(|name| entity.get(name).is_none());
            }
            // A match outside the page can still carry a field.
            for other in matched.into_iter().chain(after_page) {
                if unknown.is_empty() {
                    break;
                }
                let entity = records.finish(other);
                unknown.retain(|name| entity.get(name).is_none());
            }
            if !unknown.is_empty() {
                return Err(err(format!(
                    "query: no matched entity has the field(s): {}",
                    unknown.join(", ")
                )));
            }
        }
        let entities: Vec<Value> = page
            .into_iter()
            .map(|entity| projected_fields(entity, fields))
            .collect();
        Ok(json!({
            "ok": true,
            "document_id":tab.id,
            "geometry_revision":tab.scene.epochs.geometry_epoch,
            "count": count,
            "returned": entities.len(),
            "next_offset": (offset + entities.len() < count).then_some(offset + entities.len()),
            "entities": entities,
        }))
    }
}
