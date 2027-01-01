use super::curve_tests::{line_geom, plain_line, xy_circle};
use super::*;

#[test]
fn closest_point_on_triangle_2d_handles_inside_edge_and_vertex() {
    let (a, b, c) = ([0.0f32, 0.0], [10.0, 0.0], [0.0, 10.0]);
    // Interior → itself, with barycentric weights for (a, b, c).
    let (q, d2, w) = closest_point_on_tri_2d([2.0, 2.0], a, b, c);
    assert!((q[0] - 2.0).abs() < 1e-6 && (q[1] - 2.0).abs() < 1e-6);
    assert!(d2 < 1e-12);
    assert!(
        (w[0] - 0.6).abs() < 1e-6 && (w[1] - 0.2).abs() < 1e-6 && (w[2] - 0.2).abs() < 1e-6
    );
    // Outside near an edge → foot on the edge.
    let (q, d2, w) = closest_point_on_tri_2d([5.0, -3.0], a, b, c);
    assert!((q[0] - 5.0).abs() < 1e-6 && q[1].abs() < 1e-6);
    assert!((d2 - 9.0).abs() < 1e-6);
    assert!(w[2].abs() < 1e-6, "edge AB carries no C weight: {w:?}");
    // Outside near a vertex → the vertex.
    let (q, d2, _) = closest_point_on_tri_2d([-4.0, -3.0], a, b, c);
    assert!(q[0].abs() < 1e-6 && q[1].abs() < 1e-6);
    assert!((d2 - 25.0).abs() < 1e-6);
}

#[test]
fn foot_on_triangle_needs_off_plane_base_and_inside_landing() {
    let (a, b, c) = (
        DVec3::new(0.0, 0.0, 5.0),
        DVec3::new(10.0, 0.0, 5.0),
        DVec3::new(0.0, 10.0, 5.0),
    );
    // Base below the face interior → foot straight above it.
    let foot = foot_on_triangle(DVec3::new(2.0, 3.0, 0.0), a, b, c).expect("interior foot");
    assert!((foot - DVec3::new(2.0, 3.0, 5.0)).length() < 1e-9);
    // Base outside the triangle's span → the foot misses it.
    assert!(foot_on_triangle(DVec3::new(9.0, 9.0, 0.0), a, b, c).is_none());
    // Base already in the face plane → perpendicular undefined.
    assert!(foot_on_triangle(DVec3::new(2.0, 3.0, 5.0), a, b, c).is_none());
}

#[test]
fn snap3d_master_and_set_gate_independently_of_2d() {
    let mut s = Snapper::default();
    // Defaults: master on; every 3D mode configured except
    // Nearest-to-face, which would mask the discrete snaps.
    assert!(s.is_on_3d(SnapType::Vertex));
    assert!(s.is_on_3d(SnapType::EdgeMidpoint));
    assert!(!s.is_on_3d(SnapType::NearestFace));
    // The 2D master has no say over 3D modes.
    s.snap_enabled = false;
    assert!(s.is_on_3d(SnapType::Vertex));
    // Per-mode toggle.
    s.toggle_3d(SnapType::Vertex);
    assert!(!s.is_on_3d(SnapType::Vertex));
    assert!(s.is_on_3d(SnapType::EdgeMidpoint));
    // Master toggle gates the whole 3D system, keeping the set.
    s.toggle_snap3d();
    assert!(!s.is_on_3d(SnapType::EdgeMidpoint));
    assert!(s.enabled3d.contains(&SnapType::EdgeMidpoint));
    s.toggle_snap3d();
    assert!(s.is_on_3d(SnapType::EdgeMidpoint));
    // 3D modes never leak into the 2D set.
    assert!(!s.is_on(SnapType::Vertex));
    assert!(!s.is_on(SnapType::EdgeMidpoint));
}

#[test]
fn otrack_ray_hysteresis_keeps_a_same_origin_axis_only_within_four_pixels() {
    let prev = Some((DVec3::ZERO, DVec3::X));
    assert_eq!(otrack_ray_score(prev, DVec3::ZERO, DVec3::X, 8.0), 4.0);
    assert_eq!(otrack_ray_score(prev, DVec3::ZERO, -DVec3::X, 8.0), 4.0);
    assert_eq!(otrack_ray_score(prev, DVec3::Y, DVec3::X, 8.0), 8.0);
    assert_eq!(otrack_ray_score(prev, DVec3::ZERO, DVec3::Y, 8.0), 8.0);
}

#[test]
fn snap_hysteresis_retains_only_verified_discrete_features() {
    let make = |x: f64, kind| SnapResult {
        world: DVec3::new(x, 0.0, 0.0),
        screen: Point::new(x as f32, 0.0),
        snap_type: kind,
        tangent_obj: None,
        deferred: None,
        extension_base: None,
        extension_base2: None,
        extension_origin: None,
        extension_dir: None,
        viewport: None,
        source: None,
        secondary_source: None,
        model_point: None,
    };
    let previous = make(8.0, SnapType::Endpoint);
    assert!(same_discrete_snap(
        previous,
        previous.world,
        SnapType::Endpoint
    ));
    assert!(!same_discrete_snap(
        previous,
        previous.world + DVec3::X,
        SnapType::Endpoint
    ));
    assert!(!same_discrete_snap(
        previous,
        previous.world,
        SnapType::Midpoint
    ));
    assert!(!same_discrete_snap(
        make(8.0, SnapType::Nearest),
        previous.world,
        SnapType::Nearest
    ));

    let challenger = make(10.0, SnapType::Midpoint);
    let held = keep_stable_snap(
        Some(challenger),
        Some((previous, 8.0 * 8.0)),
        Point::new(0.0, 0.0),
    );
    assert_eq!(held.unwrap().snap_type, SnapType::Endpoint);
    let released = keep_stable_snap(
        Some(challenger),
        Some((previous, 20.0 * 20.0)),
        Point::new(0.0, 0.0),
    );
    assert_eq!(released.unwrap().snap_type, SnapType::Midpoint);
    assert_eq!(
        keep_stable_snap(Some(challenger), None, Point::new(0.0, 0.0))
            .unwrap()
            .snap_type,
        SnapType::Midpoint,
    );
}

#[test]
fn tracking_active_covers_otrack_and_extension() {
    let mut s = Snapper {
        // OTRACK off, Extension not enabled → no acquisition.
        snap_enabled: true,
        otrack_enabled: false,
        ..Default::default()
    };
    assert!(!s.tracking_active());
    // Extension on with the snap master on → acquire, independent of OTRACK.
    s.enabled.insert(SnapType::Extension);
    assert!(s.tracking_active());
    // Extension is gated by the snap master.
    s.snap_enabled = false;
    assert!(!s.tracking_active());
    // OTRACK acquires regardless of the object-snap master.
    s.enabled.remove(&SnapType::Extension);
    s.otrack_enabled = true;
    assert!(s.tracking_active());
}

#[test]
fn hovering_an_acquired_point_twice_never_discards_its_tracking_source() {
    let mut snapper = Snapper {
        otrack_enabled: true,
        // The view/grid spacing must not merge two real vertices 10m apart.
        grid_spacing: 1000.0,
        ..Default::default()
    };
    let wire = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]].into(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = [wire];
    let view = Mat4::from_scale(Vec3::splat(0.01));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let make_hit = |x: f64| SnapResult {
        world: DVec3::new(x, 0.0, 0.0),
        screen: world_to_screen(DVec3::new(x, 0.0, 0.0), view, DVec3::ZERO, bounds),
        snap_type: SnapType::Endpoint,
        tangent_obj: None,
        deferred: None,
        extension_base: None,
        extension_base2: None,
        extension_origin: None,
        extension_dir: None,
        viewport: None,
        source: None,
        secondary_source: None,
        model_point: None,
    };
    let start = Instant::now();
    let dt = |millis| start + std::time::Duration::from_millis(millis);
    snapper.update_otrack_dwell(
        Some(make_hit(0.0)),
        &wires,
        view,
        DVec3::ZERO,
        bounds,
        dt(0),
    );
    snapper.update_otrack_dwell(
        Some(make_hit(0.0)),
        &wires,
        view,
        DVec3::ZERO,
        bounds,
        dt(300),
    );
    assert_eq!(snapper.tracking_points.len(), 1);
    snapper.update_otrack_dwell(
        Some(make_hit(0.0)),
        &wires,
        view,
        DVec3::ZERO,
        bounds,
        dt(650),
    );
    assert_eq!(
        snapper.tracking_points.len(),
        1,
        "repeated dwell must not toggle off a source"
    );
    snapper.update_otrack_dwell(
        Some(make_hit(10.0)),
        &wires,
        view,
        DVec3::ZERO,
        bounds,
        dt(700),
    );
    snapper.update_otrack_dwell(
        Some(make_hit(10.0)),
        &wires,
        view,
        DVec3::ZERO,
        bounds,
        dt(1000),
    );
    assert_eq!(
        snapper.tracking_points.len(),
        2,
        "both crossing origins remain acquired"
    );
    assert!(snapper.has_tracking_point(DVec3::new(0.0, 0.0, 0.0)));
    assert!(snapper.has_tracking_point(DVec3::new(10.0, 0.0, 0.0)));
}

#[test]
fn extension_allows_inward_and_outward_from_an_acquired_endpoint() {
    let view = Mat4::from_scale(Vec3::splat(0.01));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let origin = DVec3::ZERO;
    let outward = -DVec3::X;
    let inward = DVec3::new(4.0, 0.0, 0.0);
    let beyond = DVec3::new(-4.0, 0.0, 0.0);
    assert_eq!(
        extension_snap(inward, origin, outward, view, DVec3::ZERO, bounds, 25.0),
        Some(inward)
    );
    assert_eq!(
        extension_snap(beyond, origin, outward, view, DVec3::ZERO, bounds, 25.0),
        Some(beyond)
    );
    assert!(extension_snap(origin, origin, outward, view, DVec3::ZERO, bounds, 25.0).is_none());
}

