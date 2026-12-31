//! CPU-side signed-distance-field (SDF) glyph atlas.
//!
//! Phase 1 of the text-shader initiative: bake each glyph into a single-channel
//! SDF tile and pack the tiles into one growable atlas texture. Later phases
//! draw text as per-glyph quads that sample this atlas in an SDF fragment
//! shader, instead of tessellating glyph outlines into wire segments.
//!
//! Both glyph kinds feed one unified field so a single shader renders both:
//!   * Filled (TrueType): the glyph carries closed contours (`strokes`) plus a
//!     fill triangulation (`fill_tris`). The field is the **signed** distance to
//!     the outline — positive inside the fill, negative outside.
//!   * Stroke (LFF pen fonts): the glyph carries open polylines and no fill. The
//!     field is a **band** around the strokes: `pen_half - dist_to_polyline`,
//!     positive inside the nominal pen width.
//!
//! In both cases the boundary sits at field value 0, mapped to 0.5 in the u8
//! texel so the shader can threshold with `smoothstep(0.5 ± aa, value)`.
//!
//! Uses only crates already in the tree (no image/SDF crate): the distance
//! field is computed by brute-force point-to-segment distance over the glyph's
//! own polylines. Tiles are small and baked once per (font, char), then cached.

// Phase 1 lands the CPU atlas builder; it is exercised by tests but not yet
// wired into the render path — that is Phase 2 (the text quad pipeline). Drop
// this allow once `GlyphAtlas` is consumed by the renderer.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::font_face::Face;
use crate::lff::Glyph;

static NEXT_ATLAS_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_ATLAS_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Process-wide glyph atlas, shared by the text collector (which bakes glyphs
/// while building draw data) and the GPU upload (which reads the texels).
/// Mirrors the existing global font-glyph caches (see `ttf_glyph`).
pub fn text_atlas() -> &'static Mutex<GlyphAtlas> {
    static ATLAS: OnceLock<Mutex<GlyphAtlas>> = OnceLock::new();
    // 2048² (~780 glyphs) covers real text-heavy drawings (many fonts + CJK /
    // Vietnamese diacritics) without ever growing; `pack()` still grows as a
    // fallback beyond that. See issue #347.
    ATLAS.get_or_init(|| Mutex::new(GlyphAtlas::new(2048, 2048)))
}

/// Bumped whenever already-baked entries' UVs stop addressing their tile:
/// `reset` rewinds the packer, but
/// glyph quads built earlier keep the UVs they were laid out with. Those stale
/// quads sample the wrong tile on screen and miss the export table entirely
/// (silently dropping text from the PDF — issue #385 all over again, under
/// issue #347's grow-the-atlas conditions). The tessellation memo guard folds
/// this in, so a growth re-lays-out the text instead of leaving stale quads.
static ATLAS_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Current atlas UV generation — see [`ATLAS_GENERATION`]. Anything that caches
/// glyph quads must treat a change here as "re-lay-out the text".
pub fn generation() -> u64 {
    ATLAS_GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

fn bump_generation() {
    ATLAS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the shared glyph atlas bakes TrueType glyphs filled (default) or
/// hollow (outline only). The application keeps TEXTFILL in its settings and
/// tells the atlas through [`set_textfill`]; the atlas, shared by every
/// drawing, keeps its own copy for the glyphs it bakes.
static TEXTFILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn textfill() -> bool {
    TEXTFILL.load(std::sync::atomic::Ordering::Relaxed)
}

/// Set TEXTFILL and drop the cached glyphs so they re-bake filled / hollow.
/// Callers must re-tessellate text (`bump_geometry`) so quads pick up the
/// re-baked tiles. Setting the value it already has keeps the atlas.
pub fn set_textfill(on: bool) {
    if TEXTFILL.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
        reset_font_entries();
    }
}

/// The glyph entries of the process-wide atlas that one thread has used,
/// with the atlas generation they belong to. Entries never change once
/// baked until the atlas resets (which bumps the generation), so a thread
/// answers its own lookups and locks the atlas only for a glyph it has not
/// seen: with the lock taken for every text, tessellating a drawing full of
/// text on all cores ran on little more than one. A thread keeps its copy
/// for its life, at most the atlas's entries (a few MB for a drawing with
/// thousands of CJK glyphs).
#[derive(Default)]
struct ThreadEntries {
    generation: u64,
    solid_uv: Option<[f32; 2]>,
    families: HashMap<String, HashMap<(char, bool), Option<AtlasEntry>>>,
}

thread_local! {
    static THREAD_ENTRIES: std::cell::RefCell<ThreadEntries> =
        std::cell::RefCell::new(ThreadEntries::default());
}

impl ThreadEntries {
    /// Drops the copies when the atlas has reset since they were taken.
    fn follow(&mut self, generation: u64) {
        if self.generation != generation {
            self.families.clear();
            self.solid_uv = None;
            self.generation = generation;
        }
    }
}

/// [`GlyphAtlas::get_or_insert`] on the process-wide atlas, answered from
/// this thread's copy of the entries when it has the glyph (see
/// [`ThreadEntries`]). `None` also when the atlas lock is poisoned.
pub fn shared_entry(family: &str, ch: char, bold: bool) -> Option<AtlasEntry> {
    THREAD_ENTRIES.with(|entries| {
        let mut entries = entries.borrow_mut();
        entries.follow(generation());
        if let Some(entry) = entries.families.get(family).and_then(|glyphs| glyphs.get(&(ch, bold))) {
            return *entry;
        }
        let entry = {
            let mut atlas = text_atlas().lock().ok()?;
            // Read under the lock: a reset bumps it while holding the lock.
            entries.follow(generation());
            atlas.get_or_insert(family, ch, bold)
        };
        entries
            .families
            .entry(family.to_string())
            .or_default()
            .insert((ch, bold), entry);
        entry
    })
}

/// [`GlyphAtlas::solid_uv`] of the process-wide atlas, from this thread's
/// copy (see [`ThreadEntries`]).
pub fn shared_solid_uv() -> [f32; 2] {
    THREAD_ENTRIES.with(|entries| {
        let mut entries = entries.borrow_mut();
        entries.follow(generation());
        if let Some(uv) = entries.solid_uv {
            return uv;
        }
        let Ok(atlas) = text_atlas().lock() else {
            return [0.0, 0.0];
        };
        let uv = atlas.solid_uv();
        entries.solid_uv = Some(uv);
        uv
    })
}

pub fn reset_font_entries() {
    if let Ok(mut atlas) = text_atlas().lock() {
        atlas.reset();
    }
}

/// Debug: when env `OCS_TEXT_BOX` is set, each SDF text run also emits a
/// rectangle outline around its glyph bounds so the text pick box is visible.
/// Read once.
pub fn text_box_debug() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("OCS_TEXT_BOX").is_some())
}

// ── Bake configuration ──────────────────────────────────────────────────────

/// Texels per glyph unit. Glyphs live in a 9-unit cap-height space, so a cap
/// letter is ~9 * PX_PER_UNIT texels tall. SDF is resolution-independent when
/// sampled, so this only sets the baked field's fidelity, not on-screen size.
const PX_PER_UNIT: f32 = 6.0;

/// Half-range of the distance field, in glyph units. Field values are clamped
/// to ±SPREAD_UNITS and linearly mapped to [0, 1] (0 -> 0.5). Also the tile
/// margin: the tile extends this far past the ink so the field/AA is not
/// clipped at the glyph edge.
const SPREAD_UNITS: f32 = 1.5;

/// LFF stroke half-width, in glyph units. Stroke fonts have no intrinsic width
/// (plotted at the current lineweight); this is the nominal pen the SDF band is
/// built around. Scales with text height like the strokes themselves.
const PEN_HALF_UNITS: f32 = 0.35;

