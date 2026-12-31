//! Opening a drawing into what the application shows: the file code reads
//! it (and its references), then the scene builds its derived caches and
//! first geometry on the same background thread.

use crate::io::*;
use crate::scene::DerivedCaches;
use document::Document;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Re-measure dimensions after the open-time IFC merge, before caches and
/// prepared first-frame geometry capture the drawing. Use the same resolver
/// as XRELOAD; any unresolved slot keeps the entire dimension unchanged.
fn refresh_opened_ifc_dimensions(doc: &mut Document, infos: &[crate::io::xref::XrefInfo]) {
    let blocks: std::collections::HashSet<_> = crate::io::xref::ifc_slice::views(doc)
        .into_iter()
        .filter_map(|(handle, view)| {
            (view.is_tracked()
                && doc.block_records.iter().any(|b| {
                    b.handle == handle
                        && infos.iter().any(|info| {
                            info.name.eq_ignore_ascii_case(&b.name)
                                && matches!(
                                    info.status,
                                    crate::io::xref::XrefStatus::Loaded
                                        | crate::io::xref::XrefStatus::Recovered
                                )
                        })
                }))
            .then_some(handle)
        })
        .collect();
    if blocks.is_empty() {
        return;
    }
    let changes: Vec<_> = doc
        .entities()
        .filter(|e| blocks.contains(&e.common().owner_handle))
        .map(|e| (e.common().handle, crate::scene::ChangeKind::Modified))
        .collect();
    if changes.is_empty() {
        return;
    }
    let mut scene = crate::scene::Scene::new();
    scene.session.document = std::mem::take(doc);
    scene.sync_annotation_scale_from_header();
    scene.refresh_associative_dimensions(&changes);
    *doc = scene.session.document;
}

fn recovery_fingerprint_needed(caches: &DerivedCaches) -> bool {
    let parser_issue = caches.read_stats.as_ref().is_some_and(|stats| {
        stats.recovered() || stats.skipped_source_records > 0 || !stats.stream_completed
    });
    let reference_issue = caches.xrefs.iter().any(|item| {
        matches!(
            item.status,
            crate::io::xref::XrefStatus::Recovered | crate::io::xref::XrefStatus::Failed
        )
    });
    parser_issue || reference_issue
}

pub type OpenedDrawing = (
    String,
    PathBuf,
    Document,
    DerivedCaches,
    Option<ocs_save::IfccadSession>,
);

/// Keep the loaded document and scene caches off the async executor's stack.
/// The native loader allocates this on its worker before sending the result.
pub type OpenDrawingResult = Result<Box<OpenedDrawing>, OpenLoadError>;

/// Whether `path` holds IFCCAD content. A `.bak`/`.sv$` copy is judged by its
/// leading bytes (`bytes`, or the file itself when they are not at hand).
fn is_ifccad_path(path: &Path, bytes: Option<&[u8]>) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    if !(ext.eq_ignore_ascii_case("bak") || ext.eq_ignore_ascii_case("sv$")) {
        return ocs_save::is_ifccad_extension(ext);
    }
    match bytes {
        Some(bytes) => sniff_dwg_or_dxf_bytes(bytes) == "ifccad",
        #[cfg(not(target_arch = "wasm32"))]
        None => sniff_dwg_or_dxf(path) == "ifccad",
        #[cfg(target_arch = "wasm32")]
        None => false,
    }
}

/// Load a CAD file from a known path. Parsing and cache building run on a
/// dedicated OS thread so the async executor stays free for rendering during
/// the load. Writes phase markers into `phase` so the UI can show
/// "Parsing entities…" / "Building caches…" / "Finalizing…" while the loader
/// thread runs.
#[cfg(not(target_arch = "wasm32"))]
pub async fn open_path_with_phase(
    path: PathBuf,
    progress: Arc<OpenProgressState>,
    view_backgrounds: Option<([f32; 4], [f32; 4])>,
) -> OpenDrawingResult {
    open_path_with_phase_attempt(path, progress, view_backgrounds, OpenAttempt::Strict).await
}

