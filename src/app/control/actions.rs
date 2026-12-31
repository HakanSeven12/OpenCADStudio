use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::io::plot_style::PlotStyleTableExt as _;
use crate::scene::model::object::PropValue;
pub(crate) use crate::entities::common::color_to_json as color_value;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::properties::PropMsg;
use crate::ui::window::plugin_panel::PluginPanelMsg;

pub(crate) fn control_color(value: &Value) -> Result<document::types::Color, Value> {
    crate::entities::common::color_from_json(value).map_err(|error| failure("invalid_color", error))
}

fn control_lineweight(value: &Value) -> Result<document::types::LineWeight, Value> {
    let raw = value
        .as_i64()
        .and_then(|v| i16::try_from(v).ok())
        .ok_or_else(|| failure("invalid_lineweight", "Use the raw lineweight value"))?;
    let candidate = document::types::LineWeight::from_value(raw);
    crate::ui::properties::lw_options()
        .iter()
        .any(|v| v.0 == candidate)
        .then_some(candidate)
        .ok_or_else(|| failure("invalid_lineweight", "Value is not a standard lineweight"))
}

/// The id a row answers to: its parameter and component for a dynamic row,
/// the palette's static field name otherwise.
pub(crate) fn row_id(p: &crate::scene::model::object::Property) -> String {
    match &p.value {
        PropValue::BlockNumber { key, .. } | PropValue::BlockChoice { key, .. } => {
            crate::scene::block_parameter_properties::field_id(key)
        }
        _ => p.field.to_owned(),
    }
}
/// One Properties-panel row as the control protocol's JSON (`id`, `label`,
/// `kind`, `value`, `options`). The node graph moves values in this form too,
/// so a port's value round-trips through [`OpenCADStudio::set_property_value`].
pub(crate) fn property_json(p: &crate::scene::model::object::Property) -> Value {
    let (kind, value, options) = match &p.value {
        PropValue::ReadOnly(v) | PropValue::ReadOnlyWithTooltip { value: v, .. } => {
            ("readonly", json!(v), Value::Null)
        }
        PropValue::EditText(v) | PropValue::EditNumber(v, _) => ("number", json!(v), Value::Null),
        PropValue::PlainText(v) => ("text", json!(v), Value::Null),
        PropValue::Hyperlink(v) => ("hyperlink", json!(v), Value::Null),
        PropValue::Choice { selected, options }
        | PropValue::ChoiceWithTooltip {
            selected, options, ..
        } => ("choice", json!(selected), json!(options)),
        PropValue::EditChoice { value, options } => {
            ("editable_choice", json!(value), json!(options))
        }
        PropValue::LayerChoice(v) => ("layer", json!(v), Value::Null),
        PropValue::LinetypeChoice(v) => ("linetype", json!(v), Value::Null),
        PropValue::BoolToggle { value, .. } => ("bool", json!(value), Value::Null),
        PropValue::ColorChoice(value) | PropValue::NamedColorChoice { color: value, .. } => {
            ("color", color_value(*value), Value::Null)
        }
        PropValue::ColorVaries => ("color", Value::Null, Value::Null),
        PropValue::LwChoice(value) | PropValue::FieldLwChoice { value, .. } => (
            "lineweight",
            json!(value.value()),
            json!(crate::ui::properties::lw_options()
                .iter()
                .map(|v| v.0.value())
                .collect::<Vec<_>>()),
        ),
        PropValue::LwVaries | PropValue::FieldLwVaries { .. } => (
            "lineweight",
            Value::Null,
            json!(crate::ui::properties::lw_options()
                .iter()
                .map(|v| v.0.value())
                .collect::<Vec<_>>()),
        ),
        PropValue::AttrText { tag, nth, value } => (
            "attribute",
            json!({"tag":tag,"index":nth,"value":value}),
            Value::Null,
        ),
        PropValue::BlockNumber { value, .. } => ("number", json!(value), Value::Null),
        PropValue::BlockChoice {
            selected, options, ..
        } => (
            "choice",
            options
                .get(*selected)
                .map(|label| json!(label))
                .unwrap_or(Value::Null),
            json!(options),
        ),
        other => ("specialized", json!(format!("{other:?}")), Value::Null),
    };
    let mut row =
        json!({"id":row_id(p),"label":p.label,"kind":kind,"value":value,"options":options});
    if let PropValue::BlockNumber {
        key, description, ..
    }
    | PropValue::BlockChoice {
        key, description, ..
    } = &p.value
    {
        row["description"] = json!(description);
        row["component"] = json!(crate::scene::block_parameter_properties::component_id(
            &key.component
        ));
        row["parameter"] = json!(format!("{:X}", key.parameter.value()));
    }
    row
}
pub(super) use ocs_commands::automation::ACTION_NAMES as NAMES;

/// Parse the `at` placement point for `embed_image`: `[x,y]` or `[x,y,z]`.
#[cfg(not(target_arch = "wasm32"))]
fn embed_point(req: &Value) -> Result<document::types::Vector3, Value> {
    let values = req["at"]
        .as_array()
        .filter(|v| (2..=3).contains(&v.len()))
        .ok_or_else(|| failure("invalid_point", "Expected at:[x,y] or [x,y,z]"))?;
    let mut p = [0.0_f64; 3];
    for (i, v) in values.iter().enumerate() {
        p[i] = v
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| failure("invalid_point", "Expected finite coordinates"))?;
    }
    Ok(document::types::Vector3::new(p[0], p[1], p[2]))
}
#[cfg(not(target_arch = "wasm32"))]
fn parse_point_2d(val: &Value) -> Result<[f64; 2], Value> {
    let arr = val
        .as_array()
        .filter(|v| v.len() >= 2)
        .ok_or_else(|| failure("invalid_point", "Expected [x, y]"))?;
    let x = arr[0]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| failure("invalid_point", "Expected finite coordinates"))?;
    let y = arr[1]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| failure("invalid_point", "Expected finite coordinates"))?;
    Ok([x, y])
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_calibrate(
    cal: &Value,
    pixel_width: u32,
    pixel_height: u32,
) -> Result<(document::types::Vector3, f64, f64), Value> {
    let pt_a = cal
        .get("point_a")
        .or_else(|| cal.get("pixel_a"))
        .or_else(|| cal.get("p1"))
        .or_else(|| cal.get("source_a"));
    let pt_b = cal
        .get("point_b")
        .or_else(|| cal.get("pixel_b"))
        .or_else(|| cal.get("p2"))
        .or_else(|| cal.get("source_b"));
    let dist = cal
        .get("distance")
        .or_else(|| cal.get("real_distance"))
        .or_else(|| cal.get("length"))
        .and_then(Value::as_f64);

    if let (Some(pa), Some(pb), Some(d_real)) = (pt_a, pt_b, dist) {
        if !d_real.is_finite() || d_real <= 0.0 {
            return Err(failure(
                "invalid_distance",
                "Calibration distance must be positive",
            ));
        }
        let p1 = parse_point_2d(pa)?;
        let p2 = parse_point_2d(pb)?;
        let d_px = ((p2[0] - p1[0]).powi(2) + (p2[1] - p1[1]).powi(2)).sqrt();
        if d_px <= 1e-6 {
            return Err(failure(
                "invalid_points",
                "Calibration reference points must be distinct",
            ));
        }
        let scale = d_real / d_px;
        let width = pixel_width as f64 * scale;

        let align_to = cal
            .get("align_to")
            .or_else(|| cal.get("origin"))
            .or_else(|| cal.get("target_a"))
            .map(parse_point_2d)
            .transpose()?
            .unwrap_or([0.0, 0.0]);

        let x_ll = align_to[0] - p1[0] * scale;
        let y_ll = align_to[1] - (pixel_height as f64 - p1[1]) * scale;
        return Ok((document::types::Vector3::new(x_ll, y_ll, 0.0), width, scale));
    }

    if let (Some(src_pts), Some(tgt_pts)) = (
        cal.get("source_points").and_then(Value::as_array),
        cal.get("target_points").and_then(Value::as_array),
    ) {
        if src_pts.len() >= 2 && tgt_pts.len() >= 2 {
            let p_s1 = parse_point_2d(&src_pts[0])?;
            let p_s2 = parse_point_2d(&src_pts[1])?;
            let p_t1 = parse_point_2d(&tgt_pts[0])?;
            let p_t2 = parse_point_2d(&tgt_pts[1])?;
            let d_px = ((p_s2[0] - p_s1[0]).powi(2) + (p_s2[1] - p_s1[1]).powi(2)).sqrt();
            let d_cad = ((p_t2[0] - p_t1[0]).powi(2) + (p_t2[1] - p_t1[1]).powi(2)).sqrt();
            if d_px <= 1e-6 {
                return Err(failure(
                    "invalid_points",
                    "Source calibration points must be distinct",
                ));
            }
            let scale = d_cad / d_px;
            let width = pixel_width as f64 * scale;
            let x_ll = p_t1[0] - p_s1[0] * scale;
            let y_ll = p_t1[1] - (pixel_height as f64 - p_s1[1]) * scale;
            return Ok((document::types::Vector3::new(x_ll, y_ll, 0.0), width, scale));
        }
    }

    Err(failure(
        "invalid_calibrate",
        "calibrate requires point_a:[x,y], point_b:[x,y], distance:number, and optional align_to:[x,y]",
    ))
}

/// Reads and decodes an `embed_image` picture.
#[cfg(not(target_arch = "wasm32"))]
type EmbedImageReader = fn(&str) -> Result<crate::io::ole_embed::EmbeddedImage, String>;

#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::EmbedImageRead;
use crate::ui::messages::ViewportMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::BackgroundMsg;

/// Read and decode an `embed_image` picture (run on a worker thread).
#[cfg(not(target_arch = "wasm32"))]
fn read_embed_image(path: &str) -> Result<crate::io::ole_embed::EmbeddedImage, String> {
    crate::io::ole_embed::EmbeddedImage::from_file(std::path::Path::new(path))
}

