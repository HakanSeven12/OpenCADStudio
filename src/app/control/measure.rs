//! Measures and reports: distances, text sizes, takeoffs and clearances.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn control_measure(&self, req: &Value) -> Value {
        let tab = &self.tabs[self.active_tab];
        let requested: Vec<document::Handle> = req["handles"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .filter_map(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                    .map(document::Handle::new)
                    .collect()
            })
            .unwrap_or_else(|| tab.scene.selected_handles_in_order());
        let mut out = Vec::new();
        for handle in requested {
            let Some(entity) = tab.scene.session.document.get_entity(handle) else {
                continue;
            };
            let metrics = tab
                .scene
                .models.meshes
                .get(&handle)
                .or_else(|| tab.scene.models.block_meshes.get(&handle))
                .cloned()
                .or_else(|| {
                    let h = &tab.scene.session.document.header;
                    crate::scene::convert::solid3d_tess::tessellate_volume(
                        entity,
                        [1.; 4],
                        h.facet_resolution,
                        crate::entities::solid3d::display_deflection(h, h.facet_resolution),
                        crate::entities::solid3d::clamp_header_isolines(h.isolines),
                        tab.scene.display_settings.edge_smooth,
                    )
                });
            let valid_bounds = |(min, max): &([f64; 3], [f64; 3])| {
                (0..3).all(|axis| {
                    min[axis].is_finite() && max[axis].is_finite() && min[axis] <= max[axis]
                })
            };
            let solid_bounds = if let document::EntityType::Solid3D(solid) = entity {
                crate::scene::convert::solid3d_tess::solid_record(solid)
                    .and_then(|body| ocs_solid::model::aabb(&body))
                    .map(|bounds| (bounds.min, bounds.max))
                    .filter(valid_bounds)
                    .or_else(|| {
                        let mesh = metrics
                            .as_ref()?
                            .lods
                            .iter()
                            .find(|mesh| !mesh.verts.is_empty())?;
                        let mut min = [f64::INFINITY; 3];
                        let mut max = [f64::NEG_INFINITY; 3];
                        // Reconstruct world coordinates; the f32 culling box loses
                        // small dimensions at large drawing offsets.
                        for (index, high) in mesh.verts.iter().enumerate() {
                            let low = mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]);
                            let point = std::array::from_fn::<_, 3, _>(|axis| {
                                high[axis] as f64 + low[axis] as f64
                            });
                            if point.iter().all(|value| value.is_finite()) {
                                for axis in 0..3 {
                                    min[axis] = min[axis].min(point[axis]);
                                    max[axis] = max[axis].max(point[axis]);
                                }
                            }
                        }
                        Some((min, max)).filter(valid_bounds)
                    })
            } else {
                None
            };
            let (min, max) = solid_bounds.unwrap_or_else(|| {
                crate::scene::convert::tess::entity_bounds_in(&tab.scene.session.document, entity)
            });
            let curve = crate::entities::curve::entity_curve(entity).map(|planar| {
                let length = planar.curve.length();
                json!({
                    "bounded":length.is_finite(),
                    "closed":planar.curve.is_closed(),
                    "length":length.is_finite().then_some(length),
                    "area":planar.curve.is_closed().then(|| planar.curve.chord_closed_area().unwrap_or(0.0).abs())
                })
            }).or_else(|| {
                // A curve on no plane has a length, but encloses no area (#6402).
                let curve = crate::entities::curve::entity_spatial_measurement(entity)?;
                Some(json!({"bounded":true,"closed":curve.is_closed(),"length":curve.length(),"area":null}))
            });
            out.push(json!({"handle":format!("{:X}",handle.value()),"type":crate::entities::names::ui_name(entity),"bounds":{"min":min,"max":max},"curve":curve,"mesh":metrics.map(|m|json!({"vertices":m.metrics.vertices,"triangles":m.metrics.triangles,"surface_area":m.metrics.surface_area,"volume":m.metrics.volume,"centroid":m.metrics.centroid,"moment_of_inertia":m.metrics.moment_of_inertia,"principal_directions":m.metrics.principal_directions,"principal_moments":m.metrics.principal_moments,"product_of_inertia":m.metrics.product_of_inertia,"radii_of_gyration":m.metrics.radii_of_gyration}))}));
        }
        json!({"ok":true,"document_id":tab.id,"geometry_revision":tab.scene.epochs.geometry_epoch,"measurements":out})
    }

    pub(in crate::app) fn control_measure_text(&self, req: &Value) -> Value {
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let Some(text) = req["text"].as_str().filter(|s| !s.is_empty()) else {
            return json!({
                "ok": false,
                "code": "text_required",
                "error": "measure_text requires a non-empty 'text' string"
            });
        };
        let height = req["height"]
            .as_f64()
            .filter(|h| h.is_finite() && *h > 0.0)
            .unwrap_or(2.5);
        let style = req["style"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Standard")
            .to_string();
        let wrap_width = req["width"]
            .as_f64()
            .filter(|w| w.is_finite() && *w > 0.0);
        let as_mtext = req["multiline"].as_bool().unwrap_or(false)
            || wrap_width.is_some()
            || text.contains('\n')
            || text.contains("\\P");
        let origin = document::types::Vector3::new(0.0, 0.0, 0.0);
        let entity = if as_mtext {
            let mut mt = document::entities::MText::with_value(text, origin).with_height(height);
            mt.style = style.clone();
            if let Some(w) = wrap_width {
                mt.rectangle_width = w;
            }
            document::EntityType::MText(Box::new(mt))
        } else {
            let mut t = document::entities::Text::with_value(text, origin).with_height(height);
            t.style = style.clone();
            document::EntityType::Text(Box::new(t))
        };
        let (min3, max3) = crate::scene::convert::tess::entity_bounds_in(doc, &entity);
        let (w, h) = if min3[0].is_finite()
            && min3[1].is_finite()
            && max3[0].is_finite()
            && max3[1].is_finite()
        {
            ((max3[0] - min3[0]).max(0.0), (max3[1] - min3[1]).max(0.0))
        } else {
            (0.0, 0.0)
        };
        json!({
            "ok": true,
            "document_id": tab.id,
            "entity_type": if as_mtext { "MText" } else { "Text" },
            "style": style,
            "height_input": height,
            "width": w,
            "height": h,
            "bounds": [min3[0], min3[1], max3[0], max3[1]],
        })
    }

    pub(in crate::app) fn control_takeoff(&self, req: &Value) -> Value {
        let tab = &self.tabs[self.active_tab];
        let scene = &tab.scene;
        let doc = &scene.session.document;
        let layout_filter = match req.get("layout").and_then(Value::as_str) {
            Some(s) if s.eq_ignore_ascii_case("all") => None,
            Some(_) => match sheets::optional_layout_target(scene, req) {
                Ok(target) => target,
                Err(e) => return e,
            },
            None => Some((
                scene.session.current_layout.clone(),
                scene.current_layout_block_handle(),
            )),
        };
        let layer_pattern = req["layer"].as_str().filter(|s| !s.is_empty());
        let types_filter: Option<Vec<String>> = req["types"].as_array().map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
                .collect()
        });

        #[derive(Default)]
        struct Acc {
            count: usize,
            total_length: f64,
            total_area: f64,
        }
        let mut groups: std::collections::BTreeMap<(String, String, Option<String>), Acc> =
            std::collections::BTreeMap::new();
        let mut total_count = 0usize;
        let mut grand_length = 0.0_f64;
        let mut grand_area = 0.0_f64;

        for entity in doc.entities() {
            if let Some((_, block_handle)) = &layout_filter {
                if entity.common().owner_handle != *block_handle {
                    continue;
                }
            }
            let layer = &entity.common().layer;
            if let Some(pat) = layer_pattern {
                if !crate::io::xref_model::wildcard_match(layer, pat) {
                    continue;
                }
            }
            let type_name = crate::entities::names::ui_name(entity).to_string();
            if let Some(ref tf) = types_filter {
                if !tf
                    .iter()
                    .any(|t| crate::app::automation::entity_type_matches(entity, t))
                {
                    continue;
                }
            }
            let block_name = match entity {
                document::EntityType::Insert(ins) => Some(ins.block_name.clone()),
                _ => None,
            };

            let (length, area) = curve_length_and_area(entity);
            let acc = groups
                .entry((layer.clone(), type_name, block_name))
                .or_default();
            acc.count += 1;
            acc.total_length += length;
            acc.total_area += area;
            total_count += 1;
            grand_length += length;
            grand_area += area;
        }

        let rows: Vec<Value> = groups
            .into_iter()
            .map(|((layer, entity_type, block), acc)| {
                json!({
                    "layer": layer,
                    "type": entity_type,
                    "block": block,
                    "count": acc.count,
                    "total_length": acc.total_length,
                    "total_area": acc.total_area,
                })
            })
            .collect();
        let units = crate::app::properties::insunits_name(doc.header.insertion_units);
        let layout_name = layout_filter
            .map(|(name, _)| name)
            .unwrap_or_else(|| "all".to_string());
        let totals = json!({
            "count": total_count,
            "total_length": grand_length,
            "total_area": grand_area,
        });
        let full_report = json!({
            "ok": true,
            "document_id": tab.id,
            "units": units,
            "layout": layout_name,
            "groups": rows,
            "totals": totals,
        });

        if let Some(output_path) = req["output_path"].as_str().filter(|s| !s.trim().is_empty()) {
            #[cfg(target_arch = "wasm32")]
            {
                let _ = output_path;
                return json!({
                    "ok": false,
                    "code": "unsupported_platform",
                    "error": "takeoff output_path file export is not available on wasm32"
                });
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                return export_takeoff(req, output_path, &full_report);
            }
        }

        full_report
    }

    pub(in crate::app) fn control_check_clearances(&self, req: &Value) -> Value {
        let tab = &self.tabs[self.active_tab];
        let scene = &tab.scene;
        let doc = &scene.session.document;
        let layout_filter = match sheets::optional_layout_target(scene, req) {
            Ok(Some(target)) => target,
            Ok(None) => (
                scene.session.current_layout.clone(),
                scene.current_layout_block_handle(),
            ),
            Err(e) => return e,
        };
        let margin = req["margin"]
            .as_f64()
            .filter(|m| m.is_finite() && *m >= 0.0)
            .unwrap_or(0.0);
        let limit = req["limit"].as_u64().unwrap_or(200).min(2000) as usize;

        let explicit_handles: Option<std::collections::HashSet<u64>> =
            req["handles"].as_array().map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter_map(|s| u64::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok())
                    .collect()
            });
        let target_layers: Option<Vec<&str>> = req["target_layers"]
            .as_array()
            .map(|arr| arr.iter().filter_map(Value::as_str).collect());
        let obstacle_layers: Option<Vec<&str>> = req["obstacle_layers"]
            .as_array()
            .map(|arr| arr.iter().filter_map(Value::as_str).collect());

        let mut targets = Vec::new();
        let mut obstacles = Vec::new();
        for entity in doc.entities() {
            if entity.common().owner_handle != layout_filter.1 {
                continue;
            }
            let (min3, max3) = crate::scene::convert::tess::entity_bounds_in(doc, entity);
            if !min3[0].is_finite()
                || !min3[1].is_finite()
                || !max3[0].is_finite()
                || !max3[1].is_finite()
            {
                continue;
            }
            let h = entity.common().handle;
            let layer = entity.common().layer.as_str();
            let kind = crate::entities::names::ui_name(entity);
            let is_target = if let Some(ref hs) = explicit_handles {
                hs.contains(&h.value())
            } else if let Some(ref tl) = target_layers {
                tl.iter()
                    .any(|pat| crate::io::xref_model::wildcard_match(layer, pat))
            } else {
                matches!(
                    entity,
                    document::EntityType::Text(_)
                        | document::EntityType::MText(_)
                        | document::EntityType::MultiLeader(_)
                )
            };
            let is_obstacle = if let Some(ref ol) = obstacle_layers {
                ol.iter()
                    .any(|pat| crate::io::xref_model::wildcard_match(layer, pat))
            } else {
                true
            };
            if is_target {
                targets.push(BoxedEnt {
                    handle: h,
                    kind,
                    layer,
                    min: [min3[0], min3[1]],
                    max: [max3[0], max3[1]],
                });
            }
            if is_obstacle {
                obstacles.push(BoxedEnt {
                    handle: h,
                    kind,
                    layer,
                    min: [min3[0], min3[1]],
                    max: [max3[0], max3[1]],
                });
            }
        }

        // Clear-placement solver mode: when `near` and `size` are supplied, find
        // the closest box of size [width, height] (plus margin) disjoint from all obstacles.
        if let (Some(near_arr), Some(size_arr)) =
            (req["near"].as_array(), req["size"].as_array())
        {
            return clear_spot(
                req,
                near_arr,
                size_arr,
                margin,
                &obstacles,
                json!({
                    "ok": true,
                    "document_id": tab.id,
                    "layout": layout_filter.0,
                }),
            );
        }

        let (overlaps, truncated) = overlapping_pairs(&targets, &obstacles, margin, limit);

        json!({
            "ok": true,
            "document_id": tab.id,
            "layout": layout_filter.0,
            "margin": margin,
            "checked": targets.len(),
            "obstacle_count": obstacles.len(),
            "overlap_count": overlaps.len(),
            "truncated": truncated,
            "overlaps": overlaps,
        })
    }
}

