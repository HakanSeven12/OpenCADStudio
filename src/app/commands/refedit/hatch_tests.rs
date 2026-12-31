use crate::app::OpenCADStudio;
use crate::entities::transform::EntityTransform;
use document::entities::hatch::{BoundaryEdge, BoundaryPath, EllipticArcEdge, PolylineEdge};
use document::entities::{Hatch, Insert};
use document::types::{Transform, Vector2, Vector3};
use document::EntityType;

fn point(e: &EllipticArcEdge, f: f64) -> Vector3 {
    let a = e.start_angle + (e.end_angle - e.start_angle) * f;
    let (s, c) = (if e.counter_clockwise { a } else { -a }).sin_cos();
    let m = e.major_axis_endpoint;
    Vector3::new(
        e.center.x + m.x * c - m.y * e.minor_axis_ratio * s,
        e.center.y + m.y * c + m.x * e.minor_axis_ratio * s,
        0.,
    )
}

fn ellipse(h: &Hatch) -> &EllipticArcEdge {
    let BoundaryEdge::EllipticArc(a) = &h.paths[0].edges[0] else {
        panic!("missing elliptical boundary")
    };
    a
}

#[test]
fn refedit_oblique_hatch_arc_survives_stretch_reflection_and_inverse() {
    for (x, y) in [
        (0.002, 0.001),
        (0.001, 0.002),
        (-0.002, 0.001),
        (0.001, -0.002),
    ] {
        let map = Insert::new("Bank", Vector3::new(7000000., 5000000., 0.))
            .with_scale(x, y, 0.001)
            .with_rotation(0.39)
            .get_transform();
        let inverse = crate::modules::draw::modify::refedit::inverse_placement(&map).unwrap();
        for ccw in [true, false] {
            let edge = EllipticArcEdge {
                center: Vector2::new(8500., 14000.),
                major_axis_endpoint: Vector2::new(11000., -10500.),
                minor_axis_ratio: 0.875,
                start_angle: 4.71,
                end_angle: 6.62,
                counter_clockwise: ccw,
            };
            let mut path = BoundaryPath::external();
            path.add_edge(BoundaryEdge::EllipticArc(edge.clone()));
            let mut h = Hatch::new();
            h.paths.push(path);
            let mut work = EntityType::Hatch(Box::new(h));
            super::axes::transform(&mut work, &map);
            let EntityType::Hatch(shown) = &work else {
                unreachable!()
            };
            for j in 0..=32 {
                let t = j as f64 / 32.;
                assert!((point(ellipse(shown), t) - map.apply(point(&edge, t))).length() < 1e-7);
            }
            super::axes::transform(&mut work, &inverse);
            let EntityType::Hatch(saved) = &work else {
                unreachable!()
            };
            for j in 0..=32 {
                let t = j as f64 / 32.;
                assert!((point(ellipse(saved), t) - point(&edge, t)).length() < 1e-5);
            }
        }
    }
}

fn curved_hatch() -> EntityType {
    let mut path = BoundaryPath::external();
    path.flags.set_polyline(true);
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge {
        vertices: vec![
            Vector3::new(0., 0., 0.),
            Vector3::new(8., 0., 0.4),
            Vector3::new(8., 5., 0.),
            Vector3::new(0., 5., -0.25),
        ],
        is_closed: true,
    }));
    let mut h = Hatch::new();
    h.is_solid = true;
    h.paths.push(path);
    EntityType::Hatch(Box::new(h))
}

