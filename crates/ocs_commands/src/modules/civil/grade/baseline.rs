//! Without an alignment: the start line is the baseline.
//!
//! Chainage 0 is at the start of the start line and the chainage is the
//! distance along it in plan; the way out is square to it and its own
//! offset is 0. Left and right are seen along the start line.
//!
//! Along a smooth run of the start line (straights and arcs that meet
//! tangent) the work is the same as with an alignment: the run is the
//! alignment. At a corner the way out jumps, so the start line is cut into
//! runs at its corners and each run is worked on its own. The new lines of
//! the runs are strung together: at an *outside* corner both are carried
//! on straight until they meet (a mitre, cut off square past the longest
//! corner when one is given), at an *inside* corner straight across.
//!
//! Then everything of that line nearer to the whole start line than its
//! own distance out is cut away (an arc of the start line is measured as
//! chords a micron from it). What is left is the new line: two lines that
//! cross at an inside corner are cut back to the crossing, runs that are
//! swallowed by their neighbours go and are said, and where no crossing
//! is left the line stops: a gap, with no point nearer than its distance.
//! The level of a point where two lines are joined is the mean of the two
//! lines there; a difference of more than a millimetre is said.

use super::alignment::{Alignment, RoadPoint};
use super::error::Error;
use super::extend::{extend, side_word, Deviation, Extended, ExtendedLine, Gap, GradePoint, Job, LinePiece};
use super::string3d::{String3d, Vertex};
use super::Side;

/// Two ways a line runs that differ by less than this (the sine of the
/// angle between them) are one way: the pieces meet tangent. It is the
/// rounding of the machine, not a setting.
const TANGENT: f64 = 1e-9;

/// Two ends of new lines closer than this are one point: a micron.
const SAME_POINT: f64 = 1e-6;

/// The start line as the alignment: chainage is the distance along it.
pub struct StringLine<'a> {
    line: &'a String3d,
    /// The chainage of the line's first vertex.
    from: f64,
}

impl<'a> StringLine<'a> {
    /// The whole start line, chainage 0 at its start.
    pub fn new(line: &'a String3d) -> StringLine<'a> {
        StringLine { line, from: 0.0 }
    }

    fn starting_at(line: &'a String3d, from: f64) -> StringLine<'a> {
        StringLine { line, from }
    }
}

impl Alignment for StringLine<'_> {
    fn start(&self) -> f64 {
        self.from
    }

    fn end(&self) -> f64 {
        self.from + self.line.length()
    }

    fn at(&self, chainage: f64) -> Option<RoadPoint> {
        let p = self.line.at(chainage - self.from)?;
        Some(RoadPoint { east: p.east, north: p.north, direction: p.direction })
    }

    /// One over the radius of the arc there, from the way the line runs a
    /// centimetre either side (within the run): exact on an arc and nothing
    /// on a straight.
    fn curvature(&self, chainage: f64) -> f64 {
        let h = (0.01f64).min(self.line.length() / 4.0);
        let a = (chainage - h).max(self.start());
        let b = (chainage + h).min(self.end());
        match (self.at(a), self.at(b)) {
            (Some(p), Some(q)) if b > a => {
                let turn = (p.direction[0] * q.direction[1] - p.direction[1] * q.direction[0]).atan2(p.direction[0] * q.direction[0] + p.direction[1] * q.direction[1]);
                turn / (b - a)
            }
            _ => 0.0,
        }
    }
}

/// The same line run the other way: what is on its left is then on its
/// right. An arc keeps its arc.
pub fn turned_round(line: &String3d) -> Result<String3d, Error> {
    let v = &line.vertices;
    let n = v.len();
    let vertices = (0..n)
        .map(|i| {
            let from = &v[n - 1 - i];
            // The bulge of a piece sits on its first vertex: run the other
            // way the piece starts at the other end and bends the other way.
            let bulge = if i + 1 < n { -v[n - 2 - i].bulge } else { 0.0 };
            Vertex { east: from.east, north: from.north, level: from.level, bulge }
        })
        .collect();
    let mut out = String3d::new(&line.name, vertices)?;
    out.levels = line.levels;
    Ok(out)
}

/// The way a piece of the line runs at its start and at its end.
fn ends_of(a: &Vertex, b: &Vertex) -> ([f64; 2], [f64; 2]) {
    let chord = [b.east - a.east, b.north - a.north];
    let len = chord[0].hypot(chord[1]);
    let u = [chord[0] / len, chord[1] / len];
    let half = 2.0 * a.bulge.atan();
    let turn = |angle: f64| [u[0] * angle.cos() - u[1] * angle.sin(), u[0] * angle.sin() + u[1] * angle.cos()];
    (turn(-half), turn(half))
}

/// Whether two ways differ: a corner.
fn corner_between(incoming: [f64; 2], outgoing: [f64; 2]) -> bool {
    let cross = incoming[0] * outgoing[1] - incoming[1] * outgoing[0];
    let dot = incoming[0] * outgoing[0] + incoming[1] * outgoing[1];
    cross.abs() > TANGENT || dot < 0.0
}

/// A run of the start line between two corners.
struct Run {
    line: String3d,
    from: f64,
}

/// The start line cut at its corners. A closed line gets its closing piece
/// and a corner at its start when it does not close tangent.
fn runs_of(start: &String3d, closed: bool) -> Result<(Vec<Run>, bool), Error> {
    let mut v = start.vertices.clone();
    let ends = v.first().copied().zip(v.last().copied());
    if let Some((first, last)) = ends.filter(|_| closed) {
        if (first.east - last.east).hypot(first.north - last.north) > 1e-9 {
            v.push(Vertex { bulge: 0.0, ..first });
        } else {
            let n = v.len();
            v[n - 1].bulge = 0.0;
        }
    }
    let n = v.len();
    let ways: Vec<([f64; 2], [f64; 2])> = v.windows(2).map(|w| ends_of(&w[0], &w[1])).collect();
    let mut cuts = vec![0];
    for i in 1..n - 1 {
        if corner_between(ways[i - 1].1, ways[i].0) {
            cuts.push(i);
        }
    }
    cuts.push(n - 1);
    let closes_with_corner = closed && corner_between(ways[n - 2].1, ways[0].0);
    let mut runs = Vec::with_capacity(cuts.len() - 1);
    let mut from = 0.0;
    for w in cuts.windows(2) {
        let mut part: Vec<Vertex> = v[w[0]..=w[1]].to_vec();
        if let Some(end) = part.last_mut() {
            end.bulge = 0.0;
        }
        let mut line = String3d::new(&start.name, part)?;
        line.levels = start.levels;
        let length = line.length();
        runs.push(Run { line, from });
        from += length;
    }
    Ok((runs, closes_with_corner))
}

/// How the corners are put together without an alignment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Corners {
    /// The furthest an outside corner may reach, straight out from the
    /// corner of the start line, in times its distance out; past it the
    /// corner is cut off square. None: no limit (the furthest corner is
    /// then said when it reaches past twice the distance).
    pub longest: Option<f64>,
}

