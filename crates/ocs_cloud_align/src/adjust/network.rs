//! The least squares over all links at once: every body gets a small move so
//! that the links between them, each with its own accuracy, are met as well
//! as they can be together.

use super::motion::{Cov6, Motion};
use crate::math::{cholesky_inverse, cholesky_solve, jacobi_eigen, Vec3};

/// How one body lies to another, as measured.
#[derive(Clone, Debug)]
pub(crate) struct Link {
    /// The bodies; none is the ground, which stays.
    pub a: Option<usize>,
    pub b: Option<usize>,
    /// The move that puts `b` right when `a` stays where it is now.
    pub motion: Motion,
    /// The middle of the overlap, on `b` where it lies now, and how far the
    /// overlap reaches round it.
    pub centre: Vec3,
    pub reach: f64,
    /// How well the move is known, at the centre.
    pub covariance: Cov6,
}

/// A point of a body that is known in the world.
#[derive(Clone, Debug)]
pub(crate) struct Control {
    pub body: Option<usize>,
    /// Where it lies now, and where it belongs.
    pub at: Vec3,
    pub known: Vec3,
    pub accuracy: f64,
}

/// What the solution depends on beside the links.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub free_level: bool,
    /// How many times its accuracy a miss must be to count as clear.
    pub clear_factor: f64,
    /// A link that misses by less than this, in metres, does not disagree.
    pub disagrees: f64,
    /// A direction known worse than this, in metres, is loose: a miss along
    /// it says nothing.
    pub loose: f64,
}

/// What became of a link or a control.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Miss {
    /// What is left of it, leaving out the loose directions, in metres.
    pub apart: f64,
    /// The miss against what was to be expected of it: about 1.
    pub ratio: f64,
    /// How much of it is checked by the rest, from 0 to 1.
    pub checked: f64,
    /// Both clearly larger than expected and large enough to count.
    pub disagrees: bool,
}

/// The network after the adjustment.
#[derive(Clone, Debug)]
pub(crate) struct Solution {
    pub motions: Vec<Motion>,
    /// How well each body is known at its centre, before `spread` is put on.
    pub covariances: Vec<Cov6>,
    pub links: Vec<Miss>,
    pub controls: Vec<Miss>,
    /// How many times larger the misses are than expected; none when nothing
    /// is measured twice.
    pub spread: Option<f64>,
    /// How many measured numbers there are more than needed.
    pub redundancy: f64,
}

impl Solution {
    /// Nothing in it disagrees.
    pub fn agrees(&self) -> bool {
        !self.links.iter().chain(&self.controls).any(|m| m.disagrees)
    }
}

/// A body nothing holds is taken to be known this well, in metres and in
/// radians. It keeps the equations solvable and is far too little to pull on
/// anything measured: a limit of the arithmetic, not a number of a survey.
const UNKNOWN: [f64; 2] = [100.0, 1.0];

/// Rounds of the solution; it comes to rest in three or four.
const ROUNDS: usize = 25;

/// Less of a measured direction checked than this is rounding.
const NOT_CHECKED: f64 = 0.02;

fn components(free_level: bool) -> &'static [usize] {
    if free_level {
        &[0, 1, 2, 3, 4, 5]
    } else {
        &[0, 1, 2, 5]
    }
}

fn small(centre: Vec3, d: &[f64], used: &[usize]) -> Motion {
    let mut v = [0.0; 6];
    for (&k, value) in used.iter().zip(d) {
        v[k] = *value;
    }
    Motion::about(centre, Vec3::new(v[0], v[1], v[2]), Vec3::new(v[3], v[4], v[5]))
}

/// One measurement with its derivatives: whitened, so that each row has an
/// accuracy of 1.
struct Rows {
    /// Where the parameters of each body involved start, and the columns.
    blocks: Vec<(usize, Vec<Vec<f64>>)>,
    miss: Vec<f64>,
}

/// The factor that takes a covariance to 1: the inverse of its lower root.
fn whitener(cov: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let n = cov.len();
    let (values, vectors) = jacobi_eigen(cov);
    (0..n).map(|k| (0..n).map(|i| vectors[i][k] / values[k].max(1e-24).sqrt()).collect()).collect()
}

fn times(m: &[Vec<f64>], v: &[f64]) -> Vec<f64> {
    m.iter().map(|row| row.iter().zip(v).map(|(a, b)| a * b).sum()).collect()
}

/// The network while it is being solved.
struct Work<'a> {
    centres: &'a [Vec3],
    links: &'a [Link],
    controls: &'a [Control],
    used: &'static [usize],
    /// By link, the factor that whitens it.
    white: Vec<Vec<Vec<f64>>>,
}

