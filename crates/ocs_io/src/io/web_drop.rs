//! Web drag & drop file opening (#344).
//!
//! winit's web backend never emits `DroppedFile`, so the page itself listens
//! for DOM `dragover`/`drop` events, reads each dropped drawing's bytes, and
//! queues them for the 50 ms control poll to open through the web-picker flow.

use ocs_save::is_drawing_name;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

/// A stray multi-drop must not grow the queue without bound; extras are
/// rejected with a console warning instead of being silently dropped.
/// Entries are just name+bytes; 32 drawings is a realistic folder drop.
const QUEUE_CAP: usize = 32;
const MAX_WEB_DROP_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

/// One queued open. `restore_key` tags an autosave-restore file so its
/// snapshot is deleted only when THIS open succeeds — matching by identity,
/// never by display name (same-named files are one OPFS copy on web).
pub struct QueuedOpen {
    pub name: String,
    pub bytes: Vec<u8>,
    pub restore_key: Option<String>,
    pub cache_recent: bool,
}

static DROPPED: Mutex<VecDeque<QueuedOpen>> = Mutex::new(VecDeque::new());
// Dropped raster images never open as drawings: they are registered by name
// so RasterImage entities the open drawing references can resolve them.
static DROPPED_IMAGES: Mutex<VecDeque<(String, Vec<u8>)>> = Mutex::new(VecDeque::new());
// `OnceLock::take` needs `&mut self`, which an immutable static cannot
// provide — an AtomicBool swap gives the same set-once marker and can still
// be reverted when no document exists.
static INSTALLED: AtomicBool = AtomicBool::new(false);

fn warn(line: &str) {
    web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(line));
}

fn lock_queue() -> std::sync::MutexGuard<'static, VecDeque<QueuedOpen>> {
    // The critical sections are push/pop only, so poisoning is unreachable;
    // recover anyway rather than panic across the JS boundary.
    DROPPED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Returns `false` (after a console warning) when the queue is full and the
/// entry was NOT stored — the caller decides how to surface the loss.
fn push(entry: QueuedOpen) -> bool {
    let name = entry.name.clone();
    let mut queue = lock_queue();
    if queue.len() >= QUEUE_CAP {
        drop(queue);
        warn(&format!(
            "ocs: dropped-file queue full; ignoring \"{name}\""
        ));
        return false;
    }
    queue.push_back(entry);
    true
}

/// Queue already-read drawing bytes (drag-and-drop) for the 50 ms poll to
/// open through the guarded web-picker flow. Returns `false` when the queue
/// is full and the bytes were dropped.
pub fn enqueue_open(name: String, bytes: Vec<u8>) -> bool {
    push(QueuedOpen {
        name,
        bytes,
        restore_key: None,
        cache_recent: true,
    })
}

/// Queue drawing bytes without writing to the OPFS recent-files store (used
/// for cross-origin deep links so external URLs cannot overwrite local files
/// of the same name).
pub fn enqueue_open_uncached(name: String, bytes: Vec<u8>) -> bool {
    push(QueuedOpen {
        name,
        bytes,
        restore_key: None,
        cache_recent: false,
    })
}

/// Queue a dropped raster image for the poll to register as decodable bytes
/// (name-keyed) — the web analogue of the drawing folder a drawing's images
/// live beside natively. Returns `false` when the queue is full.
pub fn enqueue_image(name: String, bytes: Vec<u8>) -> bool {
    let mut queue = DROPPED_IMAGES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if queue.len() >= QUEUE_CAP {
        drop(queue);
        warn(&format!(
            "ocs: dropped-image queue full; ignoring \"{name}\""
        ));
        return false;
    }
    queue.push_back((name, bytes));
    true
}

/// Pop the oldest dropped image the poll has not registered yet.
pub fn take_dropped_image() -> Option<(String, Vec<u8>)> {
    DROPPED_IMAGES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .pop_front()
}

