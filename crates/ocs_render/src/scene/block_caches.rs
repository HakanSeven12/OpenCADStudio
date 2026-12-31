//! The tessellated block definitions, and which of them an annotation scale
//! reaches.

use super::*;

impl Scene {
    /// Get (or build on miss) the block-definition cache for the current epoch.
    /// Built single-threaded — recursive nested expansion makes parallelization
    /// fiddly and the cache only rebuilds when geometry actually changes.
    /// Whether any block definition holds an annotative member, the only way
    /// the annotation scale reaches a definition's wires.
    pub(super) fn blocks_hold_annotative(&self) -> bool {
        !self.annotative_blocks().is_empty()
    }

    /// The block definitions holding an annotative member (or a reference to
    /// an annotative block), by block epoch: what a new annotation scale
    /// rebuilds of a block cache.
    fn annotative_blocks(&self) -> Arc<HashSet<String>> {
        if let Some((epoch, names)) = self.memos.blocks_hold_annotative.borrow().as_ref() {
            if *epoch == self.epochs.block_epoch {
                return Arc::clone(names);
            }
        }
        let document = &self.session.document;
        let names: HashSet<String> = document
            .block_records
            .iter()
            .filter(|record| {
                let name = record.name.to_ascii_lowercase();
                !record.is_layout()
                    && !name.starts_with("*model_space")
                    && !name.starts_with("*paper_space")
                    && record.entity_handles.iter().any(|&handle| {
                        document.get_entity(handle).is_some_and(|entity| {
                            crate::scene::annotative::is_annotative(document, entity)
                                || matches!(entity, EntityType::Insert(insert)
                                    if crate::scene::annotative::block_is_annotative(document, &insert.block_name))
                        })
                    })
            })
            .map(|record| record.name.clone())
            .collect();
        let names = Arc::new(names);
        *self.memos.blocks_hold_annotative.borrow_mut() = Some((self.epochs.block_epoch, Arc::clone(&names)));
        names
    }

    /// Blocks whose drawing follows the annotation scale: annotative ones,
    /// those holding an annotative member, and any block referencing one of
    /// those at any depth.
    pub(crate) fn scale_reaching_blocks(&self) -> Arc<HashSet<String>> {
        if let Some((epoch, names)) = self.memos.scale_reaching_blocks.borrow().as_ref() {
            if *epoch == self.epochs.block_epoch {
                return Arc::clone(names);
            }
        }
        let document = &self.session.document;
        let mut reached: HashSet<String> = self.annotative_blocks().iter().map(|name| name.to_ascii_uppercase()).collect();
        // One pass for each block's referencing blocks, then a walk up from
        // the annotative ones: re-scanning every definition until nothing
        // grew cost tens of milliseconds on a large drawing.
        let mut parents: HashMap<String, Vec<String>> = HashMap::default();
        for record in document.block_records.iter() {
            let name = record.name.to_ascii_uppercase();
            if crate::scene::annotative::block_is_annotative(document, &record.name) {
                reached.insert(name.clone());
            }
            for &handle in &record.entity_handles {
                if let Some(EntityType::Insert(insert)) = document.get_entity(handle) {
                    parents.entry(insert.block_name.to_ascii_uppercase()).or_default().push(name.clone());
                }
            }
        }
        let mut queue: Vec<String> = reached.iter().cloned().collect();
        while let Some(name) = queue.pop() {
            for parent in parents.get(&name).into_iter().flatten() {
                if reached.insert(parent.clone()) {
                    queue.push(parent.clone());
                }
            }
        }
        let reached = Arc::new(reached);
        *self.memos.scale_reaching_blocks.borrow_mut() = Some((self.epochs.block_epoch, Arc::clone(&reached)));
        reached
    }

    /// Whether the annotation scale reaches a viewport's fills, images or
    /// meshes: an annotative hatch, an annotative block (scaled whole at its
    /// reference) or an annotative block member. Without one, viewports of
    /// every scale share them (a new MVIEW scale rebuilt every fill, ~90 ms).
    pub(super) fn fills_follow_scale(&self) -> bool {
        if let Some((epoch, follows)) = self.memos.fills_follow_scale.get() {
            if epoch == self.epochs.geometry_epoch {
                return follows;
            }
        }
        let document = &self.session.document;
        let follows = self.blocks_hold_annotative()
            || document
                .block_records
                .iter()
                .any(|record| crate::scene::annotative::block_is_annotative(document, &record.name))
            || self.models.hatches.keys().any(|&handle| {
                document
                    .get_entity(handle)
                    .is_some_and(|entity| crate::scene::annotative::is_annotative(document, entity))
            });
        self.memos.fills_follow_scale.set(Some((self.epochs.geometry_epoch, follows)));
        follows
    }

