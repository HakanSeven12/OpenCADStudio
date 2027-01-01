pub use crate::entities::point_cloud::{definition, resolve_source};
pub use crate::entities::point_cloud::{keep_sources, register_source, OfDrawing};
// Point cloud scans drawn as points: the scan or LAS files a PointCloudEx entity
// names are decoded once per file version, and the points it shows (placed
// in the drawing, crops applied, coloured) are kept per placement so a
// re-tessellate or a new render set reuses them.

pub mod classes;
pub mod detail;
pub mod las;
pub mod measured;
mod rcp;
mod rcs;

use document::entities::{PointCloudExCrop, PointCloudExData};
use document::objects::{ClassObjectData, ObjectType};
use document::types::{Transform, Vector3};
use document::{Document, Handle};
use crate::par::prelude::*;
use rustc_hash::FxHashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::SystemTime;

/// A scan file's points, in the file's own coordinates (the frame a
/// PointCloudEx places with its origin and axes).
#[derive(Default)]
pub struct CloudPoints {
    /// Unique per decoded file version: keys the placed point sets.
    id: u64,
    pub positions: Vec<[f64; 3]>,
    pub colors: Vec<[u8; 3]>,
    pub intensity: Vec<u8>,
    /// Unit normals in the file's frame (empty without normals, zero for a scan
    /// without them among scans that have them).
    pub normals: Vec<[f32; 3]>,
    pub has_rgb: bool,
    pub has_intensity: bool,
    pub has_normals: bool,
    /// Scans read (one for a scan file).
    pub scans: usize,
    /// Each scan's name (its file stem) and its points' index range.
    pub scan_ranges: Vec<ScanRange>,
    /// A project's preview picture (JPEG).
    pub preview: Option<Vec<u8>>,
    /// Bounds from the scans' headers, placed like their points: the
    /// extents a definition records.
    pub bounds: Option<[[f64; 3]; 2]>,
    /// The scans' octree nodes, placed (edges scaled), each with its
    /// points' range.
    pub nodes: Vec<OctreeNode>,
    /// Runs of neighbouring points with their bounds, in the file's frame:
    /// what a view tests to give its points more of the budget (#4705).
    pub chunks: Vec<Chunk>,
    /// The class of every point as its file has them; [`classes::of`] gives
    /// those the cloud shows.
    pub classes: Option<classes::Classes>,
    /// The points its file holds, and one of every how many is here.
    pub total: u64,
    pub step: u64,
    /// How the others are read, for the views close to them ([`detail`]).
    pub parts: Option<las::parts::Parts>,
    /// The coordinate system its file says it is in.
    pub crs: Option<las::Crs>,
    /// Its unit as INSUNITS numbers it: scans are in metres, and a LAS file is
    /// in the one it says, 0 when it says none.
    pub unit: i16,
    /// When its file was written, as it was before the read.
    pub modified: Option<SystemTime>,
}

/// A run of points (an octree node's, cut to at most [`CHUNK_POINTS`]) and
/// its bounds.
#[derive(Debug, Clone)]
pub struct Chunk {
    pub range: std::ops::Range<usize>,
    pub bounds: [[f64; 3]; 2],
}

const CHUNK_POINTS: usize = 1 << 15;

/// The chunks of a cloud: its octree nodes (whole scans without them), cut
/// to [`CHUNK_POINTS`].
fn chunks_of(positions: &[[f64; 3]], nodes: &[OctreeNode]) -> Vec<Chunk> {
    let mut runs: Vec<std::ops::Range<usize>> = nodes.iter().map(|n| n.range.clone()).collect();
    let covered = runs.last().map_or(0, |r| r.end);
    if covered < positions.len() {
        runs.push(covered..positions.len());
    }
    let cut = |run: std::ops::Range<usize>| {
        (run.start..run.end).step_by(CHUNK_POINTS).filter_map(move |at| {
            let range = at..(at + CHUNK_POINTS).min(run.end);
            let bounds = bounds_of(positions.get(range.clone())?)?;
            Some(Chunk { range, bounds })
        })
    };
    runs.into_par_iter().flat_map_iter(cut).collect()
}

/// The corners of the box of some points.
fn bounds_of(points: &[[f64; 3]]) -> Option<[[f64; 3]; 2]> {
    let first = *points.first()?;
    Some(points.iter().fold([first, first], |[mut lo, mut hi], p| {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
        [lo, hi]
    }))
}

/// Every n-th kept point in view and out of it, for a budget of `limit`
/// points: out of view a quarter of the budget at most, never denser than
/// over the whole cloud; the rest to the points in view (#4705).
fn view_steps(kept_in: usize, kept_out: usize, limit: usize) -> (usize, usize) {
    let limit = limit.max(1);
    let out_step = if kept_out == 0 {
        1
    } else {
        kept_out
            .div_ceil((limit / 4).max(1))
            .max((kept_in + kept_out).div_ceil(limit))
    };
    let in_step = kept_in
        .div_ceil(limit.saturating_sub(kept_out.div_ceil(out_step)).max(1))
        .max(1);
    (in_step, out_step)
}

/// What a view shows, for view-dependent detail: its centre, its right and
/// up directions (unit) and its half width and height there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewFocus {
    /// Which view it is: what it asks for takes the place of what it asked
    /// for before.
    pub view: u64,
    pub center: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub half: [f64; 2],
}

/// An octree node of a cloud: its points (coarse level first), its cube's
/// edge, its level count and each level's occupied cells.
#[derive(Debug, Clone)]
pub struct OctreeNode {
    pub range: std::ops::Range<usize>,
    pub edge: f64,
    pub levels: u32,
    pub cells: [u32; 32],
}

impl OctreeNode {
    /// The edge of its finest cells: every point at this distance.
    pub fn spacing(&self) -> f64 {
        self.edge / f64::from(1u32 << self.levels.saturating_sub(1).min(31))
    }

    /// How many of its points (taken coarse first) leave about `d` between
    /// points: the occupied cells of the level whose cell edge is `d`,
    /// between levels on a log scale, at least one.
    // ponytail: fitted to one scan (0.04 level shift; within 5 % of the
    // reference from 1.4 to 45 times the finest spacing); swap in its rule
    // once known.
    pub fn kept(&self, d: f64) -> usize {
        let n = self.range.len();
        if n == 0 || d <= self.spacing() * (1.0 + 1e-9) {
            return n;
        }
        let at = |level: i64| -> f64 {
            if level >= i64::from(self.levels) - 1 {
                n as f64
            } else if level < 0 {
                1.0
            } else {
                f64::from(self.cells[level as usize].max(1))
            }
        };
        let x = (self.edge / d).log2() + 0.04;
        let (lo, f) = (x.floor(), x - x.floor());
        let v = (at(lo as i64).ln() * (1.0 - f) + at(lo as i64 + 1).ln() * f).exp();
        (v.round() as usize).clamp(1, n)
    }

    /// Whether [`Self::kept`] keeps the point at a place of the node: whole
    /// levels, and the rest all along the next one. Its first points would be
    /// all on one side of the node, where a level comes by place.
    pub fn thinned(&self, d: f64) -> impl Fn(usize) -> bool {
        let kept = self.kept(d);
        let levels = self.levels.saturating_sub(1).min(32) as usize;
        let ends = self.cells[..levels].iter().map(|cells| *cells as usize);
        let whole = ends.clone().filter(|end| *end <= kept).max().unwrap_or(0);
        let next = ends.filter(|end| *end > kept).min();
        let next = next.unwrap_or(self.range.len());
        let (some, all) = (kept - whole, next - whole);
        move |place| {
            let share = |along: usize| along * some / all;
            place < whole || place < next && share(place - whole + 1) > share(place - whole)
        }
    }
}

impl ViewFocus {
    /// Whether the view shows some of a box: its `corners`, placed, reach into
    /// the view's rectangle (any depth).
    fn reaches(&self, corners: impl Iterator<Item = Vector3>) -> bool {
        let mut span = [[f64::MAX, f64::MIN]; 2];
        for w in corners {
            let d = [w.x - self.center[0], w.y - self.center[1], w.z - self.center[2]];
            for (axis, s) in [self.right, self.up].iter().zip(&mut span) {
                let t = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
                s[0] = s[0].min(t);
                s[1] = s[1].max(t);
            }
        }
        span.iter().zip(self.half).all(|(s, half)| s[0] <= half && s[1] >= -half)
    }
}

impl CloudPoints {
    /// The cloud from above, no larger than `most`: the width of the picture,
    /// its height and its RGBA. A place has its highest point, in the colour
    /// of the file, else in the grey of its intensity or its height, and a
    /// place without points is clear. A cloud with few points for that size
    /// gets a smaller picture, not one full of holes.
    pub fn from_above(&self, most: [u32; 2]) -> Option<(u32, u32, Vec<u8>)> {
        let [lo, hi] = self.bounds?;
        let sides = [0, 1].map(|k| (hi[k] - lo[k]).max(1e-6));
        let every = self.positions.len().div_ceil(2_000_000).max(1);
        // Four points a pixel leave it empty once in fifty times.
        let pixels = (self.positions.len() / every) as f64 / 4.0;
        let scale = (f64::from(most[0]) / sides[0])
            .min(f64::from(most[1]) / sides[1])
            .min((pixels / (sides[0] * sides[1])).sqrt());
        let [width, height] = sides.map(|side| (side * scale).round().max(1.0) as usize);
        let mut top = vec![f64::NEG_INFINITY; width * height];
        let mut rgba = vec![0; width * height * 4];
        for k in (0..self.positions.len()).step_by(every) {
            let [x, y, z] = self.positions[k];
            let column = (((x - lo[0]) * scale) as usize).min(width - 1);
            let row = (((hi[1] - y) * scale) as usize).min(height - 1);
            let at = row * width + column;
            if z <= top[at] {
                continue;
            }
            top[at] = z;
            let [r, g, b] = self.colors.get(k).copied().unwrap_or_else(|| {
                let up = (z - lo[2]) / (hi[2] - lo[2]).max(1e-6);
                let grey = (up * 191.0 + 64.0) as u8;
                [self.intensity.get(k).copied().unwrap_or(grey); 3]
            });
            rgba[at * 4..][..4].copy_from_slice(&[r, g, b, 255]);
        }
        Some((width as u32, height as u32, rgba))
    }
}

/// Short: a message that carries a cloud prints its size, not its points.
impl std::fmt::Debug for CloudPoints {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudPoints")
            .field("scans", &self.scans)
            .field("points", &self.positions.len())
            .finish_non_exhaustive()
    }
}

