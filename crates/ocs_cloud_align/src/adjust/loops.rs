//! Loops of links: going round one must come back to where it began.

use std::collections::{BTreeSet, VecDeque};

use super::motion::{carried, Cov6, Motion, NO_COV};
use super::network::Link;
use crate::math::{cholesky_solve, sym3_eigen, Mat3, Vec3};

/// A loop and by how much it does not close.
#[derive(Clone, Debug)]
pub(crate) struct Closed {
    /// The links in the order they are gone along; true against their own
    /// direction, from `b` to `a`.
    pub links: Vec<(usize, bool)>,
    /// Without the directions one of its links does not hold.
    pub shift: Vec3,
    pub loose: bool,
    pub turn: Vec3,
    /// The closure against what was to be expected of it: about 1.
    pub ratio: f64,
}

/// The bodies as the points of a graph, the ground last.
fn ends(link: &Link, bodies: usize) -> (usize, usize) {
    (link.a.unwrap_or(bodies), link.b.unwrap_or(bodies))
}

/// The shortest way from one body to another that does not use `without`.
fn way(links: &[Link], bodies: usize, from: usize, to: usize, without: usize) -> Option<Vec<(usize, bool)>> {
    let mut came: Vec<Option<(usize, usize, bool)>> = vec![None; bodies + 1];
    let mut seen = vec![false; bodies + 1];
    let mut open = VecDeque::from([from]);
    seen[from] = true;
    while let Some(at) = open.pop_front() {
        if at == to {
            let mut path = Vec::new();
            let mut at = to;
            while at != from {
                let (before, link, back) = came[at]?;
                path.push((link, back));
                at = before;
            }
            path.reverse();
            return Some(path);
        }
        for (k, link) in links.iter().enumerate().filter(|(k, _)| *k != without) {
            let (a, b) = ends(link, bodies);
            let next = if a == at { Some((b, false)) } else if b == at { Some((a, true)) } else { None };
            if let Some((next, back)) = next.filter(|(next, _)| !seen[*next]) {
                seen[next] = true;
                came[next] = Some((at, k, back));
                open.push_back(next);
            }
        }
    }
    None
}

/// Which bodies hang together by these ties, the ground being the number
/// `bodies`: the number of its part for each, and for the ground last.
pub(crate) fn parts(ties: impl Iterator<Item = (usize, usize)>, bodies: usize) -> Vec<usize> {
    let mut part: Vec<usize> = (0..=bodies).collect();
    fn top(part: &mut [usize], mut at: usize) -> usize {
        while part[at] != at {
            part[at] = part[part[at]];
            at = part[at];
        }
        at
    }
    for (a, b) in ties {
        let (a, b) = (top(&mut part, a), top(&mut part, b));
        part[a.min(b)] = a.max(b);
    }
    (0..=bodies).map(|at| top(&mut part, at)).collect()
}

/// The smallest loops: for every link the shortest way round that uses it.
pub(crate) fn loops(links: &[Link], bodies: usize, used: &[usize], loose: f64) -> Vec<Closed> {
    let mut known: BTreeSet<Vec<usize>> = BTreeSet::new();
    let mut out = Vec::new();
    for (k, link) in links.iter().enumerate() {
        let (a, b) = ends(link, bodies);
        if a == b {
            continue;
        }
        let Some(back) = way(links, bodies, b, a, k) else { continue };
        let round: Vec<(usize, bool)> = std::iter::once((k, false)).chain(back).collect();
        let mut name: Vec<usize> = round.iter().map(|(link, _)| *link).collect();
        name.sort_unstable();
        if known.insert(name) {
            out.push(close(links, round, used, loose));
        }
    }
    out
}

fn close(links: &[Link], round: Vec<(usize, bool)>, used: &[usize], loose: f64) -> Closed {
    let middle = round.iter().fold(Vec3::ZERO, |sum, (k, _)| sum + links[*k].centre) / round.len() as f64;
    let mut total = Motion::NONE;
    let mut expected: Cov6 = NO_COV;
    for (k, back) in &round {
        let link = &links[*k];
        total = total.after(&if *back { link.motion.inverse() } else { link.motion });
        let there = carried(&link.covariance, middle - link.centre);
        for (row, more) in expected.iter_mut().zip(there) {
            for (value, more) in row.iter_mut().zip(more) {
                *value += more;
            }
        }
    }
    let (shift, turn) = total.at(middle);
    let all = [shift.x, shift.y, shift.z, turn.x, turn.y, turn.z];
    let d: Vec<f64> = used.iter().map(|&i| all[i]).collect();
    let cov: Vec<Vec<f64>> = used.iter().map(|&i| used.iter().map(|&j| expected[i][j]).collect()).collect();
    let ratio = cholesky_solve(&cov, &d)
        .map_or(0.0, |x| (x.iter().zip(&d).map(|(a, b)| a * b).sum::<f64>().max(0.0) / d.len() as f64).sqrt());
    // Only what all its links hold can close.
    let block = Mat3::new(std::array::from_fn(|k| expected[k / 3][k % 3]));
    let (values, vectors) = sym3_eigen(&block);
    let mut held = shift;
    for (k, _) in values.iter().enumerate().filter(|(_, v)| v.max(0.0).sqrt() > loose) {
        let direction = Vec3::new(vectors.m[k], vectors.m[3 + k], vectors.m[6 + k]);
        held -= direction * direction.dot(shift);
    }
    let loose = values.iter().any(|v| v.max(0.0).sqrt() > loose);
    Closed { links: round, shift: held, loose, turn, ratio }
}
