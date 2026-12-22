//! Region reconstruction: coefficient fetch, inverse transform and colour.
//!
//! Everything works on rectangular windows so that a region at a reduced
//! resolution only touches the blocks it needs (FORMAT.md §6, §8).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::cache::{block_bytes, BlockCache, BlockData};
use crate::index::Ranges;
use crate::source::{read_vec, Source};

use crate::entropy::decode_stream;
use crate::error::{alloc_vec, corrupt, Error, Result};
use crate::header::{Bytes, Header};
use crate::index::{streams_per_block, BlockIndex};

/// Sample type of the synthesis. Tests found float32 and float64 equal
/// on the grey fixtures (§6.4).
pub(crate) type Sample = f32;

/// Half-open rectangle `[x0, x1) x [y0, y1)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl Rect {
    pub fn w(&self) -> usize {
        (self.x1 - self.x0) as usize
    }
    pub fn h(&self) -> usize {
        (self.y1 - self.y0) as usize
    }
    /// Number of cells, or an error if it does not fit in `usize` (wasm32).
    pub fn area(&self) -> Result<usize> {
        mul(self.w(), self.h())
    }
}

/// Checked product, reported as a limit error (never wraps on 32-bit targets).
pub(crate) fn mul(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b)
        .ok_or_else(|| Error::LimitExceeded(format!("{a} x {b} elements do not fit in memory")))
}

/// Coefficient range `[c0, c1)` (length `m`) needed to synthesise outputs `[a, b)`.
fn crange(a: u32, b: u32, m: u32) -> (u32, u32) {
    let i0 = a / 2;
    let i1 = (b - 1) / 2;
    (i0.saturating_sub(1), (i1 + 2).min(m))
}

/// Size of the image produced by synthesising level record `r`.
pub(crate) fn res_size(h: &Header, r: usize) -> (u32, u32) {
    if r + 1 < h.levels.len() {
        (h.levels[r + 1].width, h.levels[r + 1].height)
    } else {
        (h.width, h.height)
    }
}

/// Decoded blocks of the current call, keyed by (level, block).
type CallCache = HashMap<(usize, usize), BlockData>;

/// A skipped block, as recorded in lenient mode: `(level, block index, reason)`.
pub(crate) type Skip = (usize, usize, String);

/// Per-call decoding context: limits, lenient flag and a per-call map of
/// decoded blocks so that every block is decoded at most once per call,
/// even when the output is processed in strips. Fully decoded blocks are
/// also shared with later calls through the [`BlockCache`].
pub(crate) struct Decoder<'a> {
    pub h: &'a Header,
    pub idx: &'a BlockIndex,
    pub src: &'a dyn Source,
    pub shared: &'a BlockCache,
    pub max_alloc: u64,
    pub lenient: bool,
    call: RefCell<CallCache>,
    call_bytes: Cell<u64>,
    ranges: RefCell<Vec<Option<Ranges>>>,
    skipped: RefCell<BTreeMap<usize, (usize, String)>>,
    /// First coefficient row used by the current strip, per level.
    strip_y0: RefCell<Vec<u32>>,
}

impl<'a> Decoder<'a> {
    pub fn new(
        h: &'a Header,
        idx: &'a BlockIndex,
        src: &'a dyn Source,
        shared: &'a BlockCache,
        max_alloc: u64,
        lenient: bool,
    ) -> Self {
        Decoder {
            h,
            idx,
            src,
            shared,
            max_alloc,
            lenient,
            call: RefCell::new(HashMap::new()),
            call_bytes: Cell::new(0),
            ranges: RefCell::new(vec![None; h.levels.len()]),
            skipped: RefCell::new(BTreeMap::new()),
            strip_y0: RefCell::new(vec![0; h.levels.len()]),
        }
    }

    /// Allocates a zeroed buffer of `n` elements within the byte limit.
    pub fn alloc<T: Clone + Default>(&self, n: usize) -> Result<Vec<T>> {
        let bytes = (n as u64).saturating_mul(std::mem::size_of::<T>() as u64);
        if bytes > self.max_alloc {
            return Err(Error::LimitExceeded(format!(
                "buffer of {bytes} bytes exceeds max_alloc_bytes = {}",
                self.max_alloc
            )));
        }
        alloc_vec(n)
    }

