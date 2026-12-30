// The steps of a run the plain way: every point looked at, one after the
// other, as each step is described. The fast steps have to give the same.

use super::buildings::{detect_buildings, BuildingSettings};
use super::csf::{self, ClothSettings, PlaneFitSettings};
use super::noise;
use super::parts;
use super::plane::fit_plane;
use super::points::{Class, GridIndex, Origin, Point, PointCloud};
use super::sums::Sums;
use super::surface::GroundSurface;
use super::test_support::{settings, Rng, EASTING, NORTHING};
use super::tree::Tree;
use super::watch::Watch;

/// A yard of 14 by 14 m: ground that rises, a kerb, a wall, a bush, a car, a
/// building with a flat and a sloping roof, points in the air and under the
/// ground, points at the same place and points without a number.
fn yard(per_square: f64, seed: u64) -> Vec<Point> {
    let mut rng = Rng::new(seed);
    let mut points = Vec::new();
    let mut add = |rng: &mut Rng, area: f64, place: &dyn Fn(&mut Rng) -> [f64; 3]| {
        for _ in 0..(area * per_square).ceil() as usize {
            let [e, n, h] = place(rng);
            points.push(Point::new(EASTING + e, NORTHING + n, h + rng.between(-0.01, 0.01)));
        }
    };
    let ground = |e: f64| 0.05 * e + if e > 6.0 { 0.15 } else { 0.0 };
    add(&mut rng, 196.0, &|r| {
        let e = r.between(0.0, 14.0);
        [e, r.between(0.0, 14.0), ground(e)]
    });
    add(&mut rng, 8.0, &|r| [2.0, r.between(0.0, 4.0), r.between(0.0, 2.0)]);
    add(&mut rng, 6.0, &|r| [r.between(3.0, 5.0), r.between(10.0, 12.0), r.between(0.2, 1.8)]);
    add(&mut rng, 8.0, &|r| [r.between(3.0, 5.0), r.between(4.0, 8.0), 1.6]);
    add(&mut rng, 24.0, &|r| [r.between(7.0, 13.0), r.between(4.0, 8.0), 3.5]);
    add(&mut rng, 24.0, &|r| {
        let n = r.between(8.0, 12.0);
        [r.between(7.0, 13.0), n, 3.5 + 0.4 * (n - 8.0)]
    });
    add(&mut rng, 21.0, &|r| [r.between(7.0, 13.0), 4.0, r.between(0.0, 3.5)]);
    for k in 0..6 {
        let (e, n) = (rng.between(0.0, 14.0), rng.between(0.0, 14.0));
        points.push(Point::new(EASTING + e, NORTHING + n, if k < 3 { 20.0 } else { -4.0 }));
    }
    // in no order, as a scan comes
    for k in (1..points.len()).rev() {
        points.swap(k, (rng.next_f64() * (k + 1) as f64) as usize);
    }
    let twice = points[5];
    points.push(twice);
    points.push(Point::new(f64::NAN, NORTHING, 1.0));
    points.push(Point::new(EASTING + 1.0, NORTHING + 1.0, f64::NAN));
    points
}

/// The same yard on a grid, so that many distances are equal.
fn squared(points: &[Point]) -> Vec<Point> {
    let round = |v: f64| (v * 4.0).round() / 4.0;
    points.iter().map(|p| Point::new(round(p.e), round(p.n), round(p.h))).collect()
}

fn clouds() -> Vec<Vec<Point>> {
    let thin = yard(3.0, 7);
    vec![squared(&thin), thin, yard(12.0, 8), yard(25.0, 9)]
}

fn tree_of(points: &[Point]) -> Tree {
    Tree::build(points, PointCloud::new(points.to_vec()).origin, 1.0)
}

fn is_number(p: &Point) -> bool {
    p.e.is_finite() && p.n.is_finite() && p.h.is_finite()
}

fn beside(a: &Point, b: &Point, radius: f64) -> bool {
    (a.e - b.e).powi(2) + (a.n - b.n).powi(2) <= radius * radius
}

/// By the place in the tree to by the place in the cloud, and back.
fn by_cloud(tree: &Tree, points: usize, values: &[bool]) -> Vec<bool> {
    let mut out = vec![false; points];
    tree.spots.iter().zip(values).for_each(|(spot, value)| out[spot.i as usize] = *value);
    out
}