/// Length and plan area of a curve entity, or the area of a hatch. Zero when
/// it has none.
fn curve_length_and_area(entity: &document::EntityType) -> (f64, f64) {
    let mut length = 0.0_f64;
    let mut area = 0.0_f64;
    if let Some(planar) = crate::entities::curve::entity_curve(entity) {
        let len = planar.curve.length();
        if len.is_finite() {
            length = len;
        }
        if planar.curve.is_closed() {
            let a = planar.curve.chord_closed_area().unwrap_or(0.0).abs();
            if a.is_finite() {
                area = a;
            }
        }
    } else if let document::EntityType::Hatch(hatch) = entity {
        for path in &hatch.paths {
            for edge in &path.edges {
                if let document::entities::BoundaryEdge::Polyline(poly) = edge {
                    let n = poly.vertices.len();
                    if n >= 3 {
                        let mut s = 0.0_f64;
                        for k in 0..n {
                            let p0 = poly.vertices[k];
                            let p1 = poly.vertices[(k + 1) % n];
                            s += p0.x * p1.y - p1.x * p0.y;
                        }
                        area += (s * 0.5).abs();
                    }
                }
            }
        }
    }
    (length, area)
}

/// Writes a takeoff to a file and answers its totals without the groups.
#[cfg(not(target_arch = "wasm32"))]
fn export_takeoff(req: &Value, output_path: &str, report: &Value) -> Value {
    let path = std::path::PathBuf::from(output_path.trim());
    let format = match req["format"].as_str().map(str::to_ascii_lowercase).as_deref() {
        Some("csv") => "csv",
        Some("json") => "json",
        Some(other) => {
            return json!({
                "ok": false,
                "code": "invalid_format",
                "error": format!("Unsupported takeoff format '{other}'; expected 'csv' or 'json'")
            });
        }
        None => {
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
            {
                "csv"
            } else {
                "json"
            }
        }
    };
    let bytes: Vec<u8> = if format == "csv" {
        takeoff_csv(report).into_bytes()
    } else {
        match serde_json::to_vec_pretty(report) {
            Ok(v) => v,
            Err(e) => {
                return json!({
                    "ok": false,
                    "code": "serialize_error",
                    "error": format!("Failed to serialize takeoff JSON: {e}")
                });
            }
        }
    };
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                return json!({
                    "ok": false,
                    "code": "io_error",
                    "error": format!("Failed to create output directory: {e}")
                });
            }
        }
    }
    if let Err(e) = crate::io::write_file_atomic(&path, &bytes) {
        return json!({
            "ok": false,
            "code": "io_error",
            "error": format!("Failed to write takeoff export: {e}")
        });
    }
    let group_count = report["groups"]
        .as_array()
        .map_or(0, Vec::len);
    json!({
        "ok": true,
        "document_id": report["document_id"],
        "units": report["units"],
        "layout": report["layout"],
        "group_count": group_count,
        "totals": report["totals"],
        "exported_path": path.to_string_lossy(),
        "exported_format": format,
        "exported_bytes": bytes.len(),
    })
}

