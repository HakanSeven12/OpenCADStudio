// Compiled AutoCAD shape-file (.SHX) reader + shape tessellator.
//
// Parses the classic `AutoCAD-86 shapes 1.0/1.1` container (the format SHAPE
// entities and complex-linetype shapes reference) and interprets a shape's
// bytecode into unit-space polylines. Fonts (`AutoCAD-86 unifont` etc.) are
// out of scope here — text keeps going through the LFF/TTF substitutes.
//
// Bytecode reference (each item, pen starts DOWN at the origin):
//   0            end of shape
//   1 / 2        pen down / pen up
//   3 n / 4 n    divide / multiply the vector scale by n
//   5 / 6        push / pop the current position (4-deep stack)
//   7 n          draw subshape n
//   8 dx dy      signed byte displacement
//   9 …          repeated signed (dx,dy) pairs until (0,0)
//   0xA r f      octant arc: radius, flags (sign|start-octant|octant-count)
//   0xB s e hr r f  fractional arc
//   0xC dx dy b  bulge segment; 0xD … repeated until (0,0)
//   0xE          vertical-text-only flag: skip the NEXT item horizontally
//   else         vector: high nibble = length, low nibble = one of 16
//                predefined directions
//
// Results are cached per (file, shape-number); parse tables per file.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// One shape's tessellation in unit space: polylines of XY points.
pub type ShapePolylines = Arc<Vec<Vec<[f64; 2]>>>;

/// A shape as drawn: its polylines, the points it is measured by (see
/// [`mark_arc`]) and the pen's final X.
type Shape = (ShapePolylines, Arc<Vec<[f64; 2]>>, f64);

/// The 16 SHX vector directions. Diagonal-ish entries deliberately use the
/// classic half-steps (not normalized) — lengths scale per direction exactly
/// as AutoCAD draws them.
const DIRS: [[f64; 2]; 16] = [
    [1.0, 0.0],
    [1.0, 0.5],
    [1.0, 1.0],
    [0.5, 1.0],
    [0.0, 1.0],
    [-0.5, 1.0],
    [-1.0, 1.0],
    [-1.0, 0.5],
    [-1.0, 0.0],
    [-1.0, -0.5],
    [-1.0, -1.0],
    [-0.5, -1.0],
    [0.0, -1.0],
    [0.5, -1.0],
    [1.0, -1.0],
    [1.0, -0.5],
];

/// Which `AutoCAD-86` container a file is; decides how glyphs are keyed and
/// how a `7` (subshape) opcode is encoded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShxKind {
    /// `shapes 1.0/1.1`: keyed by 8-bit code (or shape number).
    Shapes,
    /// `unifont 1.0`: keyed by Unicode or by the encoding in its header.
    Unifont,
    /// `bigfont 1.0`: keyed by a double-byte legacy code (Big5, GBK, …).
    Bigfont,
}

pub struct ShxFile {
    kind: ShxKind,
    /// The unifont header's encoding: 0 = Unicode, 1 = packed multibyte,
    /// 2 = shape-file encoding. Classic shapes files have no such byte.
    encoding: Option<u8>,
    /// shape number → (name, spec bytes)
    shapes: HashMap<u16, (String, Vec<u8>)>,
    /// The code page of a big font's codes, empty in any other font.
    big_page: &'static str,
}

/// Two-generation cache: (current, previous). When the current generation
/// fills, it rotates into previous (dropping the older one) instead of
/// clearing outright, so a working set cycling just over the cap still hits
/// in the previous generation (measured: clear-at-cap scored 0 hits and
/// ~3x slower on a cap+1 cyclic working set). Retained entries are at most
/// twice the per-generation cap; a miss re-reads/reparses deterministically.
type TwoGenCache<K, V> = (HashMap<K, V>, HashMap<K, V>);

fn two_gen<K, V>() -> TwoGenCache<K, V> {
    (HashMap::new(), HashMap::new())
}

fn file_cache() -> &'static Mutex<TwoGenCache<String, Option<Arc<ShxFile>>>> {
    static C: OnceLock<Mutex<TwoGenCache<String, Option<Arc<ShxFile>>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(two_gen()))
}

fn shape_cache() -> &'static Mutex<TwoGenCache<(String, u16), Option<Shape>>> {
    static C: OnceLock<Mutex<TwoGenCache<(String, u16), Option<Shape>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(two_gen()))
}

/// Per-generation entry caps for the SHX caches above. The file cache cap
/// is 32 per generation so the two-generation retained bound (64 parsed
/// fonts) matches the single-generation bound this replaced.
const SHX_FILE_CACHE_MAX: usize = 32;
const SHX_CACHE_MAX: usize = 8192;

fn bounded_get<'a, K, Q, V>(cache: &'a TwoGenCache<K, V>, key: &Q) -> Option<&'a V>
where
    K: Eq + std::hash::Hash + std::borrow::Borrow<Q>,
    Q: Eq + std::hash::Hash + ?Sized,
{
    cache.0.get(key).or_else(|| cache.1.get(key))
}

/// Insert into the current generation, rotating it into previous when it
/// fills with a genuinely new key. Returns the evicted previous generation
/// (empty when no rotation happened) so the caller can drop it **after**
/// releasing the cache lock - freeing up to a generation of entries must
/// not happen under the global cache mutex.
fn insert_bounded<K: Eq + std::hash::Hash, V>(
    cache: &mut TwoGenCache<K, V>,
    key: K,
    value: V,
    max_entries: usize,
) -> HashMap<K, V> {
    let mut evicted = HashMap::new();
    if !cache.0.contains_key(&key)
        && !cache.1.contains_key(&key)
        && cache.0.len() >= max_entries
    {
        evicted = std::mem::replace(&mut cache.1, std::mem::take(&mut cache.0));
    }
    cache.0.insert(key, value);
    evicted
}

/// Borrowed `(path, code)` lookup key for the shape/glyph caches below, so a
/// hit does not allocate the path `String` (per-glyph tessellation calls
/// these on every character).
trait ShxLookup {
    fn as_pair(&self) -> (&str, u16);
}

impl ShxLookup for (String, u16) {
    fn as_pair(&self) -> (&str, u16) {
        (self.0.as_str(), self.1)
    }
}

impl ShxLookup for (&str, u16) {
    fn as_pair(&self) -> (&str, u16) {
        *self
    }
}

impl<'a> std::borrow::Borrow<dyn ShxLookup + 'a> for (String, u16) {
    fn borrow(&self) -> &(dyn ShxLookup + 'a) {
        self
    }
}

impl PartialEq for dyn ShxLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_pair() == other.as_pair()
    }
}

impl Eq for dyn ShxLookup + '_ {}

impl std::hash::Hash for dyn ShxLookup + '_ {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_pair().hash(state);
    }
}

/// Whether `path` is a file on disk. A file that was already read is known
/// without asking: every text resolves its font's face, and the question
/// costs far more than drawing the text, on every thread at once.
pub fn file_on_disk(path: &str) -> bool {
    if file_cache()
        .lock()
        .is_ok_and(|files| bounded_get(&files, path).is_some_and(Option::is_some))
    {
        return true;
    }
    // A missing font is asked about by every text that names it, hundreds of
    // thousands of times in a large drawing (#2761); the answer is kept for a
    // moment, so a font copied in by hand is still found on a later redraw.
    #[cfg(not(target_arch = "wasm32"))]
    if missing_files()
        .lock()
        .is_ok_and(|missing| missing.get(path).is_some_and(|at| at.elapsed() < MISSING_MEMORY))
    {
        return false;
    }
    #[cfg(test)]
    DISK_CHECKS.with(|count| count.set(count.get() + 1));
    let found = crate::servers::allowed(path) && std::path::Path::new(path).is_file();
    #[cfg(not(target_arch = "wasm32"))]
    if !found {
        if let Ok(mut missing) = missing_files().lock() {
            missing.insert(path.to_string(), std::time::Instant::now());
        }
    }
    found
}

/// How long a font file found missing is not asked about again.
#[cfg(not(target_arch = "wasm32"))]
const MISSING_MEMORY: std::time::Duration = std::time::Duration::from_secs(2);

