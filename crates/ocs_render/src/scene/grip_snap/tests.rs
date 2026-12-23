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
        entries.push(EntityType::Insert(Insert::new(
            "PART",
            Vector3::new(x, 0., 0.),
        )));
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
    scene.add_entity(EntityType::Insert(Insert::new(
        "PARENT",
        Vector3::new(5000., 0., 0.),
    )));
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
    scene
        .cold_grip_snap(view, point, Mat4::IDENTITY, screen(), 8., &[])
        .expect("cold viewport")
}

fn has(c: &InteractionCandidates, pt: DVec3) -> bool {
    c.iter().any(|w| {
        w.key_vertices
            .iter()
            .any(|v| DVec3::from_array(*v).distance(pt) < 1e-6)
            || w.snap_pts.iter().any(|(v, _)| v.distance(pt) < 1e-6)
    })
}

fn model_with_viewport() -> (Scene, Handle, Handle) {
    let (mut scene, view, layer) = fixture();
    scene.session.active_viewport = None;
    scene.set_current_layout("Model".into());
    scene.view_state.bg_color = [0., 0., 0., 1.];
    scene.view_state.paper_bg_color = [1.; 4];
    scene.display_settings.display_options.xref = 70;
    assert!(scene.sets_follow_background());
    (scene, view, layer)
}

#[test]
fn first_grip_borrows_model_definitions_without_publishing_them_for_display() {
    let (mut scene, view, layer) = model_with_viewport();
    let model = scene.block_cache_arc_for(None, true, None);
    scene.set_current_layout("Sheet".into());
    scene.session.active_viewport = Some(view);
    let source = scene.block_cache_for_use(None, false, Some(view), true);
    assert!(Arc::ptr_eq(&source, &model));
    let target = DVec3::new(6000., 0., 0.);
    assert!(has(&local(&scene, view, target), target));
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(view) else {
        unreachable!()
    };
    vp.frozen_layers = vec![layer];
    assert!(!has(&local(&scene, view, target), target));
    assert_eq!(scene.caches.block_defn_cache.borrow().len(), 1);
    let display = scene.block_cache_arc_for(None, false, Some(view));
    assert!(!Arc::ptr_eq(&display, &model));
    assert!(Arc::ptr_eq(
        &scene.block_cache_for_use(None, false, Some(view), true),
        &display
    ));
}

#[test]
fn viewport_overrides_and_block_edits_prevent_reusing_the_old_definition() {
    use document::objects::{KnownXRecordKind, XRecordValue};
    let (mut scene, view, layer) = model_with_viewport();
    scene.session.document.set_layer_viewport_override(
        layer,
        KnownXRecordKind::LayerViewportColorOverride,
        view,
        XRecordValue::Int32(
            crate::scene::view::render::pack_layer_override_color(
                &document::types::Color::from_index(1),
            )
            .unwrap(),
        ),
    );
    let model = scene.block_cache_arc_for(None, true, None);
    scene.set_current_layout("Sheet".into());
    scene.session.active_viewport = Some(view);
    let styled = scene.block_cache_for_use(None, false, Some(view), true);
    assert_ne!(model.defn_ptr("PART"), styled.defn_ptr("PART"));
    scene.bump_geometry();
    let fresh = scene.block_cache_for_use(None, false, None, true);
    assert_ne!(model.defn_ptr("PART"), fresh.defn_ptr("PART"));
}

#[test]
fn grip_rebuilds_only_annotative_definitions_for_the_sheet_scale() {
    use crate::scene::annotative::{create_annotation_context, ensure_scale_object};
    use document::objects::Scale;
    let (mut scene, view, _) = model_with_viewport();
    let mut label = document::entities::Text::new();
    label.value = "detail".into();
    scene.define_block_raw("LABEL", Vector3::ZERO, vec![EntityType::Text(label)]);
    scene.add_entity(EntityType::Insert(Insert::new("LABEL", Vector3::ZERO)));
    let doc = &mut scene.session.document;
    let owner = doc.block_records.get("LABEL").unwrap().entity_handles[0];
    let one = ensure_scale_object(doc, &Scale::new("1:1", 1., 1.));
    let fifty = ensure_scale_object(doc, &Scale::new("1:50", 1., 50.));
    assert!(create_annotation_context(doc, owner, one));
    scene.bump_geometry();
    let model = scene.block_cache_arc_for(Some(one), true, None);
    assert!(!model.defn("LABEL").unwrap().subs.is_empty());
    scene.set_current_layout("Sheet".into());
    scene.session.active_viewport = Some(view);
    let source = scene.block_cache_for_use(Some(fifty), false, Some(view), true);
    assert_eq!(model.defn_ptr("PART"), source.defn_ptr("PART"));
    assert!(source.defn("LABEL").unwrap().subs.is_empty());
    assert!(!model.defn("LABEL").unwrap().subs.is_empty());
    // Moving out of one snap window must not retessellate the same labels.
    let next = scene.block_cache_for_use(Some(fifty), false, Some(view), true);
    assert!(Arc::ptr_eq(&source, &next));
    assert_ne!(source.defn_ptr("LABEL"), model.defn_ptr("LABEL"));
    let display = scene.block_cache_arc_for(Some(fifty), false, Some(view));
    assert!(display.defn("LABEL").unwrap().subs.is_empty());
    assert!(!Arc::ptr_eq(&display, &source));
    scene.set_current_layout("Model".into());
    scene.session.active_viewport = None;
    assert!(Arc::ptr_eq(
        &scene.block_cache_arc_for(Some(one), true, None),
        &model
    ));
    assert!(Arc::ptr_eq(
        &scene.block_cache_arc_for(Some(fifty), false, None),
        &source
    ));
}

