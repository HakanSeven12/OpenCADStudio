//! Sheet-level and environment automation operations — layouts, page setups,
//! system variables, the document lifecycle and saved selection sets.

use super::*;
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::TabMsg;

fn validated_layout_name(raw: &str) -> Result<String, Value> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(failure("name_required", "Supply a layout name"));
    }
    if name.chars().count() > 255 {
        return Err(failure(
            "invalid_layout_name",
            "A layout name is limited to 255 characters",
        ));
    }
    if let Some(bad) = name
        .chars()
        .find(|c| "<>/\\\":;?*|=`".contains(*c) || c.is_control())
    {
        return Err(failure(
            "invalid_layout_name",
            format!("A layout name cannot contain {bad:?}"),
        ));
    }
    Ok(name.to_owned())
}

pub(super) fn canonical_layout_name(scene: &crate::scene::Scene, name: &str) -> Result<String, Value> {
    let name = name.trim();
    if name.is_empty() {
        return Err(failure("name_required", "Supply a layout name"));
    }
    scene
        .layout_names()
        .into_iter()
        .find(|existing| existing.eq_ignore_ascii_case(name))
        .ok_or_else(|| failure("layout_missing", format!("Layout '{name}' does not exist")))
}

/// Resolve an optional `"layout"` field on a control request to its canonical
/// layout name and owning block-record handle without changing the active tab.
pub(crate) fn optional_layout_target(
    scene: &crate::scene::Scene,
    req: &Value,
) -> Result<Option<(String, document::Handle)>, Value> {
    let Some(raw) = req.get("layout").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let raw_str = raw
        .as_str()
        .ok_or_else(|| failure("invalid_request", "layout must be a string"))?;
    let name = canonical_layout_name(scene, raw_str)?;
    let block_handle = scene.layout_block_handle(&name);
    if block_handle.is_null() {
        return Err(failure(
            "layout_missing",
            format!("Layout '{name}' has no owning block record"),
        ));
    }
    Ok(Some((name, block_handle)))
}

fn page_is_landscape(ps: &document::objects::PlotSettings) -> bool {
    use document::objects::PlotRotation;
    let natural_landscape = ps.paper_width > ps.paper_height;
    let quarter_turn = matches!(
        ps.rotation,
        PlotRotation::Degrees90 | PlotRotation::Degrees270
    );
    natural_landscape != quarter_turn
}

fn set_page_orientation(ps: &mut document::objects::PlotSettings, landscape: bool) {
    use document::objects::PlotRotation;
    let natural_landscape = ps.paper_width > ps.paper_height;
    let upside_down = matches!(
        ps.rotation,
        PlotRotation::Degrees180 | PlotRotation::Degrees270
    );
    ps.rotation = match ((landscape != natural_landscape), upside_down) {
        (false, false) => PlotRotation::None,
        (true, false) => PlotRotation::Degrees90,
        (false, true) => PlotRotation::Degrees180,
        (true, true) => PlotRotation::Degrees270,
    };
}

pub(crate) fn layout_listing(scene: &crate::scene::Scene) -> Value {
    let names = scene.layout_names();
    let layouts = names
        .iter()
        .map(|name| {
            let layout = scene
                .session.document
                .objects
                .values()
                .find_map(|object| match object {
                    document::objects::ObjectType::Layout(layout) if layout.name == *name => {
                        Some(layout)
                    }
                    _ => None,
                });
            json!({
                "name": name,
                "handle": layout.map(|layout| format!("{:X}", layout.handle.value())),
                "current": scene.session.current_layout == *name,
                "model": name == "Model",
                "tab_order": layout.map_or(0, |layout| layout.tab_order),
            })
        })
        .collect::<Vec<_>>();
    json!({
        "ok": true,
        "current": scene.session.current_layout,
        "count": layouts.len(),
        "layouts": layouts,
    })
}

pub(crate) fn page_setup_read(
    scene: &crate::scene::Scene,
    requested: &str,
) -> Result<Value, Value> {
    let name = canonical_layout_name(scene, requested)?;
    let layout = scene
        .session.document
        .objects
        .values()
        .find_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if layout.name == name => Some(layout),
            _ => None,
        });
    let initialized = layout.is_some_and(|layout| !crate::scene::page_setup_uninitialized(layout));
    let ps = scene.session.plot_settings_for(&name).ok_or_else(|| {
        failure(
            "layout_missing",
            format!("Layout '{name}' has no readable page setup"),
        )
    })?;
    use document::objects::{PlotRotation, PlotType};
    let rotation = match ps.rotation {
        PlotRotation::None => 0,
        PlotRotation::Degrees90 => 90,
        PlotRotation::Degrees180 => 180,
        PlotRotation::Degrees270 => 270,
    };
    let area = match ps.plot_type {
        PlotType::Window => "window",
        PlotType::Layout => "layout",
        PlotType::LastScreenDisplay => "display",
        PlotType::Limits => "limits",
        PlotType::View => "view",
        _ => "extents",
    };
    let window = (ps.plot_type == PlotType::Window && !ps.plot_window.is_empty()).then(|| {
        json!([
            ps.plot_window.lower_left_x,
            ps.plot_window.lower_left_y,
            ps.plot_window.upper_right_x,
            ps.plot_window.upper_right_y,
        ])
    });
    Ok(json!({
        "ok": true,
        "layout": name,
        "page_setup": {
            "initialized": initialized,
            "paper": ps.paper_size,
            "paper_width_mm": ps.paper_width,
            "paper_height_mm": ps.paper_height,
            "rotation": rotation,
            "orientation": if page_is_landscape(&ps) { "landscape" } else { "portrait" },
            "scale": {
                "numerator": ps.scale_numerator,
                "denominator": ps.scale_denominator,
                "fit": ps.is_scale_to_fit(),
            },
            "center": ps.flags.plot_centered,
            "plot_style": ps.current_style_sheet,
            "transparency": crate::scene::plot_transparency(&scene.session.document, ps.handle),
            "area": area,
            "view": ps.plot_view_name,
            "window": window,
            "offset_x": ps.origin_x,
            "offset_y": ps.origin_y,
        }
    }))
}

/// Reads `window` of a page setup, which makes it the plot area.
fn set_page_window(value: &Value, ps: &mut document::objects::PlotSettings) -> Result<(), Value> {
    let Some(window) = value.as_array().filter(|window| window.len() == 4) else {
        return Err(failure(
            "invalid_window",
            "window must be four finite numbers [x0,y0,x1,y1]",
        ));
    };
    let mut coordinates = [0.0; 4];
    for (index, value) in window.iter().enumerate() {
        let Some(value) = value.as_f64().filter(|value| value.is_finite()) else {
            return Err(failure(
                "invalid_window",
                "window must be four finite numbers [x0,y0,x1,y1]",
            ));
        };
        coordinates[index] = value;
    }
    if coordinates[2] <= coordinates[0] || coordinates[3] <= coordinates[1] {
        return Err(failure(
            "invalid_window",
            "window must have positive width and height",
        ));
    }
    ps.set_plot_window(
        coordinates[0],
        coordinates[1],
        coordinates[2],
        coordinates[3],
    );
    ps.plot_type = document::objects::PlotType::Window;
    Ok(())
}

