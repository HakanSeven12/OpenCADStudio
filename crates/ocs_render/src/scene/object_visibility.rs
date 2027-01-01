//! Objects hidden for a while (previews, editors, isolation) and the ones
//! highlighted under the cursor or a command.

use super::*;

impl Scene {
    /// True when a top-level entity must be omitted for a session-only object
    /// visibility command or an interactive replacement preview.
    pub fn entity_temporarily_hidden(&self, handle: Handle) -> bool {
        self.previews.preview_hidden.contains(&handle) || self.hidden_beside_grip_preview(handle)
    }

    /// The picture of a clipped image stays in view while a vertex of its
    /// boundary is dragged: the boundary is placed by what the picture shows.
    /// Its frame is drawn by the preview, as any dragged object's is.
    pub(super) fn picture_hidden(&self, entity: &EntityType) -> bool {
        let handle = entity.common().handle;
        let clipped = matches!(entity, EntityType::RasterImage(image)
            if crate::entities::raster_image::image_clip_polygon(image).is_some());
        if clipped {
            self.hidden_beside_grip_preview(handle)
        } else {
            self.entity_temporarily_hidden(handle)
        }
    }

    /// [`Self::entity_temporarily_hidden`] for every reason but a grip drag.
    fn hidden_beside_grip_preview(&self, handle: Handle) -> bool {
        (self.session.visibility.object_isolation.hides(handle) && !self.session.is_revealed(handle))
            || self.previews.command_preview_hidden.contains(&handle)
            || self.session.visibility.mtext_editor_hidden == Some(handle)
            || self.session.visibility.refedit_hidden == Some(handle)
            || self.parametrics.hidden_dynamic_dimensions.contains(&handle)
            || self.review_note_hidden(handle)
    }

    /// Replace the command-owned source hide set and refresh only handles whose
    /// visibility changed. An empty slice restores every source on completion.
    pub fn set_command_preview_hidden(&mut self, handles: &[Handle]) {
        let desired: HashSet<_> = handles.iter().copied().collect();
        if desired == self.previews.command_preview_hidden {
            return;
        }
        let changes: Vec<_> = self
            .previews.command_preview_hidden
            .symmetric_difference(&desired)
            .copied()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.previews.command_preview_hidden = desired;
        if !changes.is_empty() {
            // Visibility is a scene concern. Normal edit bookkeeping can
            // regenerate table pictures, prune fields and solve associations.
            let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
            if let Some(cache) = self.caches.dynamic_preview_cache.as_mut() {
                // Hiding the source for its overlay leaves the solve input intact.
                if cache.geometry_epoch == self.epochs.geometry_epoch {
                    cache.geometry_epoch = epoch;
                }
            }
            self.epochs.geometry_epoch = epoch;
            self.invalidate_projection_bounds();
            for (handle, _) in &changes {
                self.tessellation.tess_memo.borrow_mut().remove(handle);
                self.tessellation.resident_tess_memo.borrow_mut().remove(handle);
            }
            self.push_geometry_delta(epoch, changes, false);
        }
    }

    /// Hide only the source replaced by the MTEXT editor, independently from
    /// command previews and table-cell previews.
    pub fn set_mtext_editor_hidden(&mut self, handle: Option<Handle>) {
        if self.session.visibility.mtext_editor_hidden == handle {
            return;
        }
        let old = std::mem::replace(&mut self.session.visibility.mtext_editor_hidden, handle);
        self.refresh_single_hidden(old, handle);
    }

    /// Hide the reference REFEDIT checked out (`None` shows it again).
    pub fn set_refedit_hidden(&mut self, handle: Option<Handle>) {
        if self.session.visibility.refedit_hidden == handle {
            return;
        }
        self.caches.refedit_base.get_mut().take();
        let old = std::mem::replace(&mut self.session.visibility.refedit_hidden, handle);
        self.refresh_single_hidden(old, handle);
    }

    /// Redraw the entities a single-handle hide switched from `old` to `new`.
    fn refresh_single_hidden(&mut self, old: Option<Handle>, new: Option<Handle>) {
        let changes: Vec<_> = old
            .into_iter()
            .chain(new)
            .map(|h| (h, ChangeKind::Modified))
            .collect();
        if !changes.is_empty() {
            let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
            self.epochs.geometry_epoch = epoch;
            self.invalidate_projection_bounds();
            for (h, _) in &changes {
                self.tessellation.tess_memo.borrow_mut().remove(h);
                self.tessellation.resident_tess_memo.borrow_mut().remove(h);
            }
            self.push_geometry_delta(epoch, changes, false);
        }
    }