impl Work<'_> {
    fn motion(motions: &[Motion], body: Option<usize>) -> Motion {
        body.map_or(Motion::NONE, |b| motions[b])
    }

    /// What a link still misses: how the overlap would have to move.
    fn link_miss(&self, link: &Link, a: &Motion, b: &Motion) -> Vec<f64> {
        let left = link.motion.inverse().after(&a.inverse()).after(b);
        let (shift, turn) = left.at(link.centre);
        let all = [shift.x, shift.y, shift.z, turn.x, turn.y, turn.z];
        self.used.iter().map(|&k| all[k]).collect()
    }

    /// The columns of a miss for one body: how it changes when the body moves
    /// a little from where `motions` has it.
    fn columns(&self, motions: &[Motion], body: usize, miss: &dyn Fn(&Motion) -> Vec<f64>) -> Vec<Vec<f64>> {
        const STEP: f64 = 1e-5;
        let centre = motions[body].apply(self.centres[body]);
        let n = self.used.len();
        (0..n)
            .map(|k| {
                let go = |by: f64| {
                    let mut d = vec![0.0; n];
                    d[k] = by;
                    miss(&small(centre, &d, self.used).after(&motions[body]))
                };
                go(STEP).iter().zip(go(-STEP)).map(|(up, down)| (up - down) / (2.0 * STEP)).collect()
            })
            .collect()
    }

    fn rows_of_link(&self, k: usize, motions: &[Motion]) -> Rows {
        let link = &self.links[k];
        let white = &self.white[k];
        let (a, b) = (Self::motion(motions, link.a), Self::motion(motions, link.b));
        let mut blocks = Vec::new();
        let mut add = |body: Option<usize>, miss: &dyn Fn(&Motion) -> Vec<f64>| {
            if let Some(body) = body {
                let columns = self.columns(motions, body, miss).iter().map(|c| times(white, c)).collect();
                blocks.push((body * self.used.len(), columns));
            }
        };
        add(link.a, &|m| self.link_miss(link, m, &b));
        add(link.b, &|m| self.link_miss(link, &a, m));
        Rows { blocks, miss: times(white, &self.link_miss(link, &a, &b)) }
    }

    fn rows_of_control(&self, k: usize, motions: &[Motion]) -> Rows {
        let control = &self.controls[k];
        let miss = |m: &Motion| ((m.apply(control.at) - control.known) / control.accuracy).to_array().to_vec();
        let blocks = control
            .body
            .map(|body| (body * self.used.len(), self.columns(motions, body, &miss)))
            .into_iter()
            .collect();
        Rows { blocks, miss: miss(&Self::motion(motions, control.body)) }
    }

    fn all_rows(&self, motions: &[Motion]) -> Vec<Rows> {
        let links = (0..self.links.len()).map(|k| self.rows_of_link(k, motions));
        links.chain((0..self.controls.len()).map(|k| self.rows_of_control(k, motions))).collect()
    }

    /// The equations: the information matrix and the gradient.
    fn equations(&self, rows: &[Rows], motions: &[Motion]) -> (Vec<Vec<f64>>, Vec<f64>) {
        let each = self.used.len();
        let n = self.centres.len() * each;
        let (mut h, mut g) = (vec![vec![0.0; n]; n], vec![0.0; n]);
        for row in rows {
            for (at, columns) in &row.blocks {
                for (i, column) in columns.iter().enumerate() {
                    g[at + i] += column.iter().zip(&row.miss).map(|(c, m)| c * m).sum::<f64>();
                    for (to, others) in &row.blocks {
                        for (j, other) in others.iter().enumerate() {
                            h[at + i][to + j] += column.iter().zip(other).map(|(a, b)| a * b).sum::<f64>();
                        }
                    }
                }
            }
        }
        for (body, motion) in motions.iter().enumerate() {
            let (shift, turn) = motion.at(self.centres[body]);
            let so_far = [shift.x, shift.y, shift.z, turn.x, turn.y, turn.z];
            for (i, &k) in self.used.iter().enumerate() {
                let weight = UNKNOWN[usize::from(k > 2)].powi(-2);
                h[body * each + i][body * each + i] += weight;
                g[body * each + i] += weight * so_far[k];
            }
        }
        (h, g)
    }

    /// What became of one measurement.
    fn judge(&self, row: &Rows, inverse: &[Vec<f64>], limits: &Limits) -> Miss {
        let n = row.miss.len();
        // what the solution leaves free of it: 1 less what it knows of it
        let mut left = vec![vec![0.0; n]; n];
        for (i, line) in left.iter_mut().enumerate() {
            line[i] = 1.0;
        }
        for (at, columns) in &row.blocks {
            for (i, column) in columns.iter().enumerate() {
                for (to, others) in &row.blocks {
                    for (j, other) in others.iter().enumerate() {
                        let q = inverse[at + i][to + j];
                        for (r, line) in left.iter_mut().enumerate() {
                            for (c, value) in line.iter_mut().enumerate() {
                                *value -= column[r] * q * other[c];
                            }
                        }
                    }
                }
            }
        }
        let checked = (0..n).map(|i| left[i][i]).sum::<f64>().max(0.0) / n as f64;
        let (values, vectors) = jacobi_eigen(&left);
        let (mut sum, mut count) = (0.0, 0usize);
        for (k, value) in values.iter().enumerate() {
            if *value > NOT_CHECKED {
                let along: f64 = (0..n).map(|i| vectors[i][k] * row.miss[i]).sum();
                sum += along * along / value;
                count += 1;
            }
        }
        let ratio = if count > 0 { (sum / count as f64).sqrt() } else { 0.0 };
        Miss { apart: 0.0, ratio, checked, disagrees: count > 0 && ratio > limits.clear_factor }
    }

    /// What a link misses in the directions it knows, in metres.
    fn apart(&self, link: &Link, miss: &[f64], loose: f64) -> f64 {
        let size = |i: usize| if self.used[i] > 2 { link.reach } else { 1.0 };
        let n = miss.len();
        let cov: Vec<Vec<f64>> =
            (0..n).map(|i| (0..n).map(|j| link.covariance[self.used[i]][self.used[j]] * size(i) * size(j)).collect()).collect();
        let (values, vectors) = jacobi_eigen(&cov);
        let sum: f64 = (0..n)
            .filter(|&k| values[k].max(0.0).sqrt() <= loose)
            .map(|k| (0..n).map(|i| vectors[i][k] * miss[i] * size(i)).sum::<f64>().powi(2))
            .sum();
        sum.sqrt()
    }
}

