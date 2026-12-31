//! Switching layers off one after another (LAYOFF picks) rebuilds only the
//! block definitions that hold objects on the switched layer, every time.

use std::sync::Arc;

use document::entities::{Insert, Line};
use document::tables::Layer;
use document::types::Vector3;
use document::EntityType;

use crate::scene::Scene;

fn line_on(layer: &str) -> EntityType {
    let mut line = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    line.common.layer = layer.to_string();
    EntityType::Line(line)
}

/// Blocks `AA` (a line on layer A) and `BB` (a line on layer B), each
/// inserted once in model space.
fn two_blocks() -> Scene {
    let mut scene = Scene::new();
    for name in ["A", "B"] {
        scene.session.document.layers.add(Layer::new(name)).unwrap();
    }
    for (block, layer) in [("AA", "A"), ("BB", "B")] {
        scene
            .define_block_from_owned_entities(vec![line_on(layer)], block, glam::DVec3::ZERO)
            .expect("the definition is created");
        scene.add_entity(EntityType::Insert(Box::new(Insert::new(block, Vector3::ZERO))));
    }
    scene
}

fn turn_off(scene: &mut Scene, layer: &str) {
    scene
        .session.document
        .layers
        .get_mut(layer)
        .expect("the layer exists")
        .turn_off();
    scene.invalidate_layer_visibility(&[layer.to_string()]);
}

fn block_cache(scene: &Scene) -> Arc<crate::scene::cache::block_cache::BlockCache> {
    scene.active_block_cache_arc()
}

/// Enough definitions on one layer to exercise the Model restore path.
fn shared_layer_scene() -> (Scene, document::Handle) {
    let mut scene = two_blocks();
    let mut line = document::Handle::NULL;
    for n in 0..64 {
        let name = format!("SHARED{n}");
        let members = scene
            .define_block_from_owned_entities(vec![line_on("A")], &name, glam::DVec3::ZERO)
            .unwrap();
        line = members[0];
        scene.add_entity(EntityType::Insert(Box::new(Insert::new(&name, Vector3::ZERO))));
    }
    (scene, line)
}

#[test]
fn empty_model_layer_round_trip_keeps_the_visible_definitions() {
    let (mut scene, _) = shared_layer_scene();
    let layer = ["A".to_string()];
    for _ in 0..2 {
        let shown = block_cache(&scene);
        scene.set_layers_visible(&layer, false);
        let hidden = block_cache(&scene);
        assert!(hidden.defn("SHARED63").unwrap().subs.is_empty());
        assert!(!hidden.defn("BB").unwrap().subs.is_empty());
        assert!(shown.retained_bytes_over(&hidden, 0) > 0);
        let saved = scene
            .caches
            .model_layer_restore
            .borrow()
            .as_ref()
            .unwrap()
            .saved();
        scene.set_layers_visible(&layer, true);
        let again = block_cache(&scene);
        assert_eq!(again.defn("SHARED63").unwrap().subs.len(), 1);
        assert_eq!(Arc::ptr_eq(&shown, &again), saved);
        assert!(scene.caches.model_layer_restore.borrow().is_none());
    }
}

#[test]
fn layer_restore_does_not_resurrect_a_block_edited_while_hidden() {
    let (mut scene, line) = shared_layer_scene();
    let layer = ["A".to_string()];
    let start = block_cache(&scene);
    scene.set_layers_visible(&layer, false);
    let _hidden = block_cache(&scene);
    let EntityType::Line(entity) = scene.session.document.get_entity_mut(line).unwrap() else {
        panic!("expected the block member")
    };
    entity.end = Vector3::new(77.0, 0.0, 0.0);
    scene.bump_geometry();
    assert!(scene.caches.model_layer_restore.borrow().is_none());
    scene.set_layers_visible(&layer, true);
    let edited = block_cache(&scene);
    assert!(!Arc::ptr_eq(&start, &edited));
    assert_eq!(edited.defn("SHARED63").unwrap().metrics.aabb_local[2], 77.0);
}