    /// Whether the annotation scale reaches an image or a solid: only through
    /// a block it reaches (an annotative one, or one holding annotative
    /// members) that holds one. Images and solids are never annotative
    /// themselves, so otherwise every viewport scale shares them.
    pub(super) fn solids_follow_scale(&self) -> bool {
        if let Some((epoch, follows)) = self.memos.solids_follow_scale.get() {
            if epoch == self.epochs.block_epoch {
                return follows;
            }
        }
        let reached = self.scale_reaching_blocks();
        let follows = !reached.is_empty() && {
            let document = &self.session.document;
            // Blocks holding a solid or an image, at any depth.
            let mut parents: HashMap<String, Vec<String>> = HashMap::default();
            let mut holding: HashSet<String> = HashSet::default();
            for record in document.block_records.iter() {
                let name = record.name.to_ascii_uppercase();
                for &handle in &record.entity_handles {
                    match document.get_entity(handle) {
                        Some(EntityType::Insert(insert)) => {
                            parents.entry(insert.block_name.to_ascii_uppercase()).or_default().push(name.clone());
                        }
                        Some(
                            EntityType::Solid3D(_)
                            | EntityType::Region(_)
                            | EntityType::Body(_)
                            | EntityType::Surface(_)
                            | EntityType::Mesh(_)
                            | EntityType::PolyfaceMesh(_)
                            | EntityType::PolygonMesh(_)
                            | EntityType::RasterImage(_)
                            | EntityType::Ole2Frame(_),
                        ) => {
                            holding.insert(name.clone());
                        }
                        _ => {}
                    }
                }
            }
            let mut queue: Vec<String> = holding.iter().cloned().collect();
            while let Some(name) = queue.pop() {
                for parent in parents.get(&name).into_iter().flatten() {
                    if holding.insert(parent.clone()) {
                        queue.push(parent.clone());
                    }
                }
            }
            reached.iter().any(|name| holding.contains(name))
        };
        self.memos.solids_follow_scale.set(Some((self.epochs.block_epoch, follows)));
        follows
    }

    /// Whether the block caches hold every definition `entity` is drawn with.
    /// They hold only blocks in use when they were built; the first use of
    /// another draws it without the draw order of its members, until the next
    /// rebuild.
    pub fn block_caches_hold(&self, entity: &EntityType) -> bool {
        !entity_uses_block_cache(entity)
            || self
                .caches
                .block_defn_cache
                .borrow()
                .values()
                .all(|(_, cache)| cache.holds_blocks_of(&self.session.document, entity))
    }