#[test]
fn refedit_hatch_shows_only_one_copy_per_insertion_even_after_move() {
    for (x, y) in [(2., 1.), (1., 2.), (-2., 1.), (1., -2.)] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        scene.define_block_raw("Bank", Vector3::ZERO, vec![curved_hatch()]);
        let top = scene.add_entity(EntityType::Insert(Box::new(
            Insert::new("Bank", Vector3::new(40., 20., 0.)).with_scale(x, y, 1.),
        )));
        let other = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "Bank",
            Vector3::new(100., 50., 0.),
        ))));
        assert_eq!(scene.hatch_models_arc().len(), 2);
        app.begin_refedit(i, &top.value().to_string());
        let h = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles[0];
        let scene = &mut app.tabs[i].scene;
        assert_eq!(scene.hatch_models_arc().len(), 2);
        assert!(scene.insert_hatches_for_click().contains_key(&other));
        assert!(!scene.insert_hatches_for_click().contains_key(&top));
        let offset = glam::DVec3::new(4., 2., 0.);
        scene.transform_entities(&[h], &EntityTransform::Translate(offset));
        assert_eq!(scene.hatch_models_arc().len(), 2);
        app.close_refedit(i, true);
        let scene = &app.tabs[i].scene;
        assert_eq!(scene.hatch_models_arc().len(), 2);
        let EntityType::Hatch(saved) = scene
            .session
            .document
            .entities_in_block("Bank")
            .next()
            .unwrap()
        else {
            panic!()
        };
        let BoundaryEdge::Polyline(p) = &saved.paths[0].edges[0] else {
            panic!("original polyline lost")
        };
        assert_eq!(p.vertices[1].z, 0.4);
        assert_eq!(p.vertices[3].z, -0.25);
        assert!((p.vertices[0].x - 4. / x).abs() < 1e-8);
        assert!((p.vertices[0].y - 2. / y).abs() < 1e-8);
    }
}

#[test]
fn refedit_associative_hatch_stays_linked_to_the_curved_polyline() {
    use document::entities::{LwPolyline, LwVertex};
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let fill = curved_hatch();
    let EntityType::Hatch(h) = &fill else {
        unreachable!()
    };
    let BoundaryEdge::Polyline(p) = &h.paths[0].edges[0] else {
        unreachable!()
    };
    let mut boundary = LwPolyline {
        is_closed: true,
        ..Default::default()
    };
    for v in &p.vertices {
        let mut vertex = LwVertex::new(Vector2::new(v.x, v.y));
        vertex.bulge = v.z;
        boundary.vertices.push(vertex);
    }
    scene.define_block_raw(
        "Kerb",
        Vector3::ZERO,
        vec![fill, EntityType::LwPolyline(boundary)],
    );
    let doc = &mut scene.session.document;
    let pair = doc
        .block_records
        .get("Kerb")
        .unwrap()
        .entity_handles
        .clone();
    let Some(EntityType::Hatch(h)) = doc.get_entity_mut(pair[0]) else {
        panic!()
    };
    h.is_associative = true;
    h.paths[0].boundary_handles = vec![pair[1]];
    doc.get_entity_mut(pair[1])
        .unwrap()
        .common_mut()
        .reactors
        .push(pair[0]);
    let top = scene.add_entity(EntityType::Insert(Box::new(
        Insert::new("Kerb", Vector3::ZERO).with_scale(-2., 1., 1.),
    )));
    for _ in 0..2 {
        app.begin_refedit(i, &top.value().to_string());
        let work = &app.tabs[i].refedit_session.as_ref().unwrap().temp_handles;
        assert_eq!(work.len(), 2);
        let doc = &app.tabs[i].scene.session.document;
        let Some(EntityType::Hatch(h)) = doc.get_entity(work[0]) else {
            panic!()
        };
        assert!(h.is_associative);
        assert_eq!(h.paths[0].boundary_handles, [work[1]]);
        assert!(doc
            .get_entity(work[1])
            .unwrap()
            .common()
            .reactors
            .contains(&work[0]));
        app.close_refedit(i, true);
    }
}

