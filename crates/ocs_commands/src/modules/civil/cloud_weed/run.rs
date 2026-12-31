//! One weeding on a worker: the points read from the cloud's file, the ones
//! that stay, and the new file, with the classes as they are in OCS now.

use std::path::PathBuf;
use std::sync::Arc;

use ocs_cloud_align::math::Vec3;
use ocs_cloud_align::watch::Watch;
use ocs_cloud_align::weed::{weed, Rule, WeedOptions, Weeded};

use crate::modules::civil::cloud_align::run::{watched, Progress, Stage};
use crate::scene::model::point_cloud::las::copy::{Failed, Points, Source};
use crate::scene::model::point_cloud::{self, classes, CloudPoints, CloudView};

/// Everything a run needs, taken from the drawing before it starts.
#[derive(Clone, Debug)]
pub struct Job {
    pub view: CloudView,
    /// In metres where the cloud is placed; none for a copy with every point.
    pub options: Option<WeedOptions>,
    /// What is done with each class.
    pub rules: [Rule; 256],
    /// The length of a drawing unit.
    pub metres: f64,
    /// The new file.
    pub to: PathBuf,
    /// A file of that name is to be written over.
    pub write_over: bool,
}

/// What a run came to.
#[derive(Clone)]
pub struct Outcome {
    pub to: PathBuf,
    /// The new cloud, read again from its file.
    pub cloud: Arc<CloudPoints>,
    /// The points the old file holds.
    pub before: u64,
    /// Those of them that it says are not to be used.
    pub withheld: usize,
    /// Those that OCS did not show, as it reads a very large file thinned out,
    /// and whose class found in OCS is not known. A copy keeps them with the
    /// class of the file; else they are left out.
    pub unseen: usize,
    pub weeded: Weeded,
    /// Every point was kept: a copy.
    pub every: bool,
    /// The classes found in OCS were written.
    pub classes_written: bool,
    /// The new file is in a newer format, for its classes.
    pub newer: bool,
}

impl std::fmt::Debug for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {} of {}", self.to, self.weeded.kept.len(), self.before)
    }
}

#[derive(Debug)]
pub enum Answer {
    Done(Box<Outcome>),
    /// Every point is of a class left out, or not to be used.
    Nothing,
    Failed(Failed),
}

/// Does the job. `None` when it was stopped: then there is no new file. Reads
/// and writes files and takes long: call it on a worker.
pub fn run(job: &Job, progress: &Progress) -> Option<Answer> {
    watched(progress, |watch| {
        let done = attempt(job, progress, watch);
        match done {
            Ok(done) => Some(done),
            Err(Failed::Stopped) => None,
            Err(why) => Some(Answer::Failed(why)),
        }
    })
}

fn attempt(job: &Job, progress: &Progress, watch: &Watch<'_>) -> Result<Answer, Failed> {
    let part = |from: f64, to: f64| {
        let step = watch.part(from, to);
        move |share: f64| {
            step.at(share);
            !step.stopped()
        }
    };
    progress.at(Stage::Reading);
    let source_path = &job.view.source;
    let mut source = Source::open(source_path)?;
    let mut points = source.points(&part(0.0, 0.1))?;
    let mut not_used = vec![false; points.at.len()];
    points.withheld.iter().for_each(|i| not_used[*i as usize] = true);
    // Classes found in OCS are kept beside the points it shows, not in the file.
    let shown = point_cloud::load(source_path).ok_or(Failed::Unread)?;
    let found = classes::get(source_path, shown.positions.len());
    let shown_before = shown.total;
    drop(shown);
    let mut unseen = 0;
    if let Some(found) = &found {
        let (order, step) = source.order()?;
        if step > 1 {
            for (_, not_used) in not_used.iter_mut().enumerate().filter(|(i, _)| !(*i as u64).is_multiple_of(step)) {
                unseen += usize::from(!*not_used);
                *not_used = true;
            }
        }
        order.iter().zip(found.values.iter()).for_each(|(i, class)| points.classes[*i as usize] = *class);
    }
    if watch.stopped() {
        return Err(Failed::Stopped);
    }

    progress.at(Stage::Preparing);
    let count = points.at.len();
    let weeded = if let Some(options) = &job.options {
        weeded(job, options, &source, &points, &not_used, &watch.part(0.1, 0.8)).ok_or(Failed::Stopped)?
    } else {
        Weeded { kept: (0..count as u32).collect(), at_edges: 0, not_flat: 0.0, left_out: 0, closest: None, typical: None, density: None }
    };
    if weeded.kept.is_empty() {
        return Ok(Answer::Nothing);
    }

    progress.at(Stage::Fitting);
    let class = |i: u32| points.classes[i as usize];
    let class: Option<&dyn Fn(u32) -> u8> = if found.is_some() { Some(&class) } else { None };
    let written = source.save(&weeded.kept, class, &job.to, job.write_over, &part(0.8, 0.95))?;
    let cloud = point_cloud::load(&job.to).ok_or(Failed::Unread)?;
    Ok(Answer::Done(Box::new(Outcome {
        to: job.to.clone(),
        cloud,
        before: shown_before,
        withheld: points.withheld.len(),
        unseen,
        weeded,
        every: job.options.is_none(),
        classes_written: found.is_some(),
        newer: written.newer,
    })))
}

/// The points that stay, where the cloud is placed.
fn weeded(job: &Job, options: &WeedOptions, source: &Source, points: &Points, not_used: &[bool], watch: &Watch<'_>) -> Option<Weeded> {
    let scale = source.scale();
    // From the integers, so that no digit is lost to large coordinates.
    let point = |i: usize| {
        let at = points.at[i];
        let v = job.view.turned(&[0, 1, 2].map(|k| f64::from(at[k]) * scale[k]));
        (!not_used[i]).then(|| Vec3::new(v[0], v[1], v[2]) * job.metres)
    };
    let rule = |i: usize| job.rules[usize::from(points.classes[i])];
    weed(points.at.len(), point, rule, options, watch)
}
