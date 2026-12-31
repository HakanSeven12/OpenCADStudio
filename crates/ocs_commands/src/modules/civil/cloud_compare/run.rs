//! One comparison on a worker: the points of the cloud, the faces of the
//! surface or the IFC objects, the distances and what they come to.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use document::classes::aec::civil::TinSurface;
use document::Handle;
use glam::DVec3;
use ocs_cloud_align::compare::{compare, normals, CompareOptions, NormalOptions, Places, Value, Why};
use ocs_cloud_align::faces::Faces;
use ocs_cloud_align::math::Vec3;
use rayon::prelude::*;

use super::objects::{ready, Chosen, No, Pick, Ready, Source};
use super::settings::{Kept, Wrong};
use crate::modules::civil::cloud_align::run::{watched, Progress, Stage};
use crate::modules::civil::cutfill::bands::{Bands, Side};
use crate::modules::civil::cutfill_map::{bands, Request};
use crate::scene::model::point_cloud::{self, CloudView};

/// What the cloud is measured to.
#[derive(Clone, Debug)]
pub enum Design {
    /// The surface by its handle and its name.
    Surface { surface: (Handle, String), tin: Arc<TinSurface> },
    /// Objects of attached IFC files.
    Objects(Vec<Source>),
}

/// What is asked for.
#[derive(Clone, Debug)]
pub enum Task {
    Distances { design: Design, options: CompareOptions },
    /// The normals alone, to see the cloud by them.
    Normals(NormalOptions),
}

/// Everything a run needs, taken from the drawing before it starts.
#[derive(Clone, Debug)]
pub struct Job {
    pub view: CloudView,
    /// Where the scanner stood, in drawing units, when that is known.
    pub scanner: Option<DVec3>,
    pub task: Task,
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

/// The numbers of a comparison. Distances are metres, plus above the surface
/// or outside the object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numbers {
    pub count: usize,
    pub mean: f64,
    /// The standard deviation round the mean.
    pub spread: f64,
    pub highest: Extreme,
    pub lowest: Extreme,
}

/// What was found of the normals.
#[derive(Clone, Debug)]
pub struct NormalsFound {
    /// For each point, 127 long; zero where there is none.
    pub values: Vec<[i8; 3]>,
    /// The points with a normal.
    pub good: usize,
    /// The points shown without one, for each reason in the order of
    /// [`Why::ALL`].
    pub left: [usize; Why::ALL.len()],
    /// The mean thickness of the patches of the points with a normal, as a
    /// share of their width.
    pub thickness: f64,
}

/// The IFC objects a cloud was measured to.
#[derive(Clone, Debug)]
pub struct Objects {
    /// The references with what was chosen of them, and their names.
    pub picks: Vec<(Handle, Pick)>,
    pub files: Vec<String>,
    pub ready: Arc<Ready>,
    /// For each point the place of its object among those of `ready`.
    pub owners: Arc<Vec<u32>>,
    /// One for each object; none where no point was measured to it.
    pub numbers: Vec<Option<Numbers>>,
}

impl std::fmt::Debug for Ready {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ready").field("objects", &self.objects).finish_non_exhaustive()
    }
}

impl Objects {
    /// The objects with their numbers.
    pub fn each(&self) -> impl Iterator<Item = (&Chosen, Option<&Numbers>)> {
        self.ready.objects.iter().zip(self.numbers.iter().map(Option::as_ref))
    }

    /// The objects no point was measured to.
    pub fn not_scanned(&self) -> usize {
        self.each().filter(|(o, n)| n.is_none() && !o.empty).count()
    }
}

/// What the cloud was measured to.
#[derive(Clone, Debug)]
pub enum Against {
    /// Its handle and its name.
    Surface(Handle, String),
    Objects(Box<Objects>),
}

