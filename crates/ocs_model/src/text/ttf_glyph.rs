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

use crate::text::font_face::{is_blank, is_mark, Face};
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
pub const CAP_UNITS: f32 = 9.0;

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
    /// The box the reference measures the glyph by: that of its outline's
    /// points, the control points of its curves included.
    extent: Option<Box2>,
    /// That of the contour being drawn.
    cur_extent: Box2,
}

/// The lowest and the highest corner of a box.
pub type Box2 = [[f32; 2]; 2];

const NO_BOX: Box2 = [[f32::INFINITY; 2], [f32::NEG_INFINITY; 2]];

fn joined([a0, a1]: Box2, [b0, b1]: Box2) -> Box2 {
    [
        [a0[0].min(b0[0]), a0[1].min(b0[1])],
        [a1[0].max(b1[0]), a1[1].max(b1[1])],
    ]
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
            extent: None,
            cur_extent: NO_BOX,
        }
    }

    fn n(&mut self, x: f32, y: f32) -> [f32; 2] {
        let p = [x * self.k + self.offset[0], y * self.k + self.offset[1]];
        self.cur_extent = joined(self.cur_extent, [p, p]);
        p
    }

    fn flush(&mut self) {
        let extent = std::mem::replace(&mut self.cur_extent, NO_BOX);
        // A contour of a single point draws nothing: fonts keep such points
        // to anchor their hints (Palatino Linotype, Consolas).
        if self.cur.iter().any(|p| *p != self.cur[0]) {
            self.extent = Some(self.extent.map_or(extent, |all| joined(all, extent)));
            self.contours.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }

    /// The corners of [`extent`](Self::extent), as [`Glyph::extent`] holds
    /// them.
    fn extent_points(&self) -> Vec<[f32; 2]> {
        self.extent.map_or_else(Vec::new, |[low, high]| {
            vec![low, [high[0], low[1]], high, [low[0], high[1]]]
        })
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

// ── Font instructions ───────────────────────────────────────────────────────
//
// A TrueType outline is only finished once the font's instructions have run:
// they put an accent, a fraction's digits or a colon's dot in place, and in
// DFKai-SB, MingLiU and other early DynaLab fonts whole strokes of each
// ideograph. The reference runs them at one pixel per font unit, where they
// place the parts and round nothing, and so does this file.

/// Identifies one face without hashing its bytes. fontdb may hand out a fresh
/// buffer on every `with_face_data`, so the slice address is not stable.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FaceKey {
    len: usize,
    index: u32,
    checksum_adjustment: u32,
    /// Where a variable font is set, 0 for its default.
    cut: u64,
}

impl FaceKey {
    fn of(face: &ttf_parser::Face, index: u32) -> Self {
        use std::hash::{Hash, Hasher};
        let checksum = face
            .raw_face()
            .table(ttf_parser::Tag::from_bytes(b"head"))
            .and_then(|head| head.get(8..12)?.try_into().ok())
            .map_or(0, u32::from_be_bytes);
        let mut cut = rustc_hash::FxHasher::default();
        if !is_default_cut(face) {
            for at in face.variation_coordinates() {
                at.get().hash(&mut cut);
            }
        }
        Self {
            len: face.raw_face().data.len(),
            index,
            checksum_adjustment: checksum,
            cut: cut.finish(),
        }
    }
}

/// Whether the face draws as its file does when nothing is asked of it: true
/// for all but a variable font set to one of its cuts.
fn is_default_cut(face: &ttf_parser::Face) -> bool {
    face.variation_coordinates().iter().all(|at| at.get() == 0)
}

/// What is worked out once per face, both slow to redo for every glyph.
struct FaceFacts {
    /// The font's instructions, ready to run. `None` for a font that has no
    /// `glyf` outlines or whose instructions fail: it keeps its raw outlines.
    hinter: Option<skrifa::outline::HintingInstance>,
    /// See [`capital_units`].
    capital: f32,
}

fn face_facts(face: &ttf_parser::Face, index: u32) -> Arc<FaceFacts> {
    static CACHE: OnceLock<Mutex<HashMap<FaceKey, Arc<FaceFacts>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::default()));
    let key = FaceKey::of(face, index);
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return hit.clone();
    }
    let hinter = hinter_for(face, index);
    let facts = Arc::new(FaceFacts {
        capital: capital_top(face, index, hinter.as_ref()),
        hinter,
    });
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, facts.clone());
    facts
}

fn hinter_for(face: &ttf_parser::Face, index: u32) -> Option<skrifa::outline::HintingInstance> {
    use skrifa::instance::{LocationRef, NormalizedCoord, Size};
    use skrifa::outline::{Engine, HintingInstance, HintingOptions, Target};
    use skrifa::MetadataProvider;

    face.tables().glyf?;
    let font = skrifa::FontRef::from_index(face.raw_face().data, index).ok()?;
    let cut: Vec<NormalizedCoord> = face
        .variation_coordinates()
        .iter()
        .map(|at| NormalizedCoord::from_bits(at.get()))
        .collect();
    let built = HintingInstance::new(
        &font.outline_glyphs(),
        Size::new(f32::from(face.units_per_em())),
        LocationRef::new(&cut),
        // The bytecode itself, in both directions.
        HintingOptions {
            engine: Engine::Interpreter,
            target: Target::Mono,
        },
    );
    // Logged once per face, for its facts are kept.
    built
        .inspect_err(|e| log::warn!("TrueType instructions failed; using raw outlines: {e:?}"))
        .ok()
}

/// One recorded path command, in font units.
enum PathCmd {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// skrifa pen that records an outline, so a draw that fails halfway never
/// leaves a partial glyph in the real builder.
#[derive(Default)]
struct RecordingPen(Vec<PathCmd>);

impl skrifa::outline::OutlinePen for RecordingPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(PathCmd::Move(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(PathCmd::Line(x, y));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.push(PathCmd::Quad(cx, cy, x, y));
    }

    fn curve_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        self.0.push(PathCmd::Cubic(c1x, c1y, c2x, c2y, x, y));
    }

    fn close(&mut self) {
        self.0.push(PathCmd::Close);
    }
}

/// The outline `hinter`'s instructions leave of `gid`, in font units, or
/// `None` when they fail on it and the caller should use ttf-parser.
fn hinted_outline(
    face: &ttf_parser::Face,
    index: u32,
    gid: ttf_parser::GlyphId,
    hinter: &skrifa::outline::HintingInstance,
) -> Option<Vec<PathCmd>> {
    use skrifa::outline::DrawSettings;
    use skrifa::MetadataProvider;

    let font = skrifa::FontRef::from_index(face.raw_face().data, index).ok()?;
    let glyph = font
        .outline_glyphs()
        .get(skrifa::GlyphId::new(gid.0 as u32))?;
    let mut pen = RecordingPen::default();
    glyph
        .draw(DrawSettings::hinted(hinter, false), &mut pen)
        .ok()?;
    Some(pen.0)
}

/// How far a `glyf` outline moves so that its left side falls on the side
/// bearing `hmtx` gives, where every TrueType rasterizer draws it. Most fonts
/// store both alike; some (Modern No. 20) do not.
fn bearing_shift(face: &ttf_parser::Face, gid: ttf_parser::GlyphId) -> f32 {
    if face.tables().glyf.is_none() {
        return 0.0;
    }
    match (face.glyph_hor_side_bearing(gid), face.glyph_bounding_box(gid)) {
        (Some(bearing), Some(bounds)) => f32::from(bearing) - f32::from(bounds.x_min),
        _ => 0.0,
    }
}

/// Passes an outline on moved by `dx`.
struct Shifted<'a, B: ttf_parser::OutlineBuilder> {
    dx: f32,
    to: &'a mut B,
}

impl<B: ttf_parser::OutlineBuilder> ttf_parser::OutlineBuilder for Shifted<'_, B> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.to.move_to(x + self.dx, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.to.line_to(x + self.dx, y);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.to.quad_to(cx + self.dx, cy, x + self.dx, y);
    }

    fn curve_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        let dx = self.dx;
        self.to.curve_to(c1x + dx, c1y, c2x + dx, c2y, x + dx, y);
    }

    fn close(&mut self) {
        self.to.close();
    }
}

/// Outline glyph `gid` of `face`, the one at `index` in its file, into
/// `builder` (font units, y-up) — the drop-in replacement for
/// `face.outline_glyph` used everywhere in this file.
fn outline_glyph_into(
    face: &ttf_parser::Face,
    index: u32,
    gid: ttf_parser::GlyphId,
    builder: &mut impl ttf_parser::OutlineBuilder,
) {
    let facts = face_facts(face, index);
    draw_outline(face, index, gid, facts.hinter.as_ref(), builder);
}

