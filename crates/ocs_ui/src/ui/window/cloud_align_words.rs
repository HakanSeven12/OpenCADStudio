//! What the Align Point Cloud window says of a fit, in the user's language.

use crate::modules::civil::cloud_align::run::{Fitted, Refusal, Stage};
use crate::modules::civil::cloud_align::settings::Setting;
use crate::modules::civil::cloud_align::{NoStart, ScaleWhy};
use ocs_cloud_align::fine_fit::{Note, OtherScale, Reason, WeakDirection, WorldAxis};

/// A length in metres, in millimetres to one place under a metre.
pub fn length(metres: f64) -> String {
    if metres.abs() < 1.0 {
        format!("{:.1} mm", metres * 1000.0)
    } else {
        format!("{metres:.3} m")
    }
}

/// An accuracy: never shown as nothing.
fn plus_minus(metres: f64) -> String {
    if metres < 0.0001 { "±0.1 mm".to_string() } else { format!("±{}", length(metres)) }
}

pub(crate) fn degrees(radians: f64, places: usize) -> String {
    format!("{:.places$}°", radians.to_degrees())
}

pub(crate) fn percent(share: f64, places: usize) -> String {
    format!("{:.places$} %", share * 100.0)
}

/// How well a place is known. A held level has no accuracy to show.
pub fn accuracy_text(fit: &Fitted) -> String {
    let [east, north, up] = fit.accuracy.shift.map(plus_minus);
    let turn = |radians: f64| format!("±{:.4}°", radians.to_degrees().max(0.0001));
    let [about_east, about_north, heading] = fit.accuracy.turn;
    let line = crate::tr!("cloud-align", "accuracy", east = east, north = north, height = up, heading = turn(heading));
    if about_east > 0.0 || about_north > 0.0 {
        format!("{line} {}", crate::tr!("cloud-align", "accuracy-level", east = turn(about_east), north = turn(about_north)))
    } else {
        line
    }
}

/// The misses and the overlap.
pub fn quality_text(fit: &Fitted) -> String {
    crate::tr!("cloud-align", "quality", miss = length(fit.rms), overlap = percent(fit.overlap, 0))
}

/// The line a loose direction lies along.
fn line_text(loose: &WeakDirection) -> String {
    match loose.along_axis() {
        Some(WorldAxis::East) => crate::tr!("cloud-align", "line-east"),
        Some(WorldAxis::North) => crate::tr!("cloud-align", "line-north"),
        Some(WorldAxis::Up) => crate::tr!("cloud-align", "line-up"),
        None => crate::tr!("cloud-align", "line-bearing", bearing = degrees(loose.bearing(), 0)),
    }
}

/// What nothing holds.
pub fn loose_text(loose: &WeakDirection) -> String {
    if loose.slide {
        crate::tr!("cloud-align", "loose-slide", line = line_text(loose), by = length(loose.accuracy))
    } else if loose.direction.z.abs() > 0.7 * loose.direction.norm() {
        crate::tr!("cloud-align", "loose-heading", by = degrees(loose.accuracy, 2))
    } else {
        crate::tr!("cloud-align", "loose-tip", line = line_text(loose), by = degrees(loose.accuracy, 2))
    }
}

fn scale_text(scale: &OtherScale) -> String {
    crate::tr!("cloud-align", "other-scale", fits = format!("{:.6}", scale.fits), used = format!("{:.6}", scale.used))
}

fn with_scale(text: String, scale: &Option<OtherScale>) -> String {
    match scale {
        Some(scale) => format!("{text} {}", scale_text(scale)),
        None => text,
    }
}