    /// Everything a block cache depends on but the annotation scale: caches of
    /// one family differ only in their annotative members.
    fn block_cache_family(&self, bg: [f32; 4], all_visible: bool, viewport: Option<Handle>) -> u64 {
        let mut key = 0u64;
        for component in self.key_bg(bg) {
            key = key.rotate_left(13) ^ component.to_bits() as u64;
        }
        key = key.rotate_left(13) ^ all_visible as u64;
        key = key.rotate_left(13) ^ viewport.map(|handle| handle.value()).unwrap_or(0);
        // Loading a linetype does not move the block epoch, and a cache built
        // before the drawing had a complex one kept no path for its children.
        key = key.rotate_left(13) ^ crate::catalog::linetypes::defines_complex_lt(&self.session.document) as u64;
        // Members bake their block-local rank from the depth map, so a full
        // rebuild that moves depths without a block edit (a pasted block's
        // members after BCLOSE, #5167) must not hand back the old ranks.
        self.draw_depth_map();
        key = key.rotate_left(13) ^ self.draw_depth_generation();
        key ^= u64::from(self.tessellation.off_plan.get()) << 63;
        let text_halos = self.session.visibility.text_halos.layers();
        if !text_halos.is_empty() {
            key = key.rotate_left(13) ^ std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, text_halos);
        }
        key
    }

    /// The current cache of another scale of `family`.
    fn block_cache_of_family(&self, family: u64) -> Option<Arc<cache::block_cache::BlockCache>> {
        let cache = self.caches.block_defn_cache.borrow();
        cache
            .iter()
            .find(|(other, (epoch, defns))| {
                *epoch == self.epochs.block_epoch
                    && **other ^ scale_mix(defns.scale_handle) == family
            })
            .map(|(_, (_, defns))| Arc::clone(defns))
    }

    pub fn block_cache_arc_for(
        &self,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Arc<cache::block_cache::BlockCache> {
        // A viewport only changes block content through its layer overrides.
        // One without any draws the blocks like every other, so it shares
        // their cache instead of rebuilding every definition for itself.
        let viewport = viewport.filter(|_| self.viewport_style_key(viewport) != 0);
        // The scale reaches a definition only through annotative members: with
        // none, every viewport scale shares one cache instead of rebuilding
        // all definitions per scale (~120 ms each new MVIEW scale).
        let annotation_scale_handle = annotation_scale_handle.filter(|_| self.blocks_hold_annotative());
        // Showing every annotative object or not (on in Model, off on a sheet
        // by default) reaches a definition the same way: with none, Model and
        // the sheets share one cache instead of rebuilding every definition
        // on the first switch between them.
        let all_visible = all_visible || !self.blocks_hold_annotative();
        let bg = self.current_bg();
        let family = self.block_cache_family(bg, all_visible, viewport);
        let key = family ^ scale_mix(annotation_scale_handle);
        let stale = {
            let cache = self.caches.block_defn_cache.borrow();
            match cache.get(&key) {
                Some((epoch, arc)) if *epoch == self.epochs.block_epoch => return Arc::clone(arc),
                Some((epoch, arc)) => Some((*epoch, Arc::clone(arc))),
                None => None,
            }
        };
        // Only layers were switched since this cache was built: rebuild the
        // definitions that hold their objects, keep the rest.
        if let (Some((epoch, old)), Some((from, to, names))) =
            (stale, self.memos.block_visibility_edits.as_ref())
        {
            if epoch == *from && *to == self.epochs.block_epoch {
                let started = crate::perf::enabled().then(iced::time::Instant::now);
                let solid_snaps = self.block_solid_snaps();
                let snaps_ms = crate::perf::elapsed_ms(started);
                let t_depths = started.map(|_| iced::time::Instant::now());
                let depths = self.draw_depth_map();
                let depths_ms = crate::perf::elapsed_ms(t_depths);
                let mut built = old.with_rebuilt_blocks(
                    &self.session.document,
                    names,
                    cache::block_cache::BlockBuild {
                        anno_scale: 1.0,
                        annotation_scale_handle,
                        all_visible,
                        bg_color: bg,
                        viewport,
                        depth_map: &depths,
                        display_options: self.display_options(),
                    },
                    &solid_snaps,
                );
                if self.constraint_shading_active() {
                    built.disable_prototypes();
                }
                built.scale_handle = annotation_scale_handle;
                built.refedit_placements = self.caches.refedit_placements.clone();
                if started.is_some() {
                    crate::perf_record!(
                        "[perf] blk_cache-rebuild total={:.1}ms solid_snaps={snaps_ms:.1}ms depths={depths_ms:.1}ms changed={}",
                        crate::perf::elapsed_ms(started),
                        names.len(),
                    );
                }
                let arc = Arc::new(built);
                if viewport.is_none()
                    && names.len() >= 64
                    && self.caches.model_layer_restore.borrow().is_some()
                {
                    self.remember_visible_blocks(key, epoch, old, &arc);
                }
                let mut cache = self.caches.block_defn_cache.borrow_mut();
                self.bound_block_defn_cache(&mut cache);
                cache.insert(key, (self.epochs.block_epoch, Arc::clone(&arc)));
                return arc;
            }
        }
        // Another scale of the same family is current: only the definitions
        // holding annotative members differ (85 ms for every definition of a
        // large drawing on each new viewport scale).
        let sibling = (!self.constraint_shading_active())
            .then(|| self.block_cache_of_family(family))
            .flatten();
        if let Some(sibling) = sibling {
            let started = crate::perf::enabled().then(iced::time::Instant::now);
            let names = self.annotative_blocks();
            let mut built = sibling.with_rebuilt_blocks(
                &self.session.document,
                &names,
                cache::block_cache::BlockBuild {
                    anno_scale: 1.0,
                    annotation_scale_handle,
                    all_visible,
                    bg_color: bg,
                    viewport,
                    depth_map: &self.draw_depth_map(),
                    display_options: self.display_options(),
                },
                &self.block_solid_snaps(),
            );
            built.scale_handle = annotation_scale_handle;
            built.refedit_placements = self.caches.refedit_placements.clone();
            if started.is_some() {
                crate::perf_record!(
                    "[perf] blk_cache-scale total={:.1}ms rebuilt={}",
                    crate::perf::elapsed_ms(started),
                    names.len()
                );
            }
            let arc = Arc::new(built);
            let mut cache = self.caches.block_defn_cache.borrow_mut();
            self.bound_block_defn_cache(&mut cache);
            cache.insert(key, (self.epochs.block_epoch, Arc::clone(&arc)));
            return arc;
        }
        // Block definitions are cached at block-local size (annotation scale
        // 1.0). An annotative block scales as ONE unit at the INSERT level, so
        // its internal geometry / text / attributes must NOT be scaled
        // individually because that would apply the same scale twice.
        let solid_snaps = self.block_solid_snaps();
        let mut built = cache::block_cache::BlockCache::build_with_solid_snaps(
            &self.session.document,
            cache::block_cache::BlockBuild {
                anno_scale: 1.0,
                annotation_scale_handle,
                all_visible,
                bg_color: bg,
                viewport,
                depth_map: &self.draw_depth_map(),
                display_options: self.display_options(),
            },
            &solid_snaps,
        );
        if self.constraint_shading_active() {
            built.disable_prototypes();
        }
        built.scale_handle = annotation_scale_handle;
        built.refedit_placements = self.caches.refedit_placements.clone();
        built.text_halos = Arc::clone(self.session.visibility.text_halos.layers());
        let arc = Arc::new(built);
        let mut cache = self.caches.block_defn_cache.borrow_mut();
        cache.retain(|_, (epoch, _)| *epoch == self.epochs.block_epoch);
        self.bound_block_defn_cache(&mut cache);
        cache.insert(key, (self.epochs.block_epoch, Arc::clone(&arc)));
        arc
    }

    /// Snap points of the solids inside block definitions. Parsing their
    /// bodies for face centres took over half a second on a drawing with many
    /// block solids, and every viewport's block cache asked again (#2861), so
    /// the map is kept until the geometry changes.
    fn block_solid_snaps(&self) -> Arc<BlockSolidSnaps> {
        {
            let mut cache = self.caches.block_solid_snaps_cache.borrow_mut();
            if let Some((epoch, snaps)) = cache.as_mut() {
                if *epoch == self.epochs.geometry_epoch || self.visibility_changes_only_since(*epoch) {
                    // Points are derived from the solid's shape, regardless
                    // of whether the layer is currently shown.
                    *epoch = self.epochs.geometry_epoch;
                    return Arc::clone(snaps);
                }
            }
        }
        let snaps: Arc<BlockSolidSnaps> = Arc::new(
            self.models.block_meshes
                .keys()
                .map(|handle| (*handle, self.solid_snap_points(*handle)))
                .filter(|(_, points)| !points.is_empty())
                .collect(),
        );
        *self.caches.block_solid_snaps_cache.borrow_mut() =
            Some((self.epochs.geometry_epoch, Arc::clone(&snaps)));
        snaps
    }

    /// Each entry holds every block definition built for one viewport, and
    /// layout switches leave the block epoch alone: one entry per viewport
    /// ever shown piled up until memory ran out (#3260). Keep what one frame
    /// draws (model tiles count as 4) plus a little slack.
    fn bound_block_defn_cache(
        &self,
        cache: &mut HashMap<u64, (u64, Arc<cache::block_cache::BlockCache>)>,
    ) {
        if cache.len() > self.frame_wire_set_count().max(4) + 2 {
            cache.clear();
        }
    }
}

/// What an annotation scale adds to the key of a block cache.
fn scale_mix(handle: Option<Handle>) -> u64 {
    handle.map_or(0, |handle| (handle.value() | 1 << 56).wrapping_mul(0x9E37_79B9_7F4A_7C15))
}