#[test]
fn two_acquired_support_lines_can_cross_inside_a_segment() {
    let snapper = Snapper {
        otrack_enabled: true,
        osnap_radius_px: 25.0,
        tracking_points: vec![DVec3::ZERO, DVec3::new(5.0, 5.0, 0.0)],
        tracking_dirs: vec![vec![-DVec3::X], vec![DVec3::Y]],
        ..Default::default()
    };
    let view = Mat4::from_scale(Vec3::splat(0.01));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let cursor = DVec3::new(5.01, 0.02, 0.0);
    let hit = snapper
        .otrack_snap(
            OtrackQuery {
                cursor_world: cursor,
                view_rot: view,
                eye: DVec3::ZERO,
                bounds,
                polar_step_deg: None,
                last_point: None,
                required_crossing_ray: None,
                ortho: false,
                ucs_x: DVec3::X,
                ucs_y: DVec3::Y,
            },
            None,
        )
        .expect("acquired lines must intersect even behind the stored outward directions");
    assert!(hit.cross.is_some());
    assert!((hit.aligned - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-7);
}

#[test]
fn extension_acquisition_keeps_only_endpoints() {
    let mut s = Snapper::default();
    // A single line segment (0,0)-(10,0): its endpoints are vertices, its
    // midpoint and any extension foot are not.
    let wire = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]].into(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = [wire];

    // Extension-driven acquisition (endpoints_only): a midpoint — like an
    // extension foot the cursor paused on — is ignored, so it can't fill the
    // buffer and evict the real endpoint (#262).
    s.acquire_tracking_point(DVec3::new(5.0, 0.0, 0.0), &wires, true);
    assert!(s.tracking_points.is_empty());
    // The genuine endpoint is acquired.
    s.acquire_tracking_point(DVec3::new(10.0, 0.0, 0.0), &wires, true);
    assert_eq!(s.tracking_points.len(), 1);
    // OTRACK (endpoints_only = false) still acquires any snap point.
    s.acquire_tracking_point(DVec3::new(5.0, 0.0, 0.0), &wires, false);
    assert_eq!(s.tracking_points.len(), 2);
}

#[test]
fn base_to_corner_direction_is_tracked() {
    let mut s = Snapper {
        otrack_enabled: true,
        osnap_radius_px: 10.0,
        ..Default::default()
    };
    // An acquired corner of an existing line, and the base point (first
    // point) of the line currently being drawn.
    let corner = DVec3::new(8_000.0, 6_000.0, 0.0);
    s.tracking_points.push(corner);
    s.tracking_dirs.push(Vec::new());
    let base = DVec3::new(0.0, 0.0, 0.0);

    // A plain orthographic camera: world * 0.0001 → NDC.
    let view_rot = Mat4::from_scale(Vec3::splat(0.0001));
    let eye = glam::DVec3::ZERO;
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    // Cursor 5000 units along the base→corner ray (3-4-5 direction), nudged
    // a hair off it. The OTRACK result must retain that exact distance.
    let dir = (corner - base).normalize();
    let perp = DVec3::new(-dir.y, dir.x, 0.0);
    let cursor = base + dir * 5_000.0 + perp * 0.05;

    let hit = s
        .otrack_snap(
            OtrackQuery {
                cursor_world: cursor,
                view_rot,
                eye,
                bounds,
                polar_step_deg: None,
                last_point: Some(base),
                required_crossing_ray: None,
                ortho: false,
                ucs_x: DVec3::X,
                ucs_y: DVec3::Y,
            },
            None,
        )
        .expect("base→corner alignment should lock");
    // The aligned point lies on the base→corner line, and the reported base
    // is the command's base point (so typed-distance runs from there).
    let off = hit.aligned - base;
    let cross = off.x * dir.y - off.y * dir.x;
    assert!((off.length() - 5_000.0).abs() < 1e-10);
    assert!(
        cross.abs() < 1e-12,
        "aligned point off the base→corner line: {:?}",
        hit.aligned
    );
    assert!(
        (hit.base - base).length() < 1e-12,
        "ray base is not the command base"
    );

    // Without a base point the alignment does not exist (nothing to join).
    let none = s.otrack_snap(
        OtrackQuery {
            cursor_world: cursor,
            view_rot,
            eye,
            bounds,
            polar_step_deg: None,
            last_point: None,
            required_crossing_ray: None,
            ortho: false,
            ucs_x: DVec3::X,
            ucs_y: DVec3::Y,
        },
        None,
    );
    assert!(none.is_none(), "no base point → no base→corner alignment");
}

/// #1313: an intersection lock must report both of the vectors it is the
/// crossing of, so the overlay can draw both. Reporting only the one a
/// typed distance runs along leaves the user with a single guide and no
/// sign of what the point actually is.
#[test]
fn intersection_lock_reports_both_crossing_vectors() {
    let mut s = Snapper {
        otrack_enabled: true,
        osnap_radius_px: 10.0,
        ..Default::default()
    };
    // Two acquired corners. With no polar step each offers a horizontal and
    // a vertical ray, so their rays cross at (10, 0) and at (0, 5).
    let first = DVec3::new(0.0, 0.0, 0.0);
    let second = DVec3::new(10.0, 5.0, 0.0);
    for corner in [first, second] {
        s.tracking_points.push(corner);
        s.tracking_dirs.push(Vec::new());
    }

    let view_rot = Mat4::from_scale(Vec3::splat(0.0001));
    let eye = glam::DVec3::ZERO;
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    // Cursor a hair off the crossing of the first corner's horizontal ray
    // and the second corner's vertical one.
    let crossing = DVec3::new(10.0, 0.0, 0.0);
    let hit = s
        .otrack_snap(
            OtrackQuery {
                cursor_world: crossing + DVec3::new(0.02, 0.02, 0.0),
                view_rot,
                eye,
                bounds,
                polar_step_deg: None,
                last_point: None,
                required_crossing_ray: None,
                ortho: false,
                ucs_x: DVec3::X,
                ucs_y: DVec3::Y,
            },
            None,
        )
        .expect("the two rays cross inside the aperture");
    assert!(
        (hit.aligned - crossing).length() < 1e-9,
        "locked off the crossing: {:?}",
        hit.aligned
    );

    let (cross_base, cross_dir) = hit.cross.expect("a crossing reports its second vector");
    let bases = [hit.base, cross_base];
    for corner in [first, second] {
        assert!(
            bases.iter().any(|b| (*b - corner).length() < 1e-9),
            "{corner:?} is not one of the two reported vectors: {bases:?}"
        );
    }

    // Each vector runs from its own corner through the crossing, pointing
    // at it — the guides are drawn along these.
    for (base, dir) in [(hit.base, hit.dir), (cross_base, cross_dir)] {
        let off = crossing - base;
        assert!(
            (off.x * dir.y - off.y * dir.x).abs() < 1e-9,
            "the crossing is off the vector from {base:?} along {dir:?}"
        );
        assert!(
            off.dot(dir) > 0.0,
            "vector from {base:?} points away from the crossing"
        );
    }
}

/// The second vector belongs to a crossing alone: a plain single-ray
/// alignment has nothing to cross, and must not draw a second guide.
#[test]
fn single_ray_alignment_reports_no_crossing_vector() {
    let mut s = Snapper {
        otrack_enabled: true,
        osnap_radius_px: 10.0,
        ..Default::default()
    };
    let corner = DVec3::new(10.0, 5.0, 0.0);
    s.tracking_points.push(corner);
    s.tracking_dirs.push(Vec::new());

    let view_rot = Mat4::from_scale(Vec3::splat(0.0001));
    let eye = glam::DVec3::ZERO;
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    let hit = s
        .otrack_snap(
            OtrackQuery {
                cursor_world: DVec3::new(60.0, 5.02, 0.0),
                view_rot,
                eye,
                bounds,
                polar_step_deg: None,
                last_point: None,
                required_crossing_ray: None,
                ortho: false,
                ucs_x: DVec3::X,
                ucs_y: DVec3::Y,
            },
            None,
        )
        .expect("the corner's horizontal ray catches the cursor");
    assert!(
        hit.cross.is_none(),
        "a single-ray alignment reported a crossing vector: {:?}",
        hit.cross
    );
}

#[test]
fn typed_distance_reference_offers_perpendicular_for_next_point() {
    let mut s = Snapper::default();
    s.enabled.insert(SnapType::Perpendicular);
    // This must not depend on F11: the carried construction belongs to
    // Perpendicular OSNAP itself.
    s.otrack_enabled = false;
    s.osnap_radius_px = 10.0;

    // The first point was placed along a horizontal Extension ray.
    s.remember_distance_reference(DVec3::X);
    let base = DVec3::new(2_000.0, 3_000.0, 0.0);

    let view_rot = Mat4::from_scale(Vec3::splat(0.0001));
    let eye = DVec3::ZERO;
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    // Pull almost vertically from the newly placed point. The preserved
    // horizontal reference must produce a vertical perpendicular guide.
    let cursor = base + DVec3::Y * 5_000.0 + DVec3::X * 0.05;
    let hit = s
        .otrack_snap(
            OtrackQuery {
                cursor_world: cursor,
                view_rot,
                eye,
                bounds,
                polar_step_deg: None,
                last_point: Some(base),
                required_crossing_ray: None,
                ortho: false,
                ucs_x: DVec3::X,
                ucs_y: DVec3::Y,
            },
            None,
        )
        .expect("carried Extension direction should offer perpendicular");

    assert_eq!(hit.kind, TrackingKind::Perpendicular);
    assert!((hit.base - base).length() < 1e-12);
    assert!((hit.aligned.x - base.x).abs() < 1e-12);
    assert!((hit.aligned.y - (base.y + 5_000.0)).abs() < 1e-9);

    // It is deliberately one-step state: the next accepted point clears it.
    s.clear_tracking();
    assert!(s
        .otrack_snap(
            OtrackQuery {
                cursor_world: cursor,
                view_rot,
                eye,
                bounds,
                polar_step_deg: None,
                last_point: Some(base),
                required_crossing_ray: None,
                ortho: false,
                ucs_x: DVec3::X,
                ucs_y: DVec3::Y,
            },
            None,
        )
        .is_none());
}

