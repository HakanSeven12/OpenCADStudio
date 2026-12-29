//! The solids an open leaves to a background job: which ones, and how their
//! meshes come back into the scene.

use super::*;

fn box_solid(lo: [f64; 3], hi: [f64; 3]) -> EntityType {
    let v = |x: f64, y: f64, z: f64| [x, y, z];
    let vertices = [
        v(lo[0], lo[1], lo[2]),
        v(hi[0], lo[1], lo[2]),
        v(hi[0], hi[1], lo[2]),
        v(lo[0], hi[1], lo[2]),
        v(lo[0], lo[1], hi[2]),
        v(hi[0], lo[1], hi[2]),
        v(hi[0], hi[1], hi[2]),
        v(lo[0], hi[1], hi[2]),
    ];
    let faces = [
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![2, 3, 7, 6],
        vec![0, 4, 7, 3],
        vec![1, 2, 6, 5],
    ];
    let body = ocs_solid::model::faceted_solid(&vertices, &faces).expect("box solid");
    crate::entities::acis_import::painted_body_entity(&body, None, &[], false).expect("box entity")
}

fn h(value: u64) -> Handle {
    Handle::from(value)
}

/// A scene holding one box solid per corner pair, and the solids' handles.
fn scene_with_boxes(boxes: &[([f64; 3], [f64; 3])]) -> (Scene, Vec<Handle>) {
    let mut scene = Scene::new();
    let handles = boxes
        .iter()
        .map(|&(lo, hi)| scene.session.document.add_entity(box_solid(lo, hi)).expect("added"))
        .collect();
    (scene, handles)
}

#[test]
fn small_solids_open_with_the_drawing_and_large_ones_wait() {
    let sized = vec![
        (h(1), Some(10)),
        (h(2), None),
        (h(3), Some(500)),
        (h(4), Some(40)),
        (h(5), Some(30)),
    ];
    // Each at most 100 bytes, 60 in all: 10 and 30 fit, 40 would pass the
    // budget, 500 is too large on its own.
    let (inline, deferred) = split_by_size(sized, 100, 60);
    assert_eq!(inline, vec![h(5), h(1), h(2)], "largest first, a mesh with no ACIS kept");
    assert_eq!(deferred, vec![h(3), h(4)], "largest first");
}

#[test]
fn an_open_that_may_not_wait_meshes_every_solid() {
    let sized = vec![(h(1), Some(10_000_000)), (h(2), Some(5))];
    let (inline, deferred) = split_by_size(sized, usize::MAX, usize::MAX);
    assert_eq!(inline, vec![h(1), h(2)]);
    assert!(deferred.is_empty());
}

#[test]
fn a_waiting_solid_is_not_meshed_by_a_rebuild_and_its_job_mesh_goes_in() {
    let (mut scene, handles) = scene_with_boxes(&[([0.0; 3], [1.0; 3]), ([5.0; 3], [7.0; 3])]);
    let waiting = handles[1];
    scene.models.pending_meshes.insert(waiting);
    scene.populate_meshes_from_document();
    let meshed = |scene: &Scene, handle| {
        scene.models.meshes.contains_key(&handle) || scene.models.block_meshes.contains_key(&handle)
    };
    assert!(meshed(&scene, handles[0]));
    assert!(!meshed(&scene, waiting), "left to the background job");

    let jobs = scene.take_deferred_mesh_jobs(&[waiting]);
    assert_eq!(jobs.len(), 1);
    let settings = scene.mesh_build_settings();
    let built = jobs.iter().map(|job| build_deferred_mesh(job, settings)).collect();
    let (drawing, drawn) = (scene.drawing_epoch(), scene.epochs.geometry_epoch);
    assert_eq!(scene.install_deferred_meshes(built), 1);
    assert_ne!(scene.epochs.geometry_epoch, drawn, "it is drawn again");
    assert_eq!(scene.drawing_epoch(), drawing, "it is the same drawing");
    scene.bump_geometry();
    assert_ne!(scene.drawing_epoch(), drawing, "an edit is another drawing");
    assert!(meshed(&scene, waiting));
    assert!(!scene.has_pending_meshes());
}

#[test]
fn a_job_mesh_of_a_solid_changed_since_is_dropped() {
    let (mut scene, handles) = scene_with_boxes(&[([0.0; 3], [1.0; 3])]);
    let handle = handles[0];
    scene.models.pending_meshes.insert(handle);
    let jobs = scene.take_deferred_mesh_jobs(&[handle]);
    let settings = scene.mesh_build_settings();
    let built: Vec<DeferredMesh> = jobs.iter().map(|job| build_deferred_mesh(job, settings)).collect();
    // The solid is replaced by another body under the same handle meanwhile.
    let mut other = box_solid([2.0; 3], [9.0; 3]);
    other.common_mut().handle = handle;
    if let Some(slot) = scene.session.document.get_entity_mut(handle) {
        *slot = other;
    }
    assert_eq!(scene.install_deferred_meshes(built), 0, "built from the old body");
}

