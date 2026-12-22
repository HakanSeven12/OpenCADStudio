//! Regression tests for the phase-2 review findings: arithmetic overflow on
//! hostile headers and sources, type-3 framing, misbehaving sources,
//! concurrent decoding and recovery after a panicking source.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ocs_ecw::sample::Sample;
use ocs_ecw::{DecodeOptions, Ecw, Limits, Source};

/// The kinds of file the tests feed the decoder: grey v2, RGB v2, RGBA v3.
const KINDS: [&str; 3] = ["grey", "rgb", "rgba-v3"];

fn fixture(kind: &str) -> Vec<u8> {
    let grey = Sample {
        width: 259,
        height: 256,
        ..Sample::default()
    };
    match kind {
        "grey" => grey,
        "rgb" => Sample {
            bands: 3,
            rgb: true,
            ..grey
        },
        _ => Sample {
            version: 3,
            bands: 4,
            rgb: true,
            alpha: Some(3),
            georef: Some([1000.0, 0.5, 2000.0, -0.5]),
            ..grey
        },
    }
    .textured(11)
}

/// Two blocks with type-3 streams and an unusable index, made with the test
/// encoder (`type3_encoder`).
const FRAMING: &str = concat!(
    "65020101010400000020000000400001000100100010000a01000000000000f03f0000000000",
    "00f0bf0000000000000000000000000000000000000000000000000000000000000000000000",
    "00000000000000000000000000000000001000000020000000010000000303dead0000000100",
    "0000020000000305050503000000006100c51d00007f0000000000d8007000960000007c0000",
    "00002fe1cb360000000000077ef0844319685cf7469883d5c55df2af96ce62496bd83e714f90",
    "aebd8ccba2eee4e1856086d7061bdfc9e586df9afc18497308076092694031d495bcb6d56c61",
    "4a41434f03d9dd68a4dff7e93eb7ab991c6470c1780b63bfb92658739d02d73b59577be0a75e",
    "a5ad0ab1b07e459b9b2613070ce73e19219bc54d1fe6147e4fe8c7671c8116d8f46da46dd160",
    "015abf6834c4c578542fbb3314a37683b15b66dfef16d0dfe7a49d929a8fcd7507eba99ff4ad",
    "970fe205d6c243b58533c811f8c7017f50356710769babc33787dd2bb34501567e4c2d670001",
    "00010200000103000001040000010503000000006100c51d00007f0000000000d80070009600",
    "00007c000000002fe1cb360000000000077ef0844319685cf7469883d5c55df2af96ce62496b",
    "d83e714f90aebd8ccba2eee4e1856086d7061bdfc9e586df9afc18497308076092694031d495",
    "bcb6d56c614a41434f03d9dd68a4dff7e93eb7ab991c6470c1780b63bfb92658739d02d73b59",
    "577be0a75ea5ad0ab1b07e459b9b2613070ce73e19219bc54d1fe6147e4fe8c7671c8116d8f4",
    "6da46dd160015abf6834c4c578542fbb3314a37683b15b66dfef16d0dfe7a49d929a8fcd7507",
    "eba99ff4ad970fe205d6c243b58533c811f8c7017f50356710769babc33787dd2bb34501567e",
    "4c2d670001000102050505",
);

