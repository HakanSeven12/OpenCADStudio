//! Outlines of wide polylines, checked against areas and perimeters worked out by hand.

use super::band::{polyline_band_boundary, PolylineBandBoundary};
use super::polyline::{Polyline, PolylineVertex};
use std::f64::consts::PI;

fn band(points: &[[f64; 2]], closed: bool, width: f64) -> PolylineBandBoundary {
    let source = Polyline {
        vertices: points.iter().map(|p| PolylineVertex::straight(*p)).collect(),
        closed,
    };
    let segments = if closed { points.len() } else { points.len() - 1 };
    polyline_band_boundary(&source, &vec![[width; 2]; segments], 0.1)
}

fn perimeter(band: &PolylineBandBoundary) -> f64 {
    band.edges
        .iter()
        .map(|e| (e.points[1][0] - e.points[0][0]).hypot(e.points[1][1] - e.points[0][1]))
        .sum()
}

/// The area inside the outline by the divergence theorem: its edges run counter-clockwise.
fn area(band: &PolylineBandBoundary) -> f64 {
    band.edges
        .iter()
        .map(|e| e.points[0][0] * e.points[1][1] - e.points[1][0] * e.points[0][1])
        .sum::<f64>()
        / 2.0
}

fn near(got: f64, want: f64, tolerance: f64) {
    assert!((got - want).abs() <= tolerance, "{got}, not {want}");
}

#[test]
fn a_straight_band_is_a_rectangle_and_a_tapered_one_a_trapezoid() {
    let straight = band(&[[0.0, 0.0], [10.0, 0.0]], false, 2.0);
    near(area(&straight), 20.0, 1e-6);
    near(perimeter(&straight), 24.0, 1e-6);
    near(straight.source_length, 10.0, 1e-12);

    let source = Polyline {
        vertices: vec![PolylineVertex::straight([0.0, 0.0]), PolylineVertex::straight([10.0, 0.0])],
        closed: false,
    };
    let tapered = polyline_band_boundary(&source, &[[2.0, 4.0]], 0.1);
    near(area(&tapered), 30.0, 1e-6);
    near(perimeter(&tapered), 2.0 + 4.0 + 2.0 * 101f64.sqrt(), 1e-6);
}

/// The corner is mitred: what the outside of the turn gains the inside loses.
#[test]
fn a_corner_is_mitred_and_every_edge_knows_its_place_on_the_path() {
    let bent = band(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false, 2.0);
    near(area(&bent), 40.0, 1e-6);
    near(perimeter(&bent), 11.0 + 11.0 + 9.0 + 9.0 + 2.0 + 2.0, 1e-6);
    // The outer corner is where the two outer sides meet.
    assert!(bent.edges.iter().any(|e| (e.points[0][0] - 11.0).hypot(e.points[0][1] + 1.0) < 1e-6));
    near(bent.source_length, 20.0, 1e-12);
    let pieces = &bent.station_pieces;
    assert_eq!(pieces.len(), 2);
    assert_eq!((pieces[1].source_segment, pieces[1].source_distances, pieces[1].segment_distances), (1, [10.0, 20.0], [0.0, 10.0]));
    for edge in &bent.edges {
        let from = if edge.source_segment == 0 { 0.0 } else { 10.0 };
        for end in 0..2 {
            near(edge.source_distances[end] - edge.segment_distances[end], from, 1e-9);
            // The station is the point's own foot on the segment, held to its ends.
            let along = edge.points[end][edge.source_segment].clamp(0.0, 10.0);
            near(edge.segment_distances[end], along, 1e-6);
        }
    }
}

#[test]
fn a_closed_band_has_an_outer_and_an_inner_ring() {
    let square = band(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], true, 2.0);
    near(square.source_length, 40.0, 1e-12);
    // Twelve and eight on a side.
    near(perimeter(&square), 48.0 + 32.0, 1e-6);
    let sides = |half: f64| {
        square
            .edges
            .iter()
            .filter(|e| e.points.iter().all(|p| ((p[0] - 5.0).abs().max((p[1] - 5.0).abs()) - half).abs() < 1e-6))
            .count()
    };
    assert_eq!((sides(6.0), sides(4.0)), (4, 4));
}

#[test]
fn a_bulged_band_follows_its_arc() {
    // A half circle of radius 5.
    let source = Polyline {
        vertices: vec![PolylineVertex::curved([0.0, 0.0], 1.0), PolylineVertex::straight([10.0, 0.0])],
        closed: false,
    };
    let arch = polyline_band_boundary(&source, &[[2.0; 2]], 0.01);
    near(arch.source_length, 5.0 * PI, 1e-9);
    near(area(&arch), PI * (36.0 - 16.0) / 2.0, 1e-3);
    near(perimeter(&arch), PI * (6.0 + 4.0) + 4.0, 1e-3);
    // The stations run on from each other over the whole length.
    near(arch.station_pieces[0].source_distances[0], 0.0, 1e-12);
    near(arch.station_pieces.last().unwrap().source_distances[1], 5.0 * PI, 1e-9);
    for pair in arch.station_pieces.windows(2) {
        near(pair[0].source_distances[1], pair[1].source_distances[0], 1e-9);
    }
}

#[test]
fn bands_without_a_width_for_every_segment_are_empty() {
    let source = Polyline {
        vertices: vec![PolylineVertex::straight([0.0, 0.0]), PolylineVertex::straight([10.0, 0.0])],
        closed: false,
    };
    for widths in [&[][..], &[[0.0, 0.0]], &[[-1.0, 1.0]], &[[f64::NAN, 1.0]], &[[1.0, 1.0], [1.0, 1.0]]] {
        assert_eq!(polyline_band_boundary(&source, widths, 0.1), PolylineBandBoundary::default(), "{widths:?}");
    }
}