/// Nominal half-width of the SDF pen for a stroke glyph.
///
/// CPU exporters cannot sample the atlas, so they use this to stroke the same
/// LFF/SHX centrelines at the thickness shown on screen.
pub fn stroke_pen_half_units(bold: bool) -> f32 {
    if bold {
        PEN_HALF_UNITS * 1.7
    } else {
        PEN_HALF_UNITS
    }
}

/// Upper bound on a single glyph tile's dimension (texels), a guard against a
/// pathologically wide/tall glyph blowing up the atlas.
const MAX_TILE_PX: u32 = 512;

/// Largest atlas dimension the packer will grow the texture to, kept within the
/// common wgpu `max_texture_dimension_2d` limit (8192). The atlas starts at
/// 2048², doubles its height on demand up to this bound, and then its width.
/// Atlas UVs are normalized against it; `text.wgsl` and `block_text.wgsl`
/// hold the same value as `ATLAS_EXTENT`.
const MAX_ATLAS_PX: u32 = 8192;

// ── Public types ─────────────────────────────────────────────────────────────

/// Placement of one baked glyph within the atlas.
#[derive(Clone, Copy, Debug)]
pub struct AtlasEntry {
    /// Atlas UV of the tile's top-left corner (normalized 0..1).
    pub uv_min: [f32; 2],
    /// Atlas UV of the tile's bottom-right corner (normalized 0..1).
    pub uv_max: [f32; 2],
    /// Glyph-space (9-unit) rectangle the tile covers — the ink bounding box
    /// expanded by the SDF spread. The render quad must span exactly this rect
    /// (in glyph-local coords) so texels line up with world positions.
    pub plane_min: [f32; 2],
    pub plane_max: [f32; 2],
    /// Glyph advance width (9-unit space).
    pub advance: f32,
    /// Half-width of the pen band a stroke glyph was baked with (glyph
    /// units); 0 for filled glyphs and bold ones. The shader draws a stroke
    /// glyph wider than a pixel as a one-pixel centreline, as stroke fonts
    /// carry no width of their own.
    pub pen: f32,
}

/// A glyph's vector geometry recovered for CPU export (PDF / print), where the
/// SDF atlas texture can't be sampled. All coordinates are in the 9-unit glyph
/// space; `plane_min`/`plane_max` is the same tile rect the render quad spans,
/// so the exporter can map the geometry into a rendered quad by affine interp.
#[derive(Clone, Debug)]
pub struct GlyphExport {
    pub plane_min: [f32; 2],
    pub plane_max: [f32; 2],
    /// Outline / centreline polylines (glyph units).
    pub strokes: Vec<Vec<[f32; 2]>>,
    /// Fill triangulation (glyph units, flat triples). Non-empty only for a
    /// filled TrueType glyph — the exporter fills these and ignores `strokes`;
    /// empty means "stroke `strokes`" (LFF pen font, or a hollow TTF glyph).
    pub fill_tris: Vec<[f32; 2]>,
    /// Baked with the 1.7× bold pen; the exporter widens its own pen to match.
    pub bold: bool,
    /// The character this tile draws (for the PDF text layer / ToUnicode).
    pub ch: char,
    /// The TrueType face the filled outline came from, when there is one: the
    /// PDF exporter embeds that face and draws the glyph as text instead of
    /// filling `fill_tris`. `None` for stroke glyphs and hollow (TEXTFILL 0) ones.
    pub source: Option<crate::ttf_glyph::GlyphSource>,
}

/// Pack a glyph quad's `uv_min` corner into a stable hash key for the export
/// table below. The two f32 UVs are exact copies of the baked `AtlasEntry`
/// values (via `GlyphQuad`), so bit-equality is a reliable identity as long as
/// the atlas hasn't been re-scaled by a growth since the quads were built —
/// which, for an export of an already-viewed drawing, it hasn't.
pub fn uv_key(uv_min: [f32; 2]) -> u64 {
    ((uv_min[0].to_bits() as u64) << 32) | uv_min[1].to_bits() as u64
}

/// A single-channel SDF glyph atlas plus a shelf packer.
pub struct GlyphAtlas {
    width: u32,
    height: u32,
    /// R8 SDF texels, row-major, row 0 = top.
    data: Vec<u8>,
    /// Per texel of a stroke glyph, the index into [`Self::segments`] of
    /// its nearest stroke segment ([`NO_SEGMENT`] elsewhere). Zoomed in, the
    /// shaders measure a pixel against the segments of the texels around it,
    /// so a slanted stroke and a joint stay exact at any zoom (#4909).
    /// Covers the first [`Self::nearest_width`] columns only: at four bytes a
    /// texel the columns the atlas widens by would cost more than all the
    /// rest, and what fills them is mostly filled glyphs, which have no
    /// segments. A stroke glyph there draws from the field alone.
    nearest: Vec<u32>,
    nearest_width: u32,
    /// Stroke segments `[ax, ay, bx, by]` in atlas texel coordinates
    /// (texel `(i, j)`'s centre at `(i, j)`).
    segments: Vec<[f32; 4]>,
    /// Cache keyed by (font family, char, bold). `None` = a whitespace/empty
    /// glyph with no ink (nothing to draw), cached so we do not re-resolve it.
    /// Bold bakes the same glyph with a wider pen (a separate atlas entry).
    entries: HashMap<(String, char, bool), Option<AtlasEntry>>,
    /// First column of the band being packed: 0, then where the atlas ended
    /// before it last widened. A band is as tall as the atlas can be.
    band_left: u32,
    // Shelf packer cursor.
    cursor_x: u32,
    cursor_y: u32,
    shelf_h: u32,
    /// UV of a fully-inside (value 255) texel, reserved at the atlas corner.
    /// A quad whose corners all map here samples a constant "inside" field, so
    /// the SDF shader fills it solid — used to draw decoration lines
    /// (underline / overline / strikethrough) through the glyph pipeline.
    solid_uv: [f32; 2],
    /// Monotonically increasing revision bumped whenever `data` changes or the
    /// atlas resets; pipelines compare against their own uploaded revision so
    /// multiple viewports and offscreen workers stay synchronized.
    revision: u64,
}

/// A freshly baked, not-yet-packed glyph tile.
struct BakedTile {
    w: u32,
    h: u32,
    data: Vec<u8>,
    /// Per texel, the index into `segments` of its nearest one.
    nearest: Vec<u32>,
    /// The stroke segments in tile texel coordinates.
    segments: Vec<[f32; 4]>,
    plane_min: [f32; 2],
    plane_max: [f32; 2],
    advance: f32,
    pen: f32,
}

/// [`GlyphAtlas::nearest`] of a texel with no stroke near it.
pub const NO_SEGMENT: u32 = u32::MAX;

/// Segments per row of the GPU segment texture.
pub const SEGMENT_TEXTURE_WIDTH: u32 = 1024;

/// Side of the reserved solid (all-255) block at the atlas corner.
const SOLID_PX: u32 = 4;
/// Empty texels kept between the solid block and the first glyphs. Minified
/// text samples across each pixel's footprint, past its tile's edge; a tile
/// packed against the block read it there and drew a dot by the glyph's
/// corner. This keeps the samples off the block until a glyph is smaller
/// than a pixel (a tile is about 70 texels tall).
const SOLID_GUTTER_PX: u32 = 32;

