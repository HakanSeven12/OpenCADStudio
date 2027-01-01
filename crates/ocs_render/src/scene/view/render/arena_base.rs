//! The wires the views of a frame share, and the overlay each adds to them.

use super::*;

/// The key of a copy of the shared base's block, circle and ellipse
/// placements with the objects of `hidden_sig` left out: the base and those
/// objects alone set it, not the scale of the view drawing it.
pub(super) fn hidden_placements_key(arena_content: u64, depth_generation: u64, hidden_sig: u64) -> u64 {
    arena_content ^ depth_generation.rotate_left(7) ^ 0xBA5E_0000 ^ hidden_sig.rotate_left(29) ^ 0xF00D_0000_0000
}

/// What a viewport's culls and level-of-detail passes depend on of its
/// camera: the projection it draws with. Panning a sheet moves the sheet's
/// camera (and the camera generation) but not the view of a viewport on it,
/// so the viewports keep their culled ranges instead of each scanning every
/// entity again on every pan step.
pub(super) fn camera_view_key(vp: &ViewportData) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    vp.uniforms.view_rot.to_cols_array().map(f32::to_bits).hash(&mut h);
    vp.uniforms.eye_high.map(f32::to_bits).hash(&mut h);
    vp.uniforms.eye_low.map(f32::to_bits).hash(&mut h);
    h.finish()
}

