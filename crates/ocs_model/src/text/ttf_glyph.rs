// TrueType/OpenType glyph → CAD wire strokes.
//
// Pulls a system font's bytes from `sysfont`, extracts a glyph's outline with
// `ttf-parser`, and flattens the quadratic/cubic Bézier contours into polyline
// strokes — the same `lff::Glyph` shape the LFF stroke engine produces, so the
// text layout code can consume either without caring which font kind it is.
//
// Coordinates are normalized to the **same 9-unit cap-height space the LFF
// engine uses**: a capital letter is 9 units tall with the baseline at y = 0.
// That makes a TTF glyph a drop-in for an LFF one — the existing text layout
// scales both by `height / 9.0`, so TTF and stroke text share one pipeline.
// Cap height is the top of the capital A's box (see `capital_units`).
//
// Unlike LFF single-stroke glyphs, TTF contours are closed outlines (the glyph
// boundary). Counters — the hole in "O" or "A" — come through as separate
// closed contours; the wire renderer simply draws every contour.

use crate::text::lff::Glyph;
use crate::text::sysfont;
use lru::LruCache;
use rustc_hash::FxHashMap as HashMap;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, OnceLock};

use lyon_tessellation::math::point;
use lyon_tessellation::path::Path;
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, VertexBuffers,
};

/// Bézier flattening step counts. Outlines are small on screen most of the
/// time; these are a fixed budget that keeps curves smooth without exploding
/// vertex counts. Cubic gets more steps because OTF/CFF curves swing wider.
const QUAD_STEPS: usize = 8;
const CUBIC_STEPS: usize = 12;

/// Glyph-unit cap height the layout scales by `height / 9.0`.
const CAP_UNITS: f32 = 9.0;

/// Collects `ttf-parser` outline callbacks into closed contours, normalized so
/// the font's cap height equals [`CAP_UNITS`].
struct OutlineFlattener {
    /// Font-unit → 9-unit-cap-height scale factor.
    k: f32,
    /// Pen position (9-unit) added to every vertex — lets a shaped glyph carry
    /// its run offset. Zero for a standalone glyph.
    offset: [f32; 2],
    contours: Vec<Vec<[f32; 2]>>,
    cur: Vec<[f32; 2]>,
    start: [f32; 2],
    pos: [f32; 2],
}

impl OutlineFlattener {
    fn new(k: f32) -> Self {
        OutlineFlattener {
            k,
            offset: [0.0, 0.0],
            contours: Vec::new(),
            cur: Vec::new(),
            start: [0.0, 0.0],
            pos: [0.0, 0.0],
        }
    }

    fn n(&self, x: f32, y: f32) -> [f32; 2] {
        [x * self.k + self.offset[0], y * self.k + self.offset[1]]
    }

    fn flush(&mut self) {
        if self.cur.len() >= 2 {
            self.contours.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
}

impl ttf_parser::OutlineBuilder for OutlineFlattener {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush();
        let p = self.n(x, y);
        self.start = p;
        self.pos = p;
        self.cur.push(p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.n(x, y);
        self.pos = p;
        self.cur.push(p);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let p0 = self.pos;
        let c = self.n(cx, cy);
        let p = self.n(x, y);
        for i in 1..=QUAD_STEPS {
            let t = i as f32 / QUAD_STEPS as f32;
            let u = 1.0 - t;
            let bx = u * u * p0[0] + 2.0 * u * t * c[0] + t * t * p[0];
            let by = u * u * p0[1] + 2.0 * u * t * c[1] + t * t * p[1];
            self.cur.push([bx, by]);
        }
        self.pos = p;
    }

    fn curve_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        let p0 = self.pos;
        let c1 = self.n(c1x, c1y);
        let c2 = self.n(c2x, c2y);
        let p = self.n(x, y);
        for i in 1..=CUBIC_STEPS {
            let t = i as f32 / CUBIC_STEPS as f32;
            let u = 1.0 - t;
            let bx = u * u * u * p0[0]
                + 3.0 * u * u * t * c1[0]
                + 3.0 * u * t * t * c2[0]
                + t * t * t * p[0];
            let by = u * u * u * p0[1]
                + 3.0 * u * u * t * c1[1]
                + 3.0 * u * t * t * c2[1]
                + t * t * t * p[1];
            self.cur.push([bx, by]);
        }
        self.pos = p;
    }

    fn close(&mut self) {
        // Close the ring back to its start so the wire forms a loop.
        if self.cur.first().is_some_and(|f| *f != self.pos) {
            self.cur.push(self.start);
        }
        self.flush();
    }
}

// ── Hint-reliant ("tricky") fonts ───────────────────────────────────────────
//
//
// DFKai-SB, MingLiU and other early DynaLab fonts build each ideograph from
// stroke components that only the TrueType instructions move into place, so
// the raw `glyf` outline is missing strokes. FreeType calls them "tricky".
// For those fonts we run skrifa's TrueType interpreter at a large ppem and
// scale the result back to font units; every other font keeps ttf-parser.

/// ppem the interpreter hints at: large enough that grid rounding is only
/// 1/512 em, so the hinted outline stays close to the design.
const HINT_PPEM: f32 = 512.0;

/// Identifies one face without hashing its bytes. fontdb may hand out a fresh
/// buffer on every `with_face_data`, so the slice address is not stable.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FaceKey {
    len: usize,
    index: u32,
    checksum_adjustment: u32,
}

/// `Some(instance)` for a font that needs the interpreter, `None` otherwise.
type HintCache = HashMap<FaceKey, Option<Arc<skrifa::outline::HintingInstance>>>;

fn hint_cache() -> &'static Mutex<HintCache> {
    static CACHE: OnceLock<Mutex<HintCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::default()))
}

/// Hinting instance for `font`, or `None` when it renders correctly unhinted.
/// `require_interpreter` reads the name table and may checksum tables, so the
/// answer (and the instance) is cached per face.
fn hinter_for(
    font: &skrifa::FontRef,
    key: FaceKey,
) -> Option<Arc<skrifa::outline::HintingInstance>> {
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::{Engine, HintingInstance, HintingOptions, Target};
    use skrifa::MetadataProvider;

    if let Some(hit) = hint_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return hit.clone();
    }
    let outlines = font.outline_glyphs();
    let built = if outlines.require_interpreter() {
        // FreeType's recipe for tricky fonts: the bytecode interpreter in
        // monochrome mode.
        let options = HintingOptions {
            engine: Engine::Interpreter,
            target: Target::Mono,
        };
        match HintingInstance::new(
            &outlines,
            Size::new(HINT_PPEM),
            LocationRef::default(),
            options,
        ) {
            Ok(instance) => Some(Arc::new(instance)),
            Err(e) => {
                // Logged once per face (the `None` is cached): the font falls
                // back to its raw outlines, which may be missing strokes.
                log::warn!(
                    "TrueType hinting failed for a hint-reliant font; using raw outlines: {e:?}"
                );
                None
            }
        }
    } else {
        None
    };
    hint_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, built.clone());
    built
}

/// One recorded path command, already scaled to font units.
enum PathCmd {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// skrifa pen that records hinted pixel coordinates as font units, so a draw
/// that fails halfway never leaves a partial glyph in the real builder.
struct RecordingPen {
    /// Pixel → font-unit factor (`upem / HINT_PPEM`).
    k: f32,
    cmds: Vec<PathCmd>,
}

impl skrifa::outline::OutlinePen for RecordingPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cmds.push(PathCmd::Move(x * self.k, y * self.k));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.cmds.push(PathCmd::Line(x * self.k, y * self.k));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let k = self.k;
        self.cmds.push(PathCmd::Quad(cx * k, cy * k, x * k, y * k));
    }

    fn curve_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        let k = self.k;
        self.cmds.push(PathCmd::Cubic(
            c1x * k,
            c1y * k,
            c2x * k,
            c2y * k,
            x * k,
            y * k,
        ));
    }

    fn close(&mut self) {
        self.cmds.push(PathCmd::Close);
    }
}

/// Hinted outline of `gid` in font units, or `None` when the font needs no
/// interpreter (or hinting failed) and the caller should use ttf-parser.
fn hinted_outline(data: &[u8], index: u32, gid: ttf_parser::GlyphId) -> Option<Vec<PathCmd>> {
    use skrifa::outline::DrawSettings;
    use skrifa::raw::TableProvider;
    use skrifa::MetadataProvider;

    let font = skrifa::FontRef::from_index(data, index).ok()?;
    let head = font.head().ok()?;
    let key = FaceKey {
        len: data.len(),
        index,
        checksum_adjustment: head.checksum_adjustment(),
    };
    let hinter = hinter_for(&font, key)?;
    let glyph = font
        .outline_glyphs()
        .get(skrifa::GlyphId::new(gid.0 as u32))?;
    let mut pen = RecordingPen {
        k: head.units_per_em().max(1) as f32 / HINT_PPEM,
        cmds: Vec::new(),
    };
    glyph
        .draw(DrawSettings::hinted(&hinter, false), &mut pen)
        .ok()?;
    Some(pen.cmds)
}

/// Outline glyph `gid` of face `index` in `data` into `builder` (font units,
/// y-up) — the drop-in replacement for `face.outline_glyph` used everywhere in
/// this file. Hint-reliant fonts go through the TrueType interpreter first.
fn outline_glyph_into(
    data: &[u8],
    index: u32,
    face: &ttf_parser::Face,
    gid: ttf_parser::GlyphId,
    builder: &mut impl ttf_parser::OutlineBuilder,
) {
    let Some(cmds) = hinted_outline(data, index, gid) else {
        face.outline_glyph(gid, builder);
        return;
    };
    for cmd in cmds {
        match cmd {
            PathCmd::Move(x, y) => builder.move_to(x, y),
            PathCmd::Line(x, y) => builder.line_to(x, y),
            PathCmd::Quad(cx, cy, x, y) => builder.quad_to(cx, cy, x, y),
            PathCmd::Cubic(c1x, c1y, c2x, c2y, x, y) => builder.curve_to(c1x, c1y, c2x, c2y, x, y),
            PathCmd::Close => builder.close(),
        }
    }
}

// ── Cache ────────────────────────────────────────────────────────────────────

/// Two-generation cache: (current, previous). When the current generation
/// fills, it rotates into previous (dropping the older one) instead of
/// clearing outright, so a working set cycling just over the cap still hits
/// in the previous generation (measured: clear-at-cap scored 0 hits and 3x
/// slower on a cap+1 cyclic working set; two-generation hits ~95% there).
/// Retained entries are at most twice the per-generation cap, and misses
/// rebuild deterministically from face data.
type TwoGenCache<K, V> = (HashMap<K, V>, HashMap<K, V>);

/// Per-generation entry cap for the glyph caches in this file.
const GLYPH_CACHE_MAX_ENTRIES: usize = 4096;

type GlyphCache = TwoGenCache<(String, char), Option<Arc<Glyph>>>;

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
fn insert_bounded<V>(
    cache: &mut TwoGenCache<(String, char), V>,
    key: (String, char),
    value: V,
    max_entries: usize,
) -> HashMap<(String, char), V> {
    let mut evicted = HashMap::default();
    if !cache.0.contains_key(&key)
        && !cache.1.contains_key(&key)
        && cache.0.len() >= max_entries
    {
        evicted = std::mem::replace(&mut cache.1, std::mem::take(&mut cache.0));
    }
    cache.0.insert(key, value);
    evicted
}

