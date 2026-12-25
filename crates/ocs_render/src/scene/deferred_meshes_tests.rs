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
    let reference = scene.add_entity(EntityType::Insert(Insert::new("B", Vector3::new(10.0, 0.0, 0.0))));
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
