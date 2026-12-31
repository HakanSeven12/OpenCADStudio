//! Curves as rational splines: on the curve they stand for, everywhere along it.

use crate::geom2d::{Arc, Circle, Curve, Ellipse, EllipseArc, Line, NurbsCurve, Ray};
use crate::rational::RationalCurve2;
use crate::space::{Plane, Vec3};
use std::f64::consts::{FRAC_PI_2, PI};

fn close(got: [f64; 2], want: [f64; 2]) {
    assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 1e-9, "{got:?}, not {want:?}");
}

#[test]
fn conics_are_exact() {
    let circle = RationalCurve2::from_curve(&Curve::Circle(Circle { centre: [3.0, -1.0], radius: 2.0 })).unwrap().curve().unwrap();
    let turned = Ellipse { centre: [1.0, 2.0], major_radius: 5.0, minor_radius: 2.0, major_axis: [0.6, 0.8] };
    let ellipse = Curve::Ellipse(EllipseArc { ellipse: turned, start_parameter: 0.5, end_parameter: 0.5 + PI });
    let half = RationalCurve2::from_curve(&ellipse).unwrap().curve().unwrap();
    for i in 0..=40 {
        let t = i as f64 / 40.0;
        let p = circle.point_at(t);
        assert!(((p[0] - 3.0).hypot(p[1] + 1.0) - 2.0).abs() < 1e-12, "{t}: {p:?}");
        let q = half.point_at(t);
        let d = [q[0] - 1.0, q[1] - 2.0];
        let (x, y) = (d[0] * 0.6 + d[1] * 0.8, -d[0] * 0.8 + d[1] * 0.6);
        assert!(((x / 5.0).powi(2) + (y / 2.0).powi(2) - 1.0).abs() < 1e-12, "{t}: {q:?}");
    }
    close(half.point_at(0.0), turned.point_at(0.5));
    close(half.point_at(1.0), turned.point_at(0.5 + PI));
    // Through the quarter of the way the parameter runs, not round the other side.
    close(half.point_at(0.5), turned.point_at(0.5 + FRAC_PI_2));
}

#[test]
fn an_arc_runs_from_its_start_to_its_end_and_back_reversed() {
    let arc = Curve::Arc(Arc { centre: [0.0, 0.0], radius: 2.0, start_angle: 1.5 * PI, end_angle: 0.0 });
    let rational = RationalCurve2::from_curve(&arc).unwrap();
    let (there, back) = (rational.curve().unwrap(), rational.reversed().curve().unwrap());
    close(there.point_at(0.0), [0.0, -2.0]);
    close(there.point_at(0.5), [2f64.sqrt(), -(2f64.sqrt())]);
    close(there.point_at(1.0), [2.0, 0.0]);
    for i in 0..=10 {
        let t = i as f64 / 10.0;
        close(back.point_at(t), there.point_at(1.0 - t));
    }
    assert!(RationalCurve2::unit_arc(0.0).is_none());
    assert!(RationalCurve2::unit_arc(f64::NAN).is_none());
}

#[test]
fn a_spline_is_put_on_the_unit_range_and_an_endless_curve_refused() {
    let spline = NurbsCurve::new(2, vec![[0.0, 0.0], [2.0, 4.0], [4.0, 0.0]], vec![2.0, 2.0, 2.0, 5.0, 5.0, 5.0], None).unwrap();
    let rational = RationalCurve2::from_curve(&Curve::Nurbs(spline.clone())).unwrap();
    assert_eq!(rational.knots, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
    let curve = rational.curve().unwrap();
    close(curve.point_at(0.5), [2.0, 2.0]);
    close(curve.point_at(0.25), spline.point_at(0.25));
    let line = RationalCurve2::from_curve(&Curve::Line(Line { start: [1.0, 1.0], end: [3.0, 5.0] })).unwrap();
    close(line.curve().unwrap().point_at(0.25), [1.5, 2.0]);
    assert!(RationalCurve2::from_curve(&Curve::Ray(Ray { origin: [0.0; 2], direction: [1.0, 0.0] })).is_none());
}

/// A half circle in a standing plane and the same moved along: the wall between them.
#[test]
fn an_arc_ruled_to_itself_moved_is_a_cylinder_wall() {
    let plane = Plane::from_axes([10.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let arc = Curve::Arc(Arc { centre: [0.0, 0.0], radius: 2.0, start_angle: 0.0, end_angle: PI });
    let front = RationalCurve2::from_curve(&arc).unwrap().lifted(&plane);
    let back = front.translated(Vec3::from([0.0, 6.0, 0.0]));
    let wall = front.ruled_to(&back).unwrap();
    for i in 0..=8 {
        for j in 0..=4 {
            let (s, t) = (i as f64 / 8.0, j as f64 / 4.0);
            let p = wall.point_at(s, t);
            assert!((p[0] - 10.0).hypot(p[2]) - 2.0 < 1e-12 && 2.0 - (p[0] - 10.0).hypot(p[2]) < 1e-12, "{p:?}");
            assert!((p[1] - 6.0 * t).abs() < 1e-12 && p[2] > -1e-12, "{p:?}");
        }
    }
    let ends = front.reversed().curve().unwrap();
    let start = ends.point_at(0.0);
    assert!((start[0] - 8.0).abs() < 1e-12 && start[2].abs() < 1e-12, "{start:?}");

    // An arc of one span and an arc of two have no common net to rule between.
    let quarter = RationalCurve2::unit_arc(FRAC_PI_2).unwrap().lifted(&plane);
    assert!(!front.compatible_with(&quarter));
    assert!(front.ruled_to(&quarter).is_none());
}
