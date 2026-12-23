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
    CellSize, ClothFitPasses, ClothHeightDifference, ClothIterations, ClothMargin, ClothMinPoints,
    ClothResolution, ClothRigidness, ClothSearchRadius, ClothStep, ClothSupportRadius,
    ClothThreshold, MaxGroundSlope, Radius,
};
use super::plane::fit_plane;
use super::points::{GridIndex, Origin, Point};
use super::watch::Watch;

/// The slack for the test of the slope. It is a floating point limit, not a
/// distance that depends on the job.
const SLOPE_SLACK: f64 = 1e-9;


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
#[derive(Clone, Debug)]
pub struct ClothResult {
    /// True for the points that are ground.
    pub ground: Vec<bool>,
    /// The cloth that was used, when there were points to build one.
    pub cloth: Option<Cloth>,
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
    filter_ground_watched(points, settings, &Watch::never())
        .unwrap_or(ClothResult { ground: vec![false; points.len()], cloth: None })
}

/// How many points are looked at between two looks at the Cancel flag in
/// the steps that must go one point after the other.
const LOOK_EVERY: usize = 1 << 14;

/// How many points have their links to near points found at once. It
/// bounds the memory the links take; a step of the work, not of a job.
const LINK_BLOCK: usize = 1 << 15;

