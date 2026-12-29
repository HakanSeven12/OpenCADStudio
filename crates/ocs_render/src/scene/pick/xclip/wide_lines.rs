//! Wide lines that a clip cuts. The ends of a wide line are square and the boundary of a
//! clip goes any way, so what shows of one is mostly an area.

use crate::entities::common::{wide_line_bands, MITER_LIMIT};
use crate::scene::model::wire_model::WireModel;
use glam::{DVec3, Vec2};

/// How wide a line that is seen through has to be to become an area, beside the size of the
/// boundary. An area fades where it is less than a pixel wide, and a line does not: a thinner
/// one would fade with all of the clip in view, as the pens of an attached sheet.
const LEAST_SEEN_THROUGH: f32 = 1.0 / 250.0;

/// Two points of the drawing nearer than this are one, as a share of how far out they lie.
const ONE_POINT: f64 = 4e-9;

/// The width of a wide line where it has the most.
fn widest(wire: &WireModel) -> f64 {
    let widths = wire.taper_widths.iter();
    f64::from(widths.fold(wire.world_width.max(0.0), |widest, &width| widest.max(width)))
}

/// How far a wide line reaches from its points: half its width, and more at the tip of a
/// mitred corner.
pub(super) fn reach(wire: &WireModel) -> f64 {
    let half = 0.5 * widest(wire);
    if half <= 0.0 {
        return 0.0;
    }
    let mut lines: Vec<Vec<DVec3>> = Vec::new();
    let mut parted = true;
    for at in (0..wire.points.len()).map(|i| wire.point_world(i, 0.0)) {
        let same = |line: &Vec<DVec3>| line.last().is_some_and(|last| last.distance(at) <= 1e-4);
        match lines.last_mut() {
            _ if !at.is_finite() => {
                parted = true;
                continue;
            }
            // Its segments may come apart, each from the end of the one before.
            Some(line) if same(line) => {}
            Some(line) if !parted => line.push(at),
            _ => lines.push(vec![at]),
        }
        parted = false;
    }
    let mut furthest = 1.0_f64;
    for line in lines {
        let way = |ends: &[DVec3]| (ends[1] - ends[0]).normalize_or_zero();
        let mut ways: Vec<DVec3> = line.windows(2).map(way).collect();
        if line.len() > 2 && line[0].distance(line[line.len() - 1]) <= 1e-4 {
            ways.push(ways[0]);
        }
        for pair in ways.windows(2) {
            let cos = pair[0].dot(pair[1]);
            // The square of the tangent of half the turn.
            let turn = (1.0 - cos) / (1.0 + cos).max(1e-12);
            if turn <= MITER_LIMIT * MITER_LIMIT {
                furthest = furthest.max((1.0 + turn).sqrt());
            }
        }
    }
    half * furthest
}

/// The wide lines of a wire that a boundary cuts other than square across.
#[derive(Default)]
pub(super) struct CutAslant {
    /// The triangles of the area they cover, in the frame of the clip.
    pub corners: Vec<[f32; 3]>,
    /// The shares of a segment that only the area draws, by the point it starts from.
    pub taken: rustc_hash::FxHashMap<usize, Vec<(f32, f32)>>,
    /// They are all that the wire draws, and nothing shows through them.
    pub whole: bool,
}