/// Borrowed `(family, char)` lookup key for the glyph caches below, so a
/// cache hit does not allocate the key `String` (the `ShapeKeyLookup`
/// pattern proven in this file for `(String, String)` keys).
trait GlyphKeyLookup {
    fn as_pair(&self) -> (&str, char);
}

impl GlyphKeyLookup for (String, char) {
    fn as_pair(&self) -> (&str, char) {
        (self.0.as_str(), self.1)
    }
}

impl GlyphKeyLookup for (&str, char) {
    fn as_pair(&self) -> (&str, char) {
        *self
    }
}

impl<'a> std::borrow::Borrow<dyn GlyphKeyLookup + 'a> for (String, char) {
    fn borrow(&self) -> &(dyn GlyphKeyLookup + 'a) {
        self
    }
}

impl PartialEq for dyn GlyphKeyLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_pair() == other.as_pair()
    }
}

impl Eq for dyn GlyphKeyLookup + '_ {}

impl std::hash::Hash for dyn GlyphKeyLookup + '_ {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_pair().hash(state);
    }
}

fn cache() -> &'static Mutex<GlyphCache> {
    static CACHE: OnceLock<Mutex<GlyphCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new((HashMap::default(), HashMap::default())))
}

/// Em-normalized outline for one character of a system font family. Returns
/// `None` if the family is not installed or the glyph is missing. Result is
/// cached per `(family, char)`.
pub fn glyph(family: &str, ch: char) -> Option<Arc<Glyph>> {
    let lookup: &dyn GlyphKeyLookup = &(family, ch);
    if let Some(hit) = bounded_get(&cache().lock().unwrap_or_else(|e| e.into_inner()), lookup) {
        return hit.clone();
    }

    let built = sysfont::with_face_data(family, |data, index| {
        let face = ttf_parser::Face::parse(data, index).ok()?;
        let gid = glyph_id(&face, ch)?;
        let k = family_scale(family, &face);

        let advance = face.glyph_hor_advance(gid).unwrap_or(0) as f32 * k;
        let mut fl = OutlineFlattener::new(k);
        // A glyph with no outline (e.g. space) still has a valid advance.
        outline_glyph_into(data, index, &face, gid, &mut fl);
        fl.flush();
        let fill_tris = triangulate_contours(&fl.contours);

        Some(Arc::new(Glyph {
            strokes: fl.contours,
            advance,
            fill_tris,
        }))
    })
    .flatten();

    let evicted = {
        let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
        insert_bounded(
            &mut cache,
            (family.to_string(), ch),
            built.clone(),
            GLYPH_CACHE_MAX_ENTRIES,
        )
    };
    drop(evicted);
    built
}

/// Font-unit → 9-unit-em-box factor: the whole em square maps onto the text
/// height. This is how an SHX big font (`chineset.shx`, `hztxt.shx`, …)
/// sizes its ideographs — a CJK glyph is as tall as the text height and one
/// text height wide — so a TrueType glyph standing in for a missing big-font
/// glyph must use the same box, not the Latin cap height. Cap-height scaling
/// makes ideographs ~1.3–1.5× too big (1 em ≈ 1.3–1.5 cap heights in CJK
/// fonts), so every line of substituted Chinese text ran past its frame.
#[cfg(not(target_arch = "wasm32"))]
fn em_scale(face: &ttf_parser::Face) -> f32 {
    CAP_UNITS / face.units_per_em().max(1) as f32
}

/// Ideographic / full-width characters: the ones a big font would supply and
/// that sit on an em box rather than the Latin cap height.
pub fn is_full_width(ch: char) -> bool {
    matches!(
        ch as u32,
        0x1100..=0x11FF       // Hangul Jamo
        | 0x2E80..=0x2FDF     // CJK / Kangxi radicals
        | 0x2FF0..=0x303F     // ideographic description, CJK symbols & punctuation
        | 0x3040..=0x30FF     // Hiragana, Katakana
        | 0x3100..=0x312F     // Bopomofo
        | 0x3130..=0x318F     // Hangul compatibility Jamo
        | 0x3190..=0x31FF     // Kanbun, Bopomofo ext., CJK strokes, Katakana ext.
        | 0x3200..=0x33FF     // enclosed CJK, CJK compatibility
        | 0x3400..=0x4DBF     // CJK ext. A
        | 0x4E00..=0x9FFF     // CJK unified ideographs
        | 0xA960..=0xA97F     // Hangul Jamo ext. A
        | 0xAC00..=0xD7FF     // Hangul syllables, Jamo ext. B
        | 0xF900..=0xFAFF     // CJK compatibility ideographs
        | 0xFE30..=0xFE4F     // CJK compatibility forms
        | 0xFF01..=0xFF60     // full-width ASCII variants
        | 0xFFE0..=0xFFE6     // full-width symbols
        | 0x20000..=0x3FFFF   // CJK ext. B–H
    )
}

/// Font-unit → 9-unit-cap-height factor for a parsed face (see
/// [`capital_units`]).
fn cap_scale(face: &ttf_parser::Face) -> f32 {
    CAP_UNITS / capital_units(face)
}

/// [`cap_scale`] for the face of `family` (see [`family_capital_units`]).
fn family_scale(family: &str, face: &ttf_parser::Face) -> f32 {
    CAP_UNITS / family_capital_units(family, face)
}

/// The units of `face`, the installed face of `family`, that a text height
/// spans: [`capital_units`] of the face itself, or of the font it stands in
/// for with the same widths, which then keep to the drawing.
pub fn family_capital_units(family: &str, face: &ttf_parser::Face) -> f32 {
    match sysfont::stands_for(family) {
        Some(original) => {
            let (_, bold, italic) = sysfont::split_style(family);
            original.capital_ratio(bold, italic) * face.units_per_em() as f32
        }
        None => capital_units(face),
    }
}

/// The glyph of `ch`. A symbol font maps its characters at U+F000 + code
/// (the Symbol font's bullet `·` is U+F0B7), so a character of the first 256
/// codes it has not at its own code is looked up there — only in a symbol
/// cmap (Windows platform, symbol encoding): other faces may keep unrelated
/// glyphs in that private-use range (CJK in Apple SD Gothic Neo, #3643).
pub fn glyph_id(face: &ttf_parser::Face, ch: char) -> Option<ttf_parser::GlyphId> {
    face.glyph_index(ch).or_else(|| {
        let code = u32::from(ch);
        (code <= 0xFF).then_some(())?;
        face.tables()
            .cmap?
            .subtables
            .into_iter()
            .filter(|table| {
                table.platform_id == ttf_parser::PlatformId::Windows && table.encoding_id == 0
            })
            .find_map(|table| table.glyph_index(0xF000 + code))
    })
}

/// The font units a TrueType text height spans, as the reference measures
/// it: the top of the capital A's box (Times New Roman's apex rises above
/// its OS/2 cap height, MS Gothic's box above its outline), else the OS/2
/// cap height, else 0.7 em. A symbol font's A sits at U+F041.
pub fn capital_units(face: &ttf_parser::Face) -> f32 {
    face.glyph_index('A')
        .or_else(|| {
            face.tables()
                .cmap?
                .subtables
                .into_iter()
                .find_map(|table| table.glyph_index(0xF041))
        })
        .and_then(|id| face.glyph_bounding_box(id))
        .map(|bounds| f32::from(bounds.y_max))
        .filter(|height| *height > 0.0)
        .or_else(|| face.capital_height().filter(|&c| c > 0).map(f32::from))
        .unwrap_or(0.7 * face.units_per_em() as f32)
}

/// Shaping without pair kerning or optional ligatures: the reference sets
/// TrueType TEXT and MTEXT from each character's own glyph and advance
/// (`fi` stays an f and an i).
fn unkerned() -> cosmic_text::FontFeatures {
    let mut features = cosmic_text::FontFeatures::new();
    features.disable(cosmic_text::FeatureTag::KERNING);
    features.disable(cosmic_text::FeatureTag::STANDARD_LIGATURES);
    features.disable(cosmic_text::FeatureTag::CONTEXTUAL_LIGATURES);
    features
}

/// The face's descender depth over its cap height (see [`cap_scale`]).
pub fn descent_ratio(family: &str) -> Option<f32> {
    sysfont::with_face_data(family, |data, index| {
        let face = ttf_parser::Face::parse(data, index).ok()?;
        let depth = (face.descender() as f32).abs() * family_scale(family, &face) / CAP_UNITS;
        (depth > 0.0).then_some(depth)
    })
    .flatten()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg(not(target_arch = "wasm32"))]
struct GlyphTopologyKey {
    font: cosmic_text::fontdb::ID,
    weight: u16,
    face_index: u32,
    glyph: u16,
    scale: u32,
}

#[derive(Clone)]
#[cfg(not(target_arch = "wasm32"))]
struct CachedTopology {
    pt_count: usize,
    indices: Option<Arc<[u32]>>,
}

#[cfg(not(target_arch = "wasm32"))]
fn glyph_topology_cache() -> &'static Mutex<LruCache<GlyphTopologyKey, CachedTopology>> {
    static CACHE: OnceLock<Mutex<LruCache<GlyphTopologyKey, CachedTopology>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(LruCache::new(
            NonZeroUsize::new(4096).expect("nonzero cache capacity"),
        ))
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn contour_point_count(contours: &[Vec<[f32; 2]>]) -> usize {
    contours
        .iter()
        .filter(|c| c.len() >= 3)
        .map(|c| c.len())
        .sum()
}

