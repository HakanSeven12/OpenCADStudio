//! Lazy reading, per-level index and the shared block cache.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ocs_ecw::sample::Sample;
use ocs_ecw::{Ecw, Limits, Source};

/// In-memory source that counts the bytes and calls it serves.
struct Counting {
    data: Vec<u8>,
    bytes: AtomicU64,
    calls: AtomicU64,
    max_end: AtomicU64,
}

impl Counting {
    fn new(data: Vec<u8>) -> Arc<Counting> {
        Arc::new(Counting {
            data,
            bytes: AtomicU64::new(0),
            calls: AtomicU64::new(0),
            max_end: AtomicU64::new(0),
        })
    }
    fn read(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }
}

impl Source for Counting {
    fn len(&self) -> u64 {
        self.data.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.bytes.fetch_add(buf.len() as u64, Ordering::Relaxed);
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.max_end
            .fetch_max(offset + buf.len() as u64, Ordering::Relaxed);
        self.data.read_at(offset, buf)
    }
}

#[test]
fn ecw_is_send_and_sync() {
    fn check<T: Send + Sync + Clone>() {}
    check::<Ecw>();
}

/// 519x512 in 64x64 blocks, three levels, like a small real file.
fn textured(version: u8) -> Vec<u8> {
    Sample {
        version,
        width: 519,
        height: 512,
        block: 64,
        levels: 3,
        ..Sample::default()
    }
    .textured(7)
}

/// (a) open + info read only the header (and no block data).
#[test]
fn open_reads_only_the_header() {
    for version in [2, 3] {
        let c = Counting::new(textured(version));
        let e = Ecw::from_source(Arc::clone(&c)).expect("open");
        assert_eq!((e.info().width, e.info().levels.len()), (519, 3));
        let n = c.read();
        assert!(
            n <= 600,
            "v{version}: {n} of {} bytes read at open",
            c.len()
        );
        assert_eq!(e.cache_stats().bytes_read, n);
    }
}

/// (b) a region reads only the index entries and blocks it needs.
#[test]
fn region_reads_only_needed_blocks() {
    // 1/16 of the size needs level 0 alone (65x64 coefficients: two blocks,
    // the second one column wide and outside the synthesis window).
    let block = 3 * 4 + 4 * (1 + 2 * 64 * 64);
    for (version, index) in [(2u8, 3 * 8), (3, 2 * 12)] {
        let c = Counting::new(textured(version));
        let e = Ecw::from_source(Arc::clone(&c)).expect("open");
        let before = c.read();
        e.decode_level(4).expect("level 4");
        assert_eq!(c.read() - before, index + block, "v{version}");
    }
}

/// (c) overlapping requests reuse decoded blocks; cache 0 disables it.
#[test]
fn overlapping_regions_hit_the_cache() {
    let c = Counting::new(textured(2));
    let e = Ecw::from_source(Arc::clone(&c)).expect("open");
    let a = e.decode_region(100, 100, 200, 200, 200, 200).expect("a");
    let s1 = e.cache_stats();
    let read1 = c.read();
    assert!(s1.misses > 0 && s1.entries > 0 && s1.bytes > 0);
    // Panned by 32 pixels: mostly the same blocks.
    e.decode_region(132, 100, 200, 200, 200, 200).expect("b");
    let s2 = e.cache_stats();
    println!("cache after a: {s1:?}\ncache after b: {s2:?}");
    assert!(s2.hits > s1.hits);
    // Same region again: everything from the cache, nothing read.
    let a2 = e
        .decode_region(100, 100, 200, 200, 200, 200)
        .expect("a again");
    let s3 = e.cache_stats();
    assert_eq!(a, a2);
    assert_eq!(s3.misses, s2.misses);
    assert_eq!(c.read(), s3.bytes_read);
    assert_eq!(c.read(), read1, "b was served from the cache");
    let read3 = c.read();
    e.decode_region(100, 100, 200, 200, 200, 200)
        .expect("a third");
    assert_eq!(c.read(), read3, "cached blocks are not read again");

    // Without cache: identical pixels, blocks read again.
    let c = Counting::new(textured(2));
    let e = Ecw::from_source_with_limits(Arc::clone(&c), Limits::default().with_cache_bytes(0))
        .expect("open");
    let b1 = e.decode_region(100, 100, 200, 200, 200, 200).expect("a");
    let r1 = c.read();
    let b2 = e.decode_region(100, 100, 200, 200, 200, 200).expect("a");
    assert_eq!(b1, a);
    assert_eq!(b2, a);
    assert!(c.read() > r1);
    assert_eq!(e.cache_stats().hits, 0);
}

/// The cache respects its budget.
#[test]
fn cache_budget_is_respected() {
    let c = Counting::new(textured(2));
    let e =
        Ecw::from_source_with_limits(c, Limits::default().with_cache_bytes(100_000)).expect("open");
    e.decode_full().expect("full");
    let s = e.cache_stats();
    println!("{s:?}");
    assert!(s.bytes <= 100_000);
}

/// A file opened through `ReaderSource` decodes like in memory.
#[test]
fn reader_source_matches_memory() {
    let data = textured(2);
    let a = Ecw::open(std::io::Cursor::new(data.clone())).expect("open");
    let b = Ecw::from_bytes(data.clone()).expect("open");
    assert_eq!(a.decode_full().expect("a"), b.decode_full().expect("b"));
    // Header, index and blocks, each read once.
    assert!(a.cache_stats().bytes_read < data.len() as u64 + 300);
}
