// Trimming circles, arcs, ellipses and bulged polylines.

use super::*;

fn circle(r: f64) -> CircleEnt {
    let mut c = CircleEnt::new();
    c.center = Vector3::new(0.0, 0.0, 0.0);
    c.radius = r;
    c
}

/// A circle crossed by a horizontal cutter (cuts at angle 0 and π, i.e.
/// t = 0.0 and 0.5) becomes a single Arc; clicking the top half removes it
/// and leaves the bottom half (π → 0 CCW), clicking the bottom does the
/// reverse.
#[test]
fn trims_circle_into_arc_on_clicked_half() {
    let c = circle(10.0);
    let ts = [0.0, 0.5];

    // Click top (t = 0.25) → removes top, keeps bottom half (start π, end 0).
    let top = trim_circle(&c, &ts, 0.25);
    assert_eq!(top.len(), 1, "circle should trim to exactly one arc");
    match &top[0] {
        EntityType::Arc(a) => {
            assert!((norm(a.start_angle) - PI).abs() < 1e-9);
            assert!(norm(a.end_angle).abs() < 1e-9);
            assert_eq!(a.radius, 10.0);
            assert!(a.common.handle.is_null());
        }
        _ => panic!("expected an Arc"),
    }

    // Click bottom (t = 0.75) → keeps top half (start 0, end π).
    let bottom = trim_circle(&c, &ts, 0.75);
    match &bottom[0] {
        EntityType::Arc(a) => {
            assert!(norm(a.start_angle).abs() < 1e-9);
            assert!((norm(a.end_angle) - PI).abs() < 1e-9);
        }
        _ => panic!("expected an Arc"),
    }
}

/// Fewer than two crossings can't cut a closed circle, so it is left as-is.
#[test]
fn circle_with_one_or_zero_cuts_is_left_unchanged() {
    let c = circle(5.0);
    assert!(trim_circle(&c, &[], 0.3).is_empty());
    assert!(trim_circle(&c, &[0.4], 0.3).is_empty());
}

#[test]
fn trim_polyline_arc_segment_preserves_bulge() {
    use std::f64::consts::FRAC_PI_8;
    // Arc from (0, 0) to (2, 0) with bulge 1.0 (semicircle sweeping CCW under the chord)
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(10);
    let mut v0 = LwVertex::from_coords(0.0, 0.0);
    v0.bulge = 1.0;
    let v1 = LwVertex::from_coords(2.0, 0.0);
    poly.vertices = vec![v0, v1];

    // Vertical cutter line at x = 1.0 crossing the arc at (1.0, -1.0)
    let mut cutter = LineEnt::new();
    cutter.start = Vector3::new(1.0, -2.0, 0.0);
    cutter.end = Vector3::new(1.0, 2.0, 0.0);
    cutter.common.handle = Handle::new(20);

    let all = vec![EntityType::LwPolyline(poly), EntityType::Line(cutter)];
    let geos = build_geos(&all);

    // Click first half near (0.5, -0.8) -> first half removed, second half kept from (1.0, -1.0) to (2.0, 0.0)
    let res =
        pick_trim_at(&all, &geos, Handle::new(10), 0.5, -0.8).expect("should trim polyline arc");
    assert_eq!(res.len(), 1);
    match &res[0] {
        EntityType::LwPolyline(p) => {
            assert_eq!(p.vertices.len(), 2);
            let p0 = &p.vertices[0];
            let p1 = &p.vertices[1];
            assert!(
                (p0.location.x - 1.0).abs() < 1e-5,
                "expected x=1.0, got {}",
                p0.location.x
            );
            assert!(
                (p0.location.y + 1.0).abs() < 1e-5,
                "expected y=-1.0, got {}",
                p0.location.y
            );
            assert!(
                (p1.location.x - 2.0).abs() < 1e-5,
                "expected x=2.0, got {}",
                p1.location.x
            );
            assert!(
                p1.location.y.abs() < 1e-5,
                "expected y=0.0, got {}",
                p1.location.y
            );
            // The surviving quarter circle should have bulge = tan(pi / 8)
            let expected_bulge = FRAC_PI_8.tan();
            assert!(
                (p0.bulge - expected_bulge).abs() < 1e-4,
                "surviving arc should retain quarter-circle bulge {}, got {}",
                expected_bulge,
                p0.bulge
            );
            assert_eq!(p1.bulge, 0.0);
        }
        other => panic!("expected LwPolyline, got {other:?}"),
    }

    // Click second half near (1.5, -0.8) -> second half removed, first half kept from (0.0, 0.0) to (1.0, -1.0)
    let res2 =
        pick_trim_at(&all, &geos, Handle::new(10), 1.5, -0.8).expect("should trim polyline arc");
    assert_eq!(res2.len(), 1);
    match &res2[0] {
        EntityType::LwPolyline(p) => {
            assert_eq!(p.vertices.len(), 2);
            let p0 = &p.vertices[0];
            let p1 = &p.vertices[1];
            assert!(
                p0.location.x.abs() < 1e-5,
                "expected x=0.0, got {}",
                p0.location.x
            );
            assert!(
                p0.location.y.abs() < 1e-5,
                "expected y=0.0, got {}",
                p0.location.y
            );
            assert!(
                (p1.location.x - 1.0).abs() < 1e-5,
                "expected x=1.0, got {}",
                p1.location.x
            );
            assert!(
                (p1.location.y + 1.0).abs() < 1e-5,
                "expected y=-1.0, got {}",
                p1.location.y
            );
            let expected_bulge = FRAC_PI_8.tan();
            assert!(
                (p0.bulge - expected_bulge).abs() < 1e-4,
                "surviving arc should retain quarter-circle bulge {}, got {}",
                expected_bulge,
                p0.bulge
            );
            assert_eq!(p1.bulge, 0.0);
        }
        other => panic!("expected LwPolyline, got {other:?}"),
    }
}

#[test]
fn trim_multi_segment_polyline_with_arc() {
    use std::f64::consts::FRAC_PI_8;
    // Segment 0: straight line from (-2, 0) to (0, 0)
    // Segment 1: arc from (0, 0) to (2, 0) with bulge 1.0
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(30);
    let v0 = LwVertex::from_coords(-2.0, 0.0);
    let mut v1 = LwVertex::from_coords(0.0, 0.0);
    v1.bulge = 1.0;
    let v2 = LwVertex::from_coords(2.0, 0.0);
    poly.vertices = vec![v0, v1, v2];

    // Vertical cutter at x = 1.0
    let mut cutter = LineEnt::new();
    cutter.start = Vector3::new(1.0, -2.0, 0.0);
    cutter.end = Vector3::new(1.0, 2.0, 0.0);
    cutter.common.handle = Handle::new(40);

    let all = vec![EntityType::LwPolyline(poly), EntityType::Line(cutter)];
    let geos = build_geos(&all);

    // Click the far end of the arc near (1.5, -0.8) -> removes end, keeps straight seg + first half of arc
    let res = pick_trim_at(&all, &geos, Handle::new(30), 1.5, -0.8).expect("should trim");
    assert_eq!(res.len(), 1);
    match &res[0] {
        EntityType::LwPolyline(p) => {
            assert_eq!(p.vertices.len(), 3);
            // Vertex 0: (-2, 0), straight
            assert!((p.vertices[0].location.x + 2.0).abs() < 1e-5);
            assert!(p.vertices[0].bulge.abs() < 1e-5);
            // Vertex 1: (0, 0), arc with quarter-turn bulge
            assert!(p.vertices[1].location.x.abs() < 1e-5);
            let expected_bulge = FRAC_PI_8.tan();
            assert!((p.vertices[1].bulge - expected_bulge).abs() < 1e-4);
            // Vertex 2: (1, -1), end
            assert!((p.vertices[2].location.x - 1.0).abs() < 1e-5);
            assert!((p.vertices[2].location.y + 1.0).abs() < 1e-5);
        }
        other => panic!("expected LwPolyline, got {other:?}"),
    }
}

