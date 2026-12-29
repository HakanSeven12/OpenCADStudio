//! What a view close to a thinned cloud shows besides its points: the others
//! that the file has there.
//!
//! [`of`] gives a view those that are here, and has a worker read the ones
//! that are not, by places of the plan ([`super::las::parts`]). When some have
//! come, [`arrivals`] is another number and the app gets a [`super::ReadDone`].
//! The points that a view shows stay with it ([`super::PlacedCloud`]), and the
//! others as far as POINTCLOUDCACHESIZE goes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use rustc_hash::FxHashMap;

use super::las::parts::{Levels, Rest};
use super::{classes, next_id, panic_text, CloudPoints, ReadDone};

/// The bytes that a point takes here.
const POINT: usize = std::mem::size_of::<[f64; 3]>() + 5;

/// The points of a place that are not in the cloud, as one of their own.
#[derive(Debug)]
pub struct Detail {
    pub cloud: CloudPoints,
    levels: Levels,
}

impl Detail {
    fn new(rest: Rest) -> Self {
        let cloud = CloudPoints {
            id: next_id(),
            has_rgb: !rest.colors.is_empty(),
            has_intensity: !rest.intensity.is_empty(),
            classes: (!rest.classes.is_empty()).then(|| classes::Classes::new(rest.classes)),
            positions: rest.positions,
            colors: rest.colors,
            intensity: rest.intensity,
            ..Default::default()
        };
        Self {
            cloud,
            levels: rest.levels,
        }
    }
}

/// The points of a place, as many levels of them as were read.
struct Held {
    points: Arc<Detail>,
    levels: u32,
    /// When a view had them last: larger than for those before.
    used: u64,
}

/// What a view waits for: some places, of which it `needs` so many levels to
/// be full. More of them are read, for when it comes closer.
#[derive(Clone)]
struct Wish {
    view: u64,
    places: Vec<u32>,
    needs: u32,
    levels: u32,
    /// The bytes that the points of all the views may take.
    room: usize,
}

/// The points read from a file for the views on its cloud.
struct File {
    /// Tells it from another one of the same path, for the worker of each.
    serial: u64,
    /// The cloud they go with.
    cloud: u64,
    held: FxHashMap<u32, Held>,
    /// The last wish of each view that is not being read. The last of all is
    /// the next one.
    waiting: Vec<Wish>,
    /// The one that is being read, and what tells the worker to leave it.
    reading: Option<(Wish, Arc<AtomicBool>)>,
    working: bool,
    /// What has come for a view that has not taken it yet.
    fresh: FxHashMap<u64, Vec<Arc<Detail>>>,
}

impl File {
    fn new(cloud: u64) -> Self {
        Self {
            serial: next_id(),
            cloud,
            held: FxHashMap::default(),
            waiting: Vec::new(),
            reading: None,
            working: false,
            fresh: FxHashMap::default(),
        }
    }

    /// Takes a wish instead of the last one of its view, and leaves the reading
    /// of that one. True when a worker has to start.
    fn ask(&mut self, wish: Wish) -> bool {
        if let Some((now, stop)) = &self.reading {
            let comes = |place| now.places.contains(place) && now.levels >= wish.needs;
            if !stop.load(Ordering::Relaxed) && wish.places.iter().all(comes) {
                return false;
            }
            if now.view == wish.view {
                stop.store(true, Ordering::Relaxed);
            }
        }
        self.waiting.retain(|other| other.view != wish.view);
        self.waiting.push(wish);
        !std::mem::replace(&mut self.working, true)
    }

    /// The next wish for the worker of `serial`, which ends without one.
    fn next(&mut self, serial: u64) -> Option<(Wish, Arc<AtomicBool>)> {
        if self.serial != serial {
            return None;
        }
        self.reading = self.waiting.pop().map(|wish| (wish, Arc::default()));
        self.working = self.reading.is_some();
        self.reading.clone()
    }

    fn hold(&mut self, wish: &Wish, read: Vec<Rest>) {
        let mut fresh = Vec::new();
        for (place, rest) in wish.places.iter().zip(read) {
            let held = Held {
                points: Arc::new(Detail::new(rest)),
                levels: wish.levels,
                used: next_id(),
            };
            fresh.push(Arc::clone(&held.points));
            self.held.insert(*place, held);
        }
        self.fresh.insert(wish.view, fresh);
    }

