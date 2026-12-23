//! How far to go: a distance, a string, past a string, past a face, or the
//! ground.
//!
//! A 2D string and a 3D string are used the same way: only the position
//! counts, and the level always comes from the grade. For a 3D string the
//! difference is given as well: the level of the string less the level of
//! the grade.

use ocs_tin::{TriangleCut, Vector2};

use super::error::Error;
use super::geom::PlanLine;
use super::section::Section;
use super::string3d::{Crossing, String3d};

/// How far apart two lines may be and still be said to meet: a micron.
const MEET: f64 = 1e-6;

/// How far to go from the start line.
#[derive(Clone, Debug)]
pub enum Target {
    /// A typed distance from the start, measured level.
    Distance { distance: f64 },
    /// To a string: on the grade until it meets it.
    ToString { name: String },
    /// Past a string by a typed distance.
    PastString { name: String, past: f64 },
    /// Past a face made of two strings: the distance counts from where the
    /// grade meets the straight line through the two.
    PastFace {
        first: String,
        second: String,
        past: f64,
    },
    /// To the ground: on the grade until it meets it, within a typed
    /// distance.
    ToSurface { max_distance: f64 },
}

impl Target {
    /// The numbers of the target, checked before any work is done.
    pub fn check(&self) -> Result<(), Error> {
        let metres = |value: f64, what: &str| -> Result<(), Error> {
            if value.is_finite() && value >= 0.0 {
                Ok(())
            } else {
                Err(Error::Settings(format!(
                    "{what} must be a number of metres"
                )))
            }
        };
        match self {
            Target::Distance { distance } => metres(*distance, "the distance")?,
            Target::ToString { .. } => {}
            Target::PastString { past, .. } => {
                metres(*past, "the distance past the string")?
            }
            Target::PastFace { past, .. } => metres(*past, "the distance past the face")?,
            Target::ToSurface { max_distance } => {
                if !max_distance.is_finite() || *max_distance <= 0.0 {
                    return Err(Error::Settings(
                        "the furthest distance to the ground must be a positive number".into(),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Where the work is at one chainage: the start line, the way out, and the
/// grade to follow.
#[derive(Clone, Copy, Debug)]
pub struct At {
    /// The chainage.
    pub chainage: f64,
    /// Where the section line meets the start line.
    pub start: Crossing,
    /// The way out, a unit vector.
    pub direction: [f64; 2],
    /// The offset of the start line, square to the alignment.
    pub offset: f64,
    /// The grade, in percent.
    pub grade: f64,
}

/// What the target is at one chainage.
#[derive(Clone, Copy, Debug)]
pub struct TargetResult {
    /// How far along the way out the target is.
    pub distance: f64,
    /// The target in plan.
    pub east: f64,
    pub north: f64,
    /// The level of the grade at the target.
    pub level: f64,
    /// The level of the string where the grade met it, when there is one.
    pub string_level: Option<f64>,
    /// The level of the string less the level of the grade, when there is
    /// one.
    pub difference: Option<f64>,
}

/// Where the grade meets a string.
struct Meeting {
    /// How far along the way out the meeting is.
    distance: f64,
    /// The level of the string there.
    level: f64,
}

/// The target at one chainage.
pub fn target_at<'a, I>(
    target: &Target,
    at: &At,
    section: &Section,
    strings: I,
    surface: Option<&TriangleCut>,
) -> Result<TargetResult, Error>
where
    I: IntoIterator<Item = &'a String3d>,
{
    match target {
        Target::Distance { distance } => {
            if !distance.is_finite() || *distance < 0.0 {
                return Err(Error::Settings(
                    "the distance must be a number of metres".into(),
                ));
            }
            Ok(plain(at, *distance))
        }
        Target::ToString { name } => {
            let string = string_named(strings, name)?;
            let meeting = meet_ahead(string, at)?;
            let level = graded(at, meeting.distance);
            // A string without levels gives no difference: only its
            // position counts.
            let difference = string.levels.then_some(meeting.level - level);
            Ok(out(
                at,
                meeting.distance,
                level,
                string.levels.then_some(meeting.level),
                difference,
            ))
        }
        Target::PastString { name, past } => {
            if !past.is_finite() || *past < 0.0 {
                return Err(Error::Settings(
                    "the distance past the string must be a number of metres".into(),
                ));
            }
            let string = string_named(strings, name)?;
            let meeting = meet_ahead(string, at)?;
            let level = graded(at, meeting.distance);
            let distance = meeting.distance + past;
            let difference = string.levels.then_some(meeting.level - level);
            Ok(out(
                at,
                distance,
                graded(at, distance),
                string.levels.then_some(meeting.level),
                difference,
            ))
        }
        Target::PastFace {
            first,
            second,
            past,
        } => {
            if !past.is_finite() || *past < 0.0 {
                return Err(Error::Settings(
                    "the distance past the face must be a number of metres".into(),
                ));
            }
            let one = section.find(first).ok_or_else(|| {
                Error::Data(format!("there is no string called {first} to make the face"))
            })?;
            let two = section.find(second).ok_or_else(|| {
                Error::Data(format!("there is no string called {second} to make the face"))
            })?;
            let a = one.crossing.as_ref().ok_or_else(|| {
                Error::Data(format!(
                    "the string {first} is not at chainage {} to make the face",
                    section.chainage
                ))
            })?;
            let b = two.crossing.as_ref().ok_or_else(|| {
                Error::Data(format!(
                    "the string {second} is not at chainage {} to make the face",
                    section.chainage
                ))
            })?;
            // The face is the straight line through the two edges, in
            // the section: the face leans, so the two are joined in the
            // level as well as in the plan.
            let low = [a.point[0], a.point[1], a.level];
            let high = [b.point[0], b.point[1], b.level];
            let v = [
                high[0] - low[0],
                high[1] - low[1],
                high[2] - low[2],
            ];
            let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if !(length > 0.0 && length.is_finite()) {
                return Err(Error::Data(format!(
                    "the edges of the face meet at one point at chainage {}",
                    section.chainage
                )));
            }
            let v = [v[0] / length, v[1] / length, v[2] / length];
            // The way out of the grade, in three dimensions.
            let slope = (at.grade / 100.0).atan();
            let p = [at.start.point[0], at.start.point[1], at.start.level];
            let u = [
                at.direction[0] * slope.cos(),
                at.direction[1] * slope.cos(),
                slope.sin(),
            ];
            // Where the two lines meet.
            let w = [p[0] - low[0], p[1] - low[1], p[2] - low[2]];
            let (aa, bb, cc) = (dot(u, u), dot(u, v), dot(v, v));
            let (d, e) = (dot(u, w), dot(v, w));
            let denominator = aa * cc - bb * bb;
            if denominator.abs() <= 0.0 || !denominator.is_finite() {
                return Err(Error::Data(format!(
                    "the face is square to the way out at chainage {}, so the grade never meets it",
                    section.chainage
                )));
            }
            let t = (bb * e - cc * d) / denominator;
            let s = (aa * e - bb * d) / denominator;
            let apart = [
                p[0] + t * u[0] - (low[0] + s * v[0]),
                p[1] + t * u[1] - (low[1] + s * v[1]),
                p[2] + t * u[2] - (low[2] + s * v[2]),
            ];
            if (apart[0].powi(2) + apart[1].powi(2) + apart[2].powi(2)).sqrt() > MEET {
                return Err(Error::Data(format!(
                    "the grade does not meet the face at chainage {}",
                    section.chainage
                )));
            }
            if t < 0.0 {
                return Err(Error::Data(format!(
                    "the face is behind the start of the grade at chainage {}",
                    section.chainage
                )));
            }
            // The distance is measured level: the way out is not
            // quite horizontal, so the ground distance is the slant
            // distance by the cosine of the slope.
            let distance = t * slope.cos() + past;
            Ok(out(at, distance, graded(at, distance), None, None))
        }
        Target::ToSurface { max_distance } => {
            if !max_distance.is_finite() || *max_distance <= 0.0 {
                return Err(Error::Settings(
                    "the furthest distance to the ground must be a positive number".into(),
                ));
            }
            let Some(surface) = surface else {
                return Err(Error::Data(
                    "the target is the ground, but there is no ground to find".into(),
                ));
            };
            let from = Vector2::new(at.start.point[0], at.start.point[1]);
            let to = Vector2::new(
                from.x + at.direction[0] * max_distance,
                from.y + at.direction[1] * max_distance,
            );
            let runs = surface
                .cut(&[from, to])
                .map_err(|e| Error::Data(e.0))?;
            let Some(distance) = meet_ground(at, &runs) else {
                return Err(Error::Data(format!(
                    "the grade does not meet the ground within {max_distance} m at chainage {}",
                    at.chainage
                )));
            };
            Ok(out(at, distance, graded(at, distance), None, None))
        }
    }
}

/// The string of that name.
fn string_named<'a, I>(strings: I, name: &str) -> Result<&'a String3d, Error>
where
    I: IntoIterator<Item = &'a String3d>,
{
    strings
        .into_iter()
        .find(|s| s.name == name)
        .ok_or_else(|| Error::Data(format!("there is no string called {name}")))
}

/// Where the grade meets the string, ahead of the start: the nearest such
/// meeting.
fn meet_ahead(string: &String3d, at: &At) -> Result<Meeting, Error> {
    let line = PlanLine::new(at.start.point, at.direction)
        .ok_or_else(|| Error::Data("there is no way out here".into()))?;
    let crossings = string.crossings(&line);
    let ahead: Vec<&Crossing> = crossings
        .iter()
        .filter(|c| c.parameter >= 0.0)
        .collect();
    if ahead.is_empty() {
        return Err(Error::Data(if crossings.is_empty() {
            format!("the string {} does not reach the grade", string.name)
        } else {
            format!(
                "the string {} is behind the start of the grade, on the wrong side",
                string.name
            )
        }));
    }
    let nearest = ahead
        .iter()
        .min_by(|a, b| {
            a.parameter
                .partial_cmp(&b.parameter)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("the list is not empty");
    Ok(Meeting {
        distance: nearest.parameter,
        level: nearest.level,
    })
}

/// The dot product of two three-dimensional vectors.
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where the grade meets the ground, along the section of the surface: the
/// first place they are equal.
fn meet_ground(at: &At, runs: &[Vec<ocs_tin::SectionPoint>]) -> Option<f64> {
    for run in runs {
        for (i, p) in run.iter().enumerate() {
            let f = graded(at, p.chainage) - p.position.z;
            if f == 0.0 {
                return Some(p.chainage);
            }
            let Some(q) = run.get(i + 1) else { continue };
            let g = graded(at, q.chainage) - q.position.z;
            if g == 0.0 {
                return Some(q.chainage);
            }
            if (f > 0.0) != (g > 0.0) {
                let t = f / (f - g);
                return Some(p.chainage + t * (q.chainage - p.chainage));
            }
        }
    }
    None
}

/// The level of the grade a distance along the way out.
fn graded(at: &At, distance: f64) -> f64 {
    at.start.level + at.grade / 100.0 * distance
}

/// The target a distance along the way out.
fn plain(at: &At, distance: f64) -> TargetResult {
    out(at, distance, graded(at, distance), None, None)
}

/// The target a distance along the way out, with the string it met.
fn out(
    at: &At,
    distance: f64,
    level: f64,
    string_level: Option<f64>,
    difference: Option<f64>,
) -> TargetResult {
    TargetResult {
        distance,
        east: at.start.point[0] + at.direction[0] * distance,
        north: at.start.point[1] + at.direction[1] * distance,
        level,
        string_level,
        difference,
    }
}