#[test]
fn trim_negative_bulge_polyline_arc() {
    use std::f64::consts::FRAC_PI_8;
    // Negative bulge means CW arc: from (0, 0) to (2, 0) arches above the chord (y > 0)
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(50);
    let mut v0 = LwVertex::from_coords(0.0, 0.0);
    v0.bulge = -1.0;
    let v1 = LwVertex::from_coords(2.0, 0.0);
    poly.vertices = vec![v0, v1];

    // Vertical cutter at x = 1.0 crossing at (1.0, 1.0)
    let mut cutter = LineEnt::new();
    cutter.start = Vector3::new(1.0, -2.0, 0.0);
    cutter.end = Vector3::new(1.0, 2.0, 0.0);
    cutter.common.handle = Handle::new(60);

    let all = vec![EntityType::LwPolyline(poly), EntityType::Line(cutter)];
    let geos = build_geos(&all);

    // Click first half near (0.5, 0.8) -> removes first half, keeps second half from (1.0, 1.0) to (2.0, 0.0)
    let res = pick_trim_at(&all, &geos, Handle::new(50), 0.5, 0.8).expect("should trim CW arc");
    assert_eq!(res.len(), 1);
    match &res[0] {
        EntityType::LwPolyline(p) => {
            assert_eq!(p.vertices.len(), 2);
            let p0 = &p.vertices[0];
            let p1 = &p.vertices[1];
            assert!((p0.location.x - 1.0).abs() < 1e-5);
            assert!((p0.location.y - 1.0).abs() < 1e-5);
            assert!((p1.location.x - 2.0).abs() < 1e-5);
            assert!(p1.location.y.abs() < 1e-5);
            let expected_bulge = -FRAC_PI_8.tan();
            assert!(
                (p0.bulge - expected_bulge).abs() < 1e-4,
                "expected negative bulge {}, got {}",
                expected_bulge,
                p0.bulge
            );
        }
        other => panic!("expected LwPolyline, got {other:?}"),
    }
}

#[test]
fn trim_closed_polyline_with_arc() {
    use std::f64::consts::FRAC_PI_8;
    // Closed polyline:
    // Vertex 0: (0, 0), bulge 1.0 (arc to (2, 0) below chord, peak at y=-1)
    // Vertex 1: (2, 0), bulge 0.0 (straight to (2, 2))
    // Vertex 2: (2, 2), bulge 0.0 (straight to (0, 2))
    // Vertex 3: (0, 2), bulge 0.0 (straight back to (0, 0))
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(70);
    poly.is_closed = true;
    let mut v0 = LwVertex::from_coords(0.0, 0.0);
    v0.bulge = 1.0;
    let v1 = LwVertex::from_coords(2.0, 0.0);
    let v2 = LwVertex::from_coords(2.0, 2.0);
    let v3 = LwVertex::from_coords(0.0, 2.0);
    poly.vertices = vec![v0, v1, v2, v3];

    // Cutter 1: x = 1.0 cuts the arc at (1.0, -1.0)
    let mut c1 = LineEnt::new();
    c1.start = Vector3::new(1.0, -3.0, 0.0);
    c1.end = Vector3::new(1.0, -0.5, 0.0);
    c1.common.handle = Handle::new(80);

    // Cutter 2: y = 1.0 cuts vertical edges at x=0 and x=2
    let mut c2 = LineEnt::new();
    c2.start = Vector3::new(-1.0, 1.0, 0.0);
    c2.end = Vector3::new(3.0, 1.0, 0.0);
    c2.common.handle = Handle::new(81);

    let all = vec![
        EntityType::LwPolyline(poly),
        EntityType::Line(c1),
        EntityType::Line(c2),
    ];
    let geos = build_geos(&all);

    // Click first half of arc near (0.5, -0.8):
    // Nearest cuts are at (1.0, -1.0) on seg 0 and at (0.0, 1.0) on seg 3.
    // Trim removes that corner/arc portion and leaves an open polyline
    let res =
        pick_trim_at(&all, &geos, Handle::new(70), 0.5, -0.8).expect("should trim closed polyline");
    assert_eq!(res.len(), 1);
    match &res[0] {
        EntityType::LwPolyline(p) => {
            assert!(!p.is_closed);
            // Starts at (1.0, -1.0) with remaining quarter-circle arc
            let start_v = &p.vertices[0];
            assert!((start_v.location.x - 1.0).abs() < 1e-5);
            assert!((start_v.location.y + 1.0).abs() < 1e-5);
            let expected_bulge = FRAC_PI_8.tan();
            assert!((start_v.bulge - expected_bulge).abs() < 1e-4);
        }
        other => panic!("expected LwPolyline, got {other:?}"),
    }
}

/// #1318 repro: a 3D polyline whose first segment is not horizontal has no
/// plan-view shape, so it samples to nothing. The seam test then compared
/// two empty ends as equal and sliced the empty sample from index 1.
#[test]
fn sampling_skips_segments_with_no_plan_shape() {
    use document::entities::{Polyline3D, Vertex3DPolyline};

    let mut pl = Polyline3D::new();
    pl.vertices = vec![
        // Vertical: an upright curve plane, dropped by `entity_curve_xy`.
        Vertex3DPolyline::from_xyz(0.0, 0.0, 0.0),
        Vertex3DPolyline::from_xyz(0.0, 0.0, 10.0),
        // Horizontal, so this one does sample.
        Vertex3DPolyline::from_xyz(10.0, 0.0, 10.0),
    ];

    let pts = sample_entity_xy(&EntityType::Polyline3D(Box::new(pl)));
    assert!(
        !pts.is_empty(),
        "the horizontal segment still has to be sampled"
    );
    assert!(
        pts.iter().all(|p| p.iter().all(|c| c.is_finite())),
        "sampled points stay finite: {pts:?}"
    );
}

/// The same skip must not swallow a leading segment that does sample, and
/// must keep dropping the duplicated seam vertex between two of them.
#[test]
fn sampling_still_joins_segments_at_their_seam() {
    use document::entities::{Polyline3D, Vertex3DPolyline};

    let mut pl = Polyline3D::new();
    pl.vertices = vec![
        Vertex3DPolyline::from_xyz(0.0, 0.0, 0.0),
        Vertex3DPolyline::from_xyz(10.0, 0.0, 0.0),
        Vertex3DPolyline::from_xyz(10.0, 10.0, 0.0),
    ];

    let pts = sample_entity_xy(&EntityType::Polyline3D(Box::new(pl)));
    let seam = [10.0, 0.0];
    assert_eq!(
        pts.iter().filter(|p| **p == seam).count(),
        1,
        "the shared vertex appears once, not twice: {pts:?}"
    );
}

