//! Extending the start line on its own grade.
//!
//! The chainages to work at and the tries between them are one list of
//! chainages, and the work is done at every one of them: each of them
//! works or does not, and every change from one to the other is a place
//! to halve to. A gap is a run of places where the work does not work,
//! and a second gap in the same step needs no case of its own.
//!
//! Where the work goes wrong the line stops and starts again after it:
//! the gap is never bridged, and it is listed so that it can be seen. The
//! line comes back in pieces, one for each run of chainages that worked,
//! so that nothing drawn from it can cross a gap.
//!
//! The place where the work stops is found by halving the step, so that
//! the line ends where the work really stops and not at the chainage
//! before it: the line and the gap meet exactly, and the pieces and the
//! gaps together cover the start line once.
//!
//! Only the chainages to work at and the ends of the gaps become points
//! of the line: the tries only find the gaps.

use super::alignment::{right_of, Alignment};
use ocs_tin::{Tin, TriangleCut};

use super::error::Error;
use super::grade_from::{grade_at, Grade, GradeSettings};
use super::section::{section, Section};
use super::square_to::{direction_at, Direction};
use super::stations::{station_of, stations, Station, StationSettings};
use super::string3d::String3d;
use super::target::{target_at, At, Target};
use super::Side;

/// How close together the two ends of the step must be before the place
/// of a gap is taken as found: a millimetre. The brief asks for the place
/// of a gap to a millimetre.
const EXACT: f64 = 1e-3;

/// How far a chainage may be from a whole number of steps and still count
/// as one: a billionth of a step. It puts back what the rounding of the
/// machine takes off, and it is small enough not to reach the next step.
const STEP_SLACK: f64 = 1e-9;

/// The job: extend the start line on its own grade.
pub struct Job<'a> {
    /// The alignment the work is measured along.
    pub alignment: &'a dyn Alignment,
    /// The line the design ends at.
    pub start: &'a String3d,
    /// The strings in use: the start line and any others.
    pub strings: &'a [String3d],
    /// The grade to follow.
    pub grade: Grade,
    /// How far to go.
    pub target: Target,
    /// The chainages to work at.
    pub stations: StationSettings,
    /// The way out.
    pub direction: Direction,
    /// The ground, when the target needs it.
    pub surface: Option<&'a Tin>,
    /// Which side to work on.
    pub side: Side,
    /// The name of the new line on the left.
    pub left_name: Option<String>,
    /// The name of the new line on the right.
    pub right_name: Option<String>,
    /// The settings of the grade.
    pub grade_settings: GradeSettings,
}

/// The result: the new lines, and the gaps in them.
#[derive(Clone, Debug)]
pub struct Extended {
    /// The new lines, one for each side worked.
    pub lines: Vec<ExtendedLine>,
    /// The step between the tries made between the chainages to work at:
    /// none when there were no tries.
    pub checking_step: Option<f64>,
}

/// A new line.
#[derive(Clone, Debug)]
pub struct ExtendedLine {
    /// The name of the line.
    pub name: String,
    /// The side of the start line it is on.
    pub side: Side,
    /// Its pieces: one for each run of chainages that worked. The gaps
    /// are between the pieces.
    pub pieces: Vec<LinePiece>,
    /// The gaps in it: where it stops and starts again.
    pub gaps: Vec<Gap>,
    /// How far the straight line between two chainages is from the true
    /// place. Nothing when the work was not tried between the chainages.
    pub deviation: Deviation,
    /// What the work has to say about the line besides its gaps: corners
    /// cut off, runs swallowed, joins whose two levels differ.
    pub notes: Vec<String>,
}

/// How far the straight line between two chainages is from the true place.
///
/// The work is tried between the chainages to work at, and each try shows
/// how far the straight line between the two chainages is from the true
/// place of the work. The greatest of each is kept, with the chainage it
/// is at, so that the user can see whether the chainages are too far
/// apart.
#[derive(Clone, Copy, Debug, Default)]
pub struct Deviation {
    /// The greatest distance in plan, in metres.
    pub plan: f64,
    /// The chainage where it is the greatest.
    pub plan_at: f64,
    /// The greatest difference in level, in metres.
    pub level: f64,
    /// The chainage where it is the greatest.
    pub level_at: f64,
}

