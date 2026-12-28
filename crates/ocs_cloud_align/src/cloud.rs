//! A scan: its points, its pose, its scale, and the things the fit works on -
//! a search tree of our own, and normals
//! from the neighbours at a typed radius with a flatness value, so vegetation
//! and edges can be left out.
//!
//! The points are never changed and never merged. Placing a scan changes only
//! its pose and the scale that is applied to it.

use std::collections::HashMap;

use rayon::prelude::*;

use crate::error::{AlignError, Result};
use crate::math::{sym3_eigen, Mat3, Vec3};
use crate::watch::Watch;

/// Where a scan sits: a turn and a shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Turn from the scan's own frame into the world frame.
    pub rotation: Mat3,
    /// World position of the scan's origin.
    pub shift: Vec3,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { rotation: Mat3::IDENTITY, shift: Vec3::ZERO }
    }
}

impl Pose {
    /// A pose that only turns about the up axis, keeping the scan level.
    pub fn heading(angle: f64) -> Pose {
        Pose { rotation: Mat3::rot_z(angle), shift: Vec3::ZERO }
    }

    /// Take a point in the scan's own frame into the world.
    pub fn map(&self, p: Vec3) -> Vec3 {
        self.shift + self.rotation.mul_vec(p)
    }
}

/// A scan.
#[derive(Clone, Debug)]
pub struct Cloud {
    name: String,
    origin: Vec3,
    /// Round the origin, so the numbers stay small.
    coords: Vec<Vec3>,
    pose: Pose,
    scale_value: f64,
    scanner_known: bool,
}

impl Cloud {
    /// A scan from f64 points. `scanner` is the position of the scanner in the
    /// scan's own frame when it is known.
    pub fn from_f64(name: &str, points: Vec<[f64; 3]>, scanner: Option<Vec3>) -> Cloud {
        let mut coords: Vec<Vec3> = points.into_iter().map(Vec3::from_array).collect();
        let (origin, scanner_known) = match scanner {
            Some(s) => (s, true),
            None => (bbox_centre(coords.iter().copied()).unwrap_or(Vec3::ZERO), false),
        };
        for p in &mut coords {
            *p -= origin;
        }
        Cloud { name: name.to_string(), origin, coords, pose: Pose::default(), scale_value: 1.0, scanner_known }
    }

    /// A scan whose points are already where they belong, such as a cloud of
    /// the drawing: the fixed side of a fit. `scanner` is in the same
    /// coordinates.
    pub fn placed(name: &str, points: Vec<[f64; 3]>, scanner: Option<Vec3>) -> Cloud {
        let mut cloud = Cloud::from_f64(name, points, scanner);
        cloud.pose.shift = cloud.origin;
        cloud
    }

