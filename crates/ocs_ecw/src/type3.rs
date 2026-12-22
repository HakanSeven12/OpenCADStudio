//! Type-3 decompressor (FORMAT.md §9).
//!
//! A type-3 payload is the output of an adaptive range coder over a
//! 257-letter alphabet (the 256 byte values plus an end marker). The
//! probability model lives here and is shared with the test-only encoder in
//! `type3_encoder`, so both sides evolve the very same frequency table.
//!
//! Layout of the payload (the bytes after the `0x03` type byte), F2.2:
//!
//! ```text
//! 0x00            initial held byte of the coder, carries no information
//! ...             range-coder bytes
//! 1 byte          closing byte
//! u24 BE          length of the whole payload, these 3 bytes included
//! ```
//!
//! The decoder never searches for the trailing length: it counts how many
//! bytes the encoder must have produced (one per renormalisation shift,
//! plus a fixed overhead) and then checks that the `u24` at exactly that
//! place holds that same number.

use crate::error::{corrupt, Error, Result};

/// Upper bound of the model's update period (FORMAT.md §9, §10: assumption).
pub(crate) const MAX_PERIOD: u32 = 2000;

/// Number of letters: bytes 0..=255 and the end marker.
pub(crate) const LETTERS: usize = 257;
/// The end-of-data letter; it is also the last letter of the table.
pub(crate) const END: usize = 256;
/// The frequency table always sums to `2^TOTAL_BITS`.
pub(crate) const TOTAL_BITS: u32 = 12;
/// Fixed total of the frequency table.
pub(crate) const TOTAL: u32 = 1 << TOTAL_BITS;
/// Renormalisation threshold: the coders shift by one byte while the
/// interval width is at most 2^23, which keeps it in `(2^23, 2^31]`.
pub(crate) const SHIFT_LIMIT: u64 = 1 << 23;
/// Bytes a payload has on top of one byte per renormalisation shift: the
/// initial held byte, the closing byte and the three bytes of the length.
pub(crate) const OVERHEAD: usize = 5;
/// Largest length representable in the trailing `u24`.
pub(crate) const MAX_FRAME: usize = (1 << 24) - 1;
/// Length of the first epoch of the model (before the cap applies).
const FIRST_EPOCH: u32 = 36;

/// Adaptive frequency model (FORMAT.md §9).
///
/// `cum` is the frozen cumulative table used for coding; `weight`
/// accumulates the counts that will become the next table when the current
/// epoch ends. When an epoch starts, the weights are halved and the mass
/// this frees is handed back during the epoch, one fixed increment per
/// letter seen: the early part of the epoch adds `step`, the last
/// `late_len` letters add `step + 1`. Hence the weights add up to `TOTAL`
/// again exactly when the epoch is over.
#[derive(Clone)]
pub(crate) struct Model {
    weight: [u32; LETTERS],
    cum: [u32; LETTERS + 1],
    /// Letters still to be counted in the current part of the epoch.
    left: u32,
    /// Increment of the current part.
    step: u32,
    /// Length of the late part of the epoch.
    late_len: u32,
    /// Whether the current part is already the late one.
    in_late: bool,
    /// Length of the next epoch.
    next_epoch: u32,
    /// Cap of the epoch length.
    cap: u32,
}

impl Model {
    /// Starting model: 4096 spread over 257 letters (16 for the first 241,
    /// 15 for the others), frozen into the first table straight away.
    pub(crate) fn new(cap: u32) -> Model {
        let cap = cap.max(1);
        let letters = LETTERS as u32;
        let mut weight = [TOTAL / letters; LETTERS];
        for w in weight.iter_mut().take((TOTAL % letters) as usize) {
            *w += 1;
        }
        let mut m = Model {
            weight,
            cum: [0; LETTERS + 1],
            left: 0,
            step: 0,
            late_len: 0,
            in_late: false,
            next_epoch: FIRST_EPOCH.min(cap),
            cap,
        };
        m.new_epoch();
        m
    }

    /// Starts an epoch: freezes the weights into the cumulative table,
    /// halves them (forcing them odd, hence at least 1) and plans how the
    /// freed mass is returned over the epoch.
    fn new_epoch(&mut self) {
        let len = self.next_epoch;
        self.next_epoch = len.saturating_mul(2).min(self.cap);
        let mut acc = 0u32;
        for (s, w) in self.weight.iter_mut().enumerate() {
            self.cum[s] = acc;
            acc += *w;
            *w = (*w >> 1) | 1;
        }
        self.cum[LETTERS] = acc;
        // Invariant: the weights sum to TOTAL whenever an epoch ends.
        debug_assert_eq!(acc, TOTAL);
        let kept: u32 = self.weight.iter().sum();
        // After halving, kept <= TOTAL / 2 + LETTERS < TOTAL.
        let spare = TOTAL.saturating_sub(kept);
        // len >= 1 (cap >= 1), and late_len < len, so `left` >= 1.
        self.step = spare / len;
        self.late_len = spare % len;
        self.left = len - self.late_len;
        self.in_late = false;
    }

