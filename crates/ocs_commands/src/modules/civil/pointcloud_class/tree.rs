//! A tree over the points that answers what is near a place without looking
//! at every point there.
//!
//! The steps of a run ask for the nearest few points, for one point that is
//! lower, for the plane through all points within a radius. A grid answers
//! by going through every point within the radius, and a laser scan has
//! thousands of those. Here each node knows the box around its points, so a
//! whole node is left out, or taken as one, by a look at its box. The answers
//! are those of a look at every point.

use super::points::{Origin, Point};
use super::watch::Watch;

/// The most points a leaf holds. A step of the work, not a value of a job.
const LEAF: usize = 16;

/// From how many points on the two halves are built side by side.
const SIDE_BY_SIDE: usize = 1 << 14;

/// A point in the order of the tree.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// Easting, northing and height.
    pub at: [f64; 3],
    /// The place of the point in the cloud.
    pub i: u32,
}

/// A part of the points: those of `start..end` in the order of the tree.
/// The first half of a node is the node after it, the second is `right`.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub start: u32,
    pub end: u32,
    right: u32,
}

impl Node {
    pub fn range(&self) -> std::ops::Range<usize> {
        self.start as usize..self.end as usize
    }

    pub fn count(&self) -> usize {
        (self.end - self.start) as usize
    }

    /// The least the points of the node are away from `at` along an axis.
    #[inline]
    fn off(&self, at: &[f64; 3], axis: usize) -> f64 {
        (self.min[axis] - at[axis]).max(at[axis] - self.max[axis]).max(0.0)
    }

    /// The square of the least distance in plan.
    #[inline]
    pub fn plan_from(&self, at: &[f64; 3]) -> f64 {
        let (e, n) = (self.off(at, 0), self.off(at, 1));
        e * e + n * n
    }

    /// The square of the greatest distance in plan.
    #[inline]
    pub fn plan_to(&self, at: &[f64; 3]) -> f64 {
        let far = |axis: usize| (at[axis] - self.min[axis]).abs().max((self.max[axis] - at[axis]).abs());
        let (e, n) = (far(0), far(1));
        e * e + n * n
    }
}

/// The square of the distance in plan.
#[inline]
pub fn plan(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    let (de, dn) = (a[0] - b[0], a[1] - b[1]);
    de * de + dn * dn
}

/// The square of the distance in space.
#[inline]
pub fn space(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    let (de, dn, dh) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    de * de + dn * dn + dh * dh
}

/// The tree. Points without a number for a coordinate are not in it.
#[derive(Clone, Debug)]
pub struct Tree {
    pub spots: Vec<Spot>,
    pub nodes: Vec<Node>,
    /// Which of two points at the same distance is the nearer one: the one in
    /// the first cell of a grid of this size, then the first in the cloud.
    origin: Origin,
    cell: f64,
}

/// How many nodes `count` and `count + 1` points make.
fn nodes_of(count: usize) -> (usize, usize) {
    if count < LEAF {
        return (1, 1);
    }
    let (half, more) = nodes_of(count / 2);
    if count == LEAF {
        // 17 points: a node with halves of 8 and 9
        return (1, 1 + half + more);
    }
    if count.is_multiple_of(2) {
        (1 + 2 * half, 1 + half + more)
    } else {
        (1 + half + more, 1 + 2 * more)
    }
}

fn build(spots: &mut [Spot], nodes: &mut [Node], start: usize, id: usize) {
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for spot in spots.iter() {
        for k in 0..3 {
            min[k] = min[k].min(spot.at[k]);
            max[k] = max[k].max(spot.at[k]);
        }
    }
    let node = Node { min, max, start: start as u32, end: (start + spots.len()) as u32, right: 0 };
    let Some((first, rest)) = nodes.split_first_mut() else { return };
    *first = node;
    if spots.len() <= LEAF {
        return;
    }
    let widest = (0..3).fold(0, |best, k| if max[k] - min[k] > max[best] - min[best] { k } else { best });
    let half = spots.len() / 2;
    spots.select_nth_unstable_by(half, |a, b| a.at[widest].total_cmp(&b.at[widest]).then(a.i.cmp(&b.i)));
    let (left_spots, right_spots) = spots.split_at_mut(half);
    let left = nodes_of(half).0;
    first.right = (id + 1 + left) as u32;
    let (left_nodes, right_nodes) = rest.split_at_mut(left);
    let side = right_spots.len();
    let mut one = || build(left_spots, left_nodes, start, id + 1);
    let mut other = || build(right_spots, right_nodes, start + half, id + 1 + left);
    if side >= SIDE_BY_SIDE {
        rayon::join(one, other);
    } else {
        one();
        other();
    }
}

