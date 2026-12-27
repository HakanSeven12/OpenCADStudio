//! What holds the scan: which directions the overlap really holds, and which
//! ones only seem to be held.
//!
//! A pair of points holds the scan square to its surface and nowhere else.
//! But the normal of a surface is worked out from noisy points, so it leans a
//! little, and a leaning normal seems to hold the scan along the surface as
//! well. One pair hardly does; ten thousand pairs on the ground and on the
//! long walls of a street seem to hold the scan along the street better than
//! a centimetre, where nothing at all holds it. The fit then slides along the
//! street on that scatter, by metres, and says it knows the answer.
//!
//! The two scans tell the two apart. Each has its own normal for the same
//! surface, with its own scatter. What both normals say is the surface; what
//! they do not agree on is scatter. So for every direction there are two
//! numbers: the hold the two normals agree on, and the hold that is only
//! their disagreement. A direction is held when the first is clearly bigger
//! than the second.

use crate::math::{cholesky_inverse, jacobi_eigen};

/// How a small move of the scan changes one miss, seen along the normal of
/// each of the two scans.
pub(crate) struct HoldRow {
    pub weight: f64,
    /// Along the normal of the scan to place.
    pub source: [f64; 7],
    /// Along the normal of the scan that is already placed.
    pub target: [f64; 7],
}

/// The directions of the fit, each one held or not.
///
/// A turn is counted here as the way it moves a point at the typical distance
/// from the scanner, so that shifts and turns are all in metres and can be
/// compared.
#[derive(Clone, Debug)]
pub(crate) struct Hold {
    /// The directions, at right angles to each other.
    directions: Vec<Vec<f64>>,
    /// Which of them are held.
    held: Vec<bool>,
    /// The typical distance of the points from the scanner.
    lever: f64,
    /// The hold both scans agree on, as a matrix.
    real: Vec<Vec<f64>>,
}

/// The size of a parameter in metres: the shift is one already, a turn and a
/// scale move a point by their lever.
fn size(i: usize, lever: f64) -> f64 {
    if i < 3 {
        1.0
    } else {
        lever
    }
}

fn along(a: &[Vec<f64>], u: &[f64], v: &[f64]) -> f64 {
    let mut sum = 0.0;
    for (row, ui) in a.iter().zip(u) {
        for (value, vj) in row.iter().zip(v) {
            sum += ui * value * vj;
        }
    }
    sum
}

impl Hold {
    /// Work out which directions are held.
    ///
    /// `known` is what is held by something else than the pairs, such as a
    /// level with a typed accuracy: it is real and has no scatter.
    pub(crate) fn of(rows: &[HoldRow], known: &[Vec<f64>], n: usize, lever: f64, min_hold: f64) -> Hold {
        let mut real = vec![vec![0.0; n]; n];
        let mut scatter = vec![vec![0.0; n]; n];
        for row in rows {
            let mut s = [0.0; 7];
            let mut t = [0.0; 7];
            for i in 0..n {
                s[i] = row.source[i] / size(i, lever);
                t[i] = row.target[i] / size(i, lever);
            }
            for i in 0..n {
                for j in 0..n {
                    real[i][j] += row.weight * 0.5 * (s[i] * t[j] + t[i] * s[j]);
                    scatter[i][j] += row.weight * 0.5 * (s[i] - t[i]) * (s[j] - t[j]);
                }
            }
        }
        for i in 0..n {
            for j in 0..n {
                real[i][j] += known[i][j] / (size(i, lever) * size(j, lever));
            }
        }
        let (_, vectors) = jacobi_eigen(&real);
        let directions: Vec<Vec<f64>> =
            (0..n).map(|c| (0..n).map(|r| vectors[r][c]).collect()).collect();
        // On surfaces without any noise both numbers are only rounding, and
        // then nothing is held either.
        let biggest = (0..n).map(|i| real[i][i]).fold(0.0f64, f64::max);
        let held = directions
            .iter()
            .map(|d| {
                let hold = along(&real, d, d);
                hold > min_hold * along(&scatter, d, d) && hold > ROUNDING * biggest
            })
            .collect();
        Hold { directions, held, lever, real }
    }

    pub(crate) fn any(&self) -> bool {
        self.held.iter().any(|h| *h)
    }

    /// The held directions.
    fn kept(&self) -> Vec<&Vec<f64>> {
        self.directions.iter().zip(&self.held).filter(|(_, h)| **h).map(|(d, _)| d).collect()
    }

    /// The directions that are not held: for each the shift in metres and the
    /// turn in radians that go together when the scan slides one metre.
    pub(crate) fn loose(&self) -> Vec<Vec<f64>> {
        self.directions
            .iter()
            .zip(&self.held)
            .filter(|(_, h)| !**h)
            .map(|(d, _)| d.iter().enumerate().map(|(i, v)| v / size(i, self.lever)).collect())
            .collect()
    }

