//! 3D objects that come in by the batch: what is there already is neither
//! worked out nor uploaded again, and the drawing shows what it would with
//! everything built anew.

use super::gpu_tests::{draw_offscreen, test_device, OFFSCREEN_SIDE};
use super::mesh_gpu::{chunks_kept_by_append, MeshUpload};
use super::wire_arena::{build_handle_index, patch_handle_index};
use super::*;
use crate::entities::transform::EntityTransform;
use crate::scene::view::render::Primitive;
use crate::scene::Scene;
use document::entities::{Mesh, ViewportRenderMode};
use document::types::{Color, Vector3};
use document::{EntityType, Handle};

/// A small box; each overlaps its neighbours in plan, with no face in the
/// plane of another's, where the order of drawing would tell which shows.
fn block(n: usize) -> EntityType {
    let own = |step: usize, size: f64| ((n * step) % 101) as f64 * size;
    let x = (n % 60) as f64 * 3.0 + own(17, 0.007);
    let y = (n / 60) as f64 * 3.0 + own(29, 0.007);
    let (low, top) = (own(43, 0.01), 2.0 + own(37, 0.05));
    let corners = |z: f64| {
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]].map(|[a, b]| Vector3::new(x + a, y + b, z))
    };
    let vertices = [corners(low), corners(top)].concat();
    let faces = [(4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)];
    let mut mesh = EntityType::Mesh(Box::new(Mesh::from_quads(vertices, &faces)));
    mesh.common_mut().color = Color::Rgb { r: 90 + (n % 40) as u8 * 4, g: 120, b: 60 };
    mesh
}

fn blocks(range: std::ops::Range<usize>) -> Vec<EntityType> {
    range.map(block).collect()
}

fn scene() -> Scene {
    let scene = Scene::new();
    {
        let mut camera = scene.view_state.camera.borrow_mut();
        camera.rotation = glam::Quat::from_rotation_x(0.6);
        camera.fit_to_bounds(glam::Vec3::ZERO, glam::Vec3::new(180.0, 420.0, 10.0), 1.0);
    }
    scene
}

fn frame(scene: &Scene) -> Primitive {
    let side = OFFSCREEN_SIDE as f32;
    scene.build_viewports(
        Rectangle::with_size(Size::new(side, side)),
        ViewportRenderMode::GouraudShaded,
        None,
        false,
        false,
        [1.0; 4],
    )
}

/// What each object is drawn with, by object.
fn drawn(meshes: &[std::sync::Arc<MeshLodSet>]) -> std::collections::BTreeMap<u64, String> {
    let list: std::collections::BTreeMap<_, _> = meshes
        .iter()
        .map(|set| {
            let lod = &set.lods[0];
            (
                set.entity_handle().expect("an object").value(),
                format!(
                    "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
                    lod.verts, lod.verts_low, lod.indices, lod.color, set.edge_color, set.world_aabb, set.z_aabb,
                ),
            )
        })
        .collect();
    assert_eq!(list.len(), meshes.len(), "each object is listed once");
    list
}

fn assert_list_as_built_anew(scene: &Scene, step: &str) {
    let kept = drawn(&scene.meshes_arc());
    scene.caches.mesh_cache.borrow_mut().clear();
    assert_eq!(kept, drawn(&scene.meshes_arc()), "after {step}");
}

/// The list of 3D objects brought up to date is the list built anew.
#[test]
fn the_list_follows_added_moved_erased_and_hidden_solids() {
    let mut scene = scene();
    let first = scene.add_entities(blocks(0..40));
    scene.meshes_arc();
    scene.add_entities(blocks(40..60));
    assert_eq!(scene.meshes_arc().len(), 60);
    assert_list_as_built_anew(&scene, "adding");
    scene.transform_entities(
        &first[3..5],
        &EntityTransform::Translate(glam::DVec3::new(0.0, 50.0, 1.0)),
    );
    assert_list_as_built_anew(&scene, "moving");
    scene.erase_entities(&first[10..15]);
    assert_eq!(scene.meshes_arc().len(), 55);
    assert_list_as_built_anew(&scene, "erasing");
    let mut hidden = scene.session.document.get_entity(first[20]).expect("the object").clone();
    hidden.common_mut().invisible = true;
    assert!(scene.update_entity(hidden));
    assert_eq!(scene.meshes_arc().len(), 54);
    assert_list_as_built_anew(&scene, "hiding");
}

/// An added object leaves the geometry of the others where it is.
#[test]
fn adding_a_solid_copies_no_other() {
    let mut scene = scene();
    scene.add_entities(blocks(0..5));
    let place = |set: &std::sync::Arc<MeshLodSet>| (set.entity_handle(), set.lods.as_ptr() as usize);
    let before: Vec<_> = scene.meshes_arc().iter().map(place).collect();
    let held = scene.meshes_arc();
    scene.add_entities(blocks(5..6));
    let after: Vec<_> = scene.meshes_arc().iter().map(place).collect();
    drop(held);
    assert_eq!(after.len(), 6);
    assert!(before.iter().all(|set| after.contains(set)));
}

