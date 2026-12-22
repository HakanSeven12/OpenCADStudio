//! Header parsing for ECW version 2 (flat header) and version 3 (boxes).
//!
//! Every field comes from `FORMAT.md` (sections 2 and 3).

use crate::error::{corrupt, unsupported, Error, Result};
use crate::source::{read_vec, Source};

/// One level record: the size of the sub-bands of that level and the
/// quantisation step per band. Level 0 is the coarsest (FORMAT.md §2.2).
#[derive(Debug, Clone)]
pub(crate) struct LevelRec {
    pub width: u32,
    pub height: u32,
    pub q: Vec<u32>,
}

/// Where the block table lives.
#[derive(Debug, Clone)]
pub(crate) enum IndexKind {
    /// v2, `index_type = 1`: `u64 LE` offsets relative to `data_base` (FORMAT.md §2.3).
    V2Raw { table_at: u64, entries: u64 },
    /// v2 with any other index type (3 is the known one): the table is
    /// compressed (type 3, see `type3`), or else the blocks are located by a
    /// sequential walk (FORMAT.md §2.5).
    V2Walk {
        index_type: u8,
        content_at: u64,
        content_len: u64,
    },
    /// v3: `(u64 LE absolute offset, u32 LE length)` per block (FORMAT.md §3.3).
    V3 { table_at: u64 },
}

/// Linear unit of the georeferencing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Units {
    /// Metres (v2 byte 24 = 1; only value observed, see FORMAT.md §2.1).
    Meters,
    /// Another code, not identified yet.
    Other(u8),
}

/// Parsed header, common to v2 and v3.
#[derive(Debug, Clone)]
pub(crate) struct Header {
    pub version: u8,
    pub color_code: u8,
    pub width: u32,
    pub height: u32,
    pub nbands: u16,
    pub block_w: u32,
    pub block_h: u32,
    pub rate_target: u16,
    pub levels: Vec<LevelRec>,
    pub data_base: u64,
    pub data_end: u64,
    pub index: IndexKind,
    pub geotransform: Option<[f64; 6]>,
    pub datum: String,
    pub projection: String,
    pub units: Option<Units>,
    pub alpha_band: Option<u16>,
    pub epsg: Option<u32>,
    pub metadata_xml: Option<String>,
}

/// Bounds-checked big/little-endian readers over a window of the file:
/// `data` holds the bytes at absolute offsets `base..base + data.len()`.
pub(crate) struct Bytes<'a> {
    base: u64,
    data: &'a [u8],
}

