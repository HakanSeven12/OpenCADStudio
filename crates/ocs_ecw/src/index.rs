//! Location of the compressed blocks (FORMAT.md §2.3–§2.5, §3.3).
//!
//! Blocks are stored level by level (coarsest first), in row order inside a
//! level. Each block covers `block_w x block_h` coefficients of the
//! sub-bands of its level; the last column and row are cut.

use crate::entropy::stream_len;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::error::{corrupt, format_error_copy, Error, Result};
use crate::header::{Bytes, Header, IndexKind};
use crate::source::{read_vec, Source};

/// Geometry of the block grid of one level.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Grid {
    pub nx: u32,
    pub ny: u32,
    /// Index of the first block of this level in the global list.
    pub first: usize,
}

impl Grid {
    /// Number of blocks of the level (fits: checked by [`grids`]).
    fn blocks(&self) -> usize {
        self.nx as usize * self.ny as usize
    }
}

/// Byte ranges `[start, end)` (absolute file offsets) of the blocks of one level.
pub(crate) type Ranges = Arc<[(u64, u64)]>;

/// Memo of one level: the ranges, or the format error that loading them
/// gave (repeated without new I/O). Errors that depend on the moment or the
/// caller (I/O, limits, memory) are not memoised.
type LevelMemo = Option<std::result::Result<Ranges, Error>>;

/// What the type-3 compressed index gave, once tried.
#[derive(Debug, Clone)]
enum CompressedIndex {
    /// The decompressed raw table, checked whole (monotonic, inside the
    /// data area).
    Table(Arc<[u8]>),
    /// Unusable (damaged, inconsistent or not understood): walk the blocks.
    Walk,
}

/// Lazy block index: the grid geometry is computed at open; the byte
/// ranges of a level are read (or walked) the first time a request needs
/// that level, and memoised.
///
/// Locking: each level has its own memo, locked only to read or store it,
/// never during I/O; a raw table (v2 type 1, v3) is read with no lock held.
/// The loads that depend on each other (decompressing the type-3 table and
/// the sequential walk, where level `k` starts where level `k - 1` ends)
/// are serialised by `chain_load`, which requests for already loaded
/// levels never take.
#[derive(Debug)]
pub(crate) struct BlockIndex {
    pub grids: Vec<Grid>,
    total: usize,
    memo: Vec<Mutex<LevelMemo>>,
    compressed: Mutex<Option<CompressedIndex>>,
    chain_load: Mutex<()>,
}

/// Every memo is written only with a complete value, so a lock poisoned by
/// a panicking thread still guards consistent data.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn memo_copy(m: &std::result::Result<Ranges, Error>) -> Result<Ranges> {
    match m {
        Ok(r) => Ok(Arc::clone(r)),
        // Only format errors are stored, and they always have a copy.
        Err(e) => Err(format_error_copy(e).unwrap_or_else(|| corrupt(e.to_string()))),
    }
}

/// Number of streams in a block of level `k` (FORMAT.md §2.4).
pub(crate) fn streams_per_block(h: &Header, level: usize) -> usize {
    usize::from(h.nbands) * if level == 0 { 4 } else { 3 }
}

/// Block grids of all levels and the total number of blocks. Every stream
/// takes at least one byte of the data area, so the block and stream counts
/// are bounded by the file size before anything is allocated.
pub(crate) fn grids(h: &Header) -> Result<(Vec<Grid>, usize)> {
    let too_many = || corrupt("more streams than bytes in the data area");
    let mut v = Vec::with_capacity(h.levels.len());
    let mut first: u64 = 0;
    let mut streams: u64 = 0;
    let data_len = h.data_end.saturating_sub(h.data_base);
    for (k, l) in h.levels.iter().enumerate() {
        let nx = l.width.div_ceil(h.block_w);
        let ny = l.height.div_ceil(h.block_h);
        // u32 x u32 always fits in u64.
        let nblk = u64::from(nx) * u64::from(ny);
        if nblk > data_len {
            return Err(too_many());
        }
        v.push(Grid {
            nx,
            ny,
            first: usize::try_from(first).map_err(|_| too_many())?,
        });
        first = first.checked_add(nblk).ok_or_else(too_many)?;
        streams = nblk
            .checked_mul(streams_per_block(h, k) as u64)
            .and_then(|s| s.checked_add(streams))
            .filter(|&s| s <= data_len)
            .ok_or_else(too_many)?;
    }
    // first <= streams <= data_len; usize must hold it for the indexing.
    let total = usize::try_from(first).map_err(|_| too_many())?;
    Ok((v, total))
}