    fn leave(&self) {
        if let Some((_, stop)) = &self.reading {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

type ByPath = FxHashMap<PathBuf, File>;

#[derive(Default)]
struct Files {
    by_path: ByPath,
    arrivals: u64,
}

fn files() -> MutexGuard<'static, Files> {
    static FILES: OnceLock<Mutex<Files>> = OnceLock::new();
    FILES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Another number each time that points have come for some view, which has to
/// be placed again for them.
pub fn arrivals() -> u64 {
    files().arrivals
}

/// The points of these places that `view` has besides those of the cloud, each
/// with how many of them it has room for: `needs` levels. What is missing is
/// read, as far as the views have `room` for it, in bytes.
pub(super) fn of(
    path: &Path,
    cloud: &Arc<CloudPoints>,
    view: u64,
    places: Vec<u32>,
    needs: u32,
    room: usize,
) -> Vec<(Arc<Detail>, usize)> {
    let fit = cloud
        .parts
        .as_ref()
        .map_or(0, |parts| parts.levels_within(&places, room / POINT));
    let needs = needs.min(fit);
    if needs == 0 {
        return Vec::new();
    }
    let mut files = files();
    let file = files.by_path.entry(path.to_path_buf());
    let file = file.or_insert_with(|| File::new(cloud.id));
    if file.cloud != cloud.id {
        file.leave();
        *file = File::new(cloud.id);
    }
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for place in places {
        let held = file.held.get_mut(&place);
        if held.as_ref().is_none_or(|held| held.levels < needs) {
            missing.push(place);
        }
        if let Some(held) = held {
            held.used = next_id();
            found.push((Arc::clone(&held.points), held.points.levels.up_to(needs)));
        }
    }
    file.fresh.remove(&view);
    let wish = Wish {
        view,
        places: missing,
        needs,
        levels: fit.min(needs * 2 + 1),
        room,
    };
    if !wish.places.is_empty() && file.ask(wish) {
        let (serial, path, cloud) = (file.serial, path.to_path_buf(), Arc::clone(cloud));
        let worker = std::thread::Builder::new().name("ocs-point-cloud-detail".into());
        file.working = worker.spawn(move || work(serial, &path, &cloud)).is_ok();
    }
    found
}

/// Reads what the views on a cloud wait for, until none does.
fn work(serial: u64, path: &Path, cloud: &CloudPoints) {
    let next = || files().by_path.get_mut(path)?.next(serial);
    while let Some((wish, stop)) = next() {
        let read = || read(path, cloud, &wish.places, wish.levels, &stop);
        let read = || crate::par::background(read);
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read));
        let (read, failure) = match read {
            Ok(Ok(Some(read))) => (read, None),
            Ok(Ok(None)) => continue,
            // Nothing is there for the views to have, or they would ask again.
            Ok(Err(why)) => (Vec::new(), Some(why.to_string())),
            Err(why) => (Vec::new(), Some(panic_text(why.as_ref()))),
        };
        let nothing = std::iter::repeat_with(Rest::default);
        let read = read
            .into_iter()
            .chain(nothing)
            .take(wish.places.len())
            .collect();
        let mut files = files();
        let file = files.by_path.get_mut(path);
        let Some(file) = file.filter(|file| file.serial == serial) else {
            return;
        };
        file.hold(&wish, read);
        trim(&mut files.by_path, wish.room);
        files.arrivals += 1;
        drop(files);
        super::tell(ReadDone {
            path: path.to_path_buf(),
            failure,
            detail: true,
        });
    }
}

/// The first `levels` of these places that `cloud` left out of the file. `None`
/// when it is told to stop, or when the file is another now: its cloud is read
/// again first.
fn read(
    path: &Path,
    cloud: &CloudPoints,
    places: &[u32],
    levels: u32,
    stop: &AtomicBool,
) -> std::io::Result<Option<Vec<Rest>>> {
    let mut file = std::fs::File::open(path)?;
    let Some(parts) = cloud.parts.as_ref().filter(|_| {
        let modified = file.metadata().and_then(|m| m.modified()).ok();
        modified == cloud.modified
    }) else {
        return Ok(None);
    };
    parts.read(&mut file, places, levels, stop)
}

/// Gives all the points that `cloud` left out of the file in the places whose
/// box `reaches` where it has to, as a cloud for each place. `None` once `stop`
/// is set, and false when they cannot be read.
pub(super) fn each(
    path: &Path,
    cloud: &CloudPoints,
    reaches: impl Fn([[f64; 3]; 2]) -> bool,
    stop: &AtomicBool,
    mut visit: impl FnMut(&CloudPoints),
) -> Option<bool> {
    let Some(parts) = &cloud.parts else {
        return Some(false);
    };
    let levels = parts.levels();
    // Some at a time, as they take room.
    let some = (10_000_000 / (super::CHUNK_POINTS * levels as usize)).max(1);
    for places in parts.places(reaches).chunks(some) {
        let read = read(path, cloud, places, levels, stop);
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(Some(read)) = read else {
            return Some(false);
        };
        read.into_iter()
            .for_each(|rest| visit(&Detail::new(rest).cloud));
    }
    Some(true)
}

/// Lets go of what no view shows, the longest unused first, until the rest
/// takes no more than `room`.
fn trim(files: &mut ByPath, room: usize) {
    let bytes = |held: &Held| held.points.cloud.positions.len() * POINT;
    let mut taken: usize = files
        .values()
        .flat_map(|file| file.held.values())
        .map(bytes)
        .sum();
    let mut unused = Vec::new();
    for (path, file) in files.iter() {
        for (place, held) in &file.held {
            if Arc::strong_count(&held.points) == 1 {
                unused.push((held.used, bytes(held), path.clone(), *place));
            }
        }
    }
    unused.sort_unstable();
    for (_, bytes, path, place) in unused {
        if taken <= room {
            return;
        }
        if let Some(file) = files.get_mut(&path) {
            file.held.remove(&place);
            taken -= bytes;
        }
    }
}

/// Lets go of the points of the files for which `keep` is false.
pub(super) fn release_unreferenced(keep: impl Fn(&Path) -> bool) {
    files().by_path.retain(|path, file| {
        let keep = keep(path);
        if !keep {
            file.leave();
        }
        keep
    });
}

/// Waits until the points that the views asked for have come, and gives the
/// [`arrivals`] then. For a picture that is drawn once, and not again for them.
#[cfg(not(target_arch = "wasm32"))]
pub fn settle() -> u64 {
    while files().by_path.values().any(|file| file.working) {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    arrivals()
}

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;
