//! What the fit has to say, as kinds with their numbers: the caller puts
//! them into the language of the user. `Display` gives them in English.

use std::fmt;

/// Another scale that would fit the misses better than the one in use. The
/// misses then grow with the distance from the scanner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OtherScale {
    pub fits: f64,
    pub used: f64,
}

/// Why the fit did not find the answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    /// The scan to place has no points.
    NoPoints,
    /// There is no placed scan to fit against.
    NothingPlaced,
    /// The index of the scan to place holds no points.
    EmptyIndex,
    /// The scan to place has no normals.
    NoNormals,
    /// The placed scan of this name has no normals.
    PlacedWithoutNormals(String),
    /// Thinning left nothing of the scan to place.
    NothingAfterThinning,
    /// The search distances leave no step to do.
    NeverStarted,
    /// No point found a partner within this distance, in metres.
    NoPartner { within: f64 },
    /// The overlap holds the scan in no direction.
    HeldNowhere,
    /// The equations of a step could not be solved.
    NoStep,
    /// One step wanted to go further than is allowed, in metres and radians.
    StepTooBig { shift: f64, turn: f64 },
    /// A solved scale came out at zero or below.
    ScaleBelowZero,
    /// The level is held, and the misses ask for this lean, in radians. The
    /// spread of the misses is in metres.
    Leans { spread: f64, lean: f64 },
    /// The misses spread too wide, in metres.
    SpreadTooWide { spread: f64, scale: Option<OtherScale> },
    /// Too small a share of the points lies within this distance of a placed
    /// surface, in metres.
    TooFewWithin { share: f64, within: f64, scale: Option<OtherScale> },
    /// This share of what one scanner measured stands in air the other one
    /// looked through.
    InTheAir { share: f64 },
}

/// The words for misses that grow with the distance.
fn growth(scale: &Option<OtherScale>) -> String {
    scale.map_or_else(String::new, |s| {
        format!(
            "; the misses grow with the distance from the scanner, and a scale of {:.7} would fit them better than the scale of {} in use",
            s.fits, s.used
        )
    })
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::NoPoints => write!(f, "the scan to place has no points"),
            Reason::NothingPlaced => write!(f, "there is no placed scan to fit against"),
            Reason::EmptyIndex => write!(f, "the scan to place has no points in its index"),
            Reason::NoNormals => write!(f, "the scan to place has no normals, so the miss cannot be measured"),
            Reason::PlacedWithoutNormals(name) => {
                write!(f, "the placed scan '{name}' has no normals, so the miss cannot be measured")
            }
            Reason::NothingAfterThinning => write!(f, "the scan to place has no points left after thinning"),
            Reason::NeverStarted => write!(f, "the search never started"),
            Reason::NoPartner { within } => {
                write!(f, "none of the points of the scan found a partner within {within} m")
            }
            Reason::HeldNowhere => write!(f, "the overlap does not hold the scan in any direction"),
            Reason::NoStep => write!(f, "the fit could not work out how to move"),
            Reason::StepTooBig { shift, turn } => write!(
                f,
                "the fit tried to move {shift:.3} m and {turn:.4} rad in one step, so the start is wrong"
            ),
            Reason::ScaleBelowZero => write!(f, "the solved scale came out at zero or below, so the start is wrong"),
            Reason::Leans { spread, lean } => write!(
                f,
                "the misses spread over {spread:.3} m because the scan leans against the placed scans by about {:.3} degrees, and the level is held: one of them is not level",
                lean.to_degrees()
            ),
            Reason::SpreadTooWide { spread, scale } => {
                write!(f, "the misses spread over {spread:.3} m, which is too much for a fit{}", growth(scale))
            }
            Reason::TooFewWithin { share, within, scale } => write!(
                f,
                "only {:.0}% of the points are within {within} m, which is not enough{}",
                share * 100.0,
                growth(scale)
            ),
            Reason::InTheAir { share } => write!(
                f,
                "{:.1}% of what one scanner measured stands in air the other scanner looked through, so the scan is in the wrong place or many things have moved",
                share * 100.0
            ),
        }
    }
}

