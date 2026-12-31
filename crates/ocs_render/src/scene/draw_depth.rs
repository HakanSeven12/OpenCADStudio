//! Draw order as depth: the label each entity draws at and the map every
//! pipeline reads it from.

use super::*;

/// An entity's place in its block's draw order. The key that puts it there is
/// its own handle, or the one [`slot_table::DrawDepthKeys`] holds for it when
/// `moved`: a key in every entry was a third of it (#4429).
#[derive(Clone, Copy)]
pub(super) struct DrawDepthEntry {
    pub(super) handle: u64,
    pub(super) label: i32,
    /// Half the gap to the neighbours, at least 1; negative for an entity the
    /// block's sort table files under another key ([`Self::moved`]).
    signed_half_label: i32,
}

impl DrawDepthEntry {
    pub(super) fn new(handle: u64, label: i32, half_label: i32, moved: bool) -> Self {
        debug_assert!(half_label > 0);
        Self {
            handle,
            label,
            signed_half_label: if moved { -half_label } else { half_label },
        }
    }

    pub(super) fn half_label(&self) -> i32 {
        self.signed_half_label.abs()
    }

    pub(super) fn moved(&self) -> bool {
        self.signed_half_label < 0
    }

    /// What the order is sorted by: the effective key, then the handle.
    fn sort_key(&self, keys: &slot_table::DrawDepthKeys) -> (u64, u64) {
        let key = if self.moved() { keys.get(&self.handle).copied() } else { None };
        (key.unwrap_or(self.handle), self.handle)
    }

    pub(super) fn depth(&self) -> [f32; 2] {
        draw_depth_value(self.label, self.half_label())
    }
}

// Stable order-maintenance labels. Initial builds occupy the middle half of
// this space, leaving 200 million units at either end. New CAD handles are
// monotonic, so ordinary Add extends with the existing label stride without
// changing any sibling's clip-z bias. The large integer domain preserves enough
// f32 separation for nested block children even in very large drawings.
// Deleted entries remain as tombstones so Undo/Redo restores the same slot.
const DRAW_DEPTH_LABEL_MIN: i32 = -1_000_000_000;
const DRAW_DEPTH_LABEL_MAX: i32 = 1_000_000_000;
const DRAW_DEPTH_INITIAL_MIN: i32 = -800_000_000;
const DRAW_DEPTH_INITIAL_MAX: i32 = 800_000_000;
const DRAW_DEPTH_LABEL_SCALE: f32 = 1.0 / 1_073_741_824.0;

// Label stride for a block that starts empty and grows by Add: wide enough for
// the depth buffer to keep neighbours apart (about 80 steps of a 24-bit buffer
// at the default draw-order scale), and narrow enough to leave room for
// thousands of Adds before a full rebuild.
const DRAW_DEPTH_EMPTY_BLOCK_STRIDE: i32 = 1 << 18;

