//! The chainages to work at.
//!
//! The round chainages (every whole multiple of the spacing inside the
//! range), the ends of the range, and the chainage of every vertex of the
//! strings in use. None of them closer together than the smallest gap; a
//! vertex of the start line wins over a round value.
//!
//! The first and the last chainage of the start line are worked at always,
//! even when the start line is shorter than the smallest gap: the work is
//! measured along the start line and has to start and end with it.

use super::alignment::Alignment;

use super::error::Error;
use super::string3d::String3d;

/// How far a round chainage has to be from a whole number of steps to
/// count as one: a billionth of a step. It puts back what the rounding of
/// the machine takes off, and is small enough not to reach the next step.
const STEP_SLACK: f64 = 1e-9;

/// The biggest count of steps the machine can hold, so that the arithmetic
/// on it cannot overflow.
const MAX_INDEX: f64 = 9.0e15;

/// Two chainages closer together than this are one chainage: the machine
/// cannot tell them apart at the size of the drawing.
const SAME: f64 = 1e-9;

/// How much a station is worth when two of them are too close together:
/// the first and the last chainage of the start line beat everything, for
/// the work is measured along the start line and must start and end with
/// it. Then a vertex of the start line beats the end of the range, which
/// beats a vertex of another string, which beats a round value.
const PRIORITY_END: u8 = 2;
const PRIORITY_VERTEX: u8 = 1;
const PRIORITY_START: u8 = 3;
const PRIORITY_START_END: u8 = 4;
const PRIORITY_ROUND: u8 = 0;

/// The chainages to work at.
#[derive(Clone, Debug)]
pub struct StationSettings {
    /// The first chainage to work at.
    pub from: f64,
    /// The last chainage to work at.
    pub to: f64,
    /// The spacing of the round chainages: every whole multiple of it
    /// inside the range. None for the ends and the vertices only.
    pub spacing: Option<f64>,
    /// No two stations closer together than this.
    pub smallest_gap: f64,
    /// The most stations the setting may give, so that a silly spacing is
    /// refused rather than tried. The user types it: a road of a hundred
    /// kilometres at a metre is more chainages than a short road.
    pub max_stations: usize,
    /// The step between the tries made between two chainages to work at.
    /// Where the work is done at both ends of a step and not in between, a
    /// gap is missed, and the work is tried again at this step to find it.
    /// None for no tries at all.
    pub checking_step: Option<f64>,
}

/// A chainage to work at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    /// The chainage.
    pub chainage: f64,
    /// Whether the chainage is a vertex of the start line.
    pub start_vertex: bool,
}

/// A station before it is sorted into the list.
#[derive(Clone, Copy, Debug)]
struct Candidate {
    chainage: f64,
    priority: u8,
}

/// Says what is wrong with the settings.
fn check(settings: &StationSettings) -> Result<(), Error> {
    if !(settings.from.is_finite() && settings.to.is_finite()) {
        return Err(Error::Settings("the chainage range must be numbers".into()));
    }
    if settings.to < settings.from {
        return Err(Error::Settings(
            "the chainage range must not run backwards".into(),
        ));
    }
    if let Some(spacing) = settings.spacing {
        if !(spacing > 0.0 && spacing.is_finite()) {
            return Err(Error::Settings(
                "the chainage spacing must be a positive number".into(),
            ));
        }
    }
    if !(settings.smallest_gap >= 0.0 && settings.smallest_gap.is_finite()) {
        return Err(Error::Settings(
            "the smallest gap between chainages must be a number of metres".into(),
        ));
    }
    // The checking step: zero or a number that is not a number is no
    // step at all, and it is refused in plain words.
    if let Some(step) = settings.checking_step {
        if !(step > 0.0 && step.is_finite()) {
            return Err(Error::Settings(
                "the checking step must be a positive number of metres".into(),
            ));
        }
    }
    Ok(())
}