#[test]
fn tangent_points_are_perpendicular_to_the_radius() {
    let c = Vec3::new(0.0, 0.0, 0.0);
    let p = Vec3::new(10.0, 0.0, 0.0);
    let (t0, t1) = circle_tangent_points(p, c, 5.0).expect("external tangents exist");
    for t in [t0, t1] {
        // On the circle...
        assert!(((t - c).length() - 5.0).abs() < 1e-3, "{t:?} off circle");
        // ...and the radius C→T is perpendicular to the line P→T — the
        // defining property of a tangent (not just the nearest point).
        let ct = t - c;
        let pt = t - p;
        assert!(
            (ct.x * pt.x + ct.y * pt.y).abs() < 1e-3,
            "radius not perpendicular to the line at {t:?}"
        );
    }
    // Known geometry: acos(5/10) = 60°, so the tangents are at (2.5, ±4.330).
    assert!((t0.x - 2.5).abs() < 1e-2 && (t0.y.abs() - 4.330).abs() < 1e-2);
    // A point inside the circle has no external tangent.
    assert!(circle_tangent_points(Vec3::new(1.0, 0.0, 0.0), c, 5.0).is_none());
}

#[test]
fn intersection_requires_matching_z_not_just_plan_crossing() {
    use glam::DVec3;
    // Two segments whose plans cross at the origin, both at z = 0: a real
    // 3D intersection.
    let hit = seg_intersect_3d(
        DVec3::new(-1.0, 0.0, 0.0),
        DVec3::new(1.0, 0.0, 0.0),
        DVec3::new(0.0, -1.0, 0.0),
        DVec3::new(0.0, 1.0, 0.0),
    )
    .expect("coplanar crossing is a real intersection");
    assert!(hit.x.abs() < 1e-9 && hit.y.abs() < 1e-9 && hit.z.abs() < 1e-9);

    // Same plan crossing, but the second segment sits at z = 5: the lines
    // only *appear* to cross in top view — not a real intersection (#335).
    assert!(
        seg_intersect_3d(
            DVec3::new(-1.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, -1.0, 5.0),
            DVec3::new(0.0, 1.0, 5.0),
        )
        .is_none(),
        "different-Z plan crossing must not be a real Intersection"
    );

    // A real 3D crossing above the ground plane: both segments pass through
    // (0,0,5), so it snaps there at the true height.
    let hi = seg_intersect_3d(
        DVec3::new(-1.0, 0.0, 5.0),
        DVec3::new(1.0, 0.0, 5.0),
        DVec3::new(0.0, -1.0, 5.0),
        DVec3::new(0.0, 1.0, 5.0),
    )
    .expect("coplanar crossing at z=5");
    assert!(
        (hi.z - 5.0).abs() < 1e-9,
        "z should be the true height, got {}",
        hi.z
    );
}

#[test]
fn a_line_ending_on_another_meets_it_despite_rounding() {
    use glam::DVec3;
    // From a user's drawing: the stem was drawn to end on the bar, but the
    // division puts that end at -5.5e-16 along the stem, just off it.
    let end = DVec3::new(157.54754873438347, 132.08415947461552, 0.0);
    let stem = (end, DVec3::new(172.74547468328393, 200.61662721025945, 0.0));
    let bar = (
        DVec3::new(214.81979311756214, 119.38332791517972, 0.0),
        DVec3::new(53.475566542064456, 155.16341418371616, 0.0),
    );
    for (a, b) in [(stem, bar), (bar, stem)] {
        let hit =
            seg_intersect_3d(a.0, a.1, b.0, b.1).expect("a T junction is an Intersection");
        assert!(hit.distance(end) < 1e-9, "snapped to {hit:?}, not the stem's end");
    }
    // A ray along the bar (an XLINE over it) meets the stem's end too.
    let hit = ray_segment_intersect_3d(bar.0, bar.1, stem.0, stem.1)
        .expect("the ray meets the stem at its end");
    assert!(hit.distance(end) < 1e-9);
}

#[test]
fn segments_that_stop_short_do_not_meet() {
    use glam::DVec3;
    // A gap of a millionth of the length is real, not rounding.
    let bar = (DVec3::new(-1.0, 0.0, 0.0), DVec3::new(1.0, 0.0, 0.0));
    let stem = (DVec3::new(0.0, 1e-6, 0.0), DVec3::new(0.0, 1.0, 0.0));
    assert!(seg_intersect_3d(stem.0, stem.1, bar.0, bar.1).is_none());
    assert!(seg_intersect_3d(bar.0, bar.1, stem.0, stem.1).is_none());
    // Nor does a ray along the bar (an XLINE over it) meet the stem.
    assert!(ray_segment_intersect_3d(bar.0, bar.1, stem.0, stem.1).is_none());
    assert_eq!(on_segment_param(-1e-12), Some(0.0));
    assert_eq!(on_segment_param(1.0 + 1e-12), Some(1.0));
    assert_eq!(on_segment_param(0.5), Some(0.5));
    assert_eq!(on_segment_param(-1e-6), None);
    assert_eq!(on_segment_param(1.0 + 1e-6), None);
}

#[test]
fn live_intersection_defers_over_budget_to_the_full_solver() {
    let horizontal = WireModel {
        aabb: [-10.0, 0.0, 10.0, 0.0],
        ..plain_line([-10.0, 0.0, 0.0], [10.0, 0.0, 0.0])
    };
    let vertical = WireModel {
        aabb: [0.0, -10.0, 0.0, 10.0],
        ..plain_line([0.0, -10.0, 0.0], [0.0, 10.0, 0.0])
    };
    let snapper = Snapper {
        enabled: [SnapType::Intersection].into_iter().collect(),
        ..Snapper::default()
    };
    let bounds = Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let cursor = Point::new(400.0, 300.0);
    let mut wires = vec![horizontal, vertical];
    let preview = |wires: &[WireModel], view| {
        snapper.snap_intersection_preview(
            SnapView {
                cursor_world: DVec3::ZERO,
                cursor_screen: cursor,
                view_rot: view,
                eye: DVec3::ZERO,
                bounds,
            },
            wires,
            None,
        )
    };
    assert_eq!(preview(&wires, Mat4::IDENTITY).unwrap().world, DVec3::ZERO);
    let distant = WireModel {
        aabb: [50.0, 50.0, 60.0, 50.0],
        ..plain_line([50.0, 50.0, 0.0], [60.0, 50.0, 0.0])
    };
    wires.extend(std::iter::repeat_n(distant, 100));
    for view in [Mat4::IDENTITY, Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2)] {
        assert_eq!(preview(&wires, view).unwrap().world, DVec3::ZERO);
    }
    let local = wires[0].clone();
    wires.extend(std::iter::repeat_n(local, 48));
    assert!(preview(&wires, Mat4::IDENTITY).is_none());
    let full = snapper.snap_with_additional_construction_rays_stable(
        DVec3::ZERO, cursor, &wires, Mat4::IDENTITY, DVec3::ZERO, bounds,
        Vec3::ZERO, (Vec3::X, Vec3::Y, Vec3::Z), None, &[], None,
    );
    let crossing = full.unwrap();
    assert_eq!(crossing.world, DVec3::ZERO);
    let endpoint = SnapResult {
        world: DVec3::X,
        screen: Point::new(cursor.x + 4.0, cursor.y),
        snap_type: SnapType::Endpoint,
        ..crossing
    };
    let between = Point::new(cursor.x + 3.0, cursor.y);
    assert_eq!(
        merge_snap(Some(endpoint), Some(crossing), between).unwrap().snap_type,
        SnapType::Endpoint,
    );
    let stable = merge_stable_preview(
        Some(endpoint), Some(crossing), between, Some(crossing),
    );
    assert_eq!(stable.unwrap().snap_type, SnapType::Intersection);
}

#[test]
fn a_settled_only_marker_survives_the_live_pass_in_the_aperture() {
    let hit = |x: f32, snap_type| SnapResult {
        world: DVec3::new(x as f64, 0.0, 0.0),
        screen: Point::new(x, 0.0),
        snap_type,
        tangent_obj: None,
        extension_base: None,
        extension_base2: None,
        extension_origin: None,
        extension_dir: None,
        viewport: None,
        source: None,
        secondary_source: None,
        model_point: None,
        deferred: None,
    };
    let kind = |snap: Option<SnapResult>| snap.map(|s| s.snap_type);
    let cursor = Point::new(1.0, 0.0);
    // The live pass finds nothing: Apparent, PER and TAN stay.
    for settled in [
        SnapType::ApparentIntersection,
        SnapType::Perpendicular,
        SnapType::Tangent,
    ] {
        let kept = keep_settled_only(None, Some(hit(0.0, settled)), cursor, 25.0, |_| false);
        assert_eq!(kind(kept), Some(settled));
    }
    // Out of the aperture it goes.
    let far = Point::new(40.0, 0.0);
    let apparent = hit(0.0, SnapType::ApparentIntersection);
    assert!(keep_settled_only(None, Some(apparent), far, 25.0, |_| true).is_none());
    // Kinds the live pass evaluates, or that follow the cursor, are its own call.
    for live_kind in [SnapType::Endpoint, SnapType::Intersection, SnapType::Extension] {
        assert!(keep_settled_only(None, Some(hit(0.0, live_kind)), cursor, 25.0, |_| true).is_none());
    }
    // A live point still ranks against it as in a full pick: an Endpoint
    // on the same spot outranks it, a Nearest does not.
    let endpoint = Some(hit(0.0, SnapType::Endpoint));
    let kept = keep_settled_only(endpoint, Some(apparent), cursor, 25.0, |_| false);
    assert_eq!(kind(kept), Some(SnapType::Endpoint));
    let nearest = Some(hit(1.0, SnapType::Nearest));
    let kept = keep_settled_only(nearest, Some(apparent), cursor, 25.0, |_| false);
    assert_eq!(kind(kept), Some(SnapType::ApparentIntersection));
    // The hovered object's offer from beyond the aperture (#1914) stays
    // while the cursor is still on that object, and goes once it is not.
    let offer = Some(hit(60.0, SnapType::Endpoint));
    assert_eq!(kind(keep_settled_only(None, offer, cursor, 25.0, |_| true)), Some(SnapType::Endpoint));
    assert!(keep_settled_only(None, offer, cursor, 25.0, |_| false).is_none());
    // A point the live pass finds in the aperture beats it, as at rest.
    let midpoint = Some(hit(5.0, SnapType::Midpoint));
    let kept = keep_settled_only(midpoint, offer, cursor, 25.0, |_| true);
    assert_eq!(kind(kept), Some(SnapType::Midpoint));
}

