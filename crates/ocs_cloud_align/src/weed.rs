//! Weeds a cloud: takes out points until none is closer to another than a
//! spacing the user typed. What stays are points of the cloud, never means of
//! them, and nothing is moved.
//!
//! The distance is the real one between two points. One point for each cell of
//! a grid ([`crate::cloud::thin_indices`]) is simpler, but the points of two
//! cells side by side can lie almost on each other, so the spacing is not held.
//!
//! Points are taken in the order of the cloud: one stays when no point that
//! stays already is closer than the spacing. So nothing is thinned more than it
//! has to be: near every point taken out there is one that stays.
//!
//! Where the cloud is not flat a second, finer spacing can hold, so that edges
//! stay sharp. How flat it is comes from the same patches as the normals, over
//! places evenly apart, so that a dense scan and a thin one are judged alike.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::cloud::KdTree;
use crate::math::Vec3;
use crate::watch::Watch;

/// What is done with a point, as its class says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// It is not in the new cloud.
    LeftOut,
    /// The coarse spacing everywhere.
    Coarse,
    /// The spacing of edges everywhere.
    Fine,
    /// The coarse spacing where it is flat, down to that of edges where not.
    Edges,
}

/// How edges are kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeOptions {
    /// The spacing at an edge, finer than the other one.
    pub spacing: f64,
    /// How far around a point is looked to see how flat it is there.
    pub radius: f64,
    /// Up to this thickness, as a share of its width, a place is flat. From
    /// twice this on it has the full spacing of edges.
    pub flat: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeedOptions {
    pub spacing: f64,
    pub edges: Option<EdgeOptions>,
}

/// What stays, and the numbers of it. Lengths are those of the points.
#[derive(Clone, Debug, PartialEq)]
pub struct Weeded {
    /// The places of the points that stay, in the order of the cloud.
    pub kept: Vec<u32>,
    /// How many of them have a finer spacing because it is not flat there.
    pub at_edges: usize,
    /// The share of the cloud, by area and of what was looked at for edges,
    /// that is not flat.
    pub not_flat: f64,
    /// The points that a rule left out.
    pub left_out: usize,
    /// The smallest distance between two points that stay; none when no two
    /// are within twice the spacing.
    pub closest: Option<f64>,
    /// The distance to the nearest neighbour that half of the points have; none
    /// when more than half have none within twice the spacing.
    pub typical: Option<f64>,
    /// How many points there are on a unit of area, before and after: the
    /// middle one of many places spread over the cloud.
    pub density: Option<(f64, f64)>,
}

/// A fast mix of the bits of a cell: the keys are our own, not an attacker's.
#[derive(Default)]
struct CellHasher(u64);

impl Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u64(u64::from(*b)));
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_i32(&mut self, v: i32) {
        self.write_u64(v as u32 as u64);
    }
}

type Cells = HashMap<(i32, i32, i32), u32, BuildHasherDefault<CellHasher>>;

const NONE: u32 = u32::MAX;

/// Points in cubes, a layer of them for each doubling of the spacing: a point
/// is in the first layer whose cubes are not smaller than its own spacing. So a
/// cube has few points in every layer, and what is near is in the cubes beside.
struct Grid {
    /// The edge of the cubes of each layer, the finest first.
    sizes: Vec<f64>,
    layers: Vec<Cells>,
    /// The points, each with its spacing and the next one in its cube.
    points: Vec<(Vec3, f64, u32)>,
}

impl Grid {
    fn new(finest: f64, coarsest: f64) -> Grid {
        let mut sizes = vec![coarsest];
        while sizes[sizes.len() - 1] / 2.0 >= finest {
            sizes.push(sizes[sizes.len() - 1] / 2.0);
        }
        sizes.reverse();
        let layers = sizes.iter().map(|_| Cells::default()).collect();
        Grid { sizes, layers, points: Vec::new() }
    }

    fn cell(p: Vec3, size: f64) -> [i32; 3] {
        [p.x, p.y, p.z].map(|v| (v / size).floor() as i32)
    }

    fn put(&mut self, p: Vec3, spacing: f64) {
        let last = self.sizes.len() - 1;
        let layer = self.sizes.iter().position(|s| *s >= spacing).unwrap_or(last);
        let [x, y, z] = Grid::cell(p, self.sizes[layer]);
        let here = self.points.len() as u32;
        let head = self.layers[layer].entry((x, y, z)).or_insert(NONE);
        self.points.push((p, spacing, *head));
        *head = here;
    }