impl Tree {
    /// The tree over the points. `origin` and `cell` are the grid that says
    /// which of two points at the same distance comes first.
    pub fn build(points: &[Point], origin: Origin, cell: f64) -> Self {
        let mut spots: Vec<Spot> = points
            .iter()
            .enumerate()
            .filter(|(_, p)| p.e.is_finite() && p.n.is_finite() && p.h.is_finite())
            .map(|(i, p)| Spot { at: [p.e, p.n, p.h], i: i as u32 })
            .collect();
        let none = Node { min: [0.0; 3], max: [0.0; 3], start: 0, end: 0, right: 0 };
        let mut nodes = Vec::new();
        if !spots.is_empty() {
            nodes = vec![none; nodes_of(spots.len()).0];
            build(&mut spots, &mut nodes, 0, 0);
        }
        Self { spots, nodes, origin, cell }
    }

    /// The two halves of a node, or none for a leaf.
    #[inline]
    pub fn halves(&self, id: usize) -> Option<(usize, usize)> {
        match self.nodes[id].right {
            0 => None,
            right => Some((id + 1, right as usize)),
        }
    }

    /// Goes through the tree. `enter` says of a node whether its halves, or
    /// for a leaf its points, are looked at; `leaf` gets the places of the
    /// points of a leaf and ends the walk with true.
    #[inline]
    pub fn walk(&self, mut enter: impl FnMut(usize, &Node) -> bool, mut leaf: impl FnMut(std::ops::Range<usize>) -> bool) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        // one more open node for each level, and there are at most 32 levels
        let mut open = [0u32; 40];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let id = open[count] as usize;
            let node = &self.nodes[id];
            if !enter(id, node) {
                continue;
            }
            match self.halves(id) {
                Some((left, right)) => {
                    open[count] = right as u32;
                    open[count + 1] = left as u32;
                    count += 2;
                }
                None => {
                    if leaf(node.range()) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Which of two points at the same distance comes first.
    fn first_of(&self, a: &Spot, b: &Spot) -> std::cmp::Ordering {
        let cell = |s: &Spot| (((s.at[1] - self.origin.n) / self.cell).floor(), ((s.at[0] - self.origin.e) / self.cell).floor());
        let (a_cell, b_cell) = (cell(a), cell(b));
        a_cell.0.total_cmp(&b_cell.0).then(a_cell.1.total_cmp(&b_cell.1)).then(a.i.cmp(&b.i))
    }

    /// The `most` nearest points in space among those within `radius` in
    /// plan, the point at place `me` itself left out, nearest first: distance
    /// and place.
    pub fn nearest(&self, me: usize, radius: f64, most: usize, found: &mut Vec<(f64, u32)>) {
        found.clear();
        let Some(root) = self.nodes.first() else { return };
        let at = self.spots[me].at;
        let reach = radius * radius;
        let least = |node: &Node| {
            let (plan, up) = (node.plan_from(&at), node.off(&at, 2));
            if plan > reach { f64::INFINITY } else { (plan + up * up).sqrt() }
        };
        let mut open = [(0u32, 0.0f64); 40];
        open[0] = (0, least(root));
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let (id, away) = open[count];
            // at the same distance the point there may still come first
            if away == f64::INFINITY || (found.len() == most && away > found[most - 1].0) {
                continue;
            }
            if let Some((left, right)) = self.halves(id as usize) {
                let (l, r) = ((left as u32, least(&self.nodes[left])), (right as u32, least(&self.nodes[right])));
                let (near, far) = if l.1 <= r.1 { (l, r) } else { (r, l) };
                open[count] = far;
                open[count + 1] = near;
                count += 2;
                continue;
            }
            for k in self.nodes[id as usize].range() {
                let spot = &self.spots[k];
                if k == me || plan(&spot.at, &at) > reach {
                    continue;
                }
                let away = space(&spot.at, &at).sqrt();
                if found.len() == most {
                    let last = found[most - 1];
                    if away > last.0 || (away == last.0 && self.first_of(&self.spots[last.1 as usize], spot).is_lt()) {
                        continue;
                    }
                    found.pop();
                }
                let place = found.partition_point(|f| f.0 < away || (f.0 == away && self.first_of(&self.spots[f.1 as usize], spot).is_lt()));
                found.insert(place, (away, k as u32));
            }
        }
    }

    /// The point nearest to a place in plan, within `radius`, of the nodes and
    /// points that count. Of two as near as each other it is the first in the
    /// cloud.
    pub fn nearest_in_plan(&self, at: &[f64; 3], radius: f64, node_counts: impl Fn(usize) -> bool, counts: impl Fn(usize) -> bool) -> Option<usize> {
        let root = self.nodes.first()?;
        let mut best: (f64, Option<usize>) = (radius * radius, None);
        let mut open = [(0u32, 0.0f64); 40];
        open[0] = (0, root.plan_from(at));
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let (id, away) = open[count];
            if away > best.0 || !node_counts(id as usize) {
                continue;
            }
            if let Some((left, right)) = self.halves(id as usize) {
                let (l, r) = ((left as u32, self.nodes[left].plan_from(at)), (right as u32, self.nodes[right].plan_from(at)));
                let (near, far) = if l.1 <= r.1 { (l, r) } else { (r, l) };
                open[count] = far;
                open[count + 1] = near;
                count += 2;
                continue;
            }
            for k in self.nodes[id as usize].range().filter(|&k| counts(k)) {
                let away = plan(&self.spots[k].at, at);
                let nearer = match best.1 {
                    Some(held) => away < best.0 || (away == best.0 && self.spots[k].i < self.spots[held].i),
                    None => away <= best.0,
                };
                if nearer {
                    best = (away, Some(k));
                }
            }
        }
        best.1
    }

