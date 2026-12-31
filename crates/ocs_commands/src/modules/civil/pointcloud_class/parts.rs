//! The parts a cloud falls into when near points hang together as long as
//! the height between them is no steeper than the ground may be.

use super::csf::SLOPE_SLACK;
use super::tree::{plan, Node, Tree};
use super::watch::Watch;
use std::sync::atomic::{AtomicUsize, Ordering};

/// From how many points on the two halves are worked side by side, and up to
/// how many are worked between two looks at the Cancel flag.
const BLOCK: usize = 1 << 14;

/// What is known of a node: nothing in it counts, it may be in more than one
/// part, or all of it is in one part.
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Empty,
    Mixed,
    /// The place of one of its points.
    One(u32),
}

/// When two points hang together.
#[derive(Clone, Copy)]
struct Link {
    radius: f64,
    slope: f64,
}

impl Link {
    fn joins(&self, a: &[f64; 3], b: &[f64; 3]) -> bool {
        let run = plan(a, b);
        run <= self.radius * self.radius && (a[2] - b[2]).abs() <= self.slope * run.sqrt() + SLOPE_SLACK
    }

    /// False when no point of one node can hang together with one of the other.
    fn can_join(&self, a: &Node, b: &Node) -> bool {
        let gap = |k: usize| (a.min[k] - b.max[k]).max(b.min[k] - a.max[k]).max(0.0);
        let far = |k: usize| (a.max[k] - b.min[k]).max(b.max[k] - a.min[k]);
        let least = gap(0) * gap(0) + gap(1) * gap(1);
        if least > self.radius * self.radius {
            return false;
        }
        let most = (far(0) * far(0) + far(1) * far(1)).sqrt().min(self.radius);
        // a hair of slack, so that rounding never leaves a pair out
        gap(2) <= self.slope * most * (1.0 + 1e-9) + 2.0 * SLOPE_SLACK
    }
}

/// The parts of the points `start..start + parent.len()` and the states of
/// the nodes from `first` on.
struct Work<'a> {
    parent: &'a mut [u32],
    size: &'a mut [u32],
    start: usize,
    states: &'a mut [State],
    first: usize,
}

impl Work<'_> {
    fn root(&mut self, point: usize) -> u32 {
        let mut k = point - self.start;
        loop {
            let up = self.parent[k] as usize - self.start;
            if up == k {
                return (k + self.start) as u32;
            }
            self.parent[k] = self.parent[up];
            k = self.parent[k] as usize - self.start;
        }
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a) as usize - self.start, self.root(b) as usize - self.start);
        if a == b {
            return;
        }
        let (small, large) = if self.size[a] < self.size[b] { (a, b) } else { (b, a) };
        self.parent[small] = (large + self.start) as u32;
        self.size[large] += self.size[small];
    }

    fn state(&self, id: usize) -> State {
        self.states[id - self.first]
    }

    /// The state of a node with two halves in these states.
    fn both(&mut self, a: State, b: State) -> State {
        match (a, b) {
            (State::Empty, other) | (other, State::Empty) => other,
            (State::One(a), State::One(b)) if self.root(a as usize) == self.root(b as usize) => State::One(a),
            _ => State::Mixed,
        }
    }
}

struct Parts<'a> {
    tree: &'a Tree,
    counts: &'a [bool],
    link: Link,
    watch: &'a Watch<'a>,
    done: AtomicUsize,
}

