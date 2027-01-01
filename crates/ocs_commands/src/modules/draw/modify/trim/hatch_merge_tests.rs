//! HATCHMERGE (#6524): one hatch over the areas of several.

use super::*;
use document::entities::{BoundaryEdge, CircularArcEdge, PolylineEdge};

fn ring(points: &[[f64; 2]]) -> BoundaryPath {
    let mut path = BoundaryPath::external();
    let points = points.iter().map(|p| Vector2::new(p[0], p[1])).collect();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(points, true)));
    path
}

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> BoundaryPath {
    ring(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

fn circle(x: f64, y: f64, radius: f64) -> BoundaryPath {
    let mut path = BoundaryPath::external();
    path.add_edge(BoundaryEdge::CircularArc(CircularArcEdge {
        center: Vector2::new(x, y),
        radius,
        start_angle: 0.0,
        end_angle: std::f64::consts::TAU,
        counter_clockwise: true,
    }));
    path
}

fn hatch(paths: Vec<BoundaryPath>) -> Hatch {
    let mut hatch = Hatch::new();
    hatch.paths = paths;
    hatch
}

/// The area a hatch fills as it is drawn.
fn area(hatch: &Hatch) -> f64 {
    let rings: Vec<Ring> = filled_hatch_paths(hatch).iter().filter_map(hatch_path_ring).collect();
    let depths = ring_nesting_depths(&rings);
    let signed = |(ring, depth): (&Ring, &usize)| {
        signed_area(ring).abs() * if depth % 2 == 0 { 1.0 } else { -1.0 }
    };
    rings.iter().zip(&depths).map(signed).sum()
}

fn merge(hatches: &[Hatch]) -> Hatch {
    merge_hatches(&hatches.iter().collect::<Vec<_>>()).expect("they merge")
}

#[track_caller]
fn about(value: f64, expected: f64) {
    assert!((value - expected).abs() < 1e-3 * expected, "{value}, not {expected}");
}

#[test]
fn the_first_hatch_gives_the_properties() {
    let mut first = hatch(vec![rectangle(0.0, 0.0, 10.0, 10.0)]);
    first.common.handle = Handle::new(7);
    first.common.layer = "Walls".into();
    first.pattern_scale = 3.0;
    let mut second = hatch(vec![rectangle(20.0, 0.0, 30.0, 10.0)]);
    second.common.layer = "Other".into();
    let merged = merge(&[first, second]);
    assert_eq!(merged.common.handle, Handle::new(7));
    assert_eq!(merged.common.layer, "Walls");
    assert_eq!(merged.pattern_scale, 3.0);
    about(area(&merged), 200.0);
}

#[test]
fn areas_apart_keep_following_their_objects() {
    let follows = |x: f64, object: u64| {
        let mut path = rectangle(x, 0.0, x + 10.0, 10.0);
        path.boundary_handles = vec![Handle::new(object)];
        let mut hatch = hatch(vec![path]);
        hatch.is_associative = true;
        hatch
    };
    let merged = merge(&[follows(0.0, 20), follows(20.0, 21)]);
    assert!(merged.is_associative);
    let objects: Vec<_> = merged.paths.iter().flat_map(|path| path.boundary_handles.clone()).collect();
    assert_eq!(objects, [Handle::new(20), Handle::new(21)]);
}

/// Under even-odd the shared part of two overlapping areas would be left empty.
#[test]
fn overlapping_areas_become_one_outline() {
    let merged = merge(&[
        hatch(vec![rectangle(0.0, 0.0, 10.0, 10.0)]),
        hatch(vec![rectangle(5.0, 5.0, 15.0, 15.0)]),
    ]);
    assert_eq!(merged.paths.len(), 1);
    about(area(&merged), 175.0);
}

#[test]
fn areas_side_by_side_lose_the_edge_between_them() {
    let merged = merge(&[
        hatch(vec![rectangle(0.0, 0.0, 10.0, 10.0)]),
        hatch(vec![rectangle(10.0, 2.0, 20.0, 8.0)]),
    ]);
    assert_eq!(merged.paths.len(), 1);
    about(area(&merged), 160.0);
}

#[test]
fn arcs_stay_arcs() {
    let merged = merge(&[hatch(vec![circle(0.0, 0.0, 5.0)]), hatch(vec![circle(6.0, 0.0, 5.0)])]);
    assert_eq!(merged.paths.len(), 1);
    let arcs = merged.paths[0]
        .edges
        .iter()
        .all(|edge| matches!(edge, BoundaryEdge::CircularArc(arc) if (arc.radius - 5.0).abs() < 1e-9));
    assert!(arcs, "{:?}", merged.paths[0].edges);
    let lens = 2.0 * 25.0 * (0.6f64).acos() - 6.0 * 4.0;
    // Measured in chords, which lose a little of a round area.
    let exact = 50.0 * std::f64::consts::PI - lens;
    assert!((area(&merged) - exact).abs() < 4e-3 * exact, "{}", area(&merged));
}

/// The hatch of a round hole put into the plate round it.
#[test]
fn a_hatch_that_fills_the_hole_of_another_closes_it() {
    let plate = hatch(vec![rectangle(-10.0, -10.0, 10.0, 10.0), circle(0.0, 0.0, 5.0)]);
    let merged = merge(&[plate, hatch(vec![circle(0.0, 0.0, 5.0)])]);
    assert_eq!(merged.paths.len(), 1);
    about(area(&merged), 400.0);
}

#[test]
fn a_hatch_inside_the_hole_of_another_stays_an_island() {
    let plate = hatch(vec![rectangle(-10.0, -10.0, 10.0, 10.0), rectangle(-5.0, -5.0, 5.0, 5.0)]);
    for style in [HatchStyleType::Normal, HatchStyleType::Outer, HatchStyleType::Ignore] {
        let mut island = hatch(vec![rectangle(-2.0, -2.0, 2.0, 2.0)]);
        island.style = style;
        let merged = merge(&[plate.clone(), island]);
        assert_eq!(merged.paths.len(), 3);
        about(area(&merged), 316.0);
    }
}

/// Each style is read as its own hatch reads it: with Ignore the inner loop is
/// filled over.
#[test]
fn hatches_of_two_island_styles_keep_what_they_fill() {
    let mut inner = rectangle(2.0, 2.0, 8.0, 8.0);
    inner.flags = document::entities::BoundaryPathFlags::from_bits(16);
    let mut whole = hatch(vec![rectangle(0.0, 0.0, 10.0, 10.0), inner]);
    whole.style = HatchStyleType::Ignore;
    let ringed = hatch(vec![rectangle(20.0, 0.0, 30.0, 10.0), rectangle(22.0, 2.0, 28.0, 8.0)]);
    about(area(&merge(&[whole.clone(), ringed.clone()])), 164.0);
    about(area(&merge(&[ringed, whole])), 164.0);
}

#[test]
fn hatches_in_two_planes_stay_apart() {
    let mut raised = hatch(vec![rectangle(0.0, 0.0, 10.0, 10.0)]);
    raised.elevation = 1.0;
    let flat = hatch(vec![rectangle(0.0, 0.0, 10.0, 10.0)]);
    assert_eq!(merge_hatches(&[&flat, &raised]).err(), Some(MergeError::Plane));
}
