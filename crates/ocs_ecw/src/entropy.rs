//! Entropy decoding of one sub-band stream (FORMAT.md §4).
//!
//! The first byte is the stream type:
//! - `1`: raw `i16 LE` coefficients, two's complement, one per coefficient
//!   (FORMAT.md §4.4);
//! - `2`: Huffman code with an explicit pre-order tree, LSB-first bits;
//! - `5`: all coefficients zero;
//! - `6`: raw `u16 LE` symbols.
//!
//! Each symbol is either one coefficient or a run of zeros. Coefficients
//! fill the sub-band window of the block in row order.

use crate::error::{corrupt, unsupported, Error, Result};

/// Decoded meaning of a leaf or raw symbol.
#[derive(Clone, Copy, Debug)]
enum Sym {
    Val(i32),
    Run(u32),
}

/// Short leaf byte `c` in `0x40..=0x7F` (FORMAT.md §4.1).
fn short_leaf(c: u8) -> Result<Sym> {
    let m = u32::from(c & 0x0F);
    if c & 0x20 != 0 {
        if c & 0x10 != 0 {
            return Err(unsupported(format!(
                "short Huffman leaf 0x{c:02x}: run with bit 4 set (field width unknown, FORMAT.md §10)"
            )));
        }
        Ok(Sym::Run(m))
    } else if c & 0x10 != 0 {
        Ok(Sym::Val(-(m as i32)))
    } else {
        Ok(Sym::Val(m as i32))
    }
}

/// Long leaf / raw symbol `v` (FORMAT.md §4.1, §4.3).
fn long_leaf(v: u16) -> Result<Sym> {
    let m = u32::from(v & 0x3FFF);
    if v & 0x8000 != 0 {
        if v & 0x4000 != 0 {
            return Err(unsupported(format!(
                "long symbol 0x{v:04x}: run with bit 14 set (field width unknown, FORMAT.md §10)"
            )));
        }
        Ok(Sym::Run(m))
    } else if v & 0x4000 != 0 {
        Ok(Sym::Val(-(m as i32)))
    } else {
        Ok(Sym::Val(m as i32))
    }
}

/// Destination of the decoded coefficients: a zero-filled buffer, or
/// nothing when only the stream length is wanted (sequential walk).
pub(crate) struct Sink<'a> {
    buf: Option<&'a mut [i32]>,
    n: usize,
}

impl Sink<'_> {
    #[inline]
    fn len(&self) -> usize {
        self.n
    }
    /// Writes a symbol at position `k`; returns the new position.
    #[inline]
    fn apply(&mut self, k: usize, s: Sym) -> Result<usize> {
        match s {
            Sym::Val(v) => {
                // Callers loop while k < n, so k is in range.
                if let Some(b) = self.buf.as_deref_mut() {
                    b[k] = v;
                }
                Ok(k + 1)
            }
            Sym::Run(r) => {
                let e = k + r as usize;
                if e > self.n {
                    return Err(corrupt("run of zeros past the end of the sub-band"));
                }
                Ok(e)
            }
        }
    }
}

/// Decodes one stream into `out` (zero-filled, one entry per coefficient).
/// Returns the number of bytes the stream occupies (FORMAT.md §2.5).
pub(crate) fn decode_stream(s: &[u8], out: &mut [i32]) -> Result<usize> {
    let n = out.len();
    decode_into(s, &mut Sink { buf: Some(out), n })
}

/// Length in bytes of a stream of `n` coefficients, without storing them.
/// The work is bounded by the stream length, not by `n`.
pub(crate) fn stream_len(s: &[u8], n: usize) -> Result<usize> {
    decode_into(s, &mut Sink { buf: None, n })
}

fn decode_into(s: &[u8], out: &mut Sink<'_>) -> Result<usize> {
    let ty = *s.first().ok_or(Error::Truncated("empty stream"))?;
    match ty {
        1 => {
            let n = out.len();
            let end = n.checked_mul(2).and_then(|v| v.checked_add(1));
            let b = end
                .and_then(|e| s.get(1..e))
                .ok_or(Error::Truncated("raw i16 stream"))?;
            if let Some(o) = out.buf.as_deref_mut() {
                for (o, c) in o.iter_mut().zip(b.as_chunks::<2>().0) {
                    *o = i32::from(i16::from_le_bytes(*c));
                }
            }
            Ok(1 + 2 * n)
        }
        2 => decode_huffman(s, out),
        3 => {
            // Compressed type-1 payload (FORMAT.md §9); see `type3::decompress_type3`.
            let n = out.len();
            let want = n.checked_mul(2).ok_or(Error::OutOfMemory)?;
            let (raw, used) =
                crate::type3::decompress_type3(&s[1..], want).map_err(|e| match e {
                    Error::Unsupported(m) => unsupported(format!("stream type 3: {m}")),
                    e => e,
                })?;
            let b = raw
                .get(..want)
                .ok_or_else(|| corrupt("type-3 output too short"))?;
            if let Some(o) = out.buf.as_deref_mut() {
                for (o, c) in o.iter_mut().zip(b.as_chunks::<2>().0) {
                    *o = i32::from(i16::from_le_bytes(*c));
                }
            }
            Ok(1 + used)
        }
        5 => Ok(1),
        6 => {
            let mut k = 0;
            let mut p = 1usize;
            while k < out.len() {
                let b = s.get(p..p + 2).ok_or(Error::Truncated("raw stream"))?;
                p += 2;
                k = out.apply(k, long_leaf(u16::from_le_bytes([b[0], b[1]]))?)?;
            }
            Ok(p)
        }
        t => Err(unsupported(format!("stream type {t}"))),
    }
}

