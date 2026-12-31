// I/O module — open, save, and export CAD documents.
//
// All file reading/writing goes through document.
// Default save format: DWG (AC1032 / R2018+).

#[cfg(not(target_arch = "wasm32"))]
pub mod connection_workers;
pub mod confined;
#[cfg(not(target_arch = "wasm32"))]
pub mod edit_lock;
// Same split as web_session/web_autosave: the save-routing decision (and
// its tests) is pure and compiles everywhere; the showSaveFilePicker half
// inside is wasm-only.
pub mod brep_build;
pub use crate::catalog::crs;
pub mod drawing_servers;
#[cfg(not(target_arch = "wasm32"))]
pub mod dsd;
pub mod fbx;
pub mod file_association;
pub use crate::text::font_repo;
pub mod fs_access;
pub mod geopdf;
pub mod georef;
pub mod gltf;
pub mod held_files;
pub mod iges_import;
pub mod iges_surfaces;
pub mod image_store;
pub mod line_read;
pub use crate::catalog::linetypes;
pub mod model_import;
pub mod obj;
pub mod office;
pub mod ole_embed;
#[cfg(not(target_arch = "wasm32"))]
pub mod own_folders;
pub use crate::catalog::paper_catalog;
pub use crate::catalog::patterns;
pub mod pdf_compact;
#[cfg(not(target_arch = "wasm32"))]
pub mod pdf_publish;
pub mod picture_import;
pub use crate::catalog::plot_style;
pub mod recovery;
#[cfg(not(target_arch = "wasm32"))]
pub mod single_instance;
pub mod step;
pub mod step_import;
pub mod stl;
pub mod svg_import;
pub mod tds_import;
pub mod tds_legacy;
pub mod thumbnail;
pub mod transmit;
pub mod transmit_zip;
pub mod update_check;
pub use crate::catalog::visual_styles;
#[cfg(target_arch = "wasm32")]
pub mod web_recent;
pub mod wmf_import;
// Registered on every target so the pure helpers (and their tests) compile on
// the native host; the OPFS half inside is wasm-only.
pub mod web_autosave;
#[cfg(target_arch = "wasm32")]
pub mod web_drop;
// Registered on every target so the pure helpers and unit tests compile on
// native CI; the postMessage listener and JS transfers inside are wasm-only.
pub mod host_bridge;
#[cfg(target_arch = "wasm32")]
pub mod web_worker;
#[cfg(target_arch = "wasm32")]
pub use web_worker::cancel_active_parse_workers;
// Same split as web_autosave: the ?file= deep-link parser (and its tests) are
// pure and compile everywhere; the fetch/open half is wasm-only.
pub mod web_link;
// Same split again: the session-memory serialization half (and its tests)
// compile everywhere; the localStorage half is wasm-only.
pub mod web_session;
pub mod xref;
pub mod xref_model;

/// Helpers the file code's tests share with the application's (`io_tests`).
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_support;

use document::entities::EntityType;
// The path-based readers are native-only; web parsing runs through the
// parse worker / the xref bytes registry instead.
#[cfg(not(target_arch = "wasm32"))]
use document::DwgReader;
use document::{Document, DwgWriter, DxfWriter};
#[cfg(not(target_arch = "wasm32"))]
use document::{DxfReader, DxfReaderConfiguration};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering};
use std::sync::Arc;

// Phase encoding for OpenProgress.phase atomic. Updated from the background
// loader thread, read by the UI overlay on every frame.
pub const OPEN_PHASE_READING: u8 = 0;
pub const OPEN_PHASE_PARSING: u8 = 1;
pub const OPEN_PHASE_XREF: u8 = 2;
pub const OPEN_PHASE_CACHING: u8 = 3;
pub const OPEN_PHASE_FINALIZING: u8 = 4;

/// Normalized line endpoints for the open overlay's IFC preview.
pub type SavedIfcPreview = Box<[[[f32; 2]; 2]]>;

/// Thread-safe state shared by the native loader and the open overlay.
///
/// `basis_points` is monotonic in 0..=10000. `completed/total` describe the
/// current sub-stage and let diagnostics distinguish real progress from a
/// cosmetic timer.
#[derive(Debug)]
pub struct OpenProgressState {
    pub phase: AtomicU8,
    pub basis_points: AtomicU16,
    pub completed: AtomicU32,
    pub total: AtomicU32,
    pub saved_ifc_preview: std::sync::OnceLock<SavedIfcPreview>,
    /// Whether the open may show the drawing before its heavy solids are
    /// meshed, leaving them to a background job (an interactive open; a
    /// script or an automation open waits for the whole drawing).
    pub defer_solids: AtomicBool,
    /// The bar as last drawn: when (time since the open began) and how full,
    /// in basis points.
    drawn: std::sync::Mutex<(std::time::Duration, f32)>,
    /// Where parsing ends on the bar; the later phases share what is left.
    parse_end: AtomicU16,
    /// How much of what is left (in percent) is over with the scene caches.
    caches_end: AtomicU16,
}

/// Where parsing ends on the bar for a DXF and for a DWG. Measured over
/// eleven drawings of 26 to 62 MB: reading takes about 70 % of a DXF open, but
/// 20 % of a DWG open, whose time goes to the first view's geometry.
#[cfg(not(target_arch = "wasm32"))]
const DXF_PARSE_END: u16 = 6800;
#[cfg(not(target_arch = "wasm32"))]
const DWG_PARSE_END: u16 = 2200;

/// Where the bar stands `step` seconds after it stood at `drawn`, with
/// `reported` measured and `end` the end of the phase it is in.
///
/// It catches up with a report over a few frames instead of jumping. Between
/// reports it goes on at the pace it has kept so far, but covers no more than
/// about a third of what is left of the phase each time the open has lasted
/// twice as long: it neither stops nor reaches the end before the phase does.
fn eased_bar(drawn: f32, reported: f32, end: f32, elapsed: f32, step: f32) -> f32 {
    let elapsed = elapsed.max(0.25);
    let catch_up = (reported - drawn).max(0.0) * (1.0 - (-step / 0.15).exp());
    let coast = (drawn / elapsed).min((end - drawn).max(0.0) / (2.0 * elapsed)) * step;
    drawn + catch_up.max(coast)
}

impl OpenProgressState {
    pub fn new(phase: u8) -> Self {
        Self {
            phase: AtomicU8::new(phase),
            basis_points: AtomicU16::new(0),
            completed: AtomicU32::new(0),
            total: AtomicU32::new(1),
            saved_ifc_preview: std::sync::OnceLock::new(),
            defer_solids: AtomicBool::new(false),
            drawn: Default::default(),
            parse_end: AtomicU16::new(5800),
            caches_end: AtomicU16::new(16),
        }
    }

    /// Divides the bar for the drawing at `path`, before it is read.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn expect(&self, path: &Path) {
        let dxf = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dxf"));
        self.parse_end
            .store(if dxf { DXF_PARSE_END } else { DWG_PARSE_END }, Ordering::Relaxed);
    }

    /// Divides what is left once the drawing is read: the caches mesh its
    /// solids (about 4 µs for each byte of ACIS data), the first view draws
    /// its objects (about 10 µs for each, and half a second whatever they are).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn expect_solids(&self, acis_bytes: usize, objects: usize) {
        let (solids, view) = (4 * acis_bytes, 10 * objects + 500_000);
        let share = 100 * solids / (solids + view);
        self.caches_end.store(share.clamp(16, 85) as u16, Ordering::Relaxed);
    }

    /// Where a phase begins and ends on the bar, in basis points.
    fn span(&self, phase: u8) -> (u16, u16) {
        let parsed = self.parse_end.load(Ordering::Relaxed);
        let after = |percent: u16| parsed + (9800 - parsed) / 100 * percent;
        match phase {
            OPEN_PHASE_READING => (0, 100),
            OPEN_PHASE_PARSING => (100, parsed),
            OPEN_PHASE_XREF => (parsed, after(4)),
            OPEN_PHASE_CACHING => (after(4), after(self.caches_end.load(Ordering::Relaxed))),
            // The window itself takes the drawing over in the rest.
            _ => (after(self.caches_end.load(Ordering::Relaxed)), 9800),
        }
    }

    /// How full to draw the bar (0..=1) at `elapsed` since the open began.
    pub fn shown(&self, elapsed: std::time::Duration) -> f32 {
        let reported = self.basis_points.load(Ordering::Relaxed) as f32;
        let end = self.span(self.phase.load(Ordering::Acquire)).1 as f32;
        let mut drawn = self.drawn.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // A frame that came late (the window was busy) is not made up at once.
        let step = elapsed.saturating_sub(drawn.0).as_secs_f32().min(0.1);
        *drawn = (
            elapsed.max(drawn.0),
            eased_bar(drawn.1, reported, end.max(reported), elapsed.as_secs_f32(), step),
        );
        (drawn.1 / 10000.0).min(1.0)
    }

    pub fn set(&self, phase: u8, basis_points: u16, completed: usize, total: usize) {
        self.completed
            .store(completed.min(u32::MAX as usize) as u32, Ordering::Relaxed);
        self.total.store(
            total.max(1).min(u32::MAX as usize) as u32,
            Ordering::Relaxed,
        );
        self.basis_points
            .fetch_max(basis_points.min(10000), Ordering::Relaxed);
        self.phase.store(phase, Ordering::Release);
    }

    /// `completed` of `total` steps of `phase` are done.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_fraction(&self, phase: u8, completed: usize, total: usize) {
        let (start, end) = self.span(phase);
        let total = total.max(1);
        let done = completed.min(total) as u64 * (end - start) as u64 / total as u64;
        self.set(phase, start + done as u16, completed, total);
    }
}

/// The encoding of a Windows code page.
pub fn code_page_encoding(page: u32) -> &'static encoding_rs::Encoding {
    let label = match page {
        874 => "windows-874",
        932 => "shift_jis",
        936 => "gbk",
        949 => "euc-kr",
        950 => "big5",
        1250..=1258 => return encoding_rs::Encoding::for_label(format!("windows-{page}").as_bytes())
            .unwrap_or(encoding_rs::WINDOWS_1252),
        _ => "windows-1252",
    };
    encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252)
}

pub fn open_phase_name(phase: u8) -> &'static str {
    match phase {
        OPEN_PHASE_READING => "reading",
        OPEN_PHASE_PARSING => "parsing",
        OPEN_PHASE_XREF => "references",
        OPEN_PHASE_CACHING => "derived-caches",
        OPEN_PHASE_FINALIZING => "finalizing",
        _ => "unknown",
    }
}

#[derive(Debug, Clone)]
pub struct OpenLoadError {
    pub message: String,
    pub source_sha256: Option<String>,
    pub read_stats: Option<document::ReadStats>,
    pub recovery_available: bool,
}

impl OpenLoadError {
    fn new(message: impl Into<String>, source_sha256: Option<String>) -> Self {
        Self {
            message: message.into(),
            source_sha256,
            read_stats: None,
            recovery_available: false,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn recovery_prompt(
        message: impl Into<String>,
        read_stats: Option<document::ReadStats>,
    ) -> Self {
        Self {
            message: message.into(),
            source_sha256: None,
            read_stats,
            recovery_available: true,
        }
    }
}

impl std::fmt::Display for OpenLoadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl From<String> for OpenLoadError {
    fn from(message: String) -> Self {
        Self::new(message, None)
    }
}

impl From<&str> for OpenLoadError {
    fn from(message: &str) -> Self {
        Self::new(message, None)
    }
}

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

/// Web: parse a *second* drawing (a block to insert, a layer-standards
/// file) from bytes on the parse worker, with the same post-parse fixups
/// `load_web_bytes` applies — the byte-level counterpart of `load_file`.
#[cfg(target_arch = "wasm32")]
async fn parse_web_document(name: &str, bytes: &[u8]) -> Result<Document, String> {
    let (outcome, _) = web_worker::parse_document(name, bytes, false, "")
        .await
        .map_err(|error| error.message)?;
    let mut doc = outcome.document;
    normalize_block_origins(&mut doc);
    crate::entities::drawing_vars::trust_the_open_space(&mut doc);
    ocs_session::annotative::sync_hatch_scales_to_default_context(&mut doc);
    crate::entities::center_native::import(&mut doc);
    if name.to_ascii_lowercase().ends_with(".dxf") {
        fix_dxf_layout_plot_settings(&mut doc);
        fix_dxf_attribute_insertion(&mut doc);
    }
    fix_viewport_status_flags(&mut doc);
    fix_empty_layout_viewport_lists(&mut doc);
    fix_double_placed_dimension_pictures(&mut doc);
    crate::entities::table::restore_table_text_heights(&mut doc);
    crate::entities::mtext::settle_linked_columns(&mut doc);
    take_back_civil_proxies(&mut doc);
    fix_current_style_names(&mut doc);
    Ok(doc)
}

/// Web: show the browser picker, read the chosen file's bytes, and parse it
/// as a drawing on the worker — `pick_and_load_web`'s pick-read-parse core
/// for features that consume a second drawing instead of opening a tab.
/// `Ok(None)` means the user cancelled.
#[cfg(target_arch = "wasm32")]
pub async fn pick_and_parse_web(
    title: &str,
    filter_label: &str,
    extensions: &[&str],
) -> Result<Option<(String, Document)>, String> {
    let Some(handle) = crate::sys::file_dialog()
        .set_title(title)
        .add_filter(filter_label, extensions)
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let name = handle.file_name();
    let bytes = handle.read().await;
    let document = parse_web_document(&name, &bytes).await?;
    Ok(Some((name, document)))
}

/// Web: parse drawing bytes already in hand on the shared worker — the
/// byte-level counterpart of `load_file` for callers that ran their own
/// picker (Data Extraction's multi-file source list). Same normalization as
/// every other web-opened drawing.
#[cfg(target_arch = "wasm32")]
pub async fn parse_drawing_bytes_web(name: &str, bytes: &[u8]) -> Result<Document, String> {
    parse_web_document(name, bytes).await
}

/// Web XATTACH pick: read the chosen drawing's bytes, keep them in the xref
/// registry (so later reloads and re-opens of the host drawing re-resolve
/// the reference in-session), and pre-parse on the worker so the
/// commit-time merge stays cheap. A parse failure defers to commit time,
/// which re-reads the registered bytes and reports the same Failed status
/// the native attach would. `Err("Cancelled")` mirrors the native pick.
#[cfg(target_arch = "wasm32")]
pub async fn pick_and_register_xref_web() -> Result<PathBuf, String> {
    let Some(handle) = crate::sys::file_dialog()
        .set_title(crate::t!("Select External Reference File").as_ref())
        .add_filter(
            crate::tr!("ifc2plan", "reference-files"),
            &["dwg", "dxf", "bak", "ifc", "DWG", "DXF", "BAK", "IFC"],
        )
        .add_filter(crate::t!("DWG Files").as_ref(), &["dwg", "DWG"])
        .add_filter(crate::t!("DXF Files").as_ref(), &["dxf", "DXF"])
        .add_filter("IFC (*.ifc)", &["ifc", "IFC"])
        .add_filter(crate::t!("Backup Files").as_ref(), &["bak", "BAK"])
        .pick_file()
        .await
    else {
        return Err("Cancelled".to_string());
    };
    let name = handle.file_name();
    let bytes = Arc::new(handle.read().await);
    crate::io::xref::register_source(&name, Arc::clone(&bytes));
    // An IFC is decoded by the IFC plan dialog, not the CAD reader.
    if !xref::ifc_slice::is_ifc(Path::new(&name)) {
        if let Ok((outcome, _)) = web_worker::parse_document(&name, &bytes, false, "").await {
            crate::io::xref::register_parsed(&name, outcome);
        }
    }
    Ok(PathBuf::from(name))
}

/// Parse a drawing from bytes using its name or recovery-file signature.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_bytes(name: &str, bytes: Vec<u8>) -> Result<Document, String> {
    use std::io::Cursor;
    let ext = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    let format = if matches!(ext.as_str(), "bak" | "sv$") {
        sniff_dwg_or_dxf_bytes(&bytes)
    } else {
        ext.as_str()
    };
    // Share the converter route used by GUI/worker opening, including IFCCAD.
    // Headless automation must not reject a format the application supports.
    if let Some(converter) = ocs_save::external_format(format) {
        return ocs_save::read_external(converter, &bytes).map(|outcome| outcome.document);
    }
    match format {
        // Templates (.dwt) and standards (.dws) are drawings in the DWG format.
        "dwg" | "dwt" | "dws" => {
            let file_len = bytes.len() as u64;
            let options = ocs_save::dwg_read_options(false, file_len);
            let mut doc = DwgReader::from_stream_with_options(Cursor::new(bytes), options)
                .read()
                .map_err(|e| ocs_save::dwg_read_error_message(&e, file_len))?;
            fix_viewport_status_flags(&mut doc);
            fix_empty_layout_viewport_lists(&mut doc);
            fix_double_placed_dimension_pictures(&mut doc);
            crate::entities::table::restore_table_text_heights(&mut doc);
            crate::entities::mtext::settle_linked_columns(&mut doc);
            take_back_civil_proxies(&mut doc);
            fix_current_style_names(&mut doc);
            crate::entities::field::local_header_dates(&mut doc);
            Ok(doc)
        }
        "dxf" => {
            let mut doc = DxfReader::from_reader(Cursor::new(bytes))
                .map_err(|e| e.to_string())?
                .read()
                .map_err(|e| e.to_string())?;
            fix_dxf_layout_plot_settings(&mut doc);
            fix_dxf_attribute_insertion(&mut doc);
            fix_viewport_status_flags(&mut doc);
            fix_double_placed_dimension_pictures(&mut doc);
            crate::entities::table::restore_table_text_heights(&mut doc);
            crate::entities::mtext::settle_linked_columns(&mut doc);
            take_back_civil_proxies(&mut doc);
            fix_current_style_names(&mut doc);
            crate::entities::field::local_header_dates(&mut doc);
            Ok(doc)
        }
        _ => Err(format!("Unsupported file format: .{ext}")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_bytes_finalized(path: &Path, bytes: Vec<u8>) -> Result<Document, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let mut doc = load_bytes(&name, bytes)?;
    normalize_block_origins(&mut doc);
    crate::entities::drawing_vars::trust_the_open_space(&mut doc);
    ocs_session::annotative::sync_hatch_scales_to_default_context(&mut doc);
    crate::entities::center_native::import(&mut doc);
    resolve_raster_image_paths(&mut doc, path.parent());
    doc.source_path = Some(path.to_string_lossy().into_owned());
    crate::text::sysfont::load_drawing_fonts(path.parent(), &doc);
    // Opening is a field evaluation event (FIELDEVAL bit 1).
    crate::entities::field::update_fields(&mut doc, 1, None);
    ocs_base::memory_trim::trim_soon();
    Ok(doc)
}

/// Load a DWG or DXF file directly from a path (auto-detect by extension).
/// Open a source file for reading: inside the work folder in managed mode,
/// plainly when it is off.
#[cfg(not(target_arch = "wasm32"))]
fn open_source(path: &Path) -> std::io::Result<std::fs::File> {
    match confined::work_folder() {
        Some(Ok(root)) => confined::open(&root, path),
        Some(Err(why)) => Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            why,
        )),
        None => std::fs::File::open(path),
    }
}

/// Whether the reader opens files of `path`'s type as drawings. A file of
/// another type is not a damaged drawing (#5758).
pub fn opens_as_drawing(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "dwg" | "dwt" | "dws" | "dxf" | "bak" | "sv$")
        || ocs_save::external_format(&ext).is_some()
}

/// Peek at a file's leading bytes to tell a DWG (version tag "AC10xx") or an
/// IFCCAD drawing (JSON or Zstd) from a DXF. Used for `.bak` copies, whose
/// extension hides the real format.
/// Native-only: the web reads registered bytes instead of the filesystem.
#[cfg(not(target_arch = "wasm32"))]
pub fn sniff_dwg_or_dxf(path: &Path) -> String {
    use std::io::Read;
    let mut buf = [0u8; 64];
    if let Ok(mut f) = open_source(path) {
        let _ = f.read(&mut buf);
    }
    sniff_dwg_or_dxf_bytes(&buf).to_string()
}

pub fn sniff_dwg_or_dxf_bytes(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"AC10") {
        "dwg"
    } else if bytes.starts_with(b"\xa3\x00\x6bIFCCAD-CBOR")
        || bytes.starts_with(&[0x28, 0xB5, 0x2F, 0xFD])
        || bytes
            .strip_prefix(b"\xEF\xBB\xBF")
            .unwrap_or(bytes)
            .trim_ascii_start()
            .starts_with(b"{")
    {
        // IFCCAD JSON, plain CBOR or a framed CBOR envelope.
        "ifccad"
    } else {
        "dxf"
    }
}

pub use crate::entities::common::drawing_dir;

#[cfg(not(target_arch = "wasm32"))]
pub fn load_file(path: &Path) -> Result<Document, String> {
    load_file_with_progress(path, None).map(|outcome| outcome.document)
}

/// Opening a drawing by path is a desktop affair. In the browser a file
/// arrives through the page rather than from a filesystem the app can reach,
/// so there is nothing behind a path to open.
///
/// The function still exists there so the features that read a *second*
/// drawing — importing one as a block, taking layer standards from one — go on
/// compiling and say why they cannot run, instead of each having to know that
/// the web has no files.
#[cfg(target_arch = "wasm32")]
pub fn load_file(_path: &Path) -> Result<Document, String> {
    Err(crate::t!("Opening a drawing by path is not available in the browser.").into_owned())
}