/// Extend the start line on its own grade with no alignment: the start
/// line is the baseline. `job.alignment` is not used (give
/// [`StringLine::new`] of the start line); `closed` says the start line
/// closes on itself, as a kerb island does.
///
/// Each run of the start line between corners is worked on its own; the
/// new lines of the runs are strung together (an outside corner carried
/// on to where the two lines meet, an inside corner straight across), and
/// then every part of that line that comes nearer to the start line than
/// its own distance out is cut away. What is left is the new line: two
/// lines that cross at an inside corner are cut back to the crossing, a
/// run of the start line that is swallowed by its neighbours goes (and is
/// said), and where nothing is far enough the line stops: a gap.
pub fn extend_along_start(job: &Job<'_>, closed: bool, corners: Corners) -> Result<Extended, Error> {
    if corners.longest.is_some_and(|l| l < 1.0 || !l.is_finite()) {
        return Err(Error::Settings("the longest corner is 1 or more times the distance".into()));
    }
    let (runs, closes_with_corner) = runs_of(job.start, closed)?;
    let total: f64 = runs.iter().map(|r| r.line.length()).sum();
    // "To the end" of a closed line is all the way round: the end of the
    // line as drawn is short of its closing piece.
    let open_end = job.start.length();
    let stations_to = if closed && job.stations.to >= open_end - 1e-9 { job.stations.to.max(total) } else { job.stations.to };
    let mut done: Vec<(f64, f64, Extended)> = Vec::with_capacity(runs.len());
    for run in &runs {
        let (lo, hi) = (run.from, run.from + run.line.length());
        let from = job.stations.from.max(lo);
        let to = stations_to.min(hi);
        if from > to {
            continue;
        }
        let mut strings: Vec<String3d> = job.strings.iter().filter(|s| s.name != job.start.name).cloned().collect();
        strings.insert(0, run.line.clone());
        let baseline = StringLine::starting_at(&run.line, run.from);
        let mut stations = job.stations.clone();
        stations.from = from;
        stations.to = to;
        let one = Job {
            alignment: &baseline,
            start: &run.line,
            strings: &strings,
            grade: job.grade.clone(),
            target: job.target.clone(),
            stations,
            direction: job.direction,
            surface: job.surface,
            side: job.side,
            left_name: job.left_name.clone(),
            right_name: job.right_name.clone(),
            grade_settings: job.grade_settings,
        };
        done.push((lo, hi, extend(&one)?));
    }
    let Some((_, _, first)) = done.first() else {
        return Err(Error::Settings("the chainages asked for are not on the start line".into()));
    };
    let checking_step = first.checking_step;
    let sides: Vec<(Side, String)> = first.lines.iter().map(|l| (l.side, l.name.clone())).collect();
    let whole = closed && job.stations.from <= 0.0 && stations_to >= total;
    let range = (job.stations.from.max(0.0), stations_to.min(total));
    let chords = Chords::of(&runs, whole && !closes_with_corner);
    let mut lines = Vec::with_capacity(sides.len());
    for (k, (side, name)) in sides.into_iter().enumerate() {
        let mut deviation = Deviation::default();
        let mut gaps_of_runs: Vec<Gap> = Vec::new();
        for (_, _, ext) in &done {
            take(&mut deviation, ext.lines[k].deviation);
            gaps_of_runs.extend(ext.lines[k].gaps.iter().cloned());
        }
        let mut notes = Vec::new();
        let raw = raw_line(&done, k, side, whole && closes_with_corner, whole, total, corners, &mut notes);
        let (pieces, joins) = trimmed(&raw, &chords, whole, total);
        let stub = raw.iter().map(|r| r.out).fold(f64::INFINITY, f64::min) / 2.0;
        let pieces = untangled(pieces, whole, total, stub);
        let worked = (raw.first().map_or(range.0, |r| r.point.chainage), raw.last().map_or(range.1, |r| r.point.chainage));
        let gaps = gaps_between(&pieces, &gaps_of_runs, range, worked, whole, total, side);
        swallowed(&done, k, &pieces, &gaps_of_runs, &joins, total, &mut notes);
        level_notes(&joins, &gaps, &mut notes);
        lines.push(ExtendedLine { name, side, pieces, gaps, deviation, notes });
    }
    Ok(Extended { lines, checking_step })
}

/// How far a point may be inside its own distance out before it is cut
/// away: the rounding of the machine and of the arcs as chords.
const NEAR: f64 = 2e-6;

/// The sagitta of the chords an arc of the start line is measured by.
const SAGITTA: f64 = 1e-6;

/// Two ends of new lines nearer than this are joined straight: the
/// stations of a run can stop that short of its corner.
const HAIR: f64 = 1e-3;

/// A difference in level at a join said on the command line: a millimetre.
const LEVEL_SAID: f64 = 1e-3;

/// How a piece of the strung-together line came about.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Link {
    /// Along a run, between two chainages worked.
    Along,
    /// Carried on to an outside corner.
    Carried,
    /// Straight across an inside corner, or a gap: never kept.
    Across,
}

/// A point of the strung-together line, and how the piece to it came
/// about.
#[derive(Clone, Copy, Debug)]
struct RawPoint {
    point: GradePoint,
    link: Link,
    /// How far out the new line is meant to be there: for a point made at
    /// a corner, that of the lines it joins.
    out: f64,
}

impl RawPoint {
    fn at(point: GradePoint, link: Link) -> RawPoint {
        RawPoint { point, link, out: out_of(&point) }
    }
}