/// Forgets the missing font files: the font folders changed or a font was
/// downloaded.
#[cfg(not(target_arch = "wasm32"))]
pub fn forget_missing_files() {
    if let Ok(mut missing) = missing_files().lock() {
        missing.clear();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn missing_files() -> &'static Mutex<HashMap<String, std::time::Instant>> {
    static M: OnceLock<Mutex<HashMap<String, std::time::Instant>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(test)]
thread_local! {
    /// How many times this thread has asked the disk for a font file.
    pub static DISK_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// How many times this thread has read a font file.
    pub static FILE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn load_file(path: &str) -> Option<Arc<ShxFile>> {
    // Before the cache: the answer changes when the user allows the server.
    if !crate::servers::allowed(path) {
        return None;
    }
    if let Ok(c) = file_cache().lock() {
        if let Some(hit) = bounded_get(&c, path) {
            return hit.clone();
        }
    }
    let parsed = parse_file(path).map(Arc::new);
    let evicted = file_cache().lock().ok().map(|mut c| {
        insert_bounded(&mut c, path.to_string(), parsed.clone(), SHX_FILE_CACHE_MAX)
    });
    drop(evicted);
    parsed
}

fn parse_file(path: &str) -> Option<ShxFile> {
    #[cfg(any(test, feature = "test-hooks"))]
    FILE_READS.with(|count| count.set(count.get() + 1));
    let bytes = std::fs::read(path).ok()?;
    // Header line: `AutoCAD-86 <kind> 1.x` + CR LF SUB.
    let head_end = bytes.iter().position(|&b| b == 0x1A)?;
    let header = String::from_utf8_lossy(&bytes[..head_end]);
    let kind = if header.contains("shapes") {
        ShxKind::Shapes
    } else if header.contains("unifont") {
        ShxKind::Unifont
    } else if header.contains("bigfont") {
        ShxKind::Bigfont
    } else {
        return None;
    };
    let mut p = head_end + 1;
    let rd_u16 = |p: &mut usize| -> Option<u16> {
        let v = u16::from_le_bytes([*bytes.get(*p)?, *bytes.get(*p + 1)?]);
        *p += 2;
        Some(v)
    };
    let rd_u32 = |p: &mut usize| -> Option<u32> {
        let v = u32::from_le_bytes([
            *bytes.get(*p)?,
            *bytes.get(*p + 1)?,
            *bytes.get(*p + 2)?,
            *bytes.get(*p + 3)?,
        ]);
        *p += 4;
        Some(v)
    };
    // Glyph data = leading NUL-terminated ASCII name, spec follows.
    let split_named = |blob: &[u8]| -> (String, Vec<u8>) {
        let name_end = blob.iter().position(|&b| b == 0).unwrap_or(0);
        let name = String::from_utf8_lossy(&blob[..name_end]).into_owned();
        let spec = blob.get(name_end + 1..).unwrap_or(&[]).to_vec();
        (name, spec)
    };
    let mut shapes = HashMap::new();
    let mut encoding = None;
    match kind {
        ShxKind::Shapes => {
            let _first = rd_u16(&mut p)?;
            let _last = rd_u16(&mut p)?;
            let count = rd_u16(&mut p)? as usize;
            let mut dir: Vec<(u16, usize)> = Vec::with_capacity(count);
            for _ in 0..count {
                let num = rd_u16(&mut p)?;
                let len = rd_u16(&mut p)? as usize;
                dir.push((num, len));
            }
            for (num, len) in dir {
                let end = p.checked_add(len)?.min(bytes.len());
                let blob = &bytes[p..end];
                p = end;
                shapes.insert(num, split_named(blob));
            }
        }
        ShxKind::Unifont => {
            // u32 glyph count (including the font header), then the header
            // entry (u16 length + name NUL above below modes encoding
            // embedded 0), then `count - 1` × (u16 code, u16 length, data).
            let count = rd_u32(&mut p)? as usize;
            let head_len = rd_u16(&mut p)? as usize;
            let end = p.checked_add(head_len)?.min(bytes.len());
            shapes.insert(0, split_named(&bytes[p..end]));
            encoding = shapes.get(&0).and_then(|(_, spec)| spec.get(3)).copied();
            p = end;
            for _ in 1..count {
                let Some(code) = rd_u16(&mut p) else { break };
                let Some(len) = rd_u16(&mut p) else { break };
                let end = p.checked_add(len as usize)?.min(bytes.len());
                shapes.insert(code, split_named(&bytes[p..end]));
                p = end;
            }
        }
        ShxKind::Bigfont => {
            // u16 bytes per table entry (8), u16 table entries, u16 range
            // count, ranges × (u16 lo, u16 hi) of lead bytes, then the entry
            // table — a sparse hash table of (u16 code, u16 length, u32 file
            // offset); empty slots are all zero. Shape 0 (name NUL above
            // below modes) is the font header.
            let entry_size = rd_u16(&mut p)? as usize;
            let entries = rd_u16(&mut p)? as usize;
            let ranges = rd_u16(&mut p)? as usize;
            p = p.checked_add(ranges * 4)?;
            if entry_size < 8 {
                return None;
            }
            for i in 0..entries {
                let mut q = p.checked_add(i * entry_size)?;
                let Some(code) = rd_u16(&mut q) else { break };
                let Some(len) = rd_u16(&mut q) else { break };
                let Some(off) = rd_u32(&mut q) else { break };
                if off == 0 && len == 0 {
                    continue;
                }
                let start = off as usize;
                let end = start.saturating_add(len as usize).min(bytes.len());
                if start >= end {
                    continue;
                }
                shapes.insert(code, split_named(&bytes[start..end]));
            }
        }
    }
    let big_page = match kind {
        ShxKind::Bigfont => bigfont_code_page(path, &shapes),
        _ => "",
    };
    Some(ShxFile {
        kind,
        encoding,
        shapes,
        big_page,
    })
}

/// True when the file is an Asian big font (`AutoCAD-86 bigfont 1.0`).
pub fn is_bigfont(path: &str) -> bool {
    load_file(path).is_some_and(|f| f.kind == ShxKind::Bigfont)
}

/// The code page of a big font's double-byte codes. Japanese and Korean fonts
/// are known by name. A Chinese font is GB (`ansi_936`) when its name says so
/// or when every code's trail byte is 0xA1 or above, as in GB2312 fonts such
/// as `fsdb.shx`; Big5 (`ansi_950`) has trail bytes from 0x40 (`chineset.shx`).
/// One page only: a code from another page would land on some other glyph.
fn bigfont_code_page(path: &str, shapes: &HashMap<u16, (String, Vec<u8>)>) -> &'static str {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    if name.starts_with("wh") || name.contains("kor") || name.contains("han") {
        "ansi_949"
    } else if name.contains("bigfont") || name.contains("extfont") || name.contains("jp") {
        "ansi_932"
    } else if name.contains("gb")
        || name.contains("hz")
        || !shapes
            .keys()
            .any(|&code| code > 0xFF && code & 0xFF < 0xA1)
    {
        "ansi_936"
    } else {
        "ansi_950"
    }
}

/// The typeface of the country the big font `path` is from (measured for Japan
/// and mainland China).
pub fn country_typeface(path: &str) -> Option<&'static str> {
    match load_file(path)?.big_page {
        "ansi_932" => Some("MS PGothic"),
        "ansi_936" => Some("SimSun"),
        _ => None,
    }
}

/// Look up `ch` in a big font: encode it to the font's double-byte code and
/// fetch that shape, normalised like [`font_glyph`]. `None` when the file is
/// not a big font or has no glyph for the character.
pub fn bigfont_glyph(path: &str, ch: char) -> Option<Arc<crate::text::lff::Glyph>> {
    let file = load_file(path)?;
    if file.kind != ShxKind::Bigfont {
        return None;
    }
    let enc = document::io::dxf::code_page::encoding_from_code_page(file.big_page)?;
    let mut buf = [0u8; 4];
    let (bytes, _, unmappable) = enc.encode(ch.encode_utf8(&mut buf));
    let code = match *bytes {
        _ if unmappable => return None,
        [lead, trail] => u16::from_be_bytes([lead, trail]),
        // The half-width kana of a Japanese font take one byte.
        [byte] if byte >= 0x80 => u16::from(byte),
        _ => return None,
    };
    if file.shapes.contains_key(&code) {
        return font_glyph(path, code);
    }
    None
}

/// Look up Unicode `ch` in an SHX text font. Unicode unifonts use their code
/// point directly; classic shapes fonts and unifonts with shape-file encoding
/// use the drawing's legacy code page. The raw numeric [`font_glyph`] lookup
/// stays separate for shape entities, linetypes and already-encoded big fonts.
///
/// The `%%d`, `%%p` and `%%c` signs come from shapes 127, 128 and 129, where
/// the text fonts keep them (#3928): in a classic font always, whatever letter
/// it has at the sign's own code, in a unifont when it lacks that code.
pub fn font_char_glyph(
    path: &str,
    ch: char,
    code_page: &str,
) -> Option<Arc<crate::text::lff::Glyph>> {
    let special = || {
        let special = match ch {
            '°' => 127,
            '±' => 128,
            '∅' => 129,
            _ => return None,
        };
        let file = load_file(path)?;
        if file.kind == ShxKind::Bigfont || !file.shapes.contains_key(&special) {
            return None;
        }
        Some((font_glyph(path, special)?, file.kind))
    };
    let sign = special();
    if let Some((glyph, ShxKind::Shapes)) = &sign {
        return Some(glyph.clone());
    }
    char_glyph(path, ch, code_page).or(sign.map(|(glyph, _)| glyph))
}

/// The glyph position a character the drawing's code page has no place for
/// stands for by its own number. AutoLISP programs for Persian SHX fonts put
/// letter forms into a text by position, with `(chr 148)`: U+0080 to U+009F
/// mean nothing else, and in an Arabic drawing neither do the accented Latin
/// letters its code page leaves out (#5661).
fn stored_byte(ch: char, code_page: &str) -> Option<u16> {
    let n = u16::try_from(u32::from(ch)).ok()?;
    let page = code_page.to_ascii_uppercase();
    ((0x80..0xA0).contains(&n) || (0xA0..=0xFF).contains(&n) && page.ends_with("1256")).then_some(n)
}

fn char_glyph(
    path: &str,
    ch: char,
    code_page: &str,
) -> Option<Arc<crate::text::lff::Glyph>> {
    let file = load_file(path)?;
    if file.kind == ShxKind::Bigfont {
        return bigfont_glyph(path, ch);
    }
    // ASCII has the same code in every supported legacy page, including when
    // the drawing itself uses UTF-8. Packed multibyte fonts keep this path too.
    if ch.is_ascii() {
        return font_glyph(path, ch as u16);
    }
    if file.kind == ShxKind::Unifont {
        match file.encoding {
            Some(0) => return font_glyph(path, u16::try_from(ch as u32).ok()?),
            // Packed multibyte 1 is not a single-byte shape-file encoding.
            Some(2) => {}
            _ => return None,
        }
    }
    let enc = document::io::dxf::code_page::encoding_from_code_page(code_page)?;
    let mut buf = [0u8; 4];
    let (bytes, _, unmappable) = enc.encode(ch.encode_utf8(&mut buf));
    if unmappable || bytes.len() != 1 {
        return font_glyph(path, stored_byte(ch, code_page)?);
    }
    font_glyph(path, u16::from(bytes[0]))
}

/// Tessellate the shape named `name` (case-insensitive) from the SHX at
/// `path` — the `.lin` catalog references linetype shapes by name.
pub fn shape_polylines_by_name(path: &str, name: &str) -> Option<ShapePolylines> {
    shape_polylines(path, shape_number(path, name)?)
}

/// The number of the shape named `name` (case-insensitive) in the SHX at
/// `path`.
pub fn shape_number(path: &str, name: &str) -> Option<u16> {
    load_file(path)?
        .shapes
        .iter()
        .find(|(_, (n, _))| n.eq_ignore_ascii_case(name))
        .map(|(&num, _)| num)
}

/// The name of shape `number` in the SHX at `path`, when it has one.
pub fn shape_name(path: &str, number: u16) -> Option<String> {
    load_file(path)?
        .shapes
        .get(&number)
        .map(|(name, _)| name.clone())
        .filter(|name| !name.is_empty())
}

