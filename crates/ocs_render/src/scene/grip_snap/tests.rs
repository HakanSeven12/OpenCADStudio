use super::*;
use crate::scene::model::instance_model::stub_wire;
use document::entities::{Insert, Line, Viewport};
use document::types::Vector3;
use glam::{DVec3, Mat4};

fn fixture() -> (Scene, Handle, Handle) {
    let mut scene = Scene::new();
    let mut layer = document::tables::Layer::new("Detail");
    layer.handle = scene.session.document.allocate_handle();
    let hidden = layer.handle;
    scene.session.document.layers.add(layer).unwrap();
    let mut line = Line::from_coords(0., 0., 0., 1., 0., 0.);
    line.common.layer = "Detail".into();
    scene
        .define_block_from_owned_entities(
            vec![
                EntityType::Line(line),
                EntityType::Arc(document::entities::Arc::from_center_radius_angles(
                    Vector3::new(0., 10., 0.),
                    8.,
                    0.,
                    0.4,
                )),
            ],
            "PART",
            DVec3::ZERO,
        )
        .unwrap();
    let mut entries: Vec<_> = (0..Scene::INTERACTION_INDEX_MIN_WIRES)
        .map(|k| {
            let y = 100. + k as f64;
            EntityType::Line(Line::from_coords(0., y, 0., 1., y, 0.))
        })
        .collect();
    for x in [0., 1000.] {
        entries.push(EntityType::Insert(Box::new(Insert::new(
            "PART",
            Vector3::new(x, 0., 0.),
        ))));
    }
    scene
        .define_block_from_owned_entities(entries, "PARENT", DVec3::ZERO)
        .unwrap();
    for record in scene.session.document.block_records.iter_mut() {
        if record.name == "PART" || record.name == "PARENT" {
            record.flags.is_xref = true;
            record.xref_path = format!("{}.dwg", record.name);
        }
    }
    scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "PARENT",
        Vector3::new(5000., 0., 0.),
    ))));
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".to_string());
    let mut vp = Viewport::new();
    vp.center = Vector3::ZERO;
    vp.width = 40.;
    vp.height = 40.;
    vp.view_target = Vector3::new(5000., 0., 0.);
    vp.view_height = 4.;
    let view = scene.add_entity(EntityType::Viewport(Box::new(vp)));
    scene.session.active_viewport = Some(view);
    (scene, view, hidden)
}

fn screen() -> iced::Rectangle {
    iced::Rectangle::with_size(iced::Size::new(800., 800.))
}

fn local(scene: &Scene, view: Handle, point: DVec3) -> InteractionCandidates {
    assert_eq!(scene.session.active_viewport, Some(view));
    scene.grip_snap_candidates_near(&mut None, point, Mat4::IDENTITY, DVec3::ZERO, screen(), 8.)
}

fn has(c: &InteractionCandidates, pt: DVec3) -> bool {
    c.iter().any(|w| {
        w.key_vertices
            .iter()
            .any(|v| DVec3::from_array(*v).distance(pt) < 1e-6)
            || w.snap_pts.iter().any(|(v, _)| v.distance(pt) < 1e-6)
    })
}

#[test]
fn grip_uses_the_same_geometry_as_the_displayed_viewport() {
    let (scene, view, _) = fixture();
    let full = scene.model_wires_for_viewport_arc(view, screen().height);
    for target in [DVec3::new(5000., 0., 0.), DVec3::new(6000., 0., 0.)] {
        assert!(has(&local(&scene, view, target), target));
    }
    let next = scene.model_wires_for_viewport_arc(view, screen().height);
    assert!(Arc::ptr_eq(&full.wires, &next.wires));
}

#[test]
fn grip_query_outside_a_picture_does_not_rebuild_invisible_lines() {
    use document::entities::{table::Table, Dimension, DimensionLinear};
    let (mut scene, view, _) = fixture();
    scene.session.active_viewport = None;
    scene.set_current_layout("Model".into());

    // Both definitions would put a corner at (150, 50). Their stored
    // pictures end at x = 110, well outside that snap aperture.
    for name in ["*D1", "*T1"] {
        scene.define_block_raw(
            name,
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_coords(
                10., 0., 0., 110., 0., 0.,
            ))],
        );
    }
    let mut dim = DimensionLinear::new(Vector3::ZERO, Vector3::new(150., 0., 0.));
    dim.definition_point = Vector3::new(0., 50., 0.);
    dim.base.block_name = "*D1".into();
    dim.base.actual_measurement = 100.;
    scene.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim))));
    let mut table = Table::new(Vector3::new(0., 50., 0.), 1, 1);
    table.columns[0].width = 150.;
    table.rows[0].height = 10.;
    table.block_name = "*T1".into();
    table.block_record_handle = Some(
        scene
            .session
            .document
            .block_records
            .get("*T1")
            .unwrap()
            .handle,
    );
    scene.add_entity(EntityType::Table(Box::new(table)));

    scene.set_current_layout("Sheet".into());
    scene.session.active_viewport = Some(view);
    let absent = DVec3::new(150., 50., 0.);
    assert!(!has(&local(&scene, view, absent), absent));
    for y in [0., 50.] {
        let drawn = DVec3::new(110., y, 0.);
        assert!(has(&local(&scene, view, drawn), drawn));
    }
}