#[test]
fn preview_sampling_skips_edge_on_polyline2d_arc_segments() {
    use document::entities::{Polyline2D, Vertex2D};

    let mut pl = Polyline2D::new();
    let mut start = Vertex2D::new(Vector3::new(0.0, 0.0, 0.0));
    start.bulge = 1.0;
    pl.vertices = vec![start, Vertex2D::new(Vector3::new(2.0, 0.0, 0.0))];
    pl.normal = Vector3::new(1.0, 0.0, 0.0);

    let pts = preview_sample_xy(&EntityType::Polyline2D(Box::new(pl)));
    assert!(
        pts.is_empty(),
        "edge-on arc segments are skipped instead of panicking: {pts:?}"
    );
}

#[test]
fn trim_circle_with_tangent_arcs_touching_at_endpoints() {
    use document::entities::{Arc as ArcEnt, Circle as CircleEnt};
    let mut c = CircleEnt::new();
    c.common.handle = Handle::new(1);
    c.center = Vector3::new(0.0, 0.0, 0.0);
    c.radius = 10.0;

    // Arc 1: center (20, 0), r = 10, from PI/2 to PI (endpoint at (10, 0))
    let mut a1 = ArcEnt::new();
    a1.common.handle = Handle::new(2);
    a1.center = Vector3::new(20.0, 0.0, 0.0);
    a1.radius = 10.0;
    a1.start_angle = std::f64::consts::FRAC_PI_2;
    a1.end_angle = std::f64::consts::PI;

    // Arc 2: center (-20, 0), r = 10, from 0 to PI/2 (endpoint at (-10, 0))
    let mut a2 = ArcEnt::new();
    a2.common.handle = Handle::new(3);
    a2.center = Vector3::new(-20.0, 0.0, 0.0);
    a2.radius = 10.0;
    a2.start_angle = 0.0;
    a2.end_angle = std::f64::consts::FRAC_PI_2;

    let all = vec![
        EntityType::Circle(c),
        EntityType::Arc(a1),
        EntityType::Arc(a2),
    ];
    let geos = build_geos(&all);

    // Click on top of the circle at (0, 10)
    let survivors = pick_trim_at(&all, &geos, Handle::new(1), 0.0, 10.0);
    assert!(
        survivors.is_some(),
        "trimming circle between two tangent arc endpoints must succeed"
    );
    let pieces = survivors.unwrap();
    assert_eq!(pieces.len(), 1, "expected 1 surviving arc piece");
    if let EntityType::Arc(arc) = &pieces[0] {
        assert!((arc.radius - 10.0).abs() < 1e-6);
        let span = {
            let s = (arc.end_angle - arc.start_angle).rem_euclid(TAU);
            if s == 0.0 {
                TAU
            } else {
                s
            }
        };
        let mid_ang = arc.start_angle + span * 0.5;
        let mid_y = mid_ang.sin();
        assert!(
            mid_y < 0.0,
            "bottom half should survive when clicking top half"
        );
    } else {
        panic!("expected Arc survivor");
    }
}

#[test]
fn trim_circle_between_two_tangent_lines() {
    use document::entities::{Circle as CircleEnt, Line as LineEnt};
    let mut c = CircleEnt::new();
    c.common.handle = Handle::new(1);
    c.center = Vector3::new(0.0, 0.0, 0.0);
    c.radius = 10.0;

    // Line 1: tangent at top (0, 10), from (-20, 10) to (20, 10)
    let mut l1 = LineEnt::new();
    l1.common.handle = Handle::new(2);
    l1.start = Vector3::new(-20.0, 10.0, 0.0);
    l1.end = Vector3::new(20.0, 10.0, 0.0);

    // Line 2: tangent at bottom (0, -10), from (-20, -10) to (20, -10)
    let mut l2 = LineEnt::new();
    l2.common.handle = Handle::new(3);
    l2.start = Vector3::new(-20.0, -10.0, 0.0);
    l2.end = Vector3::new(20.0, -10.0, 0.0);

    let all = vec![
        EntityType::Circle(c),
        EntityType::Line(l1),
        EntityType::Line(l2),
    ];
    let geos = build_geos(&all);

    // Trim circle by clicking right side at (10, 0)
    let survivors = pick_trim_at(&all, &geos, Handle::new(1), 10.0, 0.0);
    assert!(
        survivors.is_some(),
        "trimming circle between two tangent lines must succeed"
    );
    let pieces = survivors.unwrap();
    assert_eq!(pieces.len(), 1, "expected 1 surviving arc piece");
    let EntityType::Arc(arc) = &pieces[0] else {
        panic!("expected Arc")
    };

    let arc_start = glam::DVec3::new(
        arc.radius * arc.start_angle.cos(),
        arc.radius * arc.start_angle.sin(),
        0.0,
    );
    let arc_end = glam::DVec3::new(
        arc.radius * arc.end_angle.cos(),
        arc.radius * arc.end_angle.sin(),
        0.0,
    );

    println!("arc start: {:?}, end: {:?}", arc_start, arc_end);

    // Now trim line 1 by clicking at (10, 10)
    let l1_survivors = pick_trim_at(&all, &geos, Handle::new(2), 10.0, 10.0);
    assert!(l1_survivors.is_some(), "trimming line 1 must succeed");
    let l1_pieces = l1_survivors.unwrap();
    assert_eq!(l1_pieces.len(), 1);
    let EntityType::Line(trimmed_l1) = &l1_pieces[0] else {
        panic!("expected Line")
    };
    println!(
        "trimmed line 1 start: {:?}, end: {:?}",
        trimmed_l1.start, trimmed_l1.end
    );

    // Check distance between trimmed line 1 end and arc start
    let line_end = glam::DVec3::new(trimmed_l1.end.x, trimmed_l1.end.y, trimmed_l1.end.z);
    let diff = (line_end - arc_start).length();
    println!(
        "Distance between line endpoint and arc endpoint: {:e}",
        diff
    );

    // Now test an angled / non-axis-aligned case from external point
    let c_center = glam::DVec3::new(123.45, 67.89, 0.0);
    let c_radius = 25.0;
    let p_ext1 = glam::DVec3::new(200.0, 150.0, 0.0);
    let p_ext2 = glam::DVec3::new(50.0, -20.0, 0.0);

    let get_tangents = |p: glam::DVec3| {
        let k_curve = ocs_geom::geom2d::Curve::Circle(ocs_geom::geom2d::Circle {
            centre: [c_center.x, c_center.y],
            radius: c_radius,
        });
        let pts = ocs_geom::geom2d::tangent_from(&k_curve, [p.x, p.y]);
        (
            glam::DVec3::new(pts[0].point[0], pts[0].point[1], 0.0),
            glam::DVec3::new(pts[1].point[0], pts[1].point[1], 0.0),
        )
    };
    let t1 = get_tangents(p_ext1).0;
    let t2 = get_tangents(p_ext2).1;

    let mut c_rot = CircleEnt::new();
    c_rot.common.handle = Handle::new(10);
    c_rot.center = Vector3::new(c_center.x, c_center.y, c_center.z);
    c_rot.radius = c_radius;

    // Line 1 from p_ext1 extending PAST t1 to make it a boundary line crossing tangent
    let dir1 = (t1 - p_ext1).normalize();
    let mut l_rot1 = LineEnt::new();
    l_rot1.common.handle = Handle::new(11);
    l_rot1.start = Vector3::new(p_ext1.x, p_ext1.y, 0.0);
    l_rot1.end = Vector3::new((t1 + dir1 * 20.0).x, (t1 + dir1 * 20.0).y, 0.0);

    let dir2 = (t2 - p_ext2).normalize();
    let mut l_rot2 = LineEnt::new();
    l_rot2.common.handle = Handle::new(12);
    l_rot2.start = Vector3::new(p_ext2.x, p_ext2.y, 0.0);
    l_rot2.end = Vector3::new((t2 + dir2 * 20.0).x, (t2 + dir2 * 20.0).y, 0.0);

    let all_rot = vec![
        EntityType::Circle(c_rot.clone()),
        EntityType::Line(l_rot1.clone()),
        EntityType::Line(l_rot2.clone()),
    ];
    let geos_rot = build_geos(&all_rot);

    // Click circle between them
    let mid_click = c_center + (t1 + t2 - 2.0 * c_center).normalize() * c_radius;
    let rot_survivors = pick_trim_at(
        &all_rot,
        &geos_rot,
        Handle::new(10),
        mid_click.x,
        mid_click.y,
    );
    assert!(
        rot_survivors.is_some(),
        "trimming circle between angled tangent lines must succeed"
    );
    let pieces = rot_survivors.unwrap();
    assert_eq!(pieces.len(), 1, "expected 1 surviving arc piece");
    let EntityType::Arc(a) = &pieces[0] else {
        panic!("expected Arc")
    };
    let a_start = c_center
        + glam::DVec3::new(
            a.radius * a.start_angle.cos(),
            a.radius * a.start_angle.sin(),
            0.0,
        );
    let a_end = c_center
        + glam::DVec3::new(
            a.radius * a.end_angle.cos(),
            a.radius * a.end_angle.sin(),
            0.0,
        );
    let err_t1 = (a_start - t1).length().min((a_end - t1).length());
    let err_t2 = (a_start - t2).length().min((a_end - t2).length());
    assert!(
        err_t1 < 1e-9,
        "cut point must land within grip tolerance of t1: got {err_t1:e}"
    );
    assert!(
        err_t2 < 1e-9,
        "cut point must land within grip tolerance of t2: got {err_t2:e}"
    );
}

