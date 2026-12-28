//! What POINTCLOUDCOMPARE found for the points of a cloud: the colour of its
//! distance.
//!
//! As with the classes ([`super::classes`]), the file is never changed: this
//! is kept in memory for as long as the program is open. The distances hold
//! where the cloud lies now, so they go with its place too: a cloud that is
//! moved is shown in its own colours again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use document::types::Vector3;

/// Where a cloud lies, to the last bit: its origin and its axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lie([u64; 12]);

impl Lie {
    pub(super) fn of(origin: &Vector3, axes: &[Vector3; 3]) -> Lie {
        let mut bits = [0; 12];
        for (k, v) in [origin, &axes[0], &axes[1], &axes[2]].into_iter().enumerate() {
            bits[k * 3..k * 3 + 3].copy_from_slice(&[v.x, v.y, v.z].map(f64::to_bits));
        }
        Lie(bits)
    }
}

/// The colour of every point, by its distance.
#[derive(Debug, Clone)]
pub struct Colours {
    /// The place in `palette` of every point, in the order of the cloud's points.
    pub values: Arc<Vec<u8>>,
    pub palette: Arc<Vec<[u8; 3]>>,
    /// The colouring the cloud had: choosing another one in the drawing shows
    /// that one, not the distances.
    pub over: i16,
    /// Unique per set.
    pub generation: u64,
}

struct Kept {
    modified: SystemTime,
    lie: Lie,
    what: Colours,
}

fn colours() -> MutexGuard<'static, HashMap<PathBuf, Kept>> {
    static STORE: OnceLock<Mutex<HashMap<PathBuf, Kept>>> = OnceLock::new();
    STORE.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Keeps the colours of the cloud read from `path` that lies at `lie`. False
/// when the file cannot be found.
pub fn set_colours(path: &Path, lie: Lie, values: Vec<u8>, palette: Vec<[u8; 3]>, over: i16) -> bool {
    let Some(modified) = modified(path) else { return false };
    let what = Colours { values: Arc::new(values), palette: Arc::new(palette), over, generation: next() };
    colours().insert(path.to_path_buf(), Kept { modified, lie, what });
    true
}

/// The colours for a cloud of `points` points that lies at `lie` and that the
/// drawing colours by `stylization`.
pub fn colours_of(path: &Path, lie: Lie, points: usize, stylization: i16) -> Option<Colours> {
    let mut store = colours();
    let kept = store.get(path)?;
    if modified(path) != Some(kept.modified) || kept.what.values.len() != points {
        // another file now, or gone
        store.remove(path);
        return None;
    }
    (kept.lie == lie && kept.what.over == stylization).then(|| kept.what.clone())
}

/// Shows the cloud of `path` in its own colours again.
pub fn clear_colours(path: &Path) {
    colours().remove(path);
}

/// Drops what was found for the files for which `keep` is false: the app gives
/// the files that its open drawings refer to.
pub(super) fn release_unreferenced(keep: impl Fn(&Path) -> bool) {
    colours().retain(|path, _| keep(path));
}