fn check_associative_arcs(heavy: bool) {
    use document::entities::{LwPolyline, LwVertex, Polyline2D, Vertex2D};
    for (x, y) in [(2., 1.), (1., 2.), (-2., 1.), (1., -2.), (0.001, 0.001)] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let mut fill = curved_hatch();
        let EntityType::Hatch(h) = &mut fill else {
            unreachable!()
        };
        let BoundaryEdge::Polyline(p) = &h.paths[0].edges[0] else {
            unreachable!()
        };
        let mut expected = p.vertices.clone();
        let line = if heavy {
            let mut line = Polyline2D::new();
            for v in &expected {
                let mut pt = Vertex2D::new(Vector3::new(v.x, v.y, 0.));
                pt.bulge = v.z;
                line.add_vertex(pt);
            }
            line.close();
            EntityType::Polyline2D(Box::new(line))
        } else {
            let mut line = LwPolyline {
                is_closed: true,
                ..Default::default()
            };
            for v in &expected {
                let mut pt = LwVertex::new(Vector2::new(v.x, v.y));
                pt.bulge = v.z;
                line.vertices.push(pt);
            }
            EntityType::LwPolyline(line)
        };
        let mut hole = h.paths[0].clone();
        hole.flags.set_external(false);
        let BoundaryEdge::Polyline(inner) = &mut hole.edges[0] else {
            unreachable!()
        };
        for v in &mut inner.vertices {
            *v = Vector3::new(3. + v.x / 5., 2. + v.y / 5., 0.);
        }
        h.paths.push(hole);
        scene.define_block_raw("Kerb", Vector3::ZERO, vec![fill, line]);
        let doc = &mut scene.session.document;
        let pair = doc
            .block_records
            .get("Kerb")
            .unwrap()
            .entity_handles
            .clone();
        let Some(EntityType::Hatch(h)) = doc.get_entity_mut(pair[0]) else {
            panic!()
        };
        h.is_associative = true;
        h.paths[0].boundary_handles = vec![pair[1]];
        doc.get_entity_mut(pair[1])
            .unwrap()
            .common_mut()
            .reactors
            .push(pair[0]);
        let insert = Insert::new("Kerb", Vector3::new(14., 22., 0.))
            .with_scale(x, y, 1.)
            .with_rotation(0.39);
        let map = insert.get_transform();
        let top = scene.add_entity(EntityType::Insert(Box::new(insert)));
        // Change an endpoint of the closing arc, then a different bulge
        // in a new session. Check the actual live loop after each edit.
        for change in 0..2 {
            app.begin_refedit(i, &top.value().to_string());
            let work = app.tabs[i]
                .refedit_session
                .as_ref()
                .unwrap()
                .temp_handles
                .clone();
            let scene = &mut app.tabs[i].scene;
            let doc = &scene.session.document;
            let Some(EntityType::Hatch(h)) = doc.get_entity(work[0]) else {
                panic!()
            };
            let island = h.paths[1].clone();
            let mut line = doc.get_entity(work[1]).unwrap().clone();
            let target = map.apply(Vector3::new(-1., -2., 0.));
            if change == 0 {
                expected[0].x = -1.;
                expected[0].y = -2.;
                match &mut line {
                    EntityType::LwPolyline(p) => {
                        p.vertices[0].location = Vector2::new(target.x, target.y)
                    }
                    EntityType::Polyline2D(p) => p.vertices[0].location = target,
                    _ => panic!(),
                }
            } else {
                expected[1].z *= 0.5;
                match &mut line {
                    EntityType::LwPolyline(p) => p.vertices[1].bulge *= 0.5,
                    EntityType::Polyline2D(p) => p.vertices[1].bulge *= 0.5,
                    _ => panic!(),
                }
            }
            assert!(scene.update_entity(line));
            let Some(EntityType::Hatch(h)) = scene.session.document.get_entity(work[0]) else {
                panic!()
            };
            assert!(h.is_associative);
            assert_eq!(h.paths[0].flags.is_polyline(), x == y);
            assert_eq!(h.paths[0].boundary_handles, [work[1]]);
            assert_eq!(h.paths[1], island);
            for j in [1, 3] {
                if x == y {
                    let BoundaryEdge::Polyline(p) = &h.paths[0].edges[0] else {
                        panic!()
                    };
                    assert_eq!(p.vertices[j].z, expected[j].z);
                    continue;
                }
                let BoundaryEdge::EllipticArc(edge) = &h.paths[0].edges[j] else {
                    panic!()
                };
                let (a, b) = (expected[j], expected[(j + 1) % expected.len()]);
                let mid = Vector3::new(
                    (a.x + b.x + (b.y - a.y) * a.z) * 0.5,
                    (a.y + b.y - (b.x - a.x) * a.z) * 0.5,
                    0.,
                );
                for (f, p) in [(0., a), (0.5, mid), (1., b)] {
                    let want = map.apply(Vector3::new(p.x, p.y, 0.));
                    assert!(
                        (point(edge, f) - want).length() < 1e-8,
                        "scale {x} {y}, change {change}, edge {j}, t {f}"
                    );
                }
            }
            app.close_refedit(i, true);
            let doc = &app.tabs[i].scene.session.document;
            let pair = &doc.block_records.get("Kerb").unwrap().entity_handles;
            let Some(EntityType::Hatch(h)) = doc.get_entity(pair[0]) else {
                panic!()
            };
            assert!(h.is_associative && h.paths[0].flags.is_polyline());
            assert_eq!(h.paths[0].boundary_handles, [pair[1]]);
            let BoundaryEdge::Polyline(p) = &h.paths[0].edges[0] else {
                panic!()
            };
            assert!(p.is_closed);
            assert_eq!(p.vertices.len(), expected.len());
            for (v, want) in p.vertices.iter().zip(&expected) {
                assert!((*v - *want).length() < 1e-8);
            }
        }
    }
}