impl Deviation {
    /// The greater of the two, in plan and in level.
    fn take(&mut self, other: Deviation) {
        if other.plan > self.plan {
            self.plan = other.plan;
            self.plan_at = other.plan_at;
        }
        if other.level > self.level {
            self.level = other.level;
            self.level_at = other.level_at;
        }
    }
}

/// A piece of a new line: the points between two gaps.
#[derive(Clone, Debug)]
pub struct LinePiece {
    /// The points of the piece, in the order they come along the road.
    pub points: Vec<GradePoint>,
}

/// A point of a new line.
#[derive(Clone, Copy, Debug)]
pub struct GradePoint {
    /// The chainage.
    pub chainage: f64,
    /// The side of the start line.
    pub side: Side,
    /// Where the start line is there.
    pub start_east: f64,
    pub start_north: f64,
    /// The offset of the start line, square to the alignment.
    pub start_offset: f64,
    /// The level of the start line there.
    pub start_level: f64,
    /// The grade there, in percent.
    pub grade: f64,
    /// Where the new line is.
    pub east: f64,
    pub north: f64,
    /// The offset of the new line, square to the alignment.
    pub new_offset: f64,
    /// The level of the new line there.
    pub new_level: f64,
    /// The level of the string the grade met, less the level of the grade.
    pub difference: Option<f64>,
    /// The way out there.
    pub direction: [f64; 2],
}

/// A gap in a line: where it stops and starts again.
#[derive(Clone, Debug)]
pub struct Gap {
    /// The side of the start line the gap is on.
    pub side: Side,
    /// The chainage where the work stops.
    pub from: f64,
    /// The chainage where the work starts again.
    pub to: f64,
    /// Why it went wrong, in plain words.
    pub reason: String,
}

/// One place the work is tried: a chainage to work at, or a try between
/// two of them.
#[derive(Clone, Copy, Debug)]
struct Place {
    /// The chainage.
    chainage: f64,
    /// Whether it is a chainage to work at.
    station: bool,
}

/// A try that worked: it gives no points to the line, only the distance
/// from the true place.
#[derive(Clone, Debug)]
struct Try {
    /// The point of the work.
    point: GradePoint,
}

/// The work on one side of the start line, as it is found: the pieces of
/// the line, the gaps in it, and where the work last worked.
struct SideWork<'a> {
    /// The side of the start line worked.
    side: Side,
    /// The strings in use: the start line first, then the others.
    strings: Vec<&'a String3d>,
    /// The ground, made ready once.
    cutter: Option<&'a TriangleCut>,
    /// The chainage where the start line starts: the work is measured
    /// between the ends of it.
    string_from: f64,
    /// The chainage where the start line ends.
    string_to: f64,
    /// The points of the piece being built.
    points: Vec<GradePoint>,
    /// The pieces finished.
    pieces: Vec<LinePiece>,
    /// The gaps found.
    gaps: Vec<Gap>,
    /// Where the work last worked: the chainage and the section there.
    last_good: Option<(f64, Section)>,
    /// The chainage where the work last failed.
    last_bad: f64,
    /// Whether the work is in a gap now.
    in_gap: bool,
    /// Where the gap being built starts.
    gap_from: f64,
    /// Why the work went wrong, in plain words.
    reason: String,
    /// The tries that worked.
    tries: Vec<Try>,
}