impl BlockIndex {
    /// Grid geometry and consistency checks only; reads nothing.
    pub fn new(h: &Header) -> Result<BlockIndex> {
        let (grids, total) = grids(h)?;
        if let IndexKind::V2Raw { entries, .. } = h.index {
            if entries != total as u64 + 1 {
                return Err(corrupt(format!(
                    "raw block index has {entries} entries for {total} blocks"
                )));
            }
        }
        if let IndexKind::V3 { table_at } = h.index {
            let need = (total as u64)
                .checked_mul(12)
                .and_then(|n| table_at.checked_add(n));
            if need.is_none_or(|e| e > h.data_end) {
                return Err(Error::Truncated("v3 block index"));
            }
        }
        Ok(BlockIndex {
            memo: (0..grids.len()).map(|_| Mutex::new(None)).collect(),
            grids,
            total,
            compressed: Mutex::new(None),
            chain_load: Mutex::new(()),
        })
    }

    fn memoised(&self, k: usize) -> Option<Result<Ranges>> {
        lock(&self.memo[k]).as_ref().map(memo_copy)
    }

    /// Stores a load result (if it is memoisable and nothing was stored
    /// meanwhile) and returns what the memo holds.
    fn store(&self, k: usize, r: Result<Ranges>) -> Result<Ranges> {
        let mut m = lock(&self.memo[k]);
        if let Some(have) = m.as_ref() {
            return memo_copy(have);
        }
        match r {
            Ok(v) => {
                *m = Some(Ok(Arc::clone(&v)));
                Ok(v)
            }
            Err(e) => {
                if let Some(c) = format_error_copy(&e) {
                    *m = Some(Err(c));
                }
                Err(e)
            }
        }
    }

    /// Byte ranges of the blocks of level `k`, loading them if needed (for
    /// a walked index, the coarser levels are walked first).
    pub fn level(&self, h: &Header, src: &dyn Source, k: usize, max_alloc: u64) -> Result<Ranges> {
        if let Some(r) = self.memoised(k) {
            return r;
        }
        match h.index {
            IndexKind::V2Raw { table_at, .. } => {
                let r = self.load_raw(h, src, k, table_at, max_alloc);
                self.store(k, r)
            }
            IndexKind::V3 { table_at } => {
                let r = self.load_v3(h, src, k, table_at, max_alloc);
                self.store(k, r)
            }
            IndexKind::V2Walk {
                content_at,
                content_len,
                ..
            } => {
                let _chain = lock(&self.chain_load);
                if let Some(r) = self.memoised(k) {
                    return r;
                }
                match self.compressed_index(h, src, content_at, content_len, max_alloc)? {
                    Some(CompressedIndex::Table(t)) => {
                        let g = self.grids[k];
                        check_ranges_alloc(g.blocks(), max_alloc)?;
                        let off = 8 * g.first;
                        let r = t
                            .get(off..off + 8 * (g.blocks() + 1))
                            .ok_or_else(|| corrupt("decompressed index too short"))
                            .and_then(|raw| raw_ranges(h, raw, g.first, g.blocks()));
                        self.store(k, r)
                    }
                    Some(CompressedIndex::Walk) | None => self.walk_through(h, src, k, max_alloc),
                }
            }
        }
    }

