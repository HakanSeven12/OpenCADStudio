//! Raster image sources: the bytes registered for a reference (a dropped,
//! embedded or fetched file), their decode under memory budgets, and the
//! decoded-image caches the image display and the exporters share.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::pdf_source::BudgetedRasterCache;

/// Decoded RGBA image shared between the raster pipeline and the
/// unresolved-reference probe. Cheap to clone — the pixels are `Arc`-shared.
#[derive(Clone, Debug)]
pub struct DecodedImage {
    pub pixels: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    /// The SOURCE FILE's pixel dimensions (from the pre-decode header probe),
    /// which remain the entity's sizing truth even when `width`/`height`/
    /// `pixels` were display-capped: the `ImageModel` world quad comes from
    /// the entity's own `size` (never from these fields), and a downsampled
    /// buffer keeps the aspect ratio, so the on-paper footprint never
    /// shrinks — while the PDF exporter derives effective DPI from placement
    /// size × stored pixels and self-corrects.
    pub source_width: u32,
    pub source_height: u32,
}

pub type ImageCacheEntry = Arc<OnceLock<Option<DecodedImage>>>;

/// Per-cache byte budget for the decoded-image caches (the per-path decode
/// memo and the brightness/contrast copies each get one). A drawing's raster
/// attachments decode to full RGBA that would otherwise stay resident for the
/// whole process lifetime; past the budget the least recently used images are
/// dropped and re-decoded on demand. Tunable with `OCS_IMAGE_CACHE_MB`.
pub fn image_cache_budget_bytes() -> usize {
    const DEFAULT_MIB: usize = 64;
    std::env::var("OCS_IMAGE_CACHE_MB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_MIB)
        .saturating_mul(1024 * 1024)
}

pub fn image_cache() -> &'static Mutex<BudgetedRasterCache<String, ImageCacheEntry>> {
    static CACHE: OnceLock<Mutex<BudgetedRasterCache<String, ImageCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BudgetedRasterCache::new()))
}

/// The decode of each reference that is still alive somewhere (a scene's
/// models hold their pixels), so a resolve after the budgeted cache dropped
/// it hands the same buffer back instead of decoding a second copy. Without
/// it, a drawing with more raster than the budget decoded every image again
/// for each viewport and each yes/no probe, and never settled (#3225).
pub type LiveDecodes = Mutex<HashMap<String, (std::sync::Weak<Vec<u8>>, DecodedImage)>>;

pub fn live_decodes() -> &'static LiveDecodes {
    static LIVE: OnceLock<LiveDecodes> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The image source registry: map, insertion order, and running byte total
/// in one struct under one lock (`pdf_source::SourceRegistry`), so the total
/// can never desync from the map. Insertion order gives by-name resolution a
/// deterministic winner (the MOST RECENT registration); registrations past
/// the source byte budget leave from the front.
fn image_registry() -> &'static Mutex<super::pdf_source::SourceRegistry> {
    static REGISTRY: OnceLock<Mutex<super::pdf_source::SourceRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(super::pdf_source::SourceRegistry::new()))
}

/// Lower-cased trailing component of a path-style reference. Drawings store
/// image paths as the author wrote them (often an absolute foreign path), so
/// name — not full path — is the only component a dropped or picked file on
/// another machine can be expected to match.
pub fn file_name_key(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Trailing component of a path-style reference, borrowed (see
/// [`file_name_key`] for the owned, lower-cased form).
fn trailing_component(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

/// Is this reference an `http://`/`https://` URL? ASCII-case-insensitive
/// prefix test without lower-casing (allocating) the whole reference.
pub fn is_http_reference(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://"))
        || (bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://"))
}

/// Do two image references name the same file? Compares trailing components
/// case-insensitively (the web has no path beyond the name at all, and Windows
/// paths are case-insensitive where the drawing was authored).
pub fn same_file_name(a: &str, b: &str) -> bool {
    let a = trailing_component(a);
    !a.is_empty() && a.eq_ignore_ascii_case(trailing_component(b))
}

/// Keep bytes selected through a file dialog or dropped onto the page, keyed
/// by the reference the drawing will carry. The browser exposes no reusable
/// filesystem path, so `decode_reference` reads these instead of a disk file;
/// native builds also skip a second disk read. Registering invalidates every
/// memoised answer that names the same file, so a re-pick (or a drop that
/// finally supplies a missing reference) re-decodes instead of replaying a
/// stale success or a cached failure.
pub fn register_source(path: &str, bytes: Arc<Vec<u8>>) {
    // Bound the registry by bytes like the PDF one: without it every
    // dropped/picked image's compressed bytes stayed resident for the
    // process lifetime. Native resolves re-read from disk after an
    // eviction; the newest registration always survives.
    image_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(path, bytes, super::pdf_source::source_cache_budget_bytes());
    if let Ok(mut cache) = image_cache().lock() {
        cache.retain(|cached| !same_file_name(cached, path));
    }
    live_decodes()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|cached, _| !same_file_name(cached, path));
    super::region_decoder::forget(path);
}

/// Forgets that a reference could not be read, so the next resolve looks at
/// the file again. A picture that was read stays cached.
pub fn forget_failed(path: &str) {
    let path = path.trim();
    let mut cache = image_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let failed = cache
        .get(&path.to_string())
        .is_some_and(|entry| matches!(entry.get(), Some(None)));
    if failed {
        cache.pop(&path.to_string());
        drop(cache);
        super::region_decoder::forget(path);
    }
}

/// Is a source registered under exactly this reference? The web paste path
/// uses it to keep its generated `pasted-…` names unique: the registry is
/// last-wins, so a reused name would silently re-point every earlier paste's
/// entity at the newest pixels. Exact key match — generated names embed their
/// own extension and are all lower-case digits.
pub fn has_source(path: &str) -> bool {
    image_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .contains(path)
}

/// Every reference with bytes currently registered (picked or dropped).
/// Used after a web open settles to catch images registered while the load —
/// which builds the raster models — was already running.
pub fn registered_image_names() -> Vec<String> {
    image_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .keys()
        .cloned()
        .collect()
}

/// Bytes registered for exactly this reference.
pub fn registered_bytes(path: &str) -> Option<Arc<Vec<u8>>> {
    image_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(path)
}

/// Bytes registered under a different path that names the same file — the
/// web fallback for images inside opened drawings, whose stored path is the
/// original author's (a foreign absolute path no browser can open) while the
/// user dropped or picked only the bare file.
pub fn registered_bytes_by_name(path: &str) -> Option<Arc<Vec<u8>>> {
    // Deterministic winner: newest registration first (see SourceRegistry::by_name).
    image_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .by_name(|key| same_file_name(key, path))
}

/// Original image file bytes registered for a reference, resolved the way
/// `decode_reference` resolves pixels: exact reference first, then any
/// registration that names the same file. The web ARCHIVE/ETRANSMIT
/// packages these bytes into the transmittal; `None` means nothing was
/// picked or dropped for the reference this session.
pub fn registered_source_bytes(path: &str) -> Option<Arc<Vec<u8>>> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    registered_bytes(path).or_else(|| registered_bytes_by_name(path))
}

/// The bytes of the file that [`decode_reference`] draws `path` from, under the
/// same rules about servers.
pub fn reference_bytes(path: &str) -> Option<Vec<u8>> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let allowed = crate::servers::allowed(path);
        if is_http_reference(path) {
            return allowed.then(|| fetch_remote(path)).flatten();
        }
        if registered_bytes(path).is_none() && allowed {
            if let Ok(bytes) = std::fs::read(path) {
                return Some(bytes);
            }
        }
    }
    registered_source_bytes(path).map(std::sync::Arc::unwrap_or_clone)
}

