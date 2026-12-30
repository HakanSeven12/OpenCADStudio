//! The baseline in plan: lines, circular curves and spirals by station.

use crate::{invalid, Error};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceKind {
    Line,
    Curve,
    Spiral,
}

/// One piece of an alignment, as points along it.
#[derive(Debug, Clone, PartialEq)]
pub struct PathPiece {
    pub kind: PieceKind,
    /// Signed curvature of a circular curve, positive to the left; 0 for
    /// the other kinds.
    pub curvature: f64,
    pub points: Vec<[f64; 2]>,
    /// Its length along the alignment.
    pub length: f64,
}

/// A place on the path and the unit direction of growing stations there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub point: [f64; 2],
    pub direction: [f64; 2],
}

/// Consecutive points with the station and the tangent angle at each.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    kind: PieceKind,
    curvature: f64,
    stations: Vec<f64>,
    points: Vec<[f64; 2]>,
    /// The tangent's angle, unwrapped, at both ends of each chord.
    angles: Vec<[f64; 2]>,
}

/// An alignment by station.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    runs: Vec<Run>,
}

/// A station this far off an end still names the end: stored ranges come
/// from lengths added in another order.
const END_SLACK: f64 = 1e-3;

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn turn(from: f64, to: f64) -> f64 {
    let d = (to - from).rem_euclid(std::f64::consts::TAU);
    if d > std::f64::consts::PI {
        d - std::f64::consts::TAU
    } else {
        d
    }
}

impl Path {
    pub fn new(start: f64, pieces: Vec<PathPiece>) -> Result<Self, Error> {
        let mut station = start;
        let mut runs: Vec<Run> = Vec::new();
        for piece in pieces {
            let mut points = piece.points;
            points.dedup_by(|a, b| {
                let d = sub(*a, *b);
                d[0].hypot(d[1]) < 1e-9
            });
            if points.len() < 2 || !piece.length.is_finite() || piece.length <= 0.0 {
                continue;
            }
            let k = piece.curvature;
            // A curve's chords are measured along the arc they span.
            let half = |c: f64| {
                if k == 0.0 {
                    0.0
                } else {
                    (c * k / 2.0).clamp(-1.0, 1.0).asin()
                }
            };
            let chords: Vec<f64> = points
                .windows(2)
                .map(|w| {
                    let d = sub(w[1], w[0]);
                    d[0].hypot(d[1])
                })
                .collect();
            let along: Vec<f64> = chords
                .iter()
                .map(|c| if k == 0.0 { *c } else { 2.0 * half(*c) / k })
                .collect();
            let scale = piece.length / along.iter().sum::<f64>();
            let mut stations = vec![station];
            for a in &along {
                stations.push(stations[stations.len() - 1] + a * scale);
            }
            station += piece.length;
            *stations.last_mut().expect("two points") = station;
            let chord_angles: Vec<f64> = points
                .windows(2)
                .map(|w| {
                    let d = sub(w[1], w[0]);
                    d[1].atan2(d[0])
                })
                .collect();
            let angles = if k == 0.0 && piece.kind == PieceKind::Spiral && points.len() > 2 {
                smooth(&chord_angles)
            } else {
                chord_angles
                    .iter()
                    .zip(&chords)
                    .map(|(t, c)| [t - half(*c), t + half(*c)])
                    .collect()
            };
            runs.push(Run {
                kind: piece.kind,
                curvature: k,
                stations,
                points,
                angles,
            });
        }
        if runs.is_empty() {
            return Err(invalid("the alignment has no geometry"));
        }
        Ok(Path { runs })
    }

    pub fn start(&self) -> f64 {
        self.runs[0].stations[0]
    }

    pub fn end(&self) -> f64 {
        *self.runs[self.runs.len() - 1]
            .stations
            .last()
            .expect("two points")
    }