fn by_tree(tree: &Tree, values: &[bool]) -> Vec<bool> {
    tree.spots.iter().map(|spot| values[spot.i as usize]).collect()
}

fn differ(a: &[bool], b: &[bool]) -> Vec<usize> {
    assert_eq!(a.len(), b.len());
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

#[test]
fn the_nearest_few_are_those_of_a_look_at_every_point() {
    let settings = settings().noise;
    let (k, radius) = (settings.neighbours.get(), settings.radius);
    for points in clouds() {
        let cloud = PointCloud::new(points);
        let points = &cloud.points;
        let index = GridIndex::build(points, super::params::CellSize::new(1.0), cloud.origin);
        let fast = noise::look_around(&tree_of(points), points.len(), &settings, &Watch::never()).unwrap();
        for (i, p) in points.iter().enumerate().filter(|(_, p)| is_number(p)) {
            // the order of the grid decides between two at the same distance
            let mut near: Vec<(f64, usize)> = index
                .within_radius(points, i, radius)
                .into_iter()
                .map(|j| j as usize)
                .filter(|&j| j != i && is_number(&points[j]))
                .map(|j| (points[j], j))
                .map(|(q, j)| (((q.e - p.e).powi(2) + (q.n - p.n).powi(2) + (q.h - p.h).powi(2)).sqrt(), j))
                .collect();
            let close = near.iter().filter(|n| n.0 <= radius.get()).count();
            assert_eq!(fast.alone[i], close < settings.min_neighbours.get(), "point {i}");
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            near.truncate(k);
            let mean = (!near.is_empty()).then(|| near.iter().map(|n| n.0).sum::<f64>() / near.len() as f64);
            // but for the rounding of the sum
            assert_eq!(fast.means[i].is_some(), mean.is_some(), "point {i}");
            assert!((fast.means[i].unwrap_or(0.0) - mean.unwrap_or(0.0)).abs() < 1e-12, "point {i}");
            let mut heights: Vec<f64> = near.iter().map(|n| points[n.1].h).collect();
            heights.sort_by(f64::total_cmp);
            let low = !heights.is_empty() && p.h < heights[heights.len() / 2] - settings.drop.get();
            assert_eq!(fast.low[i], low, "point {i}");
        }
    }
}

/// The largest part of the ground, less the points that hang over a gap.
fn plain_candidates(points: &[Point], settings: &ClothSettings) -> Vec<bool> {
    let radius = settings.search_radius.get();
    let mut part = vec![usize::MAX; points.len()];
    let mut sizes = Vec::new();
    for first in 0..points.len() {
        if part[first] != usize::MAX || !is_number(&points[first]) {
            continue;
        }
        let id = sizes.len();
        part[first] = id;
        let mut open = vec![first];
        let mut size = 0;
        while let Some(i) = open.pop() {
            size += 1;
            let p = points[i];
            for (j, q) in points.iter().enumerate() {
                let run = ((q.e - p.e).powi(2) + (q.n - p.n).powi(2)).sqrt();
                if part[j] == usize::MAX && beside(&p, q, radius) && (q.h - p.h).abs() <= settings.max_slope.get() * run + csf::SLOPE_SLACK {
                    part[j] = id;
                    open.push(j);
                }
            }
        }
        sizes.push(size);
    }
    let most = sizes.iter().max().copied().unwrap_or(0);
    let ground = sizes.iter().position(|size| *size == most).unwrap();
    let mut held: Vec<bool> = part.iter().map(|id| *id == ground).collect();
    loop {
        let mut removed = false;
        for i in 0..points.len() {
            let hangs = |j: usize| held[j] && beside(&points[i], &points[j], settings.support_radius.get()) && points[i].h - points[j].h > settings.threshold.get();
            if held[i] && (0..points.len()).any(hangs) {
                held[i] = false;
                removed = true;
            }
        }
        if !removed {
            return held;
        }
    }
}

#[test]
fn what_holds_up_the_cloth_is_that_of_a_look_at_every_point() {
    let settings = settings().csf;
    for points in clouds() {
        let tree = tree_of(&points);
        let used = vec![true; tree.spots.len()];
        let part = parts::largest(&tree, &used, |_| true, settings.search_radius.get(), settings.max_slope.get(), &Watch::never()).unwrap();
        let fast = csf::without_hanging(points.len(), &tree, part, &settings, &Watch::never()).unwrap();
        let plain = plain_candidates(&points, &settings);
        assert_eq!(differ(&by_cloud(&tree, points.len(), &fast), &plain), Vec::<usize>::new());
        assert!(plain.iter().any(|held| *held) && plain.iter().any(|held| !held));
    }
}

fn plain_fit(points: &[Point], ground: &mut [bool], threshold: f64, settings: PlaneFitSettings) {
    for _ in 0..settings.passes.get() {
        for i in 0..points.len() {
            if ground[i] || !is_number(&points[i]) {
                continue;
            }
            let near: Vec<[f64; 3]> = (0..points.len())
                .filter(|&j| ground[j] && beside(&points[i], &points[j], settings.radius.get()))
                .map(|j| [points[j].e, points[j].n, points[j].h])
                .collect();
            let at = [points[i].e, points[i].n, points[i].h];
            ground[i] = near.len() >= settings.min_points.get() && fit_plane(&near).is_some_and(|plane| plane.distance(&at) <= threshold);
        }
    }
}

#[test]
fn the_plane_fit_is_that_of_one_point_after_the_other() {
    let settings = settings().csf;
    let fit = settings.plane_fit.unwrap();
    for (points, threshold) in clouds().into_iter().flat_map(|cloud| [(cloud.clone(), 0.5), (cloud, 0.05)]) {
        let tree = tree_of(&points);
        // Only a strip is ground at first, so that it grows from point to
        // point and from pass to pass.
        let mut plain: Vec<bool> = points.iter().map(|p| p.e < EASTING + 3.0 && p.h.abs() < 0.3).collect();
        let used = vec![true; tree.spots.len()];
        let start = by_tree(&tree, &plain);
        let before = plain.iter().filter(|g| **g).count();
        let fast = csf::fit_planes(points.len(), &tree, &used, start, threshold, fit, &Watch::never()).unwrap();
        plain_fit(&points, &mut plain, threshold, fit);
        assert_eq!(differ(&by_cloud(&tree, points.len(), &fast), &plain), Vec::<usize>::new());
        assert!(plain.iter().filter(|g| **g).count() > 2 * before, "nothing was added");
    }
}

#[test]
fn a_hole_in_the_cloth_is_filled_as_by_going_over_all_nodes_again_and_again() {
    let (cols, rows) = (23, 17);
    let mut rng = Rng::new(3);
    for share in [0.002, 0.01, 0.1, 0.6] {
        let mut landed: Vec<bool> = (0..cols * rows).map(|node| node == 200 || rng.next_f64() < share).collect();
        let mut height: Vec<f64> = (0..cols * rows).map(|_| rng.between(-3.0, 3.0)).collect();
        let (mut fast_height, mut fast_landed) = (height.clone(), landed.clone());
        csf::fill_holes(&mut fast_height, &mut fast_landed, cols, rows);
        while landed.iter().any(|l| !l) {
            for node in 0..cols * rows {
                let (i, j) = (node % cols, node / cols);
                let near: Vec<f64> = [(i > 0, -1), (i + 1 < cols, 1), (j > 0, -(cols as isize)), (j + 1 < rows, cols as isize)]
                    .into_iter()
                    .filter(|(inside, _)| *inside)
                    .map(|(_, step)| (node as isize + step) as usize)
                    .filter(|&other| landed[other])
                    .map(|other| height[other])
                    .collect();
                if !landed[node] && !near.is_empty() {
                    height[node] = near.iter().sum::<f64>() / near.len() as f64;
                    landed[node] = true;
                }
            }
        }
        assert_eq!(fast_height, height);
        assert_eq!(fast_landed, landed);
    }
}

/// One plane after the other, in the order of the cloud.
fn plain_buildings(points: &[Point], surface: &GroundSurface, settings: &BuildingSettings) -> Vec<bool> {
    let candidates: Vec<usize> = (0..points.len())
        .filter(|&i| is_number(&points[i]) && surface.height_at(points[i].e, points[i].n).is_some_and(|ground| points[i].h - ground > settings.min_height.get()))
        .collect();
    let at = |i: usize| [points[i].e, points[i].n, points[i].h];
    let fit = |group: &[usize]| (group.len() >= settings.min_points.get()).then(|| fit_plane(&group.iter().map(|&i| at(i)).collect::<Vec<_>>())).flatten();
    let (radius, most) = (settings.neighbourhood.get(), settings.flatness.get());
    let mut accepted = vec![false; points.len()];
    'seeds: for &seed in &candidates {
        if accepted[seed] {
            continue;
        }
        let near: Vec<usize> = candidates.iter().copied().filter(|&j| beside(&points[seed], &points[j], radius)).collect();
        let Some(mut plane) = fit(&near).filter(|plane| plane.rms <= most) else { continue };
        let mut group = Vec::new();
        for _ in 0..settings.min_points.get() {
            group = near.iter().copied().filter(|&j| plane.distance(&at(j)) <= most).collect();
            if group.len() < settings.min_points.get() {
                continue 'seeds;
            }
            let Some(next) = fit(&group) else { break };
            let moved = (0..3).map(|k| (next.normal[k] - plane.normal[k]).abs()).sum::<f64>() + (next.rms - plane.rms).abs();
            plane = next;
            if moved < 1e-6 {
                break;
            }
        }
        if plane.rms > most {
            continue;
        }
        let mut left: Vec<usize> = candidates.iter().copied().filter(|j| plane.distance(&at(*j)) <= most && !group.contains(j)).collect();
        let mut k = 0;
        while k < group.len() {
            let from = points[group[k]];
            left.retain(|&j| {
                let joins = beside(&from, &points[j], radius);
                if joins {
                    group.push(j);
                }
                !joins
            });
            k += 1;
        }
        if fit(&group).is_some_and(|whole| whole.diameter >= settings.min_size.get() && whole.rms <= most) {
            group.iter().for_each(|&i| accepted[i] = true);
        }
    }
    accepted
}