/// The paper rectangle of a new viewport.
fn viewport_rect(req: &Value) -> Result<[f64; 4], Value> {
    req["rect"]
        .as_array()
        .filter(|a| a.len() == 4)
        .and_then(|a| {
            Some([
                a[0].as_f64()?,
                a[1].as_f64()?,
                a[2].as_f64()?,
                a[3].as_f64()?,
            ])
        })
        .ok_or_else(|| {
            failure(
                "invalid_rect",
                "rect must be [min_x, min_y, max_x, max_y] in paper units",
            )
        })
}

/// The model point a new viewport looks at.
fn viewport_model_center(req: &Value) -> Result<document::types::Vector3, Value> {
    Ok(if let Some(mc) = req.get("model_center").filter(|v| !v.is_null()) {
        let arr = mc
            .as_array()
            .filter(|a| a.len() >= 2 && a.len() <= 3)
            .ok_or_else(|| {
                failure(
                    "invalid_point",
                    "model_center must be [x, y] or [x, y, z]",
                )
            })?;
        let x = arr[0]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| failure("invalid_point", "model_center x must be finite"))?;
        let y = arr[1]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| failure("invalid_point", "model_center y must be finite"))?;
        let z = arr.get(2).and_then(Value::as_f64).unwrap_or(0.0);
        document::types::Vector3::new(x, y, z)
    } else {
        document::types::Vector3::ZERO
    })
}

/// The scale of a new viewport: a number or a ratio.
fn viewport_scale(req: &Value) -> Result<f64, Value> {
    Ok(if let Some(s) = req.get("scale").filter(|v| !v.is_null()) {
        if let Some(n) = s.as_f64() {
            if !n.is_finite() || n <= 0.0 {
                return Err(failure(
                    "invalid_scale",
                    "scale must be a positive number or ratio like '1:100'",
                ));
            }
            n
        } else if let Some(text) = s.as_str() {
            let trimmed = text.trim();
            let sep = if trimmed.contains(':') { ':' } else { '/' };
            let parts: Vec<&str> = trimmed.split(sep).collect();
            if parts.len() == 2 {
                let num = parts[0].trim().parse::<f64>().unwrap_or(0.0);
                let den = parts[1].trim().parse::<f64>().unwrap_or(0.0);
                if !num.is_finite() || !den.is_finite() || num <= 0.0 || den <= 0.0 {
                    return Err(failure(
                        "invalid_scale",
                        format!("Invalid scale ratio '{text}'; use e.g. '1:100'"),
                    ));
                }
                num / den
            } else {
                let parsed = trimmed.parse::<f64>().unwrap_or(0.0);
                if !parsed.is_finite() || parsed <= 0.0 {
                    return Err(failure(
                        "invalid_scale",
                        format!("Invalid scale '{text}'; use a positive number or '1:100'"),
                    ));
                }
                parsed
            }
        } else {
            return Err(failure(
                "invalid_scale",
                "scale must be a positive number or ratio string like '1:100'",
            ));
        }
    } else {
        1.0
    })
}

/// The layers a new viewport freezes, given by name or handle.
fn viewport_frozen_layers(
    doc: &document::Document,
    req: &Value,
) -> Result<Vec<document::Handle>, Value> {
    let mut frozen_handles = Vec::new();
    if let Some(list) = req
        .get("freeze_layers")
        .or_else(|| req.get("frozen_layers"))
        .filter(|v| !v.is_null())
    {
        let arr = list.as_array().ok_or_else(|| {
            failure("invalid_request", "freeze_layers must be an array")
        })?;
        for item in arr {
            if let Some(n) = item.as_u64() {
                frozen_handles.push(document::Handle::new(n));
            } else if let Some(s) = item.as_str() {
                let trimmed = s.trim();
                if let Some(layer) = doc.layers.get(trimmed).or_else(|| {
                    doc.layers
                        .iter()
                        .find(|l| l.name.eq_ignore_ascii_case(trimmed))
                }) {
                    frozen_handles.push(layer.handle);
                } else if let Ok(hex) = u64::from_str_radix(trimmed.trim_start_matches("0x"), 16)
                {
                    frozen_handles.push(document::Handle::new(hex));
                } else {
                    return Err(failure(
                        "layer_missing",
                        format!("Unknown layer name or hex handle '{trimmed}' in freeze_layers"),
                    ));
                }
            } else {
                return Err(failure(
                    "invalid_request",
                    "freeze_layers entries must be layer names, hex strings, or integer handles",
                ));
            }
        }
    }
    Ok(frozen_handles)
}

impl OpenCADStudio {
    /// `close` — close a document tab. A dirty
    /// document is refused unless `"discard":true`; discarding clears the
    /// dirty flag so the close path skips the unsaved-changes dialog.
    pub(super) fn control_close(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let index = if let Some(id) = req["document_id"].as_u64() {
            self.tabs
                .iter()
                .position(|t| t.id == id)
                .ok_or_else(|| failure("document_closed", "Document absent"))?
        } else {
            self.active_tab
        };
        if self.tabs[index].is_start {
            self.set_control_result(json!({ "closed": false, "reason": "start_page" }));
            return Ok(Task::none());
        }
        if self.tabs[index].dirty
            && self.tabs[index].block_test.is_none()
            && !req["discard"].as_bool().unwrap_or(false)
        {
            return Err(failure(
                "document_dirty",
                "Save the document or pass discard:true",
            ));
        }
        self.tabs[index].dirty = false;
        let remaining = self.tabs.len();
        // Resolve the stable id now; the message may be handled after other
        // batched messages have shifted `index`.
        let tab_id = self.tabs[index].id;
        // The close may queue async work (autosave cleanup) — return the
        // task so the runtime drives it.
        let close_task = self.update(Message::Tab(TabMsg::Close(tab_id)));
        let closed_document = req["document_id"].as_u64();
        self.set_control_result(json!({
            "closed": true,
            "documents_before": remaining,
            "documents_after": self.tabs.len(),
            "closed_document_id": closed_document,
        }));
        Ok(close_task)
    }

