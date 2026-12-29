//! The points that the cloud of a large file leaves out, for the places that a
//! view is close to.
//!
//! A file with more points than a cloud has room for is gone over whole and
//! thinned evenly. On the way, this notes which places of the plan each run of
//! its points touches, so that the points of a few places are read later from
//! those runs alone. A run is a block of the file, or some chunks of it when
//! it is compressed. Nothing is written: the notes are of a few megabytes, and
//! go with the cloud.

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::par::prelude::*;

use super::{eight_bits, intensity, shade, Head, Tiles, BLOCK, UNPACKED};

/// The fewest points in a run of chunks, so that a file in very small ones
/// does not take much to note.
pub(super) const LEAST: u64 = 1 << 13;

/// Points of a file that follow each other.
pub(super) struct Run {
    pub first: u64,
    pub points: u64,
    /// Where they are in the file.
    pub bytes: Range<u64>,
    /// The chunks they are in, when they are compressed.
    pub chunks: Range<usize>,
}

/// The points of a tile of the plan: their box and how many.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    bounds: [[f64; 3]; 2],
    points: u64,
}

impl Place {
    const NONE: Self = Self {
        bounds: [[f64::MAX; 3], [f64::MIN; 3]],
        points: 0,
    };

    fn with(&mut self, other: &Self) {
        let [low, high] = &mut self.bounds;
        for k in 0..3 {
            low[k] = low[k].min(other.bounds[0][k]);
            high[k] = high[k].max(other.bounds[1][k]);
        }
        self.points += other.points;
    }
}

/// The runs of a file and the places that each one touches.
pub(super) struct Index {
    runs: Vec<Run>,
    places: Vec<Place>,
    /// A bit for each place, in as many words for every run.
    touched: Vec<u64>,
}

impl Index {
    /// `None` for a file that can only be read whole.
    pub(super) fn new(head: &Head, tiles: &Tiles) -> Option<Self> {
        let runs = match &head.packed {
            Some(packed) => packed.runs(head, UNPACKED)?,
            None => {
                let most = (BLOCK / head.size).max(1);
                let run = |first| {
                    let points = (most as u64).min(head.total - first);
                    let from = head.start + first * head.size as u64;
                    Run {
                        first,
                        points,
                        bytes: from..from + points * head.size as u64,
                        chunks: 0..0,
                    }
                };
                (0..head.total).step_by(most).map(run).collect()
            }
        };
        let places = vec![Place::NONE; tiles.columns * tiles.rows];
        let touched = vec![0; runs.len() * places.len().div_ceil(64)];
        Some(Self {
            runs,
            places,
            touched,
        })
    }

    /// Notes the `points` of the file from the `first` of them on.
    pub(super) fn note(&mut self, head: &Head, tiles: &Tiles, first: u64, points: &[u8]) {
        let mut run = self
            .runs
            .partition_point(|run| run.first + run.points <= first);
        let (mut next, mut left) = (first, points);
        let mut parts = Vec::new();
        while let Some(end) = self.runs.get(run).map(|run| run.first + run.points) {
            if left.is_empty() {
                break;
            }
            let here = left.len().min((end - next) as usize * head.size);
            let (part, others) = left.split_at(here);
            parts.push((run, part));
            next += (here / head.size) as u64;
            (left, run) = (others, run + 1);
        }
        let count = self.places.len();
        let places_of = |(run, part): &(usize, &[u8])| {
            let mut places = vec![Place::NONE; count];
            for p in part.chunks_exact(head.size).filter(|p| head.is_used(p)) {
                let at = head.position(p);
                places[tiles.of(at[0], at[1])].with(&Place {
                    bounds: [at; 2],
                    points: 1,
                });
            }
            let places = places.into_iter().enumerate();
            let places: Vec<_> = places.filter(|(_, place)| place.points > 0).collect();
            (*run, places)
        };
        let noted: Vec<_> = parts.par_iter().map(places_of).collect();
        let words = count.div_ceil(64);
        for (run, places) in noted {
            for (k, place) in places {
                self.touched[run * words + k / 64] |= 1 << (k % 64);
                self.places[k].with(&place);
            }
        }
    }
}

