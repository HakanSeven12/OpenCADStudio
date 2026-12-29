use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::io::plot_style::PlotStyleTableExt as _;
use crate::scene::model::object::PropValue;
pub(crate) use crate::entities::common::color_to_json as color_value;
use crate::ui::window::wblock::WblockMsg;
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::window::attribute_editor::AttrMsg;
use crate::ui::window::print_all::PrintMsg;
use crate::ui::window::plot::PlotMsg;
use crate::ui::window::layers::LayerMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::properties::PropMsg;
use crate::ui::window::block_definition::BlockDefMsg;
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::style::textstyle::TextStyleMsg;
use crate::ui::window::plugin_panel::PluginPanelMsg;
use crate::ui::window::annotation_data::DataExtractionMsg;
use crate::ui::window::annotation_data::DataLinkMsg;
use crate::ui::style::scale_manager::ScaleManagerMsg;
use crate::ui::style::mleaderstyle::MLeaderMsg;
use crate::ui::style::anno_object_scale::AnnoObjectMsg;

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
use crate::ui::messages::MTextMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::RecoveryMsg;
use crate::ui::window::hyperlink_dialog::HyperlinkMsg;
use crate::ui::messages::ViewCubeMsg;
use crate::ui::messages::GripMsg;
use crate::ui::messages::PluginMsg;
use crate::ui::messages::TableMsg;
use crate::ui::messages::BlockEditMsg;
use crate::ui::messages::StyleRenameMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::ExternalChangeMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::style::scale_manager::ScaleRenameMsg;
use crate::ui::messages::SaveWarningMsg;
use crate::ui::messages::UnsavedDialogMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::TextInlineMsg;
use crate::ui::messages::HistoryMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::BackgroundMsg;
use crate::ui::messages::ContextMenuMsg;

