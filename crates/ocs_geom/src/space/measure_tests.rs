//! Helices, lengthened curves, walked curves and dimension helpers against hand-worked lengths.

use super::dimension::{default_dimension_jog_position, dimension_jog_points, nearest_segment_point, segment_break_gap_xy};
use super::{ArcLengthCurve3, HelixCurve, HelixDirection, Vec3};
use std::f64::consts::{FRAC_PI_4, PI};

fn close(got: [f64; 3], want: [f64; 3]) {
    assert!(Vec3::from(got).distance(Vec3::from(want)) < 1e-9, "{got:?}, not {want:?}");
}

fn helix(base_radius: f64, top_radius: f64, height: f64, turns: f64) -> HelixCurve {
    HelixCurve {
        base_center: [1.0, 2.0, 3.0],
        axis_direction: [0.0, 0.0, 2.0],
        start_direction: [1.0, 0.0, 5.0],
        base_radius,
        top_radius,
        height,
        turns,
        direction: HelixDirection::CounterClockwise,
    }
}

#[test]
fn a_helix_is_as_long_as_its_unrolled_slope() {
    // Each turn: 6π round and 8π up is 10π along.
    let screw = helix(3.0, 3.0, 16.0 * PI, 2.0);
    assert!((screw.length().unwrap() - 20.0 * PI).abs() < 1e-9);
    assert_eq!(screw.turn_slope(), Some(0.0));
    // A hair of taper changes the length by a hair.
    let nearly = helix(3.0, 3.0 + 1e-9, 16.0 * PI, 2.0);
    assert!((nearly.length().unwrap() - 20.0 * PI).abs() < 1e-7);
    let cone = helix(3.0, 7.0, 4.0, 1.5);
    assert!((cone.turn_slope().unwrap() - FRAC_PI_4).abs() < 1e-12);
    // The formula against the curve measured piece by piece, up a cone and flat from the middle out.
    for shape in [cone, helix(0.0, 8.0, 0.0, 3.0)] {
        let measured = ArcLengthCurve3::from_nurbs(shape.nurbs().unwrap()).unwrap().length();
        let length = shape.length().unwrap();
        assert!((measured - length).abs() < 2e-3 * length, "{measured}, not {length}");
    }
}

#[test]
fn a_helix_winds_its_own_way_and_back() {
    let quarter = helix(3.0, 5.0, 8.0, 0.25);
    let curve = quarter.nurbs().unwrap();
    close(curve.point_at(0.0), [4.0, 2.0, 3.0]);
    close(curve.point_at(1.0), [1.0, 7.0, 11.0]);
    let other = HelixCurve { direction: HelixDirection::Clockwise, ..quarter };
    close(other.nurbs().unwrap().point_at(1.0), [1.0, -3.0, 11.0]);
    let back = other.reversed().unwrap().nurbs().unwrap();
    close(back.point_at(0.0), [1.0, -3.0, 11.0]);
    close(back.point_at(1.0), [4.0, 2.0, 3.0]);
    for refused in [helix(-1.0, 2.0, 1.0, 1.0), helix(0.0, 0.0, 1.0, 1.0), helix(1.0, 1.0, 1.0, 0.0), HelixCurve { axis_direction: [0.0; 3], ..quarter }] {
        assert!(refused.nurbs().is_none() && refused.length().is_none() && refused.turn_slope().is_none(), "{refused:?}");
    }
}

#[test]
fn a_helix_frame_is_read_from_its_points() {
    let (base, up) = ([1.0, 2.0, 3.0], [0.0, 0.0, 4.0]);
    let (axis, direction, radius) = HelixCurve::frame_from_points(base, up, [1.0, 5.0, 9.0], [1.0, 0.0, 0.0]).unwrap();
    close(axis, [0.0, 0.0, 1.0]);
    close(direction, [0.0, 1.0, 0.0]);
    assert!((radius - 3.0).abs() < 1e-12);
    // Starting on the axis it leaves along its tangent.
    let (_, direction, radius) = HelixCurve::frame_from_points(base, up, base, [3.0, 0.0, 4.0]).unwrap();
    close(direction, [1.0, 0.0, 0.0]);
    assert_eq!(radius, 0.0);
    assert!(HelixCurve::frame_from_points(base, [0.0; 3], base, [1.0, 0.0, 0.0]).is_none());
    assert!(HelixCurve::frame_from_points(base, up, base, up).is_none());
}

