//! The cloth simulation filter.
//!
//! The method comes from the paper:
//! Zhang et al. (2016), "An Easy-to-Use Airborne LiDAR Data Filtering Method
//! Based on Cloth Simulation", Remote Sensing 8(6), 501,
//! doi:10.3390/rs8060501
//!
//! The paper turns the cloud upside down and drops a cloth on it. Because the
//! ground is the highest surface of the turned over cloud, the cloth lands on
//! the ground and never on the trees, which hang below it.
//!
//! The steps here follow that description:
//!
//! 1. The cloud is turned upside down, so the ground becomes a ceiling.
//! 2. A cloth of the given resolution is laid over the cloud and falls in
//!    the given number of iterations. In every iteration the nodes fall by
//!    one step, the points hold the cloth up and a node that has reached the
//!    ground does not move any more. Then the neighbours of a node that is
//!    still moving pull it towards them with a strength given by the
//!    rigidness.
//! 3. A point is ground when its height is within the given distance of the
//!    cloth.
//!
//! The point that a cloth node falls onto is the corresponding point of the
//! paper: the nearest point of the ground in the horizontal plane, within the
//! search radius. Its height is the lowest position the node can reach. The
//! paper takes the nearest point and not the lowest point of the
//! neighbourhood, because the lowest point lies below the ground on a slope
//! and a cloth that rests on it digs into the ground.
//!
//! The cloth is a sheet. It does not climb over a narrow ridge, because the
//! neighbours that are already on the ground hold it down. A node whose
//! point stands much higher than the cloth next to it stays in the air and
//! the hole is bridged when the cloth is finished. A hedge is such a ridge,
//! so the ground under a hedge stays ground. This step is not in the paper.
//!
//! What stands on steep sides all round is a roof and is left out before the
//! cloth falls (see `raised`). This step is not in the paper either.
//!
//! The paper also offers an optional step after the simulation: on a steep
//! slope the cloth does not fit the ground, so the particles that are still
//! in the air are moved onto the ground when the ground under them and the
//! ground under a neighbouring particle are at the same height. That step is
//! here called the slope post processing and can be left out.
//!
//! A second, own step is here called the plane fit. It takes the ground
//! points that were found, fits a plane to the ground points around a point
//! that was not called ground, and calls that point ground when it lies on
//! the plane. It brings back ground points on steep breaks, where the cloth
//! hangs above the ground. It is not part of the paper.
//!
//! The code is written from the description in the paper. No code was copied.

use super::params::{
    BuildingMinHeight, ClothFitPasses, ClothHeightDifference, ClothIterations, ClothMargin, ClothMinPoints,
    ClothResolution, ClothRigidness, ClothSearchRadius, ClothStep, ClothSupportRadius,
    ClothThreshold, MaxGroundSlope, Radius,
};
use super::points::{Origin, Point};
use super::sums::{Near, Sums};
use super::tree::{plan, Tree};
use super::watch::{per_point, Watch};
use super::parts;
use super::raised::{self, Raised};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// The slack for the test of the slope. It is a floating point limit, not a
/// distance that depends on the job.
pub(super) const SLOPE_SLACK: f64 = 1e-9;

/// How many points are looked at between two looks at the Cancel flag in
/// the steps that must go one point after the other.
const LOOK_EVERY: usize = 1 << 14;

/// How many points of the plane fit are looked at in parallel. A step of the work, not of a
/// job.
const FIT_BLOCK: usize = 1 << 12;