/// What a control of a plugin panel sends for an action of a client.
fn panel_control_message(
    control: &ocs_plugin_api::dialog::DialogControl,
    action: &str,
    panel_id: &str,
    control_id: &str,
    value: &Value,
) -> Result<PluginPanelMsg, Value> {
    use ocs_plugin_api::dialog::DialogControl;
    let bad_kind = |expected: &str| {
        failure(
            "invalid_request",
            format!("control {control_id} needs action '{expected}'"),
        )
    };
    match (control, action) {
        // A plain (action-less) button: its click is the plugin event
        // itself — the host's bulk keywords and declared commands run
        // through panel_button / dispatch instead.
        (
            DialogControl::Button { action: None, .. }
            | DialogControl::StyledButton { action: None, .. }
            | DialogControl::ImageButton { action: None, .. },
            "click",
        ) => Ok(PluginPanelMsg::ButtonClick(
                panel_id.to_string(),
                control_id.to_string(),
                None,
            )),
        (
            DialogControl::Button { .. }
            | DialogControl::StyledButton { .. }
            | DialogControl::ImageButton { .. },
            "click",
        ) => Err(bad_kind("panel_button (this button declares a command)")),
        (
            DialogControl::Button { .. }
            | DialogControl::StyledButton { .. }
            | DialogControl::ImageButton { .. },
            _,
        ) => {
            Err(bad_kind("click"))
        }
        (DialogControl::ListRow { .. }, "click") => Ok(PluginPanelMsg::ButtonClick(panel_id.to_string(), control_id.to_string(), None)),
        (DialogControl::ListRow { button: Some(_), .. }, "button") => {
            Ok(PluginPanelMsg::RowPart(
                panel_id.to_string(),
                control_id.to_string(),
                "button",
            ))
        }
        (DialogControl::ListRow { tree, .. }, "toggle") if tree.expanded.is_some() => {
            Ok(PluginPanelMsg::RowPart(
                panel_id.to_string(),
                control_id.to_string(),
                "toggle",
            ))
        }
        (
            DialogControl::Checkbox { .. }
            | DialogControl::Popup { .. }
            | DialogControl::ListRow { mark: Some(_), .. },
            "change",
        ) => {
            // The schema contract is the RAW shape (a plain boolean);
            // the tagged `{"Bool": …}` DialogValue JSON is tolerated.
            let pick = value.get("Bool").unwrap_or(value);
            let Some(checked) = pick.as_bool() else {
                return Err(failure(
                    "invalid_request",
                    "checkbox change needs boolean `value`",
                ));
            };
            Ok(PluginPanelMsg::BoolToggle(
                panel_id.to_string(),
                control_id.to_string(),
                checked,
            ))
        }
        (
            DialogControl::Choice { options, .. }
            | DialogControl::RadioGroup { options, .. }
            | DialogControl::Tabs {
                labels: options, ..
            },
            "change",
        ) => {
            let (index, text) = panel_choice(options, value)?;
            Ok(PluginPanelMsg::ChoiceSelect(
                panel_id.to_string(),
                control_id.to_string(),
                index,
                text,
            ))
        }
        (
            DialogControl::Text { .. }
            | DialogControl::Password { .. }
            | DialogControl::Number { .. }
            | DialogControl::Date { .. },
            "change",
        ) => {
            let text = panel_text(value)?;
            Ok(PluginPanelMsg::TextChange(
                panel_id.to_string(),
                control_id.to_string(),
                text,
            ))
        }
        (
            DialogControl::Text { .. }
            | DialogControl::Password { .. }
            | DialogControl::Number { .. }
            | DialogControl::Date { .. }
            | DialogControl::FilePicker { .. }
            | DialogControl::FolderPicker { .. },
            "submit",
        ) => Ok(PluginPanelMsg::Submit(
            panel_id.to_string(),
            control_id.to_string(),
        )),
        (DialogControl::Slider { .. }, "change") => {
            let val = panel_number(value)?;
            Ok(PluginPanelMsg::SliderChange(
                panel_id.to_string(),
                control_id.to_string(),
                val,
            ))
        }
        (DialogControl::ListBox { .. }, "change" | "right_click" | "toggle") => {
            let index = panel_row(value)?;
            let row = match action {
                "right_click" => PluginPanelMsg::ListRightClick,
                "toggle" => PluginPanelMsg::ListToggle,
                _ => PluginPanelMsg::ListSelect,
            };
            Ok(row(
                panel_id.to_string(),
                control_id.to_string(),
                index,
            ))
        }
        (DialogControl::Color { .. }, "change") => Err(bad_kind(
            "change (colors flow through the interactive picker; use the plugin's own draft default)",
        )),
        _ => Err(bad_kind(action)),
    }
}

/// The option a client picks, with its text.
fn panel_choice(options: &[String], value: &Value) -> Result<(usize, String), Value> {
    // RAW: `{index, text?}`; text defaults to options[index],
    // exactly like the rendered widget's selection. Tagged
    // `{"Choice": …}` DialogValue JSON is tolerated.
    let pick = value.get("Choice").unwrap_or(value);
    let Some(index) = pick["index"].as_u64() else {
        return Err(failure(
            "invalid_request",
            "choice change needs {\"index\": <n> (optional \"text\")",
        ));
    };
    let Ok(index) = usize::try_from(index) else {
        return Err(failure("invalid_request", "index out of range"));
    };
    let text = match pick["text"].as_str() {
        Some(text) => text.to_string(),
        None => options.get(index).cloned().unwrap_or_default(),
    };
    Ok((index, text))
}

/// The row of a list a client picks.
fn panel_row(value: &Value) -> Result<usize, Value> {
    let pick = value.get("Choice").unwrap_or(value);
    let Some(index) = pick["index"].as_u64().or_else(|| pick.as_u64()) else {
        return Err(failure(
            "invalid_request",
            "listbox change needs index or {\"index\": <n>}",
        ));
    };
    usize::try_from(index).map_err(|_| failure("invalid_request", "index out of range"))
}

/// Where a client drags a slider to.
fn panel_number(value: &Value) -> Result<f64, Value> {
    let pick = value.get("Number").unwrap_or(value);
    pick.as_f64().filter(|n| n.is_finite()).ok_or_else(|| {
        failure("invalid_request", "slider change needs finite number `value`")
    })
}

/// The draft text a client types into a field.
fn panel_text(value: &Value) -> Result<String, Value> {
    // RAW: a plain string or finite number (the widget sends
    // the draft text); tagged `{"Text": …}` / `{"Number": …}`
    // DialogValue JSON is tolerated.
    let pick = value
        .get("Text")
        .or_else(|| value.get("Number"))
        .unwrap_or(value);
    Ok(if let Some(text) = pick.as_str() {
        text.to_string()
    } else if let Some(number) = pick.as_f64().filter(|n| n.is_finite()) {
        format!("{number}")
    } else {
        return Err(failure(
            "invalid_request",
            "text/number change needs string or finite number `value`",
        ));
    })
}

/// The layouts a plot request names, and whether it asked for all of them.
#[cfg(not(target_arch = "wasm32"))]
fn plot_targets(names: Vec<String>, req: &Value) -> Result<(Vec<String>, bool), Value> {
    let mut every_layout = false;
    let targets = if let Some(raw_list) = req.get("layouts").filter(|v| !v.is_null())
    {
        if req.get("layout").is_some_and(|v| !v.is_null()) {
            return Err(failure(
                "invalid_request",
                "Supply either layout or layouts, not both",
            ));
        }
        let arr = raw_list
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or_else(|| {
                failure(
                    "invalid_request",
                    "layouts must be a non-empty array of layout names",
                )
            })?;
        let mut ordered = Vec::with_capacity(arr.len());
        for item in arr {
            let name = item.as_str().ok_or_else(|| {
                failure("invalid_request", "each entry in layouts must be a string")
            })?;
            let canonical = names
                .iter()
                .find(|existing| existing.eq_ignore_ascii_case(name))
                .cloned()
                .ok_or_else(|| {
                    failure("layout_missing", format!("Layout '{name}' does not exist"))
                })?;
            ordered.push(canonical);
        }
        ordered
    } else {
        let requested = req["layout"].as_str().unwrap_or("Model").to_owned();
        every_layout = requested.eq_ignore_ascii_case("all");
        if every_layout {
            names
        } else {
            vec![names
                .iter()
                .find(|name| name.eq_ignore_ascii_case(&requested))
                .cloned()
                .ok_or_else(|| {
                    failure(
                        "layout_missing",
                        format!("Layout '{requested}' does not exist"),
                    )
                })?]
        }
    };
    Ok((targets, every_layout))
}

/// The plot style table a request names: a file, or a name of the plot styles
/// folder.
#[cfg(not(target_arch = "wasm32"))]
fn load_plot_style(
    style: Option<&str>,
    drawing_base: Option<&std::path::Path>,
) -> Result<Option<crate::io::plot_style::PlotStyleTable>, Value> {
    Ok(match style {
        // An existing file reports its own load error; anything else is
        // looked up by name in the plot styles folder.
        Some(name) if std::path::Path::new(name).is_file() => Some(
            crate::io::plot_style::PlotStyleTable::load(std::path::Path::new(name))
                .map_err(|e| failure("plot_style_invalid", e))?,
        ),
        Some(name) => Some(
            crate::io::plot_style::PlotStyleTable::load_named_at(name, drawing_base)
                .map_err(|e| failure("plot_style_missing", e))?,
        ),
        None => None,
    })
}