/// Path-based reader with progress — native-only: on the web xrefs resolve
/// from the bytes registry (`io::xref::read_registered_outcome`), never a
/// filesystem path.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_file_with_progress(
    path: &Path,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> Result<document::ReadOutcome, String> {
    // Headless reads (--export, xrefs, imports) have no recovery prompt:
    // fall back to the recovery read as soon as the strict one fails.
    match load_file_for_open(path, progress.clone(), &OpenAttempt::Strict, false) {
        Ok(outcome) => Ok(outcome),
        Err(failure) if failure.recoverable => {
            let attempt = OpenAttempt::Recovery(failure.message, failure.read_stats);
            let mut outcome =
                load_file_for_open(path, progress, &attempt, false).map_err(|failure| failure.message)?;
            repair_drawing(&mut outcome.document);
            Ok(outcome)
        }
        Err(failure) => Err(failure.message),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_file_for_open(
    path: &Path,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
    attempt: &OpenAttempt,
    low_memory_viewing: bool,
) -> Result<document::ReadOutcome, OpenAttemptFailure> {
    let outcome = match attempt {
        OpenAttempt::Strict => {
            let outcome =
                read_file_attempt(path, progress, false, low_memory_viewing).map_err(|failure| OpenAttemptFailure {
                    message: failure.message,
                    read_stats: None,
                    recoverable: failure.recoverable,
                })?;
            if !outcome.stats.has_usable_drawing_data() {
                return Err(OpenAttemptFailure {
                    message: "initial read returned no source drawing records".to_string(),
                    read_stats: Some(outcome.stats),
                    recoverable: true,
                });
            }
            if outcome.stats.recovered()
                || outcome.stats.skipped_source_records > 0
                || !outcome.stats.stream_completed
            {
                let message = outcome
                    .stats
                    .diagnostics
                    .first()
                    .map(|diagnostic| diagnostic.message.clone())
                    .unwrap_or_else(|| {
                        "normal read detected recoverable drawing errors".to_string()
                    });
                return Err(OpenAttemptFailure {
                    message,
                    read_stats: Some(outcome.stats),
                    recoverable: true,
                });
            }
            outcome
        }
        OpenAttempt::Recovery(initial_error, initial_stats) => {
            let mut outcome =
                read_file_attempt(path, progress, true, low_memory_viewing).map_err(|failure| OpenAttemptFailure {
                    message: format!(
                        "initial read failed: {initial_error}; recovery read failed: {}",
                        failure.message
                    ),
                    read_stats: initial_stats.clone(),
                    recoverable: false,
                })?;
            if !outcome.stats.has_usable_drawing_data() {
                if let Some(initial_stats) = initial_stats.clone() {
                    merge_read_diagnostics(&mut outcome.stats, initial_stats);
                }
                return Err(OpenAttemptFailure {
                    message: format!(
                        "initial read failed: {initial_error}; recovery found no usable drawing data"
                    ),
                    read_stats: Some(outcome.stats),
                    recoverable: false,
                });
            }
            if initial_error.is_empty() {
                return finalize_loaded_outcome(path, outcome).map_err(OpenAttemptFailure::from);
            }
            outcome.document.notifications.notify(
                document::notification::NotificationType::Error,
                format!("Initial read failed; recovery mode continued: {initial_error}"),
            );
            document::push_read_diagnostic(
                &mut outcome.stats.diagnostics,
                document::ReadDiagnostic::new(
                    "strict-read-failed",
                    document::ReadStage::RecordStream,
                    initial_error.clone(),
                ),
            );
            outcome.stats.recovered_errors = outcome.stats.recovered_errors.saturating_add(1);
            if let Some(initial_stats) = initial_stats.clone() {
                merge_read_diagnostics(&mut outcome.stats, initial_stats);
            }
            outcome
        }
    };
    finalize_loaded_outcome(path, outcome).map_err(OpenAttemptFailure::from)
}

#[cfg(not(target_arch = "wasm32"))]
struct ReaderFailure {
    message: String,
    #[cfg(not(target_arch = "wasm32"))]
    recoverable: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl ReaderFailure {
    fn from_reader(error: document::DxfError) -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            recoverable: ocs_save::recoverable_reader_error(&error),
            message: error.to_string(),
        }
    }

    /// A DWG reader error. A read stopped by the decompression budget is
    /// terminal: a failsafe retry has the same budget and would only stop
    /// again or open a drawing with sections missing.
    fn from_dwg_reader(error: document::DxfError, file_len: u64) -> Self {
        if ocs_save::is_dwg_decompression_budget_error(&error) {
            Self::terminal(ocs_save::dwg_decompression_budget_message(file_len))
        } else {
            Self::from_reader(error)
        }
    }

    fn terminal(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            #[cfg(not(target_arch = "wasm32"))]
            recoverable: false,
        }
    }
}

pub fn merge_read_diagnostics(target: &mut document::ReadStats, source: document::ReadStats) {
    for diagnostic in source.diagnostics {
        if !target.diagnostics.contains(&diagnostic) {
            document::push_read_diagnostic(&mut target.diagnostics, diagnostic);
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub fn merge_read_stats(
    primary: Option<document::ReadStats>,
    fallback: Option<document::ReadStats>,
) -> Option<document::ReadStats> {
    match (primary, fallback) {
        (Some(mut primary), Some(fallback)) => {
            merge_read_diagnostics(&mut primary, fallback);
            Some(primary)
        }
        (Some(primary), None) => Some(primary),
        (None, fallback) => fallback,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_file_attempt(
    path: &Path,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
    failsafe: bool,
    low_memory_viewing: bool,
) -> Result<document::ReadOutcome, ReaderFailure> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    // A `.bak` backup or `.sv$` autosave holds a verbatim DWG/DXF copy — detect
    // the real format from the file's leading bytes, not the extension.
    let effective = if ext == "bak" || ext == "sv$" {
        sniff_dwg_or_dxf(path)
    } else {
        ext.clone()
    };

    match effective.as_str() {
        "dwg" | "dwt" | "dws" => read_dwg_path(path, progress, failsafe, low_memory_viewing),
        "dxf" => read_dxf_path(path, progress, failsafe),
        other => match ocs_save::external_format(other) {
            Some(format) => {
                use std::io::Read;
                let mut bytes = Vec::new();
                open_source(path)
                    .and_then(|mut file| file.read_to_end(&mut bytes))
                    .map_err(|e| ReaderFailure::terminal(e.to_string()))
                    .and_then(|_| {
                        ocs_save::read_external(format, &bytes).map_err(ReaderFailure::terminal)
                    })
            }
            None => Err(ReaderFailure::terminal(format!(
                "Unsupported file format: .{ext}"
            ))),
        },
    }
}

/// What the app does to a drawing's records it keeps in a form of its own:
/// the first hook after a DWG drawing is read (the drawing's records back to
/// the app's form), the second in the copy a DWG save writes (the app's form
/// to the drawing's records). Set once, at start.
static RECORD_HOOKS: std::sync::OnceLock<(fn(&mut Document), fn(&mut Document))> = std::sync::OnceLock::new();

/// Sets the hooks of [`RECORD_HOOKS`]: `load` after a DWG read, `save` before
/// a DWG write.
pub fn set_record_hooks(load: fn(&mut Document), save: fn(&mut Document)) {
    let _ = RECORD_HOOKS.set((load, save));
}

/// Runs the save hook of [`RECORD_HOOKS`] on a copy a DWG save writes.
fn save_records(doc: &mut Document) {
    if let Some((_, save)) = RECORD_HOOKS.get() {
        save(doc);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn finalize_loaded_outcome(
    path: &Path,
    mut outcome: document::ReadOutcome,
) -> Result<document::ReadOutcome, String> {
    let doc = &mut outcome.document;
    normalize_block_origins(doc);
    crate::entities::drawing_vars::trust_the_open_space(doc);
    ocs_session::annotative::sync_hatch_scales_to_default_context(doc);
    crate::entities::center_native::import(doc);
    materialize_missing_block_markers(doc);
    if outcome.stats.source_format == Some(document::SourceFormat::Dxf) {
        fix_dxf_layout_plot_settings(doc);
        fix_dxf_attribute_insertion(doc);
    }
    fix_viewport_status_flags(doc);
    fix_empty_layout_viewport_lists(doc);
    fix_double_placed_dimension_pictures(doc);
    crate::entities::table::restore_table_text_heights(doc);
    crate::entities::mtext::settle_linked_columns(doc);
    crate::entities::inverted_clip::mend_inverted_clips(doc);
    take_back_civil_proxies(doc);
    fix_current_style_names(doc);
    crate::entities::field::local_header_dates(doc);
    resolve_raster_image_paths(doc, path.parent());
    link_embedded_raster_pictures(doc);
    doc.source_path = Some(path.to_string_lossy().into_owned());
    crate::entities::civil::load_file_grids(doc, path);
    if outcome.stats.source_format == Some(document::SourceFormat::Dwg) {
        if let Some((load, _)) = RECORD_HOOKS.get() {
            load(doc);
        }
    }
    crate::text::sysfont::load_drawing_fonts(path.parent(), doc);
    // Opening is a field evaluation event (FIELDEVAL bit 1).
    crate::entities::field::update_fields(doc, 1, None);
    ocs_base::memory_trim::trim_soon();
    Ok(outcome)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_dwg_path(
    path: &Path,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
    failsafe: bool,
    low_memory_viewing: bool,
) -> Result<document::ReadOutcome, ReaderFailure> {
    // The decompression budget scales with the file. A file that changes
    // size mid-read keeps the budget taken here; an unreadable length falls
    // back to the budget's floor.
    let file_len = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let options = ocs_save::dwg_read_options(failsafe, file_len);
    let options = if low_memory_viewing {
        options.without_roundtrip_data()
    } else {
        options
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        // The memory-mapped read is the fast path, but a mapped file is read
        // through the page-fault handler: a file that shrinks while mapped
        // (a writer saving over it) or a cloud placeholder that cannot page
        // in raises an in-page exception the process cannot catch. Both are
        // ordinary I/O errors through plain reads, so anything that can
        // fault — or refuses to open under a third-party lock — falls back
        // to one in-memory snapshot read below. Managed mode always takes the
        // snapshot: it is read through the verified handle.
        if confined::work_folder().is_none() && !cloud_placeholder(path) {
            match document::acadrust::DwgReader::from_mmap(path).map(DwgReader::from) {
                Ok(mut reader) => {
                    reader.options = options.clone();
                    if let Some(progress) = &progress {
                        reader.set_progress_callback(progress.clone());
                    }
                    match reader.read_with_stats() {
                        Ok(outcome) => return Ok(outcome),
                        // The file shrank or became unreadable mid-parse;
                        // retry from a snapshot instead of reporting a bare
                        // I/O error.
                        Err(document::DxfError::Io(_)) => {}
                        Err(error) => return Err(ReaderFailure::from_dwg_reader(error, file_len)),
                    }
                }
                // Locked or unmappable: the snapshot read surfaces the real
                // error when the file genuinely cannot be read.
                Err(_) => {}
            }
        }
        let snapshot = read_drawing_snapshot(path).map_err(|error| {
            ReaderFailure::terminal(format!(
                "failed to open drawing (is it in use by another program?): {error}"
            ))
        })?;
        let mut reader = DwgReader::from_stream_with_options(snapshot, options);
        if let Some(progress) = progress {
            reader.set_progress_callback(progress);
        }
        reader
            .read_with_stats()
            .map_err(|error| ReaderFailure::from_dwg_reader(error, file_len))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut reader =
            DwgReader::from_file_with_options(path, options).map_err(ReaderFailure::from_reader)?;
        if let Some(progress) = progress {
            reader.set_progress_callback(progress);
        }
        reader.read_with_stats().map_err(ReaderFailure::from_reader)
    }
}

/// Windows cloud-placeholder files (OneDrive "Files On Demand" and similar)
/// page their bytes in on demand; faulting a placeholder through a memory map
/// can raise an in-page exception that kills the process. Plain reads hydrate
/// the file instead. Checks `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`,
/// `FILE_ATTRIBUTE_RECALL_ON_OPEN` and `FILE_ATTRIBUTE_OFFLINE`.
#[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
fn cloud_placeholder(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    std::fs::metadata(path)
        .map(|meta| {
            let attrs = meta.file_attributes();
            attrs
                & (FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
                != 0
        })
        .unwrap_or(false)
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
fn cloud_placeholder(_path: &Path) -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
enum DwgSnapshot {
    Memory(std::io::Cursor<Vec<u8>>),
    File(std::io::BufReader<std::fs::File>),
}

#[cfg(not(target_arch = "wasm32"))]
impl std::io::Read for DwgSnapshot {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Memory(buffer) => buffer.read(output),
            Self::File(file) => file.read(output),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::io::Seek for DwgSnapshot {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::Memory(buffer) => buffer.seek(pos),
            Self::File(file) => file.seek(pos),
        }
    }
}

/// Copy the drawing using a share mode that permits an atomic-save replacement
/// by another editor. A private disk snapshot keeps large fallback reads off
/// the heap and stays valid if the original file is replaced during decode.
#[cfg(not(target_arch = "wasm32"))]
fn read_drawing_snapshot(path: &Path) -> std::io::Result<DwgSnapshot> {
    use std::io::{Read, Seek};

    let mut source = open_source(path)?;
    const MAX_HEAP_SNAPSHOT_BYTES: u64 = 32 << 20;
    if source
        .metadata()
        .is_ok_and(|metadata| metadata.len() > MAX_HEAP_SNAPSHOT_BYTES)
    {
        // A temporary-volume failure should still allow the ordinary read.
        let snapshot = (|| -> std::io::Result<_> {
            let mut file = tempfile::tempfile()?;
            std::io::copy(&mut source, &mut file)?;
            file.rewind()?;
            Ok(file)
        })();
        match snapshot {
            Ok(file) => return Ok(DwgSnapshot::File(std::io::BufReader::new(file))),
            Err(_) => source.rewind()?,
        }
    }

    let mut bytes = Vec::new();
    source.read_to_end(&mut bytes)?;
    Ok(DwgSnapshot::Memory(std::io::Cursor::new(bytes)))
}

/// A DXF source that reports how far into the file its reader is. The DXF
/// reader streams the file and has no progress of its own; its section order
/// makes the byte position a fair measure of the work done.
#[cfg(not(target_arch = "wasm32"))]
struct CountedDxf<R> {
    source: R,
    at: u64,
    len: u64,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
}

/// The share of a DXF read (of 1000) that streaming the file takes; the
/// document is put together after the last byte.
#[cfg(not(target_arch = "wasm32"))]
const DXF_STREAM_SHARE: u64 = 750;

#[cfg(not(target_arch = "wasm32"))]
impl<R: std::io::Seek> CountedDxf<R> {
    fn new(mut source: R, progress: Option<Arc<dyn Fn(u16) + Send + Sync>>) -> std::io::Result<Self> {
        let len = source.seek(std::io::SeekFrom::End(0))?;
        source.rewind()?;
        Ok(Self { source, at: 0, len: len.max(1), progress })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl<R: std::io::Read> std::io::Read for CountedDxf<R> {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        let count = self.source.read(output)?;
        self.at += count as u64;
        if let Some(progress) = &self.progress {
            progress((self.at.min(self.len) * DXF_STREAM_SHARE / self.len) as u16);
        }
        Ok(count)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl<R: std::io::Seek> std::io::Seek for CountedDxf<R> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.at = self.source.seek(pos)?;
        Ok(self.at)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_dxf_path(
    path: &Path,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
    failsafe: bool,
) -> Result<document::ReadOutcome, ReaderFailure> {
    let config = DxfReaderConfiguration {
        failsafe,
        ..DxfReaderConfiguration::default()
    };
    // Managed mode reads through the verified handle, never by path.
    let managed = confined::work_folder().is_some();
    let opened = if managed {
        read_drawing_snapshot(path)
            .map_err(|error| ReaderFailure::terminal(error.to_string()))
            .and_then(|snapshot| {
                DxfReader::from_reader(snapshot).map_err(ReaderFailure::from_reader)
            })
    } else {
        std::fs::File::open(path)
            .and_then(|file| CountedDxf::new(file, progress))
            .map_err(document::DxfError::from)
            .and_then(DxfReader::from_reader)
            .map_err(ReaderFailure::from_reader)
    };
    match opened {
        Ok(reader) => {
            let mut outcome = reader
                .with_configuration(config)
                .read_with_stats()
                .map_err(ReaderFailure::from_reader)?;
            if !managed {
                outcome.document.source_path = Some(path.to_string_lossy().into_owned());
            }
            Ok(outcome)
        }
        Err(open_err) => {
            // Fall back to a shared-read snapshot when another editor holds
            // the DXF open (e.g. Windows sharing lock).
            let snapshot = read_drawing_snapshot(path).map_err(|_| open_err)?;
            DxfReader::from_reader(snapshot)
                .map_err(ReaderFailure::from_reader)?
                .with_configuration(config)
                .read_with_stats()
                .map_err(ReaderFailure::from_reader)
        }
    }
}

/// Canonicalise legacy block-table origins to the post-R10 representation:
/// block contents are local around zero and INSERT carries placement.
///
/// DWG exposes the legacy point on `BlockRecord::base_point`; DXF exposes it
/// on the structural BLOCK entity. Rendering, picking, exploding and nested
/// insertion can then share the ordinary zero-origin transform without each
/// path having to reinterpret this compatibility field.
pub fn normalize_block_origins(doc: &mut Document) {
    use document::types::Vector3;
    use document::EntityType;

    // Evaluated dynamic origins share coordinates with reference parameter
    // caches and authoring frames. Translating only their bodies would move
    // grips on reopen and change the next evaluation's coordinate basis.
    // Published owners: an unowned definition otherwise scans every object
    // per INSERT (minutes on a large drawing).
    let owners = crate::entities::dictionary_owners::DictionaryOwners::publish(doc);
    let mut dynamic_origins: std::collections::BTreeSet<_> = doc
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Insert(reference) => doc
                .dynamic_definition_for_insert(reference.common.handle)
                .filter(|definition| {
                    crate::entities::insert::block_base_point_parameter(doc, *definition).is_some()
                })
                .map(|_| reference.block_name.to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    for record in doc.block_records.iter() {
        if crate::entities::insert::block_base_point_parameter(doc, record.handle).is_some() {
            dynamic_origins.insert(record.name.to_ascii_lowercase());
        }
    }
    drop(owners);

    let blocks: Vec<_> = doc
        .block_records
        .iter()
        .filter_map(|record| {
            if dynamic_origins.contains(&record.name.to_ascii_lowercase()) {
                return None;
            }
            let marker_point = match doc.get_entity(record.block_entity_handle) {
                Some(EntityType::Block(block)) => block.base_point,
                _ => Vector3::ZERO,
            };
            let base_point = if marker_point.length() > 1e-12 {
                marker_point
            } else {
                record.base_point
            };
            (base_point.length() > 1e-12).then(|| {
                (
                    record.name.clone(),
                    record.block_entity_handle,
                    record.entity_handles.clone(),
                    base_point,
                )
            })
        })
        .collect();

    for (name, marker_handle, handles, base_point) in blocks {
        let offset = base_point * -1.0;
        for handle in handles {
            let Some(entity) = doc.get_entity_mut(handle) else {
                continue;
            };
            match entity {
                EntityType::Block(block) => block.base_point = Vector3::ZERO,
                EntityType::BlockEnd(_) => {}
                _ => crate::entities::insert::translate_member(entity, offset),
            }
        }
        if let Some(EntityType::Block(block)) = doc.get_entity_mut(marker_handle) {
            block.base_point = Vector3::ZERO;
        }
        if let Some(record) = doc.block_records.get_mut(&name) {
            record.base_point = Vector3::ZERO;
        }
        shift_reference_clips(doc, &name, offset);
    }
    place_dimension_pictures_in_world(doc);
}

/// An XCLIP boundary ends in its block's coordinates, so it follows the
/// block's contents when they move to a zero origin (#5201).
fn shift_reference_clips(doc: &mut Document, block: &str, offset: document::types::Vector3) {
    use document::objects::ObjectType;
    let entry = |doc: &Document, dict: document::types::Handle, key: &str| {
        let entries = match doc.objects.get(&dict)? {
            ObjectType::Dictionary(d) => &d.entries,
            ObjectType::DictionaryWithDefault(d) => &d.entries,
            _ => return None,
        };
        entries
            .iter()
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
            .map(|(_, h)| *h)
    };
    let filters: Vec<_> = doc
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Insert(insert)
                if insert.block_name.eq_ignore_ascii_case(block) =>
            {
                let xdict = insert.common.xdictionary_handle.filter(|h| !h.is_null())?;
                let filter = entry(doc, xdict, "ACAD_FILTER")?;
                entry(doc, filter, "SPATIAL")
            }
            _ => None,
        })
        .collect();
    for handle in filters {
        if let Some(ObjectType::SpatialFilter(filter)) = doc.objects.get_mut(&handle) {
            let m = &mut filter.inverse_block_transform.m;
            m[0][3] += offset.x;
            m[1][3] += offset.y;
            m[2][3] += offset.z;
        }
    }
}

/// The DXF section reader keeps BLOCK/ENDBLK marker identities on the block
/// record but never materializes the sentinel entities, so
/// `block_entity_handle`/`block_end_handle` dangle after every DXF load
/// (reopened baked `*D` dimension blocks hit this every time). Re-create any
/// missing sentinel so each record points at a real Block/BlockEnd again.
/// Idempotent: records whose markers already resolve (DWG loads, live docs)
/// are untouched. File handles are reused when still free so a repair +
/// resave stays handle-stable; otherwise a fresh handle is minted and the
/// record is pointed at it.
#[cfg(not(target_arch = "wasm32"))]
fn materialize_missing_block_markers(doc: &mut Document) {
    use document::entities::{Block, BlockEnd};
    use document::{EntityType, Handle};

    struct Work {
        name: String,
        record_handle: Handle,
        base_point: document::types::Vector3,
        block_handle: Handle,
        end_handle: Handle,
        need_block: bool,
        need_end: bool,
    }
    let work: Vec<Work> = doc
        .block_records
        .iter()
        .map(|record| Work {
            name: record.name.clone(),
            record_handle: record.handle,
            base_point: record.base_point,
            block_handle: record.block_entity_handle,
            end_handle: record.block_end_handle,
            need_block: !matches!(
                doc.get_entity(record.block_entity_handle),
                Some(EntityType::Block(_))
            ),
            need_end: !matches!(
                doc.get_entity(record.block_end_handle),
                Some(EntityType::BlockEnd(_))
            ),
        })
        .filter(|w| w.need_block || w.need_end)
        .collect();

    for w in work {
        if w.need_block {
            let mut marker = Block::new(&w.name, w.base_point);
            // Reuse the file handle only if nothing else claims it; an
            // explicit handle is respected by add_entity (bumping the counter
            // past it), otherwise a NULL handle mints a fresh one below.
            if !w.block_handle.is_null() && doc.get_entity(w.block_handle).is_none() {
                marker.common.handle = w.block_handle;
            }
            marker.common.owner_handle = w.record_handle;
            if let Ok(handle) = doc.add_entity(EntityType::Block(Box::new(marker))) {
                if handle != w.block_handle {
                    if let Some(record) = doc.block_records.get_mut(&w.name) {
                        record.block_entity_handle = handle;
                    }
                }
            }
        }
        if w.need_end {
            let mut marker = BlockEnd::new();
            if !w.end_handle.is_null() && doc.get_entity(w.end_handle).is_none() {
                marker.common.handle = w.end_handle;
            }
            marker.common.owner_handle = w.record_handle;
            if let Ok(handle) = doc.add_entity(EntityType::BlockEnd(marker)) {
                if handle != w.end_handle {
                    if let Some(record) = doc.block_records.get_mut(&w.name) {
                        record.block_end_handle = handle;
                    }
                }
            }
        }
    }
}

/// [`resolve_raster_image_paths`] for a drawing already open: an image
/// whose path was changed (a relative path set from the reference manager)
/// is resolved against the host drawing's folder before it is reloaded.
#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_image_references(doc: &mut Document, base_dir: Option<&Path>) {
    resolve_raster_entity_paths(doc, base_dir);
}

/// A RasterImage entity stores its file path on the linked ImageDefinition,
/// often as the original author's absolute path (e.g. a Windows / VMware share)
/// that doesn't exist on this machine. Resolve each image to a usable path:
/// the stored path if it exists, otherwise the same file name next to the
/// drawing — and write the result onto the entity so the renderer finds it.
/// Native-only: its callers resolve against a real folder; web images bind
/// through the name-keyed byte registry instead.
/// An image embedded by the raster toolset keeps its picture in the drawing
/// as CCITT Group 4 rows. Each picture found is registered as an in-memory
/// TIFF under the embedded copy's own name, and the image draws from it. An
/// online map captured as a picture goes the same way, as a PNG.
fn link_embedded_raster_pictures(doc: &mut Document) {
    use document::objects::ObjectType;
    use document::EntityType;

    let links: Vec<(document::Handle, String)> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::RasterImage(img) if img.stored_class.is_some() && img.file_path.trim().is_empty() => Some(img),
            _ => None,
        })
        .filter_map(|img| {
            let ObjectType::Raster(definition) = doc.objects.get(&img.definition_handle?)? else {
                return None;
            };
            let name = definition.embedded_image_definition()?.name;
            let picture = doc.embedded_image_picture(img)?;
            let key = format!("{name}.tif");
            ocs_model::media::image_source::register_source(&key, Arc::new(group4_tiff(&picture)));
            Some((img.common.handle, key))
        })
        .collect();
    // An online map's pixels are in its own record: a picture without a file.
    let maps = doc.entities().filter_map(|e| {
        let EntityType::RasterImage(img) = e else { return None };
        let map = img.stored_class.as_ref()?.online_map.as_ref()?;
        let mut png = Vec::new();
        image::write_buffer_with_format(
            &mut std::io::Cursor::new(&mut png),
            &map.pixels,
            img.size.x as u32,
            img.size.y as u32,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .ok()?;
        let content = {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut hasher = DefaultHasher::new();
            map.pixels.hash(&mut hasher);
            hasher.finish()
        };
        let key = format!("online-map-{content:016x}.png");
        ocs_model::media::image_source::register_source(&key, Arc::new(png));
        Some((img.common.handle, key))
    });
    let links: Vec<_> = links.into_iter().chain(maps).collect();
    // Mutable access drops the verbatim record; the image re-encodes to the
    // same bytes.
    for (handle, key) in links {
        if let Some(EntityType::RasterImage(img)) = doc.get_entity_mut(handle) {
            img.file_path = key;
        }
    }
}

/// A one-strip bilevel TIFF holding `picture`'s Group 4 rows as stored
/// (white is zero).
fn group4_tiff(picture: &document::classes::raster::EmbeddedBilevelPicture) -> Vec<u8> {
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const TAGS: u16 = 9;
    let data_start = 8 + 2 + 12 * u32::from(TAGS) + 4;
    let tags: [(u16, u16, u32); TAGS as usize] = [
        (256, LONG, picture.width),
        (257, LONG, picture.height),
        (258, SHORT, 1),
        (259, SHORT, 4),
        (262, SHORT, 0),
        (273, LONG, data_start),
        (277, SHORT, 1),
        (278, LONG, picture.height),
        (279, LONG, picture.group4.len() as u32),
    ];
    let mut tiff = Vec::with_capacity(data_start as usize + picture.group4.len());
    tiff.extend_from_slice(b"II*\0");
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&TAGS.to_le_bytes());
    for (tag, kind, value) in tags {
        tiff.extend_from_slice(&tag.to_le_bytes());
        tiff.extend_from_slice(&kind.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        if kind == SHORT {
            tiff.extend_from_slice(&(value as u16).to_le_bytes());
            tiff.extend_from_slice(&[0, 0]);
        } else {
            tiff.extend_from_slice(&value.to_le_bytes());
        }
    }
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(&picture.group4);
    tiff
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_raster_image_paths(doc: &mut Document, base_dir: Option<&Path>) {
    use document::objects::ObjectType;

    resolve_raster_entity_paths(doc, base_dir);

    // Underlay definitions (PDF/DWF/DGN) store their file the same way raster
    // images do — resolve them with the same fallbacks so a drawing shipped
    // next to its PDF finds it even when the stored relative path is stale.
    for o in doc.objects.values_mut() {
        if let ObjectType::UnderlayDefinition(def) = o {
            // A path on a server that is not allowed stays as it is: a file of
            // the same name beside the drawing must not replace it.
            if def.file_path.trim().is_empty() || !crate::servers::allowed(&def.file_path) {
                continue;
            }
            if let Some(resolved) = resolve_image_file(&def.file_path, base_dir) {
                def.file_path = resolved;
            }
        }
    }
}

/// Each raster image entity's draw path, resolved from its own path or its
/// definition's. Only the entity is written: the definition keeps the path
/// as stored, so a relative path set from the reference manager is saved as
/// typed. Underlay definitions are left as they are.
#[cfg(not(target_arch = "wasm32"))]
fn resolve_raster_entity_paths(doc: &mut Document, base_dir: Option<&Path>) {
    use document::objects::ObjectType;
    use document::EntityType;
    use std::collections::HashMap;

    let defs: HashMap<document::Handle, String> = doc
        .objects
        .iter()
        .filter_map(|(h, o)| match o {
            ObjectType::ImageDefinition(d) => Some((*h, d.file_name.clone())),
            _ => None,
        })
        .collect();

    // Mutable access drops an entity's verbatim record, so only images whose
    // path actually changes are touched; the rest of the drawing stays raw.
    let updates: Vec<(document::Handle, String)> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::RasterImage(img) => Some(img),
            _ => None,
        })
        .filter_map(|img| {
            let raw = if !img.file_path.trim().is_empty() {
                img.file_path.clone()
            } else {
                img.definition_handle
                    .and_then(|h| defs.get(&h).cloned())
                    .unwrap_or_default()
            };
            if raw.trim().is_empty() {
                return None;
            }
            // Fall back to the stored path so the renderer can at least try it.
            let path = resolve_image_file(&raw, base_dir).unwrap_or(raw);
            (path != img.file_path).then_some((img.common.handle, path))
        })
        .collect();
    for (handle, path) in updates {
        if let Some(EntityType::RasterImage(img)) = doc.get_entity_mut(handle) {
            img.file_path = path;
        }
    }
}

pub use crate::paths::resolve_image_file;

// ── Save ──────────────────────────────────────────────────────────────────

pub const DEFAULT_SAVE_FORMAT: &str = "DWG 2018";

pub const SAVE_FORMAT_OPTIONS: &[&str] = &[
    "DWG 2018", "DWG 2013", "DWG 2010", "DWG 2007", "DWG 2004", "DWG 2000", "DWG R14", "DXF 2018",
    "DXF 2013", "DXF 2010", "DXF 2007", "DXF 2004", "DXF 2000", "DXF R14", "DWT 2018", "DWS 2018",
];

fn save_formats() -> impl Iterator<Item = &'static str> {
    let converters = ocs_save::external_formats()
        .iter()
        .map(|format| ocs_save::external_format_label(*format));
    SAVE_FORMAT_OPTIONS.iter().copied().chain(converters)
}

/// The Save As format list: the DWG/DXF targets, then each listed converter.
pub fn save_format_options() -> Vec<String> {
    save_formats().map(str::to_string).collect()
}

/// The formats a new drawing can be saved in by default: the Save As list
/// without the template.
pub fn drawing_save_formats() -> Vec<&'static str> {
    save_formats().filter(|format| !format.starts_with("DWT") && !format.starts_with("DWS")).collect()
}

pub fn canonical_save_format(format: &str) -> &'static str {
    known_save_format(format).unwrap_or(DEFAULT_SAVE_FORMAT)
}

/// The format of this name as the lists write it; none when no format has it.
pub fn known_save_format(format: &str) -> Option<&'static str> {
    if let Some(converter) = ocs_save::external_format_by_label(format) {
        return Some(ocs_save::external_format_label(converter));
    }
    SAVE_FORMAT_OPTIONS
        .iter()
        .copied()
        .find(|candidate| candidate.eq_ignore_ascii_case(format))
}

/// The name of the drawing that a recovery copy was written for: `plan.dxf`
/// for `plan.dxf.0a1b2c3d.ocs-recovered.sv$`, or without the number, as earlier
/// versions named it. The copy itself can be a DWG.
fn copied_drawing(path: &Path) -> Option<&Path> {
    let name = path.file_name()?.to_str()?;
    let name = name
        .strip_suffix(".ocs-autosave.sv$")
        .or_else(|| name.strip_suffix(".ocs-recovered.sv$"))?;
    let drawing = match name.rsplit_once('.') {
        Some((drawing, number))
            if number.len() == 8 && number.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            drawing
        }
        _ => name,
    };
    Some(Path::new(drawing)).filter(|drawing| drawing.extension().is_some())
}

pub fn source_is_dxf(path: Option<&Path>, document: &Document) -> bool {
    if let Some(drawing) = path.and_then(copied_drawing) {
        return source_is_dxf(Some(drawing), document);
    }
    match path
        .and_then(Path::extension)
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("dxf") => true,
        Some("dwg") => false,
        // A converter's own file is neither; it is not read as DXF.
        Some(extension) if ocs_save::external_format(extension).is_some() => false,
        _ => document.dwg_source_version.is_none(),
    }
}

/// Whether the drawing opened from or saved to `path` is an IFCCAD drawing. A
/// recovery copy names its drawing. A backup hides the format behind its
/// extension; one read from IFCCAD has a session with what it was read from.
pub fn source_is_ifccad(path: Option<&Path>, session: Option<&ocs_save::IfccadSession>) -> bool {
    if let Some(drawing) = path.and_then(copied_drawing) {
        return source_is_ifccad(Some(drawing), session);
    }
    match path.and_then(Path::extension).and_then(|extension| extension.to_str()) {
        Some(extension)
            if extension.eq_ignore_ascii_case("sv$") || extension.eq_ignore_ascii_case("bak") =>
        {
            session.is_some_and(ocs_save::IfccadSession::has_native_context)
        }
        Some(extension) => ocs_save::is_ifccad_extension(extension),
        None => false,
    }
}

/// How to write the recovery copy of a drawing.
pub struct RecoveryCopy {
    pub ext: &'static str,
    /// The copy itself, when finding its format out already made it.
    bytes: Option<Vec<u8>>,
    /// What the copy misses, when no format holds the whole drawing.
    pub incomplete: Option<String>,
}

/// The recovery copy of `document`, opened from or saved to `path`: in the
/// format of that file, or as DWG when that format would lose something and a
/// DWG does not: after a crash nobody can be asked what may go. A drawing
/// without a file goes as DWG. IFCCAD goes in its binary form, which writes
/// fastest.
pub fn recovery_copy(
    path: Option<&Path>,
    document: &Document,
    version: document::DxfVersion,
    session: Option<&ocs_save::IfccadSession>,
) -> Result<RecoveryCopy, String> {
    let dwg_loss = || {
        if let Some(Err(error)) = session.map(|session| session.check_destination(document, "dwg")) {
            return Some(error);
        }
        (!ocs_save::dwg_holds_all(document, version))
            .then(|| "objects that a DWG of this version cannot store".to_string())
    };
    let copy = |ext, incomplete| RecoveryCopy { ext, bytes: None, incomplete };
    if source_is_ifccad(path, session) {
        let format = ocs_save::external_format("cbor").ok_or("IFCCAD is unavailable")?;
        let write = |allow_loss| {
            ocs_save::write_external_for_edit(document, format, allow_loss, session)
        };
        let (bytes, incomplete) = match write(false) {
            Ok(bytes) => (bytes, None),
            Err(_) if dwg_loss().is_none() => return Ok(copy("dwg", None)),
            Err(loss) => (write(true)?, Some(loss)),
        };
        return Ok(RecoveryCopy { ext: "cbor", bytes: Some(bytes), incomplete });
    }
    let dwg_loss = dwg_loss();
    if path.is_some() && source_is_dxf(path, document) {
        let whole = ocs_save::records_lost_in_dxf(document, version).is_empty();
        if whole || dwg_loss.is_some() {
            let loss = (!whole).then(|| "objects that a DXF cannot store".to_string());
            return Ok(copy("dxf", loss));
        }
    }
    Ok(copy("dwg", dwg_loss))
}

/// The message for a recovery copy that misses something.
fn incomplete_recovery_copy(loss: &str) -> String {
    format!("the recovery copy is incomplete, save the drawing itself ({loss})")
}

/// Parse a format string like "DWG 2013" or "DXF 2007" into
/// `(extension, DxfVersion)`.  Falls back to ("dwg", AC1032) for unknown strings.
pub fn parse_save_format(format: &str) -> (&'static str, document::DxfVersion) {
    // A converter writes its own format; the DXF version does not apply.
    if let Some(converter) = ocs_save::external_format_by_label(format) {
        let ext = converter.extensions().first().copied().unwrap_or("dwg");
        return (ext, document::DxfVersion::AC1032);
    }
    use document::DxfVersion;
    let f = format.to_ascii_uppercase();
    let is_dxf = f.starts_with("DXF");
    // A drawing template (.dwt) is a DWG under another extension (#1635).
    let ext = if is_dxf {
        "dxf"
    } else if f.starts_with("DWT") {
        "dwt"
    } else if f.starts_with("DWS") {
        "dws"
    } else {
        "dwg"
    };
    let version = if f.contains("2013") {
        DxfVersion::AC1027
    } else if f.contains("2010") {
        DxfVersion::AC1024
    } else if f.contains("2007") {
        DxfVersion::AC1021
    } else if f.contains("2004") {
        DxfVersion::AC1018
    } else if f.contains("2000") {
        DxfVersion::AC1015
    } else if f.contains("R14") {
        DxfVersion::AC1014
    } else {
        DxfVersion::AC1032
    }; // 2018
    (ext, version)
}

/// Parse an explicit automation/CLI target version without silently falling
/// back to a newer format. Accepts either release names (`R14`, `2000`, …)
/// or their DXF codes (`AC1014`, `AC1015`, …).
pub fn parse_target_version(value: &str) -> Result<document::DxfVersion, String> {
    use document::DxfVersion;
    match value.trim().to_ascii_uppercase().as_str() {
        "R14" | "14" | "AC1014" => Ok(DxfVersion::AC1014),
        "2000" | "AC1015" => Ok(DxfVersion::AC1015),
        "2004" | "AC1018" => Ok(DxfVersion::AC1018),
        "2007" | "AC1021" => Ok(DxfVersion::AC1021),
        "2010" | "AC1024" => Ok(DxfVersion::AC1024),
        "2013" | "AC1027" => Ok(DxfVersion::AC1027),
        "2018" | "AC1032" => Ok(DxfVersion::AC1032),
        _ => Err(format!(
            "unsupported target version {value:?}; use R14, 2000, 2004, 2007, 2010, 2013 or 2018"
        )),
    }
}

/// Reverse of [`parse_save_format`]: the Save-dialog format string for a
/// version + DXF/DWG choice (e.g. `AC1018, is_dxf=false` -> `"DWG 2004"`).
/// Used to default the Save-As dropdown to the loaded file's version so a
/// round-trip preserves it instead of silently offering "DWG 2018".
pub fn format_for_version(version: document::DxfVersion, is_dxf: bool) -> String {
    use document::DxfVersion::*;
    let year = match version {
        AC1032 => "2018",
        AC1027 => "2013",
        AC1024 => "2010",
        AC1021 => "2007",
        AC1018 => "2004",
        AC1015 => "2000",
        AC1014 => "R14",
        _ => "2018",
    };
    format!("{} {}", if is_dxf { "DXF" } else { "DWG" }, year)
}

/// Drawing properties (`SummaryInfo`, the DWGPROPS dialog) that saving to
/// `version` would silently drop. DWG R2000 and older write no SummaryInfo
/// section at all; DXF R2000 and older write no `$TITLE`…`$CUSTOMPROPERTY`
/// header variables. The hyperlink base (summary value, else
/// `header_hyperlink_base`) has its own place: DXF `$HYPERLINKBASE` from R2000
/// and the DWG R2000 header copy, so it is lost by DXF R14 and older, by DWG
/// R14 and older, and by DWG R2000 only when the header copy is empty.
/// Counts the filled-in fields plus every custom property; `0` means the save
/// loses nothing. "Last saved by" is not counted: it is stamped, not authored,
/// and would otherwise ask on every save of a drawing nobody filled in.
pub fn drawing_properties_lost_on_save(
    info: &document::document::SummaryInfo,
    header_hyperlink_base: &str,
    version: document::DxfVersion,
    is_dxf: bool,
) -> usize {
    if version >= document::DxfVersion::AC1018 {
        return 0;
    }
    let mut lost = [
        &info.title,
        &info.subject,
        &info.author,
        &info.keywords,
        &info.comments,
        &info.revision_number,
    ]
    .iter()
    .filter(|value| !value.is_empty())
    .count()
        + info.custom_properties.len();
    let base_lost = if info.hyperlink_base.is_empty() && header_hyperlink_base.is_empty() {
        false
    } else if version < document::DxfVersion::AC1015 {
        true
    } else {
        !is_dxf && header_hyperlink_base.is_empty()
    };
    lost += usize::from(base_lost);
    lost
}

/// Count of unsupported "raw passthrough" objects/entities — AEC / application
/// objects with no native representation, kept only as verbatim source-version
/// bytes — that would be DROPPED when saving `doc` to `target_version` (or to
/// DXF). Returns 0 for a same-version DWG save, where they round-trip verbatim.
/// Used to warn the user before a lossy Save-As.
///
/// Also counts binary proxies losing text in pre-2007 DXF output and
/// OLE2FRAMEs read from a file whose embedded compound file was
/// changed: the writer then rebuilds it, and other DWG readers can reject the
/// rebuilt object and drop the frame (#2862), whatever the target.
pub fn dropped_on_save_count(
    doc: &document::Document,
    target_version: document::DxfVersion,
    is_dxf: bool,
) -> usize {
    dropped_on_save(doc, target_version, is_dxf).len()
}

/// A record a save leaves out: its type, as its class names it, and its handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedRecord {
    pub kind: String,
    pub handle: document::Handle,
}

