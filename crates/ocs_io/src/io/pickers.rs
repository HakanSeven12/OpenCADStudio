//! The file dialogs: which file to open, load or write.

use super::*;

// ── Open ──────────────────────────────────────────────────────────────────

/// Show the file picker and return the chosen path plus its size in bytes.
/// Returning size up-front lets the loading overlay display "47.3 MB" before
/// the parser thread starts.
#[cfg(not(target_arch = "wasm32"))]
pub async fn pick_open_path() -> Option<(PathBuf, u64)> {
    let mut dialog = crate::sys::file_dialog()
        .set_title(crate::t!("Open CAD file").as_ref())
        .add_filter(
            crate::t!("CAD Files").as_ref(),
            &[
                "dwg", "dxf", "dwt", "bak", "sv$", "DWG", "DXF", "DWT", "BAK", "ifccad", "ifcx",
                "IFCCAD", "IFCX",
            ],
        )
        .add_filter(crate::t!("DWG Files").as_ref(), &["dwg", "DWG"])
        .add_filter(crate::t!("DXF Files").as_ref(), &["dxf", "DXF"])
        .add_filter(
            crate::t!("Drawing Template (*.dwt)").as_ref(),
            &["dwt", "DWT"],
        )
        .add_filter(
            crate::t!("Backup / Autosave").as_ref(),
            &["bak", "sv$", "BAK"],
        );
    for format in ocs_save::external_formats() {
        dialog = dialog.add_filter(
            ocs_save::external_format_label(*format),
            format.extensions(),
        );
    }
    let handle = dialog
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await?;
    let path = crate::sys::handle_path(&handle);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    Some((path, size))
}

/// Pick the drawing whose layers become translation targets. A standards file
/// is a drawing too, so `.dws` and `.dwt` sit alongside the ordinary formats
/// rather than needing anything of their own. (#624)
pub async fn pick_layer_standard_path() -> Option<PathBuf> {
    let handle = crate::sys::file_dialog()
        .set_title(crate::t!("Load layer standard").as_ref())
        .add_filter(
            crate::t!("Drawings and standards").as_ref(),
            &["dwg", "dws", "dwt", "dxf", "DWG", "DWS", "DWT", "DXF"],
        )
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await?;
    Some(crate::sys::handle_path(&handle))
}

/// Pick the drawing that view templates are imported from.
pub async fn pick_view_templates_path() -> Option<PathBuf> {
    let handle = crate::sys::file_dialog()
        .set_title(crate::t!("Import view templates").as_ref())
        .add_filter(
            crate::t!("Drawings and standards").as_ref(),
            &["dwg", "dws", "dwt", "dxf", "DWG", "DWS", "DWT", "DXF"],
        )
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await?;
    Some(crate::sys::handle_path(&handle))
}

/// Pick where saved selection filters are written, or read back from.
pub async fn pick_selection_filters_path(save: bool) -> Option<PathBuf> {
    let dialog = crate::sys::file_dialog()
        .set_title(
            crate::t!(if save {
                "Export saved filters"
            } else {
                "Import saved filters"
            })
            .as_ref(),
        )
        .add_filter(crate::t!("Selection filters").as_ref(), &["ocsfilter"])
        .add_filter(crate::t!("All Files").as_ref(), &["*"]);
    let handle = if save {
        dialog
            .set_file_name("filters.ocsfilter")
            .save_file()
            .await?
    } else {
        dialog.pick_file().await?
    };
    Some(crate::sys::handle_path(&handle))
}

/// Pick where a set of layer mappings is written, or read back from.
pub async fn pick_layer_mapping_path(save: bool) -> Option<PathBuf> {
    let dialog = crate::sys::file_dialog()
        .set_title(
            crate::t!(if save {
                "Save layer mappings"
            } else {
                "Load layer mappings"
            })
            .as_ref(),
        )
        .add_filter(crate::t!("Layer mappings").as_ref(), &["ocslmap"])
        .add_filter(crate::t!("All Files").as_ref(), &["*"]);
    let handle = if save {
        dialog.set_file_name("layers.ocslmap").save_file().await?
    } else {
        dialog.pick_file().await?
    };
    Some(crate::sys::handle_path(&handle))
}

