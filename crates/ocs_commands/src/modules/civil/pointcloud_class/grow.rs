//! A flat group of points grown over its plane, from point to point as far
//! as they are near each other.

use super::sums::Slab;
use super::tree::{plan, Node, Tree};

/// The square of the least and of the greatest distance in plan between the
/// points of two nodes.
fn apart(a: &Node, b: &Node) -> (f64, f64) {
    let gap = |k: usize| (a.min[k] - b.max[k]).max(b.min[k] - a.max[k]).max(0.0);
    let far = |k: usize| (a.max[k] - b.min[k]).max(b.max[k] - a.min[k]);
    (gap(0) * gap(0) + gap(1) * gap(1), far(0) * far(0) + far(1) * far(1))
}

/// What one growth after the other works on.
pub struct Growth<'a> {
    tree: &'a Tree,
    candidates: &'a [bool],
    /// The square of the distance from one point to the next.
    reach: f64,
    /// How many candidates of each node are not in the group yet. The halves
    /// of a node that was taken whole are not kept up to date: nothing looks
    /// into it any more.
    left: Vec<u32>,
    /// The nodes points were taken from, and how many, to put them back.
    taken: Vec<(u32, u32)>,
    inside: Vec<bool>,
    /// The number of the growth in which nothing in the slab was left of a
    /// node, so that the leaves beside it do not look into it again.
    done: Vec<u32>,
    round: u32,
    /// The leaves that gained points, whose neighbours are still to be found.
    open: Vec<u32>,
    is_open: Vec<bool>,
    /// The places of the points of the group.
    group: Vec<u32>,
}

impl<'a> Growth<'a> {
    pub fn new(tree: &'a Tree, candidates: &'a [bool], radius: f64) -> Self {
        let mut left = vec![0u32; tree.nodes.len()];
        for id in (0..left.len()).rev() {
            left[id] = match tree.halves(id) {
                Some((a, b)) => left[a] + left[b],
                None => tree.nodes[id].range().filter(|&k| candidates[k]).count() as u32,
            };
        }
        Self {
            tree,
            candidates,
            reach: radius * radius,
            left,
            taken: Vec::new(),
            inside: vec![false; tree.spots.len()],
            done: vec![0; tree.nodes.len()],
            round: 0,
            open: Vec::new(),
            is_open: vec![false; tree.nodes.len()],
            group: Vec::new(),
        }
    }

    /// Starts a group with the candidates near `at` in the slab `first`.
    pub fn start(&mut self, at: &[f64; 3], first: &Slab) {
        let mut fresh = Vec::new();
        self.tree.walk(
            |id, node| self.left[id] > 0 && node.plan_from(at) <= self.reach && first.takes(node) != Some(false),
            |range| {
                let near = |k: &usize| {
                    let spot = &self.tree.spots[*k].at;
                    self.candidates[*k] && plan(spot, at) <= self.reach && first.holds(spot)
                };
                fresh.extend(range.filter(near).map(|k| k as u32));
                false
            },
        );
        self.take(&fresh);
    }

    /// Grows the group over all candidates in the slab `over`: the places of
    /// its points. `clear` has to follow.
    pub fn over(&mut self, over: &Slab) -> &[u32] {
        let (mut fresh, mut whole, mut empty) = (Vec::new(), Vec::new(), Vec::new());
        let looked = std::cell::Cell::new(0);
        self.round += 1;
        while let Some(leaf) = self.open.pop() {
            self.is_open[leaf as usize] = false;
            fresh.clear();
            whole.clear();
            empty.clear();
            let from = &self.tree.nodes[leaf as usize];
            self.tree.walk(
                |id, node| {
                    if self.left[id] == 0 || self.done[id] == self.round {
                        return false;
                    }
                    looked.set(id);
                    let (least, most) = apart(from, node);
                    if least > self.reach {
                        return false;
                    }
                    match over.takes(node) {
                        Some(false) => false,
                        Some(true) if most <= self.reach => {
                            whole.push(id);
                            false
                        }
                        _ => true,
                    }
                },
                |range| {
                    let mut more = false;
                    for k in range {
                        let spot = &self.tree.spots[k].at;
                        if self.candidates[k] && !self.inside[k] && over.holds(spot) {
                            if from.range().any(|a| self.inside[a] && plan(&self.tree.spots[a].at, spot) <= self.reach) {
                                fresh.push(k as u32);
                            } else {
                                more = true;
                            }
                        }
                    }
                    if !more {
                        empty.push(looked.get());
                    }
                    false
                },
            );
            self.take(&fresh);
            for &id in &whole {
                self.take_whole(id);
            }
            for &id in &empty {
                self.finish(id, over);
            }
        }
        &self.group
    }