impl Scene {
    /// The shared base a view's wire arena draws and the overlay of the wires
    /// only it shows: `None` for a view whose set is the base itself, or one
    /// filtered past it (frozen layers, layer overrides). `clouds` are the
    /// point clouds a Model view hides, whose frames the base holds.
    pub(super) fn view_arena_base(
        &self,
        inst: &crate::scene::ViewportInstance,
        all_wires: &Arc<Vec<WireModel>>,
        view_content: u64,
        frozen: &rustc_hash::FxHashSet<Handle>,
        clouds: &rustc_hash::FxHashSet<Handle>,
        restyle_overlay: bool,
    ) -> Option<ArenaBase> {
        // Model tiles normally draw their complete resident set directly.
        // On a large plan the faded XREFs can account for almost all wires.
        // They benefit from the same bounded overlay as a sheet viewport.
        const LARGE_OVERLAY: usize = 8192;
        let plan = (all_wires.len() >= LARGE_OVERLAY)
            .then(|| OverlayWindow::for_view(inst))
            .flatten();
        if inst.tile_idx.is_some() {
            if self.block_edit.block_edit_block.is_some() {
                return None;
            }
            if self.session.current_layout == "Model"
                && (plan.is_none()
                    || self.display_settings.display_options.xref == 0
                    || !self.session.document.block_records.iter().any(|record| {
                        record.flags.is_xref || record.flags.is_xref_overlay
                    }))
            {
                return None;
            }
        }
        // A REFEDIT tile already has the complete, styled model. A sheet
        // still needs the index for its viewport-specific layer overrides.
        let edit = inst.tile_idx.is_some()
            && clouds.is_empty()
            && self.session.current_layout == "Model"
            && self.session.visibility.refedit_keep.is_some()
            && self.session.visibility.refedit_hidden.is_some();
        let (base, gen, reached) = if edit {
            self.refedit_model_base(all_wires, view_content)
        } else {
            // First: it rebuilds a dropped dependency index the hidden set needs.
            // The base's plain points stay out of it: a view draws the ones of its
            // own set, which the frozen layers and overrides have been applied to.
            let (WireSet { wires: base, .. }, gen, reached) = self.model_base_wires(None)?;
            // A view whose set is left unstyled is compared with the unstyled
            // base: a view that draws the base itself needs no overlay.
            if restyle_overlay && (gen == view_content || Arc::ptr_eq(&base, all_wires)) {
                return None;
            }
            // A sheet that displays its plot styles recolours what its views draw:
            // the base too, once for every view.
            let (base, gen) = self.display_styled_wires(base, gen);
            (base, gen, reached)
        };
        let mut frozen_view = None;
        if !clouds.is_empty() {
            frozen_view = Some(self.frozen_view_hidden(clouds, &[])?);
        }
        if inst.tile_idx.is_none() {
            let viewport = (!inst.handle.is_null()).then_some(inst.handle)?;
            let restyled = if self.viewport_style_key(Some(viewport)) != 0 {
                self.viewport_restyled_layers(viewport)
            } else {
                Vec::new()
            };
            if !frozen.is_empty() || !restyled.is_empty() {
                frozen_view = Some(self.frozen_view_hidden(frozen, &restyled)?);
            }
        }
        let content_id = gen;
        if content_id == view_content || Arc::ptr_eq(&base, all_wires) {
            return None;
        }
        let (base, face_split) = self.base_without_faces(base, gen);
        // A reference reached only through members whose complex linetype is
        // walked stays in the base without those walks: each view draws them
        // at its own scale, from its overlay, and not the whole reference.
        let (base, walks_cut) = self.base_without_walks(base, gen, face_split);
        // Split, the arena's set is a copy: its index is rebuilt, not patched.
        let patch = self
            .model_wire_patch_for(gen)
            .map(|(previous, patch)| match (face_split, walks_cut) {
                (_, true) => (previous, patch.for_base_without_walks()),
                (true, false) => (previous, patch.for_derived_set()),
                (false, false) => (previous, patch),
            });
        let depth = self.draw_depth_side_generation(false);
        let hidden_sig = frozen_view.as_ref().map_or(0, |(_, _, sig)| *sig);
        // Hashed, not mixed by hand: content ids are small counters, and the
        // low bit that keeps the id from 0 (no overlay) made two of them, one
        // odd and the even one below, the same id. The viewports of those
        // two sets then drew each other's walked linetypes from the cache.
        let overlay_id = {
            use std::hash::{Hash, Hasher};
            let mut hasher = rustc_hash::FxHasher::default();
            (view_content, content_id, depth, hidden_sig).hash(&mut hasher);
            hasher.finish() | 1
        };
        let changed = frozen_view.as_ref().map(|(_, changed, _)| Arc::clone(changed));
        // The part of a large plan the view sees.
        let visible = plan.filter(|_| all_wires.len().saturating_sub(base.len()) >= LARGE_OVERLAY);
        let key = (overlay_id, visible.map(|_| self.instance_id_for(inst)));
        let ask = OverlayAsk {
            scene: self,
            inst,
            all_wires,
            reached,
            changed,
            visible,
            overlay_id,
            interactive: !edit && !self.view_state.picture.get() && !Scene::low_memory_viewing(),
            styled: restyle_overlay && self.display_plot_style().is_some(),
            styled_set: std::cell::OnceCell::new(),
        };
        let shown = ask.shown(key);
        Some(ArenaBase {
            wires: Arc::downgrade(&base),
            // Held, not only the split: the resident set can be replaced
            // (a lock change derives a new base) between this view and its
            // prepare, which then fell back to a full arena of the view's set.
            _wires_copy: Some(Arc::clone(&base)),
            content_id,
            patch,
            overlay: shown.wires,
            overlay_id: shown.id,
            window_source: visible.map(|_| key.0),
            motion_preview: shown.motion_preview,
            keep_motion: shown.keep_motion,
            draw_window: visible,
            overlay_parts: shown.parts,
            overlay_text: Arc::default(),
            hidden: frozen_view.map(|(hidden, _, _)| hidden),
            hidden_sig,
        })
    }

    /// The arena draws no 3DFACE (the face pass does): split the base as
    /// the view's own set is, once per base content.
    fn base_without_faces(&self, base: Arc<Vec<WireModel>>, gen: u64) -> (Arc<Vec<WireModel>>, bool) {
        if self.has_face3d() {
            let cached = self.caches.split_cache.borrow().get(&gen).cloned();
            let others = match cached {
                Some((_, others, _)) => others,
                None => {
                    let (faces, others, slots) = self.split_faces_of(&base);
                    let mut cache = self.caches.split_cache.borrow_mut();
                    if cache.len() > self.frame_wire_set_count() + 1 {
                        cache.clear();
                    }
                    cache.insert(gen, (faces, others.clone(), slots));
                    others
                }
            };
            match others {
                Some(others) => (others, true),
                None => (base, false),
            }
        } else {
            (base, false)
        }
    }
}