impl<'a> SideWork<'a> {
    /// A new side to work on.
    fn new(
        side: Side,
        strings: Vec<&'a String3d>,
        cutter: Option<&'a TriangleCut>,
        string_from: f64,
        string_to: f64,
    ) -> SideWork<'a> {
        SideWork {
            side,
            strings,
            cutter,
            string_from,
            string_to,
            points: Vec::new(),
            pieces: Vec::new(),
            gaps: Vec::new(),
            last_good: None,
            last_bad: string_from,
            in_gap: false,
            gap_from: string_from,
            reason: String::new(),
            tries: Vec::new(),
        }
    }

    /// The work was done at this place.
    fn worked(
        &mut self,
        job: &Job<'_>,
        point: GradePoint,
        place: &Place,
        sec: &Section,
    ) -> Result<(), Error> {
        if !place.station {
            // A try: it gives no points to the line, only the distance
            // from the true place.
            self.tries.push(Try { point });
        }
        if self.in_gap {
            // The work starts again. The place where it starts is found
            // by halving the step between the last place that failed and
            // this one, so that the line and the gap meet exactly.
            let (_, start) = first_working(
                job,
                self.last_bad,
                point.chainage,
                self.section_before(),
                &self.strings,
                self.cutter,
                self.side,
            )?;
            self.close_gap(start.chainage);
            self.points.push(start);
            // The chainage to work at is a point of the line as well,
            // unless it is the end of the gap that has just been found:
            // the line has no two points on top of each other.
            if place.station {
                self.push_point(point);
            }
        } else if place.station {
            self.push_point(point);
        }
        self.last_good = Some((point.chainage, sec.clone()));
        Ok(())
    }

    /// The work could not be done at this place.
    fn failed(&mut self, job: &Job<'_>, chainage: f64, reason: &str) -> Result<(), Error> {
        if !self.in_gap {
            // The work stops here. The place where it stops is found by
            // halving the step between the last place that worked and
            // this one.
            let from = match &self.last_good {
                Some((good, sec)) => {
                    let (place, point) = last_working(
                        job,
                        *good,
                        chainage,
                        Some(sec),
                        &self.strings,
                        self.cutter,
                        self.side,
                    )?;
                    self.push_point(point);
                    place
                }
                // Nothing has worked yet: the gap starts where the
                // start line starts.
                None => self.string_from,
            };
            self.in_gap = true;
            self.gap_from = from;
            self.reason = reason.to_string();
            // The piece is finished: it ends where the gap starts.
            if !self.points.is_empty() {
                self.pieces.push(LinePiece {
                    points: std::mem::take(&mut self.points),
                });
            }
        }
        self.last_bad = chainage;
        Ok(())
    }

    /// The work is finished: the line and the gaps are ready.
    fn finish(&mut self) {
        if self.in_gap {
            // The gap runs to the end of the start line.
            self.close_gap(self.string_to);
        }
        if !self.points.is_empty() {
            self.pieces.push(LinePiece {
                points: std::mem::take(&mut self.points),
            });
        }
    }

    /// The gap ends here.
    fn close_gap(&mut self, to: f64) {
        // A gap shorter than a millimetre is not a gap: the line simply
        // ends where the start line ends, and there is nothing to cross.
        if to - self.gap_from >= EXACT {
            self.gaps.push(Gap {
                side: self.side,
                from: self.gap_from,
                to,
                reason: self.reason.clone(),
            });
        }
        self.in_gap = false;
    }

    /// A point of the line: one that is on top of another is left out, so
    /// that the line has no two points on top of each other.
    fn push_point(&mut self, point: GradePoint) {
        if let Some(last) = self.points.last() {
            if (last.chainage - point.chainage).abs() < EXACT {
                return;
            }
        }
        self.points.push(point);
    }

    /// The section at the last place that worked, which the tries and the
    /// halving follow on from.
    fn section_before(&self) -> Option<&Section> {
        self.last_good.as_ref().map(|(_, sec)| sec)
    }
}