#[test]
fn a_frozen_member_is_not_a_grip_candidate() {
    let (mut scene, view, hidden) = fixture();
    let target = DVec3::new(6000., 0., 0.);
    assert!(has(&local(&scene, view, target), target));
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(view) else {
        unreachable!()
    };
    vp.frozen_layers = vec![hidden];
    assert!(!has(&local(&scene, view, target), target));
    assert!(Scene::grip_rects(target, Mat4::from_rotation_x(0.5), screen(), 8., 12.).is_none());
}

#[test]
fn arc_centre_outside_the_visible_stroke_stays_available() {
    let (scene, view, _) = fixture();
    let center = DVec3::new(5000., 10., 0.);
    let local = local(&scene, view, center);
    let full = scene.model_wires_for_viewport_arc(view, 800.);
    let reference =
        scene.interaction_candidates_near(full, center, Mat4::IDENTITY, DVec3::ZERO, screen(), 8.);
    assert!(has(&reference, center));
    assert!(has(&local, center));
}

#[test]
fn grip_snap_rechecks_added_geometry() {
    let (mut scene, view, _) = fixture();
    let target = DVec3::new(6000., 0.1, 0.);
    assert!(!has(&local(&scene, view, target), target));
    scene.add_entity(EntityType::Line(Line::from_coords(
        target.x,
        target.y,
        0.,
        target.x + 1.,
        target.y,
        0.,
    )));
    assert!(has(&local(&scene, view, target), target));
    assert!(scene.retained_view_bytes() > 0);
    scene.discard_views_beside_model();
}

#[test]
fn first_sheet_grip_builds_definitions_only_when_the_sheet_uses_them() {
    let (mut scene, _, _) = fixture();
    scene.session.active_viewport = None;
    scene.add_entity(EntityType::Line(Line::from_coords(3., 1., 0., 4., 1., 0.)));
    scene.caches.block_defn_cache.borrow_mut().clear();
    let near = |scene: &Scene, point| {
        scene.grip_snap_candidates_near(&mut None, point, Mat4::IDENTITY, DVec3::ZERO, screen(), 8.)
    };
    let endpoint = DVec3::new(4., 1., 0.);
    assert!(has(&near(&scene, endpoint), endpoint));
    assert!(scene.caches.block_defn_cache.borrow().is_empty());

    scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "PART",
        Vector3::new(7., 1., 0.),
    ))));
    let inserted = DVec3::new(8., 1., 0.);
    assert!(has(&near(&scene, inserted), inserted));
    assert!(!scene.caches.block_defn_cache.borrow().is_empty());
}

fn segment(name: &str, x: f32) -> WireModel {
    let mut wire = WireModel::solid(
        name.to_owned(),
        vec![[x, -0.5, 0.0], [x, 0.5, 0.0]],
        [1.0; 4],
        false,
    );
    wire.aabb = [x, -0.5, x, 0.5];
    wire
}

#[test]
fn grip_snap_follows_the_cursor_across_points_stored_as_rows() {
    use document::entities::{Line, Point};
    use document::types::Vector3;
    use document::EntityType;

    let mut scene = Scene::new();
    scene.add_entities(
        (0..Scene::INTERACTION_INDEX_MIN_WIRES)
            .map(|n| {
                let y = 10.0 + n as f64;
                EntityType::Line(Line::from_coords(0.0, y, 0.0, 1.0, y, 0.0))
            })
            .collect(),
    );
    let handles = [0.0, 0.5].map(|x| {
        let mut point = Point::new();
        point.location = Vector3::new(x, 0.0, 0.0);
        scene.add_entity(EntityType::Point(point))
    });
    let source = scene.whole_hit_test_wires();
    assert!(source.wires.len() >= Scene::INTERACTION_INDEX_MIN_WIRES);
    assert_eq!(source.points.len(), 2);
    let mut cache = None;
    for (x, expected) in [0.0, 0.5].into_iter().zip(handles) {
        let hits = scene.grip_snap_candidates_near(
            &mut cache,
            DVec3::new(x, 0.0, 0.0),
            Mat4::IDENTITY,
            DVec3::ZERO,
            iced::Rectangle::with_size(iced::Size::new(400.0, 300.0)),
            10.0,
        );
        // Before the wire index is ready the broad phase may return
        // ordinary lines too. The point table already filters its rows.
        let found_points: Vec<_> = hits
            .iter()
            .filter_map(|wire| Scene::handle_from_wire_name(&wire.name))
            .filter(|handle| source.points.contains(handle))
            .collect();
        assert_eq!(found_points, [expected]);
    }
}