/// A thing the surveyor should know about a fit that has its numbers.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// The scan stays where the start put it in the directions the overlap
    /// does not hold.
    LeftAsStarted,
    /// It is not known where a scanner stood, so not which side of its
    /// surfaces was seen.
    SidesUnknown,
    /// So many points have no normal and are left out.
    WithoutNormal(usize),
    /// The search stopped at a longer distance than it was told to, because
    /// the points are too far apart. All in metres.
    StoppedEarly { at: f64, before: f64, apart: f64 },
    /// So many points are left out because their surroundings are not flat.
    NotFlat(usize),
    /// A wrong scale would have to be out by this much to be seen.
    ScaleNotSeen { least: f64 },
    /// The scan may have been scaled twice.
    ScaledTwice(OtherScale),
    /// It is not known where a scanner stood, so the air could not be checked.
    AirUnknown,
    /// This share of what one scanner measured stands in air the other one
    /// looked through.
    SomeInTheAir { share: f64 },
    /// So many other places were fitted, and all are clearly worse.
    OthersWorse(usize),
    /// This is not the place the start led to. That one lies so far away, in
    /// metres and radians, with the shares that speak against it and for it.
    NotTheStart { apart: f64, turned: f64, against: f64, for_it: f64 },
    /// The other way of measuring did not find the answer.
    OtherMeasureFailed(Reason),
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Note::LeftAsStarted => write!(
                f,
                "the overlap does not hold the scan in every direction: where it does not, the scan is left where the start put it"
            ),
            Note::SidesUnknown => write!(
                f,
                "the normals of one of the scans are only lines: the side of the surfaces is not known, and nothing in this answer depends on it"
            ),
            Note::WithoutNormal(count) => write!(
                f,
                "{count} of the points of the scan have no normal and cannot be measured to; the fit is made with the rest"
            ),
            Note::StoppedEarly { at, before, apart } => write!(
                f,
                "the search stopped at {at:.3} m and did not go on to {before:.3} m: the points of the two scans are typically {apart:.3} m apart, so too few would find each other"
            ),
            Note::NotFlat(count) => write!(
                f,
                "{count} of the points of the scan are left out because the place they stand in is not flat enough for the normal to be trusted"
            ),
            Note::ScaleNotSeen { least } => write!(
                f,
                "the overlap is too small or too one-sided to show a wrong scale: it would have to be out by {least:.6} to be seen here"
            ),
            Note::ScaledTwice(s) => write!(
                f,
                "the misses grow with the distance from the scanner: this scan may have been scaled twice; the scale is held at {}, but a scale of {:.7} would fit the misses better; it has not been applied",
                s.used, s.fits
            ),
            Note::AirUnknown => write!(
                f,
                "the place of a scanner is not known, so it cannot be checked whether the scans stand in air the other scanner looked through"
            ),
            Note::SomeInTheAir { share } => write!(
                f,
                "{:.1}% of what one scanner measured stands in air the other scanner looked through: something moved between the scans, or the scan is in the wrong place",
                share * 100.0
            ),
            Note::OthersWorse(count) => {
                write!(f, "{count} other places were fitted too, and all of them are clearly worse")
            }
            Note::NotTheStart { apart, turned, against, for_it } => write!(
                f,
                "this is not the one the start led to: that place is {apart:.3} m away and turned {:.2} degrees, and {:.2}% of what one scanner measured stands there in air the other looked through and not here, without the biggest things, which can have moved; the other way round it is {:.2}%",
                turned.to_degrees(),
                against * 100.0,
                for_it * 100.0
            ),
            Note::OtherMeasureFailed(reason) => reason.fmt(f),
        }
    }
}