/// Read and decode an `embed_image` picture (run on a worker thread).
#[cfg(not(target_arch = "wasm32"))]
fn read_embed_image(path: &str) -> Result<crate::io::ole_embed::EmbeddedImage, String> {
    crate::io::ole_embed::EmbeddedImage::from_file(std::path::Path::new(path))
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
        if target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dwt"))
        {
            scratch = Some(target.clone());
            target = target.with_file_name(format!(
                ".{}.tmp.dwg",
                target.file_name().unwrap().to_string_lossy()
            ));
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
        let mut every_layout = false;
        let mut targets: Vec<String> = if let Some(raw_list) = req.get("layouts").filter(|v| !v.is_null())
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

        // Optional plot style table: a CTB path or a folder-discovered name.
        let style = req["plot_style"].as_str().filter(|s| !s.is_empty());
        let external_tables = req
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
            .transpose()?;
        if style.is_some() && external_tables.is_some() {
            return Err(failure(
                "invalid_value",
                "Choose either plot_style or plot_style_files",
            ));
        }
        let drawing_base = crate::io::drawing_dir(&self.tabs[i].scene.session.document);
        let loaded_style = match style {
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
        };

        // Request → dialog vocabulary, before any stored setup is loaded so
        // the explicit choices can be re-applied on top of it.
        let mut request = self.plot_ui.plot_dialog.clone();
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
        let explicit_scale = req.get("scale").is_some();
        let explicit_fit = req.get("fit").is_some();
        if let Some(scale) = req["scale"].as_str().filter(|s| !s.is_empty()) {
            request.scale = scale.to_owned();
            request.fit_to_paper = false;
        } else if req.get("fit").is_some() {
            request.fit_to_paper = req["fit"].as_bool().unwrap_or(true);
        }
        let explicit_center = req.get("center").is_some();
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
        if let Some(table) = &loaded_style {
            self.plot_style_panel.active_plot_style = Some(table.clone());
            request.style_name = table.name.clone();
            // Selecting a table enables it by default, but an explicit false
            // still wins so callers can keep the table selected without using it.
            request.apply_plot_styles = req["apply_plot_styles"].as_bool().unwrap_or(true);
            request.style_missing = false;
        }
        let area_explicit = req.get("area").is_some();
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

        // Snapshot everything the pipeline reads or mutates, like print-all.
        let original_layout = self.tabs[i].scene.session.current_layout.clone();
        let original_viewport = self.tabs[i].scene.session.active_viewport;
        let original_psltscale = self.tabs[i]
            .scene
            .session.document
            .header
            .paper_space_linetype_scaling;
        let original_plimcheck = self.tabs[i].scene.session.document.header.paper_space_limit_check;
        let original_dialog = self.plot_ui.plot_dialog.clone();
        let original_window = self.plot_ui.plot_window;
        let original_style = self.plot_style_panel.active_plot_style.clone();
        let original_camera = self.tabs[i].scene.view_state.camera.borrow().clone();
        let original_camera_generation = self.tabs[i].scene.epochs.camera_generation;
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
                    // Stored page setup first, then the explicit request
                    // fields on top (a layout plot's behaviour).
                    app.plot_ui.plot_dialog.paper_space = true;
                    app.plot_ui.plot_dialog.window = None;
                    app.load_plotsettings_into_dialog(&page_setup);
                    page_dialog = app.plot_ui.plot_dialog.clone();
                    page_dialog.paper_space = true;
                    // An explicit area brings its window rect (the "Window"
                    // plot branch reads `page_dialog.window`): a named
                    // layout's stored setup must not swallow it. Without
                    // `area` the request's rect is the dialog's leftover.
                    if area_explicit {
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
                    if explicit_scale {
                        page_dialog.scale = request.scale.clone();
                        page_dialog.fit_to_paper = request.fit_to_paper;
                    }
                    if explicit_center {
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
                    // The requested table wins over the layout's own, which
                    // the stored page setup just loaded (or failed to find).
                    if let Some(table) = &loaded_style {
                        app.plot_style_panel.active_plot_style = Some(table.clone());
                        page_dialog.style_name = table.name.clone();
                        page_dialog.apply_plot_styles =
                            req["apply_plot_styles"].as_bool().unwrap_or(true);
                        page_dialog.style_missing = false;
                        page_dialog.style_error = None;
                    }
                }
                if let Some(files) = &external_tables {
                    app.plot_style_panel.active_plot_style = None;
                    if page_dialog.apply_plot_styles && !page_dialog.style_name.is_empty() {
                        let tab = &app.tabs[i];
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
                        app.plot_style_panel.active_plot_style = Some(table);
                    }
                }
                app.plot_ui.plot_dialog = page_dialog;
                app.aim_at_plotted_layout(name, (&original_layout, &original_camera));
                if app.plot_ui.plot_dialog.style_missing && app.plot_ui.plot_dialog.apply_plot_styles {
                    return Err(format!(
                        "Plot style table '{}' is not loaded.",
                        app.plot_ui.plot_dialog.style_name
                    ));
                }
                let page = match app.plot_ui.plot_dialog.area.as_str() {
                    "Layout" => Some(app.layout_plot_page_for("Layout")),
                    "Display" => app.display_plot_job(),
                    "Extents" => app.extents_plot_job(),
                    "Limits" => app.limits_plot_job(),
                    "Window" => {
                        if let Some((x0, y0, x1, y1)) = app.plot_ui.plot_dialog.window {
                            app.plot_ui.plot_window = Some((x0, y0, x1, y1));
                        }
                        app.window_plot_job()
                    }
                    _ => None,
                };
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
        self.tabs[i].scene.session.current_layout = original_layout;
        self.tabs[i].scene.session.active_viewport = original_viewport;
        self.tabs[i]
            .scene
            .session.document
            .header
            .paper_space_linetype_scaling = original_psltscale;
        self.tabs[i].scene.session.document.header.paper_space_limit_check = original_plimcheck;
        self.plot_ui.plot_dialog = original_dialog;
        self.plot_ui.plot_window = original_window;
        self.plot_style_panel.active_plot_style = original_style;
        *self.tabs[i].scene.view_state.camera.borrow_mut() = original_camera;
        self.tabs[i].scene.epochs.camera_generation = original_camera_generation;
        let pages = built.map_err(|e| failure("plot_failed", e))?;
        if pages.is_empty() {
            return Err(failure("plot_failed", "Every layout's plot area is empty."));
        }
        targets.retain(|name| !skipped.contains(name));
        if req["per_page"].as_bool().unwrap_or(false) {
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
            for (name, page) in targets.iter().zip(&pages) {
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
                let result = if is_svg {
                    crate::output::svg_export::export_svg_pages(
                        std::slice::from_ref(page),
                        std::path::Path::new(&file),
                        export_style,
                    )
                } else {
                    crate::output::pdf_export::export_plot_pdf_pages(
                        std::slice::from_ref(page),
                        std::path::Path::new(&file),
                        export_style,
                    )
                };
                result.map_err(|e| failure("plot_failed", e))?;
                files.push(json!({"layout": name, "path": file}));
            }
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
        let result = if is_svg {
            crate::output::svg_export::export_svg_pages(
                &pages,
                std::path::Path::new(path),
                export_style,
            )
        } else {
            crate::output::pdf_export::export_plot_pdf_pages(
                &pages,
                std::path::Path::new(path),
                export_style,
            )
        };
        result.map_err(|e| failure("plot_failed", e))?;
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
        let bad_kind = |expected: &str| {
            failure(
                "invalid_request",
                format!("control {control_id} needs action '{expected}'"),
            )
        };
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
        use ocs_plugin_api::dialog::DialogControl;
        match (control, action) {
            // A plain (action-less) button: its click is the plugin event
            // itself — the host's bulk keywords and declared commands run
            // through panel_button / dispatch instead.
            (
                DialogControl::Button { action: None, .. }
                | DialogControl::StyledButton { action: None, .. }
                | DialogControl::ImageButton { action: None, .. },
                "click",
            ) => Ok(
                self.update(Message::PluginPanel(PluginPanelMsg::ButtonClick(
                    panel_id.to_string(),
                    control_id.to_string(),
                    None,
                ))),
            ),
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
            (DialogControl::ListRow { .. }, "click") => Ok(self.update(Message::PluginPanel(
                PluginPanelMsg::ButtonClick(panel_id.to_string(), control_id.to_string(), None),
            ))),
            (DialogControl::ListRow { button: Some(_), .. }, "button") => {
                Ok(self.update(Message::PluginPanel(PluginPanelMsg::RowPart(
                    panel_id.to_string(),
                    control_id.to_string(),
                    "button",
                ))))
            }
            (DialogControl::ListRow { tree, .. }, "toggle") if tree.expanded.is_some() => {
                Ok(self.update(Message::PluginPanel(PluginPanelMsg::RowPart(
                    panel_id.to_string(),
                    control_id.to_string(),
                    "toggle",
                ))))
            }
            (
                DialogControl::Checkbox { .. }
                | DialogControl::Popup { .. }
                | DialogControl::ListRow { mark: Some(_), .. },
                "change",
            ) => {
                // The schema contract is the RAW shape (a plain boolean);
                // the tagged `{"Bool": …}` DialogValue JSON is tolerated.
                let pick = req["value"].get("Bool").unwrap_or(&req["value"]);
                let Some(checked) = pick.as_bool() else {
                    return Err(failure(
                        "invalid_request",
                        "checkbox change needs boolean `value`",
                    ));
                };
                Ok(self.update(Message::PluginPanel(PluginPanelMsg::BoolToggle(
                    panel_id.to_string(),
                    control_id.to_string(),
                    checked,
                ))))
            }
            (
                DialogControl::Choice { options, .. }
                | DialogControl::RadioGroup { options, .. }
                | DialogControl::Tabs {
                    labels: options, ..
                },
                "change",
            ) => {
                // RAW: `{index, text?}`; text defaults to options[index],
                // exactly like the rendered widget's selection. Tagged
                // `{"Choice": …}` DialogValue JSON is tolerated.
                let pick = req["value"].get("Choice").unwrap_or(&req["value"]);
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
                Ok(self.update(Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                    panel_id.to_string(),
                    control_id.to_string(),
                    index,
                    text,
                ))))
            }
            (
                DialogControl::Text { .. }
                | DialogControl::Password { .. }
                | DialogControl::Number { .. }
                | DialogControl::Date { .. },
                "change",
            ) => {
                // RAW: a plain string or finite number (the widget sends
                // the draft text); tagged `{"Text": …}` / `{"Number": …}`
                // DialogValue JSON is tolerated.
                let pick = req["value"]
                    .get("Text")
                    .or_else(|| req["value"].get("Number"))
                    .unwrap_or(&req["value"]);
                let text = if let Some(text) = pick.as_str() {
                    text.to_string()
                } else if let Some(number) = pick.as_f64().filter(|n| n.is_finite()) {
                    format!("{number}")
                } else {
                    return Err(failure(
                        "invalid_request",
                        "text/number change needs string or finite number `value`",
                    ));
                };
                Ok(self.update(Message::PluginPanel(PluginPanelMsg::TextChange(
                    panel_id.to_string(),
                    control_id.to_string(),
                    text,
                ))))
            }
            (
                DialogControl::Text { .. }
                | DialogControl::Password { .. }
                | DialogControl::Number { .. }
                | DialogControl::Date { .. }
                | DialogControl::FilePicker { .. }
                | DialogControl::FolderPicker { .. },
                "submit",
            ) => Ok(self.update(Message::PluginPanel(PluginPanelMsg::Submit(
                panel_id.to_string(),
                control_id.to_string(),
            )))),
            (DialogControl::Slider { .. }, "change") => {
                let pick = req["value"].get("Number").unwrap_or(&req["value"]);
                let Some(val) = pick.as_f64().filter(|n| n.is_finite()) else {
                    return Err(failure(
                        "invalid_request",
                        "slider change needs finite number `value`",
                    ));
                };
                Ok(self.update(Message::PluginPanel(PluginPanelMsg::SliderChange(
                    panel_id.to_string(),
                    control_id.to_string(),
                    val,
                ))))
            }
            (DialogControl::ListBox { .. }, "change" | "right_click" | "toggle") => {
                let pick = req["value"].get("Choice").unwrap_or(&req["value"]);
                let Some(index) = pick["index"].as_u64().or_else(|| pick.as_u64()) else {
                    return Err(failure(
                        "invalid_request",
                        "listbox change needs index or {\"index\": <n>}",
                    ));
                };
                let Ok(index) = usize::try_from(index) else {
                    return Err(failure("invalid_request", "index out of range"));
                };
                let row = match action {
                    "right_click" => PluginPanelMsg::ListRightClick,
                    "toggle" => PluginPanelMsg::ListToggle,
                    _ => PluginPanelMsg::ListSelect,
                };
                Ok(self.update(Message::PluginPanel(row(
                    panel_id.to_string(),
                    control_id.to_string(),
                    index,
                ))))
            }
            (DialogControl::Color { .. }, "change") => Err(bad_kind(
                "change (colors flow through the interactive picker; use the plugin's own draft default)",
            )),
            _ => Err(bad_kind(action)),
        }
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
    pub(super) fn control_ui_action(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let name = string(req, "name")?;
        // The scale windows set Ctrl/Shift for one click only.
        let modifiers = (self.keys.ctrl_down, self.keys.shift_down);
        // Without a prompt there is no failed open to retry.
        if name == "recovery_accept" && !self.focus_dialog(crate::app::ModalKind::RecoveryPrompt) {
            return Ok(Task::none());
        }
        // The buttons of "the open dialog" press the front-most one when no
        // dialog is swapped in.
        if matches!(
            name,
            "dialog_ok"
                | "dialog_answer"
                | "dialog_page"
                | "dialog_discard"
                | "dialog_cancel"
                | "pdf_dialog_ok"
                | "pdf_layer_toggle"
                | "table_cell_dialog"
        ) && self.active_modal.is_none()
        {
            if let Some(kind) = self.tool_ui.tool_windows.last().map(|tool| tool.kind) {
                self.enter_tool(kind);
            }
        }
        match name {
            "conversion_loss_save_anyway" | "conversion_loss_back" => {
                self.focus_dialog(crate::app::ModalKind::ConversionLoss);
            }
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_reload"
            | "external_change_overwrite"
            | "external_change_save_as"
            | "external_change_cancel" => {
                self.focus_dialog(crate::app::ModalKind::ExternalChange);
            }
            _ => {}
        }
        let msg = match name {
            // With no modal dialog up, the front-most open tool dialog.
            "close_modal" => match (self.active_modal, self.tool_ui.tool_windows.last()) {
                (None, Some(tool)) => Message::ToolWindow(tool.kind, Box::new(Message::CloseModal)),
                _ => Message::CloseModal,
            },
            // Type `value` into the command line and press Enter.
            "command_submit" => {
                self.command_line.input = req["value"].as_str().unwrap_or("").to_string();
                Message::CommandLine(CommandLineMsg::Submit)
            }
            // Types into the command line without submitting, as the
            // keyboard does, so the suggestion list follows the text.
            "command_type" => Message::CommandInput(req["value"].as_str().unwrap_or("").into()),
            // Tab / Shift+Tab in a table cell editor: value "next" or "prev".
            "table_cell_tab" => match req["value"].as_str() {
                Some("prev") => Message::CommandLine(CommandLineMsg::DynTabPrev),
                _ => Message::CommandLine(CommandLineMsg::DynTabNext),
            },
            // The recovery prompt's Recover button; `close_modal` declines.
            "recovery_accept" => Message::Recovery(RecoveryMsg::Attempt),
            // The conversion-loss warning's choices: save with the losses it
            // lists, or drop the held-back save.
            "conversion_loss_save_anyway" => Message::SaveWarning(SaveWarningMsg::ConversionLossProceed),
            "conversion_loss_back" => Message::SaveWarning(SaveWarningMsg::ConversionLossBack),
            // Show a layout (or "Model"), as clicking its tab does.
            // A name with no layout would become the current layout.
            "layout_switch" => {
                let name = super::sheets::canonical_layout_name(
                    &self.tabs[self.active_tab].scene,
                    string(req, "value")?,
                )?;
                Message::Layout(LayoutMsg::Switch(name))
            }
            // Pick the Plot dialog's output device: a printer name, "pdf", "svg"
            // or "image".
            "plot_printer" => {
                use crate::ui::window::plot::{PlotDlgMsg, OUT_IMAGE, OUT_PDF, OUT_SVG};
                if !self.focus_dialog(crate::app::ModalKind::Plot) {
                    return Err(failure("no_dialog", "The Plot dialog is not open"));
                }
                let device = match string(req, "value")? {
                    "pdf" => OUT_PDF.to_string(),
                    "svg" => OUT_SVG.to_string(),
                    "image" => OUT_IMAGE.to_string(),
                    other => other.to_string(),
                };
                Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Printer(device)))
            }
            // The open right-click menu turns into its editor.
            "context_menu_customize" => {
                Message::ContextMenu(ContextMenuMsg::Pick(crate::ui::popup::context_menu::MenuAction::Customize))
            }
            // The Plot dialog's Plot / Export button. With the dialog closed,
            // a commit would still plot its last settings and save them.
            "plot_commit" => {
                if !self.focus_dialog(crate::app::ModalKind::Plot) {
                    return Err(failure("no_dialog", "The Plot dialog is not open"));
                }
                Message::Plot(PlotMsg::Dlg(crate::ui::window::plot::PlotDlgMsg::Commit))
            }
            // The Plugin Manager's Install button for `owner/repo`.
            "plugin_install" => Message::Plugin(PluginMsg::Install(string(req, "value")?.to_string())),
            // The Plugin Manager's search box.
            "plugin_search" => Message::Plugin(PluginMsg::SearchInput(string(req, "value")?.to_string())),
            // The "changed outside" modal's suggested actions (D6): reload
            // the disk copy, keep the in-memory one and overwrite, save as,
            // or dismiss. Native only — the web build has no such dialog.
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_reload" => Message::ExternalChange(ExternalChangeMsg::Reload),
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_overwrite" => Message::ExternalChange(ExternalChangeMsg::Overwrite),
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_save_as" => Message::ExternalChange(ExternalChangeMsg::SaveAs),
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_cancel" => Message::ExternalChange(ExternalChangeMsg::Cancel),
            // The open PDF dialog's OK button.
            // Underlay Layers: switch a layer of the shown underlay.
            "pdf_layer_toggle" => {
                Message::PdfDialog(crate::ui::window::pdf_dialogs::PdfDialogMsg::LayersToggle(
                    string(req, "value")?.into(),
                ))
            }
            // Point Cloud Color Map: one edit, "tab=elevation", "count=3",
            // "even", "reverse", "scheme=Earth", "gradient=0", "max=90",
            // "min=10", "interval=0.1", "extents=0", "range=2", "current=0".
            "pc_colormap" => {
                use crate::ui::window::pdf_dialogs::{OutOfRange, PdfDialogMsg as M};
                let value = string(req, "value")?;
                let (key, arg) = value.split_once('=').unwrap_or((value, ""));
                let on = arg != "0";
                Message::PdfDialog(match key {
                    "tab" => M::MapTab(arg == "elevation"),
                    "scheme" => M::MapScheme(arg.into()),
                    "count" => {
                        M::MapCount(arg.parse().map_err(|_| failure("invalid_value", "count"))?)
                    }
                    "even" => M::MapEven,
                    "reverse" => M::MapReverse,
                    "gradient" => M::MapGradient(on),
                    "max" => M::MapMax(arg.into()),
                    "min" => M::MapMin(arg.into()),
                    "interval" => M::MapInterval(arg.into()),
                    "extents" => M::MapExtents(on),
                    "range" => M::MapOutOfRange(OutOfRange(arg.parse().unwrap_or(1))),
                    "current" => M::MapCurrent(on),
                    "new" => M::MapNew,
                    "rename" => M::MapRename,
                    "name" => M::MapNameInput(arg.into()),
                    "name_ok" => M::MapNameOk,
                    "delete" => M::MapDelete,
                    "apply" => M::MapApply,
                    _ => return Err(failure("invalid_value", "Unknown color map edit")),
                })
            }
            // Section extraction dialog: "min=0.01", "connect=0.02", "angle=5",
            // "points=18000", "lines=1", "perimeter=1", "preview=0", "width=0".
            "pc_section" => {
                use crate::ui::window::pdf_dialogs::PdfDialogMsg as M;
                let value = string(req, "value")?;
                let (key, arg) = value.split_once('=').unwrap_or((value, ""));
                Message::PdfDialog(match key {
                    "min" => M::SecMinLength(arg.into()),
                    "connect" => M::SecConnect(arg.into()),
                    "angle" => M::SecAngle(arg.into()),
                    "points" => M::SecMaxPoints(arg.into()),
                    "width" => M::SecWidth(arg.into()),
                    "lines" => M::SecPolylines(arg == "0"),
                    "perimeter" => M::SecPerimeter(arg != "0"),
                    "preview" => M::SecPreview(arg != "0"),
                    _ => return Err(failure("invalid_value", "Unknown section setting")),
                })
            }
            // Point Cloud Manager: flip a row's switch, "<handle>:<row>" with
            // row cloud, unassigned, scans or scan:<name>.
            "pc_manager_toggle" => {
                use crate::ui::window::pc_manager::{PcManagerMsg, Row};
                let value = string(req, "value")?;
                let parsed = value.split_once(':').and_then(|(handle, row)| {
                    Some((
                        document::Handle::new(u64::from_str_radix(handle, 16).ok()?),
                        Row::parse(row)?,
                    ))
                });
                let Some((handle, row)) = parsed else {
                    return Err(failure("bad_value", "Expected <handle>:<row>"));
                };
                Message::PcManager(PcManagerMsg::Toggle(handle, row))
            }
            // Count palette and count mode: "search=<text>", "sort=name|count",
            // "open=NAME", "child=NAME:<n>" (an expanded row), "menu=<review|field|
            // layer|scale|mirror>:NAME", "create_table", "check=NAME:1",
            // "all=1", "table_cancel", "table_insert", "back", "match=<0|1|2>:1",
            // "details", "errors", "error=<n>", "area", "prev", "next", "select",
            // "field", "close", "invalid_undo", "invalid_continue", "invalid_always=1".
            "count_palette" => {
                use crate::ui::window::count_palette::{CountMsg as M, RowAction};
                let value = string(req, "value")?;
                let (key, arg) = value.split_once('=').unwrap_or((value, ""));
                let flag = |s: &str| s == "1" || s.eq_ignore_ascii_case("true");
                let bad = || failure("invalid_value", "Unknown count palette edit");
                Message::Count(match key {
                    "search" => M::Search(arg.into()),
                    "sort" => M::Sort(arg == "count"),
                    "open" => M::Open(arg.into(), document::count::CountKey::default()),
                    "child" => {
                        let (name, n) = arg.rsplit_once(':').ok_or_else(bad)?;
                        let n: usize = n.parse().map_err(|_| bad())?;
                        let [l, s, m] = self.palettes.count_palette.expansion(name).ok_or_else(bad)?;
                        let i = self.active_tab;
                        let area = self.tabs[i].count.as_ref().and_then(|c| c.area.clone());
                        let instances = document::count::block_instances(
                            &self.tabs[i].scene.session.document,
                            area.as_deref(),
                        );
                        let (k, _) = document::count::expanded_counts(&instances, name, l, s, m)
                            .into_iter()
                            .nth(n)
                            .ok_or_else(bad)?;
                        M::Open(name.into(), k)
                    }
                    "menu" => {
                        let (action, name) = arg.split_once(':').ok_or_else(bad)?;
                        let action = match action {
                            "review" => RowAction::Review,
                            "field" => RowAction::Field,
                            "layer" => RowAction::Expand(0),
                            "scale" => RowAction::Expand(1),
                            "mirror" => RowAction::Expand(2),
                            _ => return Err(bad()),
                        };
                        M::Menu(name.into(), document::count::CountKey::default(), action)
                    }
                    "create_table" => M::CreateTable,
                    "check" => {
                        let (name, on) = arg.rsplit_once(':').unwrap_or((arg, "1"));
                        M::TableCheck(name.into(), flag(on))
                    }
                    "all" => M::TableAll(flag(arg)),
                    "table_cancel" => M::TableCancel,
                    "table_insert" => M::TableInsert,
                    "back" => M::Back,
                    "match" => {
                        let (k, on) = arg.split_once(':').unwrap_or((arg, "1"));
                        M::Match(
                            k.parse::<usize>().ok().filter(|k| *k < 3).ok_or_else(bad)?,
                            flag(on),
                        )
                    }
                    "details" => M::ToggleDetails,
                    "errors" => M::ToggleErrors,
                    "error" => {
                        let i = self.active_tab;
                        let n: usize = arg.parse().map_err(|_| bad())?;
                        let mode = self.tabs[i].count.as_ref().ok_or_else(bad)?;
                        M::ShowError(
                            *mode
                                .result(&self.tabs[i].scene.session.document)
                                .errors
                                .get(n)
                                .ok_or_else(bad)?,
                        )
                    }
                    "area" => M::Area,
                    "prev" => M::Prev,
                    "next" => M::Next,
                    "select" => M::Select,
                    "field" => M::Field,
                    "close" => M::Close,
                    // The Invalid Area dialog.
                    "invalid_undo" => M::InvalidUndo,
                    "invalid_continue" => M::InvalidContinue,
                    "invalid_always" => M::InvalidAlways(arg == "1"),
                    _ => return Err(bad()),
                })
            }
            // Point Cloud Manager tree: "search=<text>", "collapse", "expand",
            // "toggle_node=<key>" or "select=<key>"; for the views of model
            // space "view=<number from 0>", "eye=<handle>", "align=<handle>", "only" (what is
            // selected in the tree) and "show_all".
            "pc_manager" => {
                use crate::ui::window::pc_manager::PcManagerMsg as M;
                let value = string(req, "value")?;
                let (key, arg) = value.split_once('=').unwrap_or((value, ""));
                Message::PcManager(match key {
                    "search" => M::Search(arg.into()),
                    "collapse" => M::CollapseAll,
                    "expand" => M::ExpandAll,
                    "toggle_node" => M::Expand(arg.into()),
                    "select" => M::Select(arg.into()),
                    "only" => M::OnlySelected,
                    "show_all" => M::ShowAll,
                    "view" => M::View(arg.parse().map_err(|_| failure("invalid_value", "Expected view=<number>"))?),
                    "align" => M::Align(document::Handle::new(
                        u64::from_str_radix(arg, 16).map_err(|_| failure("invalid_value", "Expected align=<handle>"))?,
                    )),
                    "eye" => M::Eye(document::Handle::new(
                        u64::from_str_radix(arg, 16).map_err(|_| failure("invalid_value", "Expected eye=<handle>"))?,
                    )),
                    _ => return Err(failure("invalid_value", "Unknown point cloud manager edit")),
                })
            }
            // Blocks palette: "tab=recent", "search=D*", "view=2",
            // "option=x:2", "options", "library=<dir>", "insert=<item>",
            // "drop=<item>@x,y", "menu=<action>:<item>". An item is
            // "current:NAME", "recent:N", "fav:N", "lib:N" or "file:<path>".
            "blocks_palette" => {
                use crate::ui::window::block_palette::{
                    BlockPaletteMsg as M, Item, MenuAction, OptionMsg, Tab, ViewMode,
                };
                let value = string(req, "value")?;
                let (key, arg) = value.split_once('=').unwrap_or((value, ""));
                let item = |app: &Self, spec: &str| -> Result<Item, Value> {
                    let (kind, rest) = spec.split_once(':').unwrap_or((spec, ""));
                    let index = || {
                        rest.parse::<usize>()
                            .map_err(|_| failure("invalid_value", "Bad item index"))
                    };
                    let missing = || failure("invalid_value", "No such palette item");
                    Ok(match kind {
                        "current" => Item::Current(rest.to_string()),
                        "recent" => Item::Ref(
                            app.block_dialogs.block_palette
                                .recent
                                .get(index()?)
                                .cloned()
                                .ok_or_else(missing)?,
                        ),
                        "fav" => Item::Ref(
                            app.block_dialogs.block_palette
                                .favorites
                                .get(index()?)
                                .cloned()
                                .ok_or_else(missing)?,
                        ),
                        "lib" => {
                            let e = app
                                .block_dialogs.block_palette
                                .library_entries
                                .get(index()?)
                                .ok_or_else(missing)?;
                            if e.folder {
                                Item::Folder(e.path.clone())
                            } else {
                                Item::File(e.path.clone())
                            }
                        }
                        "file" => Item::File(std::path::PathBuf::from(rest)),
                        _ => return Err(missing()),
                    })
                };
                match key {
                    "tab" => Message::BlockPalette(M::Tab(match arg {
                        "recent" => Tab::Recent,
                        "favorites" => Tab::Favorites,
                        "libraries" => Tab::Libraries,
                        _ => Tab::Current,
                    })),
                    "search" => Message::BlockPalette(M::Search(arg.into())),
                    "view" => {
                        Message::BlockPalette(M::View(ViewMode::from_u8(arg.parse().unwrap_or(1))))
                    }
                    "options" => Message::BlockPalette(M::ToggleOptions),
                    "library" => Message::BlockPalette(M::LibraryPicked(Ok(arg.into()))),
                    "up" => Message::BlockPalette(M::LibraryUp),
                    "option" => {
                        let (name, v) = arg.split_once(':').unwrap_or((arg, "1"));
                        let on = v == "1";
                        Message::BlockPalette(M::Option(match name {
                            "insertion_point" => OptionMsg::InsertionPoint(on),
                            "scale" => OptionMsg::Scale(on),
                            "uniform" => OptionMsg::Uniform(on),
                            "rotation" => OptionMsg::Rotation(on),
                            "auto" => OptionMsg::AutoPlacement(on),
                            "repeat" => OptionMsg::Repeat(on),
                            "explode" => OptionMsg::Explode(on),
                            "x" => OptionMsg::X(v.into()),
                            "y" => OptionMsg::Y(v.into()),
                            "z" => OptionMsg::Z(v.into()),
                            "angle" => OptionMsg::Angle(v.into()),
                            _ => return Err(failure("invalid_value", "Unknown palette option")),
                        }))
                    }
                    "insert" => {
                        let it = item(self, arg)?;
                        self.block_dialogs.block_palette.pressed = Some(it.clone());
                        Message::BlockPalette(M::Release(it))
                    }
                    "drop" => {
                        let (spec, at) = arg
                            .rsplit_once('@')
                            .ok_or_else(|| failure("invalid_value", "drop needs @x,y"))?;
                        let xy: Vec<f64> = at
                            .split(',')
                            .filter_map(|v| v.trim().parse().ok())
                            .collect();
                        if xy.len() < 2 {
                            return Err(failure("invalid_value", "drop needs @x,y"));
                        }
                        let it = item(self, spec)?;
                        let i = self.active_tab;
                        self.tabs[i].last_cursor_world =
                            glam::DVec3::new(xy[0], xy[1], xy.get(2).copied().unwrap_or(0.0));
                        self.block_dialogs.block_palette.pressed = Some(it);
                        Message::Viewport(ViewportMsg::LeftRelease)
                    }
                    "menu" => {
                        let (action, spec) = arg
                            .split_once(':')
                            .ok_or_else(|| failure("invalid_value", "menu needs action:item"))?;
                        let action = match action {
                            "insert" => MenuAction::Insert,
                            "redefine" => MenuAction::Redefine,
                            "favorite" => MenuAction::Favorite,
                            "unfavorite" => MenuAction::Unfavorite,
                            "edit" => MenuAction::Edit,
                            "remove" => MenuAction::Remove,
                            _ => return Err(failure("invalid_value", "Unknown menu action")),
                        };
                        Message::BlockPalette(M::Menu(item(self, spec)?, action))
                    }
                    _ => return Err(failure("invalid_value", "Unknown blocks palette edit")),
                }
            }
            // Attach dialog: choose pages by index ("0,2").
            "pdf_page_select" => {
                let pages: Vec<usize> = string(req, "value")?
                    .split(',')
                    .filter_map(|p| p.trim().parse().ok())
                    .collect();
                let Some(state) = self.pdf_dialogs.pdf_attach.as_mut() else {
                    return Err(failure("no_dialog", "The Attach dialog is not open"));
                };
                state.selected = pages;
                return Ok(Task::none());
            }
            // The Customize window on the ribbon's panels, the panel of the
            // user's tab on show picked (as Customize… on the ribbon).
            "customize_ribbon" => {
                return Ok(self.update(Message::Ribbon(
                    crate::ui::ribbon::RibbonMsg::CustomizeOpen,
                )));
            }
            "cui_set" => {
                self.control_cui_set(req)?;
                return Ok(Task::none());
            }
            "customize_toolbar" => {
                let alias = string(req, "value")?.to_string();
                if self.cui.resolved().toolbar(&alias).is_none() {
                    return Err(failure("no_toolbar", "No such toolbar"));
                }
                let task = self.open_customize(Some(alias.clone()));
                let item = req.get("item").and_then(Value::as_u64).map(|i| i as usize);
                if let (Some(state), Some(index)) = (self.cui_editor.as_mut(), item) {
                    state.item = Some(index);
                    let key = crate::ui::window::cui_editor::flyout_fold_key(&alias, index);
                    state.open.insert(key);
                }
                return Ok(task);
            }
            // Bring a ribbon tab forward by module id.
            "ribbon_tab" => {
                let id = string(req, "value")?;
                if !self.ribbon.select_by_id(id) {
                    return Err(failure("no_tab", "No such ribbon tab"));
                }
                return Ok(Task::none());
            }
            // The open Insert Table dialog: `style=…`, `columns=…`, `rows=…`,
            // `width=…`, `lines=…`, `window=0|1`, `columns_fixed=0|1`,
            // `rows_fixed=0|1`, `preview=0|1`, `styles` (the Table Style
            // button), `ok`.
            "table_style_dialog" => {
                // value: "open", "select=<style>", "tab=<0-3>", "cell=<name>",
                // "<field>=<value>" (cell fields), "flow=<Down|Up>",
                // "description=<text>", "template_pick", "template_remove",
                // "apply", "close"; New Cell Style: "cell_new",
                // "cell_new_name=<n>", "cell_new_start=<cell>", "cell_new_ok",
                // "cell_new_cancel", "notice_close"; Manage Cell Styles:
                // "manage", "manage_select=<cell>", "manage_new",
                // "manage_rename=<n>", "manage_delete", "manage_delete_yes",
                // "manage_delete_no", "manage_ok", "manage_cancel"; "format"
                // and "text_styles" ("…"); Borders: "border_lw=<-2|-1|n>",
                // "border_linetype=<handle hex|0|other>",
                // "border_color=<aci|r,g,b>", "border_double=0|1",
                // "border_spacing=<n>", "border_apply=<0-7>" (All, Outside,
                // Inside, Bottom, Left, Top, Right, None); Select Linetype:
                // "linetype_pick=<name>", "linetype_ok", "linetype_cancel",
                // "linetype_load", "load_toggle=<name>", "load_ok",
                // "load_cancel", "reload=this|all|skip|skip_rest|cancel".
                use crate::ui::style::tablestyle::TsCellMsg as C;
                let value = string(req, "value")?;
                let (key, v) = value.split_once('=').unwrap_or((value, ""));
                if key != "open" && !self.focus_dialog(crate::app::ModalKind::TableStyle) {
                    return Err(failure("no_dialog", "The Table Style dialog is not open"));
                }
                let cell = |field: &'static str| Message::TableStyle(TableStyleMsg::CellEdit {
                    field,
                    value: v.to_string(),
                });
                let cells = Message::TableStyleCells;
                match key {
                    "open" => Message::TableStyle(TableStyleMsg::DialogOpen),
                    "select" => Message::TableStyle(TableStyleMsg::DialogSelect(v.to_string())),
                    "tab" => Message::TableStyle(TableStyleMsg::DialogTab(v.parse().unwrap_or(0))),
                    "cell" => Message::TableStyle(TableStyleMsg::CellSelect(v.to_string())),
                    "flow" => Message::TableStyle(TableStyleMsg::SetFlow(v.to_string())),
                    "description" => Message::TableStyle(TableStyleMsg::Edit {
                        field: "description",
                        value: v.to_string(),
                    }),
                    "template_pick" => Message::TableStyle(TableStyleMsg::TemplatePick),
                    "template_remove" => Message::TableStyle(TableStyleMsg::TemplateRemove),
                    "apply" => Message::TableStyle(TableStyleMsg::Apply),
                    "close" => Message::TableStyle(TableStyleMsg::DialogClose),
                    "height" => cell("height"),
                    "angle" => cell("angle"),
                    "hmargin" => cell("hmargin"),
                    "vmargin" => cell("vmargin"),
                    "align" => cell("align"),
                    "class" => cell("class"),
                    "datatype" => cell("datatype"),
                    "textstyle" => cell("textstyle"),
                    "textcolor" => cell("textcolor"),
                    "fillcolor" => cell("fillcolor"),
                    "merge" => cell("merge"),
                    "cell_new" => cells(C::CreateOpen),
                    "cell_new_name" => cells(C::CreateName(v.to_string())),
                    "cell_new_start" => cells(C::CreateStart(v.to_string())),
                    "cell_new_ok" => cells(C::CreateOk),
                    "cell_new_cancel" => cells(C::CreateCancel),
                    "notice_close" => cells(C::NoticeClose),
                    "manage" => cells(C::ManageOpen),
                    "manage_select" => cells(C::ManageSelect(v.to_string())),
                    "manage_new" => cells(C::ManageNew),
                    "manage_rename" => {
                        let _ = self.update(cells(C::RenameStart));
                        let _ = self.update(cells(C::RenameText(v.to_string())));
                        cells(C::RenameCommit)
                    }
                    "manage_delete" => cells(C::DeleteAsk),
                    "manage_delete_yes" => cells(C::DeleteAnswer(true)),
                    "manage_delete_no" => cells(C::DeleteAnswer(false)),
                    "manage_ok" => cells(C::ManageOk),
                    "manage_cancel" => cells(C::ManageCancel),
                    "format" => cells(C::FormatOpen),
                    "text_styles" => cells(C::TextStyles),
                    "border_lw" => cells(C::BorderLineweight(v.to_string())),
                    "border_linetype" => cells(C::BorderLinetype(v.to_string())),
                    "border_color" => match crate::ui::style::tablestyle::parse_color_code(v) {
                        Some(color) => cells(C::BorderColor(color)),
                        None => return Err(failure("invalid_value", "Unknown color")),
                    },
                    "border_double" => cells(C::BorderDouble(v == "1")),
                    "border_spacing" => cells(C::BorderSpacing(v.to_string())),
                    "border_apply" => cells(C::BorderApply(v.parse().unwrap_or(0))),
                    "linetype_pick" => cells(C::LinetypePick(v.to_string())),
                    "linetype_ok" => cells(C::LinetypeOk),
                    "linetype_cancel" => cells(C::LinetypeCancel),
                    "linetype_load" => cells(C::LinetypeLoad),
                    "load_toggle" => cells(C::LoadToggle(v.to_string())),
                    "load_ok" => cells(C::LoadOk),
                    "load_cancel" => cells(C::LoadCancel),
                    "reload" => {
                        use crate::ui::style::mleaderstyle::Reload;
                        cells(C::ReloadAnswer(match v {
                            "this" => Reload::This,
                            "all" => Reload::All,
                            "skip" => Reload::Skip,
                            "skip_rest" => Reload::SkipRest,
                            _ => Reload::Cancel,
                        }))
                    }
                    _ => return Err(failure("invalid_value", "Unknown Table Style field")),
                }
            }
            "table_insert_dialog" => {
                use crate::ui::window::annotation_data::{TableInsertField as F, TableInsertion};
                if !self.focus_dialog(crate::app::ModalKind::InsertTable) {
                    return Err(failure("no_dialog", "The Insert Table dialog is not open"));
                }
                let value = string(req, "value")?;
                let (key, v) = value.split_once('=').unwrap_or((value, ""));
                let on = v == "1";
                match key {
                    "style" => Message::Table(TableMsg::InsertStyle(v.to_string())),
                    "columns" => Message::Table(TableMsg::InsertField(F::Columns(v.to_string()))),
                    "rows" => Message::Table(TableMsg::InsertField(F::DataRows(v.to_string()))),
                    "width" => Message::Table(TableMsg::InsertField(F::ColumnWidth(v.to_string()))),
                    "lines" => Message::Table(TableMsg::InsertField(F::RowHeight(v.to_string()))),
                    "window" => Message::Table(TableMsg::InsertField(F::Insertion(if on {
                        TableInsertion::Window
                    } else {
                        TableInsertion::Point
                    }))),
                    "columns_fixed" => Message::Table(TableMsg::InsertField(F::ColumnsFixed(on))),
                    "rows_fixed" => Message::Table(TableMsg::InsertField(F::RowsFixed(on))),
                    "preview" => Message::Table(TableMsg::InsertField(F::Preview(on))),
                    "first_row" => Message::Table(TableMsg::InsertField(F::FirstRowStyle(v.to_string()))),
                    "second_row" => Message::Table(TableMsg::InsertField(F::SecondRowStyle(v.to_string()))),
                    "other_rows" => Message::Table(TableMsg::InsertField(F::OtherRowStyle(v.to_string()))),
                    "extra_rows" => Message::Table(TableMsg::InsertField(F::ExtraRows(v.to_string()))),
                    "extra_columns" => Message::Table(TableMsg::InsertField(F::ExtraColumns(v.to_string()))),
                    // "keep=<option index>:<0|1>", the -TABLE Options order.
                    "keep" => {
                        let (index, state) = v.split_once(':').unwrap_or((v, "1"));
                        Message::Table(TableMsg::InsertField(F::TemplateOption(
                            index.parse().unwrap_or(0),
                            state == "1",
                        )))
                    }
                    "styles" => Message::Table(TableMsg::InsertManageStyles),
                    "ok" => Message::Table(TableMsg::InsertApply),
                    _ => return Err(failure("invalid_value", "Unknown Insert Table field")),
                }
            }
            // The open Block Definition dialog: `name=…`, `open_in_editor=0|1`,
            // `base_on_screen=0|1`, `base_x=…`, `base_y=…`, `base_z=…`,
            // `objects_on_screen=0|1`, `create_empty`, `select_objects`.
            "block_def_dialog" => {
                if self.block_dialogs.block_definition.is_none() {
                    return Err(failure(
                        "no_dialog",
                        "The Block Definition dialog is not open",
                    ));
                }
                let value = string(req, "value")?;
                let (key, v) = value.split_once('=').unwrap_or((value, ""));
                let on = v == "1";
                match key {
                    "name" => Message::BlockDef(BlockDefMsg::NameSelect(v.to_string())),
                    "open_in_editor" => Message::BlockDef(BlockDefMsg::OpenInEditor(on)),
                    "base_on_screen" => Message::BlockDef(BlockDefMsg::BaseOnScreen(on)),
                    // A typed base coordinate is authoritative: the single
                    // message clears the on-screen pick and stores the value
                    // atomically, so field order no longer changes the result.
                    "base_x" => Message::BlockDef(BlockDefMsg::BaseX(v.to_string())),
                    "base_y" => Message::BlockDef(BlockDefMsg::BaseY(v.to_string())),
                    "base_z" => Message::BlockDef(BlockDefMsg::BaseZ(v.to_string())),
                    "objects_on_screen" => Message::BlockDef(BlockDefMsg::ObjectsOnScreen(on)),
                    "create_empty" => Message::BlockDef(BlockDefMsg::CreateEmpty),
                    "select_objects" => Message::BlockDef(BlockDefMsg::SelectObjects),
                    "mode" => {
                        use crate::ui::window::block_definition::BlockObjectMode;
                        let mode = match v.to_ascii_lowercase().as_str() {
                            "retain" => BlockObjectMode::Retain,
                            "convert" => BlockObjectMode::Convert,
                            "delete" => BlockObjectMode::Delete,
                            _ => {
                                return Err(failure(
                                    "invalid_value",
                                    "mode is retain, convert or delete",
                                ))
                            }
                        };
                        Message::BlockDef(BlockDefMsg::ObjectMode(mode))
                    }
                    "annotative" => Message::BlockDef(BlockDefMsg::Annotative(on)),
                    "match_orientation" => Message::BlockDef(BlockDefMsg::MatchOrientation(on)),
                    "scale_uniformly" => Message::BlockDef(BlockDefMsg::ScaleUniformly(on)),
                    "allow_exploding" => Message::BlockDef(BlockDefMsg::AllowExploding(on)),
                    "unit" => {
                        let unit = v
                            .trim()
                            .parse::<i16>()
                            .or_else(|_| match v.to_ascii_lowercase().as_str() {
                                "inch" | "inches" => Ok(1),
                                "foot" | "feet" => Ok(2),
                                "mm" => Ok(4),
                                "cm" => Ok(5),
                                "m" | "meter" | "meters" => Ok(6),
                                _ => Err(()),
                            })
                            .map_err(|_| {
                                failure("invalid_value", "unit is an insertion unit code or name")
                            })?;
                        Message::BlockDef(BlockDefMsg::Unit(unit))
                    }
                    "description" => Message::BlockDef(BlockDefMsg::Description(v.to_string())),
                    "hyperlink" => Message::BlockDef(BlockDefMsg::Hyperlink),
                    _ => return Err(failure("invalid_value", "Unknown block definition field")),
                }
            }
            "wblock_dialog" => {
                if self.dialogs.wblock.is_none() {
                    return Err(failure("no_dialog", "The Write Block dialog is not open"));
                }
                let value = string(req, "value")?;
                let (key, v) = value.split_once('=').unwrap_or((value, ""));
                use crate::ui::window::wblock::{WblockObjectMode, WblockSourceMode};
                match key {
                    "source" => {
                        let mode = match v.to_ascii_lowercase().as_str() {
                            "block" => WblockSourceMode::Block,
                            "entire" | "drawing" => WblockSourceMode::EntireDrawing,
                            "objects" | "object" => WblockSourceMode::Objects,
                            _ => {
                                return Err(failure(
                                    "invalid_value",
                                    "source is block, entire or objects",
                                ))
                            }
                        };
                        Message::Wblock(WblockMsg::SourceMode(mode))
                    }
                    "block" => Message::Wblock(WblockMsg::BlockSelect(v.to_string())),
                    "base_x" => Message::Wblock(WblockMsg::BaseX(v.to_string())),
                    "base_y" => Message::Wblock(WblockMsg::BaseY(v.to_string())),
                    "base_z" => Message::Wblock(WblockMsg::BaseZ(v.to_string())),
                    "object_mode" => {
                        let mode = match v.to_ascii_lowercase().as_str() {
                            "retain" => WblockObjectMode::Retain,
                            "convert" => WblockObjectMode::Convert,
                            "delete" => WblockObjectMode::Delete,
                            _ => {
                                return Err(failure(
                                    "invalid_value",
                                    "object_mode is retain, convert or delete",
                                ))
                            }
                        };
                        Message::Wblock(WblockMsg::ObjectMode(mode))
                    }
                    "file" => Message::Wblock(WblockMsg::FilePath(v.to_string())),
                    "unit" => {
                        let unit = v
                            .trim()
                            .parse::<i16>()
                            .or_else(|_| match v.to_ascii_lowercase().as_str() {
                                "inch" | "inches" => Ok(1),
                                "foot" | "feet" => Ok(2),
                                "mm" => Ok(4),
                                "cm" => Ok(5),
                                "m" | "meter" | "meters" => Ok(6),
                                _ => Err(()),
                            })
                            .map_err(|_| {
                                failure("invalid_value", "unit is an insertion unit code or name")
                            })?;
                        Message::Wblock(WblockMsg::Unit(unit))
                    }
                    _ => return Err(failure("invalid_value", "Unknown write block dialog field")),
                }
            }
            // One field of the open attribute definition dialog: `tag=…`,
            // `prompt=…`, `default=…`, `justify=MC`, `style=…`, `height=…`,
            // `rotation=…`, `width=…`, `on_screen=0|1`, `x=…` / `y=…` / `z=…`,
            // `mode=<bit>:0|1`, `annotative=0|1`, `align_below=0|1`, `edit_value`, `dismiss`.
            "attr_editor" if self.attribute_editor.attr_editor_session.is_some() => {
                use crate::ui::window::attribute_editor::{AttrAnswer, AttrTab};
                let value = string(req, "value")?;
                let (key, v) = value.split_once('=').unwrap_or((value, ""));
                let idx = self.attribute_editor.attr_editor_selected;
                match key {
                    "tab" => Message::Attr(AttrMsg::EditorTab(match v {
                        "text" => AttrTab::TextOptions,
                        "properties" => AttrTab::Properties,
                        _ => AttrTab::Attribute,
                    })),
                    "row" => Message::Attr(AttrMsg::EditorSelect(
                        v.parse::<usize>()
                            .map_err(|_| failure("invalid_value", "row=<n>"))?,
                    )),
                    "value" => Message::Attr(AttrMsg::EditorInput {
                        idx,
                        value: v.into(),
                    }),
                    "style" => Message::Attr(AttrMsg::EditorTextStyle(v.into())),
                    "justify" => Message::Attr(AttrMsg::EditorJustify(v.into())),
                    "height" => Message::Attr(AttrMsg::EditorHeight(v.into())),
                    "rotation" => Message::Attr(AttrMsg::EditorRotation(v.into())),
                    "width" => Message::Attr(AttrMsg::EditorWidth(v.into())),
                    "oblique" => Message::Attr(AttrMsg::EditorOblique(v.into())),
                    "boundary" => Message::Attr(AttrMsg::EditorBoundary(v.into())),
                    "backwards" => Message::Attr(AttrMsg::EditorBackwards(v == "1")),
                    "upside_down" => Message::Attr(AttrMsg::EditorUpsideDown(v == "1")),
                    "annotative" => Message::Attr(AttrMsg::EditorAnnotative(v == "1")),
                    "layer" => Message::Attr(AttrMsg::EditorLayer(v.into())),
                    "linetype" => Message::Attr(AttrMsg::EditorLinetype(v.into())),
                    "color" => Message::Attr(AttrMsg::EditorColor(v.into())),
                    "apply" => Message::Attr(AttrMsg::EditorApply),
                    "ok" => Message::Attr(AttrMsg::EditorOk),
                    "cancel" => Message::Attr(AttrMsg::EditorCancel),
                    "help" => Message::Attr(AttrMsg::EditorHelp),
                    "select_block" => Message::Attr(AttrMsg::EditorSelectBlock),
                    "answer" => Message::Attr(AttrMsg::EditorAnswer(match v {
                        "save" => AttrAnswer::Save,
                        "discard" => AttrAnswer::Discard,
                        _ => AttrAnswer::Stay,
                    })),
                    "dismiss" => Message::Attr(AttrMsg::EditorDismissError),
                    "edit_value" => Message::Attr(AttrMsg::EditorEditValue),
                    "insert_field" => Message::Attr(AttrMsg::EditorInsertField),
                    _ => return Err(failure("invalid_value", "Unknown attribute editor field")),
                }
            }
            "attr_editor" => {
                return Err(failure("no_dialog", "The attribute editor is not open"));
            }
            "attdef_dialog" => {
                use crate::ui::window::attdef_dialog::{AttdefDialogMsg as M, JustifyChoice};
                let value = string(req, "value")?;
                let (key, v) = value.split_once('=').unwrap_or((value, ""));
                let on = v == "1";
                let editing = self.focus_dialog(crate::app::ModalKind::AttDefEdit);
                Message::AttdefDialog(match key {
                    "tag" if editing => M::EditTag(v.into()),
                    "prompt" if editing => M::EditPrompt(v.into()),
                    "default" if editing => M::EditDefault(v.into()),
                    "tag" => M::Tag(v.into()),
                    "prompt" => M::Prompt(v.into()),
                    "default" => M::Default(v.into()),
                    "style" => M::Style(v.into()),
                    "height" => M::Height(v.into()),
                    "rotation" => M::Rotation(v.into()),
                    "width" => M::Width(v.into()),
                    "on_screen" => M::OnScreen(on),
                    "annotative" => M::Annotative(on),
                    "align_below" => M::AlignBelow(on),
                    "edit_value" => M::EditValue,
                    "dismiss" => M::DismissError,
                    "insert_field" if editing => M::EditInsertField,
                    "insert_field" => M::InsertField,
                    "x" => M::Coord(0, v.into()),
                    "y" => M::Coord(1, v.into()),
                    "z" => M::Coord(2, v.into()),
                    "justify" => M::Justify(JustifyChoice(
                        crate::modules::draw::draw::attdef::Justify::from_keyword(v)
                            .ok_or_else(|| failure("invalid_value", "Unknown justification"))?,
                    )),
                    "mode" => {
                        let (bit, state) = v.split_once(':').unwrap_or((v, "1"));
                        let bit = bit
                            .parse::<u8>()
                            .map_err(|_| failure("invalid_value", "mode=<bit>:0|1"))?;
                        M::Mode(bit, state == "1")
                    }
                    _ => return Err(failure("invalid_value", "Unknown attdef dialog field")),
                })
            }
            // The open Block Attribute Manager: `block=<name>`, `select=<row>`,
            // `up`, `down`, `remove`, `edit`, `tab=attribute|text|properties`,
            // `tag=…`, `prompt=…`, `default=…`, `mode=<invisible|verify|preset|multiline>:0|1`,
            // `style=…`, `justify=MC`, `height=…`, `rotation=…`, `width=…`, `oblique=…`,
            // `boundary=…`, `annotative=0|1`, `backwards=0|1`, `upside_down=0|1`,
            // `layer=…`, `linetype=…`, `color=…`, `lineweight=…`, `column=<name>:0|1`,
            // `more_columns`, `apply_existing=0|1`, `emphasize=0|1`, `live=0|1`,
            // `pick`, `sync`, `apply`, `ok`, `cancel`.
            "attman_dialog" => {
                use crate::ui::window::attman_dialog::{AttManMsg as A, Column, EditTab};
                let Some(state) = self.attribute_dialogs.attman.as_ref() else {
                    return Err(failure("no_dialog", "The attribute manager is not open"));
                };
                let value = string(req, "value")?;
                let (key, v) = value.split_once('=').unwrap_or((value, ""));
                let on = v == "1";
                Message::AttMan(match key {
                    "block" => A::Block(
                        state
                            .blocks
                            .iter()
                            .position(|b| b.name.eq_ignore_ascii_case(v))
                            .ok_or_else(|| failure("invalid_value", "No such attributed block"))?,
                    ),
                    "select" => A::Select(
                        v.parse()
                            .ok()
                            .filter(|r: &usize| *r < state.rows.len())
                            .ok_or_else(|| failure("invalid_value", "No such row"))?,
                    ),
                    "up" => A::MoveUp,
                    "down" => A::MoveDown,
                    "remove" => A::Remove,
                    "edit" => A::ToggleEdit,
                    "tab" => A::Tab(match v {
                        "text" => EditTab::Text,
                        "properties" => EditTab::Properties,
                        _ => EditTab::Attribute,
                    }),
                    "tag" => A::Tag(v.into()),
                    "prompt" => A::Prompt(v.into()),
                    "default" => A::Default(v.into()),
                    "mode" => {
                        let (mode, state) = v.split_once(':').unwrap_or((v, "1"));
                        let mode = match mode {
                            "invisible" => "invisible",
                            "verify" => "verify",
                            "preset" => "preset",
                            "multiline" => "multiline",
                            _ => return Err(failure("invalid_value", "Unknown mode")),
                        };
                        A::Mode(mode, state == "1")
                    }
                    "style" => A::Style(v.into()),
                    "justify" => A::Justify(
                        crate::modules::draw::draw::attdef::Justify::from_keyword(v)
                            .ok_or_else(|| failure("invalid_value", "Unknown justification"))?,
                    ),
                    "height" => A::Height(v.into()),
                    "rotation" => A::Rotation(v.into()),
                    "width" => A::Width(v.into()),
                    "oblique" => A::Oblique(v.into()),
                    "boundary" => A::Boundary(v.into()),
                    "annotative" => A::Annotative(on),
                    "backwards" => A::Backwards(on),
                    "upside_down" => A::UpsideDown(on),
                    "layer" => A::Layer(v.into()),
                    "linetype" => A::Linetype(v.into()),
                    "color" => A::Color(v.into()),
                    "lineweight" => A::Lineweight(v.into()),
                    "column" => {
                        let (name, state) = v.split_once(':').unwrap_or((v, "1"));
                        A::Column(
                            Column::from_name(name)
                                .ok_or_else(|| failure("invalid_value", "Unknown column"))?,
                            state == "1",
                        )
                    }
                    "more_columns" => A::MoreColumns,
                    "apply_existing" => A::ApplyExisting(on),
                    "emphasize" => A::Emphasize(on),
                    "live" => A::Live(on),
                    "pick" => A::PickBlock,
                    "sync" => A::Sync,
                    "apply" => A::Apply,
                    "ok" => A::Ok,
                    "cancel" => A::Cancel,
                    _ => return Err(failure("invalid_value", "Unknown attribute manager field")),
                })
            }
            // One field of the open Field dialog: `category=<index>`, `name=Date`,
            // `date=yyyy-MM-dd`, `case=0..4`, `file=1|2|3`, `ext=0|1`, `size=0..2`,
            // `sysvar=dimscale`, `diesel=…`, `named_type=<index>`, `named=<index>`,
            // `prop=Area`, `select_object`, `formula=(1+2)*3`, `formula_format=<index>`,
            // `precision=<index>`, `link_text=…`, `link_url=…`, `plot_scale=<index>`.
            "field_dialog" => {
                use crate::ui::window::field_dialog::{self as fd, FieldDialogMsg as F};
                let value = string(req, "value")?;
                let (key, v) = value.split_once('=').unwrap_or((value, ""));
                // The dialog indexes its lists with these, so one out of range
                // would panic while it draws.
                let index = |len: usize| {
                    v.parse::<usize>()
                        .ok()
                        .filter(|i| *i < len)
                        .ok_or_else(|| failure("invalid_value", "index out of range"))
                };
                let named_len = self
                    .field_dialogs.field_dialog
                    .as_ref()
                    .map_or(0, |d| d.named_names.len());
                let known = |list: &[&'static str]| {
                    list.iter()
                        .copied()
                        .find(|n| n.eq_ignore_ascii_case(v))
                        .ok_or_else(|| failure("invalid_value", "unknown name"))
                };
                Message::FieldDialog(match key {
                    "category" => F::Category(index(fd::CATEGORIES.len())?),
                    "name" => F::Name(known(&fd::fields_of(0))?),
                    "date" => F::DateFormat(v.into()),
                    "case" => F::TextCase(index(fd::TEXT_CASES.len())?),
                    "file" => F::FileParts(
                        v.parse::<u8>()
                            .map_err(|_| failure("invalid_value", "1|2|3"))?,
                    ),
                    "ext" => F::FileExtension(v == "1"),
                    "size" => F::SizeUnit(index(fd::SIZE_UNITS.len())?),
                    "sysvar" => F::SysVar(v.into()),
                    "diesel" => F::Diesel(v.into()),
                    "named_type" => F::NamedType(index(fd::NAMED_TYPES.len())?),
                    "named" => F::Named(index(named_len)?),
                    "prop" => F::ObjectProp(known(&[
                        "Area",
                        "Center",
                        "Circumference",
                        "Diameter",
                        "EndPoint",
                        "Length",
                        "Radius",
                        "StartPoint",
                    ])?),
                    "select_object" => F::SelectObject,
                    "formula" => F::Formula(v.into()),
                    "formula_format" => {
                        F::FormulaFormat(index(document::fields::FORMULA_FORMATS.len())?)
                    }
                    "precision" => F::FormulaPrecision(index(fd::FORMULA_PRECISIONS.len())?),
                    "link_text" => F::HyperlinkText(v.into()),
                    "link_url" => F::HyperlinkUrl(v.into()),
                    "plot_scale" => {
                        F::PlotScale(index(document::fields::PLOT_SCALE_FORMATS.len())?)
                    }
                    "count" => F::CountExpression(v.into()),
                    "show_instances" => F::ShowCountInstances,
                    "ss_custom" => F::SsCustom(v.into()),
                    "ss_set" => F::SsSet(v.parse().map_err(|_| failure("invalid_value", "index"))?),
                    "ss_dst" => F::SsPicked(Some(std::path::PathBuf::from(v))),
                    "ss_node" => {
                        let state = self
                            .field_dialogs.field_dialog
                            .as_ref()
                            .ok_or_else(|| failure("invalid_state", "No Field dialog"))?;
                        let db = state
                            .ss_sets
                            .get(state.ss_set)
                            .ok_or_else(|| failure("invalid_state", "No sheet set"))?;
                        let views = state.name == "SheetView";
                        let id = fd::nav_nodes(db, views)
                            .into_iter()
                            .find(|(_, id, label, _)| label == v || id == v)
                            .map(|(_, id, _, _)| id)
                            .ok_or_else(|| failure("invalid_value", "No such node"))?;
                        F::SsNode(id)
                    }
                    "ss_prop" => F::SsProp(v.into()),
                    "ss_href" => F::SsHref(v == "1"),
                    "ss_placeholder" => F::SsPlaceholder(index(fd::PLACEHOLDER_TYPES.len())?),
                    "ss_scale" => {
                        F::SsScaleFormat(index(document::fields::PLOT_SCALE_FORMATS.len())?)
                    }
                    "placeholder" => F::PlaceholderProperty(index(
                        document::fields::BLOCK_PLACEHOLDER_PROPERTIES.len()
                            + self
                                .field_dialogs
                                .field_dialog
                                .as_ref()
                                .map_or(0, |state| state.placeholder_parameters.len()),
                    )?),
                    "table_function" => F::TableFunction(
                        ["Average", "Sum", "Count", "Cell"]
                            .into_iter()
                            .find(|f| f.eq_ignore_ascii_case(v))
                            .ok_or_else(|| failure("invalid_value", "Average|Sum|Count|Cell"))?,
                    ),
                    _ => return Err(failure("invalid_value", "Unknown field dialog key")),
                })
            }
            // Sheet Set Manager and its dialogs: "open=<dst>", "tab=list|views|model",
            // "select=<target>", "activate=<target>", "menu=<action>:<target>"
            // (open, new_sheet, new_subset, import, rename, remove, properties,
            // close; a target is a sheet number or title, a subset name or
            // "set"), "import_file=<dwg>", "new" (wizard), "existing=0|1",
            // "step=<n>", "name=", "description=", "folder=", "hierarchy=0|1",
            // "add_folder=<dir>", "layout=<i>:0|1", "wizard_props",
            // "row=<i>:<value>", "prompt=0|1:<row>", "template=<file>",
            // "custom=<i>:<value>", "add_custom", "custom_name=", "custom_default=",
            // "custom_owner=0|1", "add_custom_ok", "number=", "title=",
            // "file_name=", "pick_layout=<i>", "ok", "cancel".
            "sheet_set" => {
                use crate::ui::window::sheet_set::{
                    FieldId as F, MenuAction as A, SheetSetMsg as M, SsmTab, WizardMsg as W,
                };
                let value = string(req, "value")?;
                let (key, arg) = value.split_once('=').unwrap_or((value, ""));
                let target = |app: &Self, spec: &str| {
                    app.sheet_set_target(spec)
                        .ok_or_else(|| failure("invalid_value", "No such sheet set component"))
                };
                let index_value = |spec: &str| -> Result<(usize, String), Value> {
                    let (i, v) = spec.split_once(':').unwrap_or((spec, ""));
                    Ok((
                        i.parse()
                            .map_err(|_| failure("invalid_value", "Expected <index>:<value>"))?,
                        v.to_string(),
                    ))
                };
                Message::SheetSet(match key {
                    "open" => M::OpenPicked(Some(std::path::PathBuf::from(arg))),
                    "import_file" => M::ImportPicked(Some(std::path::PathBuf::from(arg))),
                    "tab" => M::Tab(match arg {
                        "views" => SsmTab::SheetViews,
                        "model" => SsmTab::ModelViews,
                        _ => SsmTab::SheetList,
                    }),
                    "select" => M::Select(target(self, arg)?),
                    "activate" => M::Activate(target(self, arg)?),
                    "menu" => {
                        let (action, spec) = arg.split_once(':').unwrap_or((arg, "set"));
                        let action = match action {
                            "open" => A::Open,
                            "new_sheet" => A::NewSheet,
                            "new_subset" => A::NewSubset,
                            "import" => A::ImportLayout,
                            "rename" => A::Rename,
                            "remove" => A::Remove,
                            "properties" => A::Properties,
                            "close" => A::Close,
                            _ => {
                                return Err(failure(
                                    "invalid_value",
                                    "Unknown sheet set menu action",
                                ))
                            }
                        };
                        if action == A::ImportLayout {
                            self.sheet_sets.sheet_set_import_parent = Some(target(self, spec)?);
                            return Ok(Task::none());
                        }
                        M::Menu(target(self, spec)?, action)
                    }
                    "new" => return Ok(self.dispatch_command("NEWSHEETSET")),
                    "existing" => M::Wizard(W::Existing(arg == "1")),
                    "step" => M::Wizard(W::Step(
                        arg.parse().map_err(|_| failure("invalid_value", "step"))?,
                    )),
                    "layout" => {
                        let (i, v) = index_value(arg)?;
                        M::Wizard(W::LayoutOn(i, v == "1"))
                    }
                    "name" => M::Input(F::Name, arg.into()),
                    "description" => M::Input(F::Description, arg.into()),
                    "folder" => M::Input(F::Folder, arg.into()),
                    "hierarchy" => M::Toggle(F::Hierarchy, arg == "1"),
                    "add_folder" => {
                        M::FolderPicked(F::AddFolder, Some(std::path::PathBuf::from(arg)))
                    }
                    "wizard_props" => M::WizardProperties,
                    "row" => {
                        let (i, v) = index_value(arg)?;
                        M::Input(F::Row(i), v)
                    }
                    "prompt" => {
                        let (i, v) = index_value(arg)?;
                        M::Choose(F::Row(i), usize::from(v != "1"))
                    }
                    "template" => M::TemplatePicked(Some(std::path::PathBuf::from(arg))),
                    "custom" => {
                        let (i, v) = index_value(arg)?;
                        M::CustomValue(i, v)
                    }
                    "add_custom" => M::AddCustom,
                    "custom_name" => M::Input(F::CustomName, arg.into()),
                    "custom_default" => M::Input(F::CustomDefault, arg.into()),
                    "custom_owner" => M::Choose(F::CustomOwner, usize::from(arg == "1")),
                    "add_custom_ok" => M::AddCustomOk,
                    "number" => M::Input(F::Number, arg.into()),
                    "title" => M::Input(F::Title, arg.into()),
                    "file_name" => M::Input(F::FileName, arg.into()),
                    "pick_layout" => M::Choose(
                        F::Layout,
                        arg.parse().map_err(|_| failure("invalid_value", "index"))?,
                    ),
                    "refresh" => M::Refresh,
                    "open_after" => M::Toggle(F::OpenAfter, arg == "1"),
                    "row_toggle" => {
                        let (i, v) = index_value(arg)?;
                        M::Toggle(F::Row(i), v == "1")
                    }
                    "publish" => M::Toggle(F::Publish, arg == "1"),
                    "layout_name" => M::Input(F::LayoutName, arg.into()),
                    "rename_opt" => {
                        let (i, v) = index_value(arg)?;
                        M::Toggle(F::RenameOption(i.min(3)), v == "1")
                    }
                    "import_add" => {
                        M::ImportAdd(arg.split('|').map(std::path::PathBuf::from).collect())
                    }
                    "import_row" => {
                        let (i, v) = index_value(arg)?;
                        M::Toggle(F::ImportRow(i), v == "1")
                    }
                    "prefix" => M::Toggle(F::ImportPrefix, arg == "1"),
                    "previous" => M::Previous,
                    "next" => M::Next,
                    "views_by_category" => M::ViewsByCategory(arg == "1"),
                    "new_category" => M::NewCategory,
                    "category" => {
                        let id = self
                            .sheet_sets.sheet_set
                            .db()
                            .and_then(|db| {
                                db.view_categories()
                                    .iter()
                                    .find(|c| c.prop("Name") == Some(arg))
                                    .map(|c| c.id().to_string())
                            })
                            .ok_or_else(|| failure("invalid_value", "No such view category"))?;
                        M::CategoryProperties(id)
                    }
                    "remove_category" => {
                        let id = self
                            .sheet_sets.sheet_set
                            .db()
                            .and_then(|db| {
                                db.view_categories()
                                    .iter()
                                    .find(|c| c.prop("Name") == Some(arg))
                                    .map(|c| c.id().to_string())
                            })
                            .ok_or_else(|| failure("invalid_value", "No such view category"))?;
                        M::CategoryRemove(id)
                    }
                    "category_block" => {
                        let (i, v) = index_value(arg)?;
                        M::Toggle(F::CategoryBlock(i), v == "1")
                    }
                    "add_location" => M::LocationPicked(Some(std::path::PathBuf::from(arg))),
                    "remove_location" => {
                        let id = self
                            .sheet_sets.sheet_set
                            .locations
                            .iter()
                            .find(|(_, folder, _)| {
                                document::sheet_set::path_key(folder)
                                    == document::sheet_set::path_key(arg)
                            })
                            .map(|(id, _, _)| id.clone())
                            .ok_or_else(|| failure("invalid_value", "No such location"))?;
                        M::RemoveLocation(id)
                    }
                    "open_drawing" => M::OpenDrawing(arg.into()),
                    "toggle_drawing" => M::ToggleDrawing(arg.into()),
                    "see_views" => M::SeeViews(arg.into()),
                    // place=<drawing>[|<view>]
                    "place" => {
                        let (drawing, view) = arg
                            .split_once('|')
                            .map_or((arg, None), |(d, v)| (d, Some(v.to_string())));
                        M::PlaceOnSheet(drawing.into(), view)
                    }
                    // view=<view title or number - title>:<display|rename|label|category=<name>|callout=<block>>
                    "view" => {
                        use crate::ui::window::sheet_set::ViewAction as VA;
                        let (spec, action) = arg
                            .rsplit_once(':')
                            .ok_or_else(|| failure("invalid_value", "view=<view>:<action>"))?;
                        let db = self
                            .sheet_sets.sheet_set
                            .db()
                            .ok_or_else(|| failure("invalid_state", "No sheet set"))?;
                        let view = db
                            .sheets()
                            .into_iter()
                            .flat_map(|s| db.sheet_views(s))
                            .find(|v| {
                                document::sheet_set::number_and_title(v) == spec
                                    || v.prop("Title") == Some(spec)
                            })
                            .map(|v| v.id().to_string())
                            .ok_or_else(|| failure("invalid_value", "No such sheet view"))?;
                        let (verb, name) = action.split_once('=').unwrap_or((action, ""));
                        let a = match verb {
                            "display" => VA::Display,
                            "rename" => VA::Rename,
                            "label" => VA::Label,
                            "category" => VA::Category(
                                db.view_categories()
                                    .iter()
                                    .find(|c| c.prop("Name") == Some(name))
                                    .map(|c| c.id().to_string())
                                    .ok_or_else(|| {
                                        failure("invalid_value", "No such view category")
                                    })?,
                            ),
                            "callout" => VA::Callout(
                                db.callout_blocks()
                                    .iter()
                                    .find(|b| b.prop("Name") == Some(name))
                                    .map(|b| b.id().to_string())
                                    .ok_or_else(|| {
                                        failure("invalid_value", "No such callout block")
                                    })?,
                            ),
                            _ => {
                                return Err(failure(
                                    "invalid_value",
                                    "display|rename|label|category=|callout=",
                                ))
                            }
                        };
                        M::ViewMenu(view, a)
                    }
                    "add_blocks" => M::AddBlocks,
                    "block_list_select" => M::BlockListSelect(
                        arg.parse().map_err(|_| failure("invalid_value", "index"))?,
                    ),
                    "block_list_add" => M::BlockListAdd,
                    "block_list_delete" => M::BlockListDelete,
                    "select_block_file" => {
                        M::SelectBlockPicked(Some(std::path::PathBuf::from(arg)))
                    }
                    "select_block_whole" => M::SelectBlockWhole(arg == "1"),
                    "select_block_check" => {
                        let (i, v) = index_value(arg)?;
                        M::SelectBlockCheck(i, v == "1")
                    }
                    "ok" => M::Ok,
                    "cancel" => M::Cancel,
                    _ => return Err(failure("invalid_value", "Unknown sheet set action")),
                })
            }
            "ribbon_dropdown" => Message::Panels(PanelsMsg::ToggleRibbonDropdown(string(req, "value")?.into())),
            // The open plugin dialog, one change per call: `<control id>=<value>`
            // (the text of a text, number, password, date, file or folder
            // field; `1`/`0` for a checkbox; an option's text or index for a
            // choice, radio group or list box; a number for a slider; `r,g,b`
            // for a colour), `button=<id>`, `submit` or `cancel`. A list row
            // takes `click=<id>`, `button=<id>` and `1`/`0` for its mark. The
            // `state` read lists its rows and values under `plugin_dialog`.
            "plugin_dialog" => {
                use crate::ui::window::plugin_dialog::PluginDialogMsg as D;
                use ocs_plugin_api::dialog::{DialogControl as C, DialogValue};
                fn find<'a>(controls: &'a [C], id: &str) -> Option<&'a C> {
                    controls.iter().find_map(|control| match control {
                        C::Fields { controls, .. }
                        | C::Row { controls, .. }
                        | C::Column { controls, .. }
                        | C::Sized { controls, .. }
                        | C::Scroll { controls, .. }
                        | C::Tabs { pages: controls, .. }
                        | C::Popup { controls, .. }
                            if control.id() != Some(id) =>
                        {
                            find(controls, id)
                        }
                        _ => (control.id() == Some(id)).then_some(control),
                    })
                }
                if !self.focus_dialog(crate::app::ModalKind::PluginDialog) {
                    return Err(failure("no_dialog", "No plugin dialog is open"));
                }
                let spec = string(req, "value")?;
                let invalid = || failure("invalid_value", spec);
                let state = self
                    .plugins
                    .plugin_dialog_state
                    .as_ref()
                    .ok_or_else(|| failure("no_dialog", "No plugin dialog is open"))?;
                Message::PluginDialog(match spec {
                    "submit" => D::Submit,
                    "cancel" => D::Cancel,
                    _ => {
                        let (key, value) = spec.split_once('=').ok_or_else(invalid)?;
                        let named =
                            |id: &str| state.def.rows.iter().find_map(|row| find(&row.controls, id));
                        let button = key == "button";
                        let click = key == "click" && named(key).is_none();
                        let id = if button || click { value } else { key };
                        let control = named(id)
                            .ok_or_else(|| failure("no_control", format!("The dialog has no control {id}")))?;
                        let index = |options: &[String]| {
                            options
                                .iter()
                                .position(|option| option == value)
                                .or_else(|| value.parse().ok().filter(|i| *i < options.len()))
                                .ok_or_else(invalid)
                        };
                        let id = id.to_owned();
                        match control {
                            C::Button { action, .. }
                            | C::StyledButton { action, .. }
                            | C::ImageButton { action, .. }
                                if button =>
                            {
                                D::ButtonClick(id, action.clone())
                            }
                            C::ListRow { .. } if click => D::ButtonClick(id, None),
                            C::ListRow { button: Some(_), .. } if button => {
                                D::ControlEvent(id, "button".to_string(), None)
                            }
                            _ if button || click => return Err(invalid()),
                            C::Checkbox { .. } | C::Popup { .. } | C::ListRow { mark: Some(_), .. } => {
                                let on = match value {
                                    "1" | "true" => true,
                                    "0" | "false" => false,
                                    _ => return Err(invalid()),
                                };
                                if matches!(control, C::ListRow { .. }) {
                                    D::RowMark(id, on)
                                } else {
                                    D::BoolToggle(id, on)
                                }
                            }
                            C::Choice { options, .. }
                            | C::RadioGroup { options, .. }
                            | C::Tabs {
                                labels: options, ..
                            } => D::ChoiceSelect(id, index(options.as_slice())?),
                            C::ListBox { options, .. } => D::ListSelect(id, index(options.as_slice())?),
                            C::Slider { .. } => {
                                D::SliderChange(id, value.parse().map_err(|_| invalid())?)
                            }
                            C::Color { .. } => {
                                let rgb: Vec<u8> =
                                    value.split(',').filter_map(|v| v.trim().parse().ok()).collect();
                                D::ColorChange(id, rgb.try_into().map_err(|_| invalid())?)
                            }
                            C::FilePicker { .. } | C::FolderPicker { .. } => {
                                D::FileTextChange(id, value.to_owned())
                            }
                            C::Text { .. } | C::Number { .. } | C::Password { .. } | C::Date { .. } => {
                                D::TextChange(id, value.to_owned())
                            }
                            C::Sketch { .. } | C::Svg { .. } => {
                                let events = state
                                    .pointer_use(&id)
                                    .and_then(|on| preview_events(on, value))
                                    .ok_or_else(invalid)?;
                                let send = |(action, points): (&str, _)| {
                                    let points = Some(DialogValue::PreviewPoints(points));
                                    let event =
                                        D::ControlEvent(id.clone(), action.to_owned(), points);
                                    self.update(Message::PluginDialog(event))
                                };
                                let tasks: Vec<_> = events.into_iter().map(send).collect();
                                return Ok(Task::batch(tasks));
                            }
                            _ => return Err(invalid()),
                        }
                    }
                })
            }
            "ribbon_press" => {
                let spec = string(req, "value")?;
                let (tab, button) = spec
                    .split_once('/')
                    .ok_or_else(|| failure("invalid_value", "Use <tab>/<button>"))?;
                self.ribbon
                    .press_message(tab, button)
                    .ok_or_else(|| failure("no_button", "No such button on that ribbon tab"))?
            }
            // The Password Protected PDF window, one field per call:
            // "password=<text>", "show=0|1", "remember=0|1", "ok", "cancel" or
            // "help".
            "pdf_password_dialog" => {
                use crate::ui::window::pdf_password_dialog::PdfPasswordMsg as P;
                if !self.focus_dialog(crate::app::ModalKind::PdfPassword) {
                    return Err(failure(
                        "no_dialog",
                        "The Password Protected PDF window is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let flag = || match value {
                    "1" => Ok(true),
                    "0" => Ok(false),
                    _ => Err(failure("invalid_value", spec)),
                };
                if key == "cancel" {
                    Message::CloseModal
                } else {
                    Message::PdfPassword(match key {
                        "password" => P::Input(value.to_string()),
                        "show" => P::Show(flag()?),
                        "remember" => P::Remember(flag()?),
                        "ok" => P::Ok,
                        "help" => P::Help,
                        _ => {
                            return Err(failure(
                                "invalid_value",
                                "Unknown Password Protected PDF field",
                            ))
                        }
                    })
                }
            }
            // The Check Spelling window, one step per call:
            // "scope=drawing|space|selection", "start", "replacement=<text>",
            // "change", "change_all", "ignore", "ignore_all", "add", "undo",
            // "language=<name>", "settings", "option=<n>,0|1" (0 dimension
            // text … 7 punctuation) or "close".
            "spell_dialog" => {
                use crate::ui::window::spell_dialog::{SpellMsg as S, SpellScope, SpellSetting};
                if !self.focus_dialog(crate::app::ModalKind::Spell) {
                    return Err(failure(
                        "no_dialog",
                        "The Check Spelling window is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let message = match key {
                    "close" => S::Help,
                    "scope" => S::Scope(match value {
                        "space" => SpellScope::Space,
                        "selection" => SpellScope::Selection,
                        _ => SpellScope::Drawing,
                    }),
                    "start" => S::Start,
                    "replacement" => S::Replacement(value.to_string()),
                    "change" => S::Change,
                    "change_all" => S::ChangeAll,
                    "ignore" => S::Ignore,
                    "ignore_all" => S::IgnoreAll,
                    "add" => S::AddWord,
                    "undo" => S::Undo,
                    "language" => S::Language(value.to_string()),
                    "settings" => S::ToggleSettings,
                    "option" => {
                        let (n, on) = value.split_once(',').unwrap_or((value, "1"));
                        let setting = match n {
                            "0" => SpellSetting::Dimensions,
                            "1" => SpellSetting::Attributes,
                            "2" => SpellSetting::Xrefs,
                            "3" => SpellSetting::IgnoreCapitalized,
                            "4" => SpellSetting::IgnoreMixed,
                            "5" => SpellSetting::IgnoreUpper,
                            "6" => SpellSetting::IgnoreNumbers,
                            _ => SpellSetting::IgnorePunctuation,
                        };
                        S::Setting(setting, on != "0")
                    }
                    _ => return Err(failure("invalid_value", spec)),
                };
                if key == "close" {
                    Message::CloseModal
                } else {
                    Message::Spell(message)
                }
            }
            // The Find and Replace window, one step per call: "search=<text>",
            // "replace=<text>", "scope=drawing|space|selection", "select",
            // "list=0|1", "more=0|1", "option=<name>,0|1" (match_case,
            // whole_words, wildcards, xrefs, blocks, ignore_hidden,
            // diacritics, half_full, attributes, dimensions, texts, tables,
            // link_texts, links), "find", "replace_one", "replace_all",
            // "row=<n>[,ctrl|,shift]", "zoom", "select_row", "select_all", "ok", "help",
            // "answer=keep|unlock|skip_locked|all_blocks|this_block|
            // skip_block|this_xref|all_xrefs|skip_xref|cancel", "done", or
            // "ribbon=<text>" (the ribbon's Find text box).
            "find_replace_dialog" => {
                use crate::ui::window::find_replace::{FindAnswer as A, FindMsg as F, FindOpt, FindScope};
                // "ribbon=<text>": the ribbon's Find text box, which opens
                // the window itself.
                if let Some(text) = string(req, "value")?.strip_prefix("ribbon=") {
                    self.ribbon.text_find = text.to_string();
                    return Ok(iced::Task::done(Message::Ribbon(RibbonMsg::TextFindSubmit)));
                }
                if !self.focus_dialog(crate::app::ModalKind::FindReplace) {
                    return Err(failure("no_dialog", "The Find and Replace window is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let on = value != "0";
                let message = match key {
                    "search" => F::Search(value.to_string()),
                    "replace" => F::Replacement(value.to_string()),
                    "scope" => F::Scope(match value {
                        "space" => FindScope::Space,
                        "selection" => FindScope::Selection,
                        _ => FindScope::Drawing,
                    }),
                    "select" => F::SelectObjects,
                    "list" => F::ListResults(on),
                    // The options always show; scripts may still ask for them.
                    "more" => return Ok(iced::Task::none()),
                    "option" => {
                        let (name, state) = value.split_once(',').unwrap_or((value, "1"));
                        let opt = FindOpt::ALL
                            .into_iter()
                            .find(|o| o.key() == name)
                            .ok_or_else(|| failure("invalid_value", spec))?;
                        F::Option(opt, state != "0")
                    }
                    "find" => F::Find,
                    "replace_one" => F::Replace,
                    "replace_all" => F::ReplaceAll,
                    "row" => {
                        let (n, held) = value.split_once(',').unwrap_or((value, ""));
                        let n = n.parse().map_err(|_| failure("invalid_value", spec))?;
                        F::Row(n, Some((held == "ctrl", held == "shift")))
                    }
                    "zoom" => F::ZoomToResult,
                    "select_row" => F::SelectHighlighted,
                    "select_all" => F::SelectAll,
                    "ok" => F::Dismiss,
                    "help" => F::Help,
                    "done" => F::Done,
                    "answer" => F::Answer(match value {
                        "keep" => A::KeepLocked,
                        "unlock" => A::Unlock,
                        "skip_locked" => A::SkipLocked,
                        "all_blocks" => A::AllBlocks,
                        "this_block" => A::ThisBlock,
                        "skip_block" => A::SkipBlock,
                        "this_xref" => A::ThisXref,
                        "all_xrefs" => A::AllXrefs,
                        "skip_xref" => A::SkipXref,
                        _ => A::Cancel,
                    }),
                    _ => return Err(failure("invalid_value", spec)),
                };
                Message::Find(message)
            }
            // The Inspection Dimension window, one field per call:
            // "shape=round|angular|none", "label_on=0|1", "label=<text>",
            // "rate_on=0|1", "rate=<text>", "select", "remove", "ok" or
            // "cancel".
            // The Cell Borders / Cell Contents window, one field per call:
            // "lineweight=<name>", "linetype=<name>", "color=<name>",
            // "double=0|1", "spacing=<n>", "edges=all|outside|inside|none|
            // top|bottom|left|right|inside_h|inside_v", "pick=<n>", "up",
            // "down", "delete", "layout=1|2|4", "content_spacing=<n>"; the
            // Cell Block window: "block=<name>", "align=1..9",
            // "scale=<n>", "autofit=0|1", "rotation=<deg>"; the Cell Data
            // Format window: "kind=0..8", "unit=<n>", "precision=<text>",
            // "symbol=<s>", "append=0|1", "negative=0|1", "separator=0..2",
            // "axis=0..2", "date=<picture>", "conversion=<n>", "prefix=<s>",
            // "suffix=<s>", "decimal=0..2", "thousands=0..3",
            // "zero=4|8|1|2" (toggles); "ok" or "cancel".
            "table_cell_dialog" => {
                use crate::ui::window::table_cell_dialog::{
                    BorderSet as B, TableCellDialogMsg as T,
                };
                if !matches!(
                    self.active_modal,
                    Some(crate::app::ModalKind::TableCellBorders)
                        | Some(crate::app::ModalKind::TableCellContents)
                        | Some(crate::app::ModalKind::TableCellBlock)
                        | Some(crate::app::ModalKind::TableCellFormat)
                ) {
                    return Err(failure("no_dialog", "No table cell window is open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                if key == "cancel" {
                    Message::CloseModal
                } else {
                    Message::TableCellDialog(match key {
                        "lineweight" => T::Lineweight(value.to_string()),
                        "linetype" => T::Linetype(value.to_string()),
                        "color" => T::Color(value.to_string()),
                        "double" => T::Double(value == "1"),
                        "spacing" => T::Spacing(value.to_string()),
                        "edges" => T::Edges(match value {
                            "all" => B::All,
                            "outside" => B::Outside,
                            "inside" => B::Inside,
                            "none" => B::None,
                            "top" => B::Top,
                            "bottom" => B::Bottom,
                            "left" => B::Left,
                            "right" => B::Right,
                            "inside_h" => B::InsideHorizontal,
                            "inside_v" => B::InsideVertical,
                            _ => return Err(bad()),
                        }),
                        "pick" => T::Pick(value.parse().map_err(|_| bad())?),
                        "up" => T::Up,
                        "down" => T::Down,
                        "delete" => T::Delete,
                        "layout" => T::Layout(value.parse().map_err(|_| bad())?),
                        "content_spacing" => T::ContentSpacing(value.to_string()),
                        "block" => T::BlockName(value.to_string()),
                        "align" => T::Align(value.parse().map_err(|_| bad())?),
                        "scale" => T::BlockScale(value.to_string()),
                        "autofit" => T::AutoFit(value == "1"),
                        "rotation" => T::BlockRotation(value.to_string()),
                        "kind" => T::FormatKind(value.parse().map_err(|_| bad())?),
                        "unit" => T::FormatUnit(value.parse().map_err(|_| bad())?),
                        "precision" => T::Precision(value.to_string()),
                        "symbol" => T::Symbol(value.to_string()),
                        "append" => T::Append(value == "1"),
                        "negative" => T::Negative(value == "1"),
                        "separator" => T::Separator(value.parse().map_err(|_| bad())?),
                        "axis" => T::Axis(value.parse().map_err(|_| bad())?),
                        "date" => T::DateFormat(value.to_string()),
                        "conversion" => T::Conversion(value.to_string()),
                        "prefix" => T::Prefix(value.to_string()),
                        "suffix" => T::Suffix(value.to_string()),
                        "decimal" => T::DecimalSeparator(value.parse().map_err(|_| bad())?),
                        "thousands" => T::ThousandsSeparator(value.parse().map_err(|_| bad())?),
                        "zero" => T::Zero(value.parse().map_err(|_| bad())?),
                        "ok" => T::Ok,
                        _ => return Err(bad()),
                    })
                }
            }
            // The invalid table cell data type warning: "ok" converts,
            // "cancel" leaves the cells as they were.
            "table_cell_warning" => {
                if !self.focus_dialog(crate::app::ModalKind::TableCellWarning) {
                    return Err(failure(
                        "no_dialog",
                        "The invalid data type warning is not open",
                    ));
                }
                let spec = string(req, "value")?;
                match spec {
                    "ok" => Message::TableCellDialog(
                        crate::ui::window::table_cell_dialog::TableCellDialogMsg::WarnOk,
                    ),
                    "cancel" | "close" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", spec)),
                }
            }
            // A typed value that is not of the cell's data type: "type"
            // changes the cell's type, "value" edits the value again,
            // "cancel" drops it.
            "table_cell_entry" => {
                if !self.focus_dialog(crate::app::ModalKind::TableCellEntry) {
                    return Err(failure("no_dialog", "The cell value question is not open"));
                }
                use crate::ui::window::table_cell_dialog::TableCellDialogMsg as T;
                let spec = string(req, "value")?;
                match spec {
                    "type" => Message::TableCellDialog(T::EntryType),
                    "value" => Message::TableCellDialog(T::EntryValue),
                    "cancel" | "close" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", spec)),
                }
            }
            "dim_inspect_dialog" => {
                use crate::entities::dim_inspect::Shape;
                use crate::ui::window::dim_inspect_dialog::DimInspectMsg as D;
                if !self.focus_dialog(crate::app::ModalKind::DimInspect) {
                    return Err(failure(
                        "no_dialog",
                        "The Inspection Dimension window is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let flag = || match value {
                    "1" => Ok(true),
                    "0" => Ok(false),
                    _ => Err(failure("invalid_value", spec)),
                };
                if key == "cancel" {
                    Message::CloseModal
                } else {
                    Message::DimInspect(match key {
                        "shape" => D::Shape(match value {
                            "angular" => Shape::Angular,
                            "none" => Shape::None,
                            "round" => Shape::Round,
                            _ => return Err(failure("invalid_value", spec)),
                        }),
                        "label_on" => D::LabelOn(flag()?),
                        "label" => D::Label(value.to_string()),
                        "rate_on" => D::RateOn(flag()?),
                        "rate" => D::Rate(value.to_string()),
                        "select" => D::Select,
                        "remove" => D::Remove,
                        "ok" => D::Ok,
                        _ => {
                            return Err(failure(
                                "invalid_value",
                                "Unknown Inspection Dimension field",
                            ))
                        }
                    })
                }
            }
            // The Multileader Style window, one field per call. Manager:
            // "select=<style>", "filter=all|used", "set_current", "new",
            // "modify", "delete", "delete_yes", "delete_no", "help", "close".
            // New: "name=<text>", "start=<style>", "annotative=0|1",
            // "continue", "create_cancel", "notice_close". Modify:
            // "tab=0|1|2", "value=<field>:<text>" (arrowhead_size, break_gap,
            // max_points, landing_distance, scale_factor, text_height,
            // landing_gap, block_scale, line_color, text_color, block_color),
            // "toggle=<field>" (enable_landing, enable_dogleg, annotative,
            // text_frame, text_always_left, extend_leader),
            // "set=<field>:<code>" (path_type, content_type, text_angle_type,
            // text_attachment_direction, text_*_attachment,
            // block_content_connection, first_seg_angle, second_seg_angle),
            // "handle=<field>:<name|other>" (line_type_handle,
            // arrowhead_handle, text_style_handle, block_content_handle),
            // "lineweight=<1/100 mm|-1|-2|-3>", "constraint=<key>:0|1",
            // "scale_layout=0|1", "color_list=<field>" (line_color,
            // text_color, block_color, line_type, line_weight),
            // "pick=<name>", "pick_ok", "pick_cancel", "pick_load",
            // "load_file", "load_path=<.lin path>", "load_toggle=<linetype>",
            // "load_ok", "load_cancel",
            // "reload=this|all|skip|skip_rest|cancel",
            // "default_text",
            // "text_styles", "ok", "cancel".
            "mleader_style_dialog" => {
                if !self.focus_dialog(crate::app::ModalKind::MLeaderStyle) {
                    return Err(failure(
                        "no_dialog",
                        "The Multileader Style window is not open",
                    ));
                }
                use crate::ui::style::mleaderstyle::MlsMsg as M;
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let (field, arg) = value.split_once(':').unwrap_or((value, ""));
                let known = |names: &[&'static str]| -> Result<&'static str, Value> {
                    names
                        .iter()
                        .find(|name| **name == field)
                        .copied()
                        .ok_or_else(|| failure("invalid_value", "Unknown Multileader Style field"))
                };
                let dlg = Message::MLeaderStyleDlg;
                match key {
                    "select" => dlg(M::Select(value.to_string())),
                    "filter" => dlg(M::ListFilter(value == "used")),
                    "set_current" => dlg(M::SetCurrent),
                    "new" => dlg(M::New),
                    "modify" => dlg(M::Modify),
                    "delete" => dlg(M::Delete),
                    "delete_yes" => dlg(M::DeleteAnswer(true)),
                    "delete_no" => dlg(M::DeleteAnswer(false)),
                    "help" => dlg(M::Help),
                    "close" => Message::CloseModal,
                    "name" => dlg(M::CreateName(value.to_string())),
                    "start" => dlg(M::CreateStart(value.to_string())),
                    "annotative" => dlg(M::CreateAnnotative(value == "1")),
                    "continue" => dlg(M::CreateContinue),
                    "create_cancel" => dlg(M::CreateCancel),
                    "notice_close" => dlg(M::NoticeClose),
                    "tab" => dlg(M::Tab(value.parse().unwrap_or(0))),
                    "value" => Message::MLeader(MLeaderMsg::StyleEdit {
                        field: known(&[
                            "arrowhead_size",
                            "break_gap",
                            "max_points",
                            "landing_distance",
                            "scale_factor",
                            "text_height",
                            "landing_gap",
                            "block_scale",
                            "line_color",
                            "text_color",
                            "block_color",
                        ])?,
                        value: arg.to_string(),
                    }),
                    "toggle" => Message::MLeader(MLeaderMsg::StyleToggle(known(&[
                        "enable_landing",
                        "enable_dogleg",
                        "annotative",
                        "text_frame",
                        "text_always_left",
                        "extend_leader",
                    ])?)),
                    "set" => Message::MLeader(MLeaderMsg::StyleSetEnum {
                        field: known(&[
                            "path_type",
                            "content_type",
                            "text_angle_type",
                            "text_attachment_direction",
                            "text_left_attachment",
                            "text_right_attachment",
                            "text_top_attachment",
                            "text_bottom_attachment",
                            "block_content_connection",
                            "first_seg_angle",
                            "second_seg_angle",
                        ])?,
                        value: arg.to_string(),
                    }),
                    "handle" => Message::MLeader(MLeaderMsg::StyleSetHandle {
                        field: known(&[
                            "line_type_handle",
                            "arrowhead_handle",
                            "text_style_handle",
                            "block_content_handle",
                        ])?,
                        value: if arg == "other" {
                            crate::ui::style::mleaderstyle::OTHER.to_string()
                        } else {
                            arg.to_string()
                        },
                    }),
                    "lineweight" => Message::MLeader(MLeaderMsg::StyleLineWeightChanged(
                        document::types::LineWeight::from_value(value.parse().unwrap_or(-2)),
                    )),
                    "constraint" => dlg(M::Constraint(
                        known(&["max_points", "first_angle", "second_angle"])?,
                        arg == "1",
                    )),
                    "scale_layout" => dlg(M::ScaleToLayout(value == "1")),
                    "color_list" => Message::MLeader(MLeaderMsg::ColorMore(known(&[
                        "line_color",
                        "text_color",
                        "block_color",
                        "line_type",
                        "line_weight",
                    ])?)),
                    "pick" => dlg(M::PickChoice(value.to_string())),
                    "pick_ok" => dlg(M::PickOk),
                    "pick_cancel" => dlg(M::PickCancel),
                    "pick_load" => dlg(M::PickLoad),
                    "load_file" => dlg(M::LoadFile),
                    // The file Load Linetypes' File… would pick, by path.
                    #[cfg(not(target_arch = "wasm32"))]
                    "load_path" => dlg(M::LoadFileChosen(Some(
                        crate::io::PickedLinetypeFile::read(std::path::Path::new(value))
                            .map_err(|error| failure("invalid_value", error.to_string()))?,
                    ))),
                    "load_toggle" => dlg(M::LoadToggle(value.to_string())),
                    "load_ok" => dlg(M::LoadOk),
                    "load_cancel" => dlg(M::LoadCancel),
                    "reload" => {
                        use crate::ui::style::mleaderstyle::Reload;
                        dlg(M::ReloadAnswer(match value {
                            "this" => Reload::This,
                            "all" => Reload::All,
                            "skip" => Reload::Skip,
                            "skip_rest" => Reload::SkipRest,
                            "cancel" => Reload::Cancel,
                            _ => {
                                return Err(failure(
                                    "invalid_value",
                                    "reload is this, all, skip, skip_rest or cancel",
                                ))
                            }
                        }))
                    }
                    "default_text" => dlg(M::DefaultText),
                    "text_styles" => dlg(M::TextStyles),
                    "ok" => dlg(M::Ok),
                    "cancel" => dlg(M::Cancel),
                    _ => return Err(failure("invalid_value", "Unknown Multileader Style field")),
                }
            }
            // The Dimension Style window, one field per call. Manager:
            // "select=<style>", "overrides", "filter=all|used",
            // "hide_xrefs=0|1", "context=<style>", "rename=<style>",
            // "rename_to=<text>", "rename_ok", "set_current", "new",
            // "modify", "override", "compare", "delete=<style>",
            // "delete_yes", "delete_no", "save_overrides", "discard_yes",
            // "discard_no", "help", "close" ("overrides" also names the
            // overrides entry in context/rename/delete). New: "name=<text>",
            // "start=<style>", "annotative=0|1", "use_for=0..6", "continue",
            // "create_cancel", "notice_close". Settings: "tab=0..6",
            // "text=<field>:<value>", "set=<field>:<code>",
            // "toggle=<field>:0|1", "color=<field>:<aci|bylayer|byblock>",
            // "color_more=<field>", "list=<field>",
            // "arrow=<0|1|2>:<name|other>", "linetype=<field>:<name|other>",
            // "lineweight=<field>:<1/100 mm|-1|-2|-3>", "pick=<name>",
            // "pick_ok", "pick_cancel", "pick_load", "load_file",
            // "load_path=<.lin path>", "load_toggle=<linetype>", "load_ok",
            // "load_cancel", "reload=this|all|skip|skip_rest|cancel",
            // "text_styles", "ok", "cancel". Compare:
            // "first=<style>", "second=<style|none>", "copy", "compare_close".
            // The surface list of a Create Points > Surface command:
            // "pick=<surface>", "pick_in_drawing", "ok", "cancel".
            // The Surfaces menu's windows, one "key=value" per call. Create
            // Surface: "type=tin|grid|grid_volume|tin_volume", "name_open",
            // "name=<template>", "insert_counter", "number_style=<k>",
            // "start=", "increment=", "name_ok", "name_cancel",
            // "description=", "style=<name>", "material=<name>",
            // "layer_open", "modifier=none|prefix|suffix",
            // "modifier_value=", "layer_list", "layer_pick=<name>",
            // "layer_new=<name>", "layer_list_ok", "layer_list_cancel",
            // "layer_ok", "layer_cancel", "grid_x=", "grid_y=",
            // "orientation=", "base=<surface>", "comparison=<surface>",
            // "cut=", "fill=", "ok"; from a point cloud also "cloud_add",
            // "area_add", "row=<k>", "row_remove", "distance=<k>:<d>".
            // Select Grading Group: "site=<name>",
            // "group=<name>", "description=", "ok". Create Corridor
            // Surfaces: "pick=<k>:0|1", "select_all=on|off" (or "all="),
            // "filter=all|selected", "search=", "style=<k>:<style>",
            // "material=<k>:<material>", "bulk_style=", "bulk_material=",
            // "ok". Create
            // Cropped Surface:
            // "source=<surface>", "area" (the pick), "target=new|open|existing",
            // "template=", "existing_path=", "open=<drawing>",
            // "new_name=", "new_description=", "style=", "layer=",
            // "layer_open", "layer_source=source|target", "layer_pick=",
            // "layer_new=", "layer_list_ok", "layer_list_cancel", "ok".
            // "cancel" closes any of them. "dem=<path>" runs Create Surface
            // from DEM on the file (no window).
            "surface_dialog" => {
                use crate::app::ModalKind as K;
                use crate::ui::window::surface_dialogs::{Modifier, SurfaceDialogMsg as D, SurfaceKind};
                // Create Surface from DEM with the file given (no window).
                if let Some(path) = string(req, "value")?.strip_prefix("dem=") {
                    return Ok(self.on_surface_dialog(D::DemFile(path.into())));
                }
                // The Grading menu's windows: Create Grading Group ("name=",
                // "name_open", "number_style=", "start=", "increment=",
                // "description=", "auto_surface=on|off", "use_group_name=",
                // "style=", "spacing=", "angle=", "base_surface=on|off",
                // "base=<surface>"), Select Grading Group ("site=",
                // "group=", "create_group"), Select Surface ("surface="),
                // Grading layer ("layer=", "layer_open"), Select a Criteria
                // Set ("set="), the infills' Grading Style ("style=",
                // "style_menu=on|off", "style_new|copy|edit|pick"),
                // Grading Criteria ("name=", "description="),
                // Auto-Balance Volumes ("required="); "ok", "cancel".
                // The Create Gradings pallet: "tool=<CREATE|EDIT|...>" presses a
                // button by its id ("EXPAND" folds the criteria), "tool_fold=<n>"
                // folds group n of its commands; its style lists (0: style, 1: cut, 2:
                // fill): "tool_style_menu=<k>" (empty closes), "tool_style=<k>=<name>",
                // "tool_style_act=<k>=new|copy|edit|pick".
                if let Some(id) = string(req, "value")?.strip_prefix("tool=") {
                    let id = id.to_owned();
                    return Ok(self.grading_button(&id));
                }
                if let Some(k) = string(req, "value")?.strip_prefix("tool_fold=") {
                    let k = k.parse().map_err(|_| failure("invalid_value", k))?;
                    return Ok(self.update(Message::GradingDialog(crate::ui::window::grading_dialogs::GradingDialogMsg::ToolFold(k))));
                }
                if let Some((k, act)) = string(req, "value")?.strip_prefix("tool_style_act=").and_then(|s| s.split_once('=')) {
                    use crate::ui::window::grading_dialogs::StyleAct as A;
                    let act = match act {
                        "new" => A::New,
                        "copy" => A::Copy,
                        "edit" => A::Edit,
                        "pick" => A::Pick,
                        _ => return Err(failure("invalid_value", act)),
                    };
                    let k = k.parse().map_err(|_| failure("invalid_value", k))?;
                    return Ok(self.update(Message::GradingDialog(crate::ui::window::grading_dialogs::GradingDialogMsg::ToolStyleAct(k, act))));
                }
                if let Some(k) = string(req, "value")?.strip_prefix("tool_style_menu=") {
                    return Ok(self.update(Message::GradingDialog(crate::ui::window::grading_dialogs::GradingDialogMsg::ToolStyleMenu(k.parse().ok()))));
                }
                if let Some((k, name)) = string(req, "value")?.strip_prefix("tool_style=").and_then(|s| s.split_once('=')) {
                    let k = k.parse().map_err(|_| failure("invalid_value", k))?;
                    return Ok(self.update(Message::GradingDialog(crate::ui::window::grading_dialogs::GradingDialogMsg::ToolStyle(k, name.into()))));
                }
                if self.active_modal == Some(K::Grading) || self.focus_dialog(K::Grading) {
                    let spec = string(req, "value")?;
                    let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                    let message = self.grading_automation(key, value).ok_or_else(|| failure("invalid_value", spec))?;
                    return Ok(self.update(message));
                }
                let kind = [K::CreateSurface, K::GradingGroupSelect, K::CorridorSurfaces, K::CropSurface]
                    .into_iter()
                    .find(|k| self.active_modal == Some(*k) || self.focus_dialog(*k))
                    .ok_or_else(|| failure("no_dialog", "No Surfaces menu window is open"))?;
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                if key == "cancel" {
                    Message::CloseModal
                } else {
                    Message::SurfaceDialog(match (kind, key) {
                        (K::CreateSurface, "type") => D::Kind(match value {
                            "tin" => SurfaceKind::Tin,
                            "grid" => SurfaceKind::Grid,
                            "grid_volume" => SurfaceKind::GridVolume,
                            "tin_volume" => SurfaceKind::TinVolume,
                            _ => return Err(bad()),
                        }),
                        // Create Surface from Point Cloud's selections.
                        (K::CreateSurface, "cloud_add") => D::CloudAddCloud,
                        (K::CreateSurface, "area_add") => D::CloudAddArea,
                        (K::CreateSurface, "row") => D::CloudRowPick(value.parse().map_err(|_| bad())?),
                        (K::CreateSurface, "row_remove") => D::CloudRemove,
                        (K::CreateSurface, "distance") => {
                            let (k, d) = value.split_once(':').ok_or_else(bad)?;
                            D::CloudDistance(k.parse().map_err(|_| bad())?, d.into())
                        }
                        (K::CreateSurface, "name_open") => D::OpenName,
                        (K::CreateSurface, "name") => D::NameText(value.into()),
                        (K::CreateSurface, "insert_counter") => D::InsertCounter,
                        (K::CreateSurface, "number_style") => D::NumberStyle(value.parse().map_err(|_| bad())?),
                        (K::CreateSurface, "start") => D::NameStart(value.into()),
                        (K::CreateSurface, "increment") => D::NameIncrement(value.into()),
                        (K::CreateSurface, "name_ok") => D::NameOk,
                        (K::CreateSurface, "name_cancel") => D::NameCancel,
                        (K::CreateSurface, "description") => D::Description(value.into()),
                        (K::CreateSurface, "style") => D::Style(value.into()),
                        (K::CreateSurface, "material") => D::Material(value.into()),
                        (K::CreateSurface, "layer_open") => D::OpenLayer,
                        (K::CreateSurface, "modifier") => D::LayerModifier(match value {
                            "none" => Modifier::None,
                            "prefix" => Modifier::Prefix,
                            "suffix" => Modifier::Suffix,
                            _ => return Err(bad()),
                        }),
                        (K::CreateSurface, "modifier_value") => D::LayerValue(value.into()),
                        (K::CreateSurface, "layer_list") => D::OpenLayerList,
                        (K::CreateSurface, "layer_pick") => {
                            let k = self
                                .dialogs.surface_dialogs
                                .create
                                .as_ref()
                                .and_then(|w| w.layer_step.as_ref())
                                .and_then(|s| s.list.as_ref())
                                .and_then(|l| l.layers.iter().position(|x| x.0.eq_ignore_ascii_case(value)));
                            D::LayerPick(k.ok_or_else(bad)?)
                        }
                        (K::CreateSurface, "layer_new") => {
                            let _ = self.on_surface_dialog(D::LayerNewName(value.into()));
                            D::LayerNew
                        }
                        (K::CreateSurface, "layer_list_ok") => D::LayerListOk,
                        (K::CreateSurface, "layer_list_cancel") => D::LayerListCancel,
                        (K::CreateSurface, "layer_ok") => D::LayerOk,
                        (K::CreateSurface, "layer_cancel") => D::LayerCancel,
                        (K::CreateSurface, "grid_x") => D::GridX(value.into()),
                        (K::CreateSurface, "grid_y") => D::GridY(value.into()),
                        (K::CreateSurface, "orientation") => D::Orientation(value.into()),
                        (K::CreateSurface, "base") => D::Base(value.into()),
                        (K::CreateSurface, "comparison") => D::Comparison(value.into()),
                        (K::CreateSurface, "cut") => D::Cut(value.into()),
                        (K::CreateSurface, "fill") => D::Fill(value.into()),
                        (K::CreateSurface, "ok") => D::Ok,
                        (K::GradingGroupSelect, "site") => D::GradingSite(value.into()),
                        (K::GradingGroupSelect, "group") => D::GradingGroup(value.into()),
                        (K::GradingGroupSelect, "description") => D::GradingDescription(value.into()),
                        (K::GradingGroupSelect, "ok") => D::GradingOk,
                        (K::CorridorSurfaces, "pick") => {
                            let (k, on) = value.split_once(':').ok_or_else(bad)?;
                            D::CorridorPick(k.parse().map_err(|_| bad())?, on == "1" || on == "on")
                        }
                        (K::CorridorSurfaces, "all") | (K::CorridorSurfaces, "select_all") => D::CorridorAll(value != "off"),
                        (K::CorridorSurfaces, "filter") => D::CorridorFilter(match value {
                            "all" => false,
                            "selected" => true,
                            _ => return Err(bad()),
                        }),
                        (K::CorridorSurfaces, "search") => D::CorridorSearch(value.into()),
                        (K::CorridorSurfaces, "bulk_style") => D::CorridorBulkStyle(value.into()),
                        (K::CorridorSurfaces, "bulk_material") => D::CorridorBulkMaterial(value.into()),
                        (K::CorridorSurfaces, "style") | (K::CorridorSurfaces, "material") => {
                            let (k, v) = value.split_once(':').ok_or_else(bad)?;
                            let k = k.parse().map_err(|_| bad())?;
                            match key {
                                "style" => D::CorridorStyle(k, v.into()),
                                _ => D::CorridorMaterial(k, v.into()),
                            }
                        }
                        (K::CorridorSurfaces, "ok") => D::CorridorOk,
                        (K::CropSurface, "source") => D::CropSource(value.into()),
                        (K::CropSurface, "area") => D::CropArea,
                        (K::CropSurface, "target") => D::CropTarget(match value {
                            "new" => crate::ui::window::surface_dialogs::CropTarget::NewDrawing,
                            "open" => crate::ui::window::surface_dialogs::CropTarget::OpenDrawing,
                            "existing" => crate::ui::window::surface_dialogs::CropTarget::ExistingDrawing,
                            _ => return Err(bad()),
                        }),
                        (K::CropSurface, "template") => D::CropTemplate(value.into()),
                        (K::CropSurface, "existing_path") => D::CropExistingPath(value.into()),
                        (K::CropSurface, "open") => D::CropOpen(value.into()),
                        (K::CropSurface, "new_name") => D::CropName(value.into()),
                        (K::CropSurface, "new_description") => D::CropDescription(value.into()),
                        (K::CropSurface, "style") => D::CropStyle(value.into()),
                        (K::CropSurface, "layer") => D::CropLayer(value.into()),
                        (K::CropSurface, "layer_open") => D::CropLayerOpen,
                        (K::CropSurface, "layer_source") => D::CropLayerSource(value == "source"),
                        (K::CropSurface, "layer_pick") => {
                            let k = self
                                .dialogs.surface_dialogs
                                .crop
                                .as_ref()
                                .and_then(|c| c.layer_list.as_ref())
                                .and_then(|l| l.layers.iter().position(|x| x.0.eq_ignore_ascii_case(value)));
                            D::LayerPick(k.ok_or_else(bad)?)
                        }
                        (K::CropSurface, "layer_new") => {
                            let _ = self.on_surface_dialog(D::LayerNewName(value.into()));
                            D::LayerNew
                        }
                        (K::CropSurface, "layer_list_ok") => D::LayerListOk,
                        (K::CropSurface, "layer_list_cancel") => D::LayerListCancel,
                        (K::CropSurface, "ok") => D::CropOk,
                        _ => return Err(bad()),
                    })
                }
            }
            // The Parcel menu: Create Parcels ("site=", "new_site",
            // "style=", "parcel_layer=", "segment_layer=", "area_label=",
            // "line_label=", "curve_label=", "auto_labels=on|off",
            // "erase=on|off", "ok"), Create Right Of Way ("offset=",
            // "boundary_radius=", "boundary_method=", "alignment_radius=",
            // "alignment_method=", "ok") and the Create Parcels pallet
            // ("tool=<FIXEDLINE|CURVE3|...>", "expand=<n>" folds bar n open
            // or shut (the groups of tools, then those of parameters),
            // "param=<k>:<value>", "undo", "redo", "pick_site", "pick_style", Site Properties: "site_tab=<k>",
            // "site_name=", "site_description=", "site_flatten=on|off",
            // "site_elevation=", "site_tessellation=", "site_line_layer=",
            // "site_arc_layer=", "site_spiral_layer=", "site_next_auto=",
            // "site_next_manual=", "site_ok", "site_cancel"). "cancel" closes the window.
            // With a Feature Line menu window open: "site=", "new_site",
            // "name=on|off", "style=", "style_on=on|off", "layer=",
            // "layer_choice=named|current|entity", "erase=", "assign=",
            // "weed=", "profile=", "profile_list", "mid_ordinate=", "spiral=", "dynamic=",
            // "template", "template_name=", "template_ok", "assign_mode=0|2",
            // "assign_elevation=", "assign_surface=", "assign_ok",
            // "weed_angle=", "weed_grade=", "weed_length=", "weed_distance=",
            // "weed_ok", "list_pick=<row>", "list_ok", "row=<k>:on|off",
            // "row_site=<k>:<site>", "row_style=<k>:<style>", "all=on|off",
            // "join=", "settings", "settings_ok", "extract", "ok", "cancel";
            // Site Properties over it takes the "site_*" keys.
            "parcel_dialog" => {
                use crate::ui::window::parcel_dialogs::ParcelDialogMsg as D;
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let style_list = |l: &str| {
                    use crate::ui::window::parcel_dialogs::StyleList as L;
                    match l {
                        "parcel" => Some(L::Parcel),
                        "area" => Some(L::Area),
                        "line" => Some(L::Line),
                        "curve" => Some(L::Curve),
                        "marker" => Some(L::Marker),
                        _ => None,
                    }
                };
                // The Feature Line menu's windows take the same action.
                let feature_line = [crate::app::ModalKind::FeatureLineCreate, crate::app::ModalKind::FeatureLineList, crate::app::ModalKind::FeatureLineCorridor]
                    .into_iter()
                    .any(|k| self.focus_dialog(k));
                if feature_line && !(key.starts_with("site_") && key != "site") {
                    use crate::ui::window::feature_line_dialogs::{FeatureLineDialogMsg as F, LayerChoice};
                    let on = value != "off";
                    let at = |v: &str| v.parse::<usize>().map_err(|_| failure("invalid_value", spec));
                    let row = |v: &str| {
                        let (k, rest) = v.split_once(':').unwrap_or((v, ""));
                        at(k).map(|k| (k, rest.to_string()))
                    };
                    let m = match key {
                        "cancel" => return Ok(self.update(Message::CloseModal)),
                        "site" => F::Site(value.into()),
                        "new_site" => F::NewSite,
                        "name" => F::NameOn(on),
                        "style" => F::Style(value.into()),
                        "style_on" => F::StyleOn(on),
                        "layer" => F::LayerName(value.into()),
                        "layer_choice" => F::Layer(match value {
                            "current" => LayerChoice::Current,
                            "entity" => LayerChoice::Entity,
                            _ => LayerChoice::Named,
                        }),
                        "erase" => F::Erase(on),
                        "assign" => F::Assign(on),
                        "weed" => F::Weed(on),
                        "profile" => F::Profile(value.into()),
                        "profile_list" => F::ProfileListOpen,
                        "mid_ordinate" => F::MidOrdinate(value.into()),
                        "spiral" => F::Spiral(value.into()),
                        "dynamic" => F::Dynamic(on),
                        "template" => F::TemplateOpen,
                        "template_name" => F::TemplateName(value.into()),
                        "template_ok" => F::TemplateOk,
                        "assign_mode" => F::AssignMode(at(value)?),
                        "assign_elevation" => F::AssignElevation(value.into()),
                        "assign_surface" => F::AssignSurface(value.into()),
                        "assign_ok" => F::AssignOk,
                        "weed_angle" => F::WeedAngleValue(value.into()),
                        "weed_grade" => F::WeedGradeValue(value.into()),
                        "weed_length" => F::WeedLengthValue(value.into()),
                        "weed_distance" => F::WeedDistanceValue(value.into()),
                        "weed_ok" => F::WeedOk,
                        "list_pick" => F::ListPick(at(value)?),
                        "list_ok" => F::ListOk,
                        "row" => {
                            let (k, v) = row(value)?;
                            F::RowOn(k, v != "off")
                        }
                        "row_site" => {
                            let (k, v) = row(value)?;
                            F::RowSite(k, v)
                        }
                        "row_style" => {
                            let (k, v) = row(value)?;
                            F::RowStyle(k, v)
                        }
                        "all" => F::AllOn(on),
                        "join" => F::Join(on),
                        "settings" => F::SettingsOpen,
                        "settings_ok" => F::SettingsOk,
                        "extract" => F::Extract,
                        "ok" => F::Ok,
                        _ => return Err(failure("invalid_value", spec)),
                    };
                    return Ok(self.update(Message::FeatureLineDialog(m)));
                }
                let palette = matches!(key, "tool" | "expand" | "param" | "undo" | "redo");
                let row = !palette && !self.focus_dialog(crate::app::ModalKind::ParcelCreate) && self.focus_dialog(crate::app::ModalKind::ParcelRow);
                let misc = !palette && !row && self.active_modal != Some(crate::app::ModalKind::ParcelCreate) && self.focus_dialog(crate::app::ModalKind::ParcelMisc);
                if !palette && !row && !misc && !feature_line && self.active_modal != Some(crate::app::ModalKind::ParcelCreate) {
                    return Err(failure("no_dialog", "No Parcel menu window is open"));
                }
                if key == "cancel" {
                    Message::CloseModal
                } else {
                    let on = value != "off";
                    Message::ParcelDialog(match key {
                        "site" => D::Site(value.into()),
                        "new_site" => D::NewSite,
                        "pick_site" => D::PickSite,
                        "pick_style" => D::PickStyle,
                        "site_tab" => D::SiteTab(value.parse().map_err(|_| bad())?),
                        "site_name" => D::SiteName(value.into()),
                        "site_description" => D::SiteDescription(value.into()),
                        "site_flatten" => D::SiteDisplay(if on { crate::t!("Flatten to elevation") } else { crate::t!("Use elevation") }.into_owned()),
                        "site_elevation" => D::SiteElevation(value.into()),
                        "site_tessellation" => D::SiteTessellation(value.into()),
                        "site_line_layer" => D::SiteLineLayer(value.into()),
                        "site_arc_layer" => D::SiteArcLayer(value.into()),
                        "site_spiral_layer" => D::SiteSpiralLayer(value.into()),
                        "site_next_auto" => D::SiteNextAuto(value.into()),
                        "site_next_manual" => D::SiteNextManual(value.into()),
                        "site_ok" => D::SiteOk,
                        "site_apply" => D::SiteApply,
                        "style_tab" => D::StyleTab(value.parse().map_err(|_| bad())?),
                        "style_observe" => D::StyleObserve(value == "on"),
                        "style_fill_distance" => D::StyleFillDistance(value.into()),
                        "style_template" => D::StyleTemplate(value.into()),
                        "style_marker" => D::StyleMarker(value.into()),
                        "style_view" => D::StyleView(value.parse().map_err(|_| bad())?),
                        "detail_tab" => D::DetailTab(value.parse().map_err(|_| bad())?),
                        "marker_page" => {
                            // "<type|custom|circle|square|block|size_type|size|fixed|rotation|orientation|leader_stops>:<value>"
                            // ("fixed:<0-2>:<value>")
                            use crate::ui::window::parcel_dialogs::MarkerEdit as E;
                            let (f, v) = value.split_once(':').ok_or_else(bad)?;
                            let n = |v: &str| v.parse::<u8>().map_err(|_| bad());
                            D::MarkerPage(match f {
                                "type" => E::Type(n(v)?),
                                "custom" => E::Custom(n(v)?),
                                "circle" => E::Circle(v == "on"),
                                "square" => E::Square(v == "on"),
                                "block" => E::Block(v.into()),
                                "size_type" => E::SizeType(usize::from(n(v)?)),
                                "size" => E::Size(v.into()),
                                "fixed" => {
                                    let (k, v) = v.split_once(':').ok_or_else(bad)?;
                                    E::Fixed(usize::from(n(k)?), v.into())
                                }
                                "rotation" => E::Rotation(v.into()),
                                "orientation" => E::Orientation(n(v)?),
                                "leader_stops" => E::LeaderStops(v == "on"),
                                _ => return Err(bad()),
                            })
                        }
                        "style_visible" => {
                            let (k, b) = value.split_once(':').ok_or_else(bad)?;
                            D::StyleVisible(k.parse().map_err(|_| bad())?, b == "on")
                        }
                        "style_hatch_scale" | "style_hatch_angle" | "style_hatch_pattern" => {
                            // "<row>:<value>"
                            let (k, v) = value.split_once(':').ok_or_else(bad)?;
                            let f = match key {
                                "style_hatch_scale" => crate::ui::window::parcel_dialogs::HatchField::Scale,
                                "style_hatch_angle" => crate::ui::window::parcel_dialogs::HatchField::Angle,
                                _ => crate::ui::window::parcel_dialogs::HatchField::Pattern,
                            };
                            D::StyleHatch(k.parse().map_err(|_| bad())?, f, v.into())
                        }
                        "style_row" => {
                            // "<row>:<layer|color|linetype|scale|lineweight>:<value>"
                            let mut p = value.splitn(3, ':');
                            let k = p.next().and_then(|k| k.parse().ok()).ok_or_else(bad)?;
                            let f = match p.next() {
                                Some("layer") => crate::ui::window::parcel_dialogs::StyleField::Layer,
                                Some("color") => crate::ui::window::parcel_dialogs::StyleField::Color,
                                Some("linetype") => crate::ui::window::parcel_dialogs::StyleField::Linetype,
                                Some("scale") => crate::ui::window::parcel_dialogs::StyleField::Scale,
                                Some("lineweight") => crate::ui::window::parcel_dialogs::StyleField::Lineweight,
                                _ => return Err(bad()),
                            };
                            D::StyleRowField(k, f, p.next().unwrap_or("").into())
                        }
                        "layer_pick_open" => D::LayerPickOpen(value.parse().map_err(|_| bad())?),
                        "layer_picked" => D::LayerPicked(value.into()),
                        "layer_pick_cancel" => D::LayerPickCancel,
                        "site_cancel" => D::SiteCancel,
                        "style" => D::Style(value.into()),
                        "style_menu" => D::StyleMenu(style_list(value).ok_or_else(bad)?),
                        "style_action" => {
                            use crate::ui::window::parcel_dialogs::StyleAction as A;
                            let (l, a) = value.split_once(':').ok_or_else(bad)?;
                            let a = match a {
                                "new" => A::New,
                                "copy" => A::Copy,
                                "edit" => A::Edit,
                                "pick" => A::Pick,
                                _ => return Err(bad()),
                            };
                            D::StyleAction(style_list(l).ok_or_else(bad)?, a)
                        }
                        "style_detail" => D::StyleDetail(style_list(value).ok_or_else(bad)?),
                        "style_name" => D::StyleEditName(value.into()),
                        "style_description" => D::StyleEditDescription(value.into()),
                        "style_ok" => D::StyleEditOk,
                        "style_apply" => D::StyleEditApply,
                        "style_cancel" => D::StyleEditCancel,
                        "template_edit" => D::StyleTemplateEdit,
                        "template_text" => D::StyleTemplateText(value.into()),
                        "template_field" => D::StyleTemplateField(value.parse().map_err(|_| bad())?),
                        "template_insert" => D::StyleTemplateInsert,
                        "template_add" => D::StyleTemplateAdd(value.parse().map_err(|_| bad())?),
                        "summary_group" => {
                            // "<group>:on|off" (on opens it)
                            let (g, o) = value.split_once(':').ok_or_else(bad)?;
                            D::StyleSummaryGroup(g.parse().map_err(|_| bad())?, o == "on")
                        }
                        "summary_all" => D::StyleSummaryAll(on),
                        "summary_row" => D::StyleSummaryRow(value.parse().map_err(|_| bad())?),
                        "template_ok" => D::StyleTemplateOk,
                        "template_cancel" => D::StyleTemplateCancel,
                        "detail_style" => D::DetailStyle(value.into()),
                        "detail_close" => D::DetailClose,
                        "detail_cancel" => D::DetailCancel,
                        "renumber_site" => D::RenumberSite(value.into()),
                        "renumber_pick_site" => D::RenumberPickSite,
                        "renumber_start" => D::RenumberStart(value.into()),
                        "renumber_mode" => D::RenumberMode(value == "rename"),
                        "renumber_template" => D::RenumberTemplate(value == "on"),
                        "rename_template" => D::RenameTemplate(value == "on"),
                        "rename_name" => D::RenameName(value.into()),
                        "rename_digits" => D::RenameDigits(value.parse().map_err(|_| bad())?),
                        "rename_start" => D::RenameStart(value.into()),
                        "rename_increment" => D::RenameIncrement(value.into()),
                        "rename_counter" => D::RenameInsertCounter,
                        "rename_field" => D::RenameField(value.parse().map_err(|_| bad())?),
                        "renumber_increment" => D::RenumberIncrement(value.into()),
                        "ok" if misc && self.dialogs.parcel_dialogs.renumber.is_some() => D::RenumberOk,
                        "ok" if misc && self.dialogs.parcel_dialogs.table.is_some() => D::TableOk,
                        "table_layer" => D::TableLayer(value.into()),
                        "table_apply" => D::TableApply(value.parse().map_err(|_| bad())?, true),
                        "table_unapply" => D::TableApply(value.parse().map_err(|_| bad())?, false),
                        "table_pick" => D::TablePick,
                        "table_split" => D::TableSplit(on),
                        "table_rows" => D::TableRows(value.into()),
                        "table_stack" => D::TableStack(value.into()),
                        "table_offset" => D::TableOffset(value.into()),
                        "table_tile" => D::TableAcross(value != "down"),
                        "parcel_layer" => D::ParcelLayer(value.into()),
                        "segment_layer" => D::SegmentLayer(value.into()),
                        "area_label" => D::AreaLabel(value.into()),
                        "line_label" => D::LineLabel(value.into()),
                        "curve_label" => D::CurveLabel(value.into()),
                        "auto_labels" => D::AutoLabels(on),
                        "erase" => D::Erase(on),
                        "ok" if row => D::RowOk,
                        "ok" => D::Ok,
                        "offset" => D::RowOffset(value.into()),
                        "boundary_radius" => D::RowBoundaryRadius(value.into()),
                        "boundary_method" => D::RowBoundaryMethod(value.into()),
                        "alignment_radius" => D::RowAlignmentRadius(value.into()),
                        "alignment_method" => D::RowAlignmentMethod(value.into()),
                        "tool" => {
                            let known = ["CREATE", "FIXEDLINE", "CURVE3", "CURVE2R", "TANGENTS", "SLIDECREATE", "SLIDEEDIT", "SWINGCREATE", "SWINGEDIT", "FREEFORM", "INSERTPI", "DELETEPI", "BREAKPI", "DELETESUB", "UNION", "DISSOLVE", "PICKSUB", "SUBEDITOR"];
                            D::Tool(known.into_iter().find(|k| k.eq_ignore_ascii_case(value)).ok_or_else(bad)?)
                        }
                        "expand" => D::Fold(value.parse().map_err(|_| bad())?),
                        "param" => {
                            let (k, v) = value.split_once(':').ok_or_else(bad)?;
                            D::Parameter(k.parse().map_err(|_| bad())?, v.into())
                        }
                        "undo" => D::Undo,
                        "redo" => D::Redo,
                        _ => return Err(bad()),
                    })
                }
            }
            // The large-surface question: "reduce", "keep", "dont_ask=on|off".
            "surface_detail_dialog" => {
                use crate::ui::window::surface_detail::SurfaceDetailMsg as D;
                if !self.focus_dialog(crate::app::ModalKind::SurfaceDetail) {
                    return Err(failure("no_dialog", "The surface detail question is not open"));
                }
                let spec = string(req, "value")?;
                Message::SurfaceDetail(match spec {
                    "reduce" => D::Reduce,
                    "keep" => D::Keep,
                    "dont_ask=on" => D::DontAsk(true),
                    "dont_ask=off" => D::DontAsk(false),
                    _ => return Err(failure("invalid_value", spec)),
                })
            }
            "surface_list_dialog" => {
                use crate::ui::window::surface_list::SurfaceListMsg as S;
                if !self.focus_dialog(crate::app::ModalKind::SurfaceList) {
                    return Err(failure("no_dialog", "The surface list is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                match key {
                    "pick" => {
                        let names = self.surface_list.as_ref().map(|s| s.names.clone()).unwrap_or_default();
                        match names.iter().position(|n| n.eq_ignore_ascii_case(value)) {
                            Some(k) => Message::SurfaceList(S::Pick(k)),
                            None => return Err(failure("invalid_value", spec)),
                        }
                    }
                    "ok" => Message::SurfaceList(S::Ok),
                    "pick_in_drawing" => Message::SurfaceList(S::FromDrawing),
                    "cancel" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", spec)),
                }
            }
            // The Traverse Editor pallet, one "key=value" per call: "new",
            // "open", "load" (Load from entity), "save", "save_as",
            // "balance", "balance_path=<file>" (its save to a new file),
            // "balance_keep" (its save cancelled), "settings", "help", "close",
            // "open_path=<file>",
            // "save_path=<file>", "cell=<row>:<column>:<text>" (columns
            // side, occupied, angle, distance, radial, radius, delta,
            // length, name, description), "commit", "select=<row>",
            // "side=<row>:<Point|Line|Chord Arc|Radial Arc|Side Shot>",
            // "row=<row>:<insert_before|insert_after|delete|move_up|
            // move_down|renumber|copy|copy_selected>",
            // "draw=both|points|lines", "zoom=extents|row|none",
            // "arcs=on|off", "pick=<row>", "unsaved=save|discard|cancel",
            // "scroll_x=<px>" (the rows and headings scrolled sideways);
            // Traverse Editor Settings: "set=<auto_scale|decimal_dms|
            // overwrite|erase_new|erase_open|erase_load|erase_close>:on|off",
            // "settings_ok", "settings_cancel".
            "traverse_editor" => {
                use crate::modules::civil::traverse::{AngleFormat, Cell, Side};
                use crate::ui::traverse_editor::{DrawMode, RowAction, SettingsMsg as SM, TraverseMsg as T, UnsavedAnswer as U, ZoomMode};
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let on = |v: &str| matches!(v, "on" | "1" | "yes" | "true");
                let row = |v: &str| v.parse::<usize>().map_err(|_| bad());
                match key {
                    "new" => Message::Traverse(T::New),
                    "open" => Message::Traverse(T::Open),
                    "load" => Message::Traverse(T::LoadFromEntity),
                    "save" => Message::Traverse(T::Save),
                    "save_as" => Message::Traverse(T::SaveAs),
                    "balance" => Message::Traverse(T::Balance),
                    "balance_path" => Message::Traverse(T::BalancePath(Some(value.into()))),
                    "balance_keep" => Message::Traverse(T::BalancePath(None)),
                    "settings" => Message::Traverse(T::Settings),
                    "erase" => Message::Traverse(T::Erase),
                    "help" => Message::Traverse(T::Help),
                    "dock" => Message::Traverse(T::Dock(match value {
                        "bottom" => true,
                        "float" => false,
                        _ => return Err(bad()),
                    })),
                    "close" => Message::Dock(crate::ui::dock::DockMsg::Close(crate::ui::dock::PanelId::TraverseEditor)),
                    "open_path" => Message::Traverse(T::OpenPath(value.into())),
                    "save_path" => Message::Traverse(T::SavePath(value.into())),
                    "commit" => Message::Traverse(T::Commit),
                    "scroll_x" => Message::Traverse(T::ScrollGrid(value.parse::<f32>().map_err(|_| bad())?)),
                    "select" => Message::Traverse(T::Select(row(value)?)),
                    // "focus=<row>:<cell>": the row selected and that cell open for editing.
                    "focus" => {
                        let (k, c) = value.split_once(':').ok_or_else(bad)?;
                        let c = match c {
                            "occupied" => Cell::Occupied,
                            "angle" => Cell::Angle,
                            "distance" => Cell::Distance,
                            "radial" => Cell::Radial,
                            "radius" => Cell::Radius,
                            "delta" => Cell::Delta,
                            "length" => Cell::Length,
                            "name" => Cell::Name,
                            "description" => Cell::Description,
                            _ => return Err(bad()),
                        };
                        Message::Traverse(T::Focus(row(k)?, c))
                    }
                    "pick" => Message::Traverse(T::PickPoint(row(value)?)),
                    "cell" => {
                        let mut it = value.splitn(3, ':');
                        let k = row(it.next().unwrap_or(""))?;
                        let c = match it.next().unwrap_or("") {
                            "side" => Cell::Side,
                            "occupied" => Cell::Occupied,
                            "angle" => Cell::Angle,
                            "distance" => Cell::Distance,
                            "radial" => Cell::Radial,
                            "radius" => Cell::Radius,
                            "delta" => Cell::Delta,
                            "length" => Cell::Length,
                            "name" => Cell::Name,
                            "description" => Cell::Description,
                            _ => return Err(bad()),
                        };
                        Message::Traverse(T::Edit(k, c, it.next().unwrap_or("").to_string()))
                    }
                    "side" => {
                        let (k, name) = value.split_once(':').ok_or_else(bad)?;
                        Message::Traverse(T::SetSide(row(k)?, Side::from_name(name).ok_or_else(bad)?))
                    }
                    "row" => {
                        let (k, a) = value.split_once(':').ok_or_else(bad)?;
                        let a = match a {
                            "insert_before" => RowAction::InsertBefore,
                            "insert_after" => RowAction::InsertAfter,
                            "delete" => RowAction::Delete,
                            "move_up" => RowAction::MoveUp,
                            "move_down" => RowAction::MoveDown,
                            "renumber" => RowAction::Renumber,
                            "copy" => RowAction::Copy,
                            "copy_selected" => RowAction::CopySelected,
                            _ => return Err(bad()),
                        };
                        Message::Traverse(T::Row(row(k)?, a))
                    }
                    "draw" => Message::Traverse(T::Draw(match value {
                        "both" => DrawMode::PointsAndLines,
                        "points" => DrawMode::Points,
                        "lines" => DrawMode::Lines,
                        _ => return Err(bad()),
                    })),
                    "zoom" => Message::Traverse(T::Zoom(match value {
                        "extents" => ZoomMode::Extents,
                        "row" => ZoomMode::CurrentRow,
                        "none" => ZoomMode::None,
                        _ => return Err(bad()),
                    })),
                    "arcs" => Message::Traverse(T::Arcs(on(value))),
                    "unsaved" => Message::TraverseUnsaved(match value {
                        "save" => U::Save,
                        "discard" => U::Discard,
                        "cancel" => U::Cancel,
                        _ => return Err(bad()),
                    }),
                    "set" => {
                        let (f, v) = value.split_once(':').ok_or_else(bad)?;
                        let v = on(v);
                        Message::TraverseSettings(match f {
                            "auto_scale" => SM::AutoScale(v),
                            "decimal_dms" => SM::Format(if v { AngleFormat::DecimalDms } else { AngleFormat::Decimal }),
                            "overwrite" => SM::Overwrite(v),
                            "erase_new" => SM::EraseOnNew(v),
                            "erase_open" => SM::EraseOnOpen(v),
                            "erase_load" => SM::EraseOnLoad(v),
                            "erase_close" => SM::EraseOnClose(v),
                            _ => return Err(bad()),
                        })
                    }
                    "settings_ok" => Message::TraverseSettings(SM::Ok),
                    "settings_cancel" => self.to_open_tool(crate::app::ModalKind::TraverseSettings, Message::CloseModal),
                    _ => return Err(bad()),
                }
            }
            // Traverse Adjustment, one "key=value" per call: "source=<file>",
            // "start=|end=|closure=<point>" (typed and left),
            // "pick=start|end|closure", "observed=|closure_direction=<bearing
            // or degrees>" (typed and left), "pick_direction=observed|closure",
            // "angular=on|off",
            // "apply=Compass|Transit|Crandall|Grant Line", "row=<n>",
            // "report=<file>" (current method) or "report_all=<file>",
            // "apply_path=<file>" (Apply Adjustment), "settings", "done";
            // COGO Adjustment Settings: "include=<0-3>:on|off",
            // "default=<0-3>", "color=<0-3>:<r>,<g>,<b>",
            // "angular_color=<r>,<g>,<b>", "curves=chord|pi",
            // "settings_ok", "settings_apply", "settings_cancel".
            "traverse_adjust" => {
                use crate::modules::civil::traverse::{CurveMode, Method};
                use crate::ui::window::traverse_adjust::{AdjustMsg as A, AdjustSettingsMsg as S, PointField as F};
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let rgb = |v: &str| -> Result<[u8; 3], _> {
                    let p: Vec<u8> = v.split(',').filter_map(|c| c.trim().parse().ok()).collect();
                    (p.len() == 3).then(|| [p[0], p[1], p[2]]).ok_or_else(bad)
                };
                let field = |v: &str| match v {
                    "start" => Ok(F::Start),
                    "end" => Ok(F::End),
                    "closure" => Ok(F::Closure),
                    _ => Err(bad()),
                };
                if key.starts_with("settings") || matches!(key, "include" | "default" | "color" | "angular_color" | "curves" | "extend_tangents") {
                    if key == "settings" {
                        Message::TraverseAdjust(A::Settings)
                    } else if key == "settings_cancel" {
                        self.to_open_tool(crate::app::ModalKind::TraverseAdjustSettings, Message::CloseModal)
                    } else {
                        Message::TraverseAdjustSettings(match key {
                            "include" => {
                                let (k, v) = value.split_once(':').ok_or_else(bad)?;
                                S::Include(k.parse().ok().filter(|k: &usize| *k < 4).ok_or_else(bad)?, v == "on")
                            }
                            "default" => S::Default(value.parse().ok().filter(|k: &usize| *k < 4).ok_or_else(bad)?),
                            "color" => {
                                let (k, v) = value.split_once(':').ok_or_else(bad)?;
                                S::Color(k.parse().ok().filter(|k: &usize| *k < 4).ok_or_else(bad)?, rgb(v)?)
                            }
                            "angular_color" => S::AngularColor(rgb(value)?),
                            "curves" => S::Curves(if value == "pi" { CurveMode::AtPi } else { CurveMode::AcrossChord }),
                            "extend_tangents" => S::ExtendTangents(value == "on"),
                            "settings_ok" => S::Ok,
                            "settings_apply" => S::Apply,
                            _ => return Err(bad()),
                        })
                    }
                } else {
                    match key {
                        "source" => Message::TraverseAdjust(A::SourcePath(value.into())),
                        "start" | "end" | "closure" => {
                            let f = field(key)?;
                            let set = match f {
                                F::Start => A::Start(value.to_string()),
                                F::End => A::End(value.to_string()),
                                F::Closure => A::Closure(value.to_string()),
                            };
                            let _ = self.on_traverse_adjust(set);
                            Message::TraverseAdjust(A::Commit(f))
                        }
                        "pick" => Message::TraverseAdjust(A::Pick(field(value)?)),
                        "observed" | "closure_direction" => {
                            let set = if key == "observed" { A::Observed(value.to_string()) } else { A::ClosureDirection(value.to_string()) };
                            let _ = self.on_traverse_adjust(set);
                            Message::TraverseAdjust(A::CommitDirections)
                        }
                        "pick_direction" => Message::TraverseAdjust(A::PickDirection(value == "observed")),
                        "angular" => Message::TraverseAdjust(A::Angular(value == "on")),
                        "apply" => Message::TraverseAdjust(A::Apply(Method::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(value)).ok_or_else(bad)?)),
                        "row" => Message::TraverseAdjust(A::SelectRow(value.parse().map_err(|_| bad())?)),
                        "report" => Message::TraverseAdjust(A::ReportPath(value.into(), false)),
                        "report_all" => Message::TraverseAdjust(A::ReportPath(value.into(), true)),
                        "apply_path" => Message::TraverseAdjust(A::ApplyPath(value.into())),
                        "done" => Message::TraverseAdjust(A::Done),
                        _ => return Err(bad()),
                    }
                }
            }
            // The Create Points pallet: "expand=<n>" folds command group n
            // open or shut, "groups" drops the point group list down or
            // closes it, "close_groups" closes it, "select=<name>" picks a
            // group, "properties" opens the picked group's Point Group
            // Properties, "settings" opens Point Creation Settings, "float"
            // floats the docked
            // pallet and "dock=left|right" docks it again.
            "points_pallet" => {
                use crate::ui::dock::{DockMsg, PanelId};
                use crate::ui::points_menu::PointsMenuMsg as P;
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                match key {
                    "expand" => Message::PointsMenu(P::Expand(value.parse().map_err(|_| bad())?)),
                    "groups" => Message::PointsMenu(P::ToggleGroups),
                    "close_groups" => Message::PointsMenu(P::CloseGroups),
                    "select" => Message::PointsMenu(P::SelectGroup(value.to_string())),
                    "properties" => Message::PointsMenu(P::GroupProperties),
                    "settings" => Message::PointsMenu(P::Settings),
                    "float" => Message::Dock(DockMsg::FloatOut(PanelId::CreatePoints)),
                    "dock" => Message::Dock(DockMsg::DockTo(
                        PanelId::CreatePoints,
                        match value {
                            "left" => crate::app::config::DockSide::Left,
                            "right" => crate::app::config::DockSide::Right,
                            _ => return Err(bad()),
                        },
                    )),
                    _ => return Err(bad()),
                }
            }
            // Point Creation Settings, one "key=value" per call: "open",
            // "fold=<group 0-4>", "layer=<name>" (empty = the current
            // layer), "<field>=<option label>" for local_coordinates,
            // grid_coordinates, geographic_coordinates, prompt_elevations,
            // prompt_names, prompt_descriptions, match_parameters,
            // disable_keys, echo_coordinates, use_sequential,
            // supplied_numbers, force_names, existing_numbers,
            // existing_names, assign_numbers; "<field>=<text>" for
            // default_elevation, default_description,
            // point_group_name_template, point_name_template,
            // next_point_number, point_number_offset, start_point_number;
            // "ok", "cancel".
            "points_settings" => {
                use crate::ui::window::point_settings::{Choice, Entry, PointSettingsMsg as S};
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                if key == "open" {
                    Message::PointsMenu(crate::ui::points_menu::PointsMenuMsg::Settings)
                } else {
                    if self.active_modal != Some(crate::app::ModalKind::PointSettings) && !self.focus_dialog(crate::app::ModalKind::PointSettings) {
                        return Err(failure("not_open", "Point Creation Settings"));
                    }
                    match key {
                        "cancel" => Message::CloseModal,
                        "ok" => Message::PointSettings(S::Ok),
                        "fold" => Message::PointSettings(S::Fold(value.parse::<usize>().ok().filter(|g| *g < 5).ok_or_else(bad)?)),
                        "layer" => Message::PointSettings(S::Layer(value.to_string())),
                        _ => {
                            if let Some(c) = Choice::ALL.into_iter().find(|c| c.key() == key && *c != Choice::Layer) {
                                Message::PointSettings(S::Pick(c, value.to_string()))
                            } else if let Some(e) = Entry::ALL.into_iter().find(|e| e.key() == key) {
                                Message::PointSettings(S::Text(e, value.to_string()))
                            } else {
                                return Err(bad());
                            }
                        }
                    }
                }
            }
            // The windows of the Create Points tools, one "key=value" per
            // call. Point Group Properties: "tab=<information|point_groups|
            // raw_desc_matching|include|exclude|query_builder|overrides|
            // point_list|summary>", "name=", "description=", "point_style=",
            // "label_style=", "locked=0|1", "raw_code=<k>:0|1" (Raw Desc
            // Matching code k), "group=<k>:0|1", "include=<k>:<text>" /
            // "exclude=<k>:<text>" (rule k on with the text; k 0 numbers,
            // 1 elevations, 2 names, 3 raw, 4 full descriptions),
            // "include_off=<k>", "exclude_off=<k>", "include_all=0|1",
            // "pick=include|exclude", "case=0|1", "modify=0|1",
            // "insert_row", "delete_row", "select_row=<k>",
            // "row=<k>:<set operator>:<0-3 open>:<property 0-4>:<operator>:
            // <value>:<0-3 close>", "reset", "override=<k>:0|1",
            // "override_text=<k>:<text>", "list_filter=<text>",
            // "list_sort=<column title>", "list_switch=grid|full|name|raw|styles|
            // columns", "list_pick=<number>", "list_show[=<number>]",
            // "apply", "ok", "cancel".
            // Create COGO Points (corridor): "range=entire|user",
            // "baseline=<name>", "start=", "end=", "group_name=",
            // "code=<k>:0|1", "pick_baseline", "pick_station=start|end",
            // "drag=start|end:<0..1 along the range bar>",
            // "ok". Create Blocks from COGO Points:
            // "spatial=none|display|window", "pick_window", "group=<k>:0|1",
            // "pick_groups", "picker=<k>:0|1", "picker_move=top|up|down|
            // bottom", "picker_apply", "picker_ok", "picker_cancel",
            // "existing=<block>", "new=<name>", "layer=<name>", "ok". The
            // duplicate block question: "skip", "overwrite", "cancel".
            // Duplicate Point Number: "resolution=<label>", "offset=",
            // "sequence=", "apply_all=0|1", "ok", "cancel".
            "points_tool_dialog" => {
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                if self.active_modal == Some(crate::app::ModalKind::PointGroup) || self.focus_dialog(crate::app::ModalKind::PointGroup) {
                    use crate::modules::civil::point_group_query::{Attr, Joint, Op};
                    use crate::ui::window::point_group::{PgTab, PointGroupMsg as G};
                    let pair = || value.split_once(':').and_then(|(k, v)| Some((k.parse::<usize>().ok()?, v.to_string())));
                    let on = |v: &str| v == "1" || v == "on";
                    if key == "cancel" {
                        Message::CloseModal
                    } else {
                    Message::PointGroup(match key {
                        "tab" => G::Tab(PgTab::of(value).ok_or_else(bad)?),
                        "name" => G::Name(value.into()),
                        "description" => G::Description(value.into()),
                        "point_style" => G::PointStyle(value.into()),
                        "label_style" => G::LabelStyle(value.into()),
                        "locked" => G::Locked(on(value)),
                        "raw_code" => pair().map(|(k, v)| G::RawCode(k, on(&v))).ok_or_else(bad)?,
                        "group" => pair().map(|(k, v)| G::Group(k, on(&v))).ok_or_else(bad)?,
                        "include" | "exclude" => pair().map(|(k, v)| G::SetRule(key == "exclude", k, v)).ok_or_else(bad)?,
                        "include_off" | "exclude_off" => G::Rule(key == "exclude_off", value.parse().map_err(|_| bad())?, false),
                        "include_all" => G::IncludeAll(on(value)),
                        "pick" => G::Pick(value == "exclude"),
                        "case" => G::CaseSensitive(on(value)),
                        "modify" => G::ModifyQuery(on(value)),
                        "insert_row" => G::InsertRow,
                        "delete_row" => G::DeleteRow,
                        "select_row" => G::SelectRow(value.parse().map_err(|_| bad())?),
                        "row" => {
                            let p: Vec<&str> = value.splitn(7, ':').collect();
                            if p.len() != 7 {
                                return Err(bad());
                            }
                            let k: usize = p[0].parse().map_err(|_| bad())?;
                            let joint = Joint::ALL.into_iter().find(|j| j.label().eq_ignore_ascii_case(p[1])).ok_or_else(bad)?;
                            let attr = *Attr::ALL.get(p[3].parse::<usize>().map_err(|_| bad())?).ok_or_else(bad)?;
                            let op = Op::ALL.into_iter().find(|o| o.label() == p[4]).ok_or_else(bad)?;
                            let count = |v: &str| v.parse::<u8>().unwrap_or(u8::from(on(v))).min(crate::modules::civil::point_group_query::MAX_PARENS);
                            for m in [G::RowJoint(k, joint), G::RowOpen(k, count(p[2])), G::RowAttr(k, attr), G::RowOp(k, op), G::RowValue(k, p[5].into())] {
                                let _ = self.on_point_group(m);
                            }
                            G::RowClose(k, count(p[6]))
                        }
                        "reset" => G::Reset,
                        "override" => pair().map(|(k, v)| G::Override(k, on(&v))).ok_or_else(bad)?,
                        "override_text" => pair().map(|(k, v)| G::OverrideText(k, v)).ok_or_else(bad)?,
                        "list_filter" => G::ListFilter(value.into()),
                        "list_sort" => G::ListSort(crate::ui::window::point_group::ListCol::of(value).ok_or_else(bad)?),
                        "list_switch" => {
                            use crate::ui::window::point_group::ListSwitch as S;
                            G::ListSwitch(match value {
                                "grid" => S::Grid,
                                "full" => S::Full,
                                "name" => S::Name,
                                "raw" => S::Raw,
                                "styles" => S::Styles,
                                "columns" => S::Columns,
                                _ => return Err(bad()),
                            })
                        }
                        "list_pick" => G::ListPick(value.parse().map_err(|_| bad())?),
                        "list_show" => G::ListShow(value.parse().ok()),
                        "apply" => G::Apply,
                        "ok" => G::Ok,
                        _ => return Err(bad()),
                    })
                    }
                } else if let Some(kind) = [
                    crate::app::ModalKind::CorridorPoints,
                    crate::app::ModalKind::PointBlocks,
                    crate::app::ModalKind::BlockDuplicate,
                    crate::app::ModalKind::DuplicatePoint,
                ]
                .into_iter()
                .find(|k| self.active_modal == Some(*k) || self.focus_dialog(*k))
                {
                    use crate::app::ModalKind as K;
                    use crate::ui::window::point_tools::{PointToolMsg as P, Resolution, Spatial};
                    let pair = || value.split_once(':').and_then(|(k, v)| Some((k.parse::<usize>().ok()?, v == "1" || v == "on")));
                    if key == "cancel" {
                        Message::CloseModal
                    } else {
                        Message::PointTool(match (kind, key) {
                            (K::CorridorPoints, "range") => P::UserRange(value == "user"),
                            (K::CorridorPoints, "baseline") => P::Baseline(value.into()),
                            (K::CorridorPoints, "start") => P::Start(value.into()),
                            (K::CorridorPoints, "end") => P::End(value.into()),
                            (K::CorridorPoints, "group_name") => P::GroupName(value.into()),
                            (K::CorridorPoints, "code") => pair().map(|(k, v)| P::Code(k, v)).ok_or_else(bad)?,
                            (K::CorridorPoints, "pick_baseline") => P::PickBaseline,
                            (K::CorridorPoints, "pick_station") => P::PickStation(value == "end"),
                            // A range bar handle dragged to a fraction along the bar.
                            (K::CorridorPoints, "drag") => {
                                let (which, t) = value.split_once(':').ok_or_else(bad)?;
                                let t: f64 = t.parse().map_err(|_| bad())?;
                                let end = which == "end";
                                let s = self.point_ui.point_tools.corridor.as_ref().and_then(|w| w.drag_handle(end, t));
                                P::RangeDrag(end, s.ok_or_else(|| failure("disabled", "The range bar has no handles unless the range is specified"))?)
                            }
                            (K::CorridorPoints, "ok") => P::CorridorOk,
                            (K::PointBlocks, "spatial") => P::Spatial(match value {
                                "display" => Spatial::CurrentDisplay,
                                "window" => Spatial::Window,
                                _ => Spatial::None,
                            }),
                            (K::PointBlocks, "pick_window") => P::PickWindow,
                            (K::PointBlocks, "group") => pair().map(|(k, v)| P::BlockGroup(k, v)).ok_or_else(bad)?,
                            (K::PointBlocks, "pick_groups") => P::PickGroups,
                            (K::PointBlocks, "picker") => pair().map(|(k, v)| P::PickerRow(k, v)).ok_or_else(bad)?,
                            (K::PointBlocks, "picker_move") => P::PickerMove(match value {
                                "top" => crate::ui::window::point_tools::Move::Top,
                                "up" => crate::ui::window::point_tools::Move::Up,
                                "down" => crate::ui::window::point_tools::Move::Down,
                                "bottom" => crate::ui::window::point_tools::Move::Bottom,
                                _ => return Err(bad()),
                            }),
                            (K::PointBlocks, "picker_apply") => P::PickerApply,
                            (K::PointBlocks, "picker_ok") => P::PickerOk,
                            (K::PointBlocks, "picker_cancel") => P::PickerCancel,
                            (K::PointBlocks, "existing") => {
                                let _ = self.on_point_tool(P::UseExisting(true));
                                P::Existing(value.into())
                            }
                            (K::PointBlocks, "new") => {
                                let _ = self.on_point_tool(P::UseExisting(false));
                                P::NewName(value.into())
                            }
                            (K::PointBlocks, "layer") => P::Layer(value.into()),
                            (K::PointBlocks, "ok") => P::BlocksOk,
                            (K::BlockDuplicate, "skip") => P::BlockSkip,
                            (K::BlockDuplicate, "overwrite") => P::BlockOverwrite,
                            (K::DuplicatePoint, "resolution") => P::Resolution(
                                Resolution::ALL.into_iter().find(|r| r.label().eq_ignore_ascii_case(value)).map(|r| crate::t!(r.label()).into_owned()).ok_or_else(bad)?,
                            ),
                            (K::DuplicatePoint, "offset") => P::Offset(value.into()),
                            (K::DuplicatePoint, "sequence") => P::Sequence(value.into()),
                            (K::DuplicatePoint, "apply_all") => P::ApplyAll(value == "1" || value == "on"),
                            (K::DuplicatePoint, "ok") => P::DuplicateOk,
                            _ => return Err(bad()),
                        })
                    }
                } else {
                    return Err(failure("no_dialog", "No Create Points tool window is open"));
                }
            }
            // The annotation scale question: "pick=<scale>", "dont_ask=0|1",
            // "ok".
            "anno_scale_prompt" => {
                use crate::ui::window::anno_scale_prompt::AnnoScaleMsg as A;
                if !self.focus_dialog(crate::app::ModalKind::AnnotationScalePrompt) {
                    return Err(failure(
                        "no_dialog",
                        "The annotation scale question is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                Message::AnnoScalePrompt(match key {
                    "pick" => A::Pick(value.to_string()),
                    "dont_ask" => A::DontAsk(value == "1"),
                    "ok" => A::Ok,
                    _ => return Err(failure("invalid_value", spec)),
                })
            }
            // A window of the Text Editor tab, one step per call:
            // "first=<n>", "hanging=<n>", "right=<n>", "tab=<kind>:<n>"
            // (left, center, right, decimal), "align=<l|c|r|j|d>",
            // "before=<n>", "after=<n>", "line=<exactly|atleast|multiple>:<n>",
            // "columns=<auto|manual|static|none>", "number=<n>",
            // "height=<n>", "width=<n>", "gutter=<n>", "mask=0|1",
            // "factor=<n>", "background=0|1", "color=<1..7>", "find=<text>",
            // "replace=<text>", "match_case=0|1", "whole=0|1", "wild=0|1",
            // "diacritics=0|1", "half_full=0|1", "notice_ok", "next",
            // "replace_one", "replace_all", "ok", "cancel".
            // Character set "charset=<code>"; style question "style_always=0|1",
            // "style_yes", "style_no"; lists question "lists_always=0|1",
            // "lists_continue"; dictionaries "dict_language=<tag>",
            // "dict_source=<n>|none", "dict_word=<text>", "dict_add",
            // "dict_select=<n>", "dict_delete", "dict_manage=0|1",
            // "dict_file=<path>" (adds a file), "dict_new=<path>",
            // "dict_remove"; spelling "spell_option=<capitalized|mixed|upper|
            // numbers|punctuation>:0|1"; "highlight=<r>,<g>,<b>",
            // "highlight_theme"; stack "stack_upper=<text>",
            // "stack_lower=<text>", "stack_style=h|d|t|dec",
            // "stack_position=top|center|bottom", "stack_size=<n>%",
            // "stack_defaults=save|restore", "autostack_open";
            // AutoStack "auto_enabled=0|1", "auto_diagonal=0|1",
            // "auto_trim=0|1", "auto_back". "import=<path>" puts a .txt or
            // .rtf file in at the caret and "select=<from>,<to>" makes a
            // pointer selection (Match takes it); no window is needed for
            // either.
            "mtext_dialog" => {
                use crate::ui::window::mtext_dialogs::{
                    Align, ColumnKind, LineMode, MTextDialogMsg as D, TabKind,
                };
                use crate::ui::window::mtext_tool_dialogs::{StackPosition, StackStyle};
                let spec = string(req, "value")?;
                if let Some(path) = spec.strip_prefix("import=") {
                    if self.mtext_editor.is_none() {
                        return Err(failure("no_editor", "No multiline text is edited"));
                    }
                    Message::MText(MTextMsg::Import(path.to_string()))
                } else if let Some(range) = spec.strip_prefix("select=") {
                    if self.mtext_editor.is_none() {
                        return Err(failure("no_editor", "No multiline text is edited"));
                    }
                    let (from, to) = range
                        .split_once(',')
                        .and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)))
                        .ok_or_else(|| failure("invalid_value", spec))?;
                    let _ = self.update(Message::MText(MTextMsg::SelStart(from)));
                    let _ = self.update(Message::MText(MTextMsg::SelTo(to)));
                    Message::MText(MTextMsg::SelEnd)
                } else {
                if !self.focus_dialog(crate::app::ModalKind::MTextDialog) {
                    return Err(failure("no_dialog", "No Text Editor window is open"));
                }
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let on = value == "1";
                let invalid = || failure("invalid_value", spec);
                let step = |app: &mut Self, message: D| {
                    let _ = app.update(Message::MTextDialog(message));
                };
                match key {
                    "first" => Message::MTextDialog(D::FirstLine(value.into())),
                    "hanging" => Message::MTextDialog(D::Hanging(value.into())),
                    "right" => Message::MTextDialog(D::Right(value.into())),
                    "tab" => {
                        let (kind, position) = value.split_once(':').ok_or_else(invalid)?;
                        step(
                            self,
                            D::TabKind(match kind {
                                "center" => TabKind::Center,
                                "right" => TabKind::Right,
                                "decimal" => TabKind::Decimal,
                                _ => TabKind::Left,
                            }),
                        );
                        step(self, D::TabPosition(position.into()));
                        Message::MTextDialog(D::TabAdd)
                    }
                    "align" => {
                        step(self, D::AlignOn(true));
                        Message::MTextDialog(D::Align(match value {
                            "c" => Align::Center,
                            "r" => Align::Right,
                            "j" => Align::Justified,
                            "d" => Align::Distributed,
                            _ => Align::Left,
                        }))
                    }
                    "before" | "after" => {
                        step(self, D::SpacingOn(true));
                        Message::MTextDialog(if key == "before" {
                            D::Before(value.into())
                        } else {
                            D::After(value.into())
                        })
                    }
                    "line" => {
                        let (mode, at) = value.split_once(':').ok_or_else(invalid)?;
                        step(self, D::LineOn(true));
                        step(
                            self,
                            D::LineMode(match mode {
                                "exactly" => LineMode::Exactly,
                                "atleast" => LineMode::AtLeast,
                                _ => LineMode::Multiple,
                            }),
                        );
                        Message::MTextDialog(D::LineAt(at.into()))
                    }
                    "columns" => Message::MTextDialog(D::ColumnKind(match value {
                        "auto" => ColumnKind::DynamicAuto,
                        "manual" => ColumnKind::DynamicManual,
                        "static" => ColumnKind::Static,
                        _ => ColumnKind::None,
                    })),
                    "number" => Message::MTextDialog(D::ColumnNumber(value.into())),
                    "height" => Message::MTextDialog(D::ColumnHeight(value.into())),
                    "width" => Message::MTextDialog(D::ColumnWidth(value.into())),
                    "gutter" => Message::MTextDialog(D::ColumnGutter(value.into())),
                    "mask" => Message::MTextDialog(D::MaskOn(on)),
                    "factor" => Message::MTextDialog(D::MaskFactor(value.into())),
                    "background" => Message::MTextDialog(D::MaskBackground(on)),
                    "color" => Message::MTextDialog(D::MaskColor(document::types::Color::Index(
                        value.parse().map_err(|_| invalid())?,
                    ))),
                    "find" => Message::MTextDialog(D::Find(value.into())),
                    "replace" => Message::MTextDialog(D::Replace(value.into())),
                    "match_case" => Message::MTextDialog(D::MatchCase(on)),
                    "whole" => Message::MTextDialog(D::WholeWords(on)),
                    "wild" => Message::MTextDialog(D::Wildcards(on)),
                    "diacritics" => Message::MTextDialog(D::Diacritics(on)),
                    "half_full" => Message::MTextDialog(D::HalfFull(on)),
                    "notice_ok" => Message::MTextDialog(D::DismissNotice),
                    "next" => Message::MTextDialog(D::FindNext),
                    "replace_one" => Message::MTextDialog(D::ReplaceOne),
                    "replace_all" => Message::MTextDialog(D::ReplaceAll),
                    "charset" => Message::MTextDialog(D::Charset(
                        value.parse().map_err(|_| invalid())?,
                    )),
                    "style_always" => Message::MTextDialog(D::StyleAlways(on)),
                    "style_yes" => Message::MTextDialog(D::StyleYes),
                    "style_no" => Message::MTextDialog(D::StyleNo),
                    "lists_always" => Message::MTextDialog(D::ListsAlways(on)),
                    "lists_continue" => Message::MTextDialog(D::ListsContinue),
                    "dict_language" => Message::MTextDialog(D::DictLanguage(value.into())),
                    "dict_source" => Message::MTextDialog(D::DictSource(value.parse().ok())),
                    "dict_word" => Message::MTextDialog(D::DictWord(value.into())),
                    "dict_add" => Message::MTextDialog(D::DictAdd),
                    "dict_select" => Message::MTextDialog(D::DictSelect(
                        value.parse().map_err(|_| invalid())?,
                    )),
                    "dict_delete" => Message::MTextDialog(D::DictDelete),
                    "dict_manage" => Message::MTextDialog(D::DictManage(on)),
                    "dict_file" => Message::MTextDialog(D::DictFilePicked(value.into(), false)),
                    "dict_new" => Message::MTextDialog(D::DictFilePicked(value.into(), true)),
                    "dict_remove" => Message::MTextDialog(D::DictRemoveFile),
                    "dict_manage_select" => Message::MTextDialog(D::DictManageSelect(
                        value.parse().map_err(|_| invalid())?,
                    )),
                    "spell_option" => {
                        use crate::ui::window::spell_dialog::SpellSetting as S;
                        let (name, state) = value.split_once(':').ok_or_else(invalid)?;
                        let setting = match name {
                            "capitalized" => S::IgnoreCapitalized,
                            "mixed" => S::IgnoreMixed,
                            "upper" => S::IgnoreUpper,
                            "numbers" => S::IgnoreNumbers,
                            "punctuation" => S::IgnorePunctuation,
                            _ => return Err(invalid()),
                        };
                        Message::MTextDialog(D::SpellOption(setting, state == "1"))
                    }
                    "highlight" => {
                        let parts: Vec<&str> = value.split(',').collect();
                        let [r, g, b] = parts[..] else {
                            return Err(invalid());
                        };
                        step(self, D::HighlightR(r.into()));
                        step(self, D::HighlightG(g.into()));
                        Message::MTextDialog(D::HighlightB(b.into()))
                    }
                    "highlight_theme" => Message::MTextDialog(D::HighlightTheme),
                    "stack_upper" => Message::MTextDialog(D::StackUpper(value.into())),
                    "stack_lower" => Message::MTextDialog(D::StackLower(value.into())),
                    "stack_style" => Message::MTextDialog(D::StackStyleSet(match value {
                        "d" => StackStyle::Diagonal,
                        "t" => StackStyle::Tolerance,
                        "dec" => StackStyle::Decimal,
                        _ => StackStyle::Horizontal,
                    })),
                    "stack_position" => Message::MTextDialog(D::StackPositionSet(match value {
                        "top" => StackPosition::Top,
                        "bottom" => StackPosition::Bottom,
                        _ => StackPosition::Center,
                    })),
                    "stack_size" => Message::MTextDialog(D::StackSize(value.into())),
                    "stack_defaults" => Message::MTextDialog(D::StackDefaults(value == "save")),
                    "autostack_open" => Message::MTextDialog(D::AutoStackOpen),
                    "auto_enabled" => Message::MTextDialog(D::AutoEnabled(on)),
                    "auto_diagonal" => Message::MTextDialog(D::AutoDiagonal(on)),
                    "auto_trim" => Message::MTextDialog(D::AutoTrim(on)),
                    "auto_back" => Message::MTextDialog(D::AutoBack),
                    "ok" => Message::MTextDialog(D::Ok),
                    "cancel" => Message::CloseModal,
                    _ => return Err(invalid()),
                }
                }
            }
            // The Text Style window, one step per call: "select=<name>",
            // "context=<name>" (right click),
            // "in_use=0|1", "set_current", "new", "name=<text>", "new_ok",
            // "new_cancel", "notice_close", "delete", "delete_yes",
            // "delete_no", "modified_yes", "modified_no", "rename=<old>:<new>",
            // "font=<SHX file or TrueType family>", "big_font=<SHX file>",
            // "toggle=backward|upside_down|vertical|annotative|orientation|
            // use_big_font|usage_open", "height|width|oblique=<text>", "apply" or
            // "close".
            "text_style_dialog" => {
                use crate::ui::font_picker::{FontChoice, FontPickerEvent as F};
                use crate::ui::style::textstyle::CardMsg as C;
                if !self.focus_dialog(crate::app::ModalKind::TextStyle) {
                    return Err(failure("no_dialog", "The Text Style window is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                const TOGGLES: &[&str] = &[
                    "backward",
                    "upside_down",
                    "vertical",
                    "annotative",
                    "orientation",
                    "use_big_font",
                    "usage_open",
                ];
                match key {
                    "select" => Message::TextStyle(TextStyleMsg::DialogSelect(value.to_string())),
                    "context" => Message::TextStyle(TextStyleMsg::Context(value.to_string())),
                    "in_use" => Message::TextStyle(TextStyleMsg::InUseFilter(value == "1")),
                    "set_current" => Message::TextStyle(TextStyleMsg::DialogSetCurrent),
                    "new" => Message::TextStyle(TextStyleMsg::DialogNew),
                    "name" => Message::TextStyleCard(C::NewName(value.to_string())),
                    "new_ok" => Message::TextStyleCard(C::NewOk),
                    "new_cancel" => Message::TextStyleCard(C::NewCancel),
                    "notice_close" => Message::TextStyleCard(C::NoticeClose),
                    "delete" => Message::TextStyle(TextStyleMsg::DialogDelete),
                    "delete_yes" => Message::TextStyleCard(C::DeleteAnswer(true)),
                    "delete_no" => Message::TextStyleCard(C::DeleteAnswer(false)),
                    "modified_yes" => Message::TextStyleCard(C::ModifiedAnswer(true)),
                    "modified_no" => Message::TextStyleCard(C::ModifiedAnswer(false)),
                    "rename" => {
                        let (old, new) = value
                            .split_once(':')
                            .ok_or_else(|| failure("invalid_value", spec))?;
                        let _ = self.update(Message::StyleRename(StyleRenameMsg::Start(
                            crate::app::StyleKind::Text,
                            old.to_string(),
                        )));
                        if self.style_manager.style_rename.is_some() {
                            let _ = self.update(Message::StyleRename(StyleRenameMsg::Edit(new.to_string())));
                            Message::StyleRename(StyleRenameMsg::Commit(crate::app::StyleKind::Text))
                        } else {
                            Message::TextStyle(TextStyleMsg::DialogSelect(old.to_string()))
                        }
                    }
                    "font" => Message::TextStyle(TextStyleMsg::Font(F::Pick(FontChoice::of_name(value)))),
                    "big_font" => Message::TextStyle(TextStyleMsg::BigFont(F::Pick(FontChoice::Stroke(
                        value.to_string(),
                    )))),
                    "toggle" => match TOGGLES.iter().find(|name| **name == value) {
                        Some(name) => Message::TextStyle(TextStyleMsg::Toggle(name)),
                        None => return Err(failure("invalid_value", spec)),
                    },
                    "height" | "width" | "oblique" => Message::TextStyle(TextStyleMsg::Edit {
                        field: match key {
                            "height" => "height",
                            "width" => "width",
                            _ => "oblique",
                        },
                        value: value.to_string(),
                    }),
                    "apply" => Message::TextStyle(TextStyleMsg::Apply),
                    "close" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", spec)),
                }
            }
            "dimstyle_dialog" => {
                if !self.focus_dialog(crate::app::ModalKind::DimStyle) {
                    return Err(failure(
                        "no_dialog",
                        "The Dimension Style window is not open",
                    ));
                }
                use crate::ui::style::dimstyle::{DsMsg as M, OTHER, OVERRIDES};
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let (field, arg) = value.split_once(':').unwrap_or((value, ""));
                // The fields of the settings face, as the window names them.
                const FIELDS: &[&str] = &[
                    "dimdle",
                    "dimdli",
                    "dimexe",
                    "dimexo",
                    "dimfxl",
                    "dimasz",
                    "dimcen",
                    "dimbreak",
                    "dimjogang",
                    "dimjag",
                    "dimtxt",
                    "dimtfac",
                    "dimgap",
                    "dimscale",
                    "dimrnd",
                    "prefix",
                    "suffix",
                    "dimlfac",
                    "dimmzf",
                    "dimmzs",
                    "dimaltf",
                    "dimaltrnd",
                    "alt_prefix",
                    "alt_suffix",
                    "dimaltmzf",
                    "dimaltmzs",
                    "dimtp",
                    "dimtm",
                    "dimtxsty",
                    "center",
                    "dimarcsym",
                    "dimtad",
                    "dimjust",
                    "dimtxtdirection",
                    "text_align",
                    "fit",
                    "dimtmove",
                    "scale_mode",
                    "dimlunit",
                    "dimdec",
                    "dimfrac",
                    "dimdsep",
                    "dimaunit",
                    "dimadec",
                    "dimaltu",
                    "dimaltd",
                    "dimalttd",
                    "alt_place",
                    "tol_method",
                    "dimtdec",
                    "dimtolj",
                    "dimtaln",
                    "dimsd1",
                    "dimsd2",
                    "dimse1",
                    "dimse2",
                    "dimfxlon",
                    "frame",
                    "annotative",
                    "dimsoxd",
                    "dimupt",
                    "dimtofl",
                    "dimalt",
                    "layout_only",
                    "dimazin.lead",
                    "dimazin.trail",
                    "dimzin.lead",
                    "dimzin.trail",
                    "dimzin.feet",
                    "dimzin.inch",
                    "dimaltz.lead",
                    "dimaltz.trail",
                    "dimaltz.feet",
                    "dimaltz.inch",
                    "dimtzin.lead",
                    "dimtzin.trail",
                    "dimtzin.feet",
                    "dimtzin.inch",
                    "dimalttz.lead",
                    "dimalttz.trail",
                    "dimalttz.feet",
                    "dimalttz.inch",
                    "dimclrd",
                    "dimclre",
                    "dimclrt",
                    "fill",
                    "dimltype",
                    "dimltex1",
                    "dimltex2",
                    "dimlwd",
                    "dimlwe",
                ];
                let known = |name: &str| -> Result<&'static str, Value> {
                    FIELDS
                        .iter()
                        .find(|known| **known == name)
                        .copied()
                        .ok_or_else(|| failure("invalid_value", "Unknown Dimension Style field"))
                };
                let other = |name: &str| {
                    if name == "other" {
                        OTHER.to_string()
                    } else {
                        name.to_string()
                    }
                };
                let dlg = Message::DimStyleDlg;
                let entry = |name: &str| {
                    if name == "overrides" {
                        OVERRIDES.to_string()
                    } else {
                        name.to_string()
                    }
                };
                match key {
                    "select" => dlg(M::Select(value.to_string())),
                    "overrides" => dlg(M::SelectOverrides),
                    "filter" => dlg(M::ListFilter(value == "used")),
                    "hide_xrefs" => dlg(M::HideXrefs(value == "1")),
                    "context" => dlg(M::Context(Some(entry(value)))),
                    "rename" => dlg(M::RenameStart(entry(value))),
                    "rename_to" => dlg(M::RenameInput(value.to_string())),
                    "rename_ok" => dlg(M::RenameCommit),
                    "set_current" => dlg(M::SetCurrent),
                    "new" => dlg(M::New),
                    "modify" => dlg(M::Modify),
                    "override" => dlg(M::Override),
                    "compare" => dlg(M::Compare),
                    "delete" => dlg(M::Delete(entry(value))),
                    "delete_yes" => dlg(M::DeleteAnswer(true)),
                    "delete_no" => dlg(M::DeleteAnswer(false)),
                    "save_overrides" => dlg(M::SaveOverrides),
                    "reload" => {
                        use crate::ui::style::mleaderstyle::Reload;
                        dlg(M::ReloadAnswer(match value {
                            "this" => Reload::This,
                            "all" => Reload::All,
                            "skip" => Reload::Skip,
                            "skip_rest" => Reload::SkipRest,
                            "cancel" => Reload::Cancel,
                            _ => {
                                return Err(failure(
                                    "invalid_value",
                                    "reload is this, all, skip, skip_rest or cancel",
                                ))
                            }
                        }))
                    }
                    "discard_yes" => dlg(M::DiscardAnswer(true)),
                    "discard_no" => dlg(M::DiscardAnswer(false)),
                    "help" => dlg(M::Help),
                    "close" => Message::CloseModal,
                    "name" => dlg(M::CreateName(value.to_string())),
                    "start" => dlg(M::CreateStart(value.to_string())),
                    "annotative" => dlg(M::CreateAnnotative(value == "1")),
                    "use_for" => dlg(M::CreateUse(value.parse().unwrap_or(0))),
                    "continue" => dlg(M::CreateContinue),
                    "create_cancel" => dlg(M::CreateCancel),
                    "notice_close" => dlg(M::NoticeClose),
                    "tab" => dlg(M::Tab(value.parse().unwrap_or(0))),
                    "text" => dlg(M::Text(known(field)?, arg.to_string())),
                    "set" => dlg(M::Set(known(field)?, arg.to_string())),
                    "toggle" => dlg(M::Toggle(known(field)?, arg == "1")),
                    "color" => dlg(M::Color(
                        known(field)?,
                        match arg.to_ascii_lowercase().as_str() {
                            "bylayer" => document::types::Color::ByLayer,
                            "byblock" => document::types::Color::ByBlock,
                            index => document::types::Color::from_index(index.parse().unwrap_or(7)),
                        },
                    )),
                    "color_more" => dlg(M::ColorMore(known(value)?)),
                    "list" => dlg(M::OpenList(known(value)?)),
                    "arrow" => dlg(M::Arrow(field.parse().unwrap_or(0), other(arg))),
                    "linetype" => dlg(M::Linetype(known(field)?, other(arg))),
                    "lineweight" => dlg(M::Lineweight(
                        known(field)?,
                        document::types::LineWeight::from_value(arg.parse().unwrap_or(-2)),
                    )),
                    "pick" => dlg(M::PickChoice(value.to_string())),
                    "pick_ok" => dlg(M::PickOk),
                    "pick_cancel" => dlg(M::PickCancel),
                    "pick_load" => dlg(M::PickLoad),
                    "load_file" => dlg(M::LoadFile),
                    #[cfg(not(target_arch = "wasm32"))]
                    "load_path" => dlg(M::LoadFileChosen(Some(
                        crate::io::PickedLinetypeFile::read(std::path::Path::new(value))
                            .map_err(|error| failure("invalid_value", error.to_string()))?,
                    ))),
                    "load_toggle" => dlg(M::LoadToggle(value.to_string())),
                    "load_ok" => dlg(M::LoadOk),
                    "load_cancel" => dlg(M::LoadCancel),
                    "text_styles" => dlg(M::TextStyles),
                    "ok" => dlg(M::Ok),
                    "cancel" => dlg(M::Cancel),
                    "first" => dlg(M::CompareFirst(value.to_string())),
                    "second" => dlg(M::CompareSecond(if value == "none" {
                        crate::tr!("dim-style", "none-style")
                    } else {
                        value.to_string()
                    })),
                    "copy" => dlg(M::CompareCopy),
                    "compare_close" => dlg(M::CompareClose),
                    _ => return Err(failure("invalid_value", "Unknown Dimension Style field")),
                }
            }
            // The Annotation Object Scale window, one field per call:
            // "select=<scale>", "ctrl=<scale>" (adds or drops it),
            // "shift=<scale>" (the run from the last clicked one),
            // "common=0|1", "add", "delete", "ok" or "cancel".
            "object_scale_dialog" => {
                if !self.focus_dialog(crate::app::ModalKind::AnnoObjectScale) {
                    return Err(failure(
                        "no_dialog",
                        "The Annotation Object Scale window is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                self.keys.ctrl_down = key == "ctrl";
                self.keys.shift_down = key == "shift";
                match key {
                    "select" | "ctrl" | "shift" => {
                        Message::AnnoObject(AnnoObjectMsg::ScaleSelect(value.to_string()))
                    }
                    "common" => Message::AnnoObject(AnnoObjectMsg::ScaleCommon(value == "1")),
                    "add" => Message::AnnoObject(AnnoObjectMsg::ScaleAdd),
                    "delete" => Message::AnnoObject(AnnoObjectMsg::ScaleDelete),
                    "ok" => Message::AnnoObject(AnnoObjectMsg::ScaleOk),
                    "cancel" => Message::CloseModal,
                    _ => {
                        return Err(failure(
                            "invalid_value",
                            "Unknown Annotation Object Scale field",
                        ))
                    }
                }
            }
            // The scale list window, one field per call: "select=<scale>",
            // "ctrl=<scale>", "shift=<scale>", "add", "edit", "name=<text>",
            // "paper=<n>", "drawing=<n>", "apply", "back" (closes the card),
            // "delete", "delete_yes", "delete_no", "up", "down",
            // "reset=metric|imperial|both|cancel", "ok" or "cancel".
            "scale_list_dialog" => {
                if !self.focus_dialog(crate::app::ModalKind::ScaleManager) {
                    return Err(failure("no_dialog", "The scale list window is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                self.keys.ctrl_down = key == "ctrl";
                self.keys.shift_down = key == "shift";
                match key {
                    "select" | "ctrl" | "shift" => Message::ScaleManager(ScaleManagerMsg::Select(value.to_string())),
                    "add" => Message::ScaleManager(ScaleManagerMsg::New),
                    "edit" => Message::ScaleManager(ScaleManagerMsg::Edit),
                    "name" => Message::ScaleRename(ScaleRenameMsg::Edit(value.to_string())),
                    "paper" => Message::ScaleManager(ScaleManagerMsg::PaperBuf(value.to_string())),
                    "drawing" => Message::ScaleManager(ScaleManagerMsg::DrawingBuf(value.to_string())),
                    "apply" => Message::ScaleRename(ScaleRenameMsg::Commit),
                    "back" => Message::ScaleManager(ScaleManagerMsg::EditCancel),
                    "delete" => Message::ScaleManager(ScaleManagerMsg::Delete),
                    "delete_yes" => Message::ScaleManager(ScaleManagerMsg::DeleteChoice(true)),
                    "delete_no" => Message::ScaleManager(ScaleManagerMsg::DeleteChoice(false)),
                    "up" => Message::ScaleManager(ScaleManagerMsg::Move(-1)),
                    "down" => Message::ScaleManager(ScaleManagerMsg::Move(1)),
                    "reset" => match value {
                        "" => Message::ScaleManager(ScaleManagerMsg::Reset),
                        "metric" => Message::ScaleManager(ScaleManagerMsg::ResetChoice(0)),
                        "imperial" => Message::ScaleManager(ScaleManagerMsg::ResetChoice(1)),
                        "both" => Message::ScaleManager(ScaleManagerMsg::ResetChoice(2)),
                        "cancel" => Message::ScaleManager(ScaleManagerMsg::ResetChoice(3)),
                        _ => return Err(failure("invalid_value", spec)),
                    },
                    "ok" => Message::ScaleManager(ScaleManagerMsg::Ok),
                    "cancel" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", "Unknown scale list field")),
                }
            }
            // The Insert / Edit Hyperlink window, one field per call:
            // "address=<file, web address or file#location>", "text=<text>",
            // "target=file|view", "view=<name>", "relative=0|1", "dwf=0|1",
            // "browse", "ok", "remove" or "cancel".
            "hyperlink_dialog" => {
                use crate::ui::window::hyperlink_dialog::HyperlinkMsg as H;
                if !self.focus_dialog(crate::app::ModalKind::Hyperlink) {
                    return Err(failure("no_dialog", "The Hyperlink window is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let flag = || match value {
                    "1" => Ok(true),
                    "0" => Ok(false),
                    _ => Err(failure("invalid_value", spec)),
                };
                match key {
                    "address" => Message::HyperlinkDialog(HyperlinkMsg::UrlChanged(value.to_string())),
                    "text" => Message::HyperlinkDialog(HyperlinkMsg::DescriptionChanged(value.to_string())),
                    "target" => Message::HyperlinkDialog(H::ViewTarget(value == "view")),
                    "view" => Message::HyperlinkDialog(H::View(value.to_string())),
                    "relative" => Message::HyperlinkDialog(H::Relative(flag()?)),
                    "dwf" => Message::HyperlinkDialog(H::Dwf(flag()?)),
                    "browse" => Message::HyperlinkDialog(H::Browse),
                    "ok" => Message::HyperlinkDialog(HyperlinkMsg::Apply),
                    "remove" => Message::HyperlinkDialog(HyperlinkMsg::Remove),
                    "cancel" => Message::HyperlinkDialog(HyperlinkMsg::Cancel),
                    _ => return Err(failure("invalid_value", "Unknown Hyperlink window field")),
                }
            }
            // The Edit Reference dialog, one field per call: "level=<n>" (0 =
            // the picked reference), "nested=0|1" (pick the working set in the
            // drawing), "attributes=0|1", "lock=0|1", "unique=0|1", "ok" or
            // "cancel".
            "refedit_dialog" => {
                use crate::ui::window::refedit_dialog::RefEditDialogMsg as R;
                if !self.focus_dialog(crate::app::ModalKind::RefEdit) {
                    return Err(failure(
                        "no_dialog",
                        "The Reference Edit dialog is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let flag = || match value {
                    "1" => Ok(true),
                    "0" => Ok(false),
                    _ => Err(failure("invalid_value", spec)),
                };
                if key == "cancel" {
                    Message::CloseModal
                } else {
                    Message::RefEditDialog(match key {
                        "ok" => R::Ok,
                        "level" => {
                            R::Level(value.parse().map_err(|_| failure("invalid_value", spec))?)
                        }
                        "nested" => R::Nested(flag()?),
                        "attributes" => R::Attributes(flag()?),
                        "lock" => R::Lock(flag()?),
                        "unique" => R::Unique(flag()?),
                        _ => return Err(failure("invalid_value", "Unknown Reference Edit field")),
                    })
                }
            }
            // Ribbon key tips: `show`, `alt` (a lone Alt), `type:<codes>`, `enter`,
            // `esc` or `hide`. Read them back with the `keytips` read operation.
            "keytips" => {
                use crate::ui::ribbon::KeyTipInput as K;
                let value = string(req, "value")?;
                let inputs: Vec<K> = match value {
                    "show" => vec![K::Open { refocus: false }],
                    "alt" => vec![K::AltTap],
                    "esc" => vec![K::Escape],
                    "hide" => vec![K::Hide],
                    "enter" => vec![K::Enter],
                    _ => match value.strip_prefix("type:") {
                        Some(codes) if !codes.is_empty() => codes
                            .chars()
                            .map(|ch| K::Char(ch.to_uppercase().collect()))
                            .collect(),
                        _ => {
                            return Err(failure(
                                "invalid_value",
                                "Use show, alt, type:<codes>, enter, esc or hide",
                            ))
                        }
                    },
                };
                let tasks: Vec<_> = inputs
                    .into_iter()
                    .map(|input| self.on_keytip(input))
                    .collect();
                return Ok(Task::batch(tasks));
            }
            // The -VIEW Background dialog, one field per call: "type=gradient",
            // "color|top|middle|bottom=r,g,b", "three=1", "rotation=30",
            // "image=<path>", "position=center|stretch|tile", "aspect=1", "offset=x,y" (pixels), "scale=x,y",
            // "step=offset_x|offset_y|scale_x|scale_y,+1|-1", "reset",
            // "apply" or "cancel".
            "view_background" => {
                use crate::ui::window::pdf_dialogs::{BgKind, BgPosition, PdfDialogMsg as P};
                if !self.focus_dialog(crate::app::ModalKind::ViewBackground) {
                    return Err(failure("no_dialog", "The Background dialog is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let rgb = || -> Result<[u8; 3], Value> {
                    let parts: Vec<u8> = value
                        .split(',')
                        .map(|part| part.trim().parse::<u8>())
                        .collect::<Result<_, _>>()
                        .map_err(|_| bad())?;
                    <[u8; 3]>::try_from(parts).map_err(|_| bad())
                };
                match key {
                    "cancel" => Message::CloseModal,
                    "apply" => Message::PdfDialog(P::BgApply),
                    "type" => Message::PdfDialog(P::BgKind(match value {
                        "none" => BgKind::None,
                        "solid" => BgKind::Solid,
                        "gradient" => BgKind::Gradient,
                        "image" => BgKind::Image,
                        _ => return Err(bad()),
                    })),
                    "color" => Message::PdfDialog(P::BgColor(0, rgb()?)),
                    "top" => Message::PdfDialog(P::BgColor(1, rgb()?)),
                    "middle" => Message::PdfDialog(P::BgColor(2, rgb()?)),
                    "bottom" => Message::PdfDialog(P::BgColor(3, rgb()?)),
                    "three" => Message::PdfDialog(P::BgThree(value == "1")),
                    "rotation" => Message::PdfDialog(P::BgRotation(value.to_string())),
                    "image" => Message::PdfDialog(P::BgImage(value.to_string())),
                    "position" => Message::PdfDialog(P::BgPosition(match value {
                        "center" => BgPosition::Center,
                        "stretch" => BgPosition::Stretch,
                        "tile" => BgPosition::Tile,
                        _ => return Err(bad()),
                    })),
                    "aspect" => Message::PdfDialog(P::BgAspect(value == "1")),
                    "offset" | "scale" => {
                        let pair: Vec<String> = value
                            .split(',')
                            .map(|part| part.trim().to_string())
                            .collect();
                        let pair = <[String; 2]>::try_from(pair).map_err(|_| bad())?;
                        if pair
                            .iter()
                            .any(|v| v.parse::<f64>().map_or(true, |v| !v.is_finite()))
                        {
                            return Err(bad());
                        }
                        if key == "offset" {
                            Message::PdfDialog(P::BgOffset(pair))
                        } else {
                            Message::PdfDialog(P::BgScale(pair))
                        }
                    }
                    "step" => {
                        // step=offset_x|offset_y|scale_x|scale_y,+1|-1
                        let (field, dir) = value.split_once(',').ok_or_else(bad)?;
                        let field = match field {
                            "offset_x" => 0,
                            "offset_y" => 1,
                            "scale_x" => 2,
                            "scale_y" => 3,
                            _ => return Err(bad()),
                        };
                        let dir: i8 = dir.trim().parse().map_err(|_| bad())?;
                        Message::PdfDialog(P::BgStep(field, dir))
                    }
                    "reset" => Message::PdfDialog(P::BgReset),
                    _ => return Err(bad()),
                }
            }
            // The file the next PDF import picker returns, without showing
            // it (value: the path).
            "pdf_import_pick" => {
                crate::sys::set_pdf_import_pick(string(req, "value")?.into());
                return Ok(Task::none());
            }
            // The Import PDF window, one field per call: "page=<n>" (1-based),
            // "on_screen=0|1" (insertion point asked after OK), "scale=<value>",
            // "rotation=0|90|180|270", "ok" or "cancel".
            "pdf_import_dialog" => {
                use crate::ui::window::pdf_dialogs::{PdfDialogMsg as P, RotationChoice};
                if !self.focus_dialog(crate::app::ModalKind::PdfImportFile) {
                    return Err(failure("no_dialog", "The Import PDF window is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                if key == "cancel" {
                    return Ok(self.update(Message::CloseModal));
                }
                Message::PdfDialog(match key {
                    "ok" => P::ImportOk,
                    "page" => P::ImportPageText(value.to_string()),
                    "on_screen" => P::ImportInsertOnScreen(value == "1"),
                    "scale" => P::ImportScale(value.to_string()),
                    "rotation" => P::ImportRotation(
                        RotationChoice::ALL
                            .into_iter()
                            .find(|r| value.trim().parse() == Ok(r.0))
                            .ok_or_else(bad)?,
                    ),
                    _ => return Err(bad()),
                })
            }
            // The Import File window, one field per call: "path=<file>",
            // "format=<index or name>", "search=<text>", "filter=all|supported",
            // "recent=<n>", "ok" or "cancel".
            "import_file_dialog" => {
                use crate::ui::window::import_dialogs::{ImportDialogMsg as I, FORMATS};
                if !self.focus_dialog(crate::app::ModalKind::ImportFile) {
                    return Err(failure("no_dialog", "The Import File window is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                if key == "cancel" {
                    return Ok(self.update(Message::CloseModal));
                }
                Message::ImportDialog(match key {
                    "ok" => I::ImportOk,
                    "path" => I::Path(value.to_string()),
                    "search" => I::Search(value.to_string()),
                    "filter" => I::OnlySupported(match value {
                        "all" => false,
                        "supported" => true,
                        _ => return Err(bad()),
                    }),
                    "recent" => I::Recent(value.trim().parse().map_err(|_| bad())?),
                    "format" => I::Format(match value.trim().parse::<usize>() {
                        Ok(k) if k < FORMATS.len() => k,
                        _ => FORMATS
                            .iter()
                            .position(|f| f.name.eq_ignore_ascii_case(value.trim()))
                            .ok_or_else(bad)?,
                    }),
                    _ => return Err(bad()),
                })
            }
            // The 3D Studio Import window, one field per call: "check=<name>"
            // and "uncheck=<name>" (the object's name, or "Global Settings"),
            // "all", "clear", "filter=all|mesh|light|camera|general",
            // "search=<text>", "layers=object|material|color|single",
            // "multi=ask|split|first|none", "path=<file>" (as Change… picks
            // it), "ok" or "cancel".
            "tds_import_dialog" => {
                use crate::ui::window::import_dialogs::ImportDialogMsg as I;
                if !self.focus_dialog(crate::app::ModalKind::TdsImport) {
                    return Err(failure(
                        "no_dialog",
                        "The 3D Studio Import window is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                if key == "cancel" {
                    return Ok(self.update(Message::CloseModal));
                }
                let pick =
                    |options: &[&str]| options.iter().position(|o| *o == value).ok_or_else(bad);
                Message::ImportDialog(match key {
                    "ok" => I::TdsOk,
                    "all" => I::TdsAll,
                    "clear" => I::TdsClear,
                    "check" | "uncheck" => {
                        let k = self
                            .dialogs.import_dialogs
                            .tds
                            .as_ref()
                            .and_then(|s| {
                                s.objects
                                    .iter()
                                    .position(|(name, _, _)| name.eq_ignore_ascii_case(value))
                            })
                            .ok_or_else(bad)?;
                        I::TdsCheck(k, key == "check")
                    }
                    "filter" => I::TdsFilter(pick(&["all", "mesh", "light", "camera", "general"])?),
                    "search" => I::TdsSearch(value.to_string()),
                    "layers" => I::TdsLayers(pick(&["object", "material", "color", "single"])?),
                    "multi" => I::TdsMulti(pick(&["ask", "split", "first", "none"])?),
                    "path" => I::TdsPicked(Some(value.to_string())),
                    _ => return Err(bad()),
                })
            }
            // The multiple-material mesh window of a 3D Studio import, one
            // field per call: "split", "first", "select",
            // "material=<name>" ("material=" for no material; selects the
            // choice too), "remember=on|off", "apply" or "cancel".
            "tds_material_dialog" => {
                use crate::ui::window::import_dialogs::ImportDialogMsg as I;
                if !self.focus_dialog(crate::app::ModalKind::TdsMaterial) {
                    return Err(failure(
                        "no_dialog",
                        "The multiple-material window is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                Message::ImportDialog(match key {
                    "split" => I::TdsMatChoice(0),
                    "first" => I::TdsMatChoice(1),
                    "select" => I::TdsMatChoice(2),
                    "material" => {
                        let k = if value.is_empty() {
                            0
                        } else {
                            self.dialogs.import_dialogs
                                .tds_material
                                .as_ref()
                                .and_then(|s| s.queue.first())
                                .and_then(|(_, m)| {
                                    m.iter()
                                        .position(|(name, _)| name.eq_ignore_ascii_case(value))
                                })
                                .map(|k| k + 1)
                                .ok_or_else(bad)?
                        };
                        I::TdsMatPick(k)
                    }
                    "remember" => I::TdsMatRemember(match value {
                        "on" | "1" | "true" => true,
                        "off" | "0" | "false" => false,
                        _ => return Err(bad()),
                    }),
                    "apply" | "ok" => I::TdsMatApply,
                    "cancel" => return Ok(self.update(Message::CloseModal)),
                    _ => return Err(bad()),
                })
            }
            // The Data Extraction wizard, one step per call: "next", "back",
            // "finish", "settings=<file.dxex>", "begin=new|template|edit",
            // "source=drawings|selection", "object=<name>:on|off",
            // "property=<key>:on|off", "category=<name>:on|off",
            // "combine|count|name=on|off", "table=on|off", "file=on|off",
            // "path=<file>", "style=<table style>", "title=<text>",
            // "headers=on|off".
            "data_extraction" => {
                use crate::ui::window::annotation_data::{
                    DataExtractionField as F, ExtractionBegin, ExtractionSource,
                };
                if !self.focus_dialog(crate::app::ModalKind::DataExtraction) {
                    return Err(failure(
                        "no_dialog",
                        "The Data Extraction wizard is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let on = |v: &str| match v {
                    "on" | "1" | "true" => Ok(true),
                    "off" | "0" | "false" => Ok(false),
                    _ => Err(bad()),
                };
                let named = value.rsplit_once(':');
                match key {
                    "next" => Message::DataExtraction(DataExtractionMsg::Next),
                    "back" => Message::DataExtraction(DataExtractionMsg::Back),
                    "finish" => Message::DataExtraction(DataExtractionMsg::Finish),
                    "settings" => Message::DataExtraction(DataExtractionMsg::Field(F::SettingsPath(value.to_string()))),
                    "begin" => Message::DataExtraction(DataExtractionMsg::Field(F::Begin(match value {
                        "new" => ExtractionBegin::New,
                        "template" => ExtractionBegin::Template,
                        "edit" => ExtractionBegin::Edit,
                        _ => return Err(bad()),
                    }))),
                    "source" => Message::DataExtraction(DataExtractionMsg::Field(F::Source(match value {
                        "drawings" => ExtractionSource::DrawingsAndFolders,
                        "selection" => ExtractionSource::CurrentSelection,
                        _ => return Err(bad()),
                    }))),
                    "object" => {
                        let (name, state) = named.ok_or_else(bad)?;
                        let index = self
                            .data_links.data_extraction
                            .objects
                            .iter()
                            .position(|item| item.name.eq_ignore_ascii_case(name))
                            .ok_or_else(bad)?;
                        Message::DataExtraction(DataExtractionMsg::Field(F::Object(index, on(state)?)))
                    }
                    "property" => {
                        let (name, state) = named.ok_or_else(bad)?;
                        let index = self
                            .data_links.data_extraction
                            .properties
                            .iter()
                            .position(|item| {
                                item.key == name || item.name.eq_ignore_ascii_case(name)
                            })
                            .ok_or_else(bad)?;
                        Message::DataExtraction(DataExtractionMsg::Field(F::Property(index, on(state)?)))
                    }
                    "category" => {
                        let (name, state) = named.ok_or_else(bad)?;
                        Message::DataExtraction(DataExtractionMsg::Field(F::Category(name.to_string(), on(state)?)))
                    }
                    "combine" => Message::DataExtraction(DataExtractionMsg::Field(F::CombineIdentical(on(value)?))),
                    "count" => Message::DataExtraction(DataExtractionMsg::Field(F::ShowCount(on(value)?))),
                    "name" => Message::DataExtraction(DataExtractionMsg::Field(F::ShowName(on(value)?))),
                    "table" => Message::DataExtraction(DataExtractionMsg::Field(F::OutputTable(on(value)?))),
                    "file" => Message::DataExtraction(DataExtractionMsg::Field(F::OutputFile(on(value)?))),
                    "path" => Message::DataExtraction(DataExtractionMsg::Field(F::OutputPath(value.to_string()))),
                    "style" => Message::DataExtraction(DataExtractionMsg::Field(F::TableStyle(value.to_string()))),
                    "title" => Message::DataExtraction(DataExtractionMsg::Field(F::TableTitle(value.to_string()))),
                    "headers" => Message::DataExtraction(DataExtractionMsg::Field(F::PropertyHeaders(on(value)?))),
                    _ => return Err(bad()),
                }
            }
            // The Data Link Manager, one step per call: "new", "name=<text>",
            // "path=<file>" (as the file picker sets it), "sheet=<name>",
            // "range=entire|named|cell", "cells=<A1:C4 or name>",
            // "write=on|off", "insert_after=on|off", "save", "cancel_edit",
            // "select=<link name>", "edit", "delete", "insert" or "close".
            "data_link_manager" => {
                use crate::ui::window::annotation_data::{DataLinkField as F, LinkRange};
                if !self.focus_dialog(crate::app::ModalKind::DataLinkManager) {
                    return Err(failure("no_dialog", "The Data Link Manager is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let on = |v: &str| match v {
                    "on" | "1" | "true" => Ok(true),
                    "off" | "0" | "false" => Ok(false),
                    _ => Err(bad()),
                };
                match key {
                    "new" => Message::DataLink(DataLinkMsg::New),
                    "name" => Message::DataLink(DataLinkMsg::Field(F::Name(value.to_string()))),
                    "path" => Message::DataLink(DataLinkMsg::BrowseResult(Some(value.into()))),
                    "sheet" => Message::DataLink(DataLinkMsg::Field(F::Sheet(value.to_string()))),
                    "range" => Message::DataLink(DataLinkMsg::Field(F::RangeKind(match value {
                        "entire" => LinkRange::EntireSheet,
                        "named" => LinkRange::NamedRange,
                        "cell" => LinkRange::CellRange,
                        _ => return Err(bad()),
                    }))),
                    "cells" => Message::DataLink(DataLinkMsg::Field(F::Range(value.to_string()))),
                    "write" => {
                        self.data_links.data_link_manager.more_options = true;
                        Message::DataLink(DataLinkMsg::Field(F::AllowWrite(on(value)?)))
                    }
                    "insert_after" => Message::DataLink(DataLinkMsg::Field(F::InsertTable(on(value)?))),
                    "save" => Message::DataLink(DataLinkMsg::Save),
                    "cancel_edit" => Message::DataLink(DataLinkMsg::EditCancel),
                    "select" => Message::DataLink(DataLinkMsg::Select(
                        self.data_links.data_link_manager
                            .links
                            .iter()
                            .find(|link| link.name.eq_ignore_ascii_case(value))
                            .map(|link| link.handle)
                            .ok_or_else(bad)?,
                    )),
                    "edit" => Message::DataLink(DataLinkMsg::Edit),
                    "delete" => Message::DataLink(DataLinkMsg::Delete),
                    "insert" => Message::DataLink(DataLinkMsg::Insert),
                    "close" => Message::DataLink(DataLinkMsg::Close),
                    _ => return Err(bad()),
                }
            }
            // The missing texture map window of a 3D Studio import: "ok"
            // (or "close") dismisses the shown map; the next one follows.
            // The outdated extraction table window: "update", "update_all",
            // "skip", "skip_all" or "close".
            "extraction_outdated" => {
                use crate::ui::window::extraction_outdated::OutdatedChoice as C;
                if !self.focus_dialog(crate::app::ModalKind::ExtractionOutdated) {
                    return Err(failure(
                        "no_dialog",
                        "The outdated extraction table window is not open",
                    ));
                }
                let spec = string(req, "value")?;
                match spec {
                    "update" => Message::DataExtraction(DataExtractionMsg::ExtractionOutdated(C::Update)),
                    "update_all" => Message::DataExtraction(DataExtractionMsg::ExtractionOutdated(C::UpdateAll)),
                    "skip" => Message::DataExtraction(DataExtractionMsg::ExtractionOutdated(C::Skip)),
                    "skip_all" => Message::DataExtraction(DataExtractionMsg::ExtractionOutdated(C::SkipAll)),
                    "close" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", spec)),
                }
            }
            // The Print All (PUBLISH) window: "open", "pdf=<path>" (the PDF
            // button with its file already picked), "print" or "close". Both
            // outputs run the DXEVAL publish check first.
            // "page=<layout>:<paper>[:portrait|landscape]" picks the paper of
            // one layout, by its label or media name.
            "print_all" => {
                let spec = string(req, "value")?;
                let open = self.focus_dialog(crate::app::ModalKind::PrintAll);
                match spec.split_once('=') {
                    _ if spec == "open" => Message::Print(PrintMsg::AllOpen),
                    _ if !open => {
                        return Err(failure("no_dialog", "The Print All window is not open"));
                    }
                    Some(("pdf", path)) if !path.is_empty() => {
                        Message::Print(PrintMsg::AllPdfTo(std::path::PathBuf::from(path)))
                    }
                    Some(("page", page)) => {
                        let mut parts = page.split(':');
                        let name = parts.next().unwrap_or_default();
                        let layout = sheets::canonical_layout_name(&self.tabs[self.active_tab].scene, name)?;
                        let wanted = parts.next().unwrap_or_default().trim();
                        let paper = crate::io::paper_catalog::catalog()
                            .iter()
                            .find(|paper| paper.label.eq_ignore_ascii_case(wanted))
                            .cloned()
                            .or_else(|| crate::io::paper_catalog::resolve(wanted))
                            .ok_or_else(|| failure("invalid_value", spec))?;
                        let landscape = match parts.next().map(str::to_ascii_lowercase).as_deref() {
                            None => None,
                            Some("landscape") => Some(true),
                            Some("portrait") => Some(false),
                            Some(_) => return Err(failure("invalid_value", spec)),
                        };
                        let choice = crate::ui::window::print_all::SetupChoice::Paper(
                            paper.canonical.into_owned(),
                        );
                        let pick = Task::done(Message::Print(PrintMsg::AllSetup(layout.clone(), choice)));
                        return Ok(match landscape {
                            Some(on) => pick.chain(Task::done(Message::Print(
                                PrintMsg::AllOrientation(layout, on),
                            ))),
                            None => pick,
                        });
                    }
                    _ if spec == "print" => Message::Print(PrintMsg::AllPrint),
                    _ if spec == "close" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", spec)),
                }
            }
            // The Hatch panel of a running HATCH / GRADIENT, one edit per
            // call: "kind=solid|gradient|pattern|user", "pattern=<name>",
            // "gradient=<label>", "color=<label>", "background=<label>",
            // "angle=<deg>", "scale=<n>", "spacing=<n>", "double=on|off",
            // "origin_x=<n>", "origin_y=<n>", "method=pick|select|draw",
            // "associative=on|off", "separate=on|off", "keep=on|off",
            // "island=normal|outer|ignore", "gap=<n>", "layer=<name>",
            // "transparency=<0-90 or empty>", "color1=<label>",
            // "color2=<label>", "draw_order=<0-4>", "annotative=on|off",
            // "ok" or "cancel".
            "hatch_panel" => {
                use crate::ui::window::hatch_panel::HatchPanelMsg as H;
                let i = self.active_tab;
                if self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()))
                    .is_none()
                {
                    return Err(failure("no_dialog", "No HATCH or GRADIENT is running"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let on = matches!(value, "on" | "1" | "true");
                let text = value.to_string();
                let code = |names: &[&str]| {
                    names
                        .iter()
                        .position(|name| *name == value)
                        .map(|code| code as u8)
                        .ok_or_else(|| failure("invalid_value", spec))
                };
                let message = match key {
                    "kind" => H::Kind(code(&["solid", "gradient", "pattern", "user"])?),
                    "pattern" => H::Pattern(text),
                    "gradient" => H::Gradient(text),
                    "color" => H::Color(text),
                    "background" => H::Background(text),
                    "angle" => H::Angle(text),
                    "scale" => H::Scale(text),
                    "spacing" => H::Spacing(text),
                    "double" => H::Double(on),
                    "origin_x" => H::OriginX(text),
                    "origin_y" => H::OriginY(text),
                    "method" => H::Method(code(&["pick", "select", "draw"])?),
                    "associative" => H::Associative(on),
                    "separate" => H::Separate(on),
                    "keep" => H::KeepBoundaries(on),
                    "island" => H::Islands(code(&["normal", "outer", "ignore"])?),
                    "gap" => H::Gap(text),
                    "layer" => H::Layer(text),
                    "transparency" => H::Transparency(text),
                    "color1" => H::GradientColor1(text),
                    "color2" => H::GradientColor2(text),
                    "draw_order" => H::DrawOrder(code(&["0", "1", "2", "3", "4"])?),
                    "annotative" => H::Annotative(on),
                    "ok" => H::Accept,
                    "cancel" => H::Cancel,
                    _ => return Err(failure("invalid_value", spec)),
                };
                Message::HatchPanel(message)
            }
            // The boundary warning of an empty-area HATCH pick: "details",
            // "dont_show" (ticks "Do not show this message again"), "zoom" (Zoom
            // to gap), "close".
            "hatch_boundary_warning" => {
                use crate::ui::window::hatch_dialogs::HatchDialogMsg as H;
                if !self.focus_dialog(crate::app::ModalKind::HatchBoundaryWarning) {
                    return Err(failure(
                        "no_dialog",
                        "The hatch boundary warning is not open",
                    ));
                }
                let state = self.hatch_ui.hatch_boundary_warning.clone().unwrap_or_default();
                match string(req, "value")? {
                    "details" => Message::HatchDialog(H::WarningDetails(!state.details)),
                    "dont_show" => Message::HatchDialog(H::WarningDontShow(true)),
                    "zoom" if state.gaps_marked.is_some() => Message::HatchDialog(H::WarningZoom),
                    "close" => Message::HatchDialog(H::WarningClose),
                    other => return Err(failure("invalid_value", other)),
                }
            }
            "tds_map_dialog" => {
                if !self.focus_dialog(crate::app::ModalKind::TdsMissingMap) {
                    return Err(failure(
                        "no_dialog",
                        "The missing texture map window is not open",
                    ));
                }
                let spec = string(req, "value")?;
                match spec {
                    "ok" | "close" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", spec)),
                }
            }
            // The DGN Import window, one field per call: "path=<file>" (as
            // Change… picks it), "model=<n>", "target=new|current",
            // "conflict=prefix|ignore", "units=master|sub", "explode=on|off",
            // "references=translate|ignore|underlay", "existing=prompt|overwrite|keep",
            // "mapping=layer|linetype|lineweight|color", "ok" or "cancel".
            "dgn_import_dialog" => {
                use crate::ui::window::import_dialogs::ImportDialogMsg as I;
                if !self.focus_dialog(crate::app::ModalKind::DgnImport) {
                    return Err(failure("no_dialog", "The DGN Import window is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let on = |v: &str| match v {
                    "on" | "1" | "true" => Ok(true),
                    "off" | "0" | "false" => Ok(false),
                    _ => Err(bad()),
                };
                if key == "cancel" {
                    return Ok(self.update(Message::CloseModal));
                }
                Message::ImportDialog(match key {
                    "ok" => I::DgnOk,
                    "path" => I::DgnPicked(Some(value.to_string())),
                    "model" => I::DgnModel(value.trim().parse().map_err(|_| bad())?),
                    "target" => I::DgnCurrent(match value {
                        "new" => false,
                        "current" => true,
                        _ => return Err(bad()),
                    }),
                    "conflict" => I::DgnPrefix(match value {
                        "prefix" => true,
                        "ignore" => false,
                        _ => return Err(bad()),
                    }),
                    "units" => I::DgnSub(match value {
                        "master" => false,
                        "sub" => true,
                        _ => return Err(bad()),
                    }),
                    "explode" => I::DgnExplode(on(value)?),
                    // V7 text code page given as its Windows number (1252 or
                    // "default" = the plain 1252 default).
                    "code_page" => {
                        use crate::scene::model::underlay_vector::code_page_supported;
                        let page = match value {
                            "1252" | "default" | "off" | "none" => None,
                            page => match page.parse::<u16>() {
                                Ok(page) if code_page_supported(page) => Some(page),
                                _ => return Err(bad()),
                            },
                        };
                        I::DgnCodePage(crate::modules::insert::dgn_import::code_page_label(page))
                    }
                    "references" => I::DgnReferences(match value {
                        "translate" => crate::modules::insert::dgn_import::ReferenceMode::Translate,
                        "ignore" => crate::modules::insert::dgn_import::ReferenceMode::Ignore,
                        "underlay" => crate::modules::insert::dgn_import::ReferenceMode::Underlay,
                        _ => return Err(bad()),
                    }),
                    "existing" => I::DgnExisting(match value {
                        "prompt" => crate::modules::insert::dgn_import::ExistingReference::Prompt,
                        "overwrite" => {
                            crate::modules::insert::dgn_import::ExistingReference::Overwrite
                        }
                        "keep" => crate::modules::insert::dgn_import::ExistingReference::Keep,
                        _ => return Err(bad()),
                    }),
                    "mapping" => I::DgnMappingTab(match value {
                        "layer" => 0,
                        "linetype" => 1,
                        "lineweight" => 2,
                        "color" => 3,
                        _ => return Err(bad()),
                    }),
                    _ => return Err(bad()),
                })
            }
            // The Image Adjust dialog, one field per call: "brightness=70",
            // "contrast=40", "fade=20" (the bar), "type=fade,abc" (typed into
            // the box), "step=brightness,+1|-1", "reset", "apply" or "cancel".
            "image_adjust" => {
                use crate::ui::window::pdf_dialogs::PdfDialogMsg as P;
                if !self.focus_dialog(crate::app::ModalKind::ImageAdjust) {
                    return Err(failure("no_dialog", "The Image Adjust dialog is not open"));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let row = |name: &str| match name.trim() {
                    "brightness" => Ok(0u8),
                    "contrast" => Ok(1),
                    "fade" => Ok(2),
                    _ => Err(bad()),
                };
                match key {
                    "cancel" => Message::CloseModal,
                    "apply" => Message::PdfDialog(P::IaApply),
                    "reset" => Message::PdfDialog(P::IaReset),
                    "brightness" | "contrast" | "fade" => {
                        let v: u8 = value
                            .trim()
                            .parse()
                            .ok()
                            .filter(|v| *v <= 100)
                            .ok_or_else(bad)?;
                        Message::PdfDialog(P::IaValue(row(key)?, v))
                    }
                    "type" => {
                        let (name, typed) = value.split_once(',').ok_or_else(bad)?;
                        Message::PdfDialog(P::IaText(row(name)?, typed.to_string()))
                    }
                    "step" => {
                        let (name, dir) = value.split_once(',').ok_or_else(bad)?;
                        let dir: i8 = dir.trim().parse().map_err(|_| bad())?;
                        Message::PdfDialog(P::IaStep(row(name)?, dir))
                    }
                    _ => return Err(bad()),
                }
            }
            // Text to MText Settings (TXT2MTXT SEttings): "combine=0",
            // "order=select" / "order=top", "wrap=0", "uniform=1", "ok",
            // "cancel".
            "txt2mtxt_settings" => {
                use crate::ui::window::pdf_dialogs::PdfDialogMsg as M;
                if !self.focus_dialog(crate::app::ModalKind::Txt2MtxtSettings) {
                    return Err(failure("no_dialog", "Text to MText Settings is not open"));
                }
                let value = string(req, "value")?;
                let (key, arg) = value.split_once('=').unwrap_or((value, ""));
                let on = arg != "0";
                match key {
                    "combine" => Message::PdfDialog(M::T2mCombine(on)),
                    "order" => Message::PdfDialog(M::T2mSelectOrder(arg == "select")),
                    "wrap" => Message::PdfDialog(M::T2mWrap(on)),
                    "uniform" => Message::PdfDialog(M::T2mUniform(on)),
                    "ok" => Message::PdfDialog(M::T2mOk),
                    "cancel" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", "Unknown setting")),
                }
            }
            // MATCHPROP's Property Settings: "toggle=<MATCHMODE bit>",
            // "all", "none", "ok", "cancel".
            "matchprop_settings" => {
                use crate::ui::window::pdf_dialogs::PdfDialogMsg as M;
                if !self.focus_dialog(crate::app::ModalKind::MatchPropSettings) {
                    return Err(failure("no_dialog", "Property Settings is not open"));
                }
                let value = string(req, "value")?;
                let (key, arg) = value.split_once('=').unwrap_or((value, ""));
                match key {
                    "toggle" => match arg.trim().parse::<u32>() {
                        Ok(bit) if bit.is_power_of_two() => Message::PdfDialog(M::MpToggle(bit)),
                        _ => return Err(failure("invalid_value", value)),
                    },
                    "all" => Message::PdfDialog(M::MpAll),
                    "none" => Message::PdfDialog(M::MpNone),
                    "ok" => Message::PdfDialog(M::MpOk),
                    "cancel" => Message::CloseModal,
                    _ => return Err(failure("invalid_value", "Unknown setting")),
                }
            }
            // The PDF Text Recognition Settings dialog, one edit per call:
            // "select=<n>", "toggle=<n>,0|1", "up", "down", "remove",
            // "add=<path to .shx>", "move=<from>,<to>" (dragging a row),
            // "threshold=<1-100>", "threshold_text=<typed>", "step=+1|-1",
            // "layer=current|geometry", "best=0|1", "sample=<text>",
            // "defaults", "apply" or "cancel" (rows count from 0).
            "pdf_shx_settings" => {
                use crate::ui::window::pdf_shx_dialog::ShxDialogMsg as S;
                if !self.focus_dialog(crate::app::ModalKind::PdfShxSettings) {
                    return Err(failure(
                        "no_dialog",
                        "The PDF Text Recognition Settings dialog is not open",
                    ));
                }
                let spec = string(req, "value")?;
                let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
                let bad = || failure("invalid_value", spec);
                let index = |v: &str| v.trim().parse::<usize>().map_err(|_| bad());
                let flag = |v: &str| match v.trim() {
                    "1" => Ok(true),
                    "0" => Ok(false),
                    _ => Err(bad()),
                };
                match key {
                    "cancel" => Message::CloseModal,
                    "move" => {
                        let (from, to) = value.split_once(',').ok_or_else(bad)?;
                        let (from, to) = (index(from)?, index(to)?);
                        return Ok(Task::batch([
                            self.update(Message::PdfShxDialog(S::DragStart(from))),
                            self.update(Message::PdfShxDialog(S::DragDrop(to))),
                        ]));
                    }
                    _ => Message::PdfShxDialog(match key {
                        "apply" => S::Apply,
                        "defaults" => S::Defaults,
                        "up" => S::Up,
                        "down" => S::Down,
                        "remove" => S::Remove,
                        "select" => S::Select(index(value)?),
                        "toggle" => {
                            let (row, on) = value.split_once(',').ok_or_else(bad)?;
                            S::Toggle(index(row)?, flag(on)?)
                        }
                        "add" => S::Added(Some(std::path::PathBuf::from(value.trim()))),
                        "threshold" => S::Threshold(
                            value
                                .trim()
                                .parse::<u8>()
                                .ok()
                                .filter(|v| (1..=100).contains(v))
                                .ok_or_else(bad)?,
                        ),
                        "threshold_text" => S::ThresholdText(value.to_string()),
                        "step" => S::Step(value.trim().parse::<i8>().map_err(|_| bad())?),
                        "layer" => match value.trim() {
                            "current" => S::CurrentLayer(true),
                            "geometry" => S::CurrentLayer(false),
                            _ => return Err(bad()),
                        },
                        "best" => S::BestFont(flag(value)?),
                        "sample" => S::Sample(value.to_string()),
                        _ => return Err(bad()),
                    }),
                }
            }
            "pdf_dialog_ok" => {
                use crate::ui::window::pdf_dialogs::PdfDialogMsg;
                Message::PdfDialog(match self.active_modal {
                    Some(crate::app::ModalKind::PdfAttach) => PdfDialogMsg::AttachOk,
                    Some(crate::app::ModalKind::PointCloudAttach) => PdfDialogMsg::CloudOk,
                    Some(crate::app::ModalKind::PointCloudColorMap) => PdfDialogMsg::MapOk,
                    Some(crate::app::ModalKind::PcSection) => PdfDialogMsg::SecCreate,
                    Some(crate::app::ModalKind::UnderlayLayers) => PdfDialogMsg::LayersOk,
                    Some(crate::app::ModalKind::PdfImportSettings) => PdfDialogMsg::SettingsOk,
                    Some(crate::app::ModalKind::PdfImportFile) => PdfDialogMsg::ImportOk,
                    _ => return Err(failure("no_dialog", "No PDF dialog is open")),
                })
            }
            // The open dialog's OK button.
            "dialog_ok" => match self.active_modal {
                Some(crate::app::ModalKind::Unsaved) => Message::UnsavedDialog(UnsavedDialogMsg::Save),
                Some(crate::app::ModalKind::BlockEditChanges) => Message::BlockEdit(BlockEditMsg::ChangesSave),
                Some(crate::app::ModalKind::WriteBlock) => Message::Wblock(WblockMsg::Apply),
                Some(crate::app::ModalKind::PartsList) => {
                    Message::PartsList(crate::ui::window::parts_list::PartsListMsg::Apply)
                }
                Some(crate::app::ModalKind::XrefAttach) => {
                    Message::Xref(XrefMsg::Attach(crate::ui::window::xref_attach::XrefAttachMsg::Apply))
                }
                Some(crate::app::ModalKind::BlockDefinition) => Message::BlockDef(BlockDefMsg::Apply),
                Some(crate::app::ModalKind::AttDef) => {
                    Message::AttdefDialog(crate::ui::window::attdef_dialog::AttdefDialogMsg::Ok)
                }
                Some(crate::app::ModalKind::AttDefEdit) => {
                    Message::AttdefDialog(crate::ui::window::attdef_dialog::AttdefDialogMsg::EditOk)
                }
                Some(crate::app::ModalKind::InsertAttributes) => Message::InsertAttrDialog(
                    crate::ui::window::insert_attr_dialog::InsertAttrMsg::Ok,
                ),
                Some(crate::app::ModalKind::SheetSet) => {
                    Message::SheetSet(crate::ui::window::sheet_set::SheetSetMsg::Ok)
                }
                Some(crate::app::ModalKind::Field) => {
                    Message::FieldDialog(crate::ui::window::field_dialog::FieldDialogMsg::Ok)
                }
                Some(crate::app::ModalKind::AttMan) => {
                    Message::AttMan(crate::ui::window::attman_dialog::AttManMsg::Ok)
                }
                // The IFC plan settings' Import button: generates the plan
                // (an XATTACH attaches it). Sent through its window, as the
                // click is, so the background read answers to the window.
                Some(crate::app::ModalKind::IfcPlan) => Message::ToolWindow(
                    crate::app::ModalKind::IfcPlan,
                    Box::new(Message::ImportDialog(
                        crate::ui::window::import_dialogs::ImportDialogMsg::IfcPlan(
                            crate::ui::window::ifc_plan::IfcPlanMsg::Import,
                        ),
                    )),
                ),
                _ => return Err(failure("no_dialog", "No dialog with an OK button is open")),
            },
            // One row of the form an attributed insertion answers in a page:
            // a script has no command line to type the answer into.
            "dialog_answer" => {
                let tag = string(req, "tag")?;
                let value = string(req, "value")?;
                let rows = match self.active_modal {
                    Some(crate::app::ModalKind::InsertAttributes) => match self
                        .attribute_dialogs.insert_attr_dialog
                        .as_ref()
                    {
                        Some(form) => &form.rows,
                        None => return Err(failure("no_dialog", "The attribute form is not open")),
                    },
                    _ => return Err(failure("no_dialog", "The attribute form is not open")),
                };
                // A tag names a row outright; only when none does is a tag
                // allowed to stand for the caption a row shows.
                let Some(index) = rows.iter().position(|row| row.tag == tag).or_else(|| {
                    rows.iter().position(|row| {
                        row.label == tag
                            || crate::ui::window::insert_attr_dialog::caption(&row.label) == tag
                    })
                }) else {
                    return Err(failure("unknown_tag", "tag is not a row of the open form"));
                };
                Message::InsertAttrDialog(
                    crate::ui::window::insert_attr_dialog::InsertAttrMsg::Value(
                        index,
                        value.to_string(),
                    ),
                )
            }
            "dialog_page" if self.active_modal == Some(crate::app::ModalKind::InsertAttributes) => {
                Message::InsertAttrDialog(match string(req, "page")? {
                    "next" => crate::ui::window::insert_attr_dialog::InsertAttrMsg::Next,
                    "previous" => crate::ui::window::insert_attr_dialog::InsertAttrMsg::Previous,
                    _ => return Err(failure("invalid_value", "page is next or previous")),
                })
            }
            "dialog_page" => {
                return Err(failure("no_dialog", "The attribute form is not open"));
            }
            // The attribute form's Cancel is the plain decline of the parked
            // placement, so it is the modal closing itself.
            "dialog_cancel" if self.focus_dialog(crate::app::ModalKind::InsertAttributes) => {
                Message::CloseModal
            }
            "dialog_discard" | "dialog_cancel" => match self.active_modal {
                Some(crate::app::ModalKind::Unsaved) => {
                    if name == "dialog_discard" {
                        Message::UnsavedDialog(UnsavedDialogMsg::Discard)
                    } else {
                        Message::UnsavedDialog(UnsavedDialogMsg::Cancel)
                    }
                }
                Some(crate::app::ModalKind::BlockEditChanges) => {
                    if name == "dialog_discard" {
                        Message::BlockEdit(BlockEditMsg::ChangesDiscard)
                    } else {
                        Message::BlockEdit(BlockEditMsg::ChangesCancel)
                    }
                }
                _ => return Err(failure("no_dialog", "No dialog with that button is open")),
            },
            // Fill the IFC plan settings: `storey` (its name, GlobalId or
            // 0-based index), `height` and `depth` as typed lengths. Any field
            // left out keeps its value; `dialog_ok` then imports.
            "ifc_plan" => {
                if !self.focus_dialog(crate::app::ModalKind::IfcPlan) {
                    return Err(failure("no_dialog", "The IFC plan settings are not open"));
                }
                let Some(state) = self.dialogs.import_dialogs.ifc_plan.as_mut() else {
                    return Err(failure("no_dialog", "The IFC plan settings are not open"));
                };
                if state.pending {
                    return Err(failure("busy", "The IFC file is still being read"));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(kind) = req.get("view_kind").and_then(Value::as_str) {
                    let next = match kind {
                        "plan" => None,
                        "section" | "elevation" => Some(crate::ifc_plan::preview::Vertical {
                            angle: req.get("angle").and_then(Value::as_f64).unwrap_or(0.0),
                            reversed: req
                                .get("reversed")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                            elevation: kind == "elevation",
                        }),
                        _ => return Err(failure("bad_argument", "Unknown IFC view")),
                    };
                    state.angle_text = next.map(|v| v.angle).unwrap_or_default().to_string();
                    state.direction(next);
                }
                if state.vertical.is_some_and(|v| v.elevation) && req.get("height").is_some() {
                    return Err(failure("bad_argument", "Elevation plane is automatic"));
                }
                if let Some(wanted) = req.get("storey").filter(|v| !v.is_null()) {
                    let storeys = state.model.as_ref().map_or(&[][..], |m| &m.storeys[..]);
                    let index = match wanted {
                        Value::Number(n) => n.as_u64().map(|n| n as usize),
                        Value::String(s) => storeys
                            .iter()
                            .position(|st| st.global_id.as_deref() == Some(s.as_str()))
                            .or_else(|| storeys.iter().position(|st| st.name == *s))
                            .or_else(|| s.parse().ok()),
                        _ => None,
                    };
                    let Some(choice) = index.and_then(|i| state.choices.get(i)).cloned() else {
                        return Err(failure("unknown_storey", "storey names no storey of the file"));
                    };
                    state.selected = Some(choice);
                }
                use crate::ifc_plan::layers::LayerMode;
                use crate::ui::window::ifc_plan::{Location, Output, Setting};
                if let Some(v) = req.get("output").and_then(Value::as_str) {
                    state.change(Setting::Output(match v {
                        "lines" => Output::Lines,
                        "block" => Output::Block,
                        "xref" => Output::Xref,
                        _ => return Err(failure("bad_argument", "Unknown IFC output")),
                    }));
                }
                if let Some(v) = req.get("layers").and_then(Value::as_str) {
                    state.change(Setting::Layers(match v {
                        "standard" => LayerMode::Standard,
                        "object" => LayerMode::Object,
                        "current" => LayerMode::Current,
                        _ => return Err(failure("bad_argument", "Unknown IFC layer mode")),
                    }));
                }
                if let Some(v) = req.get("placement").and_then(Value::as_str) {
                    state.change(Setting::Location(match v {
                        "origin" => Location::Origin,
                        "pick" => Location::Pick,
                        "xy" => Location::Coordinates,
                        _ => return Err(failure("bad_argument", "Unknown IFC placement")),
                    }));
                }
                for (key, field) in [
                    ("height", &mut state.height),
                    ("depth", &mut state.depth),
                    ("x", &mut state.options.x),
                    ("y", &mut state.options.y),
                    ("rotation", &mut state.options.rotation),
                ] {
                    match req.get(key) {
                        Some(Value::String(s)) => *field = s.clone(),
                        Some(Value::Number(n)) => *field = n.to_string(),
                        _ => {}
                    }
                }
                use crate::ui::window::ifc_plan::preview::{Change, Event};
                let change = if req.get("dragging").and_then(Value::as_bool) == Some(true) {
                    Change::Drag
                } else {
                    Change::Release
                };
                return Ok(self.refresh_ifc_preview(Event::Refresh(change)));
            }
            // Read what an open native dialog shows (#4839): `dialog` names it
            // as `state` lists it (`modal`, `tool_windows`), else the
            // front-most one. The answer comes once the window was walked.
            "dialog_inspect" => {
                let open: Vec<crate::app::ModalKind> = self
                    .active_modal
                    .into_iter()
                    .chain(self.tool_ui.tool_windows.iter().rev().map(|t| t.kind))
                    .collect();
                let kind = match req["dialog"].as_str() {
                    Some(name) => open.into_iter().find(|k| format!("{k:?}").eq_ignore_ascii_case(name)),
                    None => open.into_iter().next(),
                };
                let Some(kind) = kind else {
                    return Err(failure("no_dialog", "No dialog of that name is open"));
                };
                return Ok(crate::ui::modal::dialog_inspect(kind).map(move |items| {
                    Message::Control(ControlMsg::DialogInspected(
                        json!({"dialog":format!("{kind:?}"),"items":items}),
                    ))
                }));
            }
            "close_document" => Message::Tab(TabMsg::Close(self.tabs[self.active_tab].id)),
            "toggle_properties" => Message::Panels(PanelsMsg::ToggleProperties),
            "toggle_layers" => Message::Panels(PanelsMsg::ToggleLayers),
            "toggle_grid" => Message::StatusBar(StatusBarMsg::ToggleGrid),
            "toggle_snap" => Message::StatusBar(StatusBarMsg::ToggleSnapEnabled),
            "drafting_settings" => Message::StatusBar(StatusBarMsg::ToggleSnapPopup),
            "toggle_ortho" => Message::StatusBar(StatusBarMsg::ToggleOrtho),
            // Choose an entry of the open multi-functional grip menu by its
            // position (0 = first), as a click on it does.
            "grip_menu_pick" => {
                let entries = self
                    .grip_edit.grip_popup
                    .as_ref()
                    .map_or(0, |popup| popup.items.len());
                if entries == 0 {
                    return Err(failure("menu_closed", "No grip menu is open"));
                }
                let index = string(req, "value")?
                    .parse::<usize>()
                    .ok()
                    .filter(|index| *index < entries)
                    .ok_or_else(|| failure("invalid_value", "value is a menu entry index"))?;
                Message::Grip(GripMsg::MenuPick(index))
            }
            "mtext_insert" => {
                if self.mtext_editor.is_none() {
                    return Err(failure("editor_closed", "MText editor is closed"));
                }
                Message::MText(MTextMsg::Insert(string(req, "value")?.into()))
            }
            "mtext_commit" => Message::MText(MTextMsg::Ok),
            "mtext_cancel" => Message::MText(MTextMsg::Cancel),
            "text_input" => Message::TextInline(TextInlineMsg::Input(string(req, "value")?.into())),
            "text_commit" => Message::TextInline(TextInlineMsg::Ok),
            // One Esc key press, as the keyboard gives it: a command that
            // steps back on Esc (a sub-prompt) stays active.
            "command_escape" => Message::CommandLine(CommandLineMsg::Escape),
            "pointer_move"
            | "pointer_press"
            | "pointer_release"
            | "pointer_right_press"
            | "pointer_right_release" => {
                let x = req["x"]
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| failure("invalid_point", "Missing finite x"))?
                    as f32;
                let y = req["y"]
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| failure("invalid_point", "Missing finite y"))?
                    as f32;
                let size = self.tabs[self.active_tab]
                    .scene
                    .selection
                    .borrow()
                    .view
                    .vp_size;
                if x < 0. || y < 0. || x > size.0 || y > size.1 {
                    return Err(failure(
                        "outside_viewport",
                        "Pointer coordinates are outside viewport_size",
                    ));
                }
                let move_task = self.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(x, y))));
                let event = match name {
                    "pointer_press" => self.update(Message::Viewport(ViewportMsg::LeftPress)),
                    "pointer_release" => self.update(Message::Viewport(ViewportMsg::LeftRelease)),
                    // Right button: the context menu / Enter behaviour chosen in
                    // Options (see `Message::Viewport(ViewportMsg::RightRelease)`).
                    "pointer_right_press" => self.update(Message::Viewport(ViewportMsg::RightPress)),
                    "pointer_right_release" => self.update(Message::Viewport(ViewportMsg::RightRelease)),
                    _ => Task::none(),
                };
                return Ok(Task::batch([move_task, event]));
            }
            "view_home" => Message::ViewCube(ViewCubeMsg::Home),
            "zoom_extents" => return Ok(self.dispatch_command("ZOOM EXTENTS")),
            "undo" => Message::History(HistoryMsg::Undo),
            "redo" => Message::History(HistoryMsg::Redo),
            "layer_visible" | "layer_locked" | "layer_frozen" | "layer_current" => {
                let layer = string(req, "layer")?.to_string();
                // The Layer* messages carry the layer name and resolve it to
                // the current panel row at dispatch time (#22) — no index
                // lookup here, so panel sort order cannot mistarget the CLI.
                if !self.tabs[self.active_tab]
                    .scene
                    .session.document
                    .layers
                    .contains(&layer)
                {
                    return Err(failure("unknown_layer", "Layer does not exist"));
                }
                match name {
                    "layer_visible" => Message::Layer(LayerMsg::ToggleVisible(layer)),
                    "layer_locked" => Message::Layer(LayerMsg::ToggleLock(layer)),
                    "layer_frozen" => Message::Layer(LayerMsg::ToggleFreeze(layer)),
                    _ => {
                        let select = self.update(Message::Layer(LayerMsg::Select(layer)));
                        let current = self.update(Message::Layer(LayerMsg::SetCurrent));
                        return Ok(Task::batch([select, current]));
                    }
                }
            }
            _ => {
                return Err(failure(
                    "unknown_action",
                    "Read commands.actions for supported action IDs",
                ))
            }
        };
        // A dialog's message goes through its window as its buttons' do:
        // after each message an open dialog parks as a tool window, and
        // only a message routed to it closes its window.
        let msg = match &msg {
            Message::TraverseSettings(_) => self.to_open_tool(crate::app::ModalKind::TraverseSettings, msg),
            Message::TraverseUnsaved(_) => self.to_open_tool(crate::app::ModalKind::TraverseUnsaved, msg),
            // A file chosen for the window arrives from its file dialog,
            // outside the window.
            Message::TraverseAdjust(a) if !matches!(a, crate::ui::window::traverse_adjust::AdjustMsg::ApplyPath(_) | crate::ui::window::traverse_adjust::AdjustMsg::ReportPath(..) | crate::ui::window::traverse_adjust::AdjustMsg::SourcePath(_)) => self.to_open_tool(crate::app::ModalKind::TraverseAdjust, msg),
            Message::TraverseAdjustSettings(_) => self.to_open_tool(crate::app::ModalKind::TraverseAdjustSettings, msg),
            _ => msg,
        };
        let task = self.update(msg);
        (self.keys.ctrl_down, self.keys.shift_down) = modifiers;
        Ok(task)
    }

    /// `m` sent through the window of dialog `kind` while it is open but
    /// parked (not the active modal), as a click in that window is.
    fn to_open_tool(&self, kind: crate::app::ModalKind, m: Message) -> Message {
        if self.active_modal != Some(kind) && self.tool_open(kind) {
            Message::ToolWindow(kind, Box::new(m))
        } else {
            m
        }
    }
}

/// An action of a preview and its points.
type PreviewEvent = (&'static str, Vec<[f32; 2]>);

/// What a preview that reports `on` tells of the click `x,y` or the drag
/// `x,y>x,y`.
fn preview_events(on: ocs_plugin_api::dialog::PointerUse, text: &str) -> Option<Vec<PreviewEvent>> {
    use ocs_plugin_api::dialog::PointerUse;
    let point = |text: &str| {
        let (x, y) = text.split_once(',')?;
        let number = |text: &str| text.trim().parse().ok().filter(|v: &f32| v.is_finite());
        Some([number(x)?, number(y)?])
    };
    let Some((from, to)) = text.split_once('>') else {
        return Some(vec![("click", vec![point(text)?])]);
    };
    let points = vec![point(from)?, point(to)?];
    match on {
        PointerUse::Click => None,
        PointerUse::Drag => Some(vec![("drop", points)]),
        PointerUse::Live => Some(vec![("drag", points.clone()), ("drop", points)]),
    }
}
