//! The paste steps that need the scene: image reactors for pasted pictures
//! and the cache upkeep after a paste. The document side is
//! `ocs_session::clipboard::kernel`.

pub use ocs_session::clipboard::kernel::*;
use document::Handle;

// The kernel has allocated the final entity handles. Register reactors in the
// Scene shell so paste's existing undo scope captures objects and entity links.
pub fn ensure_pasted_image_reactors(
    scene: &mut crate::scene::Scene,
    handles: &[Handle],
    deps: &super::ClipboardDeps,
    first_new_handle: u64,
) {
    let mut images = handles.to_vec();
    for block in &deps.blocks {
        if let Some(record) = scene
            .session.document
            .block_records
            .get(&block.name)
            .filter(|record| record.handle.value() >= first_new_handle)
        {
            // Only newly imported members; existing definitions belong to the
            // target drawing and COPY of an INSERT keeps their images intact.
            images.extend(crate::scene::block_authoring::members(
                &scene.session.document,
                record.handle,
            ));
        }
    }
    for handle in images {
        let Some(document::EntityType::RasterImage(image)) = scene.session.document.get_entity(handle)
        else {
            continue;
        };
        let mut entity = document::EntityType::RasterImage(image.clone());
        scene.session.ensure_image_definition(&mut entity);
        if let Some(pasted) = scene.session.document.get_entity_mut(handle) {
            *pasted = entity;
        }
    }
}


/// The Scene half of a paste, for every path that runs
/// [`paste_entities_kernel`]: interactive PASTECLIP/PASTEORIG and the
/// cross-document control copy. The kernel adds entities to the document; this
/// registers the objects they need, seeds the caches the renderer reads, bumps
/// what changed, and re-creates the groups and constraints that travelled with
/// them. Shared so that a wiring step added for one caller cannot be missing
/// from another.
/// `add_entity` seeds fill and raster models; the document-level add does
/// not, so a pasted hatch without an association to rebuild it was never
/// drawn (#1807), nor one inside a pasted block definition, which the Block
/// Editor then showed without its hatches (#5167).
pub fn reseed_pasted_fills(scene: &mut crate::scene::Scene, handles: &[Handle]) {
    for &handle in handles {
        if matches!(
            scene.session.document.get_entity(handle),
            Some(
                document::EntityType::Hatch(_)
                    | document::EntityType::Solid(_)
                    | document::EntityType::RasterImage(_)
                    | document::EntityType::Ole2Frame(_)
                    | document::EntityType::Underlay(_)
            )
        ) {
            scene.reseed_derived_caches(handle);
        }
    }
}

pub fn finish_paste_in_scene(
    scene: &mut crate::scene::Scene,
    deps: &super::ClipboardDeps,
    by_index: &[Handle],
    handle_map: &rustc_hash::FxHashMap<Handle, Handle>,
    block_records_before: usize,
    first_new_handle: u64,
) {
    ensure_pasted_image_reactors(scene, by_index, deps, first_new_handle);
    // Batched equivalent of `add_entity`'s per-add bump (same pattern as
    // `Scene::add_entities`): fresh top-level solids tessellate once here
    // instead of once per entity. Block-definition merges (and pasted
    // Block/BlockEnd sentinels) need the full geometry rebuild, matching
    // the `bump_geometry` tails the Scene helpers used to run. INSERTs of
    // blocks this drawing already defines add no definition, so they take
    // the per-entity bump like any other pasted entity.
    let mut extra_block_handles: Vec<Handle> = Vec::new();
    let mut changes = Vec::new();
    if scene.session.document.block_records.len() != block_records_before {
        for record in scene.session.document.block_records.iter() {
            if record.handle.value() >= first_new_handle {
                extra_block_handles.push(record.handle);
                for &member in &record.entity_handles {
                    changes.push((member, crate::scene::ChangeKind::Added));
                }
            }
        }
    }
    let mut has_block_sentinel = false;
    for &handle in by_index {
        if handle.is_null() {
            continue;
        }
        if let Some(entity) = scene.session.document.get_entity(handle) {
            if matches!(
                entity,
                document::EntityType::Block(_) | document::EntityType::BlockEnd(_)
            ) {
                has_block_sentinel = true;
                let owner = entity.common().owner_handle;
                if !owner.is_null() {
                    extra_block_handles.push(owner);
                }
            } else if let Some(edited) = scene.block_edit.block_edit_block {
                if entity.common().owner_handle == edited {
                    extra_block_handles.push(edited);
                }
            }
        }
        changes.push((handle, crate::scene::ChangeKind::Added));
    }
    let pasted: Vec<Handle> = changes.iter().map(|&(handle, _)| handle).collect();
    reseed_pasted_fills(scene, &pasted);
    if has_block_sentinel || !extra_block_handles.is_empty() {
        scene.bump_entities_restyled_with_block_deps(&changes, &extra_block_handles, &[]);
    } else if !changes.is_empty() {
        scene.bump_entities(&changes);
    }
    // The wires above predate the freshly attached clip object
    // graphs; refresh the pasted entities so XCLIP-filtered inserts
    // render clipped immediately.
    if !deps.ext_objects.is_empty() {
        let changes: Vec<_> = by_index
            .iter()
            .copied()
            .filter(|handle| !handle.is_null())
            .map(|handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        scene.bump_entities(&changes);
    }
    // Source handles stored in the clipboard map one-to-one to the freshly
    // pasted handles (see `handle_map`); refresh each pasted LEADER's
    // displayed annotation context now that the relink ran in the kernel.
    for &handle in by_index.iter().filter(|h| !h.is_null()) {
        if matches!(
            scene.session.document.get_entity(handle),
            Some(document::EntityType::Leader(_))
        ) {
            let _ = scene.sync_displayed_annotation_context(handle);
        }
    }
    // Recreate any group whose whole membership was copied, so a pasted
    // group stays grouped — cross-drawing too, since the groups were
    // snapshotted into the clipboard at copy time. `by_index` is aligned
    // with the clipboard, so the kernel's `handle_map` maps each
    // clipboard clone to its new handle. Same shared `recreate_groups`
    // the in-drawing COPY path uses. (#440)
    if !deps.groups.is_empty() {
        scene.recreate_groups(deps.groups.clone(), handle_map);
    }
    // Constraints wholly within the pasted selection follow it.
    scene.duplicate_parametric_constraints_for(handle_map);
    // Incremental: fresh top-level solids already tessellated above, and
    // existing document solids are still cached — so only newly
    // introduced block-definition solids need building. The full rebuild
    // would clear and re-tessellate the entire document (every solid in the
    // drawing) on each paste, which is what made a large paste stall.
    scene.populate_missing_meshes_from_document();
}