/// The settings of the cloth.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ClothSettings {
    /// The distance between two neighbouring cloth nodes.
    pub resolution: ClothResolution,
    /// How strongly the neighbours of a node hold it, from 0 to 1.
    pub rigidness: ClothRigidness,
    /// How many times the cloth is simulated.
    pub iterations: ClothIterations,
    /// How far the cloth falls in one iteration.
    pub step: ClothStep,
    /// How close a point must be to the cloth to count as ground.
    pub threshold: ClothThreshold,
    /// The radius in which points hold up a cloth node.
    pub search_radius: ClothSearchRadius,
    /// The clearance between the cloth and the cloud when it starts.
    pub margin: ClothMargin,
    /// The steepest slope the ground may have. The cloth uses it to tell a
    /// step in the ground from the edge of an object.
    pub max_slope: MaxGroundSlope,
    /// The radius in which the ground holds up a point. A point that hangs
    /// over a gap is vegetation and may not hold up the cloth.
    pub support_radius: ClothSupportRadius,
    /// How high what stands on steep sides all round has to be to count as a
    /// building and not as ground.
    pub object_height: BuildingMinHeight,
    /// The post processing of the steep slopes of the paper.
    pub slope_fit: Option<SlopeFitSettings>,
    /// The plane fit of this crate.
    pub plane_fit: Option<PlaneFitSettings>,
}

impl ClothSettings {
    /// The settings as lines for a report.
    pub fn describe(&self) -> Vec<(String, String)> {
        let mut lines = vec![
            (
                "cloth resolution".to_string(),
                format!("{:.3}", self.resolution.get()),
            ),
            (
                "cloth rigidness".to_string(),
                format!("{:.2}", self.rigidness.get()),
            ),
            (
                "cloth iterations".to_string(),
                self.iterations.get().to_string(),
            ),
            ("cloth step".to_string(), format!("{:.3}", self.step.get())),
            (
                "cloth threshold".to_string(),
                format!("{:.3}", self.threshold.get()),
            ),
            (
                "cloth search radius".to_string(),
                format!("{:.3}", self.search_radius.get()),
            ),
            (
                "cloth margin".to_string(),
                format!("{:.3}", self.margin.get()),
            ),
            (
                "cloth max slope".to_string(),
                format!("{:.3}", self.max_slope.get()),
            ),
            (
                "cloth support radius".to_string(),
                format!("{:.3}", self.support_radius.get()),
            ),
        ];
        match &self.slope_fit {
            Some(slope) => lines.push((
                "cloth slope post processing".to_string(),
                format!(
                    "height difference {:.3}, passes {}",
                    slope.height.get(),
                    slope.passes.get()
                ),
            )),
            None => lines.push(("cloth slope post processing".to_string(), "off".to_string())),
        }
        match &self.plane_fit {
            Some(plane) => lines.push((
                "cloth plane fit".to_string(),
                format!(
                    "radius {:.3}, min points {}, passes {}",
                    plane.radius.get(),
                    plane.min_points.get(),
                    plane.passes.get()
                ),
            )),
            None => lines.push(("cloth plane fit".to_string(), "off".to_string())),
        }
        lines
    }
}

/// The settings of the post processing of the steep slopes of the paper.
///
/// The paper calls the height difference `h_cp`. Two neighbouring particles
/// whose ground is at the same height belong to the same flat piece of
/// ground.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SlopeFitSettings {
    /// The height difference two neighbouring particles may have.
    pub height: ClothHeightDifference,
    /// How many times the search over the particles is repeated.
    pub passes: ClothFitPasses,
}

/// The settings of the plane fit of this crate.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PlaneFitSettings {
    /// The radius in which the ground points for the plane are looked for.
    pub radius: Radius,
    /// How many ground points a plane needs.
    pub min_points: ClothMinPoints,
    /// How many times the fit is repeated. Every round uses the points that
    /// the last round found, so a slope that is built up in pieces is found
    /// piece by piece.
    pub passes: ClothFitPasses,
}

/// The cloth: a grid of nodes, each with a height.
#[derive(Clone, Debug)]
pub struct Cloth {
    cols: usize,
    rows: usize,
    base_e: f64,
    base_n: f64,
    resolution: f64,
    height: Vec<f64>,
}

