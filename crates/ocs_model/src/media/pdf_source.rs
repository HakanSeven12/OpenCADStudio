//! The bytes of the PDF files a drawing references, shared by every reader,
//! and the rendered pages kept within a memory budget.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use lru::LruCache;

/// One rasterised PDF page. `dpi` ties its pixel size to its physical size.
pub struct PdfPage {
    pub pixels: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub dpi: f32,
}

/// Source path, page, DPI bits and whether the page background is transparent.
pub type PageKey = (String, String, u32, bool);

/// LRU memo with a byte budget, counted from each entry's reported cost.
pub struct BudgetedRasterCache<K: std::hash::Hash + Eq, V> {
    pub entries: LruCache<K, (V, usize)>,
    pub bytes: usize,
}

pub fn page_cache() -> &'static Mutex<BudgetedRasterCache<PageKey, Option<Arc<PdfPage>>>> {
    static CACHE: OnceLock<Mutex<BudgetedRasterCache<PageKey, Option<Arc<PdfPage>>>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BudgetedRasterCache::new()))
}

pub fn source_cache() -> &'static Mutex<HashMap<String, Arc<Vec<u8>>>> {
    static SOURCES: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    SOURCES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Registration order of the PDF source cache, oldest first, so eviction can
/// drop the oldest registrations before the newest. Mirrors the bounded
/// registry in `ocs_io::xref` (there capped by count; here by bytes, below).
fn source_order() -> &'static Mutex<VecDeque<String>> {
    static ORDER: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
    ORDER.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Byte budget for the registered source bytes (compressed file bytes, not
/// decoded rasters). Without it every PDF/DWF ever picked stayed resident for
/// the process lifetime — on wasm the heap then grows until the tab dies
/// (the failure the xref registry's count cap exists to prevent); natively,
/// [`source_bytes`] re-reads from disk after an eviction, so the cost is a
/// re-read, while the web simply needs a re-pick. Tunable with
/// `OCS_SOURCE_CACHE_MB`; the newest registration is always kept, however
/// large it is alone.
pub fn source_cache_budget_bytes() -> usize {
    const DEFAULT_MIB: usize = 256;
    std::env::var("OCS_SOURCE_CACHE_MB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_MIB)
        .saturating_mul(1024 * 1024)
}

/// Drop oldest registrations until the total fits `budget`, always keeping at
/// least the newest entry (so a single oversized file still registers).
/// Shared with the image source registry, whose deterministic newest-wins
/// resolution also walks registration order.
pub(crate) fn evict_oldest_sources(
    sources: &mut HashMap<String, Arc<Vec<u8>>>,
    order: &mut VecDeque<String>,
    budget: usize,
) {
    let mut total: usize = sources.values().map(|bytes| bytes.len()).sum();
    while total > budget && sources.len() > 1 {
        let Some(oldest) = order.pop_front() else {
            break;
        };
        if let Some(evicted) = sources.remove(&oldest) {
            total -= evicted.len();
        }
    }
}

/// Insert bytes into the source registry, evicting oldest registrations past
/// the byte budget (see [`source_cache_budget_bytes`]).
pub fn insert_source(path: &str, bytes: Arc<Vec<u8>>) {
    let mut sources = source_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut order = source_order()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if !sources.contains_key(path) {
        order.push_back(path.to_string());
    }
    sources.insert(path.to_string(), bytes);
    evict_oldest_sources(&mut sources, &mut order, source_cache_budget_bytes());
}

/// Keep bytes selected through a file dialog. Browsers expose no reusable path,
/// while native builds also benefit by avoiding a second disk read.
pub fn register_source(path: &str, bytes: Arc<Vec<u8>>) {
    insert_source(path, bytes);
    page_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|(cached_path, _, _, _)| cached_path != path);
    adjusted_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|key| key.0 != path);
}

/// Size of a 1-based page in inches (its rendered width and height at 72
/// points per inch). An underlay is one drawing unit per page inch.
pub fn page_size_inches(path: &str, page: &str) -> Option<(f64, f64)> {
    let bytes = source_bytes(path)?;
    let pdf = crate::media::pdf_password::open(path, bytes).ok()?;
    let page_no = page.trim().parse::<usize>().ok()?;
    let page = pdf.pages().get(page_no.checked_sub(1)?)?;
    let (w, h) = page.render_dimensions();
    Some((w as f64 / 72.0, h as f64 / 72.0))
}

/// Display adjustments of an underlay page, applied to its display raster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageAdjust {
    /// 0..=100; 100 keeps the colours, lower values pull their lightness
    /// towards `contrast_pivot` (hue and saturation kept).
    pub contrast: u8,
    /// The lightness contrast 0 leaves every colour at, in thousandths:
    /// measured 500 for PDF and 243 for DWF; a DGN model's follows its
    /// colours.
    pub contrast_pivot: u16,
    pub monochrome: bool,
    /// Lighten dark, unsaturated content on a dark background (black lines
    /// and text become white), keeping coloured content.
    pub adjust_for_background: bool,
    pub dark_background: bool,
    /// A fade blended into the colours before the contrast (a DGN
    /// model's): the background and the share, 0..=100, of the way each
    /// colour is taken to it.
    pub fade_before_contrast: Option<([u8; 3], u8)>,
}