/// The overlay a view asks for over the shared base.
struct OverlayAsk<'a> {
    scene: &'a Scene,
    inst: &'a ViewportInstance,
    all_wires: &'a Arc<Vec<WireModel>>,
    /// The objects the base leaves to the overlays, and those this view alone
    /// draws otherwise.
    reached: Arc<rustc_hash::FxHashSet<Handle>>,
    changed: Option<Arc<rustc_hash::FxHashSet<Handle>>>,
    /// The part of a large plan the view sees.
    visible: Option<OverlayWindow>,
    overlay_id: u64,
    interactive: bool,
    styled: bool,
    styled_set: std::cell::OnceCell<(Arc<Vec<WireModel>>, Arc<OverlayOrder>)>,
}

/// What a view draws of the overlay held for it.
struct ShownOverlay {
    id: u64,
    wires: Arc<Vec<WireModel>>,
    parts: Arc<Vec<OverlayPart>>,
    keep_motion: Option<u64>,
    /// The plan that stands in for the overlay while the view moves.
    motion_preview: Option<plan_motion::Plan>,
}

impl OverlayAsk<'_> {
    fn active(&self) -> bool {
        self.interactive && self.inst.active
    }

    /// The overlay the view draws now: the one held for `key`, brought up to
    /// date, or a new one.
    fn shown(self, key: (u64, Option<u64>)) -> ShownOverlay {
        let mut motion_preview = None;
        let mut cache = self.scene.caches.overlay_cache.borrow_mut();
        if cache.len() > self.scene.frame_wire_set_count() + 4 && !cache.contains_key(&key) {
            cache.clear();
        }
        let retain_style = self.active() && self.styled && self.visible.is_some();
        if retain_style {
            // A sheet may have dozens of views. Keep at most one
            // styled order, scoped to this exact overlay generation.
            for (id, held) in cache.iter_mut() {
                if let Some(set) = held.active_style.take() {
                    if *id == key {
                        let _ = self.styled_set.set(set);
                    }
                }
            }
        }
        let cached = cache
            .entry(key)
            .and_modify(|held| motion_preview = self.refresh(held))
            .or_insert_with(|| self.build(None, None, Default::default()));
        self.start_motion(cached);
        let keep_motion = if self.active() { cached.motion.id() } else { None };
        // Settle from the same styled wires without re-cloning and
        // re-colouring every block prototype after each gesture.
        cached.active_style = self.styled_set.into_inner().filter(|(_, order)| {
            retain_style && plan_motion::eligible(order) && order.bytes() <= 8 << 20
        });
        ShownOverlay {
            id: cached.id,
            wires: Arc::clone(&cached.wires),
            parts: Arc::clone(&cached.parts),
            keep_motion,
            motion_preview,
        }
    }

    fn includes(&self, wire: &WireModel) -> bool {
        wire.follows_scale()
            || Scene::handle_from_wire_name(&wire.name).is_some_and(|handle| {
                self.reached.contains(&handle)
                    || self.changed.as_ref().is_some_and(|changed| changed.contains(&handle))
            })
    }

    /// On sheets showing plot styles, use exactly the styled model
    /// that a full rebuild would see. The active view can first need
    /// it after the sheet was drawn, without a window miss.
    fn styled_source(&self) -> &(Arc<Vec<WireModel>>, Arc<OverlayOrder>) {
        self.styled_set.get_or_init(|| {
            let wires = Arc::new(self.scene.display_styled_overlay(
                self.all_wires.iter().filter(|w| self.includes(w)).cloned().collect(),
            ));
            let slots = Arc::new(self.scene.overlay_order(&wires, |_| true));
            (wires, slots)
        })
    }

    fn build(
        &self,
        miss: Option<(&str, usize)>,
        previous: Option<WindowOrder>,
        mut motion: plan_motion::Motion,
    ) -> CachedOverlay {
        let Self { inst, all_wires, visible, overlay_id, interactive, styled, .. } = *self;
        let expanded_from = miss.and_then(|(reason, count)| (reason == "expand").then_some(count));
        let window = visible.map(|v| motion.detail_window(v, expanded_from, all_wires.len()));
        let mut prepared = false;
        let mut order = None;
        // A window can change without changing the wires, their
        // layers or their order. Recheck visibility, including the
        // margins at the new scale, against that same ordered set.
        let (wires, parts) = if styled {
            let (styled, slots) = self.styled_source();
            if let Some(detail) = window.and_then(|w| motion.take_detail(styled, w)) {
                prepared = true;
                (detail.wires, detail.parts)
            } else {
                slots.visible(styled, window)
            }
        } else {
            let slots = previous
                .filter(|old| old.source.as_ptr() == Arc::as_ptr(all_wires))
                .map(|old| old.slots)
                .unwrap_or_else(|| Arc::new(self.scene.overlay_order(all_wires, |wire| self.includes(wire))));
            let mut omitted = Some(Vec::new());
            let shown = if let Some(detail) = window.and_then(|w| motion.take_detail(all_wires, w)) {
                prepared = true;
                omitted = detail.omitted;
                (detail.wires, detail.parts)
            } else {
                let tile = inst.tile_idx.is_some() && interactive;
                slots.collect_visible(all_wires, window, &mut omitted, tile)
            };
            // A very large plan can also use the order on first
            // activation. No inactive viewport starts a worker.
            let motion_order = window.is_some() && interactive && plan_motion::eligible(&slots);
            if (miss.is_some() || motion_order) && !Scene::low_memory_viewing() && slots.bytes() <= 8 << 20 {
                order = Some(WindowOrder {
                    source: Arc::downgrade(all_wires),
                    slots,
                    omitted,
                });
            }
            shown
        };
        if window.is_some() && crate::perf::enabled() {
            crate::perf_record!(
                "[perf] overlay-window wires={} full={} reason={} styled={} active={} prepared={}",
                wires.len(), all_wires.len(), miss.map_or("content", |(reason, _)| reason), styled, inst.active, prepared
            );
        }
        CachedOverlay {
            active_style: None,
            motion,
            window,
            order,
            id: window.map_or(overlay_id, |w| w.content_id(overlay_id)),
            wires: Arc::new(wires),
            parts: Arc::new(parts),
        }
    }

    /// Bring the overlay held for the view to what it sees now. Returns the
    /// plan that stands in for it while the view moves.
    fn refresh(&self, held: &mut CachedOverlay) -> Option<plan_motion::Plan> {
        let Self { inst, all_wires, visible, styled, .. } = *self;
        let active = self.active();
        let (Some(window), Some(view)) = (held.window, visible) else {
            return None;
        };
        let miss = window.miss(view).or_else(|| {
            (active && held.motion.tighten_after_preview(window, view, held.wires.len()))
                .then_some("tighten")
        });
        // An upload containing the complete ordered source
        // already covers a pan. Detect it before launching a
        // worker or picking the longer nonresident timeout.
        // A deep zoom must still shrink the working set.
        let miss = miss.filter(|&reason| {
            reason == "tighten"
                || !held.order.as_ref().is_some_and(|order| order.complete_for(all_wires))
        });
        if active {
            let now = iced::time::Instant::now();
            let dragging = self.scene.selection.borrow().input.middle_down;
            if inst.tile_idx.is_some() && !styled {
                if let Some(order) = held.order.as_ref().filter(|order| {
                    order.source.as_ptr() == Arc::as_ptr(all_wires)
                }) {
                    held.motion.prepare_close(view, all_wires, &order.slots);
                }
            }
            let resident = miss.is_none().then_some(held.wires.len());
            let preview = held.motion.for_view(view, now, dragging, resident);
            if preview.is_some() {
                if !dragging {
                    self.scene.view_state.plan_preview_at.set(Some(now));
                    // Use the quiet period to prepare the next exact
                    // window. Neither the scene nor the GPU is sent
                    // to the worker, only the immutable ordered set.
                    if let Some(reason) = miss {
                        let expanded_from = (reason == "expand").then_some(held.wires.len());
                        if let Some((wires, slots)) = self.styled_set.get() {
                            held.motion.prepare_detail(now, view, wires, slots, false, expanded_from);
                        } else if let Some(order) = &held.order {
                            if order.source.as_ptr() == Arc::as_ptr(all_wires) {
                                held.motion.prepare_detail(
                                    now, view, all_wires, &order.slots, inst.tile_idx.is_some(), expanded_from,
                                );
                            }
                        }
                    }
                }
                return preview;
            }
        }
        if !active || miss.is_none() {
            held.motion.cancel_detail();
        }
        if let Some(reason) = miss {
            // At overview scales the upload often holds almost
            // the whole plan. Crossing the padded rectangle then
            // need not repack it. Still shrink on a deep zoom.
            if reason != "tighten"
                && held.order.as_ref().is_some_and(|order| order.covers(all_wires, view))
            {
                held.motion.cancel_detail();
                return None;
            }
            *held = self.build(
                Some((reason, held.wires.len())),
                held.order.take(),
                std::mem::take(&mut held.motion),
            );
        }
        None
    }

    /// Prepare the plan a moving view shows, once per overlay.
    fn start_motion(&self, cached: &mut CachedOverlay) {
        let Self { inst, all_wires, visible, styled, .. } = *self;
        if let Some(view) = visible.filter(|_| self.active() && !cached.motion.started()) {
            if styled {
                let (wires, slots) = self.styled_source();
                cached.motion.prepare(view, wires, slots, false);
            } else if let Some(order) = &cached.order {
                if order.source.as_ptr() == Arc::as_ptr(all_wires) {
                    cached.motion.prepare(view, all_wires, &order.slots, inst.tile_idx.is_some());
                } else {
                    // A regenerated view set may have the same content
                    // id. Never index a new allocation with old slots.
                    let slots = Arc::new(self.scene.overlay_order(all_wires, |wire| self.includes(wire)));
                    cached.motion.prepare(view, all_wires, &slots, inst.tile_idx.is_some());
                }
            }
        }
    }
}