#[test]
fn layer_restore_respects_other_hides_eviction_and_freeze() {
    let (mut scene, _) = shared_layer_scene();
    let layer = ["A".to_string()];
    let start = block_cache(&scene);
    scene.set_layers_visible(&layer, false);
    let _hidden = block_cache(&scene);
    scene.set_layers_visible(&["B".into()], false);
    scene.set_layers_visible(&layer, true);
    let changed = block_cache(&scene);
    assert!(!Arc::ptr_eq(&start, &changed));
    assert!(changed.defn("BB").unwrap().subs.is_empty());
    assert!(!changed.defn("AA").unwrap().subs.is_empty());

    scene.set_layers_visible(&layer, false);
    let _hidden = block_cache(&scene);
    scene.caches.block_defn_cache.borrow_mut().clear();
    scene.set_layers_visible(&layer, true);
    assert!(scene.caches.block_defn_cache.borrow().is_empty());
    let _shown = block_cache(&scene);
    scene.set_layers_visible(&layer, false);
    let _hidden = block_cache(&scene);
    scene
        .session
        .document
        .layers
        .get_mut("A")
        .unwrap()
        .flags
        .frozen = true;
    scene.set_layers_visible(&layer, true);
    assert!(block_cache(&scene).defn("AA").unwrap().subs.is_empty());
}

#[test]
fn nested_layer_change_shares_parent_members_but_updates_bounds() {
    let mut scene = two_blocks();
    let mut members = vec![EntityType::Insert(Box::new(Insert::new("AA", Vector3::ZERO)))];
    for _ in 0..64 {
        let EntityType::Line(mut line) = line_on("B") else {
            unreachable!()
        };
        line.end.x = 0.25;
        members.push(EntityType::Line(line));
    }
    scene
        .define_block_from_owned_entities(members, "PARENT", glam::DVec3::ZERO)
        .unwrap();
    scene.add_entity(EntityType::Insert(Box::new(Insert::new("PARENT", Vector3::ZERO))));

    let shown = block_cache(&scene);
    let parent = shown.defn("PARENT").unwrap();
    assert_eq!(parent.metrics.aabb_local[2], 1.0);
    scene.set_layers_visible(&["A".into()], false);
    let hidden = block_cache(&scene);
    let updated = hidden.defn("PARENT").unwrap();
    assert!(!Arc::ptr_eq(parent, updated));
    assert!(Arc::ptr_eq(&parent.subs, &updated.subs));
    assert_eq!(updated.metrics.aabb_local[2], 0.25);
    assert_eq!(parent.metrics.aabb_local[2], 1.0);
    // Only the changed leaf and the parent metadata are extra storage.
    let members = std::mem::size_of_val(parent.subs.as_slice());
    assert!(shown.retained_bytes_over(&hidden, members) < members);

    scene.set_layers_visible(&["A".into()], true);
    let restored = block_cache(&scene);
    assert_eq!(restored.defn("PARENT").unwrap().metrics.aabb_local[2], 1.0);
    assert!(Arc::ptr_eq(
        &parent.subs,
        &restored.defn("PARENT").unwrap().subs
    ));

    // Switching the parent's own layer really does change its member list.
    scene.set_layers_visible(&["B".into()], false);
    let direct = block_cache(&scene);
    let reduced = direct.defn("PARENT").unwrap();
    assert!(!Arc::ptr_eq(&parent.subs, &reduced.subs));
    assert_eq!(reduced.subs.len(), 1);
    assert_eq!(parent.subs.len(), 65);
}