    /// Whether a point of this spacing has one too close: closer than the finer
    /// spacing of the two.
    fn taken(&self, p: Vec3, spacing: f64) -> bool {
        self.sizes.iter().zip(&self.layers).any(|(size, cells)| {
            if cells.is_empty() {
                return false;
            }
            let look = |c: [i32; 3]| {
                let mut next = cells.get(&(c[0], c[1], c[2])).copied().unwrap_or(NONE);
                while next != NONE {
                    let (q, other, after) = self.points[next as usize];
                    let least = other.min(spacing);
                    if (q - p).norm2() < least * least {
                        return true;
                    }
                    next = after;
                }
                false
            };
            // most points go because of one in their own cube
            let home = Grid::cell(p, *size);
            if look(home) {
                return true;
            }
            let reach = size.min(spacing);
            let to_side = |by: f64| Grid::cell(Vec3::new(p.x + by, p.y + by, p.z + by), *size);
            let (from, to) = (to_side(-reach), to_side(reach));
            let cubes = (from[0]..=to[0]).flat_map(|x| (from[1]..=to[1]).flat_map(move |y| (from[2]..=to[2]).map(move |z| [x, y, z])));
            cubes.into_iter().any(|c| c != home && look(c))
        })
    }
}

/// The points in square tiles of the plan. Tiles that do not touch can be
/// worked at the same time, and the answer does not depend on how many threads
/// there are.
struct Tiles {
    low: [f64; 2],
    side: f64,
    columns: usize,
    rows: usize,
    starts: Vec<usize>,
    /// The points of the tiles one after the other, each tile in the order of
    /// the cloud.
    order: Vec<u32>,
}

/// About how many points a tile gets, when they are spread evenly.
const TILE: f64 = 20_000.0;

/// How many tiles there are at most.
const MOST_TILES: f64 = 4e6;

impl Tiles {
    /// `reach` is how far one point has to do with another. None when the user
    /// stopped it.
    fn new(count: usize, point: &(impl Fn(usize) -> Option<Vec3> + Sync), reach: f64, watch: &Watch<'_>) -> Option<Tiles> {
        let none = ([f64::MAX; 2], [f64::MIN; 2], 0usize);
        let join = |a: ([f64; 2], [f64; 2], usize), b: ([f64; 2], [f64; 2], usize)| {
            let low = [a.0[0].min(b.0[0]), a.0[1].min(b.0[1])];
            let high = [a.1[0].max(b.1[0]), a.1[1].max(b.1[1])];
            (low, high, a.2 + b.2)
        };
        let of = |sum, i| match point(i) {
            Some(p) => join(sum, ([p.x, p.y], [p.x, p.y], 1)),
            None => sum,
        };
        let (low, high, there) = (0..count).into_par_iter().with_min_len(SHARE).fold(|| none, of).reduce(|| none, join);
        if there == 0 {
            return Some(Tiles { low: [0.0; 2], side: 1.0, columns: 0, rows: 0, starts: vec![0], order: Vec::new() });
        }
        let size = [0, 1].map(|k| (high[k] - low[k]).max(reach));
        let area = size[0] * size[1];
        // a long and narrow cloud, such as one point far off along an axis, has
        // little area for its length
        let least = (area / MOST_TILES).sqrt().max(size[0].max(size[1]) / MOST_TILES);
        let side = (area * TILE / there as f64).sqrt().clamp(reach * 8.0, reach * 64.0).max(least);
        let [columns, rows] = size.map(|size| (size / side) as usize + 1);
        let mut tiles = Tiles { low, side, columns, rows, starts: vec![0; columns * rows + 1], order: Vec::new() };
        if watch.stopped() {
            return None;
        }
        let of: Vec<u32> = (0..count).into_par_iter().with_min_len(SHARE).map(|i| point(i).map_or(NONE, |p| tiles.of(p) as u32)).collect();
        if watch.stopped() {
            return None;
        }
        let mut next = vec![0usize; columns * rows + 1];
        of.iter().filter(|t| **t != NONE).for_each(|t| next[*t as usize] += 1);
        let mut before = 0;
        for n in &mut next {
            before += std::mem::replace(n, before);
        }
        tiles.starts.copy_from_slice(&next);
        tiles.order = vec![0; there];
        for (i, t) in of.iter().enumerate().filter(|(_, t)| **t != NONE) {
            let at = &mut next[*t as usize];
            tiles.order[*at] = i as u32;
            *at += 1;
        }
        (!watch.stopped()).then_some(tiles)
    }