/// The candidates, in order, that are at least the smallest gap apart: of
/// two that are nearer the one that counts most is kept.
fn thinned(candidates: Vec<Candidate>, smallest_gap: f64) -> Vec<Candidate> {
    let mut kept: Vec<Candidate> = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        match kept.last() {
            None => kept.push(candidate),
            Some(last) => {
                let apart = candidate.chainage - last.chainage;
                if apart.abs() < SAME {
                    // The same chainage twice: only one of them is worked
                    // at, and the one that counts most is the one kept.
                    if candidate.priority > last.priority {
                        kept.pop();
                        kept.push(candidate);
                    }
                } else if apart >= smallest_gap {
                    kept.push(candidate);
                } else if candidate.priority > last.priority {
                    // The nearer one is not worth keeping on its own.
                    kept.pop();
                    kept.push(candidate);
                } else if candidate.priority == PRIORITY_START_END {
                    // The start line is shorter than the smallest gap:
                    // both of its ends are worked at, for the work is
                    // measured along it and has to start and end with it.
                    kept.push(candidate);
                }
            }
        }
    }
    kept
}

/// The chainages to work at.
///
/// The range is limited to the alignment, because there is nothing to work
/// on outside it. The round chainages are the whole multiples of the
/// spacing inside the range, the ends of the range, and the chainage of
/// every vertex of the strings in use: the chainage where the alignment is
/// square to the vertex.
pub fn stations<'a, I>(
    alignment: &dyn Alignment,
    start: &String3d,
    others: I,
    settings: &StationSettings,
) -> Result<Vec<Station>, Error>
where
    I: IntoIterator<Item = &'a String3d>,
{
    // The numbers are checked before any of them is made.
    check(settings)?;
    let first = settings.from.max(alignment.start());
    let last = settings.to.min(alignment.end());
    if last < first {
        return Err(Error::Settings(
            "the chainage range is outside the alignment".into(),
        ));
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    if let Some(spacing) = settings.spacing {
        let factor = clean_factor(spacing);
        let from = (first / spacing - STEP_SLACK).ceil();
        let to = (last / spacing + STEP_SLACK).floor();
        if !from.is_finite() || !to.is_finite() || from.abs() > MAX_INDEX || to.abs() > MAX_INDEX {
            return Err(Error::Settings(
                "the chainage range is too big to work with".into(),
            ));
        }
        if to - from + 1.0 > settings.max_stations as f64 {
            return Err(Error::Settings(format!(
                "too many chainages to work at: the most is {}",
                settings.max_stations
            )));
        }
        let (from, to) = (from as i64, to as i64);
        for k in from..=to {
            let chainage = clean(k as f64 * spacing, factor);
            if chainage >= first && chainage <= last {
                candidates.push(Candidate {
                    chainage,
                    priority: PRIORITY_ROUND,
                });
            }
        }
    }
    candidates.push(Candidate {
        chainage: first,
        priority: PRIORITY_END,
    });
    candidates.push(Candidate {
        chainage: last,
        priority: PRIORITY_END,
    });
    // The first and the last chainage of the start line: the work is
    // measured along the start line, and it has to start and end with it.
    // A start line that starts before the range, or ends after it, starts
    // or ends where the range does.
    let start_from = start
        .vertices
        .first()
        .and_then(|v| station_of(alignment, [v.east, v.north], first, last))
        .unwrap_or(first);
    let start_to = start
        .vertices
        .last()
        .and_then(|v| station_of(alignment, [v.east, v.north], first, last))
        .unwrap_or(last);
    for vertex in &start.vertices {
        if let Some(chainage) = station_of(alignment, [vertex.east, vertex.north], first, last) {
            candidates.push(Candidate {
                chainage,
                priority: PRIORITY_START,
            });
        }
    }
    for string in others {
        for vertex in &string.vertices {
            if let Some(chainage) = station_of(alignment, [vertex.east, vertex.north], first, last)
            {
                candidates.push(Candidate {
                    chainage,
                    priority: PRIORITY_VERTEX,
                });
            }
        }
    }
    // The chainages are cleaned of the rounding of the machine, as the
    // program's own labels are: the factor comes from the step of the
    // round chainages and from the smallest gap, so that the cleaning is
    // finer than both.
    let factor = settings
        .spacing
        .map(clean_factor)
        .unwrap_or(0.0)
        .max(clean_factor(settings.smallest_gap));
    let mut candidates: Vec<Candidate> = candidates
        .into_iter()
        .map(|c| Candidate {
            // The chainage of a vertex is worked out by halving the range,
            // and the machine only holds it to about a nanometre. The
            // cleaning never takes the chainage outside the range.
            chainage: clean(c.chainage, factor).clamp(first, last),
            priority: c.priority,
        })
        .collect();
    // The first and the last chainage of the start line are always worked
    // at, and the station next to them gives way.
    let start_from = clean(start_from, factor).clamp(first, last);
    let start_to = clean(start_to, factor).clamp(first, last);
    for candidate in candidates.iter_mut() {
        if candidate.chainage == start_from || candidate.chainage == start_to {
            candidate.priority = PRIORITY_START_END;
        }
    }
    candidates.sort_by(|a, b| {
        a.chainage
            .partial_cmp(&b.chainage)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.priority.cmp(&a.priority))
    });
    let kept = thinned(candidates, settings.smallest_gap);
    if kept.len() > settings.max_stations {
        return Err(Error::Settings(format!(
            "too many chainages to work at: the most is {}",
            settings.max_stations
        )));
    }
    Ok(kept
        .into_iter()
        .map(|c| Station {
            chainage: c.chainage,
            start_vertex: c.priority == PRIORITY_START,
        })
        .collect())
}