#[test]
fn a_closed_chain_is_walked_round_to_its_start() {
    let corners = [[0.0; 3], [3.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 4.0, 0.0]];
    let ring = ArcLengthCurve3::from_polyline(&corners, true).unwrap();
    assert!(ring.is_closed());
    assert_eq!(ring.length(), 12.0);
    close(ring.point_at_distance(9.5), [1.5, 2.0, 0.0]);
    close(ring.point_at_distance(99.0), [0.0; 3]);
    close(ring.point_at_distance(-1.0), [0.0; 3]);
    let along = Vec3::from(ring.tangent_at(0.9)).normalize().unwrap();
    close(along.to_array(), [-0.6, -0.8, 0.0]);
    assert!(ArcLengthCurve3::from_polyline(&[[1.0; 3], [1.0; 3]], false).is_none());
    assert!(ArcLengthCurve3::from_polyline(&[[0.0; 3], [f64::NAN; 3]], false).is_none());
}

#[test]
fn dimension_lines_are_jogged_and_broken() {
    let lines = [[[0.0; 3], [10.0, 0.0, 0.0]], [[0.0, 5.0, 0.0], [0.0, 5.0, 0.0]], [[0.0, 8.0, 0.0], [10.0, 8.0, 0.0]]];
    assert_eq!(nearest_segment_point(&lines, [12.0, 6.0, 0.0]), Some((2, [10.0, 8.0, 0.0])));
    assert_eq!(nearest_segment_point(&lines, [4.0, 3.0, 0.0]), Some((0, [4.0, 0.0, 0.0])));
    assert_eq!(nearest_segment_point(&lines[1..2], [4.0, 3.0, 0.0]), None);

    // A right-angled jog one either way: across the line and back, the same on both sides.
    let jog = dimension_jog_points(lines[0], [5.0, 0.0, 0.0], [0.0, 0.0, 1.0], 1.0, 2.0 * FRAC_PI_4).unwrap();
    close(jog[0], [4.0, 0.0, 0.0]);
    close(jog[3], [6.0, 0.0, 0.0]);
    assert!((jog[1][1] - 1.0).abs() < 1e-12 && (jog[2][1] + 1.0).abs() < 1e-12, "{jog:?}");
    assert!((jog[1][0] + jog[2][0] - 10.0).abs() < 1e-12 && jog[1][0] < jog[2][0], "{jog:?}");
    assert!(dimension_jog_points(lines[1], [0.0; 3], [0.0, 0.0, 1.0], 1.0, 1.0).is_none());

    // Halfway from the first extension line to the text; the middle where the text is outside.
    let place = |text| default_dimension_jog_position([0.0; 3], [10.0, 1.0, 0.0], [10.0, 4.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], text).unwrap();
    close(place([6.0, 4.0, 0.0]), [3.0, 4.0, 0.0]);
    close(place([14.0, 4.0, 0.0]), [5.0, 4.0, 0.0]);

    assert!(segment_break_gap_xy(lines[0], lines[2], 0.5).is_none(), "they run side by side");
    assert!(segment_break_gap_xy(lines[0], [[4.0, 1.0, 0.0], [4.0, 9.0, 0.0]], 0.5).is_none(), "it stops short");
}