    fn of(&self, p: Vec3) -> usize {
        let along = |v: f64, k: usize, count: usize| (((v - self.low[k]) / self.side) as usize).min(count - 1);
        along(p.y, 1, self.rows) * self.columns + along(p.x, 0, self.columns)
    }

    fn len(&self) -> usize {
        self.columns * self.rows
    }

    fn points(&self, tile: usize) -> &[u32] {
        &self.order[self.starts[tile]..self.starts[tile + 1]]
    }

    /// The tiles that touch this one.
    fn beside(&self, tile: usize) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = (tile % self.columns, tile / self.columns);
        let rows = y.saturating_sub(1)..=(y + 1).min(self.rows - 1);
        rows.flat_map(move |v| (x.saturating_sub(1)..=(x + 1).min(self.columns - 1)).map(move |u| v * self.columns + u)).filter(move |t| *t != tile)
    }

    /// How far a point is outside a tile, along the axis where it is farthest.
    fn outside(&self, tile: usize, p: Vec3) -> f64 {
        let along = |v: f64, k: usize, n: usize| {
            let from = self.low[k] + n as f64 * self.side;
            (from - v).max(v - from - self.side)
        };
        along(p.x, 0, tile % self.columns).max(along(p.y, 1, tile / self.columns))
    }
}

/// How many points one thread takes at a time.
const SHARE: usize = 1 << 14;

/// The points that stay, when each has a spacing of its own between `finest`
/// and `coarsest`: no two are closer than the finer spacing of the two. None
/// when the user stopped it.
fn evened(
    count: usize,
    point: &(impl Fn(usize) -> Option<Vec3> + Sync),
    spacing: &(impl Fn(usize) -> f64 + Sync),
    (finest, coarsest): (f64, f64),
    watch: &Watch<'_>,
) -> Option<Vec<u32>> {
    let tiles = Tiles::new(count, point, coarsest, &watch.part(0.0, 0.2))?;
    watch.at(0.2);
    let mut kept: Vec<Vec<u32>> = vec![Vec::new(); tiles.len()];
    let done = AtomicUsize::new(0);
    let one = |tile: usize, kept: &[Vec<u32>]| {
        let points = tiles.points(tile);
        if points.is_empty() || watch.stopped() {
            return Vec::new();
        }
        let mut grid = Grid::new(finest, coarsest);
        for i in tiles.beside(tile).flat_map(|t| &kept[t]) {
            if let Some(p) = point(*i as usize).filter(|p| tiles.outside(tile, *p) <= coarsest) {
                grid.put(p, spacing(*i as usize));
            }
        }
        let mut stay = Vec::new();
        for i in points {
            let Some(p) = point(*i as usize) else { continue };
            let own = spacing(*i as usize);
            if !grid.taken(p, own) {
                grid.put(p, own);
                stay.push(*i);
            }
        }
        let so_far = done.fetch_add(points.len(), Ordering::Relaxed) + points.len();
        watch.at(0.2 + 0.8 * so_far as f64 / tiles.order.len() as f64);
        stay
    };
    // tiles of one colour do not touch
    for colour in 0..4 {
        let of_colour: Vec<usize> = (0..tiles.len()).filter(|t| (t % tiles.columns) % 2 + (t / tiles.columns) % 2 * 2 == colour).collect();
        let found: Vec<Vec<u32>> = of_colour.par_iter().map(|t| one(*t, &kept)).collect();
        for (tile, stay) in of_colour.into_iter().zip(found) {
            kept[tile] = stay;
        }
    }
    if watch.stopped() {
        return None;
    }
    let mut all: Vec<u32> = kept.into_iter().flatten().collect();
    all.par_sort_unstable();
    Some(all)
}

/// The fewest places around a point that say how flat it is there. With fewer
/// the cloud is thin anyway, and it is taken as flat.
const LEAST_PLACES: usize = 8;

/// The patches are taken over places this share of the radius apart: about
/// eighty in a patch, however dense the cloud is.
const PLACES: f64 = 0.2;

/// A patch narrower than this share of its length is a line, such as a row of a
/// scan far away. It says nothing of how flat it is.
const LINE: f64 = 0.1;

