//! The wires a view draws: its source set, recoloured, split at the sheet's
//! viewports and freed of its 3D faces, or the shared base with an overlay.

use super::*;
use crate::scene::paper::SheetSplit;
use crate::scene::WireGpuPatch;

/// The wires of a view and what they came from.
pub(super) struct ViewWires {
    /// The wires without the 3D faces, which `face3d` holds.
    pub(super) all: Arc<Vec<WireModel>>,
    pub(super) face3d: Arc<Vec<WireModel>>,
    pub(super) points: Arc<crate::scene::point_table::PointTable>,
    /// Wire-buffer content id for the upload gate.
    pub(super) content_id: u64,
    pub(super) patch: Option<(u64, Arc<WireGpuPatch>)>,
    pub(super) arena_base: Option<ArenaBase>,
    /// The set as the scene holds it, before the plot styles, and its
    /// generation.
    pub(super) source: Arc<Vec<WireModel>>,
    pub(super) source_gen: u64,
    pub(super) sheet_split: Option<SheetSplit>,
    /// The objects on layers frozen in this viewport.
    pub(super) vp_frozen: rustc_hash::FxHashSet<Handle>,
    /// The point clouds this view alone does not show.
    pub(super) concealed: crate::scene::hidden_clouds::HiddenClouds,
    pub(super) look: Arc<crate::scene::cloud_look::CloudLook>,
}