fn read_slice(data: &[u8], off: u64, buf: &mut [u8]) -> std::io::Result<()> {
    let s = usize::try_from(off)
        .ok()
        .and_then(|o| data.get(o..o.checked_add(buf.len())?))
        .ok_or(std::io::ErrorKind::UnexpectedEof)?;
    buf.copy_from_slice(s);
    Ok(())
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// v2 header, grey, `nb` bands, one level of `ceil(w/2) x ceil(h/2)`.
fn v2_head(w: u32, h: u32, nb: u16, bw: u16, bh: u16) -> Vec<u8> {
    let mut v = vec![0x65, 2, 1, 1, 1, 4];
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    for x in [nb, 1, bw, bh, 10] {
        v.extend_from_slice(&x.to_be_bytes());
    }
    v.push(1);
    for f in [1.0f64, -1.0, 0.0, 0.0] {
        v.extend_from_slice(&f.to_le_bytes());
    }
    v.extend_from_slice(&[0u8; 32]);
    v.push(0);
    v.extend_from_slice(&w.div_ceil(2).to_be_bytes());
    v.extend_from_slice(&h.div_ceil(2).to_be_bytes());
    for _ in 0..nb {
        v.extend_from_slice(&1u32.to_be_bytes());
    }
    v
}

/// 4 bands, 2^32 - 1 square, 1x1 blocks: the block and stream counts used
/// to overflow `u64` before the size check.
#[test]
fn huge_block_grid_is_refused_without_overflow() {
    let mut v = v2_head(u32::MAX, u32::MAX, 4, 1, 1);
    v.extend_from_slice(&17u32.to_be_bytes());
    v.push(1);
    v.extend_from_slice(&[0u8; 16]);
    v.extend_from_slice(&[5u8; 64]);
    assert!(Ecw::from_bytes(v).is_err());
}

/// A source whose reported length is not its real one; bytes past the real
/// data read as zeros.
struct LyingLength {
    data: Vec<u8>,
    len: u64,
}

impl Source for LyingLength {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        for (i, b) in buf.iter_mut().enumerate() {
            let at = usize::try_from(off).ok().and_then(|o| o.checked_add(i));
            *b = at.and_then(|a| self.data.get(a)).copied().unwrap_or(0);
        }
        Ok(())
    }
}

/// v3 box walking with a source length near `u64::MAX` (a size-0 box sets
/// the offset to the end) used to overflow.
#[test]
fn v3_source_with_huge_length() {
    let d = fixture("rgba-v3");
    for len in [u64::MAX, u64::MAX - 7, 1 << 63, (1 << 62) + 1] {
        let src = LyingLength {
            data: d.clone(),
            len,
        };
        assert!(Ecw::from_source(src).is_err(), "len {len}");
    }
}

/// A valid file whose type-3 streams carry a self-consistent but wrong
/// length candidate before the real one, with an unusable index (walked):
/// the old framing search stopped at the wrong candidate.
#[test]
fn type3_framing_is_exact() {
    let d = (0..FRAMING.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&FRAMING[i..i + 2], 16).expect("hex"))
        .collect();
    let e = Ecw::from_bytes(d).expect("open");
    let img = e.decode_full().expect("decode");
    assert_eq!((img.width, img.height), (32, 64));
    let r = e
        .decode_level_with(0, &DecodeOptions::lenient())
        .expect("lenient");
    assert!(r.skipped.is_empty());
}

/// Sources that misbehave in several ways.
struct Hostile {
    data: Vec<u8>,
    len: u64,
    mode: u8,
    reads: AtomicU64,
}

impl Source for Hostile {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let n = self.reads.fetch_add(1, Ordering::Relaxed);
        match self.mode {
            // Bytes past the real data are zeros.
            0 => {
                for (i, b) in buf.iter_mut().enumerate() {
                    let at = usize::try_from(off).ok().and_then(|o| o.checked_add(i));
                    *b = at.and_then(|a| self.data.get(a)).copied().unwrap_or(0);
                }
                Ok(())
            }
            // Fails after a few reads.
            1 if n > 6 => Err(std::io::ErrorKind::Other.into()),
            1 => read_slice(&self.data, off, buf),
            // Different bytes at every read.
            2 => {
                let mut r = Rng(n * 7919 + off + 1);
                for b in buf.iter_mut() {
                    *b = r.next() as u8;
                }
                Ok(())
            }
            // Success without filling the buffer.
            3 => Ok(()),
            // Panics on the fifth read.
            _ if n == 5 => panic!("hostile source panic"),
            _ => read_slice(&self.data, off, buf),
        }
    }
}