#[cfg(not(target_arch = "wasm32"))]
fn triangulate_contours_cached(key: GlyphTopologyKey, contours: &[Vec<[f32; 2]>]) -> Vec<[f32; 2]> {
    if contours.is_empty() {
        return Vec::new();
    }
    let pt_count = contour_point_count(contours);
    if pt_count == 0 {
        return Vec::new();
    }

    if let Some(cached) = glyph_topology_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        match cached.indices {
            None => return triangulate_contours(contours),
            Some(indices) if cached.pt_count == pt_count => {
                thread_local! {
                    static FLAT_PTS: std::cell::RefCell<Vec<[f32; 2]>> =
                        const { std::cell::RefCell::new(Vec::new()) };
                }
                return FLAT_PTS.with(|cell| {
                    let mut flat = cell.borrow_mut();
                    flat.clear();
                    flat.reserve(pt_count);
                    for c in contours {
                        if c.len() >= 3 {
                            flat.extend_from_slice(c);
                        }
                    }
                    let mut tris = Vec::with_capacity(indices.len());
                    for &idx in indices.iter() {
                        tris.push(flat[idx as usize]);
                    }
                    tris
                });
            }
            Some(_) => {}
        }
    }

    let mut builder = Path::builder();
    for contour in contours {
        if contour.len() < 3 {
            continue;
        }
        builder.begin(point(contour[0][0], contour[0][1]));
        for p in &contour[1..] {
            builder.line_to(point(p[0], p[1]));
        }
        builder.end(true);
    }
    let path = builder.build();

    thread_local! {
        static TESS_SCRATCH: std::cell::RefCell<(
            FillTessellator,
            VertexBuffers<[f32; 2], u32>,
            Vec<[u32; 2]>,
            Vec<u32>,
        )> = std::cell::RefCell::new((
            FillTessellator::new(),
            VertexBuffers::new(),
            Vec::new(),
            Vec::new(),
        ));
    }

    let (tris, topo) = TESS_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let (tessellator, geometry, flat_bits, vert_to_flat) = &mut *scratch;
        geometry.clear();
        if tessellator
            .tessellate_path(
                &path,
                &FillOptions::default().with_fill_rule(FillRule::NonZero),
                &mut BuffersBuilder::new(geometry, |vertex: FillVertex| {
                    vertex.position().to_array()
                }),
            )
            .is_err()
        {
            return (Vec::new(), None);
        }

        let mut tris = Vec::with_capacity(geometry.indices.len());
        for &idx in &geometry.indices {
            if let Some(&p) = geometry.vertices.get(idx as usize) {
                tris.push(p);
            }
        }

        let mut topo_indices: Option<Arc<[u32]>> = None;
        if geometry.vertices.len() <= pt_count {
            flat_bits.clear();
            flat_bits.reserve(pt_count);
            for c in contours {
                if c.len() >= 3 {
                    for &[x, y] in c {
                        flat_bits.push([x.to_bits(), y.to_bits()]);
                    }
                }
            }
            vert_to_flat.clear();
            vert_to_flat.reserve(geometry.vertices.len());
            let mut all_matched = true;
            for &[vx, vy] in &geometry.vertices {
                let target = [vx.to_bits(), vy.to_bits()];
                if let Some(pos) = flat_bits.iter().position(|&b| b == target) {
                    vert_to_flat.push(pos as u32);
                } else {
                    all_matched = false;
                    break;
                }
            }
            if all_matched {
                let mapped: Vec<u32> = geometry
                    .indices
                    .iter()
                    .map(|&idx| vert_to_flat[idx as usize])
                    .collect();
                topo_indices = Some(Arc::from(mapped));
            }
        }

        (
            tris,
            Some(CachedTopology {
                pt_count,
                indices: topo_indices,
            }),
        )
    });

    if let Some(cached) = topo {
        glyph_topology_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .put(key, cached);
    }
    tris
}

fn triangulate_contours(contours: &[Vec<[f32; 2]>]) -> Vec<[f32; 2]> {
    if contours.is_empty() {
        return Vec::new();
    }

    let mut builder = Path::builder();
    for contour in contours {
        if contour.len() < 3 {
            continue;
        }
        builder.begin(point(contour[0][0], contour[0][1]));
        for p in &contour[1..] {
            builder.line_to(point(p[0], p[1]));
        }
        builder.end(true);
    }
    let path = builder.build();

    thread_local! {
        static TESS_SCRATCH: std::cell::RefCell<(FillTessellator, VertexBuffers<[f32; 2], u32>)> =
            std::cell::RefCell::new((FillTessellator::new(), VertexBuffers::new()));
    }

    TESS_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let (tessellator, geometry) = &mut *scratch;
        geometry.clear();
        // TrueType outlines use the nonzero winding rule; lyon's default even-odd
        // rule mis-fills glyphs whose contours overlap. On a tessellation failure
        // the glyph falls back to an empty fill silently — per-glyph logging would
        // otherwise spam stderr once per character for a malformed font.
        if tessellator
            .tessellate_path(
                &path,
                &FillOptions::default().with_fill_rule(FillRule::NonZero),
                &mut BuffersBuilder::new(geometry, |vertex: FillVertex| {
                    vertex.position().to_array()
                }),
            )
            .is_err()
        {
            return Vec::new();
        }

        let mut tris = Vec::with_capacity(geometry.indices.len());
        for &idx in &geometry.indices {
            if let Some(&p) = geometry.vertices.get(idx as usize) {
                tris.push(p);
            }
        }
        tris
    })
}

// ── Glyph source (for exporters that embed the font) ─────────────────────────

/// One font file's bytes, shared by every glyph taken from it.
#[derive(Debug)]
pub struct FontBlob {
    /// The whole font file (a collection keeps all its faces).
    pub data: Vec<u8>,
    /// Face index within `data` (0 for a plain .ttf/.otf).
    pub index: u32,
    /// Stable identity: byte length, face index, `head.checkSumAdjustment`.
    pub id: (usize, u32, u32),
}

/// The TrueType face and glyph a filled glyph was outlined from.
///
/// The PDF exporter embeds `font` and draws the glyph as text instead of
/// filling the tessellated outline: a glyph of a stroke-heavy CJK face
/// (DFKai-SB) tessellates into hundreds of triangles, so a text-heavy sheet
/// exported as hundreds of megabytes that viewers crawl through.
#[derive(Clone, Debug)]
pub struct GlyphSource {
    pub font: Arc<FontBlob>,
    pub gid: u16,
    /// Font-unit -> 9-unit factor the outline was normalised with
    /// ([`cap_scale`] or [`em_scale`]) -- the exporter needs it to place the
    /// embedded glyph exactly over the outline's tile.
    pub k: f32,
    pub units_per_em: u16,
}

#[cfg(not(target_arch = "wasm32"))]
fn face_key(data: &[u8], index: u32) -> Option<FaceKey> {
    use skrifa::raw::TableProvider;
    let font = skrifa::FontRef::from_index(data, index).ok()?;
    let head = font.head().ok()?;
    Some(FaceKey {
        len: data.len(),
        index,
        checksum_adjustment: head.checksum_adjustment(),
    })
}

/// Copy each font file once per process, bounded by LRU capacity.
#[cfg(not(target_arch = "wasm32"))]
fn blob_for(data: &[u8], index: u32) -> Option<Arc<FontBlob>> {
    const MAX_FONT_BLOBS: usize = 128;
    static BLOBS: OnceLock<Mutex<LruCache<FaceKey, Arc<FontBlob>>>> = OnceLock::new();
    let key = face_key(data, index)?;
    let mut blobs = BLOBS
        .get_or_init(|| {
            Mutex::new(LruCache::new(
                NonZeroUsize::new(MAX_FONT_BLOBS).unwrap_or(NonZeroUsize::MIN),
            ))
        })
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = blobs.get(&key) {
        return Some(Arc::clone(existing));
    }
    let blob = Arc::new(FontBlob {
        data: data.to_vec(),
        index,
        id: (key.len, key.index, key.checksum_adjustment),
    });
    blobs.put(key, Arc::clone(&blob));
    Some(blob)
}

#[cfg(not(target_arch = "wasm32"))]
fn source_for(
    data: &[u8],
    index: u32,
    face: &ttf_parser::Face,
    gid: ttf_parser::GlyphId,
    k: f32,
) -> Option<GlyphSource> {
    Some(GlyphSource {
        font: blob_for(data, index)?,
        gid: gid.0,
        k,
        units_per_em: face.units_per_em(),
    })
}

/// Source of [`glyph`]`(family, ch)`: same face, same glyph, same scale.
/// Cached per `(family, char)`, like the glyph itself.
#[cfg(not(target_arch = "wasm32"))]
pub fn glyph_source(family: &str, ch: char) -> Option<GlyphSource> {
    type SourceCache = TwoGenCache<(String, char), Option<GlyphSource>>;
    static CACHE: OnceLock<Mutex<SourceCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new((HashMap::default(), HashMap::default())));
    let lookup: &dyn GlyphKeyLookup = &(family, ch);
    if let Some(hit) = bounded_get(&cache.lock().unwrap_or_else(|e| e.into_inner()), lookup) {
        return hit.clone();
    }
    let built = sysfont::with_face_data(family, |data, index| {
        let face = ttf_parser::Face::parse(data, index).ok()?;
        let gid = glyph_id(&face, ch)?;
        source_for(data, index, &face, gid, family_scale(family, &face))
    })
    .flatten();
    let evicted = {
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        insert_bounded(
            &mut cache,
            (family.to_string(), ch),
            built.clone(),
            GLYPH_CACHE_MAX_ENTRIES,
        )
    };
    drop(evicted);
    built
}

/// Source of [`fallback_glyph`]`(ch)`: the face the fallback search settles on.
/// Cached per character, like the glyph itself.
#[cfg(not(target_arch = "wasm32"))]
pub fn fallback_source(ch: char) -> Option<GlyphSource> {
    static CACHE: OnceLock<Mutex<HashMap<char, Option<GlyphSource>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::default()));
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&ch) {
        return hit.clone();
    }
    let built = pick_fallback(ch, true).and_then(|(_, source)| source);
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(ch, built.clone());
    built
}

// ── Shaping ────────────────────────────────────────────────────────────────

/// One shaped glyph, positioned within its run. Strokes are in 9-unit space and
/// already carry the glyph's pen position (cumulative advance + shaping offset),
/// so the caller only applies the run's own transform.
pub struct PlacedGlyph {
    pub strokes: Vec<Vec<[f32; 2]>>,
    pub fill_tris: Vec<[f32; 2]>,
}

/// Native runs share positioned geometry; web runs retain inline ownership.
#[cfg(not(target_arch = "wasm32"))]
pub type RunGlyph = Arc<PlacedGlyph>;
/// Web font databases are per-run, so their glyphs are not shared globally.
#[cfg(target_arch = "wasm32")]
pub type RunGlyph = PlacedGlyph;

/// A fully shaped run.
pub struct ShapedRun {
    pub glyphs: Vec<RunGlyph>,
    /// Total pen advance of the run (9-unit).
    pub advance: f32,
    /// Every laid-out glyph (blank ones too) as the byte range of the text it
    /// shows and its visual [left, right] pen cell, 9-unit.
    pub cells: Vec<(usize, usize, f32, f32)>,
}

// Native shaping uses one process-wide FontSystem, so its face IDs remain
// meaningful between runs. Web creates a fresh database per run and must not
// share by those IDs across databases.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PositionedGlyphKey {
    font: fontdb::ID,
    weight: u16,
    face_index: u32,
    glyph: u16,
    scale: u32,
    x: u32,
    y: u32,
}

#[cfg(not(target_arch = "wasm32"))]
struct PositionedGlyphCache {
    entries: LruCache<PositionedGlyphKey, (Arc<PlacedGlyph>, usize)>,
    bytes: usize,
    max_bytes: usize,
}

#[cfg(not(target_arch = "wasm32"))]
impl PositionedGlyphCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: LruCache::new(NonZeroUsize::new(max_entries).expect("nonzero cache capacity")),
            bytes: 0,
            max_bytes,
        }
    }

    fn get(&mut self, key: &PositionedGlyphKey) -> Option<Arc<PlacedGlyph>> {
        self.entries.get(key).map(|(glyph, _)| glyph.clone())
    }

    fn insert(&mut self, key: PositionedGlyphKey, glyph: Arc<PlacedGlyph>) {
        use std::mem::size_of;
        let bytes = glyph.strokes.iter().fold(
            size_of::<PositionedGlyphKey>()
                .saturating_add(size_of::<PlacedGlyph>())
                .saturating_add(2 * size_of::<usize>())
                .saturating_add(
                    glyph
                        .strokes
                        .capacity()
                        .saturating_mul(size_of::<Vec<[f32; 2]>>()),
                )
                .saturating_add(
                    glyph
                        .fill_tris
                        .capacity()
                        .saturating_mul(size_of::<[f32; 2]>()),
                ),
            |total, contour| {
                total.saturating_add(contour.capacity().saturating_mul(size_of::<[f32; 2]>()))
            },
        );
        if bytes > self.max_bytes {
            return;
        }
        if let Some((_, old_bytes)) = self.entries.pop(&key) {
            self.bytes -= old_bytes;
        }
        while self.bytes > self.max_bytes - bytes {
            let Some((_, (_, old_bytes))) = self.entries.pop_lru() else {
                break;
            };
            self.bytes -= old_bytes;
        }
        if let Some((_, (_, old_bytes))) = self.entries.push(key, (glyph, bytes)) {
            self.bytes -= old_bytes;
        }
        self.bytes += bytes;
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn positioned_glyph_cache() -> &'static Mutex<PositionedGlyphCache> {
    static CACHE: OnceLock<Mutex<PositionedGlyphCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(PositionedGlyphCache::new(4096, 8 * 1024 * 1024)))
}