/// Short pans reuse the same upload. A changed image list (reload, freeze,
/// opacity or draw order) always goes through selection again.
pub(in crate::scene) struct PlanImages {
    pub(super) source: std::sync::Weak<Vec<ImageModel>>,
    pub(super) shown: std::sync::Weak<Vec<ImageModel>>,
    pub(super) region: OverlayWindow,
}

impl Scene {
    pub(super) fn plan_images_for_view(
        &self,
        inst: &ViewportInstance,
        images: Arc<Vec<ImageModel>>,
    ) -> Arc<Vec<ImageModel>> {
        if inst.paper_sheet || images.is_empty() {
            return images;
        }
        let Some(view) = OverlayWindow::for_view(inst) else {
            return images;
        };
        let key = self.instance_id_for(inst);
        let mut cache = self.caches.plan_images.borrow_mut();
        let source = Arc::downgrade(&images);
        if let Some(old) = cache.get(&key) {
            if old.source.ptr_eq(&source) && old.region.covers(view) {
                if let Some(shown) = old.shown.upgrade() {
                    return shown;
                }
            }
        }
        // A sheet smooths even ordinary raster images. The magnification
        // filter alone cannot identify them in a floating viewport. Keep
        // underlays and unknown smooth images on the ordinary path.
        let region = view.padded();
        let outside = |image: &ImageModel| {
            image.pixels.len() >= 8 * 1024 * 1024
                && !region.contains_image(image)
                && (image.pixelated
                    || matches!(
                        image
                            .entity
                            .and_then(|h| self.session.document.get_entity(h)),
                        Some(EntityType::RasterImage(_))
                    ))
        };
        let shown = if images.iter().any(outside) {
            // If one placement is visible keep the whole instance group:
            // all copies share a texture and the first sets its origin.
            let keep: rustc_hash::FxHashSet<_> = images
                .iter()
                .filter(|image| !outside(image))
                .filter_map(|image| image.render_instance.map(|i| i.source_id))
                .collect();
            Arc::new(
                images
                    .iter()
                    .filter(|image| {
                        !outside(image)
                            || image
                                .render_instance
                                .is_some_and(|i| keep.contains(&i.source_id))
                    })
                    .cloned()
                    .collect(),
            )
        } else {
            Arc::clone(&images)
        };
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] raster-window shown={} full={}",
                shown.len(),
                images.len()
            );
        }
        if cache.len() > self.frame_wire_set_count() + 4 {
            cache.clear();
        }
        cache.insert(
            key,
            PlanImages {
                source,
                shown: Arc::downgrade(&shown),
                region,
            },
        );
        shown
    }
}