#[derive(Clone, Copy)]
enum Node {
    Internal([u32; 2]),
    Leaf(Sym),
}

const NONE: u32 = u32::MAX;

/// Parses the pre-order tree starting at `p`. Returns nodes (root = 0) and
/// the offset after the tree.
fn parse_tree(s: &[u8], mut p: usize, nnodes: usize) -> Result<(Vec<Node>, usize)> {
    let mut nodes: Vec<Node> = Vec::with_capacity(nnodes);
    // Pending child slots: (parent, side).
    let mut pending: Vec<(u32, usize)> = Vec::new();
    let mut slot: Option<(u32, usize)> = None;
    loop {
        if nodes.len() >= nnodes {
            return Err(corrupt("Huffman tree has more nodes than declared"));
        }
        let c = *s.get(p).ok_or(Error::Truncated("Huffman tree"))?;
        let node = match c {
            0x00 => {
                p += 1;
                Node::Internal([NONE, NONE])
            }
            0x80 => {
                let b = s
                    .get(p + 1..p + 3)
                    .ok_or(Error::Truncated("Huffman tree"))?;
                p += 3;
                Node::Leaf(long_leaf(u16::from_le_bytes([b[0], b[1]]))?)
            }
            0x40..=0x7F => {
                p += 1;
                Node::Leaf(short_leaf(c)?)
            }
            _ => return Err(unsupported(format!("Huffman tree node byte 0x{c:02x}"))),
        };
        let idx = nodes.len() as u32;
        let internal = matches!(node, Node::Internal(_));
        nodes.push(node);
        if let Some((par, side)) = slot {
            if let Some(Node::Internal(ch)) = nodes.get_mut(par as usize) {
                ch[side] = idx;
            }
        }
        if internal {
            pending.push((idx, 1));
            pending.push((idx, 0));
        }
        match pending.pop() {
            Some(x) => slot = Some(x),
            None => break,
        }
    }
    if nodes.len() != nnodes {
        return Err(corrupt(format!(
            "Huffman tree has {} nodes, header says {nnodes}",
            nodes.len()
        )));
    }
    Ok((nodes, p))
}

/// LSB-first bit reader.
struct Bits<'a> {
    s: &'a [u8],
    pos: usize,
    buf: u64,
    avail: u32,
    consumed: u64,
}

impl<'a> Bits<'a> {
    #[inline]
    fn refill(&mut self) {
        while self.avail <= 56 {
            match self.s.get(self.pos) {
                Some(&b) => {
                    self.buf |= u64::from(b) << self.avail;
                    self.pos += 1;
                    self.avail += 8;
                }
                None => break,
            }
        }
    }
    #[inline]
    fn consume(&mut self, n: u32) -> Result<()> {
        if n > self.avail {
            return Err(Error::Truncated("Huffman bit stream"));
        }
        self.buf >>= n;
        self.avail -= n;
        self.consumed += u64::from(n);
        Ok(())
    }
    #[inline]
    fn bit(&mut self) -> Result<usize> {
        if self.avail == 0 {
            self.refill();
        }
        let b = (self.buf & 1) as usize;
        self.consume(1)?;
        Ok(b)
    }
}

const MAX_TABLE_BITS: u32 = 10;
const ENTRY_CONTINUE: u32 = 0x10;