/// One depth entry's share of the order-independent fingerprint of a depth map.
fn draw_depth_entry_print(handle: u64, depth: [f32; 2]) -> u64 {
    let mut x = handle ^ (u64::from(depth[0].to_bits()) << 32) ^ u64::from(depth[1].to_bits()).rotate_left(17);
    // splitmix64 finaliser: entries must not cancel each other in the sum.
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn draw_depth_value(label: i32, half_label: i32) -> [f32; 2] {
    [
        (label as i64 + (1_i64 << 30)) as f32 * DRAW_DEPTH_LABEL_SCALE,
        half_label as f32 * DRAW_DEPTH_LABEL_SCALE,
    ]
}

pub(super) fn seed_draw_depth_entries(order: Vec<(u64, u64)>) -> Vec<DrawDepthEntry> {
    let count = order.len();
    let middle_capacity =
        (DRAW_DEPTH_INITIAL_MAX as i64 - DRAW_DEPTH_INITIAL_MIN as i64 - 1) as usize;
    let (low, high) = if count <= middle_capacity {
        (DRAW_DEPTH_INITIAL_MIN, DRAW_DEPTH_INITIAL_MAX)
    } else {
        (DRAW_DEPTH_LABEL_MIN, DRAW_DEPTH_LABEL_MAX)
    };
    let span = high as i64 - low as i64;
    let step = (span / (count as i64 + 1)).max(1);
    // Not collected: that would reuse the room `order` grew into, up to twice
    // what the entries take.
    let mut entries = Vec::with_capacity(count);
    entries.extend(order.into_iter().enumerate().map(|(index, (handle, effective))| {
        DrawDepthEntry::new(
            handle,
            (low as i64 + step * (index as i64 + 1)) as i32,
            (step / 2).max(1) as i32,
            effective != handle,
        )
    }));
    entries
}

pub(super) fn inserted_draw_depth_label(
    order: &[DrawDepthEntry],
    position: usize,
    remaining: usize,
) -> Option<(i32, i32)> {
    match (
        position.checked_sub(1).and_then(|index| order.get(index)),
        order.get(position),
    ) {
        // A block that starts empty grows from the low end of the initial range
        // by a fixed stride. A (0, 1) seed spaced a new drawing's entities two
        // labels apart, too close for the depth buffer, so draw order, masks
        // and wipeouts had no effect in it.
        (None, None) => Some((DRAW_DEPTH_INITIAL_MIN, DRAW_DEPTH_EMPTY_BLOCK_STRIDE / 2)),
        (Some(left), None) => {
            // With a single entry there is no previous gap to repeat (index
            // `position - 2` would be `left` itself, giving a zero stride), so
            // fall back to the entry's reserved half gap.
            let stride = position
                .checked_sub(2)
                .and_then(|index| order.get(index))
                .map(|previous| left.label - previous.label)
                .unwrap_or(left.half_label().saturating_mul(2))
                .max(1);
            // A sparse block (a sheet's few viewports) repeating its seed
            // stride ran out of range after an addition or two, and every
            // later one relabelled the whole drawing (~60 ms) and rebuilt each
            // viewport's buffers. Its tail grows by the empty-block stride,
            // sharing half the room left among the remaining checkout copies.
            let room = (DRAW_DEPTH_LABEL_MAX as i64 - left.label as i64) / 2 / (remaining as i64 + 1);
            let stride = (stride as i64).min(DRAW_DEPTH_EMPTY_BLOCK_STRIDE as i64).min(room) as i32;
            if stride < 1 {
                return None;
            }
            let label = left.label.checked_add(stride)?;
            (label <= DRAW_DEPTH_LABEL_MAX).then_some((label, (stride / 2).max(1)))
        }
        (None, Some(right)) => {
            let stride = order
                .get(1)
                .map(|next| next.label - right.label)
                .unwrap_or(right.half_label().saturating_mul(2))
                .max(1);
            // As at the tail.
            let room = (right.label as i64 - DRAW_DEPTH_LABEL_MIN as i64) / 2;
            let stride = (stride as i64).min(DRAW_DEPTH_EMPTY_BLOCK_STRIDE as i64).min(room) as i32;
            if stride < 1 {
                return None;
            }
            let label = right.label.checked_sub(stride)?;
            (label >= DRAW_DEPTH_LABEL_MIN).then_some((label, (stride / 2).max(1)))
        }
        (Some(left), Some(right)) if right.label - left.label > 1 => {
            let label = left.label + (right.label - left.label) / 2;
            let nearest = (label - left.label).min(right.label - label);
            Some((label, (nearest / 2).max(1)))
        }
        _ => None,
    }
}

/// The entry of `handle` in a block's order, which is sorted by effective key
/// and then by handle. `keys` says where an entity the sort table moved was
/// filed, so it is searched for like any other.
pub(super) fn draw_depth_entry<'a>(
    order: &'a [DrawDepthEntry],
    keys: &slot_table::DrawDepthKeys,
    handle: u64,
) -> Option<&'a DrawDepthEntry> {
    let effective = keys.get(&handle).copied().unwrap_or(handle);
    order
        .binary_search_by_key(&(effective, handle), |entry| entry.sort_key(keys))
        .ok()
        .map(|index| &order[index])
}

/// The draw order table of `block`, by its extension dictionary.
fn sort_table(
    doc: &document::Document,
    block: Handle,
) -> Option<&document::objects::SortEntitiesTable> {
    use document::objects::{ObjectType, SortEntitiesTable};
    let ObjectType::Dictionary(dictionary) = doc.objects.get(&doc.extension_dictionary_handle(block)?)? else {
        return None;
    };
    let (_, table) = dictionary
        .entries
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(SortEntitiesTable::DICTIONARY_KEY))?;
    match doc.objects.get(table)? {
        ObjectType::SortEntitiesTable(table) => Some(table),
        _ => None,
    }
}

