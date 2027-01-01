use crate::app::OpenCADStudio;
use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, Line, PolylineEdge};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};

fn block_vertices(scene: &crate::scene::Scene, h: Handle) -> Vec<glam::DVec3> {
    use crate::scene::cache::block_cache::{expand_insert, InsertDraw};
    use crate::scene::view::render::InheritStyle;
    let doc = &scene.session.document;
    let EntityType::Insert(ins) = doc.get_entity(h).unwrap() else {
        unreachable!()
    };
    let cache = scene.block_cache_arc_for(None, true, None);
    let style = InheritStyle {
        color: [1.0; 4],
        pat_len: 0.0,
        pat: [0.0; 8],
        lw_px: 1.0,
        off: false,
    };
    let wires = expand_insert(
        doc,
        &cache,
        ins,
        h,
        &InsertDraw::new(
            crate::scene::convert::tess::BlockObjectStyle {
                color: [1.0; 4],
                aci: 0,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                layer: style,
                layer_aci: 0,
                layer_plottable: true,
            },
            [0.0; 4],
        ),
    )
    .unwrap();
    wires
        .iter()
        .flat_map(|w| (0..w.points.len()).map(move |i| w.point_world(i, 1.0)))
        .filter(|p| p.is_finite())
        .collect()
}

fn fill_vertices(scene: &crate::scene::Scene, h: Handle) -> Vec<glam::DVec3> {
    let models = scene.insert_hatches_for_click();
    let fill = &models[&h][0];
    let [x, y] = fill.world_origin;
    fill.boundary
        .iter()
        .filter(|p| p[0].is_finite())
        .map(|p| glam::DVec3::new(x + p[0] as f64, y + p[1] as f64, 0.0))
        .collect()
}

#[test]
fn refedit_rotated_insert_has_the_same_endpoints_in_both_frames() {
    use crate::entities::transform::EntityTransform;
    for (x, y) in [(2.0, 1.0), (1.0, 2.0), (-2.0, 1.0), (1.0, -2.0)] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let corner = Vector3::new(1.0, 2.0, 0.0);
        let edges = [Vector3::UNIT_X, Vector3::UNIT_Y]
            .map(|d| EntityType::Line(Line::from_points(corner, corner + d)));
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            [(1.0, 2.0), (2.0, 2.0), (1.0, 3.0)]
                .map(|(x, y)| Vector2::new(x, y))
                .to_vec(),
            true,
        )));
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.paths.push(path);
        let mut entities = edges.to_vec();
        entities.push(EntityType::Hatch(Box::new(hatch)));
        scene.define_block_raw("Mark", corner, entities);
        let child = Insert::new("Mark", Vector3::new(10.0, 6.0, 0.0))
            .with_rotation(0.61)
            .with_scale(0.8, 1.7, 1.0);
        scene.define_block_raw(
            "Bridge",
            Vector3::ZERO,
            vec![EntityType::Insert(Box::new(child))],
        );
        let parent = Insert::new("Bridge", Vector3::new(25.0, 40.0, 0.0))
            .with_scale(x, y, 1.0)
            .with_rotation(0.3);
        let top = scene.add_entity(EntityType::Insert(Box::new(parent)));
        let original = block_vertices(scene, top);
        assert!(original.len() >= 3, "{original:?}");
        let fill = fill_vertices(scene, top);
        assert!(fill.len() >= 3);
        app.begin_refedit(i, &top.value().to_string());
        let h = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles[0];
        let scene = &mut app.tabs[i].scene;
        let check = |scene: &crate::scene::Scene, handle, offset: glam::DVec3| {
            for (reference, vertices) in [
                (&original, block_vertices(scene, handle)),
                (&fill, fill_vertices(scene, handle)),
            ] {
                for p in reference {
                    assert!(
                        vertices.iter().any(|q| q.distance(*p + offset) < 1e-5),
                        "{p:?} {vertices:?}"
                    );
                }
            }
        };
        check(scene, h, glam::DVec3::ZERO);
        let delta = glam::DVec3::new(2.0, -3.0, 0.0);
        scene.transform_entities(&[h], &EntityTransform::Translate(delta));
        check(scene, h, delta);
        app.close_refedit(i, true);
        check(&app.tabs[i].scene, top, delta);
    }
}