#[test]
fn plan_intersections_keep_precise_local_crossings_and_revalidate_height() {
    let p = DVec3::new(6_451_424.125, 6_548_576.062_5, 0.0);
    let mut frame = WirePlane {
        origin: p,
        axis_x: DVec3::X,
        axis_y: DVec3::Y,
        normal: DVec3::Z,
    };
    let circle = xy_circle(p.x + 1.0, p.y, 1.0);
    let mut contour = WireModel::default();
    let vertices: Vec<_> = (-100..=100)
        .map(|k| [p.x + k as f64 + 0.5, p.y, 0.0])
        .collect();
    contour.tangent_geoms = vertices.windows(2).map(|w| line_geom(w[0], w[1])).collect();
    contour.key_vertices = vertices;
    let (mut a, mut b) = (None, None);
    prepare_plan_curves(&mut a, &circle, &frame, 0.02);
    prepare_plan_curves(&mut b, &contour, &frame, 0.02);
    let ca = a.as_ref().unwrap().curves.as_ref().unwrap();
    let cb = b.as_ref().unwrap().curves.as_ref().unwrap();
    assert_eq!(cb.len(), 1);
    let hits = intersect_curves_in_frame(&frame, ca, cb);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].distance(p) < 1e-9);
    assert_eq!(exact_curve_intersections(&circle, &contour).unwrap().len(), 2);
    // A second pass may have a different wire in the same slot.
    let original = cb.as_ptr();
    prepare_plan_curves(&mut b, &contour, &frame, 0.02);
    assert_eq!(b.as_ref().unwrap().curves.as_ref().unwrap().as_ptr(), original);
    prepare_plan_curves(&mut b, &circle, &frame, 0.02);
    assert!(matches!(
        b.as_ref().unwrap().curves.as_deref(),
        Some([Curve::Circle(_)])
    ));
    prepare_plan_curves(&mut b, &contour, &frame, 1.5);
    assert!(b.as_ref().unwrap().curves.as_ref().unwrap().len() > 1);
    frame.origin.z = 10.0;
    prepare_plan_curves(&mut b, &contour, &frame, 1.5);
    assert!(b.unwrap().curves.is_none());
}

#[test]
fn indexed_intersection_uses_true_curves_even_when_chords_miss_the_aperture() {
    use crate::scene::pick::interaction_index::InteractionIndex;
    use std::sync::Arc;
    let circle = |name: &str, x: f64, radius: f64| {
        let points = (0..=48)
            .map(|i| {
                let angle =
                    i as f64 * std::f64::consts::TAU / 48.0 + if x == 0.0 { 0.03 } else { 0.0 };
                [
                    (x + radius * angle.cos()) as f32,
                    (radius * angle.sin()) as f32,
                    0.0,
                ]
            })
            .collect();
        let mut wire = WireModel::solid(name.to_owned(), points, [1.0; 4], false);
        wire.aabb = [
            (x - radius) as f32,
            -radius as f32,
            (x + radius) as f32,
            radius as f32,
        ];
        wire.tangent_geoms = vec![TangentGeom::PlanarCircle {
            center: [x, 0.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius,
        }];
        wire
    };
    let wires = Arc::new(vec![circle("1", 0.0, 4.0), circle("2", 3.0, 5.0)]);
    let index = InteractionIndex::build(&wires);
    let candidates = index.query_xy(Arc::clone(&wires), [-0.0001, 3.9999, 0.0001, 4.0001]);
    assert_eq!(candidates.len(), 2);
    assert!(candidates
        .segments()
        .unwrap()
        .iter()
        .all(|segment| segment.wire == 1));
    let point = DVec3::new(0.0, 4.0, 0.0);
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Intersection].into_iter().collect(),
        ..Default::default()
    };
    let result = snapper
        .snap(
            SnapView {
                cursor_world: point,
                cursor_screen: Point::new(500.0, 500.0),
                view_rot: Mat4::from_scale(Vec3::splat(100.0)),
                eye: point,
                bounds: Rectangle {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 1000.0,
            },
            },
            &candidates,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("the true intersection remains available at high zoom");
    assert!((result.world - point).length() < 1e-9);
}

#[test]
fn additional_construction_ray_finds_intersection_in_primary_snap_pass() {
    let wire = WireModel::solid(
        "crossing".to_owned(),
        vec![[0.0, -5.0, 0.0], [0.0, 5.0, 0.0]],
        [1.0; 4],
        false,
    );
    let wires = [wire];
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Intersection].into_iter().collect(),
        osnap_radius_px: 10.0,
        ..Default::default()
    };
    let view = Mat4::from_scale(Vec3::splat(0.1));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    };
    let cursor = DVec3::new(0.0, 0.01, 0.0);
    let result = snapper
        .snap_with_additional_construction_rays(
            SnapView {
                cursor_world: cursor,
                cursor_screen: world_to_screen(cursor, view, DVec3::ZERO, bounds),
                view_rot: view,
                eye: DVec3::ZERO,
                bounds,
            },
            &wires[..],
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
            &[(DVec3::new(-1.0, 0.0, 0.0), DVec3::new(1.0, 0.0, 0.0))],
        )
        .expect("the additional tracking ray crosses the wire under the cursor");

    assert_eq!(result.snap_type, SnapType::Intersection);
    assert!((result.world - DVec3::ZERO).length() < 1e-9);
}

#[test]
fn line_circle_intersection_retains_low_coordinate_bits() {
    let origin = 1_000_000_000.0;
    let a = [origin - 10.0, origin, 0.0];
    let b = [origin + 10.0, origin, 0.0];
    let points = [a, b].map(|point| point.map(|value| value as f32));
    let low: Vec<_> = [a, b]
        .into_iter()
        .zip(points)
        .map(|(point, high)| {
            std::array::from_fn(|axis| (point[axis] - high[axis] as f64) as f32)
        })
        .collect();
    let line = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: points.to_vec().into(),
            points_low: low.into(),
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Line {
                p1: points[0],
                p2: points[1],
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let circle = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [origin, origin, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 3.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let points = exact_curve_intersections(&line, &circle).unwrap();
    assert_eq!(points.len(), 2);
    assert!(points
        .iter()
        .all(|point| (point.x - origin).abs() == 3.0 && point.y == origin));
}

#[test]
fn unindexed_snap_endpoint_and_midpoint_accuracy() {
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Endpoint, SnapType::Midpoint]
            .into_iter()
            .collect(),
        ..Default::default()
    };

    let mut line = WireModel {
        aabb: [0.0, 0.0, 100.0, 100.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]].into(),
            key_vertices: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]],
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Line {
                p1: [0.0, 0.0, 0.0],
                p2: [100.0, 100.0, 0.0],
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    line.compact_resident_geometry();
    assert!(line.implicit_line_tangent().is_some());
    let wires = vec![line];

    let view_rot = Mat4::IDENTITY;
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    // Test Endpoint snap near (0, 0) with eye at (0, 0, 500)
    let eye_origin = DVec3::new(0.0, 0.0, 500.0);
    let cursor_world = DVec3::new(0.01, 0.01, 0.0);
    let cursor_screen = world_to_screen(cursor_world, view_rot, eye_origin, bounds);
    let res = snapper
        .snap(
            SnapView { cursor_world, cursor_screen, view_rot, eye: eye_origin, bounds },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("should snap to endpoint");
    assert_eq!(res.snap_type, SnapType::Endpoint);
    assert_eq!(res.world, DVec3::new(0.0, 0.0, 0.0));

    // Test Midpoint snap near (50, 50) with eye at (50, 50, 500)
    let eye_mid = DVec3::new(50.0, 50.0, 500.0);
    let cursor_world = DVec3::new(50.01, 50.01, 0.0);
    let cursor_screen = world_to_screen(cursor_world, view_rot, eye_mid, bounds);
    let res = snapper
        .snap(
            SnapView { cursor_world, cursor_screen, view_rot, eye: eye_mid, bounds },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("should snap to midpoint");
    assert_eq!(res.snap_type, SnapType::Midpoint);
    assert_eq!(res.world, DVec3::new(50.0, 50.0, 0.0));
}

#[test]
fn discrete_preview_keeps_endpoint_and_node_snaps_live() {
    let snapper = Snapper {
        enabled: [SnapType::Endpoint, SnapType::Node, SnapType::Nearest]
            .into_iter()
            .collect(),
        ..Default::default()
    };
    let line = WireModel {
        aabb: [0.0, 0.0, 100.0, 100.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]].into(),
            key_vertices: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]],
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let node = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                snap_pts: vec![(DVec3::new(50.0, 50.0, 0.0), SnapHint::Node)],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![line, node];
    let view = Mat4::IDENTITY;
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    let endpoint_cursor = DVec3::new(0.01, 0.01, 0.0);
    let endpoint_screen =
        world_to_screen(endpoint_cursor, view, DVec3::new(0.0, 0.0, 500.0), bounds);
    let endpoint = snapper
        .snap_discrete_preview(
            endpoint_screen,
            wires.as_slice(),
            view,
            DVec3::new(0.0, 0.0, 500.0),
            bounds,
        )
        .expect("endpoint should remain available during fast pointer movement");
    assert_eq!(endpoint.snap_type, SnapType::Endpoint);
    assert_eq!(endpoint.world, DVec3::ZERO);

    let node_cursor = DVec3::new(50.01, 50.01, 0.0);
    let eye = DVec3::new(50.0, 50.0, 500.0);
    let node_screen = world_to_screen(node_cursor, view, eye, bounds);
    let node = snapper
        .snap_discrete_preview(node_screen, wires.as_slice(), view, eye, bounds)
        .expect("node should remain available during fast pointer movement");
    assert_eq!(node.snap_type, SnapType::Node);
    assert_eq!(node.world, DVec3::new(50.0, 50.0, 0.0));
}