#[test]
fn trim_ellipse_with_tangent_arcs_touching_at_endpoints() {
    use document::entities::{Arc as ArcEnt, Ellipse as EllipseEnt};
    let mut e = EllipseEnt::new();
    e.common.handle = Handle::new(10);
    e.center = Vector3::new(0.0, 0.0, 0.0);
    e.major_axis = Vector3::new(20.0, 0.0, 0.0);
    e.minor_axis_ratio = 0.5; // b = 10
    e.start_parameter = 0.0;
    e.end_parameter = std::f64::consts::TAU;

    // Arc 1 touches right vertex at (20, 0): center (30, 0), r = 10, from PI/2 to PI
    let mut a1 = ArcEnt::new();
    a1.common.handle = Handle::new(11);
    a1.center = Vector3::new(30.0, 0.0, 0.0);
    a1.radius = 10.0;
    a1.start_angle = std::f64::consts::FRAC_PI_2;
    a1.end_angle = std::f64::consts::PI;

    // Arc 2 touches left vertex at (-20, 0): center (-30, 0), r = 10, from 0 to PI/2
    let mut a2 = ArcEnt::new();
    a2.common.handle = Handle::new(12);
    a2.center = Vector3::new(-30.0, 0.0, 0.0);
    a2.radius = 10.0;
    a2.start_angle = 0.0;
    a2.end_angle = std::f64::consts::FRAC_PI_2;

    let all = vec![
        EntityType::Ellipse(Box::new(e)),
        EntityType::Arc(a1),
        EntityType::Arc(a2),
    ];
    let geos = build_geos(&all);

    // Click top of ellipse at (0, 10)
    let survivors = pick_trim_at(&all, &geos, Handle::new(10), 0.0, 10.0);
    assert!(
        survivors.is_some(),
        "trimming ellipse between two tangent arc endpoints must succeed"
    );
    let pieces = survivors.unwrap();
    assert_eq!(pieces.len(), 1, "expected 1 surviving ellipse piece");
    if let EntityType::Ellipse(ell) = &pieces[0] {
        assert!((ell.major_axis.x - 20.0).abs() < 1e-6);
    } else {
        panic!("expected Ellipse survivor");
    }
}

#[test]
fn trim_ellipse_selection_tracking_near_breakpoint() {
    use document::entities::{Ellipse as EllipseEnt, Line as LineEnt};
    use std::f64::consts::TAU;

    let mut e = EllipseEnt::new();
    e.common.handle = Handle::new(10);
    e.center = Vector3::new(0.0, 0.0, 0.0);
    e.major_axis = Vector3::new(20.0, 0.0, 0.0);
    e.minor_axis_ratio = 0.5; // a = 20, b = 10
    e.start_parameter = 0.0;
    e.end_parameter = TAU;

    // Cutting line 1 crossing at t = PI/4 (45 degrees parametric):
    // At t = PI/4: x = 20 * cos(PI/4) = 14.142, y = 10 * sin(PI/4) = 7.071
    // (Polar angle is atan2(7.071, 14.142) = 26.56 degrees!)
    let mut l1 = LineEnt::new();
    l1.common.handle = Handle::new(11);
    l1.start = Vector3::new(0.0, 0.0, 0.0);
    l1.end = Vector3::new(30.0, 15.0, 0.0); // passes through (14.142, 7.071)

    // Cutting line 2 crossing at t = 3*PI/4:
    let mut l2 = LineEnt::new();
    l2.common.handle = Handle::new(12);
    l2.start = Vector3::new(0.0, 0.0, 0.0);
    l2.end = Vector3::new(-30.0, 15.0, 0.0);

    let all = vec![
        EntityType::Ellipse(Box::new(e)),
        EntityType::Line(l1),
        EntityType::Line(l2),
    ];
    let geos = build_geos(&all);

    // Click 1: Click at t = 40 deg parametric (x = 20*cos(40°), y = 10*sin(40°))
    // Polar angle is atan(0.5 * tan(40°)) ≈ 22.7°.
    // This is before PI/4. Surviving piece should run between the cuts.
    let t_before = 40.0_f64.to_radians();
    let px_before = 20.0 * t_before.cos();
    let py_before = 10.0 * t_before.sin();
    let res_before = pick_trim_at(&all, &geos, Handle::new(10), px_before, py_before);
    assert!(res_before.is_some(), "trimming at 40 deg must succeed");
    let pieces_before = res_before.unwrap();
    assert_eq!(pieces_before.len(), 1);

    // Click 2: Click at t = 50 deg parametric (x = 20*cos(50°), y = 10*sin(50°))
    // Polar angle is atan(0.5 * tan(50°)) ≈ 30.77°.
    // Visually and parametrically, 50° is in the top segment (between PI/4 and 3*PI/4).
    // Without the fix, 30.77° polar angle would be < 45° parametric, selecting the WRONG segment!
    let t_after = 50.0_f64.to_radians();
    let px_after = 20.0 * t_after.cos();
    let py_after = 10.0 * t_after.sin();
    let res_after = pick_trim_at(&all, &geos, Handle::new(10), px_after, py_after);
    assert!(res_after.is_some(), "trimming at 50 deg must succeed");
    let pieces_after = res_after.unwrap();
    assert_eq!(pieces_after.len(), 1);

    // Click 3 & 4: Click slightly INSIDE and OUTSIDE the ellipse near 50 deg.
    // Even when displaced by 3 units (pick-box offset when zoomed out),
    // orthogonal projection must still correctly identify the top segment!
    let nx = 10.0 * t_after.cos();
    let ny = 20.0 * t_after.sin();
    let nlen = nx.hypot(ny);
    let (unx, uny) = (nx / nlen, ny / nlen);

    // Displaced outside:
    let res_out = pick_trim_at(
        &all,
        &geos,
        Handle::new(10),
        px_after + 3.0 * unx,
        py_after + 3.0 * uny,
    );
    assert!(
        res_out.is_some(),
        "trimming at displaced outside point must succeed"
    );

    // Displaced inside:
    let res_in = pick_trim_at(
        &all,
        &geos,
        Handle::new(10),
        px_after - 3.0 * unx,
        py_after - 3.0 * uny,
    );
    assert!(
        res_in.is_some(),
        "trimming at displaced inside point must succeed"
    );

    if let (
        EntityType::Ellipse(surv_after),
        EntityType::Ellipse(surv_out),
        EntityType::Ellipse(surv_in),
    ) = (&pieces_after[0], &res_out.unwrap()[0], &res_in.unwrap()[0])
    {
        assert!(
            (surv_out.start_parameter - surv_after.start_parameter).abs() < 1e-4,
            "displaced outside point should select the same segment as point on curve"
        );
        assert!(
            (surv_in.start_parameter - surv_after.start_parameter).abs() < 1e-4,
            "displaced inside point should select the same segment as point on curve"
        );
    }
}