/// How a cloud shows its points, for the ones it left out to be shown alike.
pub(super) struct Look {
    /// Whether its colours have 16 bits, if it has colours.
    pub wide: Option<bool>,
    /// Its strongest return, 0 without intensity.
    pub strongest: usize,
    /// It has classes.
    pub classes: bool,
}

/// What a cloud left out of its file, to be read by places.
pub struct Parts {
    head: Head,
    tiles: Tiles,
    index: Index,
    look: Look,
    /// The level of a point by its turn among so many that follow each other:
    /// the first one is in the cloud and has none.
    level_of: Vec<u32>,
}

/// The points of a place that are not in the cloud, those of a level after
/// those of the one before. A level has as many as the cloud has there.
#[derive(Default)]
pub struct Rest {
    pub positions: Vec<[f64; 3]>,
    /// Empty when the cloud has no colours, and so are the others.
    pub colors: Vec<[u8; 3]>,
    pub intensity: Vec<u8>,
    pub classes: Vec<u8>,
    pub levels: Levels,
}

/// Where the points of each level end.
#[derive(Debug, Default)]
pub struct Levels(Vec<usize>);

impl Levels {
    /// How many points the first `levels` have.
    pub fn up_to(&self, levels: u32) -> usize {
        let last = (levels as usize).min(self.0.len());
        last.checked_sub(1).map_or(0, |last| self.0[last])
    }
}

/// A point read for the place with this number among those asked for.
struct Picked {
    place: u32,
    level: u32,
    at: [f64; 3],
    rgb: [u8; 3],
    intensity: u8,
    class: u8,
}

impl Parts {
    /// For a cloud with one of every `step` points.
    pub(super) fn new(head: Head, tiles: Tiles, index: Index, look: Look, step: u64) -> Self {
        // So that the first few levels are all along the file.
        let turns = super::super::spread((0..step as usize).collect());
        let mut level_of = vec![0; turns.len()];
        for (level, turn) in (0..).zip(turns) {
            level_of[turn] = level;
        }
        Self {
            head,
            tiles,
            index,
            look,
            level_of,
        }
    }

    /// How many levels there are.
    pub fn levels(&self) -> u32 {
        self.level_of.len() as u32 - 1
    }

    /// The places whose box, that of all their points in the file, `reaches`
    /// where it has to.
    pub fn places(&self, reaches: impl Fn([[f64; 3]; 2]) -> bool) -> Vec<u32> {
        let places = (0..).zip(&self.index.places);
        let places = places.filter(|(_, place)| place.points > 0 && reaches(place.bounds));
        places.map(|(k, _)| k).collect()
    }

    /// How many levels of these places have no more than so many points.
    pub fn levels_within(&self, places: &[u32], points: usize) -> u32 {
        let there = places.iter().map(|k| self.index.places[*k as usize].points);
        let level = there.sum::<u64>().div_ceil(self.level_of.len() as u64);
        let levels = (points as u64).checked_div(level).unwrap_or(u64::MAX);
        levels.min(self.levels().into()) as u32
    }

