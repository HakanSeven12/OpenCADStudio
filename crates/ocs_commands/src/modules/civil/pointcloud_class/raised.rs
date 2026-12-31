//! What stands on steep sides all round: a roof, not the ground.
//!
//! The points of a wall hang together sideways, however steep the wall is,
//! and so they tie a roof to the ground. Without the points above a steep
//! side a roof is a part of its own again. So is the ground behind a
//! retaining wall, and that has to stay: most of its rim goes up to other
//! ground or is cut by the edge of the cloud, while a roof falls away along
//! most of its rim.
//!
//! Ground with walls all round and no way up has the shape of a roof, and no
//! point says which of the two it is. It is taken for a roof, as there are
//! far more of those, and each such patch is named so that it can be looked
//! at.

use super::csf::ClothSettings;
use super::parts;
use super::tree::{plan, Tree};
use super::watch::{per_point, Watch};
use std::collections::{HashMap, HashSet};

/// A patch that stands on steep sides, as it is named after a run. Lengths
/// and places are those of the cloud.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// The middle, easting and northing.
    pub middle: [f64; 2],
    /// How far it goes along the easting and the northing.
    pub size: [f64; 2],
    /// How high it stands above what is beside it.
    pub height: f64,
    /// It was left out of the ground. Else it stayed ground, only because too
    /// much of its rim is the edge of the cloud.
    pub out: bool,
}

/// What stands on steep sides in a cloud.
#[derive(Default)]
pub struct Raised {
    /// The number of the patch each point left out of the ground is in, by
    /// its place in the tree; `NONE` for the points that stay.
    pub patch: Vec<u32>,
    pub patches: Vec<Patch>,
}

/// Nodes in plan over the whole cloud, on which the rims are measured.
struct Grid {
    base: [f64; 2],
    cell: f64,
    cols: usize,
    rows: usize,
}

impl Grid {
    fn over(tree: &Tree, cell: f64) -> Self {
        let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for spot in &tree.spots {
            for k in 0..2 {
                min[k] = min[k].min(spot.at[k]);
                max[k] = max[k].max(spot.at[k]);
            }
        }
        let [cols, rows] = [0, 1].map(|k| ((max[k] - min[k]).max(0.0) / cell).ceil() as usize + 1);
        Self { base: min, cell, cols, rows }
    }

    fn at(&self, node: usize) -> [f64; 3] {
        [self.base[0] + (node % self.cols) as f64 * self.cell, self.base[1] + (node / self.cols) as f64 * self.cell, 0.0]
    }

    /// The nodes beside a node; None for a side on the edge of the grid.
    fn beside(&self, node: usize) -> [Option<usize>; 4] {
        let (i, j) = (node % self.cols, node / self.cols);
        [
            (i > 0).then(|| node - 1),
            (i + 1 < self.cols).then(|| node + 1),
            (j > 0).then(|| node - self.cols),
            (j + 1 < self.rows).then(|| node + self.cols),
        ]
    }
}

/// No point, or no patch.
pub const NONE: u32 = u32::MAX;