    /// Skipped blocks so far, sorted by block index.
    pub fn skipped(&self) -> Vec<Skip> {
        self.skipped
            .borrow()
            .iter()
            .map(|(&bi, (k, m))| (*k, bi, m.clone()))
            .collect()
    }

    /// Drops blocks above the current strip from the per-call map: strips go
    /// down, so this call will not need them again.
    pub fn evict_above_strip(&self) {
        let y0 = self.strip_y0.borrow();
        let bh = self.h.block_h;
        let grids = &self.idx.grids;
        let mut freed = 0u64;
        self.call.borrow_mut().retain(|&(k, bi), v| {
            let g = grids[k];
            let j = ((bi - g.first) / g.nx.max(1) as usize) as u64;
            let keep = (j + 1) * u64::from(bh) > u64::from(y0[k]);
            if !keep {
                freed += block_bytes(v);
            }
            keep
        });
        self.call_bytes
            .set(self.call_bytes.get().saturating_sub(freed));
    }

    /// Byte ranges of the blocks of level `k` (memoised per call and in the index).
    fn level_ranges(&self, k: usize) -> Result<Ranges> {
        if let Some(r) = &self.ranges.borrow()[k] {
            return Ok(Arc::clone(r));
        }
        let r = self.idx.level(self.h, self.src, k, self.max_alloc)?;
        self.ranges.borrow_mut()[k] = Some(Arc::clone(&r));
        Ok(r)
    }

    /// Reads block `bi` of level `k` and decodes each of its streams. The
    /// outer error is a read/index failure; the inner ones are per stream.
    pub fn decode_block(&self, k: usize, bi: usize) -> Result<Vec<Result<Vec<i16>>>> {
        let ranges = self.level_ranges(k)?;
        let g = self.idx.grids[k];
        let local = bi - g.first;
        let (start, end) = *ranges
            .get(local)
            .ok_or_else(|| corrupt("block outside its level"))?;
        let raw = read_vec(self.src, start, end - start, self.max_alloc, "block")?;
        let b = Bytes::new(&raw);
        let ns = streams_per_block(self.h, k);
        let l = &self.h.levels[k];
        let (i, j) = (
            (local % g.nx as usize) as u32,
            (local / g.nx as usize) as u32,
        );
        let w = (l.width - i * self.h.block_w).min(self.h.block_w) as usize;
        let hh = (l.height - j * self.h.block_h).min(self.h.block_h) as usize;
        let n = w * hh; // <= MAX_BLOCK_COEFFS
        let len = raw.len() as u64;
        let base = 4 * (ns as u64 - 1);
        if base > len {
            return Err(corrupt(format!("block {bi} smaller than its stream table")));
        }
        let mut offs = Vec::with_capacity(ns + 1);
        offs.push(0u64);
        for q in 1..ns {
            offs.push(u64::from(b.be32(4 * (q as u64 - 1), "stream table")?));
        }
        offs.push(len - base);
        let mut out = Vec::with_capacity(ns);
        for q in 0..ns {
            let (s, e) = (offs[q], offs[q + 1]);
            let r = if s >= e || base + e > len {
                Err(corrupt(format!(
                    "block {bi} stream {q} has an invalid range"
                )))
            } else {
                let st = &raw[(base + s) as usize..(base + e) as usize];
                self.alloc::<i32>(n).and_then(|mut t| {
                    let used = decode_stream(st, &mut t)?;
                    // A type-3 stream names its own length: it must end
                    // exactly where the stream table says the stream ends.
                    if st[0] == 3 && used != st.len() {
                        return Err(corrupt(format!(
                            "block {bi} stream {q}: type-3 data ends at {used} of {}",
                            st.len()
                        )));
                    }
                    // Every symbol kind fits in i16: raw i16, or magnitudes <= 0x3FFF.
                    Ok(t.into_iter().map(|c| c as i16).collect())
                })
            };
            out.push(r);
        }
        Ok(out)
    }