pub fn reason_text(reason: &Reason) -> String {
    match reason {
        Reason::NoPoints | Reason::EmptyIndex | Reason::NothingAfterThinning => crate::tr!("cloud-align", "no-points"),
        Reason::NothingPlaced => crate::tr!("cloud-align", "nothing-placed"),
        Reason::NoNormals => crate::tr!("cloud-align", "no-normals"),
        Reason::PlacedWithoutNormals(name) => crate::tr!("cloud-align", "placed-no-normals", name = name.clone()),
        Reason::NeverStarted => crate::tr!("cloud-align", "never-started"),
        Reason::NoPartner { within } => crate::tr!("cloud-align", "no-partner", within = length(*within)),
        Reason::HeldNowhere => crate::tr!("cloud-align", "held-nowhere"),
        Reason::NoStep => crate::tr!("cloud-align", "no-step"),
        Reason::StepTooBig { shift, turn } => {
            crate::tr!("cloud-align", "step-too-big", shift = length(*shift), turn = degrees(*turn, 1))
        }
        Reason::ScaleBelowZero => crate::tr!("cloud-align", "bad-scale"),
        Reason::Leans { lean, .. } => crate::tr!("cloud-align", "leans", lean = degrees(*lean, 3)),
        Reason::SpreadTooWide { spread, scale } => {
            with_scale(crate::tr!("cloud-align", "spread-too-wide", spread = length(*spread)), scale)
        }
        Reason::TooFewWithin { share, within, scale } => {
            with_scale(crate::tr!("cloud-align", "too-few-within", share = percent(*share, 0), within = length(*within)), scale)
        }
        Reason::InTheAir { share } => crate::tr!("cloud-align", "in-the-air", share = percent(*share, 1)),
    }
}

pub fn refusal_text(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Fit(reason) => reason_text(reason),
        Refusal::StillMoving { moved, turned } => {
            crate::tr!("cloud-align", "still-moving", moved = length(*moved), turned = degrees(*turned, 4))
        }
        Refusal::Unread(name) => crate::tr!("cloud-align", "unread", name = name.clone()),
        Refusal::Empty(name) => crate::tr!("cloud-align", "empty-cloud", name = name.clone()),
        Refusal::BadPoint(name) => crate::tr!("cloud-align", "bad-point", name = name.clone()),
    }
}

/// What to try after a refusal.
pub fn advice_text(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Unread(_) | Refusal::Empty(_) | Refusal::BadPoint(_) => crate::tr!("cloud-align", "try-file"),
        Refusal::StillMoving { .. } => crate::tr!("cloud-align", "try-rounds"),
        Refusal::Fit(Reason::Leans { .. }) => crate::tr!("cloud-align", "try-level"),
        Refusal::Fit(Reason::NoNormals | Reason::PlacedWithoutNormals(_) | Reason::NeverStarted) => {
            crate::tr!("cloud-align", "try-settings")
        }
        Refusal::Fit(Reason::SpreadTooWide { scale: Some(_), .. } | Reason::TooFewWithin { scale: Some(_), .. }) => {
            crate::tr!("cloud-align", "try-scale")
        }
        Refusal::Fit(_) => crate::tr!("cloud-align", "try-picks"),
    }
}

pub fn note_text(note: &Note) -> String {
    match note {
        Note::LeftAsStarted => crate::tr!("cloud-align", "note-left-as-started"),
        Note::SidesUnknown => crate::tr!("cloud-align", "note-sides"),
        Note::WithoutNormal(count) => crate::tr!("cloud-align", "note-no-normal", count = count.to_string()),
        Note::StoppedEarly { at, before, apart } => {
            crate::tr!("cloud-align", "note-stopped-early", at = length(*at), before = length(*before), apart = length(*apart))
        }
        Note::NotFlat(count) => crate::tr!("cloud-align", "note-not-flat", count = count.to_string()),
        Note::ScaleNotSeen { least } => crate::tr!("cloud-align", "note-scale-not-seen", least = format!("{least:.6}")),
        Note::ScaledTwice(scale) => format!("{} {}", crate::tr!("cloud-align", "note-scaled-twice"), scale_text(scale)),
        Note::AirUnknown => crate::tr!("cloud-align", "note-air-unknown"),
        Note::SomeInTheAir { share } => crate::tr!("cloud-align", "note-in-the-air", share = percent(*share, 1)),
        Note::OthersWorse(count) => crate::tr!("cloud-align", "note-others-worse", count = count.to_string()),
        Note::NotTheStart { apart, turned, against, for_it } => crate::tr!(
            "cloud-align",
            "note-not-the-start",
            apart = length(*apart),
            turned = degrees(*turned, 2),
            against = percent(*against, 2),
            forit = percent(*for_it, 2)
        ),
        Note::OtherMeasureFailed(reason) => format!("{} {}", crate::tr!("cloud-align", "note-other-measure"), reason_text(reason)),
    }
}

pub fn no_start_text(why: NoStart) -> String {
    match why {
        NoStart::TooFew => crate::tr!("cloud-align", "too-few-pairs"),
        NoStart::TooClose => crate::tr!("cloud-align", "pairs-too-close"),
        NoStart::Wrong => crate::tr!("cloud-align", "bad-scale"),
    }
}