fn draw_outline(
    face: &ttf_parser::Face,
    index: u32,
    gid: ttf_parser::GlyphId,
    hinter: Option<&skrifa::outline::HintingInstance>,
    builder: &mut impl ttf_parser::OutlineBuilder,
) {
    // The interpreter places a glyph by its bearing itself.
    let Some(cmds) = hinter.and_then(|hinter| hinted_outline(face, index, gid, hinter)) else {
        let dx = bearing_shift(face, gid);
        face.outline_glyph(gid, &mut Shifted { dx, to: builder });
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

// ── Bold and italic of a family without them ─────────────────────────────────

/// How far the letters of a family without an italic face lean, per unit of
/// height.
const LEAN: f32 = 0.34;

/// How much the strokes of a family without a bold face widen, as a part of
/// the em.
const WIDEN: f32 = 0.02;

/// Give `contours`, a glyph drawn from `origin`, the weight and the slant its
/// family has no face for, `em` being the em in their units. Its advance stays
/// that of the plain face.
fn simulate(contours: &mut [Vec<[f32; 2]>], add: sysfont::Simulated, origin: [f32; 2], em: f32) {
    if add.bold {
        embolden(contours, origin, WIDEN * em);
    }
    if add.italic {
        for point in contours.iter_mut().flatten() {
            point[0] += LEAN * (point[1] - origin[1]);
        }
    }
}

/// `glyph`, a stroke one, leaning like the italic of a family without one.
pub fn leaning(glyph: &Glyph) -> Glyph {
    glyph.moved(|p| [p[0] + LEAN * p[1], p[1]])
}

/// Widen the strokes of `contours` by `by`: every point moves out to where
/// the moved sides meet, along neither axis farther than a side does. The
/// glyph grows up and to the right and is then brought back to its height.
fn embolden(contours: &mut [Vec<[f32; 2]>], origin: [f32; 2], by: f32) {
    let half = by / 2.0;
    let shrink = CAP_UNITS / (CAP_UNITS + by);
    let area: f32 = contours
        .iter()
        .flat_map(|contour| contour.windows(2))
        .map(|side| side[0][0] * side[1][1] - side[1][0] * side[0][1])
        .sum();
    // TrueType fills to the right of an outline, CFF to its left.
    let out = if area < 0.0 { 1.0 } else { -1.0 };
    for contour in contours {
        contour.dedup();
        let closed = contour.len() > 1 && contour.first() == contour.last();
        if closed {
            contour.pop();
        }
        let points = std::mem::take(contour);
        let count = points.len();
        let toward = |from: [f32; 2], to: [f32; 2]| {
            let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
            let length = dx.hypot(dy).max(f32::MIN_POSITIVE);
            [dx / length, dy / length]
        };
        contour.extend(points.iter().enumerate().map(|(i, &at)| {
            let before = toward(points[(i + count - 1) % count], at);
            let after = toward(at, points[(i + 1) % count]);
            let turn = 1.0 + before[0] * after[0] + before[1] * after[1];
            let shift = |normal: f32| match turn > 1e-3 {
                true => (out * normal * half / turn).clamp(-half, half),
                false => 0.0,
            };
            let moved = [
                at[0] + half + shift(-before[1] - after[1]),
                at[1] + half + shift(before[0] + after[0]),
            ];
            [0, 1].map(|axis| origin[axis] + (moved[axis] - origin[axis]) * shrink)
        }));
        if closed {
            contour.extend(contour.first().copied());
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
fn insert_bounded<K: Eq + std::hash::Hash, V>(
    cache: &mut TwoGenCache<K, V>,
    key: K,
    value: V,
    max_entries: usize,
) -> HashMap<K, V> {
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

    let add = sysfont::simulated(family);
    // The reference measures a style the family has no face for by its plain
    // face, also when it draws it with another one: Tahoma's bold italics are
    // its bold letters, slanted, as far apart as the regular ones.
    let plain = add
        .any()
        .then(|| glyph(sysfont::split_style(family).0, ch))
        .flatten();
    let for_columns = sysfont::is_for_columns(family);
    let built = sysfont::with_face(family, |face, index| {
        let gid = glyph_id(face, ch)?;
        let k = CAP_UNITS / capital_units(face, index);
        let lying = for_columns.then(|| Lying::of(face, gid, ch)).flatten();
        let gid = lying.as_ref().map_or(gid, |lying| lying.gid);

        let advance = face.glyph_hor_advance(gid).unwrap_or(0) as f32 * k;
        let mut fl = OutlineFlattener::new(k);
        // A glyph with no outline (e.g. space) still has a valid advance.
        outline_glyph_into(face, index, gid, &mut fl);
        fl.flush();
        let em = k * f32::from(face.units_per_em());
        simulate(&mut fl.contours, add, [0.0; 2], em);
        let mut extent = fl.extent_points();
        if let Some(lying) = &lying {
            let turned = |p: &mut [f32; 2]| *p = [lying.top * k - p[1], p[0] + lying.descent * k];
            fl.contours.iter_mut().flatten().chain(&mut extent).for_each(turned);
        }
        let fill_tris = triangulate_contours(&fl.contours);
        let (extent, advance) = match plain {
            Some(plain) => (plain.extent.clone(), plain.advance),
            None => (extent, lying.map_or(advance, |lying| lying.advance * k)),
        };

        Some(Arc::new(Glyph {
            extent,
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

/// A sign on its back, in a font for writing in columns (see
/// [`sysfont::for_columns`]): turned a quarter to the left, so that in a line that
/// runs downwards it stands. In the units of its font.
struct Lying {
    gid: ttf_parser::GlyphId,
    /// How high over the baseline its room starts, and how far under it the line
    /// reaches.
    top: f32,
    descent: f32,
    advance: f32,
}

impl Lying {
    /// `None` for a character that stays as it is (measured).
    fn of(face: &ttf_parser::Face, gid: ttf_parser::GlyphId, ch: char) -> Option<Self> {
        let in_columns = column_form(face, gid);
        if in_columns.is_none() && !lies_down(ch) {
            return None;
        }
        // An arrow or a line lies down as it is.
        let is_line = matches!(ch, '\u{2190}'..='\u{21FF}' | '\u{2500}'..='\u{257F}');
        let gid = in_columns.filter(|_| !is_line).unwrap_or(gid);
        let line = [face.typographic_ascender(), face.typographic_descender()];
        let [ascent, descent] = line.map(|height| height.map_or(0.0, f32::from));
        let bearing = face.glyph_ver_side_bearing(gid).zip(face.glyph_bounding_box(gid));
        Some(Self {
            gid,
            top: bearing.map_or(ascent, |(bearing, ink)| f32::from(bearing) + f32::from(ink.y_max)),
            descent,
            advance: face.glyph_ver_advance(gid).map_or(ascent - descent, f32::from),
        })
    }
}

/// Whether `ch` lies down in a font for columns whether it has a form of its own
/// for them or not: what is as wide as an ideograph, and the signs that go with
/// them (measured in eight fonts).
fn lies_down(ch: char) -> bool {
    is_full_width(ch)
        || matches!(
            ch,
            '\u{2013}'..='\u{2027}'   // dashes, quotes, dots
            | '\u{2030}'..='\u{205E}' // per mille, primes, marks
            | '\u{2103}' | '\u{2116}' | '\u{2122}'
            | '\u{2460}'..='\u{24FF}' // numbers and letters in circles
            | '\u{25A0}'..='\u{26FF}' // squares, circles, stars
        )
}

/// The form `gid` takes in a column, by the font's own `vert` table.
fn column_form(face: &ttf_parser::Face, gid: ttf_parser::GlyphId) -> Option<ttf_parser::GlyphId> {
    use ttf_parser::gsub::{SingleSubstitution, SubstitutionSubtable};
    let table = face.tables().gsub?;
    let vert = ttf_parser::Tag::from_bytes(b"vert");
    let lookups = table.features.into_iter().filter(|feature| feature.tag == vert);
    lookups
        .flat_map(|feature| feature.lookup_indices)
        .filter_map(|at| table.lookups.get(at))
        .flat_map(|lookup| lookup.subtables.into_iter::<SubstitutionSubtable>())
        .find_map(|subtable| match subtable {
            SubstitutionSubtable::Single(SingleSubstitution::Format1 { coverage, delta }) => {
                coverage.get(gid)?;
                Some(ttf_parser::GlyphId((i32::from(gid.0) + i32::from(delta)) as u16))
            }
            SubstitutionSubtable::Single(SingleSubstitution::Format2 {
                coverage,
                substitutes,
            }) => substitutes.get(coverage.get(gid)?),
            _ => None,
        })
}

/// Font-unit → 9-unit-em-box factor: the whole em square maps onto the text
/// height. This is how an SHX big font (`chineset.shx`, `hztxt.shx`, …)
/// sizes its ideographs — a CJK glyph is as tall as the text height and one
/// text height wide — so a TrueType glyph standing in for a missing big-font
/// glyph must use the same box, not the Latin cap height. Cap-height scaling
/// makes ideographs ~1.3–1.5× too big (1 em ≈ 1.3–1.5 cap heights in CJK
/// fonts), so every line of substituted Chinese text ran past its frame.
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

/// Whether `ch` fills a cell of a big font, as high as the text: a whole one, or
/// half of it, as the half-width kana.
pub fn is_in_cells(ch: char) -> bool {
    is_full_width(ch) || matches!(ch, '\u{FF61}'..='\u{FF9F}')
}

/// The narrow signs a text sets in an East Asian typeface when its own font
/// lacks them (measured).
pub fn is_east_asian_sign(ch: char) -> bool {
    matches!(
        ch,
        '\u{2150}'..='\u{21FF}'   // fractions, Roman numbers, arrows
        | '\u{2460}'..='\u{24FF}' // numbers and letters in circles or brackets
        | '\u{2600}'..='\u{26FF}' // stars, suits, notes
        | '\u{FF61}'..='\u{FF9F}' // half-width kana
    )
}

/// Font-unit → 9-unit-cap-height factor for a parsed face (see
/// [`capital_units`]).
fn cap_scale(face: &ttf_parser::Face, index: u32) -> f32 {
    CAP_UNITS / capital_units(face, index)
}

/// The glyph of `ch`. A symbol font maps its characters at U+F000 + code
/// (the Symbol font's bullet `·` is U+F0B7), so a character of the first 256
/// codes it has not at its own code is looked up there — only in a symbol
/// cmap (Windows platform, symbol encoding): other faces may keep unrelated
/// glyphs in that private-use range (CJK in Apple SD Gothic Neo, #3643). A
/// text may name the U+F0B7 itself, which only that cmap knows.
///
/// A font without the diameter sign of a `%%c` draws its `Ø` (measured).
pub fn glyph_id(face: &ttf_parser::Face, ch: char) -> Option<ttf_parser::GlyphId> {
    let own = face.glyph_index(ch).or_else(|| {
        let code = match u32::from(ch) {
            code @ 0..=0xFF => 0xF000 + code,
            code => code,
        };
        face.tables()
            .cmap?
            .subtables
            .into_iter()
            .filter(|table| {
                table.platform_id == ttf_parser::PlatformId::Windows && table.encoding_id == 0
            })
            .find_map(|table| table.glyph_index(code))
    });
    match ch {
        '\u{2205}' => own.or_else(|| glyph_id(face, 'Ø')),
        _ => own,
    }
}

/// The font units a TrueType text height spans, as the reference measures
/// it: the top of the capital A's outline (Times New Roman's apex rises above
/// its OS/2 cap height), or of the missing-glyph box of a font without an A;
/// else the OS/2 cap height, else 0.7 em. A symbol font's A sits at U+F041.
pub fn capital_units(face: &ttf_parser::Face, index: u32) -> f32 {
    face_facts(face, index).capital
}

fn capital_top(
    face: &ttf_parser::Face,
    index: u32,
    hinter: Option<&skrifa::outline::HintingInstance>,
) -> f32 {
    let top = |id| {
        let mut outline = OutlineFlattener::new(1.0);
        draw_outline(face, index, id, hinter, &mut outline);
        outline.flush();
        Some(outline.extent?[1][1]).filter(|top| *top > 0.0)
    };
    face.glyph_index('A')
        .or_else(|| {
            face.tables()
                .cmap?
                .subtables
                .into_iter()
                .find_map(|table| table.glyph_index(0xF041))
        })
        .and_then(top)
        .or_else(|| top(ttf_parser::GlyphId(0)))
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

/// What a family's lines go by, in 9-unit cap-height space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    /// How far the font's line box (`usWinAscent`, `usWinDescent`) reaches
    /// above and below the baseline: where an overline and an underline run,
    /// and how deep a bottom-justified text sits.
    pub ascent: f32,
    pub descent: f32,
    /// Average width of a letter (`xAvgCharWidth`) in units of the font, and
    /// one of them.
    average: f32,
    unit: f32,
}

impl LineMetrics {
    /// What a tracking factor adds after each letter: its share of the average
    /// width, in whole units of the font (measured).
    pub fn tracked(&self, tracking: f32) -> f32 {
        let share = (tracking - 1.0) * self.average;
        (share + 1e-3_f32.copysign(share)).trunc() * self.unit
    }
}

/// A value of a face's `OS/2` table, in font units.
fn os2_units(face: &ttf_parser::Face, at: usize) -> Option<f32> {
    let table = face.raw_face().table(ttf_parser::Tag::from_bytes(b"OS/2"))?;
    let bytes = table.get(at..at + 2)?;
    Some(f32::from(i16::from_be_bytes([bytes[0], bytes[1]])).abs())
}

/// How far the line box of a face reaches above and below the baseline, in
/// font units.
fn line_box(face: &ttf_parser::Face) -> [f32; 2] {
    [
        os2_units(face, 74).unwrap_or_else(|| f32::from(face.ascender())),
        os2_units(face, 76).unwrap_or_else(|| -f32::from(face.descender())),
    ]
}

/// The [`LineMetrics`] of `family`; of its plain face for a style it has no
/// face for, by which its letters are measured too.
pub fn line_metrics(family: &str) -> Option<LineMetrics> {
    if let Some(&hit) = line_metrics_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(family)
    {
        return hit;
    }
    let plain = match sysfont::simulated(family).any() {
        true => sysfont::split_style(family).0,
        false => family,
    };
    let computed = sysfont::with_face(plain, |face, index| {
        let k = CAP_UNITS / capital_units(face, index);
        let [ascent, descent] = line_box(face);
        let average = os2_units(face, 2).unwrap_or(f32::from(face.units_per_em()) * 0.5);
        LineMetrics {
            ascent: k * ascent,
            descent: k * descent,
            average,
            unit: k,
        }
    });
    line_metrics_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(family.to_string(), computed);
    computed
}

type LineMetricsCache = HashMap<String, Option<LineMetrics>>;

fn line_metrics_cache() -> &'static Mutex<LineMetricsCache> {
    static CACHE: OnceLock<Mutex<LineMetricsCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::default()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg(not(target_arch = "wasm32"))]
struct GlyphTopologyKey {
    font: cosmic_text::fontdb::ID,
    weight: u16,
    face_index: u32,
    glyph: u16,
    scale: u32,
    add: sysfont::Simulated,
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
    /// Font-unit -> 9-unit factor the outline was normalised with -- the
    /// exporter needs it to place the embedded glyph exactly over the
    /// outline's tile.
    pub k: f32,
    pub units_per_em: u16,
    /// Scale and shift (9-unit) of the outline along the line, for one that
    /// takes the room of another font's.
    pub along: [f32; 2],
}

#[cfg(not(target_arch = "wasm32"))]
impl GlyphSource {
    pub fn along(self, [scale, shift]: [f32; 2]) -> Self {
        let [own_scale, own_shift] = self.along;
        Self { along: [own_scale * scale, own_shift * scale + shift], ..self }
    }
}

/// Copy each font file once per process, bounded by LRU capacity.
#[cfg(not(target_arch = "wasm32"))]
fn blob_for(face: &ttf_parser::Face, index: u32) -> Arc<FontBlob> {
    const MAX_FONT_BLOBS: usize = 128;
    static BLOBS: OnceLock<Mutex<LruCache<FaceKey, Arc<FontBlob>>>> = OnceLock::new();
    let key = FaceKey::of(face, index);
    let mut blobs = BLOBS
        .get_or_init(|| {
            Mutex::new(LruCache::new(
                NonZeroUsize::new(MAX_FONT_BLOBS).unwrap_or(NonZeroUsize::MIN),
            ))
        })
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = blobs.get(&key) {
        return Arc::clone(existing);
    }
    let blob = Arc::new(FontBlob {
        data: face.raw_face().data.to_vec(),
        index,
        id: (key.len, key.index, key.checksum_adjustment),
    });
    blobs.put(key, Arc::clone(&blob));
    blob
}

/// `None` when the glyph embedded from the font file would not be the one
/// drawn here (see [`embeds_as_drawn`]): it is exported by its outline.
#[cfg(not(target_arch = "wasm32"))]
fn source_for(
    face: &ttf_parser::Face,
    index: u32,
    gid: ttf_parser::GlyphId,
    k: f32,
) -> Option<GlyphSource> {
    embeds_as_drawn(face, index, gid).then(|| GlyphSource {
        font: blob_for(face, index),
        gid: gid.0,
        k,
        units_per_em: face.units_per_em(),
        along: [1.0, 0.0],
    })
}

/// Whether a viewer given the font file draws `gid` as this file does. It sets
/// no cut of a variable font, and most run no instructions, so a glyph these
/// put together (an accent, a fraction) would fall apart. A font that needs
/// them for every glyph is known to viewers, and its outlines are too heavy
/// to write one by one.
#[cfg(not(target_arch = "wasm32"))]
fn embeds_as_drawn(face: &ttf_parser::Face, index: u32, gid: ttf_parser::GlyphId) -> bool {
    use skrifa::MetadataProvider;
    if !is_default_cut(face) {
        return false;
    }
    let facts = face_facts(face, index);
    let Some(hinter) = facts.hinter.as_ref() else {
        return true;
    };
    if skrifa::FontRef::from_index(face.raw_face().data, index)
        .is_ok_and(|font| font.outline_glyphs().require_interpreter())
    {
        return true;
    }
    let drawn = |hinter| {
        let mut outline = OutlineFlattener::new(1.0);
        draw_outline(face, index, gid, hinter, &mut outline);
        outline.flush();
        outline.contours
    };
    let (raw, finished) = (drawn(None), drawn(Some(hinter)));
    let near = |a: &[f32; 2], b: &[f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) <= 0.01 * facts.capital;
    raw.len() == finished.len()
        && raw.iter().zip(&finished).all(|(raw, finished)| {
            raw.len() == finished.len() && raw.iter().zip(finished).all(|(a, b)| near(a, b))
        })
}

#[cfg(not(target_arch = "wasm32"))]
type SourceCache = TwoGenCache<(String, char), Option<GlyphSource>>;

#[cfg(not(target_arch = "wasm32"))]
fn source_cache() -> &'static Mutex<SourceCache> {
    static CACHE: OnceLock<Mutex<SourceCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new((HashMap::default(), HashMap::default())))
}

/// Source of [`glyph`]`(family, ch)`: same face, same glyph, same scale.
/// Cached per `(family, char)`, like the glyph itself.
#[cfg(not(target_arch = "wasm32"))]
pub fn glyph_source(family: &str, ch: char) -> Option<GlyphSource> {
    let cache = source_cache();
    let lookup: &dyn GlyphKeyLookup = &(family, ch);
    if let Some(hit) = bounded_get(&cache.lock().unwrap_or_else(|e| e.into_inner()), lookup) {
        return hit.clone();
    }
    let for_columns = sysfont::is_for_columns(family);
    let built = if sysfont::simulated(family).any() {
        // The font has no such glyph: it is exported as drawn.
        None
    } else {
        sysfont::with_face(family, |face, index| {
            let gid = glyph_id(face, ch)?;
            if for_columns && Lying::of(face, gid, ch).is_some() {
                return None;
            }
            source_for(face, index, gid, CAP_UNITS / capital_units(face, index))
        })
        .flatten()
    };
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

/// Source of [`fallback_glyph`]`(ch, borrower)`.
#[cfg(not(target_arch = "wasm32"))]
pub fn fallback_source(ch: char, borrower: Borrower) -> Option<GlyphSource> {
    match lent("", ch, borrower) {
        Some((name, _)) => glyph_source(&name, ch),
        None => searched_source(ch, borrower),
    }
}

#[cfg(not(target_arch = "wasm32"))]
type SearchedCache = HashMap<(char, Borrower), Option<GlyphSource>>;

#[cfg(not(target_arch = "wasm32"))]
fn searched_cache() -> &'static Mutex<SearchedCache> {
    static CACHE: OnceLock<Mutex<SearchedCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::default()))
}

/// The face the fallback search settles on for `ch`, in a stroke font or in a
/// TrueType text. Cached per character, like the glyph itself.
#[cfg(not(target_arch = "wasm32"))]
fn searched_source(ch: char, borrower: Borrower) -> Option<GlyphSource> {
    let cache = searched_cache();
    let key = (ch, borrower);
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return hit.clone();
    }
    let built = pick_fallback(ch, borrower, true).and_then(|(_, source)| source);
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, built.clone());
    built
}

// ── Shaping ────────────────────────────────────────────────────────────────

/// One shaped glyph, positioned within its run. Strokes are in 9-unit space and
/// already carry the glyph's pen position (cumulative advance + shaping offset),
/// so the caller only applies the run's own transform.
pub struct PlacedGlyph {
    pub strokes: Vec<Vec<[f32; 2]>>,
    pub fill_tris: Vec<[f32; 2]>,
    /// The box the glyph is measured by (see [`Glyph::extent`]).
    pub extent: Box2,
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
    add: sysfont::Simulated,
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
                extent: [[1.0, 2.0], [3.0, 4.0]],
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
            add: Default::default(),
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
            add: Default::default(),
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

/// Give the shaper the fonts registered since it started: a drawing's own, or
/// a file the host supplied. Faces keep their ids, so what it has loaded and
/// the glyphs cached by face stay valid.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn refresh_shaper_fonts() {
    // Under its lock: of two refreshes at once, the later one stays.
    let mut system = font_system().lock().unwrap_or_else(|e| e.into_inner());
    *system.db_mut() = sysfont::shaper_database();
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
    static FS: OnceLock<Mutex<cosmic_text::FontSystem>> = OnceLock::new();
    FS.get_or_init(|| Mutex::new(sysfont::new_font_system()))
}

/// Lay out `text` in `family`: a script that needs it is shaped with
/// cosmic-text — joining, conjuncts, bidi reordering, and automatic font
/// fallback (a glyph the chosen family lacks is taken from another installed
/// font), each resulting glyph outlined from its *resolved* font; any other
/// text is set letter by letter (see [`set_plain`]). Normalized into 9-unit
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

    let built = if crate::text::web_font::requires_shaping(text) {
        build_shaped(family, text)
    } else {
        set_plain(family, text)
    }
    .map(Arc::new);
    shape_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            ShapeKey(family.to_string(), text.to_string()),
            built.clone(),
        );
    built
}

/// `text` as the reference sets it and the screen draws it: each character's
/// own glyph and advance, one after another. A font's own substitutions
/// (Segoe Script joins its letters by context), kerning and mark placement
/// stay out: they changed the widths a line is broken and placed by.
fn set_plain(family: &str, text: &str) -> Option<ShapedRun> {
    let mut run = ShapedRun {
        glyphs: Vec::new(),
        advance: 0.0,
        cells: Vec::with_capacity(text.len()),
    };
    for (start, ch) in text.char_indices().filter(|(_, ch)| *ch != LRM) {
        let pen = run.advance;
        let glyph = glyph(family, ch).or_else(|| ttf_fallback_glyph(family, ch));
        run.advance += match &glyph {
            _ if ch == ' ' => space_advance(family),
            Some(glyph) => glyph.advance,
            None => MISSING_ADVANCE,
        };
        run.cells
            .push((start, start + ch.len_utf8(), pen, run.advance));
        let Some(glyph) = glyph.filter(|glyph| !glyph.strokes.is_empty()) else {
            continue;
        };
        let placed = |p: &[f32; 2]| [p[0] + pen, p[1]];
        run.glyphs.push(
            PlacedGlyph {
                strokes: glyph
                    .strokes
                    .iter()
                    .map(|contour| contour.iter().map(placed).collect())
                    .collect(),
                fill_tris: glyph.fill_tris.iter().map(placed).collect(),
                extent: glyph
                    .extent
                    .iter()
                    .map(placed)
                    .fold(NO_BOX, |extent, p| joined(extent, [p, p])),
            }
            .into(),
        );
    }
    (run.advance > 0.0 || !run.glyphs.is_empty()).then_some(run)
}

/// Pen advance of a character no font draws (9-unit).
pub const MISSING_ADVANCE: f32 = 6.0;

/// Pen advance of a space in `family` (9-unit), a sensible blank if the font
/// has none.
pub fn space_advance(family: &str) -> f32 {
    glyph(family, ' ')
        .map(|space| space.advance)
        .filter(|advance| *advance > 0.0)
        .unwrap_or(4.5)
}

/// The text a character is lent to, when its own font lacks it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Borrower {
    true_type: bool,
    /// The one of the [`EAST_ASIAN`] typefaces that lends first: that of the
    /// country of the big font beside its font.
    beside: Option<&'static str>,
}

impl Borrower {
    /// A text in strokes.
    pub fn strokes(beside: Option<&'static str>) -> Self {
        Self { true_type: false, beside }
    }

    /// A text in the typeface `family`: one that lends passes on what it lacks.
    fn typeface(family: &str) -> Self {
        let family = sysfont::split_style(family).0;
        let own = |name: &&&str| name.eq_ignore_ascii_case(family);
        Self { true_type: true, beside: EAST_ASIAN.iter().find(own).copied() }
    }
}

type FallbackCache = HashMap<(char, Borrower), Option<Arc<Glyph>>>;

fn fallback_cache() -> &'static Mutex<FallbackCache> {
    static CACHE: OnceLock<Mutex<FallbackCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::default()))
}