/// Each character's visual [left, right] cell (9-unit) in logical order:
/// the cell of the glyph that shows it; a glyph showing several characters
/// shares its cell among them in reading order.
pub fn char_cells(run: &ShapedRun, text: &str) -> Vec<(f32, f32)> {
    text.char_indices()
        .map(|(byte, _)| {
            let Some(&(start, end, x0, x1)) = run
                .cells
                .iter()
                .find(|(start, end, _, _)| (*start..(*end).max(start + 1)).contains(&byte))
            else {
                return (0.0, 0.0);
            };
            let chars: Vec<usize> = text[start..end.min(text.len())]
                .char_indices()
                .map(|(i, _)| start + i)
                .collect();
            let (n, k) = (
                chars.len().max(1),
                chars.iter().position(|&b| b == byte).unwrap_or(0),
            );
            let rtl = text[start..end.min(text.len())]
                .chars()
                .any(is_rtl_char);
            let slot = (x1 - x0) / n as f32;
            let k = if rtl { n - 1 - k } else { k };
            (x0 + slot * k as f32, x0 + slot * (k + 1) as f32)
        })
        .collect()
}

/// Left-to-right mark, shaped ahead of every run so its base direction is
/// left to right; layout also uses it to close a right-to-left run.
pub const LRM: char = '\u{200E}';

/// Whether `c` is written right to left (a right-to-left letter or mark, or
/// one of the embedding/isolate controls). The text layout in `entities`
/// re-exports this.
pub fn is_rtl_char(c: char) -> bool {
    matches!(
        unicode_bidi::bidi_class(c),
        unicode_bidi::BidiClass::R
            | unicode_bidi::BidiClass::AL
            | unicode_bidi::BidiClass::RLE
            | unicode_bidi::BidiClass::RLO
            | unicode_bidi::BidiClass::RLI
    )
}

// A shaped run owns positioned copies of every outline and fill triangle. A
// drawing with thousands of distinct strings can otherwise retain those copies
// for the entire process lifetime, even after its document has closed.
const SHAPE_CACHE_MAX_ENTRIES: usize = 2048;
const SHAPE_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ShapeKey(String, String);

trait ShapeKeyLookup {
    fn as_pair(&self) -> (&str, &str);
}

impl ShapeKeyLookup for ShapeKey {
    fn as_pair(&self) -> (&str, &str) {
        (&self.0, &self.1)
    }
}

impl ShapeKeyLookup for (&str, &str) {
    fn as_pair(&self) -> (&str, &str) {
        *self
    }
}

impl<'a> std::borrow::Borrow<dyn ShapeKeyLookup + 'a> for ShapeKey {
    fn borrow(&self) -> &(dyn ShapeKeyLookup + 'a) {
        self
    }
}

impl PartialEq for dyn ShapeKeyLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_pair() == other.as_pair()
    }
}

impl Eq for dyn ShapeKeyLookup + '_ {}

impl std::hash::Hash for dyn ShapeKeyLookup + '_ {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_pair().hash(state);
    }
}

struct CachedShape {
    value: Option<Arc<ShapedRun>>,
    estimated_bytes: usize,
}

struct ShapeCache {
    entries: LruCache<ShapeKey, CachedShape>,
    estimated_bytes: usize,
    max_bytes: usize,
}

impl ShapeCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: LruCache::new(NonZeroUsize::new(max_entries).expect("nonzero cache capacity")),
            estimated_bytes: 0,
            max_bytes,
        }
    }

    fn get(&mut self, family: &str, text: &str) -> Option<Option<Arc<ShapedRun>>> {
        let lookup: &dyn ShapeKeyLookup = &(family, text);
        self.entries.get(lookup).map(|entry| entry.value.clone())
    }

    fn insert(&mut self, key: ShapeKey, value: Option<Arc<ShapedRun>>) {
        let bytes = estimated_shape_bytes(&key, &value);
        if bytes > self.max_bytes {
            return;
        }
        if let Some(old) = self.entries.pop(&key) {
            self.estimated_bytes -= old.estimated_bytes;
        }
        while self.estimated_bytes > self.max_bytes - bytes {
            let Some((_, old)) = self.entries.pop_lru() else {
                break;
            };
            self.estimated_bytes -= old.estimated_bytes;
        }
        if let Some((_, old)) = self.entries.push(
            key,
            CachedShape {
                value,
                estimated_bytes: bytes,
            },
        ) {
            self.estimated_bytes -= old.estimated_bytes;
        }
        self.estimated_bytes += bytes;
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.estimated_bytes = 0;
    }
}

/// Estimate owned capacity, including keys and positioned outlines. Allocator
/// bookkeeping and the cache's hash table are not included; the entry limit
/// independently bounds its per-entry bookkeeping.
fn estimated_shape_bytes(key: &ShapeKey, value: &Option<Arc<ShapedRun>>) -> usize {
    use std::mem::size_of;
    let mut bytes = size_of::<ShapeKey>()
        .saturating_add(size_of::<CachedShape>())
        .saturating_add(key.0.capacity())
        .saturating_add(key.1.capacity());
    if let Some(run) = value {
        bytes = bytes
            .saturating_add(size_of::<ShapedRun>())
            .saturating_add(2 * size_of::<usize>())
            .saturating_add(run.glyphs.capacity().saturating_mul(size_of::<RunGlyph>()))
            .saturating_add(
                run.cells
                    .capacity()
                    .saturating_mul(size_of::<(usize, usize, f32, f32)>()),
            );
        // Charge every referenced outline in full. Shared glyphs are therefore
        // conservatively overcounted, keeping the run cache's bound safe.
        for glyph in &run.glyphs {
            #[cfg(not(target_arch = "wasm32"))]
            {
                bytes = bytes
                    .saturating_add(size_of::<PlacedGlyph>())
                    .saturating_add(2 * size_of::<usize>());
            }
            bytes = bytes
                .saturating_add(
                    glyph
                        .strokes
                        .capacity()
                        .saturating_mul(size_of::<Vec<[f32; 2]>>()),
                )
                .saturating_add(
                    glyph
                        .fill_tris
                        .capacity()
                        .saturating_mul(size_of::<[f32; 2]>()),
                );
            for contour in &glyph.strokes {
                bytes =
                    bytes.saturating_add(contour.capacity().saturating_mul(size_of::<[f32; 2]>()));
            }
        }
    }
    bytes
}

fn shape_cache() -> &'static Mutex<ShapeCache> {
    static CACHE: OnceLock<Mutex<ShapeCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(ShapeCache::new(
            SHAPE_CACHE_MAX_ENTRIES,
            SHAPE_CACHE_MAX_BYTES,
        ))
    })
}

#[cfg(test)]
mod shape_cache_tests {
    use super::*;

    fn key(text: &str) -> ShapeKey {
        ShapeKey("Arial".into(), text.into())
    }

    fn run() -> Arc<ShapedRun> {
        Arc::new(ShapedRun {
            glyphs: vec![PlacedGlyph {
                strokes: vec![vec![[1.0, 2.0], [3.0, 4.0]]],
                fill_tris: vec![[5.0, 6.0]],
            }
            .into()],
            advance: 12.0,
            cells: vec![(0, 1, 0.0, 12.0)],
        })
    }

    #[test]
    fn evicts_the_least_recently_used_entry_and_keeps_borrowed_runs_alive() {
        let mut cache = ShapeCache::new(2, usize::MAX);
        let first = run();
        cache.insert(key("a"), Some(first.clone()));
        cache.insert(key("b"), Some(run()));
        assert!(Arc::ptr_eq(
            &cache.get("Arial", "a").unwrap().unwrap(),
            &first
        ));
        cache.insert(key("c"), Some(run()));
        assert!(cache.get("Arial", "b").is_none());
        assert!(cache.get("Arial", "a").is_some());
        assert!(cache.get("Arial", "c").is_some());
        assert_eq!(first.glyphs[0].strokes[0][0], [1.0, 2.0]);
    }

    #[test]
    fn byte_budget_evicts_and_replacement_keeps_accounting_correct() {
        let value = Some(run());
        let bytes = estimated_shape_bytes(&key("a"), &value);
        let mut cache = ShapeCache::new(10, bytes * 2);
        cache.insert(key("a"), value.clone());
        cache.insert(key("b"), value.clone());
        cache.insert(key("c"), value);
        assert!(cache.get("Arial", "a").is_none());
        assert!(cache.estimated_bytes <= bytes * 2);
        cache.insert(key("c"), None);
        assert!(matches!(cache.get("Arial", "c"), Some(None)));
        let expected: usize = cache
            .entries
            .iter()
            .map(|(_, item)| item.estimated_bytes)
            .sum();
        assert_eq!(cache.estimated_bytes, expected);
        cache.clear();
        assert_eq!(cache.estimated_bytes, 0);
        assert!(cache.get("Arial", "c").is_none());
    }

    #[test]
    fn oversized_run_is_not_retained() {
        let value = Some(run());
        let bytes = estimated_shape_bytes(&key("a"), &value);
        let mut cache = ShapeCache::new(2, bytes - 1);
        cache.insert(key("a"), value);
        assert!(cache.get("Arial", "a").is_none());
        assert_eq!(cache.estimated_bytes, 0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn positioned_glyph_cache_shares_exact_keys_and_evicts_safely() {
        let mut cache = PositionedGlyphCache::new(2, usize::MAX);
        let first_key = PositionedGlyphKey {
            font: fontdb::ID::dummy(),
            weight: 400,
            face_index: 0,
            glyph: 1,
            scale: 1.0_f32.to_bits(),
            x: 0.0_f32.to_bits(),
            y: 0.0_f32.to_bits(),
        };
        let mut other_key = first_key;
        other_key.x = 1.0_f32.to_bits();
        let mut third_key = first_key;
        third_key.glyph = 2;
        let first = run().glyphs[0].clone();
        cache.insert(first_key, first.clone());
        assert!(Arc::ptr_eq(&cache.get(&first_key).unwrap(), &first));
        assert!(cache.get(&other_key).is_none());
        cache.insert(other_key, run().glyphs[0].clone());
        assert!(cache.get(&first_key).is_some());
        cache.insert(third_key, run().glyphs[0].clone());
        assert!(cache.get(&other_key).is_none());
        assert!(cache.get(&first_key).is_some());
        cache.clear();
        assert_eq!(cache.bytes, 0);
        assert_eq!(first.strokes[0][0], [1.0, 2.0]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn positioned_glyph_cache_rejects_oversized_outlines() {
        let mut cache = PositionedGlyphCache::new(1, 1);
        let key = PositionedGlyphKey {
            font: fontdb::ID::dummy(),
            weight: 400,
            face_index: 0,
            glyph: 1,
            scale: 0,
            x: 0,
            y: 0,
        };
        cache.insert(key, run().glyphs[0].clone());
        assert!(cache.get(&key).is_none());
        assert_eq!(cache.bytes, 0);
    }
}

/// Pixel font size the layout runs at. Positions and outlines are normalized
/// out of pixel space afterwards, so the exact value only affects rounding.
#[allow(dead_code)]
const SHAPE_FS: f32 = 1000.0;

#[cfg(not(target_arch = "wasm32"))]
fn pending_shaper_bytes() -> &'static Mutex<Vec<Vec<u8>>> {
    static PENDING: OnceLock<Mutex<Vec<Vec<u8>>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(Vec::new()))
}

#[cfg(not(target_arch = "wasm32"))]
fn pending_shaper_dirs() -> &'static Mutex<Vec<std::path::PathBuf>> {
    static PENDING: OnceLock<Mutex<Vec<std::path::PathBuf>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(Vec::new()))
}

