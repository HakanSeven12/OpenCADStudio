//! One comparison on a worker: the points of the cloud, the faces of the
//! surface, the distances and what they come to.

use std::collections::BTreeSet;
use std::sync::Arc;

use document::classes::aec::civil::TinSurface;
use document::Handle;
use glam::DVec3;
use ocs_cloud_align::compare::{compare, CompareOptions, Value, Why};
use ocs_cloud_align::faces::Faces;
use ocs_cloud_align::math::Vec3;
use rayon::prelude::*;

use super::settings::Wrong;
use crate::modules::civil::cloud_align::run::{watched, Progress, Stage};
use crate::modules::civil::cutfill::bands::{Bands, Side};
use crate::modules::civil::cutfill_map::{bands, Request};
use crate::scene::model::point_cloud::{self, CloudView};

/// Everything a run needs, taken from the drawing before it starts.
#[derive(Clone, Debug)]
pub struct Job {
    pub view: CloudView,
    /// The surface by its handle and its name.
    pub surface: (Handle, String),
    pub tin: Arc<TinSurface>,
    pub options: CompareOptions,
    /// The classes to use, all when none is chosen. A cloud without classes is
    /// used whole.
    pub only: Option<BTreeSet<u8>>,
    /// The length of a drawing unit.
    pub metres: f64,
}

/// The highest or the lowest distance, and where it is in the drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extreme {
    pub distance: f64,
    pub at: [f64; 3],
}

/// The numbers of a comparison. Distances are metres, plus above the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numbers {
    pub count: usize,
    pub mean: f64,
    /// The standard deviation round the mean.
    pub spread: f64,
    pub highest: Extreme,
    pub lowest: Extreme,
}

/// The distances of the points and what they come to.
#[derive(Clone, Debug)]
pub struct Distances {
    /// Its handle and its name.
    pub surface: (Handle, String),
    pub options: CompareOptions,
    pub values: Arc<Vec<Value>>,
    /// None when no point was measured.
    pub numbers: Option<Numbers>,
    /// The points without a distance, for each reason in the order of
    /// [`Why::ALL`].
    pub left: [usize; Why::ALL.len()],
}

/// The points a cloud shows of one class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassCount {
    pub class: u8,
    pub points: usize,
    pub used: bool,
}

/// What a run came to.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub view: CloudView,
    /// The points read, and what the file holds: a very large file is read
    /// thinned out.
    pub points: usize,
    pub in_file: u64,
    /// The classes asked for.
    pub only: Option<BTreeSet<u8>>,
    /// The classes of the points shown; empty for a cloud without classes.
    pub classes: Vec<ClassCount>,
    pub distances: Distances,
}

#[derive(Clone, Debug)]
pub enum Answer {
    Done(Box<Outcome>),
    /// The file of the cloud could not be read.
    Unread,
    /// The cloud shows no points.
    Empty,
    /// No point shown has a class that was chosen.
    NoneOfClass,
    /// The surface has no triangles.
    NoSurface,
}

impl Outcome {
    /// The points shown that were left out by their class.
    pub fn left_out(&self) -> usize {
        self.classes.iter().filter(|c| !c.used).map(|c| c.points).sum()
    }
}

/// How many points `shown` says of each class.
fn class_counts(values: &[u8], shown: impl Fn(usize) -> bool + Sync, only: Option<&BTreeSet<u8>>) -> Vec<ClassCount> {
    let of = |(k, share): (usize, &[u8])| {
        let mut counts = [0usize; 256];
        share.iter().enumerate().filter(|(i, _)| shown(k * SHARE + i)).for_each(|(_, c)| counts[usize::from(*c)] += 1);
        counts
    };
    let add = |mut a: [usize; 256], b: [usize; 256]| {
        a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        a
    };
    let counts = values.par_chunks(SHARE).enumerate().map(of).reduce(|| [0; 256], add);
    let some = (0..=u8::MAX).zip(counts).filter(|(_, points)| *points > 0);
    some.map(|(class, points)| ClassCount { class, points, used: only.is_none_or(|only| only.contains(&class)) }).collect()
}

/// How many points one thread takes at a time.
const SHARE: usize = 1 << 16;

