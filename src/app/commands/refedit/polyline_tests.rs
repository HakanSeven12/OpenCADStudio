//! With two different scales, a polyline arc stays circular only in
//! definition space. Compare the curves the renderer actually receives.
use crate::app::OpenCADStudio;
use crate::entities::transform::EntityTransform;
use document::entities::{Insert, LwPolyline, LwVertex, Polyline2D, Vertex2D};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::DVec3;

fn vertices(scene: &crate::scene::Scene, h: Handle) -> Vec<DVec3> {
    let doc = &scene.session.document;
    let cache = scene.block_cache_arc_for(None, true, None);
    let wires = crate::scene::tessellate_entity(
        doc,
        &Default::default(),
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        None,
        doc.get_entity(h).unwrap(),
        Some(&cache),
        None,
        None,
        None,
        &Default::default(),
        Default::default(),
    );
    for wire in &wires {
        assert_eq!(wire.name.as_str(), h.value().to_string());
    }
    let points: Vec<_> = wires
        .iter()
        .flat_map(|w| (0..w.points.len()).map(move |i| w.point_world(i, 1.0)))
        .filter(|p| p.is_finite())
        .collect();
    assert!(points.len() > 8, "missing arc samples: {points:?}");
    points
}

fn same_path(before: &[DVec3], after: &[DVec3], delta: DVec3) {
    assert_eq!(before.len(), after.len());
    for (p, q) in before.iter().zip(after) {
        assert!(
            (*p + delta).distance(*q) < 1e-5,
            "{p:?} + {delta:?} -> {q:?}"
        );
    }
}

fn check(heavy: bool, closed: bool) {
    for (sx, sy) in [(2., 1.), (1., 2.), (-2., 1.), (1., -2.)] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let points = [(1., 2., 0.4), (7., 4., 0.), (9., 7., -1.2), (2., 9., 0.15)];
        let entity = if heavy {
            let mut p = Polyline2D::new();
            for (x, y, b) in points {
                let mut v = Vertex2D::new(Vector3::new(x, y, 0.));
                v.bulge = b;
                p.add_vertex(v);
            }
            if closed {
                p.close();
            }
            EntityType::Polyline2D(Box::new(p))
        } else {
            let mut p = LwPolyline::default();
            for (x, y, b) in points {
                let mut v = LwVertex::new(Vector2::new(x, y));
                v.bulge = b;
                p.vertices.push(v);
            }
            p.is_closed = closed;
            EntityType::LwPolyline(p)
        };
        scene.define_block_raw("Kerb", Vector3::ZERO, vec![entity]);
        let insert = Insert::new("Kerb", Vector3::new(25., 40., 0.))
            .with_scale(sx, sy, 1.)
            .with_rotation(0.39);
        let top = scene.add_entity(EntityType::Insert(Box::new(insert)));
        let before = vertices(scene, top);
        app.begin_refedit(i, &top.value().to_string());
        let handles = &app.tabs[i].refedit_session.as_ref().unwrap().temp_handles;
        assert_eq!(handles.len(), 1);
        let work = handles[0];
        let scene = &mut app.tabs[i].scene;
        same_path(&before, &vertices(scene, work), DVec3::ZERO);
        let delta = DVec3::new(3., -2., 0.);
        scene.transform_entities(&[work], &EntityTransform::Translate(delta));
        same_path(&before, &vertices(scene, work), delta);

        let mut changed = scene.session.document.get_entity(work).unwrap().clone();
        match &mut changed {
            EntityType::LwPolyline(p) => p.vertices[1].location.x += 1.0,
            EntityType::Polyline2D(p) => p.vertices[1].location.x += 1.0,
            _ => panic!("a polyline must stay editable as one polyline"),
        }
        assert!(scene.update_entity(changed));
        let edited = vertices(scene, work);
        assert!(edited
            .iter()
            .any(|q| before.iter().all(|p| q.distance(*p + delta) > 1e-4)));
        app.close_refedit(i, true);
        let scene = &app.tabs[i].scene;
        same_path(&edited, &vertices(scene, top), DVec3::ZERO);
        let saved = scene
            .session
            .document
            .entities_in_block("Kerb")
            .next()
            .unwrap();
        let (is_closed, bulges): (bool, Vec<_>) = match saved {
            EntityType::LwPolyline(p) if !heavy => {
                (p.is_closed, p.vertices.iter().map(|v| v.bulge).collect())
            }
            EntityType::Polyline2D(p) if heavy => {
                (p.is_closed(), p.vertices.iter().map(|v| v.bulge).collect())
            }
            _ => panic!("polyline lost on save"),
        };
        assert_eq!(is_closed, closed);
        assert_eq!(bulges, points.map(|p| p.2));
    }
}

#[test]
fn refedit_lwpolyline_arcs_including_closing_edge() {
    check(false, true);
    check(false, false);
}

#[test]
fn refedit_legacy_2d_polyline_arcs_including_closing_edge() {
    check(true, true);
    check(true, false);
}
