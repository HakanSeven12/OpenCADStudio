//! Which objects the shown space, its layers and a layer walk let through.

use super::*;

impl Scene {
    /// Block rendered by model-content viewports. Paper layout entities belong
    /// only to the sheet viewport; floating paper viewports always show model
    /// space. BEDIT is the sole exception and renders the edited block itself.
    pub(super) fn content_render_block_handle(&self) -> Handle {
        self.block_edit.block_edit_block
            .filter(|block| !block.is_null())
            .unwrap_or_else(|| self.model_space_block_handle())
    }

    pub(super) fn render_scene_root(&self, block: Handle) -> render_graph::SceneRoot {
        let role = if self.block_edit.block_edit_block == Some(block) {
            render_graph::BlockRootRole::DefinitionEdit
        } else if block == self.model_space_block_handle() {
            render_graph::BlockRootRole::ModelSpace
        } else {
            render_graph::BlockRootRole::PaperSpace
        };
        render_graph::SceneRoot::Block(render_graph::BlockRoot {
            record: block,
            role,
        })
    }

    pub fn interaction_block_handle(&self) -> Handle {
        if self.block_edit.block_edit_block.is_none() && self.session.active_viewport.is_some() {
            self.model_space_block_handle()
        } else {
            self.current_layout_block_handle()
        }
    }

    pub(super) fn interaction_viewport_frozen_layers(&self) -> Option<&[Handle]> {
        if self.block_edit.block_edit_block.is_some() {
            return None;
        }
        let handle = self.session.active_viewport?;
        match self.session.document.get_entity(handle) {
            Some(EntityType::Viewport(viewport)) => Some(&viewport.frozen_layers),
            _ => None,
        }
    }

    pub(super) fn interaction_space_key(&self) -> u64 {
        let base = self.interaction_space_base_key();
        // Fold the session LAYWALK set in like the viewport freeze fold:
        // render caches keyed here must never reuse an un-walked build.
        let walk = Self::layer_walk_sig(self.interaction_layer_walk());
        base ^ walk.rotate_left(11)
    }

    /// The space identity WITHOUT any walk: block ^ viewport ^ per-viewport
    /// freeze. `LayerWalkState` entries are keyed by this value, so a walk
    /// can be set or cleared without ever moving the key it lives under.
    /// During block edit the viewport is ignored, so a walk stored under this
    /// key applies to the edited block space — matching the other gates.
    pub(super) fn interaction_space_base_key(&self) -> u64 {
        let block = self.interaction_block_handle().value();
        let viewport = self
            .session.active_viewport
            .filter(|_| self.block_edit.block_edit_block.is_none())
            .map_or(0, |handle| handle.value());
        let frozen = self
            .interaction_viewport_frozen_layers()
            .map_or(0, |layers| {
                layers
                    .iter()
                    .fold(layers.len() as u64, |signature, handle| {
                        signature ^ handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    })
            });
        block ^ viewport.rotate_left(29) ^ frozen.rotate_left(47)
    }