    /// Counts one coded letter. If the current part is exhausted, the
    /// switch to the late part (or the start of a new epoch) happens first.
    pub(crate) fn update(&mut self, s: usize) {
        if self.left == 0 {
            if !self.in_late && self.late_len > 0 {
                self.in_late = true;
                self.left = self.late_len;
                self.step += 1;
            } else {
                self.new_epoch();
            }
        }
        self.left -= 1;
        self.weight[s] += self.step;
    }

    /// Start of the interval of letter `s` in the frozen table.
    pub(crate) fn low(&self, s: usize) -> u32 {
        self.cum[s]
    }

    /// Width of letter `s` in the frozen table (always at least 1).
    pub(crate) fn width(&self, s: usize) -> u32 {
        self.cum[s + 1] - self.cum[s]
    }

    /// The letter whose interval contains `c` (requires `c < TOTAL`).
    fn find(&self, c: u32) -> usize {
        // cum[0] = 0 <= c < TOTAL = cum[LETTERS], so the count of entries
        // not above c lies in 1..=LETTERS.
        self.cum.partition_point(|&k| k <= c) - 1
    }
}

/// Decoder state: `gap` is the distance from the bottom of the interval to
/// the code value, `range` the width of the interval.
struct Reader<'a> {
    input: &'a [u8],
    /// Index of the next byte to bring in (always >= 2).
    next: usize,
    gap: u64,
    range: u64,
}

impl Reader<'_> {
    /// Byte `i` of the payload; bytes past the end read as zero.
    fn byte(&self, i: usize) -> u64 {
        u64::from(self.input.get(i).copied().unwrap_or(0))
    }

    /// One 8-bit shift. The window lags the payload bytes by one bit: the
    /// incoming 8 bits are the last bit of the previous byte followed by
    /// the top 7 bits of the next one. The window is kept to 32 bits.
    fn shift(&mut self) {
        let prev_bit = self.byte(self.next - 1) & 1;
        let fresh = self.byte(self.next) >> 1;
        self.gap = ((self.gap << 8) | (prev_bit << 7) | fresh) & 0xFFFF_FFFF;
        self.next += 1;
        self.range <<= 8;
    }

    /// Shifts until the width is above the threshold; returns the count.
    fn renormalise(&mut self) -> usize {
        let mut n = 0;
        while self.range <= SHIFT_LIMIT {
            self.shift();
            n += 1;
        }
        n
    }
}

/// Decompress a type-3 payload (the bytes after the `0x03` type byte) that
/// must expand to exactly `out_len` bytes. Returns the output and the number
/// of input bytes the frame occupies.
pub(crate) fn decompress_type3(input: &[u8], out_len: usize) -> Result<(Vec<u8>, usize)> {
    decompress_with_cap(input, out_len, MAX_PERIOD)
}

/// [`decompress_type3`] with a given cap of the model's epoch length.
fn decompress_with_cap(input: &[u8], out_len: usize, cap: u32) -> Result<(Vec<u8>, usize)> {
    match input.first() {
        None => return Err(Error::Truncated("type-3 payload")),
        Some(0) => {}
        Some(_) => return Err(corrupt("type-3 payload does not start with 0x00")),
    }
    let mut out = Vec::new();
    out.try_reserve_exact(out_len)
        .map_err(|_| Error::OutOfMemory)?;

    // The first byte is skipped; the window starts with the 7 high bits of
    // byte 1 and a width of 2^7, and three shifts bring it to the full
    // 31-bit window. These start-up shifts do not match encoder bytes.
    let mut rd = Reader {
        input,
        next: 2,
        gap: u64::from(input.get(1).copied().unwrap_or(0) >> 1),
        range: 1 << 7,
    };
    rd.renormalise();

    let mut model = Model::new(cap);
    // Each shift from here on matches one byte the encoder produced.
    let mut shifts = 0usize;
    // At most out_len bytes followed by the end marker.
    for i in 0..=out_len {
        shifts += rd.renormalise();
        // range > 2^23, so unit >= 2^11.
        let unit = rd.range >> TOTAL_BITS;
        // The code may lie in the rounding slack above unit * TOTAL; that
        // slack belongs to the last letter.
        let c = (rd.gap / unit).min(u64::from(TOTAL - 1)) as u32;
        let s = model.find(c);
        // low <= unit * c <= gap: no underflow.
        let low = unit * u64::from(model.low(s));
        rd.gap -= low;
        if s == END {
            // The last letter keeps the whole rest of the interval.
            rd.range -= low;
            if i != out_len {
                return Err(corrupt(format!(
                    "type-3 data ends after {i} bytes, expected {out_len}"
                )));
            }
            return finish(input, out, shifts, rd.range);
        }
        rd.range = unit * u64::from(model.width(s));
        if i == out_len {
            return Err(corrupt(format!("type-3 data longer than {out_len} bytes")));
        }
        out.push(s as u8);
        model.update(s);
    }
    // The loop always returns at i == out_len.
    Err(corrupt("type-3 data has no end marker"))
}

