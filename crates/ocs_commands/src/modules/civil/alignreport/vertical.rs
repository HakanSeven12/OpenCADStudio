//! The vertical geometry of a profile.
//!
//! A profile is a line of points of inflection with a curve at each inner
//! one. The curve may be a parabola, a parabola with different lengths either
//! side of the point, or a circle in the vertical plane. This module works
//! out the grades, the curves, the high and low points, and the level at any
//! chainage.

use ocs_survey::alignment_in::{Crest, Profile as ProfileIn};
use std::fmt;

/// The kind of vertical curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    /// A parabola with the same length either side of the point of inflection.
    Parabolic,
    /// A parabola with different lengths either side of the point of inflection.
    Asymmetric,
    /// A circle in the vertical plane.
    Circular,
}

/// A point of inflection of a profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pvi {
    /// The chainage of the point of inflection.
    pub chainage: f64,
    /// The level of the point of inflection.
    pub level: f64,
}

/// A straight of a profile between two points of inflection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    /// The chainage where the grade starts.
    pub start_chainage: f64,
    /// The chainage where the grade ends.
    pub end_chainage: f64,
    /// The level where the grade starts.
    pub level_start: f64,
    /// The level where the grade ends.
    pub level_end: f64,
    /// The grade in percent, positive when the profile rises.
    pub percent: f64,
}

/// The high or low point of a vertical curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extreme {
    /// The chainage of the point.
    pub chainage: f64,
    /// The level of the point.
    pub level: f64,
    /// True when the point is the high point of a crest.
    pub high: bool,
}

/// A vertical curve at a point of inflection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VerticalCurve {
    /// The kind of curve.
    pub kind: CurveKind,
    /// The chainage of the point of inflection.
    pub pvi_chainage: f64,
    /// The level of the point of inflection.
    pub pvi_level: f64,
    /// The chainage where the curve starts.
    pub start_chainage: f64,
    /// The chainage where the curve ends.
    pub end_chainage: f64,
    /// The level where the curve starts.
    pub level_start: f64,
    /// The level where the curve ends.
    pub level_end: f64,
    /// The length of the curve along the chainage.
    pub length: f64,
    /// The length of the curve itself, for a circular curve.
    pub arc_length: f64,
    /// The radius of the curve, for a circular curve.
    pub radius: Option<f64>,
    /// The length of the curve before the point of inflection.
    pub before: f64,
    /// The length of the curve after the point of inflection.
    pub after: f64,
    /// The K value of the whole curve, in metres per percent of grade change.
    pub k_value: Option<f64>,
    /// The K value of the part before the point of inflection.
    pub k_before: Option<f64>,
    /// The K value of the part after the point of inflection.
    pub k_after: Option<f64>,
    /// The grade into the curve, in percent.
    pub grade_in: f64,
    /// The grade out of the curve, in percent.
    pub grade_out: f64,
    /// The grade at the point of inflection, in percent.
    pub mid_grade: f64,
    /// The high or low point of the curve, if it has one.
    pub extreme: Option<Extreme>,
}

/// The vertical geometry of a profile.
#[derive(Clone, Debug, PartialEq)]
pub struct VerticalProfile {
    /// The name of the profile.
    pub name: String,
    /// The points of inflection, in order.
    pub pvis: Vec<Pvi>,
    /// The grades between the points of inflection.
    pub grades: Vec<Grade>,
    /// The vertical curves, in order.
    pub curves: Vec<VerticalCurve>,
    /// The chainage where the profile starts.
    pub start_chainage: f64,
    /// The chainage where the profile ends.
    pub end_chainage: f64,
}