/// The new lines of the runs strung together in order, with the outside
/// corners carried on (and cut off square past the longest corner).
#[allow(clippy::too_many_arguments)]
fn raw_line(done: &[(f64, f64, Extended)], k: usize, side: Side, closing_corner: bool, whole: bool, total: f64, corners: Corners, notes: &mut Vec<String>) -> Vec<RawPoint> {
    let mut raw: Vec<RawPoint> = Vec::new();
    let mut furthest: Option<(f64, f64, f64)> = None;
    let mut corner_at = |raw: &mut Vec<RawPoint>, a: &[GradePoint], b: &[GradePoint]| {
        // An outside corner: both carried on to where they meet.
        match (carried_on(a, b), a, b) {
            (Some(m), [.., a0, pa], [pb, b1, ..]) => {
                let corner = [pb.start_east, pb.start_north];
                let reach = dist(m, corner);
                let out = dist(xy(pa), corner).max(dist(xy(pb), corner));
                let near_out = out_of(pa).min(out_of(pb));
                let level = (carried(a0, pa, m) + carried(b1, pb, m)) / 2.0;
                let grade = (pa.grade + pb.grade) / 2.0;
                match corners.longest {
                    Some(l) if reach > l * out => {
                        // Cut off square to the corner's bisector, the
                        // longest corner from it.
                        let u = [(m[0] - corner[0]) / reach, (m[1] - corner[1]) / reach];
                        for (from, to) in [(pa, a0), (pb, b1)] {
                            let w = [from.east - to.east, from.north - to.north];
                            let along = w[0] * u[0] + w[1] * u[1];
                            let s = (l * out - ((from.east - corner[0]) * u[0] + (from.north - corner[1]) * u[1])) / along;
                            let at = [from.east + s * w[0], from.north + s * w[1]];
                            let level = carried(to, from, at);
                            raw.push(RawPoint { point: corner_point(pb, at, level, grade, side), link: Link::Carried, out: near_out });
                        }
                        notes.push(format!("chainage {:.3}: the corner is cut off square {:.3} out from the corner (longest corner)", pb.chainage, l * out));
                    }
                    _ => {
                        raw.push(RawPoint { point: corner_point(pb, m, level, grade, side), link: Link::Carried, out: near_out });
                        if furthest.is_none_or(|f| reach / out > f.2) {
                            furthest = Some((pb.chainage, reach, reach / out));
                        }
                    }
                }
                raw.push(RawPoint::at(*pb, Link::Carried));
            }
            _ => raw.push(RawPoint::at(b[0], Link::Across)),
        }
    };
    let mut previous_hi: Option<f64> = None;
    for (lo, hi, ext) in done {
        let line = &ext.lines[k];
        for (i, piece) in line.pieces.iter().enumerate() {
            let pts = &piece.points;
            if pts.is_empty() {
                continue;
            }
            let last: Option<Vec<GradePoint>> = raw.last().map(|_| raw.iter().rev().take(2).map(|r| r.point).collect::<Vec<_>>().into_iter().rev().collect());
            let at_corner = i == 0 && previous_hi.is_some_and(|h| (h - lo).abs() < 1e-9) && starts_at(pts, *lo) && raw.last().is_some_and(|r| (r.point.chainage - lo).abs() < 1e-3);
            match last {
                None => raw.push(RawPoint::at(pts[0], Link::Across)),
                Some(a) if at_corner && a.len() == 2 && pts.len() >= 2 => corner_at(&mut raw, &a, pts),
                Some(_) => raw.push(RawPoint::at(pts[0], Link::Across)),
            }
            raw.extend(pts[1..].iter().map(|p| RawPoint::at(*p, Link::Along)));
        }
        previous_hi = Some(*hi);
    }
    // A closed line comes back to its start.
    if whole && raw.len() >= 2 {
        let mut first: Vec<GradePoint> = raw.iter().take(2).map(|r| GradePoint { chainage: r.point.chainage + total, ..r.point }).collect();
        let a: Vec<GradePoint> = raw.iter().rev().take(2).map(|r| r.point).collect::<Vec<_>>().into_iter().rev().collect();
        let ends_meet = (a[1].chainage - total).abs() < 1e-3 && first[0].chainage - total < 1e-3;
        if closing_corner && ends_meet {
            corner_at(&mut raw, &a, &first);
        } else if dist(xy(&a[1]), xy(&first[0])) < SAME_POINT {
            raw.pop();
            raw.push(RawPoint::at(GradePoint { chainage: total, ..first[0] }, Link::Along));
        } else {
            raw.push(RawPoint::at(first.remove(0), if ends_meet { Link::Along } else { Link::Across }));
        }
    }
    if corners.longest.is_none() {
        if let Some((at, reach, times)) = furthest.filter(|f| f.2 > 2.0) {
            notes.push(format!("chainage {at:.3}: the corner reaches {reach:.3} from the start line ({times:.1} times the distance out); a longest corner cuts it off"));
        }
    }
    raw
}

/// Where the last pieces of `a` and the first of `b`, carried on straight,
/// meet ahead of both: none when they do not (an inside corner).
fn carried_on(a: &[GradePoint], b: &[GradePoint]) -> Option<[f64; 2]> {
    let (pa, pb) = (a.last()?, b.first()?);
    if dist(xy(pa), xy(pb)) < SAME_POINT {
        return None;
    }
    let (a0, b1) = (&a[a.len().checked_sub(2)?], b.get(1)?);
    let u = [pa.east - a0.east, pa.north - a0.north];
    let v = [pb.east - b1.east, pb.north - b1.north];
    let den = u[0] * v[1] - u[1] * v[0];
    if den.abs() < 1e-15 {
        return None;
    }
    let q = [pb.east - pa.east, pb.north - pa.north];
    let s = (q[0] * v[1] - q[1] * v[0]) / den;
    let t = (q[0] * u[1] - q[1] * u[0]) / den;
    (s >= 0.0 && t >= 0.0).then(|| [pa.east + s * u[0], pa.north + s * u[1]])
}

/// The start line as short straight chords (arcs to a sagitta of a
/// micron), each with its chainages, filed in a grid for finding.
struct Chords {
    chords: Vec<([f64; 2], [f64; 2], f64, f64)>,
    origin: [f64; 2],
    cell: f64,
    columns: usize,
    rows: usize,
    grid: Vec<Vec<usize>>,
    /// Where the start line has corners (and its ends): a piece of a new
    /// line is measured against the start line past them in full.
    corners: Vec<f64>,
    /// The length of a closed start line that goes round smooth: its end
    /// is its start.
    wrap: Option<f64>,
}

