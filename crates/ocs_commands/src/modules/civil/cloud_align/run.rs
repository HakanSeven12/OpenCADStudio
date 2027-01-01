//! One run of the fit on a worker: the points read from the clouds' files,
//! their search trees and normals, and the fit, with progress and Cancel.

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use glam::DVec3;
use ocs_cloud_align::cloud::{thin_indices, Cloud, CloudIndex};
use ocs_cloud_align::fine_fit::{self, EqualPlace, FineFitOutcome, FineFitResult, Note, PlacedScan, PoseAccuracy, Reason, WeakDirection};
use ocs_cloud_align::watch::Watch;

use super::settings::{Choices, Setting, Settings};
use super::{vec3, Placement};
use crate::scene::model::point_cloud::{self, CloudView};

/// A cloud that takes part.
#[derive(Clone, Debug)]
pub struct Taken {
    pub view: CloudView,
    /// Where its scanner stood, in drawing units, when that is known.
    pub scanner: Option<DVec3>,
}

/// Everything a run needs, taken from the drawing before it starts.
#[derive(Clone, Debug)]
pub struct Job {
    pub moving: Taken,
    pub onto: Vec<Taken>,
    pub start: Placement,
    pub settings: Settings,
    pub choices: Choices,
    /// The length of a drawing unit.
    pub metres: f64,
}

/// What a run is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Reading,
    Preparing,
    Fitting,
}

/// The progress of a run, and the way to stop it.
#[derive(Debug, Default)]
pub struct Progress {
    pub stop: Arc<AtomicBool>,
    /// Per cent, as the status bar shows it.
    pub percent: Arc<AtomicU16>,
    stage: AtomicU8,
}

impl Progress {
    pub fn stage(&self) -> Stage {
        match self.stage.load(Ordering::Relaxed) {
            0 => Stage::Reading,
            1 => Stage::Preparing,
            _ => Stage::Fitting,
        }
    }

    pub(crate) fn at(&self, stage: Stage) {
        self.stage.store(stage as u8, Ordering::Relaxed);
    }
}

/// A fit with its numbers. Lengths are metres, turns radians.
#[derive(Clone, Debug)]
pub struct Fitted {
    pub place: Placement,
    /// The root of the mean square of the misses.
    pub rms: f64,
    /// The share of the cloud that found its partner.
    pub overlap: f64,
    pub accuracy: PoseAccuracy,
    /// The directions nothing holds.
    pub loose: Vec<WeakDirection>,
    /// How far the cloud lies from where the picks put it.
    pub from_picks: Option<f64>,
}

impl Fitted {
    fn of(r: &FineFitResult, origin: ocs_cloud_align::math::Vec3) -> Self {
        Self {
            place: Placement::of(&r.pose, r.scale, origin),
            rms: r.residual.rms,
            overlap: r.overlap_share,
            accuracy: r.accuracies,
            loose: r.weak_directions.clone(),
            from_picks: None,
        }
    }

    fn of_place(p: &EqualPlace, scale: f64, origin: ocs_cloud_align::math::Vec3) -> Self {
        Self {
            place: Placement::of(&p.pose, scale, origin),
            rms: p.residual.rms,
            overlap: p.overlap_share,
            accuracy: p.accuracies,
            loose: p.weak_directions.clone(),
            from_picks: Some(p.from_start),
        }
    }
}

/// Why nothing was placed.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    Fit(Reason),
    /// Still moving when the rounds ran out: metres and radians.
    StillMoving { moved: f64, turned: f64 },
    /// The file of the cloud of this name could not be read.
    Unread(String),
    /// The cloud of this name shows no points.
    Empty(String),
    /// The cloud of this name holds a point that is not a number.
    BadPoint(String),
}

/// What a run came to.
#[derive(Clone, Debug)]
pub enum Answer {
    /// One place. When a direction of it is loose, the user has to say that
    /// it was checked.
    Fits { fit: Box<Fitted>, notes: Vec<Note> },
    /// Several places, and the clouds do not show which.
    Places {
        places: Vec<Fitted>,
        /// Fitted too, and clearly worse.
        worse: Vec<Fitted>,
        /// Whether it is known where the scanners stood.
        scanners_known: bool,
        /// Which place alone agrees with the picks.
        near_picks: Option<usize>,
    },
    Refused(Refusal),
}

/// A cloud made ready for the fit.
pub(super) struct Ready {
    cloud: Cloud,
    index: CloudIndex,
}

/// A cloud made ready, with the name it is kept under.
type Named = (String, Arc<Ready>);

/// The clouds made ready so far, kept while the window is open.
#[derive(Clone, Default)]
pub struct Kept(pub(super) Arc<Mutex<Vec<Named>>>);

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Kept")
    }
}

/// How a run ends without an answer.
pub(crate) enum End {
    Cancelled,
    Refused(Refusal),
}

/// When the file of a cloud was written; none for one that must not be asked:
/// its path comes from the drawing.
pub(crate) fn written(source: &std::path::Path) -> Option<std::time::SystemTime> {
    if !crate::servers::allowed(&source.to_string_lossy()) {
        return None;
    }
    std::fs::metadata(source).and_then(|m| m.modified()).ok()
}

/// What makes a kept cloud the one a run needs.
fn key(taken: &Taken, moving: bool, settings: &Settings, metres: f64) -> String {
    let modified = written(&taken.view.source);
    let index = settings.index();
    format!("{:?} {moving} {modified:?} {index:?} {} {metres}", taken, settings.get(Setting::Spacing))
}