    fn load_raw(
        &self,
        h: &Header,
        src: &dyn Source,
        k: usize,
        table_at: u64,
        max_alloc: u64,
    ) -> Result<Ranges> {
        let g = self.grids[k];
        let n = g.blocks();
        check_ranges_alloc(n, max_alloc)?;
        // n + first <= total <= data_len < 2^62: no overflow below.
        let raw = read_vec(
            src,
            table_at + 8 * g.first as u64,
            8 * (n as u64 + 1),
            max_alloc,
            "block index",
        )?;
        raw_ranges(h, &raw, g.first, n)
    }

    fn load_v3(
        &self,
        h: &Header,
        src: &dyn Source,
        k: usize,
        table_at: u64,
        max_alloc: u64,
    ) -> Result<Ranges> {
        let g = self.grids[k];
        let n = g.blocks();
        check_ranges_alloc(n, max_alloc)?;
        let raw = read_vec(
            src,
            table_at + 12 * g.first as u64,
            12 * n as u64,
            max_alloc,
            "v3 block index",
        )?;
        let b = Bytes::new(&raw);
        let data_base = table_at + 12 * self.total as u64;
        let mut v = Vec::with_capacity(n);
        for i in 0..n {
            let s = b.le64(12 * i as u64, "v3 block index")?;
            let len = u64::from(b.le32(12 * i as u64 + 8, "v3 block index")?);
            match s.checked_add(len) {
                Some(e) if s >= data_base && e <= h.data_end => v.push((s, e)),
                _ => {
                    return Err(corrupt(format!(
                        "block {} has an invalid range",
                        g.first + i
                    )))
                }
            }
        }
        Ok(v.into())
    }

    /// Walks levels `0..=k` in order, reusing the memoised ones (called with
    /// `chain_load` held).
    fn walk_through(
        &self,
        h: &Header,
        src: &dyn Source,
        k: usize,
        max_alloc: u64,
    ) -> Result<Ranges> {
        let mut start = h.data_base;
        let mut last = None;
        for j in 0..=k {
            let r = match self.memoised(j) {
                Some(r) => r?,
                None => {
                    let r = walk_level(h, src, self.grids[j], j, start, max_alloc);
                    self.store(j, r)?
                }
            };
            start = r.last().map_or(start, |x| x.1);
            last = Some(r);
        }
        // 0..=k is never empty.
        last.ok_or_else(|| corrupt("empty level list"))
    }

    /// The type-3 compressed index, decompressed and checked once (called
    /// with `chain_load` held). `None`: not usable for this call only (not
    /// enough memory), walk without memoising.
    fn compressed_index(
        &self,
        h: &Header,
        src: &dyn Source,
        at: u64,
        len: u64,
        max_alloc: u64,
    ) -> Result<Option<CompressedIndex>> {
        if let Some(c) = lock(&self.compressed).as_ref() {
            return Ok(Some(c.clone()));
        }
        // The table has total + 1 entries of 8 bytes; total <= data_len.
        let want = (self.total as u64 + 1).saturating_mul(8);
        if want > max_alloc || len > max_alloc {
            return Err(Error::LimitExceeded(format!(
                "compressed block index of {len} bytes for a {want}-byte table"
            )));
        }
        let content = read_vec(src, at, len, max_alloc, "block index")?;
        let c = match crate::type3::decompress_type3(&content, want as usize) {
            // The table must fill the index content exactly and be usable
            // as a whole; otherwise the blocks are walked instead (the table
            // is redundant with them).
            Ok((t, used)) if used as u64 == len && table_is_sane(h, &t) => {
                CompressedIndex::Table(t.into())
            }
            Ok(_) => CompressedIndex::Walk,
            Err(Error::OutOfMemory) => return Ok(None),
            Err(e) if format_error_copy(&e).is_some() => CompressedIndex::Walk,
            Err(e) => return Err(e),
        };
        *lock(&self.compressed) = Some(c.clone());
        Ok(Some(c))
    }
}

/// The level ranges take 16 bytes per block.
fn check_ranges_alloc(n: usize, max_alloc: u64) -> Result<()> {
    if (n as u64).saturating_mul(16) > max_alloc {
        return Err(Error::LimitExceeded(format!("block index of {n} blocks")));
    }
    Ok(())
}