impl Chords {
    fn of(runs: &[Run], smooth_ring: bool) -> Chords {
        let mut chords = Vec::new();
        for run in runs {
            let v = &run.line.vertices;
            let mut along = 0.0;
            for w in v.windows(2) {
                let piece = String3d::new(&run.line.name, vec![w[0], Vertex { bulge: 0.0, ..w[1] }]).map(|p| p.length()).unwrap_or(0.0);
                let n = if w[0].bulge == 0.0 {
                    1
                } else {
                    let angle = 4.0 * w[0].bulge.atan().abs();
                    let chord = (w[1].east - w[0].east).hypot(w[1].north - w[0].north);
                    let radius = chord / (2.0 * (angle / 2.0).sin()).max(1e-12);
                    let step = 2.0 * (1.0 - SAGITTA / radius).max(-1.0).acos();
                    ((angle / step.max(1e-9)).ceil() as usize).clamp(1, 20_000)
                };
                let mut prev: Option<([f64; 2], f64)> = None;
                for j in 0..=n {
                    let s = (along + piece * j as f64 / n as f64).min(run.line.length());
                    let Some(p) = run.line.at(s) else { continue };
                    let here = ([p.east, p.north], run.from + s);
                    if let Some((a, ca)) = prev {
                        chords.push((a, here.0, ca, here.1));
                    }
                    prev = Some(here);
                }
                along += piece;
            }
        }
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (a, b, _, _) in &chords {
            for p in [a, b] {
                lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                hi = [hi[0].max(p[0]), hi[1].max(p[1])];
            }
        }
        let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-6);
        let cell = (extent / 256.0).max(extent / (chords.len().max(1) as f64).sqrt()).max(1e-6);
        let columns = ((hi[0] - lo[0]) / cell).floor() as usize + 1;
        let rows = ((hi[1] - lo[1]) / cell).floor() as usize + 1;
        let total: f64 = runs.iter().map(|r| r.line.length()).sum();
        let mut corners: Vec<f64> = runs.iter().skip(1).map(|r| r.from).collect();
        if !smooth_ring {
            corners.insert(0, runs.first().map_or(0.0, |r| r.from));
            corners.push(runs.last().map_or(0.0, |r| r.from + r.line.length()));
        }
        let wrap = smooth_ring.then_some(total);
        let mut out = Chords { chords, origin: lo, cell, columns, rows, grid: vec![Vec::new(); columns * rows], corners, wrap };
        for (i, (a, b, _, _)) in out.chords.iter().enumerate() {
            let (c0, r0) = out.cell_of([a[0].min(b[0]), a[1].min(b[1])]);
            let (c1, r1) = out.cell_of([a[0].max(b[0]), a[1].max(b[1])]);
            for r in r0..=r1 {
                for c in c0..=c1 {
                    out.grid[r * out.columns + c].push(i);
                }
            }
        }
        out
    }

    /// The chainages of the start line a piece of a new line between the
    /// chainages `from` and `to` of one run is not measured against: its
    /// own, and as much again either side within the run. The straight
    /// line between two chainages of a curve is a little inside the curve;
    /// that is no fault of the start line.
    fn own(&self, from: f64, to: f64) -> (f64, f64) {
        let m = to - from;
        let (mut lo, mut hi) = (from - m, to + m);
        for &c in &self.corners {
            if c <= from + 1e-9 {
                lo = lo.max(c);
            }
            if c >= to - 1e-9 {
                hi = hi.min(c);
            }
        }
        (lo, hi)
    }

    fn is_own(&self, ca: f64, cb: f64, own: (f64, f64)) -> bool {
        let shifts = match self.wrap {
            Some(t) => vec![0.0, t, -t],
            None => vec![0.0],
        };
        shifts.iter().any(|s| ca + s < own.1 - 1e-9 && cb + s > own.0 + 1e-9)
    }

    fn cell_of(&self, p: [f64; 2]) -> (usize, usize) {
        let c = ((p[0] - self.origin[0]) / self.cell).floor().clamp(0.0, (self.columns - 1) as f64) as usize;
        let r = ((p[1] - self.origin[1]) / self.cell).floor().clamp(0.0, (self.rows - 1) as f64) as usize;
        (c, r)
    }

    /// The chords that may come within `reach` of the piece `p`-`q`.
    fn near(&self, p: [f64; 2], q: [f64; 2], reach: f64) -> Vec<usize> {
        let (c0, r0) = self.cell_of([p[0].min(q[0]) - reach, p[1].min(q[1]) - reach]);
        let (c1, r1) = self.cell_of([p[0].max(q[0]) + reach, p[1].max(q[1]) + reach]);
        let mut found: Vec<usize> = Vec::new();
        for r in r0..=r1 {
            for c in c0..=c1 {
                found.extend(&self.grid[r * self.columns + c]);
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The parts of the piece `p`-`q` (as shares along it) nearer than
    /// `reach` to a chord outside the chainages `own`.
    /// The reach may change along the piece, from `reach.0` at `p` to
    /// `reach.1` at `q` (a string target).
    fn too_near(&self, p: [f64; 2], q: [f64; 2], reach: (f64, f64), own: Option<(f64, f64)>) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let most = reach.0.max(reach.1);
        if most <= 0.0 {
            return out;
        }
        for i in self.near(p, q, most) {
            let (a, b, ca, cb) = self.chords[i];
            if own.is_some_and(|o| self.is_own(ca, cb, o)) {
                continue;
            }
            let span = if (reach.0 - reach.1).abs() < 1e-7 { within(p, q, a, b, reach.0.min(reach.1)) } else { within_changing(p, q, a, b, reach) };
            if let Some(span) = span {
                out.push(span);
            }
        }
        out
    }

    /// The nearest any chord outside `own` comes to `p`.
    fn clearance(&self, p: [f64; 2], reach: f64, own: &[(f64, f64)]) -> f64 {
        let mut best = f64::MAX;
        for i in self.near(p, p, reach) {
            let (a, b, ca, cb) = self.chords[i];
            if own.iter().any(|o| self.is_own(ca, cb, *o)) {
                continue;
            }
            best = best.min(to_segment(p, a, b));
        }
        best
    }
}

fn to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2).clamp(0.0, 1.0) };
    dist(p, [a[0] + t * ab[0], a[1] + t * ab[1]])
}