/// The plot style files a request brings along.
#[cfg(not(target_arch = "wasm32"))]
fn plot_style_files(req: &Value) -> Result<Option<Vec<std::path::PathBuf>>, Value> {
    req
        .get("plot_style_files")
        .map(|value| {
            value
                .as_array()
                .and_then(|files| {
                    files
                        .iter()
                        .map(|file| file.as_str().map(std::path::PathBuf::from))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| {
                    failure(
                        "invalid_value",
                        "plot_style_files must be an array of file paths",
                    )
                })
        })
        .transpose()
}

/// Puts the paper, scale, placement and output choices of a request over the
/// dialog's.
#[cfg(not(target_arch = "wasm32"))]
fn apply_plot_request(
    req: &Value,
    request: &mut crate::ui::window::plot::PlotDialogState,
) -> Result<(), Value> {
    if let Some(paper) = req["paper"].as_str().filter(|p| !p.is_empty()) {
        request.paper = crate::io::paper_catalog::resolve(paper)
            .ok_or_else(|| failure("invalid_paper", format!("Unknown paper '{paper}'")))?
            .canonical
            .to_string();
        request.paper_width_mm = 0.0;
        request.paper_height_mm = 0.0;
    }
    if let Some(orientation) = req["orientation"].as_str() {
        request.orientation = if orientation.eq_ignore_ascii_case("Portrait") {
            "Portrait".into()
        } else {
            "Landscape".into()
        };
    }
    if let Some(scale) = req["scale"].as_str().filter(|s| !s.is_empty()) {
        request.scale = scale.to_owned();
        request.fit_to_paper = false;
    } else if req.get("fit").is_some() {
        request.fit_to_paper = req["fit"].as_bool().unwrap_or(true);
    }
    request.center = req["center"].as_bool().unwrap_or(true);
    if let Some(offset) = req["offset_x"].as_f64() {
        request.offset_x = offset.to_string();
    }
    if let Some(offset) = req["offset_y"].as_f64() {
        request.offset_y = offset.to_string();
    }
    if let Some(outlines) = req["text_as_outlines"].as_bool() {
        request.text_as_outlines = outlines;
    }
    if let Some(layer_attrs) = req["layer_attributes"].as_bool() {
        request.layer_attributes = layer_attrs;
    }
    if let Some(pdf_layers) = req["pdf_layers"].as_bool() {
        request.pdf_layers = pdf_layers;
    }
    if req.get("upside_down").is_some() {
        request.upside_down = req["upside_down"].as_bool().unwrap_or(false);
    }
    if let Some(shade) = req["shade"].as_str() {
        request.shade = crate::output::plot::SHADE_PLOT_MODES
            .iter()
            .find(|mode| mode.eq_ignore_ascii_case(shade))
            .ok_or_else(|| failure("invalid_value", format!("Unknown shade mode '{shade}'")))?
            .to_string();
    }
    for (key, field) in [
        ("transparency", 0),
        ("lineweights", 1),
        ("merge_lines", 2),
        ("stamp", 3),
        ("non_scaling_stroke", 4),
        ("scale_lineweights", 5),
        ("paperspace_last", 6),
        ("apply_plot_styles", 7),
        ("vector_edges", 8),
    ] {
        if let Some(flag) = req[key].as_bool() {
            match field {
                0 => request.transparency = flag,
                1 => request.lineweights = flag,
                2 => request.merge_lines = flag,
                3 => request.stamp = flag,
                4 => request.non_scaling_stroke = flag,
                5 => request.scale_lw = flag,
                6 => request.paperspace_last = flag,
                7 => request.apply_plot_styles = flag,
                _ => request.vector_edges = flag,
            }
        }
    }
    Ok(())
}

/// Puts the plot area of a request over the dialog's.
#[cfg(not(target_arch = "wasm32"))]
fn apply_plot_area(
    req: &Value,
    request: &mut crate::ui::window::plot::PlotDialogState,
) -> Result<(), Value> {
    let area = req["area"].as_str().unwrap_or("").to_ascii_lowercase();
    match area.as_str() {
        "" => request.area = "Extents".into(),
        "extents" => request.area = "Extents".into(),
        "display" => request.area = "Display".into(),
        "limits" => request.area = "Limits".into(),
        "layout" => request.area = "Layout".into(),
        "window" => {
            let values = req["window"]
                .as_array()
                .filter(|v| v.len() == 4)
                .ok_or_else(|| {
                    failure(
                        "window_required",
                        "area \"window\" needs window:[x0,y0,x1,y1]",
                    )
                })?;
            let coord = |k: usize| {
                values[k].as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                    failure("invalid_window", "window must be four finite numbers")
                })
            };
            request.area = "Window".into();
            request.window = Some((coord(0)?, coord(1)?, coord(2)?, coord(3)?));
        }
        other => return Err(failure("invalid_area", format!("Unknown area '{other}'"))),
    }
    Ok(())
}

/// Puts what a request says outright over a layout's stored page setup.
#[cfg(not(target_arch = "wasm32"))]
fn override_page_setup(
    req: &Value,
    request: &crate::ui::window::plot::PlotDialogState,
    page_dialog: &mut crate::ui::window::plot::PlotDialogState,
) {
    // An explicit area brings its window rect (the "Window"
    // plot branch reads `page_dialog.window`): a named
    // layout's stored setup must not swallow it. Without
    // `area` the request's rect is the dialog's leftover.
    if req.get("area").is_some() {
        page_dialog.area = request.area.clone();
        page_dialog.window = request.window;
    }
    if request.paper_width_mm == 0.0 && !request.paper.is_empty() {
        page_dialog.paper = request.paper.clone();
        page_dialog.paper_width_mm = 0.0;
        page_dialog.paper_height_mm = 0.0;
    }
    if req.get("orientation").is_some() {
        page_dialog.orientation = request.orientation.clone();
    }
    if req.get("scale").is_some() {
        page_dialog.scale = request.scale.clone();
        page_dialog.fit_to_paper = request.fit_to_paper;
    }
    if req.get("center").is_some() {
        page_dialog.center = request.center;
    }
    if req.get("offset_x").is_some() {
        page_dialog.offset_x = request.offset_x.clone();
    }
    if req.get("offset_y").is_some() {
        page_dialog.offset_y = request.offset_y.clone();
    }
    if req.get("upside_down").is_some() {
        page_dialog.upside_down = request.upside_down;
    }
    // Explicit output flags win over the stored page setup too,
    // like paper, scale and area above.
    if req["transparency"].is_boolean() {
        page_dialog.transparency = request.transparency;
    }
    if req["lineweights"].is_boolean() {
        page_dialog.lineweights = request.lineweights;
    }
    if req["merge_lines"].is_boolean() {
        page_dialog.merge_lines = request.merge_lines;
    }
    if req["text_as_outlines"].is_boolean() {
        page_dialog.text_as_outlines = request.text_as_outlines;
    }
    if req["stamp"].is_boolean() {
        page_dialog.stamp = request.stamp;
    }
    if req["non_scaling_stroke"].is_boolean() {
        page_dialog.non_scaling_stroke = request.non_scaling_stroke;
    }
    if req["layer_attributes"].is_boolean() {
        page_dialog.layer_attributes = request.layer_attributes;
    }
    if req["pdf_layers"].is_boolean() {
        page_dialog.pdf_layers = request.pdf_layers;
    }
    if req["scale_lineweights"].is_boolean() {
        page_dialog.scale_lw = request.scale_lw;
    }
    if req["paperspace_last"].is_boolean() {
        page_dialog.paperspace_last = request.paperspace_last;
    }
    if req["vector_edges"].is_boolean() {
        page_dialog.vector_edges = request.vector_edges;
    }
    if req["apply_plot_styles"].is_boolean() {
        page_dialog.apply_plot_styles = request.apply_plot_styles;
    }
    if req["shade"].is_string() {
        page_dialog.shade = request.shade.clone();
    }
}

/// Writes pages into one PDF or SVG file.
#[cfg(not(target_arch = "wasm32"))]
fn export_plot_pages(
    pages: &[crate::output::pdf_export::PdfPageInput],
    path: &str,
    is_svg: bool,
    export_style: Option<&crate::io::plot_style::PlotStyleTable>,
) -> Result<(), Value> {
    let path = std::path::Path::new(path);
    let result = if is_svg {
        crate::output::svg_export::export_svg_pages(pages, path, export_style)
    } else {
        crate::output::pdf_export::export_plot_pdf_pages(pages, path, export_style)
    };
    result.map_err(|e| failure("plot_failed", e))
}

/// Writes one file per layout and lists them.
#[cfg(not(target_arch = "wasm32"))]
fn export_plot_files(
    path: &str,
    targets: &[String],
    pages: &[crate::output::pdf_export::PdfPageInput],
    export_style: Option<&crate::io::plot_style::PlotStyleTable>,
) -> Result<Vec<Value>, Value> {
    let is_svg = path.to_ascii_lowercase().ends_with(".svg");
    // One file per layout: <stem>-<Layout>.pdf/.svg beside the requested
    // path (sheet-by-sheet delivery).
    let stem = path
        .strip_suffix(".pdf")
        .or_else(|| path.strip_suffix(".PDF"))
        .or_else(|| path.strip_suffix(".svg"))
        .or_else(|| path.strip_suffix(".SVG"))
        .unwrap_or(path)
        .to_owned();
    let ext = if is_svg { "svg" } else { "pdf" };
    let mut files = Vec::with_capacity(pages.len());
    for (name, page) in targets.iter().zip(pages) {
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let file = format!("{stem}-{safe}.{ext}");
        export_plot_pages(std::slice::from_ref(page), &file, is_svg, export_style)?;
        files.push(json!({"layout": name, "path": file}));
    }
    Ok(files)
}