/// Drop every memoised image so the next resolve re-reads / re-fetches. Called
/// when a new document is opened — a fresh drawing shouldn't inherit a prior
/// one's stale successes or offline failures.
pub fn clear_image_cache() {
    if let Ok(mut cache) = image_cache().lock() {
        cache.clear();
    }
    live_decodes()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    super::region_decoder::forget_all();
}

/// Brightness and contrast (0–100, 50 = unchanged) as one lookup table per
/// colour channel. Measured against the reference's display of a gradient:
/// brightness is a power curve x^g with g = ((100 − B) / B)^0.72 (0 is black,
/// 100 white); contrast bends lightness around one half the same way,
/// 0.5 ± 0.5·|2x − 1|^h with h = ((100 − C) / C)^0.72 (0 is flat grey, 100 a
/// hard step). Brightness is applied first. Fade is the model's opacity.
pub fn brightness_contrast_lut(brightness: u8, contrast: u8) -> [u8; 256] {
    // ponytail: the 0.72 exponent is a least-squares fit of seven measured
    // levels (within about 10/255); refine with more reference samples.
    let curve = |v: u8| -> f64 {
        let v = v.min(100);
        (f64::from(100 - v) / f64::from(v.max(1))).powf(0.72)
    };
    let mut lut = [0u8; 256];
    for (i, out) in lut.iter_mut().enumerate() {
        let mut x = i as f64 / 255.0;
        x = match brightness.min(100) {
            0 => 0.0,
            100 => {
                if i == 0 {
                    0.0
                } else {
                    1.0
                }
            }
            b => x.powf(curve(b)),
        };
        x = match contrast.min(100) {
            0 => 0.5,
            100 => {
                if x >= 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            c => {
                let d = 2.0 * x - 1.0;
                0.5 + 0.5 * d.signum() * d.abs().powf(curve(c))
            }
        };
        *out = (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    lut
}

/// Per-entity pixel adjustments, applied to both overview and full-resolution reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RasterAdjust {
    pub brightness: u8,
    pub contrast: u8,
    pub white_background: bool,
}

pub const WHITE_BACKGROUND_APP: &str = "OCS_IMAGE_WHITE_BACKGROUND";

impl RasterAdjust {
    pub fn of(image: &document::entities::RasterImage) -> Self {
        let white_background = image
            .common
            .extended_data
            .get_record(WHITE_BACKGROUND_APP)
            .is_some_and(|record| {
                matches!(
                    record.values.as_slice(),
                    [document::xdata::XDataValue::Integer16(1)]
                )
            });
        Self {
            brightness: image.brightness,
            contrast: image.contrast,
            white_background,
        }
    }

    pub fn is_identity(self) -> bool {
        self.brightness == 50 && self.contrast == 50 && !self.white_background
    }

    pub fn apply(self, rgba: &mut [u8]) {
        if self.is_identity() {
            return;
        }
        let lut = (self.brightness != 50 || self.contrast != 50)
            .then(|| brightness_contrast_lut(self.brightness, self.contrast));
        for px in rgba.as_chunks_mut::<4>().0 {
            // Classify the original colours before adjusting display brightness.
            if self.white_background && px[..3].iter().all(|&c| c >= 250) {
                px[3] = 0;
            }
            if let Some(lut) = &lut {
                for channel in &mut px[..3] {
                    *channel = lut[*channel as usize];
                }
            }
        }
    }
}

/// Set the opt-in colour key on a drawing raster, preserving other XDATA.
pub fn set_white_background(doc: &mut document::Document, handle: document::Handle, white: bool) {
    use document::entities::ImageDisplayFlags;
    use document::{EntityType, xdata::XDataValue};
    let Some(EntityType::RasterImage(image)) = doc.get_entity_mut(handle) else {
        return;
    };
    image.flags.insert(ImageDisplayFlags::TRANSPARENCY_ON);
    crate::entities::dispatch::set_entity_xdata(
        doc,
        handle,
        WHITE_BACKGROUND_APP,
        white.then(|| vec![XDataValue::Integer16(1)]),
    );
}

/// The decoded raster with the entity's brightness and contrast applied,
/// memoised per source and setting (the GPU keeps textures per pixel buffer).
/// An entry holds its source buffer, so the address in its key cannot be
/// handed to another decode (a reloaded file) while the entry lives.
pub fn adjusted_image_pixels(
    path: &str,
    pixels: &Arc<Vec<u8>>,
    adjust: RasterAdjust,
) -> Arc<Vec<u8>> {
    if adjust.is_identity() {
        return Arc::clone(pixels);
    }
    type Key = (String, usize, RasterAdjust);
    type Entry = (Arc<Vec<u8>>, Arc<Vec<u8>>);
    static CACHE: OnceLock<Mutex<BudgetedRasterCache<Key, Entry>>> = OnceLock::new();
    let key = (path.to_string(), Arc::as_ptr(pixels) as usize, adjust);
    let cache = CACHE.get_or_init(|| Mutex::new(BudgetedRasterCache::new()));
    if let Some((_, hit)) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(&key) {
        return hit;
    }
    let mut out = pixels.as_ref().clone();
    adjust.apply(&mut out);
    let out = Arc::new(out);
    // The entry pins both buffers, so the budget is charged for both.
    let cost = size_of::<Key>() + pixels.capacity() + out.capacity();
    cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert_with_budget(
            key,
            (Arc::clone(pixels), Arc::clone(&out)),
            cost,
            image_cache_budget_bytes(),
        );
    out
}

/// Resolve an image reference to decoded pixels, memoised per path. Handles a
/// local file and an `http`/`https` URL (fetched synchronously natively; on
/// the web the first resolve kicks a background fetch and returns `None` —
/// the placeholder shows until the fetched bytes land and the poll
/// re-resolves). Returns `None` for anything that can't be shown (missing
/// file, offline, decode error, or a fetch still in flight on the web build).
/// The result — including a `None` — is cached so the raster loader and the
/// unresolved-reference placeholder agree on one answer without fetching
/// twice.
pub fn resolve_image(path: &str) -> Option<DecodedImage> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    let key = path.to_string();
    let budget = image_cache_budget_bytes();
    let (entry, fresh) = {
        let mut cache = image_cache()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        match cache.get(&key) {
            Some(entry) => (entry, false),
            None => {
                let entry = Arc::new(OnceLock::new());
                cache.insert_with_budget(key.clone(), Arc::clone(&entry), 0, budget);
                (entry, true)
            }
        }
    };
    let decoded = entry.get_or_init(|| live_decode(path)).clone();
    if fresh {
        // A hit's cost is already settled; only a fresh decode needs re-registering.
        let cost = size_of::<String>()
            + decoded.as_ref().map_or(0, |image| {
                size_of::<DecodedImage>() + image.pixels.capacity()
            });
        let mut cache = image_cache()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // Invalidation may have dropped our entry while the decode ran.
        let ours = cache
            .get(&key)
            .is_some_and(|cached| Arc::ptr_eq(&cached, &entry));
        if ours {
            if cost > budget {
                // Too big to budget: drop the placeholder instead of retaining it uncounted.
                cache.pop(&key);
            } else {
                cache.insert_with_budget(key, entry, cost, budget);
            }
        }
    }
    decoded
}

/// The live decode of `path` when one is still held, else a fresh decode
/// that is then remembered as live. The remembered copy holds the buffer
/// weakly, so the memory it costs is only the dimensions.
pub fn live_decode(path: &str) -> Option<DecodedImage> {
    let mut live = live_decodes()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some((weak, image)) = live.get(path) {
        if let Some(pixels) = weak.upgrade() {
            return Some(DecodedImage {
                pixels,
                ..image.clone()
            });
        }
    }
    live.retain(|_, (weak, _)| weak.strong_count() > 0);
    drop(live);
    let decoded = decode_reference(path)?;
    let remembered = DecodedImage {
        pixels: Arc::new(Vec::new()),
        ..decoded.clone()
    };
    live_decodes()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(path.to_string(), (Arc::downgrade(&decoded.pixels), remembered));
    Some(decoded)
}

/// Decode a reference to RGBA pixels. Priority: registered bytes (picked or
/// dropped — the only source on the web, where the reference is a name-only
/// path), then the filesystem (native), then any registered file that merely
/// shares the name (a drawing's foreign absolute path vs a dropped file).
/// `http`/`https` references are a network fetch — synchronous on native, a
/// one-shot background fetch on the web whose bytes register under the URL
/// (so the exact URL and any same-name path both resolve afterwards).
/// A server that the user has not allowed is not contacted.
pub fn decode_reference(path: &str) -> Option<DecodedImage> {
    let allowed = crate::servers::allowed(path);
    if is_http_reference(path) {
        // The web fetch registers its bytes under the URL itself; a
        // re-resolve (after the poll re-populates) must read them instead of
        // spawning another fetch.
        #[cfg(target_arch = "wasm32")]
        if let Some(bytes) = registered_bytes(path) {
            return decode_or_note(decode_from_memory(&bytes), path);
        }
        let bytes = allowed.then(|| fetch_remote(path)).flatten()?;
        return decode_or_note(decode_from_memory(&bytes), path);
    }
    // A reference a region decoder reads is drawn whole through it: a raster
    // over the decode budget, or in a format the `image` crate does not read.
    if let Some(attempt) = super::region_decoder::decode_whole(path) {
        return decode_or_note(attempt, path);
    }
    if let Some(bytes) = registered_bytes(path) {
        return decode_or_note(decode_from_memory(&bytes), path);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(decoded) = allowed
        .then(|| decode_or_note(decode_from_file(path), path))
        .flatten()
    {
        return Some(decoded);
    }
    registered_bytes_by_name(path)
        .as_deref()
        .and_then(|bytes| decode_or_note(decode_from_memory(bytes), path))
}

// ── Decode budgets (display-LOD bounding) ───────────────────────────────────
//
// A 500 MB aerial/GIS TIFF can decode to multiple GB of RGBA — enough to kill
// a browser tab, and a 20000×20000 raster alone is a >1 GB GPU texture (the
// image pipeline tiles whatever it receives past `max_texture_dimension_2d`,
// so the CPU-side cost is the real problem). Every decode therefore passes
// two per-target budgets, applied in `decode_with_budgets` below:

/// Ceiling on a full RGBA decode (`width × height × 4`). Decodes that would
/// exceed it run with `image::Limits` pinned to the budget, so the decoder
/// errors instead of ballooning the heap; this module turns that error into a
/// localized refusal (see `refusal_message`) — the pixels are simply not
/// available at full size. Desktops have more headroom than a tab, but the
/// whole decode transient lands at once, so it stays well below typical RAM;
/// wasm lives inside a browser tab whose heap the decode must not pop.
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_DECODE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// wasm: 512 MB of decoded RGBA — comfortably inside a tab's heap.
#[cfg(target_arch = "wasm32")]
pub const MAX_DECODE_BYTES: u64 = 512 * 1024 * 1024;

/// Ceiling on the STORED pixel count — what feeds the GPU upload, the PDF
/// embed, and (on wasm) the session heap. Images over it still decode, up to
/// `MAX_DECODE_BYTES`, but are area-averaged down to the cap before
/// entering an `ImageModel`; the original BYTES stay registered for a future
/// re-decode, and `DecodedImage::source_width/height` keep the file's true
/// dimensions as the entity's sizing truth. Native plots may want the extra
/// headroom (8192² = 67.1 Mpx); the browser keeps a stricter cap
/// (4096² = 16.8 Mpx) to bound both heap and texture upload.
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_DISPLAY_PIXELS: u64 = 8192 * 8192;
#[cfg(target_arch = "wasm32")]
pub const MAX_DISPLAY_PIXELS: u64 = 4096 * 4096;

/// How a probed image size may be decoded under the budgets above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeTier {
    /// Store the decoded pixels untouched.
    Full,
    /// Decode fully, then downsample to the display cap before storing.
    Downsample,
    /// The decode's peak memory would exceed `MAX_DECODE_BYTES`. The probe
    /// bills the peak of the decoder's NATIVE bytes per pixel and the final
    /// RGBA buffer (4/px): both transiently coexist mid-decode on 16-bit
    /// formats, and the decoder's own limits reserve at native bpp — so an
    /// image is refused up front when either exceeds the budget, without
    /// decoding.
    OverBudget,
}

/// The decoder's own memory accounting for a format: how many bytes per
/// pixel the DECODE transiently needs (native layout, plus the RGBA output
/// where they coexist) and any codec-specific scratch multiplier on top.
pub struct NativeFootprint {
    /// Peak bytes per pixel during decode (native bpp + RGBA where both
    /// live simultaneously; plain 8-bit formats overlap them in place).
    pub peak_bpp: u64,
    /// Extra codec scratch allowance the decoder stacks on the reserve
    /// (image's TIFF codec needs ~3x in the worst strip/tile layout).
    pub codec_factor: u64,
    /// Peak bytes per pixel of the decode alone, before any RGBA
    /// conversion: what an image over the display cap holds, since it is
    /// area-averaged in its native layout and only the small result is
    /// turned into RGBA.
    pub decode_bpp: u64,
}

pub fn native_footprint(
    format: Option<image::ImageFormat>,
    color: Option<image::ColorType>,
) -> NativeFootprint {
    let native_bpp = color.map_or(4u64, |color| match color {
        image::ColorType::L8 => 1,
        image::ColorType::La8 => 2,
        image::ColorType::Rgb8 => 3,
        image::ColorType::Rgba8 => 4,
        image::ColorType::L16 => 2,
        image::ColorType::La16 => 4,
        image::ColorType::Rgb16 => 6,
        image::ColorType::Rgba16 => 8,
        image::ColorType::Rgb32F => 12,
        image::ColorType::Rgba32F => 16,
        _ => 4,
    });
    // A probed color type with no built-in format is the hooked JPEG 2000
    // decoder. It works in f32 planes outside `image::Limits`, so it is billed
    // here: about 8 B/px per channel plus the output (hayro-jpeg2000 0.5
    // measured ~27 B/px peak on a single-tile RGB file).
    let jpeg2000_peak = match (format, color) {
        (None, Some(color)) => Some(u64::from(color.channel_count()) * 8 + 4),
        _ => None,
    };
    // `DynamicImage::into_rgba8` only MOVES for Rgba8; every other layout
    // — including the 4 B/px La16 — allocates the RGBA destination while
    // the native buffer is still alive, so both coexist (image 0.25
    // buffer.rs cast_in_color_space).
    let peak_bpp = if matches!(color, Some(image::ColorType::Rgba8)) {
        4
    } else {
        native_bpp + 4
    };
    let peak_bpp = jpeg2000_peak.unwrap_or(peak_bpp);
    let decode_bpp = jpeg2000_peak.unwrap_or(native_bpp);
    // GIF decodes the frame into its own buffer while the screen-sized
    // output buffer is live — two RGBA-sized allocations coexist.
    let (peak_bpp, decode_bpp) = match format {
        Some(image::ImageFormat::Gif) => (peak_bpp.max(8), decode_bpp.max(8)),
        _ => (peak_bpp, decode_bpp),
    };
    // tiff 0.11 splits the given budget between the frame buffer and the
    // chunk scratch (a TOTAL cap), so no multiplier is needed: the honest
    // peak is the coexisting native+RGBA pair, already in peak_bpp.
    let codec_factor = 1;
    NativeFootprint {
        peak_bpp,
        codec_factor,
        decode_bpp,
    }
}

/// Budget decision for probed pixel dimensions. Pure and cfg-independent
/// when the budgets are passed explicitly, so tests can probe arbitrary
/// budgets; the decode path always passes this target's constants.
#[cfg_attr(not(test), allow(dead_code))]
pub fn tier_for(width: u32, height: u32, max_decode_bytes: u64, max_display_pixels: u64) -> DecodeTier {
    tier_for_native(width, height, 4, 4, 1, max_decode_bytes, max_display_pixels)
}

/// [`tier_for`] with the probed format's native footprint: the caller
/// supplies the probe's color type and format so 16-bit images are billed
/// at what their decode actually allocates.
pub fn tier_for_native(
    width: u32,
    height: u32,
    peak_bpp: u64,
    decode_bpp: u64,
    codec_factor: u64,
    max_decode_bytes: u64,
    max_display_pixels: u64,
) -> DecodeTier {
    let pixels = width as u64 * height as u64;
    if decode_peak_bytes(
        width,
        height,
        peak_bpp,
        decode_bpp,
        codec_factor,
        max_display_pixels,
    )
        > max_decode_bytes
    {
        DecodeTier::OverBudget
    } else if pixels <= max_display_pixels {
        DecodeTier::Full
    } else {
        DecodeTier::Downsample
    }
}

/// The most memory decoding an image of this size holds at once: the
/// decoder's native buffer next to its RGBA output, or, when it is over the
/// display cap, the native buffer next to the downsampled output in native
/// layout and its RGBA copy (the area average needs no scratch of its own,
/// and the full-size image is never turned into RGBA).
pub fn decode_peak_bytes(
    width: u32,
    height: u32,
    peak_bpp: u64,
    decode_bpp: u64,
    codec_factor: u64,
    max_display_pixels: u64,
) -> u64 {
    let pixels = width as u64 * height as u64;
    if pixels <= max_display_pixels {
        return pixels.saturating_mul(peak_bpp).saturating_mul(codec_factor);
    }
    let (target_w, target_h) = downsample_to_cap(width, height, max_display_pixels);
    pixels
        .saturating_mul(decode_bpp)
        .saturating_mul(codec_factor)
        .saturating_add(target_w as u64 * target_h as u64 * (decode_bpp + 4))
}

/// Largest dimensions that keep `width × height` within `cap` while
/// preserving the aspect ratio: each side floors (so the product never
/// exceeds the cap while both sides stay above 1 px) and clamps to 1 px — a
/// degenerate strip may then stay slightly over, since it cannot shrink
/// further. Images already within the cap pass through unchanged.
pub fn downsample_to_cap(width: u32, height: u32, cap: u64) -> (u32, u32) {
    let pixels = width as u64 * height as u64;
    if width == 0 || height == 0 || pixels <= cap {
        return (width, height);
    }
    let scale = (cap as f64 / pixels as f64).sqrt();
    let shrink = |dim: u32| {
        let scaled = (dim as f64 * scale).floor() as u64;
        scaled.clamp(1, dim as u64) as u32
    };
    (shrink(width), shrink(height))
}

/// Outcome of one tiered decode attempt.
pub enum DecodeAttempt {
    /// Pixels decoded — and display-capped when the tier called for it —
    /// ready to store.
    Decoded(DecodedImage),
    /// The decoder's limits rejected the image: full RGBA would exceed
    /// `MAX_DECODE_BYTES`. Carries the probed dimensions and the memory the
    /// decode would need for the refusal note; the caller decides how to
    /// surface it.
    Refused { width: u32, height: u32, need: u64 },
    /// Unreadable, unsupported, or corrupt.
    Failed,
}

/// Teach the `image` crate JPEG 2000, so `image::open`, `image_dimensions`,
/// `load_from_memory` and `ImageReader` handle `.jp2` like a built-in format.
/// Safe to call repeatedly; only the first call registers.
pub fn register_jpeg2000() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        hayro_jpeg2000::integration::register_decoding_hook();
    });
}