impl Scene {
    /// `None` when the view has nothing to draw: the pass over the viewports
    /// of a sheet without objects there.
    pub(super) fn view_wires(&self, view: &ViewFrame<'_>) -> Option<ViewWires> {
        let inst = view.inst;
        let (source, wire_source) = self.view_wire_source(inst);
        let WireSet { wires: base_arc, points } = source;
        // Which source paid, and for how many wires: the four branches are
        // very different amounts of work and the cumulative stage line cannot
        // tell them apart.
        if let Some(started) = view.clock.0 {
            crate::perf_record!(
                "[perf] vp-wires {:>7.2}ms source={} wires={}",
                started.elapsed().as_secs_f64() * 1000.0,
                wire_source,
                base_arc.len(),
            );
        }
        view.clock.mark("wires");
        let source_gen = self.tessellation.last_model_wire_gen.get();
        let styled_fill_source = Arc::clone(&base_arc);
        // The point clouds this view alone does not show.
        let concealed = inst.tile_idx.map(|tile| self.hidden_clouds_of(tile)).unwrap_or_default();
        let look = inst.tile_idx.map(|tile| self.cloud_look_of(tile)).unwrap_or_default();
        // A content viewport of a sheet that displays its plot styles draws
        // the shared base, recoloured once for every view, and an overlay of
        // its own (`view_arena_base`): only the overlay needs recolouring.
        // Its set is left as it is here and recoloured whole further down
        // only if the viewport draws it itself. Recolouring every
        // viewport's whole set kept a copy of the model per viewport.
        let overlay_styling = self.display_plot_style().is_some()
            && !inst.paper_sheet
            && inst.tile_idx.is_none()
            && inst.handle != document::Handle::NULL
            && !self.is_bounded_model_source(&styled_fill_source)
            && crate::scene::wire_gpu_patch_enabled();
        let (base_arc, styled_gen) = if overlay_styling {
            (base_arc, source_gen)
        } else {
            self.display_styled_wires(base_arc, source_gen)
        };
        self.tessellation.last_model_wire_gen.set(styled_gen);
        let points = self.display_styled_points(points);
        view.clock.mark("styled");
        // A sheet with entities after the first content viewport in draw order
        // draws in two passes, under and over the viewports.
        let sheet_split = self.sheet_split_for(inst, view.show_interaction);
        if inst.sheet_over && sheet_split.is_none() {
            return None;
        }
        let (base_arc, points) = self.sheet_half(base_arc, points, sheet_split.as_ref(), inst.sheet_over);
        // Wire-buffer content id for the upload gate. Preview / interim wires
        // are NOT part of this buffer anymore (they go in a separate per-frame
        // overlay buffer below), so the base id is the source's stable content
        // gen — a drag or camera move never re-uploads the base wire set.
        let wire_content_id = match &sheet_split {
            Some(split) => (styled_gen ^ split.key.wrapping_mul(0x9E37_79B9_7F4A_7C15))
                .wrapping_mul(2)
                .wrapping_add(u64::from(inst.sheet_over)),
            None => styled_gen,
        };
        // The frames of the point clouds this view does not show leave a copy
        // of the set, under an id of its own.
        let concealing = inst.tile_idx.and_then(|tile| self.wires_without_hidden_clouds(tile, &base_arc));
        let (base_arc, wire_content_id, concealing) = match concealing {
            Some((wires, sig)) => (wires, (wire_content_id ^ sig.rotate_left(13)).wrapping_mul(0x9E37_79B9_7F4A_7C15), true),
            None => (base_arc, wire_content_id, false),
        };
        let wire_patch = if sheet_split.is_some() || concealing {
            None
        } else {
            self.model_wire_patch_for(wire_content_id)
        };
        let (face3d_wires, other_arc) = self.split_faces(&base_arc, wire_content_id, wire_patch.as_ref());
        // Without its 3D faces the set drawn is a copy of the source set, and
        // the patch's index edits address the source: a selected object was
        // found nowhere and showed no highlight. Rebuild the index instead.
        let wire_patch = if Arc::ptr_eq(&other_arc, &base_arc) {
            wire_patch
        } else {
            wire_patch.map(|(base, patch)| (base, patch.for_derived_set()))
        };
        // Base wire set — the cached `other` Arc directly, never cloned to
        // append overlays. Preview / interim wires ride in their own small
        // per-frame buffer so the (potentially huge) base buffer stays resident
        // and unchanged while a command preview or grip drag is live.
        let all_wires = other_arc;
        view.clock.mark("split");
        // Per-viewport frozen-layer set for a paper content viewport. Content
        // viewports hide special fills, media, meshes and lights on VP-frozen
        // layers too, matching the already-filtered resident wire set.
        // Computed once here and shared with the arena-base build below,
        // which previously recomputed it identically per frame.
        let vp_frozen: rustc_hash::FxHashSet<Handle> = if view.is_content_viewport() {
            self.viewport_hidden_handles(inst.handle)
        } else {
            rustc_hash::FxHashSet::default()
        };
        let arena_base = (!inst.paper_sheet
            && sheet_split.is_none()
            && !self.is_bounded_model_source(&styled_fill_source)
            && crate::scene::wire_gpu_patch_enabled())
        .then(|| {
            // The base holds the frames this view leaves out.
            let clouds = if concealing { concealed.iter().copied().collect() } else { Default::default() };
            self.view_arena_base(inst, &all_wires, wire_content_id, &vp_frozen, &clouds, overlay_styling)
        })
        .flatten();
        // The set left unstyled above: drawn by the viewport itself after all,
        // it is recoloured whole; over the base, only its 3D faces, which the
        // face pass draws from it. The two halves of the split are recoloured
        // apart, under keys of their own when the split took faces out.
        let (all_wires, face3d_wires, wire_content_id, wire_patch) = if overlay_styling {
            let split = !Arc::ptr_eq(&all_wires, &base_arc);
            let faces_key = wire_content_id.rotate_left(17) ^ 0xFACE_3D00_0000_0001;
            let face3d_wires = if face3d_wires.is_empty() {
                face3d_wires
            } else {
                self.display_styled_wires(face3d_wires, faces_key).0
            };
            if arena_base.is_some() {
                (all_wires, face3d_wires, wire_content_id, None)
            } else {
                let key = if split { wire_content_id.rotate_left(29) ^ 0x0711_E450_0000_0001 } else { wire_content_id };
                let (wires, gen) = self.display_styled_wires(all_wires, key);
                self.tessellation.last_model_wire_gen.set(gen);
                (wires, face3d_wires, gen, None)
            }
        } else {
            (all_wires, face3d_wires, wire_content_id, wire_patch)
        };
        Some(ViewWires {
            all: all_wires,
            face3d: face3d_wires,
            points,
            content_id: wire_content_id,
            patch: wire_patch,
            arena_base,
            source: styled_fill_source,
            source_gen,
            sheet_split,
            vp_frozen,
            concealed,
            look,
        })
    }

    /// The wires and points of the pass a split sheet draws: over its viewports
    /// or under them. A sheet that is not split keeps the whole set.
    fn sheet_half(
        &self,
        base_arc: Arc<Vec<WireModel>>,
        points: Arc<crate::scene::point_table::PointTable>,
        sheet_split: Option<&SheetSplit>,
        over: bool,
    ) -> (Arc<Vec<WireModel>>, Arc<crate::scene::point_table::PointTable>) {
        let base_arc = match sheet_split {
            Some(split) => self.caches.paper_sheet_split_cache.borrow_mut().wires.part(
                &base_arc,
                split.key,
                over,
                |w| split.is_over_name(&w.name),
            ),
            None => base_arc,
        };
        let points = match sheet_split {
            Some(split) => self.split_points(points, split, over),
            None => points,
        };
        (base_arc, points)
    }