/// Finds what stands on steep sides, higher than the height where a building
/// starts, among the points `held`. None when the user stopped the run.
pub fn find(tree: &Tree, held: &[bool], settings: &ClothSettings, watch: &Watch) -> Option<Raised> {
    let (slope, support, reach) = (settings.max_slope.get(), settings.support_radius.get(), settings.search_radius.get());
    let limit = settings.threshold.get();
    let beside = |a: &[f64; 3], b: &[f64; 3]| plan(a, b) <= support * support;
    let nothing = || Raised { patch: vec![NONE; held.len()], patches: Vec::new() };

    // The points above a steep side: a wall, and the rim of a roof.
    let lowest = tree.least(|k| if held[k] { tree.spots[k].at[2] } else { f64::INFINITY });
    let steep = tree.each(&watch.part(0.0, 0.3), || (), |(), me| {
        let at = &tree.spots[me].at;
        let falls = |run: f64, low: f64| run <= support * support && at[2] - low > limit + slope * run.sqrt();
        held[me]
            && tree.walk(
                |id, node| falls(node.plan_from(at), lowest[id]),
                |mut range| range.any(|k| held[k] && falls(plan(&tree.spots[k].at, at), tree.spots[k].at[2])),
            )
    })?;
    if !steep.contains(&true) {
        return Some(nothing());
    }
    let rest: Vec<bool> = held.iter().zip(&steep).map(|(held, steep)| *held && !steep).collect();
    let part = parts::parts(tree, &rest, reach, slope, &watch.part(0.3, 0.7))?;

    // The nearest point of each node. The strip without the steep points is as
    // wide as the support radius, so two nodes make one across it.
    let grid = Grid::over(tree, support / 2.0);
    let around = reach.max(support);
    let lowest = tree.least(|k| if rest[k] { tree.spots[k].at[2] } else { f64::INFINITY });
    let nodes = per_point(grid.cols * grid.rows, &watch.part(0.7, 0.85), || (), |(), node| {
        let near = tree.nearest_in_plan(&grid.at(node), around, |id| lowest[id] < f64::INFINITY, |k| rest[k]);
        near.map_or(NONE, |k| k as u32)
    })?;
    // A side falls away when the foot is near the top, over the strip and a
    // node on either side. That of a steep bank is farther off.
    let near = reach.max(2.0 * support);
    let side = |here: u32, other: u32| {
        let (top, foot) = (&tree.spots[here as usize].at, &tree.spots[other as usize].at);
        let (part, other) = (part[here as usize], part[other as usize]);
        let mut fall = None;
        if other != part && top[2] > foot[2] && plan(top, foot) <= near * near {
            // The nearest point may be on the lowest bit of the wall, so the
            // height is that over the lowest point beside it.
            let low = std::cell::Cell::new(foot[2]);
            tree.walk(
                |id, node| node.plan_from(foot) <= support * support && lowest[id] < low.get(),
                |range| {
                    range.filter(|&k| rest[k] && beside(&tree.spots[k].at, foot)).for_each(|k| low.set(low.get().min(tree.spots[k].at[2])));
                    false
                },
            );
            fall = Some(top[2] - low.get()).filter(|fall| *fall > settings.object_height.get());
        }
        Side { part, other, fall, lower: top[2] <= foot[2] }
    };
    let (sides, open) = sides(&nodes, &grid, side);
    drop(nodes);
    let mut found = raised_parts(&sides, &open);
    // The largest part that stayed is the ground itself, not a patch on it.
    let mut points = vec![0u32; part.len()];
    (0..part.len()).filter(|&k| rest[k]).for_each(|k| points[part[k] as usize] += 1);
    let ground = (0..part.len()).max_by_key(|&root| points[root]);
    found.retain(|rim| rim.out || Some(rim.part as usize) != ground);
    // One or two points have no area: a bit of a steep bank, not a roof.
    found.retain(|rim| points[rim.part as usize] >= 3);
    if found.is_empty() {
        return Some(nothing());
    }

    // The steep sides of what is left out go with it. A wall scanned from
    // inside as well has a strip on both sides of it that is as wide as the
    // support radius, so the roof is looked for over twice that.
    let number: HashMap<u32, u32> = found.iter().enumerate().map(|(k, rim)| (rim.part, k as u32)).collect();
    let top = |k: usize| rest[k] && number.get(&part[k]).is_some_and(|&n| found[n as usize].out);
    let some = tree.least(|k| if top(k) { 0.0 } else { f64::INFINITY });
    let mut patch = tree.each(&watch.part(0.85, 1.0), || (), |(), me| {
        if rest[me] {
            return number.get(&part[me]).copied().unwrap_or(NONE);
        }
        let near = steep[me].then(|| tree.nearest_in_plan(&tree.spots[me].at, 2.0 * support, |id| some[id] == 0.0, top)).flatten();
        near.map_or(NONE, |k| number[&part[k]])
    })?;

    let mut boxes = vec![[f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]; found.len()];
    for (spot, patch) in tree.spots.iter().zip(&mut patch).filter(|(_, patch)| **patch != NONE) {
        let id = *patch as usize;
        for k in 0..2 {
            boxes[id][k] = boxes[id][k].min(spot.at[k]);
            boxes[id][k + 2] = boxes[id][k + 2].max(spot.at[k]);
        }
        if !found[id].out {
            *patch = NONE;
        }
    }
    let patches = found
        .iter()
        .zip(boxes)
        .map(|(rim, [e0, n0, e1, n1])| Patch { middle: [(e0 + e1) / 2.0, (n0 + n1) / 2.0], size: [e1 - e0, n1 - n0], height: rim.height, out: rim.out })
        .collect();
    Some(Raised { patch, patches })
}