#[test]
fn grip_snap_reuses_the_region_but_requeries_the_aperture_and_preserves_snap_budgets() {
    let scene = Scene::new();
    let mut stub = stub_wire(
        Arc::new(vec![
            segment("1", 0.0),
            segment("2", 0.5),
            segment("3", 3.0),
        ]),
        [0.0, -0.5, 3.0, 0.5],
        [0.0; 3],
        0.0,
    );
    stub.name = "4".into();
    let mut source = vec![stub, segment("5", 0.0)];
    source.resize_with(Scene::INTERACTION_INDEX_MIN_WIRES, WireModel::default);
    let source = Arc::new(source);
    let mut cache = None;
    let mut query = |x: f64| {
        let mut drawing = scene.resident_grip_snap_xy(
            &mut cache,
            Arc::clone(&source),
            [x - 0.08, -0.08, x + 0.08, 0.08],
            [x - 1., -1., x + 1., 1.],
        );
        drawing.exclude_wires(|w| w.name.as_str() == "5");
        assert_eq!(drawing.len(), 1);
        // Indexed primitives would opt this unindexed drawing into a
        // different pairwise intersection solver during the drag.
        assert!(drawing.segments().is_none());
        assert_eq!(drawing.iter().next().unwrap().name.as_str(), "4");
        assert_eq!(drawing.iter().next().unwrap().point_world(0, 2.).x, x);
        drawing.snapshot_arc().unwrap()
    };
    let first = query(0.);
    assert!(Arc::ptr_eq(&first, &query(0.)));
    assert!(Arc::ptr_eq(&first, &query(0.5)));
    assert!(!Arc::ptr_eq(&first, &query(3.)));
    let cached = cache.unwrap();
    let epoch = scene.epochs.geometry_epoch;
    let block_epoch = scene.epochs.block_epoch;
    assert!(!cached.covers(&source, epoch + 1, block_epoch, cached.area));
    assert!(!cached.covers(&source, epoch, block_epoch + 1, cached.area));
    assert!(!cached.covers(&Arc::new(Vec::new()), epoch, block_epoch, cached.area));
}

#[test]
fn dense_neighbourhood_rechecks_the_exact_query_without_retaining_the_expansion() {
    let scene = Scene::new();
    let mut leaves = vec![segment("1", 0.0)];
    leaves.resize_with(Scene::INTERACTION_INDEX_MIN_WIRES + 1, || segment("2", 0.5));
    let mut stub = stub_wire(Arc::new(leaves), [0., -0.5, 0.5, 0.5], [0.; 3], 0.);
    stub.name = "4".into();
    let mut wires = vec![stub];
    wires.resize_with(Scene::INTERACTION_INDEX_MIN_WIRES, WireModel::default);
    let source = Arc::new(wires);
    let mut cache = None;
    for x in [0.0, 0.5] {
        let hits = scene.resident_grip_snap_xy(
            &mut cache,
            Arc::clone(&source),
            [x - 0.08, -0.08, x + 0.08, 0.08],
            [-1., -1., 1., 1.],
        );
        assert!(cache.as_ref().unwrap().expanded.is_none());
        assert_eq!(
            hits.len(),
            if x == 0.0 {
                1
            } else {
                Scene::INTERACTION_INDEX_MIN_WIRES
            }
        );
        assert!(hits.iter().all(|w| w.point_world(0, 2.).x == x));
    }
}

#[test]
fn nested_grip_expansion_stops_before_cloning_a_leaf_over_budget() {
    let area = [-1., -1., 1., 1.];
    let child = stub_wire(
        Arc::new(vec![segment("1", 0.); 256]),
        [-1., -1., 1., 1.],
        [0.; 3],
        0.,
    );
    let parent = stub_wire(Arc::new(vec![child; 16]), [-1., -1., 1., 1.], [0.; 3], 0.);
    let mut expanded = Vec::new();
    let mut visited = 0;
    let complete = crate::scene::model::instance_model::try_expand_stub_selected_into(
        &parent,
        Some(area),
        &|_, _| None,
        &mut expanded,
        &mut |_| {
            visited += 1;
            visited <= 3
        },
    );
    assert!(!complete);
    assert_eq!((visited, expanded.len()), (4, 3));
    let candidates = InteractionCandidates::all_near(Arc::new(vec![parent]), area);
    assert!(candidates.try_grip_neighbourhood(4096, 1).is_none());
    assert!(candidates.try_grip_neighbourhood(3, usize::MAX).is_none());
}

#[test]
fn changing_geometry_uses_only_the_current_grip_aperture() {
    let mut scene = Scene::new();
    let mut cache = None;
    for step in 0..3 {
        let x = step as f32 * 0.25;
        let mut wires = vec![stub_wire(
            Arc::new(vec![segment("1", x), segment("2", 0.8)]),
            [0., -0.5, 0.8, 0.5],
            [0.; 3],
            0.,
        )];
        wires.resize_with(Scene::INTERACTION_INDEX_MIN_WIRES, WireModel::default);
        let x = f64::from(x);
        let hits = scene.resident_grip_snap_xy(
            &mut cache,
            Arc::new(wires),
            [x - 0.08, -0.08, x + 0.08, 0.08],
            [-1., -1., 1., 1.],
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits.iter().next().unwrap().point_world(0, 2.).x, x);
        assert_eq!(cache.as_ref().unwrap().expanded.is_some(), step == 0);
        scene.epochs.geometry_epoch += 1;
    }
}