#[cfg(target_arch = "wasm32")]
pub async fn open_path_with_phase(
    _path: PathBuf,
    _progress: Arc<OpenProgressState>,
    _view_backgrounds: Option<([f32; 4], [f32; 4])>,
) -> OpenDrawingResult {
    Err(OpenLoadError::from(
        "filesystem path opening is unavailable on this target",
    ))
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn recover_path_with_phase(
    path: PathBuf,
    progress: Arc<OpenProgressState>,
    view_backgrounds: Option<([f32; 4], [f32; 4])>,
    initial_error: String,
    initial_stats: Option<document::ReadStats>,
) -> OpenDrawingResult {
    open_path_with_phase_attempt(
        path,
        progress,
        view_backgrounds,
        OpenAttempt::Recovery(initial_error, initial_stats),
    )
    .await
}

#[cfg(not(target_arch = "wasm32"))]
async fn open_path_with_phase_attempt(
    path: PathBuf,
    progress: Arc<OpenProgressState>,
    view_backgrounds: Option<([f32; 4], [f32; 4])>,
    attempt: OpenAttempt,
) -> OpenDrawingResult {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown".into());
    // A drawing that the user opens from a server may use that server.
    crate::servers::allow_chosen(&path);
    let path2 = path.clone();
    let progress2 = progress.clone();
    let recovery_available = matches!(attempt, OpenAttempt::Strict);
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    std::thread::Builder::new()
        .name("ocs-file-open".to_string())
        .spawn(move || {
            let initial_fingerprint = crate::io::edit_lock::FileFingerprint::capture(&path2).ok();
            let attempted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // Parallel work apart from the UI thread's: see `par::background`.
                ocs_base::par::background(|| -> Result<_, OpenAttemptFailure> {
                    use iced::time::Instant;
                    progress2.expect(&path2);
                    progress2.set_fraction(OPEN_PHASE_PARSING, 0, 1000);
                    let t_parse = Instant::now();
                    let parser_progress = {
                        let progress = Arc::clone(&progress2);
                        let callback: Arc<dyn Fn(u16) + Send + Sync> = Arc::new(move |value| {
                            progress.set_fraction(
                                OPEN_PHASE_PARSING,
                                value as usize,
                                1000,
                            );
                        });
                        callback
                    };
                    std::fs::File::open(&path2).map_err(|error| {
                        // 32 = ERROR_SHARING_VIOLATION, 33 = ERROR_LOCK_VIOLATION:
                        // another program holds the drawing without read sharing,
                        // so nothing on the machine can read the bytes until it
                        // closes the file — not even read-only.
                        let message = match error.raw_os_error() {
                            Some(32) | Some(33) => format!(
                                "\"{}\" is in use by another program. Close the file there and \
                             reopen it here, or open a copy of the file.",
                                path2.display()
                            ),
                            _ => format!("failed to open drawing: {error}"),
                        };
                        OpenAttemptFailure {
                            message,
                            read_stats: None,
                            recoverable: false,
                        }
                    })?;
                    let (outcome, ifccad_session) = if is_ifccad_path(&path2, None) {
                        let bytes = std::fs::read(&path2).map_err(|error| error.to_string())?;
                        let (outcome, session) = ocs_save::read_ifccad_for_edit(&bytes)?;
                        (finalize_loaded_outcome(&path2, outcome)?, session)
                    } else {
                        (
                            load_file_for_open(
                                &path2,
                                Some(parser_progress),
                                &attempt,
                                crate::config::low_memory_viewing(),
                            )?,
                            None,
                        )
                    };
                    let read_stats = outcome.stats;
                    let mut doc = outcome.document;
                    let parse_ms = t_parse.elapsed().as_millis() as u32;
                    progress2.set_fraction(OPEN_PHASE_PARSING, 1000, 1000);
                    let t_purge = Instant::now();
                    if matches!(attempt, OpenAttempt::Recovery(..)) {
                        repair_drawing(&mut doc);
                    }
                    let purge_ms = t_purge.elapsed().as_millis() as u32;
                    // Before the geometry is prepared below: repairing the
                    // drawing's stripped catalog linetypes after it would leave
                    // the first view drawn without their shapes. None is added:
                    // the drawing keeps exactly its own linetypes (#1826).
                    crate::io::linetypes::repair_document(&mut doc);
                    progress2.set_fraction(OPEN_PHASE_XREF, 0, 1);
                    let t_xref = Instant::now();
                    let batch = crate::io::xref::ifc_slice::ReadBatch::default();
                    if let Some(preview) = batch.preview(&doc) {
                        let _ = progress2.saved_ifc_preview.set(preview);
                    }
                    // Before the references bring in pictures of their own,
                    // whose paths start from another folder.
                    let missing_pictures = path2
                        .parent()
                        .map(|base_dir| crate::io::xref::missing_pictures(&doc, base_dir))
                        .unwrap_or_default();
                    let mut xref_infos = if let Some(base_dir) = path2.parent() {
                        let xref_progress = {
                            let progress = Arc::clone(&progress2);
                            let callback: Arc<dyn Fn(usize, usize) + Send + Sync> =
                                Arc::new(move |completed, total| {
                                    progress.set_fraction(
                                        OPEN_PHASE_XREF,
                                        completed,
                                        total,
                                    );
                                });
                            callback
                        };
                        // The underlay files are read as they are now: what
                        // was read from them before (attached, or in a
                        // drawing opened earlier) may be out of date.
                        for object in doc.objects.values() {
                            if let document::objects::ObjectType::UnderlayDefinition(def) = object {
                                if crate::io::xref::resolve_path(&def.file_path, base_dir).is_some() {
                                    crate::scene::model::pdf_raster::forget(&def.file_path);
                                }
                            }
                        }
                        crate::io::xref::register_underlay_sources(&doc, base_dir);
                        crate::io::xref::resolve_xrefs_with_preview(
                            &mut doc,
                            base_dir,
                            Some(xref_progress),
                            ifccad_session.as_ref(),
                            batch,
                        )
                    } else {
                        Vec::new()
                    };
                    refresh_opened_ifc_dimensions(&mut doc, &xref_infos);
                    crate::scene::follow_line::refresh_opened(&mut doc);
                    xref_infos.extend(missing_pictures);
                    let xref_ms = t_xref.elapsed().as_millis() as u32;
                    let (solid_bytes, drawn_objects) = crate::scene::open_work(&doc);
                    progress2.expect_solids(solid_bytes, drawn_objects);
                    progress2.set_fraction(OPEN_PHASE_CACHING, 0, 10000);
                    let t_caches = Instant::now();
                    let cache_progress = |value: u16| {
                        progress2.set_fraction(
                            OPEN_PHASE_CACHING,
                            value as usize,
                            10000,
                        );
                    };
                    let defer_solids = progress2
                        .defer_solids
                        .load(std::sync::atomic::Ordering::Relaxed);
                    let mut caches = if defer_solids {
                        crate::scene::build_derived_caches_deferring_solids(
                            &doc,
                            &cache_progress,
                            path2.parent(),
                        )
                    } else {
                        crate::scene::build_derived_caches_with_progress(
                            &doc,
                            &cache_progress,
                            path2.parent(),
                        )
                    };
                    caches.timings = crate::perf::OpenTimings {
                        parse_ms,
                        purge_ms,
                        caches_ms: t_caches.elapsed().as_millis() as u32,
                        xref_ms,
                        // Filled in after `prepare_open_geometry` below.
                        finalize_ms: 0,
                    };
                    caches.read_stats = Some(read_stats);
                    caches.xrefs = xref_infos;
                    if recovery_fingerprint_needed(&caches) {
                        caches.source_sha256 =
                            stable_sha256_file(&path2, initial_fingerprint.as_ref());
                    }
                    progress2.set_fraction(OPEN_PHASE_FINALIZING, 0, 1);
                    let t_finalize = Instant::now();
                    if let Some((model_bg, paper_bg)) = view_backgrounds {
                        let progress = Arc::clone(&progress2);
                        let (prepared_doc, prepared_geometry) =
                            crate::scene::prepare_open_geometry_with_sheet(
                                doc,
                                &mut caches,
                                model_bg,
                                Some(paper_bg),
                                Some(Arc::new(move |value| {
                                    progress.set_fraction(
                                        OPEN_PHASE_FINALIZING,
                                        value as usize,
                                        1000,
                                    );
                                })),
                            );
                        doc = prepared_doc;
                        caches.prepared_geometry = Some(prepared_geometry);
                    }
                    caches.timings.finalize_ms = t_finalize.elapsed().as_millis() as u32;
                    progress2.set_fraction(OPEN_PHASE_FINALIZING, 1, 1);
                    crate::perf_record_diagnostic!(
                    "[perf] open-phases parse={}ms purge={}ms xref={}ms caches={}ms finalize={}ms",
                    caches.timings.parse_ms,
                    caches.timings.purge_ms,
                    caches.timings.xref_ms,
                    caches.timings.caches_ms,
                    caches.timings.finalize_ms,
                );
                    Ok(Box::new((name, path2.clone(), doc, caches, ifccad_session)))
                })
            }));
            let result = match attempted {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(failure)) => Err(if recovery_available && failure.recoverable {
                    OpenLoadError::recovery_prompt(failure.message, failure.read_stats)
                } else {
                    OpenLoadError {
                        message: failure.message,
                        source_sha256: stable_sha256_file(&path2, initial_fingerprint.as_ref()),
                        read_stats: failure.read_stats,
                        recovery_available: false,
                    }
                }),
                Err(payload) => {
                    let message = format!(
                        "file-open worker panicked: {}",
                        panic_message(payload.as_ref())
                    );
                    Err(OpenLoadError {
                        message,
                        source_sha256: stable_sha256_file(&path2, initial_fingerprint.as_ref()),
                        read_stats: None,
                        recovery_available: false,
                    })
                }
            };
            let _ = sender.send(result);
        })
        .map_err(|error| OpenLoadError::from(format!("failed to start parser thread: {error}")))?;
    receiver
        .await
        .map_err(|_| OpenLoadError::from("parser thread stopped without a result"))?
}