    /// Decoded block `bi` of level `k`: from this call, from the shared
    /// cache, or decoded now. Streams that fail are errors in strict mode and
    /// zeros (empty vectors) in lenient mode.
    fn block(&self, k: usize, bi: usize) -> Result<BlockData> {
        if let Some(v) = self.call.borrow().get(&(k, bi)) {
            return Ok(Arc::clone(v));
        }
        let v = match self.shared.get((k, bi)) {
            Some(v) => v,
            None => {
                let streams = self.decode_block(k, bi)?;
                let mut ok = true;
                let mut out = Vec::with_capacity(streams.len());
                for r in streams {
                    match r {
                        Ok(v) => out.push(v),
                        Err(
                            e @ (Error::Unsupported(_) | Error::Corrupt(_) | Error::Truncated(_)),
                        ) if self.lenient => {
                            ok = false;
                            self.skipped
                                .borrow_mut()
                                .entry(bi)
                                .or_insert_with(|| (k, e.to_string()));
                            out.push(Vec::new());
                        }
                        Err(e) => return Err(e),
                    }
                }
                let v: BlockData = Arc::new(out);
                if ok {
                    self.shared.insert((k, bi), Arc::clone(&v));
                }
                v
            }
        };
        let total = self.call_bytes.get() + block_bytes(&v);
        if total > self.max_alloc {
            return Err(Error::LimitExceeded(format!(
                "decoded blocks need more than max_alloc_bytes = {}",
                self.max_alloc
            )));
        }
        self.call_bytes.set(total);
        self.call.borrow_mut().insert((k, bi), Arc::clone(&v));
        Ok(v)
    }

    /// Fetches sub-bands `subs` (stream index inside the band: 0..4 at level
    /// 0, 0..3 above) of `band` at level `k`, over `rect`, dequantised.
    fn fetch(&self, band: usize, k: usize, subs: &[usize], rect: Rect) -> Result<Vec<Vec<Sample>>> {
        let h = self.h;
        let l = &h.levels[k];
        let g = self.idx.grids[k];
        let nsb = if k == 0 { 4 } else { 3 };
        let q = l.q[band] as Sample;
        let area = rect.area()?;
        let mut planes = Vec::with_capacity(subs.len());
        for _ in subs {
            planes.push(self.alloc::<Sample>(area)?);
        }
        let (bw, bh) = (h.block_w, h.block_h);
        for j in rect.y0 / bh..=(rect.y1 - 1) / bh {
            for i in rect.x0 / bw..=(rect.x1 - 1) / bw {
                let bx0 = i * bw;
                let by0 = j * bh;
                let w = (l.width - bx0).min(bw);
                let hh = (l.height - by0).min(bh);
                // Bounded by MAX_BLOCK_COEFFS, so it fits on any target.
                let n = (w as usize) * (hh as usize);
                let bi = g.first + j as usize * g.nx as usize + i as usize;
                // Intersection of the block with the window.
                let ix0 = bx0.max(rect.x0);
                let ix1 = (bx0 + w).min(rect.x1);
                let iy0 = by0.max(rect.y0);
                let iy1 = (by0 + hh).min(rect.y1);
                let blk = self.block(k, bi)?;
                for (pl, &sb) in planes.iter_mut().zip(subs) {
                    let t = blk
                        .get(band * nsb + sb)
                        .ok_or_else(|| corrupt("missing stream"))?;
                    if t.len() < n {
                        // Lenient: skipped stream, zeros.
                        continue; // skipped: zeros
                    }
                    for y in iy0..iy1 {
                        let src = ((y - by0) * w) as usize;
                        let dst = (y - rect.y0) as usize * rect.w();
                        for x in ix0..ix1 {
                            pl[dst + (x - rect.x0) as usize] =
                                Sample::from(t[src + (x - bx0) as usize]) * q;
                        }
                    }
                }
            }
        }
        Ok(planes)
    }