/// The ends of a wide line are square, so one that a side of `boundary` crosses aslant, or
/// runs along, shows right only as an area. `points` are those of `wire` in the frame of
/// the clip, which is level where that looks straight down, and lie `far` out in the
/// drawing. One with dashes stays a line: how long they are depends on the view. So does
/// one that only snaps find, as the path of a linetype with shapes.
pub(super) fn areas_cut_aslant(
    wire: &WireModel,
    points: &[[f32; 3]],
    far: f64,
    looks_down: bool,
    boundary: &[[f32; 2]],
) -> CutAslant {
    let mut cut = CutAslant::default();
    if wire.world_width <= 0.0 || wire.pattern_length() > 1e-6 || !wire.display_visible {
        return cut;
    }
    // The segments of a line come apart, each from the end of the one before.
    let mut lines: Vec<std::ops::Range<usize>> = Vec::new();
    let mut first = 0;
    for run in points.split(|at| !at[0].is_finite()) {
        let own = first..first + run.len();
        first = own.end + 1;
        let goes_on = |line: &std::ops::Range<usize>| {
            let end = points[line.end - 1].iter().zip(&run[0]);
            end.into_iter().all(|(a, b)| (a - b).abs() <= 1e-4)
        };
        match lines.last_mut() {
            _ if run.is_empty() => {}
            Some(line) if goes_on(line) => line.end = own.end,
            _ => lines.push(own),
        }
    }
    let ends = boundary.iter().zip(boundary.iter().cycle().skip(1));
    let sides: Vec<[Vec2; 2]> = ends
        .map(|(from, to)| [Vec2::from(*from), Vec2::from(*to)])
        .filter(|side| side.iter().all(|at| at.is_finite()) && side[0] != side[1])
        .collect();
    let opaque = wire.color[3] >= 0.999;
    let least = if opaque { 0.0 } else { LEAST_SEEN_THROUGH * size(&sides) };
    cut.whole = !lines.is_empty() && opaque;
    let mut areas: Vec<(usize, Band)> = Vec::new();
    for line in lines {
        let width = |i: usize| {
            let own = wire.taper_widths.get(line.start + i).copied();
            own.unwrap_or(wire.world_width)
        };
        let bands = level_bands(&points[line.clone()], width, looks_down).unwrap_or_default();
        let shows = bands.iter().any(|(_, band)| band.widest() >= least);
        let cut_aslant = |(_, band): &(usize, Band)| sides.iter().any(|side| band.cut_aslant(*side));
        if !shows || !bands.iter().any(cut_aslant) {
            cut.whole = false;
            continue;
        }
        areas.extend(bands.into_iter().map(|(from, band)| (line.start + from, band)));
    }
    for (from, band) in areas {
        let [a, b, c, d] = band.corners.map(|at| [at.x, at.y, points[from][2]]);
        cut.corners.extend([a, b, c, a, c, d]);
        if cut.whole {
            continue;
        }
        // The line stays where all of its width shows: a line is never thinner than the
        // screen can show, and an area may be. But not where it would show through.
        let apart = (ONE_POINT * far).max(4e-4) as f32;
        let taken = match opaque {
            true => sides.iter().filter_map(|side| band.crossed(*side, apart)).collect(),
            false => vec![(0.0, 1.0)],
        };
        cut.taken.insert(from, taken);
    }
    cut
}

/// The longer side of the box around a boundary.
fn size(sides: &[[Vec2; 2]]) -> f32 {
    let ends = || sides.iter().flatten().copied();
    let around = ends().reduce(Vec2::max).zip(ends().reduce(Vec2::min));
    around.map_or(0.0, |(most, least)| (most - least).max_element())
}

/// What a straight stretch of a wide line covers.
struct Band {
    /// Its corners, clockwise from the left one at its start. At a joint they are mitred.
    corners: [Vec2; 4],
    /// The ends of its middle, and the way from one to the other.
    ends: [Vec2; 2],
    along: Vec2,
    /// How wide it is at each.
    widths: [f32; 2],
}

impl Band {
    /// `None` when it covers nothing.
    fn new(corners: &[[f32; 2]]) -> Option<Self> {
        let corners: [Vec2; 4] = <[[f32; 2]; 4]>::try_from(corners).ok()?.map(Vec2::from);
        let sides = [[corners[0], corners[3]], [corners[1], corners[2]]];
        let ends = sides.map(|[left, right]| (left + right) * 0.5);
        let along = (ends[1] - ends[0]).try_normalize()?;
        let widths = sides.map(|[left, right]| (left - right).perp_dot(along).abs());
        let band = Self { corners, ends, along, widths };
        (band.widest() > 0.0).then_some(band)
    }

    fn widest(&self) -> f32 {
        self.widths[0].max(self.widths[1])
    }

    /// How near is near enough.
    fn slack(&self) -> f32 {
        1e-3 * self.widest()
    }

    /// Shorter than its mitres reach: its sides cross.
    fn is_folded(&self) -> bool {
        let [left, left_end, right_end, right] = self.corners;
        [left_end - left, right_end - right].iter().any(|side| side.dot(self.along) < 0.0)
    }

    /// The share of the way from one end to the other at which `at` lies.
    fn share(&self, at: Vec2) -> f32 {
        (at - self.ends[0]).dot(self.along) / self.ends[0].distance(self.ends[1])
    }

    /// The part of a side of a boundary within `corners`, by its ends.
    fn part_within(&self, corners: [Vec2; 4], [from, to]: [Vec2; 2]) -> Option<[Vec2; 2]> {
        let mut within = [0.0_f32, 1.0_f32];
        for i in 0..4 {
            let (at, next) = (corners[i], corners[(i + 1) % 4]);
            // A line may start from a point.
            let Some(inward) = (at - next).perp().try_normalize() else {
                continue;
            };
            let [a, b] = [from, to].map(|end| (end - at).dot(inward) - 0.1 * self.slack());
            match (a < 0.0, b < 0.0) {
                (true, true) => return None,
                (true, false) => within[0] = within[0].max(a / (a - b)),
                (false, true) => within[1] = within[1].min(a / (a - b)),
                (false, false) => {}
            }
        }
        (within[0] < within[1]).then(|| within.map(|share| from.lerp(to, share)))
    }