/// Decode an image through the budget tiers. The header dimensions are
/// probed BEFORE any pixel decode, so the tiers act on size alone; `open` is
/// called twice — once for the probe, once for the decode — because both
/// passes consume the reader.
pub fn decode_with_budgets<R: std::io::BufRead + std::io::Seek>(
    open: impl Fn() -> std::io::Result<image::ImageReader<R>>,
    max_decode_bytes: u64,
    max_display_pixels: u64,
) -> DecodeAttempt {
    register_jpeg2000();
    // Probe pass: header dimensions AND color type, no pixel decode. The
    // probe reader carries the full budget too so constructing a decoder on
    // a huge-but-in-budget header cannot itself fail on image's default
    // 512 MiB probe limits.
    let probed = open()
        .and_then(|reader| reader.with_guessed_format())
        .ok()
        .and_then(|mut reader| {
            let format = reader.format();
            let mut probe_limits = image::Limits::default();
            probe_limits.max_alloc = Some(max_decode_bytes);
            reader.limits(probe_limits);
            use image::ImageDecoder as _;
            let decoder = reader.into_decoder().ok()?;
            let (width, height) = decoder.dimensions();
            let color = decoder.color_type();
            Some((width, height, format, color))
        });
    let tier = probed.map_or(DecodeTier::Full, |(width, height, format, color)| {
        let footprint = native_footprint(format, Some(color));
        tier_for_native(
            width,
            height,
            footprint.peak_bpp,
            footprint.decode_bpp,
            footprint.codec_factor,
            max_decode_bytes,
            max_display_pixels,
        )
    });
    // What the refusal reports: the peak the tier billed, and never a figure
    // under the limit for a decode the decoder itself refused.
    let need = probed.map_or(max_decode_bytes + 1, |(width, height, format, color)| {
        let footprint = native_footprint(format, Some(color));
        decode_peak_bytes(
            width,
            height,
            footprint.peak_bpp,
            footprint.decode_bpp,
            footprint.codec_factor,
            max_display_pixels,
        )
        .max(max_decode_bytes + 1)
    });

    // Trust the probe, not the decoder limits: the tier above bills the
    // decode's real peak (native bpp, codec scratch), so an OverBudget
    // image provably cannot fit; refuse without decoding. This covers the
    // grayscale/RGB over-RGBA-budget balloon AND the 16-bit formats whose
    // native layout is double the RGBA size.
    if tier == DecodeTier::OverBudget {
        return DecodeAttempt::Refused {
            width: probed.map_or(0, |(width, _, _, _)| width),
            height: probed.map_or(0, |(_, height, _, _)| height),
            need,
        };
    }

    let mut reader = match open().and_then(|reader| reader.with_guessed_format()) {
        Ok(reader) => reader,
        Err(_) => return DecodeAttempt::Failed,
    };
    // For formats that FIT the budget, the limits still guard runaway
    // allocations mid-decode. GIF is special: the probe reads the LOGICAL
    // SCREEN, but a crafted frame may declare itself arbitrarily larger
    // and the gif crate does not enforce frame-vs-screen consistency — so
    // the frame buffer is capped to the probed size plus slack, refusing
    // frame bombs into the existing Refused path. TIFF stacks its own
    // intermediate scratch on top of the reserve (~3x worst case in image
    // 0.25); the tier already folded that factor in, and the allowance
    // matches it so an in-tier TIFF never codec-refuses.
    let mut limits = image::Limits::default();
    // tiff 0.11 SPLITS this cap between the frame buffer and chunk scratch
    // (a total ceiling), so the plain budget is the right allowance; the
    // ×3 multiplier that image's older tiff codec needed would instead
    // admit hostile chunk transients up to 3× the budget.
    limits.max_alloc = Some(match reader.format() {
        Some(image::ImageFormat::Gif) => probed
            .map(|(width, height, _, _)| {
                (width as u64)
                    .saturating_mul(height as u64)
                    .saturating_mul(4)
                    + 64 * 1024 * 1024
            })
            .unwrap_or(max_decode_bytes)
            .min(max_decode_bytes),
        _ => max_decode_bytes,
    });
    reader.limits(limits);
    let img = match reader.decode() {
        Ok(img) => img,
        Err(image::ImageError::Limits(_)) => {
            return DecodeAttempt::Refused {
                width: probed.map_or(0, |(width, _, _, _)| width),
                height: probed.map_or(0, |(_, height, _, _)| height),
                need,
            };
        }
        Err(_) => return DecodeAttempt::Failed,
    };

    let (width, height) = (img.width(), img.height());
    // Display cap: an OverBudget decode that succeeded (native headroom) is
    // necessarily over the cap too — the budgets' invariant guarantees it —
    // so both capping tiers downsample before storing.
    let (target_w, target_h) = match tier {
        DecodeTier::Full => (width, height),
        DecodeTier::Downsample | DecodeTier::OverBudget => {
            downsample_to_cap(width, height, max_display_pixels)
        }
    };
    // An area average in the decoder's own layout: right for the large
    // reductions the cap makes, and it allocates only the output, so only
    // the reduced image is turned into RGBA. A 3 B/px RGB orthophoto of a
    // few hundred megapixels then needs no full-size RGBA copy (#2726,
    // #4999).
    let rgba = if target_w != width || target_h != height {
        img.thumbnail_exact(target_w, target_h).into_rgba8()
    } else {
        img.into_rgba8()
    };
    let (stored_w, stored_h) = rgba.dimensions();
    // Sizing truth: the file's probed dimensions, not the (possibly reduced)
    // buffer's, so placement and aspect come from the original raster.
    let (source_width, source_height) = probed.map_or((stored_w, stored_h), |(w, h, _, _)| (w, h));
    DecodeAttempt::Decoded(DecodedImage {
        pixels: Arc::new(rgba.into_raw()),
        width: stored_w,
        height: stored_h,
        source_width,
        source_height,
    })
}