    /// `sysvar` — read/write the curated system-variable registry
    /// (read and write).
    /// `{"op":"sysvar","get":["LTSCALE","EXTMIN"]}` reads; `{"op":"sysvar",
    /// "set":{"MIRRTEXT":0}}` writes (one undo step, validated per name).
    pub(super) fn control_sysvar(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        if let Some(set) = req["set"].as_object() {
            let i = self.active_tab;
            // Validate the complete batch before opening history or changing the
            // document. Apart from making the operation atomic, this keeps a
            // later bad variable from leaving an earlier variable half-applied.
            {
                let document = &self.tabs[i].scene.session.document;
                for (name, value) in set {
                    validate_sysvar(document, name, value)?;
                }
            }

            self.push_undo_snapshot(i, "SYSVAR");
            let mut applied = serde_json::Map::new();
            for (name, value) in set {
                if name.eq_ignore_ascii_case("layoutcreateviewport") {
                    // A profile switch, as the command sets it: not drawing state.
                    self.set_layout_create_viewport(switch_value(value).unwrap_or(true));
                    applied.insert(name.to_ascii_lowercase(), value.clone());
                    continue;
                }
                if name.eq_ignore_ascii_case("clayer") {
                    let layer = value.as_str().ok_or_else(|| {
                        failure("invalid_sysvar_value", "CLAYER must be a layer name")
                    })?;
                    self.set_current_layer_name(i, layer).map_err(|error| {
                        failure(
                            "invalid_sysvar_value",
                            format!("Layer {layer:?} could not be made current: {error}"),
                        )
                    })?;
                } else {
                    let units_before = self.tabs[i].scene.session.document.header.insertion_units;
                    set_sysvar(&mut self.tabs[i].scene.session.document, name, value)?;
                    if name.eq_ignore_ascii_case("insunits") {
                        self.tabs[i].scene.insertion_units_changed(units_before);
                    }
                    if name.eq_ignore_ascii_case("osmode") {
                        self.adopt_osmode(self.tabs[i].scene.session.document.header.object_snap_mode);
                    }
                }
                // System variables are persisted drawing state, not merely a
                // UI preference. CLAYER is already marked dirty by the unified
                // layer path; keeping this assignment for every variable makes
                // mixed batches follow the same contract.
                self.tabs[i].dirty = true;
                applied.insert(name.to_ascii_lowercase(), value.clone());
            }
            self.set_control_result(json!({ "set": applied }));
        }
        if let Some(get) = req["get"].as_array() {
            let scene = &self.tabs[self.active_tab].scene;
            let selection_cycling = self.selection_ui.selection_cycling;
            let mut values = serde_json::Map::new();
            for name in get {
                let name = name.as_str().unwrap_or("");
                let live = self.live_drafting_aid(name).map(Value::from);
                values.insert(
                    name.to_ascii_lowercase(),
                    live.or_else(|| read_sysvar(scene, name, selection_cycling)).ok_or_else(|| {
                        failure(
                            "unknown_sysvar",
                            format!(
                                "Unknown system variable '{name}'. Readable: {}",
                                READABLE_SYSVARS.join(", ")
                            ),
                        )
                    })?,
                );
            }
            self.set_control_result(json!({ "values": values }));
        }
        if req.get("get").is_none() && req.get("set").is_none() {
            return Err(failure(
                "get_or_set_required",
                "Supply get:[names] and/or set:{name:value}",
            ));
        }
        Ok(Task::none())
    }

    /// `layout_create` — add a layout with the default A4 page setup and,
    /// unless `viewport` is false (default: LAYOUTCREATEVIEWPORT), its
    /// first viewport onto the model.
    pub(super) fn control_layout_create(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let name = validated_layout_name(string(req, "name")?)?;
        let i = self.active_tab;
        if self.tabs[i]
            .scene
            .layout_names()
            .iter()
            .any(|n| n.eq_ignore_ascii_case(&name))
        {
            return Err(failure(
                "layout_exists",
                format!("Layout '{name}' already exists"),
            ));
        }
        self.push_undo_snapshot(i, "LAYOUTCREATE");
        self.tabs[i]
            .scene
            .add_layout(&name)
            .map_err(|e| failure("layout_failed", e))?;
        let plot_style = self
            .plot_style_panel.active_plot_style
            .as_ref()
            .map(|style| style.name.clone())
            .unwrap_or_default();
        let layout_flags =
            i16::from(
                self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .paper_space_linetype_scaling,
            ) | (i16::from(self.tabs[i].scene.session.document.header.paper_space_limit_check) << 1);
        for obj in self.tabs[i].scene.session.document.objects.values_mut() {
            if let document::objects::ObjectType::Layout(layout) = obj {
                if layout.name == name {
                    layout.flags = layout_flags;
                    crate::scene::apply_default_page_setup(layout, &plot_style);
                    break;
                }
            }
        }
        self.tabs[i].scene.ensure_sheet_viewport(&name);
        let scene = &mut self.tabs[i].scene;
        let create_viewport = scene.layout_setup.create_viewport;
        scene.layout_setup.create_viewport = req["viewport"].as_bool().unwrap_or(create_viewport);
        scene.initialize_layout_default_viewport(&name);
        scene.layout_setup.create_viewport = create_viewport;
        // Asked for with or without a viewport, the layout is as it is to
        // be: a page setup, a plot or opening it adds no first viewport.
        if req["viewport"].is_boolean() && scene.layout_setup.unopened_layouts.remove(&name) {
            scene.fit_layout_sheet(&name);
        }
        self.tabs[i].dirty = true;
        let layouts = self.tabs[i].scene.layout_names();
        self.set_control_result(json!({ "layout": name, "layouts": layouts }));
        Ok(Task::none())
    }

    /// `layout_rename` — rename a paper layout and its dictionary entry.
    pub(super) fn control_layout_rename(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        if self.tabs[i].active_block_edit.is_some() {
            return Err(failure(
                "block_editor_active",
                "Close the block editor before renaming layouts",
            ));
        }
        let name = canonical_layout_name(&self.tabs[i].scene, string(req, "name")?)?;
        if name == "Model" {
            return Err(failure(
                "layout_protected",
                "The Model layout cannot be renamed",
            ));
        }
        let new_name = validated_layout_name(string(req, "new_name")?)?;
        if name == new_name {
            return Err(failure(
                "layout_name_unchanged",
                "The new layout name matches the current one",
            ));
        }
        if self.tabs[i]
            .scene
            .layout_names()
            .iter()
            .any(|existing| existing != &name && existing.eq_ignore_ascii_case(&new_name))
        {
            return Err(failure(
                "layout_exists",
                format!("Layout '{new_name}' already exists"),
            ));
        }
        self.push_undo_snapshot(i, "LAYOUT RENAME");
        self.tabs[i].scene.rename_layout(&name, &new_name);
        if self.tabs[i].scene.session.current_layout == name {
            self.tabs[i].scene.set_current_layout(new_name.clone());
        }
        self.tabs[i].dirty = true;
        let current = self.tabs[i].scene.session.current_layout.clone();
        let layouts = self.tabs[i].scene.layout_names();
        self.set_control_result(json!({
            "name": name,
            "new_name": new_name,
            "current": current,
            "layouts": layouts,
        }));
        Ok(Task::none())
    }