/// What a plot changes in the program and puts back when it is done.
#[cfg(not(target_arch = "wasm32"))]
struct PlotState {
    layout: String,
    viewport: Option<document::Handle>,
    psltscale: bool,
    plimcheck: bool,
    dialog: crate::ui::window::plot::PlotDialogState,
    window: Option<(f64, f64, f64, f64)>,
    style: Option<crate::io::plot_style::PlotStyleTable>,
    camera: crate::scene::view::camera::Camera,
    camera_generation: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl PlotState {
    fn of(app: &OpenCADStudio, i: usize) -> Self {
        let scene = &app.tabs[i].scene;
        let header = &scene.session.document.header;
        Self {
            layout: scene.session.current_layout.clone(),
            viewport: scene.session.active_viewport,
            psltscale: header.paper_space_linetype_scaling,
            plimcheck: header.paper_space_limit_check,
            dialog: app.plot_ui.plot_dialog.clone(),
            window: app.plot_ui.plot_window,
            style: app.plot_style_panel.active_plot_style.clone(),
            camera: scene.view_state.camera.borrow().clone(),
            camera_generation: scene.epochs.camera_generation,
        }
    }

    fn restore(self, app: &mut OpenCADStudio, i: usize) {
        let scene = &mut app.tabs[i].scene;
        scene.session.current_layout = self.layout;
        scene.session.active_viewport = self.viewport;
        let header = &mut scene.session.document.header;
        header.paper_space_linetype_scaling = self.psltscale;
        header.paper_space_limit_check = self.plimcheck;
        *scene.view_state.camera.borrow_mut() = self.camera;
        scene.epochs.camera_generation = self.camera_generation;
        app.plot_ui.plot_dialog = self.dialog;
        app.plot_ui.plot_window = self.window;
        app.plot_style_panel.active_plot_style = self.style;
    }
}

impl OpenCADStudio {
    /// `embed_image` — pack the picture at `path` into an OLE2FRAME or linked RasterImage
    /// placed with its lower-left corner at `at` (default width ≈ pixel_width/100).
    /// Supports automatic reference scaling and calibration via `calibrate`:
    /// `{"point_a": [px1, py1], "point_b": [px2, py2], "distance": 6500.0, "align_to": [0, 0]}`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn control_embed_image(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let path = string(req, "path")?.to_string();
        Ok(self.control_embed_image_with(req.clone(), path, read_embed_image))
    }