#[test]
fn unindexed_snap_empty_space_early_out() {
    let mut snapper = Snapper {
        snap_enabled: true,
        ..Default::default()
    };
    snapper.enable_all();

    let line = WireModel {
        aabb: [0.0, 0.0, 10.0, 10.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 0.0, 0.0], [10.0, 10.0, 0.0]].into(),
            key_vertices: vec![[0.0, 0.0, 0.0], [10.0, 10.0, 0.0]],
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![line];

    let view_rot = Mat4::IDENTITY;
    let eye = DVec3::new(500.0, 500.0, 500.0);
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    // Cursor in far whitespace (5000, 5000)
    let cursor_world = DVec3::new(5000.0, 5000.0, 0.0);
    let cursor_screen = Point::new(500.0, 500.0);
    let res = snapper.snap(
        SnapView { cursor_world, cursor_screen, view_rot, eye, bounds },
        wires.as_slice(),
        Vec3::ZERO,
        (Vec3::X, Vec3::Y, Vec3::Z),
        None,
    );
    assert!(res.is_none(), "whitespace cursor must return None");
}

#[test]
fn unindexed_snap_intersection_pair() {
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Intersection].into_iter().collect(),
        ..Default::default()
    };

    let line1 = WireModel {
        aabb: [0.0, 0.0, 100.0, 100.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]].into(),
            key_vertices: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]],
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let line2 = WireModel {
        aabb: [0.0, 0.0, 100.0, 100.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 100.0, 0.0], [100.0, 0.0, 0.0]].into(),
            key_vertices: vec![[0.0, 100.0, 0.0], [100.0, 0.0, 0.0]],
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![line1, line2];

    let view_rot = Mat4::IDENTITY;
    let eye = DVec3::new(50.0, 50.0, 500.0);
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    // Cursor near intersection (50, 50)
    let cursor_world = DVec3::new(50.01, 50.01, 0.0);
    let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
    let res = snapper
        .snap(
            SnapView { cursor_world, cursor_screen, view_rot, eye, bounds },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("should snap to intersection");
    assert_eq!(res.snap_type, SnapType::Intersection);
    assert!((res.world - DVec3::new(50.0, 50.0, 0.0)).length() < 1e-6);
}

#[test]
fn long_unindexed_survey_contours_keep_local_intersections() {
    let centre = DVec3::new(6_517_637.156_6, 6_568_363.349_7, 0.);
    let make_wire = |offsets: &[[f64; 2]]| {
        let world = offsets.iter().map(|&[x, y]| centre + DVec3::new(x, y, 0.));
        WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: world
                    .clone()
                    .map(|p| p.as_vec3().to_array())
                    .collect::<Vec<_>>()
                    .into(),
                points_low: world
                    .map(|p| (p - p.as_vec3().as_dvec3()).as_vec3().to_array())
                    .collect::<Vec<_>>()
                    .into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    };
    let mut contour: Vec<_> = (0..4096).map(|i| [i as f64 - 2048., 10.]).collect();
    contour.extend([[0., 0.30], [0., -0.15]]);
    let horizontal = make_wire(&[[-0.17, 0.], [0.39, 0.]]);
    let vertical = make_wire(&contour);
    let snapper = Snapper {
        enabled: [SnapType::Intersection].into_iter().collect(),
        ..Snapper::default()
    };
    let bounds = Rectangle::with_size(iced::Size::new(600., 600.));
    let cursor = centre + DVec3::new(0.010, 0.0075, 0.);
    let eye = centre + DVec3::Z;
    let screen = world_to_screen(cursor, Mat4::IDENTITY, eye, bounds);
    let snap = |wires: &[WireModel]| {
        snapper.snap(
            SnapView {
                cursor_world: cursor,
                cursor_screen: screen,
                view_rot: Mat4::IDENTITY,
                eye,
                bounds,
            },
            wires,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
    };
    let hit = snap(&[vertical, horizontal.clone()]).expect("crossing on long contour");
    assert_eq!(hit.snap_type, SnapType::Intersection);
    assert!(hit.world.distance(centre) < 1e-7);
    // A genuinely crowded aperture still has a bounded fallback.
    let dense = vec![horizontal; 3100];
    assert!(snap(&dense).is_none());
}

#[test]
fn unindexed_snap_dense_cluster_fallback() {
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Endpoint].into_iter().collect(),
        ..Default::default()
    };

    // Generate 25 lines passing through (0, 0) to force > 16 wires in aperture
    let mut wires = Vec::new();
    for i in 0..25 {
        let angle = (i as f64) * 0.1;
        let p1 = [0.0f32, 0.0, 0.0];
        let p2 = [
            (angle.cos() * 50.0) as f32,
            (angle.sin() * 50.0) as f32,
            0.0,
        ];
        let p1_f64 = [0.0f64, 0.0, 0.0];
        let p2_f64 = [angle.cos() * 50.0, angle.sin() * 50.0, 0.0];
        wires.push(WireModel {
            aabb: [
                p1[0].min(p2[0]),
                p1[1].min(p2[1]),
                p1[0].max(p2[0]),
                p1[1].max(p2[1]),
            ],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![p1, p2].into(),
                key_vertices: vec![p1_f64, p2_f64],
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        });
    }

    let view_rot = Mat4::IDENTITY;
    let eye = DVec3::new(0.0, 0.0, 500.0);
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    let cursor_world = DVec3::new(0.01, 0.01, 0.0);
    let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
    let res = snapper
        .snap(
            SnapView { cursor_world, cursor_screen, view_rot, eye, bounds },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("should snap to endpoint even with > 16 wires in aperture");
    assert_eq!(res.snap_type, SnapType::Endpoint);
    assert_eq!(res.world, DVec3::ZERO);
}

#[test]
fn grid_snap_locks_beyond_aperture_with_independent_xy() {
    let s = Snapper {
        grid_snap_on: true,
        snap_enabled: false, // grid only
        snap_spacing_x: 1.0,
        snap_spacing_y: 0.5,
        osnap_radius_px: 15.0,
        ..Default::default()
    };

    let view_rot = Mat4::IDENTITY;
    let eye = DVec3::new(0.0, 0.0, 500.0);
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let wires: Vec<WireModel> = Vec::new();

    // 500 px per world unit: the cursor sits ~160 px from the nearest
    // grid corner — far outside the 15 px aperture — yet SNAP must still
    // lock like AutoCAD instead of magnetizing only when near a point.
    let cursor_world = DVec3::new(0.32, 0.47, 500.0);
    let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
    let res = s
        .snap(
            SnapView { cursor_world, cursor_screen, view_rot, eye, bounds },
            &wires,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("grid snap must lock even outside the aperture");
    assert_eq!(res.snap_type, SnapType::Grid);
    assert!(
        (res.world.x - 0.0).abs() < 1e-9,
        "x rounds to 0: {:?}",
        res.world
    );
    assert!(
        (res.world.y - 0.5).abs() < 1e-9,
        "y rounds to 0.5: {:?}",
        res.world
    );
}

#[test]
fn running_modes_fix_line_start_but_per_override_still_defers() {
    let mut wire = WireModel::solid_f64(
        "line".into(),
        vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        WireModel::WHITE,
        false,
    );
    wire.aabb = [0.0, 0.0, 10.0, 0.0];
    wire.key_vertices = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]];
    wire.tangent_geoms = vec![line_geom([0.0, 0.0, 0.0], [10.0, 0.0, 0.0])];
    wire.compact_resident_geometry();
    let wires = [wire];
    let mut snapper = Snapper::default();
    snapper.enabled.extend([SnapType::Perpendicular, SnapType::Nearest]);
    snapper.deferred_perpendicular = true;
    snapper.deferred_tangent = true;
    let cursor = DVec3::new(3.0, 0.0, 0.0);
    let eye = DVec3::new(3.0, 0.0, 500.0);
    let bounds = Rectangle { x: 0.0, y: 0.0, width: 1000.0, height: 1000.0 };
    let at = world_to_screen(cursor, Mat4::IDENTITY, eye, bounds);
    let pick = |snapper: &Snapper| {
        snapper.snap(
            SnapView {
                cursor_world: cursor,
                cursor_screen: at,
                view_rot: Mat4::IDENTITY,
                eye,
                bounds,
            },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
    };

    let running = std::mem::replace(&mut snapper.enabled, [SnapType::Perpendicular, SnapType::Tangent].into_iter().collect());
    assert!(!snapper.offers_deferred());
    assert!(pick(&snapper).is_none(), "PER and TAN wait for the second point (#6408)");
    snapper.enabled = running;
    let pick = |snapper: &Snapper| pick(snapper).expect("the cursor is on the line");

    let fixed = pick(&snapper);
    assert_eq!(fixed.snap_type, SnapType::Nearest);
    assert_eq!(fixed.world, cursor);
    assert!(fixed.deferred.is_none());

    snapper.set_override(SnapType::Perpendicular);
    let deferred = pick(&snapper);
    assert_eq!(deferred.snap_type, SnapType::Perpendicular);
    let start = deferred.deferred.expect("explicit PER remains deferred");
    let end = DVec3::new(8.0, 4.0, 0.0);
    let (foot, _) = deferred::resolve_deferred_line(
        DeferredLineEnd::Deferred(start), DeferredLineEnd::Point(end),
    ).unwrap();
    assert_eq!(foot, DVec3::new(8.0, 0.0, 0.0));
    snapper.clear_override();
    assert!(pick(&snapper).deferred.is_none());
}

