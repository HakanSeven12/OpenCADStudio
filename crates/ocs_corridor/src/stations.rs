//! Where a region applies its assembly.

use crate::path::{Path, PieceKind};
use crate::profile::Profile;
use crate::{invalid, Error};

/// How stations are spaced along curves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CurveSpacing {
    Increment,
    /// So that no chord leaves the curve by more than this.
    MidOrdinate(f64),
    /// Both the increment's stations and the mid-ordinate's.
    Both(f64),
}

/// A region's frequencies and the places it adds.
#[derive(Debug, Clone, PartialEq)]
pub struct Frequency {
    pub tangents: f64,
    pub curves: f64,
    pub spirals: f64,
    pub profile_curves: f64,
    pub curve_spacing: CurveSpacing,
    pub horizontal_geometry: bool,
    pub profile_geometry: bool,
    pub profile_high_low: bool,
}

/// Stations closer than this are one.
const SAME: f64 = 1e-4;
/// A station this near an end of the region is the end (measured: 0.3 mm
/// is, 3 mm is not).
const AT_END: f64 = 1e-3;
/// More stations than this in one region is a mistyped frequency.
const MOST: usize = 200_000;

/// The multiples of `step` in `from..=to`. Frequencies count from station 0,
/// not from the region's start (measured).
fn multiples(from: f64, to: f64, step: f64, out: &mut Vec<f64>) -> Result<(), Error> {
    if !(step.is_finite() && step > 0.0) {
        return Err(invalid("a corridor frequency must be positive"));
    }
    let (first, last) = ((from / step).ceil(), (to / step).floor());
    if last - first > MOST as f64 {
        return Err(invalid("the corridor's frequency gives too many stations"));
    }
    let mut n = first;
    while n <= last {
        out.push(n * step);
        n += 1.0;
    }
    Ok(())
}