/// What the [`lenders`] have for `borrower`, in the weight and the slant of
/// `family`, and the name of that face: no blank, which takes its room only, and
/// for strokes neither an ideograph nor kana, which stand for those of a big font
/// (see [`fallback_scale`]).
fn lent(family: &str, ch: char, borrower: Borrower) -> Option<(String, Arc<Glyph>)> {
    if is_blank(ch) || (is_in_cells(ch) && !borrower.true_type) {
        return None;
    }
    lenders(ch, borrower.beside)
        .iter()
        .find_map(|name| lent_by(name, family, ch))
}

/// What a blank or a mark is in a text whose font lacks it. A blank takes the
/// room it has in the typeface that lends it, or that of a missing character
/// there when none has it, and an ideographic one that of an ideograph; a mark
/// takes none (measured).
fn lent_blank(ch: char, borrower: Borrower) -> Option<Glyph> {
    let room = |own: bool| {
        lenders(ch, borrower.beside).iter().find_map(|name| {
            let room = |face: &ttf_parser::Face, index| {
                let gid = if own { glyph_id(face, ch)? } else { ttf_parser::GlyphId(0) };
                let units = f32::from(face.glyph_hor_advance(gid)?);
                Some(units * CAP_UNITS / capital_units(face, index))
            };
            sysfont::with_face(name, room).flatten()
        })
    };
    let advance = match ch {
        _ if is_mark(ch) => 0.0,
        _ if ch.is_control() => return None,
        _ if is_full_width(ch) && borrower.true_type => CAP_UNITS * IDEOGRAPH,
        _ if is_full_width(ch) => CAP_UNITS,
        _ => room(true).or_else(|| room(false))?,
    };
    Some(Glyph {
        strokes: Vec::new(),
        advance,
        fill_tris: Vec::new(),
        extent: Vec::new(),
    })
}