/// The shares along `p`-`q` nearer than `r` to the chord `a`-`b`: one
/// span, since the places within `r` of a chord are convex.
fn within(p: [f64; 2], q: [f64; 2], a: [f64; 2], b: [f64; 2], r: f64) -> Option<(f64, f64)> {
    let v = [q[0] - p[0], q[1] - p[1]];
    let len2 = v[0] * v[0] + v[1] * v[1];
    if len2 == 0.0 {
        return (to_segment(p, a, b) < r).then_some((0.0, 1.0));
    }
    let mut lo = f64::MAX;
    let mut hi = f64::MIN;
    let mut add = |s: Option<(f64, f64)>| {
        if let Some((s0, s1)) = s {
            if s1 > s0 {
                lo = lo.min(s0);
                hi = hi.max(s1);
            }
        }
    };
    // The round ends.
    for c in [a, b] {
        let w = [p[0] - c[0], p[1] - c[1]];
        let bq = w[0] * v[0] + w[1] * v[1];
        let cq = w[0] * w[0] + w[1] * w[1] - r * r;
        let disc = bq * bq - len2 * cq;
        if disc > 0.0 {
            let root = disc.sqrt();
            add(Some(((-bq - root) / len2, (-bq + root) / len2)));
        }
    }
    // The band either side of the chord.
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l = ab[0].hypot(ab[1]);
    if l > 0.0 {
        let u = [ab[0] / l, ab[1] / l];
        let w = [p[0] - a[0], p[1] - a[1]];
        let mut span = (f64::MIN, f64::MAX);
        let mut inside = |x0: f64, dx: f64, from: f64, to: f64| {
            // from < x0 + dx t < to
            if dx.abs() < 1e-300 {
                if !(from < x0 && x0 < to) {
                    span = (1.0, 0.0);
                }
            } else {
                let (t0, t1) = ((from - x0) / dx, (to - x0) / dx);
                let (t0, t1) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
                span = (span.0.max(t0), span.1.min(t1));
            }
        };
        inside(w[0] * u[0] + w[1] * u[1], v[0] * u[0] + v[1] * u[1], 0.0, l);
        inside(w[0] * -u[1] + w[1] * u[0], v[0] * -u[1] + v[1] * u[0], -r, r);
        add(Some(span));
    }
    let (lo, hi) = (lo.max(0.0), hi.min(1.0));
    (hi > lo).then_some((lo, hi))
}

/// The shares along `p`-`q` nearer to the chord `a`-`b` than a reach that
/// changes from `reach.0` at `p` to `reach.1` at `q`. The distance less
/// the reach is convex along the piece, so the places nearer are one
/// span: its lowest point is found, then the two ends of the span.
fn within_changing(p: [f64; 2], q: [f64; 2], a: [f64; 2], b: [f64; 2], reach: (f64, f64)) -> Option<(f64, f64)> {
    let at = |t: f64| [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])];
    let f = |t: f64| to_segment(at(t), a, b) - (reach.0 + t * (reach.1 - reach.0));
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..100 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if f(m1) <= f(m2) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    let low = (lo + hi) / 2.0;
    if f(low) >= 0.0 {
        return None;
    }
    let root = |mut inside: f64, mut outside: f64| {
        for _ in 0..60 {
            let m = (inside + outside) / 2.0;
            if f(m) < 0.0 {
                inside = m;
            } else {
                outside = m;
            }
        }
        (inside + outside) / 2.0
    };
    let first = if f(0.0) < 0.0 { 0.0 } else { root(low, 0.0) };
    let last = if f(1.0) < 0.0 { 1.0 } else { root(low, 1.0) };
    (last > first).then_some((first, last))
}

/// A point between two points of a new line, `t` along.
fn between(a: &GradePoint, b: &GradePoint, t: f64) -> GradePoint {
    let f = |x: f64, y: f64| x + t * (y - x);
    let d = [f(a.direction[0], b.direction[0]), f(a.direction[1], b.direction[1])];
    let dl = d[0].hypot(d[1]);
    GradePoint {
        chainage: f(a.chainage, b.chainage),
        side: a.side,
        start_east: f(a.start_east, b.start_east),
        start_north: f(a.start_north, b.start_north),
        start_offset: f(a.start_offset, b.start_offset),
        start_level: f(a.start_level, b.start_level),
        grade: f(a.grade, b.grade),
        east: f(a.east, b.east),
        north: f(a.north, b.north),
        new_offset: f(a.new_offset, b.new_offset),
        new_level: f(a.new_level, b.new_level),
        difference: a.difference.zip(b.difference).map(|(x, y)| f(x, y)),
        direction: if dl > 0.0 { [d[0] / dl, d[1] / dl] } else { a.direction },
    }
}

/// How far a point of a new line is out from its own place on the start
/// line, in plan.
fn out_of(p: &GradePoint) -> f64 {
    dist(xy(p), [p.start_east, p.start_north])
}

/// A kept part of the strung-together line: the piece `index` (from
/// `raw[index]` to `raw[index + 1]`) between the shares `t0` and `t1`.
#[derive(Clone, Copy, Debug)]
struct Kept {
    index: usize,
    t0: f64,
    t1: f64,
}

/// A join made where two kept parts cross: the chainage of each line at
/// the crossing, and the level of each.
#[derive(Clone, Copy, Debug)]
struct Join {
    from: f64,
    to: f64,
    level_a: f64,
    level_b: f64,
}