#[cfg(not(target_arch = "wasm32"))]
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("unknown panic payload");
    message.chars().take(500).collect()
}

/// Web file open: show the browser picker, read the chosen file's bytes, parse
/// it, and build the derived caches — producing the same payload as the native
/// `open_path_with_phase` so it can feed the existing `Message::FileOpened`
/// handler. There is no filesystem path on the web, so a name-only `PathBuf`
/// stands in for the document path.
#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone)]
pub struct WebOpenOutcome {
    pub name: String,
    pub size_bytes: u64,
    pub result: OpenDrawingResult,
    pub recovery_bytes: Option<Arc<[u8]>>,
    pub cache_bytes: Option<Arc<[u8]>>,
    pub record_recent: bool,
}

#[cfg(target_arch = "wasm32")]
pub async fn pick_and_load_web(progress: Arc<OpenProgressState>) -> WebOpenOutcome {
    let Some(handle) = crate::sys::file_dialog()
        .set_title(crate::t!("Open CAD file").as_ref())
        .add_filter(
            crate::t!("CAD Files").as_ref(),
            &[
                "dwg", "dxf", "dwt", "DWG", "DXF", "DWT", "ifccad", "ifcx", "IFCCAD", "IFCX", "cbor", "CBOR",
            ],
        )
        .add_filter(
            crate::t!("Drawing Template (*.dwt)").as_ref(),
            &["dwt", "DWT"],
        )
        .add_filter(crate::t!("All Files").as_ref(), &["*"])
        .pick_file()
        .await
    else {
        return WebOpenOutcome {
            name: "Opening…".to_string(),
            size_bytes: 0,
            result: Err(OpenLoadError::from("Cancelled")),
            recovery_bytes: None,
            cache_bytes: None,
            record_recent: false,
        };
    };
    let name = handle.file_name();
    progress.set(OPEN_PHASE_READING, 500, 1, 2);
    let bytes: Arc<[u8]> = Arc::from(handle.read().await);
    open_bytes_web(name, bytes, progress).await
}