    /// Set (or clear) the previewed entity that renders with the selection
    /// highlight without joining the real selection. Only refreshes the GPU
    /// xray overlay (no re-tessellation).
    pub fn set_hover_highlight(&mut self, handle: Option<Handle>) {
        if self.highlights.hover_highlight == handle {
            return;
        }
        // Selectable groups roll over as one unit, matching click selection.
        // Exclude already-selected members because they already contribute to
        // the overlay and remain in the selected colour.
        //
        // The raw expansion of the new hover is computed once and stored
        // (`hover_expanded`); the old → new comparison reuses the stored old
        // expansion instead of re-running the group scan a second time, and
        // `hover_highlight_handles` (every rendered frame) reads the stored
        // set too.
        let expanded = handle
            .map(|handle| self.handles_expanded_for_selectable_groups(&[handle]))
            .unwrap_or_default();
        // (A \ S) != (B \ S) iff (A Δ B) \ S is non-empty: same answer as
        // building both difference sets, without either allocation.
        let selected = &self.session.selection_set.selected;
        let changed = self
            .highlights
            .hover_expanded
            .symmetric_difference(&expanded)
            .any(|handle| !selected.contains(handle));
        self.highlights.hover_highlight = handle;
        self.highlights.hover_expanded = expanded;
        if changed {
            self.bump_hover();
        }
    }

    /// Handles that currently contribute the rollover colour. The stored hover
    /// remains the picked member for hit-test/UI bookkeeping; rendering uses
    /// the stored group expansion (`hover_expanded`) — no per-frame scan.
    pub fn hover_highlight_handles(&self) -> HashSet<Handle> {
        let mut handles = self.highlights.hover_expanded.clone();
        handles.extend(self.highlights.constraint_hover_highlights.iter().copied());
        handles.extend(self.highlights.box_hover_highlights.iter().copied());
        handles.extend(self.previews.filter_preview_highlights.iter().copied());
        handles.extend(self.previews.command_highlights.iter().copied());
        handles
    }