/// The block whose order holds `handle`'s entry, removed entities' tombstones
/// included: the one `owners` lists, or else the cache's home block when its
/// order has the entity.
fn draw_depth_owner(cache: &DrawDepthCache, handle: u64) -> Option<Handle> {
    cache.owners.get(&handle).copied().or_else(|| {
        let order = cache.blocks.get(&cache.home)?;
        draw_depth_entry(order, &cache.keys, handle).map(|_| cache.home)
    })
}

/// The block whose entities [`draw_depth_owner`] finds without an `owners`
/// entry: the one with the most of them. That is model space in most
/// drawings, but a drawing laid out on a sheet or in one large block holds
/// nearly all of its entities there instead (#4429).
fn draw_depth_home<V>(blocks: &HashMap<Handle, Vec<V>>, model: Handle) -> Handle {
    blocks
        .iter()
        .max_by_key(|(block, order)| (order.len(), **block == model, block.value()))
        .map_or(model, |(block, _)| *block)
}

/// Objects drawn at their true depth instead of their place in the order.
fn keeps_true_depth(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Solid3D(_)
            | EntityType::Region(_)
            | EntityType::Body(_)
            | EntityType::Surface(_)
            | EntityType::Mesh(_)
            | EntityType::PolygonMesh(_)
            | EntityType::PolyfaceMesh(_)
    )
}

#[derive(Clone)]
pub struct DrawDepthCache {
    pub(super) epoch: u64,
    /// Only the first depth rebuild for this exact xref reload may keep
    /// unchanged placements. Any intervening geometry edit cancels it.
    pub(super) refedit_reload: Option<u64>,
    pub(super) depths: Arc<crate::scene::slot_table::DrawDepthMap>,
    /// The same for the objects that keep their true depth
    /// ([`keeps_true_depth`]) and the block references that can hold them:
    /// only the wireframes go by it.
    pub(super) solids: Arc<crate::scene::slot_table::DrawDepthMap>,
    /// Per-block stable order labels, including deleted tombstones retained for
    /// symmetric Undo/Redo.
    pub(super) blocks: HashMap<Handle, Vec<DrawDepthEntry>>,
    /// Reverse owner lookup retained across removal for tombstone restoration.
    /// Only the entities of other blocks than `home` are listed: those of
    /// `home`, nearly every entity of a large drawing, [`draw_depth_owner`]
    /// finds in its order (#4429).
    pub(super) owners: slot_table::DrawDepthOwners,
    /// The effective keys of the entities, tombstones included, that a sort
    /// table files under another key than their handle.
    pub(super) keys: slot_table::DrawDepthKeys,
    /// The block [`draw_depth_home`] chose when the cache was built. It stays
    /// for the cache's life, so a tombstone is looked up where it was filed.
    pub(super) home: Handle,
}

/// Added and removed objects being replayed into the retained labels.
struct DepthPatch<'a> {
    scene: &'a Scene,
    cache: DrawDepthCache,
    model: Handle,
    sheets: HashSet<Handle>,
    prints: [u64; 2],
    /// What a block defined since holds, spread over the whole
    /// range once it is all known: its references draw it within
    /// the narrow band of their own depth, where the labels of a
    /// block growing by the stride would round to one depth.
    defined: HashMap<Handle, Vec<(u64, u64)>>,
    tables: HashMap<Handle, Option<&'a document::objects::SortEntitiesTable>>,
}

impl<'a> DepthPatch<'a> {
    fn new(scene: &'a Scene, cache: DrawDepthCache) -> Self {
        Self {
            scene,
            cache,
            model: scene.model_space_block_handle(),
            sheets: scene.draw_depth_sheet_blocks(),
            prints: scene.epochs.draw_depth_prints.get(),
            defined: HashMap::default(),
            tables: HashMap::default(),
        }
    }

