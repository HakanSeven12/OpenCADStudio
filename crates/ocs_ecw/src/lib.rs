//! Clean-room, pure-Rust decoder for ECW (ERDAS Compressed Wavelets) rasters.
//!
//! The format knowledge comes only from `FORMAT.md`, written from expired
//! patents, byte analysis of publicly distributed sample files and the output of a
//! read-only reference decoder used as an oracle (see its last section).
//!
//! # Scope
//!
//! - ECW version 2 (flat header) and version 3 (box container), 8-bit data,
//!   greyscale and RGB (stored as YCbCr), with extra bands such as alpha.
//! - Full image, reduced views (`1/2^k`) and arbitrary regions at any output
//!   size; a region only decodes the blocks it touches.
//! - Unknown stream types, cell types and other features are refused with
//!   [`Error::Unsupported`] instead of producing wrong pixels.
//!
//! # Accuracy
//!
//! Against the oracle, greyscale pixels are within ±1 (about 98 % exact) and
//! colour pixels within ±2; see `FORMAT.md` §10.
//!
//! # Safety limits
//!
//! Every call is bounded by [`Limits`] (output and reconstructed pixels,
//! largest buffer), so a small hostile file cannot make the decoder use
//! unbounded time or memory; exceeding them gives [`Error::LimitExceeded`].
//!
//! # Example
//!
//! ```no_run
//! let ecw = ocs_ecw::Ecw::from_bytes(std::fs::read("image.ecw")?)?;
//! let info = ecw.info();
//! println!("{} x {}, {} bands", info.width, info.height, info.bands);
//! let preview = ecw.decode_level(4)?; // 1/16 of the full size
//! assert_eq!(preview.width, info.width >> 4);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod cache;
mod decode;
mod entropy;
mod error;
mod header;
mod index;
mod source;
mod type3;
#[cfg(test)]
mod type3_encoder;

#[cfg(any(test, feature = "test-hooks"))]
pub mod sample;

use std::io::{Read, Seek};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use cache::BlockCache;
pub use cache::CacheStats;
pub use source::{BytesSource, ReaderSource, Source};

use decode::{footprint, mul, pick_level, res_size, to_u8, Decoder, Rect, Sampler};
pub use error::{Error, Result};
pub use header::Units;
use header::{Header, IndexKind};
use index::BlockIndex;

// Compile-time check: an opened file can be shared between threads.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Ecw>();
};

/// Colour space declared in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColorSpace {
    /// One (or more) grey bands, written as is.
    Greyscale,
    /// Red, green and blue, stored as YCbCr in bands 0, 1 and 2; further
    /// bands (e.g. alpha) are written as is.
    Rgb,
}

/// Size of one resolution level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelSize {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// Description of an ECW file.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Info {
    /// Format version: 2 or 3.
    pub version: u8,
    /// Width of the full-resolution image, in pixels.
    pub width: u32,
    /// Height of the full-resolution image, in pixels.
    pub height: u32,
    /// Number of bands (channels of the decoded image).
    pub bands: u16,
    /// Colour space.
    pub color_space: ColorSpace,
    /// Index of the alpha band, if the file declares one (v3 `cdef`).
    pub alpha_band: Option<u16>,
    /// Sizes of the resolution levels that can be reconstructed, from the
    /// full image (index 0) down to the coarsest one. Its length is the
    /// number of resolution levels; GDAL lists all but the first as overviews.
    pub levels: Vec<LevelSize>,
    /// Block size of the compressed tiles, in coefficients.
    pub block_size: (u32, u32),
    /// Target compression ratio written by the encoder.
    pub compression_rate_target: u16,
    /// Affine geotransform as GDAL reports it
    /// (`[origin_x, cell_x, 0, origin_y, 0, -|cell_y|]`), or `None` when the
    /// file carries only the trivial one.
    pub geotransform: Option<[f64; 6]>,
    /// ER Mapper datum name, as stored (e.g. `"RAW"`, `"NAD83"`, `"WGS84"`).
    pub datum: String,
    /// ER Mapper projection name, as stored (e.g. `"RAW"`, `"L2CAL6M"`, `"EPSG:31984"`).
    pub projection: String,
    /// Linear units of the georeferencing, when known.
    pub units: Option<Units>,
    /// EPSG code from the v3 GeoKeys, when present.
    pub epsg: Option<u32>,
    /// v3 `meta` box (XML file metadata), when present.
    pub metadata_xml: Option<String>,
}