/// The stations of a region from `start` to `end`: both ends, the multiples
/// of the frequency of each piece it runs over, the places its settings add
/// and those of `extra` in its range, in order.
pub fn stations(
    path: &Path,
    profile: &Profile,
    start: f64,
    end: f64,
    frequency: &Frequency,
    extra: &[f64],
) -> Result<Vec<f64>, Error> {
    if !(start.is_finite() && end.is_finite() && start < end) {
        return Err(invalid("a region needs a start before its end"));
    }
    let mut at = Vec::new();
    for (kind, curvature, from, to) in path.ranges() {
        let (a, b) = (from.max(start), to.min(end));
        if a > b {
            continue;
        }
        let step = match kind {
            PieceKind::Line => frequency.tangents,
            PieceKind::Curve => frequency.curves,
            PieceKind::Spiral => frequency.spirals,
        };
        let bend = match frequency.curve_spacing {
            CurveSpacing::MidOrdinate(m) | CurveSpacing::Both(m)
                if kind == PieceKind::Curve && curvature != 0.0 =>
            {
                Some(m)
            }
            _ => None,
        };
        if bend.is_none() || matches!(frequency.curve_spacing, CurveSpacing::Both(_)) {
            multiples(a, b, step, &mut at)?;
        }
        if let Some(m) = bend {
            if !(m.is_finite() && m > 0.0) {
                return Err(invalid("a corridor mid-ordinate must be positive"));
            }
            let r = 1.0 / curvature.abs();
            let count = ((to - from) / (2.0 * r * (1.0 - (m / r).min(1.0)).acos()))
                .ceil()
                .max(1.0);
            if count > MOST as f64 {
                return Err(invalid("the corridor's frequency gives too many stations"));
            }
            at.extend((0..=count as usize).map(|i| from + (to - from) * i as f64 / count));
        }
        if frequency.horizontal_geometry {
            at.extend([from, to]);
            // The middle of a circular curve is one of its points (measured).
            if kind == PieceKind::Curve {
                at.push((from + to) / 2.0);
            }
        }
    }
    for (from, to) in profile.curve_ranges() {
        let (a, b) = (from.max(start), to.min(end));
        if a <= b {
            multiples(a, b, frequency.profile_curves, &mut at)?;
        }
    }
    if frequency.profile_geometry {
        at.extend(profile.geometry_stations());
    }
    if frequency.profile_high_low {
        at.extend(profile.high_low_stations());
    }
    at.extend(extra);
    // The ends are kept as they are, and nothing a hair inside them.
    at.retain(|s| *s > start + AT_END && *s < end - AT_END);
    at.sort_by(f64::total_cmp);
    at.dedup_by(|b, a| *b - *a < SAME);
    at.insert(0, start);
    at.push(end);
    if at.len() > MOST {
        return Err(invalid("the corridor's frequency gives too many stations"));
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::PathPiece;
    use crate::profile::Pvi;

    fn every(step: f64) -> Frequency {
        Frequency {
            tangents: step,
            curves: step / 2.0,
            spirals: step,
            profile_curves: step,
            curve_spacing: CurveSpacing::Increment,
            horizontal_geometry: false,
            profile_geometry: false,
            profile_high_low: false,
        }
    }

    fn road() -> Path {
        let radius = 100.0;
        let points = (0..=20)
            .map(|i| {
                let t = 0.025 * i as f64;
                [50.0 + radius * t.sin(), radius * (1.0 - t.cos())]
            })
            .collect();
        Path::new(
            5.0,
            vec![
                PathPiece {
                    kind: PieceKind::Line,
                    curvature: 0.0,
                    points: vec![[0.0, 0.0], [50.0, 0.0]],
                    length: 50.0,
                },
                PathPiece {
                    kind: PieceKind::Curve,
                    curvature: 1.0 / radius,
                    points,
                    length: 50.0,
                },
            ],
        )
        .unwrap()
    }

    #[test]
    fn frequencies_count_from_station_zero() {
        let at = stations(&road(), &Profile::default(), 13.0, 105.0, &every(20.0), &[]).unwrap();
        assert_eq!(at, [13.0, 20.0, 40.0, 60.0, 70.0, 80.0, 90.0, 100.0, 105.0]);
    }

    #[test]
    fn settings_and_extra_stations_join_in_order() {
        let mut f = every(50.0);
        f.horizontal_geometry = true;
        f.profile_geometry = true;
        f.profile_high_low = true;
        let at = |station, elevation, curve| Pvi {
            station,
            elevation,
            curve,
        };
        let profile = Profile::new(vec![
            at(5.0, 0.0, 0.0),
            at(30.0, 1.0, 10.0),
            at(105.0, 0.0, 0.0),
        ])
        .unwrap();
        let got = stations(&road(), &profile, 5.0, 60.0, &f, &[42.0, 500.0, 5.00001]).unwrap();
        let high = profile.high_low_stations()[0];
        assert_eq!(got, [5.0, 25.0, high, 35.0, 42.0, 50.0, 55.0, 60.0]);
    }

    #[test]
    fn a_curves_middle_is_a_geometry_point() {
        let mut f = every(1000.0);
        f.horizontal_geometry = true;
        let got = stations(&road(), &Profile::default(), 10.0, 100.0, &f, &[]).unwrap();
        assert_eq!(got, [10.0, 55.0, 80.0, 100.0]);
    }

    #[test]
    fn a_mid_ordinate_keeps_chords_near_the_curve() {
        let mut f = every(1000.0);
        f.curve_spacing = CurveSpacing::MidOrdinate(0.1);
        let got = stations(&road(), &Profile::default(), 55.0, 105.0, &f, &[]).unwrap();
        for w in got.windows(2) {
            let half = (w[1] - w[0]) / 200.0;
            assert!(100.0 * (1.0 - half.cos()) <= 0.1 + 1e-9);
        }
        assert!(got.len() > 5);
    }

    #[test]
    fn refuses_what_would_not_end() {
        assert!(stations(&road(), &Profile::default(), 5.0, 60.0, &every(0.0), &[]).is_err());
        assert!(stations(&road(), &Profile::default(), 5.0, 60.0, &every(1e-9), &[]).is_err());
        assert!(stations(&road(), &Profile::default(), 60.0, 5.0, &every(1.0), &[]).is_err());
    }
}