#[cfg(feature = "geom2d")]
mod lengthened {
    use super::super::lengthen::{lengthen_arc, lengthen_ellipse, lengthen_line, lengthen_polyline, LengthChange};
    use super::super::PlanarCurve;
    use super::close;
    use crate::geom2d::{Arc, Circle, Curve, Line, Polyline, PolylineVertex};
    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    #[test]
    fn a_line_grows_at_the_picked_end() {
        let (a, b) = ([1.0, 1.0, 0.0], [4.0, 5.0, 0.0]);
        let [start, end] = lengthen_line(a, b, a, LengthChange::Percent(200.0)).unwrap();
        close(start, [-2.0, -3.0, 0.0]);
        close(end, b);
        let [start, end] = lengthen_line(a, b, b, LengthChange::Delta(-2.5)).unwrap();
        close(start, a);
        close(end, [2.5, 3.0, 0.0]);
        for refused in [LengthChange::Delta(-5.0), LengthChange::Total(0.0), LengthChange::TotalAngle(1.0), LengthChange::Dynamic([f64::NAN; 3])] {
            assert!(lengthen_line(a, b, b, refused).is_none(), "{refused:?}");
        }
        assert!(lengthen_line(a, a, a, LengthChange::Total(1.0)).is_none());
    }

    #[test]
    fn an_arc_grows_round_its_own_circle() {
        let arc = PlanarCurve::flat(Curve::Arc(Arc { centre: [0.0, 0.0], radius: 10.0, start_angle: 0.0, end_angle: FRAC_PI_2 }));
        let (start, end) = ([10.0, 0.0, 0.0], [0.0, 10.0, 0.0]);
        let cases = [
            (end, LengthChange::Delta(5.0 * PI), (0.0, PI)),
            (end, LengthChange::Percent(50.0), (0.0, FRAC_PI_2 / 2.0)),
            (end, LengthChange::DeltaAngle(FRAC_PI_2), (0.0, PI)),
            (start, LengthChange::TotalAngle(PI), (-FRAC_PI_2, FRAC_PI_2)),
            (end, LengthChange::Dynamic([-3.0, 0.0, 0.0]), (0.0, PI)),
            (start, LengthChange::Dynamic([0.0, -3.0, 0.0]), (-FRAC_PI_2, FRAC_PI_2)),
        ];
        for (pick, change, want) in cases {
            let got = lengthen_arc(&arc, pick, change).unwrap();
            assert!((got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9, "{change:?}: {got:?}");
        }
        for refused in [LengthChange::TotalAngle(TAU), LengthChange::Total(20.0 * PI), LengthChange::Dynamic([0.0; 3])] {
            assert!(lengthen_arc(&arc, end, refused).is_none(), "{refused:?}");
        }
        let line = PlanarCurve::flat(Curve::Line(Line { start: [0.0, 0.0], end: [1.0, 0.0] }));
        assert!(lengthen_arc(&line, end, LengthChange::Total(1.0)).is_none());
        let circle = PlanarCurve::flat(Curve::Circle(Circle { centre: [0.0, 0.0], radius: 1.0 }));
        assert!(lengthen_ellipse(&circle, end, LengthChange::Total(1.0)).is_none());
    }

    #[test]
    fn a_polyline_is_cut_and_grown_at_its_start() {
        // Two straight, then half a circle.
        let vertices = vec![PolylineVertex::straight([0.0, 0.0]), PolylineVertex::curved([2.0, 0.0], 1.0), PolylineVertex::straight([4.0, 0.0])];
        let curve = PlanarCurve::flat(Curve::Polyline(Polyline { vertices, closed: false }));
        let start = [0.0; 3];
        let longer = lengthen_polyline(&curve, start, LengthChange::Total(5.0 + PI)).unwrap();
        assert_eq!(longer.len(), 3);
        assert!((longer[0].position[0] + 3.0).abs() < 1e-9 && longer[0].position[1].abs() < 1e-9);
        assert!((longer[1].bulge - 1.0).abs() < 1e-12);
        // Only the last quarter of the circle is left: from its lowest point.
        let shorter = lengthen_polyline(&curve, start, LengthChange::Total(FRAC_PI_2)).unwrap();
        assert_eq!(shorter.len(), 2);
        assert!((shorter[0].position[0] - 3.0).abs() < 1e-9 && (shorter[0].position[1] + 1.0).abs() < 1e-9, "{shorter:?}");
        assert!((shorter[0].bulge - (PI / 8.0).tan()).abs() < 1e-9);
        assert_eq!((shorter[0].source, shorter[1].source), (1, 2));
        assert!(lengthen_polyline(&curve, start, LengthChange::DeltaAngle(1.0)).is_none());
    }
}