/// Decode in-memory image bytes (picked file, drop, or network body) to RGBA,
/// bounded by the decode/display budgets.
pub fn decode_from_memory(bytes: &[u8]) -> DecodeAttempt {
    decode_with_budgets(
        || Ok(image::ImageReader::new(std::io::Cursor::new(bytes))),
        MAX_DECODE_BYTES,
        MAX_DISPLAY_PIXELS,
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub fn decode_from_file(path: &str) -> DecodeAttempt {
    decode_with_budgets(
        || image::ImageReader::open(path),
        MAX_DECODE_BYTES,
        MAX_DISPLAY_PIXELS,
    )
}

/// Localized over-budget refusal for `path`: names the image, its probed
/// dimensions, the memory its decode would need (`need` bytes), and the
/// limit itself.
/// A TIFF stored in tiles or short strips does not reach it: the region
/// decoder (`tiff_region`) reads it in parts instead of whole.
pub fn refusal_message(path: &str, width: u32, height: u32, need: u64) -> String {
    let name = std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    if width == 0 || height == 0 {
        // The probe could not determine a size (exotic header) — do not
        // print a self-contradictory "0x0 px" figure.
        return crate::tf!(
            "\"{name}\" could not be sized from its header and decoding it exceeded the {limit} MB image limit of this build — it cannot be attached.",
            name = name,
            limit = MAX_DECODE_BYTES / (1024 * 1024)
        )
        .into_owned();
    }
    let decoded_mb = need.div_ceil(1024 * 1024);
    let limit_mb = MAX_DECODE_BYTES / (1024 * 1024);
    crate::tf!(
        "\"{name}\" is {width}×{height} px and would decode to {decoded} MB, over the {limit} MB image limit of this build — it cannot be attached. Images within the limit are attached at a reduced display resolution when needed.",
        name = name,
        width = width,
        height = height,
        decoded = decoded_mb,
        limit = limit_mb
    )
    .into_owned()
}

/// Over-budget refusals recorded by `decode_or_note`, drained by the UI
/// (open/drop settle, image pick) to reach the command line.
pub fn refusal_notes() -> &'static Mutex<Vec<String>> {
    static NOTES: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    NOTES.get_or_init(|| Mutex::new(Vec::new()))
}

/// Take and clear every recorded decode refusal (most recent last).
/// Peek without draining — callers that only want THEIR note (the pick
/// path) must not consume refusals queued for other references.
pub fn decode_refusals() -> Vec<String> {
    refusal_notes()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

/// Take and clear — for the drains that own every queued note (the poll and
/// the open-settle paths).
pub fn take_decode_refusals() -> Vec<String> {
    let mut notes = refusal_notes()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    std::mem::take(&mut *notes)
}

/// Store one decode outcome: pixels pass through, a refusal is noted for the
/// UI, and anything else is a plain `None` (broken-reference placeholder).
pub fn decode_or_note(attempt: DecodeAttempt, path: &str) -> Option<DecodedImage> {
    match attempt {
        DecodeAttempt::Decoded(decoded) => Some(decoded),
        DecodeAttempt::Refused {
            width,
            height,
            need,
        } => {
            // Several references can name the same over-budget file; keep
            // one note per distinct message so the command line is not
            // spammed by a drawing that inserts it repeatedly.
            let message = refusal_message(path, width, height, need);
            let mut notes = refusal_notes()
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if notes.last() != Some(&message) {
                notes.push(message);
            }
            None
        }
        DecodeAttempt::Failed => None,
    }
}

/// Fetch a remote image reference. `http`/`https` only (the caller checks the
/// scheme, so `file://` and other schemes are never followed); bounded by a
/// request timeout and a response-size cap so a slow or hostile URL can't hang
/// the load or exhaust memory. Native builds fetch synchronously through
/// `ureq`; the web build defers to [`fetch_remote`] in the wasm block below.
#[cfg(not(target_arch = "wasm32"))]
pub fn fetch_remote(url: &str) -> Option<Vec<u8>> {
    let agent = crate::network::agent(std::time::Duration::from_secs(8));
    let mut resp = agent
        .get(url)
        .header("User-Agent", crate::network::USER_AGENT)
        .call()
        .ok()?;
    const MAX_BYTES: u64 = 32 * 1024 * 1024;
    resp.body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .ok()
}

// ── Web remote raster fetch ────────────────────────────────────────────────
//
// A browser has no synchronous fetch, so the wasm `fetch_remote` can only
// START the request: the first resolve of an `http`/`https` reference spawns
// a background task, memoises the miss, and leaves the placeholder showing.
// When the task settles it registers its bytes under the URL (the same
// source registry a pick or drop uses) and queues an outcome for the 50 ms
// control poll, which re-resolves the drawing's image models — the exact
// flow a dropped raster file already takes.
#[cfg(target_arch = "wasm32")]
mod web_fetch {
    use super::register_source;
    use std::collections::{HashSet, VecDeque};
    use std::sync::{Arc, Mutex, OnceLock};

    /// Bodies above this are refused (with a surfaced note) before and after
    /// the read, so a hostile URL can't exhaust wasm memory. The web cap is
    /// roomier than the native 32 MB because there is no streaming reader
    /// behind a `fetch()` body here.
    const MAX_BYTES: u64 = 64 * 1024 * 1024;
    /// Connect+body deadline, mirroring the native agent timeout.
    const TIMEOUT_MS: i32 = 8000;
    /// Outcomes the poll hasn't drained yet; a stuck app can't grow this
    /// without bound. Same cap convention as the drop queues.
    const OUTCOME_CAP: usize = 32;

    /// Why a remote fetch failed. Kept structured so the surface (command
    /// line) localizes the sentence; the URL travels alongside.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum RemoteFetchError {
        /// The request never produced a response: offline, DNS, refused, or
        /// (most commonly on the web) a CORS block — the surfaced note says
        /// so, because a CORS failure looks like an opaque network error to
        /// the page.
        Network,
        /// The server answered with a non-OK status (404, 500, …).
        Status(u16),
        /// The declared or received body exceeded [`MAX_BYTES`].
        TooLarge,
        /// The abort deadline fired first.
        Timeout,
    }

    /// A settled background fetch, drained by the app's control poll.
    #[derive(Debug)]
    pub enum RemoteFetchOutcome {
        /// Bytes landed in the source registry under this URL/name — the
        /// poll re-resolves image models referencing it (exact URL or a
        /// same-file-name path both match).
        Loaded(String),
        /// The fetch failed; the caller localizes [`RemoteFetchError`].
        Failed(String, RemoteFetchError),
    }

    fn attempted() -> &'static Mutex<HashSet<String>> {
        static ATTEMPTED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
        ATTEMPTED.get_or_init(|| Mutex::new(HashSet::new()))
    }

    fn outcomes() -> &'static Mutex<VecDeque<RemoteFetchOutcome>> {
        static OUTCOMES: OnceLock<Mutex<VecDeque<RemoteFetchOutcome>>> = OnceLock::new();
        OUTCOMES.get_or_init(|| Mutex::new(VecDeque::new()))
    }

    /// Queue a settled outcome for the poll. Extras beyond the cap are
    /// dropped with a console warning, mirroring the drop queues.
    fn push_outcome(outcome: RemoteFetchOutcome) {
        let mut queue = outcomes()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if queue.len() >= OUTCOME_CAP {
            drop(queue);
            web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(
                "ocs: remote-image outcome queue full; dropping an outcome",
            ));
            // The dropped outcome may be a Loaded whose rebuild trigger is
            // lost; remember that so the next poll does one unconditional
            // image re-resolution instead of waiting for another event.
            *overflowed()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
            return;
        }
        queue.push_back(outcome);
    }

    /// Whether an outcome was dropped at the cap and a catch-up rebuild is
    /// owed. [`take_overflowed`] consumes it.
    fn overflowed() -> &'static Mutex<bool> {
        static FLAG: OnceLock<Mutex<bool>> = OnceLock::new();
        FLAG.get_or_init(|| Mutex::new(false))
    }

    /// Consume the dropped-outcome flag (see [`overflowed`]).
    pub fn take_overflowed() -> bool {
        let mut flag = overflowed()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::replace(&mut *flag, false)
    }

    /// Pop the oldest settled remote fetch the poll has not handled yet.
    pub fn take_outcome() -> Option<RemoteFetchOutcome> {
        outcomes()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
    }

    /// Why did the `fetch()` promise reject? An abort arrives as a
    /// `DOMException` named `AbortError`; everything else (a `TypeError`,
    /// in practice) is a network-level failure the page cannot distinguish
    /// from a CORS block.
    fn rejection_kind(error: &wasm_bindgen::JsValue) -> RemoteFetchError {
        use wasm_bindgen::JsCast;
        match error.dyn_ref::<web_sys::DomException>() {
            Some(exception) if exception.name() == "AbortError" => RemoteFetchError::Timeout,
            _ => RemoteFetchError::Network,
        }
    }

    /// Read a response body incrementally, refusing past [`MAX_BYTES`] the
    /// moment the cap is crossed (not after buffering the whole body).
    async fn stream_body_capped(
        window: &web_sys::Window,
        response: &web_sys::Response,
    ) -> Result<Vec<u8>, RemoteFetchError> {
        use wasm_bindgen::JsCast;
        use wasm_bindgen_futures::JsFuture;

        let Some(stream) = response.body() else {
            // No stream API (or already consumed): fall back to buffering,
            // with the received-length check still applying after.
            let buffer = JsFuture::from(
                response
                    .array_buffer()
                    .map_err(|_| RemoteFetchError::Network)?,
            )
            .await
            .map_err(|error| rejection_kind(&error))?;
            let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
            if bytes.len() as u64 > MAX_BYTES {
                return Err(RemoteFetchError::TooLarge);
            }
            return Ok(bytes);
        };
        let reader = stream
            .get_reader()
            .dyn_into::<web_sys::ReadableStreamDefaultReader>()
            .map_err(|_| RemoteFetchError::Network)?;
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let chunk = JsFuture::from(reader.read())
                .await
                .map_err(|error| rejection_kind(&error))?;
            let done = js_sys::Reflect::get(&chunk, &wasm_bindgen::JsValue::from_str("done"))
                .ok()
                .and_then(|value| value.as_bool())
                .unwrap_or(true);
            if done {
                break;
            }
            let value = js_sys::Reflect::get(&chunk, &wasm_bindgen::JsValue::from_str("value"))
                .map_err(|_| RemoteFetchError::Network)?;
            let view = js_sys::Uint8Array::new(&value);
            if bytes.len() as u64 + view.length() as u64 > MAX_BYTES {
                // Release the reader lock so the underlying connection can
                // be torn down, then refuse.
                let _ = JsFuture::from(reader.cancel()).await;
                return Err(RemoteFetchError::TooLarge);
            }
            bytes.extend_from_slice(&view.to_vec());
        }
        let _ = window; // reader holds the stream; window kept for symmetry
        Ok(bytes)
    }

    /// The actual request. `GET url` with an abort signal armed at
    /// [`TIMEOUT_MS`]; the body is refused past [`MAX_BYTES`] using the
    /// declared `Content-Length` first and the received length second.
    /// `pub(crate)` so the `?file=` deep link can fetch its drawing through
    /// this exact reader (see `io::web_link`).
    pub async fn fetch_once(url: &str) -> Result<Vec<u8>, RemoteFetchError> {
        use wasm_bindgen::JsCast;
        use wasm_bindgen_futures::JsFuture;

        struct TimeoutGuard {
            window: web_sys::Window,
            id: i32,
            _abort: wasm_bindgen::closure::Closure<dyn FnMut()>,
        }
        impl Drop for TimeoutGuard {
            fn drop(&mut self) {
                self.window.clear_timeout_with_handle(self.id);
            }
        }

        let window = web_sys::window().ok_or(RemoteFetchError::Network)?;
        let controller = web_sys::AbortController::new().map_err(|_| RemoteFetchError::Network)?;
        let init = web_sys::RequestInit::new();
        init.set_method("GET");
        init.set_signal(Some(&controller.signal()));
        let request = web_sys::Request::new_with_str_and_init(url, &init)
            .map_err(|_| RemoteFetchError::Network)?;
        // Arm the deadline and clear the timer (and closure) on every exit path.
        let abort = wasm_bindgen::closure::Closure::once(move || controller.abort());
        let timer_id = window
            .set_timeout_with_callback_and_timeout_and_arguments(
                abort.as_ref().unchecked_ref(),
                TIMEOUT_MS,
                &js_sys::Array::new(),
            )
            .map_err(|_| RemoteFetchError::Network)?;
        let _timeout_guard = TimeoutGuard {
            window: window.clone(),
            id: timer_id,
            _abort: abort,
        };

        let response = JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(|error| rejection_kind(&error))?
            .dyn_into::<web_sys::Response>()
            .map_err(|_| RemoteFetchError::Network)?;
        if !response.ok() {
            return Err(RemoteFetchError::Status(response.status()));
        }
        // Pre-check the declared size so an oversized body is refused before
        // it is buffered; then STREAM the body, aborting the moment the
        // received bytes pass MAX_BYTES — array_buffer() would materialize
        // a hostile chunked reply in full before any check could fire.
        let declared = response
            .headers()
            .get("Content-Length")
            .ok()
            .flatten()
            .and_then(|value| value.trim().parse::<u64>().ok());
        if declared.is_some_and(|declared| declared > MAX_BYTES) {
            return Err(RemoteFetchError::TooLarge);
        }
        stream_body_capped(&window, &response).await
    }

    /// Start the background fetch for `url` if one hasn't been attempted this
    /// session. Each URL is fetched at most once: successes register under
    /// the URL (and survive `clear_image_cache` — they live in the source
    /// registry), and failures stay unretried like the font store's `Failed`
    /// state, so a hostile or dead URL cannot be re-hammered by every scene
    /// rebuild.
    pub fn spawn(url: &str) {
        let url = url.trim().to_string();
        {
            let mut attempted = attempted()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !attempted.insert(url.clone()) {
                return;
            }
        }
        wasm_bindgen_futures::spawn_local(async move {
            match fetch_once(&url).await {
                Ok(bytes) => {
                    register_source(&url, Arc::new(bytes));
                    push_outcome(RemoteFetchOutcome::Loaded(url));
                }
                Err(error) => push_outcome(RemoteFetchOutcome::Failed(url, error)),
            }
        });
    }
}