/// Last-resort glyph for a character missing from a stroke font: the one
/// [`lent`] to it, else a [`stand_in`].
///
/// The result is a filled-outline glyph, so it visually differs from the
/// surrounding single-stroke text — accepted as the price of covering scripts
/// no stroke font provides.
pub fn fallback_glyph(ch: char, borrower: Borrower) -> Option<Arc<Glyph>> {
    match lent("", ch, borrower) {
        Some((_, glyph)) => Some(glyph),
        None => stand_in(ch, borrower),
    }
}

/// The glyph of a character none of the [`lenders`] has: let cosmic-text pick
/// whichever installed font covers it, then outline it from that font as large
/// as [`fallback_scale`] says. Returns `None` if no system font has the
/// character. Cached per character.
fn stand_in(ch: char, borrower: Borrower) -> Option<Arc<Glyph>> {
    let key = (ch, borrower);
    if let Some(hit) = fallback_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return hit.clone();
    }
    let built = if is_blank(ch) {
        lent_blank(ch, borrower)
    } else {
        build_fallback(ch, borrower)
    }
    .map(Arc::new);
    fallback_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, built.clone());
    built
}

/// The drafting font that lends the signs of the text editor's symbol menu.
pub const SIGNS_LENDER: &str = "ISOCPEUR";