/// The chainage where the alignment is square to the point: the answer is
/// found by halving the range until the machine cannot go further.
pub fn station_of(
    alignment: &dyn Alignment,
    point: [f64; 2],
    first: f64,
    last: f64,
) -> Option<f64> {
    let along = |chainage: f64| -> Option<f64> {
        let p = alignment.at(chainage)?;
        Some(
            (point[0] - p.east) * p.direction[0] + (point[1] - p.north) * p.direction[1],
        )
    };
    let mut lo = first;
    let mut hi = last;
    let mut h_lo = along(lo)?;
    let h_hi = along(hi)?;
    if h_lo == 0.0 {
        return Some(lo);
    }
    if h_hi == 0.0 {
        return Some(hi);
    }
    // The alignment runs on, so the square-to point runs on with it: the
    // answer is between the ends when they are on different sides of it.
    if (h_lo > 0.0) == (h_hi > 0.0) {
        return None;
    }
    while hi - lo > 0.0 {
        let mid = 0.5 * (lo + hi);
        if mid == lo || mid == hi {
            break;
        }
        let Some(h_mid) = along(mid) else { break };
        if h_mid == 0.0 {
            return Some(mid);
        }
        if (h_mid > 0.0) == (h_lo > 0.0) {
            lo = mid;
            h_lo = h_mid;
        } else {
            hi = mid;
        }
    }
    Some(0.5 * (lo + hi))
}

/// The factor that turns a whole number of steps into a whole number: ten
/// to the power of the decimals of the step, and four more so that the
/// rounding of the machine is well inside the last digit.
///
/// The decimals of the step are found by trying the places it could be
/// written to: a tenth of a metre has one, 1.2 metres has one as well, and
/// a whole metre has none.
pub(crate) fn clean_factor(step: f64) -> f64 {
    let mut factor = 1.0;
    for _ in 0..=9 {
        if (step * factor).round() / factor == step {
            break;
        }
        factor *= 10.0;
    }
    factor * 10_000.0
}

/// A whole number of steps with the rounding of the machine taken off: six
/// steps of 1.2 metres come out as 7.2 and not as 7.199999999999999.
fn clean(value: f64, factor: f64) -> f64 {
    let scaled = value * factor;
    if !scaled.is_finite() {
        return value;
    }
    scaled.round() / factor
}