impl Cloth {
    /// The height of the cloth at a position.
    ///
    /// The four nodes around the position are blended. A node that is not
    /// there is left out of the blend.
    pub fn height_at(&self, e: f64, n: f64) -> Option<f64> {
        if !e.is_finite() || !n.is_finite() {
            return None;
        }
        let fx = (e - self.base_e) / self.resolution;
        let fy = (n - self.base_n) / self.resolution;
        let i0 = fx.floor() as i64;
        let j0 = fy.floor() as i64;
        let tx = fx - i0 as f64;
        let ty = fy - j0 as f64;

        let mut sum = 0.0f64;
        let mut weight = 0.0f64;
        for (di, dj, w) in [
            (0i64, 0i64, (1.0 - tx) * (1.0 - ty)),
            (1, 0, tx * (1.0 - ty)),
            (0, 1, (1.0 - tx) * ty),
            (1, 1, tx * ty),
        ] {
            let i = i0 + di;
            let j = j0 + dj;
            if i < 0 || j < 0 || i >= self.cols as i64 || j >= self.rows as i64 {
                continue;
            }
            let height = self.height[j as usize * self.cols + i as usize];
            if !height.is_finite() {
                continue;
            }
            sum += height * w;
            weight += w;
        }
        if weight <= 0.0 {
            None
        } else {
            Some(sum / weight)
        }
    }

    /// The number of nodes across and along the cloth.
    pub fn nodes(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// The room the cloth takes, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.height.len() * std::mem::size_of::<f64>()
    }
}

/// What the cloth found.
pub struct ClothResult {
    /// True for the points that are ground.
    pub ground: Vec<bool>,
    /// The cloth that was used, when there were points to build one.
    pub cloth: Option<Cloth>,
    /// What stands on steep sides, and what of it was left out of the ground.
    pub raised: Raised,
}

/// Find the ground with a cloth that falls on the turned over cloud.
///
/// The cloth starts above the turned over cloud and falls in the given number
/// of iterations. The fall has to be long enough to reach the ground: the
/// distance from the highest point of the turned over cloud down to the
/// lowest one, plus the margin, has to be covered by the iterations times the
/// step. When the fall is too short, the cloth stops in the air and the post
/// processing of the paper brings the parts that can be trusted down to the
/// ground.
pub fn filter_ground(points: &[Point], settings: &ClothSettings) -> ClothResult {
    let tree = Tree::build(points, Origin::new(0.0, 0.0), settings.search_radius.get());
    filter_ground_watched(points, &tree, &vec![false; points.len()], settings, &Watch::never())
        .unwrap_or(ClothResult { ground: vec![false; points.len()], cloth: None, raised: Raised::default() })
}