#[test]
fn the_buildings_are_those_of_one_plane_after_the_other() {
    let flat = GroundSurface::from_ground_points(&squared(&yard(4.0, 1)).into_iter().map(|p| Point::new(p.e, p.n, 0.0)).filter(is_number).collect::<Vec<_>>(), settings().surface_cell);
    let mut loose = settings().buildings;
    let mut tight = loose;
    tight.flatness = super::params::BuildingFlatness::new(0.05);
    tight.neighbourhood = super::params::Radius::new(1.0);
    tight.min_size = super::params::BuildingMinSize::new(4.0);
    loose.min_height = super::params::BuildingMinHeight::new(1.0);
    for (points, settings) in clouds().into_iter().flat_map(|cloud| [(cloud.clone(), loose), (cloud, tight)]) {
        let mut fast = points.clone();
        detect_buildings(&mut fast, &tree_of(&points), &flat, &settings, &Watch::never()).unwrap();
        let fast: Vec<bool> = fast.iter().map(|p| p.class == Class::Building).collect();
        let plain = plain_buildings(&points, &flat, &settings);
        assert_eq!(differ(&fast, &plain), Vec::<usize>::new());
        assert!(plain.iter().any(|b| *b) || settings == tight, "no building in the yard");
    }
}

/// Where a cloud is so dense that small nodes are taken as one, the plane is
/// still that of all the points but for a hair.
#[test]
fn a_plane_through_very_many_points_is_that_of_all_of_them() {
    let mut rng = Rng::new(11);
    let points: Vec<Point> = (0..20_000)
        .map(|_| {
            let (e, n) = (rng.between(0.0, 2.0), rng.between(0.0, 2.0));
            Point::new(EASTING + e, NORTHING + n, 0.3 * e - 0.1 * n + rng.between(-0.004, 0.004))
        })
        .collect();
    let tree = Tree::build(&points, Origin::new(EASTING, NORTHING), 1.0);
    let sums = Sums::new(&tree, vec![true; points.len()]);
    let middle = [EASTING + 1.0, NORTHING + 1.0, 0.2];
    let at = Point::new(middle[0], middle[1], middle[2]);
    let all: Vec<[f64; 3]> = points.iter().filter(|p| beside(p, &at, 0.8)).map(|p| [p.e, p.n, p.h]).collect();
    let near = sums.near(&middle, 0.8, None);
    assert!((near.count() as f64 / all.len() as f64 - 1.0).abs() < 0.01, "{} of {}", near.count(), all.len());
    let (fast, plain) = (near.plane().unwrap(), fit_plane(&all).unwrap());
    for e in [-0.8, 0.8] {
        for n in [-0.8, 0.8] {
            let corner = [middle[0] + e, middle[1] + n, middle[2]];
            assert!((fast.distance(&corner) - plain.distance(&corner)).abs() < 1e-4);
        }
    }
}
