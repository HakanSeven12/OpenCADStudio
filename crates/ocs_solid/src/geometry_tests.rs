//! Splines recognised as the conics and quadrics they run on, and points on record geometry.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use ocs_geom::geom2d::{Arc, Curve, Ellipse, EllipseArc};
use ocs_geom::rational::RationalCurve2;
use ocs_geom::space::Plane;
use solidcore_record::brep as r;

use crate::geometry::*;
use crate::model::{self, Brep};
use crate::surfacing::{natural_range, record_nurbs, to_nurbs_sheets};

fn near(got: f64, want: f64, tolerance: f64) {
    assert!((got - want).abs() <= tolerance, "{got}, not {want}");
}

fn at(got: [f64; 3], want: [f64; 3], tolerance: f64) {
    assert!(length(sub(got, want)) <= tolerance, "{got:?}, not {want:?}");
}

/// `curve` as a record spline on the plane z = 7.
fn spline(curve: Curve) -> r::Curve {
    let plane = Plane::from_axes([0.0, 0.0, 7.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    record_nurbs(&RationalCurve2::from_curve(&curve).unwrap().lifted(&plane).curve().unwrap())
}

#[test]
fn a_spline_on_a_circle_or_an_ellipse_is_named_so() {
    let arc = spline(Curve::Arc(Arc { centre: [3.0, 4.0], radius: 2.0, start_angle: 0.3, end_angle: 2.0 }));
    let Some(r::Curve::Circle { frame, radius }) = conic_of(&arc, natural_range(&arc)) else { panic!("no circle") };
    near(radius, 2.0, 1e-9);
    at(frame.origin, [3.0, 4.0, 7.0], 1e-9);
    at(cross(frame.x_axis, frame.y_axis), [0.0, 0.0, 1.0], 1e-9);

    let turned = Ellipse { centre: [3.0, 4.0], major_radius: 6.0, minor_radius: 2.0, major_axis: [0.6, 0.8] };
    let part = spline(Curve::Ellipse(EllipseArc { ellipse: turned, start_parameter: 0.2, end_parameter: 3.0 }));
    let Some(r::Curve::Ellipse { frame, radii }) = conic_of(&part, natural_range(&part)) else { panic!("no ellipse") };
    at(frame.origin, [3.0, 4.0, 7.0], 1e-6);
    let long = usize::from(radii[1] > radii[0]);
    near(radii[long], 6.0, 1e-6);
    near(radii[1 - long], 2.0, 1e-6);
    near(dot([frame.x_axis, frame.y_axis][long], [0.6, 0.8, 0.0]).abs(), 1.0, 1e-9);

    // A parabola is neither, nor is a straight spline.
    let knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let parabola = r::Curve::Spline { knots: knots.clone(), points: vec![[0.0; 3], [1.0, 2.0, 0.0], [2.0, 0.0, 0.0]] };
    assert!(conic_of(&parabola, [0.0, 1.0]).is_none());
    let straight = r::Curve::Spline { knots, points: vec![[0.0; 3], [1.0, 1.0, 0.0], [2.0, 2.0, 0.0]] };
    assert!(conic_of(&straight, [0.0, 1.0]).is_none());
}

/// The simplest curve that runs exactly where a spline runs, whichever way it turns.
#[test]
fn a_simplified_span_keeps_its_ends_in_order() {
    for reversed in [false, true] {
        let rational = RationalCurve2::from_curve(&Curve::Arc(Arc { centre: [0.0, 0.0], radius: 2.0, start_angle: 0.0, end_angle: 1.5 * PI })).unwrap();
        let rational = if reversed { rational.reversed() } else { rational };
        let source = record_nurbs(&rational.lifted(&Plane::XY).curve().unwrap());
        let (simple, [a, b]) = model::simplified_span(&source, [0.0, 1.0]);
        assert!(matches!(simple, r::Curve::Circle { radius, .. } if (radius - 2.0).abs() < 1e-9), "{simple:?}");
        near(b - a, 1.5 * PI, 1e-6);
        let ends = [[2.0, 0.0, 0.0], [0.0, -2.0, 0.0]];
        at(point_on(&simple, a).unwrap(), ends[usize::from(reversed)], 1e-6);
        at(point_on(&simple, b).unwrap(), ends[usize::from(!reversed)], 1e-6);
    }
    let straight = r::Curve::Spline { knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], points: vec![[0.0; 3], [1.0, 1.0, 0.0], [2.0, 2.0, 0.0]] };
    let (simple, _) = model::simplified_span(&straight, [0.0, 1.0]);
    assert!(matches!(simple, r::Curve::Line { .. }), "{simple:?}");
}

/// The NURBS form of the one curved face of `body`, and the box of its parameters.
fn curved(body: &Brep) -> (r::Surface, [[f64; 2]; 2]) {
    let index = body.faces.iter().position(|f| !matches!(f.surface, r::Surface::Plane { .. })).unwrap();
    let sheet = model::face_sheet(body, &[index as u32]).unwrap();
    let sheets = to_nurbs_sheets(&sheet).unwrap();
    let face = &sheets[0].faces[0];
    (face.surface.clone(), face.domain)
}

#[test]
fn a_spline_on_a_quadric_is_named_so_near_and_far() {
    for o in [[0.0; 3], [540_000.0, 4_100_000.0, 900.0]] {
        let (surface, domain) = curved(&model::make_cylinder(o, 5.0, 10.0).unwrap());
        assert!(matches!(surface, r::Surface::Spline { .. } | r::Surface::RationalSpline { .. }));
        let Some(r::Surface::Cylinder { frame, radius }) = quadric_of(&surface, domain) else { panic!("no cylinder at {o:?}") };
        near(radius, 5.0, 1e-6);
        let off = sub(frame.origin, o);
        assert!(off[0].hypot(off[1]) < 1e-6, "its axis at {:?}", frame.origin);
        near(cross(frame.x_axis, frame.y_axis)[2].abs(), 1.0, 1e-9);

        // Ten at the foot, four at the top, twelve up.
        let (surface, domain) = curved(&model::make_cone(o, 10.0, 4.0, 12.0).unwrap());
        let Some(r::Surface::Cone { frame, radius_at_origin, half_angle }) = quadric_of(&surface, domain) else { panic!("no cone at {o:?}") };
        let up = cross(frame.x_axis, frame.y_axis)[2];
        near(half_angle.tan() * up.signum(), -0.5, 1e-6);
        near(radius_at_origin, 10.0 - 0.5 * (frame.origin[2] - o[2]), 1e-5);

        let (surface, domain) = curved(&model::make_sphere(o, 3.0).unwrap());
        let Some(r::Surface::Sphere { frame, radius }) = quadric_of(&surface, domain) else { panic!("no sphere at {o:?}") };
        near(radius, 3.0, 1e-6);
        at(frame.origin, o, 1e-6);
    }
    let flat = r::Surface::Spline { u_knots: vec![0.0, 0.0, 1.0, 1.0], v_knots: vec![0.0, 0.0, 1.0, 1.0], points: vec![vec![[0.0; 3], [0.0, 1.0, 0.0]], vec![[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]]] };
    assert!(quadric_of(&flat, [[0.0, 1.0]; 2]).is_none());
    let (ring, domain) = curved(&model::make_torus([0.0; 3], 20.0, 5.0).unwrap());
    assert!(quadric_of(&ring, domain).is_none());
}

#[test]
fn a_labelled_edge_covers_the_part_between_its_vertices() {
    let cube = model::make_box([0.0; 3], [10.0; 3]).unwrap();
    let edge = model::nearest_edge(&cube, [0.0, 0.0, 5.0]).unwrap();
    let rounded = model::fillet(&cube, &[edge], 2.0).unwrap();
    let mut arcs = 0;
    for edge in &rounded.edges {
        let (curve, interval) = labelled(&rounded, edge).unwrap();
        let ends = edge.vertices.map(|v| rounded.vertices[v as usize].point);
        at(point_on(&curve, interval[0]).unwrap(), ends[0], 1e-6);
        at(point_on(&curve, interval[1]).unwrap(), ends[1], 1e-6);
        if let r::Curve::Circle { radius, .. } = curve {
            near(radius, 2.0, 1e-6);
            near(interval[1] - interval[0], FRAC_PI_2, 1e-6);
            arcs += 1;
        }
    }
    assert_eq!(arcs, 2);
}

#[test]
fn points_and_parameters_agree() {
    let circle = r::Curve::Circle { frame: frame([1.0, 0.0, 0.0], [2.0, 0.0, 5.0], [0.0, 0.0, 3.0]).unwrap(), radius: 2.0 };
    // The frame's x is made square to its z.
    at(point_on(&circle, 0.0).unwrap(), [3.0, 0.0, 0.0], 1e-12);
    let h = 5.0 * 0.5f64.sqrt();
    near(parameter_on(&circle, [1.0 + h, h, 0.0]).unwrap(), FRAC_PI_4, 1e-6);
    assert!(frame([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]).is_none());

    let ball = OnSurface::of(&r::Surface::Sphere { frame: frame([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]).unwrap(), radius: 5.0 }).unwrap();
    let uv = ball.uv([6.0, 0.0, 8.0]).unwrap();
    at(ball.point(uv).unwrap(), [3.0, 0.0, 4.0], 1e-6);
    near(dot(ball.normal(uv).unwrap(), [0.6, 0.0, 0.8]).abs(), 1.0, 1e-9);

    assert_eq!(Aabb::around([]), None);
    assert_eq!(Aabb::around([[1.0, 5.0, 0.0], [-1.0, 2.0, 3.0]]), Some(Aabb { min: [-1.0, 2.0, 0.0], max: [1.0, 5.0, 3.0] }));
}
