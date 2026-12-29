//! Sheets that show the same model draw it from the same walks: a switch to
//! another sheet does not walk the model's block references again for fills
//! the sheet it leaves already found.

use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge, Viewport};
use document::types::{Color, Vector2, Vector3};
use document::{EntityType, Handle};
use std::sync::Arc;

use crate::scene::base_walk_tests::{add_layer, frame};
use crate::scene::Scene;

fn model_set(scene: &Scene, all_visible: bool) -> crate::scene::WireSet {
    let mut spec = scene.view_spec(scene.model_space_block_handle(), None, None, None, None);
    spec.all_visible = all_visible;
    scene.resident_wires_for(&spec)
}

fn add_line(scene: &mut Scene) -> Handle {
    scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(1_000_000., 0., 0.),
        Vector3::new(1_000_010., 0., 0.),
    )))
}

#[test]
fn independently_built_views_share_the_line_geometry_and_charge_it_once() {
    let mut scene = Scene::new();
    let layer = scene.session.document.layers.get_mut("0").unwrap();
    layer.flags.locked = true;
    layer.color = Color::Index(1);
    scene.display_settings.display_options.layer_lock = 50;
    add_line(&mut scene);
    scene.view_state.bg_color = [0., 0., 0., 1.];
    let a = model_set(&scene, true);
    scene.tessellation.resident_tess_memo.borrow_mut().clear();
    scene.view_state.bg_color = [1.; 4];
    let b = model_set(&scene, true);
    assert!(!Arc::ptr_eq(&a.wires, &b.wires));
    assert_eq!(a.wires.len(), 1);
    assert_eq!(b.wires.len(), 1);
    assert_ne!(a.wires[0].color, b.wires[0].color);
    let geometry = &a.wires[0].geom;
    assert!(Arc::ptr_eq(geometry, &b.wires[0].geom));
    let sets = scene.tessellation.resident_wire_sets.borrow();
    // The local readers of both sets do not count as extra savings.
    assert_eq!(
        Scene::shared_wire_bytes(&sets, usize::MAX),
        geometry.estimated_bytes()
    );
}

#[test]
fn a_frozen_layer_stays_out_of_the_view_that_shares_the_remaining_line() {
    let mut scene = Scene::new();
    let hidden = add_layer(&mut scene, "HIDE");
    let mut line = document::entities::Line::from_points(Vector3::ZERO, Vector3::new(1., 0., 0.));
    line.common.layer = "HIDE".into();
    scene.add_entity(EntityType::Line(line));
    let visible = add_line(&mut scene);
    let model = model_set(&scene, true);
    assert_eq!(model.wires.len(), 2);
    let frozen = [hidden].into_iter().collect();
    let block = scene.model_space_block_handle();
    let spec = scene.view_spec(block, None, None, Some(&frozen), None);
    let filtered = scene.resident_wires_for(&spec);
    assert_eq!(filtered.wires.len(), 1);
    let kept = &filtered.wires[0];
    assert_eq!(Scene::handle_from_wire_name(&kept.name), Some(visible));
    assert!(model.wires.iter().any(|w| Arc::ptr_eq(&w.geom, &kept.geom)));
    assert!(Arc::ptr_eq(&model.wires, &model_set(&scene, true).wires));
}

#[test]
fn reclaiming_the_pick_index_can_leave_a_filtered_view_in_budget() {
    use crate::scene::pick::interaction_index::InteractionIndex;

    let mut scene = Scene::new();
    let frozen = [add_layer(&mut scene, "OTHER")].into_iter().collect();
    add_line(&mut scene);
    let model = model_set(&scene, true);
    let block = scene.model_space_block_handle();
    let spec = scene.view_spec(block, None, None, Some(&frozen), None);
    let filtered = scene.resident_wires_for(&spec);
    let budget = scene.idle_view_bytes_beside_model();
    assert!(budget > 0);
    let index = Arc::new(InteractionIndex::build(&model.wires));
    scene.cache_interaction_index(scene.epochs.geometry_epoch, model.wires, index);
    let idle = scene.idle_view_bytes_beside_model();
    assert!(idle > budget);
    scene.trim_idle_views(idle, budget);
    assert_eq!(scene.idle_view_bytes_beside_model(), budget);
    assert!(scene.is_resident_wire_set(&filtered.wires));

    // When the view alone no longer fits, it must still be evicted.
    scene.trim_idle_views(budget, budget - 1);
    assert!(!scene.is_resident_wire_set(&filtered.wires));
}