    /// `layout_activate` — make an existing model or paper layout current.
    pub(super) fn control_layout_activate(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        if self.tabs[i].active_block_edit.is_some() {
            return Err(failure(
                "block_editor_active",
                "Close the block editor before switching layouts",
            ));
        }
        let name = canonical_layout_name(&self.tabs[i].scene, string(req, "name")?)?;
        let task = self.on_layout_switch_view_only(name.clone());
        let current = self.tabs[i].scene.session.current_layout.clone();
        self.set_control_result(json!({ "layout": name, "current": current }));
        Ok(task)
    }

    /// `layout_delete` — delete a paper layout, falling back to Model when active.
    pub(super) fn control_layout_delete(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        if self.tabs[i].active_block_edit.is_some() {
            return Err(failure(
                "block_editor_active",
                "Close the block editor before deleting layouts",
            ));
        }
        let name = canonical_layout_name(&self.tabs[i].scene, string(req, "name")?)?;
        if name == "Model" {
            return Err(failure(
                "layout_protected",
                "The Model layout cannot be deleted",
            ));
        }
        let task = self.update(Message::Layout(LayoutMsg::Delete(name.clone())));
        let current = self.tabs[i].scene.session.current_layout.clone();
        let layouts = self.tabs[i].scene.layout_names();
        self.set_control_result(json!({
            "deleted": name,
            "current": current,
            "layouts": layouts,
        }));
        Ok(task)
    }

    /// `page_setup_set` — write a layout's plot configuration
    /// Explicit fields win; everything else
    /// keeps the layout's stored setup. Paper names resolve through the
    /// catalog; scales are `"fit"` or `"paper:drawing"` like `"1:100"`.
    pub(super) fn control_page_setup_set(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        let layout = canonical_layout_name(&self.tabs[i].scene, string(req, "layout")?)?;
        let mut ps = self.tabs[i]
            .scene
            .session.plot_settings_for(&layout)
            .unwrap_or_else(|| document::objects::PlotSettings::new(String::new()));
        if let Some(paper) = req["paper"].as_str().filter(|p| !p.is_empty()) {
            let resolved = crate::io::paper_catalog::resolve(paper)
                .ok_or_else(|| failure("invalid_paper", format!("Unknown paper '{paper}'")))?;
            ps.paper_size = resolved.canonical.to_string();
            let (width, height) = resolved.portrait_mm();
            ps.paper_width = width;
            ps.paper_height = height;
        }
        if let Some(roll_w) = req["roll_width"].as_f64() {
            self.fit_page_to_roll(i, &layout, roll_w, req, &mut ps)?;
        }
        if let Some(orientation) = req["orientation"].as_str() {
            if orientation.eq_ignore_ascii_case("portrait") {
                set_page_orientation(&mut ps, false);
            } else if orientation.eq_ignore_ascii_case("landscape") {
                set_page_orientation(&mut ps, true);
            } else {
                return Err(failure(
                    "invalid_orientation",
                    "orientation must be portrait or landscape",
                ));
            }
        }
        if let Some(fit) = req["fit"].as_bool() {
            if fit {
                ps.set_scale_to_fit();
                ps.flags.use_standard_scale = true;
            } else {
                ps.scale_type = document::objects::ScaledType::CustomScale;
                ps.flags.use_standard_scale = false;
            }
        }
        if let Some(scale) = req["scale"].as_str().filter(|s| !s.is_empty()) {
            let parsed = scale.split_once(':').and_then(|(a, b)| {
                let numerator = a.trim().parse::<f64>().ok()?;
                let denominator = b.trim().parse::<f64>().ok()?;
                (numerator > 0.0 && denominator > 0.0).then_some((numerator, denominator))
            });
            let Some((numerator, denominator)) = parsed else {
                return Err(failure(
                    "invalid_scale",
                    "scale must look like \"1:100\" (paper:drawing, both > 0)",
                ));
            };
            ps.scale_numerator = numerator;
            ps.scale_denominator = denominator;
            ps.scale_type = document::objects::ScaledType::CustomScale;
            ps.standard_scale_factor = numerator / denominator;
            ps.flags.use_standard_scale = false;
        }
        if let Some(center) = req["center"].as_bool() {
            ps.flags.plot_centered = center;
        }
        if let Some(style) = req["plot_style"].as_str() {
            ps.current_style_sheet = style.to_owned();
            ps.flags.plot_plot_styles = !style.is_empty();
        }
        for (key, origin) in [
            ("offset_x", &mut ps.origin_x),
            ("offset_y", &mut ps.origin_y),
        ] {
            if req.get(key).is_some() {
                let Some(value) = req[key].as_f64().filter(|value| value.is_finite()) else {
                    return Err(failure(
                        "invalid_offset",
                        format!("{key} must be a finite number in mm"),
                    ));
                };
                *origin = value;
            }
        }
        if let Some(area) = req["area"].as_str() {
            use document::objects::PlotType;
            ps.plot_type = if area.eq_ignore_ascii_case("extents") {
                PlotType::Extents
            } else if area.eq_ignore_ascii_case("display") {
                PlotType::LastScreenDisplay
            } else if area.eq_ignore_ascii_case("limits") {
                PlotType::Limits
            } else if area.eq_ignore_ascii_case("layout") {
                PlotType::Layout
            } else if area.eq_ignore_ascii_case("window") {
                PlotType::Window
            } else {
                return Err(failure(
                    "invalid_area",
                    "area must be extents, display, limits, layout or window",
                ));
            };
        }
        if ps.plot_type == document::objects::PlotType::Window
            && req["area"].as_str().is_some_and(|area| area.eq_ignore_ascii_case("window"))
            && req.get("window").is_none()
        {
            return Err(failure(
                "window_required",
                "Supply window:[x0,y0,x1,y1] when area is window",
            ));
        }
        if let Some(value) = req.get("window") {
            set_page_window(value, &mut ps)?;
        }
        self.push_undo_snapshot(i, "PAGESETUP");
        if !self.tabs[i].scene.set_layout_plot_settings(&layout, &ps) {
            return Err(failure(
                "layout_missing",
                format!("Layout '{layout}' vanished"),
            ));
        }
        if let Some(on) = req["transparency"].as_bool() {
            self.tabs[i].scene.set_layout_plot_transparency(&layout, on);
        }
        // Only a layout that was never opened gets its first viewport; one
        // whose viewports the user erased stays as it is.
        if layout != "Model" && self.tabs[i].scene.layout_setup.unopened_layouts.remove(&layout) {
            self.tabs[i].scene.initialize_layout_default_viewport(&layout);
        }
        self.tabs[i].dirty = true;
        self.set_control_result(json!({
            "layout": layout,
            "paper": ps.paper_size,
            "scale": json!({
                "numerator": ps.scale_numerator,
                "denominator": ps.scale_denominator,
                "fit": ps.is_scale_to_fit(),
            }),
            "plot_style": ps.current_style_sheet,
        }));
        Ok(Task::none())
    }