/// [`filter_ground`] with the tree over the points and the points `out` left
/// out, with progress and Cancel (None when stopped).
pub fn filter_ground_watched(
    points: &[Point],
    tree: &Tree,
    out: &[bool],
    settings: &ClothSettings,
    watch: &Watch,
) -> Option<ClothResult> {
    // By the place in the tree: the points the cloth is made for.
    let mut used: Vec<bool> = tree.spots.iter().map(|spot| !out[spot.i as usize]).collect();
    let mut min_e = f64::INFINITY;
    let mut min_n = f64::INFINITY;
    let mut max_e = f64::NEG_INFINITY;
    let mut max_n = f64::NEG_INFINITY;
    for (spot, _) in tree.spots.iter().zip(&used).filter(|(_, used)| **used) {
        min_e = min_e.min(spot.at[0]);
        min_n = min_n.min(spot.at[1]);
        max_e = max_e.max(spot.at[0]);
        max_n = max_n.max(spot.at[1]);
    }
    if min_e > max_e {
        return Some(ClothResult { ground: vec![false; points.len()], cloth: None, raised: Raised::default() });
    }

    let resolution = settings.resolution.get();
    let margin = settings.margin.get();
    let base_e = min_e - margin;
    let base_n = min_n - margin;
    let cols = (((max_e + margin) - base_e) / resolution).ceil() as usize + 1;
    let rows = (((max_n + margin) - base_n) / resolution).ceil() as usize + 1;

    // The corresponding point of the paper: the nearest point of the ground
    // in the horizontal plane. Its height is the lowest position that the
    // node can reach, so the node falls onto it and stays there.
    //
    // The paper takes the nearest point and not the lowest point of the
    // neighbourhood. The lowest point lies below the ground on a slope, so a
    // cloth that rests on it digs into the ground: on a pile of sand the
    // cloth ends up a good way under the top of the pile, and the points of
    // the top are then far above the cloth and are not ground.
    //
    // A node with no point within its radius has no corresponding point and
    // gets the height of its neighbours at the end.
    //
    // Only the ground may hold up the cloth. A roof is a part of its own, or
    // tied to the ground by its walls alone, and is left out, so the cloth
    // falls through the hole where a building stands and the ground is
    // bridged over it.
    let (radius, slope) = (settings.search_radius.get(), settings.max_slope.get());
    let raised = raised::find(tree, &used, settings, &watch.part(0.0, 0.2))?;
    // The walls still tie the ground of a courtyard to the ground outside.
    let part = parts::largest(tree, &used, |k| raised.patch[k] == raised::NONE, radius, slope, &watch.part(0.2, 0.4))?;
    // Nor may the plane fit find a roof again: a plane along a wall goes up
    // to it. So a roof is out from here on.
    used.iter_mut().zip(&raised.patch).for_each(|(used, patch)| *used &= *patch == raised::NONE);
    let candidates = without_hanging(points.len(), tree, part, settings, &watch.part(0.4, 0.5))?;
    let ceiling = ceilings(tree, &candidates, radius, &watch.part(0.5, 0.55), cols * rows, |node| {
        [base_e + (node % cols) as f64 * resolution, base_n + (node / cols) as f64 * resolution, 0.0]
    })?;
    drop(candidates);

    let (turned, mut landed) = fallen(&ceiling, cols, rows, settings, watch)?;

    let mut height: Vec<f64> = turned.iter().map(|value| -value).collect();

    // The post processing of the paper: a particle that is still in the air
    // is moved onto the ground when the ground under it and the ground under
    // a neighbouring particle that has landed are at the same height.
    if let Some(slope) = settings.slope_fit {
        post_process_slopes(&mut height, &mut landed, &ceiling, cols, rows, slope);
    }

    fill_holes(&mut height, &mut landed, cols, rows);

    let cloth = Cloth {
        cols,
        rows,
        base_e,
        base_n,
        resolution,
        height,
    };

    let threshold = settings.threshold.get();
    let near_cloth = tree.each(&watch.part(0.6, 0.7), || (), |(), place| {
        let at = &tree.spots[place].at;
        used[place] && cloth.height_at(at[0], at[1]).is_some_and(|level| (at[2] - level).abs() <= threshold)
    })?;

    let found = match settings.plane_fit {
        Some(plane) => fit_planes(points.len(), tree, &used, near_cloth, threshold, plane, &watch.part(0.7, 1.0))?,
        None => near_cloth,
    };
    let mut ground = vec![false; points.len()];
    for (spot, found) in tree.spots.iter().zip(found) {
        ground[spot.i as usize] = found;
    }
    watch.at(1.0);

    Some(ClothResult {
        ground,
        cloth: Some(cloth),
        raised,
    })
}

