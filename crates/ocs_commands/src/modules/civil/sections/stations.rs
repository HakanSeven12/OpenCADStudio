//! The chainages the sections are cut at: every multiple of a typed interval
//! inside the range, the two ends of the range, the alignment's key points
//! and typed extra chainages, with none closer than a typed gap.

use crate::modules::civil::cutfill::alignment::Alignment;

/// Stations closer than this are one place even with no gap typed.
const MILLIMETRE: f64 = 1e-3;

/// Where a station came from; when two are merged the later one here stays.
/// The ends of the range stay put, so the volumes reach them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Interval,
    Extra,
    KeyPoint,
    End,
}

/// What the stations are made of. Every chainage is raw: the distance
/// along the alignment from its start station, before station equations.
#[derive(Clone, Debug, PartialEq)]
pub struct StationSpec {
    /// The regular interval; none for no regular stations.
    pub interval: Option<f64>,
    /// The first and last chainage; none for the whole alignment.
    pub range: Option<(f64, f64)>,
    /// The key points to cut at (the caller's choice: empty for none).
    pub key_points: Vec<f64>,
    /// Typed chainages besides.
    pub extra: Vec<f64>,
    /// The smallest distance between two stations: closer ones are merged.
    pub gap: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    pub chainage: f64,
    pub source: Source,
}

/// The stations of `spec` on `line`, in order.
pub fn stations(line: &dyn Alignment, spec: &StationSpec) -> Result<Vec<Station>, String> {
    if spec.interval.is_some_and(|i| !(i.is_finite() && i > 0.0)) {
        return Err(crate::t!("The interval must be more than zero.").into_owned());
    }
    if !(spec.gap.is_finite() && spec.gap >= 0.0) {
        return Err(crate::t!("The smallest gap between sections must be zero or more.").into_owned());
    }
    let (first, last) = spec.range.unwrap_or((line.start(), line.end()));
    if first > last || first.is_nan() || last.is_nan() {
        return Err(crate::t!("The range of chainages must run forwards.").into_owned());
    }
    // A hair of slack: a typed end that rounds past the alignment's end.
    let on = |c: f64| c >= line.start() - 1e-6 && c <= line.end() + 1e-6;
    if !on(first) || !on(last) {
        return Err(crate::t!("The range of chainages is not on the alignment.").into_owned());
    }
    let (first, last) = (first.max(line.start()), last.min(line.end()));
    if let Some(off) = spec.extra.iter().find(|c| !on(**c)) {
        return Err(crate::tf!("Chainage {} is not on the alignment.", off).into_owned());
    }
    let mut found = vec![Station { chainage: first, source: Source::End }, Station { chainage: last, source: Source::End }];
    if let Some(interval) = spec.interval {
        // Multiples of the interval, so the stations read round.
        let mut k = (first / interval).ceil();
        while k * interval <= last + 1e-9 {
            found.push(Station { chainage: k * interval, source: Source::Interval });
            k += 1.0;
        }
    }
    let inside = |c: &f64| *c >= first - 1e-9 && *c <= last + 1e-9;
    found.extend(spec.key_points.iter().filter(|c| inside(c)).map(|&chainage| Station { chainage, source: Source::KeyPoint }));
    found.extend(spec.extra.iter().filter(|c| inside(c)).map(|&chainage| Station { chainage, source: Source::Extra }));
    found.sort_by(|a, b| a.chainage.total_cmp(&b.chainage));
    let mut out: Vec<Station> = Vec::with_capacity(found.len());
    for s in found {
        match out.last_mut() {
            Some(last) if s.chainage - last.chainage < spec.gap.max(MILLIMETRE) => {
                if s.source > last.source {
                    *last = s;
                }
            }
            _ => out.push(s),
        }
    }
    Ok(out)
}
