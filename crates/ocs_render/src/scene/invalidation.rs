use super::*;

#[derive(Clone, Copy)]
enum GeometryReplay {
    All,
    Spatial,
    Interaction,
}

impl GeometryReplay {
    fn changes(self, delta: &GeometryDelta) -> impl Iterator<Item = (Handle, ChangeKind)> + '_ {
        let handles = match self {
            Self::Spatial | Self::Interaction if delta.viewport_camera_only => Some(&[][..]),
            Self::Spatial if delta.visibility_only => Some(&[][..]),
            Self::Interaction => delta.hide_pick_replacements.as_deref(),
            _ => None,
        };
        let changes = if handles.is_some() {
            &[]
        } else {
            delta.changes.as_slice()
        };
        handles
            .into_iter()
            .flatten()
            .copied()
            .map(|handle| (handle, ChangeKind::Modified))
            .chain(changes.iter().copied())
    }
}

/// How long the geometry rests before views ask for levels of detail.
pub(crate) const GEOMETRY_QUIET_MS: u128 = 300;

/// Whether two states of an entity differ at most in their reactors.
fn same_but_reactors(before: &EntityType, after: &EntityType) -> bool {
    if before.common().reactors == after.common().reactors {
        return before == after;
    }
    let mut before = before.clone();
    before.common_mut().reactors.clone_from(&after.common().reactors);
    before == *after
}

impl Scene {
    /// Push one delta onto the journal, evicting the oldest past the cap and
    /// raising the floor so a consumer that fell behind falls back to a full
    /// rebuild. Every `geometry_epoch` bump must call this exactly once so the
    /// journal never has a gap (a gap would let a consumer serve stale geometry).
    pub fn push_geometry_delta(
        &self,
        epoch: u64,
        changes: Vec<(Handle, ChangeKind)>,
        full: bool,
    ) {
        // Only a direct reversal of a layer hide can use its visible blocks.
        self.caches.model_layer_restore.borrow_mut().take();
        let pending_categories = std::mem::take(&mut *self.tessellation.pending_removed_categories.borrow_mut());
        let removed_categories = if full {
            HashMap::default()
        } else {
            let mut removed = HashMap::default();
            for &(handle, kind) in &changes {
                if let Some(&bits) = pending_categories.get(&handle) {
                    if matches!(kind, ChangeKind::Removed) {
                        removed.insert(handle, bits);
                    }
                }
            }
            removed
        };
        let mut ring = self.tessellation.geometry_deltas.borrow_mut();
        ring.push_back(GeometryDelta {
            epoch,
            changes,
            removed_categories,
            full,
            visibility_only: false,
            viewport_camera_only: false,
            hide_pick_replacements: None,
        });
        while ring.len() > GEOMETRY_JOURNAL_CAP {
            if let Some(ev) = ring.pop_front() {
                self.tessellation.geometry_journal_floor.set(ev.epoch);
            }
        }
    }

    /// Coalesce the exact set of handles that changed between a consumer's
    /// last-synced epoch and now, or `None` if the range can't be replayed
    /// (a spanned `full` delta, or the consumer fell off the end of the ring) —
    /// in which case the consumer must rebuild from scratch. Added+Removed of the
    /// same handle cancel; otherwise the last change wins.
    pub fn replay_since(&self, last_epoch: u64) -> Option<Vec<(Handle, ChangeKind)>> {
        self.replay_changes_since(last_epoch, GeometryReplay::All)
    }

    pub(super) fn replay_spatial_changes_since(
        &self,
        last_epoch: u64,
    ) -> Option<Vec<(Handle, ChangeKind)>> {
        self.replay_changes_since(last_epoch, GeometryReplay::Spatial)
    }

    pub(super) fn replay_interaction_changes_since(
        &self,
        last_epoch: u64,
    ) -> Option<Vec<(Handle, ChangeKind)>> {
        self.replay_changes_since(last_epoch, GeometryReplay::Interaction)
    }

    pub(super) fn visibility_changes_only_since(&self, last_epoch: u64) -> bool {
        last_epoch >= self.tessellation.geometry_journal_floor.get()
            && self.tessellation.geometry_deltas
                .borrow()
                .iter()
                .filter(|delta| delta.epoch > last_epoch)
                .all(|delta| !delta.full && delta.visibility_only)
    }

    pub(super) fn view_masks_only_since(&self, last_epoch: u64) -> bool {
        last_epoch >= self.tessellation.geometry_journal_floor.get()
            && self.tessellation.geometry_deltas.borrow().iter()
                .filter(|delta| delta.epoch > last_epoch)
                .all(|delta| {
                    !delta.full
                        && (delta.viewport_camera_only
                            || (delta.visibility_only && delta.changes.is_empty()))
                })
    }

    fn replay_changes_since(
        &self,
        last_epoch: u64,
        mode: GeometryReplay,
    ) -> Option<Vec<(Handle, ChangeKind)>> {
        // Anything at or below the floor was evicted — can't catch up.
        if last_epoch < self.tessellation.geometry_journal_floor.get() {
            return None;
        }
        let ring = self.tessellation.geometry_deltas.borrow();
        let mut state: HashMap<Handle, ChangeKind> = HashMap::default();
        let mut deltas = ring.iter().filter(|d| d.epoch > last_epoch).peekable();
        if let Some(d) = deltas.peek() {
            if d.visibility_only && !d.full && d.epoch == self.epochs.geometry_epoch {
                // Visibility records already contain unique handles.
                return Some(mode.changes(d).collect());
            }
        }
        for d in deltas {
            if d.full {
                return None;
            }
            for (h, k) in mode.changes(d) {
                use ChangeKind::*;
                match (state.get(&h).copied(), k) {
                    (None, k) => {
                        state.insert(h, k);
                    }
                    // Added then removed within the window ⇒ never existed.
                    (Some(Added), Removed) => {
                        state.remove(&h);
                    }
                    // Added stays Added even after later coordinate edits.
                    (Some(Added), _) => {}
                    // Removed then re-added ⇒ treat as a modify (exists, re-tess).
                    (Some(Removed), Added) => {
                        state.insert(h, Modified);
                    }
                    // Removal dominates a prior modify.
                    (Some(Modified), Removed) => {
                        state.insert(h, Removed);
                    }
                    (Some(Record), k) => {
                        state.insert(h, k);
                    }
                    (Some(Removed), _) => {}
                    (Some(Modified), _) => {}
                }
            }
        }
        Some(state.into_iter().collect())
    }

    /// Whether this entity contributes glyphs to the SDF text buffer, so a
    /// change to it must invalidate the cached text vertices. Every entity whose
    /// `to_render` can emit a `GlyphRun` belongs here — miss one and its glyphs
    /// linger after an erase and fail to appear after an add.
    pub fn entity_affects_text_cache(&self, entity: &EntityType) -> bool {
        if matches!(
            entity,
            EntityType::Text(_)
                | EntityType::MText(_)
                | EntityType::Dimension(_)
                | EntityType::MultiLeader(_)
                | EntityType::Leader(_)
                | EntityType::Table(_)
                | EntityType::Tolerance(_)
                | EntityType::AttributeEntity(_)
                | EntityType::AttributeDefinition(_)
                | EntityType::Insert(_)
        ) {
            return true;
        }
        // Extended entities that draw their own glyph runs.
        if let EntityType::Extended(extended) = entity {
            // A tag draws its texts, and the block it shows may hold some.
            if extended.data.toolset_record().is_some_and(|(_, data)| data.dxf_name == "AEC_MVBLOCK_REF") {
                return true;
            }
            if matches!(
                extended.data,
                document::entities::ExtendedEntityData::ArcAlignedText(_)
                    | document::entities::ExtendedEntityData::RemoteText(_)
                    | document::entities::ExtendedEntityData::GeoPositionMarker(_)
            ) {
                return true;
            }
        }
        // A raster reference it cannot resolve draws the saved path as a glyph
        // run in place of the picture (`RasterImage::to_render`), so its
        // broken-reference placeholder lives in the text buffer; a resolvable
        // one contributes only its frame. Same memoised probe the converter
        // uses, so the two cannot disagree — and keeping it a probe rather than
        // a blanket type match keeps a working image's grip-drag from
        // rebuilding every glyph in the drawing on each mouse move.
        if let EntityType::RasterImage(image) = entity {
            let path = image.file_path.trim();
            if !path.is_empty() && crate::scene::model::image_model::resolve_image(path).is_none() {
                return true;
            }
        }
        // Complex-linetype glyphs ride the host entity's wire.
        let lt = crate::scene::view::render::linetype_name_for(&self.session.document, entity);
        crate::catalog::linetypes::resolve_complex_lt(&self.session.document, lt).is_some()
    }