fn check_sparse_annotation_grip(reveal: bool) {
    use crate::scene::annotative::{create_annotation_context, ensure_scale_object};
    use crate::scene::cache::block_cache::{BlockDefn, LocalSub};
    use document::objects::Scale;

    let (mut scene, view, _) = model_with_viewport();
    let mut entities: Vec<_> = (0..4101)
        .map(|k| EntityType::Line(Line::from_coords(k as f64, 0., 0., k as f64, 1., 0.)))
        .collect();
    for i in [0, 2047, 4100] {
        let mut label = document::entities::Text::new();
        label.value = "detail".into();
        entities[i] = EntityType::Text(label);
    }
    entities[1024] = EntityType::Insert(Insert::new("PART", Vector3::ZERO));
    scene.define_block_raw("REFERENCE", Vector3::ZERO, entities);
    scene.add_entity(EntityType::Insert(Insert::new("REFERENCE", Vector3::ZERO)));
    let doc = &mut scene.session.document;
    let handles = doc
        .block_records
        .get("REFERENCE")
        .unwrap()
        .entity_handles
        .clone();
    let one = ensure_scale_object(doc, &Scale::new("1:1", 1., 1.));
    let fifty = ensure_scale_object(doc, &Scale::new("1:50", 1., 50.));
    for i in [0, 2047, 4100] {
        assert!(create_annotation_context(doc, handles[i], one));
    }
    scene.bump_geometry();
    let (from, to) = if reveal { (fifty, one) } else { (one, fifty) };
    let model = scene.block_cache_arc_for(Some(from), false, None);
    scene.set_current_layout("Sheet".into());
    scene.session.active_viewport = Some(view);
    let snap = scene.block_cache_for_use(Some(to), false, Some(view), true);
    assert_eq!(scene.caches.block_defn_cache.borrow().len(), 1);
    let again = scene.block_cache_for_use(Some(to), false, Some(view), true);
    assert!(Arc::ptr_eq(&snap, &again));
    let display = scene.block_cache_arc_for(Some(to), false, Some(view));
    assert!(!Arc::ptr_eq(&snap, &display));

    fn geometry(defn: &BlockDefn) -> Vec<Vec<[f32; 3]>> {
        defn.members()
            .map(|sub| match sub {
                LocalSub::Wire(w) => w.points.clone(),
                LocalSub::Nested(n) => {
                    assert_eq!(n.block_name, "PART");
                    vec![]
                }
            })
            .collect()
    }
    let source = model.defn("REFERENCE").unwrap();
    let projected = snap.defn("REFERENCE").unwrap();
    let reference = display.defn("REFERENCE").unwrap();
    assert!(projected.subs.len() < 100);
    assert_ne!(source.members().count(), reference.members().count());
    assert_eq!(geometry(projected), geometry(reference));
    assert_eq!(projected.metrics.aabb_local, reference.metrics.aabb_local);
    scene.bump_geometry();
    let fresh = scene.block_cache_for_use(Some(to), false, Some(view), true);
    assert_ne!(fresh.defn_ptr("REFERENCE"), snap.defn_ptr("REFERENCE"));
}

#[test]
fn grip_reuses_large_reference_runs_and_hides_off_scale_members() {
    check_sparse_annotation_grip(false);
}

#[test]
fn grip_restores_previously_hidden_members_in_source_order() {
    check_sparse_annotation_grip(true);
}

