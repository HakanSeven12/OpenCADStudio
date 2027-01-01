//! The index by place gives what reading everything gives, and reads little.

use super::*;
use ocs_geom::geom2d::{Arc, Circle};

/// A fixed run of numbers from 0 to 1.
fn numbers() -> impl FnMut() -> f64 {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn examined() -> usize {
    PLACES_EXAMINED.with(std::cell::Cell::get)
}

fn rectangle(x: f64, y: f64, width: f64, height: f64) -> Vec<[f64; 2]> {
    vec![
        [x, y],
        [x + width, y],
        [x + width, y + height],
        [x, y + height],
    ]
}

fn sides(ring: &[[f64; 2]]) -> Vec<Line> {
    (0..ring.len())
        .map(|index| Line {
            start: ring[index],
            end: ring[(index + 1) % ring.len()],
        })
        .collect()
}

fn source(segments: Vec<Line>) -> BoundarySource {
    BoundarySource {
        curves: segments.iter().cloned().map(Curve::Line).collect(),
        segments,
    }
}

/// Boxes of every size, from a point to most of the drawing, and some that
/// are not there.
#[test]
fn overlapping_boxes_are_the_ones_every_box_gives() {
    let mut next = numbers();
    let mut place = || {
        let size = 1000.0 * next().powi(6);
        let (x, y) = (next() * 1000.0 - 300.0, next() * 1000.0 - 300.0);
        let (width, height) = (size * next(), size * next());
        ([x, y], [x + width, y + height])
    };
    let boxes: Vec<_> = (0..600)
        .map(|index| (index % 50 != 7).then(&mut place))
        .collect();
    let by_place = BoxesByPlace::new(boxes.clone());
    for _ in 0..300 {
        let asked = place();
        let every: Vec<usize> = (0..boxes.len())
            .filter(|index| {
                boxes[*index].is_some_and(|(lo, hi)| {
                    (0..2).all(|axis| lo[axis] <= asked.1[axis] && hi[axis] >= asked.0[axis])
                })
            })
            .collect();
        assert_eq!(by_place.overlapping(asked), every);
    }
}

#[test]
fn no_boxes_and_one_point_are_places_too() {
    let everywhere = ([-9.0, -9.0], [9.0, 9.0]);
    assert!(BoxesByPlace::new(Vec::new())
        .overlapping(everywhere)
        .is_empty());
    let point = BoxesByPlace::new(vec![Some(([1.0, 1.0], [1.0, 1.0]))]);
    assert_eq!(point.overlapping(everywhere), vec![0]);
    // A box that only touches it counts.
    assert_eq!(point.overlapping(([1.0, 0.0], [2.0, 1.0])), vec![0]);
    assert!(point.overlapping(([2.0, 2.0], [3.0, 3.0])).is_empty());
    assert_eq!(box_of([[0.0, 0.0], [f64::NAN, 1.0]], 0.0), None);
}

/// Rectangles that share sides, each of them drawn by its own source and by
/// a source that holds them all, as a block reference does.
#[test]
fn sources_along_a_ring_are_the_ones_every_segment_gives() {
    let mut next = numbers();
    let rings: Vec<_> = (0..120)
        .map(|_| {
            let mut whole = |most: f64| (next() * most).floor();
            rectangle(whole(30.0), whole(30.0), 1.0 + whole(9.0), 1.0 + whole(9.0))
        })
        .collect();
    let mut sources: rustc_hash::FxHashMap<Handle, BoundarySource> = rings
        .iter()
        .enumerate()
        .map(|(index, ring)| (Handle::new(index as u64 + 2), source(sides(ring))))
        .collect();
    sources.insert(
        Handle::new(1),
        source(rings.iter().flat_map(|ring| sides(ring)).collect()),
    );
    let found = rings_source_handles(&rings, &sources);
    for (ring, found) in rings.iter().zip(&found) {
        let mut every: Vec<Handle> = sources
            .iter()
            .filter(|(_, source)| {
                sides(ring).into_iter().any(|edge| {
                    let length = (edge.end[0] - edge.start[0]).hypot(edge.end[1] - edge.start[1]);
                    source.segments.iter().any(|line| {
                        matches!(
                            segment_crossing(edge, *line, Tolerance::new(WELD_TOLERANCE)),
                            SegmentCrossing::Overlap { a, .. }
                                if (a[1] - a[0]).abs() * length > WELD_TOLERANCE
                        )
                    })
                })
            })
            .map(|(handle, _)| *handle)
            .collect();
        every.sort_by_key(|handle| handle.value());
        assert_eq!(*found, every);
        assert_eq!(ring_source_handles(ring, &sources), every);
    }
}

#[test]
fn unique_rings_keep_the_first_of_each_in_order() {
    let a = rectangle(0.0, 0.0, 2.0, 1.0);
    let b = rectangle(5.0, 0.0, 2.0, 1.0);
    let mut a_again = a.clone();
    a_again[0] = [-0.0, 0.0];
    let rings = [b.clone(), a.clone(), a_again, b.clone()];
    assert_eq!(unique_rings(&rings), vec![&b, &a]);
}

/// Ten times the rings took a hundred times as long when each ring was set
/// against every other.
#[test]
fn unique_rings_compares_few_of_them() {
    const RINGS: usize = 5000;
    let rings: Vec<_> = (0..RINGS)
        .map(|index| rectangle((index % 70) as f64, (index / 70) as f64, 0.5, 0.5))
        .collect();
    let before = examined();
    assert_eq!(unique_rings(rings.iter().chain(&rings)).len(), RINGS);
    let examined = examined() - before;
    assert!(
        examined <= 4 * RINGS,
        "{examined} comparisons for {RINGS} rings"
    );
}

/// Each hatch loop finds the loop that holds it, and the objects it came
/// from, near itself.
#[test]
fn paths_of_many_nested_loops_read_what_is_near_each() {
    const PAIRS: usize = 400;
    let mut rings = Vec::new();
    for index in 0..PAIRS {
        let (x, y) = ((index % 20) as f64 * 10.0, (index / 20) as f64 * 10.0);
        rings.push(rectangle(x, y, 8.0, 8.0));
        rings.push(rectangle(x + 2.0, y + 2.0, 3.0, 3.0));
    }
    let sources: rustc_hash::FxHashMap<Handle, BoundarySource> = [(
        Handle::new(1),
        source(rings.iter().flat_map(|ring| sides(ring)).collect()),
    )]
    .into_iter()
    .collect();
    let before = examined();
    let paths = new_hatch_paths(
        &rings,
        |_| HatchLoopSource::Selected,
        &[Handle::new(1)],
        &sources,
        1.0e-6,
    );
    let examined = examined() - before;
    assert_eq!(paths.len(), 2 * PAIRS);
    for pair in paths.chunks(2) {
        assert_eq!((pair[0].flags.bits(), pair[1].flags.bits()), (1, 16));
        assert_eq!(pair[0].edges.len(), 4);
    }
    assert!(
        examined <= 300 * rings.len(),
        "{examined} boxes were read for {} loops",
        rings.len()
    );
}

/// Lines, circles, arcs and a spline of one source, as a block reference
/// holds them: the curve found near an edge is the one all of them give.
#[test]
fn the_curve_of_an_edge_is_the_one_every_curve_gives() {
    let mut next = numbers();
    let mut curves: Vec<Curve> = Vec::new();
    for _ in 0..150 {
        let (x, y) = (next() * 100.0, next() * 100.0);
        let radius = 0.5 + next() * 4.0;
        curves.extend(sides(&rectangle(x, y, radius, radius * 1.5)).into_iter().map(Curve::Line));
        curves.push(Curve::Circle(Circle { centre: [y, x], radius }));
        curves.push(Curve::Arc(Arc {
            centre: [x, 100.0 - y],
            radius,
            start_angle: next() * 6.0,
            end_angle: next() * 6.0,
        }));
    }
    let rings: Vec<Vec<[f64; 2]>> = curves
        .iter()
        .filter(|curve| matches!(curve, Curve::Circle(_)))
        .map(|curve| {
            let mut ring = curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE);
            ring.pop();
            ring
        })
        .chain((0..40).map(|_| rectangle(next() * 100.0, next() * 100.0, 3.0, 2.0)))
        .collect();
    let sources = [(
        Handle::new(1),
        BoundarySource {
            segments: live_segments_for_curves(&curves, None, 1.0e-6),
            curves: curves.clone(),
        },
    )]
    .into_iter()
    .collect();
    let by_place = SourcesByPlace::new(&rings, &sources, 1.0e-6);
    for edge in rings.iter().flat_map(|ring| sides(ring)) {
        let middle = [0, 1].map(|axis| (edge.start[axis] + edge.end[axis]) * 0.5);
        let error = |curve: &Curve| -> f64 {
            [edge.start, middle, edge.end]
                .into_iter()
                .map(|point| distance_to(curve, point))
                .sum()
        };
        let every = curves
            .iter()
            .min_by(|left, right| error(left).total_cmp(&error(right)));
        assert_eq!(by_place.closest_curve(0, edge, 1.0e-6), every);
    }
}

/// The curves of a block are found by place too: each edge was set against
/// all of them.
#[test]
fn edges_of_one_source_with_many_curves_read_what_is_near_each() {
    const OUTLINES: usize = 1000;
    let rings: Vec<_> = (0..OUTLINES)
        .map(|index| rectangle((index % 40) as f64 * 10.0, (index / 40) as f64 * 10.0, 8.0, 6.0))
        .collect();
    let sources = [(
        Handle::new(1),
        source(rings.iter().flat_map(|ring| sides(ring)).collect()),
    )]
    .into_iter()
    .collect();
    let by_place = SourcesByPlace::new(&rings, &sources, 1.0e-6);
    let before = examined();
    for ring in &rings {
        let curves = by_place.edge_curves(ring, 1.0e-6);
        assert_eq!(curves, sides(ring).into_iter().map(|side| Some(Curve::Line(side))).collect::<Vec<_>>());
    }
    let examined = examined() - before;
    assert!(
        examined <= 200 * OUTLINES,
        "{examined} boxes were read for {OUTLINES} outlines"
    );
}