impl std::fmt::Display for DroppedRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {:X}", self.kind, self.handle.value())
    }
}

/// The records [`dropped_on_save_count`] counts.
pub fn dropped_on_save(
    doc: &document::Document,
    target_version: document::DxfVersion,
    is_dxf: bool,
) -> Vec<DroppedRecord> {
    let named = |records: Vec<(&str, document::Handle)>| -> Vec<DroppedRecord> {
        records
            .into_iter()
            .map(|(kind, handle)| DroppedRecord { kind: kind.to_owned(), handle })
            .collect()
    };
    let rebuilt_ole = doc
        .entities()
        .filter(|entity| is_rebuilt_ole(entity))
        .map(|entity| ("OLE2FRAME", entity.common().handle))
        .collect();
    let mut dropped = if is_dxf {
        named(ocs_save::records_lost_in_dxf(doc, target_version))
    } else if doc.dwg_source_version == Some(target_version) {
        Vec::new()
    } else {
        let mut dropped = named(ocs_save::records_lost_in_dwg(doc, target_version));
        if !dropped.is_empty() {
            // Toolset records take the form of the version when their class is known.
            let mut converted = doc.clone();
            converted.version = writable_version(target_version);
            convert_toolset_records(&mut converted);
            dropped = named(ocs_save::records_lost_in_dwg(&converted, target_version));
        }
        dropped
    };
    // A proxy can survive a pre-2007 DXF conversion but lose its separate
    // text stream. Include the affected handles in all save and export checks.
    if is_dxf && writable_version(target_version) < document::DxfVersion::AC1021 {
        use document::entities::ExtendedEntityData;
        use document::objects::ObjectType;
        let mut seen: std::collections::HashSet<_> = dropped.iter().map(|r| r.handle).collect();
        let entities = doc.entities().filter_map(|entity| match entity {
            document::EntityType::Extended(ext)
                if matches!(&ext.data, ExtendedEntityData::Proxy(p)
                    if !p.from_dxf && p.text_payload.bit_count > 0) => Some(ext.common.handle),
            _ => None,
        });
        let objects = doc.objects.iter().filter_map(|(handle, object)| match object {
            ObjectType::ProxyObject(p) if !p.from_dxf && p.text_payload.bit_count > 0 => Some(*handle),
            _ => None,
        });
        for handle in entities.chain(objects) {
            if seen.insert(handle) {
                dropped.push(DroppedRecord { kind: "proxy text".to_owned(), handle });
            }
        }
    }
    dropped.extend(named(rebuilt_ole));
    // An R12 DWG has no object dictionary. The check is outside the
    // same-version case above: templates made in an R12 drawing are lost too.
    if !is_dxf && target_version == document::DxfVersion::AC1009 {
        if let Some(handle) = ocs_session::view_templates::templates_record(doc) {
            dropped.push(DroppedRecord {
                kind: VIEW_TEMPLATES.to_owned(),
                handle,
            });
        }
    }
    dropped.sort_by_key(|record| record.handle.value());
    dropped
}

/// Stores the toolset records of `doc` as its version has them. The ones that
/// cannot be stay as they are, and are dropped by the save.
fn convert_toolset_records(doc: &mut document::Document) {
    let _ = document::classes::aec::convert_native_records(doc);
}

fn is_rebuilt_ole(entity: &document::EntityType) -> bool {
    matches!(entity, document::EntityType::Ole2Frame(ole) if ole.rewrites_source_storage())
}

/// What [`dropped_on_save_count`] counts for a save as DXF, one line per type
/// of object: an older DXF, for one, has no place for civil objects.
pub fn dropped_on_dxf_save(
    doc: &document::Document,
    version: document::DxfVersion,
) -> Vec<String> {
    dropped_by_type(&dropped_on_save(doc, version, true))
}

/// The kind of the [`DroppedRecord`] of the view templates.
const VIEW_TEMPLATES: &str = "view templates";

fn view_templates_loss() -> String {
    crate::t!("view templates (R12 files cannot store them)").into_owned()
}

/// The warning for view templates when the next DXF save to `path` writes R12.
/// Only the version option does that ([`set_dxf_save_options`]): without it, a
/// drawing read from R12 is written as R13, which keeps them.
pub fn view_templates_lost_in_r12_dxf(doc: &document::Document, path: &Path) -> Option<String> {
    let pending = DXF_SAVE_OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
    let r12 = pending
        .iter()
        .any(|(p, options)| p == path && options.version == Some(document::DxfVersion::AC1009));
    (r12 && ocs_session::view_templates::has_templates(doc)).then(view_templates_loss)
}

/// One line per type of the records a save leaves out.
pub fn dropped_by_type(records: &[DroppedRecord]) -> Vec<String> {
    let mut types = std::collections::BTreeMap::<&str, usize>::new();
    for record in records {
        *types.entry(&record.kind).or_default() += 1;
    }
    types
        .into_iter()
        .map(|(name, count)| {
            if name == "proxy text" {
                crate::tf!("text in {count} proxy record(s)").into_owned()
            } else if name == VIEW_TEMPLATES {
                view_templates_loss()
            } else {
                crate::tf!("{count} {name} object(s)").into_owned()
            }
        })
        .collect()
}

/// MTEXT data the pinned codec's writer has no place for in an older target.
/// DWG 2018 keeps all of it; DXF keeps all but columns before R2007, the
/// first format that stores MTEXT columns. The table is pinned against the
/// writer by `mtext_save_loss_tests`, so a codec change fails a test instead
/// of silently making this warning wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MTextTargetLoss {
    /// Column type, count, width, gutter, flow and per-column heights.
    Columns,
    /// A defined box height (`rectangle_height`).
    BoxHeight,
    /// Background mask flags, colour, border scale and transparency.
    Background,
    /// A non-default line spacing factor or style.
    LineSpacing,
}

impl MTextTargetLoss {
    pub const ALL: [Self; 4] = [
        Self::Columns,
        Self::BoxHeight,
        Self::Background,
        Self::LineSpacing,
    ];

    pub fn lost_in(self, version: document::DxfVersion, is_dxf: bool) -> bool {
        use document::DxfVersion::*;
        match self {
            // R2007 to R2013 DWG keeps them in the text's xdata.
            Self::Columns => version < AC1021,
            _ if is_dxf => false,
            Self::BoxHeight => version < AC1021,
            Self::Background => version < AC1018,
            Self::LineSpacing => version < AC1015,
        }
    }