#[cfg(not(target_arch = "wasm32"))]
fn font_system_cell() -> &'static OnceLock<Mutex<cosmic_text::FontSystem>> {
    static FS: OnceLock<Mutex<cosmic_text::FontSystem>> = OnceLock::new();
    &FS
}

/// Register dynamically loaded font bytes with the desktop shaper's database.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn register_shaper_font_bytes(bytes: Vec<u8>) {
    if let Some(fs) = font_system_cell().get() {
        fs.lock()
            .unwrap_or_else(|e| e.into_inner())
            .db_mut()
            .load_font_data(bytes);
    } else {
        let mut pending = pending_shaper_bytes()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if pending.len() < 64 {
            pending.push(bytes);
        }
    }
}

/// Load a font folder (with its subfolders), or one font file: a drawing's
/// own font is loaded alone, never the folder it sits in (#4852).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_font_path(db: &mut fontdb::Database, path: &std::path::Path) {
    if path.is_file() {
        let _ = db.load_font_file(path);
    } else {
        db.load_fonts_dir(path);
    }
}

/// Register drawing-relative font folders and files with the desktop shaper's database.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn register_shaper_font_dirs(dirs: &[std::path::PathBuf]) {
    if dirs.is_empty() {
        return;
    }
    if let Some(fs) = font_system_cell().get() {
        let mut guard = fs.lock().unwrap_or_else(|e| e.into_inner());
        let db = guard.db_mut();
        for dir in dirs {
            load_font_path(db, dir);
        }
    } else {
        let mut pending = pending_shaper_dirs()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for dir in dirs {
            if pending.len() < 64 && !pending.contains(dir) {
                pending.push(dir.clone());
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn shape_scratch() -> &'static Mutex<Option<(cosmic_text::Buffer, String)>> {
    static SHAPE_SCRATCH: OnceLock<Mutex<Option<(cosmic_text::Buffer, String)>>> = OnceLock::new();
    SHAPE_SCRATCH.get_or_init(|| Mutex::new(None))
}

/// Shared cosmic-text layout engine, loaded once with the system fonts. Held
/// behind a mutex because `set_text`/`shape` need `&mut FontSystem`.
///
/// Native only: on the web there are no system fonts, so cosmic-text would
/// panic with "no default font found" — the shaping / fallback paths are
/// disabled there instead (LFF stroke fonts still render).
#[cfg(not(target_arch = "wasm32"))]
fn font_system() -> &'static Mutex<cosmic_text::FontSystem> {
    font_system_cell().get_or_init(|| {
        let mut fs = crate::text::sysfont::new_font_system();
        let queued_bytes = {
            let mut guard = pending_shaper_bytes()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *guard)
        };
        let queued_dirs = {
            let mut guard = pending_shaper_dirs()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *guard)
        };
        for bytes in queued_bytes {
            fs.db_mut().load_font_data(bytes);
        }
        for dir in queued_dirs {
            load_font_path(fs.db_mut(), &dir);
        }
        Mutex::new(fs)
    })
}

/// Lay out and shape `text` in `family` with cosmic-text — ligatures, Arabic
/// joining, kerning, bidi reordering, and automatic font fallback (a glyph the
/// chosen family lacks is taken from another installed font). Each resulting
/// glyph is outlined from its *resolved* font and normalized into 9-unit
/// cap-height space (cap height of the primary family). Cached per
/// `(family, text)`; `None` for a non-system family.
pub fn shape_run(family: &str, text: &str) -> Option<Arc<ShapedRun>> {
    if text.is_empty() {
        return None;
    }
    if let Some(hit) = shape_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(family, text)
    {
        return hit;
    }

    let built = build_shaped(family, text).map(Arc::new);
    shape_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            ShapeKey(family.to_string(), text.to_string()),
            built.clone(),
        );
    built
}

type FallbackCache = HashMap<char, Option<Arc<Glyph>>>;

fn fallback_cache() -> &'static Mutex<FallbackCache> {
    static CACHE: OnceLock<Mutex<FallbackCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::default()))
}

/// Last-resort glyph for a character missing from a stroke (LFF) font: let
/// cosmic-text pick whichever installed font covers it, then outline it from
/// that font normalized to 9-unit cap height. Returns `None` if no system font
/// has the character. Cached per character.
///
/// The result is a filled-outline glyph, so it visually differs from the
/// surrounding single-stroke text — accepted as the price of covering scripts
/// no stroke font provides.
pub fn fallback_glyph(ch: char) -> Option<Arc<Glyph>> {
    if let Some(hit) = fallback_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&ch)
    {
        return hit.clone();
    }
    let built = build_fallback(ch);
    fallback_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(ch, built.clone());
    built
}

/// Factor from [`fallback_glyph`]'s size to the size `ch` takes in TrueType
/// `family` text. The fallback sizes an ideograph for a stroke font, one text
/// height tall like a big font; a TrueType face lacking it puts it on its own
/// em box instead, as the shaper lays it out (`build_shaped`), so it stands
/// taller than the Latin capitals (#4077). Everything else keeps the
/// cap-height match.
pub fn ttf_fallback_factor(family: &str, ch: char) -> f32 {
    #[cfg(not(target_arch = "wasm32"))]
    if is_full_width(ch) {
        if let Some((upem, cap)) = cached_primary_metrics(family) {
            if cap > 0.0 {
                return upem / cap;
            }
        }
    }
    let _ = (family, ch);
    1.0
}

/// Whether `ch` shows nothing in any font: a space, a control character or an
/// invisible mark.
pub fn is_blank(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || matches!(ch, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

type TtfFallbackCache = TwoGenCache<(String, char), Option<Arc<Glyph>>>;

fn ttf_fallback_cache() -> &'static Mutex<TtfFallbackCache> {
    static CACHE: OnceLock<Mutex<TtfFallbackCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new((HashMap::default(), HashMap::default())))
}

/// [`fallback_glyph`] for a character TrueType `family` lacks, sized as
/// [`ttf_fallback_factor`] says. Cached per `(family, ch)`.
pub fn ttf_fallback_glyph(family: &str, ch: char) -> Option<Arc<Glyph>> {
    let k = ttf_fallback_factor(family, ch);
    if k == 1.0 {
        return fallback_glyph(ch);
    }
    let lookup: &dyn GlyphKeyLookup = &(family, ch);
    if let Some(hit) = bounded_get(
        &ttf_fallback_cache().lock().unwrap_or_else(|e| e.into_inner()),
        lookup,
    ) {
        return hit.clone();
    }
    let built = fallback_glyph(ch).map(|g| {
        let scale = |p: &[f32; 2]| [p[0] * k, p[1] * k];
        Arc::new(Glyph {
            strokes: g
                .strokes
                .iter()
                .map(|s| s.iter().map(scale).collect())
                .collect(),
            advance: g.advance * k,
            fill_tris: g.fill_tris.iter().map(scale).collect(),
        })
    });
    let evicted = {
        let mut cache = ttf_fallback_cache().lock().unwrap_or_else(|e| e.into_inner());
        insert_bounded(
            &mut cache,
            (family.to_string(), ch),
            built.clone(),
            GLYPH_CACHE_MAX_ENTRIES,
        )
    };
    drop(evicted);
    built
}

/// Drop the cached fallback glyphs so the next lookup re-resolves. The web
/// build calls this when a per-script font finishes loading: glyphs that
/// resolved to `None` while the font was still in flight then get a real
/// outline. (#141)
type PrimaryMetricsCache = HashMap<String, Option<(f32, f32)>>;

fn primary_metrics_cache() -> &'static Mutex<PrimaryMetricsCache> {
    static CACHE: OnceLock<Mutex<PrimaryMetricsCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::default()))
}

#[cfg(not(target_arch = "wasm32"))]
fn cached_primary_metrics(family: &str) -> Option<(f32, f32)> {
    if let Some(&hit) = primary_metrics_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(family)
    {
        return hit;
    }
    let computed = sysfont::with_face_data(family, |data, idx| {
        let f = ttf_parser::Face::parse(data, idx).ok()?;
        Some((f.units_per_em() as f32, family_capital_units(family, &f)))
    })
    .flatten();
    primary_metrics_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(family.to_string(), computed);
    computed
}