/// An 8-bit image with interleaved channels (`channels` bytes per pixel,
/// rows top to bottom).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Channels per pixel (equal to [`Info::bands`]).
    pub channels: u16,
    /// Pixel data, `width * height * channels` bytes.
    pub data: Vec<u8>,
}

/// Resource limits applied when opening and on every decode call.
///
/// The defaults allow a 16384 x 16384 output (or reconstruction), 1 GiB
/// buffers and a 64 MiB block cache; raise them to decode very large images
/// in one call, or decode in tiles with [`Ecw::decode_region`] /
/// [`Ecw::decode_level_window`]. Build with
/// `Limits { max_pixels: .., ..Limits::default() }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// Largest number of pixels per call, counted both for the output image
    /// and for the area reconstructed at the chosen level.
    pub max_pixels: u64,
    /// Largest single buffer, and largest total of decoded blocks held at
    /// once, in bytes. It also bounds the loading of the block index (the
    /// decompressed type-3 table, the level tables, the bytes buffered to
    /// measure one stream during the walk).
    pub max_alloc_bytes: u64,
    /// Budget of the block cache shared by all calls on one [`Ecw`] and on
    /// all its clones, in bytes of decoded coefficients; 0 disables it.
    /// Unlike the other two limits, which belong to each handle, this one
    /// belongs to the shared cache: see [`Ecw::set_limits`].
    pub cache_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_pixels: 1 << 28,
            max_alloc_bytes: 1 << 30,
            cache_bytes: 64 << 20,
        }
    }
}

impl Limits {
    /// Default limits with another cache budget.
    pub fn with_cache_bytes(mut self, cache_bytes: u64) -> Self {
        self.cache_bytes = cache_bytes;
        self
    }
    /// Default limits with another pixel bound.
    pub fn with_max_pixels(mut self, max_pixels: u64) -> Self {
        self.max_pixels = max_pixels;
        self
    }
    /// Default limits with another allocation bound.
    pub fn with_max_alloc_bytes(mut self, max_alloc_bytes: u64) -> Self {
        self.max_alloc_bytes = max_alloc_bytes;
        self
    }
}

/// Options of the `*_with` decode calls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DecodeOptions {
    /// When `true`, a block whose stream is unsupported, corrupt or truncated
    /// is decoded as zero coefficients and reported in
    /// [`Decoded::skipped`], instead of failing the whole call. Default:
    /// `false` (strict).
    pub lenient: bool,
}

impl DecodeOptions {
    /// Strict decoding (the default).
    pub fn strict() -> Self {
        DecodeOptions::default()
    }
    /// Lenient decoding: see [`DecodeOptions::lenient`].
    pub fn lenient() -> Self {
        DecodeOptions { lenient: true }
    }
}

/// A block that lenient decoding replaced by zeros.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SkippedBlock {
    /// Level record of the block (0 = coarsest).
    pub level: usize,
    /// Block column and row in the block grid of that level.
    pub block: (u32, u32),
    /// Why it was skipped.
    pub reason: String,
    /// Output pixels that the block can influence, `[x0, y0, x1, y1)`
    /// (conservative: one filter tap per synthesis step), or `None` if no
    /// output pixel is affected.
    pub output_rect: Option<[u32; 4]>,
}

/// Result of a `*_with` decode call.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Decoded {
    /// The decoded image.
    pub image: Image,
    /// Blocks replaced by zeros (always empty in strict mode).
    pub skipped: Vec<SkippedBlock>,
}

/// Source wrapper that counts the bytes read (reported in [`CacheStats`]).
struct Counted {
    inner: Box<dyn Source>,
    read: AtomicU64,
}

