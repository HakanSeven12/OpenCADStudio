//! Malformed input must give `Err` or `Ok`, never a panic, and quickly.

use std::time::{Duration, Instant};

use ocs_ecw::sample::Sample;
use ocs_ecw::Ecw;

const FIXTURES: &[&str] = &["grey", "rgb", "rgba-v3"];

/// Opens and decodes everything a viewer would; errors are fine.
fn exercise(data: Vec<u8>) {
    let t = Instant::now();
    if let Ok(e) = Ecw::from_bytes(data) {
        let _ = e.info();
        let _ = e.decode_full();
        let _ = e.decode_level(1);
        let _ = e.decode_level(3);
        let (w, h) = (e.info().width, e.info().height);
        let _ = e.decode_region(w / 3, h / 3, (w / 3).max(1), (h / 3).max(1), 7, 5);
    }
    assert!(
        t.elapsed() < Duration::from_secs(5),
        "decode took {:?}",
        t.elapsed()
    );
}

fn load(name: &str) -> Vec<u8> {
    let rgb = Sample {
        width: 120,
        height: 100,
        block: 32,
        bands: 3,
        rgb: true,
        ..Sample::default()
    };
    match name {
        "grey" => Sample {
            bands: 1,
            rgb: false,
            ..rgb
        },
        "rgb" => rgb,
        // 400x400 with one 200x200 block in level 1 and one in level 0.
        "large" => Sample {
            width: 400,
            height: 400,
            block: 256,
            ..rgb
        },
        _ => Sample {
            version: 3,
            bands: 4,
            alpha: Some(3),
            georef: Some([1000.0, 0.5, 2000.0, -0.5]),
            ..rgb
        },
    }
    .textured(3)
}

#[test]
fn truncated_files() {
    for name in FIXTURES {
        let d = load(name);
        let n = d.len();
        // Every length in the header area, then ~300 lengths spread over the file.
        let mut lens: Vec<usize> = (0..n.min(700)).collect();
        let step = (n / 300).max(1);
        lens.extend((700..n).step_by(step));
        lens.push(n - 1);
        for len in lens {
            exercise(d[..len].to_vec());
        }
    }
}

/// Small deterministic generator (xorshift), no external dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn flipped_bytes() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for name in FIXTURES {
        let d = load(name);
        let n = d.len() as u64;
        // Each header byte (first 600) with a few patterns.
        for i in 0..(n as usize).min(600) {
            for x in [0xFFu8, 0x80, 0x01] {
                let mut c = d.clone();
                c[i] ^= x;
                exercise(c);
            }
        }
        // Random single and multiple flips anywhere.
        for round in 0..400 {
            let mut c = d.clone();
            for _ in 0..(1 + round % 4) {
                let i = (rng.next() % n) as usize;
                c[i] ^= (rng.next() % 255 + 1) as u8;
            }
            exercise(c);
        }
    }
}

#[test]
fn garbage_and_tiny_inputs() {
    exercise(Vec::new());
    exercise(vec![0x65]);
    exercise(vec![0x65, 2]);
    exercise(vec![0x65, 2, 1, 1, 1, 4]);
    exercise(b"\0\0\0\x0cecw \x0d\x0a\x87\x0a".to_vec());
    let mut rng = Rng(42);
    for _ in 0..200 {
        let len = (rng.next() % 400) as usize;
        let mut v: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        if len > 2 {
            v[0] = 0x65;
            v[1] = 2;
        }
        exercise(v);
    }
}