/// The typefaces of East Asia that lend.
const EAST_ASIAN: [&str; 2] = ["SimSun", "MS PGothic"];

/// Whether the installed typeface `name` draws `ch`.
pub fn draws(name: &str, ch: char) -> bool {
    glyph(name, ch).is_some_and(|glyph| !glyph.strokes.is_empty())
}

/// The typefaces a text takes `ch` from when its own font lacks it: the first
/// of them that has it. `beside` a big font they are the East Asian ones, that of
/// its country first (measured, in stroke and in TrueType fonts).
fn lenders(ch: char, beside: Option<&'static str>) -> &'static [&'static str] {
    match ch {
        '²' | '³' | '₂' | 'ɸ' | 'Δ' | 'Ω' | '\u{2126}' | '℄' | '⅊' | '∠' | '≈' | '≠' | '≡'
        | '\u{E100}'..='\u{E102}' | '\u{E200}' => &[SIGNS_LENDER, "Arial", "SimSun"],
        // Units in one character: ㎡, ㎏.
        '\u{3300}'..='\u{33FF}' => &["MS PGothic", "SimSun", "Arial"],
        _ if beside == Some("MS PGothic") => &["MS PGothic", "SimSun", "Arial"],
        _ if beside.is_some() || is_full_width(ch) || is_east_asian_sign(ch) => {
            &["SimSun", "MS PGothic", "Arial"]
        }
        _ => &["Arial", "SimSun"],
    }
}

/// Whether `ch` is one of the signs of the text editor's symbol menu that only a
/// drafting font lends.
pub fn is_menu_sign(ch: char) -> bool {
    lenders(ch, None)[0] == SIGNS_LENDER
}

/// The typeface that lends `ch` to a text whose font lacks it, installed or
/// known by its letters. What Arial would lend comes from the one `in_force`, if
/// it has it (measured). The first one that is installed passes on what none of
/// the [`lenders`] has but another font does, and so does Arial where an
/// ideograph is up to the font of this computer; `None` when there is no font for
/// it.
pub fn lender(
    ch: char,
    in_force: Option<&'static str>,
    beside: Option<&'static str>,
) -> Option<&'static str> {
    if is_full_width(ch) && !lends_ideographs() {
        return fallback_glyph(ch, Borrower::strokes(beside)).map(|_| "Arial");
    }
    let lenders = lenders(ch, beside);
    let in_force = in_force.filter(|_| lenders[0] == "Arial");
    let has = |name: &&'static str| {
        let face = Face::resolve(&format!("{name}{}", sysfont::STYLE_SEP));
        let glyph = face.own_glyph(ch);
        glyph.is_some_and(|glyph| !glyph.strokes.is_empty())
    };
    if let Some(name) = in_force.into_iter().chain(lenders.iter().copied()).find(has) {
        return Some(name);
    }
    fallback_glyph(ch, Borrower::strokes(beside))?;
    lenders.iter().find(|name| sysfont::has_family(name)).copied()
}

/// Whether the [`lenders`] lend their ideographs here. They draw them the way
/// of mainland China, so a computer of a place that writes them otherwise keeps
/// the font of its own.
#[cfg(not(target_arch = "wasm32"))]
fn lends_ideographs() -> bool {
    static LENDS: OnceLock<bool> = OnceLock::new();
    *LENDS.get_or_init(|| {
        let fonts = font_system().lock().unwrap_or_else(|e| e.into_inner());
        let locale = fonts.locale();
        !["ja", "ko", "zh-TW", "zh-HK", "zh-MO", "zh-Hant"]
            .iter()
            .any(|other| locale.starts_with(other))
    })
}

#[cfg(target_arch = "wasm32")]
fn lends_ideographs() -> bool {
    false
}

/// The glyph of `ch` in `lender`, in the weight and the slant of `family`, and
/// the name that face goes by.
fn lent_by(lender: &str, family: &str, ch: char) -> Option<(String, Arc<Glyph>)> {
    if is_full_width(ch) && !lends_ideographs() {
        return None;
    }
    let (_, bold, italic) = sysfont::split_style(family);
    let name = sysfont::styled_family(lender, bold, italic).unwrap_or_else(|| lender.to_string());
    glyph(&name, ch)
        .filter(|glyph| !glyph.strokes.is_empty())
        .map(|glyph| (name, glyph))
}

/// The em of an ideograph that is lent to a TrueType text, in text heights: a
/// capital stands seven tenths of it high.
const IDEOGRAPH: f32 = 10.0 / 7.0;