    /// Makes the page as wide as the roll and as long as the drawing on it.
    fn fit_page_to_roll(
        &mut self,
        i: usize,
        layout: &str,
        roll_w: f64,
        req: &Value,
        ps: &mut document::objects::PlotSettings,
    ) -> Result<(), Value> {
        if !roll_w.is_finite() || roll_w <= 10.0 {
            return Err(failure(
                "invalid_roll_width",
                "roll_width must be a finite width in mm greater than 10",
            ));
        }
        let margin = req["roll_margin"]
            .as_f64()
            .filter(|m| m.is_finite() && *m >= 0.0)
            .unwrap_or(20.0);
        let block_handle = self.tabs[i].scene.layout_block_handle(layout);
        // Measured as that layout shows it: the annotative objects on its
        // sheet follow its own ANNOALLVISIBLE and its sheet's scale, not
        // the current layout's.
        let content_len = self.tabs[i]
            .scene
            .with_transient_layout(layout, |scene| scene.visible_block_bounds(block_handle))
            .map(|(min, max)| {
                let dx = (max.x - min.x).abs();
                let dy = (max.y - min.y).abs();
                // Choose the span along the roll length (longer axis when landscape).
                dx.max(dy)
            })
            .unwrap_or(roll_w);
        let raw_len = (content_len + 2.0 * margin).max(roll_w.min(210.0));
        let roll_len = (raw_len / 10.0).ceil() * 10.0;
        let (short_mm, long_mm) = if roll_w <= roll_len {
            (roll_w, roll_len)
        } else {
            (roll_len, roll_w)
        };
        ps.paper_width = short_mm;
        ps.paper_height = long_mm;
        ps.paper_size = format!("UserDefinedMetric_({short_mm:.2}_x_{long_mm:.2}_MM)");
        ps.margins = document::objects::PaperMargin::new(margin, margin, margin, margin);
        set_page_orientation(ps, roll_len > roll_w);
        Ok(())
    }

    /// `viewport_create` — declaratively create a Paper Space viewport on a
    /// target layout (without switching the active tab) with paper rectangle,
    /// model center, scale (`"1:100"` or numeric), lock flag, and frozen layers.
    pub(super) fn control_viewport_create(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        let layout = if let Some(raw) = req.get("layout").filter(|v| !v.is_null()) {
            let raw_str = raw
                .as_str()
                .ok_or_else(|| failure("invalid_request", "layout must be a string"))?;
            canonical_layout_name(&self.tabs[i].scene, raw_str)?
        } else {
            self.tabs[i].scene.session.current_layout.clone()
        };
        if layout.eq_ignore_ascii_case("Model") {
            return Err(failure(
                "model_space_unsupported",
                "Viewports can only be created on Paper Space layouts",
            ));
        }

        let rect = viewport_rect(req)?;
        let width = (rect[2] - rect[0]).abs();
        let height = (rect[3] - rect[1]).abs();
        if !width.is_finite() || !height.is_finite() || width <= 1e-6 || height <= 1e-6 {
            return Err(failure(
                "invalid_rect",
                "rect must have positive width and height",
            ));
        }
        let center = document::types::Vector3::new(
            (rect[0] + rect[2]) * 0.5,
            (rect[1] + rect[3]) * 0.5,
            0.0,
        );

        let model_center = viewport_model_center(req)?;
        let scale = viewport_scale(req)?;

        let locked = req["locked"].as_bool().unwrap_or(false);
        let layer_name = req["layer"].as_str().filter(|l| !l.is_empty());

        let frozen_handles = viewport_frozen_layers(&self.tabs[i].scene.session.document, req)?;

        self.push_undo_snapshot(i, "VIEWPORTCREATE");
        let mut added_layer = false;
        if let Some(l_name) = layer_name {
            let doc = &mut self.tabs[i].scene.session.document;
            if !doc.layers.contains(l_name) {
                let mut layer_record = document::tables::Layer::new(l_name.to_string());
                layer_record.handle = doc.allocate_handle();
                added_layer = doc.layers.add(layer_record).is_ok();
            }
        }

        let mut vp = document::entities::Viewport::new();
        vp.center = center;
        vp.width = width;
        vp.height = height;
        vp.view_direction = document::types::Vector3::UNIT_Z;
        vp.view_target = model_center;
        vp.custom_scale = scale;
        vp.view_height = height / scale;
        vp.status.locked = locked;
        vp.frozen_layers = frozen_handles.clone();
        if let Some(l_name) = layer_name {
            vp.common.layer = l_name.to_string();
        }
        vp.turn_on();

        let (handle, vp_id) = self.tabs[i]
            .scene
            .with_transient_layout(&layout, |scene| {
                let id = scene.next_viewport_id();
                vp.id = id;
                let h = scene.add_entity(document::EntityType::Viewport(Box::new(vp)));
                (h, id)
            });
        if handle.is_null() {
            self.discard_last_undo_entry(i);
            return Err(failure("create_failed", "Could not create viewport"));
        }
        if added_layer {
            // A new layer may affect existing block members.
            self.post_ref_op(i);
        } else {
            // add_entity already journalled the viewport. There is no
            // reference reload here: repopulating all hatches, meshes and
            // images would invalidate every model definition before a grip.
            self.refresh_layer_panel();
            self.refresh_properties();
        }
        self.tabs[i].dirty = true;
        self.set_control_result(json!({
            "handle": format!("{:X}", handle.value()),
            "id": vp_id,
            "layout": layout,
            "center": [center.x, center.y],
            "width": width,
            "height": height,
            "model_center": [model_center.x, model_center.y, model_center.z],
            "scale": scale,
            "locked": locked,
            "frozen_layers": frozen_handles.iter().map(|h| format!("{:X}", h.value())).collect::<Vec<_>>(),
        }));
        Ok(Task::none())
    }