#[test]
fn refedit_hatch_follows_edited_lwpolyline_arcs() {
    check_associative_arcs(false);
}

#[test]
fn refedit_hatch_follows_edited_legacy_polyline_arcs() {
    check_associative_arcs(true);
}

#[test]
fn refedit_mixed_boundary_keeps_both_arcs_when_moving_a_corner() {
    use document::entities::{Arc, CircularArcEdge, Line, LineEdge};
    use std::f64::consts::FRAC_PI_2;

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let p = |x: f64, y: f64| Vector3::new(7000000000. + x * 1000., 5000000000. + y * 1000., 0.);
    let xy = |v: Vector3| Vector2::new(v.x, v.y);
    let (a, b, c, d, e) = (p(0., 0.), p(10., 0.), p(10., 6.), p(4., 6.), p(0., 4.));
    let (r, l) = (p(10., 3.), p(0., 2.));
    let lo = FRAC_PI_2;
    let hi = 3. * lo;
    let line = |a, b| {
        BoundaryEdge::Line(LineEdge {
            start: xy(a),
            end: xy(b),
        })
    };
    let arc = |center, radius, start_angle, end_angle| {
        BoundaryEdge::CircularArc(CircularArcEdge {
            center: xy(center),
            radius,
            start_angle,
            end_angle,
            counter_clockwise: true,
        })
    };
    let mut path = BoundaryPath::external();
    path.edges = vec![
        line(a, b),
        arc(r, 3000., hi, 5. * lo),
        line(c, d),
        line(d, e),
        arc(l, 2000., lo, hi),
    ];
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.is_associative = true;
    hatch.paths.push(path);
    let semi = |center, radius, start, end| {
        EntityType::Arc(Arc::from_center_radius_angles(center, radius, start, end))
    };
    scene.define_block_raw(
        "Kerb",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_points(a, b)),
            semi(r, 3000., hi, 5. * lo),
            EntityType::Line(Line::from_points(d, c)),
            EntityType::Line(Line::from_points(d, e)),
            semi(l, 2000., lo, hi),
            EntityType::Hatch(Box::new(hatch)),
        ],
    );
    let doc = &mut scene.session.document;
    let ids = doc
        .block_records
        .get("Kerb")
        .unwrap()
        .entity_handles
        .clone();
    let Some(EntityType::Hatch(h)) = doc.get_entity_mut(ids[5]) else {
        panic!()
    };
    // Associative handles need not follow the geometric order of the loop.
    h.paths[0].boundary_handles = [3, 1, 0, 4, 2].map(|j| ids[j]).to_vec();
    for &id in &ids[..5] {
        doc.get_entity_mut(id)
            .unwrap()
            .common_mut()
            .reactors
            .push(ids[5]);
    }
    let placements = [
        Insert::new("Kerb", Vector3::new(80000., -5000000., 0.)).with_scale(0.001, 0.002, 0.001),
        Insert::new("Kerb", Vector3::new(21000000., 0., 0.)).with_scale(-0.002, 0.001, 0.001),
    ]
    .map(|insert| {
        (
            insert.get_transform(),
            scene.add_entity(EntityType::Insert(Box::new(insert))),
        )
    });
    for (index, (map, top)) in placements.into_iter().enumerate() {
        app.begin_refedit(i, &top.value().to_string());
        let work = app.tabs[i]
            .refedit_session
            .as_ref()
            .unwrap()
            .temp_handles
            .clone();
        let scene = &mut app.tabs[i].scene;
        let corner = map.apply(p(3., 8.));
        if index == 0 {
            let lines = work[2..4]
                .iter()
                .map(|id| {
                    let mut entity = scene.session.document.get_entity(*id).unwrap().clone();
                    let EntityType::Line(line) = &mut entity else {
                        panic!()
                    };
                    line.start = corner;
                    entity
                })
                .collect();
            assert_eq!(scene.update_entities(lines), 2);
        }
        let doc = &scene.session.document;
        let Some(EntityType::Hatch(h)) = doc.get_entity(work[5]) else {
            panic!()
        };
        let path = &h.paths[0];
        assert!(h.is_associative);
        assert_eq!(path.edges.len(), 5);
        assert_eq!(path.boundary_handles.len(), 5);
        for id in &work[..5] {
            assert!(path.boundary_handles.contains(id));
            assert!(doc
                .get_entity(*id)
                .unwrap()
                .common()
                .reactors
                .contains(&work[5]));
        }
        let moved = path
            .edges
            .iter()
            .filter(|edge| match edge {
                BoundaryEdge::Line(line) => [line.start, line.end]
                    .iter()
                    .any(|v| (v.x - corner.x).hypot(v.y - corner.y) < 1e-6),
                _ => false,
            })
            .count();
        assert_eq!(moved, 2);
        // The opposite half of either ellipse has the same two endpoints.
        for mid in [p(-2., 2.), p(13., 3.)] {
            assert!(
                path.edges.iter().any(|edge| match edge {
                    BoundaryEdge::EllipticArc(arc) =>
                        (point(arc, 0.5) - map.apply(mid)).length() < 1e-6,
                    _ => false,
                }),
                "insertion {index}, missing midpoint {mid:?}"
            );
        }
        app.close_refedit(i, index == 0);
    }
}

#[test]
fn refedit_hatch_keeps_edited_boundary_instead_of_restoring_the_original() {
    let src = curved_hatch();
    let t = Transform::from_scaling(Vector3::new(-2., 1., 1.));
    let inv = crate::modules::draw::modify::refedit::inverse_placement(&t).unwrap();
    let mut initial = src.clone();
    super::axes::transform(&mut initial, &t);
    let mut edit = initial.clone();
    let EntityType::Hatch(h) = &mut edit else {
        unreachable!()
    };
    let BoundaryEdge::EllipticArc(a) = &mut h.paths[0].edges[1] else {
        panic!()
    };
    a.end_angle -= 0.02;
    let expected = point(a, 1.);
    assert!(super::hatches::translated_paths(&edit, Some((&src, &initial)), &inv).is_none());
    super::axes::transform(&mut edit, &inv);
    super::axes::transform(&mut edit, &t);
    let EntityType::Hatch(h) = edit else {
        unreachable!()
    };
    let BoundaryEdge::EllipticArc(a) = &h.paths[0].edges[1] else {
        panic!()
    };
    assert!((point(a, 1.) - expected).length() < 1e-7);
}