pub type AdjustKey = (String, String, PageAdjust);

pub fn adjusted_cache() -> &'static Mutex<BudgetedRasterCache<AdjustKey, Arc<Vec<u8>>>> {
    static CACHE: OnceLock<Mutex<BudgetedRasterCache<AdjustKey, Arc<Vec<u8>>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BudgetedRasterCache::new()))
}

pub fn source_bytes(path: &str) -> Option<Arc<Vec<u8>>> {
    if let Some(bytes) = source_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(path)
        .cloned()
    {
        return Some(bytes);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::read(path).ok().map(Arc::new)
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}

/// Per-cache byte budget for the derived rasters (page and adjusted caches
/// each get one). Every zoom band a page is shown at adds a full-page RGBA
/// that would otherwise stay resident for the whole process lifetime; past
/// the budget the least recently used rasters are dropped and re-rasterised
/// on demand. Tunable with `OCS_PDF_RASTER_CACHE_MB`.
pub fn raster_cache_budget_bytes() -> usize {
    pub const DEFAULT_MIB: usize = 64;
    std::env::var("OCS_PDF_RASTER_CACHE_MB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_MIB)
        .saturating_mul(1024 * 1024)
}

impl<K: std::hash::Hash + Eq + Clone, V: Clone> BudgetedRasterCache<K, V> {
    pub fn new() -> Self {
        Self {
            entries: LruCache::new(std::num::NonZeroUsize::new(4096).expect("nonzero cache capacity")),
            bytes: 0,
        }
    }

    pub fn get(&mut self, key: &K) -> Option<V> {
        self.entries.get(key).map(|(value, _)| value.clone())
    }

    pub fn pop(&mut self, key: &K) -> Option<V> {
        let (value, old_bytes) = self.entries.pop(key)?;
        self.bytes -= old_bytes;
        Some(value)
    }

    pub fn insert(&mut self, key: K, value: V, bytes: usize) {
        self.insert_with_budget(key, value, bytes, raster_cache_budget_bytes());
    }

    pub fn insert_with_budget(&mut self, key: K, value: V, bytes: usize, budget: usize) {
        if bytes > budget {
            return;
        }
        if let Some((_, old_bytes)) = self.entries.pop(&key) {
            self.bytes -= old_bytes;
        }
        while self.bytes > budget - bytes {
            let Some((_, (_, old_bytes))) = self.entries.pop_lru() else {
                break;
            };
            self.bytes -= old_bytes;
        }
        if let Some((_, (_, old_bytes))) = self.entries.push(key, (value, bytes)) {
            self.bytes -= old_bytes;
        }
        self.bytes += bytes;
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        let stale: Vec<K> = self
            .entries
            .iter()
            .filter(|(key, _)| !keep(key))
            .map(|(key, _)| key.clone())
            .collect();
        for key in stale {
            if let Some((_, old_bytes)) = self.entries.pop(&key) {
                self.bytes -= old_bytes;
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

/// Bytes registered for exactly this PDF reference (the attach flow keys by
/// the same path the underlay definition stores). The web ARCHIVE/ETRANSMIT
/// packages the underlay into the transmittal; `None` means no PDF was
/// picked for this reference this session.
pub fn registered_source_bytes(path: &str) -> Option<Arc<Vec<u8>>> {
    source_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(path)
        .cloned()
}

/// A PDF text string: UTF-16 with a byte-order mark (big-endian per the
/// standard; some producers write little-endian), UTF-8 with its mark, else
/// PDFDocEncoding read as Latin-1. Trailing NULs some producers append are
/// dropped.
pub fn text_string(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| {
                let pair = [c[0], c[1]];
                if le {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes {
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => bytes.iter().map(|&b| b as char).collect(),
    };
    text.trim_end_matches(char::from(0)).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources_with(sizes: &[(&str, usize)]) -> (HashMap<String, Arc<Vec<u8>>>, VecDeque<String>) {
        let mut order = VecDeque::new();
        let mut sources = HashMap::new();
        for (name, size) in sizes {
            order.push_back((*name).to_string());
            sources.insert((*name).to_string(), Arc::new(vec![0u8; *size]));
        }
        (sources, order)
    }

    #[test]
    fn eviction_drops_oldest_until_under_budget() {
        let (mut sources, mut order) = sources_with(&[("a", 100), ("b", 100), ("c", 100)]);
        evict_oldest_sources(&mut sources, &mut order, 250);
        assert!(!sources.contains_key("a"));
        assert!(sources.contains_key("b") && sources.contains_key("c"));
        assert_eq!(order.front().map(String::as_str), Some("b"));
    }

    #[test]
    fn eviction_keeps_newest_even_when_alone_over_budget() {
        let (mut sources, mut order) = sources_with(&[("a", 100), ("b", 100)]);
        evict_oldest_sources(&mut sources, &mut order, 10);
        assert_eq!(sources.len(), 1);
        assert!(sources.contains_key("b"));
    }

    #[test]
    fn eviction_is_noop_under_budget() {
        let (mut sources, mut order) = sources_with(&[("a", 10), ("b", 10)]);
        evict_oldest_sources(&mut sources, &mut order, 1024);
        assert_eq!(sources.len(), 2);
        assert_eq!(order.len(), 2);
    }
}