#[test]
fn finishing_meshes_every_waiting_solid_at_once() {
    let (mut scene, handles) = scene_with_boxes(&[([0.0; 3], [1.0; 3]), ([3.0; 3], [4.0; 3])]);
    scene.models.pending_meshes.extend(handles.iter().copied());
    assert_eq!(scene.finish_pending_meshes(), 2);
    assert!(!scene.has_pending_meshes());
    for handle in handles {
        assert!(
            scene.models.meshes.contains_key(&handle) || scene.models.block_meshes.contains_key(&handle)
        );
    }
}

#[test]
fn a_waiting_solid_of_a_block_shows_in_its_references_once_installed() {
    use document::entities::Insert;
    use document::types::Vector3;
    let mut scene = Scene::new();
    scene.define_block_raw(
        "B",
        Vector3::ZERO,
        vec![box_solid([0.0; 3], [1.0; 3]), box_solid([3.0; 3], [4.0; 3])],
    );
    let reference = scene.add_entity(EntityType::Insert(Box::new(Insert::new("B", Vector3::new(10.0, 0.0, 0.0)))));
    let members: Vec<Handle> = scene
        .session
        .document
        .block_records
        .iter()
        .find(|record| record.name == "B")
        .expect("block B")
        .entity_handles
        .clone();
    assert_eq!(members.len(), 2);
    let waiting = members[1];
    scene.models.pending_meshes.insert(waiting);
    scene.populate_meshes_from_document();
    let placed = |scene: &Scene| {
        scene
            .meshes_arc()
            .iter()
            .filter(|set| set.instance_handle == Some(reference))
            .count()
    };
    assert_eq!(placed(&scene), 1, "only the block's small solid before the job");

    let jobs = scene.take_deferred_mesh_jobs(&[waiting]);
    let settings = scene.mesh_build_settings();
    let built = jobs.iter().map(|job| build_deferred_mesh(job, settings)).collect();
    assert_eq!(scene.install_deferred_meshes(built), 1);
    assert_eq!(placed(&scene), 2, "the job's solid placed by the reference");
}

#[test]
fn mesh_arrival_replays_only_the_solid_and_its_direct_and_nested_placements() {
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    let insert = |name: &str, x| EntityType::Insert(Box::new(Insert::new(name, Vector3::new(x, 0.0, 0.0))));
    let background = scene.add_entity(line());
    scene.define_block_raw("Other", Vector3::ZERO, vec![line()]);
    let other = scene.add_entity(insert("Other", 50.0));
    scene.define_block_raw("Child", Vector3::ZERO, vec![box_solid([0.0; 3], [1.0; 3])]);
    let solid = scene.session.document.block_records.get("Child").unwrap().entity_handles[0];
    scene.define_block_raw("Parent", Vector3::ZERO, vec![insert("Child", 1.0)]);
    let direct = scene.add_entity(insert("Child", 10.0));
    let nested = scene.add_entity(insert("Parent", 20.0));
    scene.models.pending_meshes.insert(solid);
    scene.populate_meshes_from_document();

    let _ = scene.entity_wires();
    let _ = scene.entity_index();
    let fills = scene.interaction_handle_index();
    let definitions = scene.active_block_cache_arc();
    assert!(scene.meshes_arc().is_empty());
    let drawing = scene.drawing_epoch();
    let previous = scene.epochs.geometry_epoch;
    assert_eq!(scene.finish_pending_meshes(), 1);
    assert_eq!(scene.drawing_epoch(), drawing);
    let changes = scene.replay_since(previous).expect("mesh arrival is incremental");
    let changed: HashSet<_> = changes.into_iter().map(|(h, _)| h).collect();
    let expected: HashSet<_> = [solid, direct, nested].into_iter().collect();
    assert_eq!(changed, expected);
    assert!(scene.has_resident_tess_memo(background));
    assert!(scene.has_resident_tess_memo(other));
    assert!(Arc::ptr_eq(&fills, &scene.interaction_handle_index()));
    assert!(scene.cached_entity_index().is_some(), "spatial replay succeeds");
    let after = scene.active_block_cache_arc();
    assert_eq!(definitions.defn_ptr("Other").unwrap(), after.defn_ptr("Other").unwrap());
    let meshes = scene.meshes_arc();
    assert_eq!(meshes.len(), 2);
    for root in [direct, nested] {
        assert!(meshes.iter().any(|set| set.instance_handle == Some(root)));
    }
    let bounds = |scene: &Scene| {
        scene
            .meshes_arc()
            .iter()
            .map(|set| (set.instance_handle, set.world_aabb, set.z_aabb))
            .collect::<Vec<_>>()
    };
    let incremental = bounds(&scene);
    scene.bump_geometry();
    assert_eq!(incremental, bounds(&scene), "same placements as a full rebuild");
}

