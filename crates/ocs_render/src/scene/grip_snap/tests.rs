use super::*;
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
        scene.grip_snap_candidates_near(point, Mat4::IDENTITY, DVec3::ZERO, screen(), 8., &[])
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