/// Font-unit → 9-unit factor of a font the fallback search finds `ch` in.
///
/// Among strokes an ideograph stands for one of a big font, which fills the text
/// height, and anything else goes by the capitals of its font, which line it up
/// with the letters about it. In TrueType text an ideograph is taller than the
/// Latin capitals (#4077): it is one of a typeface whose capitals are seven tenths
/// of the em high, whatever the font of the text. Anything else is as large as
/// makes the lines of its font as high as those of the typeface that would have
/// lent it (both measured).
fn fallback_scale(ch: char, borrower: Borrower) -> impl Fn(&ttf_parser::Face, u32) -> f32 {
    let true_type = borrower.true_type;
    let lines = lenders(ch, borrower.beside)
        .iter()
        .find_map(|name| line_metrics(name).filter(|_| true_type))
        .map(|lines| lines.ascent + lines.descent);
    move |face, index| match lines.map(|lines| lines / line_box(face).iter().sum::<f32>()) {
        _ if is_full_width(ch) && true_type => em_scale(face) * IDEOGRAPH,
        _ if is_in_cells(ch) && !true_type => em_scale(face),
        Some(scale) if scale.is_finite() => scale,
        _ => cap_scale(face, index),
    }
}

/// The glyph of a character TrueType `family` lacks: the one [`lent`] to it, else
/// a [`stand_in`], which leans in an italic.
pub fn ttf_fallback_glyph(family: &str, ch: char) -> Option<Arc<Glyph>> {
    let borrower = Borrower::typeface(family);
    if let Some((_, glyph)) = lent(family, ch, borrower) {
        return Some(glyph);
    }
    let glyph = stand_in(ch, borrower)?;
    match sysfont::split_style(family) {
        (.., true) => Some(Arc::new(leaning(&glyph))),
        _ => Some(glyph),
    }
}

/// Source of [`ttf_fallback_glyph`]`(family, ch)`.
#[cfg(not(target_arch = "wasm32"))]
pub fn ttf_fallback_source(family: &str, ch: char) -> Option<GlyphSource> {
    let borrower = Borrower::typeface(family);
    if let Some((name, _)) = lent(family, ch, borrower) {
        return glyph_source(&name, ch);
    }
    if is_blank(ch) {
        let lenders = lenders(ch, borrower.beside);
        return lenders.iter().find_map(|name| glyph_source(name, ch));
    }
    searched_source(ch, borrower).filter(|_| !sysfont::split_style(family).2)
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
    let computed = sysfont::with_face(family, |face, index| {
        (face.units_per_em() as f32, capital_units(face, index))
    });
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
    shape_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    primary_metrics_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    line_metrics_cache()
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
        // An export embeds the font a glyph comes from now.
        let mut sources = source_cache().lock().unwrap_or_else(|e| e.into_inner());
        sources.0.clear();
        sources.1.clear();
        let mut searched = searched_cache().lock().unwrap_or_else(|e| e.into_inner());
        searched.clear();
    }
    crate::text::font_face::clear_fitted_faces();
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
                let draws = sysfont::with_face(&family, |face, _| glyph_id(face, ch))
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
            let Some(glyph) = fallback_glyph(ch, Borrower::strokes(None)) else {
                continue; // no font on this host covers it at all
            };
            assert!(
                !glyph.strokes.is_empty() || !glyph.fill_tris.is_empty(),
                "'{ch}' resolved to a glyph with no outline"
            );
        }
    }
}

/// Last-resort glyph for a character missing from the font of `borrower`:
/// whatever this machine can draw it with, as large as [`fallback_scale`] says,
/// or `None` when nothing installed has the character. Cached per character.
///
/// The result is a filled-outline glyph, so it visually differs from the
/// surrounding single-stroke text — accepted as the price of covering scripts
/// no stroke font provides.
#[cfg(not(target_arch = "wasm32"))]
fn build_fallback(ch: char, borrower: Borrower) -> Option<Glyph> {
    let (mut glyph, _) = pick_fallback(ch, borrower, false)?;
    // What none of the lenders has counts by its room, wherever its ink stands
    // (measured). One that is not here may have it, and it goes by its ink there.
    let lacks = |name: &&str| sysfont::has_family(name) && !draws(name, ch);
    if borrower.true_type && lenders(ch, borrower.beside).iter().all(lacks) {
        glyph.extent = vec![[0.0; 2], [glyph.advance, 0.0]];
    }
    Some(glyph)
}

/// The fallback glyph for `ch` together with the face it came from -- the
/// same search for both, so the glyph drawn on screen and the font an
/// exporter embeds can never disagree.
///
/// The source holds a copy of the whole font file, so it is built only when
/// asked for (`with_source`, an exporter): drawing on screen never keeps one.
#[cfg(not(target_arch = "wasm32"))]
fn pick_fallback(
    ch: char,
    borrower: Borrower,
    with_source: bool,
) -> Option<(Glyph, Option<GlyphSource>)> {
    let scale = fallback_scale(ch, borrower);
    let outline = |face: &ttf_parser::Face, index| {
        outline_char(face, index, ch, scale(face, index), with_source)
    };
    // One font for all of East Asia: the first that lists a bracket or a full stop
    // of it may be one for another script, where it is narrower.
    let is_east_asian = is_full_width(ch) || is_east_asian_sign(ch);
    is_east_asian
        .then(|| outline_from_fallback_face('中', outline))
        .flatten()
        .or_else(|| outline_from_fallback_face(ch, outline))
        .or_else(|| installed_family_glyph(ch, outline))
}

/// Outline `ch` from a parsed face, in the 9-unit text space (`k` of them to a
/// font unit).
///
/// A face can answer with a glyph id and no outline at all — macOS's system font
/// does, for every character, because ttf-parser reads no contours out of it —
/// so an empty outline is not an answer and the caller has to keep looking.
#[cfg(not(target_arch = "wasm32"))]
fn outline_char(
    face: &ttf_parser::Face,
    index: u32,
    ch: char,
    k: f32,
    with_source: bool,
) -> Option<(Glyph, Option<GlyphSource>)> {
    let gid = glyph_id(face, ch)?;
    let advance = face.glyph_hor_advance(gid).unwrap_or(0) as f32 * k;
    let mut fl = OutlineFlattener::new(k);
    outline_glyph_into(face, index, gid, &mut fl);
    fl.flush();
    let fill_tris = triangulate_contours(&fl.contours);
    if fl.contours.is_empty() && fill_tris.is_empty() {
        return None;
    }
    let glyph = Glyph {
        extent: fl.extent_points(),
        strokes: fl.contours,
        advance,
        fill_tris,
    };
    let source = with_source
        .then(|| source_for(face, index, gid, k))
        .flatten();
    Some((glyph, source))
}

/// What `outline` makes of the face cosmic-text picks for `ch`: it knows the
/// platform's fallback order and shapes its way through ligatures and joining.
#[cfg(not(target_arch = "wasm32"))]
fn outline_from_fallback_face<T>(
    ch: char,
    outline: impl Fn(&ttf_parser::Face, u32) -> Option<T>,
) -> Option<T> {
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
            let face = sysfont::parse_face(g.font_id, font.data(), face_index)?;
            if let Some(outlined) = outline(&face, face_index) {
                return Some(outlined);
            }
        }
    }
    None
}