    /// The pieces' kinds, curvatures and station ranges.
    pub fn ranges(&self) -> impl Iterator<Item = (PieceKind, f64, f64, f64)> + '_ {
        self.runs.iter().map(|r| {
            (
                r.kind,
                r.curvature,
                r.stations[0],
                r.stations[r.stations.len() - 1],
            )
        })
    }

    /// The arcs the path is made of: both ends, and how far the tangent
    /// turns between them, positive to the left and 0 for a straight one.
    pub fn arcs(&self) -> impl Iterator<Item = ([f64; 2], [f64; 2], f64)> + '_ {
        self.runs.iter().flat_map(|r| {
            r.points.windows(2).zip(&r.angles).map(|(w, [from, to])| (w[0], w[1], to - from))
        })
    }

    /// The station whose square to the path meets `point`, the one nearest
    /// to it of several. `None` for a point beyond the ends.
    pub fn station_of(&self, point: [f64; 2]) -> Option<f64> {
        // Along the path from where it is at `s` to the point.
        let ahead = |s: f64| {
            let at = self.at(s)?;
            let v = [point[0] - at.point[0], point[1] - at.point[1]];
            let along = v[0] * at.direction[0] + v[1] * at.direction[1];
            Some((along, v[0].hypot(v[1])))
        };
        let mut best: Option<(f64, f64)> = None;
        for w in self.runs.iter().flat_map(|r| r.stations.windows(2)) {
            let (mut a, mut b) = (w[0], w[1]);
            let (Some(from), Some(to)) = (ahead(a), ahead(b)) else {
                continue;
            };
            if from.0 < -1e-6 || to.0 > 1e-6 {
                continue;
            }
            for _ in 0..60 {
                let m = (a + b) / 2.0;
                match ahead(m) {
                    Some((along, _)) if along > 0.0 => a = m,
                    _ => b = m,
                }
            }
            let s = (a + b) / 2.0;
            let far = ahead(s)?.1;
            if best.is_none_or(|(_, f)| far < f) {
                best = Some((s, far));
            }
        }
        best.map(|(s, _)| s)
    }

    /// The place at `station`; `None` off the path.
    pub fn at(&self, station: f64) -> Option<Placed> {
        if !(self.start() - END_SLACK..=self.end() + END_SLACK).contains(&station) {
            return None;
        }
        let s = station.clamp(self.start(), self.end());
        let r = &self.runs[self.runs.partition_point(|r| r.stations[0] <= s).max(1) - 1];
        Some(Self::on(r, s, station - s))
    }

    /// The lines beside the path at `offset`, positive to the right: one for
    /// each piece, as stations and points, its curves in chords of at most
    /// `1 / per_radian`.
    pub fn offset_pieces(&self, offset: f64, per_radian: f64) -> Vec<Vec<(f64, [f64; 2])>> {
        let beside = |r: &Run, s: f64| {
            let at = Self::on(r, s, 0.0);
            (s, [at.point[0] + at.direction[1] * offset, at.point[1] - at.direction[0] * offset])
        };
        self.runs
            .iter()
            .map(|r| {
                let mut line = vec![beside(r, r.stations[0])];
                for (w, [from, to]) in r.stations.windows(2).zip(&r.angles) {
                    let parts = ((to - from).abs() * per_radian).ceil().max(1.0);
                    line.extend((1..parts as usize).map(|k| beside(r, w[0] + (w[1] - w[0]) * k as f64 / parts)));
                    line.push(beside(r, w[1]));
                }
                line
            })
            .collect()
    }

    /// The place at station `s` of the piece `r`, carried on straight by
    /// `past`.
    fn on(r: &Run, s: f64, past: f64) -> Placed {
        let i = r
            .stations
            .partition_point(|x| *x <= s)
            .clamp(1, r.points.len() - 1)
            - 1;
        let (a, b, [t0, t1]) = (r.points[i], r.points[i + 1], r.angles[i]);
        let span = r.stations[i + 1] - r.stations[i];
        let u = if span > 0.0 {
            (s - r.stations[i]) / span
        } else {
            0.0
        };
        let sweep = t1 - t0;
        let angle = t0 + sweep * u;
        let direction = [angle.cos(), angle.sin()];
        // Between a chord's ends the tangent turns evenly: an arc, exact on
        // a curve and as close as the chords are short on a spiral. The arc
        // is laid over the chord, so it meets both ends.
        let d = sub(b, a);
        let (along, aside) = if sweep.abs() < 1e-12 {
            (u, 0.0)
        } else {
            let (h, v) = (sweep / 2.0, sweep * u);
            let full = 2.0 * h.sin();
            let reach = 2.0 * (v / 2.0).sin() / full;
            ((v / 2.0 - h).cos() * reach, (v / 2.0 - h).sin() * reach)
        };
        Placed {
            point: [
                a[0] + d[0] * along - d[1] * aside + direction[0] * past,
                a[1] + d[1] * along + d[0] * aside + direction[1] * past,
            ],
            direction,
        }
    }
}