#[test]
fn compact_resident_line_keeps_precise_deferred_perpendicular_geometry() {
    let start = [1_000_000.01, 2_000_000.02, 0.0];
    let end = [1_000_010.03, 2_000_010.04, 0.0];
    let mut wire = WireModel::solid_f64("line".into(), vec![start, end], WireModel::WHITE, false);
    wire.key_vertices = vec![start, end];
    wire.tangent_geoms = vec![line_geom(start, end)];

    let eye = DVec3::new(start[0], start[1], 500.0);
    let bounds = Rectangle { x: 0.0, y: 0.0, width: 1000.0, height: 1000.0 };
    let cursor = DVec3::from(start).lerp(DVec3::from(end), 0.4);
    let view = SnapView {
        cursor_world: cursor,
        cursor_screen: world_to_screen(cursor, Mat4::IDENTITY, eye, bounds),
        view_rot: Mat4::IDENTITY,
        eye,
        bounds,
    };
    let solve = |wire: &WireModel, tangent: &TangentGeom| {
        let (curve, at) = deferred_curve_at(tangent, wire, &view, &mut 0, &mut None).unwrap();
        let DeferredCurve::Line { p1, p2 } = curve else {
            panic!("expected a straight deferred candidate");
        };
        (p1, p2, at)
    };
    let before = solve(&wire, &wire.tangent_geoms[0]);

    wire.compact_resident_geometry();
    assert_eq!(wire.tangent_geoms.capacity(), 0);
    let implicit = wire.implicit_line_tangent().expect("compact straight tangent");
    assert_eq!(solve(&wire, &implicit), before);
    assert!((before.0 - DVec3::from(start)).length() < 1e-8);
    assert!((before.1 - DVec3::from(end)).length() < 1e-8);

    wire.clear_tangent_geometry();
    assert!(wire.implicit_line_tangent().is_none());
}