impl<'a> Bytes<'a> {
    /// Window starting at offset 0.
    pub fn new(data: &'a [u8]) -> Self {
        Bytes { base: 0, data }
    }
    /// Window starting at absolute offset `base`.
    pub fn at(base: u64, data: &'a [u8]) -> Self {
        Bytes { base, data }
    }
    fn get(&self, at: u64, n: usize, what: &'static str) -> Result<&'a [u8]> {
        let at = at.checked_sub(self.base).ok_or(Error::Truncated(what))?;
        let at = usize::try_from(at).map_err(|_| Error::Truncated(what))?;
        let end = at.checked_add(n).ok_or(Error::Truncated(what))?;
        self.data.get(at..end).ok_or(Error::Truncated(what))
    }
    pub fn u8(&self, at: u64, what: &'static str) -> Result<u8> {
        Ok(self.get(at, 1, what)?[0])
    }
    pub fn be16(&self, at: u64, what: &'static str) -> Result<u16> {
        let b = self.get(at, 2, what)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    pub fn le16(&self, at: u64, what: &'static str) -> Result<u16> {
        let b = self.get(at, 2, what)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn be32(&self, at: u64, what: &'static str) -> Result<u32> {
        let b = self.get(at, 4, what)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn le32(&self, at: u64, what: &'static str) -> Result<u32> {
        let b = self.get(at, 4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn be64(&self, at: u64, what: &'static str) -> Result<u64> {
        let b = self.get(at, 8, what)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_be_bytes(a))
    }
    pub fn le64(&self, at: u64, what: &'static str) -> Result<u64> {
        let b = self.get(at, 8, what)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_le_bytes(a))
    }
    pub fn lef64(&self, at: u64, what: &'static str) -> Result<f64> {
        Ok(f64::from_bits(self.le64(at, what)?))
    }
    pub fn slice(&self, at: u64, n: u64, what: &'static str) -> Result<&'a [u8]> {
        let n = usize::try_from(n).map_err(|_| Error::Truncated(what))?;
        self.get(at, n, what)
    }
}

/// NUL-terminated string from a fixed-size field (rest of the field is junk).
fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    // Latin-1 decoding: every byte maps to the code point of the same value.
    b[..end].iter().map(|&c| char::from(c)).collect()
}

/// Largest header structure read in one piece (boxes, level records).
const MAX_HEADER_BYTES: u64 = 64 << 20;
/// Largest source length accepted: no real file comes near 2^62 bytes.
const MAX_SOURCE_LEN: u64 = 1 << 62;

/// Detects the version and parses the header, reading only the header
/// structures from `src` (never block data).
pub(crate) fn parse(src: &dyn Source, max_alloc: u64) -> Result<Header> {
    let len = src.len();
    // No real file comes near 2^62 bytes; refusing larger reported lengths
    // keeps every `offset + size` sum of the parser far from overflow.
    if len > MAX_SOURCE_LEN {
        return Err(Error::InvalidArgument(format!(
            "source reports an implausible length of {len} bytes"
        )));
    }
    let mut sig = [0u8; 8];
    let n = len.min(8) as usize;
    src.read_at(0, &mut sig[..n])?;
    let max = max_alloc.min(MAX_HEADER_BYTES);
    if n >= 2 && sig[0] == 0x65 {
        if sig[1] != 2 {
            return Err(unsupported(format!(
                "flat ECW header with version byte {} (only 2 is known)",
                sig[1]
            )));
        }
        // Fixed part, then the level records and the index length/type.
        let fixed = read_vec(src, 0, len.min(89), max, "v2 header")?;
        let b = Bytes::new(&fixed);
        let nlevels = u64::from(b.u8(4, "v2 header")?);
        let nbands = u64::from(b.be16(14, "v2 header")?);
        let hlen = (89 + nlevels * (9 + 4 * nbands) + 5).min(len);
        let data = read_vec(src, 0, hlen, max, "v2 header")?;
        return parse_v2(&data, len);
    }
    if n >= 8 && &sig[4..8] == b"ecw " {
        return parse_v3(src, max);
    }
    Err(Error::NotEcw)
}

/// Largest accepted block, in coefficients (`block_w * block_h`).
pub(crate) const MAX_BLOCK_COEFFS: u64 = 1 << 20;

// GeoKey identifiers and the "user-defined" value, from the public GeoTIFF
// specification (not from any ECW source).
const GEOKEY_GEOGRAPHIC_TYPE: u16 = 2048;
const GEOKEY_PROJECTED_CS_TYPE: u16 = 3072;
const GEOKEY_USER_DEFINED: u16 = 32767;

fn check_levels(h: &Header) -> Result<()> {
    if h.levels.is_empty() {
        return Err(corrupt("no level records"));
    }
    if h.width == 0 || h.height == 0 {
        return Err(corrupt("zero image size"));
    }
    if h.nbands == 0 {
        return Err(corrupt("zero bands"));
    }
    if h.block_w == 0 || h.block_h == 0 {
        return Err(corrupt("zero block size"));
    }
    // Real files use 64x64 or 256x256 blocks. A huge block lets a few bytes
    // (one type-5 stream) stand for an enormous number of coefficients.
    if u64::from(h.block_w) * u64::from(h.block_h) > MAX_BLOCK_COEFFS {
        return Err(unsupported(format!(
            "block size {}x{} (more than {MAX_BLOCK_COEFFS} coefficients)",
            h.block_w, h.block_h
        )));
    }
    if let Some(a) = h.alpha_band {
        if a >= h.nbands {
            return Err(corrupt(format!(
                "alpha channel {a} but only {} bands",
                h.nbands
            )));
        }
    }
    // x_k = ceil(x_{k+1} / 2), with the image size after the last level (FORMAT.md §2.2).
    let n = h.levels.len();
    for k in 0..n {
        let (nw, nh) = if k + 1 < n {
            (h.levels[k + 1].width, h.levels[k + 1].height)
        } else {
            (h.width, h.height)
        };
        let l = &h.levels[k];
        if l.width != nw.div_ceil(2) || l.height != nh.div_ceil(2) {
            return Err(unsupported(format!(
                "level {k} is {}x{}, expected half of {nw}x{nh} (rounded up)",
                l.width, l.height
            )));
        }
    }
    Ok(())
}

fn geotransform_from(origin_x: f64, cell_x: f64, origin_y: f64, cell_y: f64) -> Option<[f64; 6]> {
    let gt = [origin_x, cell_x, 0.0, origin_y, 0.0, -cell_y.abs()];
    // The oracle reports no geotransform for the trivial one (stefan, v3).
    if gt == [0.0, 1.0, 0.0, 0.0, 0.0, -1.0] {
        None
    } else {
        Some(gt)
    }
}

/// `data` holds the header up to the index type byte; `file_len` is the
/// length of the whole file.
fn parse_v2(data: &[u8], file_len: u64) -> Result<Header> {
    let b = Bytes::new(data);
    let color_code = b.u8(3, "v2 header")?;
    let nlevels = b.u8(4, "v2 header")?;
    let width = b.be32(6, "v2 header")?;
    let height = b.be32(10, "v2 header")?;
    let nbands = b.be16(14, "v2 header")?;
    let cell_type = b.be16(16, "v2 header")?;
    let block_w = u32::from(b.be16(18, "v2 header")?);
    let block_h = u32::from(b.be16(20, "v2 header")?);
    let rate_target = b.be16(22, "v2 header")?;
    let unit_code = b.u8(24, "v2 header")?;
    let cell_x = b.lef64(25, "v2 header")?;
    let cell_y = b.lef64(33, "v2 header")?;
    let origin_x = b.lef64(41, "v2 header")?;
    let origin_y = b.lef64(49, "v2 header")?;
    let datum = cstr(b.slice(57, 16, "v2 header")?);
    let projection = cstr(b.slice(73, 16, "v2 header")?);
    if cell_type != 1 {
        return Err(unsupported(format!(
            "v2 cell type code {cell_type} (only 1 = 8-bit is known)"
        )));
    }
    let nb = u64::from(nbands);
    let rec_len = 9 + 4 * nb;
    let mut levels = Vec::new();
    let mut o: u64 = 89;
    for k in 0..u64::from(nlevels) {
        let idx = b.u8(o, "v2 level record")?;
        if u64::from(idx) != k {
            return Err(corrupt(format!("level record {k} has index {idx}")));
        }
        let w = b.be32(o + 1, "v2 level record")?;
        let hh = b.be32(o + 5, "v2 level record")?;
        let mut q = Vec::with_capacity(usize::from(nbands));
        for i in 0..nb {
            q.push(b.be32(o + 9 + 4 * i, "v2 level record")?);
        }
        levels.push(LevelRec {
            width: w,
            height: hh,
            q,
        });
        o += rec_len;
    }
    let index_len = u64::from(b.be32(o, "v2 index length")?);
    let index_at = o + 4;
    let index_type = b.u8(index_at, "v2 index type")?;
    if index_len == 0 {
        return Err(corrupt("v2 index length 0"));
    }
    let data_base = index_at + index_len;
    let data_end = file_len;
    if data_base > data_end {
        return Err(Error::Truncated("v2 block index"));
    }
    let index = if index_type == 1 {
        if (index_len - 1) % 8 != 0 {
            return Err(corrupt("v2 raw index length is not a multiple of 8"));
        }
        IndexKind::V2Raw {
            table_at: index_at + 1,
            entries: (index_len - 1) / 8,
        }
    } else {
        IndexKind::V2Walk {
            index_type,
            content_at: index_at + 1,
            content_len: index_len - 1,
        }
    };
    let h = Header {
        version: 2,
        color_code,
        width,
        height,
        nbands,
        block_w,
        block_h,
        rate_target,
        levels,
        data_base,
        data_end,
        index,
        geotransform: geotransform_from(origin_x, cell_x, origin_y, cell_y),
        datum,
        projection,
        units: Some(if unit_code == 1 {
            Units::Meters
        } else {
            Units::Other(unit_code)
        }),
        alpha_band: None,
        epsg: None,
        metadata_xml: None,
    };
    check_levels(&h)?;
    Ok(h)
}

/// A box of the v3 container: type, payload start and end.
struct BoxRef {
    kind: [u8; 4],
    start: u64,
    end: u64,
}

fn boxes(b: &Bytes<'_>, mut o: u64, end: u64) -> Result<Vec<BoxRef>> {
    let mut v = Vec::new();
    // `o <= end` always holds (each box ends at or before `end`), and the
    // subtraction cannot overflow even for a huge reported length.
    while end.saturating_sub(o) >= 8 {
        let n = u64::from(b.be32(o, "v3 box header")?);
        let t = b.slice(o + 4, 4, "v3 box header")?;
        let kind = [t[0], t[1], t[2], t[3]];
        let (hl, n) = match n {
            0 => (8, end - o),
            1 => (16, b.be64(o + 8, "v3 box header")?),
            n => (8, n),
        };
        if n < hl || o.checked_add(n).is_none_or(|e| e > end) {
            return Err(corrupt(format!(
                "v3 box {:?} at {o} has invalid size {n}",
                String::from_utf8_lossy(&kind)
            )));
        }
        v.push(BoxRef {
            kind,
            start: o + hl,
            end: o + n,
        });
        o += n;
    }
    Ok(v)
}

/// Top-level boxes, reading only their headers.
fn top_boxes(src: &dyn Source) -> Result<Vec<BoxRef>> {
    let end = src.len();
    let mut v = Vec::new();
    let mut o = 0u64;
    // `o <= end` always holds (each box ends at or before `end`), and the
    // subtraction cannot overflow even for a huge reported length.
    while end.saturating_sub(o) >= 8 {
        if v.len() >= 4096 {
            return Err(corrupt("more than 4096 top-level boxes"));
        }
        let mut hdr = [0u8; 16];
        let n = (end - o).min(16) as usize;
        src.read_at(o, &mut hdr[..n])?;
        let b = Bytes::at(o, &hdr[..n]);
        let sz = u64::from(b.be32(o, "v3 box header")?);
        let (hl, sz) = match sz {
            0 => (8, end - o),
            1 => (16, b.be64(o + 8, "v3 box header")?),
            s => (8, s),
        };
        if sz < hl || o.checked_add(sz).is_none_or(|e| e > end) {
            return Err(corrupt(format!("v3 box at {o} has invalid size {sz}")));
        }
        let kind = [hdr[4], hdr[5], hdr[6], hdr[7]];
        v.push(BoxRef {
            kind,
            start: o + hl,
            end: o + sz,
        });
        o += sz;
    }
    Ok(v)
}

fn parse_v3(src: &dyn Source, max: u64) -> Result<Header> {
    let top = top_boxes(src)?;
    let find = |list: &[BoxRef], k: &[u8; 4]| list.iter().position(|x| &x.kind == k);
    let payload =
        |r: &BoxRef, what: &'static str| read_vec(src, r.start, r.end - r.start, max, what);
    let ecwh = find(&top, b"ecwh").ok_or_else(|| corrupt("v3 without 'ecwh' box"))?;
    let ecwh_data = payload(&top[ecwh], "ecwh")?;
    let b = Bytes::at(top[ecwh].start, &ecwh_data);
    let sub = boxes(&b, top[ecwh].start, top[ecwh].end)?;
    let ihdr = &sub[find(&sub, b"ihdr").ok_or_else(|| corrupt("v3 without 'ihdr' box"))?];
    let p = ihdr.start;
    if ihdr.end - ihdr.start < 22 {
        return Err(Error::Truncated("v3 ihdr"));
    }
    let nlevels = b.u8(p + 1, "ihdr")?;
    let color_code = b.u8(p + 2, "ihdr")?;
    let height = b.be32(p + 3, "ihdr")?;
    let width = b.be32(p + 7, "ihdr")?;
    let nbands = b.be16(p + 11, "ihdr")?;
    let cell_type = b.u8(p + 13, "ihdr")?;
    let block_w = u32::from(b.be16(p + 15, "ihdr")?);
    let block_h = u32::from(b.be16(p + 17, "ihdr")?);
    let rate_target = b.be16(p + 20, "ihdr")?;
    if cell_type != 1 {
        return Err(unsupported(format!(
            "v3 cell type code {cell_type} (only 1 = 8-bit is known)"
        )));
    }
    if let Some(i) = find(&sub, b"bpcc") {
        let bp = b.slice(sub[i].start, sub[i].end - sub[i].start, "bpcc")?;
        if bp.iter().any(|&x| x != 7) {
            return Err(unsupported("bits per component other than 8 (bpcc)"));
        }
    }
    // cdef: u16 n, then (channel, type, association) as u16 BE; type 1 = opacity.
    let mut alpha_band = None;
    if let Some(i) = find(&sub, b"cdef") {
        let c = &sub[i];
        let n = u64::from(b.be16(c.start, "cdef")?);
        for k in 0..n {
            let at = c.start + 2 + 6 * k;
            if at + 6 > c.end {
                return Err(Error::Truncated("cdef"));
            }
            let ch = b.be16(at, "cdef")?;
            let ty = b.be16(at + 2, "cdef")?;
            if ty == 1 {
                alpha_band = Some(ch);
            }
        }
    }
    // gtif: u32 BE length, u8 (0), then records (u16 BE tag, u32 BE length, data).
    let mut gt = None;
    let mut datum = String::from("RAW");
    let mut projection = String::from("RAW");
    let mut epsg = None;
    if let Some(i) = find(&top, b"gtif") {
        let gd = payload(&top[i], "gtif")?;
        let g = parse_gtif(&Bytes::at(top[i].start, &gd), top[i].start, top[i].end)?;
        if let (Some(tp), Some(sc)) = (g.tiepoint, g.scale) {
            gt = geotransform_from(tp[3] - tp[0] * sc[0], sc[0], tp[4] + tp[1] * sc[1], sc[1]);
        }
        if let Some((p, d)) = g.citation_names {
            projection = p;
            datum = d;
        }
        epsg = g.epsg;
    }
    let metadata_xml = match find(&top, b"meta") {
        Some(i) => {
            let m = &top[i];
            let md = payload(m, "meta")?;
            let b = Bytes::at(m.start, &md);
            let n = u64::from(b.be32(m.start, "meta")?);
            if m.start + 4 + n > m.end {
                return Err(Error::Truncated("meta"));
            }
            let s = b.slice(m.start + 4, n, "meta")?;
            Some(
                String::from_utf8_lossy(s)
                    .trim_end_matches('\0')
                    .to_string(),
            )
        }
        None => None,
    };
    let ecwc = &top[find(&top, b"ecwc").ok_or_else(|| corrupt("v3 without 'ecwc' box"))?];
    let nb = u64::from(nbands);
    let rec_len = u64::from(nlevels) * (12 + 4 * nb) + 2;
    let cd = read_vec(
        src,
        ecwc.start,
        rec_len.min(ecwc.end - ecwc.start),
        max,
        "ecwc",
    )?;
    let b = Bytes::at(ecwc.start, &cd);
    let mut q = ecwc.start;
    let mut levels = Vec::new();
    for k in 0..u64::from(nlevels) {
        let idx = b.le32(q, "ecwc level record")?;
        if u64::from(idx) != k {
            return Err(corrupt(format!("level record {k} has index {idx}")));
        }
        let w = b.le32(q + 4, "ecwc level record")?;
        let hh = b.le32(q + 8, "ecwc level record")?;
        let mut qs = Vec::with_capacity(usize::from(nbands));
        for i in 0..nb {
            qs.push(b.le32(q + 12 + 4 * i, "ecwc level record")?);
        }
        levels.push(LevelRec {
            width: w,
            height: hh,
            q: qs,
        });
        q += 12 + 4 * nb;
    }
    // u16 LE of unknown meaning (316 in stefan), FORMAT.md §3.3 item 2.
    let _ = b.le16(q, "ecwc")?;
    q += 2;
    let h = Header {
        version: 3,
        color_code,
        width,
        height,
        nbands,
        block_w,
        block_h,
        rate_target,
        levels,
        data_base: q,
        data_end: ecwc.end,
        index: IndexKind::V3 { table_at: q },
        geotransform: gt,
        datum,
        projection,
        units: None,
        alpha_band,
        epsg,
        metadata_xml,
    };
    check_levels(&h)?;
    Ok(h)
}

#[derive(Default)]
struct Gtif {
    tiepoint: Option<[f64; 6]>,
    scale: Option<[f64; 3]>,
    citation_names: Option<(String, String)>,
    epsg: Option<u32>,
}

fn parse_gtif(b: &Bytes<'_>, start: u64, end: u64) -> Result<Gtif> {
    let mut g = Gtif::default();
    let mut o = start + 5;
    let f64s = |at: u64, n: usize| -> Result<Vec<f64>> {
        (0..n as u64).map(|i| b.lef64(at + 8 * i, "gtif")).collect()
    };
    while o + 6 <= end {
        let tag = b.be16(o, "gtif")?;
        let len = u64::from(b.be32(o + 2, "gtif")?);
        let d = o + 6;
        if d + len > end {
            return Err(Error::Truncated("gtif record"));
        }
        match tag {
            33922 if len >= 48 => {
                let v = f64s(d, 6)?;
                g.tiepoint = Some([v[0], v[1], v[2], v[3], v[4], v[5]]);
            }
            33550 if len >= 24 => {
                let v = f64s(d, 3)?;
                g.scale = Some([v[0], v[1], v[2]]);
            }
            34737 => {
                let s: String = b
                    .slice(d, len, "gtif")?
                    .iter()
                    .map(|&c| char::from(c))
                    .collect();
                // "ERDAS Ermapper projection (PROJ, DATUM)|" — order assumed.
                if let (Some(a), Some(z)) = (s.find('('), s.rfind(')')) {
                    if a < z {
                        let inner = &s[a + 1..z];
                        if let Some((p, dd)) = inner.split_once(',') {
                            g.citation_names = Some((p.trim().to_string(), dd.trim().to_string()));
                        }
                    }
                }
            }
            34735 => {
                // GeoKey directory, u16 LE: header (4) then entries (4 each).
                let n = len / 2;
                let k = |i: u64| b.le16(d + 2 * i, "gtif keys");
                if n >= 4 {
                    let nkeys = u64::from(k(3)?);
                    for e in 0..nkeys {
                        let base = 4 + 4 * e;
                        if base + 3 >= n {
                            break;
                        }
                        let id = k(base)?;
                        let loc = k(base + 1)?;
                        let val = k(base + 3)?;
                        if loc == 0
                            && (id == GEOKEY_PROJECTED_CS_TYPE
                                || (id == GEOKEY_GEOGRAPHIC_TYPE && g.epsg.is_none()))
                            && val != GEOKEY_USER_DEFINED
                        {
                            g.epsg = Some(u32::from(val));
                        }
                    }
                }
            }
            _ => {}
        }
        o = d + len;
    }
    Ok(g)
}
