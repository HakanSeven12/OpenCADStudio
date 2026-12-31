//! The fills, pictures, texts and faces of a view.

use super::*;
use crate::scene::pipeline::wipeout_gpu::WipeoutGpu;
use crate::scene::pipeline::{FaceSource, Pipeline, SharedText};

impl ViewTurn<'_> {
    /// Which sides of the flat solid fills the view sees, 0 when it draws none.
    pub(super) fn solid_visibility_key(&self, inner: &mut Pipeline, set: &ViewSet, solid_fill_active: bool) -> u64 {
        let vp = self.vp;
        let view_dir_key = [
            vp.view_dir.x.to_bits(),
            vp.view_dir.y.to_bits(),
            vp.view_dir.z.to_bits(),
        ];
        let solid_visibility_key = if !solid_fill_active {
            0
        } else if inner.cached_solid_visibility.0 == vp.wire_content_id
            && inner.cached_solid_visibility.1 == view_dir_key
        {
            inner.cached_solid_visibility.2
        } else {
            crate::scene::pipeline::face3d_gpu::planar_solid_visibility_key(
                &set.wires,
                vp.view_dir,
            )
        };
        inner.cached_solid_visibility =
            (vp.wire_content_id, view_dir_key, solid_visibility_key);
        solid_visibility_key
    }

    /// The hatches, the hatches of the preview, and the wipeouts.
    pub(super) fn upload_fills(
        &self,
        inner: &mut Pipeline,
        arena_owner: Option<&Pipeline>,
        hatch_shared: bool,
        wipeout_donor: Option<Arc<Vec<WipeoutGpu>>>,
    ) {
        let Self { device, queue, vp, .. } = *self;
        let fill_mode = vp.fill_mode;
        let fill_changed = inner.cached_fill_mode != fill_mode;
        let hatch_changed = inner
            .cached_hatch_source
            .as_ref()
            .is_none_or(|source| !Arc::ptr_eq(source, &vp.hatches));
        let wipeout_changed = inner
            .cached_wipeout_source
            .as_ref()
            .is_none_or(|source| !Arc::ptr_eq(source, &vp.wipeout_hatches));
        if hatch_changed || fill_changed {
            // Another viewport showing this very fill set (and fill mode)
            // uploaded it this frame: share its buffers.
            let shared = hatch_shared
                || arena_owner
                    .filter(|owner| {
                        owner.cached_fill_mode == fill_mode
                            && owner
                                .cached_hatch_source
                                .as_ref()
                                .is_some_and(|source| Arc::ptr_eq(source, &vp.hatches))
                    })
                    .is_some_and(|owner| inner.share_hatches_from(device, queue, owner));
            if !shared {
                inner.upload_hatches(device, queue, if fill_mode { &vp.hatches[..] } else { &[] });
            }
            inner.cached_hatch_source = Some(Arc::clone(&vp.hatches));
            // LOD flags were copied from the owner's view: recompute.
            inner.hatch_lod_key = Default::default();
        }
        // An empty preview is a new list in every frame: no change.
        let preview_hatch_changed = inner
            .cached_preview_hatch_source
            .as_ref()
            .is_none_or(|source| {
                !Arc::ptr_eq(source, &vp.preview_hatches)
                    && !(source.is_empty() && vp.preview_hatches.is_empty())
            });
        if preview_hatch_changed || fill_changed {
            inner.upload_preview_hatches(device, queue, &vp.preview_hatches[..]);
            inner.cached_preview_hatch_source = Some(Arc::clone(&vp.preview_hatches));
        }
        if wipeout_changed || fill_changed {
            match wipeout_donor {
                Some(shared) => inner.share_wipeouts(shared),
                None => inner.upload_wipeouts(
                    device,
                    queue,
                    if fill_mode {
                        &vp.wipeout_hatches[..]
                    } else {
                        &[]
                    },
                ),
            }
            inner.cached_wipeout_source = Some(Arc::clone(&vp.wipeout_hatches));
        }
    }

    pub(super) fn upload_images_and_clouds(&self, inner: &mut Pipeline) {
        let Self { device, queue, vp, .. } = *self;
        let clip_size = self.placement.size;
        inner.sync_images(
            device,
            queue,
            &vp.images,
            &vp.uniforms,
            [clip_size.width, clip_size.height],
            vp.content_viewport && vp.active,
        );
        if inner
            .cached_point_cloud_source
            .as_ref()
            .is_none_or(|source| !Arc::ptr_eq(source, &vp.point_clouds))
        {
            inner.upload_point_clouds(device, queue, &vp.point_clouds);
            inner.cached_point_cloud_source = Some(Arc::clone(&vp.point_clouds));
        }
        // Relative to the eye, as the sprites are positioned.
        let eye = self.eye();
        let clip: Vec<[f32; 4]> = vp
            .point_cloud_clip
            .iter()
            .map(|&[x, y, z, d]| {
                let offset = glam::DVec3::new(x, y, z).dot(eye) + d;
                [x as f32, y as f32, z as f32, offset as f32]
            })
            .collect();
        inner.set_point_cloud_view(queue, vp.point_cloud_light, &clip);
    }

    /// The glyph atlas, and the texts when what they are made of changed.
    pub(super) fn upload_texts(
        &self,
        inner: &mut Pipeline,
        arena_owner: Option<&Pipeline>,
        set: &ViewSet,
        text_donor: Option<SharedText>,
    ) {
        let Self { device, queue, vp, arena_content, arena_patch, .. } = *self;
        // Glyphs can be baked after this slot's text last uploaded while
        // the text itself stays the same; the atlas follows on its own so
        // the new letters do not sample blank tiles (#4175).
        inner.sync_text_atlas(device, queue);
        self.memory_stage("before-text");
        let text_source_changed = inner
            .cached_text_source
            .as_ref()
            .is_none_or(|source| !Arc::ptr_eq(source, &vp.text_verts));
        // A patch proves the text pass unchanged only when it applies to
        // the wire set this slot last uploaded.
        // Block text rides on the wires the arena draws (the shared base's
        // when the view has one): keyed on those.
        // Its instances bake the depths of the references placing it.
        let block_text_key = (
            self.base.as_ref().map_or(0, |(base, _)| base.hidden_sig),
            vp.draw_depth_generation,
        );
        let block_text_changed = block_text_key != inner.cached_block_text_key
            || arena_content != inner.cached_arena_id
                && arena_patch.is_none_or(|(base, patch)| {
                    *base != inner.cached_arena_id || patch.text_pass_changed
                });
        if text_source_changed || block_text_changed {
            // The viewport whose arena this one draws uploaded the same
            // text this frame (same document text, same wire set).
            let shared = arena_owner
                .filter(|owner| {
                    owner.cached_arena_id == arena_content
                        && owner
                            .cached_text_source
                            .as_ref()
                            .is_some_and(|source| Arc::ptr_eq(source, &vp.text_verts))
                })
                .map(crate::scene::pipeline::Pipeline::text_buffers)
                .or(text_donor);
            match shared {
                Some(text) => inner.share_text(text),
                None => {
                    inner.upload_text(device, queue, &vp.text_verts);
                    if block_text_changed {
                        // A view freezing layers draws the base's block
                        // text without the objects it hides, as its plain
                        // text.
                        inner.upload_block_text(
                            device,
                            queue,
                            &set.arena_wires[..],
                            self.base.as_ref().and_then(|(base, _)| base.hidden.as_deref()),
                            &set.draw_depths,
                        );
                    }
                }
            }
            inner.cached_block_text_key = block_text_key;
        }
        // Advance the source key even when an ordinary wire patch leaves
        // both document text and block-instance text unchanged.
        inner.cached_text_source = Some(Arc::clone(&vp.text_verts));
    }

    /// Face3D edge/fill buffers are world-space and selection-independent
    /// (upload_face3d takes no selection input), so they only change with
    /// the geometry or the 3D-fill toggle — never on a pan/orbit. Gating
    /// on its category sources plus the stable wire content id avoids
    /// rebuilding it when another entity category alone changes. Never
    /// retain `vp.wires` here: Scene needs unique ownership to splice a
    /// one-entity edit into the resident set.
    pub(super) fn upload_faces(
        &self,
        inner: &mut Pipeline,
        set: &ViewSet,
        solid_fill_active: bool,
        solid_visibility_key: u64,
    ) {
        let Self { device, queue, vp, .. } = *self;
        // 3D face fill requires *both* the doc-level FILLMODE *and* the
        // per-view Solid toggle. Hatches / wipeouts deliberately ignore
        // the view toggle so 2D fills stay on even when the user picks
        // the Wireframe overlay style.
        let face3d_fill_active = vp.fill_mode && !vp.view_wireframe;
        let face_pass_unchanged = vp.wire_patch.as_ref().is_some_and(|(base, patch)| {
            *base == inner.cached_face3d_key.0 && !patch.face_pass_changed
        });
        let face_source_changed = inner
            .cached_face3d_source
            .as_ref()
            .is_none_or(|source| !Arc::ptr_eq(source, &vp.face3d_wires));
        let face_depth_changed = inner
            .cached_face3d_depth_source
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .is_none_or(|source| !Arc::ptr_eq(&source, &set.draw_depths));
        let face_wire_changed =
            inner.cached_face3d_key.0 != vp.wire_content_id && !face_pass_unchanged;
        let face_fill_mode_changed = face3d_fill_active != inner.cached_face3d_key.1;
        let solid_fill_mode_changed = solid_fill_active != inner.cached_face3d_key.2;
        let solid_visibility_changed = solid_visibility_key != inner.cached_face3d_key.3;
        if face_source_changed
            || face_depth_changed
            || face_wire_changed
            || face_fill_mode_changed
            || solid_fill_mode_changed
            || solid_visibility_changed
        {
            if crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] face3d-upload-gate patch_present={} face_pass_changed={} source_changed={} depth_changed={} wire_id_changed={} fill_mode_changed={} solid_mode_changed={} visibility_changed={}",
                    vp.wire_patch.is_some(),
                    vp.wire_patch
                        .as_ref()
                        .is_none_or(|(_, patch)| patch.face_pass_changed),
                    face_source_changed,
                    face_depth_changed,
                    face_wire_changed,
                    face_fill_mode_changed,
                    solid_fill_mode_changed,
                    solid_visibility_changed,
                );
            }
            inner.upload_face3d(
                device,
                queue,
                FaceSource {
                    face3d_wires: &vp.face3d_wires[..],
                    all_wires: &set.wires[..],
                    show_2d_solid_fills: solid_fill_active,
                    view_dir: vp.view_dir,
                    depth_map: &set.draw_depths,
                },
                !face3d_fill_active,
            );
            inner.cached_face3d_source = Some(Arc::clone(&vp.face3d_wires));
            inner.cached_face3d_depth_source = Some(Arc::downgrade(&set.draw_depths));
        }
        inner.cached_face3d_key = (
            vp.wire_content_id,
            face3d_fill_active,
            solid_fill_active,
            solid_visibility_key,
        );
    }
}
