//! Without an alignment: the start line is the baseline.
//!
//! Chainage 0 is at the start of the start line and the chainage is the
//! distance along it in plan; the way out is square to it and its own
//! offset is 0. Left and right are seen along the start line.
//!
//! Along a smooth run of the start line (straights and arcs that meet
//! tangent) the work is the same as with an alignment: the run is the
//! alignment. At a corner the way out jumps, so the start line is cut into
//! runs at its corners, each run is worked on its own, and the new lines
//! of two runs are put together at the corner:
//!
//! - at an *outside* corner the two new lines do not reach each other:
//!   both are carried on straight until they meet, and the meeting is a
//!   point of the line (a mitre);
//! - at an *inside* corner they cross: both are cut back to the crossing,
//!   so the line has no loop in it.
//!
//! Where the two new lines neither cross nor meet ahead of them, or one of
//! them has a gap at the corner, the corner is a gap and is listed. The
//! level of a joined point is the mean of the two lines carried on to it:
//! where both runs lie in one plane the two are the same.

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
    if closed {
        let first = v[0];
        let last = *v.last().unwrap();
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
        part.last_mut().unwrap().bulge = 0.0;
        let mut line = String3d::new(&start.name, part)?;
        line.levels = start.levels;
        let length = line.length();
        runs.push(Run { line, from });
        from += length;
    }
    Ok((runs, closes_with_corner))
}

/// Extend the start line on its own grade with no alignment: the start
/// line is the baseline. `job.alignment` is not used (give
/// [`StringLine::new`] of the start line); `closed` says the start line
/// closes on itself, as a kerb island does.
pub fn extend_along_start(job: &Job<'_>, closed: bool) -> Result<Extended, Error> {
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
    let mut lines = Vec::with_capacity(sides.len());
    for (k, (side, name)) in sides.into_iter().enumerate() {
        let mut pieces: Vec<LinePiece> = Vec::new();
        let mut gaps: Vec<Gap> = Vec::new();
        let mut deviation = Deviation::default();
        let mut corner: Option<f64> = None;
        for (lo, hi, ext) in &done {
            let line = &ext.lines[k];
            take(&mut deviation, line.deviation);
            gaps.extend(line.gaps.iter().cloned());
            for (i, piece) in line.pieces.iter().enumerate() {
                let at_corner = i == 0 && corner.is_some_and(|c| (c - lo).abs() < 1e-9) && starts_at(piece, *lo);
                let last = pieces.last_mut().filter(|p| at_corner && p.points.last().is_some_and(|q| (q.chainage - lo).abs() < 1e-3));
                match last {
                    Some(last) => match join(&last.points, &piece.points, side) {
                        Ok(points) => last.points = points,
                        Err(reason) => {
                            gaps.push(Gap { side, from: *lo, to: *lo, reason });
                            pieces.push(piece.clone());
                        }
                    },
                    None => pieces.push(piece.clone()),
                }
            }
            corner = line.pieces.last().and_then(|p| p.points.last()).filter(|q| (q.chainage - hi).abs() < 1e-3).map(|_| *hi);
        }
        // A closed line: its end meets its start.
        if whole && corner.is_some() && pieces.first().is_some_and(|p| starts_at(p, 0.0)) {
            let last = pieces.last().unwrap().points.clone();
            let first = pieces[0].points.clone();
            let joined = if closes_with_corner { junction(&last, &first, side, pieces.len() == 1) } else { smooth(&last, &first) };
            match joined {
                Ok(j) if pieces.len() == 1 => {
                    if j.b_from >= j.keep_a {
                        gaps.push(Gap { side, from: total, to: total, reason: format!("the new line on the {} is cut away at the corners", side_word(side)) });
                    } else {
                        let mut ring = vec![GradePoint { chainage: 0.0, ..j.point }];
                        ring.extend(first[j.b_from..j.keep_a].iter().copied());
                        ring.push(GradePoint { chainage: total, ..j.point });
                        pieces[0].points = ring;
                    }
                }
                Ok(j) => {
                    let mut merged: Vec<GradePoint> = last[..j.keep_a].to_vec();
                    merged.push(GradePoint { chainage: total, ..j.point });
                    merged.extend(first[j.b_from..].iter().copied());
                    pieces.pop();
                    pieces[0].points = merged;
                }
                Err(reason) => gaps.push(Gap { side, from: total, to: total, reason }),
            }
        }
        lines.push(ExtendedLine { name, side, pieces, gaps, deviation });
    }
    Ok(Extended { lines, checking_step })
}

