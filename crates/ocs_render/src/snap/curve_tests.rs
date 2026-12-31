//! Exact intersections, tangents and feet of the curves behind the wires.

use super::*;

#[test]
fn exact_curve_intersections_matches_the_3_4_5_report() {
    let c1 = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 4.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let c2 = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [3.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 5.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let pts =
        exact_curve_intersections(&c1, &c2).expect("two overlapping circles must intersect");
    assert_eq!(pts.len(), 2, "two distinct circles crossing at two points");
    let upper = pts
        .iter()
        .copied()
        .find(|p| p.y > 0.0)
        .expect("an upper intersection");
    assert!(
        (upper - DVec3::new(0.0, 4.0, 0.0)).length() < 1e-9,
        "expected exactly (0,4,0), got {upper:?}"
    );
    for p in &pts {
        assert!(
            ((*p - DVec3::ZERO).length() - 4.0).abs() < 1e-9,
            "must be exactly radius 4 from c1's centre, got {p:?}"
        );
        assert!(
            ((*p - DVec3::new(3.0, 0.0, 0.0)).length() - 5.0).abs() < 1e-9,
            "must be exactly radius 5 from c2's centre, got {p:?}"
        );
    }
}

#[test]
fn exact_curve_intersections_respects_an_arcs_own_sweep() {
    let arc = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Arc {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 4.0,
                start_angle: 0.0,
                end_angle: std::f64::consts::FRAC_PI_2,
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
                center: [3.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 5.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    // Full-circle math gives (0,4,0) [on the 0..90° arc] and (0,-4,0)
    // [not on it].
    let pts = exact_curve_intersections(&arc, &circle).expect("the circles still cross");
    assert_eq!(pts.len(), 1, "only the point on the arc's own sweep");
    assert!((pts[0] - DVec3::new(0.0, 4.0, 0.0)).length() < 1e-9);
}

#[test]
fn exact_curve_intersections_is_none_for_non_coplanar_circles() {
    let flat = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 4.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let tilted = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 0.0, 1.0],
                radius: 4.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    assert!(
        exact_curve_intersections(&flat, &tilted).is_none(),
        "a genuinely-3D pair must fall back to the ordinary sweep, not guess a plane"
    );
}

#[test]
fn exact_curve_intersections_resolves_disjoint_circles() {
    let near = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 1.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let far = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [100.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 1.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    assert!(exact_curve_intersections(&near, &far).unwrap().is_empty());
}

#[test]
fn exact_curve_intersections_handles_two_arcs_in_differently_rotated_frames() {
    // Arc A: quarter circle 0..90°, axis_x along world +X.
    let arc_a = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Arc {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 4.0,
                start_angle: 0.0,
                end_angle: std::f64::consts::FRAC_PI_2,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let arc_b = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Arc {
                center: [3.0, 0.0, 0.0],
                axis_x: [0.0, 1.0, 0.0],
                axis_y: [-1.0, 0.0, 0.0],
                radius: 5.0,
                start_angle: std::f64::consts::FRAC_PI_2,
                end_angle: 3.0 * std::f64::consts::FRAC_PI_2,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    assert!(exact_curve_intersections(&arc_a, &arc_b)
        .unwrap()
        .is_empty());

    // Flip A to cover the lower-right quadrant (270..360°) instead: now
    // (0,-4,0) is on both A's and B's own sweep, independently checked
    // in each one's own (differently rotated) frame.
    let arc_a_lower = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Arc {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 4.0,
                start_angle: 3.0 * std::f64::consts::FRAC_PI_2,
                end_angle: std::f64::consts::TAU,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let pts =
        exact_curve_intersections(&arc_a_lower, &arc_b).expect("both sweeps cover (0,-4,0)");
    assert_eq!(pts.len(), 1);
    assert!(
        (pts[0] - DVec3::new(0.0, -4.0, 0.0)).length() < 1e-9,
        "got {:?}",
        pts[0]
    );
}

pub(super) fn plain_line(a: [f64; 3], b: [f64; 3]) -> WireModel {
    WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![
                [a[0] as f32, a[1] as f32, a[2] as f32],
                [b[0] as f32, b[1] as f32, b[2] as f32],
            ].into(),
            points_low: Default::default(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    }
}

#[test]
fn exact_curve_intersections_handles_a_line_against_a_circle() {
    let line = plain_line([-10.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
    let circle = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 5.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let pts = exact_curve_intersections(&line, &circle)
        .expect("a diameter line crosses its circle twice");
    assert_eq!(pts.len(), 2);
    let mut xs: Vec<f64> = pts.iter().map(|p| p.x).collect();
    xs.sort_by(f64::total_cmp);
    assert!(
        (xs[0] - -5.0).abs() < 1e-9 && (xs[1] - 5.0).abs() < 1e-9,
        "expected x = -5 and +5, got {xs:?}"
    );
    for p in &pts {
        assert!(p.y.abs() < 1e-9);
    }
}

#[test]
fn exact_curve_intersections_handles_a_line_against_an_arcs_own_sweep() {
    let arc = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Arc {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 4.0,
                start_angle: 0.0,
                end_angle: std::f64::consts::FRAC_PI_2,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let line = plain_line([0.0, -10.0, 0.0], [0.0, 10.0, 0.0]);
    let pts =
        exact_curve_intersections(&arc, &line).expect("the line crosses the arc's own sweep");
    assert_eq!(pts.len(), 1);
    assert!((pts[0] - DVec3::new(0.0, 4.0, 0.0)).length() < 1e-9);
}

#[test]
fn a_tracking_ray_meets_an_arc_on_the_curve_not_on_a_chord() {
    // #4847: the ray from (-10, 2) along +X crosses the quarter arc of
    // radius 4 at x = sqrt(12); a chord of the tessellation would stop
    // short of it.
    let arc = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            // A coarse tessellation: its one chord meets y = 2 at x = 2.
            points: vec![[4.0, 0.0, 0.0], [0.0, 4.0, 0.0]].into(),
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Arc {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 4.0,
                    start_angle: 0.0,
                    end_angle: std::f64::consts::FRAC_PI_2,
                }],
                ..Default::default()
            }
            .into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let origin = DVec3::new(-10.0, 2.0, 0.0);
    let pts = exact_ray_intersections(&arc, origin, origin + DVec3::X)
        .expect("an arc is solved exactly");
    assert_eq!(pts.len(), 1);
    assert!((pts[0] - DVec3::new(12f64.sqrt(), 2.0, 0.0)).length() < 1e-9);
    // Backwards along the ray there is nothing.
    let behind = exact_ray_intersections(&arc, origin, origin - DVec3::X).unwrap();
    assert!(behind.is_empty());
    // A straight wire is left to its segments.
    let line = plain_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    assert!(exact_ray_intersections(&line, origin, origin + DVec3::Y).is_none());
}

#[test]
fn exact_curve_intersections_handles_a_line_against_an_ellipse() {
    // x^2/16 + y^2/4 = 1 -- a vertical line at x=0 crosses it exactly at
    // y = +-2.
    let ellipse = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarEllipse {
                center: [0.0, 0.0, 0.0],
                major_axis: [4.0, 0.0, 0.0],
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
    let line = plain_line([0.0, -10.0, 0.0], [0.0, 10.0, 0.0]);
    let pts = exact_curve_intersections(&ellipse, &line).expect("the line crosses the ellipse");
    assert_eq!(pts.len(), 2);
    for p in &pts {
        assert!(p.x.abs() < 1e-9);
        assert!(
            (p.y.abs() - 2.0).abs() < 1e-9,
            "expected y = +-2, got {p:?}"
        );
    }
}

#[test]
fn exact_curve_intersections_handles_a_circle_against_a_full_ellipse() {
    // x^2/25 + y^2/9 = 1 against a radius-3 circle at (6,0,0): computed
    // independently (not via this module's own math) as crossing at
    // exactly x = 3.75, y = +-sqrt(63)/4.
    let ellipse = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarEllipse {
                center: [0.0, 0.0, 0.0],
                major_axis: [5.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                minor_axis_ratio: 0.6,
                start_param: 0.0,
                end_param: std::f64::consts::TAU,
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
                center: [6.0, 0.0, 0.0],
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
    let pts =
        exact_curve_intersections(&ellipse, &circle).expect("the circle crosses the ellipse");
    assert_eq!(pts.len(), 2);
    let expected_y = (63.0_f64).sqrt() / 4.0;
    for p in &pts {
        assert!((p.x - 3.75).abs() < 1e-6, "expected x=3.75, got {p:?}");
        assert!(
            (p.y.abs() - expected_y).abs() < 1e-6,
            "expected y=+-{expected_y}, got {p:?}"
        );
    }
}

#[test]
fn exact_curve_intersections_ellipse_arc_respects_normal_direction() {
    // Full ellipse x^2/25 + y^2/9 = 1, and a radius-3 "ellipse" (ratio
    // 1.0, i.e. a circle) at (6,0,0) — same pair as the full-ellipse
    // test above, crossing at (3.75, +-1.9843...).
    let ellipse = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarEllipse {
                center: [0.0, 0.0, 0.0],
                major_axis: [5.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                minor_axis_ratio: 0.6,
                start_param: 0.0,
                end_param: std::f64::consts::TAU,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let deg = std::f64::consts::PI / 180.0;
    let make_arc = |normal_z: f64| WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarEllipse {
                center: [6.0, 0.0, 0.0],
                major_axis: [3.0, 0.0, 0.0],
                normal: [0.0, 0.0, normal_z],
                minor_axis_ratio: 1.0,
                start_param: 100.0 * deg,
                end_param: 170.0 * deg,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };

    // normal=+Z: independently computed, param range [100,170]deg holds
    // only the UPPER crossing's own angle (~138.59deg under +Z).
    let plus = exact_curve_intersections(&ellipse, &make_arc(1.0))
        .expect("normal=+Z arc crosses the ellipse");
    assert_eq!(plus.len(), 1);
    assert!(
        plus[0].y > 0.0,
        "expected the upper point, got {:?}",
        plus[0]
    );
    assert!((plus[0] - DVec3::new(3.75, (63.0_f64).sqrt() / 4.0, 0.0)).length() < 1e-6);

    // normal=-Z, SAME numeric [100,170]deg range: independently computed
    // to hold only the LOWER crossing's own angle under this flipped
    // convention (~138.59deg under -Z maps to the lower world point).
    let minus = exact_curve_intersections(&ellipse, &make_arc(-1.0))
        .expect("normal=-Z arc crosses the ellipse");
    assert_eq!(minus.len(), 1);
    assert!(minus[0].y < 0.0, "expected the lower point (normal flip must change which physical arc this is), got {:?}", minus[0]);
    assert!((minus[0] - DVec3::new(3.75, -(63.0_f64).sqrt() / 4.0, 0.0)).length() < 1e-6);
}

#[test]
fn exact_curve_intersections_arc_respects_normal_direction_against_an_ellipse_frame() {
    let ellipse = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarEllipse {
                center: [0.0, 0.0, 0.0],
                major_axis: [5.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                minor_axis_ratio: 0.6,
                start_param: 0.0,
                end_param: std::f64::consts::TAU,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let deg = std::f64::consts::PI / 180.0;
    // normal=-Z arc: axis_x/axis_y chosen so axis_x x axis_y = (0,0,-1),
    // mirroring the ellipse test's make_arc(-1.0) exactly.
    let arc_minus_z = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::Arc {
                center: [6.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, -1.0, 0.0],
                radius: 3.0,
                start_angle: 100.0 * deg,
                end_angle: 170.0 * deg,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let pts =
        exact_curve_intersections(&ellipse, &arc_minus_z).expect("the arc crosses the ellipse");
    assert_eq!(pts.len(), 1);
    assert!(pts[0].y < 0.0, "expected the lower point (normal flip must change which physical arc this is), got {:?}", pts[0]);
    assert!((pts[0] - DVec3::new(3.75, -(63.0_f64).sqrt() / 4.0, 0.0)).length() < 1e-6);
}
#[test]
fn coincident_endpoint_choice_is_independent_of_candidate_order() {
    let endpoint = snap_priority(SnapType::Endpoint);
    let intersection = snap_priority(SnapType::Intersection);
    assert!(snap_better(0, 0.0, endpoint, (0, 1.25 * 1.25, endpoint)));
    assert!(!snap_better(0, 1.25 * 1.25, endpoint, (0, 0.0, endpoint)));
    assert!(!snap_better(0, 0.0, intersection, (0, 1.25 * 1.25, endpoint)));
}

#[test]
fn exact_curve_intersections_handles_multisegment_polyline_against_circle_at_vertex() {
    let polyline = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            key_vertices: vec![[-10.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 10.0, 0.0]],
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![
                TangentGeom::Line {
                    p1: [-10.0, 0.0, 0.0],
                    p2: [0.0, 0.0, 0.0],
                },
                TangentGeom::Line {
                    p1: [0.0, 0.0, 0.0],
                    p2: [0.0, 10.0, 0.0],
                },
            ],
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
                center: [0.0, 5.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 5.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let pts = exact_curve_intersections(&polyline, &circle)
        .expect("polyline must analytically intersect circle");
    assert_eq!(
        pts.len(),
        2,
        "expected intersections at (0,0) and (0,10), got {pts:?}"
    );
    let mut ys: Vec<f64> = pts.iter().map(|p| p.y).collect();
    ys.sort_by(f64::total_cmp);
    assert!(
        (ys[0] - 0.0).abs() < 1e-9,
        "expected corner intersection at y=0, got {}",
        ys[0]
    );
    assert!(
        (ys[1] - 10.0).abs() < 1e-9,
        "expected endpoint intersection at y=10, got {}",
        ys[1]
    );
    for p in &pts {
        assert!(p.x.abs() < 1e-9, "expected x=0, got {}", p.x);
        assert!(p.z.abs() < 1e-9, "expected z=0, got {}", p.z);
    }
}

#[test]
fn exact_curve_intersections_handles_polyline_with_bulge_arc_against_circle() {
    let polyline = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![
                TangentGeom::Line {
                    p1: [-10.0, 0.0, 0.0],
                    p2: [0.0, 0.0, 0.0],
                },
                TangentGeom::Arc {
                    center: [0.0, 4.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 4.0,
                    start_angle: -std::f64::consts::FRAC_PI_2,
                    end_angle: std::f64::consts::FRAC_PI_2,
                },
            ],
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
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 5.0,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let pts = exact_curve_intersections(&polyline, &circle)
        .expect("polyline with arc must intersect circle");
    assert!(!pts.is_empty());
    let line_pt = pts
        .iter()
        .find(|p| (p.x - -5.0).abs() < 1e-9 && p.y.abs() < 1e-9);
    assert!(
        line_pt.is_some(),
        "expected line crossing at (-5, 0, 0), got {pts:?}"
    );
}

pub(super) fn xy_circle(cx: f64, cy: f64, radius: f64) -> WireModel {
    WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![TangentGeom::PlanarCircle {
                center: [cx, cy, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius,
            }],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    }
}

pub(super) fn line_geom(a: [f64; 3], b: [f64; 3]) -> TangentGeom {
    TangentGeom::Line {
        p1: [a[0] as f32, a[1] as f32, a[2] as f32],
        p2: [b[0] as f32, b[1] as f32, b[2] as f32],
    }
}

/// A center mark (`entities/line.rs`) stores two `key_vertices` per
/// segment plus the centre, so index `i` of `tangent_geoms` does not name
/// vertex `i`; the endpoints must be found by value.
#[test]
fn exact_curve_intersections_handles_center_mark_vertex_layout() {
    let segments: [([f64; 3], [f64; 3]); 4] = [
        ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [0.0, 1.0, 0.0]),
        ([2.0, 0.0, 0.0], [7.0, 0.0, 0.0]),
        ([0.0, 2.0, 0.0], [0.0, 7.0, 0.0]),
    ];
    let mut mark = WireModel::default();
    for (a, b) in segments {
        mark.key_vertices.push(a);
        mark.key_vertices.push(b);
        mark.tangent_geoms.push(line_geom(a, b));
    }
    mark.key_vertices.push([0.0, 0.0, 0.0]);

    let mut pts = exact_curve_intersections(&mark, &xy_circle(0.0, 0.0, 5.0))
        .expect("the extension lines cross the circle");
    pts.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(
        pts.len(),
        2,
        "only the two extension lines reach r=5: {pts:?}"
    );
    assert!(
        (pts[0] - DVec3::new(0.0, 5.0, 0.0)).length() < 1e-9,
        "{pts:?}"
    );
    assert!(
        (pts[1] - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-9,
        "{pts:?}"
    );
}

/// A block entry (`cache/block_cache.rs`) appends each entity's
/// `key_vertices` and `tangent_geoms` in turn; the seam between two
/// entities must not be read as a segment.
#[test]
fn exact_curve_intersections_handles_block_entry_vertex_layout() {
    let (a0, a1) = ([-10.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
    let (b0, b1) = ([20.0, -10.0, 0.0], [20.0, 10.0, 0.0]);
    let block = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            key_vertices: vec![a0, a1, b0, b1],
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: vec![
                line_geom(a0, a1),
                line_geom(b0, b1),
                TangentGeom::PlanarCircle {
                    center: [30.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 1.0,
                },
            ],
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };

    let mut pts = exact_curve_intersections(&block, &xy_circle(0.0, 0.0, 5.0))
        .expect("the first line crosses the circle");
    pts.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(pts.len(), 2, "the seam a1->b0 is not a segment: {pts:?}");
    assert!(
        (pts[0] - DVec3::new(-5.0, 0.0, 0.0)).length() < 1e-9,
        "{pts:?}"
    );
    assert!(
        (pts[1] - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-9,
        "{pts:?}"
    );
}

/// The closing segment of a closed polyline runs from the last vertex
/// back to the first; it must still resolve to f64 vertices rather than
/// the f32 geom endpoints, which drift by centimetres at UTM scale.
#[test]
fn exact_curve_intersections_closing_segment_keeps_f64_vertices() {
    let (ox, oy) = (500_000.123456, 4_000_000.654321);
    let v = [
        [ox + 10.0, oy, 0.0],
        [ox + 10.0, oy + 10.0, 0.0],
        [ox, oy + 10.0, 0.0],
        [ox, oy, 0.0],
    ];
    let square = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            key_vertices: v.to_vec(),
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: (0..4).map(|i| line_geom(v[i], v[(i + 1) % 4])).collect(),
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };

    // Centred on the closing edge x = ox, so both crossings sit on it.
    let pts = exact_curve_intersections(&square, &xy_circle(ox, oy + 5.0, 1.0))
        .expect("the circle crosses the closing edge");
    assert_eq!(pts.len(), 2, "{pts:?}");
    for p in &pts {
        assert!(
            (p.x - ox).abs() < 1e-9,
            "closing edge fell back to f32 endpoints: {p:?}"
        );
    }
}

/// The by-value vertex lookup must stay linear over the wire: each geom's
/// pair is expected at the cursor left by the previous match.
#[test]
fn tangent_line_endpoints_cursor_walks_the_wire_once() {
    let n = 64;
    let verts: Vec<[f64; 3]> = (0..=n).map(|i| [i as f64, (i % 3) as f64, 0.0]).collect();
    let wire = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            key_vertices: verts.clone(),
            extras: ocs_model::display::wire_model::WireExtras {
                tangent_geoms: (0..n).map(|i| line_geom(verts[i], verts[i + 1])).collect(),
                ..Default::default()
            }.into_optional(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let mut cursor = 0usize;
    let mut deferred_cursor = 0usize;
    let mut curved_hint = None;
    let view = SnapView {
        cursor_world: DVec3::ZERO,
        cursor_screen: Point::ORIGIN,
        view_rot: Mat4::IDENTITY,
        eye: DVec3::ZERO,
        bounds: Rectangle { x: 0.0, y: 0.0, width: 100.0, height: 100.0 },
    };
    for (i, geom) in wire.tangent_geoms.iter().enumerate() {
        let TangentGeom::Line { p1, p2 } = geom else {
            unreachable!()
        };
        let (a, b) = tangent_line_endpoints(&wire, *p1, *p2, &mut cursor);
        assert_eq!(a, DVec3::from_array(verts[i]));
        assert_eq!(b, DVec3::from_array(verts[i + 1]));
        assert_eq!(
            cursor,
            i + 1,
            "cursor must land on the segment's end vertex"
        );
        let (curve, _) = deferred_curve_at(
            geom, &wire, &view, &mut deferred_cursor, &mut curved_hint,
        ).unwrap();
        assert_eq!(curve, DeferredCurve::Line { p1: a, p2: b });
        assert_eq!(deferred_cursor, i + 1);
    }
}

#[test]
fn test_is_ellipse_param_on_arc() {
    use std::f64::consts::{PI, TAU};
    // Full ellipse
    assert!(is_ellipse_param_on_arc(0.0, 0.0, TAU));
    assert!(is_ellipse_param_on_arc(PI, 0.0, TAU));
    assert!(is_ellipse_param_on_arc(PI, 0.0, 0.0));
    assert!(is_ellipse_param_on_arc(0.5, -PI, PI));

    // Upper half: 0 to PI
    assert!(is_ellipse_param_on_arc(0.0, 0.0, PI));
    assert!(is_ellipse_param_on_arc(PI / 2.0, 0.0, PI));
    assert!(is_ellipse_param_on_arc(PI, 0.0, PI));
    // Over the break
    assert!(!is_ellipse_param_on_arc(3.0 * PI / 2.0, 0.0, PI));
    assert!(!is_ellipse_param_on_arc(7.0 * PI / 4.0, 0.0, PI));

    // Wrapping arc: 3*PI/2 to PI/2
    let start = 3.0 * PI / 2.0;
    let end = PI / 2.0;
    assert!(is_ellipse_param_on_arc(start, start, end));
    assert!(is_ellipse_param_on_arc(0.0, start, end));
    assert!(is_ellipse_param_on_arc(end, start, end));
    // Over the break (e.g. at PI)
    assert!(!is_ellipse_param_on_arc(PI, start, end));
    assert!(!is_ellipse_param_on_arc(3.0 * PI / 4.0, start, end));
}

#[test]
fn test_planar_ellipse_tangent_points() {
    use std::f64::consts::{PI, TAU};
    let center = DVec3::ZERO;
    let major = DVec3::new(10.0, 0.0, 0.0);
    let normal = DVec3::Z;
    let ratio = 0.5; // a = 10, b = 5

    // Point outside at (10, 10, 0)
    let from = DVec3::new(10.0, 10.0, 0.0);

    // Full ellipse should have 2 tangent points
    let full_pts = planar_ellipse_tangent_points(from, center, major, normal, ratio, 0.0, TAU);
    assert_eq!(full_pts.len(), 2);

    // Ellipse arc only spanning 0..PI (upper half)
    // Tangent points from (10, 10): one is near (10, 0), one near (0, 5)
    // Upper half includes [0, PI], so any tangent with t in [0, PI] is kept.
    let arc_pts = planar_ellipse_tangent_points(from, center, major, normal, ratio, 0.0, PI);
    for pt in &arc_pts {
        let t = (pt.y / 5.0).atan2(pt.x / 10.0);
        assert!(is_ellipse_param_on_arc(t, 0.0, PI));
    }

    // Ellipse arc spanning 4.0..5.0 (third quadrant, far away from tangents)
    let empty_pts = planar_ellipse_tangent_points(from, center, major, normal, ratio, 4.0, 5.0);
    assert!(empty_pts.is_empty());
}