/// Tessellate `shape_number` from the SHX at `path` into unit-space
/// polylines. `None` when the file/shape is missing or not a shapes file.
pub fn shape_polylines(path: &str, shape_number: u16) -> Option<ShapePolylines> {
    shape(path, shape_number).map(|(p, ..)| p)
}

/// Like [`shape_polylines`], plus the points the shape is measured by and the
/// pen's final X — a font glyph's advance.
fn shape(path: &str, shape_number: u16) -> Option<Shape> {
    let lookup: &dyn ShxLookup = &(path, shape_number);
    if let Ok(c) = shape_cache().lock() {
        if let Some(hit) = bounded_get(&c, lookup) {
            return hit.clone();
        }
    }
    let built = build_shape(path, shape_number);
    let evicted = shape_cache().lock().ok().map(|mut c| {
        insert_bounded(&mut c, (path.to_string(), shape_number), built.clone(), SHX_CACHE_MAX)
    });
    drop(evicted);
    built
}

fn build_shape(path: &str, shape_number: u16) -> Option<Shape> {
    let file = load_file(path)?;
    // A shape the file has may be blank: it draws nothing, not a stand-in.
    if !file.shapes.contains_key(&shape_number) {
        return None;
    }
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut cur: Vec<[f64; 2]> = vec![[0.0, 0.0]];
    let mut st = InterpState::new();
    interpret(&file, shape_number, &mut st, &mut cur, &mut out, 0);
    if cur.len() > 1 {
        out.push(cur);
    }
    Some((Arc::new(out), Arc::new(st.extent), st.x))
}

// ── SHX text fonts ────────────────────────────────────────────────────────────
//
// A classic SHX *font* is the same container with glyphs keyed by character
// code and shape #0 holding the font header: `above, below, modes, 0` (the
// cap height above the baseline and the descender depth).

/// Font metrics: (above, below). `None` when the file has no shape #0 header.
pub fn font_metrics(path: &str) -> Option<(f64, f64)> {
    let file = load_file(path)?;
    let (_, spec) = file.shapes.get(&0)?;
    let above = *spec.first()? as f64;
    let below = *spec.get(1)? as f64;
    if above <= 0.0 {
        // Autodesk's Simplified Chinese big font (`gbcbig.shx`) stores its
        // shape #0 metrics with a leading zero byte (`[0, 64, 2, 0]`) while
        // every glyph scales itself via subshapes 0x8E / 0x8F (`* 9 / 102`)
        // into an 8-unit cap-height space (advance 66 * 9 / 102 ≈ 5.82, max
        // ink ≈ 7.5). AutoCAD scales such big fonts by `height / 8.0` with
        // zero header descent rather than rejecting them or dividing by 64.
        if file.kind == ShxKind::Bigfont && below > 0.0 && spec.len() >= 4 {
            return Some((8.0, 0.0));
        }
        return None;
    }
    Some((above, below))
}

fn glyph_cache() -> &'static Mutex<TwoGenCache<(String, u16), Option<Arc<crate::text::lff::Glyph>>>> {
    static C: OnceLock<Mutex<TwoGenCache<(String, u16), Option<Arc<crate::text::lff::Glyph>>>>> =
        OnceLock::new();
    C.get_or_init(|| Mutex::new(two_gen()))
}

/// Look up character `code` as a font glyph, normalised so the font's
/// `above` (cap height) maps to 9 units — the scale every stroke-font
/// consumer in the text pipeline expects.
pub fn font_glyph(path: &str, code: u16) -> Option<Arc<crate::text::lff::Glyph>> {
    let lookup: &dyn ShxLookup = &(path, code);
    if let Ok(c) = glyph_cache().lock() {
        if let Some(hit) = bounded_get(&c, lookup) {
            return hit.clone();
        }
    }
    let built = (|| {
        let (above, _) = font_metrics(path)?;
        let (polys, extent, advance) = shape(path, code)?;
        let k = 9.0 / above;
        let strokes: Vec<Vec<[f32; 2]>> = polys
            .iter()
            .filter(|p| p.len() > 1)
            .map(|p| {
                p.iter()
                    .map(|&[x, y]| [(x * k) as f32, (y * k) as f32])
                    .collect()
            })
            .collect();
        Some(Arc::new(crate::text::lff::Glyph {
            strokes,
            advance: (advance * k) as f32,
            fill_tris: Vec::new(),
            extent: extent
                .iter()
                .map(|&[x, y]| [(x * k) as f32, (y * k) as f32])
                .collect(),
        }))
    })();
    let evicted = glyph_cache().lock().ok().map(|mut c| {
        insert_bounded(&mut c, (path.to_string(), code), built.clone(), SHX_CACHE_MAX)
    });
    drop(evicted);
    built
}

struct InterpState {
    x: f64,
    y: f64,
    scale: f64,
    pen_down: bool,
    stack: Vec<(f64, f64)>,
    /// Where the last vector or arc left the pen. A pop takes the pen back
    /// without a move, so the next pen-down still counts this point.
    moved: [f64; 2],
    /// The points the shape is measured by: every point the pen stands on
    /// while it is down, and the corners [`mark_arc`] adds.
    extent: Vec<[f64; 2]>,
}

impl InterpState {
    fn new() -> Self {
        InterpState {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            pen_down: true,
            stack: Vec::new(),
            moved: [0.0, 0.0],
            extent: Vec::new(),
        }
    }
}

/// Count `point` in the shape's extent.
fn mark(st: &mut InterpState, point: [f64; 2]) {
    if st.extent.last() != Some(&point) {
        st.extent.push(point);
    }
}

/// Count an arc in the shape's extent. The reference places and breaks a line
/// of text by the box around an arc's chord, as deep as the arc, not by the
/// arc itself: a quarter circle reaches 0.207 of its radius past its ink.
/// Past half a turn it is the square around the circle.
fn mark_arc(st: &mut InterpState, [cx, cy]: [f64; 2], r: f64, start: f64, sweep: f64) {
    if sweep.abs() > std::f64::consts::PI + 1e-6 {
        for (dx, dy) in [(-r, -r), (-r, r), (r, -r), (r, r)] {
            st.extent.push([cx + dx, cy + dy]);
        }
        return;
    }
    let at = |a: f64| [cx + r * a.cos(), cy + r * a.sin()];
    let (p, q, top) = (at(start), at(start + sweep), at(start + sweep / 2.0));
    let depth = [top[0] - (p[0] + q[0]) / 2.0, top[1] - (p[1] + q[1]) / 2.0];
    for end in [p, q] {
        st.extent.push(end);
        st.extent.push([end[0] + depth[0], end[1] + depth[1]]);
    }
}

/// Append a straight segment / move in interpreter space.
fn advance(
    st: &mut InterpState,
    cur: &mut Vec<[f64; 2]>,
    out: &mut Vec<Vec<[f64; 2]>>,
    dx: f64,
    dy: f64,
) {
    if st.pen_down {
        mark(st, [st.x, st.y]);
    }
    st.x += dx * st.scale;
    st.y += dy * st.scale;
    st.moved = [st.x, st.y];
    if st.pen_down {
        mark(st, [st.x, st.y]);
        cur.push([st.x, st.y]);
    } else {
        if cur.len() > 1 {
            out.push(std::mem::take(cur));
        }
        cur.clear();
        cur.push([st.x, st.y]);
    }
}

/// Arc from the current point: `start`/`sweep` in radians over `r` (already
/// scale-applied). Sampled into short segments. An arc draws with the pen up
/// too (GENISO's `γ` is made of such arcs); only straight moves obey it.
fn emit_arc(
    st: &mut InterpState,
    cur: &mut Vec<[f64; 2]>,
    r: f64,
    start: f64,
    sweep: f64,
) {
    if r <= 0.0 || sweep == 0.0 {
        return;
    }
    let cx = st.x - r * start.cos();
    let cy = st.y - r * start.sin();
    // Half a turn through the circle's left end counts as more than half.
    let left_half = sweep.abs() > std::f64::consts::PI - 1e-6
        && (start + sweep / 2.0).cos() < -1e-6;
    let counted = if left_half { std::f64::consts::TAU } else { sweep };
    mark_arc(st, [cx, cy], r, start, counted);
    let steps = ((sweep.abs() / std::f64::consts::TAU * 32.0).ceil() as usize).max(2);
    for i in 1..=steps {
        let a = start + sweep * i as f64 / steps as f64;
        st.x = cx + r * a.cos();
        st.y = cy + r * a.sin();
        cur.push([st.x, st.y]);
    }
    st.moved = [st.x, st.y];
}

/// Bulge segment (like LWPOLYLINE bulge, in ±127 units), drawn with the pen
/// up too unless it is flat (see [`emit_arc`]).
fn emit_bulge(
    st: &mut InterpState,
    cur: &mut Vec<[f64; 2]>,
    out: &mut Vec<Vec<[f64; 2]>>,
    dx: f64,
    dy: f64,
    bulge: f64,
) {
    let (sx, sy) = (st.x, st.y);
    let (ex, ey) = (sx + dx * st.scale, sy + dy * st.scale);
    let b = bulge / 127.0;
    if b.abs() < 1e-6 {
        advance(st, cur, out, dx, dy);
        return;
    }
    // Bulge = tan(theta/4); sample the arc through the chord.
    let theta = 4.0 * b.atan();
    let chord = ((ex - sx).powi(2) + (ey - sy).powi(2)).sqrt();
    if chord < 1e-12 {
        return;
    }
    let r = chord / (2.0 * (theta / 2.0).sin().abs());
    let mid_x = (sx + ex) * 0.5;
    let mid_y = (sy + ey) * 0.5;
    let d = (r * r - chord * chord / 4.0).max(0.0).sqrt() * if theta > 0.0 { 1.0 } else { -1.0 };
    let (nx, ny) = (-(ey - sy) / chord, (ex - sx) / chord);
    let (cx, cy) = (mid_x + nx * d, mid_y + ny * d);
    let a0 = (sy - cy).atan2(sx - cx);
    mark_arc(st, [cx, cy], r, a0, theta);
    let steps = ((theta.abs() / std::f64::consts::TAU * 32.0).ceil() as usize).max(2);
    for i in 1..=steps {
        let a = a0 + theta * i as f64 / steps as f64;
        let px = cx + r * a.cos();
        let py = cy + r * a.sin();
        cur.push([px, py]);
        st.x = px;
        st.y = py;
    }
    st.x = ex;
    st.y = ey;
    st.moved = [ex, ey];
    if let Some(last) = cur.last_mut() {
        *last = [ex, ey];
    }
}