/// Web file open from bytes the caller already holds (the control channel's
/// `open` with `data_base64`). Same parse, caching and recovery handling as a
/// file chosen in the browser picker.
#[cfg(target_arch = "wasm32")]
pub async fn open_bytes_web(
    name: String,
    bytes: Arc<[u8]>,
    progress: Arc<OpenProgressState>,
) -> WebOpenOutcome {
    // The opened drawing's own bytes enter the xref registry too: another
    // open drawing may reference it by name, and the registry — not the
    // absent filesystem — is what re-resolves that reference in-session.
    crate::io::xref::register_source(&name, Arc::new(bytes.to_vec()));
    let size_bytes = bytes.len() as u64;
    let result = load_web_bytes(&name, &bytes, progress.clone(), false, "", None).await;
    let keep_for_recovery = result
        .as_ref()
        .err()
        .is_some_and(|error| error.recovery_available);
    let cache_bytes = result.is_ok().then(|| Arc::clone(&bytes));
    WebOpenOutcome {
        name,
        size_bytes,
        result,
        recovery_bytes: keep_for_recovery.then(|| Arc::clone(&bytes)),
        cache_bytes,
        record_recent: false,
    }
}

/// Reopen a browser-private recent copy without showing the file picker.
#[cfg(target_arch = "wasm32")]
pub async fn open_recent_web(path: PathBuf, progress: Arc<OpenProgressState>) -> WebOpenOutcome {
    open_recent_web_attempt(path, progress, false, String::new()).await
}