pub fn scale_why_text(why: ScaleWhy) -> String {
    match why {
        ScaleWhy::ScaledBefore => crate::tr!("cloud-align", "why-scaled-before"),
        ScaleWhy::FixedAtTrueSize => crate::tr!("cloud-align", "why-true-size"),
        ScaleWhy::System => crate::tr!("cloud-align", "why-system"),
        ScaleWhy::NoSystem => crate::tr!("cloud-align", "why-no-system"),
    }
}

pub fn stage_text(stage: Stage) -> String {
    match stage {
        Stage::Reading => crate::tr!("cloud-align", "stage-reading"),
        Stage::Preparing => crate::tr!("cloud-align", "stage-preparing"),
        Stage::Fitting => crate::tr!("cloud-align", "stage-fitting"),
    }
}

pub fn setting_text(setting: Setting) -> String {
    use Setting as S;
    match setting {
        S::PickAccuracy => crate::tr!("cloud-align", "set-pick-accuracy"),
        S::Spacing => crate::tr!("cloud-align", "set-spacing"),
        S::NormalRadius => crate::tr!("cloud-align", "set-normal-radius"),
        S::NormalPoints => crate::tr!("cloud-align", "set-normal-points"),
        S::LeafSize => crate::tr!("cloud-align", "set-leaf-size"),
        S::SearchStart => crate::tr!("cloud-align", "set-search-start"),
        S::SearchStep => crate::tr!("cloud-align", "set-search-step"),
        S::SearchEnd => crate::tr!("cloud-align", "set-search-end"),
        S::ThinShare => crate::tr!("cloud-align", "set-thin-share"),
        S::Rounds => crate::tr!("cloud-align", "set-rounds"),
        S::NormalAngle => crate::tr!("cloud-align", "set-normal-angle"),
        S::WeightFactor => crate::tr!("cloud-align", "set-weight-factor"),
        S::SmallestSpread => crate::tr!("cloud-align", "set-smallest-spread"),
        S::LeastOverlap => crate::tr!("cloud-align", "set-least-overlap"),
        S::MostMiss => crate::tr!("cloud-align", "set-most-miss"),
        S::MostUnsettled => crate::tr!("cloud-align", "set-most-unsettled"),
        S::MostMove => crate::tr!("cloud-align", "set-most-move"),
        S::MostTurn => crate::tr!("cloud-align", "set-most-turn"),
        S::MostLean => crate::tr!("cloud-align", "set-most-lean"),
        S::ScaleSlope => crate::tr!("cloud-align", "set-scale-slope"),
        S::ClearFactor => crate::tr!("cloud-align", "set-clear-factor"),
        S::LeastHold => crate::tr!("cloud-align", "set-least-hold"),
        S::LooseSlide => crate::tr!("cloud-align", "set-loose-slide"),
        S::LooseTurn => crate::tr!("cloud-align", "set-loose-turn"),
        S::RestMove => crate::tr!("cloud-align", "set-rest-move"),
        S::RestTurn => crate::tr!("cloud-align", "set-rest-turn"),
        S::AirAngle => crate::tr!("cloud-align", "set-air-angle"),
        S::AirMargin => crate::tr!("cloud-align", "set-air-margin"),
        S::AirSpacing => crate::tr!("cloud-align", "set-air-spacing"),
        S::AirShare => crate::tr!("cloud-align", "set-air-share"),
        S::Reach => crate::tr!("cloud-align", "set-reach"),
        S::ReachStep => crate::tr!("cloud-align", "set-reach-step"),
        S::ReachSample => crate::tr!("cloud-align", "set-reach-sample"),
        S::ReachTries => crate::tr!("cloud-align", "set-reach-tries"),
        S::RivalShare => crate::tr!("cloud-align", "set-rival-share"),
        S::SamePlace => crate::tr!("cloud-align", "set-same-place"),
        S::SameTurn => crate::tr!("cloud-align", "set-same-turn"),
        S::ClearShare => crate::tr!("cloud-align", "set-clear-share"),
        S::ClearTimes => crate::tr!("cloud-align", "set-clear-times"),
        S::ThingGap => crate::tr!("cloud-align", "set-thing-gap"),
    }
}