fn starts_at(piece: &LinePiece, chainage: f64) -> bool {
    piece.points.first().is_some_and(|p| (p.chainage - chainage).abs() < 1e-3)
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

/// How far back from a corner the crossing of the two new lines is looked
/// for: the cut back at an inside corner is the distance out times the
/// tangent of half the turn, so four times the distance out covers turns
/// up to 150 degrees; a sharper turn is looked at whole.
fn reach(a: &[GradePoint], b: &[GradePoint]) -> f64 {
    let c = [b[0].start_east, b[0].start_north];
    4.0 * dist(xy(a.last().unwrap()), c).max(dist(xy(&b[0]), c)) + 1e-3
}

/// Where the new lines of two runs are put together at a corner: `a`
/// ends at the corner and `b` starts there. The line is `a[..keep_a]`,
/// then `point`, then `b[b_from..]`.
struct Junction {
    keep_a: usize,
    point: GradePoint,
    b_from: usize,
}

/// The new lines of two runs put together at the corner between them.
fn join(a: &[GradePoint], b: &[GradePoint], side: Side) -> Result<Vec<GradePoint>, String> {
    let j = junction(a, b, side, false)?;
    let mut out: Vec<GradePoint> = a[..j.keep_a].to_vec();
    out.push(j.point);
    out.extend(b[j.b_from..].iter().copied());
    Ok(out)
}

/// `same`: `a` and `b` are the same points (a closed line of one piece):
/// a piece is not crossed by itself or by the piece next to it.
fn junction(a: &[GradePoint], b: &[GradePoint], side: Side, same: bool) -> Result<Junction, String> {
    let (pa, pb) = (a.last().unwrap(), &b[0]);
    if dist(xy(pa), xy(pb)) < SAME_POINT {
        return smooth(a, b);
    }
    let corner = [pb.start_east, pb.start_north];
    // Inside: the two lines cross. The crossing nearest the corner along
    // both lines is the one: everything past it is a loop.
    let r = reach(a, b);
    let a_from = a.iter().rposition(|p| dist(xy(p), corner) > r).unwrap_or(0);
    let b_to = b.iter().position(|p| dist(xy(p), corner) > r).unwrap_or(b.len() - 1);
    for i in (a_from..a.len().saturating_sub(1)).rev() {
        for j in 0..b_to.min(b.len() - 1) {
            if same && j + 1 >= i {
                break;
            }
            if let Some((t, u)) = crossing(xy(&a[i]), xy(&a[i + 1]), xy(&b[j]), xy(&b[j + 1])) {
                let at = [a[i].east + t * (a[i + 1].east - a[i].east), a[i].north + t * (a[i + 1].north - a[i].north)];
                let la = a[i].new_level + t * (a[i + 1].new_level - a[i].new_level);
                let lb = b[j].new_level + u * (b[j + 1].new_level - b[j].new_level);
                let point = corner_point(pb, at, (la + lb) / 2.0, (pa.grade + pb.grade) / 2.0, side);
                return Ok(Junction { keep_a: i + 1, point, b_from: j + 1 });
            }
        }
    }
    // Outside: carried on straight, the two lines meet ahead of both.
    let gone = || format!("the new lines on the {} do not meet at the corner", side_word(side));
    if a.len() < 2 || b.len() < 2 {
        return Err(gone());
    }
    let (a0, b1) = (&a[a.len() - 2], &b[1]);
    let u = [pa.east - a0.east, pa.north - a0.north];
    let v = [pb.east - b1.east, pb.north - b1.north];
    let den = u[0] * v[1] - u[1] * v[0];
    if den.abs() < 1e-15 {
        return Err(gone());
    }
    let q = [pb.east - pa.east, pb.north - pa.north];
    let s = (q[0] * v[1] - q[1] * v[0]) / den;
    let t = (q[0] * u[1] - q[1] * u[0]) / den;
    if s < 0.0 || t < 0.0 {
        return Err(gone());
    }
    let at = [pa.east + s * u[0], pa.north + s * u[1]];
    let level = (carried(a0, pa, at) + carried(b1, pb, at)) / 2.0;
    let point = corner_point(pb, at, level, (pa.grade + pb.grade) / 2.0, side);
    Ok(Junction { keep_a: a.len(), point, b_from: 0 })
}

/// Two lines whose ends are on top of each other (within a millimetre):
/// one point, at the mean of the two.
fn smooth(a: &[GradePoint], b: &[GradePoint]) -> Result<Junction, String> {
    let (pa, pb) = (a.last().unwrap(), &b[0]);
    if dist(xy(pa), xy(pb)) >= 1e-3 {
        return Err("the new line does not close".into());
    }
    let point = GradePoint { east: (pa.east + pb.east) / 2.0, north: (pa.north + pb.north) / 2.0, new_level: (pa.new_level + pb.new_level) / 2.0, ..*pb };
    Ok(Junction { keep_a: a.len() - 1, point, b_from: 1 })
}