/// The strung-together line with everything nearer to the start line than
/// its own distance out cut away, as pieces; and the joins made where two
/// parts cross.
fn trimmed(raw: &[RawPoint], chords: &Chords, whole: bool, total: f64) -> (Vec<LinePiece>, Vec<Join>) {
    let mut kept: Vec<Kept> = Vec::new();
    for index in 0..raw.len().saturating_sub(1) {
        let (a, b) = (&raw[index].point, &raw[index + 1].point);
        let link = raw[index + 1].link;
        if link == Link::Across {
            continue;
        }
        let reach = (raw[index].out - NEAR, raw[index + 1].out - NEAR);
        let own = (link == Link::Along).then(|| chords.own(a.chainage.min(b.chainage), a.chainage.max(b.chainage)));
        let mut cut = chords.too_near(xy(a), xy(b), reach, own);
        cut.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut t = 0.0;
        for (c0, c1) in cut {
            if c0 > t {
                kept.push(Kept { index, t0: t, t1: c0 });
            }
            t = t.max(c1);
        }
        if t < 1.0 {
            kept.push(Kept { index, t0: t, t1: 1.0 });
        }
    }
    kept.retain(|k| {
        let (a, b) = (&raw[k.index].point, &raw[k.index + 1].point);
        dist(xy(a), xy(b)) * (k.t1 - k.t0) > 1e-7
    });
    let at = |k: &Kept, t: f64| between(&raw[k.index].point, &raw[k.index + 1].point, t);
    let mut pieces: Vec<Vec<GradePoint>> = Vec::new();
    // The piece being strung together.
    let mut piece: Vec<GradePoint> = Vec::new();
    let mut joins = Vec::new();
    let mut last: Option<Kept> = None;
    for k in &kept {
        match last {
            Some(l) if l.index + 1 == k.index && l.t1 >= 1.0 && k.t0 <= 0.0 => {}
            // Two runs nearly in line: their ends a hair apart.
            Some(l) if l.index + 2 == k.index && l.t1 >= 1.0 && k.t0 <= 0.0 && dist(xy(&raw[l.index + 1].point), xy(&raw[k.index].point)) < HAIR => {
                piece.push(at(k, 0.0));
            }
            Some(l) => match crossing_join(raw, chords, &l, k) {
                Some((point, join)) => {
                    piece.pop();
                    piece.push(point);
                    joins.push(join);
                }
                None => pieces.push(std::mem::replace(&mut piece, vec![at(k, k.t0)])),
            },
            None => piece.push(at(k, k.t0)),
        }
        piece.push(at(k, k.t1));
        last = Some(*k);
    }
    if !piece.is_empty() {
        pieces.push(piece);
    }
    // A closed line: its end comes back to its start, or the two cross at
    // the closing corner.
    if whole && !kept.is_empty() {
        let (first, end) = (kept[0], kept[kept.len() - 1]);
        let meets = end.index + 2 == raw.len() && end.t1 >= 1.0 && first.index == 0 && first.t0 <= 0.0;
        if !meets {
            if let Some((point, mut join)) = crossing_join(raw, chords, &end, &first) {
                join.to += total;
                joins.push(join);
                let n = pieces.len();
                let last = pieces[n - 1].len();
                pieces[n - 1][last - 1] = GradePoint { chainage: total, ..point };
                pieces[0][0] = GradePoint { chainage: 0.0, ..point };
            }
        }
    }
    let pieces = pieces
        .into_iter()
        .map(|mut points| {
            points.dedup_by(|a, b| dist(xy(a), xy(b)) < SAME_POINT && (a.chainage - b.chainage).abs() < 1e-6);
            points
        })
        .filter(|p| p.len() >= 2)
        .map(|points| LinePiece { points })
        .collect();
    (pieces, joins)
}

/// Where the kept part `a` ends and the kept part `b` starts, both cut at
/// a crossing of the two: the crossing (its level the mean of the two
/// lines there) and the join.
fn crossing_join(raw: &[RawPoint], chords: &Chords, a: &Kept, b: &Kept) -> Option<(GradePoint, Join)> {
    if a.t1 >= 1.0 || b.t0 <= 0.0 {
        return None;
    }
    let (a0, a1) = (&raw[a.index].point, &raw[a.index + 1].point);
    let (b0, b1) = (&raw[b.index].point, &raw[b.index + 1].point);
    let (t, u) = crossing(xy(a0), xy(a1), xy(b0), xy(b1))?;
    let u_a = [a1.east - a0.east, a1.north - a0.north];
    let u_b = [b1.east - b0.east, b1.north - b0.north];
    let (la, lb) = (u_a[0].hypot(u_a[1]), u_b[0].hypot(u_b[1]));
    let sin = ((u_a[0] * u_b[1] - u_a[1] * u_b[0]) / (la * lb)).abs();
    // The cuts are made a hair inside the distance out: a crossing at a
    // cut is about that hair from it.
    let reach = 10.0 * NEAR / sin.max(1e-6) + 1e-9;
    // The crossing is on both kept parts (or a hair past their cut ends).
    if t * la > a.t1 * la + reach || t * la < a.t0 * la - reach || u * lb < b.t0 * lb - reach || u * lb > b.t1 * lb + reach {
        return None;
    }
    let pa = between(a0, a1, t);
    let pb = between(b0, b1, u);
    let need = [&raw[a.index], &raw[a.index + 1], &raw[b.index], &raw[b.index + 1]].iter().map(|r| r.out).fold(f64::INFINITY, f64::min) - 10.0 * NEAR;
    let own: Vec<(f64, f64)> = [(raw[a.index + 1].link, a0, a1), (raw[b.index + 1].link, b0, b1)]
        .iter()
        .filter(|(l, _, _)| *l == Link::Along)
        .map(|(_, x, y)| chords.own(x.chainage.min(y.chainage), x.chainage.max(y.chainage)))
        .collect();
    if chords.clearance(xy(&pa), need.max(0.0), &own) < need {
        return None;
    }
    let point = GradePoint { new_level: (pa.new_level + pb.new_level) / 2.0, ..pa };
    Some((point, Join { from: pa.chainage, to: pb.chainage, level_a: pa.new_level, level_b: pb.new_level }))
}