/// The points of a cloud where they lie, in metres, one for every `spacing`.
pub(crate) fn thinned(taken: &Taken, spacing: f64, metres: f64, progress: &Progress) -> Result<Vec<[f64; 3]>, End> {
    let name = || taken.view.name.clone();
    progress.at(Stage::Reading);
    let file = point_cloud::load(&taken.view.source).ok_or_else(|| End::Refused(Refusal::Unread(name())))?;
    let points = taken
        .view
        .points(&file, |_, _| true, |w| Some(w.map(|v| v * metres)), &progress.stop)
        .ok_or(End::Cancelled)?;
    let points: Vec<[f64; 3]> = points.into_iter().map(|(p, _)| p).collect();
    if points.is_empty() {
        return Err(End::Refused(Refusal::Empty(name())));
    }
    progress.at(Stage::Preparing);
    // Round the first point, so that the cells do not come out of large
    // coordinates.
    let first = ocs_cloud_align::math::Vec3::from_array(points[0]);
    let near: Vec<_> = points.iter().map(|p| ocs_cloud_align::math::Vec3::from_array(*p) - first).collect();
    Ok(thin_indices(&near, spacing).into_iter().map(|i| points[i as usize]).collect())
}

fn ready(taken: &Taken, moving: bool, job: &Job, progress: &Progress, watch: &Watch<'_>) -> Result<Ready, End> {
    let points = thinned(taken, job.settings.get(Setting::Spacing), job.metres, progress)?;
    let scanner = taken.scanner.map(|s| vec3(s * job.metres));
    let cloud = if moving {
        Cloud::from_f64(&taken.view.name, points, scanner)
    } else {
        Cloud::placed(&taken.view.name, points, scanner)
    };
    let index = CloudIndex::build_watched(&cloud, &job.settings.index(), watch)
        .ok_or(End::Cancelled)?
        .map_err(|_| End::Refused(Refusal::BadPoint(taken.view.name.clone())))?;
    Ok(Ready { cloud, index })
}

/// The share of the time the clouds take to be made ready.
const READY_SHARE: f64 = 0.3;

fn work(job: &Job, progress: &Progress, kept: &Kept, watch: &Watch<'_>) -> Result<Answer, End> {
    let wanted: Vec<(&Taken, bool)> = std::iter::once((&job.moving, true)).chain(job.onto.iter().map(|t| (t, false))).collect();
    let keys: Vec<String> = wanted.iter().map(|(taken, moving)| key(taken, *moving, &job.settings, job.metres)).collect();
    let held = || kept.0.lock().unwrap_or_else(|p| p.into_inner());
    // what this run does not use is let go before more is read
    held().retain(|(key, _)| keys.contains(key));
    let mut clouds = Vec::with_capacity(wanted.len());
    for (k, ((taken, moving), key)) in wanted.iter().zip(&keys).enumerate() {
        let known = held().iter().find(|(kept, _)| kept == key).map(|(_, ready)| Arc::clone(ready));
        let cloud = match known {
            Some(cloud) => cloud,
            None => {
                let part = |k: usize| READY_SHARE * k as f64 / wanted.len() as f64;
                let made = Arc::new(ready(taken, *moving, job, progress, &watch.part(part(k), part(k + 1)))?);
                held().push((key.clone(), Arc::clone(&made)));
                made
            }
        };
        clouds.push(cloud);
    }
    progress.at(Stage::Fitting);
    let (moving, onto) = clouds.split_first().ok_or(End::Cancelled)?;
    let targets: Vec<PlacedScan<'_>> = onto.iter().map(|r| PlacedScan { cloud: &r.cloud, index: &r.index }).collect();
    let origin = moving.cloud.origin();
    let outcome = fine_fit::fit_watched(
        &moving.cloud,
        &moving.index,
        &targets,
        job.start.pose_about(origin),
        &job.settings.fit(&job.choices),
        &watch.part(READY_SHARE, 1.0),
    );
    Ok(match outcome {
        FineFitOutcome::Found(r) => Answer::Fits { fit: Box::new(Fitted::of(&r, origin)), notes: r.notes },
        FineFitOutcome::NotSettled(n) => Answer::Refused(Refusal::StillMoving { moved: n.moved, turned: n.turned }),
        FineFitOutcome::Ambiguous(a) => {
            let all = |places: &[EqualPlace]| places.iter().map(|p| Fitted::of_place(p, a.first.scale, origin)).collect();
            Answer::Places {
                places: all(&a.places),
                worse: all(&a.worse),
                scanners_known: a.scanners_known,
                near_picks: a.agrees_with_picks,
            }
        }
        FineFitOutcome::NotFound(n) => Answer::Refused(Refusal::Fit(n.reason)),
        FineFitOutcome::Cancelled => return Err(End::Cancelled),
    })
}

/// Says that the work ended when it is dropped.
struct Done<'a>(&'a AtomicBool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// Runs `work`, whose watch counts tenths of a per cent, with its progress
/// shown in per cent.
pub(crate) fn watched<T>(progress: &Progress, work: impl FnOnce(&Watch<'_>) -> T) -> T {
    let permille = AtomicU16::new(0);
    let working = AtomicBool::new(true);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while working.load(Ordering::Relaxed) {
                progress.percent.store(permille.load(Ordering::Relaxed) / 10, Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        // Also when the fit panics: the scope waits for the thread above.
        let _done = Done(&working);
        work(&Watch::new(&progress.stop, &permille))
    })
}

/// Does the job. `None` when it was stopped. Reads files and takes long: call
/// it on a worker.
pub fn run(job: &Job, progress: &Progress, kept: &Kept) -> Option<Answer> {
    match watched(progress, |watch| work(job, progress, kept, watch)) {
        Ok(answer) => Some(answer),
        Err(End::Refused(refusal)) => Some(Answer::Refused(refusal)),
        Err(End::Cancelled) => None,
    }
}