/// What can go wrong with a profile.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// A profile needs at least two points of inflection.
    TooFewPoints,
    /// The number of curves does not match the number of inner points.
    CurveCount {
        /// The curves given.
        curves: usize,
        /// The points of inflection given.
        points: usize,
    },
    /// The points of inflection do not run in order.
    OutOfOrder,
    /// A length is not a positive number.
    BadLength(f64),
    /// There is no change of grade at the point of inflection.
    NoDeflection,
    /// The chainage is not on the profile.
    OffProfile {
        /// The chainage asked for.
        chainage: f64,
        /// The chainage where the profile starts.
        start: f64,
        /// The chainage where the profile ends.
        end: f64,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::TooFewPoints => {
                write!(f, "a profile needs at least two points of inflection")
            }
            Error::CurveCount { curves, points } => write!(
                f,
                "{curves} curves for {points} points of inflection: one curve for each inner point"
            ),
            Error::OutOfOrder => write!(f, "the points of inflection do not run in order"),
            Error::BadLength(length) => write!(f, "the length {length} is not a positive number"),
            Error::NoDeflection => {
                write!(f, "there is no change of grade at the point of inflection")
            }
            Error::OffProfile { chainage, start, end } => {
                write!(f, "chainage {chainage} is not on the profile from {start} to {end}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Works out the vertical geometry of a profile.
pub fn build(profile: &ProfileIn) -> Result<VerticalProfile, Error> {
    let points: Vec<Pvi> = profile
        .pvis
        .iter()
        .map(|pvi| Pvi {
            chainage: pvi[0],
            level: pvi[1],
        })
        .collect();
    if points.len() < 2 {
        return Err(Error::TooFewPoints);
    }
    if profile.curves.len() + 2 != points.len() {
        return Err(Error::CurveCount {
            curves: profile.curves.len(),
            points: points.len(),
        });
    }
    for pair in points.windows(2) {
        if pair[1].chainage <= pair[0].chainage {
            return Err(Error::OutOfOrder);
        }
    }
    let mut grades: Vec<Grade> = Vec::new();
    for pair in points.windows(2) {
        let run = pair[1].chainage - pair[0].chainage;
        let rise = pair[1].level - pair[0].level;
        grades.push(Grade {
            start_chainage: pair[0].chainage,
            end_chainage: pair[1].chainage,
            level_start: pair[0].level,
            level_end: pair[1].level,
            percent: rise / run * 100.0,
        });
    }
    let mut curves: Vec<VerticalCurve> = Vec::new();
    for (index, crest) in profile.curves.iter().enumerate() {
        if let Crest::None = crest {
            continue;
        }
        let pvi = points[index + 1];
        curves.push(build_curve(
            *crest,
            pvi,
            grades[index].percent,
            grades[index + 1].percent,
        )?);
    }
    Ok(VerticalProfile {
        name: profile.name.clone(),
        start_chainage: points[0].chainage,
        end_chainage: points[points.len() - 1].chainage,
        pvis: points,
        grades,
        curves,
    })
}

/// Works out one vertical curve.
fn build_curve(
    crest: Crest,
    pvi: Pvi,
    grade_in: f64,
    grade_out: f64,
) -> Result<VerticalCurve, Error> {
    match crest {
        Crest::None => Err(Error::NoDeflection),
        Crest::Length(length) => {
            if !length.is_finite() || length <= 0.0 {
                return Err(Error::BadLength(length));
            }
            parabolic(pvi, grade_in, grade_out, length / 2.0, length / 2.0, CurveKind::Parabolic)
        }
        Crest::Asymmetric { before, after } => {
            if !before.is_finite() || before <= 0.0 || !after.is_finite() || after <= 0.0 {
                return Err(Error::BadLength(before));
            }
            parabolic(pvi, grade_in, grade_out, before, after, CurveKind::Asymmetric)
        }
        Crest::Circular(radius) => {
            if !radius.is_finite() || radius <= 0.0 {
                return Err(Error::BadLength(radius));
            }
            // The number is the radius, as the design file and the drawing
            // give it; the curve is as long along the chainage as the
            // circle takes to turn from one grade to the other.
            let sine = |grade: f64| (grade / 100.0) / (1.0 + (grade / 100.0).powi(2)).sqrt();
            let length = radius * (sine(grade_out) - sine(grade_in)).abs();
            if length <= 0.0 {
                return Err(Error::NoDeflection);
            }
            circular(pvi, grade_in, grade_out, length)
        }
    }
}

/// A parabolic vertical curve, made of two parabolas that meet at the point
/// of inflection. The grade there is the one that keeps the level the same
/// on both sides.
fn parabolic(
    pvi: Pvi,
    grade_in: f64,
    grade_out: f64,
    before: f64,
    after: f64,
    kind: CurveKind,
) -> Result<VerticalCurve, Error> {
    let length = before + after;
    let mid_grade = (grade_in * before + grade_out * after) / length;
    let start_chainage = pvi.chainage - before;
    let end_chainage = pvi.chainage + after;
    let level_start = pvi.level - grade_in / 100.0 * before;
    let level_end = pvi.level + grade_out / 100.0 * after;
    let level_at_pvi = level_start
        + grade_in / 100.0 * before
        + (mid_grade - grade_in) / 100.0 / (2.0 * before) * before * before;
    let mut extreme: Option<Extreme> = None;
    if (mid_grade - grade_in).abs() > 1e-12 {
        let x = -grade_in * before / (mid_grade - grade_in);
        if (0.0..=before).contains(&x) {
            let level = level_start
                + grade_in / 100.0 * x
                + (mid_grade - grade_in) / 100.0 / (2.0 * before) * x * x;
            extreme = Some(Extreme {
                chainage: start_chainage + x,
                level,
                high: grade_in > 0.0,
            });
        }
    }
    if extreme.is_none() && (grade_out - mid_grade).abs() > 1e-12 {
        let x = -mid_grade * after / (grade_out - mid_grade);
        if (0.0..=after).contains(&x) {
            let level = level_at_pvi
                + mid_grade / 100.0 * x
                + (grade_out - mid_grade) / 100.0 / (2.0 * after) * x * x;
            extreme = Some(Extreme {
                chainage: pvi.chainage + x,
                level,
                high: mid_grade > 0.0,
            });
        }
    }
    let k_value = if (grade_out - grade_in).abs() > 1e-12 {
        Some(length / (grade_out - grade_in).abs())
    } else {
        None
    };
    let k_before = if (mid_grade - grade_in).abs() > 1e-12 {
        Some(before / (mid_grade - grade_in).abs())
    } else {
        None
    };
    let k_after = if (grade_out - mid_grade).abs() > 1e-12 {
        Some(after / (grade_out - mid_grade).abs())
    } else {
        None
    };
    Ok(VerticalCurve {
        kind,
        pvi_chainage: pvi.chainage,
        pvi_level: pvi.level,
        start_chainage,
        end_chainage,
        level_start,
        level_end,
        length,
        arc_length: 0.0,
        radius: None,
        before,
        after,
        k_value,
        k_before,
        k_after,
        grade_in,
        grade_out,
        mid_grade,
        extreme,
    })
}

/// A circular vertical curve. The length given is the length along the
/// chainage, the same as for a parabola. The curve is placed so that the two
/// tangents meet exactly at the point of inflection.
fn circular(
    pvi: Pvi,
    grade_in: f64,
    grade_out: f64,
    length: f64,
) -> Result<VerticalCurve, Error> {
    let theta_in = (grade_in / 100.0).atan();
    let theta_out = (grade_out / 100.0).atan();
    if (theta_out - theta_in).abs() < 1e-12 {
        return Err(Error::NoDeflection);
    }
    let sign = if theta_out > theta_in { 1.0 } else { -1.0 };
    let radius = length / (sign * (theta_out.sin() - theta_in.sin())).abs();
    // The two tangents must meet at the point of inflection, and the curve
    // must be the length given along the chainage. Those two together fix
    // where the curve starts and stops.
    let before = (sign * radius * (theta_in.cos() - theta_out.cos()) - theta_out.tan() * length)
        / (theta_in.tan() - theta_out.tan());
    let after = length - before;
    if !before.is_finite() || before <= 0.0 || !after.is_finite() || after <= 0.0 {
        return Err(Error::BadLength(before));
    }
    let start_chainage = pvi.chainage - before;
    let end_chainage = pvi.chainage + after;
    let level_start = pvi.level - theta_in.tan() * before;
    let level_end = pvi.level + theta_out.tan() * after;
    let arc_length = radius * (theta_out - theta_in).abs();
    let mut extreme: Option<Extreme> = None;
    // The high or low point is where the slope is nothing, which is where the
    // angle of the slope is zero.
    let turn = -theta_in * radius / sign;
    if (0.0..=arc_length).contains(&turn) {
        let chainage = start_chainage - sign * radius * theta_in.sin();
        let level = level_start + sign * radius * (theta_in.cos() - 1.0);
        extreme = Some(Extreme {
            chainage,
            level,
            high: grade_in > 0.0,
        });
    }
    Ok(VerticalCurve {
        kind: CurveKind::Circular,
        pvi_chainage: pvi.chainage,
        pvi_level: pvi.level,
        start_chainage,
        end_chainage,
        level_start,
        level_end,
        length,
        arc_length,
        radius: Some(radius),
        before,
        after,
        k_value: Some(length / (grade_out - grade_in).abs()),
        k_before: None,
        k_after: None,
        grade_in,
        grade_out,
        mid_grade: (grade_in + grade_out) / 2.0,
        extreme,
    })
}

impl VerticalProfile {
    /// The level of the profile at a chainage.
    pub fn level_at(&self, chainage: f64) -> Result<f64, Error> {
        for curve in &self.curves {
            if chainage >= curve.start_chainage && chainage <= curve.end_chainage {
                return Ok(curve_level(curve, chainage));
            }
        }
        for grade in &self.grades {
            if chainage >= grade.start_chainage && chainage <= grade.end_chainage {
                return Ok(grade.level_start
                    + grade.percent / 100.0 * (chainage - grade.start_chainage));
            }
        }
        Err(Error::OffProfile {
            chainage,
            start: self.start_chainage,
            end: self.end_chainage,
        })
    }

    /// The points a surveyor needs from the profile: the ends of each curve
    /// and the high or low point where there is one.
    pub fn key_points(&self) -> Vec<ProfileKeyPoint> {
        let mut points: Vec<ProfileKeyPoint> = Vec::new();
        for curve in &self.curves {
            points.push(ProfileKeyPoint {
                name: "PVC".to_string(),
                description: "vertical curve, start of the curve".to_string(),
                chainage: curve.start_chainage,
                level: curve.level_start,
            });
            points.push(ProfileKeyPoint {
                name: "PVT".to_string(),
                description: "vertical curve, end of the curve".to_string(),
                chainage: curve.end_chainage,
                level: curve.level_end,
            });
            if let Some(extreme) = curve.extreme {
                points.push(ProfileKeyPoint {
                    name: if extreme.high { "HIGH" } else { "LOW" }.to_string(),
                    description: if extreme.high {
                        "high point of the vertical curve".to_string()
                    } else {
                        "low point of the vertical curve".to_string()
                    },
                    chainage: extreme.chainage,
                    level: extreme.level,
                });
            }
        }
        points
    }
}

/// A point on a profile that a surveyor needs.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileKeyPoint {
    /// The name of the point.
    pub name: String,
    /// What the point is, in words.
    pub description: String,
    /// The chainage of the point.
    pub chainage: f64,
    /// The level of the point.
    pub level: f64,
}

/// The level of a point on a vertical curve.
fn curve_level(curve: &VerticalCurve, chainage: f64) -> f64 {
    match curve.kind {
        CurveKind::Circular => {
            let theta_in = (curve.grade_in / 100.0).atan();
            let theta_out = (curve.grade_out / 100.0).atan();
            let sign = if theta_out > theta_in { 1.0 } else { -1.0 };
            let radius = curve.radius.unwrap_or(1.0);
            let run = chainage - curve.start_chainage;
            let sine = (theta_in.sin() + sign * run / radius).clamp(-1.0, 1.0);
            let theta = sine.asin();
            curve.level_start + sign * radius * (theta_in.cos() - theta.cos())
        }
        _ => {
            let x = chainage - curve.start_chainage;
            if x <= curve.before {
                curve.level_start
                    + curve.grade_in / 100.0 * x
                    + (curve.mid_grade - curve.grade_in) / 100.0 / (2.0 * curve.before) * x * x
            } else {
                let level_at_pvi = curve.level_start
                    + curve.grade_in / 100.0 * curve.before
                    + (curve.mid_grade - curve.grade_in) / 100.0 / (2.0 * curve.before)
                        * curve.before
                        * curve.before;
                let y = x - curve.before;
                level_at_pvi
                    + curve.mid_grade / 100.0 * y
                    + (curve.grade_out - curve.mid_grade) / 100.0 / (2.0 * curve.after) * y * y
            }
        }
    }
}
