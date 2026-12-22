//! Test-only type-3 encoder (FORMAT.md §9).
//!
//! It drives the same [`Model`] as the decoder and produces the payload
//! layout of F2.2, so tests can build type-3 streams and indexes and check
//! that re-encoding a known table reproduces a file byte for byte.

use crate::type3::{Model, END, OVERHEAD, SHIFT_LIMIT, TOTAL_BITS};

/// Mask of the 31-bit coder window.
const WINDOW: u64 = (1 << 31) - 1;

/// Range encoder with a one-byte hold and a run of pending `0xFF` bytes,
/// so a late carry can still be propagated into bytes already decided.
struct Writer {
    out: Vec<u8>,
    /// Bottom of the interval: 31 bits plus a transient carry bit.
    base: u64,
    /// Width of the interval.
    range: u64,
    /// Byte held back in case a carry reaches it.
    held: u8,
    /// Number of `0xFF` bytes waiting behind the held byte.
    pending: usize,
    /// Bytes taken out of the window so far.
    taken: usize,
}

impl Writer {
    fn new() -> Writer {
        Writer {
            out: Vec::new(),
            base: 0,
            range: 1 << 31,
            held: 0,
            pending: 0,
            taken: 0,
        }
    }

    /// Settles the held byte and the pending run once the next byte `t`
    /// (possibly with a carry in bit 8) is known. With a carry the held byte
    /// goes up by one and the pending `0xFF` bytes become `0x00`.
    fn settle(&mut self, t: u64) {
        let carry = t > 0xFF;
        let (head, fill) = if carry {
            (self.held.wrapping_add(1), 0x00)
        } else {
            (self.held, 0xFF)
        };
        self.out.push(head);
        self.out.extend(std::iter::repeat_n(fill, self.pending));
        self.pending = 0;
    }

    /// Takes the top byte of the window (bits 30..23, plus the carry).
    fn take_byte(&mut self) {
        let t = self.base >> 23;
        if t == 0xFF {
            // Undecided: a later carry may still turn it into 0x00.
            self.pending += 1;
        } else {
            self.settle(t);
            self.held = (t & 0xFF) as u8;
        }
        self.base = (self.base << 8) & WINDOW;
        self.range <<= 8;
        self.taken += 1;
    }

    fn renormalise(&mut self) {
        while self.range <= SHIFT_LIMIT {
            self.take_byte();
        }
    }

    /// Narrows the interval to letter `s`.
    fn code(&mut self, model: &Model, s: usize) {
        self.renormalise();
        let unit = self.range >> TOTAL_BITS;
        let low = unit * u64::from(model.low(s));
        self.base += low;
        self.range = if s == END {
            // The last letter also gets the rounding slack.
            self.range - low
        } else {
            unit * u64::from(model.width(s))
        };
    }

    /// Writes the closing byte and the trailing length.
    fn close(mut self) -> Vec<u8> {
        self.renormalise();
        let total = self.taken + OVERHEAD;
        let mut t = self.base >> 23;
        if (self.base & (SHIFT_LIMIT - 1)) >= (total / 2) as u64 {
            t += 1;
        }
        // Like a taken byte, but nothing is held back afterwards.
        self.settle(t);
        self.out.push((t & 0xFF) as u8);
        let n = total as u32;
        self.out.extend(&n.to_be_bytes()[1..]);
        debug_assert_eq!(self.out.len(), total);
        self.out
    }
}

/// Encode `data` as a type-3 payload (without the `0x03` type byte).
pub(crate) fn encode(data: &[u8], max_period: u32) -> Vec<u8> {
    let mut model = Model::new(max_period);
    let mut w = Writer::new();
    for &b in data {
        let s = usize::from(b);
        w.code(&model, s);
        model.update(s);
    }
    w.code(&model, END);
    w.close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_frame() {
        let e = encode(&[], crate::type3::MAX_PERIOD);
        assert_eq!(e[0], 0);
        let n = e.len();
        assert_eq!(&e[n - 3..], &(n as u32).to_be_bytes()[1..]);
        let (d, used) = crate::type3::decompress_type3(&e, 0).expect("decode");
        assert!(d.is_empty());
        assert_eq!(used, n);
    }

    #[test]
    fn length_field_matches_and_is_exact() {
        for len in [0usize, 1, 2, 3, 36, 37, 500, 5000] {
            let data: Vec<u8> = (0..len).map(|i| (i * 7 % 13) as u8).collect();
            let e = encode(&data, crate::type3::MAX_PERIOD);
            let n = e.len();
            let stored = (usize::from(e[n - 3]) << 16)
                | (usize::from(e[n - 2]) << 8)
                | usize::from(e[n - 1]);
            assert_eq!(stored, n);
        }
    }
}