    fn account(&mut self, block: Handle, delta: u64, add: bool) {
        let sides = Scene::draw_depth_sides(block, self.model, &self.sheets);
        for (side, counts) in sides.into_iter().enumerate() {
            if counts {
                self.prints[side] = if add {
                    self.prints[side].wrapping_add(delta)
                } else {
                    self.prints[side].wrapping_sub(delta)
                };
            }
        }
    }

    fn set_depth(&mut self, block: Handle, value: u64, depth: [f32; 2]) {
        if let Some(old) = Arc::make_mut(&mut self.cache.depths).insert(value, depth) {
            self.account(block, draw_depth_entry_print(value, old), false);
        }
        self.account(block, draw_depth_entry_print(value, depth), true);
    }

    /// Gives `entity` its depth: a solid only its place in the order.
    fn place(&mut self, entity: &EntityType, block: Handle, value: u64, depth: [f32; 2]) {
        let solid = keeps_true_depth(entity);
        if solid || matches!(entity, EntityType::Insert(_)) {
            Arc::make_mut(&mut self.cache.solids).insert(value, depth);
        }
        if !solid {
            self.set_depth(block, value, depth);
        }
    }

    fn remove(&mut self, handle: Handle) {
        Arc::make_mut(&mut self.cache.solids).remove(&handle.value());
        if let Some(old) = Arc::make_mut(&mut self.cache.depths).remove(&handle.value()) {
            let block = draw_depth_owner(&self.cache, handle.value()).unwrap_or(self.model);
            self.account(block, draw_depth_entry_print(handle.value(), old), false);
        }
    }

    /// `remaining` additions still to come are left room beside this one.
    fn add(
        &mut self,
        handle: Handle,
        entity: &EntityType,
        remaining: usize,
    ) -> Result<(), &'static str> {
        let common = entity.common();
        let block = if common.owner_handle.is_null() {
            self.model
        } else {
            common.owner_handle
        };
        let value = handle.value();
        if let Some(known_block) = draw_depth_owner(&self.cache, value) {
            if known_block != block {
                return Err("owner-moved");
            }
            let depth = self
                .cache
                .blocks
                .get(&block)
                .and_then(|order| draw_depth_entry(order, &self.cache.keys, value))
                .ok_or("restore-missing")?
                .depth();
            self.place(entity, block, value, depth);
            return Ok(());
        }
        // The members of a block can come with an order
        // of their own, as those of a dynamic block's
        // representation do: its table decides (#5309).
        let definition =
            block != self.model && block != self.cache.home && !self.sheets.contains(&block);
        let document = &self.scene.session.document;
        if definition
            && self
                .tables
                .entry(block)
                .or_insert_with(|| sort_table(document, block))
                .is_some_and(|table| table.contains(handle))
        {
            return Err("sort-override");
        }
        // Any other new handle has no SortEntitiesTable
        // override; its effective key is its own handle.
        if definition && !self.cache.blocks.contains_key(&block) {
            self.defined.entry(block).or_default().push((value, value));
            return Ok(());
        }
        let order = self.cache.blocks.entry(block).or_default();
        let position =
            order.partition_point(|entry| entry.sort_key(&self.cache.keys) <= (value, value));
        // Pathological middle insertion exhausted the
        // reserved label gap. A full rebuild is the safe
        // rare fallback (ordinary monotonic adds use the
        // two-million-slot tail reserve).
        let (label, half_label) =
            inserted_draw_depth_label(order, position, remaining).ok_or("label-gap")?;
        order.insert(position, DrawDepthEntry::new(value, label, half_label, false));
        if block != self.cache.home {
            self.cache.owners.insert(value, block);
        }
        self.place(entity, block, value, draw_depth_value(label, half_label));
        Ok(())
    }

    /// Labels the blocks defined since and hands the cache over, up to date.
    fn finish(mut self) -> DrawDepthCache {
        for (block, order) in std::mem::take(&mut self.defined) {
            let entries = seed_draw_depth_entries(order);
            for entry in &entries {
                self.cache.owners.insert(entry.handle, block);
                self.set_depth(block, entry.handle, entry.depth());
            }
            self.cache.blocks.insert(block, entries);
        }
        self.scene.epochs.draw_depth_prints.set(self.prints);
        self.cache.epoch = self.scene.epochs.geometry_epoch;
        self.cache
    }
}