/// Extend the start line on its own grade.
///
/// The lines are worked out at the chainages to work at and at the tries
/// between them; where a place goes wrong the line stops there and starts
/// again after it, and the gap is listed.
pub fn extend(job: &Job<'_>) -> Result<Extended, Error> {
    let sides: Vec<Side> = match job.side {
        Side::Both => vec![Side::Left, Side::Right],
        side => vec![side],
    };
    // The names are checked before any work is done.
    let mut names: Vec<String> = Vec::with_capacity(sides.len());
    for side in &sides {
        let name = match side {
            Side::Left => job.left_name.as_ref(),
            Side::Right => job.right_name.as_ref(),
            Side::Both => None,
        };
        let Some(name) = name else {
            return Err(Error::Settings(format!(
                "the new line on the {} has no name",
                side_word(*side)
            )));
        };
        names.push(name.clone());
    }
    // The numbers are checked before any work is done.
    if let Grade::Percent(percent) = &job.grade {
        if !percent.is_finite() {
            return Err(Error::Settings("the grade must be a number".into()));
        }
    }
    job.target.check()?;
    // The strings in use: the start line first, then the others.
    let others: Vec<&String3d> = job
        .strings
        .iter()
        .filter(|s| s.name != job.start.name)
        .collect();
    // Two strings with the same name would make the section ambiguous.
    for (i, one) in job.strings.iter().enumerate() {
        for two in job.strings.iter().skip(i + 1) {
            if one.name == two.name {
                return Err(Error::Settings(format!(
                    "two strings are called {}, so the section would be ambiguous",
                    one.name
                )));
            }
        }
    }
    let mut all: Vec<&String3d> = Vec::with_capacity(others.len() + 1);
    all.push(job.start);
    all.extend(others.iter().copied());
    let list = stations(
        job.alignment,
        job.start,
        others.iter().copied(),
        &job.stations,
    )?;
    // The ground is made ready once: the same surface is cut again and
    // again, and making it ready is the slow part of it.
    let cutter = match job.surface {
        Some(surface) => Some(surface.cutter().map_err(|e| Error::Data(e.0))?),
        None => None,
    };
    // The ends of the start line: the work is measured between them.
    let first = list.first().map(|s| s.chainage).unwrap_or(job.stations.from);
    let last = list.last().map(|s| s.chainage).unwrap_or(job.stations.to);
    let string_from =
        chainage_of_vertex(job.alignment, job.start.vertices.first(), first, last).unwrap_or(first);
    let string_to =
        chainage_of_vertex(job.alignment, job.start.vertices.last(), first, last).unwrap_or(last);
    // The number of tries the checking would make: it is counted before
    // any of them is made, so that a silly checking step is refused
    // rather than tried.
    if let Some(step) = job.stations.checking_step {
        let mut tries = 0usize;
        for pair in list.windows(2) {
            tries = tries.saturating_add(tries_between(
                pair[1].chainage - pair[0].chainage,
                step,
            ));
        }
        if tries > job.stations.max_stations {
            return Err(Error::Settings(format!(
                "the checking step is too small: there would be more than {} tries",
                job.stations.max_stations
            )));
        }
    }
    // The places to try: the chainages to work at and the tries between
    // them are one list.
    let places = places(&list, job.stations.checking_step);
    // The work on each side.
    let mut works: Vec<SideWork<'_>> = sides
        .iter()
        .map(|side| SideWork::new(*side, all.clone(), cutter.as_ref(), string_from, string_to))
        .collect();
    let mut previous: Option<Section> = None;
    for place in &places {
        let sec = match section(
            job.alignment,
            all.iter().copied(),
            place.chainage,
            previous.as_ref(),
        ) {
            Ok(sec) => sec,
            Err(e) => {
                let reason = e.message().to_string();
                for work in works.iter_mut() {
                    work.failed(job, place.chainage, &reason)?;
                }
                continue;
            }
        };
        for (i, side) in sides.iter().enumerate() {
            match work_at(job, &sec, *side, cutter.as_ref(), &all) {
                Ok(point) => works[i].worked(job, point, place, &sec)?,
                Err(e) => works[i].failed(job, place.chainage, e.message())?,
            }
        }
        previous = Some(sec);
    }
    // The pieces and the gaps of each side.
    let mut lines: Vec<ExtendedLine> = Vec::with_capacity(sides.len());
    for (i, side) in sides.iter().enumerate() {
        let work = &mut works[i];
        work.finish();
        let points: Vec<&GradePoint> = work
            .pieces
            .iter()
            .flat_map(|piece| piece.points.iter())
            .collect();
        let deviation = deviation_of(&work.tries, &points);
        lines.push(ExtendedLine {
            name: names[i].clone(),
            side: *side,
            pieces: std::mem::take(&mut work.pieces),
            gaps: std::mem::take(&mut work.gaps),
            deviation,
            notes: Vec::new(),
        });
    }
    Ok(Extended {
        lines,
        checking_step: job.stations.checking_step,
    })
}

/// The chainages to work at and the tries between them, in the order they
/// come along the road.
///
/// The tries are at the checking step from the chainage before, so that a
/// checking step the same size as the space between two chainages to work
/// at leaves nothing to try between them.
fn places(stations: &[Station], step: Option<f64>) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::with_capacity(stations.len());
    for (i, station) in stations.iter().enumerate() {
        out.push(Place {
            chainage: station.chainage,
            station: true,
        });
        let (Some(step), Some(next)) = (step, stations.get(i + 1)) else {
            continue;
        };
        let count = tries_between(next.chainage - station.chainage, step);
        for k in 1..=count {
            let chainage = station.chainage + k as f64 * step;
            if chainage >= next.chainage {
                break;
            }
            out.push(Place {
                chainage,
                station: false,
            });
        }
    }
    out
}