/// Web SCRIPT: pick the .scr file through the browser and read its text —
/// the byte-level stand-in for the typed path the native command reads with
/// `std::fs::read_to_string`. `None` means the user cancelled.
#[cfg(target_arch = "wasm32")]
pub async fn pick_script_web() -> Option<(String, String)> {
    let Some(handle) = crate::sys::file_dialog()
        .set_title(crate::t!("SCRIPT  path to the .scr file:").as_ref())
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await
    else {
        return None;
    };
    let name = handle.file_name();
    let bytes = handle.read().await;
    Some((name, String::from_utf8_lossy(&bytes).into_owned()))
}

/// Web LANDXMLIMPORT: pick the LandXML file through the browser and read its
/// text, the stand-in for the typed path the native command reads with
/// `std::fs::read_to_string`. `None` means the user cancelled.
#[cfg(target_arch = "wasm32")]
pub async fn pick_landxml_web() -> Option<(String, String)> {
    let Some(handle) = crate::sys::file_dialog()
        .set_title(crate::t!("LANDXMLIMPORT  path to the .xml file:").as_ref())
        .add_filter("LandXML", &["xml", "XML"])
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await
    else {
        return None;
    };
    let name = handle.file_name();
    let bytes = handle.read().await;
    Some((name, String::from_utf8_lossy(&bytes).into_owned()))
}

/// Web CENTERLTYPEFILE: pick the linetype (.lin/.dnl) file through the
/// browser and read its text — the stand-in for the typed path the native
/// command reads inside `set_centerline_setting`. `None` = cancelled.
#[cfg(target_arch = "wasm32")]
pub async fn pick_linetype_file_web() -> Option<(String, String)> {
    let Some(handle) = crate::sys::file_dialog()
        .set_title(crate::t!("Load linetype file").as_ref())
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await
    else {
        return None;
    };
    let name = handle.file_name();
    let bytes = handle.read().await;
    Some((name, String::from_utf8_lossy(&bytes).into_owned()))
}

/// Web DATALINK: pick the .csv through the browser and read its raw bytes —
/// the stand-in for the typed path the native command reads with
/// `std::fs::read_to_string`. The caller registers the bytes in the
/// picked-source registry so the link re-reads in-session. `None` = the user
/// cancelled.
#[cfg(target_arch = "wasm32")]
pub async fn pick_datalink_csv_web() -> Option<(String, Vec<u8>)> {
    let Some(handle) = crate::sys::file_dialog()
        .set_title(crate::t!("Link a CSV data source").as_ref())
        .add_filter(
            crate::t!("CSV Files").as_ref(),
            &["csv", "txt", "CSV", "TXT"],
        )
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await
    else {
        return None;
    };
    let name = handle.file_name();
    let bytes = handle.read().await;
    Some((name, bytes))
}

/// Where a linetype export is written, or `None` when the user cancelled.
pub async fn pick_linetype_export_path(suggested: String) -> Option<String> {
    let handle = crate::sys::file_dialog()
        .set_title(crate::t!("Export Linetypes").as_ref())
        .add_filter(crate::t!("Linetype Files").as_ref(), &["lin", "LIN"])
        .set_file_name(suggested)
        .save_file()
        .await?;
    Some(crate::sys::handle_path(&handle).display().to_string())
}

/// A picked `.lin` linetype definition file: its file name, its folder
/// (where the shape files it names are looked for; none on the web) and its
/// text.
#[derive(Debug, Clone)]
pub struct PickedLinetypeFile {
    pub name: String,
    pub dir: Option<std::path::PathBuf>,
    pub source: String,
}

impl PickedLinetypeFile {
    /// The file at `path`, read as a picked one.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(path: &Path) -> std::io::Result<Self> {
        Ok(Self {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            dir: path.parent().map(Path::to_path_buf),
            source: String::from_utf8_lossy(&std::fs::read(path)?).into_owned(),
        })
    }
}

/// Pick a `.lin` linetype definition file (#1588).
pub async fn pick_linetype_file_named() -> Option<PickedLinetypeFile> {
    let handle = crate::sys::file_dialog()
        .set_title(crate::t!("Load Linetypes").as_ref())
        .add_filter(crate::t!("Linetype Files").as_ref(), &["lin", "LIN"])
        .pick_file()
        .await?;
    #[cfg(not(target_arch = "wasm32"))]
    let dir = handle.path().parent().map(Path::to_path_buf);
    #[cfg(target_arch = "wasm32")]
    let dir = None;
    Some(PickedLinetypeFile {
        name: handle.file_name(),
        dir,
        source: String::from_utf8_lossy(&handle.read().await).into_owned(),
    })
}