    /// `entities_copy_to` — copy entities into another open document
    /// The dependency snapshot the interactive copy takes travels with them:
    /// referenced layers, linetypes and styles, and every block definition the
    /// source holds for the copied references — transitively, with its object
    /// graph — so a moved reference keeps pointing at a record the target has.
    /// A reference whose definition the source itself does not hold stays a
    /// dangling reference here, as it does when the drawing is loaded, and the
    /// audit reports it. The new handles are returned.
    pub(super) fn control_entities_copy_to(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let handles = crate::app::control::entities::hex_handles(req, "handles")?;
        let target = req["target_document_id"]
            .as_u64()
            .or_else(|| req["document_id"].as_u64())
            .ok_or_else(|| failure("document_required", "Supply the target document_id"))?;
        let source_index = self.active_tab;
        let target_index = self
            .tabs
            .iter()
            .position(|t| t.id == target)
            .ok_or_else(|| failure("document_closed", "Target document absent"))?;
        crate::app::control::entities::require_existing(
            &self.tabs[source_index].scene.session.document,
            &handles,
        )?;

        // Snapshot out of the source first so the two tabs never borrow together.
        use crate::app::command_driver::clipboard::{
            copy_to_clipboard_kernel, finish_paste_in_scene, paste_entities_kernel, PasteSpace,
        };
        let (cloned, deps) =
            copy_to_clipboard_kernel(&self.tabs[source_index].scene.session.document, &handles);

        self.push_undo_snapshot(target_index, "COPYTO");
        let created: Vec<String> = {
            let scene = &mut self.tabs[target_index].scene;
            // New geometry lands in the space the target is editing: its block
            // editor session, a paper layout with no active viewport, or model.
            let layout = scene.session.current_layout.clone();
            let space = match scene.block_edit.block_edit_block {
                Some(block) => PasteSpace::Block(block),
                None if layout != "Model" && scene.session.active_viewport.is_none() => {
                    PasteSpace::Layout(&layout)
                }
                None => PasteSpace::Model,
            };
            // As in an interactive paste, the scales the copied objects keep
            // are matched by name: a drawing that owns none gets its standard
            // set first.
            if deps.keeps_annotation_scales() {
                scene.ensure_real_scale_list();
            }
            let first_new_handle = scene.session.document.next_handle();
            let records_before = scene.session.document.block_records.len();
            let (by_index, handle_map) =
                paste_entities_kernel(&mut scene.session.document, &cloned, &deps, None, space);
            for linetype in cloned.iter().map(|e| e.common().linetype.clone()) {
                // The kernel copies the records the source declares; a linetype
                // it only names still needs this drawing's catalogue entry.
                crate::io::linetypes::ensure_catalog_linetype(&mut scene.session.document, &linetype);
            }
            // Same Scene half an interactive paste runs, so a copied image,
            // hatch, group or constraint arrives wired the way a pasted one does.
            finish_paste_in_scene(
                scene,
                &deps,
                &by_index,
                &handle_map,
                records_before,
                first_new_handle,
            );
            if source_index != target_index {
                ocs_session::view_templates::unlink_all(
                    &mut scene.session.document,
                    by_index.iter().copied(),
                );
            }
            by_index
                .iter()
                .filter(|handle| !handle.is_null())
                .map(|handle| format!("{:X}", handle.value()))
                .collect()
        };
        self.tabs[target_index].dirty = true;
        self.post_ref_op(target_index);
        let created_count = created.len();
        self.set_control_result(json!({
            "document_id": target,
            "created": created,
            "count": created_count,
        }));
        Ok(Task::none())
    }

    /// `group_create` — attach a named group to the listed entities
    /// (stored in the drawing's group dictionary).
    pub(super) fn control_group_create(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let name = string(req, "name")?.to_owned();
        if name.is_empty() {
            return Err(failure("name_required", "Supply a group name"));
        }
        let handles = crate::app::control::entities::hex_handles(req, "handles")?;
        let i = self.active_tab;
        crate::app::control::entities::require_existing(&self.tabs[i].scene.session.document, &handles)?;
        self.push_undo_snapshot(i, "GROUPCREATE");
        let handle = self.tabs[i].scene.create_group(name.clone(), handles);
        self.tabs[i].dirty = true;
        self.set_control_result(json!({
            "group": name,
            "handle": format!("{:X}", handle.value()),
        }));
        Ok(Task::none())
    }

    /// `selection_set_save` — save a named set in the drawing, in one undo
    /// step: the same sets NAMEDSEL saves and recalls.
    pub(super) fn control_selection_set_save(
        &mut self,
        req: &Value,
    ) -> Result<Task<Message>, Value> {
        use crate::app::commands::NamedSelectionSaveError;
        let name = string(req, "name")?.to_owned();
        if name.is_empty() {
            return Err(failure("name_required", "Supply a set name"));
        }
        let handles = crate::app::control::entities::hex_handles(req, "handles")?;
        let i = self.active_tab;
        let (_, count) = self
            .save_named_selection_step(i, &name, &handles)
            .map_err(|error| match error {
                NamedSelectionSaveError::InvalidName => failure(
                    "invalid_value",
                    format!("'{name}' is not a valid selection set name"),
                ),
                NamedSelectionSaveError::NothingToSave => {
                    failure("entity_absent", "None of the handles is in the drawing")
                }
            })?;
        let (name, stored) = self.tabs[i]
            .scene
            .named_selection(&name)
            .unwrap_or((name, Vec::new()));
        let stored: Vec<String> = stored.iter().map(|h| format!("{:X}", h.value())).collect();
        self.set_control_result(json!({ "name": name, "handles": stored, "count": count }));
        Ok(Task::none())
    }

    /// `selection_set_load` — recall a set saved in the drawing (the name
    /// without case). With `"select":true` (default) its entities become the
    /// current selection.
    pub(super) fn control_selection_set_load(
        &mut self,
        req: &Value,
    ) -> Result<Task<Message>, Value> {
        let name = string(req, "name")?.to_owned();
        let i = self.active_tab;
        let (name, handles) = self.tabs[i]
            .scene
            .named_selection(&name)
            .ok_or_else(|| failure("selection_set_missing", format!("No set named '{name}'")))?;
        let stored: Vec<String> = handles.iter().map(|h| format!("{:X}", h.value())).collect();
        let select = req["select"].as_bool().unwrap_or(true);
        let mut selected = 0;
        if select {
            let scene = &mut self.tabs[i].scene;
            scene.session.deselect_all();
            for handle in &handles {
                if scene.session.document.get_entity(*handle).is_some() {
                    scene.select_entity(*handle, false);
                    selected += 1;
                }
            }
            // The selection this replaces was what the panel and the grip
            // overlay were built from; same rebuild the `select` op runs.
            self.refresh_properties();
        }
        self.set_control_result(json!({
            "name": name,
            "handles": stored,
            "selected": selected,
        }));
        Ok(Task::none())
    }

    /// `new` with `"template"` — the web build reads no files from a path, so
    /// a template is refused there rather than silently ignored.
    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn apply_template(&mut self, _template: &str) -> Result<(), Value> {
        Err(failure(
            "invalid_request",
            "starting from a template needs the desktop build",
        ))
    }