pub(in crate::scene) struct CachedOverlay {
    active_style: Option<(Arc<Vec<WireModel>>, Arc<OverlayOrder>)>,
    pub(super) order: Option<WindowOrder>,
    pub(super) motion: plan_motion::Motion,
    pub(super) window: Option<OverlayWindow>,
    pub(super) id: u64,
    pub(super) wires: Arc<Vec<WireModel>>,
    pub(super) parts: Arc<Vec<OverlayPart>>,
}

pub(in crate::scene) struct RefeditBase {
    pub(super) source: u64,
    pub(super) generation: u64,
    pub(super) wires: Arc<Vec<WireModel>>,
    pub(super) reached: Arc<rustc_hash::FxHashSet<Handle>>,
}

impl Scene {
    /// Partition once per wire generation, preserving the normal draw order
    /// of annotative objects, locked layers and faded references. Scale walks
    /// follow the same base_without_walks path as other overlays.
    fn refedit_model_base(
        &self,
        all_wires: &[WireModel],
        source: u64,
    ) -> (Arc<Vec<WireModel>>, u64, Arc<rustc_hash::FxHashSet<Handle>>) {
        let mut cached = self.caches.refedit_base.borrow_mut();
        let current = cached.take().filter(|entry| entry.source == source);
        let entry = cached.insert(current.unwrap_or_else(|| {
            let roots = all_wires.iter().filter_map(|w| Self::handle_from_wire_name(&w.name)).collect();
            let reached = self.refedit_overlay_roots(roots);
            let wires = all_wires
                .iter()
                .filter(|w| Self::handle_from_wire_name(&w.name).is_none_or(|h| !reached.contains(&h)))
                .cloned()
                .collect();
            RefeditBase {
                source,
                generation: crate::scene::WIRE_CONTENT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                wires: Arc::new(wires),
                reached: Arc::new(reached),
            }
        }));
        (Arc::clone(&entry.wires), entry.generation, Arc::clone(&entry.reached))
    }
}

