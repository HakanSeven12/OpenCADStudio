//! Saving a drawing and opening one each ask for the memory back. In a test
//! binary of its own: other tests that open or save would ask as well.

use document::entities::Line;
use document::{Document, DxfVersion, EntityType};
use ocs_base::memory_trim::{set_collector, QUIET};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static ROUNDS: AtomicUsize = AtomicUsize::new(0);

/// The thread that waited for the quiet collects last, once in each round.
fn count_round() {
    if std::thread::current().name() == Some("memory-trim") {
        ROUNDS.fetch_add(1, Ordering::Relaxed);
    }
}

fn wait_for_round(round: usize) {
    let deadline = Instant::now() + QUIET * 5;
    while ROUNDS.load(Ordering::Relaxed) < round && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(ROUNDS.load(Ordering::Relaxed), round);
}

#[test]
fn a_save_and_an_open_each_give_their_memory_back() {
    set_collector(count_round);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plan.dwg");
    let mut doc = Document::new();
    doc.add_entity(EntityType::Line(Line::from_coords(0., 0., 0., 1., 0., 0.)))
        .unwrap();

    ocs_io::io::save_as_version(&doc, &path, DxfVersion::AC1032).unwrap();
    wait_for_round(1);
    ocs_io::io::load_file(&path).unwrap();
    wait_for_round(2);
}