    pub fn carried_by(self, t: &document::entities::MText) -> bool {
        let default = document::entities::MText::default();
        match self {
            // Width, gutter and flow outlive a switch back to no columns;
            // the writers store none of them without a column type either.
            Self::Columns => t.column_data.column_type != 0,
            Self::BoxHeight => t.rectangle_height.is_some(),
            Self::Background => {
                t.background_fill_flags != default.background_fill_flags
                    || t.background_scale != default.background_scale
                    || t.background_color != default.background_color
                    || t.background_transparency != default.background_transparency
            }
            Self::LineSpacing => {
                t.line_spacing_factor != default.line_spacing_factor
                    || t.line_spacing_style != default.line_spacing_style
            }
        }
    }

    /// Stable machine-readable name for automation replies.
    pub fn key(self) -> &'static str {
        match self {
            Self::Columns => "columns",
            Self::BoxHeight => "box_height",
            Self::Background => "background",
            Self::LineSpacing => "line_spacing",
        }
    }

    pub fn message(self, count: usize) -> String {
        match self {
            Self::Columns => crate::tf!("{count} MTEXT object(s): column layout"),
            Self::BoxHeight => crate::tf!("{count} MTEXT object(s): defined box height"),
            Self::Background => crate::tf!("{count} MTEXT object(s): background mask"),
            Self::LineSpacing => crate::tf!("{count} MTEXT object(s): line spacing"),
        }
        .into_owned()
    }
}

/// The warning for review notes when `ext` at `version` has no multiline
/// attribute, which is only DXF R14: the writer then keeps each conversation as a single-line
/// attribute, its line breaks as paragraph codes, which other programs show
/// on one line. DWG keeps them at every version (before 2018 as one
/// attribute per line plus an `ACAD_MLATT` record, as other programs
/// down-save them), DXF from 2000. Pinned by `review_note_save_loss_tests`.
pub fn review_note_losses_on_save(
    doc: &document::Document,
    ext: &str,
    version: document::DxfVersion,
) -> Option<String> {
    if ext != "dxf" || version >= document::DxfVersion::AC1015 {
        return None;
    }
    let (_, block) = ocs_session::review_notes::note_block(doc)?;
    let count = doc
        .entities()
        .filter(|e| matches!(e, document::EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case(&block)))
        .count();
    (count > 0).then(|| crate::tr!("review-note-dialog", "save-loss", count = count.to_string()))
}