/// Pick a `.lin` linetype definition file and return its folder and text.
pub async fn pick_linetype_file() -> Option<(Option<std::path::PathBuf>, String)> {
    pick_linetype_file_named()
        .await
        .map(|file| (file.dir, file.source))
}

// ── Plot Style Table ──────────────────────────────────────────────────────

/// Show a file-open dialog and load the selected CTB or STB file.
/// Pick a plot style table file and load it. `Ok(None)` when the picker was
/// cancelled; `Err` says why the chosen file could not be read. A table
/// picked from outside the plot styles folder is copied into it (unless a
/// file of that name is already there), so the dialog lists it from now on
/// and page setups naming it resolve after a restart.
pub async fn pick_plot_style() -> Result<Option<plot_style::PickedPlotStyle>, String> {
    let dialog = crate::sys::file_dialog()
        .set_title(crate::t!("Load Plot Style Table").as_ref())
        .add_filter(
            crate::t!("Plot Style Tables").as_ref(),
            &["ctb", "CTB", "stb", "STB"],
        );
    #[cfg(not(target_arch = "wasm32"))]
    let dialog = match plot_style::ensure_plot_styles_dir() {
        Ok(dir) => dialog.set_directory(dir),
        Err(_) => dialog,
    };
    let Some(handle) = dialog.pick_file().await else {
        return Ok(None);
    };
    let name = handle.file_name();
    #[cfg(not(target_arch = "wasm32"))]
    let bytes =
        std::fs::read(crate::sys::handle_path(&handle)).map_err(|error| error.to_string())?;
    #[cfg(target_arch = "wasm32")]
    let bytes = handle.read().await;
    plot_style::PickedPlotStyle::from_bytes(name, bytes).map(Some)
}

// ── Image file picker ─────────────────────────────────────────────────────

/// Show a file-open dialog for raster images and decode the selected file.
/// Returns `(path, pixel_width, pixel_height)` or an error string.
///
/// On the web the bytes are read through the dialog handle and registered
/// against the returned name-only path (there is no filesystem behind it),
/// mirroring the PDF-underlay pick; decoding then comes from those bytes, and
/// the entity the IMAGE command commits resolves through the same registry.
macro_rules! pick_image_handle {
    ($extensions:expr) => {
        crate::sys::file_dialog()
            .set_title(crate::t!("Select Image File").as_ref())
            .add_filter(crate::t!("Images").as_ref(), $extensions)
            .add_filter(crate::t!("PNG").as_ref(), &["png"])
            .add_filter(crate::t!("JPEG").as_ref(), &["jpg", "jpeg"])
            .add_filter(crate::t!("All Files").as_ref(), &["*"])
            .pick_file()
            .await
            .ok_or_else(|| "Cancelled".to_string())?
    };
}

pub(super) const IMAGE_PICK_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "tiff", "tif", "webp", "gif", "jp2",
    #[cfg(not(target_arch = "wasm32"))]
    "ecw",
];

pub(super) const EMBED_IMAGE_PICK_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "tiff", "tif", "jp2"];

/// Pick an image file path for IMAGE/IMAGEATTACH without decoding on the
/// executor thread (native decodes on a worker thread via `background_task`).
#[cfg(not(target_arch = "wasm32"))]
pub async fn pick_image_path() -> Result<PathBuf, String> {
    let handle = pick_image_handle!(IMAGE_PICK_EXTENSIONS);
    Ok(crate::sys::handle_path(&handle))
}

/// Native decodes straight from the picked file.
///
/// The filter names exactly the formats the `image` crate features build
/// (Cargo.toml) — png/jpeg/bmp/tiff/webp/gif — plus the hooked JPEG 2000
/// (`.jp2`), and `io::web_drop` accepts the same set for drops.
pub async fn pick_image_file() -> Result<(PathBuf, u32, u32), String> {
    let handle = pick_image_handle!(IMAGE_PICK_EXTENSIONS);
    let path = crate::sys::handle_path(&handle);
    // Web only: the name-only path has nothing behind it, so the bytes go
    // into the registry. Native decodes from the file itself, so an edited
    // image reloads and the bytes are not held for the session.
    #[cfg(target_arch = "wasm32")]
    crate::media::image_source::register_source(
        &path.to_string_lossy(),
        std::sync::Arc::new(handle.read().await),
    );
    image_file_size(path)
}