/// A run of an overlay's wires that other views may draw alike, and the key of
/// what it draws.
#[derive(Clone, Debug)]
pub(in crate::scene) struct OverlayPart {
    pub(in crate::scene) key: u64,
    pub(in crate::scene) range: std::ops::Range<usize>,
}

/// The least a layer's overlay wires weigh to be uploaded as a part of their
/// own: below it, one more buffer for each view saves less than it costs.
const SHARED_OVERLAY_PART_BYTES: usize = 256 << 10;

pub(super) struct WindowOrder {
    pub(super) source: std::sync::Weak<Vec<WireModel>>,
    pub(super) slots: Arc<OverlayOrder>,
    /// Complete list of excluded slots, only when short.
    pub(super) omitted: Option<Vec<usize>>,
}

impl WindowOrder {
    pub(super) fn complete_for(&self, wires: &Arc<Vec<WireModel>>) -> bool {
        self.source.as_ptr() == Arc::as_ptr(wires)
            && self.omitted.as_ref().is_some_and(Vec::is_empty)
    }

    pub(super) fn covers(&self, wires: &Arc<Vec<WireModel>>, view: OverlayWindow) -> bool {
        if self.source.as_ptr() != Arc::as_ptr(wires) {
            return false;
        }
        let mut margins = rustc_hash::FxHashMap::default();
        self.omitted.as_ref().is_some_and(|omitted| {
            omitted.iter().all(|&i| !view.intersects(&wires[i], &mut margins))
        })
    }
}

#[derive(Default)]
pub(super) struct OverlayOrder {
    // Only the close-up worker populates this, once per immutable order.
    pub(super) index: std::sync::OnceLock<Option<OverlayIndex>>,
    pub(super) shared: Vec<Vec<usize>>,
    pub(super) own: Vec<usize>,
}