/// The pieces with every crossing taken apart. Everything left after the
/// cutting is at least its distance out, so where two parts of the line
/// still cross, both are real: the line is split at the crossing into a
/// part that goes on and a part that comes back round to it (a narrow
/// waist of an island splits the new line in two). A part that comes back
/// shorter than `stub` goes: a new line round anything is longer.
fn untangled(mut pieces: Vec<LinePiece>, whole: bool, total: f64, stub: f64) -> Vec<LinePiece> {
    let length = |p: &[GradePoint]| p.windows(2).map(|w| dist(xy(&w[0]), xy(&w[1]))).sum::<f64>();
    for _ in 0..10_000 {
        let Some((ka, s, kb, t, share)) = first_crossing(&pieces) else { break };
        let x = {
            let p = &pieces[ka].points;
            between(&p[s], &p[s + 1], share)
        };
        let (on, back): (Vec<GradePoint>, Vec<GradePoint>) = if ka == kb {
            let p = &pieces[ka].points;
            let mut on: Vec<GradePoint> = p[..=s].to_vec();
            on.push(x);
            on.extend(p[t + 1..].iter().copied());
            let mut back = vec![x];
            back.extend(p[s + 1..=t].iter().copied());
            back.push(GradePoint { chainage: p[t].chainage.max(x.chainage), ..x });
            (on, back)
        } else {
            let (a, b) = (&pieces[ka].points, &pieces[kb].points);
            let mut on: Vec<GradePoint> = a[..=s].to_vec();
            on.push(x);
            on.extend(b[t + 1..].iter().copied());
            let mut back: Vec<GradePoint> = b[..=t].to_vec();
            back.push(x);
            back.extend(a[s + 1..].iter().copied());
            (on, back)
        };
        let mut middle: Vec<LinePiece> = pieces.drain(ka..=kb).collect();
        middle.remove(0);
        middle.pop();
        let mut put = vec![LinePiece { points: on }];
        if length(&back) >= stub {
            put.push(LinePiece { points: back });
        }
        put.extend(middle);
        for (i, p) in put.into_iter().enumerate() {
            pieces.insert(ka + i, p);
        }
    }
    // A closed line: its last piece may cross its first, round the end.
    if whole && pieces.len() >= 2 {
        let n = pieces.len();
        let (last, first) = (&pieces[n - 1].points, &pieces[0].points);
        let mut found = None;
        'look: for s in 0..last.len() - 1 {
            for t in 0..first.len() - 1 {
                if let Some((share, _)) = proper_crossing(xy(&last[s]), xy(&last[s + 1]), xy(&first[t]), xy(&first[t + 1])) {
                    found = Some((s, t, share));
                    break 'look;
                }
            }
        }
        if let Some((s, t, share)) = found {
            let x = between(&last[s], &last[s + 1], share);
            let mut tail: Vec<GradePoint> = last[..=s].to_vec();
            tail.push(GradePoint { chainage: total, ..x });
            let mut head = vec![GradePoint { chainage: 0.0, ..x }];
            head.extend(first[t + 1..].iter().copied());
            // What comes back round: the rest of the last, the start of
            // the first (its chainages on past the end).
            let mut back: Vec<GradePoint> = first[..=t].iter().map(|p| GradePoint { chainage: p.chainage + total, ..*p }).collect();
            back.push(GradePoint { chainage: x.chainage.max(back.last().map_or(0.0, |p| p.chainage)), ..x });
            let mut round: Vec<GradePoint> = vec![x];
            round.extend(last[s + 1..].iter().copied());
            round.extend(back);
            pieces[n - 1].points = tail;
            pieces[0].points = head;
            if length(&round) >= stub {
                pieces.push(LinePiece { points: round });
            }
        }
    }
    pieces.retain(|p| p.points.len() >= 2);
    // Pieces that meet within a hair are one.
    let mut joined: Vec<LinePiece> = Vec::with_capacity(pieces.len());
    for piece in pieces {
        match joined.last_mut() {
            Some(before) if before.points.last().is_some_and(|end| dist(xy(end), xy(&piece.points[0])) < HAIR) => {
                before.points.pop();
                before.points.extend(piece.points);
            }
            _ => joined.push(piece),
        }
    }
    // A piece that comes back to its start within a hair closes on it.
    for piece in &mut joined {
        let n = piece.points.len();
        if n > 3 && dist(xy(&piece.points[0]), xy(&piece.points[n - 1])) < HAIR {
            let first = piece.points[0];
            let last = &mut piece.points[n - 1];
            last.east = first.east;
            last.north = first.north;
        }
    }
    joined
}

/// The first place where the line crosses itself: the piece and straight
/// of the first, the piece and straight of the last it crosses, and the
/// share along the first.
fn first_crossing(pieces: &[LinePiece]) -> Option<(usize, usize, usize, usize, f64)> {
    let segs: Vec<(usize, usize, [f64; 2], [f64; 2])> = pieces
        .iter()
        .enumerate()
        .flat_map(|(k, p)| p.points.windows(2).enumerate().map(move |(i, w)| (k, i, xy(&w[0]), xy(&w[1]))))
        .collect();
    let lo = |s: &(usize, usize, [f64; 2], [f64; 2])| s.2[0].min(s.3[0]);
    let hi = |s: &(usize, usize, [f64; 2], [f64; 2])| s.2[0].max(s.3[0]);
    let mut order: Vec<usize> = (0..segs.len()).collect();
    order.sort_by(|&a, &b| lo(&segs[a]).total_cmp(&lo(&segs[b])));
    let mut best: Option<(usize, usize, f64)> = None;
    for (x, &a) in order.iter().enumerate() {
        for &b in &order[x + 1..] {
            if lo(&segs[b]) > hi(&segs[a]) {
                break;
            }
            let (a, b) = (a.min(b), a.max(b));
            let (sa, sb) = (&segs[a], &segs[b]);
            let ring_ends = sa.0 == sb.0 && sa.1 == 0 && sb.1 + 2 == pieces[sa.0].points.len();
            if sa.0 == sb.0 && (sb.1 == sa.1 + 1 || ring_ends) {
                continue;
            }
            if let Some((share, _)) = proper_crossing(sa.2, sa.3, sb.2, sb.3) {
                if best.is_none_or(|(ba, bb, _)| a < ba || (a == ba && b > bb)) {
                    best = Some((a, b, share));
                }
            }
        }
    }
    best.map(|(a, b, share)| (segs[a].0, segs[a].1, segs[b].0, segs[b].1, share))
}

/// Where two straight pieces cross, each through the other (not where one
/// only touches the other), as the share along each.
fn proper_crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<(f64, f64)> {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    if side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0 {
        crossing(a, b, c, d)
    } else {
        None
    }
}

/// The gaps: the chainages of the start line that no piece covers (a
/// piece covers from each of its points to the next, a join across
/// swallowed start line too).
fn gaps_between(pieces: &[LinePiece], of_runs: &[Gap], range: (f64, f64), worked: (f64, f64), whole: bool, total: f64, side: Side) -> Vec<Gap> {
    let reason = |from: f64, to: f64| {
        let mut said: Vec<&str> = of_runs.iter().filter(|g| g.from <= to + 1e-6 && g.to >= from - 1e-6).map(|g| g.reason.as_str()).collect();
        said.dedup();
        if said.is_empty() {
            format!("nothing on the {} there is its distance out from the whole start line (the start line comes too near itself)", side_word(side))
        } else {
            said.join("; ")
        }
    };
    let gap = |from: f64, to: f64| Gap { side, from, to, reason: reason(from, to) };
    if pieces.is_empty() {
        return vec![gap(range.0, range.1)];
    }
    let mut covered: Vec<(f64, f64)> = Vec::new();
    for piece in pieces {
        for w in piece.points.windows(2) {
            let (lo, hi) = (w[0].chainage.min(w[1].chainage), w[0].chainage.max(w[1].chainage));
            if whole && hi > total + 1e-9 {
                if lo < total {
                    covered.push((lo, total));
                    covered.push((0.0, hi - total));
                } else {
                    covered.push((lo - total, hi - total));
                }
            } else {
                covered.push((lo, hi));
            }
        }
    }
    covered.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The line as worked out may stop a hair short of the ends of the
    // range: the gaps of the runs say what is there.
    let mut gaps: Vec<Gap> = of_runs.iter().filter(|g| g.to <= worked.0 + 1e-6 || g.from >= worked.1 - 1e-6).cloned().collect();
    let mut at = worked.0;
    for (lo, hi) in covered {
        if lo > at + 1e-6 {
            gaps.push(gap(at, lo));
        }
        at = at.max(hi);
    }
    if worked.1 > at + 1e-6 {
        gaps.push(gap(at, worked.1));
    }
    gaps.sort_by(|a, b| a.from.total_cmp(&b.from));
    gaps
}