/// An image file and its size in pixels.
pub fn image_file_size(path: PathBuf) -> Result<(PathBuf, u32, u32), String> {
    // Entity sizing truth: the file's ORIGINAL pixel dimensions, not the
    // display-capped buffer's, so a downsampled aerial still places at its
    // true aspect and default size (the cap is a rendering detail).
    read_image_file(path)
        .map(|(path, picture)| (path, picture.source_width, picture.source_height))
}

/// An image file to attach, unpacked, as IMAGEATTACH places it: from its
/// picker, or a file dropped on the drawing.
pub fn read_image_file(
    path: PathBuf,
) -> Result<(PathBuf, crate::media::image_source::DecodedImage), String> {
    let reference = path.to_string_lossy().into_owned();
    let short = std::path::Path::new(&reference)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| reference.clone());
    // A drawing or an earlier attempt may have asked for the file before it
    // was there.
    crate::media::image_source::forget_failed(&reference);
    let decoded = crate::media::image_source::resolve_image(&reference).ok_or_else(|| {
        // An over-budget decode refusal explains itself (dims + limit);
        // anything else stays the generic unsupported/corrupt message.
        // Only a note naming THIS pick explains its failure; the queue may
        // also hold refusals queued by concurrent re-resolution of other
        // references, which must survive for their own drains.
        crate::media::image_source::decode_refusals()
            .iter()
            .find(|note| note.contains(&format!("\"{}\"", short)))
            .cloned()
            .unwrap_or_else(|| match path.is_file() || reference.contains("://") {
                true => format!("Unsupported or corrupt image \"{short}\""),
                false => format!("\"{short}\" not found."),
            })
    })?;
    Ok((path, decoded))
}

/// INSERTOBJ: the system Insert Object window, then the file it names is
/// prepared for embedding: a picture as it is, any other file as an OLE
/// package. Elsewhere than Windows the file picker stands in for the window;
/// the web embeds pictures only.
#[cfg(target_arch = "wasm32")]
pub async fn pick_insert_object() -> Result<ole_embed::EmbeddedImage, String> {
    pick_embedded_image_file().await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn pick_insert_object() -> Result<ole_embed::EmbeddedImage, String> {
    #[cfg(target_os = "windows")]
    let path = {
        let (tx, rx) = iced_runtime::futures::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ole_embed::insert_object_dialog());
        });
        rx.await.map_err(|_| "Cancelled".to_string())??
    };
    #[cfg(not(target_os = "windows"))]
    let path = crate::sys::file_dialog()
        .set_title(crate::t!("Select File").as_ref())
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await
        .ok_or_else(|| "Cancelled".to_string())?
        .path()
        .to_path_buf();
    // A picture embeds as it is; any other file is packaged whole, its
    // picture drawn by LibreOffice off the executor.
    let (tx, rx) = iced_runtime::futures::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let embedded = ole_embed::EmbeddedImage::from_file(&path)
            .or_else(|_| ole_embed::EmbeddedImage::from_document(&path))
            .map_err(|e| format!("\"{}\" {e}", path.display()));
        let _ = tx.send(embedded);
    });
    rx.await.map_err(|_| "Cancelled".to_string())?
}

/// Pick an image file path for IMAGEEMBED without reading or decoding on the
/// executor thread (native reads/decodes on a worker thread).
#[cfg(not(target_arch = "wasm32"))]
pub async fn pick_embedded_image_path() -> Result<PathBuf, String> {
    let handle = pick_image_handle!(EMBED_IMAGE_PICK_EXTENSIONS);
    Ok(crate::sys::handle_path(&handle))
}

/// Pick an image file and prepare it for embedding (IMAGEEMBED). The bytes
/// are read before returning so the OLE2FRAME payload is ready to place.
pub async fn pick_embedded_image_file() -> Result<ole_embed::EmbeddedImage, String> {
    let handle = pick_image_handle!(EMBED_IMAGE_PICK_EXTENSIONS);
    let name = handle.file_name();
    let bytes = handle.read().await;
    ole_embed::EmbeddedImage::from_bytes(name, bytes)
}
