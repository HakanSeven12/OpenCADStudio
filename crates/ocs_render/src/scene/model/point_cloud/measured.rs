//! What POINTCLOUDCOMPARE found for the points of a cloud: the colour of its
//! distance, and the normals of a cloud whose file has none.
//!
//! As with the classes ([`super::classes`]), the file is never changed: this
//! is kept in memory for as long as the program is open. The distances and the
//! normals hold where the cloud lies now, so they go with its place too: a
//! cloud that is moved is shown in its own colours again.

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

/// The normal of every point where the cloud lies, 127 long; zero for a point
/// without one.
#[derive(Debug, Clone)]
pub struct Normals {
    pub values: Arc<Vec<[i8; 3]>>,
    /// Unique per set.
    pub generation: u64,
}

struct Kept<T> {
    modified: SystemTime,
    lie: Lie,
    points: usize,
    what: T,
}

type Store<T> = Mutex<HashMap<PathBuf, Kept<T>>>;

fn colours() -> MutexGuard<'static, HashMap<PathBuf, Kept<Colours>>> {
    static STORE: OnceLock<Store<Colours>> = OnceLock::new();
    STORE.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn normals() -> MutexGuard<'static, HashMap<PathBuf, Kept<Normals>>> {
    static STORE: OnceLock<Store<Normals>> = OnceLock::new();
    STORE.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn get<T: Clone>(mut store: MutexGuard<'_, HashMap<PathBuf, Kept<T>>>, path: &Path, lie: Lie, points: usize) -> Option<T> {
    let kept = store.get(path)?;
    if modified(path) != Some(kept.modified) || kept.points != points {
        // another file now, or gone
        store.remove(path);
        return None;
    }
    (kept.lie == lie).then(|| kept.what.clone())
}

/// Keeps the colours of the cloud read from `path` that lies at `lie`. False
/// when the file cannot be found.
pub fn set_colours(path: &Path, lie: Lie, values: Vec<u8>, palette: Vec<[u8; 3]>, over: i16) -> bool {
    let Some(modified) = modified(path) else { return false };
    let points = values.len();
    let what = Colours { values: Arc::new(values), palette: Arc::new(palette), over, generation: next() };
    colours().insert(path.to_path_buf(), Kept { modified, lie, points, what });
    true
}

/// The colours for a cloud of `points` points that lies at `lie`.
pub fn colours_of(path: &Path, lie: Lie, points: usize) -> Option<Colours> {
    get(colours(), path, lie, points)
}

/// Shows the cloud of `path` in its own colours again.
pub fn clear_colours(path: &Path) {
    colours().remove(path);
}

/// Keeps the normals found for the cloud read from `path` that lies at `lie`.
pub fn set_normals(path: &Path, lie: Lie, values: Vec<[i8; 3]>) -> bool {
    let Some(modified) = modified(path) else { return false };
    let points = values.len();
    normals().insert(path.to_path_buf(), Kept { modified, lie, points, what: Normals { values: Arc::new(values), generation: next() } });
    true
}

/// The normals found for a cloud of `points` points that lies at `lie`.
pub fn normals_of(path: &Path, lie: Lie, points: usize) -> Option<Normals> {
    get(normals(), path, lie, points)
}

/// Whether normals were found for the cloud of `path`, wherever it lies.
pub fn has_normals(path: &Path) -> bool {
    normals().contains_key(path)
}

/// Drops what was found for the files for which `keep` is false: the app gives
/// the files that its open drawings refer to.
pub(super) fn release_unreferenced(keep: impl Fn(&Path) -> bool) {
    colours().retain(|path, _| keep(path));
    normals().retain(|path, _| keep(path));
}