    /// The equations with only the held directions left in them.
    pub(crate) fn reduce(&self, h: &[Vec<f64>], g: &[f64]) -> (Vec<Vec<f64>>, Vec<f64>) {
        let n = g.len();
        let scaled: Vec<Vec<f64>> = (0..n)
            .map(|i| (0..n).map(|j| h[i][j] / (size(i, self.lever) * size(j, self.lever))).collect())
            .collect();
        let kept = self.kept();
        let small = kept
            .iter()
            .map(|u| kept.iter().map(|v| along(&scaled, u, v)).collect())
            .collect();
        let right = kept
            .iter()
            .map(|u| (0..n).map(|i| u[i] * g[i] / size(i, self.lever)).sum())
            .collect();
        (small, right)
    }

    /// A step in the held directions, as a step of the pose.
    pub(crate) fn expand(&self, step: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; self.directions.len()];
        for (value, d) in step.iter().zip(self.kept()) {
            for (i, (o, v)) in out.iter_mut().zip(d).enumerate() {
                *o += value * v / size(i, self.lever);
            }
        }
        out
    }

    /// How well the pose is known, as a covariance.
    ///
    /// Only the hold both scans agree on counts. Along a direction that is
    /// not held the fit knows no more than that the answer lies within
    /// `unknown`, the distance it has looked.
    pub(crate) fn covariance(&self, h: &[Vec<f64>], sigma: f64, unknown: f64) -> Option<Vec<Vec<f64>>> {
        let n = self.directions.len();
        let kept = self.kept();
        let (information, _) = self.reduce(h, &vec![0.0; n]);
        let real: Vec<Vec<f64>> = kept
            .iter()
            .map(|u| kept.iter().map(|v| along(&self.real, u, v)).collect())
            .collect();
        let inverse = cholesky_inverse(&real)?;
        let k = kept.len();
        let product = |a: &[Vec<f64>], b: &[Vec<f64>]| -> Vec<Vec<f64>> {
            (0..k).map(|i| (0..k).map(|j| (0..k).map(|m| a[i][m] * b[m][j]).sum()).collect()).collect()
        };
        let small = product(&product(&inverse, &information), &inverse);
        let mut out = vec![vec![0.0; n]; n];
        for i in 0..n {
            for j in 0..n {
                let mut sum = 0.0;
                for (a, u) in kept.iter().enumerate() {
                    for (b, v) in kept.iter().enumerate() {
                        sum += u[i] * small[a][b] * v[j];
                    }
                }
                sum *= sigma * sigma;
                for (d, held) in self.directions.iter().zip(&self.held) {
                    if !held {
                        sum += unknown * unknown * d[i] * d[j];
                    }
                }
                out[i][j] = sum / (size(i, self.lever) * size(j, self.lever));
            }
        }
        Some(out)
    }
}

/// A hold smaller than this part of the biggest one is the rounding of the
/// computer. It is a limit of the arithmetic, not a number of a survey.
const ROUNDING: f64 = 1e-12;

#[cfg(test)]
mod tests {
    use super::*;

    fn none(n: usize) -> Vec<Vec<f64>> {
        vec![vec![0.0; n]; n]
    }

    /// Ten thousand ground points whose normals lean at random by 0.6
    /// degrees in each scan, and nothing else: only up is held.
    #[test]
    fn leaning_normals_do_not_hold_a_scan_on_flat_ground() {
        // the sum of twelve even numbers less six is spread like noise
        let mut seed = 5u64;
        let mut normal = || {
            (0..12)
                .map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    (seed >> 33) as f64 / (1u64 << 31) as f64
                })
                .sum::<f64>()
                - 6.0
        };
        let mut rows = Vec::new();
        for _ in 0..10_000 {
            let mut lean = || [0.01 * normal(), 0.01 * normal(), 1.0, 0.0, 0.0, 0.0, 0.0];
            rows.push(HoldRow { weight: 1.0, source: lean(), target: lean() });
        }
        let hold = Hold::of(&rows, &none(3), 3, 1.0, 10.0);
        assert_eq!(hold.held.iter().filter(|h| **h).count(), 1);
        // and fifty points on a real end wall do hold it
        for _ in 0..50 {
            let wall = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            rows.push(HoldRow { weight: 1.0, source: wall, target: wall });
        }
        let hold = Hold::of(&rows, &none(3), 3, 1.0, 10.0);
        assert_eq!(hold.held.iter().filter(|h| **h).count(), 2);
    }

    /// The accuracy of a held direction is the plain one, and a loose one is
    /// as wide as the fit has looked.
    #[test]
    fn the_covariance_is_the_plain_one_where_the_scan_is_held() {
        let up = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        let rows: Vec<HoldRow> =
            (0..100).map(|_| HoldRow { weight: 1.0, source: up, target: up }).collect();
        let hold = Hold::of(&rows, &none(3), 3, 1.0, 10.0);
        let mut h = none(3);
        h[2][2] = 100.0;
        let c = hold.covariance(&h, 0.002, 2.0).expect("a covariance");
        assert!((c[2][2].sqrt() - 0.0002).abs() < 1e-12);
        assert!((c[0][0].sqrt() - 2.0).abs() < 1e-12);
    }
}