#[test]
fn trim_arc_selection_tracking_near_start_endpoint() {
    use document::entities::{Arc as ArcEnt, Line as LineEnt};
    // Arc from 0.5 to 2.0 rad (~28.6° to 114.6°), radius 10.0
    let mut a = ArcEnt::new();
    a.common.handle = Handle::new(20);
    a.center = Vector3::new(0.0, 0.0, 0.0);
    a.radius = 10.0;
    a.start_angle = 0.5;
    a.end_angle = 2.0;

    // Boundary line crossing arc at midpoint ~ 1.25 rad
    let mid = 1.25_f64;
    let mut l = LineEnt::new();
    l.common.handle = Handle::new(21);
    l.start = Vector3::new(0.0, 0.0, 0.0);
    l.end = Vector3::new(20.0 * mid.cos(), 20.0 * mid.sin(), 0.0);

    let all = vec![EntityType::Arc(a), EntityType::Line(l)];
    let geos = build_geos(&all);

    // Hover slightly CW of start endpoint (e.g. angle = 0.49 rad, outside the arc by ~0.5 degree)
    let click_ang = 0.49_f64;
    let px = 10.0 * click_ang.cos();
    let py = 10.0 * click_ang.sin();
    let res = pick_trim_at(&all, &geos, Handle::new(20), px, py);
    assert!(res.is_some(), "trim near start endpoint must succeed");
    let pieces = res.unwrap();
    assert_eq!(pieces.len(), 1, "expected 1 surviving arc piece");
    if let EntityType::Arc(surv) = &pieces[0] {
        // It must remove the start-half [0.5, 1.25] and keep the end-half [1.25, 2.0].
        // If the bug were present, it would snap to 1.0 (end-half removed, start-half kept).
        assert!(
            (surv.end_angle - 2.0).abs() < 0.05,
            "survivor should be the end-half [1.25, 2.0], got start={} end={}",
            surv.start_angle,
            surv.end_angle
        );
    } else {
        panic!("expected Arc survivor");
    }
}

