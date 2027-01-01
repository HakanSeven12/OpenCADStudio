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

/// A byte-budgeted registry of registered source files: path -> compressed
/// bytes, oldest-first registration order, and the running byte total -
/// kept together under one lock so the total can never desync from the map.
/// (Previously three separate statics; the total was then maintained by
/// convention and any direct map mutation would have corrupted it.)
pub(crate) struct SourceRegistry {
    map: HashMap<String, Arc<Vec<u8>>>,
    order: VecDeque<String>,
    total: usize,
}

impl SourceRegistry {
    pub(crate) fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            total: 0,
        }
    }

    /// Insert `bytes` under `path` (replacing any previous entry), then evict
    /// oldest registrations until the total fits `budget` - always keeping
    /// at least the newest entry, so a single oversized file still registers.
    pub(crate) fn insert(&mut self, path: &str, bytes: Arc<Vec<u8>>, budget: usize) {
        if !self.map.contains_key(path) {
            self.order.push_back(path.to_string());
        }
        let new_len = bytes.len();
        if let Some(old) = self.map.insert(path.to_string(), bytes) {
            self.total = self.total.saturating_sub(old.len());
        }
        self.total += new_len;
        while self.total > budget && self.map.len() > 1 {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.map.remove(&oldest) {
                self.total = self.total.saturating_sub(evicted.len());
            }
        }
    }

    pub(crate) fn get(&self, path: &str) -> Option<Arc<Vec<u8>>> {
        self.map.get(path).cloned()
    }

    fn remove(&mut self, path: &str) {
        if let Some(old) = self.map.remove(path) {
            self.total = self.total.saturating_sub(old.len());
            self.order.retain(|key| key != path);
        }
    }

    /// Drops the sources derived from the file `path` (its layer overrides).
    fn remove_derived(&mut self, path: &str) {
        let derived: Vec<String> =
            self.map.keys().filter(|key| *key != path && made_from(key, path)).cloned().collect();
        for key in derived {
            self.remove(&key);
        }
    }

    pub(crate) fn contains(&self, path: &str) -> bool {
        self.map.contains_key(path)
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = &String> {
        self.map.keys()
    }

    /// Bytes registered under a key matching `pred`, newest registration
    /// first (the deterministic winner for by-name resolution).
    pub(crate) fn by_name(&self, pred: impl Fn(&str) -> bool) -> Option<Arc<Vec<u8>>> {
        self.order
            .iter()
            .rev()
            .filter(|key| self.map.contains_key(*key))
            .find(|key| pred(key))
            .and_then(|key| self.map.get(key).cloned())
    }
}

fn pdf_registry() -> &'static Mutex<SourceRegistry> {
    static REGISTRY: OnceLock<Mutex<SourceRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(SourceRegistry::new()))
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

/// Insert bytes into the PDF source registry, evicting oldest registrations
/// past the byte budget (see [`source_cache_budget_bytes`]).
pub fn insert_source(path: &str, bytes: Arc<Vec<u8>>) {
    pdf_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(path, bytes, source_cache_budget_bytes());
}

/// Keep bytes selected through a file dialog. Browsers expose no reusable path,
/// while native builds also benefit by avoiding a second disk read.
pub fn register_source(path: &str, bytes: Arc<Vec<u8>>) {
    insert_source(path, bytes);
    pdf_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove_derived(path);
    forget_pages(path);
}

/// Forgets the bytes registered for `path` and the pages made from them: the
/// file itself is read next.
pub fn forget_source(path: &str) {
    {
        let mut registry = pdf_registry()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        registry.remove(path);
        registry.remove_derived(path);
    }
    forget_pages(path);
}

/// Whether the source `key` is `path` or was derived from it.
pub fn made_from(key: &str, path: &str) -> bool {
    key == path || super::pdf_password::file_key(key) == path
}

fn forget_pages(path: &str) {
    page_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|(cached_path, _, _, _)| !made_from(cached_path, path));
    adjusted_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|key| !made_from(&key.0, path));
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
    if let Some(bytes) = pdf_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(path)
    {
        return Some(bytes);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::servers::allowed(path)
            .then(|| std::fs::read(path).ok())
            .flatten()
            .map(Arc::new)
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

/// The most entries that one cache holds, whatever their size.
const CACHE_ENTRIES: std::num::NonZeroUsize = std::num::NonZeroUsize::MIN.saturating_add(4095);

impl<K: std::hash::Hash + Eq + Clone, V: Clone> Default for BudgetedRasterCache<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: std::hash::Hash + Eq + Clone, V: Clone> BudgetedRasterCache<K, V> {
    pub fn new() -> Self {
        Self {
            entries: LruCache::new(CACHE_ENTRIES),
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
    pdf_registry()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(path)
}

/// A PDF text string: UTF-16 with a byte-order mark (big-endian per the
/// standard; some producers write little-endian), UTF-8 with its mark, else
/// PDFDocEncoding read as Latin-1. Trailing NULs some producers append are
/// dropped.
pub fn text_string(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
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

    fn registry_with(sizes: &[(&str, usize)], budget: usize) -> SourceRegistry {
        let mut registry = SourceRegistry::new();
        for (name, size) in sizes {
            registry.insert(name, Arc::new(vec![0u8; *size]), budget);
        }
        registry
    }

    #[test]
    fn eviction_drops_oldest_until_under_budget() {
        let registry = registry_with(&[("a", 100), ("b", 100), ("c", 100)], 250);
        assert!(!registry.map.contains_key("a"));
        assert!(registry.map.contains_key("b") && registry.map.contains_key("c"));
        assert_eq!(registry.order.front().map(String::as_str), Some("b"));
        assert_eq!(registry.total, 200);
    }

    #[test]
    fn eviction_keeps_newest_even_when_alone_over_budget() {
        let registry = registry_with(&[("a", 100), ("b", 100)], 10);
        assert_eq!(registry.map.len(), 1);
        assert!(registry.map.contains_key("b"));
        assert_eq!(registry.total, 100);
    }

    #[test]
    fn eviction_is_noop_under_budget() {
        let registry = registry_with(&[("a", 10), ("b", 10)], 1024);
        assert_eq!(registry.map.len(), 2);
        assert_eq!(registry.order.len(), 2);
        assert_eq!(registry.total, 20);
    }

    #[test]
    fn replacing_an_entry_adjusts_the_total_by_the_delta() {
        let mut registry = SourceRegistry::new();
        registry.insert("a", Arc::new(vec![0u8; 100]), usize::MAX);
        registry.insert("a", Arc::new(vec![0u8; 30]), usize::MAX);
        assert_eq!(registry.total, 30);
        assert_eq!(registry.order.len(), 1);
    }
}