#[test]
fn matching_handles_and_high_coordinates_do_not_hide_an_edit() {
    let mut scene = Scene::new();
    let line = add_line(&mut scene);
    let a = model_set(&scene, true);
    let Some(EntityType::Line(entity)) = scene.session.document.get_entity_mut(line) else {
        unreachable!()
    };
    entity.end.x += 0.001;
    scene.bump_entities(&[(line, crate::scene::ChangeKind::Modified)]);
    let b = model_set(&scene, false);
    assert_eq!(a.wires[0].points[1], b.wires[0].points[1]);
    assert!(!Arc::ptr_eq(&a.wires[0].geom, &b.wires[0].geom));
    assert_ne!(a.wires[0].points_low.get(1), b.wires[0].points_low.get(1));
}

#[test]
fn a_model_view_survives_more_camera_moves_than_the_journal_can_hold() {
    let mut scene = Scene::new();
    add_line(&mut scene);
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    let mut vp = Viewport::new();
    vp.width = 120.;
    vp.height = 80.;
    vp.view_height = 40.;
    let viewport = scene.add_entity(EntityType::Viewport(Box::new(vp)));
    scene.set_current_layout("Model".into());
    let initial = model_set(&scene, true);
    let start = scene.epochs.geometry_epoch;
    scene.set_current_layout("Sheet".into());
    scene.session.active_viewport = Some(viewport);
    let bounds = iced::Rectangle::with_size(iced::Size::new(800., 600.));
    for _ in 0..=super::GEOMETRY_JOURNAL_CAP {
        scene.pan_active_viewport(1., -1., bounds);
    }
    assert!(scene.replay_since(start).is_none());
    scene.set_current_layout("Model".into());
    assert!(Arc::ptr_eq(&initial.wires, &model_set(&scene, true).wires));

    // A real change followed by camera input must still rebuild the model.
    add_line(&mut scene);
    scene.set_current_layout("Sheet".into());
    scene.session.active_viewport = Some(viewport);
    scene.zoom_active_viewport(1., None);
    scene.set_current_layout("Model".into());
    assert_eq!(model_set(&scene, true).wires.len(), 2);
}