#[test]
fn hostile_sources_neither_panic_nor_hang() {
    for name in KINDS {
        let d = fixture(name);
        let real = d.len() as u64;
        for mode in 0..5u8 {
            for len in [real, u64::MAX, u64::MAX / 2, 1 << 40, real + 3] {
                let src = Arc::new(Hostile {
                    data: d.clone(),
                    len,
                    mode,
                    reads: AtomicU64::new(0),
                });
                let t = Instant::now();
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Ok(e) = Ecw::from_source(Arc::clone(&src)) {
                        let _ = e.decode_level(1);
                        // Usable again after a panic of the source inside.
                        let e2 = e.clone();
                        let again = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let _ = e2.decode_level(2);
                        }));
                        assert!(again.is_ok() || mode == 4);
                        let _ = e.decode_level(2);
                    }
                }));
                // Only the source itself may panic (mode 4).
                assert!(r.is_ok() || mode == 4, "{name} mode {mode} len {len}");
                assert!(
                    t.elapsed() < Duration::from_secs(3),
                    "{name} mode {mode} len {len}: {:?}",
                    t.elapsed()
                );
            }
        }
    }
}

/// Eight threads share one decoder (and its cache) and get the same pixels
/// as a decoder without cache.
#[test]
fn concurrent_decoding_matches_single_thread() {
    let d = fixture("grey");
    let e = Ecw::from_bytes_with_limits(d.clone(), Limits::default().with_cache_bytes(1 << 20))
        .expect("open");
    let fresh =
        Ecw::from_bytes_with_limits(d, Limits::default().with_cache_bytes(0)).expect("open");
    let (w, h) = (e.info().width, e.info().height);
    let mut rng = Rng(99);
    let reqs: Vec<(u32, u32, u32, u32, u32, u32)> = (0..40)
        .map(|_| {
            let rw = 1 + (rng.next() % u64::from(w / 2)) as u32;
            let rh = 1 + (rng.next() % u64::from(h / 2)) as u32;
            let x = (rng.next() % u64::from(w - rw)) as u32;
            let y = (rng.next() % u64::from(h - rh)) as u32;
            let ow = 1 + (rng.next() % 300) as u32;
            let oh = 1 + (rng.next() % 200) as u32;
            (x, y, rw, rh, ow, oh)
        })
        .collect();
    let lenient = DecodeOptions::lenient();
    let run = |e: &Ecw, r: (u32, u32, u32, u32, u32, u32)| {
        e.decode_region_with(r.0, r.1, r.2, r.3, r.4, r.5, &lenient)
            .map(|d| d.image.data)
            .map_err(|e| e.to_string())
    };
    let reference: Vec<_> = reqs.iter().map(|&r| run(&fresh, r)).collect();
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..8)
            .map(|ti| {
                let e = e.clone();
                let (reqs, reference, run) = (&reqs, &reference, &run);
                s.spawn(move || {
                    (0..reqs.len() * 3)
                        .filter(|k| {
                            let i = (k * 7 + ti * 13) % reqs.len();
                            run(&e, reqs[i]) != reference[i]
                        })
                        .count()
                })
            })
            .collect();
        let bad: usize = hs.into_iter().map(|h| h.join().expect("thread")).sum();
        assert_eq!(bad, 0);
    });
}

/// A source that panics once, when armed.
struct PanicOnce {
    data: Vec<u8>,
    armed: AtomicBool,
}

impl Source for PanicOnce {
    fn len(&self) -> u64 {
        self.data.len() as u64
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        if self.armed.swap(false, Ordering::SeqCst) {
            panic!("source panics once");
        }
        read_slice(&self.data, off, buf)
    }
}

/// A decode that panicked inside the source (poisoning any lock it held)
/// leaves the decoder usable and correct.
#[test]
fn decoder_recovers_after_a_panicking_source() {
    for name in KINDS {
        let d = fixture(name);
        let reference = Ecw::from_bytes(d.clone())
            .expect("open")
            .decode_full()
            .expect("reference");
        let src = Arc::new(PanicOnce {
            data: d,
            armed: AtomicBool::new(false),
        });
        let e = Ecw::from_source(Arc::clone(&src)).expect("open");
        src.armed.store(true, Ordering::SeqCst);
        let e2 = e.clone();
        let r = std::thread::spawn(move || e2.decode_full().map(|_| ())).join();
        assert!(r.is_err(), "{name}: the source panic propagates");
        assert_eq!(e.decode_full().expect("after panic"), reference, "{name}");
    }
}