    /// Whether a side of a boundary goes through it other than square across all of it.
    /// The ends of a line are square.
    fn cut_aslant(&self, side: [Vec2; 2]) -> bool {
        if self.is_folded() {
            return self.crossed(side, 0.0).is_some();
        }
        self.part_within(self.corners, side).is_some_and(|[from, to]| {
            let across = (side[1] - side[0]).normalize_or_zero();
            let [start, end] = self.widths;
            let (part, width) = (from.distance(to), start + (end - start) * self.share(from));
            let square = across.dot(self.along).abs() <= 1e-3 && part >= width - self.slack();
            part > self.slack() && !square
        })
    }

    /// Between which shares of its way a side of a boundary goes through it, and a hair more:
    /// a hair of the line left at a cut would go any way, and stick out. Beside them all of
    /// its width shows, or none. Points no more than `apart` from each other are one.
    fn crossed(&self, side: [Vec2; 2], apart: f32) -> Option<(f32, f32)> {
        // Square, as the line ends where it is cut, and as long as its mitres reach, with
        // the most width it has.
        let [start, end] = self.ends;
        let mitre = |corner: Vec2, end: Vec2| (corner - end).dot(self.along).abs();
        let mitres = [mitre(self.corners[0], start), mitre(self.corners[1], end)];
        let (from, to) = (start - self.along * mitres[0], end + self.along * mitres[1]);
        let half = self.along.perp() * 0.5 * self.widest();
        let [a, b] = self.part_within([from + half, to + half, to - half, from - half], side)?;
        if self.is_folded() {
            return Some((0.0, 1.0));
        }
        let [a, b] = [a, b].map(|at| self.share(at));
        let length = start.distance(end);
        let hair = self.slack() / length;
        let (mut from, mut to) = (a.min(b) - hair, a.max(b) + hair);
        // What is cut in a mitred corner is cut off as far as its point, and a line that
        // ends before that has no corner there.
        let [first, last] = mitres.map(|mitre| mitre / length);
        let least = self.slack().max(apart) / length;
        if from < first {
            (from, to) = (0.0, to.max(least));
        }
        if to > 1.0 - last {
            (from, to) = (from.min(1.0 - least), 1.0);
        }
        Some((from, to))
    }
}

/// `shown` without what `taken` has of it, both as shares of a segment.
pub(super) fn without(shown: Vec<(f32, f32)>, taken: &[(f32, f32)]) -> Vec<(f32, f32)> {
    taken.iter().fold(shown, |shown, &(from, to)| {
        let beside = |(start, end): (f32, f32)| [(start, end.min(from)), (start.max(to), end)];
        let left = shown.into_iter().flat_map(beside);
        left.filter(|(start, end)| start < end).collect()
    })
}

/// The bands of a wide line through `points`, in the frame of a clip, each with the point
/// it starts from. `None` where it does not lie level, or may not: a straight one does not
/// tell the plane of its width. Seen straight from above it is taken to lie on the plan, as
/// lines do.
fn level_bands(
    points: &[[f32; 3]],
    width: impl Fn(usize) -> f32,
    looks_down: bool,
) -> Option<Vec<(usize, Band)>> {
    let drawn = || points.iter().filter(|at| at[0].is_finite());
    let [x, y, level] = *drawn().next()?;
    let near = 1e-3 * (0..points.len()).map(&width).fold(0.0, f32::max);
    if drawn().any(|at| (at[2] - level).abs() > near) {
        return None;
    }
    let flat: Vec<[f32; 2]> = points.iter().map(|at| [at[0], at[1]]).collect();
    if !looks_down {
        let ways = drawn().map(|at| Vec2::new(at[0] - x, at[1] - y));
        let longest = ways.clone().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        let along = longest?.normalize_or_zero();
        if ways.into_iter().all(|way| along.perp_dot(way).abs() <= near) {
            return None;
        }
    }
    let bands = wide_line_bands(&flat, |i| 0.5 * width(i));
    let bands = bands.into_iter().filter_map(|(from, band)| Some((from, Band::new(&band)?)));
    Some(bands.collect())
}