fn vec3(v: DVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Counts by reason, in the order of [`Why::ALL`].
fn count(reasons: impl ParallelIterator<Item = Why>) -> [usize; Why::ALL.len()] {
    let add = |mut a: [usize; Why::ALL.len()], b: [usize; Why::ALL.len()]| {
        a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        a
    };
    let one = |mut a: [usize; Why::ALL.len()], why: Why| {
        a[why as usize] += 1;
        a
    };
    reasons.fold(|| [0; Why::ALL.len()], one).reduce(|| [0; Why::ALL.len()], add)
}

/// What is added up of some points: how many, their sum and that of their
/// squares, the lowest and the highest with their places.
type Sum = (usize, f64, f64, (f64, usize), (f64, usize));

fn numbers(values: &[Value], at: impl Fn(usize) -> Option<[f64; 3]>) -> Option<Numbers> {
    const NONE: Sum = (0, 0.0, 0.0, (f64::MAX, 0), (f64::MIN, 0));
    let join = |a: Sum, b: Sum| {
        let low = if b.3 .0 < a.3 .0 { b.3 } else { a.3 };
        let high = if b.4 .0 > a.4 .0 { b.4 } else { a.4 };
        (a.0 + b.0, a.1 + b.1, a.2 + b.2, low, high)
    };
    let of = |(k, share): (usize, &[Value])| {
        let measured = share.iter().enumerate().filter_map(|(i, v)| v.get().ok().map(|d| (d, k * SHARE + i)));
        measured.fold(NONE, |sum, (d, i)| join(sum, (1, d, d * d, (d, i), (d, i))))
    };
    // shares in their order: the same numbers every time
    let shares: Vec<Sum> = values.par_chunks(SHARE).enumerate().map(of).collect();
    let (count, sum, squares, low, high) = shares.into_iter().fold(NONE, join);
    let extreme = |(distance, i): (f64, usize)| Some(Extreme { distance, at: at(i)? });
    let mean = sum / count.max(1) as f64;
    let spread = (squares / count.max(1) as f64 - mean * mean).max(0.0).sqrt();
    (count > 0).then_some(())?;
    Some(Numbers { count, mean, spread, highest: extreme(high)?, lowest: extreme(low)? })
}

/// Does the job. `None` when it was stopped. Reads files and takes long: call
/// it on a worker.
pub fn run(job: &Job, progress: &Progress) -> Option<Answer> {
    watched(progress, |watch| {
        progress.at(Stage::Reading);
        let Some(file) = point_cloud::load(&job.view.source) else { return Some(Answer::Unread) };
        if watch.stopped() {
            return None;
        }
        let shown = job.view.shown(&file);
        let points = file.positions.len();
        let found = point_cloud::classes::of(&job.view.source, &file).map(|c| c.values);
        // A point left out by its class is as good as not there.
        let left_out = |i: usize| found.as_ref().zip(job.only.as_ref()).is_some_and(|(of, only)| !only.contains(&of[i]));
        let point = |i: usize| (!left_out(i)).then(|| shown.at(i)).flatten().map(|p| vec3(DVec3::from(p) * job.metres));
        progress.at(Stage::Fitting);
        let tin = crate::entities::civil::engine_tin_of(&job.tin);
        let corner = |p: ocs_tin::Vector3| vec3(DVec3::new(p.x, p.y, p.z) * job.metres);
        let triangles: Vec<[Vec3; 3]> = tin.drawn_triangles().into_iter().map(|t| t.map(corner)).collect();
        if triangles.is_empty() {
            return Some(Answer::NoSurface);
        }
        let values = compare(points, point, &Faces::upward(&triangles), &job.options, watch)?;
        let left = count(values.par_iter().filter_map(|v| v.get().err()));
        let numbers = numbers(&values, |i| shown.at(i));
        let mut out = Outcome {
            view: job.view.clone(),
            points,
            in_file: file.total.max(points as u64),
            only: job.only.clone(),
            classes: found.as_ref().map_or(Vec::new(), |of| class_counts(of, |i| shown.at(i).is_some(), job.only.as_ref())),
            distances: Distances { surface: job.surface.clone(), options: job.options, values: Arc::new(values), numbers, left },
        };
        // The measuring knows no classes: what it was not given is hidden, or
        // left out by its class.
        let by_class = out.left_out();
        let hidden = &mut out.distances.left[Why::NotShown as usize];
        if *hidden == points {
            return Some(if by_class > 0 { Answer::NoneOfClass } else { Answer::Empty });
        }
        *hidden -= by_class;
        Some(Answer::Done(Box::new(out)))
    })
}

/// The grey of a point without a distance: darker than that of any class.
pub const NOT_MEASURED: [u8; 3] = [95, 95, 95];

/// The distances in colours.
#[derive(Debug)]
pub struct Painted {
    /// How it was asked for, in metres.
    pub request: Request,
    /// The classes, over the design less the cloud.
    pub bands: Bands,
    /// The points in each class.
    pub counts: Vec<usize>,
    /// The lowest and the highest distance, plus above the surface.
    pub range: (f64, f64),
}

impl Painted {
    /// The colours of the classes for `request`, and how many points each has.
    pub fn of(distances: &Distances, request: Request) -> Result<Painted, Wrong> {
        let range = distances.numbers.map_or((0.0, 0.0), |n| (n.lowest.distance, n.highest.distance));
        // The limits are read already: what is left is a step that is too small.
        let bands = bands(&request, (-range.1, -range.0), 1.0).map_err(|_| Wrong::SmallStep)?;
        let mut painted = Painted { request, bands, counts: Vec::new(), range };
        let classes = painted.bands.classes().len();
        let add = |mut a: Vec<usize>, b: Vec<usize>| {
            a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
            a
        };
        painted.counts = distances
            .values
            .par_chunks(SHARE)
            .map(|share| {
                let mut counts = vec![0; classes];
                share.iter().filter_map(|v| v.get().ok()).for_each(|d| counts[painted.class(d)] += 1);
                counts
            })
            .reduce(|| vec![0; classes], add);
        Ok(painted)
    }

    /// The class of a distance above (plus) or below the surface.
    pub fn class(&self, distance: f64) -> usize {
        self.bands.class_of(-distance)
    }

    /// The colour of a distance.
    pub fn colour(&self, distance: f64) -> [u8; 3] {
        let c = self.bands.classes()[self.class(distance)].colour;
        [c.red, c.green, c.blue]
    }

    /// The points above the tolerance, within it and below it.
    pub fn sides(&self) -> [usize; 3] {
        let of = |side: Side| self.bands.classes().iter().zip(&self.counts).filter(|(c, _)| c.side == side).map(|(_, n)| n).sum();
        [of(Side::Cut), of(Side::Within), of(Side::Fill)]
    }

    /// The place in the palette of every point, and the palette: the classes,
    /// then the grey of a point without a distance.
    pub fn points(&self, values: &[Value]) -> (Vec<u8>, Vec<[u8; 3]>) {
        let mut palette: Vec<[u8; 3]> = self.bands.classes().iter().map(|c| [c.colour.red, c.colour.green, c.colour.blue]).collect();
        let none = palette.len() as u8;
        palette.push(NOT_MEASURED);
        (values.par_iter().map(|v| v.get().map_or(none, |d| self.class(d) as u8)).collect(), palette)
    }
}