impl Scene {
    /// Where each wire lies in the order of a plot. The edges of a solid or
    /// mesh take the place of their object, as in the 2-D wireframe. The faces
    /// a shaded view fills lie under all the rest, in the order they come in:
    /// what is behind them is out of the plot already. Not so behind a 3D face
    /// that is seen through, which has the place of its object.
    pub fn plot_wire_depths(&self, wires: &[WireModel]) -> Vec<f32> {
        let depths = self.draw_depth_map();
        let solids = self.solid_draw_order();
        let in_order = |wire: &WireModel| {
            Self::handle_from_wire_name(&wire.name)
                .is_some_and(|handle| depths.contains_key(&handle.value()))
        };
        wires
            .iter()
            .map(|wire| {
                let face = wire.fill_is_3d && !wire.fill_tris.is_empty();
                if face && wire.color[3] >= plot_hiding::OPAQUE {
                    return 0.0;
                }
                let by = if face || in_order(wire) { &depths } else { &solids };
                pipeline::wire_gpu::wire_draw_depth(wire, by.as_ref())
            })
            .collect()
    }

    /// Invalidate only the draw-order depth cache without dropping geometry tessellation.
    pub fn invalidate_draw_depth(&self) {
        *self.caches.draw_depth_cache.borrow_mut() = None;
    }

    /// Per-entity stable draw-order depth, keyed by entity handle value.
    /// A full build assigns sparse labels in effective draw order. Incremental
    /// Add/Remove then changes only the named handle: existing siblings retain
    /// their depth, avoiding an O(all entities) map rewrite and GPU const upload.
    /// See [`Self::draw_depth_generation`].
    pub(in crate::scene) fn draw_depth_generation(&self) -> u64 {
        self.epochs.draw_depth_generation.get()
    }

    /// [`Self::draw_depth_generation`] of the depths a sheet's own objects
    /// (`sheet`) or model content draws with.
    pub(in crate::scene) fn draw_depth_side_generation(&self, sheet: bool) -> u64 {
        self.epochs.draw_depth_side_generations.get()[usize::from(sheet)]
    }

    /// Which fingerprints a block's depths count in: model content, sheets.
    fn draw_depth_sides(block: Handle, model: Handle, sheets: &HashSet<Handle>) -> [bool; 2] {
        [!sheets.contains(&block), block != model]
    }

    fn draw_depth_sheet_blocks(&self) -> HashSet<Handle> {
        let model = self.model_space_block_handle();
        let mut sheets = self.session.layout_block_handles();
        sheets.remove(&model);
        sheets
    }

    #[doc(hidden)]
    pub fn draw_depth_map(&self) -> Arc<crate::scene::slot_table::DrawDepthMap> {
        self.update_draw_depth_map(false)
    }

    /// Only a REFEDIT checkout needs to fit the whole temporary batch at
    /// once. Ordinary edits keep their normal spacing and respread policy.
    pub(super) fn update_draw_depth_map(&self, checkout: bool) -> Arc<crate::scene::slot_table::DrawDepthMap> {
        {
            let cache = self.caches.draw_depth_cache.borrow();
            if let Some(cache) = cache.as_ref() {
                if cache.epoch == self.epochs.geometry_epoch {
                    return Arc::clone(&cache.depths);
                }
            }
        }
        let perf = crate::perf::enabled();
        let t_depth = iced::time::Instant::now();

        // Replay Add/Remove into the retained sparse order directory. Removed
        // entries stay in `blocks`/`owners` as tombstones, so Undo/Redo restores
        // their exact prior label without shifting a sibling.
        let stale_cache = self.caches.draw_depth_cache.borrow_mut().take();
        let handed_out = stale_cache.is_some() || self.epochs.draw_depth_generation.get() != 0;
        let previous_depths = stale_cache
            .as_ref()
            .filter(|cache| cache.refedit_reload == Some(self.epochs.geometry_epoch))
            .map(|cache| (Arc::clone(&cache.depths), Arc::clone(&cache.solids)));
        let mut fallback = if stale_cache.is_some() { "journal" } else { "no-cache" };
        if let Some(mut cache) = stale_cache {
            if let Some(mut deltas) = self.replay_spatial_changes_since(cache.epoch) {
                // The replay hands its changes over in no order. Taken out of
                // order, a batch lands in the middle of itself: each addition
                // halves the room left there, and a few hundred used it up
                // and spread every depth again.
                deltas.sort_unstable_by_key(|(handle, _)| handle.value());
                if deltas
                    .iter()
                    .all(|(_, kind)| matches!(kind, ChangeKind::Modified))
                {
                    cache.epoch = self.epochs.geometry_epoch;
                    let arc = Arc::clone(&cache.depths);
                    *self.caches.draw_depth_cache.borrow_mut() = Some(cache);
                    return arc;
                }

                match self.patch_draw_depths(cache, &deltas, checkout) {
                    Ok(arc) => {
                        if perf {
                            crate::perf_record!(
                                "[perf] draw-depth-patch {:>7.1}ms entries={} changes={}",
                                t_depth.elapsed().as_secs_f64() * 1000.0,
                                arc.len(),
                                deltas.len(),
                            );
                        }
                        return arc;
                    }
                    Err(reason) => fallback = reason,
                }
            }
        }

        let arc = self.rebuild_draw_depths(handed_out, previous_depths);
        if perf {
            crate::perf_record!(
                "[perf] draw-depth     {:>7.1}ms entries={} reason={fallback}",
                t_depth.elapsed().as_secs_f64() * 1000.0,
                arc.len(),
            );
        }
        arc
    }