/// Per-cache byte budget for decoded scan clouds. Every distinct scan file a
/// drawing references decodes to a full point set that would otherwise stay
/// resident for the whole process lifetime; past the budget the least recently
/// used clouds are dropped and re-decoded on demand. Tunable with
/// `OCS_POINTCLOUD_CACHE_MB`. The clouds that an open drawing shows are held
/// outside this budget until no open drawing refers to their file
/// ([`HeldClouds`]).
fn point_cloud_cache_budget_bytes() -> usize {
    const DEFAULT_MIB: usize = 64;
    std::env::var("OCS_POINTCLOUD_CACHE_MB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_MIB)
        .saturating_mul(1024 * 1024)
}

/// Bytes a cached cloud retains: its point arrays dominate. Per-entry Arc,
/// hash-table and per-scan string overhead is left uncharged.
fn cloud_cost(path: &Path, cloud: &Option<Arc<CloudPoints>>) -> usize {
    let arrays = cloud.as_ref().map_or(0, |cloud| {
        cloud.positions.capacity() * std::mem::size_of::<[f64; 3]>()
            + cloud.colors.capacity() * std::mem::size_of::<[u8; 3]>()
            + cloud.intensity.capacity()
            + cloud.normals.capacity() * std::mem::size_of::<[f32; 3]>()
            + cloud.scan_ranges.capacity() * std::mem::size_of::<ScanRange>()
            + cloud.classes.as_ref().map_or(0, |classes| classes.values.capacity())
            + cloud
                .preview
                .as_ref()
                .map_or(0, |preview| preview.capacity())
    });
    arrays + std::mem::size_of::<CloudPoints>() + path.as_os_str().len()
}

type CloudCache =
    super::pdf_raster::BudgetedRasterCache<PathBuf, (SystemTime, Option<Arc<CloudPoints>>)>;

/// The decoded clouds. The lock is held only to look up or to insert, never
/// during a decode: a read on a worker does not make the UI thread wait, and
/// a decode that panics does not poison the cache.
fn cloud_cache() -> std::sync::MutexGuard<'static, CloudCache> {
    static CACHE: OnceLock<Mutex<CloudCache>> = OnceLock::new();
    CACHE
        .get_or_init(|| Mutex::new(CloudCache::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The clouds that the drawing reads (see [`cached`]) keep, outside the
/// budget of the cache. The budget drops the least recently used clouds
/// and reads them again on demand; a read on a worker cannot do that on
/// each frame, so a cloud that a drawing shows stays here until no open
/// drawing refers to its file ([`release_unreferenced`]).
type HeldClouds = std::collections::HashMap<PathBuf, (SystemTime, Arc<CloudPoints>)>;

fn held_clouds() -> std::sync::MutexGuard<'static, HeldClouds> {
    static HELD: OnceLock<Mutex<HeldClouds>> = OnceLock::new();
    HELD.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What the cache or the held clouds have for `path` at `modified`, without
/// a read: `Some(None)` for a file that failed.
fn lookup(path: &Path, modified: SystemTime) -> Option<Option<Arc<CloudPoints>>> {
    let key = path.to_path_buf();
    {
        let mut cache = cloud_cache();
        if let Some((stamp, cloud)) = cache.get(&key) {
            if stamp == modified {
                return Some(cloud);
            }
            cache.pop(&key);
        }
    }
    let mut held = held_clouds();
    match held.get(path) {
        Some((stamp, cloud)) if *stamp == modified => Some(Some(Arc::clone(cloud))),
        Some(_) => {
            held.remove(path);
            None
        }
        None => None,
    }
}

/// Scan points by file path and modification time. A file that fails to
/// decode is remembered too, so it is not re-read on every tessellate.
/// This reads the file when the cache does not have it: call it off the UI
/// thread. The drawing uses [`cached`], which never reads.
pub fn load(path: &Path) -> Option<Arc<CloudPoints>> {
    let modified = modified_time(path)?;
    match lookup(path, modified) {
        Some(None) if stopped_reads().contains_key(path) => {}
        Some(hit) => return hit,
        None => {}
    }
    decode_and_cache(path, modified)
}

/// The other end of a [`PendingRead`]: takes what the read gave.
pub type CloudSender = iced::futures::channel::oneshot::Sender<Option<Arc<CloudPoints>>>;

/// The read of a cloud that a command started before it knows where the cloud
/// goes, so that the attach does not read the file again. The cloud is let go
/// with the command.
#[derive(Clone, Debug)]
pub struct PendingRead(
    iced::futures::future::Shared<iced::futures::channel::oneshot::Receiver<Option<Arc<CloudPoints>>>>,
);

impl PendingRead {
    pub fn new() -> (CloudSender, Self) {
        use iced::futures::FutureExt;
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        (sender, Self(receiver.shared()))
    }

    /// A read that has ended with `cloud`.
    pub fn ended(cloud: Arc<CloudPoints>) -> Self {
        let (sender, read) = Self::new();
        let _ = sender.send(Some(cloud));
        read
    }

    /// The cloud when the read has ended; None when it gave none or the file
    /// in `path` has changed since. It waits as a future, never on a worker: the
    /// read needs the workers itself.
    pub async fn cloud(self, path: PathBuf) -> Option<Arc<CloudPoints>> {
        let cloud = self.0.await.ok()??;
        let modified = modified_time(&path);
        (cloud.modified == modified).then_some(cloud)
    }
}

/// Why a cloud has no points.
#[derive(Debug, PartialEq)]
enum Unread {
    /// Its file is not found or not one that can be read.
    Invalid,
    /// This scan of it stopped halfway, on a disk or network error.
    Stopped(PathBuf),
}

/// The clouds whose last read stopped halfway, each with the scan where it
/// did. The drawing does not ask for them again; [`load`] does.
fn stopped_reads() -> std::sync::MutexGuard<'static, FxHashMap<PathBuf, PathBuf>> {
    static STOPPED: OnceLock<Mutex<FxHashMap<PathBuf, PathBuf>>> = OnceLock::new();
    STOPPED
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What to tell the user when the last read of the cloud in `path` stopped
/// halfway: the scan file that could not be read to its end.
pub fn stopped_read(path: &Path) -> Option<String> {
    let scan = stopped_reads().get(path)?.display().to_string();
    Some(format!("reading {scan} stopped before its end"))
}

fn decode_and_cache(path: &Path, modified: SystemTime) -> Option<Arc<CloudPoints>> {
    let started = crate::perf::enabled().then(iced::time::Instant::now);
    let modified_then = Some(modified);
    // Off the pool of the UI thread, whose drawing would wait for the read.
    let read = crate::par::background(|| decode(path));
    if let Err(Unread::Stopped(scan)) = &read {
        stopped_reads().insert(path.to_path_buf(), scan.clone());
    } else {
        stopped_reads().remove(path);
    }
    let cloud = read.ok().map(|cloud| Arc::new(CloudPoints { modified: modified_then, ..cloud }));
    crate::perf::record(format_args!(
        "[perf] point-cloud-load {:>7.1}ms points={} {}",
        crate::perf::elapsed_ms(started),
        cloud.as_ref().map_or(0, |cloud| cloud.positions.len()),
        path.display(),
    ));
    let budget = point_cloud_cache_budget_bytes();
    let cost = cloud_cost(path, &cloud);
    if cost <= budget {
        cloud_cache().insert_with_budget(
            path.to_path_buf(),
            (modified, cloud.clone()),
            cost,
            budget,
        );
    }
    cloud
}

/// The cloud of a scan file for the drawing, without a read on this
/// thread: what the cache or the held clouds have. When they do not have
/// the file, a worker reads it ([`read_results`] tells the app when the
/// read ends) and this gives None until then: the drawing shows the
/// cloud's extents box, as for a file that is not found.
pub fn cached(path: &Path) -> Option<Arc<CloudPoints>> {
    #[cfg(target_arch = "wasm32")]
    {
        // No threads: the web build reads in place, as before.
        load(path)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let modified = modified_time(path)?;
        if let Some(hit) = lookup(path, modified) {
            return hit;
        }
        request(path.to_path_buf());
        None
    }
}

/// Waits until no read of `path` that [`cached`] started runs, for what shows the
/// drawing once and has no later frame, as a plot.
#[cfg(not(target_arch = "wasm32"))]
pub fn wait_for_read(path: &Path) {
    while reads_running().contains(path) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The end of a read that [`cached`] started: the file, and why it has no
/// points if the reader panicked or stopped halfway.
#[derive(Debug, Clone)]
pub struct ReadDone {
    pub path: PathBuf,
    pub failure: Option<String>,
    /// It was of the points for some close view ([`detail`]).
    pub detail: bool,
}

fn tell(done: ReadDone) {
    if let Some(listener) = read_listener().as_ref() {
        let _ = listener.unbounded_send(done);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn reads_running() -> std::sync::MutexGuard<'static, std::collections::HashSet<PathBuf>> {
    static RUNNING: OnceLock<Mutex<std::collections::HashSet<PathBuf>>> = OnceLock::new();
    RUNNING
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

type ReadSender = iced::futures::channel::mpsc::UnboundedSender<ReadDone>;

fn read_listener() -> std::sync::MutexGuard<'static, Option<ReadSender>> {
    static LISTENER: Mutex<Option<ReadSender>> = Mutex::new(None);
    LISTENER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The ends of the reads that [`cached`] starts, for a subscription of the
/// app. The last stream made gets them.
pub fn read_results() -> impl iced::futures::Stream<Item = ReadDone> + Send + 'static {
    let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
    *read_listener() = Some(sender);
    receiver
}

/// Reads `path` on a worker thread, once while a read of it runs. The
/// result goes to the held clouds; a panic is remembered as a failure, so
/// the drawing does not ask again for the same file version.
#[cfg(not(target_arch = "wasm32"))]
fn request(path: PathBuf) {
    request_with(path, read_and_hold);
}

#[cfg(not(target_arch = "wasm32"))]
fn request_with(path: PathBuf, reader: fn(&Path)) {
    if !reads_running().insert(path.clone()) {
        return;
    }
    let worker_path = path.clone();
    let spawned = std::thread::Builder::new()
        .name("ocs-point-cloud-read".into())
        .spawn(move || {
            let path = worker_path;
            let failure = std::panic::catch_unwind(|| reader(&path))
                .err()
                .map(|payload| {
                    remember_failure(&path);
                    panic_text(payload.as_ref())
                })
                .or_else(|| stopped_read(&path));
            reads_running().remove(&path);
            tell(ReadDone { path, failure, detail: false });
        });
    if spawned.is_err() {
        reads_running().remove(&path);
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// The worker's read: through the cache, then held for the drawing.
fn read_and_hold(path: &Path) {
    let Some(modified) = modified_time(path) else {
        return;
    };
    let cloud = match lookup(path, modified) {
        Some(hit) => hit,
        None => decode_and_cache(path, modified),
    };
    if let Some(cloud) = cloud {
        held_clouds().insert(path.to_path_buf(), (modified, cloud));
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// A file version whose read panicked: remembered as a file that failed.
fn remember_failure(path: &Path) {
    if let Some(modified) = modified_time(path) {
        let cost = cloud_cost(path, &None);
        cloud_cache().insert_with_budget(
            path.to_path_buf(),
            (modified, None),
            cost,
            point_cloud_cache_budget_bytes(),
        );
    }
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "the reader stopped".to_string())
}

/// Keeps a cloud read from `path` for the drawing that now shows it, so that it
/// does not read the file again.
pub fn hold(path: &Path, cloud: &Arc<CloudPoints>) {
    if let Some(modified) = cloud.modified {
        held_clouds().insert(path.to_path_buf(), (modified, Arc::clone(cloud)));
    }
}

/// Lets go of the held cloud of `path`.
pub fn release(path: &Path) {
    held_clouds().remove(path);
    detail::release_unreferenced(|other| other != path);
}

/// The unit of the cloud in `path` ([`CloudPoints::unit`]), 0 while a LAS file
/// is not read yet.
pub fn unit(path: &Path) -> i16 {
    if is_las(path) {
        cached(path).map_or(0, |cloud| cloud.unit)
    } else {
        6
    }
}

/// Drops the held clouds of the files for which `keep` is false: the app
/// gives the files that its open drawings refer to.
pub fn release_unreferenced(keep: impl Fn(&Path) -> bool) {
    held_clouds().retain(|path, _| keep(path));
    detail::release_unreferenced(&keep);
    measured::release_unreferenced(keep);
}

/// Whether `path` is a LAS file, compressed or not, which holds its points at
/// the coordinates of a survey.
pub fn is_las(path: &Path) -> bool {
    let is = |kind| path.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind));
    is("las") || is("laz")
}

/// When the file `path` was last changed; None when it is not found.
fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The identity of a cloud read now, or of colours, normals or classes found for
/// one: another number each time.
fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The cloud of a LAS file, one scan, with `most` of its points at most.
fn surveyed(path: &Path, most: usize) -> Option<CloudPoints> {
    let read = las::read(&mut std::fs::File::open(path).ok()?, most)?;
    let name = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    Some(CloudPoints {
        id: next_id(),
        has_rgb: !read.colors.is_empty(),
        has_intensity: !read.intensity.is_empty(),
        has_normals: false,
        scans: 1,
        scan_ranges: vec![ScanRange {
            id: name.clone(),
            name,
            range: 0..read.positions.len(),
        }],
        preview: None,
        bounds: Some(read.bounds),
        chunks: chunks_of(&read.positions, &read.nodes),
        nodes: read.nodes,
        classes: (!read.classes.is_empty()).then(|| classes::Classes::new(read.classes)),
        total: read.total,
        step: read.step,
        parts: read.parts,
        unit: read.crs.as_ref().and_then(|crs| crs.unit).unwrap_or(0),
        modified: None,
        crs: read.crs,
        positions: read.positions,
        colors: read.colors,
        intensity: read.intensity,
        normals: Vec::new(),
    })
}

/// Holds the cloud of the LAS file `path` with `most` of its points at most, as
/// one of a larger file is, for the tests of other modules.
#[cfg(any(test, feature = "test-hooks"))]
pub fn test_hold_thinned(path: &Path, most: usize) -> Option<()> {
    let modified = load(path)?.modified;
    cloud_cache().pop(&path.to_path_buf());
    hold(path, &Arc::new(CloudPoints { modified, ..surveyed(path, most)? }));
    Some(())
}

/// [`load`] of a LAS file with `most` of its points at most, for the tests of
/// other modules.
#[cfg(any(test, feature = "test-hooks"))]
pub fn test_surveyed(path: &Path, most: usize) -> Option<Arc<CloudPoints>> {
    surveyed(path, most).map(Arc::new)
}

fn decode(path: &Path) -> Result<CloudPoints, Unread> {
    if is_las(path) {
        return surveyed(path, las::MOST_POINTS).ok_or(Unread::Invalid);
    }
    let (scans, preview) = scans_of(path).ok_or(Unread::Invalid)?;
    points_of(&scans, preview)
}

/// A scan of a cloud without its points: its file, its translation, rotation
/// and scale in the cloud, and its identifier.
type PlacedScan = (PathBuf, rcs::Scan, [[f64; 3]; 3], String);

/// The scans of a project or a scan file that can be read, and the project's
/// preview picture.
fn scans_of(path: &Path) -> Option<(Vec<PlacedScan>, Option<Vec<u8>>)> {
    // A project lists its scans with their own transforms; a scan file
    // carries the same transform in its header.
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rcp"))
    {
        let bytes = std::fs::read(path).ok()?;
        let scans = rcp::scans(&bytes, path)?
            .into_iter()
            .filter_map(|entry| {
                let scan = rcs::open(&entry.path)?;
                // The project's identifier, else the scan file's own.
                let id = if entry.id.is_empty() {
                    scan.id.clone()
                } else {
                    entry.id
                };
                let transform = [entry.translation, entry.rotation, entry.scale];
                Some((entry.path, scan, transform, id))
            })
            .collect();
        return Some((scans, rcp::preview(&bytes)));
    }
    let scan = rcs::open(path)?;
    let transform = [scan.translation, scan.rotation, scan.scale];
    let id = scan.id.clone();
    Some((vec![(path.to_path_buf(), scan, transform, id)], None))
}

/// The cloud of `scans`, whole or not at all.
fn points_of(scans: &[PlacedScan], preview: Option<Vec<u8>>) -> Result<CloudPoints, Unread> {
    let has_rgb = scans.iter().any(|(_, scan, ..)| scan.has_rgb);
    let has_normals = scans.iter().any(|(_, scan, ..)| scan.has_normals);
    let total = scans.iter().map(|(_, scan, ..)| scan.points()).sum();
    let mut positions = vec![[0.0; 3]; total];
    let mut colors = vec![[0; 3]; total];
    let mut intensity = vec![0; total];
    let mut normals = vec![[0.0; 3]; if has_normals { total } else { 0 }];
    let mut bounds = None;
    let mut nodes = Vec::new();
    let mut scan_ranges = Vec::new();
    let mut at = 0;
    for (file, scan, [translation, rotation, scale], id) in scans {
        let rotate = euler(rotation.map(f64::to_radians));
        let place = |p: &[f64; 3]| {
            let s = [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]];
            let r = rotate.map(|row| row[0] * s[0] + row[1] * s[1] + row[2] * s[2]);
            [
                r[0] + translation[0],
                r[1] + translation[1],
                r[2] + translation[2],
            ]
        };
        let turn = |n: [f32; 3]| {
            let r = rotate.map(|row| {
                row[0] * f64::from(n[0]) + row[1] * f64::from(n[1]) + row[2] * f64::from(n[2])
            });
            r.map(|v| v as f32)
        };
        let range = at..at + scan.points();
        for node in &scan.nodes {
            nodes.push(OctreeNode { range: at..at + node.points, edge: node.edge * scale[0].abs(), levels: node.levels, cells: node.cells });
            at += node.points;
        }
        let to = rcs::Points {
            positions: &mut positions[range.clone()],
            colors: &mut colors[range.clone()],
            intensity: &mut intensity[range.clone()],
            normals: if scan.has_normals {
                &mut normals[range.clone()]
            } else {
                &mut []
            },
        };
        scan.read_points(file, to, place, turn)
            .ok_or_else(|| Unread::Stopped(file.clone()))?;
        if has_rgb && !scan.has_rgb {
            // A scan without colours among coloured ones shows its intensity.
            for i in range.clone() {
                colors[i] = [intensity[i]; 3];
            }
        }
        let name = file
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let id = if id.is_empty() { name.clone() } else { id.clone() };
        scan_ranges.push(ScanRange { name, id, range });
        let [lo, hi] = scan.bounds;
        for corner in 0..8 {
            let p = place(&[
                if corner & 1 == 0 { lo[0] } else { hi[0] },
                if corner & 2 == 0 { lo[1] } else { hi[1] },
                if corner & 4 == 0 { lo[2] } else { hi[2] },
            ]);
            let [min, max] = bounds.get_or_insert([p, p]);
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
    }
    Ok(CloudPoints {
        id: next_id(),
        chunks: chunks_of(&positions, &nodes),
        positions,
        colors,
        intensity,
        normals,
        has_rgb,
        has_intensity: scans.iter().any(|(_, scan, ..)| scan.has_intensity),
        has_normals,
        scans: scans.len(),
        scan_ranges,
        preview,
        bounds,
        nodes,
        classes: None,
        total: total as u64,
        step: 1,
        parts: None,
        crs: None,
        unit: 6,
        modified: None,
    })
}

/// Rotation matrix of a scan's rotation angles (radians here; projects and
/// scan headers store degrees), applied about X, then Y, then Z — the
/// reference's extents of rotated scans match this order.
fn euler([x, y, z]: [f64; 3]) -> [[f64; 3]; 3] {
    let (sx, cx) = x.sin_cos();
    let (sy, cy) = y.sin_cos();
    let (sz, cz) = z.sin_cos();
    [
        [cy * cz, sx * sy * cz - cx * sz, cx * sy * cz + sx * sz],
        [cy * sz, sx * sy * sz + cx * cz, cx * sy * sz - sx * cz],
        [-sy, sx * cy, cx * cy],
    ]
}

/// One drawn point: position as two f32 (high + low, like every other
/// renderer vertex), its colour and its world normal (zero without normals;
/// lit only then).
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PointInstance {
    pub pos: [f32; 3],
    pub pos_low: [f32; 3],
    pub color: [u8; 4],
    /// The normal, and in the fourth place the bits of the point's class,
    /// which the shader does not read.
    pub normal: [i8; 4],
}

/// The points one cloud shows, placed in the drawing.
#[derive(Debug, Default)]
pub struct PlacedCloud {
    /// Identity of the source file version, placement and crops: equal keys
    /// hold equal points, so GPU buffers are reused by key.
    pub key: u64,
    pub instances: Vec<PointInstance>,
    /// The points it has besides those of the cloud, held while it is shown.
    pub details: Vec<Arc<detail::Detail>>,
    /// Whether its points have classes.
    pub classed: bool,
    /// The points by place, for object snap, and whether they are being sorted.
    pub cells: OnceLock<crate::scene::cloud_snap::Cells>,
    pub sorting: std::sync::atomic::AtomicBool,
}

/// Every cloud a view shows, with the POINTCLOUDPOINTSIZE they draw at.
#[derive(Debug, Default)]
pub struct PointCloudSet {
    pub point_size: f32,
    pub clouds: Vec<Arc<PlacedCloud>>,
    /// The cloud objects drawn, for their place in the draw order.
    pub entities: Vec<Handle>,
}

/// POINTCLOUDPOINTSIZE in pixels (1–10, default 2).
pub fn point_size(document: &Document) -> f32 {
    crate::entities::drawing_vars::drawing_variable(document, "POINTCLOUDPOINTSIZE")
        .and_then(|v| v.trim().parse::<i16>().ok())
        .unwrap_or(2)
        .clamp(1, 10) as f32
}

/// Whether the drawing defines any point cloud, so drawings without one
/// skip the render walk.
pub fn any_definition(document: &Document) -> bool {
    document.objects.values().any(|object| {
        matches!(
            object,
            ObjectType::ClassObject(object)
                if matches!(object.data, ClassObjectData::PointCloudDefinitionEx(_)
                    | ClassObjectData::PointCloudDefinition(_))
        )
    })
}

/// One scan's points in a cloud: its name (the file's), its identifier and
/// its index range.
#[derive(Debug, Clone)]
pub struct ScanRange {
    pub name: String,
    pub id: String,
    pub range: std::ops::Range<usize>,
}

/// Stands in a hidden list for the cloud's unassigned points (region 0),
/// which are every point of a cloud without regions.
pub const UNASSIGNED_OFF: &str = "*UNASSIGNED";

/// What a cloud turns off: the identifiers of its hidden scans, and
/// [`UNASSIGNED_OFF`] when its unassigned points are hidden.
pub fn hidden(data: &PointCloudExData) -> Vec<String> {
    let mut hidden = data.hidden_scans.clone();
    if data.hidden_regions.contains(&0) {
        hidden.push(UNASSIGNED_OFF.to_string());
    }
    hidden
}

/// Whether a cloud draws none of its points: its file is not found, or its
/// unassigned points or every scan are turned off.
pub fn shows_no_points(document: &Document, data: &PointCloudExData) -> bool {
    let Some(cloud) = resolve_source(document, data).and_then(|path| cached(&path)) else {
        return true;
    };
    data.hidden_regions.contains(&0)
        || (!cloud.scan_ranges.is_empty()
            && cloud
                .scan_ranges
                .iter()
                .all(|s| data.hidden_scans.contains(&s.id)))
}

/// Where a cloud's file frame lands in the drawing: its origin and axes,
/// then `transform` (a block instance).
fn frame_of(data: &PointCloudExData, transform: Option<&Transform>) -> (Vector3, [Vector3; 3]) {
    let mut origin = data.ucs_origin;
    let mut axes = [
        data.ucs_x_direction,
        data.ucs_y_direction,
        data.ucs_z_direction,
    ];
    if let Some(transform) = transform {
        let placed = transform.apply(origin);
        axes = axes.map(|axis| transform.apply(origin + axis) - placed);
        origin = placed;
    }
    (origin, axes)
}

/// The crops a cloud is shown through: none while cropping is off, and only
/// those with an outline.
fn crops_of(data: &PointCloudExData) -> Vec<&PointCloudExCrop> {
    if !data.show_cropping {
        return Vec::new();
    }
    data.croppings
        .iter()
        .filter(|crop| match crop.crop_type {
            1 | 2 => crop.points.len() >= 3,
            3 => crop.points.len() >= 2,
            _ => false,
        })
        .collect()
}

/// The points the `hidden` scans leave out, as index ranges: all of them
/// when the unassigned points are hidden.
fn skipped_of(cloud: &CloudPoints, hidden: &[String]) -> Vec<std::ops::Range<usize>> {
    if hidden.iter().any(|h| h == UNASSIGNED_OFF) {
        std::iter::once(0..cloud.positions.len()).collect()
    } else {
        cloud
            .scan_ranges
            .iter()
            .filter(|s| hidden.contains(&s.id))
            .map(|s| s.range.clone())
            .collect()
    }
}

/// What was found for the points of a cloud where it lies ([`measured`]), as
/// far as its colouring shows it.
#[derive(Default)]
struct Measured {
    colours: Option<measured::Colours>,
    normals: Option<measured::Normals>,
}

impl Measured {
    fn of(source: &Path, cloud: &CloudPoints, lie: measured::Lie, stylization: i16) -> Self {
        let points = cloud.positions.len();
        let colours = measured::colours_of(source, lie, points).filter(|c| c.over == stylization);
        let by_normal = colours.is_none() && stylization == 3 && cloud.normals.is_empty();
        Self { normals: by_normal.then(|| measured::normals_of(source, lie, points)).flatten(), colours }
    }

    /// Tells one set from another, for the key of the placed points.
    fn generations(&self) -> [u64; 2] {
        [self.colours.as_ref().map_or(0, |c| c.generation), self.normals.as_ref().map_or(0, |n| n.generation)]
    }
}

/// Whether the points that a cloud left out of its file can be coloured as its
/// own are: what was found here for these is not known of them.
fn known_of_others(cloud: &CloudPoints, style: &Stylization, found: Option<&classes::Classes>, measured: &Measured) -> bool {
    let own = |found: &classes::Classes| cloud.classes.as_ref().is_some_and(|own| own.generation == found.generation);
    let by_class = matches!(style, Stylization::Classes(_));
    measured.colours.is_none() && measured.normals.is_none() && (!by_class || found.is_none_or(own))
}

/// The colour of each point of one cloud as the drawing shows it.
struct Painter<'a> {
    cloud: &'a CloudPoints,
    style: &'a Stylization,
    found: Option<&'a classes::Classes>,
    measured: &'a Measured,
    object_color: [u8; 3],
    axes: [Vector3; 3],
    /// The elevations an elevation ramp runs over, and whether they are a
    /// fixed range (outside it, the out-of-range choice applies).
    low: f64,
    high: f64,
    fixed: bool,
}

impl Painter<'_> {
    fn scan_color(&self, i: usize) -> [u8; 3] {
        let cloud = self.cloud;
        if cloud.has_rgb {
            cloud.colors[i]
        } else if cloud.has_intensity {
            [cloud.intensity[i]; 3]
        } else {
            self.object_color
        }
    }

    /// A value outside a scheme's range takes the end colour, the scan
    /// colour, or is hidden (`None`), as the cloud's out-of-range choice says.
    fn along(&self, colors: &[[u8; 3]], t: f64, gradient: bool, out_of_range: i16, fixed: bool, i: usize) -> Option<[u8; 3]> {
        if fixed && !(0.0..=1.0).contains(&t) {
            return match out_of_range {
                0 => Some(ramp(colors, t, gradient)),
                2 => None,
                _ => Some(self.scan_color(i)),
            };
        }
        Some(ramp(colors, t, gradient))
    }

    /// The colour of point `i`, at world elevation `z`; `None` for a point
    /// its colour scheme hides.
    fn color(&self, i: usize, z: f64) -> Option<[u8; 3]> {
        let cloud = self.cloud;
        if let Some(by) = &self.measured.colours {
            return Some(by.palette[usize::from(by.values[i])]);
        }
        Some(match self.style {
            Stylization::Object(c) => *c,
            Stylization::Normal => match cloud.normals.get(i) {
                Some(n) if *n != [0.0; 3] => {
                    let axes = &self.axes;
                    let w = axes[0] * f64::from(n[0])
                        + axes[1] * f64::from(n[1])
                        + axes[2] * f64::from(n[2]);
                    let w = w / w.length().max(1e-12);
                    [w.x, w.y, w.z].map(|v| ((v + 1.0) * 127.5).round().clamp(0.0, 255.0) as u8)
                }
                _ => match self.measured.normals.as_ref().map(|n| n.values[i]) {
                    Some(n) if n != [0; 3] => n.map(|v| (f64::from(v) + 127.0).round() as u8),
                    _ => self.object_color,
                },
            },
            Stylization::Ramp {
                colors,
                gradient,
                intensity: true,
                range,
                out_of_range,
            } => {
                let percent =
                    f64::from(cloud.intensity.get(i).copied().unwrap_or(0)) * 100.0 / 255.0;
                let (from, to) = (range.0 as f64, range.1 as f64);
                self.along(
                    colors,
                    (percent - from) / (to - from).max(1e-9),
                    *gradient,
                    *out_of_range,
                    true,
                    i,
                )?
            }
            Stylization::Ramp {
                colors,
                gradient,
                out_of_range,
                ..
            } => self.along(
                colors,
                (z - self.low) / (self.high - self.low).max(1e-9),
                *gradient,
                *out_of_range,
                self.fixed,
                i,
            )?,
            Stylization::Classes(_) => match self.found {
                Some(found) => classes::color(found.values[i]),
                None => self.scan_color(i),
            },
            Stylization::Scan => self.scan_color(i),
        })
    }

    /// Point `i`, which lies at `w`, as it is drawn; `None` for a point its
    /// colour scheme hides.
    fn instance(&self, i: usize, w: Vector3) -> Option<PointInstance> {
        let axes = &self.axes;
        let [r, g, b] = self.color(i, w.z)?;
        let color = [r, g, b, 255];
        let pos = [w.x as f32, w.y as f32, w.z as f32];
        let mut normal = self.cloud.normals.get(i).map_or([0; 4], |n| {
            let v =
                axes[0] * f64::from(n[0]) + axes[1] * f64::from(n[1]) + axes[2] * f64::from(n[2]);
            let v = v / v.length().max(1e-12);
            [v.x, v.y, v.z, 0.0].map(|c| (c * 127.0).round() as i8)
        });
        normal[3] = self.found.and_then(|found| found.values.get(i)).map_or(0, |class| *class as i8);
        Some(PointInstance {
            pos,
            pos_low: [
                (w.x - pos[0] as f64) as f32,
                (w.y - pos[1] as f64) as f32,
                (w.z - pos[2] as f64) as f32,
            ],
            color,
            normal,
        })
    }
}

/// The elevations an elevation ramp runs over: the fixed range when one is
/// set, else the cloud's own height, placed by `world`.
fn elevation_range(
    data: &PointCloudExData,
    cloud: &CloudPoints,
    world: impl Fn(&[f64; 3]) -> Vector3 + Sync,
) -> (f64, f64) {
    if data.elevation_apply_to_fixed_range {
        (data.elevation_min, data.elevation_max)
    } else {
        heights(cloud, |p| world(p).z)
    }
}

/// The lowest and the highest point of a cloud, as `height` places them.
fn heights(cloud: &CloudPoints, height: impl Fn(&[f64; 3]) -> f64 + Sync) -> (f64, f64) {
    let none = (f64::MAX, f64::MIN);
    let of = |points: &[[f64; 3]]| {
        points.iter().map(&height).fold(none, |(lo, hi), z| (lo.min(z), hi.max(z)))
    };
    let parts: Vec<_> = cloud.positions.par_chunks(CHUNK_POINTS).map(of).collect();
    parts.into_iter().fold(none, |a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// The value that `document` has for the point cloud setting `name`.
fn shown(document: &Document, name: &str) -> i64 {
    setting(name).map_or(0, |s| setting_value(document, s))
}

/// The points shown: POINTCLOUDDENSITY per cent of POINTCLOUDPOINTMAX,
/// in tenths by POINTCLOUDLOD, every n-th point of a larger cloud. The
/// n counts only the points the crops and scans leave, so a crop shows
/// its part denser (#4705).
fn most_shown(document: &Document) -> usize {
    (shown(document, "POINTCLOUDPOINTMAX") * shown(document, "POINTCLOUDDENSITY") / 100
        * shown(document, "POINTCLOUDLOD")
        / 10)
        .max(1) as usize
}

/// The points `data` shows, placed through its origin and axes and then
/// `transform` (a block instance), with its crops applied and the `hidden`
/// scans left out. With a `focus`, the points in view take most of the
/// budget, so zooming in shows more of them, and of a thinned cloud also those
/// that it left out, once they are read ([`detail`]). `None` when the scan file
/// is missing or unreadable.
pub fn placed(
    document: &Document,
    data: &PointCloudExData,
    object_color: [u8; 3],
    transform: Option<&Transform>,
    hidden: &[String],
    focus: Option<&ViewFocus>,
) -> Option<Arc<PlacedCloud>> {
    let source = resolve_source(document, data)?;
    let cloud = cached(&source)?;
    let found = classes::of(&source, &cloud);
    let skipped = skipped_of(&cloud, hidden);
    let limit = most_shown(document);
    let style = Stylization::of(document, data, object_color, found.as_ref().map(|f| f.generation));
    let (origin, axes) = frame_of(data, transform);
    let measured = Measured::of(&source, &cloud, measured::Lie::of(&origin, &axes), data.stylization_type);
    let crops = crops_of(data);
    let world = |p: &[f64; 3]| origin + axes[0] * p[0] + axes[1] * p[1] + axes[2] * p[2];
    let kept = |i: usize, p: &[f64; 3]| {
        !skipped.iter().any(|r| r.contains(&i)) && crops.iter().all(|crop| keeps(crop, p))
    };
    let reaches = |bounds| focus.is_none_or(|focus| focus.reaches(corners(bounds).map(|p| world(&p))));
    let in_view: Vec<bool> = cloud.chunks.iter().map(|chunk| reaches(chunk.bounds)).collect();
    // The points kept in view and out of it, and those before each chunk on
    // its side.
    let whole = skipped.is_empty() && crops.is_empty();
    let kept_of = |chunk: &Chunk| {
        if whole {
            chunk.range.len()
        } else if crops.iter().all(|crop| may_keep(crop, chunk.bounds)) {
            chunk.range.clone().filter(|&i| kept(i, &cloud.positions[i])).count()
        } else {
            0
        }
    };
    let kept_of: Vec<usize> = cloud.chunks.par_iter().map(kept_of).collect();
    let [mut kept_in, mut kept_out] = [0usize; 2];
    let sides = kept_of.iter().zip(&in_view).map(|(n, &shown)| {
        let side = if shown { &mut kept_in } else { &mut kept_out };
        std::mem::replace(side, *side + n)
    });
    let before: Vec<usize> = sides.collect();
    let (in_step, out_step) = view_steps(kept_in, kept_out, limit);
    // The others that the file has there, in a view with room for more than
    // the points of the cloud.
    let known = known_of_others(&cloud, &style, found.as_ref(), &measured);
    let details = match (&cloud.parts, focus) {
        (Some(parts), Some(focus)) if in_step == 1 && known && skipped.is_empty() => {
            let room = limit.saturating_sub(kept_in + kept_out.div_ceil(out_step));
            let levels = (room / kept_in.max(1)).min(parts.levels() as usize) as u32;
            let places = parts.places(|bounds| reaches(bounds) && crops.iter().all(|crop| may_keep(crop, bounds)));
            let memory = shown(document, "POINTCLOUDCACHESIZE") as usize * 1024 * 1024;
            detail::of(&source, &cloud, focus.view, places, levels, memory)
        }
        _ => Vec::new(),
    };

    let mut h = rustc_hash::FxHasher::default();
    cloud.id.hash(&mut h);
    let bits = |v: &Vector3| [v.x, v.y, v.z].map(f64::to_bits);
    bits(&origin).hash(&mut h);
    axes.iter().map(bits).for_each(|v| v.hash(&mut h));
    for crop in &crops {
        let frame = [crop.plane, crop.x_direction, crop.y_direction];
        frame
            .iter()
            .chain(&crop.points)
            .map(bits)
            .for_each(|v| v.hash(&mut h));
        (crop.inside, crop.inverted).hash(&mut h);
    }
    (in_step, out_step).hash(&mut h);
    if kept_out > 0 {
        in_view.hash(&mut h);
    }
    style.hash(&mut h);
    measured.generations().hash(&mut h);
    skipped.hash(&mut h);
    details.iter().for_each(|(detail, count)| (detail.cloud.id, count).hash(&mut h));
    found.as_ref().map(|found| found.generation).hash(&mut h);
    let key = h.finish();

    type Placed = Mutex<FxHashMap<u64, Weak<PlacedCloud>>>;
    static PLACED: OnceLock<Placed> = OnceLock::new();
    let placed_cache = PLACED.get_or_init(Default::default);
    if let Some(hit) = placed_cache.lock().ok()?.get(&key).and_then(Weak::upgrade) {
        return Some(hit);
    }

    let started = crate::perf::enabled().then(iced::time::Instant::now);
    // Elevation runs over the cloud's own height unless a fixed range is set.
    let (low, high) = match style {
        Stylization::Ramp { intensity: false, .. } => elevation_range(data, &cloud, world),
        _ => (0.0, 0.0),
    };
    let painter = Painter {
        cloud: &cloud,
        style: &style,
        found: found.as_ref(),
        measured: &measured,
        object_color,
        axes,
        low,
        high,
        fixed: data.elevation_apply_to_fixed_range,
    };
    // Counted apart, so each side is an even sample of its own points.
    let of_chunk = |k: usize| -> Vec<PointInstance> {
        let step = if in_view[k] { in_step } else { out_step };
        let first = before[k].next_multiple_of(step) - before[k];
        let show = |i: usize| painter.instance(i, world(&cloud.positions[i]));
        let chunk = cloud.chunks[k].range.clone();
        if whole {
            chunk.skip(first).step_by(step).filter_map(show).collect()
        } else if kept_of[k] == 0 {
            Vec::new()
        } else {
            let kept = chunk.filter(|&i| kept(i, &cloud.positions[i]));
            kept.skip(first).step_by(step).filter_map(show).collect()
        }
    };
    let of_detail = |(detail, count): &(Arc<detail::Detail>, usize)| -> Vec<PointInstance> {
        let cloud = &detail.cloud;
        let painter = Painter { cloud, found: cloud.classes.as_ref(), ..painter };
        let kept = |i: &usize| crops.iter().all(|crop| keeps(crop, &cloud.positions[*i]));
        (0..*count).filter(kept).filter_map(|i| painter.instance(i, world(&cloud.positions[i]))).collect()
    };
    let mut instances: Vec<_> = (0..cloud.chunks.len()).into_par_iter().flat_map_iter(of_chunk).collect();
    instances.extend(details.par_iter().flat_map_iter(of_detail).collect::<Vec<_>>());
    // Spread the points so any leading part of the list is an even sample:
    // a real-time density draws only that part.
    let mut instances = spread(instances);
    instances.truncate(limit);
    crate::perf::record(format_args!(
        "[perf] point-cloud-place {:>7.1}ms shown={}",
        crate::perf::elapsed_ms(started),
        instances.len(),
    ));
    let details = details.into_iter().map(|(detail, _)| detail).collect();
    let placed = Arc::new(PlacedCloud { key, instances, details, classed: found.is_some(), ..Default::default() });
    let mut cache = placed_cache.lock().ok()?;
    cache.retain(|_, weak| weak.strong_count() > 0);
    cache.insert(key, Arc::downgrade(&placed));
    Some(placed)
}

/// Points that were taken from a cloud, each with its colour.
type Taken<T> = Vec<(T, [u8; 3])>;

/// One cloud as the drawing shows it, apart from the drawing: its file, where
/// it is placed, its crops, its hidden scans and its colours. A worker reads
/// every point of the file through it ([`CloudView::points`]), none thinned
/// out, by the same rules [`placed`] shows them by.
#[derive(Debug, Clone)]
pub struct CloudView {
    /// The cloud's name in the drawing.
    pub name: String,
    /// The scan or project file.
    pub source: PathBuf,
    origin: Vector3,
    axes: [Vector3; 3],
    crops: Vec<PointCloudExCrop>,
    hidden: Vec<String>,
    style: Stylization,
    stylization: i16,
    object_color: [u8; 3],
    fixed: Option<(f64, f64)>,
}

impl CloudView {
    /// The view of the cloud `data` in `object_color`, placed then by
    /// `transform` (a block instance), with the `hidden` scans left out.
    /// `None` when its file is not found. Nothing is read here.
    pub fn of(
        document: &Document,
        data: &PointCloudExData,
        object_color: [u8; 3],
        transform: Option<&Transform>,
        hidden: &[String],
    ) -> Option<Self> {
        let source = resolve_source(document, data)?;
        let (origin, axes) = frame_of(data, transform);
        Some(Self {
            name: data.name.clone(),
            source,
            origin,
            axes,
            crops: crops_of(data).into_iter().cloned().collect(),
            hidden: hidden.to_vec(),
            // By class wherever the classes are found when the points are
            // read; scan colours without them, as the drawing does.
            style: Stylization::of(document, data, object_color, Some(0)),
            stylization: data.stylization_type,
            object_color,
            fixed: data
                .elevation_apply_to_fixed_range
                .then_some((data.elevation_min, data.elevation_max)),
        })
    }

    /// The scan `source` placed as it is, in its own colours, for the tests
    /// of other modules.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn test_as_is(name: &str, source: &Path) -> Self {
        let axes = [Vector3::new(1.0, 0.0, 0.0), Vector3::new(0.0, 1.0, 0.0), Vector3::new(0.0, 0.0, 1.0)];
        Self::test_placed(name, source, Vector3::new(0.0, 0.0, 0.0), axes)
    }

    /// The same, placed by its origin and its axes.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn test_placed(name: &str, source: &Path, origin: Vector3, axes: [Vector3; 3]) -> Self {
        Self {
            name: name.into(),
            source: source.to_path_buf(),
            origin,
            axes,
            crops: Vec::new(),
            hidden: Vec::new(),
            style: Stylization::Scan,
            stylization: 1,
            object_color: [255; 3],
            fixed: None,
        }
    }

    /// `p` of the file, placed in the drawing.
    pub fn world(&self, p: &[f64; 3]) -> [f64; 3] {
        let w = self.origin + self.axes[0] * p[0] + self.axes[1] * p[1] + self.axes[2] * p[2];
        [w.x, w.y, w.z]
    }

    /// Where the cloud lies: what was found for its points holds there.
    pub fn lie(&self) -> measured::Lie {
        measured::Lie::of(&self.origin, &self.axes)
    }

    /// How the drawing colours the cloud.
    pub fn stylization(&self) -> i16 {
        self.stylization
    }

    /// The points of `cloud` one by one, by their place in it.
    pub fn shown<'a>(&'a self, cloud: &'a CloudPoints) -> Shown<'a> {
        Shown { view: self, cloud, skipped: skipped_of(cloud, &self.hidden) }
    }

    /// The way `v` of the file, turned and scaled as the cloud is in the drawing.
    pub fn turned(&self, v: &[f64; 3]) -> [f64; 3] {
        let w = self.axes[0] * v[0] + self.axes[1] * v[1] + self.axes[2] * v[2];
        [w.x, w.y, w.z]
    }

    /// The colours of the points of `cloud`.
    fn painter<'a>(&'a self, cloud: &'a CloudPoints, found: Option<&'a classes::Classes>, measured: &'a Measured) -> Painter<'a> {
        let ramp_by_elevation = matches!(self.style, Stylization::Ramp { intensity: false, .. });
        let (low, high) = match self.fixed {
            Some(range) => range,
            None if ramp_by_elevation => heights(cloud, |p| self.world(p)[2]),
            None => (0.0, 0.0),
        };
        Painter {
            cloud,
            style: &self.style,
            found,
            measured,
            object_color: self.object_color,
            axes: self.axes,
            low,
            high,
            fixed: self.fixed.is_some(),
        }
    }

    /// The box of some points in plan, once they are placed: its lowest and its
    /// highest corner.
    fn plan_of(&self, bounds: [[f64; 3]; 2]) -> [[f64; 2]; 2] {
        corners(bounds).fold([[f64::MAX; 2], [f64::MIN; 2]], |[low, high], corner| {
            let [x, y, _] = self.world(&corner);
            [[low[0].min(x), low[1].min(y)], [high[0].max(x), high[1].max(y)]]
        })
    }

    /// Every point of `cloud` the drawing shows, none thinned out, that
    /// `pick` takes (from its place in the drawing), with its colour, in the
    /// cloud's order. A run of the file's points whose plan box `near`
    /// refuses (its lowest and highest corner) is passed over whole. The
    /// runs are read in parallel; `None` once `stop` is set.
    pub fn points<T: Send>(
        &self,
        cloud: &CloudPoints,
        near: impl Fn([f64; 2], [f64; 2]) -> bool + Sync,
        pick: impl Fn([f64; 3]) -> Option<T> + Sync,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Option<Taken<T>> {
        use crate::par::prelude::*;
        use std::sync::atomic::Ordering;
        let found = classes::of(&self.source, cloud);
        let measured = Measured::of(&self.source, cloud, self.lie(), self.stylization);
        let skipped = skipped_of(cloud, &self.hidden);
        let painter = self.painter(cloud, found.as_ref(), &measured);
        let crops: Vec<&PointCloudExCrop> = self.crops.iter().collect();
        let runs: Option<Vec<Taken<T>>> = cloud
            .chunks
            .par_iter()
            .map(|chunk| {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                let mut got = Vec::new();
                if skipped.iter().any(|r| r.start <= chunk.range.start && chunk.range.end <= r.end) {
                    return Some(got);
                }
                let [low, high] = self.plan_of(chunk.bounds);
                if !near(low, high) {
                    return Some(got);
                }
                for i in chunk.range.clone() {
                    let p = &cloud.positions[i];
                    if skipped.iter().any(|r| r.contains(&i)) || !crops.iter().all(|crop| keeps(crop, p)) {
                        continue;
                    }
                    let w = self.world(p);
                    let Some(taken) = pick(w) else { continue };
                    if let Some(color) = painter.color(i, w[2]) {
                        got.push((taken, color));
                    }
                }
                Some(got)
            })
            .collect();
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        Some(runs?.into_iter().flatten().collect())
    }

    /// The points that a thinned `cloud` left out of its file, as
    /// [`CloudView::points`] gives those of the cloud. They are read here, only
    /// from where `near` takes them. `Some(None)` when they cannot be read, or
    /// not be coloured as the others.
    pub fn others<T>(
        &self,
        cloud: &CloudPoints,
        near: impl Fn([f64; 2], [f64; 2]) -> bool,
        pick: impl Fn([f64; 3]) -> Option<T>,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Option<Option<Taken<T>>> {
        let found = classes::of(&self.source, cloud);
        let measured = Measured::of(&self.source, cloud, self.lie(), self.stylization);
        if !known_of_others(cloud, &self.style, found.as_ref(), &measured) {
            return Some(None);
        }
        let shown = skipped_of(cloud, &self.hidden).is_empty();
        let own = self.painter(cloud, found.as_ref(), &measured);
        let mut got = Vec::new();
        let reaches = |bounds| {
            let [low, high] = self.plan_of(bounds);
            shown && near(low, high) && self.crops.iter().all(|crop| may_keep(crop, bounds))
        };
        let read = detail::each(&self.source, cloud, reaches, stop, |others| {
            let painter = Painter { cloud: others, found: others.classes.as_ref(), ..own };
            for (i, p) in others.positions.iter().enumerate() {
                let w = self.world(p);
                let Some(taken) = pick(w) else { continue };
                if self.crops.iter().all(|crop| keeps(crop, p)) {
                    got.extend(painter.color(i, w[2]).map(|color| (taken, color)));
                }
            }
        })?;
        Some(read.then_some(got))
    }
}

/// The points of a cloud where they are placed, by their place in the file.
pub struct Shown<'a> {
    view: &'a CloudView,
    cloud: &'a CloudPoints,
    skipped: Vec<std::ops::Range<usize>>,
}

impl Shown<'_> {
    /// Point `i` in the drawing; none for one that a crop or a hidden scan
    /// leaves out.
    pub fn at(&self, i: usize) -> Option<[f64; 3]> {
        let p = &self.cloud.positions[i];
        let kept = !self.skipped.iter().any(|r| r.contains(&i)) && self.view.crops.iter().all(|crop| keeps(crop, p));
        kept.then(|| self.view.world(p))
    }
}

/// The items in a stride order coprime to their count: every prefix samples
/// the whole list evenly.
fn spread<T: Copy>(items: Vec<T>) -> Vec<T> {
    let n = items.len();
    if n < 3 {
        return items;
    }
    let gcd = |mut a: usize, mut b: usize| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    // Near the golden section, so consecutive picks land far apart.
    let mut stride = (n as f64 * 0.618_033_988_75) as usize | 1;
    while gcd(stride, n) != 1 {
        stride += 2;
    }
    (0..n).map(|k| items[k * stride % n]).collect()
}

/// The corners of a box.
fn corners([lo, hi]: [[f64; 3]; 2]) -> impl Iterator<Item = [f64; 3]> {
    (0..8).map(move |corner| [0, 1, 2].map(|k| if corner >> k & 1 == 0 { lo[k] } else { hi[k] }))
}

/// A point or a corner of the outline of a crop on its plane, along its normal.
fn on_plane(crop: &PointCloudExCrop, v: Vector3) -> Vector3 {
    let d = v - crop.plane;
    Vector3::new(d.dot(&crop.x_direction), d.dot(&crop.y_direction), 0.0)
}

/// False when a crop ([`crops_of`]) keeps no point in a box (file coordinates):
/// it keeps what is inside, and the box is on one side of it.
fn may_keep(crop: &PointCloudExCrop, bounds: [[f64; 3]; 2]) -> bool {
    let span = |points: &mut dyn Iterator<Item = Vector3>| {
        points.fold([[f64::MAX, f64::MIN]; 2], |[x, y], p| {
            [[x[0].min(p.x), x[1].max(p.x)], [y[0].min(p.y), y[1].max(p.y)]]
        })
    };
    let mut outline = span(&mut crop.points.iter().map(|p| on_plane(crop, *p)));
    if crop.crop_type == 3 {
        let [centre, edge] = [0, 1].map(|k| on_plane(crop, crop.points[k]));
        let radius = (edge.x - centre.x).hypot(edge.y - centre.y);
        outline = [centre.x, centre.y].map(|c| [c - radius, c + radius]);
    }
    let mut of_box = corners(bounds).map(|[x, y, z]| on_plane(crop, Vector3::new(x, y, z)));
    let of_box = span(&mut of_box);
    let meet = (0..2).all(|k| of_box[k][0] <= outline[k][1] && of_box[k][1] >= outline[k][0]);
    meet || crop.inside == crop.inverted
}

/// Whether a crop keeps point `p` (file coordinates). The crop is a prism
/// through the plane at `plane` spanned by its two directions; its polygon
/// is in that plane's coordinates. `inside` keeps the prism's interior and
/// `inverted` flips it.
fn keeps(crop: &PointCloudExCrop, p: &[f64; 3]) -> bool {
    let on_plane = |v| on_plane(crop, v);
    let Vector3 { x, y, .. } = on_plane(Vector3::new(p[0], p[1], p[2]));
    let points: Vec<Vector3> = crop.points.iter().copied().map(on_plane).collect();
    // A circle: its centre and a point on it.
    if crop.crop_type == 3 {
        let (c, e) = (points[0], points[1]);
        let r2 = (e.x - c.x).powi(2) + (e.y - c.y).powi(2);
        let inside = (x - c.x).powi(2) + (y - c.y).powi(2) <= r2;
        return (inside == crop.inside) != crop.inverted;
    }
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let (a, b) = (points[i], points[j]);
        if (a.y > y) != (b.y > y) && x < (b.x - a.x) * (y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    (inside == crop.inside) != crop.inverted
}

/// How a cloud's points are coloured (its stylization).
#[derive(Debug, Clone, Hash)]
enum Stylization {
    /// The scan's own colours (intensity as grey when it has none).
    Scan,
    /// The cloud's object colour.
    Object([u8; 3]),
    /// Each point's class colour; the number is the classes' generation, so
    /// a new set of classes colours the cloud again.
    Classes(u64),
    /// Each point's world normal as a colour, (n + 1) / 2 per component.
    Normal,
    /// A colour scheme over intensity (per cent, in the range given) or
    /// elevation, blended or in bands; values out of range per
    /// `out_of_range` (0 end colours, 1 scan colours, 2 hidden).
    Ramp {
        colors: Vec<[u8; 3]>,
        gradient: bool,
        intensity: bool,
        range: (i64, i64),
        out_of_range: i16,
    },
}

impl Stylization {
    fn of(
        document: &Document,
        data: &PointCloudExData,
        object_color: [u8; 3],
        classes: Option<u64>,
    ) -> Self {
        let (scheme, intensity, gradient) = match data.stylization_type {
            2 => return Self::Object(object_color),
            6 => {
                return match classes {
                    Some(generation) => Self::Classes(generation),
                    // No classes in its file, none found yet: scan colours.
                    None => Self::Scan,
                }
            }
            3 => return Self::Normal,
            5 => (
                &data.intensity_color_scheme,
                true,
                data.intensity_as_gradient,
            ),
            4 => (
                &data.current_color_scheme,
                false,
                data.elevation_as_gradient,
            ),
            _ => return Self::Scan,
        };
        let colors = ramp_colors(
            document,
            scheme,
            if intensity { "Spectrum" } else { "Earth" },
        );
        let range = if intensity && data.intensity_max > data.intensity_min {
            (i64::from(data.intensity_min), i64::from(data.intensity_max))
        } else {
            (0, 100)
        };
        let out_of_range = if intensity {
            data.intensity_out_of_range_behavior
        } else {
            data.elevation_out_of_range_behavior
        };
        Self::Ramp {
            colors,
            gradient,
            intensity,
            range: (range.0, range.1),
            out_of_range,
        }
    }
}

/// The colour schemes a new drawing's colour map carries, high end first.
const BUILTIN_RAMPS: [(&str, &[u32]); 7] = [
    (
        "Hydro",
        &[
            0x00bfff, 0x007ca5, 0x005f7f, 0x00394c, 0x00264c, 0x00134c, 0x00004c, 0x000026,
        ],
    ),
    (
        "Grayscale",
        &[0xffffff, 0xcccccc, 0x999999, 0x666666, 0x333333, 0x000000],
    ),
    ("Earth", &[0xffffc8, 0xf0d796, 0xe1af64, 0xd28732, 0xc35f00]),
    ("Blues", &[0x0000ff, 0x0000a5, 0x00007f, 0x00004c, 0x000026]),
    (
        "Greens",
        &[0x00ff00, 0x00a500, 0x007f00, 0x004c00, 0x002600],
    ),
    (
        "Spectrum",
        &[0xff00ff, 0x0000ff, 0x00ffff, 0x00ff00, 0xffff00, 0xff0000],
    ),
    ("Reds", &[0xff0000, 0xa50000, 0x7f0000, 0x4c0000, 0x260000]),
];

fn rgb(color: u32) -> [u8; 3] {
    [(color >> 16) as u8, (color >> 8) as u8, color as u8]
}

/// The colour schemes the drawing offers (identifier, name, colours high end
/// first): its colour map's, or the built-in ones.
pub fn schemes(document: &Document) -> Vec<(String, String, Vec<[u8; 3]>)> {
    for object in document.objects.values() {
        let ObjectType::ClassObject(object) = object else {
            continue;
        };
        let ClassObjectData::PointCloudColorMap(map) = &object.data else {
            continue;
        };
        if !map.color_ramps.is_empty() {
            return map
                .color_ramps
                .iter()
                .map(|r| {
                    let colors = r
                        .colors
                        .iter()
                        .filter(|c| c.visible)
                        .map(|c| rgb(c.color as u32))
                        .collect();
                    (r.id.clone(), r.name.clone(), colors)
                })
                .collect();
        }
    }
    BUILTIN_RAMPS
        .iter()
        .map(|(name, colors)| {
            let id = crate::entities::extended::point_cloud_ramp_id(name).to_string();
            (
                id,
                name.to_string(),
                colors.iter().map(|c| rgb(*c)).collect(),
            )
        })
        .collect()
}

/// The schemes new intensity and elevation colouring starts from: the
/// colour map's defaults, else Spectrum and Earth.
pub fn default_schemes(document: &Document) -> (String, String) {
    let map = document.objects.values().find_map(|object| match object {
        ObjectType::ClassObject(object) => match &object.data {
            ClassObjectData::PointCloudColorMap(map) => Some(map),
            _ => None,
        },
        _ => None,
    });
    let pick = |stored: Option<&String>, name: &str| {
        stored
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| crate::entities::extended::point_cloud_ramp_id(name).to_string())
    };
    (
        pick(map.map(|m| &m.default_intensity_scheme), "Spectrum"),
        pick(map.map(|m| &m.default_elevation_scheme), "Earth"),
    )
}

/// A scheme's colours: from the drawing's colour map when it has the scheme,
/// else the built-in one of that name (or `fallback` for an unset scheme).
fn ramp_colors(document: &Document, id: &str, fallback: &str) -> Vec<[u8; 3]> {
    for object in document.objects.values() {
        let ObjectType::ClassObject(object) = object else {
            continue;
        };
        let ClassObjectData::PointCloudColorMap(map) = &object.data else {
            continue;
        };
        if let Some(found) = map
            .color_ramps
            .iter()
            .find(|r| !id.is_empty() && r.id.eq_ignore_ascii_case(id))
        {
            let colors: Vec<[u8; 3]> = found
                .colors
                .iter()
                .filter(|c| c.visible)
                .map(|c| rgb(c.color as u32))
                .collect();
            if !colors.is_empty() {
                return colors;
            }
        }
    }
    let name = crate::entities::extended::POINT_CLOUD_RAMPS
        .iter()
        .find(|(_, guid)| guid.eq_ignore_ascii_case(id))
        .map_or(fallback, |(name, _)| name);
    BUILTIN_RAMPS
        .iter()
        .find(|(ramp, _)| *ramp == name)
        .map_or_else(
            || vec![[255; 3]],
            |(_, colors)| colors.iter().map(|c| rgb(*c)).collect(),
        )
}

/// The colour at `t` (0–1, clamped) along a scheme: blended between its
/// colours, or the band `t` falls in. A scheme lists its high end first
/// (Spectrum: magenta at the highest value, red at the lowest).
fn ramp(colors: &[[u8; 3]], t: f64, gradient: bool) -> [u8; 3] {
    let t = 1.0
        - if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
    if colors.len() < 2 {
        return colors.first().copied().unwrap_or([255; 3]);
    }
    if !gradient {
        return colors[((t * colors.len() as f64) as usize).min(colors.len() - 1)];
    }
    let x = t * (colors.len() - 1) as f64;
    let k = (x as usize).min(colors.len() - 2);
    let f = x - k as f64;
    let (a, b) = (colors[k], colors[k + 1]);
    [0, 1, 2].map(|c| (f64::from(a[c]) + (f64::from(b[c]) - f64::from(a[c])) * f).round() as u8)
}

/// A point cloud system variable: its default and the integers it takes.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub name: &'static str,
    pub default: i64,
    min: i64,
    max: i64,
}

/// The reference's defaults and ranges.
const SETTINGS: [Setting; 15] = [
    Setting {
        name: "POINTCLOUDDENSITY",
        default: 15,
        min: 1,
        max: 100,
    },
    Setting {
        name: "POINTCLOUDRTDENSITY",
        default: 5,
        min: 1,
        max: 100,
    },
    Setting {
        name: "POINTCLOUDPOINTSIZE",
        default: 2,
        min: 1,
        max: 10,
    },
    Setting {
        name: "POINTCLOUDLOD",
        default: 10,
        min: 1,
        max: 10,
    },
    Setting {
        name: "POINTCLOUDLOCK",
        default: 0,
        min: 0,
        max: 1,
    },
    Setting {
        name: "POINTCLOUDAUTOUPDATE",
        default: 0,
        min: 0,
        max: 1,
    },
    Setting {
        name: "POINTCLOUDVISRETAIN",
        default: 1,
        min: 0,
        max: 1,
    },
    Setting {
        name: "POINTCLOUDSHADING",
        default: 0,
        min: 0,
        max: 1,
    },
    Setting {
        name: "POINTCLOUD2DVSDISPLAY",
        default: 0,
        min: 0,
        max: 1,
    },
    Setting {
        name: "POINTCLOUDLIGHTSOURCE",
        default: 0,
        min: 0,
        max: 1,
    },
    Setting {
        name: "POINTCLOUDLIGHTING",
        default: 0,
        min: 0,
        max: 2,
    },
    Setting {
        name: "POINTCLOUDBOUNDARY",
        default: 1,
        min: 0,
        max: 2,
    },
    Setting {
        name: "POINTCLOUDCACHESIZE",
        default: 512,
        min: 0,
        max: 32000,
    },
    Setting {
        name: "POINTCLOUDPOINTMAX",
        default: 10_000_000,
        min: 1_000_000,
        max: 25_000_000,
    },
    Setting {
        name: "POINTCLOUDPOINTMAXLEGACY",
        default: 1_500_000,
        min: 1_500_000,
        max: 10_000_000,
    },
];

/// How a value was refused: the lines to show, and whether the prompt asks
/// again (a small range) or the command ends (the point and cache limits).
pub struct Refusal {
    pub lines: Vec<String>,
    pub ask_again: bool,
}

impl Setting {
    pub fn check(&self, text: &str) -> Result<i64, Refusal> {
        let Ok(value) = text.trim().parse::<i64>() else {
            return Err(Refusal {
                lines: vec!["Requires an integer value.".to_string()],
                ask_again: true,
            });
        };
        if (self.min..=self.max).contains(&value) {
            return Ok(value);
        }
        Err(if self.max > 100 {
            Refusal {
                lines: vec![
                    format!("Cannot set {} to that value.", self.name),
                    "*Invalid*".to_string(),
                ],
                ask_again: false,
            }
        } else if self.min == 0 && self.max == 1 {
            Refusal {
                lines: vec!["Requires 0 or 1 only.".to_string()],
                ask_again: true,
            }
        } else {
            Refusal {
                lines: vec![format!(
                    "Requires an integer between {} and {}.",
                    self.min, self.max
                )],
                ask_again: true,
            }
        })
    }
}

pub fn setting(name: &str) -> Option<Setting> {
    SETTINGS
        .iter()
        .copied()
        .find(|setting| setting.name.eq_ignore_ascii_case(name))
}

/// A setting's value in the drawing, or its default.
pub fn setting_value(document: &Document, setting: Setting) -> i64 {
    crate::entities::drawing_vars::drawing_variable(document, setting.name)
        .and_then(|value| value.trim().parse::<i64>().ok())
        .unwrap_or(setting.default)
}

/// A scan file of `points` points in the temp folder, for the tests of
/// other modules.
#[cfg(any(test, feature = "test-hooks"))]
pub fn test_scan_file(tag: &str, points: u32) -> PathBuf {
    budget_scan(tag, points)
}

/// A scan file holding `points` (each within 262 m of the lowest corner,
/// placed to the millimetre), for the tests of other modules that need to
/// know where every point is.
#[cfg(any(test, feature = "test-hooks"))]
pub fn test_scan_file_of(tag: &str, points: &[[f64; 3]]) -> PathBuf {
    const DIR: usize = 0x15D;
    const NODE_RECORD: usize = 368;
    let low = points.iter().fold([f64::MAX; 3], |l, p| [l[0].min(p[0]), l[1].min(p[1]), l[2].min(p[2])]);
    let data = DIR + 8 + NODE_RECORD;
    let n = points.len();
    let block_size = n * 20;
    let mut b = vec![0u8; data + block_size];
    b[0..5].copy_from_slice(b"ADOCT");
    let put_f64 = |b: &mut [u8], at: usize, v: f64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    let put_u32 = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put_u64 = |b: &mut [u8], at: usize, v: u64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    for (k, v) in low.iter().enumerate() {
        put_f64(&mut b, 0x10 + k * 8, *v);
        put_f64(&mut b, 0x40 + k * 8, 1.0);
        put_f64(&mut b, 0xB8 + k * 8, 262.0);
    }
    b[0xE2] = 1; // intensity
    b[0xE3..0xE3 + 6].copy_from_slice(b"{test}");
    put_u32(&mut b, 0x129, 2);
    put_u64(&mut b, 0x12D, 2);
    put_u64(&mut b, 0x12D + 8, DIR as u64);
    put_u64(&mut b, 0x12D + 16, (8 + NODE_RECORD) as u64);
    put_u64(&mut b, 0x12D + 24, 1);
    put_u64(&mut b, 0x12D + 32, data as u64);
    put_u64(&mut b, 0x12D + 40, block_size as u64);
    put_u64(&mut b, DIR, 1);
    let rec = DIR + 8;
    put_f64(&mut b, rec + 24, 262.144);
    put_u32(&mut b, rec + 100, n as u32);
    put_u32(&mut b, rec + 104, block_size as u32);
    let records = data + n * 4;
    for (i, p) in points.iter().enumerate() {
        let q = |k: usize| (((p[k] - low[k]) * 1000.0).round() as u64).min(0x3FFFF);
        let v = q(0) | (q(1) << 18) | (q(2) << 36);
        let at = records + i * 16;
        b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        b[at + 8] = 128;
    }
    let path = std::env::temp_dir().join(format!("ocs-pointcloud-of-{tag}-{}.rcs", std::process::id()));
    std::fs::write(&path, b).expect("write the scan");
    path
}

/// Waits (up to 10 s) until no read of `path` that [`cached`] started
/// runs, for the tests of other modules.
#[cfg(any(test, feature = "test-hooks"))]
pub fn test_wait_for_read(path: &Path) {
    let start = std::time::Instant::now();
    while reads_running().contains(path) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "the read of {} did not end",
            path.display()
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Whether the held clouds have `path`, for the tests of other modules.
#[cfg(any(test, feature = "test-hooks"))]
pub fn test_is_held(path: &Path) -> bool {
    held_clouds().contains_key(path)
}

/// The held clouds are one set for the process: a test that lets go of
/// clouds, or that looks at what is held, takes this lock first.
#[cfg(any(test, feature = "test-hooks"))]
pub fn test_held_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(any(test, feature = "test-hooks"))]
/// A minimal single-node indexed scan ("ADOCT") with `points` deterministic
/// points, laid out exactly as `rcs` reads it: header transforms and
/// flags, a two-entry section directory, one 368-byte node record with every
/// octree level empty, then 16-byte records of three 18-bit millimetre
/// offsets. Each decoded cloud is a pure function of (seed, index).
fn scan_bytes(seed: u32, points: u32) -> Vec<u8> {
    const DIR: usize = 0x15D;
    const NODE_RECORD: usize = 368;
    let data = DIR + 8 + NODE_RECORD;
    let n = points as usize;
    let block_size = n * 20;
    let mut b = vec![0u8; data + block_size];
    b[0..5].copy_from_slice(b"ADOCT");
    let put_f64 =
        |b: &mut [u8], at: usize, v: f64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    let put_u32 =
        |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put_u64 =
        |b: &mut [u8], at: usize, v: u64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    put_f64(&mut b, 0x40, 1.0);
    put_f64(&mut b, 0x48, 1.0);
    put_f64(&mut b, 0x50, 1.0);
    put_f64(&mut b, 0xB8, 256.0);
    put_f64(&mut b, 0xC0, 256.0);
    put_f64(&mut b, 0xC8, 256.0);
    b[0xE0] = 1; // RGB
    b[0xE1] = 1; // normals
    b[0xE2] = 1; // intensity
    b[0xE3..0xE3 + 6].copy_from_slice(b"{test}");
    put_u32(&mut b, 0x129, 2);
    put_u64(&mut b, 0x12D, 2);
    put_u64(&mut b, 0x12D + 8, DIR as u64);
    put_u64(&mut b, 0x12D + 16, (8 + NODE_RECORD) as u64);
    put_u64(&mut b, 0x12D + 24, 1);
    put_u64(&mut b, 0x12D + 32, data as u64);
    put_u64(&mut b, 0x12D + 40, block_size as u64);
    put_u64(&mut b, DIR, 1);
    let rec = DIR + 8;
    put_u32(&mut b, rec + 100, points);
    put_u32(&mut b, rec + 104, block_size as u32);
    let records = data + n * 4;
    for i in 0..n {
        let at = records + i * 16;
        let x = (i as u32 + seed) % 200_000;
        let y = (i as u32 * 7 + seed) % 200_000;
        let z = (i as u32 * 13 + seed) % 200_000;
        let v = u64::from(x) | (u64::from(y) << 18) | (u64::from(z) << 36);
        b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        b[at + 8] = (i % 256) as u8;
        b[at + 9] = (seed % 256) as u8;
        b[at + 10] = ((i * 3) % 256) as u8;
        b[at + 11] = ((i * 5) % 256) as u8;
    }
    b
}

#[cfg(any(test, feature = "test-hooks"))]
/// A 7000-point scan decodes to ~280 KiB of point arrays, so three distinct
/// clouds fit a 1 MiB budget and four do not — the window the recency test
/// needs to tell a promoting hit from a non-promoting peek.
fn budget_scan(tag: &str, points: u32) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "ocs-pointcloud-budget-{tag}-{}-{}.rcs",
        std::process::id(),
        next_id()
    ));
    std::fs::write(&path, scan_bytes(0, points)).expect("write budget scan");
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A distance keeps as many points as it says, whole levels first and the
    /// rest all along the next one.
    #[test]
    fn a_distance_keeps_points_all_along_a_level() {
        let mut cells = [64; 32];
        cells[..3].copy_from_slice(&[1, 4, 16]);
        let node = OctreeNode { range: 100..164, edge: 8.0, levels: 4, cells };
        for d in [0.5, 1.0, 1.2, 1.6, 2.0, 3.0, 5.0, 40.0] {
            let keeps = node.thinned(d);
            let places: Vec<_> = (0..64).filter(|place| keeps(*place)).collect();
            assert_eq!(places.len(), node.kept(d), "{d}");
            let whole = [64, 16, 4, 1].into_iter().find(|end| *end <= places.len()).unwrap();
            assert!((0..whole).eq(places[..whole].iter().copied()), "{d}: {places:?}");
            // No gap is much longer than another.
            let gaps: Vec<_> = places[whole..].windows(2).map(|p| p[1] - p[0]).collect();
            let (least, most) = (gaps.iter().min(), gaps.iter().max());
            assert!(most.is_none() || *most.unwrap() <= least.unwrap() + 1, "{d}: {places:?}");
        }
    }

    /// The picture of a cloud from above has the highest point of each place,
    /// is clear where there is none, and no larger than its points fill.
    #[test]
    fn a_cloud_from_above_shows_its_highest_points() {
        let point = |x, y, z, rgb| las::TestPoint {
            at: [x, y, z],
            rgb,
            intensity: 100,
            ..Default::default()
        };
        let mut points = vec![point(1, 1, 9, [250, 0, 0]), point(10, 5, 1, [0, 0, 250])];
        points.extend((0..30).map(|k| point(k % 3, k % 2, 0, [0, 250, 0])));
        for (format, low, high) in [(2, [250, 0, 0, 255], [0, 0, 250, 255]), (0, [255; 4], [255; 4])] {
            let mut file = las::TestFile::new(2, format, points.clone());
            file.scale = [1.0; 3];
            let path = file.write(&format!("above-{format}.las"));
            let cloud = load(&path).expect("the cloud");
            let _ = std::fs::remove_file(&path);
            // 32 points fill 8 pixels, however many there is room for.
            for most in [[4, 2], [400, 200]] {
                let (width, height, rgba) = cloud.from_above(most).expect("a picture");
                assert_eq!((width, height), (4, 2), "{format}");
                let pixels: Vec<_> = rgba.chunks(4).collect();
                assert_eq!((pixels[4], pixels[3]), (&low[..], &high[..]), "{format}");
                assert!(pixels.iter().filter(|p| p[3] == 0).count() == 6, "{format}");
            }
        }
    }

    /// A scan file with `flags` (colours, normals, intensity) whose nodes hold
    /// `counts` points, record `i` of the file at `i` mm from its node's corner
    /// (node `n` at x = n), with intensity, blue, green and red `i` to `i + 3`
    /// and a normal along +x or -x in turn.
    fn scan_of_nodes(flags: [u8; 3], counts: &[u32]) -> Vec<u8> {
        const DATA: usize = 0x200;
        let points: u32 = counts.iter().sum();
        let directory = DATA + points as usize * 20;
        let mut b = vec![0; DATA];
        b[..5].copy_from_slice(b"ADOCT");
        for k in 0..3 {
            b[0x40 + k * 8..][..8].copy_from_slice(&1f64.to_le_bytes());
            b[0xB8 + k * 8..][..8].copy_from_slice(&10f64.to_le_bytes());
        }
        b[0xE0..0xE3].copy_from_slice(&flags);
        b[0x129] = 2;
        for (at, (kind, offset)) in [(0x12D, (1, DATA)), (0x145, (2, directory))] {
            b[at..][..8].copy_from_slice(&u64::to_le_bytes(kind));
            b[at + 8..][..8].copy_from_slice(&(offset as u64).to_le_bytes());
        }
        let mut i = 0u32;
        for &count in counts {
            b.resize(b.len() + count as usize * 4, 0xFF);
            for _ in 0..count {
                b.extend(u64::from(i).to_le_bytes());
                b.extend([0, 1, 2, 3].map(|k| (i + k) as u8));
                b.extend((26 * 52 + 26 + 2704 * (i % 2)).to_le_bytes());
                i += 1;
            }
        }
        b.extend((counts.len() as u64).to_le_bytes());
        for (n, &count) in counts.iter().enumerate() {
            let mut record = [0; 368];
            record[..8].copy_from_slice(&(n as f64).to_le_bytes());
            record[24..32].copy_from_slice(&(n as f64 + 262.144).to_le_bytes());
            record[100..104].copy_from_slice(&count.to_le_bytes());
            record[104..108].copy_from_slice(&(count * 20).to_le_bytes());
            b.extend(record);
        }
        b
    }

    /// The points of a project keep the order of its files, however many are
    /// unpacked at once, each with its own scan's place, colour and normal.
    #[test]
    fn a_project_keeps_every_point_of_its_scans_in_order() {
        use std::io::Write;
        let folder = tempfile::tempdir().unwrap();
        let mut counts = vec![7; 70];
        counts.extend([0, 70_000, 5]);
        let first: usize = 70_495;
        std::fs::write(folder.path().join("a.rcs"), scan_of_nodes([1, 1, 1], &counts)).unwrap();
        std::fs::write(folder.path().join("b.rcs"), scan_of_nodes([0, 0, 1], &[3])).unwrap();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("p.xml", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(
            br#"<P><VoxelTreeRunTime Id="{a}"><RelativePath Value="a.rcs"/><Translation x="1000" y="0" z="5"/><Rotation x="0" y="0" z="180"/></VoxelTreeRunTime>
            <VoxelTreeRunTime Id="{b}"><RelativePath Value="b.rcs"/><Translation x="-20" y="0" z="0"/></VoxelTreeRunTime>
            <VoxelTreeRunTime Id="{c}"><RelativePath Value="gone.rcs"/></VoxelTreeRunTime></P>"#,
        )
        .unwrap();
        let path = folder.path().join("p.rcp");
        std::fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();

        let cloud = decode(&path).unwrap();
        assert_eq!(cloud.positions.len(), first + 3);
        let ranges: Vec<_> = cloud.scan_ranges.iter().map(|s| (&s.id[..], s.range.clone())).collect();
        assert_eq!(ranges, [("{a}", 0..first), ("{b}", first..first + 3)]);
        let node_of = |i| cloud.nodes.iter().position(|n| n.range.contains(&i)).unwrap();
        for i in 0..first {
            let along = node_of(i) as f64 + i as f64 / 1000.0;
            let [x, y, z] = cloud.positions[i];
            assert!((x - (1000.0 - along)).abs() < 1e-9 && y.abs() < 1e-9 && z == 5.0, "point {i}");
            assert_eq!(cloud.colors[i], [3, 2, 1].map(|k| (i + k) as u8), "point {i}");
            assert_eq!(cloud.intensity[i], i as u8, "point {i}");
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            assert!((cloud.normals[i][0] - side).abs() < 0.01, "point {i}");
        }
        assert_eq!(cloud.positions[first..], [[-20.0, 0.0, 0.0], [-19.999, 0.0, 0.0], [-19.998, 0.0, 0.0]]);
        assert_eq!(cloud.colors[first..], [[0; 3], [1; 3], [2; 3]]);
        assert_eq!(cloud.normals[first..], [[0.0; 3]; 3]);

        let (scans, preview) = scans_of(&path).unwrap();
        let last = folder.path().join("b.rcs");
        std::fs::write(&last, b"ADOCT").unwrap();
        assert_eq!(points_of(&scans, preview).err(), Some(Unread::Stopped(last)));
    }

    /// A read that stopped halfway names its scan, the drawing does not ask
    /// for it on each frame, and the user can try again.
    #[test]
    fn a_read_that_stopped_halfway_can_be_tried_again() {
        let path = budget_scan("stopped", 10);
        remember_failure(&path);
        assert!(load(&path).is_none() && stopped_read(&path).is_none());
        stopped_reads().insert(path.clone(), PathBuf::from("scan-7.rcs"));
        assert!(stopped_read(&path).unwrap().contains("scan-7.rcs"));
        assert!(cached(&path).is_none() && !reads_running().contains(&path));
        assert!(load(&path).is_some() && stopped_read(&path).is_none());
        let _ = std::fs::remove_file(path);
    }

    /// A scan is whole or refused, wherever its file ends.
    #[test]
    fn a_scan_file_that_ends_early_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("cut.rcs");
        let whole = scan_of_nodes([1, 0, 1], &[40_000, 9]);
        std::fs::write(&path, &whole).unwrap();
        let cloud = decode(&path).unwrap();
        assert_eq!((cloud.positions.len(), cloud.normals.len()), (40_009, 0));
        for left in [0, 0x100, 0x150, 0x200 + 40_009 * 20 - 1, whole.len() - 368, whole.len() - 300] {
            std::fs::write(&path, &whole[..left]).unwrap();
            assert_eq!(decode(&path).err(), Some(Unread::Invalid), "{left} bytes");
        }
        let mut swapped = whole;
        let end = swapped.len() as u64;
        swapped[0x135..0x13D].copy_from_slice(&(end - 40_009 * 20 + 1).to_le_bytes());
        std::fs::write(&path, &swapped).unwrap();
        assert_eq!(decode(&path).err(), Some(Unread::Invalid), "the last point ends past the file");
    }

    /// A LAS file is one scan with what the file has, at its own coordinates,
    /// in capitals or not.
    #[test]
    fn a_las_file_fills_the_cloud() {
        let point = |x, class| las::TestPoint {
            at: [x, 2, 3],
            rgb: [10, 20, 30],
            intensity: 5,
            class,
            ..Default::default()
        };
        let mut file = las::TestFile::new(2, 3, vec![point(1, 2), point(4, 6)]);
        file.scale = [1.0; 3];
        let corners = [[1.0, 2.0, 3.0], [4.0, 2.0, 3.0]];
        for name in ["fills.las", "FILLS.LAS", "fills.laz", "FILLS.LAZ"] {
            let path = if name.ends_with(['z', 'Z']) {
                file.write_compressed(name)
            } else {
                file.write(name)
            };
            let cloud = load(&path).expect(name);
            let _ = std::fs::remove_file(&path);
            assert_eq!(cloud.positions, corners);
            assert_eq!(cloud.bounds, Some(corners));
            assert!(cloud.has_rgb && cloud.has_intensity && !cloud.has_normals);
            assert_eq!(cloud.colors, [[10, 20, 30]; 2]);
            assert_eq!((cloud.scans, cloud.total, cloud.step), (1, 2, 1));
            assert_eq!(cloud.scan_ranges[0].range, 0..2);
            assert_eq!(cloud.chunks.len(), 1);
            assert_eq!(*cloud.classes.as_ref().unwrap().values, [2, 6]);
        }
    }

    /// The classes of the file show until a run finds others, and when the
    /// file changes its new ones do.
    #[test]
    fn the_classes_of_a_file_give_way_to_those_found() {
        let point = |class| las::TestPoint { class, ..Default::default() };
        let mut file = las::TestFile::new(2, 0, vec![point(2), point(5)]);
        let path = file.write("own-classes.las");
        let shown = || classes::of(&path, &load(&path).unwrap()).map(|c| c.values.to_vec());
        assert_eq!(shown(), Some(vec![2, 5]));
        assert!(classes::set(&path, vec![6, 6]));
        assert_eq!(shown(), Some(vec![6, 6]));
        classes::clear(&path);
        assert_eq!(shown(), Some(vec![2, 5]));
        classes::set(&path, vec![6, 6]);
        file.points[0].class = 9;
        file.write("own-classes.las");
        set_modified(&path, SystemTime::now() + std::time::Duration::from_secs(10));
        assert_eq!(shown(), Some(vec![9, 5]));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_classes_of_a_file_count_in_its_cost() {
        let cost = |class| {
            let point = las::TestPoint { class, ..Default::default() };
            let path = las::TestFile::new(2, 0, vec![point; 1000]).write("cost.las");
            let cost = cloud_cost(&path, &surveyed(&path, las::MOST_POINTS).map(Arc::new));
            let _ = std::fs::remove_file(&path);
            cost
        };
        assert_eq!(cost(2), cost(1) + 1000);
    }

    #[test]
    fn what_was_measured_colours_a_cloud_only_where_it_lies() {
        let points: Vec<[f64; 3]> = (0..4).map(|k| [f64::from(k), 0.0, 0.0]).collect();
        let path = test_scan_file_of("measured", &points);
        let cloud = load(&path).expect("read");
        let axes = [Vector3::new(1.0, 0.0, 0.0), Vector3::new(0.0, 1.0, 0.0), Vector3::new(0.0, 0.0, 1.0)];
        let stop = std::sync::atomic::AtomicBool::new(false);
        let of = |view: &CloudView, cloud: &CloudPoints| -> Vec<[u8; 3]> {
            view.points(cloud, |_, _| true, Some, &stop).expect("points").into_iter().map(|(_, c)| c).collect()
        };
        let colours = |view: &CloudView| of(view, &cloud);
        let mut view = CloudView::test_placed("a", &path, Vector3::new(500_000.0, 6_900_000.0, 0.0), axes);
        let own = colours(&view);
        let (red, blue) = ([200, 0, 0], [0, 0, 200]);
        assert!(measured::set_colours(&path, view.lie(), vec![0, 1, 1, 0], vec![red, blue], 1));
        assert_eq!(colours(&view), [red, blue, blue, red]);
        // moved, or coloured another way in the drawing: not these
        let moved = CloudView::test_placed("a", &path, Vector3::new(500_000.0, 6_900_000.0, 0.001), axes);
        assert_eq!(colours(&moved), own);
        view.stylization = 2;
        assert_eq!(colours(&view), own);
        // normals found, for the colouring by normal
        measured::clear_colours(&path);
        (view.stylization, view.style) = (3, Stylization::Normal);
        assert!(measured::set_normals(&path, view.lie(), vec![[0, 0, 127], [0, 0, -127], [0; 3], [127, 0, 0]]));
        assert!(cloud.normals.is_empty() && !cloud.has_normals);
        assert_eq!(colours(&view), [[127, 127, 254], [127, 127, 0], [255; 3], [254, 127, 127]]);
        // those of the file win, also where one of its scans has none
        let mut with = decode(&path).expect("read");
        (with.normals, with.has_normals) = (vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0; 3], [0.0; 3]], true);
        assert_eq!(of(&view, &with), [[255, 128, 128], [128, 255, 128], [255; 3], [255; 3]]);
        // a file with other points
        assert!(measured::normals_of(&path, view.lie(), 5).is_none());
        assert!(!measured::has_normals(&path));
        // points one by one, by their place, and one the crop leaves out
        view.crops = vec![PointCloudExCrop {
            crop_type: 1,
            inside: true,
            inverted: false,
            plane: Vector3::new(0.0, 0.0, 0.0),
            x_direction: axes[0],
            y_direction: axes[1],
            points: vec![Vector3::new(0.5, -1.0, 0.0), Vector3::new(9.0, -1.0, 0.0), Vector3::new(9.0, 1.0, 0.0), Vector3::new(0.5, 1.0, 0.0)],
        }];
        let shown = view.shown(&cloud);
        assert!(shown.at(0).is_none());
        assert!((shown.at(1).expect("shown")[0] - 500_001.0).abs() < 1e-6);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_view_on_part_of_the_cloud_gets_most_of_the_budget() {
        // All in view: every n-th point, as without a view.
        assert_eq!(view_steps(100_000, 0, 25_000), (4, 1));
        // Most in view: the same sample as over the whole cloud.
        assert_eq!(view_steps(90_000, 10_000, 25_000), (4, 4));
        // 1 % in view: those points in full, the rest a quarter of the budget.
        let (in_step, out_step) = view_steps(1_000, 99_000, 25_000);
        assert_eq!(in_step, 1);
        assert!(1_000 + 99_000usize.div_ceil(out_step) <= 25_000);
        // Chunks cut nodes and cover every point once.
        let positions: Vec<[f64; 3]> = (0..CHUNK_POINTS + 10).map(|i| [i as f64, 0.0, 0.0]).collect();
        let chunks = chunks_of(&positions, &[]);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[1].range, CHUNK_POINTS..CHUNK_POINTS + 10);
        assert_eq!(chunks[1].bounds[0][0], CHUNK_POINTS as f64);
    }

    /// Serialises the tests that shrink the process-wide point-cloud budget:
    /// the env override is shared by every test thread in this process.
    static POINTCLOUD_BUDGET_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct PointCloudBudgetEnvGuard {
        previous: Option<std::ffi::OsString>,
    }

    impl PointCloudBudgetEnvGuard {
        fn set(mib: &str) -> Self {
            let previous = std::env::var_os("OCS_POINTCLOUD_CACHE_MB");
            std::env::set_var("OCS_POINTCLOUD_CACHE_MB", mib);
            Self { previous }
        }
    }

    impl Drop for PointCloudBudgetEnvGuard {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(value) => std::env::set_var("OCS_POINTCLOUD_CACHE_MB", value),
                None => std::env::remove_var("OCS_POINTCLOUD_CACHE_MB"),
            }
        }
    }

    fn set_modified(path: &Path, time: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .expect("open scan for mtime")
            .set_modified(time)
            .expect("set scan mtime");
    }

    #[test]
    fn scan_sweep_past_budget_evicts_the_oldest() {
        let _lock = POINTCLOUD_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = PointCloudBudgetEnvGuard::set("1");
        let a = budget_scan("sweep-a", 7000);
        let oldest = load(&a).expect("decode A");
        let mut pushed = Vec::new();
        for tag in ["sweep-b", "sweep-c", "sweep-d", "sweep-e"] {
            let path = budget_scan(tag, 7000);
            drop(load(&path).expect("sweep decode"));
            pushed.push(path);
        }
        let again = load(&a).expect("re-decode A");
        assert!(
            !Arc::ptr_eq(&oldest, &again),
            "the oldest cloud must be evicted once the sweep passes the budget"
        );
        for path in std::iter::once(a).chain(pushed) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// A cache hit must promote the entry: a re-touched older cloud survives a
    /// sweep that evicts an untouched newer one. Three ~280 KiB clouds fit the
    /// 1 MiB budget before the sweep pushes past it.
    #[test]
    fn re_touching_an_older_cloud_keeps_it_cached_past_the_budget() {
        let _lock = POINTCLOUD_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = PointCloudBudgetEnvGuard::set("1");
        let a = budget_scan("recency-a", 7000);
        let b = budget_scan("recency-b", 7000);
        let c = budget_scan("recency-c", 7000);
        let d = budget_scan("recency-d", 7000);
        let oldest = load(&a).expect("decode A");
        let middle = load(&b).expect("decode B");
        let touched = load(&a).expect("re-touch A");
        assert!(
            Arc::ptr_eq(&oldest, &touched),
            "re-touch reads the cached cloud"
        );
        drop(touched);
        for path in [&c, &d] {
            drop(load(path).expect("push decode"));
        }
        let b_again = load(&b).expect("re-decode B");
        let b_cached = Arc::ptr_eq(&middle, &b_again);
        let a_again = load(&a).expect("re-decode A");
        let a_cached = Arc::ptr_eq(&oldest, &a_again);
        // Recency under a shared budget: A must outlive B, not absolutely
        // survive — probing B re-inserts it and may evict A in turn.
        assert!(
            a_cached || !b_cached,
            "the re-touched cloud outlives the untouched one under eviction"
        );
        for path in [a, b, c, d] {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn recent_cloud_survives_a_sweep_within_budget() {
        let _lock = POINTCLOUD_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = PointCloudBudgetEnvGuard::set("128");
        let a = budget_scan("within-a", 7000);
        let b = budget_scan("within-b", 7000);
        let first = load(&a).expect("decode A");
        drop(load(&b).expect("decode B"));
        let again = load(&a).expect("re-read A");
        assert!(
            Arc::ptr_eq(&first, &again),
            "a cloud within the budget stays cached across a sweep"
        );
        for path in [a, b] {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn a_cloud_larger_than_the_budget_is_not_retained() {
        let _lock = POINTCLOUD_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = PointCloudBudgetEnvGuard::set("1");
        let big = budget_scan("oversized", 40_000);
        let first = load(&big).expect("decode oversized");
        let again = load(&big).expect("re-decode oversized");
        assert!(
            !Arc::ptr_eq(&first, &again),
            "a cloud larger than the budget must not be retained"
        );
        let _ = std::fs::remove_file(big);
    }

    /// The budget must not defeat modification-time invalidation: a cloud whose
    /// file stamp changes re-decodes even when it still fits the budget.
    #[test]
    fn a_changed_modification_time_re_decodes_within_budget() {
        let _lock = POINTCLOUD_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = PointCloudBudgetEnvGuard::set("128");
        let path = budget_scan("mtime", 7000);
        let first = load(&path).expect("decode");
        let stamp = std::fs::metadata(&path).unwrap().modified().unwrap();
        set_modified(&path, stamp + std::time::Duration::from_secs(2));
        let again = load(&path).expect("re-decode");
        assert!(
            !Arc::ptr_eq(&first, &again),
            "a new modification time must invalidate the cached cloud"
        );
        let _ = std::fs::remove_file(path);
    }

    /// A memoised decode failure must not outlive its eviction: a corrupt file
    /// caches `None`, and once the budget sweeps that entry away a file that has
    /// since been fixed decodes. The stamp is held constant across the fix so
    /// only eviction — not modification-time invalidation — can trigger retry.
    #[test]
    fn an_evicted_decode_failure_retries_when_the_file_is_fixed() {
        let _lock = POINTCLOUD_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = PointCloudBudgetEnvGuard::set("1");
        let path = budget_scan("late-arrival", 7000);
        let stamp = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, b"not a scan").expect("write corrupt scan");
        set_modified(&path, stamp);
        assert!(load(&path).is_none(), "corrupt file stays None");
        for i in 0..6 {
            let push = budget_scan(&format!("late-push-{i}"), 7000);
            drop(load(&push).expect("push decode"));
            let _ = std::fs::remove_file(push);
        }
        std::fs::write(&path, scan_bytes(99, 7000)).expect("write fixed scan");
        set_modified(&path, stamp);
        let loaded = load(&path).expect("the evicted failure must retry");
        assert_eq!(loaded.positions.len(), 7000);
        let _ = std::fs::remove_file(path);
    }

    /// A lock that a panic poisoned does not stop later reads: the cache
    /// takes the data back from the poisoned lock.
    #[test]
    fn a_poisoned_cache_lock_does_not_stop_later_reads() {
        let path = budget_scan("poisoned", 100);
        let _ = std::thread::spawn(|| {
            let _cache = cloud_cache();
            panic!("a decode bug while the cache is locked");
        })
        .join();
        let cloud = load(&path).expect("the scan reads after the poison");
        assert_eq!(cloud.positions.len(), 100);
        let _ = std::fs::remove_file(path);
    }

    /// The drawing's lookup does not read: the first call gives None and
    /// starts a read on a worker, and the cloud is there when it ends.
    #[test]
    fn cached_does_not_read_and_a_worker_fills_it() {
        let _held = test_held_lock();
        let path = budget_scan("display-read", 50);
        assert!(cached(&path).is_none(), "nothing is read on this thread");
        test_wait_for_read(&path);
        let cloud = cached(&path).expect("the worker read the scan");
        assert_eq!(cloud.positions.len(), 50);
        assert!(test_is_held(&path));
        release_unreferenced(|held| held != path);
        let _ = std::fs::remove_file(path);
    }

    /// A held cloud is for one version of its file: when the file
    /// changes, the drawing gets nothing until a new read ends.
    #[test]
    fn a_held_cloud_of_an_older_file_version_is_not_used() {
        let _held = test_held_lock();
        let path = budget_scan("display-changed", 10);
        assert!(cached(&path).is_none());
        test_wait_for_read(&path);
        assert!(test_is_held(&path));
        cloud_cache().pop(&path);
        set_modified(&path, SystemTime::now() + std::time::Duration::from_secs(5));
        assert!(cached(&path).is_none(), "the old version is not used");
        test_wait_for_read(&path);
        assert!(cached(&path).is_some(), "the new version after its read");
        release_unreferenced(|held| held != path);
        let _ = std::fs::remove_file(path);
    }

    /// The message of a panic, from a literal or a formatted message.
    #[test]
    fn panic_text_gives_the_message() {
        let literal = std::panic::catch_unwind(|| panic!("a reader bug")).unwrap_err();
        assert_eq!(panic_text(literal.as_ref()), "a reader bug");
        let formatted = std::panic::catch_unwind(|| panic!("byte {} is bad", 7)).unwrap_err();
        assert_eq!(panic_text(formatted.as_ref()), "byte 7 is bad");
        let other = std::panic::catch_unwind(|| std::panic::panic_any(7_u8)).unwrap_err();
        assert_eq!(panic_text(other.as_ref()), "the reader stopped");
    }

    static SLOW_READS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn slow_reader(_: &Path) {
        SLOW_READS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    /// Many lookups during a read start one read, not one for each frame.
    #[test]
    fn many_misses_during_a_read_start_one_read() {
        let path = budget_scan("display-one-read", 10);
        for _ in 0..20 {
            request_with(path.clone(), slow_reader);
        }
        test_wait_for_read(&path);
        assert_eq!(SLOW_READS.load(std::sync::atomic::Ordering::SeqCst), 1);
        let _ = std::fs::remove_file(path);
    }

    fn panicking_reader(_: &Path) {
        panic!("a reader bug");
    }

    /// A read that panics is remembered as a file that failed: the next
    /// lookup gives None and does not start a read again.
    #[test]
    fn a_read_that_panics_is_remembered_as_a_failure() {
        let path = budget_scan("display-panic", 10);
        request_with(path.clone(), panicking_reader);
        test_wait_for_read(&path);
        assert!(cached(&path).is_none());
        // A second read would succeed: the file is a good scan.
        test_wait_for_read(&path);
        assert!(
            cached(&path).is_none(),
            "no read starts again for the same file version"
        );
        let _ = std::fs::remove_file(path);
    }

    /// The clouds a drawing shows stay past the budget of the cache, and
    /// go when no drawing refers to their file.
    #[test]
    fn held_clouds_stay_past_the_budget_until_released() {
        let _held = test_held_lock();
        let _lock = POINTCLOUD_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = PointCloudBudgetEnvGuard::set("1");
        let paths: Vec<PathBuf> = (0..5)
            .map(|n| budget_scan(&format!("display-held-{n}"), 7000))
            .collect();
        for path in &paths {
            assert!(cached(path).is_none());
            test_wait_for_read(path);
        }
        let first: Vec<Arc<CloudPoints>> = paths
            .iter()
            .map(|path| cached(path).expect("held past the budget"))
            .collect();
        for (path, cloud) in paths.iter().zip(&first) {
            let again = cached(path).expect("still held");
            assert!(Arc::ptr_eq(cloud, &again), "no second read");
        }
        let keep = paths[0].clone();
        release_unreferenced(|path| path == keep);
        assert!(test_is_held(&paths[0]));
        for path in &paths[1..] {
            assert!(!test_is_held(path));
        }
        release_unreferenced(|_| false);
        for path in paths {
            test_wait_for_read(&path);
            let _ = std::fs::remove_file(path);
        }
    }
}