#[test]
fn invalid_arguments() {
    let e = Ecw::from_bytes(load("large")).expect("open");
    assert!(matches!(
        e.decode_level(9),
        Err(ocs_ecw::Error::InvalidArgument(_))
    ));
    assert!(matches!(
        e.decode_region(0, 0, 0, 1, 1, 1),
        Err(ocs_ecw::Error::InvalidArgument(_))
    ));
    assert!(matches!(
        e.decode_region(399, 0, 2, 1, 1, 1),
        Err(ocs_ecw::Error::InvalidArgument(_))
    ));
    assert!(matches!(
        e.decode_level_window(1, 199, 0, 2, 1),
        Err(ocs_ecw::Error::InvalidArgument(_))
    ));
    assert!(matches!(
        e.decode_resolution(5),
        Err(ocs_ecw::Error::InvalidArgument(_))
    ));
    assert!(matches!(
        Ecw::from_bytes(b"not an ecw".to_vec()),
        Err(ocs_ecw::Error::NotEcw)
    ));
}

/// Builds a v2 greyscale file: one level record per entry of `levels`
/// (coarsest first, width/height of the sub-bands), all streams type 5
/// (1 byte, all zero), with a raw (type 1) or unparsed (type 3) index.
fn bomb_v2(width: u32, height: u32, block: u16, levels: &[(u32, u32)], index_type: u8) -> Vec<u8> {
    let mut v = vec![0x65, 2, 1, 1, levels.len() as u8, 4];
    v.extend_from_slice(&width.to_be_bytes());
    v.extend_from_slice(&height.to_be_bytes());
    v.extend_from_slice(&1u16.to_be_bytes()); // bands
    v.extend_from_slice(&1u16.to_be_bytes()); // cell type
    v.extend_from_slice(&block.to_be_bytes());
    v.extend_from_slice(&block.to_be_bytes());
    v.extend_from_slice(&10u16.to_be_bytes());
    v.push(1);
    for d in [1.0f64, -1.0, 0.0, 0.0] {
        v.extend_from_slice(&d.to_le_bytes());
    }
    v.extend_from_slice(&[0u8; 32]); // datum, projection
    for (k, &(w, h)) in levels.iter().enumerate() {
        v.push(k as u8);
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&1u32.to_be_bytes());
    }
    // Blocks: (ns-1) offsets then ns one-byte type-5 streams.
    let mut blocks = Vec::new();
    let mut starts = vec![0u64];
    for (k, &(w, h)) in levels.iter().enumerate() {
        let ns = if k == 0 { 4 } else { 3 };
        let n = u64::from(w.div_ceil(u32::from(block))) * u64::from(h.div_ceil(u32::from(block)));
        for _ in 0..n {
            for q in 1..ns {
                blocks.extend_from_slice(&(q as u32).to_be_bytes());
            }
            blocks.extend(std::iter::repeat_n(5u8, ns));
            starts.push(blocks.len() as u64);
        }
    }
    if index_type == 1 {
        let len = 1 + 8 * starts.len() as u32;
        v.extend_from_slice(&len.to_be_bytes());
        v.push(1);
        for s in starts {
            v.extend_from_slice(&s.to_le_bytes());
        }
    } else {
        v.extend_from_slice(&1u32.to_be_bytes());
        v.push(index_type);
    }
    v.extend_from_slice(&blocks);
    v
}

fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let r = f();
    (r, t.elapsed())
}