/// The cloth after its fall on the turned over cloud: the height of every
/// node, and whether it has landed. A node falls no further than its place in
/// `ceiling`. None when the user stopped the run.
fn fallen(ceiling: &[f64], cols: usize, rows: usize, settings: &ClothSettings, watch: &Watch) -> Option<(Vec<f64>, Vec<bool>)> {
    // The cloth starts above the whole turned over cloud.
    let highest = ceiling.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let start = highest + settings.margin.get();
    let mut turned = vec![start; cols * rows];
    let mut landed = vec![false; cols * rows];
    let mut shift = vec![0.0f64; cols * rows];

    let step = settings.step.get();
    let rigidness = settings.rigidness.get();

    for _ in 0..settings.iterations.get() {
        if watch.stopped() {
            return None;
        }
        // Gravity pulls every node that is still moving down.
        for node in 0..cols * rows {
            if !landed[node] {
                turned[node] -= step;
            }
        }
        // A node that has fallen to its corresponding point sits on the
        // ground and does not move any more. A node whose point stands much
        // higher than the cloth next to it does not get there: the cloth is
        // a sheet and the neighbours that are already on the ground hold it
        // down. Such a node stays in the air and the hole is bridged when
        // the cloth is finished.
        for node in 0..cols * rows {
            if landed[node] || !ceiling[node].is_finite() || turned[node] > ceiling[node] {
                continue;
            }
            if !sheet_reaches(node, &landed, &turned, cols, rows, settings.threshold.get()) {
                continue;
            }
            turned[node] = ceiling[node];
            landed[node] = true;
        }
        // The neighbours pull a node that is still moving towards them. The
        // pull is held back by the rigidness, so a stiff cloth keeps its
        // shape and a loose one follows the ground.
        for value in shift.iter_mut() {
            *value = 0.0;
        }
        for j in 0..rows {
            for i in 0..cols {
                let node = j * cols + i;
                if landed[node] {
                    continue;
                }
                let mut sum = 0.0f64;
                let mut count = 0.0f64;
                if i > 0 {
                    sum += turned[node - 1];
                    count += 1.0;
                }
                if i + 1 < cols {
                    sum += turned[node + 1];
                    count += 1.0;
                }
                if j > 0 {
                    sum += turned[node - cols];
                    count += 1.0;
                }
                if j + 1 < rows {
                    sum += turned[node + cols];
                    count += 1.0;
                }
                if count > 0.0 {
                    shift[node] = (sum / count - turned[node]) * rigidness * 0.5;
                }
            }
        }
        for (node, value) in shift.iter().enumerate() {
            turned[node] += value;
        }
    }
    Some((turned, landed))
}

/// True when the cloth around a node lets it rest on its point.
///
/// A cloth is a sheet. It does not climb over a narrow ridge, because the
/// neighbours that are already on the ground hold it down. A node whose
/// point stands much higher than the cloth next to it stays in the air, and
/// the hole is bridged when the cloth is finished. A hedge is such a ridge,
/// so the ground under a hedge stays ground.
///
/// The neighbours that are on the ground are looked at from below: the one
/// that is highest is the one that holds the node down the least. A ground
/// that falls away, such as a ditch, is therefore followed, and a ground
/// that rises like a hedge is not.
fn sheet_reaches(
    node: usize,
    landed: &[bool],
    turned: &[f64],
    cols: usize,
    rows: usize,
    threshold: f64,
) -> bool {
    let i = node % cols;
    let j = node / cols;
    let mut highest = f64::NEG_INFINITY;
    for (di, dj) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
        let ni = i as i64 + di;
        let nj = j as i64 + dj;
        if ni < 0 || nj < 0 || ni >= cols as i64 || nj >= rows as i64 {
            continue;
        }
        let other = nj as usize * cols + ni as usize;
        if !landed[other] {
            continue;
        }
        if turned[other] > highest {
            highest = turned[other];
        }
    }
    if !highest.is_finite() {
        // Nothing lies on the ground yet, so nothing holds the node down.
        return true;
    }
    highest - turned[node] <= threshold
}