/// The groups of a takeoff as a table.
#[cfg(not(target_arch = "wasm32"))]
fn takeoff_csv(report: &Value) -> String {
    let csv_escape = |s: &str| -> String {
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = String::from("layer,type,block,count,total_length,total_area\n");
    if let Some(arr) = report["groups"].as_array() {
        for row in arr {
            let layer = row["layer"].as_str().unwrap_or("");
            let kind = row["type"].as_str().unwrap_or("");
            let block = row["block"].as_str().unwrap_or("");
            let count = row["count"].as_u64().unwrap_or(0);
            let length = row["total_length"].as_f64().unwrap_or(0.0);
            let area = row["total_area"].as_f64().unwrap_or(0.0);
            out.push_str(&format!(
                "{},{},{},{},{:.6},{:.6}\n",
                csv_escape(layer),
                csv_escape(kind),
                csv_escape(block),
                count,
                length,
                area
            ));
        }
    }
    out
}

/// An entity with the plan box around it.
struct BoxedEnt<'a> {
    handle: document::Handle,
    kind: &'static str,
    layer: &'a str,
    min: [f64; 2],
    max: [f64; 2],
}

/// The place closest to `near` where a box of `size`, with `margin` around it,
/// touches no obstacle. The answer is added to `base`.
fn clear_spot(
    req: &Value,
    near_arr: &[Value],
    size_arr: &[Value],
    margin: f64,
    obstacles: &[BoxedEnt<'_>],
    mut base: Value,
) -> Value {
    let nx = near_arr.first().and_then(Value::as_f64);
    let ny = near_arr.get(1).and_then(Value::as_f64);
    let w = size_arr.first().and_then(Value::as_f64);
    let h = size_arr.get(1).and_then(Value::as_f64);
    let (Some(nx), Some(ny), Some(w), Some(h)) = (nx, ny, w, h) else {
        return json!({
            "ok": false,
            "code": "invalid_request",
            "error": "check_clearances clear-spot solver requires near: [x, y] and size: [width, height]"
        });
    };
    if !nx.is_finite() || !ny.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return json!({
            "ok": false,
            "code": "invalid_request",
            "error": "near must be finite and size [width, height] must be positive"
        });
    }
    let half_w = w * 0.5;
    let half_h = h * 0.5;
    let search_radius = req["search_radius"]
        .as_f64()
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or_else(|| 5.0 * w.max(h));
    let step = req["step"]
        .as_f64()
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or_else(|| (w.min(h) * 0.5).max(1e-3));
    let is_clear = |cx: f64, cy: f64| -> bool {
        let min_x = cx - half_w - margin;
        let min_y = cy - half_h - margin;
        let max_x = cx + half_w + margin;
        let max_y = cy + half_h + margin;
        obstacles.iter().all(|o| {
            max_x < o.min[0] || min_x > o.max[0] || max_y < o.min[1] || min_y > o.max[1]
        })
    };

    let mut found: Option<(f64, f64, f64)> = if is_clear(nx, ny) {
        Some((nx, ny, 0.0))
    } else {
        None
    };
    if found.is_none() {
        let rings = ((search_radius / step).ceil() as usize).clamp(1, 200);
        let dirs = 16usize;
        'search: for ring in 1..=rings {
            let r = (ring as f64 * step).min(search_radius);
            for d in 0..dirs {
                let angle = (d as f64) * std::f64::consts::TAU / (dirs as f64);
                let cx = nx + r * angle.cos();
                let cy = ny + r * angle.sin();
                if is_clear(cx, cy) {
                    found = Some((cx, cy, r));
                    break 'search;
                }
            }
        }
    }
    match found {
        Some((cx, cy, dist)) => {
            base["found"] = json!(true);
            base["center"] = json!([cx, cy]);
            base["bounds"] = json!([cx - half_w, cy - half_h, cx + half_w, cy + half_h]);
            base["distance"] = json!(dist);
        }
        None => {
            base["found"] = json!(false);
            base["center"] = Value::Null;
            base["bounds"] = Value::Null;
            base["distance"] = Value::Null;
        }
    }
    base["obstacle_count"] = json!(obstacles.len());
    base
}