/// How many MTEXT objects, in any space or block definition, would lose each
/// [`MTextTargetLoss`] when written as a `target_version` DWG or DXF.
pub fn mtext_losses_on_save(
    doc: &document::Document,
    target_version: document::DxfVersion,
    is_dxf: bool,
) -> Vec<(MTextTargetLoss, usize)> {
    MTextTargetLoss::ALL
        .into_iter()
        .filter(|loss| loss.lost_in(target_version, is_dxf))
        .filter_map(|loss| {
            let count = doc
                .entities()
                .filter(|e| matches!(e, document::EntityType::MText(t) if loss.carried_by(t)))
                .count();
            (count > 0).then_some((loss, count))
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn stable_sha256_file(
    path: &Path,
    initial: Option<&crate::io::edit_lock::FileFingerprint>,
) -> Option<String> {
    let initial = initial?;
    let before = crate::io::edit_lock::FileFingerprint::capture(path).ok()?;
    if &before != initial {
        return None;
    }
    let digest = crate::io::recovery::sha256_file(path).ok()?;
    let after = crate::io::edit_lock::FileFingerprint::capture(path).ok()?;
    (after == before).then_some(digest)
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub enum OpenAttempt {
    Strict,
    /// The strict read's error, empty when recovery was asked for at once.
    Recovery(String, Option<document::ReadStats>),
}

#[cfg(not(target_arch = "wasm32"))]
pub struct OpenAttemptFailure {
    pub message: String,
    pub read_stats: Option<document::ReadStats>,
    pub recoverable: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl From<String> for OpenAttemptFailure {
    fn from(message: String) -> Self {
        Self {
            message,
            read_stats: None,
            recoverable: false,
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod dxf_xref_layer_tests;
#[cfg(test)]
mod last_used_sheet_tests;
#[cfg(test)]
mod mtext_save_loss_tests;
#[cfg(test)]
mod review_note_save_loss_tests;
#[cfg(test)]
mod view_template_save_loss_tests;

mod backup;
pub use backup::{backup_folder, set_backup_folder, write_backup};
pub use crate::entities::drawing_vars::{drawing_variable, set_drawing_variable};
use crate::entities::drawing_vars::give_paper_space_to_last_layout;
pub use crate::entities::drawing_vars::{saved_active_layout, set_saved_active_layout};

/// Structured native-save failure. The UI needs the OS error category after
/// the worker completes so file-sharing violations can offer recovery actions
/// instead of being flattened into an opaque command-line string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFailure {
    pub message: String,
    pub file_in_use: bool,
    pub externally_modified: bool,
}

impl SaveFailure {
    pub fn other(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            file_in_use: false,
            externally_modified: false,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn file_in_use(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            file_in_use: true,
            externally_modified: false,
        }
    }

    fn replacing(path: &Path, error: std::io::Error) -> Self {
        Self {
            message: format!("replace {}: {error}", path.display()),
            file_in_use: replace_error_is_file_in_use(&error),
            externally_modified: false,
        }
    }

    fn externally_modified(path: &Path) -> Self {
        Self {
            message: format!("{} changed on disk after it was opened", path.display()),
            file_in_use: false,
            externally_modified: true,
        }
    }
}

impl std::fmt::Display for SaveFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SaveFailure {}

const SUPPORTED_SAVE_FORMATS: &str = ".dwg, .dxf, .dwt, .dws";

fn save_extension(path: &Path) -> String {
    path.extension()
        .map(|value| value.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Whether a drawing can be written under the name of `path`: it ends in the
/// extension of a format the program saves.
pub fn names_save_format(path: &Path) -> bool {
    let extension = save_extension(path);
    matches!(extension.as_str(), "dwg" | "dxf" | "dwt" | "dws" | "sv$")
        || ocs_save::external_format(&extension).is_some()
}

fn validate_save_extension(path: &Path) -> Result<(), SaveFailure> {
    if names_save_format(path) {
        return Ok(());
    }

    let extension = save_extension(path);
    let requested = if extension.is_empty() {
        "<none>".to_string()
    } else {
        format!(".{extension}")
    };
    Err(SaveFailure::other(format!(
        "unsupported output format {requested}; supported formats: {SUPPORTED_SAVE_FORMATS}"
    )))
}

fn replace_error_is_file_in_use(error: &std::io::Error) -> bool {
    #[cfg(target_os = "windows")]
    {
        // ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION. ReplaceFileW returns
        // 32 for the common case where AutoCAD holds the DWG open (#498).
        windows_replace_error_is_file_in_use(error.raw_os_error())
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Advisory locks normally do not block rename on Unix, but filesystems
        // may still report EBUSY or ETXTBSY for an active destination.
        matches!(error.raw_os_error(), Some(16 | 26))
    }
}

#[cfg(any(target_os = "windows", test))]
fn windows_replace_error_is_file_in_use(raw_os_error: Option<i32>) -> bool {
    matches!(raw_os_error, Some(32 | 33))
}

#[cfg(test)]
mod save_failure_tests {
    use super::{save_as_version, windows_replace_error_is_file_in_use};

    /// A recovery copy (`.sv$`) and a backup (`.bak`) with a cut end or a
    /// changed byte give a drawing or an error, not a panic.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn damaged_recovery_copies_open_without_a_panic() {
        let folder = std::env::temp_dir().join(format!("ocs-damaged-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut doc = document::Document::new();
        let _ = doc.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(10.0, 5.0, 0.0),
            ),
        ));
        let mut cases = 0;
        for (drawing, copy) in [("plan.dxf", "plan.sv$"), ("plan.dwg", "plan.bak")] {
            let drawing = folder.join(drawing);
            save_as_version(&doc, &drawing, document::DxfVersion::AC1032).unwrap();
            let bytes = std::fs::read(&drawing).unwrap();
            let copy = folder.join(copy);
            std::fs::write(&copy, &bytes).unwrap();
            assert!(super::load_file(&copy).is_ok(), "the whole copy opens");
            let mut check = |damaged: &[u8]| {
                cases += 1;
                std::fs::write(&copy, damaged).unwrap();
                let _ = super::load_file(&copy);
            };
            let step = bytes.len() / 150;
            for end in (0..bytes.len()).step_by(step) {
                check(&bytes[..end]);
            }
            let mut damaged = bytes.clone();
            for at in (0..bytes.len()).step_by(step) {
                for value in [0x00, 0xFF, bytes[at] ^ 0x80] {
                    damaged[at] = value;
                    check(&damaged);
                }
                damaged[at] = bytes[at];
            }
        }
        assert!(cases > 1_000, "{cases} damaged copies");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn issue_498_recognizes_windows_file_sharing_errors() {
        assert!(windows_replace_error_is_file_in_use(Some(32)));
        assert!(windows_replace_error_is_file_in_use(Some(33)));
        assert!(!windows_replace_error_is_file_in_use(Some(5)));
        assert!(!windows_replace_error_is_file_in_use(None));
    }

    #[test]
    fn unsupported_output_extension_is_rejected_before_write() {
        let path = std::env::temp_dir().join(format!(
            "ocs_unsupported_export_{}_{}.pdf",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        let error = save_as_version(
            &document::Document::new(),
            &path,
            document::DxfVersion::AC1032,
        )
        .unwrap_err();

        assert_eq!(
            error,
            "unsupported output format .pdf; supported formats: .dwg, .dxf, .dwt, .dws"
        );
        assert!(!path.exists(), "unsupported export created an output file");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn external_change_prevents_atomic_replace() {
        let path = std::env::temp_dir().join(format!(
            "ocs_external_change_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, b"old").unwrap();
        let expected = super::edit_lock::FileFingerprint::capture(&path).unwrap();
        std::fs::write(&path, b"new").unwrap();

        let error = super::save_owned_as_version_atomic(
            document::Document::new(),
            &path,
            document::DxfVersion::AC1032,
            false,
            Some(expected),
            None,
            false,
            false,
            None,
            None,
        )
        .unwrap_err();

        assert!(error.externally_modified);
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        let _ = std::fs::remove_file(path);
    }

    /// A save with backup into `folder`, which holds the drawing `name`.
    #[cfg(not(target_arch = "wasm32"))]
    fn save_over(
        folder: &std::path::Path,
        name: &str,
        expected: Option<super::edit_lock::FileFingerprint>,
    ) -> Result<(), super::SaveFailure> {
        let version = document::DxfVersion::AC1032;
        save(document::Document::new(), &folder.join(name), version, true, expected)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save(
        doc: document::Document,
        path: &std::path::Path,
        version: document::DxfVersion,
        backup: bool,
        expected: Option<super::edit_lock::FileFingerprint>,
    ) -> Result<(), super::SaveFailure> {
        // IFCCAD cannot carry the annotation scale of an empty drawing.
        let allow_loss = true;
        super::save_owned_as_version_atomic(
            doc, path, version, backup, expected, None, allow_loss, false, None, None,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn names_in(folder: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    thread_local! {
        static REFUSED: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    }

    /// Stands in for a network drive that took every write of a file with
    /// `REFUSED` in its name, and at the end keeps half of it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn refuse_late(file: &std::fs::File, path: &std::path::Path) -> std::io::Result<()> {
        match REFUSED.get() {
            Some(part) if path.to_string_lossy().contains(part) => {
                file.set_len(file.metadata()?.len() / 2)?;
                Err(std::io::ErrorKind::StorageFull.into())
            }
            _ => Ok(()),
        }
    }

    /// A drive that refuses a file only once all of it is written: the drawing
    /// and its previous backup both stay whole.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_save_refused_at_the_end_keeps_the_drawing_and_its_backup() {
        for name in ["plan.dwg", "plan.dxf", "plan.ifcx", "plan.sv$"] {
            let folder = tempfile::tempdir().unwrap();
            let read = |name| std::fs::read(folder.path().join(name)).unwrap();
            std::fs::write(folder.path().join(name), b"the drawing").unwrap();
            std::fs::write(folder.path().join("plan.bak"), b"the backup").unwrap();

            REFUSED.set(Some(".ocs-save-"));
            let error = save_over(folder.path(), name, None).expect_err(name);
            assert_eq!(error.message, "the drawing is not saved: no storage space", "{name}");
            assert_eq!(read(name), b"the drawing", "{name}");
            assert_eq!(read("plan.bak"), b"the backup", "{name}");
            assert_eq!(names_in(folder.path()), ["plan.bak", name]);

            REFUSED.set(Some(".ocs-backup-"));
            save_over(folder.path(), name, None).expect(name);
            assert_ne!(read(name), b"the drawing", "{name}");
            assert_eq!(read("plan.bak"), b"the backup", "{name}");

            REFUSED.set(None);
            let saved = read(name);
            save_over(folder.path(), name, None).expect(name);
            assert_eq!(read("plan.bak"), saved, "{name}");
            assert_eq!(names_in(folder.path()), ["plan.bak", name]);
        }
    }

    /// The last bytes of a save do not fit on the disk: the save says so and
    /// the drawing on the disk stays as it was. A limit on the file size stands
    /// in for the full disk; it holds for a whole process, so the save runs in
    /// one of its own.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_keeps_the_drawing_and_is_an_error() {
        use document::DxfVersion::{AC1009, AC1015, AC1032};
        const DRAWING: &str = "OCS_TEST_DRAWING_ON_A_FULL_DISK";
        let save_lines = |path: &std::path::Path, version| {
            let mut doc = document::Document::new();
            for i in 0..400 {
                let line = document::entities::Line::from_coords(i as f64, 0., 0., 0.5, 1., 0.);
                doc.add_entity(document::EntityType::Line(line)).unwrap();
            }
            save(doc, path, version, false, None)
        };
        let cases = [
            ("r12.dwg", AC1009),
            ("r2000.dwg", AC1015),
            ("r2018.dwg", AC1032),
            ("r2018.dxf", AC1032),
            ("r2018.ifcx", AC1032),
        ];
        if let Some(path) = std::env::var_os(DRAWING).map(std::path::PathBuf::from) {
            let (_, version) = cases.into_iter().find(|(name, _)| path.ends_with(name)).unwrap();
            let error = save_lines(&path, version)
                .expect_err("a file without its last bytes counted as saved");
            eprintln!("{}", error.message);
            return;
        }
        for (name, version) in cases {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join(name);
            save_lines(&path, version).unwrap();
            let blocks = (std::fs::metadata(&path).unwrap().len() - 1) / 512;
            std::fs::write(&path, b"the drawing before the save").unwrap();

            let output = std::process::Command::new("sh")
                .args(["-c", "trap '' XFSZ; ulimit -f \"$0\"; exec \"$@\""])
                .arg(blocks.to_string())
                .arg(std::env::current_exe().unwrap())
                .args(["a_full_disk_keeps_the_drawing_and_is_an_error", "--nocapture"])
                .env(DRAWING, &path)
                .output()
                .unwrap();

            let said = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{name}: {said}");
            assert!(said.contains("the drawing is not saved: "), "{name}: {said}");
            assert!(said.contains("File too large"), "{name}: {said}");
            assert_eq!(std::fs::read(&path).unwrap(), b"the drawing before the save", "{name}");
            assert_eq!(names_in(folder.path()), [name]);
        }
    }

    /// The check before the replace fails: the drawing stays as it was, and
    /// the folder has no temporary file and no backup.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_save_refused_before_the_replace_leaves_only_the_drawing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan.dwg");
        std::fs::write(&path, b"old").unwrap();
        let expected = super::edit_lock::FileFingerprint::capture(&path).unwrap();
        std::fs::write(&path, b"changed by another program").unwrap();

        let error = save_over(folder.path(), "plan.dwg", Some(expected)).unwrap_err();

        assert!(error.externally_modified);
        assert_eq!(std::fs::read(&path).unwrap(), b"changed by another program");
        assert_eq!(names_in(folder.path()), ["plan.dwg"]);
    }

    /// The replace fails, because the name of the drawing is a folder with a
    /// file in it: the folder stays as it was, and no temporary file stays.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_save_whose_replace_fails_leaves_no_temporary_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan.dwg");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("kept.txt"), b"kept").unwrap();

        let error = save_over(folder.path(), "plan.dwg", None).unwrap_err();

        assert!(!error.externally_modified);
        assert!(error.message.starts_with("replace "), "{}", error.message);
        assert_eq!(std::fs::read(path.join("kept.txt")).unwrap(), b"kept");
        assert_eq!(names_in(folder.path()), ["plan.dwg"]);
    }

    /// The write fails, because the folder refuses a new file: the drawing
    /// stays as it was.
    #[cfg(unix)]
    #[test]
    fn a_save_whose_write_fails_leaves_the_drawing() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan.dwg");
        std::fs::write(&path, b"old").unwrap();
        let read_only = std::fs::Permissions::from_mode(0o555);
        std::fs::set_permissions(folder.path(), read_only).unwrap();
        if std::fs::write(folder.path().join("probe"), b"").is_ok() {
            // This user (root) can write to a read-only folder.
            let _ = std::fs::remove_file(folder.path().join("probe"));
            return;
        }

        let result = save_over(folder.path(), "plan.dwg", None);

        std::fs::set_permissions(folder.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(names_in(folder.path()), ["plan.dwg"]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn external_path_replacement_prevents_atomic_replace() {
        let path = std::env::temp_dir().join(format!(
            "ocs_external_replace_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let replacement = path.with_extension("replacement.dwg");
        std::fs::write(&path, b"old").unwrap();
        let expected = super::edit_lock::FileFingerprint::capture(&path).unwrap();
        let reader = std::fs::File::open(&path).unwrap();
        std::fs::write(&replacement, b"new").unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(&replacement, &path).unwrap();

        let error = super::save_owned_as_version_atomic(
            document::Document::new(),
            &path,
            document::DxfVersion::AC1032,
            false,
            Some(expected),
            Some(reader),
            false,
            false,
            None,
            None,
        )
        .unwrap_err();

        assert!(error.externally_modified);
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        let _ = std::fs::remove_file(path);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn create_only_save_refuses_even_a_matching_destination_fingerprint() {
        let path = std::env::temp_dir().join(format!(
            "ocs_create_only_{}_{}.dxf",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        // The destination appeared before verification captured its baseline.
        // A matching fingerprint must not grant permission to replace it.
        std::fs::write(&path, b"another application's drawing").unwrap();
        let observed = super::edit_lock::FileFingerprint::capture(&path).unwrap();
        let error = super::save_owned_as_version_atomic(
            document::Document::new(),
            &path,
            document::DxfVersion::AC1032,
            true,
            Some(observed),
            None,
            false,
            true,
            None,
            None,
        )
        .unwrap_err();
        assert!(error.externally_modified);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"another application's drawing"
        );
        assert!(!path.with_extension("bak").exists());
        let _ = std::fs::remove_file(path);
    }

    /// A save that the system stopped leaves its temporary file beside the
    /// drawing. The next save of the drawing removes such a file when
    /// nothing has written to it for an hour, and no other file.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_save_removes_the_temporary_files_of_stopped_saves() {
        let folder = tempfile::tempdir().unwrap();
        let now = std::time::SystemTime::now();
        let minutes = |count: u64| now - std::time::Duration::from_secs(count * 60);
        let file = |name: &str, modified: std::time::SystemTime| {
            let path = folder.path().join(name);
            std::fs::write(&path, b"part of a drawing").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(modified).unwrap();
        };
        // Removed: the files of two stopped saves.
        file(".plan.ocs-save-4242-1.dwg", minutes(120));
        file(".plan.ocs-save-17-305.dwg", minutes(61));
        // Kept: a save that can still run, another drawing, other names.
        file(".plan.ocs-save-4242-2.dwg", minutes(50));
        file(".other.ocs-save-4242-1.dwg", minutes(120));
        file(".plan.ocs-save-4242-1.dxf", minutes(120));
        file(".plan.ocs-save-4242-1.dwg.bak", minutes(120));
        file(".plan.ocs-save-4242.dwg", minutes(120));
        file(".plan.ocs-save-x-1.dwg", minutes(120));
        file("plan.ocs-save-4242-1.dwg", minutes(120));

        save_over(folder.path(), "plan.dwg", None).unwrap();

        assert_eq!(
            names_in(folder.path()),
            [
                ".other.ocs-save-4242-1.dwg",
                ".plan.ocs-save-4242-1.dwg.bak",
                ".plan.ocs-save-4242-1.dxf",
                ".plan.ocs-save-4242-2.dwg",
                ".plan.ocs-save-4242.dwg",
                ".plan.ocs-save-x-1.dwg",
                "plan.dwg",
                "plan.ocs-save-4242-1.dwg",
            ]
        );
    }

    /// A bare file name is in the current folder: a path typed at SAVEAS
    /// can be one.
    #[test]
    fn the_folder_of_a_bare_file_name_is_the_current_folder() {
        let folder = std::path::Path::new("drawings");
        assert_eq!(super::save_folder(&folder.join("plan.dwg")), folder);
        assert_eq!(
            super::save_folder(std::path::Path::new("plan.dwg")),
            std::path::Path::new(".")
        );
    }
}

// ── Plot Style Table ──────────────────────────────────────────────────────

/// Show a file-open dialog and load the selected CTB or STB file.
/// Pick a plot style table file and load it. `Ok(None)` when the picker was
/// cancelled; `Err` says why the chosen file could not be read. A table
/// picked from outside the plot styles folder is copied into it (unless a
/// file of that name is already there), so the dialog lists it from now on
/// and page setups naming it resolve after a restart.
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

const IMAGE_PICK_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "tiff", "tif", "webp", "gif", "jp2",
    #[cfg(not(target_arch = "wasm32"))]
    "ecw",
];

const EMBED_IMAGE_PICK_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "tiff", "tif", "jp2"];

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

/// Save `doc` to `path` with the given DXF version, overriding `doc.version`.
/// Format is auto-detected from the extension (dwg / dxf).
pub fn save_as_version(
    doc: &Document,
    path: &Path,
    version: document::DxfVersion,
) -> Result<(), String> {
    save_copy(doc, path, version, false)
}

/// [`save_as_version`]; with `allow_loss` also to a converter's format that has
/// no place for some of the drawing, which is then left out.
pub fn save_copy(
    doc: &Document,
    path: &Path,
    version: document::DxfVersion,
    allow_loss: bool,
) -> Result<(), String> {
    let clone_started = iced_core::time::Instant::now();
    let snapshot = doc.clone();
    let clone_ms = clone_started.elapsed().as_secs_f64() * 1000.0;
    save_owned_as_version_inner(
        snapshot,
        path,
        version,
        false,
        allow_loss,
        clone_ms,
        false,
        None,
        |_| Ok(()),
    )
    .map_err(|error| error.to_string())
}

/// Save an owned document snapshot. Preparation, serialization, compression and
/// disk I/O can therefore run on a worker without borrowing live editor state.
/// Output is written beside the destination and atomically renamed only after a
/// complete file exists, so a failed save cannot truncate the previous drawing.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_owned_as_version_atomic(
    doc: Document,
    path: &Path,
    version: document::DxfVersion,
    backup: bool,
    expected_fingerprint: Option<edit_lock::FileFingerprint>,
    verify_reader: Option<std::fs::File>,
    allow_loss: bool,
    require_new_destination: bool,
    logical_path: Option<&Path>,
    ifccad_session: Option<&ocs_save::IfccadSession>,
) -> Result<(), SaveFailure> {
    if let Some(logical) = logical_path {
        verify_save_destination(logical, path)?;
    }
    save_owned_as_version_inner(
        doc,
        path,
        version,
        backup,
        allow_loss,
        0.0,
        require_new_destination,
        ifccad_session,
        move |path| {
            if let Some(logical) = logical_path {
                verify_save_destination(logical, path)?;
            }
            let Some(expected) = expected_fingerprint else {
                return Ok(());
            };
            // A network share may not give a file one stable identity, so a
            // path that no longer names the opened file is judged by its own
            // fingerprint: a replaced drawing has other content (#4524).
            let current = match verify_reader {
                Some(mut file) if edit_lock::path_matches_file(path, &file).unwrap_or(false) => {
                    edit_lock::FileFingerprint::capture_from(&mut file)
                }
                _ => edit_lock::FileFingerprint::capture(path),
            };
            match current {
                Ok(current) if current == expected => Ok(()),
                _ => Err(SaveFailure::externally_modified(path)),
            }
        },
    )?;
    if let Some(logical) = logical_path {
        verify_save_destination(logical, path)?;
    }
    Ok(())
}

/// Keep a current drawing's logical name bound to the writer's destination.
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_save_destination(logical: &Path, physical: &Path) -> Result<(), SaveFailure> {
    let extension = |path: &Path| {
        path.extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
    };
    if extension(logical) != extension(physical) {
        return Err(SaveFailure::other(
            "Current-file alias has a different destination extension; save to a new matching path",
        ));
    }
    match (
        std::fs::canonicalize(logical),
        std::fs::canonicalize(physical),
    ) {
        (Ok(logical), Ok(physical)) if logical == physical => Ok(()),
        // Some network and virtual drives cannot be resolved at all; the
        // writer then got the path as given (#4524).
        (Err(_), Err(_)) if logical == physical => Ok(()),
        _ => Err(SaveFailure::externally_modified(logical)),
    }
}

fn save_owned_as_version_inner<F>(
    mut doc: Document,
    path: &Path,
    version: document::DxfVersion,
    backup: bool,
    allow_loss: bool,
    clone_ms: f64,
    require_new_destination: bool,
    ifccad_session: Option<&ocs_save::IfccadSession>,
    before_replace: F,
) -> Result<(), SaveFailure>
where
    F: FnOnce(&Path) -> Result<(), SaveFailure>,
{
    validate_save_extension(path)?;
    let perf = crate::perf::enabled();
    let total_started = iced_core::time::Instant::now();
    doc.version = writable_version(version);
    give_paper_space_to_last_layout(&mut doc);
    list_layout_viewports(&mut doc);
    let styles_started = iced_core::time::Instant::now();
    sync_current_styles_on_save(&mut doc);
    let styles_ms = styles_started.elapsed().as_secs_f64() * 1000.0;
    let dimensions_started = iced_core::time::Instant::now();
    crate::entities::dimension::bake_dimension_blocks(&mut doc);
    place_dimension_pictures_in_ocs(&mut doc);
    let dimensions_ms = dimensions_started.elapsed().as_secs_f64() * 1000.0;
    sync_text_columns(&mut doc);
    fill_justified_insertions(&mut doc);
    let temp_path = save_temp_path(path);
    let ext = temp_path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut recovery = (ext == "sv$")
        .then(|| {
            let source = doc.source_path.as_deref().map(Path::new);
            recovery_copy(source, &doc, doc.version, ifccad_session)
        })
        .transpose()
        .map_err(SaveFailure::other)?;
    let ext = recovery.as_ref().map_or(ext, |copy| copy.ext.to_string());
    if let Some(session) = ifccad_session {
        session
            .check_destination(&doc, &ext)
            .map_err(SaveFailure::other)?;
    }
    if !ocs_save::is_ifccad_extension(&ext) {
        if let Some(session) = ifccad_session {
            session
                .prepare_cad_external_sources(&mut doc)
                .map_err(SaveFailure::other)?;
        }
    }
    let write_started = iced_core::time::Instant::now();
    if ext == "dxf" {
        crate::entities::spline::complete_nurbs_for_dxf(&mut doc);
        ocs_save::prune_omitted_dxf_records(&mut doc);
    } else if ocs_save::external_format(&ext).is_none() {
        save_records(&mut doc);
        convert_toolset_records(&mut doc);
        // Records with no DWG bytes of this version cannot be written; the
        // Save As warning already told the user they are dropped (#4379).
        ocs_save::prune_unwritable_dwg_records(&mut doc, version);
    }
    let written = write_save_temp(&temp_path, |file| match ext.as_str() {
        "dxf" => {
            let options = take_dxf_save_options(path);
            if !options.preview {
                doc.preview = None;
            }
            let mut writer = DxfWriter::new(&doc);
            if options.version == Some(document::DxfVersion::AC1009) {
                writer = writer.with_version(document::DxfVersion::AC1009);
            }
            if let Some(places) = options.precision {
                writer = writer.with_precision(places);
            }
            writer.set_binary(options.binary);
            writer.write_to_writer(file).map_err(|e| e.to_string())
        }
        other => match ocs_save::external_format(other) {
            Some(format) => {
                let converted = recovery.as_mut().and_then(|copy| copy.bytes.take());
                converted
                    .map_or_else(
                        || {
                            ocs_save::write_external_for_edit(
                                &doc,
                                format,
                                allow_loss,
                                ifccad_session,
                            )
                        },
                        Ok,
                    )
                    .and_then(|bytes| {
                        std::io::Write::write_all(file, &bytes).map_err(|e| e.to_string())
                    })
            }
            None => DwgWriter::write_to_writer(file, &doc).map_err(|e| e.to_string()),
        },
    });
    if let Err(error) = written {
        return Err(SaveFailure::other(format!("the drawing is not saved: {error}")));
    }
    if let Err(error) = before_replace(path) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(error);
    }
    if backup && !require_new_destination {
        write_backup(path);
    }
    if let Err(error) = replace_save_file(&temp_path, path, require_new_destination) {
        let _ = std::fs::remove_file(&temp_path);
        if require_new_destination && error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(SaveFailure::externally_modified(path));
        }
        return Err(SaveFailure::replacing(path, error));
    }
    // The new name on the disk too. Without it the old drawing is still whole,
    // so a file system that cannot do this is no reason to fail the save.
    #[cfg(unix)]
    let _ = std::fs::File::open(save_folder(path)).and_then(|folder| folder.sync_all());
    remove_stale_save_temps(path);
    if ext == "dwg" && recovery.is_none() {
        crate::entities::civil::write_file_grids(&doc, path);
    }
    if perf {
        crate::perf_record!(
            "[perf] save total={:.1}ms clone={:.1} styles={:.1} dimensions={:.1} write={:.1} entities={} objects={} path={}",
            total_started.elapsed().as_secs_f64() * 1000.0,
            clone_ms,
            styles_ms,
            dimensions_ms,
            write_started.elapsed().as_secs_f64() * 1000.0,
            doc.entities().count(),
            doc.objects.len(),
            path.display(),
        );
    }
    ocs_base::memory_trim::trim_soon();
    match recovery.and_then(|copy| copy.incomplete) {
        Some(loss) => Err(SaveFailure::other(incomplete_recovery_copy(&loss))),
        None => Ok(()),
    }
}

/// Syncs and closes the new `file` at `path`. Disks and network drives may
/// refuse bytes they took earlier at either of the two, so nothing old may be
/// replaced before this is `Ok`.
fn finish_file(file: std::fs::File, path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    save_failure_tests::refuse_late(&file, path)?;
    #[cfg(not(test))]
    let _ = path;
    match file.sync_all() {
        // A file system without this request; the close still answers.
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::Unsupported | std::io::ErrorKind::InvalidInput
            ) => {}
        result => result?,
    }
    // Dropping a `File` closes it too, and loses the error.
    // SAFETY: `into_raw_fd` gives up the only owner, so it is closed once.
    #[cfg(unix)]
    if unsafe { libc::close(std::os::fd::IntoRawFd::into_raw_fd(file)) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(())
}

/// Creates `temp_path` with what `write` puts in it, whole on the disk and
/// ready to replace the drawing. On an error no file is left behind.
fn write_save_temp(
    temp_path: &Path,
    write: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> Result<(), String>,
) -> Result<(), String> {
    let file = std::fs::File::create(temp_path).map_err(|e| e.to_string())?;
    let mut file = std::io::BufWriter::new(file);
    let result = write(&mut file).and_then(|()| {
        let file = file.into_inner().map_err(|e| e.to_string())?;
        finish_file(file, temp_path).map_err(|e| e.to_string())
    });
    if result.is_err() {
        let _ = std::fs::remove_file(temp_path);
    }
    result
}

pub fn save_temp_path(path: &Path) -> PathBuf {
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (start, end) = save_temp_name_parts(path);
    let name = format!("{start}{}-{serial}{end}", std::process::id());
    save_folder(path).join(name)
}

/// The folder of `path`: `.` for a bare file name such as `plan.dwg`.
fn save_folder(path: &Path) -> &Path {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
}

/// The name of a temporary file of a save of `path` without its middle
/// part, `<process id>-<serial>`: `(".plan.ocs-save-", ".dwg")`.
fn save_temp_name_parts(path: &Path) -> (String, String) {
    let stem = path
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "drawing".to_string());
    let extension = path
        .extension()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "dwg".to_string());
    (format!(".{stem}.ocs-save-"), format!(".{extension}"))
}

/// Removes the temporary files of saves and exports of `path` that the
/// system stopped before their replace. A save that runs writes to its file
/// all the time, so a file that nothing wrote to for an hour is not a
/// running save of another instance.
pub fn remove_stale_save_temps(path: &Path) {
    const STALE: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    let Ok(entries) = std::fs::read_dir(save_folder(path)) else {
        return;
    };
    let (start, end) = save_temp_name_parts(path);
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(middle) = name
            .strip_prefix(start.as_str())
            .and_then(|rest| rest.strip_suffix(end.as_str()))
        else {
            continue;
        };
        let Some((process, serial)) = middle.split_once('-') else {
            continue;
        };
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if !digits(process) || !digits(serial) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= STALE);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Writes the temporary file that a save or export of `path`, stopped two
/// hours ago, leaves beside it. Returns the file's path.
#[cfg(any(test, feature = "test-hooks"))]
pub fn stopped_save_temp(path: &Path) -> PathBuf {
    let (start, end) = save_temp_name_parts(path);
    let temp_path = save_folder(path).join(format!("{start}4242-1{end}"));
    let file = std::fs::File::create(&temp_path).unwrap();
    let modified = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 60 * 60);
    file.set_modified(modified).unwrap();
    temp_path
}

#[cfg(not(target_os = "windows"))]
pub fn replace_save_file(
    temp_path: &Path,
    path: &Path,
    require_new_destination: bool,
) -> std::io::Result<()> {
    if require_new_destination {
        // Both names are in the same directory. Creating a hard link is
        // atomic and never replaces an existing name, including a symlink.
        // Fail safely on filesystems that cannot support this operation.
        std::fs::hard_link(temp_path, path)?;
        let _ = std::fs::remove_file(temp_path);
        return Ok(());
    }
    std::fs::rename(temp_path, path)
}

#[cfg(target_os = "windows")]
pub fn replace_save_file(
    temp_path: &Path,
    path: &Path,
    require_new_destination: bool,
) -> std::io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
    // The temp name starts with a dot, and a Samba share stores such files
    // as Hidden; that attribute rides the rename onto the drawing. Only a
    // drawing that was hidden before the save stays hidden. (#1414)
    let was_hidden = std::fs::metadata(path)
        .is_ok_and(|meta| meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0);
    // Sync clients (Dropbox, OneDrive), indexers and virus scanners open a
    // freshly written drawing for a moment without delete sharing, which
    // refuses the replace. Retry briefly before reporting the file in use.
    let mut attempt = 0;
    while let Err(error) = replace_save_file_inner(temp_path, path, require_new_destination) {
        attempt += 1;
        if attempt >= 10 || !replace_error_is_file_in_use(&error) {
            return Err(error);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if !was_hidden {
        if let Ok(meta) = std::fs::metadata(path) {
            let attributes = meta.file_attributes();
            if attributes & FILE_ATTRIBUTE_HIDDEN != 0 {
                use std::os::windows::ffi::OsStrExt;
                let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
                unsafe {
                    windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(
                        wide.as_ptr(),
                        attributes & !FILE_ATTRIBUTE_HIDDEN,
                    );
                }
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn replace_save_file_inner(
    temp_path: &Path,
    path: &Path,
    require_new_destination: bool,
) -> std::io::Result<()> {
    if require_new_destination {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
        let source: Vec<u16> = temp_path.as_os_str().encode_wide().chain(Some(0)).collect();
        let destination: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // Omitting MOVEFILE_REPLACE_EXISTING makes the final placement
        // reject a name that appeared after the control request.
        return if unsafe {
            MoveFileExW(
                source.as_ptr(),
                destination.as_ptr(),
                MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        };
    }
    if !path.exists() {
        return std::fs::rename(temp_path, path);
    }
    use std::os::windows::ffi::OsStrExt;
    let replaced: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let replacement: Vec<u16> = temp_path.as_os_str().encode_wide().chain(Some(0)).collect();
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, ReplaceFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        REPLACEFILE_IGNORE_ACL_ERRORS, REPLACEFILE_IGNORE_MERGE_ERRORS,
    };
    // ReplaceFileW copies the drawing's security descriptor onto the new
    // file; a network share that does not let the user write ACLs refuses
    // that with "Access is denied" (#3636), so ACL and merge errors are
    // ignored, and a share that still refuses gets a plain replacing move.
    let ok = unsafe {
        ReplaceFileW(
            replaced.as_ptr(),
            replacement.as_ptr(),
            std::ptr::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS | REPLACEFILE_IGNORE_ACL_ERRORS,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok != 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() != Some(5) {
        return Err(error);
    }
    let moved = unsafe {
        MoveFileExW(
            replacement.as_ptr(),
            replaced.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Replace `dest` with `temp_path`, removing `temp_path` if replacement fails.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn commit_atomic_temp(temp_path: &Path, dest: &Path) -> std::io::Result<()> {
    let result = replace_save_file(temp_path, dest, false);
    if result.is_err() {
        let _ = std::fs::remove_file(temp_path);
    }
    result
}

/// Write `bytes` atomically to `path` via a unique sibling temp file + `sync_all`.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let (temp_path, mut file) = crate::paths::create_atomic_temp(path)?;
    let write_res = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }
    commit_atomic_temp(&temp_path, path)
}

/// The options of a DXF save asked on the command line (DXFOUT, SAVEAS):
/// the decimal places of its real values, binary output, the DXF version
/// and whether the preview image is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DxfSaveOptions {
    pub precision: Option<u8>,
    pub binary: bool,
    pub version: Option<document::DxfVersion>,
    pub preview: bool,
}

impl Default for DxfSaveOptions {
    fn default() -> Self {
        Self { precision: None, binary: false, version: None, preview: true }
    }
}

impl DxfSaveOptions {
    /// From the command line's answers: `{"precision", "binary", "version",
    /// "preview"}`, each optional.
    pub fn from_json(value: &serde_json::Value) -> Self {
        Self {
            // 16, the most, keeps every value as it is.
            precision: value["precision"].as_u64().filter(|p| *p < 16).map(|p| p as u8),
            binary: value["binary"].as_bool().unwrap_or(false),
            version: value["version"].as_str().and_then(|v| match v {
                "R12" => Some(document::DxfVersion::AC1009),
                other => parse_target_version(other).ok(),
            }),
            preview: value["preview"].as_bool().unwrap_or(true),
        }
    }
}

// ponytail: options handed to the save of one path through a global, as the
// save runs on a worker behind several layers; a field on the save request
// if more callers need them.
static DXF_SAVE_OPTIONS: std::sync::Mutex<Vec<(PathBuf, DxfSaveOptions)>> = std::sync::Mutex::new(Vec::new());

/// Write the next DXF save to `path` with `options`.
pub fn set_dxf_save_options(path: &Path, options: DxfSaveOptions) {
    let mut pending = DXF_SAVE_OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
    pending.retain(|(p, _)| p != path);
    pending.push((path.to_path_buf(), options));
}

fn take_dxf_save_options(path: &Path) -> DxfSaveOptions {
    let mut pending = DXF_SAVE_OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
    match pending.iter().position(|(p, _)| p == path) {
        Some(at) => pending.remove(at).1,
        None => DxfSaveOptions::default(),
    }
}

/// The version a save actually writes. A drawing read from a release the
/// reader does not name (an AC1002..AC1006 DXF, as TQS and other old
/// exporters still write) carries `DxfVersion::Unknown`; written as is, the
/// header says `$ACADVER UNKNOWN` and AutoCAD rejects the DXF ("Invalid or
/// incomplete DXF input"). Such a drawing is saved in the current release,
/// as AutoCAD saves an old drawing.
pub fn writable_version(version: document::DxfVersion) -> document::DxfVersion {
    match version {
        document::DxfVersion::Unknown => document::DxfVersion::AC1032,
        known => known,
    }
}

/// Save using the document's existing version.
pub fn save(doc: &Document, path: &Path) -> Result<(), String> {
    save_as_version(doc, path, doc.version)
}

/// Write a WBLOCK snapshot, including retained IFCCAD entities for a whole drawing.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_wblock_snapshot(
    doc: Document,
    path: &Path,
    ifccad_session: Option<&ocs_save::IfccadSession>,
) -> Result<(), String> {
    let version = doc.version;
    save_owned_as_version_inner(
        doc,
        path,
        version,
        false,
        false,
        0.0,
        false,
        ifccad_session,
        |_| Ok(()),
    )
    .map_err(|error| error.to_string())
}

/// Serialize a document to an in-memory byte buffer, format chosen by `ext`
/// (`dxf` → DXF, anything else → DWG) at the given DXF version (overriding
/// `doc.version`). Used by the web build, which hands the bytes to a browser
/// download instead of writing a path — the byte-buffer counterpart to
/// [`save_as_version`].
///
/// This is the *inline* path (main thread on wasm). The web SAVE/AUTOSAVE
/// flows prefer [`prepare_document_for_save`] +
/// [`serialize_prepared_document`], which runs the writer half on the browser
/// worker; both routes share the same preparation and the same writer
/// dispatch (`ocs_save::serialize_document`), so the produced bytes are
/// identical.
#[allow(dead_code)] // web/wasm build only; unused in the native target
pub fn save_to_bytes(
    doc: &Document,
    ext: &str,
    version: document::DxfVersion,
) -> Result<Vec<u8>, String> {
    let perf = crate::perf::enabled();
    let total_started = iced_core::time::Instant::now();
    let mut doc = prepare_document_for_save(doc.clone(), version);
    if ext.eq_ignore_ascii_case("dwg") {
        save_records(&mut doc);
    }
    let write_started = iced_core::time::Instant::now();
    let result = ocs_save::serialize_document(&doc, ext);
    if perf {
        let bytes = result.as_ref().map_or(0, Vec::len);
        crate::perf_record!(
            "[perf] save-bytes total={:.1}ms write={:.1} bytes={} entities={} objects={}",
            total_started.elapsed().as_secs_f64() * 1000.0,
            write_started.elapsed().as_secs_f64() * 1000.0,
            bytes,
            doc.entities().count(),
            doc.objects.len(),
        );
    }
    result
}

/// Prepare a save copy of a document: stamp the target DXF version, sync the
/// current-style markers into their header handles / dictionary variables, and
/// bake missing dimension geometry blocks. The app-side half of the save
/// pipeline — it must run where the live document lives (the worker crate
/// cannot reach the app's style/dimension modules). It takes the copy by
/// value, so callers that already built one (`document_for_save`) pay no
/// second clone and the live document is never touched. Both
/// [`save_to_bytes`] and the web worker offload call this exactly once per
/// save, so there is one implementation of the preparation for every target.
pub fn prepare_document_for_save(mut doc: Document, version: document::DxfVersion) -> Document {
    let perf = crate::perf::enabled();
    doc.version = writable_version(version);
    for object in doc.objects.values_mut() {
        if let document::objects::ObjectType::Layout(layout) = object {
            if !layout.name.eq_ignore_ascii_case("Model")
                && crate::entities::layout_sheet::place_centred_window_sheet(layout)
            {
                layout.raw_plot_settings_codes = None;
            }
        }
    }
    // A drawing file numbers a layout's viewports in their order, and the
    // first is the sheet's own. A layout can hold viewports onto the model
    // and no sheet yet (a script, a plugin or an automation request added
    // them before the layout was first opened); written like that, the first
    // of them came back as the sheet and was sized to the page. Such a layout
    // gets its sheet in the copy that is saved.
    let without_sheet: Vec<String> = doc
        .objects
        .values()
        .filter_map(|object| match object {
            document::objects::ObjectType::Layout(layout)
                if !layout.name.eq_ignore_ascii_case("Model")
                    && crate::entities::layout_sheet::layout_sheet_viewport_handle(&doc, layout)
                        .is_null()
                    && doc.entities().any(|entity| {
                        matches!(
                            entity,
                            document::EntityType::Viewport(viewport)
                                if viewport.common.owner_handle == layout.block_record
                        )
                    }) =>
            {
                Some(layout.name.clone())
            }
            _ => None,
        })
        .collect();
    for layout in without_sheet {
        crate::entities::layout_sheet::ensure_layout_sheet_viewport(&mut doc, &layout);
    }
    give_paper_space_to_last_layout(&mut doc);
    list_layout_viewports(&mut doc);
    crate::entities::corridor_write::write_drawn(&mut doc);
    let styles_started = perf.then(iced_core::time::Instant::now);
    sync_current_styles_on_save(&mut doc);
    let styles_ms = crate::perf::elapsed_ms(styles_started);
    let dimensions_started = perf.then(iced_core::time::Instant::now);
    crate::entities::dimension::bake_dimension_blocks(&mut doc);
    place_dimension_pictures_in_ocs(&mut doc);
    let dimensions_ms = crate::perf::elapsed_ms(dimensions_started);
    let attributes_started = perf.then(iced_core::time::Instant::now);
    // The "block has attribute definitions" marker a DXF file writes for a
    // definition comes from this record flag alone, so every definition says
    // what its body actually holds before the copy is handed to the writers —
    // whichever route wrote the body: an editor session, a paste, an importer,
    // a programmatic add. An external reference is the exception: its body is
    // not in this drawing (the save copy strips what resolving it merged in,
    // and the writer never emits it), so its marker describes the file it came
    // from and has to be left as that file said it.
    let attributed: Vec<(String, bool)> = doc
        .block_records
        .iter()
        .filter(|record| {
            !(record.is_model_space()
                || record.is_paper_space()
                || record.flags.is_xref
                || record.flags.is_xref_overlay)
        })
        .map(|record| {
            (
                record.name.clone(),
                record.entity_handles.iter().any(|handle| {
                    matches!(
                        doc.get_entity(*handle),
                        Some(document::EntityType::AttributeDefinition(_))
                    )
                }),
            )
        })
        .collect();
    for (name, holds_definitions) in attributed {
        if let Some(record) = doc.block_records.get_mut(&name) {
            record.flags.has_attributes = holds_definitions;
        }
    }
    let attributes_ms = crate::perf::elapsed_ms(attributes_started);
    sync_text_columns(&mut doc);
    fill_justified_insertions(&mut doc);
    if perf {
        crate::perf_record!(
            "[perf] save-prepare styles={:.1} dimensions={:.1} attributes={:.1} entities={} objects={}",
            styles_ms,
            dimensions_ms,
            attributes_ms,
            doc.entities().count(),
            doc.objects.len(),
        );
    }
    doc
}

/// A layout lists its viewports, and a viewport missing from that list opens
/// switched off in other programs (#3514). Viewports a copy, a paste or an
/// undo put on a sheet went past the list, so every viewport the layout's
/// block holds is added to it, behind the ones listed. What is listed and no
/// longer there goes: files written before #5991 can hold such entries.
fn list_layout_viewports(doc: &mut Document) {
    use document::objects::ObjectType;
    let lost: Vec<document::Handle> = doc
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Layout(layout) => Some(&layout.viewports),
            _ => None,
        })
        .flatten()
        .copied()
        .filter(|handle| doc.get_entity(*handle).is_none())
        .collect();
    ocs_model::entities::layout_sheet::sync_layout_viewports(doc, lost);
    let missing: Vec<(document::Handle, Vec<document::Handle>)> = doc
        .objects
        .iter()
        .filter_map(|(handle, object)| {
            let ObjectType::Layout(layout) = object else {
                return None;
            };
            if layout.name.eq_ignore_ascii_case("Model") {
                return None;
            }
            let unlisted: Vec<document::Handle> = doc
                .entities()
                .filter_map(|entity| match entity {
                    document::EntityType::Viewport(viewport)
                        if viewport.common.owner_handle == layout.block_record
                            && !layout.viewports.contains(&viewport.common.handle) =>
                    {
                        Some(viewport.common.handle)
                    }
                    _ => None,
                })
                .collect();
            (!unlisted.is_empty()).then_some((*handle, unlisted))
        })
        .collect();
    for (handle, unlisted) in missing {
        if let Some(ObjectType::Layout(layout)) = doc.objects.get_mut(&handle) {
            layout.viewports.extend(unlisted);
        }
    }
}

/// The columns of a text changed here are written the way it is drawn. A text
/// in one column, which is how an ordinary one may be stored, is wrapped at
/// that column by other readers: one whose box alone was changed (by a script,
/// say) takes its column along, and so does that of an attribute of several
/// lines. Columns of their own heights are counted by those heights, so that
/// none goes out without one; 0 sets no limit. A text left as a DWG file had it
/// goes out as it came.
fn sync_text_columns(doc: &mut Document) {
    use crate::entities::mtext::{drop_stale_columns, is_column_left_behind, take_column_along};
    use crate::entities::text_support::clamp_mtext_column_count;
    let lacks_heights = |t: &document::MText| {
        let columns = &t.column_data;
        columns.column_type == 2 && !columns.auto_height && columns.heights.is_empty()
    };
    // An annotative attribute may have another box in each of its scales.
    let in_an_attribute = |text: &Option<Box<document::MText>>, annotative: bool| {
        !annotative && text.as_deref().is_some_and(is_column_left_behind)
    };
    let stale: Vec<document::Handle> = doc
        .entities()
        .filter(|entity| entity.common().raw_record.is_none())
        .filter(|entity| match entity {
            EntityType::MText(t) => is_column_left_behind(t) || lacks_heights(t),
            EntityType::AttributeDefinition(a) => {
                in_an_attribute(&a.embedded_mtext, a.flags.annotative)
            }
            EntityType::Insert(insert) => insert
                .attributes
                .iter()
                .any(|a| in_an_attribute(&a.embedded_mtext, a.flags.annotative)),
            _ => false,
        })
        .map(|entity| entity.common().handle)
        .collect();
    for handle in stale {
        match doc.get_entity_mut(handle) {
            Some(EntityType::MText(t)) => {
                if is_column_left_behind(t) {
                    take_column_along(t);
                }
                if lacks_heights(t) {
                    let columns = &mut t.column_data;
                    let count = clamp_mtext_column_count(columns.column_count);
                    columns.heights = vec![0.0; count as usize];
                }
            }
            Some(EntityType::AttributeDefinition(a)) => {
                if let Some(text) = &mut a.embedded_mtext {
                    take_column_along(text);
                }
            }
            Some(EntityType::Insert(insert)) => {
                for a in &mut insert.attributes {
                    if in_an_attribute(&a.embedded_mtext, a.flags.annotative) {
                        a.embedded_mtext.iter_mut().for_each(|text| take_column_along(text));
                    }
                }
            }
            _ => {}
        }
    }
    drop_stale_columns(doc);
}

/// The insertion point of every justified TEXT, ATTDEF and ATTRIB that still
/// holds its alignment point is filled in before the file is written. Both
/// save routes run it: the desktop save (`save_owned_as_version_inner`) and
/// the prepared copy of the web save (`prepare_document_for_save`) — the
/// desktop route had gone without it, so a centred text made here opened
/// left-aligned from its centre in other programs (#3845). So did a balloon that
/// an older version drew elsewhere than it stored it.
fn fill_justified_insertions(doc: &mut Document) {
    sync_justified_text_insertion(doc);
    sync_justified_attribute_insertion(doc);
    crate::entities::multileader_block::store_places_as_drawn(doc);
}

/// A justified TEXT is drawn from its alignment point, but readers that do not
/// lay text out (viewers, DWG consumers) draw it from the insertion point,
/// which must be the left end of the baseline. Text placed here kept the
/// alignment point in both, so it showed left-aligned elsewhere (#3130).
/// Only that stale case is filled in; a computed insertion point is kept, and
/// an edit takes it along (`entities::text_start`).
fn sync_justified_text_insertion(doc: &mut Document) {
    use document::entities::{TextHorizontalAlignment as HA, TextVerticalAlignment as VA};
    let stale: Vec<(document::Handle, [f64; 2])> = doc
        .entities()
        .filter_map(|entity| {
            let document::EntityType::Text(t) = entity else {
                return None;
            };
            if matches!(t.horizontal_alignment, HA::Aligned | HA::Fit)
                || matches!(
                    (t.horizontal_alignment, t.vertical_alignment),
                    (HA::Left, VA::Baseline)
                )
            {
                return None;
            }
            let a = t.alignment_point?;
            let same = (a.x - t.insertion_point.x).hypot(a.y - t.insertion_point.y) <= 1e-9;
            // Only a stale text is laid out: a drawing from another program
            // carries computed insertion points, and every save passes here.
            if !same {
                return None;
            }
            let origin = crate::entities::text::text_run_placement_at_scale(t, doc, 1.0).origin;
            let moved = (origin[0] - a.x).hypot(origin[1] - a.y) > 1e-9;
            (moved && origin.iter().all(|v| v.is_finite())).then_some((t.common.handle, origin))
        })
        .collect();
    for &(handle, [x, y]) in &stale {
        if let Some(document::EntityType::Text(t)) = doc.get_entity_mut(handle) {
            t.insertion_point.x = x;
            t.insertion_point.y = y;
        }
    }
    let filled: Vec<_> = stale.into_iter().map(|(handle, _)| handle).collect();
    crate::entities::text_start::start_every_scale(doc, &filled);
}

/// The text styles of `doc` as it resolves them, read from the document
/// itself. The per-thread styles the editor seeds are not there on a loader or
/// save worker thread, where every style would measure with the fallback font.
struct ResolvedStyles {
    named: rustc_hash::FxHashMap<String, crate::entities::text_support::ResolvedTextStyle>,
    /// What a style that is not there measures as.
    missing: crate::entities::text_support::ResolvedTextStyle,
}

impl ResolvedStyles {
    fn of(doc: &Document) -> Self {
        Self {
            named: doc
                .text_styles
                .iter()
                .map(|style| {
                    (
                        style.name.to_ascii_lowercase(),
                        crate::entities::text_support::resolve_text_style(&style.name, doc),
                    )
                })
                .collect(),
            missing: Default::default(),
        }
    }

    fn get(&self, style: &str) -> &crate::entities::text_support::ResolvedTextStyle {
        let key = match style.trim() {
            "" => "standard".to_string(),
            name => name.to_ascii_lowercase(),
        };
        self.named.get(&key).unwrap_or(&self.missing)
    }
}

/// [`sync_justified_text_insertion`] for attributes: a justified ATTDEF or
/// ATTRIB made here (by a command or a plugin) can keep the alignment point
/// as its insertion point too. A DWG reader draws it from that point, so a
/// centred attribute shows shifted right of its place. Only that stale case
/// is filled in; a computed insertion point is kept.
///
/// The text is measured in its style as `doc` resolves it: the desktop save
/// runs on a worker thread, which never saw the styles the editor seeds for its
/// own thread, and would measure every style with the fallback font.
fn sync_justified_attribute_insertion(doc: &mut Document) {
    use crate::entities::attribute::{
        attribute_text_start_in, definition_text_start_in, insertion_is_derived,
    };
    use document::types::Vector3;
    let styles = ResolvedStyles::of(doc);
    let same = |a: Vector3, b: Vector3| (a - b).length() <= 1e-9 * (1.0 + b.length());
    // The text is laid out only when the insertion point is still the
    // alignment point; a drawing from another program skips it.
    let fill = |insertion: Vector3, alignment: Vector3, start: &dyn Fn() -> Vector3| {
        if !same(insertion, alignment) {
            return None;
        }
        let start = start();
        (!same(start, alignment) && start.x.is_finite() && start.y.is_finite()).then_some(start)
    };
    let attribute_start = |a: &document::entities::AttributeEntity| {
        insertion_is_derived(a.horizontal_alignment, a.vertical_alignment, a.is_multiline)
            .then(|| {
                fill(a.insertion_point, a.alignment_point, &|| {
                    attribute_text_start_in(a, styles.get(&a.text_style))
                })
            })
            .flatten()
    };
    let definition_start = |a: &document::entities::AttributeDefinition| {
        insertion_is_derived(a.horizontal_alignment, a.vertical_alignment, a.is_multiline)
            .then(|| {
                fill(a.insertion_point, a.alignment_point, &|| {
                    definition_text_start_in(a, styles.get(&a.text_style))
                })
            })
            .flatten()
    };
    // Worked out on the shared document first; only what changes is then
    // taken mutably. An ATTRIB of an INSERT is found by its place in the list.
    let mut starts: Vec<(document::Handle, Option<usize>, Vector3)> = Vec::new();
    for entity in doc.entities() {
        match entity {
            EntityType::AttributeDefinition(a) => {
                if let Some(start) = definition_start(a) {
                    starts.push((a.common.handle, None, start));
                }
            }
            EntityType::AttributeEntity(a) => {
                if let Some(start) = attribute_start(a) {
                    starts.push((a.common.handle, None, start));
                }
            }
            EntityType::Insert(insert) => {
                for (index, a) in insert.attributes.iter().enumerate() {
                    if let Some(start) = attribute_start(a) {
                        starts.push((insert.common.handle, Some(index), start));
                    }
                }
            }
            _ => {}
        }
    }
    for &(handle, index, start) in &starts {
        match (doc.get_entity_mut(handle), index) {
            (Some(EntityType::AttributeDefinition(a)), None) => a.insertion_point = start,
            (Some(EntityType::AttributeEntity(a)), None) => a.insertion_point = start,
            (Some(EntityType::Insert(insert)), Some(index)) => {
                if let Some(a) = insert.attributes.get_mut(index) {
                    a.insertion_point = start;
                }
            }
            _ => {}
        }
    }
    let mut filled: Vec<_> = starts.into_iter().map(|(handle, ..)| handle).collect();
    filled.dedup();
    crate::entities::text_start::start_every_scale(doc, &filled);
}

/// Prepare captured save snapshots on demand. Keep the original capture point
/// (including documents whose tabs are later edited or closed), but only bake
/// the next document's styles/dimension blocks when its writer is ready.
/// Callers should finish writing and drop each prepared document before asking
/// for the next one; collecting this iterator would retain all baked copies.
pub fn prepare_save_batch<T>(
    snapshots: impl IntoIterator<Item = (T, Document, document::DxfVersion)>,
) -> impl Iterator<Item = (T, Document)> {
    snapshots
        .into_iter()
        .map(|(context, document, version)| (context, prepare_document_for_save(document, version)))
}

/// The bytes of a web autosave snapshot, and the warning for one that misses
/// something.
#[cfg(target_arch = "wasm32")]
pub async fn serialize_recovery_copy(
    path: Option<&Path>,
    prepared: &Document,
    ifccad_session: Option<&ocs_save::IfccadSession>,
) -> Result<(Vec<u8>, Option<String>), String> {
    let copy = recovery_copy(path, prepared, prepared.version, ifccad_session)?;
    let bytes = match copy.bytes {
        Some(bytes) => bytes,
        None => serialize_prepared_document(prepared, copy.ext, false, ifccad_session).await?,
    };
    Ok((bytes, copy.incomplete.as_deref().map(incomplete_recovery_copy)))
}

/// Web SAVE/AUTOSAVE: offload the DWG/DXF writer pass to the browser worker.
/// `prepared` comes from [`prepare_document_for_save`] — the serialization
/// itself (the expensive half) runs off the UI thread and the encoded bytes
/// come back here. Falls back to inline serialization when the worker cannot
/// spawn or errors, so a save never hard-fails just because the worker is
/// unavailable.
#[cfg(target_arch = "wasm32")]
pub async fn serialize_prepared_document(
    prepared: &Document,
    ext: &str,
    allow_conversion_loss: bool,
    ifccad_session: Option<&ocs_save::IfccadSession>,
) -> Result<Vec<u8>, String> {
    if let Some(session) = ifccad_session {
        session.check_destination(prepared, ext)?;
    }
    // A converter writes inline: the worker only carries the DWG/DXF writers,
    // and the user's "Save anyway" lives on this side.
    if let Some(format) = ocs_save::external_format(ext) {
        return ocs_save::write_external_for_edit(
            prepared,
            format,
            allow_conversion_loss,
            ifccad_session,
        );
    }
    let mut cad_copy;
    let prepared = if let Some(session) = ifccad_session {
        cad_copy = prepared.clone();
        session.prepare_cad_external_sources(&mut cad_copy)?;
        &cad_copy
    } else {
        prepared
    };
    let encoded = match ocs_save::encode_request(prepared, ext) {
        Ok(encoded) => encoded,
        // The worker cannot help if the document cannot even be encoded —
        // serialize inline from the document we still hold.
        Err(error) => {
            log::warn!("{error}; serializing inline");
            return ocs_save::serialize_document(prepared, ext);
        }
    };
    web_worker::serialize_document(encoded).await
}

// ── Post-load fixups ──────────────────────────────────────────────────────

/// Civil records kept as proxies become the records they stand for: a DXF has
/// no other form for them, and a program without the civil classes saves a
/// DWG so. As proxies they could not be read or added to (#6068).
pub fn take_back_civil_proxies(doc: &mut Document) {
    if let Err(error) = document::classes::aec::civil::adopt_proxies(doc) {
        log::warn!("civil proxies stay as they are: {error}");
    }
}

// Resolve the current text / dimension / multiline style from the handle the
// DWG header stores into the *name* the app reads. DXF stores these as names
// directly ($TEXTSTYLE / $DIMSTYLE / $CMLSTYLE), but DWG only stores handles,
// so without this the current-style markers (and any code keyed on the name)
// fall back to "Standard". Only overrides when the handle resolves, leaving the
// DXF-provided names intact.
pub fn fix_current_style_names(doc: &mut Document) {
    use document::objects::ObjectType;

    {
        // The style tables and the header are separate fields of the acadrust
        // document; borrow them through it, not through the whole Document.
        let doc: &mut document::CadDocument = &mut *doc;
        let h = doc.header.current_text_style_handle;
        if h.is_valid() {
            if let Some(name) = doc
                .text_styles
                .iter()
                .find(|s| s.handle == h)
                .map(|s| s.name.clone())
            {
                doc.header.current_text_style_name = name;
            }
        }
        let h = doc.header.current_dimstyle_handle;
        if h.is_valid() {
            if let Some(name) = doc
                .dim_styles
                .iter()
                .find(|s| s.handle == h)
                .map(|s| s.name.clone())
            {
                doc.header.current_dimstyle_name = name;
            }
        }
        let h = doc.header.current_multiline_style_handle;
        if h.is_valid() {
            if let Some(name) = doc.objects.values().find_map(|o| match o {
                ObjectType::MLineStyle(s) if s.handle == h => Some(s.name.clone()),
                _ => None,
            }) {
                doc.header.multiline_style = name;
            }
        }
    }

    // Current table / multileader style. DXF carries these as $CTABLESTYLE /
    // $CMLEADERSTYLE header vars (already read). DWG has no header field for
    // them — they live in the variable dictionary as DICTIONARYVAR entries
    // keyed "CTABLESTYLE" / "CMLEADERSTYLE". Resolve from there when present;
    // a missing entry simply leaves the existing value untouched.
    if let Some(v) = drawing_variable(doc, "CTABLESTYLE") {
        if !v.is_empty() {
            doc.header.current_table_style_name = v;
        }
    }
    if let Some(v) = drawing_variable(doc, "CMLEADERSTYLE") {
        if !v.is_empty() {
            doc.header.current_mleader_style_name = v;
        }
    }
    // The variables may carry the name in another case ("STANDARD"); the
    // current style is the record of that name, spelled as the record is.
    let record_name = |doc: &Document, table: bool, name: &str| {
        doc.objects.values().find_map(|o| match o {
            ObjectType::TableStyle(s) if table && s.name.eq_ignore_ascii_case(name) => {
                Some(s.name.clone())
            }
            ObjectType::MultiLeaderStyle(s) if !table && s.name.eq_ignore_ascii_case(name) => {
                Some(s.name.clone())
            }
            _ => None,
        })
    };
    if let Some(name) = record_name(doc, true, &doc.header.current_table_style_name) {
        doc.header.current_table_style_name = name;
    }
    if let Some(name) = record_name(doc, false, &doc.header.current_mleader_style_name) {
        doc.header.current_mleader_style_name = name;
    }
    reflect_current_annotation_scale(doc);
    reflect_sketch_settings(doc);
}

/// The current annotation scale lives in the variable dictionary as the name of
/// a scale record. The DWG reader brings it to the header; a DXF has no header
/// variable for it, so without this it opens at 1:1 and saves as 1:1. A name
/// the scale list does not hold leaves the header as it is.
fn reflect_current_annotation_scale(doc: &mut Document) {
    use document::objects::ObjectType;

    let Some(name) = drawing_variable(doc, "CANNOSCALE") else {
        return;
    };
    let Some(handle) = crate::entities::annotative::scale_handle_by_name(doc, name.trim()) else {
        return;
    };
    let Some(ObjectType::Scale(scale)) = doc.objects.get(&handle) else {
        return;
    };
    let (name, value) = (scale.name.clone(), scale.factor());
    doc.header.current_annotation_scale = name;
    doc.header.annotation_scale_value = value;
}

fn reflect_sketch_settings(doc: &mut Document) {
    let sketch_type = drawing_variable(doc, "SKPOLY")
        .and_then(|value| value.parse::<i16>().ok())
        .unwrap_or(doc.header.sketch_type)
        .clamp(0, 2);
    let increment = drawing_variable(doc, "SKETCHINC")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(doc.header.sketch_increment);
    let tolerance = drawing_variable(doc, "SKTOLERANCE")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
        .unwrap_or(doc.header.sketch_tolerance);
    doc.header.sketch_type = sketch_type;
    doc.header.sketch_increment = if increment.is_finite() && increment > 0.0 {
        increment
    } else {
        0.1
    };
    doc.header.sketch_tolerance = if tolerance.is_finite() {
        tolerance.clamp(0.0, 1.0)
    } else {
        0.5
    };
}

pub fn set_sketch_settings(
    doc: &mut Document,
    sketch_type: i16,
    increment: f64,
    tolerance: f64,
) {
    let sketch_type = sketch_type.clamp(0, 2);
    let increment = if increment.is_finite() && increment > 0.0 {
        increment
    } else {
        0.1
    };
    let tolerance = if tolerance.is_finite() {
        tolerance.clamp(0.0, 1.0)
    } else {
        0.5
    };
    doc.header.sketch_type = sketch_type;
    doc.header.sketch_increment = increment;
    doc.header.sketch_tolerance = tolerance;
    set_drawing_variable(doc, "SKPOLY", &sketch_type.to_string());
    set_drawing_variable(doc, "SKETCHINC", &increment.to_string());
    set_drawing_variable(doc, "SKTOLERANCE", &tolerance.to_string());
}

/// Materialise the current-style choices into their format-specific storage
/// before saving, treating the current-style *names* as the single source of
/// truth:
///
/// * text / dim / multiline live in the DWG header as **handles** — the writer
///   keeps a stored handle if it's still valid and otherwise falls back to
///   "Standard", so a Set Current change (which only updates the name) would be
///   lost. Re-resolve the handle from the name here so the change persists.
/// * table / multileader live in the **variable dictionary** (DICTIONARYVAR).
///
/// DXF additionally writes its own header vars from the names, so this keeps
/// every representation consistent.
fn sync_current_styles_on_save(doc: &mut Document) {
    use document::objects::ObjectType;

    // The renderer uses a closed filled arrow when a referenced block is
    // missing. Persist that same default instead of a dangling hard pointer:
    // Rhino otherwise drops every dimension using the affected DIMSTYLE.
    let block_handles: rustc_hash::FxHashSet<_> = doc
        .block_records
        .iter()
        .map(|record| record.handle)
        .collect();
    for style in doc.dim_styles.iter_mut() {
        for handle in [
            &mut style.dimblk,
            &mut style.dimblk1,
            &mut style.dimblk2,
            &mut style.dimldrblk,
        ] {
            if !handle.is_null() && !block_handles.contains(handle) {
                *handle = document::Handle::NULL;
            }
        }
    }

    let th = doc
        .text_styles
        .get(&doc.header.current_text_style_name)
        .map(|s| s.handle);
    if let Some(h) = th {
        doc.header.current_text_style_handle = h;
    }
    let dh = doc
        .dim_styles
        .get(&doc.header.current_dimstyle_name)
        .map(|s| s.handle);
    if let Some(h) = dh {
        doc.header.current_dimstyle_handle = h;
    }
    let mname = doc.header.multiline_style.clone();
    let mh = doc.objects.values().find_map(|o| match o {
        ObjectType::MLineStyle(s) if s.name.eq_ignore_ascii_case(&mname) => Some(s.handle),
        _ => None,
    });
    if let Some(h) = mh {
        doc.header.current_multiline_style_handle = h;
    }

    let table = doc.header.current_table_style_name.clone();
    let mleader = doc.header.current_mleader_style_name.clone();
    set_drawing_variable(doc, "CTABLESTYLE", &table);
    set_drawing_variable(doc, "CMLEADERSTYLE", &mleader);
    let annotation = doc.header.current_annotation_scale.clone();
    set_drawing_variable(doc, "CANNOSCALE", &annotation);
    let sketch_type = doc.header.sketch_type;
    let increment = doc.header.sketch_increment;
    let tolerance = doc.header.sketch_tolerance;
    set_sketch_settings(doc, sketch_type, increment, tolerance);
    drop_loaded_text_style_font_xdata(doc);
}

/// A text style's TrueType family and flags live in its `ACAD` xdata record,
/// which the writer builds from the style itself. A DXF read also keeps the
/// record it loaded, so writing that copy too would save a stale second
/// family, and after a switch to a stroke font, a family the style no longer
/// has. Drop the loaded copy when it holds only the font (family + flags).
fn drop_loaded_text_style_font_xdata(doc: &mut Document) {
    use document::xdata::XDataValue;
    let handles: Vec<_> = doc.text_styles.iter().map(|style| style.handle).collect();
    for handle in handles {
        let Some(xdata) = doc.object_xdata.get_mut(&handle) else {
            continue;
        };
        let font_only = xdata.get_record("ACAD").is_some_and(|record| {
            matches!(
                record.values.as_slice(),
                [XDataValue::String(_)] | [XDataValue::String(_), XDataValue::Integer32(_)]
            )
        });
        if font_only {
            xdata.remove_record("ACAD");
            if xdata.is_empty() {
                doc.object_xdata.remove(&handle);
            }
        }
    }
}

/// Recovery runs the codec's repair and reports what it did, and what it
/// left, through the drawing's notifications.
pub fn repair_drawing(doc: &mut Document) {
    let repair = doc.repair();
    for action in &repair.actions {
        doc.notifications.notify(
            document::notification::NotificationType::Warning,
            format!("Recovery repair: {action:?}"),
        );
    }
    for issue in &repair.unresolved {
        doc.notifications.notify(
            document::notification::NotificationType::Warning,
            format!("Recovery left unresolved: {}", issue.message),
        );
    }
}

/// The picture block of a dimension whose normal is not +Z is stored in the
/// dimension's OCS and drawn through that plane (with the dimension's
/// insertion point, rotation and scale). Pictures are kept in world
/// coordinates with no placement once open, so each such picture gets its
/// placement folded into its members. A picture several dimensions share is
/// moved once.
pub fn place_dimension_pictures_in_world(doc: &mut Document) {
    move_tilted_dimension_pictures(doc, |base| {
        let mut insert = crate::entities::block_ref::dimension_picture_insert(base, String::new());
        insert.insert_point = base.insertion_point;
        insert.normal = base.normal;
        insert.get_transform()
    });
}

/// The inverse of [`place_dimension_pictures_in_world`] for a save copy: the
/// picture of a dimension whose normal is not +Z goes back into the
/// dimension's OCS, as the file formats keep it.
pub fn place_dimension_pictures_in_ocs(doc: &mut Document) {
    move_tilted_dimension_pictures(doc, |base| {
        let ((xx, xy, xz), (yx, yy, yz)) =
            crate::entities::transform::ocs_axes((base.normal.x, base.normal.y, base.normal.z));
        let plane = crate::entities::transform::WorkingPlane::new(
            glam::DVec3::ZERO,
            glam::DVec3::new(xx, xy, xz),
            glam::DVec3::new(yx, yy, yz),
        );
        crate::entities::block_ref::dimension_picture_insert(base, String::new())
            .get_transform()
            .then(&plane.to_local_transform())
    });
}

/// Moves the members of each picture block of a dimension whose normal is
/// not +Z by `placement(dimension)`, and clears those dimensions' picture
/// placements.
fn move_tilted_dimension_pictures(
    doc: &mut Document,
    placement: impl Fn(&document::entities::dimension::DimensionBase) -> document::types::Transform,
) {
    let mut dimensions = Vec::new();
    let mut pictures: Vec<(String, document::types::Transform)> = Vec::new();
    for entity in doc.entities() {
        let EntityType::Dimension(dimension) = entity else {
            continue;
        };
        let base = dimension.base();
        let normal = base.normal;
        let name = base.block_name.trim();
        if name.is_empty() || (normal.x.abs() < 1e-12 && normal.y.abs() < 1e-12 && normal.z > 0.0) {
            continue;
        }
        dimensions.push(base.common.handle);
        if !pictures.iter().any(|(seen, _)| seen.eq_ignore_ascii_case(name)) {
            pictures.push((name.to_string(), placement(base)));
        }
    }
    for (name, transform) in pictures {
        let Some(record) = doc.block_records.get(&name) else {
            continue;
        };
        let members = record.entity_handles.clone();
        let transform = crate::entities::transform::EntityTransform::Affine(transform);
        for handle in members {
            if let Some(member) = doc.get_entity_mut(handle) {
                crate::entities::dispatch::apply_transform(member, &transform);
            }
        }
    }
    for handle in dimensions {
        if let Some(entity) = doc.get_entity_mut(handle) {
            crate::entities::dimension::clear_dim_picture_placement(entity);
        }
    }
}

/// Dimensions an older build rotated kept the rotation twice: in their
/// picture block's geometry and again as the picture's insertion rotation
/// (DXF 54), so the picture drew turned about the origin, away from the
/// dimension. A picture that lies at the definition point as stored, and
/// far from it once placed, drops its placement.
pub fn fix_double_placed_dimension_pictures(doc: &mut Document) {
    let mut doubled = Vec::new();
    for entity in doc.entities() {
        let EntityType::Dimension(dimension) = entity else {
            continue;
        };
        let base = dimension.base();
        let Some(placement) = crate::entities::dimension::dimension_picture_placement(base) else {
            continue;
        };
        let Some(record) = doc.block_records.get(&base.block_name) else {
            continue;
        };
        let target = base.definition_point;
        // The picture's lines (a point as a zero-length one).
        let segments: Vec<[document::types::Vector3; 2]> = record
            .entity_handles
            .iter()
            .filter_map(|handle| match doc.get_entity(*handle) {
                Some(EntityType::Line(line)) => Some([line.start, line.end]),
                Some(EntityType::Point(point)) => Some([point.location, point.location]),
                _ => None,
            })
            .collect();
        // The picture's nearest approach to the definition point.
        let gap = |placed: bool| {
            segments
                .iter()
                .map(|[a, b]| {
                    let (a, b) = if placed {
                        (placement.apply(*a), placement.apply(*b))
                    } else {
                        (*a, *b)
                    };
                    let along = b - a;
                    let length = along.dot(&along);
                    let t = if length > 0.0 {
                        ((target - a).dot(&along) / length).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    (a + along * t).distance(&target)
                })
                .fold(f64::INFINITY, f64::min)
        };
        let (stored, placed) = (gap(false), gap(true));
        if stored.is_finite() && stored * 10.0 < placed {
            doubled.push(base.common.handle);
        }
    }
    for handle in doubled {
        if let Some(entity) = doc.get_entity_mut(handle) {
            crate::entities::dimension::clear_dim_picture_placement(entity);
        }
    }
}

/// document's ViewportStatusFlags::from_bits() maps bit 0 → is_on and bit 15 → locked,
/// but the real DXF/DWG spec uses bit 15 (0x8000) → viewport on and bit 14 (0x4000) → locked.
/// Files from AutoCAD and other tools always set bit 15 for active viewports, leaving bit 0
/// clear, so document reads every such viewport as off.  Correct that here after loading.
pub fn fix_viewport_status_flags(doc: &mut Document) {
    // If bit 0 is not set but bit 15 is, this is an external-format viewport:
    // treat bit 15 as "on" and bit 14 as "locked". Only those viewports are
    // borrowed mutably, which keeps every other entity's verbatim record.
    let fix: Vec<_> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Viewport(vp) => Some((vp.common.handle, vp.status.to_bits())),
            _ => None,
        })
        .filter(|(_, bits)| (bits & 0x0001) == 0 && (bits & 0x8000) != 0)
        .collect();
    for (handle, bits) in fix {
        if let Some(EntityType::Viewport(vp)) = doc.get_entity_mut(handle) {
            vp.turn_on();
            vp.status.locked = (bits & 0x4000) != 0;
        }
    }
}

/// A DWG of release 2000 or older stores no list of a layout's viewports, so
/// its layouts open with none listed, and the first viewport added to one
/// (as `MVIEW` adds one) would head the list and be taken for its sheet.
/// List the viewports each such layout's block holds, in the block's order,
/// as reading a DXF does.
pub fn fix_empty_layout_viewport_lists(doc: &mut Document) {
    use document::objects::ObjectType;
    let lists: Vec<(document::Handle, Vec<document::Handle>)> = doc
        .objects
        .iter()
        .filter_map(|(handle, object)| {
            let ObjectType::Layout(layout) = object else {
                return None;
            };
            if !layout.viewports.is_empty() || layout.name.eq_ignore_ascii_case("Model") {
                return None;
            }
            let block = doc
                .block_records
                .iter()
                .find(|block| block.handle == layout.block_record)?;
            let viewports: Vec<document::Handle> = block
                .entity_handles
                .iter()
                .copied()
                .filter(|entity| matches!(doc.get_entity(*entity), Some(EntityType::Viewport(_))))
                .collect();
            (!viewports.is_empty()).then_some((*handle, viewports))
        })
        .collect();
    for (handle, viewports) in lists {
        if let Some(ObjectType::Layout(layout)) = doc.objects.get_mut(&handle) {
            layout.viewports = viewports;
        }
    }
}

/// Recover integer-valued AcDbPlotSettings fields that document can leave at
/// their defaults when a DXF writer right-aligns the value with leading spaces.
/// The raw pairs are preserved on Layout, so trim and parse those authoritative
/// values after loading. In particular, losing code 73 turns a 90°/270° sheet
/// back to 0° and makes a landscape layout render as portrait (#505).
/// A justified ATTDEF or ATTRIB keeps its text at its alignment point (DXF
/// group 11); the insertion point (group 10) is derived from it and the
/// text's size. A DXF may carry a stale group 10, which readers of DXF
/// ignore but readers of DWG draw from, so it is recomputed on reading a
/// DXF and a DWG written from it places the attribute where the DXF did
/// (#2728).
pub fn fix_dxf_attribute_insertion(doc: &mut Document) {
    use crate::entities::attribute::{
        attribute_text_start_in, definition_text_start_in, insertion_is_derived,
    };
    // Measured with the fonts the drawing's styles name: the loader runs on
    // a thread the editor never seeded, and the fallback font moved every
    // justified attribute of a drawing (#5267).
    let styles = ResolvedStyles::of(doc);
    // A point within a thousandth of the text height is the same point,
    // measured in another program's arithmetic: it stays as stored.
    let stale = |stored: document::types::Vector3,
                 derived: document::types::Vector3,
                 height: f64| {
        (stored - derived).length() > 1e-3 * height.abs() + 1e-9 * (1.0 + derived.length())
    };
    let attribute_start = |a: &document::entities::AttributeEntity| {
        insertion_is_derived(a.horizontal_alignment, a.vertical_alignment, a.is_multiline)
            .then(|| attribute_text_start_in(a, styles.get(&a.text_style)))
            .filter(|start| stale(a.insertion_point, *start, a.height))
    };
    let definition_text_start = |a: &document::entities::AttributeDefinition| {
        definition_text_start_in(a, styles.get(&a.text_style))
    };
    // Only what changes is written back: an entity taken mutably loses the
    // record it was read from.
    let handles: Vec<document::Handle> = doc
        .entities()
        .filter(|e| match e {
            EntityType::AttributeDefinition(a) => {
                insertion_is_derived(a.horizontal_alignment, a.vertical_alignment, a.is_multiline)
                    && stale(a.insertion_point, definition_text_start(a), a.height)
            }
            EntityType::AttributeEntity(a) => attribute_start(a).is_some(),
            EntityType::Insert(insert) => insert
                .attributes
                .iter()
                .any(|a| attribute_start(a).is_some()),
            _ => false,
        })
        .map(|e| e.common().handle)
        .collect();
    for handle in handles {
        match doc.get_entity_mut(handle) {
            Some(EntityType::AttributeDefinition(a)) => {
                a.insertion_point = definition_text_start(a)
            }
            Some(EntityType::AttributeEntity(a)) => {
                if let Some(start) = attribute_start(a) {
                    a.insertion_point = start;
                }
            }
            Some(EntityType::Insert(insert)) => {
                for a in &mut insert.attributes {
                    if let Some(start) = attribute_start(a) {
                        a.insertion_point = start;
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn fix_dxf_layout_plot_settings(doc: &mut Document) {
    use document::objects::{ObjectType, PlotFlags};

    for object in doc.objects.values_mut() {
        let ObjectType::Layout(layout) = object else {
            continue;
        };
        let Some(codes) = layout.raw_plot_settings_codes.as_ref() else {
            continue;
        };

        for (code, value) in codes {
            match *code {
                70 => {
                    if let Ok(value) = value.trim().parse::<i32>() {
                        layout.plot_flags = PlotFlags::from_bits(value);
                    }
                }
                72 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.plot_paper_units = value;
                    }
                }
                73 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.plot_rotation = value;
                    }
                }
                74 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.plot_type = value;
                    }
                }
                75 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.plot_scale_type = value;
                    }
                }
                76 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.shade_plot_mode = value;
                    }
                }
                77 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.shade_plot_resolution = value;
                    }
                }
                78 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.shade_plot_dpi = value;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod dimension_arrow_save_tests {
    use super::*;
    use document::{
        entities::{Dimension, DimensionLinear},
        tables::{BlockRecord, DimStyle},
        types::Vector3,
        Handle,
    };

    fn document_with_missing_arrows() -> Document {
        let mut doc = Document::new();
        let mut style = DimStyle::new("MissingArrows");
        style.handle = doc.allocate_handle();
        style.dimblk = Handle::new(0xDEAD);
        style.dimblk1 = Handle::new(0xDEAE);
        style.dimblk2 = Handle::new(0xDEAF);
        style.dimldrblk = Handle::new(0xDEB0);
        doc.dim_styles.add(style).unwrap();
        let mut dimension =
            DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(100.0, 0.0, 0.0));
        dimension.base.style_name = "MissingArrows".to_string();
        dimension.definition_point = Vector3::new(0.0, 20.0, 0.0);
        dimension.base.definition_point = dimension.definition_point;
        dimension.base.text_middle_point = Vector3::new(50.0, 20.0, 0.0);
        doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
            dimension,
        ))))
        .unwrap();
        doc
    }

    #[test]
    fn missing_dimension_arrow_blocks_use_the_renderers_default_on_save() {
        let mut doc = document_with_missing_arrows();
        sync_current_styles_on_save(&mut doc);
        let style = doc.dim_styles.get("MissingArrows").unwrap();
        assert!(
            [style.dimblk, style.dimblk1, style.dimblk2, style.dimldrblk]
                .iter()
                .all(|handle| handle.is_null())
        );
    }

    #[test]
    fn valid_custom_dimension_arrow_blocks_and_metrics_are_preserved() {
        let mut doc = document_with_missing_arrows();
        let mut block = BlockRecord::new("CustomArrow");
        block.handle = doc.allocate_handle();
        let handle = block.handle;
        doc.block_records.add(block).unwrap();
        let style = doc.dim_styles.get_mut("MissingArrows").unwrap();
        style.dimblk = handle;
        style.dimblk1 = handle;
        style.dimblk2 = handle;
        style.dimldrblk = handle;
        style.dimsah = true;
        style.dimasz = 6.0;
        style.dimtxt = 3.0;
        style.dimscale = 15.0;

        sync_current_styles_on_save(&mut doc);
        let style = doc.dim_styles.get("MissingArrows").unwrap();
        assert_eq!(
            [style.dimblk, style.dimblk1, style.dimblk2, style.dimldrblk],
            [handle; 4]
        );
        assert!(style.dimsah);
        assert_eq!(
            (style.dimasz, style.dimtxt, style.dimscale),
            (6.0, 3.0, 15.0)
        );
    }

    #[test]
    fn dwg_and_dxf_saves_do_not_emit_missing_dimension_arrow_references() {
        let doc = document_with_missing_arrows();
        for ext in ["dwg", "dxf"] {
            let bytes = save_to_bytes(&doc, ext, document::DxfVersion::AC1032).unwrap();
            let loaded = if ext == "dwg" {
                DwgReader::from_stream(std::io::Cursor::new(bytes))
                    .read()
                    .unwrap()
            } else {
                DxfReader::from_reader(std::io::Cursor::new(bytes))
                    .unwrap()
                    .read()
                    .unwrap()
            };
            assert_eq!(
                loaded
                    .entities()
                    .filter(|entity| matches!(entity, EntityType::Dimension(_)))
                    .count(),
                1
            );
            let style = loaded.dim_styles.get("MissingArrows").unwrap();
            assert!(
                [style.dimblk, style.dimblk1, style.dimblk2, style.dimldrblk]
                    .iter()
                    .all(|handle| handle.is_null()),
                "{ext}"
            );

            let path =
                std::env::temp_dir().join(format!("ocs_dim_arrows_{}.{ext}", std::process::id()));
            save_as_version(&doc, &path, document::DxfVersion::AC1032).unwrap();
            let loaded = load_file(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            assert_eq!(
                loaded
                    .entities()
                    .filter(|entity| matches!(entity, EntityType::Dimension(_)))
                    .count(),
                1
            );
            let style = loaded.dim_styles.get("MissingArrows").unwrap();
            assert!(
                [style.dimblk, style.dimblk1, style.dimblk2, style.dimldrblk]
                    .iter()
                    .all(|handle| handle.is_null()),
                "disk {ext}"
            );
        }
        assert_eq!(
            doc.dim_styles.get("MissingArrows").unwrap().dimblk,
            Handle::new(0xDEAD)
        );
    }
}

#[cfg(test)]
mod layer_roundtrip_tests {
    use super::*;
    use document::tables::layer::Layer as DocLayer;

    // Add `count` new layers the way the UI does (allocate_handle, then add),
    // round-trip through `ext`, and return whether every one survived.
    fn roundtrip_layers(ext: &str, count: usize) -> bool {
        let mut doc = Document::new();
        crate::io::linetypes::populate_document(&mut doc);
        let names: Vec<String> = (0..count).map(|n| format!("Layer{}", n + 1)).collect();
        for name in &names {
            let mut dl = DocLayer::new(name);
            dl.handle = doc.allocate_handle();
            doc.layers.add(dl).unwrap();
        }
        let path = std::env::temp_dir().join(format!("ocs_layer_rt_{count}.{ext}"));
        save_as_version(&doc, &path, document::DxfVersion::AC1032).expect("save");
        let loaded = load_file(&path).expect("load");
        let _ = std::fs::remove_file(&path);
        names.iter().all(|n| loaded.layers.contains(n))
    }

    #[test]
    fn dwg_preserves_new_layer() {
        assert!(
            roundtrip_layers("dwg", 1),
            "DWG dropped the new layer (issue #67)"
        );
    }

    #[test]
    fn dxf_preserves_new_layer() {
        assert!(roundtrip_layers("dxf", 1), "DXF dropped the new layer");
    }

    // Each new layer must get a distinct handle, or they collide and all but
    // the last are dropped on a handle-based DWG save (issue #67).
    #[test]
    fn dwg_preserves_multiple_new_layers() {
        assert!(
            roundtrip_layers("dwg", 3),
            "DWG dropped colliding new layers (issue #67)"
        );
    }
}

#[cfg(test)]
pub mod pre_r2000_layer_plot_tests {
    use crate::io::test_support::*;
    use super::*;
    use document::types::DxfVersion;

    /// The LAYER record only grew a plot flag in R2000. Reading an R14 drawing
    /// must therefore leave every layer plottable — reading the missing bit as
    /// "don't plot" blanked the whole sheet in PLOT, the preview and QUICKPRINT
    /// while the drawing still looked right on screen (display and plot
    /// visibility are separate flags).
    #[test]
    fn an_r14_drawing_reads_back_with_every_layer_plottable() {
        let doc = drawing_with_layers();
        let path = saved_path("r14_bytes", DxfVersion::AC1014);
        save_as_version(&doc, &path, DxfVersion::AC1014).expect("save R14 DWG");
        let bytes = std::fs::read(&path).expect("read R14 DWG");
        let _ = std::fs::remove_file(&path);
        assert_eq!(&bytes[..6], b"AC1014", "writer did not emit an R14 header");

        let loaded = load_bytes("r14.dwg", bytes).expect("load R14 DWG");
        assert_eq!(loaded.version, DxfVersion::AC1014);
        assert!(
            loaded.layers.iter().all(|layer| layer.is_plottable),
            "an R14 layer came back unplottable: {:?}",
            loaded
                .layers
                .iter()
                .filter(|layer| !layer.is_plottable)
                .map(|layer| layer.name.clone())
                .collect::<Vec<_>>()
        );
    }

    /// R13 carries the same four-bit LAYER record as R14, and a path-based open
    /// runs its fixes through `finalize_loaded_outcome` rather than
    /// `load_bytes`, so this covers that second entry point too.
    #[test]
    fn an_r13_drawing_reads_back_with_every_layer_plottable() {
        let doc = drawing_with_layers();
        let path = saved_path("r13_path", DxfVersion::AC1012);
        save_as_version(&doc, &path, DxfVersion::AC1012).expect("save R13 DWG");
        let loaded = load_file(&path).expect("load R13 DWG");
        let _ = std::fs::remove_file(&path);
        assert!(
            loaded.layers.iter().all(|layer| layer.is_plottable),
            "an R13 layer came back unplottable"
        );
    }

    /// From R2000 on the flag is in the file, so what the file says wins — a
    /// layer stored unplottable (DEFPOINTS, say) must stay unplottable.
    #[test]
    fn a_modern_drawing_keeps_the_plot_flag_it_stored() {
        let mut doc = drawing_with_layers();
        doc.layers.get_mut("FINE").unwrap().is_plottable = false;
        let path = saved_path("modern", DxfVersion::AC1032);
        save_as_version(&doc, &path, DxfVersion::AC1032).expect("save R2018 DWG");
        let loaded = load_file(&path).expect("load R2018 DWG");
        let _ = std::fs::remove_file(&path);
        assert!(!loaded.layers.get("FINE").unwrap().is_plottable);
        assert!(loaded.layers.get("COARSE").unwrap().is_plottable);
    }
}

// ── Save-pipeline prepare tests ────────────────────────────────────────────
//
// `prepare_document_for_save` is the extracted app-side half of the save
// pipeline, shared by the inline `save_to_bytes` and the web worker offload —
// these pin the behaviours both routes depend on.

#[cfg(test)]
mod prepare_save_tests {
    use crate::io::test_support::*;
    use super::*;
    use document::entities::{Dimension, DimensionLinear};
    use document::tables::TextStyle;
    use document::types::Vector3;

    #[test]
    fn save_batch_preserves_captured_contents_and_matches_eager_writer_output() {
        let (mut live, handle) = batch_dimension_document(0.0);
        let captured = live.clone();
        let expected = prepare_document_for_save(captured.clone(), document::DxfVersion::AC1027);
        live.remove_entity(handle);
        drop(live); // Closing or editing the tab cannot alter the captured copy.
        let (context, actual) =
            prepare_save_batch(vec![(7, captured, document::DxfVersion::AC1027)])
                .next()
                .unwrap();
        assert_eq!(context, 7);
        assert!(actual.get_entity(handle).is_some());
        for ext in ["dxf", "dwg"] {
            assert_eq!(
                ocs_save::serialize_document(&actual, ext).unwrap(),
                ocs_save::serialize_document(&expected, ext).unwrap(),
                "{ext} output changed"
            );
        }
    }

    // The live document must never observe the save preparation: version
    // stamp, style sync and dimension baking all happen on the clone only.
    #[test]
    fn prepare_stamps_version_and_leaves_live_document_untouched() {
        let mut doc = Document::new();
        doc.version = document::DxfVersion::AC1027;
        let prepared = prepare_document_for_save(doc.clone(), document::DxfVersion::AC1032);
        assert_eq!(prepared.version, document::DxfVersion::AC1032);
        assert_eq!(doc.version, document::DxfVersion::AC1027);
    }

    // The current text style marker must resolve from its name to the table
    // entry's handle on the prepared clone (the DWG header stores a handle),
    // while the live document keeps its previous marker.
    #[test]
    fn prepare_syncs_current_style_markers() {
        let mut doc = Document::new();
        crate::io::linetypes::populate_document(&mut doc);
        let mut style = TextStyle::new("ANNOT");
        style.handle = doc.allocate_handle();
        let style_handle = style.handle;
        doc.text_styles.add(style).unwrap();
        doc.header.current_text_style_name = "ANNOT".to_string();
        let live_handle = doc.header.current_text_style_handle;
        let prepared = prepare_document_for_save(doc.clone(), doc.version);
        assert_eq!(prepared.header.current_text_style_handle, style_handle);
        assert_eq!(doc.header.current_text_style_handle, live_handle);
    }

    /// One definition with no body members, or with an ATTDEF in its body.
    fn define(doc: &mut Document, name: &str, attribute_tag: Option<&str>) {
        let mut record = document::tables::BlockRecord::new(name);
        record.handle = doc.allocate_handle();
        doc.block_records.add(record).unwrap();
        let owner = doc.block_records.get(name).unwrap().handle;
        let mut marker = document::entities::Block::new(name, Vector3::ZERO);
        marker.common.handle = doc.allocate_handle();
        marker.common.owner_handle = owner;
        doc.add_entity(EntityType::Block(Box::new(marker))).unwrap();
        if let Some(tag) = attribute_tag {
            let mut attdef = document::entities::AttributeDefinition::new(
                tag.into(),
                "Prompt".into(),
                "".into(),
            );
            attdef.common.handle = doc.allocate_handle();
            attdef.common.owner_handle = owner;
            doc.add_entity(EntityType::AttributeDefinition(Box::new(attdef)))
                .unwrap();
        }
        let mut end = document::entities::BlockEnd::new();
        end.common.handle = doc.allocate_handle();
        end.common.owner_handle = owner;
        doc.add_entity(EntityType::BlockEnd(end)).unwrap();
    }

    fn marker(prepared: &Document, name: &str) -> bool {
        prepared
            .block_records
            .get(name)
            .unwrap()
            .flags
            .has_attributes
    }

    // The marker a DXF file writes for a definition comes from the record, so
    // preparation puts each record in line with its own body — in both
    // directions — and leaves the live document as it found it.
    #[test]
    fn prepare_takes_the_attribute_marker_from_each_definition_body() {
        let mut doc = Document::new();
        crate::io::linetypes::populate_document(&mut doc);
        define(&mut doc, "TAGGED", Some("TAG"));
        define(&mut doc, "PLAIN", None);
        doc.block_records
            .get_mut("TAGGED")
            .unwrap()
            .flags
            .has_attributes = false;
        doc.block_records
            .get_mut("PLAIN")
            .unwrap()
            .flags
            .has_attributes = true;
        let version = doc.version;
        let prepared = prepare_document_for_save(doc.clone(), version);
        assert!(
            marker(&prepared, "TAGGED"),
            "a body that declares an attribute marks the record"
        );
        assert!(
            !marker(&prepared, "PLAIN"),
            "a body without one leaves the record unmarked"
        );
        assert!(
            doc.block_records.get("PLAIN").unwrap().flags.has_attributes,
            "the live document keeps the marker it had"
        );
    }

    // An external reference's body is not this drawing's to describe: the save
    // copy strips what resolving it merged in, so the marker its own file said
    // has to survive preparation rather than be read off an empty body.
    #[test]
    fn prepare_leaves_an_external_reference_marker_alone() {
        let mut doc = Document::new();
        crate::io::linetypes::populate_document(&mut doc);
        let mut record = document::tables::BlockRecord::new("XREFED");
        record.handle = doc.allocate_handle();
        record.flags.is_xref = true;
        record.flags.has_attributes = true;
        doc.block_records.add(record).unwrap();
        let mut overlay = document::tables::BlockRecord::new("OVERLAYED");
        overlay.handle = doc.allocate_handle();
        overlay.flags.is_xref_overlay = true;
        overlay.flags.has_attributes = true;
        doc.block_records.add(overlay).unwrap();
        let version = doc.version;
        let prepared = prepare_document_for_save(doc, version);
        assert!(
            marker(&prepared, "XREFED"),
            "the reference keeps the marker its file declared"
        );
        assert!(
            marker(&prepared, "OVERLAYED"),
            "the overlay keeps the marker its file declared"
        );
    }

    // The whole point of the split: the inline fallback (`save_to_bytes`) and
    // the worker route (`prepare_document_for_save` → `ocs_save` on the
    // worker) must produce identical bytes for the same input.
    /// S5: DXF R14 and older have no `$HYPERLINKBASE`; R2000 DXF keeps it.
    #[test]
    fn dxf_r14_loses_the_hyperlink_base_but_r2000_keeps_it() {
        let info = document::document::SummaryInfo {
            hyperlink_base: "C:/docs".into(),
            ..Default::default()
        };
        assert_eq!(
            drawing_properties_lost_on_save(&info, "", document::DxfVersion::AC1014, true),
            1
        );
        assert_eq!(
            drawing_properties_lost_on_save(&info, "", document::DxfVersion::AC1015, true),
            0
        );
    }

    /// S5: DWG R2000 stores the header copy of the hyperlink base, so it is
    /// lost only when that copy is empty; DWG R14 stores neither.
    #[test]
    fn dwg_r2000_keeps_the_hyperlink_base_when_the_header_holds_it() {
        use document::DxfVersion::{AC1014, AC1015};
        let mut info = document::document::SummaryInfo {
            hyperlink_base: "C:/docs".into(),
            ..Default::default()
        };
        assert_eq!(
            drawing_properties_lost_on_save(&info, "C:/docs", AC1015, false),
            0
        );
        assert_eq!(drawing_properties_lost_on_save(&info, "", AC1015, false), 1);
        assert_eq!(
            drawing_properties_lost_on_save(&info, "C:/docs", AC1014, false),
            1
        );
        info.hyperlink_base.clear();
        assert_eq!(
            drawing_properties_lost_on_save(&info, "D:/base", AC1015, false),
            0
        );
        assert_eq!(
            drawing_properties_lost_on_save(&info, "D:/base", AC1014, true),
            1
        );
        assert_eq!(drawing_properties_lost_on_save(&info, "", AC1014, true), 0);
    }

    /// A shared *D picture is stored in the dimension's local XY plane.
    /// Opening it puts the line in XZ exactly once, including the offset.
    /// Saving must put only the copy back into local coordinates (#5433).
    #[test]
    fn shared_dimension_picture_round_trips_through_its_plane_once() {
        use document::entities::Line;
        use document::tables::BlockRecord;

        let mut doc = Document::new();
        let mut block = BlockRecord::new("*D1");
        block.handle = doc.allocate_handle();
        let mut line = Line::from_coords(10.0, 34.0, 0.0, 80.0, 34.0, 0.0);
        line.common.owner_handle = block.handle;
        doc.block_records.add(block).unwrap();
        let handle = doc.add_entity(EntityType::Line(line)).unwrap();

        let world = |x, z| Vector3::new(x, 0.0, z);
        let mut dim = DimensionLinear::new(world(10.0, 20.0), world(80.0, 20.0));
        dim.definition_point = world(80.0, 40.0);
        dim.base.definition_point = dim.definition_point;
        dim.base.normal = Vector3::new(0.0, -1.0, 0.0);
        dim.base.insertion_point = Vector3::new(0.0, 6.0, 0.0);
        dim.base.block_name = "*D1".into();
        for _ in 0..2 {
            doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim.clone()))))
                .unwrap();
        }

        let check = |drawing: &Document, start: Vector3, end: Vector3| {
            let Some(EntityType::Line(line)) = drawing.get_entity(handle) else {
                panic!("missing dimension line");
            };
            assert_eq!(line.start, start);
            assert_eq!(line.end, end);
            let mut owners = 0;
            for entity in drawing.entities() {
                if let EntityType::Dimension(d) = entity {
                    assert_eq!(d.base().block_name, "*D1");
                    assert_eq!(d.base().insertion_point, Vector3::ZERO);
                    owners += 1;
                }
            }
            assert_eq!(owners, 2);
        };
        normalize_block_origins(&mut doc);
        check(&doc, world(10.0, 40.0), world(80.0, 40.0));

        let mut saved = prepare_document_for_save(doc.clone(), document::DxfVersion::AC1032);
        check(&doc, world(10.0, 40.0), world(80.0, 40.0));
        check(
            &saved,
            Vector3::new(10.0, 40.0, 0.0),
            Vector3::new(80.0, 40.0, 0.0),
        );
        normalize_block_origins(&mut saved);
        check(&saved, world(10.0, 40.0), world(80.0, 40.0));
    }

    #[test]
    fn save_to_bytes_equals_prepare_then_shared_serialize() {
        let mut doc = Document::new();
        crate::io::linetypes::populate_document(&mut doc);
        let mut dim =
            DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        dim.base.common.handle = doc.allocate_handle();
        doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim))))
            .unwrap();
        for ext in ["dwg", "dxf"] {
            let inline = save_to_bytes(&doc, ext, document::DxfVersion::AC1032).expect("inline");
            let prepared = prepare_document_for_save(doc.clone(), document::DxfVersion::AC1032);
            let shared = ocs_save::serialize_document(&prepared, ext).expect("shared");
            assert_eq!(
                inline, shared,
                "inline and shared serialize diverge for {ext}"
            );
        }
    }

    #[test]
    fn a_drawing_of_an_unknown_release_is_saved_in_the_current_one() {
        // An R2.x DXF, as TQS still exports its drawings.
        let source = [
            "0", "SECTION", "2", "HEADER", "9", "$ACADVER", "1", "AC1002", "0", "ENDSEC",
            "0", "SECTION", "2", "ENTITIES", "0", "LINE", "8", "0", "10", "0.0", "20", "0.0",
            "11", "10.0", "21", "0.0", "0", "ENDSEC", "0", "EOF",
        ]
        .join("\n");
        let doc = load_bytes("old.dxf", source.as_bytes().to_vec()).expect("load");
        assert_eq!(doc.version, document::DxfVersion::Unknown);
        let dxf = save_to_bytes(&doc, "dxf", doc.version).expect("dxf");
        let text = String::from_utf8_lossy(&dxf);
        assert!(text.contains("AC1032"), "header version not written");
        assert!(!text.contains("UNKNOWN"), "unknown version written");
        save_to_bytes(&doc, "dwg", doc.version).expect("dwg");
    }
}