/// The number of tries between two chainages to work at, the step apart.
///
/// The last value of a range is lost to the rounding of the machine when
/// it is divided: six steps of 0.2 m give 2.9999999999999996, and the
/// step that is left out is put back here.
fn tries_between(span: f64, step: f64) -> usize {
    if !(span > 0.0 && step > 0.0) || !span.is_finite() {
        return 0;
    }
    let ratio = span / step;
    if !ratio.is_finite() {
        return usize::MAX;
    }
    (ratio - STEP_SLACK).floor().max(0.0) as usize
}

/// How far the straight line between two chainages is from the true place,
/// over every try that worked.
///
/// The tries are the ones between the chainages to work at, and the
/// straight line is the one between the two points of the line that the
/// try is between: the points of the line are the chainages to work at
/// and the ends of the gaps, so a try next to a gap is measured against
/// the end of the gap.
fn deviation_of(tries: &[Try], points: &[&GradePoint]) -> Deviation {
    let mut out = Deviation::default();
    for try_ in tries {
        let Some(one) = points.iter().rev().find(|p| p.chainage <= try_.point.chainage) else {
            continue;
        };
        let Some(two) = points.iter().find(|p| p.chainage > try_.point.chainage) else {
            continue;
        };
        out.take(deviation_at(one, two, &try_.point));
    }
    out
}

/// How far the straight line between two chainages is from the true place
/// of the work at one chainage.
fn deviation_at(one: &GradePoint, two: &GradePoint, point: &GradePoint) -> Deviation {
    // In plan: the distance from the true place to the straight line
    // between the two chainages.
    let plan = super::geom::distance_to_piece(
        [point.east, point.north],
        [one.east, one.north],
        [two.east, two.north],
    );
    // In level: the difference from the straight line between the two
    // levels, taken along the chainage.
    let span = two.chainage - one.chainage;
    let level = if span.abs() > 0.0 {
        let along = (point.chainage - one.chainage) / span;
        point.new_level - (one.new_level + along * (two.new_level - one.new_level))
    } else {
        0.0
    };
    Deviation {
        plan,
        plan_at: point.chainage,
        level: level.abs(),
        level_at: point.chainage,
    }
}

/// The chainage where the alignment is square to the vertex, when it is
/// inside the range of the work.
fn chainage_of_vertex(
    alignment: &dyn Alignment,
    vertex: Option<&super::string3d::Vertex>,
    first: f64,
    last: f64,
) -> Option<f64> {
    let vertex = vertex?;
    station_of(alignment, [vertex.east, vertex.north], first, last)
}

/// The last chainage at which the work still works, and the point there.
///
/// The step between the last chainage that worked and the first one that
/// did not is halved until the two ends of the step are within a
/// millimetre of each other.
fn last_working(
    job: &Job<'_>,
    good: f64,
    bad: f64,
    previous: Option<&Section>,
    strings: &[&String3d],
    cutter: Option<&TriangleCut>,
    side: Side,
) -> Result<(f64, GradePoint), Error> {
    let mut lo = good;
    let mut hi = bad;
    let mut point = work_at_chainage(job, lo, previous, strings, cutter, side)?;
    while hi - lo > EXACT {
        let mid = 0.5 * (lo + hi);
        match work_at_chainage(job, mid, previous, strings, cutter, side) {
            Ok(p) => {
                lo = mid;
                point = p;
            }
            Err(e) => {
                if let Error::Settings(message) = &e {
                    return Err(Error::Settings(message.clone()));
                }
                hi = mid;
            }
        }
    }
    // The place is the chainage itself when it is within a millimetre of
    // it: the line and the gap then meet exactly.
    if (lo - good).abs() <= EXACT {
        return Ok((
            good,
            work_at_chainage(job, good, previous, strings, cutter, side)?,
        ));
    }
    Ok((lo, point))
}