#[test]
fn bulk_layer_edits_preserve_case_and_unaffected_definitions() {
    let mut scene = two_blocks();
    let start = block_cache(&scene);
    let mut names: Vec<_> = (0..12).map(|i| format!("Missing{i}")).collect();
    names.extend(["aa".to_string(), "Aa".to_string()]);
    scene.mark_block_definitions_dirty(names);
    let after = block_cache(&scene);
    assert!(!Arc::ptr_eq(
        start.defn("AA").unwrap(),
        after.defn("aa").unwrap()
    ));
    assert!(Arc::ptr_eq(
        after.defn("AA").unwrap(),
        after.defn("aa").unwrap()
    ));
    assert!(Arc::ptr_eq(
        start.defn("BB").unwrap(),
        after.defn("BB").unwrap()
    ));
}

fn mixed_block() -> Scene {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge, Wipeout};
    use document::types::Vector2;
    let mut scene = Scene::new();
    for layer in ["LINES", "FILLS", "GATE", "OTHER"] {
        scene.ensure_layer(layer);
    }
    let points = vec![
        Vector2::new(0., 0.),
        Vector2::new(2., 0.),
        Vector2::new(2., 1.),
    ];
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        points.clone(),
        true,
    )));
    let mut hatch = Hatch::new();
    hatch.common.layer = "FILLS".into();
    hatch.is_solid = true;
    hatch.paths.push(path);
    let mut mask = Wipeout::polygonal(&points, 0.5);
    mask.common.layer = "FILLS".into();
    scene.define_block_raw(
        "LEAF",
        Vector3::ZERO,
        vec![
            EntityType::Hatch(Box::new(hatch)),
            EntityType::Wipeout(Box::new(mask)),
        ],
    );
    let mut reference = Insert::new("LEAF", Vector3::ZERO);
    reference.common.layer = "GATE".into();
    scene.define_block_raw(
        "MIXED",
        Vector3::ZERO,
        vec![line_on("LINES"), EntityType::Insert(Box::new(reference))],
    );
    scene.add_entity(EntityType::Insert(Box::new(Insert::new("MIXED", Vector3::ZERO))));
    scene
}

#[test]
fn wire_layer_keeps_unrelated_fills_and_masks_in_model_and_viewport() {
    use document::Handle;
    let mut scene = mixed_block();
    let frozen = [scene.session.document.layers.get("OTHER").unwrap().handle]
        .into_iter()
        .collect();
    let fills = scene.hatch_models_arc();
    let masks = scene.wipeout_models_arc();
    let vp_fills = scene.hatch_models_for_viewport(Handle::NULL, &frozen, false);
    let vp_masks = scene.wipeout_models_for_viewport(Handle::NULL, &frozen);
    assert_eq!(
        (fills.len(), masks.len(), vp_fills.len(), vp_masks.len()),
        (1, 1, 1, 1)
    );
    for off in [true, false] {
        scene
            .session
            .document
            .layers
            .get_mut("LINES")
            .unwrap()
            .flags
            .off = off;
        scene.invalidate_layer_visibility(&["LINES".into()]);
        assert!(Arc::ptr_eq(&fills, &scene.hatch_models_arc()));
        assert!(Arc::ptr_eq(&masks, &scene.wipeout_models_arc()));
        assert!(Arc::ptr_eq(
            &vp_fills,
            &scene.hatch_models_for_viewport(Handle::NULL, &frozen, false),
        ));
        assert!(Arc::ptr_eq(
            &vp_masks,
            &scene.wipeout_models_for_viewport(Handle::NULL, &frozen),
        ));
    }
}