impl Scene {
    /// Group before filtering: a pan must never reorder overlapping objects
    /// by taking a layer below the sharing threshold.
    /// A sheet's viewports at one scale draw the same objects the scale
    /// reaches. Each froze other layers, though, so their overlays differ as a
    /// whole and each was uploaded on its own: a fence linetype walked along
    /// a site took 37 MB of video memory in each of 36 viewports. Cut by the
    /// layer of the object that draws them, the overlays share their heavy
    /// parts, which are uploaded once (`MultiPipeline::shared_overlays`). An
    /// object's wires stay together and in their order, but for the walks
    /// inside a reference: those are parts of their own.
    pub(super) fn overlay_order(
        &self,
        wires: &[WireModel],
        include: impl Fn(&WireModel) -> bool,
    ) -> OverlayOrder {
        let document = &self.session.document;
        let mut layer_of_handle: rustc_hash::FxHashMap<u64, usize> = Default::default();
        let mut layers: rustc_hash::FxHashMap<&str, usize> = Default::default();
        // Two for each layer: what holds still, then the walks inside
        // references, which a zoom changes and must not take the rest along.
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        for (index, wire) in wires.iter().enumerate().filter(|(_, w)| include(w)) {
            let handle = Scene::handle_from_wire_name(&wire.name).map_or(0, |handle| handle.value());
            let layer = *layer_of_handle.entry(handle).or_insert_with(|| {
                let layer = document
                    .get_entity(Handle::new(handle))
                    .map_or("", |entity| entity.common().layer.as_str());
                let next = layers.len();
                let layer = *layers.entry(layer).or_insert(next);
                groups.resize_with(groups.len().max(2 * layer + 2), Default::default);
                layer
            });
            let group = 2 * layer + usize::from(wire.follows_scale());
            groups[group].0 += wire.estimated_resident_bytes();
            groups[group].1.push(index);
        }
        let mut order = OverlayOrder::default();
        for (bytes, members) in groups {
            if bytes >= SHARED_OVERLAY_PART_BYTES {
                order.shared.push(members);
            } else if order.own.is_empty() {
                order.own = members;
            } else {
                order.own.extend(members);
            }
        }
        // Unshared wires follow the shared parts in original input order.
        if !order.own.is_sorted() {
            order.own.sort_unstable();
        }
        order
    }
}

impl OverlayOrder {
    pub(super) const WINDOW_CHUNK: usize = 8192;

    pub(super) fn bytes(&self) -> usize {
        self.shared.capacity() * std::mem::size_of::<Vec<usize>>()
            + (self.own.capacity() + self.shared.iter().map(Vec::capacity).sum::<usize>())
                * std::mem::size_of::<usize>()
    }

    /// Repacking an almost complete model for the few remaining wires
    /// can block the next wheel event. Keep a bounded remainder in the
    /// original group order, including the same chunk boundaries. Charge
    /// each block placement for its children, even for shared definitions.
    pub(super) fn complete_overview(
        &self,
        wires: &[WireModel],
        slots: &mut Vec<usize>,
        ranges: &mut Vec<std::ops::Range<usize>>,
        omitted: &mut Vec<usize>,
    ) {
        fn fits(wire: &WireModel, budget: &mut usize, depth: usize) -> bool {
            let Some(left) = budget.checked_sub(wire.estimated_resident_bytes()) else {
                return false;
            };
            *budget = left;
            wire.stub().is_none_or(|stub| {
                depth > 0 && stub.prototype.iter().all(|w| fits(w, budget, depth - 1))
            })
        }
        let mut budget = 4 << 20;
        if slots.len() < 262_144
            || omitted.is_empty()
            || omitted.len() > 512
            || !omitted.iter().all(|&i| fits(&wires[i], &mut budget, 8))
        {
            return;
        }
        slots.clear();
        ranges.clear();
        for members in self.shared.iter().flat_map(|group| group.chunks(Self::WINDOW_CHUNK)) {
            let start = slots.len();
            slots.extend_from_slice(members);
            ranges.push(start..slots.len());
        }
        slots.extend_from_slice(&self.own);
        omitted.clear();
    }

