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
mod pickers;
mod save_losses;
mod save_repair;
pub use pickers::*;
pub use save_losses::*;
pub use save_repair::*;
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
    pub fn plan_for(&self, path: &Path) {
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
    pub read_stats: Option<Box<document::ReadStats>>,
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
        read_stats: Option<Box<document::ReadStats>>,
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
            let attempt = OpenAttempt::Recovery(failure.message, failure.read_stats.map(|stats| *stats));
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
                    read_stats: Some(Box::new(outcome.stats)),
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
                    read_stats: Some(Box::new(outcome.stats)),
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
                    read_stats: initial_stats.clone().map(Box::new),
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
                    read_stats: Some(Box::new(outcome.stats)),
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

type RecordHook = fn(&mut Document);

/// What the app does to a drawing's records it keeps in a form of its own:
/// the first hook after a DWG drawing is read (the drawing's records back to
/// the app's form), the second in the copy a DWG save writes (the app's form
/// to the drawing's records). Set once, at start.
static RECORD_HOOKS: std::sync::OnceLock<(RecordHook, RecordHook)> = std::sync::OnceLock::new();

/// Sets the hooks of [`RECORD_HOOKS`]: `load` after a DWG read, `save` before
/// a DWG write.
pub fn set_record_hooks(load: RecordHook, save: RecordHook) {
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
            // Locked or unmappable: the snapshot read surfaces the real
            // error when the file genuinely cannot be read.
            if let Ok(reader) = document::acadrust::DwgReader::from_mmap(path) {
                let mut reader = DwgReader::from(reader);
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
        // A template and a standards file hold DWG data.
        Some("dwg" | "dwt" | "dws") => false,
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
    pub read_stats: Option<Box<document::ReadStats>>,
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
mod save_failure_tests;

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
        SaveRequest {
            version,
            backup: false,
            allow_loss,
            require_new_destination: false,
            ifccad_session: None,
        },
        clone_ms,
        |_| Ok(()),
    )
    .map_err(|error| error.to_string())
}

/// How a drawing is written.
#[derive(Clone, Copy)]
pub struct SaveRequest<'a> {
    pub version: document::DxfVersion,
    /// Keep the replaced drawing as a backup copy.
    pub backup: bool,
    /// Leave out what a converter's format has no place for.
    pub allow_loss: bool,
    /// Fail when the file is already there.
    pub require_new_destination: bool,
    pub ifccad_session: Option<&'a ocs_save::IfccadSession>,
}

/// Save an owned document snapshot. Preparation, serialization, compression and
/// disk I/O can therefore run on a worker without borrowing live editor state.
/// Output is written beside the destination and atomically renamed only after a
/// complete file exists, so a failed save cannot truncate the previous drawing.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_owned_as_version_atomic(
    doc: Document,
    path: &Path,
    request: SaveRequest,
    expected_fingerprint: Option<edit_lock::FileFingerprint>,
    verify_reader: Option<std::fs::File>,
    logical_path: Option<&Path>,
) -> Result<(), SaveFailure> {
    if let Some(logical) = logical_path {
        verify_save_destination(logical, path)?;
    }
    save_owned_as_version_inner(
        doc,
        path,
        request,
        0.0,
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
    SaveRequest {
        version,
        backup,
        allow_loss,
        require_new_destination,
        ifccad_session,
    }: SaveRequest,
    clone_ms: f64,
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
pub fn stopped_save_temp(path: &Path) -> std::io::Result<PathBuf> {
    let (start, end) = save_temp_name_parts(path);
    let temp_path = save_folder(path).join(format!("{start}4242-1{end}"));
    let file = std::fs::File::create(&temp_path)?;
    let modified = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 60 * 60);
    file.set_modified(modified)?;
    Ok(temp_path)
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
                // SAFETY: `wide` is a NUL-terminated path that outlives the call.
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
        // SAFETY: both paths are NUL-terminated and outlive the call.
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
    // SAFETY: both paths are NUL-terminated and outlive the call; the backup
    // name and the two reserved arguments may be null.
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
    // SAFETY: both paths are NUL-terminated and outlive the call.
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
    let request = SaveRequest {
        version: doc.version,
        backup: false,
        allow_loss: false,
        require_new_destination: false,
        ifccad_session,
    };
    save_owned_as_version_inner(doc, path, request, 0.0, |_| Ok(()))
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

#[cfg(test)]
mod dimension_arrow_save_tests;

#[cfg(test)]
mod layer_roundtrip_tests;

#[cfg(test)]
pub mod pre_r2000_layer_plot_tests;

// ── Save-pipeline prepare tests ────────────────────────────────────────────
//
// `prepare_document_for_save` is the extracted app-side half of the save
// pipeline, shared by the inline `save_to_bytes` and the web worker offload —
// these pin the behaviours both routes depend on.

#[cfg(test)]
mod prepare_save_tests;

#[cfg(test)]
pub mod dxf_annotation_scale_tests;

#[cfg(test)]
mod ole_save_loss_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod atomic_write_tests;

#[cfg(test)]
mod justified_attribute_save_tests;