    /// Cached interaction sets for [`crate::scene::view`]'s `ViewportData`:
    /// `(selected handles, hover handles, selected signature)` keyed by the
    /// bit-encoded `(selection_generation, hover_generation)`. Per rendered
    /// frame per viewport this used to rebuild a fresh selected-set clone,
    /// expand the hover set and hash the selection — idle CPU that scaled
    /// with the selection size even when nothing moved. Cache invalidation
    /// rides the two generations: selection mutations, sub-segment picks and
    /// table-cell picks bump the selection generation; hover / marquee /
    /// constraint / filter sets bump the hover one.
    pub(super) fn cached_viewport_interaction_sets(
        &self,
        show_interaction: bool,
    ) -> (
        std::sync::Arc<rustc_hash::FxHashSet<Handle>>,
        std::sync::Arc<rustc_hash::FxHashSet<Handle>>,
        u64,
    ) {
        let sel_key = self
            .session.selection_set.selection_generation
            .wrapping_mul(2)
            .wrapping_add(u64::from(!show_interaction));
        let hover_key = self
            .highlights.hover_generation
            .wrapping_mul(2)
            .wrapping_add(u64::from(!show_interaction));
        {
            let cache = self.tessellation.viewport_interaction_sets.borrow();
            if let Some((cached_sel, cached_hover, selected, hover, sig)) = cache.as_ref() {
                if *cached_sel == sel_key && *cached_hover == hover_key {
                    return (
                        std::sync::Arc::clone(selected),
                        std::sync::Arc::clone(hover),
                        *sig,
                    );
                }
            }
        }
        let selected = if show_interaction {
            let cells = self.session.table_cells_handle();
            self.session.selection_set.selected
                .iter()
                .copied()
                .filter(|handle| self.session.picked_segments(*handle).is_none())
                .filter(|handle| self.session.picked_parts(*handle).is_none())
                .filter(|handle| Some(*handle) != cells)
                .collect()
        } else {
            rustc_hash::FxHashSet::default()
        };
        let hover = if show_interaction {
            self.hover_highlight_handles()
        } else {
            rustc_hash::FxHashSet::default()
        };
        let sig = if show_interaction {
            self.selected_set_sig()
        } else {
            0
        };
        let selected = std::sync::Arc::new(selected);
        let hover = std::sync::Arc::new(hover);
        *self.tessellation.viewport_interaction_sets.borrow_mut() = Some((
            sel_key,
            hover_key,
            std::sync::Arc::clone(&selected),
            std::sync::Arc::clone(&hover),
            sig,
        ));
        (selected, hover, sig)
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn box_hover_highlights(&self) -> &HashSet<Handle> {
        &self.highlights.box_hover_highlights
    }

    /// Roll over everything a selection box still being drawn would catch,
    /// before the release commits it. An empty slice clears the preview.
    pub fn set_box_hover_highlights(&mut self, handles: &[Handle]) {
        self.set_box_hover_highlights_limited(handles, usize::MAX);
    }

    pub fn set_box_hover_highlights_limited(&mut self, handles: &[Handle], limit: usize) {
        // Over the limit the preview used to be dropped *entirely* — a huge
        // marquee gave no feedback at all (and expanding tens of thousands of
        // candidates per tick was pure waste). Cap to the limit instead,
        // sorted ascending by handle so the highlighted subset stays stable
        // across ticks instead of flickering with the hash-set order. Group
        // expansion can multiply the count, so the cap applies to the
        // expanded set too.
        let mut handles: Vec<Handle> = handles.to_vec();
        if handles.len() > limit {
            handles.sort_unstable_by_key(|handle| handle.value());
            handles.dedup();
            handles.truncate(limit);
        }
        let mut handles = if handles.is_empty() {
            HashSet::default()
        } else {
            self.handles_expanded_for_selectable_groups(&handles)
        };
        if handles.len() > limit {
            let mut ordered: Vec<Handle> = handles.iter().copied().collect();
            ordered.sort_unstable_by_key(|handle| handle.value());
            handles.clear();
            handles.extend(ordered[..limit].iter().copied());
        }
        if handles != self.highlights.box_hover_highlights {
            self.highlights.box_hover_highlights = handles;
            // Box preview only ever changes the marquee highlight; bumping the
            // selection generation would rebuild the committed selection's GPU
            // overlay on every ~16 ms tick.
            self.bump_hover();
        }
    }

    /// Highlight what a selection filter would find (#2611). Unlike the box
    /// preview, pointer moves don't clear it; an empty slice does.
    pub fn set_filter_preview_highlights(&mut self, handles: &[Handle]) {
        let handles: HashSet<Handle> = handles.iter().copied().collect();
        if handles != self.previews.filter_preview_highlights {
            self.previews.filter_preview_highlights = handles;
            self.bump_hover();
        }
    }

    /// Highlight what the running command points out; an empty slice clears it.
    pub fn set_command_highlights(&mut self, handles: &[Handle]) {
        if handles.len() == self.previews.command_highlights.len()
            && handles.iter().all(|handle| self.previews.command_highlights.contains(handle))
        {
            return;
        }
        self.previews.command_highlights = handles.iter().copied().collect();
        self.bump_hover();
    }

    pub fn set_constraint_hover_highlights(
        &mut self,
        references: &[crate::scene::parametric_constraints::ParametricRef],
    ) {
        let mut references = references.to_vec();
        references.dedup();
        if references == self.highlights.constraint_hover_refs {
            return;
        }

        let mut handles = HashSet::default();
        let mut wires = Vec::new();
        for reference in &references {
            let Some(segment) = reference.segment_index() else {
                handles.insert(reference.entity);
                continue;
            };
            let Some(entity) = self.session.document.get_entity(reference.entity) else {
                continue;
            };
            let Some(mut curve) = crate::entities::curve::entity_curve(entity) else {
                handles.insert(reference.entity);
                continue;
            };
            let Some(segment_curve) = curve.curve.segments().into_iter().nth(segment) else {
                continue;
            };
            curve.curve = segment_curve;
            let mut wire = WireModel::solid_f64(
                format!("{}constraint-segment:{}:{segment}", WireModel::HALO_PREFIX, reference.entity.value()),
                curve.tessellate(8.0),
                WireModel::hover(),
                false,
            );
            wire.set_fixed_screen_width(2.0);
            wires.push(wire);
        }

        self.highlights.constraint_hover_refs = references;
        self.highlights.constraint_hover_highlights = handles;
        self.highlights.constraint_hover_wires = wires;
        self.bump_hover();
    }

    /// Keep the current selection visible and temporarily filter every other
    /// top-level object. Block-definition children are intentionally not added
    /// here: an isolated INSERT remains a complete visible block instance.
    pub fn isolate_selected(&mut self) {
        if self.session.selection_set.selected.is_empty() {
            return;
        }
        let keep = self.session.selection_set.selected.clone();
        let active_block = self.interaction_block_handle();
        let hidden = &self.session.visibility.object_isolation.hidden;
        let should_hide = |handle: Handle| !handle.is_null() && !keep.contains(&handle) && !hidden.contains(&handle);

        let hide = if active_block.is_null() || self.entity_block_map().is_empty() {
            // Imported files can omit ownership entirely. Preserve the same
            // legacy admission rule as rendering when no reverse map exists.
            self.session.document.entities()
                .filter_map(|entity| {
                    let common = entity.common();
                    (should_hide(common.handle) && self.belongs_to_visible_block(
                        common.handle, common.owner_handle, active_block,
                    )).then_some(common.handle)
                })
                .collect::<Vec<_>>()
        } else {
            let record = self.session.document.block_records.iter()
                .find(|record| record.handle == active_block);
            let listed = record.map_or(&[][..], |record| record.entity_handles.as_slice());
            let members = self.block_members();
            let owned = members.1.get(&active_block).map_or(&[][..], Vec::as_slice);
            let mut hide = HashSet::default();
            for &handle in owned {
                if should_hide(handle) && self.session.document.get_entity(handle).is_some_and(|entity| {
                    entity.common().owner_handle == active_block || listed.is_empty()
                }) {
                    hide.insert(handle);
                }
            }
            for &handle in listed {
                if should_hide(handle) && self.session.document.get_entity(handle).is_some_and(|entity| {
                    entity.common().owner_handle.is_null()
                }) {
                    hide.insert(handle);
                }
            }
            hide.into_iter().collect()
        };
        self.session.visibility.object_isolation.hidden.extend(hide.iter().copied());
        self.session.visibility.object_isolation.keep = Some(keep);
        self.publish_object_visibility(hide, true);
    }

    /// Temporarily hide the current selection without changing any entity
    /// property in the document.
    pub fn hide_selected(&mut self) {
        if self.session.selection_set.selected.is_empty() {
            return;
        }
        let hidden = &mut self.session.visibility.object_isolation.hidden;
        let changed = self.session.selection_set.selected.iter().copied()
            .filter(|handle| hidden.insert(*handle))
            .collect();
        self.session.selection_set.selected.clear();
        self.session.selection_set.selected_order.clear();
        self.session.bump_selection_set();
        self.publish_object_visibility(changed, true);
    }

    /// Show only the requested objects hidden by HIDEOBJECTS. During isolation,
    /// leave the isolate filter in place.
    pub fn unhide_objects(&mut self, handles: &[Handle]) -> usize {
        if self.session.visibility.object_isolation.keep.is_some() {
            return 0;
        }
        let hidden = &mut self.session.visibility.object_isolation.hidden;
        let changed: Vec<_> = handles.iter().copied().filter(|handle| hidden.remove(handle)).collect();
        let count = changed.len();
        self.publish_object_visibility(changed, false);
        count
    }

    /// Clear every session-only object visibility filter.
    pub fn end_isolation(&mut self) {
        let state = std::mem::take(&mut self.session.visibility.object_isolation);
        self.publish_object_visibility(state.hidden.into_iter().collect(), false);
    }

    /// Restore session visibility from undo or redo using the same redraw path.
    pub fn restore_object_isolation(&mut self, state: &ObjectIsolationState) {
        let old = &self.session.visibility.object_isolation.hidden;
        let only_hides = old.is_subset(&state.hidden);
        let changed = old.symmetric_difference(&state.hidden).copied().collect();
        self.session.visibility.object_isolation = state.clone();
        self.publish_object_visibility(changed, only_hides);
    }

    pub(super) fn publish_object_visibility(&mut self, handles: Vec<Handle>, only_hides: bool) {
        if handles.is_empty() {
            return;
        }
        // Constraint glyph placement reads the same session visibility gate.
        self.bump_constraints_epoch();
        let changes = handles.into_iter().map(|handle| (handle, ChangeKind::Modified)).collect();
        self.publish_visibility_delta(changes, only_hides.then(Vec::new));
    }

    /// Top-level objects of the current space that the drawing itself saves
    /// as invisible (`EntityCommon::invisible`, DXF 60) — e.g. objects another
    /// CAD program hid with HIDEOBJECTS and wrote to the file. Only objects
    /// owned by the space count: inside block definitions (and in the block
    /// editor) the flag drives dynamic-block visibility states.
    pub fn persisted_hidden_objects(&self) -> Vec<Handle> {
        if self.block_edit.block_edit_block.is_some() {
            return Vec::new();
        }
        let space = self.interaction_block_handle();
        if space.is_null() {
            return Vec::new();
        }
        self.session.document
            .entities()
            .filter(|entity| {
                let common = entity.common();
                common.invisible
                    && !common.handle.is_null()
                    && self.belongs_to_visible_block(common.handle, common.owner_handle, space)
            })
            .map(|entity| entity.common().handle)
            .collect()
    }

    /// True when UNISOLATEOBJECTS has something to show: a session filter
    /// from ISOLATEOBJECTS / HIDEOBJECTS, or objects saved as invisible in
    /// the current space.
    pub fn has_hidden_objects(&self) -> bool {
        if self.session.visibility.object_isolation.is_active() {
            return true;
        }
        let space = if self.block_edit.block_edit_block.is_some() {
            Handle::NULL
        } else {
            self.interaction_block_handle()
        };
        if let Some((epoch, cached_space, any)) = self.caches.persisted_hidden_cache.get() {
            if cached_space == space {
                if epoch == self.epochs.geometry_epoch {
                    return any;
                }
                // The status bar asks on every frame and the answer is a
                // scan of every object in the space. Fold the edits since
                // the cached answer instead where they cannot change it:
                // with no hidden object before, only an edited object that
                // is now hidden can make one; with one before, only adds
                // leave it standing. Anything else scans again.
                if let Some(changes) = self.replay_since(epoch) {
                    let unchanged = if any {
                        changes
                            .iter()
                            .all(|(_, kind)| matches!(kind, ChangeKind::Added))
                    } else {
                        changes.iter().all(|(handle, _)| {
                            self.session.document
                                .get_entity(*handle)
                                .is_none_or(|entity| !entity.common().invisible)
                        })
                    };
                    if unchanged {
                        self.caches.persisted_hidden_cache
                            .set(Some((self.epochs.geometry_epoch, space, any)));
                        return any;
                    }
                }
            }
        }
        let any = !self.persisted_hidden_objects().is_empty();
        self.caches.persisted_hidden_cache
            .set(Some((self.epochs.geometry_epoch, space, any)));
        any
    }

    /// Clear the saved invisible flag of every object
    /// [`Self::persisted_hidden_objects`] reports. Returns each changed
    /// object's previous state for undo.
    pub fn show_persisted_hidden_objects(&mut self) -> Vec<(Handle, Arc<EntityType>)> {
        let mut originals = Vec::new();
        for handle in self.persisted_hidden_objects() {
            let Some(original) = self.session.document.get_entity_arc(handle) else {
                continue;
            };
            if let Some(entity) = self.session.document.get_entity_mut(handle) {
                entity.common_mut().invisible = false;
                originals.push((handle, original));
            }
        }
        let changes: Vec<_> = originals
            .iter()
            .map(|(handle, _)| (*handle, ChangeKind::Modified))
            .collect();
        if !changes.is_empty() {
            self.bump_constraints_epoch();
            self.bump_entities(&changes);
        }
        originals
    }

    /// A newly opened/replaced document starts with no session visibility.
    /// Persisted `EntityCommon::invisible` values stay untouched and continue
    /// to serve file/dynamic-block visibility. Covers LAYWALK too: the walk
    /// is a session override, never a drawing property.
    pub fn reset_transient_visibility(&mut self) {
        self.session.visibility.block_visibility_reveal = false;
        self.session.visibility.object_isolation = ObjectIsolationState::default();
        self.session.visibility.revealed.clear();
        self.session.visibility.layer_walk = LayerWalkState::default();
        self.previews.preview_hidden.clear();
        self.previews.command_preview_hidden.clear();
        self.session.visibility.mtext_editor_hidden = None;
        self.session.visibility.refedit_hidden = None;
        self.clear_refedit_placements();
        // What else names objects by handle: the next drawing can have the
        // same handles for other objects (#5965).
        self.session.visibility.visibility_states.clear();
        self.session.visibility.reference_only = Default::default();
        self.session.visibility.attached_graphics = Default::default();
        self.session.visibility.raised = Default::default();
        self.session.visibility.text_halos = Default::default();
        self.session.visibility.model_hidden = Default::default();
        self.session.visibility.model_shown = None;
        self.session.erased_dictionaries.clear();
        self.session.native_edits.forget(self.epochs.document_epoch());
        self.caches.refedit_base.get_mut().take();
    }
}