/// Says where the start line has no new line of its own left: a run of
/// it whose new line is all cut away, or a stretch between two lines
/// joined where they cross with a run or a gap of a run wholly inside.
fn swallowed(done: &[(f64, f64, Extended)], k: usize, pieces: &[LinePiece], of_runs: &[Gap], joins: &[Join], total: f64, notes: &mut Vec<String>) {
    if pieces.is_empty() {
        return; // the gap says it all
    }
    let mut stretches: Vec<(f64, f64)> = Vec::new();
    for (lo, hi, ext) in done {
        let had = ext.lines[k].pieces.iter().any(|p| p.points.len() >= 2);
        let left = pieces.iter().flat_map(|p| p.points.iter()).any(|p| p.chainage > lo + 1e-6 && p.chainage < hi - 1e-6);
        if had && !left && hi - lo > 1e-6 {
            stretches.push((*lo, *hi));
        }
    }
    for j in joins {
        // Wholly between the two lines joined; past the end of a closed
        // line, round again.
        let inside = |lo: f64, hi: f64| hi - lo > 1e-6 && [0.0, total].iter().any(|s| lo + s >= j.from - 1e-6 && hi + s <= j.to + 1e-6);
        let runs = done.iter().any(|(lo, hi, _)| inside(*lo, *hi));
        if runs || of_runs.iter().any(|g| inside(g.from, g.to)) {
            stretches.push((j.from, j.to));
        }
    }
    stretches.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in stretches {
        match merged.last_mut() {
            Some(last) if lo <= last.1 + 1e-6 => last.1 = last.1.max(hi),
            _ => merged.push((lo, hi)),
        }
    }
    for (from, to) in merged {
        let stretch = if to > total + 1e-9 {
            format!("chainage {from:.3} to the end and 0.000 - {:.3}", to - total)
        } else {
            format!("chainage {from:.3} - {to:.3}")
        };
        notes.push(format!("{stretch}: the start line there has no new line of its own (it is swallowed by the lines either side)"));
    }
}

/// Says the joins where the two lines meet more than `LEVEL_SAID` apart
/// in level. Joins one after another with no gap between them (every
/// chord of a kerb return drawn in short chords) are said as one line.
fn level_notes(joins: &[Join], gaps: &[Gap], notes: &mut Vec<String>) {
    let mut said: Vec<(f64, f64)> = joins.iter().filter_map(|j| {
        let d = (j.level_a - j.level_b).abs();
        (d > LEVEL_SAID).then_some((j.from, d))
    }).collect();
    said.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut groups: Vec<(f64, f64, usize, f64)> = Vec::new();
    for (at, d) in said {
        match groups.last_mut() {
            Some(g) if !gaps.iter().any(|gap| gap.to > g.1 && gap.from < at) => {
                g.1 = at;
                g.2 += 1;
                g.3 = g.3.max(d);
            }
            _ => groups.push((at, at, 1, d)),
        }
    }
    for (from, to, count, most) in groups {
        if count == 1 {
            notes.push(format!("chainage {from:.3}: the two lines meet {most:.3} apart in level; the mean is used"));
        } else {
            notes.push(format!("chainage {from:.3} - {to:.3}: {count} joins where the two lines meet up to {most:.3} apart in level; the mean is used"));
        }
    }
}

fn starts_at(points: &[GradePoint], chainage: f64) -> bool {
    points.first().is_some_and(|p| (p.chainage - chainage).abs() < 1e-3)
}

fn take(into: &mut Deviation, other: Deviation) {
    if other.plan > into.plan {
        into.plan = other.plan;
        into.plan_at = other.plan_at;
    }
    if other.level > into.level {
        into.level = other.level;
        into.level_at = other.level_at;
    }
}

fn xy(p: &GradePoint) -> [f64; 2] {
    [p.east, p.north]
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Where two straight pieces cross, as the share along each; none when
/// they do not cross within both.
fn crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<(f64, f64)> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-15 {
        return None;
    }
    let q = [c[0] - a[0], c[1] - a[1]];
    let t = (q[0] * s[1] - q[1] * s[0]) / den;
    let u = (q[0] * r[1] - q[1] * r[0]) / den;
    ((-1e-12..=1.0 + 1e-12).contains(&t) && (-1e-12..=1.0 + 1e-12).contains(&u)).then_some((t, u))
}

/// The point of the new line made at a corner: on the start line's
/// corner, at the corner's chainage.
fn corner_point(from: &GradePoint, at: [f64; 2], level: f64, grade: f64, side: Side) -> GradePoint {
    let out = [at[0] - from.start_east, at[1] - from.start_north];
    let len = out[0].hypot(out[1]);
    let signed = match side {
        Side::Left => -len,
        _ => len,
    };
    GradePoint {
        east: at[0],
        north: at[1],
        new_level: level,
        new_offset: from.start_offset + signed,
        grade,
        difference: None,
        direction: if len > 0.0 { [out[0] / len, out[1] / len] } else { from.direction },
        ..*from
    }
}

/// The level of a straight piece of the new line, carried on to a point:
/// in proportion to the distance along it.
fn carried(a: &GradePoint, b: &GradePoint, at: [f64; 2]) -> f64 {
    let ab = [b.east - a.east, b.north - a.north];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    if len2 == 0.0 {
        return b.new_level;
    }
    let t = ((at[0] - a.east) * ab[0] + (at[1] - a.north) * ab[1]) / len2;
    a.new_level + t * (b.new_level - a.new_level)
}