    /// The first `levels` of each of these places, in their order. It goes over
    /// the runs of the file that touch them, on the pool of the caller, and
    /// ends with `None` soon after it is told to `stop`.
    pub fn read(
        &self,
        file: &mut (impl Read + Seek),
        places: &[u32],
        levels: u32,
        stop: &AtomicBool,
    ) -> io::Result<Option<Vec<Rest>>> {
        let words = self.index.places.len().div_ceil(64);
        let mut wanted = vec![0u64; words];
        let mut number_of = vec![u32::MAX; self.index.places.len()];
        for (number, place) in (0..).zip(places) {
            wanted[*place as usize / 64] |= 1 << (place % 64);
            number_of[*place as usize] = number;
        }
        let touched = self.index.touched.chunks_exact(words);
        let runs = self.index.runs.iter().zip(touched);
        let runs = runs.filter(|(_, touched)| touched.iter().zip(&wanted).any(|(a, b)| a & b != 0));
        let runs: Vec<&Run> = runs.map(|(run, _)| run).collect();

        let size = self.head.size;
        let pick = |(run, points): (&&Run, &[u8])| -> Vec<Picked> {
            if stop.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let every = self.level_of.len() as u64;
            let points = (run.first..).zip(points.chunks_exact(size));
            let of = |(i, p): (u64, &[u8])| {
                let level = self.level_of[(i % every) as usize];
                if level == 0 || level > levels || !self.head.is_used(p) {
                    return None;
                }
                let at = self.head.position(p);
                let place = number_of[self.tiles.of(at[0], at[1])];
                (place != u32::MAX).then(|| Picked {
                    place,
                    level,
                    at,
                    rgb: self.head.rgb(p).map_or([0; 3], |rgb| {
                        rgb.map(|v| eight_bits(v, self.look.wide == Some(true)))
                    }),
                    intensity: shade(intensity(p), self.look.strongest),
                    class: self.head.class(p),
                })
            };
            points.filter_map(of).collect()
        };
        let mut found: Vec<Vec<Picked>> = places.iter().map(|_| Vec::new()).collect();
        let mut next = 0;
        while next < runs.len() {
            // As many runs as are unpacked at a time.
            let mut room = UNPACKED as u64;
            let fit = runs[next..].iter().take_while(|run| {
                let left = room.checked_sub(run.points * size as u64);
                room = left.unwrap_or(0);
                left.is_some()
            });
            let some = &runs[next..][..fit.count().max(1)];
            let points = self.points_of(file, some)?;
            let mut left = &points[..];
            let mut each = Vec::with_capacity(some.len());
            for run in some {
                let (here, others) = left.split_at(run.points as usize * size);
                each.push((run, here));
                left = others;
            }
            let picked: Vec<_> = each.into_par_iter().map(pick).collect();
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            for point in picked.into_iter().flatten() {
                found[point.place as usize].push(point);
            }
            next += some.len();
        }
        let rest = |points| self.rest(points, levels);
        Ok(Some(found.into_par_iter().map(rest).collect()))
    }

    /// The bytes that the points of some runs have in a LAS file.
    fn points_of(&self, file: &mut (impl Read + Seek), runs: &[&Run]) -> io::Result<Vec<u8>> {
        let length = |run: &Run| (run.bytes.end - run.bytes.start) as usize;
        let mut bytes = vec![0u8; runs.iter().map(|run| length(run)).sum()];
        let mut left = &mut bytes[..];
        for run in runs {
            let (here, others) = left.split_at_mut(length(run));
            file.seek(SeekFrom::Start(run.bytes.start))?;
            file.read_exact(here)?;
            left = others;
        }
        match &self.head.packed {
            Some(packed) => packed.unpack(runs, &bytes),
            None => Ok(bytes),
        }
    }

    fn rest(&self, mut points: Vec<Picked>, levels: u32) -> Rest {
        points.sort_by_key(|point| point.level);
        let end = |level| points.partition_point(|point| point.level <= level);
        let ends = (1..=levels).map(end).collect();
        let has = |has: bool| if has { &points[..] } else { &[] };
        Rest {
            positions: points.iter().map(|point| point.at).collect(),
            colors: has(self.look.wide.is_some())
                .iter()
                .map(|point| point.rgb)
                .collect(),
            intensity: has(self.look.strongest > 0)
                .iter()
                .map(|point| point.intensity)
                .collect(),
            classes: has(self.look.classes)
                .iter()
                .map(|point| point.class)
                .collect(),
            levels: Levels(ends),
        }
    }
}

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;