/// Decompression bombs from the review: tiny files that declare huge
/// blocks or images. They must fail fast, without a large allocation.
#[test]
fn decompression_bombs() {
    // 32768^2, one level, one 16384^2 block: block cap.
    let f = bomb_v2(32768, 32768, 16384, &[(16384, 16384)], 1);
    let (r, dt) = timed(|| Ecw::from_bytes(f.clone()));
    println!(
        "huge block ({} bytes): {:?} in {dt:?}",
        f.len(),
        r.as_ref().err()
    );
    assert!(matches!(r, Err(ocs_ecw::Error::Unsupported(_))));
    assert!(dt < Duration::from_secs(1));

    // Same with index type 3 (walk at open).
    let f = bomb_v2(32768, 32768, 16384, &[(16384, 16384)], 3);
    let (r, dt) = timed(|| Ecw::from_bytes(f.clone()));
    println!(
        "huge block, walked index ({} bytes): {:?} in {dt:?}",
        f.len(),
        r.as_ref().err()
    );
    assert!(r.is_err());
    assert!(dt < Duration::from_secs(1));

    // Allowed 1024^2 blocks, 32768^2 single-level image: opens, but a view
    // that needs the whole image hits max_pixels before decoding anything.
    for it in [1u8, 3] {
        let f = bomb_v2(32768, 32768, 1024, &[(16384, 16384)], it);
        let (e, dt) = timed(|| Ecw::from_bytes(f.clone()).expect("opens"));
        println!(
            "1024-blocks, index {it} ({} bytes): open in {dt:?}",
            f.len()
        );
        assert!(dt < Duration::from_secs(1));
        let (r, dt) = timed(|| e.decode_level(6));
        println!("  decode_level(6): {:?} in {dt:?}", r.as_ref().err());
        assert!(matches!(r, Err(ocs_ecw::Error::LimitExceeded(_))));
        assert!(dt < Duration::from_secs(1));
        // A small tile of the same view is fine and fast.
        let (r, dt) = timed(|| e.decode_level_window(6, 100, 100, 16, 16));
        println!("  16x16 tile of level 6: ok={} in {dt:?}", r.is_ok());
        assert!(r.is_ok());
        assert!(dt < Duration::from_secs(1));
        let (r, dt) = timed(|| e.decode_full());
        assert!(matches!(r, Err(ocs_ecw::Error::LimitExceeded(_))));
        assert!(dt < Duration::from_secs(1));
    }
}

#[test]
fn huge_output_requests() {
    let e = Ecw::from_bytes(load("large")).expect("open");
    let (r, dt) = timed(|| e.decode_region(0, 0, 1, 1, u32::MAX, 1));
    assert!(matches!(r, Err(ocs_ecw::Error::LimitExceeded(_))), "{r:?}");
    assert!(dt < Duration::from_millis(100));
    let r = e.decode_region(0, 0, 400, 400, u32::MAX, u32::MAX);
    assert!(matches!(r, Err(ocs_ecw::Error::LimitExceeded(_))));
    // Lower limits are honoured.
    let mut e = e;
    e.set_limits(
        ocs_ecw::Limits::default()
            .with_max_pixels(100_000)
            .with_max_alloc_bytes(1 << 20),
    );
    // 400x400 = 160 000 pixels > 100 000.
    assert!(matches!(
        e.decode_full(),
        Err(ocs_ecw::Error::LimitExceeded(_))
    ));
    // 25x25 output reconstructed from the 200x200 level: 40 000 pixels.
    assert!(e.decode_level(4).is_ok());
}

/// Lenient mode: one stream turned into an unknown type
/// (9) fails in strict mode and is reported (and zero-filled) in lenient.
#[test]
fn lenient_skips_unsupported_block() {
    let mut d = load("large");
    // Header 89, two level records of 21, index length and type 5, raw index
    // of 3 offsets; then the level-0 block, and the 8 stream offsets of the
    // level-1 block before its first stream (band 0, S1).
    let level_0 = 11 * 4 + 12 * (1 + 2 * 100 * 100);
    let at = 89 + 2 * 21 + 5 + 3 * 8 + level_0 + 8 * 4;
    assert_eq!(d[at], 1);
    d[at] = 9;
    let e = Ecw::from_bytes(d).expect("open");
    assert!(matches!(
        e.decode_full(),
        Err(ocs_ecw::Error::Unsupported(_))
    ));
    let r = e
        .decode_full_with(&ocs_ecw::DecodeOptions::lenient())
        .expect("lenient");
    assert_eq!(r.skipped.len(), 1);
    assert_eq!((r.skipped[0].level, r.skipped[0].block), (1, (0, 0)));
    assert_eq!(r.skipped[0].output_rect, Some([0, 0, 400, 400]));
    // The level-0 view does not need level 1 at all.
    let v = e
        .decode_level_with(2, &ocs_ecw::DecodeOptions::lenient())
        .expect("lenient");
    assert!(v.skipped.is_empty());
}