/// How far from flat it is around each of the points `of`: 0 for flat, 1 for an
/// edge.
fn bends(of: &[u32], point: &(impl Fn(usize) -> Option<Vec3> + Sync), edges: &EdgeOptions, wanted: impl Fn(usize) -> bool + Sync, watch: &Watch<'_>) -> Option<Vec<f32>> {
    let at = |k: usize| point(of[k] as usize);
    let apart = edges.radius * PLACES;
    let mut is_place = vec![false; of.len()];
    evened(of.len(), &at, &|_| apart, (apart, apart), &watch.part(0.0, 0.3))?.iter().for_each(|k| is_place[*k as usize] = true);
    let tiles = Tiles::new(of.len(), &at, edges.radius, &watch.part(0.3, 0.4))?;
    let done = AtomicUsize::new(0);
    let watch = watch.part(0.4, 1.0);
    let of_tile = |tile: usize| {
        let points = tiles.points(tile);
        if watch.stopped() || !points.iter().any(|k| wanted(*k as usize)) {
            return Vec::new();
        }
        let around = std::iter::once(tile).chain(tiles.beside(tile)).flat_map(|t| tiles.points(t)).filter(|k| is_place[**k as usize]);
        let tree = KdTree::build(around.filter_map(|k| at(*k as usize)).filter(|p| tiles.outside(tile, *p) <= edges.radius).collect(), 16);
        let bend = |p: Vec3| {
            let near = tree.within_radius(p, edges.radius);
            if near.len() < LEAST_PLACES {
                return 0.0;
            }
            let [thick, broad, long] = tree.spreads(&near);
            let share = |of: f64| (of / long.max(1e-30)).sqrt();
            if share(broad) < LINE {
                return 0.0;
            }
            (share(thick) / edges.flat - 1.0).clamp(0.0, 1.0) as f32
        };
        let bent: Vec<(u32, f32)> = points.iter().filter(|k| wanted(**k as usize)).filter_map(|k| Some((*k, bend(at(*k as usize)?)))).filter(|(_, b)| *b > 0.0).collect();
        let so_far = done.fetch_add(points.len(), Ordering::Relaxed) + points.len();
        watch.at(so_far as f64 / of.len() as f64);
        bent
    };
    let mut out = vec![0f32; of.len()];
    let found: Vec<Vec<(u32, f32)>> = (0..tiles.len()).into_par_iter().map(of_tile).collect();
    found.into_iter().flatten().for_each(|(k, bent)| out[k as usize] = bent);
    (!watch.stopped()).then_some(out)
}

/// The numbers of what stayed: see [`Weeded`].
type Numbers = (Option<f64>, Option<f64>, Option<(f64, f64)>);

/// How many places the points on a unit of area are counted at.
const COUNTED: usize = 2000;

fn numbers(count: usize, point: &(impl Fn(usize) -> Option<Vec3> + Sync), kept: &[u32], coarsest: f64, watch: &Watch<'_>) -> Option<Numbers> {
    let stay = |k: usize| point(kept[k] as usize);
    let after = Tiles::new(kept.len(), &stay, coarsest, watch)?;
    let reach = coarsest * 2.0;
    let of_tile = |tile: usize| {
        let own = after.points(tile);
        if own.is_empty() || watch.stopped() {
            return Vec::new();
        }
        let near = after.beside(tile).flat_map(|t| after.points(t)).filter_map(|k| stay(*k as usize)).filter(|p| after.outside(tile, *p) <= reach);
        let tree = KdTree::build(own.iter().filter_map(|k| stay(*k as usize)).chain(near).collect(), 16);
        let nearest = |k: u32| tree.nearest_other(k, reach).map_or(f32::INFINITY, |(_, d)| d as f32);
        (0..own.len() as u32).map(nearest).collect()
    };
    let mut nearest: Vec<f32> = (0..after.len()).into_par_iter().flat_map_iter(of_tile).collect();
    watch.at(0.6);
    if nearest.is_empty() || watch.stopped() {
        return (!watch.stopped()).then_some((None, None, None));
    }
    let finite = |v: f32| v.is_finite().then_some(f64::from(v));
    let closest = finite(nearest.par_iter().copied().reduce(|| f32::INFINITY, f32::min));
    let middle = nearest.len() / 2;
    let typical = finite(*nearest.select_nth_unstable_by(middle, f32::total_cmp).1);

    let radius = coarsest * 2.5;
    let before = Tiles::new(count, point, coarsest, watch)?;
    // All over the cloud alike, not where most points stay.
    let all_over = evened(kept.len(), &stay, &|_| coarsest, (coarsest, coarsest), &watch.part(0.6, 0.8))?;
    let places: Vec<Vec3> = all_over.iter().step_by(all_over.len().div_ceil(COUNTED)).filter_map(|k| stay(*k as usize)).collect();
    let within = |tiles: &Tiles, p: Vec3, at: &(dyn Fn(usize) -> Option<Vec3> + Sync)| {
        let tile = tiles.of(p);
        let near = std::iter::once(tile).chain(tiles.beside(tile)).filter(|t| tiles.outside(*t, p) <= radius);
        near.flat_map(|t| tiles.points(t)).filter_map(|i| at(*i as usize)).filter(|q| (*q - p).norm2() <= radius * radius).count() as f64
    };
    let mut counts: Vec<(f64, f64)> = places.par_iter().map(|p| if watch.stopped() { (0.0, 0.0) } else { (within(&before, *p, point), within(&after, *p, &stay)) }).collect();
    let area = std::f64::consts::PI * radius * radius;
    let middle = counts.len() / 2;
    let was = counts.select_nth_unstable_by(middle, |a, b| a.0.total_cmp(&b.0)).1 .0 / area;
    let is = counts.select_nth_unstable_by(middle, |a, b| a.1.total_cmp(&b.1)).1 .1 / area;
    (!watch.stopped()).then_some((closest, typical, Some((was, is))))
}