/// Draw an extended big font's primitive scaled into the `width` × `height`
/// box at `(x, y)` from the pen, all in font units. The primitive is designed
/// on the font's own character, whose height and width its header gives:
/// `height, 0, modes, width, 0`. The pen stays where it was, so the next
/// primitive's origin is measured from the same point.
fn draw_primitive(
    file: &ShxFile,
    prim: u16,
    [bx, by, w, h]: [f64; 4],
    st: &mut InterpState,
    cur: &mut Vec<[f64; 2]>,
    out: &mut Vec<Vec<[f64; 2]>>,
    depth: usize,
) {
    let header = file.shapes.get(&0).map_or(&[][..], |(_, spec)| spec.as_slice());
    let unit = |i: usize| header.get(i).copied().filter(|&v| v > 0).map(f64::from);
    let Some(height) = unit(0) else {
        return;
    };
    let width = unit(3).unwrap_or(height);
    let mut sub_st = InterpState::new();
    let mut sub_cur = vec![[0.0, 0.0]];
    let mut sub_out = Vec::new();
    interpret(file, prim, &mut sub_st, &mut sub_cur, &mut sub_out, depth + 1);
    if sub_cur.len() > 1 {
        sub_out.push(sub_cur);
    }
    let (ox, oy) = (st.x + bx * st.scale, st.y + by * st.scale);
    let (sx, sy) = (st.scale * w / width, st.scale * h / height);
    if cur.len() > 1 {
        out.push(std::mem::take(cur));
    }
    cur.clear();
    cur.push([st.x, st.y]);
    let place = |[x, y]: [f64; 2]| [ox + x * sx, oy + y * sy];
    out.extend(
        sub_out
            .into_iter()
            .map(|p| p.into_iter().map(place).collect::<Vec<_>>()),
    );
    st.extent.extend(sub_st.extent.into_iter().map(place));
}