/// A decompressed raw table is usable when its offsets never decrease and
/// stay inside the data area (then every level slice is valid too).
fn table_is_sane(h: &Header, t: &[u8]) -> bool {
    let data_len = h.data_end.saturating_sub(h.data_base);
    let mut prev = 0u64;
    for c in t.as_chunks::<8>().0 {
        let v = u64::from_le_bytes(*c);
        if v < prev || v > data_len {
            return false;
        }
        prev = v;
    }
    t.len().is_multiple_of(8)
}

/// Ranges from a raw table slice of `n + 1` `u64 LE` offsets relative to
/// `data_base` (FORMAT.md §2.3).
fn raw_ranges(h: &Header, raw: &[u8], first: usize, n: usize) -> Result<Ranges> {
    let b = Bytes::new(raw);
    let mut v = Vec::with_capacity(n);
    let mut prev = b.le64(0, "block index")?;
    for i in 0..n {
        let next = b.le64(8 * (i as u64 + 1), "block index")?;
        let s = h.data_base.checked_add(prev);
        let e = h.data_base.checked_add(next);
        match (s, e) {
            (Some(s), Some(e)) if s <= e && e <= h.data_end => v.push((s, e)),
            _ => return Err(corrupt(format!("block {} has an invalid range", first + i))),
        }
        prev = next;
    }
    Ok(v.into())
}

/// Sequential walk of one level (FORMAT.md §2.5), starting at `pos`: each block
/// ends where its last stream ends, found by measuring that stream.
fn walk_level(
    h: &Header,
    src: &dyn Source,
    g: Grid,
    k: usize,
    mut pos: u64,
    max_alloc: u64,
) -> Result<Ranges> {
    let l = &h.levels[k];
    let ns = streams_per_block(h, k) as u64;
    check_ranges_alloc(g.blocks(), max_alloc)?;
    let mut v = Vec::with_capacity(g.blocks());
    for j in 0..g.ny {
        for i in 0..g.nx {
            let w = (l.width - i * h.block_w).min(h.block_w) as usize;
            let hh = (l.height - j * h.block_h).min(h.block_h) as usize;
            // pos <= data_end < 2^62 and the table offsets are u32: no
            // overflow in these sums.
            let last_off = if ns > 1 {
                let t = read_vec(src, pos + 4 * (ns - 2), 4, max_alloc, "block stream table")?;
                u64::from(Bytes::new(&t).be32(0, "block stream table")?)
            } else {
                0
            };
            let s_at = pos + 4 * (ns - 1) + last_off;
            if s_at >= h.data_end {
                return Err(Error::Truncated("block stream"));
            }
            // Read a small chunk and extend it (reading only the new bytes)
            // until the stream fits. The chunk doubles, so the stream is
            // read about once and measured O(log) times on geometrically
            // growing prefixes; the chunk itself never exceeds max_alloc.
            let avail = h.data_end - s_at;
            let cap = avail.min(max_alloc);
            let mut buf = read_vec(src, s_at, cap.min(512), max_alloc, "block stream")?;
            let len = loop {
                match stream_len(&buf, w * hh) {
                    Err(Error::Truncated(_)) if (buf.len() as u64) < avail => {
                        let have = buf.len() as u64;
                        if have >= cap {
                            return Err(Error::LimitExceeded(format!(
                                "block stream longer than {max_alloc} bytes"
                            )));
                        }
                        let more = (have * 2).min(cap) - have;
                        let extra = read_vec(src, s_at + have, more, max_alloc, "block stream")?;
                        buf.try_reserve_exact(extra.len())
                            .map_err(|_| Error::OutOfMemory)?;
                        buf.extend_from_slice(&extra);
                    }
                    r => break r? as u64,
                }
            };
            let end = s_at + len;
            if end > h.data_end {
                return Err(Error::Truncated("block stream"));
            }
            v.push((pos, end));
            pos = end;
        }
    }
    Ok(v.into())
}