/// Checks the frame after the end marker and returns the result.
fn finish(
    input: &[u8],
    out: Vec<u8>,
    mut shifts: usize,
    mut range: u64,
) -> Result<(Vec<u8>, usize)> {
    // The encoder renormalises once more before its closing byte; those
    // shifts also produced bytes.
    while range <= SHIFT_LIMIT {
        range <<= 8;
        shifts += 1;
    }
    let frame = shifts
        .checked_add(OVERHEAD)
        .filter(|&n| n <= MAX_FRAME)
        .ok_or_else(|| corrupt("type-3 frame too long"))?;
    let tail = input
        .get(frame - 3..frame)
        .ok_or(Error::Truncated("type-3 payload"))?;
    let stored = (usize::from(tail[0]) << 16) | (usize::from(tail[1]) << 8) | usize::from(tail[2]);
    if stored != frame {
        return Err(corrupt(format!(
            "type-3 trailing length {stored}, expected {frame}"
        )));
    }
    Ok((out, frame))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::type3_encoder::encode;

    /// Small deterministic generator (xorshift64) for test data.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn sample(rng: &mut Rng, len: usize, sparse: bool) -> Vec<u8> {
        (0..len)
            .map(|_| {
                if sparse {
                    match rng.below(100) {
                        0..=84 => 0,
                        85..=92 => 1,
                        93..=96 => 0xFF,
                        _ => rng.below(256) as u8,
                    }
                } else {
                    rng.below(256) as u8
                }
            })
            .collect()
    }

    fn lengths(rng: &mut Rng) -> Vec<usize> {
        let mut v: Vec<usize> = (0..300).collect();
        v.extend([511, 512, 1000, 2047, 4096, 9999, 20000, 39999, 40000]);
        v.extend((0..20).map(|_| rng.below(40001) as usize));
        v
    }

    #[test]
    fn first_table_is_near_uniform() {
        let m = Model::new(MAX_PERIOD);
        assert_eq!(m.cum[LETTERS], TOTAL);
        assert_eq!(m.width(0), 16);
        assert_eq!(m.width(240), 16);
        assert_eq!(m.width(241), 15);
        assert_eq!(m.width(END), 15);
    }

    #[test]
    fn weights_return_to_total_every_epoch() {
        let mut rng = Rng(42);
        for cap in [1u32, 2, 36, 144, MAX_PERIOD] {
            let mut m = Model::new(cap);
            for _ in 0..20000 {
                // new_epoch asserts the sum (debug builds).
                m.update(rng.below(LETTERS as u64) as usize);
                assert!(m.cum.windows(2).all(|w| w[0] < w[1]));
            }
        }
    }

    #[test]
    fn round_trip_period_2000() {
        let mut rng = Rng(0x1234_5678_9abc_def1);
        for len in lengths(&mut rng) {
            for sparse in [false, true] {
                let data = sample(&mut rng, len, sparse);
                let enc = encode(&data, MAX_PERIOD);
                let (dec, used) = decompress_type3(&enc, len).expect("decode");
                assert_eq!(dec, data, "len {len} sparse {sparse}");
                assert_eq!(used, enc.len());
            }
        }
    }

    #[test]
    fn round_trip_period_144() {
        let mut rng = Rng(99);
        for len in lengths(&mut rng) {
            for sparse in [false, true] {
                let data = sample(&mut rng, len, sparse);
                let enc = encode(&data, 144);
                let (dec, used) = decompress_with_cap(&enc, len, 144).expect("decode");
                assert_eq!(dec, data, "len {len} sparse {sparse}");
                assert_eq!(used, enc.len());
                // Up to 36 + 72 + 144 letters the two caps agree.
                if len < 252 {
                    assert_eq!(enc, encode(&data, MAX_PERIOD));
                }
            }
        }
    }

    #[test]
    fn plain_prefix_is_visible() {
        // With the near-uniform first table the coder is almost the
        // identity, so the payload starts with 0x00 and the plain text.
        let data: Vec<u8> = (0..64u8).collect();
        let enc = encode(&data, MAX_PERIOD);
        assert_eq!(enc[0], 0);
        assert_eq!(&enc[1..9], &data[..8]);
    }

    #[test]
    fn trailing_garbage_and_exact_framing() {
        let mut rng = Rng(5);
        for len in [0usize, 1, 7, 100, 3000] {
            let data = sample(&mut rng, len, len % 2 == 0);
            let enc = encode(&data, MAX_PERIOD);
            for junk in [0u8, 0xFF, 0x5A] {
                let mut v = enc.clone();
                v.extend(std::iter::repeat_n(junk, 50));
                let (dec, used) = decompress_type3(&v, len).expect("decode");
                assert_eq!(dec, data);
                assert_eq!(used, enc.len());
            }
            // A second frame right after the first one.
            let mut v = enc.clone();
            v.extend(&enc);
            let (_, used) = decompress_type3(&v, len).expect("decode");
            assert_eq!(used, enc.len());
        }
    }

    #[test]
    fn wrong_out_len_errors() {
        let mut rng = Rng(11);
        for len in [0usize, 1, 50, 1000] {
            let data = sample(&mut rng, len, false);
            let enc = encode(&data, MAX_PERIOD);
            assert!(decompress_type3(&enc, len + 1).is_err());
            assert!(decompress_type3(&enc, len + 1000).is_err());
            if len > 0 {
                assert!(decompress_type3(&enc, len - 1).is_err());
                assert!(decompress_type3(&enc, 0).is_err());
            }
        }
    }

    #[test]
    fn truncation_errors_without_panic() {
        let mut rng = Rng(3);
        for len in [0usize, 5, 200, 2000] {
            let data = sample(&mut rng, len, true);
            let enc = encode(&data, MAX_PERIOD);
            for cut in 0..enc.len() {
                assert!(decompress_type3(&enc[..cut], len).is_err(), "cut {cut}");
            }
        }
    }

    #[test]
    fn corrupt_trailer_errors() {
        let data = b"hello type three".to_vec();
        let mut enc = encode(&data, MAX_PERIOD);
        let n = enc.len();
        enc[n - 1] ^= 1;
        assert!(matches!(
            decompress_type3(&enc, data.len()),
            Err(Error::Corrupt(_))
        ));
        enc[n - 1] ^= 1;
        enc[0] = 1;
        assert!(decompress_type3(&enc, data.len()).is_err());
    }

    #[test]
    fn garbage_never_panics() {
        let mut rng = Rng(0xdead_beef);
        for round in 0..3000 {
            let len = rng.below(600) as usize;
            let mut v: Vec<u8> = (0..len).map(|_| rng.below(256) as u8).collect();
            if round % 2 == 0 && !v.is_empty() {
                v[0] = 0;
            }
            let out_len = rng.below(2000) as usize;
            if let Ok((d, used)) = decompress_type3(&v, out_len) {
                assert_eq!(d.len(), out_len);
                assert!(used <= v.len());
            }
        }
        // Bit flips in a valid payload.
        let data = sample(&mut rng, 3000, true);
        let enc = encode(&data, MAX_PERIOD);
        for _ in 0..2000 {
            let mut v = enc.clone();
            let i = rng.below(v.len() as u64) as usize;
            v[i] ^= 1 << rng.below(8);
            if let Ok((d, used)) = decompress_type3(&v, data.len()) {
                assert_eq!(d.len(), data.len());
                assert!(used <= v.len());
            }
        }
    }

    #[test]
    fn huge_out_len_is_bounded() {
        let enc = encode(b"abc", MAX_PERIOD);
        assert!(decompress_type3(&enc, 1 << 20).is_err());
        assert!(matches!(
            decompress_type3(&enc, usize::MAX),
            Err(Error::OutOfMemory)
        ));
    }

    /// Builds a tiny greyscale v2 file (8 x 8, one level, one 4 x 4 block)
    /// from FORMAT.md §2: the LL stream as type 1 or type 3, the index as type 1
    /// or type 3.
    fn tiny_v2(ll_type3: bool, index_type3: bool) -> Vec<u8> {
        let mut f = vec![0x65, 2, 1, 1, 1, 4];
        f.extend(8u32.to_be_bytes()); // width
        f.extend(8u32.to_be_bytes()); // height
        f.extend(1u16.to_be_bytes()); // bands
        f.extend(1u16.to_be_bytes());
        f.extend(64u16.to_be_bytes()); // block_x
        f.extend(64u16.to_be_bytes()); // block_y
        f.extend(1u16.to_be_bytes()); // rate target
        f.push(1);
        for v in [1.0f64, -1.0, 1000.0, 2000.0] {
            f.extend(v.to_le_bytes());
        }
        for _ in 0..2 {
            let mut name = [0u8; 16];
            name[..3].copy_from_slice(b"RAW");
            f.extend(name);
        }
        assert_eq!(f.len(), 89);
        // Level 0: 4 x 4 sub-bands, step 1.
        f.push(0);
        f.extend(4u32.to_be_bytes());
        f.extend(4u32.to_be_bytes());
        f.extend(1u32.to_be_bytes());

        // The block: LL, then three null sub-bands.
        let coeffs: [i16; 16] = [
            100, 120, 90, 80, 110, 130, 70, 60, 95, 105, 115, 125, 85, 75, 65, 140,
        ];
        let raw: Vec<u8> = coeffs.iter().flat_map(|c| c.to_le_bytes()).collect();
        let mut ll = Vec::new();
        if ll_type3 {
            ll.push(3);
            ll.extend(encode(&raw, MAX_PERIOD));
        } else {
            ll.push(1);
            ll.extend(&raw);
        }
        let mut block = Vec::new();
        for k in 0..3u32 {
            block.extend((ll.len() as u32 + k).to_be_bytes());
        }
        block.extend(&ll);
        block.extend([5, 5, 5]);

        let mut table = Vec::new();
        table.extend(0u64.to_le_bytes());
        table.extend((block.len() as u64).to_le_bytes());
        let (ty, content) = if index_type3 {
            (3u8, encode(&table, MAX_PERIOD))
        } else {
            (1u8, table)
        };
        f.extend((content.len() as u32 + 1).to_be_bytes());
        f.push(ty);
        f.extend(content);
        f.extend(block);
        f
    }

    #[test]
    fn tiny_v2_type3_matches_type1() {
        let strict = crate::DecodeOptions::strict();
        let reference = crate::Ecw::from_bytes(tiny_v2(false, false))
            .expect("open")
            .decode_full_with(&strict)
            .expect("decode")
            .image;
        assert_eq!((reference.width, reference.height), (8, 8));
        assert!(reference.data.iter().any(|&p| p != 0));
        for (ll3, idx3) in [(true, false), (false, true), (true, true)] {
            let e = crate::Ecw::from_bytes(tiny_v2(ll3, idx3)).expect("open");
            let img = e.decode_full_with(&strict).expect("decode").image;
            assert_eq!(img.data, reference.data, "ll3 {ll3} idx3 {idx3}");
            for level in 0..2 {
                let a = e.decode_level_with(level, &strict).expect("level").image;
                let b = crate::Ecw::from_bytes(tiny_v2(false, false))
                    .expect("open")
                    .decode_level_with(level, &strict)
                    .expect("level")
                    .image;
                assert_eq!(a.data, b.data, "level {level}");
            }
        }
    }

    /// The compressed block index of `spif83.ecw`, a test file of the GDAL
    /// repository: 28 block offsets and the total.
    const SPIF_INDEX: &str = concat!(
        "000000000000000000ee230000000000005125000000000000592c0000000000",
        "008e320000000a1774cef54b268c0defc1d1769cb5508558faa47729ce7df555",
        "84300fcbabd00efb4f7da7aa5b052c6cbfc3be136d3ea4b3652fadbbd1322ae7",
        "cf7ac47b958f619ef5dbf23cbeb3fb5b93c7f8c4000077",
    );

    #[test]
    fn a_real_index_decodes_and_encodes_again_to_the_same_bytes() {
        let packed: Vec<u8> = (0..SPIF_INDEX.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&SPIF_INDEX[i..i + 2], 16).expect("hex"))
            .collect();
        let (table, used) = decompress_type3(&packed, 8 * 29).expect("decode");
        assert_eq!(used, packed.len());
        let offsets: Vec<u64> = table
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| u64::from_le_bytes(*c))
            .collect();
        assert_eq!(offsets[..6], [0, 9198, 9553, 11353, 12942, 13034]);
        assert_eq!(offsets[27..], [21538, 21627]);
        assert!(offsets.is_sorted());
        assert_eq!(encode(&table, MAX_PERIOD), packed);
    }
}