impl Against {
    /// It, in a few words.
    pub fn title(&self) -> String {
        match self {
            Against::Surface(_, name) => name.clone(),
            Against::Objects(o) => {
                let n = o.ready.objects.len();
                format!("{n} IFC object{} of {}", if n == 1 { "" } else { "s" }, o.files.join(", "))
            }
        }
    }

    pub fn objects(&self) -> Option<&Objects> {
        if let Against::Objects(o) = self { Some(o) } else { None }
    }

    /// What finds it again in the drawing.
    pub fn kept(&self) -> Kept {
        match self {
            Against::Surface(handle, _) => Kept::Surface(*handle),
            Against::Objects(o) => Kept::Objects(o.picks.clone()),
        }
    }
}

/// The answer to [`Task::Distances`].
#[derive(Clone, Debug)]
pub struct Distances {
    pub design: Against,
    pub options: CompareOptions,
    pub values: Arc<Vec<Value>>,
    /// None when no point was measured.
    pub numbers: Option<Numbers>,
    /// The points without a distance, as in [`NormalsFound`].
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
    pub scanner_known: bool,
    /// The points read, and what the file holds: a very large file is read
    /// thinned out.
    pub points: usize,
    pub in_file: u64,
    /// The classes asked for.
    pub only: Option<BTreeSet<u8>>,
    /// The classes of the points shown; empty for a cloud without classes.
    pub classes: Vec<ClassCount>,
    pub distances: Option<Distances>,
    pub normals: Option<NormalsFound>,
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
    /// There are no faces of IFC objects, and why.
    NoFaces(No),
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

const NONE: Sum = (0, 0.0, 0.0, (f64::MAX, 0), (f64::MIN, 0));

fn join(a: Sum, b: Sum) -> Sum {
    let low = if b.3 .0 < a.3 .0 { b.3 } else { a.3 };
    let high = if b.4 .0 > a.4 .0 { b.4 } else { a.4 };
    (a.0 + b.0, a.1 + b.1, a.2 + b.2, low, high)
}

fn numbers(values: &[Value], at: impl Fn(usize) -> Option<[f64; 3]>) -> Option<Numbers> {
    let of = |(k, share): (usize, &[Value])| {
        let measured = share.iter().enumerate().filter_map(|(i, v)| v.get().ok().map(|d| (d, k * SHARE + i)));
        measured.fold(NONE, |sum, (d, i)| join(sum, (1, d, d * d, (d, i), (d, i))))
    };
    // shares in their order: the same numbers every time
    let shares: Vec<Sum> = values.par_chunks(SHARE).enumerate().map(of).collect();
    from_sum(shares.into_iter().fold(NONE, join), &at)
}

fn from_sum((count, sum, squares, low, high): Sum, at: &impl Fn(usize) -> Option<[f64; 3]>) -> Option<Numbers> {
    let extreme = |(distance, i): (f64, usize)| Some(Extreme { distance, at: at(i)? });
    let mean = sum / count.max(1) as f64;
    let spread = (squares / count.max(1) as f64 - mean * mean).max(0.0).sqrt();
    (count > 0).then_some(())?;
    Some(Numbers { count, mean, spread, highest: extreme(high)?, lowest: extreme(low)? })
}

impl Numbers {
    /// The farthest point outside an object, and the farthest inside; none on a
    /// side where the cloud nowhere is.
    pub fn farthest(&self) -> [Option<Extreme>; 2] {
        [Some(self.highest).filter(|e| e.distance > 0.0), Some(self.lowest).filter(|e| e.distance < 0.0)]
    }
}

/// The numbers of each object: `owners` says which one a value is of.
fn by_object(objects: usize, values: &[Value], owners: &[u32], at: impl Fn(usize) -> Option<[f64; 3]>) -> Vec<Option<Numbers>> {
    let of = |(k, (share, owners)): (usize, (&[Value], &[u32]))| {
        let mut sums: HashMap<u32, Sum> = HashMap::new();
        for (i, (value, owner)) in share.iter().zip(owners).enumerate() {
            if let Ok(d) = value.get() {
                let one = (1, d, d * d, (d, k * SHARE + i), (d, k * SHARE + i));
                sums.entry(*owner).and_modify(|sum| *sum = join(*sum, one)).or_insert(one);
            }
        }
        sums
    };
    // shares in their order: the same numbers every time
    let shares: Vec<HashMap<u32, Sum>> = values.par_chunks(SHARE).zip(owners.par_chunks(SHARE)).enumerate().map(of).collect();
    let mut sums = vec![NONE; objects];
    for (owner, sum) in shares.into_iter().flatten() {
        let own = &mut sums[owner as usize];
        *own = join(*own, sum);
    }
    sums.into_iter().map(|sum| from_sum(sum, &at)).collect()
}

fn normals_found(count_of: usize, point: &(impl Fn(usize) -> Option<Vec3> + Sync), places: &Places) -> NormalsFound {
    // How much a point says: its normal in short, and the thickness.
    let of = |i: usize| match point(i).filter(|p| p.is_finite()) {
        None => Err(Why::NotShown),
        Some(p) => places.normal(p),
    };
    let short = |v: f64| (v * 127.0).round() as i8;
    let mut values = vec![[0i8; 3]; count_of];
    let shares: Vec<(usize, f64, Vec<Why>)> = values
        .par_chunks_mut(SHARE)
        .enumerate()
        .map(|(k, share)| {
            let (mut good, mut thick, mut why) = (0, 0.0, Vec::new());
            for (i, value) in share.iter_mut().enumerate() {
                match of(k * SHARE + i) {
                    Ok(flat) => {
                        *value = [short(flat.normal.x), short(flat.normal.y), short(flat.normal.z)];
                        good += 1;
                        thick += flat.thickness;
                    }
                    Err(reason) => why.push(reason),
                }
            }
            (good, thick, why)
        })
        .collect();
    let good: usize = shares.iter().map(|s| s.0).sum();
    let thickness = shares.iter().map(|s| s.1).sum::<f64>() / good.max(1) as f64;
    let left = count(shares.into_par_iter().flat_map_iter(|s| s.2));
    NormalsFound { values, good, left, thickness }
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
        // A point left out by its class is as good as not there: it helps no
        // normal and no mean either.
        let left_out = |i: usize| found.as_ref().zip(job.only.as_ref()).is_some_and(|(of, only)| !only.contains(&of[i]));
        let point = |i: usize| (!left_out(i)).then(|| shown.at(i)).flatten().map(|p| vec3(DVec3::from(p) * job.metres));
        let scanner = job.scanner.map(|s| vec3(s * job.metres));
        let mut out = Outcome {
            view: job.view.clone(),
            scanner_known: scanner.is_some(),
            points,
            in_file: file.total.max(points as u64),
            only: job.only.clone(),
            classes: found.as_ref().map_or(Vec::new(), |of| class_counts(of, |i| shown.at(i).is_some(), job.only.as_ref())),
            distances: None,
            normals: None,
        };
        progress.at(Stage::Fitting);
        let places = match &job.task {
            Task::Normals(options) => Some(normals(points, point, options, scanner, watch)?),
            Task::Distances { design, options } => {
                let found = match design {
                    Design::Surface { surface, tin } => {
                        let tin = crate::entities::civil::engine_tin_of(tin);
                        let corner = |p: ocs_tin::Vector3| vec3(DVec3::new(p.x, p.y, p.z) * job.metres);
                        let triangles: Vec<[Vec3; 3]> = tin.drawn_triangles().into_iter().map(|t| t.map(corner)).collect();
                        if triangles.is_empty() {
                            return Some(Answer::NoSurface);
                        }
                        let faces = Faces::upward(&triangles);
                        (compare(points, point, &faces, options, scanner, watch)?, Against::Surface(surface.0, surface.1.clone()))
                    }
                    Design::Objects(sources) => {
                        progress.at(Stage::Preparing);
                        let ready = match ready(sources, job.metres, &progress.stop, &watch.part(0.0, 0.3)) {
                            Ok(ready) => ready,
                            Err(No::Stopped) => return None,
                            Err(no) => return Some(Answer::NoFaces(no)),
                        };
                        progress.at(Stage::Fitting);
                        let mut found = compare(points, point, &ready.faces, options, scanner, &watch.part(0.3, 1.0))?;
                        let owners = found.owners.take().unwrap_or_default();
                        let numbers = by_object(ready.objects.len(), &found.values, &owners, |i| shown.at(i));
                        let of = |s: &Source| (s.insert, s.pick.clone());
                        let objects = Objects { picks: sources.iter().map(of).collect(), files: sources.iter().map(|s| s.name.clone()).collect(), ready, owners: Arc::new(owners), numbers };
                        (found, Against::Objects(Box::new(objects)))
                    }
                };
                let (found, design) = found;
                let left = count(found.values.par_iter().filter_map(|v| v.get().err()));
                let numbers = numbers(&found.values, |i| shown.at(i));
                out.distances = Some(Distances { design, options: *options, values: Arc::new(found.values), numbers, left });
                found.places
            }
        };
        out.normals = places.map(|places| normals_found(points, &point, &places));
        // The measuring knows no classes: what it was not given is hidden, or
        // left out by its class.
        let by_class = out.left_out();
        let hidden = out.distances.iter_mut().map(|d| &mut d.left).chain(out.normals.iter_mut().map(|n| &mut n.left));
        let used = hidden.map(|left| {
            let nothing = left[Why::NotShown as usize] == points;
            left[Why::NotShown as usize] -= by_class;
            !nothing
        });
        if !used.fold(true, |all, one| all && one) {
            return Some(if by_class > 0 { Answer::NoneOfClass } else { Answer::Empty });
        }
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
    /// The points of each IFC object that are within the tolerance; none for a
    /// surface.
    pub within: Vec<usize>,
    /// The distances are to IFC objects: outside them and inside, not above
    /// and below.
    pub objects: bool,
    /// The lowest and the highest distance, plus above the surface.
    pub range: (f64, f64),
}

impl Painted {
    /// The colours of the classes for `request`, and how many points each has.
    pub fn of(distances: &Distances, request: Request) -> Result<Painted, Wrong> {
        let range = distances.numbers.map_or((0.0, 0.0), |n| (n.lowest.distance, n.highest.distance));
        // The limits are read already: what is left is a step that is too small.
        let bands = bands(&request, (-range.1, -range.0), 1.0).map_err(|_| Wrong::SmallStep)?;
        let mut painted = Painted { request, bands, counts: Vec::new(), within: Vec::new(), objects: distances.design.objects().is_some(), range };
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
        if let Some(objects) = distances.design.objects() {
            let within: Vec<bool> = painted.bands.classes().iter().map(|c| c.side == Side::Within).collect();
            let of = |(values, owners): (&[Value], &[u32])| {
                let mut counts: HashMap<u32, usize> = HashMap::new();
                let fine = values.iter().zip(owners).filter(|(v, _)| v.get().is_ok_and(|d| within[painted.class(d)]));
                fine.for_each(|(_, owner)| *counts.entry(*owner).or_default() += 1);
                counts
            };
            let shares: Vec<HashMap<u32, usize>> = distances.values.par_chunks(SHARE).zip(objects.owners.par_chunks(SHARE)).map(of).collect();
            painted.within = vec![0; objects.numbers.len()];
            shares.into_iter().flatten().for_each(|(owner, n)| painted.within[owner as usize] += n);
        }
        Ok(painted)
    }

    /// The class of a distance above (plus) or below the surface, or outside
    /// (plus) or inside an object.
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