impl Source for Counted {
    fn len(&self) -> u64 {
        self.inner.len()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.read.fetch_add(buf.len() as u64, Ordering::Relaxed);
        self.inner.read_at(offset, buf)
    }
}

/// An opened ECW file.
///
/// Opening reads only the header (and nothing of the block index for
/// index types other than the raw table's location); pixels are decoded on
/// demand by the `decode_*` methods, which read only the parts of the index
/// and the blocks they need. Decoded blocks are kept in an LRU cache shared
/// by all calls (budget [`Limits::cache_bytes`]). The value can be shared
/// between threads; clones share the source, the index and the cache.
#[derive(Clone)]
pub struct Ecw {
    src: Arc<Counted>,
    header: Header,
    index: Arc<BlockIndex>,
    cache: Arc<BlockCache>,
    info: Info,
    limits: Limits,
}

impl std::fmt::Debug for Ecw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ecw")
            .field("info", &self.info)
            .field("limits", &self.limits)
            .field("source_len", &self.src.len())
            .finish_non_exhaustive()
    }
}

/// Source rows synthesised per strip when decoding large outputs.
const STRIP_ROWS: u32 = 512;

impl Ecw {
    /// Opens an ECW file held in memory, with the default [`Limits`].
    pub fn from_bytes(data: Vec<u8>) -> Result<Ecw> {
        Ecw::from_source_with_limits(data, Limits::default())
    }

    /// Opens an ECW file held in memory, with the given limits.
    pub fn from_bytes_with_limits(data: Vec<u8>, limits: Limits) -> Result<Ecw> {
        Ecw::from_source_with_limits(data, limits)
    }