    /// `new` with `"template"` — start an untitled drawing from a DWG/DXF/DWT
    /// file. Tables and styles come from the template; the document keeps no
    /// source path.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn apply_template(&mut self, template: &str) -> Result<(), Value> {
        let path = std::path::PathBuf::from(template);
        let bytes = self
            .read_drawing(&path)
            .map_err(|e| failure("template_missing", e))?;
        // DWT is a DWG-family file, but the io dispatcher keys on the file
        // extension — hand it a .dwg name and point the document's source
        // path back at the real template.
        let load_path = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dwt"))
        {
            path.with_extension("dwg")
        } else {
            path.clone()
        };
        let mut document = crate::io::load_bytes_finalized(&load_path, bytes)
            .map_err(|e| failure("template_failed", e))?;
        document.source_path = Some(path.to_string_lossy().into_owned());
        // The template keeps its identity; the drawing started from it is new.
        document.header.fingerprint_guid = crate::scene::block_authoring::new_guid();
        // It records the code page of the system it is started on.
        document.header.code_page = crate::sys::new_drawing_code_page();
        let i = self.active_tab;
        {
            let scene = &mut self.tabs[i].scene;
            scene.clear();
            scene.session.document = document;
            scene.sync_annotation_scale_from_header();
            scene.load_named_parameters_from_document();
            scene.load_parametric_constraints_from_document();
            scene.models.material_base_dir = None;
            scene.rebuild_derived_caches();
        }
        crate::app::style_ops::ensure_standard_styles(&mut self.tabs[i].scene.session.document);
        // New objects go on the template's current layer, as in an opened drawing.
        let header = &self.tabs[i].scene.session.document.header;
        self.tabs[i].active_layer = header.current_layer_name.clone();
        self.tabs[i].adopt_saved_ucs_on_open();
        // The template's saved view and its grid/snap state, as an opened
        // drawing gets them (#2198).
        self.tabs[i].scene.restore_saved_camera();
        self.adopt_view_display(i);
        self.tabs[i].current_path = None;
        self.tabs[i].is_start = false;
        self.tabs[i].dirty = true;
        self.tabs[i].reset_automated_drawing_references();
        // A whole document just became resident in the tab (API v9): the
        // boundary announces `DocumentOpened` once.
        self.tabs[i].note_document_loaded(None);
        Ok(())
    }

    /// `file_identity` — stable per-document GUID (the drawing's SPMDOCUNIQUE value,
    /// Catalog §1.6). The identity lives on a single invisible marker text
    /// at the origin carrying the XData application "SPMDOCUNIQUE" — the
    /// same marker SPM.ACAD writes — so it survives save/open round trips.
    /// Idempotent get-or-create; `"renew":true` rewrites the marker with a
    /// fresh GUID instead of adding a second one.
    pub(super) fn control_file_identity(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let renew = req["renew"].as_bool().unwrap_or(false);
        let i = self.active_tab;
        let marker = find_file_identity_marker(&self.tabs[i].scene.session.document);
        if !renew {
            if let Some(handle) = marker {
                if let Some(identity) = marker_identity(&self.tabs[i].scene.session.document, handle) {
                    self.set_control_result(json!({ "identity": identity, "created": false }));
                    return Ok(Task::none());
                }
            }
        }
        let identity = new_guid_v4();
        self.push_undo_snapshot(i, "FILEIDENTITY");
        match marker {
            Some(handle) => {
                crate::scene::view::dispatch::set_entity_xdata(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    FILE_IDENTITY_APP,
                    Some(vec![document::xdata::XDataValue::String(identity.clone())]),
                );
            }
            None => {
                let mut text = document::entities::Text::with_value(
                    FILE_IDENTITY_APP,
                    document::types::Vector3::ZERO,
                )
                .with_height(0.0001);
                text.common.invisible = true;
                let handle = self.tabs[i]
                    .scene
                    .add_entity(document::EntityType::Text(Box::new(text)));
                crate::scene::view::dispatch::set_entity_xdata(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    FILE_IDENTITY_APP,
                    Some(vec![document::xdata::XDataValue::String(identity.clone())]),
                );
            }
        }
        self.tabs[i].dirty = true;
        self.post_ref_op(i);
        self.set_control_result(json!({ "identity": identity, "created": true }));
        Ok(Task::none())
    }
}

/// The XData application name that carries a drawing's stable identity.
const FILE_IDENTITY_APP: &str = "SPMDOCUNIQUE";

/// The handle of the entity carrying the file identity, if present.
fn find_file_identity_marker(document: &document::Document) -> Option<document::Handle> {
    document
        .entities()
        .find(|entity| {
            entity
                .common()
                .extended_data
                .get_record(FILE_IDENTITY_APP)
                .is_some()
        })
        .map(|entity| entity.common().handle)
}

/// The identity GUID from the marker entity's XData.
fn marker_identity(document: &document::Document, handle: document::Handle) -> Option<String> {
    let record = document
        .get_entity(handle)?
        .common()
        .extended_data
        .get_record(FILE_IDENTITY_APP)?;
    match record.values.first() {
        Some(document::xdata::XDataValue::String(text)) => Some(text.clone()),
        _ => None,
    }
}