#[test]
fn dimension_layer_checks_the_contents_of_its_picture_even_when_hidden() {
    use document::entities::{Dimension, DimensionLinear};
    let mut scene = mixed_block();
    scene.define_block_raw("PLAIN", Vector3::ZERO, vec![line_on("0")]);
    for (layer, picture) in [("D1", "PLAIN"), ("D2", "MIXED")] {
        scene.ensure_layer(layer);
        let mut dim = DimensionLinear::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        dim.base.block_name = picture.into();
        let mut member = EntityType::Dimension(Box::new(Dimension::Linear(dim)));
        member.common_mut().layer = layer.into();
        scene.define_block_raw(layer, Vector3::ZERO, vec![member]);
        scene.add_entity(EntityType::Insert(Box::new(Insert::new(layer, Vector3::ZERO))));
    }
    for name in ["D1", "D2"] {
        turn_off(&mut scene, name);
        let targets = scene.dependency_targets(super::dependencies::DependencyKind::Layer, &[name.into()]);
        assert_eq!(scene.layer_changes_only_wires(&targets), name == "D1");
    }
}

#[test]
fn wire_layer_never_promotes_stale_fills_after_an_unrendered_hide() {
    use document::Handle;
    let mut scene = mixed_block();
    let frozen = [scene.session.document.layers.get("OTHER").unwrap().handle]
        .into_iter()
        .collect();
    let counts = |scene: &Scene| {
        (
            scene.hatch_models_arc().len(),
            scene.wipeout_models_arc().len(),
            scene
                .hatch_models_for_viewport(Handle::NULL, &frozen, false)
                .len(),
            scene
                .wipeout_models_for_viewport(Handle::NULL, &frozen)
                .len(),
        )
    };
    assert_eq!(counts(&scene), (1, 1, 1, 1));
    // OFF on the INSERT keeps members on their own visible layers.
    // Freezing the same INSERT hides the entire subtree.
    turn_off(&mut scene, "GATE");
    assert_eq!(counts(&scene), (1, 1, 1, 1));
    let gate = scene.session.document.layers.get_mut("GATE").unwrap();
    gate.flags.off = false;
    gate.flags.frozen = true;
    scene.invalidate_layer_visibility(&["GATE".into()]);
    // No render between the freeze and this unrelated wire-only change.
    turn_off(&mut scene, "LINES");
    assert_eq!(counts(&scene), (0, 0, 0, 0));
    scene
        .session
        .document
        .layers
        .get_mut("GATE")
        .unwrap()
        .flags
        .frozen = false;
    scene.invalidate_layer_visibility(&["GATE".into()]);
    assert_eq!(counts(&scene), (1, 1, 1, 1));
    turn_off(&mut scene, "FILLS");
    scene.set_layers_visible(&["LINES".into()], true);
    assert_eq!(counts(&scene), (0, 0, 0, 0));
    scene.set_layers_visible(&["FILLS".into()], true);
    assert_eq!(counts(&scene), (1, 1, 1, 1));
    scene
        .session
        .document
        .layers
        .get_mut("FILLS")
        .unwrap()
        .flags
        .frozen = true;
    scene.invalidate_layer_visibility(&["FILLS".into(), "LINES".into()]);
    assert_eq!(counts(&scene), (0, 0, 0, 0));
}

#[test]
fn each_layer_switched_off_rebuilds_only_its_own_definitions() {
    let mut scene = two_blocks();
    let start = block_cache(&scene);

    turn_off(&mut scene, "A");
    let after_a = block_cache(&scene);
    assert!(
        Arc::ptr_eq(start.defn("BB").unwrap(), after_a.defn("BB").unwrap()),
        "BB has nothing on layer A and is kept"
    );
    assert!(
        !Arc::ptr_eq(start.defn("AA").unwrap(), after_a.defn("AA").unwrap()),
        "AA holds the line on layer A and is rebuilt"
    );

    // A second switch, after the cache was rebuilt for the first one.
    turn_off(&mut scene, "B");
    let after_b = block_cache(&scene);
    assert!(
        Arc::ptr_eq(after_a.defn("AA").unwrap(), after_b.defn("AA").unwrap()),
        "AA has nothing on layer B and is kept"
    );
    assert!(
        !Arc::ptr_eq(after_a.defn("BB").unwrap(), after_b.defn("BB").unwrap()),
        "BB holds the line on layer B and is rebuilt"
    );
}