    /// Stage the cache categories an entity belongs to before erase removes the
    /// only cheap way to classify it. The next Removed geometry delta consumes
    /// this entry; even a zero mask is meaningful ("known plain geometry").
    pub fn remember_removed_cache_categories(&self, handle: Handle) {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return;
        };
        let mut bits = 0u16;
        if crate::scene::annotative::is_annotative(&self.session.document, entity) {
            bits |= CACHE_CATEGORY_ANNOTATIVE;
        }
        if self.models.hatches.contains_key(&handle) {
            bits |= CACHE_CATEGORY_HATCH | CACHE_CATEGORY_INTERACTION;
        }
        if matches!(entity, EntityType::Wipeout(_))
            || self.session.visibility.attached_graphics.masks_with(handle)
        {
            bits |= CACHE_CATEGORY_WIPEOUT;
        }
        if self.affects_image_cache(handle) {
            bits |= CACHE_CATEGORY_IMAGE;
        }
        let is_insert = matches!(entity, EntityType::Insert(_));
        let is_section = matches!(
            entity,
            EntityType::Extended(extended) if matches!(
                extended.data,
                document::entities::ExtendedEntityData::SectionObject(_)
            )
        );
        if self.models.meshes.contains_key(&handle)
            || self.models.block_meshes.contains_key(&handle)
            || is_insert
            || is_section
        {
            bits |= CACHE_CATEGORY_MESH | CACHE_CATEGORY_INTERACTION;
        }
        if is_insert {
            bits |= CACHE_CATEGORY_INSERT_HATCH;
        }
        if self.entity_affects_text_cache(entity) {
            bits |= CACHE_CATEGORY_TEXT;
        }
        self.tessellation.pending_removed_categories
            .borrow_mut()
            .insert(handle, bits);
    }

    /// True when a per-category derived cache synced at `cached_epoch` remains
    /// valid. Adds/edits are classified from live state; removals use the tiny
    /// pre-erase category mask stored in the journal. Thus deleting a LINE no
    /// longer rebuilds every hatch/image/mesh/text cache merely because its type
    /// became unknowable after removal.
    /// Whether `handle` draws as an image. A modified image whose model was
    /// dropped (an underlay turned off) is still one: the cached image list
    /// that holds it must be rebuilt (#2839).
    pub fn is_image_entity(&self, handle: Handle) -> bool {
        self.models.images.contains_key(&handle)
            || matches!(
                self.session.document.get_entity(handle),
                Some(
                    EntityType::RasterImage(_) | EntityType::Ole2Frame(_) | EntityType::Underlay(_)
                )
            )
    }

    pub(super) fn affects_image_cache(&self, handle: Handle) -> bool {
        // An INSERT can change the placement of a raster in its definition.
        self.is_image_entity(handle)
            || (!self.models.images.is_empty()
                && matches!(
                    self.session.document.get_entity(handle),
                    Some(EntityType::Insert(_))
                ))
    }

    pub fn category_cache_valid(
        &self,
        cached_epoch: u64,
        category: u16,
        in_category: impl Fn(Handle) -> bool,
    ) -> bool {
        self.category_cache_valid_with_kind(cached_epoch, category, |handle, _| in_category(handle))
    }

    pub(super) fn category_cache_valid_with_kind(
        &self,
        cached_epoch: u64,
        category: u16,
        in_category: impl FnMut(Handle, ChangeKind) -> bool,
    ) -> bool {
        cached_epoch == self.epochs.geometry_epoch
            || (self.category_unchanged_since(cached_epoch, category, in_category)
                && self.draw_depths_kept_since(cached_epoch))
    }

    /// Whether no object of the category came, went or changed. For what holds
    /// no draw depths: those can move without any object changing.
    pub(super) fn category_unchanged_since(
        &self,
        cached_epoch: u64,
        category: u16,
        mut in_category: impl FnMut(Handle, ChangeKind) -> bool,
    ) -> bool {
        if cached_epoch < self.tessellation.geometry_journal_floor.get() {
            return false;
        }
        let ring = self.tessellation.geometry_deltas.borrow();
        for delta in ring.iter().filter(|delta| delta.epoch > cached_epoch) {
            if delta.full {
                return false;
            }
            for &(handle, kind) in &delta.changes {
                match kind {
                    ChangeKind::Removed => {
                        let Some(bits) = delta.removed_categories.get(&handle) else {
                            return false;
                        };
                        if bits & category != 0 {
                            return false;
                        }
                    }
                    ChangeKind::Added | ChangeKind::Modified if in_category(handle, kind) => {
                        return false;
                    }
                    ChangeKind::Added | ChangeKind::Modified | ChangeKind::Record => {}
                }
            }
        }
        true
    }

    /// Whether every depth handed out at `last_epoch` still holds. Additions
    /// that find no room left in the draw order move the depths of objects the
    /// journal does not name, so a list that bakes them (images, fills, masks)
    /// has to ask.
    pub(super) fn draw_depths_kept_since(&self, last_epoch: u64) -> bool {
        self.draw_depth_map();
        last_epoch >= self.epochs.draw_depths_moved_epoch.get()
    }

    /// Whether the per-entity draw-order labels can be replayed since
    /// `last_epoch`. Add/Remove keep every existing label stable; only a full
    /// structural delta (DRAWORDER, file/layout/block rebuild, journal overflow)
    /// requires consumers to regenerate their depth-bearing data.
    pub fn draw_ranks_stable(&self, last_epoch: u64) -> bool {
        self.replay_since(last_epoch).is_some()
    }

    /// True when no text-bearing entity changed since `last_epoch`, so cached SDF
    /// glyphs stay valid. Text comes from Text / MText / Dimension / MultiLeader /
    /// Leader / Table / Tolerance / attributes (incl. ATTDEF), from block
    /// references (their baked text moves with the instance), and from a raster
    /// image whose reference cannot be resolved (it draws the saved path in place
    /// of the picture) — an edit or removal of any of those invalidates it; a
    /// plain line / arc / polyline edit does not. See
    /// [`Scene::entity_affects_text_cache`], which classifies both directions:
    /// live entities for an add/edit, the pre-erase category mask for a removal.
    pub fn text_unchanged(&self, last_epoch: u64) -> bool {
        self.category_cache_valid(last_epoch, CACHE_CATEGORY_TEXT, |handle| {
            self.session.document
                .get_entity(handle)
                .is_some_and(|entity| self.entity_affects_text_cache(entity))
        })
    }

    /// Report the exact handles a mutation changed. Folds the memo drop and the
    /// epoch bump so a call site can't bump geometry without recording what
    /// changed — the delta lets every derived cache patch per-handle instead of
    /// re-walking the whole drawing. Blocks are untouched (`block_epoch` stays),
    /// so this is for top-level entity add / edit / erase, not block-defn edits.
    /// Begin capturing before-images for a delta-undo entry. Pair with
    /// [`Scene::take_undo_recording`]. Only entity-only commands — whose
    /// mutations flow through the five primitives (add / update / erase /
    /// transform / copy) and that touch no layers / objects / block records —
    /// may use this; anything else must fall back to a full history snapshot.
    pub fn begin_undo_recording(&mut self) {
        self.session.undo_recording = Some(UndoRecording::default());
    }

    /// Record the pre-mutation image of `handle` (first touch wins). `before`
    /// is `None` for a freshly added entity. No-op when not recording — the
    /// callers guard with [`Scene::is_recording_undo`] so the clone is skipped
    /// entirely on the common (no-recording) path.
    #[doc(hidden)]
    pub fn record_undo_before(&mut self, handle: Handle, before: Option<Arc<EntityType>>) {
        self.session.record_undo_before(handle, before);
    }

    /// Record one parametric-constraint scope's whole-set image before its first
    /// mutation within the open recording (first touch wins) — e.g. ERASE
    /// about to remove some of a scope's constraints via
    /// `refresh_parametric_constraints`'s deletion policy. `parametric_constraints`
    /// lives on `Scene`, outside `document`/`document.objects`, so neither
    /// `record_undo_before` nor `record_undo_object_before` ever sees this
    /// change on their own.
    pub fn record_undo_parametric_constraints_before(
        &mut self,
        scope: parametric_constraints::ParametricScope,
        before: parametric_constraints::ParametricConstraintSet,
    ) {
        if let Some(rec) = self.session.undo_recording.as_mut() {
            if !rec.parametric_constraints_before.contains_key(&scope) {
                rec.parametric_constraints_order.push(scope);
                rec.parametric_constraints_before.insert(scope, before);
            }
        }
    }

    /// Record a reference-only designation's value before its first change
    /// within the open delta recording (API v9). The designation set lives on
    /// `Scene`, outside the document, so it needs its own channel — like
    /// the parametric-constraint directory above — for undo to restore the
    /// designation together with the entity it belongs to. First touch wins.
    pub fn record_undo_reference_designation_before(&mut self, handle: Handle) {
        if let Some(recording) = self.session.undo_recording.as_mut() {
            if !recording
                .reference_designations_before
                .iter()
                .any(|(recorded, _)| *recorded == handle)
            {
                let before = self.session.visibility.reference_only.is_marked(handle);
                recording
                    .reference_designations_before
                    .push((handle, before));
            }
        }
    }

    /// Re-apply one side of an entity delta to the document. For each
    /// `(handle, before, after)`, install the chosen `target` — `before` when
    /// `undo`, `after` on redo: overwrite the entity in place, re-insert it with
    /// its original handle, or remove it. Returns the exact per-handle change
    /// list; derived-cache reseeding and the geometry bump are deferred so a
    /// multi-step undo/redo can process each final handle only once.
    pub fn apply_entity_delta(
        &mut self,
        entities: &[(Handle, Option<Arc<EntityType>>, Option<Arc<EntityType>>)],
        undo: bool,
    ) -> Vec<(Handle, ChangeKind)> {
        self.apply_entity_delta_reading(
            entities,
            undo,
            &crate::entities::host_records::read_by_program,
        )
    }

    /// [`Self::apply_entity_delta`], with `read` telling which applications'
    /// extended data can show in the drawing or its panels. An entity that
    /// differs in other extended data only is reported as [`ChangeKind::Record`].
    pub fn apply_entity_delta_reading(
        &mut self,
        entities: &[(Handle, Option<Arc<EntityType>>, Option<Arc<EntityType>>)],
        undo: bool,
        read: &dyn Fn(&str) -> bool,
    ) -> Vec<(Handle, ChangeKind)> {
        if entities.iter().any(|(_, before, after)| {
            before
                .as_deref()
                .is_some_and(|entity| matches!(entity, EntityType::Light(_)))
                || after
                    .as_deref()
                    .is_some_and(|entity| matches!(entity, EntityType::Light(_)))
        }) {
            self.caches.lighting_cache.borrow_mut().clear();
        }
        let mut changes: Vec<(Handle, ChangeKind)> = Vec::with_capacity(entities.len());
        let mut graph_removal = false;
        let mut layout_blocks = None;
        for (h, before, after) in entities {
            let target = if undo { before } else { after };
            let existed = self.session.document.get_entity(*h).is_some();
            match target {
                Some(ent) => {
                    if existed {
                        let kind = match self.session.document.get_entity(*h) {
                            Some(current)
                                if crate::entities::host_records::differ_only_in_foreign_records(
                                    &self.session.document,
                                    current,
                                    ent,
                                    read,
                                ) =>
                            {
                                ChangeKind::Record
                            }
                            _ => ChangeKind::Modified,
                        };
                        let _ = self.session.document.replace_entity_arc(*h, Arc::clone(ent));
                        changes.push((*h, kind));
                    } else {
                        // Removal keeps the original block membership in place;
                        // restoring only the flat storage avoids an O(all block
                        // members) scan and cannot duplicate the owner link.
                        let _ = self.session.document.restore_entity_arc(Arc::clone(ent));
                        changes.push((*h, ChangeKind::Added));
                    }
                }
                None => {
                    if existed {
                        if !graph_removal {
                            let owner = self
                                .session
                                .document
                                .get_entity(*h)
                                .map_or(Handle::NULL, |entity| entity.common().owner_handle);
                            graph_removal = !owner.is_null()
                                && !layout_blocks
                                    .get_or_insert_with(|| self.session.layout_block_handles())
                                    .contains(&owner);
                        }
                        self.remember_removed_cache_categories(*h);
                        self.session.document.remove_entity_arc(*h);
                        changes.push((*h, ChangeKind::Removed));
                    }
                }
            }
        }

        crate::entities::layout_sheet::sync_layout_viewports(
            &mut self.session.document,
            changes
                .iter()
                .filter(|(_, kind)| matches!(kind, ChangeKind::Added | ChangeKind::Removed))
                .map(|(handle, _)| *handle),
        );
        // History replay can apply an entity removal the designation channels
        // predate (an "added" side rolled back). Sweep so the set never keeps
        // an entry for an absent entity; exact designations come right after
        // this from the delta's own channel.
        if !self.session.visibility.reference_only.is_empty() {
            self.session.visibility.reference_only.retain_present(&self.session.document);
        }
        // Replay of drawn objects keeps the index as an edit does (dropping
        // it cost a 560 ms rebuild on the next frame of a large drawing);
        // removing from a definition changes the block graph.
        if graph_removal {
            self.invalidate_dependency_index();
        } else if !changes.is_empty() {
            self.note_dependency_changes(&changes);
            self.invalidate_association_hints();
        }

        changes
    }

    /// Whether a changed entity carries a centre association; the hint then
    /// says so from here on.
    fn note_center_carriers(&self, changes: &[(Handle, ChangeKind)]) -> bool {
        let any = changes.iter().any(|(handle, _)| {
            self.session.document.get_entity(*handle).is_some_and(|entity| {
                crate::scene::centerline::entity_has_center_association(entity)
                    || crate::entities::centermark::entity_has_center_association(entity)
            })
        });
        if any {
            self.content_hints.has_associative_centers.set(Some(true));
        }
        any
    }

    /// Check changed entities and scan the document only when the hint is unknown.
    pub fn associative_centers_possible(&self, changes: &[(Handle, ChangeKind)]) -> bool {
        if self.note_center_carriers(changes) {
            return true;
        }
        if let Some(known) = self.content_hints.has_associative_centers.get() {
            return known;
        }
        // Undetermined: settle it with one pass over the drawing, then never
        // again for this document.
        let any = self.session.document.entities().any(|entity| {
            crate::scene::centerline::entity_has_center_association(entity)
                || crate::entities::centermark::entity_has_center_association(entity)
        });
        self.content_hints.has_associative_centers.set(Some(any));
        any
    }

    /// Fast check for whether any OLE2FRAME entities exist in the document.
    pub fn has_ole_frames(&self) -> bool {
        if let Some(known) = self.content_hints.has_ole_frames.get() {
            return known;
        }
        let any = self
            .session.document
            .entities()
            .any(|e| matches!(e, EntityType::Ole2Frame(_)));
        self.content_hints.has_ole_frames.set(Some(any));
        any
    }

    /// Fast check for whether any Underlay entities exist in the document.
    /// `point_cloud::any_definition`, remembered until the geometry epoch
    /// or the object count changes.
    pub fn has_point_cloud_definition(&self) -> bool {
        let key = (self.epochs.geometry_epoch, self.session.document.objects.len());
        if let Some((epoch, len, any)) = self.content_hints.point_cloud_definition.get() {
            if (epoch, len) == key {
                return any;
            }
        }
        let any = crate::scene::model::point_cloud::any_definition(&self.session.document);
        self.content_hints.point_cloud_definition.set(Some((key.0, key.1, any)));
        any
    }

    pub fn has_underlays(&self) -> bool {
        if let Some(known) = self.content_hints.has_underlays.get() {
            return known;
        }
        let any = self
            .session.document
            .entities()
            .any(|e| matches!(e, EntityType::Underlay(_)));
        self.content_hints.has_underlays.set(Some(any));
        any
    }

    /// Fast check for whether any section object exists in the document.
    pub fn has_section_objects(&self) -> bool {
        if let Some(known) = self.content_hints.has_section_objects.get() {
            return known;
        }
        let any = self.session.document.entities().any(is_section_object);
        self.content_hints.has_section_objects.set(Some(any));
        any
    }

    /// Fast check for whether any table exists in the document.
    pub fn has_tables(&self) -> bool {
        if let Some(known) = self.content_hints.has_tables.get() {
            return known;
        }
        let any = self
            .session.document
            .entities()
            .any(|e| matches!(e, EntityType::Table(_)));
        self.content_hints.has_tables.set(Some(any));
        any
    }

    /// The profile's display settings, as what is being gathered takes them.
    /// The fades of locked layers (LAYLOCKFADECTL) and references
    /// (XDWGFADECTL) are for the screen: a plot leaves them out.
    pub(in crate::scene) fn display_options(&self) -> cache::block_cache::DisplayOptions {
        let options = cache::block_cache::DisplayOptions {
            off_plan: self.tessellation.off_plan.get(),
            ..self.display_settings.display_options
        };
        if self.tessellation.plotting.get() {
            cache::block_cache::DisplayOptions { layer_lock: 0, xref: 0, ..options }
        } else {
            options
        }
    }

    /// Until the returned guard goes, lines and texts are gathered for a plot
    /// ([`Self::display_options`]).
    pub(in crate::scene) fn plotting(&self) -> impl Drop + '_ {
        struct Back<'a>(&'a std::cell::Cell<bool>, bool);
        impl Drop for Back<'_> {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let plotting = &self.tessellation.plotting;
        Back(plotting, plotting.replace(true))
    }

    /// Whether wire sets must be kept per background: some colour in them
    /// depends on it past what the shaders resolve (`resolve_bg`) — a fade
    /// toward it (locked layers, references, REFEDIT, COUNT). Otherwise one
    /// set (and one GPU copy) serves the Model view and every sheet alike.
    /// The block editor's reveal mode is left out: it fades only the objects
    /// it reveals, while it lasts, and switching it would rebuild every block
    /// definition.
    pub fn sets_follow_background(&self) -> bool {
        let document = &self.session.document;
        let options = self.display_options();
        self.highlights.count_display.is_some()
            || self.session.visibility.refedit_keep.is_some()
            || (options.layer_lock > 0 && document.layers.iter().any(|layer| layer.is_locked()))
            || (options.xref > 0
                && document
                    .block_records
                    .iter()
                    .any(|record| record.flags.is_xref || record.flags.is_xref_overlay))
    }

    /// [`Self::key_bg`] for the base set ([`Scene::model_base_wires`]), which
    /// leaves locked layers and references to the overlays.
    pub(crate) fn key_bg_base(&self, bg: [f32; 4]) -> [f32; 4] {
        if self.highlights.count_display.is_some() || self.session.visibility.refedit_keep.is_some() {
            bg
        } else {
            [-1.0; 4]
        }
    }

    /// What fades toward the background: locked layers and, with XDWGFADECTL
    /// on, references (normalised names), with their signature.
    pub(crate) fn base_fade_sources(&self) -> (Vec<String>, Vec<String>, u64) {
        let document = &self.session.document;
        let mut signature = 0u64;
        let locked: Vec<String> = document
            .layers
            .iter()
            .filter(|layer| layer.is_locked())
            .map(|layer| {
                signature ^= layer.handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
                normalize_name(&layer.name)
            })
            .collect();
        let xrefs: Vec<String> = if self.display_settings.display_options.xref > 0 {
            document
                .block_records
                .iter()
                .filter(|record| record.flags.is_xref || record.flags.is_xref_overlay)
                .map(|record| {
                    signature ^= record.handle.value().wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
                    normalize_name(&record.name)
                })
                .collect()
        } else {
            Vec::new()
        };
        let signature = signature ^ (locked.len() as u64) << 32 ^ xrefs.len() as u64;
        (locked, xrefs, signature)
    }

    /// The background a cache key mixes in: none when the sets are shared
    /// across backgrounds (see [`Self::sets_follow_background`]).
    pub(crate) fn key_bg(&self, bg: [f32; 4]) -> [f32; 4] {
        if !self.sets_follow_background() {
            [-1.0; 4]
        } else if self.tessellation.plotting.get() {
            // The screen's sets hold the fades a plot leaves out.
            [bg[0], bg[1], bg[2], -1.0]
        } else {
            bg
        }
    }

    /// Fast check for whether any Face3D entities exist in the document.
    pub fn has_face3d(&self) -> bool {
        if let Some(known) = self.content_hints.has_face3d.get() {
            return known;
        }
        let any = self
            .session.document
            .entities()
            .any(|e| matches!(e, EntityType::Face3D(_)));
        self.content_hints.has_face3d.set(Some(any));
        any
    }

    /// Whether a table changed since the drawing was opened or last saved.
    pub fn table_modified_since_save(&self, handle: Handle) -> bool {
        self.table_edit.tables_modified.contains(&handle)
    }

    /// After a save: the tables it marked out of date keep up-to-date cell
    /// geometry from now on (flag 3) until they change again (measured: the
    /// first save after a change writes 7, the next ones 3; a table no save
    /// has touched keeps the flag it was read with).
    pub fn note_tables_saved(&mut self) {
        for handle in std::mem::take(&mut self.table_edit.tables_modified) {
            if let Some(EntityType::Table(table)) = self.session.document.get_entity_mut(handle) {
                for cell in table.rows.iter_mut().flat_map(|row| row.cells.iter_mut()) {
                    cell.geometry_data_flag = 3;
                }
            }
        }
    }

    /// Settles a changed table (typed values, row heights) and removes the
    /// fields it lists but no cell shows any more, recording the removed
    /// objects for undo.
    pub fn prune_table_fields(&mut self, changes: &[(Handle, ChangeKind)]) {
        for (table, kind) in changes {
            if !matches!(kind, ChangeKind::Modified) || !self.session.table_cells_rewritten(*table) {
                continue;
            }
            // Typed text read as the cells' data types and rows grown to
            // their wrapped text, whichever path wrote the cells.
            if let Some(EntityType::Table(current)) = self.session.document.get_entity(*table) {
                let mut next = (**current).clone();
                if crate::entities::table::settle_table(&mut next, &self.session.document) {
                    next.block_record_handle = None;
                    if let Some(EntityType::Table(target)) = self.session.document.get_entity_mut(*table) {
                        **target = next;
                    }
                }
            }
            let doomed = self.session.document.orphan_table_fields(*table);
            if doomed.is_empty() {
                continue;
            }
            if self.session.is_recording_undo() {
                for handle in &doomed {
                    let before = self.session.document.objects.get(handle).cloned();
                    self.session.record_undo_object_before(*handle, before);
                }
                let lists: Vec<(Handle, document::objects::ObjectType)> = self
                    .session.document
                    .objects
                    .iter()
                    .filter(|(_, object)| {
                        matches!(object, document::objects::ObjectType::FieldList(_))
                    })
                    .map(|(handle, object)| (*handle, object.clone()))
                    .collect();
                for (handle, before) in lists {
                    self.session.record_undo_object_before(handle, Some(before));
                }
            }
            self.session.document.prune_table_fields(*table);
        }
    }

    pub fn bump_entities(&mut self, changes: &[(Handle, ChangeKind)]) {
        self.bump_entities_with_parametric_policy(changes, &[], false);
    }

    /// Update the fields an evaluation event re-evaluates (see
    /// [`crate::entities::field::update_fields`]) and redraw the hosts whose
    /// text changed. Returns the number of hosts whose text changed and the
    /// number of fields the hosts hold.
    pub fn update_fields(&mut self, event: i32, hosts: Option<&[Handle]>) -> (usize, usize) {
        // A regeneration also reads each reference's visibility state into
        // the attribute fields that show it (#4965).
        if event & 16 != 0 {
            let shown = crate::scene::block_actions::instance::refresh_all_visibility_fields(
                &mut self.session.document,
            );
            if !shown.is_empty() {
                self.bump_text_hosts(&shown);
            }
        }
        let (changed, found) =
            crate::entities::field::update_fields(&mut self.session.document, event, hosts);
        if !changed.is_empty() {
            self.bump_text_hosts(&changed);
        }
        (changed.len(), found)
    }

    /// Re-evaluate fields reading drawing/custom properties (`acvar`).
    pub fn update_summary_field_hosts(&mut self) {
        let hosts = crate::entities::field::acvar_hosts(&self.session.document);
        if !hosts.is_empty() {
            self.update_fields(32, Some(&hosts));
        }
    }

    /// Redraw text hosts whose stored text changed (re-evaluated fields). An
    /// attribute is drawn by its INSERT, and a host inside a block definition
    /// by every reference to that block, so those redraw instead of the host;
    /// nothing else re-tessellates.
    pub fn bump_text_hosts(&mut self, hosts: &[Handle]) {
        if hosts.is_empty() {
            return;
        }
        if self.caches.dependency_index_cache.borrow().is_none() {
            *self.caches.dependency_index_cache.borrow_mut() =
                Some(Arc::new(self.rebuild_dependency_index()));
        }
        // One pass over the drawing for all hosts: which block definition
        // holds an entity, which INSERT draws an attribute, which tables
        // draw from a block.
        let layout_blocks: HashSet<Handle> = self
            .session.document
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Layout(layout) if !layout.block_record.is_null() => {
                    Some(layout.block_record)
                }
                _ => None,
            })
            .collect();
        let mut definitions: HashMap<Handle, (Handle, String)> = HashMap::default();
        let mut members: HashMap<Handle, Handle> = HashMap::default();
        for record in self.session.document.block_records.iter() {
            let name = record.name.to_ascii_uppercase();
            if layout_blocks.contains(&record.handle)
                || name.starts_with("*MODEL_SPACE")
                || name.starts_with("*PAPER_SPACE")
            {
                continue;
            }
            definitions.insert(record.handle, (record.handle, normalize_name(&record.name)));
            for member in &record.entity_handles {
                members.insert(*member, record.handle);
            }
        }
        let mut attribute_owner: HashMap<Handle, Handle> = HashMap::default();
        let mut tables_of: HashMap<Handle, Vec<Handle>> = HashMap::default();
        for entity in self.session.document.entities() {
            match entity {
                EntityType::Insert(insert) => {
                    for attribute in &insert.attributes {
                        attribute_owner.insert(attribute.common.handle, insert.common.handle);
                    }
                }
                EntityType::Table(table) => {
                    if let Some(record) = table.block_record_handle {
                        tables_of
                            .entry(record)
                            .or_default()
                            .push(table.common.handle);
                    }
                }
                _ => {}
            }
        }
        let mut targets = DependencyTargets::default();
        for &host in hosts {
            // An attribute is drawn by its INSERT.
            let handle = match self.session.document.get_entity(host) {
                Some(_) => host,
                None => match attribute_owner.get(&host) {
                    Some(insert) => *insert,
                    None => continue,
                },
            };
            let owner = self
                .session.document
                .get_entity(handle)
                .map(|e| e.common().owner_handle);
            let record = owner.and_then(|owner| definitions.get(&owner)).or_else(|| {
                members
                    .get(&handle)
                    .and_then(|record| definitions.get(record))
            });
            let Some((record_handle, name)) = record else {
                targets.insert_render(handle);
                continue;
            };
            // A host inside a block definition is drawn by every reference
            // to that block, and a table by its own block of cell texts.
            if let Some(index) = self.caches.dependency_index_cache.borrow().as_ref() {
                if let Some(users) = index.block_roots.get(name) {
                    targets.extend_renders(users.iter().copied());
                }
            }
            targets.extend_renders(tables_of.get(record_handle).into_iter().flatten().copied());
            // The references draw from the cached definition: name the host
            // as a source so its definition (and those nesting it) rebuild.
            targets.insert_source(handle);
            targets.touches_block_definition = true;
        }
        self.invalidate_dependency_targets(targets);
    }

    pub fn bump_entities_with_parametric_driven(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[parametric_constraints::ParametricRef],
    ) {
        self.bump_entities_with_parametric_policy(changes, driven_refs, false);
    }

    pub fn bump_entities_with_parametric_policy(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[parametric_constraints::ParametricRef],
        retain_size: bool,
    ) {
        self.bump_entities_with_parametric_originals(changes, driven_refs, retain_size, &[]);
    }

    pub fn bump_entities_with_parametric_originals(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[parametric_constraints::ParametricRef],
        retain_size: bool,
        retained_originals: &[(Handle, EntityType)],
    ) {
        self.bump_entities_with_solve_policy(
            changes,
            driven_refs,
            retain_size,
            retained_originals,
            &[],
            true,
            false,
            None,
        );
    }

    /// Apply a newly-created relation. A constraint handler names every
    /// referenced entity `Modified` before the solve runs, so the delta is
    /// filtered against the pre-solve copies: only geometry that actually
    /// moved is published. `pre_move` carries the copies a handler took
    /// before it nudged geometry onto the relation itself; an empty slice
    /// makes the copies here, which is right for a handler that wrote none.
    pub fn bump_entities_after_constraint_added(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[parametric_constraints::ParametricRef],
        retain_size: bool,
        pre_move: &[(Handle, EntityType)],
    ) {
        self.bump_entities_with_solve_policy(
            changes,
            driven_refs,
            retain_size,
            &[],
            &[],
            true,
            false,
            Some(pre_move),
        );
    }

    /// Refresh display and associations after a solved grip or exact history restore.
    pub fn bump_entities_after_parametric_solve(
        &mut self,
        changes: &[(Handle, ChangeKind)],
    ) {
        self.bump_entities_with_solve_policy(changes, &[], false, &[], &[], false, false, None);
    }

    /// Mark a set of block definition names dirty so the next `BlockCache`
    /// rebuild refreshes only those definitions (and drops removed ones)
    /// while keeping all unrelated cached blocks warm.
    pub fn mark_block_definitions_dirty<I: IntoIterator<Item = String>>(
        &mut self,
        names: I,
    ) {
        let touched: HashSet<String> = names.into_iter().filter(|n| !n.is_empty()).collect();
        if touched.is_empty() {
            return;
        }
        let from = self.epochs.block_epoch;
        self.epochs.block_epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        // Switches made before the cache is rebuilt add up into one edit
        // from the cache's epoch. Once a cache was rebuilt at `from`, the
        // edit starts there: carrying the older base along made every
        // later switch miss it and rebuild all the definitions.
        let rebuilt_at_from = self
            .caches.block_defn_cache
            .borrow()
            .values()
            .any(|(epoch, _)| *epoch == from);
        self.memos.block_visibility_edits = match self.memos.block_visibility_edits.take() {
            Some((base, to, mut existing)) if to == from && !rebuilt_at_from => {
                existing.extend(touched);
                Some((base, self.epochs.block_epoch, existing))
            }
            _ => Some((from, self.epochs.block_epoch, touched)),
        };
    }

    /// Incrementally invalidate a single block definition's cached display
    /// and the `Insert` reference that owns it (used when switching a dynamic
    /// block's visibility state), keeping all other blocks and entities cached.
    pub fn bump_block_visibility(&mut self, insert_handle: Handle, block_name: &str) {
        self.mark_block_definitions_dirty([block_name.to_string()]);
        self.bump_entities_restyled(&[(insert_handle, ChangeKind::Modified)]);
    }

    /// Incrementally invalidate changed entities together with any block
    /// definitions they belong to (plus `extra_block_handles` / `extra_block_names`)
    /// and all dependent root `Insert` references (including transitive nesting
    /// parents and open-BEDIT nested references), keeping unrelated block
    /// definitions, tessellation memos, and resident caches warm.
    pub fn bump_entities_with_block_deps(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        extra_block_handles: &[Handle],
        extra_block_names: &[String],
        solve_parametric: bool,
    ) {
        self.bump_entities_with_block_deps_inner(
            changes,
            extra_block_handles,
            extra_block_names,
            solve_parametric,
            false,
        );
    }

    /// Variant of [`Self::bump_entities_with_block_deps`] that skips native
    /// constraint-graph synchronization (matching `bump_geometry()` for callers
    /// like `save_block_edit_as` that already copied/preserved native graphs).
    pub fn bump_entities_restyled_with_block_deps(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        extra_block_handles: &[Handle],
        extra_block_names: &[String],
    ) {
        self.bump_entities_with_block_deps_inner(
            changes,
            extra_block_handles,
            extra_block_names,
            false,
            true,
        );
    }

    pub fn bump_entities_with_block_deps_inner(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        extra_block_handles: &[Handle],
        extra_block_names: &[String],
        solve_parametric: bool,
        appearance_only: bool,
    ) {
        let touched_names =
            self.touched_block_definition_names(changes, extra_block_handles, extra_block_names);
        if touched_names.is_empty() {
            if !changes.is_empty() {
                self.bump_entities_with_solve_policy_inner(
                    changes,
                    &[],
                    false,
                    &[],
                    &[],
                    solve_parametric,
                    appearance_only,
                    !appearance_only,
                    None,
                );
            }
            return;
        }
        let mut all_changes = changes.to_vec();
        self.include_block_dependents(&mut all_changes, touched_names);
        self.bump_entities_with_solve_policy_inner(
            &all_changes,
            &[],
            false,
            &[],
            &[],
            solve_parametric,
            appearance_only,
            !appearance_only,
            None,
        );
    }

    fn include_block_dependents(
        &mut self,
        changes: &mut Vec<(Handle, ChangeKind)>,
        names: Vec<String>,
    ) {
        let mut seen: HashSet<_> = changes.iter().map(|&(h, _)| h).collect();
        for handle in self.collect_block_dependent_handles(&names) {
            if seen.insert(handle) && self.session.document.get_entity(handle).is_some() {
                changes.push((handle, ChangeKind::Modified));
            }
        }
        self.mark_block_definitions_dirty(names);
    }

    /// A background mesh changes the solid's bounds and display in every
    /// placement. Publish those handles for spatial and wire replay without
    /// running the edit path (constraints, fields and document dependencies).
    pub(super) fn redraw_arrived_meshes(
        &mut self,
        mut changes: Vec<(Handle, ChangeKind)>,
        block_owners: HashSet<Handle>,
    ) {
        if !block_owners.is_empty() {
            let owners: Vec<_> = block_owners.into_iter().collect();
            let names = self.touched_block_definition_names(&[], &owners, &[]);
            if names.len() != owners.len() || owners.contains(&Handle::NULL) {
                // An unresolved owner could leave a stale nested placement.
                *self.caches.entity_index_cache.get_mut() = None;
                self.bump_geometry();
                return;
            }
            self.include_block_dependents(&mut changes, names);
            // A block member can supply the first mesh in a cached placement.
            // Direct solids are already handled by the mesh list's own replay.
            self.caches.mesh_cache.get_mut().clear();
            self.caches.frozen_mesh_cache.get_mut().clear();
        }

        let previous = self.epochs.geometry_epoch;
        for &(handle, _) in &changes {
            self.mark_entity_dirty(handle);
        }
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        self.epochs.geometry_epoch = epoch;
        self.invalidate_projection_bounds();
        self.push_geometry_delta(epoch, changes, false);
        self.keep_unchanged_2d_placements(previous);

        // These two caches contain only fills. A shared INSERT still places
        // them exactly as before. Never advance an entry predating an edit.
        let caches = &mut self.caches;
        let hatches = caches.insert_hatch_cache.get_mut().iter_mut().map(|e| &mut e.0);
        let indexes = caches
            .interaction_handle_index_cache
            .get_mut()
            .iter_mut()
            .map(|e| &mut e.0);
        for cached in hatches.chain(indexes) {
            if *cached == previous {
                *cached = epoch;
            }
        }
    }

    /// Incrementally invalidate a single block definition record (e.g., after
    /// placing or editing dynamic-block parameters inside BEDIT) along with any
    /// root `Insert` references to it.
    pub fn bump_block_definition(&mut self, block_handle: Handle) {
        self.bump_entities_with_block_deps(&[], &[block_handle], &[], false);
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn has_resident_tess_memo(&self, handle: Handle) -> bool {
        self.tessellation.resident_tess_memo.borrow().contains_key(&handle)
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn active_block_cache_arc(&self) -> Arc<cache::block_cache::BlockCache> {
        let scale = crate::scene::annotative::scale_handle_by_name(
            &self.session.document,
            &self.session.document.header.current_annotation_scale,
        );
        self.block_cache_arc_for(scale, self.annotation_all_visible(), self.session.active_viewport)
    }

    /// Refresh display after a restyle that moved no geometry: nothing
    /// associated to these entities is re-resolved or re-solved.
    pub fn bump_entities_restyled(&mut self, changes: &[(Handle, ChangeKind)]) {
        self.bump_entities_with_solve_policy(changes, &[], false, &[], &[], false, true, None);
    }

    /// Apply a newly-created ordered relation while temporarily anchoring
    /// its reference side. The anchors guide only this first solve and are
    /// never added to the persistent constraint graph. `pre_move` carries
    /// the copies a handler took before it nudged geometry onto the relation
    /// itself, so the delta still names that geometry.
    pub fn bump_entities_with_initial_parametric_policy(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        fixed_refs: &[parametric_constraints::ParametricRef],
        retain_size: bool,
        pre_move: &[(Handle, EntityType)],
    ) {
        self.bump_entities_with_solve_policy(
            changes,
            &[],
            retain_size,
            &[],
            fixed_refs,
            true,
            false,
            Some(pre_move),
        );
    }

    pub fn bump_entities_with_parametric_transform_policy(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[parametric_constraints::ParametricRef],
        transformed_refs: &[parametric_constraints::ParametricRef],
        retained_originals: &[(Handle, EntityType)],
    ) {
        self.bump_entities_with_solve_policy(
            changes,
            driven_refs,
            true,
            retained_originals,
            transformed_refs,
            true,
            false,
            None,
        );
    }

    pub fn bump_entities_with_solve_policy(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[parametric_constraints::ParametricRef],
        retain_size: bool,
        retained_originals: &[(Handle, EntityType)],
        fixed_refs: &[parametric_constraints::ParametricRef],
        solve_parametric: bool,
        appearance_only: bool,
        report_before: Option<&[(Handle, EntityType)]>,
    ) {
        self.bump_entities_with_solve_policy_inner(
            changes,
            driven_refs,
            retain_size,
            retained_originals,
            fixed_refs,
            solve_parametric,
            appearance_only,
            true,
            report_before,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn bump_entities_with_solve_policy_inner(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[parametric_constraints::ParametricRef],
        retain_size: bool,
        retained_originals: &[(Handle, EntityType)],
        fixed_refs: &[parametric_constraints::ParametricRef],
        solve_parametric: bool,
        appearance_only: bool,
        sync_native_graph: bool,
        report_before: Option<&[(Handle, EntityType)]>,
    ) {
        // A solve can name an entity it then leaves untouched — a neighbour
        // that already satisfied the relation, or the datum the solver
        // anchors. When the caller says its list is speculative, keep the
        // pre-solve copies so the published delta names only geometry that
        // actually moved; every refresh below still sees the full list,
        // because they have to run whether or not the entity ends up
        // modified.
        let reported_before: Vec<(Handle, EntityType)> = match report_before {
            Some(pre_move) => changes
                .iter()
                .filter(|(_, kind)| matches!(kind, ChangeKind::Modified))
                .filter_map(|(handle, _)| {
                    let snapshot = pre_move
                        .iter()
                        .find(|(h, _)| h == handle)
                        .map(|(_, entity)| entity.clone())
                        .or_else(|| self.session.document.get_entity(*handle).cloned())?;
                    Some((*handle, snapshot))
                })
                .collect(),
            None => Vec::new(),
        };
        // A cell rewritten over a field (typed text, a copied cell, a removed
        // row or column) no longer shows it; the field objects go with it.
        self.prune_table_fields(changes);
        if self
            .session
            .document
            .app_ids
            .contains(crate::entities::property_link::APP)
        {
            for &(handle, kind) in changes {
                if !matches!(kind, ChangeKind::Removed) {
                    crate::entities::property_link::prune(&mut self.session.document, handle);
                }
            }
        }
        for (handle, kind) in changes {
            if !matches!(kind, ChangeKind::Removed)
                && matches!(
                    self.session.document.get_entity(*handle),
                    Some(EntityType::Table(_))
                )
            {
                self.table_edit.tables_modified.insert(*handle);
            }
        }
        if changes.iter().any(|(handle, kind)| {
            matches!(kind, ChangeKind::Removed)
                || self
                    .session.document
                    .get_entity(*handle)
                    .is_some_and(|entity| matches!(entity, EntityType::Hatch(_)))
        }) {
            self.caches.associative_hatch_source_cache.borrow_mut().take();
        }
        // A pasted, duplicated or restored carrier arrives with its
        // association xdata already attached, and an erased one takes its
        // edges with it; neither names a line as modified, so the centre
        // indexes drop here and rebuild on the next associated edit. Lazy:
        // an edit with nothing to refresh never pays for the rebuild.
        if changes
            .iter()
            .any(|(_, kind)| matches!(kind, ChangeKind::Added | ChangeKind::Removed))
        {
            self.memos.associative_centerline_source_cache.borrow_mut().take();
            self.caches.associative_centermark_source_cache.borrow_mut().take();
            // A paste that brings block definitions re-resolves nothing below,
            // and a carrier in it still ends a known "no centre objects".
            self.note_center_carriers(changes);
        }
        let bump_started = crate::perf::enabled().then(iced::time::Instant::now);
        let bump_mark = |stage: &str| {
            if let Some(started) = bump_started {
                crate::perf_record!(
                    "[perf] bump {stage}={:.1}ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
        };
        let mut changes = changes.to_vec();
        // A table whose content this app changed (its picture reference
        // dropped by the edit, or a new table without one) has its drawing
        // (the *T block) redrawn from the cells. Tables keeping their picture
        // (moved, restyled, opened from a file) are never redrawn: the block
        // may hold authored content the redraw does not reproduce.
        // Its cell formulas are worked out again into that block.
        if !appearance_only {
            let mut rebuilt = false;
            for (handle, kind) in &changes {
                if !matches!(kind, ChangeKind::Removed)
                    && matches!(
                        self.session.document.get_entity(*handle),
                        Some(EntityType::Table(t)) if t.block_record_handle.is_none()
                    )
                {
                    // Cell edits request this rebuild by dropping the handle.
                    // The codec then refills the block by name: drop the name
                    // too when another table still uses that block.
                    let name = match self.session.document.get_entity(*handle) {
                        Some(EntityType::Table(t)) => t.block_name.clone(),
                        _ => String::new(),
                    };
                    let from_cells = !name.is_empty();
                    let named = self
                        .session.document
                        .block_records
                        .get(&name)
                        .filter(|_| from_cells)
                        .map(|record| record.handle);
                    let shared = from_cells
                        && self.session.document.entities().any(|e| {
                            e.common().handle != *handle
                                && matches!(e, EntityType::Table(o)
                                    if o.block_name.eq_ignore_ascii_case(&name)
                                        || (named.is_some() && o.block_record_handle == named))
                        });
                    if shared {
                        if let Some(EntityType::Table(t)) = self.session.document.get_entity_mut(*handle) {
                            t.block_name.clear();
                        }
                    }
                    // A fresh picture adds block records and entities outside
                    // the table's entity delta; undo needs the full snapshot.
                    let fresh = name.is_empty() || shared;
                    if fresh {
                        self.session.poison_undo_recording();
                    }
                    // The document makes and removes the lines and texts of
                    // the picture itself. The open recording has to know them,
                    // or undo takes the block away and leaves its members in
                    // the drawing without an owner.
                    let members = self
                        .session
                        .undo_recording
                        .as_ref()
                        .is_some_and(|recording| fresh || recording.structure_kept)
                        .then(|| self.session.document.begin_entity_change_recording());
                    rebuilt |= self.session.document.refresh_table_block(*handle);
                    if let Some(members) = members {
                        self.session.document.end_entity_change_recording();
                        for (member, before) in members.take_before_images() {
                            self.session.record_undo_before(member, before);
                        }
                    }
                    rebuilt |= !crate::entities::field::refresh_table_formulas(
                        &mut self.session.document,
                        *handle,
                    )
                    .is_empty();
                    // The fresh picture stores each cell's raw text; a formula
                    // cell's picture must carry its computed value instead.
                    rebuilt |= !crate::entities::table::refresh_picture_formulas(
                        &mut self.session.document,
                        *handle,
                    )
                    .is_empty();
                    // A reader may rebuild the table from its TABLECONTENT
                    // copy: keep the copy in step, with its old value on record.
                    if let Some((content, before)) =
                        table_content::sync_table_content_object(&mut self.session.document, *handle)
                    {
                        self.session.record_undo_object_before(content, Some(before));
                    }
                    // A table that had let go of its picture (no handle, the
                    // name kept) is drawn from its cells. It stays so when the
                    // picture had to be made anew, as for a copy of such a
                    // table: the copy then shows its formulas, fields and
                    // wrapping as its source does. The picture stays, found
                    // by name, for saving.
                    if from_cells {
                        if let Some(EntityType::Table(t)) = self.session.document.get_entity_mut(*handle) {
                            t.block_record_handle = None;
                        }
                    }
                }
            }
            // The block's cached drawing is stale once its texts change.
            if rebuilt {
                self.epochs.block_epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
            }
        }
        // A restyle (layer on/off, colour, text or dimension style) moves no
        // geometry, so nothing measured from it is re-resolved: an
        // association that disagrees with its dimension would otherwise
        // re-place the dimension on a layer toggle.
        if !appearance_only {
            // One membership set shared by every associative family below, so a
            // re-solved handle is checked once instead of rescanning the
            // growing change list per returned handle (O(changes x refreshed)
            // on a bulk edit). Hydrated lazily: an edit that refreshes nothing
            // — the common case — never builds it. Families still run in the
            // same order and see the same accumulated list.
            let mut refreshed_handles: Option<HashSet<Handle>> = None;
            if self.associative_centers_possible(&changes) {
                self.note_center_disassociations(&changes);
                let refreshed = self.refresh_associative_centerlines(&changes);
                Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
                let refreshed = self.refresh_associative_center_marks(&changes);
                Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            }
            // A wall joins its neighbours and is cut at its openings.
            let handles: Vec<Handle> = changes.iter().map(|(handle, _)| *handle).collect();
            let refreshed = crate::entities::arch::walls_redrawn(&self.session.document, &handles)
                .into_iter()
                .map(|handle| (handle, ChangeKind::Modified))
                .collect();
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            let refreshed = self.refresh_following_lines(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("before-dimensions");
            let refreshed = self.refresh_associative_dimensions(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("dimensions");
            let refreshed = self.refresh_associative_hatches(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("hatches");
            let refreshed = self.refresh_associative_sweeps(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("sweeps");
            let refreshed = self.refresh_associative_surfaces(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("surfaces");
            let refreshed = self.refresh_composite_surfaces(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("composite-surfaces");
            let refreshed = self.refresh_surface_intersections(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("surface-intersections");
            let refreshed = self.refresh_surface_ties(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("surface-ties");
            let refreshed = self.refresh_gradings(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("gradings");
            let refreshed = self.refresh_associative_path_arrays(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("path-arrays");
            // After every surface: a corridor's slopes stop at them.
            let refreshed = self.refresh_civil_followers(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("civil-followers");
            let refreshed = self.refresh_view_marks(&changes);
            Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
            bump_mark("view-marks");
            if solve_parametric && !self.session.parametric_constraints.is_empty() {
                let refreshed = self.refresh_parametric_constraints_with_initial_policy(
                    &changes,
                    driven_refs,
                    retain_size,
                    retained_originals,
                    fixed_refs,
                );
                // The solve records everything it moved, including geometry
                // the caller named. Only a constraint addition reports the
                // rest; every other solve swallows the record.
                let moved = std::mem::take(&mut self.parametrics.solve_moved);
                if report_before.is_some() {
                    // The refreshes above may have appended annotation
                    // handles to `changes`; those are never solved, so
                    // counting them as named changes nothing.
                    let named: HashSet<Handle> =
                        changes.iter().map(|(handle, _)| *handle).collect();
                    self.parametrics.constraint_network_moves
                        .extend(moved.into_iter().filter(|handle| !named.contains(handle)));
                }
                // The solve moved geometry the refreshes above never saw (a
                // changed dimensional value resizes the profile), so what is
                // associated with it follows those moves too.
                let mut solved = refreshed.clone();
                Self::absorb_refreshed(&mut changes, &mut refreshed_handles, refreshed);
                if !solved.is_empty() {
                    let mut members = None;
                    if self.associative_centers_possible(&solved) {
                        self.note_center_disassociations(&solved);
                        let followed = self.refresh_associative_centerlines(&solved);
                        Self::absorb_refreshed(&mut solved, &mut members, followed);
                        let followed = self.refresh_associative_center_marks(&solved);
                        Self::absorb_refreshed(&mut solved, &mut members, followed);
                    }
                    let followed = self.refresh_following_lines(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_associative_dimensions(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_associative_hatches(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_associative_sweeps(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_associative_surfaces(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_composite_surfaces(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_surface_intersections(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_surface_ties(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_gradings(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_associative_path_arrays(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    let followed = self.refresh_civil_followers(&solved);
                    Self::absorb_refreshed(&mut solved, &mut members, followed);
                    Self::absorb_refreshed(&mut changes, &mut refreshed_handles, solved);
                }
            }
        }
        if sync_native_graph
            && (!self.session.parametric_constraints.is_empty() || !self.session.named_parameters.is_empty())
        {
            self.refresh_dynamic_dimension_texts();
            // The stored associative graph rebuilds only when the constraint
            // model actually changed since the last sync — never for a pure
            // geometry edit. Nothing in the session reads the graph between
            // edits: glyph placement and the solver run off the runtime
            // constraint sets, and every consumer of the stored graph —
            // save/export, parameter and constraint commands, undo replay —
            // flushes with `sync_native_parametric_graph` itself. Constraint
            // commands mutate the runtime sets with no explicit flush of
            // their own, so hashing the model here is what still syncs an
            // add/remove/toggle/value edit on this same bump. The refresh
            // runs first because it can rewrite a reference constraint's
            // parameter, which is itself graph input.
            let fingerprint = self.constraint_model_fingerprint();
            bump_mark("fingerprint");
            if self.parametrics.native_graph_fingerprint != Some(fingerprint) {
                self.sync_native_parametric_graph();
                bump_mark("native-graph-sync");
            }
        }
        // A modified image-bearing entity redraws its raster: an underlay's
        // display adjustments and clip live on the entity, not the image.
        for (handle, kind) in &changes {
            // A raster a worker just drew (`apply_reseed`) is not drawn again.
            if !matches!(kind, ChangeKind::Modified) || self.raster_refresh.fresh_images.contains(handle) {
                continue;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.recut_image(*handle) {
                continue;
            }
            let seed = match self.session.document.get_entity(*handle) {
                Some(
                    entity @ (EntityType::RasterImage(_)
                    | EntityType::Ole2Frame(_)
                    | EntityType::Underlay(_)),
                ) => Some(self.image_seed_for(entity)),
                _ => None,
            };
            if let Some(seed) = seed {
                self.models.images.remove(handle);
                if let Some(model) = seed {
                    self.models.images.insert(*handle, model);
                }
            }
        }
        bump_mark("before-dependency-index");
        if !changes.is_empty() {
            self.refresh_dependency_index_for_changes(&changes);
        }
        bump_mark("dependency-index");
        let cached_light_changed = self.caches.lighting_cache.borrow().values().any(|lights| {
            changes
                .iter()
                .any(|(handle, _)| lights.iter().any(|light| light.handle == *handle))
        });
        let live_light_changed = changes.iter().any(|(handle, _)| {
            self.session.document
                .get_entity(*handle)
                .is_some_and(|entity| matches!(entity, EntityType::Light(_)))
        });
        if cached_light_changed || live_light_changed {
            for &(handle, _) in &changes {
                let exists = self
                    .session.document
                    .get_entity(handle)
                    .is_some_and(|entity| matches!(entity, EntityType::Light(_)));
                crate::entities::object_data::update_light_entity(
                    &mut self.caches.object_data_cache,
                    handle,
                    exists,
                );
            }
            self.caches.lighting_cache.borrow_mut().clear();
        }
        if let Some(true) = self.content_hints.has_face3d.get() {
            if changes
                .iter()
                .any(|(_, k)| matches!(k, ChangeKind::Removed))
            {
                self.content_hints.has_face3d.set(None);
            }
        } else if changes.iter().any(|(h, _)| {
            self.session.document
                .get_entity(*h)
                .is_some_and(|e| matches!(e, EntityType::Face3D(_)))
        }) {
            self.content_hints.has_face3d.set(Some(true));
        }
        if let Some(true) = self.content_hints.has_section_objects.get() {
            if changes
                .iter()
                .any(|(_, k)| matches!(k, ChangeKind::Removed))
            {
                self.content_hints.has_section_objects.set(None);
            }
        } else if changes
            .iter()
            .any(|(h, _)| self.session.document.get_entity(*h).is_some_and(is_section_object))
        {
            self.content_hints.has_section_objects.set(Some(true));
        }
        if let Some(true) = self.content_hints.has_tables.get() {
            if changes
                .iter()
                .any(|(_, k)| matches!(k, ChangeKind::Removed))
            {
                self.content_hints.has_tables.set(None);
            }
        } else if changes.iter().any(|(h, _)| {
            self.session.document
                .get_entity(*h)
                .is_some_and(|e| matches!(e, EntityType::Table(_)))
        }) {
            self.content_hints.has_tables.set(Some(true));
        }
        if let Some(true) = self.content_hints.has_underlays.get() {
            if changes
                .iter()
                .any(|(_, k)| matches!(k, ChangeKind::Removed))
            {
                self.content_hints.has_underlays.set(None);
            }
        } else if changes.iter().any(|(h, _)| {
            self.session.document
                .get_entity(*h)
                .is_some_and(|e| matches!(e, EntityType::Underlay(_)))
        }) {
            self.content_hints.has_underlays.set(Some(true));
        }
        if let Some(true) = self.content_hints.has_ole_frames.get() {
            if changes
                .iter()
                .any(|(_, k)| matches!(k, ChangeKind::Removed))
            {
                self.content_hints.has_ole_frames.set(None);
            }
        } else if changes.iter().any(|(h, _)| {
            self.session.document
                .get_entity(*h)
                .is_some_and(|e| matches!(e, EntityType::Ole2Frame(_)))
        }) {
            self.content_hints.has_ole_frames.set(Some(true));
        }
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        self.epochs.geometry_epoch = epoch;
        self.invalidate_projection_bounds();
        {
            let mut tm = self.tessellation.tess_memo.borrow_mut();
            let mut rm = self.tessellation.resident_tess_memo.borrow_mut();
            for &(h, k) in &changes {
                // A changed or removed entity must re-tessellate; a fresh Add has
                // no memo entry yet, so there is nothing to drop.
                if matches!(k, ChangeKind::Modified | ChangeKind::Removed) {
                    tm.remove(&h);
                    rm.remove(&h);
                }
            }
        }
        self.push_geometry_delta(
            epoch,
            Self::reported_changes(changes, &reported_before, &self.session.document),
            false,
        );
    }

    /// The delta names what moved. A `Modified` handle whose entity is
    /// identical to the pre-solve copy, but for the reactors its constraints
    /// gave it, is dropped — the solver
    /// considered it and left it alone — while added and removed handles,
    /// and anything the refresh pass appended after the snapshot, are
    /// always named.
    pub fn reported_changes(
        changes: Vec<(Handle, ChangeKind)>,
        before: &[(Handle, EntityType)],
        document: &Document,
    ) -> Vec<(Handle, ChangeKind)> {
        if before.is_empty() {
            return changes;
        }
        changes
            .into_iter()
            .filter(|(handle, kind)| {
                if !matches!(kind, ChangeKind::Modified) {
                    return true;
                }
                match before.iter().find(|(h, _)| h == handle) {
                    Some((_, snapshot)) => document
                        .get_entity(*handle)
                        .is_none_or(|entity| !same_but_reactors(snapshot, entity)),
                    None => true,
                }
            })
            .collect()
    }

    /// Append the handles an associative refresh re-solved, skipping the ones
    /// the edit already names (and the ones an earlier family appended).
    /// `members` is hydrated from `changes` on the first non-empty refresh and
    /// mirrors it afterwards; the old per-handle `changes.iter().any(..)` scan
    /// made this O(changes x refreshed) for every family.
    pub fn absorb_refreshed(
        changes: &mut Vec<(Handle, ChangeKind)>,
        members: &mut Option<HashSet<Handle>>,
        refreshed: Vec<(Handle, ChangeKind)>,
    ) {
        if refreshed.is_empty() {
            return;
        }
        let members =
            members.get_or_insert_with(|| changes.iter().map(|(handle, _)| *handle).collect());
        changes.reserve(refreshed.len());
        for change in refreshed {
            if members.insert(change.0) {
                changes.push(change);
            }
        }
    }

    pub fn is_block_definition_record(
        record: &document::tables::BlockRecord,
        layout_blocks: &HashSet<Handle>,
    ) -> bool {
        let name = record.name.to_ascii_uppercase();
        !layout_blocks.contains(&record.handle)
            && !name.starts_with("*MODEL_SPACE")
            && !name.starts_with("*PAPER_SPACE")
    }

    pub fn touched_block_definition_names(
        &self,
        changes: &[(Handle, ChangeKind)],
        extra_block_handles: &[Handle],
        extra_block_names: &[String],
    ) -> Vec<String> {
        let layout_blocks = self.session.layout_block_handles();
        let mut def_by_handle: HashMap<Handle, &str> = HashMap::default();
        let mut def_by_marker: HashMap<Handle, &str> = HashMap::default();
        let mut def_records = Vec::new();
        let mut layout_names: HashSet<String> = HashSet::default();
        for record in self.session.document.block_records.iter() {
            if !Self::is_block_definition_record(record, &layout_blocks) {
                layout_names.insert(normalize_name(&record.name));
                continue;
            }
            let name = record.name.as_str();
            def_by_handle.insert(record.handle, name);
            if !record.block_entity_handle.is_null() {
                def_by_marker.insert(record.block_entity_handle, name);
            }
            if !record.block_end_handle.is_null() {
                def_by_marker.insert(record.block_end_handle, name);
            }
            def_records.push(record);
        }
        let mut seen: HashSet<String> = HashSet::default();
        let mut names = Vec::new();
        let mut push_name = |name: &str| {
            if !name.is_empty() && seen.insert(name.to_string()) {
                names.push(name.to_string());
            }
        };
        for &handle in extra_block_handles {
            if let Some(&name) = def_by_handle.get(&handle) {
                push_name(name);
            }
        }
        for name in extra_block_names {
            if !layout_names.contains(&normalize_name(name)) {
                push_name(name);
            }
        }
        let mut entity_to_defs: Option<HashMap<Handle, Vec<&str>>> = None;
        for (handle, _) in changes {
            let mut matched_marker = false;
            if let Some(&name) = def_by_marker.get(handle) {
                push_name(name);
                matched_marker = true;
            }
            let owner = self
                .session.document
                .get_entity(*handle)
                .map(|entity| entity.common().owner_handle);
            if let Some(oh) = owner {
                if let Some(&name) = def_by_handle.get(&oh) {
                    push_name(name);
                    continue;
                }
                if !matched_marker && !oh.is_null() && layout_blocks.contains(&oh) {
                    continue;
                }
            }
            if !matched_marker {
                let index = entity_to_defs.get_or_insert_with(|| {
                    let mut map: HashMap<Handle, Vec<&str>> = HashMap::default();
                    for record in &def_records {
                        let name = record.name.as_str();
                        for &entity_handle in &record.entity_handles {
                            map.entry(entity_handle).or_default().push(name);
                        }
                    }
                    map
                });
                if let Some(def_names) = index.get(handle) {
                    for &name in def_names {
                        push_name(name);
                    }
                }
            }
        }
        names
    }

    pub fn collect_block_dependent_handles(&self, touched_names: &[String]) -> Vec<Handle> {
        let touched_norm: HashSet<String> = touched_names
            .iter()
            .map(|name| normalize_name(name))
            .filter(|name| !name.is_empty())
            .collect();
        if touched_norm.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        // A block just made is placed nowhere yet: the index has nothing to add.
        let document = &self.session.document;
        let placed = || {
            document.entities().any(|entity| {
                render_graph::entity_block_uses(document, entity, 1.0)
                    .iter()
                    .any(|block_use| touched_norm.contains(&normalize_name(&block_use.insert.block_name)))
            })
        };
        if self.caches.dependency_index_cache.borrow().is_none() && placed() {
            *self.caches.dependency_index_cache.borrow_mut() =
                Some(Arc::new(self.rebuild_dependency_index()));
        }
        if let Some(index) = self.caches.dependency_index_cache.borrow().as_ref() {
            for norm in &touched_norm {
                if let Some(roots) = index.block_roots.get(norm) {
                    out.extend(roots.iter().copied());
                }
            }
        }
        if let Some(edited_handle) = self.block_edit.block_edit_block {
            if let Some(record) = self
                .session.document
                .block_records
                .iter()
                .find(|r| r.handle == edited_handle)
            {
                let mut reaches_cache: HashMap<String, bool> = HashMap::default();
                let mut visiting: HashSet<String> = HashSet::default();
                for &entity_handle in &record.entity_handles {
                    let Some(entity) = self.session.document.get_entity(entity_handle) else {
                        continue;
                    };
                    let uses = render_graph::entity_block_uses(&self.session.document, entity, 1.0);
                    if uses.iter().any(|u| {
                        self.block_name_reaches_any(
                            &u.insert.block_name,
                            &touched_norm,
                            &mut reaches_cache,
                            &mut visiting,
                        )
                    }) {
                        out.push(entity_handle);
                    }
                }
            }
        }
        out
    }

    pub fn block_name_reaches_any(
        &self,
        name: &str,
        targets: &HashSet<String>,
        cache: &mut HashMap<String, bool>,
        visiting: &mut HashSet<String>,
    ) -> bool {
        let norm = normalize_name(name);
        if norm.is_empty() {
            return false;
        }
        if targets.contains(&norm) {
            return true;
        }
        if let Some(&cached) = cache.get(&norm) {
            return cached;
        }
        if !visiting.insert(norm.clone()) {
            return false;
        }
        let mut found = false;
        if let Some(record) = self.session.document.block_records.get(name) {
            for &entity_handle in &record.entity_handles {
                if let Some(entity) = self.session.document.get_entity(entity_handle) {
                    let uses = render_graph::entity_block_uses(&self.session.document, entity, 1.0);
                    if uses.iter().any(|u| {
                        self.block_name_reaches_any(&u.insert.block_name, targets, cache, visiting)
                    }) {
                        found = true;
                        break;
                    }
                }
            }
        }
        visiting.remove(&norm);
        cache.insert(norm, found);
        found
    }

    /// Removed entities may no longer have a live slot, so fall back to the
    /// BlockRecord membership list, which deliberately retains their handles
    /// for symmetric undo/redo restoration.
    #[allow(dead_code)]
    pub fn changes_touch_block_definition(&self, changes: &[(Handle, ChangeKind)]) -> bool {
        let layout_blocks = self.session.layout_block_handles();
        changes.iter().any(|(handle, _)| {
            let owner = self
                .session.document
                .get_entity(*handle)
                .map(|entity| entity.common().owner_handle);
            self.session.document.block_records.iter().any(|record| {
                Self::is_block_definition_record(record, &layout_blocks)
                    && (owner == Some(record.handle)
                        || record.block_entity_handle == *handle
                        || record.block_end_handle == *handle
                        || record.entity_handles.contains(handle))
            })
        })
    }

    /// Entities whose only change is extended data that nothing in the program
    /// reads: the document changed, what is drawn did not.
    pub fn note_record_changes(&mut self, handles: impl IntoIterator<Item = Handle>) {
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        let known = self.record_journal.len();
        self.record_journal.extend(handles.into_iter().map(|handle| (epoch, handle)));
        if self.record_journal.len() == known {
            return;
        }
        self.epochs.record_epoch = epoch;
        if self.record_journal.len() > self.record_journal_limit {
            self.drop_outdated_records();
        }
    }

    /// Keeps the last entry of each entity in the drawing. That still answers
    /// [`Self::changes_since`] for every epoch, so a step over any number of
    /// entities stays exact, and the journal never outgrows the drawing much.
    fn drop_outdated_records(&mut self) {
        let mut seen: HashSet<Handle> = HashSet::default();
        let document = &self.session.document;
        let mut index = self.record_journal.len();
        let mut last = vec![false; index];
        for &(_, handle) in self.record_journal.iter().rev() {
            index -= 1;
            last[index] = seen.insert(handle) && document.get_entity(handle).is_some();
        }
        let mut last = last.into_iter();
        self.record_journal.retain(|_| last.next().unwrap_or(true));
        self.record_journal_limit = RECORD_JOURNAL_ROOM + 2 * self.record_journal.len();
    }

    /// The document changed outside its entities, in what nothing in the
    /// program reads: a plugin's XRecords.
    pub fn note_other_record_changes(&mut self) {
        self.epochs.record_epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
    }

    /// Everything that changed after `epoch`, a value of
    /// [`Epochs::document_epoch`], drawn or not; `None` when the geometry
    /// journal cannot tell. [`Self::replay_since`] leaves out what is not drawn.
    pub fn changes_since(&self, epoch: u64) -> Option<Vec<(Handle, ChangeKind)>> {
        let mut changes = self.replay_since(epoch)?;
        let from = self.record_journal.partition_point(|(at, _)| *at <= epoch);
        if from == self.record_journal.len() {
            return Some(changes);
        }
        let mut named: HashSet<Handle> = changes.iter().map(|(handle, _)| *handle).collect();
        for &(_, handle) in &self.record_journal[from..] {
            if named.insert(handle) && self.session.document.get_entity(handle).is_some() {
                changes.push((handle, ChangeKind::Record));
            }
        }
        Some(changes)
    }

    pub fn bump_geometry(&mut self) {
        crate::entities::arch::forget_plans();
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        self.epochs.geometry_epoch = epoch;
        self.invalidate_projection_bounds();
        // A full structural change may move lights between blocks or alter
        // layer visibility without naming the affected handles.
        self.caches.lighting_cache.borrow_mut().clear();
        *self.caches.document_render_env_cache.borrow_mut() = None;
        self.memos.background_image_cache.borrow_mut().clear();
        self.content_hints.has_underlays.set(None);
        self.content_hints.has_ole_frames.set(None);
        self.content_hints.has_face3d.set(None);
        self.content_hints.has_section_objects.set(None);
        self.content_hints.has_tables.set(None);
        self.refresh_feature_line_followers();
        self.civil_follow.forget();
        self.session.rebuilds.follow(&self.session.document);
        // Default: also invalidate block definitions. Safe for every caller;
        // operations that know blocks are untouched use `bump_geometry_no_blocks`.
        self.epochs.block_epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        // A change this coarse can carry a new document; re-determine whether
        // it holds associative centerlines or center marks.
        self.content_hints.has_associative_centers.set(None);
        self.content_hints.has_dimension_associations.set(None);
        // Structural change — drop both per-entity tessellation memos.
        self.tessellation.tess_memo.borrow_mut().clear();
        self.tessellation.resident_tess_memo.borrow_mut().clear();
        *self.tessellation.resident_memo_backing.borrow_mut() = MemoBacking::default();
        self.note_resident_memo_drop();
        self.invalidate_dependency_index();
        // Can't name the changed handles → force every journal consumer to rebuild.
        self.push_geometry_delta(epoch, Vec::new(), true);
    }

    /// [`Self::bump_geometry`] after a change whose every entity was just
    /// named in [`Self::bump_entities`]. That checked them for a centre
    /// association and nothing else came in, so the answer for the drawing
    /// stands; unknown, the next edit would read every entity again.
    pub fn bump_geometry_after_named_changes(&mut self) {
        let centers = self.content_hints.has_associative_centers.get();
        self.bump_geometry();
        self.content_hints.has_associative_centers.set(centers);
    }

    /// A whole-document state change that no incremental diff can describe
    /// (a whole-snapshot history restore): journal an explicit full-walk
    /// marker so every journal consumer — the plugin delta publisher (API
    /// v27) included — falls back to a full rebuild instead of presenting a
    /// partial set as complete. Unlike [`Self::bump_geometry`] this bumps
    /// only the geometry epoch and the journal: the caller has already
    /// rebuilt whatever derived caches it owns.
    pub fn bump_history_epoch(&mut self) {
        self.composite_rebuilds.forget_told();
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        self.epochs.geometry_epoch = epoch;
        self.push_geometry_delta(epoch, Vec::new(), true);
    }

    /// Stable per-viewport identity within this document, so request
    /// resolution and builder consumption can never disagree.
    pub fn instance_id_for(&self, inst: &ViewportInstance) -> u64 {
        if let Some(t) = inst.tile_idx {
            0x1000_0000_0000_0000 | (t as u64)
        } else if inst.paper_sheet {
            0x2000_0000_0000_0000 | u64::from(inst.sheet_over)
        } else {
            0x3000_0000_0000_0000 | inst.handle.value()
        }
    }

    /// [`Self::instance_id_for`] made unique across documents: the key of the
    /// viewport's GPU slot. The multiplier is odd, so scenes never map one
    /// viewport id to the same key.
    pub(in crate::scene) fn render_instance_id(&self, inst: &ViewportInstance) -> u64 {
        self.instance_key(self.instance_id_for(inst))
    }

    /// [`Self::render_instance_id`] of a floating viewport of the current
    /// layout: the slot whose render a plot reads back.
    pub fn paper_viewport_render_instance_id(&self, viewport: Handle) -> u64 {
        self.instance_key(0x3000_0000_0000_0000 | viewport.value())
    }

    fn instance_key(&self, instance_id: u64) -> u64 {
        instance_id ^ self.epochs.render_id.wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }

    /// REDRAW core: resolve a scope to the concrete `instance_id`s it targets
    /// and add them to the pending force set. `All` unions over `Active` so the
    /// superset always wins (never shrinks a prior `All`). No DB / undo touch.
    pub fn request_refresh(&self, scope: ViewportRefreshScope) {
        let mut set = self.tessellation.pending_refresh.borrow_mut();
        if let ViewportRefreshScope::All = scope {
            set.clear();
            // All: every current tile in Model, else sheet + every paper content vp.
            if self.session.current_layout == "Model" {
                let tiles = self.view_state.model_tiles.borrow();
                for (t, _) in tiles.iter().enumerate() {
                    set.insert(0x1000_0000_0000_0000 | (t as u64));
                }
            } else {
                set.insert(0x2000_0000_0000_0000); // sheet
                set.insert(0x2000_0000_0000_0001); // its pass over the viewports
                let (_sheet, _sheet_h, content) = self.paper_viewport_handles();
                for h in content.iter() {
                    set.insert(0x3000_0000_0000_0000 | h.value());
                }
            }
        } else if self.session.current_layout != "Model" {
            // Active in paper: entered content vp, else the sheet (D6(a)).
            match self.session.active_viewport {
                Some(h) => {
                    set.insert(0x3000_0000_0000_0000 | h.value());
                }
                None => {
                    set.insert(0x2000_0000_0000_0000);
                    set.insert(0x2000_0000_0000_0001);
                }
            }
        } else {
            // Active in Model: the active tile (always resolvable).
            let active = self.view_state.active_model_tile.get();
            set.insert(0x1000_0000_0000_0000 | (active as u64));
        }
    }

    /// True while any force is still pending (never cleared falsely).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn refresh_pending_any(&self) -> bool {
        !self.tessellation.pending_refresh.borrow().is_empty()
    }

    /// Builder hook: if `instance_id` has a pending force, mark it forced and
    /// remove it (one-shot per id). Returns whether to set force_rasterize.
    pub fn refresh_consume(&self, instance_id: u64) -> bool {
        self.tessellation.pending_refresh.borrow_mut().remove(&instance_id)
    }

    /// Drop a single entity from the tessellation memo so the next render
    /// re-tessellates just that entity while reusing every other. Pair with
    /// [`bump_geometry_no_blocks`] for an incremental single-entity edit.
    pub fn mark_entity_dirty(&mut self, handle: Handle) {
        self.tessellation.tess_memo.borrow_mut().remove(&handle);
        self.tessellation.resident_tess_memo.borrow_mut().remove(&handle);
        self.forget_parked_memo_runs([&handle]);
    }

    /// Invalidate the visible-wire tessellation but KEEP the cached block
    /// definitions. Use only when the edit provably can't change any block
    /// defn (top-level entity create/edit, grip-moving an entity or insert) —
    /// it skips the all-blocks re-tessellation that otherwise spikes edit time.
    ///
    /// Prefer [`bump_entities`] when the changed handles are known: this variant
    /// can't name them, so it pushes a `full` journal delta and every derived
    /// cache falls back to a whole-drawing rebuild. Kept for migration and for
    /// callers whose changed set is genuinely unknowable.
    pub fn bump_geometry_no_blocks(&mut self) {
        self.bump_geometry_no_blocks_with(true);
    }

    /// Advance the geometry epoch when switching the active edited block space
    /// (`block_edit_block`) without invalidating cached block definitions or
    /// poisoning other spaces' resident wire sets with a full journal delta.
    pub fn bump_active_space(&mut self) {
        *self.caches.entity_index_cache.borrow_mut() = None;
        self.bump_geometry_no_blocks_with(false);
    }

    pub fn bump_geometry_no_blocks_with(&mut self, full: bool) {
        if full {
            crate::entities::arch::forget_plans();
        }
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        self.epochs.geometry_epoch = epoch;
        self.invalidate_projection_bounds();
        self.caches.lighting_cache.borrow_mut().clear();
        *self.caches.document_render_env_cache.borrow_mut() = None;
        self.memos.background_image_cache.borrow_mut().clear();
        self.content_hints.has_underlays.set(None);
        self.content_hints.has_ole_frames.set(None);
        self.content_hints.has_face3d.set(None);
        self.content_hints.has_section_objects.set(None);
        self.content_hints.has_tables.set(None);
        self.refresh_feature_line_followers();
        self.civil_follow.forget();
        self.session.rebuilds.follow(&self.session.document);
        self.invalidate_dependency_index();
        self.push_geometry_delta(epoch, Vec::new(), full);
    }

    /// Invalidate the cached document render environment (fog parameters and image).
    pub fn invalidate_render_environment_cache(&self) {
        *self.caches.document_render_env_cache.borrow_mut() = None;
        self.memos.background_image_cache.borrow_mut().clear();
    }

    /// Mark the hover / box-preview / constraint / filter highlight set dirty
    /// without touching the committed-selection generation. The xray overlay
    /// keys its *selected* GPU buffers on `selection_generation`, so a
    /// rollover or marquee tick never re-uploads the (potentially huge)
    /// committed selection — only the small hover half.
    pub fn bump_hover(&mut self) {
        self.highlights.hover_generation = self.highlights.hover_generation.wrapping_add(1);
    }

    /// Invalidate the selectable-group snapshot. Call after any change that
    /// creates, edits or removes a group object (and from undo / redo, which
    /// can restore them wholesale).
    pub fn bump_groups_epoch(&mut self) {
        self.epochs.groups_epoch = self.epochs.groups_epoch.wrapping_add(1);
    }

    /// Mark the selection sets saved by name as changed.
    pub fn bump_named_selections_epoch(&mut self) {
        self.epochs.named_selections_epoch = self.epochs.named_selections_epoch.wrapping_add(1);
    }

    /// Milliseconds after the last camera change during which the view counts as
    /// "actively navigating" for interaction-LOD purposes.
    const NAV_SETTLE_MS: u128 = 130;

    /// Interaction LOD: true while the view is actively being panned / zoomed /
    /// orbited. Detected purely from `camera_generation` (bumped by every camera
    /// move) plus a short settle timer, so no navigation call site needs to opt
    /// in. Called on the render path; it stamps the change time as a side effect.
    ///
    /// While this is true the per-pixel hatch pass is skipped (it dominates the
    /// GPU frame — a full-screen procedural pattern/boundary test). When it flips
    /// back to false on settle, the frame renders hatches once and the
    /// scene-render cache holds that image, so a still view is full quality.
    pub fn navigating_lod(&self) -> bool {
        if self.view_state.picture.get() {
            return false;
        }
        let gen = self.epochs.camera_generation;
        if gen != self.view_state.nav_last_gen.get() {
            self.view_state.nav_last_gen.set(gen);
            self.view_state.nav_changed_at.set(Some(iced::time::Instant::now()));
        }
        self.view_state.nav_changed_at
            .get()
            .is_some_and(|t| t.elapsed().as_millis() < Self::NAV_SETTLE_MS)
    }

    pub fn record_nav_perf(&self, op: NavPerfOp, started: iced::time::Instant) {
        self.record_nav_perf_caused(op, "-", started);
    }

    pub fn record_nav_perf_caused(
        &self,
        op: NavPerfOp,
        cause: &'static str,
        started: iced::time::Instant,
    ) {
        if !crate::perf::enabled() {
            return;
        }
        let (space, mode) = if self.session.current_layout == "Model" {
            ("Model", "MODEL")
        } else if self.session.active_viewport.is_some() {
            ("Paper", "MSPACE")
        } else {
            ("Paper", "PSPACE")
        };
        self.view_state.nav_perf_pending.set(Some(NavPerfSample {
            op,
            cause,
            space,
            mode,
            started,
            input_ms: started.elapsed().as_secs_f64() * 1000.0,
            build_ms: 0.0,
        }));
    }

    pub(in crate::scene) fn take_nav_perf(&self) -> Option<NavPerfSample> {
        self.view_state.nav_perf_pending.take()
    }

    /// Whether the interaction-LOD hatch suppression is enabled (env
    /// `OCS_HATCH_LOD`), read once. Default OFF: the tessellated hatch pass is
    /// cheap enough that suppression — and its zoom flicker (#258) — is not
    /// needed. Kept behind the flag as a safety net for pathological drawings.
    pub fn hatch_lod_enabled(&self) -> bool {
        use std::sync::OnceLock;
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("OCS_HATCH_LOD").is_some())
    }

    /// True for a moment after the drawing's geometry changed, with levels of
    /// detail on: a view at rest asks for the levels its patched arena lacks
    /// in the frames that follow, which the subscription asks for until they
    /// land. Read when the subscription is worked out, after each message.
    pub fn geometry_settling(&self) -> bool {
        if !crate::scene::pipeline::wire_lod::enabled() {
            return false;
        }
        self.geometry_changed_ago()
            .is_some_and(|ago| ago < GEOMETRY_QUIET_MS + 300)
    }

    /// Whether the drawing's geometry has not changed for
    /// [`GEOMETRY_QUIET_MS`]: a view asks for levels of detail only then, so
    /// that a burst of edits does not gather the drawing again after each
    /// one ([`Self::geometry_settling`] keeps frames coming until then).
    pub fn geometry_quiet(&self) -> bool {
        self.geometry_changed_ago()
            .is_none_or(|ago| ago >= GEOMETRY_QUIET_MS)
    }

    /// Milliseconds since the geometry last changed, as first seen by either
    /// question above; `None` before any change (an opened drawing).
    fn geometry_changed_ago(&self) -> Option<u128> {
        let epoch = self.epochs.geometry_epoch;
        let (seen, at) = self.view_state.geometry_seen.get();
        if seen != epoch {
            let at = (seen != 0).then(iced::time::Instant::now);
            self.view_state.geometry_seen.set((epoch, at));
            return at.map(|_| 0);
        }
        at.map(|at| at.elapsed().as_millis())
    }

    /// True for a short window around navigation — used by the subscription to
    /// keep requesting frames just past the settle point so the one full-quality
    /// (hatched) frame actually renders after the cursor stops, even when no
    /// input event would otherwise trigger a redraw. Read-only (no side effect).
    pub fn is_settling(&self) -> bool {
        // A floating viewport has its own camera. Its movement need not
        // change the sheet camera generation observed by navigating_lod.
        if self.view_state.plan_preview_at.get().is_some_and(|t| t.elapsed().as_millis() < 500) {
            return true;
        }
        self.view_state.nav_changed_at
            .get()
            .is_some_and(|t| t.elapsed().as_millis() < Self::NAV_SETTLE_MS + 130)
    }
}