    /// Synthesises `band` up to the output of level record `top`, over `out`
    /// (in the coordinates of that output, size [`res_size`]).
    pub fn synth_band(&self, band: usize, top: usize, out: Rect) -> Result<Vec<Sample>> {
        let h = self.h;
        // Windows needed at each level, from the top down.
        let mut outs = vec![out; top + 1];
        let mut coefs = vec![out; top + 1];
        for r in (0..=top).rev() {
            let l = &h.levels[r];
            let o = outs[r];
            let (cx0, cx1) = crange(o.x0, o.x1, l.width);
            let (cy0, cy1) = crange(o.y0, o.y1, l.height);
            coefs[r] = Rect {
                x0: cx0,
                y0: cy0,
                x1: cx1,
                y1: cy1,
            };
            if r > 0 {
                outs[r - 1] = coefs[r];
            }
        }
        {
            let mut y0 = self.strip_y0.borrow_mut();
            for (r, c) in coefs.iter().enumerate() {
                y0[r] = c.y0;
            }
        }
        let mut cur = self
            .fetch(band, 0, &[0], coefs[0])?
            .pop()
            .unwrap_or_default();
        for r in 0..=top {
            let l = &h.levels[r];
            let c = coefs[r];
            let s = if r == 0 { [1, 2, 3] } else { [0, 1, 2] };
            let mut sb = self.fetch(band, r, &s, c)?;
            let s3 = sb.pop().unwrap_or_default();
            let s2 = sb.pop().unwrap_or_default();
            let s1 = sb.pop().unwrap_or_default();
            cur = self.synth2d(&cur, &s1, &s2, &s3, c, (l.width, l.height), outs[r])?;
        }
        Ok(cur)
    }
    /// One output of the 1-D synthesis (FORMAT.md §6.1). `l` and `hh` are indexed
    /// by global coefficient index minus `c0`; `m` is the full length.
    #[inline(always)]
    fn syn1(l: &[Sample], hh: &[Sample], c0: u32, m: u32, x: u32) -> Sample {
        let i = x / 2;
        let li = (i - c0) as usize;
        if x.is_multiple_of(2) {
            let im = (i.max(1) - 1).max(c0);
            let him = hh[(im - c0) as usize];
            l[li] - (him + hh[li]) / 2.0
        } else {
            let ip = (i + 1).min(m - 1);
            hh[li] + (l[li] + l[(ip - c0) as usize]) / 2.0
        }
    }

    /// 2-D synthesis over windows: `ll`, `s1`, `s2`, `s3` cover `c` (in a level of
    /// size `m`), the result covers `out` (FORMAT.md §6.2).
    #[allow(clippy::too_many_arguments)]
    fn synth2d(
        &self,
        ll: &[Sample],
        s1: &[Sample],
        s2: &[Sample],
        s3: &[Sample],
        c: Rect,
        m: (u32, u32),
        out: Rect,
    ) -> Result<Vec<Sample>> {
        let cw = c.w();
        let ch = c.h();
        let ow = out.w();
        let ca = c.area()?;
        if ll.len() != ca || s1.len() != ca || s2.len() != ca || s3.len() != ca {
            return Err(corrupt("internal: window size mismatch"));
        }
        // Horizontal: lo = (LL, S2), hi = (S1, S3), for every coefficient row.
        let mut lo: Vec<Sample> = self.alloc(mul(ch, ow)?)?;
        let mut hi: Vec<Sample> = self.alloc(mul(ch, ow)?)?;
        for y in 0..ch {
            let r = y * cw..(y + 1) * cw;
            let (a, b, c1, d) = (&ll[r.clone()], &s2[r.clone()], &s1[r.clone()], &s3[r]);
            let lrow = &mut lo[y * ow..(y + 1) * ow];
            let hrow = &mut hi[y * ow..(y + 1) * ow];
            for (j, x) in (out.x0..out.x1).enumerate() {
                lrow[j] = Self::syn1(a, b, c.x0, m.0, x);
                hrow[j] = Self::syn1(c1, d, c.x0, m.0, x);
            }
        }
        // Vertical, row by row.
        let mut res: Vec<Sample> = self.alloc(out.area()?)?;
        for (j, y) in (out.y0..out.y1).enumerate() {
            let i = y / 2;
            let row = &mut res[j * ow..(j + 1) * ow];
            let li = (i - c.y0) as usize;
            if y.is_multiple_of(2) {
                let im = ((i.max(1) - 1).max(c.y0) - c.y0) as usize;
                let (l0, h0, hm) = (
                    &lo[li * ow..(li + 1) * ow],
                    &hi[li * ow..(li + 1) * ow],
                    &hi[im * ow..(im + 1) * ow],
                );
                for x in 0..ow {
                    row[x] = l0[x] - (hm[x] + h0[x]) / 2.0;
                }
            } else {
                let ip = ((i + 1).min(m.1 - 1) - c.y0) as usize;
                let (l0, h0, lp) = (
                    &lo[li * ow..(li + 1) * ow],
                    &hi[li * ow..(li + 1) * ow],
                    &lo[ip * ow..(ip + 1) * ow],
                );
                for x in 0..ow {
                    row[x] = h0[x] + (l0[x] + lp[x]) / 2.0;
                }
            }
        }
        Ok(res)
    }
}

