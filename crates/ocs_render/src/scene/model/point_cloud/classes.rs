//! The class of every point of a cloud: found by POINTCLOUDCLASSIFY, else as
//! its file has it ([`of`]).
//!
//! The attached file is never changed. The classes a run finds are kept here,
//! in memory, by the cloud's file and the file's modification time, for as
//! long as the program is open: the same key the decoded points are cached
//! by. A file that changes on disk drops its classes, because they no longer
//! belong to its points. Writing them to a new file is a separate step the
//! user asks for.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

/// One cloud's classes, with a number that changes on every new set, so a
/// drawing that coloured the cloud by class colours it again.
#[derive(Debug, Clone)]
pub struct Classes {
    /// The LAS class number of every point, in the order of the cloud's points.
    pub values: Arc<Vec<u8>>,
    /// Unique per set of classes.
    pub generation: u64,
}

impl Classes {
    pub fn new(values: Vec<u8>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            values: Arc::new(values),
            generation: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }
}

/// The classes the cloud read from `path` shows: those found for it, else
/// those its file has.
pub fn of(path: &Path, cloud: &super::CloudPoints) -> Option<Classes> {
    get(path, cloud.positions.len()).or_else(|| cloud.classes.clone())
}

type Store = HashMap<PathBuf, (SystemTime, Classes)>;

fn store() -> std::sync::MutexGuard<'static, Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Keep `values` as the classes of the cloud read from `path`. Refused (false)
/// when the file cannot be found.
pub fn set(path: &Path, values: Vec<u8>) -> bool {
    let Some(stamp) = modified(path) else {
        return false;
    };
    store().insert(path.to_path_buf(), (stamp, Classes::new(values)));
    true
}

/// The classes found for the cloud read from `path`, when there are some for
/// the file as it is now and they hold one class per point (`points`).
pub fn get(path: &Path, points: usize) -> Option<Classes> {
    let stamp = modified(path)?;
    let mut kept = store();
    match kept.get(path) {
        Some((at, classes)) if *at == stamp && classes.values.len() == points => {
            Some(classes.clone())
        }
        Some(_) => {
            kept.remove(path);
            None
        }
        None => None,
    }
}

/// Forget the classes of the cloud read from `path`.
pub fn clear(path: &Path) {
    store().remove(path);
}

/// Tells one set found for the cloud of `path` from another; none while it
/// shows the classes of its file.
pub fn found_generation(path: &Path) -> Option<u64> {
    let stamp = modified(path)?;
    store().get(path).filter(|(at, _)| *at == stamp).map(|(_, classes)| classes.generation)
}

/// The colour a class is shown in: the usual colours of the LAS classes, one
/// of its own for each class that LAS leaves to the user (64 and up), and a
/// grey for the others.
pub fn color(class: u8) -> [u8; 3] {
    match class {
        0 | 1 => [200, 200, 200],
        2 => [150, 100, 50],
        3 => [160, 220, 90],
        4 => [70, 170, 50],
        5 => [20, 100, 30],
        6 => [230, 80, 40],
        7 => [255, 0, 255],
        9 => [40, 110, 230],
        17 => [255, 200, 0],
        18 => [140, 0, 140],
        64.. => own_color(class),
        _ => [120, 120, 120],
    }
}

/// A turn by the golden share of the colour circle for each class: neighbours
/// are far apart, and none comes twice. The greens are left to the plants.
fn own_color(class: u8) -> [u8; 3] {
    let hue = (160.0 + f64::from(class - 64) * 106.95 % 280.0) / 60.0;
    // three depths, for the classes whose hues come close
    let value = [235.0, 185.0, 140.0][usize::from(class - 64) / 64];
    [5.0, 3.0, 1.0].map(|n: f64| {
        let k = (n + hue) % 6.0;
        (value * (1.0 - 0.75 * k.min(4.0 - k).clamp(0.0, 1.0))).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(tag: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "ocs-pointcloud-classes-{tag}-{}.rcs",
            std::process::id()
        ));
        std::fs::write(&path, b"points").unwrap();
        path
    }

    #[test]
    fn classes_are_kept_for_the_file_and_its_point_count() {
        let path = file("kept");
        assert!(set(&path, vec![2, 2, 5]));
        let kept = get(&path, 3).expect("kept");
        assert_eq!(*kept.values, vec![2, 2, 5]);
        // Another number of points is another cloud: not these classes.
        assert!(get(&path, 4).is_none());
        clear(&path);
        assert!(get(&path, 3).is_none());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_new_set_has_a_new_generation() {
        let path = file("generation");
        set(&path, vec![1]);
        let first = get(&path, 1).unwrap().generation;
        set(&path, vec![2]);
        let second = get(&path, 1).unwrap();
        assert_ne!(first, second.generation);
        assert_eq!(*second.values, vec![2]);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_file_that_is_not_there_keeps_nothing() {
        assert!(!set(Path::new("Z:/no/such/cloud.rcs"), vec![2]));
    }

    #[test]
    fn ground_and_vegetation_have_their_own_colours() {
        assert_ne!(color(2), color(5));
        assert_ne!(color(2), color(1));
        assert_eq!(color(42), color(43));
        // the user's own classes can be told apart
        let own: std::collections::HashSet<[u8; 3]> = (64..=255).map(color).collect();
        assert_eq!(own.len(), 192);
        let apart = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0);
        assert!((64..=255).map(color).all(|[r, g, b]| g <= r.max(b) || g - r.max(b) < 60), "no green of plants");
        assert!((64..255).all(|c| apart(color(c), color(c + 1)) > 80));
    }
}