#[test]
fn tangent_circles_or_arcs_trim() {
    use document::entities::{Arc as ArcEnt, Circle as CircleEnt};
    let mut c1 = CircleEnt::new();
    c1.common.handle = Handle::new(1);
    c1.center = Vector3::new(0.0, 0.0, 0.0);
    c1.radius = 10.0;

    let mut c2 = CircleEnt::new();
    c2.common.handle = Handle::new(2);
    c2.center = Vector3::new(20.0, 0.0, 0.0);
    c2.radius = 10.0;

    let all = vec![
        EntityType::Circle(c1.clone()),
        EntityType::Circle(c2.clone()),
    ];
    let geos = build_geos(&all);
    let curve1 = entity_curve_xy(&EntityType::Circle(c1.clone())).unwrap();
    let ts = cut_params(&curve1, Handle::new(1), &geos);
    assert_eq!(
        ts,
        vec![0.0],
        "circle1 tangent to circle2 must have cut at t=0"
    );

    // Arc1 touching circle2 tangently
    let mut a1 = ArcEnt::new();
    a1.common.handle = Handle::new(3);
    a1.center = Vector3::new(0.0, 0.0, 0.0);
    a1.radius = 10.0;
    a1.start_angle = -1.0;
    a1.end_angle = 1.0;

    let all_arc = vec![EntityType::Arc(a1.clone()), EntityType::Circle(c2.clone())];
    let geos_arc = build_geos(&all_arc);
    let curve_arc = entity_curve_xy(&EntityType::Arc(a1.clone())).unwrap();
    let ts_arc = cut_params(&curve_arc, Handle::new(3), &geos_arc);
    assert_eq!(
        ts_arc,
        vec![0.5],
        "arc1 tangent to circle2 at midpoint must have cut at t=0.5"
    );

    let trim_res = pick_trim_at(&all_arc, &geos_arc, Handle::new(3), 10.0, 5.0);
    assert!(
        trim_res.is_some(),
        "trimming arc1 at tangent circle2 must succeed"
    );
    let pieces = trim_res.unwrap();
    assert_eq!(
        pieces.len(),
        1,
        "trimming half of arc should leave 1 survivor piece"
    );

    // 1. External tangency: Test across multiple angles and slight epsilons
    for angle in [0.0f64, 0.5, 1.0, 1.57, 2.5, std::f64::consts::PI, 4.0, 5.0] {
        for eps in [-1e-8, 0.0, 1e-8] {
            let dist = 20.0 + eps;
            let dx = dist * angle.cos();
            let dy = dist * angle.sin();
            let mut c_off = CircleEnt::new();
            c_off.common.handle = Handle::new(4);
            c_off.center = Vector3::new(dx, dy, 0.0);
            c_off.radius = 10.0;
            let all_off = vec![EntityType::Circle(c1.clone()), EntityType::Circle(c_off)];
            let geos_off = build_geos(&all_off);
            let ts_off = cut_params(&curve1, Handle::new(1), &geos_off);
            assert_eq!(
                ts_off.len(),
                1,
                "must find exactly 1 tangency cut at angle {angle}, eps {eps}"
            );
            let expected_t = (angle / TAU).rem_euclid(1.0);
            let actual_t = ts_off[0];
            let diff = (actual_t - expected_t).abs();
            let cyclic_diff = diff.min(1.0 - diff);
            assert!(
                cyclic_diff < 1e-5,
                "tangency t must match angle: got {actual_t}, expected {expected_t}"
            );
        }
    }

    // 2. Internal tangency: c1 (r=10) and c_inner (r=4) at (6, 0)
    let mut c_inner = CircleEnt::new();
    c_inner.common.handle = Handle::new(5);
    c_inner.center = Vector3::new(6.0, 0.0, 0.0);
    c_inner.radius = 4.0;
    let all_int = vec![
        EntityType::Circle(c1.clone()),
        EntityType::Circle(c_inner.clone()),
    ];
    let geos_int = build_geos(&all_int);
    let ts_int = cut_params(&curve1, Handle::new(1), &geos_int);
    assert_eq!(
        ts_int,
        vec![0.0],
        "internal tangency on c1 must have cut at t=0"
    );

    // And from c_inner's perspective (r=4 inside r=10):
    let curve_inner = entity_curve_xy(&EntityType::Circle(c_inner.clone())).unwrap();
    let ts_inner = cut_params(&curve_inner, Handle::new(5), &geos_int);
    assert_eq!(
        ts_inner,
        vec![0.0],
        "internal tangency on c_inner must have cut at t=0"
    );

    // 3. Two arcs touching tangently at (10, 0)
    // a_left: center (0, 0), radius 10, start=0, end=PI (passes through (10,0) at start t=0)
    let mut a_left = ArcEnt::new();
    a_left.common.handle = Handle::new(6);
    a_left.center = Vector3::new(0.0, 0.0, 0.0);
    a_left.radius = 10.0;
    a_left.start_angle = 0.0;
    a_left.end_angle = std::f64::consts::PI;

    // a_right: center (20, 0), radius 10, start=PI/2, end=3*PI/2 (passes through (10,0) at angle PI, midpoint t=0.5)
    let mut a_right = ArcEnt::new();
    a_right.common.handle = Handle::new(7);
    a_right.center = Vector3::new(20.0, 0.0, 0.0);
    a_right.radius = 10.0;
    a_right.start_angle = std::f64::consts::FRAC_PI_2;
    a_right.end_angle = 3.0 * std::f64::consts::FRAC_PI_2;

    let all_arcs = vec![
        EntityType::Arc(a_left.clone()),
        EntityType::Arc(a_right.clone()),
    ];
    let geos_arcs = build_geos(&all_arcs);
    let curve_right = entity_curve_xy(&EntityType::Arc(a_right.clone())).unwrap();
    let ts_right = cut_params(&curve_right, Handle::new(7), &geos_arcs);
    assert_eq!(
        ts_right,
        vec![0.5],
        "a_right must be cut at midpoint t=0.5 by tangent a_left"
    );

    let trim_right = pick_trim_at(&all_arcs, &geos_arcs, Handle::new(7), 15.0, 8.0);
    assert!(
        trim_right.is_some(),
        "trimming a_right at tangent a_left must succeed"
    );

    // 4. Circle trimmed by 2 tangent circles
    // c1 at (0, 0) r=10. c_right at (20, 0) r=10. c_left at (-20, 0) r=10.
    let mut c_left = CircleEnt::new();
    c_left.common.handle = Handle::new(8);
    c_left.center = Vector3::new(-20.0, 0.0, 0.0);
    c_left.radius = 10.0;
    let all_3c = vec![
        EntityType::Circle(c1.clone()),
        EntityType::Circle(c2.clone()),
        EntityType::Circle(c_left.clone()),
    ];
    let geos_3c = build_geos(&all_3c);
    let ts_3c = cut_params(&curve1, Handle::new(1), &geos_3c);
    assert_eq!(
        ts_3c.len(),
        2,
        "c1 touched by 2 tangent circles must have 2 cut points"
    );
    assert_eq!(ts_3c, vec![0.0, 0.5]);

    let trim_3c = pick_trim_at(&all_3c, &geos_3c, Handle::new(1), 0.0, 10.0);
    assert!(
        trim_3c.is_some(),
        "c1 with 2 tangent circles must be trimmable"
    );
    if let Some(surv) = trim_3c {
        assert_eq!(surv.len(), 1, "trimming c1 should leave 1 arc survivor");
    }

    // 5. Extending an arc to meet a tangent circle
    // a_short: center (0, 0), radius 10, start=0.5, end=1.5 (span ~ 1.0 rad)
    // Tangent circle c2 is at (20, 0), tangent point is at (10, 0) which is angle 0.
    // Clicking near start extends start CW towards 0.0.
    let mut a_short = ArcEnt::new();
    a_short.common.handle = Handle::new(9);
    a_short.center = Vector3::new(0.0, 0.0, 0.0);
    a_short.radius = 10.0;
    a_short.start_angle = 0.5;
    a_short.end_angle = 1.5;
    let all_ext = vec![
        EntityType::Arc(a_short.clone()),
        EntityType::Circle(c2.clone()),
    ];
    let geos_ext = build_geos(&all_ext);
    let ext_res = pick_extend_at(
        &all_ext,
        &geos_ext,
        Handle::new(9),
        10.0 * 0.6_f64.cos(),
        10.0 * 0.6_f64.sin(),
    );
    assert!(
        ext_res.is_some(),
        "extending arc towards tangent circle must succeed"
    );
    if let Some(EntityType::Arc(ext_arc)) = ext_res {
        let start_norm = norm(ext_arc.start_angle);
        assert!(
            start_norm < 1e-5 || (TAU - start_norm) < 1e-5,
            "extended arc start must reach 0.0 (tangent point)"
        );
    }
}

#[test]
fn skinny_ellipse_crossing_arc() {
    use document::entities::{Arc as ArcEnt, Ellipse as EllipseEnt};
    let mut e = EllipseEnt::new();
    e.common.handle = Handle::new(100);
    e.center = Vector3::new(0.0, 0.0, 0.0);
    e.major_axis = Vector3::new(100.0, 0.0, 0.0);
    e.minor_axis_ratio = 0.05; // b = 5, very skinny!
    e.start_parameter = 0.0;
    e.end_parameter = std::f64::consts::TAU;

    // Test arcs that physically cross the ellipse near its ends (x = 80, 90, 95, 98, 99)
    for &r in &[80.0, 90.0, 95.0, 98.0, 99.0] {
        let mut a = ArcEnt::new();
        a.common.handle = Handle::new(101);
        a.center = Vector3::new(0.0, 0.0, 0.0);
        a.radius = r;
        a.start_angle = -0.3;
        a.end_angle = 0.3;

        let all = vec![EntityType::Ellipse(Box::new(e.clone())), EntityType::Arc(a)];
        let geos = build_geos(&all);

        // Trim the ellipse tip beyond the arc (near x = 99.5, y = 0)
        let ell_res = pick_trim_at(&all, &geos, Handle::new(100), 99.9, 0.0);
        // Trim the arc near y = 0 (x = r, y = 0)
        let arc_res = pick_trim_at(&all, &geos, Handle::new(101), r, 0.0);
        assert!(
            ell_res.is_some(),
            "ellipse trim should succeed for crossing arc at r={r}"
        );
        assert!(
            arc_res.is_some(),
            "arc trim should succeed for crossing arc at r={r}"
        );
    }

    // Test off-axis arc crossing near the tip (center at (96, 20), radius 20, passing near (96, 0))
    {
        let mut a = ArcEnt::new();
        a.common.handle = Handle::new(102);
        a.center = Vector3::new(96.0, 20.0, 0.0);
        a.radius = 20.0;
        // Angle around -PI/2 (bottom point is (96, 0))
        a.start_angle = -std::f64::consts::FRAC_PI_2 - 0.4;
        a.end_angle = -std::f64::consts::FRAC_PI_2 + 0.4;

        let all = vec![EntityType::Ellipse(Box::new(e.clone())), EntityType::Arc(a)];
        let geos = build_geos(&all);

        let ell_res = pick_trim_at(&all, &geos, Handle::new(100), 99.0, 0.0);
        let arc_res = pick_trim_at(&all, &geos, Handle::new(102), 96.0, 0.0);
        assert!(
            ell_res.is_some(),
            "ellipse trim should succeed with off-axis crossing arc"
        );
        assert!(
            arc_res.is_some(),
            "arc trim should succeed with off-axis crossing arc"
        );
    }
}