/// Converts synthesised band values of one pixel to 8-bit output (FORMAT.md §6.4, §7).
#[inline]
pub(crate) fn to_u8(v: f64, round: bool) -> u8 {
    let v = if round { (v + 0.5).floor() } else { v.floor() };
    // `as` saturates (and maps NaN to 0).
    v.clamp(0.0, 255.0) as u8
}

/// Picks the level record whose output is the smallest one that still has
/// at least `out` pixels over the region (FORMAT.md §8).
pub(crate) fn pick_level(h: &Header, region: (u32, u32), out: (u32, u32)) -> usize {
    let n = h.levels.len();
    for r in 0..n {
        let (wr, hr) = res_size(h, r);
        let okx = u64::from(region.0) * u64::from(wr) >= u64::from(out.0) * u64::from(h.width);
        let oky = u64::from(region.1) * u64::from(hr) >= u64::from(out.1) * u64::from(h.height);
        if okx && oky {
            return r;
        }
    }
    n - 1
}

/// Fractional bits of the sampling step (oracle: 16 reproduces every view).
const STEP_BITS: u32 = 16;

/// Corner-aligned nearest-neighbour map from output indices to source
/// indices at a level of size `lsize` (full size `full`), for a region
/// `[start, start + len)` sampled into `out` pixels.
///
/// The step is a truncated fixed-point number with 16 fractional bits:
/// `src = (start' + j * floor(len' * 2^16 / out)) >> 16`, where `start'`
/// and `len'` are the region in level coordinates. For the whole image this
/// is `(j * floor((lsize << 16) / out)) >> 16`; it differs from
/// `floor(j * lsize / out)` exactly when that quotient is an integer, and
/// the oracle follows the fixed-point form (jrc 12x12 and 6x6, stefan).
pub(crate) struct Sampler {
    s0: u128,
    step: u128,
    max: u128,
}

impl Sampler {
    pub fn new(start: u32, len: u32, out: u32, full: u32, lsize: u32) -> Sampler {
        let one = 1u128 << STEP_BITS;
        let full = u128::from(full.max(1));
        Sampler {
            s0: u128::from(start) * u128::from(lsize) * one / full,
            step: u128::from(len) * u128::from(lsize) * one / (full * u128::from(out.max(1))),
            max: u128::from(lsize.saturating_sub(1)),
        }
    }
    /// Source index of output index `j`.
    pub fn at(&self, j: u32) -> u32 {
        (((self.s0 + u128::from(j) * self.step) >> STEP_BITS).min(self.max)) as u32
    }
    /// Source indices of output indices `j0..j1`, allocated fallibly.
    pub fn indices(&self, j0: u32, j1: u32) -> Result<Vec<u32>> {
        let mut v = Vec::new();
        v.try_reserve_exact(j1.saturating_sub(j0) as usize)
            .map_err(|_| Error::OutOfMemory)?;
        v.extend((j0..j1).map(|j| self.at(j)));
        Ok(v)
    }
}

/// Region of the output of level record `top` that a skipped block (level
/// `k`, coefficients `c`) can influence: each synthesis maps coefficients
/// `[a, b)` to outputs `[2a - 1, 2b + 1)` (FORMAT.md §6.1, one tap each side).
pub(crate) fn footprint(h: &Header, k: usize, c: Rect, top: usize) -> Rect {
    let mut r = c;
    for lvl in k..=top {
        let (w, hh) = res_size(h, lvl);
        r = Rect {
            x0: (2 * u64::from(r.x0)).saturating_sub(1) as u32,
            y0: (2 * u64::from(r.y0)).saturating_sub(1) as u32,
            x1: (2 * u64::from(r.x1) + 1).min(u64::from(w)) as u32,
            y1: (2 * u64::from(r.y1) + 1).min(u64::from(hh)) as u32,
        };
    }
    r
}
