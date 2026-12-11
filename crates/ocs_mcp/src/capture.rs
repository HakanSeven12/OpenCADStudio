//! Capture plumbing shared by the capture tool and tile resources:
//! private temp files for editor-written PNGs, retired-parameter refusal,
//! layout/bounds resolution for tiles, and on-demand tile serving
//! (cached tiles are returned directly; a miss captures that tile from
//! the editor and caches it).

use crate::bridge::{GuiClient, client};
use crate::pump::CancelPump;
use crate::resources::{ClientResources, ResourceStore};
use crate::util::random_id;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
pub(crate) struct TempCaptureFile(pub(crate) PathBuf);

impl Drop for TempCaptureFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::remove_dir(dir);
            if let Some(base) = dir.parent() {
                if base.file_name().is_some_and(|n| n == "capture-tmp") {
                    let _ = std::fs::remove_dir(base);
                }
            }
        }
    }
}

pub(crate) fn private_capture_dir() -> Result<PathBuf, String> {
    let base = match ocs_base::config::config_dir() {
        Some(dir) => dir.join("capture-tmp"),
        None => std::env::temp_dir().join(format!("ocs-capture-{}", std::process::id())),
    };
    let dir = base.join(format!("pid-{}", std::process::id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        if !base.exists() {
            let _ = std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&base);
        }
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|error| error.to_string())?;
        let meta = std::fs::symlink_metadata(&dir).map_err(|error| error.to_string())?;
        // SAFETY: geteuid() takes no pointers and always succeeds.
        let my_uid = unsafe { libc::geteuid() };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() || meta.uid() != my_uid {
            return Err("private capture directory failed ownership/symlink check".to_string());
        }
        if (meta.mode() & 0o077) != 0 {
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            let verified = std::fs::symlink_metadata(&dir).map_err(|error| error.to_string())?;
            if (verified.mode() & 0o077) != 0 {
                return Err("private capture directory failed permission check".to_string());
            }
        }
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let meta = std::fs::symlink_metadata(&dir).map_err(|error| error.to_string())?;
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return Err("capture directory must not be a symlink".to_string());
        }
    }
    Ok(dir)
}

pub(crate) fn read_private_capture(path: &Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err("refusing to read symlinked or non-regular capture output".to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid() takes no pointers and always succeeds.
        if meta.uid() != unsafe { libc::geteuid() } {
            return Err("capture output ownership mismatch".to_string());
        }
    }
    std::fs::read(path).map_err(|error| error.to_string())
}