    pub(super) fn visible(&self, wires: &[WireModel], window: Option<OverlayWindow>) -> (Vec<WireModel>, Vec<OverlayPart>) {
        self.collect_visible(wires, window, &mut None, false)
    }

    pub(super) fn collect_visible(
        &self,
        wires: &[WireModel],
        window: Option<OverlayWindow>,
        omitted: &mut Option<Vec<usize>>,
        tile: bool,
    ) -> (Vec<WireModel>, Vec<OverlayPart>) {
        let mut test = OverlayIndex::test(self.index.get().and_then(Option::as_ref), wires, window);
        let mut visible = |&slot: &usize| {
            if test(slot) {
                return Some(slot);
            }
            if let Some(slots) = omitted {
                if slots.len() < 4096 {
                    slots.push(slot);
                } else {
                    *omitted = None;
                }
            }
            None
        };
        // Growing a large vector of WireModels can retain close to twice
        // the size of the visible set. Count in compact source slots first
        // for bounded, interactive-size orders, then clone each wire once.
        let compact = window.is_some() && plan_motion::eligible(self)
            && self.bytes() <= 8 << 20 && !Scene::low_memory_viewing();
        let mut slots = Vec::new();
        let mut ordered = Vec::new();
        let mut append = |members: &[usize]| {
            let hits = members.iter().filter_map(&mut visible);
            if compact {
                slots.extend(hits);
                slots.len()
            } else {
                ordered.extend(hits.map(|i| wires[i].clone()));
                ordered.len()
            }
        };
        // Divide in source order, before culling. Entering or leaving a
        // narrow strip must not invalidate an entire large layer's upload.
        // Unchanged slices are found by their usual content hash, so they
        // still share GPU buffers between views and across adjacent pans.
        // Keep the original grouping for sheets: many viewports can
        // redraw together, where multiplying the batches costs more.
        let chunk = if tile && window.is_some() && plan_motion::eligible(self) {
            Self::WINDOW_CHUNK
        } else {
            usize::MAX
        };
        let mut ranges = Vec::new();
        let mut start = 0;
        for members in self.shared.iter().flat_map(|group| group.chunks(chunk)) {
            let end = append(members);
            if end > start {
                ranges.push(start..end);
                start = end;
            }
        }
        append(&self.own);
        if compact {
            if let Some(missing) = omitted.as_mut().filter(|_| tile) {
                self.complete_overview(wires, &mut slots, &mut ranges, missing);
            }
            ordered = slots.into_iter().map(|i| wires[i].clone()).collect();
        }
        let parts = ranges.into_iter().map(|range| {
            let mut hasher = rustc_hash::FxHasher::default();
            hash_overlay_part(&ordered[range.clone()], &mut hasher);
            OverlayPart { key: std::hash::Hasher::finish(&hasher) | 1, range }
        }).collect();
        (ordered, parts)
    }
}

impl Scene {
    /// `base` without the wires walked along complex linetypes
    /// ([`WireModel::follows_scale`]), kept for its content `gen`, and whether
    /// anything was cut. A base that walks nothing is returned as it is.
    fn base_without_walks(
        &self,
        base: Arc<Vec<WireModel>>,
        gen: u64,
        face_split: bool,
    ) -> (Arc<Vec<WireModel>>, bool) {
        let mut cache = self.caches.base_walk_cut.borrow_mut();
        let cut = match cache.as_ref() {
            Some((of, split, cut)) if *of == gen && *split == face_split => cut.clone(),
            _ => {
                let cut = base.iter().any(WireModel::follows_scale).then(|| {
                    Arc::new(base.iter().filter(|wire| !wire.follows_scale()).cloned().collect::<Vec<_>>())
                });
                *cache = Some((gen, face_split, cut.clone()));
                cut
            }
        };
        match cut {
            Some(cut) => (cut, true),
            None => (base, false),
        }
    }
}

/// A highlight colour for the halo mask: full alpha, the opacity setting is
/// applied by the composite.
pub(super) fn opaque([r, g, b, _]: [f32; 4]) -> [f32; 4] {
    [r, g, b, 1.0]
}