    /// Replays added and removed objects into the retained labels and keeps
    /// the result. An error says why every label has to be assigned again.
    fn patch_draw_depths(
        &self,
        cache: DrawDepthCache,
        deltas: &[(Handle, ChangeKind)],
        checkout: bool,
    ) -> Result<Arc<slot_table::DrawDepthMap>, &'static str> {
        let mut patch = DepthPatch::new(self, cache);
        for (index, &(handle, kind)) in deltas.iter().enumerate() {
            match kind {
                ChangeKind::Modified | ChangeKind::Record => {}
                ChangeKind::Removed => patch.remove(handle),
                ChangeKind::Added => {
                    let Some(entity) = self.session.document.get_entity(handle) else {
                        continue;
                    };
                    let remaining = if checkout { deltas.len() - index - 1 } else { 0 };
                    patch.add(handle, entity, remaining)?;
                }
            }
        }
        let cache = patch.finish();
        let arc = Arc::clone(&cache.depths);
        *self.caches.draw_depth_cache.borrow_mut() = Some(cache);
        Ok(arc)
    }

    /// Assigns every label afresh, and moves the depth generation on when an
    /// object came out at another depth than `previous_depths` gave it.
    fn rebuild_draw_depths(
        &self,
        handed_out: bool,
        previous_depths: Option<(Arc<slot_table::DrawDepthMap>, Arc<slot_table::DrawDepthMap>)>,
    ) -> Arc<slot_table::DrawDepthMap> {
        use document::objects::ObjectType;
        // Per-block SortEntitiesTable overrides: block -> (entity_val -> sort_val).
        let mut overrides: HashMap<Handle, HashMap<u64, u64>> = HashMap::default();
        for obj in self.session.document.objects.values() {
            if let ObjectType::SortEntitiesTable(t) = obj {
                if !t.is_empty() {
                    overrides.insert(
                        t.block_owner_handle,
                        t.entries()
                            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
                            .collect(),
                    );
                }
            }
        }
        let ms = self.model_space_block_handle();
        // Group entities by owning block, carrying each entity's effective key.
        let mut by_block: HashMap<Handle, Vec<(u64, u64)>> = HashMap::default();
        // 3D meshes keep real geometric depth — their place in the order goes
        // in a map of its own, so 3D occlusion is never flattened.
        let mut true_depth: HashSet<u64> = HashSet::default();
        let mut block_references: HashSet<u64> = HashSet::default();
        for e in self.session.document.entities() {
            let c = e.common();
            if keeps_true_depth(e) {
                true_depth.insert(c.handle.value());
            } else if matches!(e, EntityType::Insert(_)) {
                block_references.insert(c.handle.value());
            }
            let block = if c.owner_handle.is_null() {
                ms
            } else {
                c.owner_handle
            };
            let hv = c.handle.value();
            let eff = overrides
                .get(&block)
                .and_then(|m| m.get(&hv))
                .copied()
                .unwrap_or(hv);
            by_block.entry(block).or_default().push((hv, eff));
        }
        let total_entries: usize = by_block.values().map(Vec::len).sum();
        let mut depth_map: crate::scene::slot_table::DrawDepthMap =
            slot_table::DrawDepthMap::with_capacity(total_entries);
        let mut solids = slot_table::DrawDepthMap::new();
        let mut owners = slot_table::DrawDepthOwners::new();
        let mut keys = slot_table::DrawDepthKeys::new();
        let mut blocks: HashMap<Handle, Vec<DrawDepthEntry>> =
            HashMap::with_capacity_and_hasher(by_block.len(), Default::default());
        let home = draw_depth_home(&by_block, ms);
        for (block, mut order) in by_block {
            order.sort_unstable_by_key(|(handle, effective)| (*effective, *handle));
            for &(handle, effective) in order.iter().filter(|(handle, effective)| handle != effective) {
                keys.insert(handle, effective);
            }
            let entries = seed_draw_depth_entries(order);
            for entry in &entries {
                let depth = entry.depth();
                let solid = true_depth.contains(&entry.handle);
                if solid || block_references.contains(&entry.handle) {
                    solids.insert(entry.handle, depth);
                }
                if !solid {
                    depth_map.insert(entry.handle, depth);
                }
                if block != home {
                    owners.insert(entry.handle, block);
                }
            }
            blocks.insert(block, entries);
        }
        // The labels were assigned afresh, so an existing entity's depth can
        // have moved: anything holding a baked depth rebuilds, unless every
        // depth came out as it was (the same order labels the same).
        let sheets = self.draw_depth_sheet_blocks();
        let mut prints = [0u64; 2];
        for (&block, entries) in &blocks {
            let sides = Self::draw_depth_sides(block, ms, &sheets);
            for entry in entries {
                let Some(&depth) = depth_map.get(&entry.handle) else {
                    continue;
                };
                let print = draw_depth_entry_print(entry.handle, depth);
                for (side, counts) in sides.into_iter().enumerate() {
                    if counts {
                        prints[side] = prints[side].wrapping_add(print);
                    }
                }
            }
        }
        let first = self.epochs.draw_depth_generation.get() == 0;
        let held = self.epochs.draw_depth_prints.get();
        // A reloaded xref gets fresh handles and may bring its own SORTENTS
        // table. Recompute the exact order, but keep the depth generation if
        // no surviving entity moved. Changed definitions and placements have
        // already been evicted by the REFEDIT reference scan.
        let unchanged = previous_depths.is_some_and(|(old, old_solids)| {
            depth_map.iter().all(|(h, d)| old.get(&h).is_none_or(|prior| prior == d))
                && solids.iter().all(|(h, d)| old_solids.get(&h).is_none_or(|prior| prior == d))
        });
        if first || (prints != held && !unchanged) {
            let next = self.epochs.draw_depth_generation.get().wrapping_add(1);
            self.epochs.draw_depth_generation.set(next);
            if handed_out {
                self.epochs.draw_depths_moved_epoch.set(self.epochs.geometry_epoch);
            }
            let mut sides = self.epochs.draw_depth_side_generations.get();
            for side in 0..2 {
                if first || prints[side] != held[side] {
                    sides[side] = next;
                }
            }
            self.epochs.draw_depth_side_generations.set(sides);
        }
        self.epochs.draw_depth_prints.set(prints);
        let arc = Arc::new(depth_map);
        *self.caches.draw_depth_cache.borrow_mut() = Some(DrawDepthCache {
            epoch: self.epochs.geometry_epoch,
            refedit_reload: None,
            depths: Arc::clone(&arc),
            solids: Arc::new(solids),
            blocks,
            owners,
            keys,
            home,
        });
        arc
    }

    /// Where the meshes, the solids and the block references lie in the same
    /// order as [`Self::draw_depth_map`].
    pub(in crate::scene) fn solid_draw_order(&self) -> Arc<slot_table::DrawDepthMap> {
        self.draw_depth_map();
        let cache = self.caches.draw_depth_cache.borrow();
        cache.as_ref().map(|cache| Arc::clone(&cache.solids)).unwrap_or_default()
    }
}