#[test]
fn trim_line_tangent_to_arc() {
    use document::entities::{Arc as ArcEnt, Line as LineEnt};
    let mut l1 = LineEnt::new();
    l1.common.handle = Handle::new(1);
    l1.start = Vector3::new(-10.0, 0.0, 0.0);
    l1.end = Vector3::new(10.0, 0.0, 0.0);

    let mut a = ArcEnt::new();
    a.common.handle = Handle::new(2);
    a.center = Vector3::new(0.0, 5.0, 0.0);
    a.radius = 5.0;
    a.start_angle = -std::f64::consts::FRAC_PI_2;
    a.end_angle = std::f64::consts::PI;

    let all = vec![EntityType::Line(l1.clone()), EntityType::Arc(a.clone())];
    let geos = build_geos(&all);
    let curve_line = entity_curve_xy(&EntityType::Line(l1.clone())).unwrap();
    let ts_line = cut_params(&curve_line, Handle::new(1), &geos);
    assert!(
        !ts_line.is_empty(),
        "line must have cut point where tangent arc touches it: ts={:?}",
        ts_line
    );

    let curve_arc = entity_curve_xy(&EntityType::Arc(a.clone())).unwrap();
    let ts_arc = cut_params(&curve_arc, Handle::new(2), &geos);
    println!("ts_arc: {:?}", ts_arc);
}

#[test]
fn trim_arc_tangent_to_two_lines() {
    use crate::command::{TangentObject, WorkingPlane};
    use crate::modules::draw::draw::arc::{solve_arc_3_inputs, ArcPick};
    use document::entities::{Arc as CadArc, Line as LineEnt};

    let mut l1 = LineEnt::new();
    l1.common.handle = Handle::new(1);
    l1.start = Vector3::new(-10.0, 0.0, 0.0);
    l1.end = Vector3::new(10.0, 0.0, 0.0);

    let mut l2 = LineEnt::new();
    l2.common.handle = Handle::new(2);
    l2.start = Vector3::new(0.0, -10.0, 0.0);
    l2.end = Vector3::new(0.0, 10.0, 0.0);

    let t1 = TangentObject::Line {
        p1: DVec3::new(-10.0, 0.0, 0.0),
        p2: DVec3::new(10.0, 0.0, 0.0),
    };
    let t2 = TangentObject::Line {
        p1: DVec3::new(0.0, -10.0, 0.0),
        p2: DVec3::new(0.0, 10.0, 0.0),
    };

    // Middle point: (1 - sqrt(0.5), 1 - sqrt(0.5)) -> radius ~ 1
    let mid = DVec3::new(1.0 - (0.5_f64).sqrt(), 1.0 - (0.5_f64).sqrt(), 0.0);
    let sol = solve_arc_3_inputs(
        ArcPick::Tangent {
            target: t1,
            hit: DVec3::new(2.0, 0.0, 0.0),
        },
        ArcPick::Point(mid),
        ArcPick::Tangent {
            target: t2,
            hit: DVec3::new(0.0, 2.0, 0.0),
        },
        WorkingPlane::default(),
    );

    let (center, radius, sa, ea) = sol.expect("must solve arc tangent to two lines");
    let mut arc = CadArc::new();
    arc.common.handle = Handle::new(3);
    arc.center = Vector3::new(center.x, center.y, center.z);
    arc.radius = radius;
    arc.start_angle = sa;
    arc.end_angle = ea;

    let all = vec![
        EntityType::Line(l1.clone()),
        EntityType::Line(l2.clone()),
        EntityType::Arc(arc.clone()),
    ];
    let geos = build_geos(&all);

    let curve_l1 = entity_curve_xy(&EntityType::Line(l1.clone())).unwrap();
    let ts_l1 = cut_params(&curve_l1, Handle::new(1), &geos);
    println!("ts_l1: {:?}", ts_l1);

    let curve_l2 = entity_curve_xy(&EntityType::Line(l2.clone())).unwrap();
    let ts_l2 = cut_params(&curve_l2, Handle::new(2), &geos);
    println!("ts_l2: {:?}", ts_l2);

    let curve_arc = entity_curve_xy(&EntityType::Arc(arc.clone())).unwrap();
    let ts_arc = cut_params(&curve_arc, Handle::new(3), &geos);
    println!("ts_arc: {:?}", ts_arc);

    assert!(!ts_l1.is_empty(), "Line 1 must be cut: ts_l1={:?}", ts_l1);
    assert!(!ts_l2.is_empty(), "Line 2 must be cut: ts_l2={:?}", ts_l2);

    // Test trimming line 1 arm between (1, 0) and (10, 0)
    let trim_l1 = pick_trim_at(&all, &geos, Handle::new(1), 5.0, 0.0);
    println!("trim_l1: {:?}", trim_l1);
    assert!(trim_l1.is_some(), "trimming line 1 arm must succeed");

    // Test trimming line 2 arm between (0, 1) and (0, 10)
    let trim_l2 = pick_trim_at(&all, &geos, Handle::new(2), 0.0, 5.0);
    println!("trim_l2: {:?}", trim_l2);
    assert!(trim_l2.is_some(), "trimming line 2 arm must succeed");

    // Test trimming the arc
    let trim_arc = pick_trim_at(&all, &geos, Handle::new(3), mid.x, mid.y);
    println!("trim_arc: {:?}", trim_arc);
}