/// Web: kick the one-shot background fetch and miss now — the placeholder
/// shows until the poll sees the registered bytes (see `web_fetch` above).
#[cfg(target_arch = "wasm32")]
pub fn fetch_remote(url: &str) -> Option<Vec<u8>> {
    web_fetch::spawn(url);
    None
}

#[cfg(target_arch = "wasm32")]
pub use web_fetch::{
    take_outcome as take_remote_fetch_outcome, take_overflowed, RemoteFetchError,
    RemoteFetchOutcome,
};
// The capped streaming reader itself, shared with the `?file=` deep-link
// fetch (`io::web_link`) so both doors enforce the same 64 MB / 8 s bounds.
#[cfg(target_arch = "wasm32")]
pub use web_fetch::fetch_once as fetch_url_bytes;

#[cfg(test)]
mod white_background_tests {
    use super::*;
    use document::{entities::RasterImage, types::Vector3};

    fn add_image(
        doc: &mut document::Document,
        path: &str,
        width: u32,
        height: u32,
    ) -> document::Handle {
        let image = RasterImage::new(
            path,
            Vector3::default(),
            f64::from(width),
            f64::from(height),
        );
        doc.add_entity(document::EntityType::RasterImage(Box::new(image)))
            .unwrap()
    }

    fn image(doc: &document::Document, handle: document::Handle) -> &RasterImage {
        let Some(document::EntityType::RasterImage(image)) = doc.get_entity(handle) else {
            panic!("expected a raster image");
        };
        image
    }