#[cfg(target_arch = "wasm32")]
pub async fn recover_web_bytes(
    name: String,
    bytes: Arc<[u8]>,
    progress: Arc<OpenProgressState>,
    initial_error: String,
    initial_stats: Option<document::ReadStats>,
) -> WebOpenOutcome {
    let size_bytes = bytes.len() as u64;
    let result = load_web_bytes(&name, &bytes, progress, true, &initial_error, initial_stats).await;
    WebOpenOutcome {
        name,
        size_bytes,
        result,
        recovery_bytes: None,
        cache_bytes: None,
        record_recent: false,
    }
}

#[cfg(target_arch = "wasm32")]
async fn open_recent_web_attempt(
    path: PathBuf,
    progress: Arc<OpenProgressState>,
    recovery_mode: bool,
    initial_error: String,
) -> WebOpenOutcome {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let bytes = match web_recent::read(&name).await {
        Ok(bytes) => bytes,
        Err(error) => {
            return WebOpenOutcome {
                name: name.clone(),
                size_bytes: 0,
                result: Err(OpenLoadError::from(format!(
                    "Recent copy unavailable for \"{name}\": {error}"
                ))),
                recovery_bytes: None,
                cache_bytes: None,
                record_recent: false,
            };
        }
    };
    progress.set(OPEN_PHASE_READING, 1000, bytes.len(), bytes.len());
    let result = load_web_bytes(&name, &bytes, progress, recovery_mode, &initial_error, None).await;
    // A recent reopened from OPFS registers like a picked or dropped file,
    // so it can serve as another drawing's xref in this session.
    #[cfg(target_arch = "wasm32")]
    xref::register_source(&name, Arc::new(bytes.to_vec()));
    let keep_for_recovery = result
        .as_ref()
        .err()
        .is_some_and(|error| error.recovery_available);
    let record_recent = result.is_ok();
    WebOpenOutcome {
        name: name.clone(),
        size_bytes: bytes.len() as u64,
        result,
        recovery_bytes: keep_for_recovery.then(|| Arc::from(bytes)),
        cache_bytes: None,
        record_recent,
    }
}