/// Queue an autosave-restore file tagged with its snapshot key. Returns
/// `false` when the queue is full and the bytes were dropped (the OPFS
/// snapshot survives; the caller must not wait for an open that will
/// never start).
pub fn enqueue_restore(name: String, bytes: Vec<u8>, restore_key: String) -> bool {
    push(QueuedOpen {
        name,
        bytes,
        restore_key: Some(restore_key),
        cache_recent: true,
    })
}

/// JS-callable entry (same shape as `ocs_control_submit`) for hosts that
/// forward drops themselves.
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn ocs_web_drop_file(name: String, bytes: js_sys::Uint8Array) {
    if super::host_bridge::is_embed_mode() {
        warn("ocs: ignoring JS drop in embed mode");
        return;
    }
    let name = super::host_bridge::sanitize_host_filename(&name);
    if !is_drawing_name(&name) && !super::xref::ifc_slice::is_ifc(Path::new(&name)) {
        warn(&format!(
            "ocs: ignoring unsupported dropped file \"{name}\""
        ));
        return;
    }
    if (bytes.byte_length() as usize) > super::host_bridge::MAX_HOST_OPEN_BYTES {
        warn(&format!("ocs: ignoring oversized dropped file \"{name}\""));
        return;
    }
    let _ = enqueue_open(name, bytes.to_vec());
}

/// Pop the oldest dropped file that the poll has not started opening yet.
pub fn take_dropped() -> Option<QueuedOpen> {
    lock_queue().pop_front()
}


/// Register the document-level `dragenter`/`dragover`/`drop` listeners once.
/// `dragover` MUST preventDefault or the browser navigates to the dropped file
/// instead of delivering it to the page.
pub fn install() {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        // Only mark installed once the listeners really are: an early
        // no-document context must not permanently disable drops.
        INSTALLED.store(false, Ordering::SeqCst);
        return;
    };
    let cancel = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::Event)>::new(
        move |event: web_sys::Event| {
            event.prevent_default();
        },
    );
    // Canceling `dragenter` too is belt-and-braces some engines still want
    // before treating the page as a drop target.
    let cancel_ok = document
        .add_event_listener_with_callback("dragenter", cancel.as_ref().unchecked_ref())
        .is_ok()
        & document
            .add_event_listener_with_callback("dragover", cancel.as_ref().unchecked_ref())
            .is_ok();
    cancel.forget();

    let on_drop = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::Event)>::new(
        move |event: web_sys::Event| {
            event.prevent_default();
            let Some(drag) = event.dyn_ref::<web_sys::DragEvent>() else {
                return;
            };
            let Some(files) = drag.data_transfer().and_then(|transfer| transfer.files()) else {
                return;
            };
            // Start every read here, inside the handler, and finish them in
            // one task in drop order: legacy WebKit dislikes drag-originated
            // reads that begin after the event returns, and parallel reads
            // would enqueue (and open) in completion order, not drop order.
            let mut reads: Vec<(String, js_sys::Promise)> = Vec::new();
            let mut image_reads: Vec<(String, js_sys::Promise)> = Vec::new();
            for index in 0..files.length() {
                let Some(file) = files.get(index) else {
                    continue;
                };
                let name = file.name();
                let size = file.size();
                // A drop has no picker filter: accept the formats the web Open
                // dialog accepts, IFC reference sources, and the raster
                // formats the IMAGE command accepts.
                if is_drawing_name(&name) || super::xref::ifc_slice::is_ifc(Path::new(&name)) {
                    if size > super::host_bridge::MAX_HOST_OPEN_BYTES as f64 {
                        warn(&format!(
                            "ocs: ignoring oversized dropped drawing \"{name}\""
                        ));
                        continue;
                    }
                    reads.push((name, file.array_buffer()));
                } else if is_image_name(&name) {
                    if size > MAX_WEB_DROP_IMAGE_BYTES as f64 {
                        warn(&format!(
                            "ocs: ignoring oversized dropped image \"{name}\""
                        ));
                        continue;
                    }
                    image_reads.push((name, file.array_buffer()));
                } else {
                    warn(&format!(
                        "ocs: ignored dropped file \"{name}\" (unsupported drawing, IFC or image format)"
                    ));
                }
            }
            if reads.is_empty() && image_reads.is_empty() {
                return;
            }
            // The page is the only intended drop target; hide drawing drops
            // from host-page handlers only once there is something to open.
            event.stop_propagation();
            wasm_bindgen_futures::spawn_local(async move {
                for (name, read) in reads {
                    match JsFuture::from(read).await {
                        Ok(buffer) => {
                            // A full queue warns on the console; the drop
                            // handler has no command line to talk to.
                            let _ = enqueue_open(name, js_sys::Uint8Array::new(&buffer).to_vec());
                        }
                        Err(error) => {
                            web_sys::console::error_1(&wasm_bindgen::JsValue::from_str(&format!(
                                "ocs: failed to read dropped file \"{name}\": {}",
                                error.as_string().unwrap_or_else(|| format!("{error:?}"))
                            )))
                        }
                    }
                }
                for (name, read) in image_reads {
                    match JsFuture::from(read).await {
                        Ok(buffer) => {
                            let _ = enqueue_image(name, js_sys::Uint8Array::new(&buffer).to_vec());
                        }
                        Err(error) => {
                            web_sys::console::error_1(&wasm_bindgen::JsValue::from_str(&format!(
                                "ocs: failed to read dropped image \"{name}\": {}",
                                error.as_string().unwrap_or_else(|| format!("{error:?}"))
                            )))
                        }
                    }
                }
            });
        },
    );
    let drop_ok = document
        .add_event_listener_with_callback("drop", on_drop.as_ref().unchecked_ref())
        .is_ok();
    on_drop.forget();
    if !cancel_ok || !drop_ok {
        // Unlatch so a later install can retry with fresh listeners.
        INSTALLED.store(false, Ordering::SeqCst);
    }
}
/// The decodable raster set matches the IMAGE picker's filter (and the `image`
/// crate features the app builds with: png/jpeg/bmp/tiff/webp/gif, plus the
/// hooked JPEG 2000 `.jp2` and the region-decoded `.ecw`) — anything
/// else would queue bytes that can only ever fail to decode.
fn is_image_name(name: &str) -> bool {
    matches!(
        name.rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "tiff" | "tif" | "webp" | "gif" | "jp2" | "ecw"
    )
}

