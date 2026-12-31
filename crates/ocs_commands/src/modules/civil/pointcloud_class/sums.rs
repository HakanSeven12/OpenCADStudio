//! What a plane fit needs of a group of points, kept for each node of the
//! tree, so that a plane through all points within a radius does not take a
//! look at each of them.

use super::plane::{plane_of, Plane};
use super::tree::{plan, Node, Tree};

/// Rounding, not a distance of a job: how close to a limit a node is still
/// looked into instead of being left out or taken whole.
const HAIR: f64 = 1e-9;

/// How large a node may be, as a share of the radius and of the thickness of
/// the slab, to be in or out as a whole by its middle where the edge cuts it.
/// A leaf is always looked into, so only a cloud with more points in so small
/// a place than a leaf holds has such nodes; without it the time of a fit
/// would grow with the density.
const FINE: f64 = 0.1;

fn is_fine(node: &Node, radius: f64, slab: Option<&Slab>) -> bool {
    let size = |k: usize| node.max[k] - node.min[k];
    size(0).max(size(1)) <= radius * FINE
        && slab.is_none_or(|slab| (0..3).map(|k| size(k) * slab.plane.normal[k].abs()).sum::<f64>() <= 2.0 * slab.most * FINE)
}

/// Count, middle and scatter of the points of a node that count.
#[derive(Clone, Copy, Debug, Default)]
struct Sum {
    count: f64,
    mean: [f64; 3],
    /// ee, en, eh, nn, nh, hh, about the middle.
    scatter: [f64; 6],
}

fn products(d: &[f64; 3]) -> [f64; 6] {
    [d[0] * d[0], d[0] * d[1], d[0] * d[2], d[1] * d[1], d[1] * d[2], d[2] * d[2]]
}