#[cfg(target_arch = "wasm32")]
async fn load_web_bytes(
    name: &str,
    bytes: &[u8],
    progress: Arc<OpenProgressState>,
    recovery_mode: bool,
    initial_error: &str,
    mut initial_stats: Option<document::ReadStats>,
) -> OpenDrawingResult {
    progress.set(OPEN_PHASE_PARSING, 1000, 0, 1);
    let is_ifccad = is_ifccad_path(Path::new(name), Some(bytes));
    let (outcome, mut source_sha256, ifccad_session) = if is_ifccad {
        let (outcome, session) =
            ocs_save::read_ifccad_for_edit(bytes).map_err(OpenLoadError::from)?;
        (outcome, None, session)
    } else {
        match web_worker::parse_document_cancellable(name, bytes, recovery_mode, initial_error)
            .await
        {
            Ok((outcome, sha256)) => (outcome, sha256, None),
            Err(error) => {
                let recoverable_parse_error = error.recovery_available;
                let mut source_sha256 = error.source_sha256;
                if recovery_mode && source_sha256.is_none() {
                    source_sha256 = web_worker::sha256_document(bytes).await.ok();
                }
                let read_stats = merge_read_stats(error.read_stats, initial_stats.take());
                let message = if recovery_mode && !error.message.contains("initial read failed:") {
                    format!(
                        "initial read failed: {initial_error}; recovery read failed: {}",
                        error.message
                    )
                } else {
                    error.message
                };
                return Err(OpenLoadError {
                    message: format!("Web parser worker: {message}"),
                    recovery_available: !recovery_mode && recoverable_parse_error,
                    source_sha256,
                    read_stats,
                });
            }
        }
    };
    let mut outcome = outcome;
    if let Some(initial_stats) = initial_stats.take() {
        merge_read_diagnostics(&mut outcome.stats, initial_stats);
    }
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
    crate::entities::inverted_clip::mend_inverted_clips(&mut doc);
    take_back_civil_proxies(&mut doc);
    fix_current_style_names(&mut doc);
    crate::entities::field::local_header_dates(&mut doc);
    // Opening is a field evaluation event (FIELDEVAL bit 1), as on the
    // native open: object-property fields show the drawing's own state.
    crate::entities::field::update_fields(&mut doc, 1, None);
    progress.set(OPEN_PHASE_CACHING, 7000, 0, 1);
    if recovery_mode {
        repair_drawing(&mut doc);
    }
    // XREFs inside the opened drawing resolve from the in-session bytes
    // registry (see `resolve_web_xrefs`) before the caches snapshot the
    // document, so merged xref geometry is part of the caches — the same
    // phase order the native open uses.
    let xref_infos = resolve_web_xrefs(&mut doc, progress.clone(), ifccad_session.as_ref()).await;
    refresh_opened_ifc_dimensions(&mut doc, &xref_infos);
    crate::scene::follow_line::refresh_opened(&mut doc);
    let mut caches = crate::scene::build_derived_caches(&doc);
    caches.read_stats = Some(outcome.stats);
    caches.xrefs = xref_infos;
    if source_sha256.is_none() && recovery_fingerprint_needed(&caches) {
        source_sha256 = web_worker::sha256_document(bytes).await.ok();
    }
    caches.source_sha256 = source_sha256;
    progress.set(OPEN_PHASE_FINALIZING, 9900, 1, 1);
    let path = PathBuf::from(name);
    Ok(Box::new((name.to_string(), path, doc, caches, ifccad_session)))
}