    /// The same scan with no points in it: its frame, its pose and its scale.
    pub(crate) fn clone_without_points(&self) -> Cloud {
        Cloud {
            name: self.name.clone(),
            origin: self.origin,
            coords: Vec::new(),
            pose: self.pose,
            scale_value: self.scale_value,
            scanner_known: self.scanner_known,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn len(&self) -> usize {
        self.coords.len()
    }

    pub fn is_empty(&self) -> bool {
        self.coords.is_empty()
    }

    /// True when the scan says where the scanner is.
    pub fn scanner_known(&self) -> bool {
        self.scanner_known
    }

    /// The point the scan's coordinates hang from: the scanner when it is
    /// known, the middle of the points when it is not.
    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    /// One point in the scan's own frame.
    pub fn point(&self, i: usize) -> Vec3 {
        self.origin + self.coords[i]
    }

    /// All points in the scan's own frame.
    pub fn points(&self) -> Vec<Vec3> {
        (0..self.len()).map(|i| self.point(i)).collect()
    }

    pub fn pose(&self) -> Pose {
        self.pose
    }

    pub fn set_pose(&mut self, pose: Pose) {
        self.pose = pose;
    }

    /// The scale value in use now.
    pub fn scale_value(&self) -> f64 {
        self.scale_value
    }

    /// Put a scale value in use, for instance one the caller solved.
    pub fn set_scale_value(&mut self, value: f64) {
        self.scale_value = value;
    }

    /// A point of the scan into the world. The scale acts on plan only: east
    /// and north are scaled, up is not.
    pub fn world_point(&self, p_local: Vec3) -> Vec3 {
        let d = self.pose.rotation.mul_vec(p_local - self.origin);
        self.pose.shift + Vec3::new(d.x * self.scale_value, d.y * self.scale_value, d.z)
    }

    /// A point of the world back into the scan's own frame.
    pub fn local_point(&self, world: Vec3) -> Vec3 {
        let d = world - self.pose.shift;
        let e = Vec3::new(d.x / self.scale_value, d.y / self.scale_value, d.z);
        self.origin + self.pose.rotation.transpose().mul_vec(e)
    }

    /// Say in plain words that a point of the scan is not a number.
    pub fn check_numbers(&self) -> Result<()> {
        for i in 0..self.len() {
            let p = self.point(i);
            if !p.is_finite() {
                return Err(AlignError::invalid(format!(
                    "the scan '{}' has a point that is not a number, at point {i}",
                    self.name
                )));
            }
        }
        Ok(())
    }
}

/// Smallest and largest of the points, or None when there are none.
pub fn bbox(points: impl Iterator<Item = Vec3>) -> Option<(Vec3, Vec3)> {
    let mut lo = Vec3::splat(f64::INFINITY);
    let mut hi = Vec3::splat(f64::NEG_INFINITY);
    let mut any = false;
    for p in points {
        any = true;
        lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    if any {
        Some((lo, hi))
    } else {
        None
    }
}

fn bbox_centre(points: impl Iterator<Item = Vec3>) -> Option<Vec3> {
    bbox(points).map(|(lo, hi)| (lo + hi) * 0.5)
}

/// Keep one point for every cell of a grid at the given spacing. The first
/// point of each cell in the order of the scan is the one that is kept.
pub fn thin_indices(points: &[Vec3], spacing: f64) -> Vec<u32> {
    if spacing <= 0.0 {
        return (0..points.len() as u32).collect();
    }
    let mut cells: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut kept = Vec::new();
    for (i, p) in points.iter().enumerate() {
        let key = (
            (p.x / spacing).floor() as i64,
            (p.y / spacing).floor() as i64,
            (p.z / spacing).floor() as i64,
        );
        if cells.insert(key, i as u32).is_none() {
            kept.push(i as u32);
        }
    }
    kept
}

/// One node of the search tree.
#[derive(Clone, Copy, Debug)]
struct KdNode {
    /// 0, 1, 2 for a split; 3 for a leaf.
    axis: u8,
    split: f64,
    left: i32,
    right: i32,
    start: u32,
    count: u32,
}

/// A search tree of our own for three dimensional points: splits on the axis
/// with the widest spread, keeps the points in one order.
#[derive(Clone, Debug)]
pub struct KdTree {
    points: Vec<Vec3>,
    order: Vec<u32>,
    nodes: Vec<KdNode>,
    leaf_size: usize,
}

impl KdTree {
    /// Build the tree over the given points.
    pub fn build(points: Vec<Vec3>, leaf_size: usize) -> KdTree {
        let leaf = leaf_size.max(1);
        let n = points.len();
        let mut order: Vec<u32> = (0..n as u32).collect();
        let mut nodes = Vec::new();
        if n > 0 {
            build_node(&points, &mut order, 0, n, leaf, &mut nodes);
        }
        KdTree { points, order, nodes, leaf_size: leaf }
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// How many points a leaf holds.
    pub fn leaf_size(&self) -> usize {
        self.leaf_size
    }

    /// The point with the given index.
    pub fn point(&self, i: u32) -> Vec3 {
        self.points[i as usize]
    }

    /// The closest point within the given distance, and how far it is.
    pub fn nearest(&self, p: Vec3, max_dist: f64) -> Option<(u32, f64)> {
        if self.nodes.is_empty() {
            return None;
        }
        let limit = if max_dist.is_finite() && max_dist > 0.0 {
            max_dist
        } else {
            f64::INFINITY
        };
        self.nearest_but(p, limit, u32::MAX)
    }

    /// The closest other point to point `i` within the given distance, and how
    /// far it is.
    pub fn nearest_other(&self, i: u32, max_dist: f64) -> Option<(u32, f64)> {
        self.nearest_but(self.points[i as usize], max_dist, i)
    }

    fn nearest_but(&self, p: Vec3, limit: f64, but: u32) -> Option<(u32, f64)> {
        let mut best: Option<(f64, u32)> = None;
        let mut best_d2 = limit * limit;
        self.search(0, p, but, &mut best, &mut best_d2);
        best.map(|(d2, i)| (i, d2.sqrt()))
    }

    fn search(&self, node_id: i32, p: Vec3, but: u32, best: &mut Option<(f64, u32)>, best_d2: &mut f64) {
        let node = &self.nodes[node_id as usize];
        if node.left < 0 {
            for i in node.start..(node.start + node.count) {
                let idx = self.order[i as usize];
                let d2 = (self.points[idx as usize] - p).norm2();
                if d2 <= *best_d2 && idx != but {
                    *best_d2 = d2;
                    *best = Some((d2, idx));
                }
            }
            return;
        }
        let d = p.component(node.axis) - node.split;
        let (near, far) = if d <= 0.0 { (node.left, node.right) } else { (node.right, node.left) };
        self.search(near, p, but, best, best_d2);
        if d * d <= *best_d2 {
            self.search(far, p, but, best, best_d2);
        }
    }

    /// Every point within the given radius, and how far each one is.
    pub fn within_radius(&self, p: Vec3, radius: f64) -> Vec<(u32, f64)> {
        let mut out = Vec::new();
        self.within_radius_into(p, radius, &mut out);
        out
    }

    /// [`KdTree::within_radius`] into a list that is used again.
    pub fn within_radius_into(&self, p: Vec3, radius: f64, out: &mut Vec<(u32, f64)>) {
        out.clear();
        if self.nodes.is_empty() || radius <= 0.0 {
            return;
        }
        self.collect(0, p, radius * radius, out);
    }

    /// The points the tree was built over, in their own order.
    pub fn points(&self) -> &[Vec3] {
        &self.points
    }

    /// How far the points `near` spread, as variances along their own three
    /// axes: the smallest first, which is across a flat patch.
    pub fn spreads(&self, near: &[(u32, f64)]) -> [f64; 3] {
        sym3_eigen(&covariance(&self.points, near, mean_of(&self.points, near))).0.map(f64::abs)
    }

    fn collect(&self, node_id: i32, p: Vec3, r2: f64, out: &mut Vec<(u32, f64)>) {
        let node = &self.nodes[node_id as usize];
        if node.left < 0 {
            for i in node.start..(node.start + node.count) {
                let idx = self.order[i as usize];
                let d2 = (self.points[idx as usize] - p).norm2();
                if d2 <= r2 {
                    out.push((idx, d2.sqrt()));
                }
            }
            return;
        }
        let d = p.component(node.axis) - node.split;
        // the branch the point is on is always looked at; the other one only
        // when the split plane is close enough that it can hold something
        if d <= 0.0 {
            self.collect(node.left, p, r2, out);
            if d * d <= r2 {
                self.collect(node.right, p, r2, out);
            }
        } else {
            self.collect(node.right, p, r2, out);
            if d * d <= r2 {
                self.collect(node.left, p, r2, out);
            }
        }
    }

}

fn build_node(
    points: &[Vec3],
    order: &mut [u32],
    start: usize,
    end: usize,
    leaf: usize,
    nodes: &mut Vec<KdNode>,
) -> i32 {
    let count = end - start;
    if count <= leaf {
        let id = nodes.len() as i32;
        nodes.push(KdNode {
            axis: 3,
            split: 0.0,
            left: -1,
            right: -1,
            start: start as u32,
            count: count as u32,
        });
        return id;
    }
    let mut lo = Vec3::splat(f64::INFINITY);
    let mut hi = Vec3::splat(f64::NEG_INFINITY);
    for &pi in &order[start..end] {
        let p = points[pi as usize];
        lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    let ext = hi - lo;
    let axis = if ext.x >= ext.y && ext.x >= ext.z {
        0u8
    } else if ext.y >= ext.z {
        1u8
    } else {
        2u8
    };
    let mid = start + count / 2;
    order[start..end].select_nth_unstable_by(count / 2, |&a, &b| {
        points[a as usize]
            .component(axis)
            .partial_cmp(&points[b as usize].component(axis))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let split = points[order[mid] as usize].component(axis);
    let id = nodes.len() as i32;
    nodes.push(KdNode { axis, split, left: -1, right: -1, start: 0, count: 0 });
    // the point in the middle stays in the right hand side, so that no point
    // is left out of the tree
    let left = build_node(points, order, start, mid, leaf, nodes);
    let right = build_node(points, order, mid, end, leaf, nodes);
    nodes[id as usize].left = left;
    nodes[id as usize].right = right;
    id
}

/// What to build when making an index of a scan.
#[derive(Clone, Copy, Debug)]
pub struct IndexOptions {
    /// How many points a leaf of the search tree holds.
    pub leaf_size: usize,
    /// The radius for the normals. None means no normals.
    pub normal_radius: Option<f64>,
    /// How many neighbours a point needs before it gets a normal.
    pub min_neighbours: usize,
}

/// The working copy of a scan: a search tree, normals and flatness.
#[derive(Clone, Debug)]
pub struct CloudIndex {
    pub points: Vec<Vec3>,
    pub tree: KdTree,
    pub normals: Option<Vec<Vec3>>,
    /// How flat the neighbourhood of each point is: 0 for a plane, near 1 for
    /// a scatter such as vegetation.
    pub flatness: Option<Vec<f32>>,
}

impl CloudIndex {
    /// Build the index of a scan. The points stay in the scan's own frame.
    pub fn build(cloud: &Cloud, options: &IndexOptions) -> Result<CloudIndex> {
        match CloudIndex::build_watched(cloud, options, &Watch::never()) {
            Some(built) => built,
            None => unreachable!("nobody can stop this run"),
        }
    }

    /// [`CloudIndex::build`], with progress and Cancel: None when the user
    /// stopped it.
    pub fn build_watched(cloud: &Cloud, options: &IndexOptions, watch: &Watch<'_>) -> Option<Result<CloudIndex>> {
        if let Err(e) = cloud.check_numbers() {
            return Some(Err(e));
        }
        let points = cloud.points();
        if watch.stopped() {
            return None;
        }
        let tree = KdTree::build(points.clone(), options.leaf_size);
        let (mut normals, mut flatness) = (None, None);
        if let Some(radius) = options.normal_radius {
            // the scanner is known when the scan says where it is: then every
            // normal looks towards it
            let scanner = cloud.scanner_known().then(|| cloud.origin());
            // the tree is the small part of the work
            let rest = watch.part(0.1, 1.0);
            let (n, f) = compute_normals_facing(&points, &tree, radius, options.min_neighbours, scanner, &rest)?;
            normals = Some(n);
            flatness = Some(f);
        }
        if watch.stopped() {
            return None;
        }
        watch.at(1.0);
        Some(Ok(CloudIndex { points, tree, normals, flatness }))
    }

    /// The closest point within the given distance.
    pub fn nearest(&self, p: Vec3, max_dist: f64) -> Option<(u32, f64)> {
        self.tree.nearest(p, max_dist)
    }

    /// The normal of a point, when the index has normals.
    pub fn normal(&self, i: u32) -> Option<Vec3> {
        self.normals.as_ref().and_then(|n| n.get(i as usize).copied())
    }

    /// The flatness of a point, when the index has it.
    pub fn flatness_at(&self, i: u32) -> Option<f32> {
        self.flatness.as_ref().and_then(|f| f.get(i as usize).copied())
    }
}

/// The plane through a patch of points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    /// Square to the plane. Only a line: which way it points says nothing.
    pub normal: Vec3,
    /// The spread square to the plane as a share of the widest spread, both
    /// as variances: 0 for a plane, near 1 for a scatter.
    pub flatness: f64,
    /// The narrower spread in the plane as a share of the widest one: 0 for
    /// points on a line, which have no normal, near 1 for a round patch.
    pub breadth: f64,
}

/// The one calculation of a normal: the plane through the points `near`.
pub fn patch(points: &[Vec3], near: &[(u32, f64)]) -> Patch {
    let mean = mean_of(points, near);
    let cov = covariance(points, near, mean);
    let (vals, vecs) = sym3_eigen(&cov);
    // the smallest eigenvalue belongs to the normal: its eigenvector is the
    // first column of the matrix
    let normal = Vec3::new(vecs.m[0], vecs.m[3], vecs.m[6]);
    let big = vals[2].abs().max(1e-30);
    Patch { normal, flatness: vals[0].abs() / big, breadth: vals[1].abs() / big }
}

/// The normal of a patch at `at`, turned to the side it is seen from: towards
/// the scanner when it is known. When it is not, the side is picked by a fixed
/// rule and means nothing.
pub fn turned(normal: Vec3, at: Vec3, scanner: Option<Vec3>) -> Vec3 {
    match scanner {
        Some(s) if normal.dot(s - at) < 0.0 => -normal,
        Some(_) => normal,
        None => side_of_line(normal),
    }
}

/// Normals from the neighbours within the radius, and how flat each
/// neighbourhood is, with the normal looking the way the scanner looks.
///
/// A scanner only sees the side of a surface that faces it, so when the
/// scanner is known every normal looks towards the scanner: that is the
/// side the surveyor can trust, and the front of a wall is told from its
/// back. When the scanner is not known the normal is only a line: which way
/// it points says nothing at all, and nothing may depend on it.
fn compute_normals_facing(
    points: &[Vec3],
    tree: &KdTree,
    radius: f64,
    min_neighbours: usize,
    scanner: Option<Vec3>,
    watch: &Watch<'_>,
) -> Option<(Vec<Vec3>, Vec<f32>)> {
    let one = |p: &Vec3| {
        let near = tree.within_radius(*p, radius);
        if near.len() < min_neighbours {
            return (Vec3::ZERO, 1.0);
        }
        let patch = patch(points, &near);
        (turned(patch.normal, *p, scanner), patch.flatness as f32)
    };
    let (mut normals, mut flatness) = (Vec::with_capacity(points.len()), Vec::with_capacity(points.len()));
    for block in points.chunks(BLOCK) {
        if watch.stopped() {
            return None;
        }
        let computed: Vec<(Vec3, f32)> = block.par_iter().map(one).collect();
        for (n, f) in computed {
            normals.push(n);
            flatness.push(f);
        }
        watch.at(normals.len() as f64 / points.len() as f64);
    }
    Some((normals, flatness))
}

/// How many points are worked between two looks at the Cancel flag. It is a
/// step of the work, not a value of a scan.
const BLOCK: usize = 1 << 16;

/// A part of a normal smaller than this part of the biggest part of it is
/// not enough to say which way the surface looks.
const SIDE_SHARE: f64 = 0.1;

/// Which way a normal looks when the scanner is not known.
///
/// The side of a surface is not known then: the normal is only a line. The
/// crate still has to pick a side, so that the answer is the same every time
/// and so that nothing in it depends on which way the line happens to point.
/// The part of the normal that is bigger than the uncertainty of the normal
/// itself is the part that can be trusted to say which way the surface looks,
/// and the first such part in the world axes decides: up, then east, then
/// north.
fn side_of_line(mut n: Vec3) -> Vec3 {
    // A part of the normal that is a tenth of the biggest part is not
    // enough to say which way the surface looks: the eigen solver is not
    // exact, and on a flat surface the smallest eigenvalue is very small.
    let limit = n.norm().max(1e-30) * SIDE_SHARE;
    if n.z.abs() > limit {
        if n.z < 0.0 {
            n = -n;
        }
    } else if n.x.abs() > limit {
        if n.x < 0.0 {
            n = -n;
        }
    } else if n.y < 0.0 {
        n = -n;
    }
    n
}

fn mean_of(points: &[Vec3], near: &[(u32, f64)]) -> Vec3 {
    let mut mean = Vec3::ZERO;
    for (i, _) in near {
        mean += points[*i as usize];
    }
    mean = mean / (near.len() as f64);
    mean
}

fn covariance(points: &[Vec3], near: &[(u32, f64)], mean: Vec3) -> Mat3 {
    let mut cov = Mat3::new([0.0; 9]);
    for (i, _) in near {
        let d = points[*i as usize] - mean;
        cov = cov + Mat3::outer(d, d);
    }
    cov
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_is_the_scanner_when_it_is_known() {
        let cloud = Cloud::from_f64("s", vec![[1.0, 2.0, 3.0], [2.0, 2.0, 3.0]], Some(Vec3::new(1.0, 2.0, 3.0)));
        assert!(cloud.scanner_known());
        assert_eq!(cloud.origin(), Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(cloud.point(0), Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn origin_is_the_middle_when_the_scanner_is_unknown() {
        let cloud = Cloud::from_f64("s", vec![[0.0, 0.0, 0.0], [10.0, 4.0, 2.0]], None);
        assert!(!cloud.scanner_known());
        assert_eq!(cloud.origin(), Vec3::new(5.0, 2.0, 1.0));
    }

    /// A cloud of the drawing is already in its place.
    #[test]
    fn a_placed_cloud_stays_where_it_is() {
        let at = [500_012.25, 6_900_003.5, 41.125];
        for scanner in [None, Some(Vec3::new(500_000.0, 6_900_000.0, 40.0))] {
            let cloud = Cloud::placed("s", vec![at, [500_020.0, 6_900_000.0, 40.0]], scanner);
            assert!((cloud.world_point(cloud.point(0)) - Vec3::from_array(at)).norm() < 1e-8);
        }
    }

    #[test]
    fn the_scale_acts_on_plan_only() {
        let mut cloud = Cloud::from_f64(
            "s",
            vec![[100.0, 0.0, 30.0], [100.0, 0.0, 32.0]],
            Some(Vec3::ZERO),
        );
        cloud.set_pose(Pose { rotation: Mat3::IDENTITY, shift: Vec3::new(500_000.0, 6_900_000.0, 100.0) });
        cloud.set_scale_value(0.9996);
        let a = cloud.world_point(cloud.point(0));
        let b = cloud.world_point(cloud.point(1));
        assert!((a.x - (500_000.0 + 99.96)).abs() < 1e-9);
        assert!((a.z - 130.0).abs() < 1e-9);
        // the height difference is exactly what it was
        assert!((b.z - a.z - 2.0).abs() < 1e-12);
    }

    #[test]
    fn the_scale_turns_about_the_scanner_and_not_about_zero() {
        let mut cloud = Cloud::from_f64("s", vec![[100.0, 0.0, 0.0]], Some(Vec3::ZERO));
        cloud.set_pose(Pose { rotation: Mat3::IDENTITY, shift: Vec3::new(10.0, 0.0, 0.0) });
        cloud.set_scale_value(0.9996);
        let p = cloud.world_point(cloud.point(0));
        // the scanner itself has not moved
        assert!((p.x - (10.0 + 99.96)).abs() < 1e-9);
    }

    #[test]
    fn the_tree_finds_the_closest_point() {
        let points: Vec<Vec3> = (0..100).map(|i| Vec3::new(i as f64, 0.0, 0.0)).collect();
        let tree = KdTree::build(points, 4);
        let (idx, dist) = tree.nearest(Vec3::new(10.4, 0.0, 0.0), 1.0).expect("a point");
        assert_eq!(idx, 10);
        assert!((dist - 0.4).abs() < 1e-12);
        assert!(tree.nearest(Vec3::new(10.4, 0.0, 0.0), 0.1).is_none());
    }

    #[test]
    fn thinning_keeps_one_point_for_every_cell() {
        let points: Vec<Vec3> = (0..1000)
            .map(|i| Vec3::new((i % 10) as f64 * 0.01, (i / 10) as f64 * 0.01, 0.0))
            .collect();
        let kept = thin_indices(&points, 0.05);
        assert!(kept.len() < points.len());
        // no two kept points share a cell
        let mut cells: Vec<(i64, i64, i64)> = Vec::new();
        for &i in &kept {
            let p = points[i as usize];
            let key = (
                (p.x / 0.05).floor() as i64,
                (p.y / 0.05).floor() as i64,
                (p.z / 0.05).floor() as i64,
            );
            assert!(!cells.contains(&key));
            cells.push(key);
        }
    }

    #[test]
    fn normals_on_a_plane_point_up_and_the_plane_is_flat() {
        let points: Vec<Vec3> = (0..400)
            .map(|i| Vec3::new((i % 20) as f64 * 0.1, (i / 20) as f64 * 0.1, 2.0))
            .collect();
        let tree = KdTree::build(points.clone(), 8);
        let (normals, flatness) = compute_normals_facing(&points, &tree, 0.35, 5, None, &Watch::never()).expect("not stopped");
        let n = normals[200];
        assert!(n.z.abs() > 0.99, "normal should be up, got {n:?}");
        assert!(flatness[200] < 0.05, "a plane should be flat, got {}", flatness[200]);
    }

    #[test]
    fn vegetation_is_not_flat() {
        let mut seed = 12345u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f64 / (1u64 << 31) as f64) - 0.5
        };
        let points: Vec<Vec3> = (0..400)
            .map(|_| Vec3::new(next() * 2.0, next() * 2.0, next() * 2.0))
            .collect();
        let tree = KdTree::build(points.clone(), 8);
        let (_normals, flatness) = compute_normals_facing(&points, &tree, 0.5, 5, None, &Watch::never()).expect("not stopped");
        assert!(flatness[200] > 0.2, "a scatter should not be flat, got {}", flatness[200]);
    }

    #[test]
    fn a_point_that_is_not_a_number_is_named_in_plain_words() {
        let cloud = Cloud::from_f64("s", vec![[0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0]], None);
        let err = cloud.check_numbers().expect_err("should complain");
        assert!(err.message.contains("not a number"), "{}", err.message);
        assert!(err.message.contains("s"), "{}", err.message);
    }

    #[test]
    fn an_empty_scan_says_so() {
        let cloud = Cloud::from_f64("empty", Vec::new(), None);
        assert!(cloud.is_empty());
    }
}