#[test]
fn trim_arc_tangent_angled_lines() {
    use crate::command::{TangentObject, WorkingPlane};
    use crate::modules::draw::draw::arc::{solve_arc_3_inputs, ArcPick};
    use document::entities::{Arc as CadArc, Line as LineEnt};

    // Two lines meeting at (0, 0): one along (cos(20 deg), sin(20 deg)), other along (cos(80 deg), sin(80 deg))
    let a1 = 20.0_f64.to_radians();
    let a2 = 80.0_f64.to_radians();
    let dir1 = DVec3::new(a1.cos(), a1.sin(), 0.0);
    let dir2 = DVec3::new(a2.cos(), a2.sin(), 0.0);

    let mut l1 = LineEnt::new();
    l1.common.handle = Handle::new(1);
    l1.start = Vector3::new(-10.0 * dir1.x, -10.0 * dir1.y, 0.0);
    l1.end = Vector3::new(50.0 * dir1.x, 50.0 * dir1.y, 0.0);

    let mut l2 = LineEnt::new();
    l2.common.handle = Handle::new(2);
    l2.start = Vector3::new(-10.0 * dir2.x, -10.0 * dir2.y, 0.0);
    l2.end = Vector3::new(50.0 * dir2.x, 50.0 * dir2.y, 0.0);

    let t1 = TangentObject::Line {
        p1: DVec3::new(l1.start.x, l1.start.y, 0.0),
        p2: DVec3::new(l1.end.x, l1.end.y, 0.0),
    };
    let t2 = TangentObject::Line {
        p1: DVec3::new(l2.start.x, l2.start.y, 0.0),
        p2: DVec3::new(l2.end.x, l2.end.y, 0.0),
    };

    // Midpoint between points at distance 20 on the bisector
    let bisector_angle = (a1 + a2) * 0.5;
    let mid = DVec3::new(
        15.0 * bisector_angle.cos(),
        15.0 * bisector_angle.sin(),
        0.0,
    );

    let sol = solve_arc_3_inputs(
        ArcPick::Tangent {
            target: t1,
            hit: DVec3::new(20.0 * dir1.x, 20.0 * dir1.y, 0.0),
        },
        ArcPick::Point(mid),
        ArcPick::Tangent {
            target: t2,
            hit: DVec3::new(20.0 * dir2.x, 20.0 * dir2.y, 0.0),
        },
        WorkingPlane::default(),
    );

    let (center, radius, sa, ea) = sol.expect("must solve arc tangent to two angled lines");
    let mut arc = CadArc::new();
    arc.common.handle = Handle::new(3);
    arc.center = Vector3::new(center.x, center.y, center.z);
    arc.radius = radius;
    arc.start_angle = sa;
    arc.end_angle = ea;

    let all = vec![
        EntityType::Line(l1.clone()),
        EntityType::Line(l2.clone()),
        EntityType::Arc(arc.clone()),
    ];
    let geos = build_geos(&all);

    let curve_l1 = entity_curve_xy(&EntityType::Line(l1.clone())).unwrap();
    let ts_l1 = cut_params(&curve_l1, Handle::new(1), &geos);
    println!("angled ts_l1: {:?}", ts_l1);

    let curve_l2 = entity_curve_xy(&EntityType::Line(l2.clone())).unwrap();
    let ts_l2 = cut_params(&curve_l2, Handle::new(2), &geos);
    println!("angled ts_l2: {:?}", ts_l2);

    // We expect l1 to have at least 2 cuts: the intersection with l2 at (0,0) and the tangent point with arc!
    assert!(
        ts_l1.len() >= 2,
        "Line 1 must have intersection and tangent cut: got {:?}",
        ts_l1
    );
    assert!(
        ts_l2.len() >= 2,
        "Line 2 must have intersection and tangent cut: got {:?}",
        ts_l2
    );

    // Trimming l1 arm past the tangent point
    let click_l1 = 40.0 * dir1;
    let trim_l1 = pick_trim_at(&all, &geos, Handle::new(1), click_l1.x, click_l1.y);
    println!("angled trim_l1: {:?}", trim_l1);
    assert!(trim_l1.is_some(), "trimming line 1 must succeed");
}

#[test]
fn arc_tangent_line_precision_sweep() {
    use crate::command::{TangentObject, WorkingPlane};
    use crate::modules::draw::draw::arc::{solve_arc_3_inputs, ArcPick};
    use document::entities::{Arc as CadArc, Line as LineEnt};

    let mut max_dist = 0.0_f64;
    let mut failed_cuts = 0;

    for i in 1..36 {
        let angle_deg = i as f64 * 5.0; // 5 to 175 degrees
        let a2 = angle_deg.to_radians();

        let dir1 = DVec3::new(1.0, 0.0, 0.0);
        let dir2 = DVec3::new(a2.cos(), a2.sin(), 0.0);

        let mut l1 = LineEnt::new();
        l1.common.handle = Handle::new(1);
        l1.start = Vector3::new(-50.0, 0.0, 0.0);
        l1.end = Vector3::new(150.0, 0.0, 0.0);

        let mut l2 = LineEnt::new();
        l2.common.handle = Handle::new(2);
        l2.start = Vector3::new(-50.0 * dir2.x, -50.0 * dir2.y, 0.0);
        l2.end = Vector3::new(150.0 * dir2.x, 150.0 * dir2.y, 0.0);

        let t1 = TangentObject::Line {
            p1: DVec3::new(l1.start.x, l1.start.y, 0.0),
            p2: DVec3::new(l1.end.x, l1.end.y, 0.0),
        };
        let t2 = TangentObject::Line {
            p1: DVec3::new(l2.start.x, l2.start.y, 0.0),
            p2: DVec3::new(l2.end.x, l2.end.y, 0.0),
        };

        let bisector = (dir1 + dir2).normalize();
        let mid = bisector * 30.0;

        let sol = solve_arc_3_inputs(
            ArcPick::Tangent {
                target: t1,
                hit: DVec3::new(50.0, 0.0, 0.0),
            },
            ArcPick::Point(mid),
            ArcPick::Tangent {
                target: t2,
                hit: dir2 * 50.0,
            },
            WorkingPlane::default(),
        );

        if let Some((center, radius, sa, ea)) = sol {
            let mut arc = CadArc::new();
            arc.common.handle = Handle::new(3);
            arc.center = Vector3::new(center.x, center.y, center.z);
            arc.radius = radius;
            arc.start_angle = sa;
            arc.end_angle = ea;

            let all = vec![
                EntityType::Line(l1.clone()),
                EntityType::Line(l2.clone()),
                EntityType::Arc(arc.clone()),
            ];
            let geos = build_geos(&all);

            let curve_l1 = entity_curve_xy(&EntityType::Line(l1.clone())).unwrap();
            let ts_l1 = cut_params(&curve_l1, Handle::new(1), &geos);

            let curve_l2 = entity_curve_xy(&EntityType::Line(l2.clone())).unwrap();
            let ts_l2 = cut_params(&curve_l2, Handle::new(2), &geos);

            if ts_l1.len() < 2 || ts_l2.len() < 2 {
                failed_cuts += 1;
                println!(
                    "FAILED at angle {angle_deg} deg: ts_l1={:?}, ts_l2={:?}",
                    ts_l1, ts_l2
                );
            }

            // Check distance of arc endpoints to line
            let ep1 = [center.x + radius * sa.cos(), center.y + radius * sa.sin()];
            let d1 = (ep1[1] - 0.0).abs(); // distance to l1 (y=0)
            if d1 > max_dist {
                max_dist = d1;
            }
        }
    }
    println!("Sweep results: failed_cuts={failed_cuts}, max_dist={max_dist:e}");
    assert_eq!(failed_cuts, 0, "No cuts should fail across angle sweep");
}