/// The post processing of the steep slopes of the paper.
///
/// The paper describes it like this: for every particle that is still
/// movable, an unmovable particle is looked for in the four adjacent
/// neighbourhoods. When the height of the candidate points of the two
/// particles differ less than `h_cp`, the movable particle is moved to the
/// ground and is made unmovable as well. The work is done from the outside
/// to the inside, so that the result does not depend on the order in which
/// the particles are walked over.
fn post_process_slopes(
    height: &mut [f64],
    landed: &mut [bool],
    ceiling: &[f64],
    cols: usize,
    rows: usize,
    slope: SlopeFitSettings,
) {
    for _ in 0..slope.passes.get() {
        let mut moved = false;
        for j in 0..rows {
            for i in 0..cols {
                let node = j * cols + i;
                if landed[node] {
                    continue;
                }
                let mut neighbour = None;
                for (di, dj) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                    let ni = i as i64 + di;
                    let nj = j as i64 + dj;
                    if ni < 0 || nj < 0 || ni >= cols as i64 || nj >= rows as i64 {
                        continue;
                    }
                    let other = nj as usize * cols + ni as usize;
                    if !landed[other] {
                        continue;
                    }
                    neighbour = Some(other);
                    break;
                }
                let other = match neighbour {
                    Some(other) => other,
                    None => continue,
                };
                if !ceiling[node].is_finite() || !ceiling[other].is_finite() {
                    continue;
                }
                if (ceiling[node] - ceiling[other]).abs() <= slope.height.get() {
                    height[node] = -ceiling[node];
                    landed[node] = true;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
}

/// The plane fit of this crate.
///
/// The ground points that were found are fitted with a plane and the points
/// that lie on that plane become ground as well. This brings back the ground
/// points on a steep break, where the cloth hangs above the ground.
///
/// The fit is repeated the given number of times and every round uses the
/// points that the round before found, so a slope that is only partly
/// covered by ground is built up in pieces.
///
/// `ground` is given and comes back by the place in the tree. The points are
/// taken in the order of the cloud, and a point that is found is ground for
/// the ones after it. A block of points is looked at in parallel, again and
/// again with what was found of the block before each point, until nothing
/// changes any more: that is the answer of one point after the other.
pub(super) fn fit_planes(
    points: usize,
    tree: &Tree,
    used: &[bool],
    ground: Vec<bool>,
    threshold: f64,
    settings: PlaneFitSettings,
    watch: &Watch,
) -> Option<Vec<bool>> {
    use rayon::prelude::*;
    let radius = settings.radius.get();
    let mut todo = tree.places(points);
    todo.retain(|&place| place != u32::MAX && used[place as usize] && !ground[place as usize]);
    let mut sums = Sums::new(tree, ground);
    let least = settings.min_points.get();
    let on_plane = |near: &Near, at: &[f64; 3]| near.count() >= least && near.plane().is_some_and(|plane| plane.distance(at) <= threshold);

    // When a point was last found in each cell of the size of the radius, so
    // that a point with nothing new around it is not looked at again. The
    // moments are counted through all passes.
    let mut found: HashMap<(i64, i64), usize> = HashMap::new();
    let cell_of = |place: usize| {
        let at = &tree.spots[place].at;
        // a hair more than the radius, so that rounding leaves no cell out
        let cell = |v: f64| (v / (radius * 1.001)).floor() as i64;
        (cell(at[0]), cell(at[1]))
    };
    let last_near = |found: &HashMap<(i64, i64), usize>, place: usize| {
        let (e, n) = cell_of(place);
        (-1..=1).flat_map(|de| (-1..=1).filter_map(move |dn| found.get(&(e + de, n + dn)))).max().copied().unwrap_or(0)
    };

    let passes = settings.passes.get();
    for pass in 0..passes {
        let mut added = false;
        let moment = |pass: usize, k: usize| pass * todo.len() + k + 1;
        for start in (0..todo.len()).step_by(FIT_BLOCK) {
            if watch.stopped() {
                return None;
            }
            watch.at((pass as f64 + start as f64 / todo.len() as f64) / passes as f64);
            let block = &todo[start..(start + FIT_BLOCK).min(todo.len())];
            // What is ground around each point before this block; none for a
            // point with nothing new around it.
            let around: Vec<Option<Near>> = block
                .par_iter()
                .enumerate()
                .map(|(k, &place)| {
                    let place = place as usize;
                    let look = !sums.counts()[place] && (pass == 0 || last_near(&found, place) > moment(pass - 1, start + k));
                    look.then(|| sums.near(&tree.spots[place].at, radius, None))
                })
                .collect();
            let mut fits: Vec<bool> = block
                .par_iter()
                .zip(&around)
                .map(|(&place, near)| near.as_ref().is_some_and(|near| on_plane(near, &tree.spots[place as usize].at)))
                .collect();
            loop {
                let here: Vec<(usize, [f64; 3])> =
                    (0..block.len()).filter(|&k| fits[k]).map(|k| (k, tree.spots[block[k] as usize].at)).collect();
                if here.is_empty() {
                    break;
                }
                let again: Vec<bool> = block
                    .par_iter()
                    .enumerate()
                    .map(|(k, &place)| {
                        let place = place as usize;
                        let at = &tree.spots[place].at;
                        if sums.counts()[place] {
                            return false;
                        }
                        let mut near = around[k];
                        for (_, spot) in here.iter().take_while(|(before, _)| *before < k).filter(|(_, spot)| plan(spot, at) <= radius * radius) {
                            near.get_or_insert_with(|| sums.near(at, radius, None)).add(spot);
                        }
                        near.is_some_and(|near| on_plane(&near, at))
                    })
                    .collect();
                if again == fits {
                    break;
                }
                fits = again;
                if watch.stopped() {
                    return None;
                }
            }
            for (k, &place) in block.iter().enumerate().filter(|(k, _)| fits[*k]) {
                sums.take(place as usize);
                found.insert(cell_of(place as usize), moment(pass, start + k));
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    Some(sums.into_counts())
}

/// The lowest position each node of the cloth can reach, turned over: the
/// height of the candidate that is nearest to the node in plan, within the
/// radius, and of two as near as each other the first in the cloud.
fn ceilings(
    tree: &Tree,
    candidates: &[bool],
    radius: f64,
    watch: &Watch,
    nodes: usize,
    at: impl Fn(usize) -> [f64; 3] + Sync + Send,
) -> Option<Vec<f64>> {
    let lowest = tree.least(|place| if candidates[place] { tree.spots[place].at[2] } else { f64::INFINITY });
    per_point(nodes, watch, || (), |(), node| {
        let at = at(node);
        let near = tree.nearest_in_plan(&at, radius, |id| lowest[id] < f64::INFINITY, |place| candidates[place]);
        near.map_or(f64::NEG_INFINITY, |place| -tree.spots[place].at[2])
    })
}

/// Give a node without any point under it the height of its neighbours that
/// did reach the ground, so that the cloth bridges a hole.
///
/// The nodes are gone through from the first to the last, again and again,
/// until none is left, so that a wide hole is filled from the outside in.
/// Only the nodes next to one with a height are looked at, or a hole as wide
/// as the cloud (a road that runs across the corner) would take for ever.
pub(super) fn fill_holes(height: &mut [f64], landed: &mut [bool], cols: usize, rows: usize) {
    let beside = |node: usize| {
        let (i, j) = (node % cols, node / cols);
        [
            (i > 0).then(|| node - 1),
            (i + 1 < cols).then(|| node + 1),
            (j > 0).then(|| node - cols),
            (j + 1 < rows).then(|| node + cols),
        ]
        .into_iter()
        .flatten()
    };
    let mut now: BinaryHeap<Reverse<usize>> =
        (0..cols * rows).filter(|&node| !landed[node] && beside(node).any(|other| landed[other])).map(Reverse).collect();
    let mut later = BinaryHeap::new();
    while !now.is_empty() {
        while let Some(Reverse(node)) = now.pop() {
            if landed[node] {
                continue;
            }
            let mut sum = 0.0f64;
            let mut count = 0.0f64;
            for other in beside(node) {
                if landed[other] {
                    sum += height[other];
                    count += 1.0;
                } else if other > node {
                    now.push(Reverse(other));
                } else {
                    later.push(Reverse(other));
                }
            }
            height[node] = sum / count;
            landed[node] = true;
        }
        std::mem::swap(&mut now, &mut later);
    }
}

/// The points that can hold up the cloth, of the `candidates` that hang
/// together.
///
/// The ground is one surface, and no slope on it is steeper than the ground
/// may have. Two points belong to the same ground when they are near each
/// other and the ground does not rise between them faster than that. A roof
/// does not belong: it stands high above the ground next to it, so it is a
/// part of its own. The cloth leaves the roof alone, falls through the hole
/// where the building stands, and the ground is bridged over it.
///
/// The part with the most points is the ground: on a site the ground covers
/// most of the area, while a roof or a canopy is smaller.
pub(super) fn without_hanging(points: usize, tree: &Tree, mut candidates: Vec<bool>, settings: &ClothSettings, watch: &Watch) -> Option<Vec<bool>> {
    // A point that hangs over a gap is vegetation: the ground holds it up,
    // but the ground does not lie under it. Such a point may not hold up the
    // cloth, or the cloth would climb into the trees and into the hedge. A
    // point hangs over a gap when the ground around it falls away faster
    // than the ground may fall.
    //
    // The points are taken off one after the other, in the order of the
    // cloud, so that the canopy of a tree goes with its trunk: the canopy
    // hangs over the ground and the ground hangs over the canopy. A point
    // that is taken off only leaves less below the others, so a point that
    // stays when it is looked at stays for good, and once through is enough.
    let reach = settings.support_radius.get() * settings.support_radius.get();
    let limit = settings.threshold.get();
    // True when a point that `holds` is so far below point `me`, near it.
    let hangs = |me: usize, lowest: &[f64], holds: &dyn Fn(usize) -> bool| {
        let at = &tree.spots[me].at;
        tree.walk(
            |id, node| node.plan_from(at) <= reach && at[2] - lowest[id] > limit,
            |mut range| range.any(|k| holds(k) && plan(&tree.spots[k].at, at) <= reach && at[2] - tree.spots[k].at[2] > limit),
        )
    };
    let height_if = |held: &[bool]| tree.least(|k| if held[k] { tree.spots[k].at[2] } else { f64::INFINITY });

    let lowest = height_if(&candidates);
    let doubtful = tree.each(&watch.part(0.0, 0.4), || (), |(), me| candidates[me] && hangs(me, &lowest, &|k| candidates[k]))?;
    // Over a point that is in no doubt, and so never taken off, it hangs
    // whatever happens to the others.
    let firm: Vec<bool> = candidates.iter().zip(&doubtful).map(|(held, doubt)| *held && !doubt).collect();
    let lowest_firm = height_if(&firm);
    let sure = tree.each(&watch.part(0.4, 0.8), || (), |(), me| doubtful[me] && hangs(me, &lowest_firm, &|k| firm[k]))?;
    drop((firm, lowest_firm));

    // The rest hangs over points that are in doubt themselves. One of those
    // still holds when its turn comes later, or when it has stayed.
    let mut stayed = vec![false; tree.spots.len()];
    let mut rest = tree.places(points);
    rest.retain(|&place| place != u32::MAX && doubtful[place as usize] && !sure[place as usize]);
    for (k, &place) in rest.iter().enumerate() {
        if k % LOOK_EVERY == 0 {
            if watch.stopped() {
                return None;
            }
            watch.at(0.8 + 0.2 * k as f64 / rest.len() as f64);
        }
        let me = place as usize;
        let turn = tree.spots[me].i;
        stayed[me] = !hangs(me, &lowest, &|k| candidates[k] && (tree.spots[k].i > turn || stayed[k]));
    }
    for (k, held) in candidates.iter_mut().enumerate() {
        *held = *held && (!doubtful[k] || stayed[k]);
    }
    watch.at(1.0);
    Some(candidates)
}
