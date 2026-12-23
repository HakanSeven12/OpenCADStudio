//! The grade the new line follows.
//!
//! A grade is the change of level per metre going away from the alignment,
//! in percent; down is negative on both sides. It is either typed, or
//! worked out at every chainage from two strings further in.

use super::error::Error;
use super::section::Section;
use super::Side;

/// Where the grade comes from.
#[derive(Clone, Debug)]
pub enum Grade {
    /// A typed percent: the change of level per metre going away from the
    /// alignment. Down is negative.
    Percent(f64),
    /// From one string to another, worked out at every chainage.
    Between { a: String, b: String },
}

/// The settings of the grade.
#[derive(Clone, Copy, Debug)]
pub struct GradeSettings {
    /// The smallest difference between the two offsets that still gives a
    /// grade.
    pub min_offset_gap: f64,
}

/// The grade at one chainage, in percent: the change of level per metre
/// going away from the alignment on the side worked.
///
/// A typed percent is the same on both sides: it is the change of level
/// per metre going away from the alignment, and down is negative on both
/// sides.
///
/// The grade between two strings is the slope of the straight line through
/// them in the section, the offsets being signed: left negative, right
/// positive. That slope is the change of level per metre travelled to the
/// right, so going away from the alignment to the left is the other way
/// round. The two strings may be on either side of the alignment: the
/// crossfall of the whole road is one line through them. Which of the two
/// is named first makes no difference.
pub fn grade_at(
    section: &Section,
    grade: &Grade,
    settings: &GradeSettings,
    side: Side,
) -> Result<f64, Error> {
    if !(settings.min_offset_gap >= 0.0 && settings.min_offset_gap.is_finite()) {
        return Err(Error::Settings(
            "the smallest offset gap must be a number of metres".into(),
        ));
    }
    match grade {
        Grade::Percent(percent) => {
            if !percent.is_finite() {
                return Err(Error::Settings("the grade must be a number".into()));
            }
            Ok(*percent)
        }
        Grade::Between { a, b } => {
            let one = section.find(a).ok_or_else(|| {
                Error::Data(format!("there is no string called {a} to take the grade from"))
            })?;
            let two = section.find(b).ok_or_else(|| {
                Error::Data(format!("there is no string called {b} to take the grade from"))
            })?;
            if !one.levels || !two.levels {
                return Err(Error::Data(format!(
                    "the strings {a} and {b} do not both have levels, so there is no grade between them",
                    a = a,
                    b = b
                )));
            }
            let first = one.crossing.as_ref().ok_or_else(|| {
                Error::Data(format!(
                    "the string {a} is not at chainage {} to take the grade from",
                    section.chainage
                ))
            })?;
            let second = two.crossing.as_ref().ok_or_else(|| {
                Error::Data(format!(
                    "the string {b} is not at chainage {} to take the grade from",
                    section.chainage
                ))
            })?;
            // The offsets are signed: left negative, right positive. A
            // string on the alignment is at nothing, whichever side of it
            // the rounding of the machine leaves it.
            let (oa, za) = (first.parameter, first.level);
            let (ob, zb) = (second.parameter, second.level);
            let apart = ob - oa;
            if apart.abs() < settings.min_offset_gap {
                return Err(Error::Data(format!(
                    "the strings {a} and {b} are at the same offset at chainage {}, so there is no grade between them",
                    section.chainage
                )));
            }
            // The slope of the straight line through the two in the
            // section: the change of level per metre travelled to the
            // right.
            let slope = (zb - za) / apart;
            Ok(match side {
                Side::Right => slope * 100.0,
                Side::Left => -slope * 100.0,
                Side::Both => {
                    return Err(Error::Settings(
                        "the grade is asked for one side at a time".into(),
                    ))
                }
            })
        }
    }
}
