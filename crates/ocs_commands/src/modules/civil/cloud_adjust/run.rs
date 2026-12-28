//! One run of the adjustment on a worker: the clouds read and made ready, the
//! pairs fitted and all adjusted together, with progress and Cancel.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use document::Handle;
use glam::DVec3;
use ocs_cloud_align::adjust::{adjust, Adjusted, Mark, NoAdjustment, PairFit, Station};
use ocs_cloud_align::cloud::{Cloud, CloudIndex, Pose};
use ocs_cloud_align::math::{Mat3, Vec3};
use ocs_cloud_align::watch::Watch;

use super::group::Frame;
use super::settings::{Own, Settings};
use crate::modules::civil::cloud_align::run::{thinned, watched, End, Progress, Refusal, Stage, Taken};
use crate::modules::civil::cloud_align::settings::Setting as FitSetting;
use crate::modules::civil::cloud_align::{vec3, Placement};

/// A cloud that takes part.
#[derive(Clone, Debug)]
pub struct Member {
    pub handle: Handle,
    pub taken: Taken,
    pub frame: Frame,
    /// The body it moves with, numbered from 0; none when it is fixed.
    pub body: Option<usize>,
}

/// A target, in drawing units.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub cloud: Handle,
    pub name: String,
    pub at: DVec3,
    pub known: DVec3,
    pub used: bool,
}

/// Everything a run needs, taken from the drawing before it starts.
#[derive(Clone, Debug)]
pub struct Job {
    pub members: Vec<Member>,
    pub targets: Vec<Target>,
    /// Pairs the user left out.
    pub left_out: BTreeSet<(Handle, Handle)>,
    pub settings: Settings,
    pub level_held: bool,
    /// Look for other places where a pair fits.
    pub look_elsewhere: bool,
    /// The length of a drawing unit.
    pub metres: f64,
}

/// All clouds adjusted, and what it was worked out with.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub job: Job,
    pub adjusted: Adjusted,
    pub fits: Vec<PairFit>,
}

/// What a run came to.
#[derive(Clone, Debug)]
pub enum Answer {
    Adjusted(Box<Outcome>),
    Nothing(NoAdjustment),
    /// A cloud could not be read.
    Refused(Refusal),
}

struct Ready {
    cloud: Cloud,
    index: CloudIndex,
}

/// The clouds made ready and the pairs fitted so far, kept while the window
/// is open: leaving out a pair does not fit the others again.
#[derive(Default)]
struct Store {
    clouds: Vec<(String, Arc<Ready>)>,
    /// What the fits were made with, beside the two clouds.
    with: String,
    /// The clouds of the last run, by their keys, in its order.
    order: Vec<String>,
    fits: Vec<PairFit>,
}

#[derive(Clone, Default)]
pub struct Kept(Arc<Mutex<Store>>);

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Kept")
    }
}

impl Kept {
    /// How many pairs are fitted.
    pub fn pairs(&self) -> usize {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).fits.len()
    }
}

fn key(member: &Member, job: &Job) -> String {
    let modified = std::fs::metadata(&member.taken.view.source).and_then(|m| m.modified()).ok();
    let (index, spacing) = (job.settings.fit.index(), job.settings.fit.get(FitSetting::Spacing));
    format!("{} {:?} {modified:?} {index:?} {spacing} {}", member.handle.value(), member.taken, job.metres)
}

/// The cloud at true size with its plan scale beside it, where it lies.
fn ready(member: &Member, job: &Job, progress: &Progress, watch: &Watch<'_>) -> Result<Ready, End> {
    let taken = &member.taken;
    let points = thinned(taken, job.settings.fit.get(FitSetting::Spacing), job.metres, progress)?;
    progress.at(Stage::Preparing);
    let scale = member.frame.plan_scale();
    let first = Vec3::from_array(points[0]);
    let true_size = |p: Vec3| {
        let d = p - first;
        Vec3::new(d.x / scale, d.y / scale, d.z)
    };
    let points = points.into_iter().map(|p| true_size(Vec3::from_array(p)).to_array()).collect();
    let mut cloud = Cloud::from_f64(&taken.view.name, points, taken.scanner.map(|s| true_size(vec3(s * job.metres))));
    let hangs = cloud.origin();
    cloud.set_scale_value(scale);
    cloud.set_pose(Pose { rotation: Mat3::IDENTITY, shift: first + Vec3::new(hangs.x * scale, hangs.y * scale, hangs.z) });
    let index = CloudIndex::build_watched(&cloud, &job.settings.fit.index(), watch)
        .ok_or(End::Cancelled)?
        .map_err(|_| End::Refused(Refusal::BadPoint(taken.view.name.clone())))?;
    Ok(Ready { cloud, index })
}

/// The share of the time the clouds take to be made ready.
const READY_SHARE: f64 = 0.3;