/// However many batches come in, an object is packed a few times at most and
/// the draw calls stay within bounds.
#[test]
fn batches_are_packed_together_as_they_add_up() {
    for (start, batch, batches, colors) in
        [(500, 500, 400, 13), (100_000, 2_000, 60, 40), (300, 2_000, 100, 13), (500, 500, 100, 1)]
    {
        let mut chunks = vec![MeshUpload { id: 0, objects: start }; colors];
        let (mut packed, mut most) = (0, 0);
        for id in 1..=batches {
            let kept = chunks_kept_by_append(&chunks, batch, |_| true).expect("a batch of its own");
            let mut objects = batch;
            let mut uploads = chunks[kept..].to_vec();
            uploads.dedup_by_key(|upload| upload.id);
            objects += uploads.iter().map(|upload| upload.objects).sum::<usize>();
            chunks.truncate(kept);
            chunks.extend(vec![MeshUpload { id: id as u64, objects }; colors]);
            packed += objects;
            most = most.max(chunks.len());
        }
        chunks.dedup_by_key(|upload| upload.id);
        let all = start + batch * batches;
        assert_eq!(chunks.iter().map(|upload| upload.objects).sum::<usize>(), all);
        assert!(packed <= 4 * all, "{packed} packed for {all}");
        assert!(most <= 800, "{most} chunks");
    }
    let base = [MeshUpload { id: 1, objects: 9 }];
    assert_eq!(chunks_kept_by_append(&base, 3, |_| true), None, "a few go to the working set");
}

/// A chunk that draws no more, its objects being in the working set, is not
/// packed again.
#[test]
fn a_retired_chunk_is_left_alone() {
    let mut chunks = vec![MeshUpload { id: 0, objects: 100_000 }];
    chunks.extend((1..=7).flat_map(|id| [MeshUpload { id, objects: 500 }; 40]));
    assert_eq!(chunks_kept_by_append(&chunks, 500, |_| true), Some(1));
    assert_eq!(chunks_kept_by_append(&chunks, 500, |chunk| chunk != 130), Some(281));
}

/// The index of an object's lines is the one read from the lines themselves,
/// whether they came in at the end or grew in between.
#[test]
fn the_line_index_follows_many_edits() {
    let wires = |lengths: &[(u64, usize)]| -> Vec<WireModel> {
        lengths
            .iter()
            .flat_map(|&(handle, count)| {
                (0..count).map(move |_| {
                    WireModel::solid(handle.to_string(), vec![[0.0; 3], [1.0; 3]], [1.0; 4], false)
                })
            })
            .collect()
    };
    let edit = |handle, start, old_len, new_len| crate::scene::WireIndexEdit {
        handle: Handle::new(handle),
        start,
        old_len,
        new_len,
        visible: true,
    };
    let mut index = build_handle_index(&wires(&[(10, 2), (11, 1), (12, 3)]));
    patch_handle_index(&mut index, &[edit(13, 6, 0, 2), edit(14, 8, 0, 1)]);
    let grown = [(10, 2), (11, 1), (12, 3), (13, 2), (14, 1)];
    assert_eq!(index, build_handle_index(&wires(&grown)));
    patch_handle_index(&mut index, &[edit(11, 2, 1, 4), edit(14, 11, 1, 3), edit(15, 14, 0, 1), edit(12, 6, 3, 1)]);
    let mixed = [(10, 2), (11, 4), (12, 1), (13, 2), (14, 3), (15, 1)];
    assert_eq!(index, build_handle_index(&wires(&mixed)));
}

/// Triangles drawn per object, leaving out the chunks that draw no more.
fn triangles(pipeline: &Pipeline) -> std::collections::BTreeMap<u64, u32> {
    pipeline
        .mesh_ranges_by_handle
        .iter()
        .map(|(handle, ranges)| (handle.value(), ranges.iter().map(|range| range.index_count / 3).sum()))
        .collect()
}

/// Batches draw, to the pixel, what a view that uploads everything at once
/// draws. After an edit a few pixels may differ where the smoothed edges of
/// two objects cross: an edited object is drawn after the others.
#[test]
#[ignore = "requires a GPU adapter"]
fn batches_between_edits_draw_as_uploaded_at_once() {
    let (device, queue) = test_device();
    let fresh = || MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let mut pipeline = fresh();
    let mut scene = scene();
    let mut check = |scene: &Scene, step: &str, crossings: usize| {
        let shown = frame(scene);
        let kept = draw_offscreen(&device, &queue, &mut pipeline, &shown);
        let mut anew = fresh();
        let whole = draw_offscreen(&device, &queue, &mut anew, &shown);
        assert_eq!(triangles(&pipeline.inners[0]), triangles(&anew.inners[0]), "{step}");
        let differ = kept.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(differ <= crossings, "{step}: {differ} pixels differ");
        assert!(whole.chunks(4).filter(|pixel| pixel[0] > 30).count() > 500, "{step}: a picture");
        pipeline.inners[0].gpu_mesh_batch.len()
    };
    let first = scene.add_entities(blocks(0..4200));
    check(&scene, "the first batch", 0);
    let mut chunks = Vec::new();
    for batch in 1..=9 {
        scene.add_entities(blocks(3900 + batch * 300..4200 + batch * 300));
        chunks.push(check(&scene, &format!("batch {batch}"), 0));
    }
    assert!(chunks[1] > chunks[0], "a batch gets chunks of its own: {chunks:?}");
    assert!(chunks[8] < chunks[5], "and they are packed together: {chunks:?}");
    scene.transform_entities(
        &first[3..5],
        &EntityTransform::Translate(glam::DVec3::new(0.0, 40.0, 9.0)),
    );
    check(&scene, "a move", 150);
    scene.add_entities(blocks(6900..7200));
    check(&scene, "a batch after the move", 150);
    scene.erase_entities(&first[40..44]);
    check(&scene, "an erase", 150);
    scene.add_entities(blocks(7200..7210));
    check(&scene, "a few more", 150);
    scene.add_entities(blocks(7210..7800));
    check(&scene, "a batch after those", 150);
}