impl Parts<'_> {
    fn leaf_state(&self, work: &mut Work, id: usize) -> State {
        let mut state = State::Empty;
        for k in self.tree.nodes[id].range() {
            if self.counts[k] {
                state = work.both(state, State::One(k as u32));
            }
        }
        state
    }

    fn renew(&self, work: &mut Work, id: usize) {
        if work.state(id) != State::Mixed {
            return;
        }
        let state = match self.tree.halves(id) {
            Some((left, right)) => {
                let (a, b) = (work.state(left), work.state(right));
                work.both(a, b)
            }
            None => self.leaf_state(work, id),
        };
        work.states[id - work.first] = state;
    }

    /// Joins what hangs together inside a node.
    fn inside(&self, mut work: Work, id: usize) {
        let node = &self.tree.nodes[id];
        let Some((left, right)) = self.tree.halves(id) else {
            for a in node.range() {
                for b in a + 1..node.end as usize {
                    if self.counts[a] && self.counts[b] && self.link.joins(&self.tree.spots[a].at, &self.tree.spots[b].at) {
                        work.join(a, b);
                    }
                }
            }
            let state = self.leaf_state(&mut work, id);
            work.states[id - work.first] = state;
            return;
        };
        if node.count() >= BLOCK && self.watch.stopped() {
            return;
        }
        {
            let middle = self.tree.nodes[right].start as usize - work.start;
            let (parent, size, states) = (&mut *work.parent, &mut *work.size, &mut work.states[1..]);
            let (parent_a, parent_b) = parent.split_at_mut(middle);
            let (size_a, size_b) = size.split_at_mut(middle);
            let (states_a, states_b) = states.split_at_mut(right - left);
            let one = Work { parent: parent_a, size: size_a, start: work.start, states: states_a, first: left };
            let other = Work { parent: parent_b, size: size_b, start: work.start + middle, states: states_b, first: right };
            if node.count() >= BLOCK {
                rayon::join(|| self.inside(one, left), || self.inside(other, right));
            } else {
                self.inside(one, left);
                self.inside(other, right);
                if node.count() * 2 >= BLOCK {
                    let done = self.done.fetch_add(node.count(), Ordering::Relaxed) + node.count();
                    self.watch.at(done as f64 / self.tree.spots.len() as f64);
                }
            }
        }
        self.between(&mut work, left, right);
        self.renew(&mut work, id);
    }

    /// Joins what hangs together between two nodes.
    fn between(&self, work: &mut Work, a: usize, b: usize) {
        let (a_state, b_state) = (work.state(a), work.state(b));
        if a_state == State::Empty || b_state == State::Empty {
            return;
        }
        let (a_node, b_node) = (&self.tree.nodes[a], &self.tree.nodes[b]);
        if !self.link.can_join(a_node, b_node) {
            return;
        }
        // Both nodes whole and in one part: there is nothing more to find.
        if work.both(a_state, b_state) != State::Mixed {
            return;
        }
        let whole = a_state != State::Mixed && b_state != State::Mixed;
        let halves = if a_node.count() >= b_node.count() {
            self.tree.halves(a).map(|h| (h, b)).or(self.tree.halves(b).map(|h| (h, a)))
        } else {
            self.tree.halves(b).map(|h| (h, a)).or(self.tree.halves(a).map(|h| (h, b)))
        };
        if let Some(((left, right), other)) = halves {
            // The halves of a node in one part are in that part as well.
            if let State::One(point) = work.state(left - 1) {
                for half in [left, right] {
                    if work.state(half) == State::Mixed {
                        work.states[half - work.first] = State::One(point);
                    }
                }
            }
            self.between(work, left, other);
            self.between(work, right, other);
        } else {
            'pairs: for i in a_node.range() {
                for j in b_node.range() {
                    if self.counts[i] && self.counts[j] && self.link.joins(&self.tree.spots[i].at, &self.tree.spots[j].at) {
                        work.join(i, j);
                        if whole {
                            break 'pairs;
                        }
                    }
                }
            }
        }
        self.renew(work, a);
        self.renew(work, b);
    }
}

/// The part each point is in, both by their place in the tree: two points are
/// in the same part when they get the same number. Only the points that count
/// are looked at; the number of the others says nothing. None when the user
/// stopped the run.
pub fn parts(tree: &Tree, counts: &[bool], radius: f64, slope: f64, watch: &Watch) -> Option<Vec<u32>> {
    let points = tree.spots.len();
    if points == 0 {
        return Some(Vec::new());
    }
    let mut parent: Vec<u32> = (0..points as u32).collect();
    let mut size = vec![1u32; points];
    let mut states = vec![State::Mixed; tree.nodes.len()];
    let parts = Parts { tree, counts, link: Link { radius, slope }, watch, done: AtomicUsize::new(0) };
    parts.inside(Work { parent: &mut parent, size: &mut size, start: 0, states: &mut states, first: 0 }, 0);
    if watch.stopped() {
        return None;
    }
    drop(states);
    let mut work = Work { parent: &mut parent, size: &mut size, start: 0, states: &mut [], first: 0 };
    Some((0..points).map(|place| work.root(place)).collect())
}

/// The part with the most points, those that `stay` counted: true for its
/// points that stay, by their place in the tree. A point that does not stay
/// still ties its part together. Of two parts as large as each other it is the
/// one with the first point of the cloud. None when the user stopped the run.
pub fn largest(tree: &Tree, counts: &[bool], stay: impl Fn(usize) -> bool, radius: f64, slope: f64, watch: &Watch) -> Option<Vec<bool>> {
    let part = parts(tree, counts, radius, slope, watch)?;
    // how many points each part has and its first point of the cloud
    let mut ranks = vec![(0u32, std::cmp::Reverse(u32::MAX)); part.len()];
    for (place, root) in part.iter().enumerate().filter(|(place, _)| counts[*place] && stay(*place)) {
        let rank = &mut ranks[*root as usize];
        rank.0 += 1;
        rank.1 .0 = rank.1 .0.min(tree.spots[place].i);
    }
    let best = (0..part.len()).max_by_key(|&root| ranks[root]);
    Some((0..part.len()).map(|place| counts[place] && stay(place) && Some(part[place] as usize) == best).collect())
}