/// [`filter_ground`], with progress and Cancel (None when stopped).
pub fn filter_ground_watched(
    points: &[Point],
    settings: &ClothSettings,
    watch: &Watch,
) -> Option<ClothResult> {
    let mut ground = vec![false; points.len()];
    let usable: Vec<usize> = points
        .iter()
        .enumerate()
        .filter(|(_, p)| p.e.is_finite() && p.n.is_finite() && p.h.is_finite())
        .map(|(i, _)| i)
        .collect();
    let mut is_usable = vec![false; points.len()];
    for &i in &usable {
        is_usable[i] = true;
    }
    if usable.is_empty() {
        return Some(ClothResult { ground, cloth: None });
    }

    let mut min_e = f64::INFINITY;
    let mut min_n = f64::INFINITY;
    let mut max_e = f64::NEG_INFINITY;
    let mut max_n = f64::NEG_INFINITY;
    for &i in &usable {
        let p = &points[i];
        min_e = min_e.min(p.e);
        min_n = min_n.min(p.n);
        max_e = max_e.max(p.e);
        max_n = max_n.max(p.n);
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
    let mut ceiling = vec![f64::NEG_INFINITY; cols * rows];
    let mut nearest = vec![f64::INFINITY; cols * rows];
    let radius = settings.search_radius.get();
    // Only the ground may hold up the cloth. A roof is a part of its own and
    // is left out, so the cloth falls through the hole where a building
    // stands and the ground is bridged over it.
    let candidates = ground_candidates(
        points,
        &usable,
        Origin::new(base_e, base_n),
        settings.search_radius,
        settings.max_slope.get(),
        Radius::new(settings.support_radius.get()),
        settings.threshold.get(),
        &watch.part(0.0, 0.5),
    )?;
    for &i in &usable {
        if !candidates[i] {
            continue;
        }
        let p = &points[i];
        let first = node_range(p.e - radius, base_e, resolution, cols);
        let last = node_range(p.e + radius, base_e, resolution, cols);
        let first_n = node_range(p.n - radius, base_n, resolution, rows);
        let last_n = node_range(p.n + radius, base_n, resolution, rows);
        for j in first_n..=last_n {
            let node_n = base_n + j as f64 * resolution;
            for column in first..=last {
                let node_e = base_e + column as f64 * resolution;
                let de = node_e - p.e;
                let dn = node_n - p.n;
                let distance = de * de + dn * dn;
                if distance > radius * radius {
                    continue;
                }
                let slot = j * cols + column;
                if distance < nearest[slot] {
                    nearest[slot] = distance;
                    ceiling[slot] = -p.h;
                }
            }
        }
    }

    // The cloth starts above the whole turned over cloud.
    let highest = ceiling.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let start = highest + margin;
    let mut turned = vec![start; cols * rows];
    let mut landed = vec![false; cols * rows];
    let mut shift = vec![0.0f64; cols * rows];

    let step = settings.step.get();
    let rigidness = settings.rigidness.get();

    watch.at(0.55);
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

    let mut height: Vec<f64> = turned.iter().map(|value| -value).collect();

    // The post processing of the paper: a particle that is still in the air
    // is moved onto the ground when the ground under it and the ground under
    // a neighbouring particle that has landed are at the same height.
    if let Some(slope) = settings.slope_fit {
        post_process_slopes(&mut height, &mut landed, &ceiling, cols, rows, slope);
    }


    // A node without any point under it takes the height of the neighbours
    // that did reach the ground, so that the cloth bridges a hole. The pass
    // is repeated until no node is left, so that a wide hole is filled from
    // the inside out.
    loop {
        let mut filled = false;
        for j in 0..rows {
            for i in 0..cols {
                let node = j * cols + i;
                if landed[node] {
                    continue;
                }
                let mut sum = 0.0f64;
                let mut count = 0.0f64;
                if i > 0 && landed[node - 1] {
                    sum += height[node - 1];
                    count += 1.0;
                }
                if i + 1 < cols && landed[node + 1] {
                    sum += height[node + 1];
                    count += 1.0;
                }
                if j > 0 && landed[node - cols] {
                    sum += height[node - cols];
                    count += 1.0;
                }
                if j + 1 < rows && landed[node + cols] {
                    sum += height[node + cols];
                    count += 1.0;
                }
                if count > 0.0 {
                    height[node] = sum / count;
                    landed[node] = true;
                    filled = true;
                }
            }
        }
        if !filled {
            break;
        }
    }

    let cloth = Cloth {
        cols,
        rows,
        base_e,
        base_n,
        resolution,
        height,
    };

    for (i, point) in points.iter().enumerate() {
        if !is_usable[i] {
            continue;
        }
        if let Some(level) = cloth.height_at(point.e, point.n) {
            if (point.h - level).abs() <= settings.threshold.get() {
                ground[i] = true;
            }
        }
    }

    watch.at(0.7);
    if let Some(plane) = settings.plane_fit {
        fit_planes(points, &mut ground, &cloth, settings, plane, &watch.part(0.7, 1.0))?;
    }
    watch.at(1.0);

    Some(ClothResult {
        ground,
        cloth: Some(cloth),
    })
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
fn fit_planes(
    points: &[Point],
    ground: &mut [bool],
    cloth: &Cloth,
    settings: &ClothSettings,
    plane_settings: PlaneFitSettings,
    watch: &Watch,
) -> Option<()> {
    let origin = Origin::new(cloth.base_e, cloth.base_n);
    let index = GridIndex::build(points, CellSize::new(plane_settings.radius.get()), origin);
    let mut neighbours: Vec<u32> = Vec::new();
    let mut plane_points: Vec<[f64; 3]> = Vec::new();

    let passes = plane_settings.passes.get();
    for pass in 0..passes {
        let mut added = false;
        for i in 0..points.len() {
            if i % LOOK_EVERY == 0 {
                if watch.stopped() {
                    return None;
                }
                watch.at((pass as f64 + i as f64 / points.len() as f64) / passes as f64);
            }
            if ground[i] {
                continue;
            }
            let point = &points[i];
            if !point.e.is_finite() || !point.n.is_finite() || !point.h.is_finite() {
                continue;
            }
            index.within_radius_into(points, i, plane_settings.radius, &mut neighbours);
            plane_points.clear();
            for &j in &neighbours {
                let j = j as usize;
                if !ground[j] {
                    continue;
                }
                let p = &points[j];
                plane_points.push([p.e - origin.e, p.n - origin.n, p.h]);
            }
            if plane_points.len() < plane_settings.min_points.get() {
                continue;
            }
            let plane = match fit_plane(&plane_points) {
                Some(plane) => plane,
                None => continue,
            };
            let candidate = [point.e - origin.e, point.n - origin.n, point.h];
            if plane.distance(&candidate) <= settings.threshold.get() {
                ground[i] = true;
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    Some(())
}

/// The points that can hold up the cloth.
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
#[allow(clippy::too_many_arguments)]
fn ground_candidates(
    points: &[Point],
    usable: &[usize],
    origin: Origin,
    search_radius: ClothSearchRadius,
    max_slope: f64,
    support_radius: Radius,
    threshold: f64,
    watch: &Watch,
) -> Option<Vec<bool>> {
    let radius = Radius::new(search_radius.get());
    let index = GridIndex::build(points, CellSize::new(search_radius.get()), origin);
    let mut parent: Vec<u32> = (0..points.len() as u32).collect();
    let mut size: Vec<u32> = vec![1; points.len()];

    // The links between near points that the slope allows are found in
    // parallel, a block of points at a time, and joined one after the other.
    // The parts that come out do not depend on the order of the joins.
    {
        use rayon::prelude::*;
        let mut start = 0;
        while start < usable.len() {
            if watch.stopped() {
                return None;
            }
            let end = (start + LINK_BLOCK).min(usable.len());
            let links: Vec<(u32, Vec<u32>)> = usable[start..end]
                .par_iter()
                .map_init(Vec::new, |nearby: &mut Vec<u32>, &i| {
                    index.within_radius_into(points, i, radius, nearby);
                    let p = points[i];
                    let linked = nearby
                        .iter()
                        .copied()
                        .filter(|&j| {
                            let j = j as usize;
                            if j <= i {
                                return false;
                            }
                            let q = points[j];
                            if !q.e.is_finite() || !q.n.is_finite() || !q.h.is_finite() {
                                return false;
                            }
                            let de = q.e - p.e;
                            let dn = q.n - p.n;
                            let dh = q.h - p.h;
                            let run = (de * de + dn * dn).sqrt();
                            dh.abs() <= max_slope * run + SLOPE_SLACK
                        })
                        .collect();
                    (i as u32, linked)
                })
                .collect();
            for (i, linked) in links {
                for j in linked {
                    join(&mut parent, &mut size, i, j);
                }
            }
            start = end;
            watch.at(0.6 * start as f64 / usable.len() as f64);
        }
    }

    // The part with the most points is the ground.
    let mut counts: Vec<u32> = vec![0; points.len()];
    for &i in usable {
        let root = root_of(&mut parent, i as u32);
        counts[root as usize] += 1;
    }
    let mut best = 0u32;
    let mut best_count = 0u32;
    for &i in usable {
        let root = root_of(&mut parent, i as u32);
        if counts[root as usize] > best_count {
            best_count = counts[root as usize];
            best = root;
        }
    }
    let mut candidates = vec![false; points.len()];
    for &i in usable {
        if root_of(&mut parent, i as u32) == best {
            candidates[i] = true;
        }
    }

    // A point that hangs over a gap is vegetation: the ground holds it up,
    // but the ground does not lie under it. Such a point may not hold up the
    // cloth, or the cloth would climb into the trees and into the hedge. A
    // point hangs over a gap when the ground around it falls away faster
    // than the ground may fall.
    //
    // The points are taken off one after the other, so that the canopy of a
    // tree goes with its trunk: the canopy hangs over the ground and the
    // ground hangs over the canopy.
    let index = GridIndex::build(points, CellSize::new(support_radius.get()), origin);
    let mut nearby: Vec<u32> = Vec::new();
    let limit = threshold;
    // The lowest candidate within the support radius of point `i`.
    let lowest_near = |i: usize, candidates: &[bool], nearby: &mut Vec<u32>| {
        let point = points[i];
        index.within_radius_into(points, i, support_radius, nearby);
        let mut lowest = point.h;
        for &j in nearby.iter() {
            let j = j as usize;
            if !candidates[j] {
                continue;
            }
            let other = points[j];
            if !other.h.is_finite() {
                continue;
            }
            lowest = lowest.min(other.h);
        }
        lowest
    };
    watch.at(0.6);
    loop {
        if watch.stopped() {
            return None;
        }
        // A point taken off in this pass only lifts the lowest point near
        // the others, so a point that does not hang over a gap with the
        // candidates at the start of the pass does not hang over one later
        // in the pass either. That check runs in parallel, and only the
        // points it leaves in doubt are looked at one after the other: the
        // answer is the one the plain pass gives.
        let doubtful: Vec<bool> = {
            use rayon::prelude::*;
            let start: &[bool] = &candidates;
            usable
                .par_iter()
                .map_init(Vec::new, |nearby: &mut Vec<u32>, &i| {
                    let point = points[i];
                    start[i]
                        && point.e.is_finite()
                        && point.n.is_finite()
                        && point.h.is_finite()
                        && point.h - lowest_near(i, start, nearby) > limit
                })
                .collect()
        };
        let mut removed = false;
        for (k, &i) in usable.iter().enumerate() {
            if k % LOOK_EVERY == 0 && watch.stopped() {
                return None;
            }
            if !doubtful[k] || !candidates[i] {
                continue;
            }
            if points[i].h - lowest_near(i, &candidates, &mut nearby) > limit {
                candidates[i] = false;
                removed = true;
            }
        }
        if !removed {
            break;
        }
    }
    watch.at(1.0);
    Some(candidates)
}

/// The root of the part a point belongs to.
fn root_of(parent: &mut [u32], mut point: u32) -> u32 {
    while parent[point as usize] != point {
        parent[point as usize] = parent[parent[point as usize] as usize];
        point = parent[point as usize];
    }
    point
}

/// Put two points in the same part.
fn join(parent: &mut [u32], size: &mut [u32], a: u32, b: u32) {
    let first = root_of(parent, a);
    let second = root_of(parent, b);
    if first == second {
        return;
    }
    if size[first as usize] < size[second as usize] {
        parent[first as usize] = second;
        size[second as usize] += size[first as usize];
    } else {
        parent[second as usize] = first;
        size[first as usize] += size[second as usize];
    }
}

/// The nodes that lie between two positions.
fn node_range(value: f64, base: f64, resolution: f64, count: usize) -> usize {
    let node = ((value - base) / resolution).floor();
    if !node.is_finite() {
        return 0;
    }
    (node as i64).clamp(0, count as i64 - 1) as usize
}