    /// The set of the scene a view draws, and the name of its source.
    fn view_wire_source(&self, inst: &ViewportInstance) -> (WireSet, &'static str) {
        let full = inst.screen_rect;
        // Normal editing uses camera-independent resident wires. In
        // read-only low-memory mode a Model view can use a padded region
        // instead. Both stamp a stable generation while their contents
        // match, so the GPU upload, Face3D split and SDF gather can be reused.
        let (source, wire_source): (WireSet, &'static str) = if let Some(tile_idx) = inst.tile_idx {
            let aspect = if full.height > 0.0 {
                full.width / full.height
            } else {
                1.0
            };
            (
                self.bounded_model_wires(&inst.camera, aspect)
                    .map(WireSet::from)
                    .unwrap_or_else(|| {
                        self.model_tile_wires_arc(tile_idx, &inst.camera, aspect, full.height)
                    }),
                "tile",
            )
        } else if inst.paper_sheet {
            // The sheet renders the paper block's own entities + viewport
            // borders — NOT the projected viewport content (the GPU content
            // viewports draw that themselves).
            (self.paper_sheet_wires_arc(), "sheet")
        } else if inst.handle == document::Handle::NULL {
            (self.entity_wires_arc(), "entity")
        } else {
            (
                self.model_wires_for_viewport_arc(inst.handle, full.height),
                "viewport",
            )
        };
        let source = if inst.paper_sheet {
            source
        } else {
            let viewport = (inst.tile_idx.is_none() && !inst.handle.is_null()).then_some(inst.handle);
            self.wires_seen_by(source, &inst.camera, viewport)
        };
        (source, wire_source)
    }

    /// Split Face3D wires from the rest. The split is content-only (keyed
    /// by the wire-set content id), so while the geometry is unchanged it's
    /// memoized rather than re-walking every wire (handle lookup + clone)
    /// each frame — for every source, since all ids are stable now.
    fn split_faces(
        &self,
        base_arc: &Arc<Vec<WireModel>>,
        wire_content_id: u64,
        wire_patch: Option<&(u64, Arc<WireGpuPatch>)>,
    ) -> (Arc<Vec<WireModel>>, Arc<Vec<WireModel>>) {
        let cached = {
            self.caches.split_cache
                .borrow()
                .get(&wire_content_id)
                .cloned()
        };
        let inherited_empty = if let Some((base, patch)) = wire_patch {
            if patch.face_pass_changed {
                None
            } else {
                self.caches.split_cache
                    .borrow()
                    .get(base)
                    .filter(|(_, others, _)| others.is_none())
                    .cloned()
            }
        } else {
            None
        };
        let incremental = if cached.is_none() && inherited_empty.is_none() {
            wire_patch.and_then(|(base, patch)| {
                if patch.face_pass_changed || patch.rebuild_handle_index || patch.changes.len() != 1
                    || patch.index_edits.len() != 1
                {
                    return None;
                }
                let previous = self.caches.split_cache.borrow_mut().remove(base)?;
                patch_face3d_split(previous, base_arc, patch)
            })
        } else {
            None
        };
        if incremental.is_some() && crate::perf::enabled() {
            crate::perf_record!("[perf] face3d-split-patch hit=true");
        }
        let (fa, oa, face_slots) = cached
            .or(inherited_empty)
            .or(incremental)
            .unwrap_or_else(|| self.split_faces_of(base_arc));
        // Keep enough entries for one frame, while bounding whole-set copies.
        let cap = self.frame_wire_set_count() + 1;
        let mut cache = self.caches.split_cache.borrow_mut();
        if !cache.contains_key(&wire_content_id) && cache.len() > cap {
            cache.clear();
        }
        cache.entry(wire_content_id)
            .or_insert_with(|| (fa.clone(), oa.clone(), face_slots));
        (fa, oa.unwrap_or_else(|| Arc::clone(base_arc)))
    }

    /// No Face3D wire at all (pure 2-D drawings, mesh imports):
    /// "others" would be a wire-for-wire copy of the base set —
    /// mark it `None` and use the base set directly instead of
    /// duplicating it (#358). The base Arc itself must not be
    /// stored in the cache (see the `split_cache` field docs).
    pub(in crate::scene::view::render) fn split_faces_of(&self, base_arc: &Arc<Vec<WireModel>>) -> crate::scene::FaceWireSplit {
        if !self.has_face3d() {
            (Arc::new(Vec::new()), None, Arc::new(Vec::new()))
        } else {
            let face3d_handles: rustc_hash::FxHashSet<u64> = self
                .session.document
                .entities()
                .filter_map(|e| match e {
                    EntityType::Face3D(f) => Some(f.common.handle.value()),
                    _ => None,
                })
                .collect();
            if face3d_handles.is_empty() {
                (Arc::new(Vec::new()), None, Arc::new(Vec::new()))
            } else if base_arc.iter().any(|w| {
                w.name
                    .parse::<u64>()
                    .ok()
                    .is_some_and(|v| face3d_handles.contains(&v))
            }) {
                let (f, o, slots) = split_face3d_wires_with_slots(base_arc, &face3d_handles);
                (Arc::new(f), Some(Arc::new(o)), Arc::new(slots))
            } else {
                (Arc::new(Vec::new()), None, Arc::new(Vec::new()))
            }
        }
    }
}