    #[test]
    fn white_key_can_be_removed_after_dwg_roundtrip() {
        use document::{
            io::dwg::{DwgReader, DwgWriter},
            xdata::XDataValue,
        };
        let roundtrip = |doc: &document::Document| {
            let bytes = DwgWriter::write_to_vec(doc).unwrap();
            document::Document::from(
                DwgReader::from_stream(std::io::Cursor::new(bytes))
                    .read()
                    .unwrap(),
            )
        };
        let mut doc = document::Document::new();
        let handle = add_image(&mut doc, "test.ecw", 4, 1);
        crate::entities::dispatch::set_entity_xdata(
            &mut doc,
            handle,
            "OTHER",
            Some(vec![XDataValue::Integer16(8)]),
        );
        set_white_background(&mut doc, handle, true);
        let mut doc = roundtrip(&doc);
        assert!(RasterAdjust::of(image(&doc, handle)).white_background);
        set_white_background(&mut doc, handle, false);
        let doc = roundtrip(&doc);
        let raster = image(&doc, handle);
        assert!(!RasterAdjust::of(raster).white_background);
        assert!(raster.common.extended_data.get_record("OTHER").is_some());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "set OCS_MOSAIC_TEST_ECW to an ECW with a near-white no-data margin"]
    fn mosaic_key_on_local_ecw() {
        use super::super::region_decoder::{decode_region, region_decoder};
        let path = std::env::var("OCS_MOSAIC_TEST_ECW").expect("local ECW path");
        let (decoder, info) = region_decoder(&path).expect("native ECW reader");
        assert_eq!(decoder.name(), "ECW");
        let w = 256.min(info.width);
        let h = 256.min(info.height);
        let rects = [
            ([0, 0, info.width, info.height], (w, h)),
            ([0, 0, w, h], (w, h)),
            ([info.width - w, 0, w, h], (w, h)),
            ([0, info.height - h, w, h], (w, h)),
            ([info.width - w, info.height - h, w, h], (w, h)),
        ];
        let mut doc = document::Document::new();
        let handle = add_image(&mut doc, &path, info.width, info.height);
        set_white_background(&mut doc, handle, true);
        let adjust = RasterAdjust::of(image(&doc, handle));
        let (mut transparent, mut unchanged) = (0, 0);
        for (rect, out) in rects {
            let decoded = decode_region(&path, rect, out).expect("decode sampled window");
            let masked = adjusted_image_pixels(&path, &decoded.pixels, adjust);
            for (source, result) in decoded
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .zip(masked.as_chunks::<4>().0)
            {
                assert_eq!(source[..3], result[..3]);
                if source[..3].iter().all(|&c| c >= 250) {
                    assert_eq!(result[3], 0);
                    transparent += usize::from(source[3] != 0);
                } else {
                    assert_eq!(result[3], source[3]);
                    unchanged += 1;
                }
            }
        }
        assert!(
            transparent > 0 && unchanged > 0,
            "no-data margin and photo required"
        );
        println!(
            "{} × {} native ECW; {transparent} newly transparent pixels, {unchanged} photo samples unchanged",
            info.width, info.height
        );
    }