fn square(x: f64) -> EntityType {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[x, 0.0], [x + 1.0, 0.0], [x + 1.0, 1.0], [x, 1.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    EntityType::Hatch(Box::new(hatch))
}

/// Three references to a block holding a fill, and two sheets, each with one
/// viewport on them that freezes nothing.
fn two_sheets() -> (Scene, Vec<Handle>) {
    let mut scene = Scene::new();
    add_layer(&mut scene, "TREES");
    scene.define_block_raw("TREE", Vector3::ZERO, vec![square(0.0)]);
    let trees = (0..3)
        .map(|index| {
            let mut insert = Insert::new("TREE", Vector3::new(10.0 * f64::from(index), 0.0, 0.0));
            insert.common.layer = "TREES".to_string();
            scene.add_entity(EntityType::Insert(Box::new(insert)))
        })
        .collect();
    for name in ["A", "B"] {
        scene.session.document.add_layout(name).expect("unique layout");
        scene.set_current_layout(name.to_string());
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(50.0, 0.0, 0.0);
        viewport.width = 60.0;
        viewport.height = 30.0;
        viewport.view_target = Vector3::new(10.0, 0.0, 0.0);
        viewport.view_height = 30.0;
        viewport.custom_scale = 1.0;
        scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    }
    (scene, trees)
}

/// The walks the fill memo holds that found the references' fills.
fn walks_holding(scene: &Scene, trees: &[Handle]) -> usize {
    scene
        .memos
        .instanced_fills
        .borrow()
        .values()
        .filter(|walk| walk.fills.iter().any(|(host, _)| trees.contains(host)))
        .count()
}

#[test]
fn a_second_sheet_draws_the_model_fills_the_first_one_walked() {
    let (mut scene, trees) = two_sheets();
    scene.set_current_layout("A".to_string());
    let _ = frame(&scene);
    assert_eq!(walks_holding(&scene, &trees), 1, "sheet A walks the model's fills");
    scene.set_current_layout("B".to_string());
    let _ = frame(&scene);
    assert_eq!(
        walks_holding(&scene, &trees),
        1,
        "sheet B draws the same model, with nothing frozen: it reuses that walk"
    );
}

/// The model's sets drawn whole, by key, with the wires each holds.
fn model_bases(scene: &Scene) -> Vec<(u64, usize)> {
    let model = scene.model_space_block_handle();
    let mut bases: Vec<(u64, usize)> = scene
        .tessellation
        .resident_wire_sets
        .borrow()
        .iter()
        .filter(|(_, set)| set.unfiltered && set.block == model)
        .map(|(key, set)| (*key, std::sync::Arc::as_ptr(&set.wires) as usize))
        .collect();
    bases.sort_unstable();
    bases
}

#[test]
fn a_layout_switch_over_the_budget_keeps_the_model_every_sheet_draws() {
    let (mut scene, trees) = two_sheets();
    scene.set_current_layout("A".to_string());
    let _ = frame(&scene);
    let bases = model_bases(&scene);
    assert!(!bases.is_empty(), "the viewport draws the model from its base");
    assert!(
        scene.tessellation.resident_wire_sets.borrow().len() > bases.len(),
        "the sheet's own set beside it"
    );
    assert!(
        scene.idle_view_bytes_beside_model() < scene.retained_view_bytes_shared_once(),
        "the model is not counted as idle"
    );
    // What a switch past the budget does.
    scene.discard_views_beside_model();
    assert_eq!(model_bases(&scene), bases, "the model's sets stay as they were");
    assert_eq!(
        scene.tessellation.resident_wire_sets.borrow().len(),
        bases.len(),
        "the sheet's own set goes"
    );
    assert_eq!(walks_holding(&scene, &trees), 1, "the model's fills stay");
    scene.set_current_layout("B".to_string());
    let _ = frame(&scene);
    assert_eq!(model_bases(&scene), bases, "sheet B draws the model from them");
    assert_eq!(walks_holding(&scene, &trees), 1);
}

#[test]
fn model_and_a_sheet_share_the_block_cache_when_no_block_is_annotative() {
    // Model shows every annotative object by default, a sheet does not: the
    // block definitions differ in that only through annotative members.
    let (scene, _) = two_sheets();
    let model = scene.block_cache_arc_for(None, true, None);
    let sheet = scene.block_cache_arc_for(None, false, None);
    assert!(
        std::sync::Arc::ptr_eq(&model, &sheet),
        "the trees draw alike with every annotative object shown or not"
    );
}

/// What an open leaves when it drew the sheets on a worker: the worker's
/// tessellation memo parked, and none live.
fn park_live_memo(scene: &Scene) {
    let t = &scene.tessellation;
    let memo = std::mem::take(&mut *t.resident_tess_memo.borrow_mut());
    assert!(!memo.is_empty(), "the sheet's build memoized the model");
    let backing = std::mem::take(&mut *t.resident_memo_backing.borrow_mut());
    let parts = t.resident_tess_guard_parts.take().expect("the sheet's build left its guard");
    let backing_gen = crate::scene::backing_gen(&t.resident_wire_sets.borrow(), &backing);
    *t.parked_resident_memo.borrow_mut() = Some(Box::new(crate::scene::ParkedMemo {
        memo,
        backing,
        backing_gen,
        parts,
        atlas: t.resident_tess_atlas.get(),
        complex_lt: t.resident_tess_complex_lt.get(),
        epoch: scene.epochs.geometry_epoch,
        drops: t.resident_memo_drops.get(),
    }));
}

#[test]
fn model_draws_its_lines_from_the_memo_an_open_parked_for_the_sheets() {
    let (mut scene, _) = two_sheets();
    scene.set_current_layout("Model".to_string());
    let line = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 5.0, 0.0),
        Vector3::new(30.0, 5.0, 0.0),
    )));
    scene.set_current_layout("A".to_string());
    let _ = frame(&scene);
    park_live_memo(&scene);
    scene.set_current_layout("Model".to_string());
    let _ = frame(&scene);
    let sets = scene.tessellation.resident_wire_sets.borrow();
    let geoms: Vec<_> = sets
        .values()
        .flat_map(|set| set.wires.iter())
        .filter(|wire| Scene::handle_from_wire_name(&wire.name) == Some(line))
        .map(|wire| std::sync::Arc::as_ptr(&wire.geom) as usize)
        .collect();
    assert!(geoms.len() >= 2, "the viewport's base and the Model view both draw the line");
    assert!(
        geoms.iter().all(|geom| *geom == geoms[0]),
        "Model tessellated the line again instead of taking the parked memo"
    );
}