/// A random RFC 4122 version-4 GUID string, from the OS entropy pool.
pub(crate) fn new_guid_v4() -> String {
    use std::fmt::Write as _;
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS entropy unavailable");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The readable registry; `WRITABLE_SYSVARS` is the subset `set` accepts.
const READABLE_SYSVARS: &[&str] = &[
    "celtscale",
    "clayer",
    "constraintstatus",
    "ctextstyle",
    "extmax",
    "extmin",
    "filletrad",
    "insunits",
    "layoutcreateviewport",
    "orthomode",
    "attdia",
    "attreq",
    "attmode",
    "dimassoc",
    "measurement",
    "lunits",
    "luprec",
    "aunits",
    "auprec",
    "dimtxt",
    "dimasz",
    "dimexo",
    "dimscale",
    "psltscale",
    "selectioncycling",
    "msltscale",
    "ltscale",
    "mirrtext",
    "osmode",
    "pdmode",
    "pdsize",
    "textsize",
];

fn read_sysvar(scene: &crate::scene::Scene, name: &str, selection_cycling: i16) -> Option<Value> {
    let header = &scene.session.document.header;
    let value = match name.to_ascii_lowercase().as_str() {
        "ltscale" => json!(header.linetype_scale),
        "pdmode" => json!(header.point_display_mode),
        "pdsize" => json!(header.point_display_size),
        "celtscale" => json!(header.current_entity_linetype_scale),
        "textsize" => json!(header.text_height),
        "filletrad" => json!(crate::modules::draw::defaults::get_fillet_radius()),
        "mirrtext" => json!(i16::from(header.mirror_text)),
        "insunits" => json!(header.insertion_units),
        "orthomode" => json!(i16::from(header.ortho_mode)),
        "attdia" => json!(i16::from(header.attribute_dialog)),
        "attreq" => json!(i16::from(header.attribute_request)),
        "attmode" => json!(header.attribute_visibility),
        "dimassoc" => json!(header.dimension_associativity),
        "measurement" => json!(header.measurement),
        "lunits" => json!(header.linear_unit_format),
        "luprec" => json!(header.linear_unit_precision),
        "aunits" => json!(header.angular_unit_format),
        "auprec" => json!(header.angular_unit_precision),
        "dimtxt" => json!(header.dim_text_height),
        "dimasz" => json!(header.dim_arrow_size),
        "dimexo" => json!(header.dim_ext_line_offset),
        "dimscale" => json!(header.dim_scale),
        "psltscale" => json!(i16::from(header.paper_space_linetype_scaling)),
        "selectioncycling" => json!(selection_cycling),
        "layoutcreateviewport" => json!(i16::from(scene.layout_setup.create_viewport)),
        "msltscale" => json!(i16::from(scene.model_linetype_scaling())),
        "osmode" => json!(header.object_snap_mode),
        "clayer" => json!(header.current_layer_name),
        "ctextstyle" => json!(header.current_text_style_name),
        "extmin" => {
            let (min, _) = scene.model_space_extents_exact()?;
            json!([min.x, min.y, min.z])
        }
        "extmax" => {
            let (_, max) = scene.model_space_extents_exact()?;
            json!([max.x, max.y, max.z])
        }
        // Constraint state per active space: the scope the solver is working
        // in and how much of it is constrained. `dof` is the solver's own
        // derived figure, so it is null until a solve has run.
        // `scene.block_edit.block_edit_block` is the scene-side record that
        // `DocumentTab::current_parametric_scope()` resolves its BEDIT
        // session to; this read only has the scene, so it follows that field.
        "constraintstatus" => {
            use crate::scene::parametric_constraints::ParametricScope;
            let scope = scene
                .block_edit.block_edit_block
                .map(ParametricScope::Block)
                .unwrap_or(ParametricScope::ModelSpace);
            let set = scene.parametric_constraint_set(scope);
            let owner = scope.owner_handle(&scene.session.document);
            json!({
                "scope": scene
                    .session.document
                    .block_records
                    .iter()
                    .find(|record| record.handle == owner)
                    .map(|record| record.name.clone()),
                "constraint_count": set.map_or(0, |set| set.constraints.len()),
                "enabled_count": set.map_or(0, |set| {
                    set.constraints.iter().filter(|constraint| constraint.enabled).count()
                }),
                "dof": set.and_then(|set| set.dof),
            })
        }
        _ => return None,
    };
    Some(value)
}

fn validate_sysvar(document: &document::Document, name: &str, value: &Value) -> Result<(), Value> {
    let failure = |message: &str| crate::app::control::failure("invalid_sysvar_value", message);
    match name.to_ascii_lowercase().as_str() {
        "layoutcreateviewport" => {
            switch_value(value).ok_or_else(|| failure("layoutcreateviewport needs 0 or 1"))?;
        }
        "ltscale" => {
            positive(value, "ltscale", failure)?;
        }
        "pdmode" => {
            integer(value, "pdmode", failure)?;
        }
        "pdsize" => {
            value
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| failure("pdsize needs a finite number"))?;
        }
        "celtscale" => {
            positive(value, "celtscale", failure)?;
        }
        "textsize" => {
            positive(value, "textsize", failure)?;
        }
        "filletrad" => {
            value
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| failure("filletrad needs a finite number >= 0"))?;
        }
        "mirrtext" => {
            // Keep the historical coercion used by set_sysvar: omitted or
            // non-integer values resolve to the enabled state.
        }
        "insunits" => {
            integer(value, "insunits", failure)?;
        }
        "osmode" => {
            value
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| failure("osmode needs an integer"))?;
        }
        "clayer" => {
            let name = value
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| failure("clayer needs a layer name"))?;
            if document.layers.get(name).is_none() {
                return Err(failure(&format!("Layer '{name}' does not exist")));
            }
        }
        "ctextstyle" => {
            let name = value
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| failure("ctextstyle needs a text style name"))?;
            if document.text_styles.get(name).is_none() {
                return Err(failure(&format!("Text style '{name}' does not exist")));
            }
        }
        other => {
            return Err(crate::app::control::failure(
                "unknown_sysvar",
                format!(
                    "System variable '{other}' is read-only or unknown. Writable: {}",
                    "celtscale, clayer, ctextstyle, filletrad, insunits, layoutcreateviewport, ltscale, mirrtext, osmode, pdmode, pdsize, textsize"
                ),
            ))
        }
    }
    Ok(())
}

fn set_sysvar(document: &mut document::Document, name: &str, value: &Value) -> Result<(), Value> {
    validate_sysvar(document, name, value)?;
    let failure = |message: &str| crate::app::control::failure("invalid_sysvar_value", message);
    // The header and the tables are separate fields of the acadrust document;
    // borrow them through it, not through the whole Document.
    let document: &mut document::CadDocument = document;
    let header = &mut document.header;
    match name.to_ascii_lowercase().as_str() {
        "ltscale" => {
            header.linetype_scale = positive(value, "ltscale", failure)?;
        }
        "pdmode" => {
            header.point_display_mode = integer(value, "pdmode", failure)?;
        }
        "pdsize" => {
            header.point_display_size = value.as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                failure("pdsize needs a finite number")
            })?;
        }
        "celtscale" => {
            header.current_entity_linetype_scale = positive(value, "celtscale", failure)?;
        }
        "textsize" => {
            header.text_height = positive(value, "textsize", failure)?;
        }
        "filletrad" => {
            header.fillet_radius = value
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| failure("filletrad needs a finite number >= 0"))?;
            // FILLET starts with this one.
            crate::modules::draw::defaults::set_fillet_radius(header.fillet_radius);
        }
        "mirrtext" => {
            header.mirror_text = value.as_i64().unwrap_or(1) != 0;
        }
        "insunits" => {
            header.insertion_units = integer(value, "insunits", failure)?;
        }
        "osmode" => {
            header.object_snap_mode = value
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| failure("osmode needs an integer"))?;
        }
        "clayer" => {
            let name = value.as_str().filter(|s| !s.is_empty()).ok_or_else(|| {
                failure("clayer needs a layer name")
            })?;
            let handle = document
                .layers
                .get(name)
                .map(|layer| layer.handle)
                .ok_or_else(|| {
                    failure(&format!("Layer '{name}' does not exist"))
                })?;
            header.current_layer_name = name.to_owned();
            header.current_layer_handle = handle;
        }
        "ctextstyle" => {
            let name = value.as_str().filter(|s| !s.is_empty()).ok_or_else(|| {
                failure("ctextstyle needs a text style name")
            })?;
            let handle = document
                .text_styles
                .get(name)
                .map(|style| style.handle)
                .ok_or_else(|| {
                    failure(&format!("Text style '{name}' does not exist"))
                })?;
            header.current_text_style_name = name.to_owned();
            header.current_text_style_handle = handle;
        }
        other => {
            return Err(crate::app::control::failure(
                "unknown_sysvar",
                format!(
                    "System variable '{other}' is read-only or unknown. Writable: {}",
                    "celtscale, clayer, ctextstyle, filletrad, insunits, layoutcreateviewport, ltscale, mirrtext, osmode, pdmode, pdsize, textsize"
                ),
            ))
        }
    }
    Ok(())
}

/// An ON/OFF variable: 0 or 1, or a JSON boolean.
fn switch_value(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| match value.as_i64() {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    })
}

fn positive(value: &Value, name: &str, failure: impl Fn(&str) -> Value) -> Result<f64, Value> {
    value
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| failure(&format!("{name} needs a finite number > 0")))
}

fn integer(value: &Value, name: &str, failure: impl Fn(&str) -> Value) -> Result<i16, Value> {
    value
        .as_i64()
        .and_then(|v| i16::try_from(v).ok())
        .ok_or_else(|| failure(&format!("{name} needs a 16-bit integer")))
}