fn work(job: &Job, progress: &Progress, kept: &Kept, watch: &Watch<'_>) -> Result<Result<Outcome, NoAdjustment>, End> {
    let held = || kept.0.lock().unwrap_or_else(|p| p.into_inner());
    let keys: Vec<String> = job.members.iter().map(|m| key(m, job)).collect();
    // what this run does not use is let go before more is read
    held().clouds.retain(|(key, _)| keys.contains(key));
    let mut clouds = Vec::with_capacity(keys.len());
    for (k, (member, key)) in job.members.iter().zip(&keys).enumerate() {
        let known = held().clouds.iter().find(|(kept, _)| kept == key).map(|(_, ready)| Arc::clone(ready));
        let cloud = match known {
            Some(cloud) => cloud,
            None => {
                let part = |k: usize| READY_SHARE * k as f64 / keys.len() as f64;
                let made = Arc::new(ready(member, job, progress, &watch.part(part(k), part(k + 1)))?);
                held().clouds.push((key.clone(), Arc::clone(&made)));
                made
            }
        };
        clouds.push(cloud);
    }
    progress.at(Stage::Fitting);
    let options = job.settings.options(job.level_held, job.look_elsewhere);
    // Only what the fit of a pair hangs on; the fits are in coordinates round
    // the first cloud.
    let with = format!("{:?} {} {} {}", options.fit, options.wide_start, options.wide_step, keys.first().map_or("", String::as_str));
    let mut fits: Vec<PairFit> = {
        let store = held();
        let now = |k: usize| keys.iter().position(|key| *key == store.order[k]);
        let same = |f: &PairFit| Some(f.clone().between(now(f.a)?, now(f.b)?));
        if store.with == with { store.fits.iter().filter_map(same).collect() } else { Vec::new() }
    };
    let stations: Vec<Station<'_>> =
        clouds.iter().zip(&job.members).map(|(c, m)| Station { cloud: &c.cloud, index: &c.index, body: m.body }).collect();
    let place = |handle: Handle| job.members.iter().position(|m| m.handle == handle);
    let accuracy = job.settings.own(Own::TargetAccuracy);
    let marks: Vec<Mark> = job
        .targets
        .iter()
        .filter_map(|t| {
            let (at, known) = (vec3(t.at * job.metres), vec3(t.known * job.metres));
            Some(Mark { station: place(t.cloud)?, at, known, accuracy, used: t.used })
        })
        .collect();
    let left_out = job.left_out.iter().filter_map(|(a, b)| Some((place(*a)?, place(*b)?))).map(|(a, b)| (a.min(b), a.max(b))).collect();
    let done = adjust(&stations, &marks, &left_out, &options, &mut fits, &watch.part(READY_SHARE, 1.0));
    // A run that was stopped leaves the pairs it did fit.
    let mut store = held();
    (store.with, store.order, store.fits) = (with, keys, fits.clone());
    drop(store);
    let done = done.ok_or(End::Cancelled)?;
    Ok(done.map(|adjusted| Outcome { job: job.clone(), adjusted, fits }))
}

/// Does the job. `None` when it was stopped. Reads files and takes long: call
/// it on a worker. The targets of the job must be on clouds that take part.
pub fn run(job: &Job, progress: &Progress, kept: &Kept) -> Option<Answer> {
    match watched(progress, |watch| work(job, progress, kept, watch)) {
        Ok(Ok(outcome)) => Some(Answer::Adjusted(Box::new(outcome))),
        Ok(Err(why)) => Some(Answer::Nothing(why)),
        Err(End::Refused(refusal)) => Some(Answer::Refused(refusal)),
        Err(End::Cancelled) => None,
    }
}

impl Outcome {
    pub fn name(&self, station: usize) -> &str {
        &self.job.members[station].taken.view.name
    }

    /// The move of a cloud, for showing it where it would go.
    pub fn placement(&self, station: usize) -> Placement {
        let base = self.adjusted.base;
        let at = |v: Vec3| DVec3::from(v.to_array());
        let (rotation, shift) = self.job.members[station]
            .body
            .map_or((Mat3::IDENTITY, Vec3::ZERO), |b| (self.adjusted.motions[b].turn, self.adjusted.motions[b].shift));
        Placement { rotation, scale: 1.0, from: at(base), to: at(base + shift) }
    }

    /// Where a cloud goes, in drawing units. Its plan scale stays, and its
    /// heights are not scaled, also when it tips.
    pub fn frame(&self, station: usize) -> Frame {
        let frame = self.job.members[station].frame;
        let place = self.placement(station);
        let scale = frame.plan_scale();
        let turn = |axis: DVec3| {
            let at_true_size = DVec3::new(axis.x / scale, axis.y / scale, axis.z);
            let turned = place.direction(at_true_size);
            DVec3::new(turned.x * scale, turned.y * scale, turned.z)
        };
        Frame { origin: place.drawing_point(frame.origin, self.job.metres), axes: frame.axes.map(turn) }
    }
}