/// Hovering a shape's edge marks its centre (#311): a circle's with
/// Center on, a closed polyline's with Geometric Center on, and neither
/// when its snap mode is off.
#[test]
fn hovering_a_shape_marks_its_centre_for_the_snap_modes_on() {
    let square = |hint| WireModel {
        aabb: [-50.0, -50.0, 50.0, 50.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![
                [-50.0, -50.0, 0.0],
                [50.0, -50.0, 0.0],
                [50.0, 50.0, 0.0],
                [-50.0, 50.0, 0.0],
                [-50.0, -50.0, 0.0],
            ]
            .into_iter()
            .collect(),
            extras: ocs_model::display::wire_model::WireExtras {
                snap_pts: vec![(DVec3::new(0.0, 0.0, 0.0), hint)],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let on_edge = DVec3::new(50.0, 10.0, 0.0);
    let cursor = world_to_screen(on_edge, view_rot, DVec3::ZERO, bounds);
    let cue = |modes: &[SnapType], hint| {
        let mut snapper = Snapper {
            snap_enabled: true,
            enabled: modes.iter().copied().collect(),
            ..Default::default()
        };
        let wires = vec![square(hint)];
        snapper.update_centre_cue(on_edge, cursor, wires.as_slice(), view_rot, DVec3::ZERO, bounds);
        snapper.centre_cue.map(|(c, _)| c)
    };
    assert_eq!(cue(&[SnapType::Center], SnapHint::Center), Some(DVec3::ZERO));
    assert_eq!(
        cue(&[SnapType::GeometricCenter], SnapHint::GeometricCenter),
        Some(DVec3::ZERO),
        "a closed shape's geometric centre"
    );
    assert_eq!(cue(&[SnapType::Center], SnapHint::GeometricCenter), None, "GCEN off");
    assert_eq!(cue(&[SnapType::GeometricCenter], SnapHint::Center), None, "CEN off");
}

#[test]
fn tangent_point_beats_rim_center() {
    // TAN and CEN on, the cursor on the circle at the tangent point seen
    // from the base: Tangent wins, not the rim-hover Center (#1768).
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Tangent, SnapType::Center].into_iter().collect(),
        from_point: Some(DVec3::new(100.0, 0.0, 0.0)),
        ..Default::default()
    };
    let points = (0..=64)
        .map(|i| {
            let a = i as f32 / 64.0 * std::f32::consts::TAU;
            [50.0 * a.cos(), 50.0 * a.sin(), 0.0]
        })
        .collect();
    let circle = WireModel {
        aabb: [-50.0, -50.0, 50.0, 50.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points,
            extras: ocs_model::display::wire_model::WireExtras {
                snap_pts: vec![(DVec3::ZERO, SnapHint::Center)],
                tangent_geoms: vec![TangentGeom::Circle {
                center: [0.0, 0.0, 0.0],
                radius: 50.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![circle];
    let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let tangent = DVec3::new(25.0, 50.0 * 0.75f64.sqrt(), 0.0);
    let cursor = world_to_screen(tangent, view_rot, DVec3::ZERO, bounds);
    let snap = snapper
        .snap(
            SnapView {
                cursor_world: tangent,
                cursor_screen: cursor,
                view_rot,
                eye: DVec3::ZERO,
                bounds,
            },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("a snap on the rim");
    assert_eq!(snap.snap_type, SnapType::Tangent);
    assert!((snap.world - tangent).length() < 1e-3);
}

#[test]
fn curved_tangent_snap_stays_on_cursor_side_of_ellipse() {
    // When `tangent_lines` is true (ARC / CIRCLE_2P / CIRCLE_3P), Tangent
    // snap must land on the curve under the cursor rather than jumping to
    // the straight-line tangent from `from_point` on the opposite side.
    let mut snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Tangent].into_iter().collect(),
        from_point: Some(DVec3::new(100.0, 0.0, 0.0)),
        tangent_lines: true,
        ..Default::default()
    };

    let points = (0..=64)
        .map(|i| {
            let a = i as f32 / 64.0 * std::f32::consts::TAU;
            [50.0 * a.cos(), 25.0 * a.sin(), 0.0]
        })
        .collect();
    let ellipse = WireModel {
        aabb: [-50.0, -25.0, 50.0, 25.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points,
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarEllipse {
                center: [0.0, 0.0, 0.0],
                major_axis: [50.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                minor_axis_ratio: 0.5,
                start_param: 0.0,
                end_param: std::f64::consts::TAU,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![ellipse];
    let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    // Hover on the LEFT (far) side of the ellipse, opposite from `from_point`.
    let left_rim = DVec3::new(-50.0, 0.0, 0.0);
    let cursor = world_to_screen(left_rim, view_rot, DVec3::ZERO, bounds);
    let hit = snapper
        .snap(
            SnapView {
                cursor_world: left_rim,
                cursor_screen: cursor,
                view_rot,
                eye: DVec3::ZERO,
                bounds,
            },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("curved tangent snap on left rim");
    assert_eq!(hit.snap_type, SnapType::Tangent);
    assert!(
        (hit.world - left_rim).length() < 1e-3,
        "expected snap at left rim (-50, 0), got {:?}",
        hit.world
    );
    assert!(
        pulling_snap(Some(hit), cursor, snapper.osnap_radius_px).is_some(),
        "curved tangent snap must pull under cursor so hover preview and click match"
    );

    // With `tangent_lines = false` (LINE), it still computes the straight-line
    // tangent from `from_point` (at x = +25 on the right half).
    snapper.tangent_lines = false;
    let line_hit = snapper
        .snap(
            SnapView {
                cursor_world: left_rim,
                cursor_screen: cursor,
                view_rot,
                eye: DVec3::ZERO,
                bounds,
            },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("line tangent snap");
    assert_eq!(line_hit.snap_type, SnapType::Tangent);
    assert!(
        line_hit.world.x > 20.0,
        "straight-line tangent from (100,0) should land on right half, got {:?}",
        line_hit.world
    );
}

#[test]
fn line_tangent_from_inside_arc_or_circle_does_not_snap() {
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Tangent].into_iter().collect(),
        // Start point inside the arc's circle (at center) -> no straight-line tangent exists.
        from_point: Some(DVec3::new(0.0, 0.0, 0.0)),
        tangent_lines: false,
        ..Default::default()
    };

    let points = (0..=32)
        .map(|i| {
            let a = i as f32 / 32.0 * std::f32::consts::PI;
            [50.0 * a.cos(), 50.0 * a.sin(), 0.0]
        })
        .collect();
    let arc_wire = WireModel {
        aabb: [-50.0, 0.0, 50.0, 50.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points,
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Arc {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 50.0,
                start_angle: 0.0,
                end_angle: std::f64::consts::PI,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![arc_wire];
    let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let top = DVec3::new(0.0, 50.0, 0.0);
    let cursor = world_to_screen(top, view_rot, DVec3::ZERO, bounds);
    let hit = snapper.snap(
        SnapView {
            cursor_world: top,
            cursor_screen: cursor,
            view_rot,
            eye: DVec3::ZERO,
            bounds,
        },
        wires.as_slice(),
        Vec3::ZERO,
        (Vec3::X, Vec3::Y, Vec3::Z),
        None,
    );
    assert!(
        hit.is_none(),
        "LINE tangent from inside an arc must not snap like Nearest, got {hit:?}"
    );
}

#[test]
fn a_skipped_snap_gives_way_to_the_next_one() {
    // TAN and CEN on, the cursor at the tangent point of a circle seen
    // from (100, 0): Tangent, then the rim-hover Center, then nothing.
    let mut snapper = Snapper {
        enabled: [SnapType::Tangent, SnapType::Center].into_iter().collect(),
        from_point: Some(DVec3::new(100.0, 0.0, 0.0)),
        ..Snapper::default()
    };
    let points = (0..=64)
        .map(|i| {
            let a = i as f32 / 64.0 * std::f32::consts::TAU;
            [50.0 * a.cos(), 50.0 * a.sin(), 0.0]
        })
        .collect();
    let wires = vec![WireModel {
        aabb: [-50.0, -50.0, 50.0, 50.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points,
            extras: ocs_model::display::wire_model::WireExtras {
                snap_pts: vec![(DVec3::ZERO, SnapHint::Center)],
                tangent_geoms: vec![TangentGeom::Circle {
                center: [0.0, 0.0, 0.0],
                radius: 50.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    }];
    let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let tangent = DVec3::new(25.0, 50.0 * 0.75f64.sqrt(), 0.0);
    let cursor = world_to_screen(tangent, view_rot, DVec3::ZERO, bounds);
    let snap = |snapper: &Snapper| {
        snapper.snap(
            SnapView {
                cursor_world: tangent,
                cursor_screen: cursor,
                view_rot,
                eye: DVec3::ZERO,
                bounds,
            },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
    };

    let first = snap(&snapper).expect("Tangent");
    assert_eq!(first.snap_type, SnapType::Tangent);
    snapper.skip_in_cycle(&first, cursor);
    let second = snap(&snapper).expect("the rim-hover Center");
    assert_eq!(second.snap_type, SnapType::Center);
    assert!(second.world.length() < 1e-9);
    // The Center is not offered again as a point of the hovered circle.
    snapper.skip_in_cycle(&second, cursor);
    assert!(snap(&snapper).is_none());
    assert_eq!(snapper.cycle_len(), 2);

    snapper.end_cycle();
    assert_eq!(snap(&snapper).unwrap().snap_type, SnapType::Tangent);
}

#[test]
fn a_skipped_tangent_gives_way_to_the_other_object() {
    // A tangent object pick (TTR) over two circles that cross at the
    // cursor: Tab moves from the first circle to the second.
    let circle = |center: DVec3, radius: f64| {
        let points = (0..=256)
            .map(|i| {
                let a = i as f64 / 256.0 * std::f64::consts::TAU;
                let p = center + radius * DVec3::new(a.cos(), a.sin(), 0.0);
                [p.x as f32, p.y as f32, 0.0]
            })
            .collect();
        WireModel {
            aabb: [
                (center.x - radius) as f32,
                (center.y - radius) as f32,
                (center.x + radius) as f32,
                (center.y + radius) as f32,
            ],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points,
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Circle {
                    center: [center.x as f32, center.y as f32, 0.0],
                    radius: radius as f32,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        }
    };
    let crossing = DVec3::new(50.0 * 0.6f64.cos(), 50.0 * 0.6f64.sin(), 0.0);
    let second = crossing + 40.0 * DVec3::new((-0.3f64).cos(), (-0.3f64).sin(), 0.0);
    let wires = vec![circle(DVec3::ZERO, 50.0), circle(second, 40.0)];
    let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let cursor = world_to_screen(crossing, view_rot, DVec3::ZERO, bounds);
    let mut snapper = Snapper::default();
    let snap = |snapper: &Snapper| {
        snapper
            .snap_tangent_only(
                crossing.as_vec3(),
                cursor,
                wires.as_slice(),
                view_rot,
                DVec3::ZERO,
                bounds,
            )
            .expect("a tangent object")
    };

    let first = snap(&snapper);
    assert_eq!(first.snap_type, SnapType::Tangent);
    snapper.skip_in_cycle(&first, cursor);
    let next = snap(&snapper);
    assert_eq!(next.snap_type, SnapType::Tangent);
    let centre = |hit: &SnapResult| match hit.tangent_obj {
        Some(TangentObject::Circle { center, .. }) => center,
        other => panic!("a circle, not {other:?}"),
    };
    assert!((centre(&first) - centre(&next)).length() > 1.0);
}

#[test]
fn the_cycle_ends_when_the_pointer_leaves_the_aperture() {
    let mut snapper = Snapper {
        osnap_radius_px: 10.0,
        ..Snapper::default()
    };
    let hit = SnapResult {
        world: DVec3::new(3.0, 7.0, 0.0),
        screen: Point::new(300.0, 200.0),
        snap_type: SnapType::Endpoint,
        tangent_obj: None,
        deferred: None,
        extension_base: None,
        extension_base2: None,
        extension_origin: None,
        extension_dir: None,
        viewport: None,
        source: None,
        secondary_source: None,
        model_point: None,
    };
    snapper.skip_in_cycle(&hit, Point::new(300.0, 200.0));
    snapper.keep_cycle_near(Point::new(306.0, 208.0));
    assert_eq!(snapper.cycle_len(), 1, "10 px away: in the aperture");
    snapper.keep_cycle_near(Point::new(306.0, 208.1));
    assert_eq!(snapper.cycle_len(), 0);
}

#[test]
fn perpendicular_foot_ranks_by_distance_like_endpoint() {
    // PER, END and CEN on, base at (100, 0): the foot on the circle at
    // (50, 0) is under the cursor, so it beats the rim-hover Center; a
    // line's endpoint nearer the cursor still beats the foot. (#1914)
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [
            SnapType::Perpendicular,
            SnapType::Endpoint,
            SnapType::Center,
        ]
        .into_iter()
        .collect(),
        from_point: Some(DVec3::new(100.0, 0.0, 0.0)),
        ..Default::default()
    };
    let points = (0..=64)
        .map(|i| {
            let a = i as f32 / 64.0 * std::f32::consts::TAU;
            [50.0 * a.cos(), 50.0 * a.sin(), 0.0]
        })
        .collect();
    let circle = WireModel {
        aabb: [-50.0, -50.0, 50.0, 50.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points,
            extras: ocs_model::display::wire_model::WireExtras {
                // The quadrant hint marks it closed: its seam is no endpoint.
                snap_pts: vec![
                    (DVec3::ZERO, SnapHint::Center),
                    (DVec3::new(0.0, 50.0, 0.0), SnapHint::Quadrant),
                ],
                tangent_geoms: vec![TangentGeom::Circle {
                    center: [0.0, 0.0, 0.0],
                    radius: 50.0,
                }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    // Ends 3 px left of the foot (1 px = 1 unit at this zoom).
    let line = WireModel {
        aabb: [47.0, -30.0, 47.0, 0.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[47.0, -30.0, 0.0], [47.0, 0.0, 0.0]].into(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![circle, line];
    let view_rot = Mat4::from_scale(Vec3::new(0.002, 0.002, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let pick = |at: DVec3| {
        let cursor = world_to_screen(at, view_rot, DVec3::ZERO, bounds);
        snapper
            .snap(
                SnapView {
                    cursor_world: at,
                    cursor_screen: cursor,
                    view_rot,
                    eye: DVec3::ZERO,
                    bounds,
                },
                wires.as_slice(),
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("a snap near the rim")
    };
    let foot = pick(DVec3::new(50.0, 0.5, 0.0));
    assert_eq!(foot.snap_type, SnapType::Perpendicular);
    assert!((foot.world - DVec3::new(50.0, 0.0, 0.0)).length() < 1e-3);
    let end = pick(DVec3::new(47.5, 0.5, 0.0));
    assert_eq!(end.snap_type, SnapType::Endpoint);
}

#[test]
fn hovered_polyline_offers_the_ends_of_the_segment_under_the_cursor() {
    // A Z: the outer end sits nearer the cursor than the inner vertex,
    // but the cursor is on the middle segment, whose end it gets. (#3834)
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Endpoint, SnapType::Midpoint]
            .into_iter()
            .collect(),
        ..Default::default()
    };
    let verts = [
        [233.0, 509.0, 0.0],
        [148.0, 472.0, 0.0],
        [1054.0, 241.0, 0.0],
        [1001.0, 170.0, 0.0],
    ];
    let z = WireModel {
        aabb: [148.0, 170.0, 1054.0, 509.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: verts.iter().map(|p| p.map(|c| c as f32)).collect(),
            key_vertices: verts.to_vec(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![z];
    let view_rot = Mat4::from_scale(Vec3::new(0.001, 0.001, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let at = DVec3::new(148.0 + 0.2 * 906.0, 472.0 - 0.2 * 231.0, 0.0);
    let cursor = world_to_screen(at, view_rot, DVec3::ZERO, bounds);
    let hit = snapper
        .snap(
            SnapView {
                cursor_world: at,
                cursor_screen: cursor,
                view_rot,
                eye: DVec3::ZERO,
                bounds,
            },
            wires.as_slice(),
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("the hovered segment's end");
    assert_eq!(hit.snap_type, SnapType::Endpoint);
    assert!((hit.world - DVec3::new(148.0, 472.0, 0.0)).length() < 1e-3);
}

#[test]
fn ellipse_arc_tangent_snap_ignores_break() {
    use std::f64::consts::PI;
    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Tangent].into_iter().collect(),
        ..Default::default()
    };

    // Upper semi-ellipse: center at (0, 0), a = 100, b = 50, theta from 0 to PI
    let center = [0.0, 0.0, 0.0];
    let major_axis = [100.0, 0.0, 0.0];
    let normal = [0.0, 0.0, 1.0];
    let minor_axis_ratio = 0.5;
    let start_param = 0.0;
    let end_param = PI;

    // Sample points along the upper semi-ellipse (0..PI)
    let mut points = Vec::new();
    let segments = 32;
    for i in 0..=segments {
        let t = (i as f64 / segments as f64) * PI;
        points.push([(100.0 * t.cos()) as f32, (50.0 * t.sin()) as f32, 0.0]);
    }

    let ellipse_arc = WireModel {
        aabb: [-100.0, -50.0, 100.0, 50.0],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: points.into(),
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarEllipse {
                center,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let wires = vec![ellipse_arc];

    let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let eye = DVec3::ZERO;

    // 1. Cursor hovering directly over the drawn arc near apex (0, 50, 0)
    let cursor_world_arc = DVec3::new(0.0, 50.0, 0.0);
    let cursor_screen_arc = world_to_screen(cursor_world_arc, view_rot, eye, bounds);
    let res_arc = snapper.snap(
        SnapView {
            cursor_world: cursor_world_arc,
            cursor_screen: cursor_screen_arc,
            view_rot,
            eye,
            bounds,
        },
        wires.as_slice(),
        Vec3::ZERO,
        (Vec3::X, Vec3::Y, Vec3::Z),
        None,
    );
    assert!(
        res_arc.is_some(),
        "cursor near valid ellipse arc must snap to tangent"
    );
    let snap = res_arc.unwrap();
    assert_eq!(snap.snap_type, SnapType::Tangent);
    assert!((snap.world.y - 50.0).abs() < 1.0);

    // 2. Cursor hovering over the break at (0, -50, 0)
    let cursor_world_break = DVec3::new(0.0, -50.0, 0.0);
    let cursor_screen_break = world_to_screen(cursor_world_break, view_rot, eye, bounds);
    let res_break = snapper.snap(
        SnapView {
            cursor_world: cursor_world_break,
            cursor_screen: cursor_screen_break,
            view_rot,
            eye,
            bounds,
        },
        wires.as_slice(),
        Vec3::ZERO,
        (Vec3::X, Vec3::Y, Vec3::Z),
        None,
    );
    assert!(
        res_break.is_none(),
        "cursor over ellipse arc break must NOT snap to tangent"
    );
}

#[test]
fn test_parse_snap_override() {
    use super::{parse_snap_override, SnapOverrideKind, SnapType};

    // 3-letter prefixes
    assert_eq!(
        parse_snap_override("end"),
        Some(SnapOverrideKind::Mode(SnapType::Endpoint))
    );
    assert_eq!(
        parse_snap_override("mid"),
        Some(SnapOverrideKind::Mode(SnapType::Midpoint))
    );
    assert_eq!(
        parse_snap_override("cen"),
        Some(SnapOverrideKind::Mode(SnapType::Center))
    );
    assert_eq!(
        parse_snap_override("nod"),
        Some(SnapOverrideKind::Mode(SnapType::Node))
    );
    assert_eq!(
        parse_snap_override("qua"),
        Some(SnapOverrideKind::Mode(SnapType::Quadrant))
    );
    assert_eq!(
        parse_snap_override("int"),
        Some(SnapOverrideKind::Mode(SnapType::Intersection))
    );
    assert_eq!(
        parse_snap_override("ext"),
        Some(SnapOverrideKind::Mode(SnapType::Extension))
    );
    assert_eq!(
        parse_snap_override("ins"),
        Some(SnapOverrideKind::Mode(SnapType::Insertion))
    );
    assert_eq!(
        parse_snap_override("per"),
        Some(SnapOverrideKind::Mode(SnapType::Perpendicular))
    );
    assert_eq!(
        parse_snap_override("tan"),
        Some(SnapOverrideKind::Mode(SnapType::Tangent))
    );
    assert_eq!(
        parse_snap_override("nea"),
        Some(SnapOverrideKind::Mode(SnapType::Nearest))
    );
    assert_eq!(
        parse_snap_override("app"),
        Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection))
    );
    assert_eq!(
        parse_snap_override("par"),
        Some(SnapOverrideKind::Mode(SnapType::Parallel))
    );
    assert_eq!(parse_snap_override("non"), Some(SnapOverrideKind::None));
    assert_eq!(
        parse_snap_override("geo"),
        Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
    );
    assert_eq!(
        parse_snap_override("gce"),
        Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
    );

    // Case insensitivity & leading underscores
    assert_eq!(
        parse_snap_override("_MID"),
        Some(SnapOverrideKind::Mode(SnapType::Midpoint))
    );
    assert_eq!(
        parse_snap_override("_Endpoint"),
        Some(SnapOverrideKind::Mode(SnapType::Endpoint))
    );
    assert_eq!(
        parse_snap_override("  _NON  "),
        Some(SnapOverrideKind::None)
    );
    assert_eq!(
        parse_snap_override("CEN"),
        Some(SnapOverrideKind::Mode(SnapType::Center))
    );

    // Full names and aliases
    assert_eq!(
        parse_snap_override("endpoint"),
        Some(SnapOverrideKind::Mode(SnapType::Endpoint))
    );
    assert_eq!(
        parse_snap_override("midpoint"),
        Some(SnapOverrideKind::Mode(SnapType::Midpoint))
    );
    assert_eq!(
        parse_snap_override("center"),
        Some(SnapOverrideKind::Mode(SnapType::Center))
    );
    assert_eq!(
        parse_snap_override("centre"),
        Some(SnapOverrideKind::Mode(SnapType::Center))
    );
    assert_eq!(
        parse_snap_override("quadrant"),
        Some(SnapOverrideKind::Mode(SnapType::Quadrant))
    );
    assert_eq!(
        parse_snap_override("intersection"),
        Some(SnapOverrideKind::Mode(SnapType::Intersection))
    );
    assert_eq!(
        parse_snap_override("perpendicular"),
        Some(SnapOverrideKind::Mode(SnapType::Perpendicular))
    );
    assert_eq!(
        parse_snap_override("tangent"),
        Some(SnapOverrideKind::Mode(SnapType::Tangent))
    );
    assert_eq!(
        parse_snap_override("nearest"),
        Some(SnapOverrideKind::Mode(SnapType::Nearest))
    );
    assert_eq!(
        parse_snap_override("apparent"),
        Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection))
    );
    assert_eq!(
        parse_snap_override("apparentintersection"),
        Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection))
    );
    assert_eq!(
        parse_snap_override("appint"),
        Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection))
    );
    assert_eq!(
        parse_snap_override("parallel"),
        Some(SnapOverrideKind::Mode(SnapType::Parallel))
    );
    assert_eq!(
        parse_snap_override("insert"),
        Some(SnapOverrideKind::Mode(SnapType::Insertion))
    );
    assert_eq!(
        parse_snap_override("insertion"),
        Some(SnapOverrideKind::Mode(SnapType::Insertion))
    );
    assert_eq!(parse_snap_override("none"), Some(SnapOverrideKind::None));
    assert_eq!(
        parse_snap_override("gcen"),
        Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
    );
    assert_eq!(
        parse_snap_override("geometriccenter"),
        Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
    );
    assert_eq!(
        parse_snap_override("geocenter"),
        Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
    );

    // Rejection of strings shorter than 3 chars
    assert_eq!(parse_snap_override("en"), None);
    assert_eq!(parse_snap_override("mi"), None);
    assert_eq!(parse_snap_override("ce"), None);
    assert_eq!(parse_snap_override("p"), None);
    assert_eq!(parse_snap_override("no"), None);
    assert_eq!(parse_snap_override("_m"), None);
    assert_eq!(parse_snap_override(""), None);

    // Non-matching tokens
    assert_eq!(parse_snap_override("line"), None);
    assert_eq!(parse_snap_override("circle"), None);
    assert_eq!(parse_snap_override("10,20"), None);
    assert_eq!(parse_snap_override("@5<45"), None);
    assert_eq!(parse_snap_override("undo"), None);
    assert_eq!(parse_snap_override("close"), None);
}

#[test]
fn node_snap_from_dot_works_unindexed_indexed_and_with_xclip() {
    use std::sync::Arc;
    use crate::scene::pick::interaction_index::InteractionIndex;
    use crate::scene::pick::xclip::clip_wires;

    let target = DVec3::new(1_000_000.125_001, -2_000_000.375_002, 42.625_003);
    let mut scene = crate::scene::Scene::new();
    scene.session.document.header.point_display_mode = 0;
    let mut pt = document::entities::Point::new();
    pt.location = document::types::Vector3::new(target.x, target.y, target.z);
    let handle = scene.add_entity(document::entities::EntityType::Point(pt));
    let wires = scene.wire_models_for(&[handle]);
    assert_eq!(wires.len(), 1);
    let dot = &wires[0];
    assert!(dot.node_snap_from_dot);
    assert!(dot.geom.extras.is_none());
    assert_eq!(dot.snap_point_count(), 1);
    let implicit = dot
        .implicit_node_snap()
        .expect("dot wire exposes implicit node snap");
    assert!((implicit - target).length() < 1e-6);

    let snapper = Snapper {
        snap_enabled: true,
        enabled: [SnapType::Node].into_iter().collect(),
        ..Default::default()
    };

    let view = Mat4::IDENTITY;
    let eye = DVec3::new(target.x, target.y, target.z + 500.0);
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let cursor = target + DVec3::new(0.01, 0.01, 0.0);
    let screen = world_to_screen(cursor, view, eye, bounds);

    // Unindexed discrete preview snap
    let unindexed = snapper
        .snap_discrete_preview(screen, wires.as_slice(), view, eye, bounds)
        .expect("unindexed node snap should hit dot wire");
    assert_eq!(unindexed.snap_type, SnapType::Node);
    assert!((unindexed.world - target).length() < 1e-6);

    // Indexed snap via InteractionIndex
    let arc_wires = Arc::new(wires.clone());
    let index = InteractionIndex::build(&arc_wires);
    let candidates = index.query_xy(
        Arc::clone(&arc_wires),
        [target.x - 1.0, target.y - 1.0, target.x + 1.0, target.y + 1.0],
    );
    assert_eq!(candidates.len(), 1);
    let indexed = snapper
        .snap(
            SnapView {
                cursor_world: cursor,
                cursor_screen: screen,
                view_rot: view,
                eye,
                bounds,
            },
            &candidates,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
        .expect("indexed node snap should hit dot wire");
    assert_eq!(indexed.snap_type, SnapType::Node);
    assert!((indexed.world - target).length() < 1e-6);

    // XCLIP inside preserves implicit node snap; outside removes the wire
    let mut inside = wires.clone();
    clip_wires(
        &mut inside,
        &[
            [target.x - 5.0, target.y - 5.0],
            [target.x + 5.0, target.y - 5.0],
            [target.x + 5.0, target.y + 5.0],
            [target.x - 5.0, target.y + 5.0],
        ],
    );
    assert_eq!(inside.len(), 1);
    assert_eq!(inside[0].snap_point_count(), 1);
    assert!(inside[0].implicit_node_snap().is_some());

    let mut outside = wires;
    clip_wires(
        &mut outside,
        &[
            [target.x + 10.0, target.y + 10.0],
            [target.x + 20.0, target.y + 10.0],
            [target.x + 20.0, target.y + 20.0],
            [target.x + 10.0, target.y + 20.0],
        ],
    );
    assert!(outside.is_empty());
}