/// Every target that comes within `margin` of an obstacle, up to `limit`
/// pairs, and whether there are more.
fn overlapping_pairs(
    targets: &[BoxedEnt<'_>],
    obstacles: &[BoxedEnt<'_>],
    margin: f64,
    limit: usize,
) -> (Vec<Value>, bool) {
    let mut overlaps = Vec::new();
    let mut truncated = false;
    'outer: for t in targets {
        let tmin = [t.min[0] - margin, t.min[1] - margin];
        let tmax = [t.max[0] + margin, t.max[1] + margin];
        for o in obstacles {
            if t.handle == o.handle {
                continue;
            }
            if tmax[0] < o.min[0]
                || tmin[0] > o.max[0]
                || tmax[1] < o.min[1]
                || tmin[1] > o.max[1]
            {
                continue;
            }
            if overlaps.len() >= limit {
                truncated = true;
                break 'outer;
            }
            let ox0 = tmin[0].max(o.min[0]);
            let oy0 = tmin[1].max(o.min[1]);
            let ox1 = tmax[0].min(o.max[0]);
            let oy1 = tmax[1].min(o.max[1]);
            overlaps.push(json!({
                "target": {
                    "handle": format!("{:X}", t.handle.value()),
                    "type": t.kind,
                    "layer": t.layer,
                    "bounds": [t.min[0], t.min[1], t.max[0], t.max[1]],
                },
                "obstacle": {
                    "handle": format!("{:X}", o.handle.value()),
                    "type": o.kind,
                    "layer": o.layer,
                    "bounds": [o.min[0], o.min[1], o.max[0], o.max[1]],
                },
                "overlap_bounds": [ox0, oy0, ox1, oy1],
            }));
        }
    }
    (overlaps, truncated)
}