fn decode_huffman(s: &[u8], out: &mut Sink<'_>) -> Result<usize> {
    let hdr = s.get(1..3).ok_or(Error::Truncated("Huffman header"))?;
    let nnodes = usize::from(u16::from_le_bytes([hdr[0], hdr[1]]));
    if nnodes == 0 {
        return Err(corrupt("Huffman tree with 0 nodes"));
    }
    let (nodes, p) = parse_tree(s, 3, nnodes)?;

    // Degenerate tree: a single leaf, code length 0.
    if let Node::Leaf(sym) = nodes[0] {
        match sym {
            Sym::Run(0) => {
                if out.len() > 0 {
                    return Err(corrupt("single-leaf tree with a run of 0"));
                }
            }
            Sym::Run(r) => {
                // The stream is n / r runs; it must land exactly on n.
                if !out.len().is_multiple_of(r as usize) {
                    return Err(corrupt("run of zeros past the end of the sub-band"));
                }
            }
            Sym::Val(v) => {
                if let Some(b) = out.buf.as_deref_mut() {
                    b.fill(v);
                }
            }
        }
        return Ok(p + 1);
    }

    // Lookup table over the first `tb` bits of each code.
    let mut max_depth = 0u32;
    {
        let mut st = vec![(0u32, 0u32)];
        while let Some((n, d)) = st.pop() {
            match nodes[n as usize] {
                Node::Internal(ch) => {
                    if d >= MAX_TABLE_BITS {
                        max_depth = max_depth.max(d + 1);
                        continue;
                    }
                    for c in ch {
                        if c == NONE {
                            return Err(corrupt("incomplete Huffman tree"));
                        }
                        st.push((c, d + 1));
                    }
                }
                Node::Leaf(_) => max_depth = max_depth.max(d),
            }
        }
    }
    let tb = max_depth.min(MAX_TABLE_BITS);
    let mask = (1u64 << tb) - 1;
    // Entry: node << 5 | flags/len. Leaf: len (<= tb). Continue: 0x10 | tb.
    let mut table = vec![0u32; 1usize << tb];
    {
        let mut st = vec![(0u32, 0u32, 0u32)]; // node, code, depth
        while let Some((n, code, d)) = st.pop() {
            match nodes[n as usize] {
                Node::Internal(ch) if d < tb => {
                    st.push((ch[0], code, d + 1));
                    st.push((ch[1], code | (1 << d), d + 1));
                }
                Node::Internal(_) => {
                    table[code as usize] = (n << 5) | ENTRY_CONTINUE | tb;
                }
                Node::Leaf(_) => {
                    let step = 1usize << d;
                    let mut i = code as usize;
                    while i < table.len() {
                        table[i] = (n << 5) | d;
                        i += step;
                    }
                }
            }
        }
    }

    let mut br = Bits {
        s,
        pos: p,
        buf: 0,
        avail: 0,
        consumed: 0,
    };
    let mut k = 0usize;
    let n = out.len();
    while k < n {
        if br.avail < tb {
            br.refill();
        }
        let e = table[(br.buf & mask) as usize];
        br.consume(e & 0x0F)?;
        let mut node = (e >> 5) as usize;
        if e & ENTRY_CONTINUE != 0 {
            while let Node::Internal(ch) = nodes[node] {
                let c = ch[br.bit()?];
                if c == NONE {
                    return Err(corrupt("incomplete Huffman tree"));
                }
                node = c as usize;
            }
        }
        match nodes[node] {
            Node::Leaf(sym) => k = out.apply(k, sym)?,
            Node::Internal(_) => return Err(corrupt("Huffman decode ended on internal node")),
        }
    }
    // Length: tree end + (bits used >> 3) + 1 (FORMAT.md §4.1).
    let used = usize::try_from(br.consumed >> 3).map_err(|_| corrupt("stream too long"))?;
    Ok(p + used + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_stream_example_from_spec() {
        // FORMAT.md §4.3: spif, level 1, block 2, S1 (2x64).
        let s = [
            0x06, 0x02, 0x40, 0x02, 0x40, 0x01, 0x00, 0x01, 0x00, 0x31, 0x80, 0x01, 0x00, 0x36,
            0x80, 0x01, 0x40, 0x13, 0x80,
        ];
        let mut out = vec![0; 128];
        let n = decode_stream(&s, &mut out).unwrap();
        assert_eq!(n, s.len());
        assert_eq!(&out[..4], &[-2, -2, 1, 1]);
        assert_eq!(out[53], 1);
        assert_eq!(out[108], -1);
        assert_eq!(out.iter().filter(|&&v| v != 0).count(), 6);
    }

    #[test]
    fn tiny_huffman() {
        // Tree: internal, leaf +1 (0x41), leaf run 2 (0x62). nnodes = 3.
        // Codes: '0' -> +1, '1' -> run 2. Sequence: 0,1,0 -> 1,0,0,1
        let s = [0x02, 3, 0, 0x00, 0x41, 0x62, 0b0000_0010];
        let mut out = vec![0; 4];
        let n = decode_stream(&s, &mut out).unwrap();
        assert_eq!(out, vec![1, 0, 0, 1]);
        assert_eq!(n, 7);
    }
}