fn interpret(
    file: &ShxFile,
    shape_number: u16,
    st: &mut InterpState,
    cur: &mut Vec<[f64; 2]>,
    out: &mut Vec<Vec<[f64; 2]>>,
    depth: usize,
) {
    if depth > 4 {
        return;
    }
    let Some((_, spec)) = file.shapes.get(&shape_number) else {
        return;
    };
    // Every shape starts with the pen down, a subshape too, and leaves it to
    // the caller as it ends (the slash of AMGDT's `⌀` is such a subshape).
    st.pen_down = true;
    let b = spec.as_slice();
    let mut i = 0usize;
    let mut skip_next = false;
    while i < b.len() {
        let code = b[i];
        i += 1;
        // 0xE: the next item applies to vertical text only — decode it to
        // know its length, but discard its effect.
        let skipping = skip_next;
        skip_next = false;
        match code {
            0 => return,
            1 => {
                if !skipping {
                    st.pen_down = true;
                    mark(st, st.moved);
                }
            }
            2 => {
                if !skipping {
                    st.pen_down = false;
                }
            }
            3 | 4 => {
                let n = *b.get(i).unwrap_or(&1) as f64;
                i += 1;
                if !skipping && n > 0.0 {
                    if code == 3 {
                        st.scale /= n;
                    } else {
                        st.scale *= n;
                    }
                }
            }
            5 => {
                if !skipping && st.stack.len() < 4 {
                    st.stack.push((st.x, st.y));
                }
            }
            6 => {
                if !skipping {
                    if let Some((px, py)) = st.stack.pop() {
                        st.x = px;
                        st.y = py;
                        if cur.len() > 1 {
                            out.push(std::mem::take(cur));
                        }
                        cur.clear();
                        cur.push([px, py]);
                    }
                }
            }
            7 => {
                let two_bytes = |i: usize| {
                    ((*b.get(i).unwrap_or(&0) as u16) << 8) | *b.get(i + 1).unwrap_or(&0) as u16
                };
                // A unifont names its subshape by a two-byte code point
                // (`7, hi, lo`); read as one byte, the low byte ran on as an
                // opcode and the glyph came out mangled (ISOCP's `9`, #1556).
                // A big font's `7, 0` is the extended form: a two-byte
                // primitive, then its origin, width and height (one byte
                // each). A shape file names its subshape in one byte.
                let sub = if file.kind == ShxKind::Unifont {
                    i += 2;
                    two_bytes(i - 2)
                } else {
                    let sub = *b.get(i).unwrap_or(&0) as u16;
                    i += 1;
                    if file.kind == ShxKind::Bigfont && sub == 0 {
                        let prim = two_bytes(i);
                        let byte = |k: usize| *b.get(i + k).unwrap_or(&0) as f64;
                        let (bx, by, w, h) = (byte(2), byte(3), byte(4), byte(5));
                        i += 6;
                        if !skipping && prim != 0 && prim != shape_number {
                            draw_primitive(file, prim, [bx, by, w, h], st, cur, out, depth);
                        }
                        continue;
                    }
                    sub
                };
                if !skipping && sub != 0 && sub != shape_number {
                    interpret(file, sub, st, cur, out, depth + 1);
                }
            }
            8 => {
                let dx = *b.get(i).unwrap_or(&0) as i8 as f64;
                let dy = *b.get(i + 1).unwrap_or(&0) as i8 as f64;
                i += 2;
                if !skipping {
                    advance(st, cur, out, dx, dy);
                }
            }
            9 => loop {
                let dx = *b.get(i).unwrap_or(&0) as i8 as f64;
                let dy = *b.get(i + 1).unwrap_or(&0) as i8 as f64;
                i += 2;
                if dx == 0.0 && dy == 0.0 {
                    break;
                }
                if !skipping {
                    advance(st, cur, out, dx, dy);
                }
            },
            0xA => {
                let r = *b.get(i).unwrap_or(&0) as f64;
                let f = *b.get(i + 1).unwrap_or(&0);
                i += 2;
                if !skipping {
                    let cw = f & 0x80 != 0;
                    let start_oct = ((f >> 4) & 7) as f64;
                    let mut n_oct = (f & 7) as f64;
                    if n_oct == 0.0 {
                        n_oct = 8.0;
                    }
                    let start = start_oct * std::f64::consts::FRAC_PI_4;
                    let sweep = n_oct * std::f64::consts::FRAC_PI_4 * if cw { -1.0 } else { 1.0 };
                    let counted = st.extent.len();
                    emit_arc(st, cur, r * st.scale, start, sweep);
                    // Outside a unifont a full circle counts only where the
                    // pen draws it from.
                    if f & 7 == 0 && file.kind != ShxKind::Unifont {
                        st.extent.truncate(counted);
                        if st.pen_down {
                            mark(st, [st.x, st.y]);
                        }
                    }
                }
            }
            0xB => {
                let so = *b.get(i).unwrap_or(&0) as f64;
                let eo = *b.get(i + 1).unwrap_or(&0) as f64;
                let hr = *b.get(i + 2).unwrap_or(&0) as f64;
                let r = *b.get(i + 3).unwrap_or(&0) as f64;
                let f = *b.get(i + 4).unwrap_or(&0);
                i += 5;
                if !skipping {
                    let radius = (hr * 256.0 + r) * st.scale;
                    let cw = f & 0x80 != 0;
                    let start_oct = ((f >> 4) & 7) as f64;
                    let mut n_oct = (f & 7) as f64;
                    if n_oct == 0.0 {
                        n_oct = 8.0;
                    }
                    // The arc spans `n_oct` octants from `start_oct`, starting
                    // `so`/256 of an octant into the first one and ending `eo`/256
                    // into the last (0 = on its far boundary) (#1638). Both
                    // offsets count in whole degrees.
                    let degrees = |offset: f64| (offset * 45.0 / 256.0).round();
                    let dir = if cw { -1.0 } else { 1.0 };
                    let start = start_oct * 45.0 + dir * degrees(so);
                    let end = if eo == 0.0 {
                        (start_oct + dir * n_oct) * 45.0
                    } else {
                        (start_oct + dir * (n_oct - 1.0)) * 45.0 + dir * degrees(eo)
                    };
                    // One that ends before it starts goes round: the ring of a
                    // `＠` is 338 degrees of a single octant (measured).
                    let round = if (end - start) * dir < 0.0 { dir * 360.0 } else { 0.0 };
                    let sweep = (end - start + round).to_radians();
                    emit_arc(st, cur, radius, start.to_radians(), sweep);
                }
            }
            0xC => {
                let dx = *b.get(i).unwrap_or(&0) as i8 as f64;
                let dy = *b.get(i + 1).unwrap_or(&0) as i8 as f64;
                let bu = *b.get(i + 2).unwrap_or(&0) as i8 as f64;
                i += 3;
                if !skipping {
                    emit_bulge(st, cur, out, dx, dy, bu);
                }
            }
            0xD => loop {
                let dx = *b.get(i).unwrap_or(&0) as i8 as f64;
                let dy = *b.get(i + 1).unwrap_or(&0) as i8 as f64;
                i += 2;
                if dx == 0.0 && dy == 0.0 {
                    break;
                }
                let bu = *b.get(i).unwrap_or(&0) as i8 as f64;
                i += 1;
                if !skipping {
                    emit_bulge(st, cur, out, dx, dy, bu);
                }
            },
            0xE => {
                skip_next = true;
            }
            v => {
                let len = (v >> 4) as f64;
                let dir = DIRS[(v & 0xF) as usize];
                if !skipping {
                    advance(st, cur, out, dir[0] * len, dir[1] * len);
                }
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::text::lff::Glyph;

    #[test]
    fn two_generation_cache_rotation_semantics() {
        let mut cache: TwoGenCache<String, u64> = two_gen();
        let total = |c: &TwoGenCache<String, u64>| c.0.len() + c.1.len();
        insert_bounded(&mut cache, "a".to_string(), 1, 2);
        insert_bounded(&mut cache, "b".to_string(), 2, 2);
        assert_eq!(total(&cache), 2);
        // New key rotates: {a, b} become previous and stay findable there.
        let evicted = insert_bounded(&mut cache, "c".to_string(), 3, 2);
        assert!(evicted.is_empty());
        assert_eq!(bounded_get(&cache, "a"), Some(&1));
        assert!(total(&cache) <= 4, "retained {} exceeds 2x cap", total(&cache));
        // Re-inserting a previous-generation key does not rotate.
        let before = (cache.0.len(), cache.1.len());
        insert_bounded(&mut cache, "a".to_string(), 1, 2);
        assert_eq!((cache.0.len(), cache.1.len()), (before.0 + 1, before.1));
        // Next rotation evicts {a, b} (returned for dropping outside the
        // lock); b - only in previous - is gone after exactly one rotation
        // spent there, a survives via its re-insert into current.
        let evicted = insert_bounded(&mut cache, "d".to_string(), 4, 2);
        assert_eq!(evicted.len(), 2);
        assert_eq!(bounded_get(&cache, "a"), Some(&1));
        assert_eq!(bounded_get(&cache, "b"), None);
        assert_eq!(bounded_get(&cache, "c"), Some(&3));
        assert!(total(&cache) <= 4, "retained {} exceeds 2x cap", total(&cache));
    }

    /// Shape bytecode for a glyph: a horizontal 6-unit stroke, then end.
    /// (`0x60` = length 6, direction 0.)
    const BAR: [u8; 2] = [0x60, 0x00];

    /// Czech letters whose legacy glyph keys differ from their Unicode code
    /// points, plus the Latin-1 letters that make the bug look intermittent.
    const CP1250_CZECH: &[(char, u16)] = &[
        ('á', 0xE1),
        ('č', 0xE8),
        ('ď', 0xEF),
        ('é', 0xE9),
        ('ě', 0xEC),
        ('í', 0xED),
        ('ň', 0xF2),
        ('ó', 0xF3),
        ('ř', 0xF8),
        ('š', 0x9A),
        ('ť', 0x9D),
        ('ú', 0xFA),
        ('ů', 0xF9),
        ('ý', 0xFD),
        ('ž', 0x9E),
        ('Á', 0xC1),
        ('Č', 0xC8),
        ('Ď', 0xCF),
        ('É', 0xC9),
        ('Ě', 0xCC),
        ('Í', 0xCD),
        ('Ň', 0xD2),
        ('Ó', 0xD3),
        ('Ř', 0xD8),
        ('Š', 0x8A),
        ('Ť', 0x8D),
        ('Ú', 0xDA),
        ('Ů', 0xD9),
        ('Ý', 0xDD),
        ('Ž', 0x8E),
    ];

    fn tmp(name: &str, bytes: &[u8]) -> String {
        let dir = std::env::temp_dir().join(format!("ocs-shx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    /// A `bigfont 1.0` with the Big5 codes of `中` (0xA4A4) and `一` (0xA440).
    pub fn synthetic_bigfont() -> Vec<u8> {
        bigfont_with(&[0xA4A4, 0xA440])
    }

    /// A `bigfont 1.0` with one glyph at each of `codes`, laid out like
    /// `chineset.shx`: header, 8-byte entries in a sparse table, font header
    /// shape 0 (`name NUL above below modes`).
    pub fn bigfont_with(codes: &[u16]) -> Vec<u8> {
        let mut b = b"AutoCAD-86 bigfont 1.0\r\n\x1a".to_vec();
        let entries = 2 + 2 * codes.len() as u16;
        b.extend_from_slice(&8u16.to_le_bytes());
        b.extend_from_slice(&entries.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes()); // one lead-byte range
        b.extend_from_slice(&0x80u16.to_le_bytes());
        b.extend_from_slice(&0xFFu16.to_le_bytes());
        let table_at = b.len();
        b.resize(table_at + 8 * entries as usize, 0);
        let head_data: Vec<u8> = [b"BIG\x00".as_slice(), &[48u8, 0, 2]].concat();
        let glyph_data: Vec<u8> = [b"\x00".as_slice(), &BAR].concat();
        let head_off = b.len() as u32;
        b.extend_from_slice(&head_data);
        let glyph_off = b.len() as u32;
        b.extend_from_slice(&glyph_data);
        // Slot 0 = shape 0; even slots from 2 = the glyphs (odd slots stay empty).
        let mut entry = |slot: usize, code: u16, len: u16, off: u32| {
            let at = table_at + slot * 8;
            b[at..at + 2].copy_from_slice(&code.to_le_bytes());
            b[at + 2..at + 4].copy_from_slice(&len.to_le_bytes());
            b[at + 4..at + 8].copy_from_slice(&off.to_le_bytes());
        };
        entry(0, 0, head_data.len() as u16, head_off);
        for (i, &code) in codes.iter().enumerate() {
            entry(2 + 2 * i, code, glyph_data.len() as u16, glyph_off);
        }
        b
    }

    /// A classic `shapes 1.0` font with one BAR glyph at every listed code.
    pub fn synthetic_shapes(codes: &[u16]) -> Vec<u8> {
        let mut b = b"AutoCAD-86 shapes 1.0\r\n\x1a".to_vec();
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&codes.iter().copied().max().unwrap_or(0).to_le_bytes());
        b.extend_from_slice(&((codes.len() + 1) as u16).to_le_bytes());
        let head: Vec<u8> = [b"CS\x00".as_slice(), &[6u8, 2, 2]].concat();
        let glyph: Vec<u8> = [b"\x00".as_slice(), &BAR].concat();
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&(head.len() as u16).to_le_bytes());
        for &code in codes {
            b.extend_from_slice(&code.to_le_bytes());
            b.extend_from_slice(&(glyph.len() as u16).to_le_bytes());
        }
        b.extend_from_slice(&head);
        for _ in codes {
            b.extend_from_slice(&glyph);
        }
        b
    }

    /// A `unifont 1.0` with the font header and one glyph for `A` (U+0041).
    fn synthetic_unifont() -> Vec<u8> {
        synthetic_unifont_with(0, &[0x41])
    }

    /// A unifont whose header declares `encoding`, with BAR at every code.
    fn synthetic_unifont_with(encoding: u8, codes: &[u16]) -> Vec<u8> {
        let mut b = b"AutoCAD-86 unifont 1.0\r\n\x1a".to_vec();
        b.extend_from_slice(&((codes.len() + 1) as u32).to_le_bytes());
        let head: Vec<u8> = [b"UNI\x00".as_slice(), &[6, 2, 2, encoding, 0, 0]].concat();
        b.extend_from_slice(&(head.len() as u16).to_le_bytes());
        b.extend_from_slice(&head);
        let glyph: Vec<u8> = [b"\x00".as_slice(), &BAR].concat();
        for &code in codes {
            b.extend_from_slice(&code.to_le_bytes());
            b.extend_from_slice(&(glyph.len() as u16).to_le_bytes());
            b.extend_from_slice(&glyph);
        }
        b
    }

    /// Every text drawn with an `.shx` font resolves its face, more than
    /// once. A font file already read must not send each of them to the
    /// disk to ask whether the file is there.
    #[test]
    fn a_loaded_font_file_is_not_looked_for_on_disk_again() {
        use crate::text::font_face::Face;
        let path = tmp("looked-for-once.shx", &synthetic_unifont());
        let checks = || DISK_CHECKS.with(std::cell::Cell::get);

        let before = checks();
        for _ in 0..50 {
            assert!(matches!(Face::resolve(&path), Face::Shx { .. }));
        }
        assert_eq!(
            checks() - before,
            1,
            "fifty texts in one font must ask the disk for its file once"
        );
    }

    #[test]
    fn bigfont_glyph_is_found_by_big5_code_and_scaled_to_cap_height() {
        let path = tmp("cjk.shx", &synthetic_bigfont());
        assert!(is_bigfont(&path));
        let (above, below) = font_metrics(&path).expect("font header");
        assert_eq!((above, below), (48.0, 0.0));
        // `中` → Big5 A4A4 → the glyph; `A` is not in a big font.
        let g = bigfont_glyph(&path, '中').expect("glyph for 中");
        // 6 font units at above = 48 → 6 * 9 / 48 = 1.125 text units.
        assert!((g.advance - 1.125).abs() < 1e-4, "advance {}", g.advance);
        assert_eq!(g.strokes.len(), 1);
        assert!(bigfont_glyph(&path, 'A').is_none());
        assert!(
            bigfont_glyph(&path, '國').is_none(),
            "unknown code must miss, not alias"
        );
    }

    /// #2586: a GB2312 font whose name does not say GB (`fsdb.shx`) is read
    /// by GB code, and a character it lacks misses instead of taking the
    /// glyph its Big5 code would hit.
    #[test]
    fn a_gb_bigfont_is_known_by_its_codes() {
        // `中` is GB D6D0; `國` is not GB2312, its Big5 code B0EA is.
        let path = tmp("fsdb.shx", &bigfont_with(&[0xD6D0, 0xB0EA]));
        let g = bigfont_glyph(&path, '中').expect("中 by its GB code");
        assert!((g.advance - 1.125).abs() < 1e-4, "advance {}", g.advance);
        assert_eq!(g.strokes.len(), 1);
        assert!(bigfont_glyph(&path, '國').is_none());
    }

    #[test]
    fn a_china1_bigfont_is_read_as_big5() {
        // Big5: `中` is A4A4, `一` is A440 (trail < A1), `筋` is B5AC.
        // In GBK `筋` is BDEE; BDEE in Big5 is `踐`.
        let path = tmp("china1.shx", &bigfont_with(&[0xA4A4, 0xA440, 0xB5AC]));
        for ch in ['中', '一', '筋'] {
            let g = bigfont_glyph(&path, ch).unwrap_or_else(|| panic!("{ch} by Big5"));
            assert!((g.advance - 1.125).abs() < 1e-4, "advance {}", g.advance);
            assert_eq!(g.strokes.len(), 1);
        }
    }

    #[test]
    fn unifont_glyph_is_keyed_by_unicode() {
        let path = tmp("uni.shx", &synthetic_unifont());
        assert!(!is_bigfont(&path));
        assert_eq!(font_metrics(&path), Some((6.0, 2.0)));
        let g = font_glyph(&path, 'A' as u16).expect("glyph for A");
        assert!(
            (g.advance - 9.0).abs() < 1e-4,
            "6 units at above 6 → 9: {}",
            g.advance
        );
        assert!(font_glyph(&path, 'B' as u16).is_none());
    }

    #[test]
    fn classic_font_characters_use_the_drawings_code_page() {
        let path = tmp(
            "cp1250.shx",
            &synthetic_shapes(
                &CP1250_CZECH
                    .iter()
                    .map(|(_, code)| *code)
                    .collect::<Vec<_>>(),
            ),
        );
        for &(ch, code) in CP1250_CZECH {
            let expected = font_glyph(&path, code).expect("raw glyph");
            let actual = font_char_glyph(&path, ch, "ANSI_1250").expect("CP1250 glyph");
            assert!(Arc::ptr_eq(&expected, &actual), "{ch} must use {code:#X}");
        }
        for ch in ['ě', 'č', 'ř', 'ů'] {
            assert!(
                font_char_glyph(&path, ch, "ANSI_1252").is_none(),
                "{ch} must not alias into CP1250 under a Western drawing"
            );
        }
        for (ch, code) in [('š', 0x9A), ('ž', 0x9E)] {
            let expected = font_glyph(&path, code).expect("raw glyph");
            let actual = font_char_glyph(&path, ch, "ANSI_1252").expect("CP1252 glyph");
            assert!(Arc::ptr_eq(&expected, &actual), "{ch} shares this byte");
        }
    }

    /// Letter forms an AutoLISP program puts into a text by position draw at
    /// that position, but no letter of another page does (#5661).
    #[test]
    fn a_character_without_a_place_in_the_code_page_is_its_own_position() {
        let path = tmp("positions.shx", &synthetic_shapes(&[0x94, 0xC1, 0xD3]));
        let drawn = |ch: char, page: &str| font_char_glyph(&path, ch, page).map(|g| Arc::as_ptr(&g));
        let at = |code: u16| font_glyph(&path, code).map(|g| Arc::as_ptr(&g));
        assert_eq!(drawn('\u{94}', "ANSI_1252"), at(0x94));
        assert_eq!(drawn('\u{94}', "ANSI_1256"), at(0x94));
        assert_eq!(drawn('Á', "ANSI_1256"), at(0xC1));
        assert_eq!(drawn('س', "ANSI_1256"), at(0xD3));
        assert_eq!(drawn('Á', "ANSI_1251"), None);
    }

    #[test]
    fn unifont_encoding_selects_unicode_or_legacy_shape_keys() {
        let unicode = tmp(
            "unicode-czech.shx",
            &synthetic_unifont_with(0, &[0x016F, 0x00F9]),
        );
        let expected = font_glyph(&unicode, 0x016F).expect("Unicode glyph");
        let actual = font_char_glyph(&unicode, 'ů', "ANSI_1250").expect("Unicode lookup");
        assert!(Arc::ptr_eq(&expected, &actual));

        let shapes = tmp(
            "shape-encoded-czech.shx",
            &synthetic_unifont_with(2, &[0x016F, 0x00F9]),
        );
        let expected = font_glyph(&shapes, 0x00F9).expect("CP1250 glyph");
        let actual = font_char_glyph(&shapes, 'ů', "ANSI_1250").expect("legacy lookup");
        assert!(Arc::ptr_eq(&expected, &actual));

        let packed = tmp(
            "packed-czech.shx",
            &synthetic_unifont_with(1, &[0x41, 0x00F9]),
        );
        assert!(font_char_glyph(&packed, 'A', "ANSI_1250").is_some());
        assert!(font_char_glyph(&packed, 'ů', "ANSI_1250").is_none());
    }

    #[test]
    fn a_face_resolves_czech_glyphs_without_the_fallback() {
        use crate::text::font_face::{Face, GlyphRef};
        let path = tmp(
            "face-cp1250.shx",
            &synthetic_shapes(
                &CP1250_CZECH
                    .iter()
                    .map(|(_, code)| *code)
                    .collect::<Vec<_>>(),
            ),
        );
        let face = Face::resolve(&Face::with_code_page(&path, "ANSI_1250"));
        for &(ch, code) in CP1250_CZECH {
            let expected = font_glyph(&path, code).expect("raw glyph");
            let GlyphRef::Owned(own) = face.own_glyph(ch).expect("face glyph") else {
                panic!("SHX returned a borrowed glyph for {ch}");
            };
            assert!(Arc::ptr_eq(&expected, &own), "own_glyph: {ch}");
            let GlyphRef::Owned(full) = face.glyph(ch).expect("face glyph") else {
                panic!("SHX returned a borrowed glyph for {ch}");
            };
            assert!(Arc::ptr_eq(&expected, &full), "glyph: {ch}");
            #[cfg(not(target_arch = "wasm32"))]
            assert!(face.glyph_source(ch).is_none(), "fallback source: {ch}");
        }
    }

    /// The `9` program of the ISOCP fonts: a fractional arc into the stem,
    /// then octant arcs. Its ink spans 36 font units, the cap height; the
    /// fractional arc used to end short and drop the glyph to ~0.68 (#1638).
    #[test]
    fn fractional_arc_spans_its_octants() {
        const NINE: [u8; 25] = [
            0x02, 0x08, 0x0a, 0x02, 0x01, 0x0b, 0x6c, 0x00, 0x00, 0x12, 0x62, 0xb4, 0x0a, 0x08,
            0x04, 0x4c, 0x0a, 0x08, 0x42, 0x80, 0x02, 0x08, 0x06, 0xee, 0x00,
        ];
        let mut b = b"AutoCAD-86 unifont 1.0\r\n\x1a".to_vec();
        b.extend_from_slice(&2u32.to_le_bytes());
        let head: Vec<u8> = [b"UNI\x00".as_slice(), &[36u8, 8, 2, 0, 0, 0]].concat();
        b.extend_from_slice(&(head.len() as u16).to_le_bytes());
        b.extend_from_slice(&head);
        let glyph: Vec<u8> = [b"\x00".as_slice(), &NINE].concat();
        b.extend_from_slice(&('9' as u16).to_le_bytes());
        b.extend_from_slice(&(glyph.len() as u16).to_le_bytes());
        b.extend_from_slice(&glyph);
        let path = tmp("nine.shx", &b);
        let g = font_glyph(&path, '9' as u16).expect("glyph for 9");
        let ys = g.strokes.iter().flatten().map(|p| p[1]);
        let (lo, hi) = ys.fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
        // 36 font units at above = 36 → the 9-unit cap height.
        assert!(((hi - lo) - 9.0).abs() < 0.05, "ink height {}", hi - lo);
    }

    /// The glyph `A` of a font with these shapes besides, at one font unit to
    /// the glyph unit.
    fn glyph_a(name: &str, unifont: bool, spec: &[u8], others: &[(u16, &[u8])]) -> Arc<Glyph> {
        let mut shapes = vec![('A' as u16, spec)];
        shapes.extend_from_slice(others);
        let data: Vec<Vec<u8>> = shapes.iter().map(|(_, s)| [b"\x00", *s].concat()).collect();
        let mut b;
        if unifont {
            b = b"AutoCAD-86 unifont 1.0\r\n\x1a".to_vec();
            b.extend_from_slice(&(shapes.len() as u32 + 1).to_le_bytes());
            let head = [b"UNI\x00".as_slice(), &[9u8, 2, 0, 0, 0, 0]].concat();
            b.extend_from_slice(&(head.len() as u16).to_le_bytes());
            b.extend_from_slice(&head);
            for ((code, _), data) in shapes.iter().zip(&data) {
                b.extend_from_slice(&code.to_le_bytes());
                b.extend_from_slice(&(data.len() as u16).to_le_bytes());
                b.extend_from_slice(data);
            }
        } else {
            b = b"AutoCAD-86 shapes 1.0\r\n\x1a".to_vec();
            let head = [b"CS\x00".as_slice(), &[9u8, 2, 0, 0]].concat();
            let last = shapes.iter().map(|(code, _)| *code).max().unwrap();
            for v in [0, last, shapes.len() as u16 + 1, 0, head.len() as u16] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            for ((code, _), data) in shapes.iter().zip(&data) {
                b.extend_from_slice(&code.to_le_bytes());
                b.extend_from_slice(&(data.len() as u16).to_le_bytes());
            }
            b.extend_from_slice(&head);
            data.iter().for_each(|data| b.extend_from_slice(data));
        }
        font_glyph(&tmp(name, &b), 'A' as u16).expect("a glyph")
    }

    /// The box around `points`, `None` for none: the lowest x and y, the
    /// highest x and y.
    fn box_of<'a>(points: impl IntoIterator<Item = &'a [f32; 2]>) -> Option<[f32; 4]> {
        points.into_iter().fold(None, |all, &[x, y]| {
            let [x0, y0, x1, y1] = all.unwrap_or([x, y, x, y]);
            Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)])
        })
    }

    fn assert_box(case: &str, got: Option<[f32; 4]>, want: Option<[f32; 4]>) {
        let near = match (got, want) {
            (Some(got), Some(want)) => got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3),
            (got, want) => got == want,
        };
        assert!(near, "{case}: {got:?}, want {want:?}");
    }

    /// The reference measures a line of text by the box around each arc's
    /// chord, past half a turn by the square around the circle, and counts
    /// the point where a pen comes down: the values are its own, for glyphs
    /// of one arc of radius 8 from (20, 12).
    #[test]
    fn an_arc_is_measured_by_the_box_around_its_chord() {
        let glyph = |name: &str, unifont: bool, arc: &[u8]| {
            let spec = [&[0x02, 0x08, 20, 12, 0x01], arc, &[0x02, 0x08, 30, 0, 0]].concat();
            let glyph = glyph_a(name, unifont, &spec, &[]);
            [box_of(&glyph.extent), box_of(glyph.strokes.iter().flatten())]
        };
        // A quarter turn, by octants and as a bulge.
        let [extent, ink] = glyph("quarter.shx", true, &[0x0A, 8, 0x02]);
        assert_box("quarter ink", ink, Some([12.0, 12.0, 20.0, 20.0]));
        assert_box("quarter", extent, Some([12.0, 12.0, 21.6569, 21.6569]));
        let [extent, _] = glyph("bulge.shx", true, &[0x0C, 0, 12, 100]);
        assert_box("bulge", extent, Some([20.0, 12.0, 24.7244, 24.0]));
        // 225 degrees.
        let [extent, _] = glyph("past-half.shx", true, &[0x0A, 8, 0x05]);
        assert_box("past half a turn", extent, Some([4.0, 4.0, 20.0, 20.0]));
        // Half a turn is the square when it passes the circle's left end; a
        // bulge never is.
        for (case, arc, want) in [
            ("45 left", &[0x0A, 8, 0x14][..], [6.3431, -1.6569, 22.3431, 14.3431]),
            ("45 right", &[0x0A, 8, 0x94], [8.6863, -4.9706, 25.6569, 12.0]),
            ("90 left", &[0x0A, 8, 0x24], [12.0, -4.0, 28.0, 12.0]),
            ("90 right", &[0x0A, 8, 0xA4], [20.0, -4.0, 28.0, 12.0]),
            ("bulge", &[0x0C, 0, 16, 0x81], [12.0, 12.0, 20.0, 28.0]),
        ] {
            let [extent, _] = glyph(&format!("half {case}.shx"), false, arc);
            assert_box(case, extent, Some(want));
        }
        // A full circle by octants counts in a unifont only, one by code 11 in
        // both.
        let circle = [0x0A, 8, 0x60];
        let whole = Some([12.0, 12.0, 28.0, 28.0]);
        assert_box("circle", glyph("circle.shx", true, &circle)[0], whole);
        let [extent, ink] = glyph("circle-classic.shx", false, &circle);
        assert_box("classic circle ink", ink, whole);
        assert_box("classic circle", extent, Some([20.0, 12.0, 20.0, 12.0]));
        let [extent, _] = glyph("circle-11.shx", false, &[0x0B, 0, 0, 0, 8, 0x10]);
        let want = Some([6.3431, -1.6569, 22.3431, 14.3431]);
        assert_box("circle by code 11", extent, want);
        // An arc by code 11 that ends before it starts goes round: from 341
        // to 319 degrees.
        let [extent, _] = glyph("ring-11.shx", false, &[0x0B, 147, 22, 0, 8, 0x71]);
        assert_box("ring by code 11", extent, Some([4.4359, 6.6045, 20.4359, 22.6045]));
    }

    /// What the pen's state changes, with the reference's own values: an arc
    /// draws and counts with the pen up, only straight moves obey it; a
    /// subshape starts with the pen down and leaves its state to the caller;
    /// a pen put down counts the last point it was moved to, which a pop does
    /// not change.
    #[test]
    fn the_pen_draws_and_counts_as_the_reference_does() {
        // Subshapes: a vector, and one that lifts the pen after it.
        let subshapes: [(u16, &[u8]); 2] = [(0xF0, &[8, 9, 17, 0]), (0xF1, &[8, 9, 17, 2, 0])];
        let extent = |name: &str, unifont: bool, spec: &[u8]| {
            let spec = [&[0x02, 0x08, 20, 12], spec, &[0x02, 0x08, 30, 0, 0]].concat();
            let glyph = glyph_a(&format!("pen {name}.shx"), unifont, &spec, &subshapes);
            box_of(&glyph.extent)
        };
        for (case, spec, want) in [
            ("quarter", &[0x0A, 8, 0x12][..], Some([8.6863, 12.0, 20.0, 14.3431])),
            ("bulge", &[0x0C, 16, 4, 60], Some([20.0, 8.2205, 36.9449, 16.0])),
            ("fraction", &[0x0B, 56, 40, 0, 9, 0x15], Some([2.2517, -2.4641, 20.0, 17.2131])),
            ("circle", &[0x0A, 8, 0x00], None),
            ("flat bulge", &[0x0C, 16, 4, 0], None),
            (
                "flat bulge, bulge",
                &[0x0D, 10, 5, 0, 6, 0xF7, 40, 0, 0],
                Some([28.5827, 7.0551, 36.0, 17.0]),
            ),
            ("subshape", &[7, 0xF0], Some([20.0, 12.0, 29.0, 29.0])),
            ("subshape, vector", &[7, 0xF0, 8, 5, 22], Some([20.0, 12.0, 34.0, 51.0])),
            ("subshape up, vector", &[1, 7, 0xF1, 8, 5, 22], Some([20.0, 12.0, 29.0, 29.0])),
            ("pop", &[5, 8, 11, 25, 6, 1, 8, 5, 5], Some([20.0, 12.0, 31.0, 37.0])),
            ("pop, move", &[5, 8, 11, 25, 6, 8, 3, 3, 1, 8, 5, 5], Some([23.0, 15.0, 28.0, 20.0])),
        ] {
            assert_box(case, extent(case, false, spec), want);
        }
        let circle = extent("unifont circle", true, &[0x0A, 8, 0x00]);
        assert_box("unifont circle", circle, Some([4.0, 4.0, 20.0, 20.0]));
    }

    /// A bar, then a pen put down 3 past it.
    #[test]
    fn a_pen_put_down_counts() {
        let glyph = glyph_a("rest.shx", false, &[0x60, 0x02, 0x30, 0x01, 0x00], &[]);
        let ink = box_of(glyph.strokes.iter().flatten());
        assert_box("ink", ink, Some([0.0, 0.0, 6.0, 0.0]));
        assert_box("extent", box_of(&glyph.extent), Some([0.0, 0.0, 9.0, 0.0]));
    }

    /// A shape the font has but that draws nothing is blank, with its
    /// advance: the reference puts nothing in its place.
    #[test]
    fn a_blank_glyph_draws_nothing() {
        for (name, spec, advance) in [
            ("blank.shx", &[0x00][..], 0.0),
            ("blank-wide.shx", &[0x02, 0x70, 0x00], 7.0),
        ] {
            let glyph = glyph_a(name, false, spec, &[]);
            assert!(glyph.strokes.is_empty() && glyph.extent.is_empty(), "{name}");
            assert_eq!(glyph.advance, advance, "{name}");
        }
    }

    /// `%%d`, `%%p` and `%%c` come from shapes 127 to 129 in a classic font,
    /// even one with a letter at the sign's own code (greekc keeps `°` at 176
    /// for another letter); a unifont's own code wins.
    #[test]
    fn the_signs_of_a_classic_font_are_its_shapes_127_to_129() {
        let sign: &[u8] = &[0x30, 0x00];
        let own: &[u8] = &[0x50, 0x00];
        for (name, unifont, advance) in [("signs.shx", false, 3.0), ("signs-uni.shx", true, 5.0)] {
            glyph_a(name, unifont, &BAR, &[(127, sign), (176, own)]);
            let path = std::env::temp_dir()
                .join(format!("ocs-shx-{}", std::process::id()))
                .join(name);
            let glyph = font_char_glyph(&path.to_string_lossy(), '°', "ANSI_1252").expect("a sign");
            assert_eq!(glyph.advance, advance, "{name}");
        }
    }

    /// Build a synthetic `bigfont 1.0` with an arbitrary shape #0 tail and
    /// `(code, raw_shape_blob)` records.
    fn bigfont_with_custom_shapes(header_tail: &[u8], records: &[(u16, &[u8])]) -> Vec<u8> {
        let mut b = b"AutoCAD-86 bigfont 1.0\r\n\x1a".to_vec();
        let entries = 2 + 2 * records.len() as u16;
        b.extend_from_slice(&8u16.to_le_bytes());
        b.extend_from_slice(&entries.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&0xA1u16.to_le_bytes());
        b.extend_from_slice(&0xFEu16.to_le_bytes());
        let table_at = b.len();
        b.resize(table_at + 8 * entries as usize, 0);

        let head_data: Vec<u8> = [b"GB\x00".as_slice(), header_tail].concat();
        let head_off = b.len() as u32;
        b.extend_from_slice(&head_data);

        let mut offsets = Vec::with_capacity(records.len());
        for &(_, blob) in records {
            let off = b.len() as u32;
            b.extend_from_slice(blob);
            offsets.push(off);
        }

        let mut entry = |slot: usize, code: u16, len: u16, off: u32| {
            let at = table_at + slot * 8;
            b[at..at + 2].copy_from_slice(&code.to_le_bytes());
            b[at + 2..at + 4].copy_from_slice(&len.to_le_bytes());
            b[at + 4..at + 8].copy_from_slice(&off.to_le_bytes());
        };
        entry(0, 0, head_data.len() as u16, head_off);
        for (i, (&(code, blob), off)) in records.iter().zip(offsets).enumerate() {
            entry(2 + 2 * i, code, blob.len() as u16, off);
        }
        b
    }

    /// `gbcbig.shx` stores `[0, 64, 2, 0]` in shape #0 and scales every glyph
    /// through subshapes 0x8E (`* 9 / 102`) and 0x8F (advance 66, restore
    /// scale). `font_metrics` must treat it as an 8-unit cap-height font so
    /// Chinese glyphs render as SHX strokes instead of falling back to TTF.
    #[test]
    fn gbcbig_style_leading_zero_bigfont_renders_with_eight_unit_cap_height() {
        use crate::text::font_face::{Face, GlyphRef};
        // Subshape 0x8E: scale *= 9 / 102, pen up, vertical-only skip, dy = -5.
        const SUB_8E: &[u8] = &[
            0x00, 0x04, 0x09, 0x03, 0x66, 0x02, 0x0E, 0x08, 0xDE, 0xB0, 0x02, 0x08, 0x00, 0xFB,
            0x00,
        ];
        // Subshape 0x8F: pop origin, pen up, vertical-only skip, dx = +66, dy = +5,
        // restore scale *= 102 / 9.
        const SUB_8F: &[u8] = &[
            0x00, 0x06, 0x02, 0x0E, 0x08, 0xE0, 0xE0, 0x02, 0x08, 0x42, 0x05, 0x04, 0x66, 0x03,
            0x09, 0x00,
        ];
        // Minimal glyph at GBK `中` (0xD6D0): call 0x8E, push, draw a 68-unit
        // vertical stroke (0 → 68 in raw units → 6.0 after 9/102), call 0x8F.
        const ZHONG: &[u8] = &[
            0x00, 0x07, 0x8E, 0x05, 0x02, 0x08, 0x20, 0x05, 0x01, 0x08, 0x00, 0x44, 0x07, 0x8F,
            0x00,
        ];

        let big_path = tmp(
            "gbcbig-synthetic.shx",
            &bigfont_with_custom_shapes(
                &[0, 64, 2, 0],
                &[(0x008E, SUB_8E), (0x008F, SUB_8F), (0xD6D0, ZHONG)],
            ),
        );
        assert!(is_bigfont(&big_path));
        assert_eq!(font_metrics(&big_path), Some((8.0, 0.0)));

        let g = bigfont_glyph(&big_path, '中').expect("glyph for 中");
        // 66 * (9 / 102) * (9 / 8) = 6.5514705...
        let expected_adv = (66.0 * 9.0 / 102.0) * (9.0 / 8.0);
        assert!(
            (g.advance as f64 - expected_adv).abs() < 1e-3,
            "advance {} != {expected_adv}",
            g.advance
        );
        assert_eq!(g.strokes.len(), 1);
        assert!(g.fill_tris.is_empty());

        let primary_path = tmp("gbcbig-primary.shx", &synthetic_unifont());
        let face = Face::resolve(&Face::with_big_font(&primary_path, &big_path));
        let GlyphRef::Owned(face_glyph) = face.glyph('中').expect("face glyph for 中") else {
            panic!("bigfont must return an owned SHX glyph");
        };
        assert!(Arc::ptr_eq(&g, &face_glyph));
        #[cfg(not(target_arch = "wasm32"))]
        assert!(
            face.glyph_source('中').is_none(),
            "bigfont glyph must not fall back to TrueType"
        );
    }

    /// An SHX font that holds the letters of a script that joins them draws them
    /// itself, from left to right as they are stored; the shaper takes those of
    /// any other one, and turns their words (#5492).
    #[test]
    fn a_font_with_arabic_letters_draws_them_unshaped() {
        use crate::entities::text_support::{
            layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        use crate::text::font_face::Face;
        let (first, second) = ("\u{645}\u{62A}\u{631}", "\u{634}\u{627}");
        let codes: Vec<u16> = [first, second].concat().encode_utf16().collect();
        let of = |name: &str, codes: &[u16]| {
            let style = ResolvedTextStyle {
                font_name: tmp(name, &synthetic_unifont_with(0, codes)),
                width_factor: 1.0,
                ..Default::default()
            };
            let layout = layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value: &format!("{first} {second}"),
                insertion: [0.0; 3],
                height: 1.0,
                rect_w: 0.0,
                rotation: 0.0,
                style: &style,
                attach_h_anchor: 0.0,
                v_anchor: MTextVAnchor::Top,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: false,
            });
            let words = layout.strokes.iter().filter_map(|stroke| stroke.run.as_ref());
            let words: Vec<String> = words.map(|run| run.text.clone()).collect();
            (Face::resolve(&style.font_name).needs_shaper(first), words)
        };
        assert_eq!(of("arabic.shx", &codes), (false, vec![first.into(), second.into()]));
        assert_eq!(of("latin.shx", &[0x41]), (true, vec![second.into(), first.into()]));
    }

    /// The pieces of an extended big font are drawn on its own height and
    /// width, so a piece set 7 wide fills those 7 units (measured).
    #[rstest::rstest]
    #[case::of_its_own_width(&[15, 0, 2, 14, 0], 7.0)]
    #[case::without_a_width(&[15, 0, 2, 0], 14.0 * 7.0 / 15.0)]
    fn a_piece_of_an_extended_big_font_fills_its_box(#[case] header: &[u8], #[case] wide: f64) {
        // 14 units along and 15 up; then that piece at (1, 2), 7 by 10.
        const PIECE: &[u8] = &[0x00, 0x08, 14, 0, 0x08, 0, 15, 0x00];
        const ZHONG: &[u8] = &[0x00, 0x07, 0x00, 0xFD, 0x01, 1, 2, 7, 10, 0x00];
        let name = format!("gb-pieces-{}.shx", header.len());
        let font = bigfont_with_custom_shapes(header, &[(0xFD01, PIECE), (0xD6D0, ZHONG)]);
        let glyph = bigfont_glyph(&tmp(&name, &font), '中').expect("中 by its GB code");
        let corner = glyph.strokes.last().and_then(|s| s.last()).expect("a stroke");
        let corner = corner.map(|v| f64::from(v) * 15.0 / 9.0);
        assert!((corner[0] - 1.0 - wide).abs() < 1e-5, "{corner:?}");
        assert!((corner[1] - 12.0).abs() < 1e-5, "{corner:?}");
    }

    /// A sign is the big font's even when the style's own font has it, but
    /// for the `%%d` and `%%p` ones (measured).
    #[test]
    fn a_sign_comes_from_the_big_font() {
        use crate::text::font_face::Face;
        let bar = [b"\x00".as_slice(), &BAR].concat();
        let signs: [(u16, &[u8]); 2] = [(0xA1EC, &bar), (0xA1E3, &bar)];
        let big = tmp("gb-signs.shx", &bigfont_with_custom_shapes(&[15, 5, 2, 0], &signs));
        let primary = tmp("gb-signs-primary.shx", &synthetic_shapes(&[0xA7, 127]));
        let paired = Face::resolve(&Face::with_big_font(&primary, &big));
        let primary = Face::resolve(&primary);
        let advance = |face: &Face, ch| face.glyph(ch).expect("a sign").advance;
        let of_the_big_font = bigfont_glyph(&big, '§').expect("§ by its GB code").advance;
        assert_ne!(advance(&primary, '§'), of_the_big_font);
        assert_eq!(advance(&paired, '§'), of_the_big_font);
        assert_eq!(advance(&paired, '°'), advance(&primary, '°'));
        assert_ne!(advance(&paired, '°'), of_the_big_font);
    }

    /// What neither the font of a paragraph nor the big one beside it has comes
    /// from the typeface of the big font's country, and what that one has not from
    /// the plain strokes (measured).
    #[test]
    fn the_country_of_a_big_font_tells_who_lends() {
        use crate::text::font_face::Face;
        let primary = tmp("lend-primary.shx", &synthetic_shapes(&[0x41]));
        let lacks = |ch| Face::resolve(&primary).lacks(ch) && !Face::resolve("simplex").lacks(ch);
        let ch = "éñßØ".chars().find(|ch| lacks(*ch)).expect("a letter of simplex");
        for (name, country) in [
            ("lend-jp.shx", Some("MS PGothic")),
            ("lend-gb.shx", Some("SimSun")),
            ("wh-lend.shx", None),
        ] {
            let big = tmp(name, &bigfont_with(&[0xB0A1]));
            assert_eq!(country_typeface(&big), country, "{name}");
            let lender = Face::resolve(&Face::with_big_font(&primary, &big)).lender(ch, None);
            let own = country.filter(|name| crate::text::ttf_glyph::draws(name, ch));
            assert_eq!(lender, own.or(Some("simplex.shx")), "{name} {ch}");
        }
    }

    /// Where a big font holds a blank, the blanks of the text are its own, in
    /// its own scale. How far a text reaches under its baseline, which
    /// bottom-justified ones stand on, is the big font's too (measured). It also
    /// draws the half-width kana it has, whose codes take one byte.
    #[test]
    fn a_big_font_gives_its_blank_its_descent_and_its_half_width_kana() {
        use crate::text::font_face::Face;
        // Pen up, 9 units on, of the 15 its letters are high.
        const BLANK: &[u8] = &[0x00, 0x02, 0x08, 9, 0, 0x00];
        let kana = [b"\x00".as_slice(), &BAR].concat();
        let shapes: [&[(u16, &[u8])]; 2] = [&[(0x20, BLANK), (0xB1, &kana)], &[(0xB1, &kana)]];
        let [with_blank, without] = shapes.map(|records| {
            let name = format!("bigfont-blank-{}.shx", records.len());
            tmp(&name, &bigfont_with_custom_shapes(&[15, 3, 2, 0], records))
        });
        let primary = tmp("bigfont-blank-primary.shx", &synthetic_unifont());
        let own = Face::resolve(&primary).word_spacing();
        let paired = |big: &str| Face::resolve(&Face::with_big_font(&primary, big));
        assert_eq!(paired(&with_blank).descent_ratio(), 3.0 / 15.0);
        assert_eq!(Face::resolve(&primary).descent_ratio(), 2.0 / 6.0);
        let blank = |big: &str| paired(big).word_spacing();
        assert_eq!(blank(&with_blank), 9.0 * 9.0 / 15.0);
        assert_eq!(blank(&without), own);
        assert_ne!(own, 9.0 * 9.0 / 15.0);
        let [kana, letter] = ['ｱ', 'A'].map(|ch| bigfont_glyph(&without, ch).is_some());
        assert!(kana && !letter, "{kana} {letter}");
    }

    #[test]
    fn zero_above_stays_rejected_for_non_bigfont_and_zeroed_bigfont() {
        let zero_big = tmp(
            "gb-zero-header.shx",
            &bigfont_with_custom_shapes(&[0, 0, 2, 0], &[(0xD6D0, &[0x00, 0x60, 0x00])]),
        );
        assert_eq!(font_metrics(&zero_big), None);

        let mut uni = b"AutoCAD-86 unifont 1.0\r\n\x1a".to_vec();
        uni.extend_from_slice(&1u32.to_le_bytes());
        let head: Vec<u8> = [b"UNI\x00".as_slice(), &[0, 64, 2, 0, 0, 0]].concat();
        uni.extend_from_slice(&(head.len() as u16).to_le_bytes());
        uni.extend_from_slice(&head);
        let zero_uni = tmp("zero-above-uni.shx", &uni);
        assert_eq!(font_metrics(&zero_uni), None);

        let mut shp = b"AutoCAD-86 shapes 1.0\r\n\x1a".to_vec();
        shp.extend_from_slice(&0u16.to_le_bytes());
        shp.extend_from_slice(&0u16.to_le_bytes());
        shp.extend_from_slice(&1u16.to_le_bytes());
        let shp_head: Vec<u8> = [b"SHP\x00".as_slice(), &[0, 64, 2, 0]].concat();
        shp.extend_from_slice(&0u16.to_le_bytes());
        shp.extend_from_slice(&(shp_head.len() as u16).to_le_bytes());
        shp.extend_from_slice(&shp_head);
        let zero_shp = tmp("zero-above-shapes.shx", &shp);
        assert_eq!(font_metrics(&zero_shp), None);
    }

}