    /// True when `enough` points beside the one at place `me` are within
    /// `radius` in space.
    pub fn has_near(&self, me: usize, radius: f64, enough: usize) -> bool {
        let at = self.spots[me].at;
        let reach = radius * radius;
        let mut found = 0;
        enough == 0
            || self.walk(
                |_, node| {
                    let up = node.off(&at, 2);
                    node.plan_from(&at) + up * up <= reach
                },
                |range| {
                    found += range.filter(|&k| k != me && space(&self.spots[k].at, &at) <= reach).count();
                    found >= enough
                },
            )
    }

    /// The least value of each node: `value` of its points, infinite for a
    /// point that does not count.
    pub fn least(&self, value: impl Fn(usize) -> f64) -> Vec<f64> {
        let mut least = vec![f64::INFINITY; self.nodes.len()];
        for id in (0..self.nodes.len()).rev() {
            least[id] = match self.halves(id) {
                Some((left, right)) => least[left].min(least[right]),
                None => self.nodes[id].range().map(&value).fold(f64::INFINITY, f64::min),
            };
        }
        least
    }

    /// The place in the tree of each point of the cloud (`u32::MAX` for one
    /// that is not in it).
    pub fn places(&self, points: usize) -> Vec<u32> {
        let mut places = vec![u32::MAX; points];
        for (place, spot) in self.spots.iter().enumerate() {
            places[spot.i as usize] = place as u32;
        }
        places
    }

    /// `work` for each point of the tree, in the order of the tree, in which
    /// neighbours follow each other. None when the user stopped the run.
    pub fn each<T: Send, S>(&self, watch: &Watch, init: impl Fn() -> S + Sync + Send, work: impl Fn(&mut S, usize) -> T + Sync + Send) -> Option<Vec<T>> {
        super::watch::per_point(self.spots.len(), watch, init, work)
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::Rng;
    use super::*;

    #[test]
    fn every_number_of_points_makes_a_whole_tree() {
        let mut rng = Rng::new(3);
        for count in (0..200).chain([1000, 4097, 40_000]) {
            let points: Vec<Point> = (0..count).map(|_| Point::new(rng.between(0.0, 9.0), rng.between(0.0, 5.0), rng.between(0.0, 1.0))).collect();
            let tree = Tree::build(&points, Origin::new(0.0, 0.0), 1.0);
            let mut seen = vec![false; count];
            tree.walk(
                |id, node| {
                    if let Some((left, right)) = tree.halves(id) {
                        assert_eq!((tree.nodes[left].start, tree.nodes[right].end), (node.start, node.end));
                        assert_eq!(tree.nodes[left].end, tree.nodes[right].start);
                    }
                    for spot in &tree.spots[node.range()] {
                        assert!((0..3).all(|k| node.min[k] <= spot.at[k] && spot.at[k] <= node.max[k]));
                    }
                    true
                },
                |range| {
                    assert!(range.len() <= LEAF);
                    tree.spots[range].iter().for_each(|s| seen[s.i as usize] = true);
                    false
                },
            );
            assert!(seen.iter().all(|s| *s), "{count} points");
        }
    }
}