#[test]
fn first_grip_move_finds_the_second_placement_without_populating_a_display_set() {
    let (scene, view, _) = fixture();
    let target = DVec3::new(6000., 0., 0.);
    let near = local(&scene, view, target);
    assert!(has(&near, target));
    let cached = scene
        .tessellation
        .grip_snap
        .borrow()
        .as_ref()
        .unwrap()
        .wires
        .clone();
    assert!(cached.len() < 100);
    assert!(scene.tessellation.resident_wire_sets.borrow().is_empty());
    let _ = local(&scene, view, target + DVec3::X * 0.01);
    assert!(Arc::ptr_eq(
        &cached,
        &scene
            .tessellation
            .grip_snap
            .borrow()
            .as_ref()
            .unwrap()
            .wires
    ));
    let first = DVec3::new(5000., 0., 0.);
    assert!(has(&local(&scene, view, first), first));
    assert!(!Arc::ptr_eq(
        &cached,
        &scene
            .tessellation
            .grip_snap
            .borrow()
            .as_ref()
            .unwrap()
            .wires
    ));
    let full = scene.model_wires_for_viewport_arc(view, 800.);
    for pt in [target, first] {
        let reference = scene.interaction_candidates_near(
            full.clone(),
            pt,
            Mat4::IDENTITY,
            DVec3::ZERO,
            screen(),
            8.,
        );
        assert!(has(&reference, pt));
    }
    assert!(scene
        .cold_grip_snap(view, target, Mat4::IDENTITY, screen(), 8., &[])
        .is_none());
}

#[test]
fn a_frozen_member_and_tilted_views_do_not_use_the_previous_candidates() {
    let (mut scene, view, hidden) = fixture();
    let target = DVec3::new(6000., 0., 0.);
    assert!(has(&local(&scene, view, target), target));
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(view) else {
        unreachable!()
    };
    vp.frozen_layers = vec![hidden];
    assert!(!has(&local(&scene, view, target), target));
    assert!(scene
        .cold_grip_snap(view, target, Mat4::from_rotation_x(0.5), screen(), 8., &[])
        .is_none());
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
fn grip_snap_rechecks_added_geometry_and_releases_idle_data() {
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
    assert!(scene.tessellation.grip_snap.borrow().is_none());
}

#[test]
fn first_sheet_grip_builds_definitions_only_when_the_sheet_uses_them() {
    let (mut scene, _, _) = fixture();
    scene.session.active_viewport = None;
    scene.add_entity(EntityType::Line(Line::from_coords(3., 1., 0., 4., 1., 0.)));
    scene.caches.block_defn_cache.borrow_mut().clear();
    let near = |scene: &Scene, point| {
        scene.grip_snap_candidates_near(
            &mut None,
            point,
            Mat4::IDENTITY,
            DVec3::ZERO,
            screen(),
            8.,
            &[],
        )
    };
    let endpoint = DVec3::new(4., 1., 0.);
    assert!(has(&near(&scene, endpoint), endpoint));
    assert!(scene.caches.block_defn_cache.borrow().is_empty());
    assert!(scene.tessellation.grip_snap.borrow().is_none());

    scene.add_entity(EntityType::Insert(Insert::new(
        "PART",
        Vector3::new(7., 1., 0.),
    )));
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
            &[],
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
fn switching_to_a_cold_viewport_drops_the_resident_grip_cache() {
    let (scene, view, _) = fixture();
    let stub = stub_wire(
        Arc::new(vec![segment("1", 0.)]),
        [0., -0.5, 0., 0.5],
        [0.; 3],
        0.,
    );
    let mut wires = vec![stub];
    wires.resize_with(Scene::INTERACTION_INDEX_MIN_WIRES, WireModel::default);
    let mut cache = None;
    let _ = scene.resident_grip_snap_xy(
        &mut cache,
        Arc::new(wires),
        [-0.1, -0.1, 0.1, 0.1],
        [-1., -1., 1., 1.],
    );
    assert!(cache.as_ref().unwrap().expanded.is_some());
    let target = DVec3::new(6000., 0., 0.);
    let snap = |cache: &mut Option<Box<GripSnapCache>>| {
        scene.grip_snap_candidates_near(
            cache,
            target,
            Mat4::IDENTITY,
            DVec3::ZERO,
            screen(),
            8.,
            &[],
        )
    };
    assert!(has(&snap(&mut cache), target));
    assert!(cache.is_none());
    assert!(scene.tessellation.resident_wire_sets.borrow().is_empty());
    let _full = scene.model_wires_for_viewport_arc(view, 800.);
    assert!(has(&snap(&mut cache), target));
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