#[cfg(test)]
pub mod dxf_annotation_scale_tests {
    use crate::io::test_support::*;
    use super::*;
    use document::objects::Scale;

    #[test]
    fn a_dxf_opens_at_its_saved_annotation_scale() {
        let doc = reopened_at("1:100", Some(Scale::new("1:100", 1.0, 100.0)));
        assert_eq!(doc.header.current_annotation_scale, "1:100");
        assert!((doc.header.annotation_scale_value - 0.01).abs() < 1e-12);
        assert_eq!(doc.drawing_variable("CANNOSCALE"), Some("1:100"));
    }

    #[test]
    fn a_dxf_keeps_its_annotation_scale_through_another_save() {
        let doc = reopened_at("1:100", Some(Scale::new("1:100", 1.0, 100.0)));
        let bytes = save_to_bytes(&doc, "dxf", document::DxfVersion::AC1027).expect("save");
        let again = load_bytes("drawing.dxf", bytes).expect("open");
        assert_eq!(again.header.current_annotation_scale, "1:100");
        assert_eq!(again.drawing_variable("CANNOSCALE"), Some("1:100"));
    }

    #[test]
    fn a_dxf_annotation_scale_takes_the_spelling_of_its_record() {
        let doc = reopened_at("detail", Some(Scale::new("DETAIL", 1.0, 20.0)));
        assert_eq!(doc.header.current_annotation_scale, "DETAIL");
    }