    /// Order-independent signature of an optional walk set, folded like the
    /// frozen-set folds so iteration order cannot change a cache key. `None`
    /// and the empty set differ: a hide-everything walk never aliases the
    /// un-walked key.
    pub(super) fn layer_walk_sig(walk: Option<&HashSet<Handle>>) -> u64 {
        let Some(visible) = walk else {
            return 0;
        };
        visible
            .iter()
            .fold(visible.len() as u64 + 1, |signature, handle| {
                signature ^ handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15)
            })
    }

    /// Whether the user works on the Model tab: in no sheet, no viewport of one
    /// and no block being edited.
    fn on_model_tab(&self) -> bool {
        self.session.current_layout == "Model"
            && self.session.active_viewport.is_none()
            && self.block_edit.block_edit_block.is_none()
    }

    /// The walk set governing the current interaction space, if any, with the
    /// layers plugins hide on the Model tab left out of it there. An
    /// empty set is a valid walk (it hides every layered entity).
    pub(super) fn interaction_layer_walk(&self) -> Option<&HashSet<Handle>> {
        // Asked once per entity by every visibility gate: without any walk,
        // skip the space key, whose layout lookup scans every object.
        let visibility = &self.session.visibility;
        if visibility.layer_walk.visible.is_empty() && visibility.model_shown.is_none() {
            return None;
        }
        // What plugins hide is for the screen: a plot has only the walk.
        let plotting = self.tessellation.plotting.get();
        if visibility.model_shown.is_some() && !plotting && self.on_model_tab() {
            return visibility.model_shown.as_ref();
        }
        if visibility.layer_walk.visible.is_empty() {
            return None;
        }
        visibility.layer_walk
            .visible
            .get(&self.interaction_space_base_key())
    }

    /// Walk set for a render of `block` seen through `viewport` (`None` =
    /// the sheet / tiles directly). Only the current interaction space
    /// carries a walk: a graph that serves a foreign viewport or an export
    /// pass must keep drawing the un-walked content.
    pub fn render_space_layer_walk(
        &self,
        block: Handle,
        viewport: Option<Handle>,
    ) -> Option<&HashSet<Handle>> {
        let walk = self.interaction_layer_walk()?;
        let interaction_viewport = self
            .session.active_viewport
            .filter(|_| self.block_edit.block_edit_block.is_none());
        if viewport.filter(|handle| !handle.is_null()) != interaction_viewport {
            return None;
        }
        (block == self.interaction_block_handle()).then_some(walk)
    }

    /// Signature of the walk `block` itself is shown through, outside any
    /// viewport: the part of a list's key that tells walks apart.
    pub(super) fn view_walk_sig(&self, block: Handle) -> u64 {
        Self::layer_walk_sig(self.render_space_layer_walk(block, None))
    }

    /// Public handle on the key the LAYWALK state is stored under (see
    /// `interaction_space_base_key`): stable with and without an active walk,
    /// so the app can set / clear / compare space identities.
    /// The space as picking fills sees it: what the fills of block references
    /// and the fill pick index are built from. An entered viewport counts
    /// through its frozen layers, the layer walk and the scale it shows, not
    /// by itself, so a viewport freezing nothing reuses the model's (built
    /// while the drawing opened) instead of walking every reference again on
    /// the first hover in it (~115 ms).
    pub(super) fn interaction_fill_space_key(&self) -> u64 {
        let frozen = self.interaction_viewport_frozen_layers().map_or(0, |layers| {
            layers.iter().fold(layers.len() as u64, |signature, handle| {
                signature ^ handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15)
            })
        });
        let walk = Self::layer_walk_sig(self.interaction_layer_walk());
        let scale = self.interaction_annotation_scale_handle().map_or(0, |handle| handle.value());
        self.interaction_block_handle().value()
            ^ frozen.rotate_left(47)
            ^ walk.rotate_left(11)
            ^ scale.rotate_left(23)
            ^ u64::from(self.annotation_all_visible()).rotate_left(5)
            ^ u64::from(self.display_settings.annotation_scale.to_bits()).rotate_left(37)
    }

    pub fn interaction_space_key_pub(&self) -> u64 {
        self.interaction_space_base_key()
    }

    /// The entity handles of the block record being interacted with: model
    /// space, or the current layout's paper-space block. Per-layer actions
    /// (LAYWALK's zoom and select) work on this set, never on block-definition
    /// geometry.
    pub fn interaction_space_handles(&self) -> Vec<Handle> {
        let block = self.interaction_block_handle();
        self.session.document
            .block_records
            .iter()
            .find(|record| record.handle == block)
            .map(|record| record.entity_handles.clone())
            .unwrap_or_default()
    }

    /// Whether the current interaction space is walked.
    pub fn layer_walk_active_for_current_space(&self) -> bool {
        self.session.visibility.layer_walk
            .visible
            .contains_key(&self.interaction_space_base_key())
    }

    /// Convenience clone of the current space's walk set for snapshot/undo-free restores.
    pub fn current_space_walk_visible(&self) -> Option<HashSet<Handle>> {
        self.session.space_layer_walk(self.interaction_space_base_key())
            .cloned()
    }

    /// `wires` without what blocks draw on the layers `walk` leaves out. A
    /// block definition is shared by every space, so the walk cannot be built
    /// into it and its lines on those layers come along with each reference.
    pub(super) fn without_walked_out_members(
        &self,
        wires: Vec<WireModel>,
        walk: &HashSet<Handle>,
    ) -> Vec<WireModel> {
        let layers = &self.session.document.layers;
        let known = RefCell::new(HashMap::<String, bool>::default());
        let walked_out = |layer: &str| {
            // Layer 0 defers to the layer of the reference, as in
            // `block_member_layer_hidden`.
            if crate::scene::view::render::is_effective_layer_zero(layer) {
                return false;
            }
            if let Some(&out) = known.borrow().get(layer) {
                return out;
            }
            let out = layers
                .get(layer)
                .is_some_and(|record| !walk.contains(&record.handle));
            known.borrow_mut().insert(layer.to_string(), out);
            out
        };
        let shown = |wires: &[WireModel]| {
            crate::scene::model::instance_model::without_layers_in_copies(wires, walked_out)
        };
        if self.session.visibility.revealed.is_empty() {
            return shown(&wires).unwrap_or(wires);
        }
        // What the Selection Sets palette reveals shows whatever the walk says.
        wires
            .chunk_by(|a, b| a.name == b.name)
            .flat_map(|run| {
                let revealed = Self::handle_from_wire_name(&run[0].name)
                    .is_some_and(|handle| self.session.is_revealed(handle));
                (!revealed)
                    .then(|| shown(run))
                    .flatten()
                    .unwrap_or_else(|| run.to_vec())
            })
            .collect()
    }

    /// True when the current space's walk hides this layer — the predicate
    /// every visibility gate ANDs in next to its off/frozen test. No set,
    /// or a layer outside any space (unknown record), never hides.
    pub fn layer_walk_hidden(&self, layer: Option<&document::tables::layer::Layer>) -> bool {
        let Some(layer) = layer else {
            return false;
        };
        self.interaction_layer_walk()
            .is_some_and(|walk| !walk.contains(&layer.handle))
    }

    pub(super) fn interaction_layer_frozen(&self, layer: &str) -> bool {
        // The interaction-space LAYWALK hides layers like a VP freeze would,
        // so every per-viewport-freeze consumer honours it through this gate.
        if self.layer_walk_hidden(self.session.document.layers.get(layer)) {
            return true;
        }
        let Some(frozen) = self.interaction_viewport_frozen_layers() else {
            return false;
        };
        self.session.document
            .layers
            .get(layer)
            .is_some_and(|record| frozen.contains(&record.handle))
    }

    /// Whether a top-level object in the current space can be picked right
    /// now. Mirrors the visibility predicate the resident wire build uses, so
    /// a selection command can never add an object the canvas does not draw.
    pub fn entity_pickable(&self, handle: Handle) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return false;
        };
        let frozen = self.interaction_viewport_frozen_layers().unwrap_or_default();
        self.entity_pickable_in_view(
            handle,
            entity,
            |handle| frozen.contains(&handle),
            || (self.pick_annotation_scale(), self.annotation_all_visible()),
        )
    }

    pub(super) fn pick_annotation_scale(&self) -> Option<Handle> {
        if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        }
    }

    pub(super) fn entity_pickable_in_view(
        &self,
        handle: Handle,
        entity: &EntityType,
        frozen: impl Fn(Handle) -> bool,
        annotation: impl FnOnce() -> (Option<Handle>, bool),
    ) -> bool {
        let c = entity.common();
        if matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_)) {
            return false;
        }
        if self.display_entity_invisible(c) || self.entity_temporarily_hidden(handle) {
            return false;
        }
        let layer = self.session.document.layers.get(&c.layer);
        if (layer
            .map(|l| l.flags.off || l.flags.frozen)
            .unwrap_or(false)
            || self.layer_walk_hidden(layer))
            && !self.session.is_revealed(handle)
        {
            return false;
        }
        if frozen(c.handle) || layer.is_some_and(|layer| frozen(layer.handle)) {
            return false;
        }
        let (scale, all_visible) = annotation();
        !crate::scene::annotative::annotative_offscale_for(
            &self.session.document,
            c,
            scale,
            all_visible,
        )
    }

    /// True when `layer` is turned off or frozen — entities on it never render.
    /// Whether `entity`'s own layer is turned off. A block reference there
    /// still draws its members on layers that are on, but it is not selected,
    /// nor kept selected, as nothing on an off layer is.
    pub(crate) fn on_layer_turned_off(&self, entity: &EntityType) -> bool {
        self.session
            .document
            .layers
            .get(&entity.common().layer)
            .is_some_and(|layer| layer.flags.off)
    }

    /// Also true when the current space's LAYWALK set omits it: every hatch /
    /// fill / mesh consumer funnels through here, so the walk hides them too.
    pub(super) fn layer_hidden(&self, layer: &str) -> bool {
        layer_hidden_in(&self.session.document, self.interaction_layer_walk(), layer)
    }

    /// Handles hidden inside content viewport `vp`: its VP-frozen layers plus
    /// model-space references bound to another viewport (Inventor drawing
    /// views overlap in model space; each is drawn only in its own viewport).
    /// Entity and layer handles never collide, so both ride the same set and
    /// its cache signature.
    pub fn viewport_hidden_handles(&self, vp: Handle) -> HashSet<Handle> {
        let mut hidden: HashSet<Handle> = match self.session.document.get_entity(vp) {
            Some(EntityType::Viewport(v)) => v.frozen_layers.iter().copied().collect(),
            _ => HashSet::default(),
        };
        if self
            .session.document
            .classes
            .get_by_name("ACIDBLOCKREFERENCE")
            .is_some()
        {
            hidden.extend(
                self.view_rep_references()
                    .iter()
                    .filter(|(_, bound)| *bound != vp)
                    .map(|&(handle, _)| handle),
            );
        }
        hidden
    }

    /// Model-space INSERTs carrying a view-representation binding, cached for
    /// the current geometry epoch. Any entity add/remove/modify bumps the
    /// epoch, so a new or rebound reference is picked up on the next call; the
    /// model-space block handle is part of the key because a structure-only
    /// undo can swap it without touching geometry.
    fn view_rep_references(&self) -> Arc<Vec<(Handle, Handle)>> {
        let model = self.model_space_block_handle();
        if let Some((epoch, cached_model, references)) =
            self.caches.view_rep_reference_cache.borrow().as_ref()
        {
            if *epoch == self.epochs.geometry_epoch && *cached_model == model {
                return Arc::clone(references);
            }
        }
        let references: Vec<(Handle, Handle)> = self
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(insert) if insert.common.owner_handle == model => insert
                    .view_rep_handle
                    .map(|bound| (insert.common.handle, bound)),
                _ => None,
            })
            .collect();
        let references = Arc::new(references);
        *self.caches.view_rep_reference_cache.borrow_mut() =
            Some((self.epochs.geometry_epoch, model, Arc::clone(&references)));
        references
    }

    /// True when `layer`'s handle is in a content viewport's per-viewport
    /// frozen-layer set (VP freeze). Mirrors the wire path's test in
    /// [`Scene::resident_entity_visible`] so fills / images / meshes hide on the
    /// same layers wires do. `None` / empty set → never frozen.
    pub(super) fn layer_frozen_in(&self, layer: &str, frozen: Option<&HashSet<Handle>>) -> bool {
        // LAYWALK rides the same gate: consumers of VP freeze (fills, plot
        // fills, meshes) hide walked-out layers as if the viewport froze them.
        if self.layer_walk_hidden(self.session.document.layers.get(layer)) {
            return true;
        }
        match frozen {
            Some(fz) if !fz.is_empty() => self
                .session.document
                .layers
                .get(layer)
                .map(|l| fz.contains(&l.handle))
                .unwrap_or(false),
            _ => false,
        }
    }

    /// Order-independent signature of a per-viewport frozen-layer set, so
    /// viewports that freeze the same layers share one cached filtered fill /
    /// image / mesh set. Matches the fold the resident wire cache uses.
    pub(super) fn frozen_layers_sig(frozen: &HashSet<Handle>) -> u64 {
        let mut sig: u64 = frozen.len() as u64;
        for h in frozen.iter() {
            sig ^= h.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        sig
    }

    pub(super) fn viewport_style_key(&self, viewport: Option<Handle>) -> u64 {
        let Some(viewport) = viewport.filter(|handle| handle.is_valid()) else {
            return 0;
        };
        let stale = self
            .caches.viewport_style_override_cache
            .borrow()
            .as_ref()
            .map(|(epoch, _)| *epoch != self.epochs.geometry_epoch)
            .unwrap_or(true);
        if stale {
            use document::objects::KnownXRecordKind;
            let kinds = [
                KnownXRecordKind::LayerViewportAlphaOverride,
                KnownXRecordKind::LayerViewportColorOverride,
                KnownXRecordKind::LayerViewportLinetypeOverride,
                KnownXRecordKind::LayerViewportLineweightOverride,
            ];
            let mut overridden = HashSet::default();
            for layer in self.session.document.layers.iter() {
                for kind in kinds {
                    overridden.extend(
                        self.session.document
                            .layer_viewport_overrides(layer.handle, kind)
                            .into_iter()
                            .map(|(handle, _)| handle),
                    );
                }
            }
            *self.caches.viewport_style_override_cache.borrow_mut() =
                Some((self.epochs.geometry_epoch, overridden));
        }
        let overrides = self
            .caches
            .viewport_style_override_cache
            .borrow()
            .as_ref()
            .is_some_and(|(_, overridden)| overridden.contains(&viewport));
        if overrides {
            viewport.value()
        } else {
            0
        }
    }

    /// True when `handle`'s entity sits on a locked layer, or is a point cloud
    /// locked on its own. Locked objects stay visible and snappable, and
    /// selectable unless PICKLOCKED is off; mutation paths must skip them.
    pub fn is_layer_locked(&self, handle: Handle) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return false;
        };
        is_locked_point_cloud(entity)
            // Shown for a grading record that stays as it is.
            || super::grading::kept_as_record(&self.session.document, handle)
            || (self
                .session.document
                .layers
                .get(&entity.common().layer)
                .is_some_and(|l| l.is_locked())
                && !self.session.is_revealed(handle))
            // REFEDIT with "Lock objects not in working set": only the
            // working set can be edited.
            || (self.session.visibility.refedit_lock
                && self
                    .session.visibility.refedit_keep
                    .as_ref()
                    .is_some_and(|keep| !keep.contains(&handle)))
    }

    /// API v18 selectable-custom owner-stamp flag. Unlike reference-only,
    /// this never affects hit-testing or ordinary selection.
    pub fn native_edit_disabled(&self, handle: Handle) -> bool {
        self.session.document
            .get_entity(handle)
            .is_some_and(crate::entities::owner_stamp::native_edit_disabled)
    }

    /// Each object drawn in the current space that `keep` accepts, once, as a
    /// `(handle, entity)` clone for a modify command's working copy. Only the
    /// resident wire names are read and block copies stay unexpanded: one
    /// object can own many wires, and cloning per expanded wire copied a large
    /// drawing many times over when the command started (#1978).
    pub fn visible_entities_for_edit(
        &self,
        keep: impl Fn(&EntityType) -> bool + Sync,
    ) -> Vec<(Handle, EntityType)> {
        use crate::par::prelude::*;
        // The set picks read in this space (the active viewport's model
        // wires in MSPACE): on a sheet the drawn composite projects every
        // viewport's model content, seconds and gigabytes for a handle list.
        let wires = self.whole_hit_test_wires();
        let mut seen: HashSet<Handle> = HashSet::default();
        let handles: Vec<Handle> = wires
            .handles()
            .filter(|handle| seen.insert(*handle))
            .collect();
        // Cloned side by side: TRIM, OFFSET and the like copy every drawn
        // object of a large drawing when they start.
        let document = &self.session.document;
        handles
            .par_iter()
            .filter_map(|&handle| {
                let entity = document.get_entity(handle).filter(|e| keep(e))?;
                Some((handle, entity.clone()))
            })
            .collect()
    }
}