fn less(a: &[f64; 3], b: &[f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl Sum {
    fn add(&mut self, other: &Sum) {
        if other.count == 0.0 {
            return;
        }
        let count = self.count + other.count;
        let d = less(&other.mean, &self.mean);
        let share = other.count / count;
        let cross = products(&d);
        for ((own, theirs), cross) in self.scatter.iter_mut().zip(&other.scatter).zip(&cross) {
            *own += theirs + cross * self.count * share;
        }
        for (mean, d) in self.mean.iter_mut().zip(&d) {
            *mean += d * share;
        }
        self.count = count;
    }
}

/// A slab around a plane: the points no farther from it than `most`.
#[derive(Clone, Copy, Debug)]
pub struct Slab {
    pub plane: Plane,
    pub most: f64,
}

impl Slab {
    pub fn holds(&self, at: &[f64; 3]) -> bool {
        self.plane.distance(at) <= self.most
    }

    /// Whether the slab holds none (false) or all (true) of a box; none when
    /// it may cut it.
    pub fn takes(&self, node: &Node) -> Option<bool> {
        let (mut middle, mut reach) = (0.0, 0.0);
        for k in 0..3 {
            let n = self.plane.normal[k];
            middle += ((node.min[k] + node.max[k]) / 2.0 - self.plane.origin[k]) * n;
            reach += (node.max[k] - node.min[k]) / 2.0 * n.abs();
        }
        let middle = f64::abs(middle);
        if middle - reach > self.most + HAIR {
            Some(false)
        } else if middle + reach < self.most - HAIR {
            Some(true)
        } else {
            None
        }
    }
}

/// The points that count, with their sums for each node.
pub struct Sums<'a> {
    tree: &'a Tree,
    /// What the middles are counted from, so that the numbers stay small.
    base: [f64; 3],
    counts: Vec<bool>,
    nodes: Vec<Sum>,
}

impl<'a> Sums<'a> {
    /// Over the points that count, by their place in the tree.
    pub fn new(tree: &'a Tree, counts: Vec<bool>) -> Self {
        let base = tree.nodes.first().map_or([0.0; 3], |root| root.min);
        let mut nodes = vec![Sum::default(); tree.nodes.len()];
        for id in (0..nodes.len()).rev() {
            let mut sum = Sum::default();
            match tree.halves(id) {
                Some((left, right)) => {
                    sum = nodes[left];
                    sum.add(&nodes[right]);
                }
                None => {
                    for k in tree.nodes[id].range() {
                        if counts[k] {
                            sum.add(&Sum { count: 1.0, mean: less(&tree.spots[k].at, &base), scatter: [0.0; 6] });
                        }
                    }
                }
            }
            nodes[id] = sum;
        }
        Self { tree, base, counts, nodes }
    }

    pub fn counts(&self) -> &[bool] {
        &self.counts
    }

    pub fn into_counts(self) -> Vec<bool> {
        self.counts
    }

    /// One more point that counts.
    pub fn take(&mut self, place: usize) {
        if std::mem::replace(&mut self.counts[place], true) {
            return;
        }
        let point = Sum { count: 1.0, mean: less(&self.tree.spots[place].at, &self.base), scatter: [0.0; 6] };
        let mut id = 0;
        loop {
            self.nodes[id].add(&point);
            let Some((left, right)) = self.tree.halves(id) else { return };
            id = if place < self.tree.nodes[right].start as usize { left } else { right };
        }
    }

    /// The points that count within `radius` of `at` in plan, inside the slab
    /// if there is one.
    pub fn near(&self, at: &[f64; 3], radius: f64, slab: Option<&Slab>) -> Near {
        let reach = radius * radius;
        let from = less(at, &self.base);
        let near = std::cell::Cell::new(Near::new(*at));
        self.tree.walk(
            |id, node| {
                let held = &self.nodes[id];
                if held.count == 0.0 || node.plan_from(at) > reach {
                    return false;
                }
                let mut inside = slab.map_or(Some(true), |slab| slab.takes(node));
                let mut whole = node.plan_to(at) <= reach;
                if (!whole || inside.is_none()) && inside != Some(false) && self.tree.halves(id).is_some() && is_fine(node, radius, slab) {
                    let middle = std::array::from_fn(|k| held.mean[k] + self.base[k]);
                    whole = plan(&middle, at) <= reach;
                    inside = Some(whole && slab.is_none_or(|slab| slab.holds(&middle)));
                }
                if inside == Some(true) && whole {
                    let mut all = near.get();
                    let d = less(&held.mean, &from);
                    let cross = products(&d);
                    all.count += held.count;
                    (0..3).for_each(|k| all.sum[k] += d[k] * held.count);
                    (0..6).for_each(|k| all.square[k] += held.scatter[k] + cross[k] * held.count);
                    near.set(all);
                    return false;
                }
                inside != Some(false)
            },
            |range| {
                let mut all = near.get();
                for k in range {
                    let spot = &self.tree.spots[k].at;
                    if self.counts[k] && plan(spot, at) <= reach && slab.is_none_or(|slab| slab.holds(spot)) {
                        all.add(spot);
                    }
                }
                near.set(all);
                false
            },
        );
        near.into_inner()
    }
}

/// The sums of the points near a place, counted from that place, so that the
/// numbers stay small.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    at: [f64; 3],
    count: f64,
    sum: [f64; 3],
    square: [f64; 6],
}

impl Near {
    fn new(at: [f64; 3]) -> Self {
        Self { at, count: 0.0, sum: [0.0; 3], square: [0.0; 6] }
    }

    pub fn count(&self) -> usize {
        self.count as usize
    }

    /// One more point.
    pub fn add(&mut self, spot: &[f64; 3]) {
        let d = less(spot, &self.at);
        let cross = products(&d);
        self.count += 1.0;
        (0..3).for_each(|k| self.sum[k] += d[k]);
        (0..6).for_each(|k| self.square[k] += cross[k]);
    }

    /// The plane through the points; none for fewer than three, or when they
    /// lie on one line.
    pub fn plane(&self) -> Option<Plane> {
        if self.count < 3.0 {
            return None;
        }
        let mean = self.sum.map(|v| v / self.count);
        let cross = products(&mean);
        let c: [f64; 6] = std::array::from_fn(|k| self.square[k] / self.count - cross[k]);
        let middle = std::array::from_fn(|k| mean[k] + self.at[k]);
        plane_of(middle, [[c[0], c[1], c[2]], [c[1], c[3], c[4]], [c[2], c[4], c[5]]], 0.0)
    }
}