/// Weeds the `count` points of a cloud: `point` gives each one where it is
/// placed, none for one that is not to be used at all, and `rule` says what is
/// done with it. None when the user stopped it.
pub fn weed(count: usize, point: impl Fn(usize) -> Option<Vec3> + Sync, rule: impl Fn(usize) -> Rule + Sync, options: &WeedOptions, watch: &Watch<'_>) -> Option<Weeded> {
    let coarse = options.spacing;
    let left_out = (0..count).into_par_iter().with_min_len(SHARE).filter(|i| rule(*i) == Rule::LeftOut && point(*i).is_some()).count();
    // Round one of the points, so that the numbers stay small; a point that is
    // not a number is nowhere.
    let used = |i: usize| (rule(i) != Rule::LeftOut).then(|| point(i)).flatten().filter(|p| p.is_finite());
    let first = (0..count).find_map(used).unwrap_or(Vec3::ZERO);
    let used = |i: usize| used(i).map(|p| p - first);
    let edges = options.edges.filter(|e| e.spacing < coarse);
    let (mut at_edges, mut not_flat) = (0, 0.0);
    let kept = if let Some(edges) = edges {
        let range = (edges.spacing, coarse);
        // First as fine as it gets anywhere: how flat it is has to be worked
        // out for what is left of that only.
        let fine = |i: usize| if rule(i) == Rule::Coarse { coarse } else { edges.spacing };
        let first = evened(count, &used, &fine, range, &watch.part(0.0, 0.4))?;
        let rule = |k: usize| rule(first[k] as usize);
        let bends = bends(&first, &used, &edges, |k| rule(k) == Rule::Edges, &watch.part(0.4, 0.8))?;
        let spacing = |k: usize| match (rule(k), bends[k]) {
            (Rule::Fine, _) => edges.spacing,
            (_, bent) if bent <= 0.0 => coarse,
            (_, bent) => (coarse * (edges.spacing / coarse).powf(f64::from(bent))).clamp(range.0, range.1),
        };
        let stay = evened(first.len(), &|k| used(first[k] as usize), &spacing, range, &watch.part(0.8, 0.9))?;
        // Counted while the spacing is still the same everywhere: of the points
        // that stay, most are at edges.
        let looked_at = (0..first.len()).filter(|k| rule(*k) == Rule::Edges);
        let (all, bent) = looked_at.fold((0usize, 0usize), |(all, bent), k| (all + 1, bent + usize::from(bends[k] > 0.0)));
        not_flat = bent as f64 / all.max(1) as f64;
        at_edges = stay.iter().filter(|k| rule(**k as usize) == Rule::Edges && bends[**k as usize] > 0.0).count();
        stay.into_iter().map(|k| first[k as usize]).collect()
    } else {
        evened(count, &used, &|_| coarse, (coarse, coarse), &watch.part(0.0, 0.9))?
    };
    let (closest, typical, density) = numbers(count, &used, &kept, coarse, &watch.part(0.9, 1.0))?;
    watch.at(1.0);
    Some(Weeded { kept, at_edges, not_flat, left_out, closest, typical, density })
}