#[cfg(test)]
mod tests {
    use super::{is_drawing_name, is_image_name};

    #[test]
    fn drawing_names_use_the_worker_convention() {
        assert!(is_drawing_name("plan.dwg"));
        assert!(is_drawing_name("PLAN.DXF"));
        assert!(is_drawing_name("DWG"));
        assert!(is_drawing_name("dxf"));
        assert!(!is_drawing_name("plan.png"));
        assert!(!is_drawing_name("dwgx"));
        assert!(!is_drawing_name("plan.dwg.txt"));
        assert!(!is_drawing_name(""));
    }

    #[test]
    fn image_names_match_the_picker_filter() {
        for name in [
            "site.png",
            "photo.JPG",
            "scan.Jpeg",
            "tile.bmp",
            "map.tiff",
            "map.TIF",
            "hero.webp",
            "icon.WEBP",
            "anim.gif",
            "ANIM.GIF",
            "ortho.ecw",
        ] {
            assert!(is_image_name(name), "{name} should be accepted");
        }
        // Formats the `image` features do not decode must not queue bytes.
        for name in ["clip.avif", "pix.heic", "raw.svg", "logo.ico", "noext"] {
            assert!(!is_image_name(name), "{name} should be rejected");
        }
        // A dot-less uppercase name is its own extension, mirroring the
        // drawing-name convention above.
        assert!(is_image_name("WEBP"));
        assert!(is_image_name("GIF"));
    }
}