impl GlyphAtlas {
    pub fn new(width: u32, height: u32) -> Self {
        let mut data = vec![0u8; (width * height) as usize];
        // Reserve a small solid block at (0,0) for decoration lines; the shelf
        // packer starts past it so glyphs never overwrite it.
        let solid = SOLID_PX.min(width).min(height);
        for y in 0..solid {
            for x in 0..solid {
                data[(y * width + x) as usize] = 255;
            }
        }
        Self {
            width,
            height,
            data,
            nearest: vec![NO_SEGMENT; (width * height) as usize],
            nearest_width: width,
            segments: Vec::new(),
            entries: HashMap::new(),
            band_left: 0,
            cursor_x: solid + SOLID_GUTTER_PX,
            cursor_y: 0,
            shelf_h: solid + SOLID_GUTTER_PX,
            // Centre of the solid block, safely inside it under bilinear filtering.
            solid_uv: [
                (solid as f32 * 0.5) / MAX_ATLAS_PX as f32,
                (solid as f32 * 0.5) / MAX_ATLAS_PX as f32,
            ],
            revision: next_revision(),
        }
    }

    /// UV of a fully-inside texel; a quad with all corners at this UV renders
    /// solid. Used for decoration lines.
    pub fn solid_uv(&self) -> [f32; 2] {
        self.solid_uv
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    /// Raw R8 texel data (row-major, row 0 = top) for GPU upload.
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    /// Per texel, its nearest stroke segment (`R32Uint`), row-major over the
    /// first [`Self::nearest_width`] columns of [`Self::data`].
    pub fn nearest(&self) -> &[u32] {
        &self.nearest
    }
    pub fn nearest_width(&self) -> u32 {
        self.nearest_width
    }
    /// The stroke segments the [`Self::nearest`] texels index.
    pub fn segments(&self) -> &[[f32; 4]] {
        &self.segments
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// First row of the shelf being filled: packing only ever writes from
    /// here down, so rows above it never change again (until the atlas widens
    /// or resets).
    pub fn shelf_top(&self) -> u32 {
        self.cursor_y
    }

    /// Rows holding packed tiles of the band being filled: everything below
    /// is still zero there.
    pub fn packed_rows(&self) -> u32 {
        (self.cursor_y + self.shelf_h).min(self.height)
    }

    /// Drop every cached glyph and re-init the texture, so glyphs re-bake on
    /// next use (e.g. after TEXTFILL toggles between fill and outline).
    pub fn reset(&mut self) {
        // Back to its first columns, the ones that hold segments.
        *self = GlyphAtlas::new(self.nearest_width, self.height);
        // The packer rewound, so every previously handed-out UV is now stale.
        bump_generation();
    }

    /// Look up a glyph's atlas placement, baking + packing it on first use.
    /// Returns `None` for whitespace/empty glyphs (nothing to draw) and when the
    /// atlas is full (Phase 1 is single-page; callers should treat `None` as
    /// "skip / fall back").
    pub fn get_or_insert(&mut self, family: &str, ch: char, bold: bool) -> Option<AtlasEntry> {
        let key = (family.to_string(), ch, bold);
        if let Some(cached) = self.entries.get(&key) {
            return *cached;
        }
        // Bold stroke glyphs bake with a wider pen band (same shapes, thicker).
        let pen_half = stroke_pen_half_units(bold);
        let face = Face::resolve(family);
        let entry = face
            .glyph(ch)
            .and_then(|g| bake_glyph(&g, pen_half))
            .and_then(|tile| self.pack(tile))
            .map(|entry| AtlasEntry {
                pen: if bold { 0.0 } else { entry.pen },
                ..entry
            });
        self.entries.insert(key, entry);
        entry
    }

    /// Snapshot every baked glyph's vector geometry, keyed by its tile
    /// `uv_min` ([`uv_key`]). CPU exporters (PDF / print) walk a text run's SDF
    /// glyph quads, look each quad's `uv_min` up here, and re-emit the glyph as
    /// vector strokes / fills instead of sampling the SDF texture. Re-resolves
    /// each entry's outline through `Face` (the same source `get_or_insert`
    /// baked from), gated on TEXTFILL so a hollow-on-screen glyph exports hollow.
    pub fn export_table(&self) -> HashMap<u64, GlyphExport> {
        let fill_on = textfill();
        let mut out = HashMap::with_capacity(self.entries.len());
        // `Face::resolve` reparses a font, so resolve once per family rather than
        // once per baked glyph — a CJK drawing holds thousands of entries over a
        // handful of families, and the atlas mutex is held for this whole walk.
        let mut faces: HashMap<&str, Face> = HashMap::new();
        for ((family, ch, bold), entry) in &self.entries {
            let Some(entry) = entry else { continue };
            let face = faces
                .entry(family.as_str())
                .or_insert_with(|| Face::resolve(family));
            let Some(g) = face.glyph(*ch) else { continue };
            // Only a filled outline is drawn as embedded-font text; a hollow
            // (TEXTFILL 0) glyph keeps its stroked outline.
            #[cfg(not(target_arch = "wasm32"))]
            let source = if fill_on && !g.fill_tris.is_empty() {
                face.glyph_source(*ch)
            } else {
                None
            };
            #[cfg(target_arch = "wasm32")]
            let source = None;
            out.insert(
                uv_key(entry.uv_min),
                GlyphExport {
                    plane_min: entry.plane_min,
                    plane_max: entry.plane_max,
                    strokes: g.strokes.clone(),
                    // `bake_glyph` gates the texture fill on TEXTFILL the same way
                    // (`textfill() && !g.fill_tris.is_empty()`); `Face::glyph` does
                    // not, so without this the export ignores TEXTFILL 0 and prints
                    // solid glyphs where the screen shows outlines.
                    fill_tris: if fill_on {
                        g.fill_tris.clone()
                    } else {
                        Vec::new()
                    },
                    // Bold stroke glyphs bake at a 1.7× pen (`get_or_insert`) but
                    // share the centrelines, so carry the flag and let the exporter
                    // widen its own pen by the same factor.
                    bold: *bold,
                    ch: *ch,
                    source,
                },
            );
        }
        out
    }

    /// Grow the atlas taller, keeping the width. Packed tiles keep their U and
    /// V: both are normalized against `MAX_ATLAS_PX`, not the atlas's size.
    /// Returns false once the height hits `MAX_ATLAS_PX`. Width is unchanged,
    /// so the row-major data just grows with zeroed rows appended at the bottom.
    fn grow_height(&mut self) -> bool {
        if self.height >= MAX_ATLAS_PX {
            return false;
        }
        let new_h = (self.height * 2).min(MAX_ATLAS_PX);
        self.data.resize((self.width * new_h) as usize, 0);
        self.nearest.resize((self.nearest_width * new_h) as usize, NO_SEGMENT);
        self.height = new_h;
        self.revision = next_revision();
        // UVs are baked against `MAX_ATLAS_PX` and the text shaders scale them
        // by the texture's size, so quads already laid out stay valid: no
        // generation bump, and no second layout of every text (#2761).
        true
    }

    /// Double the width of an atlas that is as tall as it can be, and go on
    /// packing in the columns gained. Packed tiles keep their UVs, as in
    /// [`Self::grow_height`]. Returns false once the width hits
    /// `MAX_ATLAS_PX`. A Hangul or Han drawing with a few TrueType fonts needs
    /// more glyphs than the first columns hold (about 2500); every glyph past
    /// them was left out, its room in the line kept.
    fn grow_width(&mut self) -> bool {
        if self.width >= MAX_ATLAS_PX {
            return false;
        }
        let (old_w, new_w) = (self.width as usize, (self.width * 2).min(MAX_ATLAS_PX) as usize);
        let mut data = vec![0u8; new_w * self.height as usize];
        for (to, from) in data.chunks_exact_mut(new_w).zip(self.data.chunks_exact(old_w)) {
            to[..old_w].copy_from_slice(from);
        }
        self.data = data;
        self.band_left = self.width;
        self.width = new_w as u32;
        (self.cursor_x, self.cursor_y, self.shelf_h) = (self.band_left, 0, 0);
        self.revision = next_revision();
        true
    }

    /// Blit a baked tile into the atlas via a simple shelf packer. Grows the
    /// atlas when a tile doesn't fit; returns `None` only once it can grow no
    /// further (or the tile is larger than the atlas, which the tile cap prevents).
    fn pack(&mut self, tile: BakedTile) -> Option<AtlasEntry> {
        if tile.w > self.width - self.band_left || tile.h > MAX_ATLAS_PX {
            return None; // tile larger than the atlas (MAX_TILE_PX guards this)
        }
        // Wrap to a new shelf if the tile overflows the current row.
        if self.cursor_x + tile.w > self.width {
            self.cursor_y += self.shelf_h;
            self.cursor_x = self.band_left;
            self.shelf_h = 0;
        }
        while self.cursor_y + tile.h > self.height {
            if !self.grow_height() && !self.grow_width() {
                return None; // atlas full and cannot grow further
            }
        }
        let (ox, oy) = (self.cursor_x, self.cursor_y);
        let has_segments = ox < self.nearest_width;
        for row in 0..tile.h {
            let dst = ((oy + row) * self.width + ox) as usize;
            let src = (row * tile.w) as usize;
            self.data[dst..dst + tile.w as usize]
                .copy_from_slice(&tile.data[src..src + tile.w as usize]);
            if !has_segments {
                continue;
            }
            let dst = ((oy + row) * self.nearest_width + ox) as usize;
            let base = self.segments.len() as u32;
            for (to, &from) in self.nearest[dst..dst + tile.w as usize]
                .iter_mut()
                .zip(&tile.nearest[src..src + tile.w as usize])
            {
                *to = if from == NO_SEGMENT { NO_SEGMENT } else { base + from };
            }
        }
        let (fx, fy) = (ox as f32, oy as f32);
        if has_segments {
            self.segments
                .extend(tile.segments.iter().map(|s| [s[0] + fx, s[1] + fy, s[2] + fx, s[3] + fy]));
        }
        self.cursor_x += tile.w;
        self.shelf_h = self.shelf_h.max(tile.h);
        self.revision = next_revision();

        // Against the largest size, so growing never moves a tile.
        let extent = MAX_ATLAS_PX as f32;
        Some(AtlasEntry {
            // Sample the centers of the edge texels rather than the tile boundaries.
            // This prevents bilinear filtering from bleeding into neighbouring tiles.
            uv_min: [(ox as f32 + 0.5) / extent, (oy as f32 + 0.5) / extent],
            uv_max: [
                ((ox + tile.w) as f32 - 0.5) / extent,
                ((oy + tile.h) as f32 - 0.5) / extent,
            ],
            plane_min: tile.plane_min,
            plane_max: tile.plane_max,
            advance: tile.advance,
            pen: tile.pen,
        })
    }
}

// ── Baking ─────────────────────────────────────────────────────────────────

/// Rasterize a glyph into an SDF tile. `None` if the glyph has no ink.
///
/// Same output as the brute-force [`bake_glyph_ref`], but each pixel only
/// visits the stroke segments / fill triangles that can affect it. Distances
/// at or beyond the clamp radius all saturate to the same byte, so segments
/// whose bounding box is farther than that radius from a grid cell are skipped
/// for the cell.
fn bake_glyph(g: &Glyph, pen_half: f32) -> Option<BakedTile> {
    let filled = textfill() && !g.fill_tris.is_empty();

    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut acc = |x: f32, y: f32| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for s in &g.strokes {
        for &[x, y] in s {
            acc(x, y);
        }
    }
    for &[x, y] in &g.fill_tris {
        acc(x, y);
    }
    if !min_x.is_finite() || max_x < min_x || max_y < min_y {
        return None;
    }

    let plane_min = [min_x - SPREAD_UNITS, min_y - SPREAD_UNITS];
    let plane_max = [max_x + SPREAD_UNITS, max_y + SPREAD_UNITS];

    let w = (((plane_max[0] - plane_min[0]) * PX_PER_UNIT).ceil() as u32).clamp(1, MAX_TILE_PX);
    let h = (((plane_max[1] - plane_min[1]) * PX_PER_UNIT).ceil() as u32).clamp(1, MAX_TILE_PX);
    let inv = 1.0 / PX_PER_UNIT;

    // Distance beyond which the output byte saturates (0 or 255), plus a
    // generous margin so float rounding can never change a culled result.
    let sat = if filled { SPREAD_UNITS } else { pen_half + SPREAD_UNITS };
    let reach = sat * 1.05 + 2.0 * inv;

    // Grid of square cells over the tile, in pixels.
    const CELL: u32 = 8;
    let cw = w.div_ceil(CELL);
    let ch = h.div_ceil(CELL);
    let ncell = (cw * ch) as usize;
    // Cell (cx, cy) covers glyph-space x in [x0, x1], y in [y0, y1] (pixel centres).
    let cell_rect = |cx: u32, cy: u32| -> (f32, f32, f32, f32) {
        let px0 = cx * CELL;
        let px1 = ((cx + 1) * CELL).min(w) - 1;
        let py0 = cy * CELL;
        let py1 = ((cy + 1) * CELL).min(h) - 1;
        let x0 = plane_min[0] + (px0 as f32 + 0.5) * inv;
        let x1 = plane_min[0] + (px1 as f32 + 0.5) * inv;
        let y1 = plane_max[1] - (py0 as f32 + 0.5) * inv;
        let y0 = plane_max[1] - (py1 as f32 + 0.5) * inv;
        (x0, x1, y0, y1)
    };
    // Range of cells whose rect intersects [bx0,bx1]x[by0,by1].
    let cells_for = |bx0: f32, bx1: f32, by0: f32, by1: f32| -> (u32, u32, u32, u32) {
        let fx0 = ((bx0 - plane_min[0]) * PX_PER_UNIT - 1.0).floor().max(0.0) as u32 / CELL;
        let fx1 = (((bx1 - plane_min[0]) * PX_PER_UNIT + 1.0).ceil().max(0.0) as u32 / CELL).min(cw - 1);
        let fy0 = ((plane_max[1] - by1) * PX_PER_UNIT - 1.0).floor().max(0.0) as u32 / CELL;
        let fy1 = (((plane_max[1] - by0) * PX_PER_UNIT + 1.0).ceil().max(0.0) as u32 / CELL).min(ch - 1);
        (fx0.min(cw - 1), fx1, fy0.min(ch - 1), fy1)
    };

    // Segment list: (a, b). Single-point polylines become zero-length segments,
    // which `dist_point_seg` measures exactly as `dist` to the point (t = 0).
    let mut segs: Vec<([f32; 2], [f32; 2])> = Vec::new();
    let mut seg_cells: Vec<Vec<u32>> = vec![Vec::new(); ncell];
    let mut point_only: Vec<[f32; 2]> = Vec::new();
    for s in &g.strokes {
        if s.len() == 1 {
            point_only.push(s[0]);
            continue;
        }
        for wv in s.windows(2) {
            segs.push((wv[0], wv[1]));
        }
    }
    // Points use `dist` in the reference; keep them exact by testing them on
    // every pixel of the cells they can reach (separate list).
    let mut pt_cells: Vec<Vec<u32>> = vec![Vec::new(); ncell];
    let add = |lists: &mut Vec<Vec<u32>>, idx: u32, bx0: f32, bx1: f32, by0: f32, by1: f32| {
        let (ex0, ex1, ey0, ey1) = (bx0 - reach, bx1 + reach, by0 - reach, by1 + reach);
        let (fx0, fx1, fy0, fy1) = cells_for(ex0, ex1, ey0, ey1);
        for cy in fy0..=fy1 {
            for cx in fx0..=fx1 {
                let (x0, x1, y0, y1) = cell_rect(cx, cy);
                if ex1 < x0 || ex0 > x1 || ey1 < y0 || ey0 > y1 {
                    continue;
                }
                lists[(cy * cw + cx) as usize].push(idx);
            }
        }
    };
    for (i, (a, b)) in segs.iter().enumerate() {
        add(&mut seg_cells, i as u32, a[0].min(b[0]), a[0].max(b[0]), a[1].min(b[1]), a[1].max(b[1]));
    }
    for (i, p) in point_only.iter().enumerate() {
        add(&mut pt_cells, i as u32, p[0], p[0], p[1], p[1]);
    }

    // Fill triangles: bucket by bounding box (+ a small margin). Triangles
    // with zero signed area can test "inside" far outside their box, so they
    // are checked for every pixel, exactly like the reference.
    let mut tri_cells: Vec<Vec<u32>> = vec![Vec::new(); ncell];
    let mut tri_always: Vec<u32> = Vec::new();
    let mut tris: Vec<[[f32; 2]; 3]> = Vec::new();
    if filled {
        let margin = 2.0 * inv;
        for t in g.fill_tris.as_chunks::<3>().0 {
            let idx = tris.len() as u32;
            tris.push([t[0], t[1], t[2]]);
            let area2 = edge_sign(t[2][0], t[2][1], t[0], t[1]);
            if area2 == 0.0 || !area2.is_finite() {
                tri_always.push(idx);
                continue;
            }
            let bx0 = t[0][0].min(t[1][0]).min(t[2][0]) - margin;
            let bx1 = t[0][0].max(t[1][0]).max(t[2][0]) + margin;
            let by0 = t[0][1].min(t[1][1]).min(t[2][1]) - margin;
            let by1 = t[0][1].max(t[1][1]).max(t[2][1]) + margin;
            let (fx0, fx1, fy0, fy1) = cells_for(bx0, bx1, by0, by1);
            for cy in fy0..=fy1 {
                for cx in fx0..=fx1 {
                    let (x0, x1, y0, y1) = cell_rect(cx, cy);
                    if bx1 < x0 || bx0 > x1 || by1 < y0 || by0 > y1 {
                        continue;
                    }
                    tri_cells[(cy * cw + cx) as usize].push(idx);
                }
            }
        }
    }

    let mut data = vec![0u8; (w * h) as usize];
    let mut nearest = vec![NO_SEGMENT; (w * h) as usize];
    for py in 0..h {
        let gy = plane_max[1] - (py as f32 + 0.5) * inv;
        let cy = py / CELL;
        for px in 0..w {
            let gx = plane_min[0] + (px as f32 + 0.5) * inv;
            let cell = (cy * cw + px / CELL) as usize;
            let mut d = f32::INFINITY;
            // Points follow the segments in the tile's segment list.
            let mut best = NO_SEGMENT;
            for &i in &seg_cells[cell] {
                let (a, b) = segs[i as usize];
                let dq = dist_point_seg(gx, gy, a, b);
                if dq < d {
                    d = dq;
                    best = i;
                }
            }
            for &i in &pt_cells[cell] {
                let p = point_only[i as usize];
                let dq = dist(gx, gy, p[0], p[1]);
                if dq < d {
                    d = dq;
                    best = segs.len() as u32 + i;
                }
            }
            if !filled {
                nearest[(py * w + px) as usize] = best;
            }
            let sd = if filled {
                let inside = tri_always.iter().chain(tri_cells[cell].iter()).any(|&i| {
                    let t = &tris[i as usize];
                    point_in_tri(gx, gy, t[0], t[1], t[2])
                });
                if inside { d } else { -d }
            } else {
                pen_half - d
            };
            let t = (0.5 + sd / (2.0 * SPREAD_UNITS)).clamp(0.0, 1.0);
            data[(py * w + px) as usize] = (t * 255.0).round() as u8;
        }
    }

    Some(BakedTile {
        w,
        h,
        data,
        nearest,
        segments: if filled {
            Vec::new()
        } else {
            // Glyph units to tile texels, texel (i, j)'s centre at (i, j).
            let texel = |p: [f32; 2]| {
                [
                    (p[0] - plane_min[0]) * PX_PER_UNIT - 0.5,
                    (plane_max[1] - p[1]) * PX_PER_UNIT - 0.5,
                ]
            };
            segs.iter()
                .copied()
                .chain(point_only.iter().map(|&p| (p, p)))
                .map(|(a, b)| {
                    let (a, b) = (texel(a), texel(b));
                    [a[0], a[1], b[0], b[1]]
                })
                .collect()
        },
        plane_min,
        plane_max,
        advance: g.advance,
        pen: if filled { 0.0 } else { pen_half },
    })
}

/// Brute-force reference for [`bake_glyph`]: every pixel against every
/// segment / triangle. Kept for the equivalence test.
#[cfg(test)]
fn bake_glyph_ref(g: &Glyph, pen_half: f32) -> Option<BakedTile> {
    // TEXTFILL 0 renders TrueType glyphs hollow: bake them as a stroke field
    // (outline) instead of a signed fill field. Stroke fonts (no fill tris) are
    // unaffected.
    let filled = textfill() && !g.fill_tris.is_empty();

    // Ink bounding box over all strokes (and fill triangles, for safety).
    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut acc = |x: f32, y: f32| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for s in &g.strokes {
        for &[x, y] in s {
            acc(x, y);
        }
    }
    for &[x, y] in &g.fill_tris {
        acc(x, y);
    }
    if !min_x.is_finite() || max_x < min_x || max_y < min_y {
        return None; // no geometry (whitespace)
    }

    // Expand by the spread so the field is not clipped at the ink edge.
    let plane_min = [min_x - SPREAD_UNITS, min_y - SPREAD_UNITS];
    let plane_max = [max_x + SPREAD_UNITS, max_y + SPREAD_UNITS];

    let w = (((plane_max[0] - plane_min[0]) * PX_PER_UNIT).ceil() as u32).clamp(1, MAX_TILE_PX);
    let h = (((plane_max[1] - plane_min[1]) * PX_PER_UNIT).ceil() as u32).clamp(1, MAX_TILE_PX);

    let mut data = vec![0u8; (w * h) as usize];
    let inv = 1.0 / PX_PER_UNIT;
    for py in 0..h {
        // Row 0 = top of the tile; glyph Y is up, so flip.
        let gy = plane_max[1] - (py as f32 + 0.5) * inv;
        for px in 0..w {
            let gx = plane_min[0] + (px as f32 + 0.5) * inv;
            let d = min_dist_to_strokes(gx, gy, &g.strokes);
            let sd = if filled {
                // Signed: positive inside the fill.
                if point_in_fill(gx, gy, &g.fill_tris) {
                    d
                } else {
                    -d
                }
            } else {
                // Band around the pen path (wider for bold).
                pen_half - d
            };
            let t = (0.5 + sd / (2.0 * SPREAD_UNITS)).clamp(0.0, 1.0);
            data[(py * w + px) as usize] = (t * 255.0).round() as u8;
        }
    }

    Some(BakedTile {
        w,
        h,
        data,
        nearest: vec![NO_SEGMENT; (w * h) as usize],
        segments: Vec::new(),
        plane_min,
        plane_max,
        advance: g.advance,
        pen: if filled { 0.0 } else { pen_half },
    })
}

/// Minimum distance from `(x, y)` to any segment of any polyline. Treats a
/// single-point polyline as a point. Returns `+inf` if there is no geometry.
#[cfg(test)]
fn min_dist_to_strokes(x: f32, y: f32, strokes: &[Vec<[f32; 2]>]) -> f32 {
    let mut best = f32::INFINITY;
    for s in strokes {
        if s.len() == 1 {
            best = best.min(dist(x, y, s[0][0], s[0][1]));
            continue;
        }
        for w in s.windows(2) {
            best = best.min(dist_point_seg(x, y, w[0], w[1]));
        }
    }
    best
}

/// True if `(x, y)` lies in any triangle of a flat triangle-vertex list
/// (3 vertices per triangle).
#[cfg(test)]
fn point_in_fill(x: f32, y: f32, tris: &[[f32; 2]]) -> bool {
    for t in tris.as_chunks::<3>().0 {
        if point_in_tri(x, y, t[0], t[1], t[2]) {
            return true;
        }
    }
    false
}

fn dist(px: f32, py: f32, ax: f32, ay: f32) -> f32 {
    ((px - ax) * (px - ax) + (py - ay) * (py - ay)).sqrt()
}

fn dist_point_seg(px: f32, py: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (px - a[0], py - a[1]);
    let ab2 = abx * abx + aby * aby;
    let t = if ab2 <= 1e-12 {
        0.0
    } else {
        ((apx * abx + apy * aby) / ab2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (a[0] + abx * t, a[1] + aby * t);
    dist(px, py, cx, cy)
}

fn point_in_tri(px: f32, py: f32, a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    // Sign of the cross products; inside if all the same sign (allowing edges).
    let d1 = edge_sign(px, py, a, b);
    let d2 = edge_sign(px, py, b, c);
    let d3 = edge_sign(px, py, c, a);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

fn edge_sign(px: f32, py: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    (px - b[0]) * (a[1] - b[1]) - (a[0] - b[0]) * (py - b[1])
}

// ── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Sample the SDF value at a glyph-space point of a baked tile (0..255).
    fn sample(tile: &BakedTile, gx: f32, gy: f32) -> u8 {
        let px =
            (((gx - tile.plane_min[0]) * PX_PER_UNIT) as i32).clamp(0, tile.w as i32 - 1) as u32;
        let py =
            (((tile.plane_max[1] - gy) * PX_PER_UNIT) as i32).clamp(0, tile.h as i32 - 1) as u32;
        tile.data[(py * tile.w + px) as usize]
    }

    /// A filled 4x4 square (fill_tris + closed contour).
    fn filled_square() -> Glyph {
        let sq = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0], [0.0, 0.0]];
        Glyph {
            strokes: vec![sq.to_vec()],
            advance: 4.0,
            fill_tris: vec![
                [0.0, 0.0],
                [4.0, 0.0],
                [4.0, 4.0],
                [0.0, 0.0],
                [4.0, 4.0],
                [0.0, 4.0],
            ],
            extent: vec![],
        }
    }

    /// A single diagonal stroke, no fill (LFF-style).
    fn diagonal_stroke() -> Glyph {
        Glyph {
            strokes: vec![vec![[0.0, 0.0], [4.0, 4.0]]],
            advance: 4.0,
            fill_tris: vec![],
            extent: vec![],
        }
    }

    #[test]
    fn filled_glyph_inside_is_high_outside_is_low() {
        let tile = bake_glyph(&filled_square(), PEN_HALF_UNITS).expect("square bakes");
        // Deep inside the fill -> well above the 0.5 (128) edge.
        assert!(
            sample(&tile, 2.0, 2.0) > 200,
            "center should read as inside"
        );
        // Well outside the fill -> below the edge.
        assert!(
            sample(&tile, -1.0, -1.0) < 60,
            "far corner should read as outside"
        );
    }

    #[test]
    fn stroke_glyph_on_line_is_high_off_line_is_low() {
        let tile = bake_glyph(&diagonal_stroke(), PEN_HALF_UNITS).expect("stroke bakes");
        // On the diagonal -> inside the pen band.
        assert!(
            sample(&tile, 2.0, 2.0) > 128,
            "on-stroke should be inside band"
        );
        // Off the diagonal by more than the pen half-width -> outside.
        assert!(
            sample(&tile, 3.0, 0.5) < 128,
            "off-stroke should be outside band"
        );
    }

    #[test]
    fn empty_glyph_has_no_tile() {
        let space = Glyph {
            strokes: vec![],
            advance: 4.5,
            fill_tris: vec![],
            extent: vec![],
        };
        assert!(bake_glyph(&space, PEN_HALF_UNITS).is_none());
    }

    #[test]
    fn packing_places_tiles_without_overlap() {
        let mut atlas = GlyphAtlas::new(256, 256);
        let initial_rev = atlas.revision();
        let a = atlas
            .pack(bake_glyph(&filled_square(), PEN_HALF_UNITS).unwrap())
            .unwrap();
        let b = atlas
            .pack(bake_glyph(&diagonal_stroke(), PEN_HALF_UNITS).unwrap())
            .unwrap();
        assert!(atlas.revision() > initial_rev);
        // UVs are within the atlas.
        for e in [&a, &b] {
            assert!(e.uv_min[0] >= 0.0 && e.uv_max[0] <= 1.0);
            assert!(e.uv_min[1] >= 0.0 && e.uv_max[1] <= 1.0);
        }
        // Two tiles on the same shelf must not overlap in U.
        let overlap_u = a.uv_min[0] < b.uv_max[0] && b.uv_min[0] < a.uv_max[0];
        let overlap_v = a.uv_min[1] < b.uv_max[1] && b.uv_min[1] < a.uv_max[1];
        assert!(!(overlap_u && overlap_v), "tiles overlap in the atlas");
    }

    /// The text shaders scale UVs by the texture size against the same
    /// extent the packer normalizes them by.
    #[test]
    fn text_shaders_know_the_atlas_extent() {
        let line = format!("const ATLAS_EXTENT: f32 = {MAX_ATLAS_PX}.0;");
        for shader in [
            include_str!("../../../src/shaders/text.wgsl"),
            include_str!("../../../src/shaders/block_text.wgsl"),
        ] {
            assert!(shader.contains(&line));
        }
    }

    #[test]
    fn full_atlas_returns_none() {
        // A tiny atlas cannot fit even one padded tile (wider than the atlas —
        // the width the packer does not grow).
        let mut atlas = GlyphAtlas::new(4, 4);
        assert!(atlas
            .pack(bake_glyph(&filled_square(), PEN_HALF_UNITS).unwrap())
            .is_none());
    }

    #[test]
    fn atlas_grows_instead_of_dropping_glyphs() {
        // Text-heavy drawings need more unique glyphs than one 1024² page holds;
        // the packer must grow taller rather than start returning None, which
        // silently dropped text and dimensions (issue #347).
        let mut atlas = GlyphAtlas::new(1024, 1024);
        let start_h = atlas.height();
        let mut packed = 0;
        let mut first = None;
        for _ in 0..1000 {
            match atlas.pack(bake_glyph(&filled_square(), PEN_HALF_UNITS).unwrap()) {
                Some(e) => {
                    assert!(e.uv_min[1] >= 0.0 && e.uv_max[1] <= 1.0);
                    first.get_or_insert(e);
                    packed += 1;
                }
                None => break,
            }
        }
        // V is in rows of the largest atlas: the first tile still addresses
        // its rows after the growth, so its quads need no new layout (#2761).
        let first = first.unwrap();
        assert!(first.uv_max[1] * (MAX_ATLAS_PX as f32) < start_h as f32);
        assert_eq!(packed, 1000, "every tile must fit once the atlas grows");
        assert!(atlas.height() > start_h, "atlas should have grown taller");
        assert!(atlas.height() <= MAX_ATLAS_PX);
    }

    /// The byte of the field `uv` samples, as the text shaders address it.
    fn field_at(atlas: &GlyphAtlas, uv: [f32; 2]) -> u8 {
        let [x, y] = uv.map(|c| (c * MAX_ATLAS_PX as f32) as usize);
        atlas.data()[y * atlas.width() as usize + x]
    }

    /// A drawing with several TrueType fonts in Hangul or Han needs more
    /// glyphs than the atlas's first columns hold at full height. Every one
    /// past them was dropped for good, only its advance kept.
    #[test]
    fn a_full_height_atlas_widens_instead_of_dropping_glyphs() {
        // As tall as it gets from the start, and narrow, to fill up soon.
        let mut atlas = GlyphAtlas::new(128, MAX_ATLAS_PX);
        let (width, tile) = (atlas.width(), || bake_glyph(&filled_square(), PEN_HALF_UNITS).unwrap());
        let first = atlas.pack(tile()).expect("room for the first");
        let mut last = first;
        for n in 1..1000 {
            last = atlas.pack(tile()).unwrap_or_else(|| panic!("glyph {n} dropped"));
        }
        assert!(atlas.width() > width && atlas.width() <= MAX_ATLAS_PX);
        assert_eq!(atlas.height(), MAX_ATLAS_PX);
        assert!(last.uv_min[0] * MAX_ATLAS_PX as f32 > width as f32, "in the columns gained");
        // Both still address their own tile: inside in the middle, empty at
        // the corner.
        for e in [first, last] {
            let middle = [0, 1].map(|axis| (e.uv_min[axis] + e.uv_max[axis]) / 2.0);
            assert!(field_at(&atlas, middle) > 200);
            assert!(field_at(&atlas, e.uv_min) < 50);
        }
    }

    /// The columns an atlas widens by hold no stroke segments, and a stroke
    /// glyph packed there touches none of the first columns'.
    #[test]
    fn widened_columns_hold_no_segments() {
        let mut atlas = GlyphAtlas::new(128, MAX_ATLAS_PX);
        let width = atlas.width();
        while atlas.width() == width {
            atlas.pack(bake_glyph(&filled_square(), PEN_HALF_UNITS).unwrap()).expect("room");
        }
        assert_eq!(atlas.nearest_width(), width);
        let entry = atlas.pack(bake_glyph(&diagonal_stroke(), PEN_HALF_UNITS).unwrap()).expect("room");
        assert!(entry.uv_min[0] * MAX_ATLAS_PX as f32 > width as f32);
        assert!(atlas.segments().is_empty());
        assert!(atlas.nearest().iter().all(|&n| n == NO_SEGMENT));
        assert_eq!(atlas.nearest().len(), (width * MAX_ATLAS_PX) as usize);
        atlas.reset();
        assert_eq!(atlas.width(), width);
    }

    // Full path over a real, embedded stroke font (no system fonts needed):
    // Face::resolve -> glyph -> bake -> pack, plus the (font, char) cache.
    // The first glyphs packed keep a gap to the solid block, wider than the
    // samples a minified glyph takes past its tile's edge.
    #[test]
    fn glyphs_keep_clear_of_the_solid_block() {
        let mut atlas = GlyphAtlas::new(512, 512);
        let mut entries = Vec::new();
        for ch in ['1', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H'] {
            entries.push(atlas.get_or_insert("txt", ch, false).expect("LFF glyph bakes"));
        }
        // A glyph about 2 px tall (footprint ~36 texels) samples about 13
        // texels past its tile's edge, plus a texel of filtering.
        let reach = 16.0;
        let extent = MAX_ATLAS_PX as f32;
        for e in entries {
            let left = e.uv_min[0] * extent - 0.5;
            let top = e.uv_min[1] * extent - 0.5;
            assert!(
                left >= SOLID_PX as f32 + reach || top >= SOLID_PX as f32 + reach,
                "a tile at ({left}, {top}) samples the solid block when minified"
            );
        }
    }

    #[test]
    fn real_lff_glyph_bakes_and_packs() {
        let mut atlas = GlyphAtlas::new(512, 512);
        let initial_rev = atlas.revision();
        let _ = atlas
            .get_or_insert("txt", 'A', false)
            .expect("LFF 'A' bakes");
        let after_pack = atlas.revision();
        assert!(after_pack > initial_rev);
        atlas.reset();
        assert!(
            atlas.revision() > after_pack,
            "reset must advance revision monotonically across pipelines"
        );
        let e = atlas
            .get_or_insert("txt", 'A', false)
            .expect("LFF 'A' bakes after reset");
        assert!(
            e.plane_max[0] > e.plane_min[0] && e.plane_max[1] > e.plane_min[1],
            "tile covers a positive-area glyph rect"
        );
        assert!(
            e.uv_max[0] > e.uv_min[0]
                && e.uv_max[1] > e.uv_min[1]
                && e.uv_max[0] <= 1.0
                && e.uv_max[1] <= 1.0,
            "uv rect non-degenerate and within the atlas"
        );
        assert!(e.advance > 0.0);
        // Second lookup is cached: identical placement, no re-pack.
        let e2 = atlas.get_or_insert("txt", 'A', false).expect("cached");
        assert_eq!(e.uv_min, e2.uv_min);
        assert_eq!(e.uv_max, e2.uv_max);
    }

    #[test]
    fn shx_cache_identity_includes_the_drawings_code_page() {
        let dir = std::env::temp_dir().join(format!("ocs-shx-atlas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cp1250.shx");
        std::fs::write(
            &path,
            crate::shx::tests::synthetic_shapes(&[0x3F, 0xEC]),
        )
        .unwrap();
        let path = path.to_string_lossy().into_owned();
        let cp1250 = Face::with_code_page(&path, "ANSI_1250");
        let cp1252 = Face::with_code_page(&path, "ANSI_1252");
        let mut atlas = GlyphAtlas::new(512, 512);
        let _ = atlas.get_or_insert(&cp1250, 'ě', false);
        let _ = atlas.get_or_insert(&cp1252, 'ě', false);
        assert_eq!(
            atlas.entries.len(),
            2,
            "different pages must not share a tile"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Field value (0..1) at a glyph-space point, filtered the way the GPU
    /// sampler reads it: bilinear between texel centres, clamped at the edge.
    fn sample_linear(tile: &BakedTile, gx: f32, gy: f32) -> f32 {
        let fx = (gx - tile.plane_min[0]) * PX_PER_UNIT - 0.5;
        let fy = (tile.plane_max[1] - gy) * PX_PER_UNIT - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let at = |x: f32, y: f32| {
            let x = (x as i32).clamp(0, tile.w as i32 - 1) as u32;
            let y = (y as i32).clamp(0, tile.h as i32 - 1) as u32;
            f32::from(tile.data[(y * tile.w + x) as usize]) / 255.0
        };
        let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1.0, y0) * tx;
        let bottom = at(x0, y0 + 1.0) * (1.0 - tx) + at(x0 + 1.0, y0 + 1.0) * tx;
        top * (1.0 - ty) + bottom * ty
    }

    /// The distance from glyph point `(gx, gy)` to the strokes, measured
    /// the way the shaders measure it zoomed in: against the nearest
    /// segments of the 3x3 texels around it.
    fn stroke_distance(tile: &BakedTile, gx: f32, gy: f32) -> f32 {
        let at = [
            (gx - tile.plane_min[0]) * PX_PER_UNIT - 0.5,
            (tile.plane_max[1] - gy) * PX_PER_UNIT - 0.5,
        ];
        let (cx, cy) = ((at[0] + 0.5).floor() as i32, (at[1] + 0.5).floor() as i32);
        let mut best = f32::INFINITY;
        for j in -1..=1 {
            for i in -1..=1 {
                let x = (cx + i).clamp(0, tile.w as i32 - 1) as u32;
                let y = (cy + j).clamp(0, tile.h as i32 - 1) as u32;
                let index = tile.nearest[(y * tile.w + x) as usize];
                if index == NO_SEGMENT {
                    continue;
                }
                let s = tile.segments[index as usize];
                best = best.min(dist_point_seg(at[0], at[1], [s[0], s[1]], [s[2], s[3]]));
            }
        }
        best / PX_PER_UNIT
    }

    /// #4909: zoomed in, the shaders measure a pixel against the nearest
    /// segments of the texels around it. Along slanted strokes, at any
    /// sub-texel offset, and through the joints of a V and an A, that is the
    /// distance to the strokes, so they stay unbroken however far magnified.
    #[test]
    fn zoomed_in_strokes_are_measured_exactly() {
        let mut worst = 0.0f32;
        let mut check = |strokes: Vec<Vec<[f32; 2]>>| {
            let glyph = Glyph { strokes: strokes.clone(), advance: 4.0, fill_tris: vec![], extent: vec![] };
            let tile = bake_glyph(&glyph, PEN_HALF_UNITS).expect("stroke bakes");
            let segs: Vec<_> = strokes.iter().flat_map(|s| s.windows(2).map(|w| (w[0], w[1]))).collect();
            let exact = |x: f32, y: f32| segs.iter().map(|&(a, b)| dist_point_seg(x, y, a, b)).fold(f32::INFINITY, f32::min);
            for &(a, b) in &segs {
                let (nx, ny) = (a[1] - b[1], b[0] - a[0]);
                let len = (nx * nx + ny * ny).sqrt();
                for i in 0..=40 {
                    let t = i as f32 / 40.0;
                    for off in [0.0f32, 0.05, -0.12] {
                        let x = a[0] + t * (b[0] - a[0]) + nx / len * off;
                        let y = a[1] + t * (b[1] - a[1]) + ny / len * off;
                        worst = worst.max((stroke_distance(&tile, x, y) - exact(x, y)).abs());
                    }
                }
            }
        };
        for step in 0..=12 {
            let angle = step as f32 * std::f32::consts::FRAC_PI_2 / 12.0;
            let (dx, dy) = (angle.cos(), angle.sin());
            for phase in 0..10 {
                let shift = phase as f32 / (10.0 * PX_PER_UNIT);
                let a = [shift, 0.37 * shift];
                check(vec![vec![a, [a[0] + 4.0 * dx, a[1] + 4.0 * dy]]]);
            }
        }
        // The V and A of a stroke font.
        check(vec![vec![[0.0, 9.0], [3.42857, 0.0]], vec![[6.85714, 9.0], [3.42857, 0.0]]]);
        check(vec![
            vec![[3.42857, 9.0], [0.0, 0.0]],
            vec![[3.42857, 9.0], [6.85714, 0.0]],
            vec![[1.28571, 3.0], [5.57143, 3.0]],
        ]);
        assert!(worst < 1e-3, "zoomed-in strokes are off by {worst} glyph units");
    }

    /// The value of `const <name>: f32` in a WGSL source.
    fn wgsl_const(source: &str, name: &str) -> f32 {
        let decl = format!("const {name}: f32 = ");
        let start = source
            .find(&decl)
            .unwrap_or_else(|| panic!("the shader declares {name}"))
            + decl.len();
        let end = start + source[start..].find(';').expect("the declaration ends");
        source[start..end].trim().parse().expect("a float literal")
    }

    // The culled bake must be byte-identical to the brute-force reference,
    // for stroke fonts, filled TrueType outlines and bold pens alike.
    #[test]
    fn culled_bake_matches_brute_force_reference() {
        let mut glyphs = vec![filled_square(), diagonal_stroke()];
        let font = Face::resolve("standard");
        for ch in ['A', 'g', '8', '@', '中', '水', '管', '線'] {
            if let Some(g) = font.glyph(ch) {
                glyphs.push((*g).clone());
            }
        }
        // A dense star: many long crossing segments plus single points.
        let mut star = Vec::new();
        for k in 0..24 {
            let a = k as f32 * 0.2618;
            star.push(vec![[5.0, 5.0], [5.0 + 6.0 * a.cos(), 5.0 + 6.0 * a.sin()]]);
        }
        star.push(vec![[0.3, 9.7]]);
        glyphs.push(Glyph { strokes: star, advance: 10.0, fill_tris: vec![], extent: vec![] });
        for g in &glyphs {
            for pen in [PEN_HALF_UNITS, stroke_pen_half_units(true)] {
                let fast = bake_glyph(g, pen).map(|t| (t.w, t.h, t.data));
                let slow = bake_glyph_ref(g, pen).map(|t| (t.w, t.h, t.data));
                assert_eq!(fast, slow);
            }
        }
    }

    // Same equivalence over thousands of real CJK / Latin glyphs from the
    // installed TrueType fonts (filled) and the bundled stroke fonts.
    // Slow in debug; run with `--release -- --ignored`.
    #[test]
    #[ignore]
    fn culled_bake_matches_reference_on_system_fonts() {
        let mut checked = 0usize;
        let mut families = vec!["standard", "unicode"];
        for fam in ["DFKai-SB", "標楷體", "MingLiU", "PMingLiU", "Microsoft JhengHei", "Arial"] {
            if crate::sysfont::has_family(fam) {
                families.push(fam);
            }
        }
        let chars: Vec<char> = (0x21u32..0x7f)
            .chain(0x4e00..0x4e00 + 2500)
            .filter_map(char::from_u32)
            .collect();
        for fam in &families {
            let face = Face::resolve(fam);
            for &ch in &chars {
                let Some(g) = face.glyph(ch) else { continue };
                for pen in [PEN_HALF_UNITS, stroke_pen_half_units(true)] {
                    let fast = bake_glyph(&g, pen).map(|t| (t.w, t.h, t.data));
                    let slow = bake_glyph_ref(&g, pen).map(|t| (t.w, t.h, t.data));
                    assert!(fast == slow, "{fam} U+{:04X} pen {pen} differs", ch as u32);
                    checked += 1;
                }
            }
        }
        eprintln!("checked {checked} bakes over {families:?}");
        assert!(checked > 1000);
    }

    // Zoomed in, the text shaders draw a stroke glyph as its centreline read
    // back from the filtered field. Between texel centres that field puts the
    // line up to about half a texel off, so a centreline drawn narrower than
    // that falls apart into dots. Both shaders must keep at least that much.
    #[test]
    fn zoomed_in_stroke_centreline_stays_within_the_shader_floor() {
        let mut worst = 0.0f32;
        for step in 0..=12 {
            let angle = step as f32 * std::f32::consts::FRAC_PI_2 / 12.0;
            let (dx, dy) = (angle.cos(), angle.sin());
            for phase in 0..10 {
                // Shift the stroke across a texel so every sub-texel offset is met.
                let shift = phase as f32 / (10.0 * PX_PER_UNIT);
                let a = [shift, 0.37 * shift];
                let b = [a[0] + 4.0 * dx, a[1] + 4.0 * dy];
                let glyph = Glyph {
                    strokes: vec![vec![a, b]],
                    advance: 4.0,
                    fill_tris: vec![],
                    extent: vec![],
                };
                let tile = bake_glyph(&glyph, PEN_HALF_UNITS).expect("stroke bakes");
                for i in 0..=40 {
                    let t = i as f32 / 40.0;
                    let (gx, gy) = (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]));
                    let field = sample_linear(&tile, gx, gy);
                    let from_centre = tile.pen - (field - 0.5) * 2.0 * SPREAD_UNITS;
                    worst = worst.max(from_centre.abs());
                }
            }
        }
        for (name, source) in [
            ("text.wgsl", include_str!("../../../src/shaders/text.wgsl")),
            (
                "block_text.wgsl",
                include_str!("../../../src/shaders/block_text.wgsl"),
            ),
        ] {
            let floor = wgsl_const(source, "CENTRELINE_FLOOR_UNITS");
            assert!(
                floor >= worst && floor < PEN_HALF_UNITS,
                "{name}: centreline floor {floor} must cover the field's {worst} \
                 and stay inside the pen band {PEN_HALF_UNITS}"
            );
        }
    }
}