/// The first chainage at which the work works again, and the point there.
fn first_working(
    job: &Job<'_>,
    bad: f64,
    good: f64,
    previous: Option<&Section>,
    strings: &[&String3d],
    cutter: Option<&TriangleCut>,
    side: Side,
) -> Result<(f64, GradePoint), Error> {
    let mut lo = bad;
    let mut hi = good;
    let mut point = work_at_chainage(job, hi, previous, strings, cutter, side)?;
    while hi - lo > EXACT {
        let mid = 0.5 * (lo + hi);
        match work_at_chainage(job, mid, previous, strings, cutter, side) {
            Ok(p) => {
                hi = mid;
                point = p;
            }
            Err(e) => {
                if let Error::Settings(message) = &e {
                    return Err(Error::Settings(message.clone()));
                }
                lo = mid;
            }
        }
    }
    // The place is the chainage itself when it is within a millimetre of
    // it: the line and the gap then meet exactly.
    if (hi - good).abs() <= EXACT {
        return Ok((
            good,
            work_at_chainage(job, good, previous, strings, cutter, side)?,
        ));
    }
    Ok((hi, point))
}

/// The work at one chainage: the section there, and the new line.
fn work_at_chainage(
    job: &Job<'_>,
    chainage: f64,
    previous: Option<&Section>,
    strings: &[&String3d],
    cutter: Option<&TriangleCut>,
    side: Side,
) -> Result<GradePoint, Error> {
    let sec = section(
        job.alignment,
        strings.iter().copied(),
        chainage,
        previous,
    )?;
    work_at(job, &sec, side, cutter, strings)
}

/// The work at one section: the new line, or why there is none.
fn work_at(
    job: &Job<'_>,
    sec: &Section,
    side: Side,
    cutter: Option<&TriangleCut>,
    strings: &[&String3d],
) -> Result<GradePoint, Error> {
    let Some(start_section) = sec.find(&job.start.name) else {
        return Err(Error::Data(format!(
            "the start line {} is not one of the strings in use",
            job.start.name
        )));
    };
    let Some(crossing) = start_section.crossing else {
        return Err(Error::Data(
            start_section
                .missing
                .clone()
                .unwrap_or_else(|| "the start line is not at this chainage".to_string()),
        ));
    };
    let grade = grade_at(sec, &job.grade, &job.grade_settings, side)?;
    let way = direction_at(&job.direction, sec.direction, crossing.tangent, side)?;
    let at = At {
        chainage: sec.chainage,
        start: crossing,
        direction: way,
        offset: crossing.parameter,
        grade,
    };
    let result = target_at(&job.target, &at, sec, strings.iter().copied(), cutter)?;
    let right = right_of(sec.direction);
    let new_offset = crossing.parameter + result.distance * (way[0] * right[0] + way[1] * right[1]);
    // The new line must not go past the centre of the curve: it would
    // run backwards from there.
    if past_the_centre(
        job.alignment,
        sec.chainage,
        sec.point,
        sec.direction,
        crossing.point,
        [result.east, result.north],
    ) {
        return Err(Error::Data(
            "the new line goes past the centre of the curve".into(),
        ));
    }
    Ok(GradePoint {
        chainage: sec.chainage,
        side,
        start_east: crossing.point[0],
        start_north: crossing.point[1],
        start_offset: crossing.parameter,
        start_level: crossing.level,
        grade,
        east: result.east,
        north: result.north,
        new_offset,
        new_level: result.level,
        difference: result.difference,
        direction: way,
    })
}

/// Whether the new line has gone past the centre of the curve.
///
/// The sections of the road, taken square to the alignment, all cross at
/// the centre of the curve. When the centre lies between the start line
/// and the new line, the new line has crossed it: it runs backwards from
/// there, and the strip of it would be folded.
fn past_the_centre(
    alignment: &dyn Alignment,
    chainage: f64,
    point: [f64; 2],
    direction: [f64; 2],
    start: [f64; 2],
    new: [f64; 2],
) -> bool {
    let curvature = alignment.curvature(chainage);
    if !curvature.is_finite() || curvature == 0.0 {
        return false;
    }
    // The centre is a whole radius away, to the left when the road
    // turns left and to the right when it turns right.
    let radius = 1.0 / curvature.abs();
    let right = right_of(direction);
    let towards = if curvature > 0.0 {
        [-right[0], -right[1]]
    } else {
        right
    };
    let along = |p: [f64; 2]| (p[0] - point[0]) * towards[0] + (p[1] - point[1]) * towards[1];
    // The centre lies between the start line and the new line.
    (along(start) - radius) * (along(new) - radius) <= 0.0
}

/// The word for a side.
pub fn side_word(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
        Side::Both => "both",
    }
}
