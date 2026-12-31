//! Preserve the original entity type when checking in an edited circular arc.
use document::EntityType;

pub(super) fn restore(entity: &mut EntityType, source: Option<&EntityType>) {
    // Only undo the change of type for arcs and circles that REFEDIT placed
    // as ellipses. A native ellipse may legitimately have two equal radii.
    if matches!(source, Some(EntityType::Arc(_) | EntityType::Circle(_))) {
        if let Some(round) = crate::modules::draw::modify::refedit::round_ellipse(entity) {
            *entity = round;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::axes;
    use super::*;
    use crate::app::OpenCADStudio;
    use crate::entities::transform::EntityTransform;
    use crate::modules::draw::modify::refedit::inverse_placement;
    use document::entities::{Arc, Circle, Ellipse, Insert};
    use document::types::{Transform, Vector3};

    fn point(ellipse: &Ellipse, fraction: f64) -> Vector3 {
        let t =
            ellipse.start_parameter + (ellipse.end_parameter - ellipse.start_parameter) * fraction;
        ellipse.center
            + ellipse.major_axis * t.cos()
            + ellipse.normal.cross(&ellipse.major_axis) * (ellipse.minor_axis_ratio * t.sin())
    }

    #[test]
    fn refedit_long_arc_keeps_both_endpoints_and_the_sweep_across_zero() {
        for (x, y) in [
            (0.002, 0.001),
            (0.001, 0.002),
            (-0.002, 0.001),
            (0.001, -0.002),
            (-0.003, -0.001),
        ] {
            let outer = Insert::new("Bridge", Vector3::new(7000000., 5000000., 0.))
                .with_rotation(0.39)
                .with_scale(x, y, 0.001)
                .get_transform();
            for normal in [Vector3::UNIT_Z, -Vector3::UNIT_Z] {
                for (s, e) in [(6.12, 0.35), (0.3, 5.75), (0.557, 0.83), (0.82, 0.82004)] {
                    let mut arc = Arc::from_center_radius_angles(
                        Vector3::new(350000., 500000., 25.),
                        2800000.,
                        s,
                        e,
                    );
                    arc.normal = normal;
                    let original = EntityType::Arc(arc.clone());
                    let mut curve = original.clone();
                    axes::transform(&mut curve, &outer);
                    let EntityType::Ellipse(working) = &curve else {
                        panic!("expected an elliptical arc")
                    };
                    for i in 0..=16 {
                        let f = i as f64 / 16.;
                        let expected =
                            outer.apply(arc.point_at_angle_wcs(s + arc.sweep_angle() * f));
                        assert!((point(working, f) - expected).length() < 1e-7);
                    }
                    axes::transform(&mut curve, &inverse_placement(&outer).unwrap());
                    restore(&mut curve, Some(&original));
                    let EntityType::Arc(saved) = curve else {
                        panic!("expected ARC")
                    };
                    assert!((arc.start_point_wcs() - saved.start_point_wcs()).length() < 1e-5);
                    assert!((arc.end_point_wcs() - saved.end_point_wcs()).length() < 1e-5);
                    assert!((arc.sweep_angle() - saved.sweep_angle()).abs() < 1e-10);
                }
            }
        }
    }

    #[test]
    fn refedit_arc_move_reopens_as_a_circular_arc_in_the_unscaled_instance() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let original =
            Arc::from_center_radius_angles(Vector3::new(120., 345., 0.), 2800000., 5.9, 0.2);
        scene.define_block_raw(
            "Road",
            Vector3::ZERO,
            vec![EntityType::Arc(original.clone())],
        );
        let insert = Insert::new("Road", Vector3::new(7000000., 5000000., 0.))
            .with_scale(0.001, -0.002, 0.001)
            .with_rotation(0.4);
        let map = insert.get_transform();
        let top = scene.add_entity(EntityType::Insert(Box::new(insert)));
        let other = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "Road",
            Vector3::ZERO,
        ))));
        app.begin_refedit(i, &top.value().to_string());
        let h = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles[0];
        let scene = &mut app.tabs[i].scene;
        assert!(matches!(
            scene.session.document.get_entity(h),
            Some(EntityType::Ellipse(_))
        ));
        let delta = Vector3::new(3., -4., 0.);
        scene.transform_entities(
            &[h],
            &EntityTransform::Translate(glam::DVec3::new(delta.x, delta.y, delta.z)),
        );
        app.close_refedit(i, true);
        let doc = &app.tabs[i].scene.session.document;
        let Some(EntityType::Arc(saved)) = doc.entities_in_block("Road").next() else {
            panic!("ARC lost on save")
        };
        let moved = inverse_placement(&map).unwrap().apply_rotation(delta);
        assert!((saved.center - original.center - moved).length() < 1e-5);
        assert!((saved.radius - original.radius).abs() < 1e-6);
        assert!((saved.sweep_angle() - original.sweep_angle()).abs() < 1e-10);
        app.begin_refedit(i, &other.value().to_string());
        let h = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles[0];
        let Some(EntityType::Arc(other_arc)) = app.tabs[i].scene.session.document.get_entity(h)
        else {
            panic!("uniform placement must stay circular")
        };
        assert!((other_arc.midpoint_wcs() - original.midpoint_wcs() - moved).length() < 1e-5);
        app.close_refedit(i, false);
    }

    #[test]
    fn refedit_mirrored_hatch_follows_its_long_arc() {
        use document::entities::hatch::{BoundaryEdge, BoundaryPath, CircularArcEdge};
        use document::entities::Hatch;
        use document::types::Vector2;

        for (x, y) in [(-0.002, 0.001), (0.001, -0.002)] {
            let map = Transform::from_scaling(Vector3::new(x, y, 1.0));
            let mut path = BoundaryPath::external();
            path.add_edge(BoundaryEdge::CircularArc(CircularArcEdge {
                center: Vector2::new(100., 300.),
                radius: 2800000.,
                start_angle: 0.55,
                end_angle: 0.83,
                counter_clockwise: true,
            }));
            let mut hatch = Hatch::new();
            hatch.paths.push(path);
            let mut entity = EntityType::Hatch(Box::new(hatch));
            axes::transform(&mut entity, &map);
            let EntityType::Hatch(hatch) = entity else {
                unreachable!()
            };
            let BoundaryEdge::EllipticArc(edge) = &hatch.paths[0].edges[0] else {
                panic!("expected ellipse boundary")
            };
            for fraction in [0., 0.5, 1.] {
                let t: f64 = 0.55 + 0.28 * fraction;
                let wanted = map.apply(Vector3::new(
                    100. + 2800000. * t.cos(),
                    300. + 2800000. * t.sin(),
                    0.,
                ));
                let stored = edge.start_angle + (edge.end_angle - edge.start_angle) * fraction;
                let param = if edge.counter_clockwise {
                    stored
                } else {
                    -stored
                };
                let a = edge.major_axis_endpoint;
                let b = Vector2::new(-a.y, a.x) * edge.minor_axis_ratio;
                let got = edge.center + a * param.cos() + b * param.sin();
                assert!((got.x - wanted.x).hypot(got.y - wanted.y) < 1e-8);
            }
        }
    }

    #[test]
    fn refedit_trimmed_arc_round_trip_preserves_the_new_interval() {
        let map = Insert::new("Bridge", Vector3::ZERO)
            .with_scale(-2., 1., 1.)
            .with_rotation(0.52)
            .get_transform();
        let original = Arc::from_center_radius_angles(Vector3::ZERO, 230., 5.9, 0.65);
        let mut back = EntityType::Arc(original.clone());
        axes::transform(&mut back, &map);
        let EntityType::Ellipse(working) = &mut back else {
            panic!("expected ellipse")
        };
        working.start_parameter += 0.1;
        working.end_parameter -= 0.2;
        axes::transform(&mut back, &inverse_placement(&map).unwrap());
        restore(&mut back, Some(&EntityType::Arc(original)));
        let EntityType::Arc(arc) = back else {
            panic!("expected trimmed ARC")
        };
        assert!((arc.start_angle - 6.0).abs() < 1e-10);
        assert!((arc.end_angle - 0.45).abs() < 1e-10);
    }

    #[test]
    fn refedit_full_circle_preserves_both_radii_and_returns_to_circle() {
        let map = Insert::new("Bridge", Vector3::new(1., 2., 0.))
            .with_scale(-2., 1., 1.)
            .with_rotation(0.52)
            .get_transform();
        let circle = Circle::from_center_radius(Vector3::new(4., 5., 0.), 12.);
        let original = EntityType::Circle(circle.clone());
        let mut working = original.clone();
        axes::transform(&mut working, &map);
        let EntityType::Ellipse(e) = &mut working else {
            panic!("expected ellipse")
        };
        assert!(e.is_full());
        assert!((e.major_axis_length() - 24.).abs() < 1e-10);
        assert!((e.minor_axis_length() - 12.).abs() < 1e-10);
        let delta = Vector3::new(3., -4., 0.);
        e.center = e.center + delta;
        let inverse = inverse_placement(&map).unwrap();
        axes::transform(&mut working, &inverse);
        restore(&mut working, Some(&original));
        let EntityType::Circle(back) = working else {
            panic!("CIRCLE lost on save")
        };
        assert!((back.center - circle.center - inverse.apply_rotation(delta)).length() < 1e-10);
        assert!((back.radius - circle.radius).abs() < 1e-10);
    }

    #[test]
    fn refedit_arc_checkin_preserves_real_ellipses_and_extrusions() {
        let map = Insert::new("Road", Vector3::ZERO)
            .with_scale(-2., 1., 1.)
            .get_transform();
        let arc = Arc::new();
        let mut curve = EntityType::Arc(arc.clone());
        axes::transform(&mut curve, &map);
        let source = EntityType::Arc(arc.clone());
        restore(&mut curve, Some(&source));
        assert!(matches!(curve, EntityType::Ellipse(_)));
        let mut native = EntityType::Ellipse(Box::new(Ellipse::from_center_axes(
            Vector3::ZERO,
            Vector3::UNIT_X,
            1.,
        )));
        restore(&mut native, Some(&curve));
        assert!(matches!(native, EntityType::Ellipse(_)));
        let mut solid = arc;
        solid.thickness = 1.;
        let mut extruded = EntityType::Arc(solid);
        axes::transform(&mut extruded, &map);
        assert!(matches!(extruded, EntityType::Arc(_)));
    }
}