#[test]
fn a_model_mesh_keeps_block_definitions_and_does_not_revive_stale_fill_data() {
    let (mut scene, handles) = scene_with_boxes(&[([0.0; 3], [1.0; 3])]);
    scene.models.pending_meshes.insert(handles[0]);
    let stale = scene.interaction_handle_index();
    scene.bump_geometry();
    let block_epoch = scene.epochs.block_epoch;
    let previous = scene.epochs.geometry_epoch;
    assert_eq!(scene.finish_pending_meshes(), 1);
    assert_eq!(scene.epochs.block_epoch, block_epoch);
    let changes = scene.replay_since(previous).expect("model-space mesh");
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, handles[0]);
    assert!(!Arc::ptr_eq(&stale, &scene.interaction_handle_index()));
    assert_eq!(scene.meshes_arc().len(), 1);
}

#[test]
fn an_unresolved_mesh_owner_falls_back_to_full_display_invalidation() {
    let (mut scene, handles) = scene_with_boxes(&[([0.0; 3], [1.0; 3])]);
    let solid = handles[0];
    scene.session.document.get_entity_mut(solid).unwrap().common_mut().owner_handle = Handle::NULL;
    scene.models.pending_meshes.insert(solid);
    let drawing = scene.drawing_epoch();
    let previous = scene.epochs.geometry_epoch;
    assert_eq!(scene.finish_pending_meshes(), 1);
    assert_eq!(scene.drawing_epoch(), drawing);
    assert!(scene.replay_since(previous).is_none());
}

#[test]
fn a_mixed_batch_only_publishes_the_mesh_still_waiting_for_its_result() {
    let (mut scene, handles) = scene_with_boxes(&[([0.0; 3], [1.0; 3]), ([3.0; 3], [4.0; 3])]);
    let jobs = scene.take_deferred_mesh_jobs(&handles);
    let settings = scene.mesh_build_settings();
    let built = jobs.iter().map(|job| build_deferred_mesh(job, settings)).collect();
    scene.models.pending_meshes.remove(&handles[0]);
    let previous = scene.epochs.geometry_epoch;
    assert_eq!(scene.install_deferred_meshes(built), 1);
    let changes = scene.replay_since(previous).expect("one arrival");
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, handles[1]);
}

#[test]
fn a_late_block_mesh_is_taken_by_the_normal_job_without_waiting_at_open() {
    let (mut scene, handles) = scene_with_boxes(&[([0.0; 3], [1.0; 3])]);
    let original = scene.take_deferred_mesh_jobs(&handles).pop().unwrap();
    let settings = scene.mesh_build_settings();
    let (sender, receiver) = std::sync::mpsc::channel();
    let early = EarlyBlockMesh {
        handle: original.handle,
        color: original.color,
        receiver: Arc::new(std::sync::Mutex::new(receiver)),
    };
    assert!(early.ready().is_none(), "the first wire build does not wait");
    scene.models.early_block_mesh = Some(early.clone());
    let job = scene.take_deferred_mesh_jobs(&handles).pop().unwrap();
    let built = build_deferred_mesh(&original, settings);
    assert!(sender.send(built).is_ok());
    drop(sender);
    let received = build_deferred_mesh(&job, settings);
    assert!(early.ready().is_none(), "the job consumed the early result");
    assert_eq!(scene.install_deferred_meshes(vec![received]), 1);
}