/// What `outline` makes of the first installed family that draws `ch` — the net under
/// cosmic-text, whose fallback list is the platform's own handful of names (on
/// macOS: `.SF NS`, `Menlo`, `Apple Color Emoji`, `Geneva`, `Arial Unicode MS`)
/// and covers neither Cyrillic nor Greek, however many fonts the machine has
/// that do.
#[cfg(not(target_arch = "wasm32"))]
fn installed_family_glyph<T>(
    ch: char,
    outline: impl Fn(&ttf_parser::Face, u32) -> Option<T>,
) -> Option<T> {
    families_listing(ch)
        .iter()
        .find_map(|family| sysfont::with_face(family, &outline).flatten())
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
            let ranges = sysfont::with_face(&family, |face, _| {
                let mut codes = Vec::new();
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
fn build_fallback(ch: char, borrower: Borrower) -> Option<Glyph> {
    let script = crate::text::web_font::script_of(ch)?;
    let bytes = crate::text::web_font::request(script)?;
    let face_count = ttf_parser::fonts_in_collection(&bytes).unwrap_or(1);
    let (face_index, face, gid) = (0..face_count).find_map(|face_index| {
        let face = ttf_parser::Face::parse(&bytes, face_index).ok()?;
        let gid = face.glyph_index(ch)?;
        Some((face_index, face, gid))
    })?;
    let k = fallback_scale(ch, borrower)(&face, face_index);
    let advance = face.glyph_hor_advance(gid).unwrap_or(0) as f32 * k;
    let mut fl = OutlineFlattener::new(k);
    outline_glyph_into(&face, face_index, gid, &mut fl);
    fl.flush();
    if fl.contours.is_empty() {
        return None;
    }
    let fill_tris = triangulate_contours(&fl.contours);
    Some(Glyph {
        extent: fl.extent_points(),
        strokes: fl.contours,
        advance,
        fill_tris,
    })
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
    let cap = capital_units(&primary_face, 0);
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
                &face,
                face_index,
                ttf_parser::GlyphId(glyph.glyph_id),
                &mut flattener,
            );
            flattener.flush();
            let Some(extent) = flattener.extent else {
                continue;
            };
            let fill_tris = triangulate_contours(&flattener.contours);
            glyphs.push(PlacedGlyph {
                strokes: flattener.contours,
                fill_tris,
                extent,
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
    let shaper_face = sysfont::shaper_face(family);
    let add = sysfont::simulated(family);

    let mut fs = font_system().lock().unwrap_or_else(|e| e.into_inner());
    let attrs = match &shaper_face {
        Some((name, stretch, weight, style)) => Attrs::new()
            .family(Family::Name(name))
            .stretch(*stretch)
            .weight(*weight)
            .style(*style),
        None => Attrs::new(),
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
                    if let Some(face) = sysfont::parse_face(g.font_id, font.data(), face_index) {
                        let capital = capital_units(&face, face_index);
                        primary_metrics = Some((face.units_per_em() as f32, capital));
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
                add,
            };
            if let Some(glyph) = positioned_glyph_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&key)
            {
                glyphs.push(glyph);
                continue;
            }
            let Some(face) = sysfont::parse_face(g.font_id, font.data(), face_index) else {
                continue;
            };
            let mut fl = OutlineFlattener::new(scale_g);
            fl.offset = [pen_x, pen_y];
            outline_glyph_into(&face, face_index, ttf_parser::GlyphId(g.glyph_id), &mut fl);
            fl.flush();
            if let Some(extent) = fl.extent {
                simulate(&mut fl.contours, add, [pen_x, pen_y], scale_g * upem_g);
                let topo_key = GlyphTopologyKey {
                    font: g.font_id,
                    weight: g.font_weight.0,
                    face_index,
                    glyph: g.glyph_id,
                    scale: scale_g.to_bits(),
                    add,
                };
                let fill_tris = triangulate_contours_cached(topo_key, &fl.contours);
                let glyph = Arc::new(PlacedGlyph {
                    strokes: fl.contours,
                    fill_tris,
                    extent,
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
        let Some(g) = fallback_glyph('中', Borrower::strokes(None)) else {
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
            outline_glyph_into(&face, index, gid, &mut fl);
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
    fn a_font_that_needs_its_instructions_is_embedded_and_runs_them() {
        // DFKai-SB and MingLiU are on FreeType's / skrifa's tricky list;
        // Microsoft JhengHei is not.
        for (file, needs) in [
            ("kaiu.ttf", true),
            ("mingliu.ttc", true),
            ("msjh.ttc", false),
        ] {
            let Some(data) = windows_font(file) else {
                eprintln!("{file} not installed; skipping");
                continue;
            };
            assert_eq!(require_interpreter(&data, 0), needs, "{file}");
            let face = ttf_parser::Face::parse(&data, 0).unwrap();
            assert!(face_facts(&face, 0).hinter.is_some(), "{file}");
            let gid = face.glyph_index('自').unwrap();
            assert!(embeds_as_drawn(&face, 0, gid), "{file}");
        }
    }

    #[test]
    fn kaiu_zi_goes_through_the_interpreter_and_stays_in_the_em() {
        // Raw DFKai-SB outlines drop strokes ('自' renders as '目'); the hinted
        // path must produce a different outline, in font units, filling most
        // of the em square.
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
        // '自' is narrow (~0.47 em) but ~0.8 em tall.
        assert!(y1 - y0 > 0.6 * upem, "ideograph too short: {}", y1 - y0);
        assert!(x1 - x0 > 0.3 * upem, "ideograph too narrow: {}", x1 - x0);

        // The public entry point must use the hinted path too.
        if let Some(g) = glyph("DFKai-SB", '自') {
            let gid = face.glyph_index('自').unwrap();
            let mut fl = OutlineFlattener::new(cap_scale(&face, 0));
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
    fn instructions_leave_a_finished_outline_as_it_is() {
        // Run at one pixel per font unit they have nothing to round.
        let Some(msjh) = windows_font("msjh.ttc") else {
            eprintln!("msjh.ttc not installed; skipping");
            return;
        };
        for ch in "自保持接觸器線圈AgQ1".chars() {
            let (drawn, raw) = (contours(&msjh, 0, ch, true), contours(&msjh, 0, ch, false));
            assert_eq!(drawn.len(), raw.len(), "msjh '{ch}'");
            for (a, b) in drawn.iter().flatten().zip(raw.iter().flatten()) {
                let moved = (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
                assert!(moved <= 1.0, "msjh '{ch}' moved by {moved}");
            }
        }
    }

    use crate::text::test_font::{words, Letter, TestFont};

    /// The box of what a glyph draws and the one it is measured by, in units
    /// of the test font, whose capital A is 700 tall.
    fn boxes(glyph: &Glyph) -> [[i32; 4]; 2] {
        let around = |points: &mut dyn Iterator<Item = &[f32; 2]>| {
            let [low, high] = points.fold(NO_BOX, |extent, p| joined(extent, [*p, *p]));
            [low[0], low[1], high[0], high[1]].map(units)
        };
        [
            around(&mut glyph.strokes.iter().flatten()),
            around(&mut glyph.extent.iter()),
        ]
    }

    fn units(v: f32) -> i32 {
        (v * 700.0 / 9.0).round() as i32
    }

    fn bars() -> Vec<Letter> {
        vec![
            Letter::bar(None, (50, 0), (450, 600)),
            Letter::bar('A', (100, 0), (300, 700)),
        ]
    }

    /// The box of a letter holds the control points of its curves and leaves
    /// out a contour of a single point, and the letter stands where its font
    /// states, not where its outline was drawn.
    #[test]
    fn a_letter_is_placed_by_its_bearing_and_measured_by_its_points() {
        let mut letters = bars();
        letters.push(Letter {
            ch: Some('B'),
            advance: 500,
            bearing: 40,
            // A curve that reaches half way to its control point, and a point
            // on its own far above.
            contours: vec![
                vec![(100, 0, true), (200, 400, false), (300, 0, true)],
                vec![(900, 900, true)],
            ],
            program: Vec::new(),
        });
        let family = TestFont::new("Bearing Test", letters).register("Bearing-Test.ttf");
        let b = glyph(&family, 'B').expect("a glyph");
        assert_eq!(boxes(&b), [[40, 0, 240, 200], [40, 0, 240, 400]]);
        assert_eq!(units(b.advance), 500);
    }

    /// In a font for columns the signs of East Asia lie on their backs: `中`, 1 to
    /// 5 wide and 7 high, from the top of the line, 10 over the baseline, on. The
    /// bracket takes the form that `vert` has for it, and letters stand (measured).
    #[test]
    fn the_signs_of_a_font_for_columns_lie_down() {
        const VERT: [i16; 25] = [
            1, 0, 10, 12, 26, // where the three lists are
            0, // no scripts
            1, 0x7665, 0x7274, 8, 0, 1, 0, // `vert`, with the lookup 0
            1, 4, 1, 0, 1, 8, // that one, with one table:
            1, 6, 1, 1, 1, 3, // the glyph 3 becomes the next one
        ];
        let letters = vec![
            Letter::bar(None, (100, 0), (500, 700)),
            Letter::bar('A', (100, 0), (500, 700)),
            Letter::bar('中', (100, 0), (500, 700)),
            Letter::bar('(', (100, 0), (200, 700)),
            Letter::bar(None, (0, 0), (300, 200)),
        ];
        let mut font = TestFont::new("Ocs Columns", letters);
        font.tables = vec![(*b"GSUB", VERT.iter().flat_map(|word| word.to_be_bytes()).collect())];
        let family = font.register("Ocs-Columns.ttf");
        let drawn = |family: &str, ch| {
            let glyph = glyph(family, ch).expect("a glyph");
            let ends = glyph.extent.iter().chain(glyph.strokes.iter().flatten());
            let ends = ends.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |e, p| {
                [e[0].min(p[0]), e[1].min(p[1]), e[2].max(p[0]), e[3].max(p[1])]
            });
            let hundreds = |units: f32| (units * 7.0 / CAP_UNITS * 10.0).round() / 10.0;
            (ends.map(hundreds), hundreds(glyph.advance))
        };
        let columns = sysfont::for_columns(&family);
        assert_eq!(drawn(&columns, 'A'), drawn(&family, 'A'));
        assert_eq!(drawn(&family, '中'), ([1.0, 0.0, 5.0, 7.0], 6.0));
        assert_eq!(drawn(&columns, '中'), ([3.0, -1.5, 10.0, 2.5], 12.5));
        assert_eq!(drawn(&columns, '('), ([8.0, -2.5, 10.0, 0.5], 12.5));
    }

    /// A blank the font lacks takes the room it has in the typeface that
    /// lends it, and a mark takes none; neither draws anything.
    #[test]
    fn a_blank_takes_the_room_it_has_where_it_is_lent() {
        let family = TestFont::new("Blank Test", bars()).register("Blank-Test.ttf");
        let room = |ch| {
            let blank = ttf_fallback_glyph(&family, ch).expect("a blank");
            assert!(blank.strokes.is_empty() && blank.fill_tris.is_empty(), "{ch:?}");
            blank.advance
        };
        for mark in ['\u{200D}', '\u{200E}', '\u{2060}', '\u{FEFF}'] {
            assert_eq!(room(mark), 0.0, "{mark:?}");
        }
        for blank in ['\u{2003}', '\u{2009}'] {
            if let Some(own) = glyph(lenders(blank, None)[0], blank) {
                assert_eq!(room(blank), own.advance, "{blank:?}");
            }
        }
    }

    /// What none of the typefaces that lend has comes from any font with it,
    /// its lines as high as theirs, and counts by its room. One that is not here
    /// may have it.
    #[test]
    fn a_sign_that_nobody_lends_goes_by_its_lines() {
        // Nothing stands at this code, so no other font has it.
        let sign = '\u{20CF}';
        let lenders = lenders(sign, None);
        if !lenders.iter().all(|name| sysfont::has_family(name)) {
            return;
        }
        let lines = lenders.iter().find_map(|name| line_metrics(name)).expect("lines");
        let letters = [bars(), vec![Letter::bar(sign, (100, -100), (500, 900))]].concat();
        TestFont::new("Ocs Sign Test", letters).register("Ocs-Sign-Test.ttf");
        let glyph = ttf_fallback_glyph("Plain", sign).expect("a glyph");
        let scale = (lines.ascent + lines.descent) / 1250.0;
        let ink = glyph.strokes.iter().flatten().fold(NO_BOX, |ink, p| joined(ink, [*p, *p]));
        let want = [[100.0 * scale, -100.0 * scale], [500.0 * scale, 900.0 * scale]];
        for (got, want) in ink.concat().into_iter().zip(want.concat()) {
            assert!((got - want).abs() < 1e-3, "{ink:?} {want:?}");
        }
        assert!((glyph.advance - 600.0 * scale).abs() < 1e-3, "{}", glyph.advance);
        assert_eq!(glyph.extent, [[0.0; 2], [glyph.advance, 0.0]]);
    }

    /// The text height is the height of the capital A, and of the missing
    /// glyph in a font with no A.
    #[test]
    fn text_height_is_the_capital_a() {
        let height = |letters: Vec<Letter>, name: &str, ch: char| {
            let family = TestFont::new(name, letters).register(&format!("{name}.ttf"));
            let glyph = glyph(&family, ch).expect("a glyph");
            glyph.extent.iter().fold(0.0_f32, |top, p| top.max(p[1]))
        };
        let with = |letter: Letter| [bars(), vec![letter]].concat();
        let taller = Letter::bar('H', (100, 0), (300, 770));
        assert!((height(with(taller.clone()), "Height Test", 'A') - 9.0).abs() < 1e-4);
        assert!((height(with(taller.clone()), "Height Test 2", 'H') - 9.9).abs() < 1e-4);
        let without = vec![bars().remove(0), taller];
        assert!((height(without, "Height Test 3", 'H') - 11.55).abs() < 1e-4);
    }

    /// The letters of a symbol font sit at 0xF000 and up, and a drawing asks
    /// for them by the plain character.
    #[test]
    fn a_symbol_font_is_reached_by_its_characters() {
        let font = TestFont {
            symbol: true,
            ..TestFont::new("Symbol Test", bars())
        };
        let family = font.register("Symbol-Test.ttf");
        for ch in ['A', '\u{F041}'] {
            let glyph = glyph(&family, ch).expect("a glyph");
            assert_eq!(boxes(&glyph)[0], [100, 0, 300, 700], "{ch:?}");
        }
        assert!(glyph(&family, 'B').is_none());
    }

    /// A font draws its `Ø` for a diameter sign it lacks, a symbol font too.
    #[rstest::rstest]
    #[case("Diameter Test 1", false, None, 600)]
    #[case("Diameter Test 2", true, None, 600)]
    #[case("Diameter Test 3", false, Some('\u{2205}'), 500)]
    fn a_diameter_sign_is_the_fonts_own_or_its_letter(
        #[case] name: &str,
        #[case] symbol: bool,
        #[case] own: Option<char>,
        #[case] top: i32,
    ) {
        let mut letters = bars();
        letters.push(Letter::bar('Ø', (100, 0), (300, 600)));
        letters.extend(own.map(|ch| Letter::bar(ch, (100, 0), (300, 500))));
        let font = TestFont { symbol, ..TestFont::new(name, letters) };
        let family = font.register(&format!("{name}.ttf"));
        let sign = glyph(&family, '\u{2205}').expect("a sign");
        assert_eq!(boxes(&sign)[0], [100, 0, 300, top]);
    }

    /// The program of a glyph runs with a pixel to the unit: this one moves
    /// the upper left corner up by 100 of them, 64 parts to the pixel.
    #[test]
    fn the_instructions_of_a_glyph_run_at_a_pixel_to_the_unit() {
        let mut letters = bars();
        // SVTCA[y], PUSHB 1, PUSHW 6400, SHPIX.
        let program = [&[0x00, 0xB0, 1, 0xB8][..], &words(&[6400]), &[0x38]].concat();
        letters.push(Letter {
            program,
            ..Letter::bar('B', (100, 0), (300, 500))
        });
        let family = TestFont::new("Program Test", letters).register("Program-Test.ttf");
        let b = glyph(&family, 'B').expect("a glyph");
        assert_eq!(boxes(&b)[0], [100, 0, 300, 600]);
        assert!(
            glyph_source(&family, 'B').is_none(),
            "an embedded font would draw it unmoved"
        );
        assert!(glyph_source(&family, 'A').is_some());
    }

    /// A family with no bold face is widened by a fiftieth of its em, up and
    /// to the right, and brought back to its height; one with no italics
    /// leans 0.34. Neither changes what a line is measured by, and neither is
    /// in the font for a PDF to embed.
    #[test]
    fn a_missing_bold_or_italic_is_drawn_and_not_measured() {
        let family = TestFont::new("Plain Test", bars()).register("Plain-Test.ttf");
        let plain = glyph(&family, 'A').expect("a glyph");
        assert!(glyph_source(&family, 'A').is_some());
        // 100 and 320 of a letter 720 tall.
        for (add_bold, add_italic, drawn) in [
            (true, false, [97, 0, 311, 700]),
            (false, true, [100, 0, 300 + 238, 700]),
            (true, true, [97, 0, 311 + 238, 700]),
        ] {
            let name = sysfont::styled_family(&family, add_bold, add_italic).expect("a name");
            let styled = glyph(&name, 'A').expect("a glyph");
            assert_eq!(boxes(&styled)[0], drawn, "{add_bold} {add_italic}");
            assert_eq!(styled.extent, plain.extent);
            assert_eq!(styled.advance, plain.advance);
            assert!(glyph_source(&name, 'A').is_none());
            // The screen and a dimension's text come from the same letters.
            let run = shape_run(&name, "AA").expect("a run");
            assert_eq!(run.advance, 2.0 * plain.advance);
            assert_eq!(run.glyphs[0].strokes, styled.strokes);
        }
    }

    /// A family with a bold face and no italics draws its bold italics with
    /// the bold letters, set as far apart as the regular ones.
    #[test]
    fn a_missing_bold_italic_keeps_the_regular_spacing() {
        let family = TestFont::new("Half Test", bars()).register("Half-Test.ttf");
        let mut heavy = bars();
        heavy[1] = Letter::bar('A', (80, 0), (520, 700));
        TestFont {
            weight: 700,
            ..TestFont::new("Half Test", heavy)
        }
        .register("Half-Test-Bold.ttf");
        let name = |bold, italic| sysfont::styled_family(&family, bold, italic).expect("a name");
        let bold = glyph(&name(true, false), 'A').expect("a glyph");
        assert_eq!((boxes(&bold)[0][2], units(bold.advance)), (520, 600));
        let both = glyph(&name(true, true), 'A').expect("a glyph");
        assert_eq!(boxes(&both), [[80, 0, 520 + 238, 700], [100, 0, 300, 700]]);
        assert_eq!(units(both.advance), 400);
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
}