/// One-shot file handoff from the page that opened this tab with
/// `?handoff=1` (#3896). The app tells its opener `ocs:ready`, takes the
/// first `ocs:open` the opener sends, asks the user to confirm the sending
/// origin, and opens the bytes like a dropped file without writing them into
/// the recent-files store. Nothing else is accepted from the opener.
pub fn install_handoff() {
    use wasm_bindgen::prelude::*;

    let Some(window) = web_sys::window() else {
        return;
    };
    let search = window.location().search().unwrap_or_default();
    if super::host_bridge::is_embed_mode()
        || !super::host_bridge::search_has_flag(&search, "handoff", "1")
    {
        return;
    }
    let opener = match window.opener() {
        Ok(opener) if opener.is_object() => opener,
        _ => return,
    };
    let opener_win: web_sys::Window = opener.clone().unchecked_into();
    let message = |kind: &str, fields: &[(&str, JsValue)]| {
        let obj = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&obj, &"source".into(), &"opencadstudio-embed".into());
        let _ = js_sys::Reflect::set(&obj, &"type".into(), &kind.into());
        for (key, value) in fields {
            let _ = js_sys::Reflect::set(&obj, &(*key).into(), value);
        }
        obj
    };
    let done = std::rc::Rc::new(std::cell::Cell::new(false));
    let reply_win = opener_win.clone();
    let closure = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
        move |event: web_sys::MessageEvent| {
            if done.get() {
                return;
            }
            let src = js_sys::Reflect::get(&event, &"source".into()).unwrap_or(JsValue::NULL);
            if src != opener {
                return;
            }
            let origin = event.origin();
            if !super::host_bridge::is_valid_host_origin(&origin) {
                return;
            }
            let data = event.data();
            let get = |key: &str| js_sys::Reflect::get(&data, &key.into()).ok();
            if get("source").and_then(|v| v.as_string()).as_deref() != Some("opencadstudio-host")
                || get("type").and_then(|v| v.as_string()).as_deref() != Some("ocs:open")
            {
                return;
            }
            done.set(true);
            let reply = |kind: &str, fields: &[(&str, JsValue)]| {
                let _ = reply_win.post_message(&message(kind, fields), &origin);
            };
            let error = |code: &str| reply("ocs:error", &[("code", JsValue::from_str(code))]);
            let raw_name = get("name").and_then(|v| v.as_string()).unwrap_or_default();
            let name = super::host_bridge::sanitize_host_filename(&raw_name);
            let buf = get("buffer").unwrap_or(JsValue::UNDEFINED);
            let bytes = if let Some(arr) = buf.dyn_ref::<js_sys::Uint8Array>() {
                arr.clone()
            } else if let Some(ab) = buf.dyn_ref::<js_sys::ArrayBuffer>() {
                js_sys::Uint8Array::new(ab)
            } else {
                return error("invalid_open");
            };
            if !is_drawing_name(&name) {
                return error("invalid_open");
            }
            if (bytes.byte_length() as usize) > super::host_bridge::MAX_HOST_OPEN_BYTES {
                return error("file_too_large");
            }
            let Some(win) = web_sys::window() else {
                return;
            };
            let prompt = format!("Open \"{name}\" sent by {origin}?");
            if !win.confirm_with_message(&prompt).unwrap_or(false) {
                return error("declined");
            }
            if enqueue_open_uncached(name.clone(), bytes.to_vec()) {
                reply("ocs:accepted", &[("name", JsValue::from_str(&name))]);
            } else {
                error("queue_full");
            }
        },
    );
    let _ = window.add_event_listener_with_callback("message", closure.as_ref().unchecked_ref());
    closure.forget();
    let ready = message(
        "ocs:ready",
        &[("version", JsValue::from_str(ocs_base::APP_VERSION))],
    );
    // The opener's origin is not known yet; `ocs:ready` carries only the
    // version, so any origin may read it.
    let _ = opener_win.post_message(&ready, "*");
}