/// Adjust the bodies, whose middles are `centres`.
pub(crate) fn solve(centres: &[Vec3], links: &[Link], controls: &[Control], limits: &Limits) -> Option<Solution> {
    let used = components(limits.free_level);
    let each = used.len();
    let white = links
        .iter()
        .map(|l| whitener(&used.iter().map(|&i| used.iter().map(|&j| l.covariance[i][j]).collect()).collect::<Vec<Vec<f64>>>()))
        .collect();
    let work = Work { centres, links, controls, used, white };
    let mut motions = vec![Motion::NONE; centres.len()];
    if !centres.is_empty() {
        for _ in 0..ROUNDS {
            let (h, g) = work.equations(&work.all_rows(&motions), &motions);
            let step = cholesky_solve(&h, &g.iter().map(|v| -v).collect::<Vec<_>>())?;
            for (body, d) in step.chunks(each).enumerate() {
                let centre = motions[body].apply(centres[body]);
                motions[body] = small(centre, d, used).after(&motions[body]);
            }
            if step.iter().all(|v| v.abs() < 1e-9) {
                break;
            }
        }
    }
    let rows = work.all_rows(&motions);
    let (h, _) = work.equations(&rows, &motions);
    let inverse = if centres.is_empty() { Vec::new() } else { cholesky_inverse(&h)? };
    let mut misses: Vec<Miss> = rows.iter().map(|row| work.judge(row, &inverse, limits)).collect();
    let mut sum = 0.0;
    let mut redundancy = 0.0;
    for (row, miss) in rows.iter().zip(&misses) {
        redundancy += miss.checked * row.miss.len() as f64;
        sum += row.miss.iter().map(|v| v * v).sum::<f64>();
    }
    for (k, miss) in misses.iter_mut().enumerate() {
        miss.apart = match links.get(k) {
            Some(link) => {
                let (a, b) = (Work::motion(&motions, link.a), Work::motion(&motions, link.b));
                work.apart(link, &work.link_miss(link, &a, &b), limits.loose)
            }
            None => {
                let control = &controls[k - links.len()];
                (Work::motion(&motions, control.body).apply(control.at) - control.known).norm()
            }
        };
        miss.disagrees &= miss.apart > limits.disagrees;
    }
    let covariances = (0..centres.len())
        .map(|body| {
            let mut cov = super::motion::NO_COV;
            for (i, &r) in used.iter().enumerate() {
                for (j, &c) in used.iter().enumerate() {
                    cov[r][c] = inverse[body * each + i][body * each + j];
                }
            }
            cov
        })
        .collect();
    let controls = misses.split_off(links.len());
    let spread = (redundancy > 0.5).then(|| (sum / redundancy).sqrt());
    Some(Solution { motions, covariances, links: misses, controls, spread, redundancy })
}