#[test]
fn a_ready_block_mesh_is_available_only_once() {
    let (mut scene, handles) = scene_with_boxes(&[([0.0; 3], [1.0; 3])]);
    let job = scene.take_deferred_mesh_jobs(&handles).pop().unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    let early = EarlyBlockMesh {
        handle: job.handle,
        color: job.color,
        receiver: Arc::new(std::sync::Mutex::new(receiver)),
    };
    assert!(sender.send(build_deferred_mesh(&job, scene.mesh_build_settings())).is_ok());
    assert!(early.ready().unwrap().mesh.is_some());
    assert!(early.ready().is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_early_mesh_built_with_old_settings_is_replaced() {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "B",
        document::types::Vector3::ZERO,
        vec![box_solid([0.0; 3], [1.0; 3])],
    );
    let handle = scene.session.document.block_records.get("B").unwrap().entity_handles[0];
    let original = scene.take_deferred_mesh_jobs(&[handle]).pop().unwrap();
    let settings = scene.mesh_build_settings();
    let mut old = settings;
    old.isolines += 1;
    scene.models.early_block_mesh = Some(EarlyBlockMesh::start(original, old).unwrap());
    let job = scene.take_deferred_mesh_jobs(&[handle]).pop().unwrap();
    assert!(job.early.is_some());
    let built = build_deferred_mesh(&job, settings);
    assert_eq!(built.settings, settings);
    assert_eq!(scene.install_deferred_meshes(vec![built]), 1);
    assert!(scene.models.block_meshes.contains_key(&handle));
}

/// A drawing 40 units long whose block "PART" holds a cylinder of radius 50,
/// placed at `scale`: the block's solid.
fn scene_with_a_placed_cylinder(scale: f64) -> (Scene, Handle) {
    use document::entities::Insert;
    use document::types::Vector3;
    let body = ocs_solid::model::make_cylinder([0.0; 3], 50.0, 400.0).expect("cylinder");
    let solid = crate::entities::acis_import::painted_body_entity(&body, None, &[], false)
        .expect("cylinder entity");
    let mut scene = Scene::new();
    scene.session.document.header.model_space_extents_min = Vector3::ZERO;
    scene.session.document.header.model_space_extents_max = Vector3::new(1.0, 40.0, 1.0);
    scene.define_block_raw("PART", Vector3::ZERO, vec![solid]);
    scene.add_entity(EntityType::Insert(
        Box::new(Insert::new("PART", Vector3::ZERO).with_uniform_scale(scale)),
    ));
    let member = scene
        .session
        .document
        .block_records
        .iter()
        .find(|record| record.name == "PART")
        .expect("block PART")
        .entity_handles[0];
    (scene, member)
}

/// The tolerance is a distance in the drawing: a part drawn in millimetres
/// and placed at 0.001 needs no finer mesh than one drawn in metres, however
/// its mesh is built.
#[test]
fn a_solid_of_a_block_placed_small_is_meshed_for_the_size_it_shows_at() {
    let triangles = |scale: f64| {
        let (mut scene, solid) = scene_with_a_placed_cylinder(scale);
        let count = |scene: &Scene| {
            scene.models.block_meshes[&solid].lods[0].indices.len() / 3
        };
        scene.populate_meshes_from_document();
        let opened = count(&scene);
        scene.refresh_meshes_for_handles(&[solid]);
        let refreshed = count(&scene);
        scene.models.block_meshes.remove(&solid);
        scene.models.pending_meshes.insert(solid);
        let jobs = scene.take_deferred_mesh_jobs(&[solid]);
        let settings = scene.mesh_build_settings();
        let built = jobs.iter().map(|job| build_deferred_mesh(job, settings)).collect();
        assert_eq!(scene.install_deferred_meshes(built), 1);
        assert_eq!([refreshed, count(&scene)], [opened; 2], "one mesh whichever way it is built");
        opened
    };
    let (small, full) = (triangles(0.001), triangles(1.0));
    assert!(small * 2 < full, "{small} triangles at 0.001, {full} at full size");
    assert_eq!(triangles(20.0), full, "placed larger, the drawing's tolerance stays");
}

/// The scale of a nested block is that of its chain of placements, the
/// largest where it has several.
#[test]
fn a_block_counts_at_the_largest_of_its_placements() {
    use document::entities::Insert;
    use document::types::Vector3;
    let insert = |name: &str, scale: f64| {
        EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO).with_uniform_scale(scale)))
    };
    let mut scene = Scene::new();
    let unit = || box_solid([0.0; 3], [1.0; 3]);
    scene.define_block_raw("Bolt", Vector3::ZERO, vec![unit()]);
    scene.define_block_raw("Arm", Vector3::ZERO, vec![insert("BOLT", 0.5), insert("Bolt", -0.1)]);
    scene.define_block_raw("Plate", Vector3::ZERO, vec![unit()]);
    scene.define_block_raw("Spare", Vector3::ZERO, vec![unit()]);
    scene.add_entity(insert("Arm", 0.01));
    scene.add_entity(insert("Plate", 0.01));
    scene.add_entity(insert("Plate", 2.0));
    let doc = &scene.session.document;
    let reduced = crate::entities::solid3d::reduced_blocks(doc);
    let of = |name: &str| {
        let block = doc.block_records.iter().find(|block| block.name == name).expect(name);
        reduced.get(&block.handle).copied()
    };
    assert!((of("Arm").expect("Arm") - 0.01).abs() < 1e-12);
    assert!((of("Bolt").expect("Bolt") - 0.005).abs() < 1e-12);
    assert_eq!(of("Plate"), None, "one of its placements is larger than drawn");
    assert_eq!(of("Spare"), None, "placed nowhere");
}