pub(crate) fn parse_tile_subpath(trimmed: &str) -> Option<(u32, u32, u32, bool)> {
    let is_json = trimmed.ends_with(".json");
    let core = trimmed.trim_end_matches(".png").trim_end_matches(".json");
    let parts: Vec<&str> = core.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let level = parts[0].parse::<u32>().ok()?;
    let x = parts[1].parse::<u32>().ok()?;
    let y = parts[2].parse::<u32>().ok()?;
    Some((level, x, y, is_json))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn serve_tile_resource(
    client_id: &str,
    uri: &str,
    session_id: &str,
    layout_opt: Option<&str>,
    level: u32,
    x: u32,
    y: u32,
    is_json: bool,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
    pump: &mut CancelPump,
    mcp_id: Option<&Value>,
) -> Result<Value, String> {
    let png_uri = ClientResources::tile_uri_for(session_id, layout_opt, level, x, y);
    if is_json {
        if let Some(tile_snap) = resources
            .of_client(client_id)
            .and_then(|resources| resources.tiles.get(&png_uri))
        {
            let meta_text = serde_json::to_string_pretty(&tile_snap.metadata)
                .unwrap_or_else(|_| tile_snap.metadata.to_string());
            return Ok(json!({
                "contents": [
                    {
                        "uri": uri,
                        "mimeType": "application/json",
                        "text": meta_text
                    }
                ]
            }));
        }
    }
    if let Some(tile_snap) = resources
        .of_client(client_id)
        .and_then(|resources| resources.tiles.get(&png_uri))
    {
        return Ok(json!({
            "contents": [
                {
                    "uri": png_uri,
                    "mimeType": "image/png",
                    "blob": tile_snap.data_base64
                }
            ]
        }));
    }

    let manifest = match layout_opt {
        Some(lay) => Some(resources.get_layout_manifest(client_id, session_id, lay).ok_or_else(|| {
            format!("No cached pyramid manifest for layout '{lay}'; capture layout '{lay}' first")
        })?),
        None => resources.pyramid_manifest(client_id, session_id),
    };
    let manifest_layout = layout_opt
        .or_else(|| {
            manifest
                .and_then(|m| m.get("layout"))
                .and_then(Value::as_str)
        })
        .map(str::to_string);
    let manifest_renderer = manifest
        .and_then(|m| m.get("renderer"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let base_bounds = match manifest {
        Some(m) => m
            .get("world_bounds")
            .and_then(Value::as_array)
            .and_then(|arr| bounds_from_array(arr, true))
            .ok_or_else(|| "Cached pyramid manifest is missing valid world_bounds".to_string())?,
        None => [-100.0, -100.0, 100.0, 100.0],
    };

    let tile_bounds = ocs_render::tiling::compute_tile_bounds(base_bounds, level, x, y)?;
    let path = private_capture_dir()?.join(format!("ocs-tile-{}.png", random_id()?));
    let _capture_guard = TempCaptureFile(path.clone());
    let mut req = json!({
        "op": "capture",
        "path": path.to_string_lossy(),
        "scope": "viewport",
        "view": "region",
        "bounds": tile_bounds,
        "max_dimension": 512,
    });
    if let Some(ref lay) = manifest_layout {
        req["layout"] = json!(lay);
        req["aspect_fit"] = json!(true);
    }
    if let Some(ref rend) = manifest_renderer {
        req["renderer"] = json!(rend);
    }

    let result = client(clients, session_id)?.request(req, 20.0, pump, mcp_id)?;
    if result["ok"].as_bool() != Some(true) || result["status"].as_str() != Some("completed") {
        return Err(result.to_string());
    }
    let bytes = read_private_capture(&path)?;
    drop(_capture_guard);
    let b64 = BASE64.encode(&bytes);
    let bytes_len = bytes.len();
    let manifest_uri = ClientResources::manifest_uri_for(session_id, layout_opt);
    let mut meta = result.get("result").cloned().unwrap_or_else(|| json!({}));
    if let Some(obj) = meta.as_object_mut() {
        obj.remove("path");
        obj.insert("uri".into(), Value::String(png_uri.clone()));
        obj.insert(
            "pyramid".into(),
            json!({
                "level": level,
                "x": x,
                "y": y,
                "tile_world_bounds": tile_bounds,
                "tile_uri": png_uri,
                "manifest_uri": manifest_uri,
            }),
        );
    }
    resources.for_client(client_id).insert_tile_for_layout(
        session_id,
        layout_opt,
        level,
        x,
        y,
        b64.clone(),
        bytes_len,
        meta.clone(),
    );
    pump.notify_resources_changed(client_id);
    if is_json {
        let meta_text = serde_json::to_string_pretty(&meta).unwrap_or_else(|_| meta.to_string());
        return Ok(json!({
            "contents": [
                {
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": meta_text
                }
            ]
        }));
    }
    Ok(json!({
        "contents": [
            {
                "uri": png_uri,
                "mimeType": "image/png",
                "blob": b64
            }
        ]
    }))
}


/// The capture used to compute a visual diff against the previous frame.
/// That comparison was never trustworthy — its baseline reset whenever the
/// camera moved and the on-screen command line counted as changed pixels —
/// so it was removed rather than repaired, and a request that still asks for
/// it is refused by name instead of quietly returning a plain capture.

pub(crate) fn refuse_retired_capture_parameters(arguments: &Value) -> Result<(), String> {
    const RETIRED: [&str; 3] = ["diff", "diff_mode", "reset_diff_baseline"];
    match RETIRED.iter().find(|key| arguments.get(**key).is_some()) {
        Some(key) => Err(format!(
            "ocs_capture no longer computes a visual diff; remove '{key}' (retired: {}) and compare two captures yourself",
            RETIRED.join(", ")
        )),
        None => Ok(()),
    }
}

pub(crate) fn capture_layout_matches(entry: &Value, requested_layout: Option<&str>) -> bool {
    match requested_layout {
        None => true,
        Some(req_lay) => entry
            .get("layout")
            .and_then(Value::as_str)
            .is_some_and(|lay| lay.eq_ignore_ascii_case(req_lay)),
    }
}

pub(crate) fn manifest_layout_differs(manifest: Option<&Value>, effective_layout: Option<&str>) -> bool {
    match (effective_layout, manifest) {
        (Some(eff_lay), Some(manifest)) => manifest
            .get("layout")
            .and_then(Value::as_str)
            .is_none_or(|lay| !lay.eq_ignore_ascii_case(eff_lay)),
        (None, Some(manifest)) => manifest.get("layout").is_some(),
        _ => false,
    }
}

pub(crate) fn bounds_from_array(arr: &[Value], exact_len: bool) -> Option<[f64; 4]> {
    let valid_len = if exact_len {
        arr.len() == 4
    } else {
        arr.len() >= 4
    };
    if !valid_len {
        return None;
    }
    Some([
        arr[0].as_f64()?,
        arr[1].as_f64()?,
        arr[2].as_f64()?,
        arr[3].as_f64()?,
    ])
}

pub(crate) fn spatial_world_bounds(meta: &Value) -> Option<[f64; 4]> {
    let wb = meta.get("_spatial")?.get("world_bounds")?;
    let min = wb.get("min")?.as_array()?;
    let max = wb.get("max")?.as_array()?;
    if min.len() < 2 || max.len() < 2 {
        return None;
    }
    Some([
        min[0].as_f64()?,
        min[1].as_f64()?,
        max[0].as_f64()?,
        max[1].as_f64()?,
    ])
}

pub(crate) fn resolve_tile_base_bounds(
    client_id: &str,
    arguments: &Value,
    resources: &ResourceStore,
    session_id: &str,
    requested_layout: Option<&str>,
) -> Result<[f64; 4], String> {
    const DEFAULT_BOUNDS: [f64; 4] = [-100.0, -100.0, 100.0, 100.0];
    if let Some(bounds_arr) = arguments.get("bounds").and_then(Value::as_array) {
        return bounds_from_array(bounds_arr, false)
            .filter(|b| b.iter().all(|v| v.is_finite()))
            .ok_or_else(|| {
                "bounds must be a 4-element finite numeric array [min_x, min_y, max_x, max_y]"
                    .to_string()
            });
    }
    if let Some(req_lay) = requested_layout {
        if let Some(bounds) = resources
            .get_layout_manifest(client_id, session_id, req_lay)
            .and_then(|m| m.get("world_bounds").and_then(Value::as_array))
            .and_then(|arr| bounds_from_array(arr, true))
        {
            return Ok(bounds);
        }
        if let Some(bounds) = resources
            .pyramid_manifest(client_id, session_id)
            .filter(|m| capture_layout_matches(m, Some(req_lay)))
            .and_then(|m| m.get("world_bounds").and_then(Value::as_array))
            .and_then(|arr| bounds_from_array(arr, true))
        {
            return Ok(bounds);
        }
        if let Some(bounds) = resources
            .latest_snapshot(client_id, session_id)
            .filter(|snap| capture_layout_matches(&snap.metadata, Some(req_lay)))
            .and_then(|snap| spatial_world_bounds(&snap.metadata))
        {
            return Ok(bounds);
        }
        if let Some(bounds) = resources
            .latest_snapshot_where(client_id, |snap| {
                snap.session_id == session_id
                    && capture_layout_matches(&snap.metadata, Some(req_lay))
            })
            .and_then(|snap| spatial_world_bounds(&snap.metadata))
        {
            return Ok(bounds);
        }
        return Err(format!(
            "No cached bounds or pyramid manifest for layout '{req_lay}'; capture layout '{req_lay}' first or supply explicit 'bounds'"
        ));
    }
    if let Some(manifest) = resources
        .pyramid_manifest(client_id, session_id)
        .filter(|m| capture_layout_matches(m, None))
    {
        if let Some(bounds) = manifest
            .get("world_bounds")
            .and_then(Value::as_array)
            .and_then(|arr| bounds_from_array(arr, true))
        {
            return Ok(bounds);
        }
    }
    if let Some(snap) = resources
        .latest_snapshot(client_id, session_id)
        .filter(|snap| capture_layout_matches(&snap.metadata, None))
    {
        if let Some(bounds) = spatial_world_bounds(&snap.metadata) {
            return Ok(bounds);
        }
    }
    Ok(DEFAULT_BOUNDS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::execute_input_schema;
    use crate::testsupport::*;
    #[test]
    fn private_capture_dir_and_input_schema_work_cleanly() {
        let dir = private_capture_dir().expect("private capture dir");
        assert!(dir.is_dir());
        let file = dir.join(format!("test-{}.png", random_id().unwrap()));
        std::fs::write(&file, b"png").unwrap();
        assert_eq!(read_private_capture(&file).unwrap(), b"png");
        let _ = std::fs::remove_file(&file);

        let schema = execute_input_schema();
        assert_eq!(
            schema["$schema"],
            "https://json-schema.org/draft/2020-12/schema"
        );
        assert!(schema["$defs"].is_object());
        assert!(schema["properties"]["request"].get("$defs").is_none());
    }

    #[test]
    fn the_tile_subpath_parser_never_panics_and_round_trips() {
        let mut rng = Lcg(11);
        for _ in 0..2000 {
            let raw = rng.text(32);
            if let Some((level, x, y, is_json)) = parse_tile_subpath(&raw) {
                let rebuilt = format!(
                    "{level}/{x}/{y}{}",
                    if is_json { ".json" } else { ".png" }
                );
                assert_eq!(
                    parse_tile_subpath(&rebuilt),
                    Some((level, x, y, is_json)),
                    "{raw:?}"
                );
            }
        }
        assert_eq!(parse_tile_subpath("1/2/3"), Some((1, 2, 3, false)));
        assert_eq!(parse_tile_subpath("1/2/3.json"), Some((1, 2, 3, true)));
        assert_eq!(parse_tile_subpath("1/2"), None);
        assert_eq!(parse_tile_subpath("4294967296/0/0"), None);
    }
}