    /// Nothing in the slab is left of this leaf, and so of those above it
    /// whose other half has nothing left either.
    fn finish(&mut self, leaf: usize, over: &Slab) {
        self.done[leaf] = self.round;
        let mut path = Vec::with_capacity(48);
        let mut at = 0;
        while at != leaf {
            path.push(at);
            let Some((left, right)) = self.tree.halves(at) else { return };
            at = if leaf < right { left } else { right };
        }
        for id in path.into_iter().rev() {
            let Some((left, right)) = self.tree.halves(id) else { return };
            let nothing = |half: usize| {
                self.left[half] == 0 || self.done[half] == self.round || over.takes(&self.tree.nodes[half]) == Some(false)
            };
            if !nothing(left) || !nothing(right) {
                return;
            }
            self.done[id] = self.round;
        }
    }

    /// Takes points, those of one leaf after each other.
    fn take(&mut self, mut places: &[u32]) {
        while let Some(&first) = places.first() {
            let leaf = self.leaf_of(first as usize);
            let end = self.tree.nodes[leaf].end;
            let count = places.iter().take_while(|&&k| k < end).count();
            for &k in &places[..count] {
                self.inside[k as usize] = true;
                self.group.push(k);
            }
            self.count(leaf, count as u32);
            self.open(leaf);
            places = &places[count..];
        }
    }

    /// Takes every candidate of a node.
    fn take_whole(&mut self, id: usize) {
        for k in self.tree.nodes[id].range() {
            if self.candidates[k] && !self.inside[k] {
                self.inside[k] = true;
                self.group.push(k as u32);
            }
        }
        self.count(id, self.left[id]);
        let (mut leaf, end) = (id, self.tree.nodes[id].end);
        while leaf < self.tree.nodes.len() && self.tree.nodes[leaf].start < end {
            if self.tree.halves(leaf).is_none() {
                self.open(leaf);
            }
            leaf += 1;
        }
    }

    fn open(&mut self, leaf: usize) {
        if !std::mem::replace(&mut self.is_open[leaf], true) {
            self.open.push(leaf as u32);
        }
    }

    /// Takes so many points off what is left of a node and of those above it.
    fn count(&mut self, id: usize, taken: u32) {
        self.taken.push((id as u32, taken));
        self.above(id, |left| *left -= taken);
    }

    fn above(&mut self, id: usize, change: impl Fn(&mut u32)) {
        let mut at = 0;
        loop {
            change(&mut self.left[at]);
            if at == id {
                return;
            }
            let Some((left, right)) = self.tree.halves(at) else { return };
            at = if id < right { left } else { right };
        }
    }

    fn leaf_of(&self, place: usize) -> usize {
        let mut at = 0;
        while let Some((left, right)) = self.tree.halves(at) {
            at = if place < self.tree.nodes[right].start as usize { left } else { right };
        }
        at
    }

    /// True when a node has candidates that are in no group.
    pub fn has_any(&self, id: usize) -> bool {
        self.left[id] > 0
    }

    /// Puts the points of the group back.
    pub fn clear(&mut self) {
        while let Some((id, taken)) = self.taken.pop() {
            self.above(id as usize, |left| *left += taken);
        }
        for k in self.group.drain(..) {
            self.inside[k as usize] = false;
        }
    }
}