    #[test]
    fn a_dxf_annotation_scale_missing_from_the_list_stays_at_the_default() {
        let default = Document::new();
        let doc = reopened_at("no such scale", None);
        assert_eq!(
            doc.header.current_annotation_scale,
            default.header.current_annotation_scale
        );
        assert_eq!(
            doc.header.annotation_scale_value,
            default.header.annotation_scale_value
        );
    }
}

#[cfg(test)]
mod ole_save_loss_tests {
    use document::types::Vector3;

    /// An OLE2FRAME as read from a file, with a synthetic (non-image) payload.
    fn read_frame() -> document::entities::Ole2Frame {
        let image = super::ole_embed::EmbeddedImage {
            bytes: vec![7; 600],
            pixel_width: 1,
            pixel_height: 1,
            name: "synthetic.png".into(),
            source: None,
        };
        let built = super::ole_embed::build_embedded_ole(
            &image,
            Vector3::new(0.0, 10.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        );
        let mut frame = document::entities::Ole2Frame::new();
        frame.set_payload(&built.encoded_payload());
        frame
    }

    fn dropped(frame: document::entities::Ole2Frame) -> usize {
        let mut doc = document::Document::new();
        doc.dwg_source_version = Some(document::DxfVersion::AC1032);
        doc.add_entity(document::EntityType::Ole2Frame(Box::new(frame)))
            .unwrap();
        super::dropped_on_save_count(&doc, document::DxfVersion::AC1032, false)
    }

    // #2862: a rebuilt compound file is dropped by other DWG readers, so a
    // read frame whose storage changed must be reported even on a same-version save.
    #[test]
    fn rebuilt_ole_storage_is_reported_as_a_save_loss() {
        assert_eq!(dropped(read_frame()), 0);
        let mut edited = read_frame();
        edited.storage.trailing_records =
            document::compound_file::BinaryRecord::split(&[1, 2, 3], 4096);
        assert_eq!(dropped(edited), 1);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod atomic_write_tests {
    use super::write_file_atomic;

    #[test]
    fn write_file_atomic_creates_and_replaces_without_temp_residue() {
        let root = std::env::temp_dir().join(format!("ocs-atomic-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let missing = root.join("missing").join("nope.bin");
        assert!(write_file_atomic(&missing, b"x").is_err());
        assert!(!root.join("missing").exists());
        let target = root.join("nested").join("data.bin");
        std::fs::create_dir_all(target.parent().unwrap()).expect("create test parent dir");
        write_file_atomic(&target, b"first").expect("initial atomic write");
        assert_eq!(std::fs::read(&target).unwrap(), b"first");
        write_file_atomic(&target, b"second").expect("overwrite atomic write");
        assert_eq!(std::fs::read(&target).unwrap(), b"second");
        let entries: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["data.bin".to_string()]);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod justified_attribute_save_tests {
    use super::*;
    use document::entities::{
        AttributeDefinition, AttributeEntity, Insert,
        HorizontalAlignment as HA, VerticalAlignment as VA,
    };
    use document::types::Vector3;

    fn centred(a: &mut AttributeEntity, at: Vector3) {
        a.horizontal_alignment = HA::Center;
        a.vertical_alignment = VA::Middle;
        a.height = 2.5;
        a.insertion_point = at;
        a.alignment_point = at;
    }

    /// Finding 162: a middle-centre attribute made with its insertion point
    /// at the alignment point is saved with a baseline start left of and
    /// below the alignment point; the alignment point stays.
    #[test]
    fn save_fills_the_insertion_point_of_a_centred_attribute_left_at_its_alignment() {
        let mut doc = Document::new();
        let at = Vector3::new(10.0, 20.0, 0.0);
        let mut insert = Insert::new("PANEL", Vector3::new(0.0, 0.0, 0.0));
        let mut stale = AttributeEntity::new("IDX".into(), "12".into());
        centred(&mut stale, at);
        let mut kept = AttributeEntity::new("POWER".into(), "600".into());
        centred(&mut kept, at);
        kept.insertion_point = Vector3::new(7.0, 19.0, 0.0);
        insert.attributes.push(stale);
        insert.attributes.push(kept);
        doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        let mut def = AttributeDefinition::new("IDX".into(), "Index".into(), "0".into());
        def.horizontal_alignment = HA::Center;
        def.vertical_alignment = VA::Middle;
        def.height = 2.5;
        def.insertion_point = at;
        def.alignment_point = at;
        doc.add_entity(EntityType::AttributeDefinition(Box::new(def))).unwrap();

        let saved = prepare_document_for_save(doc, document::DxfVersion::AC1032);
        let insert = saved
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) => Some(i.clone()),
                _ => None,
            })
            .expect("insert");
        let idx = &insert.attributes[0];
        assert_eq!(idx.alignment_point, at, "the alignment point stays");
        assert!(
            idx.insertion_point.x < at.x - 0.5 && idx.insertion_point.y < at.y - 0.5,
            "the baseline start is left of and below the centre, got {:?}",
            idx.insertion_point
        );
        assert_eq!(
            insert.attributes[1].insertion_point,
            Vector3::new(7.0, 19.0, 0.0),
            "a computed insertion point is kept"
        );
        let def = saved
            .entities()
            .find_map(|e| match e {
                EntityType::AttributeDefinition(d) => Some(d.clone()),
                _ => None,
            })
            .expect("attdef");
        assert!(def.insertion_point.x < at.x - 0.5, "ATTDEF too: {:?}", def.insertion_point);
    }

    /// A new annotative text is saved with a start at each of its scales, as
    /// far from its point as its letters reach there.
    #[test]
    fn save_starts_a_centred_annotative_text_at_every_scale() {
        use crate::entities::annotative::{create_annotation_context, ensure_scale_object};
        use document::entities::{Text, TextHorizontalAlignment};
        use document::objects::{ObjectContextKind, ObjectType, Scale};
        let mut doc = Document::new();
        let small = ensure_scale_object(&mut doc, &Scale::new("1:10", 1.0, 10.0));
        let large = ensure_scale_object(&mut doc, &Scale::new("1:100", 1.0, 100.0));
        let at = Vector3::new(100.0, 0.0, 0.0);
        let mut text = Text::with_value("ABCD", at).with_height(25.0);
        text.horizontal_alignment = TextHorizontalAlignment::Center;
        text.alignment_point = Some(at);
        let text = doc.add_entity(EntityType::Text(Box::new(text))).unwrap();
        for scale in [small, large] {
            assert!(create_annotation_context(&mut doc, text, scale));
        }

        let saved = prepare_document_for_save(doc, document::DxfVersion::AC1032);
        let Some(EntityType::Text(text)) = saved.get_entity(text) else {
            panic!("the text is saved");
        };
        let half = at.x - text.insertion_point.x;
        assert!(half > 25.0, "four letters 25 high: {half}");
        for (scale, times) in [(small, 1.0), (large, 10.0)] {
            let start = saved.objects.values().find_map(|object| match object {
                ObjectType::ObjectContextData(leaf) if leaf.scale == scale => match &leaf.kind {
                    ObjectContextKind::Text { insertion, .. } => Some(insertion.x),
                    _ => None,
                },
                _ => None,
            });
            let start = start.expect("the text at the scale");
            assert!(
                (at.x - start - half * times).abs() < 1e-6,
                "{times}: {start}, {half}"
            );
        }
    }

    /// #3845: the desktop save (`save_as_version`, on a thread of its own as
    /// the editor's save worker) writes the baseline start of a centred ATTRIB,
    /// ATTDEF and TEXT made with the alignment point in both, measured with
    /// the font of the attribute's own style; the alignment point stays.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn desktop_save_writes_the_baseline_start_of_centred_text_and_attributes() {
        use document::entities::{
            Block, Text, TextHorizontalAlignment as THA, TextVerticalAlignment as TVA,
        };
        let mut doc = Document::new();
        let mut style = document::tables::TextStyle::new("Labels");
        style.font_file = "arial.ttf".to_owned();
        style.handle = doc.allocate_handle();
        doc.text_styles.add(style).unwrap();
        let style = crate::entities::text_support::resolve_text_style("Labels", &doc);

        let mut record = document::tables::BlockRecord::new("CABINET");
        record.handle = doc.allocate_handle();
        doc.block_records.add(record).unwrap();
        let owner = doc.block_records.get("CABINET").unwrap().handle;
        let mut marker = Block::new("CABINET", Vector3::ZERO);
        marker.common.handle = doc.allocate_handle();
        marker.common.owner_handle = owner;
        doc.add_entity(EntityType::Block(Box::new(marker))).unwrap();
        let centre = Vector3::new(0.0, 200.0, 0.0);
        let mut def = AttributeDefinition::new("CAB".into(), "Cabinet".into(), String::new());
        def.horizontal_alignment = HA::Center;
        def.vertical_alignment = VA::Middle;
        def.height = 60.0;
        def.text_style = "Labels".into();
        def.insertion_point = centre;
        def.alignment_point = centre;
        def.common.handle = doc.allocate_handle();
        def.common.owner_handle = owner;
        let expected_def = crate::entities::attribute::definition_text_start_in(&def, &style);
        doc.add_entity(EntityType::AttributeDefinition(Box::new(def)))
            .unwrap();

        let at = Vector3::new(30000.0, 29710.0, 0.0);
        let mut insert = Insert::new("CABINET", Vector3::new(30000.0, 29510.0, 0.0));
        let mut value = AttributeEntity::new("CAB".into(), "CAB 3.1".into());
        centred(&mut value, at);
        value.height = 60.0;
        value.text_style = "Labels".into();
        let expected_value = crate::entities::attribute::attribute_text_start_in(&value, &style);
        insert.attributes.push(value);
        doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();

        let mut text = Text::with_value("Symbol", at).with_height(60.0);
        text.style = "Labels".into();
        text.horizontal_alignment = THA::Center;
        text.vertical_alignment = TVA::Middle;
        text.alignment_point = Some(at);
        doc.add_entity(EntityType::Text(Box::new(text))).unwrap();

        assert!(
            expected_value.x < at.x - 50.0,
            "a 7-letter value is wide: {expected_value:?}"
        );
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("cabinet.dwg");
        let to_save = doc.clone();
        let saving = path.clone();
        std::thread::spawn(move || {
            save_as_version(&to_save, &saving, document::DxfVersion::AC1032).unwrap()
        })
        .join()
        .unwrap();

        let saved = load_file(&path).unwrap();
        let near = |a: Vector3, b: Vector3| (a - b).length() < 1e-6;
        let insert = saved
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) => Some(i.clone()),
                _ => None,
            })
            .expect("insert");
        let value = &insert.attributes[0];
        assert!(
            near(value.alignment_point, at),
            "the alignment point stays: {value:?}"
        );
        assert!(
            near(value.insertion_point, expected_value),
            "ATTRIB starts at {:?}, measured in its style's font {:?}",
            value.insertion_point,
            expected_value
        );
        let def = saved
            .entities()
            .find_map(|e| match e {
                EntityType::AttributeDefinition(d) => Some(d.clone()),
                _ => None,
            })
            .expect("attdef");
        assert!(
            near(def.insertion_point, expected_def),
            "ATTDEF starts at {:?}, expected {:?}",
            def.insertion_point,
            expected_def
        );
        let text = saved
            .entities()
            .find_map(|e| match e {
                EntityType::Text(t) => Some(t.clone()),
                _ => None,
            })
            .expect("text");
        assert!(
            text.insertion_point.x < at.x - 50.0 && text.insertion_point.y < at.y - 10.0,
            "TEXT starts left of and below its centre: {:?}",
            text.insertion_point
        );
        assert!(
            near(text.alignment_point.unwrap(), at),
            "the TEXT alignment point stays"
        );
    }
}