/// Tangent angles at both ends of each chord of a curve whose curvature
/// changes evenly: at an inner vertex between its chords' directions, at an
/// end as far past the chord as the other end lies before it.
fn smooth(chords: &[f64]) -> Vec<[f64; 2]> {
    let turns: Vec<f64> = chords.windows(2).map(|w| turn(w[0], w[1])).collect();
    let last = turns.len();
    (0..chords.len())
        .map(|i| {
            let before = if i > 0 {
                turns[i - 1] / 2.0
            } else {
                turns[0] / 2.0
            };
            let after = if i < last {
                turns[i] / 2.0
            } else {
                turns[last - 1] / 2.0
            };
            [chords[i] - before, chords[i] + after]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    fn arc(radius: f64, steps: usize) -> PathPiece {
        // A quarter turn to the left from the origin, heading east.
        let points = (0..=steps)
            .map(|i| {
                let t = FRAC_PI_2 * i as f64 / steps as f64;
                [radius * t.sin(), radius * (1.0 - t.cos())]
            })
            .collect();
        PathPiece {
            kind: PieceKind::Curve,
            curvature: 1.0 / radius,
            points,
            length: radius * FRAC_PI_2,
        }
    }

    #[test]
    fn a_curve_is_exact_between_its_points() {
        let path = Path::new(100.0, vec![arc(50.0, 3)]).unwrap();
        for i in 0..=40 {
            let t = FRAC_PI_2 * i as f64 / 40.0;
            let at = path.at(100.0 + 50.0 * t).unwrap();
            assert!(
                (at.point[0] - 50.0 * t.sin()).abs() < 1e-9
                    && (at.point[1] - 50.0 * (1.0 - t.cos())).abs() < 1e-9,
                "{t}: {at:?}"
            );
            assert!(
                (at.direction[0] - t.cos()).abs() < 1e-9
                    && (at.direction[1] - t.sin()).abs() < 1e-9
            );
        }
    }

    #[test]
    fn a_curve_to_the_right_turns_right() {
        let mut piece = arc(50.0, 4);
        piece.curvature = -piece.curvature;
        piece.points.iter_mut().for_each(|p| p[1] = -p[1]);
        let at = Path::new(0.0, vec![piece])
            .unwrap()
            .at(50.0 * FRAC_PI_2 / 2.0)
            .unwrap();
        assert!(at.point[1] < 0.0 && at.direction[1] < 0.0);
    }

    #[test]
    fn stations_run_on_across_pieces_and_stop_at_the_ends() {
        let line = PathPiece {
            kind: PieceKind::Line,
            curvature: 0.0,
            points: vec![[-30.0, 0.0], [0.0, 0.0]],
            length: 30.0,
        };
        let path = Path::new(10.0, vec![line, arc(50.0, 8)]).unwrap();
        assert_eq!(path.at(25.0).unwrap().point, [-15.0, 0.0]);
        assert!(path.at(9.0).is_none() && path.at(path.end() + 1.0).is_none());
        assert!(path.at(path.end() + 1e-4).is_some());
        assert!(Path::new(0.0, Vec::new()).is_err());
    }
}