/// A side between two parts, seen from one of them.
struct Side {
    part: u32,
    other: u32,
    /// How far the part falls away here, when it does so steeply.
    fall: Option<f64>,
    /// The other part is the higher one.
    lower: bool,
}

/// The sides between the parts, and how many sides of each part are the edge
/// of the cloud.
fn sides(nodes: &[u32], grid: &Grid, side: impl Fn(u32, u32) -> Side) -> (Vec<Side>, HashMap<u32, usize>) {
    let outside = outside(nodes, grid);
    let mut open: HashMap<u32, usize> = HashMap::new();
    let mut sides = Vec::new();
    for (node, &here) in nodes.iter().enumerate().filter(|(_, here)| **here != NONE) {
        for beside in grid.beside(node) {
            match beside {
                Some(other) if nodes[other] != NONE => {
                    if nodes[other] != here {
                        sides.extend(Some(side(here, nodes[other])).filter(|side| side.other != side.part));
                    }
                }
                Some(other) if !outside[other] => {}
                _ => *open.entry(side(here, here).part).or_default() += 1,
            }
        }
    }
    (sides, open)
}

/// The rim of a part that stands on steep sides.
struct Rim {
    part: u32,
    height: f64,
    out: bool,
}

/// The parts that fall away along more than half of their rim, and those that
/// would without the edge of the cloud. In the order of their numbers.
fn raised_parts(sides: &[Side], open: &HashMap<u32, usize>) -> Vec<Rim> {
    // A low roof beside a high one: the side up to a part that is a roof
    // already says nothing. So it goes on until no more are found.
    let mut out: HashSet<u32> = HashSet::new();
    let mut found = Vec::new();
    loop {
        // all sides of each part, those that fall away, and how far
        let mut rims: HashMap<u32, (usize, usize, f64)> = HashMap::new();
        for side in sides {
            if out.contains(&side.part) || (side.lower && out.contains(&side.other)) {
                continue;
            }
            let (all, falling, sum) = rims.entry(side.part).or_default();
            *all += 1;
            *falling += usize::from(side.fall.is_some());
            *sum += side.fall.unwrap_or(0.0);
        }
        let edge = |part: &u32| open.get(part).copied().unwrap_or(0);
        rims.retain(|_, (all, falling, _)| *falling * 2 > *all);
        let before = found.len();
        for (&part, &(all, falling, sum)) in &rims {
            if falling * 2 > all + edge(&part) {
                out.insert(part);
                found.push(Rim { part, height: sum / falling as f64, out: true });
            }
        }
        if found.len() == before {
            found.extend(rims.into_iter().map(|(part, (_, falling, sum))| Rim { part, height: sum / falling as f64, out: false }));
            found.sort_by_key(|rim| rim.part);
            return found;
        }
    }
}

/// The nodes without a point from which the edge of the grid is reached
/// over others without one: outside the cloud, not a hole in it.
fn outside(nodes: &[u32], grid: &Grid) -> Vec<bool> {
    let mut outside = vec![false; nodes.len()];
    let mut next: Vec<usize> = (0..nodes.len()).filter(|&node| nodes[node] == NONE && grid.beside(node).contains(&None)).collect();
    next.iter().for_each(|&node| outside[node] = true);
    while let Some(node) = next.pop() {
        for other in grid.beside(node).into_iter().flatten() {
            if nodes[other] == NONE && !std::mem::replace(&mut outside[other], true) {
                next.push(other);
            }
        }
    }
    outside
}
