//! One run of STOCKPILEVOLUME: the toes found or drawn, the base, the lines
//! that cut piles in two, and the volume of every pile.
//!
//! It works on points and rings given to it, so it is tested without a
//! window; the command gathers them from the drawing.

use ocs_tin::Tin;

use super::super::pointcloud_class::params::{CellSize, Radius};
use super::super::pointcloud_class::points::Point;
use super::super::pointcloud_class::watch::Watch;
use super::base::Base;
use super::density::BulkDensity;
use super::params::{GridSpacing, MetresPerUnit, PileMinArea, PileMinHeight, ToeTolerance};
use super::settings::{BaseChoice, Choices};
use super::split::{meets, split_pile, Meets, SplitLine};
use super::toe::{self, find_piles, index_of, Outline, ToeSettings};
use super::volume::{measure, PileResult, VolumeMethod, VolumeSettings};
use super::Error;

/// What a run works on.
#[derive(Clone, Debug)]
pub struct Input {
    /// The points: the ground of the cloud, or all of it.
    pub points: Vec<Point>,
    /// The settings typed.
    pub choices: Choices,
    /// The base surface, for `BaseChoice::Surface`.
    pub base_surface: Option<Tin>,
    /// The toes drawn (closed rings), for a drawn toe.
    pub toes: Vec<Vec<[f64; 2]>>,
    /// The lines drawn to cut a pile in two.
    pub lines: Vec<[[f64; 2]; 2]>,
    /// Metres per drawing unit.
    pub unit: f64,
}

/// What a run found.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// The piles, in the order they lie in the yard (halves of a cut pile next
    /// to each other).
    pub piles: Vec<PileResult>,
    /// The toes found (not the drawn ones), to draw.
    pub found_toes: Vec<Outline>,
    /// What was left out, and why: one sentence each.
    pub notes: Vec<Note>,
}

/// Something the run left out.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// Drawn toe number `n` (from 1) was refused.
    ToeRefused(usize, String),
    /// Pile `name` could not be measured.
    PileRefused(String, String),
    /// Line number `n` (from 1) cuts no pile in two.
    LineUnused(usize),
    /// Line number `n` (from 1) ends inside pile `name`, so it does not cut it.
    LineEndsInside(usize, String),
    /// Line number `n` cuts a pile another line already cuts.
    LineSecond(usize),
}

/// The run: `None` when it was stopped.
pub fn run(input: &Input, watch: &Watch) -> Option<Result<Found, Error>> {
    let c = &input.choices;
    let points = &input.points;
    let Some(index) = index_of(points, CellSize::new(c.cell)) else {
        return Some(Err(Error("the point cloud has no points to measure".into())));
    };
    let shared = match &c.base {
        BaseChoice::Level(level) => Some(Base::flat(*level)),
        BaseChoice::Surface(_) => match &input.base_surface {
            Some(tin) => Some(Base::Surface { tin: tin.clone() }),
            None => return Some(Err(Error("the base surface has no triangles".into()))),
        },
        BaseChoice::Plane => None,
    };
    let mut found = Found::default();
    let toes: Vec<Outline> = match (c.find, c.search, &shared) {
        (true, Some([height, area, tolerance, link]), Some(base)) => {
            let settings = ToeSettings {
                min_height: PileMinHeight::new(height),
                min_area: PileMinArea::new(area),
                tolerance: ToeTolerance::new(tolerance),
                link_radius: Radius::new(link),
                cell: CellSize::new(c.cell),
                context_radius: Radius::new(c.context),
            };
            let toes: Vec<Outline> = find_piles(points, base, &settings).into_iter().map(|pile| pile.toe).collect();
            found.found_toes = toes.clone();
            toes
        }
        (true, _, _) => return Some(Err(Error("a found toe needs the pile search and a flat or surface base".into()))),
        (false, _, _) => input
            .toes
            .iter()
            .enumerate()
            .filter_map(|(n, ring)| match Outline::drawn(ring) {
                Ok(toe) => Some(toe),
                Err(e) => {
                    found.notes.push(Note::ToeRefused(n + 1, e.0));
                    None
                }
            })
            .collect(),
    };
    if watch.stopped() {
        return None;
    }
    let volume = VolumeSettings {
        method: match c.method.as_str() {
            "OVERLAY" => VolumeMethod::Overlay,
            "GRID" => VolumeMethod::Grid,
            _ => VolumeMethod::Auto,
        },
        context_radius: Radius::new(c.context),
        // Only read for GRID and AUTO, which need GRIDSTEP typed.
        grid_spacing: GridSpacing::new(c.grid.unwrap_or(1.0)),
        unit: MetresPerUnit::new(input.unit),
        density: c.density.map(BulkDensity::new),
    };
    let lines: Vec<Option<SplitLine>> = input.lines.iter().map(|[a, b]| SplitLine::new(*a, *b).ok()).collect();
    let mut used = vec![false; lines.len()];
    let total = toes.len().max(1) as f64;
    for (k, toe) in toes.iter().enumerate() {
        watch.at(k as f64 / total);
        if watch.stopped() {
            return None;
        }
        let name = format!("Pile {}", k + 1);
        let base = match &shared {
            Some(base) => Ok(base.clone()),
            None => plane_at(points, &index, toe, c.context),
        };
        let base = match base {
            Ok(base) => base,
            Err(e) => {
                found.notes.push(Note::PileRefused(name, e.0));
                continue;
            }
        };
        let mut cut = None;
        for (n, line) in lines.iter().enumerate() {
            let Some(line) = line else { continue };
            match meets(toe, line) {
                Meets::Across => {}
                Meets::EndsInside => {
                    found.notes.push(Note::LineEndsInside(n + 1, name.clone()));
                    used[n] = true;
                    continue;
                }
                Meets::Not | Meets::TooOften => continue,
            }
            if cut.is_some() {
                found.notes.push(Note::LineSecond(n + 1));
            } else {
                cut = Some(line);
            }
            used[n] = true;
        }
        let measured = match cut {
            Some(line) => split_pile(&name, points, &index, &base, toe, line, &volume).map(|split| vec![split.left, split.right]),
            None => measure(&name, points, &index, &base, toe, &volume).map(|pile| vec![pile]),
        };
        match measured {
            Ok(piles) => found.piles.extend(piles),
            Err(e) => found.notes.push(Note::PileRefused(name, e.0)),
        }
    }
    for (n, used) in used.iter().enumerate() {
        if !used && !found.notes.contains(&Note::LineSecond(n + 1)) {
            found.notes.push(Note::LineUnused(n + 1));
        }
    }
    watch.at(1.0);
    Some(Ok(found))
}

/// A plane fitted through the ground at the toe: the heights of the cloud's
/// surface at the corners of the ring.
fn plane_at(points: &[Point], index: &super::super::pointcloud_class::points::GridIndex, toe: &Outline, context: f64) -> Result<Base, Error> {
    let near: Vec<Point> = toe::points_near(index, points, toe, Radius::new(context)).iter().map(|i| points[*i as usize]).collect();
    let surface = toe::surface_of(&near).ok_or_else(|| Error("there are too few points at the toe to fit a plane".into()))?;
    let heights = surface.elevations();
    let ring: Vec<Point> = toe.points().iter().filter_map(|p| heights.at(p[0], p[1]).map(|h| Point::new(p[0], p[1], h))).collect();
    Base::fit_plane_through(&ring, toe.centre())
}