    /// The picture is read and decoded off the UI thread; it is placed when
    /// the worker ends ([`Self::finish_control_embed_image`]), and the
    /// operation settles then: with its result, or with the failure it
    /// answered at once before (the same `code` and `error`). The reader is
    /// given, so a test can give one that panics.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn control_embed_image_with(
        &mut self,
        req: Value,
        path: String,
        reader: EmbedImageReader,
    ) -> Task<Message> {
        let i = self.active_tab;
        let (tab_id, generation) = (self.tabs[i].id, self.tabs[i].document_generation);
        crate::app::update::background_task(
            "embed_image",
            {
                let path = path.clone();
                move || reader(&path)
            },
            move |read| Message::Background(BackgroundMsg::EmbedImageRead(tab_id, generation, Box::new((req, path, read)))),
        )
    }

    /// The end of the operation's read: the picture is placed in the drawing
    /// the operation started in, as it was placed at once before, and the
    /// operation's result or failure is set.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn finish_control_embed_image(
        &mut self,
        tab_id: u64,
        generation: u64,
        read: EmbedImageRead,
    ) {
        let (req, path, read) = read;
        let image = match read {
            Ok(image) => image,
            Err(error) => {
                self.set_control_failure(failure("embed_failed", error));
                return;
            }
        };
        let Some(i) = self.import_target(tab_id, generation) else {
            self.set_control_failure(failure(
                "document_closed",
                "The drawing to place the picture in was closed or replaced during the read",
            ));
            return;
        };
        if let Err(error) = self.place_embedded_image(i, &req, &path, &image) {
            self.set_control_failure(error);
        }
    }

    /// Place the picture read for `embed_image` request `req` in drawing `i`.
    #[cfg(not(target_arch = "wasm32"))]
    fn place_embedded_image(
        &mut self,
        i: usize,
        req: &Value,
        path: &str,
        image: &crate::io::ole_embed::EmbeddedImage,
    ) -> Result<(), Value> {
        let (at, width, scale) = if let Some(cal) = req.get("calibrate") {
            parse_calibrate(cal, image.pixel_width, image.pixel_height)?
        } else if let (Some(src_pts), Some(tgt_pts)) = (
            req.get("source_points").and_then(Value::as_array),
            req.get("target_points").and_then(Value::as_array),
        ) {
            let dummy = json!({"source_points": src_pts, "target_points": tgt_pts});
            parse_calibrate(&dummy, image.pixel_width, image.pixel_height)?
        } else {
            let default_width = (image.pixel_width as f64 / 100.0).max(1.0);
            let width = req["width"]
                .as_f64()
                .filter(|w| *w > 0.0)
                .unwrap_or(default_width);
            let scale = width / image.pixel_width as f64;
            (embed_point(req)?, width, scale)
        };

        let final_at = if req.get("calibrate").is_none() && req.get("source_points").is_none() {
            at
        } else {
            embed_point(req).unwrap_or(at)
        };
        let final_width = req["width"].as_f64().filter(|w| *w > 0.0).unwrap_or(width);
        let height = final_width * image.pixel_height as f64 / image.pixel_width as f64;

        let layer_name = req["layer"].as_str().filter(|l| !l.is_empty());
        let lock_layer = req["lock_layer"].as_bool().unwrap_or(false);
        let target_layout = super::sheets::optional_layout_target(&self.tabs[i].scene, req)?;

        if req["linked"].as_bool().unwrap_or(false) {
            self.push_undo_snapshot(i, "IMAGEATTACH");
            let handle = {
                let document = &mut self.tabs[i].scene.session.document;
                let mut entity = document::entities::RasterImage::with_size(
                    path,
                    final_at,
                    image.pixel_width as f64,
                    image.pixel_height as f64,
                    final_width,
                    height,
                );
                if let Some(l_name) = layer_name {
                    entity.common.layer = l_name.to_string();
                    if !document.layers.contains(l_name) {
                        let mut layer_record = document::tables::Layer::new(l_name.to_string());
                        layer_record.handle = document.allocate_handle();
                        if lock_layer {
                            layer_record.flags.locked = true;
                        }
                        let _ = document.layers.add(layer_record);
                    } else if lock_layer {
                        if let Some(l) = document.layers.get_mut(l_name) {
                            l.flags.locked = true;
                        }
                    }
                }
                let entity = document::EntityType::RasterImage(Box::new(entity));
                let handle = if let Some((ref layout_name, _)) = target_layout {
                    self.tabs[i]
                        .scene
                        .with_transient_layout(layout_name, |scene| scene.add_entity(entity))
                } else {
                    self.tabs[i].scene.add_entity(entity)
                };
                if handle.is_null() {
                    return Err(failure("embed_failed", "Could not add image"));
                }
                handle
            };
            self.tabs[i].scene.populate_images_from_document();
            if layer_name.is_some() {
                self.refresh_layer_panel();
            }
            self.post_ref_op(i);
            self.set_control_result(json!({
                "handle": format!("{:X}", handle.value()),
                "kind": "RasterImage",
                "path": path,
                "at": [final_at.x, final_at.y, final_at.z],
                "width": final_width,
                "height": height,
                "scale": scale,
                "linked": true,
                "layer": layer_name.unwrap_or("0"),
            }));
            return Ok(());
        }

        self.push_undo_snapshot(i, "IMAGEEMBED");
        let (upper_left, lower_right) = crate::io::ole_embed::corners_from_placement(
            final_at,
            final_width,
            image.aspect(),
        );
        let mut ole = crate::io::ole_embed::build_embedded_ole(image, upper_left, lower_right);
        if let Some(l_name) = layer_name {
            ole.common.layer = l_name.to_string();
            let document = &mut self.tabs[i].scene.session.document;
            if !document.layers.contains(l_name) {
                let mut layer_record = document::tables::Layer::new(l_name.to_string());
                layer_record.handle = document.allocate_handle();
                if lock_layer {
                    layer_record.flags.locked = true;
                }
                let _ = document.layers.add(layer_record);
            } else if lock_layer {
                if let Some(l) = document.layers.get_mut(l_name) {
                    l.flags.locked = true;
                }
            }
        }
        let entity = document::EntityType::Ole2Frame(Box::new(ole));
        let handle = if let Some((ref layout_name, _)) = target_layout {
            self.tabs[i]
                .scene
                .with_transient_layout(layout_name, |scene| scene.add_entity(entity))
        } else {
            self.tabs[i].scene.add_entity(entity)
        };
        if handle.is_null() {
            return Err(failure("embed_failed", "Could not add embedded image"));
        }
        if layer_name.is_some() {
            self.refresh_layer_panel();
        }

        self.post_ref_op(i);
        self.set_control_result(json!({
            "handle": format!("{:X}", handle.value()),
            "kind": "Ole2Frame",
            "path": path,
            "at": [final_at.x, final_at.y, final_at.z],
            "width": final_width,
            "height": height,
            "scale": scale,
            "linked": false,
            "layer": layer_name.unwrap_or("0"),
        }));
        Ok(())
    }

    /// `wblock` — write the named block's entities or the listed entity handles
    /// out to a standalone DWG/DXF file. The open document is not modified, so
    /// this needs no undo snapshot. Format follows the path extension.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn control_wblock(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        if let Some(refusal) = self.read_only_save_refusal() {
            return Err(refusal);
        }
        if self.tabs[self.active_tab].block_test.is_some() {
            return Err(failure(
                "temporary_document",
                "Test Block is temporary and cannot be saved",
            ));
        }
        let path = string(req, "path")?;
        if req["overwrite"].as_bool() != Some(true) && std::path::Path::new(path).exists() {
            return Err(failure(
                "destination_exists",
                "Destination exists; set overwrite=true to replace an existing file",
            ));
        }
        // The export is built from the document as a save writes it: the
        // header's save stamps and the current display form of the geometry.
        let document = self.tabs[self.active_tab].document_for_save();
        // A template base keeps its tables/styles in the exported file
        // (Catalog §2.1: clone from a .dwt/.dwg template).
        let template_base = match req["template"].as_str().filter(|t| !t.is_empty()) {
            Some(template) => Some(
                crate::io::load_file(std::path::Path::new(template))
                    .map_err(|e| failure("template_missing", e))?,
            ),
            None => None,
        };
        let extracted = if let Some(block) = req["block"].as_str() {
            match &template_base {
                Some(base) => {
                    let mut base = base.clone();
                    crate::modules::insert::wblock::extract_block_into(
                        &document,
                        block,
                        &mut base,
                        document.header.insertion_units,
                    )?;
                    Ok(base)
                }
                None => crate::modules::insert::wblock::extract_block_to_doc(
                    &document,
                    block,
                    document.header.insertion_units,
                ),
            }
        } else if let Some(listed) = req["handles"].as_array() {
            let handles: Result<Vec<document::Handle>, Value> = listed
                .iter()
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
                .collect();
            match &template_base {
                Some(base) => {
                    let mut base = base.clone();
                    crate::modules::insert::wblock::extract_entities_into(
                        &document, &handles?, &mut base,
                    )?;
                    Ok(base)
                }
                None => {
                    crate::modules::insert::wblock::extract_entities_to_doc(&document, &handles?)
                }
            }
        } else {
            return Err(failure(
                "selection_required",
                "Supply \"handles\" or \"block\"",
            ));
        };
        let mut extracted = extracted.map_err(|e| failure("wblock_failed", e))?;
        // CF-01.2: optionally shift the export so its overall bounds minimum
        // lands on the origin (SPM.ACAD normalizes cloned drawings to 0,0,0).
        let normalized = req["normalize"].as_bool().unwrap_or(false);
        if normalized {
            crate::modules::insert::wblock::normalize_to_origin(&mut extracted);
        }
        let entities = extracted.entities().count();
        // A .dwt target is written as DWG bytes under a hidden scratch name,
        // then renamed (DWT is a DWG-family file).
        let mut target = std::path::PathBuf::from(path);
        let mut scratch = None;
        let is_dwt = target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dwt"));
        if let Some(file_name) = target.file_name().filter(|_| is_dwt) {
            let hidden =
                target.with_file_name(format!(".{}.tmp.dwg", file_name.to_string_lossy()));
            scratch = Some(std::mem::replace(&mut target, hidden));
        }
        crate::io::save(&extracted, &target).map_err(|e| failure("save_failed", e))?;
        if let Some(final_path) = scratch {
            std::fs::rename(&target, &final_path)
                .map_err(|e| failure("save_failed", format!("rename to .dwt failed: {e}")))?;
        }
        self.set_control_result(json!({
            "path": path,
            "entities": entities,
            "normalized": normalized,
        }));
        Ok(Task::none())
    }

    /// `plot` — render the current drawing to a PDF with every choice taken
    /// from the request instead of the Plot dialog. Reuses the GUI pipeline
    /// (area jobs over `plot_scene_content`, saved page setups for layouts);
    /// dialog/layout/camera state is snapshotted and restored around the
    /// build, exactly like the print-all path. Explicitly supplied request
    /// fields win over a layout's stored page setup; unspecified fields keep
    /// the stored setup (layouts) or the app's plot defaults (Model).
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn control_plot(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        use crate::output::pdf_export::PdfPageInput;

        let path = string(req, "path")?;
        let lower = path.to_ascii_lowercase();
        // SVG shares the plot page with PDF: the writer follows the extension.
        let is_svg = lower.ends_with(".svg");
        if !is_svg && !lower.ends_with(".pdf") {
            return Err(failure("invalid_path", "plot writes .pdf or .svg files"));
        }
        self.before_plot();
        let i = self.active_tab;
        // The solids an interactive open left to the background job print
        // too, as they do for the PLOT command.
        self.tabs[i].scene.finish_pending_meshes();
        let names = self.tabs[i].scene.layout_names();
        let (mut targets, every_layout) = plot_targets(names, req)?;

        // Optional plot style table: a CTB path or a folder-discovered name.
        let style = req["plot_style"].as_str().filter(|s| !s.is_empty());
        let external_tables = plot_style_files(req)?;
        if style.is_some() && external_tables.is_some() {
            return Err(failure(
                "invalid_value",
                "Choose either plot_style or plot_style_files",
            ));
        }
        let drawing_base = crate::io::drawing_dir(&self.tabs[i].scene.session.document);
        let loaded_style = load_plot_style(style, drawing_base)?;

        // Request → dialog vocabulary, before any stored setup is loaded so
        // the explicit choices can be re-applied on top of it.
        let mut request = self.plot_ui.plot_dialog.clone();
        let explicit_scale = req.get("scale").is_some();
        let explicit_fit = req.get("fit").is_some();
        apply_plot_request(req, &mut request)?;
        if let Some(table) = &loaded_style {
            self.plot_style_panel.active_plot_style = Some(table.clone());
            request.style_name = table.name.clone();
            // Selecting a table enables it by default, but an explicit false
            // still wins so callers can keep the table selected without using it.
            request.apply_plot_styles = req["apply_plot_styles"].as_bool().unwrap_or(true);
            request.style_missing = false;
        }
        apply_plot_area(req, &mut request)?;

        // Snapshot everything the pipeline reads or mutates, like print-all.
        let original = PlotState::of(self, i);
        // A requested table is only a fallback when the request enables it.
        // Otherwise `page.plot_style = None` would be undone at export time.
        let export_style = loaded_style.as_ref().filter(|_| request.apply_plot_styles);

        let mut skipped: Vec<String> = Vec::new();
        let mut build = |app: &mut Self| -> Result<Vec<PdfPageInput>, String> {
            let mut pages = Vec::with_capacity(targets.len());
            for name in &targets {
                let is_model = name.eq_ignore_ascii_case("Model");
                app.enter_plot_layout(i, name);
                let mut page_dialog = request.clone();
                page_dialog.paper_space = !is_model;
                if is_model {
                    if page_dialog.area == "Layout" {
                        page_dialog.area = "Extents".into();
                    }
                    // Model has no stored page-setup load below. Honor the
                    // API's documented default rather than a persisted non-fit
                    // dialog preference when neither scale nor fit was
                    // requested.
                    if !explicit_scale && !explicit_fit {
                        page_dialog.fit_to_paper = true;
                    }
                } else if let Some(page_setup) = app.tabs[i].scene.session.plot_settings_for(name) {
                    page_dialog =
                        app.layout_page_dialog(&page_setup, req, &request, loaded_style.as_ref());
                }
                if let Some(files) = &external_tables {
                    app.plot_style_panel.active_plot_style = None;
                    app.use_external_plot_style(i, name, files, &mut page_dialog)?;
                }
                app.plot_ui.plot_dialog = page_dialog;
                app.aim_at_plotted_layout(name, (&original.layout, &original.camera));
                if app.plot_ui.plot_dialog.style_missing && app.plot_ui.plot_dialog.apply_plot_styles {
                    return Err(format!(
                        "Plot style table '{}' is not loaded.",
                        app.plot_ui.plot_dialog.style_name
                    ));
                }
                let page = app.plot_page_of_area();
                let Some(page) = page else {
                    // Asked for every layout, one with nothing to plot (often
                    // an unused Model) is left out instead of stopping the rest.
                    if every_layout {
                        skipped.push(name.clone());
                        continue;
                    }
                    return Err(format!("Layout '{name}' plot area is empty."));
                };
                if !is_svg {
                    app.validate_geopdf_page(&page)?;
                }
                page.validate_plot_styles(export_style)
                    .map_err(|error| format!("Layout {name:?}: {error}"))?;
                pages.push(page);
            }
            Ok(pages)
        };
        let built = build(self);
        original.restore(self, i);
        let pages = built.map_err(|e| failure("plot_failed", e))?;
        if pages.is_empty() {
            return Err(failure("plot_failed", "Every layout's plot area is empty."));
        }
        targets.retain(|name| !skipped.contains(name));
        if req["per_page"].as_bool().unwrap_or(false) {
            let files = export_plot_files(path, &targets, &pages, export_style)?;
            self.set_control_result(json!({
                "files": files,
                "pages": pages.len(),
                "skipped": skipped,
            }));
            return Ok(Task::none());
        }
        // Pages may drop the style when a stored page setup overwrites the
        // dialog's style fields, so the explicit request style rides along as
        // the export-level fallback.
        export_plot_pages(&pages, path, is_svg, export_style)?;
        self.set_control_result(json!({
            "path": path,
            "pages": pages.len(),
            "layouts": targets,
            "skipped": skipped,
            "page_sizes": pages
                .iter()
                .map(|page| json!([page.paper_w, page.paper_h]))
                .collect::<Vec<_>>(),
        }));
        Ok(Task::none())
    }

    /// The dialog a layout plots with: its stored page setup under what the
    /// request says outright.
    #[cfg(not(target_arch = "wasm32"))]
    fn layout_page_dialog(
        &mut self,
        page_setup: &document::objects::PlotSettings,
        req: &Value,
        request: &crate::ui::window::plot::PlotDialogState,
        loaded_style: Option<&crate::io::plot_style::PlotStyleTable>,
    ) -> crate::ui::window::plot::PlotDialogState {
        // Stored page setup first, then the explicit request
        // fields on top (a layout plot's behaviour).
        self.plot_ui.plot_dialog.paper_space = true;
        self.plot_ui.plot_dialog.window = None;
        self.load_plotsettings_into_dialog(page_setup);
        let mut page_dialog = self.plot_ui.plot_dialog.clone();
        page_dialog.paper_space = true;
        override_page_setup(req, request, &mut page_dialog);
        // The requested table wins over the layout's own, which
        // the stored page setup just loaded (or failed to find).
        if let Some(table) = loaded_style {
            self.plot_style_panel.active_plot_style = Some(table.clone());
            page_dialog.style_name = table.name.clone();
            page_dialog.apply_plot_styles =
                req["apply_plot_styles"].as_bool().unwrap_or(true);
            page_dialog.style_missing = false;
            page_dialog.style_error = None;
        }
        page_dialog
    }

    /// Takes a layout's plot style table from the files of the request.
    #[cfg(not(target_arch = "wasm32"))]
    fn use_external_plot_style(
        &mut self,
        i: usize,
        name: &str,
        files: &[std::path::PathBuf],
        page_dialog: &mut crate::ui::window::plot::PlotDialogState,
    ) -> Result<(), String> {
        if page_dialog.apply_plot_styles && !page_dialog.style_name.is_empty() {
            let tab = &self.tabs[i];
            let document = &tab.scene.session.document;
            let named = !document.header.plotstyle_mode;
            let sha256 = tab
                .ifccad_session
                .as_ref()
                .and_then(|session| {
                    session.plot_style_source(document, name, &page_dialog.style_name)
                })
                .and_then(|source| source.source.sha256());
            let table = crate::io::plot_style::resolve_external_table(
                &page_dialog.style_name,
                named,
                sha256,
                files,
            )
            .map_err(|error| format!("Layout {name:?}: {error}"))?;
            page_dialog.style_missing = false;
            page_dialog.style_error = None;
            self.plot_style_panel.active_plot_style = Some(table);
        }
        Ok(())
    }

    /// The page of the area the plot dialog names. `None` when it is empty.
    #[cfg(not(target_arch = "wasm32"))]
    fn plot_page_of_area(&mut self) -> Option<crate::output::pdf_export::PdfPageInput> {
        match self.plot_ui.plot_dialog.area.as_str() {
            "Layout" => Some(self.layout_plot_page_for("Layout")),
            "Display" => self.display_plot_job(),
            "Extents" => self.extents_plot_job(),
            "Limits" => self.limits_plot_job(),
            "Window" => {
                if let Some((x0, y0, x1, y1)) = self.plot_ui.plot_dialog.window {
                    self.plot_ui.plot_window = Some((x0, y0, x1, y1));
                }
                self.window_plot_job()
            }
            _ => None,
        }
    }

    pub(super) fn control_properties(&mut self) -> Value {
        self.refresh_properties();
        json!({"ok":true,"sections":self.tabs[self.active_tab].properties.sections.iter().map(|s|json!({"title":s.title,"properties":s.props.iter().map(property_json).collect::<Vec<_>>()})).collect::<Vec<_>>()})
    }
    /// Read-only view of the open Design Center: its source list, the current
    /// content kind and the items/pick shown in the window.
    pub(super) fn control_design_center(&self) -> Value {
        use crate::ui::window::design_center::KINDS;
        let Some(state) = self.dialogs.design_center.as_ref() else {
            return failure("no_modal", "Design Center is not open");
        };
        json!({
            "ok": true,
            "sources": state.sources.iter().enumerate().map(|(index, (label, _))| json!({
                "index": index,
                "label": label,
                "selected": index == state.source,
            })).collect::<Vec<_>>(),
            "kind": KINDS.get(state.kind).copied().unwrap_or(""),
            "items": state.items,
            "picked": state.picked,
        })
    }

    /// The grips of the current selection, as the viewport shows them.
    pub(super) fn control_grips(&self) -> Value {
        let tab = &self.tabs[self.active_tab];
        let grips = tab
            .selected_grip_handles
            .iter()
            .zip(&tab.selected_grips)
            .map(|(owner, grip)| {
                json!({
                    "handle": format!("{:X}", owner.value()),
                    "grip_id": grip.id,
                    "point": [grip.world.x, grip.world.y, grip.world.z],
                    "shape": format!("{:?}", grip.shape),
                    "moves_entity": grip.is_midpoint,
                    "axis": grip.axis.map(|a| [a.x, a.y, a.z]),
                })
            })
            .collect::<Vec<_>>();
        // API v11: plugin-declared custom grips of the active tab, each marked
        // with its owning plugin. `moves_entity` is false by construction —
        // the host never moves anything for a custom grip; any edit is the
        // plugin's own, at settle.
        #[cfg(target_arch = "wasm32")]
        let plugin_grips: Vec<Value> = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        let visible = crate::plugin::grip_points::visibility(&self.plugin_ui.disabled_plugins);
        #[cfg(not(target_arch = "wasm32"))]
        let plugin_grips = tab
            .plugin_grips
            .query_all(&visible)
            .iter()
            .map(|grip| {
                json!({
                    "plugin": grip.plugin,
                    "grip_id": grip.grip_id,
                    "handle": grip.anchor.map(|handle| format!("{:X}", handle.value())),
                    "point": [grip.point.x, grip.point.y, grip.point.z],
                    "shape": format!("{:?}", grip.shape),
                    "moves_entity": false,
                    "axis": grip.axis.map(|a| [a.x, a.y, a.z]),
                })
            })
            .collect::<Vec<_>>();
        json!({"ok": true, "grips": grips, "plugin_grips": plugin_grips})
    }

    /// Drag one grip of an entity to a world point through the viewport's
    /// own grip gesture: select the entity, engage the grip, move, place.
    /// Object snaps, grid, ortho, polar and tracking are off for the move so
    /// the grip lands on `point`.
    pub(super) fn control_grip_drag(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        // API v11: a `plugin` names the owner of a custom grip — the drag
        // routes to the plugin through the same live machinery the viewport
        // uses (begin → move → settle; preview frames flow; the settle is
        // the plugin's own one-undo-step write).
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(plugin) = req["plugin"].as_str() {
            let grip_id = req["grip_id"]
                .as_u64()
                .ok_or_else(|| failure("invalid_request", "Missing grip_id"))?;
            let to = point(req)?;
            return self.control_plugin_grip_drag(i, plugin, grip_id, to.to_array());
        }
        let target = handle(req)?;
        let grip_id = req["grip_id"]
            .as_u64()
            .ok_or_else(|| failure("invalid_request", "Missing grip_id"))?
            as usize;
        let to = point(req)?;
        self.perform_grip_drag(i, target, grip_id, to.to_array())
            .map_err(|(code, message)| failure(code, message))
    }

    /// The MCP/automation entry for a custom-grip drag (API v11/v12): drive
    /// begin → move → settle through the same lifecycle the viewport runs,
    /// so end-to-end tests exercise exactly one pipeline — including the
    /// v11.1 hardening (deliveries never inline command frames; the settle
    /// is issued without waiting; the watchdog bounds a plugin that never
    /// answers). The op waits, bounded by the settle floor, for the final
    /// result: the settle is the plugin's own one-undo-step write window,
    /// and cancel paths are identical to interactive drags.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn control_plugin_grip_drag(
        &mut self,
        i: usize,
        plugin: &str,
        grip_id: u64,
        to: [f64; 3],
    ) -> Result<Task<Message>, Value> {
        let candidate = {
            let visible = crate::plugin::grip_points::visibility(&self.plugin_ui.disabled_plugins);
            self.tabs[i]
                .plugin_grips
                .find(plugin, grip_id, &visible)
                .ok_or_else(|| {
                    failure(
                        "unknown_grip",
                        "Read plugin_grips for the declaring plugin's grip ids",
                    )
                })?
        };
        // begin → move → settle(issued) → drive pump ticks until the settle
        // finalizes (or the watchdog abandons it). Bounded — the UI route
        // never waits, this automation route may.
        let _ = self.begin_plugin_grip_drag(i, &candidate);
        let _ = self.move_plugin_grip_drag(i, glam::DVec3::new(to[0], to[1], to[2]));
        let _ = self.settle_plugin_grip_drag();
        let completed =
            self.drive_plugin_grip_settle_to_completion(std::time::Duration::from_secs(12));
        if !completed {
            return Err(failure(
                "plugin_settle_timeout",
                "The plugin did not settle its grip drag in time; the delivery was abandoned",
            ));
        }
        Ok(iced::Task::none())
    }

    /// The shared programmatic grip-drag core — one pipeline, three
    /// consumers: the interactive viewport itself (the same
    /// `grip_edit_for_hit` / `on_viewport_move` / `commit_active_grip_edit`
    /// machinery), the MCP `grip_drag` op, and the HostApi `grip_drag`
    /// (API v11). Selects `handle`, engages its grip `grip_id`, moves to
    /// `to` with snaps / ortho / polar / tracking off, and commits: exactly
    /// one undo step labeled like the interactive grip step, byte-exact
    /// restore on undo. Refusal parity with the interactive path: unknown
    /// entity, reference-only designation (gripless), locked layer, unknown
    /// grip id, point out of view.
    pub(in crate::app) fn perform_grip_drag(
        &mut self,
        i: usize,
        target: document::Handle,
        grip_id: usize,
        to: [f64; 3],
    ) -> Result<Task<Message>, (&'static str, &'static str)> {
        if self.tabs.len() <= i {
            return Err(("invalid_request", "Tab does not exist"));
        }
        if self.tabs[i].scene.session.document.get_entity(target).is_none() {
            return Err(("entity_absent", "No entity with that handle"));
        }
        // Picked cells of the target table stay picked: their grips are the
        // cell grips.
        let cells = self.tabs[i]
            .scene
            .session.selection_set.table_cells
            .filter(|cells| cells.table == target);
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.select_entity(target, false);
        if let Some(cells) = cells {
            self.tabs[i].scene.select_table_cells(cells);
        }
        self.refresh_properties();
        let (world, moves_entity) = self.tabs[i]
            .selected_grip_handles
            .iter()
            .zip(&self.tabs[i].selected_grips)
            .find(|(owner, grip)| **owner == target && grip.id == grip_id)
            .map(|(_, grip)| (grip.world, grip.is_midpoint))
            .ok_or_else(|| {
                if self.tabs[i].scene.session.is_reference_only(target) {
                    ("reference_only", "The entity is reference-only")
                } else if self.tabs[i].scene.is_layer_locked(target) {
                    ("layer_locked", "The entity's layer is locked")
                } else {
                    ("unknown_grip", "Read grips for the entity's grip ids")
                }
            })?;
        // A dynamic block parameter grip starts the parameter's point
        // command, as a press on it in the viewport does; the target point
        // answers it.
        if i == self.active_tab
            && crate::app::block_actions::is_test_grip(grip_id)
            && self.start_test_action_grip(target, grip_id)
        {
            let task = self.feed_command(crate::command::StepInput::Point(glam::DVec3::from_array(to)));
            if self.tabs[i].active_cmd.is_some() {
                let _ = self.apply_cmd_result(crate::command::CmdResult::Cancel);
                return Err(("invalid_point", "The parameter grip refused the point"));
            }
            return Ok(task);
        }
        let edit = self.grip_edit_for_hit(i, target, grip_id, moves_entity, world);
        self.tabs[i].active_grip = Some(edit);

        let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let tile = self.tabs[i].scene.active_model_tile_bounds(vw, vh);
        let local = iced::Rectangle {
            width: tile.width,
            height: tile.height,
            ..iced::Rectangle::default()
        };
        let Some(screen) = self.tabs[i]
            .scene
            .view_state.camera
            .borrow()
            .project(glam::DVec3::new(to[0], to[1], to[2]), local)
        else {
            self.cancel_active_grip_edit();
            return Err(("invalid_point", "The point is not in view"));
        };
        let saved = (
            self.snapper.snap_enabled,
            self.snapper.snap3d_enabled,
            self.snapper.grid_snap_on,
            self.snapper.otrack_enabled,
            self.drafting_settings.ortho_mode,
            self.prefs.polar,
        );
        self.snapper.snap_enabled = false;
        self.snapper.snap3d_enabled = false;
        self.snapper.grid_snap_on = false;
        self.snapper.otrack_enabled = false;
        self.drafting_settings.ortho_mode = false;
        self.prefs.polar = false;
        let _ = self.on_viewport_move(iced::Point::new(screen.x + tile.x, screen.y + tile.y));
        (
            self.snapper.snap_enabled,
            self.snapper.snap3d_enabled,
            self.snapper.grid_snap_on,
            self.snapper.otrack_enabled,
            self.drafting_settings.ortho_mode,
            self.prefs.polar,
        ) = saved;
        Ok(self.commit_active_grip_edit())
    }

    /// Click the viewport where `point` (world) shows, as the left button
    /// would, holding Ctrl and/or Shift when `modifiers` names them.
    /// Where a world point shows on the drawing canvas, through the camera
    /// the cursor edits with: an entered viewport's, else the active tile's.
    fn control_world_to_canvas(&self, at: glam::DVec3) -> Result<iced::Point, Value> {
        let scene = &self.tabs[self.active_tab].scene;
        let (vw, vh) = scene.selection.borrow().view.vp_size;
        let (camera, bounds) = scene.viewport_edit_frame((vw, vh)).unwrap_or_else(|| {
            (
                scene.view_state.camera.borrow().clone(),
                scene.active_model_tile_bounds(vw, vh),
            )
        });
        let local = iced::Rectangle {
            width: bounds.width,
            height: bounds.height,
            ..iced::Rectangle::default()
        };
        camera
            .project(at, local)
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .map(|p| iced::Point::new(p.x + bounds.x, p.y + bounds.y))
            .ok_or_else(|| failure("invalid_point", "The point is not in view"))
    }

    pub(super) fn control_click(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let at = point(req)?;
        let modifiers = req["modifiers"].as_str().unwrap_or("").to_ascii_lowercase();
        let cursor = self.control_world_to_canvas(at)?;
        let saved = (self.keys.ctrl_down, self.keys.shift_down);
        self.keys.ctrl_down = modifiers.contains("ctrl");
        self.keys.shift_down = modifiers.contains("shift");
        let tasks = [
            self.update(Message::Viewport(ViewportMsg::Move(cursor))),
            self.update(Message::Viewport(ViewportMsg::LeftPress)),
            self.update(Message::Viewport(ViewportMsg::LeftRelease)),
        ];
        (self.keys.ctrl_down, self.keys.shift_down) = saved;
        Ok(Task::batch(tasks))
    }

    pub(super) fn panel_button_action(
        controls: &[ocs_plugin_api::dialog::DialogControl],
        control_id: &str,
    ) -> Option<String> {
        Self::panel_control(controls, control_id).and_then(|control| match control {
            ocs_plugin_api::dialog::DialogControl::Button { action, .. }
            | ocs_plugin_api::dialog::DialogControl::StyledButton { action, .. }
            | ocs_plugin_api::dialog::DialogControl::ImageButton { action, .. } => action.clone(),
            _ => None,
        })
    }

    /// Find one registered panel control by id, descending Row / Column /
    /// Fields containers exactly like the button-action lookup.
    pub(super) fn panel_control<'a>(
        controls: &'a [ocs_plugin_api::dialog::DialogControl],
        control_id: &str,
    ) -> Option<&'a ocs_plugin_api::dialog::DialogControl> {
        for control in controls {
            match control {
                ocs_plugin_api::dialog::DialogControl::Tabs { id, .. }
                | ocs_plugin_api::dialog::DialogControl::Popup { id, .. }
                    if id == control_id =>
                {
                    return Some(control);
                }
                ocs_plugin_api::dialog::DialogControl::Row { controls, .. }
                | ocs_plugin_api::dialog::DialogControl::Column { controls, .. }
                | ocs_plugin_api::dialog::DialogControl::Sized { controls, .. }
                | ocs_plugin_api::dialog::DialogControl::Scroll { controls, .. }
                | ocs_plugin_api::dialog::DialogControl::Fields { controls, .. }
                | ocs_plugin_api::dialog::DialogControl::Tabs {
                    pages: controls, ..
                }
                | ocs_plugin_api::dialog::DialogControl::Popup { controls, .. } => {
                    if let Some(found) = Self::panel_control(controls, control_id) {
                        return Some(found);
                    }
                }
                other => {
                    let id = match other {
                        ocs_plugin_api::dialog::DialogControl::Button { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::StyledButton { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Text { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Number { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Checkbox { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::ListRow { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Choice { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Color { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::FilePicker { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::FolderPicker { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Date { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Slider { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::RadioGroup { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::ListBox { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Password { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::ImageButton { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Fields { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Table { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::TypedTable { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Label { id, .. }
                        | ocs_plugin_api::dialog::DialogControl::Svg { id, .. } => id,
                        _ => continue,
                    };
                    if id == control_id {
                        return Some(other);
                    }
                }
            }
        }
        None
    }

    /// Automation: fire ONE panel control's real GUI interaction — the exact
    /// message the rendered widget would send — so plugin behavior that has
    /// no declared command (a plain `click` button) and typed control edits
    /// (checkbox/choice/color drafts) stay driveable non-interactively.
    /// No document records, edit_revision or undo state is touched here; the
    /// resulting `PanelAction` remains the plugin's notification.
    pub(super) fn control_panel_action(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let panel_id = req["panel_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| failure("invalid_request", "panel_id is required"))?;
        let control_id = req["control_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| failure("invalid_request", "control_id is required"))?;
        let action = req["action"].as_str().unwrap_or("click");
        let panel = self
            .plugin_panels
            .get(panel_id)
            .ok_or_else(|| failure("panel_not_found", "The requested panel is not registered"))?;
        let control = Self::panel_control(&panel.def.controls, control_id).ok_or_else(|| {
            failure(
                "panel_not_found",
                "The requested panel control does not exist",
            )
        })?;
        let message = panel_control_message(control, action, panel_id, control_id, &req["value"])?;
        Ok(self.update(Message::PluginPanel(message)))
    }

    /// Edit a native panel widget only. This does not touch document records,
    /// entities, edit_revision or undo state; the normal PanelAction remains
    /// a notification and never acquires HostApi.
    pub(super) fn control_panel_input(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let panel_id = req["panel_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| failure("invalid_request", "panel_id is required"))?;
        let control_id = req["control_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| failure("invalid_request", "control_id is required"))?;
        if !self.plugin_panels.contains_key(panel_id) {
            return Err(failure(
                "panel_not_found",
                "The requested panel is not registered",
            ));
        }
        let text = if let Some(text) = req["text"].as_str() {
            text.to_string()
        } else if let Some(value) = req["value"].as_f64().filter(|value| value.is_finite()) {
            value.to_string()
        } else {
            return Err(failure(
                "invalid_request",
                "Supply exact text or a finite numeric value",
            ));
        };
        Ok(self.update(Message::PluginPanel(PluginPanelMsg::TextChange(
            panel_id.to_string(),
            control_id.to_string(),
            text,
        ))))
    }

    /// Activate the declared action of a native panel button through the same
    /// Message used by the actual widget. Only that declared command runs.
    pub(super) fn control_panel_button(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let panel_id = req["panel_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| failure("invalid_request", "panel_id is required"))?;
        let control_id = req["control_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| failure("invalid_request", "control_id is required"))?;
        let panel = self
            .plugin_panels
            .get(panel_id)
            .ok_or_else(|| failure("panel_not_found", "The requested panel is not registered"))?;
        let action = if control_id == "reset" {
            "reset".to_string()
        } else {
            Self::panel_button_action(&panel.def.controls, control_id).ok_or_else(|| {
                failure(
                    "panel_action_not_found",
                    "The requested panel button has no declared action",
                )
            })?
        };
        Ok(self.update(Message::PluginPanel(PluginPanelMsg::ButtonClick(
            panel_id.to_string(),
            control_id.to_string(),
            Some(action),
        ))))
    }

    /// Replay pointer events on the drawing canvas in order, as the mouse
    /// sends them: moves (canvas pixels, or a world point projected through
    /// the editing camera), button presses and releases, and wheel steps.
    /// Each step reports where the cursor landed in the world, so a drag
    /// shows the points the interaction actually received.
    pub(super) fn control_pointer(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let i = self.active_tab;
        let events = req["events"]
            .as_array()
            .filter(|events| !events.is_empty())
            .ok_or_else(|| failure("invalid_request", "Supply a non-empty events array"))?;
        let modifiers = req["modifiers"].as_str().unwrap_or("").to_ascii_lowercase();
        let coords = |value: &Value, n: usize| -> Option<Vec<f64>> {
            let values: Vec<f64> = value.as_array()?.iter().filter_map(Value::as_f64).collect();
            (values.len() == n && values.iter().all(|v| v.is_finite())).then_some(values)
        };
        let saved = (self.keys.ctrl_down, self.keys.shift_down);
        self.keys.ctrl_down = modifiers.contains("ctrl");
        self.keys.shift_down = modifiers.contains("shift");
        let mut tasks = Vec::new();
        let mut steps = Vec::new();
        let mut outcome = Ok(());
        for event in events {
            let message = if let Some(xy) = event.get("move").and_then(|v| coords(v, 2)) {
                Message::Viewport(ViewportMsg::Move(iced::Point::new(xy[0] as f32, xy[1] as f32)))
            } else if let Some(at) = event.get("move_world").and_then(|v| coords(v, 3)) {
                match self.control_world_to_canvas(glam::DVec3::new(at[0], at[1], at[2])) {
                    Ok(cursor) => Message::Viewport(ViewportMsg::Move(cursor)),
                    Err(error) => {
                        outcome = Err(error);
                        break;
                    }
                }
            } else if let Some(button) = event.get("press").and_then(Value::as_str) {
                match button {
                    "left" => Message::Viewport(ViewportMsg::LeftPress),
                    "right" => Message::Viewport(ViewportMsg::RightPress),
                    "middle" => Message::Viewport(ViewportMsg::MiddlePress),
                    _ => {
                        outcome = Err(failure("invalid_request", "press is left, right or middle"));
                        break;
                    }
                }
            } else if let Some(button) = event.get("release").and_then(Value::as_str) {
                match button {
                    "left" => Message::Viewport(ViewportMsg::LeftRelease),
                    "right" => Message::Viewport(ViewportMsg::RightRelease),
                    "middle" => Message::Viewport(ViewportMsg::MiddleRelease),
                    _ => {
                        outcome = Err(failure(
                            "invalid_request",
                            "release is left, right or middle",
                        ));
                        break;
                    }
                }
            } else if let Some(lines) = event.get("wheel").and_then(Value::as_f64) {
                Message::Viewport(ViewportMsg::Scroll(iced::mouse::ScrollDelta::Lines {
                    x: 0.0,
                    y: lines as f32,
                }))
            } else if event.get("leave").and_then(Value::as_bool) == Some(true) {
                Message::Viewport(ViewportMsg::Exit)
            } else {
                outcome = Err(failure(
                    "invalid_request",
                    "Each event is move, move_world, press, release, wheel or leave",
                ));
                break;
            };
            tasks.push(self.update(message));
            let tab = &self.tabs[i];
            let world = tab.last_cursor_world;
            steps.push(json!({
                "screen":[tab.last_cursor_screen.x, tab.last_cursor_screen.y],
                "world":[world.x, world.y, world.z],
                "dragging_grip":tab.active_grip.is_some(),
            }));
        }
        // The cursor rests: the rollover it would show after the dwell is
        // picked now, while the modifier keys are still down.
        if outcome.is_ok() && req["settle"].as_bool() == Some(true) {
            if let Some(dwell) = self.pointer_pulses.hover_dwell.as_mut() {
                dwell.last_move_at = iced::time::Instant::now()
                    - std::time::Duration::from_millis(crate::app::HOVER_DWELL_MS as u64 + 1);
                tasks.push(self.on_hover_dwell_tick());
            }
        }
        (self.keys.ctrl_down, self.keys.shift_down) = saved;
        outcome?;
        self.set_control_result(json!({"steps":steps}));
        Ok(Task::batch(tasks))
    }

    /// A key press as the keyboard sends it: the name is normalized the way
    /// Customize stores bindings, then runs as `ShortcutPressed`.
    pub(super) fn control_key(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        use crate::app::shortcuts::{is_named_key, normalize_key, ACCEL};
        let name = string(req, "key")?;
        let name = name
            .split('+')
            .map(|part| if part.trim().eq_ignore_ascii_case("ACCEL") { ACCEL } else { part })
            .collect::<Vec<_>>()
            .join("+");
        let key = normalize_key(&name);
        let base = key.rsplit('+').next().unwrap_or("");
        let modifier = matches!(base, "CTRL" | "CMD" | "ALT" | "SHIFT");
        if modifier || !(is_named_key(base) || base.chars().count() == 1) {
            return Err(failure("unknown_key", format!("Unknown key name: {name}")));
        }
        let task = self.update(Message::Shortcut(ShortcutMsg::Pressed(key.clone())));
        self.set_control_result(json!({"key": key}));
        Ok(task)
    }

    pub(super) fn control_set_property(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        self.refresh_properties();
        let field = string(req, "field")?;
        let p = self.tabs[self.active_tab]
            .properties
            .sections
            .iter()
            .flat_map(|s| &s.props)
            .find(|p| {
                if row_id(p) != field {
                    return false;
                }
                // Attribute rows share one id; pick by `value.tag` and
                // `value.index` (default 0) when the request names them.
                match (&p.value, req["value"].get("tag").and_then(Value::as_str)) {
                    (crate::scene::model::object::PropValue::AttrText { tag, nth, .. }, Some(want)) => {
                        tag == want
                            && *nth as u64 == req["value"].get("index").and_then(Value::as_u64).unwrap_or(0)
                    }
                    _ => true,
                }
            })
            .cloned()
            .ok_or_else(|| {
                failure(
                    "unknown_property",
                    "Read properties for the current selection",
                )
            })?;
        self.set_property_value(p, &req["value"])
    }

    /// Write `raw` (protocol JSON, see [`property_json`]) into one Properties
    /// row through the panel's own messages, on the current property targets.
    pub(crate) fn set_property_value(
        &mut self,
        p: crate::scene::model::object::Property,
        raw: &Value,
    ) -> Result<Task<Message>, Value> {
        let value = raw
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| raw.to_string());
        let i = self.active_tab;
        if crate::app::properties::property_edits_geometry(&p)
            && self.any_entity_is_fixed(i, &self.property_target_handles(i))
        {
            return Err(failure(
                "fixed_constraint",
                crate::app::properties::HELD_BY_FIXED,
            ));
        }
        Ok(match p.value {
            PropValue::EditText(_)
            | PropValue::EditNumber(..)
            | PropValue::PlainText(_)
            | PropValue::Hyperlink(_)
            | PropValue::EditChoice { .. } => {
                let input = self.update(Message::Prop(PropMsg::GeomInput {
                    field: p.field,
                    value,
                }));
                let commit = self.update(Message::Prop(PropMsg::GeomCommit(p.field)));
                Task::batch([input, commit])
            }
            PropValue::Choice { options, .. } | PropValue::ChoiceWithTooltip { options, .. } => {
                if !options.contains(&value) {
                    return Err(failure(
                        "invalid_choice",
                        "Value is not an available option",
                    ));
                }
                self.update(Message::Prop(PropMsg::GeomChoiceChanged {
                    field: p.field,
                    value,
                }))
            }
            PropValue::LayerChoice(_) => self.update(Message::Prop(PropMsg::LayerChanged(value))),
            PropValue::LinetypeChoice(_) => self.update(Message::Prop(PropMsg::LinetypeChanged(value))),
            PropValue::HatchPatternChoice(_) => {
                self.update(Message::Prop(PropMsg::HatchPatternChanged(value)))
            }
            PropValue::BoolToggle { field, value: old } => {
                let v = raw
                    .as_bool()
                    .ok_or_else(|| failure("invalid_value", "Expected boolean"))?;
                if old != v {
                    self.update(Message::Prop(PropMsg::BoolToggle(field)))
                } else {
                    Task::none()
                }
            }
            PropValue::AttrText { tag, nth, .. } => {
                // An attribute row's protocol value is `{tag, index, value}`;
                // a bare string still writes the row as before.
                let value = match raw.get("value") {
                    Some(v) => v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()),
                    None => value,
                };
                let input = self.update(Message::Prop(PropMsg::AttrInput {
                    tag: tag.clone(),
                    nth,
                    value,
                }));
                let commit = self.update(Message::Prop(PropMsg::AttrCommit(tag, nth)));
                Task::batch([input, commit])
            }
            PropValue::ColorChoice(_)
            | PropValue::NamedColorChoice { .. }
            | PropValue::ColorVaries => {
                let color = control_color(raw)?;
                if p.field == "background_color" {
                    self.update(Message::Prop(PropMsg::BgColorChanged(color)))
                } else if crate::ui::properties::is_field_color(p.field) {
                    self.update(Message::Prop(PropMsg::ColorFieldChanged {
                        field: p.field.into(),
                        color,
                    }))
                } else {
                    self.update(Message::Prop(PropMsg::ColorChanged(color)))
                }
            }
            PropValue::LwChoice(_) | PropValue::LwVaries => {
                self.update(Message::Prop(PropMsg::LwChanged(control_lineweight(raw)?)))
            }
            PropValue::FieldLwChoice { field, .. } | PropValue::FieldLwVaries { field } => self
                .update(Message::Prop(PropMsg::FieldLwChanged {
                    field,
                    value: control_lineweight(raw)?,
                })),
            PropValue::BlockNumber { key, .. } => {
                let input = self.update(Message::Prop(PropMsg::BlockInput { key, value }));
                let commit = self.update(Message::Prop(PropMsg::BlockCommit(key)));
                Task::batch([input, commit])
            }
            PropValue::BlockChoice { key, options, .. } => {
                let index = options
                    .iter()
                    .position(|option| option == &value)
                    .or_else(|| {
                        let index = value.trim().parse::<usize>().ok()?;
                        (index < options.len()).then_some(index)
                    })
                    .ok_or_else(|| failure("invalid_choice", "Value is not an available option"))?;
                self.update(Message::Prop(PropMsg::BlockChoice { key, index }))
            }
            PropValue::ReadOnly(_) | PropValue::ReadOnlyWithTooltip { .. } => {
                return Err(failure("readonly_property", "Property cannot be edited"))
            }
            _ => {
                return Err(failure(
                    "unsupported_property",
                    "Use the corresponding command for this property type",
                ))
            }
        })
    }
}