/// Web: resolve the XREF blocks inside a freshly opened drawing against the
/// in-session bytes registry — the browser counterpart of the native open's
/// xref phase. Every referenced file whose bytes are registered (picked or
/// dropped earlier this session) is parsed on the shared worker first, so
/// the UI thread only runs the (cheap) merge; unregistered references come
/// back as `NotFound` for the open handler to warn about.
#[cfg(target_arch = "wasm32")]
async fn resolve_web_xrefs(
    doc: &mut Document,
    progress: Arc<OpenProgressState>,
    session: Option<&ocs_save::IfccadSession>,
) -> Vec<crate::io::xref::XrefInfo> {
    let pending: Vec<String> = doc
        .block_records
        .iter()
        .filter(|br| (br.flags.is_xref || br.flags.is_xref_overlay) && !br.xref_path.is_empty())
        .map(|br| br.xref_path.clone())
        .collect();
    let total = pending.len().max(1);
    for (index, raw_path) in pending.iter().enumerate() {
        progress.set(OPEN_PHASE_XREF, 5900, index, total);
        // The IFC resolver reads the source snapshot and generates the
        // selected slice itself; the DWG/DXF worker cannot parse that file.
        if crate::io::xref::ifc_slice::is_ifc(Path::new(raw_path)) {
            continue;
        }
        let Some(key) = crate::io::xref::find_registered_source(raw_path) else {
            continue;
        };
        let Some(bytes) = crate::io::xref::registered_bytes(&key) else {
            continue;
        };
        // The strict worker refuses recoverable parses; those fall through
        // to a direct registry read inside the resolve so their stats (and
        // the Failed status derived from them) match the native loader.
        if let Ok((outcome, _)) = web_worker::parse_document(&key, &bytes, false, "").await {
            crate::io::xref::register_parsed(&key, outcome);
        }
    }
    progress.set(OPEN_PHASE_XREF, 5900, total, total);
    // `set_fraction` is native-only; the web phase reports completed/total
    // directly, which the open overlay surfaces alongside the fixed weight.
    let xref_progress: Arc<dyn Fn(usize, usize) + Send + Sync> = {
        let progress = Arc::clone(&progress);
        Arc::new(move |completed, total| {
            progress.set(OPEN_PHASE_XREF, 5900, completed, total);
        })
    };
    crate::io::xref::resolve_xrefs_with_progress_in_session(
        doc,
        Path::new(""),
        Some(xref_progress),
        session,
    )
}

#[cfg(target_arch = "wasm32")]
/// Feed already-read bytes through the same loader tail the web picker uses
/// (including the OPFS recent-copy payload), so `WebFileOpened` cannot tell
/// the two doors apart.
pub async fn open_dropped(
    name: String,
    bytes: Vec<u8>,
    progress: std::sync::Arc<crate::io::OpenProgressState>,
    cache_recent: bool,
) -> crate::loader::WebOpenOutcome {
    // The dropped drawing's bytes also enter the xref registry (name-keyed,
    // like dropped raster images): another drawing may reference it by
    // name, and the registry — not the absent filesystem — is what
    // re-resolves that reference when its host is reopened or reloaded.
    crate::io::xref::register_source(&name, std::sync::Arc::new(bytes.clone()));
    progress.set(crate::io::OPEN_PHASE_READING, 500, 1, 2);
    let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from(bytes);
    let size_bytes = bytes.len() as u64;
    let result = load_web_bytes(&name, &bytes, progress, false, "", None).await;
    let keep_for_recovery = result
        .as_ref()
        .err()
        .is_some_and(|error| error.recovery_available);
    let cache_bytes = (cache_recent && result.is_ok() && !crate::io::host_bridge::is_embed_mode())
        .then(|| std::sync::Arc::clone(&bytes));
    crate::loader::WebOpenOutcome {
        name,
        size_bytes,
        result,
        recovery_bytes: keep_for_recovery.then(|| std::sync::Arc::clone(&bytes)),
        cache_bytes,
        record_recent: false,
    }
}