    /// Opens an ECW file from a seekable reader (e.g. a `File`), with the
    /// default [`Limits`]. Only the header is read now; blocks are read on
    /// demand.
    pub fn open<R: Read + Seek + Send + 'static>(r: R) -> Result<Ecw> {
        Ecw::open_with_limits(r, Limits::default())
    }

    /// [`Ecw::open`] with the given limits.
    pub fn open_with_limits<R: Read + Seek + Send + 'static>(r: R, limits: Limits) -> Result<Ecw> {
        Ecw::from_source_with_limits(ReaderSource::new(r)?, limits)
    }

    /// Opens an ECW file from any [`Source`], with the default [`Limits`].
    pub fn from_source<S: Source + 'static>(src: S) -> Result<Ecw> {
        Ecw::from_source_with_limits(src, Limits::default())
    }

    /// Opens an ECW file from any [`Source`], with the given limits. Reads
    /// the header structures only.
    pub fn from_source_with_limits<S: Source + 'static>(src: S, limits: Limits) -> Result<Ecw> {
        let src = Arc::new(Counted {
            inner: Box::new(src),
            read: AtomicU64::new(0),
        });
        let header = header::parse(&*src, limits.max_alloc_bytes)?;
        let color_space = match header.color_code {
            1 => ColorSpace::Greyscale,
            2 if header.nbands >= 3 => ColorSpace::Rgb,
            2 => {
                return Err(Error::Unsupported(format!(
                    "RGB colour space with {} band(s)",
                    header.nbands
                )))
            }
            c => return Err(Error::Unsupported(format!("colour space code {c}"))),
        };
        if let IndexKind::V2Walk { index_type, .. } = header.index {
            if index_type != 3 {
                return Err(Error::Unsupported(format!(
                    "v2 block index type {index_type}"
                )));
            }
        }
        let index = BlockIndex::new(&header)?;
        let n = header.levels.len();
        let levels = (0..n)
            .rev()
            .map(|r| {
                let (width, height) = res_size(&header, r);
                LevelSize { width, height }
            })
            .collect();
        let info = Info {
            version: header.version,
            width: header.width,
            height: header.height,
            bands: header.nbands,
            color_space,
            alpha_band: header.alpha_band,
            levels,
            block_size: (header.block_w, header.block_h),
            compression_rate_target: header.rate_target,
            geotransform: header.geotransform,
            datum: header.datum.clone(),
            projection: header.projection.clone(),
            units: header.units,
            epsg: header.epsg,
            metadata_xml: header.metadata_xml.clone(),
        };
        Ok(Ecw {
            src,
            header,
            index: Arc::new(index),
            cache: Arc::new(BlockCache::new(limits.cache_bytes)),
            info,
            limits,
        })
    }

    /// Statistics of the block cache, and bytes read from the source.
    pub fn cache_stats(&self) -> CacheStats {
        let mut s = self.cache.stats();
        s.bytes_read = self.src.read.load(Ordering::Relaxed);
        s
    }

    /// Empties the block cache and resets its hit/miss counters.
    pub fn clear_cache(&self) {
        self.cache.clear();
        self.cache.reset_counters();
    }

    /// File description: size, bands, colour space, levels, georeferencing.
    pub fn info(&self) -> &Info {
        &self.info
    }

    /// Limits in force.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Changes the limits for the following decode calls of this handle.
    ///
    /// `max_pixels` and `max_alloc_bytes` are per handle: clones keep their
    /// own values. `cache_bytes` is the budget of the cache that this handle
    /// shares with its clones, so it changes at once for all of them (the
    /// last call wins), and the cache is trimmed to it.
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
        self.cache.set_budget(limits.cache_bytes);
    }

    /// Decodes the full-resolution image.
    pub fn decode_full(&self) -> Result<Image> {
        self.decode_full_with(&DecodeOptions::strict())
            .map(|d| d.image)
    }

    /// [`Ecw::decode_full`] with options.
    pub fn decode_full_with(&self, opts: &DecodeOptions) -> Result<Decoded> {
        let (w, h) = (self.header.width, self.header.height);
        self.decode_region_with(0, 0, w, h, w, h, opts)
    }

    /// Decodes the whole image reduced by `2^k`: the output is
    /// `(width >> k) x (height >> k)` pixels, as GDAL produces it for that
    /// size (`level = 0` is the full image).
    ///
    /// The view is made, like the reference decoder, from the smallest
    /// reconstructed level that is at least as large, sampled by corner
    /// aligned nearest neighbour.
    pub fn decode_level(&self, level: usize) -> Result<Image> {
        self.decode_level_with(level, &DecodeOptions::strict())
            .map(|d| d.image)
    }

    /// [`Ecw::decode_level`] with options.
    pub fn decode_level_with(&self, level: usize, opts: &DecodeOptions) -> Result<Decoded> {
        let (vw, vh) = self.view_size(level)?;
        self.decode_level_window_with(level, 0, 0, vw, vh, opts)
    }

    /// Decodes resolution level `i` of [`Info::levels`] at its native size,
    /// without resampling.
    pub fn decode_resolution(&self, i: usize) -> Result<Image> {
        let l = self
            .info
            .levels
            .get(i)
            .copied()
            .ok_or_else(|| Error::InvalidArgument(format!("resolution {i} does not exist")))?;
        let (w, h) = (self.header.width, self.header.height);
        self.decode_region(0, 0, w, h, l.width, l.height)
    }

    /// Decodes the full-resolution region `x..x+w`, `y..y+h` into an image of
    /// `out_w x out_h` pixels.
    ///
    /// The coarsest level that still has at least `out_w x out_h` pixels over
    /// the region is reconstructed, only over the blocks the region touches,
    /// and sampled by corner-aligned nearest neighbour with a 16.16
    /// fixed-point step (`src = (j * floor((level_w << 16) / out_w)) >> 16`
    /// for the whole image), which is what the reference decoder does.
    pub fn decode_region(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        out_w: u32,
        out_h: u32,
    ) -> Result<Image> {
        self.decode_region_with(x, y, w, h, out_w, out_h, &DecodeOptions::strict())
            .map(|d| d.image)
    }

    /// [`Ecw::decode_region`] with options.
    #[allow(clippy::too_many_arguments)]
    pub fn decode_region_with(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        out_w: u32,
        out_h: u32,
        opts: &DecodeOptions,
    ) -> Result<Decoded> {
        let hd = &self.header;
        if w == 0 || h == 0 || out_w == 0 || out_h == 0 {
            return Err(Error::InvalidArgument("empty region or output".into()));
        }
        if u64::from(x) + u64::from(w) > u64::from(hd.width)
            || u64::from(y) + u64::from(h) > u64::from(hd.height)
        {
            return Err(Error::InvalidArgument(format!(
                "region {x},{y} {w}x{h} outside the {}x{} image",
                hd.width, hd.height
            )));
        }
        self.check_output(out_w, out_h)?;
        let r = pick_level(hd, (w, h), (out_w, out_h));
        let (lw, lh) = res_size(hd, r);
        let sx = Sampler::new(x, w, out_w, hd.width, lw);
        let sy = Sampler::new(y, h, out_h, hd.height, lh);
        self.render(r, &sx, (0, out_w), &sy, (0, out_h), opts)
    }

    /// Decodes the pixels `x..x+w`, `y..y+h` of the view returned by
    /// [`Ecw::decode_level`]`(level)`, without decoding the rest of it.
    ///
    /// The pixels are identical to the same window of the whole view; this is
    /// the call to use for tiles of a reduced view.
    pub fn decode_level_window(
        &self,
        level: usize,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
    ) -> Result<Image> {
        self.decode_level_window_with(level, x, y, w, h, &DecodeOptions::strict())
            .map(|d| d.image)
    }

    /// [`Ecw::decode_level_window`] with options.
    pub fn decode_level_window_with(
        &self,
        level: usize,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        opts: &DecodeOptions,
    ) -> Result<Decoded> {
        let hd = &self.header;
        let (vw, vh) = self.view_size(level)?;
        if w == 0
            || h == 0
            || u64::from(x) + u64::from(w) > u64::from(vw)
            || u64::from(y) + u64::from(h) > u64::from(vh)
        {
            return Err(Error::InvalidArgument(format!(
                "window {x},{y} {w}x{h} outside the {vw}x{vh} view"
            )));
        }
        self.check_output(w, h)?;
        let r = pick_level(hd, (hd.width, hd.height), (vw, vh));
        let (lw, lh) = res_size(hd, r);
        let sx = Sampler::new(0, hd.width, vw, hd.width, lw);
        let sy = Sampler::new(0, hd.height, vh, hd.height, lh);
        self.render(r, &sx, (x, x + w), &sy, (y, y + h), opts)
    }

    fn view_size(&self, level: usize) -> Result<(u32, u32)> {
        let (w, h) = (self.header.width, self.header.height);
        if level >= 32 || (w >> level) == 0 || (h >> level) == 0 {
            return Err(Error::InvalidArgument(format!(
                "level {level} is smaller than one pixel"
            )));
        }
        Ok((w >> level, h >> level))
    }

    /// Checks an output size against the limits, before any allocation.
    fn check_output(&self, w: u32, h: u32) -> Result<()> {
        let px = u64::from(w) * u64::from(h);
        // (2^32 - 1)^2 times up to 65535 bands overflows u64: saturate.
        let bytes = px.saturating_mul(u64::from(self.header.nbands));
        if px > self.limits.max_pixels || bytes > self.limits.max_alloc_bytes {
            return Err(Error::LimitExceeded(format!(
                "output of {w}x{h} pixels exceeds {:?}",
                self.limits
            )));
        }
        Ok(())
    }

    /// Reconstructs level record `r` at the source columns `sx(jx0..jx1)`
    /// and rows `sy(jy0..jy1)` and converts to 8-bit pixels.
    fn render(
        &self,
        r: usize,
        sx: &Sampler,
        (jx0, jx1): (u32, u32),
        sy: &Sampler,
        (jy0, jy1): (u32, u32),
        opts: &DecodeOptions,
    ) -> Result<Decoded> {
        let hd = &self.header;
        let (out_w, out_h) = (jx1 - jx0, jy1 - jy0);
        let nb = usize::from(hd.nbands);
        // Area reconstructed at level r, checked before decoding anything.
        let (sx0, sx1) = (sx.at(jx0), sx.at(jx1 - 1) + 1);
        let src_rows = u64::from(sy.at(jy1 - 1) - sy.at(jy0) + 1);
        if u64::from(sx1 - sx0) * src_rows > self.limits.max_pixels {
            return Err(Error::LimitExceeded(format!(
                "reconstructing {}x{src_rows} pixels exceeds max_pixels = {}",
                sx1 - sx0,
                self.limits.max_pixels
            )));
        }
        let xs = sx.indices(jx0, jx1)?;
        let ys = sy.indices(jy0, jy1)?;
        let total = mul(mul(out_w as usize, out_h as usize)?, nb)?;
        let dec = Decoder::new(
            hd,
            &self.index,
            &*self.src,
            &self.cache,
            self.limits.max_alloc_bytes,
            opts.lenient,
        );
        let mut data: Vec<u8> = dec.alloc(total)?;
        let rgb = self.info.color_space == ColorSpace::Rgb;
        let alpha = hd.alpha_band.map(usize::from);
        let mut row = 0usize;
        while row < ys.len() {
            // Strip of output rows whose source rows span < STRIP_ROWS.
            let mut end = row + 1;
            while end < ys.len() && ys[end] - ys[row] < STRIP_ROWS {
                end += 1;
            }
            let rect = Rect {
                x0: sx0,
                x1: sx1,
                y0: ys[row],
                y1: ys[end - 1] + 1,
            };
            let mut planes = Vec::with_capacity(nb);
            for b in 0..nb {
                planes.push(dec.synth_band(b, r, rect)?);
            }
            dec.evict_above_strip();
            let rw = rect.w();
            let mut px = vec![0f64; nb];
            for (oj, &syy) in ys[row..end].iter().enumerate() {
                let srow = (syy - rect.y0) as usize * rw;
                let orow = (row + oj) * out_w as usize * nb;
                for (oi, &sxx) in xs.iter().enumerate() {
                    let si = srow + (sxx - sx0) as usize;
                    for (b, p) in planes.iter().enumerate() {
                        px[b] = f64::from(p[si]);
                    }
                    let o = &mut data[orow + oi * nb..orow + (oi + 1) * nb];
                    // Grey bands: floor (FORMAT.md §6.4). Colour and every other
                    // band of an RGB file: round half up (same
                    // section). The alpha band is always rounded, in grey and
                    // RGB files alike.
                    let first = if rgb {
                        let (yy, u, v) = (px[0], px[1], px[2]);
                        // YCbCr without offset, JPEG constants (FORMAT.md §7).
                        o[0] = to_u8(yy + 1.402 * v, true);
                        o[1] = to_u8(yy - 0.344136 * u - 0.714136 * v, true);
                        o[2] = to_u8(yy + 1.772 * u, true);
                        3
                    } else {
                        0
                    };
                    for b in first..nb {
                        o[b] = to_u8(px[b], rgb || Some(b) == alpha);
                    }
                }
            }
            row = end;
        }
        let skipped = dec
            .skipped()
            .into_iter()
            .map(|(k, bi, reason)| {
                let g = self.index.grids[k];
                let (bx, by) = ((bi - g.first) as u32 % g.nx, (bi - g.first) as u32 / g.nx);
                let l = &hd.levels[k];
                let c = Rect {
                    x0: bx * hd.block_w,
                    y0: by * hd.block_h,
                    x1: ((bx + 1) * hd.block_w).min(l.width),
                    y1: ((by + 1) * hd.block_h).min(l.height),
                };
                let f = footprint(hd, k, c, r);
                // xs and ys are non-decreasing.
                let ox0 = xs.partition_point(|&v| v < f.x0) as u32;
                let ox1 = xs.partition_point(|&v| v < f.x1) as u32;
                let oy0 = ys.partition_point(|&v| v < f.y0) as u32;
                let oy1 = ys.partition_point(|&v| v < f.y1) as u32;
                SkippedBlock {
                    level: k,
                    block: (bx, by),
                    reason,
                    output_rect: (ox0 < ox1 && oy0 < oy1).then_some([ox0, oy0, ox1, oy1]),
                }
            })
            .collect();
        Ok(Decoded {
            image: Image {
                width: out_w,
                height: out_h,
                channels: hd.nbands,
                data,
            },
            skipped,
        })
    }
}