    #[test]
    fn white_key_is_opt_in_and_preserves_other_alpha() {
        let mut doc = document::Document::new();
        let handle = add_image(&mut doc, "test.ecw", 4, 1);
        let original = Arc::new(vec![
            255, 254, 250, 255, 249, 255, 255, 255, 9, 30, 80, 100, 60, 80, 90, 0,
        ]);
        let plain =
            adjusted_image_pixels("test.ecw", &original, RasterAdjust::of(image(&doc, handle)));
        assert!(Arc::ptr_eq(&plain, &original));
        set_white_background(&mut doc, handle, true);
        let masked =
            adjusted_image_pixels("test.ecw", &original, RasterAdjust::of(image(&doc, handle)));
        assert_eq!(
            masked.as_slice(),
            &[
                255, 254, 250, 0, 249, 255, 255, 255, 9, 30, 80, 100, 60, 80, 90, 0
            ]
        );
        assert_eq!(original[3], 255);
        if let Some(document::EntityType::RasterImage(image)) = doc.get_entity_mut(handle) {
            image.brightness = 100;
        }
        let adjusted =
            adjusted_image_pixels("test.ecw", &original, RasterAdjust::of(image(&doc, handle)));
        assert_eq!(
            [adjusted[3], adjusted[7], adjusted[11], adjusted[15]],
            [0, 255, 100, 0]
        );
        set_white_background(&mut doc, handle, false);
        assert!(!RasterAdjust::of(image(&doc, handle)).white_background);
    }
}