pub fn clear_fallback_cache() {
    fallback_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    {
        let mut cache = ttf_fallback_cache().lock().unwrap_or_else(|e| e.into_inner());
        cache.0.clear();
        cache.1.clear();
    }
    shape_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    primary_metrics_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    #[cfg(not(target_arch = "wasm32"))]
    positioned_glyph_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    #[cfg(not(target_arch = "wasm32"))]
    {
        glyph_topology_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *shape_scratch().lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    {
        let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
        cache.0.clear();
        cache.1.clear();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        *family_coverage().lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    crate::text::sdf_atlas::reset_font_entries();
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    #[test]
    fn codes_pack_into_runs() {
        assert_eq!(
            code_ranges(vec![66, 65, 67, 0x4E2D, 65, 70]),
            vec![(65, 67), (70, 70), (0x4E2D, 0x4E2D)]
        );
        assert!(code_ranges(Vec::new()).is_empty());
    }

    /// Every family the full scan would draw `ch` with is listed by the cmap
    /// index, so narrowing the search never loses a glyph.
    #[test]
    fn the_cmap_index_keeps_every_family_that_draws_the_character() {
        for ch in ['A', 'Ğ', 'б', 'Ω', '中', '\u{E000}'] {
            // The families before the index: a test registering a face in
            // between must not count as a family the index left out.
            let families = sysfont::families();
            let listed = families_listing(ch);
            for family in families {
                let draws = sysfont::with_face_data(&family, |data, index| {
                    let face = ttf_parser::Face::parse(data, index).ok()?;
                    glyph_id(&face, ch)
                })
                .flatten()
                .is_some();
                assert!(!draws || listed.contains(&family), "{family} draws {ch:?}");
            }
        }
    }

    /// A fallback that comes back with an id but no outline draws nothing while
    /// believing it drew something: the stroke fonts hand every letter they
    /// lack to this path, so on macOS a Cyrillic drawing came out blank.
    #[test]
    fn a_fallback_glyph_is_never_empty() {
        for ch in ['Ğ', 'ş', 'б', 'Я', 'Ω', '中', 'A'] {
            let Some(glyph) = fallback_glyph(ch) else {
                continue; // no font on this host covers it at all
            };
            assert!(
                !glyph.strokes.is_empty() || !glyph.fill_tris.is_empty(),
                "'{ch}' resolved to a glyph with no outline"
            );
        }
    }
}

/// Last-resort glyph for a character missing from a stroke (LFF) font: whatever
/// this machine can draw it with, normalized to 9-unit cap height, or `None`
/// when nothing installed has the character. Cached per character.
///
/// The result is a filled-outline glyph, so it visually differs from the
/// surrounding single-stroke text — accepted as the price of covering scripts
/// no stroke font provides.
#[cfg(not(target_arch = "wasm32"))]
fn build_fallback(ch: char) -> Option<Arc<Glyph>> {
    pick_fallback(ch, false).map(|(glyph, _)| glyph)
}

/// The fallback glyph for `ch` together with the face it came from -- the
/// same search for both, so the glyph drawn on screen and the font an
/// exporter embeds can never disagree.
///
/// The source holds a copy of the whole font file, so it is built only when
/// asked for (`with_source`, an exporter): drawing on screen never keeps one.
#[cfg(not(target_arch = "wasm32"))]
fn pick_fallback(ch: char, with_source: bool) -> Option<(Arc<Glyph>, Option<GlyphSource>)> {
    // No font can lend a blank an outline. One that has ink there keeps
    // another sign at that code: a symbol font may hold the euro at U+00A0.
    if is_blank(ch) {
        return None;
    }
    outline_from_fallback_face(ch, with_source).or_else(|| installed_family_glyph(ch, with_source))
}

/// Outline `ch` from a parsed face, in the 9-unit text space.
///
/// A fallback glyph stands in for a stroke / SHX font that lacks the character.
/// For an ideograph that font would have been a big font, whose glyphs fill the
/// text height — so size the substitute by its em box. Everything else keeps the
/// cap-height normalisation that lines it up with the Latin stroke glyphs.
#[cfg(not(target_arch = "wasm32"))]
fn outline_char(
    data: &[u8],
    index: u32,
    face: &ttf_parser::Face,
    ch: char,
    with_source: bool,
) -> Option<(Glyph, Option<GlyphSource>)> {
    let gid = glyph_id(face, ch)?;
    let k = if is_full_width(ch) {
        em_scale(face)
    } else {
        cap_scale(face)
    };
    let advance = face.glyph_hor_advance(gid).unwrap_or(0) as f32 * k;
    let mut fl = OutlineFlattener::new(k);
    outline_glyph_into(data, index, face, gid, &mut fl);
    fl.flush();
    let fill_tris = triangulate_contours(&fl.contours);
    let glyph = Glyph {
        strokes: fl.contours,
        advance,
        fill_tris,
    };
    let source = with_source
        .then(|| source_for(data, index, face, gid, k))
        .flatten();
    Some((glyph, source))
}

/// Outline `ch` from the face cosmic-text picks for it: it knows the platform's
/// fallback order and shapes its way through ligatures and joining.
///
/// A face can answer with a glyph id and no outline at all — macOS's system font
/// does, for every character, because ttf-parser reads no contours out of it —
/// so an empty outline is not an answer and the caller has to keep looking.
#[cfg(not(target_arch = "wasm32"))]
fn outline_from_fallback_face(
    ch: char,
    with_source: bool,
) -> Option<(Arc<Glyph>, Option<GlyphSource>)> {
    use cosmic_text::{Attrs, Buffer, Metrics, Shaping};
    let mut fs = font_system().lock().unwrap_or_else(|e| e.into_inner());
    // Default family → cosmic's own fallback search chooses a covering font.
    let attrs = Attrs::new();
    let mut buf = Buffer::new(&mut fs, Metrics::new(SHAPE_FS, SHAPE_FS));
    buf.set_size(None, None);
    let s = ch.to_string();
    buf.set_text(&s, &attrs, Shaping::Advanced, None);
    buf.shape_until_scroll(&mut fs, false);

    for run in buf.layout_runs() {
        for g in run.glyphs.iter() {
            if g.glyph_id == 0 {
                continue; // .notdef — this font doesn't really cover it
            }
            let face_index = fs.db().face(g.font_id).map(|f| f.index).unwrap_or(0);
            let font = fs.get_font(g.font_id, g.font_weight)?;
            let face = ttf_parser::Face::parse(font.data(), face_index).ok()?;
            let Some((glyph, source)) =
                outline_char(font.data(), face_index, &face, ch, with_source)
            else {
                continue;
            };
            if glyph.strokes.is_empty() && glyph.fill_tris.is_empty() {
                continue;
            }
            return Some((Arc::new(glyph), source));
        }
    }
    None
}

/// The first installed family that actually draws `ch` — the net under
/// cosmic-text, whose fallback list is the platform's own handful of names (on
/// macOS: `.SF NS`, `Menlo`, `Apple Color Emoji`, `Geneva`, `Arial Unicode MS`)
/// and covers neither Cyrillic nor Greek, however many fonts the machine has
/// that do.
#[cfg(not(target_arch = "wasm32"))]
fn installed_family_glyph(
    ch: char,
    with_source: bool,
) -> Option<(Arc<Glyph>, Option<GlyphSource>)> {
    families_listing(ch)
        .iter()
        .find_map(|family| {
            let (glyph, source) = sysfont::with_face_data(family, |data, index| {
                let face = ttf_parser::Face::parse(data, index).ok()?;
                outline_char(data, index, &face, ch, with_source)
            })
            .flatten()?;
            // A face that yields no outline (the system font, a space) is not a
            // font that draws this character.
            (!glyph.strokes.is_empty() || !glyph.fill_tris.is_empty())
                .then(|| (Arc::new(glyph), source))
        })
}

/// The characters each installed family's cmap lists, read once. Without it a
/// character no installed font draws read every font file again, once per such
/// character (#2761); now only the families listing `ch` are opened.
#[cfg(not(target_arch = "wasm32"))]
type FamilyCoverage = Vec<(String, Vec<(u32, u32)>)>;

#[cfg(not(target_arch = "wasm32"))]
fn family_coverage() -> &'static Mutex<Option<Arc<FamilyCoverage>>> {
    static COVERAGE: OnceLock<Mutex<Option<Arc<FamilyCoverage>>>> = OnceLock::new();
    COVERAGE.get_or_init(|| Mutex::new(None))
}

/// The installed families whose cmap lists `ch`, in [`sysfont::families`]
/// order. A cmap may list a code it has no glyph for, so this narrows the
/// search and the caller still checks the outline.
#[cfg(not(target_arch = "wasm32"))]
fn families_listing(ch: char) -> Vec<String> {
    // Arc snapshot: the hit path needs only the length to validate the
    // cached coverage; the Vec clone happens only on a rebuild.
    let families = sysfont::families_snapshot();
    let coverage = {
        let mut slot = family_coverage().lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref() {
            // Fonts registered since (a drawing's own) rebuild it.
            Some(known) if known.len() == families.len() => Arc::clone(known),
            _ => Arc::clone(slot.insert(Arc::new(read_family_coverage((*families).clone())))),
        }
    };
    let code = u32::from(ch);
    coverage
        .iter()
        .filter(|(_, ranges)| {
            let at = ranges.partition_point(|&(_, end)| end < code);
            ranges.get(at).is_some_and(|&(start, _)| start <= code)
        })
        .map(|(family, _)| family.clone())
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn read_family_coverage(families: Vec<String>) -> FamilyCoverage {
    families
        .into_iter()
        .map(|family| {
            let ranges = sysfont::with_face_data(&family, |data, index| {
                let mut codes = Vec::new();
                let Ok(face) = ttf_parser::Face::parse(data, index) else {
                    return codes;
                };
                for table in face.tables().cmap.into_iter().flat_map(|c| c.subtables) {
                    // A symbol font keeps byte codes at U+F000 + code (`glyph_id`).
                    let symbol = table.platform_id == ttf_parser::PlatformId::Windows
                        && table.encoding_id == 0;
                    table.codepoints(|code| {
                        codes.push(code);
                        if symbol && (0xF000..=0xF0FF).contains(&code) {
                            codes.push(code - 0xF000);
                        }
                    });
                }
                codes
            })
            .map(code_ranges)
            .unwrap_or_default();
            (family, ranges)
        })
        .collect()
}

/// Sorted codes as inclusive `(start, end)` runs.
#[cfg(not(target_arch = "wasm32"))]
fn code_ranges(mut codes: Vec<u32>) -> Vec<(u32, u32)> {
    codes.sort_unstable();
    codes.dedup();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for code in codes {
        match ranges.last_mut() {
            Some((_, end)) if *end + 1 == code => *end = code,
            _ => ranges.push((code, code)),
        }
    }
    ranges
}

/// Web: outline the glyph from the lazily-fetched per-script Noto subset that
/// covers it. Returns `None` while that font is still loading (the char renders
/// once it arrives and the fallback cache is cleared). (#141)
#[cfg(target_arch = "wasm32")]
fn build_fallback(ch: char) -> Option<Arc<Glyph>> {
    let script = crate::text::web_font::script_of(ch)?;
    let bytes = crate::text::web_font::request(script)?;
    let face_count = ttf_parser::fonts_in_collection(&bytes).unwrap_or(1);
    let (face_index, face, gid) = (0..face_count).find_map(|face_index| {
        let face = ttf_parser::Face::parse(&bytes, face_index).ok()?;
        let gid = face.glyph_index(ch)?;
        Some((face_index, face, gid))
    })?;
    let k = cap_scale(&face);
    let advance = face.glyph_hor_advance(gid).unwrap_or(0) as f32 * k;
    let mut fl = OutlineFlattener::new(k);
    outline_glyph_into(&bytes, face_index, &face, gid, &mut fl);
    fl.flush();
    if fl.contours.is_empty() {
        return None;
    }
    let fill_tris = triangulate_contours(&fl.contours);
    Some(Arc::new(Glyph {
        strokes: fl.contours,
        advance,
        fill_tris,
    }))
}

#[cfg(target_arch = "wasm32")]
fn build_shaped(_family: &str, text: &str) -> Option<ShapedRun> {
    use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping};

    let mut fonts: Vec<Arc<Vec<u8>>> = Vec::new();
    let mut waiting = false;
    for script in text
        .chars()
        .filter_map(crate::text::web_font::script_of)
    {
        match crate::text::web_font::request(script) {
            Some(bytes) => {
                if !fonts.iter().any(|loaded| Arc::ptr_eq(loaded, &bytes)) {
                    fonts.push(bytes);
                }
            }
            None => waiting = true,
        }
    }
    if waiting || fonts.is_empty() {
        return None;
    }

    let primary_face = ttf_parser::Face::parse(&fonts[0], 0).ok()?;
    let upem = primary_face.units_per_em() as f32;
    let cap = capital_units(&primary_face);
    let px_to_9 = CAP_UNITS * upem / (SHAPE_FS * cap);

    let mut database = fontdb::Database::new();
    for bytes in fonts {
        database.load_font_data((*bytes).clone());
    }
    database.set_sans_serif_family(crate::text::web_font::primary_script().family());
    let mut font_system =
        FontSystem::new_with_locale_and_db(crate::i18n::active_language_tag(), database);
    let attrs = Attrs::new()
        .family(Family::SansSerif)
        .font_features(unkerned());
    let mut buffer = Buffer::new(&mut font_system, Metrics::new(SHAPE_FS, SHAPE_FS));
    buffer.set_size(None, None);
    // A leading left-to-right mark keeps the paragraph direction left to
    // right, as the reference lays text out (right-to-left runs still read
    // backwards); `cells` stay relative to `text`.
    let marked = format!("{LRM}{text}");
    buffer.set_text(&marked, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut font_system, false);

    let mut glyphs = Vec::new();
    let mut cells = Vec::new();
    let mut advance = 0.0_f32;
    for run in buffer.layout_runs() {
        advance = advance.max(run.line_w * px_to_9);
        for glyph in run.glyphs.iter() {
            // A cluster the shaper merged into the mark keeps its own part.
            let m = LRM.len_utf8();
            if glyph.end > m {
                let start = glyph.start.saturating_sub(m);
                cells.push((
                    start,
                    glyph.end - m,
                    glyph.x * px_to_9,
                    (glyph.x + glyph.w) * px_to_9,
                ));
            }
            let face_index = font_system
                .db()
                .face(glyph.font_id)
                .map(|face| face.index)
                .unwrap_or(0);
            let Some(font) = font_system.get_font(glyph.font_id, glyph.font_weight) else {
                continue;
            };
            let Ok(face) = ttf_parser::Face::parse(font.data(), face_index) else {
                continue;
            };
            let scale = (SHAPE_FS / face.units_per_em() as f32) * px_to_9;
            let pen_x = (glyph.x + SHAPE_FS * glyph.x_offset) * px_to_9;
            let pen_y = -(SHAPE_FS * glyph.y_offset) * px_to_9;
            let mut flattener = OutlineFlattener::new(scale);
            flattener.offset = [pen_x, pen_y];
            outline_glyph_into(
                font.data(),
                face_index,
                &face,
                ttf_parser::GlyphId(glyph.glyph_id),
                &mut flattener,
            );
            flattener.flush();
            if flattener.contours.is_empty() {
                continue;
            }
            let fill_tris = triangulate_contours(&flattener.contours);
            glyphs.push(PlacedGlyph {
                strokes: flattener.contours,
                fill_tris,
            });
        }
    }

    if advance <= 0.0 && glyphs.is_empty() {
        None
    } else {
        Some(ShapedRun {
            glyphs,
            advance,
            cells,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn build_shaped(family: &str, text: &str) -> Option<ShapedRun> {
    use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping};

    let mut primary_metrics = cached_primary_metrics(family);

    let mut fs = font_system().lock().unwrap_or_else(|e| e.into_inner());
    // A styled family shapes with the bold / italic face it names.
    let (name, bold, italic) = sysfont::split_style(family);
    // The shaper's own database knows a face like Arial Narrow only by its
    // typographic family, Arial, at its own width and weight.
    let typographic = sysfont::typographic_face(name);
    let attrs = match &typographic {
        _ if name.is_empty() => Attrs::new(),
        Some((family, stretch, weight)) => Attrs::new()
            .family(Family::Name(family))
            .stretch(*stretch)
            .weight(*weight),
        None => Attrs::new().family(Family::Name(name)),
    };
    let attrs = if bold {
        attrs.weight(cosmic_text::Weight::BOLD)
    } else {
        attrs
    };
    let attrs = if italic {
        attrs.style(cosmic_text::Style::Italic)
    } else {
        attrs
    }
    .font_features(unkerned());
    let mut scratch_guard = shape_scratch()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (buf, marked) = scratch_guard.get_or_insert_with(|| {
        let mut buf = Buffer::new(&mut fs, Metrics::new(SHAPE_FS, SHAPE_FS));
        // No wrapping: a run is a single line.
        buf.set_size(None, None);
        (buf, String::new())
    });
    // A leading left-to-right mark keeps the paragraph direction left to
    // right, as the reference lays text out (right-to-left runs still read
    // backwards); `cells` stay relative to `text`.
    marked.clear();
    marked.push(LRM);
    marked.push_str(text);
    buf.set_text(marked, &attrs, Shaping::Advanced, None);
    buf.shape_until_scroll(&mut fs, false);

    if primary_metrics.is_none() {
        for run in buf.layout_runs() {
            for g in run.glyphs.iter() {
                if g.glyph_id == 0 {
                    continue;
                }
                let face_index = fs.db().face(g.font_id).map(|f| f.index).unwrap_or(0);
                if let Some(font) = fs.get_font(g.font_id, g.font_weight) {
                    if let Ok(face) = ttf_parser::Face::parse(font.data(), face_index) {
                        primary_metrics = Some((face.units_per_em() as f32, capital_units(&face)));
                        break;
                    }
                }
            }
            if primary_metrics.is_some() {
                break;
            }
        }
    }

    let (upem_p, cap_p) = primary_metrics.unwrap_or((1000.0, 700.0));
    // Pixel (at SHAPE_FS) → 9-unit cap-height factor.
    let px_to_9 = CAP_UNITS * upem_p / (SHAPE_FS * cap_p);

    let mut glyphs: Vec<Arc<PlacedGlyph>> = Vec::new();
    let mut cells = Vec::new();
    let mut advance = 0.0_f32;
    let mut last_font: Option<(
        cosmic_text::fontdb::ID,
        u16,
        u32,
        Arc<cosmic_text::Font>,
        f32,
    )> = None;
    for run in buf.layout_runs() {
        advance = advance.max(run.line_w * px_to_9);
        for g in run.glyphs.iter() {
            // A cluster the shaper merged into the mark keeps its own part.
            let m = LRM.len_utf8();
            if g.end > m {
                cells.push((
                    g.start.saturating_sub(m),
                    g.end - m,
                    g.x * px_to_9,
                    (g.x + g.w) * px_to_9,
                ));
            }
            let (face_index, font, upem_g) = match &last_font {
                Some((fid, fw, idx, f, upem)) if *fid == g.font_id && *fw == g.font_weight.0 => {
                    (*idx, f, *upem)
                }
                _ => {
                    let face_index = fs.db().face(g.font_id).map(|f| f.index).unwrap_or(0);
                    let Some(font) = fs.get_font(g.font_id, g.font_weight) else {
                        continue;
                    };
                    let Ok(face) = ttf_parser::Face::parse(font.data(), face_index) else {
                        continue;
                    };
                    let upem_g = face.units_per_em() as f32;
                    last_font = Some((g.font_id, g.font_weight.0, face_index, font, upem_g));
                    (face_index, &last_font.as_ref().unwrap().3, upem_g)
                }
            };
            // Glyph font-units → 9-unit: to pixels (at SHAPE_FS) then to units.
            let scale_g = (SHAPE_FS / upem_g) * px_to_9;
            // Absolute pen position (px) → 9-unit. `physical()` shows x_offset /
            // y_offset are fractions of font size.
            let pen_x = (g.x + SHAPE_FS * g.x_offset) * px_to_9;
            let pen_y = -(SHAPE_FS * g.y_offset) * px_to_9; // outlines are y-up

            // Flattening uses the pen position in every floating-point
            // operation. Sharing only exact positioned matches preserves the
            // original curves and triangulation, including their rounding.
            let key = PositionedGlyphKey {
                font: g.font_id,
                weight: g.font_weight.0,
                face_index,
                glyph: g.glyph_id,
                scale: scale_g.to_bits(),
                x: pen_x.to_bits(),
                y: pen_y.to_bits(),
            };
            if let Some(glyph) = positioned_glyph_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&key)
            {
                glyphs.push(glyph);
                continue;
            }
            let Ok(face) = ttf_parser::Face::parse(font.data(), face_index) else {
                continue;
            };
            let mut fl = OutlineFlattener::new(scale_g);
            fl.offset = [pen_x, pen_y];
            outline_glyph_into(
                font.data(),
                face_index,
                &face,
                ttf_parser::GlyphId(g.glyph_id),
                &mut fl,
            );
            fl.flush();
            if !fl.contours.is_empty() {
                let topo_key = GlyphTopologyKey {
                    font: g.font_id,
                    weight: g.font_weight.0,
                    face_index,
                    glyph: g.glyph_id,
                    scale: scale_g.to_bits(),
                };
                let fill_tris = triangulate_contours_cached(topo_key, &fl.contours);
                let glyph = Arc::new(PlacedGlyph {
                    strokes: fl.contours,
                    fill_tris,
                });
                positioned_glyph_cache()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key, glyph.clone());
                glyphs.push(glyph);
            }
        }
    }

    if advance <= 0.0 && glyphs.is_empty() {
        return None;
    }
    Some(ShapedRun {
        glyphs,
        advance,
        cells,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_generation_cache_rotation_semantics() {
        fn key(s: &str) -> (String, char) {
            (s.to_string(), 'x')
        }
        let mut cache: TwoGenCache<(String, char), u64> =
            (HashMap::default(), HashMap::default());
        let total = |c: &TwoGenCache<(String, char), u64>| c.0.len() + c.1.len();
        // Fill the current generation (cap 2).
        insert_bounded(&mut cache, key("a"), 1, 2);
        insert_bounded(&mut cache, key("b"), 2, 2);
        assert_eq!(total(&cache), 2);
        // A new key rotates: {a, b} become previous, still findable there.
        let evicted = insert_bounded(&mut cache, key("c"), 3, 2);
        assert!(evicted.is_empty());
        assert_eq!(bounded_get(&cache, &key("a")), Some(&1));
        assert!(total(&cache) <= 4, "retained {} exceeds 2x cap", total(&cache));
        // Re-inserting a previous-generation key does not rotate; it lands
        // in the current generation alongside its previous copy.
        let before = (cache.0.len(), cache.1.len());
        insert_bounded(&mut cache, key("a"), 1, 2);
        assert_eq!((cache.0.len(), cache.1.len()), (before.0 + 1, before.1));
        // Fill current and rotate again: the previous generation ({a, b})
        // is evicted and returned for dropping outside the lock. b - which
        // lived only in previous - is gone after exactly one rotation;
        // a survives (it was re-inserted into current above).
        let evicted = insert_bounded(&mut cache, key("d"), 4, 2);
        assert_eq!(evicted.len(), 2, "first previous generation evicted");
        assert_eq!(bounded_get(&cache, &key("a")), Some(&1));
        assert_eq!(bounded_get(&cache, &key("b")), None);
        assert_eq!(bounded_get(&cache, &key("c")), Some(&3));
        assert!(total(&cache) <= 4, "retained {} exceeds 2x cap", total(&cache));
        // One more rotation drops {c, a} (now previous): a - re-inserted
        // once - survives exactly one rotation spent in previous.
        insert_bounded(&mut cache, key("e"), 5, 2);
        let evicted = insert_bounded(&mut cache, key("f"), 6, 2);
        assert_eq!(evicted.len(), 2);
        assert_eq!(bounded_get(&cache, &key("a")), None);
        assert_eq!(bounded_get(&cache, &key("d")), Some(&4));
        assert!(total(&cache) <= 4, "retained {} exceeds 2x cap", total(&cache));
    }

    #[test]
    fn shape_run_falls_back_for_missing_script() {
        let fams = sysfont::families();
        if fams.is_empty() {
            eprintln!("no system fonts; skipping");
            return;
        }
        // A typical Latin family lacks CJK; cosmic-text should still resolve the
        // ideograph from a fallback font. If the machine has no CJK font at all
        // the count stays 1 — tolerated, but never a panic or empty run.
        let fam = fams
            .iter()
            .find(|f| glyph(f, 'A').is_some())
            .expect("family");
        let latin = shape_run(fam, "A").expect("shaped");
        let run = shape_run(fam, "A中").expect("shaped");
        eprintln!("fallback run glyphs={}", run.glyphs.len());
        assert!(!run.glyphs.is_empty());
        // The ideograph is resolved, not dropped: the run keeps a positive
        // advance and grows by at least the Latin letter's own share.
        assert!(run.advance > 0.0, "advance {}", run.advance);
        assert!(
            run.advance >= latin.advance,
            "A中 advance {} must not shrink below A's {}",
            run.advance,
            latin.advance
        );
    }

    #[test]
    fn fallback_ideograph_fills_the_text_height_like_a_big_font() {
        // An SHX big font draws an ideograph one text height tall and one
        // text height wide. The TrueType stand-in must match that box (9
        // units), not the ~12–14 units the Latin cap-height normalisation
        // gives a CJK em square — that overrun pushed every substituted
        // Chinese line past its frame. Tolerated when the machine has no
        // CJK font at all.
        let Some(g) = fallback_glyph('中') else {
            eprintln!("no CJK system font; skipping");
            return;
        };
        assert!(
            (g.advance - CAP_UNITS).abs() < 0.6,
            "ideograph advance must be about one text height: got {}",
            g.advance
        );
        let ink_h = g
            .strokes
            .iter()
            .flatten()
            .map(|p| p[1])
            .fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
        assert!(
            ink_h.1 - ink_h.0 <= CAP_UNITS * 1.05,
            "ideograph ink must fit the text height: {:?}",
            ink_h
        );
        // Latin fallback keeps the cap-height convention (shares a baseline
        // with the stroke glyphs around it).
        assert!(!is_full_width('A') && is_full_width('中') && is_full_width('，'));
    }

    #[test]
    fn shape_run_positions_glyphs() {
        let fams = sysfont::families();
        if fams.is_empty() {
            eprintln!("no fonts; skip");
            return;
        }
        let fam = fams
            .iter()
            .find(|f| glyph(f, 'A').is_some())
            .expect("family");
        let run = shape_run(fam, "AVA").expect("shaped");
        eprintln!("glyphs={} advance={:.3}", run.glyphs.len(), run.advance);
        assert_eq!(run.glyphs.len(), 3);
        assert!(run.advance > 0.0);
        // glyphs must be laid out left-to-right: each glyph's strokes sit at a
        // greater x than the previous glyph's start.
        let xs: Vec<f32> = run
            .glyphs
            .iter()
            .filter_map(|g| {
                g.strokes
                    .iter()
                    .flatten()
                    .map(|p| p[0])
                    .fold(None, |m, x| Some(m.map_or(x, |mm: f32| mm.min(x))))
            })
            .collect();
        assert!(
            xs.windows(2).all(|w| w[1] >= w[0] - 1.0),
            "glyphs not L->R: {:?}",
            xs
        );
    }

    #[test]
    fn smoke_outline_first_family() {
        let fams = sysfont::families();
        if fams.is_empty() {
            eprintln!("no system fonts; skipping");
            return;
        }
        // Find any family that yields an 'A' outline.
        let mut ok = false;
        for fam in fams.iter().take(20) {
            if let Some(g) = glyph(fam, 'A') {
                eprintln!(
                    "{}: contours={} advance={:.4} verts={}",
                    fam,
                    g.strokes.len(),
                    g.advance,
                    g.strokes.iter().map(|s| s.len()).sum::<usize>()
                );
                assert!(g.advance > 0.0);
                assert!(!g.strokes.is_empty());
                ok = true;
                break;
            }
        }
        assert!(ok, "no family produced an 'A' outline");
    }

    // ── Hint-reliant fonts ─────────────────────────────────

    /// Bytes of a font in the Windows font folder; `None` (→ skip) elsewhere.
    fn windows_font(file: &str) -> Option<Vec<u8>> {
        let dir = std::env::var_os("WINDIR")?;
        std::fs::read(std::path::Path::new(&dir).join("Fonts").join(file)).ok()
    }

    /// Contours of `ch` in font units (flattener scale 1), either straight from
    /// ttf-parser or through `outline_glyph_into`.
    fn contours(data: &[u8], index: u32, ch: char, new_path: bool) -> Vec<Vec<[f32; 2]>> {
        let face = ttf_parser::Face::parse(data, index).expect("face");
        let gid = face.glyph_index(ch).expect("glyph");
        let mut fl = OutlineFlattener::new(1.0);
        if new_path {
            outline_glyph_into(data, index, &face, gid, &mut fl);
        } else {
            face.outline_glyph(gid, &mut fl);
        }
        fl.flush();
        fl.contours
    }

    fn require_interpreter(data: &[u8], index: u32) -> bool {
        use skrifa::MetadataProvider;
        skrifa::FontRef::from_index(data, index)
            .expect("font")
            .outline_glyphs()
            .require_interpreter()
    }

    #[test]
    fn tricky_font_detection_kaiu_yes_msjh_no() {
        // DFKai-SB is on FreeType's / skrifa's tricky list; Microsoft JhengHei
        // is not. The cached decision (`hinted_outline`) must agree.
        if let Some(kaiu) = windows_font("kaiu.ttf") {
            assert!(
                require_interpreter(&kaiu, 0),
                "kaiu.ttf must need the interpreter"
            );
            let gid = ttf_parser::Face::parse(&kaiu, 0)
                .unwrap()
                .glyph_index('自')
                .unwrap();
            assert!(
                hinted_outline(&kaiu, 0, gid).is_some(),
                "kaiu must take the hinted path"
            );
        } else {
            eprintln!("kaiu.ttf not installed; skipping");
        }
        if let Some(msjh) = windows_font("msjh.ttc") {
            assert!(
                !require_interpreter(&msjh, 0),
                "msjh.ttc must not need the interpreter"
            );
            let gid = ttf_parser::Face::parse(&msjh, 0)
                .unwrap()
                .glyph_index('自')
                .unwrap();
            assert!(
                hinted_outline(&msjh, 0, gid).is_none(),
                "msjh must keep ttf-parser"
            );
        } else {
            eprintln!("msjh.ttc not installed; skipping");
        }
        if let Some(mingliu) = windows_font("mingliu.ttc") {
            // MingLiU / PMingLiU are on the same list (informational coverage).
            assert!(
                require_interpreter(&mingliu, 0),
                "mingliu.ttc must need the interpreter"
            );
        }
    }

    #[test]
    fn kaiu_zi_goes_through_the_interpreter_and_stays_in_the_em() {
        // Raw DFKai-SB outlines drop strokes ('自' renders as '目'); the hinted
        // path must produce a different outline, in font units (not 512-px
        // pixels), filling most of the em square.
        let Some(kaiu) = windows_font("kaiu.ttf") else {
            eprintln!("kaiu.ttf not installed; skipping");
            return;
        };
        let raw = contours(&kaiu, 0, '自', false);
        let hinted = contours(&kaiu, 0, '自', true);
        assert!(!hinted.is_empty(), "hinted '自' has no contours");
        assert_ne!(raw, hinted, "hinted '自' must differ from the raw outline");

        let face = ttf_parser::Face::parse(&kaiu, 0).unwrap();
        let upem = face.units_per_em() as f32;
        let (asc, desc) = (face.ascender() as f32, face.descender() as f32);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in hinted.iter().flatten() {
            x0 = x0.min(p[0]);
            y0 = y0.min(p[1]);
            x1 = x1.max(p[0]);
            y1 = y1.max(p[1]);
        }
        eprintln!(
            "kaiu '自': upem={upem} asc={asc} desc={desc} raw contours={} hinted contours={} bbox=({x0},{y0})-({x1},{y1})",
            raw.len(),
            hinted.len()
        );
        let tol = 0.02 * upem;
        assert!(
            x0 >= -tol && x1 <= upem + tol,
            "x outside the em: {x0}..{x1}"
        );
        assert!(
            y0 >= desc - tol && y1 <= asc + tol,
            "y outside the em: {y0}..{y1}"
        );
        // A forgotten pixel → font-unit conversion would halve the ideograph
        // (512 px vs 1024 upem). '自' is narrow (~0.47 em) but ~0.8 em tall.
        assert!(y1 - y0 > 0.6 * upem, "ideograph too short: {}", y1 - y0);
        assert!(x1 - x0 > 0.3 * upem, "ideograph too narrow: {}", x1 - x0);

        // The public entry point must use the hinted path too.
        if let Some(g) = glyph("DFKai-SB", '自') {
            let gid = face.glyph_index('自').unwrap();
            let mut fl = OutlineFlattener::new(cap_scale(&face));
            face.outline_glyph(gid, &mut fl);
            fl.flush();
            assert_ne!(
                g.strokes, fl.contours,
                "glyph() still returns the raw outline"
            );
        } else {
            eprintln!("DFKai-SB family not resolvable via sysfont; public-path check skipped");
        }
    }

    #[test]
    fn non_tricky_font_outlines_are_unchanged() {
        // Fonts that don't need the interpreter keep the exact ttf-parser outline.
        let Some(msjh) = windows_font("msjh.ttc") else {
            eprintln!("msjh.ttc not installed; skipping");
            return;
        };
        for ch in "自保持接觸器線圈AgQ1".chars() {
            assert_eq!(
                contours(&msjh, 0, ch, true),
                contours(&msjh, 0, ch, false),
                "msjh '{ch}' changed"
            );
        }
    }

    #[test]
    fn clear_fallback_cache_resets_atlas_and_outline_caches() {
        let before = crate::text::sdf_atlas::generation();
        clear_fallback_cache();
        assert!(
            crate::text::sdf_atlas::generation() > before,
            "clear_fallback_cache must advance sdf_atlas generation"
        );
    }

    /// Text in a font that is not installed keeps the widths it has where the
    /// font is: the line breaks and alignments of a drawing depend on them.
    #[test]
    fn a_stand_in_font_sets_text_as_wide_as_its_original() {
        // The original, its stand-in, the advance of an H in 2048ths of the em
        // (the same in both) and the original's capital height.
        for (font, twin, advance, capital) in [
            ("Arial", "Liberation Sans", 1479.0, 1466.0),
            ("Times New Roman", "Liberation Serif", 1479.0, 1387.0),
            ("Courier New", "Liberation Mono", 1229.0, 1170.0),
        ] {
            let installed = |name: &str| {
                sysfont::families().iter().any(|f| f.eq_ignore_ascii_case(name))
            };
            if installed(font) || !installed(twin) {
                eprintln!("needs {twin} in the place of {font}; skipping");
                continue;
            }
            let drawn = sysfont::canonical_family_name(font).unwrap();
            let wide = advance / capital * CAP_UNITS;
            let one = glyph(&drawn, 'H').unwrap().advance;
            assert!((one - wide).abs() < 0.01, "{font}: {one}, not {wide}");
            let run = shape_run(&drawn, "HHHH").unwrap().advance;
            assert!((run - 4.0 * wide).abs() < 0.05, "{font}: {run}, not {}", 4.0 * wide);
            #[cfg(not(target_arch = "wasm32"))]
            {
                let k = glyph_source(&drawn, 'H').unwrap().k;
                assert!((k * advance - wide).abs() < 0.01, "{font}: glyph scale {k}");
            }
            // Asked for by its own name the font has its own capital height.
            let own = glyph(twin, 'H').unwrap().advance;
            assert!((own - wide).abs() > 0.05, "{twin}: {own}");
        }
    }
}
